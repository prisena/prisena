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
    HdfsOpenDescription, HostJobRequest, NativeReaderMetadataOwner, ReaderRetirementSource,
    native_reader_custody_layouts,
};
use std::fs::File;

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

/// Actual buffers/identities die before their original reservations. Host's
/// consuming custody destroys its Box/Arc shells before this value and loans.
pub(super) struct NativeMetadataOwner {
    encoded_header: Vec<u8>,
    metadata: HdfsOpenMetadataFrame,
    source: HdfsRetainedSourceOwner,
    operation: OriginalMetadataOperation,
    _header: RootReservation,
    _identity: RootReservation,
    _custody: [RootReservation; 2],
    _original_control: RootReservation,
    _seal: [Option<RootReservation>; 8],
    _validation: RootReservation,
}
impl NativeReaderMetadataOwner for NativeMetadataOwner {
    fn header(&self) -> HeaderSpec<'_> {
        HeaderSpec {
            source: self.source.metadata_header(),
            operation: operation_header(&self.operation),
        }
    }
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
        execution: operation.execution,
    }
}
impl NativeMetadataOwner {
    fn current(&self) -> Result<(), SelectedHostError> {
        self.metadata._funding.current()?;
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
    pub(super) import: NativeSourceImport,
    pub(super) owner: NativeMetadataOwner,
    pub(super) qualification: SelectedNativeStartupQualification,
    description: super::source_import::NativeHdfsDescription,
    _transition: RootReservation,
}
impl NativeMetadataPreparation {
    pub(super) fn new(
        import: NativeSourceImport,
        metadata: HdfsOpenMetadataFrame,
        qualification: SelectedNativeStartupQualification,
        operation_key: String,
        description: super::source_import::NativeHdfsDescription,
        control: RootReservation,
    ) -> Result<Self, SelectedHostError> {
        let funding = &metadata._funding;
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
            metadata,
            source: source.clone(),
            operation,
            _header: header,
            _identity: identity,
            _custody: custody,
            _original_control: control,
            _seal: [const { None }; 8],
            _validation: validation,
        };
        owner.current()?;
        Ok(Self {
            import,
            owner,
            qualification,
            description,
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
                .check_original(self.owner.metadata._funding.0.original_job())
                .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))
        };
        check_runner()?;
        self.owner.current()?;
        let account = self.owner.metadata._funding.0.source_account();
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
                        .and_then(|()| self.owner.current())
                        .map_err(|_| {
                            crate::captured_copy::CaptureFailure::stopped(
                                crate::workspace_browser::contract::StopReason::Cancelled,
                            )
                        })
                },
            )
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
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
    pub(super) fn source_reference(&self) -> &str {
        self.preparation.owner.source.source_reference()
    }
    /// Native preparation only. No descriptor or full grant DTO is placed on
    /// ordinary gRPC. Both original receivers are installed before this returns.
    pub(crate) fn prepare(
        self,
        request: HostJobRequest,
        policy: FrozenHostJobPolicy,
        connection: &Arc<WorkerConnection>,
        context: &crate::connection_registry::hdfs_access::reader_runner::ReaderRunnerContext<'_>,
    ) -> Result<NativePreparedReaderJob, SelectedHostError> {
        context
            .check_original(self.preparation.owner.metadata._funding.0.original_job())
            .map_err(|_| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        self.preparation.owner.current()?;
        let Self {
            descriptor,
            preparation,
        } = self;
        let NativeMetadataPreparation {
            import,
            owner,
            qualification,
            description,
            _transition,
        } = preparation;
        let funding = owner.metadata._funding.clone();
        let deadline_ns = owner.operation.deadline_ns;
        let prepared = UnusedPrepared::new(connection.prepare_native_reader_job_with_policy(
            request,
            policy,
            descriptor,
            owner,
            &description.description,
        )?);
        let retirement_source = ReaderRetirementSource::from_prepared(&prepared)?;
        let (source, retirement, reading, control) = import.into_parts();
        let transfer =
            SourceRetirementSink::install(retirement, control.retain(), &prepared, connection)?;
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
            _description: description,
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
    _description: super::source_import::NativeHdfsDescription,
    _transition: RootReservation,
}
