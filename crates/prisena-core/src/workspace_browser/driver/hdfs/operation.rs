use std::{
    future::Future,
    sync::atomic::{AtomicU64, Ordering},
};

use prisena_storage_access::{
    EntryKind, ListContinuation, ListRequest, OperationUsage, Reply, StatKind, StatRequest,
    StorageError,
};

use crate::workspace_browser::{authority::add_cost, scheduler::Reservation};

use super::*;

const MAX_DRIVER_ATTEMPTS: u32 = 3;

enum DirectoryReply<T> {
    Value(T),
    Binding(DirectoryObservation),
}

fn directory_reply<T>(error: StorageFailure) -> Result<DirectoryReply<T>, BrowserFailure> {
    let observation = match error {
        StorageFailure::NotFound => DirectoryObservation::AbsentInAuthorizedView,
        StorageFailure::NotDirectory => DirectoryObservation::ReplacedByNonDirectory,
        StorageFailure::UnsupportedSource(_) => DirectoryObservation::RefusedPath,
        other => return Err(browser_failure(other)),
    };
    Ok(DirectoryReply::Binding(observation))
}

/// Per-Slice state. A server cursor and borrowed Storage Access operation stay
/// here until finish; a later Slice always starts its own traversal.
pub(crate) struct HdfsOperation {
    slice: OperationSlice,
    grant: HdfsGrant,
    reservations: Box<dyn RetainedOwnership>,
    stop: HdfsStop,
    authority: Arc<dyn OperationAuthority>,
    scheduler: Scheduler,
    cost: WorkCost,
    batches: u64,
    inspected: u32,
    cursor: Option<ListContinuation>,
    directory: Option<DirectoryObservation>,
    last_evidence: Option<ObservationEvidence>,
    end: Option<EnumerationEndEvidence>,
    exhausted: bool,
    outputs: OutputMonitor,
}

impl HdfsOperation {
    pub(super) fn new(
        prepared: PreparedOperation<HdfsGrant>,
        stop: HdfsStop,
        authority: Arc<dyn OperationAuthority>,
        scheduler: Scheduler,
    ) -> Self {
        let (slice, grant, reservations, cost) = prepared.into_parts();
        Self {
            slice,
            grant,
            reservations,
            stop,
            authority,
            scheduler,
            cost,
            batches: 0,
            inspected: 0,
            cursor: None,
            directory: None,
            last_evidence: None,
            end: None,
            exhausted: false,
            outputs: OutputMonitor::default(),
        }
    }

    fn checkpoint(&self) -> Result<(), BrowserFailure> {
        if self.stop.canceled.is_cancelled() {
            return Err(failure(BrowserErrorCode::Cancelled));
        }
        if self.authority.clock().now() >= self.slice.deadline {
            return Err(failure(BrowserErrorCode::OperationExpired));
        }
        Ok(())
    }

    async fn source_call<T, F, Work>(
        &mut self,
        mut start: F,
        visible_entries: impl Fn(&T) -> u64 + Send,
    ) -> Result<(DirectoryReply<T>, ObservationEvidence), BrowserFailure>
    where
        F: FnMut(CallAdmission) -> Work + Send,
        Work: Future<Output = Result<Reply<T>, StorageError>> + Send,
        T: Send,
    {
        for attempt in 1..=MAX_DRIVER_ATTEMPTS {
            self.checkpoint()?;
            let admission = self.stop.admit_call()?;
            let ticket = self.authority.admit_request(
                &self.slice,
                RequestIntent {
                    action: AccessAction::Enumerate,
                    scope: NativeScope::Directory,
                    attempt,
                    requested_deadline: self.slice.deadline,
                    // The listing envelope meters NameNode frames as wire input.
                    reserved_input_bytes: 0,
                },
            )?;
            let access = start(admission.clone());
            tokio::pin!(access);
            let result = tokio::select! {
                biased;
                () = self.stop.canceled.cancelled() => {
                    // A durable rebind fences publication and further calls. An
                    // admitted old call may finish on its original connection.
                    if self.stop.reason() != Some(StopReason::Rebinding)
                        || !admission.dispatched()
                    {
                        self.grant.storage.cancel_operation(self.grant.scope.operation);
                    }
                    access.await
                }
                result = &mut access => result,
            };
            let (outcome, usage) = match result {
                Ok(reply) => (Ok(DirectoryReply::Value(reply.value)), reply.usage),
                Err(error) => (directory_reply(error.reason), error.usage),
            };
            let mut cost = access_cost(usage, attempt);
            if let Ok(DirectoryReply::Value(value)) = &outcome {
                cost.entries = visible_entries(value);
            }
            add_cost(&mut self.cost, cost);
            let at = self.authority.clock().now();
            let publication = self
                .checkpoint()
                .and_then(|()| outcome.as_ref().map(|_| ()).map_err(Clone::clone));
            let decision = self.authority.complete_request(
                ticket,
                RequestOutcome {
                    completed_at: at,
                    result: publication,
                    cost,
                },
            );
            let outcome = match decision {
                CompletionDecision::Observed(value) => {
                    return outcome.map(|reply| (reply, value.evidence));
                }
                CompletionDecision::Refused(refused) => refused.failure,
                CompletionDecision::InvalidTicket(_) => failure(BrowserErrorCode::Protocol),
            };
            if attempt == MAX_DRIVER_ATTEMPTS
                || outcome.code != BrowserErrorCode::EndpointUnavailable
                || self.checkpoint().is_err()
            {
                return Err(outcome);
            }
        }
        Err(failure(BrowserErrorCode::EndpointUnavailable))
    }

