//! Mechanism-only actual SDK W, official inline decoder and last-Arc lifetime.
//! The separate Host cases authenticate native held inputs/source/Task identity.
use super::super::query_validation::tests::{Requests, observed};
use super::*;
use deltalake_core::arrow::datatypes::{DataType, Field, Schema};
use deltalake_core::datafusion::prelude::SessionContext;
use prisena_delta::DeltaDvIdentity;
use prisena_plugin_sdk::blocking_source::{
    funded_blocking_batch_source, funded_source_execution_control_bytes,
};
use prisena_plugin_sdk::query_funding::QueryPlanningOwner;
use std::sync::Mutex;
struct NoFallback;
impl Engine for NoFallback {
    fn evaluation_handler(&self) -> Arc<dyn EvaluationHandler> {
        panic!("DV must not request evaluation")
    }
    fn storage_handler(&self) -> Arc<dyn StorageHandler> {
        panic!("DV must use the exact bytes facade")
    }
    fn json_handler(&self) -> Arc<dyn JsonHandler> {
        panic!("DV must not request JSON")
    }
    fn parquet_handler(&self) -> Arc<dyn ParquetHandler> {
        panic!("DV must not request Parquet")
    }
}
#[tokio::test]
async fn actual_decoder_q_minus_one_is_allocation_free_and_last_mask_alias_keeps_original_w() {
    const P: usize = 32 * 1024;
    for short in [true, false] {
        // These caller-paid fixtures precede the actual factory's observation.
        let current = SessionContext::new();
        let task = current.task_ctx();
        let pool = task.memory_pool().clone();
        let planning = QueryPlanningOwner::admit(&task, P).unwrap();
        let root = Url::parse("file:///tmp/original-inline-mechanism/").unwrap();
        let dv = DeltaDeletionVector {
            identity: DeltaDvIdentity {
                storage: DeltaDvStorage::Inline,
                path_or_inline: "^Bg9^0000000000".into(),
                offset: None,
            },
            size_in_bytes: 12,
            cardinality: 0,
            max_row_index: None,
        };
        let checkpoint: ScanCheckpoint = Arc::new(|| Ok(()));
        let mut check = Check(&checkpoint);
        let (summary, preflight_requests) = observed(|| {
            preflight::preflight_inline(
                &dv.identity.path_or_inline,
                12,
                0,
                0,
                preflight::Limits::default(),
                &mut check,
            )
            .unwrap()
        });
        assert_eq!(preflight_requests, Requests::default());
        let bridge_q = bridge_bytes(&root, &dv, None).unwrap();
        let decoder_q = decoder_bytes(summary).unwrap();
        let sdk = funded_source_execution_control_bytes().unwrap();
        let w = sdk + bridge_q + decoder_q - usize::from(short);
        type Answer = (Result<Arc<PaidMask>, Error>, Requests);
        let slot: Arc<Mutex<Option<Answer>>> = Arc::new(Mutex::new(None));
        let captured = slot.clone();
        let base: Arc<dyn Engine> = Arc::new(NoFallback);
        let schema = Arc::new(Schema::new(vec![Field::new("row", DataType::Int64, false)]));
        let source =
            funded_blocking_batch_source(schema, w, planning.clone(), move |_, _, working| {
                let bridge = working.reserve(bridge_q).unwrap();
                let input = DecodeInput {
                    dv: &dv,
                    allocation_rows: 0,
                    root: &root,
                    relative: None,
                    bytes: None,
                    base: base.clone(),
                };
                let measured = observed(|| decode_checked(input, summary, &working, bridge));
                *captured.lock().unwrap() = Some(measured);
                Ok(Box::new(std::iter::empty()))
            })
            .unwrap();
        let mut stream = source.execute(task.clone());
        assert!(
            std::future::poll_fn(|cx| stream.as_mut().poll_next(cx))
                .await
                .is_none()
        );
        source.drain.close_and_wait().await.unwrap();
        let (result, requests) = slot.lock().unwrap().take().expect("actual factory ran");
        drop(stream);
        drop(source);
        drop(planning);
        if short {
            assert!(matches!(
                result,
                Err(Error::Funding(FundingError::Capacity))
            ));
            assert_eq!(
                requests,
                Requests::default(),
                "q-1 refuses before decoder/engine/owner requests"
            );
            drop(result);
            assert_eq!(pool.reserved(), 0);
        } else {
            let mask = result.unwrap();
            assert!(mask.view().keep_mask.is_empty());
            assert!(mask.validate_complete(0).is_ok());
            assert!(mask.validate_complete(1).is_err());
            // This checks an independently source-derived bound, not authority
            // from observed<=q. Exact selected ABI/cohort still requires review.
            assert!(requests.count > 0);
            assert!(requests.bytes <= bridge_q + decoder_q, "{requests:?}");
            assert_eq!(pool.reserved(), P + w);
            let alias = mask.clone();
            drop(mask);
            assert_eq!(pool.reserved(), P + w);
            drop(alias);
            assert_eq!(pool.reserved(), 0);
        }
    }
}

