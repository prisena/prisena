//! The Tauri command payloads and event payloads of the Host (ADR-0155
//! decision 6).
//!
//! Every request a command the frontend calls accepts, every response it
//! returns and every event the Host emits is defined here, beside the Host
//! types it carries, so `prisena-schemas` can export them without depending on
//! the Tauri package. The frontend's types and validators are generated from
//! these definitions. The Tauri package keeps private request types only for
//! the Session presentation, reference and reopen commands no frontend path
//! calls (phase P7 retires them).

use std::collections::BTreeMap;

use prisena_format_plugin_host::contract::grpc_wire::{
    AckDisposition, GenerationOutputDisposition, JobState, ResultDisposition, SubmissionDisposition,
};
use prisena_format_plugin_host::contract::{GenerationResultEnvelopeV1, QueryRunEnvelopeV1};
use prisena_model::wire::NON_EMPTY_PATTERN;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::application_preferences::{
    AppearanceMode, CodeTheme, EvidenceSetting, OpenBudgetSetting, QueryEngineSetting,
    SettingsDomain, WorkerJobSetting,
};
use crate::application_settings::{
    Addressing, ConnectionEndpoint, RegionBinding, TransportSecurity,
};
use crate::connection_registry::{
    ConnectionChangeIntent, ConnectionCheckOutcome, ConnectionRegistrySnapshot,
    CredentialChangeIntent, CredentialSourceIntent, PreferenceMutation, RevocationOutcome,
};
use crate::remote_discovery::{BucketDiscoveryPage, RemoteDiscoveryErrorCode, RemoteReadSummary};
use crate::workspace_root::WorkspaceRootSummary;
use crate::{
    FormatJobTarget, GenerationDirectorySelection, HostSessionAttachment,
    PublishedGenerationBinding, SelectedGenerationDestination, SessionPresentationState,
    WorkerPresentationBinding, WorkspaceSourceSelection,
};

/// A Host-minted identity the frontend echoes but never constructs: a Job,
/// a Session Handle or a source reference.
pub const HOST_ID_PATTERN: &str = "^(?!.*\\.\\.)[A-Za-z0-9._+-]{1,96}$";
/// A lowercase wire identity the frontend mints: an Open request or a
/// generation.
pub const WIRE_ID_PATTERN: &str = "^(?!.*\\.\\.)[a-z][a-z0-9._-]{0,95}$";
/// An opaque Host reference (a Worker group, an entry, an epoch).
pub const HOST_REFERENCE_PATTERN: &str = "^(?!.*\\.\\.)[A-Za-z0-9][A-Za-z0-9._:+-]{0,95}$";
/// An exact unsigned decimal progress counter.
pub const EXACT_DECIMAL_PATTERN: &str = "^(0|[1-9][0-9]{0,19})$";
/// Text of a Job snapshot or published output: non-empty, no NUL.
pub const JOB_TEXT_PATTERN: &str = "^[^\\u0000]+$";
/// A bucket region as `HeadBucket` states it.
pub const BUCKET_REGION_PATTERN: &str = "^[A-Za-z0-9._-]+$";
/// Characters of a Job snapshot's phase, table, format or failure code.
pub const MAX_JOB_TEXT_CHARS: usize = 256;
/// Characters of a published output's relative display path.
pub const MAX_OUTPUT_PATH_CHARS: usize = 1_024;
/// Generated outputs one published generation may name.
pub const MAX_PUBLISHED_OUTPUTS: usize = 64;

prisena_model::constant_schemas! {
    /// The constant `capability` of a Bucket Discovery response.
    capability_available = "available";
    /// The constant `proof` of a bucket-region resolution.
    aws_head_bucket_region_header = "awsHeadBucketRegionHeader";
    /// The constant `status` of a bucket-region resolution.
    status_resolved = "resolved";
    /// The constant `proof` of a Mounted Root check.
    head_bucket = "headBucket";
    /// The constant `status` of a Mounted Root check.
    status_available = "available";
}

// ---------------------------------------------------------------------------
// Worker Jobs
// ---------------------------------------------------------------------------

/// `dispatch_format_operation`: one Job of an operation the directory names.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatDispatchRequest {
    pub operation_key: String,
    pub target: FormatJobTarget,
    pub private_payload_json: String,
}

/// `dispatch_format_query`: one Query of a Session's own Function.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatQueryRequest {
    pub function_id: String,
    pub session_handle: String,
    pub private_payload_json: String,
}

/// `dispatch_format_generation`: one generation into a create-only output.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatGenerationRequest {
    #[serde(default)]
    #[schemars(skip_serializing_if = "Option::is_none")]
    pub worker_group_id: Option<String>,
    pub operation_key: String,
    pub generation_id: String,
    pub destination: SelectedGenerationDestination,
    pub directory_name: String,
    pub private_payload_json: String,
}

/// `accept_published_generation_output`: open one published output.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishedGenerationOutputRequest {
    #[serde(default)]
    #[schemars(skip_serializing_if = "Option::is_none")]
    pub worker_group_id: Option<String>,
    pub operation_key: String,
    pub output_reference: String,
    pub open_request_id: String,
}

