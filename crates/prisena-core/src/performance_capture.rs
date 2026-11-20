//! Closed diagnostic contracts. No source authority or data-bearing strings.
use crate::host_api::{
    PluginPerformanceOperation, PluginPerformanceOutcome, PluginPerformanceRealm as Realm,
    PluginPerformanceStage as Stage,
};
use schemars::JsonSchema;
use serde::{
    Deserialize, Serialize,
    de::{self, SeqAccess, Visitor},
};
use std::fmt;

pub const MAX_SEGMENT_BYTES: usize = 64 * 1024;
pub const MAX_SEGMENT_RECORDS: usize = 256;
pub const MAX_CAPTURE_RECORDS: usize = 40_000;
pub const MAX_EXPORT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_CAPTURE_GENERATION: u64 = 9_007_199_254_740_991;
/// Canonical JSON structural counters must remain exact in trace consumers.
pub const MAX_EXPORT_COUNT: u64 = 9_007_199_254_740_991;

#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum PluginPerformanceCode {
    Available,
    Unavailable,
    PointerInput,
    KeyboardInput,
    OtherInput,
    ActionTab,
    ActionTool,
    ActionDocument,
    ActionExecute,
    ActionCancel,
    ActionOpen,
    Focused,
    Unfocused,
    Visible,
    Hidden,
    SuspendedGap,
    NormalBuild,
    ProfilingBuild,
    WindowChanged,
    ProfilerWorkbenchMount,
    ProfilerWorkbenchUpdate,
    ProfilerWorkbenchNestedUpdate,
    ProfilerDocumentMount,
    ProfilerDocumentUpdate,
    ProfilerDocumentNestedUpdate,
    ProfilerResultGridMount,
    ProfilerResultGridUpdate,
    ProfilerResultGridNestedUpdate,
    ProfilerToolsMount,
    ProfilerToolsUpdate,
    ProfilerToolsNestedUpdate,
    ProfilerEditorProjectionMount,
    ProfilerEditorProjectionUpdate,
    ProfilerEditorProjectionNestedUpdate,
    Partial,
    QueueClassLimit,
    QueueExecutionPermit,
    QueueWeightedUnits,
    QueueMemoryOvercommit,
    QueueWindowRotation,
    QueueProtectedHead,
    NativeClockProved,
    MissingBegin,
    MissingEnd,
    StillRunningAtCutoff,
    LogicalOwnership,
    UnknownPayloads,
    EncodedEquivalent,
    Replaced,
    Capacity,
    NotObserved,
    RouteChanged,
    NotVisible,
    FeedbackSuperseded,
    RequestCanceled,
    RequestFailed,
    PublicationRejected,
    AdmissionRejected,
    ControlRefused,
    TooLate,
    NotCanceled,
    InvalidClock,
    FrameUnavailable,
    NoFrames,
    FrameLimit,
    RafYesLongTaskYes,
    RafYesLongTaskNo,
    RafNoLongTaskYes,
    RafNoLongTaskNo,
    RunResult,
    Preview,
    Document,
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
    AdapterPanic,
    AdapterState,
    AdapterUnavailable,
    Canceled,
    CleanupFailed,
    ConnectionRevisionRevoked,
    CredentialExpired,
    CredentialTimeout,
    CredentialUnavailable,
    CsvContractViolation,
    DestinationChanged,
    DirectoryUnavailable,
    DuplicateSession,
    EndpointUnavailable,
    ExecutionTimeout,
    GeneratedReadbackFailed,
    GeneratedReadbackMismatch,
    GenerationOutputMismatch,
    IncompleteOutput,
    Invalid,
    InvalidByteWindow,
    InvalidCredential,
    InvalidDocument,
    InvalidGenerationRequest,
    InvalidGenerationResultEnvelope,
    InvalidOpenBudget,
    InvalidProjection,
    InvalidQueryDeclaration,
    InvalidQueryRunEnvelope,
    InvalidReadPolicy,
    InvalidReadRange,
    InvalidRequest,
    InvalidSessionPublication,
    InvalidSource,
    LinkedOutput,
    MissingGenerationResultEnvelope,
    MissingOutput,
    MissingOutputAuthority,
    MissingOwner,
    MissingQueryRunEnvelope,
    MissingQueryTarget,
    MissingSession,
    MissingSessionPublication,
    MissingSessionSource,
    NameConflict,
    ObjectUnavailable,
    OpenBudgetOverflow,
    OpenDeadlineExceeded,
    OpenSourceByteLimit,
    OutputAuthorityMismatch,
    OutputDepthExceeded,
    OutputEntriesExceeded,
    OutputExists,
    OutputIdentityMismatch,
    OutputSizeInvalid,
    OutputSizeMismatch,
    OutputTypeMismatch,
    PageBytesFailed,
    PageIntrospectionFailed,
    ParquetCaptureFailed,
    PreviewFailed,
    PrivateResult,
    PrivateSchemaMismatch,
    ProviderBuildFailed,
    PublicationStateInvalid,
    PublicationStateUnknown,
    PublicationUnavailable,
    QueryDeclarationMissing,
    QueryExecutionFailed,
    QueryHoldExpired,
    QueryInjectedFailure,
    QueryMemoryExhausted,
    QueryPlanningFailed,
    QuerySettingsInvalid,
    QuerySettingsMissing,
    QueryTableInvalid,
    ReadAttemptTimeout,
    ReadByteLimit,
    ReadDeadlineExceeded,
    ReadRangeLimit,
    ReadRequestLimit,
    ResourceLimit,
    ResultPreparationFailed,
    ResultTooLarge,
    RetainedAccountOverflow,
    RevisionGuardUnavailable,
    RuntimeUnavailable,
    SessionOwnerMismatch,
    SessionRetentionLimit,
    SessionSourceMismatch,
    ShortRead,
    SourceAuthenticationFailed,
    SourceChanged,
    SourceFenced,
    SourceKindMismatch,
    SourceOutsideScope,
    SourcePermissionDenied,
    SourceProtectionInsufficient,
    SourceProtocolError,
    SourceReadFailed,
    SourceReleased,
    SourceTrustChanged,
    SourceUnavailable,
    StagingConflict,
    SymlinkOutput,
    UnexpectedGenerationResultEnvelope,
    UnexpectedOutput,
    UnexpectedQueryRunEnvelope,
    UnexpectedSessionPublication,
    UnknownSession,
    Unspecified,
    Unsupported,
    UnsupportedOutputMember,
    UnsupportedSource,
    WorkerRetentionLimit,
    WorkerSessionLimit,
    WriteFailed,
    QueryExecutionBudgetExceeded,
    QueryResourcePolicyDraining,
    QueryMemoryOvercommitted,
    OtherFailure,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceKind {
    Span,
    Summary,
    Sample,
    Instant,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PerformanceClass {
    Essential,
    Bulk,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PerformanceCountClass {
    Structural,
    Cardinality,
}
#[derive(Clone, Copy, Debug)]
pub struct PerformanceStageProfile {
    pub kind: PerformanceKind,
    pub class: PerformanceClass,
    pub realm: Realm,
    pub parent: Option<Stage>,
    pub counterpart: Option<Stage>,
    pub bytes: PerformanceCountClass,
    pub calls: PerformanceCountClass,
}
/// Exhaustive vocabulary: adding a stage requires an explicit privacy/placement decision.
pub fn plugin_performance_stage_profile(stage: Stage) -> Option<PerformanceStageProfile> {
    use PerformanceClass::*;
    use PerformanceKind::*;
    use Stage::*;
    let (kind, class, realm, parent, counterpart) = match stage {
        Truncated => return None,
        Dispatch => (Span, Essential, Realm::Webview, None, Some(NativeDispatch)),
        ResultBridge => (Span, Essential, Realm::Webview, None, Some(NativeFetch)),
        Cancel => (Span, Essential, Realm::Webview, None, Some(NativeCancel)),
        PluginModel | TabularDecode => {
            (Summary, Essential, Realm::Webview, Some(PluginDecode), None)
        }
        PluginValidate => (Span, Essential, Realm::Webview, Some(PluginDecode), None),
        JobEvents | FrameGapMax | ScrollGestureFrameGapMax => {
            (Summary, Bulk, Realm::Webview, None, None)
        }
        EventTimingDuration
        | EventTimingInputDelay
        | InputHandlerDelay
        | MainThreadDelayLowerBound
        | RefreshInterval
        | ReactRenderActual
        | ReactRenderBase => (Summary, Bulk, Realm::Webview, None, None),
        ActionHandler => (Span, Bulk, Realm::Webview, None, None),
        EventTimingSupport
        | HeartbeatGapDiscarded
        | WindowResize
        | WindowFocus
        | WindowVisibility
        | WindowOcclusionSupport
        | RefreshIntervalSupport
        | ReactRenderSupport => (Instant, Bulk, Realm::Webview, None, None),
        EditorProjectionBuild | EditorProjectionSend | EditorProjectionCommit => {
            (Span, Essential, Realm::Webview, None, None)
        }
        EditorProjectionReceived | EditorProjectionExpired => {
            (Instant, Essential, Realm::Webview, None, None)
        }
        FrameApiSupport => (Instant, Bulk, Realm::Webview, None, None),
        RetainedSessions
        | RetainedLiveSessions
        | RetainedFileTabs
        | RetainedRunTabs
        | RetainedLatestReferences
        | RetainedLogicalRuns
        | RetainedRunObjects
        | RetainedPayloadObjects
        | RetainedEncodedBytes
        | RetainedUnknownBytes
        | RetainedLiveLeases => (Sample, Bulk, Realm::Webview, None, None),
        ControlReadTotal | ControlWrittenTotal | BulkReadTotal | BulkWrittenTotal => {
            (Sample, Bulk, Realm::NativeHost, None, None)
        }
        NativeDispatch | NativeWatch | NativeFetch | NativeCancel | VaultWait
        | NativePosixSpawn | NativeLaneConnect => (Span, Essential, Realm::NativeHost, None, None),
        WorkerExecute | WorkerFinalize | WorkerQueryQueueWait => {
            (Span, Essential, Realm::Worker, None, None)
        }
        WorkerOpenRead | WorkerOpenDecode | WorkerQueryPlan => {
            (Summary, Essential, Realm::Worker, Some(WorkerExecute), None)
        }
        WorkerQueueReasons | WorkerDiagnosticUnavailable => {
            (Instant, Essential, Realm::Worker, None, None)
        }
        QueryReservationPeak | WorkerCohortReservationPeak | QuerySpill | QuerySpilledRows => {
            (Sample, Essential, Realm::Worker, None, None)
        }
        WorkerSandboxInit
        | WorkerHello
        | WorkerLaneConnect
        | WorkerPhaseExecute
        | WorkerPhaseFinalize
        | WorkerPhaseOpenSource
        | WorkerPhaseOpenCapture
        | WorkerPhaseOpenDocument
        | WorkerPhaseQueryPlan
        | WorkerPhaseQueryExecute
        | WorkerPhaseQueryEncode
        | WorkerPhaseQueryMetrics
        | WorkerQueueInterval => (Span, Essential, Realm::Worker, None, None),
        WorkerOpenSource | WorkerOpenCapture | WorkerOpenDocument | WorkerQueryExecute
        | WorkerQueryEncode | WorkerQueryMetrics => {
            (Span, Essential, Realm::Worker, Some(WorkerExecute), None)
        }
        FirstJobReading
        | TerminalObserved
        | EnvelopeParse
        | EnvelopeValidate
        | JsonDecode
        | PluginDecode
        | GridFirstVisible
        | ScrollGesture
        | Ack
        | CancelControl
        | CancelDrain
        | StatePublish
        | RenderCommit
        | FirstFrameOpportunity
        | RenderProbeExpired
        | FeedbackCommit
        | FirstFeedbackFrame
        | CancelFeedbackCommit
        | FirstCancelFeedbackFrame => (Span, Essential, Realm::Webview, None, None),
    };
    Some(PerformanceStageProfile {
        kind,
        class,
        realm,
        parent,
        counterpart,
        bytes: PerformanceCountClass::Structural,
        calls: if stage == QuerySpilledRows {
            PerformanceCountClass::Cardinality
        } else {
            PerformanceCountClass::Structural
        },
    })
}

/// Reject oversized strings before cloning them out of a deserializer's input.
fn bounded_string<'de, D: serde::Deserializer<'de>>(
    d: D,
    max: usize,
    hex: bool,
) -> Result<String, D::Error> {
    struct Bounded {
        max: usize,
        hex: bool,
    }
    impl Visitor<'_> for Bounded {
        type Value = String;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("bounded diagnostic identity")
        }
        fn visit_str<E: de::Error>(self, s: &str) -> Result<String, E> {
            let valid = !s.is_empty()
                && s.len() <= self.max
                && if self.hex {
                    s.len() == self.max
                        && s.bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                } else {
                    s.as_bytes()[0].is_ascii_alphabetic()
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
                };
            if valid {
                Ok(s.to_owned())
            } else {
                Err(E::custom("invalid diagnostic identity"))
            }
        }
    }
    d.deserialize_str(Bounded { max, hex })
}
fn realm_instance<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    bounded_string(d, 16, true)
}
fn token<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    bounded_string(d, 32, true)
}
fn label<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    bounded_string(d, 96, false)
}
fn optional_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    struct Optional;
    impl<'de> Visitor<'de> for Optional {
        type Value = Option<String>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("optional bounded identity")
        }
        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_some<D: serde::Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
            bounded_string(d, 96, false).map(Some)
        }
    }
    d.deserialize_option(Optional)
}
fn bounded_vec<'de, D, T, const N: usize>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Bounded<T, const N: usize>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const N: usize> Visitor<'de> for Bounded<T, N> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("bounded diagnostic list")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Vec<T>, A::Error> {
            let mut values = Vec::new();
            while let Some(value) = a.next_element()? {
                if values.len() == N {
                    return Err(de::Error::custom("diagnostic list too long"));
                }
                values.push(value);
            }
            Ok(values)
        }
    }
    d.deserialize_seq(Bounded::<T, N>(std::marker::PhantomData))
}
fn records<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Vec<PerformanceSegmentRecordV1>, D::Error> {
    bounded_vec::<D, _, 256>(d)
}
fn probes<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Vec<PerformanceClockProbeV1>, D::Error> {
    bounded_vec::<D, _, 8>(d)
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
pub enum PerformanceSegmentSchemaV1 {
    #[serde(rename = "prisena-performance-segment-v1")]
    V1,
}
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum PerformancePresentationV1 {
    Owner,
    Editor {
        #[serde(rename = "nativeLabel", deserialize_with = "label")]
        #[schemars(length(max = 96))]
        native_label: String,
    },
}
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceSegmentRecordV1 {
    pub operation: PluginPerformanceOperation,
    pub stage: Stage,
    #[schemars(range(min=-9000000000000.0,max=9000000000000.0))]
    pub end_offset_ms: f64,
    #[schemars(range(min = 0, max = 3600000))]
    pub duration_ms: f64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "optional_id"
    )]
    #[schemars(regex = "crate::host_api::PLUGIN_PERFORMANCE_ID_PATTERN")]
    pub provider_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "optional_id"
    )]
    #[schemars(regex = "crate::host_api::PLUGIN_PERFORMANCE_ID_PATTERN")]
    pub epoch_reference: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "optional_id"
    )]
    #[schemars(regex = "crate::host_api::PLUGIN_PERFORMANCE_ID_PATTERN")]
    pub attempt_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "optional_id"
    )]
    #[schemars(regex = "crate::host_api::PLUGIN_PERFORMANCE_ID_PATTERN")]
    pub job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = 1073741824))]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = 1000000))]
    pub calls: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<PluginPerformanceOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safe_code: Option<PluginPerformanceCode>,
}
impl PerformanceSegmentRecordV1 {
    pub fn valid(&self) -> bool {
        plugin_performance_stage_profile(self.stage).is_some_and(|p| p.realm == Realm::Webview)
            && self.end_offset_ms.is_finite()
            && self.end_offset_ms.abs() <= 9000000000000.0
            && self.duration_ms.is_finite()
            && (0.0..=3600000.0).contains(&self.duration_ms)
            && self.bytes.is_none_or(|n| n <= 1073741824)
            && self.calls.is_none_or(|n| n <= 1000000)
    }
}
/// Four timestamps, in their own monotonic realms. The Host ticket authenticates its pair.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceClockProbeV1 {
    pub ticket: u32,
    pub client_send_ms: f64,
    pub host_receive_us: u64,
    pub host_send_us: u64,
    pub client_receive_ms: f64,
}
#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceSegmentRequestV1 {
    pub schema_version: PerformanceSegmentSchemaV1,
    #[schemars(range(max = "MAX_CAPTURE_GENERATION"))]
    pub capture_generation: u64,
    #[serde(deserialize_with = "realm_instance")]
    #[schemars(regex = "REALM_PATTERN")]
    pub realm_instance: String,
    #[schemars(range(min = 1))]
    pub sequence: u32,
    pub presentation: PerformancePresentationV1,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<PerformanceWebviewEnvironmentV1>,
    #[serde(rename = "final")]
    pub final_segment: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub snapshot_sequence: Option<u32>,
    #[schemars(range(max = 1000000))]
    pub dropped: u32,
    /// Cumulative uninspected observer entries in this authenticated realm/generation.
    #[serde(default)]
    #[schemars(range(max = "MAX_EXPORT_COUNT"))]
    pub skipped_entries: u64,
    #[serde(default)]
    pub skipped_entries_saturated: bool,
    #[serde(default, deserialize_with = "probes")]
    #[schemars(length(max = 8))]
    pub clock_probes: Vec<PerformanceClockProbeV1>,
    #[serde(deserialize_with = "records")]
    #[schemars(length(max = 256))]
    pub records: Vec<PerformanceSegmentRecordV1>,
}
const REALM_PATTERN: &str = "^[0-9a-f]{16}$";
const TOKEN_PATTERN: &str = "^[0-9a-f]{32}$";
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceSegmentDispositionV1 {
    Accepted,
    Duplicate,
    RateLimited,
    Invalid,
    Closed,
    Inactive,
    OutOfScope,
}
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceSegmentReceiptV1 {
    pub disposition: PerformanceSegmentDispositionV1,
    pub accepted_records: u32,
    pub dropped_records: u32,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceCapturePhaseV1 {
    Off,
    Watching,
    Recording,
    Stopping,
}
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceCaptureStateView {
    pub state_sequence: u64,
    pub capture_generation: u64,
    pub phase: PerformanceCapturePhaseV1,
    pub stderr_mode: bool,
    pub recorded_here: bool,
    pub extend_until_jobs_settle: bool,
    pub recording_available: bool,
    pub watching_available: bool,
    pub frozen_records: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "TOKEN_PATTERN")]
    pub capture_token: Option<String>,
    /// Frozen fact, present exactly when this owner has a capture token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_reason: Option<PerformanceCaptureEndReasonV1>,
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum PerformanceCaptureControlRequestV1 {
    Record {
        #[serde(rename = "extendUntilJobsSettle")]
        extend_until_jobs_settle: bool,
    },
    Watch,
    Stop,
    SaveWatch {
        #[serde(rename = "captureGeneration")]
        capture_generation: u64,
    },
    Discard {
        #[serde(rename = "captureToken", deserialize_with = "token")]
        #[schemars(regex = "TOKEN_PATTERN")]
        capture_token: String,
    },
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceCaptureTokenRequestV1 {
    #[serde(deserialize_with = "token")]
    #[schemars(regex = "TOKEN_PATTERN")]
    pub capture_token: String,
}
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceClockProbeRequestV1 {
    pub capture_generation: u64,
    pub presentation: PerformancePresentationV1,
    #[serde(deserialize_with = "realm_instance")]
    #[schemars(regex = "REALM_PATTERN")]
    pub realm_instance: String,
}
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceClockProbeReplyV1 {
    pub capture_generation: u64,
    pub ticket: u32,
    pub host_receive_us: u64,
    pub host_send_us: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformancePlacementV1 {
    Placed,
    Unplaced,
    BeforeCapture,
    Unaligned,
}
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceCaptureRecordV1 {
    pub seq: u32,
    pub realm: Realm,
    pub operation: PluginPerformanceOperation,
    pub stage: Stage,
    pub kind: PerformanceKind,
    pub placement: PerformancePlacementV1,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_us: Option<i64>,
    pub dur_us: u64,
    pub clock: u16,
    pub window: u16,
    pub attempt: u32,
    pub job: u32,
    pub epoch: u16,
    pub provider: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<PluginPerformanceOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<PluginPerformanceCode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_EXPORT_COUNT"))]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_EXPORT_COUNT"))]
    pub calls: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = 64))]
    pub bytes_log2: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = 64))]
    pub calls_log2: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lane_partial: Option<bool>,
}
#[derive(Clone, Copy, Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceCoverageV1 {
    pub worker_tail_unavailable: u64,
    pub skipped_entries: u64,
    pub skipped_entries_saturated: bool,
    pub report_omitted_rows: u32,
    pub summary_omitted_rows: u32,
    pub rate_limited: u64,
    pub quota_exceeded: u64,
    pub invalid: u64,
    pub duplicate: u64,
    pub local_overflow: u64,
    pub after_cutoff: u64,
    pub other_owner_records: u64,
    pub identity_overflow: u64,
    pub missing_segments: u64,
    pub closed_realms: u64,
    pub missing_final: u64,
    pub projection_omitted: u64,
    pub export_omitted: u64,
    pub outside_window: u64,
    pub unaligned_window: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceReportVariantV1 {
    Ordinary,
    WithVaultWait,
}
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceReportRowV1 {
    pub realm: Realm,
    pub operation: PluginPerformanceOperation,
    pub stage: Stage,
    pub variant: PerformanceReportVariantV1,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<PluginPerformanceCode>,
    pub count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_EXPORT_COUNT"))]
    pub max_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = "MAX_EXPORT_COUNT"))]
    pub max_calls: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(max = 64))]
    pub max_calls_log2: Option<u8>,
    pub failed: u32,
    pub canceled: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub median_us: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p95_us: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_us: Option<u64>,
}
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceCapturePreviewV1 {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definitions: Option<Vec<PerformanceMetricDefinitionV1>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<Vec<crate::performance_capture_file::PerformanceUnavailableV1>>,
    pub record_count: u32,
    pub unplaced_count: u32,
    pub before_capture_count: u32,
    pub unaligned_count: u32,
    pub coverage: PerformanceCoverageV1,
    #[schemars(length(max = 512))]
    pub report: Vec<PerformanceReportRowV1>,
    #[schemars(length(max = 16384))]
    pub summary: String,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceExportOutcomeV1 {
    Saved,
    Canceled,
    Failed,
    Expired,
}

#[derive(Clone, Debug, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceCaptureFlushV1 {
    pub capture_generation: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub snapshot_sequence: Option<u32>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceSettingsV1 {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query_memory_limit_mib: Option<u64>,
    pub query_disk_spill: bool,
    pub query_target_partitions: u32,
    pub query_executor_threads: u32,
    pub query_batch_size: u32,
    pub session_retained_mib: u64,
    pub process_retained_mib: u64,
    pub process_sessions: u32,
    pub open_deadline_seconds: u64,
    pub evidence_window_rows: u32,
    pub open_concurrency: u64,
    pub query_concurrency: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query_memory_mib: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query_execution_units: Option<u64>,
    pub generate_concurrency: u64,
    pub live_read_concurrency: u64,
    pub queued_jobs: u64,
    pub queued_jobs_per_window: u64,
    pub queued_parameters_mib: u64,
    pub control_timeout_seconds: u64,
    pub transfer_timeout_seconds: u64,
    pub credential_wait_seconds: u64,
    pub cancel_drain_seconds: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query_execution_seconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generate_execution_seconds: Option<u64>,
    pub result_rows: u64,
    pub result_batch_summaries: u64,
    pub result_cell_characters: u64,
    pub result_payload_mib: u64,
    pub unclaimed_result_seconds: u64,
    pub unclaimed_results: u64,
    pub unclaimed_result_mib: u64,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceBuildProfileV1 {
    Debug,
    Release,
    Custom,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceAppVersionV1 {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: bool,
    pub build_metadata: bool,
}
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceCaptureEnvironmentV1 {
    pub app_version: PerformanceAppVersionV1,
    pub build_profile: PerformanceBuildProfileV1,
    pub debug_assertions: bool,
    pub os_version: PerformanceOsVersionV1,
    #[schemars(length(max = 32))]
    pub selected_plugins: Vec<PerformanceDeclaredPluginV1>,
    pub settings: PerformanceSettingsV1,
    pub device: PerformanceDeviceV1,
}
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceDeclaredPluginV1 {
    pub provider: u16,
    pub epochs: Vec<u16>,
    #[schemars(length(max = 64))]
    pub plugin_id: String,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceClockWindowV1 {
    pub clock: u16,
    pub window: u16,
    pub aligned: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uncertainty_us: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<PerformanceWebviewEnvironmentV1>,
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceOsVersionV1 {
    pub major: u16,
    pub minor: u16,
    pub patch: u16,
}

#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceCaptureModeV1 {
    Recording,
    Watching,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceCaptureEndReasonV1 {
    Manual,
    Deadline,
    JobsSettled,
    ExtensionLimit,
    WatchingSnapshot,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceCaptureFactsV1 {
    pub mode: PerformanceCaptureModeV1,
    pub end_reason: PerformanceCaptureEndReasonV1,
    pub duration_us: u64,
    pub extended: bool,
    pub eligible_jobs_started: u32,
    pub eligible_jobs_pending: u32,
}

pub struct PerformanceProviderIdentity {
    pub plugin_id: String,
    pub provider_id: String,
    pub epoch_reference: Option<String>,
}

/// Data cardinalities retain only their logarithmic bucket; transport/structure
/// counters remain exact. Zero has its own bucket.
pub fn performance_count(
    value: Option<u64>,
    class: PerformanceCountClass,
) -> (Option<u64>, Option<u8>) {
    match (value, class) {
        (None, _) => (None, None),
        (Some(n), PerformanceCountClass::Structural) => (Some(n), None),
        (Some(n), PerformanceCountClass::Cardinality) => {
            (None, Some(if n == 0 { 0 } else { n.ilog2() as u8 + 1 }))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_stage_has_a_closed_classification() {
        let schema = serde_json::to_value(schemars::schema_for!(Stage)).unwrap();
        for value in schema["enum"].as_array().unwrap() {
            let stage: Stage = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(
                plugin_performance_stage_profile(stage).is_some(),
                stage != Stage::Truncated
            );
        }
    }
    #[test]
    fn cardinalities_are_bucketed_but_structural_counts_stay_exact() {
        assert_eq!(
            performance_count(Some(37), PerformanceCountClass::Structural),
            (Some(37), None)
        );
        assert_eq!(
            performance_count(Some(37), PerformanceCountClass::Cardinality),
            (None, Some(6))
        );
        assert_eq!(
            performance_count(Some(0), PerformanceCountClass::Cardinality),
            (None, Some(0))
        );
    }
}

/// Start-of-capture native snapshot. No machine model/name or free system text.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceDeviceV1 {
    pub chip_family: PerformanceChipFamilyV1,
    pub cpu_architecture: PerformanceCpuArchitectureV1,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 1024))]
    pub processor_count: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 1024))]
    pub active_processor_count: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = "MAX_EXPORT_COUNT"))]
    pub physical_memory_bytes: Option<u64>,
    pub thermal_state: PerformanceThermalStateV1,
    pub low_power_mode: PerformanceLowPowerModeV1,
    pub power_source: PerformancePowerSourceV1,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceChipFamilyV1 {
    AppleSilicon,
    Intel,
    Unavailable,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceCpuArchitectureV1 {
    Arm64,
    X86_64,
    Unavailable,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceThermalStateV1 {
    Nominal,
    Fair,
    Serious,
    Critical,
    Unavailable,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceLowPowerModeV1 {
    Enabled,
    Disabled,
    Unavailable,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformancePowerSourceV1 {
    Ac,
    Battery,
    Unavailable,
}
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceMetricDefinitionV1 {
    EventTimingThreshold16MsQuantum8Ms,
    InputTimeStampToRegisteredHandler,
    MainThreadDelayLowerBound100MsHeartbeat,
    ReactActualAndBaseRenderElapsed,
    LogicalRetainedCountsNotPhysicalMemory,
    RealmLocalProjectionBoundaries,
    ObservedRefreshIntervalNotAdvertisedRate,
    NativeSharedMonotonicClockRoundTrip,
    WorkerBeginsAndEndsOrPartial,
    QueryAndCohortReservationPeakNotRss,
    ExactExecutedArcSpillRowsBucketed,
    QueueReasonsObservedSetNotAdditive,
    InterleavedReadDecodeAndTwoCallPlanSummaries,
    SkippedEventTimingEntriesNotRecords,
}
/// Correlation only, passed alongside the retained Editor projection; never source authority.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceEditorProjectionV1 {
    #[schemars(range(min = 1, max = "MAX_CAPTURE_GENERATION"))]
    pub capture_generation: u64,
    #[schemars(range(min = 1))]
    pub connection: u32,
    #[schemars(range(min = 1))]
    pub sequence: u32,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerformanceWebviewEnvironmentV1 {
    pub build: PerformanceFrontendBuildV1,
    pub event_timing: PerformanceFeatureAvailabilityV1,
    pub occlusion: PerformanceFeatureAvailabilityV1,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1000, max = 1000000))]
    pub refresh_interval_us: Option<u32>,
}
impl PerformanceWebviewEnvironmentV1 {
    pub fn valid(&self) -> bool {
        self.refresh_interval_us
            .is_none_or(|n| (1000..=1000000).contains(&n))
            && self.occlusion == PerformanceFeatureAvailabilityV1::Unavailable
            && matches!(
                self.build,
                PerformanceFrontendBuildV1::Normal | PerformanceFrontendBuildV1::Profiling
            )
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceFrontendBuildV1 {
    Normal,
    Profiling,
    Mixed,
    Unavailable,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PerformanceFeatureAvailabilityV1 {
    Available,
    Unavailable,
}
