//! One frozen directory operation routed by the Root Driver. The request's
//! locator selects getFileInfo/listing; its expected fileId must be verifiable
//! before enumeration. Other directories keep separate scheduling state.
use super::*;

type Cursor<R> = <<<R as Runtime>::Nn as NameNode>::Listing as Listing>::Cursor;
type Directory<R> = <<R as Runtime>::Nn as NameNode>::Directory;

#[derive(Clone, Copy)]
struct RecoveryEpochs {
    binding: Option<u64>,
    permission: Option<u64>,
}

struct Dispatch {
    ticket: DispatchTicket,
    attempt: Attempt,
    before: WorkCost,
    recovery: RecoveryEpochs,
}

pub(crate) struct HdfsOperation<R: Runtime> {
    idle_deadline: Option<Tick>,
    runtime: Arc<R>,
    binding: Arc<BindingBudget>,
    binding_recovery: Option<u64>,
    state: Arc<Mutex<DirectoryState>>,
    slice: OperationSlice,
    nn: R::Nn,
    account: Arc<R::Account>,
    reservations: Box<dyn RetainedOwnership>,
    stop: HdfsStop,
    authority: Arc<dyn OperationAuthority>,
    input: Option<ListInput<Directory<R>, Cursor<R>>>,
    listing: Option<<R::Nn as NameNode>::Listing>,
    offset: usize,
    batches: u64,
    entries: u64,
    // Fixed backing paid with the operation, independent of each public page.
    previous: [u8; 255],
    previous_len: usize,
    evidence: Option<ObservationEvidence>,
    recovery: Option<RecoveryEpochs>,
    first_observation: Option<Tick>,
    end: Option<EnumerationEndEvidence>,
    terminal: Option<BrowserFailure>,
    opened: bool,
    server_end: bool,
    server_remaining: u32,
    last_batch_entries: u32,
    payment: Box<dyn RetainedOwnership>,
}

impl<R: Runtime> HdfsOperation<R> {
    pub(super) fn new(
        driver: &HdfsDriver<R>,
        prepared: PreparedOperation<HdfsGrant<R>>,
        stop: HdfsStop,
        authority: Arc<dyn OperationAuthority>,
        payment: Box<dyn RetainedOwnership>,
    ) -> Self {
        Self {
            runtime: Arc::clone(&driver.runtime),
            idle_deadline: None,
            binding: Arc::clone(&driver.binding),
            binding_recovery: prepared.grant.recovery_epoch,
            state: prepared.grant.directory_state,

            slice: prepared.slice,
            nn: prepared.grant.nn,
            account: prepared.grant.account,
            reservations: prepared.reservations,
            stop,
            authority,
            input: None,
            listing: None,
            offset: 0,
            batches: 0,
            entries: 0,
            previous: [0; 255],
            previous_len: 0,
            evidence: None,
            recovery: None,
            first_observation: None,
            end: None,
            terminal: None,
            opened: false,
            server_end: false,
            server_remaining: 0,
            last_batch_entries: 0,
            payment,
        }
    }