/// `reveal_published_generation`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishedGenerationDirectoryRequest {
    pub generation_id: String,
}

/// `poll_format_job`, `cancel_format_job`, `acknowledge_format_job_result`,
/// `discard_format_job_result` and `fetch_format_job_result_payload`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatJobIdRequest {
    pub job_id: String,
}

/// `fetch_format_job_result`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatJobResultRequest {
    pub job_id: String,
    /// The caller decodes this result as a binary tabular frame (a Query Run
    /// or a `rows` window) and reads its bytes through
    /// `fetch_format_job_result_payload`; the envelope then omits the JSON
    /// text and states the byte length instead.
    #[serde(default)]
    #[schemars(skip_serializing_if = "is_false")]
    pub binary_payload: bool,
}

/// A `false` flag the frontend omits.
fn is_false(value: &bool) -> bool {
    !*value
}

/// `lookup_format_submission` and `cancel_format_submission`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatSubmissionRequest {
    pub submission_sequence: u64,
}

/// `project_retained_format_evidence`: one zero-I/O projection.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RetainedProjectionRequest {
    pub operation_key: String,
    pub session_handle: String,
    pub private_payload_json: String,
}

/// How a dispatch ended; `uncertain` names only a prepared sequence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FormatDispatchDisposition {
    Accepted,
    Duplicate,
    Fenced,
    Unspecified,
    Uncertain,
}

impl From<SubmissionDisposition> for FormatDispatchDisposition {
    fn from(disposition: SubmissionDisposition) -> Self {
        match disposition {
            SubmissionDisposition::Accepted => Self::Accepted,
            SubmissionDisposition::Duplicate => Self::Duplicate,
            SubmissionDisposition::Fenced => Self::Fenced,
            SubmissionDisposition::Unspecified => Self::Unspecified,
        }
    }
}

/// The reply of every dispatch and of a submission retry.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FormatDispatchResponse {
    pub submission_sequence: u64,
    pub disposition: FormatDispatchDisposition,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "HOST_ID_PATTERN")]
    pub job_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FormatJobState {
    Unseen,
    Queued,
    AwaitingCredentials,
    Running,
    Canceling,
    Succeeded,
    Failed,
    Canceled,
}

impl From<JobState> for FormatJobState {
    fn from(state: JobState) -> Self {
        match state {
            JobState::Unspecified => Self::Unseen,
            JobState::Queued => Self::Queued,
            JobState::AwaitingCredentials => Self::AwaitingCredentials,
            JobState::Running => Self::Running,
            JobState::Canceling => Self::Canceling,
            JobState::Succeeded => Self::Succeeded,
            JobState::Failed => Self::Failed,
            JobState::Canceled => Self::Canceled,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FormatJobResultDisposition {
    Unavailable,
    Available,
    Claimed,
    Discarded,
    Expired,
}

impl From<ResultDisposition> for FormatJobResultDisposition {
    fn from(disposition: ResultDisposition) -> Self {
        match disposition {
            ResultDisposition::Unspecified => Self::Unavailable,
            ResultDisposition::Available => Self::Available,
            ResultDisposition::Claimed => Self::Claimed,
            ResultDisposition::Discarded => Self::Discarded,
            ResultDisposition::Expired => Self::Expired,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FormatGenerationOutputDisposition {
    Unavailable,
    NotPublished,
    Published,
    Unknown,
}

impl From<GenerationOutputDisposition> for FormatGenerationOutputDisposition {
    fn from(disposition: GenerationOutputDisposition) -> Self {
        match disposition {
            GenerationOutputDisposition::Unspecified => Self::Unavailable,
            GenerationOutputDisposition::NotPublished => Self::NotPublished,
            GenerationOutputDisposition::Published => Self::Published,
            GenerationOutputDisposition::Unknown => Self::Unknown,
        }
    }
}

/// One coalesced Host reading of a Job; progress counters are exact decimals.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FormatJobSnapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "HOST_ID_PATTERN")]
    pub job_id: Option<String>,
    pub state: FormatJobState,
    pub result_disposition: FormatJobResultDisposition,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "JOB_TEXT_PATTERN", length(max = "MAX_JOB_TEXT_CHARS"))]
    pub phase: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "EXACT_DECIMAL_PATTERN")]
    pub completed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "EXACT_DECIMAL_PATTERN")]
    pub total: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "JOB_TEXT_PATTERN", length(max = "MAX_JOB_TEXT_CHARS"))]
    pub current_table: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "JOB_TEXT_PATTERN", length(max = "MAX_JOB_TEXT_CHARS"))]
    pub current_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acknowledged_rows: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_outputs: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_outputs: Option<u32>,
    pub generation_output_disposition: FormatGenerationOutputDisposition,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "JOB_TEXT_PATTERN", length(max = "MAX_JOB_TEXT_CHARS"))]
    pub failure_code: Option<String>,
    pub result_available: bool,
}

