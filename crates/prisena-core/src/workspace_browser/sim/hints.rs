//! A change-hint source over the namespace journal (FSEvents-like).
//!
//! Implements the contract's `ChangeHintSource` seam: a subscription starts
//! "since now", delivers journaled changes after a latency, coalesces a
//! backlog beyond its bounded capacity into one Overflow invalidation, and
//! answers flushes after draining its latency buffer. Injected RootChanged,
//! CheckpointExpired, Wake and WatchUnavailable become root-wide hints. Hints
//! are dirty markers only: nothing here covers, lists or reads anything.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::workspace_browser::contract::{
    BrowserFailure, ChangeHint, ChangeHintBatch, ChangeHintControl, ChangeHintRequest,
    ChangeHintScope, ChangeHintSource, ChangeHintStep, ChangeHintSubscription, DirectoryBinding,
    FlushId, HintInvalidationExtent, HintPath, InvalidationReason, LiveResources, NativeScope,
    OperationId, PreparationFailure, PreparationResult, ProjectionSettlement, RawName,
    ResourceSettlement, Settlement, SettlementFacts, SourceCheckpoint, SourceInvalidation,
    StopHandle, StopReason, SubtreeHint, SubtreeHintBounds, WorkCost,
};
use crate::workspace_browser::wire::{
    BrowserErrorCode, BrowserLimitReason, MAX_BROWSER_RAW_NAME_BYTES,
};

use super::authority::{limited, sim_failure};
use super::driver::{SimStop, decode_locator};
use super::env::SimEnv;
use super::inject::{AwaitPoint, Injection, PointKind};
use super::ledger::{SimOwnership, lock};
use super::namespace::{JournalRecord, ObjectId, Resolution, SimNamespace, SimPath};

/// A pending backlog larger than this many batches is coalesced to Overflow.
const OVERFLOW_BATCHES: usize = 4;

/// Stop/flush control, usable while `next` is borrowed.
#[derive(Clone, Debug)]
pub(crate) struct SimHintControl {
    stop: SimStop,
    flushes: Arc<Mutex<VecDeque<FlushId>>>,
    limit: Arc<AtomicUsize>,
}

impl StopHandle for SimHintControl {
    fn request_stop(&self, reason: StopReason) {
        self.stop.request_stop(reason);
    }
}

impl ChangeHintControl for SimHintControl {
    fn request_flush(&self, id: FlushId) -> Result<(), BrowserFailure> {
        {
            let mut flushes = lock(&self.flushes);
            if flushes.len() >= self.limit.load(Ordering::SeqCst) {
                return Err(limited(
                    BrowserErrorCode::Limit,
                    BrowserLimitReason::ResourceCapacity,
                ));
            }
            flushes.push_back(id);
        }
        // Reuses the stop handle's clock pulse to wake the subscription.
        self.stop.pulse();
        Ok(())
    }
}

/// The source. One per namespace; each subscription keeps its own cursor.
pub(crate) struct SimHintSource {
    env: SimEnv,
    namespace: SimNamespace,
    latency: Duration,
    injected: Arc<Mutex<Vec<InvalidationReason>>>,
    incarnations: AtomicU64,
}

impl SimHintSource {
    pub(crate) fn new(env: &SimEnv, namespace: &SimNamespace, latency: Duration) -> Self {
        Self {
            env: env.clone(),
            namespace: namespace.clone(),
            latency,
            injected: Arc::new(Mutex::new(Vec::new())),
            incarnations: AtomicU64::new(0),
        }
    }

    /// Delivers `reason` to every live subscription as a root-wide hint.
    pub(crate) fn inject(&self, reason: InvalidationReason) {
        lock(&self.injected).push(reason);
        self.env.clock().pulse();
    }
}

enum Scope {
    Directory {
        binding: DirectoryBinding,
        directory: ObjectId,
    },
    Subtree {
        root: DirectoryBinding,
        path: SimPath,
        bounds: SubtreeHintBounds,
    },
}

pub(crate) struct SimHintSubscription {
    env: SimEnv,
    namespace: SimNamespace,
    request: ChangeHintRequest,
    control: SimHintControl,
    latency: Duration,
    injected: Arc<Mutex<Vec<InvalidationReason>>>,
    injected_seen: usize,
    cursor: u64,
    incarnation: u64,
    scope: Scope,
    failed: bool,
    _stream: SimOwnership,
}

impl ChangeHintSource for SimHintSource {
    type Control = SimHintControl;
    type Subscription = SimHintSubscription;

    fn new_control(&self, watch: OperationId) -> SimHintControl {
        SimHintControl {
            stop: SimStop::new(watch, self.env.clock()),
            flushes: Arc::new(Mutex::new(VecDeque::new())),
            limit: Arc::new(AtomicUsize::new(0)),
        }
    }

