//! The Host end of a connection's Job channel (ADR-0168). Requests go out in
//! order on one `RunJobs` stream; a reader thread matches the Worker's
//! in-order answers to them and routes each pushed snapshot to its Job's
//! handle. The channel lives as long as the connection: its loss fails the
//! connection, and a request the Worker does not answer within the control
//! timeout does too, since every later request waits behind it.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use prisena_format_plugin_contract::grpc::valid_wire_id;
use prisena_format_plugin_contract::grpc_wire::{
    AckDisposition, CallContext, CancelJobRequest, ControlAck, JobEvent, JobReference, JobRequest,
    JobSnapshot, JobState, ResultDisposition, ResultReference, SupplyCredentialsRequest, job_ack,
    job_event, job_request,
};
use tokio::runtime::Runtime;
use tokio::sync::{mpsc, watch};
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::{Code, Status};

use super::{
    WorkerConnection, WorkerConnectionError, decode_ack, map_rpc_status, random_nonce,
    valid_job_snapshot,
};

pub(super) struct JobChannel {
    runtime: Arc<Runtime>,
    /// Unbounded: every request is a Host action, and each but a release
    /// waits for its answer.
    requests: Requests,
    connection: std::sync::Weak<super::ConnectionInner>,
    state: Mutex<ChannelState>,
    pub(super) retirement_changed: tokio::sync::Notify,
    raw_stream: std::sync::atomic::AtomicU32,
    actual_reaped: std::sync::atomic::AtomicBool,
    reader_joined: std::sync::atomic::AtomicBool,
}

enum Requests {
    Ordinary(mpsc::UnboundedSender<JobRequest>),
    Raw(super::native_job_queue::Sender),
}

#[derive(Default)]
struct ChannelState {
    next_request: u64,
    next_send: u64,
    raw_last_prepared_ordinal: u64,
    // SAME queue receiver: container/Node may exist before first144commit.
    // No new queue, role, Task, Mutex or endpoint is introduced.
    unopened_raw: Option<mpsc::UnboundedReceiver<tonic::transport::server::NativeRawBodyData>>,
    /// Requests awaiting their answers, which arrive in request order.
    pending: PendingSlots,
    /// The view of each unsettled Job, by Worker Job id.
    jobs: BTreeMap<String, watch::Sender<JobView>>,
    ended: Option<WorkerConnectionError>,
    physically_reaped: bool,
    // Independent of Job views/Pending; settlement and ordinary map removal
    // cannot discard original Source/WORK/VALUES notification ownership.
    retirements: super::retirement::Registry,
    retained_currents: super::retained_current::Registry,
}

struct Pending {
    /// The Job the request names; a submit names none.
    job: Option<String>,
    // Fixed native borrowed controls never allocate a duplicate Job String.
    borrowed_result_job: Option<super::retirement::NativeId>,
    reply: super::native_job_reply::Sender,
    outbound: Option<tonic::transport::server::NativeRawBodyData>,
    registered_ready: bool,
    prepared: Option<u64>,
    ordinary_ack_source: Option<OrdinaryAckSource>,
}

impl Pending {
    fn named_job(&self) -> Option<&str> {
        self.job
            .as_deref()
            .or_else(|| self.borrowed_result_job.as_ref().map(|id| id.get()))
    }
}
#[derive(Clone, Copy)]
struct OrdinaryAckSource {
    job: Option<super::retirement::NativeId>,
    prefix_sha256: [u8; 32],
    channel_ordinal: u64,
    reader_claimed: bool,
}
impl OrdinaryAckSource {
    fn matches(&self, prefix: &[u8]) -> bool {
        use sha2::{Digest, Sha256};
        self.prefix_sha256 == <[u8; 32]>::from(Sha256::digest(prefix))
    }
}
// The SAME existing 64 outstanding requests, represented in their owning
// ChannelState allocation. No opaque std BTree nodes, second queue, map or
// side index. Fixed scans preserve lowest-request dispatch and answer order.
const MAX_PENDING_REQUESTS: usize = 64;
struct PendingSlots {
    slots: [Option<(u64, Pending)>; MAX_PENDING_REQUESTS],
}
impl Default for PendingSlots {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
        }
    }
}
impl PendingSlots {
    fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }
    #[cfg(test)]
    fn values(&self) -> impl Iterator<Item = &Pending> {
        self.slots
            .iter()
            .filter_map(|slot| slot.as_ref().map(|(_, pending)| pending))
    }

    fn len(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }
    fn get(&self, key: &u64) -> Option<&Pending> {
        self.slots.iter().find_map(|slot| {
            slot.as_ref()
                .filter(|(id, _)| id == key)
                .map(|(_, pending)| pending)
        })
    }
    fn get_mut(&mut self, key: &u64) -> Option<&mut Pending> {
        self.slots.iter_mut().find_map(|slot| {
            slot.as_mut()
                .filter(|(id, _)| id == key)
                .map(|(_, pending)| pending)
        })
    }
    fn first_key_value(&self) -> Option<(&u64, &Pending)> {
        self.slots
            .iter()
            .filter_map(Option::as_ref)
            .min_by_key(|(id, _)| *id)
            .map(|(id, pending)| (id, pending))
    }
    fn remove(&mut self, key: &u64) -> Option<Pending> {
        self.slots
            .iter_mut()
            .find(|slot| slot.as_ref().is_some_and(|(id, _)| id == key))
            .and_then(Option::take)
            .map(|(_, pending)| pending)
    }
    fn try_insert(&mut self, key: u64, pending: Pending) -> Result<(), WorkerConnectionError> {
        if self.get(&key).is_some() {
            return Err(WorkerConnectionError::Conflict);
        }
        let slot = self
            .slots
            .iter_mut()
            .find(|slot| slot.is_none())
            .ok_or(WorkerConnectionError::CapacityExceeded)?;
        *slot = Some((key, pending));
        Ok(())
    }
}
type RequestRegistration = (
    u64,
    [u8; prisena_format_plugin_contract::native_job_request_prefix::REGISTRATION_BYTES],
    String,
);
type FrozenReply = (
    super::native_job_reply::Receiver,
    Option<RequestRegistration>,
);
enum Receiver {
    Ordinary(mpsc::UnboundedReceiver<JobRequest>),
    Raw(mpsc::UnboundedReceiver<tonic::transport::server::NativeRawBodyData>),
}

/// The Worker's answer to one request; an accepted submit's also carries
/// the new Job's id and view.
pub(super) struct Answer {
    pub(super) outcome: AnswerOutcome,
    pub(super) submitted: Option<(String, super::native_job_view::Receiver)>,
}

pub(super) enum AnswerOutcome {
    Ordinary(Result<ControlAck, Status>),
    Native(super::native_job_event::NativeOwnedEvent),
    SettledNoop(AckDisposition),
}
impl AnswerOutcome {
    pub(super) fn disposition(self) -> Result<AckDisposition, WorkerConnectionError> {
        match self {
            Self::SettledNoop(disposition) => Ok(disposition),
            Self::Ordinary(outcome) => decode_ack(outcome.map_err(map_rpc_status)?),
            Self::Native(owner) => {
                let Some(job_event::Event::Ack(ack)) = owner.event().event.as_ref() else {
                    return Err(WorkerConnectionError::ProtocolFailure);
                };
                match ack
                    .outcome
                    .as_ref()
                    .ok_or(WorkerConnectionError::ProtocolFailure)?
                {
                    job_ack::Outcome::Accepted(accepted) => {
                        AckDisposition::try_from(accepted.disposition)
                            .ok()
                            .filter(|disposition| *disposition != AckDisposition::Unspecified)
                            .ok_or(WorkerConnectionError::ProtocolFailure)
                    }
                    job_ack::Outcome::Rejected(rejected) => Err(map_rejected_fields(
                        Code::from(rejected.code),
                        &rejected.message,
                    )),
                }
            }
        }
    }
}
fn map_rejected_fields(code: Code, message: &str) -> WorkerConnectionError {
    match (code, message) {
        (Code::ResourceExhausted, "queryExecutionBudgetExceeded") => {
            WorkerConnectionError::QueryExecutionBudgetExceeded
        }
        (Code::FailedPrecondition, "queryResourcePolicyDraining") => {
            WorkerConnectionError::QueryResourcePolicyDraining
        }
        (Code::ResourceExhausted, "queryMemoryOvercommitted") => {
            WorkerConnectionError::QueryMemoryOvercommitted
        }
        (Code::DeadlineExceeded | Code::Cancelled, _) => WorkerConnectionError::ControlTimeout,
        (Code::ResourceExhausted | Code::OutOfRange, _) => WorkerConnectionError::CapacityExceeded,
        (Code::InvalidArgument, _) => WorkerConnectionError::InvalidRequest,
        (Code::AlreadyExists, _) => WorkerConnectionError::Conflict,
        (Code::NotFound, _) => WorkerConnectionError::NotFound,
        (Code::FailedPrecondition, _) => WorkerConnectionError::FailedPrecondition,
        (Code::PermissionDenied, _) => WorkerConnectionError::PermissionDenied,
        (Code::Unavailable | Code::Unknown | Code::Internal | Code::DataLoss, _) => {
            WorkerConnectionError::WorkerLost
        }
        _ => WorkerConnectionError::ProtocolFailure,
    }
}

/// What a channel Job's handle sees.
#[derive(Debug, Default)]
pub(super) struct JobView {
    snapshot: Option<JobSnapshot>,
    native_event: Option<super::native_job_event::NativeOwnedEvent>,
    /// The channel ended before the Job settled.
    lost: Option<WorkerConnectionError>,
}

impl JobView {
    pub(super) fn set_loss(&mut self, error: WorkerConnectionError) {
        self.lost.get_or_insert(error);
    }
    pub(super) fn ordinary_snapshot(snapshot: JobSnapshot) -> Self {
        Self {
            snapshot: Some(snapshot),
            native_event: None,
            lost: None,
        }
    }
    pub(super) fn snapshot_ref(&self) -> Option<&JobSnapshot> {
        self.snapshot.as_ref().or_else(|| {
            self.native_event
                .as_ref()
                .and_then(|event| match event.event().event.as_ref() {
                    Some(job_event::Event::Snapshot(snapshot)) => Some(snapshot.as_ref()),
                    _ => None,
                })
        })
    }
    pub(super) fn has_snapshot_or_loss(&self) -> bool {
        self.snapshot_ref().is_some() || self.lost.is_some()
    }

    pub(super) fn is_settled(&self) -> bool {
        self.snapshot_ref().is_some_and(settled)
    }
    pub(super) fn loss(&self) -> Option<WorkerConnectionError> {
        self.lost
    }
    pub(super) fn reader_cannot_become_ready(&self) -> bool {
        self.snapshot_ref().is_some_and(|snapshot| {
            matches!(
                JobState::try_from(snapshot.state),
                Ok(JobState::Succeeded
                    | JobState::Failed
                    | JobState::Canceled
                    | JobState::Canceling)
            )
        })
    }
    pub(super) fn reader_readiness(
        &self,
    ) -> Option<&prisena_format_plugin_contract::grpc_wire::ReaderReadiness> {
        self.snapshot_ref()?.reader_readiness.as_ref()
    }
}

