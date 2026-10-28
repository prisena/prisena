use super::*;
use crate::{encoding_scope::QueryEncodingScope, query_funding::QueryPlanningOwner};
use bytes::Bytes;
use datafusion::{
    arrow::buffer::{NullBuffer, OffsetBuffer, ScalarBuffer},
    execution::{
        config::SessionConfig,
        context::SessionContext,
        memory_pool::{GreedyMemoryPool, MemoryPool},
        runtime_env::RuntimeEnvBuilder,
    },
    parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder,
};
use std::io::{self, Write};

fn window(columns: usize, limit: u64) -> RowsWindow<'static> {
    RowsWindow {
        offset: 0,
        limit,
        total: None,
        scope: &[],
        unavailable: None,
        total_columns: columns as u64,
        annotations: &[],
        notes: &[],
        warnings: &[],
    }
}
fn context() -> (Arc<dyn MemoryPool>, SessionContext) {
    let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(512 * 1024 * 1024));
    let rt = RuntimeEnvBuilder::new()
        .with_memory_pool(pool.clone())
        .build_arc()
        .unwrap();
    (
        pool,
        SessionContext::new_with_config_rt(SessionConfig::new(), rt),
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
            return Err(io::ErrorKind::WriteZero.into());
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn batch(columns: Vec<ArrayRef>) -> RecordBatch {
    let schema = Arc::new(Schema::new(
        columns
            .iter()
            .enumerate()
            .map(|(i, a)| Field::new(format!("c{i}"), a.data_type().clone(), true))
            .collect::<Vec<_>>(),
    ));
    RecordBatch::try_new(schema, columns).unwrap()
}
fn complex() -> RecordBatch {
    let longs: ArrayRef = Arc::new(Int64Array::from(vec![
        Some(1),
        None,
        Some(3),
        Some(4),
        Some(5),
    ]));
    let text: ArrayRef = Arc::new(StringArray::from(vec![
        Some("discard"),
        None,
        Some("字🙂"),
        Some(""),
        Some("tail"),
    ]));
    let structure = StructArray::new(
        vec![
            Arc::new(Field::new("n", DataType::Int64, true)),
            Arc::new(Field::new("text", DataType::Utf8, true)),
        ]
        .into(),
        vec![longs, text],
        Some(NullBuffer::from(vec![true, false, true, true, true])),
    );
    let list = ListArray::new(
        Arc::new(Field::new("item", structure.data_type().clone(), true)),
        OffsetBuffer::new(ScalarBuffer::from(vec![0, 1, 1, 4, 5])),
        Arc::new(structure),
        None,
    )
    .slice(1, 3);
    let entries = StructArray::new(
        vec![
            Arc::new(Field::new("key", DataType::Utf8, false)),
            Arc::new(Field::new("value", DataType::Float32, true)),
        ]
        .into(),
        vec![
            Arc::new(StringArray::from(vec!["a", "b", "c", "d"])),
            Arc::new(Float32Array::from(vec![Some(1.), None, Some(3.), Some(4.)])),
        ],
        None,
    );
    let map = MapArray::new(
        Arc::new(Field::new("entries", entries.data_type().clone(), false)),
        OffsetBuffer::new(ScalarBuffer::from(vec![0, 1, 1, 3, 4])),
        entries,
        None,
        false,
    )
    .slice(1, 3);
    batch(vec![
        Arc::new(
            BooleanArray::from(vec![Some(true), None, Some(false), Some(true), Some(false)])
                .slice(1, 3),
        ),
        Arc::new(list),
        Arc::new(map),
        Arc::new(Date32Array::from(vec![1, 2, 3])),
        Arc::new(TimestampMicrosecondArray::from(vec![1, 2, 3])),
        Arc::new(
            Decimal128Array::from(vec![Some(1), None, Some(123456)])
                .with_precision_and_scale(10, 5)
                .unwrap(),
        ),
    ])
}
fn compare_and_meter(batches: &[RecordBatch], maximum: usize) {
    let schema = batches[0].schema();
    let rows = batches.iter().map(RecordBatch::num_rows).sum::<usize>();
    let win = window(schema.fields().len(), rows as u64);
    let (q, stats) = crate::funding_test_alloc::measure(|| {
        staged_rows_frame_quote(&schema, batches, &win, RowsArrayBounds::default())
    });
    let q = q.unwrap();
    assert_eq!(stats.calls, 0);
    assert!(!stats.overflow);
    assert!(
        q.working_bytes() < 512 * 1024 * 1024,
        "actual fixture must fit original shared pool"
    );
    let (pool, ctx) = context();
    let task = ctx.task_ctx();
    let p = QueryPlanningOwner::admit(&task, 16 * 1024).unwrap();
    let mut scope = QueryEncodingScope::bind(&p, &task, q.working_bytes()).unwrap();
    let work = scope.enter(&p, &task).unwrap();
    let mut out = Fixed::new(maximum);
    let (r, stats) = crate::funding_test_alloc::measure(|| {
        encode_staged_rows_frame_with_source_funding(
            &work,
            schema.clone(),
            batches,
            win,
            RowsArrayBounds::default(),
            maximum as u64,
            &mut out,
        )
    });
    r.unwrap();
    assert!(!stats.overflow);
    assert!(
        stats.requested <= q.scratch_bytes(),
        "requested {} invoice {}",
        stats.requested,
        q.scratch_bytes()
    );
    assert!(stats.peak <= q.scratch_bytes());
    assert_eq!(work.logical_live(), working_control_bytes(0).unwrap());
    let expected_window = window(schema.fields().len(), rows as u64);
    let expected = crate::document_support::encode_rows_frame_from_iter(
        schema,
        batches.iter().cloned().map(Ok),
        expected_window,
        maximum as u64,
    )
    .unwrap();
    assert_eq!(out.bytes, expected);
    drop(work);
    drop(scope);
    drop(p);
    drop(task);
    drop(ctx);
    assert_eq!(pool.reserved(), 0);
}
#[test]
fn unaligned_null_bool_nested_list_map_struct_temporal_decimal_use_the_original_encoder() {
    compare_and_meter(&[complex()], 128 * 1024);
}
#[test]
fn original_official_hudi_nested_parquet_is_an_input_oracle_not_source_authority() {
    // Exact existing Hudi ZIP-derived test member, independently decoded only
    // as a test input. This SDK test does not qualify checked/native admission.
    const BYTES: &[u8] = include_bytes!(
        "../../../plugins/formats/hudi/native/checks/mor_identity/testdata/base-10.parquet"
    );
    let batches = ParquetRecordBatchReaderBuilder::try_new(Bytes::from_static(BYTES))
        .unwrap()
        .with_batch_size(100)
        .build()
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(!batches.is_empty());
    assert!(batches.iter().map(RecordBatch::num_rows).sum::<usize>() <= 100);
    compare_and_meter(&batches, 2 * 1024 * 1024);
}
#[test]
fn top_unicode_binary_rebuild_and_byte_trim_preserve_canonical_bytes() {
    let text = "🦀".repeat(ROWS_CELL_CHARACTERS + 1);
    let binary = vec![0xff; ROWS_CELL_CHARACTERS + 1];
    let b = batch(vec![
        Arc::new(StringArray::from(vec![
            Some(text.as_str()),
            None,
            Some(""),
            Some(text.as_str()),
        ])),
        Arc::new(BinaryArray::from(vec![
            Some(binary.as_slice()),
            None,
            Some(&[][..]),
            Some(binary.as_slice()),
        ])),
    ]);
    compare_and_meter(&[b], 24 * 1024);
}
#[test]
fn tiny_visible_list_still_prices_and_bounds_large_child_to_data_graph() {
    let child: ArrayRef = Arc::new(Int32Array::from((0..32000).collect::<Vec<_>>()));
    let a = ListArray::new(
        Arc::new(Field::new("item", DataType::Int32, false)),
        OffsetBuffer::new(ScalarBuffer::from(vec![0, 1])),
        child,
        None,
    );
    let b = batch(vec![Arc::new(a)]);
    compare_and_meter(std::slice::from_ref(&b), 64 * 1024);
    let narrow = RowsArrayBounds {
        elements: 100,
        ..RowsArrayBounds::default()
    };
    assert_eq!(
        staged_rows_frame_quote(&b.schema(), std::slice::from_ref(&b), &window(1, 1), narrow),
        Err(FundingError::Capacity)
    );
}
#[test]
fn recursive_display_and_field_metadata_are_borrowed_before_the_constructor() {
    let m = (0..64)
        .map(|i| (format!("k{i}"), "quoted \" \\ 🙂".repeat(3)))
        .collect::<HashMap<_, _>>();
    let value: ArrayRef = Arc::new(Int64Array::from(vec![1, 2, 3]));
    let s = StructArray::new(
        vec![Arc::new(
            Field::new("strange \" child", DataType::Int64, false).with_metadata(m),
        )]
        .into(),
        vec![value],
        None,
    );
    compare_and_meter(&[batch(vec![Arc::new(s)])], 128 * 1024);
}
#[test]
fn typed_empty_has_two_schema_messages_and_no_phantom_batches() {
    let schema = complex().schema();
    let win = window(schema.fields().len(), 100);
    let (q, stats) = crate::funding_test_alloc::measure(|| {
        staged_rows_frame_quote(&schema, &[], &win, RowsArrayBounds::default())
    });
    let q = q.unwrap();
    assert_eq!(stats.calls, 0);
    assert_eq!(q.schema_messages(), 2);
    assert_eq!(q.batch_messages(), 0);
    assert_eq!(q.rows(), 0);
    let (pool, ctx) = context();
    let task = ctx.task_ctx();
    let p = QueryPlanningOwner::admit(&task, 16 * 1024).unwrap();
    let mut scope = QueryEncodingScope::bind(&p, &task, q.working_bytes()).unwrap();
    let w = scope.enter(&p, &task).unwrap();
    let mut out = Fixed::new(128 * 1024);
    let (r, stats) = crate::funding_test_alloc::measure(|| {
        encode_staged_rows_frame_with_source_funding(
            &w,
            schema,
            &[],
            win,
            RowsArrayBounds::default(),
            128 * 1024,
            &mut out,
        )
    });
    r.unwrap();
    assert!(stats.requested <= q.scratch_bytes());
    assert!(!stats.overflow);
    let (h, _, bs) = crate::tabular_frame::decode_frame(&out.bytes);
    assert_eq!(h["retainedRows"], 0);
    assert!(bs.is_empty());
    drop(w);
    drop(scope);
    drop(p);
    drop(task);
    drop(ctx);
    assert_eq!(pool.reserved(), 0);
}
#[test]
fn exact_staging_backing_and_encoder_one_less_refusal_are_prior_to_writes() {
    let (q, s) = crate::funding_test_alloc::measure(|| rows_staging_quote(100));
    let q = q.unwrap();
    assert_eq!(s.calls, 0);
    assert_eq!(
        q.scratch_bytes(),
        Layout::array::<RecordBatch>(100).unwrap().size()
    );
    assert!(rows_staging_quote(101).is_err());
    let b = complex();
    let batches = [b];
    let schema = batches[0].schema();
    let win = window(schema.fields().len(), 3);
    let quote =
        staged_rows_frame_quote(&schema, &batches, &win, RowsArrayBounds::default()).unwrap();
    let (pool, ctx) = context();
    let task = ctx.task_ctx();
    let p = QueryPlanningOwner::admit(&task, 16 * 1024).unwrap();
    let mut scope = QueryEncodingScope::bind(&p, &task, quote.working_bytes() - 1).unwrap();
    let w = scope.enter(&p, &task).unwrap();
    let mut out = Fixed::new(64 * 1024);
    let r = encode_staged_rows_frame_with_source_funding(
        &w,
        schema.clone(),
        &batches,
        win,
        RowsArrayBounds::default(),
        64 * 1024,
        &mut out,
    );
    assert_eq!(
        r.unwrap_err(),
        AdapterFailure::new("resourceLimit", "nested-rows-encoding")
    );
    assert!(out.bytes.is_empty());
    assert_eq!(w.logical_live(), working_control_bytes(0).unwrap());
    assert_eq!(batches[0].num_rows(), 3);
    drop(w);
    drop(scope);
    drop(p);
    drop(task);
    drop(ctx);
    assert_eq!(pool.reserved(), 0);
}
#[test]
fn bounds_schema_mismatch_unsupported_types_and_input_wide_work_fail_without_allocation() {
    let b = complex();
    let bounds = RowsArrayBounds {
        work_steps: 0,
        ..RowsArrayBounds::default()
    };
    let (r, s) = crate::funding_test_alloc::measure(|| {
        staged_rows_frame_quote(
            &b.schema(),
            std::slice::from_ref(&b),
            &window(b.num_columns(), 3),
            bounds,
        )
    });
    assert_eq!(r, Err(FundingError::Capacity));
    assert_eq!(s.calls, 0);
    let wrong = Schema::new(vec![Field::new("different", DataType::Int64, false)]);
    assert!(
        staged_rows_frame_quote(
            &wrong,
            std::slice::from_ref(&b),
            &window(1, 3),
            RowsArrayBounds::default()
        )
        .is_err()
    );
    let unsupported = Schema::new(vec![Field::new("x", DataType::LargeUtf8, true)]);
    assert!(
        staged_rows_frame_quote(
            &unsupported,
            &[],
            &window(1, 100),
            RowsArrayBounds::default()
        )
        .is_err()
    );
    let empty = RecordBatch::new_empty(b.schema());
    assert!(
        staged_rows_frame_quote(
            &b.schema(),
            &[empty],
            &window(b.num_columns(), 3),
            RowsArrayBounds::default()
        )
        .is_err()
    );
}
#[test]
fn final_writer_error_returns_original_encoder_failure_and_releases_scratch() {
    let b = complex();
    let schema = b.schema();
    let batches = [b];
    let win = window(schema.fields().len(), 3);
    let q = staged_rows_frame_quote(&schema, &batches, &win, RowsArrayBounds::default()).unwrap();
    let (pool, ctx) = context();
    let task = ctx.task_ctx();
    let p = QueryPlanningOwner::admit(&task, 16 * 1024).unwrap();
    let mut scope = QueryEncodingScope::bind(&p, &task, q.working_bytes()).unwrap();
    let w = scope.enter(&p, &task).unwrap();
    let mut out = Fixed::new(1);
    let (r, s) = crate::funding_test_alloc::measure(|| {
        encode_staged_rows_frame_with_source_funding(
            &w,
            schema,
            &batches,
            win,
            RowsArrayBounds::default(),
            128 * 1024,
            &mut out,
        )
    });
    assert!(r.is_err());
    assert!(s.requested <= q.scratch_bytes());
    assert!(!s.overflow);
    assert_eq!(w.logical_live(), working_control_bytes(0).unwrap());
    assert_eq!(batches[0].num_rows(), 3);
    drop(w);
    drop(scope);
    drop(p);
    drop(task);
    drop(ctx);
    assert_eq!(pool.reserved(), 0);
}

use crate::rows_annotation_funding::tests::{annotations, past_the_caps, scope};

#[test]
fn scope_and_annotations_are_priced_within_the_invoice_and_frame_as_the_unfunded_encoder() {
    let batches = [complex()];
    let schema = batches[0].schema();
    let columns = schema.fields().len();
    let crumbs = scope();
    let notes = annotations(3);
    let scoped = || {
        let mut window = window(columns, 3);
        window.scope = &crumbs;
        window.annotations = &notes;
        window
    };
    // The invoice, the funded encoder's measured requests and its frame.
    let funded = |window: RowsWindow<'_>| {
        let (q, stats) = crate::funding_test_alloc::measure(|| {
            staged_rows_frame_quote(&schema, &batches, &window, RowsArrayBounds::default())
        });
        let q = q.unwrap();
        assert_eq!(stats.calls, 0);
        let (pool, ctx) = context();
        let task = ctx.task_ctx();
        let p = QueryPlanningOwner::admit(&task, 16 * 1024).unwrap();
        let mut scope = QueryEncodingScope::bind(&p, &task, q.working_bytes()).unwrap();
        let work = scope.enter(&p, &task).unwrap();
        let mut out = Fixed::new(128 * 1024);
        let (r, stats) = crate::funding_test_alloc::measure(|| {
            encode_staged_rows_frame_with_source_funding(
                &work,
                schema.clone(),
                &batches,
                window,
                RowsArrayBounds::default(),
                128 * 1024,
                &mut out,
            )
        });
        r.unwrap();
        assert!(!stats.overflow);
        assert!(
            stats.requested <= q.scratch_bytes(),
            "requested {} invoice {}",
            stats.requested,
            q.scratch_bytes()
        );
        drop(work);
        drop(scope);
        drop(p);
        drop(task);
        drop(ctx);
        assert_eq!(pool.reserved(), 0);
        (q.scratch_bytes(), stats.requested, out.bytes)
    };
    let (invoice, requested, frame) = funded(scoped());
    // What the scope and annotations add is within what their price adds.
    let (bare_invoice, bare_requested, _) = funded(window(columns, 3));
    assert!(
        requested - bare_requested <= invoice - bare_invoice,
        "{} > {}",
        requested - bare_requested,
        invoice - bare_invoice
    );
    let expected = crate::document_support::encode_rows_frame_from_iter(
        schema.clone(),
        batches.iter().cloned().map(Ok),
        scoped(),
        128 * 1024,
    )
    .unwrap();
    assert_eq!(frame, expected);
    let (header, _, _) = crate::tabular_frame::decode_frame(&frame);
    assert_eq!(header["scope"].as_array().unwrap().len(), 3);
    assert_eq!(
        header["annotations"][0]["values"],
        serde_json::json!([0, 1, 2])
    );
    assert_eq!(
        header["annotations"][0]["targets"][2]["page"]["load"]["request"],
        serde_json::json!({ "file": 2 })
    );
}

#[test]
fn admission_refuses_scope_and_annotations_past_the_models_caps_without_allocating() {
    let batches = [complex()];
    let schema = batches[0].schema();
    let columns = schema.fields().len();
    past_the_caps(
        || window(columns, 3),
        |faulted| {
            let (q, stats) = crate::funding_test_alloc::measure(|| {
                staged_rows_frame_quote(&schema, &batches, faulted, RowsArrayBounds::default())
            });
            assert_eq!(q, Err(FundingError::ControlStorage));
            assert_eq!(stats.calls, 0);
        },
    );
}