    async fn directory_check(&mut self) -> Result<DirectoryObservation, BrowserFailure> {
        let storage = Arc::clone(&self.grant.storage);
        let request = StatRequest {
            scope: self.grant.scope,
            locator: self.grant.locator.clone(),
            kind: StatKind::Entry,
        };
        let (reply, _) = self
            .source_call(
                move |admission| {
                    let storage = Arc::clone(&storage);
                    let request = request.clone();
                    async move { storage.stat_with_admission(request, Some(admission)).await }
                },
                |_| 0,
            )
            .await?;
        let stat = match reply {
            DirectoryReply::Value(stat) => stat,
            DirectoryReply::Binding(observation) => return Ok(observation),
        };
        if stat.kind != EntryKind::Directory {
            return Ok(DirectoryObservation::ReplacedByNonDirectory);
        }
        let actual = stat.hdfs.and_then(listing::identity);
        let mut binding = self.slice.directory.clone();
        if binding.expected_identity.is_none()
            && let Some(root) = &self.grant.root_identity
        {
            if let Some(identity) = &actual {
                root.get_or_init(|| identity.clone());
            }
            binding.expected_identity = root.get().cloned();
        }
        Ok(binding.observe_identity(actual))
    }

    async fn list_next(&mut self, demand: BatchDemand) -> Result<DriverStep, BrowserFailure> {
        if self.batches >= self.slice.limits.batches {
            return Err(limited(BrowserLimitReason::Requests));
        }
        let remaining = self.slice.limits.entries.saturating_sub(self.cost.entries) as usize;
        let bytes_per_entry = std::mem::size_of::<NativeEntry>() + 255;
        let capacity = demand
            .entries
            .min(remaining)
            .min(demand.retained_bytes / bytes_per_entry);
        if capacity == 0 {
            return Err(limited(if remaining == 0 {
                BrowserLimitReason::Entries
            } else {
                BrowserLimitReason::ResourceCapacity
            }));
        }
        let resources = LiveResources {
            bytes: (capacity * bytes_per_entry) as u64,
            ..LiveResources::default()
        };
        let account = Account::observation(&self.slice.directory, self.slice.binding.as_ref());
        let payment = self.scheduler.reserve(account, resources)?;
        let storage = Arc::clone(&self.grant.storage);
        let request = ListRequest {
            scope: self.grant.scope,
            directory: self.grant.locator.clone(),
            max_entries: capacity as u32,
            continuation: self.cursor.clone(),
        };
        let (reply, evidence) = self
            .source_call(
                move |admission| {
                    let storage = Arc::clone(&storage);
                    let request = request.clone();
                    async move { storage.list_with_admission(request, Some(admission)).await }
                },
                |batch| batch.entries.len() as u64,
            )
            .await?;
        let batch = match reply {
            DirectoryReply::Value(batch) => batch,
            DirectoryReply::Binding(observation) => return Ok(DriverStep::Directory(observation)),
        };
        self.inspected = self.inspected.saturating_add(batch.inspected_entries);
        if self.inspected > prisena_storage_access::MAX_DIRECTORY_ENTRIES {
            return Err(limited(BrowserLimitReason::Entries));
        }
        self.cursor = batch.continuation;
        self.exhausted = self.cursor.is_none();
        self.last_evidence = Some(evidence.clone());
        if batch.entries.is_empty() {
            self.checkpoint()?;
            return Ok(self.protocol_end());
        }
        self.batches += 1;
        // The Browser also bounds the allocation capacity of a native batch.
        let mut entries = Vec::with_capacity(batch.entries.len());
        for entry in batch.entries {
            entries.push(listing::project(entry)?);
        }
        let directory = self
            .directory
            .clone()
            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
        Ok(DriverStep::Batch(NativeBatch {
            entries,
            scope: NativeScope::Directory,
            evidence,
            basis: CompletenessBasis::ServerReported,
            omissions: OmissionCounts::default(),
            directory,
            ownership: Box::new(PaidBatch::new(payment, self.outputs.clone(), resources)),
        }))
    }

