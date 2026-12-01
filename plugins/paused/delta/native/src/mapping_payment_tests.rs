//! Actual SDK W subdivisions for the official plan constructor. Caller setup
//! precedes observation; this does not certify whole C/Query/physical rows.
use super::super::query_validation::tests::{Requests, observed};
use super::*;
use deltalake_core::arrow::array::Int64Array;
use deltalake_core::arrow::datatypes::{Field, Schema};
use deltalake_core::arrow::record_batch::RecordBatch;
use deltalake_core::datafusion::prelude::SessionContext;
use deltalake_core::parquet::arrow::{
    ArrowWriter,
    arrow_reader::{ArrowReaderMetadata, ArrowReaderOptions},
    arrow_writer::ArrowWriterOptions,
};
use prisena_plugin_sdk::{
    blocking_source::{funded_blocking_batch_source, funded_source_execution_control_bytes},
    query_funding::{FundingError, QueryPlanningOwner},
};
use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
fn fixture(with_id: bool, name: &str) -> (SchemaRef, ArrowReaderMetadata) {
    let target = delta_kernel::schema::StructField::not_null("col-v", KernelType::LONG)
        .with_metadata([
            ("delta.columnMapping.id", MetadataValue::Number(1)),
            (
                "delta.columnMapping.physicalName",
                MetadataValue::String("col-v".into()),
            ),
            ("parquet.field.id", MetadataValue::Number(1)),
        ]);
    let requested = Arc::new(StructType::try_new(vec![target]).unwrap());
    let field = Field::new(name, DataType::Int64, false);
    let field = if with_id {
        field.with_metadata(HashMap::from([("PARQUET:field_id".into(), "1".into())]))
    } else {
        field
    };
    let file = Arc::new(Schema::new(vec![field]));
    let raw =
        RecordBatch::try_new(file.clone(), vec![Arc::new(Int64Array::from(vec![7, 9]))]).unwrap();
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new_with_options(
        &mut bytes,
        file,
        ArrowWriterOptions::new().with_skip_arrow_metadata(true),
    )
    .unwrap();
    writer.write(&raw).unwrap();
    writer.close().unwrap();
    let metadata = ArrowReaderMetadata::load(
        &bytes::Bytes::from(bytes),
        ArrowReaderOptions::new().with_skip_arrow_metadata(true),
    )
    .unwrap();
    (requested, metadata)
}
struct PaidPlan {
    _reorder: Vec<ReorderIndex>,
    _metadata: ArrowReaderMetadata,
    _fee: WorkingLease,
    _owner_fee: WorkingLease,
}
#[tokio::test]
async fn actual_plan_q_minus_one_stops_before_allocation_and_original_w_lives_to_last_owner() {
    for short in [true, false] {
        let (requested, metadata) = fixture(true, "different_actual_name");
        identity(&requested, &metadata, Mode::Id).unwrap();
        let q = super::super::mapping_quote::plan(&requested, &metadata)
            .unwrap()
            .total()
            .unwrap();
        let owner = native_layout::arc_bytes::<PaidPlan>().unwrap();
        let context = SessionContext::new();
        let task = context.task_ctx();
        let pool = task.memory_pool().clone();
        let p = QueryPlanningOwner::admit(&task, 256 * 1024).unwrap();
        let slot = Arc::new(Mutex::new(None));
        let answer = slot.clone();
        // Caller setup warms this fixture-only lock and borrows the schema.
        // The Fn factory takes the original metadata once, never clones it.
        let metadata = Mutex::new(Some(metadata));
        let output_schema = metadata.lock().unwrap().as_ref().unwrap().schema().clone();
        let invocations = Arc::new(AtomicUsize::new(0));
        let actual_invocations = invocations.clone();
        let source = funded_blocking_batch_source(
            output_schema,
            funded_source_execution_control_bytes().unwrap() + owner + q - usize::from(short),
            p.clone(),
            move |_, _, working| {
                assert_eq!(
                    actual_invocations.fetch_add(1, Ordering::AcqRel),
                    0,
                    "this actual source execution invokes its fixture factory once"
                );
                let owner_fee = working.reserve(owner).unwrap();
                let (fee, requests) = observed(|| working.reserve(q));
                assert_eq!(requests, Requests::default());
                let result = match fee {
                    Err(_) => {
                        assert!(short);
                        None
                    }
                    Ok(fee) => {
                        assert!(!short);
                        let metadata = metadata
                            .lock()
                            .unwrap()
                            .take()
                            .expect("the one real factory takes the original metadata");
                        let ((ordering, mask), actual) =
                            observed(|| parquet_read_plan(&requested, &metadata).unwrap());
                        assert!(actual.count > 0);
                        assert!(actual.bytes <= q, "actual {} > source q {q}", actual.bytes);
                        assert!(mask.is_none());
                        Some(Arc::new(PaidPlan {
                            _reorder: ordering,
                            _metadata: metadata,
                            _fee: fee,
                            _owner_fee: owner_fee,
                        }))
                    }
                };
                *answer.lock().unwrap() = Some(result);
                Ok(Box::new(std::iter::empty()))
            },
        )
        .unwrap();
        let mut stream = source.execute(task.clone());
        assert!(
            std::future::poll_fn(|cx| stream.as_mut().poll_next(cx))
                .await
                .is_none()
        );
        source.drain.close_and_wait().await.unwrap();
        assert_eq!(invocations.load(Ordering::Acquire), 1);
        let result = slot.lock().unwrap().take().unwrap();
        drop(stream);
        drop(source);
        drop(p);
        if let Some(owner) = result {
            assert!(pool.reserved() > 0);
            let last = owner.clone();
            drop(owner);
            assert!(pool.reserved() > 0);
            drop(last);
        }
        assert_eq!(pool.reserved(), 0);
    }
}
#[test]
fn actual_metadata_id_precedence_name_fallback_and_missing_id_refusal() {
    let (requested, metadata) = fixture(true, "different_actual_name");
    assert!(identity(&requested, &metadata, Mode::Id).is_ok());
    assert!(identity(&requested, &metadata, Mode::Name).is_err()); // Same ID/different physical name cannot be overwritten.
    let (_, actual) = fixture(false, "col-v");
    assert!(identity(&requested, &actual, Mode::Id).is_err());
    assert!(identity(&requested, &actual, Mode::Name).is_ok());
}