/// One claimable Job result: its private payload (JSON text, or the byte
/// length of a binary frame fetched separately) and the Host's envelopes.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FormatJobResultEnvelope {
    /// Verified by core against the Host Job's frozen producer/epoch mapping.
    /// Private evidence keeps this worker-local identity; IPC Job IDs do not.
    #[schemars(regex = "HOST_ID_PATTERN")]
    pub worker_job_id: String,
    /// A JSON private result, validated as JSON text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private_payload_json: Option<String>,
    /// The exact length of a binary private result (a tabular frame), whose
    /// bytes `fetch_format_job_result_payload` returns without JSON encoding.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private_payload_bytes: Option<u64>,
    pub publishes_session: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query_run: Option<QueryRunEnvelopeV1>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation_result: Option<GenerationResultEnvelopeV1>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FormatAckDisposition {
    Unspecified,
    Accepted,
    Installed,
    AlreadyApplied,
    NotFound,
    Fenced,
    Released,
    Retired,
    Claimed,
    Discarded,
    Unavailable,
}

impl From<AckDisposition> for FormatAckDisposition {
    fn from(disposition: AckDisposition) -> Self {
        match disposition {
            AckDisposition::Unspecified => Self::Unspecified,
            AckDisposition::Accepted => Self::Accepted,
            AckDisposition::Installed => Self::Installed,
            AckDisposition::AlreadyApplied => Self::AlreadyApplied,
            AckDisposition::NotFound => Self::NotFound,
            AckDisposition::Fenced => Self::Fenced,
            AckDisposition::Released => Self::Released,
            AckDisposition::Retired => Self::Retired,
            AckDisposition::Claimed => Self::Claimed,
            AckDisposition::Discarded => Self::Discarded,
            AckDisposition::Unavailable => Self::Unavailable,
        }
    }
}

/// The receipt of every acknowledgement, cancellation and discard: an Open's
/// Session attachment, or a generation's published outputs.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FormatJobReceipt {
    pub disposition: FormatAckDisposition,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment: Option<HostSessionAttachment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_generation: Option<PublishedGenerationBinding>,
}

/// The reply of one retained projection: the plugin's private JSON.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RetainedProjectionResponse {
    pub private_payload_json: String,
}

// ---------------------------------------------------------------------------
// Workspace Roots, sources and Sessions
// ---------------------------------------------------------------------------

/// The reply of a Root picker or a Mounted Root open.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PickWorkspaceRootResponse {
    Canceled,
    #[serde(rename_all = "camelCase")]
    BoundCaller {
        root: WorkspaceRootSummary,
    },
    #[serde(rename_all = "camelCase")]
    FocusedExisting {
        #[schemars(regex = "NON_EMPTY_PATTERN")]
        window_id: String,
    },
    #[serde(rename_all = "camelCase")]
    OpenedWindow {
        #[schemars(regex = "NON_EMPTY_PATTERN")]
        window_id: String,
        root: WorkspaceRootSummary,
    },
}

/// The reply of the generation directory picker.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PickGenerationDirectoryResponse {
    Canceled,
    #[serde(rename_all = "camelCase")]
    Selected {
        directory: GenerationDirectorySelection,
    },
}

/// `accept_workspace_entry_source`: one listed entry as an Opening's source.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceSourceRequest {
    #[serde(default)]
    #[schemars(skip_serializing_if = "Option::is_none")]
    pub worker_group_id: Option<String>,
    pub operation_key: String,
    pub open_request_id: String,
    pub selection: WorkspaceSourceSelection,
}

/// What the native picker shows.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum LocalPickKind {
    File,
    Directory,
}

/// `pick_local_open_source`: one native picker, recognition and acceptance.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalOpenSourceRequest {
    /// The Worker group of each named format's chosen Open, by format.
    #[serde(default)]
    pub worker_group_ids: BTreeMap<String, String>,
    pub open_request_id: String,
    pub kind: LocalPickKind,
    /// The chosen Open operation of each named format, by format.
    pub operation_keys: BTreeMap<String, String>,
    /// The native label of the window that asked, when it is an Editor Window.
    #[serde(default)]
    #[schemars(skip_serializing_if = "Option::is_none")]
    pub presenting_window: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum LocalSourceSelectionKind {
    StandaloneFile,
    TableRoot,
}

/// The reply of `pick_local_open_source`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LocalOpenSourceResponse {
    Canceled,
    #[serde(rename_all = "camelCase")]
    NotRecognized {
        display_path: String,
    },
    #[serde(rename_all = "camelCase")]
    Unavailable {
        display_path: String,
        code: String,
        retryable: bool,
    },
    #[serde(rename_all = "camelCase")]
    Accepted {
        source_reference: String,
        format_id: String,
        selection: LocalSourceSelectionKind,
        display_name: String,
        display_path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        metadata_relative_path: Option<String>,
    },
}

/// Which new operation `resolve_new_plugin_operation` chooses a plugin for.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum NewPluginOperationKind {
    Open,
    Generate,
}