impl JobChannel {
    fn finish_native_observer_delivery(
        &self,
        mut delivery: super::native_job_snapshot_observer::Delivery,
    ) -> Result<(), WorkerConnectionError> {
        // Owner was taken under the SAME snapshot handoff lock, so physical
        // reap/detach cannot discard an already observed terminal in between.
        let terminal_published = match delivery.dispatch() {
            Ok(terminal) => terminal,
            Err(error) => {
                delivery.poison();
                std::mem::forget(delivery);
                return Err(error);
            }
        };
        let detached = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            state.retirements.restore_native_observer(delivery)?
        };
        if let Some(detached) = detached {
            detached.finish_detached(terminal_published)?;
        }
        self.retirement_changed.notify_one();
        Ok(())
    }
    fn install_native_observer(
        &self,
        job: &HostChannelJob,
        owner: Box<dyn super::native_job_snapshot_observer::NativeJobSnapshotObserver>,
    ) -> Result<(), super::native_job_snapshot_observer::NativeJobSnapshotObserverInstallRefused>
    {
        let mut state =
            match self.state.lock() {
                Ok(state) => state,
                Err(_) => return Err(
                    super::native_job_snapshot_observer::NativeJobSnapshotObserverInstallRefused {
                        error: WorkerConnectionError::ProtocolFailure,
                        observer: owner,
                    },
                ),
            };
        if let Some(error) = state.ended.or(state
            .physically_reaped
            .then_some(WorkerConnectionError::WorkerLost))
        {
            return Err(
                super::native_job_snapshot_observer::NativeJobSnapshotObserverInstallRefused {
                    error,
                    observer: owner,
                },
            );
        }
        state.retirements.install_native_observer(job, owner)?;
        let delivery = state
            .retirements
            .take_native_observer(job.prepared_sequence);
        drop(state);
        if let Some(delivery) = delivery
            && let Err(error) = self.finish_native_observer_delivery(delivery)
        {
            self.end(error);
            job.connection.fail_protocol();
        }
        Ok(())
    }
    fn detach_native_observer(
        &self,
        prepared: u64,
    ) -> Result<
        super::native_job_snapshot_observer::NativeJobSnapshotObserverDetach,
        WorkerConnectionError,
    > {
        let (result, delivery) = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            state.retirements.detach_native_observer(prepared)?
        };
        if let Some(delivery) = delivery {
            delivery.finish_detached(false)?;
        }
        self.retirement_changed.notify_one();
        Ok(result)
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn install_known_structural_preparation(
        &self,
        node: Box<super::known_structural_preparation::FinancialPreparationNode>,
    ) -> std::result::Result<
        (),
        (
            WorkerConnectionError,
            Box<super::known_structural_preparation::FinancialPreparationNode>,
        ),
    > {
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(_) => return Err((WorkerConnectionError::ProtocolFailure, node)),
        };
        if let Some(error) = state.ended.or(state
            .physically_reaped
            .then_some(WorkerConnectionError::WorkerLost))
        {
            return Err((error, node));
        }
        let result = state.retirements.install_financial(node);
        drop(state);
        if result.is_ok() {
            self.retirement_changed.notify_one();
        }
        result
    }

    /// Open the channel on `connection`'s control lane and start its reader.
    pub(super) fn open(connection: &WorkerConnection) -> Result<Arc<Self>, WorkerConnectionError> {
        // Keep the existing public profile on its existing codec until the
        // independent raw response observer/source gates qualify BOTH ends.
        Self::open_mode(connection, false, None)
    }
    pub(super) fn require_prepared_source_route(
        &self,
        connection: &WorkerConnection,
        original: &super::reader_preparation::Preparation,
    ) -> Result<(), WorkerConnectionError> {
        let raw = original.qualified_raw_reading(connection)?;
        if raw && !self.raw_mode() {
            return Err(WorkerConnectionError::FailedPrecondition);
        }
        self.usable()?;
        if raw {
            connection.install_native_retained_source_binding(original)?;
        }
        Ok(())
    }
    pub(super) fn open_for_prepared(
        connection: &WorkerConnection,
        prepared: &super::reader_preparation::Preparation,
    ) -> Result<Arc<Self>, WorkerConnectionError> {
        // Only the actual production Core complete-selection factory can
        // install this keeper proof. Equal financial layouts/Scope/Ready/wire
        // cannot select raw. HTTP still waits for real144 commit and ACK below.
        let raw = prepared.qualified_raw_reading(connection)?;
        connection.ensure_native_raw_staging_original(prepared)?;
        if raw {
            connection.install_native_retained_source_binding(prepared)?;
        }
        Self::open_mode(connection, raw, Some(prepared))
    }
    fn open_mode(
        connection: &WorkerConnection,
        raw_mode: bool,
        first_original: Option<&super::reader_preparation::Preparation>,
    ) -> Result<Arc<Self>, WorkerConnectionError> {
        let inner = &connection.inner;
        let timeout = connection.control_timeout()?;
        let process = connection.has_process_epoch_source()?;
        let raw_mode = raw_mode || process;
        let raw_scope = if process {
            // A genuine beforeSpawn original covers this SAME epoch before an
            // ordinary first Job. No firstpending metadata/ordinal is invented.
            connection.ensure_process_epoch_staging_originals()?;
            connection.ensure_process_host_runtime_seed()?;
            Some(connection.prepare_process_raw_channel_source()?)
        } else if raw_mode {
            // Production qualifiedReading cannot borrow firstOpen structure
            // as a substitute for a missing process source/preset.
            return Err(WorkerConnectionError::FailedPrecondition);
        } else {
            None
        };
        let _ = first_original; // actual native body qualification remains perPreparation
        let (channel, receiver) = Self::container(connection, raw_scope)?;
        match receiver {
            Receiver::Raw(receiver) => {
                // No HTTP or reader starts here. Install the SAME existing
                // original Node, then commit real144 on the existing sendlock.
                channel
                    .state
                    .lock()
                    .map_err(|_| WorkerConnectionError::ProtocolFailure)?
                    .unopened_raw = Some(receiver);
            }
            Receiver::Ordinary(receiver) => {
                let mut client = inner
                    .control
                    .lock()
                    .map_err(|_| WorkerConnectionError::ProtocolFailure)?
                    .clone();
                let stream = inner
                    .runtime
                    .block_on(async {
                        tokio::time::timeout(
                            timeout,
                            client.run_jobs(UnboundedReceiverStream::new(receiver)),
                        )
                        .await
                    })
                    .map_err(|_| WorkerConnectionError::ControlTimeout)?
                    .map_err(map_rpc_status)?
                    .into_inner();
                channel.start_reader(connection, stream)?;
            }
        }
        if process {
            channel.open_raw_unopened(connection)?;
        }
        Ok(channel)
    }
    // The SAME real constructor for production open and the feature-only
    // joined live-work financial fixture. No extra sender/receiver or map.
    fn container(
        connection: &WorkerConnection,
        raw_scope: Option<bytes::native_funding::ScopeRef>,
    ) -> Result<(Arc<Self>, Receiver), WorkerConnectionError> {
        let inner = &connection.inner;
        let (requests, receiver) = if raw_scope.is_some() {
            let (sender, receiver) = super::native_job_queue::channel(
                raw_scope
                    .as_ref()
                    .ok_or(WorkerConnectionError::FailedPrecondition)?,
            )?;
            (Requests::Raw(sender), Receiver::Raw(receiver))
        } else {
            let (sender, receiver) = mpsc::unbounded_channel();
            (Requests::Ordinary(sender), Receiver::Ordinary(receiver))
        };
        let allocation_fee = raw_scope
            .as_ref()
            .map(|scope| {
                super::native_job_queue::reserve(scope, &Self::raw_container_requested_layouts()?)
            })
            .transpose()?;
        if allocation_fee.is_some() {
            let actual = Self::raw_container_requested_layouts()?;
            super::source_thread::financial_observe(
                24,
                actual[0].layout.size(),
                actual[1].layout.size(),
                actual[2].layout.size(),
                0,
            );
        }
        let constructor_work = raw_scope
            .as_ref()
            .map(|scope| {
                super::native_job_queue::reserve(
                    scope,
                    &Self::raw_container_construction_requested_layouts(),
                )
            })
            .transpose()?;
        let channel = Arc::new(Self {
            runtime: Arc::clone(&inner.runtime),
            requests,
            connection: Arc::downgrade(inner),
            state: Mutex::default(),
            retirement_changed: tokio::sync::Notify::new(),
            raw_stream: std::sync::atomic::AtomicU32::new(0),
            actual_reaped: std::sync::atomic::AtomicBool::new(false),
            reader_joined: std::sync::atomic::AtomicBool::new(false),
        });
        if raw_scope.is_some() {
            super::source_thread::financial_observe(
                26,
                (&channel.retirement_changed as *const tokio::sync::Notify) as usize,
                Arc::as_ptr(&channel) as usize,
                0,
                0,
            );
        }
        drop(constructor_work); // enclosing ctor fields moved; realArc owner persists
        if let Some(fee) = allocation_fee {
            connection.install_native_raw_channel_allocation(Arc::clone(&channel), fee)?;
        }
        Ok((channel, receiver))
    }
    /// Caller serializes open using the EXISTING ConnectionInner.job_channel
    /// mutex, after releasing descriptor-send. No two HTTP opens or new lock.
    pub(super) fn open_after_committed(
        self: &Arc<Self>,
        connection: &WorkerConnection,
        original: &super::reader_preparation::Preparation,
    ) -> Result<(), WorkerConnectionError> {
        if !self.raw_mode() {
            return Ok(());
        }
        if !std::sync::Weak::ptr_eq(&self.connection, &Arc::downgrade(&connection.inner))
            || !original.native_event_metadata_committed()
        {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        connection.require_native_remote_raw_stage_committed()?;
        self.open_raw_unopened(connection)
    }
    fn open_raw_unopened(
        self: &Arc<Self>,
        connection: &WorkerConnection,
    ) -> Result<(), WorkerConnectionError> {
        if !self.raw_mode()
            || !std::sync::Weak::ptr_eq(&self.connection, &Arc::downgrade(&connection.inner))
        {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        if self.raw_stream.load(std::sync::atomic::Ordering::Acquire) != 0 {
            return self.usable();
        }
        let receiver = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            if let Some(error) = state.ended {
                return Err(error);
            }
            state
                .unopened_raw
                .take()
                .ok_or(WorkerConnectionError::Conflict)?
        };
        let inner = &connection.inner;
        let opened = (|| -> Result<(), WorkerConnectionError> {
            let resolver: Arc<dyn tonic::transport::server::NativeRawReadResolver> = self.clone();
            let weak = Arc::downgrade(&resolver);
            drop(resolver);
            let required = unsafe {
                tonic::transport::server::NativeRawResponseRequired::from_actual_raw_job_request(
                    weak,
                )
            };
            let Requests::Raw(sender) = &self.requests else {
                return Err(WorkerConnectionError::FailedPrecondition);
            };
            let scope = sender
                .structural_scope()
                .ok_or(WorkerConnectionError::FailedPrecondition)?;
            let incoming = super::native_raw_open::open(connection, receiver, scope, required)?;
            let binding = incoming
                .native_raw_job_stream_binding()
                .ok_or(WorkerConnectionError::PermissionDenied)?;
            let actual = inner
                .native_generation
                .as_ref()
                .ok_or(WorkerConnectionError::FailedPrecondition)?;
            if !binding.origin().is_same_connection(&actual.control) {
                return Err(WorkerConnectionError::PermissionDenied);
            }
            self.bind_raw_stream(binding.stream_id())?;
            let resolver: Arc<dyn tonic::transport::server::NativeRawReadResolver> = self.clone();
            let weak = Arc::downgrade(&resolver);
            drop(resolver);
            unsafe {
                binding.install_raw_read_resolver(
                    tonic::transport::server::NativeRawPrefixKind::Response,
                    weak,
                )
            }
            .map_err(|_| WorkerConnectionError::PermissionDenied)?;
            binding
                .notify_raw_read_ready()
                .map_err(|_| WorkerConnectionError::WorkerLost)?;
            let Requests::Raw(sender) = &self.requests else {
                return Err(WorkerConnectionError::PermissionDenied);
            };
            let scope = sender
                .structural_scope()
                .ok_or(WorkerConnectionError::FailedPrecondition)?;
            super::native_job_reader::start(
                self,
                connection,
                super::native_job_response::RawResponse::new(incoming, binding.stream_id()),
                scope,
            )?;

            Ok(())
        })();
        if let Err(error) = opened {
            self.end(error);
            return Err(error);
        }
        Ok(())
    }
    fn notify_raw_reader_after_publication(&self) -> Result<(), WorkerConnectionError> {
        if !self.raw_mode() {
            return Ok(());
        }
        let inner = self
            .connection
            .upgrade()
            .ok_or(WorkerConnectionError::WorkerLost)?;
        let origin = &inner
            .native_generation
            .as_ref()
            .ok_or(WorkerConnectionError::FailedPrecondition)?
            .control;
        origin
            .notify_raw_read_ready()
            .map_err(|_| WorkerConnectionError::WorkerLost)
    }
    pub(super) fn native_alias_route(
        &self,
        prepared: u64,
    ) -> Result<super::native_job_reply::AliasRoute, WorkerConnectionError> {
        if prepared == 0 {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        let inner = self
            .connection
            .upgrade()
            .ok_or(WorkerConnectionError::WorkerLost)?;
        let slot = inner
            .job_channel
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        let actual = slot
            .as_ref()
            .filter(|actual| std::ptr::eq(Arc::as_ptr(actual), self))
            .ok_or(WorkerConnectionError::PermissionDenied)?;
        Ok(super::native_job_reply::AliasRoute::new(
            Arc::downgrade(actual),
            prepared,
        ))
    }
    pub(super) fn record_reader_joined(&self) {
        self.reader_joined
            .store(true, std::sync::atomic::Ordering::Release);
    }
    pub(super) fn joined_owner_can_retire(&self) -> bool {
        if !self
            .reader_joined
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return false;
        }
        self.state.lock().is_ok_and(|state| {
            !state.retirements.control_wait()
                && !state.retained_currents.pending()
                && state.pending.is_empty()
                && state.jobs.is_empty()
        })
    }
    /// Move only the SAME already joined/reaped/empty actual slot owner. The
    /// caller drops it after this helper and all locks/temporary Inner Arc end.
    pub(super) fn detach_joined_empty_slot(&self) -> Option<Arc<Self>> {
        if !self
            .actual_reaped
            .load(std::sync::atomic::Ordering::Acquire)
            || !self.joined_owner_can_retire()
        {
            return None;
        }
        let inner = self.connection.upgrade()?;
        let mut slot = inner.job_channel.lock().ok()?;
        if !slot
            .as_ref()
            .is_some_and(|actual| std::ptr::eq(Arc::as_ptr(actual), self))
        {
            return None;
        }
        let state = self.state.lock().ok()?;
        if !state.physically_reaped
            || state.ended.is_none()
            || state.retirements.control_wait()
            || state.retained_currents.pending()
            || !state.pending.is_empty()
            || !state.jobs.is_empty()
        {
            return None;
        }
        drop(state);
        slot.take()
    }
    fn bind_raw_stream(&self, stream: u32) -> Result<(), WorkerConnectionError> {
        if stream == 0 || !matches!(self.requests, Requests::Raw(_)) {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        match self.raw_stream.compare_exchange(
            0,
            stream,
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
        ) {
            Ok(_) => Ok(()),
            Err(actual) if actual == stream => Ok(()),
            Err(_) => Err(WorkerConnectionError::PermissionDenied),
        }
    }
    fn require_raw_stream(&self, stream: u32) -> Result<(), WorkerConnectionError> {
        if stream == 0 || self.raw_stream.load(std::sync::atomic::Ordering::Acquire) != stream {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        Ok(())
    }
    pub(super) fn raw_container_requested_layouts()
    -> Result<[bytes::native_funding::RequestedLayout; 3], WorkerConnectionError> {
        use bytes::native_funding::{RequestedLayout, Role};
        use std::alloc::Layout;
        let arc = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Self>())
            .map_err(|_| WorkerConnectionError::CapacityExceeded)?
            .0
            .pad_to_align();
        Ok([
            RequestedLayout {
                role: Role::Shared,
                layout: arc,
            },
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<libc::pthread_mutex_t>(),
            },
            tokio::sync::Notify::native_ordinary_backend_requested_layout()
                .map_err(|_| WorkerConnectionError::FailedPrecondition)?,
        ])
    }
    pub(super) fn raw_container_construction_requested_layouts()
    -> [bytes::native_funding::RequestedLayout; 3] {
        use bytes::native_funding::{RequestedLayout, Role};
        use std::alloc::Layout;
        [
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<Self>(),
            },
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<ChannelState>(),
            },
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<super::host_native_base::RawChannelAllocationKeeper>(),
            },
        ]
    }
    fn source_ordinary_response(
        state: &ChannelState,
        raw: &prisena_format_plugin_contract::native_job_event_prelude::RawPrefix<'_>,
    ) -> Result<(), WorkerConnectionError> {
        use prisena_format_plugin_contract::native_job_event_prelude::Kind;
        let native = match raw.kind {
            Kind::Ack => {
                let pending = state
                    .pending
                    .get(&raw.request)
                    .ok_or(WorkerConnectionError::ProtocolFailure)?;
                if pending.outbound.is_some()
                    || !pending.registered_ready
                    || pending.named_job().is_some_and(|job| raw.job != Some(job))
                {
                    return Err(WorkerConnectionError::PermissionDenied);
                }
                pending.reply.has_native_source_route()
                    || state.retirements.has_native_request(raw.request)
                    || state
                        .retirements
                        .request_event_scope(pending.prepared, pending.named_job())?
                        .is_some()
            }
            Kind::Snapshot => {
                let job = raw.job.ok_or(WorkerConnectionError::ProtocolFailure)?;
                if !state.jobs.contains_key(job) {
                    return Err(WorkerConnectionError::PermissionDenied);
                }
                state
                    .retirements
                    .request_event_scope(None, Some(job))?
                    .is_some()
            }
        };
        if native {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        Ok(())
    }
    fn known_ordinary_snapshot_wait(
        state: &ChannelState,
        raw: &prisena_format_plugin_contract::native_job_event_prelude::RawPrefix<'_>,
    ) -> Result<bool, WorkerConnectionError> {
        use prisena_format_plugin_contract::native_job_event_prelude::Kind;
        if raw.kind != Kind::Snapshot {
            return Ok(false);
        }
        let job = raw.job.ok_or(WorkerConnectionError::PermissionDenied)?;
        if state.jobs.contains_key(job) {
            return Ok(false);
        }
        let mut found = false;
        for slot in state.pending.slots.iter().flatten() {
            let (request, pending) = slot;
            let Some(source) = pending.ordinary_ack_source else {
                continue;
            };
            if source
                .job
                .as_ref()
                .is_some_and(|source_job| source_job.get() == job)
            {
                // Exact source-issued ACK of an ACTUALLY registered ordinary
                // Submit, not a plain Pending or caller-supplied Job name.
                if found
                    || pending.reply.has_native_source_route()
                    || pending.named_job().is_some()
                    || !pending.registered_ready
                    || pending.outbound.is_some()
                    || state.retirements.has_native_request(*request)
                    || state
                        .retirements
                        .request_event_scope(pending.prepared, pending.named_job())?
                        .is_some()
                    || source.channel_ordinal >= raw.channel_ordinal
                {
                    return Err(WorkerConnectionError::PermissionDenied);
                }
                found = true;
            }
        }
        if found {
            Ok(true)
        } else {
            Err(WorkerConnectionError::PermissionDenied)
        }
    }
    fn source_prepare_ordinary(
        state: &mut ChannelState,
        raw: &prisena_format_plugin_contract::native_job_event_prelude::RawPrefix<'_>,
        prefix: &[u8],
    ) -> Result<bool, WorkerConnectionError> {
        use prisena_format_plugin_contract::native_job_event_prelude::Kind;
        use sha2::{Digest, Sha256};
        if Self::known_ordinary_snapshot_wait(state, raw)? {
            return Ok(false);
        }
        Self::source_ordinary_response(state, raw)?;
        if raw.kind == Kind::Ack {
            let pending = state
                .pending
                .get_mut(&raw.request)
                .ok_or(WorkerConnectionError::PermissionDenied)?;
            if pending.ordinary_ack_source.is_some() {
                return Err(WorkerConnectionError::PermissionDenied);
            }
            pending.ordinary_ack_source = Some(OrdinaryAckSource {
                job: raw.job.map(super::retirement::NativeId::new).transpose()?,
                prefix_sha256: Sha256::digest(prefix).into(),
                channel_ordinal: raw.channel_ordinal,
                reader_claimed: false,
            });
        }
        Ok(true)
    }
    fn source_check_ordinary(
        state: &ChannelState,
        raw: &prisena_format_plugin_contract::native_job_event_prelude::RawPrefix<'_>,
        prefix: &[u8],
    ) -> Result<(), WorkerConnectionError> {
        use prisena_format_plugin_contract::native_job_event_prelude::Kind;
        Self::source_ordinary_response(state, raw)?;
        if raw.kind == Kind::Ack
            && !state
                .pending
                .get(&raw.request)
                .and_then(|pending| pending.ordinary_ack_source.as_ref())
                .is_some_and(|source| {
                    source.channel_ordinal == raw.channel_ordinal && source.matches(prefix)
                })
        {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        Ok(())
    }
    fn start_reader<S: super::native_job_response::ResponseReader>(
        self: &Arc<Self>,
        actual: &WorkerConnection,
        mut stream: S,
    ) -> Result<(), WorkerConnectionError> {
        let inner = &actual.inner;
        let channel = self;
        let reader = Arc::clone(channel);
        let runtime = Arc::clone(&inner.runtime);
        let context = inner.call_context.clone();
        let stop = inner.monitor_stop.clone();
        let changes = Arc::clone(&inner.job_changes);
        let connection = Arc::downgrade(inner);
        // A thread, as for the lane monitors: the last connection runtime
        // reference must not be dropped inside that runtime.
        inner
            .native_host_threads
            .start(super::HostThreadRole::Jobs, move || {
                let ended = runtime.block_on(async {
                    loop {
                        let changed = reader.retirement_changed.notified();
                        tokio::pin!(changed);
                        changed.as_mut().enable();
                        let control_wait = match reader.drain_retirements(&connection) {
                            Ok(wait) => wait,
                            Err(error) => return Some(error),
                        };
                        let recheck = async {
                            if control_wait {
                                tokio::time::sleep(Duration::from_millis(25)).await;
                            } else {
                                std::future::pending::<()>().await;
                            }
                        };
                        let event = tokio::select! {
                            () = stop.cancelled() => return None,
                            () = changed => continue,
                            () = recheck => continue,
                            event=stream.next_event(&reader)=>event,
                        };
                        match event {
                            Ok(Some(event)) => match reader.deliver_incoming(event, &context) {
                                Ok(true) => changes.send_modify(|count| *count += 1),
                                Ok(false) => {}
                                Err(error) => return Some(error),
                            },
                            Ok(None) | Err(_) => return Some(WorkerConnectionError::WorkerLost),
                        }
                    }
                });
                // The channel ended without the Host retiring the lanes: fail the
                // connection before anyone waiting on the channel learns of it.
                if ended.is_some()
                    && let Some(connection) = connection.upgrade()
                {
                    connection
                        .live
                        .store(false, std::sync::atomic::Ordering::Release);
                    connection.retire_lanes();
                }
                reader.end(ended.unwrap_or(WorkerConnectionError::WorkerLost));
                changes.send_modify(|count| *count += 1);
            })?;
        Ok(())
    }

    pub(super) fn try_send_retained_current(
        &self,
        current: &super::retained_current::State,
        connection: &super::ConnectionInner,
    ) -> Result<bool, WorkerConnectionError> {
        let state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if state.ended.is_some() || state.physically_reaped {
            return Err(WorkerConnectionError::WorkerLost);
        }
        let lane = connection
            .descriptors
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        state.retained_currents.try_send(
            current,
            lane.as_ref()
                .ok_or(WorkerConnectionError::FailedPrecondition)?,
        )
    }
    pub(super) fn install_retained_current(
        &self,
        node: Box<dyn super::retained_current::Pending>,
    ) -> Result<
        (),
        (
            WorkerConnectionError,
            Box<dyn super::retained_current::Pending>,
        ),
    > {
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(_) => return Err((WorkerConnectionError::ProtocolFailure, node)),
        };
        if state.ended.is_some() || state.physically_reaped {
            return Err((WorkerConnectionError::WorkerLost, node));
        }
        state.retained_currents.install(node)?;
        drop(state);
        self.retirement_changed.notify_one();
        Ok(())
    }
    pub(super) fn install_retained_scope_keeper(
        &self,
        current: &super::retained_current::State,
        keeper: Box<dyn super::retained_current::NativeRetainedCurrentScopeKeeper>,
        wake_scope: bytes::native_funding::ScopeRef,
    ) -> Result<
        (),
        (
            WorkerConnectionError,
            Box<dyn super::retained_current::NativeRetainedCurrentScopeKeeper>,
        ),
    > {
        // Retention-only poisoned-lock recovery, never dispatch/retirement proof.
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state
            .retained_currents
            .install_scope_keeper(current, keeper, wake_scope)
    }
    pub(super) fn quarantine_retained_current(
        &self,
        node: Box<dyn super::retained_current::Pending>,
    ) {
        // Retention-only recovery: poison cannot discard an already paid owning
        // node, dispatch another request or claim any physical retirement.
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.retained_currents.quarantine(node);
        drop(state);
        self.retirement_changed.notify_one();
    }
    pub(super) fn install_retirement<S: super::retirement::NativeRetirementSink>(
        self: &Arc<Self>,
        prepared: &super::PreparedHostJob,
        node: Box<super::retirement::RetirementNode<S>>,
    ) -> Result<(), super::NativeRetirementInstallRefused<S>> {
        let state = self.state.lock();
        let mut state = match state {
            Ok(state) => state,
            Err(_) => {
                return Err(super::NativeRetirementInstallRefused {
                    error: WorkerConnectionError::ProtocolFailure,
                    node,
                });
            }
        };
        let error = state.ended.or(state
            .physically_reaped
            .then_some(WorkerConnectionError::WorkerLost));
        if let Some(error) = error {
            return Err(super::NativeRetirementInstallRefused { error, node });
        }
        if let Some(original) = prepared.native_preparation.as_ref()
            && let Err(error) = original.bind_event_retirement_route(
                super::native_job_reply::AliasRoute::new(Arc::downgrade(self), prepared.sequence()),
            )
        {
            return Err(super::NativeRetirementInstallRefused { error, node });
        }
        let result = state.retirements.install(node, prepared);
        drop(state);
        if result.is_ok() {
            self.retirement_changed.notify_one();
        }
        result
    }
    pub(super) fn install_format_retirement<S: super::retirement::NativeRetirementSink>(
        &self,
        job: &HostChannelJob,
        node: Box<super::retirement::RetirementNode<S>>,
    ) -> Result<super::NativeFormatRegistration, super::NativeRetirementInstallRefused<S>> {
        let state = self.state.lock();
        let mut state = match state {
            Ok(state) => state,
            Err(_) => {
                return Err(super::NativeRetirementInstallRefused {
                    error: WorkerConnectionError::ProtocolFailure,
                    node,
                });
            }
        };
        let error = state.ended.or(state
            .physically_reaped
            .then_some(WorkerConnectionError::WorkerLost));
        if let Some(error) = error {
            return Err(super::NativeRetirementInstallRefused { error, node });
        }
        if job
            .reader_supply_state
            .load(std::sync::atomic::Ordering::Acquire)
            != super::reader_delivery::SUPPLY_UNUSED
        {
            return Err(super::NativeRetirementInstallRefused {
                error: WorkerConnectionError::Conflict,
                node,
            });
        }
        let registration = state.retirements.install_format(node, job)?;
        drop(state);
        self.retirement_changed.notify_one();
        Ok(registration)
    }
    pub(super) fn take_never_supplied(
        &self,
        job: &HostChannelJob,
        original: &prisena_format_plugin_contract::reader_partition::FormatPartitionGrant,
    ) -> Result<super::retirement::Delivery, WorkerConnectionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        state.retirements.take_never_supplied(job, original)
    }
    pub(super) fn retire_never_attempted(
        &self,
        prepared: u64,
    ) -> Result<(), WorkerConnectionError> {
        let failure = WorkerConnectionError::ProtocolFailure;
        let mut state = self.state.lock().map_err(|_| failure)?;
        state.retirements.check_never_attempted(prepared)?;
        let mut failed = false;
        while let Some(delivery) = state.retirements.take_never_attempted(prepared)? {
            drop(state);
            failed |= delivery.finish().is_err();
            state = self.state.lock().map_err(|_| failure)?;
        }
        if failed { Err(failure) } else { Ok(()) }
    }
    pub(super) fn actual_reap(
        &self,
        actual: &WorkerConnection,
    ) -> Result<(), WorkerConnectionError> {
        let failure = WorkerConnectionError::ProtocolFailure;
        let mut state = self.state.lock().map_err(|_| failure)?;
        state.physically_reaped = true;
        self.actual_reaped
            .store(true, std::sync::atomic::Ordering::Release);
        state.retained_currents.reaped();
        state.retirements.reaped(actual)?;
        let error = state.ended.unwrap_or(WorkerConnectionError::WorkerLost);
        state.retirements.fail_native_views(error);
        while let Some(sender) = state.retirements.take_native_view_for_reap() {
            drop(state);
            drop(sender);
            state = self.state.lock().map_err(|_| failure)?;
        }

        let mut failed = false;
        while let Some(delivery) = state.retirements.take_native_observer_for_shutdown() {
            drop(state);
            failed |= delivery.finish_detached(false).is_err();
            state = self.state.lock().map_err(|_| failure)?;
        }
        while let Some(mut delivery) = state.retirements.take_delivery() {
            drop(state);
            failed |= delivery.deliver().is_err();
            state = self.state.lock().map_err(|_| failure)?;
            state.retirements.restore(delivery);
        }
        loop {
            let delivery = match state.retirements.take_complete() {
                Ok(Some(delivery)) => delivery,
                Ok(None) => break,
                Err(_) => {
                    failed = true;
                    break;
                }
            };
            drop(state);
            failed |= delivery.finish().is_err();
            state = self.state.lock().map_err(|_| failure)?;
        }
        // Each original role receives its own fact even if another sink fails.
        drop(state);
        self.end(WorkerConnectionError::WorkerLost);
        if failed { Err(failure) } else { Ok(()) }
    }
    pub(super) fn drain_retirements(
        &self,
        connection: &std::sync::Weak<super::ConnectionInner>,
    ) -> Result<bool, WorkerConnectionError> {
        self.drain_retirements_inner(
            connection,
            #[cfg(test)]
            None,
        )
    }
    fn drain_retirements_inner(
        &self,
        connection: &std::sync::Weak<super::ConnectionInner>,
        #[cfg(test)] before_receive: Option<&dyn Fn()>,
    ) -> Result<bool, WorkerConnectionError> {
        let failure = WorkerConnectionError::ProtocolFailure;
        let mut state = self.state.lock().map_err(|_| failure)?;
        let mut raw_ready = false;
        // DONTWAIT only, bounded per turn; never hold the native descriptor
        // mutex across an await, and never duplicate the lane or a right.
        let worker = super::WorkerConnection {
            inner: connection
                .upgrade()
                .ok_or(WorkerConnectionError::WorkerLost)?,
        };
        let connection = &worker.inner;
        let ended = || {
            connection
                .closing
                .load(std::sync::atomic::Ordering::Acquire)
                || !connection.live.load(std::sync::atomic::Ordering::Acquire)
                || connection.monitor_stop.is_cancelled()
        };
        if ended() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        {
            for _ in 0..8 {
                #[cfg(test)]
                if let Some(before_receive) = before_receive {
                    before_receive();
                }
                let process_base;
                let frame = {
                    let lane = connection.descriptors.lock().map_err(|_| failure)?;
                    // A process send's Frame stack has ended under this same
                    // lock. Its process-paid Frame working span can now hold
                    // the immutable expected tuple. The actual reply retains
                    // the existing reverse source and no second 512-byte copy.
                    const {
                        use prisena_format_plugin_contract::connection_control_base::Frame;
                        use std::alloc::Layout;
                        assert!(
                            Layout::new::<Option<Frame<'static>>>().size()
                                == Layout::new::<Frame<'static>>().size()
                        );
                        assert!(
                            Layout::new::<Option<Frame<'static>>>().align()
                                == Layout::new::<Frame<'static>>().align()
                        );
                    }
                    process_base = match worker.process_base_reply_expectation() {
                        Err(WorkerConnectionError::Conflict) => break,
                        result => result?,
                    };
                    match lane.as_ref() {
                        Some(lane) => {
                            crate::descriptor_lane::control_retired::receive_any_filtered(
                                lane,
                                |frame| {
                                    state
                                        .retirements
                                        .event_can_receive(frame, &connection.call_context)
                                        .map_err(|_| {
                                            std::io::Error::from(std::io::ErrorKind::InvalidData)
                                        })
                                },
                            )
                            .map_err(|_| {
                                // The explicit abort/connection-loss flag is
                                // published BEFORE socket shutdown. A read
                                // already in progress can observe its EOF/error
                                // before the driver's stop select is polled.
                                // This is loss, never a retirement/reap fact.
                                if ended() {
                                    WorkerConnectionError::WorkerLost
                                } else {
                                    failure
                                }
                            })?
                        }
                        None => None,
                    }
                };
                let Some(frame) = frame else {
                    break;
                };
                match frame {
                    crate::descriptor_lane::control_retired::ReverseFrame::Event(frame) => {
                        state
                            .retirements
                            .install_event(&frame, &connection.call_context)?;
                        raw_ready = true;
                    }
                    crate::descriptor_lane::control_retired::ReverseFrame::Retirement(frame) => {
                        state.retirements.reverse(&frame)?
                    }
                    crate::descriptor_lane::control_retired::ReverseFrame::Current(frame) => {
                        state.retained_currents.reverse(&frame)?
                    }
                    crate::descriptor_lane::control_retired::ReverseFrame::Metadata(frame) => {
                        state.retirements.metadata_reply(&frame)?
                    }
                    crate::descriptor_lane::control_retired::ReverseFrame::Base(frame) => {
                        use prisena_format_plugin_contract::connection_control_base as base;
                        {
                            let reply =
                                base::Frame::decode(&frame, 0, false).map_err(|_| failure)?;
                            if reply.preparation_owner == base::PreparationOwnerKind::ProcessStartup
                            {
                                let expected = process_base.as_ref().ok_or(failure)?;
                                worker.observe_process_base_reply(&reply, expected)?;
                                continue;
                            }
                        }
                        state.retirements.base_reply(&frame)?;
                    }
                }
            }
        }
        while let Some(mut delivery) = state.retirements.take_delivery() {
            drop(state);
            let result = delivery.deliver();
            state = self.state.lock().map_err(|_| failure)?;
            if state.physically_reaped {
                delivery.reaped()?;
            }
            state.retirements.restore(delivery);
            if result.is_err() && !state.physically_reaped {
                result?;
            }
        }
        while let Some(delivery) = state.retirements.take_complete()? {
            drop(state);
            delivery.finish()?;
            state = self.state.lock().map_err(|_| failure)?;
        }
        while let Some(node) = state.retained_currents.take_complete() {
            drop(state);
            node.finish()?;
            state = self.state.lock().map_err(|_| failure)?;
        }
        let waiting = state.retirements.control_wait() || state.retained_currents.pending();
        drop(state);
        if raw_ready && let Some(actual) = connection.native_generation.as_ref() {
            actual
                .control
                .notify_raw_read_ready()
                .map_err(|_| WorkerConnectionError::WorkerLost)?;
        }
        Ok(waiting)
    }
    pub(super) fn require_reader_retirement(
        &self,
        prepared: &super::PreparedHostJob,
    ) -> Result<(), WorkerConnectionError> {
        if matches!(
            prepared
                .request
                .source_authority
                .as_ref()
                .and_then(|s| s.scope.as_ref()),
            Some(
                prisena_format_plugin_contract::grpc_wire::source_authority::Scope::ReaderRange(_)
            )
        ) {
            self.state
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?
                .retirements
                .require(prepared.sequence())?;
        }
        Ok(())
    }

    /// Fail with the channel's ending once it has ended.
    pub(super) fn usable(&self) -> Result<(), WorkerConnectionError> {
        match self.state.lock() {
            Ok(state) => state.ended.map_or(Ok(()), Err),
            Err(_) => Err(WorkerConnectionError::ProtocolFailure),
        }
    }

    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn native_cleanup_runtime(&self) -> &Runtime {
        &self.runtime
    }

    #[cfg(feature = "hdfs-reader-test-barriers")]
    fn native_metadata_scope(
        &self,
        owner: &HostChannelJob,
    ) -> Result<bytes::native_funding::ScopeRef, WorkerConnectionError> {
        if !self.raw_mode()
            || owner.prepared_sequence == 0
            || !std::ptr::eq(self, Arc::as_ptr(&owner.channel))
        {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        let state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if state.ended.is_some() || state.physically_reaped {
            return Err(WorkerConnectionError::WorkerLost);
        }
        let (prepared, scope) = state
            .retirements
            .request_event_binding(None, Some(&owner.job_id))?
            .ok_or(WorkerConnectionError::PermissionDenied)?;
        if prepared != owner.prepared_sequence {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        Ok(scope)
    }

    #[cfg(feature = "hdfs-reader-test-barriers")]
    fn call_borrowed_release(
        &self,
        owner: &HostChannelJob,
        timeout: Duration,
    ) -> Result<super::native_metadata_cleanup::NativeJobReleasedConfirmation, WorkerConnectionError>
    {
        use super::native_metadata_cleanup as cleanup;
        use bytes::native_funding::{
            AllocationRequest, IpcCharge, SourceAllocationRequest, SourceOperation,
        };
        let scope = self.native_metadata_scope(owner)?;
        let succeeded_observed = owner.with_native_snapshot(|snapshot| {
            snapshot.is_some_and(|s| s.state == JobState::Succeeded as i32)
        })?;
        let layouts = cleanup::native_metadata_release_fact_requested_layouts();
        // SAFETY: fixed actual Released fact/carrier only. Its complete source
        // family was reserved in this original's event bank before metadata/Submit.
        let charge = scope
            .reserve_source_request(unsafe {
                SourceAllocationRequest::from_source(
                    SourceOperation::HostMetadataLifecycleCleanup,
                    AllocationRequest {
                        actual: &layouts,
                        ipc: IpcCharge::Control,
                    },
                )
            })
            .map_err(|_| WorkerConnectionError::CapacityExceeded)?;
        let (answer, request) = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            if state.ended.is_some() || state.physically_reaped {
                return Err(WorkerConnectionError::WorkerLost);
            }
            if state.pending.len() >= MAX_PENDING_REQUESTS {
                return Err(WorkerConnectionError::CapacityExceeded);
            }
            let (prepared, actual_scope) = state
                .retirements
                .request_event_binding(None, Some(&owner.job_id))?
                .ok_or(WorkerConnectionError::PermissionDenied)?;
            if prepared != owner.prepared_sequence || !actual_scope.is_same_scope(&scope) {
                return Err(WorkerConnectionError::PermissionDenied);
            }
            let request = state
                .next_request
                .checked_add(1)
                .ok_or(WorkerConnectionError::CapacityExceeded)?;
            let route =
                super::native_job_reply::AliasRoute::new(Arc::downgrade(&owner.channel), prepared);
            let frozen = super::native_job_request::freeze_borrowed_release(
                request,
                owner.connection.inner.call_context.connection_epoch,
                &owner.job_id,
                &scope,
                route,
            )?;
            let (reply, answer) = super::native_job_reply::native_channel(
                &scope,
                super::native_job_reply::AliasRoute::new(Arc::downgrade(&owner.channel), prepared),
            )?;
            state.pending.try_insert(
                request,
                Pending {
                    job: None,
                    borrowed_result_job: Some(super::retirement::NativeId::new(&owner.job_id)?),
                    reply,
                    outbound: Some(frozen.data),
                    registered_ready: true,
                    prepared: Some(prepared),
                    ordinary_ack_source: None,
                },
            )?;
            state.next_request = request;
            self.drain_ready_locked(&mut state)?;
            (answer, request)
        };
        // No settled-watch shortcut. Only this actual native response can mint
        // the fact; queueing, cancel, terminal and result-settled are insufficient.
        let answer =
            super::native_job_reply::wait(answer, &owner.connection.inner, &self.runtime, timeout)?;
        if !matches!(&answer.outcome, AnswerOutcome::Native(_)) || answer.submitted.is_some() {
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        if answer.outcome.disposition()? != AckDisposition::Released {
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        cleanup::NativeJobReleasedConfirmation::new(
            owner,
            request,
            succeeded_observed,
            scope,
            charge,
        )
    }

    fn call_borrowed_result(
        &self,
        owner: &HostChannelJob,
        reference: &ResultReference,
        acknowledge: bool,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        let timeout = owner.connection.control_timeout()?;
        let answer = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            if state.physically_reaped || state.ended.is_some() {
                return Err(WorkerConnectionError::WorkerLost);
            }
            if !self.raw_mode()
                || owner.prepared_sequence == 0
                || !std::ptr::eq(self, Arc::as_ptr(&owner.channel))
            {
                return Err(WorkerConnectionError::PermissionDenied);
            }
            if state.pending.len() >= MAX_PENDING_REQUESTS {
                return Err(WorkerConnectionError::CapacityExceeded);
            }
            let (prepared, scope) = state
                .retirements
                .request_event_binding(None, Some(&owner.job_id))?
                .ok_or(WorkerConnectionError::PermissionDenied)?;
            if prepared != owner.prepared_sequence {
                return Err(WorkerConnectionError::PermissionDenied);
            }
            let request = state
                .next_request
                .checked_add(1)
                .ok_or(WorkerConnectionError::CapacityExceeded)?;
            let route =
                super::native_job_reply::AliasRoute::new(Arc::downgrade(&owner.channel), prepared);
            let frozen = super::native_job_request::freeze_result_control(
                request,
                owner.connection.inner.call_context.connection_epoch,
                &owner.job_id,
                reference,
                acknowledge,
                &scope,
                route,
            )?;
            let (reply, answer) = super::native_job_reply::native_channel(
                &scope,
                super::native_job_reply::AliasRoute::new(Arc::downgrade(&owner.channel), prepared),
            )?;
            state.pending.try_insert(
                request,
                Pending {
                    job: None,
                    borrowed_result_job: Some(super::retirement::NativeId::new(&owner.job_id)?),
                    reply,
                    outbound: Some(frozen.data),
                    registered_ready: true,
                    prepared: Some(prepared),
                    ordinary_ack_source: None,
                },
            )?;
            state.next_request = request;
            self.drain_ready_locked(&mut state)?;
            answer
        };
        let answer =
            super::native_job_reply::wait(answer, &owner.connection.inner, &self.runtime, timeout)?;
        answer.outcome.disposition()
    }
    /// Send one request and wait up to `timeout` for its answer.
    pub(super) fn call(
        &self,
        body: job_request::Body,
        job: Option<String>,
        timeout: Duration,
        actual_view: &super::native_job_view::Receiver,
    ) -> Result<Answer, WorkerConnectionError> {
        self.call_inner(body, job, timeout, None, Some(actual_view))
    }

    pub(super) fn call_prepared_native_submit(
        &self,
        submit: &prisena_format_plugin_contract::grpc_wire::SubmitJobRequest,
        context: &CallContext,
        timeout: Duration,
        prepared: u64,
    ) -> Result<Answer, WorkerConnectionError> {
        if !self.raw_mode() || prepared == 0 {
            return Err(WorkerConnectionError::FailedPrecondition);
        }
        let connection = self
            .connection
            .upgrade()
            .ok_or(WorkerConnectionError::WorkerLost)?;
        if &connection.call_context != context {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        let answer = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            if let Some(error) = state.ended {
                return Err(error);
            }
            if state.physically_reaped {
                return Err(WorkerConnectionError::WorkerLost);
            }
            if state.pending.len() >= MAX_PENDING_REQUESTS {
                return Err(WorkerConnectionError::CapacityExceeded);
            }
            let request = state
                .next_request
                .checked_add(1)
                .ok_or(WorkerConnectionError::ProtocolFailure)?;
            state.retirements.request(prepared, request)?;
            let (id, scope) = state
                .retirements
                .request_event_binding(Some(prepared), None)?
                .ok_or(WorkerConnectionError::PermissionDenied)?;
            if id != prepared {
                return Err(WorkerConnectionError::PermissionDenied);
            }
            let slot = connection
                .job_channel
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            let actual = slot
                .as_ref()
                .filter(|channel| std::ptr::eq(Arc::as_ptr(channel), self))
                .ok_or(WorkerConnectionError::PermissionDenied)?;
            let route = super::native_job_reply::AliasRoute::new(Arc::downgrade(actual), prepared);
            drop(slot);
            let frozen = super::native_job_request::freeze_borrowed_submit(
                submit,
                context,
                request,
                &scope,
                route.clone(),
            )?;
            if frozen.registration.is_some() {
                return Err(WorkerConnectionError::ProtocolFailure);
            }
            let (reply, answer) = super::native_job_reply::native_channel(&scope, route)?;
            state.pending.try_insert(
                request,
                Pending {
                    job: None,
                    borrowed_result_job: None,
                    reply,
                    outbound: Some(frozen.data),
                    registered_ready: true,
                    prepared: Some(prepared),
                    ordinary_ack_source: None,
                },
            )?;
            state.next_request = request;
            self.drain_ready_locked(&mut state)?;
            answer
        };
        match super::native_job_reply::wait(answer, &connection, &self.runtime, timeout) {
            Ok(answer) => Ok(answer),
            Err(WorkerConnectionError::WorkerLost) => Err(self
                .usable()
                .err()
                .unwrap_or(WorkerConnectionError::WorkerLost)),
            Err(error) => Err(error),
        }
    }

    pub(super) fn call_prepared(
        &self,
        body: job_request::Body,
        timeout: Duration,
        prepared: u64,
    ) -> Result<Answer, WorkerConnectionError> {
        self.call_inner(body, None, timeout, Some(prepared), None)
    }

    fn call_inner(
        &self,
        body: job_request::Body,
        job: Option<String>,
        timeout: Duration,
        prepared: Option<u64>,
        actual_view: Option<&super::native_job_view::Receiver>,
    ) -> Result<Answer, WorkerConnectionError> {
        let (answer, registration) = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            if let Some(view) = actual_view {
                let view = view.borrow();
                if view.snapshot_ref().is_some_and(|snapshot| {
                    settled(snapshot)
                        && snapshot.job.as_ref().and_then(|job| job.job_id.as_deref())
                            == job.as_deref()
                }) {
                    let disposition = match &body {
                        job_request::Body::Cancel(_) => Some(AckDisposition::AlreadyApplied),
                        job_request::Body::Release(_) => Some(AckDisposition::Released),
                        _ => None,
                    };
                    drop(view);
                    if let Some(disposition) = disposition {
                        // SAME actual settled watch, checked under the enqueue
                        // state lock. Only raw Release still retires its real
                        // retained Worker classification record; never waits.
                        if matches!(&body, job_request::Body::Release(_))
                            && matches!(&self.requests, Requests::Raw(_))
                            && state.ended.is_none()
                            && !state.physically_reaped
                        {
                            let answer = self.request_locked(&mut state, body, job, None)?;
                            drop(state);
                            drop(answer);
                        }
                        return Ok(Answer {
                            outcome: AnswerOutcome::SettledNoop(disposition),
                            submitted: None,
                        });
                    }
                }
            }
            self.freeze_locked(&mut state, body, job, prepared)?
        };
        if let Some((request, frame, registration_id)) = registration {
            // Existing Bulk registration may wait. The ChannelState mutex has
            // been released, and synchronous Drop/control never enters here.
            let connection = self
                .connection
                .upgrade()
                .ok_or(WorkerConnectionError::WorkerLost)?;
            let connection = WorkerConnection { inner: connection };
            let result = connection
                .register_job_request(registration_id, frame)
                .and_then(|()| self.registration_ready(request));
            if let Err(error) = result {
                self.end(error);
                return Err(error);
            }
        }
        let connection = self
            .connection
            .upgrade()
            .ok_or(WorkerConnectionError::WorkerLost)?;
        match super::native_job_reply::wait(answer, &connection, &self.runtime, timeout) {
            Ok(answer) => Ok(answer),
            Err(WorkerConnectionError::WorkerLost) => Err(self
                .usable()
                .err()
                .unwrap_or(WorkerConnectionError::WorkerLost)),
            Err(error) => Err(error),
        }
    }

    fn release_handle_without_wait(
        &self,
        job: &HostChannelJob,
    ) -> Result<(), WorkerConnectionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if state.ended.is_some() || state.physically_reaped {
            return Ok(());
        }
        let answer = self.request_locked(
            &mut state,
            job_request::Body::Release(job.job.clone()),
            Some(job.job_id.clone()),
            None,
        )?;
        drop(state);
        drop(answer);
        Ok(())
    }
    fn raw_mode(&self) -> bool {
        matches!(self.requests, Requests::Raw(_))
    }

    /// Send one request; its answer arrives on the returned receiver.
    fn request(
        &self,
        body: job_request::Body,
        job: Option<String>,
    ) -> Result<super::native_job_reply::Receiver, WorkerConnectionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        self.request_locked(&mut state, body, job, None)
    }

    /// Number and send a request under the state lock, so request numbers
    /// increase in sending order.
    fn request_locked(
        &self,
        state: &mut ChannelState,
        body: job_request::Body,
        job: Option<String>,
        prepared: Option<u64>,
    ) -> Result<super::native_job_reply::Receiver, WorkerConnectionError> {
        let (answer, registration) = self.freeze_locked(state, body, job, prepared)?;
        if registration.is_some() {
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        Ok(answer)
    }
    fn freeze_locked(
        &self,
        state: &mut ChannelState,
        body: job_request::Body,
        job: Option<String>,
        prepared: Option<u64>,
    ) -> Result<FrozenReply, WorkerConnectionError> {
        if let Some(error) = state.ended {
            return Err(error);
        }
        if state.physically_reaped {
            return Err(WorkerConnectionError::WorkerLost);
        }
        if state.pending.len() >= MAX_PENDING_REQUESTS {
            return Err(WorkerConnectionError::CapacityExceeded);
        }
        let request = state
            .next_request
            .checked_add(1)
            .ok_or(WorkerConnectionError::ProtocolFailure)?;
        if let Some(prepared) = prepared {
            state.retirements.request(prepared, request)?;
        }
        let wire = JobRequest {
            request,
            body: Some(body),
        };
        let (outbound, registration) = match &self.requests {
            Requests::Ordinary(sender) => {
                sender
                    .send(wire)
                    .map_err(|_| WorkerConnectionError::WorkerLost)?;
                state.next_send = request;
                (None, None)
            }
            Requests::Raw(_) => {
                let connection = self
                    .connection
                    .upgrade()
                    .ok_or(WorkerConnectionError::WorkerLost)?;
                let native_binding = state
                    .retirements
                    .request_event_binding(prepared, job.as_deref())?;
                let native = native_binding.as_ref().map(|(_, scope)| scope.clone());
                let route = if let Some((id, _)) = native_binding.as_ref() {
                    let slot = connection
                        .job_channel
                        .lock()
                        .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
                    let actual = slot
                        .as_ref()
                        .filter(|actual| std::ptr::eq(Arc::as_ptr(actual), self))
                        .ok_or(WorkerConnectionError::PermissionDenied)?;
                    super::native_job_reply::AliasRoute::new(Arc::downgrade(actual), *id)
                } else {
                    super::native_job_reply::AliasRoute::ordinary()
                };
                let ticket = wire.body.as_ref().and_then(|body| match body {
                    job_request::Body::Submit(submit) => submit
                        .source_authority
                        .as_ref()
                        .and_then(super::source_descriptor_ticket),
                    _ => None,
                });
                let registration_id = (native.is_none() && job.is_none()).then(|| {
                    format!(
                        "job-request-{}-{request}",
                        connection.call_context.connection_epoch
                    )
                });
                let frozen = super::native_job_request::freeze(
                    &wire,
                    connection.call_context.connection_epoch,
                    job.as_deref(),
                    native.as_ref(),
                    native.as_ref().and(ticket),
                    registration_id.as_deref(),
                    route,
                )?;
                (
                    Some(frozen.data),
                    frozen
                        .registration
                        .map(|frame| (frame, registration_id.expect("ordinary registration id"))),
                )
            }
        };
        let (reply, answer) = if let Some((prepared_id, scope)) = state
            .retirements
            .request_event_binding(prepared, job.as_deref())?
        {
            let connection = self
                .connection
                .upgrade()
                .ok_or(WorkerConnectionError::WorkerLost)?;
            let slot = connection
                .job_channel
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            let actual = slot
                .as_ref()
                .filter(|channel| std::ptr::eq(Arc::as_ptr(channel), self))
                .ok_or(WorkerConnectionError::PermissionDenied)?;
            let route =
                super::native_job_reply::AliasRoute::new(Arc::downgrade(actual), prepared_id);
            drop(slot);
            drop(connection);
            super::native_job_reply::native_channel(&scope, route)?
        } else {
            super::native_job_reply::ordinary_channel()
        };
        state.pending.try_insert(
            request,
            Pending {
                job,
                borrowed_result_job: None,
                reply,
                outbound,
                registered_ready: registration.is_none(),
                prepared,
                ordinary_ack_source: None,
            },
        )?;
        state.next_request = request;
        self.drain_ready_locked(state)?;
        Ok((answer, registration.map(|(frame, id)| (request, frame, id))))
    }
    fn registration_ready(&self, request: u64) -> Result<(), WorkerConnectionError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if let Some(error) = state.ended {
            return Err(error);
        }
        if state.physically_reaped {
            return Err(WorkerConnectionError::WorkerLost);
        }
        let pending = state
            .pending
            .get_mut(&request)
            .ok_or(WorkerConnectionError::ProtocolFailure)?;
        if pending.registered_ready || pending.outbound.is_none() {
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        pending.registered_ready = true;
        self.drain_ready_locked(&mut state)
    }
    fn drain_ready_locked(&self, state: &mut ChannelState) -> Result<(), WorkerConnectionError> {
        loop {
            let request = state
                .next_send
                .checked_add(1)
                .ok_or(WorkerConnectionError::ProtocolFailure)?;
            let Some(pending) = state.pending.get_mut(&request) else {
                return Ok(());
            };
            if !pending.registered_ready {
                return Ok(());
            }
            let outbound = pending
                .outbound
                .take()
                .ok_or(WorkerConnectionError::ProtocolFailure)?;
            match &self.requests {
                Requests::Raw(sender) => sender.send(outbound)?,
                Requests::Ordinary(_) => return Err(WorkerConnectionError::ProtocolFailure),
            }
            state.next_send = request;
        }
    }
    pub(super) fn validate_ordinary_response(
        &self,
        raw: &prisena_format_plugin_contract::native_job_event_prelude::RawPrefix<'_>,
        prefix: &[u8],
    ) -> Result<(), WorkerConnectionError> {
        use prisena_format_plugin_contract::native_job_event_prelude::Kind;
        let mut state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if state.physically_reaped || state.ended.is_some() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        let prepared = match raw.kind {
            Kind::Ack => {
                let (&request, pending) = state
                    .pending
                    .first_key_value()
                    .ok_or(WorkerConnectionError::ProtocolFailure)?;
                if request != raw.request || pending.outbound.is_some() || !pending.registered_ready
                {
                    return Err(WorkerConnectionError::ProtocolFailure);
                }
                if let Some(named) = pending.named_job()
                    && raw.job != Some(named)
                {
                    return Err(WorkerConnectionError::ProtocolFailure);
                }
                state
                    .retirements
                    .request_event_scope(pending.prepared, pending.named_job())?
                    .is_some()
                    || pending.reply.has_native_source_route()
                    || state.retirements.has_native_request(raw.request)
            }
            Kind::Snapshot => {
                let job = raw.job.ok_or(WorkerConnectionError::ProtocolFailure)?;
                if !state.jobs.contains_key(job) {
                    return Err(WorkerConnectionError::ProtocolFailure);
                }
                state
                    .retirements
                    .request_event_scope(None, Some(job))?
                    .is_some()
            }
        };
        if prepared {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        Self::source_check_ordinary(&state, raw, prefix)?;
        if raw.kind == Kind::Ack {
            let source = state
                .pending
                .get_mut(&raw.request)
                .and_then(|pending| pending.ordinary_ack_source.as_mut())
                .ok_or(WorkerConnectionError::PermissionDenied)?;
            if source.reader_claimed {
                return Err(WorkerConnectionError::PermissionDenied);
            }
            source.reader_claimed = true;
        }
        Ok(())
    }

    pub(super) fn validate_raw_event_echo(
        &self,
        raw: &prisena_format_plugin_contract::native_job_event_prelude::RawPrefix<'_>,
        event: &JobEvent,
    ) -> Result<(), WorkerConnectionError> {
        use prisena_format_plugin_contract::native_job_event_prelude::Kind;
        match (&event.event, raw.kind) {
            (Some(job_event::Event::Ack(ack)), Kind::Ack)
                if ack.request == raw.request
                    && ack.job.as_ref().and_then(|job| job.job_id.as_deref()) == raw.job =>
            {
                Ok(())
            }
            (Some(job_event::Event::Snapshot(snapshot)), Kind::Snapshot)
                if snapshot.job.as_ref().and_then(|job| job.job_id.as_deref()) == raw.job =>
            {
                Ok(())
            }
            _ => Err(WorkerConnectionError::ProtocolFailure),
        }
    }
    pub(super) fn begin_native_response(
        &self,
        current: &bytes::Bytes,
        actual_stream: u32,
        raw: &prisena_format_plugin_contract::native_job_event_prelude::RawPrefix<'_>,
    ) -> Result<super::native_job_event::PaidRawBody, WorkerConnectionError> {
        use prisena_format_plugin_contract::native_job_event_prelude::Kind;
        let mut state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if state.physically_reaped || state.ended.is_some() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        match raw.kind {
            Kind::Ack => {
                let (&oldest, pending) = state
                    .pending
                    .first_key_value()
                    .ok_or(WorkerConnectionError::ProtocolFailure)?;
                if oldest != raw.request || pending.outbound.is_some() || !pending.registered_ready
                {
                    return Err(WorkerConnectionError::ProtocolFailure);
                }
                if pending.named_job().is_some_and(|job| raw.job != Some(job)) {
                    return Err(WorkerConnectionError::ProtocolFailure);
                }
            }
            Kind::Snapshot => {
                if !raw.job.is_some_and(|job| {
                    state.jobs.contains_key(job)
                        || state
                            .retirements
                            .request_event_scope(None, Some(job))
                            .ok()
                            .flatten()
                            .is_some()
                }) {
                    return Err(WorkerConnectionError::ProtocolFailure);
                }
            }
        }
        self.require_raw_stream(actual_stream)?;
        let (prepared, scope, hash) = state.retirements.claim_event(actual_stream, raw)?;
        if raw.kind == Kind::Ack {
            let pending = state
                .pending
                .get(&raw.request)
                .ok_or(WorkerConnectionError::ProtocolFailure)?;
            if let Some(job) = pending.named_job() {
                let actual = state
                    .retirements
                    .request_event_scope(None, Some(job))?
                    .ok_or(WorkerConnectionError::ProtocolFailure)?;
                if !scope.is_same_scope(&actual) {
                    return Err(WorkerConnectionError::PermissionDenied);
                }
            } else if pending.prepared != Some(prepared) {
                return Err(WorkerConnectionError::PermissionDenied);
            }
        }

        // Observes actual held byte backing only; it cannot repair unpaid h2
        // header/prefix stages or grant Source qualification. Reject None/any
        // foreign invoice BEFORE raw body allocation or copying.
        if current.is_empty() || !current.has_only_native_scope(&scope) {
            return Err(WorkerConnectionError::FailedPrecondition);
        }

        let payment = state.retirements.reserve_event_source(
            prepared,
            &super::native_job_event::NativeJobEventQuote::raw_body(),
        )?;
        let expected = super::native_job_event::ExpectedEvent {
            kind: raw.kind,
            request: raw.request,
            job: raw.job.map(super::retirement::NativeId::new).transpose()?,
        };
        // All original reserve/source callbacks are complete before construction;
        // release ChannelState before its real fixed Vec/Box constructors.
        drop(state);
        super::native_job_event::PaidRawBody::new(
            prepared,
            scope,
            hash,
            expected,
            raw.body_bytes as usize,
            payment,
        )
    }
    pub(super) fn reserve_native_response(
        &self,
        prepared: u64,
        quote: &super::native_job_event::NativeJobEventQuote<'_>,
    ) -> Result<bytes::native_funding::Charge, WorkerConnectionError> {
        let state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if state.physically_reaped || state.ended.is_some() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        state.retirements.reserve_event_source(prepared, quote)
    }
    pub(super) fn deliver_incoming(
        &self,
        event: super::native_job_response::IncomingEvent,
        context: &CallContext,
    ) -> Result<bool, WorkerConnectionError> {
        match event {
            super::native_job_response::IncomingEvent::Ordinary(event) => {
                self.deliver(event, context)
            }
            super::native_job_response::IncomingEvent::Native { prepared, event } => {
                self.deliver_native(prepared, event, context)
            }
        }
    }
    fn deliver_native(
        &self,
        prepared: u64,
        event: super::native_job_event::NativeOwnedEvent,
        context: &CallContext,
    ) -> Result<bool, WorkerConnectionError> {
        // Obtain only a routing Weak of this EXISTING actual channel before its
        // state lock. It creates no credit and cannot replace physical receipts.
        let weak = {
            let connection = self
                .connection
                .upgrade()
                .ok_or(WorkerConnectionError::WorkerLost)?;
            let slot = connection
                .job_channel
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            let channel = slot
                .as_ref()
                .filter(|channel| std::ptr::eq(Arc::as_ptr(channel), self))
                .ok_or(WorkerConnectionError::ProtocolFailure)?;
            Arc::downgrade(channel)
        };
        let mut state = self
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        // A paid body may have been decoded before end() took the state
        // lock. It cannot replace the accepted view's first known loss.
        if let Some(error) = state.ended.or(state
            .physically_reaped
            .then_some(WorkerConnectionError::WorkerLost))
        {
            return Err(error);
        }
        match event
            .event()
            .event
            .as_ref()
            .ok_or(WorkerConnectionError::ProtocolFailure)?
        {
            job_event::Event::Snapshot(snapshot) => {
                if !super::valid_job_snapshot_fields(snapshot, context) {
                    return Err(WorkerConnectionError::ProtocolFailure);
                }
                let old = state.retirements.publish_native_view(
                    prepared,
                    JobView {
                        snapshot: None,
                        native_event: Some(event),
                        lost: None,
                    },
                )?;
                state.retirements.complete_event(prepared)?;
                let delivery = state.retirements.take_native_observer(prepared);
                drop(state);
                drop(old);
                if let Some(delivery) = delivery {
                    self.finish_native_observer_delivery(delivery)?;
                }
                self.retirement_changed.notify_one();
                self.notify_raw_reader_after_publication()?;
                Ok(true)
            }
            job_event::Event::Ack(ack) => {
                let (&oldest, pending) = state
                    .pending
                    .first_key_value()
                    .ok_or(WorkerConnectionError::ProtocolFailure)?;
                if ack.request != oldest || pending.outbound.is_some() || !pending.registered_ready
                {
                    return Err(WorkerConnectionError::ProtocolFailure);
                }
                let named = pending.named_job();
                let answered = ack.job.as_ref().and_then(|job| job.job_id.as_deref());
                let accepted = match ack
                    .outcome
                    .as_ref()
                    .ok_or(WorkerConnectionError::ProtocolFailure)?
                {
                    job_ack::Outcome::Accepted(accepted) => {
                        if AckDisposition::try_from(accepted.disposition)
                            .ok()
                            .is_none_or(|disposition| disposition == AckDisposition::Unspecified)
                        {
                            return Err(WorkerConnectionError::ProtocolFailure);
                        }
                        true
                    }
                    job_ack::Outcome::Rejected(rejected) => {
                        if Code::from(rejected.code) == Code::Ok {
                            return Err(WorkerConnectionError::ProtocolFailure);
                        }
                        false
                    }
                };
                let submitted = if named.is_none() && accepted {
                    let job = answered
                        .filter(|job| valid_wire_id(job, 128))
                        .ok_or(WorkerConnectionError::ProtocolFailure)?;
                    // Actual Source-private publication quote; Core retains a
                    // data-only SAME-original loan, not a self-owned Charge.
                    let scope = state
                        .retirements
                        .prepare_native_publication(prepared, job)?;
                    drop(state);
                    let (sender, receiver) =
                        unsafe { super::native_job_view::native_channel(&scope, weak, prepared) };
                    let job_id = job.to_owned(); // prior SAME-original exact String quote
                    state = self
                        .state
                        .lock()
                        .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
                    // Recheck original same slot and original before publishing.
                    if state.physically_reaped
                        || state
                            .pending
                            .first_key_value()
                            .is_none_or(|(&request, pending)| {
                                request != oldest || pending.named_job().is_some()
                            })
                    {
                        drop(state);
                        drop(sender);
                        drop(receiver);
                        return Err(WorkerConnectionError::WorkerLost);
                    }
                    if let Err((error, sender)) =
                        state.retirements.install_native_view(prepared, sender)
                    {
                        drop(state);
                        drop(sender);
                        drop(receiver);
                        return Err(error);
                    }
                    state.retirements.ack(oldest, Some(&job_id))?;
                    Some((job_id, receiver))
                } else {
                    if named.is_some() && answered != named || named.is_none() && answered.is_some()
                    {
                        return Err(WorkerConnectionError::ProtocolFailure);
                    }
                    if named.is_none() {
                        state.retirements.ack(oldest, None)?;
                    }
                    None
                };
                let pending = state
                    .pending
                    .remove(&oldest)
                    .ok_or(WorkerConnectionError::ProtocolFailure)?;
                state.retirements.complete_event(prepared)?;
                drop(state);
                // Native DTO/Source owner and oneshot failure/abandonment deep
                // drop happen outside all channel/watch/funding locks.
                let answer = Answer {
                    outcome: AnswerOutcome::Native(event),
                    submitted,
                };
                if let Err(answer) = pending.reply.send(answer)
                    && let Some((job, view)) = answer.submitted
                {
                    let release = job_request::Body::Release(JobReference {
                        job_id: Some(job.clone()),
                    });
                    let result = self.request(release, Some(job));
                    drop(view);
                    drop(answer.outcome);
                    result?;
                }
                self.retirement_changed.notify_one();
                self.notify_raw_reader_after_publication()?;
                Ok(false)
            }
        }
    }
    #[inline(never)]
    pub(super) fn native_view_physically_dropped(
        &self,
        prepared: u64,
    ) -> Option<Box<dyn super::native_job_event::NativeJobEventFinalizerWork>> {
        if !self
            .actual_reaped
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return None;
        }
        // Scope count/Weak are not credit. The REAL scope/keeper/Node/metadata
        // finalizers run only after actual epoch reap and return their one
        // original Work token to the caller, never drop it in this live frame.
        loop {
            let delivery = {
                let mut state = match self.state.lock() {
                    Ok(state) => state,
                    Err(_) => return None,
                };
                if !state.physically_reaped {
                    return None;
                }
                match state.retirements.take_complete_for_prepared(prepared) {
                    Ok(delivery) => delivery,
                    Err(error) => {
                        drop(state);
                        self.end(error);
                        return None;
                    }
                }
            };
            let delivery = delivery?;
            match delivery.finish_with_work() {
                Ok(Some(work)) => return Some(work),
                Ok(None) => {}
                Err(error) => {
                    self.end(error);
                    return None;
                }
            }
        }
    }

    /// Apply one Worker event: whether it was a snapshot. An error is a
    /// protocol failure that ends the channel.
    fn deliver(
        &self,
        event: JobEvent,
        context: &CallContext,
    ) -> Result<bool, WorkerConnectionError> {
        let failure = WorkerConnectionError::ProtocolFailure;
        let mut state = self.state.lock().map_err(|_| failure)?;
        if state.physically_reaped {
            return Err(WorkerConnectionError::WorkerLost);
        }
        match event.event.ok_or(failure)? {
            job_event::Event::Ack(acknowledgement) => {
                // Answers arrive in request order. The request stays pending
                // until its answer proves valid, so a protocol failure fails
                // the connection before its requester learns of it.
                let (&oldest, pending) = state.pending.first_key_value().ok_or(failure)?;
                if acknowledgement.request != oldest {
                    return Err(failure);
                }
                let named = pending.job.clone();
                let outcome = match acknowledgement.outcome.ok_or(failure)? {
                    job_ack::Outcome::Accepted(accepted) => {
                        decode_ack(accepted.clone())?;
                        Ok(accepted)
                    }
                    job_ack::Outcome::Rejected(rejected) => match Code::from(rejected.code) {
                        Code::Ok => return Err(failure),
                        code => Err(Status::new(code, rejected.message)),
                    },
                };
                let answered = acknowledgement.job.and_then(|job| job.job_id);
                let submitted = match (&named, &outcome) {
                    (None, Ok(_)) => Some(
                        answered
                            .filter(|job_id| {
                                valid_wire_id(job_id, 128) && !state.jobs.contains_key(job_id)
                            })
                            .ok_or(failure)?,
                    ),
                    (None, Err(_)) if answered.is_some() => return Err(failure),
                    (Some(named), _) if answered.as_ref() != Some(named) => return Err(failure),
                    _ => None,
                };
                // Bind the actual authenticated accepted Job before replying,
                // publishing any view or allowing an early retirement fact.
                if named.is_none() {
                    state.retirements.ack(oldest, submitted.as_deref())?;
                }
                let pending = state.pending.remove(&oldest).ok_or(failure)?;
                // A released Job sends no further snapshot.
                if let Some(named) = &named
                    && outcome.as_ref().is_ok_and(|accepted| {
                        accepted.disposition == AckDisposition::Released as i32
                    })
                {
                    state.jobs.remove(named);
                }
                let submitted = submitted.map(|job_id| {
                    let (view, receiver) = watch::channel(JobView::default());
                    state.jobs.insert(job_id.clone(), view);
                    (job_id, super::native_job_view::Receiver::ordinary(receiver))
                });
                let abandoned = submitted.as_ref().map(|(job_id, _)| job_id.clone());
                if pending
                    .reply
                    .send(Answer {
                        outcome: AnswerOutcome::Ordinary(outcome),
                        submitted,
                    })
                    .is_err()
                    && let Some(job_id) = abandoned
                {
                    // Its submitter stopped waiting: give the Job up.
                    let release = job_request::Body::Release(JobReference {
                        job_id: Some(job_id.clone()),
                    });
                    self.request_locked(&mut state, release, Some(job_id), None)?;
                }
                drop(state);
                self.notify_raw_reader_after_publication()?;
                Ok(false)
            }
            job_event::Event::Snapshot(snapshot) => {
                let job_id = snapshot
                    .job
                    .as_ref()
                    .and_then(|job| job.job_id.clone())
                    .ok_or(failure)?;
                let view = state.jobs.get(&job_id).ok_or(failure)?;
                if !valid_job_snapshot(&snapshot, context) {
                    return Err(failure);
                }
                let settled = settled(&snapshot);
                view.send_replace(JobView::ordinary_snapshot(*snapshot));
                if settled {
                    state.jobs.remove(&job_id);
                }
                drop(state);
                self.notify_raw_reader_after_publication()?;
                Ok(true)
            } // Reserved old3–6 fields decode with no event and are rejected by
              // event.event.ok_or above; no compatibility/refund route exists.
        }
    }

    /// The channel ended: fail every waiting request and every unsettled
    /// Job's view.
    pub(super) fn end(&self, error: WorkerConnectionError) {
        let (error, pending, jobs, unopened_raw) = match self.state.lock() {
            Ok(mut state) => {
                let error = *state.ended.get_or_insert(error);
                state.retirements.fail_native_views(error);
                (
                    error,
                    std::mem::take(&mut state.pending),
                    std::mem::take(&mut state.jobs),
                    state.unopened_raw.take(),
                )
            }
            Err(_) => return,
        };
        drop(pending);
        drop(unopened_raw);
        for (_, view) in jobs {
            view.send_modify(|view| view.lost = Some(error));
        }
        loop {
            let delivery = match self.state.lock() {
                Ok(mut state) => state.retirements.take_native_observer_for_shutdown(),
                Err(_) => return,
            };
            let Some(delivery) = delivery else {
                break;
            };
            let _ = delivery.finish_detached(false);
        }
    }
}