    async fn subscribe(
        &self,
        request: ChangeHintRequest,
        control: SimHintControl,
    ) -> PreparationResult<SimHintSubscription> {
        let failed = |failure| {
            Err(Box::new(PreparationFailure {
                operation: request.watch,
                binding: None,
                failure,
                cost: WorkCost::default(),
                retained: None,
            }))
        };
        let point = AwaitPoint {
            operation: request.watch,
            kind: PointKind::Hint,
            ordinal: 0,
            at: self.env.clock().now(),
        };
        let mut hold = false;
        for injection in self.env.injector().reach(point.clone()) {
            match injection {
                Injection::Fail(failure) | Injection::FailRetaining(failure) => {
                    return failed(failure);
                }
                Injection::Hold => hold = true,
                Injection::Advance(by) => {
                    self.env.clock().advance(by);
                }
                _ => {}
            }
        }
        if hold {
            let id = self.env.injector().park(point);
            let (env, stop, deadline) = (&self.env, &control.stop, request.startup_deadline);
            env.clock()
                .wait_until(|| {
                    env.injector().is_released(id)
                        || stop.requested().is_some()
                        || env.clock().now() >= deadline
                })
                .await;
            if !env.injector().is_released(id) {
                env.injector().abandon(id, None);
                return failed(sim_failure(if stop.requested().is_some() {
                    BrowserErrorCode::Cancelled
                } else {
                    BrowserErrorCode::EndpointUnavailable
                }));
            }
        }
        let resolve = |binding: &DirectoryBinding| {
            decode_locator(&binding.locator).and_then(|path| match self.namespace.resolve(&path) {
                Resolution::Directory(directory) => Some((path, directory)),
                _ => None,
            })
        };
        let scope = match &request.scope {
            ChangeHintScope::Directory { directory } => match resolve(directory) {
                Some((_, object)) => Scope::Directory {
                    binding: directory.clone(),
                    directory: object,
                },
                None => return failed(sim_failure(BrowserErrorCode::NotFound)),
            },
            ChangeHintScope::Subtree { root, bounds } => match resolve(root) {
                Some((path, _)) => Scope::Subtree {
                    root: root.clone(),
                    path,
                    bounds: *bounds,
                },
                None => return failed(sim_failure(BrowserErrorCode::NotFound)),
            },
        };
        control
            .limit
            .store(request.limits.pending_flushes, Ordering::SeqCst);
        // SinceNow: no history replay and no HistoryDone sentinel.
        let cursor = self
            .namespace
            .journal()
            .last()
            .map_or(0, |record| record.seq);
        let stream = self.env.ledger().own(
            "hint-stream",
            Some(request.watch),
            LiveResources {
                tasks: 1,
                ..LiveResources::default()
            },
        );
        Ok(SimHintSubscription {
            env: self.env.clone(),
            namespace: self.namespace.clone(),
            control,
            latency: self.latency,
            injected_seen: lock(&self.injected).len(),
            injected: Arc::clone(&self.injected),
            cursor,
            incarnation: self.incarnations.fetch_add(1, Ordering::SeqCst) + 1,
            scope,
            failed: false,
            request,
            _stream: stream,
        })
    }
}

impl SimHintSubscription {
    fn checkpoint(&self) -> SourceCheckpoint {
        SourceCheckpoint::Fsevents {
            stream_incarnation: self.incarnation,
            event_id: self.cursor,
        }
    }

    fn root_wide(&self, reason: InvalidationReason) -> ChangeHint {
        match &self.scope {
            Scope::Directory { binding, .. } => ChangeHint::Directory(SourceInvalidation {
                directory: binding.clone(),
                scope: NativeScope::Directory,
                extent: HintInvalidationExtent::Directory,
                reason,
                checkpoint: self.checkpoint(),
            }),
            Scope::Subtree { root, bounds, .. } => ChangeHint::Subtree(SubtreeHint {
                root: root.clone(),
                relative_path: HintPath::new(Vec::new(), *bounds)
                    .expect("the empty relative path is within any bounds"),
                extent: HintInvalidationExtent::ObservedSubtree,
                reason,
                checkpoint: self.checkpoint(),
            }),
        }
    }

    fn hint_for(&self, record: &JournalRecord) -> Option<ChangeHint> {
        let checkpoint = SourceCheckpoint::Fsevents {
            stream_incarnation: self.incarnation,
            event_id: record.seq,
        };
        match &self.scope {
            Scope::Directory { binding, directory } => {
                (record.directory == *directory).then(|| {
                    ChangeHint::Directory(SourceInvalidation {
                        directory: binding.clone(),
                        scope: NativeScope::Directory,
                        extent: HintInvalidationExtent::Directory,
                        reason: InvalidationReason::Changed,
                        checkpoint,
                    })
                })
            }
            Scope::Subtree { root, path, bounds } => {
                let relative = record.directory_path.strip_prefix(path.as_slice())?;
                let components: Option<Vec<RawName>> = relative
                    .iter()
                    .chain(std::iter::once(&record.name))
                    .map(|component| {
                        RawName::new(component.clone(), MAX_BROWSER_RAW_NAME_BYTES).ok()
                    })
                    .collect();
                let hint = match components
                    .and_then(|components| HintPath::new(components, *bounds).ok())
                {
                    Some(relative_path) => SubtreeHint {
                        root: root.clone(),
                        relative_path,
                        extent: HintInvalidationExtent::Directory,
                        reason: InvalidationReason::Changed,
                        checkpoint,
                    },
                    // Over-limit or unrepresentable paths coalesce to the root.
                    None => SubtreeHint {
                        root: root.clone(),
                        relative_path: HintPath::new(Vec::new(), *bounds).ok()?,
                        extent: HintInvalidationExtent::ObservedSubtree,
                        reason: InvalidationReason::Changed,
                        checkpoint,
                    },
                };
                Some(ChangeHint::Subtree(hint))
            }
        }
    }

