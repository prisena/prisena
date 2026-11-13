//! Original-paid Host connection bodies (ADR-0257).
//!
//! This invoice covers the two actual Arc allocations and the eight selected
//! native Mutex backends in ConnectionInner, plus newly allocated tracking.
//! It deliberately does not quote declarations' tree nodes, vector/string
//! backing, Tokio runtime, JobChannel, diagnostics, CancellationToken, or the
//! deep Tonic/h2 transport heap. Those owners require their own source hooks;
//! this API is neither transport admission nor a successful HDFS profile.
use super::{
    ConnectionInner, NativeConnectionControlFunding, NativeConnectionControlHostScope,
    NativeConnectionControlIdentity, NativeConnectionControlScopeKeeper,
    NativeConnectionControlSourceScope, WorkerConnection, WorkerConnectionError as Error,
};
use bytes::native_funding::ConnectionControlScopeRef;
use std::{
    alloc::Layout,
    any::Any,
    mem::ManuallyDrop,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicPtr, AtomicU8, AtomicUsize, Ordering},
    },
};

type Result<T> = std::result::Result<T, Error>;
const FAILURE: Error = Error::ProtocolFailure;
const PROCESS_BASE_IN_FLIGHT: u8 = 5;
const PROCESS_BASE_REPLIED: u8 = 6;
const PROCESS_BASE_FAILED: u8 = 7;
const PROCESS_BASE_CLAIMED: u8 = 8;

// A local `let value = *boxed` can retain the Box allocation until the end of
// its surrounding scope. This consuming function boundary ends the allocation
// owner BEFORE callers can destroy an original loan or its final Weak controls.
#[inline(never)]
#[allow(clippy::boxed_local)]
fn physically_unbox<T>(value: Box<T>) -> T {
    *value
}

/// Source-neutral ownership seam. Only an actual original-account implementation
/// can provide funding. An amount, identity echo or fixture implementation does
/// not qualify a production caller. The loan must not own a connection alias.
pub trait NativeHostBaseLoan: Send + 'static {
    fn poison_original(&self);
}
/// A real Core issuer checks its sealed original loan type and original identity
/// in matches; arbitrary caller booleans are not a native qualification.
pub trait NativeHostBasePayer {
    type Loan: NativeHostBaseLoan;
    fn check_current(&self) -> Result<()>;
    fn matches(&self, loan: &dyn Any) -> bool;
    fn reserve(&self, requested: Layout) -> Result<Self::Loan>;
}