// SAFETY: this is the SAME existing JobChannel/source registry. The weak
// extension never supplies principal; fixed stage is genuine prior-original
// paid, full144/1024 are canonical before Bound, and Reader claims it once.
unsafe impl tonic::transport::server::NativeRawReadResolver for JobChannel {
    fn adopt_raw_staging(
        &self,
        proof: &tonic::transport::server::NativeRawReadStageProof,
    ) -> Result<
        Option<tonic::transport::server::NativeRawStagePriorCustody>,
        tonic::transport::server::NativeCurrentReadError,
    > {
        let inner = self
            .connection
            .upgrade()
            .ok_or(tonic::transport::server::NativeCurrentReadError)?;
        let actual = WorkerConnection { inner };
        actual
            .adopt_native_raw_staging_original(proof)
            .map_err(|_| tonic::transport::server::NativeCurrentReadError)
    }
    fn prepare_raw_prefix(
        &self,
        stream: u32,
        kind: tonic::transport::server::NativeRawPrefixKind,
        prefix: &[u8],
    ) -> Result<
        tonic::transport::server::NativeRawPrefixScope,
        tonic::transport::server::NativeCurrentReadError,
    > {
        use prisena_format_plugin_contract::native_job_event_prelude::{RawClass, RawPrefix};
        use tonic::transport::server::{
            NativeCurrentReadError as X, NativeRawPrefixKind as K, NativeRawPrefixScope as S,
        };
        if kind != K::Response {
            return Err(X);
        }
        self.bind_raw_stream(stream).map_err(|_| X)?;
        let raw = RawPrefix::decode(prefix).map_err(|_| X)?;
        let mut state = self.state.lock().map_err(|_| X)?;
        if state.physically_reaped
            || state.ended.is_some()
            || raw.channel_ordinal != state.raw_last_prepared_ordinal.checked_add(1).ok_or(X)?
        {
            return Err(X);
        }
        let selected = match raw.class {
            RawClass::RegisteredOrdinary => {
                if !Self::source_prepare_ordinary(&mut state, &raw, prefix).map_err(|_| X)? {
                    return Ok(S::SourcePending);
                }
                S::RegisteredOrdinary
            }
            RawClass::Native => {
                let initial_prepared = if raw.kind
                    == prisena_format_plugin_contract::native_job_event_prelude::Kind::Ack
                {
                    let pending = state.pending.get(&raw.request).ok_or(X)?;
                    if pending.outbound.is_some()
                        || !pending.registered_ready
                        || pending.named_job().is_some_and(|job| raw.job != Some(job))
                    {
                        return Err(X);
                    }
                    if pending.named_job().is_none() && pending.prepared.is_none() {
                        return Err(X);
                    }
                    pending.prepared
                } else {
                    None
                };
                match state
                    .retirements
                    .prepare_event(stream, &raw, initial_prepared)
                    .map_err(|_| X)?
                {
                    Some(scope) => S::Bound(scope),
                    None => return Ok(S::SourcePending),
                }
            }
        };
        state.raw_last_prepared_ordinal = raw.channel_ordinal;
        Ok(selected)
    }
    fn check_raw_message_current(
        &self,
        stream: u32,
        kind: tonic::transport::server::NativeRawPrefixKind,
        prefix: &[u8],
        expected: Option<&bytes::native_funding::ScopeRef>,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use prisena_format_plugin_contract::native_job_event_prelude::{RawClass, RawPrefix};
        use tonic::transport::server::{NativeCurrentReadError as X, NativeRawPrefixKind as K};
        if kind != K::Response {
            return Err(X);
        }
        self.require_raw_stream(stream).map_err(|_| X)?;
        let raw = RawPrefix::decode(prefix).map_err(|_| X)?;
        let state = self.state.lock().map_err(|_| X)?;
        if state.physically_reaped
            || state.ended.is_some()
            || raw.channel_ordinal != state.raw_last_prepared_ordinal
        {
            return Err(X);
        }
        match (raw.class, expected) {
            (RawClass::RegisteredOrdinary, None) => {
                Self::source_check_ordinary(&state, &raw, prefix).map_err(|_| X)
            }
            (RawClass::Native, Some(scope)) => state
                .retirements
                .check_event_source(stream, &raw, scope)
                .map_err(|_| X),
            _ => Err(X),
        }
    }
}