fn constructor_input() -> native_layout::ReconciledInputLayout {
    native_layout::ReconciledInputLayout {
        fields: 1,
        field_name_bytes: 1,
        active_adds: 0,
        recipe_members: 1,
        schema_json_bytes: 512,
        source_string_bytes: 512,
        map_entries: 0,
        partition_entries: 0,
        tag_entries: 0,
        path_bytes: 0,
        stats_bytes: 0,
        partition_key_bytes: 0,
        partition_value_bytes: 0,
        tag_key_bytes: 0,
        tag_value_bytes: 0,
        partition_columns: 0,
        root_url_bytes: 32,
        recipe_path_bytes: 36,
    }
}
#[test]
fn actual_failed_number_formatter_63_64_byte_requests_have_own_source_term() {
    for length in [63, 64] {
        let name = "x".repeat(length);
        let parts = constructor_input()
            .mapped_constructor_parts(native_layout::MappedInputLayout {
                physical_name_bytes: length,
                id_digits: 1,
                logical_lowercase_growth: 0,
            })
            .unwrap();
        let (cause, actual) = observed(|| {
            <serde_json::Error as serde::de::Error>::invalid_type(
                serde::de::Unexpected::Str(&name),
                &"i64",
            )
        });
        assert!(
            actual.bytes <= parts.failed_number_attempts,
            "formatter {} > source {}",
            actual.bytes,
            parts.failed_number_attempts
        );
        assert!(cause.to_string().contains(&name));
    }
}
#[test]
fn unicode_lowercase_growth_and_duplicate_guard_are_allocation_free_before_constructor() {
    for name in ["İ", "İİİ", "ΟΣ", "Σ", "quoted 名称"] {
        let (growth, quote) = observed(|| lowercase_growth(name).unwrap());
        assert_eq!(quote, Requests::default());
        let (lower, actual) = observed(|| name.to_lowercase());
        assert!(
            actual.bytes <= name.len() + growth,
            "{name}: {} > {}",
            actual.bytes,
            name.len() + growth
        );
        assert!(!lower.is_empty());
    }
    let (duplicate, quote) = observed(|| logical_names_overlap("İ", "i\u{307}"));
    assert!(duplicate);
    assert_eq!(quote, Requests::default());
    assert!(logical_names_overlap("ΟΣ", "ος"));
}

