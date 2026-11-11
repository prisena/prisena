//! The Tauri command payloads and event payloads of the Host (ADR-0155
//! decisions 6 and 7).
//!
//! Every request a command the frontend calls accepts, every response it
//! returns, every Channel message it receives and every event the Host emits
//! is defined here, beside the Host types it carries, so `prisena-schemas` can
//! export them without depending on the Tauri package. The frontend's types
//! and validators are generated from these definitions. Private payloads cross
//! as nested JSON objects in requests and as the payload of one framed raw
//! response ([`encode_framed_response`]); never as JSON text inside JSON.

use std::collections::BTreeMap;

use prisena_format_plugin_host::contract::grpc::{EVIDENCE_CHUNK_BYTES, MAX_EVIDENCE_CHUNKS};
use prisena_format_plugin_host::contract::grpc_wire::AckDisposition;
use prisena_format_plugin_host::contract::{
    GenerationResultEnvelopeV1, MAX_OPERATION_PRIVATE_PAYLOAD_BYTES, QueryRunEnvelopeV1,
};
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
use crate::ftps_settings::{FtpsConnectionSettingsV1, FtpsMountedRootSettingsV1};
use crate::hdfs_settings::{HdfsConnectionSettingsV1, HdfsMountedRootSettingsV1};
use crate::remote_discovery::{BucketDiscoveryPage, RemoteDiscoveryErrorCode, RemoteReadSummary};
use crate::sftp_settings::{SftpConnectionSettingsV1, SftpMountedRootSettingsV1};
use crate::workspace_root::WorkspaceRootSummary;
use crate::{
    FormatJobTarget, GenerationDirectorySelection, HostSessionAttachment,
    PublishedGenerationBinding, SelectedGenerationDestination, SessionPresentationState,
    WorkerPresentationBinding,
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
/// Job failure values use the existing operation failure contract: printable
/// ASCII, at most `MAX_OPERATION_FAILURE_VALUE_BYTES` bytes.
pub const JOB_FAILURE_CODE_PATTERN: &str = r"^[\u0020-\u007e]+$";
/// A bucket region as `HeadBucket` states it.
pub const BUCKET_REGION_PATTERN: &str = "^[A-Za-z0-9._-]+$";
/// A plugin-declared Query switch's key, as `plugin_setting_key` admits it
/// (the engine's own keys are refused by the Host, not the pattern).
pub const PLUGIN_QUERY_SETTING_KEY_PATTERN: &str = "^[a-z][A-Za-z0-9]{0,63}$";
/// Characters of a Job snapshot's phase, table, format or failure subject.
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

/// A plugin-private request object. The frontend sends it as a nested JSON
/// object; the Host passes its JSON encoding to the Worker unchanged in
/// meaning and bounded like any private payload.
pub type PrivatePayloadObject = serde_json::Map<String, serde_json::Value>;

/// `dispatch_format_operation`: one Job of an operation the directory names.
/// The command's `onEvent` Channel receives the Job's [`FormatJobEvent`]s.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatDispatchRequest {
    pub operation_key: String,
    pub target: FormatJobTarget,
    pub private_payload: PrivatePayloadObject,
    /// Explicit default-off native acceptance selector, never plugin payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reader_test_barrier: Option<HdfsReaderTestPhase>,
    /// Explicit native test fault; ordinary builds reject before Task issuance.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reader_test_withhold_dispatch_ack: bool,
}

/// Finite same-Reader acceptance positions. A selector grants no authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HdfsReaderTestPhase {
    AfterInitial,
    AfterData,
    BeforeFinal,
    C2Isolation,
}
#[cfg(feature = "hdfs-reader-test-barriers")]
impl HdfsReaderTestPhase {
    pub(crate) fn wire(self) -> prisena_format_plugin_contract::reader_test_barrier::Phase {
        use prisena_format_plugin_contract::reader_test_barrier::Phase;
        match self {
            Self::AfterInitial => Phase::AfterInitial,
            Self::AfterData => Phase::AfterData,
            Self::BeforeFinal => Phase::BeforeFinal,
            Self::C2Isolation => Phase::C2Isolation,
        }
    }
}

/// Exact bounded echo of all12 genuine Reader correlation fingerprints and
/// its actual Reached frame. Integers use fixed big-endian bytes, so JavaScript
/// cannot round an epoch/ordinal/deadline before echoing it. No input is money.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsReaderTestEcho {
    pub correlation: [[u8; 32]; 12],
    pub connection_revision: [u8; 8],
    pub phase: HdfsReaderTestPhase,
    pub bootstrap_digest: [u8; 32],
    pub supply_nonce: [u8; 32],
    pub barrier_nonce: [u8; 32],
    pub range_ordinal: [u8; 8],
    pub event_ordinal: [u8; 8],
    pub hold_deadline_ns: [u8; 8],
}

/// Descriptive bounded test evidence; these values grant no source, payment
/// or account-zero authority. Exact u64 values cross as big-endian bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HdfsReaderTestSnapshot {
    pub bytes: [u8; 8],
    pub kerberos_bytes: [u8; 8],
    pub ipc_bytes: [u8; 8],
    pub namenode_channels: u8,
    pub datanode_attempts: u8,
    pub tasks: u8,
    pub queues: u8,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HdfsReaderTestObservation {
    pub binding_digest: [u8; 32],
    pub bootstrap_digest: [u8; 32],
    pub supply_nonce: [u8; 32],
    pub barrier_nonce: [u8; 32],
    pub plan_digest: [u8; 32],
    pub fixture_tag: [u8; 32],
    pub results: [prisena_format_plugin_contract::reader_test_observation::ProbeResult; 7],
    pub live: HdfsReaderTestSnapshot,
    pub peak: HdfsReaderTestSnapshot,
    pub attempts_admitted: u32,
    pub flags: u32,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HdfsReaderTestOutcome {
    Done,
    Failed,
    Closed,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HdfsReaderTestEvidenceAvailability {
    Reported,
    Unavailable,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HdfsReaderTestAttemptPlan {
    pub original_physical_cap: u32,
    pub grant_namenode: u32,
    pub grant_datanode: u32,
    pub grant_final: u32,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
pub enum HdfsReaderTestWithheldAckCode {
    #[serde(rename = "hdfsReaderTestPostSubmittedWithheldAck")]
    PostSubmittedWithheldAck,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HdfsReaderTestWithheldAckCut {
    pub mode: HdfsReaderTestWithheldAckCode,
    pub native_submitted_observed: bool,
    pub original_cancel_requested: bool,
    pub original_live_at_cut: HdfsReaderTestSnapshot,
}
/// Complete production original-account sample at the named Released-confirmation
/// cut. All twelve values are exact big-endian u64 words, ordered bytes,
/// kerberosBytes, ipcBytes, retainedBytes, nnChannels, dnAttempts,
/// queuedOperations, tasks, readers, directories, entries, cursors.
/// Includes all then-live observer/control/native debt; never a final-zero fact.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HdfsReaderTestOriginalAccountSnapshot {
    pub live: [[u8; 8]; 12],
    pub admission_closed: bool,
    pub accounting_fault: bool,
}
impl HdfsReaderTestOriginalAccountSnapshot {
    #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
    pub(crate) fn from_original(value: &crate::hdfs_account::OperationSnapshot) -> Self {
        let v = &value.live;
        Self {
            live: [
                (v.bytes as u64).to_be_bytes(),
                (v.kerberos_bytes as u64).to_be_bytes(),
                (v.ipc_bytes as u64).to_be_bytes(),
                (v.retained_bytes as u64).to_be_bytes(),
                (v.nn_channels as u64).to_be_bytes(),
                (v.dn_attempts as u64).to_be_bytes(),
                (v.queued_operations as u64).to_be_bytes(),
                (v.tasks as u64).to_be_bytes(),
                (v.readers as u64).to_be_bytes(),
                (v.directories as u64).to_be_bytes(),
                (v.entries as u64).to_be_bytes(),
                (v.cursors as u64).to_be_bytes(),
            ],
            admission_closed: value.admission_closed,
            accounting_fault: value.accounting_fault,
        }
    }
}
/// Descriptive state of one native output generation, not its slot's physical free.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HdfsReaderTestGenerationObservation {
    Unused,
    Retired,
    Unavailable,
}
/// Same accepted Job's fixed test-only deferred rejection. No value is a payer,
/// source, credit, join or whole-original retirement receipt.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HdfsReaderTestWithheldAckRejection {
    pub code: HdfsReaderTestWithheldAckCode,
    pub job_id: String,
    pub released_request_ordinal: [u8; 8],
    pub succeeded_observed_before_release: bool,
    pub original_live_at_released_confirmation: HdfsReaderTestOriginalAccountSnapshot,
    /// Progress, Evidence and Terminal in that fixed order.
    pub output_generations: [HdfsReaderTestGenerationObservation; 3],
    #[schemars(default)]
    pub host_runner_joined: Option<bool>,
    #[schemars(default)]
    pub last_native_alias_retired: Option<bool>,
    #[schemars(default)]
    pub source_physical_retired: Option<bool>,
    #[schemars(default)]
    pub whole_original_zero: Option<bool>,
}

/// No missing report is represented as zero counters or a successful reap.
/// hostReapObserved comes only from the Host's opaque actual-reap view; it does
/// not describe Host task/Format aliases or complete original account-zero.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HdfsReaderTestEvidence {
    #[schemars(default)]
    pub phase: Option<HdfsReaderTestPhase>,
    pub availability: HdfsReaderTestEvidenceAvailability,
    #[schemars(default)]
    pub correlation: Option<[[u8; 32]; 12]>,
    #[schemars(default)]
    pub connection_revision: Option<[u8; 8]>,
    #[schemars(default)]
    pub bootstrap_digest: Option<[u8; 32]>,
    #[schemars(default)]
    pub outcome: Option<HdfsReaderTestOutcome>,
    #[schemars(default)]
    pub failure_code: Option<u16>,
    #[schemars(default)]
    pub attempt_plan: Option<HdfsReaderTestAttemptPlan>,
    #[schemars(default)]
    pub counters: Option<[[u8; 8]; 25]>,
    #[schemars(default)]
    pub observation: Option<HdfsReaderTestObservation>,
    pub host_reap_observed: bool,
    #[schemars(default)]
    pub withheld_ack_cut: Option<HdfsReaderTestWithheldAckCut>,
}

/// Feature-only HD16 command. Actual Window and Job lookup precedes the
/// same fixed-slot controller's complete echo/deadline/one-shot release gate.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsReaderTestReleaseRequest {
    #[schemars(regex = "HOST_ID_PATTERN")]
    pub job_id: String,
    pub reached: HdfsReaderTestEcho,
    #[serde(default)]
    pub abort: bool,
}

/// `dispatch_format_query`: one Query of a Session's own Function. The
/// command's `onEvent` Channel receives the Job's [`FormatJobEvent`]s.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatQueryRequest {
    pub function_id: String,
    pub session_handle: String,
    pub private_payload: PrivatePayloadObject,
}

/// `dispatch_format_generation`: one generation into a create-only output.
/// The command's `onEvent` Channel receives the Job's [`FormatJobEvent`]s.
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
    pub private_payload: PrivatePayloadObject,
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

/// `cancel_format_job`, `acknowledge_format_job_result` and
/// `discard_format_job_result`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatJobIdRequest {
    pub job_id: String,
}

/// How the payload of one framed response is encoded: UTF-8 JSON, or a binary
/// tabular frame (`[u32 BE header length][JSON header][Arrow IPC stream]`).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FormatPayloadKind {
    Json,
    Binary,
}

/// `fetch_format_job_result`: the framed claimable result of one terminal
/// Job, or one chunk of a Query Run's evidence segment.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatJobResultRequest {
    pub job_id: String,
    /// How the caller decodes the private result: JSON (an Open, a page, a
    /// generation) or a binary tabular frame (a Query Run or a `rows`
    /// window). The Host checks a JSON result is JSON and restates the kind
    /// in the envelope. An evidence chunk is always `binary`.
    pub payload_kind: FormatPayloadKind,
    /// One chunk of the Run's evidence segment instead of the result
    /// (ADR-0181): fetched after the result, once each and in ordinal order,
    /// and framed with a [`FormatJobEvidenceChunkEnvelope`]. Absent: the
    /// result.
    #[serde(default)]
    #[schemars(
        skip_serializing_if = "Option::is_none",
        range(max = "MAX_EVIDENCE_CHUNK_ORDINAL")
    )]
    pub evidence_chunk: Option<u32>,
}

/// The highest evidence chunk ordinal of the longest segment.
pub const MAX_EVIDENCE_CHUNK_ORDINAL: u32 = MAX_EVIDENCE_CHUNKS - 1;

// The Worker cuts segments at the record contract's chunk length.
const _: () =
    assert!(prisena_model::run_evidence::RUN_EVIDENCE_CHUNK_BYTES == EVIDENCE_CHUNK_BYTES);

/// `project_retained_format_evidence`: one zero-I/O projection.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RetainedProjectionRequest {
    pub operation_key: String,
    pub session_handle: String,
    pub private_payload: PrivatePayloadObject,
}

/// The reply of every dispatch: the Job the Host submitted. A dispatch the
/// Host or its Worker refuses is the command's error.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FormatDispatchResponse {
    #[schemars(regex = "HOST_ID_PATTERN")]
    pub job_id: String,
}

/// A nonterminal Job state, as a `progress` event reports it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FormatJobProgressState {
    Queued,
    AwaitingCredentials,
    // Only the Host's pre-submission Open Copy stage may emit this state.
    // Worker Job states have no corresponding value.
    CopyingSource,
    Running,
    Canceling,
}

