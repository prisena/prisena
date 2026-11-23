//! Bounded projection protocol; accepted ADR-0235, complete design §§4, 6–9, 14.
//!
//! These are structural wire ceilings, NOT chosen BrowserPolicy values or D8
//! acceptance targets. Runtime policy must fit inside them and admit encoded
//! bytes before allocation/serialization. String lengths in JSON Schema count
//! characters; producers/consumers also check UTF-8 bytes. Opaque references
//! name native records within one owner/lease/query, never provider state.
//! Native obtains the owner AND document generation from the calling context.
//! Deserialization alone does not authorize a request or prove cross-fields.
//! Generated validators cover OUTPUT roots only. Native calls each input
//! root's `validate` before accepting it, then checks live authority/correlation.
//! The receiving facade must bound encoded input before serde allocation.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const BROWSER_WIRE_VERSION: u32 = 2;
pub const MAX_BROWSER_SEQUENCE: u64 = (1 << 53) - 1;
pub const MAX_BROWSER_REFERENCE_BYTES: usize = 128;
pub const MAX_BROWSER_RAW_NAME_BYTES: usize = 4_096;
pub const MAX_BROWSER_RAW_NAME_HEX_CHARS: usize = 2 * MAX_BROWSER_RAW_NAME_BYTES;
pub const MAX_BROWSER_DISPLAY_NAME_BYTES: usize = 16_384;
pub const MAX_BROWSER_TEXT_BYTES: usize = 4_096;
pub const MAX_BROWSER_EVENT_ROWS: usize = 500;
pub const MAX_BROWSER_SNAPSHOT_ROWS: usize = 20_000;
pub const MAX_BROWSER_PIN_INTENTS: usize = 500;
pub const MAX_BROWSER_CANDIDATES: usize = 64;
pub const MAX_BROWSER_FORMAT_ID_BYTES: usize = 128;
pub const MAX_BROWSER_EVENT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_BROWSER_SNAPSHOT_BYTES: usize = 64 * 1024 * 1024;
// JSON Schema uses ECMAScript regexes without multiline mode: $ already
// anchors the input end. Keep the redundant assertion explicit; it is not a
// workaround for trailing-newline matching in this mode.
pub const REFERENCE_PATTERN: &str = r"^[A-Za-z0-9_-]+$(?![\s\S])";
const HEX_PATTERN: &str = r"^(?:[0-9a-f]{2})+$(?![\s\S])";

macro_rules! reference {
    ($name:ident) => {
        #[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            pub fn validate(&self) -> Result<(), BrowserCommandRefusal> {
                if self.0.is_empty()
                    || self.0.len() > MAX_BROWSER_REFERENCE_BYTES
                    || !self
                        .0
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                {
                    Err(BrowserCommandRefusal::InvalidRequest)
                } else {
                    Ok(())
                }
            }
        }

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
    #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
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
    HdfsErasureCoded,
    HdfsEncryptionZone,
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
    #[schemars(length(min = 1, max = "MAX_BROWSER_FORMAT_ID_BYTES"))]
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
    #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
    pub observation_generation: u64,
    /// Some only when native has retained a navigable child-directory binding.
    /// None is unresolved/non-navigable; it is not a zero or a parent epoch.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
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

/// Bounded user-facing causes. Protocol replies/details stay native; the UI
/// renders only its storageBrowser i18n catalog for these values.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserQualificationReason {
    MachineListingUnavailable,
    DirectoryBucketNotQualified,
    RsaHostKeyNotQualified,
    CompatibleEndpointConsistencyUnknown,
    TlsListingNotQualified,
    LocalNetworkVolumePolling,
    LocalWatchUnavailablePolling,
}

