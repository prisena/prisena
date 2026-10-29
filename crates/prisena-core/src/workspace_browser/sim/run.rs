//! Drives one operation of any `NamespaceDriver` through the contract
//! lifecycle (stop handle → prepare → into_operation → begin → next* →
//! finish) and checks the recorded steps against the Driver's own
//! `SourceTraits`. Generic over the Driver, so WP-H1, WP10a and WP11a can
//! run their real Drivers over mock servers with the same checks the fakes
//! pass. Pending futures are always polled to completion; stop is requested
//! through the stop handle, never by dropping a future.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use crate::workspace_browser::contract::{
    BatchDemand, BrowserFailure, CapabilityEpoch, CompletenessBasis, CompletionSignal,
    CrossOperationContinuation, CrossOperationIdentity, DirectoryBindingEpoch,
    DirectoryObservation, DriverStep, EnumerationEndEvidence, FinishReason, LiveResources,
    NameBindingProbeResult, NamespaceDriver, NamespaceOperation, NamespaceWork, NativeEntry,
    NativeObjectIdentity, NativeScope, ObservationEvidence, OmissionCounts, OperationAuthority,
    OperationId, PreparationFailure, PreparationRequest, ProbeSupport, ResourceSettlement,
    Settlement, SourceTraits, StopHandle, StopReason,
};
use crate::workspace_browser::wire::{BrowserComparator, BrowserFacet};

use super::authority::SimAuthority;
use super::clock::SimClock;
use super::ledger::is_zero;

/// How the runner plays the core's side of one operation.
#[derive(Clone, Debug)]
pub(crate) struct RunPlan {
    /// Native batch demand per `next` (not a UI window).
    pub entries: usize,
    /// Backpressure deadline granted with each demand, from the call time.
    pub patience: Duration,
    /// Clock advance before each `next` after the first (a slow consumer).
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

/// A batch as the core received it; its payment owner was released after
/// recording, as a consuming core would.
#[derive(Debug)]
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

/// Runs one operation to settlement. `register` (the sim authority) records
/// the Slice before `begin`, so cleanup of a never-dispatched operation still
/// has its frozen allowance.
pub(crate) async fn run_operation<D: NamespaceDriver>(
    driver: &D,
    clock: &SimClock,
    authority: Arc<dyn OperationAuthority>,
    register: Option<&SimAuthority>,
    request: PreparationRequest,
    work: NamespaceWork<D::Continuation>,
    plan: &RunPlan,
) -> OperationRun<D::Continuation> {
    let mut run = OperationRun {
        operation: request.id,
        directory_epoch: request.directory.directory_epoch,
        capability_epoch: request.capability_epoch,
        traits: driver.source_traits(&request.directory).ok(),
        steps: Vec::new(),
        finish_reason: None,
        settlement: None,
        continuation: None,
        preparation_failure: None,
    };
    let stop = driver.new_stop_handle(request.id);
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
    if let Some(authority) = register {
        authority.register(&prepared.slice);
    }
    let mut operation = match driver.begin(prepared, work, stop.clone(), authority) {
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
            backpressure_deadline: clock.after(plan.patience).unwrap_or_else(|| clock.now()),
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
            DriverStep::Probe(probe) => run.steps.push(StepRecord::Probe(probe)),
            DriverStep::ProbesFinished { completed } => {
                run.steps.push(StepRecord::ProbesFinished(completed));
                break FinishReason::End;
            }
            DriverStep::End(end) => {
                run.steps.push(StepRecord::End(end));
                break FinishReason::End;
            }
            DriverStep::Failed(failure) => {
                run.steps.push(StepRecord::Failed(failure.clone()));
                break FinishReason::Failed(failure);
            }
            DriverStep::Stopped => {
                run.steps.push(StepRecord::Stopped);
                break FinishReason::Stopped(requested.unwrap_or(StopReason::Cancelled));
            }
        }
    };
    run.finish_reason = Some(reason.clone());
    let settled = operation.finish(reason).await;
    run.settlement = Some(settled.settlement);
    run.continuation = settled.continuation;
    run
}

fn facet_rank(facet: BrowserFacet) -> u8 {
    match facet {
        BrowserFacet::Name => 0,
        BrowserFacet::Object => 1,
        BrowserFacet::Prefix => 2,
    }
}

/// One way a Driver's observable behavior contradicts its declared traits.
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
    /// A legal end before every dispatched reply was processed.
    EndBeforePriorReplies,
    StepAfterTerminal,
    MissingTerminal,
    QualifiedDespiteOmissions,
    ProbeKindMismatch,
    ProbeWithoutEntryGeneration,
    /// A RestartOnly source returned a continuation.
    UndeclaredContinuation,
    /// A directory observation other than Unchanged arrived with entries.
    ObservationWithEntries,
    ReleasedWithLiveResources,
}

/// Checks a finished run against the traits the Driver declared for it.
pub(crate) fn check_run<C>(run: &OperationRun<C>) -> Vec<ConformanceViolation> {
    use ConformanceViolation as V;
    let mut violations = Vec::new();
    let Some(traits) = &run.traits else {
        return violations;
    };
    if run.preparation_failure.is_some() {
        return violations;
    }
    match run.steps.iter().position(StepRecord::terminal) {
        None => violations.push(V::MissingTerminal),
        Some(index) if index + 1 != run.steps.len() => violations.push(V::StepAfterTerminal),
        Some(_) => {}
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
        if !batch.entries.is_empty() && batch.directory != DirectoryObservation::Unchanged {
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
        if end.legal_protocol_end && !end.all_dispatched_results_processed {
            violations.push(V::EndBeforePriorReplies);
        }
        if end.directory_epoch != run.directory_epoch
            || end.capability_epoch != run.capability_epoch
            || end.interval.start > end.interval.end
        {
            violations.push(V::EvidenceMismatch);
        }
        let omitted = end.omissions.known_truncated
            || end.omissions.unrepresentable > 0
            || end.omissions.client_skipped > 0
            || end.omissions.server_skipped.is_some_and(|count| count > 0);
        if omitted
            && matches!(
                end.completed_basis(),
                Some(CompletenessBasis::Qualified { .. })
            )
        {
            violations.push(V::QualifiedDespiteOmissions);
        }
    }
    if run.continuation.is_some()
        && traits.continuation.value == Some(CrossOperationContinuation::RestartOnly)
    {
        violations.push(V::UndeclaredContinuation);
    }
    if let Some(settlement) = &run.settlement
        && settlement.facts.resources == ResourceSettlement::Released
        && !is_zero(settlement.facts.live)
    {
        violations.push(V::ReleasedWithLiveResources);
    }
    violations
}
