//! Actual first-Open metadata pregrant ownership, before Submit. This reuses
//! the real original wallet and the existing Job reader; it creates no account,
//! metadata CALL, reading authority, transport or fake Ready/retirement receipt.
use super::{MetadataCustody, WorkerConnectionError as E};
use bytes::native_funding::{
    AllocationRequest, AllocationScope, Charge, Error, IpcCharge, IpcSubshare, RequestedLayout,
    Role, ScopeRef,
};
use prisena_format_plugin_contract::reader_pregrant::{Kind, PREGRANT_FRAME_BYTES, PregrantFrame};
use std::{
    alloc::Layout,
    mem::ManuallyDrop,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
};
#[derive(Clone, Copy)]
pub(super) struct RawStageSponsor {
    pub(super) metadata_header_sha256: [u8; 32],
    pub(super) connection_epoch: u64,
    pub(super) deadline: u64,
}
#[derive(Clone, Copy)]
pub(super) struct RemoteRawStageSponsor {
    pub(super) financial: RawStageSponsor,
    // None is a retained financial attempt only, NEVER a committed proof.
    pub(super) committed_full144_sha256: Option<[u8; 32]>,
    pub(super) dispatch_ordinal: u64,
}
const PENDING: u8 = 0;
const SENT: u8 = 1;
const READY: u8 = 2;
const REJECTED: u8 = 3;
const FAULT: u8 = 4;
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum ProcessBaseBinding {
    Legacy,
    Sender,
    Follower,
}

#[derive(Clone, Copy)]
enum BasePreparationMode {
    Reader,
    #[cfg(feature = "hdfs-reader-test-barriers")]
    KnownStructuralOnly,
}
struct FrozenPregrant {
    frame: PregrantFrame,
    wire: [u8; PREGRANT_FRAME_BYTES],
}
struct State {
    custody: Option<MetadataCustody>,
    event_record: Option<super::native_job_event::Record>,
    event_scope: Option<super::NativeJobEventScopePair>,
    retired_event_work: Option<Box<dyn super::native_job_event::NativeJobEventFinalizerWork>>,
    ticket: [u8; 32],
    frozen: OnceLock<FrozenPregrant>,
    deadline: u64,
    status: AtomicU8,
    metadata_committed: AtomicBool,
    base_status: AtomicU8,
    base_loan: OnceLock<ManuallyDrop<Charge>>,
    base_expected: [AtomicU8; prisena_format_plugin_contract::connection_control_base::FRAME_BYTES],
    construction: Option<ManuallyDrop<Charge>>,
}
impl Drop for State {
    fn drop(&mut self) {
        if let Some(work) = self.retired_event_work.take() {
            work.poison_original();
            std::mem::forget(work);
        }

        // Unknown/panic retains its full loan owner and original custody.
        if let Some(charge) = self.construction.take() {
            let _retained_whole_charge = charge;
        }
        if let Some(charge) = self.base_loan.take() {
            let _retained_whole_charge = charge;
        }
        if let Some(custody) = self.custody.take() {
            std::mem::forget(custody);
        }
    }
}
#[derive(Clone)]
pub(super) struct Preparation(Option<Arc<State>>);
impl std::fmt::Debug for Preparation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Preparation(..)")
    }
}