trait Fee: Send {
    fn loan(&self) -> &dyn Any;
    fn poison(&self);
    fn release(self: Box<Self>) -> Option<Box<dyn Fee>>;
    fn next(&self) -> Option<&dyn Fee>;
}
struct OriginalFee<L: NativeHostBaseLoan> {
    next: Option<Box<dyn Fee>>,
    loan: Option<ManuallyDrop<L>>,
}
impl<L: NativeHostBaseLoan> Fee for OriginalFee<L> {
    fn loan(&self) -> &dyn Any {
        &**self.loan.as_ref().expect("owned original loan")
    }
    fn poison(&self) {
        self.loan
            .as_ref()
            .expect("owned original loan")
            .poison_original();
    }
    fn release(self: Box<Self>) -> Option<Box<dyn Fee>> {
        // Consuming the Box physically deallocates its envelope before the loan.
        let mut value = physically_unbox(self);
        let next = ManuallyDrop::new(value.next.take());
        let loan = value.loan.take().map(ManuallyDrop::into_inner);
        drop(value);
        drop(loan);
        ManuallyDrop::into_inner(next)
    }
    fn next(&self) -> Option<&dyn Fee> {
        self.next.as_deref()
    }
}
impl<L: NativeHostBaseLoan> Drop for OriginalFee<L> {
    fn drop(&mut self) {
        // Unknown/panicking paths cannot run a loan destructor from inside its
        // still allocated Box. Explicit release unboxes first.
        if let Some(next) = self.next.take() {
            std::mem::forget(next);
        }
    }
}
pub(super) struct RawChannelAllocationKeeper {
    channel: Option<Arc<super::job_channel::JobChannel>>,
    payment: ManuallyDrop<Option<bytes::native_funding::Charge>>,
}
impl RawChannelAllocationKeeper {
    fn try_retire(&mut self) -> Result<bool> {
        let Some(channel) = self.channel.take() else {
            return Ok(true);
        };
        if !channel.joined_owner_can_retire()
            || Arc::strong_count(&channel) != 1
            || Arc::weak_count(&channel) != 0
        {
            self.channel = Some(channel);
            return Ok(false);
        }
        let value = match Arc::try_unwrap(channel) {
            Ok(value) => value,
            Err(channel) => {
                self.channel = Some(channel);
                return Ok(false);
            }
        };
        // The realArc allocation is physicallyfree (noWeak precondition), then
        // deepdrop SAME requests/Mutex/connectionWeak before any fee returns.
        drop(value);
        super::source_thread::financial_observe(21, 0, 0, 0, 0);
        let fee = unsafe { ManuallyDrop::take(&mut self.payment) };
        self.payment = ManuallyDrop::new(None);
        drop(fee);
        Ok(true)
    }
}
impl Drop for RawChannelAllocationKeeper {
    fn drop(&mut self) {
        if let Some(channel) = self.channel.take() {
            std::mem::forget(channel);
        }
    }
}
struct Registry {
    _outer: Weak<WorkerConnection>,
    _inner: Weak<ConnectionInner>,
    fees: Option<Box<dyn Fee>>,
    fault: bool,
    // The existing, original-paid Registry is also the deferred-root link.
    // No new Box, list allocation, task or account is created on retirement.
    next_root: Option<NativeHostBaseOwner>,
    connection_identity: Option<NativeConnectionControlIdentity>,
    retained_source_binding: Option<super::retained_current::NativeRetainedSourceBinding>,
    connection_scope: Option<ConnectionControlScopeRef>,
    connection_keeper: Option<Box<dyn NativeConnectionControlScopeKeeper>>,
    // Actual existing Control/Bulk Buffer Handle outside keepers. These exact
    // two fixed slots live in the SAME prepaid RegistryBox, not its RootArc.
    tonic_buffer_keepers: [Option<tonic::transport::channel::NativeBufferHandleRetirement>; 2],
    tonic_buffers_installed: bool,
    source_controls_gone: AtomicBool,
    source_fault: AtomicBool,
    worker_lease: super::native_connection_control::WorkerLeaseOwner,
    worker_reaped: AtomicBool,
    // One source/financial attempt per actual epoch. Burn BEFORE Core may
    // reserve any Worker partition or allocate its lease/controller Box.
    worker_base_attempted: bool,
    // ONE actual persistent Worker highwater word. Its first genuine original
    // is independent of ordinary RoleControl retirement and stays until Reap.
    pregrant_highwater_original: Option<ManuallyDrop<bytes::native_funding::Charge>>,
    // Exact complete Control/Bulk ordinary-born Stage Boxes + ONE ended
    // receipt record, all prepaid by first actual original before144 to Reap.
    ping_staging_original: Option<ManuallyDrop<bytes::native_funding::Charge>>,
    raw_staging_original: Option<ManuallyDrop<bytes::native_funding::Charge>>,
    remote_raw_staging_original: Option<ManuallyDrop<bytes::native_funding::Charge>>,
    remote_raw_stage_sponsor: Option<super::reader_preparation::RemoteRawStageSponsor>,
    raw_channel_scope: Option<super::NativeJobEventScopePair>,
    raw_channel_scope_process: bool,
    native_runtime_seed: Option<Box<dyn super::native_job_event::NativeHostRuntimeSeedOwner>>,
    raw_channel_allocation: Option<RawChannelAllocationKeeper>,
    raw_stage_sponsor: Option<super::reader_preparation::RawStageSponsor>,
    epoch_stage_source_mask: u8,
}
impl Drop for Registry {
    fn drop(&mut self) {
        let _scope = ManuallyDrop::new(self.connection_scope.take());
        // No ordinary/unknown Drop returns this original persistent word debt.
        let _scalar = ManuallyDrop::new(self.pregrant_highwater_original.take());
        let _ping_staging = ManuallyDrop::new(self.ping_staging_original.take());
        let _raw_staging = ManuallyDrop::new(self.raw_staging_original.take());
        let _remote_raw_staging = ManuallyDrop::new(self.remote_raw_staging_original.take());
        if let Some(pair) = self.raw_channel_scope.as_ref() {
            pair.poison_source();
        }
        let _seed = ManuallyDrop::new(self.native_runtime_seed.take());
        let _raw_scope = ManuallyDrop::new(self.raw_channel_scope.take());
        let _raw_allocation = ManuallyDrop::new(self.raw_channel_allocation.take());
        // Unknown destruction retains WHOLE actual Handle keepers, never their
        // internal scopes/fees after the still-live physical Handle envelope.
        let _handles = ManuallyDrop::new(std::mem::take(&mut self.tonic_buffer_keepers));
        let keeper = ManuallyDrop::new(self.connection_keeper.take());
        if let Some(keeper) = &*keeper {
            keeper.poison_original();
        }
        // A callback panic, unknown alias or ordinary Drop cannot return credit.
        // The explicit consuming path removes fees only after physical shells.
        if let Some(fees) = self.fees.take() {
            std::mem::forget(fees);
        }
        if let Some(next) = self.next_root.take() {
            std::mem::forget(next);
        }
    }
}
/// Ownership of the four ALREADY EXISTING native threads. Retaining their
/// JoinHandles adds neither a thread nor another channel/pool. Thread packet,
/// platform stack and scheduler backing remain separate named census obligations.
pub(super) struct NativeHostThreads {
    state: std::sync::Mutex<HostThreadState>,
}
struct HostThreadState {
    handles: [Option<NativeHostThread>; 4],
    // Actual source working loans OUTSIDE closure/packet/JoinHandle lifetime.
    source_work: [Option<ManuallyDrop<bytes::native_funding::Charge>>; 4],
    started: [bool; 4],
    closed: bool,
    fault: bool,
    joining: usize,
}
enum NativeHostThread {
    Ordinary(std::thread::JoinHandle<()>),
    SourceJobs(super::source_thread::Handle),
}
impl NativeHostThread {
    fn is_finished(&self) -> bool {
        match self {
            Self::Ordinary(handle) => handle.is_finished(),
            Self::SourceJobs(handle) => handle.is_finished(),
        }
    }
    #[inline(never)]
    fn join(self) -> Result<Option<bytes::native_funding::Charge>> {
        match self {
            Self::Ordinary(handle) => handle.join().map(|()| None).map_err(|_| FAILURE),
            Self::SourceJobs(handle) => handle.join(),
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum HostThreadRole {
    Control,
    Bulk,
    Jobs,
    Shutdown,
}
impl Default for NativeHostThreads {
    fn default() -> Self {
        Self {
            state: std::sync::Mutex::new(HostThreadState {
                handles: [None, None, None, None],
                source_work: [None, None, None, None],
                started: [false; 4],
                closed: false,
                fault: false,
                joining: 0,
            }),
        }
    }
}
impl NativeHostThreads {
    pub(super) fn start(
        &self,
        role: HostThreadRole,
        work: impl FnOnce() + Send + 'static,
    ) -> Result<()> {
        let mut state = self.state.lock().map_err(|_| FAILURE)?;
        let slot = match role {
            HostThreadRole::Control => 0,
            HostThreadRole::Bulk => 1,
            HostThreadRole::Jobs => 2,
            HostThreadRole::Shutdown => 3,
        };
        if state.closed || state.fault || state.started[slot] {
            return Err(Error::Conflict);
        }
        // This is the existing thread constructor, with its actual handle kept.
        // It does not create a replacement task or retry an earlier thread.
        state.started[slot] = true;
        state.handles[slot] = Some(NativeHostThread::Ordinary(std::thread::spawn(work)));
        Ok(())
    }
    pub(super) fn start_source_jobs(
        &self,
        work: super::native_job_reader::RawJobReaderWork,
        scope: &bytes::native_funding::ScopeRef,
        fee: bytes::native_funding::Charge,
    ) -> Result<()> {
        let mut state = self.state.lock().map_err(|_| FAILURE)?;
        let slot = 2;
        if state.closed || state.fault || state.started[slot] {
            return Err(Error::Conflict);
        }
        // The SAME Jobs slot, one constructor attempt and no additional queue.
        // Work captures remain paid outside the actual pthread packet/handle.
        state.started[slot] = true;
        state.source_work[slot] = Some(ManuallyDrop::new(fee));
        match super::source_thread::spawn(work, scope) {
            Ok(handle) => {
                state.handles[slot] = Some(NativeHostThread::SourceJobs(handle));
                Ok(())
            }
            Err(error) => {
                state.fault = true;
                Err(error)
            }
        }
    }
    fn initialize_native_mutex(&self) -> Result<()> {
        drop(self.state.lock().map_err(|_| FAILURE)?);
        Ok(())
    }
    fn join_finished(&self) -> Result<bool> {
        let mut ready: [Option<NativeHostThread>; 4] = [None, None, None, None];
        let mut source_work: [Option<ManuallyDrop<bytes::native_funding::Charge>>; 4] =
            [None, None, None, None];
        let pending = {
            let mut state = self.state.lock().map_err(|_| FAILURE)?;
            if state.fault {
                return Err(FAILURE);
            }
            for index in 0..state.handles.len() {
                if state.handles[index]
                    .as_ref()
                    .is_some_and(NativeHostThread::is_finished)
                {
                    ready[index] = state.handles[index].take();
                    source_work[index] = state.source_work[index].take();
                }
            }
            let other_join_in_flight = state.joining != 0;
            state.joining = state
                .joining
                .checked_add(ready.iter().filter(|handle| handle.is_some()).count())
                .ok_or(FAILURE)?;
            state.handles.iter().any(Option::is_some) || other_join_in_flight
        };
        let joined = ready.iter().filter(|handle| handle.is_some()).count();
        let mut fault = false;
        for (handle, fee) in ready.into_iter().zip(source_work) {
            if let Some(handle) = handle {
                // Actual join consumes JoinHandle after work/TLS ended; only
                // outside this consuming helper can its named source work end.
                match handle.join() {
                    Err(_) => {
                        fault = true;
                        let _retained_unknown_fee = fee; // ManuallyDrop keeps the same entire fee alive.
                    }
                    Ok(thread_fee) => {
                        // Both outlined consuming helpers returned: pthread
                        // joined, packet/handle fields gone, mappings unmapped.
                        if thread_fee.is_some() {
                            super::source_thread::financial_observe(4, 0, 0, 0, 0);
                        }
                        drop(thread_fee);
                        drop(fee.map(ManuallyDrop::into_inner));
                    }
                }
            } else if fee.is_some() {
                fault = true;
                let _retained_unknown_fee = fee; // ManuallyDrop keeps the same entire fee alive.
            }
        }
        let mut state = self.state.lock().map_err(|_| FAILURE)?;
        state.joining = state.joining.checked_sub(joined).ok_or(FAILURE)?;
        state.fault |= fault;
        if state.fault {
            return Err(FAILURE);
        }
        Ok(!pending && state.joining == 0)
    }
    pub(super) fn close_and_join_until(&self, deadline: std::time::Instant) -> Result<()> {
        self.state.lock().map_err(|_| FAILURE)?.closed = true;
        loop {
            if self.join_finished()? {
                return Ok(());
            }
            let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) else {
                return Err(Error::Conflict);
            };
            std::thread::sleep(remaining.min(std::time::Duration::from_millis(1)));
        }
    }
}
impl WorkerConnection {
    /// Independent source getter for the actual h2 partial-header current Box.
    /// Exact ControlIPC0 only; never a base/payload/deeper decoder qualification.
    pub fn known_current_decoder_partial_requested_layouts()
    -> [bytes::native_funding::RequestedLayout; 1] {
        tonic::transport::Channel::native_h2_decoder_partial_requested_layouts()
    }

    /// Independently compiled fixed nongeneric actual h2 Inner Arc/backend/
    /// Owner family, per real lane. No child heap or current payload is included.
    pub fn known_h2_inner_control_requested_layouts()
    -> Result<[bytes::native_funding::RequestedLayout; 3]> {
        tonic::transport::Channel::native_h2_inner_control_requested_layouts()
            .map_err(|_| Error::FailedPrecondition)
    }

    /// Independent fixed inherited Host/Tonic Body source's real mapped DATA
    /// and CONTINUATION current Boxes. Neither generic layouts nor queue money
    /// select these constructors; explicitIPC0 and sameactualscope are separate.
    pub fn known_current_encoder_requested_layouts() -> [bytes::native_funding::RequestedLayout; 2]
    {
        tonic::transport::Channel::native_h2_encoder_current_requested_layouts()
    }

    /// Independent exact fixed inherited Host/Tonic Body's actual h2 SEND
    /// queue Cell. Current IPCControl only, no generic type selects a payer.
    pub fn known_current_send_frame_requested_layouts()
    -> [bytes::native_funding::RequestedLayout; 1] {
        tonic::transport::Channel::native_h2_send_frame_current_requested_layouts()
    }
    /// The separately owned SEND pointer array uses the SAME nongeneric Slot
    /// source type, but is a SECOND real backing/invoice per lane with its own
    /// overlap/lifetime and independent original charge; not borrowed Recv money.
    pub fn known_send_frame_buffer_requested_layouts(
        capacity: usize,
    ) -> Result<[bytes::native_funding::RequestedLayout; 2]> {
        Self::known_frame_buffer_requested_layouts(capacity)
    }

    /// Exact independently compiled nongeneric buffered-Frame/Event pointer
    /// array family. Only capacities4/8 selected by the financial-only subset.
    pub fn known_frame_buffer_requested_layouts(
        capacity: usize,
    ) -> Result<[bytes::native_funding::RequestedLayout; 2]> {
        if capacity != 4 && capacity != 8 {
            return Err(Error::InvalidRequest);
        }
        tonic::transport::channel::NativeConnectionOrigin::frame_buffer_requested_layouts(capacity)
            .map_err(|_| Error::FailedPrecondition)
    }
    /// Actual HTTP/2 stream state for one reserved current. Its complete
    /// controller is paid by the current, with no serialized IPC bytes.
    pub fn known_current_stream_state_requested_layouts()
    -> [bytes::native_funding::RequestedLayout; 1] {
        tonic::transport::channel::NativeConnectionOrigin::native_stream_state_requested_layouts()
    }

    /// Exact actual current receive-event Cell. This is payload/controller
    /// ownership of one stream original, NEVER a structural-base family.
    pub fn known_current_recv_event_requested_layouts()
    -> [bytes::native_funding::RequestedLayout; 1] {
        tonic::transport::channel::NativeConnectionOrigin::recv_event_current_requested_layouts()
    }
    /// Independent CURRENT-only exact private Hyper dispatch Cell, fixed to
    /// the actual Tonic Body selected by this real inherited Host route.
    pub fn known_host_current_hyper_dispatch_requested_layouts()
    -> [bytes::native_funding::RequestedLayout; 1] {
        tonic::transport::Channel::native_hyper_current_dispatch_requested_layouts()
    }
    /// Both actual native Hyper reply Cells, not generic Output-size guesses.
    pub fn known_host_current_hyper_reply_requested_layouts()
    -> Result<[[bytes::native_funding::RequestedLayout; 1]; 2]> {
        tonic::transport::Channel::native_hyper_current_reply_requested_layouts()
            .map_err(|_| Error::FailedPrecondition)
    }
    /// Independent CURRENT-only actual private Tonic reserved Command future
    /// families for this SAME fixed Host inherited source. No generic C/F or
    /// received amount chooses a payer; canonical current/source identity and
    /// explicit IPC0 remain mandatory at the Core issuer, separate from base.
    pub fn known_host_current_command_future_requested_layouts()
    -> [bytes::native_funding::RequestedLayout; 3] {
        tonic::transport::Channel::timed_inherited_command_future_requested_layouts::<
            super::inherited_connector::NativeInheritedConnector,
        >()
    }
    /// Independent CURRENT-only actual reserve Command family for the same
    /// fixed real Host inherited source, before its affine reservation exists.
    pub fn known_host_current_reserve_future_requested_layouts()
    -> [bytes::native_funding::RequestedLayout; 3] {
        tonic::transport::Channel::timed_inherited_reserve_future_requested_layouts::<
            super::inherited_connector::NativeInheritedConnector,
        >()
    }
    /// Actual reply Cell outer owner of that concrete current future body.
    pub fn known_host_current_command_reply_requested_layouts()
    -> Result<[bytes::native_funding::RequestedLayout; 1]> {
        tonic::transport::Channel::native_command_reply_requested_layouts()
            .map_err(|_| Error::FailedPrecondition)
    }
    /// Exact named Host inherited-IO/default Worker source family. This helper
    /// instantiates the REAL private connector and timed Tonic layer factory,
    /// then Tower measures its actual private mapped-service Box. No generic
    /// F/C, Role, received Layout or amount selects persistent eligibility.
    pub fn known_inherited_host_driver_requested_layouts()
    -> [[bytes::native_funding::RequestedLayout; 4]; 2] {
        use bytes::native_funding::{RequestedLayout, Role};
        let families = tonic::transport::Channel::native_default_driver_requested_layouts();
        let service = RequestedLayout {
            role: Role::Backing,
            layout: tonic::transport::Channel::timed_inherited_service_box_requested_layout::<
                super::inherited_connector::NativeInheritedConnector,
            >(),
        };
        [
            [families[0][0], families[0][1], families[0][2], service],
            [families[1][0], families[1][1], families[1][2], service],
        ]
    }
    /// Named independently compiled Host structural subset only. Core must
    /// separately check genuine lease/original identity and explicit zero IPC.
    /// These source-private quantities do not imply full Source/reading Ready.
    /// Current payload/errors/nested URI/backing are separate obligations.
    /// Only the exact named actual driver-owned service outer Box is included;
    /// arbitrary generic C/F or coincident size never selects this source.
    pub fn matches_known_host_connection_layouts(
        actual: &[bytes::native_funding::RequestedLayout],
    ) -> bool {
        tonic::transport::Channel::matches_native_buffer_handle_layouts(actual)
            || Self::known_inherited_host_driver_requested_layouts().iter().any(|family|
                actual.len()==family.len()&&actual.iter().zip(family).all(|(a,b)|a.role==b.role&&a.layout==b.layout))
            || tokio::sync::mpsc::NativeMessagePtr::matches_connection_control_layouts(actual)
            || tokio::sync::mpsc::NativeMessagePtr::matches_unbounded_connection_control_layouts(actual)
            || Self::known_h2_inner_control_requested_layouts().is_ok_and(|family|actual.len()==family.len()&&actual.iter().zip(family).all(|(a,b)|a.role==b.role&&a.layout==b.layout))
            || [4,8].into_iter().any(|capacity|Self::known_worker_stream_store_requested_layouts(capacity).is_ok_and(|family|actual.len()==family.len()&&actual.iter().zip(family).all(|(a,b)|a.role==b.role&&a.layout==b.layout)))
            || [4,8].into_iter().any(|capacity|Self::known_frame_buffer_requested_layouts(capacity).is_ok_and(|family|actual.len()==family.len()&&actual.iter().zip(family).all(|(a,b)|a.role==b.role&&a.layout==b.layout)))
            || tonic::transport::Channel::native_dispatch_want_requested_layouts().is_ok_and(|family|actual.len()==family.len()&&actual.iter().zip(family).all(|(a,b)|a.role==b.role&&a.layout==b.layout))
            || tokio_util::sync::PollSender::<tokio::sync::mpsc::NativeMessagePtr>::matches_connection_control_layouts(actual)
    }

    /// Independent compiled quantity getter for the ONLY known Worker Store
    /// capacities4/8. This selects no original, allowance or full Source profile;
    /// caller must hold actual typed leases and source-origin/capacity evidence.
    pub fn known_worker_stream_store_requested_layouts(
        capacity: usize,
    ) -> Result<[bytes::native_funding::RequestedLayout; 2]> {
        if capacity != 4 && capacity != 8 {
            return Err(Error::InvalidRequest);
        }
        tonic::transport::channel::NativeConnectionOrigin::stream_store_requested_layouts(capacity)
            .map_err(|_| Error::FailedPrecondition)
    }

    /// Retain the already-existing shutdown RPC helper's actual handle. A
    /// sync_channel reply can precede its connection alias and thread teardown.
    pub(crate) fn start_host_shutdown_thread(
        &self,
        work: impl FnOnce() + Send + 'static,
    ) -> Result<()> {
        self.inner
            .native_host_threads
            .start(HostThreadRole::Shutdown, work)
    }
    /// Called only by the real supervisor during its existing shutdown deadline,
    /// after stop cancellation/socket shutdown. It joins the actual native work;
    /// a process receipt, EOF or an empty handle count cannot substitute.
    pub(crate) fn close_host_threads_until(&self, deadline: std::time::Instant) -> Result<()> {
        // Take the actual channel owner before join, and release all locks;
        // the reader's final end/native retirement callbacks need these locks.
        let channel = self.inner.job_channel.lock().map_err(|_| FAILURE)?.take();
        let result = self
            .inner
            .native_host_threads
            .close_and_join_until(deadline);
        if result.is_err() {
            if let Some(channel) = channel {
                match self.inner.job_channel.lock() {
                    Ok(mut slot) if slot.is_none() => *slot = Some(channel),
                    _ => std::mem::forget(channel),
                }
            }
        } else if let Some(channel) = channel {
            channel.record_reader_joined();
            if channel.joined_owner_can_retire() {
                drop(channel);
            } else {
                // Scope/oneshot/DTO aliases may still own the same original.
                // Preserve the UNIQUE actual channel owner until its specific
                // latealias finite finalizer empties the existing Registry.
                match self.inner.job_channel.lock() {
                    Ok(mut slot) if slot.is_none() => *slot = Some(channel),
                    _ => std::mem::forget(channel),
                }
            }
        }
        result
    }
}

/// Inline metadata in the ordinary ConnectionInner. No HDFS Box, native mutex,
/// Weak, registry or fee allocation is created before first adoption.
pub(super) struct NativeHostBaseTracker {
    outer: AtomicUsize,
    busy: AtomicBool,
    registry: AtomicPtr<Registry>,
    identity: [AtomicUsize; 4],
    identity_bound: AtomicBool,
    connection_phase: AtomicU8,
}
impl Default for NativeHostBaseTracker {
    fn default() -> Self {
        Self {
            outer: AtomicUsize::new(0),
            busy: AtomicBool::new(false),
            registry: AtomicPtr::new(std::ptr::null_mut()),
            identity: std::array::from_fn(|_| AtomicUsize::new(0)),
            identity_bound: AtomicBool::new(false),
            connection_phase: AtomicU8::new(0),
        }
    }
}
pub(super) struct Access<'a>(&'a AtomicBool);
impl Drop for Access<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
impl NativeHostBaseTracker {
    /// The feature-only finite financial fixture may open the ONE existing
    /// ordinary Job observer only before any native adoption/original debt.
    /// Hold the existing access gate through startup so no HDFS adoption can
    /// race this ordinary-born transition. No new lock, role or token exists.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn enter_ordinary_job_channel_initialization(&self) -> Result<Access<'_>> {
        let access = self.enter()?;
        if self.connection_phase.load(Ordering::Acquire) != 0 {
            return Err(Error::FailedPrecondition);
        }
        let pointer = self.registry.load(Ordering::Acquire);
        if !pointer.is_null() {
            // SAFETY: the SAME existing source registry access gate excludes
            // every constructor/adoption while this ordinary startup proceeds.
            let registry = unsafe { &*pointer };
            if registry.fees.is_some()
                || registry.connection_scope.is_some()
                || registry.connection_keeper.is_some()
                || registry.worker_base_attempted
                || registry.worker_lease.0.is_some()
                || registry.pregrant_highwater_original.is_some()
                || (registry.ping_staging_original.is_some()
                    || (registry.raw_staging_original.is_some()
                        || registry.remote_raw_staging_original.is_some()))
                || registry.fault
                || registry.source_fault.load(Ordering::Acquire)
            {
                return Err(Error::FailedPrecondition);
            }
        }
        Ok(access)
    }

    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn identity_is_bound(&self) -> bool {
        self.identity_bound.load(Ordering::Acquire)
    }
    pub(super) fn bind_connection_identity(
        &self,
    ) -> Result<super::NativeConnectionControlIdentity> {
        if self.outer.load(Ordering::Acquire) == 0 {
            return Err(Error::FailedPrecondition);
        }
        let _access = self.enter()?;
        if self.identity_bound.load(Ordering::Acquire) {
            let mut seal = [0u8; 32];
            for (index, word) in self.identity.iter().enumerate() {
                seal[index * 8..index * 8 + 8]
                    .copy_from_slice(&(word.load(Ordering::Acquire) as u64).to_be_bytes());
            }
            return Ok(super::NativeConnectionControlIdentity { seal });
        }
        // The nonce distinguishes two real origins even if every peer-supplied
        // numeric/binding field collides. It is minted ONLY after source proof.
        let mut seal = [0u8; 32];
        getrandom::fill(&mut seal).map_err(|_| Error::ProtocolFailure)?;
        if seal == [0; 32] {
            return Err(Error::ProtocolFailure);
        }
        for (index, word) in self.identity.iter().enumerate() {
            let value = u64::from_be_bytes(
                seal[index * 8..index * 8 + 8]
                    .try_into()
                    .map_err(|_| Error::ProtocolFailure)?,
            );
            word.store(value as usize, Ordering::Release);
        }
        self.identity_bound.store(true, Ordering::Release);
        Ok(super::NativeConnectionControlIdentity { seal })
    }
    fn enter(&self) -> Result<Access<'_>> {
        self.busy
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map_err(|_| Error::Conflict)?;
        Ok(Access(&self.busy))
    }
}
fn arc_layout<T>() -> Result<Layout> {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align())
        .map_err(|_| Error::CapacityExceeded)
}
fn invoice<L: NativeHostBaseLoan>() -> Result<Layout> {
    if !cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) {
        return Err(Error::FailedPrecondition);
    }
    let bytes = arc_layout::<WorkerConnection>()?
        .size()
        .checked_add(arc_layout::<ConnectionInner>()?.size())
        .and_then(|n| n.checked_add(Layout::new::<Registry>().size()))
        .and_then(|n| n.checked_add(Layout::new::<OriginalFee<L>>().size()))
        .and_then(|n| n.checked_add(8 * Layout::new::<libc::pthread_mutex_t>().size()))
        .and_then(|n| {
            arc_layout::<super::native_job_changes::Sender>()
                .ok()
                .and_then(|layout| n.checked_add(layout.size()))
        })
        .ok_or(Error::CapacityExceeded)?;
    Layout::from_size_align(bytes, std::mem::align_of::<usize>())
        .map_err(|_| Error::CapacityExceeded)
}
impl WorkerConnection {
    /// Exact body/header/control invoice for this concrete original loan type.
    /// Does not allocate, authorize use, or cover any of the listed deep heaps.
    pub fn host_native_base_layout<L: NativeHostBaseLoan>() -> Result<Layout> {
        invoice::<L>()
    }

