//! Programmable fake Drivers implementing the frozen `NamespaceDriver`.
//!
//! One `SimDriver` serves one `SimNamespace` under one `SimSourceProfile`.
//! The fake "server" reads the model at its own instants: S3 and HDFS pages at
//! dispatch (HDFS atomically per batch), SFTP READDIR names at dispatch and
//! their lstat attributes when the reply is produced, FTP/Local stream chunks
//! when their reply arrives, entry by entry from a forward position.
//! Concurrent changes therefore surface the way the real protocols expose
//! them: a later page sees later names, a forward stream misses names created
//! behind its position, an SFTP name deleted before its lstat is silently
//! skipped by an OpenSSH-like server.
//!
//! Every await goes through an `AwaitPoint` (see `inject`). Every physical
//! attempt is admitted and completed through the `OperationAuthority` it was
//! given; batches carry the evidence that completion returned. Only batches
//! actually returned to the core count as delivered: a continuation resumes
//! after the last delivered batch (S3) or carries the undelivered, still paid
//! batches with it (Local). A stop never pretends in-flight work has ended:
//! `finish` waits for unanswered attempts until the drain deadline, completes
//! cleanup tickets only when their action has a result, and quarantines what
//! is still running. Where a real adapter's mapping is still open (special
//! HDFS returns, stream ticket granularity) the comments name the choice made.

use crate::workspace_browser::contract::PreparationRetryOrigin;
use crate::workspace_browser::contract::{BoundedLocator, LocatorLimits, Settlement};

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::workspace_browser::contract::{
    AccessAction, BatchDemand, BindingRevision, BrowserFailure, CapabilityEpoch, CleanupAction,
    CleanupLimits, CleanupTicket, CompletenessBasis, CompletionDecision, CrossOperationIdentity,
    DirectoryBinding, DirectoryBindingEpoch, DirectoryObservation, DispatchTicket,
    DriverSettlement, DriverStep, EnumerationEndEvidence, EnumerationStart, FinishReason,
    Generation, HandleIncarnation, LiveResources, NameBindingProbe, NameBindingProbeBatch,
    NameBindingProbeResult, NamespaceDriver, NamespaceOperation, NamespaceWork, NativeBatch,
    NativeEntry, NativeObjectIdentity, NativeOwner, NativeScope, ObservationEvidence,
    ObservationInterval, OmissionCounts, OperationAuthority, OperationId, OperationPurpose,
    OperationSlice, PageConsistency, PolicyEpoch, PreparationFailure, PreparationRequest,
    PreparationResult, Prepared, PreparedOperation, ProbeFinding, ProbeKind, ProjectionSettlement,
    RawKey, RawName, RequestIntent, RequestOutcome, ResourceSettlement, RetainedOwnership,
    SettlementFacts, SliceLimits, SourceTraits, StopHandle, StopReason, Tick, WorkCost,
    validate_hdfs_begin,
};
use crate::workspace_browser::wire::{
    BrowserEntryKind, BrowserErrorCode, BrowserInterest, BrowserLimitReason, BrowserModifiedTime,
    BrowserQuery, BrowserSort, MAX_BROWSER_RAW_NAME_BYTES,
};

use super::authority::{add_cost, limited, sim_failure};
use super::clock::{SimClock, tick_after};
use super::env::SimEnv;
use super::inject::{AwaitPoint, HoldId, Injection, PointKind};
use super::ledger::{SimOwnership, add_resources, is_zero, lock};
use super::namespace::{ObjectId, OrderKey, Resolution, SimEntry, SimNamespace, SimNode, SimPath};
use super::profile::{ReplyOrder, SimMechanics, SimSourceProfile, StreamEnd};
use super::rng::SimRng;

/// Native slash-separated bytes, using the same bounded child seam as Drivers.
pub(crate) fn encode_locator(path: &[Vec<u8>]) -> Vec<u8> {
    path.join(&b'/')
}
pub(crate) fn decode_locator(locator: &[u8]) -> Option<SimPath> {
    if locator.is_empty() {
        return Some(vec![]);
    }
    let parts = locator.split(|b| *b == b'/');
    if parts
        .clone()
        .any(|p| p.is_empty() || matches!(p, b"." | b"..") || p.contains(&0))
    {
        return None;
    }
    Some(parts.map(<[u8]>::to_vec).collect())
}

/// Generous fixture limits, not D8 values: large enough that the source's
/// own behavior, rather than the Slice, ends ordinary self-check runs.
pub(crate) fn sim_slice_limits() -> SliceLimits {
    SliceLimits {
        connect: std::time::Duration::from_secs(5),
        handshake_input_bytes: 8 * 1024 * 1024,
        logical_requests: 1_000_000,
        physical_attempts: 1_000_000,
        batches: 1_000_000,
        entries: 100_000_000,
        source_bytes: 1 << 40,
        retained_bytes: 1 << 40,
        wall: Duration::from_secs(3_600),
    }
}

/// Fixture cleanup quote, not a D8 selection.
pub(crate) fn sim_cleanup_limits() -> CleanupLimits {
    CleanupLimits {
        calls: 8,
        bytes: 4_096,
        tasks: 2,
        grace: Duration::from_secs(5),
    }
}

/// Native batch demand for tests: `entries` rows, generous bytes, and a
/// backpressure deadline `patience` after now.
#[allow(dead_code, reason = "Reusable single-operation Driver harness API")]
pub(crate) fn sim_demand(_clock: &SimClock, entries: usize, patience: Duration) -> BatchDemand {
    BatchDemand {
        entries,
        retained_bytes: 1 << 30,
        backpressure_budget: patience,
    }
}

/// Resources an attempt left waiting for a reply keeps paid: its request
/// buffer and the task waiting for it.
const UNANSWERED_REQUEST: LiveResources = LiveResources {
    bytes: 4_096,
    file_descriptors: 0,
    sockets: 0,
    tasks: 1,
    permits: 0,
};

fn transient(failure: &BrowserFailure) -> bool {
    matches!(
        failure.code,
        BrowserErrorCode::EndpointUnavailable | BrowserErrorCode::Throttled
    )
}

fn observation_failure(observation: &DirectoryObservation) -> BrowserFailure {
    // Sim mapping; WP-H1/WP4 own the real one. None of these is an empty directory.
    sim_failure(match observation {
        DirectoryObservation::AbsentInAuthorizedView
        | DirectoryObservation::ReplacedByNonDirectory => BrowserErrorCode::NotFound,
        DirectoryObservation::RefusedPath => BrowserErrorCode::UnsupportedPath,
        DirectoryObservation::IdentityChanged { .. }
        | DirectoryObservation::IdentityUnverifiable { .. } => {
            BrowserErrorCode::ContinuationInvalid
        }
        DirectoryObservation::Unchanged | DirectoryObservation::NotObservable => {
            BrowserErrorCode::Protocol
        }
    })
}

#[derive(Debug)]
struct StopState {
    operation: OperationId,
    reason: Mutex<Option<StopReason>>,
    clock: SimClock,
}

/// Cloneable stop control; the first requested reason wins.
#[derive(Clone, Debug)]
pub(crate) struct SimStop {
    inner: Arc<StopState>,
}

impl SimStop {
    pub(crate) fn new(operation: OperationId, clock: &SimClock) -> Self {
        Self {
            inner: Arc::new(StopState {
                operation,
                reason: Mutex::new(None),
                clock: clock.clone(),
            }),
        }
    }

    pub(crate) fn operation(&self) -> OperationId {
        self.inner.operation
    }

    pub(crate) fn requested(&self) -> Option<StopReason> {
        *lock(&self.inner.reason)
    }

    /// Wakes simulated waiters without requesting a stop.
    pub(crate) fn pulse(&self) {
        self.inner.clock.pulse();
    }
}

impl StopHandle for SimStop {
    fn reason(&self) -> Option<StopReason> {
        self.requested()
    }
    fn request_stop(&self, reason: StopReason) {
        lock(&self.inner.reason).get_or_insert(reason);
        self.inner.clock.pulse();
    }
}

/// Move-only stand-in for native grant material. Debug never prints it.
pub(crate) struct SimGrant {
    operation: OperationId,
    generation: Option<Generation>,
    binding: Option<BindingRevision>,
    material: u64,
    credential: Option<SimOwnership>,
}

impl fmt::Debug for SimGrant {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SimGrant")
            .field("operation", &self.operation)
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

/// An HDFS-style pre-Slice channel permit, returned to the pool on drop.
struct ChannelPermit {
    pool: Arc<Mutex<u32>>,
    clock: SimClock,
    owner: SimOwnership,
}

impl RetainedOwnership for ChannelPermit {
    fn live_resources(&self) -> LiveResources {
        self.owner.live_resources()
    }
}

impl Drop for ChannelPermit {
    fn drop(&mut self) {
        *lock(&self.pool) += 1;
        self.clock.pulse();
    }
}

/// A cleanup action still waiting for its result. Its ticket completes only
/// once the waiting task has exited, when the core releases this owner.
struct PendingCleanup {
    owner: SimOwnership,
    ticket: Option<CleanupTicket>,
    authority: Arc<dyn OperationAuthority>,
    cost: WorkCost,
}

impl RetainedOwnership for PendingCleanup {
    fn live_resources(&self) -> LiveResources {
        self.owner.live_resources()
    }
}

impl Drop for PendingCleanup {
    fn drop(&mut self) {
        // A core dropping this early is recorded by the ledger; the ticket
        // then stays outstanding because the action still has no result.
        if is_zero(self.owner.live_resources())
            && let Some(ticket) = self.ticket.take()
        {
            let _ = self.authority.complete_cleanup(ticket, self.cost);
        }
    }
}

/// Everything an operation leaves running, as one retained owner.
struct Quarantine(Vec<Box<dyn RetainedOwnership>>);

impl RetainedOwnership for Quarantine {
    fn live_resources(&self) -> LiveResources {
        self.0
            .iter()
            .fold(LiveResources::default(), |total, owner| {
                add_resources(total, owner.live_resources())
            })
    }
}

/// A validated S3-style token: binds directory, query and capability epoch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SimToken {
    pub directory_epoch: DirectoryBindingEpoch,
    pub capability_epoch: CapabilityEpoch,
    pub query: BrowserQuery,
    pub after: Vec<u8>,
}

/// A Local observation-owned forward stream with its paid descriptor and the
/// batches it read but the core has not received yet (with their payment and
/// original evidence).
pub(crate) struct SimStream {
    pub owner: NativeOwner,
    pub directory_epoch: DirectoryBindingEpoch,
    pub capability_epoch: CapabilityEpoch,
    pub query: BrowserQuery,
    directory: ObjectId,
    position: Option<OrderKey>,
    emitted: usize,
    data_eof: bool,
    undelivered: VecDeque<NativeBatch>,
    descriptor: SimOwnership,
}

impl SimStream {
    #[allow(dead_code, reason = "Continuation diagnostic for Driver harnesses")]
    pub(crate) fn undelivered(&self) -> usize {
        self.undelivered.len()
    }
}