    fn protocol_end(&mut self) -> DriverStep {
        let end = EnumerationEndEvidence {
            pass: self.slice.pass,
            directory_epoch: self.slice.directory.directory_epoch,
            capability_epoch: self.slice.capability_epoch,
            scope: NativeScope::Directory,
            interval: ObservationInterval {
                start: self.grant.started_at,
                end: self
                    .last_evidence
                    .as_ref()
                    .map_or(self.authority.clock().now(), |observed| {
                        observed.interval.end
                    }),
            },
            signal: CompletionSignal::RemainingEntriesZero,
            legal_protocol_end: true,
            all_dispatched_results_processed: true,
            binding_and_query_still_applicable: true,
            consistency: PageConsistency::Unknown,
            basis: CompletenessBasis::ServerReported,
            omissions: OmissionCounts::default(),
        };
        self.end = Some(end.clone());
        DriverStep::End(end)
    }
}

impl NamespaceOperation for HdfsOperation {
    type Continuation = Infallible;
    type Stop = HdfsStop;

    fn stop_handle(&self) -> HdfsStop {
        self.stop.clone()
    }

    async fn next(&mut self, demand: BatchDemand) -> DriverStep {
        if let Err(reason) = self.checkpoint() {
            return failed(reason);
        }
        if self.directory.is_none() {
            let observation = match self.directory_check().await {
                Ok(observation) => observation,
                Err(reason) => return failed(reason),
            };
            if !observation.admits(&self.slice.directory) {
                return DriverStep::Directory(observation);
            }
            self.directory = Some(observation);
        }
        if self.exhausted {
            return self.protocol_end();
        }
        self.list_next(demand).await.unwrap_or_else(failed)
    }

    async fn finish(self, reason: FinishReason) -> DriverSettlement<Infallible> {
        if matches!(reason, FinishReason::End)
            && self.end.is_some()
            && !self.stop.canceled.is_cancelled()
        {
            self.grant
                .storage
                .finish_operation(self.grant.scope.operation);
        }
        drop(self.grant);
        drop(self.reservations);
        let live = self.outputs.live_resources();
        let remaining =
            (live.bytes != 0).then_some(Box::new(self.outputs) as Box<dyn RetainedOwnership>);
        DriverSettlement {
            settlement: Settlement::unsettled(
                self.slice.id,
                SettlementFacts {
                    enumeration: self.end,
                    projection: ProjectionSettlement::Pending,
                    resources: if remaining.is_some() {
                        ResourceSettlement::TransferredToObservation
                    } else {
                        ResourceSettlement::Released
                    },
                    live,
                    cost: self.cost,
                    omissions: OmissionCounts::default(),
                    capability: None,
                },
                remaining,
            ),
            continuation: None,
        }
    }
}

fn failed(reason: BrowserFailure) -> DriverStep {
    if reason.code == BrowserErrorCode::Cancelled {
        DriverStep::Stopped
    } else {
        DriverStep::Failed(reason)
    }
}

fn access_cost(usage: OperationUsage, attempt: u32) -> WorkCost {
    WorkCost {
        logical_requests: usage.logical_requests,
        physical_attempts: usage.physical_attempts,
        authentications: usage.sign_ins,
        source_bytes: usage.source_bytes,
        retries: if attempt > 1 {
            usage.physical_attempts
        } else {
            0
        },
        ..WorkCost::default()
    }
}

#[derive(Clone, Default)]
struct OutputMonitor(Arc<AtomicU64>);

impl RetainedOwnership for OutputMonitor {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.0.load(Ordering::Acquire),
            ..LiveResources::default()
        }
    }
}

struct PaidBatch {
    reservation: Option<Reservation>,
    monitor: OutputMonitor,
    live: LiveResources,
}

impl PaidBatch {
    fn new(reservation: Reservation, monitor: OutputMonitor, live: LiveResources) -> Self {
        monitor.0.fetch_add(live.bytes, Ordering::AcqRel);
        Self {
            reservation: Some(reservation),
            monitor,
            live,
        }
    }
}

impl RetainedOwnership for PaidBatch {
    fn live_resources(&self) -> LiveResources {
        self.live
    }
}

impl Drop for PaidBatch {
    fn drop(&mut self) {
        drop(self.reservation.take());
        self.monitor.0.fetch_sub(self.live.bytes, Ordering::AcqRel);
    }
}
