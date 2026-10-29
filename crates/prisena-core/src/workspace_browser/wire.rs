//! Bounded projection protocol; proposed ADR-0235, complete design §§4, 6–9, 14.
//!
//! These are structural wire ceilings, NOT chosen BrowserPolicy values or D8
//! acceptance targets. Runtime policy must fit inside them and admit encoded
//! bytes before allocation/serialization. String lengths in JSON Schema count
//! characters; producers/consumers also check UTF-8 bytes. Opaque references
//! name native records within one owner/lease/query, never provider state.
//! Native obtains the owner AND document generation from the calling context.
//! Deserialization alone does not authorize a request or prove cross-fields.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const BROWSER_WIRE_VERSION: u32 = 1;
pub const MAX_BROWSER_REFERENCE_BYTES: usize = 128;
pub const MAX_BROWSER_RAW_NAME_BYTES: usize = 4_096;
pub const MAX_BROWSER_RAW_NAME_HEX_CHARS: usize = 2 * MAX_BROWSER_RAW_NAME_BYTES;
pub const MAX_BROWSER_DISPLAY_NAME_BYTES: usize = 16_384;
pub const MAX_BROWSER_TEXT_BYTES: usize = 4_096;
pub const MAX_BROWSER_EVENT_ROWS: usize = 500;
pub const MAX_BROWSER_SNAPSHOT_ROWS: usize = 20_000;
pub const MAX_BROWSER_PIN_INTENTS: usize = 500;
pub const MAX_BROWSER_CANDIDATES: usize = 64;
pub const MAX_BROWSER_EVENT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_BROWSER_SNAPSHOT_BYTES: usize = 64 * 1024 * 1024;
const REFERENCE_PATTERN: &str = "^[A-Za-z0-9_-]+$";
const HEX_PATTERN: &str = "^(?:[0-9a-f]{2})+$";

macro_rules! reference {
    ($name:ident) => {
        #[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        // schemars 0.8 ignores field validation on a transparent newtype.
        // Define its scalar schema explicitly so every use retains the bound.
        impl JsonSchema for $name {
            fn schema_name() -> String {
                stringify!($name).into()
            }

            fn json_schema(_: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
                use schemars::schema::{InstanceType, SchemaObject, StringValidation};
                SchemaObject {
                    instance_type: Some(InstanceType::String.into()),
                    string: Some(Box::new(StringValidation {
                        min_length: Some(1),
                        max_length: Some(MAX_BROWSER_REFERENCE_BYTES as u32),
                        pattern: Some(REFERENCE_PATTERN.into()),
                    })),
                    ..Default::default()
                }
                .into()
            }
        }
    };
}

reference!(BrowserRootId);
reference!(BrowserLeaseId);
reference!(BrowserDisplayId);
reference!(BrowserViewCursor);
reference!(BrowserProjectionAnchor);
reference!(BrowserSnapshotId);
reference!(BrowserResetId);