impl fmt::Debug for SimStream {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SimStream")
            .field("owner", &self.owner)
            .field("directory_epoch", &self.directory_epoch)
            .field("emitted", &self.emitted)
            .field("data_eof", &self.data_eof)
            .field("undelivered", &self.undelivered.len())
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub(crate) enum SimContinuation {
    Token(SimToken),
    Stream(SimStream),
}

/// The fake Driver. Share it as `Arc<SimDriver>`; all entry points take `&self`.
pub(crate) struct SimDriver {
    env: SimEnv,
    namespace: SimNamespace,
    profile: Arc<SimSourceProfile>,
    channels: Arc<Mutex<u32>>,
    handles: Arc<AtomicU64>,
    materials: AtomicU64,
}

impl SimDriver {
    pub(crate) fn new(env: &SimEnv, namespace: &SimNamespace, profile: SimSourceProfile) -> Self {
        let channels = profile.nn_channels.unwrap_or(0);
        Self {
            env: env.clone(),
            namespace: namespace.clone(),
            profile: Arc::new(profile),
            channels: Arc::new(Mutex::new(channels)),
            handles: Arc::new(AtomicU64::new(0)),
            materials: AtomicU64::new(0),
        }
    }

    pub(crate) fn profile(&self) -> &SimSourceProfile {
        &self.profile
    }

    #[allow(dead_code, reason = "Reusable Driver harness API")]
    pub(crate) fn namespace(&self) -> &SimNamespace {
        &self.namespace
    }

    #[allow(dead_code, reason = "Reusable Driver harness API")]
    pub(crate) fn env(&self) -> &SimEnv {
        &self.env
    }

    /// Free pre-Slice channel permits (HDFS profiles).
    pub(crate) fn free_channels(&self) -> u32 {
        *lock(&self.channels)
    }

    pub(crate) fn request(
        &self,
        binding: &DirectoryBinding,
        scope: NativeScope,
        purpose: OperationPurpose,
    ) -> PreparationRequest {
        let now = self.env.clock().now();
        PreparationRequest {
            native_retry_origin: PreparationRetryOrigin::None,
            id: self.env.next_operation(),
            owner: binding.owner.clone(),
            pass: self.env.next_pass(),
            binding: self.profile.traits.binding.clone(),
            directory: binding.clone(),
            scope,
            query: BrowserQuery {
                sort: BrowserSort::SourceOrder,
                name_filter: None,
            },
            purpose,
            limits: sim_slice_limits(),
            cleanup: sim_cleanup_limits(),
            capability_epoch: self.profile.traits.epoch,
            policy_epoch: PolicyEpoch(1),
            completion_rule: self.profile.traits.completion_rule,
            acquisition: self.profile.acquisition,
            scheduling_class: BrowserInterest::VisibleDirectory,
            reservation_deadline: tick_after(now, Duration::from_secs(5)).unwrap_or(now),
        }
    }

    fn admissible(&self, scope: &NativeScope) -> Result<(), BrowserFailure> {
        let allowed = match scope {
            NativeScope::Directory => true,
            NativeScope::KeyRange { .. } => self.profile.mechanics == SimMechanics::Token,
            NativeScope::NameBindings { .. } => self.profile.probe_kind().is_some(),
            NativeScope::NameBinding { .. } => false,
        };
        if allowed {
            Ok(())
        } else {
            Err(sim_failure(BrowserErrorCode::UnsupportedPath))
        }
    }

    fn admit_begin(
        &self,
        prepared: &PreparedOperation<SimGrant>,
        work: &NamespaceWork<SimContinuation>,
        stop: &SimStop,
    ) -> Result<SimPath, BrowserFailure> {
        let slice = &prepared.slice;
        let grant = &prepared.grant;
        if grant.operation != slice.id
            || grant.generation != slice.generation
            || grant.binding != slice.binding
            || stop.operation() != slice.id
        {
            return Err(sim_failure(BrowserErrorCode::Protocol));
        }
        if self.env.clock().now() >= slice.deadline {
            return Err(limited(
                BrowserErrorCode::OperationExpired,
                BrowserLimitReason::Deadline,
            ));
        }
        self.admissible(&slice.scope)?;
        let path = decode_locator(&slice.directory.locator)
            .ok_or_else(|| sim_failure(BrowserErrorCode::UnsupportedPath))?;
        if self.profile.mechanics == SimMechanics::Range {
            validate_hdfs_begin(&slice.scope, work)?;
        }
        let unsupported = || sim_failure(BrowserErrorCode::UnsupportedPath);
        let invalid = || sim_failure(BrowserErrorCode::ContinuationInvalid);
        match work {
            NamespaceWork::Enumerate(EnumerationStart::Beginning) => {
                if matches!(slice.scope, NativeScope::NameBindings { .. }) {
                    return Err(unsupported());
                }
            }
            NamespaceWork::Enumerate(EnumerationStart::StartAfter(_)) => {
                if self.profile.mechanics != SimMechanics::Token {
                    return Err(unsupported());
                }
            }
            NamespaceWork::Enumerate(EnumerationStart::Continuation(continuation)) => {
                let binds = match continuation {
                    SimContinuation::Token(token) => {
                        self.profile.mechanics == SimMechanics::Token
                            && token.directory_epoch == slice.directory.directory_epoch
                            && token.capability_epoch == slice.capability_epoch
                            && token.query == slice.query
                    }
                    SimContinuation::Stream(stream) => {
                        self.profile.is_local()
                            && stream.owner == slice.owner
                            && stream.directory_epoch == slice.directory.directory_epoch
                            && stream.capability_epoch == slice.capability_epoch
                            && stream.query == slice.query
                    }
                };
                if !binds {
                    return Err(invalid());
                }
            }
            NamespaceWork::Probes(batch) => {
                let declared = self.profile.probe_kind().ok_or_else(unsupported)?;
                if slice.scope != batch.scope()
                    || batch
                        .probes()
                        .iter()
                        .any(|probe| probe.kind != declared || probe.directory != slice.directory)
                {
                    return Err(unsupported());
                }
            }
        }
        Ok(path)
    }

    /// Payment for preparation work that has not exited (an unjoined KDC or
    /// connect task); releasing hold `id` is that task's actual exit.
    fn retained_task(&self, operation: OperationId, id: HoldId) -> Box<dyn RetainedOwnership> {
        let (owner, task) = self.env.ledger().own_work(
            "preparation-task",
            Some(operation),
            LiveResources::default(),
            LiveResources {
                tasks: 1,
                sockets: 1,
                ..LiveResources::default()
            },
        );
        self.env.injector().abandon(id, Some(task));
        Box::new(owner)
    }
}

fn preparation_failure(
    request: &PreparationRequest,
    failure: BrowserFailure,
    cost: WorkCost,
    retained: Option<Box<dyn RetainedOwnership>>,
) -> Box<PreparationFailure> {
    Box::new(PreparationFailure {
        directory_observation: None,
        operation: request.id,
        binding: request.binding.clone(),
        failure,
        cost,
        retained,
    })
}

struct PointCx<'a> {
    env: &'a SimEnv,
    namespace: &'a SimNamespace,
    path: &'a [Vec<u8>],
    operation: OperationId,
    binding: Option<&'a BindingRevision>,
    expiry: Option<Tick>,
    stop: &'a SimStop,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HoldEnd {
    Released,
    Stopped(HoldId),
    Deadline(HoldId),
}

#[derive(Debug, Default)]
struct PointOutcome {
    fail: Option<BrowserFailure>,
    retain: bool,
    hold: Option<HoldEnd>,
}

/// Applies the injections scripted for this point, then parks if held.
/// `interruptible` waits also end on a stop request (cleanup and drain
/// waits do not). A stopped or timed-out hold stays registered; the caller
/// decides whether it is abandoned and what keeps running behind it.
async fn reach(
    cx: &PointCx<'_>,
    kind: PointKind,
    ordinal: u64,
    hold_deadline: Option<Tick>,
    interruptible: bool,
) -> PointOutcome {
    let point = AwaitPoint {
        operation: cx.operation,
        kind,
        ordinal,
        at: cx.env.clock().now(),
    };
    let mut outcome = PointOutcome::default();
    let mut hold = false;
    for injection in cx.env.injector().reach(point.clone()) {
        match injection {
            Injection::Mutate(mutation) => {
                let _ = cx.namespace.apply(&mutation);
            }
            Injection::RandomMutations(count) => {
                for mutation in cx
                    .env
                    .injector()
                    .random_mutations(cx.namespace, cx.path, count)
                {
                    let _ = cx.namespace.apply(&mutation);
                }
            }
            Injection::Advance(by) => {
                cx.env.clock().advance(by);
            }
            Injection::ExpireGeneration => {
                if let Some(expiry) = cx.expiry {
                    cx.env.clock().advance_to(Tick(expiry.0.saturating_add(1)));
                }
            }
            Injection::Revoke => {
                if let Some(binding) = cx.binding {
                    cx.env.credentials().revoke(binding);
                }
            }
            Injection::LockVault => cx.env.credentials().lock_vault(),
            Injection::Cancel(reason) => cx.stop.request_stop(reason),
            Injection::Fail(failure) => outcome.fail = Some(failure),
            Injection::FailRetaining(failure) => {
                outcome.fail = Some(failure);
                outcome.retain = true;
            }
            Injection::Hold => hold = true,
        }
    }
    if hold {
        let id = cx.env.injector().park(point);
        let (env, stop) = (cx.env, cx.stop);
        let ended = || {
            env.injector().is_released(id)
                || (interruptible && stop.requested().is_some())
                || hold_deadline.is_some_and(|deadline| env.clock().now() >= deadline)
        };
        env.clock().wait_until(ended).await;
        outcome.hold = Some(if env.injector().is_released(id) {
            HoldEnd::Released
        } else if interruptible && stop.requested().is_some() {
            HoldEnd::Stopped(id)
        } else {
            HoldEnd::Deadline(id)
        });
    }
    outcome
}