/// The closed subset of Job failure codes for Host Open Copy failures, under
/// the `capturedCopy` subject. Other Host and Worker Job codes remain extensible.
/// The kernel's fixed list is the source of truth; only cancellation of the
/// native unlock sheet belongs to orchestration rather than the kernel.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct OpenCopyFailureCode(String);

fn open_copy_failure_codes() -> impl Iterator<Item = &'static str> {
    crate::captured_copy::CaptureFailureCode::ALL
        .iter()
        .map(|code| code.as_str())
        .chain(["vaultCanceled"])
}

impl TryFrom<String> for OpenCopyFailureCode {
    type Error = &'static str;

    fn try_from(code: String) -> Result<Self, Self::Error> {
        if open_copy_failure_codes().any(|allowed| allowed == code) {
            Ok(Self(code))
        } else {
            Err("invalidOpenCopyFailureCode")
        }
    }
}

impl From<OpenCopyFailureCode> for String {
    fn from(code: OpenCopyFailureCode) -> Self {
        code.0
    }
}

impl JsonSchema for OpenCopyFailureCode {
    fn schema_name() -> String {
        "OpenCopyFailureCode".into()
    }

    fn json_schema(_: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
        use schemars::schema::{InstanceType, SchemaObject, StringValidation};
        SchemaObject {
            instance_type: Some(InstanceType::String.into()),
            enum_values: Some(
                open_copy_failure_codes()
                    .map(serde_json::Value::from)
                    .collect(),
            ),
            string: Some(Box::new(StringValidation {
                min_length: Some(1),
                max_length: Some(
                    prisena_format_plugin_contract::MAX_OPERATION_FAILURE_VALUE_BYTES as u32,
                ),
                pattern: Some(JOB_FAILURE_CODE_PATTERN.into()),
            })),
            ..Default::default()
        }
        .into()
    }
}

/// The longest Worker duration a terminal Job event forwards: the one hour a
/// plugin performance record may state.
pub const MAX_JOB_WORKER_TIMING_MICROS: u64 = 60 * 60 * 1_000_000;
/// The largest private result size a terminal Job event forwards: the bytes a
/// plugin performance record may state.
pub const MAX_JOB_WORKER_TIMING_BYTES: u64 = MAX_PLUGIN_PERFORMANCE_BYTES;

/// The Worker's own diagnostic timings for one Job, forwarded on its terminal
/// event so a development build can show where the time went. Numbers only:
/// each is the Worker's reported value when it is within its bound and is
/// omitted otherwise, so a Worker can neither carry text here nor make the
/// event invalid. It never changes the Job's state or result. The phase
/// durations are the Worker's coarse local observations (`WorkerJobTiming`,
/// as the plugin guide's Jobs and events defines them); an absent one was
/// not observed.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FormatJobWorkerTiming {
    /// The adapter call, including reading, execution and result preparation.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_JOB_WORKER_TIMING_MICROS"))]
    pub execution_micros: Option<u64>,
    /// The runtime's result validation and publication bookkeeping.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_JOB_WORKER_TIMING_MICROS"))]
    pub finalization_micros: Option<u64>,
    /// The private result payload's size.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_JOB_WORKER_TIMING_BYTES"))]
    pub private_result_bytes: Option<u64>,
    /// Open: source attachment and revision.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_JOB_WORKER_TIMING_MICROS"))]
    pub open_source_micros: Option<u64>,
    /// Open: footer, metadata and index reads, including source wait.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_JOB_WORKER_TIMING_MICROS"))]
    pub open_read_micros: Option<u64>,
    /// Open: metadata loading beyond those reads (decoding, validation, setup).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_JOB_WORKER_TIMING_MICROS"))]
    pub open_decode_micros: Option<u64>,
    /// Open: Page structure capture, retained accounting and the Overview.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_JOB_WORKER_TIMING_MICROS"))]
    pub open_capture_micros: Option<u64>,
    /// Open: Inspection Document construction and reply encoding.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_JOB_WORKER_TIMING_MICROS"))]
    pub open_document_micros: Option<u64>,
    /// Query: runtime admission to its execution slot and permit.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_JOB_WORKER_TIMING_MICROS"))]
    pub query_queue_wait_micros: Option<u64>,
    /// Query: parsing, logical and physical planning.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_JOB_WORKER_TIMING_MICROS"))]
    pub query_plan_micros: Option<u64>,
    /// Query: creating and draining the executed plan's stream.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_JOB_WORKER_TIMING_MICROS"))]
    pub query_execute_micros: Option<u64>,
    /// Query: Arrow IPC and frame encoding.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_JOB_WORKER_TIMING_MICROS"))]
    pub query_encode_micros: Option<u64>,
    /// Query: terminal metrics and plan evidence from the executed plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_JOB_WORKER_TIMING_MICROS"))]
    pub query_metrics_micros: Option<u64>,
}

impl FormatJobWorkerTiming {
    /// The bounded reading of a Worker's reported timing, or nothing when no
    /// field of it is within its bound. A saturated duration is dropped.
    pub fn from_worker(
        timing: &prisena_format_plugin_host::contract::grpc_wire::WorkerJobTiming,
    ) -> Option<Self> {
        let micros =
            |value: Option<u64>| value.filter(|&value| value <= MAX_JOB_WORKER_TIMING_MICROS);
        let reading = Self {
            execution_micros: micros(timing.execution_micros),
            finalization_micros: micros(timing.finalization_micros),
            private_result_bytes: timing
                .private_result_bytes
                .filter(|&bytes| bytes <= MAX_JOB_WORKER_TIMING_BYTES),
            open_source_micros: micros(timing.open_source_micros),
            open_read_micros: micros(timing.open_read_micros),
            open_decode_micros: micros(timing.open_decode_micros),
            open_capture_micros: micros(timing.open_capture_micros),
            open_document_micros: micros(timing.open_document_micros),
            query_queue_wait_micros: micros(timing.query_queue_wait_micros),
            query_plan_micros: micros(timing.query_plan_micros),
            query_execute_micros: micros(timing.query_execute_micros),
            query_encode_micros: micros(timing.query_encode_micros),
            query_metrics_micros: micros(timing.query_metrics_micros),
        };
        (reading != Self::default()).then_some(reading)
    }
}

/// One event of a dispatched Job, pushed by the Host on the dispatch
/// command's Channel (`onEvent`) until the Job is terminal: `submitted` once
/// the Host knows the Job, `progress` whenever a newer nonterminal reading
/// differs from the last one sent, then exactly one terminal event —
/// `completed` (the result is ready to fetch), `failed` or `canceled`; the
/// latter two state `resultAvailable` when a Query left its partial Run
/// Evidence to claim. Every event names the dispatched Job. Progress
/// counters are exact decimals. `completed` and `failed` may carry the
/// Worker's diagnostic timing.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FormatJobEvent {
    /// One explicitly armed test's bounded, descriptive actual Reader facts.
    /// Native backing is prepaid before Submit and delivered before terminal.
    #[serde(rename_all = "camelCase")]
    ReaderTestEvidence {
        #[schemars(regex = "HOST_ID_PATTERN")]
        job_id: String,
        evidence: Box<HdfsReaderTestEvidence>,
    },
    /// Named bounded control metadata. Native delivery must use the original-
    /// paid HD16 Channel path, retaining its real affine event until outer free.
    #[serde(rename_all = "camelCase")]
    ReaderTestReached {
        #[schemars(regex = "HOST_ID_PATTERN")]
        job_id: String,
        // Wire shape is unchanged. An actual native producer must prepay
        // this exact Box before construction and retain its original through
        // actual outer free; deriving this DTO grants no allocation authority.
        reached: Box<HdfsReaderTestEcho>,
    },
    #[serde(rename_all = "camelCase")]
    Submitted {
        #[schemars(regex = "HOST_ID_PATTERN")]
        job_id: String,
    },
    #[serde(rename_all = "camelCase")]
    Progress {
        #[schemars(regex = "HOST_ID_PATTERN")]
        job_id: String,
        state: FormatJobProgressState,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "JOB_TEXT_PATTERN", length(max = "MAX_JOB_TEXT_CHARS"))]
        phase: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "EXACT_DECIMAL_PATTERN")]
        completed: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "EXACT_DECIMAL_PATTERN")]
        total: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "JOB_TEXT_PATTERN", length(max = "MAX_JOB_TEXT_CHARS"))]
        current_table: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "JOB_TEXT_PATTERN", length(max = "MAX_JOB_TEXT_CHARS"))]
        current_format: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        acknowledged_rows: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        completed_outputs: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        total_outputs: Option<u32>,
    },
    #[serde(rename_all = "camelCase")]
    Completed {
        #[schemars(regex = "HOST_ID_PATTERN")]
        job_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        worker_timing: Option<FormatJobWorkerTiming>,
    },
    /// The Worker's failure code and subject, or the Host's own when it could
    /// no longer follow the Job (a lost epoch, a closed Window, a fenced
    /// source).
    #[serde(rename_all = "camelCase")]
    Failed {
        #[schemars(regex = "HOST_ID_PATTERN")]
        job_id: String,
        #[schemars(
            regex = "JOB_FAILURE_CODE_PATTERN",
            length(
                min = 1,
                max = "prisena_format_plugin_contract::MAX_OPERATION_FAILURE_VALUE_BYTES"
            )
        )]
        code: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "JOB_TEXT_PATTERN", length(max = "MAX_JOB_TEXT_CHARS"))]
        subject: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        diagnostic: Option<prisena_format_plugin_host::contract::OperationDiagnosticV1>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        detail_omitted: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        worker_timing: Option<FormatJobWorkerTiming>,
        /// A failed Query that kept partial Run Evidence leaves it claimable
        /// (ADR-0181): fetch the result, then its evidence chunks, then
        /// acknowledge or discard it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        result_available: bool,
    },
    #[serde(rename_all = "camelCase")]
    Canceled {
        #[schemars(regex = "HOST_ID_PATTERN")]
        job_id: String,
        /// A canceled Query that kept partial Run Evidence leaves it
        /// claimable, as a failed one does.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        result_available: bool,
    },
}

impl FormatJobEvent {
    /// `completed`, `failed` and `canceled` end a Job's events.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Completed { .. } | Self::Failed { .. } | Self::Canceled { .. }
        )
    }
}

/// The envelope of one framed evidence chunk (ADR-0181): the chunk's bytes
/// follow it raw. They do not follow record or UTF-8 boundaries; only the
/// joined chunks decode.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FormatJobEvidenceChunkEnvelope {
    /// The Worker-local Job identity, as the result's envelope states it.
    #[schemars(regex = "HOST_ID_PATTERN")]
    pub worker_job_id: String,
    /// Always `binary`.
    pub payload_kind: FormatPayloadKind,
    /// The exact length of the chunk that follows the envelope.
    #[schemars(range(max = "EVIDENCE_CHUNK_BYTES"))]
    pub payload_bytes: u64,
    #[schemars(range(max = "MAX_EVIDENCE_CHUNK_ORDINAL"))]
    pub ordinal: u32,
    /// The chunk's first byte within the segment: `ordinal` × 1 MiB.
    pub offset: u64,
    /// The segment's last chunk, sent only after the Host verified the whole
    /// segment's length and SHA-256 against its reference.
    pub final_chunk: bool,
}

/// The envelope of one framed Job result: everything the Host knows about
/// the result except its private payload, which follows the envelope as raw
/// bytes.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FormatJobResultEnvelope {
    /// Verified by core against the Host Job's frozen producer/epoch mapping.
    /// Private evidence keeps this worker-local identity; IPC Job IDs do not.
    #[schemars(regex = "HOST_ID_PATTERN")]
    pub worker_job_id: String,
    pub payload_kind: FormatPayloadKind,
    /// The exact length of the payload that follows the envelope.
    pub payload_bytes: u64,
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

/// The envelope of one framed retained projection: the plugin's private JSON
/// follows it as raw UTF-8 bytes.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RetainedProjectionEnvelope {
    pub payload_kind: FormatPayloadKind,
    /// The exact length of the payload that follows the envelope.
    pub payload_bytes: u64,
}

// ---------------------------------------------------------------------------
// Framed responses
// ---------------------------------------------------------------------------

/// The most bytes the JSON envelope of one framed response may occupy. A Job
/// result envelope carries at most a Query Run or a generation result
/// envelope (each at most 60 KiB) beside a few scalars.
pub const MAX_FRAME_ENVELOPE_BYTES: usize = 1024 * 1024;

/// Why a framed response could not be built or split.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameError {
    /// The envelope does not serialize, or exceeds [`MAX_FRAME_ENVELOPE_BYTES`].
    Envelope,
    /// The payload exceeds the private payload bound.
    Payload,
    /// The bytes are shorter than the frame their length prefix states.
    Truncated,
}

/// One raw response body: `[u32 big-endian envelope length][UTF-8 JSON
/// envelope][payload bytes]`. The Host returns it as a `tauri::ipc::Response`,
/// which the WebView receives as one `ArrayBuffer`; the payload is never
/// re-encoded, so a JSON payload stays UTF-8 text and a binary payload stays
/// the Worker's tabular frame.
pub fn encode_framed_response<T: Serialize>(
    envelope: &T,
    payload: &[u8],
) -> Result<Vec<u8>, FrameError> {
    let envelope = serde_json::to_vec(envelope).map_err(|_| FrameError::Envelope)?;
    if envelope.is_empty() || envelope.len() > MAX_FRAME_ENVELOPE_BYTES {
        return Err(FrameError::Envelope);
    }
    if payload.len() > MAX_OPERATION_PRIVATE_PAYLOAD_BYTES as usize {
        return Err(FrameError::Payload);
    }
    let length = u32::try_from(envelope.len()).map_err(|_| FrameError::Envelope)?;
    let mut frame = Vec::with_capacity(4 + envelope.len() + payload.len());
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(&envelope);
    frame.extend_from_slice(payload);
    Ok(frame)
}

