use prisena_format_plugin_host::root_handle::{
    BULK_BUFFER_BYTES, DirectoryStream, LocalEntry, MAX_LOCAL_NAME_BYTES,
};

use super::*;

struct PaidStream {
    stream: DirectoryStream,
    _payment: Arc<Payment>,
    evidence: Option<ObservationEvidence>,
}

/// Move-only, one-use observation stream. No seek token or serializable cursor.
pub(crate) struct LocalContinuation {
    stream: PaidStream,
    directory: Arc<BoundDirectory>,
    query: BrowserQuery,
    pass: PassId,
    scanned: usize,
    started: Tick,
}

pub(crate) struct LocalOperation {
    state: Option<State>,
    stop: LocalStop,
    _activity: Arc<Payment>,
}

struct State {
    slice: OperationSlice,
    directory: Arc<BoundDirectory>,
    reservations: Box<dyn RetainedOwnership>,
    _activity: Arc<Payment>,
    stop: LocalStop,
    authority: Arc<dyn OperationAuthority>,
    budget: Arc<LocalBudget>,
    limits: LocalLimits,
    clock: LocalClock,
    stream: Option<PaidStream>,
    probes: Option<NameBindingProbeBatch>,
    findings: Vec<ProbeFinding>,
    probe_index: usize,
    probe_evidence: Option<ObservationEvidence>,
    cost: WorkCost,
    batches: u64,
    scanned: usize,
    started: Tick,
    end: Option<EnumerationEndEvidence>,
    terminal: bool,
}

struct Finished {
    operation: OperationId,
    facts: SettlementFacts,
    continuation: Option<LocalContinuation>,
    reservations: Box<dyn RetainedOwnership>,
    retain_probes: bool,
}

