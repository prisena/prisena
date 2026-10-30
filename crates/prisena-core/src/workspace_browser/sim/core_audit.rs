//! Driver/authority recording tap with opt-in metadata and old-reply injection.
//! Every authority decision is delegated to the real core. Recorded history
//! belongs to the test oracle, outside browser funding; injected copies are paid.

use std::collections::BTreeSet;
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Wake, Waker};

use crate::workspace_browser::contract::*;
use crate::workspace_browser::wire::BrowserErrorCode;

use super::driver::{SimContinuation, SimDriver, SimGrant, SimOperation, SimStop};
use super::env::SimEnv;
use super::ledger::lock;
use super::run::DeliveredBatch;
use super::source::SimSource;

pub(crate) enum Replay {
    Batch(DeliveredBatch),
    Probe(NameBindingProbeResult),
}

#[derive(Debug)]
pub(crate) struct DispatchRecord {
    pub operation: OperationId,
    pub at: Tick,
    pub result: Result<DispatchId, BrowserErrorCode>,
}

#[derive(Default)]
pub(crate) struct AuditState {
    pub requests: Vec<PreparationRequest>,
    pub slices: Vec<(OperationId, Option<Generation>, Tick)>,
    pub dispatches: Vec<DispatchRecord>,
    pub completed: Vec<(OperationId, Result<ObservationEvidence, BrowserErrorCode>)>,
    pub batches: Vec<DeliveredBatch>,
    pub probes: Vec<NameBindingProbeResult>,
    pub ends: Vec<EnumerationEndEvidence>,
    pub finishes: Vec<(OperationId, FinishReason)>,
    pub cost: WorkCost,
    access: BTreeSet<u64>,
    cleanup: BTreeSet<u64>,
    parked_calls: BTreeSet<u64>,
}

#[derive(Default)]
pub(crate) struct Audit {
    pub state: Mutex<AuditState>,
    /// Legal metadata incompleteness, followed by supplementation.
    pub hide_metadata: AtomicBool,
    /// Synthetic object/prefix facets at the exact same raw name.
    pub paired_facet: AtomicBool,
    /// Reinject a captured old reply after the next fresh Batch handoff.
    /// No timestamps/generations are rewritten; the copy has a new paid owner.
    pub after_batch: Mutex<Option<Replay>>,
}
impl Audit {
    pub(crate) fn outstanding(&self) -> (usize, usize) {
        let state = lock(&self.state);
        (state.access.len(), state.cleanup.len())
    }
    pub(crate) fn parked(&self, operation: OperationId) -> bool {
        lock(&self.state).parked_calls.contains(&operation.0)
    }
    async fn poll<T>(
        self: &Arc<Self>,
        operation: OperationId,
        future: impl Future<Output = T>,
    ) -> T {
        let mut future = pin!(future);
        poll_fn(|cx| {
            let waker = Waker::from(Arc::new(CallWake {
                audit: self.clone(),
                operation,
                task: cx.waker().clone(),
            }));
            // Register before poll: a wake during poll must leave the call
            // runnable even if that poll returns Pending.
            lock(&self.state).parked_calls.insert(operation.0);
            let result = future.as_mut().poll(&mut Context::from_waker(&waker));
            if result.is_ready() {
                lock(&self.state).parked_calls.remove(&operation.0);
            }
            result
        })
        .await
    }
}

struct CallWake {
    audit: Arc<Audit>,
    operation: OperationId,
    task: Waker,
}
impl Wake for CallWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        lock(&self.audit.state)
            .parked_calls
            .remove(&self.operation.0);
        self.task.wake_by_ref();
    }
}

#[test]
fn a_woken_driver_call_is_runnable_before_its_next_poll() {
    let audit = Arc::new(Audit::default());
    let env = SimEnv::new(1);
    let id = OperationId(1);
    let mut waiting = pin!(audit.poll(id, env.clock().sleep_until(Tick(env.clock().now().0 + 1))));
    assert!(super::exec::poll_once(waiting.as_mut()).is_pending());
    assert!(audit.parked(id));
    env.clock().advance(std::time::Duration::from_millis(1));
    assert!(!audit.parked(id));
    assert!(super::exec::poll_once(waiting.as_mut()).is_ready());
}

