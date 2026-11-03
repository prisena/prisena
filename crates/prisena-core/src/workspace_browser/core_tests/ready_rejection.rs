//! CR-4 exercises the real runner, failure handoff and original Scheduler payer.
use super::super::settle::{Launch, Message, Reaper, retain_preparation_failure};
use super::*;
use std::cell::Cell;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug)]
enum RejectAt {
    Admission,
    RetryOriginAdded,
    RetryOriginErased,
    Registration,
    MissingWork,
    OwnerReleased,
    Begin,
}
#[derive(Default)]
struct State {
    exited: AtomicBool,
    rejected: AtomicUsize,
    begins: AtomicUsize,
    payment_drops: AtomicUsize,
}
struct ExitGuard(Arc<State>);
impl Drop for ExitGuard {
    fn drop(&mut self) {
        self.0.exited.store(true, Ordering::SeqCst);
    }
}
struct Grant {
    state: Arc<State>,
    _not_sync: Cell<u8>,
}
struct Payment(Arc<State>);
impl RetainedOwnership for Payment {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            permits: 1,
            ..LiveResources::default()
        }
    }
}
impl Drop for Payment {
    fn drop(&mut self) {
        self.0.payment_drops.fetch_add(1, Ordering::SeqCst);
    }
}
struct Unexited {
    state: Arc<State>,
    reservations: Box<dyn RetainedOwnership>,
}
impl RetainedOwnership for Unexited {
    fn live_resources(&self) -> LiveResources {
        if self.state.exited.load(Ordering::SeqCst) {
            LiveResources::default()
        } else {
            LiveResources {
                tasks: 1,
                bytes: 64,
                ..self.reservations.live_resources()
            }
        }
    }
}
fn reject_grant(
    grant: Grant,
    reservations: Box<dyn RetainedOwnership>,
) -> Option<Box<dyn RetainedOwnership>> {
    grant.state.rejected.fetch_add(1, Ordering::SeqCst);
    Some(Box::new(Unexited {
        state: grant.state,
        reservations,
    }))
}
fn cost() -> WorkCost {
    WorkCost {
        authentications: 1,
        source_bytes: 12,
        ..WorkCost::default()
    }
}
struct Driver {
    inner: Arc<Fake>,
    at: RejectAt,
    state: Arc<State>,
}
impl NamespaceDriver for Driver {
    type Grant = Grant;
    type Stop = Stop;
    type Continuation = usize;
    type Operation = FakeOperation;
    fn source_traits(&self, directory: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.inner.source_traits(directory)
    }
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.inner.child_locator(parent, entry)
    }
    fn new_stop_handle(&self, operation: OperationId) -> Stop {
        self.inner.new_stop_handle(operation)
    }
    async fn prepare(
        &self,
        mut request: PreparationRequest,
        _: Stop,
    ) -> PreparationResult<Prepared<Grant>> {
        if matches!(self.at, RejectAt::Admission) {
            request.purpose = OperationPurpose::Recognition;
        }
        match self.at {
            RejectAt::RetryOriginAdded => {
                request.native_retry_origin = PreparationRetryOrigin::NativeExplicitRetry;
            }
            RejectAt::RetryOriginErased => {
                request.native_retry_origin = PreparationRetryOrigin::None;
            }
            _ => {}
        }
        Ok(Prepared {
            request,
            started_at: self.inner.clock.now(),
            generation: None,
            grant: Grant {
                state: Arc::clone(&self.state),
                _not_sync: Cell::new(0),
            },
            reservations: Box::new(Payment(Arc::clone(&self.state))),
            preparation_cost: cost(),
            reject_grant,
        })
    }
    fn begin(
        &self,
        prepared: PreparedOperation<Grant>,
        _: NamespaceWork<usize>,
        _: Stop,
        _: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<FakeOperation> {
        self.state.begins.fetch_add(1, Ordering::SeqCst);
        if matches!(self.at, RejectAt::Begin) {
            return Err(prepared.reject(crate::workspace_browser::policy::failure(
                BrowserErrorCode::UnsupportedPath,
            )));
        }
        panic!("the Core must reject this Ready before begin")
    }
}

