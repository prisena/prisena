//! Native Host HDFS accounting candidate. No IO, credentials or protocol execution.
//!
//! Permits are local owning payments, not proof of producer join, process reap,
//! kernel release, source authority, or cross-process aggregate enforcement.
#![forbid(unsafe_code)]

#[cfg(target_os = "macos")]
mod reader_test_native;
#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
pub use reader_test_native::NativeMetadataFinancialFixture;
#[cfg(target_os = "macos")]
pub use reader_test_native::{
    NativeReaderTestChannelAdoptionPayer, NativeReaderTestChannelOriginal, NativeReaderTestLoan,
};
#[cfg(target_os = "macos")]
mod native_input_minimum;
mod native_job_event_future;
#[cfg(target_os = "macos")]
pub use native_input_minimum::{
    NATIVE_INPUT_MINIMUM_REQUESTS, NativeInputMinimumPayer, NativeInputMinimumPrepayment,
    NativeInputMinimumQuote,
};
mod retained_future;
pub(crate) use native_job_event_future::{NativeJobEventFuturePlan, NativeJobEventLoan};
pub(crate) use retained_future::RetainedFuturePlan;
pub use retained_future::{CurrentNativeLoan, NativeRetainedResponsePayer};
pub mod reading;

#[cfg(test)]
mod persistent_tests;

use krb5::host::{AllocationKind, HostFailure, HostFunding, HostResult};
use prisena_hdfs_nn::{
    CONNECTION_PLATFORM_BYTES, CONNECTION_RUST_OWNER_BYTES, Claim, ConnectionAllowance,
    Failure as NnFailure, Funding, ResourceKind, Spending,
};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

const MIB: usize = 1024 * 1024;
const PREPARATION_BYTES: usize = 256 * 1024;
pub const KDC_STREAM_CEILING: u64 = 32 * MIB as u64;
pub const NN_STREAM_CEILING: u64 = 32 * MIB as u64;
pub const NN_CALL_CEILING: u32 = 64;
pub const KDC_EXCHANGE_CEILING: u32 = 73;
const PHYSICAL_ATTEMPT_CEILING: u32 = 192;
const NN_LOGICAL_CEILING: u64 = 64 * 8 * MIB as u64;
const KDC_LOGICAL_CEILING: u64 = 16 * MIB as u64;
const ARC_HEADER_BYTES: usize = 2 * std::mem::size_of::<usize>();

// Rust 1.98.1 Darwin Mutex owns one lazily allocated pthread mutex. Account
// for its 64-byte / alignment-8 layout; keep an alignment allowance as well.
// Linux's selected futex Mutex has no separately allocated backend.
#[cfg(target_vendor = "apple")]
pub(crate) const MUTEX_BACKING_BYTES: usize = 64 + 8 - 1;
#[cfg(not(target_vendor = "apple"))]
pub(crate) const MUTEX_BACKING_BYTES: usize = 0;
const GLOBAL_CONTROL: Live = Live {
    bytes: MUTEX_BACKING_BYTES * 2 + std::mem::size_of::<Notify>(),
    kerberos_bytes: 0,
    ipc_bytes: 0,
    retained_bytes: 0,
    nn_channels: 0,
    dn_attempts: 0,
    queued_operations: 0,
    tasks: 0,
    readers: 0,
    directories: 0,
    entries: 0,
    cursors: 0,
};

/// Construct only after the owning account's original payment is admitted.
/// First lock happens before any aliases can race the platform OnceBox.
struct OwnedMutex<T>(Option<Mutex<T>>);
impl<T> OwnedMutex<T> {
    fn new(value: T) -> Self {
        let mutex = Mutex::new(value);
        match mutex.lock() {
            Ok(guard) => drop(guard),
            Err(poison) => drop(poison.into_inner()),
        }
        Self(Some(mutex))
    }
    fn destroy(&mut self) {
        drop(self.0.take());
    }
}
impl<T> std::ops::Deref for OwnedMutex<T> {
    type Target = Mutex<T>;
    fn deref(&self) -> &Self::Target {
        self.0
            .as_ref()
            .expect("account mutex is live until owner Drop")
    }
}

/// All strong aliases of a paid account use this private wrapper. No Arc/Weak
/// handle escapes. The last wrapper frees ArcInner before dropping the extracted
/// account value, whose finalizer destroys the mutex and then retires payment.
struct AccountArc<T>(Option<Arc<T>>);
impl<T> AccountArc<T> {
    /// Caller has already admitted the original complete control payment.
    fn new(value: T) -> Self {
        Self(Some(Arc::new(value)))
    }
}
impl<T> Clone for AccountArc<T> {
    fn clone(&self) -> Self {
        Self(Some(Arc::clone(
            self.0
                .as_ref()
                .expect("account Arc is live until wrapper Drop"),
        )))
    }
}
impl<T> std::ops::Deref for AccountArc<T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        self.0
            .as_deref()
            .expect("account Arc is live until wrapper Drop")
    }
}
impl<T> Drop for AccountArc<T> {
    fn drop(&mut self) {
        if let Some(arc) = self.0.take() {
            // Rust 1.98.1 into_inner reads the last T, releases the implicit Weak
            // and deallocates ArcInner, then returns Some(T). This private owner
            // creates no external Weak, so T's Drop runs after actual Arc free.
            drop(Arc::into_inner(arc));
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BudgetFailure {
    Deadline,
    Closed,
    InvalidClaim,
    Limit,
    Accounting,
}
pub type BudgetResult<T> = Result<T, BudgetFailure>;

/// Live owning obligations, not cumulative spending, allocator measurements or RSS.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Live {
    pub bytes: usize,
    pub kerberos_bytes: usize,
    /// Simultaneous retained IPC backing, already included in bytes and, for
    /// secret frames, kerberos_bytes. This dimension creates no extra credit.
    pub ipc_bytes: usize,
    pub retained_bytes: usize,
    pub nn_channels: usize,
    pub dn_attempts: usize,
    pub queued_operations: usize,
    pub tasks: usize,
    pub readers: usize,
    pub directories: usize,
    pub entries: usize,
    pub cursors: usize,
}
impl Live {
    fn values(self) -> [usize; 12] {
        [
            self.bytes,
            self.kerberos_bytes,
            self.retained_bytes,
            self.nn_channels,
            self.dn_attempts,
            self.queued_operations,
            self.tasks,
            self.readers,
            self.directories,
            self.entries,
            self.cursors,
            self.ipc_bytes,
        ]
    }
    fn from_values(v: [usize; 12]) -> Self {
        Self {
            bytes: v[0],
            kerberos_bytes: v[1],
            retained_bytes: v[2],
            nn_channels: v[3],
            dn_attempts: v[4],
            queued_operations: v[5],
            tasks: v[6],
            readers: v[7],
            directories: v[8],
            entries: v[9],
            cursors: v[10],
            ipc_bytes: v[11],
        }
    }
    fn add(self, other: Self) -> Option<Self> {
        let mut values = self.values();
        for (value, extra) in values.iter_mut().zip(other.values()) {
            *value = value.checked_add(extra)?;
        }
        Some(Self::from_values(values))
    }
    fn subtract(self, other: Self) -> Option<Self> {
        let mut values = self.values();
        for (value, removed) in values.iter_mut().zip(other.values()) {
            *value = value.checked_sub(removed)?;
        }
        Some(Self::from_values(values))
    }
    fn fits(self, ceiling: Self) -> bool {
        self.values()
            .into_iter()
            .zip(ceiling.values())
            .all(|(v, c)| v <= c)
    }
    fn maximum(self, other: Self) -> Self {
        let mut values = self.values();
        for (value, candidate) in values.iter_mut().zip(other.values()) {
            *value = (*value).max(candidate);
        }
        Self::from_values(values)
    }
    fn root_projection(self) -> Self {
        Self {
            bytes: self.retained_bytes,
            retained_bytes: self.retained_bytes,
            ipc_bytes: if self.retained_bytes != 0 {
                self.ipc_bytes
            } else {
                0
            },
            directories: self.directories,
            entries: self.entries,
            cursors: self.cursors,
            ..Self::default()
        }
    }
}
const AGGREGATE_LIMITS: Live = Live {
    bytes: 256 * MIB,
    // Each operation's stricter 16 MiB constraint remains independent.
    kerberos_bytes: 256 * MIB,
    ipc_bytes: 256 * MIB,
    retained_bytes: 32 * MIB,
    nn_channels: 4,
    dn_attempts: 8,
    queued_operations: 32,
    tasks: 64,
    readers: 4,
    directories: usize::MAX,
    entries: usize::MAX,
    cursors: usize::MAX,
};
const OPERATION_LIMITS: Live = Live {
    bytes: 128 * MIB,
    kerberos_bytes: 16 * MIB,
    ipc_bytes: 128 * MIB,
    retained_bytes: 32 * MIB,
    nn_channels: 1,
    dn_attempts: 2,
    queued_operations: 8,
    tasks: 16,
    readers: 1,
    directories: 256,
    entries: 20_000,
    cursors: 1_024,
};
const ROOT_LIMITS: Live = Live {
    bytes: 32 * MIB,
    kerberos_bytes: 0,
    ipc_bytes: 32 * MIB,
    retained_bytes: 32 * MIB,
    nn_channels: 0,
    dn_attempts: 0,
    queued_operations: 0,
    tasks: 0,
    readers: 0,
    directories: 256,
    entries: 20_000,
    cursors: 1_024,
};

/// Cumulative actual/admitted work. None of these values are ever refunded.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SpendingSnapshot {
    pub kdc_acquisitions: u64,
    pub kdc_sent: u64,
    pub kdc_received: u64,
    pub kdc_logical_request: u64,
    pub kdc_logical_reply: u64,
    pub nn_sent: u64,
    pub nn_received: u64,
    pub nn_calls: u64,
    pub nn_logical_admitted: u64,
    pub nn_logical_delivered: u64,
    pub inspected_entries: u64,
}
#[derive(Clone, Copy)]
enum Event {
    KdcAcquisition,
    KdcSent(u64),
    KdcReceived(u64),
    KdcLogicalRequest(u64),
    KdcLogicalReply(u64),
    Nn(Spending),
}
impl SpendingSnapshot {
    fn record(&mut self, event: Event) -> bool {
        let (counter, delta) = match event {
            Event::KdcAcquisition => (&mut self.kdc_acquisitions, 1),
            Event::KdcSent(n) => (&mut self.kdc_sent, n),
            Event::KdcReceived(n) => (&mut self.kdc_received, n),
            Event::KdcLogicalRequest(n) => (&mut self.kdc_logical_request, n),
            Event::KdcLogicalReply(n) => (&mut self.kdc_logical_reply, n),
            Event::Nn(Spending::StreamSent(n)) => (&mut self.nn_sent, n),
            Event::Nn(Spending::StreamReceived(n)) => (&mut self.nn_received, n),
            Event::Nn(Spending::RpcAdmitted) => (&mut self.nn_calls, 1),
            Event::Nn(Spending::LogicalResponseAdmitted(n)) => (&mut self.nn_logical_admitted, n),
            Event::Nn(Spending::LogicalResponseDelivered(n)) => (&mut self.nn_logical_delivered, n),
            Event::Nn(Spending::InspectedEntry) => (&mut self.inspected_entries, 1),
        };
        match counter.checked_add(delta) {
            Some(sum) => {
                *counter = sum;
                true
            }
            None => {
                *counter = u64::MAX;
                false
            }
        }
    }
}

/// Assigned allowances are burned at admission, including unused portions.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AssignedSnapshot {
    /// Shared original allowance: KDC and NN admissions both consume it.
    pub physical_attempts: u32,
    pub kdc_exchanges: u32,
    pub kdc_stream_bytes: u64,
    pub nn_connections: u32,
    pub nn_calls: u32,
    pub nn_stream_bytes: u64,
    pub nn_logical_bytes: u64,
}
#[derive(Clone, Copy, Debug)]
pub struct OperationSnapshot {
    pub live: Live,
    pub peak: Live,
    pub spent: SpendingSnapshot,
    pub assigned: AssignedSnapshot,
    pub admission_closed: bool,
    pub accounting_fault: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct AggregateSnapshot {
    pub live: Live,
    pub peak: Live,
    pub spent: SpendingSnapshot,
    pub accounting_fault: bool,
}
#[derive(Default)]
struct AggregateState {
    live: Live,
    peak: Live,
    spent: SpendingSnapshot,
    fault: bool,
    nn_reserved: usize,
    nn_unreserved: usize,
    background_nn: usize,
    nn_waiters: [usize; 3],
}
#[derive(Default)]
struct RootState {
    live: Live,
    fault: bool,
}
#[derive(Default)]
struct OperationState {
    live: Live,
    peak: Live,
    spent: SpendingSnapshot,
    assigned: AssignedSnapshot,
    reading_transport: Option<reading::ReadingTransportState>,
    preparation_issued: bool,
    retained_future: Option<retained_future::State>,
    native_job_event_future: Option<native_job_event_future::State>,
    closed: bool,
    fault: bool,
}
trait PoisonState {
    fn mark_fault(&mut self);
}
impl PoisonState for AggregateState {
    fn mark_fault(&mut self) {
        self.fault = true;
    }
}
impl PoisonState for RootState {
    fn mark_fault(&mut self) {
        self.fault = true;
    }
}
impl PoisonState for OperationState {
    fn mark_fault(&mut self) {
        self.fault = true;
    }
}
/// Recovery preserves existing ownership/counts. Poison never reopens admission.
fn lock<T: PoisonState>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(state) => state,
        Err(poison) => {
            let mut state = poison.into_inner();
            state.mark_fault();
            state
        }
    }
}
fn remove(live: &mut Live, claim: Live) -> bool {
    match live.subtract(claim) {
        Some(remaining) => {
            *live = remaining;
            true
        }
        None => false, // Never turn an unresolved obligation into zero.
    }
}