impl LocalOperation {
    pub(super) fn begin(
        prepared: PreparedOperation<LocalGrant>,
        work: NamespaceWork<LocalContinuation>,
        stop: LocalStop,
        authority: Arc<dyn OperationAuthority>,
        budget: Arc<LocalBudget>,
        limits: LocalLimits,
        clock: LocalClock,
    ) -> PreparationResult<Self> {
        let grant = &prepared.grant;
        let slice = &prepared.slice;
        let frozen = &grant.frozen;
        let expected_deadline = u64::try_from(frozen.limits.wall.as_millis())
            .ok()
            .and_then(|wall| grant.started.0.checked_add(wall));
        let valid = grant.operation == slice.id
            && stop.operation == slice.id
            && Arc::ptr_eq(&stop.stopped, &grant.stop.stopped)
            && slice.directory == grant.directory.binding
            && slice.capability_epoch == grant.directory.traits.epoch
            && slice.generation.is_none()
            && slice.binding.is_none()
            && slice.completion_rule == CompletionRule::LocalOperationDeadline
            && slice.owner == frozen.owner
            && slice.pass == frozen.pass
            && slice.scope == frozen.scope
            && slice.query == frozen.query
            && slice.purpose == frozen.purpose
            && slice.limits == frozen.limits
            && slice.policy_epoch == frozen.policy_epoch
            && Some(slice.deadline.0) == expected_deadline
            && slice.cleanup.calls == frozen.cleanup.calls
            && slice.cleanup.bytes == frozen.cleanup.bytes
            && slice.cleanup.tasks == frozen.cleanup.tasks
            && Some(slice.cleanup.deadline.0)
                == expected_deadline.and_then(|deadline| {
                    u64::try_from(frozen.cleanup.grace.as_millis())
                        .ok()
                        .and_then(|grace| deadline.checked_add(grace))
                })
            && !grant.directory.invalid.load(Ordering::Acquire);
        let work_valid = match &work {
            NamespaceWork::Enumerate(EnumerationStart::Beginning) => {
                slice.scope == NativeScope::Directory
            }
            NamespaceWork::Enumerate(EnumerationStart::Continuation(c)) => {
                slice.scope == NativeScope::Directory
                    && Arc::ptr_eq(&c.directory, &grant.directory)
                    && c.query == slice.query
                    && c.pass == slice.pass
            }
            NamespaceWork::Probes(batch) => {
                batch.probes().len() <= limits.probes.per_operation.count
                    && matches!(&slice.scope, NativeScope::NameBindings { keys }
                        if keys.len() == batch.probes().len() && keys.iter().zip(batch.probes()).all(|(key, probe)| key == &probe.key))
                    && batch.probes().iter().all(|p| {
                        p.directory == slice.directory
                            && p.kind == ProbeKind::ExactName
                            && p.key.facet == BrowserFacet::Name
                            && p.key.comparator == BrowserComparator::NoGlobalOrder
                            && valid_name(
                                p.key.name.bytes(),
                                limits.locator.raw_name_bytes.min(MAX_LOCAL_NAME_BYTES),
                            )
                    })
            }
            _ => false,
        };
        if !valid || !work_valid {
            return Err(prepared.reject(fail(BrowserErrorCode::ContinuationInvalid)));
        }
        if clock() >= slice.deadline {
            return Err(prepared.reject(fail(BrowserErrorCode::OperationExpired)));
        }
        if let Err(error) = stop.check() {
            return Err(prepared.reject(error));
        }
        let work = match work {
            NamespaceWork::Probes(batch) => {
                // Repack under this Driver's exact paid probe limit. WP0 hides
                // the source Vec capacity; its caller retains original input
                // payment until this bounded replacement has been constructed.
                if let Err(error) = probe_copy_size(&batch, limits.probes) {
                    return Err(prepared.reject(error));
                }
                let mut probes = Vec::with_capacity(batch.probes().len());
                for probe in batch.probes() {
                    probes.push(NameBindingProbe {
                        directory: probe.directory.clone(),
                        key: RawKey {
                            name: probe.key.name.clone(),
                            comparator: probe.key.comparator,
                            facet: probe.key.facet,
                        },
                        kind: probe.kind,
                        expected_observation: probe.expected_observation,
                    });
                }
                let probes = match NameBindingProbeBatch::new(probes, limits.probes) {
                    Ok(probes) => probes,
                    Err(error) => return Err(prepared.reject(error)),
                };
                NamespaceWork::Probes(probes)
            }
            work => work,
        };
        let (stream, probes, scanned, started) = match work {
            NamespaceWork::Enumerate(EnumerationStart::Continuation(c)) => {
                (Some(c.stream), None, c.scanned, c.started)
            }
            NamespaceWork::Probes(p) => (None, Some(p), 0, clock()),
            _ => (None, None, 0, clock()),
        };
        Ok(Self {
            stop: stop.clone(),
            _activity: Arc::clone(&prepared.grant.activity),
            state: Some(State {
                slice: prepared.slice,
                directory: prepared.grant.directory,
                reservations: prepared.reservations,
                _activity: prepared.grant.activity,
                stop,
                authority,
                budget,
                limits,
                clock,
                stream,
                probes,
                findings: Vec::new(),
                probe_index: 0,
                probe_evidence: None,
                cost: prepared.preparation_cost,
                batches: 0,
                scanned,
                started,
                end: None,
                terminal: false,
            }),
        })
    }
}

pub(super) fn probe_copy_size(
    batch: &NameBindingProbeBatch,
    limits: ProbeLimits,
) -> Result<usize, BrowserFailure> {
    let base = batch
        .probes()
        .len()
        .checked_mul(std::mem::size_of::<NameBindingProbe>())
        .and_then(|bytes| bytes.checked_add(std::mem::size_of::<NameBindingProbeBatch>()))
        .ok_or_else(budget::capacity)?;
    let bytes = batch
        .probes()
        .iter()
        .try_fold(base, |bytes, probe| {
            bytes
                .checked_add(probe.directory.root.0.len())?
                .checked_add(probe.directory.locator.len())?
                .checked_add(probe.key.name.bytes().len())
        })
        .ok_or_else(budget::capacity)?;
    if bytes > limits.per_operation.bytes {
        return Err(limit(BrowserLimitReason::Bytes));
    }
    Ok(bytes)
}

impl NamespaceOperation for LocalOperation {
    type Continuation = LocalContinuation;
    type Stop = LocalStop;
    fn stop_handle(&self) -> LocalStop {
        self.stop.clone()
    }

    async fn next(&mut self, demand: BatchDemand) -> DriverStep {
        let Some(mut state) = self.state.take() else {
            return DriverStep::Failed(fail(BrowserErrorCode::Protocol));
        };
        // The original paid state moves into the worker and remains there until
        // actual join. Stop never aborts/detaches the blocking syscall.
        match tokio::task::spawn_blocking(move || {
            let step = state.step(demand);
            (state, step)
        })
        .await
        {
            Ok((state, step)) => {
                self.state = Some(state);
                step
            }
            Err(_) => DriverStep::Failed(fail(BrowserErrorCode::UnknownCause)),
        }
    }