/// The whole-plugin default's choice for one new independent operation.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NewPluginOperationSelection {
    #[schemars(regex = "NON_EMPTY_PATTERN")]
    pub plugin_id: String,
    #[schemars(regex = "NON_EMPTY_PATTERN")]
    pub worker_group_id: String,
    #[schemars(regex = "NON_EMPTY_PATTERN")]
    pub function_id: String,
    #[schemars(regex = "NON_EMPTY_PATTERN")]
    pub operation_key: String,
}

/// The reply of `read_session_presentation`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionPresentationResponse {
    pub state: SessionPresentationState,
    pub worker: WorkerPresentationBinding,
    pub source_reference: String,
    pub file_references: u32,
    pub run_references: u32,
    pub sql_draft: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validated_route_intent_json: Option<String>,
}

/// `reopen_session_source`: the same source again for Open Latest.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionSourceReopenRequest {
    #[serde(default)]
    #[schemars(skip_serializing_if = "Option::is_none")]
    pub worker_group_id: Option<String>,
    pub session_handle: String,
    pub open_request_id: String,
    #[serde(default)]
    #[schemars(skip_serializing_if = "Option::is_none")]
    pub operation_key: Option<String>,
}

/// `retry_format_capability_entry`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RetryFormatCapabilityEntryRequest {
    pub entry_reference: String,
    pub state_revision: String,
}

/// The payload of a native menu event: the Editor Window that asked, when an
/// Editor Window rather than the owner was focused.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NativeMenuEventTarget {
    #[schemars(regex = "WINDOW_LABEL_PATTERN")]
    pub presenting_window: String,
}

/// A native window label.
pub const WINDOW_LABEL_PATTERN: &str = "^[a-zA-Z0-9/:_-]+$";

// ---------------------------------------------------------------------------
// Settings and Connections
// ---------------------------------------------------------------------------

/// The narrow read-only plugin default of a second application process.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LocalPluginDefaultView {
    pub document_revision: u64,
    #[schemars(regex = "prisena_format_plugin_host::contract::PLUGIN_ID_PATTERN")]
    pub plugin_id: String,
}

/// Why an engine option is shown read-only rather than offered for editing.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum EngineOptionDisposition {
    Editable,
    UnreachableUnderGuard,
    NotConsulted,
    CorrectnessHazard,
    FixedPolicy,
}

/// One engine option exactly as the pinned engine reports it; the description
/// is the engine's own text.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EngineOptionView {
    pub key: String,
    #[schemars(default)]
    pub value: Option<String>,
    pub description: String,
    pub disposition: EngineOptionDisposition,
}

