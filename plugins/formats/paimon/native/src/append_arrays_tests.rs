use super::*;
use datafusion::arrow::array::{BinaryArray, Date32Array, LargeStringArray, StructArray};
use datafusion::arrow::datatypes::{Field, Schema};
use datafusion::execution::config::SessionConfig;
use datafusion::execution::context::SessionContext;
use datafusion::execution::memory_pool::GreedyMemoryPool;
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::physical_plan::common::collect;
use prisena_plugin_sdk::blocking_source::{
    BlockingBatches, funded_blocking_batch_source, funded_source_execution_control_bytes,
};
use prisena_plugin_sdk::query_funding::QueryPlanningOwner;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};

const P: usize = 1024 * 1024;
const W: usize = 1024 * 1024;
const PHYSICAL_BYTES: usize = 16 * 1024;

#[derive(Default)]
struct Observation {
    live_buffers: AtomicUsize,
    physical_drops: AtomicUsize,
    early_physical_drops: AtomicUsize,
    assertion_ran: AtomicBool,
}
struct TrackedBuffer {
    buffer: Buffer,
    observation: Arc<Observation>,
}
impl AsRef<[u8]> for TrackedBuffer {
    fn as_ref(&self) -> &[u8] {
        self.buffer.as_slice()
    }
}
impl Drop for TrackedBuffer {
    fn drop(&mut self) {
        self.observation.live_buffers.fetch_sub(1, Ordering::AcqRel);
    }
}
struct PhysicalPayment {
    observation: Arc<Observation>,
    _memory: WorkingLease,
}
impl Drop for PhysicalPayment {
    fn drop(&mut self) {
        self.observation
            .physical_drops
            .fetch_add(1, Ordering::AcqRel);
        if self.observation.live_buffers.load(Ordering::Acquire) != 0 {
            self.observation
                .early_physical_drops
                .fetch_add(1, Ordering::AcqRel);
        }
    }
}
fn tracked(buffer: Buffer, observation: &Arc<Observation>) -> Buffer {
    observation.live_buffers.fetch_add(1, Ordering::AcqRel);
    Buffer::from(bytes::Bytes::from_owner(TrackedBuffer {
        buffer,
        observation: Arc::clone(observation),
    }))
}
fn nulls(bits: u8, observation: &Arc<Observation>) -> Option<NullBuffer> {
    Some(NullBuffer::new(BooleanBuffer::new(
        tracked(Buffer::from_vec(vec![bits]), observation),
        0,
        5,
    )))
}
fn schema() -> SchemaRef {
    Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int32, true),
        Field::new("flag", DataType::Boolean, true),
        Field::new("big", DataType::Int64, true),
        Field::new("text", DataType::Utf8, true),
    ]))
}
fn context() -> (Arc<dyn MemoryPool>, SessionContext, QueryPlanningOwner) {
    let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(P + W));
    let runtime = RuntimeEnvBuilder::new()
        .with_memory_pool(Arc::clone(&pool))
        .build_arc()
        .unwrap();
    let current =
        SessionContext::new_with_config_rt(SessionConfig::new().with_batch_size(3), runtime);
    let planning = QueryPlanningOwner::admit(&current.task_ctx(), P).unwrap();
    (pool, current, planning)
}
fn physical(
    working: &QueryWorkingOwner,
    observation: &Arc<Observation>,
    physical_schema: SchemaRef,
) -> LeasedBatch<PhysicalPayment> {
    // This isolated fixture admission precedes all value/control constructors.
    // It is deliberately a small literal case, not a production Parquet quote.
    let memory = working.reserve(PHYSICAL_BYTES).unwrap();
    let id: ArrayRef = Arc::new(Int32Array::new(
        ScalarBuffer::new(
            tracked(
                Buffer::from_vec(vec![10_i32, 20, 0, i32::MIN, i32::MAX]),
                observation,
            ),
            0,
            5,
        ),
        nulls(0b0001_1011, observation),
    ));
    let flag: ArrayRef = Arc::new(BooleanArray::new(
        BooleanBuffer::new(
            tracked(Buffer::from_vec(vec![0b0001_0101_u8]), observation),
            0,
            5,
        ),
        nulls(0b0001_0111, observation),
    ));
    let big: ArrayRef = Arc::new(Int64Array::new(
        ScalarBuffer::new(
            tracked(
                Buffer::from_vec(vec![0_i64, 0, i64::MIN, i64::MAX, 9_007_199_254_740_993]),
                observation,
            ),
            0,
            5,
        ),
        nulls(0b0001_1101, observation),
    ));
    let text: ArrayRef = Arc::new(
        StringArray::try_new(
            OffsetBuffer::new(ScalarBuffer::new(
                tracked(
                    Buffer::from_vec(vec![0_i32, 6, 11, 11, 17, 17]),
                    observation,
                ),
                0,
                6,
            )),
            tracked(
                Buffer::from_vec("prefixx/y%:你好".as_bytes().to_vec()),
                observation,
            ),
            nulls(0b0000_1111, observation),
        )
        .unwrap(),
    );
    let batch = RecordBatch::try_new(physical_schema, vec![id, flag, big, text]).unwrap();
    LeasedBatch::from_parts((
        batch.slice(1, 3),
        101,
        PhysicalPayment {
            observation: Arc::clone(observation),
            _memory: memory,
        },
    ))
}
fn assert_rows(batch: &RecordBatch) {
    assert_eq!(batch.num_rows(), 3);
    let id = concrete::<Int32Array>(batch.column(0)).unwrap();
    assert_eq!(
        id.iter().collect::<Vec<_>>(),
        vec![Some(20), None, Some(i32::MIN)]
    );
    let flag = concrete::<BooleanArray>(batch.column(1)).unwrap();
    assert_eq!(
        flag.iter().collect::<Vec<_>>(),
        vec![Some(false), Some(true), None]
    );
    let big = concrete::<Int64Array>(batch.column(2)).unwrap();
    assert_eq!(
        big.iter().collect::<Vec<_>>(),
        vec![None, Some(i64::MIN), Some(i64::MAX)]
    );
    let text = concrete::<StringArray>(batch.column(3)).unwrap();
    assert_eq!(
        text.iter().collect::<Vec<_>>(),
        vec![Some("x/y%:"), Some(""), Some("你好")]
    );
}
fn plain(array: ArrayRef, field: Field) -> LeasedBatch<()> {
    let fields = Arc::new(Schema::new(vec![field]));
    LeasedBatch::from_parts((RecordBatch::try_new(fields, vec![array]).unwrap(), 0, ()))
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn prior_quote_refuses_wrong_labels_nullability_and_unadmitted_types() {
    for array in [
        Arc::new(BinaryArray::from_vec(vec![b"x"])) as ArrayRef,
        Arc::new(LargeStringArray::from(vec!["x"])) as ArrayRef,
        Arc::new(Date32Array::from(vec![0])) as ArrayRef,
        Arc::new(StructArray::from(vec![(
            Arc::new(Field::new("nested", DataType::Boolean, false)),
            Arc::new(BooleanArray::from(vec![true])) as ArrayRef,
        )])) as ArrayRef,
    ] {
        let field = Field::new("source-controlled-poison", array.data_type().clone(), false);
        let input = plain(array, field);
        let result = requested_wrapper_bytes(&input, input.batch.schema_ref());
        assert_eq!(result, Err(ForwardError::Unsupported));
        assert!(
            !result
                .unwrap_err()
                .to_string()
                .contains("source-controlled-poison")
        );
    }
    let input = plain(
        Arc::new(Int32Array::from(vec![1])),
        Field::new("id", DataType::Int32, true),
    );
    for field in [
        Field::new("other", DataType::Int32, true),
        Field::new("id", DataType::Int32, false),
        Field::new("id", DataType::Int64, true),
    ] {
        assert_eq!(
            requested_wrapper_bytes(&input, &Arc::new(Schema::new(vec![field]))),
            Err(ForwardError::Schema)
        );
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn row_column_and_referenced_byte_limits_are_exact_and_prior_to_construction() {
    for count in [MAX_ROWS, MAX_ROWS + 1] {
        let input = plain(
            Arc::new(Int32Array::from(vec![1; count])),
            Field::new("id", DataType::Int32, false),
        );
        assert_eq!(
            requested_wrapper_bytes(&input, input.batch.schema_ref()).is_ok(),
            count == MAX_ROWS
        );
    }
    for count in [MAX_COLUMNS, MAX_COLUMNS + 1] {
        let fields = Arc::new(Schema::new(
            (0..count)
                .map(|i| Field::new(i.to_string(), DataType::Boolean, false))
                .collect::<Vec<_>>(),
        ));
        let array: ArrayRef = Arc::new(BooleanArray::from(vec![true]));
        let input = LeasedBatch::from_parts((
            RecordBatch::try_new(fields, vec![array; count]).unwrap(),
            0,
            (),
        ));
        assert_eq!(
            requested_wrapper_bytes(&input, input.batch.schema_ref()).is_ok(),
            count == MAX_COLUMNS
        );
    }
    // Two references to one real payload exercise cumulative referenced extents
    // without duplicating the 32MiB fixture allocation. Offset buffers count too.
    let values = Buffer::from_vec(vec![b'x'; MAX_BUFFER_BYTES]);
    for extra in [0, 1] {
        let visible = MAX_BUFFER_BYTES - size_of::<i32>() * 2 + extra;
        let array: ArrayRef = Arc::new(
            StringArray::try_new(
                OffsetBuffer::new(vec![0_i32, 1].into()),
                values.slice_with_length(0, visible),
                None,
            )
            .unwrap(),
        );
        let fields = Arc::new(Schema::new(vec![
            Field::new("a", DataType::Utf8, false),
            Field::new("b", DataType::Utf8, false),
        ]));
        let input = LeasedBatch::from_parts((
            RecordBatch::try_new(fields, vec![Arc::clone(&array), array]).unwrap(),
            0,
            (),
        ));
        let before = CONSTRUCTION_STEPS.with(std::cell::Cell::get);
        let quote = requested_wrapper_bytes(&input, input.batch.schema_ref());
        assert_eq!(quote.is_ok(), extra == 0);
        assert_eq!(CONSTRUCTION_STEPS.with(std::cell::Cell::get), before);
        if extra == 0 {
            assert!(quote.unwrap() <= maximum_wrapper_bytes::<()>().unwrap());
        }
    }
    let too_large = plain(
        Arc::new(
            StringArray::try_new(
                OffsetBuffer::new(vec![0_i32, 1].into()),
                Buffer::from_vec(vec![b'x'; MAX_BUFFER_BYTES + 1]),
                None,
            )
            .unwrap(),
        ),
        Field::new("text", DataType::Utf8, false),
    );
    assert_eq!(
        requested_wrapper_bytes(&too_large, too_large.batch.schema_ref()),
        Err(ForwardError::Limit)
    );
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn exact_original_w_wrapper_quote_accepts_and_one_less_refuses_before_constructors() {
    for one_less in [true, false] {
        let (pool, current, planning) = context();
        let metadata_payment = planning.reserve(64 * 1024).unwrap();
        let physical_schema = schema();
        let logical = schema();
        let observation = Arc::new(Observation::default());
        let observed = Arc::clone(&observation);
        let source = funded_blocking_batch_source(
            Arc::clone(&logical),
            W,
            planning.clone(),
            move |_, _, working| -> datafusion::common::Result<BlockingBatches> {
                let input = physical(&working, &observed, Arc::clone(&physical_schema));
                let quote = requested_wrapper_bytes(&input, &logical).unwrap();
                let available = quote - usize::from(one_less);
                let controls = funded_source_execution_control_bytes().unwrap();
                let _ballast = working
                    .reserve(W - controls - PHYSICAL_BYTES - available)
                    .unwrap();
                let before = CONSTRUCTION_STEPS.with(std::cell::Cell::get);
                let (result, trace) = super::super::append_test_alloc::capture(|| {
                    forward(input, Arc::clone(&logical), &working)
                });
                assert!(
                    trace.peak <= quote,
                    "actual wrapper Layouts: {trace:?}; quote={quote}"
                );
                assert_eq!(
                    trace.count == 0,
                    one_less,
                    "original-W refusal precedes every wrapper request"
                );
                observed.assertion_ran.store(true, Ordering::Release);
                if one_less {
                    assert!(matches!(
                        result,
                        Err(ForwardError::Funding(FundingError::Capacity))
                    ));
                    assert_eq!(CONSTRUCTION_STEPS.with(std::cell::Cell::get), before);
                    assert_eq!(observed.physical_drops.load(Ordering::Acquire), 1);
                    assert_eq!(observed.early_physical_drops.load(Ordering::Acquire), 0);
                    Ok(Box::new(std::iter::empty()))
                } else {
                    let (batch, first_row) = result.unwrap();
                    assert_eq!(first_row, 101);
                    assert_rows(&batch);
                    assert!(matches!(working.reserve(1), Err(FundingError::Capacity)));
                    Ok(Box::new(std::iter::once(Ok(batch))))
                }
            },
        )
        .unwrap();
        let batches = collect(source.execute(current.task_ctx())).await.unwrap();
        source.drain.close_and_wait().await.unwrap();
        assert_eq!(batches.len(), usize::from(!one_less));
        assert!(observation.assertion_ran.load(Ordering::Acquire));
        drop(batches);
        drop(source);
        drop(metadata_payment);
        drop(planning);
        drop(current);
        assert_eq!(observation.physical_drops.load(Ordering::Acquire), 1);
        assert_eq!(observation.early_physical_drops.load(Ordering::Acquire), 0);
        assert_eq!(pool.reserved(), 0);
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn raw_value_offset_and_null_aliases_keep_original_p_w_after_source_and_runtime_retire() {
    let (pool, current, planning) = context();
    let metadata_payment = planning.reserve(64 * 1024).unwrap();
    let logical = schema();
    let physical_schema = schema();
    let weak_physical_schema = Arc::downgrade(&physical_schema);
    let weak_runtime = Arc::downgrade(&current.runtime_env());
    let observation = Arc::new(Observation::default());
    let observed = Arc::clone(&observation);
    let source = funded_blocking_batch_source(
        Arc::clone(&logical),
        W,
        planning.clone(),
        move |_, _, working| -> datafusion::common::Result<BlockingBatches> {
            let input = physical(&working, &observed, Arc::clone(&physical_schema));
            let input_id = concrete::<Int32Array>(input.batch.column(0)).unwrap();
            let id_address = input_id.values().inner().as_ptr();
            let (batch, first_row) = forward(input, Arc::clone(&logical), &working).unwrap();
            assert_eq!(first_row, 101);
            assert_rows(&batch);
            let id = concrete::<Int32Array>(batch.column(0)).unwrap();
            assert_eq!(id.values().inner().as_ptr(), id_address, "no value copy");
            observed.assertion_ran.store(true, Ordering::Release);
            Ok(Box::new(std::iter::once(Ok(batch))))
        },
    )
    .unwrap();
    let mut batches = collect(source.execute(current.task_ctx())).await.unwrap();
    source.drain.close_and_wait().await.unwrap();
    let batch = batches.pop().unwrap();
    let id = Arc::clone(batch.column(0));
    let text_slice = batch.column(3).slice(1, 2);
    assert_eq!(
        concrete::<StringArray>(&text_slice).unwrap().value(1),
        "你好"
    );
    let text = concrete::<StringArray>(&text_slice).unwrap();
    let offsets = text.offsets().inner().inner().clone();
    let values = text.values().clone();
    let nulls = text.nulls().unwrap().inner().inner().clone();
    let boolean = concrete::<BooleanArray>(batch.column(1)).unwrap();
    assert_eq!(
        boolean.values().offset(),
        1,
        "bit slice must retain its nonzero offset"
    );
    let boolean_values = boolean.values().inner().clone();
    drop(text_slice);
    drop(batch);
    drop(batches);
    drop(source);
    drop(metadata_payment);
    drop(planning);
    drop(current);
    assert!(weak_runtime.upgrade().is_none());
    assert!(
        weak_physical_schema.upgrade().is_none(),
        "physical schema did not escape"
    );
    assert!(observation.assertion_ran.load(Ordering::Acquire));
    assert_eq!(pool.reserved(), P + W);
    assert_eq!(observation.physical_drops.load(Ordering::Acquire), 0);
    assert_eq!(concrete::<Int32Array>(&id).unwrap().value(0), 20);
    assert_eq!(offsets.typed_data::<i32>(), &[11, 11, 17]);
    assert_eq!(&values.as_slice()[11..17], "你好".as_bytes());
    drop(id);
    drop(offsets);
    drop(values);
    drop(boolean_values);
    assert_eq!(
        pool.reserved(),
        P + W,
        "the null buffer alone keeps both original charges"
    );
    assert_eq!(observation.physical_drops.load(Ordering::Acquire), 0);
    drop(nulls);
    assert_eq!(observation.physical_drops.load(Ordering::Acquire), 1);
    assert_eq!(observation.early_physical_drops.load(Ordering::Acquire), 0);
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn partial_constructor_unwind_drops_all_payloads_before_original_physical_payment() {
    for stage in 0..=4 {
        let (pool, current, planning) = context();
        let metadata_payment = planning.reserve(64 * 1024).unwrap();
        let logical = schema();
        let physical_schema = schema();
        let observation = Arc::new(Observation::default());
        let observed = Arc::clone(&observation);
        let source = funded_blocking_batch_source(
            Arc::clone(&logical),
            W,
            planning.clone(),
            move |_, _, working| -> datafusion::common::Result<BlockingBatches> {
                let input = physical(&working, &observed, Arc::clone(&physical_schema));
                let quote = requested_wrapper_bytes(&input, &logical).unwrap();
                PANIC_AT_STEP.with(|selected| selected.set(Some(stage)));
                let (result, trace) = super::super::append_test_alloc::capture(|| {
                    catch_unwind(AssertUnwindSafe(|| {
                        forward(input, Arc::clone(&logical), &working)
                    }))
                });
                PANIC_AT_STEP.with(|selected| selected.set(None));
                assert!(
                    trace.peak <= quote,
                    "unwind step {stage}: {trace:?}; quote={quote}"
                );
                assert_eq!(
                    trace.live, 0,
                    "all new source containers freed at unwind step {stage}: {trace:?}"
                );
                assert!(result.is_err(), "stage {stage} was reached");
                assert_eq!(observed.physical_drops.load(Ordering::Acquire), 1);
                assert_eq!(observed.live_buffers.load(Ordering::Acquire), 0);
                assert_eq!(observed.early_physical_drops.load(Ordering::Acquire), 0);
                // No leaked logical wrapper charge remains in the original W.
                let controls = funded_source_execution_control_bytes().unwrap();
                let entire_remainder = working.reserve(W - controls).unwrap();
                drop(entire_remainder);
                observed.assertion_ran.store(true, Ordering::Release);
                Ok(Box::new(std::iter::empty()))
            },
        )
        .unwrap();
        assert!(
            collect(source.execute(current.task_ctx()))
                .await
                .unwrap()
                .is_empty()
        );
        source.drain.close_and_wait().await.unwrap();
        assert!(observation.assertion_ran.load(Ordering::Acquire));
        drop(source);
        drop(metadata_payment);
        drop(planning);
        drop(current);
        assert_eq!(pool.reserved(), 0);
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn zero_length_raw_buffer_still_owns_the_original_physical_and_wrapper_payment() {
    let (pool, current, planning) = context();
    let metadata_payment = planning.reserve(64 * 1024).unwrap();
    let logical = Arc::new(Schema::new(vec![Field::new("text", DataType::Utf8, true)]));
    let observation = Arc::new(Observation::default());
    let observed = Arc::clone(&observation);
    let source = funded_blocking_batch_source(
        Arc::clone(&logical),
        W,
        planning.clone(),
        move |_, _, working| -> datafusion::common::Result<BlockingBatches> {
            let memory = working.reserve(PHYSICAL_BYTES).unwrap();
            let array: ArrayRef = Arc::new(
                StringArray::try_new(
                    OffsetBuffer::new(ScalarBuffer::new(
                        tracked(Buffer::from_vec(vec![0_i32]), &observed),
                        0,
                        1,
                    )),
                    tracked(Buffer::from_vec(Vec::<u8>::new()), &observed),
                    None,
                )
                .unwrap(),
            );
            let input = LeasedBatch::from_parts((
                RecordBatch::try_new(Arc::clone(&logical), vec![array]).unwrap(),
                0,
                PhysicalPayment {
                    observation: Arc::clone(&observed),
                    _memory: memory,
                },
            ));
            let (batch, _) = forward(input, Arc::clone(&logical), &working).unwrap();
            assert_eq!(batch.num_rows(), 0);
            Ok(Box::new(std::iter::once(Ok(batch))))
        },
    )
    .unwrap();
    let mut batches = collect(source.execute(current.task_ctx())).await.unwrap();
    source.drain.close_and_wait().await.unwrap();
    let batch = batches.pop().unwrap();
    let last = concrete::<StringArray>(batch.column(0))
        .unwrap()
        .values()
        .clone();
    assert!(last.is_empty());
    drop(batch);
    drop(batches);
    drop(source);
    drop(metadata_payment);
    drop(planning);
    drop(current);
    assert_eq!(observation.live_buffers.load(Ordering::Acquire), 1);
    assert_eq!(observation.physical_drops.load(Ordering::Acquire), 0);
    assert_eq!(pool.reserved(), P + W);
    drop(last);
    assert_eq!(observation.physical_drops.load(Ordering::Acquire), 1);
    assert_eq!(observation.early_physical_drops.load(Ordering::Acquire), 0);
    assert_eq!(pool.reserved(), 0);
}
