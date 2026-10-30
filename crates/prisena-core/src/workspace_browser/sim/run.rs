//! Drives one operation of any `NamespaceDriver` through the contract
//! lifecycle (stop handle → prepare → into_operation → begin → next* →
//! finish) and checks the recorded steps against the Driver's own
//! `SourceTraits`. Generic over the Driver, so WP-H1, WP10a and WP11a can
//! run their real Drivers over mock servers with the same checks the fakes
//! pass. Pending futures are always polled to completion; stop is requested
//! through the stop handle, never by dropping a future.
//!
//! The checks do not trust what a Driver reports about itself: with
//! `RunAccounts` the runner reads the authority's ticket account when End
//! arrives and the ledger after `finish`, and `missing_names` judges a
//! whole-directory traversal from Beginning against the namespace journal.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use crate::workspace_browser::contract::{
    BatchDemand, BrowserFailure, CapabilityEpoch, CompletenessBasis, CompletionSignal,
    CrossOperationContinuation, CrossOperationIdentity, DirectoryBindingEpoch,
    DirectoryObservation, DriverStep, EnumerationEndEvidence, EnumerationStart, FinishReason,
    LiveResources, NameBindingProbeResult, NamespaceDriver, NamespaceOperation, NamespaceWork,
    NativeEntry, NativeObjectIdentity, NativeScope, ObservationEvidence, OmissionCounts,
    OperationAuthority, OperationId, PreparationFailure, PreparationRequest, ProbeSupport,
    ResourceSettlement, Settlement, SourceTraits, StopHandle, StopReason,
};
use crate::workspace_browser::wire::{BrowserComparator, BrowserFacet};

use super::authority::SimAuthority;
use super::clock::SimClock;
use super::ledger::{SimLedger, is_zero};
use super::namespace::{ObjectId, SimNamespace};

/// How the runner plays the core's side of one operation.
#[derive(Clone, Debug)]
pub(crate) struct RunPlan {
    /// Native batch demand per `next` (not a UI window).
    pub entries: usize,
    /// Backpressure deadline granted with each demand, from the call time.
    pub patience: Duration,
    /// BrowserClock advance before each `next` after the first (a slow consumer).
    pub consumer_delay: Duration,
    /// Request stop with this reason after that many delivered batches.
    pub stop_after_batches: Option<(usize, StopReason)>,
    /// Harness safety cap on `next` calls.
    pub max_steps: usize,
}

impl RunPlan {
    pub(crate) fn listing(entries: usize) -> Self {
        Self {
            entries,
            patience: Duration::from_secs(30),
            consumer_delay: Duration::ZERO,
            stop_after_batches: None,
            max_steps: 100_000,
        }
    }
}

/// The simulated accounts a run is checked against (not Driver self-reports).
#[derive(Clone, Copy)]
pub(crate) struct RunAccounts<'a> {
    pub authority: &'a SimAuthority,
    pub ledger: &'a SimLedger,
}

/// A batch as the core received it; its payment owner was released after
/// recording, as a consuming core would.
#[derive(Clone, Debug)]
pub(crate) struct DeliveredBatch {
    pub entries: Vec<NativeEntry>,
    pub scope: NativeScope,
    pub evidence: ObservationEvidence,
    pub basis: CompletenessBasis,
    pub omissions: OmissionCounts,
    pub directory: DirectoryObservation,
    pub retained: LiveResources,
}

#[derive(Debug)]
pub(crate) enum StepRecord {
    Batch(DeliveredBatch),
    Probe(NameBindingProbeResult),
    ProbesFinished(usize),
    End(EnumerationEndEvidence),
    Failed(BrowserFailure),
    Stopped,
}

impl StepRecord {
    fn terminal(&self) -> bool {
        !matches!(self, Self::Batch(_) | Self::Probe(_))
    }
}

