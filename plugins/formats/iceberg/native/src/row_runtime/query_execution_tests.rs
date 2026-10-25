//! Actual private one-use validation helper, under original P. It creates no
//! Query/source grant and does not replace the genuine ordinary Host fixture.
use super::*;
use crate::row_runtime::query_execution::{prepaid_validation, take_validation, validation_bytes};
use prisena_plugin_sdk::query_funding::QueryPlanningOwner;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
struct ValidationProbe {
    polls: Arc<AtomicUsize>,
    drops: Arc<AtomicUsize>,
}
impl Drop for ValidationProbe {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::AcqRel);
    }
}
impl Future for ValidationProbe {
    type Output = Result<(), prisena_format_worker_runtime::AdapterFailure>;
    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        self.polls.fetch_add(1, Ordering::AcqRel);
        Poll::Ready(Ok(()))
    }
}
#[test]
fn final_validation_prepaid_exact_box_refuses_one_less_before_allocation_and_repeated_take_is_internal_invariant()
 {
    for short in [true, false] {
        let task = datafusion::execution::TaskContext::default();
        let polls = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let future = ValidationProbe {
            polls: polls.clone(),
            drops: drops.clone(),
        };
        let q = validation_bytes(&future);
        // Same source-qualified cold std::Mutex request as the actual
        // CheckedQuery constructor. No unrelated source allowance is inferred.
        let mutex_bytes = if short { 0 } else { 64 };
        let p = QueryPlanningOwner::admit(
            &task,
            QueryPlanningOwner::control_bytes().unwrap() + q + mutex_bytes - usize::from(short),
        )
        .unwrap();
        let (future, sample) = observed(|| prepaid_validation(&p, future));
        if short {
            assert!(future.is_err());
            assert_eq!((sample.count, sample.requested), (0, 0));
            assert_eq!(polls.load(Ordering::Acquire), 0);
            assert_eq!(drops.load(Ordering::Acquire), 1);
            drop(future);
        } else {
            assert_eq!((sample.count, sample.requested), (1, q));
            let mutex_payment = p.reserve(mutex_bytes).unwrap();
            let slot = Mutex::new(Some(future.unwrap()));
            let (_, cold) = observed(|| drop(slot.lock().unwrap()));
            assert_eq!((cold.count, cold.requested), (1, mutex_bytes));
            let (mut actual, take) = observed(|| take_validation(&slot));
            assert_eq!((take.count, take.requested), (0, 0));
            assert!(p.reserve(1).is_err());
            // The real Worker calls exactly once (query_engine's successful
            // drain validation site). Repeating this PRIVATE guard constraint
            // cannot create another future/source registration or return Ok.
            let repeated = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = take_validation(&slot);
            }));
            assert!(repeated.is_err());
            assert_eq!(polls.load(Ordering::Acquire), 0);
            assert_eq!(drops.load(Ordering::Acquire), 0);
            assert!(p.reserve(1).is_err());
            let (outcome, poll) = observed(|| {
                actual
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
            });
            assert!(matches!(outcome, Poll::Ready(Ok(()))));
            assert_eq!((poll.count, poll.requested), (0, 0));
            assert!(
                p.reserve(1).is_err(),
                "Box lifetime is independent of Future Ready"
            );
            drop(actual);
            assert_eq!(polls.load(Ordering::Acquire), 1);
            assert_eq!(drops.load(Ordering::Acquire), 1);
            assert!(p.reserve(q).is_ok());
            drop(slot);
            drop(mutex_payment);
        }
        drop(p);
        assert_eq!(task.memory_pool().reserved(), 0);
    }
}