/// Split one framed response into its envelope's JSON bytes and its payload.
pub fn decode_framed_response(frame: &[u8]) -> Result<(&[u8], &[u8]), FrameError> {
    let Some((length, rest)) = frame.split_first_chunk::<4>() else {
        return Err(FrameError::Truncated);
    };
    let length = u32::from_be_bytes(*length) as usize;
    if length == 0 || length > MAX_FRAME_ENVELOPE_BYTES {
        return Err(FrameError::Envelope);
    }
    if rest.len() < length {
        return Err(FrameError::Truncated);
    }
    let (envelope, payload) = rest.split_at(length);
    if payload.len() > MAX_OPERATION_PRIVATE_PAYLOAD_BYTES as usize {
        return Err(FrameError::Payload);
    }
    Ok((envelope, payload))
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

/// Native source intention, separate from the Browser observation contract.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserSourceIntent {
    #[default]
    FocusOrOpen,
    Fresh,
}

/// A Browser row as an Opening's source. Native revalidates its observation.
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserSourceRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<BrowserSourceIntent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        skip_serializing_if = "Option::is_none",
        length(min = 1, max = 96),
        regex = "HOST_REFERENCE_PATTERN"
    )]
    pub worker_group_id: Option<String>,
    #[schemars(length(
        min = 1,
        max = "prisena_format_plugin_contract::MAX_OPERATION_KEY_BYTES"
    ))]
    pub operation_key: String,
    #[schemars(length(min = 1, max = 96), regex = "WIRE_ID_PATTERN")]
    pub open_request_id: String,
    pub selection: crate::workspace_browser::wire::BrowserOpenSelection,
    /// Explicit consent to the Root's displayed copy limit. Native checks
    /// the exact current profile before accepting its source.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "BrowserSourceCopy::deserialize_present"
    )]
    pub copy: Option<BrowserSourceCopy>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserSourceCopy {
    /// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
    /// Echoes a Root's displayed cap; it cannot raise the native policy cap.
    #[schemars(range(
        min = 1,
        max = "crate::workspace_browser::policy::captured_copy::MAX_COPY_BYTES"
    ))]
    pub limit_bytes: u64,
}

impl BrowserSourceCopy {
    fn deserialize_present<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Self>, D::Error> {
        Self::deserialize(deserializer).map(Some)
    }
}

impl BrowserSourceRequest {
    pub fn validate(&self) -> Result<(), crate::workspace_browser::wire::BrowserCommandRefusal> {
        self.selection.validate()?;
        if self.copy.is_some_and(|copy| {
            copy.limit_bytes == 0
                || copy.limit_bytes
                    > crate::workspace_browser::policy::captured_copy::MAX_COPY_BYTES
        }) || !prisena_format_plugin_contract::grpc::valid_wire_id(
            &self.operation_key,
            prisena_format_plugin_contract::MAX_OPERATION_KEY_BYTES,
        ) || !prisena_format_plugin_contract::grpc::valid_wire_id(&self.open_request_id, 96)
            || self
                .worker_group_id
                .as_ref()
                .is_some_and(|id| !crate::host::valid_worker_reference(id))
        {
            return Err(crate::workspace_browser::wire::BrowserCommandRefusal::InvalidRequest);
        }
        Ok(())
    }

    pub fn validate_copy_consent(
        copy: Option<BrowserSourceCopy>,
        profile: crate::workspace_root::RemoteRootFileOpen,
    ) -> Result<(), crate::workspace_browser::wire::BrowserCommandRefusal> {
        use crate::workspace_root::RemoteRootFileOpen;
        if matches!(
            (copy, profile),
            (None, RemoteRootFileOpen::Direct) | (None, RemoteRootFileOpen::None)
        ) || matches!((copy, profile), (Some(copy), RemoteRootFileOpen::Copy { limit_bytes }) if copy.limit_bytes == limit_bytes && limit_bytes > 0)
        {
            Ok(())
        } else {
            Err(crate::workspace_browser::wire::BrowserCommandRefusal::InvalidRequest)
        }
    }
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BrowserOpenTarget {
    pub root: crate::workspace_browser::wire::BrowserRootId,
    pub entry: crate::workspace_browser::wire::BrowserEntry,
}

/// What the native picker shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum LocalPickKind {
    File,
    Directory,
    TableWithMetadata,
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
    TableRootWithMetadata,
}

/// Cancel one Window-owned native chooser or dispose its un-dispatched source.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalOpenSourceCancelRequest {
    #[schemars(regex = "WIRE_ID_PATTERN")]
    pub open_request_id: String,
}

/// The native process path and protocol-opt-in commands both return this
/// scalar schema. The renderer reads the decision and cannot select a mode.
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct StorageBrowserModeResponse(pub bool);

impl JsonSchema for StorageBrowserModeResponse {
    fn schema_name() -> String {
        "StorageBrowserModeResponse".into()
    }
    fn is_referenceable() -> bool {
        true
    }
    fn json_schema(generator: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
        <bool as JsonSchema>::json_schema(generator)
    }
}

/// Native chooser cancellation keeps its existing JSON boolean representation.
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct LocalOpenSourceCancelResponse(pub bool);

impl JsonSchema for LocalOpenSourceCancelResponse {
    fn schema_name() -> String {
        "LocalOpenSourceCancelResponse".into()
    }
    fn is_referenceable() -> bool {
        true
    }
    fn json_schema(generator: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
        <bool as JsonSchema>::json_schema(generator)
    }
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
    pub source_access: crate::HostSessionSourceAccess,
    pub file_references: u32,
    pub run_references: u32,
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

/// One entry of the native Query menu (#658). Its item, its key in the
/// WebView and the page's own control carry out the same command on the
/// active Tab of the frontmost window.
#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum QueryMenuCommand {
    Run,
    CancelRun,
    Results,
    Plan,
    Profile,
    EditSql,
    UseRunSql,
}

impl QueryMenuCommand {
    /// Every entry, in the menu's order.
    pub const ALL: [Self; 7] = [
        Self::Run,
        Self::CancelRun,
        Self::Results,
        Self::Plan,
        Self::Profile,
        Self::EditSql,
        Self::UseRunSql,
    ];
}

/// `update_query_menu`: the Query menu entries that apply to the active Tab
/// of the calling Workspace's focused window. Every other entry is greyed,
/// never hidden.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryMenuStateRequest {
    #[schemars(length(max = 7))]
    pub enabled: Vec<QueryMenuCommand>,
}

impl QueryMenuStateRequest {
    /// The schema's item bound, which serde does not enforce; a repeated entry
    /// is the same entry.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.enabled.len() > QueryMenuCommand::ALL.len() {
            return Err("A Query menu state names more entries than the menu has");
        }
        Ok(())
    }
}

/// The payload of a Query menu event: the command, and the Editor Window that
/// was frontmost when an Editor Window rather than its Workspace owner was.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueryMenuEvent {
    pub command: QueryMenuCommand,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "WINDOW_LABEL_PATTERN")]
    pub presenting_window: Option<String>,
}

// ---------------------------------------------------------------------------
// Settings and Connections
// ---------------------------------------------------------------------------