    fn checkpoint(&self) -> Result<(), BrowserFailure> {
        if self.stop.is_stopped() {
            return Err(failure(BrowserErrorCode::Cancelled));
        }
        let now = self.runtime.now();
        // Attribute a late observation to the earlier frozen deadline. A
        // Generation that expired first must not become a directory wall limit
        // merely because completion arrived after BOTH deadlines.
        if self
            .slice
            .generation
            .and_then(|g| g.expires)
            .is_none_or(|expiry| expiry <= self.slice.deadline && now >= expiry)
        {
            return Err(BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code: BrowserErrorCode::Expired,
                limiting_axis: Some(BrowserLimitReason::Authorization),
            });
        }
        if now >= self.slice.deadline {
            return Err(BrowserFailure {
                qualification_reason: None,
                omissions: Default::default(),
                code: BrowserErrorCode::OperationExpired,
                limiting_axis: Some(BrowserLimitReason::Deadline),
            });
        }
        Ok(())
    }

    fn dispatch(&self) -> Result<Dispatch, BrowserFailure> {
        self.checkpoint()?;
        let recovery = RecoveryEpochs {
            // Only a new credential acquisition after the last Binding failure
            // can establish recovery. An old Generation's NN success says
            // nothing about a newer KDC outage.
            binding: self.binding_recovery,
            permission: self
                .state
                .lock()
                .map_err(|_| failure(BrowserErrorCode::Protocol))?
                .permission_epoch,
        };
        let cost = self.account.cost();
        if cost.physical_attempts >= self.slice.limits.physical_attempts
            || cost.logical_requests >= self.slice.limits.logical_requests
        {
            return Err(limited(BrowserLimitReason::Requests));
        }
        if cost.source_bytes >= self.slice.limits.source_bytes {
            return Err(limited(BrowserLimitReason::Bytes));
        }
        let deadline = CompletionRule::HdfsGenerationClamped.attempt_deadline(
            add(self.runtime.now(), HDFS_DISCOVERY_CEILINGS.attempt)?,
            self.slice.deadline,
            self.slice
                .generation
                .and_then(|generation| generation.expires),
        );
        let ticket = self.authority.admit_request(
            &self.slice,
            RequestIntent {
                action: AccessAction::Enumerate,
                scope: NativeScope::Directory,
                attempt: 1,
                requested_deadline: deadline,
                reserved_input_bytes: HDFS_DISCOVERY_CEILINGS.frame_bytes as u64,
            },
        )?;
        // Even a faulty authority cannot make the transport exceed the locally
        // frozen deadline. Completion still consumes that authority's ticket.
        let attempt = Attempt {
            deadline: deadline.min(ticket.deadline),
            remaining_socket_bytes: self.slice.limits.source_bytes - cost.source_bytes,
            remaining_attempts: self.slice.limits.physical_attempts - cost.physical_attempts,
        };
        self.account.record(WorkCost {
            logical_requests: 1,
            physical_attempts: 1,
            ..WorkCost::default()
        });
        Ok(Dispatch {
            ticket,
            attempt,
            before: cost,
            recovery,
        })
    }

    fn nn_error(&self, error: NnError) -> BrowserFailure {
        if error == NnError::Leaf(prisena_hdfs_nn::Failure::Limit) {
            // Classify only bounds that the original ledger actually reached.
            // Smaller internal frame/quote bounds still need a
            // typed leaf reason; their generic Limit is not reachability proof.
            let cost = self.account.cost();
            if cost.entries > self.slice.limits.entries || self.exceeds_visible_entries() {
                return limited(BrowserLimitReason::Entries);
            }
            if cost.source_bytes >= self.slice.limits.source_bytes {
                return limited(BrowserLimitReason::Bytes);
            }
            if cost.logical_requests >= self.slice.limits.logical_requests
                || cost.physical_attempts >= self.slice.limits.physical_attempts
                || self.batches >= self.slice.limits.batches
            {
                return limited(BrowserLimitReason::Requests);
            }
        }
        error.browser()
    }

    /// Whether the next batch can no longer fit the visible-entry ceiling.
    /// The NameNode returns min(remaining, dfs.ls.limit) per batch, and a
    /// non-final batch is exactly that limit, so the next one is the smaller of
    /// the reported remainder and the last batch. Comparing the whole
    /// remainder instead would stop a large directory after its first batch.
    fn exceeds_visible_entries(&self) -> bool {
        let next = self.server_remaining.min(self.last_batch_entries);
        self.entries
            .checked_add(u64::from(next))
            .is_none_or(|total| total > self.slice.limits.entries)
    }

    fn completed(
        &mut self,
        dispatch: Dispatch,
        result: Result<(), BrowserFailure>,
    ) -> Result<ObservationEvidence, BrowserFailure> {
        let Dispatch {
            ticket,
            attempt,
            before,
            recovery,
        } = dispatch;
        let now = self.runtime.now();
        let source_failed = result.is_err();
        if let Err(error) = &result {
            self.binding.failed(error, now);
            if error.code == BrowserErrorCode::PermissionDenied
                && let Ok(mut state) = self.state.lock()
            {
                state.permission_epoch = state
                    .permission_epoch
                    .and_then(|epoch| epoch.checked_add(1));
                state.permission = Some(PermissionPause {
                    failure: error.clone(),
                    recheck_after: self.binding.permission_retry_after(now),
                });
            }
        }
        let gate = self.checkpoint().and_then(|()| {
            if now >= attempt.deadline {
                Err(failure(BrowserErrorCode::EndpointUnavailable))
            } else if self.account.cost().source_bytes > self.slice.limits.source_bytes {
                Err(limited(BrowserLimitReason::Bytes))
            } else {
                result
            }
        });
        if now >= attempt.deadline || self.stop.is_stopped() {
            self.account.record(WorkCost {
                late_bytes: self
                    .account
                    .cost()
                    .source_bytes
                    .saturating_sub(before.source_bytes),
                ..WorkCost::default()
            });
        }
        let decision = self.authority.complete_request(
            ticket,
            RequestOutcome {
                completed_at: now,
                result: gate.clone(),
                cost: difference(self.account.cost(), before),
            },
        );
        if !source_failed && let Err(error) = &gate {
            self.binding.failed(error, now);
        }
        // A local refusal wins even if a test/future authority admits the ticket.
        gate?;
        match decision {
            CompletionDecision::Observed(observed) => {
                self.first_observation
                    .get_or_insert(observed.evidence.interval.start);
                self.evidence = Some(observed.evidence.clone());
                self.recovery = Some(recovery);
                Ok(observed.evidence)
            }
            CompletionDecision::Refused(refused) => {
                self.binding.failed(&refused.failure, now);
                Err(refused.failure)
            }
            CompletionDecision::InvalidTicket(_) => Err(failure(BrowserErrorCode::Protocol)),
        }
    }

    fn failed(&mut self, error: BrowserFailure) -> DriverStep {
        if let Ok(mut state) = self.state.lock()
            && matches!(
                error.code,
                BrowserErrorCode::Limit | BrowserErrorCode::OperationExpired
            )
            && error
                .limiting_axis
                .is_some_and(|axis| reachability_axis(axis, self.server_remaining > 0))
        {
            state.limited = Some(error.clone());
        }
        self.terminal = Some(error.clone());
        if error.code == BrowserErrorCode::Cancelled {
            DriverStep::Stopped
        } else {
            DriverStep::Failed(error)
        }
    }

    fn directory_observation(
        &mut self,
        observation: DirectoryObservation,
        evidence: ObservationEvidence,
        error: BrowserFailure,
    ) -> DriverStep {
        let ownership = match self
            .account
            .reserve_projection(std::mem::size_of::<NativeBatch>())
        {
            Ok(owner) => owner,
            Err(error) => return self.failed(projection_failure(error)),
        };
        self.terminal = Some(error);
        DriverStep::Batch(NativeBatch {
            entries: Vec::new(),
            scope: NativeScope::Directory,
            evidence,
            basis: CompletenessBasis::Unknown,
            omissions: OmissionCounts::default(),
            directory: observation,
            ownership,
        })
    }

    fn end_evidence(&self, legal: bool) -> EnumerationEndEvidence {
        EnumerationEndEvidence {
            pass: self.slice.pass,
            directory_epoch: self.slice.directory.directory_epoch,
            capability_epoch: self.slice.capability_epoch,
            scope: NativeScope::Directory,
            interval: ObservationInterval {
                start: self.first_observation.unwrap_or(self.runtime.now()),
                end: self.runtime.now(),
            },
            signal: CompletionSignal::RemainingEntriesZero,
            legal_protocol_end: legal,
            all_dispatched_results_processed: true,
            binding_and_query_still_applicable: legal,
            consistency: PageConsistency::Unknown,
            basis: CompletenessBasis::ServerReported,
            omissions: OmissionCounts::default(),
        }
    }

    fn project_page(&mut self, demand: BatchDemand) -> Result<NativeBatch, BrowserFailure> {
        self.checkpoint()?;
        let listing = self
            .listing
            .as_ref()
            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
        let available = listing
            .entries()
            .get(self.offset..)
            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
        let count = available
            .len()
            .min(demand.entries)
            .min(HDFS_DISCOVERY_CEILINGS.public_page_rows);
        if count == 0 && !available.is_empty() {
            return Err(limited(BrowserLimitReason::Backpressure));
        }
        let entries = &available[..count];
        // Both range boundaries are owned copies in NativeBatch, not aliases
        // of the operation marker. Include them before any key allocation.
        let through_bytes = entries
            .last()
            .map_or(self.previous_len, |entry| entry.name.len());
        let bytes = entries.iter().try_fold(
            std::mem::size_of::<NativeBatch>()
                + count * std::mem::size_of::<NativeEntry>()
                + self.previous_len
                + through_bytes,
            |quote, entry| {
                quote
                    .checked_add(entry.name.len())
                    .ok_or_else(|| limited(BrowserLimitReason::ResourceCapacity))
            },
        )?;
        if bytes > demand.retained_bytes || bytes as u64 > self.slice.limits.retained_bytes {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        let payment = self
            .account
            .reserve_projection(bytes)
            .map_err(projection_failure)?;
        let mut projected = Vec::new();
        projected
            .try_reserve_exact(count)
            .map_err(|_| limited(BrowserLimitReason::ResourceCapacity))?;
        let after = self.previous_key()?;
        for entry in entries {
            let entry = listing::project(entry)?;
            if self.previous_len > 0
                && !BrowserComparator::JavaSignedBytes
                    .strictly_after(&self.previous[..self.previous_len], entry.key.name.bytes())
            {
                return Err(failure(BrowserErrorCode::Protocol));
            }
            self.previous_len = entry.key.name.bytes().len();
            self.previous[..self.previous_len].copy_from_slice(entry.key.name.bytes());
            projected.push(entry);
        }
        let evidence = self
            .evidence
            .clone()
            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
        self.offset += count;
        let listing = self
            .listing
            .as_mut()
            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
        if self.offset == listing.entries().len() {
            self.offset = 0;
            if !listing.next_page() {
                let remaining = listing.remaining();
                self.input = listing.take_server_cursor().map(ListInput::Continue);
                if (remaining == 0) != self.input.is_none() {
                    return Err(failure(BrowserErrorCode::Protocol));
                }
                self.server_end = remaining == 0;
                self.listing = None;
            }
        }
        Ok(NativeBatch {
            entries: projected,
            scope: NativeScope::KeyRange {
                after,
                through: self.previous_key()?,
            },
            evidence,
            basis: CompletenessBasis::ServerReported,
            omissions: OmissionCounts::default(),
            directory: DirectoryObservation::Unchanged,
            ownership: payment,
        })
    }

    fn previous_key(&self) -> Result<Option<RawKey>, BrowserFailure> {
        if self.previous_len == 0 {
            return Ok(None);
        }
        Ok(Some(RawKey {
            name: RawName::new(self.previous[..self.previous_len].to_vec(), 255)
                .map_err(failure)?,
            comparator: BrowserComparator::JavaSignedBytes,
            facet: BrowserFacet::Name,
        }))
    }
}

