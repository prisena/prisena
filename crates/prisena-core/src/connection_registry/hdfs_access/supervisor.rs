//! Bounded native Check controller with actual aggregate-only Rust-storage
//! funding and a fixed32-slot mailbox. The process owner binds the finite D-H2
//! qualification to actual spawn and sole join; application entry is separate.
//! No per-Check producer is detached.
use super::observation::{HdfsFileObservation, HdfsFileObservationOperation, ObservationRequest};
use super::reader_preparation::{
    BoundReaderPreparation, PreparedReaderServices, ReaderPreparationRequest,
};
use super::{
    AuthorityControl, ControlArc, HdfsAccessFailure, HdfsCancelHandle, HdfsCheckOperation,
    HdfsCheckResult, HdfsDrainReport, ledger,
};
use crate::Workbench;
use crate::connection_registry::ConnectionAuthority;
use std::future::{Future, poll_fn};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;
use std::task::{Context, Poll};
use tokio::sync::Notify;
mod funding;
mod response;
use response::ResponseSender;
pub mod process;
pub use funding::{AggregateDriverPayment, AggregatePersistentDriverFunding};

const SLOTS: usize = 32;
/// Compile-time layouts are inputs to a source-qualified persistent quote,
/// not a claim about Tokio allocator/runtime/native requested memory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PersistentDriverLayout {
    pub driver_value_bytes: usize,
    pub command_value_bytes: usize,
    pub queue_capacity: usize,
    pub active_capacity: usize,
    pub mailbox_arc_bytes: usize,
    pub payment_arc_bytes: usize,
}
/// Exact selected persistent Rust-controller funding. This pays the mailbox,
/// controls and inline driver value, never an unproved Tokio TaskCell/runtime.
/// Actual spawn/continuous sole-join qualification remains a separate gate.
pub trait PersistentDriverLease: Send + Sync + 'static {
    fn checkpoint(&self) -> Result<(), HdfsAccessFailure>;
    fn abandon(&self);
}
pub trait PersistentDriverFunding {
    type Permit: PersistentDriverLease;
    fn reserve(&self, layout: PersistentDriverLayout) -> Result<Self::Permit, HdfsAccessFailure>;
}

/// This ownership is returned separately from the runnable driver. Native
/// process supervision retains it through actual join, not just Future Drop.
/// No local method can manufacture or declare that native join happened.
#[must_use = "retain original persistent payment through actual driver join and last sender"]
pub struct PersistentDriverOwnership<P> {
    _permit: ControlArc<P>,
}

/// Only the qualified process-owned driver can create this run token. Paying
/// controller storage alone still grants no task spawn or application entry.
pub struct PersistentDriverRunGrant {
    _private: (),
}