/// The narrow read-only plugin defaults of a second application process: the
/// effective whole-plugin default of every format the Worker described, keyed
/// by format identity.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LocalPluginDefaultView {
    pub document_revision: u64,
    pub plugin_defaults: BTreeMap<String, String>,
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
/// variant, and a plugin switch's key must be one a described plugin
/// declares, so no unvalidated configuration key can reach the document.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum PreferenceMutationRequest {
    /// Selects the whole plugin of one format for new independent Open and
    /// Generate requests; `None` restores the format's registered default.
    #[serde(rename_all = "camelCase")]
    SetPluginDefault {
        #[schemars(regex = "prisena_format_plugin_host::contract::FORMAT_IDENTIFIER_PATTERN")]
        format_id: String,
        #[schemars(
            default,
            regex = "prisena_format_plugin_host::contract::PLUGIN_ID_PATTERN"
        )]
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
    SetHighRefreshRate {
        #[schemars(default)]
        value: Option<bool>,
    },
    SetMemoryLimitMib {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetDiskSpill {
        #[schemars(default)]
        value: Option<bool>,
    },
    SetExecutorThreads {
        #[schemars(default)]
        value: Option<u32>,
    },
    SetTargetPartitions {
        #[schemars(default)]
        value: Option<u32>,
    },
    SetBatchSize {
        #[schemars(default)]
        value: Option<u32>,
    },
    /// Assigns one switch a described plugin declares for the Query Engine
    /// domain; the Host refuses a key no described plugin declares, and
    /// `None` restores the declared default.
    SetPluginQuerySetting {
        #[schemars(regex = "PLUGIN_QUERY_SETTING_KEY_PATTERN")]
        key: String,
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
    SetWorkerQueryMemoryMib {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerQueryExecutionUnits {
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
    SetWorkerRunMetricsMib {
        #[schemars(default)]
        value: Option<u64>,
    },
    SetWorkerStagedEvidenceMib {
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
    CreateHdfsConnection {
        expected_document_revision: u64,
        display_name: String,
        presentation_order: u32,
        config: HdfsConnectionSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    ReplaceHdfsConnectionAccess {
        expected_document_revision: u64,
        connection_id: String,
        expected_connection_revision: String,
        config: HdfsConnectionSettingsV1,
    },
    /// SFTP (WP10b, opt-in Storage Browser only): non-secret configuration;
    /// the password or private key is entered only in the native sheet.
    #[serde(rename_all = "camelCase")]
    CreateSftpConnection {
        expected_document_revision: u64,
        display_name: String,
        presentation_order: u32,
        config: SftpConnectionSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    ReplaceSftpConnectionAccess {
        expected_document_revision: u64,
        connection_id: String,
        expected_connection_revision: String,
        config: SftpConnectionSettingsV1,
    },
    /// FTPS (WP11b, opt-in Storage Browser only): non-secret configuration;
    /// the password is entered only in the native sheet.
    #[serde(rename_all = "camelCase")]
    CreateFtpsConnection {
        expected_document_revision: u64,
        display_name: String,
        presentation_order: u32,
        config: FtpsConnectionSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    ReplaceFtpsConnectionAccess {
        expected_document_revision: u64,
        connection_id: String,
        expected_connection_revision: String,
        config: FtpsConnectionSettingsV1,
    },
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
    CreateHdfsMountedRoot {
        expected_document_revision: u64,
        connection_id: String,
        display_name: String,
        root: HdfsMountedRootSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    UpdateHdfsMountedRoot {
        expected_document_revision: u64,
        mount_id: String,
        display_name: String,
        root: HdfsMountedRootSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    CreateSftpMountedRoot {
        expected_document_revision: u64,
        connection_id: String,
        display_name: String,
        root: SftpMountedRootSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    UpdateSftpMountedRoot {
        expected_document_revision: u64,
        mount_id: String,
        display_name: String,
        root: SftpMountedRootSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    CreateFtpsMountedRoot {
        expected_document_revision: u64,
        connection_id: String,
        display_name: String,
        root: FtpsMountedRootSettingsV1,
    },
    #[serde(rename_all = "camelCase")]
    UpdateFtpsMountedRoot {
        expected_document_revision: u64,
        mount_id: String,
        display_name: String,
        root: FtpsMountedRootSettingsV1,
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
    /// The mutation concerns an SFTP Connection or Mount, which only the
    /// opt-in Storage Browser can create, edit or browse (WP10b).
    pub fn is_sftp(&self) -> bool {
        matches!(
            self,
            Self::CreateSftpConnection { .. }
                | Self::ReplaceSftpConnectionAccess { .. }
                | Self::CreateSftpMountedRoot { .. }
                | Self::UpdateSftpMountedRoot { .. }
        )
    }

    /// Whether this mutation creates, edits, renames or removes an SFTP
    /// Connection or Mount, resolving referenced identities in `registry`.
    /// Only the opt-in Storage Browser may make such a change (WP10b
    /// review); an unknown identity is not SFTP (the mutation refuses it).
    pub fn touches_sftp(
        &self,
        registry: &crate::connection_registry::ConnectionRegistrySnapshot,
    ) -> bool {
        let connection = |id: &str| {
            registry.connections.iter().any(|connection| {
                connection.connection_id == id && connection.access.sftp().is_some()
            })
        };
        let mount = |id: &str| {
            registry
                .mounted_roots
                .iter()
                .any(|mounted| mounted.mount_id == id && mounted.root.sftp().is_some())
        };
        match self {
            Self::CreateSftpConnection { .. }
            | Self::ReplaceSftpConnectionAccess { .. }
            | Self::CreateSftpMountedRoot { .. }
            | Self::UpdateSftpMountedRoot { .. } => true,
            Self::CreateHdfsConnection { .. }
            | Self::CreateConnection { .. }
            | Self::CreateFtpsConnection { .. } => false,
            // An FTPS mutation naming an SFTP identity is refused natively
            // by its own protocol check; it is classified by that identity.
            Self::ReplaceFtpsConnectionAccess { connection_id, .. }
            | Self::CreateFtpsMountedRoot { connection_id, .. } => connection(connection_id),
            Self::UpdateFtpsMountedRoot { mount_id, .. } => mount(mount_id),
            Self::ReplaceHdfsConnectionAccess { connection_id, .. }
            | Self::UpdateConnectionPresentation { connection_id, .. }
            | Self::ReplaceConnectionAccess { connection_id, .. }
            | Self::DeleteConnection { connection_id, .. }
            | Self::CreateHdfsMountedRoot { connection_id, .. }
            | Self::CreateMountedRoot { connection_id, .. } => connection(connection_id),
            Self::UpdateHdfsMountedRoot { mount_id, .. }
            | Self::UpdateMountedRoot { mount_id, .. }
            | Self::ForgetMountedRoot { mount_id, .. } => mount(mount_id),
        }
    }

    /// Whether this mutation creates, edits, renames or removes an FTPS
    /// Connection or Mount, resolving referenced identities in `registry`.
    /// Only the opt-in Storage Browser may make such a change (WP11b, as for
    /// SFTP); an unknown identity is not FTPS (the mutation refuses it).
    pub fn touches_ftps(
        &self,
        registry: &crate::connection_registry::ConnectionRegistrySnapshot,
    ) -> bool {
        let connection = |id: &str| {
            registry.connections.iter().any(|connection| {
                connection.connection_id == id && connection.access.ftps().is_some()
            })
        };
        let mount = |id: &str| {
            registry
                .mounted_roots
                .iter()
                .any(|mounted| mounted.mount_id == id && mounted.root.ftps().is_some())
        };
        match self {
            Self::CreateFtpsConnection { .. }
            | Self::ReplaceFtpsConnectionAccess { .. }
            | Self::CreateFtpsMountedRoot { .. }
            | Self::UpdateFtpsMountedRoot { .. } => true,
            Self::CreateHdfsConnection { .. }
            | Self::CreateConnection { .. }
            | Self::CreateSftpConnection { .. } => false,
            Self::ReplaceSftpConnectionAccess { connection_id, .. }
            | Self::CreateSftpMountedRoot { connection_id, .. }
            | Self::ReplaceHdfsConnectionAccess { connection_id, .. }
            | Self::UpdateConnectionPresentation { connection_id, .. }
            | Self::ReplaceConnectionAccess { connection_id, .. }
            | Self::DeleteConnection { connection_id, .. }
            | Self::CreateHdfsMountedRoot { connection_id, .. }
            | Self::CreateMountedRoot { connection_id, .. } => connection(connection_id),
            Self::UpdateSftpMountedRoot { mount_id, .. }
            | Self::UpdateHdfsMountedRoot { mount_id, .. }
            | Self::UpdateMountedRoot { mount_id, .. }
            | Self::ForgetMountedRoot { mount_id, .. } => mount(mount_id),
        }
    }

    pub fn requires_native_static_handoff(&self) -> bool {
        matches!(
            self,
            Self::CreateHdfsConnection { .. }
                | Self::ReplaceHdfsConnectionAccess { .. }
                | Self::CreateSftpConnection { .. }
                | Self::ReplaceSftpConnectionAccess { .. }
                | Self::CreateFtpsConnection { .. }
                | Self::ReplaceFtpsConnectionAccess { .. }
                | Self::CreateConnection {
                    credential_source: CredentialSourceRequest::VaultStatic {},
                    ..
                }
                | Self::ReplaceConnectionAccess {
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
            PreferenceMutationRequest::SetPluginDefault { format_id, value } => {
                Self::SetPluginDefault {
                    format_id,
                    plugin_id: value,
                }
            }
            PreferenceMutationRequest::SetAppearanceMode { value } => {
                Self::SetAppearanceMode { mode: value }
            }
            PreferenceMutationRequest::SetCodeTheme { value } => {
                Self::SetCodeTheme { theme: value }
            }
            PreferenceMutationRequest::SetHighRefreshRate { value } => {
                Self::SetHighRefreshRate { value }
            }
            PreferenceMutationRequest::SetMemoryLimitMib { value } => Self::SetQueryEngineSetting {
                setting: QueryEngineSetting::MemoryLimitMib(value),
            },
            PreferenceMutationRequest::SetDiskSpill { value } => Self::SetQueryEngineSetting {
                setting: QueryEngineSetting::DiskSpill(value),
            },
            PreferenceMutationRequest::SetExecutorThreads { value } => {
                Self::SetQueryEngineSetting {
                    setting: QueryEngineSetting::ExecutorThreads(value),
                }
            }
            PreferenceMutationRequest::SetTargetPartitions { value } => {
                Self::SetQueryEngineSetting {
                    setting: QueryEngineSetting::TargetPartitions(value),
                }
            }
            PreferenceMutationRequest::SetBatchSize { value } => Self::SetQueryEngineSetting {
                setting: QueryEngineSetting::BatchSize(value),
            },
            PreferenceMutationRequest::SetPluginQuerySetting { key, value } => {
                Self::SetQueryEngineSetting {
                    setting: QueryEngineSetting::Plugin { key, value },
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
            PreferenceMutationRequest::SetWorkerQueryMemoryMib { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueryMemoryMib(value),
                }
            }
            PreferenceMutationRequest::SetWorkerQueryExecutionUnits { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueryExecutionUnits(value),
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
            PreferenceMutationRequest::SetWorkerRunMetricsMib { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::RunMetricsMib(value),
                }
            }
            PreferenceMutationRequest::SetWorkerStagedEvidenceMib { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::StagedEvidenceMib(value),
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
            ConnectionMutationRequest::CreateHdfsConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                config,
            } => Self::CreateHdfsConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                config,
            },
            ConnectionMutationRequest::ReplaceHdfsConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                config,
            } => Self::ReplaceHdfsConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                config,
            },
            ConnectionMutationRequest::CreateSftpConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                config,
            } => Self::CreateSftpConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                config,
            },
            ConnectionMutationRequest::ReplaceSftpConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                config,
            } => Self::ReplaceSftpConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                config,
            },
            ConnectionMutationRequest::CreateSftpMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                root,
            } => Self::CreateSftpMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                root,
            },
            ConnectionMutationRequest::UpdateSftpMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                root,
            } => Self::UpdateSftpMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                root,
            },
            ConnectionMutationRequest::CreateFtpsConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                config,
            } => Self::CreateFtpsConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                config,
            },
            ConnectionMutationRequest::ReplaceFtpsConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                config,
            } => Self::ReplaceFtpsConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                config,
            },
            ConnectionMutationRequest::CreateFtpsMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                root,
            } => Self::CreateFtpsMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                root,
            },
            ConnectionMutationRequest::UpdateFtpsMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                root,
            } => Self::UpdateFtpsMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                root,
            },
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
            ConnectionMutationRequest::CreateHdfsMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                root,
            } => Self::CreateHdfsMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                root,
            },
            ConnectionMutationRequest::UpdateHdfsMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                root,
            } => Self::UpdateHdfsMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                root,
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

/// `check_connection` preserves the existing local reply for other protocols.
/// HDFS has a separate authentication/protection proof, never local readiness.
#[derive(Serialize, JsonSchema)]
#[serde(transparent)]
pub struct ConnectionCheckReply {
    value: ConnectionCheckReplyValue,
    /// Native ownership only. The original operation pays its DTO strings
    /// before they are copied; this hold survives through Tauri serialization.
    #[serde(skip)]
    _payment: Option<crate::hdfs_account::Permit>,
}

#[derive(Serialize, JsonSchema)]
#[serde(untagged)]
#[schemars(rename = "ConnectionCheckReply")]
enum ConnectionCheckReplyValue {
    Local(ConnectionCheckResponse),
    Hdfs(HdfsConnectionCheckResponse),
}

impl ConnectionCheckReply {
    pub fn local(response: ConnectionCheckResponse) -> Self {
        Self {
            value: ConnectionCheckReplyValue::Local(response),
            _payment: None,
        }
    }

    pub fn hdfs(
        response: HdfsConnectionCheckResponse,
        payment: Option<crate::hdfs_account::Permit>,
    ) -> Self {
        Self {
            value: ConnectionCheckReplyValue::Hdfs(response),
            _payment: payment,
        }
    }
}

/// Fixed HD-1 categories. No provider error text or credential identity dump.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HdfsCheckFailureClass {
    Network,
    Authentication,
    EnvironmentPolicy,
    Protection,
    Permission,
    Source,
    Limit,
    CredentialUnavailable,
    Revoked,
    Canceled,
    Internal,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HdfsCheckFailureReason {
    Authority,
    Credential,
    DnsNotImplemented,
    Canceled,
    Revoked,
    Deadline,
    Clock,
    Entropy,
    Funding,
    AuthPaused,
    AutomaticPaused,
    RateLimited,
    Backoff,
    Preauthentication,
    ClientUnknown,
    ClientRevoked,
    KeyExpired,
    AsReplyRejected,
    ClockSkew,
    EnctypePolicy,
    OtherRefusal,
    TaskFailed,
    Authentication,
    NameNode,
    UnsupportedPath,
    Protocol,
    DiscoveryRequests,
    DiscoveryBytes,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsCheckFailure {
    pub class: HdfsCheckFailureClass,
    pub reason: HdfsCheckFailureReason,
}

impl From<crate::connection_registry::hdfs_access::HdfsAccessFailure> for HdfsCheckFailure {
    fn from(failure: crate::connection_registry::hdfs_access::HdfsAccessFailure) -> Self {
        use crate::connection_registry::hdfs_access::{
            HdfsAccessFailure as Failure, HdfsFailureClass as Class, HdfsKdcFailure as Kdc,
            HdfsKdcRefusal as Refusal,
        };
        let class = match failure.class() {
            Class::Network => HdfsCheckFailureClass::Network,
            Class::Authentication => HdfsCheckFailureClass::Authentication,
            Class::EnvironmentPolicy => HdfsCheckFailureClass::EnvironmentPolicy,
            Class::Protection => HdfsCheckFailureClass::Protection,
            Class::Permission => HdfsCheckFailureClass::Permission,
            Class::Source => HdfsCheckFailureClass::Source,
            Class::Limit => HdfsCheckFailureClass::Limit,
            Class::CredentialUnavailable => HdfsCheckFailureClass::CredentialUnavailable,
            Class::Revoked => HdfsCheckFailureClass::Revoked,
            Class::Canceled => HdfsCheckFailureClass::Canceled,
            Class::Internal => HdfsCheckFailureClass::Internal,
        };
        use HdfsCheckFailureReason as Reason;
        let reason = match failure {
            Failure::Authority => Reason::Authority,
            Failure::Credential(_) => Reason::Credential,
            Failure::DnsNotImplemented => Reason::DnsNotImplemented,
            Failure::Canceled => Reason::Canceled,
            Failure::Revoked => Reason::Revoked,
            Failure::Deadline => Reason::Deadline,
            Failure::Clock | Failure::KdcBudget(Refusal::Clock) => Reason::Clock,
            Failure::Entropy => Reason::Entropy,
            Failure::Funding => Reason::Funding,
            Failure::KdcBudget(Refusal::AuthPaused) => Reason::AuthPaused,
            Failure::KdcBudget(Refusal::AutomaticPaused) => Reason::AutomaticPaused,
            Failure::KdcBudget(Refusal::RateLimited) => Reason::RateLimited,
            Failure::KdcBudget(Refusal::Backoff) => Reason::Backoff,
            Failure::Kdc(Kdc::Preauthentication) => Reason::Preauthentication,
            Failure::Kdc(Kdc::ClientUnknown) => Reason::ClientUnknown,
            Failure::Kdc(Kdc::ClientRevoked) => Reason::ClientRevoked,
            Failure::Kdc(Kdc::KeyExpired) => Reason::KeyExpired,
            Failure::Kdc(Kdc::AsReplyRejected) => Reason::AsReplyRejected,
            Failure::Kdc(Kdc::ClockSkew) => Reason::ClockSkew,
            Failure::Kdc(Kdc::EnctypePolicy) => Reason::EnctypePolicy,
            Failure::Kdc(Kdc::OtherRefusal) => Reason::OtherRefusal,
            Failure::TaskFailed => Reason::TaskFailed,
            Failure::Authentication(_) => Reason::Authentication,
            Failure::NameNode(_) => Reason::NameNode,
            Failure::UnsupportedPath => Reason::UnsupportedPath,
            Failure::Protocol => Reason::Protocol,
            Failure::DiscoveryLimit(
                crate::connection_registry::hdfs_access::HdfsDiscoveryLimit::Requests,
            ) => Reason::DiscoveryRequests,
            Failure::DiscoveryLimit(
                crate::connection_registry::hdfs_access::HdfsDiscoveryLimit::Bytes,
            ) => Reason::DiscoveryBytes,
        };
        Self { class, reason }
    }
}

/// Non-secret facts of one completed NN mutual GSS/auth-conf handshake.
/// The AP-REP verification is a successful Check's state-machine postcondition,
/// not a claim derived from requested flags. No directory or DataNode is read.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsConnectionCheckFacts {
    #[schemars(range(min = 1, max = 8))]
    pub answered_kdc_endpoint_ordinal: u8,
    #[schemars(length(min = 1, max = 255))]
    pub realm: String,
    #[schemars(length(min = 1, max = 1024))]
    pub client_principal: String,
    #[schemars(length(min = 1, max = 1024))]
    pub namenode_service_principal: String,
    #[schemars(range(min = 20, max = 20))]
    pub session_key_enctype: i32,
    #[schemars(range(min = 32, max = 32))]
    pub session_key_bytes: u8,
    pub acceptor_subkey: bool,
    #[schemars(schema_with = "hdfs_check_verified")]
    pub auth_conf_selected: bool,
    #[schemars(schema_with = "hdfs_check_verified")]
    pub ap_rep_verified: bool,
    pub ticket_expires_at_unix_ms: u64,
}

fn hdfs_check_verified(_: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
    schemars::schema::SchemaObject {
        instance_type: Some(schemars::schema::InstanceType::Boolean.into()),
        const_value: Some(true.into()),
        ..Default::default()
    }
    .into()
}