/// A Job submitted on a connection's Job channel: the latest snapshot the
/// Worker pushed, and the requests that steer the Job. Dropping the handle
/// before the Job settles releases it.
pub struct HostChannelJob {
    pub(super) connection: WorkerConnection,
    pub(super) channel: Arc<JobChannel>,
    pub(super) job: JobReference,
    pub(super) job_id: String,
    pub(super) view: super::native_job_view::Receiver,
    pub(super) released: bool,
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) native_release_state: std::sync::atomic::AtomicU8,
    // Native Host preparation identity, never an id echoed by the Worker.
    pub(super) prepared_sequence: u64,
    // Distinct terminal unused cleanup can never masquerade as dispatch.
    pub(super) reader_supply_state: std::sync::atomic::AtomicU8,
}

impl HostChannelJob {
    /// Install one already fully original-paid native push owner on this SAME
    /// actual canonical OpenImport Job. Refusal returns the SAME affine owner.
    /// Success transfers ownership; an unknown first callback failure poisons
    /// its original and ends the connection, never refunds or recreates it.
    /// # Safety
    /// Caller proves the observer's complete source/capture/working prepayment
    /// and same actual Job/original binding. This is not a generic observer hub
    /// or a way to acquire Source/Reader qualification from a wire ID.
    pub unsafe fn install_native_snapshot_observer(
        &self,
        observer: Box<dyn super::native_job_snapshot_observer::NativeJobSnapshotObserver>,
    ) -> Result<(), super::native_job_snapshot_observer::NativeJobSnapshotObserverInstallRefused>
    {
        self.channel.install_native_observer(self, observer)
    }
    /// Detachment's disposition is not physical credit: InFlight only marks
    /// this SAME slot closing; its sole callback destroys outside locks on
    /// return. The observer's consuming destroy owns its physical completion.
    pub fn detach_native_snapshot_observer(
        &self,
    ) -> Result<
        super::native_job_snapshot_observer::NativeJobSnapshotObserverDetach,
        WorkerConnectionError,
    > {
        self.channel.detach_native_observer(self.prepared_sequence)
    }
    /// Native object identity, not a Worker id/epoch echoed in a request.
    /// This observes no balance and grants no source or Reader readiness.
    pub fn belongs_to_connection(&self, connection: &WorkerConnection) -> bool {
        Arc::ptr_eq(&self.connection.inner, &connection.inner)
    }

