//! Native Driver test authority: real ticket matching and one-use completion.
use super::*;
use std::collections::HashMap;
pub(crate) struct TestAuthority {
    clock: Arc<dyn BrowserClock>,
    tickets: Mutex<HashMap<u64, RegisteredTicket<DispatchTicket>>>,
    next: AtomicU64,
    cleanup_allowance: Mutex<Option<CleanupAllowance>>,
    cleanup_costs: Mutex<Vec<WorkCost>>,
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
impl OperationAuthority for TestAuthority {
    fn clock(&self) -> &dyn crate::workspace_browser::contract::BrowserClock {
        self
    }
    fn admit_delivery(&self, ticket: &DispatchTicket) -> Result<(), Box<RefusedResult>> {
        if self.clock().now() < ticket.deadline {
            Ok(())
        } else {
            Err(Box::new(RefusedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                failure: crate::workspace_browser::policy::failure(BrowserErrorCode::Revoked),
                cost: WorkCost::default(),
            }))
        }
    }

    fn admit_request(
        &self,
        op: &OperationSlice,
        intent: RequestIntent,
    ) -> Result<DispatchTicket, BrowserFailure> {
        let now = self.clock.now();
        let deadline = op.completion_rule.attempt_deadline(
            intent.requested_deadline,
            op.deadline,
            op.generation.and_then(|g| g.expires),
        );
        if now >= deadline {
            return Err(failure(BrowserErrorCode::Expired));
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let ticket = DispatchTicket {
            id: DispatchId(id),
            authority: AuthorityId(1),
            operation: op.id,
            owner: op.owner.clone(),
            directory_epoch: op.directory.directory_epoch,
            capability_epoch: op.capability_epoch,
            generation: op.generation.map(|g| g.id),
            dispatched_at: now,
            deadline,
            rule: op.completion_rule,
        };
        self.tickets.lock().unwrap().insert(
            id,
            RegisteredTicket {
                facts: copy_ticket(&ticket),
                consumed: false,
            },
        );
        Ok(ticket)
    }
    fn complete_request(
        &self,
        ticket: DispatchTicket,
        outcome: RequestOutcome,
    ) -> CompletionDecision {
        let mut tickets = self.tickets.lock().unwrap();
        if let Err(error) = validate_registered_ticket(tickets.get(&ticket.id.0), &ticket) {
            return CompletionDecision::InvalidTicket(error);
        }
        tickets.get_mut(&ticket.id.0).unwrap().consumed = true;
        let error = outcome.result.err().or_else(|| {
            (outcome.completed_at >= ticket.deadline).then(|| failure(BrowserErrorCode::Expired))
        });
        if let Some(error) = error {
            CompletionDecision::Refused(RefusedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                failure: error,
                cost: outcome.cost,
            })
        } else {
            CompletionDecision::Observed(ObservedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                evidence: ObservationEvidence {
                    interval: ObservationInterval {
                        start: ticket.dispatched_at,
                        end: outcome.completed_at,
                    },
                    native_sequence: NativeObservationSequence(ticket.id.0),
                    entry_generation: None,
                    directory_epoch: ticket.directory_epoch,
                    capability_epoch: ticket.capability_epoch,
                },
            })
        }
    }
    fn admit_cleanup(
        &self,
        operation: OperationId,
        action: CleanupAction,
    ) -> Result<CleanupTicket, BrowserFailure> {
        let allowance = self
            .cleanup_allowance
            .lock()
            .unwrap()
            .ok_or_else(|| failure(BrowserErrorCode::Cancelled))?;
        Ok(CleanupTicket {
            id: CleanupDispatchId(1),
            authority: AuthorityId(1),
            operation,
            action,
            allowance,
        })
    }
    fn complete_cleanup(&self, _: CleanupTicket, cost: WorkCost) -> Result<(), TicketRefusal> {
        self.cleanup_costs.lock().unwrap().push(cost);
        Ok(())
    }
    fn settle_operation(
        &self,
        operation: OperationId,
        facts: SettlementFacts,
        remaining: Option<Box<dyn RetainedOwnership>>,
    ) -> Settlement {
        Settlement {
            operation,
            facts,
            remaining,
        }
    }
}

impl BrowserClock for TestAuthority {
    fn now(&self) -> Tick {
        self.clock.now()
    }
}
impl TestAuthority {
    pub(crate) fn new(clock: Arc<dyn BrowserClock>) -> Arc<Self> {
        Arc::new(Self {
            clock: clock.clone(),
            tickets: Mutex::default(),
            next: AtomicU64::new(0),
            cleanup_allowance: Mutex::new(Some(CleanupAllowance {
                calls: 1,
                bytes: 0,
                tasks: 1,
                deadline: add(
                    clock.now(),
                    HDFS_DISCOVERY_CEILINGS.wall + HDFS_DISCOVERY_CEILINGS.cleanup_grace,
                )
                .unwrap(),
            })),
            cleanup_costs: Mutex::default(),
        })
    }
}

pub(crate) fn original_account(
    prepared: &Prepared<HdfsGrant<NativeRuntime>>,
) -> ledger::OperationAccount {
    prepared.grant.account.original.clone()
}

pub(crate) fn synthetic_binding_ready(driver: &HdfsDriver<NativeRuntime>) -> bool {
    driver
        .binding
        .preflight(driver.runtime.now(), BrowserInterest::ForegroundDirect)
        .is_ok()
}