impl NamespaceDriver for SimDriver {
    type Grant = SimGrant;
    type Stop = SimStop;
    type Continuation = SimContinuation;
    type Operation = SimOperation;

    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        if !matches!(
            entry.kind,
            BrowserEntryKind::Directory | BrowserEntryKind::Prefix
        ) || entry.key.name.bytes().contains(&b'/')
            || entry.key.name.bytes().contains(&0)
        {
            return Err(sim_failure(BrowserErrorCode::UnsupportedPath));
        }
        BoundedLocator::joined(
            &parent.locator,
            if parent.locator.is_empty() { b"" } else { b"/" },
            entry.key.name.bytes(),
            LocatorLimits {
                raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
                locator_bytes: 4096,
                metadata_bytes: 4096,
                depth: 256,
            },
        )
    }
    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        let path = decode_locator(&directory.locator)
            .ok_or_else(|| sim_failure(BrowserErrorCode::UnsupportedPath))?;
        let mut traits = self.profile.traits.clone();
        if self.profile.is_local()
            && let Resolution::Directory(object) = self.namespace.resolve(&path)
            && let Some(volume) = self.namespace.volume_of(object)
        {
            // Lookup facts are per volume, obtained for this directory.
            traits.lookup.value = Some(volume.lookup.declared());
        }
        Ok(traits)
    }

    fn new_stop_handle(&self, operation: OperationId) -> SimStop {
        SimStop::new(operation, self.env.clock())
    }

    async fn prepare(
        &self,
        request: PreparationRequest,
        stop: SimStop,
    ) -> PreparationResult<Prepared<SimGrant>> {
        let mut cost = WorkCost::default();
        if let Err(failure) = self.admissible(&request.scope) {
            return Err(preparation_failure(&request, failure, cost, None));
        }
        let path = decode_locator(&request.directory.locator).unwrap_or_default();
        let cx = PointCx {
            env: &self.env,
            namespace: &self.namespace,
            path: &path,
            operation: request.id,
            binding: request.binding.as_ref(),
            expiry: None,
            stop: &stop,
        };
        let cancelled = || sim_failure(BrowserErrorCode::Cancelled);
        let reservations: Box<dyn RetainedOwnership> = if self.profile.nn_channels.is_some() {
            let deadline = request.reservation_deadline;
            let outcome = reach(&cx, PointKind::Reserve, 0, Some(deadline), true).await;
            if let Some(HoldEnd::Stopped(id) | HoldEnd::Deadline(id)) = outcome.hold {
                // Waiting for a reservation is not work: nothing keeps running.
                self.env.injector().abandon(id, None);
            }
            if let Some(failure) = outcome.fail {
                return Err(preparation_failure(&request, failure, cost, None));
            }
            let (env, channels) = (&self.env, &self.channels);
            env.clock()
                .wait_until(|| {
                    *lock(channels) > 0
                        || stop.requested().is_some()
                        || env.clock().now() >= deadline
                })
                .await;
            if stop.requested().is_some() {
                return Err(preparation_failure(&request, cancelled(), cost, None));
            }
            {
                let mut free = lock(&self.channels);
                if *free == 0 {
                    return Err(preparation_failure(
                        &request,
                        limited(
                            BrowserErrorCode::Limit,
                            BrowserLimitReason::ResourceCapacity,
                        ),
                        cost,
                        None,
                    ));
                }
                *free -= 1;
            }
            Box::new(ChannelPermit {
                pool: Arc::clone(&self.channels),
                clock: self.env.clock().clone(),
                owner: self.env.ledger().own(
                    "nn-channel",
                    Some(request.id),
                    LiveResources {
                        permits: 1,
                        ..LiveResources::default()
                    },
                ),
            })
        } else {
            Box::new(self.env.ledger().own(
                "reservation",
                Some(request.id),
                LiveResources::default(),
            ))
        };
        // The Slice clock starts after reservation, before credential work.
        let started_at = self.env.clock().now();
        let mut credential = None;
        let generation = match self.profile.credential_lifetime {
            None => None,
            Some(lifetime) => {
                if stop.requested().is_some() {
                    // Stopped before the exchange began: nothing was spent.
                    return Err(preparation_failure(&request, cancelled(), cost, None));
                }
                let outcome = reach(&cx, PointKind::Acquire, 0, None, true).await;
                // From here the credential exchange is in flight and paid.
                cost.authentications += 1;
                cost.physical_attempts += 1;
                if let Some(HoldEnd::Stopped(id) | HoldEnd::Deadline(id)) = outcome.hold {
                    // Stopped mid-exchange: its task has not exited, so its
                    // payment stays retained until the hold is released.
                    let retained = self.retained_task(request.id, id);
                    return Err(preparation_failure(
                        &request,
                        cancelled(),
                        cost,
                        Some(retained),
                    ));
                }
                if let Some(failure) = outcome.fail {
                    let retained = outcome.retain.then(|| {
                        let id = self.env.injector().park(AwaitPoint {
                            operation: request.id,
                            kind: PointKind::Acquire,
                            ordinal: 0,
                            at: self.env.clock().now(),
                        });
                        self.retained_task(request.id, id)
                    });
                    return Err(preparation_failure(&request, failure, cost, retained));
                }
                if stop.requested().is_some() {
                    // The exchange finished but its result is not used; it
                    // exited, so nothing is retained.
                    return Err(preparation_failure(&request, cancelled(), cost, None));
                }
                self.env.clock().advance(self.profile.latency);
                let acquired = self.env.credentials().acquire(
                    request.binding.as_ref(),
                    self.env.clock().now(),
                    Some(lifetime),
                );
                match acquired {
                    Ok(generation) => {
                        credential = Some(self.env.ledger().own(
                            "credential",
                            Some(request.id),
                            LiveResources {
                                bytes: 256,
                                ..LiveResources::default()
                            },
                        ));
                        Some(generation)
                    }
                    Err(failure) => {
                        return Err(preparation_failure(&request, failure, cost, None));
                    }
                }
            }
        };
        let grant = SimGrant {
            operation: request.id,
            generation,
            binding: request.binding.clone(),
            material: self.materials.fetch_add(1, Ordering::SeqCst) + 1,
            credential,
        };
        Ok(Prepared {
            reject_grant: crate::workspace_browser::contract::release_idle_prepared,
            request,
            started_at,
            generation,
            grant,
            reservations,
            preparation_cost: cost,
        })
    }

    fn begin(
        &self,
        prepared: PreparedOperation<SimGrant>,
        work: NamespaceWork<SimContinuation>,
        stop: SimStop,
        authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<SimOperation> {
        let path = match self.admit_begin(&prepared, &work, &stop) {
            Ok(path) => path,
            Err(failure) => return Err(prepared.reject(failure)),
        };
        let (slice, grant, reservations, preparation_cost) = prepared.into_parts();
        let order = self.namespace.order();
        let cursor = |name: &[u8]| Cursor {
            key: order.key(name),
            name: name.to_vec(),
        };
        let mut delivered = None;
        let mut through = None;
        if let NativeScope::KeyRange {
            after,
            through: end,
        } = &slice.scope
        {
            delivered = after.as_ref().map(|key| cursor(key.name.bytes()));
            through = end.as_ref().map(|key| order.key(key.name.bytes()));
        }
        let mut stream = StreamState::default();
        let mut connection = None;
        let mut pending = VecDeque::new();
        let operation_work = match work {
            NamespaceWork::Probes(batch) => Work::Probes { batch, next: 0 },
            NamespaceWork::Enumerate(start) => {
                match start {
                    EnumerationStart::Beginning => {}
                    EnumerationStart::StartAfter(key) => {
                        delivered = Some(cursor(key.name.bytes()));
                    }
                    EnumerationStart::Continuation(SimContinuation::Token(token)) => {
                        delivered = Some(cursor(&token.after));
                    }
                    EnumerationStart::Continuation(SimContinuation::Stream(resumed)) => {
                        stream = StreamState {
                            opened: true,
                            directory: Some(resumed.directory),
                            position: resumed.position,
                            emitted: resumed.emitted,
                            data_eof: resumed.data_eof,
                            truncated: false,
                        };
                        pending = resumed
                            .undelivered
                            .into_iter()
                            .map(|batch| Queued {
                                step: DriverStep::Batch(batch),
                                cursor: None,
                            })
                            .collect();
                        connection = Some(resumed.descriptor);
                    }
                }
                Work::Enumerate
            }
        };
        // Token/Range servers resume strictly after the delivered position.
        let position = delivered.as_ref().map(|cursor: &Cursor| cursor.key.clone());
        let last_key = delivered.as_ref().and_then(|cursor| {
            // An object-store marker ending in the delimiter names a prefix.
            let facet =
                if self.profile.mechanics == SimMechanics::Token && cursor.name.ends_with(b"/") {
                    crate::workspace_browser::wire::BrowserFacet::Prefix
                } else {
                    self.namespace.file_facet()
                };
            RawName::new(cursor.name.clone(), MAX_BROWSER_RAW_NAME_BYTES)
                .ok()
                .map(|name| RawKey {
                    name,
                    comparator: self.profile.comparator(),
                    facet,
                })
        });
        let rng = match self.profile.reply_order {
            // Core operation IDs are process-global (and other tests may mint
            // them concurrently). Replay randomness belongs to this Driver.
            ReplyOrder::Seeded(seed) => self.env.rng(seed ^ grant.material),
            _ => self.env.rng(grant.material),
        };
        Ok(SimOperation {
            env: self.env.clone(),
            namespace: self.namespace.clone(),
            profile: Arc::clone(&self.profile),
            handles: Arc::clone(&self.handles),
            slice,
            grant: Some(grant),
            reservations: Some(reservations),
            preparation_cost,
            stop,
            authority,
            path,
            work: operation_work,
            ordinals: HashMap::new(),
            cost: WorkCost::default(),
            terminal: false,
            misuse: 0,
            idle_deadline: None,
            stream_ticket: None,
            stream_cost: WorkCost::default(),
            omissions: OmissionCounts::default(),
            hidden: 0,
            first_dispatch: None,
            last_completion: None,
            pending,
            position,
            through,
            last_key,
            delivered,
            server_done: false,
            end: None,
            connection,
            connection_lost: false,
            sftp: None,
            stream,
            unanswered: Vec::new(),
            stuck: Vec::new(),
            rng,
        })
    }
}

/// Native position after a server entry: where a resumed listing continues.
#[derive(Clone, Debug)]
struct Cursor {
    key: OrderKey,
    name: Vec<u8>,
}

/// A step ready for the core; `cursor` is the server position its batch covers.
struct Queued {
    step: DriverStep,
    cursor: Option<Cursor>,
}

enum Work {
    Enumerate,
    Probes {
        batch: NameBindingProbeBatch,
        next: usize,
    },
}

struct InFlight {
    request: u64,
    ticket: DispatchTicket,
    /// None: the server answered EOF.
    names: Option<Vec<Vec<u8>>>,
}

/// An admitted attempt whose reply had not arrived when the operation stopped.
struct Unanswered {
    ticket: DispatchTicket,
    hold: Option<HoldId>,
}

struct Arrived {
    result: Result<ObservationEvidence, BrowserFailure>,
    entries: Vec<SimEntry>,
    eof: bool,
}

struct HandleState {
    #[allow(
        dead_code,
        reason = "Native handle-incarnation diagnostic, never wire authority"
    )]
    incarnation: HandleIncarnation,
    directory: ObjectId,
    server_position: Option<OrderKey>,
    server_eof: bool,
    next_request: u64,
    next_deliver: u64,
    in_flight: Vec<InFlight>,
    arrived: BTreeMap<u64, Arrived>,
    eof_seen: bool,
    eof_delivered: bool,
}

#[derive(Default)]
struct StreamState {
    opened: bool,
    directory: Option<ObjectId>,
    position: Option<OrderKey>,
    emitted: usize,
    data_eof: bool,
    truncated: bool,
}

struct ServerChunk {
    entries: Vec<SimEntry>,
    eof: bool,
}

enum ServerPage {
    Listed {
        device: u64,
        entries: Vec<(OrderKey, SimEntry)>,
        more: bool,
    },
    Observation(DirectoryObservation),
}