fn projection_failure(error: BrowserFailure) -> BrowserFailure {
    if error.code == BrowserErrorCode::Limit {
        limited(BrowserLimitReason::ResourceCapacity)
    } else {
        error
    }
}

fn special(error: NnError, directory_check: bool) -> Option<DirectoryObservation> {
    use prisena_hdfs_nn::Failure as N;
    match error {
        NnError::Leaf(N::NotFound) => Some(DirectoryObservation::AbsentInAuthorizedView),
        NnError::Leaf(N::NotDirectory) if directory_check => {
            Some(DirectoryObservation::ReplacedByNonDirectory)
        }
        // Empty-name file and UnresolvedPath are indistinguishable in the
        // current leaf. Never invent a child or upgrade refusal to replacement.
        NnError::Leaf(N::UnsupportedPath) => Some(DirectoryObservation::RefusedPath),
        _ => None,
    }
}

impl<R: Runtime> NamespaceOperation for HdfsOperation<R> {
    type Continuation = std::convert::Infallible;
    type Stop = HdfsStop;
    fn stop_handle(&self) -> HdfsStop {
        self.stop.clone()
    }

    async fn next(&mut self, demand: BatchDemand) -> DriverStep {
        if self
            .idle_deadline
            .take()
            .is_some_and(|deadline| self.authority.clock().now() > deadline)
        {
            return DriverStep::Failed(crate::workspace_browser::policy::limited(
                BrowserLimitReason::Backpressure,
            ));
        }
        let step = async {
            if let Some(error) = self.terminal.clone() {
                return self.failed(error);
            }
            if let Err(error) = self.checkpoint() {
                return self.failed(error);
            }
            if demand.entries == 0 {
                return self.failed(limited(BrowserLimitReason::Backpressure));
            }
            if !self.opened {
                let path = match std::str::from_utf8(&self.slice.directory.locator)
                    .ok()
                    .and_then(|path| HdfsAbsolutePath::new(path).ok())
                {
                    Some(path) => path,
                    None => return self.failed(failure(BrowserErrorCode::UnsupportedPath)),
                };
                let dispatch = match self.dispatch() {
                    Ok(v) => v,
                    Err(e) => return self.failed(e),
                };
                let result = self
                    .nn
                    .open_directory(&path, dispatch.attempt, &self.stop)
                    .await;
                let observation = result
                    .as_ref()
                    .err()
                    .copied()
                    .and_then(|error| special(error, true));
                let outcome = result
                    .as_ref()
                    .map(|_| ())
                    .map_err(|error| self.nn_error(*error));
                let evidence = match self.completed(
                    dispatch,
                    if observation.is_some() {
                        Ok(())
                    } else {
                        outcome
                    },
                ) {
                    Ok(v) => v,
                    Err(e) => return self.failed(e),
                };
                match result {
                    Ok(opened) => {
                        let observation = self.slice.directory.observe_identity(
                            opened
                                .file_id
                                .map(|file_id| NativeObjectIdentity::Hdfs { file_id }),
                        );
                        if !observation.admits(&self.slice.directory) {
                            return self.directory_observation(
                                observation,
                                evidence,
                                failure(BrowserErrorCode::ContinuationInvalid),
                            );
                        }
                        self.input = Some(ListInput::First(opened.directory));
                        self.opened = true;
                    }
                    Err(error) => {
                        return self.directory_observation(
                            observation.unwrap_or(DirectoryObservation::RefusedPath),
                            evidence,
                            error.browser(),
                        );
                    }
                }
            }
            if self.listing.is_none() && !self.server_end {
                if self.batches >= self.slice.limits.batches {
                    return self.failed(limited(BrowserLimitReason::Requests));
                }
                // Remaining is a server-reported reachability bound, not absence
                // evidence. Do not dispatch a continuation whose batch cannot fit
                // the visible-entry allowance.
                if self.entries >= self.slice.limits.entries || self.exceeds_visible_entries() {
                    return self.failed(limited(BrowserLimitReason::Entries));
                }
                let Some(input) = self.input.take() else {
                    return self.failed(failure(BrowserErrorCode::Protocol));
                };
                let dispatch = match self.dispatch() {
                    Ok(v) => v,
                    Err(e) => return self.failed(e),
                };
                self.batches += 1;
                let result = self.nn.list(input, dispatch.attempt, &self.stop).await;
                let observation = result
                    .as_ref()
                    .err()
                    .copied()
                    .and_then(|error| special(error, false));
                let outcome = result
                    .as_ref()
                    .map(|_| ())
                    .map_err(|error| self.nn_error(*error));
                let evidence = match self.completed(
                    dispatch,
                    if observation.is_some() {
                        Ok(())
                    } else {
                        outcome
                    },
                ) {
                    Ok(v) => v,
                    Err(e) => return self.failed(e),
                };
                match result {
                    Ok(listing) => {
                        if listing.total_entries() > HDFS_DISCOVERY_CEILINGS.statuses_per_batch
                            || listing.entries().len() > HDFS_DISCOVERY_CEILINGS.public_page_rows
                        {
                            return self.failed(limited(BrowserLimitReason::ProtocolInput));
                        }
                        if listing.total_entries() == 0 && listing.remaining() != 0 {
                            return self.failed(failure(BrowserErrorCode::Protocol));
                        }
                        let Some(total) = self
                            .entries
                            .checked_add(listing.total_entries() as u64)
                            .filter(|total| *total <= self.slice.limits.entries)
                        else {
                            return self.failed(limited(BrowserLimitReason::Entries));
                        };
                        self.entries = total;
                        self.server_remaining = listing.remaining();
                        self.last_batch_entries =
                            u32::try_from(listing.total_entries()).unwrap_or(u32::MAX);
                        self.listing = Some(listing);
                    }
                    Err(error) => {
                        return self.directory_observation(
                            observation.unwrap_or(DirectoryObservation::RefusedPath),
                            evidence,
                            error.browser(),
                        );
                    }
                }
            }
            if self.listing.is_some() {
                return match self.project_page(demand) {
                    Ok(batch) => DriverStep::Batch(batch),
                    Err(error) => self.failed(error),
                };
            }
            let end = self.end_evidence(true);
            self.end = Some(end.clone());
            DriverStep::End(end)
        }
        .await;
        if matches!(&step, DriverStep::Batch(_)) {
            self.idle_deadline = Some(crate::workspace_browser::policy::after(
                self.authority.clock().now(),
                demand.backpressure_budget,
            ));
        }
        step
    }

