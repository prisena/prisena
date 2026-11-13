//! Metadata-only FD reading inside the original registered blocking Open.
//! No path is opened and no allocation, task, pool, source/readiness grant or
//! payment is created here. The actual Job owner supplies its already-paid
//! exact initialized extent and retains that payment through read and refusal.
//! Installation still requires the runtime's current Job/Source/epoch fence.
use std::fs::{File, Metadata};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::{FileExt, MetadataExt};

use prisena_format_plugin_contract::hdfs_source_metadata::{
    self, MAX_METADATA_BYTES, MetadataView,
};

pub(crate) mod ping_scope;
mod prejob;
pub(crate) use prejob::{NativeStoreError, PendingPredecodedOpens, PreparedOpen};

const READ_BYTES: usize = 64 * 1024;
pub(crate) fn known_structural_preparation_requirements()->Result<
prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements,crate::HdfsExecutionError>{
    use prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements;
    use sha2::{Digest, Sha256};
    let account = crate::hdfs_execution::HdfsExecutionOwner::fixed_control_layout()?;
    // Actual schema-bounded metadata text captures plus two cloned original
    // account identity strings. No format P/W/Q/output or semantic file limit.
    let metadata = account
        .size()
        .checked_add(4 * prisena_format_plugin_contract::MAX_ID_BYTES)
        .and_then(|n| {
            n.checked_add(prisena_format_plugin_contract::reader_metadata_header::MAX_HEADER_BYTES)
        })
        .ok_or(crate::HdfsExecutionError::Capacity)?;
    let initial = crate::hdfs_execution::InitialCancellationCustody::requested_bytes()?;
    let bootstrap = prejob::PendingPredecodedOpens::financial_bootstrap_requirements()?;
    let mut digest = Sha256::new();
    digest.update(b"prisena/known-structural-financial-preparation/v1");
    digest.update(prisena_format_plugin_contract::BUILD_ID.as_bytes());
    digest.update(std::env::consts::OS.as_bytes());
    digest.update(std::env::consts::ARCH.as_bytes());
    for n in [
        account.size(),
        account.align(),
        metadata,
        initial,
        bootstrap.live_bytes,
        bootstrap.ipc_bytes,
    ] {
        digest.update((n as u64).to_be_bytes());
    }
    // SAFETY: fixed named actual source types/limits above, no incoming money,
    // genericF/T/Role or Source/format capability is selected by these data.
    unsafe {
        KnownStructuralPreparationRequirements::from_source_compiled_parts(
            digest.finalize().into(),
            metadata,
            initial,
            bootstrap,
        )
    }
    .map_err(|_| crate::HdfsExecutionError::Capacity)
}

/// No String, Vec, tonic Status or serialized error exists before wallet
/// import. The fixed descriptor driver may reject/close using this typed cause;
/// it must not turn malformed pregrant input into an unfunded error payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NativePredecodeError {
    Descriptor,
    Header,
    Identity,
    Profile,
    Capacity,
    Accounting,
    Ended,
}
/// Bounded descriptive fields, not an admitted Source or original payment.
/// Runtime admission independently checks the actual native caller.
pub(crate) use prisena_format_plugin_contract::reader_preaccount::{
    MetadataText as SourceText, ReaderMetadataInfo as SourceInfo,
};

pub(crate) trait SourceInfoExt<T: SourceText> {
    fn string_bytes(&self) -> Result<usize, crate::HdfsExecutionError>;
    fn materialized_bytes(&self) -> Result<usize, crate::HdfsExecutionError>;
    fn materialize(&self) -> SourceInfo;
}
impl<T: SourceText> SourceInfoExt<T> for SourceInfo<T> {
    fn string_bytes(&self) -> Result<usize, crate::HdfsExecutionError> {
        [
            self.source_reference.backing_capacity(),
            self.connection_revision.backing_capacity(),
            self.connection_id.backing_capacity(),
            self.credential_binding_id.backing_capacity(),
            self.window.backing_capacity(),
            self.worker_epoch.backing_capacity(),
            self.display_name.backing_capacity(),
            self.display_path.backing_capacity(),
        ]
        .into_iter()
        .try_fold(0usize, usize::checked_add)
        .ok_or(crate::HdfsExecutionError::Capacity)
    }
    fn materialized_bytes(&self) -> Result<usize, crate::HdfsExecutionError> {
        self.string_bytes()?
            .checked_add(self.source_reference.as_ref().len())
            .and_then(|n| n.checked_add(self.connection_revision.as_ref().len()))
            .ok_or(crate::HdfsExecutionError::Capacity)
    }
    fn materialize(&self) -> SourceInfo {
        SourceInfo {
            source_reference: self.source_reference.as_ref().to_owned(),
            connection_revision: self.connection_revision.as_ref().to_owned(),
            connection_id: self.connection_id.as_ref().to_owned(),
            credential_binding_id: self.credential_binding_id.as_ref().to_owned(),
            source_correlation_epoch: self.source_correlation_epoch,
            window: self.window.as_ref().to_owned(),
            worker_epoch: self.worker_epoch.as_ref().to_owned(),
            metadata_bytes: self.metadata_bytes,
            witness_fingerprint: self.witness_fingerprint,
            source_readiness: self.source_readiness,
            release_nonce: self.release_nonce,
            initial_pregrant_nonce: self.initial_pregrant_nonce,
            pregrant_nonce: self.pregrant_nonce,
            operation_deadline_ns: self.operation_deadline_ns,
            metadata_profile_digest: self.metadata_profile_digest,
            witness_predebited_bytes: self.witness_predebited_bytes,
            open_control_predebited_bytes: self.open_control_predebited_bytes,
            bootstrap_values_predebited_bytes: self.bootstrap_values_predebited_bytes,
            bootstrap_ipc_predebited_bytes: self.bootstrap_ipc_predebited_bytes,
            display_name: self.display_name.as_ref().to_owned(),
            display_path: self.display_path.as_ref().to_owned(),
        }
    }
}

