//! Native-only contract, accepted ADR-0235. No serde/Schema on authority,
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
    CapabilityEpoch,
    PolicyEpoch,
    ObservationGeneration,
    OperationId,
    PassId,
    GenerationId,
    DispatchId,
    NativeObservationSequence,
    HandleIncarnation,
    AuthorityId,
    CleanupDispatchId,
    FlushId,
);

/// Process-global, strictly increasing directory incarnation, never a
/// per-directory counter. Native allocates under one process-wide registry;
/// every directory/rebinding gets a fresh value, including across Roots and
/// owners. Do not reuse after release or wrap. Thus comparing this epoch alone
/// cannot confuse siblings in ResidentKey or negative-evidence checks.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) struct DirectoryBindingEpoch(NonZeroU64);

impl DirectoryBindingEpoch {
    /// Pure allocation arithmetic; the process registry commits the returned
    /// value atomically with the binding. Exhaustion refuses new bindings.
    pub fn after(last_issued: u64) -> Option<Self> {
        let next = last_issued.checked_add(1)?;
        if next > MAX_BROWSER_SEQUENCE {
            return None;
        }
        NonZeroU64::new(next).map(Self)
    }

    pub fn get(self) -> u64 {
        self.0.get()
    }
}

/// Monotonic clock-domain ticks, in milliseconds. The clock is injected by
/// WP1/WP2; UTC display timestamps never decide authority or evidence order.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) struct Tick(pub u64);

/// The core's monotonic clock domain. Drivers receive this clock; a private
/// origin must never be compared with Slice/ticket ticks. UTC is display only.
pub(crate) trait BrowserClock: Send + Sync + 'static {
    fn now(&self) -> Tick;
}

impl<F: Fn() -> Tick + Send + Sync + 'static> BrowserClock for F {
    fn now(&self) -> Tick {
        self()
    }
}

/// All native instances share the process origin, including Driver harnesses.
pub(crate) struct MonotonicBrowserClock;

impl MonotonicBrowserClock {
    pub fn new() -> Self {
        Self
    }
}

impl BrowserClock for MonotonicBrowserClock {
    fn now(&self) -> Tick {
        static ORIGIN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        Tick(
            u64::try_from(
                ORIGIN
                    .get_or_init(std::time::Instant::now)
                    .elapsed()
                    .as_millis(),
            )
            .unwrap_or(u64::MAX),
        )
    }
}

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
    /// Parent-observed identity, checked at every operation (including probes).
    /// S3 prefixes, SFTP v3 and FTPS have no cross-operation identity.
    pub expected_identity: Option<NativeObjectIdentity>,
}

impl DirectoryBinding {
    pub fn observe_identity(&self, current: Option<NativeObjectIdentity>) -> DirectoryObservation {
        match (&self.expected_identity, current) {
            (None, _) => DirectoryObservation::NotObservable,
            (Some(expected), None) => DirectoryObservation::IdentityUnverifiable {
                expected: expected.clone(),
            },
            (Some(previous), Some(current)) if *previous != current => {
                DirectoryObservation::IdentityChanged {
                    previous: previous.clone(),
                    current,
                }
            }
            _ => DirectoryObservation::Unchanged,
        }
    }
}

/// Child locator constructed synchronously without I/O. Limits are checked
/// BEFORE allocating; the core alone assigns the resulting binding's epoch.
pub(crate) struct BoundedLocator {
    bytes: Vec<u8>,
    depth: usize,
}

impl BoundedLocator {
    pub fn joined(
        parent: &[u8],
        separator: &[u8],
        name: &[u8],
        limits: LocatorLimits,
    ) -> Result<Self, BrowserFailure> {
        let len = parent
            .len()
            .checked_add(separator.len())
            .and_then(|n| n.checked_add(name.len()));
        let depth = parent
            .split(|b| *b == b'/')
            .filter(|p| !p.is_empty())
            .count()
            + name.split(|b| *b == b'/').filter(|p| !p.is_empty()).count();
        if name.is_empty()
            || name.len() > limits.raw_name_bytes
            || depth > limits.depth
            || len.is_none_or(|n| n > limits.locator_bytes)
        {
            return Err(failure(BrowserErrorCode::Limit));
        }
        let mut bytes = Vec::with_capacity(len.unwrap_or(0));
        bytes.extend_from_slice(parent);
        bytes.extend_from_slice(separator);
        bytes.extend_from_slice(name);
        Ok(Self { bytes, depth })
    }
    pub fn depth(&self) -> usize {
        self.depth
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

pub(crate) fn path_child_locator(
    parent: &DirectoryBinding,
    entry: &NativeEntry,
    limits: LocatorLimits,
) -> Result<BoundedLocator, BrowserFailure> {
    let name = entry.key.name.bytes();
    if !matches!(
        entry.kind,
        BrowserEntryKind::Directory | BrowserEntryKind::Unknown
    ) || entry.key.facet != BrowserFacet::Name
        || matches!(name, b"." | b"..")
        || name.contains(&0)
        || name.contains(&b'/')
    {
        return Err(failure(BrowserErrorCode::UnsupportedPath));
    }
    BoundedLocator::joined(
        &parent.locator,
        if parent.locator.is_empty() || parent.locator.ends_with(b"/") {
            b""
        } else {
            b"/"
        },
        name,
        limits,
    )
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

    pub fn capacity(&self) -> usize {
        self.0.capacity()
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

impl ResidentKey {
    pub fn of(epoch: DirectoryBindingEpoch, entry: &NativeEntry) -> Self {
        Self {
            directory_epoch: epoch,
            name: entry.key.name.clone(),
            facet: entry.key.facet,
        }
    }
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
    /// For sources separately admitted to name-based cross-operation seek;
    /// the current HDFS contract explicitly selects RestartOnly instead.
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
    /// HDFS is NotQualified until a cohort and owner-approved native cursor
    /// form admit interval re-listing. No caller marker or per-name probe.
    /// Child listing uses getListing(needLocation=false); the leaf's existing
    /// location-free getFileInfo kind check still awaits Host RPC admission.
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

/// Frozen together for one directory/volume, capability epoch and exact
/// endpoint/Revision, not once per Driver. Crossing a Local mount point must
/// obtain that directory's lookup/capability facts before using them.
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
    /// Exact keys of an admitted NameBindingProbeBatch; count/bytes are paid
    /// under BrowserPolicy.probes before building this frozen copy.
    NameBindings {
        keys: Vec<RawKey>,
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
    /// Connection + handshake bound, clamped to the original Slice deadline.
    pub connect: Duration,
    /// Network input including transport/framing during connection/handshake.
    pub handshake_input_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CleanupAllowance {
    /// Cleanup protocol messages, not local descriptor/value drops.
    pub calls: u64,
    /// Bidirectional network bytes, including automatic library traffic.
    /// Late dispatched replies belong to their RequestOutcome instead.
    pub bytes: u64,
    /// Number of waits for an owned task to exit.
    pub tasks: u32,
    /// Also clamp to the Slice cleanup deadline and configured wait.
    pub deadline: Tick,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CleanupLimits {
    pub calls: u64,
    pub bytes: u64,
    pub tasks: u32,
    pub grace: Duration,
}

/// Native provenance for this one preparation request, not a scheduling class,
/// a source grant, or permission to renew any budget or deadline. Only the
/// Core's validated native ExplicitRetry branch may select NativeExplicitRetry,
/// after all fallible queue/admission steps succeed. Ordinary, restored,
/// automatic and source-created requests select None, even when foreground.
/// Never derive this from a WebView field, operation purpose or class alone.
/// The Driver must preserve it in Ready; it is not persisted or serialized.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum PreparationRetryOrigin {
    #[default]
    None,
    NativeExplicitRetry,
}

/// Original non-secret preparation intent; no Generation exists yet. A
/// reservation wait has its own finite deadline. HDFS reserves an NN channel
/// before starting its 15 s Slice wall, then charges KDC/NN setup and subsequent
/// queueing/retries to that same Slice. One request names exactly one directory.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PreparationRequest {
    pub id: OperationId,
    pub owner: NativeOwner,
    pub pass: PassId,
    pub binding: Option<BindingRevision>,
    pub directory: DirectoryBinding,
    pub scope: NativeScope,
    pub query: BrowserQuery,
    pub purpose: OperationPurpose,
    pub native_retry_origin: PreparationRetryOrigin,
    pub limits: SliceLimits,
    pub cleanup: CleanupLimits,
    pub capability_epoch: CapabilityEpoch,
    pub policy_epoch: PolicyEpoch,
    pub completion_rule: CompletionRule,
    pub acquisition: BrowserLeaseAcquisition,
    pub scheduling_class: BrowserInterest,
    pub reservation_deadline: Tick,
}

/// One preparation/watch-startup failure, correlated to its original account.
/// Cost is cumulative for this operation's preparation, not an extra delta:
/// record it once by operation id even if rejection follows a Ready result.
/// Some retains preparation work that has not exited (an unjoined KDC or
/// connect task and the values/permits it pays for) for endpoint quarantine,
/// which ends only when its live resources reach zero. None means everything
/// was actually released before return: idle grants and reservations are
/// dropped synchronously, so a permit is available again at once. Never
/// serialize this owner.
pub(crate) struct PreparationFailure {
    pub operation: OperationId,
    pub binding: Option<BindingRevision>,
    pub failure: BrowserFailure,
    pub cost: WorkCost,
    pub retained: Option<Box<dyn RetainedOwnership>>,
    /// A directory may have been replaced before a local descriptor can be
    /// prepared. Preserve that observation instead of inventing an empty pass.
    pub directory_observation: Option<DirectoryObservation>,
}

/// A bounded original-account failure report; boxing keeps Result/futures from
/// embedding the large Binding/cost snapshot in every success state.
pub(crate) type PreparationResult<T> = Result<T, Box<PreparationFailure>>;

impl std::fmt::Debug for PreparationFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparationFailure")
            .field("operation", &self.operation)
            .field("failure", &self.failure)
            .field("cost", &self.cost)
            .field("has_retained_owner", &self.retained.is_some())
            .finish_non_exhaustive()
    }
}

/// Native-only rejection policy selected by the Driver before returning Ready.
/// It consumes the original grant and reservations exactly once, requests only
/// local stop/close, and returns any still-live work with its original payment.
/// It must not block, abort, acquire new authority or start source/cleanup IO.
/// Returned owners and their handoff storage are prepaid before Ready. None
/// means actual synchronous release; Some remains observable until real exit.
/// The static function pointer captures nothing and allocates no callback.
pub(crate) type RejectPrepared<G> =
    fn(G, Box<dyn RetainedOwnership>) -> Option<Box<dyn RetainedOwnership>>;

/// Select only when dropping this grant and its reservations synchronously
/// releases everything they own. An actor-backed grant needs its own policy.
pub(crate) fn release_idle_prepared<G>(
    grant: G,
    reservations: Box<dyn RetainedOwnership>,
) -> Option<Box<dyn RetainedOwnership>> {
    drop(grant);
    drop(reservations);
    None
}

impl PreparationFailure {
    /// Both arithmetic rejection and rejection before begin use the Driver's
    /// original policy. Correlation and cumulative cost remain unchanged.
    fn rejecting<G>(
        operation: OperationId,
        binding: Option<BindingRevision>,
        failure: BrowserFailure,
        cost: WorkCost,
        grant: G,
        reservations: Box<dyn RetainedOwnership>,
        reject_grant: RejectPrepared<G>,
    ) -> Box<Self> {
        let retained = reject_grant(grant, reservations);
        Box::new(Self {
            operation,
            binding,
            failure,
            cost,
            retained,
            directory_observation: None,
        })
    }
}

/// Native-only, move-only envelope: deliberately no Clone/Debug/serde.
/// Remote G must itself be move-only, non-serializable, and either omit Debug
/// or redact all secrets. Local G may be (). S3 G owns the exact AccessLease
/// and signing material under the selected fresh/root policy; HDFS G owns
/// this Slice's original-Binding NN credential; SFTP/FTP G owns vault-static
/// material. A grant supplies no body-read authority.
///
/// Ready may retain an idle protocol actor. Explicit rejection transfers its
/// remaining work through reject_grant; normal transfer does not call it.
/// Raw Rust Drop is not rejection and makes no Scheduler-visible settlement:
/// source-specific Drop may only stop and retain its original native owner.
/// The Core must keep driving preparation to rejection or begin/finish.
#[must_use = "reject a ready preparation explicitly or transfer it to begin"]
pub(crate) struct Prepared<G> {
    pub request: PreparationRequest,
    /// Set after pre-Slice reservations, BEFORE credential acquisition.
    pub started_at: Tick,
    pub generation: Option<Generation>,
    pub grant: G,
    /// Includes HDFS NN channel/permit and original aggregate-account owners.
    /// Transfer into begin and settlement; never release on a timer or hide
    /// pending work behind Drop. A pending task retains its payment until join;
    /// rejection returns its real owner through the selected policy below.
    pub reservations: Box<dyn RetainedOwnership>,
    pub preparation_cost: WorkCost,
    pub reject_grant: RejectPrepared<G>,
}

/// The single ownership transfer to begin. Generation is frozen in slice;
/// no method on the running operation may acquire/substitute another one.
/// Like Prepared, raw Drop does not invoke the rejection policy or publish a
/// settlement. The admitted operation takes over the original lifecycle.
#[must_use = "reject explicitly or transfer the original owners into an operation"]
pub(crate) struct PreparedOperation<G> {
    pub slice: OperationSlice,
    pub grant: G,
    pub reservations: Box<dyn RetainedOwnership>,
    pub preparation_cost: WorkCost,
    pub reject_grant: RejectPrepared<G>,
}

impl<G: Send + 'static> Prepared<G> {
    /// Freezes the original clock/budgets without renewing time after login.
    /// The caller/Driver still verifies now < deadline and the grant's exact
    /// Binding/Generation correlation before beginning actual source work.
    pub fn into_operation(self) -> PreparationResult<PreparedOperation<G>> {
        let deadlines = u64::try_from(self.request.limits.wall.as_millis())
            .ok()
            .and_then(|wall| self.started_at.0.checked_add(wall))
            .and_then(|deadline| {
                u64::try_from(self.request.cleanup.grace.as_millis())
                    .ok()
                    .and_then(|grace| deadline.checked_add(grace))
                    .map(|cleanup| (deadline, cleanup))
            });
        let Some((deadline, cleanup_deadline)) = deadlines else {
            return Err(PreparationFailure::rejecting(
                self.request.id,
                self.request.binding,
                failure(BrowserErrorCode::Limit),
                self.preparation_cost,
                self.grant,
                self.reservations,
                self.reject_grant,
            ));
        };
        let request = self.request;
        Ok(PreparedOperation {
            slice: OperationSlice {
                id: request.id,
                owner: request.owner,
                pass: request.pass,
                binding: request.binding,
                directory: request.directory,
                scope: request.scope,
                query: request.query,
                purpose: request.purpose,
                limits: request.limits,
                deadline: Tick(deadline),
                generation: self.generation,
                capability_epoch: request.capability_epoch,
                policy_epoch: request.policy_epoch,
                completion_rule: request.completion_rule,
                cleanup: CleanupAllowance {
                    calls: request.cleanup.calls,
                    bytes: request.cleanup.bytes,
                    tasks: request.cleanup.tasks,
                    deadline: Tick(cleanup_deadline),
                },
            },
            grant: self.grant,
            reservations: self.reservations,
            preparation_cost: self.preparation_cost,
            reject_grant: self.reject_grant,
        })
    }
}

impl<G: Send + 'static> PreparedOperation<G> {
    /// A begin admission failure preserves incurred cost and uses the same
    /// policy as an arithmetic rejection, including any unfinished owners.
    pub fn reject(self, failure: BrowserFailure) -> Box<PreparationFailure> {
        PreparationFailure::rejecting(
            self.slice.id,
            self.slice.binding,
            failure,
            self.preparation_cost,
            self.grant,
            self.reservations,
            self.reject_grant,
        )
    }

    /// Successful begin transfers the frozen slice and original owners without
    /// invoking rejection. Their existing operation/finish lifecycle takes over.
    pub fn into_parts(self) -> (OperationSlice, G, Box<dyn RetainedOwnership>, WorkCost) {
        (
            self.slice,
            self.grant,
            self.reservations,
            self.preparation_cost,
        )
    }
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

/// CR-1 registered completion profiles; private byte-string tags are forbidden.
pub(crate) mod completion_profiles {
    pub const LOCAL: u64 = 1;
    pub const S3: u64 = 2;
    pub const HDFS: u64 = 3;
    pub const SFTP_V3: u64 = 4;
    pub const FTPS_MLSD: u64 = 5;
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
    /// Maximum input at the network layer, including transport framing.
    pub reserved_input_bytes: u64,
}

/// Deliberately neither Clone nor Serialize. admit_request mints one for
/// EACH physical dispatch/retry; complete_request consumes it even on failure.
/// A Ticket is correlation/accounting, not a reusable credential or dispatch.
/// Authority allocates a unique id and registers all frozen facts before
/// returning it. Field visibility does not make a fabricated ticket valid:
/// completion atomically verifies the registry entry and consumes it once.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct DispatchTicket {
    pub id: DispatchId,
    pub authority: AuthorityId,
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
    /// None for batch/range evidence before per-entry projection. A probe or
    /// committed entry witness has Some of that entry's current generation;
    /// a batch never assigns one shared incarnation to all its entries.
    pub entry_generation: Option<ObservationGeneration>,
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
    pub qualification_reason: Option<BrowserQualificationReason>,
    /// Cumulative Pass omissions, including the rejected final response.
    pub omissions: OmissionCounts,
}

fn failure(code: BrowserErrorCode) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code,
        limiting_axis: None,
    }
}