#[tokio::test]
async fn cr4_core_rejections_quarantine_original_owners_even_if_delivery_is_closed() {
    for at in [
        RejectAt::Admission,
        RejectAt::RetryOriginAdded,
        RejectAt::RetryOriginErased,
        RejectAt::Registration,
        RejectAt::MissingWork,
        RejectAt::OwnerReleased,
        RejectAt::Begin,
    ] {
        for close_receiver in [false, true] {
            let inner = fake(false);
            let state = Arc::new(State::default());
            let work_exit = ExitGuard(Arc::clone(&state));
            let driver = Arc::new(Driver {
                inner: Arc::clone(&inner),
                at,
                state: Arc::clone(&state),
            });
            let policy = Policy::resolve(&fixture_policy()).unwrap();
            let scheduler = Scheduler::new(policy, inner.clock.now());
            let authority =
                Arc::new(Authority::new(scheduler.clone(), inner.clock.clone()).unwrap());
            let reaper = Reaper::new(scheduler.clone());
            let request = PreparationRequest {
                native_retry_origin: PreparationRetryOrigin::None,
                id: OperationId(1),
                owner: owner(1),
                pass: PassId(1),
                binding: None,
                directory: directory(),
                scope: NativeScope::Directory,
                query: query(),
                purpose: OperationPurpose::InitialEnumeration,
                limits: policy.slice,
                cleanup: policy.cleanup,
                capability_epoch: CapabilityEpoch(1),
                policy_epoch: if matches!(at, RejectAt::Registration) {
                    PolicyEpoch(2)
                } else {
                    policy.epoch
                },
                completion_rule: CompletionRule::LocalOperationDeadline,
                acquisition: BrowserLeaseAcquisition::NoCredential,
                scheduling_class: BrowserInterest::ForegroundDirect,
                reservation_deadline: Tick(100),
            };
            let mut request = request;
            if matches!(at, RejectAt::RetryOriginErased) {
                request.native_retry_origin = PreparationRetryOrigin::NativeExplicitRetry;
            }
            let account = Account::directory(&request.directory, None, request.pass);
            let envelope = LiveResources {
                tasks: 1,
                permits: 1,
                bytes: 64,
                ..LiveResources::default()
            };
            let payment = scheduler.reserve(account.clone(), envelope).unwrap();
            let work = (!matches!(at, RejectAt::MissingWork))
                .then_some(NamespaceWork::Enumerate(EnumerationStart::Beginning));
            let mut running = Launch {
                driver,
                authority: authority.clone(),
                clock: inner.clock.clone(),
                policy,
                request,
                credential_debit: None,
                work: Arc::new(Mutex::new(work)),
                previous_payment: None,
                payment,
                reaper: reaper.clone(),
                wake: None,
            }
            .spawn();
            if matches!(at, RejectAt::OwnerReleased) {
                // A late Ready still owns its work after the Window stopped it.
                running.stop(StopReason::OwnerReleased, &authority);
            }
            if close_receiver {
                // No await before closing: the real runner must take its
                // failed-send handoff into the same Reaper.
                running.messages.close();
            } else {
                let Some(Message::PreparationFailed(mut error)) = running.messages.recv().await
                else {
                    panic!("expected pre-begin failure at {at:?}");
                };
                assert_eq!(error.operation, OperationId(1));
                assert_eq!(error.cost, cost());
                assert_eq!(error.retained.as_ref().unwrap().live_resources().tasks, 1);
                retain_preparation_failure(
                    &mut error,
                    running.payment.clone(),
                    &reaper,
                    &authority,
                );
                assert!(
                    error.retained.is_none(),
                    "failure handoff consumes its owner once"
                );
            }
            (&mut running.join).await.unwrap();
            drop(running);
            assert_eq!(state.rejected.load(Ordering::SeqCst), 1, "{at:?}");
            assert_eq!(
                state.begins.load(Ordering::SeqCst),
                usize::from(matches!(at, RejectAt::Begin)),
            );
            assert_eq!(
                reaper.len(),
                1,
                "unfinished work must remain quarantined: {at:?}"
            );
            assert_eq!(state.payment_drops.load(Ordering::SeqCst), 0);
            if matches!(at, RejectAt::MissingWork | RejectAt::Begin) {
                assert_eq!(authority.cost(OperationId(1)), Some(cost()));
                let settled = authority.settled_facts.lock().unwrap();
                assert_eq!(settled.len(), 1);
                assert_eq!(settled[0].resources, ResourceSettlement::Quarantined);
                assert_eq!(settled[0].cost, cost());
            } else {
                assert_eq!(authority.cost(OperationId(1)), None);
            }
            reaper.collect();
            assert_eq!(reaper.len(), 1, "a poll is not an exit");
            drop(work_exit);
            reaper.collect();
            assert_eq!(reaper.len(), 0);
            assert_eq!(state.payment_drops.load(Ordering::SeqCst), 1);
            // The original Scheduler reservation also retired; the full same
            // per-Pass envelope is available again without a second payer.
            drop(
                scheduler
                    .reserve(account, policy.scheduler.per_pass)
                    .unwrap(),
            );
        }
    }
}
