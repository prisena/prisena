//! Test doubles for the credential registry and the `OperationAuthority` seam.
//!
//! WP2 owns the real authority. `SimAuthority` exists so fake and real Drivers
//! (WP-H1, WP10a, WP11a) can be exercised before WP2 merges, and so the
//! harness can read accounts. It applies only contract rules: registered
//! one-use tickets (`validate_registered_ticket`), the Slice's frozen
//! `CompletionRule::attempt_deadline`, the Generation/operation deadlines,
//! revocation and an explicit stop fence. It enforces the attempt budget
//! only; other budgets are recorded as cost, not policed. Each dispatch is one
//! physical attempt; intermediate stream cuts use the original delivery fence.
//! It is not a scheduler, does not decide projection and is not WP2's design.

use crate::workspace_browser::contract::{BrowserClock, RetainedOwnership};

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::workspace_browser::contract::{
    AccessAction, AuthorityId, BindingRevision, BrowserFailure, CapabilityEpoch, CleanupAction,
    CleanupAllowance, CleanupDispatchId, CleanupTicket, CompletionDecision, CompletionRule,
    DirectoryBindingEpoch, DispatchId, DispatchTicket, Generation, GenerationId,
    NativeObservationSequence, NativeOwner, ObservationEvidence, ObservationInterval,
    ObservedResult, OperationAuthority, OperationId, OperationSlice, RefusedResult,
    RegisteredTicket, RequestIntent, RequestOutcome, Settlement, SettlementFacts, SliceLimits,
    StopReason, Tick, TicketRefusal, WorkCost, validate_registered_ticket,
};
use crate::workspace_browser::wire::{BrowserErrorCode, BrowserLimitReason};

use super::clock::{SimClock, tick_after};
use super::ledger::lock;

pub(crate) fn sim_failure(code: BrowserErrorCode) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code,
        limiting_axis: None,
    }
}

pub(crate) fn limited(code: BrowserErrorCode, axis: BrowserLimitReason) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code,
        limiting_axis: Some(axis),
    }
}

pub(crate) fn add_cost(total: &mut WorkCost, cost: WorkCost) {
    total.authentications = total.authentications.saturating_add(cost.authentications);
    total.logical_requests = total.logical_requests.saturating_add(cost.logical_requests);
    total.physical_attempts = total
        .physical_attempts
        .saturating_add(cost.physical_attempts);
    total.retries = total.retries.saturating_add(cost.retries);
    total.read_ahead = total.read_ahead.saturating_add(cost.read_ahead);
    total.source_bytes = total.source_bytes.saturating_add(cost.source_bytes);
    total.late_bytes = total.late_bytes.saturating_add(cost.late_bytes);
    total.decoded_bytes = total.decoded_bytes.saturating_add(cost.decoded_bytes);
    total.entries = total.entries.saturating_add(cost.entries);
    total.cleanup_calls = total.cleanup_calls.saturating_add(cost.cleanup_calls);
    total.cleanup_bytes = total.cleanup_bytes.saturating_add(cost.cleanup_bytes);
}

#[derive(Debug, Default)]
struct CredentialState {
    revoked: Vec<BindingRevision>,
    vault_locked: bool,
    next_generation: u64,
    issued: u64,
    refused: u64,
}

/// Simulated credential registry: vault lock, revocation and Generation
/// issuance. A lock blocks new acquisition only; issued Generations keep
/// their own expiry. Revocation is an independent fence the authority checks.
#[derive(Clone, Debug, Default)]
pub(crate) struct SimCredentials {
    state: Arc<Mutex<CredentialState>>,
}

impl SimCredentials {
    /// One fresh acquisition from the original Binding; `lifetime` sets the
    /// Generation expiry from `now`.
    pub(crate) fn acquire(
        &self,
        binding: Option<&BindingRevision>,
        now: Tick,
        lifetime: Option<Duration>,
    ) -> Result<Generation, BrowserFailure> {
        let mut state = lock(&self.state);
        let refusal = if binding.is_some_and(|binding| state.revoked.contains(binding)) {
            Some(BrowserErrorCode::Revoked)
        } else if state.vault_locked {
            Some(BrowserErrorCode::CredentialUnavailable)
        } else {
            None
        };
        if let Some(code) = refusal {
            state.refused += 1;
            return Err(sim_failure(code));
        }
        state.next_generation += 1;
        state.issued += 1;
        Ok(Generation {
            id: GenerationId(state.next_generation),
            expires: lifetime.and_then(|lifetime| tick_after(now, lifetime)),
        })
    }

