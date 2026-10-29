//! Ported source-only Preview tests against shared b824; all UNRUN here. The fixture's
//! Session/Task/pool is source-neutral constructor scaffolding, not an actual
//! local Job/receiver/Some proof. No result issuer or held member ID is faked.
//! Fixed test sink storage is caller-owned before measurements, never source
//! P/W or claimed durable receiver credit. The production helper returns only
//! the actual receiver's AdapterPayload, and never exposes this test buffer.
use super::*;

/// The longest data file name a page title keeps whole.
static LONGEST_NAME: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| "x".repeat(prisena_model::document::MAX_LABEL_BYTES));
use datafusion::arrow::array::{Int32Array, StringArray};
use datafusion::arrow::datatypes::{Field, Schema};
use datafusion::execution::{
    TaskContext,
    config::SessionConfig,
    context::SessionContext,
    memory_pool::{GreedyMemoryPool, MemoryPool},
    runtime_env::RuntimeEnvBuilder,
};
use prisena_plugin_sdk::tabular_frame::decode_frame;
use std::io::{self, Write};
use std::sync::{
    Weak,
    atomic::{AtomicBool, Ordering},
};

const SOURCE_FIXTURE: usize = 256 * 1024;
struct Values {
    _schema: SchemaRef,
    dropped: Arc<AtomicBool>,
    _source_fixture: PlanningLease,
}
impl Drop for Values {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}
struct Fixture {
    pool: Arc<dyn MemoryPool>,
    context: SessionContext,
    task: Arc<TaskContext>,
    planning: QueryPlanningOwner,
    schema: SchemaRef,
    values: Arc<Values>,
    dropped: Arc<AtomicBool>,
    quote: CollectorQuote,
    pbytes: usize,
}
struct Fixed {
    bytes: Vec<u8>,
    written: usize,
}
impl Fixed {
    fn new() -> Self {
        Self {
            bytes: vec![0; MAX_ROWS_RESPONSE_BYTES as usize],
            written: 0,
        }
    }
    fn frame(&self) -> &[u8] {
        &self.bytes[..self.written]
    }
}
impl Write for Fixed {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.bytes.len() - self.written {
            return Err(io::ErrorKind::WriteZero.into());
        }
        self.bytes[self.written..self.written + bytes.len()].copy_from_slice(bytes);
        self.written += bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Fixture {
    fn new(text: bool) -> Self {
        Self::with_schema(Arc::new(Schema::new(vec![Field::new(
            "value",
            if text {
                DataType::Utf8
            } else {
                DataType::Int32
            },
            false,
        )])))
    }
    fn with_schema(schema: SchemaRef) -> Self {
        Self::with_extra(schema, 0)
    }
    /// `extra` P beside the collector's, as a window's facts take, with room
    /// on the pool for an annotated window's encoding.
    fn with_extra(schema: SchemaRef, extra: usize) -> Self {
        let quote = CollectorQuote::maximum().unwrap();
        let pbytes = QueryPlanningOwner::control_bytes().unwrap()
            + SOURCE_FIXTURE
            + quote.total().unwrap()
            + extra;
        let warnings = [JOB_ROW_WARNING.to_owned()];
        let maximum = RowsWindow {
            offset: 0,
            limit: 100,
            total: None,
            scope: &[],
            unavailable: None,
            total_columns: schema.fields().len() as u64,
            annotations: &[],
            notes: &[],
            warnings: &warnings,
        };
        let encoding = flat_rows_frame_quote(&schema, &maximum)
            .unwrap()
            .working_bytes();
        let pool: Arc<dyn MemoryPool> =
            Arc::new(GreedyMemoryPool::new(pbytes + encoding + 16 * extra));
        let runtime = RuntimeEnvBuilder::new()
            .with_memory_pool(Arc::clone(&pool))
            .build_arc()
            .unwrap();
        let context = SessionContext::new_with_config_rt(SessionConfig::new(), runtime);
        let task = context.task_ctx();
        let planning = QueryPlanningOwner::admit(&task, pbytes).unwrap();
        let storage = planning.reserve(SOURCE_FIXTURE).unwrap();
        let dropped = Arc::new(AtomicBool::new(false));
        let values = Arc::new(Values {
            _schema: Arc::clone(&schema),
            dropped: Arc::clone(&dropped),
            _source_fixture: storage,
        });
        Self {
            pool,
            context,
            task,
            planning,
            schema,
            values,
            dropped,
            quote,
            pbytes,
        }
    }
    fn payment(&self) -> Arc<Payment> {
        Payment::prepare(&self.planning, self.quote, |_| Ok(())).unwrap()
    }
    fn collector(&self, window: Window) -> Collector {
        Collector::new(
            Arc::clone(&self.schema),
            window,
            self.payment(),
            RetainedValueOwner::from_arc(self.values.clone()),
            Facts::none(),
        )
        .unwrap()
    }
    fn batch(&self, values: std::ops::Range<i32>) -> RecordBatch {
        RecordBatch::try_new(
            Arc::clone(&self.schema),
            vec![Arc::new(Int32Array::from_iter_values(values))],
        )
        .unwrap()
    }
    fn encode(&self, completed: Completed, maximum: u64) -> Result<Fixed, AdapterFailure> {
        let mut writer = Fixed::new(); // caller-owned sink; before source scope.
        let quote = completed.encoding_quote().unwrap();
        let mut scope =
            QueryEncodingScope::bind(&self.planning, &self.task, quote.working_bytes()).unwrap();
        let work = scope.enter(&self.planning, &self.task).unwrap();
        let outcome = completed.encode_with_work(&work, maximum, &mut writer);
        drop(work);
        drop(scope);
        outcome.map(|()| writer)
    }
    fn retire(self) -> Arc<dyn MemoryPool> {
        let pool = Arc::clone(&self.pool);
        drop(self);
        pool
    }
}
fn collect_iter(
    mut collector: Collector,
    batches: impl IntoIterator<Item = Result<RecordBatch, Error>>,
    mut checkpoint: impl FnMut() -> Result<(), Error>,
) -> Result<Completed, Error> {
    for batch in batches {
        checkpoint()?;
        collector.offer(batch?)?;
    }
    checkpoint()?;
    Ok(collector.eof())
}
fn integers(batches: &[RecordBatch]) -> Vec<i32> {
    batches
        .iter()
        .flat_map(|b| {
            b.column(0)
                .as_any()
                .downcast_ref::<Int32Array>()
                .unwrap()
                .values()
                .iter()
                .copied()
        })
        .collect()
}

#[test]
fn window_arithmetic_checks_before_constructors_and_keeps_requested_limit() {
    assert_eq!(Window::new(0, 0, 100), Err(Error::Window));
    assert_eq!(Window::new(0, 101, 100), Err(Error::Window));
    assert_eq!(Window::new(u64::MAX, 1, 100), Err(Error::Window));
    assert_eq!(Window::new(u64::MAX - 100, 100, 100).unwrap().end, u64::MAX);
    let w = Window::new(10, 100, 3).unwrap();
    assert_eq!((w.offset, w.limit, w.keep, w.end), (10, 100, 3, 13));
    assert_eq!(Window::new(10, 100, 0).unwrap().end, 10);
}
#[test]
fn full_eof_total_and_collected_offset_are_not_reapplied_by_shared_encoder() {
    for (offset, expected) in [
        (0, vec![0, 1, 2]),
        (2, vec![2, 3, 4]),
        (5, vec![5, 6, 7]),
        (20, vec![]),
    ] {
        let fixture = Fixture::new(false);
        let completed = collect_iter(
            fixture.collector(Window::new(offset, 3, 100).unwrap()),
            [
                Ok(fixture.batch(0..0)),
                Ok(fixture.batch(0..4)),
                Ok(fixture.batch(4..8)),
                Ok(fixture.batch(8..9)),
            ],
            || Ok(()),
        )
        .unwrap();
        assert_eq!(completed.total, 9);
        assert_eq!(integers(&completed.batches), expected);
        let frame = fixture.encode(completed, MAX_ROWS_RESPONSE_BYTES).unwrap();
        let (h, _, b) = decode_frame(frame.frame());
        assert_eq!(h["total"], 9);
        assert_eq!(h["offset"], offset.min(9));
        assert_eq!(h["limit"], 3);
        assert_eq!(integers(&b), expected);
        assert_eq!(fixture.retire().reserved(), 0);
    }
}
#[test]
fn post_window_read_schema_and_cancel_failure_discard_the_attempt() {
    for fault in 0..3 {
        let fixture = Fixture::new(false);
        let mut seen = 0;
        let second = if fault == 1 {
            RecordBatch::try_new(
                Arc::new(Schema::new(vec![Field::new(
                    "other",
                    DataType::Int32,
                    false,
                )])),
                vec![Arc::new(Int32Array::from(vec![2]))],
            )
            .unwrap()
        } else {
            fixture.batch(1..2)
        };
        let result = collect_iter(
            fixture.collector(Window::new(0, 1, 100).unwrap()),
            [
                Ok(fixture.batch(0..1)),
                if fault == 0 {
                    Err(Error::Allocation)
                } else {
                    Ok(second)
                },
            ],
            || {
                seen += 1;
                if fault == 2 && seen == 2 {
                    Err(Error::Window)
                } else {
                    Ok(())
                }
            },
        );
        assert!(result.is_err());
        if fault == 1 {
            assert!(matches!(&result, Err(Error::BatchSchema)));
        }
        assert_eq!(seen, 2);
        assert!(
            fixture
                .planning
                .reserve(fixture.quote.total().unwrap())
                .is_ok()
        );
        assert_eq!(fixture.retire().reserved(), 0);
    }
}
#[test]
fn frozen_row_ceiling_narrows_window_without_fabricating_total_or_limit() {
    for keep in [0, 3] {
        let fixture = Fixture::new(false);
        let completed = collect_iter(
            fixture.collector(Window::new(2, 100, keep).unwrap()),
            [Ok(fixture.batch(0..9))],
            || Ok(()),
        )
        .unwrap();
        let frame = fixture.encode(completed, MAX_ROWS_RESPONSE_BYTES).unwrap();
        let (h, _, b) = decode_frame(frame.frame());
        assert_eq!(h["total"], 9);
        assert_eq!(h["limit"], 100);
        assert_eq!(h["retainedRows"], keep);
        assert_eq!(integers(&b), [2, 3, 4][..keep as usize]);
        assert_eq!(h["warnings"], serde_json::json!([JOB_ROW_WARNING]));
        assert_eq!(fixture.retire().reserved(), 0);
    }
}
#[test]
fn one_hundred_fragments_fit_collector_quote_without_stopping_full_scan() {
    let fixture = Fixture::new(false);
    let c = collect_iter(
        fixture.collector(Window::new(1, 100, 100).unwrap()),
        (0..103).map(|i| Ok(fixture.batch(i..i + 1))),
        || Ok(()),
    )
    .unwrap();
    assert_eq!(c.total, 103);
    assert_eq!(c.batches.len(), 100);
    assert_eq!(c.batches.capacity(), 100);
    assert_eq!(integers(&c.batches), (1..101).collect::<Vec<_>>());
    drop(c);
    assert_eq!(fixture.retire().reserved(), 0);
}
#[test]
fn collector_original_p_is_installed_before_source_and_one_less_never_constructs() {
    let fixture = Fixture::new(false);
    let bytes = fixture.quote.total().unwrap();
    let blocker = fixture.planning.reserve(1).unwrap();
    let calls = AtomicUsize::new(0);
    let (result, allocations) = super::super::append_test_alloc::measured(|| {
        Payment::prepare(&fixture.planning, fixture.quote, |_| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    });
    assert!(matches!(
        result,
        Err(Error::Funding(FundingError::Capacity))
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(allocations, 0);
    drop(blocker);
    let mut installed = None;
    let payment = Payment::prepare(&fixture.planning, fixture.quote, |owner| {
        installed = Some(owner);
        Ok(())
    })
    .unwrap();
    let weak = Arc::downgrade(&payment);
    assert!(fixture.planning.reserve(1).is_err());
    drop(payment);
    assert!(weak.upgrade().is_some());
    drop(installed);
    assert!(weak.upgrade().is_none());
    drop(fixture.planning.reserve(bytes).unwrap());
    assert_eq!(fixture.retire().reserved(), 0);
}
#[test]
fn original_value_only_payment_survives_empty_encoding_failure_and_owning_unwind() {
    for failure in [false, true] {
        let fixture = Fixture::new(false);
        let payment = fixture.payment();
        let installed = Arc::clone(&payment);
        let weak = Arc::downgrade(&payment);
        let c = collect_iter(
            Collector::new(
                Arc::clone(&fixture.schema),
                Window::new(0, 100, 100).unwrap(),
                payment,
                RetainedValueOwner::from_arc(fixture.values.clone()),
                Facts::none(),
            )
            .unwrap(),
            [],
            || Ok(()),
        )
        .unwrap();
        let quote = c.encoding_quote().unwrap();
        let mut writer = Fixed::new();
        let mut scope =
            QueryEncodingScope::bind(&fixture.planning, &fixture.task, quote.working_bytes())
                .unwrap();
        let work = scope.enter(&fixture.planning, &fixture.task).unwrap();
        let Fixture {
            pool,
            context,
            task,
            planning,
            schema,
            values,
            dropped,
            pbytes,
            ..
        } = fixture;
        drop((context, task, planning, schema, values));
        let encoded = c.encode_with_work(
            &work,
            if failure { 1 } else { MAX_ROWS_RESPONSE_BYTES },
            &mut writer,
        );
        assert_eq!(encoded.is_err(), failure);
        drop(work);
        drop(scope);
        assert!(!dropped.load(Ordering::SeqCst));
        assert_eq!(pool.reserved(), pbytes);
        drop(installed);
        assert!(dropped.load(Ordering::SeqCst));
        assert!(weak.upgrade().is_none());
        assert_eq!(pool.reserved(), 0);
    }
    struct Payload {
        same: Weak<Payment>,
        observed: Arc<AtomicBool>,
    }
    impl Drop for Payload {
        fn drop(&mut self) {
            self.observed
                .store(self.same.upgrade().is_some(), Ordering::SeqCst);
        }
    }
    let fixture = Fixture::new(false);
    let payment = fixture.payment();
    let installed = Arc::clone(&payment);
    let observed = Arc::new(AtomicBool::new(false));
    let same = Arc::downgrade(&payment);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _collector = Collector::new(
            Arc::clone(&fixture.schema),
            Window::new(0, 1, 100).unwrap(),
            payment,
            RetainedValueOwner::from_arc(fixture.values.clone()),
            Facts::none(),
        )
        .unwrap();
        std::panic::panic_any(Payload {
            same,
            observed: Arc::clone(&observed),
        });
    }));
    assert!(result.is_err());
    drop(result);
    assert!(observed.load(Ordering::SeqCst));
    drop(installed);
    assert_eq!(fixture.retire().reserved(), 0);
}
#[test]
fn shared_encoder_owns_unicode_truncation_and_byte_trimming_with_derived_w() {
    let fixture = Fixture::new(true);
    let text = "🦀".repeat(ROWS_CELL_CHARACTERS + 1);
    let batch = RecordBatch::try_new(
        Arc::clone(&fixture.schema),
        vec![Arc::new(StringArray::from(vec![text; 100]))],
    )
    .unwrap();
    let c = collect_iter(
        fixture.collector(Window::new(0, 100, 100).unwrap()),
        [Ok(batch)],
        || Ok(()),
    )
    .unwrap();
    let frame = fixture.encode(c, 32 * 1024).unwrap();
    let (h, _, batches) = decode_frame(frame.frame());
    assert_eq!(h["total"], 100);
    assert_eq!(h["limit"], 100);
    assert!(h["retainedRows"].as_u64().unwrap() < 100);
    assert_eq!(h["byteLimited"], true);
    for b in batches {
        assert!(
            b.column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap()
                .iter()
                .flatten()
                .all(|s| s.chars().count() == ROWS_CELL_CHARACTERS)
        );
    }
    assert_eq!(fixture.retire().reserved(), 0);
}
#[test]
fn empty_completion_preserves_schema_and_only_measured_zero() {
    let fixture = Fixture::new(false);
    let c = collect_iter(
        fixture.collector(Window::new(99, 100, 100).unwrap()),
        [Ok(fixture.batch(0..0))],
        || Ok(()),
    )
    .unwrap();
    let frame = fixture.encode(c, MAX_ROWS_RESPONSE_BYTES).unwrap();
    let (h, s, b) = decode_frame(frame.frame());
    assert_eq!(h["offset"], 0);
    assert_eq!(h["total"], 0);
    assert_eq!(h["retainedRows"], 0);
    assert_eq!(s.fields().len(), 1);
    assert_eq!(s.field(0).data_type(), &DataType::Int32);
    assert!(b.is_empty());
    assert_eq!(fixture.retire().reserved(), 0);
}
#[test]
fn preview_refuses_seventeen_or_query_thirty_two_columns_and_int8_without_projection() {
    let fixture = Fixture::new(false);
    assert_eq!(Error::Schema.adapter().code, "unsupported");
    assert_eq!(
        Error::BatchSchema.adapter().code,
        "paimonPhysicalSchemaMismatch"
    );
    for count in [17, 32] {
        let schema = Arc::new(Schema::new(
            (0..count)
                .map(|i| Field::new(format!("c{i}"), DataType::Int32, false))
                .collect::<Vec<_>>(),
        ));
        let payment = fixture.payment();
        let (result, allocations) = super::super::append_test_alloc::measured(|| {
            Collector::new(
                schema,
                Window::new(0, 100, 100).unwrap(),
                payment,
                RetainedValueOwner::from_arc(fixture.values.clone()),
                Facts::none(),
            )
        });
        assert!(matches!(result, Err(Error::Schema)));
        assert_eq!(allocations, 0);
    }
    let schema = Arc::new(Schema::new(vec![Field::new(
        "small",
        DataType::Int8,
        false,
    )]));
    assert!(matches!(
        Collector::new(
            schema,
            Window::new(0, 100, 100).unwrap(),
            fixture.payment(),
            RetainedValueOwner::from_arc(fixture.values.clone()),
            Facts::none()
        ),
        Err(Error::Schema)
    ));
    assert_eq!(fixture.retire().reserved(), 0);
}
#[test]
fn sixteen_column_collector_constructors_fit_only_the_collector_original_p_quote() {
    let schema = Arc::new(Schema::new(
        (0..COLUMNS)
            .map(|i| Field::new(format!("c{i}"), DataType::Int32, false))
            .collect::<Vec<_>>(),
    ));
    let fixture = Fixture::with_schema(schema);
    let values: ArrayRef = Arc::new(Int32Array::from(vec![1; 100]));
    let batch = RecordBatch::try_new(Arc::clone(&fixture.schema), vec![values; COLUMNS]).unwrap();
    let payment = fixture.payment();
    let ((), trace) = super::super::append_test_alloc::capture(|| {
        let c = Collector::new(
            Arc::clone(&fixture.schema),
            Window::new(0, 100, 100).unwrap(),
            payment,
            RetainedValueOwner::from_arc(fixture.values.clone()),
            Facts::none(),
        )
        .unwrap();
        let c = collect_iter(c, [Ok(batch)], || Ok(())).unwrap();
        drop(c);
    });
    assert!(trace.count > COLUMNS);
    assert!(trace.peak <= fixture.quote.total().unwrap(), "{trace:?}");
    assert_eq!(trace.live, 0);
    assert_eq!(fixture.retire().reserved(), 0);
}

#[test]
fn shared_encoding_w_exact_and_one_less_cannot_borrow_the_collector_planning_credit() {
    for less in [true, false] {
        let fixture = Fixture::new(false);
        let completed = collect_iter(
            fixture.collector(Window::new(0, 100, 100).unwrap()),
            [Ok(fixture.batch(0..1))],
            || Ok(()),
        )
        .unwrap();
        let quote = completed.encoding_quote().unwrap();
        let mut writer = Fixed::new();
        let mut scope = QueryEncodingScope::bind(
            &fixture.planning,
            &fixture.task,
            quote.working_bytes() - usize::from(less),
        )
        .unwrap();
        let work = scope.enter(&fixture.planning, &fixture.task).unwrap();
        let result = completed.encode_with_work(&work, MAX_ROWS_RESPONSE_BYTES, &mut writer);
        if less {
            assert_eq!(result.err().unwrap().code, "resourceLimit");
            assert_eq!(
                writer.written, 0,
                "encoding must reserve before touching the fixed sink"
            );
        } else {
            result.unwrap();
            assert_eq!(decode_frame(writer.frame()).0["retainedRows"], 1);
        }
        drop(work);
        drop(scope);
        assert_eq!(fixture.pool.reserved(), fixture.pbytes);
        assert_eq!(fixture.retire().reserved(), 0);
    }
}

#[test]
fn encoding_scope_is_frozen_before_source_without_measuring_allocations_or_rows() {
    let fixture = Fixture::new(false);
    let collector = fixture.collector(Window::new(99, 100, 100).unwrap());
    let reserved = fixture.pool.reserved();
    let (pending, calls) = super::super::append_test_alloc::measured(|| {
        collector
            .prepare_encoding(&fixture.planning, &fixture.task)
            .unwrap()
    });
    assert_eq!(
        calls, 0,
        "borrowed quote and bind construct no allocator-backed scratch"
    );
    assert_eq!(fixture.pool.reserved(), reserved, "bind is not W admission");
    let completed = collect_iter(collector, [Ok(fixture.batch(0..4))], || Ok(())).unwrap();
    assert_eq!(completed.total, 4);
    assert_eq!(completed.frame_window().offset, 4);
    assert_eq!(
        completed.encoding_quote().unwrap().working_bytes(),
        pending.working_bytes
    );
    drop(completed);
    drop(pending);
    assert_eq!(fixture.retire().reserved(), 0);
}

/// Compiled ABI/price condition only. Fixture geometry is caller-owned, with
/// no Task/context/Session/member IDs or source authority. This does not qualify
/// backend allocation, standard-file execution or the ordinary native artifact.
#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn compiled_worst_preview_geometry_requested_layout_fits_the_ordinary_policy() {
    use super::super::append_sources::ColumnBinding;
    use prisena_paimon::append::ScalarKind;
    use std::convert::Infallible;