impl HdfsConnectionCheckFacts {
    /// Construct under `HdfsCheckCompletion::publish` while its original paid
    /// result is retained. The admitted configuration bounds these three strings.
    pub fn from_published(
        config: &HdfsConnectionSettingsV1,
        published: &crate::connection_registry::hdfs_access::supervisor::PublishedHdfsCheck,
    ) -> Result<Self, crate::connection_registry::hdfs_access::HdfsAccessFailure> {
        Self::from_proof(
            config,
            published.proof(),
            published.answered_kdc_endpoint_ordinal(),
            published.credential_expires_at_seconds(),
        )
    }

    fn from_proof(
        config: &HdfsConnectionSettingsV1,
        proof: prisena_hdfs_nn::CheckProof,
        ordinal: Option<usize>,
        expires_at: i64,
    ) -> Result<Self, crate::connection_registry::hdfs_access::HdfsAccessFailure> {
        use crate::connection_registry::hdfs_access::HdfsAccessFailure as Failure;
        if proof.message_key_enctype != 20
            || proof.expected_encryption_key_bytes != 32
            || !proof.auth_conf_selected
        {
            return Err(Failure::NameNode(prisena_hdfs_nn::Failure::Protection));
        }
        let config = config.config();
        let ordinal = ordinal
            .filter(|ordinal| (1..=config.kdc_endpoints().len()).contains(ordinal))
            .and_then(|ordinal| u8::try_from(ordinal).ok())
            .ok_or(Failure::Authority)?;
        let ticket_expires_at_unix_ms = u64::try_from(expires_at)
            .ok()
            .and_then(|seconds| seconds.checked_mul(1000))
            .ok_or(Failure::Clock)?;
        Ok(Self {
            answered_kdc_endpoint_ordinal: ordinal,
            realm: config.realm().to_owned(),
            client_principal: config.client_principal().as_str().to_owned(),
            namenode_service_principal: config.namenode().principal().as_str().to_owned(),
            session_key_enctype: proof.message_key_enctype,
            session_key_bytes: 32,
            acceptor_subkey: proof.acceptor_subkey,
            auth_conf_selected: proof.auth_conf_selected,
            ap_rep_verified: true,
            ticket_expires_at_unix_ms,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum HdfsConnectionCheckOutcome {
    Succeeded {
        facts: HdfsConnectionCheckFacts,
    },
    Failed {
        failure: HdfsCheckFailure,
    },
    #[serde(rename_all = "camelCase")]
    AuthPaused {
        /// Present for the attempt that failed; absent for a budget-only refusal.
        #[schemars(default)]
        failure: Option<HdfsCheckFailure>,
    },
}

/// Opt-in HDFS reply. Times are observations only; this grants no IO authority.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsConnectionCheckResponse {
    pub request_id: String,
    pub connection_id: String,
    pub connection_revision: String,
    pub observed_at_unix_ms: u64,
    pub elapsed_ms: u64,
    /// Host budget converted from its monotonic deadline for display only.
    #[schemars(default)]
    pub next_check_at_unix_ms: Option<u64>,
    pub outcome: HdfsConnectionCheckOutcome,
}

/// Explicit opt-in Root Check input. The native registry resolves the path;
/// a renderer cannot request an arbitrary path, Binding or Generation.
const HDFS_ROOT_CHECK_ID_PATTERN: &str = "^[A-Za-z0-9._:-]+$";

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsMountedRootCheckRequest {
    #[schemars(length(min = 1, max = 128), regex = "HDFS_ROOT_CHECK_ID_PATTERN")]
    pub request_id: String,
    #[schemars(length(min = 1, max = 128), regex = "HDFS_ROOT_CHECK_ID_PATTERN")]
    pub mount_id: String,
    #[schemars(length(min = 1, max = 128), regex = "HDFS_ROOT_CHECK_ID_PATTERN")]
    pub connection_revision: String,
}
impl HdfsMountedRootCheckRequest {
    pub fn valid(&self) -> bool {
        [&self.request_id, &self.mount_id, &self.connection_revision]
            .into_iter()
            .all(|value| {
                !value.is_empty()
                    && value.len() <= 128
                    && value.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-')
                    })
            })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HdfsRootCheckBasis {
    ServerReported,
}

/// Exact native kind refusals, before the generic Browser error projection.
/// A directory success proves only this one getFileInfo + getListing result.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum HdfsMountedRootCheckOutcome {
    #[serde(rename_all = "camelCase")]
    Directory {
        basis: HdfsRootCheckBasis,
        #[schemars(range(min = 0, max = 4096))]
        first_batch_entries: u32,
        server_remaining_entries: u32,
    },
    NotDirectory {},
    NotFound {},
    SymlinkRefused {},
    PermissionDenied {},
    Unsupported {},
    Refused {
        failure: HdfsCheckFailure,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HdfsMountedRootCheckResponse {
    pub request_id: String,
    pub mount_id: String,
    pub connection_revision: String,
    pub absolute_path: String,
    pub observed_at_unix_ms: u64,
    pub elapsed_ms: u64,
    #[schemars(default)]
    pub next_check_at_unix_ms: Option<u64>,
    pub outcome: HdfsMountedRootCheckOutcome,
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
    pub remote_read_summary: Option<Box<RemoteReadSummary>>,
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

/// Which SFTP v3 request answered an SFTP Mounted Root Check.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SftpRootCheckProof {
    /// LSTAT of the mount path in its parent (PathResolvable).
    Lstat,
    /// `/` has no parent: OPENDIR and one READDIR batch of `/`.
    Opendir,
}

/// What one SFTP Mounted Root Check observed. A directory is at most
/// server-reported: SFTP v3 has no inode, so a same-name replacement is not
/// detectable, and a client-side LSTAT does not prove that no intermediate
/// directory is replaced later. No file content is read.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SftpMountedRootCheckOutcome {
    #[serde(rename_all = "camelCase")]
    Directory { proof: SftpRootCheckProof },
    /// The path resolves to another kind (file, link, special): not browsable.
    #[serde(rename_all = "camelCase")]
    NotDirectory {
        proof: SftpRootCheckProof,
        entry_kind: crate::workspace_browser::wire::BrowserEntryKind,
    },
    /// No presence proof: NO_SUCH_FILE is ambiguous in SFTP v3 (it also
    /// reports a missing or non-directory parent), and a refusal is no proof.
    #[serde(rename_all = "camelCase")]
    Indeterminate {
        proof: SftpRootCheckProof,
        issue: crate::workspace_browser::wire::BrowserIssue,
    },
    /// The check stopped before the path: host key, credential, login,
    /// endpoint or budget. A host key it observed awaits confirmation.
    #[serde(rename_all = "camelCase")]
    Refused {
        issue: crate::workspace_browser::wire::BrowserIssue,
    },
}

/// The reply of `check_sftp_mounted_root` (opt-in Storage Browser only).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SftpMountedRootCheckResponse {
    pub request_id: String,
    pub mount_id: String,
    /// The literal Mount path the check examined: a result describes only
    /// this path, not one the Mount was edited to while it ran.
    #[schemars(length(min = 1, max = 4096))]
    pub absolute_path: String,
    pub connection_revision: String,
    /// The host-key trust epoch the check's Binding used (0: none trusted).
    #[schemars(range(min = 0, max = 9007199254740991u64))]
    pub trust_epoch: u64,
    pub outcome: SftpMountedRootCheckOutcome,
}

/// The reply of `confirm_sftp_host_key`: the native sheet trusted the
/// observed key (a new trust epoch), or the user canceled it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SftpHostKeyConfirmationOutcome {
    Confirmed(crate::connection_registry::ConnectionMutationReceipt),
    Canceled,
}

/// How much of the Mount's listing an FTPS Mounted Root Check saw. Never
/// more than what the server reported (FTP has no qualified completeness).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FtpsRootListingCompleteness {
    /// The listing ended legally within the first batch (TLS `close_notify`
    /// on the data connection, then 226/250) and every name was kept: what
    /// the server reported.
    ServerReported,
    /// It ended legally, but the server's reply said it truncated the
    /// listing, or Prisena omitted names it cannot represent or lines it
    /// cannot read (`serverTruncated`, `omittedNames` say which).
    KnownTruncated,
    /// Prisena stopped at its own first-batch limit while the listing was
    /// still running normally: more names followed.
    FirstBatchOnly,
}

/// Why an FTPS server is not browsable under the v1 policy (ADR-0236): the
/// Driver's own finding, more precise than the Explorer's reason.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FtpsQualificationFinding {
    /// FEAT lacks MLST or MLSD is not implemented; LIST is never parsed.
    MachineListingUnavailable,
    /// The server refused `AUTH TLS` (explicit mode); nothing else was sent.
    TlsRefused,
    /// The server refused `PBSZ 0`/`PROT P` before sign-in.
    DataProtectionRefused,
    /// A data connection presented another certificate than the trusted one
    /// the control connection verified, or could not prove its key (WP11b
    /// review P1-1). `USER`/`PASS` had gone over the verified control
    /// connection; nothing received on the data connection was used.
    DataCertificateMismatch,
}

/// Why an FTPS Mounted Root Check stopped before it listed the path: one
/// closed reason per wording (WP11b review F4, F5, F9, P2-1).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FtpsCheckRefusalCause {
    /// The control connection's certificate (a first contact or a change)
    /// was refused and recorded for review, before `USER`/`PASS`.
    CertificateObserved,
    /// A certificate already awaits review: no connection was made.
    CertificateAwaitingReview,
    /// The handshake signature did not verify with the presented
    /// certificate's key: the server did not prove it holds the private key.
    CertificateKeyNotProven,
    /// The presented certificate cannot verify a handshake signature at all
    /// (for example an X.509 v1 certificate), so it could never be trusted.
    CertificateUnusable,
    /// The vault holds no usable password for this Connection.
    PasswordUnavailable,
    /// The credential vault is locked.
    VaultLocked,
    /// The server refused the user name or password.
    SignInRefused,
    /// The server could not be reached, or answered with a transient
    /// (4xx) reply.
    EndpointUnavailable,
    /// This Connection used its connection attempts for this minute.
    AttemptBudget,
    /// This Connection reached its request rate for this minute.
    RequestRate,
    /// Prisena's own capacity (concurrent work, memory, sockets) was full.
    Capacity,
    /// The server's replies exceeded Prisena's protocol input limits.
    ProtocolLimit,
    /// The certificate observation store is full of observations under
    /// review, so no new one could be kept.
    ObservationCapacity,
    /// The check's time limit ran out.
    TimedOut,
    /// The Connection changed while the check ran.
    ConnectionChanged,
    /// The server refused a request the check needs (a passive data
    /// connection, the listing command).
    RequestRefused,
    /// Any other failure (a protocol error).
    Other,
}

/// What one FTPS Mounted Root Check observed: an MLST of the Mount path,
/// then (for a directory) one bounded MLSD of its first batch; no file
/// content. FTP answers 550 for a missing and a refused path alike, has no
/// cross-connection object identity, and a string path cannot prove that
/// an intermediate directory is not replaced later.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FtpsMountedRootCheckOutcome {
    /// The server listed the path as a directory.
    #[serde(rename_all = "camelCase")]
    Directory {
        completeness: FtpsRootListingCompleteness,
        /// Names listed (not shown, only counted).
        #[schemars(range(min = 0, max = 1000000))]
        entries: u32,
        /// Names Prisena cannot represent or lines it cannot read, omitted.
        #[schemars(range(min = 0, max = 1000000))]
        omitted_names: u32,
        /// The server's completion reply said it truncated the listing.
        server_truncated: bool,
    },
    /// MLST named the path as something other than a directory (the type
    /// fact as the server states it); it was not listed.
    #[serde(rename_all = "camelCase")]
    NotDirectory {
        entry_kind: crate::workspace_browser::wire::BrowserEntryKind,
    },
    /// The listing started but did not end legally (no authenticated end of
    /// the data connection, or a failed transfer): what arrived may be
    /// incomplete, so nothing about the directory's contents is claimed.
    #[serde(rename_all = "camelCase")]
    Interrupted {
        /// Names received in completed batches before the failure.
        #[schemars(range(min = 0, max = 1000000))]
        entries: u32,
        issue: crate::workspace_browser::wire::BrowserIssue,
    },
    /// The server refused to type or list the path: 550 covers a missing
    /// path and a refused one alike, so nothing is proven.
    #[serde(rename_all = "camelCase")]
    Indeterminate {
        issue: crate::workspace_browser::wire::BrowserIssue,
    },
    /// The server is not browsable under the v1 FTPS policy.
    #[serde(rename_all = "camelCase")]
    NotQualified {
        finding: FtpsQualificationFinding,
        issue: crate::workspace_browser::wire::BrowserIssue,
    },
    /// The check stopped before it reached the path.
    #[serde(rename_all = "camelCase")]
    Refused {
        cause: FtpsCheckRefusalCause,
        issue: crate::workspace_browser::wire::BrowserIssue,
    },
}

/// The reply of `check_ftps_mounted_root` (opt-in Storage Browser only).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FtpsMountedRootCheckResponse {
    pub request_id: String,
    pub mount_id: String,
    /// The literal Mount path the check examined: a result describes only
    /// this path, not one the Mount was edited to while it ran.
    #[schemars(length(min = 1, max = 4096))]
    pub absolute_path: String,
    pub connection_revision: String,
    /// The certificate trust epoch the check's Binding used (0: none trusted).
    #[schemars(range(min = 0, max = 9007199254740991u64))]
    pub trust_epoch: u64,
    pub outcome: FtpsMountedRootCheckOutcome,
}