pub(crate) struct AuditedDriver {
    driver: Arc<SimDriver>,
    audit: Arc<Audit>,
    env: SimEnv,
}
impl AuditedDriver {
    pub(crate) fn new(source: &SimSource, audit: Arc<Audit>) -> Self {
        Self {
            driver: source.driver.clone(),
            audit,
            env: source.env.clone(),
        }
    }
}
impl NamespaceDriver for AuditedDriver {
    type Grant = SimGrant;
    type Stop = SimStop;
    type Continuation = SimContinuation;
    type Operation = AuditedOperation;

    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.driver.child_locator(parent, entry)
    }
    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.driver.source_traits(directory)
    }
    fn new_stop_handle(&self, id: OperationId) -> Self::Stop {
        self.driver.new_stop_handle(id)
    }
    async fn prepare(
        &self,
        request: PreparationRequest,
        stop: Self::Stop,
    ) -> PreparationResult<Prepared<Self::Grant>> {
        lock(&self.audit.state).requests.push(request.clone());
        let result = self
            .audit
            .poll(request.id, self.driver.prepare(request, stop))
            .await;
        let cost = match &result {
            Ok(prepared) => prepared.preparation_cost,
            Err(failure) => failure.cost,
        };
        super::authority::add_cost(&mut lock(&self.audit.state).cost, cost);
        result
    }
    fn begin(
        &self,
        prepared: PreparedOperation<Self::Grant>,
        work: NamespaceWork<Self::Continuation>,
        stop: Self::Stop,
        authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Self::Operation> {
        let id = prepared.slice.id;
        lock(&self.audit.state).slices.push((
            id,
            prepared.slice.generation,
            prepared.slice.deadline,
        ));
        self.driver
            .begin(
                prepared,
                work,
                stop,
                Arc::new(AuditedAuthority {
                    inner: authority,
                    audit: self.audit.clone(),
                }),
            )
            .map(|inner| AuditedOperation {
                inner,
                audit: self.audit.clone(),
                id,
                env: self.env.clone(),
                replay: None,
            })
    }
}

pub(crate) struct AuditedOperation {
    inner: SimOperation,
    audit: Arc<Audit>,
    id: OperationId,
    env: SimEnv,
    replay: Option<DriverStep>,
}
impl NamespaceOperation for AuditedOperation {
    type Continuation = SimContinuation;
    type Stop = SimStop;
    fn stop_handle(&self) -> Self::Stop {
        self.inner.stop_handle()
    }
    async fn next(&mut self, demand: BatchDemand) -> DriverStep {
        let mut result = if let Some(replay) = self.replay.take() {
            replay
        } else {
            self.audit.poll(self.id, self.inner.next(demand)).await
        };
        if let DriverStep::Batch(batch) = &mut result {
            if self.audit.hide_metadata.load(Ordering::SeqCst) {
                for entry in &mut batch.entries {
                    entry.kind = crate::workspace_browser::wire::BrowserEntryKind::Unknown;
                    entry.identity = None;
                    entry.size = None;
                    entry.modified = None;
                    entry.etag = None;
                }
            }
            if self.audit.paired_facet.load(Ordering::SeqCst)
                && let Some(entry) = batch.entries.first()
            {
                let mut companion = entry.clone();
                companion.key.facet = crate::workspace_browser::wire::BrowserFacet::Prefix;
                companion.kind = crate::workspace_browser::wire::BrowserEntryKind::Prefix;
                batch.entries.push(companion);
                batch.entries.shrink_to_fit();
            }
            if let Some(replay) = lock(&self.audit.after_batch).take() {
                let payment = Box::new(self.env.ledger().own(
                    "old reply copy",
                    Some(self.id),
                    LiveResources {
                        bytes: 8192,
                        ..LiveResources::default()
                    },
                ));
                self.replay = Some(match replay {
                    Replay::Batch(b) => DriverStep::Batch(NativeBatch {
                        entries: b.entries,
                        scope: b.scope,
                        evidence: b.evidence,
                        basis: b.basis,
                        omissions: b.omissions,
                        directory: b.directory,
                        ownership: payment,
                    }),
                    Replay::Probe(result) => DriverStep::Probe {
                        result,
                        ownership: payment,
                    },
                });
            }
        }
        if let DriverStep::Batch(batch) = result {
            result = DriverStep::Batch(if self.audit.paired_facet.load(Ordering::SeqCst) {
                let paid = self.env.ledger().own(
                    "facet copy",
                    Some(self.id),
                    LiveResources {
                        bytes: 1024,
                        ..LiveResources::default()
                    },
                );
                NativeBatch {
                    ownership: Box::new(CopyOwners(batch.ownership, Box::new(paid))),
                    ..batch
                }
            } else {
                batch
            });
        }
        let mut state = lock(&self.audit.state);
        match &result {
            DriverStep::Batch(batch) => state.batches.push(DeliveredBatch {
                entries: batch.entries.clone(),
                scope: batch.scope.clone(),
                evidence: batch.evidence.clone(),
                basis: batch.basis.clone(),
                omissions: batch.omissions,
                directory: batch.directory.clone(),
                retained: batch.ownership.live_resources(),
            }),
            DriverStep::Probe { result, .. } => state.probes.push(result.clone()),
            DriverStep::End(end) => state.ends.push(end.clone()),
            _ => {}
        }
        result
    }
    async fn finish(self, reason: FinishReason) -> DriverSettlement<Self::Continuation> {
        lock(&self.audit.state)
            .finishes
            .push((self.id, reason.clone()));
        self.audit.poll(self.id, self.inner.finish(reason)).await
    }
}