    async fn finish(self, reason: FinishReason) -> DriverSettlement<Self::Continuation> {
        if let FinishReason::Partial { reason, .. } = reason
            && reachability_axis(reason, self.server_remaining > 0)
            && let Ok(mut state) = self.state.lock()
        {
            state.limited = Some(limited(reason));
        }
        let legal =
            matches!(reason, FinishReason::End) && self.end.is_some() && self.terminal.is_none();
        if legal {
            if let Ok(mut state) = self.state.lock() {
                state.limited = None;
                if self.recovery.is_some_and(|epoch| {
                    epoch.permission.is_some() && epoch.permission == state.permission_epoch
                }) {
                    state.permission = None;
                }
            }
            if let Some(recovery) = self.recovery {
                self.binding.succeeded(recovery.binding);
            }
        }
        let mut enumeration = self.end_evidence(legal);
        drop(self.listing);
        drop(self.input);
        let mut retained = None;
        if let Some(owner) = self.nn.close() {
            match self
                .authority
                .admit_cleanup(self.slice.id, CleanupAction::JoinOwnedTask)
            {
                Ok(ticket) => {
                    let allowance = CleanupAllowance {
                        calls: ticket.allowance.calls.min(self.slice.cleanup.calls),
                        bytes: ticket.allowance.bytes.min(self.slice.cleanup.bytes),
                        tasks: ticket.allowance.tasks.min(self.slice.cleanup.tasks),
                        deadline: ticket
                            .allowance
                            .deadline
                            .min(self.slice.cleanup.deadline)
                            .min(
                                add(self.runtime.now(), HDFS_DISCOVERY_CEILINGS.cleanup_grace)
                                    .unwrap_or(Tick(u64::MAX)),
                            ),
                    };
                    let retired = if allowance.tasks > 0 && self.runtime.now() < allowance.deadline
                    {
                        owner.retire(allowance).await
                    } else {
                        Retirement {
                            cost: WorkCost::default(),
                            waited_tasks: 0,
                            remaining: Some(Box::new(owner)),
                        }
                    };
                    self.account.record(retired.cost);
                    let exceeded = retired.cost.cleanup_calls > allowance.calls
                        || retired.cost.cleanup_bytes > allowance.bytes
                        || retired.waited_tasks > allowance.tasks;
                    if self
                        .authority
                        .complete_cleanup(ticket, retired.cost)
                        .is_err()
                        || exceeded
                    {
                        enumeration.legal_protocol_end = false;
                    }
                    retained = retired.remaining;
                }
                Err(_) => retained = Some(Box::new(owner) as Box<dyn RetainedOwnership>),
            }
        }
        drop(self.payment);
        let remaining: Option<Box<dyn RetainedOwnership>> = if let Some(owner) = retained {
            Some(Box::new(Owners(vec![owner, self.reservations])))
        } else {
            drop(self.reservations);
            None
        };
        let live = self.account.live_resources();
        let resources = if remaining.is_some() {
            ResourceSettlement::Quarantined
        } else if live == LiveResources::default() {
            ResourceSettlement::Released
        } else {
            ResourceSettlement::TransferredToObservation
        };
        let mut settlement = Settlement {
            operation: self.slice.id,
            facts: SettlementFacts {
                omissions: Default::default(),
                capability: None,
                enumeration: Some(enumeration),
                projection: ProjectionSettlement::Pending,
                resources,
                live,
                cost: self.account.cost(),
            },
            remaining: None,
        };
        // Keep monitor/payment obligations while projected values still live.
        let driver_remaining = remaining.or_else(|| {
            (live != LiveResources::default())
                .then(|| Box::new(AccountOwner(self.account)) as Box<dyn RetainedOwnership>)
        });
        settlement.remaining = driver_remaining;
        if settlement.remaining.is_some()
            && settlement.facts.resources == ResourceSettlement::Released
        {
            settlement.facts.resources = ResourceSettlement::Draining;
        }
        DriverSettlement {
            settlement,
            continuation: None,
        }
    }
}

struct AccountOwner<A>(Arc<A>);
impl<A: DiscoveryAccount> RetainedOwnership for AccountOwner<A> {
    fn live_resources(&self) -> LiveResources {
        self.0.live_resources()
    }
}

fn difference(after: WorkCost, before: WorkCost) -> WorkCost {
    WorkCost {
        authentications: after.authentications.saturating_sub(before.authentications),
        logical_requests: after
            .logical_requests
            .saturating_sub(before.logical_requests),
        physical_attempts: after
            .physical_attempts
            .saturating_sub(before.physical_attempts),
        retries: after.retries.saturating_sub(before.retries),
        read_ahead: after.read_ahead.saturating_sub(before.read_ahead),
        source_bytes: after.source_bytes.saturating_sub(before.source_bytes),
        late_bytes: after.late_bytes.saturating_sub(before.late_bytes),
        decoded_bytes: after.decoded_bytes.saturating_sub(before.decoded_bytes),
        entries: after.entries.saturating_sub(before.entries),
        cleanup_calls: after.cleanup_calls.saturating_sub(before.cleanup_calls),
        cleanup_bytes: after.cleanup_bytes.saturating_sub(before.cleanup_bytes),
    }
}
