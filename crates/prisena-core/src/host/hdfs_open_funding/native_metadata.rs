//! One original Open's authoritative input. Header views borrow the real
//! retained Source and current operation; no owned grant DTO or new payer.
use super::*;
use crate::captured_copy::CaptureStore;
use crate::hdfs_reader_export::{HdfsRetainedSourceOwner, NativeSourceImport};
use crate::hdfs_reader_export::{
    SourceImportControl, SourceRetirementSink, SourceTransferController,
};
use crate::hdfs_reader_startup::SelectedNativeStartupQualification;
use prisena_format_plugin_contract::{
    reader_metadata_header::{
        ExecutionRequirements, HeaderSpec, OperationHeaderSpec, ReadingOperation,
    },
    reader_open_requirements::ImportQuote,
};
use prisena_format_plugin_host::{
    NativeReaderMetadataOwner, ReaderRetirementSource, native_reader_custody_layouts,
};
use std::fs::File;

/// Sealed physical-control retirement input to the pure original ledger.
/// No Clone/Default/serde/wire decoder or production public constructor exists.
/// Only the actual source outside finalizer in this ownership boundary may
/// construct it after complete Scope/keeper/backends physical release. Merely
/// checking alias counts, a frame/hash or a budget is never this evidence.
pub(crate) struct NativeJobEventControlsRetired {
    _private: (),
}
impl NativeJobEventControlsRetired {
    #[cfg(all(
        feature = "host-test-support",
        feature = "hdfs-reader-test-barriers",
        target_os = "macos"
    ))]
    pub(crate) fn ledger_only_raw_financial_fixture() -> Self {
        Self { _private: () }
    }

    pub(crate) fn from_physical_bridge(
        _physical: crate::host::native_job_event_bridge::NativeJobEventPhysicalReceipt,
    ) -> Self {
        Self { _private: () }
    }
}
/// DATA-record mechanism tests only. This deliberately supplies no native
/// physical evidence and must never be counted as source/caller qualification.
#[cfg(test)]
pub(crate) fn native_job_event_accounting_test_receipt() -> NativeJobEventControlsRetired {
    NativeJobEventControlsRetired { _private: () }
}

pub(crate) const fn selected_metadata_layouts() -> [Layout; 3] {
    [
        Layout::new::<NativeMetadataOwner>(),
        Layout::new::<NativeMetadataPreparation>(),
        Layout::new::<NativePreparedReaderJob>(),
    ]
}

struct OriginalMetadataOperation {
    window: String,
    operation_key: String,
    pregrant: [u8; 32],
    deadline_ns: u64,
    execution: ExecutionRequirements,
    quote: ImportQuote,
}

struct NativeMetadataData {
    bytes: Vec<u8>,
    _fingerprint: [u8; 32],
    original: OperationAccount,
    source_account: RootAccount,
    _payment: RootReservation,
}
impl NativeMetadataData {
    fn from_frame(frame: HdfsOpenMetadataFrame) -> Self {
        let HdfsOpenMetadataFrame {
            bytes,
            fingerprint,
            _funding,
            _payment,
        } = frame;
        let original = _funding.0.original_job().clone();
        let source_account = _funding.0.source_account().clone();
        // The caller's preparation retains its own external funding root;
        // the future erased MetadataOwner must never retain that State.
        drop(_funding);
        Self {
            bytes,
            _fingerprint: fingerprint,
            original,
            source_account,
            _payment,
        }
    }
    fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Actual buffers/identities die before their original reservations. Host's
/// consuming custody destroys its Box/Arc shells before this value and loans.
pub(super) struct NativeMetadataOwner {
    encoded_header: Vec<u8>,
    metadata: NativeMetadataData,
    worker: Option<std::sync::Weak<WorkerConnection>>,
    source: HdfsRetainedSourceOwner,
    operation: OriginalMetadataOperation,
    _header: RootReservation,
    _identity: RootReservation,
    _custody: [RootReservation; 2],
    _original_control: RootReservation,
    _seal: [Option<RootReservation>; 8],
    _validation: RootReservation,
    // Actual Worker before-account raw/header/controller storage. SAME original
    // operation; independent from Host validation's Source RootReservation.
    // The installed original node retains this owner through actual cleanup/reap.
    _worker_preaccount: [Permit; 2],
    event_scope: Option<prisena_format_plugin_host::NativeJobEventScopePair>,
    // Independently issued actual caller A's request invoice. Host's request
    // and descriptor fields free before MetadataCustody destroys this owner.
    native_request_loan: Option<super::native_request::NativeHostRequestLoan>,
}
impl NativeReaderMetadataOwner for NativeMetadataOwner {
    fn reserve_submit_construction(
        &self,
        quote: &prisena_format_plugin_host::NativeSubmitConstructionQuote<'_>,
    ) -> Result<bytes::native_funding::Charge, prisena_format_plugin_host::WorkerConnectionError>
    {
        use prisena_format_plugin_host::WorkerConnectionError as E;
        self.bound_current().map_err(|_| E::FailedPrecondition)?;
        if !quote.matches_header(&self.header()) {
            return Err(E::PermissionDenied);
        }
        let original = &self.metadata.original;
        original.checkpoint().map_err(|_| E::FailedPrecondition)?;
        let layout = quote.requested_layout()?;
        let actual = [bytes::native_funding::RequestedLayout {
            role: bytes::native_funding::Role::Backing,
            layout,
        }];
        let request = bytes::native_funding::AllocationRequest {
            actual: &actual,
            ipc: bytes::native_funding::IpcCharge::Control,
        };
        let control = original
            .reserve_owned(
                layout
                    .size()
                    .checked_add(crate::host::native_preparation_bridge::controller_layout().size())
                    .ok_or(E::CapacityExceeded)?,
            )
            .map_err(|_| E::CapacityExceeded)?;
        let wire = original
            .reserve_ipc_owned(0)
            .map_err(|_| E::CapacityExceeded)?;
        crate::host::native_preparation_bridge::from_prepaid(original, request, wire, control)
    }

