//! Include below ocf_import/tests.rs's existing System observer, not a second
//! global allocator. Fixtures/runtime/test channels precede observation. These
//! tests exercise actual SDK original W, not native factory/source admission.
use super::observed;
use crate::row_runtime::transform_quote::*;
use datafusion::arrow::array::{
    ArrayRef, BooleanArray, Float64Array, Int32Array, Int64Array, RecordBatch, StringArray,
};
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::execution::config::SessionConfig;
use datafusion::execution::context::SessionContext;
use datafusion::execution::memory_pool::{GreedyMemoryPool, MemoryPool};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use futures_util::StreamExt;
use iceberg::arrow::{
    CheckedPositionControl, CheckedPositionIndex, CheckedPositionRequest, CheckedPositions,
    CheckedWorkOwner,
};
use prisena_plugin_sdk::blocking_source::{
    funded_blocking_batch_source, funded_source_declaration_bytes,
    funded_source_execution_control_bytes,
};
use prisena_plugin_sdk::query_funding::{FundingError, QueryPlanningOwner, QueryWorkingOwner};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

fn schema() -> SchemaRef {
    Arc::new(Schema::new(vec![
        Field::new("b", DataType::Boolean, true),
        Field::new("i", DataType::Int32, true),
        Field::new("l", DataType::Int64, true),
        Field::new("d", DataType::Float64, true),
        Field::new("s", DataType::Utf8, true),
    ]))
}
fn fixture(rows: usize, nulls: bool) -> RecordBatch {
    let columns: Vec<ArrayRef> = vec![
        Arc::new(BooleanArray::from(
            (0..rows)
                .map(|i| (!nulls).then_some(i % 2 == 0))
                .collect::<Vec<_>>(),
        )),
        Arc::new(Int32Array::from(
            (0..rows)
                .map(|i| (!nulls).then_some(i as i32))
                .collect::<Vec<_>>(),
        )),
        Arc::new(Int64Array::from(
            (0..rows)
                .map(|i| (!nulls).then_some(i as i64))
                .collect::<Vec<_>>(),
        )),
        Arc::new(Float64Array::from(
            (0..rows)
                .map(|i| (!nulls).then_some(i as f64))
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            (0..rows)
                .map(|_| (!nulls).then_some("same scalar string"))
                .collect::<Vec<_>>(),
        )),
    ];
    RecordBatch::try_new(schema(), columns).unwrap()
}
fn declaration<F>(_: &F) -> usize {
    funded_source_declaration_bytes::<F>().unwrap()
}
/// Fn3 has the same SDK original W subdivision as Fn4; it avoids introducing a
/// test source grant. Fn4 exact-Task/source/native tests remain separate gates.
async fn in_original_w<
    T: Send + 'static,
    F: Fn(&QueryWorkingOwner) -> T + Send + Sync + 'static,
