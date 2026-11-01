//! Three-phase dispatch authority; all locks are short and contain no I/O.
use super::contract::*;
use super::evidence::scope_contains;
use super::policy::{failure, limited, next_id};
use super::scheduler::{Account, Scheduler};
use super::wire::*;
use std::sync::{Arc, Mutex};

/// Native-only provenance: the wire Requests axis deliberately covers more
/// than the shared source-request window. Never infer a rate refusal from it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RequestLimit {
    Slice,
    SharedRate,
    Authentication,
}

struct Operation {
    slice: OperationSlice,
    account: Account,
    class: BrowserInterest,
    state: OperationState,
    fence: Option<BrowserErrorCode>,
    dispatched: u64,
    logical: u64,
    reserved_input: u64,
    cleanup_calls: u64,
    cleanup_bytes: u64,
    cleanup_tasks: u32,
    settled: bool,
    request_limit: Option<RequestLimit>,
    cost: WorkCost,
}
struct AccessRecord {
    registered: RegisteredTicket<DispatchTicket>,
    reserved: u64,
}
struct State {
    vault_locked: bool,
    operations: Vec<Operation>,
    tickets: Vec<AccessRecord>,
    cleanup: Vec<RegisteredTicket<CleanupTicket>>,
}
pub(crate) struct Authority {
    id: AuthorityId,
    clock: Arc<dyn BrowserClock>,
    scheduler: Scheduler,
    state: Mutex<State>,
    #[cfg(test)]
    pub settled_facts: Mutex<Vec<SettlementFacts>>,
}

