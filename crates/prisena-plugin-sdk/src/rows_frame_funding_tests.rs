use super::*;
use crate::encoding_scope::QueryEncodingScope;
use crate::query_funding::QueryPlanningOwner;
use datafusion::arrow::array::{Array, Int64Array};
use datafusion::execution::{
    config::SessionConfig,
    context::SessionContext,
    memory_pool::{GreedyMemoryPool, MemoryPool},
    runtime_env::RuntimeEnvBuilder,
};
use std::collections::HashMap;
use std::io::{self, Write};
use std::sync::atomic::{AtomicUsize, Ordering};

fn window(limit: u64) -> RowsWindow<'static> {
    RowsWindow {
        offset: 0,
        limit,
        total: None,
        scope: &[],
        unavailable: None,
        total_columns: 2,
        annotations: &[],
        notes: &[],
        warnings: &[],
    }
}
fn context() -> (Arc<dyn MemoryPool>, SessionContext) {
    let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(usize::MAX));
    let runtime = RuntimeEnvBuilder::new()
        .with_memory_pool(pool.clone())
        .build_arc()
        .unwrap();
    (
        pool,
        SessionContext::new_with_config_rt(SessionConfig::new(), runtime),
    )
}
struct Fixed {
    bytes: Vec<u8>,
    maximum: usize,
}
impl Fixed {
    fn new(maximum: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(maximum),
            maximum,
        }
    }
}
impl Write for Fixed {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.maximum - self.bytes.len() {
            return Err(io::Error::from(io::ErrorKind::WriteZero));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn schema() -> SchemaRef {
    Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("text", DataType::Utf8, true),
    ]))
}
#[test]
fn quote_is_zero_allocation_with_real_field_and_schema_metadata_above_stable_sort_stack_threshold()
{
    let metadata = (0..600)
        .map(|i| (format!("key-{i}"), "元-data".repeat(i % 7)))
        .collect::<HashMap<_, _>>();
    let base = schema();
    let large = Schema::new_with_metadata(
        vec![
            Field::new("id", DataType::Int64, false),
            Field::new("text", DataType::Utf8, true).with_metadata(metadata.clone()),
        ],
        metadata,
    );
    let base_quote = flat_rows_frame_quote(&base, &window(100)).unwrap();
    let (quote, stats) =
        crate::funding_test_alloc::measure(|| flat_rows_frame_quote(&large, &window(100)));
    let quote = quote.unwrap();
    assert_eq!(stats.calls, 0);
    assert!(quote.scratch_bytes() > base_quote.scratch_bytes());
    assert_eq!(quote.batch_messages, 1600);
    assert_eq!(quote.schema_messages, 1602);
    assert_eq!(
        quote.working_bytes(),
        working_control_bytes(0).unwrap() + quote.scratch_bytes()
    );
}
#[test]
fn original_w_exact_quote_and_one_less_refusal_precede_the_first_iterator_call() {
    let schema = schema();
    let quote = flat_rows_frame_quote(&schema, &window(4)).unwrap();
    let (pool, ctx) = context();
    let task = ctx.task_ctx();
    let p = QueryPlanningOwner::admit(&task, 16 * 1024).unwrap();
    let mut scope = QueryEncodingScope::bind(&p, &task, quote.working_bytes() - 1).unwrap();
    let work = scope.enter(&p, &task).unwrap();
    let (refused, stats) =
        crate::funding_test_alloc::measure(|| work.reserve(quote.scratch_bytes()));
    assert!(matches!(refused, Err(FundingError::Capacity)));
    assert_eq!(stats.calls, 0);
    let asked = AtomicUsize::new(0);
    let batches = std::iter::from_fn(|| {
        asked.fetch_add(1, Ordering::SeqCst);
        None
    });
    let mut writer = Fixed::new(64 * 1024);
    let failure = encode_rows_frame_with_source_funding(
        &work,
        schema.clone(),
        batches,
        window(4),
        64 * 1024,
        &mut writer,
    )
    .unwrap_err();
    assert_eq!(
        failure,
        AdapterFailure::new("resourceLimit", "rows-encoding")
    );
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    assert!(writer.bytes.is_empty());
    drop(work);
    drop(scope);
    let mut scope = QueryEncodingScope::bind(&p, &task, quote.working_bytes()).unwrap();
    let work = scope.enter(&p, &task).unwrap();
    let fee = work.reserve(quote.scratch_bytes()).unwrap();
    assert_eq!(work.logical_live(), quote.working_bytes());
    drop(fee);
    assert_eq!(work.logical_live(), working_control_bytes(0).unwrap());
    drop(work);
    drop(scope);
    drop(p);
    assert_eq!(pool.reserved(), 0);
}
#[test]
fn unicode_null_empty_original_character_limit_and_byte_trim_use_the_same_encoder_and_refund_scratch()
 {
    let schema = schema();
    let long = "🦀".repeat(ROWS_CELL_CHARACTERS + 1);
    let values = vec![Some(long.as_str()), None, Some(""), Some(long.as_str())];
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Int64Array::from(vec![0, 1, 2, 3])),
            Arc::new(StringArray::from(values)),
        ],
    )
    .unwrap();
    let (pool, ctx) = context();
    let task = ctx.task_ctx();
    let p = QueryPlanningOwner::admit(&task, 16 * 1024).unwrap();
    let quote = flat_rows_frame_quote(&schema, &window(4)).unwrap();
    let mut scope = QueryEncodingScope::bind(&p, &task, quote.working_bytes()).unwrap();
    let work = scope.enter(&p, &task).unwrap();
    let mut writer = Fixed::new(128 * 1024);
    let (result, stats) = crate::funding_test_alloc::measure(|| {
        encode_rows_frame_with_source_funding(
            &work,
            schema.clone(),
            std::iter::once(Ok(batch.clone())),
            window(4),
            128 * 1024,
            &mut writer,
        )
    });
    result.unwrap();
    // The measurement is a supplementary family check, not the invoice's
    // derivation. All source families/call counts are explicit in the quote.
    assert!(stats.requested <= quote.scratch_bytes());
    assert_eq!(work.logical_live(), working_control_bytes(0).unwrap());
    let (header, _, batches) = crate::tabular_frame::decode_frame(&writer.bytes);
    assert_eq!(header["retainedRows"], 4);
    assert_eq!(header["truncatedCells"], 2);
    let text = batches[0]
        .column(1)
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap();
    assert_eq!(text.value(0).chars().count(), ROWS_CELL_CHARACTERS);
    assert_eq!(text.value(0).len(), ROWS_CELL_CHARACTERS * 4);
    assert!(text.is_null(1));
    assert_eq!(text.value(2), "");
    let legacy = crate::document_support::encode_rows_frame_from_iter(
        schema.clone(),
        std::iter::once(Ok(batch.clone())),
        window(4),
        128 * 1024,
    )
    .unwrap();
    assert_eq!(writer.bytes, legacy);
    let mut trimmed = Fixed::new(20 * 1024);
    encode_rows_frame_with_source_funding(
        &work,
        schema,
        std::iter::once(Ok(batch)),
        window(4),
        20 * 1024,
        &mut trimmed,
    )
    .unwrap();
    let (header, _, _) = crate::tabular_frame::decode_frame(&trimmed.bytes);
    assert_eq!(header["byteLimited"], true);
    assert!(header["retainedRows"].as_u64().unwrap() < 4);
    drop(work);
    drop(scope);
    drop(p);
    drop(task);
    drop(ctx);
    assert_eq!(pool.reserved(), 0);
    // These are separately paid final bytes; no source P/W is kept merely to
    // read them after original source execution/account retirement.
    assert!(!writer.bytes.is_empty());
}
#[test]
fn binary_is_byte_truncated_and_never_interpreted_as_utf8() {
    let schema = Arc::new(Schema::new(vec![Field::new(
        "bytes",
        DataType::Binary,
        true,
    )]));
    let input = vec![0xff; ROWS_CELL_CHARACTERS + 17];
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![Arc::new(BinaryArray::from(vec![
            Some(input.as_slice()),
            None,
        ]))],
    )
    .unwrap();
    let mut window = window(2);
    window.total_columns = 1;
    let quote = flat_rows_frame_quote(&schema, &window).unwrap();
    let (pool, ctx) = context();
    let task = ctx.task_ctx();
    let p = QueryPlanningOwner::admit(&task, 16 * 1024).unwrap();
    let mut scope = QueryEncodingScope::bind(&p, &task, quote.working_bytes()).unwrap();
    let work = scope.enter(&p, &task).unwrap();
    let mut writer = Fixed::new(64 * 1024);
    encode_rows_frame_with_source_funding(
        &work,
        schema,
        std::iter::once(Ok(batch)),
        window,
        64 * 1024,
        &mut writer,
    )
    .unwrap();
    let (header, _, batches) = crate::tabular_frame::decode_frame(&writer.bytes);
    let array = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<BinaryArray>()
        .unwrap();
    assert_eq!(header["truncatedCells"], 1);
    assert_eq!(array.value(0), &input[..ROWS_CELL_CHARACTERS]);
    assert!(array.is_null(1));
    drop(work);
    drop(scope);
    drop(p);
    assert_eq!(pool.reserved(), 0);
}
#[test]
fn original_source_failure_fixed_writer_failure_and_unwind_drop_temporaries_before_w_refund() {
    let schema = schema();
    let quote = flat_rows_frame_quote(&schema, &window(4)).unwrap();
    let (pool, ctx) = context();
    let task = ctx.task_ctx();
    let p = QueryPlanningOwner::admit(&task, 16 * 1024).unwrap();
    let mut scope = QueryEncodingScope::bind(&p, &task, quote.working_bytes()).unwrap();
    let work = scope.enter(&p, &task).unwrap();
    let original = AdapterFailure::new("sourceChanged", "native-original");
    let mut writer = Fixed::new(64 * 1024);
    assert_eq!(
        encode_rows_frame_with_source_funding(
            &work,
            schema.clone(),
            std::iter::once(Err(original.clone())),
            window(4),
            64 * 1024,
            &mut writer,
        ),
        Err(original)
    );
    assert_eq!(work.logical_live(), working_control_bytes(0).unwrap());
    // This sink has the same bounded ErrorKind route as a canceled/closed
    // fixed result writer; it does not construct an arbitrary error payload.
    let mut refused = Fixed::new(0);
    assert!(
        encode_rows_frame_with_source_funding(
            &work,
            schema.clone(),
            std::iter::empty(),
            window(4),
            64 * 1024,
            &mut refused,
        )
        .is_err()
    );
    assert_eq!(work.logical_live(), working_control_bytes(0).unwrap());
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let iter = std::iter::from_fn(|| -> Option<Result<RecordBatch, AdapterFailure>> {
            panic!("real iterator panic after original-W source reservation")
        });
        let _ = encode_rows_frame_with_source_funding(
            &work,
            schema,
            iter,
            window(4),
            64 * 1024,
            &mut writer,
        );
    }));
    assert!(panic.is_err());
    assert_eq!(work.logical_live(), working_control_bytes(0).unwrap());
    drop(work);
    drop(scope);
    drop(p);
    assert_eq!(pool.reserved(), 0);
}
#[test]
fn admission_rejects_wider_rows_nested_types_and_bad_names_without_allocating() {
    let schema = schema();
    let nested = Schema::new(vec![Field::new(
        "nested",
        DataType::List(Arc::new(Field::new("item", DataType::Int64, true))),
        true,
    )]);
    let bad_name = Schema::new(vec![Field::new("", DataType::Int64, true)]);
    for (schema, limit) in [
        (schema.as_ref(), 0),
        (schema.as_ref(), 101),
        (&nested, 2),
        (&bad_name, 2),
    ] {
        let (quote, stats) =
            crate::funding_test_alloc::measure(|| flat_rows_frame_quote(schema, &window(limit)));
        assert!(matches!(quote, Err(FundingError::ControlStorage)));
        assert_eq!(stats.calls, 0);
    }
    let too_wide = Schema::new(
        (0..17)
            .map(|i| Field::new(format!("f{i}"), DataType::Int64, true))
            .collect::<Vec<_>>(),
    );
    let mut request = window(2);
    request.total_columns = 17;
    assert_eq!(
        flat_rows_frame_quote(&too_wide, &request),
        Err(FundingError::ControlStorage)
    );
}