    /// Adopt existing ordinary connection bodies before this original's first
    /// HDFS-owned native use. Every different original pays the full invoice;
    /// repeated use by the SAME genuine original needs no additional quota.
    pub fn adopt_host_native_base<P: NativeHostBasePayer>(&self, payer: &P) -> Result<()> {
        payer.check_current()?;
        if !self.is_live() {
            return Err(Error::WorkerLost);
        }
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        if tracker.identity_bound.load(Ordering::Acquire) {
            return Err(Error::FailedPrecondition);
        }
        if !self.is_live() {
            return Err(Error::WorkerLost);
        }
        let outer = tracker.outer.load(Ordering::Acquire);
        if outer == 0 {
            return Err(Error::FailedPrecondition);
        }
        let pointer = tracker.registry.load(Ordering::Acquire);
        if !pointer.is_null() {
            // Access is exclusive; this borrowed connection keeps the root live.
            let registry = unsafe { &*pointer };
            if registry.fault {
                return Err(FAILURE);
            }
            let mut next = registry.fees.as_deref();
            while let Some(fee) = next {
                if payer.matches(fee.loan()) {
                    return Ok(());
                }
                next = fee.next();
            }
        }
        // No native Weak/Box/mutex initialization occurs before actual payment.
        let loan = payer.reserve(invoice::<P::Loan>()?)?;
        // Admission can close while the genuine original reservation waited.
        // No HDFS constructor/use occurred yet, so this unused inline loan can
        // retire without ever publishing a weak/header/control owner.
        if !self.is_live() {
            return Err(Error::WorkerLost);
        }
        payer.check_current()?;
        let mut fee = Box::new(OriginalFee {
            next: None,
            loan: Some(ManuallyDrop::new(loan)),
        });
        let pointer = if pointer.is_null() {
            // The binding is written only by the actual non-HDFS StartedWorker
            // owner. It retains this exact Arc throughout all borrowed uses.
            let root =
                ManuallyDrop::new(unsafe { Arc::from_raw(outer as *const WorkerConnection) });
            let registry = Box::new(Registry {
                _outer: Arc::downgrade(&root),
                _inner: Arc::downgrade(&self.inner),
                fees: None,
                fault: false,
                next_root: None,
                connection_identity: None,
                retained_source_binding: None,
                connection_scope: None,
                connection_keeper: None,
                tonic_buffer_keepers: [None, None],
                tonic_buffers_installed: false,
                source_controls_gone: AtomicBool::new(true),
                source_fault: AtomicBool::new(false),
                worker_lease: super::native_connection_control::WorkerLeaseOwner(None),
                worker_reaped: AtomicBool::new(false),
                worker_base_attempted: false,
                pregrant_highwater_original: None,
                ping_staging_original: None,
                raw_staging_original: None,
                remote_raw_staging_original: None,
                remote_raw_stage_sponsor: None,
                raw_channel_scope: None,
                raw_channel_scope_process: false,
                native_runtime_seed: None,
                raw_channel_allocation: None,
                raw_stage_sponsor: None,
                epoch_stage_source_mask: 0,
            });
            let pointer = Box::into_raw(registry);
            tracker.registry.store(pointer, Ordering::Release);
            pointer
        } else {
            pointer
        };
        let registry = unsafe { &mut *pointer };
        fee.next = registry.fees.take();
        registry.fees = Some(fee);
        // Failure/poison retains the original loan already placed in the
        // independent keeper. Every selected lazy backend is paid first.
        registry.fault = true;
        let initialize = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop(self.inner.control.lock().map_err(|_| FAILURE)?);
            drop(self.inner.bulk.lock().map_err(|_| FAILURE)?);
            drop(self.inner.control_abort.lock().map_err(|_| FAILURE)?);
            drop(self.inner.bulk_abort.lock().map_err(|_| FAILURE)?);
            drop(self.inner.policies.lock().map_err(|_| FAILURE)?);
            drop(self.inner.descriptors.lock().map_err(|_| FAILURE)?);
            drop(self.inner.job_channel.lock().map_err(|_| FAILURE)?);
            self.inner.native_host_threads.initialize_native_mutex()?;
            Ok::<(), Error>(())
        }));
        if !matches!(initialize, Ok(Ok(()))) {
            for_each_fee(registry, |fee| fee.poison());
            return Err(FAILURE);
        }
        // The registry-wide fault is cleared only for this successful initial
        // construction attempt, never after an earlier failure.
        registry.fault = false;
        Ok(())
    }
}
impl WorkerConnection {
    /// Prepare exactly one real aggregate-funded Host structural base in the
    /// existing prepaid RegistryBox. This imports no Worker partition, emits no
    /// IO/Ready, grants no Source and never adopts an older native/current debt.
    pub fn prepare_native_connection_control_base<P: NativeConnectionControlFunding>(
        &self,
        payer: &P,
    ) -> Result<ConnectionControlScopeRef> {
        let identity = self.native_connection_control_identity()?;
        if identity != payer.connection_identity() {
            return Err(Error::PermissionDenied);
        }
        payer.check_current()?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if !pointer.is_null() {
            let registry = unsafe { &*pointer };
            if registry.connection_identity == Some(identity)
                && !registry.fault
                && !registry.source_fault.load(Ordering::Acquire)
                && registry.tonic_buffers_installed
            {
                return registry
                    .connection_scope
                    .clone()
                    .ok_or(Error::FailedPrecondition);
            }
            // An old current invoice is not refinanced into this connection.
            return Err(Error::Conflict);
        }
        if tracker
            .connection_phase
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(Error::Conflict);
        }
        let loan = match payer.reserve(invoice::<P::Loan>()?) {
            Ok(loan) => loan,
            Err(error) => {
                tracker.connection_phase.store(4, Ordering::Release);
                return Err(error);
            }
        };
        if !self.is_live() {
            tracker.connection_phase.store(4, Ordering::Release);
            return Err(Error::WorkerLost);
        }
        payer.check_current()?;
        let fee = Box::new(OriginalFee {
            next: None,
            loan: Some(ManuallyDrop::new(loan)),
        });
        let outer = tracker.outer.load(Ordering::Acquire);
        if outer == 0 {
            std::mem::forget(fee);
            return Err(Error::FailedPrecondition);
        }
        // Actual supervised root remains alive throughout this borrow; no new
        // owning connection alias is manufactured or put in an aggregate loan.
        let root = ManuallyDrop::new(unsafe { Arc::from_raw(outer as *const WorkerConnection) });
        let registry = Box::new(Registry {
            _outer: Arc::downgrade(&root),
            _inner: Arc::downgrade(&self.inner),
            fees: Some(fee),
            fault: true,
            next_root: None,
            connection_identity: Some(identity),
            retained_source_binding: None,
            connection_scope: None,
            connection_keeper: None,
            tonic_buffer_keepers: [None, None],
            tonic_buffers_installed: false,
            source_controls_gone: AtomicBool::new(false),
            source_fault: AtomicBool::new(false),
            worker_lease: super::native_connection_control::WorkerLeaseOwner(None),
            worker_reaped: AtomicBool::new(false),
            worker_base_attempted: false,
            pregrant_highwater_original: None,
            ping_staging_original: None,
            raw_staging_original: None,
            remote_raw_staging_original: None,
            remote_raw_stage_sponsor: None,
            raw_channel_scope: None,
            raw_channel_scope_process: false,
            native_runtime_seed: None,
            raw_channel_allocation: None,
            raw_stage_sponsor: None,
            epoch_stage_source_mask: 0,
        });
        let pointer = Box::into_raw(registry);
        tracker.registry.store(pointer, Ordering::Release);
        // From publication onward the exact prepaid Registry is the outside
        // owner, even on errors/unwind. Atomic targets never live in a RootArc.
        let registry = unsafe { &mut *pointer };
        let initialize = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop(self.inner.control.lock().map_err(|_| FAILURE)?);
            drop(self.inner.bulk.lock().map_err(|_| FAILURE)?);
            drop(self.inner.control_abort.lock().map_err(|_| FAILURE)?);
            drop(self.inner.bulk_abort.lock().map_err(|_| FAILURE)?);
            drop(self.inner.policies.lock().map_err(|_| FAILURE)?);
            drop(self.inner.descriptors.lock().map_err(|_| FAILURE)?);
            drop(self.inner.job_channel.lock().map_err(|_| FAILURE)?);
            self.inner.native_host_threads.initialize_native_mutex()?;
            Ok::<(), Error>(())
        }));
        if !matches!(initialize, Ok(Ok(()))) {
            registry.source_fault.store(true, Ordering::Release);
            for_each_fee(registry, |fee| fee.poison());
            return Err(FAILURE);
        }
        let token = NativeConnectionControlHostScope {
            identity,
            source_controls_gone: &registry.source_controls_gone,
            fault: &registry.source_fault,
        };
        let NativeConnectionControlSourceScope { scope, keeper } =
            match payer.prepare_connection_source_scope(token) {
                Ok(pair) => pair,
                Err((error, _unused)) => {
                    // No successful source owner is guessed from a refusal. Keep
                    // the full original custodian and debt; no retry/refinancing.
                    registry.source_fault.store(true, Ordering::Release);
                    for_each_fee(registry, |fee| fee.poison());
                    return Err(error);
                }
            };
        registry.connection_scope = Some(scope.clone());
        registry.connection_keeper = Some(keeper);
        registry.fault = false;
        let proof = self
            .inner
            .native_generation
            .as_ref()
            .ok_or(Error::FailedPrecondition)?;
        for (index, (channel, origin)) in [
            (&self.inner.native_control_channel, &proof.control),
            (&self.inner.native_bulk_channel, &proof.bulk),
        ]
        .into_iter()
        .enumerate()
        {
            let retirement = registry.tonic_buffer_keepers[index]
                .get_or_insert_with(tonic::transport::channel::NativeBufferHandleRetirement::empty);
            // SAFETY: same actual source/PID/epoch/once-IO identity and genuine
            // aggregate loan; the complete fixed Registry slot was quoted and
            // paid before Registry construction. EVERY prefix keeper remains
            // here on failure, outside the actual transport owning Root Arcs.
            if let Err(error) =
                unsafe { channel.try_install_native_buffer_base_into(origin, &scope, retirement) }
            {
                tracker.connection_phase.store(4, Ordering::Release);
                if !matches!(
                    error,
                    bytes::native_funding::Error::Refused
                        | bytes::native_funding::Error::Capacity
                        | bytes::native_funding::Error::Allocation
                ) {
                    registry.source_fault.store(true, Ordering::Release);
                }
                return Err(Error::FailedPrecondition);
            }
        }
        registry.tonic_buffers_installed = true;
        tracker.connection_phase.store(2, Ordering::Release);
        Ok(scope)
    }
    /// The real descriptor-send path holds its original mutex across this
    /// single first-original claim and the corresponding actual144 attempt.
    pub(super) fn ensure_native_pregrant_highwater_original(
        &self,
        original: &super::reader_preparation::Preparation,
    ) -> Result<()> {
        let qualified = original.qualified_raw_reading(self)?;
        let identity = self.native_connection_control_identity()?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        // SAFETY: actual same prepaid Registry under existing access gate;
        // genuine source origins/PID/onceIO bind this exact connection epoch.
        let registry = unsafe { &mut *pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(Error::FailedPrecondition);
        }
        if registry.pregrant_highwater_original.is_some() {
            return require_epoch_stage_provenance(
                registry,
                super::epoch_staging::NativeEpochStageFamily::DispatchHighwater,
                qualified,
            );
        }
        // No quote/Role/wire number creates currency. The actual metadata owner
        // reserves the SAME genuine first operation before the144FD can escape.
        let family = super::epoch_staging::NativeEpochStageFamily::DispatchHighwater;
        let payment = match take_process_epoch_stage(registry, identity, family, qualified)? {
            Some(payment) => {
                registry.epoch_stage_source_mask |= 1 << (family as u8);
                payment
            }
            None => original.reserve_epoch_highwater_original()?,
        };
        registry.pregrant_highwater_original = Some(ManuallyDrop::new(payment));
        Ok(())
    }

    /// The real SAME existing descriptor-send mutex serializes this once-epoch
    /// original payment with actual144 delivery. Never resets or redebits on
    /// new Open, selector change, metadata rejection or deadline expiration.
    pub(super) fn ensure_native_ping_staging_original(
        &self,
        original: &super::reader_preparation::Preparation,
    ) -> Result<()> {
        let qualified = original.qualified_raw_reading(self)?;
        let identity = self.native_connection_control_identity()?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        // SAFETY: actual affine original Registry under the same source gate.
        let registry = unsafe { &mut *pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(Error::FailedPrecondition);
        }
        let family = super::epoch_staging::NativeEpochStageFamily::PingStages;
        if registry.ping_staging_original.is_some() {
            return require_epoch_stage_provenance(registry, family, qualified);
        }
        let fee = match take_process_epoch_stage(registry, identity, family, qualified)? {
            Some(fee) => {
                registry.epoch_stage_source_mask |= 1 << (family as u8);
                fee
            }
            None => original.reserve_epoch_ping_staging_original()?,
        };
        registry.ping_staging_original = Some(ManuallyDrop::new(fee));
        Ok(())
    }

    pub(super) fn ensure_native_raw_staging_original(
        &self,
        original: &super::reader_preparation::Preparation,
    ) -> Result<super::reader_preparation::RawStageSponsor> {
        original.check()?;
        let qualified = original.qualified_raw_reading(self)?;
        let identity = self.native_connection_control_identity()?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        // SAFETY: SAME existing physical registry under its original source gate.
        let registry = unsafe { &mut *pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(Error::FailedPrecondition);
        }
        let family = super::epoch_staging::NativeEpochStageFamily::LocalRawStage;
        if let Some(sponsor) = registry.raw_stage_sponsor {
            require_epoch_stage_provenance(registry, family, qualified)?;
            return Ok(sponsor);
        }
        if registry.epoch_stage_source_mask & (1 << (family as u8)) != 0 {
            let sponsor = original.raw_stage_source(self)?;
            registry.raw_stage_sponsor = Some(sponsor);
            return Ok(sponsor);
        }
        let sponsor = original.raw_stage_source(self)?;
        let fee = match take_process_epoch_stage(registry, identity, family, qualified)? {
            Some(fee) => {
                registry.epoch_stage_source_mask |= 1 << (family as u8);
                fee
            }
            None => original.reserve_epoch_raw_stage_original(self)?.0,
        };
        registry.raw_staging_original = Some(ManuallyDrop::new(fee));
        registry.raw_stage_sponsor = Some(sponsor);
        Ok(sponsor)
    }
    /// Caller holds the EXISTING descriptor-send mutex. This reserves the
    /// remote's distinct physical stage BEFORE freeze/ordinal1/first144send.
    pub(super) fn ensure_native_remote_raw_staging_original(
        &self,
        original: &super::reader_preparation::Preparation,
    ) -> Result<()> {
        original.check()?;
        let qualified = original.qualified_raw_reading(self)?;
        let identity = self.native_connection_control_identity()?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        let registry = unsafe { &mut *pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(Error::FailedPrecondition);
        }
        let family = super::epoch_staging::NativeEpochStageFamily::RemoteRawStage;
        if let Some(sponsor) = registry.remote_raw_stage_sponsor {
            require_epoch_stage_provenance(registry, family, qualified)?;
            if registry.remote_raw_staging_original.is_none() {
                return Err(Error::ProtocolFailure);
            }
            // A committed epoch source is persistent structural sponsorship;
            // it never pays another original's request/event body constructors.
            return if sponsor.dispatch_ordinal == 1 && sponsor.committed_full144_sha256.is_some() {
                Ok(())
            } else {
                Err(Error::FailedPrecondition)
            };
        }
        if registry.epoch_stage_source_mask & (1 << (family as u8)) != 0 {
            if registry.remote_raw_staging_original.is_none() {
                return Err(Error::ProtocolFailure);
            }
            registry.remote_raw_stage_sponsor =
                Some(super::reader_preparation::RemoteRawStageSponsor {
                    financial: original.raw_stage_source(self)?,
                    committed_full144_sha256: None,
                    dispatch_ordinal: 0,
                });
            return Ok(());
        }
        if self.inner.next_native_pregrant.load(Ordering::Acquire) != 1 {
            return Err(Error::FailedPrecondition);
        }
        let financial = original.raw_stage_source(self)?;
        let sponsor = super::reader_preparation::RemoteRawStageSponsor {
            financial,
            committed_full144_sha256: None,
            dispatch_ordinal: 0,
        };
        let fee = match take_process_epoch_stage(registry, identity, family, qualified)? {
            Some(fee) => {
                registry.epoch_stage_source_mask |= 1 << (family as u8);
                fee
            }
            None => original.reserve_epoch_remote_raw_stage_original(self)?.0,
        };
        registry.remote_raw_staging_original = Some(ManuallyDrop::new(fee));
        registry.remote_raw_stage_sponsor = Some(sponsor);
        Ok(())
    }
    /// SAME actual send lock, only after successful kernel commit. No
    /// provisional144, predicted ordinal, wire quantity or first-pending payer.
    pub(super) fn commit_native_remote_raw_staging_original(
        &self,
        original: &super::reader_preparation::Preparation,
    ) -> Result<()> {
        let actual = original.committed_raw_stage_source(self)?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        let registry = unsafe { &mut *pointer };
        if registry.fault
            || registry.source_fault.load(Ordering::Acquire)
            || registry.remote_raw_staging_original.is_none()
        {
            return Err(Error::FailedPrecondition);
        }
        let prior = registry
            .remote_raw_stage_sponsor
            .as_mut()
            .ok_or(Error::FailedPrecondition)?;
        if prior.committed_full144_sha256.is_some() {
            return if prior.dispatch_ordinal == 1 && actual.dispatch_ordinal >= 1 {
                Ok(())
            } else {
                Err(Error::PermissionDenied)
            };
        }
        if actual.dispatch_ordinal != 1
            || prior.financial.metadata_header_sha256 != actual.financial.metadata_header_sha256
            || prior.financial.connection_epoch != actual.financial.connection_epoch
            || prior.financial.deadline != actual.financial.deadline
        {
            return Err(Error::PermissionDenied);
        }
        *prior = actual;
        Ok(())
    }
    pub(super) fn require_native_remote_raw_stage_committed(&self) -> Result<()> {
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        let registry = unsafe { &*pointer };
        if registry.fault
            || registry.source_fault.load(Ordering::Acquire)
            || registry.remote_raw_staging_original.is_none()
            || registry.remote_raw_stage_sponsor.is_none_or(|sponsor| {
                sponsor.dispatch_ordinal != 1
                    || sponsor.committed_full144_sha256.is_none()
                    || sponsor.financial.connection_epoch
                        != self.inner.call_context.connection_epoch
            })
        {
            return Err(Error::FailedPrecondition);
        }
        Ok(())
    }
    pub(super) fn adopt_native_raw_staging_original(
        &self,
        proof: &tonic::transport::server::NativeRawReadStageProof,
    ) -> Result<Option<tonic::transport::server::NativeRawStagePriorCustody>> {
        let identity = self.native_connection_control_identity()?;
        let actual = self
            .inner
            .native_generation
            .as_ref()
            .ok_or(Error::FailedPrecondition)?;
        if !proof.is_same_connection(&actual.control)
            ||proof.requested_layout()!=tonic::transport::channel::NativeConnectionOrigin::raw_read_stage_requested_layout()
            ||proof.fixed_ipc_bytes()!=tonic::transport::channel::NativeConnectionOrigin::raw_read_stage_fixed_ipc_bytes(){return Err(Error::PermissionDenied);}
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        // SAFETY: SAME actual original-paid registry under its source gate.
        let registry = unsafe { &mut *pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(Error::FailedPrecondition);
        }
        if registry.epoch_stage_source_mask
            & (1 << (super::epoch_staging::NativeEpochStageFamily::LocalRawStage as u8))
            != 0
        {
            let charge = registry
                .raw_staging_original
                .take()
                .ok_or(Error::Conflict)?;
            // SAME actual pre-spawn epoch ticket, no invented metadata/144.
            // Local source alone owns this affine fee through complete free.
            return unsafe{tonic::transport::server::NativeRawStagePriorCustody::from_local_source_checked_process_epoch_original(proof,self.inner.call_context.connection_epoch,ManuallyDrop::into_inner(charge))}.map(Some).map_err(|_|Error::ProtocolFailure);
        }
        let sponsor = registry
            .raw_stage_sponsor
            .ok_or(Error::FailedPrecondition)?;
        if sponsor.metadata_header_sha256 == [0; 32]
            || sponsor.connection_epoch != self.inner.call_context.connection_epoch
            || sponsor.deadline == 0
        {
            return Err(Error::PermissionDenied);
        }
        let fee = registry
            .raw_staging_original
            .take()
            .ok_or(Error::Conflict)?;
        // SAFETY: actual same-origin proof and complete compiled source quote
        // independently matched above. SAME pre-HTTP first-original loan is
        // MOVED, never copied/reborrowed. Local source physically unboxes the
        // exact stage and destroys children before consuming this real Charge.
        unsafe{tonic::transport::server::NativeRawStagePriorCustody::from_local_source_checked_metadata_header_original(proof,sponsor.metadata_header_sha256,sponsor.connection_epoch,ManuallyDrop::into_inner(fee))}
            .map(Some).map_err(|_|Error::ProtocolFailure)
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn install_native_host_runtime_seed_for_financial_fixture(
        &self,
        owner: Box<dyn super::native_job_event::NativeHostRuntimeSeedOwner>,
    ) -> Result<()> {
        // Real runtime-id proof, no replacement seed/payer/account or fallback.
        {
            let proof = owner.proof(self.inner.runtime.handle())?;
            let _ended_proof_borrow = proof;
        }
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            owner.poison();
            std::mem::forget(owner);
            return Err(Error::FailedPrecondition);
        }
        let registry = unsafe { &mut *pointer };
        if registry.fault
            || registry.source_fault.load(Ordering::Acquire)
            || registry.native_runtime_seed.is_some()
        {
            owner.poison();
            std::mem::forget(owner);
            return Err(Error::Conflict);
        }
        registry.native_runtime_seed = Some(owner);
        Ok(())
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn install_native_raw_channel_source(
        &self,
        pair: super::NativeJobEventScopePair,
    ) -> Result<bytes::native_funding::ScopeRef> {
        let scope = pair.scope_ref().ok_or(Error::FailedPrecondition)?.clone();
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            std::mem::forget(pair);
            return Err(Error::FailedPrecondition);
        }
        let registry = unsafe { &mut *pointer };
        if registry.fault
            || registry.source_fault.load(Ordering::Acquire)
            || registry.raw_channel_scope.is_some()
        {
            std::mem::forget(pair);
            return Err(Error::FailedPrecondition);
        }
        registry.raw_channel_scope = Some(pair);
        Ok(scope)
    }
    pub(super) fn install_native_raw_channel_allocation(
        &self,
        channel: Arc<super::job_channel::JobChannel>,
        payment: bytes::native_funding::Charge,
    ) -> Result<()> {
        let whole = RawChannelAllocationKeeper {
            channel: Some(channel),
            payment: ManuallyDrop::new(Some(payment)),
        };
        let tracker = &self.inner.native_host_base;
        let _access = match tracker.enter() {
            Ok(access) => access,
            Err(error) => {
                std::mem::forget(whole);
                return Err(error);
            }
        };
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            std::mem::forget(whole);
            return Err(Error::FailedPrecondition);
        }
        let registry = unsafe { &mut *pointer };
        if registry.fault
            || registry.source_fault.load(Ordering::Acquire)
            || registry.raw_channel_allocation.is_some()
            || registry.raw_channel_scope.is_none()
        {
            std::mem::forget(whole);
            return Err(Error::FailedPrecondition);
        }
        registry.raw_channel_allocation = Some(whole);
        Ok(())
    }
    pub(super) fn record_native_worker_base_reap(&self) -> Result<()> {
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if !pointer.is_null() {
            unsafe { &*pointer }
                .worker_reaped
                .store(true, Ordering::Release);
        }
        Ok(())
    }
    /// Burn the actual epoch's one financial attempt before any Worker debit
    /// or lease Box constructor. This cannot reset on failure/new nonce/Open;
    /// it is independent of Source/Ready and never proves retirement/refund.
    pub fn begin_native_worker_base_attempt(
        &self,
        identity: NativeConnectionControlIdentity,
    ) -> Result<()> {
        if self.native_connection_control_identity()? != identity {
            return Err(Error::PermissionDenied);
        }
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        // SAFETY: actual original Registry under its existing access gate.
        let registry = unsafe { &mut *pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || registry.source_fault.load(Ordering::Acquire)
            || registry.worker_base_attempted
            || registry.worker_lease.0.is_some()
        {
            return Err(Error::Conflict);
        }
        registry.worker_base_attempted = true;
        Ok(())
    }

    /// Finite same-process financial test gate: inspect ONLY the actual held
    /// broad Host loan under its Registry gate. No loan/alias/money is exported
    /// or newly reserved; the concrete Core payer must match its sealed Any type.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub fn matches_paid_connection_host_loan_for_test<P: NativeHostBasePayer>(
        &self,
        payer: &P,
    ) -> Result<bool> {
        let identity = self.native_connection_control_identity()?;
        payer.check_current()?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        // SAFETY: same actual prepaid Registry remains held by this access gate.
        let registry = unsafe { &*pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || registry.source_fault.load(Ordering::Acquire)
            || !registry.worker_base_attempted
            || registry.worker_lease.0.is_some()
        {
            return Err(Error::FailedPrecondition);
        }
        // Only the actual production Owner callback phase can borrow this
        // witness: attempt already burned BEFORE Core construction, no lease
        // installed yet. The Core seam must not burn a second artificial gate.
        let mut fee = registry.fees.as_deref();
        while let Some(actual) = fee {
            if payer.matches(actual.loan()) {
                return Ok(true);
            }
            fee = actual.next();
        }
        Ok(false)
    }

    /// Finite isolated financial pair only: retain the SAME actual opaque
    /// predebit in the production Registry through the real install gate. This
    /// returns funding quantities only and NEVER commits Ready/reading/Source
    /// or an actor/process-reap/refund fact. Attempt must already be burned.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub fn install_worker_financial_partition_for_test(
        &self,
        lease: Box<dyn super::NativeConnectionControlWorkerLease>,
    ) -> std::result::Result<
        super::NativeConnectionControlProfileView,
        (Error, Box<dyn super::NativeConnectionControlWorkerLease>),
    > {
        self.install_native_worker_base_lease(lease)
    }

    pub(crate) fn install_native_worker_base_lease(
        &self,
        lease: Box<dyn super::NativeConnectionControlWorkerLease>,
    ) -> std::result::Result<
        super::NativeConnectionControlProfileView,
        (Error, Box<dyn super::NativeConnectionControlWorkerLease>),
    > {
        // Guard the WHOLE actual Box before any implementation callback. If a
        // callback panics, unknown custody cannot accidentally free its outer
        // allocation or return Worker credit from an inner destructor.
        let mut owned = super::native_connection_control::WorkerLeaseOwner(Some(lease));
        macro_rules! refuse {
            ($error:expr) => {
                return Err(($error, owned.0.take().expect("owned Worker base lease")))
            };
        }
        let identity = match self.native_connection_control_identity() {
            Ok(id) => id,
            Err(error) => refuse!(error),
        };
        let lease = owned.0.as_ref().expect("owned Worker base lease");
        if lease.identity() != Some(identity) {
            refuse!(Error::PermissionDenied);
        }
        let tracker = &self.inner.native_host_base;
        let _access = match tracker.enter() {
            Ok(access) => access,
            Err(error) => refuse!(error),
        };
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            refuse!(Error::FailedPrecondition);
        }
        // SAFETY: the existing source access gate owns this same Registry;
        // its actual broad loan is held through final Registry/Weak-shell free.
        let registry = unsafe { &mut *pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || !registry.worker_base_attempted
            || registry.worker_lease.0.is_some()
        {
            refuse!(Error::Conflict);
        }
        let mut fee = registry.fees.as_deref();
        let mut matched = false;
        while let Some(actual) = fee {
            if lease.matches_host_loan(actual.loan()) {
                matched = true;
                break;
            }
            fee = actual.next();
        }
        if !matched {
            refuse!(Error::FailedPrecondition);
        }
        // A compiled quote is read only AFTER the concrete Core implementation
        // has matched the genuine existing Host reservation. There is no second
        // Host debit and no loan/connection/source alias is handed to the lease.
        let view = match lease.profile() {
            Some(view) => view,
            None => refuse!(Error::FailedPrecondition),
        };
        if view.digest == [0; 32]
            || view.host_bytes == 0
            || view.worker_control == 0
            || view.worker_bulk == 0
            || view.worker_shared == 0
        {
            refuse!(Error::InvalidRequest);
        }
        if view
            .worker_control
            .checked_add(view.worker_bulk)
            .and_then(|n| n.checked_add(view.worker_shared))
            .is_none()
        {
            refuse!(Error::CapacityExceeded);
        }
        registry.worker_lease.0 = owned.0.take();
        Ok(view)
    }
    pub(super) fn commit_native_worker_base_ready(
        &self,
        identity: NativeConnectionControlIdentity,
    ) -> Result<()> {
        if self.native_connection_control_identity()? != identity {
            return Err(Error::PermissionDenied);
        }
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        let registry = unsafe { &*pointer };
        if registry.fault
            || registry.connection_identity != Some(identity)
            || registry
                .worker_lease
                .0
                .as_ref()
                .and_then(|l| l.profile())
                .is_none()
        {
            return Err(Error::FailedPrecondition);
        }
        tracker
            .connection_phase
            .compare_exchange(2, 3, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Error::Conflict)?;
        Ok(())
    }
    pub(super) fn require_native_connection_control_ready(&self) -> Result<()> {
        if self
            .inner
            .native_host_base
            .connection_phase
            .load(Ordering::Acquire)
            != 3
        {
            return Err(Error::FailedPrecondition);
        }
        self.native_connection_control_scope().map(|_| ())
    }
    /// Borrow the SAME genuinely installed connection structural scope only
    /// after the actual source-bound peer BaseReady handshake is accepted.
    /// No setter, account, amount, Source/profile or new authority is exposed.
    pub fn native_ready_connection_control_scope(&self) -> Result<ConnectionControlScopeRef> {
        self.require_native_connection_control_ready()?;
        self.native_connection_control_scope()
    }

    /// The local structural source can be prepared without granting native IO.
    /// A real matched PRCBAS exchange is still required before CALL activation.
    pub fn native_connection_control_scope(&self) -> Result<ConnectionControlScopeRef> {
        let identity = self.native_connection_control_identity()?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        let registry = unsafe { &*pointer };
        if registry.fault
            || !registry.tonic_buffers_installed
            || registry.connection_identity != Some(identity)
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(FAILURE);
        }
        registry
            .connection_scope
            .clone()
            .ok_or(Error::FailedPrecondition)
    }
}