/// A step to return at once from inside a helper (boxed: `DriverStep` is large).
type Early = Box<DriverStep>;

enum ReplyOutcome {
    Arrived,
    Failed(BrowserFailure),
    /// Stopped while the reply was still held: the attempt stays in flight.
    Unanswered(HoldId),
}

/// One finite operation of the fake Driver.
pub(crate) struct SimOperation {
    env: SimEnv,
    namespace: SimNamespace,
    profile: Arc<SimSourceProfile>,
    handles: Arc<AtomicU64>,
    slice: OperationSlice,
    grant: Option<SimGrant>,
    reservations: Option<Box<dyn RetainedOwnership>>,
    preparation_cost: WorkCost,
    stop: SimStop,
    authority: Arc<dyn OperationAuthority>,
    path: SimPath,
    work: Work,
    ordinals: HashMap<PointKind, u64>,
    cost: WorkCost,
    terminal: bool,
    misuse: u32,
    idle_deadline: Option<Tick>,
    stream_ticket: Option<DispatchTicket>,
    stream_cost: WorkCost,
    omissions: OmissionCounts,
    hidden: u64,
    first_dispatch: Option<Tick>,
    last_completion: Option<Tick>,
    pending: VecDeque<Queued>,
    /// Server position of the next page (Token/Range).
    position: Option<OrderKey>,
    through: Option<OrderKey>,
    /// Last projected key queued, for batch scopes.
    last_key: Option<RawKey>,
    /// Server position covered by batches the core actually received.
    delivered: Option<Cursor>,
    server_done: bool,
    /// The End actually returned to the core.
    end: Option<EnumerationEndEvidence>,
    connection: Option<SimOwnership>,
    connection_lost: bool,
    sftp: Option<HandleState>,
    stream: StreamState,
    unanswered: Vec<Unanswered>,
    stuck: Vec<Box<dyn RetainedOwnership>>,
    rng: SimRng,
}

impl SimOperation {
    #[allow(dead_code, reason = "Single-operation Driver harness diagnostic")]
    pub(crate) fn slice(&self) -> &OperationSlice {
        &self.slice
    }

    /// `next` calls after a terminal step (a core misuse the harness counts).
    #[allow(dead_code, reason = "Single-operation Driver harness diagnostic")]
    pub(crate) fn misuse(&self) -> u32 {
        self.misuse
    }

    /// Entries the fake server dropped without telling the client (oracle only).
    #[allow(dead_code, reason = "Single-operation Driver harness diagnostic")]
    pub(crate) fn hidden_omissions(&self) -> u64 {
        self.hidden
    }