impl BrowserErrorCode {
    /// Fixed recovery category, not retry authorization. Until WP-H2 native
    /// acceptance HDFS stays explicit/manual; source gates can further restrict
    /// it. OperationExpired is ONLY the Slice wall, not an attempt/KDC timeout.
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
            Self::UnsupportedPath
            | Self::HdfsErasureCoded
            | Self::HdfsEncryptionZone
            | Self::NotFound
            | Self::Cancelled => BrowserRecovery::Terminal,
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
    InvalidTicket(TicketRefusal),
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
/// A distinct authority-assigned id and frozen-facts registry prevent forged
/// or duplicate completion. Non-Clone and visible fields alone do not do so.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct CleanupTicket {
    pub id: CleanupDispatchId,
    pub authority: AuthorityId,
    pub operation: OperationId,
    pub action: CleanupAction,
    pub allowance: CleanupAllowance,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TicketRefusal {
    UnknownOrRetired,
    AlreadyConsumed,
    FrozenFactsMismatch,
}

/// Authority's private bounded ledger stores the originally registered facts;
/// it does not trust facts received back from a caller. Access and cleanup
/// use distinct id spaces. Retired ids are never reused in this process.
pub(crate) struct RegisteredTicket<T> {
    pub facts: T,
    pub consumed: bool,
}

/// Run under the authority lock, then mark consumed in the SAME critical
/// section. This pure check alone does not consume or release any ownership.
pub(crate) fn validate_registered_ticket<T: PartialEq>(
    registered: Option<&RegisteredTicket<T>>,
    presented: &T,
) -> Result<(), TicketRefusal> {
    let registered = registered.ok_or(TicketRefusal::UnknownOrRetired)?;
    if registered.facts != *presented {
        return Err(TicketRefusal::FrozenFactsMismatch);
    }
    if registered.consumed {
        return Err(TicketRefusal::AlreadyConsumed);
    }
    Ok(())
}

/// A short synchronous accounting seam; implementations lock only to reserve
/// or commit. No I/O under its lock. Completion first gates decoded results,
/// then WP2 checks current directory/query/evidence before projection commit.
pub(crate) trait OperationAuthority: Send + Sync {
    fn clock(&self) -> &dyn BrowserClock;
    fn admit_request(
        &self,
        operation: &OperationSlice,
        intent: RequestIntent,
    ) -> Result<DispatchTicket, BrowserFailure>;
    /// Validate an unconsumed physical request without consuming it or charging
    /// another request. Every intermediate stream delivery checks revoke, stop
    /// and the frozen deadline. Revoked streams cannot publish another batch.
    fn admit_delivery(&self, ticket: &DispatchTicket) -> Result<(), Box<RefusedResult>>;
    /// A completed local syscall/response may leave paid read-ahead in a
    /// continuation. Re-delivery in the new Slice requires a fresh operation
    /// fence, not a fictitious physical request. No ticket or rate credit is
    /// consumed. Implementations without this path refuse it by default.
    fn admit_retained_delivery(&self, _operation: &OperationSlice) -> Result<(), BrowserFailure> {
        Err(failure(BrowserErrorCode::UnsupportedPath))
    }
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
    /// Both completion methods validate authority/id/all frozen facts and
    /// consume the registered ticket atomically; invalid tickets never debit
    /// work twice, authorize publication or release the real pending owner.
    fn complete_cleanup(&self, ticket: CleanupTicket, cost: WorkCost) -> Result<(), TicketRefusal>;
    /// Called exactly once by the core, AFTER its projection decision. Drivers
    /// return their facts and original live owners; they never call this method.
    fn settle_operation(
        &self,
        operation: OperationId,
        facts: SettlementFacts,
        remaining: Option<Box<dyn RetainedOwnership>>,
    ) -> Settlement;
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
    /// Only this operation's committed evidence; later refusal/retirement does
    /// not erase it. A probe with no applied evidence is Refused, not the last
    /// enumeration's committed sequence. The core decides continuation before
    /// settling so resource transfer describes actual accepted ownership.
    pub projection: ProjectionSettlement,
    pub resources: ResourceSettlement,
    pub live: LiveResources,
    pub cost: WorkCost,
    pub omissions: OmissionCounts,
    pub capability: Option<CapabilityFinding>,
}

/// A Driver reports learned qualification facts, never mints CapabilityEpoch.
/// The core compares these with the retained declaration and advances its
/// process registry epoch before publishing changed qualification.
/// On adoption, old rows keep their original evidence as stale evidence.
/// A positive observation in the adopted epoch replaces the old incarnation
/// (including its identity/child witness); old-epoch replies are refused.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CapabilityFinding {
    pub enumeration: BrowserQualification,
    pub completion: BrowserQualification,
}

pub(crate) struct Settlement {
    pub operation: OperationId,
    pub facts: SettlementFacts,
    /// Ownership remains here if unsettled, or in a paid continuation. Zero
    /// counters/settled state must await actual release; no timer-based zero.
    pub remaining: Option<Box<dyn RetainedOwnership>>,
}

impl Settlement {
    pub fn unsettled(
        operation: OperationId,
        facts: SettlementFacts,
        remaining: Option<Box<dyn RetainedOwnership>>,
    ) -> Self {
        Self {
            operation,
            facts,
            remaining,
        }
    }
}