/// Every admitted settings intent. Each exposed setting has its own named
/// variant, so no unvalidated configuration key can reach the document.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum PreferenceMutationRequest {
    SetParquetPlugin {
        #[schemars(default)]
        value: Option<String>,
    },
    SetAppearanceMode {
        #[schemars(default)]
        value: Option<AppearanceMode>,
    },
    SetCodeTheme {
        #[schemars(default)]
        value: Option<CodeTheme>,
    },
    SetMemoryLimitMib {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetDiskSpill {
        #[schemars(default)]
        value: Option<bool>,
    },
    SetTargetPartitions {
        #[schemars(default)]
        value: Option<u32>,
    },
    SetBatchSize {
        #[schemars(default)]
        value: Option<u32>,
    },
    SetParquetPushdownFilters {
        #[schemars(default)]
        value: Option<bool>,
    },
    SetSessionRetainedMib {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetProcessRetainedMib {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetProcessSessions {
        #[schemars(default)]
        value: Option<u32>,
    },
    SetOpenDeadlineSeconds {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetEvidenceWindowRows {
        #[schemars(default)]
        value: Option<u32>,
    },
    SetWorkerOpenConcurrency {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerQueryConcurrency {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerGenerateConcurrency {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerLiveReadConcurrency {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerQueuedJobs {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerQueuedJobsPerWindow {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerQueuedParametersMib {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerControlTimeoutSeconds {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerTransferTimeoutSeconds {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerCredentialWaitSeconds {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerCancelDrainSeconds {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerQueryExecutionSeconds {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerGenerateExecutionSeconds {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerResultRows {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerResultBatchSummaries {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerResultCellCharacters {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerResultPayloadMib {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerUnclaimedResultSeconds {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerUnclaimedResults {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerUnclaimedResultMib {
        #[schemars(default)]
        value: Option<u64>,
    },
    ResetDomain {
        domain: SettingsDomain,
    },
}

/// The Connection registry as the Settings surface reads it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ConnectionRegistryRuntimeProjection {
    #[serde(rename_all = "camelCase")]
    Ready {
        registry: ConnectionRegistrySnapshot,
    },
    SecondProcessLock,
    #[serde(rename_all = "camelCase")]
    UnsupportedVersion {
        schema_version: u64,
    },
    #[serde(rename_all = "camelCase")]
    RecoveryRequired {
        document_revision: u64,
    },
    Damaged,
    Unavailable,
}

/// One Connection or Mounted Root mutation.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ConnectionMutationRequest {
    #[serde(rename_all = "camelCase")]
    CreateConnection {
        expected_document_revision: u64,
        display_name: String,
        presentation_order: u32,
        endpoint: ConnectionEndpoint,
        addressing: Addressing,
        transport: TransportSecurity,
        credential_source: CredentialSourceRequest,
    },
    #[serde(rename_all = "camelCase")]
    UpdateConnectionPresentation {
        expected_document_revision: u64,
        connection_id: String,
        display_name: String,
        presentation_order: u32,
    },
    #[serde(rename_all = "camelCase")]
    ReplaceConnectionAccess {
        expected_document_revision: u64,
        connection_id: String,
        expected_connection_revision: String,
        endpoint: ConnectionEndpoint,
        addressing: Addressing,
        transport: TransportSecurity,
        credential: CredentialChangeRequest,
    },
    #[serde(rename_all = "camelCase")]
    DeleteConnection {
        expected_document_revision: u64,
        connection_id: String,
        expected_connection_revision: String,
    },
    #[serde(rename_all = "camelCase")]
    CreateMountedRoot {
        expected_document_revision: u64,
        connection_id: String,
        display_name: String,
        bucket: String,
        prefix: String,
        region_binding: RegionBinding,
    },
    #[serde(rename_all = "camelCase")]
    UpdateMountedRoot {
        expected_document_revision: u64,
        mount_id: String,
        display_name: String,
        bucket: String,
        prefix: String,
        region_binding: RegionBinding,
    },
    #[serde(rename_all = "camelCase")]
    ForgetMountedRoot {
        expected_document_revision: u64,
        mount_id: String,
    },
}

impl ConnectionMutationRequest {
    /// The mutation enters a static secret, which only the native credential
    /// sheet may collect.
    pub fn requires_native_static_handoff(&self) -> bool {
        matches!(
            self,
            Self::CreateConnection {
                credential_source: CredentialSourceRequest::VaultStatic {},
                ..
            } | Self::ReplaceConnectionAccess {
                credential: CredentialChangeRequest::Replace {
                    source: CredentialSourceRequest::VaultStatic {},
                },
                ..
            }
        )
    }
}

/// A requested credential source; a static secret is entered only in the
/// native credential sheet, never through this request.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum CredentialSourceRequest {
    VaultStatic {},
    Anonymous {},
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum CredentialChangeRequest {
    KeepCurrent {},
    Replace { source: CredentialSourceRequest },
}

impl From<PreferenceMutationRequest> for PreferenceMutation {
    fn from(request: PreferenceMutationRequest) -> Self {
        match request {
            PreferenceMutationRequest::SetParquetPlugin { value } => {
                Self::SetParquetPlugin { plugin_id: value }
            }
            PreferenceMutationRequest::SetAppearanceMode { value } => {
                Self::SetAppearanceMode { mode: value }
            }
            PreferenceMutationRequest::SetCodeTheme { value } => {
                Self::SetCodeTheme { theme: value }
            }
            PreferenceMutationRequest::SetMemoryLimitMib { value } => Self::SetQueryEngineSetting {
                setting: QueryEngineSetting::MemoryLimitMib(value),
            },
            PreferenceMutationRequest::SetDiskSpill { value } => Self::SetQueryEngineSetting {
                setting: QueryEngineSetting::DiskSpill(value),
            },
            PreferenceMutationRequest::SetTargetPartitions { value } => {
                Self::SetQueryEngineSetting {
                    setting: QueryEngineSetting::TargetPartitions(value),
                }
            }
            PreferenceMutationRequest::SetBatchSize { value } => Self::SetQueryEngineSetting {
                setting: QueryEngineSetting::BatchSize(value),
            },
            PreferenceMutationRequest::SetParquetPushdownFilters { value } => {
                Self::SetQueryEngineSetting {
                    setting: QueryEngineSetting::ParquetPushdownFilters(value),
                }
            }
            PreferenceMutationRequest::SetSessionRetainedMib { value } => {
                Self::SetOpenBudgetSetting {
                    setting: OpenBudgetSetting::SessionRetainedMib(value),
                }
            }
            PreferenceMutationRequest::SetProcessRetainedMib { value } => {
                Self::SetOpenBudgetSetting {
                    setting: OpenBudgetSetting::ProcessRetainedMib(value),
                }
            }
            PreferenceMutationRequest::SetProcessSessions { value } => Self::SetOpenBudgetSetting {
                setting: OpenBudgetSetting::ProcessSessions(value),
            },
            PreferenceMutationRequest::SetOpenDeadlineSeconds { value } => {
                Self::SetOpenBudgetSetting {
                    setting: OpenBudgetSetting::OpenDeadlineSeconds(value),
                }
            }
            PreferenceMutationRequest::SetEvidenceWindowRows { value } => {
                Self::SetEvidenceSetting {
                    setting: EvidenceSetting::WindowRows(value),
                }
            }
            PreferenceMutationRequest::SetWorkerOpenConcurrency { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::OpenConcurrency(value),
                }
            }
            PreferenceMutationRequest::SetWorkerQueryConcurrency { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueryConcurrency(value),
                }
            }
            PreferenceMutationRequest::SetWorkerGenerateConcurrency { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::GenerateConcurrency(value),
                }
            }
            PreferenceMutationRequest::SetWorkerLiveReadConcurrency { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::LiveReadConcurrency(value),
                }
            }
            PreferenceMutationRequest::SetWorkerQueuedJobs { value } => Self::SetWorkerJobSetting {
                setting: WorkerJobSetting::QueuedJobs(value),
            },
            PreferenceMutationRequest::SetWorkerQueuedJobsPerWindow { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueuedJobsPerWindow(value),
                }
            }
            PreferenceMutationRequest::SetWorkerQueuedParametersMib { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueuedParametersMib(value),
                }
            }
            PreferenceMutationRequest::SetWorkerControlTimeoutSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::ControlTimeoutSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerTransferTimeoutSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::TransferTimeoutSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerCredentialWaitSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::CredentialWaitSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerCancelDrainSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::CancelDrainSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerQueryExecutionSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueryExecutionSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerGenerateExecutionSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::GenerateExecutionSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerResultRows { value } => Self::SetWorkerJobSetting {
                setting: WorkerJobSetting::ResultRows(value),
            },
            PreferenceMutationRequest::SetWorkerResultBatchSummaries { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::ResultBatchSummaries(value),
                }
            }
            PreferenceMutationRequest::SetWorkerResultCellCharacters { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::ResultCellCharacters(value),
                }
            }
            PreferenceMutationRequest::SetWorkerResultPayloadMib { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::ResultPayloadMib(value),
                }
            }
            PreferenceMutationRequest::SetWorkerUnclaimedResultSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::UnclaimedResultSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerUnclaimedResults { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::UnclaimedResults(value),
                }
            }
            PreferenceMutationRequest::SetWorkerUnclaimedResultMib { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::UnclaimedResultMib(value),
                }
            }
            PreferenceMutationRequest::ResetDomain { domain } => {
                Self::ResetSettingsDomain { domain }
            }
        }
    }
}

impl From<CredentialSourceRequest> for CredentialSourceIntent {
    fn from(source: CredentialSourceRequest) -> Self {
        match source {
            CredentialSourceRequest::VaultStatic {} => Self::VaultStatic,
            CredentialSourceRequest::Anonymous {} => Self::Anonymous,
        }
    }
}

impl From<CredentialChangeRequest> for CredentialChangeIntent {
    fn from(change: CredentialChangeRequest) -> Self {
        match change {
            CredentialChangeRequest::KeepCurrent {} => Self::KeepCurrent,
            CredentialChangeRequest::Replace { source } => Self::Replace(source.into()),
        }
    }
}

impl From<ConnectionMutationRequest> for ConnectionChangeIntent {
    fn from(request: ConnectionMutationRequest) -> Self {
        match request {
            ConnectionMutationRequest::CreateConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                endpoint,
                addressing,
                transport,
                credential_source,
            } => Self::CreateConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                endpoint,
                addressing,
                transport,
                credential_source: credential_source.into(),
            },
            ConnectionMutationRequest::UpdateConnectionPresentation {
                expected_document_revision,
                connection_id,
                display_name,
                presentation_order,
            } => Self::UpdateConnectionPresentation {
                expected_document_revision,
                connection_id,
                display_name,
                presentation_order,
            },
            ConnectionMutationRequest::ReplaceConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                endpoint,
                addressing,
                transport,
                credential,
            } => Self::ReplaceConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                endpoint,
                addressing,
                transport,
                credential: credential.into(),
            },
            ConnectionMutationRequest::DeleteConnection {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
            } => Self::DeleteConnection {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
            },
            ConnectionMutationRequest::CreateMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            } => Self::CreateMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            },
            ConnectionMutationRequest::UpdateMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            } => Self::UpdateMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            },
            ConnectionMutationRequest::ForgetMountedRoot {
                expected_document_revision,
                mount_id,
            } => Self::ForgetMountedRoot {
                expected_document_revision,
                mount_id,
            },
        }
    }
}

/// The reply of `check_connection`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionCheckResponse {
    pub request_id: String,
    pub outcome: ConnectionCheckOutcome,
}