pub(crate) struct OperationRun<C> {
    pub operation: OperationId,
    pub directory_epoch: DirectoryBindingEpoch,
    pub capability_epoch: CapabilityEpoch,
    pub traits: Option<SourceTraits>,
    pub steps: Vec<StepRecord>,
    pub finish_reason: Option<FinishReason>,
    pub settlement: Option<Settlement>,
    pub continuation: Option<C>,
    pub preparation_failure: Option<Box<PreparationFailure>>,
    /// Admitted attempts not yet completed when End reached the core.
    pub outstanding_at_end: Option<u64>,
    /// Ledger resources still attributed to the operation after `finish`.
    pub live_after_finish: Option<LiveResources>,
    /// A whole-directory enumeration that started from Beginning: not a
    /// continuation, StartAfter, key range or probe batch. Only such a run
    /// alone can be judged for names it never delivered.
    pub from_beginning: bool,
}

impl<C> OperationRun<C> {
    pub(crate) fn batches(&self) -> impl Iterator<Item = &DeliveredBatch> {
        self.steps.iter().filter_map(|step| match step {
            StepRecord::Batch(batch) => Some(batch),
            _ => None,
        })
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = &NativeEntry> {
        self.batches().flat_map(|batch| batch.entries.iter())
    }

    pub(crate) fn names(&self) -> Vec<Vec<u8>> {
        self.entries()
            .map(|entry| entry.key.name.bytes().to_vec())
            .collect()
    }

    pub(crate) fn probes(&self) -> impl Iterator<Item = &NameBindingProbeResult> {
        self.steps.iter().filter_map(|step| match step {
            StepRecord::Probe(probe) => Some(probe),
            _ => None,
        })
    }

    pub(crate) fn terminal(&self) -> Option<&StepRecord> {
        self.steps.last().filter(|step| step.terminal())
    }

    pub(crate) fn end(&self) -> Option<&EnumerationEndEvidence> {
        match self.terminal() {
            Some(StepRecord::End(end)) => Some(end),
            _ => None,
        }
    }

    pub(crate) fn failure(&self) -> Option<&BrowserFailure> {
        match self.terminal() {
            Some(StepRecord::Failed(failure)) => Some(failure),
            _ => self
                .preparation_failure
                .as_ref()
                .map(|failure| &failure.failure),
        }
    }

    pub(crate) fn settlement_resources(&self) -> Option<ResourceSettlement> {
        self.settlement
            .as_ref()
            .map(|settlement| settlement.facts.resources)
    }
}

/// Runs one operation to settlement. With `accounts` the sim authority also
/// records the Slice before `begin` (so cleanup of a never-dispatched
/// operation still has its frozen allowance) and the run captures the
/// authority's outstanding tickets at End and the ledger after `finish`.
pub(crate) async fn run_operation<D: NamespaceDriver>(
    driver: &D,
    clock: &SimClock,
    authority: Arc<dyn OperationAuthority>,
    accounts: Option<RunAccounts<'_>>,
    request: PreparationRequest,
    work: NamespaceWork<D::Continuation>,
    plan: &RunPlan,
) -> OperationRun<D::Continuation> {
    let operation_id = request.id;
    let from_beginning = request.scope == NativeScope::Directory
        && matches!(work, NamespaceWork::Enumerate(EnumerationStart::Beginning));
    let mut run = OperationRun {
        operation: operation_id,
        directory_epoch: request.directory.directory_epoch,
        capability_epoch: request.capability_epoch,
        traits: driver.source_traits(&request.directory).ok(),
        steps: Vec::new(),
        finish_reason: None,
        settlement: None,
        continuation: None,
        preparation_failure: None,
        outstanding_at_end: None,
        live_after_finish: None,
        from_beginning,
    };
    let stop = driver.new_stop_handle(operation_id);
    let prepared = match driver.prepare(request, stop.clone()).await {
        Ok(prepared) => prepared,
        Err(failure) => {
            run.preparation_failure = Some(failure);
            return run;
        }
    };
    let prepared = match prepared.into_operation() {
        Ok(prepared) => prepared,
        Err(failure) => {
            run.preparation_failure = Some(failure);
            return run;
        }
    };
    if let Some(accounts) = accounts {
        accounts.authority.register(&prepared.slice);
    }
    let mut operation = match driver.begin(prepared, work, stop.clone(), authority.clone()) {
        Ok(operation) => operation,
        Err(failure) => {
            run.preparation_failure = Some(failure);
            return run;
        }
    };
    let mut batches = 0;
    let mut requested = None;
    let reason = loop {
        assert!(
            run.steps.len() < plan.max_steps,
            "simulated operation exceeded {} steps without a terminal step",
            plan.max_steps
        );
        if !run.steps.is_empty() && !plan.consumer_delay.is_zero() {
            clock.advance(plan.consumer_delay);
        }
        let demand = BatchDemand {
            entries: plan.entries,
            retained_bytes: 1 << 30,
            backpressure_budget: plan.patience,
        };
        match operation.next(demand).await {
            DriverStep::Batch(batch) => {
                batches += 1;
                run.steps.push(StepRecord::Batch(DeliveredBatch {
                    retained: batch.ownership.live_resources(),
                    entries: batch.entries,
                    scope: batch.scope,
                    evidence: batch.evidence,
                    basis: batch.basis,
                    omissions: batch.omissions,
                    directory: batch.directory,
                }));
                if let Some((after, reason)) = plan.stop_after_batches
                    && batches == after
                {
                    requested = Some(reason);
                    stop.request_stop(reason);
                }
            }
            DriverStep::Directory(_) | DriverStep::Capability(_) => {
                panic!("unexpected fixture finding")
            }
            DriverStep::Probe { result: probe, .. } => run.steps.push(StepRecord::Probe(probe)),
            DriverStep::ProbesFinished { completed } => {
                run.steps.push(StepRecord::ProbesFinished(completed));
                break FinishReason::End;
            }
            DriverStep::End(end) => {
                run.outstanding_at_end =
                    accounts.map(|accounts| accounts.authority.account(operation_id).outstanding());
                run.steps.push(StepRecord::End(end));
                break FinishReason::End;
            }
            DriverStep::Failed(failure) => {
                run.steps.push(StepRecord::Failed(failure.clone()));
                break FinishReason::Failed(failure);
            }
            DriverStep::Stopped => {
                run.steps.push(StepRecord::Stopped);
                break FinishReason::Stopped(
                    requested
                        .or_else(|| stop.reason())
                        .unwrap_or(StopReason::Cancelled),
                );
            }
        }
    };
    let reason = match reason {
        FinishReason::Stopped(StopReason::Capacity | StopReason::Deadline) => {
            FinishReason::Partial {
                reason: crate::workspace_browser::wire::BrowserLimitReason::Entries,
                restart_required: false,
            }
        }
        other => other,
    };
    run.finish_reason = Some(reason.clone());
    let mut settled = operation.finish(reason).await;
    settled.settlement.facts.projection =
        crate::workspace_browser::contract::ProjectionSettlement::Refused;
    settled.settlement = authority.settle_operation(
        operation_id,
        settled.settlement.facts,
        settled.settlement.remaining,
    );
    run.settlement = Some(settled.settlement);
    run.continuation = settled.continuation;
    run.live_after_finish = accounts.map(|accounts| accounts.ledger.live_for(operation_id));
    run
}

fn facet_rank(facet: BrowserFacet) -> u8 {
    match facet {
        BrowserFacet::Name => 0,
        BrowserFacet::Object => 1,
        BrowserFacet::Prefix => 2,
    }
}

/// One way a Driver's observable behavior contradicts its declared traits
/// or the accounts the harness keeps.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ConformanceViolation {
    /// Names not strictly increasing under the declared comparator.
    OutOfOrder {
        previous: Vec<u8>,
        next: Vec<u8>,
    },
    /// An ordered source delivered the same key twice (non-progress).
    Duplicate(Vec<u8>),
    ComparatorMismatch(Vec<u8>),
    /// Evidence for another directory/capability epoch, or a reversed interval.
    EvidenceMismatch,
    UndeclaredIdentity(Vec<u8>),
    UndeclaredMetadata(&'static str),
    SignalMismatch {
        declared: Option<CompletionSignal>,
        actual: CompletionSignal,
    },
    ConsistencyMismatch,
    /// End claimed every dispatched result processed while the authority
    /// still had admitted attempts outstanding.
    EndBeforePriorReplies {
        outstanding: u64,
    },
    ProbeKindMismatch,
    ProbeWithoutEntryGeneration,
    /// A RestartOnly source returned a continuation.
    UndeclaredContinuation,
    /// A directory observation other than Unchanged arrived with entries.
    ObservationWithEntries,
    /// Released while an owner was returned or the ledger still pays for the operation.
    ReleasedWithLiveResources {
        live: LiveResources,
    },
    QuarantineWithoutOwner,
    /// Draining is a legal settlement while in-flight work has not exited
    /// (Draining → Settled | Quarantined), but only with its original owner
    /// retained in the settlement.
    DrainingWithoutOwner,
    TransferWithoutContinuation,
    /// An observation-owned stream handed to a continuation must carry the
    /// operation's last payment: settled TransferredToObservation with no
    /// retained owner. Work still draining or quarantined may hold the very
    /// descriptor the continuation would read.
    StreamTransferMismatch {
        resources: ResourceSettlement,
        retained: bool,
    },
    /// A Qualified completion missed names bound throughout the traversal.
    QualifiedButIncomplete(Vec<Vec<u8>>),
}

/// Checks a finished run against its declared traits and recorded accounts.
pub(crate) fn check_run<C>(run: &OperationRun<C>) -> Vec<ConformanceViolation> {
    use ConformanceViolation as V;
    let mut violations = Vec::new();
    let Some(traits) = &run.traits else {
        return violations;
    };
    if run.preparation_failure.is_some() {
        return violations;
    }
    let comparator = traits
        .comparator
        .value
        .unwrap_or(BrowserComparator::NoGlobalOrder);
    let ordered = comparator != BrowserComparator::NoGlobalOrder;
    let mut previous: Option<&[u8]> = None;
    let mut seen: HashSet<(Vec<u8>, u8)> = HashSet::new();
    let metadata = traits.metadata.value;
    for batch in run.batches() {
        if batch.evidence.directory_epoch != run.directory_epoch
            || batch.evidence.capability_epoch != run.capability_epoch
            || batch.evidence.interval.start > batch.evidence.interval.end
        {
            violations.push(V::EvidenceMismatch);
        }
        if !batch.entries.is_empty()
            && !matches!(
                batch.directory,
                DirectoryObservation::Unchanged | DirectoryObservation::NotObservable
            )
        {
            violations.push(V::ObservationWithEntries);
        }
        for entry in &batch.entries {
            let name = entry.key.name.bytes();
            if entry.key.comparator != comparator {
                violations.push(V::ComparatorMismatch(name.to_vec()));
            }
            if ordered {
                if let Some(previous) = previous
                    && !comparator.strictly_after(previous, name)
                {
                    violations.push(V::OutOfOrder {
                        previous: previous.to_vec(),
                        next: name.to_vec(),
                    });
                }
                if !seen.insert((name.to_vec(), facet_rank(entry.key.facet))) {
                    violations.push(V::Duplicate(name.to_vec()));
                }
            }
            previous = Some(name);
            let identity_matches = matches!(
                (&entry.identity, traits.identity.value),
                (None, _)
                    | (
                        Some(NativeObjectIdentity::Local { .. }),
                        Some(CrossOperationIdentity::DevInoBirthtime)
                    )
                    | (
                        Some(NativeObjectIdentity::Hdfs { .. }),
                        Some(CrossOperationIdentity::HdfsFileId)
                    )
            );
            if !identity_matches {
                violations.push(V::UndeclaredIdentity(name.to_vec()));
            }
            let declared =
                |field: fn(&crate::workspace_browser::contract::NaturalMetadata) -> bool| {
                    metadata.as_ref().is_some_and(field)
                };
            if entry.size.is_some() && !declared(|metadata| metadata.size) {
                violations.push(V::UndeclaredMetadata("size"));
            }
            if entry.modified.is_some() && !declared(|metadata| metadata.modified) {
                violations.push(V::UndeclaredMetadata("modified"));
            }
            if entry.etag.is_some() && !declared(|metadata| metadata.etag) {
                violations.push(V::UndeclaredMetadata("etag"));
            }
        }
    }
    let declared_kind = match traits.probe.value {
        Some(ProbeSupport::Name(kind)) => Some(kind),
        _ => None,
    };
    for probe in run.probes() {
        if Some(probe.probe.kind) != declared_kind {
            violations.push(V::ProbeKindMismatch);
        }
        if probe.evidence.entry_generation != Some(probe.probe.expected_observation) {
            violations.push(V::ProbeWithoutEntryGeneration);
        }
    }
    if let Some(end) = run.end() {
        if end.signal != traits.completion.value.unwrap_or(end.signal) {
            violations.push(V::SignalMismatch {
                declared: traits.completion.value,
                actual: end.signal,
            });
        }
        if traits
            .consistency
            .value
            .is_some_and(|value| value != end.consistency)
        {
            violations.push(V::ConsistencyMismatch);
        }
        if let Some(outstanding) = run.outstanding_at_end
            && outstanding > 0
            && end.all_dispatched_results_processed
        {
            violations.push(V::EndBeforePriorReplies { outstanding });
        }
        if end.directory_epoch != run.directory_epoch
            || end.capability_epoch != run.capability_epoch
            || end.interval.start > end.interval.end
        {
            violations.push(V::EvidenceMismatch);
        }
    }
    if run.continuation.is_some()
        && traits.continuation.value == Some(CrossOperationContinuation::RestartOnly)
    {
        violations.push(V::UndeclaredContinuation);
    }
    if let Some(settlement) = &run.settlement {
        match settlement.facts.resources {
            ResourceSettlement::Released => {
                let live = run.live_after_finish.unwrap_or(settlement.facts.live);
                if settlement.remaining.is_some() || !is_zero(live) {
                    violations.push(V::ReleasedWithLiveResources { live });
                }
            }
            ResourceSettlement::Quarantined if settlement.remaining.is_none() => {
                violations.push(V::QuarantineWithoutOwner);
            }
            ResourceSettlement::Draining if settlement.remaining.is_none() => {
                violations.push(V::DrainingWithoutOwner);
            }
            ResourceSettlement::TransferredToObservation if run.continuation.is_none() => {
                violations.push(V::TransferWithoutContinuation);
            }
            _ => {}
        }
        let resources = settlement.facts.resources;
        let retained = settlement.remaining.is_some();
        let stream_handed_on = run.continuation.is_some()
            && traits.continuation.value
                == Some(CrossOperationContinuation::ObservationOwnedStream);
        let transfer_claimed = resources == ResourceSettlement::TransferredToObservation;
        if (stream_handed_on || transfer_claimed) && (retained || !transfer_claimed) {
            violations.push(V::StreamTransferMismatch {
                resources,
                retained,
            });
        }
    }
    violations
}

/// The namespace a run listed, for completeness judgments.
pub(crate) struct ListingOracle<'a> {
    pub namespace: &'a SimNamespace,
    pub directory: ObjectId,
    /// Names a declared server quirk may legitimately withhold.
    pub hidden: &'a dyn Fn(&[u8]) -> bool,
}