    async fn finish(mut self, reason: FinishReason) -> DriverSettlement<LocalContinuation> {
        let Some(state) = self.state.take() else {
            return DriverSettlement {
                settlement: Settlement {
                    operation: self.stop.operation,
                    facts: SettlementFacts {
                        enumeration: None,
                        projection: ProjectionSettlement::Refused,
                        resources: ResourceSettlement::Released,
                        live: LiveResources::default(),
                        cost: WorkCost::default(),
                    },
                    remaining: None,
                },
                continuation: None,
            };
        };
        // Cleanup only closes already owned local descriptors. Never reacquire
        // source or credentials; resource payment follows actual close/drop.
        let authority = Arc::clone(&state.authority);
        match tokio::task::spawn_blocking(move || state.finish(reason)).await {
            Ok(finished) => {
                // Probe results have no owner field in WP0. Until the CR adds
                // one, the core must retain this settlement owner alongside all
                // returned probes. It pays bytes only, never an idle task/FD.
                let remaining = if finished.retain_probes {
                    Some(finished.reservations)
                } else {
                    drop(finished.reservations);
                    None
                };
                let mut settlement = authority.settle_operation(finished.operation, finished.facts);
                if let Some(owner) = remaining {
                    settlement.remaining = Some(Box::new(ProbeOwners {
                        result: owner,
                        authority: settlement.remaining.take(),
                    }));
                }
                DriverSettlement {
                    settlement,
                    continuation: finished.continuation,
                }
            }
            Err(_) => DriverSettlement {
                settlement: Settlement {
                    operation: self.stop.operation,
                    facts: SettlementFacts {
                        enumeration: None,
                        projection: ProjectionSettlement::Refused,
                        resources: ResourceSettlement::Released,
                        live: LiveResources::default(),
                        cost: WorkCost::default(),
                    },
                    remaining: None,
                },
                continuation: None,
            },
        }
    }
}

impl State {
    fn check(&self) -> Result<(), BrowserFailure> {
        self.stop.check()?;
        if (self.clock)() >= self.slice.deadline {
            return Err(fail(BrowserErrorCode::OperationExpired));
        }
        Ok(())
    }

    fn evidence(&self, interval: ObservationInterval) -> ObservationEvidence {
        ObservationEvidence {
            interval,
            native_sequence: NativeObservationSequence(0),
            entry_generation: None,
            directory_epoch: self.slice.directory.directory_epoch,
            capability_epoch: self.slice.capability_epoch,
        }
    }