    fn batch(&self, hints: Vec<ChangeHint>) -> ChangeHintBatch {
        let bytes = (hints.len() * 64).min(self.request.limits.batch.bytes) as u64;
        ChangeHintBatch {
            hints,
            ownership: Box::new(self.env.ledger().own(
                "hint-batch",
                Some(self.request.watch),
                LiveResources {
                    bytes,
                    ..LiveResources::default()
                },
            )),
        }
    }

    /// Visible changes after the cursor; `flush` ignores the latency buffer.
    fn collect(&mut self, flush: bool) -> Option<ChangeHintBatch> {
        let now = self.env.clock().now();
        let latency = self.latency.as_millis() as u64;
        let visible: Vec<JournalRecord> = self
            .namespace
            .journal_since(self.cursor)
            .into_iter()
            .take_while(|record| flush || record.at.0.saturating_add(latency) <= now.0)
            .collect();
        let last = visible.last()?.seq;
        let capacity = self.request.limits.batch.count.max(1);
        let in_scope: Vec<(u64, ChangeHint)> = visible
            .iter()
            .filter_map(|record| self.hint_for(record).map(|hint| (record.seq, hint)))
            .collect();
        if in_scope.len() > capacity * OVERFLOW_BATCHES {
            self.cursor = last;
            return Some(self.batch(vec![self.root_wide(InvalidationReason::Overflow)]));
        }
        if in_scope.is_empty() {
            self.cursor = last;
            return None;
        }
        let taken: Vec<(u64, ChangeHint)> = in_scope.into_iter().take(capacity).collect();
        self.cursor = taken.last().map_or(last, |(seq, _)| *seq);
        Some(self.batch(taken.into_iter().map(|(_, hint)| hint).collect()))
    }

    fn take_injected(&mut self) -> Option<InvalidationReason> {
        let injected = lock(&self.injected);
        let reason = injected.get(self.injected_seen).copied();
        if reason.is_some() {
            self.injected_seen += 1;
        }
        reason
    }

    fn ready(&self) -> bool {
        if self.control.stop.requested().is_some()
            || !lock(&self.control.flushes).is_empty()
            || lock(&self.injected).len() > self.injected_seen
        {
            return true;
        }
        let now = self.env.clock().now().0;
        let latency = self.latency.as_millis() as u64;
        self.namespace
            .journal_since(self.cursor)
            .first()
            .is_some_and(|record| record.at.0.saturating_add(latency) <= now)
    }
}

impl ChangeHintSubscription for SimHintSubscription {
    type Control = SimHintControl;

    fn control(&self) -> SimHintControl {
        self.control.clone()
    }

    async fn next(&mut self) -> ChangeHintStep {
        loop {
            if self.control.stop.requested().is_some() {
                return ChangeHintStep::Stopped;
            }
            if self.failed {
                return ChangeHintStep::Failed(sim_failure(BrowserErrorCode::EndpointUnavailable));
            }
            if let Some(reason) = self.take_injected() {
                self.failed = reason == InvalidationReason::WatchUnavailable;
                let hint = self.root_wide(reason);
                return ChangeHintStep::Batch(self.batch(vec![hint]));
            }
            let flush = lock(&self.control.flushes).front().copied();
            if let Some(id) = flush {
                if let Some(batch) = self.collect(true) {
                    return ChangeHintStep::Batch(batch);
                }
                lock(&self.control.flushes).pop_front();
                return ChangeHintStep::FlushCompleted {
                    id,
                    receipt: self.checkpoint(),
                };
            }
            if let Some(batch) = self.collect(false) {
                return ChangeHintStep::Batch(batch);
            }
            let this = &*self;
            this.env.clock().wait_until(|| this.ready()).await;
        }
    }

    async fn finish(self) -> Settlement {
        Settlement {
            operation: self.request.watch,
            facts: SettlementFacts {
                enumeration: None,
                projection: ProjectionSettlement::Pending,
                resources: ResourceSettlement::Released,
                live: LiveResources::default(),
                cost: WorkCost::default(),
            },
            remaining: None,
        }
    }
}