/// The reply of `confirm_ftps_certificate`: the native sheet trusted the
/// observed certificate (a new trust epoch), or the user canceled it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FtpsCertificateConfirmationOutcome {
    Confirmed(crate::connection_registry::ConnectionMutationReceipt),
    Canceled,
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

/// A display-only hover reading. `hide` dismisses the caller Window's panel;
/// this carries no source, Session or native-window authority.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum NativeHoverRequest {
    Show { tip: NativeHoverTip },
    Hide {},
}

#[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeHoverTip {
    #[schemars(length(max = 128))]
    pub kind: String,
    #[schemars(length(max = 512))]
    pub label: String,
    #[schemars(length(max = 12))]
    pub lines: Vec<NativeHoverLine>,
    pub appearance: NativeHoverAppearance,
    /// CSS pixels from the invoking WebView's top-left, never screen coordinates.
    pub anchor: NativeHoverAnchor,
}

#[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeHoverLine {
    #[schemars(length(max = 128))]
    pub term: String,
    #[schemars(length(max = 512))]
    pub value: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeHoverAnchor {
    #[schemars(range(min = 0, max = 65536))]
    pub x: f64,
    #[schemars(range(min = 0, max = 65536))]
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum NativeHoverAppearance {
    Light,
    Dark,
}

impl NativeHoverRequest {
    /// Schema character bounds are complemented by UTF-8 byte bounds here.
    pub fn validate(&self) -> Result<(), &'static str> {
        let Self::Show { tip } = self else {
            return Ok(());
        };
        if tip.kind.len() > 128
            || tip.label.len() > 512
            || tip.lines.len() > 12
            || tip
                .lines
                .iter()
                .any(|line| line.term.len() > 128 || line.value.len() > 512)
        {
            return Err("A hover reading exceeds its bounded text or line count");
        }
        if [tip.anchor.x, tip.anchor.y]
            .into_iter()
            .any(|value| !value.is_finite() || !(0.0..=65536.0).contains(&value))
        {
            return Err("A hover anchor must be a finite position inside the WebView");
        }
        Ok(())
    }
}

/// Printable ASCII correlation only; never authority over a Workspace.
const FOCUS_REQUEST_ID_PATTERN: &str = r"^[\x21-\x7E]{1,64}$";

/// Focus one of the caller's native presentations. The optional nonce tags
/// only notifications caused synchronously by this operation.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FocusWorkspaceWindowRequest {
    #[schemars(regex = "NON_EMPTY_PATTERN")]
    pub native_label: String,
    #[serde(default, deserialize_with = "deserialize_focus_request_id")]
    #[schemars(regex = "FOCUS_REQUEST_ID_PATTERN", length(min = 1, max = 64))]
    pub focus_request_id: Option<String>,
}

fn deserialize_focus_request_id<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    let value = Option::<String>::deserialize(deserializer)?;
    if value.as_ref().is_some_and(|id| {
        id.is_empty() || id.len() > 64 || !id.bytes().all(|byte| byte.is_ascii_graphic())
    }) {
        return Err(serde::de::Error::custom(
            "A focus request ID must contain 1–64 printable ASCII characters",
        ));
    }
    Ok(value)
}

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
    /// Captured at the synchronous native notification, before event delivery.
    /// Closed and ordinary user focus notifications never carry a nonce.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(default, regex = "FOCUS_REQUEST_ID_PATTERN", length(min = 1, max = 64))]
    pub focus_request_id: Option<String>,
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
#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum PluginPerformanceRealm {
    Webview,
    NativeHost,
    Worker,
}

/// The Workbench operation one duration belongs to.
#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum PluginPerformanceOperation {
    StorageBrowse,
    Job,
    Open,
    MetadataPreview,
    DataPreview,
    Query,
    Generate,
}