fn for_each_fee(registry: &Registry, mut callback: impl FnMut(&dyn Fee)) {
    let mut next = registry.fees.as_deref();
    while let Some(fee) = next {
        callback(fee);
        next = fee.next();
    }
}

/// The real StartedWorker's root, outside Source/Job/accounts. It replaces the
/// existing outer Arc owner; it introduces no new ordinary allocation or task.
pub(crate) struct NativeHostBaseOwner {
    root: Option<Arc<WorkerConnection>>,
    detached_registry: Option<Box<Registry>>,
    retired_raw_work: Option<Box<dyn super::NativeJobEventFinalizerWork>>,
}
impl NativeHostBaseOwner {
    pub(crate) fn new_non_hdfs(connection: WorkerConnection) -> Result<Self> {
        let root = Arc::new(connection);
        // Unknown/pre-owned origins refuse adoption; never overwrite a binding.
        root.inner
            .native_host_base
            .outer
            .compare_exchange(
                0,
                Arc::as_ptr(&root) as usize,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map_err(|_| Error::FailedPrecondition)?;
        Ok(Self {
            root: Some(root),
            detached_registry: None,
            retired_raw_work: None,
        })
    }
    pub(crate) fn alias_ref(&self) -> Option<&Arc<WorkerConnection>> {
        self.root.as_ref()
    }
    pub(crate) fn alias(&self) -> Arc<WorkerConnection> {
        self.root
            .as_ref()
            .expect("live supervised Host root")
            .clone()
    }
    pub(crate) fn is_present(&self) -> bool {
        self.root.is_some() || self.detached_registry.is_some()
    }
    pub(crate) fn take_after_stop(&mut self) -> Option<Self> {
        if !self.is_present() {
            if let Some(work) = self.retired_raw_work.take() {
                work.destroy();
            }
            return None;
        }
        if self.try_retire().is_ok() {
            if let Some(work) = self.retired_raw_work.take() {
                work.destroy();
            }
            return None;
        }
        if self.detached_registry.is_some() {
            return Some(Self {
                root: self.root.take(),
                detached_registry: self.detached_registry.take(),
                retired_raw_work: self.retired_raw_work.take(),
            });
        }
        let root = self.root.as_ref()?;
        if root
            .inner
            .native_host_base
            .registry
            .load(Ordering::Acquire)
            .is_null()
        {
            // An unknown in-flight first adoption owns no paid link yet. Keep
            // its actual root rather than allocate an unfunded retirement node.
            if let Some(root) = self.root.take() {
                std::mem::forget(root);
            }
            None
        } else {
            Some(Self {
                root: self.root.take(),
                detached_registry: self.detached_registry.take(),
                retired_raw_work: self.retired_raw_work.take(),
            })
        }
    }
    fn replace_next(
        &mut self,
        next: Option<Self>,
    ) -> std::result::Result<Option<Self>, (Error, Option<Self>)> {
        if let Some(registry) = &mut self.detached_registry {
            return Ok(std::mem::replace(&mut registry.next_root, next));
        }
        let Some(root) = self.root.as_ref() else {
            return Err((FAILURE, next));
        };
        let tracker = &root.inner.native_host_base;
        let access = match tracker.enter() {
            Ok(access) => access,
            Err(error) => return Err((error, next)),
        };
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err((FAILURE, next));
        }
        let registry = unsafe { &mut *pointer };
        let previous = std::mem::replace(&mut registry.next_root, next);
        drop(access);
        Ok(previous)
    }
    fn try_retire(&mut self) -> Result<()> {
        if self.detached_registry.is_some() {
            return self.retire_detached();
        }
        let root = self.root.as_ref().ok_or(FAILURE)?;
        // Joining occurs outside the fee gate and every channel/account lock.
        if !root.inner.native_host_threads.join_finished()? {
            return Err(Error::Conflict);
        }
        let tracker = &root.inner.native_host_base;
        let access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            // A surviving by-value ordinary connection clone must never adopt
            // through the old outer pointer after its real owner disappears.
            tracker.outer.store(0, Ordering::Release);
            drop(access);
            drop(self.root.take());
            return Ok(());
        }
        let registry = unsafe { &mut *pointer };
        if let Some(keeper) = registry.raw_channel_allocation.as_mut() {
            if !keeper.try_retire()? {
                return Err(Error::Conflict);
            }
            registry.raw_channel_allocation = None;
        }
        let registry = unsafe { &*pointer };
        if registry.fault
            || registry.next_root.is_some()
            || Arc::strong_count(root) != 1
            || Arc::weak_count(root) != 1
            || Arc::strong_count(&root.inner) != 1
            || Arc::weak_count(&root.inner) != 1
        {
            return Err(Error::Conflict);
        }
        // With no external strong/Weak alias, no concurrent native caller can
        // manufacture another alias. try_unwrap supplies the consuming proof.
        drop(access);
        let root = self.root.take().ok_or(FAILURE)?;
        let value = match Arc::try_unwrap(root) {
            Ok(value) => value,
            Err(root) => {
                self.root = Some(root);
                return Err(Error::Conflict);
            }
        };
        // Move the SAME existing RegistryBox outside both Root Arcs BEFORE
        // dropping any transport fields. It retains its old next_root link.
        self.detached_registry = Some(unsafe { Box::from_raw(pointer) });
        let value = ManuallyDrop::new(value);
        // WorkerConnection's only owning field; its Drop cannot run before we
        // detach the registry and consume this exact inner Arc.
        let inner = unsafe { std::ptr::read(&value.inner) };
        inner
            .native_host_base
            .registry
            .store(std::ptr::null_mut(), Ordering::Release);
        let inner = match Arc::try_unwrap(inner) {
            Ok(inner) => inner,
            Err(inner) => {
                std::mem::forget(inner);
                if let Some(registry) = &mut self.detached_registry {
                    registry.fault = true;
                }
                return Err(FAILURE);
            }
        };
        // Native Mutex backends and the original owning fields are destroyed.
        // Deep shared heap owners are expressly outside this body invoice.
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(inner))).is_err() {
            let registry = self.detached_registry.as_mut().ok_or(FAILURE)?;
            registry.fault = true;
            for_each_fee(registry, |fee| fee.poison());
            return Err(FAILURE);
        }
        self.retire_detached()
    }
    fn retire_detached(&mut self) -> Result<()> {
        let registry = self.detached_registry.as_mut().ok_or(FAILURE)?;
        if registry.fault
            || registry.next_root.is_some()
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(Error::Conflict);
        }
        // Drop the Registry's own SAME scope reference after all actual Root,
        // transport and source-origin owning fields have died, then ask the
        // outside keeper. Broad Host loans must never retain a ScopeArc.
        drop(registry.connection_scope.take());
        // These SAME source Handle keepers must consume the actual final Arc
        // and native Mutex before their ChargeOwners release canonical Scope
        // aliases. Reversing this order would deadlock the source Scope keeper.
        for index in 0..registry.tonic_buffer_keepers.len() {
            let result = match registry.tonic_buffer_keepers[index].as_mut() {
                Some(keeper) => keeper.try_retire(),
                None => Ok(true),
            };
            match result {
                Ok(false) => return Err(Error::Conflict),
                Ok(true) => registry.tonic_buffer_keepers[index] = None,
                Err(_) => {
                    // Distinct from a live alias: source poison/unknown state
                    // keeps every complete keeper/loan and poisons the actual
                    // original now. Do not retry it as merely Busy/clean.
                    registry.fault = true;
                    for_each_fee(registry, |fee| fee.poison());
                    if let Some(keeper) = &registry.connection_keeper {
                        keeper.poison_original();
                    }
                    return Err(FAILURE);
                }
            }
        }
        if let Some(keeper) = registry.connection_keeper.take()
            && let Err(keeper) = keeper.try_retire()
        {
            registry.connection_keeper = Some(keeper);
            return Err(Error::Conflict);
        }
        if let Some(seed) = registry.native_runtime_seed.take() {
            seed.destroy();
        }
        let mut raw_work = None;
        if let Some(pair) = registry.raw_channel_scope.as_mut() {
            if !pair.try_retire()? {
                return Err(Error::Conflict);
            }
            raw_work = pair.take_retired_work();
        }
        drop(registry.raw_channel_scope.take());
        if raw_work.is_some() {
            self.retired_raw_work = raw_work;
        }
        if !registry.source_controls_gone.load(Ordering::Acquire) {
            return Err(Error::Conflict);
        }
        if (registry.worker_lease.0.is_some()
            || registry.pregrant_highwater_original.is_some()
            || (registry.ping_staging_original.is_some()
                || (registry.raw_staging_original.is_some()
                    || registry.remote_raw_staging_original.is_some())))
            && !registry.worker_reaped.load(Ordering::Acquire)
        {
            return Err(Error::Conflict);
        }
        let registry = self.detached_registry.take().ok_or(FAILURE)?;
        // Actual RegistryBox is freed first, then its last Weak controls free
        // BOTH Arc shells. Only then can the real broad Host invoice return.
        let mut registry = physically_unbox(registry);
        let fees = registry.fees.take();
        let worker_lease = registry.worker_lease.0.take();
        let scalar = registry.pregrant_highwater_original.take();
        let ping_staging = registry.ping_staging_original.take();
        let raw_staging = registry.raw_staging_original.take();
        let remote_raw_staging = registry.remote_raw_staging_original.take();
        drop(registry); // final Weak controls are physically gone too
        // Real same-epoch reap above proved the actual Worker word physically
        // absent. Neither BASE installation, metadataReady nor RoleControl can
        // retire or reassign this first-original fixed epoch baseline.
        // Genuine actual Worker reap proves both source Stage Boxes and its
        // one receipt slot absent; RegistryBox/finalWeaks are already freed.
        // Consume full bridge Box before the actual first original credit.
        drop(ping_staging.map(ManuallyDrop::into_inner));
        drop(raw_staging.map(ManuallyDrop::into_inner));
        // Independent Worker stage ticket survives local physical lastfree;
        // only actual SAME Worker reap + RegistryBox/finalWeak free retire it.
        drop(remote_raw_staging.map(ManuallyDrop::into_inner));
        drop(scalar.map(ManuallyDrop::into_inner));
        if let Some(lease) = worker_lease {
            // SAFETY: only the real same-connection ActualWorkerReap path sets
            // worker_reaped; full Registry/Weak shells are physically gone.
            unsafe {
                lease.retire_after_worker_reap();
            }
        }
        let mut next = fees;
        while let Some(fee) = next {
            next = fee.release();
        }
        Ok(())
    }
}
impl std::ops::Deref for NativeHostBaseOwner {
    type Target = WorkerConnection;
    fn deref(&self) -> &Self::Target {
        self.root.as_deref().expect("live supervised Host root")
    }
}
impl Drop for NativeHostBaseOwner {
    fn drop(&mut self) {
        if !self.is_present() {
            if let Some(work) = self.retired_raw_work.take() {
                if std::thread::panicking() {
                    work.poison_original();
                    std::mem::forget(work);
                } else {
                    work.destroy();
                }
            }
            return;
        }

        let retired = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.try_retire()));
        if matches!(retired, Ok(Ok(())))
            && let Some(work) = self.retired_raw_work.take()
        {
            work.destroy();
        }

        if !matches!(retired, Ok(Ok(()))) {
            if let Some(work) = self.retired_raw_work.take() {
                work.poison_original();
                std::mem::forget(work);
            }

            if let Some(root) = self.root.take() {
                std::mem::forget(root);
            }
            if let Some(registry) = self.detached_registry.take() {
                // Protect the entire owning Box BEFORE an original's poison
                // callback can unwind; raw token targets must stay alive.
                let registry = ManuallyDrop::new(registry);
                for_each_fee(&registry, |fee| fee.poison());
                if let Some(keeper) = &registry.connection_keeper {
                    keeper.poison_original();
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;

/// Inline head retained by the existing per-plugin supervisor entry. Links
/// occupy each actual pre-paid Registry; this introduces no allocation or task.
/// It owns actual roots outside Accounts, Sources and the connections they pay.
#[derive(Default)]
pub(crate) struct NativeHostPendingRoots {
    head: Option<NativeHostBaseOwner>,
}
impl NativeHostPendingRoots {
    pub(crate) fn is_empty(&self) -> bool {
        self.head.is_none()
    }
    pub(crate) fn retain(&mut self, mut owner: NativeHostBaseOwner) {
        let next = self.head.take();
        match owner.replace_next(next) {
            Ok(None) => self.head = Some(owner),
            Ok(Some(unexpected)) => {
                // Private invariant failure preserves every actual root/debt.
                std::mem::forget(unexpected);
                std::mem::forget(owner);
            }
            Err((_error, next)) => {
                self.head = next;
                std::mem::forget(owner);
            }
        }
    }
    pub(crate) fn retry_physical_retirement(&mut self) {
        while let Some(mut owner) = self.head.take() {
            let next = match owner.replace_next(None) {
                Ok(next) => next,
                Err((_error, _)) => {
                    self.head = Some(owner);
                    return;
                }
            };
            let attempted =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| owner.try_retire()));
            match attempted {
                Ok(Ok(())) => self.head = next,
                Ok(Err(_)) => {
                    match owner.replace_next(next) {
                        Ok(None) => self.head = Some(owner),
                        Ok(Some(unexpected)) => {
                            std::mem::forget(unexpected);
                            std::mem::forget(owner);
                        }
                        Err((_error, next)) => {
                            self.head = next;
                            std::mem::forget(owner);
                        }
                    }
                    // Busy preserves ALL later roots and their original debt.
                    return;
                }
                Err(_) => {
                    if owner.is_present() {
                        // No consumed-pointer replay after a callback unwind.
                        match owner.replace_next(next) {
                            Ok(None) => self.head = Some(owner),
                            Ok(Some(unexpected)) => {
                                std::mem::forget(unexpected);
                                std::mem::forget(owner);
                            }
                            Err((_error, next)) => {
                                self.head = next;
                                std::mem::forget(owner);
                            }
                        }
                    } else {
                        self.head = next;
                    }
                    return;
                }
            }
        }
    }
    pub(crate) fn append(&mut self, mut other: Self) {
        // Move actual nodes using their existing paid links. No allocation,
        // re-charge, quota or account is created by moving supervisor ownership.
        while let Some(mut owner) = other.head.take() {
            match owner.replace_next(None) {
                Ok(next) => {
                    other.head = next;
                    self.retain(owner);
                }
                Err((_error, _)) => {
                    std::mem::forget(owner);
                    return;
                }
            }
        }
    }
}
impl Drop for NativeHostPendingRoots {
    fn drop(&mut self) {
        // Unknown owner loss never silently returns fees from still-live roots.
        if let Some(head) = self.head.take() {
            std::mem::forget(head);
        }
    }
}

/// Opaque real Host outer-root owner for the explicitly enabled isolated
/// same-process financial pair. It grants NO Source, process-reap or reading
/// profile; unknown Drop retains the genuine original root/debt as production.
#[cfg(feature = "hdfs-reader-test-barriers")]
pub struct NativeSameProcessFinancialHostRoot {
    owner: NativeHostBaseOwner,
}
#[cfg(feature = "hdfs-reader-test-barriers")]
impl NativeSameProcessFinancialHostRoot {
    /// Bind the SAME actually connected inherited-lane/actual-origin object to
    /// its genuine native outer owner. Trusted and peer PID must both be this
    /// process. This is only a finite test/dev actor, never supervised-process
    /// admission or a numeric/nonce identity constructor.
    pub fn new(connection: WorkerConnection) -> Result<Self> {
        let proof = connection
            .inner
            .native_generation
            .as_ref()
            .ok_or(Error::FailedPrecondition)?;
        if proof.worker_pid != std::process::id() || proof.trusted_worker_pid != std::process::id()
        {
            return Err(Error::PermissionDenied);
        }
        let owner = NativeHostBaseOwner::new_non_hdfs(connection)?;
        // The normal complete source identity gate still checks actual distinct
        // Control/Bulk origins, once-IO, exact epoch/Hello and genuine owner.
        owner.alias().native_connection_control_identity()?;
        Ok(Self { owner })
    }
    /// Financial fixture only. Call after real roles joined and external
    /// aliases ended. The production consuming physical checks remain intact.
    pub fn try_retire_after_join(&mut self) -> Result<()> {
        self.owner.try_retire()?;
        // The consuming inner helper has RETURNED: actual Root/Inner Arcs,
        // source controls, Registry Box and final Weaks are physically gone.
        // Finish the SAME affine outside token here, before the caller can
        // test original-bank zero; no live Source/Scope is cleared as a fact.
        if let Some(work) = self.owner.retired_raw_work.take() {
            work.destroy();
        }
        Ok(())
    }
    /// Start the real current-reserved Job stream on this same-process root.
    /// The fixture must already have prepared the immutable-header sponsor.
    pub fn start_raw_jobs(&self) -> Result<()> {
        self.owner.alias().start_native_raw_jobs_financial_fixture()
    }

    /// A real alias of that same native outer owner; no reconstructed object.
    pub fn alias(&self) -> Arc<WorkerConnection> {
        self.owner.alias()
    }
}
#[cfg(feature = "hdfs-reader-test-barriers")]
impl std::fmt::Debug for NativeSameProcessFinancialHostRoot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeSameProcessFinancialHostRoot { .. }")
    }
}