struct Command {
    owner: Arc<Workbench>,
    operation: HdfsCheckOperation,
    response: ResponseSender,
    work: CommandWork,
}
// Finite commands share the existing mailbox/producer; no per-reading task.
#[allow(clippy::large_enum_variant)]
enum CommandWork {
    Check,
    Observation(ObservationRequest),
    ReaderPreparation(ReaderPreparationRequest),
}
struct CancelOnDrop(Option<HdfsCancelHandle>);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(cancellation) = self.0.take() {
            cancellation.cancel();
        }
    }
}
/// Native-only request channel. A receiver/caller cancellation stops admission
/// and wakes the real IO, while the original driver retains and drains work.
struct MailboxState {
    commands: [Option<Command>; SLOTS],
    head: usize,
    len: usize,
    closed: bool,
    senders: usize,
}
struct Mailbox {
    state: Mutex<MailboxState>,
    changed: Notify,
}
impl Mailbox {
    fn new() -> Self {
        let state = Mutex::new(MailboxState {
            commands: std::array::from_fn(|_| None),
            head: 0,
            len: 0,
            closed: false,
            senders: 0,
        });
        // Native OnceBox mutex backing is already paid; initialize before aliases.
        match state.lock() {
            Ok(guard) => drop(guard),
            Err(error) => drop(error.into_inner()),
        }
        let changed = Notify::new();
        changed.notify_waiters(); // initialize selected Notify lock with no waiters
        Self { state, changed }
    }
    fn close<P: PersistentDriverLease>(&self, payment: &P) {
        match self.state.lock() {
            Ok(mut state) => state.closed = true,
            Err(poison) => {
                payment.abandon();
                poison.into_inner().closed = true;
            }
        }
        self.changed.notify_waiters();
    }
}
struct SenderAliasPayment(ledger::PersistentReservation);
impl Drop for SenderAliasPayment {
    fn drop(&mut self) {
        self.0.retired_after_owned_drop();
    }
}
/// Every alias receives its own exact private Arc backing payment. No infallible Clone
/// can create an unbounded unpaid set of native sender values.
struct SenderOwner<P: PersistentDriverLease> {
    mailbox: ControlArc<Mailbox>,
    persistent: ControlArc<P>,
    // Last: this Arc backing and both resource aliases have retired first.
    _alias: SenderAliasPayment,
}
impl<P: PersistentDriverLease> SenderOwner<P> {
    fn new(
        mailbox: ControlArc<Mailbox>,
        persistent: ControlArc<P>,
        alias: SenderAliasPayment,
    ) -> Result<Self, HdfsAccessFailure> {
        persistent.checkpoint()?;
        {
            let mut state = mailbox.state.lock().map_err(|_| {
                persistent.abandon();
                HdfsAccessFailure::Funding
            })?;
            if state.closed {
                return Err(HdfsAccessFailure::Canceled);
            }
            state.senders = state.senders.checked_add(1).ok_or_else(|| {
                persistent.abandon();
                HdfsAccessFailure::Funding
            })?;
        }
        Ok(Self {
            mailbox,
            persistent,
            _alias: alias,
        })
    }
}
impl<P: PersistentDriverLease> Drop for SenderOwner<P> {
    fn drop(&mut self) {
        let wake = match self.mailbox.state.lock() {
            Ok(mut state) => match state.senders.checked_sub(1) {
                Some(remaining) => {
                    state.senders = remaining;
                    if remaining == 0 {
                        state.closed = true;
                        true
                    } else {
                        false
                    }
                }
                None => {
                    self.persistent.abandon();
                    state.closed = true;
                    true
                }
            },
            Err(poison) => {
                self.persistent.abandon();
                poison.into_inner().closed = true;
                true
            }
        };
        if wake {
            self.mailbox.changed.notify_waiters();
        }
    }
}
pub struct HdfsCheckSubmitter<P: PersistentDriverLease> {
    owner: ControlArc<SenderOwner<P>>,
}
impl<P: PersistentDriverLease> HdfsCheckSubmitter<P> {
    pub fn try_clone(&self) -> Result<Self, HdfsAccessFailure> {
        self.owner.persistent.checkpoint()?;
        let alias = sender_alias_payment::<P>()?;
        Ok(Self {
            owner: ControlArc::new(SenderOwner::new(
                self.owner.mailbox.clone(),
                self.owner.persistent.clone(),
                alias,
            )?),
        })
    }
    /// Stops process-wide admission and wakes the continuously driven owner.
    /// This is no actual Tokio task join or runtime retirement acknowledgement.
    pub fn stop(&self) {
        self.owner.mailbox.close(&*self.owner.persistent);
    }
    pub async fn check(
        &self,
        owner: Arc<Workbench>,
        operation: HdfsCheckOperation,
    ) -> Result<HdfsCheckCompletion, HdfsAccessFailure> {
        match self.submit(owner, operation, CommandWork::Check).await? {
            Completion::Check(result) => Ok(result),
            Completion::Observation(_) | Completion::ReaderPreparation(_) => {
                Err(HdfsAccessFailure::Protocol)
            }
        }
    }
    /// The same bounded mailbox and actual process-owned producer/drain as
    /// Check. Dropping this requester cancels admission, never the owned drain.
    pub async fn observe(
        &self,
        owner: Arc<Workbench>,
        operation: HdfsFileObservationOperation,
    ) -> Result<HdfsFileObservationCompletion, HdfsAccessFailure> {
        let HdfsFileObservationOperation { operation, request } = operation;
        match self
            .submit(owner, operation, CommandWork::Observation(request))
            .await?
        {
            Completion::Observation(result) => Ok(result),
            Completion::Check(_) | Completion::ReaderPreparation(_) => {
                Err(HdfsAccessFailure::Protocol)
            }
        }
    }
    pub(crate) async fn prepare_reader(
        &self,
        owner: Arc<Workbench>,
        bound: BoundReaderPreparation,
    ) -> Result<HdfsReaderPreparationCompletion, HdfsAccessFailure> {
        let BoundReaderPreparation { operation, request } = bound;
        match self
            .submit(owner, operation, CommandWork::ReaderPreparation(request))
            .await?
        {
            Completion::ReaderPreparation(result) => Ok(result),
            Completion::Check(_) | Completion::Observation(_) => Err(HdfsAccessFailure::Protocol),
        }
    }
    async fn submit(
        &self,
        owner: Arc<Workbench>,
        operation: HdfsCheckOperation,
        work: CommandWork,
    ) -> Result<Completion, HdfsAccessFailure> {
        self.owner.persistent.checkpoint()?;
        if !owner.hdfs_owner_current() {
            return Err(HdfsAccessFailure::Authority);
        }
        let (response, receive) = response::channel(&operation.account())?;
        let mut cancellation = CancelOnDrop(Some(operation.cancel_handle()));
        {
            let mut state = self.owner.mailbox.state.lock().map_err(|_| {
                self.owner.persistent.abandon();
                HdfsAccessFailure::Funding
            })?;
            if state.closed {
                return Err(HdfsAccessFailure::Canceled);
            }
            if state.len == SLOTS {
                return Err(HdfsAccessFailure::Funding);
            }
            let index = (state.head + state.len) % SLOTS;
            if state.commands[index].is_some() {
                self.owner.persistent.abandon();
                return Err(HdfsAccessFailure::Funding);
            }
            state.commands[index] = Some(Command {
                owner,
                operation,
                response,
                work,
            });
            state.len += 1;
        }
        self.owner.mailbox.changed.notify_one();
        let result = receive.await.map_err(|_| HdfsAccessFailure::Authority)?;
        drop(cancellation.0.take());
        result
    }
}
fn sender_alias_payment<P: PersistentDriverLease>() -> Result<SenderAliasPayment, HdfsAccessFailure>
{
    let payment = ledger::HdfsAggregate::global()
        .reserve_persistent_owned(
            std::alloc::Layout::from_size_align(
                super::control_arc_layout::<SenderOwner<P>>()?,
                std::mem::align_of::<SenderOwner<P>>(),
            )
            .map_err(|_| HdfsAccessFailure::Funding)?,
        )
        .map_err(|_| HdfsAccessFailure::Funding)?;
    Ok(SenderAliasPayment(payment))
}

