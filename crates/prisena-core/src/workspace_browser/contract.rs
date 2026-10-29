//! Native-only contract, proposed ADR-0235. No serde/Schema on authority,
//! continuation, source checkpoint or resource owners. See complete design
//! §§3–11, 14 and its B01–B31 acceptance matrix; WP0 proves rules only.

use std::cmp::Ordering;
use std::future::Future;
use std::num::NonZeroU64;
use std::sync::Arc;
use std::time::Duration;

use super::wire::*;

macro_rules! native_id {
    ($($name:ident),+ $(,)?) => {$(
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
        pub(crate) struct $name(pub u64);
    )+};
}

native_id!(
    OwnerId,
    OwnerDocumentEpoch,
    MountAuthorityEpoch,
    DirectoryBindingEpoch,
    CapabilityEpoch,
    PolicyEpoch,
    ObservationGeneration,
    OperationId,
    PassId,
    GenerationId,
    DispatchId,
    NativeObservationSequence,
    HandleIncarnation,
);

/// Monotonic clock-domain ticks, in milliseconds. The clock is injected by
/// WP1/WP2; UTC display timestamps never decide authority or evidence order.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) struct Tick(pub u64);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct NativeOwner {
    pub window: OwnerId,
    pub document: OwnerDocumentEpoch,
}

/// Used for native correlation, not for provider paths or credential bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BindingRevision {
    pub connection: String,
    pub revision: String,
    pub binding: String,
    pub endpoint: String,
    pub trust_epoch: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DirectoryBinding {
    pub owner: NativeOwner,
    pub root: BrowserRootId,
    pub mount_epoch: MountAuthorityEpoch,
    pub directory_epoch: DirectoryBindingEpoch,
    /// Complete native locator; limited before allocation by LocatorLimits.
    /// Never reconstructed from the display string.
    pub locator: Vec<u8>,
}

/// A complete bounded raw name. Equality retains all bytes, never a hash or
/// Unicode normalization. Runtime uses min(source limit, policy limit, wire
/// envelope). The caller must also bound input before allocating its buffer.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(crate) struct RawName(Vec<u8>);