/// One claimed metadata descriptor and its bounded value plan. A rejected or
/// replaced plan closes the actual right; it cannot create a retry ticket.
pub(crate) struct Plan {
    pub(crate) info: SourceInfo,
    descriptor: Option<OwnedFd>,
    witness_offset: usize,
    pub(crate) info_payment: Option<crate::HdfsAllocationLoan>,
}
pub(crate) struct AdmittedPlan {
    pub(crate) plan: Plan,
    pub(crate) execution: crate::hdfs_execution::HdfsExecutionOwner,
    pub(crate) cancellation_control: Option<crate::hdfs_execution::InitialCancellationCustody>,
    pub(crate) native_events: Option<crate::source_metadata::prejob::NativeEventSeed>,
}
/// A compile-time function, independent of adapter calls and declaration maps.
/// Returning a profile is still closed behind the complete source/caller gates;
/// this function cannot create original payment or Source authority.
pub type NativePredecodeProfile = fn(&str) -> Option<crate::HdfsOpenResourceProfile>;
/// Compiled constructor selection, never received HTTP/wire metadata, quantity
/// inference or Source authority. Legacy/financial fixtures do not construct
/// the raw path's independent prior per-original body future.
#[derive(Clone, Copy)]
pub(crate) enum NativePredecodeSelection {
    Legacy(NativePredecodeProfile),
    RawReading(NativePredecodeProfile),
}
impl NativePredecodeSelection {
    pub(crate) fn resolver(self) -> NativePredecodeProfile {
        match self {
            Self::Legacy(resolve) | Self::RawReading(resolve) => resolve,
        }
    }
    pub(crate) fn is_raw_reading(self) -> bool {
        matches!(self, Self::RawReading(_))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PredecodedProfile {
    Reading(crate::HdfsOpenResourceProfile),
    KnownStructural(prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements),
}
#[derive(Clone, Copy)]
pub(crate) struct PredecodeProfiles {
    pub(crate) reading:Option<NativePredecodeProfile>,
    pub(crate) financial:Option<prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements>,
}

/// One actually claimed FD and SAME original account, created before control
/// decoding. It is move-only: authenticated Submit consumes this value rather
/// than importing a second original. No accepted Job or producer exists yet.
pub(crate) struct PredecodedPlan {
    admitted: AdmittedPlan,
    profile: PredecodedProfile,
    frame: prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
    operation: [u8; 128],
    operation_len: usize,
}
impl PredecodedPlan {
    pub(crate) fn original(&self) -> crate::HdfsExecutionHandle {
        self.admitted.execution.handle()
    }
    pub(crate) fn cancellation(&self) -> crate::retained_current::ProjectionCancellation {
        self.admitted.execution.prejob_cancellation()
    }
    pub(crate) fn native_cancellation(&self) -> Option<tokio_util::sync::NativeCancellationToken> {
        self.admitted.execution.native_cancellation()
    }
    pub(crate) fn quarantine(&mut self) {
        // Retain the SAME account, external native control custody and plain
        // dispatch claim. The original FD closes; no further read/bind escapes.
        self.admitted.plan.descriptor.take();
        self.admitted.execution.burn();
    }
    pub(crate) fn is_financial_only(&self) -> bool {
        matches!(self.profile, PredecodedProfile::KnownStructural(_))
    }
    pub(crate) fn frame(&self) -> &prisena_format_plugin_contract::reader_pregrant::PregrantFrame {
        &self.frame
    }
    /// Bind only the actual authenticated caller's independently held values.
    /// This compares the complete compiled profile, not wire amounts/echoes.
    pub(crate) fn bind(
        self,
        source: &str,
        window: &str,
        epoch: &str,
        operation: &str,
        profile: crate::HdfsOpenResourceProfile,
        actual_job: &str,
    ) -> Result<AdmittedPlan, NativePredecodeError> {
        let info = &self.admitted.info;
        if info.source_reference != source
            || info.window != window
            || info.worker_epoch != epoch
            || self.profile != PredecodedProfile::Reading(profile)
            || std::str::from_utf8(&self.operation[..self.operation_len])
                .map_err(|_| NativePredecodeError::Identity)?
                != operation
        {
            return Err(NativePredecodeError::Identity);
        }
        self.admitted
            .execution
            .bind_actual_job(actual_job)
            .map_err(|_| NativePredecodeError::Ended)?;
        Ok(self.admitted)
    }
}

impl std::ops::Deref for AdmittedPlan {
    type Target = Plan;
    fn deref(&self) -> &Plan {
        &self.plan
    }
}
/// This native claim validates only borrowed bytes on the actual original FD.
/// Its fixed stack/header overlap must already be in the original caller quote.
pub(crate) fn claimed_header<'a>(
    descriptor: &OwnedFd,
    storage: &'a mut [u8],
) -> Result<prisena_format_plugin_contract::reader_metadata_header::HeaderView<'a>, tonic::Status> {
    claimed_header_native(descriptor, storage)
        .map_err(|_| tonic::Status::invalid_argument("Reader metadata header is invalid"))
}
pub(crate) fn claimed_header_native<'a>(
    descriptor: &OwnedFd,
    storage: &'a mut [u8],
) -> Result<
    prisena_format_plugin_contract::reader_metadata_header::HeaderView<'a>,
    NativePredecodeError,