impl Preparation {
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn known_structural_identity(
        &self,
    ) -> Option<super::NativeConnectionControlIdentity> {
        self.state()
            .custody
            .as_ref()?
            .known_structural_connection_identity()
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn reserve_known_preparation(
        &self,
        request: AllocationRequest<'_>,
    ) -> Result<Charge, E> {
        self.state()
            .custody
            .as_ref()
            .ok_or(E::ProtocolFailure)?
            .reserve_preparation(request)
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn known_structural_unavailable(&self) -> Result<bool, E> {
        self.frozen()?;
        self.check()?;
        Ok(self.state().metadata_committed.load(Ordering::Acquire)
            && self.state().status.load(Ordering::Acquire) == READY
            && self.state().base_status.load(Ordering::Acquire) == REJECTED)
    }
    #[cfg(any(test, feature = "hdfs-reader-test-barriers"))]
    pub(super) fn new(custody: MetadataCustody, ticket: [u8; 32]) -> Result<Self, E> {
        Self::new_with_event(custody, ticket, None)
    }
    pub(super) fn new_with_event(
        custody: MetadataCustody,
        ticket: [u8; 32],
        event_scope: Option<super::NativeJobEventScopePair>,
    ) -> Result<Self, E> {
        let arc = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<State>())
            .map_err(|_| E::CapacityExceeded)?
            .0
            .pad_to_align();
        // Exact owned state plus explicit constructor stack values. Both wire
        // copies overlap during construction and independently retain IPC.
        let actual = [
            RequestedLayout {
                role: Role::Backing,
                layout: arc,
            },
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<PregrantFrame>(),
            },
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<[u8; PREGRANT_FRAME_BYTES]>(),
            },
        ];
        let shares = [
            IpcSubshare {
                layout_index: 0,
                bytes: PREGRANT_FRAME_BYTES
                    + prisena_format_plugin_contract::connection_control_base::FRAME_BYTES,
            },
            IpcSubshare {
                layout_index: 2,
                bytes: PREGRANT_FRAME_BYTES,
            },
        ];
        let payment = custody.reserve_preparation(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Subshares(&shares),
        })?;
        // Only an original current/liveness check here. No Frame, ordinal or
        // wire exists until the real first send under the original send lock.
        custody.check_pregrant_current(ticket)?;
        let deadline = custody.header().operation.absolute_deadline_ns;
        let event_record = event_scope
            .as_ref()
            .map(|scope| scope.prepare_record())
            .transpose()?;
        Ok(Self(Some(Arc::new(State {
            custody: Some(custody),
            event_record,
            event_scope,
            retired_event_work: None,
            ticket,
            frozen: OnceLock::new(),
            deadline,
            status: AtomicU8::new(PENDING),
            metadata_committed: AtomicBool::new(false),
            base_status: AtomicU8::new(PENDING),
            base_loan: OnceLock::new(),
            base_expected: std::array::from_fn(|_| AtomicU8::new(0)),
            construction: Some(ManuallyDrop::new(payment)),
        }))))
    }
    pub(super) fn prepare_native_event_publication(
        &self,
        quote: &super::native_job_event::NativeJobEventQuote<'_>,
    ) -> Result<(), E> {
        self.state()
            .event_scope
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .prepare_publication(quote)
    }
    pub(super) fn reserve_native_event_source(
        &self,
        quote: &super::native_job_event::NativeJobEventQuote<'_>,
    ) -> Result<Charge, E> {
        self.state()
            .event_scope
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .reserve_source(quote)
    }
    pub(super) fn bind_event_retirement_route(
        &self,
        route: super::native_job_reply::NativeJobEventAliasRoute,
    ) -> Result<(), E> {
        if let Some(pair) = self.state().event_scope.as_ref() {
            pair.bind_retirement_route(route)?;
        }
        Ok(())
    }
    pub(super) fn native_event_record(&self) -> Option<&super::native_job_event::Record> {
        self.state().event_record.as_ref()
    }
    pub(super) fn native_event_metadata_matches(
        &self,
        metadata: &[u8; PREGRANT_FRAME_BYTES],
        deadline: u64,
    ) -> bool {
        self.state().metadata_committed.load(Ordering::Acquire)
            && self
                .state()
                .frozen
                .get()
                .is_some_and(|frozen| frozen.wire == *metadata)
            && self.state().deadline == deadline
    }
    pub(super) fn native_event_metadata_committed(&self) -> bool {
        self.state().metadata_committed.load(Ordering::Acquire)
            && self.state().frozen.get().is_some()
    }
    pub(super) fn native_event_scope(&self) -> Option<&ScopeRef> {
        self.state().event_scope.as_ref()?.scope_ref()
    }
    pub(super) fn committed_raw_stage_source(
        &self,
        connection: &super::WorkerConnection,
    ) -> Result<RemoteRawStageSponsor, E> {
        use sha2::{Digest, Sha256};
        if !self.state().metadata_committed.load(Ordering::Acquire) {
            return Err(E::FailedPrecondition);
        }
        let frozen = self.frozen()?;
        let owner = self.state().custody.as_ref().ok_or(E::ProtocolFailure)?;
        let header = owner.header();
        let sha = owner
            .immutable_metadata_header_sha256()
            .filter(|sha| sha != &[0; 32])
            .ok_or(E::FailedPrecondition)?;
        if frozen.frame.header_sha256 != sha
            || header.source.worker_epoch != connection.process_epoch().ok_or(E::WorkerLost)?
            || header.operation.absolute_deadline_ns != self.state().deadline
            || frozen.frame.dispatch_ordinal == 0
        {
            return Err(E::PermissionDenied);
        }
        Ok(RemoteRawStageSponsor {
            financial: RawStageSponsor {
                metadata_header_sha256: sha,
                connection_epoch: connection.inner.call_context.connection_epoch,
                deadline: self.state().deadline,
            },
            committed_full144_sha256: Some(Sha256::digest(frozen.wire).into()),
            dispatch_ordinal: frozen.frame.dispatch_ordinal,
        })
    }
    pub(super) fn reserve_epoch_remote_raw_stage_original(
        &self,
        connection: &super::WorkerConnection,
    ) -> Result<(Charge, RemoteRawStageSponsor), E> {
        // Independent second actual Box and fixed IPC source obligation. Both binaries
        // compile this exact pinned controller source; qualifying the actual
        // paired artifact/features stays separate from this monetary census.
        let (fee, financial) = self.reserve_epoch_raw_stage_original(connection)?;
        Ok((
            fee,
            RemoteRawStageSponsor {
                financial,
                committed_full144_sha256: None,
                dispatch_ordinal: 0,
            },
        ))
    }
    /// Actual immutable header proof only. Financial sponsorship comes from
    /// the independent pre-spawn epoch original or explicit legacy fixture.
    pub(super) fn raw_stage_source(
        &self,
        connection: &super::WorkerConnection,
    ) -> Result<RawStageSponsor, E> {
        self.check()?;
        let owner = self.state().custody.as_ref().ok_or(E::ProtocolFailure)?;
        let header = owner.header();
        if header.source.worker_epoch != connection.process_epoch().ok_or(E::WorkerLost)?
            || header.operation.absolute_deadline_ns != self.state().deadline
        {
            return Err(E::PermissionDenied);
        }
        let sha = owner
            .immutable_metadata_header_sha256()
            .filter(|sha| sha != &[0; 32])
            .ok_or(E::FailedPrecondition)?;
        Ok(RawStageSponsor {
            metadata_header_sha256: sha,
            connection_epoch: connection.inner.call_context.connection_epoch,
            deadline: self.state().deadline,
        })
    }
    pub(super) fn reserve_epoch_raw_stage_original(
        &self,
        connection: &super::WorkerConnection,
    ) -> Result<(Charge, RawStageSponsor), E> {
        let sponsor = self.raw_stage_source(connection)?;
        let owner = self.state().custody.as_ref().ok_or(E::ProtocolFailure)?;
        let layout =
            tonic::transport::channel::NativeConnectionOrigin::raw_read_stage_requested_layout();
        let ipc =
            tonic::transport::channel::NativeConnectionOrigin::raw_read_stage_fixed_ipc_bytes();
        let actual = [RequestedLayout {
            role: Role::Backing,
            layout,
        }];
        let shares = [IpcSubshare {
            layout_index: 0,
            bytes: ipc,
        }];
        let fee = owner.reserve_preparation(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Subshares(&shares),
        })?;
        Ok((fee, sponsor))
    }
    pub(super) fn retained_source_binding(
        &self,
        connection: &super::WorkerConnection,
    ) -> Result<Option<super::retained_current::NativeRetainedSourceBinding>, E> {
        self.check()?;
        self.state()
            .custody
            .as_ref()
            .ok_or(E::ProtocolFailure)?
            .check_connection_identity(connection.native_connection_control_identity()?)?;
        Ok(self
            .state()
            .event_scope
            .as_ref()
            .and_then(|pair| pair.retained_source_binding())
            .copied())
    }
    pub(super) fn qualified_raw_reading(
        &self,
        connection: &super::WorkerConnection,
    ) -> Result<bool, E> {
        self.check()?;
        match self.state().event_scope.as_ref() {
            Some(scope) => {
                scope.require_qualified_reading_source()?;
                self.state()
                    .custody
                    .as_ref()
                    .ok_or(E::ProtocolFailure)?
                    .check_connection_identity(connection.native_connection_control_identity()?)?;
                Ok(true)
            }
            // Existing ordinary/finite metadata has no native source scope.
            // This path grants no Reading/Source and does not activate raw IO.
            None => Ok(false),
        }
    }
    pub(super) fn has_event_scope(&self) -> bool {
        self.state().event_scope.is_some()
    }
    pub(super) fn try_retire_event_scope(&mut self) -> Result<bool, E> {
        let shared = self.0.as_mut().ok_or(E::ProtocolFailure)?;
        let Some(state) = Arc::get_mut(shared) else {
            return Ok(false);
        };
        drop(state.event_record.take());
        if let Some(pair) = state.event_scope.as_mut()
            && !pair.try_retire()?
        {
            return Ok(false);
        }
        if let Some(pair) = state.event_scope.as_mut() {
            state.retired_event_work = pair.take_retired_work();
        }
        drop(state.event_scope.take());
        Ok(true)
    }
    pub(super) fn take_retired_event_work(
        &mut self,
    ) -> Result<Option<Box<dyn super::native_job_event::NativeJobEventFinalizerWork>>, E> {
        let state =
            Arc::get_mut(self.0.as_mut().ok_or(E::ProtocolFailure)?).ok_or(E::ProtocolFailure)?;
        Ok(state.retired_event_work.take())
    }
    fn state(&self) -> &State {
        self.0.as_deref().expect("one original preparation")
    }
    /// Actual same-first-original payment for the ONE persistent highwater
    /// value. The returned bridge owns only that real original Permit and its
    /// own prepaid Box, never this Preparation/Scope/Connection/metadata owner.
    /// Two actual Worker receive stages (Control/Bulk), independently owned
    /// fixed Boxes whose complete source Layout includes read position. Their
    /// IPC8 capacities are charged to the FIRST actual original before144 and
    /// retained to real epoch reap, separately from the one highwater word.
    /// The same first-original loan additionally holds the ONE actual existing
    /// PendingPrejobs Option<EndedPingStorage> shell with IPC8 selector, frozen
    /// descriptor SHA/deadline/phase/consumed control data, never a new cache or
    /// highwater alias. This exact record also persists until genuine reap.
    pub(super) fn reserve_epoch_ping_staging_original(&self) -> Result<Charge, E> {
        self.check()?;
        let layout = tonic::transport::server::NativePingEpochStage::requested_layout();
        let actual = [
            RequestedLayout {
                role: Role::Backing,
                layout,
            },
            RequestedLayout {
                role: Role::Backing,
                layout,
            },
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<
                    Option<prisena_format_plugin_contract::reader_preaccount::EndedPingStorage>,
                >(),
            },
        ];
        let ipc = [
            IpcSubshare {
                layout_index: 0,
                bytes: 8,
            },
            IpcSubshare {
                layout_index: 1,
                bytes: 8,
            },
            IpcSubshare {
                layout_index: 2,
                bytes: 8,
            },
        ];
        self.state()
            .custody
            .as_ref()
            .ok_or(E::ProtocolFailure)?
            .reserve_preparation(AllocationRequest {
                actual: &actual,
                ipc: IpcCharge::Subshares(&ipc),
            })
    }

    pub(super) fn reserve_epoch_highwater_original(&self) -> Result<Charge, E> {
        self.check()?;
        let actual = [RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<prisena_format_plugin_contract::reader_pregrant::DispatchHighWater>(
            ),
        }];
        self.state()
            .custody
            .as_ref()
            .ok_or(E::ProtocolFailure)?
            .reserve_preparation(AllocationRequest {
                actual: &actual,
                ipc: IpcCharge::Control,
            })
    }

    fn frozen(&self) -> Result<&FrozenPregrant, E> {
        self.state().frozen.get().ok_or(E::FailedPrecondition)
    }
    // Actual source caller holds the existing descriptor-send mutex. Taking a
    // number during Prepared construction can invert two legitimate sends.
    fn freeze_for_send(&self, ordinals: &AtomicU64) -> Result<&FrozenPregrant, E> {
        if self.state().frozen.get().is_some() {
            return Err(E::Conflict);
        }
        let ordinal = ordinals
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                if old == 0 { None } else { old.checked_add(1) }
            })
            .map_err(|_| E::CapacityExceeded)?;
        let frame = self
            .state()
            .custody
            .as_ref()
            .ok_or(E::ProtocolFailure)?
            .pregrant_frame(self.state().ticket, ordinal)
            .ok_or(E::FailedPrecondition)?;
        let mut wire = [0; PREGRANT_FRAME_BYTES];
        frame.encode(&mut wire).map_err(|_| E::InvalidRequest)?;
        self.state()
            .frozen
            .set(FrozenPregrant { frame, wire })
            .map_err(|_| E::Conflict)?;
        self.frozen()
    }
    /// Caller holds its EXISTING connection descriptor-send lock through one
    /// real ordinal assignment/freeze and all WouldBlock retries of SAME frame.
    pub(super) fn send(
        &self,
        lane: &std::os::unix::net::UnixDatagram,
        descriptor: std::os::fd::BorrowedFd<'_>,
        ordinals: &AtomicU64,
    ) -> Result<(), E> {
        self.check()?;
        self.state()
            .status
            .compare_exchange(PENDING, SENT, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| E::Conflict)?;
        let layouts = crate::descriptor_lane::native_pregrant_send_layouts();
        let actual = layouts.map(|layout| RequestedLayout {
            role: Role::Backing,
            layout,
        });
        let ipc = [IpcSubshare {
            layout_index: 1,
            bytes: layouts[1].size(),
        }];
        let loan = self
            .state()
            .custody
            .as_ref()
            .ok_or(E::ProtocolFailure)?
            .reserve_preparation(AllocationRequest {
                actual: &actual,
                ipc: IpcCharge::Subshares(&ipc),
            })?;
        let frozen = self.freeze_for_send(ordinals)?;
        let sent = loop {
            self.check()?;
            match crate::descriptor_lane::send_native_pregrant(lane, &frozen.wire, descriptor) {
                Ok(()) => {
                    self.state()
                        .metadata_committed
                        .store(true, Ordering::Release);
                    break Ok(());
                }
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        || error.kind() == std::io::ErrorKind::Interrupted =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                Err(_) => break Err(E::ControlTimeout),
            }
        };
        drop(loan); // named borrowed send stack/ancillary owners have ended
        sent
    }
    /// This is only an epoch-reuse decision for a known local pre-base refusal,
    /// never a refund/retirement fact. Both actual committed metadata and known
    /// uncommitted attempts retain the SAME installed node/original until reap.
    pub(super) fn quarantine_before_base(&self, error: &E, actual_base_ready: bool) -> bool {
        !actual_base_ready
            && self.state().base_status.load(Ordering::Acquire) == PENDING
            && self.state().status.load(Ordering::Acquire) != FAULT
            && matches!(
                error,
                E::ControlTimeout | E::FailedPrecondition | E::CapacityExceeded
            )
    }

    pub(super) fn observe(&self, bytes: &[u8; PREGRANT_FRAME_BYTES]) -> Result<bool, E> {
        let frame = PregrantFrame::decode(bytes, 0).map_err(|_| E::ProtocolFailure)?;
        let Some(frozen) = self.state().frozen.get() else {
            return Ok(false);
        };
        if !frame.same_original(&frozen.frame) {
            return Ok(false);
        }
        let next = match frame.kind {
            Kind::Ready => READY,
            Kind::Rejected => REJECTED,
            Kind::Metadata => return Err(E::ProtocolFailure),
        };
        if self
            .state()
            .status
            .compare_exchange(SENT, next, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            self.state().status.store(FAULT, Ordering::Release);
            return Err(E::ProtocolFailure);
        }
        Ok(true)
    }
    pub(super) fn check(&self) -> Result<(), E> {
        let owner = self.state().custody.as_ref().ok_or(E::ProtocolFailure)?;
        owner.check_pregrant_current(self.state().ticket)?;
        if let Some(frozen) = self.state().frozen.get() {
            let current = owner
                .pregrant_frame(self.state().ticket, frozen.frame.dispatch_ordinal)
                .ok_or(E::FailedPrecondition)?;
            if !current.same_original(&frozen.frame) {
                return Err(E::PermissionDenied);
            }
        }
        let now = super::super::diagnostic_monotonic_ns();
        if now == 0 || now >= self.state().deadline {
            return Err(E::ControlTimeout);
        }
        if self.state().status.load(Ordering::Acquire) == FAULT {
            return Err(E::ProtocolFailure);
        }
        Ok(())
    }
    pub(super) fn ready(&self) -> Result<bool, E> {
        self.frozen()?;
        self.check()?;
        match self.state().status.load(Ordering::Acquire) {
            READY => Ok(true),
            REJECTED => Err(E::FailedPrecondition),
            _ => Ok(false),
        }
    }
    pub(super) fn bind_connection_base(
        &self,
        connection: &super::WorkerConnection,
    ) -> Result<(), E> {
        self.bind_connection_base_mode(connection, BasePreparationMode::Reader)
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn bind_known_structural_base(
        &self,
        connection: &super::WorkerConnection,
    ) -> Result<(), E> {
        self.bind_connection_base_mode(connection, BasePreparationMode::KnownStructuralOnly)
    }
    pub(super) fn send_process_base_before_wake(
        &self,
        connection: &super::WorkerConnection,
        lane: &std::os::unix::net::UnixDatagram,
    ) -> Result<ProcessBaseBinding, E> {
        let Some(process) = connection.process_startup_base()? else {
            return Ok(ProcessBaseBinding::Legacy);
        };
        if !connection.begin_process_base_binding()? {
            return Ok(ProcessBaseBinding::Follower);
        }
        // Caller holds the actual descriptor-send guard. This distinct process
        // loan pays only Base512; the original Open still pays its Metadata wake.
        let result = self.with_base_prepare(connection, Some(process), |wire| {
            crate::descriptor_lane::send_native_base(lane, wire).map_err(|_| E::ControlTimeout)
        });
        if let Err(error) = result {
            // One DONTWAIT Unix datagram either committed completely or was not
            // sent. Keep the known local quarantine path and never resend Base.
            connection.refuse_unsent_process_base();
            return Err(error);
        }
        connection.mark_process_base_sent()?;
        Ok(ProcessBaseBinding::Sender)
    }

    pub(super) fn wait_for_process_base(
        &self,
        connection: &super::WorkerConnection,
        sender: bool,
    ) -> Result<(), E> {
        loop {
            self.check()?;
            if !connection.is_live() {
                return Err(E::WorkerLost);
            }
            if connection.process_base_binding_ready(sender)? {
                let result = if sender {
                    connection.finish_process_base_binding()
                } else {
                    connection.require_native_connection_control_ready()
                };
                if result != Err(E::Conflict) {
                    return result;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    fn bind_connection_base_mode(
        &self,
        connection: &super::WorkerConnection,
        mode: BasePreparationMode,
    ) -> Result<(), E> {
        use prisena_format_plugin_contract::native_ping_selector::Purpose;
        if !self.ready()? {
            return Err(E::FailedPrecondition);
        }
        if connection.require_native_connection_control_ready().is_ok() {
            return Ok(());
        }
        if connection.process_startup_base()?.is_some() {
            return Err(E::FailedPrecondition);
        }
        let identity = connection.native_connection_control_identity()?;
        self.with_base_prepare(connection, None, |wire| {
            self.publish_base_expected(wire)?;
            {
                let lane = connection
                    .inner
                    .descriptors
                    .lock()
                    .map_err(|_| E::ProtocolFailure)?;
                let lane = lane.as_ref().ok_or(E::FailedPrecondition)?;
                crate::descriptor_lane::send_native_base(lane, wire)
                    .map_err(|_| E::ControlTimeout)?;
            }
            self.wake_frozen(connection, Purpose::ControlBase, wire)
        })?;
        loop {
            self.check()?;
            match self.state().base_status.load(Ordering::Acquire) {
                READY => break,
                REJECTED => return Err(E::FailedPrecondition),
                FAULT => return Err(E::ProtocolFailure),
                _ => {}
            }
            if !connection.is_live() {
                return Err(E::WorkerLost);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        // Ready is solely the genuine existing reverse reader's full tuple
        // result. It grants IO admission only, NEVER physical retirement.
        // A financially acknowledged profile is never a reading/source Ready
        // constructor. Even an unexpected peer Ready cannot commit that gate.
        #[cfg(feature = "hdfs-reader-test-barriers")]
        if matches!(mode, BasePreparationMode::KnownStructuralOnly) {
            return Err(E::ProtocolFailure);
        }
        #[cfg(not(feature = "hdfs-reader-test-barriers"))]
        let _ = mode;
        connection.commit_native_worker_base_ready(identity)?;
        // The original whole temporary loan remains in this controller until
        // all actual stack/source aliases and its Arc shell are physically gone.
        Ok(())
    }

    fn with_base_prepare(
        &self,
        connection: &super::WorkerConnection,
        process: Option<([u8; 32], super::NativeConnectionControlProfileView)>,
        send: impl FnOnce(
            &[u8; prisena_format_plugin_contract::connection_control_base::FRAME_BYTES],
        ) -> Result<(), E>,
    ) -> Result<(), E> {
        use prisena_format_plugin_contract::connection_control_base as base;
        let identity = connection.native_connection_control_identity()?;
        let custody = self.state().custody.as_ref().ok_or(E::ProtocolFailure)?;
        // Burn once BEFORE the concrete Core factory can reserve/Box a new
        // Worker partition. A later failure/nonce/Open cannot refinance it.
        let profile = if let Some((_, profile)) = process {
            profile
        } else {
            connection.begin_native_worker_base_attempt(identity)?;
            // Legacy finite preparation retains its existing genuine original.
            let lease = custody.connection_worker_lease(identity)?;
            match connection.install_native_worker_base_lease(lease) {
                Ok(view) => view,
                Err((error, lease)) => {
                    let lease = ManuallyDrop::new(lease);
                    lease.poison_original();
                    return Err(error);
                }
            }
        };
        let worker = profile
            .worker_control
            .checked_add(profile.worker_bulk)
            .and_then(|n| n.checked_add(profile.worker_shared))
            .ok_or(E::CapacityExceeded)?;
        let send_layouts = crate::descriptor_lane::native_base_send_layouts();
        let actual = [
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<[u8; base::FRAME_BYTES]>(),
            },
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<base::Frame<'static>>(),
            },
            RequestedLayout {
                role: Role::Backing,
                layout: send_layouts[0],
            },
            RequestedLayout {
                role: Role::Backing,
                layout: send_layouts[1],
            },
        ];
        let ipc = [IpcSubshare {
            layout_index: 0,
            bytes: base::FRAME_BYTES,
        }];
        let request = AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Subshares(&ipc),
        };
        let loan = if process.is_some() {
            connection.reserve_process_base_preparation(request)?
        } else {
            custody.reserve_preparation(request)?
        };
        if let Err(loan) = self.state().base_loan.set(ManuallyDrop::new(loan)) {
            let _retained_whole_loan = loan;
            return Err(E::Conflict);
        }
        let frame = if let Some(process) = process {
            connection.process_base_frame(process)?
        } else {
            let labels = connection.native_connection_generation_labels()?;
            base::Frame {
                kind: base::Kind::Prepare,
                worker_epoch: connection.process_epoch().ok_or(E::WorkerLost)?,
                connection_epoch: connection.inner.call_context.connection_epoch,
                control_generation: labels.0,
                bulk_generation: labels.1,
                base_nonce: identity.seal,
                profile_digest: profile.digest,
                host_predebited_bytes: profile.host_bytes,
                worker_predebited_bytes: worker,
                worker_control_bytes: profile.worker_control,
                worker_bulk_bytes: profile.worker_bulk,
                worker_shared_bytes: profile.worker_shared,
                preparation_owner: base::PreparationOwnerKind::OriginalOpenPreJob,
                preparation_nonce: self.frozen()?.frame.operation_pregrant,
                preparation_deadline_ns: self.state().deadline,
                rejection: None,
            }
        };
        let mut wire = [0; base::FRAME_BYTES];
        frame.encode(&mut wire).map_err(|_| E::InvalidRequest)?;
        send(&wire)
    }

    fn publish_base_expected(
        &self,
        wire: &[u8; prisena_format_plugin_contract::connection_control_base::FRAME_BYTES],
    ) -> Result<(), E> {
        self.frozen()?;
        self.state()
            .base_status
            .compare_exchange(PENDING, FAULT, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| E::Conflict)?;
        for (target, byte) in self.state().base_expected.iter().zip(wire) {
            target.store(*byte, Ordering::Release);
        }
        self.state().base_status.store(SENT, Ordering::Release);
        Ok(())
    }
    pub(super) fn observe_base(
        &self,
        bytes: &[u8; prisena_format_plugin_contract::connection_control_base::FRAME_BYTES],
    ) -> Result<bool, E> {
        use prisena_format_plugin_contract::connection_control_base as base;
        let Some(frozen) = self.state().frozen.get() else {
            return Ok(false);
        };
        let frame = base::Frame::decode(bytes, 0, false).map_err(|_| E::ProtocolFailure)?;
        if frame.preparation_owner != base::PreparationOwnerKind::OriginalOpenPreJob
            || frame.preparation_nonce != frozen.frame.operation_pregrant
        {
            return Ok(false);
        }
        if !matches!(frame.kind, base::Kind::Ready | base::Kind::Rejected) {
            return Err(E::ProtocolFailure);
        }
        for (index, actual) in bytes.iter().enumerate() {
            if index == 14 || index == 378 || index == 379 {
                continue;
            }
            if *actual != self.state().base_expected[index].load(Ordering::Acquire) {
                return Err(E::ProtocolFailure);
            }
        }
        let next = if frame.kind == base::Kind::Ready {
            READY
        } else {
            REJECTED
        };
        if self
            .state()
            .base_status
            .compare_exchange(SENT, next, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            self.state().base_status.store(FAULT, Ordering::Release);
            return Err(E::ProtocolFailure);
        }
        Ok(true)
    }
    pub(super) fn wake(&self, connection: &super::WorkerConnection) -> Result<(), E> {
        self.wake_frozen(
            connection,
            prisena_format_plugin_contract::native_ping_selector::Purpose::ControlMetadata,
            &self.frozen()?.wire,
        )
    }
    fn wake_frozen(
        &self,
        connection: &super::WorkerConnection,
        purpose: prisena_format_plugin_contract::native_ping_selector::Purpose,
        frozen: &[u8],
    ) -> Result<(), E> {
        use prisena_format_plugin_contract::native_ping_selector::Selector;
        self.check()?;
        let work = Selector::work_requested_layouts(purpose);
        // Same original prepays the complete actual source Wake17, its owner
        // Box, real temporary ScopeRef and all derivation/output stack overlap
        // BEFORE scope/hash/selector/wake constructors or the original8 copy.
        let actual = [
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<ScopeRef>(),
            },
            RequestedLayout {
                role: Role::Backing,
                layout: work[0].0,
            },
            RequestedLayout {
                role: Role::Backing,
                layout: work[1].0,
            },
            RequestedLayout {
                role: Role::Backing,
                layout: work[2].0,
            },
            RequestedLayout {
                role: Role::Backing,
                layout: work[3].0,
            },
            RequestedLayout {
                role: Role::Backing,
                layout: work[4].0,
            },
            RequestedLayout {
                role: Role::Backing,
                layout: work[5].0,
            },
        ];
        let shares = [
            IpcSubshare {
                layout_index: 4,
                bytes: work[3].1,
            },
            IpcSubshare {
                layout_index: 5,
                bytes: work[4].1,
            },
            IpcSubshare {
                layout_index: 6,
                bytes: work[5].1,
            },
        ];
        // This local loan outlives ALL derivation and caller stack values. It
        // must not travel to WakeOwner, whose actual ACK may arrive while this
        // caller is still waiting with that controlled stack physically live.
        let _work_loan = self
            .state()
            .custody
            .as_ref()
            .ok_or(E::ProtocolFailure)?
            .reserve_preparation(AllocationRequest {
                actual: &actual,
                ipc: IpcCharge::Subshares(&shares),
            })?;
        let wake_actual = [
            RequestedLayout {
                role: Role::Backing,
                layout: tonic::transport::channel::NativeBootstrapWake::requested_layout(),
            },
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::new::<WakeOwner>(),
            },
        ];
        let wake_ipc = [IpcSubshare {
            layout_index: 0,
            bytes: 17,
        }];
        let loan = self
            .state()
            .custody
            .as_ref()
            .ok_or(E::ProtocolFailure)?
            .reserve_preparation(AllocationRequest {
                actual: &wake_actual,
                ipc: IpcCharge::Subshares(&wake_ipc),
            })?;
        let selector = Selector::derive(purpose, frozen).map_err(|_| E::ProtocolFailure)?;
        // SAFETY: the SAME existing State Arc is already original-paid, and
        // the temporary source link's actual Layout was reserved above.
        let scope = unsafe {
            ScopeRef::from_prepaid_scope(self.0.as_ref().ok_or(E::ProtocolFailure)?.clone())
        };
        let owner = Box::new(WakeOwner {
            preparation: Some(self.clone()),
            loan: Some(ManuallyDrop::new(loan)),
        });
        // SAFETY: exact same frozen descriptor/phase and genuine first original
        // funded all actual overlap and17B envelope before these constructors.
        let wake = match unsafe {
            tonic::transport::channel::NativeBootstrapWake::from_prepaid_selector_owner(
                owner,
                *selector.as_bytes(),
            )
        } {
            Ok(wake) => wake,
            Err(owner) => {
                owner.destroy();
                return Err(E::ProtocolFailure);
            }
        }
        .attach_physical_scope(scope);
        let origin = &connection
            .inner
            .native_generation
            .as_ref()
            .ok_or(E::FailedPrecondition)?
            .control;
        origin
            .request_bootstrap_wake(origin, wake)
            .map_err(|wake| {
                drop(wake);
                E::FailedPrecondition
            })?;
        // Local enqueue/write is not ACK. The SAME existing single h2 slot
        // must actually match/free before another phase may use this source.
        while origin
            .bootstrap_wake_is_pending(origin)
            .map_err(|_| E::WorkerLost)?
        {
            self.check()?;
            if !connection.is_live() {
                return Err(E::WorkerLost);
            }
            // Reuse this SAME blocking actor's existing bounded1ms wait.
            // This is finite synchronous polling, not a new task/waiter/queue.
            // Cancellation is rechecked every iteration; the immutable original
            // deadline bounds the last sleep as well as the next source query.
            let remaining = self
                .state()
                .deadline
                .saturating_sub(super::super::diagnostic_monotonic_ns());
            std::thread::sleep(
                std::time::Duration::from_nanos(remaining).min(std::time::Duration::from_millis(1)),
            );
        }
        Ok(())
    }
}
impl Drop for Preparation {
    fn drop(&mut self) {
        if let Some(mut shared) = self.0.take() {
            if let Some(state) = Arc::get_mut(&mut shared) {
                drop(state.event_record.take());
                if state
                    .event_scope
                    .as_mut()
                    .is_some_and(|pair| !matches!(pair.try_retire(), Ok(true)))
                {
                    std::mem::forget(shared);
                    return;
                }
                drop(state.event_scope.take());
            }
            let Some(mut state) = Arc::into_inner(shared) else {
                return;
            };
            let custody = state.custody.take();
            let charge = state.construction.take();
            let base = state.base_loan.take();
            drop(state);
            drop(custody);
            drop(base.map(ManuallyDrop::into_inner));
            drop(charge.map(ManuallyDrop::into_inner));
        }
    }
}
// SAFETY: this is the SAME actual first-Open wallet, never another account or
// Root. New source constructors submit their actual layouts/explicit IPC before
// allocation; the independent source/caller census still gates qualification.
unsafe impl AllocationScope for State {
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        if tonic::transport::channel::NativeConnectionOrigin::native_ping_ipc_bytes(request.actual)
            .is_some()
        {
            return Err(Error::ScopeMismatch);
        }
        self.custody
            .as_ref()
            .ok_or(Error::ScopeMismatch)?
            .reserve_preparation(request)
            .map_err(|_| Error::Refused)
    }
    fn reserve_source_request(
        self: Arc<Self>,
        source: bytes::native_funding::SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        use bytes::native_funding::{IpcCharge, IpcSubshare, SourceOperation as Op};
        let index = match source.operation() {
            Op::H2PingWake => 0,
            Op::H2PingPayload => 1,
            Op::H2PingAckStage => 2,
            _ => return Err(Error::ScopeMismatch),
        };
        let request = source.request();
        let expected =
            tonic::transport::channel::NativeConnectionOrigin::native_ping_source_requested_layouts(
            );
        let ipc = [17, 8, 8][index];
        if request.actual.len() != expected[index].len()
            || !request
                .actual
                .iter()
                .zip(expected[index])
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
            || request.ipc
                != IpcCharge::Subshares(&[IpcSubshare {
                    layout_index: 0,
                    bytes: ipc,
                }])
        {
            return Err(Error::ScopeMismatch);
        }
        self.custody
            .as_ref()
            .ok_or(Error::ScopeMismatch)?
            .reserve_preparation(request)
            .map_err(|_| Error::Refused)
    }
}
struct WakeOwner {
    preparation: Option<Preparation>,
    loan: Option<ManuallyDrop<Charge>>,
}
impl Drop for WakeOwner {
    fn drop(&mut self) {
        if let Some(preparation) = self.preparation.take() {
            std::mem::forget(preparation);
        }
    }
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
// SAFETY: the same actual original pays this concrete Box and named wake before
// construction/IO. Destroy unboxes before any loan/custody can retire; this is
// never a persistent connection or full physical-scope retirement claim.
unsafe impl tonic::transport::channel::NativeBootstrapOwner for WakeOwner {
    fn destroy(self: Box<Self>) {
        let mut owner = unbox(self);
        let loan = owner.loan.take();
        let prep = owner.preparation.take();
        drop(owner);
        drop(loan.map(ManuallyDrop::into_inner));
        drop(prep);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operation::{
        NativeConnectionControlIdentity, NativeConnectionControlProfileView,
        NativeConnectionControlWorkerLease, NativeReaderMetadataOwner,
    };
    use prisena_format_plugin_contract::{
        connection_control_base as base, reader_metadata_header::*,
    };
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    #[derive(Default)]
    struct Ledger {
        live: AtomicUsize,
        denied: AtomicBool,
        cancelled: AtomicBool,
        originals: AtomicUsize,
        last_paid: AtomicUsize,
        require_physical: AtomicBool,
    }
    struct Owner {
        ledger: Arc<Ledger>,
        deadline: u64,
    }
    struct Paid {
        ledger: Arc<Ledger>,
        bytes: usize,
    }
    #[inline(never)]
    #[allow(clippy::boxed_local)]
    fn unbox_paid<T>(value: Box<T>) -> T {
        *value
    }
    // SAFETY: fixture actual layout requests plus this real Box are accounted
    // before construction, and the consuming finalizer unboxes before credit.
    unsafe impl bytes::native_funding::AllocationOwner for Paid {
        fn destroy(self: Box<Self>) {
            let paid = unbox_paid(self);
            if paid.ledger.require_physical.load(Ordering::SeqCst) {
                assert!(
                    crate::operation::retirement::tests::both_freed(),
                    "actual preparation Arc/controller System allocations must free before credit"
                );
            }
            paid.ledger.live.fetch_sub(paid.bytes, Ordering::SeqCst);
        }
    }
    impl NativeReaderMetadataOwner for Owner {
        fn check_pregrant_current(&self, _ticket: [u8; 32]) -> Result<(), E> {
            if self.ledger.cancelled.load(Ordering::SeqCst) {
                Err(E::FailedPrecondition)
            } else {
                Ok(())
            }
        }
        fn header(&self) -> HeaderSpec<'_> {
            HeaderSpec {
                source: SourceHeaderSpec {
                    source_reference: "source-original",
                    connection_revision: "revision-original",
                    connection_id: "connection-original",
                    credential_binding_id: "credential-original",
                    worker_epoch: "worker-original",
                    source_correlation_epoch: 1,
                    source_readiness: [1; 32],
                    release_nonce: [2; 32],
                    initial_source_pregrant_nonce: [3; 32],
                    metadata_profile_digest: [4; 32],
                    witness_fingerprint: [5; 32],
                    display_name: "original",
                    display_path: "/original",
                },
                operation: OperationHeaderSpec {
                    window_id: "window-original",
                    operation_key: "lifecycle.open",
                    operation: ReadingOperation::Open,
                    operation_pregrant_nonce: [6; 32],
                    absolute_deadline_ns: self.deadline,
                    witness_predebited_bytes: 1024,
                    import_control_predebited_bytes: 1024,
                    bootstrap_values_predebited_bytes: 16384,
                    bootstrap_ipc_predebited_bytes: 16384,
                    execution: ExecutionRequirements {
                        profile_digest: [7; 32],
                        planning_bytes: 1024,
                        working_bytes: 1024,
                        quarantine_bytes: 1024,
                        control_bytes: 1024,
                        control_ipc_bytes: 1024,
                        output_ipc_bytes: 1024,
                    },
                },
            }
        }
        fn pregrant_frame(&self, ticket: [u8; 32], dispatch_ordinal: u64) -> Option<PregrantFrame> {
            if dispatch_ordinal == 0 || self.ledger.cancelled.load(Ordering::SeqCst) {
                return None;
            }
            Some(PregrantFrame {
                kind: Kind::Metadata,
                ticket,
                operation_pregrant: [6; 32],
                header_sha256: [8; 32],
                whole_input_bytes: 4096,
                dispatch_ordinal,
            })
        }
        fn reserve_preparation(&self, request: AllocationRequest<'_>) -> Result<Charge, E> {
            request.total_ipc_bytes().map_err(|_| E::InvalidRequest)?;
            if self.ledger.denied.load(Ordering::SeqCst) {
                return Err(E::CapacityExceeded);
            }
            let bytes = request
                .actual
                .iter()
                .try_fold(Layout::new::<Paid>().size(), |n, x| {
                    n.checked_add(x.layout.size())
                })
                .ok_or(E::CapacityExceeded)?;
            self.ledger.live.fetch_add(bytes, Ordering::SeqCst);
            // SAFETY: exact requested layouts and this real Paid Box were
            // accounted above. No native source/account/profile is qualified.
            let paid = Box::new(Paid {
                ledger: self.ledger.clone(),
                bytes,
            });
            self.ledger
                .last_paid
                .store(&*paid as *const Paid as usize, Ordering::SeqCst);
            // SAFETY: the actual same fixture layout/control request was
            // accounted before this real Box; consuming unbox precedes credit.
            Ok(unsafe { Charge::from_prepaid_owner(paid) })
        }
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            self.ledger.originals.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn preparation(ledger: &Arc<Ledger>, _construction_label: u64) -> Result<Preparation, E> {
        let deadline = crate::diagnostic_monotonic_ns() + 60_000_000_000;
        Preparation::new(
            MetadataCustody::new(Owner {
                ledger: ledger.clone(),
                deadline,
            }),
            *b"0123456789abcdef0123456789abcdef",
        )
    }
    fn base_wire(kind: base::Kind) -> [u8; base::FRAME_BYTES] {
        let mut wire = [0; base::FRAME_BYTES];
        base::Frame {
            kind,
            worker_epoch: "worker-original",
            connection_epoch: 1,
            control_generation: [1; 32],
            bulk_generation: [2; 32],
            base_nonce: [3; 32],
            profile_digest: [4; 32],
            host_predebited_bytes: 1024,
            worker_predebited_bytes: 3072,
            worker_control_bytes: 1024,
            worker_bulk_bytes: 1024,
            worker_shared_bytes: 1024,
            preparation_owner: base::PreparationOwnerKind::OriginalOpenPreJob,
            preparation_nonce: [6; 32],
            preparation_deadline_ns: 77,
            rejection: None,
        }
        .encode(&mut wire)
        .unwrap();
        wire
    }
    #[test]
    fn real_same_lane_sole_reverse_demux_matches_512_once_and_rejects_wrong_tuple() {
        let ledger = Arc::new(Ledger::default());
        let prepared = preparation(&ledger, 1).unwrap();
        prepared.freeze_for_send(&AtomicU64::new(1)).unwrap();
        let (host, worker) = std::os::unix::net::UnixDatagram::pair().unwrap();
        let expected = base_wire(base::Kind::Prepare);
        prepared.publish_base_expected(&expected).unwrap();
        let reply = base_wire(base::Kind::Ready);
        worker.send(&reply).unwrap();
        let received = crate::descriptor_lane::control_retired::receive_any(&host)
            .unwrap()
            .unwrap();
        let crate::descriptor_lane::control_retired::ReverseFrame::Base(received) = received else {
            panic!("wrong actual reply demux")
        };
        assert!(prepared.observe_base(&received).unwrap());
        assert_eq!(prepared.state().base_status.load(Ordering::Acquire), READY);
        assert!(
            prepared.observe_base(&received).is_err(),
            "replayedReady cannot be consumed twice"
        );
        let wrong = preparation(&ledger, 2).unwrap();
        wrong.freeze_for_send(&AtomicU64::new(2)).unwrap();
        wrong.publish_base_expected(&expected).unwrap();
        let mut changed = reply;
        changed[233] ^= 1;
        assert!(
            wrong.observe_base(&changed).is_err(),
            "wrong base nonce must fail complete tuple"
        );
        drop(wrong);
        drop(prepared);
        assert_eq!(ledger.live.load(Ordering::SeqCst), 0);
        assert_eq!(ledger.originals.load(Ordering::SeqCst), 2);
    }
    #[test]
    fn actual_metadata_v2_one_fd_and_sole_reply_preserve_frozen_ordinal() {
        use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
        use std::io::IoSliceMut;
        use std::mem::MaybeUninit;
        use std::os::fd::AsFd;
        let ledger = Arc::new(Ledger::default());
        let prepared = preparation(&ledger, 7).unwrap();
        let (host, worker) = std::os::unix::net::UnixDatagram::pair().unwrap();
        let file = tempfile::tempfile().unwrap();
        prepared
            .send(&host, file.as_fd(), &AtomicU64::new(7))
            .unwrap();
        assert!(prepared.state().metadata_committed.load(Ordering::Acquire));
        let mut bytes = [0; PREGRANT_FRAME_BYTES];
        let mut space = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(2))];
        let mut ancillary = RecvAncillaryBuffer::new(&mut space);
        let actual = recvmsg(
            &worker,
            &mut [IoSliceMut::new(&mut bytes)],
            &mut ancillary,
            RecvFlags::empty(),
        )
        .unwrap();
        assert_eq!(actual.bytes, 144);
        let mut rights = 0;
        for message in ancillary.drain() {
            if let RecvAncillaryMessage::ScmRights(fds) = message {
                for fd in fds {
                    rights += 1;
                    drop(fd);
                }
            }
        }
        assert_eq!(rights, 1);
        let expected = PregrantFrame::decode(&bytes, 1).unwrap();
        assert_eq!(expected.dispatch_ordinal, 7);
        assert!(
            prepared
                .send(&host, file.as_fd(), &AtomicU64::new(7))
                .is_err(),
            "success cannot emit the same ordinal again"
        );
        let mut ready = expected;
        ready.kind = Kind::Ready;
        ready.encode(&mut bytes).unwrap();
        worker.send(&bytes).unwrap();
        let received = crate::descriptor_lane::control_retired::receive_any(&host)
            .unwrap()
            .unwrap();
        let crate::descriptor_lane::control_retired::ReverseFrame::Metadata(received) = received
        else {
            panic!("metadata reply demux")
        };
        assert!(prepared.observe(&received).unwrap());
        assert!(prepared.ready().unwrap());
        let other = preparation(&ledger, 8).unwrap();
        other.freeze_for_send(&AtomicU64::new(8)).unwrap();
        other.state().status.store(SENT, Ordering::Release);
        assert!(
            !other.observe(&received).unwrap(),
            "another assigned ordinal is a foreign full tuple"
        );
        drop(other);
        drop(prepared);
        assert_eq!(ledger.live.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn actual_preparation_refusal_cancel_and_alias_hold_do_not_refund_an_early_inner_drop() {
        let ledger = Arc::new(Ledger::default());
        ledger.denied.store(true, Ordering::SeqCst);
        assert!(matches!(preparation(&ledger, 1), Err(E::CapacityExceeded)));
        assert_eq!(ledger.live.load(Ordering::SeqCst), 0);
        ledger.denied.store(false, Ordering::SeqCst);
        let owned = preparation(&ledger, 2).unwrap();
        let alias = owned.clone();
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<State>())
            .unwrap();
        let arc = Arc::as_ptr(owned.0.as_ref().unwrap()) as usize - offset;
        let paid = ledger.last_paid.load(Ordering::SeqCst);
        let _serial = crate::operation::retirement::tests::watch_two(arc, paid);
        ledger.require_physical.store(true, Ordering::SeqCst);
        assert!(ledger.live.load(Ordering::SeqCst) > 0);
        ledger.cancelled.store(true, Ordering::SeqCst);
        assert!(owned.check().is_err());
        drop(owned);
        assert!(
            ledger.live.load(Ordering::SeqCst) > 0,
            "inner owner end cannot refund actualArc alias"
        );
        drop(alias);
        assert_eq!(ledger.live.load(Ordering::SeqCst), 0);
        assert!(crate::operation::retirement::tests::both_freed());
        crate::operation::retirement::tests::clear_two();
    }
    struct UnknownLease {
        dropped: Arc<AtomicUsize>,
        poisoned: Arc<AtomicUsize>,
    }
    impl Drop for UnknownLease {
        fn drop(&mut self) {
            self.dropped.fetch_add(1, Ordering::SeqCst);
        }
    }
    // SAFETY: fixture NEVER advertises payment/profile or claims a real reap;
    // it tests whole unknown Box custody only, not actual native qualification.
    unsafe impl NativeConnectionControlWorkerLease for UnknownLease {
        fn identity(&self) -> Option<NativeConnectionControlIdentity> {
            None
        }
        fn profile(&self) -> Option<NativeConnectionControlProfileView> {
            None
        }
        fn poison_original(&self) {
            self.poisoned.fetch_add(1, Ordering::SeqCst);
        }
        unsafe fn retire_after_worker_reap(self: Box<Self>) {
            panic!("fixture never supplies a reap")
        }
    }
    #[test]
    fn unknown_worker_partition_keeps_whole_actual_lease_box_instead_of_returning_debt() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let poisoned = Arc::new(AtomicUsize::new(0));
        let owner = super::super::native_connection_control::WorkerLeaseOwner(Some(Box::new(
            UnknownLease {
                dropped: dropped.clone(),
                poisoned: poisoned.clone(),
            },
        )));
        drop(owner);
        assert_eq!(dropped.load(Ordering::SeqCst), 0);
        assert_eq!(poisoned.load(Ordering::SeqCst), 1);
    }
    #[test]
    fn known_prebase_refusals_preserve_epoch_but_never_create_retirement_facts() {
        let ledger = Arc::new(Ledger::default());
        let original = preparation(&ledger, 99).unwrap();
        assert!(!original.state().metadata_committed.load(Ordering::Acquire));
        assert!(original.quarantine_before_base(&E::FailedPrecondition, false));
        assert!(original.quarantine_before_base(&E::ControlTimeout, false));
        assert!(!original.quarantine_before_base(&E::ProtocolFailure, false));
        assert!(!original.quarantine_before_base(&E::WorkerLost, false));
        assert!(!original.quarantine_before_base(&E::ControlTimeout, true));
        original.state().status.store(REJECTED, Ordering::Release);
        assert!(original.quarantine_before_base(&E::FailedPrecondition, false));
        // A peer rejection is no physical/bootstrap/control/refund proof. This
        // policy helper neither mutates base phase nor creates a retirement fact.
        assert_eq!(
            original.state().base_status.load(Ordering::Acquire),
            PENDING
        );
        original.state().base_status.store(SENT, Ordering::Release);
        assert!(!original.quarantine_before_base(&E::ControlTimeout, false));
        original
            .state()
            .base_status
            .store(PENDING, Ordering::Release);
        original.state().status.store(FAULT, Ordering::Release);
        assert!(!original.quarantine_before_base(&E::FailedPrecondition, false));
    }