impl RawName {
    pub fn new(bytes: Vec<u8>, max_bytes: usize) -> Result<Self, BrowserErrorCode> {
        if bytes.is_empty() || bytes.len() > max_bytes.min(MAX_BROWSER_RAW_NAME_BYTES) {
            return Err(BrowserErrorCode::Limit);
        }
        Ok(Self(bytes))
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl BrowserComparator {
    /// Hadoop DFSUtilClient.java:334–341 in the vendored hadoop-hdfs-client
    /// source uses SignedBytes.lexicographicalComparator(). In particular
    /// both the first byte AND a later diverging byte must compare as i8.
    pub(crate) fn compare(self, left: &[u8], right: &[u8]) -> Option<Ordering> {
        match self {
            Self::JavaSignedBytes => Some(
                left.iter()
                    .map(|byte| *byte as i8)
                    .cmp(right.iter().map(|byte| *byte as i8)),
            ),
            Self::Utf8UnsignedBytes => Some(left.cmp(right)),
            Self::NoGlobalOrder => None,
        }
    }

    /// Shared batch/marker rule; equality is non-progress, not a second row.
    pub(crate) fn strictly_after(self, previous: &[u8], next: &[u8]) -> bool {
        self.compare(previous, next) == Some(Ordering::Less)
    }
}

/// Comparator is frozen per capability epoch. It supplies ordering, not
/// case-folded identity: NameLookup records a separate volume lookup fact.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RawKey {
    pub name: RawName,
    pub comparator: BrowserComparator,
    pub facet: BrowserFacet,
}

/// B02: kind/fingerprint/native identity deliberately do not participate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ResidentKey {
    pub directory_epoch: DirectoryBindingEpoch,
    pub name: RawName,
    pub facet: BrowserFacet,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EndpointKind {
    LocalVolume,
    S3GeneralBucket,
    S3DirectoryBucket,
    S3Compatible,
    Hdfs,
    Sftp,
    Ftp,
    Ftps,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Capability<T> {
    pub value: Option<T>,
    pub qualification: BrowserQualification,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EnumerationMode {
    NativeToken,
    NameStartAfter,
    ConnectionHandle,
    NonResumableStream,
    BoundedComplete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CrossOperationContinuation {
    ValidatedToken,
    NameStartAfter,
    /// Local may retain the original forward stream for this observation,
    /// funded as an FD; this does not mint a replayable server token.
    ObservationOwnedStream,
    RestartOnly,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Positioning {
    ForwardOnly,
    StartAfter,
    RetainedCheckpoint,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PageConsistency {
    TraversalObservation,
    PerKey,
    NamespaceConsistentRange,
    SnapshotWithinDeclaredScope,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CompletionSignal {
    DirectoryStreamEnd,
    IsTruncatedFalse,
    RemainingEntriesZero,
    EofAndAllPriorReplies,
    DataEofAndControlCompletion,
    AuthenticatedTlsCloseAndControlCompletion,
    BoundedResponseEnd,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProbeKind {
    ExactName,
    PathResolvable,
    OpenedObject,
    Ambiguous,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProbeSupport {
    Name(ProbeKind),
    /// HDFS: re-list an admitted signed-key range. Never add stat or request
    /// locations; getListing(needLocation=false) is its only browser RPC.
    RangeRelisting,
    None,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CrossOperationIdentity {
    DevInoBirthtime,
    HdfsFileId,
    None,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NameLookup {
    ByteExact,
    VolumeCaseSensitive,
    VolumeCaseInsensitivePreservingSpelling,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ChangeHints {
    FseventsInvalidation,
    None,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NamespaceContainment {
    DescriptorRelativeNoFollow,
    ServerEnforcedNamespace,
    PathPrecheckOnly,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct NaturalMetadata {
    pub size: bool,
    pub modified: bool,
    pub etag: bool,
    pub native_identity: bool,
}

/// Frozen together for one capability epoch and exact endpoint/Revision.
/// S3 directory buckets are NotQualified in v1; compatible endpoint order
/// and consistency default Unknown. These facts never confer read authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SourceTraits {
    pub epoch: CapabilityEpoch,
    pub endpoint: EndpointKind,
    pub binding: Option<BindingRevision>,
    pub enumeration: Capability<EnumerationMode>,
    pub comparator: Capability<BrowserComparator>,
    pub continuation: Capability<CrossOperationContinuation>,
    pub positioning: Capability<Positioning>,
    pub consistency: Capability<PageConsistency>,
    pub completion: Capability<CompletionSignal>,
    pub probe: Capability<ProbeSupport>,
    pub identity: Capability<CrossOperationIdentity>,
    pub lookup: Capability<NameLookup>,
    pub hints: Capability<ChangeHints>,
    pub containment: Capability<NamespaceContainment>,
    pub metadata: Capability<NaturalMetadata>,
    pub completion_rule: CompletionRule,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum NativeObjectIdentity {
    /// mtime/ctime must not participate: child changes must not rebind a dir.
    Local {
        device: u64,
        inode: u64,
        birth_seconds: i64,
        birth_nanos: u32,
    },
    Hdfs {
        file_id: NonZeroU64,
    },
    /// FTP unique is not cross-operation identity; SFTP v3 has no inode.
    ConnectionScoped {
        incarnation: HandleIncarnation,
        value: Vec<u8>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct NativeEntry {
    pub key: RawKey,
    pub kind: BrowserEntryKind,
    pub identity: Option<NativeObjectIdentity>,
    pub size: Option<u64>,
    pub modified: Option<BrowserModifiedTime>,
    /// Bounded by LocatorLimits.metadata_bytes, not a generic content hash.
    pub etag: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum NativeScope {
    Directory,
    /// Bounds include facets; comparator comes from frozen SourceTraits.
    KeyRange {
        after: Option<RawKey>,
        through: Option<RawKey>,
    },
    NameBinding {
        key: RawKey,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ObservationLease {
    pub owner: NativeOwner,
    pub view: BrowserViewRef,
    pub directory: DirectoryBinding,
    pub query: BrowserQuery,
    pub interest: BrowserInterest,
    pub acquisition: BrowserLeaseAcquisition,
    pub calibration: BrowserCalibrationMode,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct EnumerationPass {
    pub id: PassId,
    pub view: BrowserViewRef,
    pub directory: DirectoryBinding,
    pub query: BrowserQuery,
    pub capability_epoch: CapabilityEpoch,
    /// Freeze only the then-resident baseline; later entrants are not absent
    /// candidates. This is a native evidence cut, not an arrival-order cut.
    pub baseline_cut: NativeObservationSequence,
    pub scope: NativeScope,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OperationPurpose {
    InitialEnumeration,
    Advance,
    Reconcile,
    Probe,
    Recognition,
    RequalifyLimitedScope,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Generation {
    pub id: GenerationId,
    pub expires: Option<Tick>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SliceLimits {
    pub logical_requests: u64,
    pub physical_attempts: u64,
    pub batches: u64,
    pub entries: u64,
    pub source_bytes: u64,
    pub retained_bytes: u64,
    pub wall: Duration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CleanupAllowance {
    pub calls: u64,
    pub bytes: u64,
    pub tasks: u32,
    pub deadline: Tick,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CleanupLimits {
    pub calls: u64,
    pub bytes: u64,
    pub tasks: u32,
    pub grace: Duration,
}

/// Moved into a Driver operation before work starts. All fields are frozen;
/// UI demand cannot renew the deadline, change Binding or replace Generation.
/// Authority material stays with the native Driver/authority implementation.
/// The deadline originates at operation reservation, not at begin: queueing
/// and credential preparation already spent part of its finite wall budget.
#[derive(Debug)]
pub(crate) struct OperationSlice {
    pub id: OperationId,
    pub owner: NativeOwner,
    pub pass: PassId,
    pub binding: Option<BindingRevision>,
    pub directory: DirectoryBinding,
    pub scope: NativeScope,
    pub query: BrowserQuery,
    pub purpose: OperationPurpose,
    pub limits: SliceLimits,
    pub deadline: Tick,
    pub generation: Option<Generation>,
    pub capability_epoch: CapabilityEpoch,
    pub policy_epoch: PolicyEpoch,
    pub completion_rule: CompletionRule,
    pub cleanup: CleanupAllowance,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CompletionRule {
    LocalOperationDeadline,
    /// S3 AccessLease::admit_completion: revoke rejects a late result, while
    /// natural credential expiry does not invalidate an already sent request.
    S3DispatchedBeforeExpiry,
    /// HDFS_REMOTE_READING.md: attempt deadline is capped at Generation life.
    HdfsGenerationClamped,
    /// A new source must name its qualified completion profile explicitly.
    QualifiedSource {
        clamp_to_generation: bool,
        profile: u64,
    },
}

impl CompletionRule {
    pub fn attempt_deadline(
        self,
        requested: Tick,
        operation: Tick,
        generation: Option<Tick>,
    ) -> Tick {
        let deadline = requested.min(operation);
        match self {
            Self::HdfsGenerationClamped
            | Self::QualifiedSource {
                clamp_to_generation: true,
                ..
            } => generation.map_or(deadline, |expiry| deadline.min(expiry)),
            _ => deadline,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AccessAction {
    Authenticate,
    Enumerate,
    ProbeName,
    RevalidateRange,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RequestIntent {
    pub action: AccessAction,
    pub scope: NativeScope,
    pub attempt: u32,
    pub requested_deadline: Tick,
    pub reserved_input_bytes: u64,
}

/// Deliberately neither Clone nor Serialize. admit_request mints one for
/// EACH physical dispatch/retry; complete_request consumes it even on failure.
/// A Ticket is correlation/accounting, not a reusable credential or dispatch.
#[derive(Debug)]
pub(crate) struct DispatchTicket {
    pub id: DispatchId,
    pub operation: OperationId,
    pub owner: NativeOwner,
    pub directory_epoch: DirectoryBindingEpoch,
    pub capability_epoch: CapabilityEpoch,
    pub generation: Option<GenerationId>,
    pub dispatched_at: Tick,
    pub deadline: Tick,
    pub rule: CompletionRule,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ObservationInterval {
    pub start: Tick,
    pub end: Tick,
}

impl ObservationInterval {
    /// Only strictly separated intervals prove order. Overlapping replies
    /// remain uncertain; neither response arrival nor sequence proves order.
    pub fn precedes(self, other: Self) -> bool {
        self.start <= self.end && other.start <= other.end && self.end < other.start
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ObservationEvidence {
    pub interval: ObservationInterval,
    pub native_sequence: NativeObservationSequence,
    pub entry_generation: ObservationGeneration,
    pub directory_epoch: DirectoryBindingEpoch,
    pub capability_epoch: CapabilityEpoch,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct WorkCost {
    pub authentications: u64,
    pub logical_requests: u64,
    pub physical_attempts: u64,
    pub retries: u64,
    pub read_ahead: u64,
    pub source_bytes: u64,
    pub late_bytes: u64,
    pub decoded_bytes: u64,
    pub entries: u64,
    pub cleanup_calls: u64,
    pub cleanup_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BrowserFailure {
    pub code: BrowserErrorCode,
    pub limiting_axis: Option<BrowserLimitReason>,
}

impl BrowserErrorCode {
    /// Conservative category, not a retry authorization. D3's explicit-only
    /// mode and frozen source gates can further restrict this recommendation.
    pub(crate) fn recovery(self) -> BrowserRecovery {
        match self {
            Self::CredentialUnavailable => BrowserRecovery::AwaitCredentialAvailability,
            Self::Unauthorized => BrowserRecovery::AuthenticationPaused,
            Self::Revoked | Self::Expired => BrowserRecovery::AwaitUserActivation,
            Self::PermissionDenied | Self::UnknownCause => {
                BrowserRecovery::BudgetedPermissionRecheck
            }
            Self::EndpointUnavailable | Self::Throttled => BrowserRecovery::BoundedBackoff,
            Self::OperationExpired | Self::Protocol => BrowserRecovery::ExplicitRetry,
            Self::TrustChanged => BrowserRecovery::AwaitTrustRepair,
            Self::Limit => BrowserRecovery::AwaitCapacityOrScopeChange,
            Self::ContinuationInvalid | Self::FeedGap => BrowserRecovery::RebuildPass,
            Self::UnsupportedPath | Self::NotFound | Self::Cancelled => BrowserRecovery::Terminal,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RequestOutcome {
    pub completed_at: Tick,
    pub result: Result<(), BrowserFailure>,
    pub cost: WorkCost,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ObservedResult {
    pub operation: OperationId,
    pub dispatch: DispatchId,
    pub evidence: ObservationEvidence,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RefusedResult {
    pub operation: OperationId,
    pub dispatch: DispatchId,
    pub failure: BrowserFailure,
    /// Refusing publication does not refund work or drop resource ownership.
    pub cost: WorkCost,
}

pub(crate) enum CompletionDecision {
    Observed(ObservedResult),
    Refused(RefusedResult),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CleanupAction {
    CloseOwnedHandle,
    AbortOwnedTransfer,
    ConsumeFinalControlReply,
    CloseOwnedChannel,
    JoinOwnedTask,
    ReleaseLocalCredentialOwner,
}

/// Separate authority for cleanup of already owned resources, even after
/// revoke/expiry. No fresh credentials, new endpoints or user-data reads.
#[derive(Debug)]
pub(crate) struct CleanupTicket {
    pub operation: OperationId,
    pub action: CleanupAction,
    pub allowance: CleanupAllowance,
}

/// A short synchronous accounting seam; implementations lock only to reserve
/// or commit. No I/O under its lock. Completion first gates decoded results,
/// then WP2 checks current directory/query/evidence before projection commit.
pub(crate) trait OperationAuthority: Send + Sync {
    fn admit_request(
        &self,
        operation: &OperationSlice,
        intent: RequestIntent,
    ) -> Result<DispatchTicket, BrowserFailure>;
    fn complete_request(
        &self,
        ticket: DispatchTicket,
        outcome: RequestOutcome,
    ) -> CompletionDecision;
    fn admit_cleanup(
        &self,
        operation: OperationId,
        action: CleanupAction,
    ) -> Result<CleanupTicket, BrowserFailure>;
    fn complete_cleanup(&self, ticket: CleanupTicket, cost: WorkCost);
    fn settle_operation(&self, operation: OperationId, facts: SettlementFacts) -> Settlement;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OperationState {
    Queued,
    Authorizing,
    Running,
    Completing,
    Stopping,
    Draining,
    Settled,
    Quarantined,
}

impl OperationState {
    pub fn allows(self, next: Self) -> bool {
        use OperationState::*;
        matches!(
            (self, next),
            (Queued, Authorizing | Stopping)
                | (Authorizing, Running | Stopping)
                | (Running, Completing | Stopping)
                | (Completing, Settled | Stopping | Draining)
                | (Stopping, Draining)
                | (Draining, Settled | Quarantined)
                | (Quarantined, Settled)
        )
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct LiveResources {
    pub bytes: u64,
    pub file_descriptors: u32,
    pub sockets: u32,
    pub tasks: u32,
    pub permits: u32,
}

/// The actual WP2/Driver payment owner implements this, retaining the original
/// account through every alias. Counters alone are not an ownership proof.
pub(crate) trait RetainedOwnership: Send + Sync {
    fn live_resources(&self) -> LiveResources;
}

pub(crate) struct QuarantinedWork {
    pub operation: OperationId,
    pub binding: Option<BindingRevision>,
    pub retained: Box<dyn RetainedOwnership>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProjectionSettlement {
    Pending,
    Committed {
        native_sequence: NativeObservationSequence,
    },
    Refused,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ResourceSettlement {
    Draining,
    /// Actual join and all final aliases released, not merely socket closed.
    Released,
    Quarantined,
    /// Local observation-owned FD may transfer, with payment, to a continuation.
    TransferredToObservation,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SettlementFacts {
    pub enumeration: Option<EnumerationEndEvidence>,
    pub projection: ProjectionSettlement,
    pub resources: ResourceSettlement,
    pub live: LiveResources,
    pub cost: WorkCost,
}

pub(crate) struct Settlement {
    pub operation: OperationId,
    pub facts: SettlementFacts,
    /// Ownership remains here if unsettled, or in a paid continuation. Zero
    /// counters/settled state must await actual release; no timer-based zero.
    pub remaining: Option<Box<dyn RetainedOwnership>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CompletenessBasis {
    Qualified { profile: String, scope: NativeScope },
    ServerReported,
    KnownTruncated,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct OmissionCounts {
    pub unrepresentable: u64,
    pub client_skipped: u64,
    pub server_skipped: Option<u64>,
    pub known_truncated: bool,
}

impl CompletenessBasis {
    /// Ordinary end is deliberately unable to upgrade a qualification. A
    /// known omission degrades even a qualified profile (B04/B06/B21).
    pub fn after_end(self, omissions: OmissionCounts) -> Self {
        if omissions.known_truncated
            || omissions.unrepresentable > 0
            || omissions.client_skipped > 0
            || omissions.server_skipped.is_some_and(|n| n > 0)
        {
            Self::KnownTruncated
        } else {
            self
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct EnumerationEndEvidence {
    pub pass: PassId,
    pub directory_epoch: DirectoryBindingEpoch,
    pub capability_epoch: CapabilityEpoch,
    pub scope: NativeScope,
    pub interval: ObservationInterval,
    pub signal: CompletionSignal,
    pub legal_protocol_end: bool,
    pub all_dispatched_results_processed: bool,
    pub binding_and_query_still_applicable: bool,
    pub consistency: PageConsistency,
    pub basis: CompletenessBasis,
    pub omissions: OmissionCounts,
}

impl EnumerationEndEvidence {
    pub fn completed_basis(&self) -> Option<CompletenessBasis> {
        (self.legal_protocol_end
            && self.all_dispatched_results_processed
            && self.binding_and_query_still_applicable
            && self.interval.start <= self.interval.end
            && match &self.basis {
                CompletenessBasis::Qualified { scope, .. } => scope == &self.scope,
                _ => true,
            })
        .then(|| self.basis.clone().after_end(self.omissions))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct NameBindingProbe {
    pub directory: DirectoryBinding,
    pub key: RawKey,
    pub kind: ProbeKind,
    pub expected_observation: ObservationGeneration,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ProbeFinding {
    PresentAt {
        entry: NativeEntry,
        actual_name: Option<RawName>,
    },
    AbsentInAuthorizedViewAt,
    Indeterminate {
        failure: Option<BrowserFailure>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct NameBindingProbeResult {
    pub probe: NameBindingProbe,
    pub evidence: ObservationEvidence,
    pub finding: ProbeFinding,
}

impl NameBindingProbeResult {
    /// A path-resolvable or old opened-object observation cannot prove exact
    /// spelling absence. A newer/overlapping observation also defeats this
    /// negative. Range-qualified HDFS absence is handled by range evidence,
    /// not by manufacturing a NameBinding probe (B05/B22/B26).
    pub fn proves_name_absence(&self, current: &ObservationEvidence) -> bool {
        self.probe.kind == ProbeKind::ExactName
            && matches!(self.finding, ProbeFinding::AbsentInAuthorizedViewAt)
            && self.probe.expected_observation == current.entry_generation
            && self.evidence.entry_generation == current.entry_generation
            && self.probe.directory.directory_epoch == current.directory_epoch
            && self.evidence.directory_epoch == current.directory_epoch
            && self.evidence.capability_epoch == current.capability_epoch
            && current.interval.precedes(self.evidence.interval)
    }
}

/// HDFS adapter maps null, empty-name file status and UnresolvedPath here;
/// none is an empty directory. Child fileId changes invalidate descendants.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum DirectoryObservation {
    Unchanged,
    ReplacedByNonDirectory,
    AbsentInAuthorizedView,
    RefusedPath,
    IdentityChanged {
        previous: NativeObjectIdentity,
        current: NativeObjectIdentity,
    },
}

pub(crate) struct NativeBatch {
    /// Ownership transfers to the core; retained capacity is paid until Drop.
    pub entries: Vec<NativeEntry>,
    pub scope: NativeScope,
    pub evidence: ObservationEvidence,
    pub basis: CompletenessBasis,
    pub omissions: OmissionCounts,
    pub directory: DirectoryObservation,
    pub ownership: Box<dyn RetainedOwnership>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct BatchDemand {
    /// Native batch limits, independent of a UI window's requested rows.
    pub entries: usize,
    pub retained_bytes: usize,
    pub backpressure_deadline: Tick,
}

pub(crate) enum EnumerationStart<C> {
    Beginning,
    Continuation(C),
    /// Only admitted when the specific endpoint supports it (S3/HDFS).
    StartAfter(RawKey),
}

pub(crate) enum NamespaceWork<C> {
    Enumerate(EnumerationStart<C>),
    Probe(NameBindingProbe),
}

pub(crate) enum DriverStep {
    Batch(NativeBatch),
    Probe(NameBindingProbeResult),
    End(EnumerationEndEvidence),
    Failed(BrowserFailure),
    Stopped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StopReason {
    Cancelled,
    OwnerReleased,
    Revoked,
    Deadline,
    Rebinding,
    Capacity,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum FinishReason {
    End,
    Failed(BrowserFailure),
    Stopped(StopReason),
    Partial {
        reason: BrowserLimitReason,
        restart_required: bool,
    },
}

pub(crate) struct DriverSettlement<C> {
    pub settlement: Settlement,
    /// Driver-specific owned value; NEVER serde or a ViewCursor. Token/name
    /// continuation binds directory/query/capability; handle/stream remains
    /// original-owner scoped and must carry payment for retained resources.
    pub continuation: Option<C>,
}

pub(crate) trait StopHandle: Clone + Send + Sync + 'static {
    /// Immediate local stop request; does not claim that real work has exited.
    fn request_stop(&self, reason: StopReason);
}

/// Static dispatch, intentionally NOT object-safe: first-stage private enum
/// adapters need no dynamic plugin/boxed-future API. Owned batches and a
/// source-specific Continuation preserve token/handle/stream distinctions.
/// begin only creates finite owned state; it performs no blocking syscall or
/// network work. The operation owner supervises credential preparation during
/// Authorizing, charges the original deadline/account and freezes the obtained
/// Generation before begin. Protocol handshakes and listing I/O occur in next
/// with the stop handle ready; next cannot replace that Generation.
pub(crate) trait NamespaceDriver: Send {
    type Continuation: Send + 'static;
    type Operation: NamespaceOperation<Continuation = Self::Continuation>;

    fn source_traits(&self) -> &SourceTraits;
    fn begin(
        &mut self,
        slice: OperationSlice,
        work: NamespaceWork<Self::Continuation>,
        authority: Arc<dyn OperationAuthority>,
    ) -> Result<Self::Operation, BrowserFailure>;
}

/// Async network adapters await directly; Local offloads blocking syscalls to
/// an owned blocking worker. Its join/payment survives cancellation. Polling
/// next exclusively borrows protocol state; the separately cloned stop handle
/// never borrows this operation. Every terminal step still requires finish.
pub(crate) trait NamespaceOperation: Send + Sized {
    type Continuation: Send + 'static;
    type Stop: StopHandle;

    fn stop_handle(&self) -> Self::Stop;
    fn next(&mut self, demand: BatchDemand) -> impl Future<Output = DriverStep> + Send;
    fn finish(
        self,
        reason: FinishReason,
    ) -> impl Future<Output = DriverSettlement<Self::Continuation>> + Send;
}

/// Three watermarks, not convertible cursors. Feed checkpoints stay native
/// and process-local; FSEvents receipt/flush does not prove caught-up.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum SourceCheckpoint {
    None,
    Fsevents {
        stream_incarnation: u64,
        event_id: u64,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum InvalidationReason {
    Changed,
    Overflow,
    RootChanged,
    CheckpointExpired,
    Wake,
    WatchUnavailable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SourceInvalidation {
    pub directory: DirectoryBinding,
    pub scope: NativeScope,
    pub reason: InvalidationReason,
    pub checkpoint: SourceCheckpoint,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AppliedObservation {
    pub sequence: NativeObservationSequence,
    pub directory_epoch: DirectoryBindingEpoch,
    pub scope: NativeScope,
    pub interval: ObservationInterval,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DeliveryWatermark {
    pub epoch: u64,
    pub last_sent: u64,
    pub acknowledged: u64,
    /// Highest sent event ending an applicable view transaction. Status may
    /// advance this only outside a pending/aborted segmented snapshot.
    pub last_acknowledgeable: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AckDecision {
    Duplicate,
    AdvanceTo(u64),
    Refuse(AckRefusal),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AckRefusal {
    EpochMismatch,
    BeyondLastSent,
    IncompleteSnapshot,
    InvalidWatermark,
}

/// `sent_view_boundaries` is the bounded ledger of atomic applied-view points,
/// including complete snapshots/End and ordinary events, never Begin/Chunk.
/// Keeping the ledger until ACK also rejects an intermediate segment AFTER
/// End has already been sent. Duplicates need no historical ledger entry.
pub(crate) fn validate_ack(
    state: DeliveryWatermark,
    epoch: u64,
    sequence: u64,
    sent_view_boundaries: &[u64],
) -> AckDecision {
    if epoch != state.epoch {
        return AckDecision::Refuse(AckRefusal::EpochMismatch);
    }
    if state.acknowledged > state.last_acknowledgeable
        || state.last_acknowledgeable > state.last_sent
    {
        return AckDecision::Refuse(AckRefusal::InvalidWatermark);
    }
    if sequence > state.last_sent {
        return AckDecision::Refuse(AckRefusal::BeyondLastSent);
    }
    if sequence > state.last_acknowledgeable {
        return AckDecision::Refuse(AckRefusal::IncompleteSnapshot);
    }
    if sequence <= state.acknowledged {
        AckDecision::Duplicate
    } else if sent_view_boundaries.contains(&sequence) {
        AckDecision::AdvanceTo(sequence)
    } else {
        AckDecision::Refuse(AckRefusal::IncompleteSnapshot)
    }
}

/// Patch base is exact and the next event must be contiguous; coalescing is
/// computed from the ACK baseline, never by concatenating different bases.
pub(crate) fn validate_patch_base(
    epoch: u64,
    applied: u64,
    patch_epoch: u64,
    base: u64,
    sequence: u64,
) -> bool {
    epoch == patch_epoch && base == applied && applied.checked_add(1) == Some(sequence)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RequestSequenceDecision {
    Accept,
    Replay,
    PayloadConflict,
    RetryWindowExpired,
    OutOfOrder { expected: u64 },
    SequenceExhausted,
}

/// Pure finite-window classification. `retained_payload_matches` is computed
/// using the COMPLETE canonical request (including command kind), not a short
/// hash. None means receipt evicted. WP2 stores bounded receipts + high-water
/// only; a refused/accepted new command occupies one sequence. Owner/document
/// validity is checked first and returns OwnerEpochGone before this function.
pub(crate) fn classify_request_sequence(
    high_water: u64,
    request: u64,
    retained_payload_matches: Option<bool>,
) -> RequestSequenceDecision {
    // The wire schema caps integers at JavaScript's exact integer ceiling.
    if request > 9_007_199_254_740_991 {
        return RequestSequenceDecision::SequenceExhausted;
    }
    if request <= high_water {
        return match retained_payload_matches {
            Some(true) => RequestSequenceDecision::Replay,
            Some(false) => RequestSequenceDecision::PayloadConflict,
            None => RequestSequenceDecision::RetryWindowExpired,
        };
    }
    match high_water.checked_add(1) {
        Some(expected) if request == expected => RequestSequenceDecision::Accept,
        Some(expected) => RequestSequenceDecision::OutOfOrder { expected },
        None => RequestSequenceDecision::SequenceExhausted,
    }
}

/// Shape coherence only. Native still resolves owner/document, Root, lease,
/// directory binding, query, pins and anchors before accepting an observation.
pub(crate) fn validate_observe_shape(
    request: &BrowserObserveRequest,
) -> Result<(), BrowserCommandRefusal> {
    let pins = &request.pins;
    match (&request.existing, &request.directory) {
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

/// D4 undecided default is AwaitGesture, including roots still visible when
/// edited. Configuration restore is NotActivated; native document reload
/// retires leases but does not un-activate an already active process Root.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RebindingActivationPolicy {
    AwaitGesture,
    ReactivatePreviouslyVisible,
}

pub(crate) const BROWSER_POLICY_VERSION: u32 = 1;

/// No runnable defaults: PendingD8 is not zero, unlimited or an accepted cap.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum PolicyValue<T> {
    PendingD8,
    Decided(T),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CountAndBytes {
    pub count: usize,
    pub bytes: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ProjectionLimits {
    pub ui_window: CountAndBytes,
    pub native_batch: CountAndBytes,
    pub resident: CountAndBytes,
    pub pinned: CountAndBytes,
    pub directories: CountAndBytes,
    pub cursors: CountAndBytes,
    pub snapshot_staging_bytes: usize,
    pub acknowledged_baseline_bytes: usize,
    pub pass_baseline_bytes: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct LocatorLimits {
    pub raw_name_bytes: usize,
    pub locator_bytes: usize,
    pub metadata_bytes: usize,
    pub depth: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ProtocolInputLimits {
    pub body_bytes: usize,
    pub packet_bytes: usize,
    pub line_bytes: usize,
    pub collection_items: usize,
    pub decoded_bytes: usize,
    pub native_continuation_bytes: usize,
    pub read_ahead: CountAndBytes,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct IpcLimits {
    pub event: CountAndBytes,
    pub in_flight: CountAndBytes,
    pub unacknowledged: CountAndBytes,
    pub reset_control: CountAndBytes,
    pub request_receipts: CountAndBytes,
    pub request_payload_bytes: usize,
    pub snapshot_total: CountAndBytes,
    pub snapshot_chunks: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct QueueLimits {
    pub dirty: CountAndBytes,
    pub probes: CountAndBytes,
    pub negative_cache: CountAndBytes,
    pub negative_ttl: Duration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct QuarantineLimits {
    /// First pause this Connection/endpoint; global is only a final backstop.
    pub per_endpoint: LiveResources,
    pub process: LiveResources,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FairnessReservation {
    pub permits: u32,
    pub max_wait: Duration,
    pub requests_per_interval: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SchedulerLimits {
    pub foreground_direct: FairnessReservation,
    pub visible_directory: FairnessReservation,
    pub expanded_directory: FairnessReservation,
    pub background_calibration: FairnessReservation,
    pub background_recognition: FairnessReservation,
    pub rate_interval: Duration,
    pub per_connection: LiveResources,
    pub per_root: LiveResources,
    pub per_pass: LiveResources,
    pub per_window: LiveResources,
    pub process: LiveResources,
    pub foreground_read_reserved: LiveResources,
    pub credential_acquisitions_per_binding: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CalibrationLimits {
    pub visible_interval: Duration,
    pub expanded_interval: Duration,
    pub background_interval: Duration,
    pub permission_recheck_interval: Duration,
    pub limited_scope_requalification_interval: Duration,
    pub backoff_max: Duration,
    pub restart_attempts: u32,
    pub restart_cost: SliceLimits,
    pub stream_backpressure: Duration,
}

/// Structural policy only. Each section is explicitly 待 D8. HDFS values
/// come from HdfsDiscoveryCeilings, never from a second Browser allowance.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BrowserPolicy {
    pub version: u32,
    pub epoch: PolicyEpoch,
    pub projection: PolicyValue<ProjectionLimits>,
    pub locators: PolicyValue<LocatorLimits>,
    pub protocol: PolicyValue<ProtocolInputLimits>,
    pub slice: PolicyValue<SliceLimits>,
    pub cleanup: PolicyValue<CleanupLimits>,
    pub ipc: PolicyValue<IpcLimits>,
    pub queues: PolicyValue<QueueLimits>,
    pub quarantine: PolicyValue<QuarantineLimits>,
    pub scheduler: PolicyValue<SchedulerLimits>,
    pub calibration: PolicyValue<CalibrationLimits>,
}

impl BrowserPolicy {
    pub fn pending_d8(epoch: PolicyEpoch) -> Self {
        Self {
            version: BROWSER_POLICY_VERSION,
            epoch,
            projection: PolicyValue::PendingD8,
            locators: PolicyValue::PendingD8,
            protocol: PolicyValue::PendingD8,
            slice: PolicyValue::PendingD8,
            cleanup: PolicyValue::PendingD8,
            ipc: PolicyValue::PendingD8,
            queues: PolicyValue::PendingD8,
            quarantine: PolicyValue::PendingD8,
            scheduler: PolicyValue::PendingD8,
            calibration: PolicyValue::PendingD8,
        }
    }
}

/// Historical baselines, NOT BrowserPolicy defaults or new acceptance values.
/// workspace_root.rs:16–23; src/evidenceWindow.ts evidenceWindowRows().
pub(crate) mod baseline {
    pub const HOST_DEFAULT_ROWS: usize = 100;
    pub const UI_DEFAULT_ROWS: usize = 50;
    pub const UI_MAX_ROWS: usize = 500;
    pub const ROOT_ENTRIES: usize = 20_000;
    pub const LOCAL_SCANNED_PER_DIRECTORY: usize = 10_000;
    pub const LOCAL_VISIBLE_PER_DIRECTORY: usize = 5_000;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct HdfsDiscoveryCeilings {
    pub wall: Duration,
    pub batches: u32,
    pub attempts: u32,
    pub socket_bytes: u64,
    pub statuses_per_batch: usize,
    pub frame_bytes: usize,
    pub decoded_bytes: usize,
    pub public_page_rows: usize,
    pub connect: Duration,
    pub attempt: Duration,
    pub cleanup_grace: Duration,
}

/// Verbatim ceilings from docs/HDFS_REMOTE_READING.md §§First policy ceilings,
/// Discovery and UI bounds (2026-10-29). No DN access; queued time/auth/retries
/// are inside wall. The browser scheduler reserves before Slice creation;
/// actual work still uses the original HDFS aggregate child account. Background
/// uses at most one NN channel and never the last; these are not extra credits.
pub(crate) const HDFS_DISCOVERY_CEILINGS: HdfsDiscoveryCeilings = HdfsDiscoveryCeilings {
    wall: Duration::from_secs(15),
    batches: 64,
    attempts: 192,
    socket_bytes: 64 * 1024 * 1024,
    statuses_per_batch: 4_096,
    frame_bytes: 8 * 1024 * 1024,
    decoded_bytes: 16 * 1024 * 1024,
    public_page_rows: 500,
    connect: Duration::from_secs(5),
    attempt: Duration::from_secs(15),
    cleanup_grace: Duration::from_secs(5),
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_comparators_cover_first_diverging_bytes_prefixes_and_markers() {
        let java = BrowserComparator::JavaSignedBytes;
        let unsigned = BrowserComparator::Utf8UnsignedBytes;
        for (a, b) in [("中", "a"), ("a中", "ab")] {
            assert_eq!(
                java.compare(a.as_bytes(), b.as_bytes()),
                Some(Ordering::Less)
            );
            assert_eq!(
                unsigned.compare(a.as_bytes(), b.as_bytes()),
                Some(Ordering::Greater)
            );
            assert!(java.strictly_after(a.as_bytes(), b.as_bytes()));
            assert!(!java.strictly_after(b.as_bytes(), a.as_bytes()));
        }
        for comparator in [java, unsigned] {
            assert_eq!(
                comparator.compare(b"a", "a中".as_bytes()),
                Some(Ordering::Less)
            );
            assert_eq!(comparator.compare(b"same", b"same"), Some(Ordering::Equal));
            assert!(!comparator.strictly_after(b"same", b"same"));
        }
        assert_eq!(BrowserComparator::NoGlobalOrder.compare(b"a", b"b"), None);
        // Last marker of one batch to first name of the next batch.
        let batches = [["中", "a"], ["a中", "ab"]];
        let flattened: Vec<&str> = batches.into_iter().flatten().collect();
        assert!(
            flattened
                .windows(2)
                .all(|p| java.strictly_after(p[0].as_bytes(), p[1].as_bytes()))
        );
    }

    #[test]
    fn names_are_bounded_and_kind_is_not_resident_identity() {
        assert!(RawName::new(vec![], 10).is_err());
        assert!(RawName::new(vec![0xff; 11], 10).is_err());
        let name = RawName::new(vec![0xff], 10).unwrap();
        let key = RawKey {
            name,
            comparator: BrowserComparator::NoGlobalOrder,
            facet: BrowserFacet::Name,
        };
        let mut entry = NativeEntry {
            key: key.clone(),
            kind: BrowserEntryKind::Unknown,
            identity: None,
            size: None,
            modified: None,
            etag: None,
        };
        entry.kind = BrowserEntryKind::File;
        assert_eq!(entry.key, key);
        entry.key.facet = BrowserFacet::Object;
        assert_ne!(entry.key, key);
    }

    fn end(basis: CompletenessBasis) -> EnumerationEndEvidence {
        EnumerationEndEvidence {
            pass: PassId(1),
            directory_epoch: DirectoryBindingEpoch(1),
            capability_epoch: CapabilityEpoch(1),
            scope: NativeScope::Directory,
            interval: ObservationInterval {
                start: Tick(1),
                end: Tick(2),
            },
            signal: CompletionSignal::EofAndAllPriorReplies,
            legal_protocol_end: true,
            all_dispatched_results_processed: true,
            binding_and_query_still_applicable: true,
            consistency: PageConsistency::TraversalObservation,
            basis,
            omissions: OmissionCounts::default(),
        }
    }

    #[test]
    fn ordinary_end_never_qualifies_and_pending_replies_prevent_completion() {
        for basis in [
            CompletenessBasis::Unknown,
            CompletenessBasis::ServerReported,
            CompletenessBasis::KnownTruncated,
        ] {
            assert_eq!(end(basis.clone()).completed_basis(), Some(basis));
        }
        let mut evidence = end(CompletenessBasis::Qualified {
            profile: "fixture".into(),
            scope: NativeScope::Directory,
        });
        evidence.omissions.client_skipped = 1;
        assert_eq!(
            evidence.completed_basis(),
            Some(CompletenessBasis::KnownTruncated)
        );
        evidence.all_dispatched_results_processed = false;
        assert_eq!(evidence.completed_basis(), None);
        evidence.all_dispatched_results_processed = true;
        evidence.legal_protocol_end = false;
        assert_eq!(evidence.completed_basis(), None);
    }

    #[test]
    fn acknowledgements_do_not_cross_sent_or_unfinished_snapshot() {
        let state = DeliveryWatermark {
            epoch: 2,
            last_sent: 10,
            acknowledged: 5,
            last_acknowledgeable: 7,
        };
        assert_eq!(
            validate_ack(state, 2, 11, &[6, 7]),
            AckDecision::Refuse(AckRefusal::BeyondLastSent)
        );
        assert_eq!(
            validate_ack(state, 2, 8, &[6, 7]),
            AckDecision::Refuse(AckRefusal::IncompleteSnapshot)
        );
        assert_eq!(
            validate_ack(state, 1, 5, &[6, 7]),
            AckDecision::Refuse(AckRefusal::EpochMismatch)
        );
        assert_eq!(validate_ack(state, 2, 5, &[6, 7]), AckDecision::Duplicate);
        assert_eq!(
            validate_ack(state, 2, 7, &[6, 7]),
            AckDecision::AdvanceTo(7)
        );
        let complete = DeliveryWatermark {
            last_acknowledgeable: 10,
            ..state
        };
        assert_eq!(
            validate_ack(complete, 2, 8, &[6, 7, 10]),
            AckDecision::Refuse(AckRefusal::IncompleteSnapshot)
        );
        assert_eq!(
            validate_ack(complete, 2, 10, &[6, 7, 10]),
            AckDecision::AdvanceTo(10)
        );
    }

    #[test]
    fn patch_requires_exact_epoch_base_and_contiguous_sequence() {
        assert!(validate_patch_base(2, 10, 2, 10, 11));
        assert!(!validate_patch_base(2, 10, 1, 10, 11));
        assert!(!validate_patch_base(2, 10, 2, 9, 11));
        assert!(!validate_patch_base(2, 10, 2, 10, 12));
        assert!(!validate_patch_base(2, u64::MAX, 2, u64::MAX, 0));
    }

    #[test]
    fn sequence_window_never_recreates_evicted_requests() {
        assert_eq!(
            classify_request_sequence(8, 9, None),
            RequestSequenceDecision::Accept
        );
        assert_eq!(
            classify_request_sequence(8, 7, Some(true)),
            RequestSequenceDecision::Replay
        );
        assert_eq!(
            classify_request_sequence(8, 7, Some(false)),
            RequestSequenceDecision::PayloadConflict
        );
        assert_eq!(
            classify_request_sequence(8, 1, None),
            RequestSequenceDecision::RetryWindowExpired
        );
        assert_eq!(
            classify_request_sequence(8, 10, None),
            RequestSequenceDecision::OutOfOrder { expected: 9 }
        );
        assert_eq!(
            classify_request_sequence(u64::MAX, 0, None),
            RequestSequenceDecision::RetryWindowExpired
        );
    }

    #[test]
    fn observation_update_uses_its_own_binding_after_parent_view_retires() {
        let mut request = BrowserObserveRequest {
            request_sequence: 1,
            existing: None,
            root: BrowserRootId("root".into()),
            directory: BrowserDirectoryRef::Root,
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
        };
        assert_eq!(validate_observe_shape(&request), Ok(()));
        request.pins.focus = Some(BrowserDisplayId("foreign".into()));
        assert_eq!(
            validate_observe_shape(&request),
            Err(BrowserCommandRefusal::InvalidRequest)
        );
        request.pins.focus = None;
        request.directory = BrowserDirectoryRef::ExistingObservation;
        assert_eq!(
            validate_observe_shape(&request),
            Err(BrowserCommandRefusal::InvalidRequest)
        );
        request.existing = Some(BrowserViewRef {
            lease: BrowserLeaseId("child".into()),
            epoch: 2,
        });
        assert_eq!(validate_observe_shape(&request), Ok(()));
        request.pins.range = Some(BrowserRangeSelection::OrderedKeys {
            view_epoch: 1,
            anchor: BrowserProjectionAnchor("a".into()),
            focus: BrowserProjectionAnchor("b".into()),
        });
        assert_eq!(
            validate_observe_shape(&request),
            Err(BrowserCommandRefusal::StaleViewEpoch)
        );
    }

    #[test]
    fn completion_deadlines_are_source_specific() {
        assert_eq!(
            CompletionRule::HdfsGenerationClamped.attempt_deadline(
                Tick(30),
                Tick(20),
                Some(Tick(10))
            ),
            Tick(10)
        );
        assert_eq!(
            CompletionRule::S3DispatchedBeforeExpiry.attempt_deadline(
                Tick(30),
                Tick(20),
                Some(Tick(10))
            ),
            Tick(20)
        );
    }

    #[test]
    fn quarantine_and_evidence_do_not_use_arrival_or_timer_shortcuts() {
        assert!(!OperationState::Running.allows(OperationState::Settled));
        assert!(OperationState::Draining.allows(OperationState::Quarantined));
        assert!(!OperationState::Quarantined.allows(OperationState::Running));
        let a = ObservationInterval {
            start: Tick(1),
            end: Tick(3),
        };
        assert!(!a.precedes(ObservationInterval {
            start: Tick(2),
            end: Tick(4)
        }));
        assert!(a.precedes(ObservationInterval {
            start: Tick(4),
            end: Tick(5)
        }));
    }

    #[test]
    fn authentication_and_trust_failures_are_not_network_retries() {
        assert_eq!(
            BrowserErrorCode::Unauthorized.recovery(),
            BrowserRecovery::AuthenticationPaused
        );
        assert_eq!(
            BrowserErrorCode::TrustChanged.recovery(),
            BrowserRecovery::AwaitTrustRepair
        );
        assert_eq!(
            BrowserErrorCode::EndpointUnavailable.recovery(),
            BrowserRecovery::BoundedBackoff
        );
        assert!(matches!(
            BrowserPolicy::pending_d8(PolicyEpoch(1)).slice,
            PolicyValue::PendingD8
        ));
    }

    #[test]
    fn old_negative_opened_object_and_overlapping_probe_cannot_withdraw_a_name() {
        let current = ObservationEvidence {
            interval: ObservationInterval {
                start: Tick(1),
                end: Tick(2),
            },
            native_sequence: NativeObservationSequence(1),
            entry_generation: ObservationGeneration(1),
            directory_epoch: DirectoryBindingEpoch(1),
            capability_epoch: CapabilityEpoch(1),
        };
        let mut probe = NameBindingProbeResult {
            probe: NameBindingProbe {
                directory: DirectoryBinding {
                    owner: NativeOwner {
                        window: OwnerId(1),
                        document: OwnerDocumentEpoch(1),
                    },
                    root: BrowserRootId("fixture".into()),
                    mount_epoch: MountAuthorityEpoch(1),
                    directory_epoch: DirectoryBindingEpoch(1),
                    locator: b"fixture".to_vec(),
                },
                key: RawKey {
                    name: RawName::new(b"name".to_vec(), 10).unwrap(),
                    comparator: BrowserComparator::NoGlobalOrder,
                    facet: BrowserFacet::Name,
                },
                kind: ProbeKind::ExactName,
                expected_observation: ObservationGeneration(1),
            },
            evidence: ObservationEvidence {
                interval: ObservationInterval {
                    start: Tick(3),
                    end: Tick(4),
                },
                native_sequence: NativeObservationSequence(2),
                ..current.clone()
            },
            finding: ProbeFinding::AbsentInAuthorizedViewAt,
        };
        assert!(probe.proves_name_absence(&current));
        let replacement = ObservationEvidence {
            entry_generation: ObservationGeneration(2),
            ..current.clone()
        };
        assert!(!probe.proves_name_absence(&replacement));
        probe.probe.kind = ProbeKind::OpenedObject;
        assert!(!probe.proves_name_absence(&current));
        probe.probe.kind = ProbeKind::PathResolvable;
        assert!(!probe.proves_name_absence(&current));
        probe.probe.kind = ProbeKind::ExactName;
        probe.evidence.interval.start = Tick(2);
        assert!(!probe.proves_name_absence(&current));
    }
}