    fn cx(&self) -> PointCx<'_> {
        PointCx {
            env: &self.env,
            namespace: &self.namespace,
            path: &self.path,
            operation: self.slice.id,
            binding: self.slice.binding.as_ref(),
            expiry: self
                .slice
                .generation
                .and_then(|generation| generation.expires),
            stop: &self.stop,
        }
    }

    async fn point(
        &mut self,
        kind: PointKind,
        deadline: Option<Tick>,
        interruptible: bool,
    ) -> PointOutcome {
        let ordinal = self.ordinals.entry(kind).or_insert(0);
        let current = *ordinal;
        *ordinal += 1;
        reach(&self.cx(), kind, current, deadline, interruptible).await
    }

    fn stopped(&self) -> bool {
        self.stop.requested().is_some()
    }

    /// A failed attempt after a stop request reports Stopped, not the failure.
    fn stopped_or(&self, failure: BrowserFailure) -> DriverStep {
        if self.stopped() {
            DriverStep::Stopped
        } else {
            DriverStep::Failed(failure)
        }
    }

    fn now(&self) -> Tick {
        self.env.clock().now()
    }

    /// Dispatch point plus admission of one physical attempt.
    async fn dispatch(
        &mut self,
        action: AccessAction,
        scope: NativeScope,
        attempt: u32,
    ) -> Result<DispatchTicket, Early> {
        let outcome = self.point(PointKind::Dispatch, None, true).await;
        if let Some(HoldEnd::Stopped(id) | HoldEnd::Deadline(id)) = outcome.hold {
            // Nothing was sent yet: no work keeps running behind this hold.
            self.env.injector().abandon(id, None);
        }
        if self.stopped() {
            return Err(Box::new(DriverStep::Stopped));
        }
        if let Some(failure) = outcome.fail {
            return Err(Box::new(DriverStep::Failed(failure)));
        }
        let now = self.now();
        let intent = RequestIntent {
            action,
            scope,
            // The protocol loop counts retries from zero; authority attempts
            // are one-based, as in every real Driver.
            attempt: attempt + 1,
            requested_deadline: if self.profile.mechanics == SimMechanics::Stream {
                self.slice.deadline
            } else {
                tick_after(now, self.profile.attempt_timeout).unwrap_or(now)
            },
            reserved_input_bytes: self.profile.page_entries as u64 * 256,
        };
        match self.authority.admit_request(&self.slice, intent) {
            Ok(ticket) => {
                self.first_dispatch.get_or_insert(ticket.dispatched_at);
                Ok(ticket)
            }
            Err(failure) => Err(Box::new(DriverStep::Failed(failure))),
        }
    }

    /// Reply point: injections, then a hold bounded by the attempt deadline,
    /// then latency. A timed-out attempt's late reply is discarded; a stop
    /// while held leaves the attempt in flight for `finish` to drain.
    async fn await_reply(&mut self, deadline: Tick) -> ReplyOutcome {
        let outcome = self.point(PointKind::Reply, Some(deadline), true).await;
        match outcome.hold {
            Some(HoldEnd::Stopped(id)) => ReplyOutcome::Unanswered(id),
            Some(HoldEnd::Deadline(id)) => {
                self.env.injector().abandon(id, None);
                ReplyOutcome::Failed(sim_failure(BrowserErrorCode::EndpointUnavailable))
            }
            _ => {
                self.env.clock().advance(self.profile.latency);
                outcome
                    .fail
                    .map_or(ReplyOutcome::Arrived, ReplyOutcome::Failed)
            }
        }
    }

    /// Keeps a stopped attempt's ticket in flight and reports Stopped.
    fn leave_unanswered(&mut self, ticket: DispatchTicket, hold: HoldId) -> DriverStep {
        self.unanswered.push(Unanswered {
            ticket,
            hold: Some(hold),
        });
        DriverStep::Stopped
    }

    fn complete(
        &mut self,
        ticket: DispatchTicket,
        result: Result<(), BrowserFailure>,
        cost: WorkCost,
    ) -> Result<ObservationEvidence, BrowserFailure> {
        let completed_at = self.now();
        add_cost(&mut self.cost, cost);
        self.last_completion = Some(completed_at);
        match self.authority.complete_request(
            ticket,
            RequestOutcome {
                completed_at,
                result,
                cost,
            },
        ) {
            CompletionDecision::Observed(observed) => Ok(observed.evidence),
            CompletionDecision::Refused(refused) => Err(refused.failure),
            CompletionDecision::InvalidTicket(_) => Err(sim_failure(BrowserErrorCode::Protocol)),
        }
    }

    fn queue(&mut self, step: DriverStep, cursor: Option<Cursor>) {
        self.pending.push_back(Queued { step, cursor });
    }

    /// Hands the next ready step to the core through the Deliver point. A
    /// batch whose delivery is stopped stays queued: it was not delivered.
    async fn next_queued(&mut self) -> DriverStep {
        let Some(queued) = self.pending.pop_front() else {
            return DriverStep::Failed(sim_failure(BrowserErrorCode::Protocol));
        };
        if !matches!(queued.step, DriverStep::Batch(_) | DriverStep::Probe { .. }) {
            return queued.step;
        }
        let outcome = self.point(PointKind::Deliver, None, true).await;
        if let Some(HoldEnd::Stopped(id) | HoldEnd::Deadline(id)) = outcome.hold {
            self.env.injector().abandon(id, None);
        }
        if self.stopped() {
            self.pending.push_front(queued);
            return DriverStep::Stopped;
        }
        if let Some(ticket) = &self.stream_ticket
            && let Err(refused) = self.authority.admit_delivery(ticket)
        {
            return self.stopped_or(refused.failure);
        }
        if queued.cursor.is_some() {
            self.delivered = queued.cursor;
        }
        queued.step
    }

    fn identity_of(
        &self,
        object: ObjectId,
        device: u64,
        born: Tick,
    ) -> Option<NativeObjectIdentity> {
        match self.profile.traits.identity.value {
            Some(CrossOperationIdentity::DevInoBirthtime) => Some(NativeObjectIdentity::Local {
                device,
                inode: object.get(),
                birth_seconds: (born.0 / 1_000) as i64,
                birth_nanos: ((born.0 % 1_000) * 1_000_000) as u32,
            }),
            Some(CrossOperationIdentity::HdfsFileId) => {
                Some(NativeObjectIdentity::Hdfs { file_id: object.0 })
            }
            _ => None,
        }
    }

    fn directory_identity(&self, directory: ObjectId) -> Option<NativeObjectIdentity> {
        let (device, born) = self
            .namespace
            .directory_facts(directory)
            .unwrap_or((0, Tick(0)));
        self.identity_of(directory, device, born)
    }

    /// Resolves the bound directory now. Sources with cross-operation
    /// identity compare it with the identity recorded for this epoch, for
    /// listings and probes alike: a path never silently rebinds.
    fn observe_directory(&self) -> Result<ObjectId, DirectoryObservation> {
        let directory = match self.namespace.resolve(&self.path) {
            Resolution::Directory(directory) => directory,
            Resolution::Missing { .. } => return Err(DirectoryObservation::AbsentInAuthorizedView),
            Resolution::NotDirectory { .. } => {
                return Err(DirectoryObservation::ReplacedByNonDirectory);
            }
            Resolution::Symlink { .. } => return Err(DirectoryObservation::RefusedPath),
        };
        if self.directory_identity(directory).is_none() {
            return Ok(directory);
        }
        match (
            &self.slice.directory.expected_identity,
            self.directory_identity(directory),
        ) {
            (Some(previous), Some(current)) if *previous != current => {
                Err(DirectoryObservation::IdentityChanged {
                    previous: previous.clone(),
                    current,
                })
            }
            _ => Ok(directory),
        }
    }

    fn project(&self, entry: &SimEntry, device: u64) -> Option<NativeEntry> {
        let name = RawName::new(entry.name.clone(), MAX_BROWSER_RAW_NAME_BYTES).ok()?;
        let metadata = self.profile.traits.metadata.value;
        let has = |field: fn(&crate::workspace_browser::contract::NaturalMetadata) -> bool| {
            metadata.as_ref().is_some_and(field)
        };
        let statable = entry.node != SimNode::Unstatable;
        let device = if entry.node == SimNode::Directory {
            self.namespace
                .directory_facts(entry.object)
                .map_or(device, |(device, _)| device)
        } else {
            device
        };
        Some(NativeEntry {
            key: RawKey {
                name,
                comparator: self.profile.comparator(),
                facet: entry.facet,
            },
            kind: entry.kind(),
            identity: if statable {
                self.identity_of(entry.object, device, entry.born)
            } else {
                None
            },
            size: if has(|metadata| metadata.size) {
                entry.size()
            } else {
                None
            },
            modified: (statable && has(|metadata| metadata.modified)).then(|| {
                BrowserModifiedTime {
                    unix_seconds: (entry.modified.0 / 1_000) as i64,
                    nanoseconds: ((entry.modified.0 % 1_000) * 1_000_000) as u32,
                    precision: self.profile.time_precision,
                }
            }),
            etag: (statable && has(|metadata| metadata.etag))
                .then(|| format!("\"{:x}-{}\"", entry.object.get(), entry.version)),
        })
    }

    /// Projects server entries; names over the wire raw-name ceiling are
    /// counted as unrepresentable, never truncated.
    fn project_all(&mut self, entries: &[SimEntry], device: u64) -> (Vec<NativeEntry>, u64) {
        let mut projected = Vec::with_capacity(entries.len());
        let mut unrepresentable = 0;
        for entry in entries {
            match self.project(entry, device) {
                Some(native) => projected.push(native),
                None => unrepresentable += 1,
            }
        }
        self.omissions.unrepresentable += unrepresentable;
        (projected, unrepresentable)
    }

    fn batch(
        &self,
        entries: Vec<NativeEntry>,
        scope: NativeScope,
        evidence: ObservationEvidence,
        unrepresentable: u64,
    ) -> NativeBatch {
        let bytes = entries
            .iter()
            .map(|entry| 96 + entry.key.name.bytes().len() as u64)
            .sum();
        let omissions = OmissionCounts {
            unrepresentable,
            ..OmissionCounts::default()
        };
        NativeBatch {
            basis: self.profile.end_basis(&scope).after_end(omissions),
            entries,
            scope,
            evidence,
            omissions,
            directory: if self.slice.directory.expected_identity.is_none()
                || self.profile.traits.identity.value == Some(CrossOperationIdentity::None)
            {
                DirectoryObservation::NotObservable
            } else {
                DirectoryObservation::Unchanged
            },
            ownership: Box::new(self.env.ledger().own(
                "batch",
                Some(self.slice.id),
                LiveResources {
                    bytes,
                    ..LiveResources::default()
                },
            )),
        }
    }

    fn observation_batch(
        &self,
        observation: DirectoryObservation,
        evidence: ObservationEvidence,
    ) -> NativeBatch {
        NativeBatch {
            entries: Vec::new(),
            scope: self.slice.scope.clone(),
            evidence,
            basis: CompletenessBasis::Unknown,
            omissions: OmissionCounts::default(),
            directory: observation,
            ownership: Box::new(self.env.ledger().own(
                "batch",
                Some(self.slice.id),
                LiveResources::default(),
            )),
        }
    }

    fn end_evidence(&self, legal: bool, basis: CompletenessBasis) -> EnumerationEndEvidence {
        let start = self.first_dispatch.unwrap_or_else(|| self.now());
        EnumerationEndEvidence {
            pass: self.slice.pass,
            directory_epoch: self.slice.directory.directory_epoch,
            capability_epoch: self.slice.capability_epoch,
            scope: self.slice.scope.clone(),
            interval: ObservationInterval {
                start,
                end: self.last_completion.unwrap_or(start),
            },
            signal: self.profile.traits.completion.value.unwrap_or(
                crate::workspace_browser::contract::CompletionSignal::BoundedResponseEnd,
            ),
            legal_protocol_end: legal,
            all_dispatched_results_processed: true,
            binding_and_query_still_applicable: !self
                .env
                .credentials()
                .is_revoked(self.slice.binding.as_ref()),
            consistency: self
                .profile
                .traits
                .consistency
                .value
                .unwrap_or(PageConsistency::Unknown),
            basis,
            omissions: self.omissions,
        }
    }

    /// Builds the End step; `next` records it once it reaches the core.
    fn end_step(&mut self, legal: bool, basis: CompletenessBasis) -> DriverStep {
        self.server_done = true;
        DriverStep::End(self.end_evidence(legal, basis))
    }

    fn backpressure_lapsed(&self) -> bool {
        !self.profile.backpressure_tolerant
            && self.connection.is_some()
            && !self.server_done
            && self
                .idle_deadline
                .is_some_and(|deadline| self.now() > deadline)
    }

    async fn step(&mut self, demand: BatchDemand) -> DriverStep {
        if self.stopped() {
            return DriverStep::Stopped;
        }
        if !self.pending.is_empty() {
            return self.next_queued().await;
        }
        if self.backpressure_lapsed() {
            // The peer could not hold its stream open for a slow consumer.
            self.connection_lost = true;
            return DriverStep::Failed(limited(
                BrowserErrorCode::Limit,
                BrowserLimitReason::Backpressure,
            ));
        }
        if matches!(self.work, Work::Probes { .. }) {
            return self.next_probe().await;
        }
        match self.profile.mechanics {
            SimMechanics::Token => self.next_page(demand, false).await,
            SimMechanics::Range => self.next_page(demand, true).await,
            SimMechanics::Handle => self.next_handle(demand).await,
            SimMechanics::Stream => self.next_stream(demand).await,
        }
    }

    fn page_scope(&self) -> NativeScope {
        match self.profile.mechanics {
            SimMechanics::Token => NativeScope::KeyRange {
                after: self.last_key.clone(),
                through: None,
            },
            _ => NativeScope::Directory,
        }
    }

    fn read_page(&self, limit: usize) -> ServerPage {
        let directory = match self.observe_directory() {
            Ok(directory) => directory,
            // S3 prefixes are not entities: a missing prefix lists empty.
            Err(_) if self.profile.mechanics == SimMechanics::Token => {
                return ServerPage::Listed {
                    device: 0,
                    entries: Vec::new(),
                    more: false,
                };
            }
            Err(observation) => return ServerPage::Observation(observation),
        };
        let device = self
            .namespace
            .volume_of(directory)
            .map_or(0, |volume| volume.device);
        let (mut entries, mut more) = self
            .namespace
            .list_after(directory, self.position.as_ref(), limit)
            .unwrap_or_default();
        if let Some(through) = &self.through
            && let Some(cut) = entries.iter().position(|(key, _)| key > through)
        {
            entries.truncate(cut);
            more = false;
        }
        if let (Some(through), Some((last, _))) = (&self.through, entries.last())
            && last == through
        {
            more = false;
        }
        ServerPage::Listed {
            device,
            entries,
            more,
        }
    }

    /// Token (S3) and Range (HDFS) pages: one admitted request per page.
    async fn next_page(&mut self, demand: BatchDemand, range: bool) -> DriverStep {
        if self.server_done {
            let basis = self.profile.end_basis(&self.slice.scope);
            return self.end_step(true, basis);
        }
        let limit = if range {
            self.profile.page_entries
        } else {
            self.profile.page_entries.min(demand.entries)
        }
        .max(1);
        let mut attempt = 0;
        loop {
            let scope = self.page_scope();
            let ticket = match self
                .dispatch(AccessAction::Enumerate, scope.clone(), attempt)
                .await
            {
                Ok(ticket) => ticket,
                Err(step) => return *step,
            };
            let deadline = ticket.deadline;
            let page = self.read_page(limit);
            let result = match self.await_reply(deadline).await {
                ReplyOutcome::Arrived => Ok(()),
                ReplyOutcome::Failed(failure) => Err(failure),
                ReplyOutcome::Unanswered(hold) => return self.leave_unanswered(ticket, hold),
            };
            let listed = match &page {
                ServerPage::Listed { entries, .. } => entries.len() as u64,
                ServerPage::Observation(_) => 0,
            };
            let cost = WorkCost {
                logical_requests: u64::from(attempt == 0),
                physical_attempts: 1,
                retries: u64::from(attempt > 0),
                source_bytes: 512 + listed * 128,
                decoded_bytes: listed * 96,
                entries: listed,
                ..WorkCost::default()
            };
            match self.complete(ticket, result, cost) {
                Ok(evidence) => return self.accept_page(page, evidence, demand).await,
                Err(failure) => {
                    if self.stopped() {
                        return DriverStep::Stopped;
                    }
                    if transient(&failure) && attempt < self.profile.retries {
                        attempt += 1;
                        self.env.clock().advance(self.profile.retry_backoff);
                        continue;
                    }
                    return DriverStep::Failed(failure);
                }
            }
        }
    }

    async fn accept_page(
        &mut self,
        page: ServerPage,
        evidence: ObservationEvidence,
        demand: BatchDemand,
    ) -> DriverStep {
        let (device, entries, more) = match page {
            ServerPage::Observation(observation) => {
                self.server_done = true;
                let failure = observation_failure(&observation);
                let batch = self.observation_batch(observation, evidence);
                self.queue(DriverStep::Batch(batch), None);
                self.queue(DriverStep::Failed(failure), None);
                return self.next_queued().await;
            }
            ServerPage::Listed {
                device,
                entries,
                more,
            } => (device, entries, more),
        };
        if let Some((key, _)) = entries.last() {
            self.position = Some(key.clone());
        }
        if !more {
            self.server_done = true;
        }
        // A server batch larger than the native demand is split into funded
        // pages without new requests (HDFS 4,096 statuses → 500-row pages).
        let chunk_rows = demand.entries.max(1);
        let chunks: Vec<&[(OrderKey, SimEntry)]> = if entries.is_empty() {
            vec![&[]]
        } else {
            entries.chunks(chunk_rows).collect()
        };
        let count = chunks.len();
        for (index, chunk) in chunks.into_iter().enumerate() {
            let server: Vec<SimEntry> = chunk.iter().map(|(_, entry)| entry.clone()).collect();
            let cursor = chunk.last().map(|(key, entry)| Cursor {
                key: key.clone(),
                name: entry.name.clone(),
            });
            let (projected, unrepresentable) = self.project_all(&server, device);
            let after = self.last_key.clone();
            if let Some(last) = projected.last() {
                self.last_key = Some(last.key.clone());
            }
            let final_chunk = index + 1 == count && !more;
            let scope = NativeScope::KeyRange {
                after,
                through: if final_chunk {
                    None
                } else {
                    self.last_key.clone()
                },
            };
            let batch = self.batch(projected, scope, evidence.clone(), unrepresentable);
            self.queue(DriverStep::Batch(batch), cursor);
        }
        if self.server_done {
            let basis = self.profile.end_basis(&self.slice.scope);
            let end = self.end_step(true, basis);
            self.queue(end, None);
        }
        self.next_queued().await
    }

    /// SFTP OPENDIR: no I/O happened in `begin`.
    async fn open_handle(&mut self) -> Result<(), Early> {
        let ticket = self
            .dispatch(AccessAction::Enumerate, NativeScope::Directory, 0)
            .await?;
        let resolution = self.namespace.resolve(&self.path);
        let (result, directory) = match (self.await_reply(ticket.deadline).await, resolution) {
            (ReplyOutcome::Unanswered(hold), _) => {
                return Err(Box::new(self.leave_unanswered(ticket, hold)));
            }
            (ReplyOutcome::Failed(failure), _) => (Err(failure), None),
            (ReplyOutcome::Arrived, Resolution::Directory(directory)) => (Ok(()), Some(directory)),
            (ReplyOutcome::Arrived, Resolution::Symlink { .. }) => {
                (Err(sim_failure(BrowserErrorCode::UnsupportedPath)), None)
            }
            // NO_SUCH_FILE collapses ENOENT/ENOTDIR: not proof of anything.
            (ReplyOutcome::Arrived, _) => (Err(sim_failure(BrowserErrorCode::UnknownCause)), None),
        };
        let cost = WorkCost {
            logical_requests: 1,
            physical_attempts: 1,
            source_bytes: 64,
            ..WorkCost::default()
        };
        if let Err(failure) = self.complete(ticket, result, cost) {
            return Err(Box::new(self.stopped_or(failure)));
        }
        let Some(directory) = directory else {
            return Err(Box::new(DriverStep::Failed(sim_failure(
                BrowserErrorCode::Protocol,
            ))));
        };
        self.connection = Some(self.env.ledger().own(
            "sftp-handle",
            Some(self.slice.id),
            LiveResources {
                file_descriptors: 1,
                sockets: 1,
                ..LiveResources::default()
            },
        ));
        self.sftp = Some(HandleState {
            incarnation: HandleIncarnation(self.handles.fetch_add(1, Ordering::SeqCst) + 1),
            directory,
            server_position: None,
            server_eof: false,
            next_request: 0,
            next_deliver: 0,
            in_flight: Vec::new(),
            arrived: BTreeMap::new(),
            eof_seen: false,
            eof_delivered: false,
        });
        Ok(())
    }

    /// Server side of READDIR: names are read from the open directory stream
    /// at dispatch; the stream answers EOF once it is exhausted.
    fn server_readdir(&mut self) -> Option<Vec<Vec<u8>>> {
        let limit = self.profile.page_entries.max(1);
        let state = self.sftp.as_mut()?;
        if state.server_eof {
            return None;
        }
        match self
            .namespace
            .list_after(state.directory, state.server_position.as_ref(), limit)
        {
            Some((entries, _)) if !entries.is_empty() => {
                state.server_position = entries.last().map(|(key, _)| key.clone());
                Some(entries.into_iter().map(|(_, entry)| entry.name).collect())
            }
            _ => {
                state.server_eof = true;
                None
            }
        }
    }

    async fn dispatch_readdir(&mut self) -> Result<(), Early> {
        let ticket = self
            .dispatch(AccessAction::Enumerate, NativeScope::Directory, 0)
            .await?;
        let names = self.server_readdir();
        let Some(state) = self.sftp.as_mut() else {
            return Err(Box::new(DriverStep::Failed(sim_failure(
                BrowserErrorCode::Protocol,
            ))));
        };
        let request = state.next_request;
        state.next_request += 1;
        state.in_flight.push(InFlight {
            request,
            ticket,
            names,
        });
        Ok(())
    }

    /// One reply arrives in the profile's arrival order. Attributes are
    /// produced now (lstat at reply time): a name deleted or failing since its
    /// READDIR is skipped silently when the server has that quirk.
    async fn receive_reply(&mut self) -> Result<(), Early> {
        let order = self.profile.reply_order;
        let Some(state) = self.sftp.as_mut() else {
            return Err(Box::new(DriverStep::Failed(sim_failure(
                BrowserErrorCode::Protocol,
            ))));
        };
        if state.in_flight.is_empty() {
            return Err(Box::new(DriverStep::Failed(sim_failure(
                BrowserErrorCode::Protocol,
            ))));
        }
        let lowest = (0..state.in_flight.len())
            .min_by_key(|index| state.in_flight[*index].request)
            .unwrap_or(0);
        let index = match order {
            ReplyOrder::Dispatch => lowest,
            ReplyOrder::Reversed => (0..state.in_flight.len())
                .max_by_key(|index| state.in_flight[*index].request)
                .unwrap_or(0),
            ReplyOrder::EofFirst => state
                .in_flight
                .iter()
                .position(|flight| flight.names.is_none())
                .unwrap_or(lowest),
            ReplyOrder::Seeded(_) => self.rng.index(state.in_flight.len()),
        };
        let flight = state.in_flight.remove(index);
        let directory = state.directory;
        let result = match self.await_reply(flight.ticket.deadline).await {
            ReplyOutcome::Arrived => Ok(()),
            ReplyOutcome::Failed(failure) => Err(failure),
            ReplyOutcome::Unanswered(hold) => {
                return Err(Box::new(self.leave_unanswered(flight.ticket, hold)));
            }
        };
        let mut entries = Vec::new();
        let mut skipped = 0;
        for name in flight.names.iter().flatten() {
            match self.namespace.lookup(directory, name) {
                Some(found) if found.node != SimNode::Unstatable => entries.push(SimEntry {
                    name: name.clone(),
                    ..found
                }),
                found if self.profile.quirks.skip_unstatable => {
                    let _ = found;
                    skipped += 1;
                }
                Some(found) => entries.push(SimEntry {
                    name: name.clone(),
                    ..found
                }),
                None => skipped += 1,
            }
        }
        self.hidden += skipped;
        let count = entries.len() as u64;
        let cost = WorkCost {
            logical_requests: 1,
            physical_attempts: 1,
            read_ahead: u64::from(self.profile.read_ahead > 1),
            source_bytes: 64 + count * 128,
            decoded_bytes: count * 96,
            entries: count,
            ..WorkCost::default()
        };
        let eof = flight.names.is_none();
        let result = self.complete(flight.ticket, result, cost);
        if let Some(state) = self.sftp.as_mut() {
            state.eof_seen |= eof;
            state.arrived.insert(
                flight.request,
                Arrived {
                    result,
                    entries,
                    eof,
                },
            );
        }
        Ok(())
    }

    /// SFTP: bounded read-ahead, replies delivered in request order, End only
    /// after the EOF and every reply dispatched before it are processed.
    async fn next_handle(&mut self, demand: BatchDemand) -> DriverStep {
        if self.sftp.is_none()
            && let Err(step) = self.open_handle().await
        {
            return *step;
        }
        loop {
            if self.stopped() {
                return DriverStep::Stopped;
            }
            let Some(state) = self.sftp.as_mut() else {
                return DriverStep::Failed(sim_failure(BrowserErrorCode::Protocol));
            };
            if let Some(arrived) = state.arrived.remove(&state.next_deliver) {
                state.next_deliver += 1;
                let evidence = match arrived.result {
                    Ok(evidence) => evidence,
                    Err(failure) => return DriverStep::Failed(failure),
                };
                if arrived.eof {
                    state.eof_delivered = true;
                    continue;
                }
                let device = self
                    .namespace
                    .volume_of(state.directory)
                    .map_or(0, |volume| volume.device);
                // One NAME reply larger than the native demand becomes several
                // funded batches with that reply's evidence, without new requests.
                for chunk in arrived.entries.chunks(demand.entries.max(1)) {
                    let (projected, unrepresentable) = self.project_all(chunk, device);
                    let batch = self.batch(
                        projected,
                        NativeScope::Directory,
                        evidence.clone(),
                        unrepresentable,
                    );
                    self.queue(DriverStep::Batch(batch), None);
                }
                if self.pending.is_empty() {
                    // An empty NAME reply carries no entries; keep reading.
                    continue;
                }
                return self.next_queued().await;
            }
            if state.eof_delivered && state.in_flight.is_empty() && state.arrived.is_empty() {
                let basis = self.profile.end_basis(&self.slice.scope);
                return self.end_step(true, basis);
            }
            let dispatch =
                state.in_flight.len() < self.profile.read_ahead.max(1) && !state.eof_seen;
            if dispatch {
                if let Err(step) = self.dispatch_readdir().await {
                    return *step;
                }
                continue;
            }
            if let Err(step) = self.receive_reply().await {
                return *step;
            }
        }
    }

    /// Forward stream: entries are emitted one by one from the live directory.
    /// Truncation is declared only when an entry beyond the peer limit exists.
    fn server_emit(&mut self, limit: usize) -> ServerChunk {
        let mut entries = Vec::new();
        let Some(directory) = self.stream.directory else {
            return ServerChunk { entries, eof: true };
        };
        let quirks = self.profile.quirks;
        while entries.len() < limit {
            let Some((page, _)) =
                self.namespace
                    .list_after(directory, self.stream.position.as_ref(), 1)
            else {
                return ServerChunk { entries, eof: true };
            };
            let Some((key, entry)) = page.into_iter().next() else {
                return ServerChunk { entries, eof: true };
            };
            if (quirks.hide_dot_names && entry.name.starts_with(b"."))
                || (quirks.skip_unstatable && entry.node == SimNode::Unstatable)
            {
                self.stream.position = Some(key);
                self.hidden += 1;
                continue;
            }
            if let Some((cap, _)) = quirks.truncate_after
                && self.stream.emitted >= cap
            {
                self.stream.truncated = true;
                return ServerChunk { entries, eof: true };
            }
            self.stream.position = Some(key);
            self.stream.emitted += 1;
            entries.push(entry);
        }
        ServerChunk {
            entries,
            eof: false,
        }
    }

    /// Opens the Local directory stream or the FTP MLSD transfer.
    async fn open_stream(&mut self) -> Result<(), Early> {
        let ticket = self
            .dispatch(AccessAction::Enumerate, NativeScope::Directory, 0)
            .await?;
        let observed = self.observe_directory();
        let reply = match self.await_reply(ticket.deadline).await {
            ReplyOutcome::Unanswered(hold) => {
                return Err(Box::new(self.leave_unanswered(ticket, hold)));
            }
            reply => reply,
        };
        let local = self.profile.is_local();
        let result = match (&reply, &observed) {
            (ReplyOutcome::Failed(failure), _) => Err(failure.clone()),
            (_, Ok(_)) => Ok(()),
            (_, Err(_)) if local => Ok(()),
            (_, Err(DirectoryObservation::RefusedPath)) => {
                Err(sim_failure(BrowserErrorCode::UnsupportedPath))
            }
            // 550 on MLSD: ambiguous, never an empty directory.
            (_, Err(_)) => Err(sim_failure(BrowserErrorCode::UnknownCause)),
        };
        let cost = WorkCost {
            logical_requests: 1,
            physical_attempts: 1,
            source_bytes: 64,
            ..WorkCost::default()
        };
        let evidence = if result.is_ok() && observed.is_ok() {
            if let Err(refused) = self.authority.admit_delivery(&ticket) {
                let _ = self.complete(ticket, Err(refused.failure.clone()), cost);
                return Err(Box::new(self.stopped_or(refused.failure)));
            }
            let evidence = ObservationEvidence {
                interval: ObservationInterval {
                    start: ticket.dispatched_at,
                    end: self.now(),
                },
                native_sequence: crate::workspace_browser::contract::NativeObservationSequence(
                    ticket.id.0,
                ),
                entry_generation: None,
                directory_epoch: ticket.directory_epoch,
                capability_epoch: ticket.capability_epoch,
            };
            self.stream_ticket = Some(ticket);
            self.stream_cost = cost;
            evidence
        } else {
            match self.complete(ticket, result, cost) {
                Ok(evidence) => evidence,
                Err(failure) => return Err(Box::new(self.stopped_or(failure))),
            }
        };
        let directory = match observed {
            Ok(directory) => directory,
            Err(observation) => {
                self.server_done = true;
                let failure = observation_failure(&observation);
                let batch = self.observation_batch(observation, evidence);
                self.queue(DriverStep::Batch(batch), None);
                self.queue(DriverStep::Failed(failure), None);
                return Err(Box::new(self.next_queued().await));
            }
        };
        let resources = if local {
            LiveResources {
                file_descriptors: 1,
                ..LiveResources::default()
            }
        } else {
            LiveResources {
                sockets: 2,
                ..LiveResources::default()
            }
        };
        self.connection = Some(
            self.env
                .ledger()
                .own("stream", Some(self.slice.id), resources),
        );
        self.stream.opened = true;
        self.stream.directory = Some(directory);
        Ok(())
    }

    /// Data EOF reached: the control completion (FTP) or stream end (Local).
    async fn finish_stream(&mut self) -> DriverStep {
        let outcome = self.point(PointKind::Reply, None, true).await;
        if let Some(HoldEnd::Stopped(id) | HoldEnd::Deadline(id)) = outcome.hold {
            self.env.injector().abandon(id, None);
        }
        if self.stopped() {
            return DriverStep::Stopped;
        }
        self.env.clock().advance(self.profile.latency);
        self.last_completion = Some(self.now());
        self.server_done = true;
        let notice = self.stream.truncated
            && self
                .profile
                .quirks
                .truncate_after
                .is_some_and(|(_, notice)| notice);
        if notice {
            self.omissions.known_truncated = true;
        }
        if let Some(failure) = outcome.fail {
            return DriverStep::Failed(failure);
        }
        let end = if self.profile.is_local() {
            StreamEnd::Clean
        } else {
            self.profile.stream_end
        };
        if let Some(ticket) = self.stream_ticket.take() {
            let result = match end {
                StreamEnd::Clean => Ok(()),
                _ => Err(sim_failure(BrowserErrorCode::EndpointUnavailable)),
            };
            let cost = std::mem::take(&mut self.stream_cost);
            if let Err(failure) = self.complete(ticket, result, cost) {
                return self.stopped_or(failure);
            }
        }
        match end {
            StreamEnd::Clean => {
                let basis = self.profile.end_basis(&self.slice.scope);
                self.end_step(true, basis)
            }
            StreamEnd::ControlFailure => {
                DriverStep::Failed(sim_failure(BrowserErrorCode::EndpointUnavailable))
            }
            StreamEnd::TransportCut => self.end_step(false, CompletenessBasis::Unknown),
        }
    }

    async fn next_stream(&mut self, demand: BatchDemand) -> DriverStep {
        if !self.stream.opened
            && let Err(step) = self.open_stream().await
        {
            return *step;
        }
        if self.stream.data_eof {
            return self.finish_stream().await;
        }
        if self.stream_ticket.is_none() {
            match self
                .dispatch(AccessAction::Enumerate, NativeScope::Directory, 0)
                .await
            {
                Ok(ticket) => {
                    self.stream_ticket = Some(ticket);
                    self.stream_cost = WorkCost {
                        logical_requests: 1,
                        physical_attempts: 1,
                        ..WorkCost::default()
                    };
                }
                Err(step) => return *step,
            }
        }
        let deadline = self
            .stream_ticket
            .as_ref()
            .expect("admitted stream")
            .deadline;
        let result = match self.await_reply(deadline).await {
            ReplyOutcome::Arrived => Ok(()),
            ReplyOutcome::Failed(failure) => Err(failure),
            ReplyOutcome::Unanswered(hold) => {
                let ticket = self.stream_ticket.take().expect("admitted stream");
                return self.leave_unanswered(ticket, hold);
            }
        };
        // The chunk is read when its reply arrives, so a stopped attempt
        // never consumes stream entries the core will not receive.
        let chunk = if result.is_ok() {
            self.server_emit(self.profile.page_entries.min(demand.entries).max(1))
        } else {
            ServerChunk {
                entries: Vec::new(),
                eof: false,
            }
        };
        let count = chunk.entries.len() as u64;
        let cost = WorkCost {
            source_bytes: count * 128,
            decoded_bytes: count * 96,
            entries: count,
            ..WorkCost::default()
        };
        add_cost(&mut self.stream_cost, cost);
        let ticket = self.stream_ticket.as_ref().expect("admitted stream");
        if let Err(failure) =
            result.and_then(|()| self.authority.admit_delivery(ticket).map_err(|r| r.failure))
        {
            self.connection_lost = true;
            return self.stopped_or(failure);
        }
        let evidence = ObservationEvidence {
            interval: ObservationInterval {
                start: ticket.dispatched_at,
                end: self.now(),
            },
            native_sequence: crate::workspace_browser::contract::NativeObservationSequence(
                ticket.id.0,
            ),
            entry_generation: None,
            directory_epoch: ticket.directory_epoch,
            capability_epoch: ticket.capability_epoch,
        };
        self.stream.data_eof = chunk.eof;
        if chunk.entries.is_empty() && chunk.eof {
            return self.finish_stream().await;
        }
        let device = self
            .stream
            .directory
            .and_then(|directory| self.namespace.volume_of(directory))
            .map_or(0, |volume| volume.device);
        let (projected, unrepresentable) = self.project_all(&chunk.entries, device);
        let batch = self.batch(projected, NativeScope::Directory, evidence, unrepresentable);
        self.queue(DriverStep::Batch(batch), None);
        self.next_queued().await
    }

    /// The fake server's answer to one name probe, read at dispatch. The
    /// bound directory is observed first, so a replaced directory is never
    /// probed through its old binding (P1-2).
    fn probe_finding(&self, probe: &NameBindingProbe, kind: ProbeKind) -> ProbeFinding {
        let name = probe.key.name.bytes();
        let observed = self.observe_directory();
        let directory = observed.as_ref().ok().copied();
        let device = directory
            .and_then(|directory| self.namespace.volume_of(directory))
            .map_or(0, |volume| volume.device);
        let found = directory.and_then(|directory| self.namespace.lookup(directory, name));
        let present = |entry: &SimEntry, actual: bool| match self.project(entry, device) {
            Some(native) => ProbeFinding::PresentAt {
                actual_name: actual.then(|| native.key.name.clone()),
                entry: native,
            },
            None => ProbeFinding::Indeterminate {
                failure: Some(limited(
                    BrowserErrorCode::Limit,
                    BrowserLimitReason::UnrepresentableEntries,
                )),
            },
        };
        if let Err(DirectoryObservation::IdentityChanged { .. }) = observed {
            // The binding names an object that is no longer there.
            return ProbeFinding::Indeterminate {
                failure: Some(sim_failure(BrowserErrorCode::ContinuationInvalid)),
            };
        }
        match kind {
            // Exact-name sources return the actual spelling they matched.
            ProbeKind::ExactName => match (&observed, found) {
                (Ok(_), Some(entry)) => present(&entry, true),
                (Ok(_), None) => ProbeFinding::AbsentInAuthorizedViewAt,
                (Err(DirectoryObservation::RefusedPath), _) => ProbeFinding::Indeterminate {
                    failure: Some(sim_failure(BrowserErrorCode::UnsupportedPath)),
                },
                (Err(_), _) => ProbeFinding::Indeterminate {
                    failure: Some(sim_failure(BrowserErrorCode::NotFound)),
                },
            },
            // LSTAT: one NO_SUCH_FILE for ENOENT/ENOTDIR/ELOOP alike.
            ProbeKind::PathResolvable | ProbeKind::OpenedObject => match found {
                Some(entry) => present(&entry, false),
                None => ProbeFinding::AbsentInAuthorizedViewAt,
            },
            // MLST 550: ambiguous refusal, never absence.
            ProbeKind::Ambiguous => match found {
                Some(entry) => present(&entry, true),
                None => ProbeFinding::Indeterminate {
                    failure: Some(sim_failure(BrowserErrorCode::UnknownCause)),
                },
            },
        }
    }

    async fn next_probe(&mut self) -> DriverStep {
        let Work::Probes { batch, next } = &self.work else {
            return DriverStep::Failed(sim_failure(BrowserErrorCode::Protocol));
        };
        let completed = *next;
        let Some(probe) = batch.probes().get(completed).cloned() else {
            return DriverStep::ProbesFinished { completed };
        };
        let kind = self.profile.probe_kind().unwrap_or(ProbeKind::Ambiguous);
        let scope = NativeScope::NameBinding {
            key: probe.key.clone(),
        };
        let ticket = match self.dispatch(AccessAction::ProbeName, scope, 0).await {
            Ok(ticket) => ticket,
            Err(step) => return *step,
        };
        let finding = self.probe_finding(&probe, kind);
        let result = match self.await_reply(ticket.deadline).await {
            ReplyOutcome::Arrived => Ok(()),
            ReplyOutcome::Failed(failure) => Err(failure),
            ReplyOutcome::Unanswered(hold) => return self.leave_unanswered(ticket, hold),
        };
        let cost = WorkCost {
            logical_requests: 1,
            physical_attempts: 1,
            source_bytes: 128,
            ..WorkCost::default()
        };
        match self.complete(ticket, result, cost) {
            Ok(mut evidence) => {
                evidence.entry_generation = Some(probe.expected_observation);
                if let Work::Probes { next, .. } = &mut self.work {
                    *next += 1;
                }
                let result = NameBindingProbeResult {
                    probe,
                    evidence,
                    finding,
                };
                let ownership = Box::new(self.env.ledger().own(
                    "probe result",
                    Some(self.slice.id),
                    LiveResources {
                        bytes: 1024 + result.probe.key.name.capacity() as u64,
                        ..LiveResources::default()
                    },
                ));
                self.queue(DriverStep::Probe { result, ownership }, None);
                self.next_queued().await
            }
            Err(failure) => self.stopped_or(failure),
        }
    }

    /// Collects every attempt still in flight: stopped-while-held replies and
    /// SFTP read-ahead. Each is waited for until its reply arrives or the
    /// drain deadline passes; a reply that never comes leaves its waiting
    /// task stuck and paid (with a Local stream's descriptor, which its
    /// blocked read still holds) until the hold is released.
    async fn drain(&mut self) {
        let deadline = self.slice.cleanup.deadline;
        let mut waiting = std::mem::take(&mut self.unanswered);
        if let Some(state) = self.sftp.as_mut() {
            waiting.extend(state.in_flight.drain(..).map(|flight| Unanswered {
                ticket: flight.ticket,
                hold: None,
            }));
            state.arrived.clear();
        }
        for request in waiting {
            let stuck = match request.hold {
                Some(id) => {
                    let env = &self.env;
                    env.clock()
                        .wait_until(|| {
                            env.injector().is_released(id) || env.clock().now() >= deadline
                        })
                        .await;
                    (!env.injector().is_released(id)).then_some(id)
                }
                None => match self
                    .point(PointKind::Reply, Some(deadline), false)
                    .await
                    .hold
                {
                    Some(HoldEnd::Deadline(id) | HoldEnd::Stopped(id)) => Some(id),
                    _ => None,
                },
            };
            match stuck {
                None => {
                    self.env.clock().advance(self.profile.latency);
                    let cost = WorkCost {
                        physical_attempts: 1,
                        late_bytes: 64,
                        ..WorkCost::default()
                    };
                    // Collected and discarded; the authority may still refuse it.
                    let _ = self.complete(request.ticket, Ok(()), cost);
                }
                Some(id) => {
                    let cost = WorkCost {
                        physical_attempts: 1,
                        ..WorkCost::default()
                    };
                    let _ = self.complete(
                        request.ticket,
                        Err(sim_failure(BrowserErrorCode::EndpointUnavailable)),
                        cost,
                    );
                    // A Local read blocked in its syscall still holds the
                    // stream's descriptor: it can be neither closed under the
                    // read nor handed to a continued read, so the descriptor's
                    // payment moves to the stuck task until that task exits.
                    let descriptor = if self.profile.is_local() {
                        self.connection.take()
                    } else {
                        None
                    };
                    let working = add_resources(
                        UNANSWERED_REQUEST,
                        descriptor
                            .as_ref()
                            .map(RetainedOwnership::live_resources)
                            .unwrap_or_default(),
                    );
                    let (owner, task) = self.env.ledger().own_work(
                        "stuck-request",
                        Some(self.slice.id),
                        LiveResources::default(),
                        working,
                    );
                    drop(descriptor);
                    self.env.injector().abandon(id, Some(task));
                    self.stuck.push(Box::new(owner));
                }
            }
        }
    }

    fn cleanup_actions(&self) -> Vec<CleanupAction> {
        // A lost connection has nothing left to close remotely; its local
        // values are simply dropped.
        let mut actions = if self.connection_lost || self.connection.is_none() {
            Vec::new()
        } else {
            match self.profile.mechanics {
                SimMechanics::Handle => vec![
                    CleanupAction::CloseOwnedHandle,
                    CleanupAction::CloseOwnedChannel,
                ],
                SimMechanics::Stream if self.profile.is_local() => {
                    vec![CleanupAction::CloseOwnedHandle]
                }
                SimMechanics::Stream if !self.server_done => vec![
                    CleanupAction::AbortOwnedTransfer,
                    CleanupAction::ConsumeFinalControlReply,
                    CleanupAction::CloseOwnedChannel,
                ],
                SimMechanics::Stream => vec![CleanupAction::CloseOwnedChannel],
                SimMechanics::Token | SimMechanics::Range => Vec::new(),
            }
        };
        if self
            .grant
            .as_ref()
            .is_some_and(|grant| grant.credential.is_some())
        {
            actions.push(CleanupAction::ReleaseLocalCredentialOwner);
        }
        actions
    }

    /// One paid cleanup action. Its ticket completes when the action has a
    /// result. A result that never comes before the cleanup deadline leaves
    /// the waiting task stuck: the connection's payment moves to that task,
    /// and the ticket stays outstanding inside the quarantined owner until
    /// the task exits. Returns whether cleanup is now blocked.
    async fn cleanup(&mut self, action: CleanupAction) -> bool {
        // CR-1: idle native values release locally without a protocol ticket.
        if action == CleanupAction::ReleaseLocalCredentialOwner {
            if let Some(grant) = self.grant.as_mut() {
                drop(grant.credential.take());
            }
            return false;
        }
        if self.profile.is_local() && action == CleanupAction::CloseOwnedHandle {
            drop(self.connection.take());
            return false;
        }
        let Ok(ticket) = self.authority.admit_cleanup(self.slice.id, action) else {
            // No cleanup authority: only purely local release remains.
            return false;
        };
        let deadline = self.slice.cleanup.deadline;
        let outcome = self.point(PointKind::Cleanup, Some(deadline), false).await;
        let cost = WorkCost {
            cleanup_calls: 1,
            cleanup_bytes: 64,
            ..WorkCost::default()
        };
        add_cost(&mut self.cost, cost);
        if let Some(HoldEnd::Deadline(id) | HoldEnd::Stopped(id)) = outcome.hold {
            let connection = self
                .connection
                .as_ref()
                .map(RetainedOwnership::live_resources)
                .unwrap_or_default();
            let working = add_resources(
                connection,
                LiveResources {
                    tasks: 1,
                    ..LiveResources::default()
                },
            );
            let (owner, task) = self.env.ledger().own_work(
                "stuck-cleanup",
                Some(self.slice.id),
                LiveResources::default(),
                working,
            );
            drop(self.connection.take());
            self.env.injector().abandon(id, Some(task));
            self.stuck.push(Box::new(PendingCleanup {
                owner,
                ticket: Some(ticket),
                authority: Arc::clone(&self.authority),
                cost,
            }));
            return true;
        }
        self.env.clock().advance(self.profile.cleanup_latency);
        let _ = self.authority.complete_cleanup(ticket, cost);
        let closes_connection = action == CleanupAction::CloseOwnedChannel
            || (action == CleanupAction::CloseOwnedHandle && self.profile.is_local());
        if closes_connection {
            drop(self.connection.take());
        }
        if action == CleanupAction::ReleaseLocalCredentialOwner
            && let Some(grant) = self.grant.as_mut()
        {
            drop(grant.credential.take());
        }
        false
    }
}