    // The complete selected schema, never a truncated32-column Query schema.
    // Every name is exactly255 UTF8 bytes and has no controls; all setup and
    // owned schema allocations happen before measuring the borrowed quote.
    let names: Vec<_> = (0..COLUMNS)
        .map(|index| format!("{index:02}_{}", "x".repeat(NAME_BYTES - 3)))
        .collect();
    assert!(names.iter().all(|name| name.len() == NAME_BYTES));
    let fields: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(index, name)| serde_json::json!({"id":index,"name":name,"type":"STRING"}))
        .collect();
    let schema_bytes = serde_json::to_vec(&serde_json::json!({
        "version":3,"id":0,"highestFieldId":COLUMNS - 1,"fields":fields,
        "partitionKeys":[],"primaryKeys":[],"options":{
            "file.format":"parquet","file.compression":"uncompressed","write-only":"true"
        },"timeMillis":0
    }))
    .unwrap();
    let selected =
        prisena_paimon::json::parse_schema(&schema_bytes, 0, || Ok::<_, Infallible>(())).unwrap();
    let columns: Vec<_> = (0..COLUMNS)
        .map(|field_index| ColumnBinding {
            field_index,
            kind: ScalarKind::String,
            nullable: true,
        })
        .collect();
    let schemas: [SchemaRef; 4] = [
        DataType::Boolean,
        DataType::Int32,
        DataType::Int64,
        DataType::Utf8,
    ]
    .map(|kind| {
        Arc::new(Schema::new(
            names
                .iter()
                .map(|name| Field::new(name, kind.clone(), true))
                .collect::<Vec<_>>(),
        ))
    });
    let warnings = [JOB_ROW_WARNING.to_owned()];
    // A file's own window at its largest (S6e): a 255-byte name, a value per
    // row and sixteen file pages at the largest entries.
    let scope = [Breadcrumb::with_icon("x".repeat(NAME_BYTES), DATA_FILE)];
    let annotations = [DocumentRowsAnnotation {
        id: DATA_FILE_ID.into(),
        label: DATA_FILE_LABEL.into(),
        icon: Some(DATA_FILE.into()),
        values: vec![Some(u64::from(u32::MAX)); ROWS],
        targets: (0..FILES as u32)
            .map(|n| DocumentRowsAnnotationTarget {
                value: u64::from(u32::MAX - n),
                page: document::file_page(&LONGEST_NAME, (u32::MAX - n) as usize),
            })
            .collect(),
    }];
    let window = RowsWindow {
        offset: u64::MAX - ROWS as u64,
        limit: ROWS as u64,
        total: None,
        scope: &scope,
        unavailable: None,
        total_columns: COLUMNS as u64,
        annotations: &annotations,
        notes: &[],
        warnings: &warnings,
    };

    let ((planning, collector, source, encoding, revision_bytes), calls) =
        super::super::append_test_alloc::measured(|| {
            let revision = super::super::append_sources::maximum_row_revision_output_bytes();
            (
                super::super::append_read::planning_bytes_for_shape(&selected, &columns, revision)
                    .unwrap(),
                CollectorQuote::maximum().unwrap().total().unwrap() + Facts::bytes().unwrap(),
                super::super::append_read::preview_source_working_upper_bytes().unwrap(),
                schemas.each_ref().map(|schema| {
                    flat_rows_frame_quote(schema, &window)
                        .unwrap()
                        .working_bytes()
                }),
                revision,
            )
        });
    assert_eq!(
        calls, 0,
        "the policy witness must only quote borrowed geometry"
    );
    // At fixed metadata-free16-column/name255/window100 geometry, the shared
    // quote is a common base plus a per-column sum. A mixed admitted schema is
    // therefore bounded by the maximum of these four homogeneous source quotes.
    // This evaluates actual compiled Layouts, with no copied invoice arithmetic
    // and no assumed StringArray/RecordBatch/control sizes or guessed H amount.
    let encoding_max = encoding.into_iter().max().unwrap();
    let original_p = planning.checked_add(collector).unwrap();
    let total = original_p
        .checked_add(source)
        .and_then(|v| v.checked_add(encoding_max))
        .unwrap();
    let profile = super::super::preview_profile().unwrap();
    let memory = usize::try_from(profile.resources.memory_bytes()).unwrap();
    eprintln!(
        "paimon_preview_requested_layout p0={planning} collector={collector} source_upper={source} encoding={encoding:?} revision_bytes={revision_bytes} total={total} policy={memory}"
    );
    assert!(
        total <= memory,
        "original P (including collector) + full source W + full encoding W exceeds the compiled policy: {total} > {memory}"
    );
}