/// Authority-owned composition of original resource owners; no Driver merges
/// an already-settled authority result with its own private owner wrapper.
pub(crate) fn combine_owners(
    left: Option<Box<dyn RetainedOwnership>>,
    right: Option<Box<dyn RetainedOwnership>>,
) -> Option<Box<dyn RetainedOwnership>> {
    struct Pair(Box<dyn RetainedOwnership>, Box<dyn RetainedOwnership>);
    impl RetainedOwnership for Pair {
        fn live_resources(&self) -> LiveResources {
            let a = self.0.live_resources();
            let b = self.1.live_resources();
            LiveResources {
                bytes: a.bytes.saturating_add(b.bytes),
                file_descriptors: a.file_descriptors.saturating_add(b.file_descriptors),
                sockets: a.sockets.saturating_add(b.sockets),
                tasks: a.tasks.saturating_add(b.tasks),
                permits: a.permits.saturating_add(b.permits),
            }
        }
    }
    match (left, right) {
        (Some(a), Some(b)) => Some(Box::new(Pair(a, b))),
        (a, b) => a.or(b),
    }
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

impl OmissionCounts {
    pub fn add(&mut self, delta: Self) {
        self.unrepresentable = self.unrepresentable.saturating_add(delta.unrepresentable);
        self.client_skipped = self.client_skipped.saturating_add(delta.client_skipped);
        self.server_skipped = match (self.server_skipped, delta.server_skipped) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0).saturating_add(b.unwrap_or(0))),
        };
        self.known_truncated |= delta.known_truncated;
    }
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

/// One finite operation may probe several retained names in ONE directory.
/// Construct only after funding the input capacity/bytes under Policy.probes;
/// this count/identity check is not an allocator or a payment proof.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct NameBindingProbeBatch {
    probes: Vec<NameBindingProbe>,
}

impl NameBindingProbeBatch {
    pub fn new(probes: Vec<NameBindingProbe>, limits: ProbeLimits) -> Result<Self, BrowserFailure> {
        if probes.is_empty() || probes.len() > limits.per_operation.count {
            return Err(failure(BrowserErrorCode::Limit));
        }
        if probes
            .iter()
            .any(|probe| probe.directory != probes[0].directory)
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        let bytes = probes
            .capacity()
            .checked_mul(std::mem::size_of::<NameBindingProbe>())
            .and_then(|bytes| bytes.checked_add(std::mem::size_of::<Self>()))
            .and_then(|bytes| {
                probes.iter().try_fold(bytes, |bytes, probe| {
                    bytes
                        .checked_add(probe.directory.root.0.capacity())?
                        .checked_add(probe.directory.locator.capacity())?
                        .checked_add(probe.key.name.0.capacity())
                })
            })
            .ok_or_else(|| failure(BrowserErrorCode::Limit))?;
        if bytes > limits.per_operation.bytes {
            return Err(failure(BrowserErrorCode::Limit));
        }
        Ok(Self { probes })
    }

    pub fn probes(&self) -> &[NameBindingProbe] {
        &self.probes
    }

    pub fn scope(&self) -> NativeScope {
        NativeScope::NameBindings {
            keys: self.probes.iter().map(|probe| probe.key.clone()).collect(),
        }
    }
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
            && Some(self.probe.expected_observation) == current.entry_generation
            && self.evidence.entry_generation == current.entry_generation
            && self.probe.directory.directory_epoch == current.directory_epoch
            && self.evidence.directory_epoch == current.directory_epoch
            && self.evidence.capability_epoch == current.capability_epoch
            && current.interval.precedes(self.evidence.interval)
    }
}

/// HDFS adapter maps null, empty-name file status and UnresolvedPath here;
/// none is an empty directory. Child fileId changes invalidate descendants.
/// Its merged leaf first checks directory kind using location-free getFileInfo;
/// Host admission of that existing leaf call remains pending (#915).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum DirectoryObservation {
    Unchanged,
    /// This source exposes no cross-operation directory object identity.
    NotObservable,
    /// A known binding identity could not be checked (e.g. missing HDFS fileId).
    /// Retire/rebind; it supplies neither continuity nor absence evidence.
    IdentityUnverifiable {
        expected: NativeObjectIdentity,
    },
    ReplacedByNonDirectory,
    AbsentInAuthorizedView,
    RefusedPath,
    IdentityChanged {
        previous: NativeObjectIdentity,
        current: NativeObjectIdentity,
    },
}

impl DirectoryObservation {
    /// NotObservable is only admissible when the binding has no identity to
    /// validate. It never establishes identity continuity or absence evidence.
    pub fn admits(&self, binding: &DirectoryBinding) -> bool {
        matches!(self, Self::Unchanged)
            || (matches!(self, Self::NotObservable) && binding.expected_identity.is_none())
    }
}

pub(crate) struct NativeBatch {
    /// Ownership transfers to the core; retained capacity is paid until Drop.
    pub entries: Vec<NativeEntry>,
    pub scope: NativeScope,
    pub evidence: ObservationEvidence,
    pub basis: CompletenessBasis,
    /// Delta for this batch; End/failed/settled totals are authoritative.
    pub omissions: OmissionCounts,
    pub directory: DirectoryObservation,
    pub ownership: Box<dyn RetainedOwnership>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct BatchDemand {
    /// Native batch limits, independent of a UI window's requested rows.
    pub entries: usize,
    pub retained_bytes: usize,
    /// Idle budget beginning when a Batch returns; checked on the next next().
    /// The core runner also enforces it independently of poll via StopHandle.
    /// Only a fully handed-off, committed batch may retain continuation.
    /// If the core no longer polls it must stop through StopHandle.
    pub backpressure_budget: Duration,
}

pub(crate) enum EnumerationStart<C> {
    Beginning,
    Continuation(C),
    /// S3 only when the endpoint supports it. HDFS never accepts caller raw
    /// markers; future interval re-listing needs an owner-approved native cursor.
    StartAfter(RawKey),
}

pub(crate) enum NamespaceWork<C> {
    Enumerate(EnumerationStart<C>),
    Probes(NameBindingProbeBatch),
}

/// HDFS begin must call this gate. The original traversal's one-use leaf
/// cursors stay INSIDE the operation (next); no continuation escapes finish
/// into another Slice. A new Slice starts again, for exactly one directory.
pub(crate) fn validate_hdfs_begin<C>(
    scope: &NativeScope,
    work: &NamespaceWork<C>,
) -> Result<(), BrowserFailure> {
    if scope != &NativeScope::Directory {
        return Err(failure(BrowserErrorCode::UnsupportedPath));
    }
    match work {
        NamespaceWork::Enumerate(EnumerationStart::Beginning) => Ok(()),
        _ => Err(failure(BrowserErrorCode::UnsupportedPath)),
    }
}

/// Required HDFS declaration until cohort qualification AND an owner-approved
/// cursor revision change its guide. This grants no Host RPC admission.
pub(crate) fn validate_hdfs_capabilities(
    traits: &SourceTraits,
    relocation: BrowserRelocation,
) -> Result<(), BrowserFailure> {
    if traits.endpoint != EndpointKind::Hdfs
        || traits.comparator.value != Some(BrowserComparator::JavaSignedBytes)
        || traits.completion_rule != CompletionRule::HdfsGenerationClamped
        || traits.continuation.value != Some(CrossOperationContinuation::RestartOnly)
        || traits.positioning.value != Some(Positioning::ForwardOnly)
        || traits.probe.value != Some(ProbeSupport::RangeRelisting)
        || traits.probe.qualification.application != BrowserQualificationState::NotQualified
        || relocation != BrowserRelocation::RestartTraversal
    {
        return Err(failure(BrowserErrorCode::UnsupportedPath));
    }
    Ok(())
}

pub(crate) enum DriverStep {
    Batch(NativeBatch),
    Probe {
        result: NameBindingProbeResult,
        ownership: Box<dyn RetainedOwnership>,
    },
    Directory(DirectoryObservation),
    Capability(CapabilityFinding),
    /// Terminal for a probe batch; not EnumerationEndEvidence or completeness.
    ProbesFinished {
        completed: usize,
    },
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
    /// Unsettled Driver facts/owners. Projection stays Pending until the core
    /// calls authority.settle_operation exactly once after deciding publication.
    pub settlement: Settlement,
    /// Driver-specific owned value; NEVER serde or a ViewCursor. Token/name
    /// continuation binds directory/query/capability; handle/stream remains
    /// original-owner scoped and must carry payment for retained resources.
    /// Core-refused Batch/Probe delivery vetoes transfer even if finish proposes
    /// a checkpoint; the Pass then requires restart from its beginning.
    pub continuation: Option<C>,
}

pub(crate) trait StopHandle: Clone + Send + Sync + 'static {
    /// Immediate local stop request; does not claim that real work has exited.
    fn request_stop(&self, reason: StopReason);
    /// Optional diagnostic for independent runners; absence is treated as a
    /// hard cancellation, never inferred to be a transferable pause.
    fn reason(&self) -> Option<StopReason> {
        None
    }
}

/// Static dispatch, intentionally NOT object-safe: first-stage private enum
/// adapters need no dynamic plugin/boxed-future API. Owned batches and a
/// source-specific Continuation preserve token/handle/stream distinctions.
/// prepare owns authorization preparation, using the same original Binding and
/// stopped/paid lifecycle as source work. HDFS reserves an NN channel FIRST
/// (background at most one, never the last free), starts the Slice clock, then
/// gets fresh NN credentials; KDC timeout is EndpointUnavailable, authentication
/// rejection Unauthorized. S3 honors FreshPerOperation (D2) or its transitional
/// MountedRootGeneration. SFTP/FTP use only approved vault-static material;
/// Local needs no credential. Preparation failure returns cumulative cost and
/// original Binding correlation plus any still-paid owner in PreparationFailure.
/// The core records the cost (including failed KDC work) and transfers that
/// owner into the original endpoint's quarantine; no failure refunds work.
/// Never drop a pending prepare future: signal stop and poll to completion.
/// prepare rejects an inadmissible scope before acquisition. begin does no I/O,
/// verifies grant/Slice correlation and takes both grant and
/// reservations from PreparedOperation, using a clone of the SAME stop handle
/// used for prepare. next cannot replace the Generation.
/// All Driver entry points borrow shared state: the core owns Arc<D> clones in
/// separate async tasks, so a pending prepare never needs an exclusive lock
/// before another operation can begin. Per-operation mutation belongs to the
/// returned Operation; any Driver interior lock is short and never spans await.
pub(crate) trait NamespaceDriver: Send + Sync {
    type Grant: Send + 'static;
    type Stop: StopHandle;
    type Continuation: Send + 'static;
    type Operation: NamespaceOperation<Continuation = Self::Continuation, Stop = Self::Stop>;

    /// Pure, synchronous and no I/O; checks LocatorLimits before allocation.
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure>;

    /// Native-only locator for recognition/Open. Sources must opt in for
    /// files; this default retains the directory-only contract.
    fn entry_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.child_locator(parent, entry)
    }

    /// Cached Local ancestry evidence for descriptor-relative recognition and
    /// Open. The core prepays the bounded copy; this never performs source I/O.
    fn local_directory_witness(
        &self,
        _directory: &DirectoryBinding,
    ) -> Option<prisena_format_plugin_host::root_handle::DirectoryWitness> {
        None
    }

    /// Cached facts scoped to this directory/volume; unknown facts stay Unknown.
    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure>;
    /// Create before reserving a channel or beginning credential/KDC work.
    fn new_stop_handle(&self, operation: OperationId) -> Self::Stop;
    fn prepare(
        &self,
        request: PreparationRequest,
        stop: Self::Stop,
    ) -> impl Future<Output = PreparationResult<Prepared<Self::Grant>>> + Send;
    fn begin(
        &self,
        prepared: PreparedOperation<Self::Grant>,
        work: NamespaceWork<Self::Continuation>,
        stop: Self::Stop,
        authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Self::Operation>;
}