#[cfg(feature = "hdfs-reader-test-barriers")]
impl WorkerConnection {
    /// Read-only borrowed actual runtime. This is no payer or qualification.
    pub fn with_native_runtime_for_financial_fixture<T>(
        &self,
        inspect: impl for<'a> FnOnce(&'a tokio::runtime::Handle) -> T,
    ) -> T {
        inspect(self.inner.runtime.handle())
    }
}

pub(super) fn host_native_seed_proof<'a>(
    inner: &ConnectionInner,
    handle: &'a tokio::runtime::Handle,
) -> Result<tokio::native_current_funding::NativeRuntimeSeedProof<'a>> {
    let tracker = &inner.native_host_base;
    let _access = tracker.enter()?;
    let pointer = tracker.registry.load(Ordering::Acquire);
    if pointer.is_null() {
        return Err(Error::FailedPrecondition);
    }
    let registry = unsafe { &*pointer };
    if registry.fault
        || registry.source_fault.load(Ordering::Acquire)
        || handle.id() != inner.runtime.handle().id()
    {
        return Err(Error::PermissionDenied);
    }
    registry
        .native_runtime_seed
        .as_ref()
        .ok_or(Error::FailedPrecondition)?
        .proof(handle)
}

impl WorkerConnection {
    pub(super) fn install_native_retained_source_binding(
        &self,
        original: &super::reader_preparation::Preparation,
    ) -> Result<()> {
        let Some(binding) = original.retained_source_binding(self)? else {
            return Ok(());
        };
        binding.matches_connection(self)?;
        let identity = self.native_connection_control_identity()?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        let registry = unsafe { &mut *pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(Error::PermissionDenied);
        }
        match registry.retained_source_binding {
            Some(old) if old != binding => Err(Error::PermissionDenied),
            _ => {
                registry.retained_source_binding = Some(binding);
                Ok(())
            }
        }
    }
    pub(super) fn selected_native_retained_source_profile(
        &self,
        kind: prisena_format_plugin_contract::retained_current::NativeRetainedOperationKind,
        operation: &str,
    ) -> Option<super::retained_current::NativeRetainedCurrentProfile> {
        let declaration = self.inner.declarations.get(operation)?;
        let identity = self.native_connection_control_identity().ok()?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter().ok()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return None;
        }
        let registry = unsafe { &*pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || registry.source_fault.load(Ordering::Acquire)
        {
            return None;
        }
        registry
            .retained_source_binding
            .as_ref()?
            .profile(kind, operation, declaration)
    }
}