    #[test]
    fn actual_concurrent_prepared_reverse_send_freezes_ordinals_in_send_lock_order() {
        use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
        use std::io::IoSliceMut;
        use std::mem::MaybeUninit;
        use std::os::fd::AsFd;
        let ledger = Arc::new(Ledger::default());
        let older = preparation(&ledger, 1).unwrap();
        let newer = preparation(&ledger, 2).unwrap();
        assert!(older.state().frozen.get().is_none());
        assert!(newer.state().frozen.get().is_none());
        assert!(
            older.ready().is_err(),
            "no readiness before a real frozen frame"
        );
        assert!(!older.observe_base(&base_wire(base::Kind::Ready)).unwrap());
        let (host, worker) = std::os::unix::net::UnixDatagram::pair().unwrap();
        // Fixture uses the SAME one existing descriptor-send lock and counter
        // shape as production, not a queue/account or a second send mechanism.
        let lane = Arc::new(std::sync::Mutex::new((host, AtomicU64::new(1))));
        let (sent, wait_first) = std::sync::mpsc::channel();
        let newer_alias = newer.clone();
        let newer_lane = lane.clone();
        let newer_task = std::thread::spawn(move || {
            let file = tempfile::tempfile().unwrap();
            let locked = newer_lane.lock().unwrap();
            newer_alias
                .send(&locked.0, file.as_fd(), &locked.1)
                .unwrap();
            drop(locked);
            sent.send(()).unwrap();
        });
        let older_alias = older.clone();
        let older_lane = lane.clone();
        let older_task = std::thread::spawn(move || {
            wait_first.recv().unwrap();
            let file = tempfile::tempfile().unwrap();
            let locked = older_lane.lock().unwrap();
            older_alias
                .send(&locked.0, file.as_fd(), &locked.1)
                .unwrap();
        });
        newer_task.join().unwrap();
        older_task.join().unwrap();
        for ordinal in [1, 2] {
            let mut wire = [0; PREGRANT_FRAME_BYTES];
            let mut storage = [MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(2))];
            let mut ancillary = RecvAncillaryBuffer::new(&mut storage);
            assert_eq!(
                recvmsg(
                    &worker,
                    &mut [IoSliceMut::new(&mut wire)],
                    &mut ancillary,
                    RecvFlags::empty()
                )
                .unwrap()
                .bytes,
                PREGRANT_FRAME_BYTES
            );
            let mut rights = 0;
            for message in ancillary.drain() {
                if let RecvAncillaryMessage::ScmRights(fds) = message {
                    for fd in fds {
                        rights += 1;
                        drop(fd);
                    }
                }
            }
            assert_eq!(rights, 1);
            let frame = PregrantFrame::decode(&wire, 1).unwrap();
            assert_eq!(frame.dispatch_ordinal, ordinal);
            let owner = if ordinal == 1 { &newer } else { &older };
            assert_eq!(owner.frozen().unwrap().wire, wire);
            let mut ready = frame;
            ready.kind = Kind::Ready;
            ready.encode(&mut wire).unwrap();
            worker.send(&wire).unwrap();
            let Some(crate::descriptor_lane::control_retired::ReverseFrame::Metadata(reply)) =
                crate::descriptor_lane::control_retired::receive_any(&lane.lock().unwrap().0)
                    .unwrap()
            else {
                panic!("same sole reader metadata demux");
            };
            assert!(owner.observe(&reply).unwrap());
            assert!(owner.ready().unwrap());
        }
        assert_eq!(newer.frozen().unwrap().frame.dispatch_ordinal, 1);
        assert_eq!(older.frozen().unwrap().frame.dispatch_ordinal, 2);
        let file = tempfile::tempfile().unwrap();
        let locked = lane.lock().unwrap();
        assert!(newer.send(&locked.0, file.as_fd(), &locked.1).is_err());
        assert_eq!(
            locked.1.load(Ordering::Acquire),
            3,
            "successful send cannot take another ordinal"
        );
        drop(locked);
        let replay = newer.frozen().unwrap().wire;
        let mut ready = PregrantFrame::decode(&replay, 1).unwrap();
        ready.kind = Kind::Ready;
        let mut replay = replay;
        ready.encode(&mut replay).unwrap();
        assert!(newer.observe(&replay).is_err(), "echo consumed once only");
        drop(older);
        drop(newer);
        drop(lane);
        assert_eq!(ledger.live.load(Ordering::SeqCst), 0);
        assert_eq!(ledger.originals.load(Ordering::SeqCst), 2);
    }
}