/// The measured stage, or a retained-object count sampled with it.
#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum PluginPerformanceStage {
    Dispatch,
    JobEvents,
    FirstJobReading,
    TerminalObserved,
    ResultBridge,
    EnvelopeParse,
    EnvelopeValidate,
    JsonDecode,
    PluginDecode,
    PluginValidate,
    PluginModel,
    TabularDecode,
    GridFirstVisible,
    ScrollGesture,
    ScrollGestureFrameGapMax,
    EventTimingSupport,
    EventTimingDuration,
    EventTimingInputDelay,
    InputHandlerDelay,
    ActionHandler,
    MainThreadDelayLowerBound,
    HeartbeatGapDiscarded,
    WindowResize,
    WindowFocus,
    WindowVisibility,
    WindowOcclusionSupport,
    RefreshInterval,
    RefreshIntervalSupport,
    ReactRenderSupport,
    ReactRenderActual,
    ReactRenderBase,
    EditorProjectionBuild,
    EditorProjectionSend,
    EditorProjectionReceived,
    EditorProjectionCommit,
    EditorProjectionExpired,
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
    NativeWatch,
    NativeFetch,
    NativeCancel,
    VaultWait,
    WorkerExecute,
    WorkerFinalize,
    WorkerOpenSource,
    WorkerOpenRead,
    WorkerOpenDecode,
    WorkerOpenCapture,
    WorkerOpenDocument,
    WorkerQueryQueueWait,
    WorkerQueryPlan,
    WorkerQueryExecute,
    WorkerQueryEncode,
    WorkerQueryMetrics,
    NativePosixSpawn,
    NativeLaneConnect,
    WorkerSandboxInit,
    WorkerHello,
    WorkerLaneConnect,
    WorkerPhaseExecute,
    WorkerPhaseFinalize,
    WorkerPhaseOpenSource,
    WorkerPhaseOpenCapture,
    WorkerPhaseOpenDocument,
    WorkerPhaseQueryPlan,
    WorkerPhaseQueryExecute,
    WorkerPhaseQueryEncode,
    WorkerPhaseQueryMetrics,
    WorkerQueueInterval,
    WorkerQueueReasons,
    QueryReservationPeak,
    WorkerCohortReservationPeak,
    QuerySpill,
    QuerySpilledRows,
    WorkerDiagnosticUnavailable,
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
#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize, JsonSchema,
)]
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
    pub safe_code: Option<crate::performance_capture::PluginPerformanceCode>,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn hdfs_check_config() -> HdfsConnectionSettingsV1 {
        serde_json::from_value(serde_json::json!({
            "schemaVersion":1,"realm":"EXAMPLE.TEST","clientPrincipal":"viewer@EXAMPLE.TEST",
            "kdcEndpoints":[{"host":"192.0.2.88","port":88}],
            "nameNode":{"endpoint":{"host":"192.0.2.20","port":8020},"servicePrincipal":"nn/explicit@EXAMPLE.TEST"},
            "dataNodeMappings":[{"advertisedEndpoint":{"host":"192.0.2.66","port":9866},"connectEndpoint":{"host":"192.0.2.66","port":9868},"servicePrincipal":"dn/explicit@EXAMPLE.TEST"}],
            "protection":"aes256Sha2GssapiPrivacyV1"
        })).unwrap()
    }

    #[test]
    fn hdfs_check_proof_exposes_only_named_nonsecret_facts() {
        let proof = prisena_hdfs_nn::CheckProof {
            requested_flags: 0,
            message_key_enctype: 20,
            expected_encryption_key_bytes: 32,
            acceptor_subkey: true,
            auth_conf_selected: true,
            progress: Default::default(),
        };
        let config = hdfs_check_config();
        let facts =
            HdfsConnectionCheckFacts::from_proof(&config, proof, Some(1), 1_700_000_060).unwrap();
        assert!(facts.ap_rep_verified);
        // T-N1 erratum (2026-11-01): an acceptor subkey is optional; the
        // mechanism uses the admitted initiator subkey when it is absent.
        let without_acceptor = HdfsConnectionCheckFacts::from_proof(
            &config,
            prisena_hdfs_nn::CheckProof {
                acceptor_subkey: false,
                ..proof
            },
            Some(1),
            1_700_000_060,
        )
        .unwrap();
        assert!(!without_acceptor.acceptor_subkey);
        assert_eq!(facts.ticket_expires_at_unix_ms, 1_700_000_060_000);
        let encoded = serde_json::to_value(facts).unwrap();
        let fields: std::collections::BTreeSet<_> = encoded
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            fields,
            std::collections::BTreeSet::from([
                "answeredKdcEndpointOrdinal",
                "realm",
                "clientPrincipal",
                "namenodeServicePrincipal",
                "sessionKeyEnctype",
                "sessionKeyBytes",
                "acceptorSubkey",
                "authConfSelected",
                "apRepVerified",
                "ticketExpiresAtUnixMs",
            ])
        );
        for ordinal in [None, Some(0), Some(2)] {
            assert!(
                HdfsConnectionCheckFacts::from_proof(&config, proof, ordinal, 1_700_000_060)
                    .is_err()
            );
        }
        for invalid in [
            prisena_hdfs_nn::CheckProof {
                message_key_enctype: 18,
                ..proof
            },
            prisena_hdfs_nn::CheckProof {
                expected_encryption_key_bytes: 16,
                ..proof
            },
            prisena_hdfs_nn::CheckProof {
                auth_conf_selected: false,
                ..proof
            },
        ] {
            assert!(
                HdfsConnectionCheckFacts::from_proof(&config, invalid, Some(1), 1_700_000_060)
                    .is_err()
            );
        }
    }

    #[test]
    fn hdfs_check_failure_categories_preserve_hd1_without_diagnostic_text() {
        use crate::connection_registry::hdfs_access::{
            HdfsAccessFailure as F, HdfsKdcFailure as K,
        };
        use HdfsCheckFailureClass as C;
        use prisena_hdfs_nn::Failure as N;
        let cases = [
            (F::NameNode(N::Connect), C::Network),
            (F::Kdc(K::Preauthentication), C::Authentication),
            (F::DnsNotImplemented, C::EnvironmentPolicy),
            (F::NameNode(N::Protection), C::Protection),
            (F::NameNode(N::AccessDenied), C::Permission),
            (F::NameNode(N::NotFound), C::Source),
            (F::Funding, C::Limit),
            (F::UnsupportedPath, C::Source),
            (F::Protocol, C::Internal),
            (
                F::DiscoveryLimit(
                    crate::connection_registry::hdfs_access::HdfsDiscoveryLimit::Requests,
                ),
                C::Limit,
            ),
            (
                F::DiscoveryLimit(
                    crate::connection_registry::hdfs_access::HdfsDiscoveryLimit::Bytes,
                ),
                C::Limit,
            ),
            (
                F::Credential(crate::connection_registry::ConnectionAvailability::Locked),
                C::CredentialUnavailable,
            ),
            (F::Revoked, C::Revoked),
            (F::Canceled, C::Canceled),
            (F::TaskFailed, C::Internal),
        ];
        for (failure, class) in cases {
            let safe = HdfsCheckFailure::from(failure);
            assert_eq!(safe.class, class);
            assert_eq!(
                serde_json::to_value(safe)
                    .unwrap()
                    .as_object()
                    .unwrap()
                    .len(),
                2
            );
        }
        for (failure, reason) in [
            (
                K::Preauthentication,
                HdfsCheckFailureReason::Preauthentication,
            ),
            (K::ClientUnknown, HdfsCheckFailureReason::ClientUnknown),
            (K::ClientRevoked, HdfsCheckFailureReason::ClientRevoked),
            (K::KeyExpired, HdfsCheckFailureReason::KeyExpired),
            (K::AsReplyRejected, HdfsCheckFailureReason::AsReplyRejected),
            (K::ClockSkew, HdfsCheckFailureReason::ClockSkew),
            (K::EnctypePolicy, HdfsCheckFailureReason::EnctypePolicy),
            (K::OtherRefusal, HdfsCheckFailureReason::OtherRefusal),
        ] {
            assert_eq!(HdfsCheckFailure::from(F::Kdc(failure)).reason, reason);
        }
    }

    #[test]
    fn hdfs_check_response_retains_original_payment_through_serialization() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        use crate::connection_registry::hdfs_access::HdfsAccessFailure;
        let account = crate::hdfs_account::HdfsAggregate::global()
            .begin_host_operation(std::time::Instant::now() + std::time::Duration::from_secs(15))
            .unwrap();
        let baseline = account.snapshot().live;
        let payment = account
            .reserve_kerberos_owned(std::mem::size_of::<ConnectionCheckReply>())
            .unwrap();
        let response = ConnectionCheckReply::hdfs(
            HdfsConnectionCheckResponse {
                request_id: "check.hdfs".into(),
                connection_id: "connection.hdfs".into(),
                connection_revision: "revision.hdfs".into(),
                observed_at_unix_ms: 1_700_000_000_000,
                elapsed_ms: 0,
                next_check_at_unix_ms: None,
                outcome: HdfsConnectionCheckOutcome::Failed {
                    failure: HdfsAccessFailure::DnsNotImplemented.into(),
                },
            },
            Some(payment),
        );
        account.close_admission();
        let value = serde_json::to_value(&response).unwrap();
        assert!(account.snapshot().live.bytes > baseline.bytes);
        assert_eq!(value.as_object().unwrap().len(), 7);
        assert!(value.get("value").is_none());
        assert!(value.get("_payment").is_none());
        drop(response);
        assert_eq!(account.snapshot().live, baseline);
        assert!(!account.snapshot().accounting_fault);
    }

    #[test]
    fn remote_file_open_shapes_round_trip_without_native_authority() {
        use crate::workspace_root::RemoteRootFileOpen;
        let limit = crate::workspace_browser::policy::captured_copy::MAX_COPY_BYTES;
        for (file_open, expected) in [
            (
                RemoteRootFileOpen::Direct,
                serde_json::json!({ "kind": "direct" }),
            ),
            (
                RemoteRootFileOpen::Copy { limit_bytes: limit },
                serde_json::json!({ "kind": "copy", "limitBytes": limit }),
            ),
            (
                RemoteRootFileOpen::None,
                serde_json::json!({ "kind": "none" }),
            ),
        ] {
            let encoded = serde_json::to_value(file_open).unwrap();
            assert_eq!(encoded, expected);
            assert_eq!(
                serde_json::from_value::<RemoteRootFileOpen>(encoded).unwrap(),
                file_open
            );
        }
        assert!(
            serde_json::from_value::<RemoteRootFileOpen>(serde_json::json!({
                "kind": "copy", "limitBytes": limit, "path": "/private/copy"
            }))
            .is_err()
        );
    }

    fn browser_source_request(lease: &str) -> serde_json::Value {
        serde_json::json!({
            "operationKey": "parquet.open.v1",
            "openRequestId": "open-copy-test",
            "selection": {
                "kind": "currentNameBinding",
                "view": { "lease": lease, "epoch": 1 },
                "displayId": "file-1"
            }
        })
    }

    #[test]
    fn browser_source_intent_is_optional_closed_and_native_owned() {
        let absent = browser_source_request("hdfs-view");
        let decoded: BrowserSourceRequest = serde_json::from_value(absent.clone()).unwrap();
        assert_eq!(decoded.intent, None);
        assert_eq!(
            BrowserSourceIntent::default(),
            BrowserSourceIntent::FocusOrOpen
        );
        assert!(
            serde_json::to_value(decoded)
                .unwrap()
                .get("intent")
                .is_none()
        );
        for (wire, expected) in [
            ("focusOrOpen", BrowserSourceIntent::FocusOrOpen),
            ("fresh", BrowserSourceIntent::Fresh),
        ] {
            let mut value = absent.clone();
            value["intent"] = serde_json::json!(wire);
            let decoded: BrowserSourceRequest = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(decoded.intent, Some(expected));
            assert_eq!(serde_json::to_value(decoded).unwrap(), value);
        }
        for invalid in [
            serde_json::json!("latest"),
            serde_json::json!(true),
            serde_json::json!({"kind":"fresh"}),
        ] {
            let mut value = absent.clone();
            value["intent"] = invalid;
            assert!(serde_json::from_value::<BrowserSourceRequest>(value).is_err());
        }
    }

    #[test]
    fn browser_source_copy_consent_round_trips_present_or_absent() {
        let without = browser_source_request("sftp-view");
        let mut with = without.clone();
        with["copy"] = serde_json::json!({
            "limitBytes": crate::workspace_browser::policy::captured_copy::MAX_COPY_BYTES
        });
        for value in [without, with] {
            let request: BrowserSourceRequest = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(request.copy.is_some(), value.get("copy").is_some());
            assert_eq!(serde_json::to_value(request).unwrap(), value);
        }
    }

    #[test]
    fn browser_source_copy_refuses_null_and_unknown_fields() {
        for copy in [
            serde_json::Value::Null,
            serde_json::json!({}),
            serde_json::json!({ "limitBytes": -1 }),
            serde_json::json!({ "limitBytes": 1, "descriptor": 7 }),
        ] {
            let mut request = browser_source_request("sftp-view");
            request["copy"] = copy;
            assert!(serde_json::from_value::<BrowserSourceRequest>(request).is_err());
        }
    }

    #[test]
    fn accept_browser_source_requires_exact_consent_only_for_copy_roots() {
        use crate::workspace_browser::wire::BrowserCommandRefusal;
        use crate::workspace_root::RemoteRootFileOpen;
        let cap = crate::workspace_browser::policy::captured_copy::MAX_COPY_BYTES;
        for lease in ["sftp-view", "ftps-view", "s3-view", "local-view"] {
            let copied = matches!(lease, "sftp-view" | "ftps-view");
            let profile = if copied {
                RemoteRootFileOpen::captured_copy()
            } else {
                RemoteRootFileOpen::Direct
            };
            let mut value = browser_source_request(lease);
            let request: BrowserSourceRequest = serde_json::from_value(value.clone()).unwrap();
            assert!(request.validate().is_ok(), "{lease}");
            assert_eq!(
                BrowserSourceRequest::validate_copy_consent(None, profile).is_ok(),
                !copied
            );
            for limit in [0, 1, cap, u64::MAX] {
                value["copy"] = serde_json::json!({ "limitBytes": limit });
                let request: BrowserSourceRequest = serde_json::from_value(value.clone()).unwrap();
                assert_eq!(request.validate().is_ok(), limit > 0 && limit <= cap);
                assert_eq!(
                    BrowserSourceRequest::validate_copy_consent(request.copy, profile),
                    if copied && limit == cap {
                        Ok(())
                    } else {
                        Err(BrowserCommandRefusal::InvalidRequest)
                    },
                    "{lease}"
                );
            }
        }
    }

    #[test]
    fn copying_source_is_a_nonterminal_wire_progress_state() {
        let state = FormatJobProgressState::CopyingSource;
        let encoded = serde_json::to_value(state).unwrap();
        assert_eq!(encoded, "copyingSource");
        assert_eq!(
            serde_json::from_value::<FormatJobProgressState>(encoded).unwrap(),
            state
        );
    }

    #[test]
    fn open_copy_job_failure_codes_cover_the_kernel_and_are_bounded_ascii() {
        let schema = serde_json::to_value(schemars::schema_for!(OpenCopyFailureCode)).unwrap();
        let codes = schema["enum"].as_array().unwrap();
        let kernel: Vec<_> = crate::captured_copy::CaptureFailureCode::ALL
            .iter()
            .map(|code| serde_json::Value::from(code.as_str()))
            .collect();
        assert_eq!(&codes[..kernel.len()], kernel);
        assert_eq!(&codes[kernel.len()..], [serde_json::json!("vaultCanceled")]);
        let mut seen = std::collections::BTreeSet::new();
        for code in codes {
            let text = code.as_str().unwrap();
            assert!(!text.is_empty());
            assert!(
                text.len() <= prisena_format_plugin_contract::MAX_OPERATION_FAILURE_VALUE_BYTES
            );
            assert!(text.bytes().all(|byte| (0x20..=0x7e).contains(&byte)));
            assert!(seen.insert(text));
            let decoded: OpenCopyFailureCode = serde_json::from_value(code.clone()).unwrap();
            assert_eq!(serde_json::to_value(decoded).unwrap(), *code);
        }
        assert!(
            serde_json::from_value::<OpenCopyFailureCode>(serde_json::json!("arbitraryServerText"))
                .is_err()
        );
    }

    #[test]
    fn query_menu_state_admits_only_the_closed_entries_within_their_count() {
        let request: QueryMenuStateRequest = serde_json::from_value(serde_json::json!({
            "enabled": ["run", "cancelRun", "results", "plan", "profile", "editSql", "useRunSql"]
        }))
        .unwrap();
        assert_eq!(request.enabled, QueryMenuCommand::ALL);
        assert!(request.validate().is_ok());
        let repeated: QueryMenuStateRequest = serde_json::from_value(serde_json::json!({
            "enabled": ["run", "run", "run", "run", "run", "run", "run", "run"]
        }))
        .unwrap();
        assert!(repeated.validate().is_err());
        for refused in [
            serde_json::json!({ "enabled": ["find"] }),
            serde_json::json!({ "enabled": ["Run"] }),
            serde_json::json!({ "enabled": [], "window": "main" }),
            serde_json::json!({}),
        ] {
            assert!(serde_json::from_value::<QueryMenuStateRequest>(refused).is_err());
        }
    }

    #[test]
    fn a_query_menu_event_names_an_editor_window_only_when_one_was_frontmost() {
        assert_eq!(
            serde_json::to_value(QueryMenuEvent {
                command: QueryMenuCommand::CancelRun,
                presenting_window: None,
            })
            .unwrap(),
            serde_json::json!({ "command": "cancelRun" })
        );
        assert_eq!(
            serde_json::to_value(QueryMenuEvent {
                command: QueryMenuCommand::UseRunSql,
                presenting_window: Some("prisena-editor-3".into()),
            })
            .unwrap(),
            serde_json::json!({ "command": "useRunSql", "presentingWindow": "prisena-editor-3" })
        );
    }

    #[test]
    fn high_refresh_rate_requests_admit_only_the_typed_preference() {
        for value in [Some(true), Some(false), None] {
            let request: PreferenceMutationRequest = serde_json::from_value(serde_json::json!({
                "kind": "setHighRefreshRate", "value": value
            }))
            .unwrap();
            assert_eq!(
                PreferenceMutation::from(request),
                PreferenceMutation::SetHighRefreshRate { value }
            );
        }
        for request in [
            serde_json::json!({"kind": "setHighRefreshRate", "value": "true"}),
            serde_json::json!({"kind": "setHighRefreshRate", "value": 1}),
            serde_json::json!({"kind": "setHighRefreshRate", "value": true, "application": "applied"}),
        ] {
            assert!(serde_json::from_value::<PreferenceMutationRequest>(request).is_err());
        }
    }

    #[test]
    fn native_hover_rejects_unbounded_text_and_invalid_positions_without_source_authority() {
        let mut tip = NativeHoverTip {
            kind: "Row Group × Column".to_owned(),
            label: "5 × is_airport".to_owned(),
            lines: vec![NativeHoverLine {
                term: "Bytes".to_owned(),
                value: "205 B".to_owned(),
            }],
            appearance: NativeHoverAppearance::Dark,
            anchor: NativeHoverAnchor { x: 500.0, y: 300.0 },
        };
        assert!(NativeHoverRequest::Hide {}.validate().is_ok());
        assert!(
            NativeHoverRequest::Show { tip: tip.clone() }
                .validate()
                .is_ok()
        );
        tip.label = "数".repeat(171);
        assert!(
            NativeHoverRequest::Show { tip: tip.clone() }
                .validate()
                .is_err()
        );
        tip.label = "column".to_owned();
        for invalid in [f64::NAN, f64::INFINITY, -1.0, 65537.0] {
            tip.anchor.x = invalid;
            assert!(
                NativeHoverRequest::Show { tip: tip.clone() }
                    .validate()
                    .is_err()
            );
        }
        tip.anchor.x = 0.0;
        tip.lines = vec![tip.lines[0].clone(); 13];
        assert!(NativeHoverRequest::Show { tip }.validate().is_err());
        assert!(
            serde_json::from_value::<NativeHoverRequest>(serde_json::json!({
                "kind": "hide", "nativeLabel": "another-window",
            }))
            .is_err()
        );
    }

    #[test]
    fn workspace_focus_request_admits_only_bounded_ascii_correlation() {
        for id in [None, Some("navfocus-lifetime-1"), Some("lifetime:2")] {
            let request = serde_json::json!({ "nativeLabel": "main", "focusRequestId": id });
            let decoded: FocusWorkspaceWindowRequest = serde_json::from_value(request).unwrap();
            assert_eq!(decoded.native_label, "main");
            assert_eq!(decoded.focus_request_id.as_deref(), id);
        }
        let omitted: FocusWorkspaceWindowRequest =
            serde_json::from_value(serde_json::json!({ "nativeLabel": "main" })).unwrap();
        assert!(omitted.focus_request_id.is_none());
        let max = "a".repeat(64);
        assert!(
            serde_json::from_value::<FocusWorkspaceWindowRequest>(
                serde_json::json!({ "nativeLabel": "main", "focusRequestId": max })
            )
            .is_ok()
        );
        for rejected in [
            "".to_owned(),
            "a".repeat(65),
            "中文".to_owned(),
            "with space".to_owned(),
            "line\nbreak".to_owned(),
            "\0".to_owned(),
        ] {
            assert!(
                serde_json::from_value::<FocusWorkspaceWindowRequest>(
                    serde_json::json!({ "nativeLabel": "main", "focusRequestId": rejected })
                )
                .is_err()
            );
        }
        assert!(
            serde_json::from_value::<FocusWorkspaceWindowRequest>(
                serde_json::json!({ "nativeLabel": "main", "unexpected": true })
            )
            .is_err()
        );
    }

    fn result_envelope(kind: FormatPayloadKind, payload: &[u8]) -> FormatJobResultEnvelope {
        FormatJobResultEnvelope {
            worker_job_id: "worker-job-1".into(),
            payload_kind: kind,
            payload_bytes: payload.len() as u64,
            publishes_session: true,
            query_run: None,
            generation_result: None,
        }
    }

    #[test]
    fn a_framed_response_round_trips_its_envelope_and_raw_payload() {
        let json = br#"{"schemaVersion":"prisena-open-document-v1"}"#;
        let frame =
            encode_framed_response(&result_envelope(FormatPayloadKind::Json, json), json).unwrap();
        let length = u32::from_be_bytes(frame[..4].try_into().unwrap()) as usize;
        let (envelope, payload) = decode_framed_response(&frame).unwrap();
        assert_eq!(envelope.len(), length);
        assert_eq!(payload, json);
        let envelope: serde_json::Value = serde_json::from_slice(envelope).unwrap();
        assert_eq!(
            envelope,
            serde_json::json!({
                "workerJobId": "worker-job-1",
                "payloadKind": "json",
                "payloadBytes": json.len(),
                "publishesSession": true,
            })
        );

        // A binary payload is carried byte for byte, including a nested frame.
        let binary = [0u8, 0, 0, 2, b'{', b'}', 0xff, 0xff, 0xff, 0xff, 0, 1];
        let frame = encode_framed_response(
            &result_envelope(FormatPayloadKind::Binary, &binary),
            &binary,
        )
        .unwrap();
        let (envelope, payload) = decode_framed_response(&frame).unwrap();
        assert_eq!(payload, binary);
        let envelope: serde_json::Value = serde_json::from_slice(envelope).unwrap();
        assert_eq!(envelope["payloadKind"], "binary");
        assert_eq!(envelope["payloadBytes"], binary.len());

        // An empty payload is a valid frame.
        let projection = RetainedProjectionEnvelope {
            payload_kind: FormatPayloadKind::Json,
            payload_bytes: 0,
        };
        let frame = encode_framed_response(&projection, &[]).unwrap();
        assert_eq!(decode_framed_response(&frame).unwrap().1, b"");
    }

    #[test]
    fn a_framed_response_refuses_truncation_and_oversized_parts() {
        assert_eq!(
            decode_framed_response(&[0, 0, 0]),
            Err(FrameError::Truncated)
        );
        assert_eq!(
            decode_framed_response(&[0, 0, 0, 0, b'{']),
            Err(FrameError::Envelope)
        );
        assert_eq!(
            decode_framed_response(&[0, 0, 0, 9, b'{', b'}']),
            Err(FrameError::Truncated)
        );
        let oversized = (MAX_FRAME_ENVELOPE_BYTES as u32 + 1).to_be_bytes();
        assert_eq!(
            decode_framed_response(&oversized),
            Err(FrameError::Envelope)
        );
        let huge = "x".repeat(MAX_FRAME_ENVELOPE_BYTES);
        assert_eq!(
            encode_framed_response(&huge, b""),
            Err(FrameError::Envelope)
        );
        let payload = vec![0u8; MAX_OPERATION_PRIVATE_PAYLOAD_BYTES as usize + 1];
        assert_eq!(
            encode_framed_response(&serde_json::json!({}), &payload),
            Err(FrameError::Payload)
        );
    }

    #[test]
    fn job_events_are_tagged_and_omit_absent_fields() {
        let events = [
            FormatJobEvent::Submitted {
                job_id: "job-1".into(),
            },
            FormatJobEvent::Progress {
                job_id: "job-1".into(),
                state: FormatJobProgressState::Running,
                phase: Some("capture".into()),
                completed: Some("1".into()),
                total: Some("2".into()),
                current_table: None,
                current_format: None,
                acknowledged_rows: None,
                completed_outputs: None,
                total_outputs: None,
            },
            FormatJobEvent::Completed {
                job_id: "job-1".into(),
                worker_timing: None,
            },
            FormatJobEvent::Failed {
                job_id: "job-1".into(),
                code: "workerEpochFailed".into(),
                subject: None,
                diagnostic: None,
                detail_omitted: false,
                worker_timing: None,
                result_available: false,
            },
            FormatJobEvent::Canceled {
                job_id: "job-2".into(),
                result_available: false,
            },
            FormatJobEvent::Failed {
                job_id: "job-3".into(),
                code: "queryExecutionFailed".into(),
                subject: None,
                diagnostic: None,
                detail_omitted: false,
                worker_timing: None,
                result_available: true,
            },
            FormatJobEvent::Canceled {
                job_id: "job-4".into(),
                result_available: true,
            },
        ];
        let encoded = events
            .iter()
            .map(|event| serde_json::to_value(event).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            encoded,
            [
                serde_json::json!({ "kind": "submitted", "jobId": "job-1" }),
                serde_json::json!({
                    "kind": "progress", "jobId": "job-1", "state": "running",
                    "phase": "capture", "completed": "1", "total": "2",
                }),
                serde_json::json!({ "kind": "completed", "jobId": "job-1" }),
                serde_json::json!({ "kind": "failed", "jobId": "job-1", "code": "workerEpochFailed" }),
                serde_json::json!({ "kind": "canceled", "jobId": "job-2" }),
                serde_json::json!({
                    "kind": "failed", "jobId": "job-3", "code": "queryExecutionFailed",
                    "resultAvailable": true,
                }),
                serde_json::json!({ "kind": "canceled", "jobId": "job-4", "resultAvailable": true }),
            ]
        );
        assert_eq!(
            events
                .iter()
                .map(FormatJobEvent::is_terminal)
                .collect::<Vec<_>>(),
            [false, false, true, true, true, true, true]
        );
    }

    #[test]
    fn a_result_request_may_name_one_evidence_chunk() {
        let result: FormatJobResultRequest =
            serde_json::from_value(serde_json::json!({"jobId": "job-1", "payloadKind": "binary"}))
                .unwrap();
        assert_eq!(result.evidence_chunk, None);
        let chunk: FormatJobResultRequest = serde_json::from_value(serde_json::json!({
            "jobId": "job-1", "payloadKind": "binary", "evidenceChunk": 3,
        }))
        .unwrap();
        assert_eq!(chunk.evidence_chunk, Some(3));
        for refused in [
            serde_json::json!({ "jobId": "job-1", "payloadKind": "binary", "evidenceChunk": -1 }),
            serde_json::json!({ "jobId": "job-1", "payloadKind": "binary", "evidenceChunk": "3" }),
            serde_json::json!({
                "jobId": "job-1", "payloadKind": "binary", "evidenceChunk": u64::from(u32::MAX) + 1,
            }),
        ] {
            assert!(serde_json::from_value::<FormatJobResultRequest>(refused).is_err());
        }
        assert_eq!(
            serde_json::to_value(FormatJobEvidenceChunkEnvelope {
                worker_job_id: "job-1".into(),
                payload_kind: FormatPayloadKind::Binary,
                payload_bytes: EVIDENCE_CHUNK_BYTES,
                ordinal: 2,
                offset: 2 * EVIDENCE_CHUNK_BYTES,
                final_chunk: false,
            })
            .unwrap(),
            serde_json::json!({
                "workerJobId": "job-1",
                "payloadKind": "binary",
                "payloadBytes": 1_048_576,
                "ordinal": 2,
                "offset": 2_097_152,
                "finalChunk": false,
            })
        );
        assert_eq!(MAX_EVIDENCE_CHUNK_ORDINAL, 527);
    }

    #[test]
    fn worker_timing_forwards_only_bounded_numbers() {
        use prisena_format_plugin_host::contract::grpc_wire::WorkerJobTiming;
        let reported = WorkerJobTiming {
            execution_micros: Some(37_583),
            finalization_micros: Some(MAX_JOB_WORKER_TIMING_MICROS + 1),
            private_result_bytes: Some(4_096),
            query_queue_wait_micros: Some(0),
            query_plan_micros: Some(2_917),
            // A saturated phase is no reading.
            query_execute_micros: Some(u64::MAX),
            ..Default::default()
        };
        let timing = FormatJobWorkerTiming::from_worker(&reported).unwrap();
        assert_eq!(
            timing,
            FormatJobWorkerTiming {
                execution_micros: Some(37_583),
                private_result_bytes: Some(4_096),
                query_queue_wait_micros: Some(0),
                query_plan_micros: Some(2_917),
                ..Default::default()
            }
        );
        assert_eq!(
            serde_json::to_value(FormatJobEvent::Completed {
                job_id: "job-1".into(),
                worker_timing: Some(timing),
            })
            .unwrap(),
            serde_json::json!({
                "kind": "completed", "jobId": "job-1",
                "workerTiming": {
                    "executionMicros": 37_583, "privateResultBytes": 4_096,
                    "queryQueueWaitMicros": 0, "queryPlanMicros": 2_917,
                },
            })
        );
        // Every Worker phase crosses under its camel-case name.
        let phases = WorkerJobTiming {
            open_source_micros: Some(1),
            open_read_micros: Some(2),
            open_decode_micros: Some(3),
            open_capture_micros: Some(4),
            open_document_micros: Some(5),
            query_queue_wait_micros: Some(6),
            query_plan_micros: Some(7),
            query_execute_micros: Some(8),
            query_encode_micros: Some(9),
            query_metrics_micros: Some(10),
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(FormatJobWorkerTiming::from_worker(&phases)).unwrap(),
            serde_json::json!({
                "openSourceMicros": 1, "openReadMicros": 2, "openDecodeMicros": 3,
                "openCaptureMicros": 4, "openDocumentMicros": 5, "queryQueueWaitMicros": 6,
                "queryPlanMicros": 7, "queryExecuteMicros": 8, "queryEncodeMicros": 9,
                "queryMetricsMicros": 10,
            })
        );
        // Nothing within its bound, or nothing reported, forwards nothing.
        for reported in [
            WorkerJobTiming::default(),
            WorkerJobTiming {
                execution_micros: Some(u64::MAX),
                private_result_bytes: Some(MAX_JOB_WORKER_TIMING_BYTES + 1),
                ..Default::default()
            },
        ] {
            assert_eq!(FormatJobWorkerTiming::from_worker(&reported), None);
        }
        let at_bounds = WorkerJobTiming {
            execution_micros: Some(MAX_JOB_WORKER_TIMING_MICROS),
            finalization_micros: Some(0),
            private_result_bytes: Some(MAX_JOB_WORKER_TIMING_BYTES),
            ..Default::default()
        };
        assert_eq!(
            FormatJobWorkerTiming::from_worker(&at_bounds),
            Some(FormatJobWorkerTiming {
                execution_micros: Some(MAX_JOB_WORKER_TIMING_MICROS),
                finalization_micros: Some(0),
                private_result_bytes: Some(MAX_JOB_WORKER_TIMING_BYTES),
                ..Default::default()
            })
        );
        // The bounds keep every forwarded value an exact JavaScript number.
        const {
            assert!(MAX_JOB_WORKER_TIMING_MICROS < 1 << 53);
            assert!(MAX_JOB_WORKER_TIMING_BYTES < 1 << 53);
        }
    }

    #[test]
    fn a_private_payload_crosses_as_a_nested_object_never_as_json_text() {
        let request: FormatDispatchRequest = serde_json::from_value(serde_json::json!({
            "operationKey": "parquet.preview.v1",
            "target": { "kind": "session", "sessionHandle": "session-handle-1" },
            "privatePayload": { "offset": 0, "limit": 50 },
        }))
        .unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(
                &serde_json::to_vec(&request.private_payload).unwrap()
            )
            .unwrap(),
            serde_json::json!({ "limit": 50, "offset": 0 })
        );
        for payload in [serde_json::json!("{}"), serde_json::json!([1])] {
            assert!(
                serde_json::from_value::<FormatDispatchRequest>(serde_json::json!({
                    "operationKey": "parquet.preview.v1",
                    "target": { "kind": "session", "sessionHandle": "session-handle-1" },
                    "privatePayload": payload,
                }))
                .is_err()
            );
        }
        // The retired JSON-text field is an unknown field, not an alias.
        let retired = ["private", "Payload", "Json"].concat();
        let mut request = serde_json::json!({
            "operationKey": "parquet.preview.v1",
            "target": { "kind": "session", "sessionHandle": "session-handle-1" },
        });
        request[retired.as_str()] = serde_json::json!("{}");
        assert!(serde_json::from_value::<FormatDispatchRequest>(request).is_err());
    }
}