#[test]
fn actual_partition_only_output_metadata_quote_does_not_depend_on_input_cm_fields() {
    // This is the real source shape for a mapped partition-only projection:
    // only the synthetic ID in the outgoing source schema; original Delta
    // transform generates the nullable String partition and logical metadata.
    let input = Schema::new(vec![Field::new(
        "__delta_rs_path",
        DataType::Dictionary(Box::new(DataType::UInt16), Box::new(DataType::Utf8)),
        false,
    )]);
    assert!(
        input
            .fields()
            .iter()
            .all(|field| field.metadata().is_empty())
    );
    let output = Schema::new(vec![
        Field::new("region", DataType::Utf8, true).with_metadata(HashMap::from([
            ("delta.columnMapping.id".into(), "2".into()),
            (
                "delta.columnMapping.physicalName".into(),
                "col-region".into(),
            ),
        ])),
    ]);
    let (quote, requests) = observed(|| projection_metadata(&output).unwrap());
    assert_eq!(requests, Requests::default());
    // Numeric serialization alone has a genuine128-byte initial request;
    // both independent metadata maps/keys/value additionally need payment.
    assert!(quote > 128);
    let empty_schema = Schema::empty();
    let (empty, requests) = observed(|| projection_metadata(&empty_schema).unwrap());
    assert_eq!(requests, Requests::default());
    assert_eq!(empty, 0); // COUNT has no target metadata to materialize.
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
async fn actual_mapping_error_box_is_prepaid_and_cause_drops_before_original_w() {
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
        let q = super::super::range_reader::mapping_failure_owner_bytes();
        let w = funded_source_execution_control_bytes().unwrap() + q - usize::from(short);
        let slot = Arc::new(Mutex::new(None));
        let captured = slot.clone();
        let schema = Arc::new(Schema::new(vec![Field::new("row", DataType::Int64, false)]));
        let source =
            funded_blocking_batch_source(schema, w, planning.clone(), move |_, _, working| {
                let cause = original.lock().unwrap().take().expect("one actual factory");
                let result = observed(|| working.reserve(q).map(|fee| paid(cause, fee)));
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
        let (result, requests): (Result<RangeError, FundingError>, Requests) =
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

#[test]
fn plan_and_batch_each_quote_the_actual_mapping_failure_box_separately() {
    let (requested, metadata) = fixture(true, "col-v");
    let raw = RecordBatch::try_new(
        metadata.schema().clone(),
        vec![Arc::new(Int64Array::from(vec![7, 9]))],
    )
    .unwrap();
    let ((plan, batch), requests) = observed(|| {
        (
            super::super::mapping_quote::plan(&requested, &metadata).unwrap(),
            super::super::mapping_quote::batch(&requested, &raw).unwrap(),
        )
    });
    assert_eq!(requests, Requests::default());
    let exact = super::super::range_reader::mapping_failure_owner_bytes();
    assert_eq!(plan.error_owner, exact);
    assert_eq!(batch.error_owner, exact);
    assert!(plan.total().unwrap() >= exact);
    assert!(batch.total().unwrap() >= exact);
}