/// Only the exact retained window of this lease may interpret these values.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserViewRef {
    pub lease: BrowserLeaseId,
    pub epoch: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserFacet {
    /// A filesystem name position; Unknown → File never changes this facet.
    Name,
    Object,
    Prefix,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserEntryKind {
    Unknown,
    File,
    Directory,
    Prefix,
    Symlink,
    Unsupported,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserName {
    #[schemars(length(max = "MAX_BROWSER_DISPLAY_NAME_BYTES"))]
    pub display: String,
    /// Lowercase continuous hex of the complete raw name, including invalid
    /// UTF-8. Never a truncated/normalized lookup key or an authority token.
    #[schemars(length(min = 2, max = "MAX_BROWSER_RAW_NAME_HEX_CHARS"))]
    #[schemars(regex = "HEX_PATTERN")]
    pub raw_hex: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserKeyBoundary {
    pub name: BrowserName,
    /// Coverage of an object must not imply coverage of its same-name prefix.
    pub facet: BrowserFacet,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserComparator {
    JavaSignedBytes,
    Utf8UnsignedBytes,
    NoGlobalOrder,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserTimePrecision {
    Nanoseconds,
    Milliseconds,
    Seconds,
    Minutes,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserModifiedTime {
    pub unix_seconds: i64,
    #[schemars(range(max = 999_999_999))]
    pub nanoseconds: u32,
    pub precision: BrowserTimePrecision,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserRecognition {
    Unknown,
    Checking,
    NotTarget,
    Candidates {
        #[schemars(length(min = 1, max = "MAX_BROWSER_CANDIDATES"))]
        candidates: Vec<BrowserFormatCandidate>,
    },
    Unavailable {
        issue: BrowserIssue,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserFormatCandidate {
    #[schemars(length(min = 1, max = 128))]
    pub format_id: String,
    /// Recognition is a hint. This separate state never grants source access.
    pub callability: BrowserQualificationState,
}

/// Unknown fields are omitted, never synthesized as zero/empty validators.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserEntry {
    pub display_id: BrowserDisplayId,
    /// Native supplies an endpoint for ordered range selection. Absent on an
    /// unordered/unsupported source; the renderer never manufactures anchors.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection_anchor: Option<BrowserProjectionAnchor>,
    pub name: BrowserName,
    pub facet: BrowserFacet,
    pub kind: BrowserEntryKind,
    pub observation_generation: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory_binding_epoch: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified: Option<BrowserModifiedTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = "MAX_BROWSER_TEXT_BYTES"))]
    pub etag: Option<String>,
    pub recognition: BrowserRecognition,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserQualificationState {
    Supported,
    Unknown,
    Unsupported,
    NotQualified,
    Disallowed,
}

/// Four independent observations; one success cannot fill the other axes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserQualification {
    pub client: BrowserQualificationState,
    pub server: BrowserQualificationState,
    pub configuration: BrowserQualificationState,
    pub application: BrowserQualificationState,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserCompletenessBasis {
    Qualified {
        #[schemars(length(min = 1, max = "MAX_BROWSER_TEXT_BYTES"))]
        profile: String,
        scope: BrowserCoverageScope,
    },
    ServerReported,
    KnownTruncated,
    Unknown,
}

/// Coverage is relative to the lease's frozen directory/query. A key range
/// is evidence in source order, not a UI sort or an arbitrary new path.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserCoverageScope {
    RetainedWindow,
    QueriedDirectory,
    #[serde(rename_all = "camelCase")]
    KeyRange {
        comparator: BrowserComparator,
        #[serde(skip_serializing_if = "Option::is_none")]
        after: Option<BrowserKeyBoundary>,
        #[serde(skip_serializing_if = "Option::is_none")]
        through: Option<BrowserKeyBoundary>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserLimitReason {
    Entries,
    Bytes,
    Deadline,
    Requests,
    ResidentCapacity,
    PinCapacity,
    DirectoryCapacity,
    ProtocolInput,
    UnrepresentableEntries,
    ServerTruncation,
    ContinuationLost,
    Backpressure,
    Authorization,
    ResourceCapacity,
    QuarantineCapacity,
    RepeatedNoProgress,
    Cancelled,
    SourceFailure,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserTraversal {
    NotStarted,
    /// Ordinary incremental progress; the Pass is still running, not limited.
    InProgress,
    #[serde(rename_all = "camelCase")]
    Partial {
        reason: BrowserLimitReason,
        restart_required: bool,
    },
    Truncated {
        reason: BrowserLimitReason,
    },
    /// Completion describes a segmented traversal, never an atomic snapshot.
    CompletedTraversal {
        basis: BrowserCompletenessBasis,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserProgress {
    Available,
    #[serde(rename_all = "camelCase")]
    CoverageLimited {
        reason: BrowserLimitReason,
        policy_epoch: u64,
        capability_epoch: u64,
    },
    #[serde(rename_all = "camelCase")]
    ProgressLimited {
        reason: BrowserLimitReason,
        restart_required: bool,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserCoverage {
    pub scope: BrowserCoverageScope,
    pub traversal: BrowserTraversal,
    pub progress: BrowserProgress,
    pub observed_entries: u64,
    pub unrepresentable_entries: u64,
    pub client_skipped_entries: u64,
    /// None means the peer did not disclose a count, not that it skipped zero.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_skipped_entries: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserErrorCode {
    CredentialUnavailable,
    Unauthorized,
    Revoked,
    Expired,
    PermissionDenied,
    EndpointUnavailable,
    Throttled,
    OperationExpired,
    TrustChanged,
    Protocol,
    Limit,
    UnsupportedPath,
    NotFound,
    Cancelled,
    ContinuationInvalid,
    FeedGap,
    UnknownCause,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserRecovery {
    BoundedBackoff,
    AwaitCredentialAvailability,
    AuthenticationPaused,
    AwaitUserActivation,
    AwaitTrustRepair,
    BudgetedPermissionRecheck,
    RebuildPass,
    AwaitCapacityOrScopeChange,
    ExplicitRetry,
    Terminal,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserIssue {
    pub code: BrowserErrorCode,
    pub recovery: BrowserRecovery,
    /// Sanitized explanation; never a raw provider error, path or credential.
    #[schemars(length(min = 1, max = "MAX_BROWSER_TEXT_BYTES"))]
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserCalibration {
    pub scope: BrowserCoverageScope,
    pub started_at_unix_ms: i64,
    pub finished_at_unix_ms: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserFreshnessState {
    Unobserved,
    Observed,
    CatchingUp,
    Stale,
    Paused { issue: BrowserIssue },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserLeaseAcquisition {
    /// D2 undecided default; Status must disclose this mode.
    MountedRootGeneration,
    FreshPerOperation,
    NoCredential,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserCalibrationMode {
    /// D3 undecided default for HDFS.
    ExplicitAndManualOnly,
    BudgetedWhileActivated,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserFreshness {
    pub state: BrowserFreshnessState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_calibration: Option<BrowserCalibration>,
    pub lease_acquisition: BrowserLeaseAcquisition,
    pub calibration_mode: BrowserCalibrationMode,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserRebindingPhase {
    AwaitingActivation,
    Authorizing,
    DrainingPrevious,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserRootState {
    NotActivated,
    Activating,
    Active,
    Rebinding { phase: BrowserRebindingPhase },
    Paused { issue: BrowserIssue },
    Stopping,
    Released,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserProjectionMode {
    ResidentWindow,
    /// Shape reserved only; D9 must separately adopt an index implementation.
    QuotaIndex,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserRelocation {
    RetainedOnly,
    SourceKeySeek,
    RestartTraversal,
    IndexedWindow,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserNavigation {
    pub mode: BrowserProjectionMode,
    pub relocation: BrowserRelocation,
    pub comparator: BrowserComparator,
    pub capability_epoch: u64,
    pub qualification: BrowserQualification,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<BrowserViewCursor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<BrowserProjectionAnchor>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserDirectoryRef {
    Root,
    /// Only with observe.existing: use that lease's already retained directory
    /// binding. Updating child interest must not depend on a live parent view.
    /// Native validates the existing owner/epoch/root; this does not copy or
    /// retarget a lease. Create a new observation to target another directory.
    ExistingObservation,
    #[serde(rename_all = "camelCase")]
    Entry {
        /// Parent view that retained this entry; not a transferable grant.
        view: BrowserViewRef,
        display_id: BrowserDisplayId,
        directory_binding_epoch: u64,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserInterest {
    ForegroundDirect,
    VisibleDirectory,
    ExpandedDirectory,
    BackgroundCalibration,
    BackgroundRecognition,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserFreshnessDemand {
    CachedAllowed,
    Reconcile,
    ExplicitRetry,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserActivationIntent {
    /// Rendering/restoring interest never activates a NotActivated or
    /// Rebinding(AwaitingActivation) Root or acquires credentials for either.
    /// An already activated Root stays active; later finite work follows its
    /// existing calibration/acquisition policy, including after document reload.
    PreserveActivation,
    /// An explicit browsing gesture; native still checks Root authority/trust.
    ActivateForBrowsing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserSort {
    SourceOrder,
    NameWithinRetainedWindow,
    NameWithinQualifiedIndex,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserQuery {
    pub sort: BrowserSort,
    /// A projection filter, never a provider query or a locator.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = "MAX_BROWSER_TEXT_BYTES"))]
    pub name_filter: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserRangeSelection {
    #[serde(rename_all = "camelCase")]
    OrderedKeys {
        view_epoch: u64,
        anchor: BrowserProjectionAnchor,
        focus: BrowserProjectionAnchor,
    },
    #[serde(rename_all = "camelCase")]
    ResidentRows {
        view_epoch: u64,
        first: BrowserDisplayId,
        last: BrowserDisplayId,
    },
}

/// Range selection does not pin every covered row. Pins must be resident or
/// already retained, and additions fail explicitly at the configured limit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserPins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<BrowserDisplayId>,
    #[schemars(length(max = "MAX_BROWSER_PIN_INTENTS"))]
    pub selected: Vec<BrowserDisplayId>,
    #[schemars(length(max = "MAX_BROWSER_PIN_INTENTS"))]
    pub expanded: Vec<BrowserDisplayId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<BrowserRangeSelection>,
}

/// Consumed by the separate source-admission path in WP7/WP-H3. This is an
/// intention, never a grant. SameObservedObject must refuse unprovable ABA.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserOpenSelection {
    #[serde(rename_all = "camelCase")]
    CurrentNameBinding {
        view: BrowserViewRef,
        display_id: BrowserDisplayId,
    },
    #[serde(rename_all = "camelCase")]
    SameObservedObject {
        view: BrowserViewRef,
        display_id: BrowserDisplayId,
        observation_generation: u64,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserObserveRequest {
    #[schemars(range(min = 1))]
    pub request_sequence: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing: Option<BrowserViewRef>,
    pub root: BrowserRootId,
    pub directory: BrowserDirectoryRef,
    pub interest: BrowserInterest,
    pub activation: BrowserActivationIntent,
    pub query: BrowserQuery,
    pub freshness: BrowserFreshnessDemand,
    #[schemars(range(min = 1, max = "MAX_BROWSER_EVENT_ROWS"))]
    pub window_rows: u32,
    /// Empty for a new observation. For an update, IDs and anchors resolve
    /// only within existing's current view; range.viewEpoch must match it.
    pub pins: BrowserPins,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserAdvanceIntent {
    Next {
        cursor: BrowserViewCursor,
    },
    #[serde(rename_all = "camelCase")]
    AtAnchor {
        view_epoch: u64,
        anchor: BrowserProjectionAnchor,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserAdvanceRequest {
    #[schemars(range(min = 1))]
    pub request_sequence: u64,
    pub view: BrowserViewRef,
    pub intent: BrowserAdvanceIntent,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserReleaseRequest {
    #[schemars(range(min = 1))]
    pub request_sequence: u64,
    pub view: BrowserViewRef,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserAckRequest {
    #[schemars(range(min = 1))]
    pub request_sequence: u64,
    pub view: BrowserViewRef,
    pub sequence: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserResetReason {
    SequenceGap,
    SnapshotAborted,
    SlowConsumer,
    DeliveryReconnect,
    InvalidProjection,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserResetRequest {
    #[schemars(range(min = 1))]
    pub request_sequence: u64,
    pub view: BrowserViewRef,
    pub last_applied_sequence: u64,
    pub reason: BrowserResetReason,
    /// Echo a native ResetRequired latch when one was delivered; a gap can
    /// also initiate reset. Reset replaces a window, not the EnumerationPass.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset_id: Option<BrowserResetId>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserCommandRefusal {
    RetryWindowExpired,
    OwnerEpochGone,
    PayloadConflict,
    #[serde(rename_all = "camelCase")]
    SequenceOutOfOrder {
        expected_sequence: u64,
    },
    UnknownLease,
    ExpiredLease,
    WrongOwner,
    StaleViewEpoch,
    StaleDirectoryBinding,
    InvalidCursor,
    AnchorEvicted {
        relocation: BrowserRelocation,
    },
    AckBeyondLastSent,
    SnapshotIncomplete,
    InvalidPatchBase,
    InvalidReset,
    PinLimit,
    UnsupportedProjection,
    InvalidRequest,
    Unavailable {
        issue: BrowserIssue,
    },
}

/// All control commands use the same finite replay window and immediate
/// receipt. Acceptance queues work; it does not claim that I/O has finished.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserCommandReceipt {
    pub request_sequence: u64,
    pub outcome: BrowserReceiptOutcome,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserReceiptOutcome {
    Observed { view: BrowserViewRef },
    Advanced { view: BrowserViewRef },
    Released,
    Acknowledged { view: BrowserViewRef, sequence: u64 },
    ResetAccepted { view: BrowserViewRef },
    Refused { refusal: BrowserCommandRefusal },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserRemovalReason {
    AbsentInAuthorizedView,
    NotObservedInQualifiedRange,
    ServerReportedWithdrawal,
    Filtered,
    WindowEvicted,
    DirectoryRebound,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserRemoval {
    pub display_id: BrowserDisplayId,
    pub reason: BrowserRemovalReason,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserViewStatus {
    pub root: BrowserRootState,
    pub coverage: BrowserCoverage,
    pub freshness: BrowserFreshness,
    pub navigation: BrowserNavigation,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserSnapshotWindow {
    #[schemars(length(max = "MAX_BROWSER_EVENT_ROWS"))]
    pub entries: Vec<BrowserEntry>,
    pub status: BrowserViewStatus,
}

/// Segmented snapshots are one transaction: ordered chunks, exact declared
/// totals, one End. Until End validates, keep the old view marked stale.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserSnapshot {
    Complete {
        window: BrowserSnapshotWindow,
    },
    #[serde(rename_all = "camelCase")]
    Begin {
        snapshot_id: BrowserSnapshotId,
        #[schemars(range(max = "MAX_BROWSER_SNAPSHOT_ROWS"))]
        total_rows: u32,
        #[schemars(range(max = "MAX_BROWSER_SNAPSHOT_BYTES"))]
        /// Sum of UTF-8 encoded Chunk event envelopes, excluding Begin/End.
        /// The receiver checks the exact total alongside rows/chunk ordinals.
        total_encoded_bytes: u64,
        #[schemars(range(min = 1, max = "MAX_BROWSER_SNAPSHOT_ROWS"))]
        chunks: u32,
        status: BrowserViewStatus,
    },
    #[serde(rename_all = "camelCase")]
    Chunk {
        snapshot_id: BrowserSnapshotId,
        ordinal: u32,
        #[schemars(length(max = "MAX_BROWSER_EVENT_ROWS"))]
        entries: Vec<BrowserEntry>,
    },
    #[serde(rename_all = "camelCase")]
    End {
        snapshot_id: BrowserSnapshotId,
    },
    #[serde(rename_all = "camelCase")]
    Aborted {
        snapshot_id: BrowserSnapshotId,
        reason: BrowserResetReason,
    },
}

/// `order` is the COMPLETE bounded target window order after removals/upserts,
/// not an append-only history. IDs are unique and exactly match retained rows.
/// `base_sequence` is the precise last-applied event (including Status).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserPatch {
    pub base_sequence: u64,
    #[schemars(length(max = "MAX_BROWSER_EVENT_ROWS"))]
    pub upserts: Vec<BrowserEntry>,
    #[schemars(length(max = "MAX_BROWSER_EVENT_ROWS"))]
    pub removals: Vec<BrowserRemoval>,
    #[schemars(length(max = "MAX_BROWSER_SNAPSHOT_ROWS"))]
    pub order: Vec<BrowserDisplayId>,
    pub status: BrowserViewStatus,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserResetRequired {
    pub reset_id: BrowserResetId,
    pub reason: BrowserResetReason,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserEventBody {
    Snapshot { snapshot: BrowserSnapshot },
    Patch { patch: BrowserPatch },
    Status { status: BrowserViewStatus },
    ResetRequired { reset: BrowserResetRequired },
}

/// Every event, including every snapshot segment, has this same envelope.
/// Sequence is monotonic within the epoch, starts at 1, and never wraps.
/// A reset starts a fresh epoch. No protocol checkpoints travel here.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserEvent {
    pub lease: BrowserLeaseId,
    pub epoch: u64,
    #[schemars(range(min = 1))]
    pub sequence: u64,
    pub body: BrowserEventBody,
}