    pub(crate) fn revoke(&self, binding: &BindingRevision) {
        let mut state = lock(&self.state);
        if !state.revoked.contains(binding) {
            state.revoked.push(binding.clone());
        }
    }

    pub(crate) fn is_revoked(&self, binding: Option<&BindingRevision>) -> bool {
        binding.is_some_and(|binding| lock(&self.state).revoked.contains(binding))
    }

    pub(crate) fn lock_vault(&self) {
        lock(&self.state).vault_locked = true;
    }

    pub(crate) fn unlock_vault(&self) {
        lock(&self.state).vault_locked = false;
    }

    pub(crate) fn issued(&self) -> u64 {
        lock(&self.state).issued
    }

    pub(crate) fn refused(&self) -> u64 {
        lock(&self.state).refused
    }
}

/// Frozen Slice facts the authority keeps for its own decisions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SliceFacts {
    pub owner: NativeOwner,
    pub binding: Option<BindingRevision>,
    pub directory_epoch: DirectoryBindingEpoch,
    pub capability_epoch: CapabilityEpoch,
    pub deadline: Tick,
    pub generation: Option<Generation>,
    pub limits: SliceLimits,
    pub cleanup: CleanupAllowance,
    pub rule: CompletionRule,
}

impl SliceFacts {
    fn of(slice: &OperationSlice) -> Self {
        Self {
            owner: slice.owner.clone(),
            binding: slice.binding.clone(),
            directory_epoch: slice.directory.directory_epoch,
            capability_epoch: slice.capability_epoch,
            deadline: slice.deadline,
            generation: slice.generation,
            limits: slice.limits,
            cleanup: slice.cleanup,
            rule: slice.completion_rule,
        }
    }
}

/// Everything the authority recorded for one operation.
#[derive(Clone, Debug, Default)]
pub(crate) struct OperationAccount {
    pub slice: Option<SliceFacts>,
    pub admitted: u64,
    pub logical: u64,
    pub admission_refusals: Vec<BrowserErrorCode>,
    pub observed: u64,
    pub refused: Vec<BrowserErrorCode>,
    pub invalid_tickets: Vec<TicketRefusal>,
    pub cleanups_admitted: u64,
    pub cleanups_completed: u64,
    pub cleanup_refusals: Vec<BrowserErrorCode>,
    pub cost: WorkCost,
    pub settlements: Vec<SettlementFacts>,
    pub fenced: Option<StopReason>,
}