fn require_epoch_stage_provenance(
    registry: &Registry,
    family: super::epoch_staging::NativeEpochStageFamily,
    qualified: bool,
) -> Result<()> {
    if qualified && registry.epoch_stage_source_mask & (1 << (family as u8)) == 0 {
        return Err(Error::PermissionDenied);
    }
    Ok(())
}
fn take_process_epoch_stage(
    registry: &Registry,
    identity: NativeConnectionControlIdentity,
    family: super::epoch_staging::NativeEpochStageFamily,
    qualified: bool,
) -> Result<Option<bytes::native_funding::Charge>> {
    match registry
        .worker_lease
        .0
        .as_ref()
        .and_then(|lease| lease.epoch_stage_original())
    {
        Some(source) => {
            source.check_epoch(identity)?;
            source.take_epoch_stage_charge(family).map(Some)
        }
        None if qualified => Err(Error::FailedPrecondition),
        // Legacy/financial structural fixture route only. No production source
        // can borrow a fresh/old Open here or convert this debt into a source.
        None => Ok(None),
    }
}

impl WorkerConnection {
    /// Genuine source availability only; no bool or amount installs a source.
    pub(super) fn has_process_epoch_source(&self) -> Result<bool> {
        // An ordinary/finite connection has no Registry/source yet. Do not
        // attempt to mint a native identity merely to ask whether one exists.
        {
            let tracker = &self.inner.native_host_base;
            let _access = tracker.enter()?;
            let pointer = tracker.registry.load(Ordering::Acquire);
            if pointer.is_null() {
                return Ok(false);
            }
            let registry = unsafe { &*pointer };
            if registry
                .worker_lease
                .0
                .as_ref()
                .and_then(|lease| lease.epoch_stage_original())
                .is_none()
            {
                return Ok(false);
            }
        }
        let identity = self.native_connection_control_identity()?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Ok(false);
        }
        let registry = unsafe { &*pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(Error::PermissionDenied);
        }
        let Some(source) = registry
            .worker_lease
            .0
            .as_ref()
            .and_then(|lease| lease.epoch_stage_original())
        else {
            return Ok(false);
        };
        source.check_epoch(identity)?;
        Ok(true)
    }
    /// Same4 actual beforeSpawn tickets before an ordinary-first raw HTTP.
    /// No HeaderSHA/ordinal/firstpending metadata exists or is fabricated here.
    pub(super) fn ensure_process_epoch_staging_originals(&self) -> Result<()> {
        use super::epoch_staging::NativeEpochStageFamily as F;
        let identity = self.native_connection_control_identity()?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        let registry = unsafe { &mut *pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(Error::PermissionDenied);
        }
        for family in [
            F::DispatchHighwater,
            F::PingStages,
            F::LocalRawStage,
            F::RemoteRawStage,
        ] {
            if registry.epoch_stage_source_mask & (1 << (family as u8)) != 0 {
                continue;
            }
            let occupied = match family {
                F::DispatchHighwater => registry.pregrant_highwater_original.is_some(),
                F::PingStages => registry.ping_staging_original.is_some(),
                F::LocalRawStage => {
                    registry.raw_staging_original.is_some() || registry.raw_stage_sponsor.is_some()
                }
                F::RemoteRawStage => {
                    registry.remote_raw_staging_original.is_some()
                        || registry.remote_raw_stage_sponsor.is_some()
                }
            };
            if occupied {
                return Err(Error::PermissionDenied);
            }
            let charge = ManuallyDrop::new(
                take_process_epoch_stage(registry, identity, family, true)?
                    .ok_or(Error::FailedPrecondition)?,
            );
            match family {
                F::DispatchHighwater => registry.pregrant_highwater_original = Some(charge),
                F::PingStages => registry.ping_staging_original = Some(charge),
                F::LocalRawStage => registry.raw_staging_original = Some(charge),
                F::RemoteRawStage => registry.remote_raw_staging_original = Some(charge),
            }
            registry.epoch_stage_source_mask |= 1 << (family as u8);
        }
        Ok(())
    }
}