/// Async network adapters await directly; Local offloads blocking syscalls to
/// an owned blocking worker. Its join/payment survives cancellation. Polling
/// next exclusively borrows protocol state; the separately cloned stop handle
/// never borrows this operation. Every terminal step still requires finish.
/// next is NOT cancel-safe: the core must never discard a pending future
/// (including through select/timeout). Request stop through StopHandle, continue
/// polling it and any bounded follow-up next steps to End/ProbesFinished/
/// Failed/Stopped, THEN call finish. Draining/quarantine retain original owners.
pub(crate) trait NamespaceOperation: Send + Sized {
    type Continuation: Send + 'static;
    type Stop: StopHandle;

    fn stop_handle(&self) -> Self::Stop;
    fn next(&mut self, demand: BatchDemand) -> impl Future<Output = DriverStep> + Send;
    /// Only Partial { restart_required: false, .. } requests continuation
    /// transfer. Capacity/Deadline stops may pause at a complete Batch boundary;
    /// Cancelled/OwnerReleased/Revoked/Rebinding refuse transfer and release.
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
    /// Dirty-interest extent only, never enumeration coverage or read authority.
    pub extent: HintInvalidationExtent,
    pub reason: InvalidationReason,
    pub checkpoint: SourceCheckpoint,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HintInvalidationExtent {
    Directory,
    /// Only already-observed descendants, processed under the bounded dirty
    /// queue. It never asks an adapter to discover/read an unobserved subtree.
    ObservedSubtree,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SubtreeHintBounds {
    /// Frozen from BrowserPolicy locator/observed-directory bounds, not new
    /// defaults. Over-limit native notifications coalesce to root invalidation.
    pub max_depth: usize,
    pub max_relative_path_bytes: usize,
    pub max_observed_directories: usize,
}

/// Native raw components relative to the watched root. No normalization,
/// symlink resolution, lookup authority or persisted cursor is implied.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct HintPath(Vec<RawName>);

impl HintPath {
    /// Producer checks lengths/funds storage before constructing the buffers.
    pub fn new(
        components: Vec<RawName>,
        bounds: SubtreeHintBounds,
    ) -> Result<Self, BrowserFailure> {
        let path = Self(components);
        path.validate(bounds)?;
        Ok(path)
    }

    fn validate(&self, bounds: SubtreeHintBounds) -> Result<(), BrowserFailure> {
        if self.0.len() > bounds.max_depth {
            return Err(failure(BrowserErrorCode::Limit));
        }
        let mut bytes = self.0.len().saturating_sub(1); // separators
        for name in &self.0 {
            let name = name.bytes();
            if name.is_empty()
                || matches!(name, b"." | b"..")
                || name.contains(&b'/')
                || name.contains(&0)
            {
                return Err(failure(BrowserErrorCode::UnsupportedPath));
            }
            bytes = bytes
                .checked_add(name.len())
                .ok_or_else(|| failure(BrowserErrorCode::Limit))?;
        }
        if bytes > bounds.max_relative_path_bytes {
            return Err(failure(BrowserErrorCode::Limit));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ChangeHintScope {
    Directory {
        directory: DirectoryBinding,
    },
    /// One stream for one active owner/Root binding, including a bounded
    /// subtree rooted there. Interest changes update the core's mapping set,
    /// not the OS stream. Recursive OS notifications confer no recursive IO.
    Subtree {
        root: DirectoryBinding,
        bounds: SubtreeHintBounds,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SubtreeHint {
    pub root: DirectoryBinding,
    pub relative_path: HintPath,
    pub extent: HintInvalidationExtent,
    pub reason: InvalidationReason,
    pub checkpoint: SourceCheckpoint,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ChangeHint {
    Directory(SourceInvalidation),
    Subtree(SubtreeHint),
}

/// A bounded current-interest map, not a filesystem index. The core keeps
/// only current bindings, deduplicated by relative path, under its existing
/// resident/pinned directory budget. Changing it does not restart the watcher.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ObservedHintDirectory {
    pub watched_root_epoch: DirectoryBindingEpoch,
    pub directory: DirectoryBinding,
    pub relative_path: HintPath,
}

/// Where one routed hint lands. FSEvents may name a directory whose contents
/// changed or the item itself (deleted, renamed, replaced), so a path that is
/// itself an observed directory also dirties the observed directory whose
/// listing contains it; otherwise the parent would learn of the change only
/// after the child's re-list. Both stay dirty markers, never coverage.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RoutedHint {
    pub target: SourceInvalidation,
    pub containing: Option<SourceInvalidation>,
}

/// Call only after checking the watch's owner/Root epoch is still current.
/// Exact component-prefix matching picks the deepest observed directory; no
/// match conservatively dirties the root. Spelling/normalization uncertainty
/// falls back to an ancestor, never a new name binding. Overflow, root change,
/// checkpoint loss, wake and watcher failure invalidate the whole observed
/// subtree. On mapping/queue capacity failure the core keeps ONE root-dirty
/// marker, then walks only its bounded current interests under scheduler
/// budgets; it neither allocates one task per source entry nor claims coverage.
pub(crate) fn route_subtree_hint(
    hint: &SubtreeHint,
    observed: &[ObservedHintDirectory],
    bounds: SubtreeHintBounds,
) -> Result<RoutedHint, BrowserFailure> {
    hint.relative_path.validate(bounds)?;
    if observed.len() > bounds.max_observed_directories {
        return Err(failure(BrowserErrorCode::Limit));
    }
    let root_wide = hint.reason != InvalidationReason::Changed;
    // Deepest observed directory at or above the path, and the deepest one
    // strictly above it (the listing that contains an observed directory).
    let mut target = (&hint.root, 0);
    let mut containing = (&hint.root, 0);
    for candidate in observed {
        candidate.relative_path.validate(bounds)?;
        let depth = candidate.relative_path.0.len();
        if root_wide
            || candidate.watched_root_epoch != hint.root.directory_epoch
            || candidate.directory.owner != hint.root.owner
            || candidate.directory.root != hint.root.root
            || candidate.directory.mount_epoch != hint.root.mount_epoch
            || !hint.relative_path.0.starts_with(&candidate.relative_path.0)
        {
            continue;
        }
        if depth > target.1 {
            target = (&candidate.directory, depth);
        }
        if depth < hint.relative_path.0.len() && depth > containing.1 {
            containing = (&candidate.directory, depth);
        }
    }
    let invalidation = |directory: &DirectoryBinding, extent| SourceInvalidation {
        directory: directory.clone(),
        scope: NativeScope::Directory,
        extent,
        reason: hint.reason,
        checkpoint: hint.checkpoint.clone(),
    };
    let extent = if root_wide {
        HintInvalidationExtent::ObservedSubtree
    } else {
        hint.extent
    };
    let names_observed_directory = target.1 > 0 && target.1 == hint.relative_path.0.len();
    Ok(RoutedHint {
        target: invalidation(target.0, extent),
        // Only the containing listing's entry changed; its other observed
        // descendants keep their own state even when the hint's extent is a
        // whole subtree.
        containing: names_observed_directory
            .then(|| invalidation(containing.0, HintInvalidationExtent::Directory)),
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ChangeHintRequest {
    pub watch: OperationId,
    pub scope: ChangeHintScope,
    pub capability_epoch: CapabilityEpoch,
    pub limits: ChangeHintLimits,
    pub startup_deadline: Tick,
}

/// Already funded capacity; overflow is coalesced into a bounded scope
/// invalidation (Overflow), never silently discarded. RootChanged and
/// CheckpointExpired are explicit SourceInvalidation reasons.
pub(crate) struct ChangeHintBatch {
    pub hints: Vec<ChangeHint>,
    pub ownership: Box<dyn RetainedOwnership>,
}

impl ChangeHintBatch {
    pub fn validate(&self, limits: ChangeHintLimits) -> Result<(), BrowserFailure> {
        if self.hints.len() > limits.batch.count
            || self.ownership.live_resources().bytes > limits.batch.bytes as u64
        {
            return Err(failure(BrowserErrorCode::Limit));
        }
        Ok(())
    }
}

pub(crate) enum ChangeHintStep {
    Batch(ChangeHintBatch),
    /// Flush only drains the source's latency buffer. It neither covers
    /// not-yet-delivered/dropped kernel events nor proves caught-up or a barrier.
    FlushCompleted {
        id: FlushId,
        receipt: SourceCheckpoint,
    },
    Failed(BrowserFailure),
    Stopped,
}

pub(crate) trait ChangeHintControl: StopHandle {
    /// Nonblocking bounded control queue, callable while next is borrowed.
    /// At most ChangeHintLimits.pending_flushes requests may be outstanding.
    fn request_flush(&self, id: FlushId) -> Result<(), BrowserFailure>;
}

/// Optional source of hints only, with no source-read or credential authority.
/// Local subscribe returns only after FSEventStreamStart succeeds; SinceNow
/// supplies no HistoryDone sentinel. Stop/flush control exists during startup.
/// Like Driver preparation, startup must be stopped and polled to completion,
/// never cancelled by dropping its future. WP1 can implement the same seam.
/// Startup failure reports actual cost and retained owners in PreparationFailure.
/// subscribe and control creation both use &self, so Arc<S> needs no write lock
/// while another subscription starts; state mutation lives in each Subscription.
pub(crate) trait ChangeHintSource: Send + Sync {
    type Control: ChangeHintControl;
    type Subscription: ChangeHintSubscription<Control = Self::Control>;
    fn new_control(&self, watch: OperationId) -> Self::Control;
    fn subscribe(
        &self,
        request: ChangeHintRequest,
        control: Self::Control,
    ) -> impl Future<Output = PreparationResult<Self::Subscription>> + Send;
}

pub(crate) trait ChangeHintSubscription: Send + Sized {
    type Control: ChangeHintControl;
    fn control(&self) -> Self::Control;
    /// Same non-cancel-safe polling rule as NamespaceOperation::next.
    fn next(&mut self) -> impl Future<Output = ChangeHintStep> + Send;
    fn finish(self) -> impl Future<Output = Settlement> + Send;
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
pub(crate) struct StatusDeliveryState {
    pub stream_epoch: u64,
    pub last_event: u64,
    /// Unchanged between Begin and End/Complete; may name the retained old
    /// epoch during reset. Status never advances this content version.
    pub committed_view: Option<BrowserViewVersion>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StatusRefusal {
    WrongEpoch,
    SequenceGap,
    WrongCommittedView,
}

pub(crate) fn validate_status_target(
    state: StatusDeliveryState,
    event_epoch: u64,
    sequence: u64,
    described_view: Option<BrowserViewVersion>,
) -> Result<(), StatusRefusal> {
    if event_epoch != state.stream_epoch {
        return Err(StatusRefusal::WrongEpoch);
    }
    if sequence > MAX_BROWSER_SEQUENCE || state.last_event.checked_add(1) != Some(sequence) {
        return Err(StatusRefusal::SequenceGap);
    }
    if described_view != state.committed_view {
        return Err(StatusRefusal::WrongCommittedView);
    }
    Ok(())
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

impl RequestSequenceDecision {
    /// One exhaustive wire mapping; acceptance/replay are not refusals.
    pub fn refusal(self) -> Option<BrowserCommandRefusal> {
        match self {
            Self::Accept | Self::Replay => None,
            Self::PayloadConflict => Some(BrowserCommandRefusal::PayloadConflict),
            Self::RetryWindowExpired => Some(BrowserCommandRefusal::RetryWindowExpired),
            Self::OutOfOrder { expected } => Some(BrowserCommandRefusal::SequenceOutOfOrder {
                expected_sequence: expected,
            }),
            Self::SequenceExhausted => Some(BrowserCommandRefusal::SequenceExhausted),
        }
    }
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
    if request > MAX_BROWSER_SEQUENCE {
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

/// D4 selects AwaitGesture, including roots still visible when
/// edited. Configuration restore is NotActivated; native document reload
/// retires leases but does not un-activate an already active process Root.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RebindingActivationPolicy {
    AwaitGesture,
    ReactivatePreviouslyVisible,
}

pub(crate) const BROWSER_POLICY_VERSION: u32 = 1;

/// PendingD8 is not zero, unlimited or an accepted cap. proposed_v1 explicitly
/// selects runnable proposals pending owner review; it is never an implicit fallback.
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
    /// ADR-0239 repair proposal, pending owner review; no scheduler slot until confirmation.
    pub unconfirmed_per_owner: usize,
    pub confirmation_timeout: Duration,
    pub event: CountAndBytes,
    pub in_flight: CountAndBytes,
    /// Retained projection rows/bytes awaiting ACK, NOT event envelopes.
    /// Must cover ui_window.count even when one window spans several events.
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
pub(crate) struct ProbeLimits {
    pub per_operation: CountAndBytes,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ChangeHintLimits {
    pub batch: CountAndBytes,
    pub pending_flushes: usize,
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
    /// Separate per-binding window for both credential acquisitions and login
    /// attempts. It must not reset with the physical-request rate window.
    pub credential_interval: Duration,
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

/// Versioned policy; proposed_v1 supplies reviewable D8 proposals. HDFS values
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
    pub probes: PolicyValue<ProbeLimits>,
    pub change_hints: PolicyValue<ChangeHintLimits>,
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
            probes: PolicyValue::PendingD8,
            change_hints: PolicyValue::PendingD8,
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
    pub const ROOT_CURSORS: usize = 1_024;
    pub const ROOT_CACHED_DIRECTORIES: usize = 256;
    pub const LOCAL_SCANNED_PER_DIRECTORY: usize = 10_000;
    pub const LOCAL_VISIBLE_PER_DIRECTORY: usize = 5_000;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct HdfsDiscoveryCeilings {
    pub wall: Duration,
    pub batches: u32,
    pub attempts: u32,
    pub attempts_per_logical_call: u32,
    pub socket_bytes: u64,
    pub statuses_per_batch: usize,
    pub frame_bytes: usize,
    pub decoded_bytes: usize,
    pub public_page_rows: usize,
    pub connect: Duration,
    pub attempt: Duration,
    pub cleanup_grace: Duration,
    pub inspected_per_traversal: usize,
    pub visible_per_directory: usize,
    pub cursors_per_root: usize,
    pub cached_directories_per_root: usize,
    pub entries_per_root: usize,
    pub retained_host_discovery_bytes: usize,
}

/// Verbatim ceilings from docs/HDFS_REMOTE_READING.md §§First policy ceilings,
/// Discovery and cursor ownership (2026-10-29, #915). The retry row supplies
/// 3 attempts/logical call; the Application aggregate row supplies retained
/// Host discovery's 32 MiB share. No DN access; queued time/auth/retries
/// are inside wall. The browser scheduler reserves before Slice creation;
/// actual work still uses the original HDFS aggregate child account. Background
/// uses at most one NN channel and never the last; these are not extra credits.
pub(crate) const HDFS_DISCOVERY_CEILINGS: HdfsDiscoveryCeilings = HdfsDiscoveryCeilings {
    wall: Duration::from_secs(15),
    batches: 64,
    attempts: 192,
    attempts_per_logical_call: 3,
    socket_bytes: 64 * 1024 * 1024,
    statuses_per_batch: 4_096,
    frame_bytes: 8 * 1024 * 1024,
    decoded_bytes: 16 * 1024 * 1024,
    public_page_rows: 500,
    connect: Duration::from_secs(5),
    attempt: Duration::from_secs(15),
    cleanup_grace: Duration::from_secs(5),
    inspected_per_traversal: 10_000,
    visible_per_directory: 5_000,
    cursors_per_root: 1_024,
    cached_directories_per_root: 256,
    entries_per_root: 20_000,
    retained_host_discovery_bytes: 32 * 1024 * 1024,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdfs_file_layout_refusals_are_terminal() {
        for code in [
            BrowserErrorCode::HdfsErasureCoded,
            BrowserErrorCode::HdfsEncryptionZone,
        ] {
            assert_eq!(code.recovery(), BrowserRecovery::Terminal);
        }
    }
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

    fn fixture_directory() -> DirectoryBinding {
        DirectoryBinding {
            expected_identity: None,
            owner: NativeOwner {
                window: OwnerId(1),
                document: OwnerDocumentEpoch(1),
            },
            root: BrowserRootId("root".into()),
            mount_epoch: MountAuthorityEpoch(1),
            directory_epoch: DirectoryBindingEpoch::after(0).unwrap(),
            locator: b"directory".to_vec(),
        }
    }

    fn fixture_probe(name: &[u8]) -> NameBindingProbe {
        NameBindingProbe {
            directory: fixture_directory(),
            key: RawKey {
                name: RawName::new(name.to_vec(), 20).unwrap(),
                comparator: BrowserComparator::NoGlobalOrder,
                facet: BrowserFacet::Name,
            },
            kind: ProbeKind::ExactName,
            expected_observation: ObservationGeneration(1),
        }
    }

    struct TestOwnership {
        bytes: u64,
        drops: Arc<AtomicUsize>,
    }

    impl RetainedOwnership for TestOwnership {
        fn live_resources(&self) -> LiveResources {
            LiveResources {
                bytes: self.bytes,
                permits: 1,
                ..LiveResources::default()
            }
        }
    }

    impl Drop for TestOwnership {
        fn drop(&mut self) {
            self.drops.fetch_add(1, AtomicOrdering::SeqCst);
        }
    }

    #[derive(Clone)]
    struct ConcurrentStop(tokio::sync::watch::Sender<bool>);

    impl StopHandle for ConcurrentStop {
        fn request_stop(&self, _: StopReason) {
            self.0.send_replace(true);
        }
    }

    struct ConcurrentDriver {
        reservation_waiting: tokio::sync::Notify,
        drops: Arc<AtomicUsize>,
    }

    struct ConcurrentOperation {
        prepared: PreparedOperation<()>,
        stop: ConcurrentStop,
    }

    impl NamespaceDriver for ConcurrentDriver {
        type Grant = ();
        type Stop = ConcurrentStop;
        type Continuation = ();
        type Operation = ConcurrentOperation;

        fn child_locator(
            &self,
            parent: &DirectoryBinding,
            entry: &NativeEntry,
        ) -> Result<BoundedLocator, BrowserFailure> {
            path_child_locator(
                parent,
                entry,
                LocatorLimits {
                    raw_name_bytes: 4096,
                    locator_bytes: 4096,
                    metadata_bytes: 4096,
                    depth: 256,
                },
            )
        }
        fn source_traits(&self, _: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
            Ok(hdfs_traits())
        }

        fn new_stop_handle(&self, _: OperationId) -> Self::Stop {
            ConcurrentStop(tokio::sync::watch::channel(false).0)
        }

        async fn prepare(
            &self,
            request: PreparationRequest,
            stop: Self::Stop,
        ) -> PreparationResult<Prepared<Self::Grant>> {
            if request.id == OperationId(2) {
                // No reservation will become available. Only stop completes it.
                let mut cancelled = stop.0.subscribe();
                self.reservation_waiting.notify_one();
                cancelled.wait_for(|stopped| *stopped).await.unwrap();
                return Err(Box::new(PreparationFailure {
                    directory_observation: None,
                    operation: request.id,
                    binding: request.binding,
                    failure: failure(BrowserErrorCode::Cancelled),
                    cost: WorkCost::default(),
                    retained: None,
                }));
            }
            if request.id == OperationId(3) {
                return Err(Box::new(PreparationFailure {
                    directory_observation: None,
                    operation: request.id,
                    binding: request.binding,
                    failure: failure(BrowserErrorCode::EndpointUnavailable),
                    cost: WorkCost {
                        authentications: 1,
                        physical_attempts: 1,
                        source_bytes: 12,
                        ..WorkCost::default()
                    },
                    retained: Some(Box::new(TestOwnership {
                        bytes: 64,
                        drops: Arc::clone(&self.drops),
                    })),
                }));
            }
            Ok(Prepared {
                reject_grant: crate::workspace_browser::contract::release_idle_prepared,
                request,
                started_at: Tick(100),
                generation: None,
                grant: (),
                reservations: Box::new(TestOwnership {
                    bytes: 64,
                    drops: Arc::clone(&self.drops),
                }),
                preparation_cost: WorkCost::default(),
            })
        }

        fn begin(
            &self,
            prepared: PreparedOperation<Self::Grant>,
            _: NamespaceWork<()>,
            stop: Self::Stop,
            _: Arc<dyn OperationAuthority>,
        ) -> PreparationResult<Self::Operation> {
            Ok(ConcurrentOperation { prepared, stop })
        }
    }

    impl NamespaceOperation for ConcurrentOperation {
        type Continuation = ();
        type Stop = ConcurrentStop;
        fn stop_handle(&self) -> Self::Stop {
            self.stop.clone()
        }
        async fn next(&mut self, _: BatchDemand) -> DriverStep {
            if *self.stop.0.borrow() {
                DriverStep::Stopped
            } else {
                DriverStep::End(end(CompletenessBasis::ServerReported))
            }
        }
        async fn finish(self, _: FinishReason) -> DriverSettlement<()> {
            let operation = self.prepared.slice.id;
            drop(self.prepared);
            DriverSettlement {
                settlement: Settlement {
                    operation,
                    facts: SettlementFacts {
                        omissions: Default::default(),
                        capability: None,
                        enumeration: None,
                        projection: ProjectionSettlement::Refused,
                        resources: ResourceSettlement::Released,
                        live: LiveResources::default(),
                        cost: WorkCost::default(),
                    },
                    remaining: None,
                },
                continuation: None,
            }
        }
    }

    impl ChangeHintControl for ConcurrentStop {
        fn request_flush(&self, _: FlushId) -> Result<(), BrowserFailure> {
            Err(failure(BrowserErrorCode::UnsupportedPath))
        }
    }

    // This fixture exercises startup failure only; it cannot produce a live
    // subscription. No unreachable runtime placeholders are needed.
    enum FailedStartupSubscription {}

    impl ChangeHintSubscription for FailedStartupSubscription {
        type Control = ConcurrentStop;
        fn control(&self) -> Self::Control {
            match *self {}
        }
        async fn next(&mut self) -> ChangeHintStep {
            match *self {}
        }
        async fn finish(self) -> Settlement {
            match self {}
        }
    }

    impl ChangeHintSource for ConcurrentDriver {
        type Control = ConcurrentStop;
        type Subscription = FailedStartupSubscription;
        fn new_control(&self, watch: OperationId) -> Self::Control {
            self.new_stop_handle(watch)
        }
        async fn subscribe(
            &self,
            request: ChangeHintRequest,
            _: Self::Control,
        ) -> PreparationResult<Self::Subscription> {
            Err(Box::new(PreparationFailure {
                directory_observation: None,
                operation: request.watch,
                binding: None,
                failure: failure(BrowserErrorCode::EndpointUnavailable),
                cost: WorkCost {
                    cleanup_calls: 1,
                    ..WorkCost::default()
                },
                retained: Some(Box::new(TestOwnership {
                    bytes: 64,
                    drops: Arc::clone(&self.drops),
                })),
            }))
        }
    }

    struct NoDispatchAuthority;

    impl OperationAuthority for NoDispatchAuthority {
        fn clock(&self) -> &dyn BrowserClock {
            &MonotonicBrowserClock
        }
        fn admit_delivery(&self, t: &DispatchTicket) -> Result<(), Box<RefusedResult>> {
            Err(Box::new(RefusedResult {
                operation: t.operation,
                dispatch: t.id,
                failure: failure(BrowserErrorCode::Protocol),
                cost: WorkCost::default(),
            }))
        }
        fn admit_request(
            &self,
            _: &OperationSlice,
            _: RequestIntent,
        ) -> Result<DispatchTicket, BrowserFailure> {
            Err(failure(BrowserErrorCode::UnsupportedPath))
        }
        fn complete_request(&self, _: DispatchTicket, _: RequestOutcome) -> CompletionDecision {
            CompletionDecision::InvalidTicket(TicketRefusal::UnknownOrRetired)
        }
        fn admit_cleanup(
            &self,
            _: OperationId,
            _: CleanupAction,
        ) -> Result<CleanupTicket, BrowserFailure> {
            Err(failure(BrowserErrorCode::UnsupportedPath))
        }
        fn complete_cleanup(&self, _: CleanupTicket, _: WorkCost) -> Result<(), TicketRefusal> {
            Err(TicketRefusal::UnknownOrRetired)
        }
        fn settle_operation(
            &self,
            operation: OperationId,
            facts: SettlementFacts,
            remaining: Option<Box<dyn RetainedOwnership>>,
        ) -> Settlement {
            Settlement {
                operation,
                facts,
                remaining,
            }
        }
    }

    #[tokio::test]
    async fn shared_driver_begins_and_advances_while_another_prepare_waits() {
        let drops = Arc::new(AtomicUsize::new(0));
        let driver = Arc::new(ConcurrentDriver {
            reservation_waiting: tokio::sync::Notify::new(),
            drops: Arc::clone(&drops),
        });
        let background_stop = driver.new_stop_handle(OperationId(2));
        let background = tokio::spawn({
            let driver = Arc::clone(&driver);
            let stop = background_stop.clone();
            async move { driver.prepare(fixture_preparation_request(2), stop).await }
        });
        driver.reservation_waiting.notified().await;
        let mut foreground = tokio::spawn({
            let driver = Arc::clone(&driver);
            async move {
                let stop = driver.new_stop_handle(OperationId(1));
                let prepared = driver
                    .prepare(fixture_preparation_request(1), stop.clone())
                    .await
                    .unwrap();
                let mut operation = driver
                    .begin(
                        prepared.into_operation().unwrap(),
                        NamespaceWork::Enumerate(EnumerationStart::Beginning),
                        stop,
                        Arc::new(NoDispatchAuthority),
                    )
                    .unwrap();
                let step = operation
                    .next(BatchDemand {
                        entries: 1,
                        retained_bytes: 64,
                        backpressure_budget: std::time::Duration::from_millis(200),
                    })
                    .await;
                assert!(matches!(step, DriverStep::End(_)));
                operation.finish(FinishReason::End).await;
            }
        });
        // Watchdog only, not a performance target. The background has no wake
        // path until stopped below; it must not gate the foreground's lifetime.
        let completed = tokio::time::timeout(Duration::from_secs(1), &mut foreground).await;
        assert!(!background.is_finished());
        background_stop.request_stop(StopReason::Cancelled);
        let background_result = background.await.unwrap();
        assert!(matches!(
            background_result,
            Err(error) if error.failure.code == BrowserErrorCode::Cancelled
        ));
        completed
            .expect("foreground blocked behind an unrelated reservation")
            .unwrap();
        assert_eq!(drops.load(AtomicOrdering::SeqCst), 1);
    }

    #[tokio::test]
    async fn failed_acquisition_and_watch_startup_return_cost_and_paid_owners() {
        let drops = Arc::new(AtomicUsize::new(0));
        let driver = Arc::new(ConcurrentDriver {
            reservation_waiting: tokio::sync::Notify::new(),
            drops: Arc::clone(&drops),
        });
        let mut request = fixture_preparation_request(3);
        request.binding = Some(BindingRevision {
            connection: "connection".into(),
            revision: "revision".into(),
            binding: "binding".into(),
            endpoint: "endpoint".into(),
            trust_epoch: 1,
        });
        let expected_binding = request.binding.clone();
        let error = driver
            .prepare(request, driver.new_stop_handle(OperationId(3)))
            .await
            .err()
            .unwrap();
        assert_eq!(error.operation, OperationId(3));
        assert_eq!(error.binding, expected_binding);
        assert_eq!(error.cost.authentications, 1);
        assert_eq!(error.cost.physical_attempts, 1);
        assert_eq!(error.retained.as_ref().unwrap().live_resources().permits, 1);
        assert_eq!(drops.load(AtomicOrdering::SeqCst), 0);
        drop(error);
        assert_eq!(drops.load(AtomicOrdering::SeqCst), 1);

        let request = ChangeHintRequest {
            watch: OperationId(4),
            scope: ChangeHintScope::Directory {
                directory: fixture_directory(),
            },
            capability_epoch: CapabilityEpoch(1),
            limits: ChangeHintLimits {
                batch: CountAndBytes {
                    count: 1,
                    bytes: 64,
                },
                pending_flushes: 1,
            },
            startup_deadline: Tick(100),
        };
        let error = driver
            .subscribe(request, driver.new_control(OperationId(4)))
            .await
            .err()
            .unwrap();
        assert_eq!(error.operation, OperationId(4));
        assert_eq!(error.cost.cleanup_calls, 1);
        assert!(error.retained.is_some());
        assert_eq!(drops.load(AtomicOrdering::SeqCst), 1);
        drop(error);
        assert_eq!(drops.load(AtomicOrdering::SeqCst), 2);
    }

    #[test]
    fn post_acquisition_rejections_keep_the_cost_and_release_idle_owners_at_once() {
        struct Grant {
            drops: Arc<AtomicUsize>,
            _not_sync: std::cell::Cell<u8>,
        }
        impl Drop for Grant {
            fn drop(&mut self) {
                self.drops.fetch_add(1, AtomicOrdering::SeqCst);
            }
        }
        for overflow in [true, false] {
            let drops = Arc::new(AtomicUsize::new(0));
            let grant_drops = Arc::new(AtomicUsize::new(0));
            let prepared = Prepared {
                reject_grant: crate::workspace_browser::contract::release_idle_prepared,
                request: fixture_preparation_request(1),
                started_at: if overflow { Tick(u64::MAX) } else { Tick(100) },
                generation: None,
                grant: Grant {
                    drops: Arc::clone(&grant_drops),
                    _not_sync: std::cell::Cell::new(0),
                },
                reservations: Box::new(TestOwnership {
                    bytes: 64,
                    drops: Arc::clone(&drops),
                }),
                preparation_cost: WorkCost {
                    authentications: 1,
                    ..WorkCost::default()
                },
            };
            let error = if overflow {
                prepared.into_operation().err().unwrap()
            } else {
                prepared
                    .into_operation()
                    .unwrap()
                    .reject(failure(BrowserErrorCode::Revoked))
            };
            assert_eq!(error.cost.authentications, 1);
            // The reservation (an NN channel permit, say) is back before the
            // failure is handled: nothing idle waits in quarantine.
            assert!(error.retained.is_none());
            assert_eq!(drops.load(AtomicOrdering::SeqCst), 1);
            assert_eq!(grant_drops.load(AtomicOrdering::SeqCst), 1);
            drop(error);
            assert_eq!(drops.load(AtomicOrdering::SeqCst), 1);
        }
    }

    pub(super) fn fixture_preparation_request(id: u64) -> PreparationRequest {
        PreparationRequest {
            native_retry_origin: PreparationRetryOrigin::None,
            id: OperationId(id),
            owner: fixture_directory().owner,
            pass: PassId(1),
            binding: None,
            directory: fixture_directory(),
            scope: NativeScope::Directory,
            query: BrowserQuery {
                sort: BrowserSort::SourceOrder,
                name_filter: None,
            },
            purpose: OperationPurpose::InitialEnumeration,
            limits: SliceLimits {
                connect: std::time::Duration::from_secs(5),
                handshake_input_bytes: 8 * 1024 * 1024,
                logical_requests: 64,
                physical_attempts: 192,
                batches: 64,
                entries: 10_000,
                source_bytes: 64 * 1024 * 1024,
                retained_bytes: 32 * 1024 * 1024,
                wall: HDFS_DISCOVERY_CEILINGS.wall,
            },
            // Fixture cleanup quote, not a D8 selection.
            cleanup: CleanupLimits {
                calls: 1,
                bytes: 64,
                tasks: 1,
                grace: Duration::from_secs(5),
            },
            capability_epoch: CapabilityEpoch(1),
            policy_epoch: PolicyEpoch(1),
            completion_rule: CompletionRule::HdfsGenerationClamped,
            acquisition: BrowserLeaseAcquisition::FreshPerOperation,
            scheduling_class: BrowserInterest::VisibleDirectory,
            reservation_deadline: Tick(1_000),
        }
    }

    #[test]
    fn cr6_retry_origin_defaults_to_none_and_clone_preserves_native_provenance() {
        assert_eq!(
            PreparationRetryOrigin::default(),
            PreparationRetryOrigin::None
        );
        let mut request = fixture_preparation_request(1);
        assert_eq!(request.native_retry_origin, PreparationRetryOrigin::None);
        request.purpose = OperationPurpose::InitialEnumeration;
        request.scheduling_class = BrowserInterest::ForegroundDirect;
        assert_eq!(request.native_retry_origin, PreparationRetryOrigin::None);
        request.native_retry_origin = PreparationRetryOrigin::NativeExplicitRetry;
        assert_eq!(request.clone(), request);
        let mut automatic = request.clone();
        automatic.native_retry_origin = PreparationRetryOrigin::None;
        assert_ne!(automatic, request);
    }

    #[test]
    fn preparation_freezes_time_and_moves_grant_and_original_reservation() {
        struct Grant(u64); // intentionally neither Clone nor Debug/serde
        let drops = Arc::new(AtomicUsize::new(0));
        let prepared = Prepared {
            reject_grant: crate::workspace_browser::contract::release_idle_prepared,
            request: fixture_preparation_request(1),
            started_at: Tick(100),
            generation: Some(Generation {
                id: GenerationId(7),
                expires: Some(Tick(10_000)),
            }),
            grant: Grant(7),
            reservations: Box::new(TestOwnership {
                bytes: 64,
                drops: Arc::clone(&drops),
            }),
            preparation_cost: WorkCost {
                authentications: 1,
                source_bytes: 12,
                ..WorkCost::default()
            },
        };
        let operation = prepared.into_operation().unwrap();
        assert_eq!(operation.slice.deadline, Tick(15_100));
        assert_eq!(operation.slice.cleanup.deadline, Tick(20_100));
        assert_eq!(
            operation.slice.generation.unwrap().id,
            GenerationId(operation.grant.0)
        );
        assert_eq!(operation.preparation_cost.authentications, 1);
        assert_eq!(operation.reservations.live_resources().permits, 1);
        assert_eq!(drops.load(AtomicOrdering::SeqCst), 0);
        drop(operation);
        assert_eq!(drops.load(AtomicOrdering::SeqCst), 1);
    }

    #[test]
    fn directory_incarnations_are_global_nonzero_and_never_wrap() {
        let first = DirectoryBindingEpoch::after(0).unwrap();
        let sibling = DirectoryBindingEpoch::after(first.get()).unwrap();
        let rebound = DirectoryBindingEpoch::after(sibling.get()).unwrap();
        assert_eq!((first.get(), sibling.get(), rebound.get()), (1, 2, 3));
        let entry = NativeEntry {
            key: fixture_probe(b"same").key,
            kind: BrowserEntryKind::Unknown,
            identity: None,
            size: None,
            modified: None,
            etag: None,
        };
        assert_ne!(
            ResidentKey::of(first, &entry),
            ResidentKey::of(sibling, &entry)
        );
        assert!(DirectoryBindingEpoch::after(MAX_BROWSER_SEQUENCE).is_none());
        assert!(DirectoryBindingEpoch::after(u64::MAX).is_none());
    }

    #[test]
    fn probe_batches_bound_count_bytes_and_one_directory_scope() {
        let limits = ProbeLimits {
            per_operation: CountAndBytes {
                count: 2,
                bytes: 4_096,
            },
        };
        let batch =
            NameBindingProbeBatch::new(vec![fixture_probe(b"a"), fixture_probe(b"b")], limits)
                .unwrap();
        assert_eq!(batch.probes().len(), 2);
        assert!(matches!(batch.scope(), NativeScope::NameBindings { keys } if keys.len() == 2));
        assert!(NameBindingProbeBatch::new(vec![], limits).is_err());
        assert!(NameBindingProbeBatch::new(vec![fixture_probe(b"a"); 3], limits).is_err());
        assert!(
            NameBindingProbeBatch::new(
                vec![fixture_probe(b"a")],
                ProbeLimits {
                    per_operation: CountAndBytes { count: 1, bytes: 1 },
                }
            )
            .is_err()
        );
        let mut foreign = fixture_probe(b"b");
        foreign.directory.directory_epoch = DirectoryBindingEpoch::after(1).unwrap();
        assert!(NameBindingProbeBatch::new(vec![fixture_probe(b"a"), foreign], limits).is_err());
    }

    fn supported<T>(value: T) -> Capability<T> {
        Capability {
            value: Some(value),
            qualification: BrowserQualification {
                reason: None,
                client: BrowserQualificationState::Supported,
                server: BrowserQualificationState::Supported,
                configuration: BrowserQualificationState::Supported,
                application: BrowserQualificationState::Supported,
            },
        }
    }

    fn hdfs_traits() -> SourceTraits {
        let mut probe = supported(ProbeSupport::RangeRelisting);
        probe.qualification.application = BrowserQualificationState::NotQualified;
        SourceTraits {
            epoch: CapabilityEpoch(1),
            endpoint: EndpointKind::Hdfs,
            binding: None,
            enumeration: supported(EnumerationMode::NameStartAfter),
            comparator: supported(BrowserComparator::JavaSignedBytes),
            continuation: supported(CrossOperationContinuation::RestartOnly),
            positioning: supported(Positioning::ForwardOnly),
            consistency: supported(PageConsistency::NamespaceConsistentRange),
            completion: supported(CompletionSignal::RemainingEntriesZero),
            probe,
            identity: supported(CrossOperationIdentity::HdfsFileId),
            lookup: supported(NameLookup::ByteExact),
            hints: supported(ChangeHints::None),
            containment: supported(NamespaceContainment::Unknown),
            metadata: supported(NaturalMetadata {
                size: true,
                modified: true,
                etag: false,
                native_identity: true,
            }),
            completion_rule: CompletionRule::HdfsGenerationClamped,
        }
    }

    #[test]
    fn hdfs_rejects_raw_markers_cross_slice_continuation_and_unqualified_relocation() {
        assert!(
            validate_hdfs_begin::<()>(
                &NativeScope::KeyRange {
                    after: Some(fixture_probe(b"raw").key),
                    through: None
                },
                &NamespaceWork::Enumerate(EnumerationStart::Beginning),
            )
            .is_err()
        );
        assert!(
            validate_hdfs_begin::<()>(
                &NativeScope::Directory,
                &NamespaceWork::Enumerate(EnumerationStart::Beginning)
            )
            .is_ok()
        );
        assert!(
            validate_hdfs_begin(
                &NativeScope::Directory,
                &NamespaceWork::Enumerate(EnumerationStart::Continuation(()))
            )
            .is_err()
        );
        assert!(
            validate_hdfs_begin::<()>(
                &NativeScope::Directory,
                &NamespaceWork::Enumerate(EnumerationStart::StartAfter(
                    fixture_probe(b"marker").key
                ))
            )
            .is_err()
        );
        let mut traits = hdfs_traits();
        assert!(validate_hdfs_capabilities(&traits, BrowserRelocation::RestartTraversal).is_ok());
        assert!(validate_hdfs_capabilities(&traits, BrowserRelocation::SourceKeySeek).is_err());
        traits.continuation = supported(CrossOperationContinuation::NameStartAfter);
        assert!(validate_hdfs_capabilities(&traits, BrowserRelocation::RestartTraversal).is_err());
        traits.continuation = supported(CrossOperationContinuation::RestartOnly);
        traits.probe.qualification.application = BrowserQualificationState::Supported;
        assert!(validate_hdfs_capabilities(&traits, BrowserRelocation::RestartTraversal).is_err());
        let caps = HDFS_DISCOVERY_CEILINGS;
        assert_eq!(
            (caps.inspected_per_traversal, caps.visible_per_directory),
            (10_000, 5_000)
        );
        assert_eq!(
            (
                caps.cursors_per_root,
                caps.cached_directories_per_root,
                caps.entries_per_root
            ),
            (1_024, 256, 20_000)
        );
        assert_eq!(
            (
                caps.attempts_per_logical_call,
                caps.retained_host_discovery_bytes
            ),
            (3, 32 * 1024 * 1024)
        );
    }

    #[test]
    fn hint_batches_bound_paid_retention_and_preserve_overflow_root_and_checkpoint_loss() {
        let limits = ChangeHintLimits {
            batch: CountAndBytes {
                count: 1,
                bytes: 64,
            },
            pending_flushes: 1,
        };
        for reason in [
            InvalidationReason::Overflow,
            InvalidationReason::RootChanged,
            InvalidationReason::CheckpointExpired,
        ] {
            let mut batch = ChangeHintBatch {
                hints: vec![ChangeHint::Directory(SourceInvalidation {
                    directory: fixture_directory(),
                    scope: NativeScope::Directory,
                    extent: HintInvalidationExtent::Directory,
                    reason,
                    checkpoint: SourceCheckpoint::None,
                })],
                ownership: Box::new(TestOwnership {
                    bytes: 64,
                    drops: Arc::new(AtomicUsize::new(0)),
                }),
            };
            assert!(batch.validate(limits).is_ok());
            batch.hints.push(batch.hints[0].clone());
            assert!(batch.validate(limits).is_err());
            batch.hints.pop();
            assert!(
                batch
                    .validate(ChangeHintLimits {
                        batch: CountAndBytes {
                            count: 1,
                            bytes: 63
                        },
                        ..limits
                    })
                    .is_err()
            );
        }
    }

    fn subtree_bounds() -> SubtreeHintBounds {
        SubtreeHintBounds {
            max_depth: 4,
            max_relative_path_bytes: 32,
            max_observed_directories: 3,
        }
    }

    fn hint_path(names: &[&[u8]]) -> HintPath {
        HintPath::new(
            names
                .iter()
                .map(|name| RawName::new(name.to_vec(), 32).unwrap())
                .collect(),
            subtree_bounds(),
        )
        .unwrap()
    }

    fn observed_hint_directory(epoch: u64, names: &[&[u8]]) -> ObservedHintDirectory {
        let root = fixture_directory();
        ObservedHintDirectory {
            watched_root_epoch: root.directory_epoch,
            directory: DirectoryBinding {
                directory_epoch: DirectoryBindingEpoch::after(epoch - 1).unwrap(),
                ..root
            },
            relative_path: hint_path(names),
        }
    }

    #[test]
    fn root_hint_stream_routes_to_deepest_current_interest_by_components() {
        let observed = [
            observed_hint_directory(2, &[b"a"]),
            observed_hint_directory(3, &[b"ab"]),
            observed_hint_directory(4, &[b"a", b"b"]),
        ];
        let mut hint = SubtreeHint {
            root: fixture_directory(),
            relative_path: hint_path(&[b"a", b"b", b"file"]),
            extent: HintInvalidationExtent::Directory,
            reason: InvalidationReason::Changed,
            checkpoint: SourceCheckpoint::Fsevents {
                stream_incarnation: 1,
                event_id: 10,
            },
        };
        assert_eq!(
            route_subtree_hint(&hint, &observed, subtree_bounds())
                .unwrap()
                .target
                .directory
                .directory_epoch
                .get(),
            4
        );
        // Collapsing b updates the bounded interest set, not the root stream.
        assert_eq!(
            route_subtree_hint(&hint, &observed[..2], subtree_bounds())
                .unwrap()
                .target
                .directory
                .directory_epoch
                .get(),
            2
        );
        hint.relative_path = hint_path(&[b"ab", b"file"]);
        assert_eq!(
            route_subtree_hint(&hint, &observed, subtree_bounds())
                .unwrap()
                .target
                .directory
                .directory_epoch
                .get(),
            3
        );
        hint.relative_path = hint_path(&[b"abc", b"file"]);
        assert_eq!(
            route_subtree_hint(&hint, &observed, subtree_bounds())
                .unwrap()
                .target
                .directory
                .directory_epoch
                .get(),
            1
        );
        hint.relative_path = hint_path(&[b"a", b"b", b"file"]);
        let mut foreign = observed[2].clone();
        foreign.directory.owner.window = OwnerId(2);
        assert_eq!(
            route_subtree_hint(&hint, &[foreign], subtree_bounds())
                .unwrap()
                .target
                .directory
                .directory_epoch
                .get(),
            1
        );
        let mut retired = observed[2].clone();
        retired.watched_root_epoch = DirectoryBindingEpoch::after(50).unwrap();
        assert_eq!(
            route_subtree_hint(&hint, &[retired], subtree_bounds())
                .unwrap()
                .target
                .directory
                .directory_epoch
                .get(),
            1
        );
    }

    #[test]
    fn a_hint_naming_an_observed_directory_also_dirties_its_containing_listing() {
        let observed = [
            observed_hint_directory(2, &[b"a"]),
            observed_hint_directory(4, &[b"a", b"b"]),
        ];
        let hint = SubtreeHint {
            root: fixture_directory(),
            relative_path: hint_path(&[b"a", b"b"]),
            extent: HintInvalidationExtent::Directory,
            reason: InvalidationReason::Changed,
            checkpoint: SourceCheckpoint::None,
        };
        let routed = route_subtree_hint(&hint, &observed, subtree_bounds()).unwrap();
        assert_eq!(routed.target.directory.directory_epoch.get(), 4);
        assert_eq!(
            routed.containing.unwrap().directory.directory_epoch.get(),
            2
        );
        // A whole-subtree hint still dirties only the containing listing.
        let subtree = SubtreeHint {
            extent: HintInvalidationExtent::ObservedSubtree,
            ..hint.clone()
        };
        let routed = route_subtree_hint(&subtree, &observed, subtree_bounds()).unwrap();
        assert_eq!(
            routed.target.extent,
            HintInvalidationExtent::ObservedSubtree
        );
        assert_eq!(
            routed.containing.unwrap().extent,
            HintInvalidationExtent::Directory
        );
        // Without an observed parent, the Root listing contains it.
        let routed = route_subtree_hint(&hint, &observed[1..], subtree_bounds()).unwrap();
        assert_eq!(routed.target.directory.directory_epoch.get(), 4);
        assert_eq!(
            routed.containing.unwrap().directory.directory_epoch.get(),
            1
        );
        // A path below an observed directory dirties only that directory.
        let below = SubtreeHint {
            relative_path: hint_path(&[b"a", b"b", b"file"]),
            ..hint
        };
        let routed = route_subtree_hint(&below, &observed, subtree_bounds()).unwrap();
        assert_eq!(routed.target.directory.directory_epoch.get(), 4);
        assert_eq!(routed.containing, None);
    }

    #[test]
    fn subtree_hint_bounds_and_gaps_never_become_coverage_or_unbounded_dirty_work() {
        let bounds = subtree_bounds();
        assert!(HintPath::new(vec![RawName::new(b"a".to_vec(), 1).unwrap(); 5], bounds).is_err());
        assert!(
            HintPath::new(
                vec![
                    RawName::new(vec![b'a'; 32], 32).unwrap(),
                    RawName::new(b"b".to_vec(), 1).unwrap()
                ],
                bounds
            )
            .is_err()
        );
        for invalid in [b"..".as_slice(), b"a/b", b"a\0b"] {
            assert!(
                HintPath::new(vec![RawName::new(invalid.to_vec(), 32).unwrap()], bounds).is_err()
            );
        }
        let observed = [observed_hint_directory(2, &[b"a"])];
        for reason in [
            InvalidationReason::Overflow,
            InvalidationReason::RootChanged,
            InvalidationReason::CheckpointExpired,
            InvalidationReason::Wake,
            InvalidationReason::WatchUnavailable,
        ] {
            let hint = SubtreeHint {
                root: fixture_directory(),
                relative_path: hint_path(&[b"a", b"file"]),
                extent: HintInvalidationExtent::Directory,
                reason,
                checkpoint: SourceCheckpoint::None,
            };
            let dirty = route_subtree_hint(&hint, &observed, bounds).unwrap();
            assert_eq!(dirty.containing, None);
            let dirty = dirty.target;
            assert_eq!(dirty.directory.directory_epoch, hint.root.directory_epoch);
            assert_eq!(dirty.extent, HintInvalidationExtent::ObservedSubtree);
            assert!(
                route_subtree_hint(
                    &hint,
                    &observed,
                    SubtreeHintBounds {
                        max_observed_directories: 0,
                        ..bounds
                    }
                )
                .is_err()
            );
        }
    }

    #[test]
    fn status_targets_old_content_until_snapshot_end_and_new_content_afterwards() {
        let old = Some(BrowserViewVersion {
            epoch: 1,
            sequence: 4,
        });
        // Reset has started a new event epoch, while old content stays visible.
        let during = StatusDeliveryState {
            stream_epoch: 2,
            last_event: 2,
            committed_view: old,
        };
        assert_eq!(validate_status_target(during, 2, 3, old), Ok(()));
        let new = Some(BrowserViewVersion {
            epoch: 2,
            sequence: 5,
        });
        assert_eq!(
            validate_status_target(during, 2, 3, new),
            Err(StatusRefusal::WrongCommittedView)
        );
        let after_end = StatusDeliveryState {
            stream_epoch: 2,
            last_event: 5,
            committed_view: new,
        };
        assert_eq!(
            validate_status_target(after_end, 2, 6, old),
            Err(StatusRefusal::WrongCommittedView)
        );
        assert_eq!(validate_status_target(after_end, 2, 6, new), Ok(()));
        assert_eq!(
            validate_status_target(after_end, 1, 6, old),
            Err(StatusRefusal::WrongEpoch)
        );
        assert_eq!(
            validate_status_target(after_end, 2, 7, new),
            Err(StatusRefusal::SequenceGap)
        );
    }

    fn dispatch_ticket(authority: u64) -> DispatchTicket {
        DispatchTicket {
            id: DispatchId(1),
            authority: AuthorityId(authority),
            operation: OperationId(1),
            owner: fixture_directory().owner,
            directory_epoch: fixture_directory().directory_epoch,
            capability_epoch: CapabilityEpoch(1),
            generation: None,
            dispatched_at: Tick(1),
            deadline: Tick(10),
            rule: CompletionRule::LocalOperationDeadline,
        }
    }

    #[test]
    fn both_ticket_kinds_require_registered_exact_facts_and_single_consumption() {
        let mut registered = RegisteredTicket {
            facts: dispatch_ticket(1),
            consumed: false,
        };
        assert_eq!(
            validate_registered_ticket(None, &dispatch_ticket(1)),
            Err(TicketRefusal::UnknownOrRetired)
        );
        assert_eq!(
            validate_registered_ticket(Some(&registered), &dispatch_ticket(1)),
            Ok(())
        );
        assert_eq!(
            validate_registered_ticket(Some(&registered), &dispatch_ticket(2)),
            Err(TicketRefusal::FrozenFactsMismatch)
        );
        let mut forged = dispatch_ticket(1);
        forged.deadline = Tick(20);
        assert_eq!(
            validate_registered_ticket(Some(&registered), &forged),
            Err(TicketRefusal::FrozenFactsMismatch)
        );
        registered.consumed = true;
        assert_eq!(
            validate_registered_ticket(Some(&registered), &dispatch_ticket(1)),
            Err(TicketRefusal::AlreadyConsumed)
        );
        let cleanup = || CleanupTicket {
            id: CleanupDispatchId(1),
            authority: AuthorityId(1),
            operation: OperationId(1),
            action: CleanupAction::CloseOwnedHandle,
            allowance: CleanupAllowance {
                calls: 1,
                bytes: 0,
                tasks: 1,
                deadline: Tick(20),
            },
        };
        let mut registered = RegisteredTicket {
            facts: cleanup(),
            consumed: false,
        };
        assert!(validate_registered_ticket(Some(&registered), &cleanup()).is_ok());
        let mut forged = cleanup();
        forged.operation = OperationId(2);
        assert!(validate_registered_ticket(Some(&registered), &forged).is_err());
        registered.consumed = true;
        assert_eq!(
            validate_registered_ticket(Some(&registered), &cleanup()),
            Err(TicketRefusal::AlreadyConsumed)
        );
    }

    #[test]
    fn sequence_exhaustion_is_a_wire_refusal() {
        assert_eq!(
            classify_request_sequence(MAX_BROWSER_SEQUENCE, MAX_BROWSER_SEQUENCE + 1, None)
                .refusal(),
            Some(BrowserCommandRefusal::SequenceExhausted)
        );
        assert_eq!(RequestSequenceDecision::Accept.refusal(), None);
        assert_eq!(RequestSequenceDecision::Replay.refusal(), None);
    }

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
    fn raw_names_reject_empty_and_oversized_buffers() {
        assert!(RawName::new(vec![], 10).is_err());
        assert!(RawName::new(vec![0xff; 11], 10).is_err());
        assert_eq!(RawName::new(vec![0xff], 10).unwrap().bytes(), &[0xff]);
    }

    #[test]
    fn resident_key_ignores_kind_identity_and_metadata_but_separates_facets() {
        let name = RawName::new(vec![0xff], 10).unwrap();
        let key = RawKey {
            name,
            comparator: BrowserComparator::NoGlobalOrder,
            facet: BrowserFacet::Name,
        };
        let mut entry = NativeEntry {
            key,
            kind: BrowserEntryKind::Unknown,
            identity: None,
            size: None,
            modified: None,
            etag: None,
        };
        let epoch = DirectoryBindingEpoch::after(0).unwrap();
        let original = ResidentKey::of(epoch, &entry);
        entry.kind = BrowserEntryKind::File;
        assert_eq!(ResidentKey::of(epoch, &entry), original);
        entry.identity = Some(NativeObjectIdentity::Hdfs {
            file_id: NonZeroU64::new(7).unwrap(),
        });
        assert_eq!(ResidentKey::of(epoch, &entry), original);
        entry.size = Some(0);
        assert_eq!(ResidentKey::of(epoch, &entry), original);
        entry.etag = Some("validator".into());
        assert_eq!(ResidentKey::of(epoch, &entry), original);
        entry.modified = Some(BrowserModifiedTime {
            unix_seconds: 10,
            nanoseconds: 0,
            precision: BrowserTimePrecision::Seconds,
        });
        assert_eq!(ResidentKey::of(epoch, &entry), original);
        entry.key.facet = BrowserFacet::Object;
        let object = ResidentKey::of(epoch, &entry);
        assert_ne!(object, original);
        entry.key.facet = BrowserFacet::Prefix;
        assert_ne!(ResidentKey::of(epoch, &entry), object);
    }

    fn end(basis: CompletenessBasis) -> EnumerationEndEvidence {
        EnumerationEndEvidence {
            pass: PassId(1),
            directory_epoch: DirectoryBindingEpoch::after(0).unwrap(),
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
    fn observe_shape_distinguishes_creation_update_and_range_epoch() {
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
        assert_eq!(request.validate(), Ok(()));
        request.pins.focus = Some(BrowserDisplayId("foreign".into()));
        assert_eq!(
            request.validate(),
            Err(BrowserCommandRefusal::InvalidRequest)
        );
        request.pins.focus = None;
        request.directory = BrowserDirectoryRef::ExistingObservation;
        assert_eq!(
            request.validate(),
            Err(BrowserCommandRefusal::InvalidRequest)
        );
        request.existing = Some(BrowserViewRef {
            lease: BrowserLeaseId("child".into()),
            epoch: 2,
        });
        assert_eq!(request.validate(), Ok(()));
        request.pins.range = Some(BrowserRangeSelection::OrderedKeys {
            view_epoch: 1,
            anchor: BrowserProjectionAnchor("a".into()),
            focus: BrowserProjectionAnchor("b".into()),
        });
        assert_eq!(
            request.validate(),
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
    fn every_error_has_its_frozen_recovery_category() {
        use BrowserErrorCode::*;
        use BrowserRecovery::*;
        for (code, expected) in [
            (CredentialUnavailable, AwaitCredentialAvailability),
            (Unauthorized, AuthenticationPaused),
            (Revoked, AwaitUserActivation),
            (Expired, AwaitUserActivation),
            (PermissionDenied, BudgetedPermissionRecheck),
            (EndpointUnavailable, BoundedBackoff),
            (Throttled, BoundedBackoff),
            (OperationExpired, ExplicitRetry),
            (TrustChanged, AwaitTrustRepair),
            (Protocol, ExplicitRetry),
            (Limit, AwaitCapacityOrScopeChange),
            (UnsupportedPath, Terminal),
            (NotFound, Terminal),
            (Cancelled, Terminal),
            (ContinuationInvalid, RebuildPass),
            (FeedGap, RebuildPass),
            (UnknownCause, BudgetedPermissionRecheck),
        ] {
            assert_eq!(code.recovery(), expected, "{code:?}");
        }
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
            entry_generation: Some(ObservationGeneration(1)),
            directory_epoch: DirectoryBindingEpoch::after(0).unwrap(),
            capability_epoch: CapabilityEpoch(1),
        };
        let mut probe = NameBindingProbeResult {
            probe: NameBindingProbe {
                directory: DirectoryBinding {
                    expected_identity: None,
                    owner: NativeOwner {
                        window: OwnerId(1),
                        document: OwnerDocumentEpoch(1),
                    },
                    root: BrowserRootId("fixture".into()),
                    mount_epoch: MountAuthorityEpoch(1),
                    directory_epoch: DirectoryBindingEpoch::after(0).unwrap(),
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
        let batch_evidence = ObservationEvidence {
            entry_generation: None,
            ..current.clone()
        };
        assert!(!probe.proves_name_absence(&batch_evidence));
        let replacement = ObservationEvidence {
            entry_generation: Some(ObservationGeneration(2)),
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

#[cfg(test)]
mod ready_rejection_tests;