/// A Fixture of one Int32 column whose P also covers a window's facts.
fn facts_fixture() -> Fixture {
    Fixture::with_extra(
        Arc::new(Schema::new(vec![Field::new(
            "value",
            DataType::Int32,
            false,
        )])),
        Facts::bytes().unwrap(),
    )
}
fn facts_collector(fixture: &Fixture, window: Window, facts: Facts) -> Collector {
    Collector::new(
        Arc::clone(&fixture.schema),
        window,
        fixture.payment(),
        RetainedValueOwner::from_arc(fixture.values.clone()),
        facts,
    )
    .unwrap()
}
fn read_file(entry: usize, declared: Option<u64>) -> ReadFile<'static> {
    ReadFile {
        entry,
        declared,
        path: "bucket-0/data-0.parquet",
    }
}

#[test]
fn whole_table_rows_name_their_files_by_the_counts_the_scan_verifies() {
    let fixture = facts_fixture();
    // An empty file sits between the two that hold rows.
    let files = [
        read_file(3, Some(2)),
        read_file(5, Some(0)),
        read_file(7, Some(4)),
    ];
    let window = Window::new(1, 100, 100).unwrap();
    let facts = Facts::prepare(&fixture.planning, files.into_iter(), false, window.keep).unwrap();
    let collector = facts_collector(&fixture, window, facts);
    let before = collector
        .encoding_quote_before_source()
        .unwrap()
        .working_bytes();
    let completed = collect_iter(
        collector,
        [Ok(fixture.batch(0..2)), Ok(fixture.batch(2..6))],
        || Ok(()),
    )
    .unwrap();
    assert!(completed.facts.scope.is_empty());
    let [annotation] = completed.facts.annotations.as_slice() else {
        panic!("one annotation")
    };
    assert_eq!(annotation.values, [3, 7, 7, 7, 7].map(Some));
    assert_eq!(
        annotation
            .targets
            .iter()
            .map(|target| (target.value, target.page.clone()))
            .collect::<Vec<_>>(),
        [3, 5, 7].map(|entry| (
            entry as u64,
            document::file_page("bucket-0/data-0.parquet", entry)
        ))
    );
    // The encoding quoted before the source covers the settled window.
    assert!(completed.encoding_quote().unwrap().working_bytes() <= before);
    let frame = fixture.encode(completed, MAX_ROWS_RESPONSE_BYTES).unwrap();
    let (h, _, b) = decode_frame(frame.frame());
    assert_eq!(integers(&b), [1, 2, 3, 4, 5]);
    assert_eq!(h["scope"], serde_json::json!([]));
    assert_eq!(
        h["annotations"][0]["values"],
        serde_json::json!([3, 7, 7, 7, 7])
    );
    // Only the files the window keeps keep their pages.
    assert_eq!(
        h["annotations"][0]["targets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|target| target["value"].clone())
            .collect::<Vec<_>>(),
        [serde_json::json!(3), serde_json::json!(7)]
    );
    assert_eq!(fixture.retire().reserved(), 0);
}

#[test]
fn a_missing_or_contradicted_count_leaves_the_annotation_out() {
    for declared in [[Some(2), None], [Some(2), Some(3)]] {
        let fixture = facts_fixture();
        let files = [read_file(0, declared[0]), read_file(1, declared[1])];
        let facts = Facts::prepare(&fixture.planning, files.into_iter(), false, 100).unwrap();
        let completed = collect_iter(
            facts_collector(&fixture, Window::new(0, 100, 100).unwrap(), facts),
            [Ok(fixture.batch(0..2)), Ok(fixture.batch(2..4))],
            || Ok(()),
        )
        .unwrap();
        assert!(completed.facts.annotations.is_empty(), "{declared:?}");
        let frame = fixture.encode(completed, MAX_ROWS_RESPONSE_BYTES).unwrap();
        let (h, _, _) = decode_frame(frame.frame());
        assert_eq!(h["annotations"], serde_json::json!([]));
        assert_eq!(fixture.retire().reserved(), 0);
    }
}

#[test]
fn one_files_rows_state_it_as_their_scope_and_name_it_on_every_row() {
    let fixture = facts_fixture();
    // One file's rows are all its own, declared or not.
    let files = [ReadFile {
        entry: 9,
        declared: None,
        path: "bucket-0/data-9-0.parquet",
    }];
    let window = Window::new(0, 100, 100).unwrap();
    let facts = Facts::prepare(&fixture.planning, files.into_iter(), true, window.keep).unwrap();
    let completed = collect_iter(
        facts_collector(&fixture, window, facts),
        [Ok(fixture.batch(0..3))],
        || Ok(()),
    )
    .unwrap();
    assert_eq!(
        completed.facts.scope,
        [Breadcrumb::with_icon("data-9-0.parquet", "tableDataFile")]
    );
    assert_eq!(completed.facts.annotations[0].values, [Some(9); 3]);
    let frame = fixture.encode(completed, MAX_ROWS_RESPONSE_BYTES).unwrap();
    let (h, _, _) = decode_frame(frame.frame());
    assert_eq!(h["scope"][0]["label"], "data-9-0.parquet");
    assert_eq!(h["annotations"][0]["values"], serde_json::json!([9, 9, 9]));
    assert_eq!(fixture.retire().reserved(), 0);
    // An empty table's window names no file.
    let fixture = facts_fixture();
    let facts = Facts::prepare(&fixture.planning, std::iter::empty(), false, 100).unwrap();
    assert!(facts.annotations.is_empty() && facts.scope.is_empty());
    drop(facts);
    assert_eq!(fixture.retire().reserved(), 0);
}

#[test]
fn facts_and_a_data_file_page_fit_their_price() {
    // The largest page a target names: the longest name a title keeps.
    let (page, trace) = super::super::append_test_alloc::capture(|| {
        document::file_page(&LONGEST_NAME, u32::MAX as usize)
    });
    assert_eq!(page.title.len(), MAX_LABEL_BYTES);
    assert!(trace.requested <= document::FILE_PAGE_BYTES, "{trace:?}");
    drop(page);
    // Sixteen files at the largest entries, a 255-byte name and 100 rows.
    let paths = (0..FILES)
        .map(|n| format!("bucket-{n}/{}", "x".repeat(255)))
        .collect::<Vec<_>>();
    let files = || {
        paths.iter().enumerate().map(|(n, path)| ReadFile {
            entry: u32::MAX as usize - n,
            declared: Some(1),
            path,
        })
    };
    for single in [false, true] {
        let fixture = facts_fixture();
        let files = || files().take(if single { 1 } else { FILES });
        let (facts, trace) = super::super::append_test_alloc::capture(|| {
            Facts::prepare(&fixture.planning, files(), single, 100)
        });
        let facts = facts.unwrap();
        assert!(
            trace.requested <= Facts::bytes().unwrap(),
            "{trace:?} > {}",
            Facts::bytes().unwrap()
        );
        assert_eq!(
            facts.annotations[0].targets.len(),
            if single { 1 } else { FILES }
        );
        drop(facts);
        // A P one byte short refuses before anything is built: beside the
        // source fixture, it holds the collector's quote and the facts'.
        let blocker = fixture
            .planning
            .reserve(fixture.quote.total().unwrap() + 1)
            .unwrap();
        let (refused, calls) = super::super::append_test_alloc::measured(|| {
            Facts::prepare(&fixture.planning, files(), single, 100)
        });
        assert!(matches!(
            refused,
            Err(Error::Funding(FundingError::Capacity))
        ));
        assert_eq!(calls, 0);
        drop(blocker);
        assert_eq!(fixture.retire().reserved(), 0);
    }
}