    pub fn was_submitted_from(&self, prepared: &super::PreparedHostJob) -> bool {
        self.prepared_sequence == prepared.sequence()
            && std::sync::Weak::ptr_eq(
                &prepared.connection,
                &Arc::downgrade(&self.connection.inner),
            )
    }

    pub fn job(&self) -> &JobReference {
        &self.job
    }

    /// The latest snapshot the Worker pushed. A handle has one from the
    /// moment `submit_on_channel` returns it.
    pub fn snapshot(&self) -> Option<JobSnapshot> {
        self.view.borrow().snapshot.clone()
    }

    /// The latest snapshot, unless the connection was lost before the Job
    /// settled. A settled Job keeps its last snapshot.
    pub fn current(&self) -> Result<Option<JobSnapshot>, WorkerConnectionError> {
        let view = self.view.borrow();
        if let Some(error) = view.lost {
            return Err(error);
        }
        // The channel may not have noticed a connection the Host already
        // fenced.
        if !self.connection.is_live() && !view.snapshot_ref().is_some_and(settled) {
            return Err(WorkerConnectionError::WorkerLost);
        }
        if view.native_event.is_some() {
            return Err(WorkerConnectionError::FailedPrecondition);
        }
        Ok(view.snapshot.clone())
    }

    /// Observe the SAME actually pushed snapshot under its existing watch
    /// borrow, without cloning DTOs/strings/Vecs or allocating a carrier.
    /// Connection/loss/settled rules are identical to `current`. The higher
    /// ranked callback cannot return a reference into the temporary watch Ref.
    /// Caller must fund any owned projection BEFORE constructing it, and must
    /// not wait/reenter this Job/channel while holding the synchronous borrow.
    /// This seam provides no Source/profile, decoder payment or new event stream.
    pub fn with_native_snapshot<T>(
        &self,
        inspect: impl for<'view> FnOnce(Option<&'view JobSnapshot>) -> T,
    ) -> Result<T, WorkerConnectionError> {
        let view = self.view.borrow();
        if let Some(error) = view.lost {
            return Err(error);
        }
        if !self.connection.is_live() && !view.snapshot_ref().is_some_and(settled) {
            return Err(WorkerConnectionError::WorkerLost);
        }
        Ok(inspect(view.snapshot_ref()))
    }

    /// Two short visits may compare the real native source stamp and selected
    /// actual acknowledged policy, releasing watch Ref between quote/admission
    /// and exact paid copy. No finance/channel reentry under callback.
    pub fn with_native_snapshot_source<T>(
        &self,
        inspect: impl for<'view> FnOnce(
            Option<(
                &'view super::native_job_event::NativeSnapshotStamp,
                &'view JobSnapshot,
                super::native_result_policy::NativeSelectedCallPolicy,
            )>,
        ) -> T,
    ) -> Result<T, WorkerConnectionError> {
        if self.prepared_sequence == 0 || !self.channel.raw_mode() {
            return Err(WorkerConnectionError::FailedPrecondition);
        }
        let (revision, policy) = self.connection.call_policy_snapshot()?;
        let selected =
            super::native_result_policy::NativeSelectedCallPolicy::from_actual_acknowledged_source(
                revision, policy,
            );
        let view = self.view.borrow();
        if let Some(error) = view.lost {
            return Err(error);
        }
        if !self.connection.is_live() && !view.snapshot_ref().is_some_and(settled) {
            return Err(WorkerConnectionError::WorkerLost);
        }
        let value =
            view.native_event
                .as_ref()
                .and_then(|event| match event.event().event.as_ref() {
                    Some(job_event::Event::Snapshot(snapshot))
                        if event.stamp().is_for_prepared(self.prepared_sequence) =>
                    {
                        Some((event.stamp(), snapshot.as_ref(), selected))
                    }
                    _ => None,
                });
        Ok(inspect(value))
    }
    /// Whether the Worker sent the Job's last snapshot: the Job finished and
    /// has no result left to claim or discard.
    pub fn settled(&self) -> bool {
        self.view.borrow().snapshot_ref().is_some_and(settled)
    }

    /// Wait up to `timeout` for a snapshot newer than the last this handle
    /// saw; whether one arrived. Fails with the channel's loss if the
    /// channel ended before the Job settled.
    pub fn wait_changed(&mut self, timeout: Duration) -> Result<bool, WorkerConnectionError> {
        let runtime = Arc::clone(&self.channel.runtime);
        let outcome =
            runtime.block_on(async { tokio::time::timeout(timeout, self.view.changed()).await });
        self.observe(outcome.ok().map(|changed| changed.is_ok()))
    }

    /// Wait for a snapshot newer than the last this handle saw; `false` once
    /// none can arrive (the Job settled or was released).
    pub async fn changed(&mut self) -> Result<bool, WorkerConnectionError> {
        let changed = self.view.changed().await.is_ok();
        self.observe(Some(changed))
    }

    fn observe(&mut self, changed: Option<bool>) -> Result<bool, WorkerConnectionError> {
        if let Some(error) = self.view.borrow_and_update().lost {
            return Err(error);
        }
        Ok(changed == Some(true))
    }

    pub fn supply_credentials(
        &self,
        mut request: SupplyCredentialsRequest,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        request.context = Some(self.connection.inner.call_context.clone());
        request.job = Some(self.job.clone());
        let timeout = self.connection.control_timeout()?;
        let outcome = self.call(job_request::Body::Credentials(request), timeout)?;
        outcome.disposition()
    }

    /// Cancel the Job; one that settled ignores it.
    pub fn cancel(&self) -> Result<AckDisposition, WorkerConnectionError> {
        self.cancel_inner(
            #[cfg(test)]
            None,
        )
    }
    fn cancel_inner(
        &self,
        #[cfg(test)] before_enqueue: Option<&dyn Fn()>,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        if self.settled() {
            return Ok(AckDisposition::AlreadyApplied);
        }
        let nonce = format!(
            "cancel-{}",
            random_nonce().map_err(|_| WorkerConnectionError::InvalidConfiguration)?
        );
        let request = CancelJobRequest {
            context: Some(self.connection.inner.call_context.clone()),
            job: Some(self.job.clone()),
            cancellation_nonce: Some(nonce),
        };
        let timeout = self.connection.control_timeout()?;
        #[cfg(test)]
        if let Some(before_enqueue) = before_enqueue {
            before_enqueue();
        }
        let disposition = match self
            .call(job_request::Body::Cancel(request), timeout)?
            .disposition()
        {
            Ok(disposition) => disposition,
            Err(error) => {
                return match error {
                    error @ (WorkerConnectionError::InvalidRequest
                    | WorkerConnectionError::Conflict
                    | WorkerConnectionError::NotFound
                    | WorkerConnectionError::FailedPrecondition
                    | WorkerConnectionError::PermissionDenied) => Err(error),
                    _ => Err(self.fail()),
                };
            }
        };
        // A Job that settled meanwhile may already be gone.
        if matches!(
            disposition,
            AckDisposition::Fenced | AckDisposition::AlreadyApplied | AckDisposition::NotFound
        ) {
            Ok(disposition)
        } else {
            Err(self.fail())
        }
    }

    pub fn native_acknowledge_result(
        &self,
        reference: &ResultReference,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        self.native_result_control(reference, true)
    }
    pub fn native_discard_result(
        &self,
        reference: &ResultReference,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        self.native_result_control(reference, false)
    }
    fn native_result_control(
        &self,
        reference: &ResultReference,
        acknowledge: bool,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        if self.prepared_sequence == 0
            || !self.channel.raw_mode()
            || reference.context.as_ref() != Some(&self.connection.inner.call_context)
            || reference.job.as_ref().and_then(|job| job.job_id.as_deref())
                != Some(self.job_id.as_str())
            || reference
                .result_id
                .as_deref()
                .is_none_or(|id| !valid_wire_id(id, 128))
            || reference.object_sha256.len() != 32
            || reference.call_policy.is_none()
        {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        // The policy mustbe the independently owned source-issued snapshot;
        // None cannot become default/current policy viaordinary attach/clone.
        self.channel
            .call_borrowed_result(self, reference, acknowledge)
    }
    /// Wait on one fixed source-owned metadata test edge with the SAME known
    /// Job's already issued event bank. No new Task/Scope/current is created.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub fn native_wait_metadata_lifecycle(
        &self,
        signal: &super::native_metadata_cleanup::NativeMetadataLifecycleSignal,
        changed: &tokio::sync::Notify,
        phase: super::native_metadata_cleanup::NativeMetadataLifecyclePhase,
        timeout: Duration,
    ) -> Result<(), WorkerConnectionError> {
        let scope = self.channel.native_metadata_scope(self)?;
        super::native_metadata_cleanup::wait(self, scope, signal, changed, phase, timeout)
    }
    /// Release this exact native source's Job without cloning its DTO/ID,
    /// waiting for the actual Worker Released answer (including result/Session
    /// destruction). This does not consume a naked Job or create a Source.
    /// On any unknown result the caller must retain its actual Job/original
    /// obligation; neither timeout nor a settled snapshot is a confirmation.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub fn native_release_confirmed(
        &self,
        timeout: Duration,
    ) -> Result<super::native_metadata_cleanup::NativeJobReleasedConfirmation, WorkerConnectionError>
    {
        use std::sync::atomic::Ordering;
        // Validate the real canonical native route before burning the one-shot.
        drop(self.channel.native_metadata_scope(self)?);
        self.native_release_state
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| WorkerConnectionError::Conflict)?;
        match self.channel.call_borrowed_release(self, timeout) {
            Ok(proof) => {
                self.native_release_state.store(2, Ordering::Release);
                Ok(proof)
            }
            Err(error) => {
                self.native_release_state.store(3, Ordering::Release);
                Err(error)
            }
        }
    }
    /// Fence the existing epoch after an unconfirmed native cleanup. This is
    /// not a Released receipt or permission to return unresolved source debt.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub fn fence_native_cleanup_epoch(&self) {
        self.connection.fail_protocol();
    }
    /// Claim the fetched result, as `WorkerConnection::acknowledge_result`.
    pub fn acknowledge_result(
        &self,
        reference: ResultReference,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        self.settle_result(reference, true)
    }

    /// Discard the result, as `WorkerConnection::discard_result`.
    pub fn discard_result(
        &self,
        reference: ResultReference,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        self.settle_result(reference, false)
    }

    fn settle_result(
        &self,
        mut reference: ResultReference,
        acknowledge: bool,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        reference.context = Some(self.connection.inner.call_context.clone());
        let call_policy = self.connection.attach_call_policy(&mut reference)?;
        let body = if acknowledge {
            job_request::Body::Acknowledge(reference)
        } else {
            job_request::Body::Discard(reference)
        };
        let outcome = self.call(
            body,
            Duration::from_secs(call_policy.control_timeout_seconds),
        )?;
        outcome.disposition()
    }

    /// Give the Job up and wait for the Worker to confirm: it cancels the Job
    /// if unfinished, discards its available result, and sends no more
    /// snapshots. A settled Job has nothing to give up.
    pub fn release(mut self) -> Result<(), WorkerConnectionError> {
        self.released = true;
        if self.settled() {
            if self.channel.raw_mode() && self.channel.release_handle_without_wait(&self).is_err() {
                self.connection.fail_protocol();
            }
            return Ok(());
        }
        let timeout = self.connection.control_timeout()?;
        let outcome = self.call(job_request::Body::Release(self.job.clone()), timeout)?;
        match outcome.disposition()? {
            AckDisposition::Released => Ok(()),
            _ => Err(self.fail()),
        }
    }

    pub(super) fn call(
        &self,
        body: job_request::Body,
        timeout: Duration,
    ) -> Result<AnswerOutcome, WorkerConnectionError> {
        match self
            .channel
            .call(body, Some(self.job_id.clone()), timeout, &self.view)
        {
            Ok(answer) => Ok(answer.outcome),
            Err(error @ WorkerConnectionError::ControlTimeout) => {
                self.connection.fail_protocol();
                Err(error)
            }
            Err(error) => Err(error),
        }
    }

    fn fail(&self) -> WorkerConnectionError {
        self.connection.fail_protocol();
        WorkerConnectionError::WorkerLost
    }
}

