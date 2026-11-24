use std::convert::Infallible;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use prisena_storage_access::ftps::{
    BROWSE_WINDOW_BYTES, BROWSE_WINDOW_ENTRIES, FtpsBrowseRequest, FtpsBrowseStop, FtpsDirectoryEnd,
};
use prisena_storage_access::{EntryObservation, Reply, StorageError, StorageFailure};
use tokio::sync::mpsc;

use crate::workspace_browser::{
    contract::*,
    policy::{failure, limited},
    scheduler::{Account, Reservation, Scheduler},
    wire::*,
};

use super::super::storage::{OutputMonitor, PaidBatch, StorageStop, project_path_entry};
use super::admission::{BrowseAdmission, ObservedWindow};
use super::{FtpsGrant, SIGNAL, ftps_failure, qualification};

type ListingResult = Result<Reply<FtpsDirectoryEnd>, StorageError>;
type ListingCall = Pin<Box<dyn Future<Output = ListingResult> + Send>>;

pub(crate) struct FtpsOperation {
    slice: Arc<OperationSlice>,
    grant: FtpsGrant,
    preparation: Box<dyn RetainedOwnership>,
    stop: StorageStop,
    authority: Arc<dyn OperationAuthority>,
    scheduler: Scheduler,
    admission: BrowseAdmission,
    preparation_cost: WorkCost,
    call: Option<ListingCall>,
    result: Option<ListingResult>,
    windows: mpsc::Receiver<ObservedWindow>,
    pending: Option<PendingWindow>,
    stream_reservation: Option<Reservation>,
    last_delivery: Option<(Tick, Duration)>,
    end: Option<EnumerationEndEvidence>,
    omissions: OmissionCounts,
    outputs: OutputMonitor,
}

struct PendingWindow {
    entries: std::vec::IntoIter<EntryObservation>,
    evidence: ObservationEvidence,
    omissions: OmissionCounts,
}

impl From<ObservedWindow> for PendingWindow {
    fn from(window: ObservedWindow) -> Self {
        Self {
            entries: window.page.entries.into_iter(),
            evidence: window.evidence,
            omissions: OmissionCounts {
                unrepresentable: u64::from(window.page.unrepresentable_entries),
                ..OmissionCounts::default()
            },
        }
    }
}

impl FtpsOperation {
    pub(super) fn new(
        prepared: PreparedOperation<FtpsGrant>,
        stop: StorageStop,
        authority: Arc<dyn OperationAuthority>,
        scheduler: Scheduler,
    ) -> Self {
        let (sender, windows) = mpsc::channel(1);
        let (slice, grant, preparation, preparation_cost) = prepared.into_parts();
        let slice = Arc::new(slice);
        let admission = BrowseAdmission::new(
            Arc::clone(&authority),
            Arc::clone(&slice),
            stop.clone(),
            grant.reserve_attempt,
            sender,
        );
        Self {
            slice,
            grant,
            preparation,
            stop,
            authority,
            scheduler,
            admission,
            preparation_cost,
            call: None,
            result: None,
            windows,
            pending: None,
            stream_reservation: None,
            last_delivery: None,
            end: None,
            omissions: OmissionCounts::default(),
            outputs: OutputMonitor::default(),
        }
    }