type CheckFuture = Pin<Box<dyn Future<Output = Produced> + Send + 'static>>;
/// Poll the original future in place. A panic is terminal for that future;
/// discard its opaque payload and drop it before the owner begins drain.
pub(crate) async fn caught<F: Future>(future: F) -> Result<F::Output, HdfsAccessFailure> {
    tokio::pin!(future);
    poll_fn(
        |context| match catch_unwind(AssertUnwindSafe(|| future.as_mut().poll(context))) {
            Ok(poll) => poll.map(Ok),
            Err(_) => Poll::Ready(Err(HdfsAccessFailure::TaskFailed)),
        },
    )
    .await
}
struct Pending {
    // Destruction order: the actual boxed producer, then its original payment.
    // On normal completion the boxed future is explicitly freed before payment.
    future: Option<CheckFuture>,
    response: Option<ResponseSender>,
    cancellation: HdfsCancelHandle,
    payment: Option<ledger::Permit>,
}
struct Produced {
    owner: Arc<Workbench>,
    result: Result<OperationResult, HdfsAccessFailure>,
    drain: HdfsDrainReport,
    control: ControlArc<AuthorityControl>,
    quarantine: Option<HdfsCheckOperation>,
}
// Keep results inline in the source-measured producer and fixed oneshot layout;
// a separate Box would require another original allocation/retirement owner.
#[allow(clippy::large_enum_variant)]
enum OperationResult {
    Check(HdfsCheckResult),
    Observation(HdfsFileObservation),
    ReaderPreparation(PreparedReaderServices),
}
#[allow(clippy::large_enum_variant)]
enum Completion {
    Check(HdfsCheckCompletion),
    Observation(HdfsFileObservationCompletion),
    ReaderPreparation(HdfsReaderPreparationCompletion),
}
impl Pending {
    fn new(command: Command) -> Result<Self, HdfsAccessFailure> {
        let Command {
            owner,
            mut operation,
            response,
            work,
        } = command;
        let account = operation.account();
        let cancellation = operation.cancel_handle();
        let task_cancellation = cancellation.clone();
        let control = operation.publication_control();
        let future = async move {
            let result = caught(async {
                tokio::select! {
                    biased;
                    _ = owner.hdfs_owner_closed() => {
                        task_cancellation.cancel();
                        Err(HdfsAccessFailure::Canceled)
                    },
                    result = async {
                        match work {
                            CommandWork::Observation(request) => operation.run_file_observation(request).await.map(OperationResult::Observation),
                            CommandWork::ReaderPreparation(request) => operation.run_reader_preparation(request).await.map(OperationResult::ReaderPreparation),
                            CommandWork::Check => operation.run().await.map(OperationResult::Check),
                        }
                    } => result,
                }
            })
            .await
            .unwrap_or(Err(HdfsAccessFailure::TaskFailed));
            // This awaits the original actual native vault JoinHandle. It has no
            // cleanup timer, replacement producer or synthetic account-zero.
            let drain = operation.drain().await;
            let quarantine = if drain.vault_owner_retired
                && (!drain.vault_read_requested || drain.vault_future_completed)
            {
                drop(operation);
                None
            } else {
                Some(operation)
            };
            Produced {
                owner,
                result,
                drain,
                control,
                quarantine,
            }
        };
        let bytes = std::mem::size_of_val(&future)
            .checked_add(std::mem::align_of_val(&future) - 1)
            .ok_or(HdfsAccessFailure::Funding)?;
        let payment = account
            .reserve_kerberos_task(bytes)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(Self {
            future: Some(Box::pin(future)),
            response: Some(response),
            cancellation,
            payment: Some(payment),
        })
    }
    /// Terminalize only the requester when its driver is lost. This does not
    /// drop/refund the actual producer future, native owner or original payment.
    fn fail_requester(&mut self) {
        if let Some(response) = self.response.take() {
            response.send(Err(HdfsAccessFailure::Authority));
        }
    }
    fn poll(
        &mut self,
        context: &mut Context<'_>,
        quarantine: &mut [Option<HdfsCheckOperation>; SLOTS],
    ) -> Poll<()> {
        if self.response.as_ref().is_none_or(ResponseSender::is_closed) {
            self.cancellation.cancel();
        }
        let mut produced = match self.future.as_mut() {
            Some(future) => match future.as_mut().poll(context) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(produced) => produced,
            },
            None => return Poll::Ready(()),
        };
        if let Some(operation) = produced.quarantine.take() {
            if operation.poll_vault_retired(context).is_ready() {
                drop(operation);
            } else if let Some(slot) = quarantine.iter_mut().find(|slot| slot.is_none()) {
                *slot = Some(operation);
            } else {
                // The existing fixed capacity is exhausted. Retain unresolved
                // ownership/payment; credential cleanup then waits for process exit.
                std::mem::forget(operation);
            }
        }
        // Actual run+vault drain completed. Release allocation before payment;
        // the final bounded result/control keep their independent original holds.
        drop(self.future.take());
        drop(self.payment.take());
        let result = if !produced.drain.vault_owner_retired
            || (produced.drain.vault_read_requested && !produced.drain.vault_future_completed)
        {
            Err(HdfsAccessFailure::Authority)
        } else {
            produced.result.map(|result| match result {
                OperationResult::Check(result) => Completion::Check(HdfsCheckCompletion {
                    owner: produced.owner,
                    result,
                    drain: produced.drain,
                    control: produced.control,
                }),
                OperationResult::ReaderPreparation(result) => {
                    Completion::ReaderPreparation(HdfsReaderPreparationCompletion {
                        owner: produced.owner,
                        result,
                        drain: produced.drain,
                        control: produced.control,
                    })
                }
                OperationResult::Observation(result) => {
                    Completion::Observation(HdfsFileObservationCompletion {
                        owner: produced.owner,
                        result,
                        drain: produced.drain,
                        control: produced.control,
                    })
                }
            })
        };
        if let Some(response) = self.response.take() {
            // Receiver Drop discards only this already-drained bounded result.
            response.send(result);
        }
        Poll::Ready(())
    }
}

