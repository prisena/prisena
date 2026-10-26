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