    fn request(&mut self, refill: bool) -> Result<ObservationEvidence, BrowserFailure> {
        self.check()?;
        if self.cost.physical_attempts >= self.slice.limits.physical_attempts
            || self.cost.logical_requests >= self.slice.limits.logical_requests
        {
            return Err(limit(BrowserLimitReason::Requests));
        }
        if refill
            && self
                .cost
                .source_bytes
                .saturating_add(BULK_BUFFER_BYTES as u64)
                > self.slice.limits.source_bytes
        {
            return Err(limit(BrowserLimitReason::Bytes));
        }
        let ticket = self.authority.admit_request(
            &self.slice,
            RequestIntent {
                action: if self.probes.is_some() {
                    AccessAction::ProbeName
                } else {
                    AccessAction::Enumerate
                },
                scope: self.slice.scope.clone(),
                attempt: 1,
                requested_deadline: self.slice.deadline,
                reserved_input_bytes: if refill { BULK_BUFFER_BYTES as u64 } else { 0 },
            },
        )?;
        let start = (self.clock)();
        let mut cost = WorkCost {
            logical_requests: 1,
            physical_attempts: 1,
            ..WorkCost::default()
        };
        let result = (|| {
            self.check()?;
            self.directory.validate()?;
            if self.stream.is_none() {
                let payment = self.budget.reserve(LiveResources {
                    file_descriptors: 1,
                    bytes: (BULK_BUFFER_BYTES + 512) as u64,
                    ..LiveResources::default()
                })?;
                let stream = self.directory.handle.stream().map_err(io_failure)?;
                self.stream = Some(PaidStream {
                    stream,
                    _payment: payment,
                    evidence: None,
                });
            }
            if refill {
                let stream = self
                    .stream
                    .as_mut()
                    .ok_or_else(|| fail(BrowserErrorCode::Protocol))?;
                cost.source_bytes = stream.stream.refill().map_err(io_failure)? as u64;
                cost.read_ahead = cost.source_bytes;
            }
            self.directory.validate()?;
            self.check()
        })();
        self.cost.logical_requests += cost.logical_requests;
        self.cost.physical_attempts += cost.physical_attempts;
        self.cost.source_bytes += cost.source_bytes;
        self.cost.read_ahead += cost.read_ahead;
        let completed_at = (self.clock)();
        match self.authority.complete_request(
            ticket,
            RequestOutcome {
                completed_at,
                result: result.clone(),
                cost,
            },
        ) {
            CompletionDecision::Observed(observed) => {
                result?;
                let mut evidence = self.evidence(ObservationInterval {
                    start,
                    end: completed_at,
                });
                evidence.native_sequence = observed.evidence.native_sequence;
                let stream = self
                    .stream
                    .as_mut()
                    .ok_or_else(|| fail(BrowserErrorCode::Protocol))?;
                if refill {
                    stream.evidence = Some(evidence.clone());
                }
                // Revalidating the parent does not re-observe buffered children.
                // The original interval/sequence survives batches and Slices.
                Ok(stream.evidence.clone().unwrap_or(evidence))
            }
            CompletionDecision::Refused(refused) => Err(refused.failure),
            CompletionDecision::InvalidTicket(_) => Err(fail(BrowserErrorCode::Protocol)),
        }
    }

