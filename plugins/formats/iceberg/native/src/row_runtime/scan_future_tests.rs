//! Include below the existing importer allocator observer. These test the
//! return-future subtotal only, not source/plan/metrics or whole-query funding.
use super::*;
use crate::row_runtime::scan_future::{ScanFailureSlot, future_bytes, paid_scan_future};
use datafusion::error::DataFusionError;
use prisena_plugin_sdk::query_funding::{FundingError, QueryPlanningOwner};
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Waker};
#[test]
fn scan_return_future_one_less_allocates_neither_zst_box_nor_polled_resource_error() {
    let task = datafusion::execution::TaskContext::default();
    for _ in 0..2 {
        let p = QueryPlanningOwner::admit(
            &task,
            QueryPlanningOwner::control_bytes().unwrap() + future_bytes() - 1,
        )
        .unwrap();
        let first = ScanFailureSlot::new();
        let invoked = AtomicBool::new(false);
        let (mut future, boxed) = observed(|| {
            paid_scan_future(&p, &first, || {
                invoked.store(true, Ordering::Release);
                panic!("refused native body must not run")
            })
        });
        assert_eq!((boxed.count, boxed.requested), (0, 0));
        assert!(!invoked.load(Ordering::Acquire));
        assert_eq!(first.first(), Some(FundingError::Capacity));
        let (output, polled) = observed(|| {
            future
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
        });
        assert_eq!((polled.count, polled.requested), (0, 0));
        let Poll::Ready(Err(DataFusionError::ResourcesExhausted(message))) = output else {
            panic!("typed resource refusal required");
        };
        assert_eq!((message.len(), message.capacity()), (0, 0));
        drop(future);
    }
}
#[test]
fn exact_original_p_precedes_return_future_box_and_payload_and_refunds_only_after_drop() {
    let task = datafusion::execution::TaskContext::default();
    let p = QueryPlanningOwner::admit(
        &task,
        QueryPlanningOwner::control_bytes().unwrap() + future_bytes(),
    )
    .unwrap();
    let first = ScanFailureSlot::new();
    let invoked = AtomicBool::new(false);
    // An existing fixture cause is created BEFORE observation; the callback's
    // own source/plan allocations are a separate actual caller invoice.
    let cause = DataFusionError::Execution("preexisting fixture cause".into());
    let (mut future, sample) = observed(|| {
        paid_scan_future(&p, &first, || {
            invoked.store(true, Ordering::Release);
            Err(cause)
        })
    });
    assert!(invoked.load(Ordering::Acquire));
    assert_eq!(sample.count, 1);
    assert_eq!(sample.requested, future_bytes());
    assert!(p.reserve(1).is_err());
    assert!(first.first().is_none());
    let (output, sample) = observed(|| {
        future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
    });
    assert_eq!((sample.count, sample.requested), (0, 0));
    assert!(matches!(
        output,
        Poll::Ready(Err(DataFusionError::Execution(_)))
    ));
    assert!(p.reserve(1).is_err());
    drop(future);
    assert!(p.reserve(future_bytes()).is_ok());
}