    fn start(&mut self) -> Result<(), BrowserFailure> {
        // One window each in the producer, the mailbox and the consumer.
        let row_bytes = std::mem::size_of::<EntryObservation>() + MAX_BROWSER_RAW_NAME_BYTES;
        let bytes = (3 * BROWSE_WINDOW_ENTRIES * row_bytes) as u64;
        if bytes > self.slice.limits.retained_bytes {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        let reservation = self.scheduler.reserve(
            Account::observation(&self.slice.directory, self.slice.binding.as_ref()),
            LiveResources {
                bytes,
                ..LiveResources::default()
            },
        )?;
        let dispatch = self.stop.admit_call()?;
        let request = FtpsBrowseRequest {
            scope: self.grant.scope,
            directory: self.grant.locator.clone(),
            handshake_wire_bytes: self.slice.limits.handshake_input_bytes,
            connect_timeout: self.slice.limits.connect,
            window_bytes: BROWSE_WINDOW_BYTES
                .min(self.scheduler.policy().protocol.body_bytes)
                .min(usize::try_from(self.slice.limits.source_bytes).unwrap_or(usize::MAX)),
            stop: FtpsBrowseStop {
                canceled: self.stop.canceled.clone(),
                revoked: self.stop.revoked.clone(),
            },
        };
        let storage = Arc::clone(&self.grant.storage);
        let admission = Arc::new(self.admission.clone());
        self.call = Some(Box::pin(async move {
            storage.browse_ftps(request, dispatch, admission).await
        }));
        self.stream_reservation = Some(reservation);
        Ok(())
    }

    async fn receive(&mut self) -> Result<Option<PendingWindow>, BrowserFailure> {
        if self.stream_reservation.is_none() {
            self.start()?;
        }
        if let Some(call) = &mut self.call {
            let completed = tokio::select! {
                biased;
                () = self.stop.canceled.cancelled() => {
                    self.grant.storage.cancel_operation(self.grant.scope.operation);
                    call.await
                }
                Some(window) = self.windows.recv() => return Ok(Some(window.into())),
                result = call.as_mut() => result,
            };
            self.call = None;
            self.result = Some(completed);
        }
        Ok(self.windows.try_recv().ok().map(Into::into))
    }

    fn deliver(&mut self, demand: BatchDemand) -> Result<Option<DriverStep>, BrowserFailure> {
        let pending = self
            .pending
            .as_mut()
            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
        let now = self.authority.clock().now();
        self.authority.admit_retained_delivery(&self.slice)?;
        let row_bytes = std::mem::size_of::<NativeEntry>() + MAX_BROWSER_RAW_NAME_BYTES;
        let count = pending
            .entries
            .len()
            .min(demand.entries)
            .min(demand.retained_bytes / row_bytes);
        if count == 0 {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        let resources = LiveResources {
            bytes: (count * row_bytes) as u64,
            ..LiveResources::default()
        };
        let payment = self.scheduler.reserve(
            Account::observation(&self.slice.directory, self.slice.binding.as_ref()),
            resources,
        )?;
        let mut entries = Vec::with_capacity(count);
        let mut omissions = std::mem::take(&mut pending.omissions);
        for item in pending.entries.by_ref().take(count) {
            if let Some(entry) = project_path_entry(item) {
                entries.push(entry);
            } else {
                omissions.unrepresentable += 1;
            }
        }
        let evidence = pending.evidence.clone();
        if pending.entries.len() == 0 {
            self.pending = None;
        }
        self.omissions.add(omissions);
        if entries.is_empty() {
            return Ok(None);
        }
        self.last_delivery = Some((now, demand.backpressure_budget));
        Ok(Some(DriverStep::Batch(NativeBatch {
            entries,
            scope: NativeScope::Directory,
            evidence,
            basis: CompletenessBasis::ServerReported,
            omissions,
            directory: DirectoryObservation::NotObservable,
            ownership: Box::new(PaidBatch::new(payment, self.outputs.clone(), resources)),
        })))
    }

    fn terminal(&mut self) -> Result<DriverStep, BrowserFailure> {
        self.authority.admit_retained_delivery(&self.slice)?;
        let reply = self
            .result
            .take()
            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
        let facts = self.admission.facts();
        self.omissions.unrepresentable = self
            .omissions
            .unrepresentable
            .max(u64::from(facts.unrepresentable_entries));
        let end = facts
            .refusal
            .clone()
            .map_or_else(
                || {
                    reply
                        .map_err(|error| ftps_failure(error.reason))
                        .map(|reply| reply.value)
                },
                Err,
            )
            .map_err(|mut error| {
                error.omissions = self.omissions;
                error
            })?;
        self.omissions.known_truncated = end.facts.reported_truncation;
        if let Some(limit) = end.partial_limit {
            let mut problem = ftps_failure(StorageFailure::Limit(limit));
            problem.omissions = self.omissions;
            return Err(problem);
        }
        let evidence = facts
            .completion
            .as_ref()
            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
        let end = EnumerationEndEvidence {
            pass: self.slice.pass,
            directory_epoch: self.slice.directory.directory_epoch,
            capability_epoch: self.slice.capability_epoch,
            scope: NativeScope::Directory,
            interval: evidence.interval,
            signal: SIGNAL,
            legal_protocol_end: true,
            all_dispatched_results_processed: true,
            binding_and_query_still_applicable: true,
            consistency: PageConsistency::TraversalObservation,
            basis: if self.omissions.known_truncated {
                CompletenessBasis::KnownTruncated
            } else {
                CompletenessBasis::ServerReported
            },
            omissions: self.omissions,
        };
        self.end = Some(end.clone());
        Ok(DriverStep::End(end))
    }

    async fn next_step(&mut self, demand: BatchDemand) -> Result<DriverStep, BrowserFailure> {
        let now = self.authority.clock().now();
        if self.last_delivery.is_some_and(|(then, budget)| {
            Duration::from_millis(now.0.saturating_sub(then.0)) >= budget
        }) {
            return Err(limited(BrowserLimitReason::Backpressure));
        }
        loop {
            if self.stop.canceled.is_cancelled() {
                return Ok(DriverStep::Stopped);
            }
            if self.authority.clock().now() >= self.slice.deadline {
                return Err(failure(BrowserErrorCode::OperationExpired));
            }
            if self.pending.is_none() {
                self.pending = self.receive().await?;
                if self.stop.canceled.is_cancelled() {
                    return Ok(DriverStep::Stopped);
                }
                if self.pending.is_none() {
                    return self.terminal();
                }
            }
            if let Some(batch) = self.deliver(demand)? {
                return Ok(batch);
            }
        }
    }
}

impl NamespaceOperation for FtpsOperation {
    type Continuation = Infallible;
    type Stop = StorageStop;

    fn stop_handle(&self) -> Self::Stop {
        self.stop.clone()
    }

    async fn next(&mut self, demand: BatchDemand) -> DriverStep {
        self.next_step(demand)
            .await
            .unwrap_or_else(DriverStep::Failed)
    }

    async fn finish(mut self, _reason: FinishReason) -> DriverSettlement<Self::Continuation> {
        self.windows.close();
        if let Some(call) = self.call.take() {
            self.grant
                .storage
                .cancel_operation(self.grant.scope.operation);
            let _ = call.await;
        } else if self.end.is_some() {
            self.grant
                .storage
                .finish_operation(self.grant.scope.operation);
        }
        drop(self.pending.take());
        while self.windows.try_recv().is_ok() {}
        drop(self.stream_reservation.take());
        drop(self.grant);
        drop(self.preparation);
        let native = self.admission.facts();
        self.omissions.unrepresentable = self
            .omissions
            .unrepresentable
            .max(u64::from(native.unrepresentable_entries));
        let mut cost = self.preparation_cost;
        crate::workspace_browser::authority::add_cost(&mut cost, native.cost);
        let capability = if self.end.is_some() || native.qualification.is_some() {
            let value = qualification(native.qualification);
            Some(CapabilityFinding {
                enumeration: value.clone(),
                completion: value,
            })
        } else {
            None
        };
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
                    cost,
                    omissions: self.omissions,
                    capability,
                },
                remaining,
            ),
            continuation: None,
        }
    }
}