pub(crate) fn copy_slice(s: &OperationSlice) -> OperationSlice {
    OperationSlice {
        id: s.id,
        owner: s.owner.clone(),
        pass: s.pass,
        binding: s.binding.clone(),
        directory: s.directory.clone(),
        scope: s.scope.clone(),
        query: s.query.clone(),
        purpose: s.purpose,
        limits: s.limits,
        deadline: s.deadline,
        generation: s.generation,
        capability_epoch: s.capability_epoch,
        policy_epoch: s.policy_epoch,
        completion_rule: s.completion_rule,
        cleanup: s.cleanup,
    }
}
fn copy_ticket(t: &DispatchTicket) -> DispatchTicket {
    DispatchTicket {
        id: t.id,
        authority: t.authority,
        operation: t.operation,
        owner: t.owner.clone(),
        directory_epoch: t.directory_epoch,
        capability_epoch: t.capability_epoch,
        generation: t.generation,
        dispatched_at: t.dispatched_at,
        deadline: t.deadline,
        rule: t.rule,
    }
}
fn copy_cleanup(t: &CleanupTicket) -> CleanupTicket {
    CleanupTicket {
        id: t.id,
        authority: t.authority,
        operation: t.operation,
        action: t.action,
        allowance: t.allowance,
    }
}
pub(crate) fn add_cost(a: &mut WorkCost, b: WorkCost) {
    macro_rules! add { ($($f:ident),+) => { $(a.$f = a.$f.saturating_add(b.$f);)+ }; }
    add!(
        authentications,
        logical_requests,
        physical_attempts,
        retries,
        read_ahead,
        source_bytes,
        late_bytes,
        decoded_bytes,
        entries,
        cleanup_calls,
        cleanup_bytes
    );
}
pub(crate) fn max_cost(a: &mut WorkCost, b: WorkCost) {
    macro_rules! max { ($($f:ident),+) => { $(a.$f = a.$f.max(b.$f);)+ }; }
    max!(
        authentications,
        logical_requests,
        physical_attempts,
        retries,
        read_ahead,
        source_bytes,
        late_bytes,
        decoded_bytes,
        entries,
        cleanup_calls,
        cleanup_bytes
    );
}
impl Authority {
    pub fn new(scheduler: Scheduler, clock: Arc<dyn BrowserClock>) -> Result<Self, BrowserFailure> {
        Ok(Self {
            id: AuthorityId(next_id()?),
            clock,
            scheduler,
            #[cfg(test)]
            settled_facts: Mutex::new(Vec::new()),
            state: Mutex::new(State {
                vault_locked: false,
                operations: Vec::new(),
                tickets: Vec::new(),
                cleanup: Vec::new(),
            }),
        })
    }
    pub fn set_vault_locked(&self, locked: bool) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .vault_locked = locked;
    }
    pub fn acquisition_allowed(
        &self,
        acquisition: BrowserLeaseAcquisition,
    ) -> Result<(), BrowserFailure> {
        if acquisition == BrowserLeaseAcquisition::FreshPerOperation
            && self
                .state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .vault_locked
        {
            Err(failure(BrowserErrorCode::CredentialUnavailable))
        } else {
            Ok(())
        }
    }
    pub fn register(
        &self,
        slice: &OperationSlice,
        class: BrowserInterest,
        cost: WorkCost,
    ) -> Result<(), BrowserFailure> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.operations.len() >= self.scheduler.policy().scheduler.process.tasks as usize
            || state.operations.iter().any(|o| o.slice.id == slice.id)
            || slice.owner != slice.directory.owner
            || slice.policy_epoch != self.scheduler.policy().epoch
            || self.clock.now() >= slice.deadline
            || slice.limits.physical_attempts > self.scheduler.policy().slice.physical_attempts
            || slice.limits.retained_bytes > self.scheduler.policy().slice.retained_bytes
            || cost.source_bytes > slice.limits.source_bytes
            || cost.physical_attempts > slice.limits.physical_attempts
        {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        state.operations.push(Operation {
            slice: copy_slice(slice),
            account: Account::directory(&slice.directory, slice.binding.as_ref(), slice.pass),
            class,
            state: OperationState::Running,
            fence: None,
            dispatched: cost.physical_attempts,
            logical: cost.logical_requests,
            reserved_input: 0,
            cleanup_calls: 0,
            cleanup_bytes: 0,
            cleanup_tasks: 0,
            settled: false,
            request_limit: None,
            cost,
        });
        Ok(())
    }
    pub fn stop(&self, id: OperationId, code: BrowserErrorCode) {
        if let Some(o) = self
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .operations
            .iter_mut()
            .find(|o| o.slice.id == id)
        {
            if o.fence != Some(BrowserErrorCode::Revoked) {
                o.fence = Some(code);
            }
            o.state = OperationState::Stopping;
        }
    }
    pub fn revoke(&self, binding: &BindingRevision) {
        for o in &mut self
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .operations
        {
            if o.slice.binding.as_ref() == Some(binding) {
                o.fence = Some(BrowserErrorCode::Revoked);
                o.state = OperationState::Stopping;
            }
        }
    }
    /// Keep the independent revocation fence locked through the short native
    /// projection transaction; never across Driver I/O or event delivery.
    pub fn with_commit<T>(
        &self,
        id: OperationId,
        commit: impl FnOnce() -> Result<T, BrowserFailure>,
    ) -> Result<T, BrowserFailure> {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let o = state
            .operations
            .iter()
            .find(|o| o.slice.id == id)
            .ok_or_else(|| failure(BrowserErrorCode::Cancelled))?;
        if let Some(code) = o.fence {
            return Err(failure(code));
        }
        if self.clock.now() >= o.slice.deadline {
            return Err(failure(BrowserErrorCode::OperationExpired));
        }
        commit()
    }
    pub fn retire(&self, id: OperationId) -> Result<WorkCost, BrowserFailure> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state
            .tickets
            .iter()
            .any(|t| t.registered.facts.operation == id)
            || state.cleanup.iter().any(|t| t.facts.operation == id)
        {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        let Some(i) = state.operations.iter().position(|o| o.slice.id == id) else {
            return Err(failure(BrowserErrorCode::Cancelled));
        };
        Ok(state.operations.remove(i).cost)
    }
    pub fn cost(&self, id: OperationId) -> Option<WorkCost> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .operations
            .iter()
            .find(|o| o.slice.id == id)
            .map(|o| o.cost)
    }
    pub fn request_limit(&self, id: OperationId) -> Option<RequestLimit> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .operations
            .iter()
            .find(|o| o.slice.id == id)
            .and_then(|o| o.request_limit)
    }
}
impl OperationAuthority for Authority {
    fn clock(&self) -> &dyn BrowserClock {
        &*self.clock
    }
    fn admit_retained_delivery(&self, operation: &OperationSlice) -> Result<(), BrowserFailure> {
        self.with_commit(operation.id, || Ok(()))
    }