impl super::WorkerConnection {
    /// SAME pre-spawn original, now bound to the real Host root. No new Worker
    /// debit, nonce or original is minted on the first metadata/512 path.
    pub(super) fn process_startup_base(
        &self,
    ) -> Result<Option<([u8; 32], super::NativeConnectionControlProfileView)>> {
        let identity = self.native_connection_control_identity()?;
        let _access = self.inner.native_host_base.enter()?;
        let pointer = self.inner.native_host_base.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Ok(None);
        }
        let registry = unsafe { &*pointer };
        let Some(lease) = registry.worker_lease.0.as_ref() else {
            return Ok(None);
        };
        let Some(grant) = lease.process_startup_grant() else {
            return Ok(None);
        };
        if registry.connection_identity != Some(identity)
            || lease.identity() != Some(identity)
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(Error::PermissionDenied);
        }
        let profile = lease.profile().ok_or(Error::FailedPrecondition)?;
        if grant.source_profile_digest != profile.digest {
            return Err(Error::PermissionDenied);
        }
        Ok(Some((grant.original_nonce, profile)))
    }
    pub(super) fn begin_process_base_binding(&self) -> Result<bool> {
        match self
            .inner
            .native_host_base
            .connection_phase
            .compare_exchange(2, PROCESS_BASE_CLAIMED, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => Ok(true),
            Err(3 | PROCESS_BASE_IN_FLIGHT | PROCESS_BASE_REPLIED | PROCESS_BASE_CLAIMED) => {
                Ok(false)
            }
            Err(_) => Err(Error::FailedPrecondition),
        }
    }

    pub(super) fn mark_process_base_sent(&self) -> Result<()> {
        self.inner
            .native_host_base
            .connection_phase
            .compare_exchange(
                PROCESS_BASE_CLAIMED,
                PROCESS_BASE_IN_FLIGHT,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map_err(|_| Error::Conflict)?;
        Ok(())
    }

    pub(super) fn refuse_unsent_process_base(&self) {
        let _ = self
            .inner
            .native_host_base
            .connection_phase
            .compare_exchange(PROCESS_BASE_CLAIMED, 4, Ordering::AcqRel, Ordering::Acquire);
    }

    pub(super) fn process_base_binding_ready(&self, sender: bool) -> Result<bool> {
        match self
            .inner
            .native_host_base
            .connection_phase
            .load(Ordering::Acquire)
        {
            3 => Ok(true),
            PROCESS_BASE_REPLIED if sender => Ok(true),
            PROCESS_BASE_IN_FLIGHT | PROCESS_BASE_REPLIED => Ok(false),
            _ => Err(Error::FailedPrecondition),
        }
    }

    pub(super) fn finish_process_base_binding(&self) -> Result<()> {
        self.native_connection_control_scope()?;
        self.inner
            .native_host_base
            .connection_phase
            .compare_exchange(PROCESS_BASE_REPLIED, 3, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Error::Conflict)?;
        Ok(())
    }

    pub(super) fn process_base_binding_failed(&self) -> bool {
        self.inner
            .native_host_base
            .connection_phase
            .load(Ordering::Acquire)
            == PROCESS_BASE_FAILED
    }

    pub(super) fn fail_process_base_binding(&self) {
        let phase = &self.inner.native_host_base.connection_phase;
        let _ = phase.fetch_update(Ordering::AcqRel, Ordering::Acquire, |actual| {
            matches!(actual, PROCESS_BASE_IN_FLIGHT | PROCESS_BASE_REPLIED)
                .then_some(PROCESS_BASE_FAILED)
        });
    }

    /// The actual descriptor-send guard serializes this with the sender's
    /// already-paid ProcessStartup frame. A busy tracker may defer the receive.
    pub(super) fn process_base_reply_expectation(
        &self,
    ) -> Result<Option<prisena_format_plugin_contract::connection_control_base::Frame<'_>>> {
        if self
            .inner
            .native_host_base
            .connection_phase
            .load(Ordering::Acquire)
            != PROCESS_BASE_IN_FLIGHT
        {
            return Ok(None);
        }
        let process = self
            .process_startup_base()?
            .ok_or(Error::PermissionDenied)?;
        self.process_base_frame(process).map(Some)
    }

    pub(super) fn process_base_frame(
        &self,
        (nonce, profile): ([u8; 32], super::NativeConnectionControlProfileView),
    ) -> Result<prisena_format_plugin_contract::connection_control_base::Frame<'_>> {
        use prisena_format_plugin_contract::connection_control_base::{
            Frame, Kind, PreparationOwnerKind,
        };
        let labels = self.native_connection_generation_labels()?;
        let worker = profile
            .worker_control
            .checked_add(profile.worker_bulk)
            .and_then(|bytes| bytes.checked_add(profile.worker_shared))
            .ok_or(Error::CapacityExceeded)?;
        Ok(Frame {
            kind: Kind::Prepare,
            worker_epoch: self.process_epoch().ok_or(Error::WorkerLost)?,
            connection_epoch: self.inner.call_context.connection_epoch,
            control_generation: labels.0,
            bulk_generation: labels.1,
            base_nonce: nonce,
            profile_digest: profile.digest,
            host_predebited_bytes: profile.host_bytes,
            worker_predebited_bytes: worker,
            worker_control_bytes: profile.worker_control,
            worker_bulk_bytes: profile.worker_bulk,
            worker_shared_bytes: profile.worker_shared,
            preparation_owner: PreparationOwnerKind::ProcessStartup,
            preparation_nonce: nonce,
            preparation_deadline_ns: 0,
            rejection: None,
        })
    }

    pub(super) fn observe_process_base_reply(
        &self,
        frame: &prisena_format_plugin_contract::connection_control_base::Frame<'_>,
        expected: &prisena_format_plugin_contract::connection_control_base::Frame<'_>,
    ) -> Result<()> {
        observe_process_base_reply(
            &self.inner.native_host_base.connection_phase,
            frame,
            expected,
        )
    }

    pub(super) fn reserve_process_base_preparation(
        &self,
        request: bytes::native_funding::AllocationRequest<'_>,
    ) -> Result<bytes::native_funding::Charge> {
        let identity = self.native_connection_control_identity()?;
        let _access = self.inner.native_host_base.enter()?;
        let pointer = self.inner.native_host_base.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        let registry = unsafe { &*pointer };
        let lease = registry
            .worker_lease
            .0
            .as_ref()
            .ok_or(Error::FailedPrecondition)?;
        if lease.identity() != Some(identity)
            || lease.process_startup_grant().is_none()
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(Error::PermissionDenied);
        }
        // Only the sealed Core implementation handles this callback. Its exact
        // request contains no generic F, performs no Root/Registry reentry or IO.
        lease.reserve_process_preparation(request)
    }
}