/// Names bound throughout the End interval and not withheld by a declared
/// quirk that the run never delivered. A whole-directory traversal from
/// Beginning that reached a legal end must have seen every such name,
/// whatever its basis claims. None when this run alone cannot be judged:
/// it has no End, or it resumed (continuation, StartAfter) or listed a
/// narrower scope and so only covers names after its position; such a pass
/// is judged across its operations, never by its last one.
pub(crate) fn missing_names<C>(
    run: &OperationRun<C>,
    oracle: &ListingOracle<'_>,
) -> Option<Vec<Vec<u8>>> {
    if !run.from_beginning {
        return None;
    }
    let end = run.end()?;
    let delivered: HashSet<Vec<u8>> = run.names().into_iter().collect();
    Some(
        oracle
            .namespace
            .names_bound_throughout(oracle.directory, end.interval)
            .into_iter()
            .filter(|name| !delivered.contains(name) && !(oracle.hidden)(name))
            .collect(),
    )
}

/// A Qualified completion must not miss a name the journal proves present.
/// Only a run `missing_names` can judge alone is checked here.
pub(crate) fn check_qualified_coverage<C>(
    run: &OperationRun<C>,
    oracle: &ListingOracle<'_>,
) -> Vec<ConformanceViolation> {
    match run.end().and_then(EnumerationEndEvidence::completed_basis) {
        Some(CompletenessBasis::Qualified { .. }) => match missing_names(run, oracle) {
            Some(missing) if !missing.is_empty() => {
                vec![ConformanceViolation::QualifiedButIncomplete(missing)]
            }
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}