impl NamespaceOperation for SimOperation {
    type Continuation = SimContinuation;
    type Stop = SimStop;

    fn stop_handle(&self) -> SimStop {
        self.stop.clone()
    }

    async fn next(&mut self, demand: BatchDemand) -> DriverStep {
        if self.terminal {
            self.misuse += 1;
            return DriverStep::Failed(sim_failure(BrowserErrorCode::Protocol));
        }
        let mut step = self.step(demand).await;
        if let DriverStep::Failed(failure) = &mut step {
            failure.omissions = self.omissions;
        }
        if matches!(&step, DriverStep::Batch(_)) {
            self.idle_deadline = Some(crate::workspace_browser::policy::after(
                self.now(),
                demand.backpressure_budget,
            ));
        }
        if let DriverStep::End(evidence) = &step {
            self.end = Some(evidence.clone());
        }
        if matches!(
            step,
            DriverStep::End(_)
                | DriverStep::Failed(_)
                | DriverStep::Stopped
                | DriverStep::ProbesFinished { .. }
        ) {
            self.terminal = true;
        }
        step
    }

    async fn finish(mut self, reason: FinishReason) -> DriverSettlement<SimContinuation> {
        let operation = self.slice.id;
        if let Some(ticket) = self.stream_ticket.take() {
            let cost = std::mem::take(&mut self.stream_cost);
            let _ = self.complete(ticket, Err(sim_failure(BrowserErrorCode::Cancelled)), cost);
        }
        self.drain().await;
        // Only an ended (delivered End) or failed listing has nothing to resume.
        let resumable = matches!(
            reason,
            FinishReason::Partial {
                restart_required: false,
                ..
            }
        ) && matches!(
            self.stop.requested(),
            None | Some(StopReason::Capacity | StopReason::Deadline)
        ) && self.end.is_none();
        let mut continuation = None;
        let mut transferred = false;
        // Stuck work is quarantined first: the stream never moves to a
        // continuation while any of this operation's work has not exited.
        if self.profile.is_local()
            && resumable
            && self.stuck.is_empty()
            && self.stream.opened
            && !self.connection_lost
            && let (Some(descriptor), Some(directory)) =
                (self.connection.take(), self.stream.directory)
        {
            // The observation keeps its paid forward stream, with every batch
            // already read but not delivered (payment and evidence intact).
            let undelivered = self
                .pending
                .drain(..)
                .filter_map(|queued| match queued.step {
                    DriverStep::Batch(batch) => Some(batch),
                    _ => None,
                })
                .collect();
            continuation = Some(SimContinuation::Stream(SimStream {
                owner: self.slice.owner.clone(),
                directory_epoch: self.slice.directory.directory_epoch,
                capability_epoch: self.slice.capability_epoch,
                query: self.slice.query.clone(),
                directory,
                position: self.stream.position.take(),
                emitted: self.stream.emitted,
                data_eof: self.stream.data_eof,
                undelivered,
                descriptor,
            }));
            transferred = true;
        }
        // Read-but-undelivered batches of other sources are released here;
        // a token resumes from the last delivered position instead.
        self.pending.clear();
        for action in self.cleanup_actions() {
            if self.cleanup(action).await {
                break;
            }
        }
        if self.profile.mechanics == SimMechanics::Token
            && resumable
            && let Some(delivered) = self.delivered.clone()
        {
            continuation = Some(SimContinuation::Token(SimToken {
                directory_epoch: self.slice.directory.directory_epoch,
                capability_epoch: self.slice.capability_epoch,
                query: self.slice.query.clone(),
                after: delivered.name,
            }));
        }
        // Idle owners: dropping them here is their actual release.
        drop(self.grant.take());
        drop(self.reservations.take());
        drop(self.connection.take());
        let quarantined: Option<Box<dyn RetainedOwnership>> = if self.stuck.is_empty() {
            None
        } else {
            Some(Box::new(Quarantine(std::mem::take(&mut self.stuck))))
        };
        let live = quarantined
            .as_ref()
            .map(|owner| owner.live_resources())
            .unwrap_or_default();
        let resources = if quarantined.is_some() {
            ResourceSettlement::Quarantined
        } else if transferred {
            ResourceSettlement::TransferredToObservation
        } else {
            ResourceSettlement::Released
        };
        let mut cost = self.preparation_cost;
        add_cost(&mut cost, self.cost);
        let facts = SettlementFacts {
            omissions: self.omissions,
            capability: None,
            enumeration: self.end.clone(),
            // Projection is the core's decision; the Driver cannot know it (CR-4).
            projection: ProjectionSettlement::Pending,
            resources,
            live,
            cost,
        };
        let settlement = Settlement::unsettled(operation, facts, quarantined);
        DriverSettlement {
            settlement,
            continuation,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locators_round_trip_and_refuse_malformed_bytes() {
        let path = vec![b"a".to_vec(), "中".as_bytes().to_vec(), vec![0xFF]];
        assert_eq!(decode_locator(&encode_locator(&path)), Some(path));
        assert_eq!(decode_locator(&[]), Some(vec![]));
        assert_eq!(decode_locator(&[0, 0, 0, 5, b'a']), None);
        assert_eq!(decode_locator(&[0, 0, 0, 0]), None);
    }

    #[test]
    fn grant_debug_never_prints_material() {
        let grant = SimGrant {
            operation: OperationId(1),
            generation: None,
            binding: None,
            material: 0x5EC2E7,
            credential: None,
        };
        assert!(!format!("{grant:?}").contains(&format!("{:x}", grant.material)));
        assert!(!format!("{grant:?}").contains(&grant.material.to_string()));
    }
}