/// The reply of `revoke_previous_connection_revisions`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionRevocationResponse {
    pub request_id: String,
    pub outcome: RevocationOutcome,
}

/// The reply of `export_connection_settings`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PortableSettingsExportResponse {
    Canceled,
    #[serde(rename_all = "camelCase")]
    Exported {
        document_revision: u64,
    },
}

/// The reply of an import or reset that replaced the registry.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RegistryReplacementResponse {
    pub changed: bool,
    pub registry: ConnectionRegistrySnapshot,
}

/// The application-wide Connection registry change event: only a non-secret
/// revision, so every Window rereads its own projections.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionRegistryChanged {
    pub document_revision: u64,
}

// ---------------------------------------------------------------------------
// Remote Roots
// ---------------------------------------------------------------------------

/// Where a Mounted Root opens.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum OpenRootDisposition {
    FocusOrOpen,
    NewWindow,
}

/// One sanitized remote failure: a fixed code, whether a retry may succeed,
/// and a sentence.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoteCommandError {
    pub request_id: String,
    pub task_id: String,
    pub code: RemoteDiscoveryErrorCode,
    pub retryable: bool,
    pub message: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_read_summary: Option<RemoteReadSummary>,
}

/// The reply of `discover_buckets`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BucketDiscoveryResponse {
    pub request_id: String,
    pub task_id: String,
    #[schemars(schema_with = "capability_available")]
    pub capability: &'static str,
    pub page: BucketDiscoveryPage,
    pub remote_read_summary: RemoteReadSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "NON_EMPTY_PATTERN")]
    pub next_cursor: Option<String>,
}