    fn check_connection_identity(
        &self,
        identity: prisena_format_plugin_host::NativeConnectionControlIdentity,
    ) -> Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        use prisena_format_plugin_host::WorkerConnectionError as E;
        self.bound_current().map_err(|_| E::FailedPrecondition)?;
        let worker = self
            .worker
            .as_ref()
            .and_then(|weak| weak.upgrade())
            .ok_or(E::WorkerLost)?;
        if worker.native_connection_control_identity()? != identity {
            return Err(E::PermissionDenied);
        }
        Ok(())
    }

    fn immutable_metadata_header_sha256(&self) -> Option<[u8; 32]> {
        use sha2::{Digest, Sha256};
        Some(Sha256::digest(&self.encoded_header).into())
    }
    fn take_native_job_event_scope(
        &mut self,
    ) -> Result<
        Option<prisena_format_plugin_host::NativeJobEventScopePair>,
        prisena_format_plugin_host::WorkerConnectionError,
    > {
        self.current()
            .map_err(|_| prisena_format_plugin_host::WorkerConnectionError::FailedPrecondition)?;
        self.event_scope
            .take()
            .map(Some)
            .ok_or(prisena_format_plugin_host::WorkerConnectionError::FailedPrecondition)
    }
    fn check_pregrant_current(
        &self,
        ticket: [u8; 32],
    ) -> Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        use prisena_format_plugin_host::WorkerConnectionError as E;
        self.bound_current().map_err(|_| E::FailedPrecondition)?;
        let now = prisena_format_plugin_host::diagnostic_monotonic_ns();
        if now == 0 || now >= self.operation.deadline_ns {
            return Err(E::ControlTimeout);
        }
        if ticket == [0; 32] {
            return Err(E::InvalidRequest);
        }
        Ok(())
    }
    fn header(&self) -> HeaderSpec<'_> {
        HeaderSpec {
            source: self.source.metadata_header(),
            operation: operation_header(&self.operation),
        }
    }
    fn pregrant_frame(
        &self,
        ticket: [u8; 32],
        dispatch_ordinal: u64,
    ) -> Option<prisena_format_plugin_contract::reader_pregrant::PregrantFrame> {
        use sha2::{Digest, Sha256};
        self.bound_current().ok()?;
        let now = prisena_format_plugin_host::diagnostic_monotonic_ns();
        if now == 0 || now >= self.operation.deadline_ns {
            return None;
        }
        let whole = self
            .encoded_header
            .len()
            .checked_add(self.metadata.bytes().len())?;
        if dispatch_ordinal == 0 {
            return None;
        }
        let frame = prisena_format_plugin_contract::reader_pregrant::PregrantFrame {
            kind: prisena_format_plugin_contract::reader_pregrant::Kind::Metadata,
            ticket,
            operation_pregrant: self.operation.pregrant,
            header_sha256: Sha256::digest(&self.encoded_header).into(),
            whole_input_bytes: u64::try_from(whole).ok()?,
            dispatch_ordinal,
        };
        Some(frame)
    }
    fn connection_worker_lease(
        &self,
        identity: prisena_format_plugin_host::NativeConnectionControlIdentity,
    ) -> Result<
        Box<dyn prisena_format_plugin_host::NativeConnectionControlWorkerLease>,
        prisena_format_plugin_host::WorkerConnectionError,
    > {
        use prisena_format_plugin_host::WorkerConnectionError as E;
        // The actual original Open remains live for the 144/512 preparation
        // handshake. Worker structural debt itself is a distinct persistent
        // partition of the SAME existing aggregate, never this current's loan.
        self.bound_current().map_err(|_| E::FailedPrecondition)?;
        let now = prisena_format_plugin_host::diagnostic_monotonic_ns();
        if now == 0 || now >= self.operation.deadline_ns {
            return Err(E::ControlTimeout);
        }
        super::super::connection_control_worker::prepare(identity)
    }
    fn reserve_preparation(
        &self,
        request: bytes::native_funding::AllocationRequest<'_>,
    ) -> Result<bytes::native_funding::Charge, prisena_format_plugin_host::WorkerConnectionError>
    {
        use prisena_format_plugin_host::WorkerConnectionError as E;
        self.bound_current().map_err(|_| E::FailedPrecondition)?;
        let original = &self.metadata.original;
        original.checkpoint().map_err(|_| E::FailedPrecondition)?;
        let now = prisena_format_plugin_host::diagnostic_monotonic_ns();
        if now == 0 || now >= self.operation.deadline_ns {
            return Err(E::ControlTimeout);
        }
        // Independent compiled source-family/IPC census precedes every real
        // reservation/bridge constructor. Unknown Role/size/amount requests
        // cannot spend this actual original or become a fallback payer.
        if !prisena_format_plugin_host::WorkerConnection::matches_native_reader_preparation_request(
            request,
        ) {
            return Err(E::PermissionDenied);
        }
        let ipc = request.total_ipc_bytes().map_err(|_| E::InvalidRequest)?;
        let actual = request
            .actual
            .iter()
            .try_fold(0usize, |total, item| total.checked_add(item.layout.size()))
            .ok_or(E::CapacityExceeded)?;
        if actual == 0 || ipc > actual {
            return Err(E::InvalidRequest);
        }
        let control = actual
            .checked_sub(ipc)
            .and_then(|bytes| {
                bytes
                    .checked_add(crate::host::native_preparation_bridge::controller_layout().size())
            })
            .ok_or(E::CapacityExceeded)?;
        // These are two explicit dimensions of the SAME real initial Open.
        // No Source RootReservation, Q/WORK, another current, aggregate-only
        // bank or reconstructed Worker bootstrap pays these temporaries.
        let wire = original
            .reserve_ipc_owned(ipc)
            .map_err(|_| E::CapacityExceeded)?;
        let control = original
            .reserve_owned(control)
            .map_err(|_| E::CapacityExceeded)?;
        crate::host::native_preparation_bridge::from_prepaid(original, request, wire, control)
    }
}
// ACTUAL shared storage, not a replica of private Worker field offsets or a
// numerical price table. Worker owns these SAME contract types at its original
// source sites. Public Rustix/std/SHA controls use the locked actual same types.
// Byte buffers have explicit IPC capacities by their real use; a metadata FD
// header is metadata/live, not automatically network IPC. No kernel FD/backing
// price follows from the Rust OwnedFd storage slot.
fn worker_preaccount_layouts() -> [(Layout, usize); 18] {
    use prisena_format_plugin_contract::{
        reader_metadata_header::{HeaderPrefix, HeaderView},
        reader_preaccount::*,
    };
    use std::{io::IoSliceMut, os::fd::OwnedFd};
    [
        (
            Layout::new::<DescriptorReceiveState<OwnedFd>>(),
            Layout::new::<DescriptorFrameStorage>().size(),
        ),
        (
            Layout::new::<AncillaryStorage<{ rustix::cmsg_space!(ScmRights(4)) }>>(),
            Layout::new::<AncillaryStorage<{ rustix::cmsg_space!(ScmRights(4)) }>>().size(),
        ),
        (Layout::new::<HeaderStorage>(), 0),
        // Source syntax validation really encodes a full wire mirror, so this
        // copy is IPC144 even though it is not itself written to a socket.
        (
            Layout::new::<PregrantWireStorage>(),
            Layout::new::<PregrantWireStorage>().size(),
        ),
        (
            Layout::new::<ControlReadStorage>(),
            Layout::new::<ControlReadStorage>().size(),
        ),
        // These actual controllers borrow separately counted byte storage;
        // they contain control/iterator/FD slots, not another wire-byte copy.
        (
            Layout::new::<rustix::net::RecvAncillaryBuffer<'static>>(),
            0,
        ),
        (Layout::new::<[IoSliceMut<'static>; 1]>(), 0),
        (Layout::new::<rustix::net::RecvMsg>(), 0),
        (
            Layout::new::<rustix::net::RecvAncillaryMessage<'static>>(),
            0,
        ),
        // Original immutable fstat plus the second identity check overlap.
        (Layout::new::<[std::fs::Metadata; 2]>(), 0),
        (Layout::new::<HeaderSpec<'static>>(), 0),
        (Layout::new::<HeaderView<'static>>(), 0),
        (Layout::new::<HeaderPrefix>(), 0),
        (
            Layout::new::<prisena_format_plugin_contract::reader_pregrant::PregrantFrame>(),
            0,
        ),
        (Layout::new::<ReaderMetadataInfo<&'static str>>(), 0),
        (Layout::new::<sha2::Sha256>(), 0),
        (Layout::new::<[u8; 32]>(), 0),
        (Layout::new::<std::mem::ManuallyDrop<std::fs::File>>(), 0),
    ]
}
fn reserve_worker_preaccount(
    original: &OperationAccount,
) -> Result<[Permit; 2], SelectedHostError> {
    original
        .checkpoint()
        .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
    let (live, ipc) = worker_preaccount_layouts()
        .iter()
        .try_fold((0usize, 0usize), |(live, ipc), (layout, share)| {
            if *share > layout.size() {
                return None;
            }
            Some((live.checked_add(layout.size())?, ipc.checked_add(*share)?))
        })
        .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
    // Each concrete Permit's inline bookkeeping is included by the SAME
    // existing OperationAccount source; do not add another guessed controller.
    let wire = original
        .reserve_ipc_owned(ipc)
        .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
    let control = original
        .reserve_owned(
            live.checked_sub(ipc)
                .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?,
        )
        .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
    Ok([wire, control])
}

fn operation_header(operation: &OriginalMetadataOperation) -> OperationHeaderSpec<'_> {
    OperationHeaderSpec {
        window_id: &operation.window,
        operation_key: &operation.operation_key,
        operation: ReadingOperation::Open,
        operation_pregrant_nonce: operation.pregrant,
        absolute_deadline_ns: operation.deadline_ns,
        witness_predebited_bytes: operation.quote.witness_bytes as u64,
        import_control_predebited_bytes: operation.quote.open_control_bytes as u64,
        bootstrap_values_predebited_bytes: operation.quote.bootstrap_values_bytes as u64,
        bootstrap_ipc_predebited_bytes: operation.quote.bootstrap_ipc_bytes as u64,
        execution: operation.execution,
    }
}
impl NativeMetadataOwner {
    fn bind_worker(&mut self, worker: &Arc<WorkerConnection>) -> Result<(), SelectedHostError> {
        if self.worker.is_some()
            || !worker.is_live()
            || worker.process_epoch() != Some(self.source.metadata_header().worker_epoch)
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        self.worker = Some(Arc::downgrade(worker));
        self.bound_current()
    }
    fn bound_current(&self) -> Result<(), SelectedHostError> {
        if self.worker.is_none() {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        self.current()
    }
    fn current(&self) -> Result<(), SelectedHostError> {
        self.metadata
            .original
            .checkpoint()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        if let Some(worker) = &self.worker {
            let worker = worker
                .upgrade()
                .ok_or_else(|| funding_error(SelectedHostErrorCode::WorkerEpochFailed))?;
            if !worker.is_live()
                || worker.process_epoch() != Some(self.source.metadata_header().worker_epoch)
            {
                return Err(funding_error(SelectedHostErrorCode::WorkerEpochFailed));
            }
        }
        let now = prisena_format_plugin_host::hdfs_reader_startup::reader_monotonic_ns()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        if now >= self.operation.deadline_ns {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        Ok(())
    }
}

/// Held by the one registered native intention producer before any Job exists.
/// It contains no fabricated HostChannelJob or full Reader correlation.
pub(crate) struct NativeMetadataPreparation {
    funding: HdfsOpenFundingOwner,
    pub(super) import: NativeSourceImport,
    pub(super) owner: NativeMetadataOwner,
    pub(super) qualification: SelectedNativeStartupQualification,
    _transition: RootReservation,
}
impl NativeMetadataPreparation {
    pub(super) fn new(
        import: NativeSourceImport,
        metadata: HdfsOpenMetadataFrame,
        qualification: SelectedNativeStartupQualification,
        operation_key: String,
        control: RootReservation,
    ) -> Result<Self, SelectedHostError> {
        let funding = metadata._funding.clone();
        funding.current()?;
        let source = import.source();
        let canonical = source.metadata_header();
        let original = metadata.source_correlation();
        if canonical.source_reference != original.source_reference()
            || canonical.source_correlation_epoch != original.source_epoch()
            || canonical.connection_revision != original.connection_revision()
            || canonical.connection_id != original.connection_id()
            || canonical.credential_binding_id != original.credential_binding_id()
            || canonical.witness_fingerprint != metadata.fingerprint()
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        let account = funding.0.source_account();
        let identity = account
            .reserve_owned(
                std::mem::size_of::<OriginalMetadataOperation>()
                    .checked_add(funding.identity().window.len())
                    .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?,
            )
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        // Sample the native clock BEFORE Instant so translating the remaining
        // original deadline cannot extend it by the sampling interval.
        let now_ns = prisena_format_plugin_host::hdfs_reader_startup::reader_monotonic_ns()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        let remaining = import
            .original_deadline()
            .checked_duration_since(Instant::now())
            .and_then(|duration| u64::try_from(duration.as_nanos()).ok())
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?;
        let operation = OriginalMetadataOperation {
            window: copy_id(&funding.identity().window)?,
            operation_key,
            pregrant: source.pregrant_nonce(),
            deadline_ns: now_ns
                .checked_add(remaining)
                .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?,
            execution: qualification
                .metadata_execution()
                .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?,
            quote: import.quote(),
        };
        let expected = HeaderSpec {
            source: canonical,
            operation: operation_header(&operation),
        };
        let length = expected
            .encoded_header_len()
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        expected
            .whole_input_len(metadata.bytes().len())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let header = account
            .reserve_ipc_owned(length)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let [owner_layout, arc_layout] = native_reader_custody_layouts::<NativeMetadataOwner>()
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let custody = [owner_layout, arc_layout].map(|layout| account.reserve_owned(layout.size()));
        let [owner_payment, arc_payment] = custody;
        let custody = [
            owner_payment.map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?,
            arc_payment.map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?,
        ];
        let transition = account
            .reserve_owned(
                std::mem::size_of::<Self>().max(std::mem::size_of::<NativePreparedReaderJob>()),
            )
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let validation = account
            .reserve_owned(
                std::mem::size_of::<
                    [u8; prisena_format_plugin_contract::reader_metadata_header::MAX_HEADER_BYTES],
                >() + std::mem::size_of::<std::fs::Metadata>()
                    + std::mem::size_of::<HeaderSpec<'static>>()
                    + std::mem::size_of::<
                        prisena_format_plugin_contract::reader_metadata_header::HeaderView<'static>,
                    >(),
            )
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        // Before metadataOwner/FD handoff, debit the real first Open already
        // present here. No Source Root, reconstructed bootstrap, wire amount,
        // new current or connection-base allowance pays these temporary bytes.
        let worker_preaccount = reserve_worker_preaccount(funding.0.original_job())?;
        let event_scope =
            crate::host::native_job_event_bridge::prepare(funding.0.original_job(), &qualification)
                .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut encoded_header = Vec::new();
        encoded_header
            .try_reserve_exact(length)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        if encoded_header.capacity() != length {
            return Err(funding_error(SelectedHostErrorCode::CapacityExceeded));
        }
        encoded_header.resize(length, 0);
        expected
            .encode_header(&mut encoded_header, metadata.bytes().len())
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        let owner = NativeMetadataOwner {
            encoded_header,
            metadata: NativeMetadataData::from_frame(metadata),
            worker: None,
            source: source.clone(),
            operation,
            _header: header,
            _identity: identity,
            _custody: custody,
            _original_control: control,
            _seal: [const { None }; 8],
            _validation: validation,
            _worker_preaccount: worker_preaccount,
            event_scope: Some(event_scope),
            native_request_loan: None,
        };
        owner.current()?;
        Ok(Self {
            funding,
            import,
            owner,
            qualification,
            _transition: transition,
        })
    }
    /// Synchronous file work only. The registered original-paid intention
    /// runner calls this; no wrapper task, new runtime or authority is created.
    pub(crate) fn seal(
        mut self,
        store: &CaptureStore,
        context: &crate::connection_registry::hdfs_access::reader_runner::ReaderRunnerContext<'_>,
    ) -> Result<SealedNativeMetadata, SelectedHostError> {
        let check_runner = || {
            context
                .check_original(&self.owner.metadata.original)
                .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))
        };
        check_runner()?;
        self.funding.current()?;
        self.owner.current()?;
        let account = &self.owner.metadata.source_account;
        let mut payments = [const { None }; 8];
        for (slot, layout) in payments.iter_mut().zip(
            CaptureStore::metadata_seal_layouts()
                .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?,
        ) {
            *slot = Some(
                account
                    .reserve_owned(layout.size())
                    .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?,
            );
        }
        let descriptor = store
            .seal_metadata_segments(
                &[&self.owner.encoded_header, self.owner.metadata.bytes()],
                || {
                    check_runner()
                        .and_then(|()| self.funding.current())
                        .and_then(|()| self.owner.current())
                        .map_err(|_| {
                            crate::captured_copy::CaptureFailure::stopped(
                                crate::workspace_browser::contract::StopReason::Cancelled,
                            )
                        })
                },
            )
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        self.funding.current()?;
        self.owner.current()?;
        self.owner._seal = payments;
        Ok(SealedNativeMetadata {
            descriptor,
            preparation: self,
        })
    }
}
pub(crate) struct SealedNativeMetadata {
    // A refused owner closes the physical descriptor before custody/loans.
    pub(crate) descriptor: File,
    pub(super) preparation: NativeMetadataPreparation,
}
pub(super) struct UnusedPrepared(Option<PreparedHostJob>);
impl UnusedPrepared {
    pub(super) fn new(prepared: PreparedHostJob) -> Self {
        Self(Some(prepared))
    }
    pub(super) fn take(mut self) -> PreparedHostJob {
        self.0.take().expect("one native preparation")
    }
}
impl std::ops::Deref for UnusedPrepared {
    type Target = PreparedHostJob;
    fn deref(&self) -> &Self::Target {
        self.0.as_ref().expect("one native preparation")
    }
}
impl Drop for UnusedPrepared {
    fn drop(&mut self) {
        if let Some(prepared) = self.0.take() {
            let _ = prepared.retire_never_attempted();
        }
    }
}
impl SealedNativeMetadata {
    pub(super) fn request_correlation(&self) -> HdfsSourceCorrelation<'_> {
        identity::correlation(self.preparation.funding.identity())
    }
    /// Native preparation only. No descriptor or full grant DTO is placed on
    /// ordinary gRPC. Both original receivers are installed before this returns.
    pub(super) fn prepare(
        self,
        request: super::native_request::NativeOwnedHostJobRequest,
        policy: FrozenHostJobPolicy,
        connection: &Arc<WorkerConnection>,
        context: &crate::connection_registry::hdfs_access::reader_runner::ReaderRunnerContext<'_>,
    ) -> Result<NativePreparedReaderJob, SelectedHostError> {
        context
            .check_original(&self.preparation.owner.metadata.original)
            .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        self.preparation.funding.current()?;
        self.preparation.owner.current()?;
        let Self {
            descriptor,
            preparation,
        } = self;
        let NativeMetadataPreparation {
            funding,
            import,
            mut owner,
            qualification,
            _transition,
        } = preparation;
        // All fallible pre-call work runs while the caller wrapper still owns
        // request + invoice together. No early local owner can credit its loan.
        owner.bind_worker(connection)?;
        let deadline_ns = owner.operation.deadline_ns;
        let expected = qualification
            .native_open_expectation(&owner.operation.operation_key)
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        let (request, request_loan) = request.adopt(
            context,
            identity::correlation(funding.identity()),
            &owner.operation.window,
            &funding.identity().open,
            &owner.operation.operation_key,
        )?;
        // Same invoice, SAME one moved request. This call-scope alias guards
        // Host parameter-drop order on all early failures before custody birth.
        // It pays no cloned request or later response/output object.
        let call_guard = request_loan.clone();
        owner.native_request_loan = Some(request_loan);
        let prepared_result = connection
            .prepare_native_reader_job_with_policy(request, policy, descriptor, owner, &expected);
        // By return, failed call parameters are physically destroyed. On
        // success actual MetadataCustody still retains the same request loan.
        drop(call_guard);
        let prepared = UnusedPrepared::new(prepared_result.map_err(native_worker_error)?);
        let retirement_source =
            ReaderRetirementSource::from_prepared(&prepared).map_err(native_worker_error)?;
        let (source, retirement, reading, control) = import.into_parts();
        let transfer =
            SourceRetirementSink::install(retirement, control.retain(), &prepared, connection)
                .map_err(native_worker_error)?;
        funding.prepared(prepared.sequence(), connection)?;
        context
            .check_original(reading.preparation_account())
            .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        Ok(NativePreparedReaderJob {
            prepared: Some(prepared.take()),
            source,
            reading,
            control,
            transfer,
            retirement_source,
            qualification,
            funding,
            deadline_ns,
            _transition,
        })
    }
}
/// One actual preparation and all its original source/operation owners. Native
/// frontend handoff moves this once; it must not split off an unowned FD/Job.
pub(crate) struct NativePreparedReaderJob {
    pub(super) prepared: Option<PreparedHostJob>,
    pub(super) source: HdfsRetainedSourceOwner,
    pub(super) reading: ReadingOperationAccount,
    pub(super) control: SourceImportControl,
    pub(super) transfer: SourceTransferController,
    pub(super) retirement_source: ReaderRetirementSource,
    pub(super) qualification: SelectedNativeStartupQualification,
    pub(super) funding: HdfsOpenFundingOwner,
    pub(super) deadline_ns: u64,
    _transition: RootReservation,
}

/// A feature-only financial metadata owner. It owns an EXISTING genuine
/// OperationAccount/Permit and real header bytes, never an HDFS Source,
/// SelectedReadingProfile, ReaderAuthority, format allocation or Submit Job.
#[cfg(feature = "hdfs-reader-test-barriers")]
struct KnownStructMetadataOwner{
    encoded_header:Vec<u8>,file_bytes:u64,
    identity:prisena_format_plugin_host::NativeConnectionControlIdentity,
    ticket:[u8;32],deadline_ns:u64,
    original:OperationAccount,
    _original_control:Permit,
    _header:Permit,
    _custody:[Permit;2],
    _validation:[Permit;2],
    _prepared:Permit,
    _worker_preaccount:[Permit;2],
    // Exact same-original future Worker ownership already paid BEFORE144:
    // metadata/account, initial cancel, disjoint bootstrap IPC/non-IPC. Header
    // descriptions and the opaque quantity value are never payment themselves.
    requirements:prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements,
    _worker_financial:[Permit;4],
}
#[cfg(feature = "hdfs-reader-test-barriers")]
fn financial_header_reborrow<'a>(spec: &HeaderSpec<'a>) -> HeaderSpec<'a> {
    use prisena_format_plugin_contract::reader_metadata_header::SourceHeaderSpec;
    HeaderSpec {
        source: SourceHeaderSpec {
            source_reference: spec.source.source_reference,
            connection_revision: spec.source.connection_revision,
            connection_id: spec.source.connection_id,
            credential_binding_id: spec.source.credential_binding_id,
            worker_epoch: spec.source.worker_epoch,
            source_correlation_epoch: spec.source.source_correlation_epoch,
            source_readiness: spec.source.source_readiness,
            release_nonce: spec.source.release_nonce,
            initial_source_pregrant_nonce: spec.source.initial_source_pregrant_nonce,
            metadata_profile_digest: spec.source.metadata_profile_digest,
            witness_fingerprint: spec.source.witness_fingerprint,
            display_name: spec.source.display_name,
            display_path: spec.source.display_path,
        },
        operation: OperationHeaderSpec {
            window_id: spec.operation.window_id,
            operation_key: spec.operation.operation_key,
            operation: spec.operation.operation,
            operation_pregrant_nonce: spec.operation.operation_pregrant_nonce,
            absolute_deadline_ns: spec.operation.absolute_deadline_ns,
            witness_predebited_bytes: spec.operation.witness_predebited_bytes,
            import_control_predebited_bytes: spec.operation.import_control_predebited_bytes,
            bootstrap_values_predebited_bytes: spec.operation.bootstrap_values_predebited_bytes,
            bootstrap_ipc_predebited_bytes: spec.operation.bootstrap_ipc_predebited_bytes,
            execution: spec.operation.execution,
        },
    }
}
#[cfg(feature = "hdfs-reader-test-barriers")]
impl KnownStructMetadataOwner {
    fn current(
        &self,
        ticket: [u8; 32],
    ) -> Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        use prisena_format_plugin_host::WorkerConnectionError as E;
        self.original
            .checkpoint()
            .map_err(|_| E::FailedPrecondition)?;
        if !self._original_control.belongs_to(&self.original) || ticket != self.ticket {
            return Err(E::PermissionDenied);
        }
        let bootstrap = self.requirements.bootstrap();
        let non_ipc = bootstrap
            .live_bytes
            .checked_sub(bootstrap.ipc_bytes)
            .ok_or(E::InvalidRequest)?;
        let expected = [
            (self.requirements.metadata_control_bytes(), 0),
            (self.requirements.initial_control_bytes(), 0),
            (bootstrap.ipc_bytes, bootstrap.ipc_bytes),
            (non_ipc, 0),
        ];
        for (payment, (bytes, ipc)) in self._worker_financial.iter().zip(expected) {
            let claim = payment.claim();
            if !payment.belongs_to(&self.original)
                || claim.ipc_bytes != ipc
                || claim.bytes
                    != bytes
                        .checked_add(std::mem::size_of::<Permit>())
                        .ok_or(E::CapacityExceeded)?
            {
                return Err(E::PermissionDenied);
            }
        }
        let now = prisena_format_plugin_host::diagnostic_monotonic_ns();
        if now == 0 || now >= self.deadline_ns {
            return Err(E::ControlTimeout);
        }
        Ok(())
    }
}
#[cfg(feature = "hdfs-reader-test-barriers")]
impl NativeReaderMetadataOwner for KnownStructMetadataOwner {
    fn immutable_metadata_header_sha256(&self) -> Option<[u8; 32]> {
        use sha2::{Digest, Sha256};
        Some(Sha256::digest(&self.encoded_header).into())
    }
    fn known_structural_connection_identity(
        &self,
    ) -> Option<prisena_format_plugin_host::NativeConnectionControlIdentity> {
        Some(self.identity)
    }
    fn header(&self) -> HeaderSpec<'_> {
        // The complete actual source file/header was decoded and validated
        // before constructing this private immutable owned Vec. No mutable
        // view or unvalidated user bytes can reach this infallible trait view.
        let view =
            prisena_format_plugin_contract::reader_metadata_header::HeaderView::decode_header(
                &self.encoded_header,
                self.file_bytes,
            )
            .expect("private validated immutable financial header");
        financial_header_reborrow(view.spec())
    }
    fn check_pregrant_current(
        &self,
        ticket: [u8; 32],
    ) -> Result<(), prisena_format_plugin_host::WorkerConnectionError> {
        self.current(ticket)
    }
    fn pregrant_frame(
        &self,
        ticket: [u8; 32],
        dispatch_ordinal: u64,
    ) -> Option<prisena_format_plugin_contract::reader_pregrant::PregrantFrame> {
        use sha2::{Digest, Sha256};
        self.current(ticket).ok()?;
        if dispatch_ordinal == 0 {
            return None;
        }
        let expected = self.header();
        Some(
            prisena_format_plugin_contract::reader_pregrant::PregrantFrame {
                kind: prisena_format_plugin_contract::reader_pregrant::Kind::Metadata,
                ticket,
                operation_pregrant: expected.operation.operation_pregrant_nonce,
                header_sha256: Sha256::digest(&self.encoded_header).into(),
                whole_input_bytes: self.file_bytes,
                dispatch_ordinal,
            },
        )
    }
    fn connection_worker_lease(
        &self,
        identity: prisena_format_plugin_host::NativeConnectionControlIdentity,
    ) -> Result<
        Box<dyn prisena_format_plugin_host::NativeConnectionControlWorkerLease>,
        prisena_format_plugin_host::WorkerConnectionError,
    > {
        self.current(self.ticket)?;
        if identity != self.identity {
            return Err(prisena_format_plugin_host::WorkerConnectionError::PermissionDenied);
        }
        // The SAME real aggregate-only selector used by normal genuine Core
        // owners. The actual Host installer independently matches its retained
        // real private Host loan before exposing even a financial profile.
        super::super::connection_control_worker::prepare(identity)
    }
    fn reserve_preparation(
        &self,
        request: bytes::native_funding::AllocationRequest<'_>,
    ) -> Result<bytes::native_funding::Charge, prisena_format_plugin_host::WorkerConnectionError>
    {
        use prisena_format_plugin_host::WorkerConnectionError as E;
        self.current(self.ticket)?;
        if !prisena_format_plugin_host::WorkerConnection::matches_native_reader_preparation_request(
            request,
        ) {
            return Err(E::PermissionDenied);
        }
        let ipc = request.total_ipc_bytes().map_err(|_| E::InvalidRequest)?;
        let actual = request
            .actual
            .iter()
            .try_fold(0usize, |total, item| total.checked_add(item.layout.size()))
            .ok_or(E::CapacityExceeded)?;
        if actual == 0 || ipc > actual {
            return Err(E::InvalidRequest);
        }
        let control = actual
            .checked_sub(ipc)
            .and_then(|bytes| {
                bytes
                    .checked_add(crate::host::native_preparation_bridge::controller_layout().size())
            })
            .ok_or(E::CapacityExceeded)?;
        let wire = self
            .original
            .reserve_ipc_owned(ipc)
            .map_err(|_| E::CapacityExceeded)?;
        let control = self
            .original
            .reserve_owned(control)
            .map_err(|_| E::CapacityExceeded)?;
        crate::host::native_preparation_bridge::from_prepaid(&self.original, request, wire, control)
    }
}
#[cfg(feature = "hdfs-reader-test-barriers")]
impl crate::host::HostConnectionControlPayer {
    /// Consume the real original account/control Permit and already-owned
    /// read-only unnamed metadata File. This independent financial-only path
    /// constructs no Source, selected profile, Job, format payment or FD clone.
    pub fn prepare_known_structural_metadata_for_financial_test(
        &self,
        connection: &prisena_format_plugin_host::WorkerConnection,
        original: OperationAccount,
        original_control: Permit,
        descriptor: File,
        requirements:prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements,
    ) -> Result<
        prisena_format_plugin_host::PreparedKnownStructuralMetadata,
        prisena_format_plugin_host::WorkerConnectionError,
    > {
        use prisena_format_plugin_contract::{
            reader_metadata_header::{HeaderPrefix, HeaderView, MAX_HEADER_BYTES, PREFIX_BYTES},
            reader_open_requirements::KNOWN_STRUCTURAL_PREPARATION_OPERATION,
        };
        use prisena_format_plugin_host::{
            NativeConnectionControlFunding, WorkerConnectionError as E,
        };
        use std::os::unix::fs::FileExt;
        original.checkpoint().map_err(|_| E::FailedPrecondition)?;
        let identity = connection.native_connection_control_identity()?;
        if identity != self.connection_identity()
            || !original_control.belongs_to(&original)
            || !original
                .belongs_to_financial_test_aggregate(crate::hdfs_account::HdfsAggregate::global())
        {
            return Err(E::PermissionDenied);
        }
        // Actual caller/validation/source hash controls are genuinely paid
        // BEFORE fstat, fixed raw-header storage or any header materialization.
        // The original Permit implementation separately pays its own complete
        // inline bookkeeping; no RootReservation/fake-selected source is used.
        let validation_control = [
            Layout::new::<[std::fs::Metadata; 2]>(),
            Layout::new::<HeaderPrefix>(),
            Layout::new::<[HeaderView<'static>; 2]>(),
            Layout::new::<[HeaderSpec<'static>; 2]>(),
            Layout::new::<sha2::Sha256>(),
            Layout::new::<[u8; 32]>(),
            Layout::new::<prisena_format_plugin_contract::reader_pregrant::PregrantFrame>(),
        ]
        .iter()
        .try_fold(0usize, |total, layout| total.checked_add(layout.size()))
        .ok_or(E::CapacityExceeded)?;
        let validation = [
            original
                .reserve_ipc_owned(MAX_HEADER_BYTES)
                .map_err(|_| E::CapacityExceeded)?,
            original
                .reserve_owned(validation_control)
                .map_err(|_| E::CapacityExceeded)?,
        ];
        let metadata = descriptor.metadata().map_err(|_| E::InvalidRequest)?;
        let mut header = [0u8; MAX_HEADER_BYTES];
        descriptor
            .read_exact_at(&mut header[..PREFIX_BYTES], 0)
            .map_err(|_| E::InvalidRequest)?;
        let prefix = HeaderPrefix::decode(&header[..PREFIX_BYTES], metadata.len())
            .map_err(|_| E::InvalidRequest)?;
        descriptor
            .read_exact_at(
                &mut header[PREFIX_BYTES..prefix.header_bytes()],
                PREFIX_BYTES as u64,
            )
            .map_err(|_| E::InvalidRequest)?;
        let view = HeaderView::decode_header(&header[..prefix.header_bytes()], metadata.len())
            .map_err(|_| E::InvalidRequest)?;
        let expected = view.spec();
        let execution = expected.operation.execution;
        let bootstrap = requirements.bootstrap();
        if expected.operation.operation != ReadingOperation::FinancialPrepare
            || expected.operation.operation_key != KNOWN_STRUCTURAL_PREPARATION_OPERATION
            || expected.source.worker_epoch != connection.process_epoch().ok_or(E::WorkerLost)?
            || expected.source.metadata_profile_digest != requirements.digest()
            || execution.profile_digest != [0; 32]
            || [
                execution.planning_bytes,
                execution.working_bytes,
                execution.quarantine_bytes,
                execution.control_bytes,
                execution.control_ipc_bytes,
                execution.output_ipc_bytes,
            ] != [0; 6]
            || expected.operation.witness_predebited_bytes
                != requirements.metadata_control_bytes() as u64
            || expected.operation.import_control_predebited_bytes
                != requirements.initial_control_bytes() as u64
            || expected.operation.bootstrap_values_predebited_bytes != bootstrap.live_bytes as u64
            || expected.operation.bootstrap_ipc_predebited_bytes != bootstrap.ipc_bytes as u64
        {
            return Err(E::PermissionDenied);
        }
        // Sample native monotonic first: this bound can shorten but never
        // refresh/extend the existing real original's immutable deadline.
        let now = prisena_format_plugin_host::diagnostic_monotonic_ns();
        let remaining = original
            .deadline()
            .checked_duration_since(Instant::now())
            .and_then(|duration| u64::try_from(duration.as_nanos()).ok())
            .ok_or(E::ControlTimeout)?;
        let latest = now.checked_add(remaining).ok_or(E::CapacityExceeded)?;
        let deadline_ns = expected.operation.absolute_deadline_ns;
        if now == 0 || deadline_ns <= now || deadline_ns > latest {
            return Err(E::ControlTimeout);
        }
        let mut ticket = [0u8; 32];
        let hex = b"0123456789abcdef";
        for (index, byte) in expected.operation.operation_pregrant_nonce[..16]
            .iter()
            .enumerate()
        {
            ticket[index * 2] = hex[(byte >> 4) as usize];
            ticket[index * 2 + 1] = hex[(byte & 15) as usize];
        }
        let length = prefix.header_bytes();
        let header_loan = original
            .reserve_ipc_owned(length)
            .map_err(|_| E::CapacityExceeded)?;
        let bootstrap_non_ipc = bootstrap
            .live_bytes
            .checked_sub(bootstrap.ipc_bytes)
            .ok_or(E::InvalidRequest)?;
        // All four independent Worker obligations are genuinely prepaid by the
        // same existing operation before ANY owner/custody constructor or144.
        // reserve_* additionally charges each real inline Permit controller;
        // IPC is subtracted from live before the fourth loan, never counted twice.
        let worker_financial = [
            original
                .reserve_owned(requirements.metadata_control_bytes())
                .map_err(|_| E::CapacityExceeded)?,
            original
                .reserve_owned(requirements.initial_control_bytes())
                .map_err(|_| E::CapacityExceeded)?,
            original
                .reserve_ipc_owned(bootstrap.ipc_bytes)
                .map_err(|_| E::CapacityExceeded)?,
            original
                .reserve_owned(bootstrap_non_ipc)
                .map_err(|_| E::CapacityExceeded)?,
        ];
        let layouts = native_reader_custody_layouts::<KnownStructMetadataOwner>()
            .map_err(|_| E::CapacityExceeded)?;
        let custody = [
            original
                .reserve_owned(layouts[0].size())
                .map_err(|_| E::CapacityExceeded)?,
            original
                .reserve_owned(layouts[1].size())
                .map_err(|_| E::CapacityExceeded)?,
        ];
        let prepared = original
            .reserve_owned(
                prisena_format_plugin_host::known_structural_metadata_preparation_layout().size(),
            )
            .map_err(|_| E::CapacityExceeded)?;
        let worker_preaccount =
            reserve_worker_preaccount(&original).map_err(|_| E::CapacityExceeded)?;
        let mut encoded_header = Vec::new();
        encoded_header
            .try_reserve_exact(length)
            .map_err(|_| E::CapacityExceeded)?;
        if encoded_header.capacity() != length {
            return Err(E::CapacityExceeded);
        }
        encoded_header.extend_from_slice(&header[..length]);
        let owner = KnownStructMetadataOwner {
            encoded_header,
            file_bytes: metadata.len(),
            identity,
            ticket,
            deadline_ns,
            original,
            _original_control: original_control,
            _header: header_loan,
            _custody: custody,
            _validation: validation,
            _prepared: prepared,
            _worker_preaccount: worker_preaccount,
            requirements,
            _worker_financial: worker_financial,
        };
        owner.current(ticket)?;
        connection.prepare_known_structural_metadata(descriptor, owner, requirements)
    }
}

#[cfg(test)]
mod preaccount_original_tests {
    use super::*;
    #[test]
    fn actual_preaccount_permits_belong_to_same_existing_original_and_closed_refuses() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let original = HdfsAggregate::global()
            .begin_host_operation(Instant::now() + std::time::Duration::from_secs(10))
            .unwrap();
        let before = original.snapshot().live;
        let paid = reserve_worker_preaccount(&original).unwrap();
        assert!(paid.iter().all(|permit| permit.belongs_to(&original)));
        let requests = worker_preaccount_layouts();
        let ipc: usize = requests.iter().map(|(_, share)| share).sum();
        let live: usize = requests.iter().map(|(layout, _)| layout.size()).sum();
        assert_eq!(original.snapshot().live.ipc_bytes - before.ipc_bytes, ipc);
        assert_eq!(
            original.snapshot().live.bytes - before.bytes,
            live + 2 * std::mem::size_of::<Permit>()
        );
        // These are fixture original-account/actual-layout obligations only,
        // never a Worker profile/SourceSome or real native import qualification.
        drop(paid);
        assert_eq!(original.snapshot().live, before);
        original.close_admission();
        assert!(reserve_worker_preaccount(&original).is_err());
    }
}