    fn admit_delivery(&self, ticket: &DispatchTicket) -> Result<(), Box<RefusedResult>> {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let registered = state
            .tickets
            .iter()
            .find(|t| t.registered.facts.id == ticket.id);
        let error = validate_registered_ticket(registered.map(|t| &t.registered), ticket)
            .err()
            .map(|_| failure(BrowserErrorCode::Protocol))
            .or_else(|| {
                match state
                    .operations
                    .iter()
                    .find(|o| o.slice.id == ticket.operation)
                {
                    None => Some(failure(BrowserErrorCode::Cancelled)),
                    Some(o) => o.fence.map(failure).or_else(|| {
                        (self.clock.now() >= ticket.deadline).then(|| {
                            failure(if ticket.deadline == o.slice.deadline {
                                BrowserErrorCode::OperationExpired
                            } else {
                                BrowserErrorCode::EndpointUnavailable
                            })
                        })
                    }),
                }
            });
        match error {
            None => Ok(()),
            Some(failure) => Err(Box::new(RefusedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                failure,
                cost: WorkCost::default(),
            })),
        }
    }
    fn admit_request(
        &self,
        slice: &OperationSlice,
        intent: RequestIntent,
    ) -> Result<DispatchTicket, BrowserFailure> {
        let now = self.clock.now();
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let Some(index) = state.operations.iter().position(|o| o.slice.id == slice.id) else {
            return Err(failure(BrowserErrorCode::Cancelled));
        };
        if state
            .tickets
            .iter()
            .filter(|t| t.registered.facts.operation == slice.id)
            .count()
            >= self.scheduler.policy().protocol.read_ahead.count
        {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        let o = &mut state.operations[index];
        let s = &o.slice;
        // The caller cannot mutate frozen scope, deadlines, Generation or budget.
        if s.owner != slice.owner
            || s.directory != slice.directory
            || s.binding != slice.binding
            || s.scope != slice.scope
            || s.query != slice.query
            || s.pass != slice.pass
            || s.generation != slice.generation
            || s.deadline != slice.deadline
            || s.limits != slice.limits
            || s.cleanup != slice.cleanup
            || s.purpose != slice.purpose
            || s.policy_epoch != slice.policy_epoch
            || s.capability_epoch != slice.capability_epoch
            || s.completion_rule != slice.completion_rule
            || !scope_contains(&s.scope, &intent.scope)
            || intent.attempt == 0
        {
            return Err(failure(BrowserErrorCode::UnsupportedPath));
        }
        if let Some(code) = o.fence {
            return Err(failure(code));
        }
        if o.state != OperationState::Running {
            return Err(failure(BrowserErrorCode::Cancelled));
        }
        if now >= s.deadline {
            return Err(failure(BrowserErrorCode::OperationExpired));
        }
        if s.generation
            .and_then(|g| g.expires)
            .is_some_and(|expiry| now >= expiry)
        {
            return Err(failure(BrowserErrorCode::Expired));
        }
        // SFTP/FTPS authenticate a connection with the already issued Grant.
        // This never permits credential acquisition or another source profile.
        // Login attempts nevertheless debit the same binding acquisition cap.
        if intent.action == AccessAction::Authenticate
            && !matches!(
                s.completion_rule,
                CompletionRule::QualifiedSource {
                    profile: completion_profiles::SFTP_V3 | completion_profiles::FTPS_MLSD,
                    ..
                }
            )
        {
            return Err(failure(BrowserErrorCode::Unauthorized));
        }
        if o.dispatched >= s.limits.physical_attempts
            || (intent.attempt == 1 && o.logical >= s.limits.logical_requests)
            || o.cost
                .source_bytes
                .saturating_add(o.reserved_input)
                .saturating_add(intent.reserved_input_bytes)
                > s.limits.source_bytes
        {
            o.request_limit = Some(RequestLimit::Slice);
            return Err(limited(BrowserLimitReason::Requests));
        }
        let deadline = s.completion_rule.attempt_deadline(
            intent.requested_deadline,
            s.deadline,
            s.generation.and_then(|g| g.expires),
        );
        if now >= deadline {
            return Err(failure(BrowserErrorCode::EndpointUnavailable));
        }
        let sftp_login = intent.action == AccessAction::Authenticate
            && matches!(
                s.completion_rule,
                CompletionRule::QualifiedSource {
                    profile: completion_profiles::SFTP_V3,
                    ..
                }
            );
        let ftps_login = intent.action == AccessAction::Authenticate
            && matches!(
                s.completion_rule,
                CompletionRule::QualifiedSource {
                    profile: completion_profiles::FTPS_MLSD,
                    ..
                }
            );
        let admission = if sftp_login {
            // Background SFTP logins leave the foreground reserve (WP10b).
            self.scheduler.admit_sftp_login(&o.account, o.class, now)
        } else if ftps_login {
            // So do background FTPS connection attempts (WP11b).
            self.scheduler.admit_ftps_attempt(&o.account, o.class, now)
        } else {
            self.scheduler.admit_rate(
                &o.account,
                o.class,
                intent.action == AccessAction::Authenticate,
                now,
            )
        };
        if let Err(error) = admission {
            if error.code == BrowserErrorCode::Limit
                && error.limiting_axis == Some(BrowserLimitReason::Requests)
            {
                o.request_limit = Some(if intent.action == AccessAction::Authenticate {
                    RequestLimit::Authentication
                } else {
                    RequestLimit::SharedRate
                });
            }
            return Err(error);
        }
        o.request_limit = None;
        o.dispatched += 1;
        o.logical += u64::from(intent.attempt == 1);
        o.reserved_input = o.reserved_input.saturating_add(intent.reserved_input_bytes);
        let ticket = DispatchTicket {
            id: DispatchId(next_id()?),
            authority: self.id,
            operation: s.id,
            owner: s.owner.clone(),
            directory_epoch: s.directory.directory_epoch,
            capability_epoch: s.capability_epoch,
            generation: s.generation.map(|g| g.id),
            dispatched_at: now,
            deadline,
            rule: s.completion_rule,
        };
        state.tickets.push(AccessRecord {
            registered: RegisteredTicket {
                facts: copy_ticket(&ticket),
                consumed: false,
            },
            reserved: intent.reserved_input_bytes,
        });
        Ok(ticket)
    }
    fn complete_request(
        &self,
        ticket: DispatchTicket,
        outcome: RequestOutcome,
    ) -> CompletionDecision {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let index = state
            .tickets
            .iter()
            .position(|t| t.registered.facts.id == ticket.id);
        if let Err(error) =
            validate_registered_ticket(index.map(|i| &state.tickets[i].registered), &ticket)
        {
            return CompletionDecision::InvalidTicket(error);
        }
        let reserved = index
            .map(|index| state.tickets.remove(index).reserved)
            .unwrap_or(0);
        let Some(o) = state
            .operations
            .iter_mut()
            .find(|o| o.slice.id == ticket.operation)
        else {
            return CompletionDecision::InvalidTicket(TicketRefusal::UnknownOrRetired);
        };
        o.reserved_input = o.reserved_input.saturating_sub(reserved);
        add_cost(&mut o.cost, outcome.cost);
        let rejected = o.fence.map(failure).or_else(|| {
            if outcome.completed_at < ticket.dispatched_at
                || outcome.completed_at > self.clock.now()
            {
                Some(failure(BrowserErrorCode::Protocol))
            } else if outcome.completed_at >= ticket.deadline {
                Some(failure(if ticket.deadline == o.slice.deadline {
                    BrowserErrorCode::OperationExpired
                } else if matches!(
                    ticket.rule,
                    CompletionRule::HdfsGenerationClamped
                        | CompletionRule::QualifiedSource {
                            clamp_to_generation: true,
                            ..
                        }
                ) && o.slice.generation.and_then(|g| g.expires) == Some(ticket.deadline)
                {
                    BrowserErrorCode::Expired
                } else {
                    BrowserErrorCode::EndpointUnavailable
                }))
            } else if o.cost.source_bytes > o.slice.limits.source_bytes
                || o.cost.entries > o.slice.limits.entries
            {
                Some(limited(BrowserLimitReason::Bytes))
            } else {
                outcome.result.err()
            }
        });
        if let Some(failure) = rejected {
            CompletionDecision::Refused(RefusedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                failure,
                cost: outcome.cost,
            })
        } else {
            match next_id() {
                Ok(sequence) => CompletionDecision::Observed(ObservedResult {
                    operation: ticket.operation,
                    dispatch: ticket.id,
                    evidence: ObservationEvidence {
                        interval: ObservationInterval {
                            start: ticket.dispatched_at,
                            end: outcome.completed_at,
                        },
                        native_sequence: NativeObservationSequence(sequence),
                        entry_generation: None,
                        directory_epoch: ticket.directory_epoch,
                        capability_epoch: ticket.capability_epoch,
                    },
                }),
                Err(failure) => CompletionDecision::Refused(RefusedResult {
                    operation: ticket.operation,
                    dispatch: ticket.id,
                    failure,
                    cost: outcome.cost,
                }),
            }
        }
    }
    fn admit_cleanup(
        &self,
        id: OperationId,
        action: CleanupAction,
    ) -> Result<CleanupTicket, BrowserFailure> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let pending = state
            .cleanup
            .iter()
            .filter(|t| t.facts.operation == id)
            .count();
        let o = state
            .operations
            .iter_mut()
            .find(|o| o.slice.id == id)
            .ok_or_else(|| failure(BrowserErrorCode::Cancelled))?;
        let tasks = u32::from(action == CleanupAction::JoinOwnedTask);
        let calls = u64::from(!matches!(
            action,
            CleanupAction::JoinOwnedTask | CleanupAction::ReleaseLocalCredentialOwner
        ));
        if self.clock.now() >= o.slice.cleanup.deadline
            || o.cleanup_calls.saturating_add(calls) > o.slice.cleanup.calls
            || pending > 0
            || o.cleanup_tasks.saturating_add(tasks) > o.slice.cleanup.tasks
        {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        o.cleanup_calls += calls;
        o.cleanup_tasks += tasks;
        let ticket = CleanupTicket {
            id: CleanupDispatchId(next_id()?),
            authority: self.id,
            operation: id,
            action,
            allowance: CleanupAllowance {
                calls,
                bytes: o.slice.cleanup.bytes.saturating_sub(o.cleanup_bytes),
                tasks,
                deadline: o.slice.cleanup.deadline,
            },
        };
        state.cleanup.push(RegisteredTicket {
            facts: copy_cleanup(&ticket),
            consumed: false,
        });
        Ok(ticket)
    }
    fn complete_cleanup(&self, ticket: CleanupTicket, cost: WorkCost) -> Result<(), TicketRefusal> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let index = state.cleanup.iter().position(|t| t.facts.id == ticket.id);
        validate_registered_ticket(index.map(|i| &state.cleanup[i]), &ticket)?;
        if let Some(index) = index {
            state.cleanup.remove(index);
        }
        let o = state
            .operations
            .iter_mut()
            .find(|o| o.slice.id == ticket.operation)
            .ok_or(TicketRefusal::UnknownOrRetired)?;
        add_cost(&mut o.cost, cost);
        o.cleanup_calls = o
            .cleanup_calls
            .saturating_sub(ticket.allowance.calls)
            .saturating_add(cost.cleanup_calls);
        o.cleanup_bytes = o.cleanup_bytes.saturating_add(cost.cleanup_bytes);
        if cost.cleanup_bytes > ticket.allowance.bytes
            || cost.cleanup_calls > ticket.allowance.calls
            || o.cleanup_bytes > o.slice.cleanup.bytes
        {
            o.state = OperationState::Quarantined;
        }
        Ok(())
    }
    fn settle_operation(
        &self,
        operation: OperationId,
        mut facts: SettlementFacts,
        remaining: Option<Box<dyn RetainedOwnership>>,
    ) -> Settlement {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let pending = state
            .tickets
            .iter()
            .any(|t| t.registered.facts.operation == operation)
            || state.cleanup.iter().any(|t| t.facts.operation == operation);
        if let Some(o) = state
            .operations
            .iter_mut()
            .find(|o| o.slice.id == operation)
        {
            if o.settled {
                // A second caller cannot refund or overwrite the first settlement.
                facts.resources = ResourceSettlement::Quarantined;
                return Settlement {
                    operation,
                    facts,
                    remaining,
                };
            }
            o.settled = true;
            if let Some(owner) = &remaining {
                facts.live = owner.live_resources();
            }
            max_cost(&mut o.cost, facts.cost);
            facts.cost = o.cost;
            // A settled operation may leave paid payloads or a checkpoint with
            // its observation. Live ownership alone is not unfinished work;
            // outstanding dispatch/cleanup tickets still prevent that transfer.
            if pending
                || (facts.live != LiveResources::default()
                    && facts.resources != ResourceSettlement::TransferredToObservation)
            {
                facts.resources = if facts.resources == ResourceSettlement::Quarantined
                    || self.clock.now() >= o.slice.cleanup.deadline
                {
                    ResourceSettlement::Quarantined
                } else {
                    ResourceSettlement::Draining
                };
            }
            o.state = match facts.resources {
                ResourceSettlement::Released | ResourceSettlement::TransferredToObservation => {
                    OperationState::Settled
                }
                ResourceSettlement::Draining => OperationState::Draining,
                ResourceSettlement::Quarantined => OperationState::Quarantined,
            };
        } else {
            facts.resources = ResourceSettlement::Quarantined;
        }
        #[cfg(test)]
        self.settled_facts.lock().unwrap().push(facts.clone());
        Settlement {
            operation,
            facts,
            remaining,
        }
    }
}