impl Drop for HostChannelJob {
    fn drop(&mut self) {
        let unsettled = {
            let view = self.view.borrow();
            view.lost.is_none() && !view.snapshot_ref().is_some_and(settled)
        };
        #[cfg(feature = "hdfs-reader-test-barriers")]
        let native_state = self
            .native_release_state
            .load(std::sync::atomic::Ordering::Acquire);
        #[cfg(feature = "hdfs-reader-test-barriers")]
        if matches!(native_state, 1 | 3) {
            // No duplicate unfunded DTO release following an unknown native
            // request. The existing failed epoch retains its source originals
            // through actual reap; this does not manufacture a confirmation.
            self.connection.fail_protocol();
            return;
        }
        #[cfg(feature = "hdfs-reader-test-barriers")]
        let native_released = native_state == 2;
        #[cfg(not(feature = "hdfs-reader-test-barriers"))]
        let native_released = false;
        if !self.released && !native_released && (unsettled || self.channel.raw_mode()) {
            // This type is not Clone; only an outer Arc's LAST owner reaches
            // Drop. Existing &self controls have already enqueued before it.
            // Raw keeps the SAME real Worker record to this actual lifecycle
            // Release; ordinary keeps its original settled auto-reap semantics.
            if self.channel.release_handle_without_wait(self).is_err() {
                self.connection.fail_protocol();
            }
        }
    }
}