/// The reply of `resolve_aws_bucket_region`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BucketRegionResolutionResponse {
    pub request_id: String,
    pub task_id: String,
    pub connection_id: String,
    pub connection_revision: String,
    pub bucket: String,
    #[schemars(regex = "BUCKET_REGION_PATTERN", length(max = 128))]
    pub region: String,
    #[schemars(schema_with = "aws_head_bucket_region_header")]
    pub proof: &'static str,
    #[schemars(schema_with = "status_resolved")]
    pub status: &'static str,
    pub remote_read_summary: RemoteReadSummary,
}

/// The reply of `check_mounted_root`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MountedRootCheckResponse {
    pub request_id: String,
    pub task_id: String,
    pub mount_id: String,
    pub connection_revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_generation: Option<u64>,
    #[schemars(schema_with = "head_bucket")]
    pub proof: &'static str,
    #[schemars(schema_with = "status_available")]
    pub status: &'static str,
    pub remote_read_summary: RemoteReadSummary,
}

// ---------------------------------------------------------------------------
// Credential vault
// ---------------------------------------------------------------------------

/// The vault's state as the Settings surface presents it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CredentialVaultStateKind {
    Uninitialized,
    Locked,
    Unlocked,
    Unavailable,
}

/// How the vault is protected (the vault crate's `ProtectionMode`, which the
/// engine-free Host does not link).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CredentialVaultMode {
    MasterPassword,
    DefaultKey,
}

/// A non-secret vault projection; passwords and credentials stay in native
/// sheets. `uninitialized` carries no mode, `locked` only `masterPassword`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CredentialVaultProjection {
    pub state: CredentialVaultStateKind,
    #[schemars(default)]
    pub mode: Option<CredentialVaultMode>,
    pub cleanup_required: bool,
}

/// One vault management action; its secrets are entered in native sheets.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CredentialVaultAction {
    Initialize,
    Unlock,
    Lock,
    ChangePassword,
    EnableMasterPassword,
    UseDefaultKey,
    Reset,
    RetryCleanup,
}

/// The reply of `manage_credential_vault`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CredentialVaultOutcome {
    pub canceled: bool,
    pub vault: CredentialVaultProjection,
}

/// The application-wide vault change event. An automatic unlock does not
/// invalidate the Check that requested it; explicit management does.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CredentialVaultChanged {
    pub state: CredentialVaultStateKind,
    #[schemars(default)]
    pub mode: Option<CredentialVaultMode>,
    pub cleanup_required: bool,
    pub invalidate_checks: bool,
}

// ---------------------------------------------------------------------------
// Workspace windows
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceWindowEventKind {
    Focused,
    Closed,
}

/// A Workspace presentation window was focused or closed.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceWindowEvent {
    pub kind: WorkspaceWindowEventKind,
    #[schemars(regex = "NON_EMPTY_PATTERN")]
    pub native_label: String,
}

/// This Workspace's native presentation rectangles in logical desktop
/// coordinates with a top-left origin.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceWindowGeometry {
    #[schemars(regex = "NON_EMPTY_PATTERN")]
    pub owner_native_label: String,
    pub pointer: WorkspacePointer,
    pub windows: Vec<WorkspaceWindowRect>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspacePointer {
    pub screen_x: f64,
    pub screen_y: f64,
    pub primary_button_down: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceWindowRect {
    #[schemars(regex = "NON_EMPTY_PATTERN")]
    pub native_label: String,
    pub screen_x: f64,
    pub screen_y: f64,
    pub outer_width: f64,
    pub outer_height: f64,
}

/// The admitted drop point in logical desktop coordinates with a top-left
/// origin, matching this Workspace's native geometry projection.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditorWindowScreenPoint {
    pub screen_x: f64,
    pub screen_y: f64,
}

/// Where the reader held the dragged Tab and how big that Tab is, in CSS
/// pixels right and down from the Tab element's own top-left corner.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditorWindowTabOffset {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A grab point lies inside the dragged Tab, and a Tab is never wider than the
/// display its strip is on. The bound refuses only values no Tab element can
/// produce.
pub const MAX_TAB_GRAB_OFFSET: f64 = 4096.0;