> {
    use prisena_format_plugin_contract::reader_metadata_header::{
        HeaderPrefix, HeaderView, PREFIX_BYTES,
    };
    let invalid = || NativePredecodeError::Header;
    let flags = unsafe { libc::fcntl(descriptor.as_raw_fd(), libc::F_GETFL) };
    // SAFETY: this immutable positional-read view borrows the live descriptor.
    // ManuallyDrop never closes it; OwnedFd remains its sole ownership handle.
    let fd = std::mem::ManuallyDrop::new(unsafe {
        <File as std::os::fd::FromRawFd>::from_raw_fd(descriptor.as_raw_fd())
    });
    let file: &File = &fd;
    let metadata = file
        .metadata()
        .map_err(|_| NativePredecodeError::Descriptor)?;
    if flags < 0
        || flags & libc::O_ACCMODE != libc::O_RDONLY
        || !metadata.is_file()
        || metadata.nlink() != 0
    {
        return Err(NativePredecodeError::Descriptor);
    }
    // Borrow the same FD for positional reads; never duplicate a kernel right.
    file.read_exact_at(storage.get_mut(..PREFIX_BYTES).ok_or_else(invalid)?, 0)
        .map_err(|_| invalid())?;
    let prefix =
        HeaderPrefix::decode(&storage[..PREFIX_BYTES], metadata.len()).map_err(|_| invalid())?;
    file.read_exact_at(
        storage
            .get_mut(PREFIX_BYTES..prefix.header_bytes())
            .ok_or_else(invalid)?,
        PREFIX_BYTES as u64,
    )
    .map_err(|_| invalid())?;
    if identity(
        &file
            .metadata()
            .map_err(|_| NativePredecodeError::Descriptor)?,
    ) != identity(&metadata)
    {
        return Err(invalid());
    }
    HeaderView::decode_header(&storage[..prefix.header_bytes()], metadata.len())
        .map_err(|_| invalid())
}
/// Independently retained actual native dispatch expectation. These borrowed
/// identities/profile originate in the authenticated runtime, not the FD's
/// own fields, and create no Source, payment or future published Job.
pub(crate) struct NativeMetadataImport<'a> {
    pub(crate) source_reference: &'a str,
    pub(crate) actual_window: &'a str,
    pub(crate) actual_worker_epoch: &'a str,
    pub(crate) actual_operation: &'a str,
    pub(crate) profile: crate::HdfsOpenResourceProfile,
    pub(crate) actual_job: &'a str,
    pub(crate) cancellation: tokio_util::sync::CancellationToken,
    pub(crate) shutdown: tokio_util::sync::CancellationToken,
}
impl Plan {
    #[cfg(test)]
    pub(crate) fn header_bytes(&self) -> usize {
        self.witness_offset
    }
    pub(crate) fn decode(
        descriptor: OwnedFd,
        expected: NativeMetadataImport<'_>,
    ) -> Result<AdmittedPlan, tonic::Status> {
        let NativeMetadataImport {
            source_reference,
            actual_window,
            actual_worker_epoch,
            actual_operation,
            profile,
            actual_job,
            cancellation,
            shutdown,
        } = expected;
        use prisena_format_plugin_contract::reader_metadata_header::{
            MAX_HEADER_BYTES, ReadingOperation,
        };
        let invalid =
            || tonic::Status::invalid_argument("Reader original metadata expectation is invalid");
        let mut header = [0; MAX_HEADER_BYTES];
        let view = claimed_header(&descriptor, &mut header)?;
        let spec = view.spec();
        if spec.source.source_reference != source_reference
            || spec.source.worker_epoch != actual_worker_epoch
            || spec.operation.window_id != actual_window
            || spec.operation.operation_key != actual_operation
            || spec.operation.operation != ReadingOperation::Open
            || spec.operation.execution.profile_digest != profile.execution_profile_digest
            || spec.operation.execution.planning_bytes != profile.planning_bytes as u64
            || spec.operation.execution.working_bytes != profile.working_bytes as u64
            || spec.operation.execution.quarantine_bytes != profile.quarantine_bytes as u64
            || spec.operation.execution.control_bytes != profile.control_bytes as u64
            || spec.operation.execution.control_ipc_bytes != profile.control_ipc_bytes as u64
            || spec.operation.execution.output_ipc_bytes != profile.output_ipc_bytes as u64
        {
            return Err(invalid());
        }
        Self::admit_header_native(
            descriptor,
            view,
            PredecodedProfile::Reading(profile),
            Some(actual_job),
            cancellation,
            shutdown,
        )
        .map_err(|_| {
            tonic::Status::invalid_argument("Reader original metadata expectation is invalid")
        })
    }
    fn admit_header_native(
        descriptor: OwnedFd,
        view: prisena_format_plugin_contract::reader_metadata_header::HeaderView<'_>,
        profile: PredecodedProfile,
        actual_job: Option<&str>,
        cancellation: tokio_util::sync::CancellationToken,
        shutdown: tokio_util::sync::CancellationToken,
    ) -> Result<AdmittedPlan, NativePredecodeError> {
        Self::admit_header_native_observing(
            descriptor,
            view,
            profile,
            actual_job,
            cancellation,
            shutdown,
            &mut |_| {},
        )
    }
    fn admit_header_native_observing(
        descriptor: OwnedFd,
        view: prisena_format_plugin_contract::reader_metadata_header::HeaderView<'_>,
        profile: PredecodedProfile,
        actual_job: Option<&str>,
        cancellation: tokio_util::sync::CancellationToken,
        shutdown: tokio_util::sync::CancellationToken,
        observer: &mut dyn FnMut(u64),
    ) -> Result<AdmittedPlan, NativePredecodeError> {
        let invalid = || NativePredecodeError::Accounting;
        let execution_error = |error| match error {
            crate::HdfsExecutionError::Capacity => NativePredecodeError::Capacity,
            crate::HdfsExecutionError::Authority | crate::HdfsExecutionError::Deadline => {
                NativePredecodeError::Ended
            }
            crate::HdfsExecutionError::Invariant => NativePredecodeError::Accounting,
        };
        let spec = view.spec();
        let info = SourceInfo {
            source_reference: spec.source.source_reference,
            connection_revision: spec.source.connection_revision,
            connection_id: spec.source.connection_id,
            credential_binding_id: spec.source.credential_binding_id,
            source_correlation_epoch: spec.source.source_correlation_epoch,
            window: spec.operation.window_id,
            worker_epoch: spec.source.worker_epoch,
            metadata_bytes: view.prefix().witness_bytes(),
            witness_fingerprint: spec.source.witness_fingerprint,
            source_readiness: spec.source.source_readiness,
            release_nonce: spec.source.release_nonce,
            initial_pregrant_nonce: spec.source.initial_source_pregrant_nonce,
            pregrant_nonce: spec.operation.operation_pregrant_nonce,
            operation_deadline_ns: spec.operation.absolute_deadline_ns,
            metadata_profile_digest: spec.source.metadata_profile_digest,
            witness_predebited_bytes: usize::try_from(spec.operation.witness_predebited_bytes)
                .map_err(|_| invalid())?,
            open_control_predebited_bytes: usize::try_from(
                spec.operation.import_control_predebited_bytes,
            )
            .map_err(|_| invalid())?,
            bootstrap_values_predebited_bytes: usize::try_from(
                spec.operation.bootstrap_values_predebited_bytes,
            )
            .map_err(|_| invalid())?,
            bootstrap_ipc_predebited_bytes: usize::try_from(
                spec.operation.bootstrap_ipc_predebited_bytes,
            )
            .map_err(|_| invalid())?,
            display_name: spec.source.display_name,
            display_path: spec.source.display_path,
        };
        // Ended input must still pass every independent original/profile/ID
        // bound first. Unknown identity/amounts cannot borrow the genuine Host
        // committed raw-processing custody merely by presenting an old deadline.
        match profile {
            PredecodedProfile::Reading(profile) => {
                crate::hdfs_execution::HdfsExecutionOwner::validate_prejob_original_open(
                    profile, &info,
                )
            }
            PredecodedProfile::KnownStructural(requirements) => {
                crate::hdfs_execution::HdfsExecutionOwner::validate_prejob_financial_original(
                    requirements,
                    &info,
                )
            }
        }
        .map_err(|error| match error {
            crate::HdfsExecutionError::Capacity => NativePredecodeError::Capacity,
            _ => NativePredecodeError::Identity,
        })?;
        // Fixed attribution observer only AFTER complete independent original
        // validation, BEFORE deadline/native account/Scope construction.
        observer(info.operation_deadline_ns);
        let (execution, cancellation_control) = if actual_job.is_none() {
            // Original financial import first, distinct native root from its
            // exact initial CONTROL before materialized witness/Job/IO escape.
            let (execution, control) = match profile {
                PredecodedProfile::Reading(profile) => {
                    crate::hdfs_execution::HdfsExecutionOwner::import_native_prejob_original(
                        profile,
                        &info,
                        cancellation,
                        shutdown,
                    )
                }
                PredecodedProfile::KnownStructural(requirements) => {
                    crate::hdfs_execution::HdfsExecutionOwner::import_native_prejob_financial(
                        requirements,
                        &info,
                        cancellation,
                        shutdown,
                    )
                }
            }
            .map_err(execution_error)?;
            (execution, Some(control))
        } else {
            let PredecodedProfile::Reading(profile) = profile else {
                return Err(NativePredecodeError::Identity);
            };
            (
                crate::hdfs_execution::HdfsExecutionOwner::import_prejob_original_open(
                    profile,
                    &info,
                    cancellation,
                    shutdown,
                )
                .map_err(execution_error)?,
                None,
            )
        };
        if let Some(actual_job) = actual_job {
            execution
                .bind_actual_job(actual_job)
                .map_err(|_| invalid())?;
        }
        let payment = execution
            .handle()
            .reserve_witness(
                std::alloc::Layout::array::<u8>(info.materialized_bytes().map_err(|_| invalid())?)
                    .map_err(|_| invalid())?,
            )
            .map_err(|_| invalid())?;
        let materialized = info.materialize();
        materialized.validate_capacities().map_err(|_| invalid())?;
        if materialized.materialized_bytes().map_err(|_| invalid())?
            > info.materialized_bytes().map_err(|_| invalid())?
        {
            return Err(invalid());
        }
        execution
            .handle()
            .record_metadata(view.prefix().header_bytes())
            .map_err(|_| invalid())?;
        Ok(AdmittedPlan {
            plan: Self {
                info: materialized,
                descriptor: Some(descriptor),
                witness_offset: view.prefix().header_bytes(),
                info_payment: Some(payment),
            },
            execution,
            cancellation_control,
            native_events: None,
        })
    }
    /// Before any HDFS control-buffer copy. The Host must already own the
    /// original header/scratch/controller/IO loan before sending this FD/frame.
    /// Actual transport/source admission remains independently closed.
    #[cfg(test)]
    pub(crate) fn predecode(
        descriptor: OwnedFd,
        frame: prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
        actual_epoch: &str,
        compiled: NativePredecodeProfile,
        cancellation: tokio_util::sync::CancellationToken,
        shutdown: tokio_util::sync::CancellationToken,
    ) -> Result<PredecodedPlan, NativePredecodeError> {
        Self::predecode_observing_original(
            descriptor,
            frame,
            actual_epoch,
            PredecodeProfiles {
                reading: Some(compiled),
                financial: None,
            },
            cancellation,
            shutdown,
            &mut |_| {},
        )
    }
    pub(crate) fn predecode_observing_original(
        descriptor: OwnedFd,
        frame: prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
        actual_epoch: &str,
        compiled: PredecodeProfiles,
        cancellation: tokio_util::sync::CancellationToken,
        shutdown: tokio_util::sync::CancellationToken,
        observer: &mut dyn FnMut(u64),
    ) -> Result<PredecodedPlan, NativePredecodeError> {
        use prisena_format_plugin_contract::{
            reader_metadata_header::ReadingOperation, reader_pregrant::Kind,
        };
        use sha2::{Digest, Sha256};
        let invalid = || NativePredecodeError::Identity;
        let mut syntax =
            prisena_format_plugin_contract::reader_preaccount::PregrantWireStorage::new();
        frame
            .encode(&mut syntax)
            .map_err(|_| NativePredecodeError::Header)?;
        if frame.kind != Kind::Metadata {
            return Err(invalid());
        }
        let mut header = prisena_format_plugin_contract::reader_preaccount::HeaderStorage::new();
        // End the unique read borrow before hashing the SAME initialized header.
        // The first view is temporary; rebuilding the borrowed view performs no
        // FD read, allocation or payload copy and observes identical stack bytes.
        let prefix = claimed_header_native(&descriptor, &mut header[..])?.prefix();
        let header_digest: [u8; 32] = Sha256::digest(&header[..prefix.header_bytes()]).into();
        let view =
            prisena_format_plugin_contract::reader_metadata_header::HeaderView::decode_header(
                &header[..prefix.header_bytes()],
                prefix.whole_input_bytes() as u64,
            )
            .map_err(|_| NativePredecodeError::Header)?;
        let spec = view.spec();
        let profile = if spec.operation.operation == ReadingOperation::FinancialPrepare {
            if spec.operation.operation_key!=prisena_format_plugin_contract::reader_open_requirements::KNOWN_STRUCTURAL_PREPARATION_OPERATION {
                return Err(invalid());
            }
            PredecodedProfile::KnownStructural(
                compiled.financial.ok_or(NativePredecodeError::Profile)?,
            )
        } else {
            if spec.operation.operation != ReadingOperation::Open {
                return Err(invalid());
            }
            PredecodedProfile::Reading(
                compiled
                    .reading
                    .and_then(|resolve| resolve(spec.operation.operation_key))
                    .ok_or(NativePredecodeError::Profile)?,
            )
        };
        if spec.source.worker_epoch != actual_epoch
            || spec.operation.operation_pregrant_nonce != frame.operation_pregrant
            || header_digest != frame.header_sha256
            || view.prefix().whole_input_bytes() as u64 != frame.whole_input_bytes
            || spec.operation.operation_key.len() > 128
        {
            return Err(invalid());
        }
        if let PredecodedProfile::Reading(profile) = profile
            && (spec.operation.execution.profile_digest != profile.execution_profile_digest
                || spec.operation.execution.planning_bytes != profile.planning_bytes as u64
                || spec.operation.execution.working_bytes != profile.working_bytes as u64
                || spec.operation.execution.quarantine_bytes != profile.quarantine_bytes as u64
                || spec.operation.execution.control_bytes != profile.control_bytes as u64
                || spec.operation.execution.control_ipc_bytes != profile.control_ipc_bytes as u64
                || spec.operation.execution.output_ipc_bytes != profile.output_ipc_bytes as u64)
        {
            return Err(invalid());
        }
        let mut operation = [0; 128];
        let operation_len = spec.operation.operation_key.len();
        operation[..operation_len].copy_from_slice(spec.operation.operation_key.as_bytes());
        let admitted = Self::admit_header_native_observing(
            descriptor,
            view,
            profile,
            None,
            cancellation,
            shutdown,
            observer,
        )?;
        Ok(PredecodedPlan {
            admitted,
            profile,
            frame,
            operation,
            operation_len,
        })
    }
    pub(crate) fn read_into<'a>(
        mut self,
        output: &'a mut [u8],
        control: &mut impl Control,
    ) -> Result<
        (
            SourceInfo,
            MetadataView<'a>,
            Option<crate::HdfsAllocationLoan>,
        ),
        Failure,
    > {
        let descriptor = self.descriptor.take().ok_or(Failure {
            cause: Cause::End,
            delivered: 0,
        })?;
        let witness = read_into_at(
            descriptor,
            self.witness_offset,
            self.info.metadata_bytes,
            &self.info.witness_fingerprint,
            output,
            control,
        )?;
        Ok((self.info, witness, self.info_payment))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Cause {
    Extent,
    Descriptor,
    Changed,
    Io,
    End,
    Control(ControlFailure),
    Metadata(hdfs_source_metadata::Error),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Failure {
    pub(crate) cause: Cause,
    /// Actual successful read bytes, including a subsequent refusal.
    pub(crate) delivered: usize,
}

/// The concrete original Open owner checks cancellation/deadline and records
/// delivered metadata IPC copies. This interface neither creates original
/// funding nor proves that the supplied output extent has been paid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ControlFailure {
    Canceled,
    Deadline,
    Authority,
    Accounting,
}
pub(crate) trait Control {
    fn checkpoint(&mut self) -> Result<(), ControlFailure>;
    fn record_delivered(&mut self, bytes: usize) -> Result<(), ControlFailure>;
}

fn identity(metadata: &Metadata) -> [u64; 7] {
    [
        metadata.dev(),
        metadata.ino(),
        metadata.len(),
        metadata.mtime() as u64,
        metadata.mtime_nsec() as u64,
        metadata.ctime() as u64,
        metadata.ctime_nsec() as u64,
    ]
}

/// Consume one claimed descriptor of the exact metadata extent. File bytes are
/// never treated as local Parquet data or as source authority. Even a matching
/// full witness must pass the original runtime's post-import current fence.
#[cfg(test)]
pub(crate) fn read_into<'a>(
    descriptor: OwnedFd,
    expected_bytes: usize,
    expected_fingerprint: &[u8; 32],
    output: &'a mut [u8],
    control: &mut impl Control,
) -> Result<MetadataView<'a>, Failure> {
    read_into_at(
        descriptor,
        0,
        expected_bytes,
        expected_fingerprint,
        output,
        control,
    )
}
fn read_into_at<'a>(
    descriptor: OwnedFd,
    offset: usize,
    expected_bytes: usize,
    expected_fingerprint: &[u8; 32],
    output: &'a mut [u8],
    control: &mut impl Control,
) -> Result<MetadataView<'a>, Failure> {
    let file = File::from(descriptor);
    let mut delivered = 0;
    let failure = |cause, delivered| Failure { cause, delivered };
    if expected_bytes == 0 || expected_bytes > MAX_METADATA_BYTES || output.len() != expected_bytes
    {
        return Err(failure(Cause::Extent, delivered));
    }
    control
        .checkpoint()
        .map_err(|cause| failure(Cause::Control(cause), delivered))?;
    // SAFETY: this reads status flags on the owned live descriptor only.
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 || flags & libc::O_ACCMODE != libc::O_RDONLY {
        return Err(failure(Cause::Descriptor, delivered));
    }
    let before = file
        .metadata()
        .map_err(|_| failure(Cause::Descriptor, delivered))?;
    if !before.is_file() || before.len() != (offset + expected_bytes) as u64 {
        return Err(failure(Cause::Descriptor, delivered));
    }
    let original = identity(&before);
    while delivered < expected_bytes {
        control
            .checkpoint()
            .map_err(|cause| failure(Cause::Control(cause), delivered))?;
        let end = delivered.saturating_add(READ_BYTES).min(expected_bytes);
        let read = file
            .read_at(&mut output[delivered..end], (offset + delivered) as u64)
            .map_err(|_| failure(Cause::Io, delivered))?;
        if read == 0 {
            return Err(failure(Cause::End, delivered));
        }
        delivered += read;
        // Count actual bytes before any later semantic/current check; a
        // recording failure cannot make those already-read bytes disappear.
        control
            .record_delivered(read)
            .map_err(|cause| failure(Cause::Control(cause), delivered))?;
    }
    control
        .checkpoint()
        .map_err(|cause| failure(Cause::Control(cause), delivered))?;
    let after = file
        .metadata()
        .map_err(|_| failure(Cause::Descriptor, delivered))?;
    if identity(&after) != original {
        return Err(failure(Cause::Changed, delivered));
    }
    MetadataView::decode(output, expected_fingerprint)
        .map_err(|error| failure(Cause::Metadata(error), delivered))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use hdfs_source_metadata::MetadataSpec;
    use prisena_format_plugin_contract::hdfs_reader_source::Block;
    use std::io::Write;

    struct Counter {
        delivered: usize,
        checkpoints: usize,
        cancel_at: Option<usize>,
    }
    impl Control for Counter {
        fn checkpoint(&mut self) -> Result<(), ControlFailure> {
            self.checkpoints += 1;
            if self.cancel_at == Some(self.checkpoints) {
                Err(ControlFailure::Canceled)
            } else {
                Ok(())
            }
        }
        fn record_delivered(&mut self, bytes: usize) -> Result<(), ControlFailure> {
            self.delivered += bytes;
            Ok(())
        }
    }
    fn control() -> Counter {
        Counter {
            delivered: 0,
            checkpoints: 0,
            cancel_at: None,
        }
    }
    fn frame() -> (Vec<u8>, [u8; 32]) {
        let blocks = [Block {
            pool: "BP-fixture",
            id: 1,
            generation: 2,
            offset: 0,
            length: 8,
        }];
        let spec = MetadataSpec {
            file_id: 7,
            length: 8,
            modified: 11,
            blocks: blocks.iter().copied(),
        };
        let mut bytes = vec![0; spec.encoded_len().unwrap()];
        spec.encode(&mut bytes).unwrap();
        (bytes, spec.fingerprint().unwrap())
    }
    fn fixture(bytes: &[u8]) -> (tempfile::NamedTempFile, OwnedFd) {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(bytes).unwrap();
        let read = File::open(file.path()).unwrap();
        (file, read.into())
    }
    #[test]
    fn owned_read_only_metadata_fd_reads_exact_full_witness_and_then_closes() {
        let (frame, digest) = frame();
        let (_fixture, fd) = fixture(&frame);
        let raw = fd.as_raw_fd();
        let mut output = vec![0; frame.len()];
        let mut counter = control();
        let witness = read_into(fd, frame.len(), &digest, &mut output, &mut counter).unwrap();
        assert_eq!(witness.file_id(), 7);
        assert_eq!(witness.length(), 8);
        assert_eq!(witness.block_count(), 1);
        assert_eq!(counter.delivered, frame.len());
        // SAFETY: read-only query; no new descriptor has been allocated since
        // the consumed metadata descriptor was closed.
        assert_eq!(unsafe { libc::fcntl(raw, libc::F_GETFD) }, -1);
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::EBADF)
        );
    }
    #[test]
    fn writable_or_wrong_extent_descriptor_refuses_before_payload_io() {
        let (frame, digest) = frame();
        let (mut fixture, fd) = fixture(&frame);
        drop(fd);
        let writable: OwnedFd = fixture.reopen().unwrap().into();
        let mut output = vec![0; frame.len()];
        let mut counter = control();
        assert_eq!(
            read_into(writable, frame.len(), &digest, &mut output, &mut counter)
                .err()
                .unwrap()
                .cause,
            Cause::Descriptor
        );
        assert_eq!(counter.delivered, 0);
        fixture.write_all(b"extra").unwrap();
        let readonly: OwnedFd = File::open(fixture.path()).unwrap().into();
        assert_eq!(
            read_into(readonly, frame.len(), &digest, &mut output, &mut counter)
                .err()
                .unwrap()
                .cause,
            Cause::Descriptor
        );
        assert_eq!(counter.delivered, 0);
    }
    #[test]
    fn matching_length_cannot_turn_an_unmatched_frame_into_the_retained_baseline() {
        let (mut frame, digest) = frame();
        *frame.last_mut().unwrap() ^= 1;
        let (_fixture, fd) = fixture(&frame);
        let mut output = vec![0; frame.len()];
        let mut counter = control();
        assert!(
            matches!(read_into(fd, frame.len(), &digest, &mut output, &mut counter),
            Err(Failure { cause: Cause::Metadata(_), delivered }) if delivered == frame.len())
        );
        assert_eq!(counter.delivered, frame.len());
    }
    #[test]
    fn original_cancellation_refuses_without_consuming_metadata_body() {
        let (frame, digest) = frame();
        let (_fixture, fd) = fixture(&frame);
        let mut output = vec![0; frame.len()];
        let mut counter = control();
        counter.cancel_at = Some(2);
        assert_eq!(
            read_into(fd, frame.len(), &digest, &mut output, &mut counter)
                .err()
                .unwrap(),
            Failure {
                cause: Cause::Control(ControlFailure::Canceled),
                delivered: 0
            }
        );
        assert_eq!(counter.delivered, 0);
    }
    // Actual header/plan coverage lives in the registered callback tests.
    #[test]
    fn claimed_header_rejects_named_or_legacy_witness_only_fd_without_constructing_source() {
        use prisena_format_plugin_contract::reader_metadata_header::MAX_HEADER_BYTES;
        let (frame, _) = frame();
        let (fixture, fd) = fixture(&frame);
        let mut header = [0; MAX_HEADER_BYTES];
        assert!(
            claimed_header(&fd, &mut header).is_err(),
            "a named file is never the sealed metadata input"
        );
        std::fs::remove_file(fixture.path()).unwrap();
        assert!(
            claimed_header(&fd, &mut header).is_err(),
            "legacy witness-only extent cannot masquerade as authoritative header"
        );
    }
    pub(crate) fn pregrant_fixture() -> (
        OwnedFd,
        prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
    ) {
        pregrant_fixture_with(None, None)
    }
    pub(crate) fn pregrant_fixture_with(
        deadline: Option<u64>,
        epoch: Option<&str>,
    ) -> (
        OwnedFd,
        prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
    ) {
        let mut info = crate::hdfs_execution::tests::info();
        if let Some(deadline) = deadline {
            info.operation_deadline_ns = deadline;
        }
        if let Some(epoch) = epoch {
            info.worker_epoch = epoch.to_owned();
        }
        pregrant_fixture_from_info(&info, *b"0123456789abcdef0123456789abcdef", 1)
    }
    pub(crate) fn pregrant_fixture_from_info(
        info: &SourceInfo,
        ticket: [u8; 32],
        ordinal: u64,
    ) -> (
        OwnedFd,
        prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
    ) {
        use prisena_format_plugin_contract::{
            reader_metadata_header::{
                ExecutionRequirements, HeaderSpec, OperationHeaderSpec, ReadingOperation,
                SourceHeaderSpec,
            },
            reader_pregrant::{Kind, PregrantFrame},
        };
        use sha2::{Digest, Sha256};
        let profile = crate::hdfs_execution::tests::profile();
        let (witness, fingerprint) = frame();
        let spec = HeaderSpec {
            source: SourceHeaderSpec {
                source_reference: &info.source_reference,
                connection_revision: &info.connection_revision,
                connection_id: &info.connection_id,
                credential_binding_id: &info.credential_binding_id,
                worker_epoch: &info.worker_epoch,
                source_correlation_epoch: info.source_correlation_epoch,
                source_readiness: info.source_readiness,
                release_nonce: info.release_nonce,
                initial_source_pregrant_nonce: info.initial_pregrant_nonce,
                metadata_profile_digest: info.metadata_profile_digest,
                witness_fingerprint: fingerprint,
                display_name: &info.display_name,
                display_path: &info.display_path,
            },
            operation: OperationHeaderSpec {
                window_id: &info.window,
                operation_key: "fixture.open",
                operation: ReadingOperation::Open,
                operation_pregrant_nonce: info.pregrant_nonce,
                absolute_deadline_ns: info.operation_deadline_ns,
                witness_predebited_bytes: info.witness_predebited_bytes as u64,
                import_control_predebited_bytes: info.open_control_predebited_bytes as u64,
                bootstrap_values_predebited_bytes: info.bootstrap_values_predebited_bytes as u64,
                bootstrap_ipc_predebited_bytes: info.bootstrap_ipc_predebited_bytes as u64,
                execution: ExecutionRequirements {
                    profile_digest: profile.execution_profile_digest,
                    planning_bytes: profile.planning_bytes as u64,
                    working_bytes: profile.working_bytes as u64,
                    quarantine_bytes: profile.quarantine_bytes as u64,
                    control_bytes: profile.control_bytes as u64,
                    control_ipc_bytes: profile.control_ipc_bytes as u64,
                    output_ipc_bytes: profile.output_ipc_bytes as u64,
                },
            },
        };
        let n = spec.encoded_header_len().unwrap();
        let mut bytes = vec![0; spec.whole_input_len(witness.len()).unwrap()];
        spec.encode_header(&mut bytes[..n], witness.len()).unwrap();
        bytes[n..].copy_from_slice(&witness);
        let frame = PregrantFrame {
            dispatch_ordinal: ordinal,
            kind: Kind::Metadata,
            ticket,
            operation_pregrant: info.pregrant_nonce,
            header_sha256: Sha256::digest(&bytes[..n]).into(),
            whole_input_bytes: bytes.len() as u64,
        };
        let (fixture, fd) = fixture(&bytes);
        std::fs::remove_file(fixture.path()).unwrap();
        (fd, frame)
    }
    pub(crate) fn compiled_predecode(operation: &str) -> Option<crate::HdfsOpenResourceProfile> {
        (operation == "fixture.open").then(crate::hdfs_execution::tests::profile)
    }
    #[test]
    fn native_predecode_uses_static_profile_before_job_and_consumes_same_original_on_bind() {
        use tokio_util::sync::CancellationToken;
        let (fd, frame) = pregrant_fixture();
        let info = crate::hdfs_execution::tests::info();
        let cancellation = CancellationToken::new();
        let plan = Plan::predecode(
            fd,
            frame,
            &info.worker_epoch,
            compiled_predecode,
            cancellation.clone(),
            CancellationToken::new(),
        )
        .unwrap();
        let actual_native_cancellation =
            plan.native_cancellation().expect("actual paid native root");
        let original = plan.original();
        let identity = original.original_identity();
        let bootstrap = original.bootstrap_scope().unwrap();
        let held = bootstrap
            .reserve(std::alloc::Layout::array::<u8>(256).unwrap(), 256)
            .unwrap();
        let admitted = plan
            .bind(
                &info.source_reference,
                &info.window,
                &info.worker_epoch,
                "fixture.open",
                crate::hdfs_execution::tests::profile(),
                "actual-job-1",
            )
            .unwrap();
        assert_eq!(admitted.execution.handle().original_identity(), identity);
        assert!(admitted.execution.bind_actual_job("second-job").is_err());
        assert_eq!(
            original.usage().bootstrap_values_bytes,
            info.bootstrap_values_predebited_bytes
        );
        drop(held);
        drop(bootstrap);
        assert_eq!(original.usage().bootstrap_values_bytes, 0);
        assert!(original.check_current().is_ok());
        actual_native_cancellation.cancel();
        assert!(
            !cancellation.is_cancelled(),
            "native Job cancellation does not touch unrelated/Worker token"
        );
        assert!(
            original.check_current().is_err(),
            "same paid native root reaches bound account"
        );
    }
    #[test]
    fn native_predecode_refuses_mismatched_static_profile_epoch_or_frame_before_account() {
        use tokio_util::sync::CancellationToken;
        let info = crate::hdfs_execution::tests::info();
        for case in 0..9 {
            let (fd, mut frame) = pregrant_fixture();
            match case {
                0 => frame.header_sha256[0] ^= 1,
                1 => frame.operation_pregrant[0] ^= 1,
                2 => frame.whole_input_bytes += 1,
                3 => frame.kind = prisena_format_plugin_contract::reader_pregrant::Kind::Ready,
                7 => frame.ticket[0] = b'G',
                8 => frame.header_sha256.fill(0),
                _ => (),
            }
            let compiled: NativePredecodeProfile = if case == 4 {
                |_: &str| None
            } else {
                compiled_predecode
            };
            let epoch = if case == 5 {
                "foreign-epoch"
            } else {
                &info.worker_epoch
            };
            let canceled = CancellationToken::new();
            if case == 6 {
                canceled.cancel();
            }
            assert!(
                Plan::predecode(
                    fd,
                    frame,
                    epoch,
                    compiled,
                    canceled,
                    CancellationToken::new()
                )
                .is_err(),
                "case {case}"
            );
        }
    }
    #[test]
    fn first_expired_full_header_refuses_without_account_token_scope_or_descriptor_owner() {
        use std::os::fd::AsRawFd;
        let info = crate::hdfs_execution::tests::info();
        let (fd, frame) = pregrant_fixture_with(Some(1), None);
        let raw = fd.as_raw_fd();
        let mut before = std::mem::MaybeUninit::<libc::stat>::uninit();
        assert_eq!(unsafe { libc::fstat(raw, before.as_mut_ptr()) }, 0);
        let before = unsafe { before.assume_init() };
        let constructions = crate::hdfs_execution::prejob_account_constructions_for_test();
        let worker = tokio_util::sync::CancellationToken::new();
        assert!(matches!(
            Plan::predecode(
                fd,
                frame,
                &info.worker_epoch,
                compiled_predecode,
                worker.clone(),
                worker.clone()
            ),
            Err(NativePredecodeError::Ended)
        ));
        assert_eq!(
            crate::hdfs_execution::prejob_account_constructions_for_test(),
            constructions
        );
        assert!(!worker.is_cancelled());
        let mut after = std::mem::MaybeUninit::<libc::stat>::uninit();
        if unsafe { libc::fstat(raw, after.as_mut_ptr()) } == 0 {
            let after = unsafe { after.assume_init() };
            assert!(
                (before.st_dev, before.st_ino) != (after.st_dev, after.st_ino),
                "the original descriptor must close; another test may reuse its numeric slot"
            );
        }
    }
    fn financial_fixture(deadline:Option<u64>)->(OwnedFd,prisena_format_plugin_contract::reader_pregrant::PregrantFrame,
    prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements){
        use prisena_format_plugin_contract::{
            reader_metadata_header::{
                ExecutionRequirements, HeaderSpec, OperationHeaderSpec, ReadingOperation,
                SourceHeaderSpec,
            },
            reader_pregrant::{Kind, PregrantFrame},
        };
        use sha2::{Digest, Sha256};
        let info = crate::hdfs_execution::tests::info();
        let requirements = super::known_structural_preparation_requirements().unwrap();
        let (witness, fingerprint) = frame();
        let spec=HeaderSpec{source:SourceHeaderSpec{source_reference:&info.source_reference,connection_revision:&info.connection_revision,
            connection_id:&info.connection_id,credential_binding_id:&info.credential_binding_id,worker_epoch:&info.worker_epoch,
            source_correlation_epoch:info.source_correlation_epoch,source_readiness:info.source_readiness,release_nonce:info.release_nonce,
            initial_source_pregrant_nonce:info.initial_pregrant_nonce,metadata_profile_digest:requirements.digest(),witness_fingerprint:fingerprint,
            display_name:&info.display_name,display_path:&info.display_path},
            operation:OperationHeaderSpec{window_id:&info.window,operation_key:prisena_format_plugin_contract::reader_open_requirements::KNOWN_STRUCTURAL_PREPARATION_OPERATION,
                operation:ReadingOperation::FinancialPrepare,operation_pregrant_nonce:info.pregrant_nonce,
                absolute_deadline_ns:deadline.unwrap_or(info.operation_deadline_ns),witness_predebited_bytes:requirements.metadata_control_bytes() as u64,
                import_control_predebited_bytes:requirements.initial_control_bytes() as u64,
                bootstrap_values_predebited_bytes:requirements.bootstrap().live_bytes as u64,bootstrap_ipc_predebited_bytes:requirements.bootstrap().ipc_bytes as u64,
                execution:ExecutionRequirements{profile_digest:[0;32],planning_bytes:0,working_bytes:0,quarantine_bytes:0,control_bytes:0,control_ipc_bytes:0,output_ipc_bytes:0}}};
        let header = spec.encoded_header_len().unwrap();
        let mut bytes = vec![0; spec.whole_input_len(witness.len()).unwrap()];
        spec.encode_header(&mut bytes[..header], witness.len())
            .unwrap();
        bytes[header..].copy_from_slice(&witness);
        let frame = PregrantFrame {
            kind: Kind::Metadata,
            dispatch_ordinal: 1,
            ticket: *b"0123456789abcdef0123456789abcdef",
            operation_pregrant: info.pregrant_nonce,
            header_sha256: Sha256::digest(&bytes[..header]).into(),
            whole_input_bytes: bytes.len() as u64,
        };
        let (fixture, fd) = fixture(&bytes);
        std::fs::remove_file(fixture.path()).unwrap();
        (fd, frame, requirements)
    }
    #[test]
    fn source_compiled_financial_mode_has_zero_format_rights_and_cannot_bind_submit() {
        let info = crate::hdfs_execution::tests::info();
        let (fd, frame, requirements) = financial_fixture(None);
        let plan = Plan::predecode_observing_original(
            fd,
            frame,
            &info.worker_epoch,
            PredecodeProfiles {
                reading: None,
                financial: Some(requirements),
            },
            tokio_util::sync::CancellationToken::new(),
            tokio_util::sync::CancellationToken::new(),
            &mut |_| {},
        )
        .unwrap();
        assert!(plan.is_financial_only());
        assert!(plan.original().profile().is_err());
        assert!(
            plan.admitted
                .execution
                .bind_actual_job("must-never-be-a-job")
                .is_err()
        );
        let mut registry = PendingPredecodedOpens::default();
        registry.insert(plan).unwrap();
        assert!(
            registry
                .claim_for_submit(std::str::from_utf8(&frame.ticket).unwrap())
                .is_err()
        );
        assert!(registry.contains_ticket(&frame.ticket));
    }
    #[test]
    fn source_compiled_financial_expired_still_validates_without_account_or_scope() {
        let info = crate::hdfs_execution::tests::info();
        let (fd, frame, requirements) = financial_fixture(Some(1));
        let before = crate::hdfs_execution::prejob_account_constructions_for_test();
        let mut observed = None;
        assert!(matches!(
            Plan::predecode_observing_original(
                fd,
                frame,
                &info.worker_epoch,
                PredecodeProfiles {
                    reading: None,
                    financial: Some(requirements)
                },
                tokio_util::sync::CancellationToken::new(),
                tokio_util::sync::CancellationToken::new(),
                &mut |deadline| observed = Some(deadline)
            ),
            Err(NativePredecodeError::Ended)
        ));
        assert_eq!(observed, Some(1));
        assert_eq!(
            crate::hdfs_execution::prejob_account_constructions_for_test(),
            before
        );
    }
}
