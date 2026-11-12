//! The Window-scoped host: Host Session Handles, Worker Presentation
//! Bindings, bounded Session Presentation Records, Job routing, generation
//! publication and epoch-loss state. Concrete format behavior remains in
//! Worker adapters.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{self, File};
use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

mod connection_control_base;
mod connection_control_worker;
pub use connection_control_base::{HostConnectionControlLoan, HostConnectionControlPayer};
#[expect(
    clippy::large_enum_variant,
    reason = "Keep the complete original-paid native frame or owning refusal inline; boxing introduces an unreserved allocation during dispatch."
)]
pub enum NativeRetainedDispatchOutcome {
    Success(NativeRetainedFramedResponse),
    Failure(NativeRetainedOwnedError),
    Unsent(NativeErrorRefused),
    SilentUnsent,
}
impl NativeRetainedDispatchOutcome {
    fn from_error(mut value: NativeErrorRefused) -> Self {
        match value.try_encode() {
            Ok(v) => Self::Failure(v),
            Err(_) => Self::Unsent(value),
        }
    }
}
mod hdfs_open_funding;
pub(crate) use hdfs_open_funding::NativeJobEventControlsRetired;
#[cfg(test)]
pub(crate) use hdfs_open_funding::native_job_event_accounting_test_receipt;
#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
pub(crate) use hdfs_open_funding::selected_native_metadata_cleanup_layouts;
mod job_hold;
mod native_job_event_bridge;
mod native_preparation_bridge;
pub(crate) use native_job_event_bridge::NativeJobChannelControlsRetired;
#[cfg(test)]
pub(crate) use native_job_event_bridge::native_job_channel_accounting_test_receipt;
mod native_retained_error;
mod native_retained_response;
pub use native_retained_error::{
    NativeErrorRefused, NativeRetainedOwnedError, NativeRetainedUiError,
};
mod retained_current;
#[cfg(test)]
pub(crate) use hdfs_open_funding::NativeAckProbe;
#[cfg(target_os = "macos")]
pub use hdfs_open_funding::NativeHdfsInputFailure;
#[cfg(target_os = "macos")]
pub use hdfs_open_funding::NativeHdfsMetadataAcceptedJob;
#[cfg(target_os = "macos")]
pub use hdfs_open_funding::NativeHdfsMetadataInputHandoff;
#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
pub use hdfs_open_funding::NativeOutputObservation;
pub(crate) use hdfs_open_funding::NativeReaderIntentionCapture;
pub(crate) use hdfs_open_funding::{HdfsOpenFundingOwner, OriginalHdfsSourceCustody};
pub use hdfs_open_funding::{
    HdfsOpenMetadataFrame, HdfsSourceCorrelation, NativeHdfsMetadataDispatchSink,
    NativeHdfsMetadataTaskContext, PreparedBrowserHdfsSource, PreparedNativeHdfsSource,
};
#[cfg(target_os = "macos")]
pub use hdfs_open_funding::{NativeHdfsMetadataCloseOwner, NativeHdfsMetadataCloseSignal};
#[cfg(target_os = "macos")]
pub(crate) use hdfs_open_funding::{NativeReaderMetadataAcknowledged, NativeReaderMetadataHandoff};
pub(crate) use hdfs_open_funding::{
    selected_metadata_layouts, selected_native_reader_execution_layouts,
    selected_native_reader_startup_census,
};
use job_hold::HostJobHold;
pub use native_retained_response::{
    NativeFrameError, NativeFrameRefused, NativeRetainedFramedResponse,
};
pub use retained_current::native_result::NativeResultAction;
pub use retained_current::{
    NativeBorrowedResultUri, NativeRetainedControllerLoan, NativeRetainedRunnerPayment,
    PreparedRetainedProjectionIngress,
};
pub(crate) use retained_current::{
    NativeScopePhysicalRetired, verify_native_retained_future_source_parts,
};

use prisena_format_plugin_contract::grpc::{EVIDENCE_CHUNK_BYTES, valid_wire_id};
use prisena_format_plugin_contract::grpc_wire::{
    AckDisposition, ApplyAdmissionPolicyReply, CredentialAvailability, DelegatedOutputAuthority,
    EvidenceSegmentReference, GenerationOutputDisposition as WireGenerationOutputDisposition,
    JobFailure, JobReference, JobSnapshot, JobState, OwnerKind, OwnerReference, ResultDisposition,
    ResultReference, SupplyCredentialsRequest,
};
use prisena_format_plugin_contract::{
    GeneratedOutputV1, GenerationOutputDispositionV1, GenerationResultEnvelopeV1,
    InspectionTargetKindV1, InspectionTargetShapeV1, MAX_OPERATION_PRIVATE_PAYLOAD_BYTES,
    OperationClassV1, OperationDeclarationV1, QueryImplementationDeclarationV1, QueryRunTerminalV1,
    QuerySettingsSnapshotV1, QuerySourceBindingKindV1, WorkerJobSettingsV1,
    default_query_settings_v1, valid_generation_child_name_v1, valid_generation_relative_path_v1,
    validate_generation_result_envelope_v1, validate_query_run_envelope_v1,
    validate_worker_job_settings_v1, worker_policy_revision_v1,
};
use prisena_format_plugin_host::{
    FrozenHostJobPolicy, HostChannelJob, HostJobRequest, HostJobResult, PreparedHostJob,
    ValidatedOperationSelection, WorkerConnection, WorkerConnectionError, WorkerWireCounts,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::application_preferences::WorkerJobPolicyConstraint;
use crate::connection_registry::{AccessLease, SessionAccessIntent, SessionSourceAuthority};
use crate::source_authority::{
    DelegatedSource, LocalSourceSelection, RemoteSourceSelection, ResolvedCredential,
};
use crate::workspace_browser::application::captured_open::{
    self, CapturedOpenIntent, CapturedSession, OpenCopyService,
};
use crate::workspace_browser::application::{OpenCopyBindingProbe, OpenCopyEventSink, OpenCopyJob};
use crate::workspace_browser::contract::StopReason;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SelectedHostErrorCode {
    InvalidIdentity,
    InvalidCatalog,
    DuplicateWorker,
    DuplicateOperation,
    UnknownWorker,
    UnknownOperation,
    OwnerMismatch,
    InvalidAuthority,
    RequestConflict,
    ReferenceNotFound,
    InvalidState,
    PermissionDenied,
    PayloadTooLarge,
    CapacityExceeded,
    OperationInFlight,
    OperationCancelled,
    WorkerFailure,
    WorkerEpochFailed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectedHostError {
    pub code: SelectedHostErrorCode,
    pub subject: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_failure: Option<prisena_format_plugin_contract::OperationFailureV1>,
}

impl SelectedHostError {
    /// A fixed code and a sanitized subject.
    pub fn new(code: SelectedHostErrorCode, subject: &str) -> Self {
        Self {
            code,
            subject: safe_subject(subject),
            operation_failure: None,
        }
    }
}

impl From<prisena_format_plugin_host::RetainedProjectionError> for SelectedHostError {
    fn from(error: prisena_format_plugin_host::RetainedProjectionError) -> Self {
        match error {
            prisena_format_plugin_host::RetainedProjectionError::Transport(error) => error.into(),
            prisena_format_plugin_host::RetainedProjectionError::Operation(failure) => {
                let mut error = Self::new(SelectedHostErrorCode::InvalidState, "worker-state");
                error.operation_failure = Some(failure);
                error
            }
        }
    }
}

impl From<WorkerConnectionError> for SelectedHostError {
    fn from(error: WorkerConnectionError) -> Self {
        let resource_code = match error {
            WorkerConnectionError::QueryExecutionBudgetExceeded => {
                Some("queryExecutionBudgetExceeded")
            }
            WorkerConnectionError::QueryResourcePolicyDraining => {
                Some("queryResourcePolicyDraining")
            }
            WorkerConnectionError::QueryMemoryOvercommitted => Some("queryMemoryOvercommitted"),
            _ => None,
        };
        if let Some(code) = resource_code {
            let mut result = Self::new(
                SelectedHostErrorCode::CapacityExceeded,
                "query-resource-policy",
            );
            result.operation_failure = Some(prisena_format_plugin_contract::OperationFailureV1 {
                code: code.into(),
                subject: "query-resource-policy".into(),
                diagnostic: None,
                detail_omitted: false,
            });
            return result;
        }
        let (code, subject) = match error {
            WorkerConnectionError::FileReadLease(kind) => {
                let mut result = Self::new(SelectedHostErrorCode::InvalidAuthority, "source");
                let code = match kind {
                    prisena_format_plugin_host::FileReadLeaseErrorKind::SourceChanged => {
                        "sourceChanged"
                    }
                    prisena_format_plugin_host::FileReadLeaseErrorKind::DeadlineExceeded => {
                        "openDeadlineExceeded"
                    }
                    _ => kind.code(),
                };
                result.operation_failure =
                    Some(prisena_format_plugin_contract::OperationFailureV1 {
                        code: code.into(),
                        subject: "source".into(),
                        diagnostic: None,
                        detail_omitted: false,
                    });
                return result;
            }
            WorkerConnectionError::InvalidConfiguration
            | WorkerConnectionError::InvalidRequest
            | WorkerConnectionError::HandshakeMismatch => {
                (SelectedHostErrorCode::InvalidIdentity, "worker-request")
            }
            WorkerConnectionError::Conflict => {
                (SelectedHostErrorCode::RequestConflict, "job-conflict")
            }
            WorkerConnectionError::NotFound => {
                (SelectedHostErrorCode::ReferenceNotFound, "worker-reference")
            }
            WorkerConnectionError::FailedPrecondition => {
                (SelectedHostErrorCode::InvalidState, "worker-state")
            }
            WorkerConnectionError::PermissionDenied => {
                (SelectedHostErrorCode::PermissionDenied, "worker-owner")
            }
            WorkerConnectionError::CapacityExceeded
            | WorkerConnectionError::QueryExecutionBudgetExceeded
            | WorkerConnectionError::QueryResourcePolicyDraining
            | WorkerConnectionError::QueryMemoryOvercommitted => {
                (SelectedHostErrorCode::CapacityExceeded, "worker-capacity")
            }
            WorkerConnectionError::RequestTooLarge => {
                (SelectedHostErrorCode::PayloadTooLarge, "job-request")
            }
            WorkerConnectionError::ControlTimeout | WorkerConnectionError::TransferTimeout => {
                (SelectedHostErrorCode::OperationInFlight, "worker-deadline")
            }
            WorkerConnectionError::HandshakeTimeout
            | WorkerConnectionError::ProtocolFailure
            | WorkerConnectionError::WorkerLost => {
                (SelectedHostErrorCode::WorkerEpochFailed, "worker-epoch")
            }
        };
        Self::new(code, subject)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PrivateFormatPayload(Vec<u8>);

impl PrivateFormatPayload {
    pub fn new(bytes: Vec<u8>) -> Result<Self, SelectedHostError> {
        if bytes.len() > MAX_OPERATION_PRIVATE_PAYLOAD_BYTES as usize {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::PayloadTooLarge,
                "private-payload",
            ))
        } else {
            Ok(Self(bytes))
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SessionReferenceKind {
    File,
    Run,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SessionPresentationState {
    Live,
    Lost,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostSessionAttachment {
    #[schemars(regex = "crate::host_api::HOST_ID_PATTERN")]
    pub session_handle: String,
    pub worker: WorkerPresentationBinding,
    #[schemars(regex = "crate::host_api::HOST_ID_PATTERN")]
    pub source_reference: String,
    pub source_access: HostSessionSourceAccess,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HostCopyProtocol {
    Sftp,
    Ftps,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HostCopyLengthBasis {
    Exact,
    StreamEnd,
}

/// Session facts, independent of the current Root or credential availability.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum HostSessionSourceAccess {
    Direct,
    #[serde(rename_all = "camelCase")]
    CapturedCopy {
        protocol: HostCopyProtocol,
        #[schemars(range(
            max = "crate::workspace_browser::policy::captured_copy::MAX_COPY_BYTES"
        ))]
        size_bytes: u64,
        #[schemars(regex = "COPY_REVISION_PATTERN", length(min = 71, max = 71))]
        content_revision: String,
        length_basis: HostCopyLengthBasis,
    },
}

const COPY_REVISION_PATTERN: &str = "^sha256:[0-9a-f]{64}$";

/// A copy Opening has consent/profile facts, not the as-yet uncaptured bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum HostOpeningSourceAccess {
    Direct,
    #[serde(rename_all = "camelCase")]
    CapturedCopy {
        protocol: HostCopyProtocol,
        #[schemars(range(
            min = 1,
            max = "crate::workspace_browser::policy::captured_copy::MAX_COPY_BYTES"
        ))]
        limit_bytes: u64,
    },
}

/// Native accept/reopen result: an actual new Opening or an existing Session.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum SourceAcceptance {
    #[serde(rename_all = "camelCase")]
    Opening {
        #[schemars(regex = "crate::host_api::HOST_ID_PATTERN")]
        source_reference: String,
        #[schemars(regex = "crate::host_api::WIRE_ID_PATTERN")]
        open_request_id: String,
        source_access: HostOpeningSourceAccess,
    },
    #[serde(rename_all = "camelCase")]
    FocusSession { attachment: HostSessionAttachment },
}

impl SourceAcceptance {
    pub fn direct(reference: String, open_request_id: String) -> Self {
        Self::Opening {
            source_reference: reference,
            open_request_id,
            source_access: HostOpeningSourceAccess::Direct,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionPresentationRecord {
    pub attachment: HostSessionAttachment,
    pub state: SessionPresentationState,
    pub file_references: u32,
    pub run_references: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormatResultReceipt {
    pub disposition: AckDisposition,
    pub attachment: Option<HostSessionAttachment>,
    pub published_generation: Option<PublishedGenerationBinding>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum FormatJobTarget {
    #[serde(rename_all = "camelCase")]
    Opening {
        #[schemars(regex = "crate::host_api::WIRE_ID_PATTERN")]
        open_request_id: String,
    },
    #[serde(rename_all = "camelCase")]
    Session {
        #[schemars(regex = "crate::host_api::HOST_ID_PATTERN")]
        session_handle: String,
    },
    #[serde(rename_all = "camelCase")]
    Generation {
        #[schemars(regex = "crate::host_api::WIRE_ID_PATTERN")]
        generation_id: String,
    },
}

#[derive(Clone)]
pub struct PendingCredentialResolution {
    job_id: String,
    worker_job_id: String,
    readiness_nonce: String,
    source_reference: String,
    connection_revision: String,
    intent: SessionAccessIntent,
    route: RoutedOperation,
}

impl PendingCredentialResolution {
    pub fn intent(&self) -> SessionAccessIntent {
        self.intent.clone()
    }

    /// The Worker's readiness attempt this request answers: a Job asks once
    /// per attempt, and the Workbench hands each attempt out once.
    pub fn readiness_nonce(&self) -> &str {
        &self.readiness_nonce
    }
}

impl std::fmt::Debug for PendingCredentialResolution {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("PendingCredentialResolution([REDACTED])")
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WorkbenchOwnershipSnapshot {
    pub prepared_submissions: usize,
    pub jobs: usize,
    pub sessions: usize,
    /// Encoded payload bytes cached for results not yet settled. These do
    /// not measure transient call-stack copies, JS heap or process RSS.
    pub fetched_result_count: usize,
    pub fetched_result_bytes: u64,
    pub settlement_receipts: usize,
    pub settlement_metadata_bytes: usize,
    pub closed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormatOperationDescriptor {
    pub worker_group_id: String,
    pub function_id: String,
    pub class: OperationClassV1,
}

/// Safe presentation correlation for one exact admitted Worker epoch.
///
/// These references can be shown to the renderer, but they are not routing
/// authority. Native dispatch still resolves a Window-owned Host Session
/// Handle and its private Worker Session identity.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerPresentationBinding {
    #[schemars(regex = "crate::host_api::HOST_REFERENCE_PATTERN")]
    pub worker_group_id: String,
    #[schemars(regex = "crate::host_api::HOST_REFERENCE_PATTERN")]
    pub entry_reference: String,
    #[schemars(regex = "crate::host_api::HOST_REFERENCE_PATTERN")]
    pub epoch_reference: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GenerationDirectorySelection {
    #[schemars(regex = "crate::host_api::JOB_TEXT_PATTERN", length(max = 256))]
    pub directory_id: String,
    #[schemars(regex = "crate::host_api::JOB_TEXT_PATTERN", length(max = 4096))]
    pub display_path: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum SelectedGenerationDestination {
    #[serde(rename_all = "camelCase")]
    Workspace { root_id: String },
    #[serde(rename_all = "camelCase")]
    Selected { directory_id: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishedGeneratedOutput {
    #[schemars(regex = "crate::host_api::HOST_ID_PATTERN")]
    pub output_reference: String,
    #[schemars(
        regex = "crate::host_api::JOB_TEXT_PATTERN",
        length(max = "crate::host_api::MAX_JOB_TEXT_CHARS")
    )]
    pub table: String,
    #[schemars(
        regex = "crate::host_api::JOB_TEXT_PATTERN",
        length(max = "crate::host_api::MAX_JOB_TEXT_CHARS")
    )]
    pub format: String,
    pub target_kind: InspectionTargetKindV1,
    pub row_count: u64,
    pub byte_count: u64,
    #[schemars(
        regex = "crate::host_api::JOB_TEXT_PATTERN",
        length(max = "crate::host_api::MAX_OUTPUT_PATH_CHARS")
    )]
    pub relative_display_path: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishedGenerationBinding {
    #[schemars(regex = "crate::host_api::WIRE_ID_PATTERN")]
    pub generation_id: String,
    #[schemars(regex = "crate::host_api::HOST_ID_PATTERN")]
    pub job_id: String,
    #[schemars(
        regex = "crate::host_api::JOB_TEXT_PATTERN",
        length(max = "crate::host_api::MAX_JOB_TEXT_CHARS")
    )]
    pub directory_name: String,
    pub worker: WorkerPresentationBinding,
    pub total_rows: u64,
    pub total_bytes: u64,
    #[schemars(length(min = 1, max = "crate::host_api::MAX_PUBLISHED_OUTPUTS"))]
    pub outputs: Vec<PublishedGeneratedOutput>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedPublishedOutput {
    pub target_kind: InspectionTargetKindV1,
    pub target_shape: InspectionTargetShapeV1,
    pub path: PathBuf,
    pub output_root: PathBuf,
}

#[derive(Clone)]
struct RoutedOperation {
    worker: WorkerPresentationBinding,
    declaration: OperationDeclarationV1,
    connection: Arc<WorkerConnection>,
}

fn same_worker_epoch(left: &RoutedOperation, right: &RoutedOperation) -> bool {
    left.worker == right.worker && Arc::ptr_eq(&left.connection, &right.connection)
}

struct WorkerRegistryState {
    workers: BTreeMap<String, RegisteredWorker>,
    operations: BTreeMap<(String, String), RoutedOperation>,
    policy_revision: u64,
    policy_settings: WorkerJobSettingsV1,
    applied_policy_revision: Option<u64>,
    policy_constraint: Option<WorkerJobPolicyConstraint>,
}

struct RegisteredWorker {
    binding: WorkerPresentationBinding,
    connection: Arc<WorkerConnection>,
    applied_policy_revision: Option<u64>,
    policy_constraint: Option<WorkerJobPolicyConstraint>,
    query_resources: Option<prisena_format_plugin_contract::QueryResourceStatusV1>,
}

impl Default for WorkerRegistryState {
    fn default() -> Self {
        Self {
            workers: BTreeMap::new(),
            operations: BTreeMap::new(),
            policy_revision: 0,
            policy_settings: WorkerJobSettingsV1::default(),
            applied_policy_revision: None,
            policy_constraint: Some(WorkerJobPolicyConstraint::WorkerUnavailable),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorkerPolicyStatus {
    pub committed_revision: u64,
    pub applied_revision: Option<u64>,
    pub constraint: Option<WorkerJobPolicyConstraint>,
}

#[derive(Default)]
pub struct FormatWorkerRegistry {
    state: Mutex<WorkerRegistryState>,
}

impl FormatWorkerRegistry {
    pub fn register_connection(
        &self,
        worker_group_id: String,
        entry_reference: String,
        epoch_reference: String,
        connection: Arc<WorkerConnection>,
    ) -> Result<(), SelectedHostError> {
        if !valid_id(&worker_group_id)
            || !valid_worker_reference(&entry_reference)
            || !valid_worker_reference(&epoch_reference)
            || !connection.is_live()
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "worker-group",
            ));
        }
        let binding = WorkerPresentationBinding {
            worker_group_id,
            entry_reference,
            epoch_reference,
        };
        let handshake_connection = Arc::clone(&connection);
        self.register_with_policy_acknowledgement(binding, connection, |revision, settings| {
            handshake_connection.apply_worker_job_settings(revision, settings)
        })
    }

    fn register_with_policy_acknowledgement(
        &self,
        binding: WorkerPresentationBinding,
        connection: Arc<WorkerConnection>,
        acknowledge: impl Fn(
            u64,
            WorkerJobSettingsV1,
        ) -> Result<ApplyAdmissionPolicyReply, WorkerConnectionError>,
    ) -> Result<(), SelectedHostError> {
        let worker_group_id = binding.worker_group_id.clone();
        let declarations = connection
            .operation_declarations()
            .cloned()
            .collect::<Vec<_>>();
        if declarations.is_empty() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidCatalog,
                "worker-catalog",
            ));
        }
        // Never hold the application registry while awaiting a plugin's RPC.
        // A new epoch must acknowledge the latest committed policy before it
        // becomes routable; concurrent changes restart only this handshake.
        let (mut state, query_resources) = loop {
            let state = lock(&self.state)?;
            if let Some(existing) = state.workers.get(&worker_group_id) {
                if Arc::ptr_eq(&existing.connection, &connection) {
                    return if existing.binding == binding {
                        Ok(())
                    } else {
                        Err(SelectedHostError::new(
                            SelectedHostErrorCode::RequestConflict,
                            "worker-epoch-binding",
                        ))
                    };
                }
                if existing.connection.is_live() {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::DuplicateWorker,
                        "worker-group",
                    ));
                }
            }
            let revision = state.policy_revision;
            let settings = state.policy_settings;
            drop(state);
            let acknowledgement = acknowledge(revision, settings);
            let state = lock(&self.state)?;
            // A concurrent registration can already have acknowledged a newer
            // revision. Do not report that obsolete RPC's rejection as failure
            // of this accepted operation; recheck the current binding instead.
            if state.policy_revision != revision || state.policy_settings != settings {
                if connection.is_live() {
                    continue;
                }
                return Err(acknowledgement
                    .err()
                    .unwrap_or(WorkerConnectionError::WorkerLost)
                    .into());
            }
            let reply = acknowledgement.map_err(SelectedHostError::from)?;
            let query_resources = reply
                .resources
                .and_then(|report| report.query_resources)
                .map(Into::into);
            if !connection.is_live() {
                return Err(WorkerConnectionError::WorkerLost.into());
            }
            break (state, query_resources);
        };
        if let Some(existing) = state.workers.get(&worker_group_id) {
            if Arc::ptr_eq(&existing.connection, &connection) {
                return if existing.binding == binding {
                    Ok(())
                } else {
                    Err(SelectedHostError::new(
                        SelectedHostErrorCode::RequestConflict,
                        "worker-epoch-binding",
                    ))
                };
            }
            if existing.connection.is_live() {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::DuplicateWorker,
                    "worker-group",
                ));
            }
            state.workers.remove(&worker_group_id);
            state
                .operations
                .retain(|_, route| route.worker.worker_group_id != worker_group_id);
        }
        if !state.workers.contains_key(&worker_group_id)
            && state.workers.len() >= prisena_format_plugin_contract::MAX_WORKER_PLUGINS
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::CapacityExceeded,
                "worker-groups",
            ));
        }
        // Several plugins may own one target kind; every Session and request
        // names its producer, so ownership is never resolved by target alone.
        for declaration in declarations {
            state.operations.insert(
                (worker_group_id.clone(), declaration.operation_key.clone()),
                RoutedOperation {
                    worker: binding.clone(),
                    declaration,
                    connection: Arc::clone(&connection),
                },
            );
        }
        let applied_policy_revision = Some(state.policy_revision);
        state.workers.insert(
            worker_group_id,
            RegisteredWorker {
                binding,
                connection,
                applied_policy_revision,
                policy_constraint: None,
                query_resources,
            },
        );
        refresh_worker_policy_summary(&mut state);
        Ok(())
    }

    pub fn apply_worker_job_settings(
        &self,
        document_revision: u64,
        settings: WorkerJobSettingsV1,
    ) -> Result<(), SelectedHostError> {
        validate_worker_job_settings_v1(&settings).map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidCatalog, "worker-job-policy")
        })?;
        let workers = {
            let mut state = lock(&self.state)?;
            if document_revision < state.policy_revision
                || document_revision == state.policy_revision && settings != state.policy_settings
            {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::RequestConflict,
                    "worker-job-policy-revision",
                ));
            }
            state.policy_revision = document_revision;
            state.policy_settings = settings;
            if state.workers.is_empty() {
                state.applied_policy_revision = None;
                state.policy_constraint = Some(WorkerJobPolicyConstraint::WorkerUnavailable);
                return Ok(());
            }
            for worker in state.workers.values_mut() {
                worker.policy_constraint = Some(WorkerJobPolicyConstraint::AcknowledgementPending);
            }
            refresh_worker_policy_summary(&mut state);
            state
                .workers
                .iter()
                .map(|(id, worker)| (id.clone(), Arc::clone(&worker.connection)))
                .collect::<Vec<_>>()
        };
        // Independent control handshakes let a healthy plugin become usable
        // without waiting for another plugin's timeout or failed connection.
        let results = std::thread::scope(|scope| {
            let pending = workers
                .into_iter()
                .map(|(id, connection)| {
                    scope.spawn(move || {
                        let outcome =
                            connection.apply_worker_job_settings(document_revision, settings);
                        let mut state = lock(&self.state)?;
                        if state.policy_revision == document_revision
                            && state.policy_settings == settings
                        {
                            if let Some(worker) = state.workers.get_mut(&id)
                                && Arc::ptr_eq(&worker.connection, &connection)
                            {
                                match &outcome {
                                    Ok(reply) => {
                                        let reading = reply
                                            .resources
                                            .as_ref()
                                            .and_then(|report| report.query_resources.as_ref());
                                        adopt_query_resource_reading(worker, reading);
                                        worker.applied_policy_revision = Some(document_revision);
                                        worker.policy_constraint = None;
                                    }
                                    Err(error) => {
                                        worker.policy_constraint =
                                            Some(worker_policy_failure(*error))
                                    }
                                }
                            }
                            refresh_worker_policy_summary(&mut state);
                        }
                        outcome.map(|_| ()).map_err(SelectedHostError::from)
                    })
                })
                .collect::<Vec<_>>();
            pending
                .into_iter()
                .map(|pending| {
                    pending.join().unwrap_or_else(|_| {
                        Err(SelectedHostError::new(
                            SelectedHostErrorCode::WorkerFailure,
                            "worker-policy-handshake",
                        ))
                    })
                })
                .collect::<Vec<_>>()
        });
        results.into_iter().collect()
    }

    pub fn worker_query_resource_status(
        &self,
    ) -> Result<Vec<crate::application_preferences::WorkerQueryResourceProjection>, SelectedHostError>
    {
        let state = lock(&self.state)?;
        Ok(state
            .workers
            .values()
            .map(|worker| {
                let current = worker.connection.is_live()
                    && worker.applied_policy_revision == Some(state.policy_revision)
                    && worker.policy_constraint.is_none();
                let status = current
                    .then(|| worker.query_resources.clone())
                    .flatten()
                    .filter(|status| {
                        status.target_revision == worker_policy_revision_v1(state.policy_revision)
                    });
                crate::application_preferences::WorkerQueryResourceProjection {
                    worker: worker.binding.clone(),
                    read_document_revision: status.as_ref().map(|_| state.policy_revision),
                    status,
                }
            })
            .collect())
    }

    pub fn worker_policy_status(&self) -> Result<WorkerPolicyStatus, SelectedHostError> {
        let state = lock(&self.state)?;
        Ok(WorkerPolicyStatus {
            committed_revision: state.policy_revision,
            applied_revision: state.applied_policy_revision,
            constraint: state.policy_constraint,
        })
    }

    pub fn operation_descriptor(&self, operation_key: &str) -> Option<FormatOperationDescriptor> {
        let state = self.state.lock().ok()?;
        let mut routes = state
            .operations
            .values()
            .filter(|route| route.declaration.operation_key == operation_key);
        let route = routes.next()?;
        if routes.next().is_some() {
            return None;
        }
        Some(FormatOperationDescriptor {
            worker_group_id: route.worker.worker_group_id.clone(),
            function_id: route.declaration.function_id.clone(),
            class: route.declaration.class,
        })
    }

    fn route(&self, operation_key: &str) -> Result<RoutedOperation, SelectedHostError> {
        let state = lock(&self.state)?;
        let mut routes = state
            .operations
            .values()
            .filter(|route| route.declaration.operation_key == operation_key);
        let route = routes.next().cloned().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::UnknownOperation, "operation")
        })?;
        if routes.next().is_some() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::DuplicateOperation,
                "qualified-operation",
            ));
        }
        if route.connection.is_live() {
            ensure_worker_policy(&state, &route)?;
            Ok(route)
        } else {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerEpochFailed,
                "worker",
            ))
        }
    }

    fn route_provider(
        &self,
        selection: &ProviderOperation,
    ) -> Result<RoutedOperation, SelectedHostError> {
        let state = lock(&self.state)?;
        let route = state
            .operations
            .get(&(
                selection.worker_group_id.clone(),
                selection.operation_key.clone(),
            ))
            .ok_or_else(|| {
                SelectedHostError::new(
                    SelectedHostErrorCode::UnknownOperation,
                    "qualified-operation",
                )
            })?;
        if !selection.matches(route) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "qualified-operation",
            ));
        }
        if !route.connection.is_live() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerEpochFailed,
                "worker",
            ));
        }
        ensure_worker_policy(&state, route)?;
        Ok(route.clone())
    }

    fn opening_route_provider(
        &self,
        selection: ProviderOperation,
    ) -> Result<OpeningRoute, SelectedHostError> {
        if selection.class != OperationClassV1::Open {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "open-operation",
            ));
        }
        let state = lock(&self.state)?;
        if let Some(route) = state.operations.get(&(
            selection.worker_group_id.clone(),
            selection.operation_key.clone(),
        )) {
            if !selection.matches(route) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "qualified-operation",
                ));
            }
            ensure_open_route(route)?;
            if route.connection.is_live() {
                return Ok(OpeningRoute::Bound(Box::new(route.clone())));
            }
        }
        Ok(OpeningRoute::AwaitingProvider(Box::new(selection)))
    }

    fn route_session_operation(
        &self,
        session_route: &RoutedOperation,
        operation_key: &str,
    ) -> Result<RoutedOperation, SelectedHostError> {
        let state = lock(&self.state)?;
        let route = state
            .operations
            .get(&(
                session_route.worker.worker_group_id.clone(),
                operation_key.into(),
            ))
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::UnknownOperation, "operation")
            })?;
        if !same_worker_epoch(session_route, route) || !route.connection.is_live() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerEpochFailed,
                "session-epoch",
            ));
        }
        ensure_worker_policy(&state, route)?;
        Ok(route.clone())
    }

    /// Source acceptance precedes lazy startup. Retain the requested operation
    /// without delegating any authority until dispatch resolves its live route.
    /// If an epoch is already registered, retain that binding so accepted
    /// sources can never silently migrate to a replacement Worker.
    fn opening_route(&self, operation_key: &str) -> Result<OpeningRoute, SelectedHostError> {
        if !valid_id(operation_key) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "source-operation",
            ));
        }
        let state = lock(&self.state)?;
        let mut routes = state
            .operations
            .values()
            .filter(|route| route.declaration.operation_key == operation_key);
        let Some(route) = routes.next() else {
            return Ok(OpeningRoute::AwaitingWorker(operation_key.into()));
        };
        if routes.next().is_some() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::DuplicateOperation,
                "qualified-operation",
            ));
        }
        ensure_open_route(route)?;
        if !route.connection.is_live() {
            // A failed epoch can remain registered until the first dispatch
            // acquires and installs its replacement. Keep the source accepted
            // but unbound so that dispatch can bind only the fresh epoch.
            return Ok(OpeningRoute::AwaitingWorker(operation_key.into()));
        }
        Ok(OpeningRoute::Bound(Box::new(route.clone())))
    }

    fn route_session_query(
        &self,
        session_route: &RoutedOperation,
        target_kind: &InspectionTargetKindV1,
        function_id: &str,
    ) -> Result<RoutedOperation, SelectedHostError> {
        let state = lock(&self.state)?;
        let mut routes = state.operations.values().filter(|route| {
            route.worker.worker_group_id == session_route.worker.worker_group_id
                && route.declaration.function_id == function_id
                && route.declaration.query.as_ref().is_some_and(|query| {
                    query.default_for_owned_session
                        && query.accepted_target_kinds.contains(target_kind)
                        && query
                            .source_binding_kinds
                            .contains(&QuerySourceBindingKindV1::OwnedSessionRevision)
                })
        });
        let route = routes.next().cloned().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::UnknownOperation, "session-query")
        })?;
        if routes.next().is_some() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidCatalog,
                "session-query-overlap",
            ));
        }
        if !same_worker_epoch(session_route, &route) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerEpochFailed,
                "session-query-owner",
            ));
        }
        if route.connection.is_live() {
            ensure_worker_policy(&state, &route)?;
            Ok(route)
        } else {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerEpochFailed,
                "session-owner",
            ))
        }
    }
}

fn adopt_query_resource_reading(
    worker: &mut RegisteredWorker,
    reading: Option<&prisena_format_plugin_contract::grpc_wire::QueryResourceStatus>,
) {
    // Caller has checked this producer's exact connection/epoch and current
    // policy revision. Same-revision refreshes can complete out of order.
    if let Some(reading) = reading
        && worker
            .query_resources
            .as_ref()
            .is_none_or(|previous| reading.reading_sequence >= previous.reading_sequence)
    {
        worker.query_resources = Some(reading.clone().into());
    }
}

fn worker_policy_failure(error: WorkerConnectionError) -> WorkerJobPolicyConstraint {
    match error {
        WorkerConnectionError::ControlTimeout => WorkerJobPolicyConstraint::AcknowledgementTimedOut,
        WorkerConnectionError::WorkerLost => WorkerJobPolicyConstraint::WorkerUnavailable,
        WorkerConnectionError::Conflict
        | WorkerConnectionError::InvalidRequest
        | WorkerConnectionError::FailedPrecondition
        | WorkerConnectionError::CapacityExceeded => WorkerJobPolicyConstraint::PolicyRejected,
        _ => WorkerJobPolicyConstraint::WorkerProtocolFailed,
    }
}

fn ensure_worker_policy(
    state: &WorkerRegistryState,
    route: &RoutedOperation,
) -> Result<(), SelectedHostError> {
    if state
        .workers
        .get(&route.worker.worker_group_id)
        .is_some_and(|worker| {
            worker.binding == route.worker
                && Arc::ptr_eq(&worker.connection, &route.connection)
                && worker.applied_policy_revision == Some(state.policy_revision)
        })
    {
        Ok(())
    } else {
        Err(SelectedHostError::new(
            SelectedHostErrorCode::InvalidState,
            "worker-job-policy-pending",
        ))
    }
}

/// Summary for Settings presentation only. Operation admission uses its
/// producer's acknowledgement, never this aggregate status.
fn refresh_worker_policy_summary(state: &mut WorkerRegistryState) {
    state.applied_policy_revision = state
        .workers
        .values()
        .map(|worker| worker.applied_policy_revision)
        .min()
        .flatten();
    state.policy_constraint = if state.workers.is_empty() {
        Some(WorkerJobPolicyConstraint::WorkerUnavailable)
    } else {
        state
            .workers
            .values()
            .find_map(|worker| worker.policy_constraint)
    };
}

#[derive(Default)]
struct ProcessState {
    windows: BTreeSet<String>,
    closed: bool,
}

pub struct ProcessWorkbenchRuntime {
    workers: Arc<FormatWorkerRegistry>,
    state: Mutex<ProcessState>,
    hdfs_liveness_changed: tokio::sync::Notify,
    captures: std::sync::OnceLock<Result<Arc<OpenCopyService>, SelectedHostError>>,
}

impl Default for ProcessWorkbenchRuntime {
    fn default() -> Self {
        Self::new(Arc::new(FormatWorkerRegistry::default()))
    }
}

impl ProcessWorkbenchRuntime {
    pub fn new(workers: Arc<FormatWorkerRegistry>) -> Self {
        Self {
            workers,
            state: Mutex::new(ProcessState::default()),
            hdfs_liveness_changed: tokio::sync::Notify::new(),
            captures: std::sync::OnceLock::new(),
        }
    }

    pub fn worker_registry(&self) -> &Arc<FormatWorkerRegistry> {
        &self.workers
    }

    /// Native startup calls this before accepting Open Copy operations. A
    /// refused store/runtime remains unavailable with a fixed safe failure.
    pub fn initialize_captured_copies(&self) -> Result<(), SelectedHostError> {
        self.capture_service().map(|_| ())
    }

    fn capture_service(&self) -> Result<Arc<OpenCopyService>, SelectedHostError> {
        self.captures.get_or_init(OpenCopyService::new).clone()
    }

    pub fn create_workbench(
        self: &Arc<Self>,
        window_id: &str,
    ) -> Result<Workbench, SelectedHostError> {
        if !valid_id(window_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "window",
            ));
        }
        let mut state = lock(&self.state)?;
        if state.closed || !state.windows.insert(window_id.into()) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "window",
            ));
        }
        Ok(Workbench {
            window_id: window_id.into(),
            process: Arc::clone(self),
            workspace: crate::workspace_root::SelectedWorkspaceRegistry::default(),
            storage_browser: std::sync::OnceLock::new(),
            state: Mutex::new(WorkbenchState::default()),
            closed: AtomicBool::new(false),
            shutdown_started: AtomicBool::new(false),
            hdfs_liveness_changed: tokio::sync::Notify::new(),
        })
    }

    pub fn shutdown(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.closed = true;
            state.windows.clear();
        }
        self.hdfs_liveness_changed.notify_waiters();
        if let Some(Ok(captures)) = self.captures.get() {
            captures.wait_owner(None);
        }
    }

    fn release_window(&self, window_id: &str) {
        if let Ok(mut state) = self.state.lock() {
            state.windows.remove(window_id);
        }
    }
}

struct PreparedRecord {
    host_job_id: String,
    route: RoutedOperation,
    prepared: PreparedHostJob,
    worker_session_id: Option<String>,
    session_handle: Option<String>,
    open_request_id: Option<String>,
    source: Option<DelegatedSource>,
    query_settings: Option<QuerySettingsSnapshotV1>,
    job_policy_revision: String,
    job_policy: prisena_format_plugin_contract::WorkerJobPolicyV1,
    generation: Option<FrozenGenerationAuthority>,
    capture: Option<Arc<CapturedSession>>,
    hdfs_funding: Option<HdfsOpenFundingOwner>,
}

#[derive(Clone)]
struct JobRecord {
    #[cfg(target_os = "macos")]
    native_metadata: Option<hdfs_open_funding::NativeMetadataRecord>,
    #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
    reader_test_controller:
        Option<crate::connection_registry::hdfs_access::reader_runner::ReaderTestJobRef>,
    worker_job_id: String,
    route: RoutedOperation,
    /// The Job on its connection's Job channel (ADR-0168), which pushes its
    /// snapshots and carries its requests. Dropping the last record of an
    /// unsettled Job releases it.
    channel_job: HostJobHold,
    /// Nothing about the Job is left to settle: it finished without a result,
    /// or its result was acknowledged, discarded or attached.
    settled: bool,
    /// When the Host first read this Job terminal. A result nobody claims
    /// settles once the Job's frozen `unclaimed_result_seconds` have passed
    /// since then: by that time the Worker has expired it.
    terminal_observed_at: Option<Instant>,
    last_snapshot: Option<JobSnapshot>,
    generation_publication_fenced: bool,
    fetched_result: Option<HostJobResult>,
    /// The delivery of the fetched result's evidence segment (ADR-0181). It
    /// keeps no chunk bytes, only their order and running digest.
    evidence: Option<EvidenceDelivery>,
    result_validated: bool,
    result_settled: bool,
    settlement_in_flight: bool,
    settlement_gate: Arc<Mutex<()>>,
    worker_session_id: Option<String>,
    session_handle: Option<String>,
    open_request_id: Option<String>,
    pending_session_handle: Option<String>,
    source: Option<DelegatedSource>,
    credential_readiness: CredentialReadiness,
    query_settings: Option<QuerySettingsSnapshotV1>,
    job_policy_revision: String,
    job_policy: prisena_format_plugin_contract::WorkerJobPolicyV1,
    generation: Option<FrozenGenerationAuthority>,
    capture: Option<Arc<CapturedSession>>,
    hdfs_funding: Option<HdfsOpenFundingOwner>,
}

/// One bounded, non-secret readiness nonce per Job. Completing an answer
/// invalidates pending handles while retaining the once-only resolution claim.
#[derive(Clone, Default)]
enum CredentialReadiness {
    #[default]
    Unclaimed,
    Resolving(String),
    Answered(String),
}
impl CredentialReadiness {
    fn claimed(&self, nonce: &str) -> bool {
        matches!(self, Self::Resolving(value) | Self::Answered(value) if value == nonce)
    }
    fn resolving_nonce(&self) -> Option<&str> {
        match self {
            Self::Resolving(nonce) => Some(nonce),
            Self::Unclaimed | Self::Answered(_) => None,
        }
    }
}

/// One chunk of a Query Run's evidence segment, delivered to its owner as
/// fetched (ADR-0181). The Workbench keeps none of these bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostEvidenceChunk {
    /// The Worker-local Job identity, as the result's envelope states it.
    pub worker_job_id: String,
    pub ordinal: u32,
    /// The chunk's first byte within the segment.
    pub offset: u64,
    pub bytes: Vec<u8>,
    /// The segment's last chunk: the whole segment was verified against its
    /// reference's length and SHA-256 before it was handed out.
    pub final_chunk: bool,
}

/// How far the delivery of one result's evidence segment has come: chunks go
/// in order, one at a time, each once, under a running digest of what was
/// delivered. A failed chunk interrupts the delivery for good; the Results
/// stay claimable.
#[derive(Clone)]
struct EvidenceDelivery {
    segment: EvidenceSegmentReference,
    next_ordinal: u32,
    delivered_bytes: u64,
    digest: Sha256,
    in_flight: bool,
    interrupted: bool,
}

/// Why a delivered chunk ended the delivery.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EvidenceDeliveryFault {
    /// Every chunk arrived, but not the segment the reference states.
    SegmentMismatch,
}

impl EvidenceDelivery {
    fn new(segment: EvidenceSegmentReference) -> Self {
        Self {
            segment,
            next_ordinal: 0,
            delivered_bytes: 0,
            digest: Sha256::new(),
            in_flight: false,
            interrupted: false,
        }
    }

    /// Account one delivered chunk, the next in order; whether it was the
    /// last. The last one is accepted only when the whole segment matches
    /// its reference's length and SHA-256.
    fn accept(&mut self, bytes: &[u8]) -> Result<bool, EvidenceDeliveryFault> {
        self.digest.update(bytes);
        self.delivered_bytes = self.delivered_bytes.saturating_add(bytes.len() as u64);
        self.next_ordinal = self.next_ordinal.saturating_add(1);
        let final_chunk = self.next_ordinal >= self.segment.chunks;
        if final_chunk
            && (self.delivered_bytes != self.segment.encoded_bytes
                || self.digest.clone().finalize().as_slice() != self.segment.segment_sha256)
        {
            self.interrupted = true;
            return Err(EvidenceDeliveryFault::SegmentMismatch);
        }
        Ok(final_chunk)
    }
}

impl JobRecord {
    /// Record one validated Worker reading of this Job.
    fn observe(&mut self, snapshot: &JobSnapshot) {
        if snapshot_is_terminal(snapshot) && self.terminal_observed_at.is_none() {
            self.terminal_observed_at = Some(Instant::now());
        }
        // A result the Host fetched stays its own until it settles it.
        if snapshot_is_settled(snapshot) && (self.result_settled || snapshot.result.is_none()) {
            self.settled = true;
        }
        self.last_snapshot = Some(snapshot.clone());
    }

    /// Whether the Window may forget this Job at `now`: nothing is left to
    /// settle, or nobody claimed its result within the Job's frozen
    /// `unclaimed_result_seconds` after the Host read it terminal. The Worker
    /// counts that time from the Job's end, which the Host observes no
    /// earlier, so such a result has expired in the Worker.
    fn settled_at(&self, now: Instant) -> bool {
        #[cfg(target_os = "macos")]
        if self
            .native_metadata
            .as_ref()
            .is_some_and(|native| native.close.is_some())
        {
            return false;
        }
        !self.settlement_in_flight
            && (self.settled
                || self.terminal_observed_at.is_some_and(|observed| {
                    now.saturating_duration_since(observed)
                        >= Duration::from_secs(self.job_policy.unclaimed_result_seconds)
                }))
    }
}

const MAX_SETTLEMENT_RECEIPTS: usize = 4_096;
const MAX_SETTLEMENT_METADATA_BYTES: usize = 8 * 1024 * 1024;
const SETTLEMENT_RECEIPT_TTL: Duration = Duration::from_secs(120);

/// Correlates an already validated result without retaining its Query or
/// generation envelope. Replaying a receipt never reinterprets those bytes.
#[derive(Clone, PartialEq)]
struct SettledResultIdentity {
    context: Option<prisena_format_plugin_contract::grpc_wire::CallContext>,
    job: Option<JobReference>,
    result_id: Option<String>,
    encoded_bytes: u64,
    object_sha256: Vec<u8>,
    published_session: Option<prisena_format_plugin_contract::grpc_wire::SessionReference>,
    /// One receipt settles a Query's Results and its evidence segment.
    evidence_segment: Option<EvidenceSegmentReference>,
}

impl SettledResultIdentity {
    fn of(reference: &ResultReference) -> Self {
        Self {
            context: reference.context.clone(),
            job: reference.job.clone(),
            result_id: reference.result_id.clone(),
            encoded_bytes: reference.encoded_bytes,
            object_sha256: reference.object_sha256.clone(),
            published_session: reference.published_session.clone(),
            evidence_segment: reference.evidence_segment.clone(),
        }
    }

    fn accounted_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self
                .context
                .as_ref()
                .and_then(|context| context.worker_epoch.as_ref())
                .map_or(0, String::len)
            + self
                .job
                .as_ref()
                .and_then(|job| job.job_id.as_ref())
                .map_or(0, String::len)
            + self.result_id.as_ref().map_or(0, String::len)
            + self.object_sha256.len()
            + self
                .published_session
                .as_ref()
                .and_then(|session| session.session_id.as_ref())
                .map_or(0, String::len)
            + self
                .evidence_segment
                .as_ref()
                .map_or(0, |segment| segment.segment_sha256.len())
    }
}

#[derive(Clone)]
struct SettledResult {
    identity: SettledResultIdentity,
    acknowledge: bool,
    receipt: FormatResultReceipt,
    connection_revision: Option<String>,
    settled_at: Instant,
    accounted_bytes: usize,
}

#[derive(Default)]
struct SettlementReceipts {
    entries: BTreeMap<String, SettledResult>,
    order: VecDeque<String>,
    accounted_bytes: usize,
}

impl SettlementReceipts {
    fn pop_oldest(&mut self) {
        if let Some(id) = self.order.pop_front()
            && let Some(entry) = self.entries.remove(&id)
        {
            self.accounted_bytes = self.accounted_bytes.saturating_sub(entry.accounted_bytes);
        }
    }

    fn reap(&mut self, now: Instant) {
        while self
            .order
            .front()
            .and_then(|id| self.entries.get(id))
            .is_some_and(|entry| {
                now.saturating_duration_since(entry.settled_at) >= SETTLEMENT_RECEIPT_TTL
            })
        {
            self.pop_oldest();
        }
    }

    fn insert(&mut self, id: String, entry: SettledResult) {
        self.reap(entry.settled_at);
        if self.entries.contains_key(&id) {
            return;
        }
        if entry.accounted_bytes > MAX_SETTLEMENT_METADATA_BYTES {
            return;
        }
        while self.entries.len() >= MAX_SETTLEMENT_RECEIPTS
            || self.accounted_bytes + entry.accounted_bytes > MAX_SETTLEMENT_METADATA_BYTES
        {
            self.pop_oldest();
        }
        self.accounted_bytes += entry.accounted_bytes;
        self.order.push_back(id.clone());
        self.entries.insert(id, entry);
    }
}

#[derive(Clone)]
struct SessionRecord {
    route: RoutedOperation,
    target_kind: InspectionTargetKindV1,
    worker_session_id: String,
    opening_job_id: String,
    source: DelegatedSource,
    presentation: SessionPresentationRecord,
    capture: Option<Arc<CapturedSession>>,
    native_open_job: Option<HostJobHold>,
    hdfs_funding: Option<HdfsOpenFundingOwner>,
}

#[derive(Clone)]
struct OpeningRecord {
    route: OpeningRoute,
    open_request_id: String,
    source: Option<DelegatedSource>,
    source_reference: String,
    capture_intent: Option<Arc<CapturedOpenIntent>>,
    capture_factory: Option<captured_open::CaptureFactory>,
    capture_stop: Option<crate::workspace_browser::application::OpenCopyCancellation>,
    capture_request: Option<crate::captured_copy::CaptureRequest>,
    capture_job: Option<Arc<OpenCopyJob>>,
    capture_session: Option<Arc<CapturedSession>>,
    capture_preparation: Option<crate::workspace_browser::scheduler::Reservation>,
    prepared_sequence: Option<u64>,
    job_id: Option<String>,
    hdfs_funding: Option<HdfsOpenFundingOwner>,
}

/// Prepared native consent/authority, committed inside the shell's existing
/// one-use picker guard. It exposes no credential or descriptor.
pub struct PreparedBrowserCopySource {
    source: crate::workspace_browser::application::BrowserOpenSource,
    intent: Arc<CapturedOpenIntent>,
    factory: captured_open::CaptureFactory,
    route: OpeningRoute,
    reference: String,
    open_request_id: String,
}

impl OpeningRecord {
    fn source(&self) -> Result<&DelegatedSource, SelectedHostError> {
        self.source.as_ref().ok_or_else(|| {
            if let Some(funding) = &self.hdfs_funding {
                return funding.pending_source();
            }
            captured_open::failure(crate::captured_copy::CaptureFailureCode::Protocol)
        })
    }
}

#[derive(Clone)]
struct ProviderOperation {
    validated_selection: Option<ValidatedOperationSelection>,
    worker_group_id: String,
    entry_reference: String,
    operation_key: String,
    function_id: String,
    class: OperationClassV1,
    local_file_read_lease: Option<prisena_format_plugin_contract::LocalFileReadLeasePolicyV1>,
}

impl ProviderOperation {
    fn verified(selection: &ValidatedOperationSelection) -> Self {
        Self {
            validated_selection: Some(selection.clone()),
            worker_group_id: selection.worker_group_id().into(),
            entry_reference: selection.entry_reference().into(),
            operation_key: selection.operation_key().into(),
            function_id: selection.function_id().into(),
            class: selection.class(),
            local_file_read_lease: selection.local_file_read_lease().cloned(),
        }
    }

    fn bound(route: &RoutedOperation) -> Self {
        Self {
            validated_selection: None,
            worker_group_id: route.worker.worker_group_id.clone(),
            entry_reference: route.worker.entry_reference.clone(),
            operation_key: route.declaration.operation_key.clone(),
            function_id: route.declaration.function_id.clone(),
            class: route.declaration.class,
            local_file_read_lease: route.declaration.local_file_read_lease.clone(),
        }
    }

    fn matches(&self, route: &RoutedOperation) -> bool {
        self.worker_group_id == route.worker.worker_group_id
            && self.entry_reference == route.worker.entry_reference
            && self.operation_key == route.declaration.operation_key
            && self.function_id == route.declaration.function_id
            && self.class == route.declaration.class
            && self.local_file_read_lease == route.declaration.local_file_read_lease
    }
}

#[derive(Clone)]
enum OpeningRoute {
    AwaitingWorker(String),
    AwaitingProvider(Box<ProviderOperation>),
    Bound(Box<RoutedOperation>),
}

impl OpeningRoute {
    fn bound(&self) -> Option<&RoutedOperation> {
        match self {
            Self::AwaitingWorker(_) | Self::AwaitingProvider(_) => None,
            Self::Bound(route) => Some(route),
        }
    }

    fn is_bound_to(&self, route: &RoutedOperation) -> bool {
        self.bound()
            .is_some_and(|bound| same_worker_epoch(bound, route))
    }

    fn can_bind(&self, route: &RoutedOperation) -> bool {
        match self {
            Self::AwaitingWorker(operation_key) => {
                operation_key == &route.declaration.operation_key
            }
            Self::AwaitingProvider(selection) => selection.matches(route),
            Self::Bound(bound) => {
                bound.declaration.operation_key == route.declaration.operation_key
                    && bound.declaration.local_file_read_lease
                        == route.declaration.local_file_read_lease
                    && same_worker_epoch(bound, route)
            }
        }
    }
}

#[derive(Clone)]
struct PendingPublication {
    route: RoutedOperation,
    job_id: String,
}

#[derive(Clone)]
struct OutputDirectoryAuthorization {
    path: PathBuf,
    handle: Arc<File>,
    device: u64,
    inode: u64,
}

#[derive(Clone)]
struct FrozenGenerationAuthority {
    request_sequence: u64,
    generation_id: String,
    authority_id: String,
    child_name: String,
    parent: OutputDirectoryAuthorization,
    wire: DelegatedOutputAuthority,
}

#[derive(Clone)]
struct PublishedGenerationRecord {
    request_sequence: u64,
    binding: PublishedGenerationBinding,
    authority: FrozenGenerationAuthority,
    published_device: u64,
    published_inode: u64,
    outputs: BTreeMap<String, ResolvedPublishedOutput>,
}

#[derive(Default)]
struct WorkbenchState {
    prepared: BTreeMap<u64, PreparedRecord>,
    jobs: BTreeMap<String, JobRecord>,
    sessions: BTreeMap<String, SessionRecord>,
    settlement_receipts: SettlementReceipts,
    openings: BTreeMap<String, OpeningRecord>,
    pending_publications: BTreeMap<String, Vec<PendingPublication>>,
    revoked_connection_revisions: BTreeSet<String>,
    selected_generation_directory: Option<(String, OutputDirectoryAuthorization)>,
    generation_request_sequence: u64,
    unfinished_generation: Option<String>,
    published_generation: Option<PublishedGenerationRecord>,
}

pub struct Workbench {
    window_id: String,
    process: Arc<ProcessWorkbenchRuntime>,
    workspace: crate::workspace_root::SelectedWorkspaceRegistry,
    storage_browser:
        std::sync::OnceLock<Arc<crate::workspace_browser::application::ApplicationBrowser>>,
    state: Mutex<WorkbenchState>,
    closed: AtomicBool,
    shutdown_started: AtomicBool,
    hdfs_liveness_changed: tokio::sync::Notify,
}

impl Workbench {
    #[cfg(feature = "host-test-support")]
    pub(crate) fn install_copy_fixture(
        &self,
        browser: Arc<crate::workspace_browser::application::ApplicationBrowser>,
        service: Arc<OpenCopyService>,
    ) -> Result<(), &'static str> {
        self.storage_browser
            .set(browser)
            .map_err(|_| "fixtureBrowserAlreadySet")?;
        self.process
            .captures
            .set(Ok(service))
            .map_err(|_| "fixtureCaptureAlreadySet")
    }
    /// Exact native owner liveness; an Editor projects this owner rather than
    /// manufacturing its own HDFS owner from a renderer Window label.
    pub(crate) fn hdfs_owner_current(&self) -> bool {
        self.with_hdfs_owner_current(|| ()).is_ok()
    }

    /// Existing process and Workbench state locks serialize HDFS publication
    /// with process shutdown and Window fence. The Connection registry lock is
    /// held by the caller before entering this synchronous callback.
    pub(crate) fn with_hdfs_owner_current<T>(
        &self,
        publish: impl FnOnce() -> T,
    ) -> Result<T, crate::connection_registry::hdfs_access::HdfsAccessFailure> {
        use crate::connection_registry::hdfs_access::HdfsAccessFailure;
        let process = self
            .process
            .state
            .lock()
            .map_err(|_| HdfsAccessFailure::Authority)?;
        let _state = self
            .state
            .lock()
            .map_err(|_| HdfsAccessFailure::Authority)?;
        if process.closed
            || !process.windows.contains(&self.window_id)
            || self.closed.load(Ordering::Acquire)
        {
            return Err(HdfsAccessFailure::Authority);
        }
        Ok(publish())
    }

    pub(crate) async fn hdfs_owner_closed(&self) {
        loop {
            let window = self.hdfs_liveness_changed.notified();
            let process = self.process.hdfs_liveness_changed.notified();
            tokio::pin!(window, process);
            window.as_mut().enable();
            process.as_mut().enable();
            if !self.hdfs_owner_current() {
                return;
            }
            tokio::select! { _ = &mut window => {}, _ = &mut process => {} }
        }
    }

    pub fn window_id(&self) -> &str {
        &self.window_id
    }

    pub fn workspace(&self) -> &crate::workspace_root::SelectedWorkspaceRegistry {
        &self.workspace
    }

    pub fn storage_browser(
        &self,
    ) -> Result<
        Arc<crate::workspace_browser::application::ApplicationBrowser>,
        crate::workspace_browser::wire::BrowserCommandRefusal,
    > {
        let _state = self
            .state
            .lock()
            .map_err(|_| crate::workspace_browser::wire::BrowserCommandRefusal::OwnerEpochGone)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(crate::workspace_browser::wire::BrowserCommandRefusal::OwnerEpochGone);
        }
        if let Some(browser) = self.storage_browser.get() {
            return Ok(browser.clone());
        }
        // Capacity can recover: do not cache a failed initialization forever.
        let browser = crate::workspace_browser::application::ApplicationBrowser::new()?;
        Ok(self.storage_browser.get_or_init(|| browser).clone())
    }

    pub fn existing_storage_browser(
        &self,
    ) -> Option<Arc<crate::workspace_browser::application::ApplicationBrowser>> {
        self.storage_browser.get().cloned()
    }
    pub fn browser_registry_unavailable(&self, root: &str) {
        if let Some(browser) = self.storage_browser.get() {
            browser.registry_unavailable(root);
        }
    }

    pub fn retire_browser_document(&self) {
        let _state = self.state.lock();
        if let Some(browser) = self.storage_browser.get() {
            browser.replace_document();
        }
    }

    pub fn close_browser(&self) {
        if let Some(browser) = self.storage_browser.get() {
            browser.close();
        }
    }

    pub fn revoke_browser_revision(&self, revision: &str) {
        if let Some(browser) = self.storage_browser.get() {
            browser.revoke_revision(revision);
        }
    }

    pub fn browser_registry_configuration(
        &self,
        revision: String,
        scope: crate::application_settings::MountedRootScopeV1,
        trust_epoch: u64,
    ) {
        if let Some(browser) = self.storage_browser.get() {
            browser.registry_configuration(revision, scope, trust_epoch);
        }
    }

    /// An SFTP host-key observation of this Connection was cleared without
    /// trusting it: fence its Root so the next gesture reconnects (D4).
    pub fn browser_connection_trust_cleared(&self, connection_id: &str) {
        if let Some(browser) = self.storage_browser.get() {
            browser.connection_trust_cleared(connection_id);
        }
    }

    pub fn remove_browser_root(&self, root: &str) {
        if let Some(browser) = self.storage_browser.get() {
            browser.remove_root(root);
        }
    }

    pub fn browser_local_path(&self, root: &str) -> Result<std::path::PathBuf, SelectedHostError> {
        self.workspace.authorized_local_root_path(root)
    }

    pub fn process_worker_registry(&self) -> &Arc<FormatWorkerRegistry> {
        self.process.worker_registry()
    }

    pub fn ownership_snapshot(&self) -> WorkbenchOwnershipSnapshot {
        let Ok(mut state) = self.state.lock() else {
            return WorkbenchOwnershipSnapshot::default();
        };
        state.settlement_receipts.reap(Instant::now());
        WorkbenchOwnershipSnapshot {
            prepared_submissions: state.prepared.len(),
            jobs: state.job_count(),
            sessions: state.session_count(),
            fetched_result_count: state
                .jobs()
                .filter(|job| job.fetched_result.is_some())
                .count(),
            fetched_result_bytes: state
                .jobs()
                .filter_map(|job| {
                    job.fetched_result
                        .as_ref()
                        .map(|result| result.private_result.len() as u64)
                })
                .sum(),
            settlement_receipts: state.settlement_receipts.entries.len(),
            settlement_metadata_bytes: state.settlement_receipts.accounted_bytes,
            closed: self.closed.load(Ordering::Acquire),
        }
    }

    pub fn select_generation_directory(
        &self,
        selected_path: PathBuf,
    ) -> Result<GenerationDirectorySelection, SelectedHostError> {
        self.ensure_open()?;
        let authorization = OutputDirectoryAuthorization::new(selected_path)?;
        let directory_id = mint_private_identity("output-directory")?;
        let selection = GenerationDirectorySelection {
            directory_id: directory_id.clone(),
            display_path: authorization.path.to_string_lossy().into_owned(),
        };
        let mut state = lock(&self.state)?;
        state.selected_generation_directory = Some((directory_id, authorization));
        Ok(selection)
    }

    pub fn prepare_generation(
        &self,
        operation_key: &str,
        generation_id: &str,
        destination: &SelectedGenerationDestination,
        directory_name: &str,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<u64, SelectedHostError> {
        let route = self.process.workers.route(operation_key)?;
        self.prepare_generation_routed(
            route,
            generation_id,
            destination,
            directory_name,
            private_payload,
            policy,
        )
    }

    pub fn prepare_generation_qualified(
        &self,
        selection: &ValidatedOperationSelection,
        generation_id: &str,
        destination: &SelectedGenerationDestination,
        directory_name: &str,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<u64, SelectedHostError> {
        let route = self
            .process
            .workers
            .route_provider(&ProviderOperation::verified(selection))?;
        self.prepare_generation_routed(
            route,
            generation_id,
            destination,
            directory_name,
            private_payload,
            policy,
        )
    }

    fn prepare_generation_routed(
        &self,
        route: RoutedOperation,
        generation_id: &str,
        destination: &SelectedGenerationDestination,
        directory_name: &str,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<u64, SelectedHostError> {
        self.ensure_open()?;
        if !valid_id(generation_id) || !valid_generation_child_name_v1(directory_name) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "generation",
            ));
        }
        if route.declaration.class != OperationClassV1::Generation {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "generation-operation",
            ));
        }
        let request_sequence = {
            let mut state = lock(&self.state)?;
            if state.unfinished_generation.is_some() {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OperationInFlight,
                    "generation",
                ));
            }
            state.generation_request_sequence = state
                .generation_request_sequence
                .checked_add(1)
                .ok_or_else(|| {
                    SelectedHostError::new(
                        SelectedHostErrorCode::CapacityExceeded,
                        "generation-sequence",
                    )
                })?;
            state.generation_request_sequence
        };
        let parent = match destination {
            SelectedGenerationDestination::Workspace { root_id } => {
                OutputDirectoryAuthorization::new(
                    self.workspace.authorized_local_root_path(root_id)?,
                )?
            }
            SelectedGenerationDestination::Selected { directory_id } => {
                let state = lock(&self.state)?;
                state
                    .selected_generation_directory
                    .as_ref()
                    .filter(|(identity, _)| identity == directory_id)
                    .map(|(_, authorization)| authorization.clone())
                    .ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::OwnerMismatch,
                            "output-directory",
                        )
                    })?
            }
        };
        parent.validate()?;
        parent.require_missing(directory_name)?;
        let authority_id = mint_private_identity("output-authority")?;
        let process_epoch = route.connection.process_epoch().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::WorkerEpochFailed, "worker-epoch")
        })?;
        let wire = DelegatedOutputAuthority {
            authority_id: Some(authority_id.clone()),
            owner_window_id: Some(self.window_id.clone()),
            generation_id: Some(generation_id.into()),
            worker_group_id: Some(route.worker.worker_group_id.clone()),
            process_epoch: Some(process_epoch.into()),
            function_id: Some(route.declaration.function_id.clone()),
            operation_key: Some(route.declaration.operation_key.clone()),
            canonical_parent: parent.path.as_os_str().as_bytes().to_vec(),
            parent_device: parent.device,
            parent_inode: parent.inode,
            child_name: Some(directory_name.into()),
            descriptor_ticket: None,
            sandbox_extension: None,
        };
        self.prepare_routed_job(
            route,
            &FormatJobTarget::Generation {
                generation_id: generation_id.into(),
            },
            private_payload,
            None,
            policy,
            Some(FrozenGenerationAuthority {
                request_sequence,
                generation_id: generation_id.into(),
                authority_id,
                child_name: directory_name.into(),
                parent,
                wire,
            }),
        )
    }

    pub fn resolve_published_output(
        &self,
        output_reference: &str,
    ) -> Result<ResolvedPublishedOutput, SelectedHostError> {
        self.ensure_open()?;
        let state = lock(&self.state)?;
        let generation = state.published_generation.as_ref().ok_or_else(|| {
            SelectedHostError::new(
                SelectedHostErrorCode::ReferenceNotFound,
                "generation-output",
            )
        })?;
        let published = generation.authority.parent.validate_bound_published_child(
            &generation.authority.child_name,
            generation.published_device,
            generation.published_inode,
        )?;
        let output = generation
            .outputs
            .get(output_reference)
            .cloned()
            .ok_or_else(|| {
                SelectedHostError::new(
                    SelectedHostErrorCode::ReferenceNotFound,
                    "generation-output",
                )
            })?;
        validate_resolved_output(&published, &output)?;
        Ok(output)
    }

    pub fn resolve_published_generation_directory(
        &self,
        generation_id: &str,
    ) -> Result<PathBuf, SelectedHostError> {
        self.ensure_open()?;
        let state = lock(&self.state)?;
        let generation = state
            .published_generation
            .as_ref()
            .filter(|generation| generation.binding.generation_id == generation_id)
            .ok_or_else(|| {
                SelectedHostError::new(
                    SelectedHostErrorCode::ReferenceNotFound,
                    "published-generation",
                )
            })?;
        generation.authority.parent.validate_bound_published_child(
            &generation.authority.child_name,
            generation.published_device,
            generation.published_inode,
        )
    }

    pub fn accept_published_output_source(
        &self,
        operation_key: &str,
        open_request_id: &str,
        output_reference: &str,
    ) -> Result<String, SelectedHostError> {
        let route = self.process.workers.opening_route(operation_key)?;
        self.accept_published_output_source_routed(route, open_request_id, output_reference)
    }

    pub fn accept_published_output_source_qualified(
        &self,
        selection: &ValidatedOperationSelection,
        open_request_id: &str,
        output_reference: &str,
    ) -> Result<String, SelectedHostError> {
        let route = self
            .process
            .workers
            .opening_route_provider(ProviderOperation::verified(selection))?;
        self.accept_published_output_source_routed(route, open_request_id, output_reference)
    }

    fn accept_published_output_source_routed(
        &self,
        route: OpeningRoute,
        open_request_id: &str,
        output_reference: &str,
    ) -> Result<String, SelectedHostError> {
        let output = self.resolve_published_output(output_reference)?;
        let selection = match output.target_shape {
            InspectionTargetShapeV1::File => LocalSourceSelection::StandaloneFile(&output.path),
            InspectionTargetShapeV1::Directory => LocalSourceSelection::TableRoot(&output.path),
        };
        self.accept_local_source_routed(route, open_request_id, selection)
    }

    /// Reuse one attached Session's source authority for a later Open. The
    /// Session's own Open operation reads the source's latest revision; any
    /// other operation key is refused. The source is installed under a fresh
    /// reference so the new Opening never shares identity with the Session it
    /// came from, live or lost.
    pub fn reopen_session_source(
        &self,
        session_handle: &str,
        open_request_id: &str,
        operation_key: Option<&str>,
    ) -> Result<SourceAcceptance, SelectedHostError> {
        self.ensure_open()?;
        let (session_route, source, capture) = {
            let state = lock(&self.state)?;
            let session = state.session(session_handle).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
            })?;
            (
                session.route.clone(),
                session.source.clone(),
                session.capture.clone(),
            )
        };
        let requested_key = operation_key.unwrap_or(&session_route.declaration.operation_key);
        if requested_key != session_route.declaration.operation_key {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "session-open-operation",
            ));
        }
        let route = self
            .process
            .workers
            .opening_route_provider(ProviderOperation::bound(&session_route))?;
        if let Some(capture) = capture {
            return self.install_recapture(open_request_id, route, capture.intent.clone());
        }
        let reference = mint_private_identity("source")?;
        let source = source.with_reference(reference.clone())?;
        self.install_source(open_request_id, route, source)?;
        Ok(SourceAcceptance::direct(reference, open_request_id.into()))
    }

    /// Non-secret preflight for an explicit native operation. Resolves only
    /// this Window's already accepted target and never reads a credential.
    pub fn target_requires_vault(
        &self,
        target: &FormatJobTarget,
    ) -> Result<bool, SelectedHostError> {
        self.ensure_open()?;
        let state = lock(&self.state)?;
        let needs_vault = |source: &DelegatedSource| {
            source
                .credential_intent()
                .is_some_and(|intent| intent.uses_vault_credentials())
        };
        match target {
            FormatJobTarget::Opening { open_request_id } => {
                let opening = state.openings.get(open_request_id).ok_or_else(|| {
                    SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "opening")
                })?;
                if opening.capture_intent.is_some() {
                    return Ok(true);
                }
                Ok(needs_vault(opening.source()?))
            }
            FormatJobTarget::Session { session_handle } => {
                let session = state.session(session_handle).ok_or_else(|| {
                    SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
                })?;
                Ok(needs_vault(&session.source))
            }
            FormatJobTarget::Generation { .. } => Ok(false),
        }
    }

    pub fn session_open_operation(
        &self,
        session: &str,
    ) -> Result<(String, String), SelectedHostError> {
        let state = lock(&self.state)?;
        let session = state.session(session).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
        })?;
        Ok((
            session.route.worker.worker_group_id.clone(),
            session.route.declaration.operation_key.clone(),
        ))
    }

    pub fn session_source_access(
        &self,
        session: &str,
    ) -> Result<HostSessionSourceAccess, SelectedHostError> {
        {
            let state = lock(&self.state)?;
            if state
                .session(session)
                .is_some_and(|session| session.requires_native_output_custody())
            {
                // Source access is a non-owning enum decision, not a DTO clone.
                return Ok(HostSessionSourceAccess::Direct);
            }
        }
        Ok(self.session_presentation(session)?.attachment.source_access)
    }

    pub fn reopen_session_source_qualified(
        &self,
        session_handle: &str,
        open_request_id: &str,
        selection: &ValidatedOperationSelection,
    ) -> Result<SourceAcceptance, SelectedHostError> {
        self.ensure_open()?;
        let (session_route, source, capture) = {
            let state = lock(&self.state)?;
            let session = state.session(session_handle).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
            })?;
            (
                session.route.clone(),
                session.source.clone(),
                session.capture.clone(),
            )
        };
        // Reopen follows the source Session's producer; another plugin of the
        // same target never takes over its source.
        if selection.worker_group_id() != session_route.worker.worker_group_id
            || selection.entry_reference() != session_route.worker.entry_reference
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "session-open-provider",
            ));
        }
        let route = self
            .process
            .workers
            .opening_route_provider(ProviderOperation::verified(selection))?;
        if let Some(capture) = capture {
            return self.install_recapture(open_request_id, route, capture.intent.clone());
        }
        let reference = mint_private_identity("source")?;
        self.install_source(
            open_request_id,
            route,
            source.with_reference(reference.clone())?,
        )?;
        Ok(SourceAcceptance::direct(reference, open_request_id.into()))
    }

    fn install_recapture(
        &self,
        open_request_id: &str,
        route: OpeningRoute,
        intent: Arc<CapturedOpenIntent>,
    ) -> Result<SourceAcceptance, SelectedHostError> {
        let root = self
            .workspace
            .current()?
            .and_then(|root| root.remote)
            .filter(|root| root.mount_id == intent.request.mount_id())
            .ok_or_else(|| {
                captured_open::failure(crate::captured_copy::CaptureFailureCode::ConnectionChanged)
            })?;
        if root.connection_id != intent.request.binding().connection {
            return Err(captured_open::failure(
                crate::captured_copy::CaptureFailureCode::ConnectionChanged,
            ));
        }
        let browser = self.existing_storage_browser().ok_or_else(|| {
            captured_open::failure(crate::captured_copy::CaptureFailureCode::ConnectionChanged)
        })?;
        let (intent, factory, preparation) = intent.for_current_root(&browser)?;
        let request = intent.renewed_request()?;
        let source_access = intent.opening_access();
        let reference = mint_private_identity("source")?;
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire)
            || !valid_id(open_request_id)
            || state.openings.contains_key(open_request_id)
        {
            return Err(captured_open::failure(
                crate::captured_copy::CaptureFailureCode::Canceled,
            ));
        }
        if state
            .revoked_connection_revisions
            .contains(&request.binding().revision)
        {
            return Err(captured_open::failure(
                crate::captured_copy::CaptureFailureCode::Revoked,
            ));
        }
        state.openings.insert(
            open_request_id.into(),
            OpeningRecord {
                route,
                open_request_id: open_request_id.into(),
                source: None,
                source_reference: reference.clone(),
                capture_intent: Some(intent),
                capture_factory: Some(factory),
                capture_stop: Some(Default::default()),
                capture_request: Some(request),
                capture_job: None,
                capture_session: None,
                capture_preparation: Some(preparation),
                prepared_sequence: None,
                job_id: None,
                hdfs_funding: None,
            },
        );
        Ok(SourceAcceptance::Opening {
            source_reference: reference,
            open_request_id: open_request_id.into(),
            source_access,
        })
    }

    pub fn accept_local_source(
        &self,
        operation_key: &str,
        open_request_id: &str,
        selection: LocalSourceSelection<'_>,
    ) -> Result<String, SelectedHostError> {
        let route = self.process.workers.opening_route(operation_key)?;
        self.accept_local_source_routed(route, open_request_id, selection)
    }

    pub fn accept_local_source_qualified(
        &self,
        selection_binding: &ValidatedOperationSelection,
        open_request_id: &str,
        selection: LocalSourceSelection<'_>,
    ) -> Result<String, SelectedHostError> {
        let route = self
            .process
            .workers
            .opening_route_provider(ProviderOperation::verified(selection_binding))?;
        self.accept_local_source_routed(route, open_request_id, selection)
    }

    fn accept_local_source_routed(
        &self,
        route: OpeningRoute,
        open_request_id: &str,
        selection: LocalSourceSelection<'_>,
    ) -> Result<String, SelectedHostError> {
        self.ensure_open()?;
        let reference = mint_private_identity("source")?;
        let source = DelegatedSource::local(reference.clone(), selection)?;
        self.install_source(open_request_id, route, source)?;
        Ok(reference)
    }

    pub fn accept_browser_source_qualified(
        &self,
        selection: &ValidatedOperationSelection,
        open_request_id: &str,
        source: crate::workspace_browser::application::BrowserOpenSource,
        remote: Option<Arc<SessionSourceAuthority>>,
    ) -> Result<String, SelectedHostError> {
        self.ensure_open()?;
        let route = self
            .process
            .workers
            .opening_route_provider(ProviderOperation::verified(selection))?;
        let reference = mint_private_identity("source")?;
        // Descriptor-relative opening is outside all Root/Window state locks.
        let delegated = source.delegated(reference.clone(), remote)?;
        let browser = self.storage_browser().map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "browser-owner")
        })?;
        // Same order as fence/document retirement: Workbench -> Browser.
        // Source I/O above is complete; only the in-memory acceptance is atomic.
        let mut state = lock(&self.state)?;
        browser.accept_open(&source, || {
            self.install_source_locked(&mut state, open_request_id, route, delegated)
        })?;
        Ok(reference)
    }

    pub async fn prepare_browser_copy_source_qualified(
        &self,
        selection: &ValidatedOperationSelection,
        open_request_id: &str,
        mut source: crate::workspace_browser::application::BrowserOpenSource,
        copy: Option<crate::host_api::BrowserSourceCopy>,
        registry: &impl crate::workspace_browser::application::BrowserMountAccess,
        probe: OpenCopyBindingProbe,
    ) -> Result<PreparedBrowserCopySource, SelectedHostError> {
        self.ensure_open()?;
        source.validate_copy_consent(copy).map_err(|_| {
            captured_open::failure(crate::captured_copy::CaptureFailureCode::Protocol)
        })?;
        let root = self
            .workspace
            .current()?
            .filter(|root| root.root_id == source.root_id())
            .ok_or_else(|| {
                captured_open::failure(crate::captured_copy::CaptureFailureCode::ConnectionChanged)
            })?;
        let facts = root.remote.ok_or_else(|| {
            captured_open::failure(crate::captured_copy::CaptureFailureCode::ConnectionChanged)
        })?;
        crate::host_api::BrowserSourceRequest::validate_copy_consent(copy, facts.file_open)
            .map_err(|_| {
                captured_open::failure(crate::captured_copy::CaptureFailureCode::Protocol)
            })?;
        let (intent, factory) = source
            .bind_capture(&facts.mount_id, registry, probe)
            .await?;
        let route = self
            .process
            .workers
            .opening_route_provider(ProviderOperation::verified(selection))?;
        let reference = mint_private_identity("source")?;
        Ok(PreparedBrowserCopySource {
            source,
            intent,
            factory,
            route,
            reference,
            open_request_id: open_request_id.into(),
        })
    }

    pub fn accept_browser_copy_source(
        &self,
        prepared: PreparedBrowserCopySource,
    ) -> Result<SourceAcceptance, SelectedHostError> {
        let PreparedBrowserCopySource {
            source,
            intent,
            factory,
            route,
            reference,
            open_request_id,
        } = prepared;
        let browser = self.storage_browser().map_err(|_| {
            captured_open::failure(crate::captured_copy::CaptureFailureCode::Canceled)
        })?;
        let preparation = source.capture_preparation();
        let mut state = lock(&self.state)?;
        if state
            .revoked_connection_revisions
            .contains(&intent.request.binding().revision)
        {
            return Err(captured_open::failure(
                crate::captured_copy::CaptureFailureCode::Revoked,
            ));
        }
        browser.accept_open(&source, || {
            if self.closed.load(Ordering::Acquire)
                || !valid_id(&open_request_id)
                || state.openings.contains_key(&open_request_id)
            {
                return Err(captured_open::failure(
                    crate::captured_copy::CaptureFailureCode::Canceled,
                ));
            }
            if let Some(session) = state.sessions().find(|session| {
                session.presentation.state == SessionPresentationState::Live
                    && session.presentation.file_references > 0
                    && session.route.connection.is_live()
                    && route.can_bind(&session.route)
                    && session
                        .capture
                        .as_ref()
                        .is_some_and(|capture| capture.matches_intent(&intent))
            }) {
                // WP12g focuses the File Tab named by this attachment.
                // No new Opening, credential or capture is made.
                return Ok(SourceAcceptance::FocusSession {
                    attachment: session.presentation.attachment.clone(),
                });
            }
            let source_access = intent.opening_access();
            state.openings.insert(
                open_request_id.clone(),
                OpeningRecord {
                    route,
                    open_request_id: open_request_id.clone(),
                    source: None,
                    source_reference: reference.clone(),
                    capture_request: Some(intent.request.clone()),
                    capture_intent: Some(intent),
                    capture_factory: Some(factory),
                    capture_stop: Some(Default::default()),
                    capture_job: None,
                    capture_session: None,
                    capture_preparation: Some(preparation),
                    prepared_sequence: None,
                    job_id: None,
                    hdfs_funding: None,
                },
            );
            Ok(SourceAcceptance::Opening {
                source_reference: reference,
                open_request_id,
                source_access,
            })
        })
    }

    pub fn is_captured_copy_target(
        &self,
        target: &FormatJobTarget,
    ) -> Result<bool, SelectedHostError> {
        self.ensure_open()?;
        let state = lock(&self.state)?;
        Ok(match target {
            FormatJobTarget::Opening { open_request_id } => state
                .openings
                .get(open_request_id)
                .is_some_and(|record| record.capture_intent.is_some()),
            _ => false,
        })
    }

    pub fn captured_open_cancellation(
        &self,
        target: &FormatJobTarget,
    ) -> Result<crate::workspace_browser::application::OpenCopyCancellation, SelectedHostError>
    {
        let FormatJobTarget::Opening { open_request_id } = target else {
            return Err(captured_open::failure(
                crate::captured_copy::CaptureFailureCode::UnsupportedPath,
            ));
        };
        lock(&self.state)?
            .openings
            .get(open_request_id)
            .and_then(|opening| opening.capture_stop.clone())
            .ok_or_else(|| {
                captured_open::failure(crate::captured_copy::CaptureFailureCode::Canceled)
            })
    }

    pub fn validate_captured_open(
        &self,
        target: &FormatJobTarget,
    ) -> Result<(), SelectedHostError> {
        let FormatJobTarget::Opening { open_request_id } = target else {
            return Err(captured_open::failure(
                crate::captured_copy::CaptureFailureCode::UnsupportedPath,
            ));
        };
        let (intent, stop) = {
            let state = lock(&self.state)?;
            let opening = state.openings.get(open_request_id).ok_or_else(|| {
                captured_open::failure(crate::captured_copy::CaptureFailureCode::Canceled)
            })?;
            (opening.capture_intent.clone(), opening.capture_stop.clone())
        };
        if let Some(error) = stop.and_then(|stop| stop.failure()) {
            return Err(error);
        }
        intent
            .ok_or_else(|| {
                captured_open::failure(crate::captured_copy::CaptureFailureCode::UnsupportedPath)
            })?
            .current()
    }

    pub fn reconcile_open_copies(&self) {
        let waiting = self
            .state
            .lock()
            .map(|state| {
                state
                    .openings
                    .values()
                    .filter(|opening| opening.capture_job.is_none())
                    .filter_map(|opening| {
                        Some((
                            opening.capture_intent.clone()?,
                            opening.capture_stop.clone()?,
                        ))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for (intent, stop) in waiting {
            match intent.status() {
                crate::workspace_browser::application::OpenCopyAuthorityStatus::Revoked => {
                    stop.request(StopReason::Revoked)
                }
                crate::workspace_browser::application::OpenCopyAuthorityStatus::Changed => {
                    stop.request(StopReason::Rebinding)
                }
                crate::workspace_browser::application::OpenCopyAuthorityStatus::TrustChanged => {
                    stop.request_failure(
                        StopReason::Rebinding,
                        crate::captured_copy::CaptureFailureCode::TrustChanged,
                    )
                }
                _ => {}
            }
        }
        if let Some(Ok(service)) = self.process.captures.get() {
            service.reconcile_owner(&self.window_id);
        }
    }

    /// Reserves Host capture concurrency before the shell publishes submitted.
    /// Preparing/submitting a Worker Job happens only after the copy is sealed.
    pub fn reserve_open_copy(
        &self,
        operation_key: &str,
        target: &FormatJobTarget,
        sink: OpenCopyEventSink,
    ) -> Result<Arc<OpenCopyJob>, SelectedHostError> {
        self.reserve_open_copy_after(operation_key, target, sink, || {})
    }

    fn reserve_open_copy_after(
        &self,
        operation_key: &str,
        target: &FormatJobTarget,
        sink: OpenCopyEventSink,
        before_install: impl FnOnce(),
    ) -> Result<Arc<OpenCopyJob>, SelectedHostError> {
        use crate::captured_copy::CaptureFailureCode as Code;
        self.ensure_open()?;
        let FormatJobTarget::Opening { open_request_id } = target else {
            return Err(captured_open::failure(Code::UnsupportedPath));
        };
        let opening = lock(&self.state)?
            .openings
            .get(open_request_id)
            .cloned()
            .ok_or_else(|| captured_open::failure(Code::Canceled))?;
        if opening.capture_job.is_some() || opening.prepared_sequence.is_some() {
            return Err(captured_open::failure(Code::Busy));
        }
        let intent = opening
            .capture_intent
            .clone()
            .ok_or_else(|| captured_open::failure(Code::UnsupportedPath))?;
        if let Some(error) = opening
            .capture_stop
            .as_ref()
            .and_then(|stop| stop.failure())
        {
            return Err(error);
        }
        intent.current()?;
        let browser = self
            .existing_storage_browser()
            .ok_or_else(|| captured_open::failure(Code::ConnectionChanged))?;
        let root = self
            .workspace
            .current()?
            .filter(|root| root.root_id == intent.account.root.0)
            .and_then(|root| root.remote)
            .filter(|root| {
                root.mount_id == intent.request.mount_id()
                    && root.connection_id == intent.request.binding().connection
            });
        if root.is_none() {
            return Err(captured_open::failure(Code::ConnectionChanged));
        }
        intent.validate_current_root(&browser)?;

        let route = match &opening.route {
            OpeningRoute::AwaitingProvider(provider) => {
                self.process.workers.route_provider(provider)?
            }
            OpeningRoute::Bound(route) => self
                .process
                .workers
                .route_provider(&ProviderOperation::bound(route))?,
            OpeningRoute::AwaitingWorker(_) => self.process.workers.route(operation_key)?,
        };
        ensure_open_route(&route)?;
        if route.declaration.operation_key != operation_key
            || !route.declaration.required_authority.contains(
                &prisena_format_plugin_contract::OperationAuthorityKindV1::CapturedCopyRead,
            )
            || route.declaration.local_file_read_lease.is_some()
        {
            return Err(captured_open::failure(Code::UnsupportedPath));
        }
        let request = opening
            .capture_request
            .clone()
            .ok_or_else(|| captured_open::failure(Code::Protocol))?;
        let factory = opening
            .capture_factory
            .clone()
            .ok_or_else(|| captured_open::failure(Code::Protocol))?;
        let service = self.process.capture_service()?;
        let id = mint_private_identity("job-handle")?;
        let job = service.reserve(
            id.clone(),
            self.window_id.clone(),
            intent.clone(),
            captured_open::CopyExecution {
                factory,
                cancellation: opening.capture_stop.clone().unwrap_or_default(),
                request,
            },
            sink,
        )?;
        before_install();
        let mut state = lock(&self.state)?;
        let valid = !self.closed.load(Ordering::Acquire)
            && state.openings.get(open_request_id).is_some_and(|current| {
                current.source_reference == opening.source_reference
                    && current.capture_job.is_none()
                    && current
                        .capture_stop
                        .as_ref()
                        .is_none_or(|stop| stop.failure().is_none())
                    && current.prepared_sequence.is_none()
                    && current
                        .capture_intent
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &intent))
            });
        if !valid {
            job.stop(StopReason::OwnerReleased);
            service.settled(&id);
            return Err(captured_open::failure(Code::Canceled));
        }
        // Keep the same Workbench -> Browser order as source acceptance.
        // The generation fence spans installation, including a rebind racing
        // with route/slot preparation outside the locks.
        let installed = intent.with_current_root(&browser, || {
            if !self
                .workspace
                .current()?
                .is_some_and(|root| root.root_id == intent.account.root.0)
            {
                return Err(captured_open::failure(Code::ConnectionChanged));
            }
            let current = state
                .openings
                .get_mut(open_request_id)
                .ok_or_else(|| captured_open::failure(Code::Canceled))?;
            current.capture_request.take();
            current.capture_factory.take();
            current.route = OpeningRoute::Bound(Box::new(route));
            current.capture_job = Some(job.clone());
            current.job_id = Some(id.clone());
            Ok(())
        });
        if let Err(error) = installed {
            job.stop(StopReason::OwnerReleased);
            service.settled(&id);
            return Err(error);
        }
        Ok(job)
    }

    /// Runs to settlement even when the Job/Window is stopped. The caller
    /// retains this future; cancellation requests the kernel's stop handle.
    pub async fn run_open_copy(
        self: &Arc<Self>,
        job: Arc<OpenCopyJob>,
        operation_key: String,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<String, SelectedHostError> {
        struct Caller {
            owner: Arc<Workbench>,
            job: Arc<OpenCopyJob>,
            complete: bool,
        }
        impl Drop for Caller {
            fn drop(&mut self) {
                if !self.complete {
                    self.job.stop(StopReason::OwnerReleased);
                    let owner = self.owner.clone();
                    let job = self.job.clone();
                    tokio::task::spawn_blocking(move || owner.abandon_open_copy(&job));
                }
            }
        }
        let mut caller = Caller {
            owner: self.clone(),
            job: job.clone(),
            complete: false,
        };
        let owner = self.clone();
        // The process, not the invoking future, owns settlement. Dropping an
        // invocation requests stop but never drops a pending capture future.
        let outcome = tokio::spawn(async move {
            owner
                .run_owned_open_copy(job, operation_key, private_payload, policy)
                .await
        })
        .await
        .map_err(|_| captured_open::failure(crate::captured_copy::CaptureFailureCode::Protocol))?;
        caller.complete = true;
        outcome
    }

    async fn run_owned_open_copy(
        self: &Arc<Self>,
        job: Arc<OpenCopyJob>,
        operation_key: String,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<String, SelectedHostError> {
        let service = self.process.capture_service()?;
        struct Settlement(Arc<OpenCopyService>, Arc<Workbench>, Arc<OpenCopyJob>);
        impl Drop for Settlement {
            fn drop(&mut self) {
                if !self.2.handed_off() {
                    self.1.abandon_open_copy(&self.2);
                }
                self.0.settled(self.2.job_id());
            }
        }
        let _settlement = Settlement(service.clone(), self.clone(), job.clone());
        let captured = job.capture(&service).await;
        job.check()?;
        let report = captured?;
        let copy = report
            .result
            .map_err(|error| captured_open::failure(error.code()))?;
        service.validate_quota(copy.content.length())?;
        let workbench = self.clone();
        let completion_job = job.clone();
        let result = tokio::task::spawn_blocking(move || {
            workbench.finish_open_copy(
                &completion_job,
                copy,
                &operation_key,
                private_payload,
                policy,
            )
        })
        .await
        .map_err(|_| captured_open::failure(crate::captured_copy::CaptureFailureCode::Protocol))?;
        if result.is_err() {
            self.abandon_open_copy(&job);
        }
        result
    }

    fn finish_open_copy(
        &self,
        job: &OpenCopyJob,
        copy: crate::captured_copy::CapturedCopy,
        operation_key: &str,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<String, SelectedHostError> {
        job.check()?;
        self.ensure_open().map_err(|_| {
            captured_open::failure(crate::captured_copy::CaptureFailureCode::Canceled)
        })?;
        job.intent.current()?;
        let (open_request_id, reference, route) = {
            let state = lock(&self.state)?;
            let opening = state
                .openings
                .values()
                .find(|record| record.job_id.as_deref() == Some(job.job_id()))
                .ok_or_else(|| {
                    captured_open::failure(crate::captured_copy::CaptureFailureCode::Canceled)
                })?;
            if state
                .revoked_connection_revisions
                .contains(&job.request.binding().revision)
            {
                return Err(captured_open::failure(
                    crate::captured_copy::CaptureFailureCode::Revoked,
                ));
            }
            let route = opening.route.bound().cloned().ok_or_else(|| {
                captured_open::failure(crate::captured_copy::CaptureFailureCode::Protocol)
            })?;
            (
                opening.open_request_id.clone(),
                opening.source_reference.clone(),
                route,
            )
        };
        self.process
            .workers
            .route_provider(&ProviderOperation::bound(&route))?;
        let (source, held) = CapturedSession::compose(job.intent.clone(), copy, reference)?;
        let _delivery = held.delivery_lock();
        source
            .captured_copy_delivery_current()
            .map_err(captured_open::delivery_failure)?;
        let owner = owner_reference(OwnerKind::Open, &self.window_id, &open_request_id)?;
        self.process.capture_service()?.retain_until_epoch(
            held.clone(),
            route.connection.clone(),
            job.take_release_slot()?,
        )?;
        struct UnpublishedCopy<'a> {
            held: &'a CapturedSession,
            owner: OwnerReference,
            submitted: bool,
        }
        impl Drop for UnpublishedCopy<'_> {
            fn drop(&mut self) {
                if !self.submitted {
                    self.held.request_release(self.owner.clone(), None);
                }
            }
        }
        let mut unpublished = UnpublishedCopy {
            held: &held,
            owner,
            submitted: false,
        };
        #[cfg(test)]
        job.publication_hook_for_test();
        {
            let mut state = lock(&self.state)?;
            job.check()?;
            if self.closed.load(Ordering::Acquire) {
                return Err(captured_open::failure(
                    crate::captured_copy::CaptureFailureCode::Canceled,
                ));
            }
            let opening = state
                .openings
                .get_mut(&open_request_id)
                .filter(|record| record.job_id.as_deref() == Some(job.job_id()))
                .ok_or_else(|| {
                    captured_open::failure(crate::captured_copy::CaptureFailureCode::Canceled)
                })?;
            opening.source = Some(source);
            opening.capture_session = Some(held.clone());
        }
        let target = FormatJobTarget::Opening {
            open_request_id: open_request_id.clone(),
        };
        let sequence = self
            .prepare_job(operation_key, &target, private_payload, policy)
            .map_err(|error| {
                job.check()
                    .err()
                    .unwrap_or_else(|| captured_open::delivery_failure(error))
            })?;
        {
            let mut state = lock(&self.state)?;
            job.check()?;
            let record = state.prepared.get_mut(&sequence).ok_or_else(|| {
                captured_open::failure(crate::captured_copy::CaptureFailureCode::Canceled)
            })?;
            record.host_job_id = job.job_id().into();
        }
        job.check()?;
        let submitted = self
            .submit_prepared(sequence)
            .map_err(captured_open::delivery_failure)?;
        job.hand_off();
        unpublished.submitted = true;
        Ok(submitted)
    }

    pub fn abandon_open_copy(&self, job: &OpenCopyJob) {
        job.stop(StopReason::Cancelled);
        let open_request_id = self.state.lock().ok().and_then(|state| {
            state
                .openings
                .values()
                .find(|record| record.job_id.as_deref() == Some(job.job_id()))
                .map(|record| record.open_request_id.clone())
        });
        if let Some(id) = open_request_id {
            let _ = self.close_opening(&id);
        }
        if !job.started()
            && let Some(Ok(service)) = self.process.captures.get()
        {
            service.settled(job.job_id());
        }
    }

    pub fn accept_remote_source(
        &self,
        operation_key: &str,
        open_request_id: &str,
        authority: Arc<SessionSourceAuthority>,
        selection: RemoteSourceSelection,
    ) -> Result<String, SelectedHostError> {
        let route = self.process.workers.opening_route(operation_key)?;
        self.accept_remote_source_routed(route, open_request_id, authority, selection)
    }

    pub fn accept_remote_source_qualified(
        &self,
        selection_binding: &ValidatedOperationSelection,
        open_request_id: &str,
        authority: Arc<SessionSourceAuthority>,
        selection: RemoteSourceSelection,
    ) -> Result<String, SelectedHostError> {
        let route = self
            .process
            .workers
            .opening_route_provider(ProviderOperation::verified(selection_binding))?;
        self.accept_remote_source_routed(route, open_request_id, authority, selection)
    }

    fn accept_remote_source_routed(
        &self,
        route: OpeningRoute,
        open_request_id: &str,
        authority: Arc<SessionSourceAuthority>,
        selection: RemoteSourceSelection,
    ) -> Result<String, SelectedHostError> {
        self.ensure_open()?;
        let reference = mint_private_identity("source")?;
        let source = DelegatedSource::remote(reference.clone(), authority, selection)?;
        if source.connection_revision().is_some_and(|revision| {
            lock(&self.state)
                .ok()
                .is_some_and(|state| state.revoked_connection_revisions.contains(revision))
        }) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        self.install_source(open_request_id, route, source)?;
        Ok(reference)
    }

    fn install_source(
        &self,
        open_request_id: &str,
        route: OpeningRoute,
        source: DelegatedSource,
    ) -> Result<(), SelectedHostError> {
        let mut state = lock(&self.state)?;
        self.install_source_locked(&mut state, open_request_id, route, source)
    }

    fn install_source_locked(
        &self,
        state: &mut WorkbenchState,
        open_request_id: &str,
        route: OpeningRoute,
        source: DelegatedSource,
    ) -> Result<(), SelectedHostError> {
        if !valid_id(open_request_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "open-request",
            ));
        }
        if source
            .connection_revision()
            .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        if self.closed.load(Ordering::Acquire)
            || state.openings.contains_key(open_request_id)
            || state
                .openings
                .values()
                .any(|record| record.source_reference == source.source_reference())
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::RequestConflict,
                "source-authority",
            ));
        }
        state.openings.insert(
            open_request_id.into(),
            OpeningRecord {
                route,
                open_request_id: open_request_id.into(),
                source_reference: source.source_reference().into(),
                source: Some(source),
                capture_intent: None,
                capture_factory: None,
                capture_stop: None,
                capture_request: None,
                capture_job: None,
                capture_session: None,
                capture_preparation: None,
                prepared_sequence: None,
                job_id: None,
                hdfs_funding: None,
            },
        );
        Ok(())
    }

    pub fn accepted_operation_selection(
        &self,
        operation_key: &str,
        target: &FormatJobTarget,
    ) -> Result<Option<ValidatedOperationSelection>, SelectedHostError> {
        self.ensure_open()?;
        let state = lock(&self.state)?;
        let FormatJobTarget::Opening { open_request_id } = target else {
            return Ok(None);
        };
        let opening = state.openings.get(open_request_id).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "open-source")
        })?;
        if let OpeningRoute::AwaitingProvider(selection) = &opening.route {
            if selection.operation_key != operation_key {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "source-worker",
                ));
            }
            Ok(selection.validated_selection.clone())
        } else {
            Ok(None)
        }
    }

    pub fn operation_provider(
        &self,
        operation_key: &str,
        target: &FormatJobTarget,
    ) -> Result<String, SelectedHostError> {
        self.ensure_open()?;
        let state = lock(&self.state)?;
        match target {
            FormatJobTarget::Session { session_handle } => {
                let session = state.session(session_handle).ok_or_else(|| {
                    SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
                })?;
                self.process
                    .workers
                    .route_session_operation(&session.route, operation_key)?;
                Ok(session.route.worker.worker_group_id.clone())
            }
            FormatJobTarget::Opening { open_request_id } => {
                let opening = state.openings.get(open_request_id).ok_or_else(|| {
                    SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "open-source")
                })?;
                match &opening.route {
                    OpeningRoute::AwaitingProvider(selection)
                        if selection.operation_key == operation_key =>
                    {
                        Ok(selection.worker_group_id.clone())
                    }
                    OpeningRoute::Bound(route)
                        if route.declaration.operation_key == operation_key =>
                    {
                        Ok(route.worker.worker_group_id.clone())
                    }
                    OpeningRoute::AwaitingWorker(key) if key == operation_key => Ok(self
                        .process
                        .workers
                        .route(operation_key)?
                        .worker
                        .worker_group_id),
                    _ => Err(SelectedHostError::new(
                        SelectedHostErrorCode::OwnerMismatch,
                        "source-worker",
                    )),
                }
            }
            FormatJobTarget::Generation { .. } => Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "generation-selection-required",
            )),
        }
    }

    pub fn prepare_job(
        &self,
        operation_key: &str,
        target: &FormatJobTarget,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<u64, SelectedHostError> {
        self.ensure_open()?;
        let route = match target {
            FormatJobTarget::Opening { open_request_id } => {
                let opening = lock(&self.state)?
                    .openings
                    .get(open_request_id)
                    .cloned()
                    .ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::InvalidAuthority,
                            "open-source",
                        )
                    })?;
                match opening.route {
                    OpeningRoute::AwaitingWorker(key) if key == operation_key => {
                        self.process.workers.route(operation_key)?
                    }
                    OpeningRoute::AwaitingProvider(selection)
                        if selection.operation_key == operation_key =>
                    {
                        self.process.workers.route_provider(&selection)?
                    }
                    OpeningRoute::Bound(route)
                        if route.declaration.operation_key == operation_key =>
                    {
                        self.process
                            .workers
                            .route_provider(&ProviderOperation::bound(&route))?
                    }
                    _ => {
                        return Err(SelectedHostError::new(
                            SelectedHostErrorCode::OwnerMismatch,
                            "source-worker",
                        ));
                    }
                }
            }
            FormatJobTarget::Session { session_handle } => {
                let session_route = lock(&self.state)?
                    .session(session_handle)
                    .ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::OwnerMismatch,
                            "session-handle",
                        )
                    })?
                    .route
                    .clone();
                self.process
                    .workers
                    .route_session_operation(&session_route, operation_key)?
            }
            _ => self.process.workers.route(operation_key)?,
        };
        if route.declaration.class == OperationClassV1::Generation {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "generation-semantic-route-required",
            ));
        }
        if route.declaration.class == OperationClassV1::EngineExecution {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "query-semantic-route-required",
            ));
        }
        self.prepare_routed_job(route, target, private_payload, None, policy, None)
    }

    pub fn prepare_session_query(
        &self,
        function_id: &str,
        session_handle: &str,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<u64, SelectedHostError> {
        let route = self.resolve_session_query_route(function_id, session_handle)?;
        self.prepare_routed_job(
            route,
            &FormatJobTarget::Session {
                session_handle: session_handle.into(),
            },
            private_payload,
            None,
            policy,
            None,
        )
    }

    pub fn prepare_session_query_with_settings(
        &self,
        function_id: &str,
        session_handle: &str,
        private_payload: PrivateFormatPayload,
        settings: QuerySettingsSnapshotV1,
        policy: FrozenHostJobPolicy,
    ) -> Result<u64, SelectedHostError> {
        let route = self.resolve_session_query_route(function_id, session_handle)?;
        self.prepare_routed_job(
            route,
            &FormatJobTarget::Session {
                session_handle: session_handle.into(),
            },
            private_payload,
            Some(settings),
            policy,
            None,
        )
    }

    pub fn session_query_declaration(
        &self,
        function_id: &str,
        session_handle: &str,
    ) -> Result<QueryImplementationDeclarationV1, SelectedHostError> {
        self.resolve_session_query_route(function_id, session_handle)?
            .declaration
            .query
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidCatalog, "session-query")
            })
    }

    fn resolve_session_query_route(
        &self,
        function_id: &str,
        session_handle: &str,
    ) -> Result<RoutedOperation, SelectedHostError> {
        self.ensure_open()?;
        if !valid_id(function_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "query-function",
            ));
        }
        let (session_route, target_kind) = {
            let state = lock(&self.state)?;
            let session = state.session(session_handle).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
            })?;
            (session.route.clone(), session.target_kind.clone())
        };
        self.process
            .workers
            .route_session_query(&session_route, &target_kind, function_id)
    }

    fn prepare_routed_job(
        &self,
        route: RoutedOperation,
        target: &FormatJobTarget,
        private_payload: PrivateFormatPayload,
        query_settings: Option<QuerySettingsSnapshotV1>,
        policy: FrozenHostJobPolicy,
        generation: Option<FrozenGenerationAuthority>,
    ) -> Result<u64, SelectedHostError> {
        let job_policy = policy.values();
        let job_policy_revision = worker_policy_revision_v1(policy.document_revision());
        match (target, generation.as_ref(), route.declaration.class) {
            (
                FormatJobTarget::Generation { generation_id },
                Some(authority),
                OperationClassV1::Generation,
            ) if generation_id == &authority.generation_id => {}
            (FormatJobTarget::Generation { .. }, _, _) | (_, Some(_), _) => {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidAuthority,
                    "generation-authority",
                ));
            }
            _ => {}
        }
        let (source, owner, worker_session_id, session_handle, open_request_id, opening) =
            match target {
                FormatJobTarget::Opening { open_request_id } => {
                    ensure_open_route(&route)?;
                    let mut state = lock(&self.state)?;
                    let record = state.openings.get_mut(open_request_id).ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::InvalidAuthority,
                            "open-source",
                        )
                    })?;
                    if record.open_request_id != *open_request_id
                        || !record.route.can_bind(&route)
                        || record.prepared_sequence.is_some()
                    {
                        return Err(SelectedHostError::new(
                            SelectedHostErrorCode::OwnerMismatch,
                            "source-worker",
                        ));
                    }
                    record.route = OpeningRoute::Bound(Box::new(route.clone()));
                    (
                        Some(record.source()?.clone()),
                        owner_reference(OwnerKind::Open, &self.window_id, open_request_id)?,
                        None,
                        None,
                        Some(open_request_id.clone()),
                        true,
                    )
                }
                FormatJobTarget::Session { session_handle } => {
                    let mut state = lock(&self.state)?;
                    let mut session = state.session_mut(session_handle).ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::OwnerMismatch,
                            "session-handle",
                        )
                    })?;
                    if !session.route.connection.is_live() {
                        session.presentation.state = SessionPresentationState::Lost;
                    }
                    if session.presentation.state != SessionPresentationState::Live
                        || !same_worker_epoch(&session.route, &route)
                    {
                        return Err(SelectedHostError::new(
                            SelectedHostErrorCode::WorkerEpochFailed,
                            "session-epoch",
                        ));
                    }
                    let worker_session_id = session.worker_session_id.clone();
                    (
                        Some(session.source.clone()),
                        owner_reference(OwnerKind::Session, &self.window_id, &worker_session_id)?,
                        Some(worker_session_id),
                        Some(session_handle.clone()),
                        None,
                        false,
                    )
                }
                FormatJobTarget::Generation { generation_id } => (
                    None,
                    owner_reference(OwnerKind::Generation, &self.window_id, generation_id)?,
                    None,
                    None,
                    None,
                    false,
                ),
            };
        if source
            .as_ref()
            .and_then(DelegatedSource::connection_revision)
            .is_some_and(|revision| {
                lock(&self.state)
                    .ok()
                    .is_some_and(|state| state.revoked_connection_revisions.contains(revision))
            })
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        let query_settings = match (&route.declaration.query, query_settings) {
            (Some(_), Some(settings)) => Some(settings),
            (Some(query), None) => Some(default_query_settings_v1(query)),
            (None, None) => None,
            (None, Some(_)) => {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidCatalog,
                    "unexpected-query-settings",
                ));
            }
        };
        // Preparation retains exact local rights; only Submit delivers them.
        let (source_authority, source_descriptor) = match (opening, source.as_ref()) {
            (true, Some(source)) => Some(
                match source.prepare_open_grant(
                    &route.declaration,
                    Instant::now()
                        .checked_add(Duration::from_secs(
                            policy.values().open_read.open_deadline_seconds,
                        ))
                        .ok_or_else(|| {
                            SelectedHostError::new(
                                SelectedHostErrorCode::InvalidState,
                                "open-deadline",
                            )
                        })?,
                )? {
                    Some(prepared) => {
                        let (wire, descriptor) = prepared.into_parts();
                        (wire, Some(descriptor))
                    }
                    None => (source.wire()?, None),
                },
            ),
            _ => None,
        }
        .map_or((None, None), |(wire, descriptor)| (Some(wire), descriptor));
        // A Generate grant names the parent directory the Host holds open,
        // delivered the same way (ADR-0166); the Worker opens no path.
        let (output_authority, output_descriptor) = match generation.as_ref() {
            Some(authority) => {
                let mut wire = authority.wire.clone();
                // A confined Worker writes beneath the parent only under this
                // extension, issued for this Job alone (ADR-0167).
                wire.sandbox_extension = Some(
                    prisena_format_plugin_host::issue_read_write_extension(&authority.parent.path)
                        .map_err(|_| {
                            SelectedHostError::new(
                                SelectedHostErrorCode::InvalidAuthority,
                                "output-directory",
                            )
                        })?,
                );
                (
                    Some(wire),
                    Some(authority.parent.handle.try_clone().map_err(|_| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::InvalidAuthority,
                            "output-directory",
                        )
                    })?),
                )
            }
            None => (None, None),
        };
        let request = HostJobRequest {
            operation_key: route.declaration.operation_key.clone(),
            owner: owner.clone(),
            session_id: worker_session_id.clone(),
            private_request: private_payload.into_bytes(),
            source_reference: (!opening)
                .then(|| {
                    source
                        .as_ref()
                        .map(|source| source.source_reference().to_owned())
                })
                .flatten(),
            connection_revision: (!opening)
                .then(|| {
                    source
                        .as_ref()
                        .and_then(DelegatedSource::connection_revision)
                        .map(str::to_owned)
                })
                .flatten(),
            source_authority,
            output_authority,
        };
        let mut prepared = match query_settings.as_ref() {
            Some(settings) => {
                route
                    .connection
                    .prepare_query_job_with_policy(request, settings.clone(), policy)
            }
            None => route.connection.prepare_job_with_policy(request, policy),
        }?;
        if let Some(descriptor) = source_descriptor {
            prepared = match descriptor {
                crate::source_authority::PreparedLocalDescriptor::Plain(file) => {
                    prepared.with_source_descriptor(file)?
                }
                crate::source_authority::PreparedLocalDescriptor::Leased(lease) => {
                    prepared.with_source_lease(*lease)?
                }
            };
        }
        if let Some(descriptor) = output_descriptor {
            prepared = prepared.with_output_descriptor(descriptor)?;
        }
        // A prepared Job refused here was never submitted, so nothing on the
        // Worker needs fencing.
        let sequence = prepared.sequence();
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        if source
            .as_ref()
            .and_then(DelegatedSource::connection_revision)
            .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        if let Some(open_request_id) = open_request_id.as_deref()
            && state.openings.get(open_request_id).is_none_or(|record| {
                record.prepared_sequence.is_some()
                    || !record.route.is_bound_to(&route)
                    || record.source_reference
                        != source
                            .as_ref()
                            .map(DelegatedSource::source_reference)
                            .unwrap_or_default()
            })
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "opening-closed",
            ));
        }
        if let Some(authority) = generation.as_ref()
            && state.unfinished_generation.is_some()
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OperationInFlight,
                &authority.generation_id,
            ));
        }
        let capture = open_request_id
            .as_ref()
            .and_then(|id| state.openings.get(id))
            .and_then(|opening| opening.capture_session.clone());
        let hdfs_funding = open_request_id
            .as_ref()
            .and_then(|id| state.openings.get(id))
            .and_then(|opening| opening.hdfs_funding.clone());
        let host_job_id = mint_private_identity("job-handle")?;
        if let Some(funding) = &hdfs_funding {
            let open = open_request_id.as_deref().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "hdfs-open-funding")
            })?;
            let reference = source
                .as_ref()
                .map(DelegatedSource::source_reference)
                .unwrap_or_default();
            if !funding.matches_open(&self.window_id, open, reference) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "hdfs-open-funding",
                ));
            }
            funding.prepared(sequence, &route.connection)?;
        }
        if state
            .prepared
            .insert(
                sequence,
                PreparedRecord {
                    host_job_id,
                    route: route.clone(),
                    prepared,
                    worker_session_id,
                    session_handle,
                    open_request_id: open_request_id.clone(),
                    source,
                    query_settings,
                    job_policy_revision,
                    job_policy,
                    generation: generation.clone(),
                    capture,
                    hdfs_funding,
                },
            )
            .is_some()
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::CapacityExceeded,
                "submission",
            ));
        }
        if let Some(open_request_id) = open_request_id
            && let Some(opening) = state.openings.get_mut(&open_request_id)
        {
            opening.prepared_sequence = Some(sequence);
        }
        if let Some(authority) = generation {
            state.unfinished_generation = Some(authority.generation_id);
        }
        Ok(sequence)
    }

    /// Submit a prepared Job and answer with the Host Job id it now has.
    pub fn submit_prepared(&self, sequence: u64) -> Result<String, SelectedHostError> {
        self.ensure_open()?;
        // Taken out of the prepared records, so the prepared Job is submitted
        // once: the Worker does not deduplicate channel submissions.
        let record = {
            let mut state = lock(&self.state)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "window-closed",
                ));
            }
            let record = state.prepared.remove(&sequence).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "submission")
            })?;
            if let Err(error) = ensure_source_not_revoked(
                record.source.as_ref(),
                &state.revoked_connection_revisions,
            ) {
                Self::end_unfinished_generation(&mut state, &record);
                return Err(error);
            }
            record
        };
        if let Some(capture) = &record.capture {
            // Only the first Open hands the descriptor out. Published Session
            // reads use no remote authority, even after registry changes.
            capture.intent.current()?;
            if let Some(source) = &record.source {
                source.captured_copy_delivery_current()?;
            }
        }
        // Independent original custody is held before a Submit can possibly
        // leave Host and through every fallible result/record-install path.
        // Dropping channel_job alone establishes no HDFS Source retirement.
        let _hdfs_submission = record
            .hdfs_funding
            .as_ref()
            .map(|funding| funding.begin_submission(&record.prepared, &record.route.connection))
            .transpose()?;
        // The connection's Job channel (ADR-0168) accepts or refuses the
        // submission outright, so no outcome is left to look up.
        let channel_job = match record.route.connection.submit_on_channel(&record.prepared) {
            Ok(channel_job) => HostJobHold::ordinary(channel_job),
            Err(error) => {
                Self::end_unfinished_generation(&mut *lock(&self.state)?, &record);
                // A submit the Worker left unanswered failed the connection.
                return Err(match error {
                    WorkerConnectionError::ControlTimeout => WorkerConnectionError::WorkerLost,
                    error => error,
                }
                .into());
            }
        };
        let mut state = lock(&self.state)?;
        let revoked = record
            .source
            .as_ref()
            .and_then(DelegatedSource::connection_revision)
            .is_some_and(|revision| state.revoked_connection_revisions.contains(revision));
        let opening_closed = record
            .open_request_id
            .as_ref()
            .is_some_and(|open_request_id| !state.openings.contains_key(open_request_id));
        let copy_stop = record
            .open_request_id
            .as_ref()
            .and_then(|id| state.openings.get(id))
            .and_then(|opening| opening.capture_job.as_ref())
            .and_then(|job| job.check().err());
        if let Some(error) = copy_stop {
            drop(state);
            drop(channel_job);
            return Err(error);
        }
        if self.closed.load(Ordering::Acquire) || revoked || opening_closed {
            Self::end_unfinished_generation(&mut state, &record);
            drop(state);
            // Dropping the unrecorded handle releases its Job.
            drop(channel_job);
            return Err(SelectedHostError::new(
                if revoked {
                    SelectedHostErrorCode::PermissionDenied
                } else {
                    SelectedHostErrorCode::InvalidState
                },
                if revoked {
                    "connection-revoked"
                } else {
                    "window-closed"
                },
            ));
        }
        let worker_id = channel_job.job().job_id.clone();
        let result = Self::record_submission(&mut state, &record, channel_job);
        drop(state);
        if let (Ok(host_id), Some(worker_id)) = (&result, worker_id) {
            record.route.connection.bind_diagnostic_job(
                &worker_id,
                &self.window_id,
                host_id,
                record.route.declaration.class,
            );
        }
        result
    }

    /// A Generation request that will not run no longer holds its Window's
    /// one unfinished Generation.
    fn end_unfinished_generation(state: &mut WorkbenchState, record: &PreparedRecord) {
        if record.generation.as_ref().is_some_and(|generation| {
            state.unfinished_generation.as_deref() == Some(generation.generation_id.as_str())
        }) {
            state.unfinished_generation = None;
        }
    }

    pub fn submit_job(
        &self,
        operation_key: &str,
        target: &FormatJobTarget,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<String, SelectedHostError> {
        let sequence = self.prepare_job(operation_key, target, private_payload, policy)?;
        self.submit_prepared(sequence)
    }

    pub fn submit_session_query(
        &self,
        function_id: &str,
        session_handle: &str,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<String, SelectedHostError> {
        let sequence =
            self.prepare_session_query(function_id, session_handle, private_payload, policy)?;
        self.submit_prepared(sequence)
    }

    pub fn poll_job(&self, job_id: &str) -> Result<Option<JobSnapshot>, SelectedHostError> {
        self.poll_jobs(&[job_id.to_owned()])
            .pop()
            .expect("one reading per requested Job")
    }

    /// Read several of this Window's Jobs, one reading per requested Job in
    /// request order: the snapshot its Worker last pushed on the Job channel,
    /// without a call. A Job this Window does not track reads `Ok(None)`; a
    /// connection lost before the Job settled fails it, except that a
    /// generation's lost epoch settles its disposition.
    pub fn poll_jobs(
        &self,
        job_ids: &[String],
    ) -> Vec<Result<Option<JobSnapshot>, SelectedHostError>> {
        let records = match self
            .ensure_open()
            .and_then(|()| lock(&self.state))
            .and_then(|state| {
                job_ids
                    .iter()
                    .map(|job_id| state.job(job_id).map(|job| job.copy_for(self)).transpose())
                    .collect::<Result<Vec<_>, SelectedHostError>>()
            }) {
            Ok(records) => records,
            Err(error) => return job_ids.iter().map(|_| Err(error.clone())).collect(),
        };
        job_ids
            .iter()
            .zip(records)
            .map(|(job_id, record)| {
                let Some(record) = record else {
                    return Ok(None);
                };
                match record.channel_job.current() {
                    Ok(snapshot) => self.apply_polled_snapshot(job_id, &record, snapshot),
                    Err(error) => self.apply_poll_failure(job_id, &record, error),
                }
            })
            .collect()
    }

    fn apply_poll_failure(
        &self,
        job_id: &str,
        record: &JobRecord,
        error: WorkerConnectionError,
    ) -> Result<Option<JobSnapshot>, SelectedHostError> {
        if record.generation.is_none()
            || !matches!(
                error,
                WorkerConnectionError::WorkerLost | WorkerConnectionError::ProtocolFailure
            )
        {
            return Err(error.into());
        }
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        if !state.job_contains(job_id)
            || record
                .source
                .as_ref()
                .and_then(DelegatedSource::connection_revision)
                .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "source-fenced",
            ));
        }
        let mut job = state.job_mut(job_id).expect("Job presence was checked");
        let snapshot = generation_worker_loss_snapshot(
            job.last_snapshot.as_ref(),
            job.generation_publication_fenced,
            job_id,
        );
        job.settled = true;
        job.last_snapshot = Some(snapshot.clone());
        drop(job);
        if record.generation.as_ref().is_some_and(|generation| {
            state.unfinished_generation.as_deref() == Some(generation.generation_id.as_str())
        }) {
            state.unfinished_generation = None;
        }
        Ok(Some(snapshot))
    }

    fn apply_polled_snapshot(
        &self,
        job_id: &str,
        record: &JobRecord,
        mut snapshot: Option<JobSnapshot>,
    ) -> Result<Option<JobSnapshot>, SelectedHostError> {
        if let Some(snapshot) = &snapshot {
            validate_worker_snapshot(record, snapshot)?;
        }
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        if !state.job_contains(job_id)
            || record
                .source
                .as_ref()
                .and_then(DelegatedSource::connection_revision)
                .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "source-fenced",
            ));
        }
        if let Some(snapshot) = &snapshot
            && let Some(mut job) = state.job_mut(job_id)
        {
            job.observe(snapshot);
        }
        if snapshot.as_ref().is_some_and(snapshot_is_terminal)
            && record.generation.as_ref().is_some_and(|generation| {
                state.unfinished_generation.as_deref() == Some(generation.generation_id.as_str())
            })
        {
            state.unfinished_generation = None;
        }
        if let Some(snapshot) = &mut snapshot {
            snapshot.job = Some(JobReference {
                job_id: Some(job_id.into()),
            });
        }
        Ok(snapshot)
    }

    /// The Worker binding of one of this Window's Jobs: the exact connection
    /// epoch whose Job channel carries it. `None` once the Window no longer
    /// tracks the Job.
    pub fn job_worker(&self, job_id: &str) -> Option<WorkerPresentationBinding> {
        let state = self.state.lock().ok()?;
        state.job(job_id).map(|job| job.route.worker.clone())
    }

    /// What wakes a watch of this Window's Jobs on `worker`: the count of
    /// snapshots that connection's Job channel delivered, which changes when
    /// the Worker pushes one and when the channel ends. `None` once the
    /// Window tracks nothing on that connection.
    pub fn worker_job_changes(
        &self,
        worker: &WorkerPresentationBinding,
    ) -> Option<prisena_format_plugin_host::NativeJobChangesReceiver> {
        let state = self.state.lock().ok()?;
        state
            .jobs()
            .find_map(|job| {
                (&job.route.worker == worker).then(|| job.route.connection.job_changes())
            })
            .or_else(|| {
                state
                    .prepared
                    .values()
                    .find(|record| &record.route.worker == worker)
                    .map(|record| record.route.connection.job_changes())
            })
    }

    /// Cumulative two-lane socket bytes of the owning plugin process. A
    /// running plugin may have several Jobs, so these totals are never
    /// attributed to one Job merely because it supplied the lookup handle.
    pub fn wire_counts_for_job(
        &self,
        job_id: &str,
    ) -> Result<Option<(String, WorkerWireCounts)>, SelectedHostError> {
        self.ensure_open()?;
        Ok(lock(&self.state)?.job(job_id).map(|job| {
            (
                job.route.worker.worker_group_id.clone(),
                job.route.connection.wire_counts(),
            )
        }))
    }

    pub fn begin_credential_resolution(
        &self,
        job_id: &str,
    ) -> Result<Option<PendingCredentialResolution>, SelectedHostError> {
        let Some(snapshot) = self.poll_job(job_id)? else {
            return Ok(None);
        };
        self.credential_resolution_for(job_id, &snapshot)
    }

    /// The current credential request one reading of `job_id` carries, claimed
    /// once per readiness nonce. Old or already answered readings are `None`.
    pub fn credential_resolution_for(
        &self,
        job_id: &str,
        snapshot: &JobSnapshot,
    ) -> Result<Option<PendingCredentialResolution>, SelectedHostError> {
        let Some(request) = snapshot.credential_request.clone() else {
            return Ok(None);
        };
        let readiness_nonce = request
            .readiness_nonce
            .filter(|value| valid_id(value))
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidIdentity, "credential-ready")
            })?;
        let source_reference = request
            .source_reference
            .filter(|value| valid_id(value))
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidIdentity, "source-reference")
            })?;
        let connection_revision = request
            .connection_revision
            .filter(|value| valid_id(value))
            .ok_or_else(|| {
                SelectedHostError::new(
                    SelectedHostErrorCode::InvalidIdentity,
                    "connection-revision",
                )
            })?;
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire)
            || state
                .revoked_connection_revisions
                .contains(&connection_revision)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        let mut job = state.job_mut(job_id).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "credential-job")
        })?;
        let source = job.source.as_ref().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "credential-source")
        })?;
        if source.source_reference() != source_reference
            || source.connection_revision() != Some(connection_revision.as_str())
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "credential-source",
            ));
        }
        if job.credential_readiness.claimed(&readiness_nonce)
            || job
                .channel_job
                .snapshot()
                .and_then(|snapshot| snapshot.credential_request)
                .and_then(|request| request.readiness_nonce)
                .as_deref()
                != Some(readiness_nonce.as_str())
        {
            return Ok(None);
        }
        let intent = source.credential_intent().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "credential-source")
        })?;
        job.credential_readiness = CredentialReadiness::Resolving(readiness_nonce.clone());
        Ok(Some(PendingCredentialResolution {
            job_id: job_id.into(),
            worker_job_id: job.worker_job_id.clone(),
            readiness_nonce,
            source_reference,
            connection_revision,
            intent,
            route: job.route.clone(),
        }))
    }

    pub fn supply_resolved_credentials(
        &self,
        pending: PendingCredentialResolution,
        lease: AccessLease,
    ) -> Result<AckDisposition, SelectedHostError> {
        let source = self.validate_pending_credential(&pending)?;
        let resolved = source.resolve_credential(&lease)?;
        self.supply_credential_request(
            pending,
            CredentialAvailability::Available,
            Some(resolved),
            None,
        )
    }

    pub fn supply_unavailable_credentials(
        &self,
        pending: PendingCredentialResolution,
        unavailable_code: &str,
    ) -> Result<AckDisposition, SelectedHostError> {
        if !valid_id(unavailable_code) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "credential-availability",
            ));
        }
        self.validate_pending_credential(&pending)?;
        self.supply_credential_request(
            pending,
            CredentialAvailability::Unavailable,
            None,
            Some(unavailable_code.into()),
        )
    }

    fn validate_pending_credential(
        &self,
        pending: &PendingCredentialResolution,
    ) -> Result<DelegatedSource, SelectedHostError> {
        self.ensure_open()?;
        let state = lock(&self.state)?;
        if state
            .revoked_connection_revisions
            .contains(&pending.connection_revision)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        let job = state.job(&pending.job_id).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "credential-job")
        })?;
        if !same_worker_epoch(&job.route, &pending.route)
            || job.worker_job_id != pending.worker_job_id
            || job.credential_readiness.resolving_nonce() != Some(pending.readiness_nonce.as_str())
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "credential-readiness",
            ));
        }
        let source = job.source.clone().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "credential-source")
        })?;
        if source.source_reference() != pending.source_reference
            || source.connection_revision() != Some(pending.connection_revision.as_str())
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "credential-source",
            ));
        }
        Ok(source)
    }

    fn supply_credential_request(
        &self,
        pending: PendingCredentialResolution,
        availability: CredentialAvailability,
        resolved: Option<ResolvedCredential>,
        unavailable_code: Option<String>,
    ) -> Result<AckDisposition, SelectedHostError> {
        self.validate_pending_credential(&pending)?;
        let request = SupplyCredentialsRequest {
            context: None,
            job: Some(JobReference {
                job_id: Some(pending.worker_job_id.clone()),
            }),
            readiness_nonce: Some(pending.readiness_nonce.clone()),
            source_reference: Some(pending.source_reference.clone()),
            connection_revision: Some(pending.connection_revision.clone()),
            credential_generation: (availability == CredentialAvailability::Available)
                .then(|| mint_private_identity("generation"))
                .transpose()?,
            availability: availability as i32,
            material: resolved.map(|resolved| resolved.material),
            unavailable_code,
        };
        let record = lock(&self.state)?
            .job(&pending.job_id)
            .map(|job| job.copy_for(self))
            .transpose()?
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "credential-job")
            })?;
        let disposition = record.channel_job.supply_credentials(request)?;
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        if state
            .revoked_connection_revisions
            .contains(&pending.connection_revision)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        if let Some(mut job) = state.job_mut(&pending.job_id)
            && job.credential_readiness.resolving_nonce() == Some(pending.readiness_nonce.as_str())
        {
            job.credential_readiness = CredentialReadiness::Answered(pending.readiness_nonce);
        }
        Ok(disposition)
    }

    pub fn cancel_job(&self, job_id: &str) -> Result<AckDisposition, SelectedHostError> {
        {
            let state = lock(&self.state)?;
            if !state.job_contains(job_id)
                && let Some(copy) = state
                    .openings
                    .values()
                    .filter_map(|record| record.capture_job.as_ref())
                    .find(|job| job.job_id() == job_id && !job.handed_off())
            {
                copy.stop(StopReason::Cancelled);
                return Ok(AckDisposition::Accepted);
            }
        }
        let record = lock(&self.state)?
            .job(job_id)
            .map(|job| job.copy_for(self))
            .transpose()?
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?;
        let disposition = record.channel_job.cancel()?;
        if disposition == AckDisposition::Fenced && record.generation.is_some() {
            let mut state = lock(&self.state)?;
            if let Some(mut job) = state.job_mut(job_id) {
                job.generation_publication_fenced = true;
            }
        }
        Ok(disposition)
    }

    /// Forget this Window's Jobs on one Worker connection epoch that have
    /// nothing left to settle: terminal, with a result that was acknowledged,
    /// discarded, attached, never produced or left unclaimed past the Job's
    /// frozen `unclaimed_result_seconds`. A result still waiting for
    /// acknowledgement keeps its Job. Returns how many were forgotten.
    pub fn forget_settled_jobs(
        &self,
        worker: &WorkerPresentationBinding,
    ) -> Result<usize, SelectedHostError> {
        self.forget_settled_jobs_at(worker, Instant::now())
    }

    fn forget_settled_jobs_at(
        &self,
        worker: &WorkerPresentationBinding,
        now: Instant,
    ) -> Result<usize, SelectedHostError> {
        let mut state = lock(&self.state)?;
        let before = state.job_count();
        let unattached = state
            .openings
            .iter()
            .filter(|(_, opening)| opening.capture_intent.is_some())
            .map(|(id, _)| id.clone())
            .collect::<BTreeSet<_>>();
        let mut copies = Vec::new();
        state.jobs.retain(|_, job| {
            let keep = job.route.worker != *worker || !job.settled_at(now);
            if !keep
                && job
                    .open_request_id
                    .as_ref()
                    .is_some_and(|id| unattached.contains(id))
                && job.capture.is_some()
            {
                copies.push(job.clone());
            }
            keep
        });
        let mut forgotten = before - state.job_count();
        drop(state);
        for job in copies {
            self.release_unattached_copy(job);
        }
        forgotten += self.forget_native_settled_jobs(Some(worker), now)?;
        Ok(forgotten)
    }

    pub fn fetch_result(&self, job_id: &str) -> Result<Option<HostJobResult>, SelectedHostError> {
        self.ensure_open()?;
        if lock(&self.state)?.requires_native_output_custody(job_id) {
            return Err(hdfs_open_funding::native_scalar_error(
                SelectedHostErrorCode::InvalidAuthority,
            ));
        }

        {
            let state = lock(&self.state)?;
            if state.job(job_id).is_some_and(|job| job.result_settled) {
                return Ok(None);
            }
            if let Some(job) = state.job(job_id)
                && let Some(result) = &job.fetched_result
            {
                ensure_source_not_revoked(
                    job.source.as_ref(),
                    &state.revoked_connection_revisions,
                )?;
                return Ok(Some(result.clone()));
            }
        }
        let Some(snapshot) = self.poll_job(job_id)? else {
            return Ok(None);
        };
        let Some(reference) = snapshot.result else {
            return Ok(None);
        };
        let record = lock(&self.state)?
            .job(job_id)
            .map(|job| job.copy_for(self))
            .transpose()?
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?;
        if record.route.declaration.class == OperationClassV1::Generation
            && prisena_format_plugin_contract::grpc_wire::GenerationOutputDisposition::try_from(
                snapshot.generation_output_disposition,
            )
            .ok()
                != Some(
                    prisena_format_plugin_contract::grpc_wire::GenerationOutputDisposition::Published,
                )
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "generation-publication",
            ));
        }
        let published_session_id = reference
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.clone());
        match (
            record.route.declaration.class,
            published_session_id.as_deref(),
        ) {
            (OperationClassV1::Open, Some(session_id)) if valid_id(session_id) => {
                let mut state = lock(&self.state)?;
                ensure_live_opening(&state, &record, job_id)?;
                reserve_pending_publication(&mut state, &record.route, session_id, job_id)?;
            }
            (OperationClassV1::Open, None) | (_, Some(_)) => {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidIdentity,
                    "published-session",
                ));
            }
            _ => {}
        }
        let result = record
            .route
            .connection
            .fetch_result(reference)
            .map_err(SelectedHostError::from)?;
        validate_worker_result_reference(&record, &result.reference)
            .map_err(|_| worker_identity_failure(&record.route, "worker-result-reference"))?;
        let mut state = lock(&self.state)?;
        if state.settlement_receipts.entries.contains_key(job_id)
            || state.job(job_id).is_some_and(|job| job.result_settled)
        {
            // A fetch that started before settlement cannot reinstall bytes
            // after the receiving owner has acknowledged them.
            return Ok(None);
        }
        let source_revoked = record
            .source
            .as_ref()
            .and_then(DelegatedSource::connection_revision)
            .is_some_and(|revision| state.revoked_connection_revisions.contains(revision));
        let opening_closed = record.route.declaration.class == OperationClassV1::Open
            && ensure_live_opening(&state, &record, job_id).is_err();
        if self.closed.load(Ordering::Acquire)
            || source_revoked
            || opening_closed
            || !state.job_contains(job_id)
        {
            if let Some(session_id) = published_session_id.as_deref() {
                remove_pending_publication(&mut state, &record.route, session_id, job_id);
            }
            drop(state);
            let channel_job = record.channel_job.clone();
            let reference = result.reference.clone();
            std::thread::spawn(move || {
                let _ = channel_job.discard_result(reference);
            });
            return Err(SelectedHostError::new(
                if source_revoked {
                    SelectedHostErrorCode::PermissionDenied
                } else {
                    SelectedHostErrorCode::InvalidState
                },
                if source_revoked {
                    "connection-revoked"
                } else {
                    "opening-closed"
                },
            ));
        }
        let mut job = state.job_mut(job_id).expect("Job presence was checked");
        if job.result_settled {
            return Ok(None);
        }
        if let Some(existing) = &job.fetched_result {
            // A concurrent repeated fetch carries the same validated result;
            // do not reset another claimant's validation/settlement state.
            return Ok(Some(existing.clone()));
        }
        job.fetched_result = Some(result.clone());
        job.result_validated = false;
        Ok(Some(result))
    }

    /// Fetch chunk `ordinal` of the fetched result's evidence segment
    /// (ADR-0181) and hand it to its owner without keeping it. Chunks follow
    /// the Results object, whose Run envelope must correlate first; they go
    /// in order, one at a time and each once, and the last is returned only
    /// once the whole segment matches its reference's length and SHA-256 (a
    /// Worker that sent another segment fails its connection, as any
    /// malformed result does). A chunk that cannot be delivered ends the
    /// delivery without discarding the result, so its Results stay
    /// claimable; there is no retry. A settled, settling or forgotten Job
    /// reads `Ok(None)`, and so does a chunk that returns after its result
    /// settled. Settlement never waits behind a chunk: this takes neither
    /// the settlement gate nor the state lock across the transfer.
    pub fn fetch_evidence_chunk(
        &self,
        job_id: &str,
        ordinal: u32,
    ) -> Result<Option<HostEvidenceChunk>, SelectedHostError> {
        self.ensure_open()?;
        let validated = {
            let state = lock(&self.state)?;
            let Some(job) = state.job(job_id) else {
                return Ok(None);
            };
            if job.result_settled || job.settlement_in_flight {
                return Ok(None);
            }
            if job.fetched_result.is_none() {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "result-not-fetched",
                ));
            }
            job.result_validated
        };
        if !validated {
            // No evidence flows for a Run that does not correlate.
            self.validate_fetched_result(job_id)?;
        }
        let (route, reference, worker_job_id) = {
            let mut state = lock(&self.state)?;
            let Some(job) = state.job(job_id) else {
                return Ok(None);
            };
            if job.result_settled || job.settlement_in_flight {
                return Ok(None);
            }
            ensure_source_not_revoked(job.source.as_ref(), &state.revoked_connection_revisions)?;
            let reference = job
                .fetched_result
                .as_ref()
                .map(|result| result.reference.clone())
                .ok_or_else(|| {
                    SelectedHostError::new(
                        SelectedHostErrorCode::OwnerMismatch,
                        "result-not-fetched",
                    )
                })?;
            let segment = reference.evidence_segment.clone().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidState, "evidence-segment")
            })?;
            drop(job);
            let mut job = state.job_mut(job_id).expect("Job presence was checked");
            let delivery = job
                .evidence
                .get_or_insert_with(|| EvidenceDelivery::new(segment));
            if delivery.interrupted {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "evidence-interrupted",
                ));
            }
            if delivery.in_flight || ordinal != delivery.next_ordinal {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::RequestConflict,
                    "evidence-chunk-order",
                ));
            }
            delivery.in_flight = true;
            (job.route.clone(), reference, job.worker_job_id.clone())
        };
        let fetched = route.connection.fetch_evidence_chunk(reference, ordinal);
        let mut state = lock(&self.state)?;
        let source_revoked = state.job(job_id).is_some_and(|job| {
            ensure_source_not_revoked(job.source.as_ref(), &state.revoked_connection_revisions)
                .is_err()
        });
        let Some(mut job) = state.job_mut(job_id) else {
            return Ok(None);
        };
        let settled = job.result_settled || job.settlement_in_flight;
        let Some(delivery) = job.evidence.as_mut() else {
            return Ok(None);
        };
        delivery.in_flight = false;
        // A chunk that returns after its result settled reaches no owner.
        if self.closed.load(Ordering::Acquire) || settled {
            return Ok(None);
        }
        let bytes = match fetched {
            Ok(bytes) if !source_revoked => bytes,
            Ok(_) => {
                delivery.interrupted = true;
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::PermissionDenied,
                    "connection-revoked",
                ));
            }
            Err(error) => {
                delivery.interrupted = true;
                return Err(error.into());
            }
        };
        let final_chunk = match delivery.accept(&bytes) {
            Ok(final_chunk) => final_chunk,
            Err(EvidenceDeliveryFault::SegmentMismatch) => {
                drop(job);
                drop(state);
                return Err(worker_identity_failure(&route, "worker-evidence-segment"));
            }
        };
        Ok(Some(HostEvidenceChunk {
            worker_job_id,
            ordinal,
            offset: u64::from(ordinal) * EVIDENCE_CHUNK_BYTES,
            bytes,
            final_chunk,
        }))
    }

    pub fn validate_fetched_result(&self, job_id: &str) -> Result<(), SelectedHostError> {
        let mut state = lock(&self.state)?;
        let source = state
            .job(job_id)
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?
            .source
            .clone();
        ensure_source_not_revoked(source.as_ref(), &state.revoked_connection_revisions)?;
        let job = state
            .job(job_id)
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?;
        let result = job.fetched_result.as_ref().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "result-not-fetched")
        })?;
        if job.route.declaration.class == OperationClassV1::EngineExecution {
            let query = job.route.declaration.query.as_ref().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidCatalog, "query-declaration")
            })?;
            let envelope = result.query_run.as_ref().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidCatalog, "query-run-envelope")
            })?;
            let session_handle = job.session_handle.as_deref().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "query-session")
            })?;
            let session = state.session(session_handle).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
            })?;
            if !same_worker_epoch(&session.route, &job.route)
                || envelope.run_id != job.worker_job_id
                || job.query_settings.as_ref() != Some(&envelope.settings)
                || job.job_policy != envelope.job_policy
                || validate_query_run_envelope_v1(
                    envelope,
                    query,
                    &job.route.declaration.operation_key,
                    &job.route.declaration.function_id,
                    &job.route.worker.worker_group_id,
                    job.route.connection.process_epoch().ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::WorkerEpochFailed,
                            "worker-epoch",
                        )
                    })?,
                    &session.target_kind,
                    // A failed or canceled Run's result is its evidence alone.
                    match job
                        .last_snapshot
                        .as_ref()
                        .and_then(|snapshot| JobState::try_from(snapshot.state).ok())
                    {
                        Some(JobState::Failed) => QueryRunTerminalV1::Failed,
                        Some(JobState::Canceled) => QueryRunTerminalV1::Canceled,
                        _ => QueryRunTerminalV1::Succeeded,
                    },
                )
                .is_err()
            {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "query-run-correlation",
                ));
            }
            // A failed or canceled Run's result is its partial evidence
            // alone, beside an empty Results object (ADR-0181).
            let interrupted = job.last_snapshot.as_ref().is_some_and(|snapshot| {
                matches!(
                    JobState::try_from(snapshot.state),
                    Ok(JobState::Failed | JobState::Canceled)
                )
            });
            if interrupted
                && (result.reference.encoded_bytes != 0
                    || !result.private_result.is_empty()
                    || result.reference.evidence_segment.is_none())
            {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "query-run-state",
                ));
            }
        } else if result.query_run.is_some() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidCatalog,
                "unexpected-query-run",
            ));
        }
        if job.route.declaration.class == OperationClassV1::Generation {
            let authority = job.generation.as_ref().ok_or_else(|| {
                SelectedHostError::new(
                    SelectedHostErrorCode::InvalidAuthority,
                    "generation-authority",
                )
            })?;
            let envelope = result.generation_result.as_ref().ok_or_else(|| {
                SelectedHostError::new(
                    SelectedHostErrorCode::InvalidCatalog,
                    "generation-result-envelope",
                )
            })?;
            if envelope.output_disposition != GenerationOutputDispositionV1::Published
                || envelope.job_policy_revision != job.job_policy_revision
                || envelope.job_policy != job.job_policy
                || job.last_snapshot.as_ref().is_none_or(|snapshot| {
                    snapshot.job_policy_revision.as_deref()
                        != Some(envelope.job_policy_revision.as_str())
                        || snapshot.admission_policy_revision.as_deref()
                            != Some(envelope.admission_policy_revision.as_str())
                })
                || validate_generation_result_envelope_v1(
                    envelope,
                    &job.route.declaration.operation_key,
                    &job.route.declaration.function_id,
                    &job.route.worker.worker_group_id,
                    job.route.connection.process_epoch().ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::WorkerEpochFailed,
                            "worker-epoch",
                        )
                    })?,
                    &authority.generation_id,
                    &authority.authority_id,
                    &authority.child_name,
                )
                .is_err()
            {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "generation-result-correlation",
                ));
            }
            validate_published_generation(authority, envelope)?;
        } else if result.generation_result.is_some() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidCatalog,
                "unexpected-generation-result",
            ));
        }
        drop(job);
        state
            .job_mut(job_id)
            .expect("Job presence was checked")
            .result_validated = true;
        Ok(())
    }

    /// Accept a result only after its private format decoder has succeeded.
    /// Open receipt and Host Session Attachment are one idempotent native step.
    pub fn accept_decoded_result(
        &self,
        job_id: &str,
        reference: ResultReference,
    ) -> Result<FormatResultReceipt, SelectedHostError> {
        self.settle_result_reference(job_id, reference, true)
    }

    /// Settle by the Window-owned Host id. Receipt replay is independent of
    /// Worker liveness and of the Window forgetting the Job; payload fetch is
    /// not.
    pub fn settle_job_result(
        &self,
        job_id: &str,
        acknowledge: bool,
    ) -> Result<FormatResultReceipt, SelectedHostError> {
        self.ensure_open()?;
        if lock(&self.state)?.requires_native_output_custody(job_id) {
            return Err(hdfs_open_funding::native_scalar_error(
                SelectedHostErrorCode::InvalidAuthority,
            ));
        }

        let reference = {
            let mut state = lock(&self.state)?;
            if let Some(receipt) =
                cached_settlement(&mut state, job_id, None, acknowledge, Instant::now())?
            {
                return Ok(receipt);
            }
            let Some(job) = state.job(job_id) else {
                return Ok(unavailable_receipt());
            };
            if job.result_settled {
                return Ok(unavailable_receipt());
            }
            job.fetched_result
                .as_ref()
                .map(|result| result.reference.clone())
                .or_else(|| {
                    job.last_snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.result.clone())
                })
        };
        let reference = match reference {
            Some(reference) => reference,
            None => match self.poll_job(job_id)?.and_then(|snapshot| snapshot.result) {
                Some(reference) => reference,
                None => return Ok(unavailable_receipt()),
            },
        };
        self.settle_result_reference(job_id, reference, acknowledge)
    }

    fn settle_result_reference(
        &self,
        job_id: &str,
        reference: ResultReference,
        acknowledge: bool,
    ) -> Result<FormatResultReceipt, SelectedHostError> {
        self.ensure_open()?;
        if lock(&self.state)?.requires_native_output_custody(job_id) {
            return Err(hdfs_open_funding::native_scalar_error(
                SelectedHostErrorCode::InvalidAuthority,
            ));
        }

        let gate = {
            let mut state = lock(&self.state)?;
            if let Some(receipt) = cached_settlement(
                &mut state,
                job_id,
                Some(&reference),
                acknowledge,
                Instant::now(),
            )? {
                return Ok(receipt);
            }
            let Some(job) = state.job(job_id) else {
                return Ok(unavailable_receipt());
            };
            Arc::clone(&job.settlement_gate)
        };
        let _settling = lock(&gate)?;
        let connection_revision = {
            let mut state = lock(&self.state)?;
            if let Some(receipt) = cached_settlement(
                &mut state,
                job_id,
                Some(&reference),
                acknowledge,
                Instant::now(),
            )? {
                return Ok(receipt);
            }
            let Some(job) = state.job(job_id) else {
                return Ok(unavailable_receipt());
            };
            if job.result_settled {
                return Ok(unavailable_receipt());
            }
            validate_worker_result_reference(&job, &reference)?;
            ensure_source_not_revoked(job.source.as_ref(), &state.revoked_connection_revisions)?;
            let revision = job
                .source
                .as_ref()
                .and_then(DelegatedSource::connection_revision)
                .map(str::to_owned);
            drop(job);
            state
                .job_mut(job_id)
                .expect("Job was checked")
                .settlement_in_flight = true;
            revision
        };
        let outcome = if acknowledge {
            self.accept_decoded_result_native(job_id, reference.clone())
        } else {
            self.discard_result_native(job_id, reference.clone())
                .map(|disposition| FormatResultReceipt {
                    disposition,
                    attachment: None,
                    published_generation: None,
                })
        };
        let mut state = lock(&self.state)?;
        if let Some(mut job) = state.job_mut(job_id) {
            job.settlement_in_flight = false
        }
        let receipt = outcome?;
        self.ensure_open()?;
        // Native acceptance already checked the source under the state lock
        // and committed its attachment/binding before returning this receipt.
        // A later revocation must not undo that first acknowledgement here:
        // withholding an already-attached Open would orphan its handle. This
        // step records the committed outcome; a new receipt-replay request
        // performs its own current revocation check in cached_settlement.
        let identity = SettledResultIdentity::of(&reference);
        let accounted_bytes =
            settlement_metadata_bytes(job_id, &identity, &receipt, connection_revision.as_deref());
        state.settlement_receipts.insert(
            job_id.into(),
            SettledResult {
                identity,
                acknowledge,
                receipt: receipt.clone(),
                connection_revision,
                settled_at: Instant::now(),
                accounted_bytes,
            },
        );
        if let Some(mut job) = state.job_mut(job_id) {
            job.fetched_result = None;
            job.evidence = None;
            job.result_validated = false;
            job.result_settled = true;
            job.settled = true;
        }
        drop(state);
        self.forget_settled_job(job_id)?;
        Ok(receipt)
    }

    fn accept_decoded_result_native(
        &self,
        job_id: &str,
        reference: ResultReference,
    ) -> Result<FormatResultReceipt, SelectedHostError> {
        let class = lock(&self.state)?
            .job(job_id)
            .map(|job| job.route.declaration.class)
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?;
        if class == OperationClassV1::Open {
            self.attach_open_result(job_id, reference)
        } else if class == OperationClassV1::Generation {
            self.attach_generation_result(job_id, reference)
        } else {
            self.validate_fetched_result(job_id)?;
            let disposition = self.acknowledge_result_native(job_id, reference)?;
            Ok(FormatResultReceipt {
                disposition,
                attachment: None,
                published_generation: None,
            })
        }
    }

    fn attach_generation_result(
        &self,
        job_id: &str,
        reference: ResultReference,
    ) -> Result<FormatResultReceipt, SelectedHostError> {
        self.ensure_open()?;
        self.validate_fetched_result(job_id)?;
        let binding =
            {
                let mut state = lock(&self.state)?;
                if let Some(current) = &state.published_generation
                    && current.binding.job_id == job_id
                {
                    Some(current.binding.clone())
                } else {
                    let job = state
                        .job(job_id)
                        .map(|job| job.copy_for(self))
                        .transpose()?
                        .ok_or_else(|| {
                            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job")
                        })?;
                    let result = job.fetched_result.as_ref().ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::OwnerMismatch,
                            "result-not-fetched",
                        )
                    })?;
                    if result.reference != reference {
                        return Err(SelectedHostError::new(
                            SelectedHostErrorCode::OwnerMismatch,
                            "result-reference",
                        ));
                    }
                    let authority = job.generation.as_ref().ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::InvalidAuthority,
                            "generation-authority",
                        )
                    })?;
                    let envelope = result.generation_result.as_ref().ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::InvalidCatalog,
                            "generation-result-envelope",
                        )
                    })?;
                    if state.published_generation.as_ref().is_some_and(|current| {
                        current.request_sequence > authority.request_sequence
                    }) {
                        None
                    } else {
                        let published = build_published_generation_record(
                            job_id,
                            &job.route.worker,
                            authority,
                            envelope,
                        )?;
                        let binding = published.binding.clone();
                        // The native binding becomes Current before result receipt. A
                        // timeout or lost acknowledgement cannot orphan published data.
                        state.published_generation = Some(published);
                        Some(binding)
                    }
                }
            };
        let disposition = self.acknowledge_result_native(job_id, reference)?;
        Ok(FormatResultReceipt {
            disposition,
            attachment: None,
            published_generation: binding,
        })
    }

    fn attach_open_result(
        &self,
        job_id: &str,
        reference: ResultReference,
    ) -> Result<FormatResultReceipt, SelectedHostError> {
        self.ensure_open()?;
        let (record, worker_session_id, session_handle) = {
            let mut state = lock(&self.state)?;
            let record = state
                .job(job_id)
                .map(|job| job.copy_for(self))
                .transpose()?
                .ok_or_else(|| {
                    SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job")
                })?;
            if let Some(session) = state.sessions().find(|session| {
                session.opening_job_id == job_id && same_worker_epoch(&session.route, &record.route)
            }) {
                if session.route.declaration.class != OperationClassV1::Open {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::OwnerMismatch,
                        "session-attachment",
                    ));
                }
                return Ok(FormatResultReceipt {
                    disposition: AckDisposition::AlreadyApplied,
                    attachment: Some(session.presentation.attachment.clone()),
                    published_generation: None,
                });
            }
            if record.route.declaration.class != OperationClassV1::Open {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "open-attachment",
                ));
            }
            ensure_source_not_revoked(record.source.as_ref(), &state.revoked_connection_revisions)?;
            ensure_live_opening(&state, &record, job_id)?;
            let result = record.fetched_result.as_ref().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "result-not-fetched")
            })?;
            if result.reference != reference {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "result-reference",
                ));
            }
            let worker_session_id = reference
                .published_session
                .as_ref()
                .and_then(|session| session.session_id.clone())
                .filter(|session_id| valid_id(session_id))
                .ok_or_else(|| {
                    SelectedHostError::new(
                        SelectedHostErrorCode::InvalidIdentity,
                        "published-session",
                    )
                })?;
            reserve_pending_publication(&mut state, &record.route, &worker_session_id, job_id)?;
            let session_handle = match state
                .job(job_id)
                .and_then(|job| job.pending_session_handle.clone())
            {
                Some(handle) => handle,
                None => {
                    let handle = mint_private_identity("session-handle")?;
                    state
                        .job_mut(job_id)
                        .expect("Job presence was checked")
                        .pending_session_handle = Some(handle.clone());
                    handle
                }
            };
            (record, worker_session_id, session_handle)
        };

        let disposition = record.channel_job.acknowledge_result(reference.clone())?;
        if !matches!(
            disposition,
            AckDisposition::Claimed | AckDisposition::AlreadyApplied
        ) {
            let mut state = lock(&self.state)?;
            remove_pending_publication(&mut state, &record.route, &worker_session_id, job_id);
            if let Some(mut job) = state.job_mut(job_id) {
                job.pending_session_handle = None;
            }
            return Ok(FormatResultReceipt {
                disposition,
                attachment: None,
                published_generation: None,
            });
        }

        let mut release_new_session = false;
        let attachment = {
            let mut state = lock(&self.state)?;
            if let Some(session) = state.sessions().find(|session| {
                session.opening_job_id == job_id && same_worker_epoch(&session.route, &record.route)
            }) {
                return Ok(FormatResultReceipt {
                    disposition: AckDisposition::AlreadyApplied,
                    attachment: Some(session.presentation.attachment.clone()),
                    published_generation: None,
                });
            }
            let opening = record
                .open_request_id
                .as_ref()
                .and_then(|open_request_id| state.openings.get(open_request_id));
            let valid_destination = !self.closed.load(Ordering::Acquire)
                && opening.as_ref().is_some_and(|opening| {
                    opening.job_id.as_deref() == Some(job_id)
                        && opening.route.is_bound_to(&record.route)
                        && record.source.as_ref().is_some_and(|source| {
                            source.source_reference() == opening.source_reference
                        })
                })
                && state.job(job_id).is_some_and(|job| {
                    job.pending_session_handle.as_deref() == Some(session_handle.as_str())
                })
                && !state.revoked_connection_revisions.contains(
                    record
                        .source
                        .as_ref()
                        .and_then(DelegatedSource::connection_revision)
                        .unwrap_or_default(),
                );
            if !valid_destination
                || state.session_contains(&session_handle)
                || session_identity_conflicts(&state, &record.route, &worker_session_id, job_id)
            {
                remove_pending_publication(&mut state, &record.route, &worker_session_id, job_id);
                if let Some(mut job) = state.job_mut(job_id) {
                    job.pending_session_handle = None;
                }
                release_new_session = true;
                None
            } else {
                let source = record.source.clone().ok_or_else(|| {
                    SelectedHostError::new(
                        SelectedHostErrorCode::InvalidAuthority,
                        "published-source",
                    )
                })?;
                let native_session_payment = record.prepay_native_session(
                    self,
                    &worker_session_id,
                    &session_handle,
                    job_id,
                )?;
                let attachment = HostSessionAttachment {
                    session_handle: session_handle.clone(),
                    worker: record.route.worker.clone(),
                    source_reference: source.source_reference().into(),
                    source_access: record
                        .capture
                        .as_ref()
                        .map_or(HostSessionSourceAccess::Direct, |capture| {
                            capture.source_access()
                        }),
                };
                let session_record = SessionRecord {
                    target_kind: record
                        .route
                        .declaration
                        .opened_target_kind
                        .clone()
                        .ok_or_else(|| {
                            SelectedHostError::new(
                                SelectedHostErrorCode::InvalidCatalog,
                                "open-target-kind",
                            )
                        })?,
                    route: record.route.clone(),
                    worker_session_id: worker_session_id.clone(),
                    opening_job_id: job_id.into(),
                    source,
                    capture: record.capture.clone(),
                    native_open_job: native_session_payment
                        .as_ref()
                        .map(|_| record.channel_job.clone()),
                    hdfs_funding: record.hdfs_funding.clone(),
                    presentation: SessionPresentationRecord {
                        attachment: attachment.clone(),
                        state: SessionPresentationState::Live,
                        file_references: 1,
                        run_references: 0,
                    },
                };
                let native_attached = if let Some((funding, payment)) = native_session_payment {
                    funding.install_native_session(
                        session_handle.clone(),
                        session_record,
                        payment,
                    )?;
                    true
                } else {
                    state
                        .sessions
                        .insert(session_handle.clone(), session_record);
                    false
                };
                if let Some(mut job) = state.job_mut(job_id) {
                    job.result_validated = true;
                }
                remove_pending_publication(&mut state, &record.route, &worker_session_id, job_id);
                if !native_attached && let Some(open_request_id) = &record.open_request_id {
                    state.openings.remove(open_request_id);
                }
                Some(attachment)
            }
        };
        if release_new_session {
            spawn_session_release(
                Arc::clone(&record.route.connection),
                &self.window_id,
                worker_session_id,
            );
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "opening-closed",
            ));
        }
        Ok(FormatResultReceipt {
            disposition,
            attachment,
            published_generation: None,
        })
    }

    fn acknowledge_result_native(
        &self,
        job_id: &str,
        reference: ResultReference,
    ) -> Result<AckDisposition, SelectedHostError> {
        self.ensure_open()?;
        let record = lock(&self.state)?
            .job(job_id)
            .map(|job| job.copy_for(self))
            .transpose()?
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?;
        if record.route.declaration.class == OperationClassV1::Open {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "open-attachment-required",
            ));
        }
        {
            let state = lock(&self.state)?;
            ensure_source_not_revoked(record.source.as_ref(), &state.revoked_connection_revisions)?;
        }
        if !record.result_validated
            || record
                .fetched_result
                .as_ref()
                .is_none_or(|result| result.reference != reference)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "result-not-validated",
            ));
        }
        if let (Some(session_handle), Some(worker_session_id)) =
            (&record.session_handle, &record.worker_session_id)
        {
            let state = lock(&self.state)?;
            let session = state.session(session_handle).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
            })?;
            if session.worker_session_id != *worker_session_id
                || !same_worker_epoch(&session.route, &record.route)
            {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "session-binding",
                ));
            }
        }
        let disposition = record.channel_job.acknowledge_result(reference)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        {
            let state = lock(&self.state)?;
            ensure_source_not_revoked(record.source.as_ref(), &state.revoked_connection_revisions)?;
        }
        if matches!(
            disposition,
            AckDisposition::Discarded | AckDisposition::Unavailable
        ) {
            let mut state = lock(&self.state)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "window-closed",
                ));
            }
            if let Some(mut job) = state.job_mut(job_id) {
                job.fetched_result = None;
                job.evidence = None;
                job.result_validated = false;
            }
        }
        Ok(disposition)
    }

    pub fn discard_result(
        &self,
        job_id: &str,
        reference: ResultReference,
    ) -> Result<AckDisposition, SelectedHostError> {
        self.settle_result_reference(job_id, reference, false)
            .map(|receipt| receipt.disposition)
    }

    fn discard_result_native(
        &self,
        job_id: &str,
        reference: ResultReference,
    ) -> Result<AckDisposition, SelectedHostError> {
        self.ensure_open()?;
        let record = lock(&self.state)?
            .job(job_id)
            .map(|job| job.copy_for(self))
            .transpose()?
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?;
        validate_worker_result_reference(&record, &reference)?;
        let published_session_id = reference
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.clone());
        let disposition = record.channel_job.discard_result(reference)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        if let Some(session_id) = published_session_id {
            let mut state = lock(&self.state)?;
            remove_pending_publication(&mut state, &record.route, &session_id, job_id);
            if let Some(open_request_id) = &record.open_request_id {
                state.openings.remove(open_request_id);
            }
        }
        if matches!(
            disposition,
            AckDisposition::Discarded | AckDisposition::Unavailable
        ) {
            let mut state = lock(&self.state)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "window-closed",
                ));
            }
            if let Some(mut job) = state.job_mut(job_id) {
                job.fetched_result = None;
                job.evidence = None;
                job.result_validated = false;
            }
        }
        Ok(disposition)
    }

    /// Stage-F retained metadata only on the existing paid blocking runner.
    pub fn project_retained_native(
        &self,
        current: PreparedRetainedProjectionIngress,
        context: &crate::connection_registry::hdfs_access::NativeRetainedBlockingContext<'_>,
    ) -> NativeRetainedDispatchOutcome {
        let reject = |current, error| {
            NativeRetainedDispatchOutcome::from_error(NativeErrorRefused::before_dispatch(
                current, error,
            ))
        };
        if context.checkpoint().is_err() {
            return reject(current, NativeRetainedUiError::Cancelled);
        }
        if current.is_native_result() {
            return self.fetch_retained_native(current, context);
        }
        let Some((operation, handle)) = current.native_dispatch_ids() else {
            return reject(current, NativeRetainedUiError::Unqualified);
        };
        let mut handle_copy = [0u8; 128];
        if handle.len() > handle_copy.len() {
            return reject(current, NativeRetainedUiError::Unqualified);
        }
        let handle_len = handle.len();
        handle_copy[..handle_len].copy_from_slice(handle.as_bytes());
        let request = prisena_format_plugin_host::NativeRetainedCurrentFunding::request(&current);
        let connection = {
            let Ok(state) = self.state.lock() else {
                return reject(current, NativeRetainedUiError::Unqualified);
            };
            let Some(session) = state.session(handle) else {
                return reject(current, NativeRetainedUiError::Unqualified);
            };
            if self.closed.load(Ordering::Acquire)
                || request.window != self.window_id
                || request.operation != operation
                || request.session != session.worker_session_id
                || session.route.connection.process_epoch() != Some(request.worker_epoch)
                || session
                    .source
                    .connection_revision()
                    .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
                || !session.route.connection.is_live()
                || session.presentation.state != SessionPresentationState::Live
                || (session.source.retained_reader().is_none() && session.funding().is_none())
                || session
                    .route
                    .connection
                    .native_retained_current_profile(operation)
                    .is_none()
            {
                return reject(current, NativeRetainedUiError::Unqualified);
            }
            Arc::clone(&session.route.connection)
        };
        let response = match connection.prepare_retained_current(current) {
            Ok(prepared) => match prepared.send(&connection) {
                Ok(v) => v,
                Err(error) => {
                    return NativeRetainedDispatchOutcome::from_error(
                        NativeErrorRefused::from_host(error),
                    );
                }
            },
            Err(error) => {
                return NativeRetainedDispatchOutcome::from_error(NativeErrorRefused::from_host(
                    error,
                ));
            }
        };
        let live_session = self.state.lock().ok().is_some_and(|state| {
            let handle = std::str::from_utf8(&handle_copy[..handle_len])
                .expect("copied validated UTF8 handle");
            let request = response.original_request();
            state.session(handle).is_some_and(|session| {
                session.presentation.state == SessionPresentationState::Live
                    && session.source.connection_revision().is_none_or(|revision| {
                        !state.revoked_connection_revisions.contains(revision)
                    })
                    && Arc::ptr_eq(&session.route.connection, &connection)
                    && session.route.connection.is_live()
                    && request.window == self.window_id
                    && request.session == session.worker_session_id
                    && session.route.connection.process_epoch() == Some(request.worker_epoch)
            })
        });
        if self.closed.load(Ordering::Acquire)
            || !live_session
            || context.check_response_delivery().is_err()
        {
            return NativeRetainedDispatchOutcome::from_error(NativeErrorRefused::after_response(
                response,
                NativeRetainedUiError::Cancelled,
            ));
        }
        let mut framed = NativeFrameRefused::new(response);
        match framed.try_encode() {
            Ok(v) => NativeRetainedDispatchOutcome::Success(v),
            Err(_) => {
                NativeRetainedDispatchOutcome::from_error(NativeErrorRefused::after_response(
                    framed
                        .response
                        .take()
                        .expect("refused frame keeps actual response"),
                    NativeRetainedUiError::Capacity,
                ))
            }
        }
    }
    pub fn project_retained(
        &self,
        operation_key: &str,
        session_handle: &str,
        private_payload: PrivateFormatPayload,
    ) -> Result<PrivateFormatPayload, SelectedHostError> {
        self.ensure_open()?;
        let (session_route, worker_session_id) = {
            let mut state = lock(&self.state)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "window-closed",
                ));
            }
            let mut session = state.session_mut(session_handle).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
            })?;
            // A retained HDFS call must use its same-current ingress and the
            // authenticated native transport/response hooks. The ordinary RPC
            // cannot borrow the expired Open or bypass that closed boundary.
            if session.source.retained_reader().is_some() || session.funding().is_some() {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidAuthority,
                    "retained-current-unqualified",
                ));
            }
            if !session.route.connection.is_live() {
                session.presentation.state = SessionPresentationState::Lost;
            }
            if session.presentation.state != SessionPresentationState::Live {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::WorkerEpochFailed,
                    "session-epoch",
                ));
            }
            (session.route.clone(), session.worker_session_id.clone())
        };
        let route = self
            .process
            .workers
            .route_session_operation(&session_route, operation_key)?;
        let bytes = route.connection.project_retained(
            operation_key,
            worker_session_id,
            private_payload.into_bytes(),
        )?;
        if self.closed.load(Ordering::Acquire)
            || lock(&self.state)?
                .session(session_handle)
                .is_none_or(|session| {
                    session.presentation.state != SessionPresentationState::Live
                        || !same_worker_epoch(&session.route, &route)
                })
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "session-closed",
            ));
        }
        PrivateFormatPayload::new(bytes)
    }

    pub fn release_session_reference(
        &self,
        session_handle: &str,
        kind: SessionReferenceKind,
    ) -> Result<bool, SelectedHostError> {
        let session = {
            let mut state = lock(&self.state)?;
            let Some(mut session) = state.session_mut(session_handle) else {
                return Ok(false);
            };
            let counter = match kind {
                SessionReferenceKind::File => &mut session.presentation.file_references,
                SessionReferenceKind::Run => &mut session.presentation.run_references,
            };
            if *counter == 0 {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "session-reference",
                ));
            }
            *counter -= 1;
            let retire = session.presentation.file_references == 0
                && session.presentation.run_references == 0;
            drop(session);
            if retire {
                state.session_remove(session_handle)
            } else {
                None
            }
        };
        if let Some(session) = session {
            spawn_session_record_release(&self.window_id, session);
            self.forget_native_settled_jobs(None, Instant::now())?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub fn session_presentation(
        &self,
        session_handle: &str,
    ) -> Result<SessionPresentationRecord, SelectedHostError> {
        let mut state = lock(&self.state)?;
        if state
            .session(session_handle)
            .is_some_and(|session| session.requires_native_output_custody())
        {
            return Err(hdfs_open_funding::native_scalar_error(
                SelectedHostErrorCode::InvalidAuthority,
            ));
        }
        let mut session = state.session_mut(session_handle).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
        })?;
        if !session.route.connection.is_live() {
            session.presentation.state = SessionPresentationState::Lost;
        }
        Ok(session.presentation.clone())
    }

    pub fn mark_worker_epoch_lost(
        &self,
        entry_reference: &str,
        epoch_reference: &str,
    ) -> Result<usize, SelectedHostError> {
        if !valid_id(entry_reference) || !valid_id(epoch_reference) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "worker-epoch",
            ));
        }
        let mut state = lock(&self.state)?;
        let mut changed = 0;
        for mut session in state.sessions_mut() {
            if session.route.worker.entry_reference == entry_reference
                && session.route.worker.epoch_reference == epoch_reference
                && session.presentation.state == SessionPresentationState::Live
            {
                session.presentation.state = SessionPresentationState::Lost;
                changed += 1;
            }
        }
        Ok(changed)
    }

    /// A source with started dispatch belongs to the Job cancellation path.
    pub fn opening_dispatch_started(
        &self,
        open_request_id: &str,
    ) -> Result<bool, SelectedHostError> {
        self.ensure_open()?;
        Ok(lock(&self.state)?
            .openings
            .get(open_request_id)
            .is_some_and(|opening| opening.prepared_sequence.is_some() || opening.job_id.is_some()))
    }

    /// Native chooser cancellation must not replace the Job cancel/drain path.
    pub fn close_pending_opening(&self, open_request_id: &str) -> Result<bool, SelectedHostError> {
        self.close_opening_impl(open_request_id, true)
    }

    pub fn close_opening(&self, open_request_id: &str) -> Result<bool, SelectedHostError> {
        self.close_opening_impl(open_request_id, false)
    }

    fn close_opening_impl(
        &self,
        open_request_id: &str,
        pending_only: bool,
    ) -> Result<bool, SelectedHostError> {
        let (opening, jobs) = {
            let mut state = lock(&self.state)?;
            if state
                .openings
                .get(open_request_id)
                .and_then(|opening| opening.hdfs_funding.as_ref())
                .is_some_and(HdfsOpenFundingOwner::has_native_session)
            {
                return Ok(false);
            }
            if pending_only
                && state.openings.get(open_request_id).is_some_and(|opening| {
                    opening.prepared_sequence.is_some() || opening.job_id.is_some()
                })
            {
                return Ok(false);
            }
            if let Some(stop) = state
                .openings
                .get(open_request_id)
                .and_then(|opening| opening.capture_stop.as_ref())
            {
                stop.request(StopReason::OwnerReleased);
            }
            let Some(opening) = state.openings.remove(open_request_id) else {
                return Ok(false);
            };
            if let Some(copy) = &opening.capture_job {
                copy.stop(StopReason::OwnerReleased);
            }
            let prepared_sequences = state
                .prepared
                .iter()
                .filter(|(_, record)| record.open_request_id.as_deref() == Some(open_request_id))
                .map(|(sequence, _)| *sequence)
                .collect::<Vec<_>>();
            for sequence in prepared_sequences {
                state.prepared.remove(&sequence);
            }
            let job_ids = state
                .jobs
                .iter()
                .filter(|(_, record)| record.open_request_id.as_deref() == Some(open_request_id))
                .map(|(job_id, _)| job_id.clone())
                .collect::<Vec<_>>();
            let jobs = job_ids
                .into_iter()
                .filter_map(|job_id| state.job_remove(&job_id).map(|job| (job_id, job)))
                .collect::<Vec<_>>();
            for (job_id, job) in &jobs {
                if let Some(worker_session_id) = job
                    .fetched_result
                    .as_ref()
                    .and_then(|result| result.reference.published_session.as_ref())
                    .and_then(|session| session.session_id.as_deref())
                {
                    remove_pending_publication(&mut state, &job.route, worker_session_id, job_id);
                }
            }
            (opening, jobs)
        };
        let native_job = opening.hdfs_funding.as_ref().and_then(|funding| {
            funding.cancel();
            funding.take_native_job()
        });
        if let Some(route) = opening.route.bound() {
            let worker = Arc::clone(&route.connection);
            let owner = owner_reference(OwnerKind::Open, &self.window_id, open_request_id)?;
            if let Some(capture) = opening.capture_session {
                capture.request_release(owner, None);
            } else if opening.capture_intent.is_none() && opening.hdfs_funding.is_none() {
                std::thread::spawn(move || release_owner_until_resolved(worker, owner));
            }
        }
        // Dropping the opening's Jobs releases them, which discards a result
        // nobody claimed.
        drop(native_job);
        drop(jobs);
        Ok(true)
    }

    pub fn revoke_connection_revision(
        &self,
        connection_revision: &str,
    ) -> Result<usize, SelectedHostError> {
        if !valid_id(connection_revision) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "connection-revision",
            ));
        }
        let workers =
            {
                let mut state = lock(&self.state)?;
                state
                    .revoked_connection_revisions
                    .insert(connection_revision.into());
                for funding in state
                    .openings
                    .values()
                    .filter_map(|entry| entry.hdfs_funding.as_ref().cloned())
                    .chain(
                        state
                            .prepared
                            .values()
                            .filter_map(|entry| entry.hdfs_funding.as_ref().cloned()),
                    )
                    .chain(state.jobs().filter_map(|entry| entry.funding().cloned()))
                    .chain(
                        state
                            .sessions()
                            .filter_map(|entry| entry.funding().cloned()),
                    )
                {
                    if funding.revision() == connection_revision {
                        funding.cancel();
                    }
                }
                for job in state
                    .openings
                    .values()
                    .filter_map(|opening| opening.capture_job.as_ref())
                {
                    if job.request.binding().revision == connection_revision {
                        job.stop(StopReason::Revoked);
                    }
                }
                for opening in state.openings.values() {
                    if opening.capture_intent.as_ref().is_some_and(|intent| {
                        intent.request.binding().revision == connection_revision
                    }) && let Some(stop) = &opening.capture_stop
                    {
                        stop.request(StopReason::Revoked);
                    }
                }
                let mut workers = Vec::<Arc<WorkerConnection>>::new();
                for record in state.openings.values() {
                    if record
                        .source
                        .as_ref()
                        .and_then(DelegatedSource::connection_revision)
                        == Some(connection_revision)
                        && let Some(route) = record.route.bound()
                        && !workers
                            .iter()
                            .any(|worker| Arc::ptr_eq(worker, &route.connection))
                    {
                        workers.push(Arc::clone(&route.connection));
                    }
                }
                for record in state.prepared.values() {
                    if record
                        .source
                        .as_ref()
                        .and_then(DelegatedSource::connection_revision)
                        == Some(connection_revision)
                        && !workers
                            .iter()
                            .any(|worker| Arc::ptr_eq(worker, &record.route.connection))
                    {
                        workers.push(Arc::clone(&record.route.connection));
                    }
                }
                for session in state.sessions() {
                    if session.source.connection_revision() == Some(connection_revision)
                        && !workers
                            .iter()
                            .any(|worker| Arc::ptr_eq(worker, &session.route.connection))
                    {
                        workers.push(Arc::clone(&session.route.connection));
                    }
                }
                for mut job in state.jobs_mut() {
                    if job
                        .source
                        .as_ref()
                        .and_then(DelegatedSource::connection_revision)
                        == Some(connection_revision)
                    {
                        job.credential_readiness = CredentialReadiness::Unclaimed;
                        if !workers
                            .iter()
                            .any(|worker| Arc::ptr_eq(worker, &job.route.connection))
                        {
                            workers.push(Arc::clone(&job.route.connection));
                        }
                    }
                }
                workers
            };
        let mut first_error = None;
        for worker in &workers {
            let outcome = mint_private_identity("revoke").and_then(|nonce| {
                worker
                    .revoke_connection_revision(connection_revision.into(), nonce)
                    .map(|_| ())
                    .map_err(SelectedHostError::from)
            });
            if let Err(error) = outcome
                && first_error.is_none()
            {
                first_error = Some(error);
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        Ok(workers.len())
    }

    pub fn shutdown(&self) -> Result<(), SelectedHostError> {
        self.fence();
        if self.shutdown_started.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        if let Some(Ok(captures)) = self.process.captures.get() {
            captures.wait_owner(Some(&self.window_id));
        }
        let captured_sessions = {
            let state = lock(&self.state)?;
            state
                .sessions()
                .filter(|session| session.capture.is_some())
                .map(|session| {
                    session
                        .copy_for(self)
                        .and_then(|owned| owned.into_ordinary())
                })
                .collect::<Result<Vec<_>, SelectedHostError>>()?
        };

        for session in captured_sessions {
            spawn_session_record_release(&self.window_id, session);
        }
        let captured_openings = lock(&self.state)?
            .openings
            .values()
            .filter_map(|opening| {
                Some((
                    opening.route.bound()?.connection.clone(),
                    opening.open_request_id.clone(),
                    opening.capture_session.clone()?,
                ))
            })
            .collect::<Vec<_>>();
        for (_worker, id, held) in captured_openings {
            let owner = owner_reference(OwnerKind::Open, &self.window_id, &id)?;
            held.request_release(owner, None);
        }
        let workers = {
            let state = lock(&self.state)?;
            state
                .jobs()
                .map(|record| record.route.clone())
                .chain(
                    state
                        .openings
                        .values()
                        .filter(|record| record.hdfs_funding.is_none())
                        .filter_map(|record| record.route.bound().cloned()),
                )
                .chain(
                    state
                        .prepared
                        .values()
                        .filter(|record| record.hdfs_funding.is_none())
                        .map(|record| record.route.clone()),
                )
                .chain(
                    state
                        .sessions()
                        .filter(|record| record.funding().is_none())
                        .map(|record| record.route.clone()),
                )
                .collect::<Vec<_>>()
        };
        let mut released = Vec::<Arc<WorkerConnection>>::new();
        for route in workers {
            if !released
                .iter()
                .any(|worker| Arc::ptr_eq(worker, &route.connection))
            {
                released.push(Arc::clone(&route.connection));
                let worker = Arc::clone(&route.connection);
                let owner = OwnerReference {
                    kind: OwnerKind::Process as i32,
                    window_id: Some(self.window_id.clone()),
                    owner_id: Some(self.window_id.clone()),
                };
                std::thread::spawn(move || release_owner_until_resolved(worker, owner));
            }
        }
        let retired = if let Ok(mut state) = self.state.lock() {
            Some(std::mem::take(&mut *state))
        } else {
            None
        };
        // Any Source/Box/global alias finalizer can reenter WB; no actual
        // record is deeply destroyed while its Window state mutex is held.
        drop(retired);
        self.process.release_window(&self.window_id);
        Ok(())
    }

    pub fn fence(&self) {
        // Serialize against an already admitted synchronous HDFS publication.
        // Poison still fences; HDFS publication refuses the poisoned lock.
        let state = self.state.lock();
        self.closed.store(true, Ordering::Release);
        if let Ok(state) = &state {
            #[cfg(target_os = "macos")]
            for (funding, signal) in state.jobs().filter_map(|job| {
                job.native_metadata()
                    .map(|native| (native.funding.clone(), native.close.cloned()))
            }) {
                funding.cancel();
                if let Some(signal) = signal {
                    signal.request_close();
                }
            }
            for funding in state
                .openings
                .values()
                .filter_map(|entry| entry.hdfs_funding.as_ref().cloned())
                .chain(
                    state
                        .prepared
                        .values()
                        .filter_map(|entry| entry.hdfs_funding.as_ref().cloned()),
                )
                .chain(state.jobs().filter_map(|entry| entry.funding().cloned()))
                .chain(
                    state
                        .sessions()
                        .filter_map(|entry| entry.funding().cloned()),
                )
            {
                funding.cancel();
            }
            for opening in state.openings.values() {
                if let Some(stop) = &opening.capture_stop {
                    stop.request(StopReason::OwnerReleased);
                }
            }
        }
        if let Some(Ok(captures)) = self.process.captures.get() {
            captures.stop_owner(&self.window_id, StopReason::OwnerReleased);
        }
        if let Some(browser) = self.storage_browser.get() {
            browser.fence();
        }
        self.hdfs_liveness_changed.notify_waiters();
    }

    pub fn bind_job_diagnostics(&self, job_id: &str) {
        let Ok(state) = self.state.lock() else { return };
        let Some(job) = state.job(job_id) else {
            return;
        };
        let connection = job.route.connection.clone();
        let worker_id = job.worker_job_id.clone();
        let class = job.route.declaration.class;
        drop(job);
        drop(state);
        connection.bind_diagnostic_job(&worker_id, &self.window_id, job_id, class);
    }

    fn record_submission(
        state: &mut WorkbenchState,
        record: &PreparedRecord,
        channel_job: HostJobHold,
    ) -> Result<String, SelectedHostError> {
        let worker_job_id = channel_job
            .job()
            .job_id
            .clone()
            .filter(|job_id| valid_id(job_id))
            .ok_or_else(|| worker_identity_failure(&record.route, "submission-job"))?;
        if state.job_contains(&record.host_job_id)
            || state.jobs().any(|existing| {
                existing.worker_job_id == worker_job_id
                    && same_worker_epoch(&existing.route, &record.route)
            })
        {
            return Err(worker_identity_failure(&record.route, "worker-job-reused"));
        }
        if let Some(funding) = &record.hdfs_funding {
            funding.submitted(&record.prepared, &record.route.connection, &channel_job)?;
        }
        state.jobs.insert(
            record.host_job_id.clone(),
            JobRecord {
                #[cfg(target_os = "macos")]
                native_metadata: None,
                #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
                reader_test_controller: None,
                worker_job_id,
                route: record.route.clone(),
                channel_job,
                settled: false,
                terminal_observed_at: None,
                last_snapshot: None,
                generation_publication_fenced: false,
                fetched_result: None,
                evidence: None,
                result_validated: false,
                result_settled: false,
                settlement_in_flight: false,
                settlement_gate: Arc::new(Mutex::new(())),
                worker_session_id: record.worker_session_id.clone(),
                session_handle: record.session_handle.clone(),
                open_request_id: record.open_request_id.clone(),
                pending_session_handle: None,
                source: record.source.clone(),
                credential_readiness: CredentialReadiness::Unclaimed,
                query_settings: record.query_settings.clone(),
                job_policy_revision: record.job_policy_revision.clone(),
                job_policy: record.job_policy,
                generation: record.generation.clone(),
                capture: record.capture.clone(),
                hdfs_funding: record.hdfs_funding.clone(),
            },
        );
        if let Some(open_request_id) = &record.open_request_id
            && let Some(opening) = state.openings.get_mut(open_request_id)
        {
            opening.job_id = Some(record.host_job_id.clone());
            opening.capture_preparation.take();
        }
        Ok(record.host_job_id.clone())
    }

    /// Forget a Job the Window has nothing left to settle.
    fn forget_settled_job(&self, job_id: &str) -> Result<(), SelectedHostError> {
        let mut state = lock(&self.state)?;
        if state
            .job(job_id)
            .is_some_and(|job| job.settled_at(Instant::now()))
        {
            let job = state.job_remove(job_id);
            let unattached = job
                .as_ref()
                .and_then(|job| job.open_request_id.as_ref())
                .is_some_and(|id| state.openings.contains_key(id));
            drop(state);
            if unattached && let Some(job) = job {
                self.release_unattached_copy(job);
            }
        }
        Ok(())
    }

    fn forget_native_settled_jobs(
        &self,
        worker: Option<&WorkerPresentationBinding>,
        now: Instant,
    ) -> Result<usize, SelectedHostError> {
        let mut count = 0;
        loop {
            let record = {
                let state = self.state.lock().map_err(|_| {
                    hdfs_open_funding::native_scalar_error(SelectedHostErrorCode::WorkerFailure)
                })?;
                state
                    .openings
                    .values()
                    .filter_map(|opening| opening.hdfs_funding.as_ref())
                    .find_map(|funding| funding.take_settled_native_job(worker, now))
            };
            let Some(record) = record else {
                break;
            };
            count += 1;
            drop(record);
        }
        self.prune_native_record_roots()?;
        Ok(count)
    }
    fn prune_native_record_roots(&self) -> Result<(), SelectedHostError> {
        loop {
            let retired = {
                let mut state = self.state.lock().map_err(|_| {
                    hdfs_open_funding::native_scalar_error(SelectedHostErrorCode::WorkerFailure)
                })?;
                state
                    .openings
                    .extract_if(.., |_, opening| {
                        opening
                            .hdfs_funding
                            .as_ref()
                            .is_some_and(HdfsOpenFundingOwner::native_records_retired)
                    })
                    .next()
                    .map(|(_, opening)| opening)
            };
            let Some(retired) = retired else {
                break;
            };
            drop(retired);
        }
        Ok(())
    }

    fn release_unattached_copy(&self, job: JobRecord) {
        if let (Some(held), Some(id)) = (job.capture, job.open_request_id)
            && let Ok(owner) = owner_reference(OwnerKind::Open, &self.window_id, &id)
        {
            held.request_release(owner, None);
        }
    }

    fn ensure_open(&self) -> Result<(), SelectedHostError> {
        if self.closed.load(Ordering::Acquire) {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "window",
            ))
        } else {
            Ok(())
        }
    }
}

impl Drop for Workbench {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

/// Finished with no result left to claim or discard.
fn snapshot_is_settled(snapshot: &JobSnapshot) -> bool {
    snapshot_is_terminal(snapshot)
        && ResultDisposition::try_from(snapshot.result_disposition)
            .ok()
            .is_none_or(|disposition| disposition != ResultDisposition::Available)
}

fn worker_identity_failure(route: &RoutedOperation, subject: &str) -> SelectedHostError {
    route.connection.abort();
    SelectedHostError::new(SelectedHostErrorCode::WorkerEpochFailed, subject)
}

fn validate_worker_snapshot(
    record: &JobRecord,
    snapshot: &JobSnapshot,
) -> Result<(), SelectedHostError> {
    // Run Evidence, and a result of a failed or canceled Job, belong to a
    // Query alone (ADR-0181).
    let evidence_result = snapshot.result.as_ref().is_some_and(|result| {
        result.evidence_segment.is_some()
            || matches!(
                JobState::try_from(snapshot.state),
                Ok(JobState::Failed | JobState::Canceled)
            )
    });
    if snapshot.job.as_ref().and_then(|job| job.job_id.as_deref())
        != Some(record.worker_job_id.as_str())
        || snapshot.result.as_ref().is_some_and(|result| {
            result.job.as_ref().and_then(|job| job.job_id.as_deref())
                != Some(record.worker_job_id.as_str())
        })
        || (evidence_result && record.route.declaration.class != OperationClassV1::EngineExecution)
    {
        return Err(worker_identity_failure(
            &record.route,
            "worker-job-snapshot",
        ));
    }
    Ok(())
}

fn validate_worker_result_reference(
    record: &JobRecord,
    reference: &ResultReference,
) -> Result<(), SelectedHostError> {
    if reference.job.as_ref().and_then(|job| job.job_id.as_deref())
        != Some(record.worker_job_id.as_str())
        || record
            .last_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.result.as_ref())
            .or_else(|| {
                record
                    .fetched_result
                    .as_ref()
                    .map(|result| &result.reference)
            })
            .is_none_or(|expected| expected != reference)
    {
        return Err(SelectedHostError::new(
            SelectedHostErrorCode::OwnerMismatch,
            "worker-result-reference",
        ));
    }
    Ok(())
}

fn snapshot_is_terminal(snapshot: &JobSnapshot) -> bool {
    JobState::try_from(snapshot.state)
        .ok()
        .is_some_and(|state| {
            matches!(
                state,
                JobState::Succeeded | JobState::Failed | JobState::Canceled
            )
        })
}

fn generation_worker_loss_snapshot(
    previous: Option<&JobSnapshot>,
    publication_fenced: bool,
    job_id: &str,
) -> JobSnapshot {
    let prior_terminal = previous.filter(|snapshot| snapshot_is_terminal(snapshot));
    let mut snapshot = prior_terminal
        .cloned()
        .or_else(|| previous.cloned())
        .unwrap_or_else(|| JobSnapshot {
            job: Some(JobReference {
                job_id: Some(job_id.into()),
            }),
            state: JobState::Failed as i32,
            result_disposition: ResultDisposition::Unspecified as i32,
            progress: None,
            failure: None,
            result: None,
            credential_request: None,
            reader_readiness: None,
            job_policy_revision: None,
            admission_policy_revision: None,
            generation_output_disposition: WireGenerationOutputDisposition::Unknown as i32,
            worker_timing: None,
        });
    snapshot.job = Some(JobReference {
        job_id: Some(job_id.into()),
    });
    snapshot.result_disposition = ResultDisposition::Unspecified as i32;
    snapshot.result = None;
    snapshot.credential_request = None;
    snapshot.reader_readiness = None;
    if prior_terminal.is_none() {
        snapshot.state = JobState::Failed as i32;
        snapshot.failure = Some(JobFailure {
            code: Some("workerLost".into()),
            subject: Some("workerEpoch".into()),
            ..Default::default()
        });
        snapshot.generation_output_disposition = if publication_fenced {
            WireGenerationOutputDisposition::NotPublished as i32
        } else {
            WireGenerationOutputDisposition::Unknown as i32
        };
    }
    snapshot
}

fn release_session_until_resolved(
    worker: Arc<WorkerConnection>,
    owner: OwnerReference,
    session_id: String,
) {
    while worker.is_live() {
        match worker.release_session(owner.clone(), session_id.clone()) {
            Ok(_) | Err(WorkerConnectionError::WorkerLost) => return,
            Err(WorkerConnectionError::ControlTimeout) => continue,
            Err(_) => return,
        }
    }
}

fn release_owner_until_resolved(worker: Arc<WorkerConnection>, owner: OwnerReference) {
    while worker.is_live() {
        match worker.release_owner(owner.clone()) {
            Ok(_) | Err(WorkerConnectionError::WorkerLost) => return,
            Err(WorkerConnectionError::ControlTimeout) => continue,
            Err(_) => return,
        }
    }
}

fn spawn_session_release(
    worker: Arc<WorkerConnection>,
    window_id: &str,
    worker_session_id: String,
) {
    let owner = OwnerReference {
        kind: OwnerKind::Session as i32,
        window_id: Some(window_id.into()),
        owner_id: Some(worker_session_id.clone()),
    };
    std::thread::spawn(move || {
        release_session_until_resolved(worker, owner, worker_session_id);
    });
}

fn spawn_session_record_release(window_id: &str, session: SessionRecord) {
    if session.native_open_job.is_some() {
        // The genuine last Session/File alias drops the SAME unique native
        // Job owner. Its existing source-paid raw Release owns remote cleanup;
        // local data Drop is not a remote/source retirement receipt.
        drop(session);
        return;
    }
    if let Some(capture) = session.capture {
        let owner = OwnerReference {
            kind: OwnerKind::Session as i32,
            window_id: Some(window_id.into()),
            owner_id: Some(session.worker_session_id.clone()),
        };
        capture.request_release(owner, Some(session.worker_session_id));
        return;
    }
    spawn_session_release(
        Arc::clone(&session.route.connection),
        window_id,
        session.worker_session_id,
    );
}

fn owner_reference(
    kind: OwnerKind,
    window_id: &str,
    owner_id: &str,
) -> Result<OwnerReference, SelectedHostError> {
    if !valid_id(owner_id) {
        return Err(SelectedHostError::new(
            SelectedHostErrorCode::InvalidIdentity,
            "owner",
        ));
    }
    Ok(OwnerReference {
        kind: kind as i32,
        window_id: Some(window_id.into()),
        owner_id: Some(owner_id.into()),
    })
}

fn ensure_live_opening(
    state: &WorkbenchState,
    job: &JobRecord,
    job_id: &str,
) -> Result<(), SelectedHostError> {
    let open_request_id = job.open_request_id.as_deref().ok_or_else(|| {
        SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "opening-owner")
    })?;
    let opening = state.openings.get(open_request_id).ok_or_else(|| {
        SelectedHostError::new(SelectedHostErrorCode::InvalidState, "opening-closed")
    })?;
    if opening.open_request_id != open_request_id
        || opening.job_id.as_deref() != Some(job_id)
        || !opening.route.is_bound_to(&job.route)
        || job
            .source
            .as_ref()
            .is_none_or(|source| source.source_reference() != opening.source_reference)
    {
        Err(SelectedHostError::new(
            SelectedHostErrorCode::OwnerMismatch,
            "opening-owner",
        ))
    } else {
        Ok(())
    }
}

fn reserve_pending_publication(
    state: &mut WorkbenchState,
    route: &RoutedOperation,
    worker_session_id: &str,
    job_id: &str,
) -> Result<(), SelectedHostError> {
    if session_identity_conflicts(state, route, worker_session_id, job_id) {
        return Err(SelectedHostError::new(
            SelectedHostErrorCode::OwnerMismatch,
            "published-session",
        ));
    }
    let pending = state
        .pending_publications
        .entry(worker_session_id.into())
        .or_default();
    if !pending.iter().any(|publication| {
        publication.job_id == job_id && same_worker_epoch(&publication.route, route)
    }) {
        pending.push(PendingPublication {
            route: route.clone(),
            job_id: job_id.into(),
        });
    }
    Ok(())
}

fn session_identity_conflicts(
    state: &WorkbenchState,
    route: &RoutedOperation,
    worker_session_id: &str,
    job_id: &str,
) -> bool {
    state.native_pending_publication_conflicts(route, worker_session_id, job_id)
        || state.sessions().any(|session| {
            session.worker_session_id == worker_session_id
                && same_worker_epoch(&session.route, route)
                && session.opening_job_id != job_id
        })
        || state
            .pending_publications
            .get(worker_session_id)
            .is_some_and(|pending| {
                pending.iter().any(|publication| {
                    same_worker_epoch(&publication.route, route) && publication.job_id != job_id
                })
            })
}

fn remove_pending_publication(
    state: &mut WorkbenchState,
    route: &RoutedOperation,
    worker_session_id: &str,
    job_id: &str,
) {
    if let Some(pending) = state.pending_publications.get_mut(worker_session_id) {
        pending.retain(|publication| {
            publication.job_id != job_id || !same_worker_epoch(&publication.route, route)
        });
        if pending.is_empty() {
            state.pending_publications.remove(worker_session_id);
        }
    }
}

impl OutputDirectoryAuthorization {
    fn new(selected_path: PathBuf) -> Result<Self, SelectedHostError> {
        let metadata = fs::symlink_metadata(&selected_path).map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "output-directory")
        })?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "output-directory",
            ));
        }
        let path = selected_path.canonicalize().map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "output-directory")
        })?;
        let descriptor = rustix::fs::open(
            &path,
            rustix::fs::OFlags::RDONLY
                | rustix::fs::OFlags::DIRECTORY
                | rustix::fs::OFlags::NOFOLLOW
                | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )
        .map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "output-directory")
        })?;
        let handle = Arc::new(File::from(descriptor));
        let metadata = handle.metadata().map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "output-directory")
        })?;
        let authorization = Self {
            path,
            handle,
            device: metadata.dev(),
            inode: metadata.ino(),
        };
        authorization.validate()?;
        Ok(authorization)
    }

    fn validate(&self) -> Result<(), SelectedHostError> {
        let metadata = fs::symlink_metadata(&self.path).map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "output-directory")
        })?;
        let held = self.handle.metadata().map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "output-directory")
        })?;
        if !metadata.is_dir()
            || metadata.file_type().is_symlink()
            || (metadata.dev(), metadata.ino()) != (self.device, self.inode)
            || (held.dev(), held.ino()) != (self.device, self.inode)
            || self.path.canonicalize().ok().as_ref() != Some(&self.path)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "output-directory-changed",
            ));
        }
        Ok(())
    }

    fn require_missing(&self, child_name: &str) -> Result<(), SelectedHostError> {
        self.validate()?;
        match rustix::fs::statat(
            self.handle.as_ref(),
            child_name,
            rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
        ) {
            Err(rustix::io::Errno::NOENT) => Ok(()),
            Ok(_) => Err(SelectedHostError::new(
                SelectedHostErrorCode::RequestConflict,
                "output-name",
            )),
            Err(_) => Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "output-directory",
            )),
        }
    }

    fn validate_published_child(&self, child_name: &str) -> Result<PathBuf, SelectedHostError> {
        self.validate()?;
        let path = self.path.join(child_name);
        let metadata = fs::symlink_metadata(&path).map_err(|_| {
            SelectedHostError::new(
                SelectedHostErrorCode::ReferenceNotFound,
                "generation-output",
            )
        })?;
        let canonical = path.canonicalize().map_err(|_| {
            SelectedHostError::new(
                SelectedHostErrorCode::ReferenceNotFound,
                "generation-output",
            )
        })?;
        if !metadata.is_dir()
            || metadata.file_type().is_symlink()
            || canonical != path
            || !canonical.starts_with(&self.path)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "generation-output-changed",
            ));
        }
        Ok(path)
    }

    fn validate_bound_published_child(
        &self,
        child_name: &str,
        device: u64,
        inode: u64,
    ) -> Result<PathBuf, SelectedHostError> {
        let path = self.validate_published_child(child_name)?;
        let metadata = path.metadata().map_err(|_| {
            SelectedHostError::new(
                SelectedHostErrorCode::ReferenceNotFound,
                "generation-output",
            )
        })?;
        if (metadata.dev(), metadata.ino()) != (device, inode) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "generation-output-changed",
            ));
        }
        Ok(path)
    }
}

fn validate_published_generation(
    authority: &FrozenGenerationAuthority,
    envelope: &GenerationResultEnvelopeV1,
) -> Result<(), SelectedHostError> {
    let published = authority
        .parent
        .validate_published_child(&authority.child_name)?;
    for output in &envelope.outputs {
        if !valid_generation_relative_path_v1(&output.relative_output_path)
            || !valid_generation_relative_path_v1(&output.relative_open_path)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "generation-output-path",
            ));
        }
        let output_root = validate_published_relative(&published, &output.relative_output_path)?;
        let open_path = validate_published_relative(&published, &output.relative_open_path)?;
        if !open_path.starts_with(&output_root) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "generation-open-path",
            ));
        }
        let metadata = output_root.metadata().map_err(|_| {
            SelectedHostError::new(
                SelectedHostErrorCode::ReferenceNotFound,
                "generation-output",
            )
        })?;
        let shape_matches = match output.target_shape {
            InspectionTargetShapeV1::File => {
                metadata.is_file() && metadata.len() == output.byte_count
            }
            InspectionTargetShapeV1::Directory => metadata.is_dir(),
        };
        if !shape_matches {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "generation-output-size",
            ));
        }
    }
    Ok(())
}

fn validate_published_relative(
    published: &Path,
    relative: &str,
) -> Result<PathBuf, SelectedHostError> {
    let mut path = published.to_path_buf();
    for component in Path::new(relative).components() {
        let Component::Normal(component) = component else {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "generation-output-path",
            ));
        };
        path.push(component);
        let metadata = fs::symlink_metadata(&path).map_err(|_| {
            SelectedHostError::new(
                SelectedHostErrorCode::ReferenceNotFound,
                "generation-output",
            )
        })?;
        if metadata.file_type().is_symlink() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "generation-output-symlink",
            ));
        }
    }
    let canonical = path.canonicalize().map_err(|_| {
        SelectedHostError::new(
            SelectedHostErrorCode::ReferenceNotFound,
            "generation-output",
        )
    })?;
    if canonical != path || !canonical.starts_with(published) {
        return Err(SelectedHostError::new(
            SelectedHostErrorCode::InvalidAuthority,
            "generation-output-changed",
        ));
    }
    Ok(path)
}

fn validate_resolved_output(
    published: &Path,
    output: &ResolvedPublishedOutput,
) -> Result<(), SelectedHostError> {
    for path in [&output.output_root, &output.path] {
        let relative = path.strip_prefix(published).map_err(|_| {
            SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "generation-output-path",
            )
        })?;
        validate_published_relative(published, &relative.to_string_lossy())?;
    }
    if !output.path.starts_with(&output.output_root) {
        return Err(SelectedHostError::new(
            SelectedHostErrorCode::InvalidAuthority,
            "generation-open-path",
        ));
    }
    let output_metadata = output.output_root.metadata().map_err(|_| {
        SelectedHostError::new(
            SelectedHostErrorCode::ReferenceNotFound,
            "generation-output",
        )
    })?;
    let open_metadata = output.path.metadata().map_err(|_| {
        SelectedHostError::new(
            SelectedHostErrorCode::ReferenceNotFound,
            "generation-open-path",
        )
    })?;
    let kind_matches = match output.target_shape {
        InspectionTargetShapeV1::File => output_metadata.is_file() && open_metadata.is_file(),
        InspectionTargetShapeV1::Directory => output_metadata.is_dir(),
    };
    if !kind_matches {
        return Err(SelectedHostError::new(
            SelectedHostErrorCode::InvalidAuthority,
            "generation-output-kind",
        ));
    }
    Ok(())
}

fn build_published_generation_record(
    job_id: &str,
    worker: &WorkerPresentationBinding,
    authority: &FrozenGenerationAuthority,
    envelope: &GenerationResultEnvelopeV1,
) -> Result<PublishedGenerationRecord, SelectedHostError> {
    validate_published_generation(authority, envelope)?;
    let published = authority
        .parent
        .validate_published_child(&authority.child_name)?;
    let published_metadata = published.metadata().map_err(|_| {
        SelectedHostError::new(
            SelectedHostErrorCode::ReferenceNotFound,
            "generation-output",
        )
    })?;
    let mut resolved = BTreeMap::new();
    let mut outputs = Vec::with_capacity(envelope.outputs.len());
    for output in &envelope.outputs {
        let output_reference = mint_private_identity("generated-output")?;
        let target = resolved_output(&published, output)?;
        resolved.insert(output_reference.clone(), target);
        outputs.push(PublishedGeneratedOutput {
            output_reference,
            table: output.table.clone(),
            format: output.format.clone(),
            target_kind: output.target_kind.clone(),
            row_count: output.row_count,
            byte_count: output.byte_count,
            relative_display_path: output.relative_output_path.clone(),
        });
    }
    Ok(PublishedGenerationRecord {
        request_sequence: authority.request_sequence,
        binding: PublishedGenerationBinding {
            generation_id: authority.generation_id.clone(),
            job_id: job_id.into(),
            directory_name: authority.child_name.clone(),
            worker: worker.clone(),
            total_rows: envelope.total_rows,
            total_bytes: envelope.total_bytes,
            outputs,
        },
        authority: authority.clone(),
        published_device: published_metadata.dev(),
        published_inode: published_metadata.ino(),
        outputs: resolved,
    })
}

fn resolved_output(
    published: &Path,
    output: &GeneratedOutputV1,
) -> Result<ResolvedPublishedOutput, SelectedHostError> {
    Ok(ResolvedPublishedOutput {
        target_kind: output.target_kind.clone(),
        target_shape: output.target_shape,
        path: validate_published_relative(published, &output.relative_open_path)?,
        output_root: validate_published_relative(published, &output.relative_output_path)?,
    })
}

fn lock<T>(value: &Mutex<T>) -> Result<MutexGuard<'_, T>, SelectedHostError> {
    value
        .lock()
        .map_err(|_| SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "host-state"))
}

fn valid_id(value: &str) -> bool {
    valid_wire_id(value, 96)
}

// Availability references are presentation identities, not gRPC wire IDs.
// The supervisor qualifies its epoch as `<entry-reference>:epoch-N`; match
// the bounded reference grammar used by the frontend's Worker bindings.
pub(crate) fn valid_worker_reference(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'+' | b'-')
        })
        && !value.contains("..")
}

fn ensure_open_route(route: &RoutedOperation) -> Result<(), SelectedHostError> {
    if route.declaration.class == OperationClassV1::Open {
        Ok(())
    } else {
        Err(SelectedHostError::new(
            SelectedHostErrorCode::InvalidAuthority,
            "source-operation",
        ))
    }
}

fn ensure_source_not_revoked(
    source: Option<&DelegatedSource>,
    revoked: &BTreeSet<String>,
) -> Result<(), SelectedHostError> {
    if source
        .and_then(DelegatedSource::connection_revision)
        .is_some_and(|revision| revoked.contains(revision))
    {
        Err(SelectedHostError::new(
            SelectedHostErrorCode::PermissionDenied,
            "connection-revoked",
        ))
    } else {
        Ok(())
    }
}

fn unavailable_receipt() -> FormatResultReceipt {
    FormatResultReceipt {
        disposition: AckDisposition::Unavailable,
        attachment: None,
        published_generation: None,
    }
}

/// A reproducible metadata account: encoded receipt, correlation storage,
/// keys and revocation identity. Allocator/container overhead is not RSS.
fn settlement_metadata_bytes(
    job_id: &str,
    identity: &SettledResultIdentity,
    receipt: &FormatResultReceipt,
    connection_revision: Option<&str>,
) -> usize {
    let wire = crate::host_api::FormatJobReceipt {
        disposition: receipt.disposition.into(),
        attachment: receipt.attachment.clone(),
        published_generation: receipt.published_generation.clone(),
    };
    serde_json::to_vec(&wire).map_or(MAX_SETTLEMENT_METADATA_BYTES + 1, |bytes| bytes.len())
        + identity.accounted_bytes()
        + std::mem::size_of::<SettledResult>()
        + job_id.len() * 2
        + connection_revision.map_or(0, str::len)
}

fn cached_settlement(
    state: &mut WorkbenchState,
    job_id: &str,
    reference: Option<&ResultReference>,
    acknowledge: bool,
    now: Instant,
) -> Result<Option<FormatResultReceipt>, SelectedHostError> {
    state.settlement_receipts.reap(now);
    let Some(settled) = state.settlement_receipts.entries.get(job_id) else {
        return Ok(None);
    };
    if settled
        .connection_revision
        .as_ref()
        .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
    {
        return Err(SelectedHostError::new(
            SelectedHostErrorCode::PermissionDenied,
            "connection-revoked",
        ));
    }
    if reference.is_some_and(|reference| SettledResultIdentity::of(reference) != settled.identity) {
        return Err(SelectedHostError::new(
            SelectedHostErrorCode::OwnerMismatch,
            "worker-result-reference",
        ));
    }
    Ok(Some(if settled.acknowledge == acknowledge {
        settled.receipt.clone()
    } else {
        unavailable_receipt()
    }))
}

fn mint_private_identity(prefix: &str) -> Result<String, SelectedHostError> {
    let mut random = [0u8; 18];
    getrandom::fill(&mut random)
        .map_err(|_| SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "identity"))?;
    let mut identity = String::with_capacity(prefix.len() + 1 + random.len() * 2);
    identity.push_str(prefix);
    identity.push('-');
    for byte in random {
        use std::fmt::Write as _;
        write!(&mut identity, "{byte:02x}").expect("writing to String cannot fail");
    }
    Ok(identity)
}

fn safe_subject(value: &str) -> String {
    if valid_id(value) {
        value.into()
    } else {
        "selected-host".into()
    }
}

#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
#[doc(hidden)]
pub use native_job_event_bridge::NativeRawJobsFinancialOriginal;

pub use retained_current::{
    visit_native_retained_core_source_layouts, visit_native_retained_host_source_layouts,
};

/// Select the existing actual aggregate's independently compiled process source.
pub fn native_worker_process_source_factory()
-> &'static dyn prisena_format_plugin_host::NativeWorkerProcessSourceFactory {
    connection_control_worker::process_source_factory()
}
/// Closed source quantities of that same concrete factory, never money.
pub fn native_worker_process_source_factory_layouts()
-> Result<[std::alloc::Layout; 10], prisena_format_plugin_host::WorkerConnectionError> {
    connection_control_worker::process_factory_source_layouts()
}

/// Actual private Reader authority source phases; no authority is constructed.
pub fn visit_native_reader_startup_source_parts(
    emit: impl FnMut(prisena_format_plugin_host::hdfs_reader_startup::ReaderStartupSourcePart),
) -> Result<(), prisena_format_plugin_host::hdfs_reader_startup::ReaderStartupError> {
    selected_native_reader_startup_census()?.visit_source_parts(emit);
    Ok(())
}

#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
pub fn native_worker_process_financial_original(
    context: prisena_format_plugin_host::NativeWorkerProcessSourceContext<'_>,
    expected: prisena_format_plugin_contract::NativeWorkerProcessSourceRequirements,
) -> Result<
    Box<dyn prisena_format_plugin_host::NativeWorkerProcessSourceLease>,
    prisena_format_plugin_host::WorkerConnectionError,
> {
    connection_control_worker::financial_process_source(context, expected)
}

/// Actual closed Core Reader controls, source measurements only.
pub fn visit_native_reader_startup_core_source_rows(
    emit: impl FnMut(prisena_format_plugin_contract::native_source_layouts::SourceLayoutRow),
) -> Result<(), &'static str> {
    crate::hdfs_reader_startup::visit_native_source_rows(emit)
        .map_err(|_| "hdfsReaderStartup:sourceLayoutUnavailable")
}

/// Readonly verification of the same private compiled Reader source selector.
/// Returns no selected plan, original, account, payer, credential or authority.
/// The build-tool example uses the production library, without libtest's
/// injected backend pointers, task observer field or asynchronous probe arms.
#[doc(hidden)]
pub fn verify_native_reader_startup_source_selection() -> Result<(), &'static str> {
    crate::hdfs_reader_startup::verify_compiled_source_selection()
}

#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
#[doc(hidden)]
pub use retained_current::NativeRetainedUiFinancialOriginal;

#[cfg(test)]
pub(crate) mod tests {
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::thread::JoinHandle;

    use prisena_format_plugin_contract::grpc_wire::GenerationOutputDisposition;
    use prisena_format_plugin_contract::{
        InspectionTargetKindV1, PlatformIdentity, QUERY_RUN_ENVELOPE_SCHEMA_V1,
        QueryEngineBindingV1, QueryEngineVersionV1, QueryEvidenceAvailabilityV1,
        QueryEvidenceOutcomeV1, QueryExecutionLocusV1, QueryProfileIdentityV1,
        QueryResultCoverageV1, QueryRunEnvelopeV1, QuerySettingValueV1, QuerySettingsSnapshotV1,
        QueryTargetBindingV1, QueryWorkerBindingV1, Sha256Digest, WorkerOpenReadPolicyV1,
        lifecycle_test_operation_catalog_v1, lifecycle_test_peer_operation_catalog_v1,
        managed_operation_protocol_policy_v1,
    };
    use prisena_format_plugin_host::WorkerConnectionConfig;
    use prisena_format_worker_runtime::{
        AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, GenerationExecution,
        GenerationOutputIdentity, GenerationPlan, GenerationWrittenOutput, GrpcRuntimeError,
        GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobExecutionContext, JobRuntimePolicy,
        RetainedProjectionRequest, execute_generation_job,
    };

    use super::*;
    use crate::application_settings::{
        Addressing, ConnectionEndpoint, NativeSettings, RegionBinding, SettingsStartup,
        TransportSecurity,
    };
    use crate::connection_registry::{
        AccessIntent, ConnectionAuthority, ConnectionChangeIntent, ConnectionMutationOutcome,
        ConnectionMutationTarget, CredentialSourceIntent, RegistryDerivedTarget,
    };

    #[test]
    fn browser_service_is_lazy_and_shared_by_its_workbench() {
        let process = Arc::new(ProcessWorkbenchRuntime::default());
        let workbench = process.create_workbench("browser-owner").unwrap();
        assert!(workbench.existing_storage_browser().is_none());
        let browser = workbench.storage_browser().unwrap();
        assert!(Arc::ptr_eq(&browser, &workbench.storage_browser().unwrap()));
        assert!(Arc::ptr_eq(
            &browser,
            &workbench.existing_storage_browser().unwrap()
        ));
    }

    #[test]
    fn generation_worker_loss_is_unknown_unless_a_terminal_outcome_was_observed() {
        let running = JobSnapshot {
            job: Some(JobReference {
                job_id: Some("job-generation-loss".into()),
            }),
            state: JobState::Running as i32,
            result_disposition: ResultDisposition::Unspecified as i32,
            progress: None,
            failure: None,
            result: None,
            credential_request: None,
            reader_readiness: None,
            job_policy_revision: Some("policy-1".into()),
            admission_policy_revision: Some("admission-1".into()),
            generation_output_disposition: GenerationOutputDisposition::NotPublished as i32,
            worker_timing: None,
        };

        let lost = generation_worker_loss_snapshot(Some(&running), false, "job-generation-loss");

        assert_eq!(JobState::try_from(lost.state).unwrap(), JobState::Failed);
        assert_eq!(
            GenerationOutputDisposition::try_from(lost.generation_output_disposition).unwrap(),
            GenerationOutputDisposition::Unknown
        );
        assert_eq!(lost.failure.unwrap().code.as_deref(), Some("workerLost"));

        let fenced = generation_worker_loss_snapshot(Some(&running), true, "job-generation-loss");
        assert_eq!(
            GenerationOutputDisposition::try_from(fenced.generation_output_disposition).unwrap(),
            GenerationOutputDisposition::NotPublished
        );

        let mut published = running;
        published.state = JobState::Succeeded as i32;
        published.result_disposition = ResultDisposition::Available as i32;
        published.generation_output_disposition = GenerationOutputDisposition::Published as i32;
        published.result = Some(ResultReference {
            context: None,
            job: Some(JobReference {
                job_id: Some("job-generation-loss".into()),
            }),
            result_id: Some("result-generation-loss".into()),
            encoded_bytes: 1,
            object_sha256: vec![1; 32],
            published_session: None,
            call_policy: None,
            query_run_envelope_json: None,
            generation_result_envelope_json: None,
            evidence_segment: None,
        });

        let preserved =
            generation_worker_loss_snapshot(Some(&published), false, "job-generation-loss");

        assert_eq!(
            JobState::try_from(preserved.state).unwrap(),
            JobState::Succeeded
        );
        assert_eq!(
            GenerationOutputDisposition::try_from(preserved.generation_output_disposition).unwrap(),
            GenerationOutputDisposition::Published
        );
        assert!(preserved.result.is_none());
        assert_eq!(
            ResultDisposition::try_from(preserved.result_disposition).unwrap(),
            ResultDisposition::Unspecified
        );
    }

    struct WorkspaceRecognizer;
    struct BoundWorkspaceRecognizer;

    #[derive(Default)]
    struct HostSessionAdapter {
        sessions: Mutex<BTreeSet<String>>,
    }

    impl FormatWorkerAdapter for HostSessionAdapter {
        fn execute(
            &self,
            job: AdapterJob,
            context: JobExecutionContext,
        ) -> Result<AdapterResult, AdapterFailure> {
            context.check_cancelled()?;
            if job.source.is_some() {
                context.authorize_read_attempt()?;
                context.admit_read_completion()?;
            }
            if job.operation_key == "lifecycle.generate" {
                let delay_millis =
                    serde_json::from_slice::<serde_json::Value>(&job.private_request)
                        .ok()
                        .and_then(|value| value["delayMillis"].as_u64())
                        .unwrap_or(0)
                        .min(5_000);
                let plan = GenerationPlan {
                    outputs: vec![GenerationOutputIdentity {
                        output_key: "region-parquet".into(),
                        table: "region".into(),
                        format: "parquet".into(),
                        target_kind: InspectionTargetKindV1::from_static("parquetFile"),
                        target_shape: InspectionTargetShapeV1::File,
                        relative_output_path: "parquet/region.parquet".into(),
                        relative_open_path: "parquet/region.parquet".into(),
                    }],
                };
                return execute_generation_job(
                    &job,
                    &context,
                    plan,
                    &|_: &GenerationPlan,
                      staging: &prisena_format_worker_runtime::GenerationStaging<'_>,
                      context: &JobExecutionContext| {
                        context.check_cancelled()?;
                        let deadline = std::time::Instant::now()
                            + std::time::Duration::from_millis(delay_millis);
                        while std::time::Instant::now() < deadline {
                            context.check_cancelled()?;
                            std::thread::sleep(std::time::Duration::from_millis(1));
                        }
                        std::io::Write::write_all(
                            &mut staging.create_file("parquet/region.parquet")?,
                            b"fake",
                        )
                        .map_err(|_| AdapterFailure::new("writeFailed", "generation"))?;
                        Ok(GenerationExecution {
                            private_result: br#"{"complete":true}"#.to_vec(),
                            outputs: vec![GenerationWrittenOutput {
                                output_key: "region-parquet".into(),
                                table: "region".into(),
                                format: "parquet".into(),
                                target_kind: InspectionTargetKindV1::from_static("parquetFile"),
                                target_shape: InspectionTargetShapeV1::File,
                                row_count: 5,
                                byte_count: 4,
                                relative_output_path: "parquet/region.parquet".into(),
                                relative_open_path: "parquet/region.parquet".into(),
                            }],
                        })
                    },
                );
            }
            if job.operation_key == "lifecycle.open" {
                let captured = job
                    .source
                    .as_ref()
                    .is_some_and(|source| source.is_captured_copy());
                if captured {
                    let (file, provenance) =
                        job.source.as_ref().unwrap().captured_copy_file().unwrap();
                    assert!(file.path().as_os_str().is_empty());
                    assert_eq!(file.descriptor().metadata().unwrap().len(), provenance.size);
                    if job.private_request == b"fail-copy" {
                        return Err(AdapterFailure::new("parquetCaptureFailed", "parquet"));
                    }
                }
                let session_id = if captured {
                    format!("captured-{}", job.job_id)
                } else {
                    "worker-session-reused".to_owned()
                };
                let mut sessions = self
                    .sessions
                    .lock()
                    .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
                if !sessions.insert(session_id.clone()) {
                    return Err(AdapterFailure::new("duplicateSession", "session"));
                }
                let mut private_result = serde_json::json!({
                    "revision": format!("revision-{}", job.job_id), "overview": "complete",
                });
                if captured {
                    let (_, provenance) =
                        job.source.as_ref().unwrap().captured_copy_file().unwrap();
                    private_result["capturedCopy"] = serde_json::json!(true);
                    private_result["sourceRevision"] =
                        serde_json::json!(provenance.content_revision());
                }
                return Ok(AdapterResult {
                    private_result: serde_json::to_vec(&private_result).unwrap().into(),
                    published_session_id: Some(session_id),
                    query_run: None,
                    generation_result: None,
                });
            }
            let session_id = job
                .session_id
                .as_deref()
                .ok_or_else(|| AdapterFailure::new("missingSession", "session"))?;
            if !self
                .sessions
                .lock()
                .map_err(|_| AdapterFailure::new("adapterState", "session"))?
                .contains(session_id)
            {
                return Err(AdapterFailure::new("unknownSession", "session"));
            }
            if let Some(outcome) = serde_json::from_slice::<serde_json::Value>(&job.private_request)
                .ok()
                .and_then(|request| request["evidence"].as_str().map(str::to_owned))
            {
                return host_test_query_with_evidence(&job, &context, &outcome);
            }
            let query_run = if job.operation_key == "lifecycle.query" {
                // Every Query states the segment it staged: here its plan
                // phases alone, as a Run with metrics off.
                let mut writer = context
                    .evidence_writer()
                    .ok_or_else(|| AdapterFailure::new("missingEvidenceWriter", "query"))?;
                writer.write_head(br#"{"record":"head"}"#).unwrap();
                writer
                    .write_plan_line(br#"{"record":"planPhase"}"#)
                    .unwrap();
                let segment = writer.finish(br#"{"record":"end"}"#).unwrap();
                let run = host_test_query_run(&job, &segment, false, false);
                context.stage_run_evidence(prisena_format_worker_runtime::QueryRunEvidence {
                    segment,
                    interrupted_run: None,
                })?;
                Some(run)
            } else {
                None
            };
            Ok(AdapterResult {
                private_result: br#"{"result":"complete"}"#.to_vec().into(),
                published_session_id: None,
                query_run,
                generation_result: None,
            })
        }

        fn project_retained(
            &self,
            request: RetainedProjectionRequest,
        ) -> Result<AdapterResult, AdapterFailure> {
            if !self
                .sessions
                .lock()
                .map_err(|_| AdapterFailure::new("adapterState", "session"))?
                .contains(&request.session_id)
            {
                return Err(AdapterFailure::new("unknownSession", "session"));
            }
            Ok(AdapterResult {
                private_result: serde_json::to_vec(&serde_json::json!({
                    "kind": "structure",
                    "items": ["retained"],
                }))
                .unwrap()
                .into(),
                published_session_id: None,
                query_run: None,
                generation_result: None,
            })
        }

        fn release_session(&self, session_id: &str) {
            self.sessions.lock().unwrap().remove(session_id);
        }

        fn release_owner(&self, _owner: &OwnerReference) {
            self.sessions.lock().unwrap().clear();
        }
    }

    /// The test segment's one metric line: its segment spans two chunks.
    const HOST_TEST_METRIC_BYTES: usize = 1_500_000;

    /// The test segment: its head, its metric line and its end record.
    fn host_test_segment_bytes() -> Vec<u8> {
        let mut bytes = br#"{"record":"head"}"#.to_vec();
        bytes.push(b'\n');
        bytes.extend(vec![b'm'; HOST_TEST_METRIC_BYTES]);
        bytes.push(b'\n');
        bytes.extend(br#"{"record":"end"}"#);
        bytes.push(b'\n');
        bytes
    }

    /// A lifecycle Query that keeps Run Evidence (ADR-0181): `succeed`
    /// returns its Results beside the test segment; `fail` fails and
    /// `cancel` holds until canceled, each leaving the segment beside an
    /// interrupted envelope.
    fn host_test_query_with_evidence(
        job: &AdapterJob,
        context: &JobExecutionContext,
        outcome: &str,
    ) -> Result<AdapterResult, AdapterFailure> {
        if outcome == "cancel" {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !context.is_cancelled() && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        let refused = |_| AdapterFailure::new("evidenceRefused", "query");
        let mut writer = context
            .evidence_writer()
            .ok_or_else(|| AdapterFailure::new("missingEvidenceWriter", "query"))?;
        writer
            .write_metric_line(&vec![b'm'; HOST_TEST_METRIC_BYTES])
            .map_err(refused)?;
        writer
            .write_head(br#"{"record":"head"}"#)
            .map_err(refused)?;
        let segment = writer.finish(br#"{"record":"end"}"#).map_err(refused)?;
        let interrupted = outcome != "succeed";
        let run = host_test_query_run(job, &segment, true, interrupted);
        context.stage_run_evidence(prisena_format_worker_runtime::QueryRunEvidence {
            segment,
            interrupted_run: interrupted.then(|| run.clone()),
        })?;
        match outcome {
            "succeed" => Ok(AdapterResult {
                private_result: br#"{"result":"complete"}"#.to_vec().into(),
                published_session_id: None,
                query_run: Some(run),
                generation_result: None,
            }),
            "fail" => Err(AdapterFailure::new("queryExecutionFailed", "query")),
            _ => Err(AdapterFailure::canceled()),
        }
    }

    /// The envelope of a lifecycle Query that staged `segment`: its metric
    /// line kept or no metrics, and no Results when `interrupted`.
    fn host_test_query_run(
        job: &AdapterJob,
        segment: &prisena_format_worker_runtime::SealedEvidenceSegment,
        metrics: bool,
        interrupted: bool,
    ) -> QueryRunEnvelopeV1 {
        use prisena_format_plugin_contract::{
            QueryCaptureOutcomeV1, QueryEvidenceKindV1, QueryEvidenceSegmentV1,
            runtime_evidence_availability_v1,
        };
        let capture = match (metrics, interrupted) {
            (false, _) => QueryCaptureOutcomeV1::NotCollected,
            (true, false) => QueryCaptureOutcomeV1::Complete,
            (true, true) => QueryCaptureOutcomeV1::Partial,
        };
        let evidence_segment = QueryEvidenceSegmentV1 {
            bytes: segment.encoded_bytes(),
            chunk_bytes: prisena_format_plugin_contract::QUERY_EVIDENCE_CHUNK_BYTES,
            chunks: segment.chunk_count(),
            plan_phases: 1,
            operator_instances: u32::from(metrics),
            observations: u64::from(metrics),
            summaries: 0,
            plan_phases_not_kept: Vec::new(),
        };
        let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        });
        let declaration = catalog
            .operations
            .iter()
            .find(|operation| operation.operation_key == "lifecycle.query")
            .and_then(|operation| operation.query.as_ref())
            .expect("lifecycle Query declaration");
        QueryRunEnvelopeV1 {
            schema_version: QUERY_RUN_ENVELOPE_SCHEMA_V1.into(),
            run_id: job.job_id.clone(),
            function_id: job.function_id.clone(),
            worker: QueryWorkerBindingV1 {
                worker_group_id: job.worker_group_id.clone(),
                process_epoch: job.process_epoch.clone(),
                operation_key: job.operation_key.clone(),
            },
            target: QueryTargetBindingV1 {
                target_kind: job
                    .target_kind
                    .clone()
                    .unwrap_or(InspectionTargetKindV1::from_static("parquetFile")),
                private_binding_schema: QueryProfileIdentityV1 {
                    profile_id: "target.lifecycle.v1".into(),
                    sha256: Sha256Digest("f".repeat(64)),
                },
                revision: "revision-test".into(),
            },
            engine: QueryEngineBindingV1 {
                engine_id: "datafusion".into(),
                version: QueryEngineVersionV1::Available {
                    version: "54.1.0".into(),
                },
                execution_locus: QueryExecutionLocusV1::WorkerProcess,
            },
            job_policy_revision: job.policy_revision.clone(),
            job_policy: job.job_policy,
            admission_policy_revision: job.admission_policy_revision.clone(),
            resources: job.query_resources.clone().unwrap_or_default(),
            settings: job
                .query_settings
                .clone()
                .unwrap_or(QuerySettingsSnapshotV1 {
                    schema: declaration.settings_schema.clone(),
                    values: vec![QuerySettingValueV1::Integer {
                        key: "queryEngine.batchSize".into(),
                        value: 8_192,
                    }],
                }),
            result_coverage: (!interrupted).then(|| QueryResultCoverageV1 {
                total_rows: 0,
                retained_rows: 0,
                total_batches: 0,
                retained_batch_summaries: 0,
                total_cells: 0,
                retained_cells: 0,
                total_plan_artifacts: 1,
                retained_plan_artifacts: 1,
                cell_character_limit: job.result_policy.cell_characters,
                result_payload_bytes: br#"{"result":"complete"}"#.len() as u64,
                result_payload_limit_bytes: job.result_policy.payload_bytes,
                complete_execution: true,
            }),
            capture,
            evidence_segment,
            evidence: declaration
                .evidence
                .iter()
                .map(|item| {
                    let (availability, reason) = match item.kind {
                        QueryEvidenceKindV1::Metrics | QueryEvidenceKindV1::Profile => {
                            runtime_evidence_availability_v1(&capture)
                        }
                        _ => (QueryEvidenceAvailabilityV1::Available, None),
                    };
                    QueryEvidenceOutcomeV1 {
                        kind: item.kind,
                        profile: item.profile.clone(),
                        execution_binding: item.execution_binding,
                        availability,
                        reason: reason.map(Into::into),
                    }
                })
                .collect(),
        }
    }

    impl crate::workspace_root::WorkspaceFormatRecognizer for WorkspaceRecognizer {
        fn bind_local_root(
            &self,
            _root: &Path,
        ) -> Result<Arc<dyn crate::workspace_root::BoundWorkspaceFormatRecognizer>, String>
        {
            Ok(Arc::new(BoundWorkspaceRecognizer))
        }
    }

    impl crate::workspace_root::BoundWorkspaceFormatRecognizer for BoundWorkspaceRecognizer {
        fn recognize(
            &self,
            candidate_relative_path: &Path,
        ) -> crate::workspace_root::WorkspaceFormatRecognition {
            if candidate_relative_path
                .extension()
                .is_some_and(|extension| extension == "test")
            {
                crate::workspace_root::WorkspaceFormatRecognition::Candidate {
                    format_id: "parquet".into(),
                }
            } else {
                crate::workspace_root::WorkspaceFormatRecognition::NotTarget
            }
        }
    }

    pub(crate) fn frozen_policy() -> FrozenHostJobPolicy {
        FrozenHostJobPolicy::new(
            0,
            WorkerJobSettingsV1::default(),
            WorkerOpenReadPolicyV1::default(),
        )
        .unwrap()
    }

    fn run_generation(
        workbench: &Workbench,
        _worker: &WorkerConnection,
        destination: &SelectedGenerationDestination,
        generation_id: &str,
        directory_name: &str,
    ) -> PublishedGenerationBinding {
        let sequence = workbench
            .prepare_generation(
                "lifecycle.generate",
                generation_id,
                destination,
                directory_name,
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let job_id = workbench.submit_prepared(sequence).unwrap();
        let reference = wait_for_result(workbench, &job_id);
        let terminal = workbench.poll_job(&job_id).unwrap().unwrap();
        assert_eq!(
            GenerationOutputDisposition::try_from(terminal.generation_output_disposition).unwrap(),
            GenerationOutputDisposition::Published
        );
        let fetched = workbench.fetch_result(&job_id).unwrap().unwrap();
        assert_eq!(fetched.reference, reference);
        let receipt = workbench
            .accept_decoded_result(&job_id, fetched.reference)
            .unwrap();
        assert!(matches!(
            receipt.disposition,
            AckDisposition::Claimed | AckDisposition::AlreadyApplied
        ));
        receipt.published_generation.unwrap()
    }

    fn bound_remote_source() -> (Arc<SessionSourceAuthority>, String) {
        let directory = tempfile::tempdir().unwrap();
        let settings = match NativeSettings::open(directory.path()).unwrap() {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("isolated settings start empty"),
        };
        let mut authority = ConnectionAuthority::new(settings);
        let created = authority
            .apply(ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Remote".into(),
                presentation_order: 0,
                endpoint: ConnectionEndpoint::AwsRegional {
                    region: "us-east-1".into(),
                },
                addressing: Addressing::VirtualHostedStyle,
                transport: TransportSecurity::HttpsSystemTrust,
                credential_source: CredentialSourceIntent::Anonymous,
            })
            .unwrap();
        let ConnectionMutationOutcome::Applied(created) = created else {
            panic!("anonymous connection is applied directly")
        };
        let ConnectionMutationTarget::Connection {
            connection_id,
            connection_revision,
            ..
        } = created.target
        else {
            panic!("connection mutation returns identities")
        };
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: connection_id.clone(),
                display_name: "Remote root".into(),
                bucket: "bucket".into(),
                prefix: String::new(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .unwrap();
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("mount is applied directly")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("mount mutation returns identity")
        };
        let source = authority
            .bind_session_source(AccessIntent {
                connection_id,
                connection_revision: connection_revision.clone(),
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .unwrap();
        (Arc::new(source), connection_revision)
    }

    #[test]
    fn private_payload_and_job_target_are_closed_and_bounded() {
        assert!(PrivateFormatPayload::new(vec![0; 1024]).is_ok());
        assert!(
            PrivateFormatPayload::new(vec![0; MAX_OPERATION_PRIVATE_PAYLOAD_BYTES as usize + 1])
                .is_err()
        );
        let target: FormatJobTarget = serde_json::from_value(serde_json::json!({
            "kind": "session",
            "sessionHandle": "handle-1"
        }))
        .unwrap();
        assert!(matches!(target, FormatJobTarget::Session { .. }));
        assert!(
            serde_json::from_value::<FormatJobTarget>(serde_json::json!({
                "kind": "session",
                "sessionHandle": "handle-1",
                "path": "/tmp/forbidden"
            }))
            .is_err()
        );
    }

    #[test]
    fn worker_failures_keep_actionable_state_and_owner_categories() {
        let conflict = SelectedHostError::from(WorkerConnectionError::Conflict);
        assert_eq!(conflict.code, SelectedHostErrorCode::RequestConflict);
        assert_eq!(conflict.subject, "job-conflict");
        let missing = SelectedHostError::from(WorkerConnectionError::NotFound);
        assert_eq!(missing.code, SelectedHostErrorCode::ReferenceNotFound);
        assert_eq!(missing.subject, "worker-reference");
        let denied = SelectedHostError::from(WorkerConnectionError::PermissionDenied);
        assert_eq!(denied.code, SelectedHostErrorCode::PermissionDenied);
        assert_eq!(denied.subject, "worker-owner");
        let oversized = SelectedHostError::from(WorkerConnectionError::RequestTooLarge);
        assert_eq!(oversized.code, SelectedHostErrorCode::PayloadTooLarge);
        assert_eq!(oversized.subject, "job-request");
    }

    #[test]
    fn generation_binding_is_window_owned_current_and_survives_worker_loss() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker("worker-generation", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-generation".into(),
                "epoch-generation".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-generation").unwrap();
        let peer = process.create_workbench("window-generation-peer").unwrap();
        let output_parent = tempfile::tempdir().unwrap();
        let selection = workbench
            .select_generation_directory(output_parent.path().to_path_buf())
            .unwrap();
        let destination = SelectedGenerationDestination::Selected {
            directory_id: selection.directory_id.clone(),
        };

        let pending = workbench
            .prepare_generation(
                "lifecycle.generate",
                "generation-pending",
                &destination,
                "pending-output",
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let conflict = workbench
            .prepare_generation(
                "lifecycle.generate",
                "generation-conflict",
                &destination,
                "conflict-output",
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap_err();
        assert_eq!(conflict.code, SelectedHostErrorCode::OperationInFlight);
        let pending_job_id = workbench.submit_prepared(pending).unwrap();
        // A prepared Job is submitted once: the Worker does not deduplicate.
        assert_eq!(
            workbench.submit_prepared(pending).unwrap_err().code,
            SelectedHostErrorCode::OwnerMismatch
        );
        let pending_reference = wait_for_result(&workbench, &pending_job_id);
        workbench.poll_job(&pending_job_id).unwrap();
        let pending_result = workbench.fetch_result(&pending_job_id).unwrap().unwrap();
        assert_eq!(pending_result.reference, pending_reference);
        let first = workbench
            .accept_decoded_result(&pending_job_id, pending_result.reference)
            .unwrap()
            .published_generation
            .unwrap();

        let foreign = peer
            .prepare_generation(
                "lifecycle.generate",
                "generation-foreign",
                &destination,
                "foreign-output",
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap_err();
        assert_eq!(foreign.code, SelectedHostErrorCode::OwnerMismatch);

        let first_reference = first.outputs[0].output_reference.clone();
        let first_resolved = workbench
            .resolve_published_output(&first_reference)
            .unwrap();
        assert_eq!(fs::read(&first_resolved.path).unwrap(), b"fake");

        let second = run_generation(
            &workbench,
            &worker,
            &destination,
            "generation-current",
            "current-output",
        );
        let first_receipt = workbench.settle_job_result(&pending_job_id, true).unwrap();
        assert_eq!(first_receipt.published_generation.as_ref(), Some(&first));
        assert_eq!(first_receipt.disposition, AckDisposition::Claimed);
        assert_eq!(
            workbench.settle_job_result(&pending_job_id, true).unwrap(),
            first_receipt
        );
        assert_eq!(
            workbench
                .settle_job_result(&pending_job_id, false)
                .unwrap()
                .disposition,
            AckDisposition::Unavailable
        );
        let stale = workbench
            .resolve_published_output(&first_reference)
            .unwrap_err();
        assert_eq!(stale.code, SelectedHostErrorCode::ReferenceNotFound);
        let second_resolved = workbench
            .resolve_published_output(&second.outputs[0].output_reference)
            .unwrap();
        assert_eq!(fs::read(&second_resolved.path).unwrap(), b"fake");

        let delayed_sequence = workbench
            .prepare_generation(
                "lifecycle.generate",
                "generation-delayed-receipt",
                &destination,
                "delayed-output",
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let delayed_job_id = workbench.submit_prepared(delayed_sequence).unwrap();
        let delayed_reference = wait_for_result(&workbench, &delayed_job_id);
        workbench.poll_job(&delayed_job_id).unwrap();
        let delayed_result = workbench.fetch_result(&delayed_job_id).unwrap().unwrap();
        assert_eq!(delayed_result.reference, delayed_reference);
        let latest = run_generation(
            &workbench,
            &worker,
            &destination,
            "generation-latest",
            "latest-output",
        );
        let delayed_receipt = workbench
            .accept_decoded_result(&delayed_job_id, delayed_result.reference)
            .unwrap();
        assert!(delayed_receipt.published_generation.is_none());
        assert!(
            workbench
                .resolve_published_output(&latest.outputs[0].output_reference)
                .is_ok()
        );
        let second = latest;

        worker.abort();
        assert_eq!(
            fs::read(
                workbench
                    .resolve_published_output(&second.outputs[0].output_reference)
                    .unwrap()
                    .path
            )
            .unwrap(),
            b"fake"
        );
        assert_eq!(
            workbench
                .resolve_published_generation_directory(&second.generation_id)
                .unwrap(),
            output_parent
                .path()
                .canonicalize()
                .unwrap()
                .join("latest-output")
        );

        let (replacement_worker, replacement_runtime) =
            connected_worker("worker-generation-replacement", 2);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-generation".into(),
                "epoch-generation-replacement".into(),
                Arc::clone(&replacement_worker),
            )
            .unwrap();
        workbench
            .accept_published_output_source(
                "lifecycle.open",
                "open-generated-after-loss",
                &second.outputs[0].output_reference,
            )
            .unwrap();
        let (open_job, open_reference, _) = completed_preaccepted_open(
            &workbench,
            &replacement_worker,
            "open-generated-after-loss",
        );
        assert!(
            workbench
                .accept_decoded_result(&open_job, open_reference)
                .unwrap()
                .attachment
                .is_some()
        );

        let latest_path = output_parent.path().join("latest-output");
        fs::rename(
            &latest_path,
            output_parent.path().join("latest-output-original"),
        )
        .unwrap();
        fs::create_dir(&latest_path).unwrap();
        let changed = workbench
            .resolve_published_generation_directory(&second.generation_id)
            .unwrap_err();
        assert_eq!(changed.code, SelectedHostErrorCode::InvalidAuthority);

        workbench.fence();
        peer.fence();
        let _ = workbench.shutdown();
        let _ = peer.shutdown();
        let _ = replacement_worker.shutdown();
        let _ = runtime.join();
        let _ = replacement_runtime.join();
    }

    #[test]
    fn active_generation_worker_loss_becomes_terminal_unknown() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker("worker-generation-active-loss", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-generation-active-loss".into(),
                "epoch-generation-active-loss".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = process
            .create_workbench("window-generation-active-loss")
            .unwrap();
        let output_parent = tempfile::tempdir().unwrap();
        let selection = workbench
            .select_generation_directory(output_parent.path().to_path_buf())
            .unwrap();
        let sequence = workbench
            .prepare_generation(
                "lifecycle.generate",
                "generation-active-loss",
                &SelectedGenerationDestination::Selected {
                    directory_id: selection.directory_id,
                },
                "active-loss-output",
                PrivateFormatPayload::new(br#"{"delayMillis":500}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let job_id = workbench.submit_prepared(sequence).unwrap();
        for _ in 0..100 {
            let snapshot = workbench.poll_job(&job_id).unwrap().unwrap();
            if JobState::try_from(snapshot.state).unwrap() == JobState::Running {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }

        worker.abort();
        let lost = workbench.poll_job(&job_id).unwrap().unwrap();

        assert_eq!(JobState::try_from(lost.state).unwrap(), JobState::Failed);
        assert_eq!(lost.failure.unwrap().code.as_deref(), Some("workerLost"));
        assert_eq!(
            GenerationOutputDisposition::try_from(lost.generation_output_disposition).unwrap(),
            GenerationOutputDisposition::Unknown
        );
        assert!(
            lock(&workbench.state)
                .unwrap()
                .unfinished_generation
                .is_none()
        );
        assert!(!output_parent.path().join("active-loss-output").exists());

        workbench.fence();
        let _ = workbench.shutdown();
        let _ = runtime.join();
    }

    #[test]
    fn each_window_is_unique_and_shutdown_releases_its_registration() {
        let process = Arc::new(ProcessWorkbenchRuntime::default());
        let first = process.create_workbench("window-1").unwrap();
        assert!(process.create_workbench("window-1").is_err());
        first.fence();
        assert!(first.ownership_snapshot().closed);
        first.shutdown().unwrap();
        assert!(process.create_workbench("window-1").is_ok());
    }

    #[test]
    fn lazy_policy_state_rejects_changed_values_at_one_document_revision() {
        let registry = FormatWorkerRegistry::default();
        let settings = WorkerJobSettingsV1 {
            queued_jobs: 32,
            queued_jobs_per_window: 16,
            ..WorkerJobSettingsV1::default()
        };
        registry.apply_worker_job_settings(7, settings).unwrap();
        assert_eq!(
            registry.worker_policy_status().unwrap(),
            WorkerPolicyStatus {
                committed_revision: 7,
                applied_revision: None,
                constraint: Some(WorkerJobPolicyConstraint::WorkerUnavailable),
            }
        );

        let error = registry
            .apply_worker_job_settings(
                7,
                WorkerJobSettingsV1 {
                    queued_jobs: 48,
                    queued_jobs_per_window: 16,
                    ..settings
                },
            )
            .unwrap_err();
        assert_eq!(error.code, SelectedHostErrorCode::RequestConflict);
        assert_eq!(
            registry.worker_policy_status().unwrap().committed_revision,
            7
        );
    }

    #[test]
    fn resource_readings_are_fresh_epoch_scoped_and_unavailable_workers_are_unknown() {
        let registry = FormatWorkerRegistry::default();
        assert!(registry.worker_query_resource_status().unwrap().is_empty());
        let settings = WorkerJobSettingsV1 {
            query_memory_mib: Some(256),
            query_execution_units: Some(4),
            ..WorkerJobSettingsV1::default()
        };
        registry.apply_worker_job_settings(9, settings).unwrap();
        let (first, runtime) = connected_worker("worker-resource-first", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-first".into(),
                "epoch-first".into(),
                Arc::clone(&first),
            )
            .unwrap();
        let initial = registry.worker_query_resource_status().unwrap().remove(0);
        let before = initial.status.unwrap();
        assert_eq!(before.target_revision, "settings-9");
        registry.apply_worker_job_settings(9, settings).unwrap();
        let fresh = registry
            .worker_query_resource_status()
            .unwrap()
            .remove(0)
            .status
            .unwrap();
        assert!(fresh.reading_sequence > before.reading_sequence);
        {
            let mut state = registry.state.lock().unwrap();
            let registered = state.workers.get_mut("test.parquet.worker").unwrap();
            let old = prisena_format_plugin_contract::grpc_wire::QueryResourceStatus {
                reading_sequence: before.reading_sequence,
                ..Default::default()
            };
            adopt_query_resource_reading(registered, Some(&old));
            assert_eq!(registered.query_resources.as_ref().unwrap(), &fresh);
        }
        first.shutdown().unwrap();
        runtime.join().unwrap().unwrap();
        let lost = registry.worker_query_resource_status().unwrap().remove(0);
        assert!(lost.status.is_none());
        assert!(lost.read_document_revision.is_none());
        let (next, runtime) = connected_worker("worker-resource-next", 2);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-next".into(),
                "epoch-next".into(),
                Arc::clone(&next),
            )
            .unwrap();
        let restarted = registry.worker_query_resource_status().unwrap().remove(0);
        assert_eq!(restarted.worker.epoch_reference, "epoch-next");
        assert_eq!(
            restarted.status.as_ref().unwrap().target_memory_mib,
            Some(256)
        );
        assert_eq!(restarted.status.as_ref().unwrap().execution_units_in_use, 0);
        assert!(restarted.status.as_ref().unwrap().reading_sequence < fresh.reading_sequence);
        next.shutdown().unwrap();
        runtime.join().unwrap().unwrap();
    }

    #[test]
    fn concurrent_registration_adopts_a_newer_ack_instead_of_failing_the_old_request() {
        let registry = FormatWorkerRegistry::default();
        registry
            .apply_worker_job_settings(6, WorkerJobSettingsV1::default())
            .unwrap();
        let (worker, runtime) = connected_worker("worker-policy-interleave", 1);
        let binding = WorkerPresentationBinding {
            worker_group_id: "test.parquet.worker".into(),
            entry_reference: "entry-policy-interleave".into(),
            epoch_reference: "epoch-policy-interleave".into(),
        };
        let first = AtomicBool::new(true);
        registry
            .register_with_policy_acknowledgement(
                binding.clone(),
                Arc::clone(&worker),
                |revision, settings| {
                    assert!(first.swap(false, Ordering::SeqCst));
                    assert_eq!(revision, 6);
                    // R1 pauses after reading revision 6. A commit and R2 then finish
                    // revision 7 on the exact same cold-start connection.
                    registry.apply_worker_job_settings(7, settings).unwrap();
                    registry
                        .register_connection(
                            binding.worker_group_id.clone(),
                            binding.entry_reference.clone(),
                            binding.epoch_reference.clone(),
                            Arc::clone(&worker),
                        )
                        .unwrap();
                    worker.apply_worker_job_settings(revision, settings)
                },
            )
            .unwrap();
        let status = registry.worker_policy_status().unwrap();
        assert_eq!(status.applied_revision, Some(7));
        assert_eq!(status.constraint, None);
        assert!(registry.route("lifecycle.open").is_ok());
        worker.shutdown().unwrap();
        runtime.join().unwrap().unwrap();
    }

    #[test]
    fn worker_presentation_references_are_distinct_from_wire_ids() {
        let epoch = "worker-entry-0123456789abcdef0123456789abcdef:epoch-1";
        assert!(valid_worker_reference(epoch));
        assert!(!valid_id(epoch));
        for invalid in [
            "",
            ":epoch-1",
            "entry/epoch-1",
            "entry..epoch",
            "entry\nepoch",
        ] {
            assert!(!valid_worker_reference(invalid));
        }
        assert!(!valid_worker_reference(&"a".repeat(97)));
    }

    #[test]
    fn a_deferred_provider_route_refuses_a_changed_source_lease_policy() {
        use prisena_format_plugin_contract::{
            LocalFileReadLeaseModeV1, LocalFileReadLeasePolicyV1,
        };
        let registry = FormatWorkerRegistry::default();
        let (worker, runtime) = connected_worker("epoch-source-policy", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-policy".into(),
                "epoch-source-policy".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let mut route = registry.route("lifecycle.open").unwrap();
        let plain = ProviderOperation::bound(&route);
        assert!(plain.matches(&route));
        let bound_plain = OpeningRoute::Bound(Box::new(route.clone()));
        assert!(bound_plain.can_bind(&route));
        let policy = LocalFileReadLeasePolicyV1 {
            mode: LocalFileReadLeaseModeV1::SharedOfdWholeFile,
            maximum_source_bytes: 1024,
            absent_suffixes: vec![".wal".into()],
        };
        route.declaration.local_file_read_lease = Some(policy);
        assert!(!plain.matches(&route));
        assert!(!bound_plain.can_bind(&route));
        let leased = ProviderOperation::bound(&route);
        assert!(OpeningRoute::AwaitingProvider(Box::new(leased.clone())).can_bind(&route));
        route
            .declaration
            .local_file_read_lease
            .as_mut()
            .unwrap()
            .absent_suffixes
            .clear();
        assert!(!leased.matches(&route));
        route.declaration.local_file_read_lease = None;
        assert!(!leased.matches(&route));
        worker.shutdown().unwrap();
        runtime.join().unwrap().unwrap();
    }

    #[test]
    fn cold_start_open_accepts_source_before_worker_registration() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        registry
            .apply_worker_job_settings(7, WorkerJobSettingsV1::default())
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-cold-open").unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/prisena-demo.parquet")
            .canonicalize()
            .unwrap();
        workbench
            .accept_local_source(
                "lifecycle.open",
                "cold-open",
                LocalSourceSelection::StandaloneFile(&fixture),
            )
            .expect("source acceptance must not depend on a running Worker");
        assert_eq!(
            registry.worker_policy_status().unwrap().applied_revision,
            None
        );
        let target = FormatJobTarget::Opening {
            open_request_id: "cold-open".into(),
        };
        assert_eq!(
            workbench
                .prepare_job(
                    "lifecycle.open",
                    &target,
                    PrivateFormatPayload::new(Vec::new()).unwrap(),
                    frozen_policy()
                )
                .unwrap_err()
                .code,
            SelectedHostErrorCode::UnknownOperation
        );

        let (worker, runtime) = connected_worker("worker-cold-open", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "worker-entry-0123456789abcdef0123456789abcdef".into(),
                "worker-entry-0123456789abcdef0123456789abcdef:epoch-1".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        assert_eq!(
            registry.worker_policy_status().unwrap().applied_revision,
            Some(7)
        );
        let (job_id, reference, _) = completed_preaccepted_open(&workbench, &worker, "cold-open");
        let delivery = workbench.accept_decoded_result(&job_id, reference).unwrap();
        assert!(delivery.attachment.is_some());
        let _ = workbench.shutdown();
        let _ = worker.shutdown();
        let _ = runtime.join();
    }

    #[test]
    fn one_batched_poll_reads_every_job_of_a_connection_in_request_order() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-batched-poll").unwrap();
        let (worker, runtime) = connected_worker("worker-batched-poll", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "worker-entry-batched".into(),
                "worker-entry-batched:epoch-1".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let (first, _, _) = completed_open(&workbench, &worker, "open-batched-1");
        // The adapter publishes one Session at a time: a second Open fails.
        let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
        workbench
            .accept_local_source(
                "lifecycle.open",
                "open-batched-2",
                LocalSourceSelection::StandaloneFile(&executable),
            )
            .unwrap();
        let second = workbench
            .submit_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: "open-batched-2".into(),
                },
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !snapshot_is_terminal(&workbench.poll_job(&second).unwrap().unwrap()) {
            assert!(std::time::Instant::now() < deadline, "Job did not finish");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(
            workbench
                .job_worker(&first)
                .map(|worker| worker.epoch_reference),
            Some("worker-entry-batched:epoch-1".to_owned())
        );
        assert_eq!(workbench.job_worker("job-untracked"), None);

        let readings =
            workbench.poll_jobs(&[second.clone(), "job-untracked".to_owned(), first.clone()]);
        assert_eq!(readings.len(), 3);
        let job_of = |reading: &Result<Option<JobSnapshot>, SelectedHostError>| {
            reading
                .as_ref()
                .unwrap()
                .as_ref()
                .and_then(|snapshot| snapshot.job.as_ref())
                .and_then(|job| job.job_id.clone())
        };
        // Each reading names the Host Job it answers, never the Worker's.
        assert_eq!(job_of(&readings[0]), Some(second.clone()));
        assert!(matches!(readings[1], Ok(None)));
        assert_eq!(job_of(&readings[2]), Some(first.clone()));
        let state_of = |reading: &Result<Option<JobSnapshot>, SelectedHostError>| {
            JobState::try_from(reading.as_ref().unwrap().as_ref().unwrap().state).unwrap()
        };
        assert_eq!(state_of(&readings[0]), JobState::Failed);
        assert_eq!(state_of(&readings[2]), JobState::Succeeded);

        // A lost connection fails the Job whose result is still unclaimed;
        // the one that settled keeps its final reading.
        worker.abort();
        let lost = workbench.poll_jobs(&[first, second]);
        assert!(
            lost[0]
                .as_ref()
                .is_err_and(|error| error.code == SelectedHostErrorCode::WorkerEpochFailed)
        );
        assert_eq!(state_of(&lost[1]), JobState::Failed);
        let _ = workbench.shutdown();
        let _ = runtime.join();
    }

    #[test]
    fn each_window_forgets_its_settled_jobs_on_a_shared_connection() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let first = process.create_workbench("window-forget-first").unwrap();
        let second = process.create_workbench("window-forget-second").unwrap();
        let (worker, runtime) = connected_worker("worker-forget", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "worker-entry-forget".into(),
                "worker-entry-forget:epoch-1".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let executable = std::env::current_exe().unwrap().canonicalize().unwrap();

        // The first Window's Open completes and its result waits, fetched but
        // neither attached nor discarded: the Window keeps it.
        let (pending_job, pending_reference, _) =
            completed_open(&first, &worker, "open-forget-pending");
        let binding = first.job_worker(&pending_job).unwrap();
        assert_eq!(first.forget_settled_jobs(&binding).unwrap(), 0);

        // The second Window's Open fails (the adapter holds one Session at a
        // time); a terminal Job without a result settles at its reading.
        second
            .accept_local_source(
                "lifecycle.open",
                "open-forget-failed",
                LocalSourceSelection::StandaloneFile(&executable),
            )
            .unwrap();
        let failed = second
            .submit_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: "open-forget-failed".into(),
                },
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !snapshot_is_terminal(&second.poll_job(&failed).unwrap().unwrap()) {
            assert!(std::time::Instant::now() < deadline, "Job did not finish");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        // Each Window forgets only its own settled Jobs.
        assert_eq!(second.forget_settled_jobs(&binding).unwrap(), 1);
        assert_eq!(second.job_worker(&failed), None);
        assert_eq!(first.job_worker(&pending_job), Some(binding.clone()));
        // Settling the result forgets the first Window's Job at once.
        assert_eq!(
            first
                .discard_result(&pending_job, pending_reference)
                .unwrap(),
            AckDisposition::Discarded
        );
        assert_eq!(first.job_worker(&pending_job), None);
        assert_eq!(first.forget_settled_jobs(&binding).unwrap(), 0);

        let _ = first.shutdown();
        let _ = second.shutdown();
        let _ = worker.shutdown();
        let _ = runtime.join();
    }

    #[test]
    fn an_unclaimed_result_is_forgotten_once_the_worker_has_expired_it() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-forget-unclaimed").unwrap();
        let (worker, runtime) = connected_worker("worker-forget-unclaimed", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "worker-entry-unclaimed".into(),
                "worker-entry-unclaimed:epoch-1".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        // A completed Open whose result the WebView never acknowledges or
        // discards, for example because its fetch failed.
        let (job, _, _) = completed_open(&workbench, &worker, "open-forget-unclaimed");
        let binding = workbench.job_worker(&job).unwrap();
        let expiry =
            std::time::Duration::from_secs(frozen_policy().values().unclaimed_result_seconds);
        let now = Instant::now();
        // Within its unclaimed-result time the Window keeps it.
        assert_eq!(
            workbench
                .forget_settled_jobs_at(&binding, now + expiry / 2)
                .unwrap(),
            0
        );
        assert!(workbench.job_worker(&job).is_some());
        // Once that time has passed since the Host read it terminal, the
        // Worker has expired it: it settles and leaves the Window.
        assert_eq!(
            workbench
                .forget_settled_jobs_at(&binding, now + expiry)
                .unwrap(),
            1
        );
        assert_eq!(workbench.job_worker(&job), None);

        let _ = workbench.shutdown();
        let _ = worker.shutdown();
        let _ = runtime.join();
    }

    #[test]
    fn cold_start_sources_respect_cancel_window_close_and_operation_binding() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-cold-cancel").unwrap();
        let closed = process.create_workbench("window-cold-closed").unwrap();
        let path = std::env::current_exe().unwrap().canonicalize().unwrap();
        for (owner, id, operation) in [
            (&workbench, "cancel", "lifecycle.open"),
            (&closed, "closed", "lifecycle.open"),
            (&workbench, "wrong-operation", "different.open"),
            (&workbench, "not-open", "lifecycle.project"),
        ] {
            owner
                .accept_local_source(operation, id, LocalSourceSelection::StandaloneFile(&path))
                .unwrap();
        }
        assert!(workbench.close_opening("cancel").unwrap());
        closed.shutdown().unwrap();
        let (worker, runtime) = connected_worker("worker-cold-cancel", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-cancel".into(),
                "epoch-cancel".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        for (owner, id, operation, expected) in [
            (&workbench, "cancel", "lifecycle.open", "open-source"),
            (&closed, "closed", "lifecycle.open", "window"),
            (
                &workbench,
                "wrong-operation",
                "lifecycle.open",
                "source-worker",
            ),
            (
                &workbench,
                "not-open",
                "lifecycle.project",
                "source-operation",
            ),
        ] {
            let error = owner
                .prepare_job(
                    operation,
                    &FormatJobTarget::Opening {
                        open_request_id: id.into(),
                    },
                    PrivateFormatPayload::new(Vec::new()).unwrap(),
                    frozen_policy(),
                )
                .unwrap_err();
            assert_eq!(error.subject, expected);
        }
        let _ = workbench.shutdown();
        let _ = worker.shutdown();
        let _ = runtime.join();
    }

    #[test]
    fn native_picker_disposal_never_removes_a_prepared_open_job() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("picker-prepared-window").unwrap();
        let path = std::env::current_exe().unwrap().canonicalize().unwrap();
        workbench
            .accept_local_source(
                "lifecycle.open",
                "picker-prepared-open",
                LocalSourceSelection::StandaloneFile(&path),
            )
            .unwrap();
        let (worker, runtime) = connected_worker("picker-prepared-worker", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "picker-prepared-entry".into(),
                "picker-prepared-epoch".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let sequence = workbench
            .prepare_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: "picker-prepared-open".into(),
                },
                PrivateFormatPayload::new(Vec::new()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        assert!(
            !workbench
                .close_pending_opening("picker-prepared-open")
                .unwrap()
        );
        assert!(
            lock(&workbench.state)
                .unwrap()
                .prepared
                .contains_key(&sequence)
        );
        assert!(workbench.close_opening("picker-prepared-open").unwrap());
        assert!(
            !lock(&workbench.state)
                .unwrap()
                .prepared
                .contains_key(&sequence)
        );
        let _ = workbench.shutdown();
        let _ = worker.shutdown();
        let _ = runtime.join();
    }

    #[test]
    fn cold_start_remote_source_revocation_prevents_later_dispatch() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-cold-remote").unwrap();
        let (authority, revision) = bound_remote_source();
        workbench
            .accept_remote_source(
                "lifecycle.open",
                "cold-remote",
                authority,
                RemoteSourceSelection::Object {
                    relative_key: "data.parquet".into(),
                },
            )
            .unwrap();
        assert_eq!(workbench.revoke_connection_revision(&revision).unwrap(), 0);
        let (worker, runtime) = connected_worker("worker-cold-remote", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-remote".into(),
                "epoch-remote".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let error = workbench
            .prepare_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: "cold-remote".into(),
                },
                PrivateFormatPayload::new(Vec::new()).unwrap(),
                frozen_policy(),
            )
            .unwrap_err();
        assert_eq!(error.code, SelectedHostErrorCode::PermissionDenied);
        assert_eq!(error.subject, "connection-revoked");
        let _ = workbench.shutdown();
        let _ = worker.shutdown();
        let _ = runtime.join();
    }

    #[test]
    fn a_remote_opens_credential_request_and_answer_travel_on_its_channel() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process
            .create_workbench("window-channel-credentials")
            .unwrap();
        let (authority, _) = bound_remote_source();
        workbench
            .accept_remote_source(
                "lifecycle.open",
                "channel-remote",
                authority,
                RemoteSourceSelection::Object {
                    relative_key: "data.parquet".into(),
                },
            )
            .unwrap();
        let (worker, runtime) = connected_worker("worker-channel-credentials", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-channel-credentials".into(),
                "epoch-channel-credentials".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let job_id = workbench
            .submit_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: "channel-remote".into(),
                },
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let mut changes = workbench
            .worker_job_changes(&workbench.job_worker(&job_id).unwrap())
            .unwrap();
        // The Worker pushes the credential request; nothing polls for it.
        let read = |workbench: &Workbench,
                    changes: &mut prisena_format_plugin_host::NativeJobChangesReceiver,
                    ready: fn(&JobSnapshot) -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                changes.borrow_and_update();
                let snapshot = workbench.poll_job(&job_id).unwrap().unwrap();
                if ready(&snapshot) {
                    return snapshot;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "the Job did not progress"
                );
                tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build()
                    .unwrap()
                    .block_on(async {
                        let _ = tokio::time::timeout(
                            std::time::Duration::from_secs(1),
                            changes.changed(),
                        )
                        .await;
                    });
            }
        };
        let awaiting = read(&workbench, &mut changes, |snapshot| {
            snapshot.credential_request.is_some() || snapshot_is_terminal(snapshot)
        });
        assert_eq!(
            JobState::try_from(awaiting.state).unwrap(),
            JobState::AwaitingCredentials
        );
        let mut different = awaiting.clone();
        different
            .credential_request
            .as_mut()
            .unwrap()
            .readiness_nonce = Some("different-ready".into());
        assert!(
            workbench
                .credential_resolution_for(&job_id, &different)
                .unwrap()
                .is_none()
        );
        let pending = workbench
            .credential_resolution_for(&job_id, &awaiting)
            .unwrap()
            .unwrap();
        let duplicate = pending.clone();
        assert!(
            workbench
                .credential_resolution_for(&job_id, &awaiting)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            workbench
                .supply_unavailable_credentials(pending, "credential-unavailable")
                .unwrap(),
            AckDisposition::Unavailable
        );
        // The retained request may still be the channel's last pushed snapshot;
        // answering its nonce must not authorize a second native resolution.
        assert!(
            workbench
                .credential_resolution_for(&job_id, &awaiting)
                .unwrap()
                .is_none()
        );
        assert!(
            workbench
                .supply_unavailable_credentials(duplicate, "credential-unavailable")
                .is_err()
        );
        let failed = read(&workbench, &mut changes, snapshot_is_terminal);
        assert_eq!(JobState::try_from(failed.state).unwrap(), JobState::Failed);
        assert_eq!(
            failed.failure.and_then(|failure| failure.code).as_deref(),
            Some("credentialUnavailable")
        );
        assert!(
            workbench
                .credential_resolution_for(&job_id, &awaiting)
                .unwrap()
                .is_none()
        );
        let _ = workbench.shutdown();
        let _ = worker.shutdown();
        let _ = runtime.join();
    }

    #[test]
    fn accepted_local_source_survives_root_remove_but_not_another_window() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-source").unwrap();
        let peer = process.create_workbench("window-peer").unwrap();
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("selected.test"), b"selected").unwrap();
        let root = workbench
            .workspace()
            .bind_local(directory.path().to_path_buf(), &WorkspaceRecognizer)
            .unwrap();
        workbench
            .accept_local_source(
                "lifecycle.open",
                "open-source",
                LocalSourceSelection::StandaloneFile(&directory.path().join("selected.test")),
            )
            .unwrap();

        assert!(workbench.workspace().remove(&root.root_id).unwrap());
        let (worker, runtime) = connected_worker("worker-source", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-source".into(),
                "epoch-source".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let peer_error = peer
            .prepare_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: "open-source".into(),
                },
                PrivateFormatPayload::new(Vec::new()).unwrap(),
                frozen_policy(),
            )
            .unwrap_err();
        assert_eq!(peer_error.code, SelectedHostErrorCode::InvalidAuthority);

        let sequence = workbench
            .prepare_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: "open-source".into(),
                },
                PrivateFormatPayload::new(Vec::new()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        workbench.submit_prepared(sequence).unwrap();

        workbench.fence();
        peer.fence();
        let _ = workbench.shutdown();
        let _ = peer.shutdown();
        let _ = worker.shutdown();
        let _ = runtime.join();
    }

    #[test]
    fn accepted_source_reference_cannot_cross_a_worker_epoch() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (old_worker, old_runtime) = connected_worker("worker-source-old", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-source".into(),
                "epoch-source-old".into(),
                Arc::clone(&old_worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-source-epoch").unwrap();
        let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
        workbench
            .accept_local_source(
                "lifecycle.open",
                "open-old-epoch",
                LocalSourceSelection::StandaloneFile(&executable),
            )
            .unwrap();

        old_worker.abort();
        let (new_worker, new_runtime) = connected_worker("worker-source-new", 2);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-source".into(),
                "epoch-source-new".into(),
                Arc::clone(&new_worker),
            )
            .unwrap();
        let error = workbench
            .prepare_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: "open-old-epoch".into(),
                },
                PrivateFormatPayload::new(Vec::new()).unwrap(),
                frozen_policy(),
            )
            .unwrap_err();
        assert_eq!(error.code, SelectedHostErrorCode::OwnerMismatch);
        assert_eq!(error.subject, "source-worker");

        workbench.fence();
        let _ = workbench.shutdown();
        let _ = new_worker.shutdown();
        let _ = old_runtime.join();
        let _ = new_runtime.join();
    }

    #[test]
    fn settlement_receipts_have_fixed_expiration_and_fifo_count_and_byte_bounds() {
        let now = Instant::now();
        let reference = ResultReference {
            result_id: Some("result-cache".into()),
            encoded_bytes: 24,
            object_sha256: vec![1; 32],
            ..ResultReference::default()
        };
        let identity = SettledResultIdentity::of(&reference);
        let receipt = FormatResultReceipt {
            disposition: AckDisposition::Claimed,
            attachment: None,
            published_generation: None,
        };
        let entry = |id: &str, receipt: &FormatResultReceipt| SettledResult {
            identity: identity.clone(),
            acknowledge: true,
            receipt: receipt.clone(),
            connection_revision: None,
            settled_at: now,
            accounted_bytes: settlement_metadata_bytes(id, &identity, receipt, None),
        };
        let mut state = WorkbenchState::default();
        for ordinal in 0..=MAX_SETTLEMENT_RECEIPTS {
            let id = format!("cache-{ordinal}");
            state
                .settlement_receipts
                .insert(id.clone(), entry(&id, &receipt));
        }
        assert_eq!(
            state.settlement_receipts.entries.len(),
            MAX_SETTLEMENT_RECEIPTS
        );
        assert!(!state.settlement_receipts.entries.contains_key("cache-0"));
        assert_eq!(
            cached_settlement(
                &mut state,
                "cache-1",
                Some(&reference),
                true,
                now + SETTLEMENT_RECEIPT_TTL / 2
            )
            .unwrap(),
            Some(receipt.clone())
        );
        assert_eq!(
            state.settlement_receipts.order.front().map(String::as_str),
            Some("cache-1")
        );
        assert!(
            cached_settlement(
                &mut state,
                "cache-1",
                None,
                true,
                now + SETTLEMENT_RECEIPT_TTL
            )
            .unwrap()
            .is_none()
        );
        assert_eq!(state.settlement_receipts.accounted_bytes, 0);

        let large = FormatResultReceipt {
            disposition: AckDisposition::Claimed,
            attachment: None,
            published_generation: Some(PublishedGenerationBinding {
                generation_id: "generation-cache".into(),
                job_id: "job-cache".into(),
                directory_name: "output-cache".into(),
                worker: WorkerPresentationBinding {
                    worker_group_id: "test.parquet.worker".into(),
                    entry_reference: "entry-cache".into(),
                    epoch_reference: "epoch-cache".into(),
                },
                total_rows: 64,
                total_bytes: 64,
                outputs: (0..64)
                    .map(|index| PublishedGeneratedOutput {
                        output_reference: format!("output-{index}"),
                        table: "region".into(),
                        format: "parquet".into(),
                        target_kind: InspectionTargetKindV1::from_static("parquetFile"),
                        row_count: 1,
                        byte_count: 1,
                        relative_display_path: [
                            "x".repeat(127),
                            "x".repeat(127),
                            "x".repeat(127),
                            format!("{}-{index}", "x".repeat(120)),
                        ]
                        .join("/"),
                    })
                    .collect(),
            }),
        };
        for ordinal in 0..400 {
            let id = format!("large-{ordinal}");
            state
                .settlement_receipts
                .insert(id.clone(), entry(&id, &large));
        }
        assert!(
            state.settlement_receipts.entries.len() < 400,
            "the byte budget must bind independently of the count limit"
        );
        assert!(state.settlement_receipts.accounted_bytes <= MAX_SETTLEMENT_METADATA_BYTES);
        assert!(!state.settlement_receipts.entries.contains_key("large-0"));
        assert!(state.settlement_receipts.entries.contains_key("large-399"));
    }

    #[test]
    fn a_claim_transfers_payload_ownership_and_replays_its_receipt_after_the_job_is_forgotten() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker("worker-result-transfer", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-result-transfer".into(),
                "epoch-result-transfer".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = process.create_workbench("window-result-transfer").unwrap();
        let (job, reference, _) = completed_open(&workbench, &worker, "open-result-transfer");
        let owned_payload = workbench
            .fetch_result(&job)
            .unwrap()
            .unwrap()
            .private_result;
        assert!(!owned_payload.is_empty());
        let receipt = workbench
            .accept_decoded_result(&job, reference.clone())
            .unwrap();
        assert!(
            workbench.fetch_result(&job).unwrap().is_none(),
            "an acknowledged result still retains native bytes"
        );
        // Settled, the Job is forgotten; its receipt is not.
        assert!(workbench.job_worker(&job).is_none());
        let replay = workbench.accept_decoded_result(&job, reference).unwrap();
        assert_eq!(
            replay, receipt,
            "lost acknowledgement replies must replay the exact first receipt"
        );
        worker.abort();
        assert!(
            !owned_payload.is_empty(),
            "the receiving owner retains its bytes through Worker loss"
        );
        assert!(workbench.fetch_result(&job).unwrap().is_none());
        workbench.fence();
        let _ = workbench.shutdown();
        let _ = runtime.join();
    }

    #[test]
    fn revision_revocation_fences_a_prepared_open_before_submit() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker("worker-prepared-revoke", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-revoke".into(),
                "epoch-revoke".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = process.create_workbench("window-prepared-revoke").unwrap();
        let (authority, revision) = bound_remote_source();
        workbench
            .accept_remote_source(
                "lifecycle.open",
                "open-prepared-revoke",
                authority,
                RemoteSourceSelection::Object {
                    relative_key: "data.parquet".into(),
                },
            )
            .unwrap();
        let sequence = workbench
            .prepare_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: "open-prepared-revoke".into(),
                },
                PrivateFormatPayload::new(Vec::new()).unwrap(),
                frozen_policy(),
            )
            .unwrap();

        assert_eq!(workbench.revoke_connection_revision(&revision).unwrap(), 1);
        let error = workbench.submit_prepared(sequence).unwrap_err();
        assert_eq!(error.code, SelectedHostErrorCode::PermissionDenied);
        assert_eq!(error.subject, "connection-revoked");

        workbench.fence();
        let _ = workbench.shutdown();
        let _ = worker.shutdown();
        let _ = runtime.join();
    }

    #[test]
    fn claimed_session_rejects_replacement_epoch_even_when_private_id_is_reused() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (old_worker, old_runtime) = connected_worker("worker-epoch-old", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-epoch".into(),
                "epoch-old".into(),
                Arc::clone(&old_worker),
            )
            .unwrap();
        let old_route = registry.route("lifecycle.open").unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-epoch-test").unwrap();
        lock(&workbench.state).unwrap().sessions.insert(
            "handle-reused".into(),
            SessionRecord {
                route: old_route.clone(),
                target_kind: InspectionTargetKindV1::from_static("parquetFile"),
                worker_session_id: "session-reused".into(),
                native_open_job: None,
                hdfs_funding: None,
                opening_job_id: "opening-job-old".into(),
                source: DelegatedSource::local(
                    "source-reused".into(),
                    LocalSourceSelection::StandaloneFile(
                        &std::env::current_exe().unwrap().canonicalize().unwrap(),
                    ),
                )
                .unwrap(),
                capture: None,
                presentation: SessionPresentationRecord {
                    attachment: HostSessionAttachment {
                        session_handle: "handle-reused".into(),
                        worker: old_route.worker,
                        source_reference: "source-reused".into(),
                        source_access: HostSessionSourceAccess::Direct,
                    },
                    state: SessionPresentationState::Live,
                    file_references: 1,
                    run_references: 0,
                },
            },
        );

        old_worker.abort();
        let (new_worker, new_runtime) = connected_worker("worker-epoch-new", 2);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-epoch".into(),
                "epoch-new".into(),
                Arc::clone(&new_worker),
            )
            .unwrap();

        let policy = frozen_policy();
        let query = workbench
            .prepare_session_query(
                "parquet.query",
                "handle-reused",
                PrivateFormatPayload::new(Vec::new()).unwrap(),
                policy,
            )
            .unwrap_err();
        assert_eq!(query.code, SelectedHostErrorCode::WorkerEpochFailed);
        assert_eq!(query.subject, "session-query-owner");

        let projection = workbench
            .project_retained(
                "lifecycle.project",
                "handle-reused",
                PrivateFormatPayload::new(Vec::new()).unwrap(),
            )
            .unwrap_err();
        assert_eq!(projection.code, SelectedHostErrorCode::WorkerEpochFailed);
        assert_eq!(projection.subject, "session-epoch");

        let live_read = workbench
            .prepare_job(
                "lifecycle.logical-preview",
                &FormatJobTarget::Session {
                    session_handle: "handle-reused".into(),
                },
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                policy,
            )
            .unwrap_err();
        assert_eq!(live_read.code, SelectedHostErrorCode::WorkerEpochFailed);
        assert_eq!(live_read.subject, "session-epoch");

        workbench.fence();
        let _ = workbench.shutdown();
        let _ = new_worker.shutdown();
        let _ = old_runtime.join();
        let _ = new_runtime.join();
    }

    #[test]
    fn open_receipt_attaches_one_opaque_handle_and_final_tab_close_releases_it() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker("worker-attach", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-attach".into(),
                "epoch-attach".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = Arc::new(process.create_workbench("window-attach").unwrap());
        let peer = process.create_workbench("window-peer-attach").unwrap();
        let (open_job, reference, _) = completed_open(&workbench, &worker, "open-attach");

        let first_workbench = Arc::clone(&workbench);
        let first_reference = reference.clone();
        let first_job = open_job.clone();
        let first = std::thread::spawn(move || {
            first_workbench
                .accept_decoded_result(&first_job, first_reference)
                .unwrap()
        });
        let second = workbench
            .accept_decoded_result(&open_job, reference)
            .unwrap();
        let first = first.join().unwrap();
        assert_eq!(
            first, second,
            "concurrent retries replay the first exact acknowledgement"
        );
        let first_attachment = first.attachment.unwrap();
        let second_attachment = second.attachment.unwrap();
        assert_eq!(first_attachment, second_attachment);
        assert_ne!(first_attachment.session_handle, "worker-session-reused");
        assert_eq!(first_attachment.worker.entry_reference, "entry-attach");
        assert_eq!(first_attachment.worker.epoch_reference, "epoch-attach");
        assert_eq!(workbench.ownership_snapshot().sessions, 1);

        let peer_error = peer
            .prepare_session_query(
                "parquet.query",
                &first_attachment.session_handle,
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap_err();
        assert_eq!(peer_error.code, SelectedHostErrorCode::OwnerMismatch);

        let query_job = workbench
            .submit_session_query(
                "parquet.query",
                &first_attachment.session_handle,
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let query_result = wait_for_result(&workbench, &query_job);
        let transferred = workbench.fetch_result(&query_job).unwrap().unwrap();
        workbench
            .accept_decoded_result(&query_job, query_result)
            .unwrap();
        let delivered_run = transferred.query_run.as_ref().unwrap();
        assert_eq!(
            delivered_run.target.target_kind,
            InspectionTargetKindV1::from_static("parquetFile")
        );
        assert_eq!(delivered_run.engine.engine_id, "datafusion");
        assert_eq!(
            delivered_run.engine.version,
            QueryEngineVersionV1::Available {
                version: "54.1.0".into()
            }
        );
        assert_eq!(workbench.ownership_snapshot().fetched_result_bytes, 0);
        assert!(
            workbench
                .project_retained(
                    "lifecycle.project",
                    &first_attachment.session_handle,
                    PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                )
                .is_ok()
        );
        // Closing the final File reference releases the Session; its
        // transferred Run stays with the receiving owner.
        assert!(
            workbench
                .release_session_reference(
                    &first_attachment.session_handle,
                    SessionReferenceKind::File,
                )
                .unwrap()
        );
        assert!(
            workbench
                .session_presentation(&first_attachment.session_handle)
                .is_err()
        );
        assert!(workbench.fetch_result(&query_job).unwrap().is_none());
        wait_for_session_release(&worker, "worker-session-reused");

        let _ = worker.shutdown();
        let _ = runtime.join();
        assert!(!transferred.private_result.is_empty());
        assert_eq!(workbench.ownership_snapshot().fetched_result_bytes, 0);

        workbench.fence();
        peer.fence();
        let _ = workbench.shutdown();
        let _ = peer.shutdown();
    }

    /// A Window with one claimed Session of a fresh lifecycle Worker.
    fn evidence_workbench(
        name: &str,
    ) -> (
        Arc<WorkerConnection>,
        JoinHandle<Result<(), GrpcRuntimeError>>,
        Workbench,
        String,
    ) {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker(&format!("worker-{name}"), 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                format!("entry-{name}"),
                format!("epoch-{name}"),
                Arc::clone(&worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = process.create_workbench(&format!("window-{name}")).unwrap();
        let (open_job, reference, _) = completed_open(&workbench, &worker, &format!("open-{name}"));
        let session = workbench
            .accept_decoded_result(&open_job, reference)
            .unwrap()
            .attachment
            .unwrap()
            .session_handle;
        (worker, runtime, workbench, session)
    }

    /// Submit an evidence Query on `session` that ends as `outcome` names.
    fn evidence_query(workbench: &Workbench, session: &str, outcome: &str) -> String {
        workbench
            .submit_session_query(
                "parquet.query",
                session,
                PrivateFormatPayload::new(
                    serde_json::to_vec(&serde_json::json!({ "evidence": outcome })).unwrap(),
                )
                .unwrap(),
                frozen_policy(),
            )
            .unwrap()
    }

    fn wait_for_job_state(workbench: &Workbench, job_id: &str, expected: JobState) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while workbench
            .poll_job(job_id)
            .unwrap()
            .and_then(|snapshot| JobState::try_from(snapshot.state).ok())
            != Some(expected)
        {
            assert!(
                std::time::Instant::now() < deadline,
                "Job did not reach {expected:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn close_evidence_workbench(
        worker: Arc<WorkerConnection>,
        runtime: JoinHandle<Result<(), GrpcRuntimeError>>,
        workbench: Workbench,
    ) {
        let _ = worker.shutdown();
        let _ = runtime.join();
        workbench.fence();
        let _ = workbench.shutdown();
    }

    #[test]
    fn an_evidence_delivery_accepts_its_last_chunk_only_for_the_exact_segment() {
        let digest = Sha256::digest(b"segment");
        let segment = |encoded_bytes: u64| EvidenceSegmentReference {
            encoded_bytes,
            chunks: 2,
            segment_sha256: digest.to_vec(),
        };
        let mut exact = EvidenceDelivery::new(segment(7));
        assert_eq!(exact.accept(b"seg"), Ok(false));
        assert_eq!(exact.accept(b"ment"), Ok(true));
        assert!(!exact.interrupted);
        let mut longer = EvidenceDelivery::new(segment(8));
        assert_eq!(longer.accept(b"seg"), Ok(false));
        assert_eq!(
            longer.accept(b"ment"),
            Err(EvidenceDeliveryFault::SegmentMismatch)
        );
        assert!(longer.interrupted);
        let mut other = EvidenceDelivery::new(segment(7));
        assert_eq!(other.accept(b"seg"), Ok(false));
        assert_eq!(
            other.accept(b"MENT"),
            Err(EvidenceDeliveryFault::SegmentMismatch)
        );
    }

    /// A Query's Run Evidence reaches its owner chunk by chunk after the
    /// Results (ADR-0181): in order, one at a time and each once, never kept
    /// by the Workbench, the last only after the whole segment matched its
    /// reference; one receipt settles both parts and names the segment.
    #[test]
    fn a_query_delivers_its_evidence_in_order_and_one_receipt_settles_both() {
        let (worker, runtime, workbench, session) = evidence_workbench("evidence-order");
        let job = evidence_query(&workbench, &session, "succeed");
        let reference = wait_for_result(&workbench, &job);
        let expected = host_test_segment_bytes();
        assert_eq!(
            reference
                .evidence_segment
                .as_ref()
                .map(|segment| (segment.encoded_bytes, segment.chunks)),
            Some((expected.len() as u64, 2))
        );
        let early = workbench.fetch_evidence_chunk(&job, 0).unwrap_err();
        assert_eq!(
            (early.code, early.subject.as_str()),
            (SelectedHostErrorCode::OwnerMismatch, "result-not-fetched")
        );
        let results = workbench.fetch_result(&job).unwrap().unwrap();
        let ahead = workbench.fetch_evidence_chunk(&job, 1).unwrap_err();
        assert_eq!(
            (ahead.code, ahead.subject.as_str()),
            (
                SelectedHostErrorCode::RequestConflict,
                "evidence-chunk-order"
            )
        );
        let first = workbench.fetch_evidence_chunk(&job, 0).unwrap().unwrap();
        assert_eq!(
            (first.ordinal, first.offset, first.final_chunk),
            (0, 0, false)
        );
        assert_eq!(
            first.worker_job_id,
            results.query_run.as_ref().unwrap().run_id
        );
        assert_eq!(
            workbench.fetch_evidence_chunk(&job, 0).unwrap_err().code,
            SelectedHostErrorCode::RequestConflict
        );
        let last = workbench.fetch_evidence_chunk(&job, 1).unwrap().unwrap();
        assert_eq!(
            (last.ordinal, last.offset, last.final_chunk),
            (1, EVIDENCE_CHUNK_BYTES, true)
        );
        assert_eq!([first.bytes, last.bytes].concat(), expected);
        // Only the Results are kept until settlement.
        assert_eq!(
            workbench.ownership_snapshot().fetched_result_bytes,
            results.private_result.len() as u64
        );
        let receipt = workbench
            .accept_decoded_result(&job, reference.clone())
            .unwrap();
        assert_eq!(receipt.disposition, AckDisposition::Claimed);
        assert!(workbench.fetch_evidence_chunk(&job, 2).unwrap().is_none());
        // The receipt names the segment: one of another segment is refused,
        // the same one replays.
        let mut other = reference.clone();
        other.evidence_segment.as_mut().unwrap().segment_sha256[0] ^= 1;
        assert_eq!(
            workbench
                .accept_decoded_result(&job, other)
                .unwrap_err()
                .code,
            SelectedHostErrorCode::OwnerMismatch
        );
        assert_eq!(
            workbench.accept_decoded_result(&job, reference).unwrap(),
            receipt
        );
        assert!(worker.is_live());
        close_evidence_workbench(worker, runtime, workbench);
    }

    /// A failed or canceled Query leaves only its evidence to claim
    /// (ADR-0181). Settling during the delivery hands nothing more out, a
    /// chunk the Worker refuses ends the delivery for good yet keeps the
    /// Results claimable, and a discard needs no fetch.
    #[test]
    fn interrupted_queries_and_deliveries_keep_their_results_claimable() {
        let (worker, runtime, workbench, session) = evidence_workbench("evidence-interrupted");
        let failed = evidence_query(&workbench, &session, "fail");
        let reference = wait_for_result(&workbench, &failed);
        let reading = workbench.poll_job(&failed).unwrap().unwrap();
        assert_eq!(JobState::try_from(reading.state).unwrap(), JobState::Failed);
        assert_eq!(
            reading.result_disposition,
            ResultDisposition::Available as i32
        );
        assert_eq!(reference.encoded_bytes, 0);
        let fetched = workbench.fetch_result(&failed).unwrap().unwrap();
        assert!(fetched.private_result.is_empty());
        assert!(
            !workbench
                .fetch_evidence_chunk(&failed, 0)
                .unwrap()
                .unwrap()
                .final_chunk
        );
        assert_eq!(
            workbench.discard_result(&failed, reference).unwrap(),
            AckDisposition::Discarded
        );
        assert!(
            workbench
                .fetch_evidence_chunk(&failed, 1)
                .unwrap()
                .is_none()
        );

        let succeeded = evidence_query(&workbench, &session, "succeed");
        let reference = wait_for_result(&workbench, &succeeded);
        workbench.fetch_result(&succeeded).unwrap().unwrap();
        // The Host asks for a chunk the Worker has not reached.
        workbench
            .state
            .lock()
            .unwrap()
            .jobs
            .get_mut(&succeeded)
            .unwrap()
            .evidence = Some(EvidenceDelivery {
            next_ordinal: 1,
            ..EvidenceDelivery::new(reference.evidence_segment.clone().unwrap())
        });
        let refused = workbench.fetch_evidence_chunk(&succeeded, 1).unwrap_err();
        assert_eq!(
            (refused.code, refused.subject.as_str()),
            (SelectedHostErrorCode::InvalidState, "worker-state")
        );
        assert!(worker.is_live());
        assert_eq!(
            workbench
                .fetch_evidence_chunk(&succeeded, 1)
                .unwrap_err()
                .subject,
            "evidence-interrupted"
        );
        assert_eq!(
            workbench
                .accept_decoded_result(&succeeded, reference)
                .unwrap()
                .disposition,
            AckDisposition::Claimed
        );

        let canceled = evidence_query(&workbench, &session, "cancel");
        wait_for_job_state(&workbench, &canceled, JobState::Running);
        assert_eq!(
            workbench.cancel_job(&canceled).unwrap(),
            AckDisposition::Fenced
        );
        let reference = wait_for_result(&workbench, &canceled);
        assert_eq!(
            JobState::try_from(workbench.poll_job(&canceled).unwrap().unwrap().state).unwrap(),
            JobState::Canceled
        );
        assert!(reference.evidence_segment.is_some());
        assert_eq!(
            workbench
                .settle_job_result(&canceled, false)
                .unwrap()
                .disposition,
            AckDisposition::Discarded
        );

        // What an owner of a failed Run does: the empty Results object,
        // every chunk, then one claim of both.
        let claimed = evidence_query(&workbench, &session, "fail");
        let reference = wait_for_result(&workbench, &claimed);
        workbench.fetch_result(&claimed).unwrap().unwrap();
        let first = workbench
            .fetch_evidence_chunk(&claimed, 0)
            .unwrap()
            .unwrap();
        let last = workbench
            .fetch_evidence_chunk(&claimed, 1)
            .unwrap()
            .unwrap();
        assert_eq!((first.final_chunk, last.final_chunk), (false, true));
        assert_eq!(
            [first.bytes, last.bytes].concat(),
            host_test_segment_bytes()
        );
        assert_eq!(
            workbench
                .accept_decoded_result(&claimed, reference)
                .unwrap()
                .disposition,
            AckDisposition::Claimed
        );
        assert!(
            workbench
                .fetch_evidence_chunk(&claimed, 2)
                .unwrap()
                .is_none()
        );
        assert!(worker.is_live());
        close_evidence_workbench(worker, runtime, workbench);
    }

    /// A Worker whose chunks do not join into the segment its reference
    /// states fails its connection, as any malformed result does; the last
    /// chunk is never handed out.
    #[test]
    fn a_segment_that_does_not_match_its_reference_fails_the_worker_connection() {
        let (worker, runtime, workbench, session) = evidence_workbench("evidence-mismatch");
        let job = evidence_query(&workbench, &session, "succeed");
        wait_for_result(&workbench, &job);
        workbench.fetch_result(&job).unwrap().unwrap();
        workbench.fetch_evidence_chunk(&job, 0).unwrap().unwrap();
        // The Host's expectation changes, not the reference the Worker
        // matches the fetch against.
        workbench
            .state
            .lock()
            .unwrap()
            .jobs
            .get_mut(&job)
            .unwrap()
            .evidence
            .as_mut()
            .unwrap()
            .segment
            .segment_sha256[0] ^= 1;
        let mismatch = workbench.fetch_evidence_chunk(&job, 1).unwrap_err();
        assert_eq!(
            (mismatch.code, mismatch.subject.as_str()),
            (
                SelectedHostErrorCode::WorkerEpochFailed,
                "worker-evidence-segment"
            )
        );
        assert!(!worker.is_live());
        assert_eq!(
            workbench.fetch_evidence_chunk(&job, 1).unwrap_err().subject,
            "evidence-interrupted"
        );
        close_evidence_workbench(worker, runtime, workbench);
    }

    /// Run Evidence, and a result of a failed or canceled Job, belong to a
    /// Query alone: a Worker that states either for an Open fails its
    /// connection.
    #[test]
    fn evidence_and_interrupted_results_belong_to_queries_alone() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker("worker-evidence-class", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-evidence-class".into(),
                "epoch-evidence-class".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = process.create_workbench("window-evidence-class").unwrap();
        let (open_job, _, _) = completed_open(&workbench, &worker, "open-evidence-class");
        let record = workbench.state.lock().unwrap().jobs[&open_job].clone();
        let reading = record.last_snapshot.clone().unwrap();
        assert!(validate_worker_snapshot(&record, &reading).is_ok());
        let mut failed = reading.clone();
        failed.state = JobState::Failed as i32;
        let mut evidence = reading;
        evidence.result.as_mut().unwrap().evidence_segment = Some(EvidenceSegmentReference {
            encoded_bytes: 1,
            chunks: 1,
            segment_sha256: vec![0; 32],
        });
        for refused in [evidence, failed] {
            let error = validate_worker_snapshot(&record, &refused).unwrap_err();
            assert_eq!(
                (error.code, error.subject.as_str()),
                (
                    SelectedHostErrorCode::WorkerEpochFailed,
                    "worker-job-snapshot"
                )
            );
        }
        assert!(!worker.is_live());
        close_evidence_workbench(worker, runtime, workbench);
    }

    #[test]
    fn closed_opening_and_private_decode_rejection_release_only_the_orphan() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker("worker-orphan", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-orphan".into(),
                "epoch-orphan".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = process.create_workbench("window-orphan").unwrap();
        let (_, _, worker_session_id) = completed_open(&workbench, &worker, "open-closed");
        assert!(workbench.close_opening("open-closed").unwrap());
        wait_for_session_release(&worker, &worker_session_id);
        assert_eq!(workbench.ownership_snapshot().sessions, 0);

        let (second_worker, second_runtime) = connected_worker("worker-decode", 2);
        // Replace the cleanly stopped epoch with a fresh one so the test adapter
        // may intentionally reuse its private Session identity.
        worker.abort();
        process
            .worker_registry()
            .register_connection(
                "test.parquet.worker".into(),
                "entry-orphan".into(),
                "epoch-decode".into(),
                Arc::clone(&second_worker),
            )
            .unwrap();
        let (job_id, reference, worker_session_id) =
            completed_open(&workbench, &second_worker, "open-decode");
        workbench.fetch_result(&job_id).unwrap().unwrap();
        assert_eq!(
            workbench.discard_result(&job_id, reference).unwrap(),
            AckDisposition::Discarded
        );
        wait_for_session_release(&second_worker, &worker_session_id);
        assert_eq!(workbench.ownership_snapshot().sessions, 0);

        workbench.fence();
        let _ = workbench.shutdown();
        let _ = second_worker.shutdown();
        let _ = runtime.join();
        let _ = second_runtime.join();
    }

    #[test]
    fn lost_session_can_reopen_after_retry_before_new_epoch_registration() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (old_worker, old_runtime) = connected_worker("worker-retry-old", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-retry".into(),
                "epoch-retry-old".into(),
                Arc::clone(&old_worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-retry").unwrap();
        let (old_job, old_reference, _) = completed_open(&workbench, &old_worker, "open-retry-old");
        let old_attachment = workbench
            .accept_decoded_result(&old_job, old_reference)
            .unwrap()
            .attachment
            .unwrap();

        old_worker.abort();
        assert_eq!(
            workbench
                .mark_worker_epoch_lost("entry-retry", "epoch-retry-old")
                .unwrap(),
            1
        );
        // Retry can make the Supervisor requestable before the first dispatch
        // registers its fresh connection in the process-wide Host registry.
        let source_reference = workbench
            .reopen_session_source(&old_attachment.session_handle, "open-retry-new", None)
            .unwrap();
        let SourceAcceptance::Opening {
            source_reference,
            source_access: HostOpeningSourceAccess::Direct,
            ..
        } = source_reference
        else {
            panic!("reopen must install a new direct Opening")
        };
        assert_ne!(source_reference, old_attachment.source_reference);

        let (new_worker, new_runtime) = connected_worker("worker-retry-new", 2);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-retry".into(),
                "epoch-retry-new".into(),
                Arc::clone(&new_worker),
            )
            .unwrap();
        // The lost Session refuses new work even once a new epoch is registered.
        let old_call = workbench
            .prepare_session_query(
                "parquet.query",
                &old_attachment.session_handle,
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap_err();
        assert_eq!(old_call.code, SelectedHostErrorCode::WorkerEpochFailed);
        let (new_job, new_reference, _) =
            completed_preaccepted_open(&workbench, &new_worker, "open-retry-new");
        let new_attachment = workbench
            .accept_decoded_result(&new_job, new_reference)
            .unwrap()
            .attachment
            .unwrap();
        assert_ne!(new_attachment.session_handle, old_attachment.session_handle);
        assert_eq!(new_attachment.worker.epoch_reference, "epoch-retry-new");

        workbench.fence();
        let _ = workbench.shutdown();
        let _ = new_worker.shutdown();
        let _ = old_runtime.join();
        let _ = new_runtime.join();
    }

    #[test]
    fn another_window_can_open_after_retry_before_new_epoch_registration() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (old_worker, old_runtime) = connected_worker("worker-peer-retry-old", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-peer-retry".into(),
                "epoch-peer-retry-old".into(),
                Arc::clone(&old_worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let first_window = process.create_workbench("window-peer-retry-first").unwrap();
        let peer_window = process
            .create_workbench("window-peer-retry-second")
            .unwrap();

        old_worker.abort();
        let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
        peer_window
            .accept_local_source(
                "lifecycle.open",
                "open-peer-retry",
                LocalSourceSelection::StandaloneFile(&executable),
            )
            .unwrap();

        let (new_worker, new_runtime) = connected_worker("worker-peer-retry-new", 2);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-peer-retry".into(),
                "epoch-peer-retry-new".into(),
                Arc::clone(&new_worker),
            )
            .unwrap();
        let (job, reference, _) =
            completed_preaccepted_open(&peer_window, &new_worker, "open-peer-retry");
        let attachment = peer_window
            .accept_decoded_result(&job, reference)
            .unwrap()
            .attachment
            .unwrap();
        assert_eq!(attachment.worker.epoch_reference, "epoch-peer-retry-new");

        first_window.fence();
        peer_window.fence();
        let _ = first_window.shutdown();
        let _ = peer_window.shutdown();
        let _ = new_worker.shutdown();
        let _ = old_runtime.join();
        let _ = new_runtime.join();
    }

    #[test]
    fn mismatched_worker_snapshot_fences_only_its_connection() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker("worker-invalid-snapshot", 1);
        let (peer, peer_runtime) = connected_worker("worker-snapshot-peer", 2);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-invalid-snapshot".into(),
                "epoch-invalid-snapshot".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = process.create_workbench("window-invalid-snapshot").unwrap();
        let (job_id, _, _) = completed_open(&workbench, &worker, "open-invalid-snapshot");
        let record = lock(&workbench.state).unwrap().jobs[&job_id].clone();
        let mut snapshot = record.last_snapshot.clone().unwrap();
        validate_worker_snapshot(&record, &snapshot).unwrap();
        assert!(worker.is_live());

        // A caller supplying the wrong receipt has no authority to fence a
        // healthy Worker. A mismatched response from that Worker does.
        let mut wrong_receipt = snapshot.result.clone().unwrap();
        wrong_receipt.job.as_mut().unwrap().job_id = Some("peer-job".into());
        assert_eq!(
            validate_worker_result_reference(&record, &wrong_receipt)
                .unwrap_err()
                .code,
            SelectedHostErrorCode::OwnerMismatch
        );
        assert!(worker.is_live());

        // A snapshot of the Job that names another Job is the Worker's.
        snapshot.job.as_mut().unwrap().job_id = Some("peer-job".into());
        assert_eq!(
            validate_worker_snapshot(&record, &snapshot)
                .unwrap_err()
                .code,
            SelectedHostErrorCode::WorkerEpochFailed
        );
        assert!(!worker.is_live());
        assert!(peer.is_live());
        assert_eq!(
            workbench.poll_job(&job_id).unwrap_err().code,
            SelectedHostErrorCode::WorkerEpochFailed
        );
        workbench.fence();
        let _ = workbench.shutdown();
        let _ = peer.shutdown();
        let _ = runtime.join();
        let _ = peer_runtime.join();
    }

    #[test]
    fn parquet_providers_keep_colliding_jobs_sessions_and_reopen_bound_to_their_producer() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let catalog = lifecycle_test_operation_catalog_v1(&platform);
        let (first, first_runtime) =
            connected_worker_with_catalog("test.parquet.first", "worker-first", 1, catalog.clone());
        let (second, second_runtime) = connected_worker_with_catalog(
            "test.parquet.second",
            "worker-second",
            1,
            catalog.clone(),
        );
        registry
            .register_connection(
                "test.parquet.first".into(),
                "entry-first".into(),
                "epoch-first".into(),
                Arc::clone(&first),
            )
            .unwrap();
        registry
            .register_connection(
                "test.parquet.second".into(),
                "entry-second".into(),
                "epoch-second".into(),
                Arc::clone(&second),
            )
            .unwrap();
        assert!(registry.operation_descriptor("lifecycle.open").is_none());
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-two-providers").unwrap();
        let foreign_window = process.create_workbench("window-other-owner").unwrap();
        let (first_job, first_reference, first_private_session) =
            completed_provider_open(&workbench, &registry, "test.parquet.first", "open-first");
        let (second_job, second_reference, second_private_session) =
            completed_provider_open(&workbench, &registry, "test.parquet.second", "open-second");
        assert_ne!(first_job, second_job);
        assert_eq!(
            first_reference.job.as_ref().unwrap().job_id.as_deref(),
            Some("job-1")
        );
        assert_eq!(
            second_reference.job.as_ref().unwrap().job_id.as_deref(),
            Some("job-1")
        );
        assert_eq!(first_private_session, second_private_session);
        assert!(workbench.fetch_result(&first_job).unwrap().is_some());
        assert_eq!(
            workbench.cancel_job(&second_job).unwrap(),
            AckDisposition::AlreadyApplied
        );
        assert!(workbench.fetch_result(&second_job).unwrap().is_some());
        assert_eq!(
            workbench
                .discard_result(&first_job, second_reference.clone())
                .unwrap_err()
                .code,
            SelectedHostErrorCode::OwnerMismatch
        );
        assert_eq!(
            workbench
                .accept_decoded_result(&first_job, second_reference.clone())
                .unwrap_err()
                .code,
            SelectedHostErrorCode::OwnerMismatch
        );
        assert!(foreign_window.poll_job(&first_job).unwrap().is_none());
        assert_eq!(
            foreign_window.cancel_job(&first_job).unwrap_err().code,
            SelectedHostErrorCode::OwnerMismatch
        );
        let first_attachment = workbench
            .accept_decoded_result(&first_job, first_reference)
            .unwrap()
            .attachment
            .unwrap();
        let second_attachment = workbench
            .accept_decoded_result(&second_job, second_reference)
            .unwrap()
            .attachment
            .unwrap();
        assert_ne!(
            first_attachment.session_handle,
            second_attachment.session_handle
        );
        assert_eq!(
            workbench
                .operation_provider(
                    "lifecycle.logical-preview",
                    &FormatJobTarget::Session {
                        session_handle: first_attachment.session_handle.clone()
                    }
                )
                .unwrap(),
            "test.parquet.first"
        );

        let mut query_jobs = Vec::new();
        for attachment in [&first_attachment, &second_attachment] {
            let job = workbench
                .submit_session_query(
                    "parquet.query",
                    &attachment.session_handle,
                    PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                    frozen_policy(),
                )
                .unwrap();
            let reference = wait_for_result(&workbench, &job);
            let result = workbench.fetch_result(&job).unwrap().unwrap();
            assert_eq!(result.query_run.as_ref().unwrap().run_id, "job-2");
            assert_eq!(workbench.job_worker(&job).unwrap(), attachment.worker);
            workbench.accept_decoded_result(&job, reference).unwrap();
            assert!(workbench.fetch_result(&job).unwrap().is_none());
            query_jobs.push(job);
        }
        assert_ne!(query_jobs[0], query_jobs[1]);
        first.abort();
        assert!(
            registry
                .apply_worker_job_settings(7, WorkerJobSettingsV1::default())
                .is_err()
        );
        assert!(
            registry
                .worker_policy_status()
                .unwrap()
                .constraint
                .is_some()
        );
        // B acknowledges independently even though A cannot receive the new revision.
        let readings = registry.worker_query_resource_status().unwrap();
        assert_eq!(readings.len(), 2);
        let lost = readings
            .iter()
            .find(|reading| reading.worker.worker_group_id == "test.parquet.first")
            .unwrap();
        assert!(lost.status.is_none());
        assert!(lost.read_document_revision.is_none());
        let healthy = readings
            .iter()
            .find(|reading| reading.worker.worker_group_id == "test.parquet.second")
            .unwrap();
        assert_eq!(healthy.read_document_revision, Some(7));
        assert_eq!(
            healthy.status.as_ref().unwrap().target_revision,
            "settings-7"
        );
        assert_eq!(healthy.worker.epoch_reference, "epoch-second");
        let continued_job = workbench
            .submit_session_query(
                "parquet.query",
                &second_attachment.session_handle,
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                FrozenHostJobPolicy::new(
                    7,
                    WorkerJobSettingsV1::default(),
                    WorkerOpenReadPolicyV1::default(),
                )
                .unwrap(),
            )
            .unwrap();
        let continued_reference = wait_for_result(&workbench, &continued_job);
        workbench.fetch_result(&continued_job).unwrap().unwrap();
        workbench
            .accept_decoded_result(&continued_job, continued_reference)
            .unwrap();
        workbench
            .reopen_session_source(&first_attachment.session_handle, "reopen-first", None)
            .unwrap();
        let reopening = FormatJobTarget::Opening {
            open_request_id: "reopen-first".into(),
        };
        assert_eq!(
            workbench
                .operation_provider("lifecycle.open", &reopening)
                .unwrap(),
            "test.parquet.first"
        );
        assert_eq!(
            workbench
                .prepare_job(
                    "lifecycle.open",
                    &reopening,
                    PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                    frozen_policy()
                )
                .unwrap_err()
                .code,
            SelectedHostErrorCode::WorkerEpochFailed
        );
        assert_eq!(
            workbench
                .prepare_session_query(
                    "parquet.query",
                    &first_attachment.session_handle,
                    PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                    frozen_policy()
                )
                .unwrap_err()
                .code,
            SelectedHostErrorCode::WorkerEpochFailed
        );
        assert!(
            workbench
                .project_retained(
                    "lifecycle.project",
                    &second_attachment.session_handle,
                    PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap()
                )
                .is_ok()
        );
        let (replacement, replacement_runtime) =
            connected_worker_with_catalog("test.parquet.first", "worker-first-new", 2, catalog);
        registry
            .register_connection(
                "test.parquet.first".into(),
                "entry-first".into(),
                "epoch-first-new".into(),
                Arc::clone(&replacement),
            )
            .unwrap();
        let (reopened_job, reopened_reference, _) =
            completed_preaccepted_open(&workbench, &replacement, "reopen-first");
        assert_ne!(reopened_job, first_job);
        assert_ne!(reopened_job, second_job);
        assert_eq!(
            reopened_reference.job.as_ref().unwrap().job_id.as_deref(),
            Some("job-1")
        );
        let reopened = workbench
            .accept_decoded_result(&reopened_job, reopened_reference)
            .unwrap()
            .attachment
            .unwrap();
        assert_eq!(reopened.worker.worker_group_id, "test.parquet.first");
        assert_eq!(reopened.worker.epoch_reference, "epoch-first-new");
        assert!(workbench.fetch_result(&query_jobs[0]).unwrap().is_none());
        assert!(
            workbench
                .project_retained(
                    "lifecycle.project",
                    &second_attachment.session_handle,
                    PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap()
                )
                .is_ok()
        );
        workbench.fence();
        foreign_window.fence();
        let _ = workbench.shutdown();
        let _ = foreign_window.shutdown();
        let _ = second.shutdown();
        let _ = replacement.shutdown();
        first_runtime.join().unwrap().unwrap();
        second_runtime.join().unwrap().unwrap();
        replacement_runtime.join().unwrap().unwrap();
    }

    fn completed_provider_open(
        workbench: &Workbench,
        registry: &FormatWorkerRegistry,
        provider: &str,
        open_request_id: &str,
    ) -> (String, ResultReference, String) {
        // The production Session-derived Open path uses this same selection
        // from an admitted route. Both fixture connections completed gRPC admission.
        let route = lock(&registry.state)
            .unwrap()
            .operations
            .get(&(provider.into(), "lifecycle.open".into()))
            .unwrap()
            .clone();
        let opening = registry
            .opening_route_provider(ProviderOperation::bound(&route))
            .unwrap();
        let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
        workbench
            .accept_local_source_routed(
                opening,
                open_request_id,
                LocalSourceSelection::StandaloneFile(&executable),
            )
            .unwrap();
        completed_preaccepted_open(workbench, &route.connection, open_request_id)
    }

    #[test]
    fn session_dispatch_uses_its_bound_worker_when_a_peer_reuses_operation_keys() {
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker("worker-qualified-owner", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-qualified-owner".into(),
                "epoch-qualified-owner".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-qualified").unwrap();
        let (open_job, reference, _) = completed_open(&workbench, &worker, "open-qualified");
        let attachment = workbench
            .accept_decoded_result(&open_job, reference)
            .unwrap()
            .attachment
            .unwrap();

        // This peer is a second provider of the same Parquet target, as an
        // independently selected Parquet plugin is. Only private operation
        // keys overlap; both catalogs pass the ordinary runtime/connection
        // checks.
        let mut peer_catalog = lifecycle_test_peer_operation_catalog_v1(&platform);
        for operation in &mut peer_catalog.operations {
            if matches!(
                operation.operation_key.as_str(),
                "lifecycle-peer.project"
                    | "lifecycle-peer.logical-preview"
                    | "lifecycle-peer.query"
            ) {
                operation.operation_key = operation
                    .operation_key
                    .replace("lifecycle-peer.", "lifecycle.");
            }
        }
        let (peer, peer_runtime) = connected_worker_with_catalog(
            "test.parquet-peer.worker",
            "worker-qualified-peer",
            1,
            peer_catalog,
        );
        registry
            .register_connection(
                "test.parquet-peer.worker".into(),
                "entry-qualified-peer".into(),
                "epoch-qualified-peer".into(),
                Arc::clone(&peer),
            )
            .unwrap();
        assert_eq!(
            registry.route("lifecycle.project").err().unwrap().code,
            SelectedHostErrorCode::DuplicateOperation
        );

        let projected = workbench
            .project_retained(
                "lifecycle.project",
                &attachment.session_handle,
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(projected.as_bytes()).unwrap()["items"],
            serde_json::json!(["retained"])
        );
        let preview_job = workbench
            .submit_job(
                "lifecycle.logical-preview",
                &FormatJobTarget::Session {
                    session_handle: attachment.session_handle.clone(),
                },
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let preview_result = wait_for_result(&workbench, &preview_job);
        workbench.fetch_result(&preview_job).unwrap().unwrap();
        workbench
            .accept_decoded_result(&preview_job, preview_result)
            .unwrap();

        let query_job = workbench
            .submit_session_query(
                "parquet.query",
                &attachment.session_handle,
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let query_result = wait_for_result(&workbench, &query_job);
        workbench.fetch_result(&query_job).unwrap().unwrap();
        assert_eq!(workbench.job_worker(&query_job).unwrap(), attachment.worker);
        workbench
            .accept_decoded_result(&query_job, query_result)
            .unwrap();
        let peer_only = workbench
            .prepare_job(
                "lifecycle-peer.remote-read",
                &FormatJobTarget::Session {
                    session_handle: attachment.session_handle,
                },
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap_err();
        assert_eq!(peer_only.code, SelectedHostErrorCode::UnknownOperation);
        assert!(worker.is_live());
        assert!(peer.is_live());

        workbench.fence();
        let _ = workbench.shutdown();
        let _ = worker.shutdown();
        let _ = peer.shutdown();
        let _ = runtime.join();
        let _ = peer_runtime.join();
    }

    #[test]
    fn query_only_worker_never_replaces_the_inspection_owner_for_a_session_route() {
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let owner_catalog = lifecycle_test_operation_catalog_v1(&platform);
        let mut query_only_catalog = owner_catalog.clone();
        query_only_catalog.inspection_target_kinds.clear();
        query_only_catalog
            .operations
            .retain(|operation| operation.operation_key == "lifecycle.query");
        let query = query_only_catalog.operations[0].query.as_mut().unwrap();
        query.default_for_owned_session = false;
        query.source_binding_kinds = vec![QuerySourceBindingKindV1::NamedSource];

        let registry = FormatWorkerRegistry::default();
        let (owner, owner_runtime) = connected_worker_with_catalog(
            "test.parquet.worker",
            "worker-query-owner",
            1,
            owner_catalog,
        );
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-query-owner".into(),
                "epoch-query-owner".into(),
                Arc::clone(&owner),
            )
            .unwrap();
        let (query_only, query_only_runtime) = connected_worker_with_catalog(
            "test.query-only.worker",
            "worker-query-only",
            1,
            query_only_catalog,
        );
        registry
            .register_connection(
                "test.query-only.worker".into(),
                "entry-query-only".into(),
                "epoch-query-only".into(),
                Arc::clone(&query_only),
            )
            .unwrap();

        assert_eq!(
            registry.route("lifecycle.query").err().unwrap().code,
            SelectedHostErrorCode::DuplicateOperation
        );
        let session_route = registry.route("lifecycle.open").unwrap();
        let route = registry
            .route_session_query(
                &session_route,
                &InspectionTargetKindV1::from_static("parquetFile"),
                "parquet.query",
            )
            .unwrap();
        assert_eq!(route.worker.worker_group_id, "test.parquet.worker");

        owner.abort();
        let failed = registry
            .route_session_query(
                &session_route,
                &InspectionTargetKindV1::from_static("parquetFile"),
                "parquet.query",
            )
            .err()
            .unwrap();
        assert_eq!(failed.code, SelectedHostErrorCode::WorkerEpochFailed);
        assert_eq!(failed.subject, "session-owner");

        let _ = query_only.shutdown();
        let _ = owner_runtime.join();
        let _ = query_only_runtime.join();
    }

    fn completed_open(
        workbench: &Workbench,
        worker: &WorkerConnection,
        open_request_id: &str,
    ) -> (String, ResultReference, String) {
        let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
        workbench
            .accept_local_source(
                "lifecycle.open",
                open_request_id,
                LocalSourceSelection::StandaloneFile(&executable),
            )
            .unwrap();
        completed_preaccepted_open(workbench, worker, open_request_id)
    }

    fn completed_preaccepted_open(
        workbench: &Workbench,
        _worker: &WorkerConnection,
        open_request_id: &str,
    ) -> (String, ResultReference, String) {
        let job_id = workbench
            .submit_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: open_request_id.into(),
                },
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let reference = wait_for_result(workbench, &job_id);
        let worker_session_id = reference
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.clone())
            .unwrap();
        workbench.fetch_result(&job_id).unwrap().unwrap();
        (job_id, reference, worker_session_id)
    }

    fn wait_for_result(workbench: &Workbench, job_id: &str) -> ResultReference {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            let snapshot = workbench.poll_job(job_id).unwrap().unwrap();
            if snapshot_is_terminal(&snapshot) {
                return snapshot.result.expect("successful Job has a result");
            }
            assert!(std::time::Instant::now() < deadline, "Job did not finish");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn wait_for_session_release(worker: &WorkerConnection, worker_session_id: &str) {
        for _ in 0..100 {
            if worker
                .project_retained(
                    "lifecycle.project",
                    worker_session_id.into(),
                    br#"{}"#.to_vec(),
                )
                .is_err()
            {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("Worker Session was not released");
    }

    fn connected_worker(
        process_epoch: &str,
        connection_epoch: u64,
    ) -> (
        Arc<WorkerConnection>,
        JoinHandle<Result<(), GrpcRuntimeError>>,
    ) {
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let operation_catalog = lifecycle_test_operation_catalog_v1(&platform);
        connected_worker_with_catalog(
            "test.parquet.worker",
            process_epoch,
            connection_epoch,
            operation_catalog,
        )
    }

    pub(crate) fn connected_copy_worker() -> (
        Arc<WorkerConnection>,
        JoinHandle<Result<(), GrpcRuntimeError>>,
    ) {
        let mut catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        });
        for operation in &mut catalog.operations {
            if matches!(
                operation.class,
                OperationClassV1::Open
                    | OperationClassV1::LiveRead
                    | OperationClassV1::EngineExecution
            ) {
                operation.required_authority = vec![
                    prisena_format_plugin_contract::OperationAuthorityKindV1::CapturedCopyRead,
                ];
            }
        }
        let detail = catalog
            .operations
            .iter()
            .find(|op| op.operation_key == "lifecycle.logical-preview")
            .unwrap()
            .clone();
        for key in ["lifecycle.page-detail", "lifecycle.page-bytes"] {
            let mut operation = detail.clone();
            operation.operation_key = key.into();
            catalog.operations.push(operation);
        }
        connected_worker_with_catalog("test.parquet.worker", "copy-epoch", 1, catalog)
    }

    pub(crate) fn reserve_copy_during_close(
        workbench: &Workbench,
    ) -> Result<Arc<OpenCopyJob>, SelectedHostError> {
        workbench.reserve_open_copy_after(
            "lifecycle.open",
            &FormatJobTarget::Opening {
                open_request_id: "copy-case".into(),
            },
            Arc::new(|_| true),
            || workbench.fence(),
        )
    }

    pub(crate) fn reserve_copy_during_root_change(
        workbench: &Workbench,
        browser: &crate::workspace_browser::application::ApplicationBrowser,
        workspace_only: bool,
    ) -> Result<Arc<OpenCopyJob>, SelectedHostError> {
        let root = workbench.workspace.current().unwrap().unwrap();
        workbench.reserve_open_copy_after(
            "lifecycle.open",
            &FormatJobTarget::Opening {
                open_request_id: "copy-case".into(),
            },
            Arc::new(|_| true),
            || {
                if workspace_only {
                    workbench.workspace.bind_prepared(crate::workspace_root::SelectedWorkspaceRegistry::prepare_browser_remote(
                        root.remote.unwrap(), root.display_name, root.display_path, crate::workspace_root::RemoteRecognition::default(),
                    )).unwrap();
                } else { browser.remove_root(&root.root_id); }
            },
        )
    }

    pub(crate) fn assert_copy_session_reads(workbench: &Workbench, session: &str) {
        for operation in [
            "lifecycle.logical-preview",
            "lifecycle.page-detail",
            "lifecycle.page-bytes",
            "lifecycle.query",
        ] {
            let payload = PrivateFormatPayload::new(b"{}".to_vec()).unwrap();
            let job = if operation == "lifecycle.query" {
                workbench.submit_session_query("parquet.query", session, payload, frozen_policy())
            } else {
                workbench.submit_job(
                    operation,
                    &FormatJobTarget::Session {
                        session_handle: session.into(),
                    },
                    payload,
                    frozen_policy(),
                )
            }
            .unwrap_or_else(|error| panic!("published copy {operation} was refused: {error:?}"));
            let result = wait_for_result(workbench, &job);
            assert_eq!(
                workbench.poll_job(&job).unwrap().unwrap().state,
                prisena_format_plugin_contract::grpc_wire::JobState::Succeeded as i32,
                "{operation}"
            );
            workbench.discard_result(&job, result).unwrap();
        }
    }

    pub(crate) fn bind_copy_test_runtime(
        workbench: &Workbench,
        browser: Arc<crate::workspace_browser::application::ApplicationBrowser>,
        service: Arc<OpenCopyService>,
    ) {
        assert!(workbench.storage_browser.set(browser).is_ok());
        assert!(workbench.process.captures.set(Ok(service)).is_ok());
    }

    pub(crate) async fn accept_browser_copy_for_test(
        workbench: &Workbench,
        source: crate::workspace_browser::application::BrowserOpenSource,
        open_request_id: &str,
        registry: &impl crate::workspace_browser::application::BrowserMountAccess,
        probe: OpenCopyBindingProbe,
    ) -> Result<SourceAcceptance, SelectedHostError> {
        let prepared =
            prepare_browser_copy_for_test(workbench, source, open_request_id, registry, probe)
                .await?;
        workbench.accept_browser_copy_source(prepared)
    }

    pub(crate) async fn prepare_browser_copy_for_test(
        workbench: &Workbench,
        mut source: crate::workspace_browser::application::BrowserOpenSource,
        open_request_id: &str,
        registry: &impl crate::workspace_browser::application::BrowserMountAccess,
        probe: OpenCopyBindingProbe,
    ) -> Result<PreparedBrowserCopySource, SelectedHostError> {
        source
            .validate_copy_consent(Some(crate::host_api::BrowserSourceCopy {
                limit_bytes: crate::workspace_browser::policy::captured_copy::MAX_COPY_BYTES,
            }))
            .map_err(|_| {
                captured_open::failure(crate::captured_copy::CaptureFailureCode::Protocol)
            })?;
        let root = workbench.workspace.current()?.unwrap().remote.unwrap();
        let (intent, factory) = source.bind_capture(&root.mount_id, registry, probe).await?;
        let route = workbench.process.workers.opening_route("lifecycle.open")?;
        let prepared = PreparedBrowserCopySource {
            source,
            intent,
            factory,
            route,
            reference: mint_private_identity("source")?,
            open_request_id: open_request_id.into(),
        };
        Ok(prepared)
    }

    pub(crate) fn copy_test_ownership(workbench: &Workbench, job: &OpenCopyJob) -> (usize, usize) {
        let state = lock(&workbench.state).unwrap();
        (
            state.jobs.len(),
            state.prepared.len()
                + usize::from(state.openings.values().any(|opening| {
                    opening
                        .capture_job
                        .as_ref()
                        .is_some_and(|capture| capture.job_id() == job.job_id())
                        && opening.source.is_some()
                })),
        )
    }

    pub(crate) fn clear_copy_test_registry(workbench: &Workbench) {
        let mut state = lock(&workbench.process.workers.state).unwrap();
        state.operations.clear();
        state.workers.clear();
    }

    pub(crate) fn gate_copy_for_test(
        workbench: &Workbench,
        id: &str,
        after_capture: bool,
    ) -> (
        tokio::sync::oneshot::Receiver<()>,
        tokio::sync::oneshot::Sender<()>,
    ) {
        let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let gate = Arc::new(Mutex::new(Some((entered_tx, release_rx))));
        let mut state = lock(&workbench.state).unwrap();
        let factory = state
            .openings
            .get_mut(id)
            .unwrap()
            .capture_factory
            .as_mut()
            .unwrap();
        let original = factory.clone();
        *factory = Arc::new(move |kernel, slot, request, account, job| {
            let gate = gate.lock().unwrap().take();
            let original = original.clone();
            Box::pin(async move {
                if after_capture {
                    let report = original(kernel, slot, request, account, job).await;
                    if let Some((entered, release)) = gate {
                        let _ = entered.send(());
                        let _ = release.await;
                    }
                    report
                } else {
                    if let Some((entered, release)) = gate {
                        let _ = entered.send(());
                        let _ = release.await;
                    }
                    original(kernel, slot, request, account, job).await
                }
            })
        });
        (entered_rx, release_tx)
    }

    pub(crate) fn copy_account_for_test(
        workbench: &Workbench,
        id: &str,
    ) -> crate::workspace_browser::scheduler::Account {
        lock(&workbench.state).unwrap().openings[id]
            .capture_intent
            .as_ref()
            .unwrap()
            .account
            .clone()
    }

    pub(crate) fn copy_hold_for_test(workbench: &Workbench, session: &str) -> Arc<CapturedSession> {
        lock(&workbench.state).unwrap().sessions[session]
            .capture
            .clone()
            .unwrap()
    }

    fn connected_worker_with_catalog(
        worker_group_id: &str,
        process_epoch: &str,
        connection_epoch: u64,
        operation_catalog: prisena_format_plugin_contract::OperationCatalogV1,
    ) -> (
        Arc<WorkerConnection>,
        JoinHandle<Result<(), GrpcRuntimeError>>,
    ) {
        let selected_function_ids = operation_catalog
            .operations
            .iter()
            .map(|operation| operation.function_id.clone())
            .collect();
        let launch_nonce = "c".repeat(64);
        let (host_control, worker_control) = UnixStream::pair().unwrap();
        let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
        let (host_descriptors, worker_descriptors) =
            std::os::unix::net::UnixDatagram::pair().unwrap();
        let runtime = GrpcWorkerRuntime::with_adapter(
            worker_control,
            worker_bulk,
            GrpcWorkerRuntimeConfig {
                operation_contract: operation_catalog.operation_contract.clone(),
                operation_catalog: operation_catalog.clone(),
                worker_group_id: worker_group_id.into(),
                launch_nonce: launch_nonce.clone(),
                process_epoch: process_epoch.into(),
                connection_epoch,
            },
            JobRuntimePolicy::default(),
            Arc::new(HostSessionAdapter::default()),
        )
        .unwrap()
        .with_descriptor_lane(worker_descriptors);
        let runtime = std::thread::spawn(move || runtime.run());
        let worker = WorkerConnection::connect(
            host_control,
            host_bulk,
            WorkerConnectionConfig {
                expected_worker_pid: None,
                operation_contract: operation_catalog.operation_contract.clone(),
                operation_catalog,
                launch_nonce,
                process_epoch: process_epoch.into(),
                connection_epoch,
                selected_function_ids,
                policy: managed_operation_protocol_policy_v1(),
            },
        )
        .unwrap();
        worker.attach_descriptor_lane(host_descriptors);
        (Arc::new(worker), runtime)
    }
}