#[test]
fn flattened_fields_nine_prices_each_exact_singleton_separately_from_the_outer_collect() {
    let schema = Schema::new(
        (0..9)
            .map(|i| Field::new(format!("f{i}"), DataType::Int64, false))
            .collect::<Vec<_>>(),
    );
    let (flattened, stats) = crate::funding_test_alloc::measure(|| schema.flattened_fields());
    assert_eq!(flattened.len(), 9);
    // Locked 64-bit std: outer capacities 4/8/16, nine exact vec![self]s.
    let pointer = Layout::new::<&Field>().size();
    assert_eq!(pointer, 8);
    assert_eq!(stats.requested, (4 + 8 + 16 + 9) * pointer);
    assert_eq!(stats.calls, 3 + 9);
    let outer = vector(9, Layout::new::<&Field>()).unwrap();
    let singletons = flattened_field_singletons(9).unwrap();
    assert_eq!(outer, 288);
    assert_eq!(singletons, 72);
    assert!(stats.requested > outer);
    assert!(stats.requested <= outer + singletons);
    for columns in [0, 1, 9, MAX_FLAT_ROWS_COLUMNS] {
        assert_eq!(
            flattened_field_singletons(columns).unwrap(),
            columns * pointer
        );
    }
    assert_eq!(
        flattened_field_singletons(usize::MAX),
        Err(FundingError::Arithmetic)
    );
}