/// An owned local registry with at most32 active Checks and32 queued requests;
/// original aggregate queue/task ceilings can reject sooner. No sub-task per
/// Check is detached: the sole driver polls each retained original producer.
#[must_use = "the real process must continuously drive and actually join this owner"]
struct DriverState {
    active: [Option<Pending>; SLOTS],
    quarantine: [Option<HdfsCheckOperation>; SLOTS],
}
pub struct HdfsCheckDriver<P: PersistentDriverLease> {
    state: Option<Box<DriverState>>,
    mailbox: ControlArc<Mailbox>,
    _persistent: ControlArc<P>,
}
/// Prepared native values; no task spawn/join or source authority is granted.
pub type PreparedHdfsCheckDriver<P> = (
    HdfsCheckSubmitter<P>,
    HdfsCheckDriver<P>,
    PersistentDriverOwnership<P>,
);
impl<P: PersistentDriverLease> HdfsCheckDriver<P> {
    /// Admits only exact selected controller storage. This does not create or
    /// quote a Tokio TaskCell/JoinHandle or qualify native process supervision.
    pub fn prepare<F: PersistentDriverFunding<Permit = P>>(
        funding: &F,
    ) -> Result<PreparedHdfsCheckDriver<P>, HdfsAccessFailure> {
        let permit = funding.reserve(PersistentDriverLayout {
            driver_value_bytes: std::mem::size_of::<DriverState>(),
            command_value_bytes: std::mem::size_of::<Command>(),
            queue_capacity: SLOTS,
            active_capacity: SLOTS,
            mailbox_arc_bytes: super::control_arc_layout::<Mailbox>()?,
            payment_arc_bytes: super::control_arc_layout::<P>()?,
        })?;
        let persistent = ControlArc::new(permit);
        let mailbox = ControlArc::new(Mailbox::new());
        let alias = sender_alias_payment::<P>()?;
        Ok((
            HdfsCheckSubmitter {
                owner: ControlArc::new(SenderOwner::new(
                    mailbox.clone(),
                    persistent.clone(),
                    alias,
                )?),
            },
            Self {
                state: Some(Box::new(DriverState {
                    active: std::array::from_fn(|_| None),
                    quarantine: std::array::from_fn(|_| None),
                })),
                mailbox,
                _persistent: persistent.clone(),
            },
            PersistentDriverOwnership {
                _permit: persistent,
            },
        ))
    }
    pub fn stop(&mut self) {
        self.mailbox.close(&*self._persistent);
        if let Some(state) = &self.state {
            for pending in state.active.iter().flatten() {
                pending.cancellation.cancel();
            }
        }
    }
    /// Run only inside the qualified process owner, which retains the sole
    /// JoinHandle and the original persistent task payment.
    pub async fn run(
        &mut self,
        _qualified: &PersistentDriverRunGrant,
    ) -> Result<(), HdfsAccessFailure> {
        let mailbox = self.mailbox.clone();
        loop {
            let changed = mailbox.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let finished = poll_fn(|context| {
                if self._persistent.checkpoint().is_err() {
                    self.stop();
                }
                let DriverState { active, quarantine } =
                    self.state.as_mut().expect("owned driver state").as_mut();
                for slot in quarantine.iter_mut() {
                    if slot
                        .as_ref()
                        .is_some_and(|operation| operation.poll_vault_retired(context).is_ready())
                    {
                        drop(slot.take());
                    }
                }
                for slot in active.iter_mut() {
                    if slot
                        .as_mut()
                        .is_some_and(|pending| pending.poll(context, quarantine).is_ready())
                    {
                        drop(slot.take());
                    }
                }
                let mut added = false;
                let closed_and_empty = {
                    let mut state = match mailbox.state.lock() {
                        Ok(state) => state,
                        Err(poison) => {
                            self._persistent.abandon();
                            // A queued Command has never polled run or requested
                            // vault IO. Recover only to close/drop those actual
                            // Rust owners; active original producers still drain.
                            let mut state = poison.into_inner();
                            state.closed = true;
                            for command in &mut state.commands {
                                drop(command.take());
                            }
                            state.head = 0;
                            state.len = 0;
                            state
                        }
                    };
                    if state.closed {
                        for pending in active.iter().flatten() {
                            pending.cancellation.cancel();
                        }
                    }
                    while state.len > 0 {
                        let Some(index) = active.iter().position(Option::is_none) else {
                            break;
                        };
                        let head = state.head;
                        let Some(command) = state.commands[head].take() else {
                            self._persistent.abandon();
                            state.closed = true;
                            for command in &mut state.commands {
                                drop(command.take());
                            }
                            state.head = 0;
                            state.len = 0;
                            break;
                        };
                        state.head = (state.head + 1) % SLOTS;
                        state.len -= 1;
                        if state.closed {
                            command.operation.cancel_handle().cancel();
                        }
                        active[index] = Pending::new(command).ok();
                        added = true;
                    }
                    state.closed && state.len == 0
                };
                if closed_and_empty
                    && active.iter().all(Option::is_none)
                    && quarantine.iter().all(Option::is_none)
                {
                    Poll::Ready(true)
                } else if added || changed.as_mut().poll(context).is_ready() {
                    Poll::Ready(false)
                } else {
                    Poll::Pending
                }
            })
            .await;
            if finished {
                self._persistent.checkpoint()?;
                return Ok(());
            }
        }
    }
}
impl<P: PersistentDriverLease> Drop for HdfsCheckDriver<P> {
    fn drop(&mut self) {
        self.stop();
        if let Some(state) = &mut self.state {
            if state.active.iter().any(Option::is_some)
                || state.quarantine.iter().any(Option::is_some)
            {
                self._persistent.abandon();
            }
            for slot in &mut state.active {
                if let Some(mut pending) = slot.take() {
                    pending.fail_requester();
                    // Sending a fixed failure is not native drain. Retain that
                    // real future, IO/Binding owner and every original payment.
                    std::mem::forget(pending);
                }
            }
        }
        // All queued Commands are pre-run: their vault future was never created.
        // Close before extraction; no driver can concurrently poll during Drop.
        // Move one bounded actual owner at a time, then send/Drop outside the
        // mailbox mutex. No new heap or32-Command temporary stack array appears.
        {
            let mut state = match self.mailbox.state.lock() {
                Ok(state) => state,
                Err(poison) => {
                    self._persistent.abandon();
                    poison.into_inner()
                }
            };
            state.closed = true;
            state.head = 0;
            state.len = 0;
        }
        for index in 0..SLOTS {
            let command = {
                let mut state = match self.mailbox.state.lock() {
                    Ok(state) => state,
                    Err(poison) => {
                        self._persistent.abandon();
                        poison.into_inner()
                    }
                };
                state.commands[index].take()
            };
            if let Some(Command {
                owner,
                operation,
                response,
                work: _,
            }) = command
            {
                operation.cancel_handle().cancel();
                response.send(Err(HdfsAccessFailure::Authority));
                drop(operation);
                drop(owner);
            }
        }
        self.mailbox.changed.notify_waiters();
        // A lost supervisor cannot discard unretired quarantine owners. This
        // is the pre-existing lost-driver retention policy, never a join receipt.
        if self
            .state
            .as_ref()
            .is_some_and(|state| state.quarantine.iter().any(Option::is_some))
        {
            if let Some(state) = self.state.take() {
                std::mem::forget(state);
            }
        } else {
            drop(self.state.take());
        }
    }
}