/// Four independent observations; one success cannot fill the other axes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserQualification {
    pub client: BrowserQualificationState,
    pub server: BrowserQualificationState,
    pub configuration: BrowserQualificationState,
    pub application: BrowserQualificationState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<BrowserQualificationReason>,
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
    /// New credential acquisition is unavailable/locked; await availability.
    CredentialUnavailable,
    /// Authentication rejected (including KDC preauth/key version/principal);
    /// pause authentication, with no automatic retry.
    Unauthorized,
    /// Original Binding explicitly revoked; await authorized user activation.
    Revoked,
    /// Generation expired; await a separately authorized fresh operation.
    Expired,
    /// Authenticated scope access denied; only budgeted permission rechecks.
    PermissionDenied,
    /// Connection, individual request or KDC exchange timeout/unavailability;
    /// bounded backoff subject to the operation wall deadline and source policy.
    EndpointUnavailable,
    /// Peer throttling; bounded backoff within the original operation budget.
    Throttled,
    /// ONLY the finite operation's wall deadline exhausted; explicit retry as
    /// a new operation. WP5/WP7 must remap the old remote_discovery.rs encoding:
    /// an individual request/KDC timeout is EndpointUnavailable, not this code.
    OperationExpired,
    /// Host key/certificate/trust changed or rejected; await explicit repair.
    TrustChanged,
    /// Malformed/incoherent protocol; explicit retry, never a network loop.
    Protocol,
    /// Finite capacity/work bound reached; await capacity or scope change.
    Limit,
    /// Path/profile cannot be safely represented or admitted; terminal refusal.
    UnsupportedPath,
    HdfsErasureCoded,
    HdfsEncryptionZone,
    /// Confirmed absence at the observed scope; terminal for this operation.
    NotFound,
    /// Explicit stop/owner release; terminal, with actual cleanup still owed.
    Cancelled,
    /// Native enumeration continuation invalid; rebuild under source policy.
    ContinuationInvalid,
    /// Hint/checkpoint continuity lost; rebuild the affected observation.
    FeedGap,
    /// Ambiguous peer refusal, not proven absence; budgeted recheck only.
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qualification_reason: Option<BrowserQualificationReason>,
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
    /// Transitional S3 behavior until WP9 enables D2; Status discloses it.
    MountedRootGeneration,
    /// D2 selects fresh acquisition for each finite S3 operation; HDFS also
    /// requires fresh original-Binding NN credentials for every Slice.
    FreshPerOperation,
    NoCredential,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserCalibrationMode {
    /// HDFS stays here until WP-H2 passes native acceptance and owner values
    /// exist for the per-Binding KDC budget and calibration cadence.
    ExplicitAndManualOnly,
    /// D3's selected HDFS behavior, gated by those implementation/acceptance steps.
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
    /// How to relocate AFTER an anchor is reclaimed. AtAnchor then returns
    /// AnchorEvicted { relocation }; it never silently substitutes a window.
    pub relocation: BrowserRelocation,
    pub comparator: BrowserComparator,
    pub capability_epoch: u64,
    pub qualification: BrowserQualification,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<BrowserViewCursor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// An earlier window reachable NOW (resident or retrievable), including
    /// retainedOnly. This is independent of relocation after its eviction.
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
        /// Echo the Entry's optional child binding. None remains expressible
        /// but validation refuses navigation; native never invents a binding.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
        directory_binding_epoch: Option<u64>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BrowserInterest {
    /// The only explicit operation. WP7 derives it from a native gesture
    /// command, never from restored/rendered WebView interest, and rate-limits it.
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
        #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
        view_epoch: u64,
        anchor: BrowserProjectionAnchor,
        focus: BrowserProjectionAnchor,
    },
    #[serde(rename_all = "camelCase")]
    ResidentRows {
        #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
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
        #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
        observation_generation: u64,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserObserveRequest {
    #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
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
        #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
        view_epoch: u64,
        anchor: BrowserProjectionAnchor,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserAdvanceRequest {
    #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
    pub request_sequence: u64,
    pub view: BrowserViewRef,
    pub intent: BrowserAdvanceIntent,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserReleaseRequest {
    #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
    pub request_sequence: u64,
    pub view: BrowserViewRef,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserAckRequest {
    #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
    pub request_sequence: u64,
    pub view: BrowserViewRef,
    #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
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
    #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
    pub request_sequence: u64,
    pub view: BrowserViewRef,
    /// Diagnostic only, checked <= last_sent; never an ACK or a patch base.
    /// Last actually applied event/view in this epoch, otherwise zero.
    #[schemars(range(max = "MAX_BROWSER_SEQUENCE"))]
    pub last_applied_sequence: u64,
    pub reason: BrowserResetReason,
    /// Echo a native ResetRequired latch when one was delivered; a gap can
    /// also initiate reset. SnapshotAborted/SequenceGap without an id satisfy
    /// the same lease/epoch latch. Reset replaces a window, not the Pass, and
    /// starts a new epoch with Complete/Begin, never Status or Patch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset_id: Option<BrowserResetId>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserCommandRefusal {
    RetryWindowExpired,
    SequenceExhausted,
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
/// SequenceExhausted has NO numeric echo: an unsafe request sequence cannot
/// enter an output bounded to JavaScript's safe integers. The frontend resolves
/// it through the invoking command's local promise/correlation, without moving
/// its acknowledged sequence. Native rejects it before the replay ledger or
/// high-water mark changes. Do not round, clamp or stringify the unsafe value.
/// Delivered as the command return value, never on the event Channel. WP7
/// must deliver it before the first event for that lease.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BrowserCommandReceipt {
    #[serde(rename_all = "camelCase")]
    Sequenced {
        // Zero can echo an invalid zero input; accepted commands still start at 1.
        #[schemars(range(max = "MAX_BROWSER_SEQUENCE"))]
        request_sequence: u64,
        outcome: BrowserReceiptOutcome,
    },
    SequenceExhausted {},
}

impl BrowserCommandReceipt {
    /// Build the wire-safe response after native validation/admission. The
    /// sequence-exhaustion refusal is always unsequenced, even if supplied by
    /// an internal ledger fence rather than the input's numeric bound check.
    pub fn for_request(request_sequence: u64, outcome: BrowserReceiptOutcome) -> Self {
        if request_sequence > MAX_BROWSER_SEQUENCE
            || matches!(
                outcome,
                BrowserReceiptOutcome::Refused {
                    refusal: BrowserCommandRefusal::SequenceExhausted
                }
            )
        {
            Self::SequenceExhausted {}
        } else {
            Self::Sequenced {
                request_sequence,
                outcome,
            }
        }
    }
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

/// Positive, passive layout information from one directory's own observation
/// lease (ADR-0244, CR-5). This is not Entry Recognition, an Open input or a
/// source grant. Native supplies callability; the renderer must not infer it.
/// Formats are strictly increasing by their format id's UTF-8 bytes. Absent
/// hints, rather than an empty list, express that no positive hint is held.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserLayoutHint {
    #[schemars(length(min = 1, max = "MAX_BROWSER_CANDIDATES"))]
    formats: Vec<BrowserFormatCandidate>,
}

impl BrowserLayoutHint {
    /// Native producers use this constructor after the original observation
    /// reservation has admitted the evidence and its publication storage.
    /// Invalid input is refused, never sorted, deduplicated or truncated.
    pub fn try_new(formats: Vec<BrowserFormatCandidate>) -> Result<Self, BrowserCommandRefusal> {
        let hint = Self { formats };
        hint.validate()?;
        Ok(hint)
    }

    pub fn formats(&self) -> &[BrowserFormatCandidate] {
        &self.formats
    }

    /// Native accounting accessor (CR-5 supplement): retained allocation,
    /// including spare capacity, never just the encoded length.
    pub fn retained_bytes(&self) -> usize {
        self.formats
            .capacity()
            .saturating_mul(std::mem::size_of::<BrowserFormatCandidate>())
            .saturating_add(self.formats.iter().fold(0usize, |sum, format| {
                sum.saturating_add(format.format_id.capacity())
            }))
    }

    /// Shape only; deserialization does not establish observation provenance.
    pub fn validate(&self) -> Result<(), BrowserCommandRefusal> {
        if !(1..=MAX_BROWSER_CANDIDATES).contains(&self.formats.len())
            || self.formats.iter().any(|candidate| {
                candidate.format_id.is_empty()
                    || candidate.format_id.len() > MAX_BROWSER_FORMAT_ID_BYTES
            })
            || self
                .formats
                .windows(2)
                .any(|pair| pair[0].format_id >= pair[1].format_id)
        {
            return Err(BrowserCommandRefusal::InvalidRequest);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserViewStatus {
    pub root: BrowserRootState,
    pub coverage: BrowserCoverage,
    pub freshness: BrowserFreshness,
    pub navigation: BrowserNavigation,
    /// Travels with the same committed view as all other status facts. None
    /// makes no negative statement, even for a complete listing. CR-5 adds
    /// only the wire shape; existing producers keep this absent until WP14-2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout_hint: Option<BrowserLayoutHint>,
}

/// Identity of committed projection content, distinct from the event stream's
/// last sequence (which also includes Status and uncommitted snapshot chunks).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserViewVersion {
    #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
    pub epoch: u64,
    #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
    pub sequence: u64,
}

/// A standalone Status describes exactly the committed content named here.
/// During a segmented snapshot it may update only the old retained view, even
/// if a reset has begun a new event epoch. It cannot mutate staged snapshot
/// status. None is allowed only before any view has committed. End atomically
/// replaces content and status; later Status must name End (or a later Patch)
/// and have a later event sequence. A delayed old-view Status is refused.
/// No committed view means no ACK boundary; first snapshot never waits for it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserStatus {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub committed_view: Option<BrowserViewVersion>,
    pub state: BrowserViewStatus,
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
        /// Sum of compact serde_json UTF-8 Chunk event envelopes, excluding Begin/End.
        /// WP7 Channel delivery must use that same encoding.
        /// The receiver checks the exact total alongside rows/chunk ordinals.
        total_encoded_bytes: u64,
        #[schemars(range(min = 1, max = "MAX_BROWSER_SNAPSHOT_ROWS"))]
        chunks: u32,
        status: BrowserViewStatus,
    },
    #[serde(rename_all = "camelCase")]
    Chunk {
        snapshot_id: BrowserSnapshotId,
        /// Continuous ordinals 0..chunks-1, each delivered exactly once.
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
    Status { status: BrowserStatus },
    ResetRequired { reset: BrowserResetRequired },
}

/// Every event, including every snapshot segment, has this same envelope.
/// Sequence is monotonic within the epoch, starts at 1, and never wraps.
/// A reset starts a fresh epoch with Complete/Begin, including observe updates.
/// No protocol checkpoints travel here.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BrowserEvent {
    pub lease: BrowserLeaseId,
    #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
    pub epoch: u64,
    #[schemars(range(min = 1, max = "MAX_BROWSER_SEQUENCE"))]
    pub sequence: u64,
    pub body: BrowserEventBody,
}

fn validate_integer(value: u64, allow_zero: bool) -> Result<(), BrowserCommandRefusal> {
    if value > MAX_BROWSER_SEQUENCE || (!allow_zero && value == 0) {
        Err(BrowserCommandRefusal::InvalidRequest)
    } else {
        Ok(())
    }
}

fn validate_request_sequence(value: u64) -> Result<(), BrowserCommandRefusal> {
    if value > MAX_BROWSER_SEQUENCE {
        Err(BrowserCommandRefusal::SequenceExhausted)
    } else {
        validate_integer(value, false)
    }
}

impl BrowserViewRef {
    pub fn validate(&self) -> Result<(), BrowserCommandRefusal> {
        self.lease.validate()?;
        validate_integer(self.epoch, false)
    }
}

impl BrowserDirectoryRef {
    fn validate(&self) -> Result<(), BrowserCommandRefusal> {
        if let Self::Entry {
            view,
            display_id,
            directory_binding_epoch,
        } = self
        {
            view.validate()?;
            display_id.validate()?;
            // Absent in the Entry and request alike means not yet navigable.
            // Never replace missing evidence with an implicit current binding.
            let epoch =
                directory_binding_epoch.ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
            validate_integer(epoch, false)?;
        }
        Ok(())
    }
}

impl BrowserPins {
    fn validate(&self) -> Result<(), BrowserCommandRefusal> {
        if self.selected.len() > MAX_BROWSER_PIN_INTENTS
            || self.expanded.len() > MAX_BROWSER_PIN_INTENTS
        {
            return Err(BrowserCommandRefusal::PinLimit);
        }
        if let Some(focus) = &self.focus {
            focus.validate()?;
        }
        for id in self.selected.iter().chain(&self.expanded) {
            id.validate()?;
        }
        match &self.range {
            Some(BrowserRangeSelection::OrderedKeys {
                view_epoch,
                anchor,
                focus,
            }) => {
                validate_integer(*view_epoch, false)?;
                anchor.validate()?;
                focus.validate()?;
            }
            Some(BrowserRangeSelection::ResidentRows {
                view_epoch,
                first,
                last,
            }) => {
                validate_integer(*view_epoch, false)?;
                first.validate()?;
                last.validate()?;
            }
            None => {}
        }
        Ok(())
    }
}

impl BrowserObserveRequest {
    /// Bounded input and shape only; accepting a lease still needs the native
    /// owner/document, Root, binding, query, resource and live-reference gates.
    pub fn validate(&self) -> Result<(), BrowserCommandRefusal> {
        validate_request_sequence(self.request_sequence)?;
        self.root.validate()?;
        self.directory.validate()?;
        self.pins.validate()?;
        if !(1..=MAX_BROWSER_EVENT_ROWS).contains(&(self.window_rows as usize))
            || self
                .query
                .name_filter
                .as_ref()
                .is_some_and(|text| text.len() > MAX_BROWSER_TEXT_BYTES)
        {
            return Err(BrowserCommandRefusal::InvalidRequest);
        }
        let pins = &self.pins;
        match (&self.existing, &self.directory) {
            (None, BrowserDirectoryRef::ExistingObservation) => {
                Err(BrowserCommandRefusal::InvalidRequest)
            }
            (None, _)
                if pins.focus.is_some()
                    || !pins.selected.is_empty()
                    || !pins.expanded.is_empty()
                    || pins.range.is_some() =>
            {
                Err(BrowserCommandRefusal::InvalidRequest)
            }
            (None, _) => Ok(()),
            (Some(view), BrowserDirectoryRef::ExistingObservation) => {
                view.validate()?;
                let range_epoch = match &pins.range {
                    Some(
                        BrowserRangeSelection::OrderedKeys { view_epoch, .. }
                        | BrowserRangeSelection::ResidentRows { view_epoch, .. },
                    ) => Some(*view_epoch),
                    None => None,
                };
                if range_epoch.is_some_and(|epoch| epoch != view.epoch) {
                    Err(BrowserCommandRefusal::StaleViewEpoch)
                } else {
                    Ok(())
                }
            }
            (Some(_), _) => Err(BrowserCommandRefusal::InvalidRequest),
        }
    }
}

impl BrowserAdvanceRequest {
    pub fn validate(&self) -> Result<(), BrowserCommandRefusal> {
        validate_request_sequence(self.request_sequence)?;
        self.view.validate()?;
        match &self.intent {
            BrowserAdvanceIntent::Next { cursor } => cursor.validate(),
            BrowserAdvanceIntent::AtAnchor { view_epoch, anchor } => {
                validate_integer(*view_epoch, false)?;
                anchor.validate()?;
                if *view_epoch != self.view.epoch {
                    Err(BrowserCommandRefusal::StaleViewEpoch)
                } else {
                    Ok(())
                }
            }
        }
    }
}

impl BrowserReleaseRequest {
    pub fn validate(&self) -> Result<(), BrowserCommandRefusal> {
        validate_request_sequence(self.request_sequence)?;
        self.view.validate()
    }
}

impl BrowserAckRequest {
    pub fn validate(&self) -> Result<(), BrowserCommandRefusal> {
        validate_request_sequence(self.request_sequence)?;
        self.view.validate()?;
        validate_integer(self.sequence, false)
    }
}

impl BrowserResetRequest {
    pub fn validate(&self) -> Result<(), BrowserCommandRefusal> {
        validate_request_sequence(self.request_sequence)?;
        self.view.validate()?;
        validate_integer(self.last_applied_sequence, true)?;
        if let Some(reset_id) = &self.reset_id {
            reset_id.validate()?;
        }
        Ok(())
    }
}

impl BrowserOpenSelection {
    pub fn validate(&self) -> Result<(), BrowserCommandRefusal> {
        let (view, display_id) = match self {
            Self::CurrentNameBinding { view, display_id } => (view, display_id),
            Self::SameObservedObject {
                view,
                display_id,
                observation_generation,
            } => {
                validate_integer(*observation_generation, false)?;
                (view, display_id)
            }
        };
        view.validate()?;
        display_id.validate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout_candidate(format_id: impl Into<String>) -> BrowserFormatCandidate {
        BrowserFormatCandidate {
            format_id: format_id.into(),
            callability: BrowserQualificationState::Unsupported,
        }
    }

    #[test]
    fn layout_hint_constructor_bounds_and_preserves_native_facts() {
        let formats = (0..MAX_BROWSER_CANDIDATES)
            .map(|i| layout_candidate(format!("format-{i:02}")))
            .collect::<Vec<_>>();
        let hint = BrowserLayoutHint::try_new(formats.clone()).unwrap();
        assert_eq!(hint.formats(), formats);
        assert_eq!(hint.validate(), Ok(()));
        let encoded = serde_json::to_value(&hint).unwrap();
        assert_eq!(encoded["formats"][0]["callability"], "unsupported");
        assert_eq!(
            serde_json::from_value::<BrowserLayoutHint>(encoded).unwrap(),
            hint
        );
        assert!(BrowserLayoutHint::try_new(vec![]).is_err());
        let too_many = (0..=MAX_BROWSER_CANDIDATES)
            .map(|i| layout_candidate(format!("format-{i:02}")))
            .collect();
        assert!(BrowserLayoutHint::try_new(too_many).is_err());
    }

    #[test]
    fn layout_hint_constructor_refuses_duplicates_and_unsorted_ids() {
        for ids in [["delta", "delta"], ["iceberg", "delta"]] {
            assert!(
                BrowserLayoutHint::try_new(ids.into_iter().map(layout_candidate).collect())
                    .is_err()
            );
        }
        // Different callability never makes duplicate format ids distinct.
        let mut duplicate = layout_candidate("delta");
        duplicate.callability = BrowserQualificationState::Supported;
        assert!(BrowserLayoutHint::try_new(vec![layout_candidate("delta"), duplicate]).is_err());
        // UTF-8 ordering differs from UTF-16 ordering at this boundary.
        assert!(
            BrowserLayoutHint::try_new(vec![
                layout_candidate("\u{e000}"),
                layout_candidate("\u{10000}")
            ])
            .is_ok()
        );
    }

    #[test]
    fn layout_hint_format_ids_obey_utf8_byte_bounds() {
        assert!(BrowserLayoutHint::try_new(vec![layout_candidate("")]).is_err());
        assert!(
            BrowserLayoutHint::try_new(vec![layout_candidate(
                "a".repeat(MAX_BROWSER_FORMAT_ID_BYTES)
            )])
            .is_ok()
        );
        assert!(
            BrowserLayoutHint::try_new(vec![layout_candidate(
                "a".repeat(MAX_BROWSER_FORMAT_ID_BYTES + 1)
            )])
            .is_err()
        );
        assert!(BrowserLayoutHint::try_new(vec![layout_candidate("中".repeat(42))]).is_ok());
        assert!(BrowserLayoutHint::try_new(vec![layout_candidate("中".repeat(43))]).is_err());
    }

    #[test]
    fn layout_hint_retained_bytes_include_vector_and_string_spare_capacity() {
        let mut formats = Vec::with_capacity(16);
        let mut id = String::with_capacity(512);
        id.push_str("delta");
        let expected =
            formats.capacity() * std::mem::size_of::<BrowserFormatCandidate>() + id.capacity();
        formats.push(layout_candidate(id));
        let hint = BrowserLayoutHint::try_new(formats).unwrap();
        assert_eq!(hint.retained_bytes(), expected);
        assert!(hint.retained_bytes() > std::mem::size_of_val(hint.formats()) + "delta".len());
    }

    fn view() -> BrowserViewRef {
        BrowserViewRef {
            lease: BrowserLeaseId("lease_1".into()),
            epoch: 1,
        }
    }

    #[test]
    fn exhausted_sequence_receipt_omits_the_unsafe_echo() {
        let receipt = BrowserCommandReceipt::for_request(
            MAX_BROWSER_SEQUENCE + 1,
            BrowserReceiptOutcome::Refused {
                refusal: BrowserCommandRefusal::SequenceExhausted,
            },
        );
        assert_eq!(
            serde_json::to_value(receipt).unwrap(),
            serde_json::json!({"kind":"sequenceExhausted"})
        );
        let normal = BrowserCommandReceipt::for_request(
            MAX_BROWSER_SEQUENCE,
            BrowserReceiptOutcome::Released,
        );
        assert_eq!(
            serde_json::to_value(normal).unwrap(),
            serde_json::json!({
                "kind":"sequenced", "requestSequence":MAX_BROWSER_SEQUENCE, "outcome":{"kind":"released"},
            })
        );
        assert!(
            serde_json::from_value::<BrowserCommandReceipt>(serde_json::json!({
                "kind":"sequenceExhausted", "requestSequence":MAX_BROWSER_SEQUENCE + 1,
            }))
            .is_err()
        );
    }

    fn observe() -> BrowserObserveRequest {
        BrowserObserveRequest {
            request_sequence: 1,
            existing: Some(view()),
            root: BrowserRootId("root-1".into()),
            directory: BrowserDirectoryRef::ExistingObservation,
            interest: BrowserInterest::VisibleDirectory,
            activation: BrowserActivationIntent::PreserveActivation,
            query: BrowserQuery {
                sort: BrowserSort::SourceOrder,
                name_filter: None,
            },
            freshness: BrowserFreshnessDemand::CachedAllowed,
            window_rows: 50,
            pins: BrowserPins {
                focus: None,
                selected: vec![],
                expanded: vec![],
                range: None,
            },
        }
    }

    #[test]
    fn references_enforce_the_schema_ascii_alphabet_and_byte_ceiling() {
        assert!(BrowserRootId("A_z-09".into()).validate().is_ok());
        assert!(
            BrowserRootId("a".repeat(MAX_BROWSER_REFERENCE_BYTES))
                .validate()
                .is_ok()
        );
        for name in [
            String::new(),
            "中".into(),
            "a/b".into(),
            "a\n".into(),
            "a".repeat(MAX_BROWSER_REFERENCE_BYTES + 1),
        ] {
            assert!(BrowserRootId(name.clone()).validate().is_err());
            assert!(BrowserLeaseId(name.clone()).validate().is_err());
            assert!(BrowserDisplayId(name.clone()).validate().is_err());
            assert!(BrowserViewCursor(name.clone()).validate().is_err());
            assert!(BrowserProjectionAnchor(name.clone()).validate().is_err());
            assert!(BrowserResetId(name.clone()).validate().is_err());
            assert!(BrowserSnapshotId(name).validate().is_err());
        }
    }

    #[test]
    fn observe_checks_window_pins_and_utf8_bytes_before_acceptance() {
        let mut request = observe();
        assert!(request.validate().is_ok());
        for rows in [0, MAX_BROWSER_EVENT_ROWS as u32 + 1] {
            request.window_rows = rows;
            assert!(request.validate().is_err());
        }
        request.window_rows = MAX_BROWSER_EVENT_ROWS as u32;
        request.query.name_filter = Some("x".repeat(MAX_BROWSER_TEXT_BYTES));
        request.pins.selected = vec![BrowserDisplayId("entry".into()); MAX_BROWSER_PIN_INTENTS];
        assert!(request.validate().is_ok());
        request.query.name_filter = Some("中".repeat(MAX_BROWSER_TEXT_BYTES / 3 + 1));
        assert!(request.validate().is_err());
        request.query.name_filter = None;
        request.pins.selected.push(BrowserDisplayId("extra".into()));
        assert_eq!(request.validate(), Err(BrowserCommandRefusal::PinLimit));
        request.pins.selected.clear();
        request.pins.expanded = vec![BrowserDisplayId("entry".into()); MAX_BROWSER_PIN_INTENTS + 1];
        assert_eq!(request.validate(), Err(BrowserCommandRefusal::PinLimit));
        request.pins.expanded.clear();
        request.pins.focus = Some(BrowserDisplayId("invalid/path".into()));
        assert!(request.validate().is_err());
    }

    #[test]
    fn every_control_input_rejects_zero_and_unsafe_request_sequences() {
        for sequence in [0, MAX_BROWSER_SEQUENCE + 1] {
            let mut request = observe();
            request.request_sequence = sequence;
            assert!(request.validate().is_err());
            assert!(
                BrowserAdvanceRequest {
                    request_sequence: sequence,
                    view: view(),
                    intent: BrowserAdvanceIntent::Next {
                        cursor: BrowserViewCursor("cursor".into())
                    }
                }
                .validate()
                .is_err()
            );
            assert!(
                BrowserReleaseRequest {
                    request_sequence: sequence,
                    view: view()
                }
                .validate()
                .is_err()
            );
            assert!(
                BrowserAckRequest {
                    request_sequence: sequence,
                    view: view(),
                    sequence: 1
                }
                .validate()
                .is_err()
            );
            assert!(
                BrowserResetRequest {
                    request_sequence: sequence,
                    view: view(),
                    last_applied_sequence: 0,
                    reason: BrowserResetReason::SequenceGap,
                    reset_id: None
                }
                .validate()
                .is_err()
            );
        }
        let mut request = observe();
        request.request_sequence = MAX_BROWSER_SEQUENCE;
        assert!(request.validate().is_ok());
        request.request_sequence += 1;
        assert_eq!(
            request.validate(),
            Err(BrowserCommandRefusal::SequenceExhausted)
        );
    }

    #[test]
    fn every_input_root_accepts_its_boundary_valid_values() {
        let view = BrowserViewRef {
            lease: BrowserLeaseId("a".repeat(MAX_BROWSER_REFERENCE_BYTES)),
            epoch: MAX_BROWSER_SEQUENCE,
        };
        let id = BrowserDisplayId("b".repeat(MAX_BROWSER_REFERENCE_BYTES));
        let mut observe = observe();
        observe.request_sequence = MAX_BROWSER_SEQUENCE;
        observe.existing = Some(view.clone());
        assert!(observe.validate().is_ok());
        for intent in [
            BrowserAdvanceIntent::Next {
                cursor: BrowserViewCursor("c".repeat(MAX_BROWSER_REFERENCE_BYTES)),
            },
            BrowserAdvanceIntent::AtAnchor {
                view_epoch: MAX_BROWSER_SEQUENCE,
                anchor: BrowserProjectionAnchor("d".repeat(MAX_BROWSER_REFERENCE_BYTES)),
            },
        ] {
            assert!(
                BrowserAdvanceRequest {
                    request_sequence: MAX_BROWSER_SEQUENCE,
                    view: view.clone(),
                    intent
                }
                .validate()
                .is_ok()
            );
        }
        assert!(
            BrowserReleaseRequest {
                request_sequence: MAX_BROWSER_SEQUENCE,
                view: view.clone()
            }
            .validate()
            .is_ok()
        );
        assert!(
            BrowserAckRequest {
                request_sequence: MAX_BROWSER_SEQUENCE,
                view: view.clone(),
                sequence: MAX_BROWSER_SEQUENCE
            }
            .validate()
            .is_ok()
        );
        for sequence in [0, MAX_BROWSER_SEQUENCE] {
            assert!(
                BrowserResetRequest {
                    request_sequence: MAX_BROWSER_SEQUENCE,
                    view: view.clone(),
                    last_applied_sequence: sequence,
                    reason: BrowserResetReason::SequenceGap,
                    reset_id: Some(BrowserResetId("e".repeat(MAX_BROWSER_REFERENCE_BYTES)))
                }
                .validate()
                .is_ok()
            );
        }
        assert!(
            BrowserOpenSelection::CurrentNameBinding {
                view: view.clone(),
                display_id: id.clone()
            }
            .validate()
            .is_ok()
        );
        assert!(
            BrowserOpenSelection::SameObservedObject {
                view,
                display_id: id,
                observation_generation: MAX_BROWSER_SEQUENCE
            }
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn input_roots_validate_nested_references_and_sequences() {
        let bad_view = BrowserViewRef {
            lease: BrowserLeaseId("bad/path".into()),
            epoch: 1,
        };
        assert!(
            BrowserReleaseRequest {
                request_sequence: 1,
                view: bad_view.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            BrowserAckRequest {
                request_sequence: 1,
                view: view(),
                sequence: 0
            }
            .validate()
            .is_err()
        );
        assert!(
            BrowserAckRequest {
                request_sequence: 1,
                view: view(),
                sequence: MAX_BROWSER_SEQUENCE + 1
            }
            .validate()
            .is_err()
        );
        assert!(
            BrowserAdvanceRequest {
                request_sequence: 1,
                view: view(),
                intent: BrowserAdvanceIntent::Next {
                    cursor: BrowserViewCursor("bad/path".into())
                }
            }
            .validate()
            .is_err()
        );
        assert!(
            BrowserAdvanceRequest {
                request_sequence: 1,
                view: view(),
                intent: BrowserAdvanceIntent::AtAnchor {
                    view_epoch: 1,
                    anchor: BrowserProjectionAnchor("bad/path".into())
                }
            }
            .validate()
            .is_err()
        );
        let mut reset = BrowserResetRequest {
            request_sequence: 1,
            view: view(),
            last_applied_sequence: 0,
            reason: BrowserResetReason::SequenceGap,
            reset_id: Some(BrowserResetId("reset".into())),
        };
        assert!(reset.validate().is_ok());
        reset.last_applied_sequence = MAX_BROWSER_SEQUENCE + 1;
        assert!(reset.validate().is_err());
        reset.last_applied_sequence = 0;
        reset.reset_id = Some(BrowserResetId("bad/path".into()));
        assert!(reset.validate().is_err());
        assert!(
            BrowserOpenSelection::CurrentNameBinding {
                view: bad_view,
                display_id: BrowserDisplayId("entry".into())
            }
            .validate()
            .is_err()
        );
        for generation in [0, MAX_BROWSER_SEQUENCE + 1] {
            assert!(
                BrowserOpenSelection::SameObservedObject {
                    view: view(),
                    display_id: BrowserDisplayId("entry".into()),
                    observation_generation: generation
                }
                .validate()
                .is_err()
            );
        }
        assert!(
            BrowserOpenSelection::CurrentNameBinding {
                view: view(),
                display_id: BrowserDisplayId("bad/path".into())
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn absent_directory_binding_cannot_become_implicit_navigation() {
        let mut request = observe();
        request.existing = None;
        request.directory = BrowserDirectoryRef::Entry {
            view: view(),
            display_id: BrowserDisplayId("entry".into()),
            directory_binding_epoch: None,
        };
        assert_eq!(
            request.validate(),
            Err(BrowserCommandRefusal::StaleDirectoryBinding)
        );
        if let BrowserDirectoryRef::Entry {
            directory_binding_epoch,
            ..
        } = &mut request.directory
        {
            *directory_binding_epoch = Some(1);
        }
        assert!(request.validate().is_ok());
    }

    #[test]
    fn cr3_local_polling_reasons_are_a_closed_wire_enum() {
        for (reason, text) in [
            (
                BrowserQualificationReason::LocalNetworkVolumePolling,
                "localNetworkVolumePolling",
            ),
            (
                BrowserQualificationReason::LocalWatchUnavailablePolling,
                "localWatchUnavailablePolling",
            ),
        ] {
            let json = serde_json::to_value(reason).unwrap();
            assert_eq!(json, text);
            assert_eq!(
                serde_json::from_value::<BrowserQualificationReason>(json).unwrap(),
                reason
            );
        }
        for text in [
            "localWatchUnavailablePolling/private/path".to_owned(),
            "x".repeat(MAX_BROWSER_TEXT_BYTES + 1),
        ] {
            assert!(
                serde_json::from_value::<BrowserQualificationReason>(serde_json::json!(text))
                    .is_err()
            );
        }
    }
}