#[test]
fn each_byte_finish_has_its_own_two_push_buffer_vector_family() {
    use datafusion::arrow::array::ArrayDataBuilder;

    let offsets = Buffer::from_slice_ref([0_i32, 1]);
    let values = Buffer::from_slice_ref(*b"x");
    for data_type in [DataType::Utf8, DataType::Binary] {
        for arrays in [0, 1, 9, MAX_FLAT_ROWS] {
            // These are the actual two add_buffer calls made by every
            // GenericByteBuilder::finish, isolated from its other families.
            let ((), stats) = crate::funding_test_alloc::measure(|| {
                for _ in 0..arrays {
                    std::hint::black_box(
                        ArrayDataBuilder::new(data_type.clone())
                            .len(1)
                            .add_buffer(offsets.clone())
                            .add_buffer(values.clone()),
                    );
                }
            });
            let exact = arrays * 4 * Layout::new::<Buffer>().size();
            assert_eq!(stats.calls, arrays);
            assert_eq!(stats.requested, exact);
            assert_eq!(
                rebuilt_byte_array_buffers(arrays).unwrap(),
                arrays * vector(2, Layout::new::<Buffer>()).unwrap()
            );
            assert!(stats.requested <= rebuilt_byte_array_buffers(arrays).unwrap());
        }
    }
    assert_eq!(
        rebuilt_byte_array_buffers(usize::MAX),
        Err(FundingError::Arithmetic)
    );
}