    fn step(&mut self, demand: BatchDemand) -> DriverStep {
        if self.terminal {
            return DriverStep::Failed(fail(BrowserErrorCode::Protocol));
        }
        let step = match self.try_step(demand) {
            Ok(step) => step,
            Err(error) if error.code == BrowserErrorCode::Cancelled => DriverStep::Stopped,
            Err(error) => DriverStep::Failed(error),
        };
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

    fn try_step(&mut self, demand: BatchDemand) -> Result<DriverStep, BrowserFailure> {
        self.check()?;
        if self.probes.is_some() {
            return self.probe_step();
        }
        if demand.entries == 0 || self.batches >= self.slice.limits.batches {
            return Err(limit(BrowserLimitReason::Entries));
        }
        if (self.clock)() >= demand.backpressure_deadline {
            return Err(limit(BrowserLimitReason::Backpressure));
        }
        let available = self.slice.limits.entries.saturating_sub(self.cost.entries) as usize;
        let row_bytes = std::mem::size_of::<NativeEntry>() + MAX_LOCAL_NAME_BYTES;
        let bytes = demand
            .retained_bytes
            .min(self.slice.limits.retained_bytes as usize);
        let count = demand
            .entries
            .min(available)
            .min(bytes.saturating_sub(512) / row_bytes)
            .min(self.limits.scan_entries.saturating_sub(self.scanned));
        let payment = self.budget.reserve(LiveResources {
            bytes: (512 + count * row_bytes) as u64,
            ..LiveResources::default()
        })?;
        let needs_refill = self
            .stream
            .as_ref()
            .is_none_or(|s| !s.stream.buffered() && !s.stream.ended());
        let evidence = self.request(needs_refill)?;
        if self.stream.as_ref().is_some_and(|s| s.stream.ended()) {
            let end = EnumerationEndEvidence {
                pass: self.slice.pass,
                directory_epoch: self.slice.directory.directory_epoch,
                capability_epoch: self.slice.capability_epoch,
                scope: self.slice.scope.clone(),
                interval: ObservationInterval {
                    start: self.started,
                    end: evidence.interval.end,
                },
                signal: CompletionSignal::DirectoryStreamEnd,
                legal_protocol_end: true,
                all_dispatched_results_processed: true,
                binding_and_query_still_applicable: true,
                consistency: PageConsistency::TraversalObservation,
                basis: CompletenessBasis::Unknown,
                omissions: OmissionCounts::default(),
            };
            self.end = Some(end.clone());
            return Ok(DriverStep::End(end));
        }
        if count == 0 {
            return Err(limit(if bytes < 512 + row_bytes {
                BrowserLimitReason::Bytes
            } else {
                BrowserLimitReason::Entries
            }));
        }
        let mut entries = Vec::with_capacity(count);
        self.cost.decoded_bytes += (entries.capacity() * std::mem::size_of::<NativeEntry>()) as u64;
        let stream = self
            .stream
            .as_mut()
            .ok_or_else(|| fail(BrowserErrorCode::Protocol))?;
        while entries.len() < count {
            let Some(entry) = stream.stream.pop().map_err(io_failure)? else {
                break;
            };
            self.scanned += 1;
            self.cost.entries += 1;
            self.cost.decoded_bytes += entry.name.capacity() as u64;
            self.stop.check()?;
            if entry.name.len() > self.limits.locator.raw_name_bytes {
                return Err(limit(BrowserLimitReason::UnrepresentableEntries));
            }
            entries.push(native_entry(entry)?);
        }
        self.batches += 1;
        Ok(DriverStep::Batch(NativeBatch {
            entries,
            scope: NativeScope::Directory,
            evidence,
            basis: CompletenessBasis::Unknown,
            omissions: OmissionCounts::default(),
            directory: DirectoryObservation::Unchanged,
            ownership: Box::new(payment),
        }))
    }

    fn probe_step(&mut self) -> Result<DriverStep, BrowserFailure> {
        if self.probe_evidence.is_none() {
            let count = self
                .probes
                .as_ref()
                .ok_or_else(|| fail(BrowserErrorCode::Protocol))?
                .probes()
                .len();
            self.findings = vec![ProbeFinding::Indeterminate { failure: None }; count];
            let start = (self.clock)();
            let mut complete = false;
            let mut last = None;
            while self.scanned < self.limits.probe_entries
                && self.cost.entries < self.slice.limits.entries
            {
                match self.request(true) {
                    Ok(evidence) => last = Some(evidence),
                    Err(error) => {
                        if matches!(
                            error.code,
                            BrowserErrorCode::Cancelled
                                | BrowserErrorCode::ContinuationInvalid
                                | BrowserErrorCode::NotFound
                                | BrowserErrorCode::PermissionDenied
                        ) {
                            return Err(error);
                        }
                        for finding in &mut self.findings {
                            *finding = ProbeFinding::Indeterminate {
                                failure: Some(error.clone()),
                            };
                        }
                        break;
                    }
                }
                let stream = self
                    .stream
                    .as_mut()
                    .ok_or_else(|| fail(BrowserErrorCode::Protocol))?;
                if stream.stream.ended() {
                    complete = true;
                    break;
                }
                while self.scanned < self.limits.probe_entries
                    && self.cost.entries < self.slice.limits.entries
                {
                    let Some(entry) = stream.stream.pop().map_err(io_failure)? else {
                        break;
                    };
                    self.scanned += 1;
                    self.cost.entries += 1;
                    self.cost.decoded_bytes +=
                        (std::mem::size_of::<NativeEntry>() + entry.name.capacity()) as u64;
                    self.stop.check()?;
                    let native = native_entry(entry)?;
                    for (index, probe) in self
                        .probes
                        .as_ref()
                        .ok_or_else(|| fail(BrowserErrorCode::Protocol))?
                        .probes()
                        .iter()
                        .enumerate()
                    {
                        if probe.key.name == native.key.name {
                            self.cost.decoded_bytes += (std::mem::size_of::<NativeEntry>()
                                + 2 * native.key.name.bytes().len())
                                as u64;
                            self.findings[index] = ProbeFinding::PresentAt {
                                actual_name: Some(native.key.name.clone()),
                                entry: native.clone(),
                            };
                        }
                    }
                }
            }
            // Exact raw spelling, never lstat(old spelling). A truncated scan
            // cannot mint absence, even when a different spelling was found.
            if complete {
                for finding in &mut self.findings {
                    if matches!(finding, ProbeFinding::Indeterminate { .. }) {
                        *finding = ProbeFinding::AbsentInAuthorizedViewAt;
                    }
                }
            }
            let mut evidence = last.ok_or_else(|| limit(BrowserLimitReason::Entries))?;
            evidence.interval.start = start;
            self.probe_evidence = Some(evidence);
        }
        let probes = self
            .probes
            .as_ref()
            .ok_or_else(|| fail(BrowserErrorCode::Protocol))?
            .probes();
        if self.probe_index == probes.len() {
            return Ok(DriverStep::ProbesFinished {
                completed: probes.len(),
            });
        }
        let probe = probes[self.probe_index].clone();
        let finding = std::mem::replace(
            &mut self.findings[self.probe_index],
            ProbeFinding::Indeterminate { failure: None },
        );
        self.probe_index += 1;
        let mut evidence = self
            .probe_evidence
            .clone()
            .ok_or_else(|| fail(BrowserErrorCode::Protocol))?;
        evidence.entry_generation = Some(probe.expected_observation);
        Ok(DriverStep::Probe(NameBindingProbeResult {
            probe,
            evidence,
            finding,
        }))
    }

    fn finish(mut self, reason: FinishReason) -> Finished {
        let transfer = matches!(
            reason,
            FinishReason::Partial {
                restart_required: false,
                ..
            }
        ) && self.probes.is_none()
            && self.stop.check().is_ok()
            && !self.directory.invalid.load(Ordering::Acquire)
            && self.scanned < self.limits.scan_entries
            && self.end.is_none();
        let continuation = if transfer {
            self.stream.take().map(|stream| LocalContinuation {
                stream,
                directory: Arc::clone(&self.directory),
                query: self.slice.query.clone(),
                pass: self.slice.pass,
                scanned: self.scanned,
                started: self.started,
            })
        } else {
            None
        };
        if self.stream.is_some() {
            let ticket = self
                .authority
                .admit_cleanup(self.slice.id, CleanupAction::CloseOwnedHandle);
            drop(self.stream.take());
            if let Ok(ticket) = ticket {
                let cost = WorkCost {
                    cleanup_calls: 1,
                    ..WorkCost::default()
                };
                let _ = self.authority.complete_cleanup(ticket, cost);
                self.cost.cleanup_calls += 1;
            }
        }
        let mut live = continuation
            .as_ref()
            .map_or_else(LiveResources::default, |c| {
                c.stream._payment.live_resources()
            });
        let retain_probes = self.probes.is_some() && self.probe_index > 0;
        if retain_probes {
            live.bytes += self.reservations.live_resources().bytes;
        }
        let facts = SettlementFacts {
            enumeration: self.end,
            projection: ProjectionSettlement::Pending,
            resources: if continuation.is_some() || retain_probes {
                ResourceSettlement::TransferredToObservation
            } else {
                ResourceSettlement::Released
            },
            live,
            cost: self.cost,
        };
        Finished {
            operation: self.slice.id,
            facts,
            continuation,
            reservations: self.reservations,
            retain_probes,
        }
    }
}

struct ProbeOwners {
    result: Box<dyn RetainedOwnership>,
    authority: Option<Box<dyn RetainedOwnership>>,
}
impl RetainedOwnership for ProbeOwners {
    fn live_resources(&self) -> LiveResources {
        let mut live = self.result.live_resources();
        if let Some(owner) = &self.authority {
            let other = owner.live_resources();
            live.bytes = live.bytes.saturating_add(other.bytes);
            live.file_descriptors = live.file_descriptors.saturating_add(other.file_descriptors);
            live.tasks = live.tasks.saturating_add(other.tasks);
            live.sockets = live.sockets.saturating_add(other.sockets);
            live.permits = live.permits.saturating_add(other.permits);
        }
        live
    }
}

fn native_entry(entry: LocalEntry) -> Result<NativeEntry, BrowserFailure> {
    Ok(NativeEntry {
        key: RawKey {
            name: RawName::new(entry.name, MAX_LOCAL_NAME_BYTES).map_err(fail)?,
            comparator: BrowserComparator::NoGlobalOrder,
            facet: BrowserFacet::Name,
        },
        kind: match entry.kind {
            Some(1) => BrowserEntryKind::File,
            Some(2) => BrowserEntryKind::Directory,
            Some(5) => BrowserEntryKind::Symlink,
            Some(_) => BrowserEntryKind::Unsupported,
            None => BrowserEntryKind::Unknown,
        },
        identity: entry.identity.map(identity),
        size: entry.size,
        modified: entry
            .modified
            .map(|(unix_seconds, nanoseconds)| BrowserModifiedTime {
                unix_seconds,
                nanoseconds,
                precision: BrowserTimePrecision::Nanoseconds,
            }),
        etag: None,
    })
}