impl OperationAccount {
    /// Admitted tickets not yet consumed by a completion.
    pub(crate) fn outstanding(&self) -> u64 {
        self.admitted
            .saturating_sub(self.observed + self.refused.len() as u64)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum AuthorityEvent {
    Admitted {
        operation: OperationId,
        dispatch: DispatchId,
        action: AccessAction,
        at: Tick,
        deadline: Tick,
    },
    AdmissionRefused {
        operation: OperationId,
        code: BrowserErrorCode,
        at: Tick,
    },
    Observed {
        operation: OperationId,
        dispatch: DispatchId,
        interval: ObservationInterval,
        sequence: NativeObservationSequence,
    },
    Refused {
        operation: OperationId,
        dispatch: DispatchId,
        code: BrowserErrorCode,
    },
    InvalidTicket {
        refusal: TicketRefusal,
    },
    CleanupAdmitted {
        operation: OperationId,
        action: CleanupAction,
    },
    CleanupCompleted {
        operation: OperationId,
        action: CleanupAction,
    },
    Settled {
        operation: OperationId,
    },
}

#[derive(Clone, Debug)]
struct DispatchContext {
    operation_deadline: Tick,
    /// Some only when the frozen rule clamps attempts to the Generation.
    clamped_expiry: Option<Tick>,
    binding: Option<BindingRevision>,
}

#[derive(Default)]
struct AuthorityState {
    next_dispatch: u64,
    next_cleanup: u64,
    next_sequence: u64,
    dispatches: BTreeMap<u64, (RegisteredTicket<DispatchTicket>, DispatchContext)>,
    cleanups: BTreeMap<u64, RegisteredTicket<CleanupTicket>>,
    operations: BTreeMap<u64, OperationAccount>,
    events: Vec<AuthorityEvent>,
}

impl AuthorityState {
    fn account(&mut self, operation: OperationId) -> &mut OperationAccount {
        self.operations.entry(operation.0).or_default()
    }
}

/// Copies registered facts; tickets are deliberately not Clone.
fn registered_dispatch(ticket: &DispatchTicket) -> DispatchTicket {
    DispatchTicket {
        id: ticket.id,
        authority: ticket.authority,
        operation: ticket.operation,
        owner: ticket.owner.clone(),
        directory_epoch: ticket.directory_epoch,
        capability_epoch: ticket.capability_epoch,
        generation: ticket.generation,
        dispatched_at: ticket.dispatched_at,
        deadline: ticket.deadline,
        rule: ticket.rule,
    }
}

fn registered_cleanup(ticket: &CleanupTicket) -> CleanupTicket {
    CleanupTicket {
        id: ticket.id,
        authority: ticket.authority,
        operation: ticket.operation,
        action: ticket.action,
        allowance: ticket.allowance,
    }
}

fn clamps_generation(rule: CompletionRule) -> bool {
    matches!(
        rule,
        CompletionRule::HdfsGenerationClamped
            | CompletionRule::QualifiedSource {
                clamp_to_generation: true,
                ..
            }
    )
}

static NEXT_AUTHORITY: AtomicU64 = AtomicU64::new(1);

/// The authority double. One per `SimEnv`; share it as `Arc<dyn OperationAuthority>`.
pub(crate) struct SimAuthority {
    id: AuthorityId,
    clock: SimClock,
    credentials: SimCredentials,
    state: Mutex<AuthorityState>,
}

impl SimAuthority {
    pub(crate) fn new(clock: &SimClock, credentials: &SimCredentials) -> Self {
        Self {
            id: AuthorityId(NEXT_AUTHORITY.fetch_add(1, Ordering::SeqCst)),
            clock: clock.clone(),
            credentials: credentials.clone(),
            state: Mutex::new(AuthorityState::default()),
        }
    }

    #[allow(dead_code, reason = "Diagnostic API for other Driver harness cohorts")]
    pub(crate) fn id(&self) -> AuthorityId {
        self.id
    }

    /// Records a Slice before any dispatch, so cleanup of an operation that
    /// never dispatched still has its frozen allowance.
    pub(crate) fn register(&self, slice: &OperationSlice) {
        lock(&self.state)
            .account(slice.id)
            .slice
            .get_or_insert_with(|| SliceFacts::of(slice));
    }

    /// The core's local stop fence: later completions are refused (Cancelled)
    /// and new dispatches are not admitted. It does not release any owner.
    pub(crate) fn fence(&self, operation: OperationId, reason: StopReason) {
        lock(&self.state)
            .account(operation)
            .fenced
            .get_or_insert(reason);
    }

    pub(crate) fn account(&self, operation: OperationId) -> OperationAccount {
        lock(&self.state)
            .operations
            .get(&operation.0)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn operations(&self) -> Vec<(OperationId, OperationAccount)> {
        lock(&self.state)
            .operations
            .iter()
            .map(|(id, account)| (OperationId(*id), account.clone()))
            .collect()
    }

    #[allow(dead_code, reason = "Diagnostic API for other Driver harness cohorts")]
    pub(crate) fn events(&self) -> Vec<AuthorityEvent> {
        lock(&self.state).events.clone()
    }

    /// Registered tickets of either kind not yet consumed.
    pub(crate) fn unconsumed_tickets(&self) -> usize {
        let state = lock(&self.state);
        state
            .dispatches
            .values()
            .filter(|(ticket, _)| !ticket.consumed)
            .count()
            + state
                .cleanups
                .values()
                .filter(|ticket| !ticket.consumed)
                .count()
    }

    /// Why a completion after its ticket deadline is refused. Natural
    /// Generation expiry matters only to rules that clamp attempts to it; for
    /// the others (S3) a late result is an attempt timeout, never Expired.
    fn late_code(context: &DispatchContext, completed_at: Tick) -> BrowserFailure {
        if completed_at > context.operation_deadline {
            limited(
                BrowserErrorCode::OperationExpired,
                BrowserLimitReason::Deadline,
            )
        } else if context
            .clamped_expiry
            .is_some_and(|expiry| completed_at > expiry)
        {
            sim_failure(BrowserErrorCode::Expired)
        } else {
            sim_failure(BrowserErrorCode::EndpointUnavailable)
        }
    }
}

impl OperationAuthority for SimAuthority {
    fn clock(&self) -> &dyn BrowserClock {
        &self.clock
    }
    fn admit_delivery(&self, ticket: &DispatchTicket) -> Result<(), Box<RefusedResult>> {
        let mut state = lock(&self.state);
        let registered = state.dispatches.get(&ticket.id.0);
        let failure = if validate_registered_ticket(registered.map(|(r, _)| r), ticket).is_err() {
            Some(sim_failure(BrowserErrorCode::Protocol))
        } else if registered.is_some_and(|(_, c)| self.credentials.is_revoked(c.binding.as_ref())) {
            Some(sim_failure(BrowserErrorCode::Revoked))
        } else if self.clock.now() > ticket.deadline {
            Some(sim_failure(BrowserErrorCode::OperationExpired))
        } else if state.account(ticket.operation).fenced.is_some() {
            Some(sim_failure(BrowserErrorCode::Cancelled))
        } else {
            None
        };
        match failure {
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
        operation: &OperationSlice,
        intent: RequestIntent,
    ) -> Result<DispatchTicket, BrowserFailure> {
        let now = self.clock.now();
        let revoked = self.credentials.is_revoked(operation.binding.as_ref());
        let expiry = operation
            .generation
            .and_then(|generation| generation.expires);
        let presented = SliceFacts::of(operation);
        let mut state = lock(&self.state);
        let account = state.account(operation.id);
        // Atomically check every frozen fact against the registered Slice;
        // a caller cannot substitute a deadline, Generation, Binding or budget.
        let registered = account.slice.get_or_insert_with(|| presented.clone());
        let refusal = if *registered != presented || intent.attempt == 0 {
            Some(sim_failure(BrowserErrorCode::Protocol))
        } else if account.fenced.is_some() {
            Some(sim_failure(BrowserErrorCode::Cancelled))
        } else if revoked {
            Some(sim_failure(BrowserErrorCode::Revoked))
        } else if now >= operation.deadline {
            Some(limited(
                BrowserErrorCode::OperationExpired,
                BrowserLimitReason::Deadline,
            ))
        } else if expiry.is_some_and(|expiry| now >= expiry) {
            Some(sim_failure(BrowserErrorCode::Expired))
        } else if account.admitted >= operation.limits.physical_attempts
            || (intent.attempt == 1 && account.logical >= operation.limits.logical_requests)
        {
            Some(limited(
                BrowserErrorCode::Limit,
                BrowserLimitReason::Requests,
            ))
        } else {
            None
        };
        if let Some(failure) = refusal {
            account.admission_refusals.push(failure.code);
            state.events.push(AuthorityEvent::AdmissionRefused {
                operation: operation.id,
                code: failure.code,
                at: now,
            });
            return Err(failure);
        }
        account.admitted += 1;
        if intent.attempt == 1 {
            account.logical += 1;
        }
        let deadline = operation.completion_rule.attempt_deadline(
            intent.requested_deadline,
            operation.deadline,
            expiry,
        );
        state.next_dispatch += 1;
        let ticket = DispatchTicket {
            id: DispatchId(state.next_dispatch),
            authority: self.id,
            operation: operation.id,
            owner: operation.owner.clone(),
            directory_epoch: operation.directory.directory_epoch,
            capability_epoch: operation.capability_epoch,
            generation: operation.generation.map(|generation| generation.id),
            dispatched_at: now,
            deadline,
            rule: operation.completion_rule,
        };
        state.dispatches.insert(
            ticket.id.0,
            (
                RegisteredTicket {
                    facts: registered_dispatch(&ticket),
                    consumed: false,
                },
                DispatchContext {
                    operation_deadline: operation.deadline,
                    clamped_expiry: expiry.filter(|_| clamps_generation(operation.completion_rule)),
                    binding: operation.binding.clone(),
                },
            ),
        );
        state.events.push(AuthorityEvent::Admitted {
            operation: operation.id,
            dispatch: ticket.id,
            action: intent.action,
            at: now,
            deadline,
        });
        Ok(ticket)
    }

    fn complete_request(
        &self,
        ticket: DispatchTicket,
        outcome: RequestOutcome,
    ) -> CompletionDecision {
        let mut state = lock(&self.state);
        let validation = {
            let registered = state
                .dispatches
                .get(&ticket.id.0)
                .map(|(registered, _)| registered);
            validate_registered_ticket(registered, &ticket)
                .map_err(|refusal| (refusal, registered.map(|r| r.facts.operation)))
        };
        if let Err((refusal, operation)) = validation {
            state.events.push(AuthorityEvent::InvalidTicket { refusal });
            if let Some(operation) = operation {
                state.account(operation).invalid_tickets.push(refusal);
            }
            return CompletionDecision::InvalidTicket(refusal);
        }
        let context = match state.dispatches.get_mut(&ticket.id.0) {
            Some((registered, context)) => {
                registered.consumed = true;
                context.clone()
            }
            None => return CompletionDecision::InvalidTicket(TicketRefusal::UnknownOrRetired),
        };
        let revoked = self.credentials.is_revoked(context.binding.as_ref());
        let account = state.account(ticket.operation);
        // Refusing publication never refunds the work already done.
        add_cost(&mut account.cost, outcome.cost);
        let refusal = if account.fenced.is_some() {
            Some(sim_failure(BrowserErrorCode::Cancelled))
        } else if revoked {
            Some(sim_failure(BrowserErrorCode::Revoked))
        } else if outcome.completed_at < ticket.dispatched_at {
            Some(sim_failure(BrowserErrorCode::Protocol))
        } else if outcome.completed_at > ticket.deadline {
            Some(Self::late_code(&context, outcome.completed_at))
        } else {
            outcome.result.clone().err()
        };
        if let Some(failure) = refusal {
            account.refused.push(failure.code);
            state.events.push(AuthorityEvent::Refused {
                operation: ticket.operation,
                dispatch: ticket.id,
                code: failure.code,
            });
            return CompletionDecision::Refused(RefusedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                failure,
                cost: outcome.cost,
            });
        }
        account.observed += 1;
        state.next_sequence += 1;
        let evidence = ObservationEvidence {
            interval: ObservationInterval {
                start: ticket.dispatched_at,
                end: outcome.completed_at,
            },
            native_sequence: NativeObservationSequence(state.next_sequence),
            entry_generation: None,
            directory_epoch: ticket.directory_epoch,
            capability_epoch: ticket.capability_epoch,
        };
        state.events.push(AuthorityEvent::Observed {
            operation: ticket.operation,
            dispatch: ticket.id,
            interval: evidence.interval,
            sequence: evidence.native_sequence,
        });
        CompletionDecision::Observed(ObservedResult {
            operation: ticket.operation,
            dispatch: ticket.id,
            evidence,
        })
    }

    fn admit_cleanup(
        &self,
        operation: OperationId,
        action: CleanupAction,
    ) -> Result<CleanupTicket, BrowserFailure> {
        let now = self.clock.now();
        let mut state = lock(&self.state);
        let account = state.account(operation);
        // Cleanup is independent of revoke/expiry/fence; only its own allowance binds it.
        let Some(allowance) = account.slice.as_ref().map(|slice| slice.cleanup) else {
            account.cleanup_refusals.push(BrowserErrorCode::Limit);
            return Err(sim_failure(BrowserErrorCode::Limit));
        };
        if account.cleanups_admitted >= allowance.calls || now > allowance.deadline {
            account.cleanup_refusals.push(BrowserErrorCode::Limit);
            return Err(limited(
                BrowserErrorCode::Limit,
                BrowserLimitReason::ResourceCapacity,
            ));
        }
        account.cleanups_admitted += 1;
        state.next_cleanup += 1;
        let ticket = CleanupTicket {
            id: CleanupDispatchId(state.next_cleanup),
            authority: self.id,
            operation,
            action,
            allowance,
        };
        state.cleanups.insert(
            ticket.id.0,
            RegisteredTicket {
                facts: registered_cleanup(&ticket),
                consumed: false,
            },
        );
        state
            .events
            .push(AuthorityEvent::CleanupAdmitted { operation, action });
        Ok(ticket)
    }

    fn complete_cleanup(&self, ticket: CleanupTicket, cost: WorkCost) -> Result<(), TicketRefusal> {
        let mut state = lock(&self.state);
        validate_registered_ticket(state.cleanups.get(&ticket.id.0), &ticket)?;
        if let Some(registered) = state.cleanups.get_mut(&ticket.id.0) {
            registered.consumed = true;
        }
        let account = state.account(ticket.operation);
        account.cleanups_completed += 1;
        add_cost(&mut account.cost, cost);
        state.events.push(AuthorityEvent::CleanupCompleted {
            operation: ticket.operation,
            action: ticket.action,
        });
        Ok(())
    }

    fn settle_operation(
        &self,
        operation: OperationId,
        facts: SettlementFacts,
        remaining: Option<Box<dyn RetainedOwnership>>,
    ) -> Settlement {
        let mut state = lock(&self.state);
        state.account(operation).settlements.push(facts.clone());
        state.events.push(AuthorityEvent::Settled { operation });
        Settlement {
            operation,
            facts,
            remaining,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_browser::contract::{
        NativeScope, OperationPurpose, PreparationRequest, Prepared,
    };
    use crate::workspace_browser::sim::env::SimEnv;
    use crate::workspace_browser::sim::namespace::LookupBehavior;
    use crate::workspace_browser::sim::profile::SimSourceProfile;
    use crate::workspace_browser::sim::source::SimSource;

    fn slice(env: &SimEnv, request: PreparationRequest, expires: Option<Tick>) -> OperationSlice {
        Prepared {
            reject_grant: crate::workspace_browser::contract::release_idle_prepared,
            request,
            started_at: env.clock().now(),
            generation: Some(Generation {
                id: GenerationId(1),
                expires,
            }),
            grant: (),
            reservations: Box::new(env.ledger().own("reservation", None, Default::default())),
            preparation_cost: WorkCost::default(),
        }
        .into_operation()
        .expect("fixture deadlines fit")
        .slice
    }

    fn request(env: &SimEnv, profile: SimSourceProfile) -> PreparationRequest {
        let source = SimSource::new(env, profile, LookupBehavior::ByteExact);
        source.driver.request(
            &source.bind(&[]),
            NativeScope::Directory,
            OperationPurpose::InitialEnumeration,
        )
    }

    fn intent(deadline: Tick) -> RequestIntent {
        RequestIntent {
            action: AccessAction::Enumerate,
            scope: NativeScope::Directory,
            attempt: 1,
            requested_deadline: deadline,
            reserved_input_bytes: 0,
        }
    }

    #[test]
    fn admission_checks_every_frozen_fact_against_the_registered_slice() {
        let env = SimEnv::new(3);
        let authority = env.authority();
        let original = request(&env, SimSourceProfile::ordered_token());
        let mut longer = original.clone();
        longer.limits.wall += Duration::from_secs(60);
        let registered = slice(&env, original, None);
        let forged = slice(&env, longer, None);
        assert_eq!(registered.id, forged.id);
        authority.register(&registered);
        let deadline = Tick(env.clock().now().0 + 1_000);
        // A presented Slice with any substituted fact is refused, untouched.
        assert_eq!(
            authority.admit_request(&forged, intent(deadline)).err(),
            Some(sim_failure(BrowserErrorCode::Protocol))
        );
        assert!(
            authority
                .admit_request(&registered, intent(deadline))
                .is_ok()
        );
        assert_eq!(authority.account(registered.id).admitted, 1);
    }

    #[test]
    fn late_results_are_expired_only_under_generation_clamped_rules() {
        // Both Generations expire one second in; the results arrive after
        // their attempt deadlines, twenty seconds in.
        for (profile, late_code) in [
            (
                SimSourceProfile::ordered_token(),
                BrowserErrorCode::EndpointUnavailable,
            ),
            (SimSourceProfile::ordered_range(), BrowserErrorCode::Expired),
        ] {
            let env = SimEnv::new(5);
            let authority = env.authority();
            let now = env.clock().now();
            let operation = slice(&env, request(&env, profile), Some(Tick(now.0 + 1_000)));
            let ticket = authority
                .admit_request(&operation, intent(Tick(now.0 + 15_000)))
                .expect("admitted before expiry");
            let decision = authority.complete_request(
                ticket,
                RequestOutcome {
                    completed_at: Tick(now.0 + 20_000),
                    result: Ok(()),
                    cost: WorkCost::default(),
                },
            );
            let CompletionDecision::Refused(refused) = decision else {
                panic!("a result past its attempt deadline is refused");
            };
            assert_eq!(refused.failure.code, late_code);
        }
    }
}