/// A fully drained native Check, still fenced from any renderer publication.
/// There is no Serialize/Clone and no credential/source/range authority.
pub struct HdfsCheckCompletion {
    owner: Arc<Workbench>,
    result: HdfsCheckResult,
    drain: HdfsDrainReport,
    control: ControlArc<AuthorityControl>,
}
/// File metadata is delivered only after the actual original producer and vault
/// owner retire. The caller still supplies the current Root/source fence under
/// its registry lock; this type never grants Reader or file-body access.
pub struct HdfsFileObservationCompletion {
    owner: Arc<Workbench>,
    result: HdfsFileObservation,
    drain: HdfsDrainReport,
    control: ControlArc<AuthorityControl>,
}
/// Service-only output is delivered only after actual preparation/vault drain.
/// The original ReadingOperationAccount stays live for its Reader/Format phase.
pub(crate) struct HdfsReaderPreparationCompletion {
    owner: Arc<Workbench>,
    result: PreparedReaderServices,
    drain: HdfsDrainReport,
    control: ControlArc<AuthorityControl>,
}
impl HdfsReaderPreparationCompletion {
    pub(crate) fn publish<R>(
        self,
        authority: &ConnectionAuthority,
        publish: impl FnOnce(PreparedReaderServices) -> Result<R, HdfsAccessFailure>,
    ) -> Result<R, HdfsAccessFailure> {
        if !self.drain.vault_owner_retired
            || (self.drain.vault_read_requested && !self.drain.vault_future_completed)
        {
            return Err(HdfsAccessFailure::Authority);
        }
        self.owner.with_hdfs_owner_current(|| {
            authority.require_current_hdfs_check(&self.result.identity)?;
            let now = self.control.publication_current()?;
            if now.seconds() >= self.result.expires_at {
                return Err(HdfsAccessFailure::Credential(
                    crate::connection_registry::ConnectionAvailability::Expired,
                ));
            }
            publish(self.result)
        })?
    }
}
impl HdfsFileObservationCompletion {
    pub fn drain(&self) -> HdfsDrainReport {
        self.drain
    }
    pub fn publish<R>(
        self,
        authority: &ConnectionAuthority,
        publish: impl FnOnce(HdfsFileObservation) -> Result<R, HdfsAccessFailure>,
    ) -> Result<R, HdfsAccessFailure> {
        self.owner.with_hdfs_owner_current(|| {
            authority.require_current_hdfs_check(&self.result.identity)?;
            let now = self.control.publication_current()?;
            if now.seconds() >= self.result.expires_at {
                return Err(HdfsAccessFailure::Credential(
                    crate::connection_registry::ConnectionAvailability::Expired,
                ));
            }
            publish(self.result)
        })?
    }
}
impl HdfsCheckCompletion {
    /// Call under the actual native Connection registry lock. Workbench and
    /// process close serialize against this callback. Recheck exact current
    /// Revision+Binding after drain; an older result cannot mark a new edit ready.
    pub fn publish<R>(
        self,
        authority: &ConnectionAuthority,
        publish: impl FnOnce(&PublishedHdfsCheck) -> Result<R, HdfsAccessFailure>,
    ) -> Result<R, HdfsAccessFailure> {
        let published = PublishedHdfsCheck {
            result: self.result,
            drain: self.drain,
        };
        self.owner.with_hdfs_owner_current(|| {
            authority.require_current_hdfs_check(&published.result.identity)?;
            let now = self.control.publication_current()?;
            if now.seconds() >= published.result.expires_at {
                return Err(HdfsAccessFailure::Credential(
                    crate::connection_registry::ConnectionAvailability::Expired,
                ));
            }
            // The actual synchronous native publication belongs inside this
            // callback, under both existing process/Window close fences and the
            // caller's exact Connection registry lock. It must not enqueue a
            // later unfenced UI/readiness publication. The callback must be
            // source-qualified and bounded before adoption; this generic seam
            // cannot prove the latency of an opaque callback or external emit.
            publish(&published)
        })?
    }
}
/// Bounded native proof only. Keep this original paid owner through any future
/// wire DTO construction/publication; the current application has no such action.
/// This is an observation at `observed_at_seconds`, never a future Job/source
/// grant. A cache of this status cannot supply a credential or authorize IO.
pub struct PublishedHdfsCheck {
    result: HdfsCheckResult,
    drain: HdfsDrainReport,
}
impl PublishedHdfsCheck {
    pub fn identity(&self) -> &super::HdfsOperationIdentity {
        &self.result.identity
    }
    pub fn proof(&self) -> prisena_hdfs_nn::CheckProof {
        self.result.proof
    }
    pub fn answered_kdc_endpoint_ordinal(&self) -> Option<usize> {
        self.result.answered_kdc_endpoint_ordinal
    }
    pub fn close(&self) -> prisena_hdfs_nn::CloseReport {
        self.result.close
    }
    pub fn observed_at_seconds(&self) -> i64 {
        self.result.observed_at_seconds
    }
    pub fn credential_expires_at_seconds(&self) -> i64 {
        self.result.expires_at
    }
    pub fn drain(&self) -> HdfsDrainReport {
        self.drain
    }
}

#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
pub(super) mod test_support;