/// Finished with no result left to claim or discard: a Job's last snapshot.
/// A failed or canceled Query that kept partial Run Evidence finishes with
/// an available result (ADR-0181), so its last snapshot is the one after
/// that result's claim, discard or expiry.
fn settled(snapshot: &JobSnapshot) -> bool {
    matches!(
        JobState::try_from(snapshot.state),
        Ok(JobState::Succeeded | JobState::Failed | JobState::Canceled)
    ) && snapshot.result_disposition != ResultDisposition::Available as i32
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod raw_producer_order_tests {
    use super::*;
    use bytes::Buf;
    #[test]
    fn registered_first_slot_releases_same_fifo_without_control_overtake() {
        let runtime = Arc::new(Runtime::new().unwrap());
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let channel = JobChannel {
            runtime,
            requests: Requests::Raw(
                crate::operation::native_job_queue::Sender::ordinary_for_test(sender),
            ),
            connection: std::sync::Weak::new(),
            state: Mutex::default(),
            retirement_changed: tokio::sync::Notify::new(),
            raw_stream: std::sync::atomic::AtomicU32::new(0),
            actual_reaped: std::sync::atomic::AtomicBool::new(false),
            reader_joined: std::sync::atomic::AtomicBool::new(false),
        };
        let mut state = ChannelState::default();
        for request in 1..=3 {
            let (reply, _answer) = crate::operation::native_job_reply::ordinary_channel();
            state
                .pending
                .try_insert(
                    request,
                    Pending {
                        job: None,
                        borrowed_result_job: None,
                        reply,
                        outbound: Some(tonic::transport::server::NativeRawBodyData::ordinary(
                            bytes::Bytes::from(vec![request as u8]),
                        )),
                        registered_ready: request != 1,
                        prepared: None,
                        ordinary_ack_source: None,
                    },
                )
                .unwrap();
        }
        state.next_request = 3;
        channel.drain_ready_locked(&mut state).unwrap();
        assert!(
            receiver.try_recv().is_err(),
            "later synchronous controls cannot overtake registration"
        );
        state.pending.get_mut(&1).unwrap().registered_ready = true;
        channel.drain_ready_locked(&mut state).unwrap();
        for request in 1..=3 {
            assert_eq!(receiver.try_recv().unwrap().chunk(), &[request as u8]);
        }
        assert_eq!(state.next_send, 3);
        assert!(
            state
                .pending
                .values()
                .all(|pending| pending.outbound.is_none())
        );
        channel.drain_ready_locked(&mut state).unwrap();
        assert!(receiver.try_recv().is_err(), "each same slot sends once");
    }
}

#[cfg(test)]
mod fixed_pending_source_tests {
    use super::*;
    fn pending() -> Pending {
        let (reply, _receiver) = crate::operation::native_job_reply::ordinary_channel();
        Pending {
            job: None,
            borrowed_result_job: None,
            reply,
            outbound: None,
            registered_ready: true,
            prepared: None,
            ordinary_ack_source: None,
        }
    }
    #[test]
    fn same64slots_preserve_order_capacity_and_reuse_without_index_or_node() {
        let mut slots = PendingSlots::default();
        // Deliberately non-insertion order. Lowest real request remains first.
        for id in (1..=64).rev() {
            slots.try_insert(id, pending()).unwrap();
        }
        assert_eq!(slots.len(), 64);
        assert_eq!(slots.first_key_value().map(|(id, _)| *id), Some(1));
        assert_eq!(
            slots.try_insert(65, pending()),
            Err(WorkerConnectionError::CapacityExceeded)
        );
        assert_eq!(
            slots.try_insert(32, pending()),
            Err(WorkerConnectionError::Conflict)
        );
        assert_eq!(slots.len(), 64);
        for id in 1..=64 {
            assert_eq!(slots.first_key_value().map(|(id, _)| *id), Some(id));
            assert!(slots.remove(&id).is_some());
        }
        assert!(slots.first_key_value().is_none());
        assert_eq!(slots.len(), 0);
        for id in 65..=128 {
            slots.try_insert(id, pending()).unwrap();
        }
        assert_eq!(slots.len(), 64);
        assert_eq!(slots.first_key_value().map(|(id, _)| *id), Some(65));
        assert!(slots.get_mut(&100).is_some());
        assert!(slots.get(&100).is_some());
    }
}

#[cfg(test)]
mod ordinary_source_phase_tests {
    use super::*;
    use prisena_format_plugin_contract::native_job_event_prelude::{
        Kind, RAW_PREFIX_BYTES, RawClass, RawPrefix,
    };
    fn pending() -> Pending {
        let (reply, _) = crate::operation::native_job_reply::ordinary_channel();
        Pending {
            job: None,
            borrowed_result_job: None,
            reply,
            outbound: None,
            registered_ready: true,
            prepared: None,
            ordinary_ack_source: None,
        }
    }
    fn ack() -> RawPrefix<'static> {
        RawPrefix {
            class: RawClass::RegisteredOrdinary,
            kind: Kind::Ack,
            channel_ordinal: 1,
            event_sequence: 0,
            body_bytes: 2,
            request: 7,
            job: Some("ordinary-job"),
            prelude_sha256: [0; 32],
        }
    }
    fn snapshot(job: &str) -> RawPrefix<'_> {
        RawPrefix {
            class: RawClass::RegisteredOrdinary,
            kind: Kind::Snapshot,
            channel_ordinal: 2,
            event_sequence: 0,
            body_bytes: 2,
            request: 0,
            job: Some(job),
            prelude_sha256: [0; 32],
        }
    }
    #[test]
    fn ordinary_prepared_sequence_does_not_turn_real_ordinary_reply_into_native_currency() {
        let mut state = ChannelState::default();
        let mut entry = pending();
        entry.prepared = Some(41);
        state.pending.try_insert(7, entry).unwrap();
        let raw = ack();
        let mut prefix = [0; RAW_PREFIX_BYTES];
        raw.encode(&mut prefix).unwrap();
        assert!(
            JobChannel::source_prepare_ordinary(&mut state, &raw, &prefix).unwrap(),
            "actual ordinary prepared submissions retain their sequence for lifecycle, not native source"
        );
        assert!(JobChannel::source_check_ordinary(&state, &raw, &prefix).is_ok());
        assert!(
            JobChannel::known_ordinary_snapshot_wait(&state, &snapshot("ordinary-job")).unwrap()
        );
        assert!(
            JobChannel::source_prepare_ordinary(&mut state, &raw, &prefix).is_err(),
            "ACK source still one-use"
        );
        assert!(
            JobChannel::known_ordinary_snapshot_wait(&state, &snapshot("foreign-job")).is_err()
        );
    }
    #[test]
    fn ordinary_source_refuses_same_sequence_native_route_and_retirement_bindings() {
        let raw = ack();
        let mut prefix = [0; RAW_PREFIX_BYTES];
        raw.encode(&mut prefix).unwrap();
        for binding in 0..4 {
            let mut state = ChannelState::default();
            let mut entry = pending();
            entry.prepared = Some(41);
            state.pending.try_insert(7, entry).unwrap();
            // Obtain an actual ordinary source ACK first, then change only the
            // identity boundary. Preparation and already-issued checks refuse.
            JobChannel::source_prepare_ordinary(&mut state, &raw, &prefix).unwrap();
            match binding {
                0 => {
                    let (reply, _) = super::super::native_job_reply::refusal_route_channel(41);
                    state.pending.get_mut(&7).unwrap().reply = reply;
                }
                1 => {
                    state.retirements =
                        super::super::retirement::tests::refusal_open_import_registry(
                            41, None, None,
                        )
                }
                2 => {
                    state.retirements =
                        super::super::retirement::tests::refusal_open_import_registry(
                            99,
                            Some(7),
                            None,
                        )
                }
                3 => {
                    state.pending.get_mut(&7).unwrap().job = Some("ordinary-job".into());
                    state.retirements =
                        super::super::retirement::tests::refusal_open_import_registry(
                            99,
                            None,
                            Some("ordinary-job"),
                        );
                }
                _ => unreachable!(),
            }
            assert!(JobChannel::source_ordinary_response(&state, &raw).is_err());
            assert!(JobChannel::source_check_ordinary(&state, &raw, &prefix).is_err());
            assert!(
                JobChannel::known_ordinary_snapshot_wait(&state, &snapshot("ordinary-job"))
                    .is_err()
            );
        }
    }
    #[test]
    fn ordinary_source_unknown_and_unregistered_requests_remain_closed() {
        let raw = ack();
        let mut prefix = [0; RAW_PREFIX_BYTES];
        raw.encode(&mut prefix).unwrap();
        let mut state = ChannelState::default();
        assert!(JobChannel::source_prepare_ordinary(&mut state, &raw, &prefix).is_err());
        let mut entry = pending();
        entry.prepared = Some(41);
        entry.registered_ready = false;
        state.pending.try_insert(7, entry).unwrap();
        assert!(JobChannel::source_prepare_ordinary(&mut state, &raw, &prefix).is_err());
        state.pending.get_mut(&7).unwrap().registered_ready = true;
        state.retirements = super::super::retirement::tests::refusal_open_import_registry(
            99,
            None,
            Some("foreign-job"),
        );
        assert!(
            JobChannel::source_prepare_ordinary(&mut state, &raw, &prefix).unwrap(),
            "unrelated native identities do not change an ordinary request's provenance"
        );
        assert!(JobChannel::source_check_ordinary(&state, &raw, &prefix).is_ok());
    }
    #[test]
    fn ordinary_prefetch_wait_requires_actual_source_issued_ack_not_plain_pending_or_wire_job() {
        let mut state = ChannelState::default();
        state.pending.try_insert(7, pending()).unwrap();
        assert!(
            JobChannel::known_ordinary_snapshot_wait(&state, &snapshot("ordinary-job")).is_err()
        );
        let raw = ack();
        let mut prefix = [0; RAW_PREFIX_BYTES];
        raw.encode(&mut prefix).unwrap();
        assert!(JobChannel::source_prepare_ordinary(&mut state, &raw, &prefix).unwrap());
        assert!(JobChannel::source_check_ordinary(&state, &raw, &prefix).is_ok());
        assert!(JobChannel::source_prepare_ordinary(&mut state, &raw, &prefix).is_err());
        assert!(
            JobChannel::known_ordinary_snapshot_wait(&state, &snapshot("ordinary-job")).unwrap()
        );
        assert!(JobChannel::known_ordinary_snapshot_wait(&state, &snapshot("foreign")).is_err());
        let mut replay = snapshot("ordinary-job");
        replay.channel_ordinal = 1;
        assert!(JobChannel::known_ordinary_snapshot_wait(&state, &replay).is_err());
        let mut wrong = prefix;
        wrong[28] ^= 1;
        assert!(JobChannel::source_check_ordinary(&state, &raw, &wrong).is_err());
    }
}