impl EditorWindowTabOffset {
    pub fn is_admissible(&self) -> bool {
        [self.x, self.y]
            .iter()
            .all(|value| value.is_finite() && *value >= 0.0 && *value <= MAX_TAB_GRAB_OFFSET)
            && [self.width, self.height]
                .iter()
                .all(|value| value.is_finite() && *value > 0.0 && *value <= MAX_TAB_GRAB_OFFSET)
    }
}

// ---------------------------------------------------------------------------
// Plugin performance (opt-in diagnostics)
// ---------------------------------------------------------------------------

/// `schemaVersion` of every plugin performance record and snapshot.
pub const PLUGIN_PERFORMANCE_SCHEMA_V1: &str = "prisena-plugin-performance-v1";
/// Records one snapshot may carry, and the native process emits.
pub const MAX_PLUGIN_PERFORMANCE_RECORDS: usize = 2_048;
/// The longest duration one record may state: one hour.
pub const MAX_PLUGIN_PERFORMANCE_DURATION_MS: f64 = 60.0 * 60.0 * 1000.0;
/// The most bytes one record may state.
pub const MAX_PLUGIN_PERFORMANCE_BYTES: u64 = 1024 * 1024 * 1024;
/// The most calls one record, or dropped records one snapshot, may state.
pub const MAX_PLUGIN_PERFORMANCE_CALLS: u64 = 1_000_000;
/// A safe correlation identity: never a path, a statement or a label.
pub const PLUGIN_PERFORMANCE_ID_PATTERN: &str = "^[A-Za-z][A-Za-z0-9._:-]{0,95}$";
/// A safe failure code.
pub const PLUGIN_PERFORMANCE_CODE_PATTERN: &str = "^[A-Za-z][A-Za-z0-9]{0,63}$";

prisena_model::constant_schemas! {
    plugin_performance_schema = PLUGIN_PERFORMANCE_SCHEMA_V1;
}

/// The realm whose own monotonic clock measured one duration.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PluginPerformanceRealm {
    Webview,
    NativeHost,
    Worker,
}

/// The Workbench operation one duration belongs to.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PluginPerformanceOperation {
    Job,
    Open,
    MetadataPreview,
    DataPreview,
    Query,
    Generate,
}

/// The measured stage, or a retained-object count sampled with it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PluginPerformanceStage {
    Dispatch,
    JobRead,
    FirstJobReading,
    TerminalObserved,
    ResultBridge,
    JsonDecode,
    PluginDecode,
    Ack,
    Cancel,
    CancelControl,
    CancelDrain,
    StatePublish,
    RenderCommit,
    FirstFrameOpportunity,
    RenderProbeExpired,
    FeedbackCommit,
    FirstFeedbackFrame,
    CancelFeedbackCommit,
    FirstCancelFeedbackFrame,
    FrameApiSupport,
    FrameGapMax,
    NativeDispatch,
    NativePoll,
    NativeFetch,
    NativeCancel,
    WorkerExecute,
    WorkerFinalize,
    Truncated,
    RetainedSessions,
    RetainedLiveSessions,
    RetainedFileTabs,
    RetainedRunTabs,
    RetainedLatestReferences,
    RetainedLogicalRuns,
    RetainedRunObjects,
    RetainedPayloadObjects,
    RetainedEncodedBytes,
    RetainedUnknownBytes,
    RetainedLiveLeases,
    ControlReadTotal,
    ControlWrittenTotal,
    BulkReadTotal,
    BulkWrittenTotal,
}

/// How the measured stage ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PluginPerformanceOutcome {
    Observed,
    Failed,
    Canceled,
}

/// One bounded, data-free timing record. Deserialization admits the closed
/// vocabulary; the native side checks the numeric and identity bounds the
/// schema states before it prints a record.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginPerformanceRecord {
    #[schemars(schema_with = "plugin_performance_schema")]
    pub schema_version: String,
    pub realm: PluginPerformanceRealm,
    pub operation: PluginPerformanceOperation,
    pub stage: PluginPerformanceStage,
    #[schemars(range(min = 0, max = "MAX_PLUGIN_PERFORMANCE_DURATION_MS"))]
    pub duration_ms: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "PLUGIN_PERFORMANCE_ID_PATTERN")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "PLUGIN_PERFORMANCE_ID_PATTERN")]
    pub epoch_reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "PLUGIN_PERFORMANCE_ID_PATTERN")]
    pub attempt_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "PLUGIN_PERFORMANCE_ID_PATTERN")]
    pub job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_PLUGIN_PERFORMANCE_BYTES"))]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_PLUGIN_PERFORMANCE_CALLS"))]
    pub calls: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<PluginPerformanceOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "PLUGIN_PERFORMANCE_CODE_PATTERN")]
    pub safe_code: Option<String>,
}

/// One frontend batch of timing records, sent as JSON text.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginPerformanceSnapshot {
    #[schemars(schema_with = "plugin_performance_schema")]
    pub schema_version: String,
    #[schemars(range(max = "MAX_PLUGIN_PERFORMANCE_CALLS"))]
    pub dropped: u64,
    #[schemars(length(max = "MAX_PLUGIN_PERFORMANCE_RECORDS"))]
    pub records: Vec<PluginPerformanceRecord>,
}