>(
    free: usize,
    f: F,
) -> (T, Arc<dyn MemoryPool>, usize) {
    let (sender, receiver) = std::sync::mpsc::channel();
    let factory = move |_: usize,
                        _: prisena_plugin_sdk::blocking_source::ScanCheckpoint,
                        original: QueryWorkingOwner| {
        sender.send(f(&original)).map_err(|_| {
            datafusion::error::DataFusionError::Execution("test receiver dropped".to_string())
        })?;
        Ok(Box::new(std::iter::empty()) as prisena_plugin_sdk::blocking_source::BlockingBatches)
    };
    let p = QueryPlanningOwner::control_bytes().unwrap() + declaration(&factory);
    let w = funded_source_execution_control_bytes().unwrap() + free;
    let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(p + w));
    let runtime = RuntimeEnvBuilder::new()
        .with_memory_pool(pool.clone())
        .build_arc()
        .unwrap();
    let context = SessionContext::new_with_config_rt(SessionConfig::new(), runtime);
    let planning = QueryPlanningOwner::admit(&context.task_ctx(), p).unwrap();
    let source = funded_blocking_batch_source(schema(), w, planning.clone(), factory).unwrap();
    let mut stream = source.execute(context.task_ctx());
    assert!(stream.next().await.is_none());
    source.drain.close_and_wait().await.unwrap();
    let result = receiver
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    drop(stream);
    drop(source);
    drop(planning);
    drop(context);
    (result, pool, p + w)
}
struct DropProbe(Arc<AtomicUsize>);
impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn forwarding_q_and_q_minus_one_use_original_w_before_any_new_constructor() {
    for short in [true, false] {
        let output = fixture(4, false);
        let input = fixture(4, false);
        let (q, sample) = observed(|| forwarding_bytes::<()>(&output).unwrap());
        assert_eq!(sample.count, 0);
        assert_eq!(sample.requested, 0);
        let slot = Mutex::new(Some((output, input)));
        let ((result, sample), pool, total) = in_original_w(q - usize::from(short), move |owner| {
            let (output, input) = slot.lock().unwrap().take().unwrap();
            observed(|| forward(output, input, (), owner))
        })
        .await;
        if short {
            assert!(matches!(
                result,
                Err(ForwardRefusal {
                    reason: ForwardReason::Funding(FundingError::Capacity),
                    ..
                })
            ));
            assert_eq!(sample.count, 0);
            assert_eq!(sample.requested, 0);
            assert_eq!(pool.reserved(), 0);
        } else {
            let batch = result.unwrap();
            // A corroborating exact-artifact check, never the source formula.
            assert!(
                sample.requested <= q,
                "requested {} quote {q}",
                sample.requested
            );
            assert_eq!(pool.reserved(), total);
            let buffer = batch.column(0).to_data().buffers()[0].clone();
            drop(batch);
            assert_eq!(pool.reserved(), total);
            drop(buffer);
            assert_eq!(pool.reserved(), 0);
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_scalar_value_offset_null_empty_and_slice_alias_keeps_original_work_and_input_owner()
{
    for (rows, nulls) in [(4, false), (4, true), (0, false), (0, true)] {
        // ALL output columns differ from the input allocation.
        for column in 0..5 {
            let output = fixture(rows, nulls);
            let input = fixture(4, false);
            let dropped = Arc::new(AtomicUsize::new(0));
            let hold = DropProbe(dropped.clone());
            let q = forwarding_bytes::<DropProbe>(&output).unwrap();
            let slot = Mutex::new(Some((output, input, hold)));
            let (batch, pool, total) = in_original_w(q, move |owner| {
                let (output, input, hold) = slot.lock().unwrap().take().unwrap();
                forward(output, input, hold, owner).unwrap()
            })
            .await;
            let sliced = batch.column(column).slice(0, 0);
            let data = batch.column(column).to_data();
            let value = data.buffers()[0].clone();
            let null = data.nulls().map(|n| n.buffer().clone());
            let utf8_value = (column == 4).then(|| data.buffers()[1].clone());
            drop(data);
            drop(batch);
            assert_eq!(dropped.load(Ordering::SeqCst), 0);
            assert_eq!(pool.reserved(), total);
            drop(value);
            drop(utf8_value);
            drop(null);
            assert_eq!(dropped.load(Ordering::SeqCst), 0);
            assert_eq!(pool.reserved(), total);
            drop(sliced);
            assert_eq!(dropped.load(Ordering::SeqCst), 1);
            assert_eq!(pool.reserved(), 0);
        }
    }
}

struct FixturePositionControl;
impl CheckedPositionControl for FixturePositionControl {
    fn before_positions(&self, r: CheckedPositionRequest<'_>) -> iceberg::Result<CheckedWorkOwner> {
        assert!(r.storage_bytes().is_some());
        Ok(Arc::new(()))
    }
    fn before_position_batch(&self, _: &RecordBatch) -> iceberg::Result<CheckedWorkOwner> {
        panic!("not used by quote fixture")
    }
    fn filter_positions(
        &self,
        _: RecordBatch,
        _: u64,
        _: Arc<CheckedPositions>,
        _: CheckedWorkOwner,
    ) -> iceberg::Result<RecordBatch> {
        panic!("not used by quote fixture")
    }
    fn own_position_error(&self, e: iceberg::Error, _: CheckedWorkOwner) -> iceberg::Error {
        e
    }
    fn position_refusal(&self) -> iceberg::Error {
        panic!("finite quote fixture")
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sorted_index_and_official_position_filter_have_prior_q_minus_one_and_original_ordinal_semantics()
 {
    for (rows, nulls) in [(4, false), (4, true), (0, false)] {
        for short in [true, false] {
            let input = fixture(rows, nulls);
            let empty = CheckedPositionIndex::empty(&FixturePositionControl).unwrap();
            let positions = [101, 103, i64::MAX as u64];
            let path = "data/original";
            let q0 = positions_bytes::<()>(CheckedPositionRequest::Empty).unwrap();
            let q1 = positions_bytes::<()>(CheckedPositionRequest::Merge {
                before: &empty,
                path,
                positions: &positions,
            })
            .unwrap();
            let q2 = position_filter_bytes::<()>(&input).unwrap();
            let slot = Mutex::new(Some(input));
            // Fixture denial allocated BEFORE source admission. Runtime failures
            // themselves keep the original FundingError type with no late Box.
            let denial = Arc::new(FundingError::Capacity);
            let test_hold = Arc::new(());
            let schema_owner: CheckedWorkOwner = Arc::new(());
            let ((result, sample), pool, total) =
                in_original_w(q0 + q1 + q2 - usize::from(short), move |owner| {
                    let denial = denial.clone();
                    let control =
                        PositionControl::new(owner.clone(), test_hold.clone(), move |e| {
                            assert_eq!(e, FundingError::Capacity);
                            iceberg::Error::from_shared_source(
                                iceberg::ErrorKind::PreconditionFailed,
                                denial.clone(),
                            )
                        });
                    let initial = CheckedPositionIndex::empty(&control).unwrap();
                    let merged = initial.merge(path, &positions, &control).unwrap();
                    let input = slot.lock().unwrap().take().unwrap();
                    let answer = observed(|| {
                        control.filter_position_batch(
                            input,
                            100,
                            merged.get(path).unwrap(),
                            schema_owner.clone(),
                        )
                    });
                    drop(initial);
                    drop(merged);
                    answer
                })
                .await;
            if short {
                assert!(result.is_err());
                assert_eq!(sample.count, 0);
                drop(result);
                assert_eq!(pool.reserved(), 0);
            } else {
                let batch = result.unwrap();
                assert_eq!(batch.num_rows(), rows.saturating_sub(2));
                if rows > 0 && !nulls {
                    let values = batch
                        .column(2)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap();
                    assert_eq!(values.values().as_ref(), &[0, 2]);
                }
                assert!(sample.requested <= q2);
                assert_eq!(pool.reserved(), total);
                let value = batch.column(4).to_data().buffers()[1].clone();
                drop(batch);
                assert_eq!(pool.reserved(), total);
                drop(value);
                assert_eq!(pool.reserved(), 0);
            }
        }
    }
}

#[derive(Debug)]
struct OriginalCause;
impl std::fmt::Display for OriginalCause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("original typed test cause")
    }
}
impl std::error::Error for OriginalCause {}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn prepaid_first_error_preserves_actual_typed_cause_and_original_work_to_last_drop() {
    for short in [true, false] {
        let q = first_error_bytes::<DropProbe>().unwrap();
        let dropped = Arc::new(AtomicUsize::new(0));
        let hold = DropProbe(dropped.clone());
        let cause = iceberg::Error::from_shared_source(
            iceberg::ErrorKind::DataInvalid,
            Arc::new(OriginalCause),
        );
        let slot = Mutex::new(Some((cause, hold)));
        let ((result, reservation_sample, constructor_sample), pool, total) =
            in_original_w(q - usize::from(short), move |owner| {
                let (reservation, reservation_sample) =
                    observed(|| reserve_first_error::<DropProbe>(owner));
                match reservation {
                    Ok(reservation) => {
                        let (cause, hold) = slot.lock().unwrap().take().unwrap();
                        let (error, constructor_sample) =
                            observed(|| reservation.own_retained(cause, hold));
                        (Ok(error), reservation_sample, constructor_sample)
                    }
                    Err(reason) => (Err(reason), reservation_sample, super::Requests::default()),
                }
            })
            .await;
        assert_eq!(reservation_sample.count, 0);
        if short {
            assert!(matches!(
                result,
                Err(ForwardReason::Funding(FundingError::Capacity))
            ));
            assert_eq!(constructor_sample.count, 0);
            assert_eq!(pool.reserved(), 0);
            assert_eq!(dropped.load(Ordering::SeqCst), 1);
        } else {
            let error = result.unwrap();
            assert!(constructor_sample.requested <= q);
            assert_eq!(pool.reserved(), total);
            assert_eq!(dropped.load(Ordering::SeqCst), 0);
            let mut at = std::error::Error::source(&error);
            let mut found = false;
            while let Some(cause) = at {
                if cause.downcast_ref::<OriginalCause>().is_some() {
                    found = true;
                    break;
                }
                at = cause.source();
            }
            assert!(found);
            drop(error);
            assert_eq!(dropped.load(Ordering::SeqCst), 1);
            assert_eq!(pool.reserved(), 0);
        }
    }
}

use iceberg::arrow::CheckedProcessingControl;
#[derive(Debug)]
struct FixtureIdentityRefusal(IdentityRefusal);
impl std::fmt::Display for FixtureIdentityRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.0)
    }
}
impl std::error::Error for FixtureIdentityRefusal {}
fn refusal_table() -> [Arc<FixtureIdentityRefusal>; 9] {
    [
        IdentityRefusal::Funding(FundingError::ResourceContext),
        IdentityRefusal::Funding(FundingError::Capacity),
        IdentityRefusal::Funding(FundingError::Arithmetic),
        IdentityRefusal::Funding(FundingError::Accounting),
        IdentityRefusal::Funding(FundingError::ControlStorage),
        IdentityRefusal::Funding(FundingError::Platform),
        IdentityRefusal::Profile,
        IdentityRefusal::Owner,
        IdentityRefusal::Repeated,
    ]
    .map(|r| Arc::new(FixtureIdentityRefusal(r)))
}
fn identity_quote<H, R>(_: &Arc<H>, _: &R) -> usize {
    identity_control_bytes::<H, R>().unwrap()
}
fn refusal_index(r: IdentityRefusal) -> usize {
    match r {
        IdentityRefusal::Funding(FundingError::ResourceContext) => 0,
        IdentityRefusal::Funding(FundingError::Capacity) => 1,
        IdentityRefusal::Funding(FundingError::Arithmetic) => 2,
        IdentityRefusal::Funding(FundingError::Accounting) => 3,
        IdentityRefusal::Funding(FundingError::ControlStorage) => 4,
        IdentityRefusal::Funding(FundingError::Platform) => 5,
        IdentityRefusal::Profile => 6,
        IdentityRefusal::Owner => 7,
        IdentityRefusal::Repeated => 8,
    }
}
enum IdentityStageResult<C> {
    Control(Result<Arc<C>, FundingError>),
    Reader(iceberg::Result<(Arc<C>, CheckedWorkOwner)>),
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_identity_control_and_reader_scopes_refuse_q_minus_one_before_constructor() {
    for (reader_stage, short) in [(false, true), (false, false), (true, true), (true, false)] {
        let hold = Arc::new(());
        let expected = schema();
        let refusals = refusal_table();
        let refuse = move |r| {
            iceberg::Error::from_shared_source(
                iceberg::ErrorKind::PreconditionFailed,
                refusals[refusal_index(r)].clone(),
            )
        };
        let control_q = identity_quote(&hold, &refuse);
        let layouts = iceberg::arrow::checked_reader_layouts();
        let reader_q =
            reader_startup_bytes(layouts).unwrap() + identity_receipt_bytes::<()>().unwrap();
        let free = control_q + if reader_stage { reader_q } else { 0 };
        let slot = Mutex::new(Some((hold, expected, refuse)));
        let ((result, sample), pool, total) =
            in_original_w(free - usize::from(short), move |original| {
                let (hold, expected, refuse) = slot.lock().unwrap().take().unwrap();
                if reader_stage {
                    let control =
                        IdentityControl::new(original.clone(), expected, hold, refuse).unwrap();
                    let (result, sample) = observed(|| control.before_reader(layouts));
                    (
                        IdentityStageResult::Reader(result.map(|owner| (control, owner))),
                        sample,
                    )
                } else {
                    let (result, sample) =
                        observed(|| IdentityControl::new(original.clone(), expected, hold, refuse));
                    (IdentityStageResult::Control(result), sample)
                }
            })
            .await;
        if short {
            assert!(matches!(
                &result,
                IdentityStageResult::Control(Err(FundingError::Capacity))
                    | IdentityStageResult::Reader(Err(_))
            ));
            assert_eq!(sample.count, 0);
            drop(result);
            assert_eq!(pool.reserved(), 0);
        } else {
            assert!(matches!(
                &result,
                IdentityStageResult::Control(Ok(_)) | IdentityStageResult::Reader(Ok(_))
            ));
            assert_eq!(pool.reserved(), total);
            drop(result);
            assert_eq!(pool.reserved(), 0);
        }
    }
}

fn identity_fixture() -> (
    iceberg::scan::FileScanTask,
    iceberg::arrow::CheckedParquetFile,
    RecordBatch,
) {
    use iceberg::spec::{NestedField, PrimitiveType, Type};
    let fields = [
        ("b", PrimitiveType::Boolean),
        ("i", PrimitiveType::Int),
        ("l", PrimitiveType::Long),
        ("d", PrimitiveType::Double),
        ("s", PrimitiveType::String),
    ];
    let ice = Arc::new(
        iceberg::spec::Schema::builder()
            .with_fields(
                fields
                    .into_iter()
                    .enumerate()
                    .map(|(i, (name, p))| {
                        Arc::new(NestedField::optional(
                            i as i32 + 1,
                            name,
                            Type::Primitive(p),
                        ))
                    })
                    .collect::<Vec<_>>(),
            )
            .build()
            .unwrap(),
    );
    let arrow = Arc::new(Schema::new(
        schema()
            .fields()
            .iter()
            .enumerate()
            .map(|(i, field)| {
                field
                    .as_ref()
                    .clone()
                    .with_metadata(std::collections::HashMap::from([(
                        datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY.to_owned(),
                        (i + 1).to_string(),
                    )]))
            })
            .collect::<Vec<_>>(),
    ));
    let parquet=Arc::new(datafusion::parquet::schema::types::SchemaDescriptor::new(Arc::new(
        datafusion::parquet::schema::parser::parse_message_type("message schema { OPTIONAL BOOLEAN b = 1; OPTIONAL INT32 i = 2; OPTIONAL INT64 l = 3; OPTIONAL DOUBLE d = 4; OPTIONAL BYTE_ARRAY s (UTF8) = 5; }").unwrap())));
    let task = iceberg::scan::FileScanTask::builder()
        .with_file_size_in_bytes(100)
        .with_start(0)
        .with_length(100)
        .with_data_file_path("data/identity.parquet".to_owned())
        .with_data_file_format(iceberg::spec::DataFileFormat::Parquet)
        .with_schema(ice)
        .with_project_field_ids(vec![1, 2, 3, 4, 5])
        .with_case_sensitive(true)
        .build()
        .unwrap();
    let raw = fixture(4, true);
    let batch = RecordBatch::try_new(arrow.clone(), raw.columns().to_vec()).unwrap();
    let file = iceberg::arrow::CheckedParquetFile::from_iterator(
        parquet,
        arrow,
        Arc::new(()),
        std::iter::empty::<iceberg::Result<iceberg::arrow::CheckedPhysicalBatch>>(),
    );
    (task, file, batch)
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn complete_positive_identity_receipts_forward_and_own_first_error_on_the_same_original_w() {
    for short in [true, false] {
        let (task, file, input) = identity_fixture();
        let expected = file.arrow_schema.clone();
        let (profile, profile_sample) =
            observed(|| iceberg::arrow::checked_identity_profile(&task, &file, &expected));
        assert!(profile);
        assert_eq!(profile_sample.count, 0);
        let hold = Arc::new(());
        let refusals = refusal_table();
        let refuse = move |r| {
            iceberg::Error::from_shared_source(
                iceberg::ErrorKind::PreconditionFailed,
                refusals[refusal_index(r)].clone(),
            )
        };
        let q = identity_quote(&hold, &refuse)
            + reader_startup_bytes(iceberg::arrow::checked_reader_layouts()).unwrap()
            + 3 * identity_receipt_bytes::<()>().unwrap()
            + input_clone_bytes(&input).unwrap()
            + forwarding_bytes::<CheckedWorkOwner>(&input).unwrap();
        let slot = Mutex::new(Some((task, file, input, expected, hold, refuse)));
        let ((result, sample), pool, total) =
            in_original_w(q - usize::from(short), move |original| {
                let (task, file, input, expected, hold, refuse) =
                    slot.lock().unwrap().take().unwrap();
                let control =
                    IdentityControl::new(original.clone(), expected, hold, refuse).unwrap();
                let initial = control
                    .before_reader(iceberg::arrow::checked_reader_layouts())
                    .unwrap();
                let task_owner = control.before_task(&task, &file).unwrap();
                let batch_owner = control.before_batch(&task_owner, &input, 0).unwrap();
                let answer = observed(|| control.after_batch(input, batch_owner));
                drop(task_owner);
                drop(initial);
                drop(control);
                answer
            })
            .await;
        assert_eq!(pool.reserved(), total);
        if short {
            // Forward allocation refuses BEFORE any retag constructor; the one
            // actual error Arc was reserved in the batch receipt beforehand.
            let error = result.unwrap_err();
            assert_eq!(sample.count, 1);
            assert!(std::error::Error::source(&error).is_some());
            drop(error);
        } else {
            let batch = result.unwrap();
            assert_eq!(batch.num_rows(), 4);
            let null = batch.column(4).to_data().nulls().unwrap().buffer().clone();
            drop(batch);
            assert_eq!(pool.reserved(), total);
            drop(null);
        }
        assert_eq!(pool.reserved(), 0);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn empty_expected_cannot_be_admitted_by_generic_h_or_a_naked_schema() {
    let empty = Arc::new(Schema::empty());
    let hold = Arc::new(());
    let refusals = refusal_table();
    let refuse = move |r| {
        iceberg::Error::from_shared_source(
            iceberg::ErrorKind::PreconditionFailed,
            refusals[refusal_index(r)].clone(),
        )
    };
    let slot = Mutex::new(Some((empty, hold, refuse)));
    let ((result, sample), pool, _) = in_original_w(0, move |original| {
        let (empty, hold, refuse) = slot.lock().unwrap().take().unwrap();
        observed(|| IdentityControl::new(original.clone(), empty, hold, refuse))
    })
    .await;
    assert!(matches!(result, Err(FundingError::ResourceContext)));
    assert_eq!(sample.count, 0);
    assert_eq!(sample.requested, 0);
    assert_eq!(pool.reserved(), 0);
    // Positive COUNT requires parent's real QuerySchemas.expected registration
    // and actual held-file/Row-only Fn4/Worker tests; this test cannot forge it.
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flat_projection_source_quote_borrows_real_schema_and_debits_original_w_without_allocating_or_admitting_foreign_fields()
 {
    let (task, file, _) = identity_fixture();
    let expected = Arc::new(file.arrow_schema.project(&[4, 1]).unwrap());
    let projected = iceberg::scan::FileScanTask::builder()
        .with_file_size_in_bytes(100)
        .with_start(0)
        .with_length(100)
        .with_data_file_path("data/identity.parquet".to_owned())
        .with_data_file_format(iceberg::spec::DataFileFormat::Parquet)
        .with_schema(task.schema_ref())
        .with_project_field_ids(vec![5, 2])
        .with_case_sensitive(true)
        .build()
        .unwrap();
    let (quote, sample) = observed(|| {
        crate::row_runtime::projection_source::task_bytes(&projected, &file, &expected)
    });
    let quote = quote.unwrap();
    assert_eq!((sample.count, sample.requested), (0, 0));
    assert!(quote > input_clone_bytes(&RecordBatch::new_empty(file.arrow_schema.clone())).unwrap());
    // A foreign target Field cannot turn a source-q number into authority.
    let foreign = Schema::new(vec![
        expected.field(0).clone().with_name("foreign"),
        expected.field(1).clone(),
    ]);
    let (refused, sample) =
        observed(|| crate::row_runtime::projection_source::task_bytes(&projected, &file, &foreign));
    assert_eq!(refused, Err(Refusal::ScalarProfile));
    assert_eq!((sample.count, sample.requested), (0, 0));
    for short in [true, false] {
        let ((payment, sample), pool, total) =
            in_original_w(quote - usize::from(short), move |original| {
                observed(|| original.reserve(quote))
            })
            .await;
        assert_eq!((sample.count, sample.requested), (0, 0));
        if short {
            assert!(matches!(payment, Err(FundingError::Capacity)));
            assert_eq!(pool.reserved(), 0);
        } else {
            let payment = payment.unwrap();
            assert_eq!(pool.reserved(), total);
            drop(payment);
            assert_eq!(pool.reserved(), 0);
        }
    }
    // No official mask/transform was constructed by this pure-quote unit.
    // The genuine ordinary Host projection jobs separately exercise that path.
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flat_field_id_rename_quotes_borrowed_names_and_original_w_but_refuses_changed_identity_or_physical_binding()
 {
    use crate::row_runtime::projection_source::task_bytes;
    let (task, mut file, _) = identity_fixture();
    let task_for = |schema, ids| {
        iceberg::scan::FileScanTask::builder()
            .with_file_size_in_bytes(100)
            .with_start(0)
            .with_length(100)
            .with_data_file_path("data/identity.parquet".to_owned())
            .with_data_file_format(iceberg::spec::DataFileFormat::Parquet)
            .with_schema(schema)
            .with_project_field_ids(ids)
            .with_case_sensitive(true)
            .build()
            .unwrap()
    };
    let original_task = task_for(task.schema_ref(), vec![5, 2]);
    let original_expected = file.arrow_schema.project(&[4, 1]).unwrap();
    let original_quote = task_bytes(&original_task, &file, &original_expected).unwrap();
    // Keep the actual physical Arrow fields and Parquet descriptor unchanged.
    // Only the selected table schema name evolves; the ORIGINAL official
    // schema converter supplies its separately-paid logical target fields.
    let mut fields = task.schema().as_struct().fields().to_vec();
    let mut renamed = fields[4].as_ref().clone();
    renamed.name = "renamed_string_column".to_owned();
    fields[4] = Arc::new(renamed);
    let selected_schema = Arc::new(
        iceberg::spec::Schema::builder()
            .with_schema_id(1)
            .with_fields(fields)
            .build()
            .unwrap(),
    );
    let expected_all = iceberg::arrow::schema_to_arrow_schema(&selected_schema).unwrap();
    let expected = expected_all.project(&[4, 1]).unwrap();
    assert_eq!(expected.field(0).name(), "renamed_string_column");
    assert_eq!(file.arrow_schema.field(4).name(), "s");
    assert_eq!(file.parquet_schema.column(4).path().parts()[0], "s");
    let projected = task_for(selected_schema.clone(), vec![5, 2]);
    let (quote, sample) = observed(|| task_bytes(&projected, &file, &expected));
    let quote = quote.unwrap();
    assert_eq!((sample.count, sample.requested), (0, 0));
    assert!(
        quote > original_quote,
        "the existing target-name request terms use actual renamed UTF-8 bytes"
    );
    for short in [true, false] {
        let ((payment, sample), pool, total) =
            in_original_w(quote - usize::from(short), move |original| {
                observed(|| original.reserve(quote))
            })
            .await;
        assert_eq!((sample.count, sample.requested), (0, 0));
        if short {
            assert!(matches!(payment, Err(FundingError::Capacity)));
            assert_eq!(pool.reserved(), 0);
        } else {
            let payment = payment.unwrap();
            assert_eq!(pool.reserved(), total);
            drop(payment);
            assert_eq!(pool.reserved(), 0);
        }
    }
    // COUNT(*) remains an actual decoded row-carrier scan. This borrowed q
    // admits no naked empty Schema; the generic H refusal test remains, while
    // the registered ordinary Host executes the official zero-column transform.
    let row_carrier = task_for(selected_schema, Vec::new());
    let empty = Schema::empty();
    let (row_quote, sample) = observed(|| task_bytes(&row_carrier, &file, &empty));
    assert!(row_quote.unwrap() > 0);
    assert_eq!((sample.count, sample.requested), (0, 0));

    let physical = file.arrow_schema.clone();
    let key = datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY;
    let cases = [
        (
            "wrong canonical ID",
            physical
                .field(4)
                .clone()
                .with_metadata(std::collections::HashMap::from([(
                    key.to_owned(),
                    "6".to_owned(),
                )])),
        ),
        (
            "noncanonical ID spelling",
            physical
                .field(4)
                .clone()
                .with_metadata(std::collections::HashMap::from([(
                    key.to_owned(),
                    "05".to_owned(),
                )])),
        ),
        (
            "changed scalar type",
            Field::new("s", DataType::Binary, true)
                .with_metadata(physical.field(4).metadata().clone()),
        ),
        (
            "changed nullability",
            Field::new("s", DataType::Utf8, false)
                .with_metadata(physical.field(4).metadata().clone()),
        ),
        (
            "name no longer matches original descriptor",
            physical.field(4).clone().with_name("unbound_physical_name"),
        ),
        (
            "duplicate physical name",
            physical.field(4).clone().with_name("b"),
        ),
        (
            "empty physical name",
            physical.field(4).clone().with_name(""),
        ),
    ];
    for (case, field) in cases {
        let mut fields = physical.fields().to_vec();
        fields[4] = Arc::new(field);
        file.arrow_schema = Arc::new(Schema::new(fields));
        let (answer, sample) = observed(|| task_bytes(&projected, &file, &expected));
        assert_eq!(answer, Err(Refusal::ScalarProfile), "{case}");
        assert_eq!((sample.count, sample.requested), (0, 0), "{case}");
    }
    file.arrow_schema = physical;
    let old_logical_name = Schema::new(vec![
        expected.field(0).clone().with_name("s"),
        expected.field(1).clone(),
    ]);
    let (answer, sample) = observed(|| task_bytes(&projected, &file, &old_logical_name));
    assert_eq!(answer, Err(Refusal::ScalarProfile));
    assert_eq!((sample.count, sample.requested), (0, 0));
    // No mask/transformer is created by these pure q checks. The real ordinary
    // Host covers renamed SQL, the obsolete-name failure, NULL/empty values,
    // COUNT(*) and final-source-fence/raw-buffer last-alias ownership.
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flat_projection_field_hash_pays_real_large_metadata_key_sort_on_original_w_and_quotes_without_allocating()
 {
    use crate::row_runtime::projection_source::{field_hash_bytes, task_bytes};
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let (task, mut file, _) = identity_fixture();
    let expected = Arc::new(file.arrow_schema.project(&[4, 1]).unwrap());
    let projected = iceberg::scan::FileScanTask::builder()
        .with_file_size_in_bytes(100)
        .with_start(0)
        .with_length(100)
        .with_data_file_path("data/identity.parquet".to_owned())
        .with_data_file_format(iceberg::spec::DataFileFormat::Parquet)
        .with_schema(task.schema_ref())
        .with_project_field_ids(vec![5, 2])
        .with_case_sensitive(true)
        .build()
        .unwrap();
    let before_hash = field_hash_bytes(&file).unwrap();
    let before_task = task_bytes(&projected, &file, &expected).unwrap();
    // Real Arrow metadata, created before source-q/allocator observation. Its
    // field is NOT selected, but official projected_fields still hashes every
    // physical field on insert/get and possible growth. 2049 keys force heap
    // scratch in BOTH Rust stable-sort source branches (>512 refs even at n/2).
    let mut metadata = file.arrow_schema.field(0).metadata().clone();
    for n in 0..2048 {
        metadata.insert(
            format!("actual-extra-key-{n:04}"),
            "source-value".to_owned(),
        );
    }
    assert_eq!(metadata.len(), 2049);
    let mut fields = file.arrow_schema.fields().to_vec();
    fields[0] = Arc::new(fields[0].as_ref().clone().with_metadata(metadata));
    file.arrow_schema = Arc::new(Schema::new(fields));
    let ((hash_quote, task_quote), quote_sample) = observed(|| {
        (
            field_hash_bytes(&file).unwrap(),
            task_bytes(&projected, &file, &expected).unwrap(),
        )
    });
    assert_eq!((quote_sample.count, quote_sample.requested), (0, 0));
    assert!(hash_quote > before_hash);
    assert_eq!(
        task_quote - before_task,
        hash_quote - before_hash,
        "actual added hash request family is explicit in the task bill"
    );
    let hashes = Arc::new(AtomicUsize::new(0));
    let expected_hashes = file.arrow_schema.fields().len() * 5;
    for short in [true, false] {
        let fields = file.arrow_schema.fields().to_vec();
        let counted = hashes.clone();
        let ((payment, reserve_sample, actual), pool, total) =
            in_original_w(hash_quote - usize::from(short), move |original| {
                let (payment, reserve_sample) = observed(|| original.reserve(hash_quote));
                match payment {
                    Err(cause) => (Err(cause), reserve_sample, None),
                    Ok(payment) => {
                        let (digest, sample) = observed(|| {
                            let mut digest = 0;
                            for field in &fields {
                                for _ in 0..5 {
                                    let mut hasher = DefaultHasher::new();
                                    field.as_ref().hash(&mut hasher);
                                    digest ^= hasher.finish();
                                    counted.fetch_add(1, Ordering::AcqRel);
                                }
                            }
                            digest
                        });
                        (Ok(payment), reserve_sample, Some((digest, sample)))
                    }
                }
            })
            .await;
        assert_eq!((reserve_sample.count, reserve_sample.requested), (0, 0));
        if short {
            assert!(matches!(payment, Err(FundingError::Capacity)));
            assert!(actual.is_none());
            assert_eq!(hashes.load(Ordering::Acquire), 0);
            assert_eq!(pool.reserved(), 0);
        } else {
            let payment = payment.unwrap();
            let (_, sample) = actual.unwrap();
            assert_eq!(hashes.load(Ordering::Acquire), expected_hashes);
            assert!(
                sample.count > expected_hashes,
                "key collection plus real stable-sort heap scratch actually executed"
            );
            assert!(sample.requested <= hash_quote);
            assert_eq!(pool.reserved(), total);
            drop(payment);
            assert_eq!(pool.reserved(), 0);
        }
    }
    // This isolates the actual public Field::hash request family. It does not
    // claim that this fixture itself executes/adopts the native provider.
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn position_error_receipt_keeps_supplied_schema_owner_and_original_w_to_last_drop() {
    for short in [true, false] {
        let dropped = Arc::new(AtomicUsize::new(0));
        // Supplied-owner lifetime MECHANISM only. This external probe is not
        // a physical schema/P grant or an execution of the official parser.
        // Real NativeReader -> checked loader passes its original paid owner.
        let raw_schema_owner: CheckedWorkOwner = Arc::new(DropProbe(dropped.clone()));
        let raw = fixture(4, true);
        let quote = position_batch_bytes::<()>(&raw).unwrap();
        let cause = iceberg::Error::new(iceberg::ErrorKind::DataInvalid, "original parser cause");
        let refusals = refusal_table();
        let hold = Arc::new(());
        let slot = Mutex::new(Some((raw, raw_schema_owner, cause, hold)));
        let ((result, sample), pool, total) =
            in_original_w(quote - usize::from(short), move |original| {
                let (raw, schema_owner, cause, hold) = slot.lock().unwrap().take().unwrap();
                let control = PositionControl::new(original.clone(), hold, |reason| {
                    iceberg::Error::from_shared_source(
                        iceberg::ErrorKind::PreconditionFailed,
                        refusals[refusal_index(IdentityRefusal::Funding(reason))].clone(),
                    )
                });
                let result = observed(|| {
                    control
                        .before_position_batch_with_schema(&raw, &schema_owner)
                        .map(|owner| control.own_position_error(cause, owner))
                });
                drop(schema_owner);
                drop(raw);
                result
            })
            .await;
        if short {
            assert!(result.is_err());
            assert_eq!((sample.count, sample.requested), (0, 0));
            assert_eq!(dropped.load(Ordering::Acquire), 1);
            assert_eq!(pool.reserved(), 0);
        } else {
            let error = result.unwrap();
            assert_eq!(error.kind(), iceberg::ErrorKind::DataInvalid);
            assert!(std::error::Error::source(&error).is_some());
            assert!(sample.requested <= quote);
            assert_eq!(dropped.load(Ordering::Acquire), 0);
            assert_eq!(pool.reserved(), total);
            drop(error);
            assert_eq!(dropped.load(Ordering::Acquire), 1);
            assert_eq!(pool.reserved(), 0);
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_task_source_quotes_fresh_filter_state_before_original_w_and_refuses_illegal_eq_dv_or_encrypted_files()
 {
    use crate::official_quote::layout_math as m;
    use crate::row_runtime::projection_source::task_bytes;
    use iceberg::scan::FileScanTaskDeleteFile;
    use iceberg::spec::{DataContentType, DataFileFormat};
    let (task, file, _) = identity_fixture();
    let expected = file.arrow_schema.project(&[4, 1]).unwrap();
    let task_for = |deletes| {
        iceberg::scan::FileScanTask::builder()
            .with_file_size_in_bytes(100)
            .with_start(0)
            .with_length(100)
            .with_data_file_path("data/identity.parquet".to_owned())
            .with_data_file_format(DataFileFormat::Parquet)
            .with_schema(task.schema_ref())
            .with_project_field_ids(vec![5, 2])
            .with_case_sensitive(true)
            .with_deletes(deletes)
            .build()
            .unwrap()
    };
    let delete = FileScanTaskDeleteFile::builder()
        .with_file_path("delete/positions.parquet".to_owned())
        .with_file_size_in_bytes(100)
        .with_file_type(DataContentType::PositionDeletes)
        .with_file_format(DataFileFormat::Parquet)
        .with_partition_spec_id(0)
        .build()
        .unwrap();
    let plain = task_for(Vec::new());
    let positional = task_for(vec![delete]);
    let plain_quote = task_bytes(&plain, &file, &expected).unwrap();
    let (quote, sample) = observed(|| task_bytes(&positional, &file, &expected));
    let quote = quote.unwrap();
    assert_eq!((sample.count, sample.requested), (0, 0));
    assert_eq!(
        quote - plain_quote,
        m::arc(iceberg::arrow::checked_reader_layouts().filter_state()).unwrap()
    );
    for short in [true, false] {
        let ((payment, sample), pool, total) =
            in_original_w(quote - usize::from(short), move |original| {
                observed(|| original.reserve(quote))
            })
            .await;
        assert_eq!((sample.count, sample.requested), (0, 0));
        if short {
            assert!(matches!(payment, Err(FundingError::Capacity)));
            assert_eq!(pool.reserved(), 0);
        } else {
            let payment = payment.unwrap();
            assert_eq!(pool.reserved(), total);
            drop(payment);
            assert_eq!(pool.reserved(), 0);
        }
    }
    for (format, kind, equality, reference, key, offset, size) in [
        (
            DataFileFormat::Parquet,
            DataContentType::EqualityDeletes,
            Some(vec![4]),
            None,
            None,
            None,
            None,
        ),
        (
            DataFileFormat::Avro,
            DataContentType::PositionDeletes,
            None,
            None,
            None,
            None,
            None,
        ),
        (
            DataFileFormat::Parquet,
            DataContentType::PositionDeletes,
            None,
            Some("data/identity.parquet".to_owned()),
            None,
            None,
            None,
        ),
        (
            DataFileFormat::Parquet,
            DataContentType::PositionDeletes,
            None,
            None,
            Some(vec![1].into_boxed_slice()),
            None,
            None,
        ),
        (
            DataFileFormat::Parquet,
            DataContentType::PositionDeletes,
            None,
            None,
            None,
            Some(1),
            Some(2),
        ),
    ] {
        let unsupported = FileScanTaskDeleteFile::builder()
            .with_file_path("delete/unsupported".to_owned())
            .with_file_size_in_bytes(100)
            .with_file_type(kind)
            .with_file_format(format)
            .with_partition_spec_id(0)
            .with_equality_ids(equality)
            .with_referenced_data_file(reference)
            .with_key_metadata(key)
            .with_content_offset(offset)
            .with_content_size_in_bytes(size)
            .build()
            .unwrap();
        let actual = task_for(vec![unsupported]);
        let (answer, sample) = observed(|| task_bytes(&actual, &file, &expected));
        assert_eq!(answer, Err(Refusal::ScalarProfile));
        assert_eq!((sample.count, sample.requested), (0, 0));
    }
    // This pure task-stage quote excludes the per-run checked index, actual
    // parser/raw-schema/error receipt, mask/filter/new-buffer/alias payments
    // and physical reads. Their existing focused W scopes remain mandatory.
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn generic_identity_control_cannot_be_used_as_a_native_position_grant() {
    let expected = schema();
    let hold = Arc::new(());
    let refusals = refusal_table();
    let refuse = move |reason| {
        iceberg::Error::from_shared_source(
            iceberg::ErrorKind::PreconditionFailed,
            refusals[refusal_index(reason)].clone(),
        )
    };
    let layouts = iceberg::arrow::checked_reader_layouts();
    let quote = identity_quote(&hold, &refuse)
        + reader_startup_bytes(layouts).unwrap()
        + identity_receipt_bytes::<()>().unwrap();
    let slot = Mutex::new(Some((expected, hold, refuse)));
    let ((answer, sample), pool, _) = in_original_w(quote, move |original| {
        let (expected, hold, refuse) = slot.lock().unwrap().take().unwrap();
        let control = IdentityControl::new(original.clone(), expected, hold, refuse).unwrap();
        let initial = control.before_reader(layouts).unwrap();
        let answer = observed(|| control.before_positions(CheckedPositionRequest::Empty));
        drop(initial);
        drop(control);
        answer
    })
    .await;
    assert!(answer.is_err());
    assert_eq!((sample.count, sample.requested), (0, 0));
    assert_eq!(pool.reserved(), 0);
}

#[test]
fn position_physical_schema_preflight_requires_reserved_canonical_ids_types_names_and_descriptor_without_allocating()
 {
    use crate::row_runtime::reader::position_schema;
    let key = datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY;
    let schema = Arc::new(Schema::new(vec![
        Field::new("file_path", DataType::Utf8, true)
            .with_metadata([(key.to_owned(), "2147483546".to_owned())].into()),
        Field::new("pos", DataType::Int64, true)
            .with_metadata([(key.to_owned(), "2147483545".to_owned())].into()),
    ]));
    let descriptor = Arc::new(datafusion::parquet::schema::types::SchemaDescriptor::new(Arc::new(
        datafusion::parquet::schema::parser::parse_message_type("message positions { OPTIONAL BYTE_ARRAY file_path (UTF8) = 2147483546; OPTIONAL INT64 pos = 2147483545; }").unwrap(),
    )));
    let mut file = iceberg::arrow::CheckedParquetFile::from_iterator(
        descriptor.clone(),
        schema.clone(),
        Arc::new(()),
        std::iter::empty::<iceberg::Result<iceberg::arrow::CheckedPhysicalBatch>>(),
    );
    let (valid, sample) = observed(|| position_schema(&file));
    assert!(valid);
    assert_eq!((sample.count, sample.requested), (0, 0));
    // These synthetic borrowed shapes exercise admission only, never mint
    // held-member, physical-schema P, a reader or a decoder reservation.
    let cases = [
        vec![
            schema.field(0).clone().with_name("unrelated"),
            schema.field(1).clone(),
        ],
        vec![
            schema.field(0).clone(),
            schema
                .field(1)
                .clone()
                .with_metadata([(key.to_owned(), "2147483546".to_owned())].into()),
        ],
        vec![
            schema.field(0).clone(),
            schema
                .field(1)
                .clone()
                .with_metadata([(key.to_owned(), "02147483545".to_owned())].into()),
        ],
        vec![
            schema.field(0).clone(),
            Field::new("pos", DataType::Float64, true)
                .with_metadata(schema.field(1).metadata().clone()),
        ],
        vec![schema.field(1).clone(), schema.field(0).clone()],
        vec![
            schema.field(0).clone(),
            schema.field(1).clone(),
            Field::new("row", DataType::Binary, true),
        ],
    ];
    for fields in cases {
        file.arrow_schema = Arc::new(Schema::new(fields));
        let (valid, sample) = observed(|| position_schema(&file));
        assert!(!valid);
        assert_eq!((sample.count, sample.requested), (0, 0));
    }
    file.arrow_schema = schema;
    file.parquet_schema = Arc::new(datafusion::parquet::schema::types::SchemaDescriptor::new(Arc::new(
        datafusion::parquet::schema::parser::parse_message_type("message positions { OPTIONAL BYTE_ARRAY file_path (UTF8) = 2147483546; OPTIONAL INT64 pos = 2147483544; }").unwrap(),
    )));
    let (valid, sample) = observed(|| position_schema(&file));
    assert!(!valid);
    assert_eq!((sample.count, sample.requested), (0, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn equality_carrier_prior_q_minus_one_and_first_error_keep_original_w_and_parent() {
    use crate::row_runtime::equality_source::{EqualityControl, compilation_bytes};
    use iceberg::arrow::{CheckedEqualityCompilation, CheckedEqualityControl};
    let carrier = std::alloc::Layout::new::<CheckedEqualityCompilation>();
    let slots =
        std::alloc::Layout::array::<(iceberg::expr::Predicate, CheckedWorkOwner)>(2).unwrap();
    let (quote, sample) = observed(|| compilation_bytes::<()>(carrier, slots).unwrap());
    assert_eq!((sample.count, sample.requested), (0, 0));
    for short in [true, false] {
        let dropped = Arc::new(AtomicUsize::new(0));
        // Explicit generic supplied-parent MECHANISM only. The true Host
        // family separately proves private ReaderOwner/schema/source identity.
        let parent: CheckedWorkOwner = Arc::new(DropProbe(dropped.clone()));
        let cause = iceberg::Error::new(
            iceberg::ErrorKind::DataInvalid,
            "mechanism first equality cause",
        );
        let refusals = refusal_table();
        let hold = Arc::new(());
        let slot = Mutex::new(Some((parent, cause, hold)));
        let ((result, sample), pool, total) =
            in_original_w(quote - usize::from(short), move |original| {
                let (parent, cause, hold) = slot.lock().unwrap().take().unwrap();
                let control = EqualityControl::new(original.clone(), hold, |reason| {
                    iceberg::Error::from_shared_source(
                        iceberg::ErrorKind::PreconditionFailed,
                        refusals[refusal_index(IdentityRefusal::Funding(reason))].clone(),
                    )
                });
                let answer = observed(|| {
                    control
                        .before_compilation(&parent, carrier, slots)
                        .map(|owner| control.own_equality_error(cause, owner))
                });
                drop(parent);
                answer
            })
            .await;
        if short {
            assert!(result.is_err());
            assert_eq!((sample.count, sample.requested), (0, 0));
            assert_eq!(dropped.load(Ordering::Acquire), 1);
            assert_eq!(pool.reserved(), 0);
        } else {
            let error = result.unwrap();
            assert_eq!(error.kind(), iceberg::ErrorKind::DataInvalid);
            assert!(std::error::Error::source(&error).is_some());
            assert!(sample.requested <= quote);
            assert_eq!(pool.reserved(), total);
            assert_eq!(dropped.load(Ordering::Acquire), 0);
            drop(error);
            assert_eq!(dropped.load(Ordering::Acquire), 1);
            assert_eq!(pool.reserved(), 0);
        }
    }
}

#[test]
fn equality_projection_unions_real_key_ids_and_refuses_float_key_before_construction() {
    use crate::row_runtime::projection_source::task_bytes;
    use iceberg::scan::FileScanTaskDeleteFile;
    use iceberg::spec::{DataContentType, DataFileFormat};
    let (original, file, _) = identity_fixture();
    let expected = file.arrow_schema.project(&[4, 1]).unwrap();
    let task = |ids| {
        iceberg::scan::FileScanTask::builder()
            .with_file_size_in_bytes(100)
            .with_start(0)
            .with_length(100)
            .with_data_file_path("data/identity.parquet".to_owned())
            .with_data_file_format(DataFileFormat::Parquet)
            .with_schema(original.schema_ref())
            .with_project_field_ids(vec![5, 2])
            .with_case_sensitive(true)
            .with_deletes(vec![
                FileScanTaskDeleteFile::builder()
                    .with_file_path("delete/equality.parquet".to_owned())
                    .with_file_size_in_bytes(100)
                    .with_file_type(DataContentType::EqualityDeletes)
                    .with_file_format(DataFileFormat::Parquet)
                    .with_partition_spec_id(0)
                    .with_equality_ids(Some(ids))
                    .build()
                    .unwrap(),
            ])
            .build()
            .unwrap()
    };
    let legal = task(vec![1, 2, 3, 5]);
    let (answer, sample) = observed(|| task_bytes(&legal, &file, &expected));
    assert!(answer.is_ok());
    assert_eq!((sample.count, sample.requested), (0, 0));
    let illegal = task(vec![4]); // DOUBLE data exists, but identifier/EQ key is illegal
    let (answer, sample) = observed(|| task_bytes(&illegal, &file, &expected));
    assert_eq!(answer, Err(Refusal::ScalarProfile));
    assert_eq!((sample.count, sample.requested), (0, 0));
}

#[test]
fn mixed_projection_keeps_one_state_and_union_fee_but_refuses_seventeenth_delete_without_allocating()
 {
    use crate::row_runtime::projection_source::task_bytes;
    use iceberg::scan::FileScanTaskDeleteFile;
    use iceberg::spec::{DataContentType, DataFileFormat};
    let (original, file, _) = identity_fixture();
    let expected = file.arrow_schema.project(&[4, 1]).unwrap();
    let equality = FileScanTaskDeleteFile::builder()
        .with_file_path("delete/equality.parquet".into())
        .with_file_size_in_bytes(100)
        .with_file_type(DataContentType::EqualityDeletes)
        .with_file_format(DataFileFormat::Parquet)
        .with_partition_spec_id(0)
        .with_equality_ids(Some(vec![1, 2, 3, 5]))
        .build()
        .unwrap();
    let position = FileScanTaskDeleteFile::builder()
        .with_file_path("delete/positions.parquet".into())
        .with_file_size_in_bytes(100)
        .with_file_type(DataContentType::PositionDeletes)
        .with_file_format(DataFileFormat::Parquet)
        .with_partition_spec_id(0)
        .build()
        .unwrap();
    let task = |deletes| {
        iceberg::scan::FileScanTask::builder()
            .with_file_size_in_bytes(100)
            .with_start(0)
            .with_length(100)
            .with_data_file_path("data/identity.parquet".into())
            .with_data_file_format(DataFileFormat::Parquet)
            .with_schema(original.schema_ref())
            .with_project_field_ids(vec![5, 2])
            .with_case_sensitive(true)
            .with_deletes(deletes)
            .build()
            .unwrap()
    };
    let pure = task(vec![equality.clone()]);
    let q = task_bytes(&pure, &file, &expected).unwrap();
    for deletes in [
        vec![equality.clone(), position.clone()],
        vec![position.clone(), equality.clone()],
    ] {
        let mixed = task(deletes);
        let (answer, sample) = observed(|| task_bytes(&mixed, &file, &expected));
        assert_eq!(
            answer,
            Ok(q),
            "same one task-local state and output/key union; parsers pay separately"
        );
        assert_eq!((sample.count, sample.requested), (0, 0));
    }
    for count in [16, 17] {
        let mut deletes = vec![position.clone(); count - 1];
        deletes.push(equality.clone());
        let mixed = task(deletes);
        let (answer, sample) = observed(|| task_bytes(&mixed, &file, &expected));
        assert_eq!(
            answer,
            if count == 16 {
                Ok(q)
            } else {
                Err(Refusal::ScalarProfile)
            }
        );
        assert_eq!((sample.count, sample.requested), (0, 0));
    }
}

#[path = "evolution_source_tests.rs"]
mod evolution_kernel_source_tests;

#[path = "partition_source_tests.rs"]
mod identity_partition_source_tests;

#[path = "combination_source_tests.rs"]
mod combination_original_source_tests;

#[path = "identity_equality_source_tests.rs"]
mod identity_equality_original_source_tests;