#[cfg(all(
    test,
    feature = "hdfs-reader-test-barriers",
    target_os = "macos",
    target_pointer_width = "64"
))]
mod reader_cleanup_observation_tests {
    use super::*;
    #[test]
    fn all_twelve_actual_original_dimensions_and_fault_are_preserved_exactly() {
        use crate::hdfs_account::*;
        let value = OperationSnapshot {
            live: Live {
                bytes: usize::MAX,
                kerberos_bytes: 1,
                ipc_bytes: 2,
                retained_bytes: 3,
                nn_channels: 4,
                dn_attempts: 5,
                queued_operations: 6,
                tasks: 7,
                readers: 8,
                directories: 9,
                entries: 10,
                cursors: 11,
            },
            peak: Live::default(),
            spent: SpendingSnapshot::default(),
            assigned: AssignedSnapshot::default(),
            admission_closed: true,
            accounting_fault: true,
        };
        let actual = HdfsReaderTestOriginalAccountSnapshot::from_original(&value);
        assert_eq!(actual.live[0], u64::MAX.to_be_bytes());
        for i in 1..12 {
            assert_eq!(actual.live[i], (i as u64).to_be_bytes());
        }
        assert!(actual.admission_closed && actual.accounting_fault);
        let maximum = OperationSnapshot {
            live: Live {
                bytes: usize::MAX,
                kerberos_bytes: usize::MAX,
                ipc_bytes: usize::MAX,
                retained_bytes: usize::MAX,
                nn_channels: usize::MAX,
                dn_attempts: usize::MAX,
                queued_operations: usize::MAX,
                tasks: usize::MAX,
                readers: usize::MAX,
                directories: usize::MAX,
                entries: usize::MAX,
                cursors: usize::MAX,
            },
            ..value
        };
        assert_eq!(
            HdfsReaderTestOriginalAccountSnapshot::from_original(&maximum).live,
            [[255; 8]; 12]
        );
    }
    #[test]
    fn actual_operation_sample_keeps_its_control_live_until_actual_account_drop() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let aggregate = crate::hdfs_account::HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        let original = aggregate
            .begin_host_operation(std::time::Instant::now() + std::time::Duration::from_secs(1))
            .unwrap();
        original.close_admission();
        let native_sample = original.snapshot();
        let wire = HdfsReaderTestOriginalAccountSnapshot::from_original(&native_sample);
        assert!(
            native_sample.live.bytes > 0,
            "the actual account control is still owned"
        );
        assert_ne!(wire.live[0], [0; 8]);
        assert!(wire.admission_closed);
        assert_eq!(
            original.snapshot().live,
            native_sample.live,
            "copying descriptive POD changes no payment"
        );
        drop(original);
        assert_eq!(aggregate.snapshot().live, baseline);
        // Real account/control unit evidence; no Reader/native Source is fabricated.
    }
}