#[test]
fn static_dv_quote_refusals_do_not_construct_an_owning_error() {
    let (errors, requests) = observed(|| {
        [
            add(usize::MAX, 1),
            mul(usize::MAX, 2),
            sum([usize::MAX, 1]),
            align8(usize::MAX),
            aggregate(usize::MAX, 0),
            vector_peak(usize::MAX / 2 + 1, usize::MAX),
        ]
    });
    assert_eq!(requests, Requests::default());
    for error in errors {
        assert_eq!(error, Err("DV quote arithmetic"));
    }
}

// Caller-owned probe setup is outside the measured native Box request. Its Drop
// observes the real pool while the original cause still owns its W receipts.
struct ErrorCauseDrop(Box<dyn Fn() + Send + Sync>);
impl std::fmt::Debug for ErrorCauseDrop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OriginalKernelCause")
    }
}
impl std::fmt::Display for ErrorCauseDrop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("original kernel cause")
    }
}
impl std::error::Error for ErrorCauseDrop {}
impl Drop for ErrorCauseDrop {
    fn drop(&mut self) {
        (self.0)();
    }
}
#[tokio::test]
async fn actual_decoder_error_box_is_prepaid_and_cause_drops_before_original_w() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    const P: usize = 32 * 1024;
    for short in [true, false] {
        let current = SessionContext::new();
        let task = current.task_ctx();
        let pool = task.memory_pool().clone();
        let planning = QueryPlanningOwner::admit(&task, P).unwrap();
        let at_cause_drop = Arc::new(AtomicUsize::new(0));
        let seen = at_cause_drop.clone();
        let same_pool = pool.clone();
        let original = delta_kernel::Error::GenericError {
            source: Box::new(ErrorCauseDrop(Box::new(move || {
                seen.store(same_pool.reserved(), Ordering::Release);
            }))),
        };
        let original = Mutex::new(Some(original));
        let q = kernel_failure_owner_bytes();
        let w = funded_source_execution_control_bytes().unwrap() + 1 + q - usize::from(short);
        let slot = Arc::new(Mutex::new(None));
        let captured = slot.clone();
        let schema = Arc::new(Schema::new(vec![Field::new("row", DataType::Int64, false)]));
        let source =
            funded_blocking_batch_source(schema, w, planning.clone(), move |_, _, working| {
                let bridge = working.reserve(1).unwrap();
                let cause = original.lock().unwrap().take().expect("one actual factory");
                let result = observed(|| {
                    working
                        .reserve(q)
                        .map(|fee| kernel_failure(cause, fee, bridge))
                });
                *captured.lock().unwrap() = Some(result);
                Ok(Box::new(std::iter::empty()))
            })
            .unwrap();
        let mut stream = source.execute(task.clone());
        assert!(
            std::future::poll_fn(|cx| stream.as_mut().poll_next(cx))
                .await
                .is_none()
        );
        source.drain.close_and_wait().await.unwrap();
        let (result, requests): (Result<Error, FundingError>, Requests) =
            slot.lock().unwrap().take().unwrap();
        drop(stream);
        drop(source);
        drop(planning);
        if short {
            assert!(matches!(result, Err(FundingError::Capacity)));
            assert_eq!(
                requests,
                Requests::default(),
                "q-1 must precede Box allocation"
            );
            drop(result);
            assert!(at_cause_drop.load(Ordering::Acquire) > 0);
        } else {
            let error = result.unwrap();
            assert_eq!(requests, Requests { count: 1, bytes: q });
            let cause = std::error::Error::source(&error).unwrap();
            let pointer = cause as *const dyn std::error::Error as *const () as *const u8;
            let original = cause
                .downcast_ref::<delta_kernel::Error>()
                .expect("same typed kernel cause");
            assert!(
                std::error::Error::source(original)
                    .unwrap()
                    .is::<ErrorCauseDrop>()
            );
            assert_eq!(error.to_string(), "Generic error: original kernel cause");
            // This caller-paid Arc only tests aliases of the same actual error;
            // production uses its existing first-error payment/Shared identity.
            let error = Arc::new(error);
            let alias = error.clone();
            assert_eq!(pool.reserved(), P + w);
            drop(error);
            assert_eq!(pool.reserved(), P + w);
            assert_eq!(at_cause_drop.load(Ordering::Acquire), 0);
            let (_, at_box_deallocation) =
                super::super::query_validation::tests::observed_deallocation(
                    pointer,
                    pool.as_ref(),
                    || drop(alias),
                );
            assert_eq!(
                at_box_deallocation,
                Some(P + w),
                "the actual kernel Box must deallocate before original W refunds"
            );
            assert_eq!(
                at_cause_drop.load(Ordering::Acquire),
                P + w,
                "kernel payload must drop before either original receipt"
            );
        }
        assert_eq!(pool.reserved(), 0);
    }
}