fn observe_process_base_reply(
    phase: &AtomicU8,
    frame: &prisena_format_plugin_contract::connection_control_base::Frame<'_>,
    expected: &prisena_format_plugin_contract::connection_control_base::Frame<'_>,
) -> Result<()> {
    use prisena_format_plugin_contract::connection_control_base::{Kind, PreparationOwnerKind};
    if expected.preparation_owner != PreparationOwnerKind::ProcessStartup
        || !frame.is_reply_for(expected)
    {
        return Err(Error::PermissionDenied);
    }
    let next = match frame.kind {
        Kind::Ready => PROCESS_BASE_REPLIED,
        Kind::Rejected => PROCESS_BASE_FAILED,
        Kind::Prepare => return Err(Error::ProtocolFailure),
    };
    phase
        .compare_exchange(
            PROCESS_BASE_IN_FLIGHT,
            next,
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .map_err(|_| Error::ProtocolFailure)?;
    Ok(())
}

impl super::WorkerConnection {
    /// Source-fixed synchronous descriptor send work shapes, no payment/token.
    pub fn native_process_base_send_layouts() -> [std::alloc::Layout; 2] {
        crate::descriptor_lane::native_base_send_layouts()
    }
}

impl WorkerConnection {
    pub(super) fn prepare_process_raw_channel_source(
        &self,
    ) -> Result<bytes::native_funding::ScopeRef> {
        let identity = self.native_connection_control_identity()?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        let registry = unsafe { &mut *pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(Error::PermissionDenied);
        }
        if let Some(pair) = registry.raw_channel_scope.as_ref() {
            if !registry.raw_channel_scope_process {
                return Err(Error::PermissionDenied);
            }
            return pair.scope_ref().cloned().ok_or(Error::FailedPrecondition);
        }
        let source = registry
            .worker_lease
            .0
            .as_ref()
            .and_then(|lease| lease.epoch_stage_original())
            .ok_or(Error::FailedPrecondition)?;
        source.check_epoch(identity)?;
        let pair = source.prepare_raw_channel_source()?;
        let scope = pair.scope_ref().cloned().ok_or(Error::FailedPrecondition)?;
        registry.raw_channel_scope = Some(pair);
        registry.raw_channel_scope_process = true;
        Ok(scope)
    }
    pub(super) fn ensure_process_host_runtime_seed(&self) -> Result<()> {
        let identity = self.native_connection_control_identity()?;
        let tracker = &self.inner.native_host_base;
        let _access = tracker.enter()?;
        let pointer = tracker.registry.load(Ordering::Acquire);
        if pointer.is_null() {
            return Err(Error::FailedPrecondition);
        }
        let registry = unsafe { &mut *pointer };
        if registry.connection_identity != Some(identity)
            || registry.fault
            || registry.source_fault.load(Ordering::Acquire)
        {
            return Err(Error::PermissionDenied);
        }
        if registry.native_runtime_seed.is_some() {
            return Ok(());
        }
        let source = registry
            .worker_lease
            .0
            .as_ref()
            .and_then(|lease| lease.epoch_stage_original())
            .ok_or(Error::FailedPrecondition)?;
        source.check_epoch(identity)?;
        let owner = source.prepare_host_runtime_seed(self.inner.runtime.handle())?;
        if let Err(error) = owner.proof(self.inner.runtime.handle()) {
            owner.poison();
            std::mem::forget(owner);
            registry.source_fault.store(true, Ordering::Release);
            return Err(error);
        }
        registry.native_runtime_seed = Some(owner);
        Ok(())
    }
}

#[cfg(test)]
mod process_base_reply_tests {
    use super::*;
    use crate::descriptor_lane::control_retired::{ReverseFrame, receive_any};
    use prisena_format_plugin_contract::connection_control_base::{
        FRAME_BYTES, Frame, Kind, PreparationOwnerKind, Rejection,
    };
    use std::os::unix::net::UnixDatagram;

    #[test]
    fn process_base_reverse_lane_validates_the_full_tuple_and_consumes_the_phase_once() {
        let expected = Frame {
            kind: Kind::Prepare,
            worker_epoch: "worker-process",
            connection_epoch: 17,
            control_generation: [1; 32],
            bulk_generation: [2; 32],
            base_nonce: [3; 32],
            profile_digest: [4; 32],
            host_predebited_bytes: 1024,
            worker_predebited_bytes: 3072,
            worker_control_bytes: 1024,
            worker_bulk_bytes: 1024,
            worker_shared_bytes: 1024,
            preparation_owner: PreparationOwnerKind::ProcessStartup,
            preparation_nonce: [3; 32],
            preparation_deadline_ns: 0,
            rejection: None,
        };
        let (host, worker) = UnixDatagram::pair().unwrap();
        let reply = |reply: Frame<'_>, phase: &AtomicU8| {
            let mut wire = [0; FRAME_BYTES];
            reply.encode(&mut wire).unwrap();
            worker.send(&wire).unwrap();
            let Some(ReverseFrame::Base(received)) = receive_any(&host).unwrap() else {
                panic!("expected actual reverse Base datagram");
            };
            let actual = Frame::decode(&received, 0, false).unwrap();
            observe_process_base_reply(phase, &actual, &expected)
        };
        let phase = AtomicU8::new(PROCESS_BASE_IN_FLIGHT);
        let ready = Frame {
            kind: Kind::Ready,
            ..expected
        };
        for wrong in [
            Frame {
                connection_epoch: 18,
                ..ready
            },
            Frame {
                control_generation: [8; 32],
                ..ready
            },
            Frame {
                bulk_generation: [8; 32],
                ..ready
            },
            Frame {
                preparation_nonce: [8; 32],
                ..ready
            },
            Frame {
                base_nonce: [8; 32],
                ..ready
            },
            Frame {
                profile_digest: [8; 32],
                ..ready
            },
            Frame {
                host_predebited_bytes: 2048,
                ..ready
            },
            Frame {
                preparation_owner: PreparationOwnerKind::OriginalOpenPreJob,
                preparation_deadline_ns: 1,
                ..ready
            },
        ] {
            assert_eq!(reply(wrong, &phase), Err(Error::PermissionDenied));
            assert_eq!(phase.load(Ordering::Acquire), PROCESS_BASE_IN_FLIGHT);
        }
        assert_eq!(reply(ready, &phase), Ok(()));
        assert_eq!(phase.load(Ordering::Acquire), PROCESS_BASE_REPLIED);
        assert_eq!(reply(ready, &phase), Err(Error::ProtocolFailure));

        let rejected = Frame {
            kind: Kind::Rejected,
            rejection: Some(Rejection::Capacity),
            ..expected
        };
        let phase = AtomicU8::new(PROCESS_BASE_IN_FLIGHT);
        assert_eq!(reply(rejected, &phase), Ok(()));
        assert_eq!(phase.load(Ordering::Acquire), PROCESS_BASE_FAILED);
        assert_eq!(reply(ready, &phase), Err(Error::ProtocolFailure));
    }
}
