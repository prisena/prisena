//! CR-4: native rejection ownership, with no source IO or real credentials.
use super::*;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Default)]
struct WorkState {
    exited: AtomicBool,
    rejections: AtomicUsize,
    grant_drops: AtomicUsize,
    payment_drops: AtomicUsize,
}
struct WorkGuard(Arc<WorkState>);
impl Drop for WorkGuard {
    fn drop(&mut self) {
        self.0.exited.store(true, Ordering::SeqCst);
    }
}
struct Grant {
    state: Arc<WorkState>,
    // Grants remain Send, not necessarily Sync, under the static policy.
    _not_sync: Cell<u8>,
}
impl Drop for Grant {
    fn drop(&mut self) {
        self.state.grant_drops.fetch_add(1, Ordering::SeqCst);
    }
}
struct Payment(Arc<WorkState>);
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
struct RejectedWork {
    state: Arc<WorkState>,
    reservations: Box<dyn RetainedOwnership>,
}
impl RetainedOwnership for RejectedWork {
    fn live_resources(&self) -> LiveResources {
        if self.state.exited.load(Ordering::SeqCst) {
            LiveResources::default()
        } else {
            LiveResources {
                tasks: 1,
                ..self.reservations.live_resources()
            }
        }
    }
}
fn reject_work(
    grant: Grant,
    reservations: Box<dyn RetainedOwnership>,
) -> Option<Box<dyn RetainedOwnership>> {
    grant.state.rejections.fetch_add(1, Ordering::SeqCst);
    let state = Arc::clone(&grant.state);
    drop(grant);
    Some(Box::new(RejectedWork {
        state,
        reservations,
    }))
}
fn prepared(state: &Arc<WorkState>) -> Prepared<Grant> {
    let mut request = super::tests::fixture_preparation_request(7);
    request.binding = Some(BindingRevision {
        connection: "fictional.connection".into(),
        revision: "fictional.revision".into(),
        binding: "fictional.binding".into(),
        endpoint: "fictional.endpoint".into(),
        trust_epoch: 1,
    });
    Prepared {
        request,
        started_at: Tick(100),
        generation: Some(Generation {
            id: GenerationId(3),
            expires: Some(Tick(30_000)),
        }),
        grant: Grant {
            state: Arc::clone(state),
            _not_sync: Cell::new(0),
        },
        reservations: Box::new(Payment(Arc::clone(state))),
        preparation_cost: WorkCost {
            authentications: 1,
            source_bytes: 12,
            ..WorkCost::default()
        },
        reject_grant: reject_work,
    }
}

#[test]
fn cr4_every_rejection_keeps_the_original_cost_and_unexited_owner() {
    for case in 0..3 {
        let state = Arc::new(WorkState::default());
        let work = WorkGuard(Arc::clone(&state));
        let mut ready = prepared(&state);
        let expected_binding = ready.request.binding.clone();
        let expected_cost = ready.preparation_cost;
        let error = match case {
            0 => {
                ready.started_at = Tick(u64::MAX);
                ready.into_operation().err().unwrap()
            }
            1 => {
                ready.request.cleanup.grace = Duration::MAX;
                ready.into_operation().err().unwrap()
            }
            _ => ready
                .into_operation()
                .unwrap()
                .reject(failure(BrowserErrorCode::Revoked)),
        };
        assert_eq!(error.operation, OperationId(7));
        assert_eq!(error.binding, expected_binding);
        assert_eq!(error.cost, expected_cost);
        assert_eq!(state.rejections.load(Ordering::SeqCst), 1);
        assert_eq!(state.grant_drops.load(Ordering::SeqCst), 1);
        let retained = error.retained.expect("unexited work must remain visible");
        assert_eq!(retained.live_resources().tasks, 1);
        assert_eq!(retained.live_resources().permits, 1);
        assert_eq!(state.payment_drops.load(Ordering::SeqCst), 0);
        drop(work);
        assert_eq!(retained.live_resources(), LiveResources::default());
        drop(retained);
        assert_eq!(state.payment_drops.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn cr4_success_and_raw_drop_do_not_invoke_or_fabricate_rejection() {
    for case in 0..3 {
        let state = Arc::new(WorkState::default());
        let ready = prepared(&state);
        match case {
            0 => drop(ready),
            1 => drop(ready.into_operation().unwrap()),
            _ => {
                let operation = ready.into_operation().unwrap();
                let (slice, grant, reservations, cost) = operation.into_parts();
                assert_eq!(slice.id, OperationId(7));
                assert_eq!(slice.deadline, Tick(15_100));
                assert_eq!(slice.generation.unwrap().id, GenerationId(3));
                assert_eq!(cost.authentications, 1);
                assert_eq!(state.grant_drops.load(Ordering::SeqCst), 0);
                assert_eq!(state.payment_drops.load(Ordering::SeqCst), 0);
                drop((grant, reservations));
            }
        }
        // A raw Drop creates no failure/report. Sources remain responsible for
        // their private stop/retirement fallback; only explicit rejection calls
        // the policy and hands cleanup ownership to the Core.
        assert_eq!(state.rejections.load(Ordering::SeqCst), 0);
        assert_eq!(state.grant_drops.load(Ordering::SeqCst), 1);
        assert_eq!(state.payment_drops.load(Ordering::SeqCst), 1);
    }
}