impl super::WorkerConnection {
    /// Exact actual source-family quantities/IPC for the genuine original
    /// metadata preparation path. This pure matcher has no payer, amount,
    /// original/source identity, Scope, generation or Ready constructor.
    /// Core must separately own/check the real first Open before any reserve.
    pub fn matches_native_reader_preparation_request(request: AllocationRequest<'_>) -> bool {
        fn same(actual: &[RequestedLayout], expected: &[RequestedLayout]) -> bool {
            actual.len() == expected.len()
                && actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.role == b.role && a.layout == b.layout)
        }
        fn exact(request: AllocationRequest<'_>, layouts: &[Layout], ipc: IpcCharge<'_>) -> bool {
            request.actual.len() == layouts.len()
                && request
                    .actual
                    .iter()
                    .zip(layouts)
                    .all(|(a, b)| a.role == Role::Backing && a.layout == *b)
                && request.ipc == ipc
                && request.total_ipc_bytes().is_ok()
        }
        #[cfg(feature = "hdfs-reader-test-barriers")]
        if super::known_structural_preparation::matches_request(request) {
            return true;
        }
        // Exact private source current families only, never structural base.
        // Required Scope/provenance comes from the actual pending source slot;
        // neither matching these quantities nor Role grants such provenance.
        if let Some(bytes) =
            tonic::transport::channel::NativeConnectionOrigin::native_ping_ipc_bytes(request.actual)
        {
            return request.ipc
                == IpcCharge::Subshares(&[IpcSubshare {
                    layout_index: 0,
                    bytes,
                }])
                && request.total_ipc_bytes() == Ok(bytes);
        }
        if exact(request,&[tonic::transport::channel::NativeConnectionOrigin::raw_read_stage_requested_layout()],IpcCharge::Subshares(&[IpcSubshare{layout_index:0,bytes:tonic::transport::channel::NativeConnectionOrigin::raw_read_stage_fixed_ipc_bytes()}])){return true;}
        let Ok(arc) = Layout::new::<[usize; 2]>().extend(Layout::new::<State>()) else {
            return false;
        };
        if exact(
            request,
            &[
                arc.0.pad_to_align(),
                Layout::new::<PregrantFrame>(),
                Layout::new::<[u8; PREGRANT_FRAME_BYTES]>(),
            ],
            IpcCharge::Subshares(&[
                IpcSubshare {
                    layout_index: 0,
                    bytes: PREGRANT_FRAME_BYTES
                        + prisena_format_plugin_contract::connection_control_base::FRAME_BYTES,
                },
                IpcSubshare {
                    layout_index: 2,
                    bytes: PREGRANT_FRAME_BYTES,
                },
            ]),
        ) {
            return true;
        }
        if exact(
            request,
            &[Layout::new::<
                prisena_format_plugin_contract::reader_pregrant::DispatchHighWater,
            >()],
            IpcCharge::Control,
        ) {
            return true;
        }
        let stage = tonic::transport::server::NativePingEpochStage::requested_layout();
        if exact(
            request,
            &[
                stage,
                stage,
                Layout::new::<
                    Option<prisena_format_plugin_contract::reader_preaccount::EndedPingStorage>,
                >(),
            ],
            IpcCharge::Subshares(&[
                IpcSubshare {
                    layout_index: 0,
                    bytes: 8,
                },
                IpcSubshare {
                    layout_index: 1,
                    bytes: 8,
                },
                IpcSubshare {
                    layout_index: 2,
                    bytes: 8,
                },
            ]),
        ) {
            return true;
        }
        let send = crate::descriptor_lane::native_pregrant_send_layouts();
        if exact(
            request,
            &send,
            IpcCharge::Subshares(&[IpcSubshare {
                layout_index: 1,
                bytes: send[1].size(),
            }]),
        ) {
            return true;
        }
        let base = crate::descriptor_lane::native_base_send_layouts();
        if exact(
            request,
            &[
                Layout::new::<
                    [u8; prisena_format_plugin_contract::connection_control_base::FRAME_BYTES],
                >(),
                Layout::new::<
                    prisena_format_plugin_contract::connection_control_base::Frame<'static>,
                >(),
                base[0],
                base[1],
            ],
            IpcCharge::Subshares(&[IpcSubshare {
                layout_index: 0,
                bytes: prisena_format_plugin_contract::connection_control_base::FRAME_BYTES,
            }]),
        ) {
            return true;
        }
        if exact(
            request,
            &[
                tonic::transport::channel::NativeBootstrapWake::requested_layout(),
                Layout::new::<WakeOwner>(),
            ],
            IpcCharge::Subshares(&[IpcSubshare {
                layout_index: 0,
                bytes: 17,
            }]),
        ) {
            return true;
        }
        for purpose in [
            prisena_format_plugin_contract::native_ping_selector::Purpose::ControlMetadata,
            prisena_format_plugin_contract::native_ping_selector::Purpose::ControlBase,
        ] {
            let work=prisena_format_plugin_contract::native_ping_selector::Selector::work_requested_layouts(purpose);
            let actual = [
                RequestedLayout {
                    role: Role::Backing,
                    layout: Layout::new::<ScopeRef>(),
                },
                RequestedLayout {
                    role: Role::Backing,
                    layout: work[0].0,
                },
                RequestedLayout {
                    role: Role::Backing,
                    layout: work[1].0,
                },
                RequestedLayout {
                    role: Role::Backing,
                    layout: work[2].0,
                },
                RequestedLayout {
                    role: Role::Backing,
                    layout: work[3].0,
                },
                RequestedLayout {
                    role: Role::Backing,
                    layout: work[4].0,
                },
                RequestedLayout {
                    role: Role::Backing,
                    layout: work[5].0,
                },
            ];
            let ipc = [
                IpcSubshare {
                    layout_index: 4,
                    bytes: work[3].1,
                },
                IpcSubshare {
                    layout_index: 5,
                    bytes: work[4].1,
                },
                IpcSubshare {
                    layout_index: 6,
                    bytes: work[5].1,
                },
            ];
            if same(request.actual, &actual)
                && request.ipc == IpcCharge::Subshares(&ipc)
                && request.total_ipc_bytes().is_ok()
            {
                return true;
            }
        }
        false
    }
}
#[cfg(test)]
mod original_preparation_family_tests {
    use super::*;
    #[test]
    fn actual_original_preparation_source_families_refuse_foreign_same_size_and_implicit_control() {
        let layouts =
            tonic::transport::channel::NativeConnectionOrigin::native_ping_source_requested_layouts(
            );
        for actual in layouts {
            let ipc =
                tonic::transport::channel::NativeConnectionOrigin::native_ping_ipc_bytes(&actual)
                    .unwrap();
            let shares = [IpcSubshare {
                layout_index: 0,
                bytes: ipc,
            }];
            assert!(
                super::super::WorkerConnection::matches_native_reader_preparation_request(
                    AllocationRequest {
                        actual: &actual,
                        ipc: IpcCharge::Subshares(&shares)
                    }
                )
            );
            assert!(
                !super::super::WorkerConnection::matches_native_reader_preparation_request(
                    AllocationRequest {
                        actual: &actual,
                        ipc: IpcCharge::Control
                    }
                )
            );
            let wrong = [IpcSubshare {
                layout_index: 0,
                bytes: ipc - 1,
            }];
            assert!(
                !super::super::WorkerConnection::matches_native_reader_preparation_request(
                    AllocationRequest {
                        actual: &actual,
                        ipc: IpcCharge::Subshares(&wrong)
                    }
                )
            );
            let foreign_role = [RequestedLayout {
                role: Role::Shared,
                layout: actual[0].layout,
            }];
            assert!(
                !super::super::WorkerConnection::matches_native_reader_preparation_request(
                    AllocationRequest {
                        actual: &foreign_role,
                        ipc: IpcCharge::Subshares(&shares)
                    }
                )
            );
            let foreign = [RequestedLayout {
                role: Role::Backing,
                layout: Layout::from_size_align(
                    actual[0].layout.size() + 1,
                    actual[0].layout.align(),
                )
                .unwrap(),
            }];
            assert!(
                !super::super::WorkerConnection::matches_native_reader_preparation_request(
                    AllocationRequest {
                        actual: &foreign,
                        ipc: IpcCharge::Subshares(&shares)
                    }
                )
            );
        }
    }
}