struct CopyOwners(Box<dyn RetainedOwnership>, Box<dyn RetainedOwnership>);
impl RetainedOwnership for CopyOwners {
    fn live_resources(&self) -> LiveResources {
        super::ledger::add_resources(self.0.live_resources(), self.1.live_resources())
    }
}

struct AuditedAuthority {
    inner: Arc<dyn OperationAuthority>,
    audit: Arc<Audit>,
}
impl OperationAuthority for AuditedAuthority {
    fn clock(&self) -> &dyn BrowserClock {
        self.inner.clock()
    }
    fn admit_retained_delivery(&self, slice: &OperationSlice) -> Result<(), BrowserFailure> {
        self.inner.admit_retained_delivery(slice)
    }
    fn admit_delivery(&self, ticket: &DispatchTicket) -> Result<(), Box<RefusedResult>> {
        self.inner.admit_delivery(ticket)
    }
    fn admit_request(
        &self,
        slice: &OperationSlice,
        intent: RequestIntent,
    ) -> Result<DispatchTicket, BrowserFailure> {
        let result = self.inner.admit_request(slice, intent);
        let mut state = lock(&self.audit.state);
        state.dispatches.push(DispatchRecord {
            operation: slice.id,
            at: self.clock().now(),
            result: result.as_ref().map(|t| t.id).map_err(|e| e.code),
        });
        if let Ok(ticket) = &result {
            assert!(state.access.insert(ticket.id.0));
        }
        result
    }
    fn complete_request(
        &self,
        ticket: DispatchTicket,
        outcome: RequestOutcome,
    ) -> CompletionDecision {
        let id = ticket.id.0;
        let operation = ticket.operation;
        let cost = outcome.cost;
        let decision = self.inner.complete_request(ticket, outcome);
        let result = match &decision {
            CompletionDecision::Observed(observed) => Ok(observed.evidence.clone()),
            CompletionDecision::Refused(refused) => Err(refused.failure.code),
            CompletionDecision::InvalidTicket(refusal) => {
                panic!("core refused a registered fixture ticket: {refusal:?}")
            }
        };
        let mut state = lock(&self.audit.state);
        assert!(state.access.remove(&id));
        super::authority::add_cost(&mut state.cost, cost);
        state.completed.push((operation, result));
        decision
    }
    fn admit_cleanup(
        &self,
        operation: OperationId,
        action: CleanupAction,
    ) -> Result<CleanupTicket, BrowserFailure> {
        let result = self.inner.admit_cleanup(operation, action);
        if let Ok(ticket) = &result {
            assert!(lock(&self.audit.state).cleanup.insert(ticket.id.0));
        }
        result
    }
    fn complete_cleanup(&self, ticket: CleanupTicket, cost: WorkCost) -> Result<(), TicketRefusal> {
        let id = ticket.id.0;
        let result = self.inner.complete_cleanup(ticket, cost);
        if result.is_ok() {
            let mut state = lock(&self.audit.state);
            assert!(state.cleanup.remove(&id));
            super::authority::add_cost(&mut state.cost, cost);
        }
        result
    }
    fn settle_operation(
        &self,
        operation: OperationId,
        facts: SettlementFacts,
        remaining: Option<Box<dyn RetainedOwnership>>,
    ) -> Settlement {
        self.inner.settle_operation(operation, facts, remaining)
    }
}