#[test]
fn repeated_one_row_utf8_and_binary_truncation_executes_each_paid_finish_family() {
    let schema = Arc::new(Schema::new(vec![
        Field::new("text", DataType::Utf8, false),
        Field::new("bytes", DataType::Binary, false),
    ]));
    let text = "🦀".repeat(ROWS_CELL_CHARACTERS + 1);
    let bytes = vec![0xff; ROWS_CELL_CHARACTERS + 1];
    let batches = (0..9)
        .map(|_| {
            RecordBatch::try_new(
                schema.clone(),
                vec![
                    Arc::new(StringArray::from(vec![text.as_str()])),
                    Arc::new(BinaryArray::from(vec![bytes.as_slice()])),
                ],
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    let quote = flat_rows_frame_quote(&schema, &window(9)).unwrap();
    let (pool, ctx) = context();
    let task = ctx.task_ctx();
    let p = QueryPlanningOwner::admit(&task, 16 * 1024).unwrap();
    let mut scope = QueryEncodingScope::bind(&p, &task, quote.working_bytes()).unwrap();
    let work = scope.enter(&p, &task).unwrap();
    let mut writer = Fixed::new(512 * 1024);
    let (encoded, stats) = crate::funding_test_alloc::measure(|| {
        encode_rows_frame_with_source_funding(
            &work,
            schema,
            batches.into_iter().map(Ok),
            window(9),
            512 * 1024,
            &mut writer,
        )
    });
    encoded.unwrap();
    // Supplemental whole-run observation. The two independent request-family
    // tests above establish their own invoices without borrowing this total.
    assert!(stats.requested <= quote.scratch_bytes());
    assert_eq!(work.logical_live(), working_control_bytes(0).unwrap());
    let (header, _, decoded) = crate::tabular_frame::decode_frame(&writer.bytes);
    assert_eq!(header["retainedRows"], 9);
    assert_eq!(header["truncatedCells"], 18);
    assert_eq!(decoded.iter().map(RecordBatch::num_rows).sum::<usize>(), 9);
    for batch in &decoded {
        let text = batch
            .column(0)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        let binary = batch
            .column(1)
            .as_any()
            .downcast_ref::<BinaryArray>()
            .unwrap();
        for row in 0..batch.num_rows() {
            assert_eq!(text.value(row).chars().count(), ROWS_CELL_CHARACTERS);
            assert_eq!(text.value(row).len(), 4 * ROWS_CELL_CHARACTERS);
            assert_eq!(binary.value(row), &bytes[..ROWS_CELL_CHARACTERS]);
        }
    }
    drop(work);
    drop(scope);
    drop(p);
    drop(task);
    drop(ctx);
    assert_eq!(pool.reserved(), 0);
    // For c rebuilt arrays and sum(m_i)<=r: initial exact offset requests plus
    // each empty builder's reset push are <=4r+20c<=24r<=64r, in the SAME family.
    for rows in 1..=MAX_FLAT_ROWS {
        let old_offset_family = rows * round((rows + 1) * 4, 64).unwrap();
        for arrays in 1..=rows {
            assert!(4 * rows + 20 * arrays <= 24 * rows);
            assert!(24 * rows <= old_offset_family);
        }
    }
}

use crate::rows_annotation_funding::tests::{annotations, past_the_caps, scope};

#[test]
fn scope_and_annotations_are_priced_within_the_quote_and_frame_as_the_unfunded_encoder() {
    let schema = schema();
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Int64Array::from(vec![0, 1, 2, 3])),
            Arc::new(StringArray::from(vec![
                Some("a"),
                None,
                Some("c"),
                Some("d"),
            ])),
        ],
    )
    .unwrap();
    let crumbs = scope();
    let notes = annotations(4);
    let request = || {
        let mut request = window(4);
        request.scope = &crumbs;
        request.annotations = &notes;
        request
    };
    // The quote prices the new families without allocating.
    let (quote, stats) =
        crate::funding_test_alloc::measure(|| flat_rows_frame_quote(&schema, &request()));
    let quote = quote.unwrap();
    assert_eq!(stats.calls, 0);
    assert!(
        quote.scratch_bytes()
            > flat_rows_frame_quote(&schema, &window(4))
                .unwrap()
                .scratch_bytes()
    );
    // The funded encoder's measured requests and frame for one window.
    let funded = |request: RowsWindow<'_>, quote: &FlatRowsFrameQuote| {
        let (pool, ctx) = context();
        let task = ctx.task_ctx();
        let p = QueryPlanningOwner::admit(&task, 16 * 1024).unwrap();
        let mut encoding = QueryEncodingScope::bind(&p, &task, quote.working_bytes()).unwrap();
        let work = encoding.enter(&p, &task).unwrap();
        let mut writer = Fixed::new(128 * 1024);
        let (result, stats) = crate::funding_test_alloc::measure(|| {
            encode_rows_frame_with_source_funding(
                &work,
                schema.clone(),
                std::iter::once(Ok(batch.clone())),
                request,
                128 * 1024,
                &mut writer,
            )
        });
        result.unwrap();
        drop(work);
        drop(encoding);
        drop(p);
        drop(task);
        drop(ctx);
        assert_eq!(pool.reserved(), 0);
        (stats.requested, writer.bytes)
    };
    let (requested, frame) = funded(request(), &quote);
    assert!(
        requested <= quote.scratch_bytes(),
        "{requested} > {}",
        quote.scratch_bytes()
    );
    // What the scope and annotations add is within what their price adds, so
    // the rest of the quote's margin hides no shortfall of theirs.
    let bare = flat_rows_frame_quote(&schema, &window(4)).unwrap();
    let (bare_requested, _) = funded(window(4), &bare);
    assert!(
        requested - bare_requested <= quote.scratch_bytes() - bare.scratch_bytes(),
        "{} > {}",
        requested - bare_requested,
        quote.scratch_bytes() - bare.scratch_bytes()
    );
    let legacy = crate::document_support::encode_rows_frame_from_iter(
        schema.clone(),
        std::iter::once(Ok(batch.clone())),
        request(),
        128 * 1024,
    )
    .unwrap();
    assert_eq!(frame, legacy);
    let (header, _, _) = crate::tabular_frame::decode_frame(&frame);
    assert_eq!(header["scope"].as_array().unwrap().len(), 3);
    assert_eq!(
        header["annotations"][0]["values"],
        serde_json::json!([0, 1, 2, 0])
    );
    assert_eq!(
        header["annotations"][0]["targets"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        header["annotations"][1]["values"],
        serde_json::json!([7, null, 7, null])
    );
    assert_eq!(
        header["annotations"][0]["targets"][2]["page"]["load"]["request"],
        serde_json::json!({ "file": 2 })
    );
}

#[test]
fn admission_refuses_scope_and_annotations_past_the_models_caps_without_allocating() {
    let schema = schema();
    past_the_caps(
        || window(2),
        |faulted| {
            let (quote, stats) =
                crate::funding_test_alloc::measure(|| flat_rows_frame_quote(&schema, faulted));
            assert_eq!(quote, Err(FundingError::ControlStorage));
            assert_eq!(stats.calls, 0);
        },
    );
}