/// The actual pending-source limit, not a new allowance or an input quantity.
pub fn native_job_channel_max_outstanding_requests() -> usize {
    MAX_PENDING_REQUESTS
}

pub fn native_raw_job_channel_container_requested_layouts()
-> Result<[bytes::native_funding::RequestedLayout; 3], WorkerConnectionError> {
    JobChannel::raw_container_requested_layouts()
}
pub fn native_raw_job_channel_container_construction_requested_layouts()
-> [bytes::native_funding::RequestedLayout; 3] {
    JobChannel::raw_container_construction_requested_layouts()
}

#[cfg(feature = "hdfs-reader-test-barriers")]
impl WorkerConnection {
    /// Financial live-work entry only: no Source/profile/144/Ready witness is
    /// minted. The ordinary/Legacy factory remains closed to raw operation.
    /// # Safety
    /// The actual fixture issuer has independently prepaid the complete raw
    /// structural bank, its ScopePair and this actual Host base, plus real
    /// persistent SAME-runtime Core SeedOwner. No task bank may buy the seed.
    pub unsafe fn prepare_native_raw_jobs_financial_fixture(
        &self,
        raw: super::NativeJobEventScopePair,
        seed: Box<dyn super::native_job_event::NativeHostRuntimeSeedOwner>,
    ) -> Result<(), WorkerConnectionError> {
        let mut slot = self
            .inner
            .job_channel
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if slot.is_some() {
            return Err(WorkerConnectionError::Conflict);
        }
        self.install_native_host_runtime_seed_for_financial_fixture(seed)?;
        let scope = self.install_native_raw_channel_source(raw)?;
        let (channel, receiver) = JobChannel::container(self, Some(scope))?;
        let Receiver::Raw(receiver) = receiver else {
            return Err(WorkerConnectionError::ProtocolFailure);
        };
        channel
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .unopened_raw = Some(receiver);
        *slot = Some(channel);
        Ok(())
    }
    /// MOVE the SAME raw queue receiver once; the network fixture must use it
    /// as the body of its real RunJobs HTTP request. This creates no queue.
    pub fn take_native_raw_jobs_financial_body(
        &self,
    ) -> Result<tonic::transport::channel::NativeRunJobsBody, WorkerConnectionError> {
        let channel = self
            .inner
            .job_channel
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .as_ref()
            .cloned()
            .ok_or(WorkerConnectionError::FailedPrecondition)?;
        if !channel.raw_mode() {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        let receiver = channel
            .state
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .unopened_raw
            .take()
            .ok_or(WorkerConnectionError::Conflict)?;
        Ok(unsafe {
            tonic::transport::channel::NativeRunJobsBody::from_existing_receiver(receiver)
        })
    }
    /// Open on the SAME actual inherited control generation, never an external
    /// client/foreign Incoming. Required source hooks and their genuine prior
    /// stage sponsor remain active; this method supplies no missing ticket.
    /// # Safety
    /// The financial fixture separately owns the actual scope, complete stage
    /// original, source fees and real borrowed-runtime entry obligations.
    pub unsafe fn open_native_raw_jobs_financial_http(
        &self,
        deadline: std::time::Instant,
    ) -> Result<tonic::transport::channel::NativeRunJobsResponseBody, WorkerConnectionError> {
        let remaining = deadline
            .checked_duration_since(std::time::Instant::now())
            .filter(|n| !n.is_zero())
            .ok_or(WorkerConnectionError::ControlTimeout)?;
        let body = self.take_native_raw_jobs_financial_body()?;
        let channel = self
            .inner
            .job_channel
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .as_ref()
            .cloned()
            .ok_or(WorkerConnectionError::FailedPrecondition)?;
        let mut request = tonic::codegen::http::Request::new(body);
        *request.uri_mut() =
            tonic::codegen::http::Uri::from_static("/prisena.format_worker.v2.ControlLane/RunJobs");
        request.headers_mut().insert(
            "content-type",
            tonic::codegen::http::HeaderValue::from_static("application/grpc"),
        );
        request.headers_mut().insert(
            "te",
            tonic::codegen::http::HeaderValue::from_static("trailers"),
        );
        request.headers_mut().insert(
            "x-prisena-job-channel-source-mode",
            tonic::codegen::http::HeaderValue::from_static("raw-v1"),
        );
        let resolver: Arc<dyn tonic::transport::server::NativeRawReadResolver> = channel.clone();
        let weak = Arc::downgrade(&resolver);
        drop(resolver);
        request.extensions_mut().insert(unsafe {
            tonic::transport::server::NativeRawResponseRequired::from_actual_raw_job_request(weak)
        });
        let mut client = self.inner.native_control_channel.clone();
        let response = self
            .inner
            .runtime
            .block_on(async {
                tokio::time::timeout(remaining, unsafe { client.run_jobs_raw(request) }).await
            })
            .map_err(|_| WorkerConnectionError::ControlTimeout)?
            .map_err(|_| WorkerConnectionError::WorkerLost)?;
        if response.status() != tonic::codegen::http::StatusCode::OK
            || response
                .headers()
                .get("x-prisena-job-channel-source-mode")
                .is_none_or(|v| v != "raw-v1")
        {
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        let incoming = response.into_body();
        let binding = incoming
            .native_raw_job_stream_binding()
            .ok_or(WorkerConnectionError::PermissionDenied)?;
        let origin = &self
            .inner
            .native_generation
            .as_ref()
            .ok_or(WorkerConnectionError::FailedPrecondition)?
            .control;
        if !binding.origin().is_same_connection(origin) {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        Ok(incoming)
    }
    /// Actual response binding and origin, then the SAME concrete named work,
    /// existing Jobs slot, source pthread and native seed/Parker entry.
    pub fn start_native_raw_jobs_financial_response(
        &self,
        incoming: tonic::transport::channel::NativeRunJobsResponseBody,
    ) -> Result<(), WorkerConnectionError> {
        let binding = incoming
            .native_raw_job_stream_binding()
            .ok_or(WorkerConnectionError::PermissionDenied)?;
        let origin = &self
            .inner
            .native_generation
            .as_ref()
            .ok_or(WorkerConnectionError::FailedPrecondition)?
            .control;
        if !binding.origin().is_same_connection(origin) {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        let channel = self
            .inner
            .job_channel
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .as_ref()
            .cloned()
            .ok_or(WorkerConnectionError::FailedPrecondition)?;
        channel.bind_raw_stream(binding.stream_id())?;
        let resolver: Arc<dyn tonic::transport::server::NativeRawReadResolver> = channel.clone();
        let weak = Arc::downgrade(&resolver);
        drop(resolver);
        unsafe {
            binding.install_raw_read_resolver(
                tonic::transport::server::NativeRawPrefixKind::Response,
                weak,
            )
        }
        .map_err(|_| WorkerConnectionError::PermissionDenied)?;
        binding
            .notify_raw_read_ready()
            .map_err(|_| WorkerConnectionError::WorkerLost)?;
        let Requests::Raw(sender) = &channel.requests else {
            return Err(WorkerConnectionError::PermissionDenied);
        };
        let scope = sender
            .structural_scope()
            .ok_or(WorkerConnectionError::FailedPrecondition)?;
        super::native_job_reader::start(
            &channel,
            self,
            super::native_job_response::RawResponse::new(incoming, binding.stream_id()),
            scope,
        )
    }
    /// Stop and really join the existing four roles. This is only a local
    /// Reader join, never Worker/VM/source/End/Released/account-zero evidence.
    pub fn stop_native_raw_jobs_financial_fixture(
        &self,
        deadline: std::time::Instant,
    ) -> Result<(), WorkerConnectionError> {
        self.inner.monitor_stop.cancel();
        self.close_host_threads_until(deadline)
    }
}