/// Exactly one in-process aggregate; there is no public independent constructor.
/// Future Reader/Worker enforcement needs a Host-owned IPC debit protocol; creating
/// this singleton in each process is expressly NOT a shared aggregate.
pub struct HdfsAggregate {
    state: OwnedMutex<AggregateState>,
    nn_changed: Notify,
}
impl HdfsAggregate {
    pub fn global() -> &'static Self {
        static GLOBAL: OnceLock<HdfsAggregate> = OnceLock::new();
        GLOBAL.get_or_init(|| Self {
            // Persistent aggregate baseline; per-operation retirement returns to
            // this baseline rather than claiming a process-wide zero.
            state: OwnedMutex::new(AggregateState {
                live: GLOBAL_CONTROL,
                peak: GLOBAL_CONTROL,
                ..AggregateState::default()
            }),
            nn_changed: Notify::new(),
        })
    }
    pub fn snapshot(&self) -> AggregateSnapshot {
        let state = lock(&self.state);
        AggregateSnapshot {
            live: state.live,
            peak: state.peak,
            spent: state.spent,
            accounting_fault: state.fault,
        }
    }
    /// Exact identified process-owned Rust/storage request, with no source,
    /// credential, Root, per-operation deadline or IO authority. Native backing
    /// must be included by the selected caller's source-qualified Layout.
    pub fn reserve_persistent_owned(
        &'static self,
        layout: std::alloc::Layout,
    ) -> BudgetResult<PersistentReservation> {
        self.reserve_persistent(layout, 0, 0, 0)
    }
    /// Identified process-persistent control backing on the SAME aggregate.
    /// IPC is a marked subset of the actual byte request, not extra bytes or
    /// a new account. Only independently source-enumerated callers may select
    /// the simultaneous IPC extent, before any native constructor or send.
    pub(crate) fn reserve_persistent_control_owned(
        &'static self,
        layout: std::alloc::Layout,
        ipc_bytes: usize,
    ) -> BudgetResult<PersistentReservation> {
        self.reserve_persistent(layout, 0, 0, ipc_bytes)
    }
    /// The same original aggregate task slot and byte ceiling, acquired before
    /// an actual long-lived producer is created. This is not a Tokio/native task
    /// quote by itself. Only the native sole-join owner can retire such a claim.
    pub fn reserve_persistent_task(
        &'static self,
        layout: std::alloc::Layout,
    ) -> BudgetResult<PersistentReservation> {
        self.reserve_persistent(layout, 1, 0, 0)
    }
    /// One pre-operation native Check waiter, competing for the existing
    /// aggregate queue and byte limits. It grants no credential or IO authority
    /// and does not start the later finite network operation's deadline.
    pub(crate) fn reserve_pending_host_check(
        &'static self,
        layout: std::alloc::Layout,
    ) -> BudgetResult<PersistentReservation> {
        self.reserve_persistent(layout, 0, 1, 0)
    }
    fn reserve_persistent(
        &'static self,
        layout: std::alloc::Layout,
        tasks: usize,
        queued_operations: usize,
        ipc_bytes: usize,
    ) -> BudgetResult<PersistentReservation> {
        let bytes = layout.size();
        if bytes == 0 || tasks > 1 || queued_operations > 1 || ipc_bytes > bytes {
            return Err(BudgetFailure::Limit);
        }
        let claim = Live {
            bytes,
            ipc_bytes,
            tasks,
            queued_operations,
            ..Live::default()
        };
        let mut aggregate = lock(&self.state);
        if aggregate.fault {
            return Err(BudgetFailure::Accounting);
        }
        let live = aggregate
            .live
            .add(claim)
            .filter(|live| live.fits(AGGREGATE_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        aggregate.live = live;
        aggregate.peak = aggregate.peak.maximum(live);
        drop(aggregate);
        Ok(PersistentReservation {
            aggregate: self,
            claim,
            retired: false,
        })
    }
    /// Native registry retains exactly one account for an original Root generation.
    /// Root identity/authorization are independent caller obligations.
    pub fn begin_root(&'static self) -> BudgetResult<RootAccount> {
        let bytes = std::mem::size_of::<RootInner>() + ARC_HEADER_BYTES + MUTEX_BACKING_BYTES;
        let control = Live {
            bytes,
            retained_bytes: bytes,
            ..Live::default()
        };
        let mut aggregate = lock(&self.state);
        if aggregate.fault {
            return Err(BudgetFailure::Accounting);
        }
        let live = aggregate
            .live
            .add(control)
            .filter(|n| n.fits(AGGREGATE_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        aggregate.live = live;
        aggregate.peak = aggregate.peak.maximum(live);
        drop(aggregate);
        // The fixed Arc allocation is paid before construction. No dynamic map.
        Ok(RootAccount(AccountArc::new(RootInner {
            aggregate: self,
            control,
            state: OwnedMutex::new(RootState {
                live: control.root_projection(),
                fault: false,
            }),
        })))
    }
    pub fn begin_host_operation(
        &'static self,
        deadline: Instant,
    ) -> BudgetResult<OperationAccount> {
        self.begin_operation(None, deadline)
    }
    pub fn begin_discovery_operation(
        &'static self,
        root: &RootAccount,
        deadline: Instant,
    ) -> BudgetResult<OperationAccount> {
        self.begin_operation(Some(root.clone()), deadline)
    }

    /// Scheduling reservation only, inside the original aggregate. Acquire
    /// before starting a discovery Slice; no credential or socket is created.
    /// Activation/preparation/Reader callers use Priority, explicit browsing
    /// uses Foreground, and automatic browsing uses Background.
    pub async fn reserve_nn_channel(
        &'static self,
        class: NnChannelClass,
        deadline: Instant,
    ) -> BudgetResult<NnChannelReservation> {
        if Instant::now() >= deadline {
            return Err(BudgetFailure::Deadline);
        }
        if let Some(channel) = self.try_nn_channel(class)? {
            return Ok(channel);
        }
        let waiter = NnWaiter::new(self, class)?;
        loop {
            let changed = self.nn_changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if Instant::now() >= deadline {
                return Err(BudgetFailure::Deadline);
            }
            if let Some(channel) = self.try_nn_channel(class)? {
                return Ok(channel);
            }
            tokio::select! {
                _ = &mut changed => {},
                _ = tokio::time::sleep_until(deadline.into()) => return Err(BudgetFailure::Deadline),
            }
            // Keep the original paid waiter across every wake; no new queue.
            let _ = &waiter;
        }
    }

    fn try_nn_channel(
        &'static self,
        class: NnChannelClass,
    ) -> BudgetResult<Option<NnChannelReservation>> {
        let mut state = lock(&self.state);
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        let higher_waiting = state.nn_waiters[..class as usize].iter().any(|n| *n > 0);
        // Existing four-channel ceiling; background <=1 and never the last.
        let occupied = state.nn_reserved.saturating_add(state.nn_unreserved);
        if higher_waiting
            || occupied >= AGGREGATE_LIMITS.nn_channels
            || (class == NnChannelClass::Background
                && (state.background_nn != 0 || occupied >= AGGREGATE_LIMITS.nn_channels - 1))
        {
            return Ok(None);
        }
        state.nn_reserved += 1;
        state.background_nn += usize::from(class == NnChannelClass::Background);
        Ok(Some(NnChannelReservation {
            aggregate: self,
            class,
            state: AtomicU8::new(0),
        }))
    }
    fn begin_operation(
        &'static self,
        root: Option<RootAccount>,
        deadline: Instant,
    ) -> BudgetResult<OperationAccount> {
        let now = Instant::now();
        if deadline <= now
            || now
                .checked_add(Duration::from_secs(15))
                .is_none_or(|cap| deadline > cap)
        {
            return Err(BudgetFailure::Deadline);
        }
        let bytes = std::mem::size_of::<OperationInner>() + ARC_HEADER_BYTES + MUTEX_BACKING_BYTES;
        let control = Live {
            bytes,
            ..Live::default()
        };
        let mut aggregate = lock(&self.state);
        if aggregate.fault {
            return Err(BudgetFailure::Accounting);
        }
        if root.as_ref().is_some_and(|root| lock(&root.0.state).fault) {
            return Err(BudgetFailure::Accounting);
        }
        let live = aggregate
            .live
            .add(control)
            .filter(|n| n.fits(AGGREGATE_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        aggregate.live = live;
        aggregate.peak = aggregate.peak.maximum(live);
        drop(aggregate);
        Ok(OperationAccount(AccountArc::new(OperationInner {
            aggregate: self,
            root,
            deadline,
            control,
            state: OwnedMutex::new(OperationState {
                live: control,
                peak: control,
                ..OperationState::default()
            }),
        })))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NnChannelClass {
    Priority = 0,
    Foreground = 1,
    Background = 2,
}

/// Held through actual client destruction and task join, including quarantine.
pub struct NnChannelReservation {
    aggregate: &'static HdfsAggregate,
    class: NnChannelClass,
    // Reserved -> consumed by exactly one Funding -> released. Released is
    // independent of alias/JoinHandle residence and never grants another use.
    state: AtomicU8,
}
impl NnChannelReservation {
    pub(crate) fn is_reserved(&self) -> bool {
        self.state.load(Ordering::Acquire) != 2
    }
    pub(crate) fn release_unused(&self) {
        if self
            .state
            .compare_exchange(0, 2, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            self.release_count();
        }
    }
    fn release(&self) {
        if self.state.swap(2, Ordering::AcqRel) != 2 {
            self.release_count();
        }
    }
    fn release_count(&self) {
        let mut state = lock(&self.aggregate.state);
        if let Some(next) = state.nn_reserved.checked_sub(1) {
            state.nn_reserved = next;
        } else {
            state.fault = true;
        }
        if self.class == NnChannelClass::Background {
            if let Some(next) = state.background_nn.checked_sub(1) {
                state.background_nn = next;
            } else {
                state.fault = true;
            }
        }
        drop(state);
        self.aggregate.nn_changed.notify_waiters();
    }
}
impl Drop for NnChannelReservation {
    fn drop(&mut self) {
        self.release();
    }
}
struct NnWaiter {
    aggregate: &'static HdfsAggregate,
    class: NnChannelClass,
    payment: PersistentReservation,
}
impl NnWaiter {
    fn new(aggregate: &'static HdfsAggregate, class: NnChannelClass) -> BudgetResult<Self> {
        let payment = aggregate.reserve_persistent_owned(std::alloc::Layout::new::<Self>())?;
        let mut state = lock(&aggregate.state);
        if state.live.queued_operations >= AGGREGATE_LIMITS.queued_operations {
            drop(state);
            let mut payment = payment;
            payment.retired_after_owned_drop();
            return Err(BudgetFailure::Limit);
        }
        state.live.queued_operations += 1;
        state.peak = state.peak.maximum(state.live);
        state.nn_waiters[class as usize] += 1;
        Ok(Self {
            aggregate,
            class,
            payment,
        })
    }
}
impl Drop for NnWaiter {
    fn drop(&mut self) {
        let mut state = lock(&self.aggregate.state);
        if let Some(next) = state.nn_waiters[self.class as usize].checked_sub(1) {
            state.nn_waiters[self.class as usize] = next;
        } else {
            state.fault = true;
        }
        if let Some(next) = state.live.queued_operations.checked_sub(1) {
            state.live.queued_operations = next;
        } else {
            state.fault = true;
        }
        drop(state);
        self.payment.retired_after_owned_drop();
        self.aggregate.nn_changed.notify_waiters();
    }
}
/// One aggregate-only original debit. This has no Clone, deadline, Root or
/// access/source identity. Drop without a proven resource-retirement path
/// latches the singleton fault and retains the claim; it never manufactures zero.
/// Current external callers have no public retirement acknowledgement: the
/// concrete native owned-resource/sole-join adapters must provide that proof.
#[must_use = "retain until real backing destruction or actual producer join"]
pub struct PersistentReservation {
    aggregate: &'static HdfsAggregate,
    claim: Live,
    retired: bool,
}
impl PersistentReservation {
    pub fn claim(&self) -> Live {
        self.claim
    }
    pub fn checkpoint(&self) -> BudgetResult<()> {
        if lock(&self.aggregate.state).fault {
            Err(BudgetFailure::Accounting)
        } else {
            Ok(())
        }
    }
    pub(crate) fn abandon(&self) {
        lock(&self.aggregate.state).fault = true;
    }
    /// Private native composition only. Call after the exact selected resource
    /// and all of its backing/aliases were destroyed; tasks additionally require
    /// the actual sole JoinHandle's completed join. A callback/timer is no proof.
    pub(crate) fn retired_after_owned_drop(&mut self) {
        self.retired = true;
    }
}
impl Drop for PersistentReservation {
    fn drop(&mut self) {
        let mut aggregate = lock(&self.aggregate.state);
        if !self.retired || aggregate.fault {
            aggregate.fault = true;
            return;
        }
        if !remove(&mut aggregate.live, self.claim) {
            aggregate.fault = true;
        }
    }
}

struct RootInner {
    aggregate: &'static HdfsAggregate,
    state: OwnedMutex<RootState>,
    control: Live,
}
impl Drop for RootInner {
    fn drop(&mut self) {
        let mut aggregate = lock(&self.aggregate.state);
        let valid = {
            let root = lock(&self.state);
            !root.fault && root.live == self.control.root_projection()
        };
        // The backend is actually deallocated before retiring its payment.
        self.state.destroy();
        if !valid {
            aggregate.fault = true;
            return;
        }
        if !remove(&mut aggregate.live, self.control) {
            aggregate.fault = true;
        }
    }
}
#[derive(Clone)]
pub struct RootAccount(AccountArc<RootInner>);
impl RootAccount {
    pub fn retained(&self) -> Live {
        lock(&self.0.state).live
    }
    /// Native Root-generation controller storage, independent of Slice time.
    pub fn reserve_owned(&self, bytes: usize) -> BudgetResult<RootReservation> {
        self.reserve_owned_in_domain(bytes, false)
    }
    /// Closed actual SourceRoot receiver. Its live node already contains the
    /// early array; add only its exact serialized IPC subset to the SAME debt.
    pub(crate) fn reserve_source_retirement_notification(&self) -> BudgetResult<RootReservation> {
        let source = crate::hdfs_reader_export::native_initial_retirement_source_requirements()
            .map_err(|_| BudgetFailure::InvalidClaim)?[0];
        self.reserve_owned_with_exact_ipc(
            source
                .allocation_bytes()
                .map_err(|_| BudgetFailure::Limit)?,
            source.early_ipc_bytes,
        )
    }
    pub(crate) fn matches_source_retirement_notification(&self, payment: &RootReservation) -> bool {
        let Ok(source) = crate::hdfs_reader_export::native_initial_retirement_source_requirements()
        else {
            return false;
        };
        let Ok(bytes) = source[0].allocation_bytes() else {
            return false;
        };
        let Some(bytes) = bytes.checked_add(std::mem::size_of::<RootReservation>()) else {
            return false;
        };
        payment.belongs_to(self)
            && payment.claim()
                == Live {
                    bytes,
                    retained_bytes: bytes,
                    ipc_bytes: source[0].early_ipc_bytes,
                    ..Live::default()
                }
    }
    /// Original retained-source metadata IPC backing. This account is a native
    /// HDFS ledger owner, not a Browser observation lease or a source authority.
    pub fn reserve_ipc_owned(&self, bytes: usize) -> BudgetResult<RootReservation> {
        self.reserve_owned_in_domain(bytes, true)
    }
    fn reserve_owned_in_domain(&self, bytes: usize, ipc: bool) -> BudgetResult<RootReservation> {
        let ipc_bytes = if ipc {
            bytes
                .checked_add(std::mem::size_of::<RootReservation>())
                .ok_or(BudgetFailure::Limit)?
        } else {
            0
        };
        self.reserve_owned_with_exact_ipc(bytes, ipc_bytes)
    }
    fn reserve_owned_with_exact_ipc(
        &self,
        bytes: usize,
        ipc_bytes: usize,
    ) -> BudgetResult<RootReservation> {
        if ipc_bytes
            > bytes
                .checked_add(std::mem::size_of::<RootReservation>())
                .ok_or(BudgetFailure::Limit)?
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        let bytes = bytes
            .checked_add(std::mem::size_of::<RootReservation>())
            .ok_or(BudgetFailure::Limit)?;
        let claim = Live {
            bytes,
            retained_bytes: bytes,
            ipc_bytes,
            ..Live::default()
        };
        let mut aggregate = lock(&self.0.aggregate.state);
        let mut root = lock(&self.0.state);
        if aggregate.fault || root.fault {
            return Err(BudgetFailure::Accounting);
        }
        let next = aggregate
            .live
            .add(claim)
            .filter(|v| v.fits(AGGREGATE_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        let retained = root
            .live
            .add(claim)
            .filter(|v| v.fits(ROOT_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        aggregate.live = next;
        aggregate.peak = aggregate.peak.maximum(next);
        root.live = retained;
        Ok(RootReservation {
            root: self.clone(),
            claim,
        })
    }
}
pub struct RootReservation {
    root: RootAccount,
    claim: Live,
}
impl RootReservation {
    pub(crate) fn claim(&self) -> Live {
        self.claim
    }
    pub(crate) fn belongs_to(&self, original: &RootAccount) -> bool {
        Arc::ptr_eq(
            self.root.0.0.as_ref().expect("live source root account"),
            original.0.0.as_ref().expect("live original source account"),
        )
    }
}
impl Drop for RootReservation {
    fn drop(&mut self) {
        let mut aggregate = lock(&self.root.0.aggregate.state);
        let mut root = lock(&self.root.0.state);
        if !remove(&mut aggregate.live, self.claim) {
            aggregate.fault = true;
        }
        if !remove(&mut root.live, self.claim) {
            root.fault = true;
        }
    }
}
struct OperationInner {
    aggregate: &'static HdfsAggregate,
    root: Option<RootAccount>,
    deadline: Instant,
    control: Live,
    state: OwnedMutex<OperationState>,
}
impl Drop for OperationInner {
    fn drop(&mut self) {
        let mut aggregate = lock(&self.aggregate.state);
        let valid = {
            let operation = lock(&self.state);
            operation.live == self.control
        };
        // The backend is actually deallocated before retiring its payment.
        self.state.destroy();
        if !valid {
            aggregate.fault = true;
            return;
        }
        if !remove(&mut aggregate.live, self.control) {
            aggregate.fault = true;
        }
    }
}
/// An external native owner retains this handle through outcome and actual drain.
/// Dropping a future cannot discard counters while that owner/any Permit exists.
#[derive(Clone)]
pub struct OperationAccount(AccountArc<OperationInner>);
impl OperationAccount {
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(crate) fn belongs_to_financial_test_aggregate(
        &self,
        aggregate: &'static HdfsAggregate,
    ) -> bool {
        std::ptr::eq(self.0.aggregate, aggregate)
    }
    /// Reporting only. The private hdfs_access debit path is the sole caller;
    /// this neither grants a budget debit nor changes an acquisition window.
    pub(crate) fn record_kdc_acquisition(&self) {
        self.record(Event::KdcAcquisition, true);
    }
    pub fn deadline(&self) -> Instant {
        self.0.deadline
    }
    pub fn snapshot(&self) -> OperationSnapshot {
        let state = lock(&self.0.state);
        OperationSnapshot {
            live: state.live,
            peak: state.peak,
            spent: state.spent,
            assigned: state.assigned,
            admission_closed: state.closed,
            accounting_fault: state.fault,
        }
    }
    pub fn close_admission(&self) {
        lock(&self.0.state).closed = true;
    }
    pub fn checkpoint(&self) -> BudgetResult<()> {
        let aggregate = lock(&self.0.aggregate.state);
        let root = self.0.root.as_ref().map(|root| lock(&root.0.state));
        let state = lock(&self.0.state);
        if aggregate.fault || root.as_ref().is_some_and(|root| root.fault) {
            return Err(BudgetFailure::Accounting);
        }
        self.check_state(&state)
    }
    fn check_state(&self, state: &OperationState) -> BudgetResult<()> {
        if state.fault {
            Err(BudgetFailure::Accounting)
        } else if state.closed {
            Err(BudgetFailure::Closed)
        } else if Instant::now() >= self.0.deadline {
            Err(BudgetFailure::Deadline)
        } else {
            Ok(())
        }
    }
    pub fn reserve_owned(&self, bytes: usize) -> BudgetResult<Permit> {
        self.reserve_live(
            Live {
                bytes,
                ..Live::default()
            },
            Reservation::None,
        )
    }
    /// Closed actual OpenImport receiver. SourceRoot and Format cannot pay its
    /// separate early-array IPC; no caller amount, generic S/F or Role selects it.
    pub(crate) fn reserve_import_retirement_notification(&self) -> BudgetResult<Permit> {
        let source = crate::hdfs_reader_export::native_initial_retirement_source_requirements()
            .map_err(|_| BudgetFailure::InvalidClaim)?[1];
        self.reserve_live(
            Live {
                bytes: source
                    .allocation_bytes()
                    .map_err(|_| BudgetFailure::Limit)?,
                ipc_bytes: source.early_ipc_bytes,
                ..Live::default()
            },
            Reservation::None,
        )
    }
    pub(crate) fn matches_import_retirement_notification(&self, payment: &Permit) -> bool {
        let Ok(source) = crate::hdfs_reader_export::native_initial_retirement_source_requirements()
        else {
            return false;
        };
        let Ok(bytes) = source[1].allocation_bytes() else {
            return false;
        };
        let Some(bytes) = bytes.checked_add(std::mem::size_of::<Permit>()) else {
            return false;
        };
        payment.belongs_to(self)
            && payment.claim()
                == Live {
                    bytes,
                    ipc_bytes: source[1].early_ipc_bytes,
                    ..Live::default()
                }
    }
    /// Browser copies remain in the same original Root retained-data share.
    pub fn reserve_discovery_projection(&self, bytes: usize) -> BudgetResult<Permit> {
        self.reserve_live(
            Live {
                bytes,
                retained_bytes: bytes,
                ..Live::default()
            },
            Reservation::None,
        )
    }
    /// Caller-owned Rust keytab/reply/crypto IO/config/controller storage.
    /// This is the SAME original Job/aggregate payment and additionally competes
    /// with provider outputs/contexts for the unchanged 16 MiB Kerberos sublimit.
    /// Generic executor, thread, platform/socket-buffer or RSS quotes must not
    /// be relabelled as Rust crypto owners. The caller still proves the quote.
    pub fn reserve_kerberos_owned(&self, bytes: usize) -> BudgetResult<Permit> {
        self.reserve_live(
            Live {
                bytes,
                kerberos_bytes: bytes,
                ..Live::default()
            },
            Reservation::None,
        )
    }
    /// Actual private metadata frame backing, paid simultaneously in the same
    /// original byte and IPC dimensions before allocation.
    pub fn reserve_ipc_owned(&self, bytes: usize) -> BudgetResult<Permit> {
        self.reserve_live(
            Live {
                bytes,
                ipc_bytes: bytes,
                ..Live::default()
            },
            Reservation::None,
        )
    }
    /// A service capsule is both crypto-owned memory and retained IPC backing.
    /// One actual Permit pays all three axes and survives zeroize/free.
    pub fn reserve_kerberos_ipc_owned(&self, bytes: usize) -> BudgetResult<Permit> {
        self.reserve_live(
            Live {
                bytes,
                kerberos_bytes: bytes,
                ipc_bytes: bytes,
                ..Live::default()
            },
            Reservation::None,
        )
    }
    /// Original owned task whose selected Rust future quote contains crypto
    /// caller state. Retain the same task count and original payment through
    /// actual producer completion; a mixed future is conservatively included.
    pub fn reserve_kerberos_task(&self, bytes: usize) -> BudgetResult<Permit> {
        self.reserve_live(
            Live {
                bytes,
                kerberos_bytes: bytes,
                tasks: 1,
                ..Live::default()
            },
            Reservation::None,
        )
    }
    /// Call before real task creation; retain until that actual producer is joined.
    pub fn reserve_task(&self, bytes: usize) -> BudgetResult<Permit> {
        self.reserve_live(
            Live {
                bytes,
                tasks: 1,
                ..Live::default()
            },
            Reservation::None,
        )
    }
    pub fn reserve_queue(&self, bytes: usize) -> BudgetResult<Permit> {
        self.reserve_live(
            Live {
                bytes,
                queued_operations: 1,
                ..Live::default()
            },
            Reservation::None,
        )
    }
    /// Future local Reader admission only. Not cross-process funding or reap proof.
    pub fn reserve_reader(&self, bytes: usize) -> BudgetResult<Permit> {
        self.reserve_live(
            Live {
                bytes,
                readers: 1,
                ..Live::default()
            },
            Reservation::None,
        )
    }
    pub fn reserve_dn_attempt(&self, bytes: usize) -> BudgetResult<Permit> {
        self.reserve_live(
            Live {
                bytes,
                dn_attempts: 1,
                ..Live::default()
            },
            Reservation::None,
        )
    }
    /// Use ONLY for `prisena_hdfs_auth::prepare`, not provider work. Its one exact
    /// 256 KiB reservation is separate from the strict provider/GSS 16 MiB cap.
    pub fn preparation_funding(&self) -> PreparationFunding {
        PreparationFunding(self.clone())
    }
    pub fn reserve_kdc_exchange(&self, max_stream_bytes: u64) -> BudgetResult<KdcAllowance> {
        if max_stream_bytes == 0 || max_stream_bytes > KDC_STREAM_CEILING {
            return Err(BudgetFailure::InvalidClaim);
        }
        let payment = self.reserve_live(
            Live {
                bytes: std::mem::size_of::<KdcAllowance>() + MUTEX_BACKING_BYTES,
                kerberos_bytes: std::mem::size_of::<KdcAllowance>() + MUTEX_BACKING_BYTES,
                ..Live::default()
            },
            Reservation::Kdc(max_stream_bytes),
        )?;
        Ok(KdcAllowance {
            operation: self.clone(),
            maximum: max_stream_bytes,
            state: OwnedMutex::new(KdcState::default()),
            _payment: payment,
        })
    }
    pub fn begin_nn(&self, allowance: ConnectionAllowance) -> BudgetResult<NnFunding> {
        let channel = self
            .0
            .aggregate
            .try_nn_channel(NnChannelClass::Priority)?
            .ok_or(BudgetFailure::Limit)?;
        self.begin_nn_reserved_owned(allowance, channel)
    }
    /// A newly reserved channel has not allocated shared backing. Prepay the
    /// complete existing controller/backing quote before constructing its Arc.
    /// The returned NnFunding keeps this single payment until after Arc Drop.
    pub fn begin_nn_reserved_owned(
        &self,
        allowance: ConnectionAllowance,
        channel: NnChannelReservation,
    ) -> BudgetResult<NnFunding> {
        self.begin_nn_owned_with(allowance, channel, Arc::new)
    }
    fn begin_nn_owned_with(
        &self,
        allowance: ConnectionAllowance,
        channel: NnChannelReservation,
        make_arc: impl FnOnce(NnChannelReservation) -> Arc<NnChannelReservation>,
    ) -> BudgetResult<NnFunding> {
        let payment = self.reserve_nn_funding(allowance, &channel)?;
        // The private seam lets unit tests prove no constructor is invoked on
        // payment refusal. Production always passes the actual Arc::new above.
        Ok(self.paid_nn_funding(allowance, make_arc(channel), payment))
    }
    /// Already-shared channel backing must be prepaid by its original caller
    /// before that Arc exists (the discovery actor retains that original hold).
    /// Fresh reservations should use begin_nn_reserved_owned instead.
    pub fn begin_nn_reserved(
        &self,
        allowance: ConnectionAllowance,
        channel: Arc<NnChannelReservation>,
    ) -> BudgetResult<NnFunding> {
        let payment = self.reserve_nn_funding(allowance, &channel)?;
        Ok(self.paid_nn_funding(allowance, channel, payment))
    }
    fn reserve_nn_funding(
        &self,
        allowance: ConnectionAllowance,
        channel: &NnChannelReservation,
    ) -> BudgetResult<Permit> {
        if !std::ptr::eq(channel.aggregate, self.0.aggregate) {
            return Err(BudgetFailure::InvalidClaim);
        }
        if allowance.max_calls > NN_CALL_CEILING
            || allowance.max_stream_bytes == 0
            || allowance.max_stream_bytes > NN_STREAM_CEILING
            || allowance.max_admitted_logical_bytes == 0
            || allowance.max_admitted_logical_bytes > 64 * MIB as u64
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        channel
            .state
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| BudgetFailure::InvalidClaim)?;
        self.reserve_live(
            Live {
                bytes: std::mem::size_of::<NnFunding>()
                    + MUTEX_BACKING_BYTES
                    + std::mem::size_of::<NnChannelReservation>()
                    + ARC_HEADER_BYTES,
                // This dedicated mixed NN controller owns authentication IO too.
                // Keep its entire existing Rust/control quote in the sublimit.
                kerberos_bytes: std::mem::size_of::<NnFunding>() + MUTEX_BACKING_BYTES,
                ..Live::default()
            },
            Reservation::Nn(allowance),
        )
        .inspect_err(|_| channel.release())
    }
    fn paid_nn_funding(
        &self,
        allowance: ConnectionAllowance,
        channel: Arc<NnChannelReservation>,
        payment: Permit,
    ) -> NnFunding {
        NnFunding {
            operation: self.clone(),
            allowance,
            state: OwnedMutex::new(NnState::default()),
            _payment: payment,
            _channel: channel,
        }
    }
    fn reserve_live(&self, claim: Live, reservation: Reservation) -> BudgetResult<Permit> {
        self.reserve_live_with_ipc_ceiling(claim, reservation, OPERATION_LIMITS.ipc_bytes)
    }
    fn reserve_live_with_ipc_ceiling(
        &self,
        mut claim: Live,
        reservation: Reservation,
        ipc_ceiling: usize,
    ) -> BudgetResult<Permit> {
        // Inline permit bookkeeping is also paid, separately from provider bytes.
        claim.bytes = claim
            .bytes
            .checked_add(std::mem::size_of::<Permit>())
            .ok_or(BudgetFailure::Limit)?;
        if claim.retained_bytes != 0 {
            claim.retained_bytes = claim
                .retained_bytes
                .checked_add(std::mem::size_of::<Permit>())
                .ok_or(BudgetFailure::Limit)?;
        }
        let mut aggregate = lock(&self.0.aggregate.state);
        let mut root = self.0.root.as_ref().map(|root| lock(&root.0.state));
        let mut operation = lock(&self.0.state);
        self.check_state(&operation)?;
        if aggregate.fault || root.as_ref().is_some_and(|r| r.fault) {
            return Err(BudgetFailure::Accounting);
        }
        let global_next = aggregate
            .live
            .add(claim)
            .filter(|n| n.fits(AGGREGATE_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        let op_next = operation
            .live
            .add(claim)
            .filter(|n| n.fits(OPERATION_LIMITS) && n.ipc_bytes <= ipc_ceiling)
            .ok_or(BudgetFailure::Limit)?;
        let root_claim = claim.root_projection();
        let root_next = if root_claim != Live::default() {
            Some(
                root.as_ref()
                    .ok_or(BudgetFailure::InvalidClaim)?
                    .live
                    .add(root_claim)
                    .filter(|n| n.fits(ROOT_LIMITS))
                    .ok_or(BudgetFailure::Limit)?,
            )
        } else {
            None
        };
        let assigned = reservation.assign(operation.assigned, operation.preparation_issued)?;
        // A typed reading operation has an additional NN-RPC/DN-segment
        // assignment domain. Do not reinterpret legacy KDC/NN-connection units.
        let reading_transport = operation
            .reading_transport
            .map(|state| match reservation {
                Reservation::Nn(allowance) => state.with_host_assignment(allowance),
                _ => Ok(state),
            })
            .transpose()?;
        // All fallible checks precede these commits; a refused admission spends none.
        aggregate.live = global_next;
        aggregate.peak = aggregate.peak.maximum(global_next);
        operation.live = op_next;
        operation.peak = operation.peak.maximum(op_next);
        operation.assigned = assigned;
        operation.reading_transport = reading_transport;
        if matches!(reservation, Reservation::Preparation) {
            operation.preparation_issued = true;
        }
        if let (Some(root), Some(next)) = (root.as_mut(), root_next) {
            root.live = next;
        }
        Ok(Permit {
            operation: self.clone(),
            claim,
            nn_unreserved: 0,
        })
    }
    fn record(&self, event: Event, valid_attempt: bool) {
        // Fixed lock ordering. No heap allocation, formatting, yield or panic.
        let mut aggregate = lock(&self.0.aggregate.state);
        let mut operation = lock(&self.0.state);
        if !aggregate.spent.record(event) {
            aggregate.fault = true;
        }
        if aggregate.fault {
            operation.fault = true;
        }
        if !operation.spent.record(event) {
            operation.fault = true;
        }
        let spent = operation.spent;
        let stream_ok = spent
            .kdc_sent
            .checked_add(spent.kdc_received)
            .is_some_and(|n| n <= operation.assigned.kdc_stream_bytes)
            && spent
                .nn_sent
                .checked_add(spent.nn_received)
                .is_some_and(|n| n <= operation.assigned.nn_stream_bytes);
        let logical_ok = spent
            .kdc_logical_request
            .checked_add(spent.kdc_logical_reply)
            .is_some_and(|n| n <= KDC_LOGICAL_CEILING);
        if !valid_attempt
            || !stream_ok
            || !logical_ok
            || spent.nn_calls > u64::from(operation.assigned.nn_calls)
            || spent.nn_logical_admitted > operation.assigned.nn_logical_bytes
            || spent.nn_logical_delivered > spent.nn_logical_admitted
            || spent.inspected_entries > 10_000
        {
            operation.fault = true;
        }
    }
}
#[derive(Clone, Copy)]
enum Reservation {
    None,
    Preparation,
    Kdc(u64),
    Nn(ConnectionAllowance),
}
impl Reservation {
    fn assign(
        self,
        mut assigned: AssignedSnapshot,
        preparation_issued: bool,
    ) -> BudgetResult<AssignedSnapshot> {
        // A physical attempt is pre-admitted before either protocol can create
        // a socket. Unused assignments remain burned with the other allowances.
        if matches!(self, Self::Kdc(_) | Self::Nn(_)) {
            assigned.physical_attempts = assigned
                .physical_attempts
                .checked_add(1)
                .filter(|n| *n <= PHYSICAL_ATTEMPT_CEILING)
                .ok_or(BudgetFailure::Limit)?;
        }
        match self {
            Self::None => {}
            Self::Preparation => {
                if preparation_issued {
                    return Err(BudgetFailure::Closed);
                }
            }
            Self::Kdc(bytes) => {
                assigned.kdc_exchanges = assigned
                    .kdc_exchanges
                    .checked_add(1)
                    .filter(|n| *n <= KDC_EXCHANGE_CEILING)
                    .ok_or(BudgetFailure::Limit)?;
                assigned.kdc_stream_bytes = assigned
                    .kdc_stream_bytes
                    .checked_add(bytes)
                    .filter(|n| *n <= KDC_STREAM_CEILING)
                    .ok_or(BudgetFailure::Limit)?;
            }
            Self::Nn(allowance) => {
                assigned.nn_connections = assigned
                    .nn_connections
                    .checked_add(1)
                    .filter(|n| *n <= 192)
                    .ok_or(BudgetFailure::Limit)?;
                assigned.nn_calls = assigned
                    .nn_calls
                    .checked_add(allowance.max_calls)
                    .filter(|n| *n <= NN_CALL_CEILING)
                    .ok_or(BudgetFailure::Limit)?;
                assigned.nn_stream_bytes = assigned
                    .nn_stream_bytes
                    .checked_add(allowance.max_stream_bytes)
                    .filter(|n| *n <= NN_STREAM_CEILING)
                    .ok_or(BudgetFailure::Limit)?;
                assigned.nn_logical_bytes = assigned
                    .nn_logical_bytes
                    .checked_add(allowance.max_admitted_logical_bytes)
                    .filter(|n| *n <= NN_LOGICAL_CEILING)
                    .ok_or(BudgetFailure::Limit)?;
            }
        }
        Ok(assigned)
    }
}
/// No Clone. Place this field after every dependent allocation/owner so it Drops
/// last. Shared values must retain this original permit through their last Arc.
#[must_use]
pub struct Permit {
    operation: OperationAccount,
    claim: Live,
    nn_unreserved: usize,
}
mod permit_split;
impl Permit {
    /// Requested live ownership only; never a join or resource-release receipt.
    pub fn claim(&self) -> Live {
        self.claim
    }
    pub(crate) fn belongs_to(&self, original: &OperationAccount) -> bool {
        Arc::ptr_eq(
            self.operation.0.0.as_ref().expect("live permit account"),
            original.0.0.as_ref().expect("live original account"),
        )
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        let mut aggregate = lock(&self.operation.0.aggregate.state);
        let mut root = self
            .operation
            .0
            .root
            .as_ref()
            .map(|root| lock(&root.0.state));
        let mut operation = lock(&self.operation.0.state);
        if !remove(&mut aggregate.live, self.claim) {
            aggregate.fault = true;
        }
        if !remove(&mut operation.live, self.claim) {
            operation.fault = true;
        }
        if let Some(root) = root.as_mut()
            && !remove(&mut root.live, self.claim.root_projection())
        {
            root.fault = true;
        }
        if let Some(remaining) = aggregate.nn_unreserved.checked_sub(self.nn_unreserved) {
            aggregate.nn_unreserved = remaining;
        } else {
            aggregate.fault = true;
        }
        drop(operation);
        drop(root);
        drop(aggregate);
        if self.nn_unreserved > 0 {
            self.operation.0.aggregate.nn_changed.notify_waiters();
        }
        // Assigned and spent are intentionally untouched, including unused shares.
    }
}
impl HostFunding for OperationAccount {
    type Permit = Permit;
    fn reserve(&self, _kind: AllocationKind, bytes: usize) -> HostResult<Permit> {
        if bytes == 0 {
            return Err(HostFailure::Budget);
        }
        self.reserve_live(
            Live {
                bytes,
                kerberos_bytes: bytes,
                ..Live::default()
            },
            Reservation::None,
        )
        .map_err(host_failure)
    }
}
pub struct PreparationFunding(OperationAccount);
impl HostFunding for PreparationFunding {
    type Permit = Permit;
    fn reserve(&self, kind: AllocationKind, bytes: usize) -> HostResult<Permit> {
        if kind != AllocationKind::Working || bytes != PREPARATION_BYTES {
            return Err(HostFailure::Budget);
        }
        self.0
            .reserve_live(
                Live {
                    bytes,
                    ..Live::default()
                },
                Reservation::Preparation,
            )
            .map_err(host_failure)
    }
}
fn host_failure(failure: BudgetFailure) -> HostFailure {
    if failure == BudgetFailure::Deadline {
        HostFailure::Deadline
    } else {
        HostFailure::Budget
    }
}
fn nn_failure(failure: BudgetFailure) -> NnFailure {
    if failure == BudgetFailure::Deadline {
        NnFailure::Deadline
    } else {
        NnFailure::Funding
    }
}

#[derive(Default)]
struct KdcState {
    sent: u64,
    received: u64,
    fault: bool,
}
impl PoisonState for KdcState {
    fn mark_fault(&mut self) {
        self.fault = true;
    }
}
/// One owned exchange budget. No Clone, refund, retry or replacement authority.
/// Check remaining_stream before each syscall; record its actual byte count before
/// any subsequent cancellation/deadline/error check. Keep socket before payment.
pub struct KdcAllowance {
    operation: OperationAccount,
    maximum: u64,
    state: OwnedMutex<KdcState>,
    _payment: Permit,
}
impl KdcAllowance {
    pub fn remaining_stream(&self) -> BudgetResult<u64> {
        self.operation.checkpoint()?;
        let state = lock(&self.state);
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        state
            .sent
            .checked_add(state.received)
            .and_then(|used| self.maximum.checked_sub(used))
            .ok_or(BudgetFailure::Accounting)
    }
    pub fn record_sent(&self, bytes: u64) {
        self.record(bytes, true);
    }
    pub fn record_received(&self, bytes: u64) {
        self.record(bytes, false);
    }
    pub fn record_logical_request(&self, bytes: u64) {
        self.operation.record(Event::KdcLogicalRequest(bytes), true);
    }
    pub fn record_logical_reply(&self, bytes: u64) {
        self.operation.record(Event::KdcLogicalReply(bytes), true);
    }
    fn record(&self, bytes: u64, sent: bool) {
        let mut state = lock(&self.state);
        let value = if sent { state.sent } else { state.received };
        let sum = value.checked_add(bytes);
        if sent {
            state.sent = sum.unwrap_or(u64::MAX);
        } else {
            state.received = sum.unwrap_or(u64::MAX);
        }
        if sum.is_none()
            || state
                .sent
                .checked_add(state.received)
                .is_none_or(|n| n > self.maximum)
        {
            state.fault = true;
        }
        let valid = !state.fault;
        self.operation.record(
            if sent {
                Event::KdcSent(bytes)
            } else {
                Event::KdcReceived(bytes)
            },
            valid,
        );
    }
}
#[derive(Default)]
struct NnState {
    connected: bool,
    spent: SpendingSnapshot,
    fault: bool,
}
impl PoisonState for NnState {
    fn mark_fault(&mut self) {
        self.fault = true;
    }
}
/// One nonreusable attempt. The full share is assigned at begin_nn, before a
/// socket can exist; reserve_connection verifies the exact share once.
pub struct NnFunding {
    operation: OperationAccount,
    allowance: ConnectionAllowance,
    state: OwnedMutex<NnState>,
    _channel: Arc<NnChannelReservation>,
    _payment: Permit,
}
impl Drop for NnFunding {
    fn drop(&mut self) {
        self._channel.release();
    }
}
impl NnFunding {
    pub fn allowance(&self) -> ConnectionAllowance {
        self.allowance
    }
    /// Native adapter calls this only after consuming/closing its sole client.
    pub(crate) fn connection_closed(&self) {
        self._channel.release();
    }

    fn claim(&self, claim: Claim) -> BudgetResult<Permit> {
        let retained = matches!(
            claim.kind,
            ResourceKind::Directory | ResourceKind::Listing | ResourceKind::Cursor
        );
        let shape_ok = match claim.kind {
            ResourceKind::Connection => {
                claim.bytes == CONNECTION_PLATFORM_BYTES + CONNECTION_RUST_OWNER_BYTES
                    && claim.channels == 1
                    && claim.directories == 0
                    && claim.entries == 0
                    && claim.cursors == 0
            }
            ResourceKind::Directory => {
                claim.channels == 0
                    && claim.directories == 1
                    && claim.entries == 0
                    && claim.cursors == 0
            }
            ResourceKind::Listing => {
                claim.channels == 0
                    && claim.directories == 0
                    && claim.entries <= 4_096
                    && claim.cursors == 0
            }
            ResourceKind::Cursor => {
                claim.channels == 0
                    && claim.directories == 0
                    && claim.entries == 0
                    && claim.cursors == 1
            }
            _ => {
                claim.channels == 0
                    && claim.directories == 0
                    && claim.entries == 0
                    && claim.cursors == 0
            }
        };
        if !shape_ok || claim.bytes == 0 {
            return Err(BudgetFailure::InvalidClaim);
        }
        self.operation.reserve_live(
            Live {
                bytes: claim.bytes,
                kerberos_bytes: match claim.kind {
                    ResourceKind::Connection => CONNECTION_RUST_OWNER_BYTES,
                    ResourceKind::Context
                    | ResourceKind::CryptoControl
                    | ResourceKind::DecodedRecord => claim.bytes,
                    _ => 0,
                },
                retained_bytes: if retained { claim.bytes } else { 0 },
                nn_channels: claim.channels,
                directories: claim.directories,
                entries: claim.entries,
                cursors: claim.cursors,
                ..Live::default()
            },
            Reservation::None,
        )
    }
}
impl Funding for NnFunding {
    type Permit = Permit;
    fn reserve_connection(
        &self,
        claim: Claim,
        allowance: ConnectionAllowance,
    ) -> prisena_hdfs_nn::Result<Permit> {
        let mut state = lock(&self.state);
        if state.fault
            || state.connected
            || self._channel.state.load(Ordering::Acquire) != 1
            || allowance != self.allowance
            || claim.kind != ResourceKind::Connection
        {
            return Err(NnFailure::Funding);
        }
        // One-use even when admission itself fails; no same-attempt reuse.
        state.connected = true;
        match self.claim(claim) {
            Ok(permit) => Ok(permit),
            Err(failure) => {
                state.fault = true;
                Err(nn_failure(failure))
            }
        }
    }
    fn reserve(&self, claim: Claim) -> prisena_hdfs_nn::Result<Permit> {
        let state = lock(&self.state);
        if state.fault || !state.connected || claim.kind == ResourceKind::Connection {
            return Err(NnFailure::Funding);
        }
        self.claim(claim).map_err(nn_failure)
    }
    fn record(&self, spending: Spending) {
        let mut state = lock(&self.state);
        if !state.spent.record(Event::Nn(spending)) {
            state.fault = true;
        }
        if !state.connected
            || state
                .spent
                .nn_sent
                .checked_add(state.spent.nn_received)
                .is_none_or(|n| n > self.allowance.max_stream_bytes)
            || state.spent.nn_calls > u64::from(self.allowance.max_calls)
            || state.spent.nn_logical_admitted > self.allowance.max_admitted_logical_bytes
            || state.spent.nn_logical_delivered > state.spent.nn_logical_admitted
        {
            state.fault = true;
        }
        self.operation.record(Event::Nn(spending), !state.fault);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn operation() -> OperationAccount {
        HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(10))
            .expect("original operation")
    }
    fn allowance() -> ConnectionAllowance {
        ConnectionAllowance {
            max_calls: 2,
            max_stream_bytes: 1024,
            max_admitted_logical_bytes: 1024,
        }
    }
    fn claim(kind: ResourceKind, bytes: usize) -> Claim {
        Claim {
            kind,
            bytes,
            channels: 0,
            directories: 0,
            entries: 0,
            cursors: 0,
        }
    }
    fn connect(funding: &NnFunding) -> Permit {
        funding
            .reserve_connection(
                Claim {
                    channels: 1,
                    ..claim(
                        ResourceKind::Connection,
                        CONNECTION_PLATFORM_BYTES + CONNECTION_RUST_OWNER_BYTES,
                    )
                },
                allowance(),
            )
            .expect("original connection payment")
    }

    #[test]
    fn normal_nn_crypto_owners_share_the_original_kerberos_dimension() {
        let _nn_serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let operation = operation();
        let original = operation.snapshot().live;
        let funding = operation.begin_nn(allowance()).expect("original NN share");
        let connection = connect(&funding);
        let baseline = operation.snapshot().live;
        let ordinary = funding
            .reserve(claim(ResourceKind::Control, MIB))
            .expect("RPC control");
        assert_eq!(
            operation.snapshot().live.kerberos_bytes,
            baseline.kerberos_bytes
        );
        let crypto = funding
            .reserve(claim(ResourceKind::CryptoControl, MIB))
            .expect("crypto control");
        let decoded = funding
            .reserve(claim(ResourceKind::DecodedRecord, 64 * 1024))
            .expect("decoded record");
        let context = funding
            .reserve(claim(ResourceKind::Context, 2 * MIB))
            .expect("context");
        let live = operation.snapshot().live;
        assert_eq!(
            live.kerberos_bytes - baseline.kerberos_bytes,
            3 * MIB + 64 * 1024
        );
        assert_eq!(
            live.bytes - baseline.bytes,
            4 * MIB + 64 * 1024 + 4 * std::mem::size_of::<Permit>()
        );
        drop((ordinary, crypto, decoded, context));
        assert_eq!(operation.snapshot().live, baseline);
        drop((connection, funding));
        assert_eq!(operation.snapshot().live, original);
        assert!(!operation.snapshot().accounting_fault);
    }

    #[test]
    fn normal_nn_controller_and_connection_keep_original_distinct_payments() {
        let _nn_serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let operation = operation();
        let original = operation.snapshot().live;
        let funding = operation.begin_nn(allowance()).expect("original NN share");
        let controller = operation.snapshot().live;
        assert_eq!(
            controller.kerberos_bytes - original.kerberos_bytes,
            std::mem::size_of::<NnFunding>() + MUTEX_BACKING_BYTES
        );
        let connection = connect(&funding);
        let connected = operation.snapshot().live;
        assert_eq!(
            connected.kerberos_bytes - controller.kerberos_bytes,
            CONNECTION_RUST_OWNER_BYTES
        );
        assert_eq!(
            connected.bytes - controller.bytes,
            CONNECTION_PLATFORM_BYTES + CONNECTION_RUST_OWNER_BYTES + std::mem::size_of::<Permit>()
        );
        assert_eq!(connected.nn_channels - controller.nn_channels, 1);
        let assigned = operation.snapshot().assigned;
        assert_eq!(assigned.nn_connections, 1);
        drop(connection);
        assert_eq!(operation.snapshot().live, controller);
        drop(funding);
        assert_eq!(operation.snapshot().live, original);
        assert_eq!(operation.snapshot().assigned, assigned);
        assert!(!operation.snapshot().accounting_fault);
    }
    #[test]
    fn hdfs_repair_channel_reservation_is_single_use_and_free_queue_is_not_required() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let host =
            crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::new()
                .unwrap();
        host.block_on(async {
            let aggregate = HdfsAggregate::global();
            let channel = Arc::new(
                aggregate
                    .reserve_nn_channel(
                        NnChannelClass::Priority,
                        Instant::now() + Duration::from_secs(10),
                    )
                    .await
                    .unwrap(),
            );
            let a = operation();
            let b = operation();
            let funding = a.begin_nn_reserved(allowance(), channel.clone()).unwrap();
            assert!(matches!(
                b.begin_nn_reserved(allowance(), channel.clone()),
                Err(BudgetFailure::InvalidClaim)
            ));
            drop(funding);
            assert!(!channel.is_reserved());
            assert!(matches!(
                b.begin_nn_reserved(allowance(), channel),
                Err(BudgetFailure::InvalidClaim)
            ));
            let before = aggregate.snapshot().live;
            let waiters = (0..AGGREGATE_LIMITS.queued_operations)
                .map(|_| NnWaiter::new(aggregate, NnChannelClass::Priority).unwrap())
                .collect::<Vec<_>>();
            let free = aggregate
                .reserve_nn_channel(
                    NnChannelClass::Priority,
                    Instant::now() + Duration::from_secs(10),
                )
                .await
                .unwrap();
            assert_eq!(
                aggregate.snapshot().live.queued_operations,
                AGGREGATE_LIMITS.queued_operations
            );
            drop((free, waiters));
            assert_eq!(
                aggregate.snapshot().live.queued_operations,
                before.queued_operations
            );
        })
        .unwrap();
    }

    #[test]
    fn hd10_owned_nn_channel_prepaid_before_arc_and_refusal_releases_the_original_slot() {
        use std::cell::Cell;
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let operation = operation();
        let original = operation.snapshot().live;
        let reserved_before = lock(&aggregate.state).nn_reserved;
        // Refuse on the unchanged original Kerberos dimension without actually
        // allocating a large payload. This exercises reserve_live's failure,
        // rather than replacing the production payment with a fake receipt.
        let pressure = operation
            .reserve_kerberos_owned(OPERATION_LIMITS.kerberos_bytes - original.kerberos_bytes)
            .unwrap();
        let pressured = operation.snapshot();
        let channel = aggregate
            .try_nn_channel(NnChannelClass::Priority)
            .unwrap()
            .unwrap();
        assert_eq!(lock(&aggregate.state).nn_reserved, reserved_before + 1);
        let allocations = Cell::new(0usize);
        let result = operation.begin_nn_owned_with(allowance(), channel, |channel| {
            allocations.set(allocations.get() + 1);
            Arc::new(channel)
        });
        assert!(matches!(result, Err(BudgetFailure::Limit)));
        assert_eq!(
            allocations.get(),
            0,
            "refused payment must precede Arc allocation"
        );
        assert_eq!(lock(&aggregate.state).nn_reserved, reserved_before);
        assert_eq!(operation.snapshot().live, pressured.live);
        assert_eq!(operation.snapshot().assigned, pressured.assigned);
        drop(pressure);
        assert_eq!(operation.snapshot().live, original);

        let channel = aggregate
            .try_nn_channel(NnChannelClass::Priority)
            .unwrap()
            .unwrap();
        let expected_bytes = std::mem::size_of::<NnFunding>()
            + MUTEX_BACKING_BYTES
            + std::mem::size_of::<NnChannelReservation>()
            + ARC_HEADER_BYTES
            + std::mem::size_of::<Permit>();
        let funding = operation
            .begin_nn_owned_with(allowance(), channel, |channel| {
                // The exact existing full quote is already live at the actual Arc
                // constructor point, with no temporary second backing payment.
                assert_eq!(
                    operation.snapshot().live.bytes,
                    original.bytes + expected_bytes
                );
                allocations.set(allocations.get() + 1);
                Arc::new(channel)
            })
            .unwrap();
        assert_eq!(allocations.get(), 1);
        assert_eq!(
            operation.snapshot().live.bytes,
            original.bytes + expected_bytes
        );
        assert_eq!(lock(&aggregate.state).nn_reserved, reserved_before + 1);
        let assigned = operation.snapshot().assigned;
        drop(funding);
        assert_eq!(lock(&aggregate.state).nn_reserved, reserved_before);
        assert_eq!(operation.snapshot().live, original);
        assert_eq!(
            operation.snapshot().assigned,
            assigned,
            "retirement never refunds assigned work"
        );
        assert!(!operation.snapshot().accounting_fault);
    }
}

#[cfg(test)]
mod initial_retirement_ipc_tests {
    use super::*;
    use std::mem::size_of;
    #[test]
    fn actual_source_and_import_prior_wallets_pay_exact_early_ipc_and_reject_zero_ipc_claims() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let source = aggregate.begin_root().unwrap();
        let open = aggregate
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap();
        let source_base = source.retained();
        let open_base = open.snapshot().live;
        let requirements =
            crate::hdfs_reader_export::native_initial_retirement_source_requirements().unwrap();
        // Same correct live byte count and owning wallet, but IPC0, cannot pass
        // the exact pre-Node source check now used by the production caller.
        let unpaid = source
            .reserve_owned(requirements[0].allocation_bytes().unwrap())
            .unwrap();
        assert!(!source.matches_source_retirement_notification(&unpaid));
        drop(unpaid);
        let unpaid = open
            .reserve_owned(requirements[1].allocation_bytes().unwrap())
            .unwrap();
        assert!(!open.matches_import_retirement_notification(&unpaid));
        drop(unpaid);
        assert_eq!(source.retained(), source_base);
        assert_eq!(open.snapshot().live, open_base);
        let source_payment = source.reserve_source_retirement_notification().unwrap();
        let import_payment = open.reserve_import_retirement_notification().unwrap();
        assert!(source.matches_source_retirement_notification(&source_payment));
        assert!(open.matches_import_retirement_notification(&import_payment));
        assert_eq!(
            source.retained().bytes - source_base.bytes,
            requirements[0].allocation_bytes().unwrap() + size_of::<RootReservation>()
        );
        assert_eq!(
            source.retained().ipc_bytes - source_base.ipc_bytes,
            requirements[0].early_ipc_bytes
        );
        assert_eq!(
            open.snapshot().live.bytes - open_base.bytes,
            requirements[1].allocation_bytes().unwrap() + size_of::<Permit>()
        );
        assert_eq!(
            open.snapshot().live.ipc_bytes - open_base.ipc_bytes,
            requirements[1].early_ipc_bytes
        );
        let before_foreign_wallets = aggregate.snapshot().live;
        let foreign_source = aggregate.begin_root().unwrap();
        let foreign_open = aggregate
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap();
        assert!(!foreign_source.matches_source_retirement_notification(&source_payment));
        assert!(!foreign_open.matches_import_retirement_notification(&import_payment));
        // The unrelated Root control itself consumes the SAME aggregate's
        // retained-byte ceiling. Its identity checks are complete; physically
        // retire these real unused foreign wallets before testing saturation
        // of this original Root rather than exceeding the shared ceiling.
        drop(foreign_source);
        drop(foreign_open);
        assert_eq!(aggregate.snapshot().live, before_foreign_wallets);
        // Loan lifetime component only: these aliases do not mint a native
        // receiver/proof or establish its physical free. The actual existing
        // role finalizer retains this same affine payment through late owners.
        let source_alias = Arc::new(source_payment);
        let source_late = source_alias.clone();
        let import_alias = Arc::new(import_payment);
        let import_late = import_alias.clone();
        drop(source_alias);
        drop(import_alias);
        assert_eq!(
            source.retained().ipc_bytes - source_base.ipc_bytes,
            requirements[0].early_ipc_bytes
        );
        assert_eq!(
            open.snapshot().live.ipc_bytes - open_base.ipc_bytes,
            requirements[1].early_ipc_bytes
        );
        drop(source_late);
        drop(import_late);
        assert_eq!(source.retained(), source_base);
        assert_eq!(open.snapshot().live, open_base);
        // Independently exhaust each actual ORIGINAL wallet, never constructing
        // a receiver or falling back to the other/Format/Bootstrap wallet.
        let source_pressure = source
            .reserve_owned(ROOT_LIMITS.bytes - source_base.bytes - size_of::<RootReservation>())
            .unwrap();
        let import_ok = open.reserve_import_retirement_notification().unwrap();
        assert!(source.reserve_source_retirement_notification().is_err());
        assert!(open.matches_import_retirement_notification(&import_ok));
        drop(import_ok);
        drop(source_pressure);
        let import_pressure = open
            .reserve_owned(OPERATION_LIMITS.bytes - open_base.bytes - size_of::<Permit>())
            .unwrap();
        let source_ok = source.reserve_source_retirement_notification().unwrap();
        assert!(open.reserve_import_retirement_notification().is_err());
        assert!(source.matches_source_retirement_notification(&source_ok));
        drop(source_ok);
        drop(import_pressure);
        assert_eq!(source.retained(), source_base);
        assert_eq!(open.snapshot().live, open_base);
    }
}

/// Readonly existing original Reading ceilings; creates no account or credit.
pub(crate) const fn selected_original_reading_limits() -> Live {
    OPERATION_LIMITS
}
