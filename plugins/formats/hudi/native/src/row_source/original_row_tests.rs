//! Component-only test draft. UNCOMPILED / UNRUN; not native P/W evidence.
//! Reuses crate::test_alloc, the native crate's existing sole global observer.
use super::*;
use arrow_buffer::{Buffer, NullBuffer, OffsetBuffer, ScalarBuffer};
use arrow_data::ArrayData;
use arrow_schema::{ArrowError, Field, Schema};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Default)]
struct State {
    live: AtomicUsize,
    checks: AtomicUsize,
    reserves: AtomicUsize,
    cancel_at: AtomicUsize,
    refuse_at: AtomicUsize,
}
#[derive(Debug)]
struct OriginalError(Arc<()>);
#[derive(Clone)]
struct Control {
    state: Arc<State>,
    identity: Arc<()>,
}
impl Control {
    fn new() -> Self {
        Self {
            state: Arc::new(State {
                cancel_at: AtomicUsize::new(usize::MAX),
                refuse_at: AtomicUsize::new(usize::MAX),
                ..State::default()
            }),
            identity: Arc::new(()),
        }
    }
    fn live(&self) -> usize {
        self.state.live.load(Ordering::SeqCst)
    }
    fn reset_prefix(&self) {
        self.state.checks.store(0, Ordering::SeqCst);
        self.state.reserves.store(0, Ordering::SeqCst);
    }
}
struct Permit {
    state: Arc<State>,
    bytes: usize,
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.state.live.fetch_sub(self.bytes, Ordering::SeqCst);
    }
}
impl PhysicalControl for Control {
    type Error = OriginalError;
    type Permit = Permit;
    fn checkpoint(&mut self) -> Result<(), OriginalError> {
        let ordinal = self.state.checks.fetch_add(1, Ordering::SeqCst);
        if ordinal == self.state.cancel_at.load(Ordering::SeqCst) {
            Err(OriginalError(self.identity.clone()))
        } else {
            Ok(())
        }
    }
    fn reserve(&mut self, bytes: u64) -> Result<Permit, OriginalError> {
        let ordinal = self.state.reserves.fetch_add(1, Ordering::SeqCst);
        if ordinal == self.state.refuse_at.load(Ordering::SeqCst) {
            return Err(OriginalError(self.identity.clone()));
        }
        let bytes = usize::try_from(bytes).unwrap();
        self.state.live.fetch_add(bytes, Ordering::SeqCst);
        Ok(Permit {
            state: self.state.clone(),
            bytes,
        })
    }
}
fn structure() -> StructArray {
    StructArray::new(
        vec![
            Arc::new(Field::new("n", DataType::Int64, true)),
            Arc::new(Field::new("s", DataType::Utf8, true)),
        ]
        .into(),
        vec![
            Arc::new(Int64Array::from(vec![Some(10), None, Some(30)])),
            Arc::new(StringArray::from(vec![Some("字🙂"), Some(""), None])),
        ],
        Some(NullBuffer::from(vec![true, false, true])),
    )
}
fn fixture() -> RecordBatch {
    let nested = structure();
    let list = ListArray::new(
        Arc::new(Field::new("item", nested.data_type().clone(), true)),
        OffsetBuffer::new(ScalarBuffer::from(vec![0_i32, 1, 1, 3])),
        Arc::new(nested),
        Some(NullBuffer::from(vec![true, false, true])),
    );
    let map_values = structure();
    let entries = StructArray::new(
        vec![
            Arc::new(Field::new("key", DataType::Utf8, false)),
            Arc::new(Field::new("value", map_values.data_type().clone(), true)),
        ]
        .into(),
        vec![
            Arc::new(StringArray::from(vec!["a", "b", "c"])),
            Arc::new(map_values),
        ],
        None,
    );
    let map = MapArray::new(
        Arc::new(Field::new("entries", entries.data_type().clone(), false)),
        OffsetBuffer::new(ScalarBuffer::from(vec![0_i32, 1, 1, 3])),
        entries,
        Some(NullBuffer::from(vec![true, false, true])),
        false,
    );
    let columns: Vec<ArrayRef> = vec![
        Arc::new(BooleanArray::from(vec![Some(true), None, Some(false)])),
        Arc::new(Int32Array::from(vec![Some(1), None, Some(3)])),
        Arc::new(Int64Array::from(vec![Some(1), None, Some(3)])),
        Arc::new(Float32Array::from(vec![Some(1.5), None, Some(-0.0)])),
        Arc::new(Float64Array::from(vec![Some(1.5), None, Some(-0.0)])),
        Arc::new(Date32Array::from(vec![Some(1), None, Some(3)])),
        Arc::new(
            TimestampMicrosecondArray::from(vec![Some(1), None, Some(3)]).with_timezone("UTC"),
        ),
        Arc::new(
            Decimal128Array::from(vec![Some(12), None, Some(-3)])
                .with_precision_and_scale(10, 5)
                .unwrap(),
        ),
        Arc::new(BinaryArray::from(vec![
            Some(b"".as_slice()),
            None,
            Some(b"a\0b".as_slice()),
        ])),
        Arc::new(StringArray::from(vec![Some(""), None, Some("字🙂")])),
        Arc::new(list),
        Arc::new(map),
        Arc::new(structure()),
    ];
    let schema = Arc::new(Schema::new(
        columns
            .iter()
            .enumerate()
            .map(|(n, a)| Field::new(format!("c{n}"), a.data_type().clone(), true))
            .collect::<Vec<_>>(),
    ));
    RecordBatch::try_new(schema, columns).unwrap()
}
struct OriginalLease {
    _original: Permit,
    dropped: Arc<AtomicBool>,
}
impl Drop for OriginalLease {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}
fn admitted_with_marker(control: &mut Control) -> (RecordBatch, Arc<AtomicBool>) {
    let dropped = Arc::new(AtomicBool::new(false));
    let original = OriginalLease {
        _original: control.reserve(73).unwrap(),
        dropped: dropped.clone(),
    };
    let batch =
        value_alias::attach(Input::new(fixture(), original), Limits::default(), control).unwrap();
    (batch, dropped)
}
fn admitted(control: &mut Control) -> RecordBatch {
    admitted_with_marker(control).0
}

fn all_buffers(data: &ArrayData, out: &mut Vec<Buffer>) {
    out.extend(data.buffers().iter().cloned()); // INCLUDE empty/zero-capacity aliases.
    if let Some(nulls) = data.nulls() {
        out.push(nulls.inner().inner().clone());
    }
    for child in data.child_data() {
        all_buffers(child, out);
    }
}
fn aliases(batch: &RecordBatch) -> Vec<Buffer> {
    let mut out = Vec::new();
    for column in batch.columns() {
        all_buffers(&column.to_data(), &mut out);
    }
    out
}

#[test]
fn complete_graph_quote_is_allocation_free_and_slice_layout_matches_actual_requests() {
    let mut control = Control::new();
    let input = admitted(&mut control);
    control.reset_prefix();
    let (quoted, peak, growths) =
        crate::test_alloc::measure(|| quote(&input, 2, Limits::default(), &mut control).unwrap());
    assert_eq!((peak, growths, crate::test_alloc::requests()), (0, 0, 0));
    assert_eq!(control.state.reserves.load(Ordering::SeqCst), 0);
    let (plain, observed, growths) = crate::test_alloc::measure(|| input.slice(2, 1));
    // Every new slice allocation remains live in `plain`, and source inspection
    // proves these map/clone constructors have no intermediate heap requests.
    // This is exact slice SUM/peak, with the separately quoted payment Arc
    // excluded because this isolated constructor did not create that owner.
    assert_eq!(
        observed,
        quoted.slice_requested_bytes
            - arc_layout::<SliceLease<Permit>, OriginalError>()
                .unwrap()
                .size()
    );
    assert_eq!(growths, 0);
    assert_eq!(
        crate::test_alloc::requests(),
        quoted.sliced_nodes + quoted.slice_vectors
    );
    drop(plain);
    let before = control.live();
    let (output, actual_peak, growths) =
        crate::test_alloc::measure(|| slice(&input, 2, Limits::default(), &mut control).unwrap());
    assert_eq!(growths, 0);
    assert!(actual_peak <= quoted.total_requested_bytes_upper);
    assert_eq!(control.state.reserves.load(Ordering::SeqCst), 2);
    assert!(control.live() > before);
    assert!(control.live() <= before + quoted.total_requested_bytes_upper);
    drop(input);
    assert!(control.live() > 0);
    drop(output);
    assert_eq!(control.live(), 0);
}
#[test]
fn all_supported_full_rows_preserve_original_schema_values_offsets_and_buffer_addresses() {
    for row in 0..3 {
        let mut control = Control::new();
        let input = admitted(&mut control);
        let expected = input.slice(row, 1); // Unmeasured test oracle only.
        let before = aliases(&expected);
        let output = slice(&input, row, Limits::default(), &mut control).unwrap();
        assert_eq!(output.num_rows(), 1);
        assert_eq!(output.num_columns(), input.num_columns());
        assert!(Arc::ptr_eq(input.schema_ref(), output.schema_ref()));
        for (left, right) in expected.columns().iter().zip(output.columns()) {
            assert_eq!(left.to_data(), right.to_data());
        }
        let after = aliases(&output);
        assert_eq!(before.len(), after.len());
        for (left, right) in before.iter().zip(&after) {
            assert_eq!((left.as_ptr(), left.len()), (right.as_ptr(), right.len()));
        }
        drop(before);
        drop(expected);
        drop(input);
        drop(output);
        assert!(control.live() > 0);
        drop(after);
        assert_eq!(control.live(), 0);
    }
}
#[test]
fn every_buffer_alias_and_its_empty_slice_keeps_original_physical_and_added_w() {
    let count = {
        let mut control = Control::new();
        let (input, _original_dropped) = admitted_with_marker(&mut control);
        let output = slice(&input, 1, Limits::default(), &mut control).unwrap();
        aliases(&output).len()
    };
    for keep in 0..count {
        let mut control = Control::new();
        let (input, original_dropped) = admitted_with_marker(&mut control);
        let output = slice(&input, 1, Limits::default(), &mut control).unwrap();
        let mut all = aliases(&output);
        let kept = all.swap_remove(keep);
        drop(all);
        drop(input);
        drop(output);
        assert!(control.live() > 73); // original physical and added controls.
        assert!(!original_dropped.load(Ordering::SeqCst));
        let empty = kept.slice_with_length(kept.len(), 0);
        drop(kept);
        assert!(control.live() > 73);
        assert!(!original_dropped.load(Ordering::SeqCst));
        drop(empty);
        assert!(original_dropped.load(Ordering::SeqCst));
        assert_eq!(control.live(), 0);
    }
}
#[test]
fn every_original_callback_and_reserve_failure_prefix_keeps_exact_error_then_releases() {
    let mut reference = Control::new();
    let input = admitted(&mut reference);
    reference.reset_prefix();
    drop(slice(&input, 0, Limits::default(), &mut reference).unwrap());
    let prefixes = reference.state.checks.load(Ordering::SeqCst);
    drop(input);
    for prefix in 0..prefixes {
        let mut control = Control::new();
        let input = admitted(&mut control);
        control.reset_prefix();
        control.state.cancel_at.store(prefix, Ordering::SeqCst);
        let error = slice(&input, 0, Limits::default(), &mut control).unwrap_err();
        drop(input);
        let original = error.into_interrupted().unwrap();
        assert!(Arc::ptr_eq(&original.0, &control.identity));
        assert_eq!(control.live(), 0);
    }
    for prefix in 0..2 {
        let mut control = Control::new();
        let input = admitted(&mut control);
        control.reset_prefix();
        control.state.refuse_at.store(prefix, Ordering::SeqCst);
        let error = slice(&input, 0, Limits::default(), &mut control).unwrap_err();
        drop(input);
        assert_eq!(control.live() > 0, prefix == 1); // S held on bridge refusal.
        let original = error.into_interrupted().unwrap();
        assert!(Arc::ptr_eq(&original.0, &control.identity));
        assert_eq!(control.live(), 0);
    }
}
#[test]
fn bounds_and_complete_graph_refusals_precede_every_constructor() {
    let mut control = Control::new();
    let input = admitted(&mut control);
    for row in [3, usize::MAX] {
        let (result, peak, growths) =
            crate::test_alloc::measure(|| slice(&input, row, Limits::default(), &mut control));
        assert_eq!(result.unwrap_err().classification(), "original row index");
        assert_eq!((peak, growths, crate::test_alloc::requests()), (0, 0, 0));
    }
    let zero_columns = RecordBatch::try_new_with_options(
        Arc::new(Schema::empty()),
        Vec::new(),
        &arrow_array::RecordBatchOptions::new().with_row_count(Some(1)),
    )
    .unwrap();
    let (result, peak, growths) =
        crate::test_alloc::measure(|| slice(&zero_columns, 0, Limits::default(), &mut control));
    assert_eq!(
        result.unwrap_err().classification(),
        "original row requires full columns"
    );
    assert_eq!((peak, growths, crate::test_alloc::requests()), (0, 0, 0));
    // Only a tiny selected row is visible, but all List/Map children and stored
    // schema graphs still face the original complete admission limits.
    let (result, peak, growths) = crate::test_alloc::measure(|| {
        slice(
            &input,
            1,
            Limits {
                nodes: 1,
                ..Limits::default()
            },
            &mut control,
        )
    });
    assert!(result.is_err());
    assert_eq!((peak, growths, crate::test_alloc::requests()), (0, 0, 0));
    drop(input);
    assert_eq!(control.live(), 0);
}
#[test]
fn dynamic_error_is_destroyed_before_its_same_original_payments() {
    // Exercises the real Error/lease field order without pretending a valid
    // upstream constructor produced a malformed-array error. NO native claim.
    #[derive(Debug)]
    struct DropMarker(Arc<AtomicBool>);
    impl fmt::Display for DropMarker {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("probe")
        }
    }
    impl std::error::Error for DropMarker {}
    impl Drop for DropMarker {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    struct Last {
        dropped: Arc<AtomicBool>,
    }
    impl Drop for Last {
        fn drop(&mut self) {
            assert!(self.dropped.load(Ordering::SeqCst));
        }
    }
    let dropped = Arc::new(AtomicBool::new(false));
    // Component drop probes replace SDK permits ONLY for this field-order test.
    let payment = Arc::new(SliceLease {
        bridge: OnceLock::new(),
        _slice: Last {
            dropped: dropped.clone(),
        },
    });
    assert!(
        payment
            .bridge
            .set(Last {
                dropped: dropped.clone()
            })
            .is_ok()
    );
    let cause: Cause<()> = Cause::Alias(AliasError::Arrow(ArrowError::ExternalError(Box::new(
        DropMarker(dropped.clone()),
    ))));
    let error = paid(cause, payment);
    assert!(!dropped.load(Ordering::SeqCst));
    drop(error);
    assert!(dropped.load(Ordering::SeqCst));
}

#[test]
fn original_helper_schema_p_and_new_row_w_have_distinct_retainer_ipc_lifetimes() {
    use datafusion::execution::TaskContext;
    use parquet::file::properties::{EnabledStatistics, WriterProperties};
    use parquet::file::writer::SerializedFileWriter;
    use parquet::schema::parser::parse_message_type;
    use prisena_parquet_admission::physical::{PhysicalLimits, prepare_owned};
    use prisena_plugin_sdk::adapter::RetainedValueOwner;
    use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease, QueryPlanningOwner};
    use prisena_query::{RowRetainer, TabularRetention};
    use std::io::{self, Write};
    struct Planning<'a>(&'a QueryPlanningOwner);
    impl PhysicalControl for Planning<'_> {
        type Error = FundingError;
        type Permit = PlanningLease;
        fn checkpoint(&mut self) -> Result<(), FundingError> {
            Ok(())
        }
        fn reserve(&mut self, n: u64) -> Result<PlanningLease, FundingError> {
            self.0
                .reserve(usize::try_from(n).map_err(|_| FundingError::Arithmetic)?)
        }
    }
    struct FailSink;
    impl Write for FailSink {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("deliberate original-row IPC failure"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    for trim_all in [false, true] {
        let task = Arc::new(TaskContext::default());
        let task_weak = Arc::downgrade(&task);
        let pool = task.memory_pool().clone();
        let original_p = 64 * 1024 * 1024; // Fixture-only original P, no native policy claim.
        let planning = QueryPlanningOwner::admit(&task, original_p).unwrap();
        let mut bytes = Vec::new();
        let schema =
            Arc::new(parse_message_type("message original_schema { REQUIRED INT64 id; }").unwrap());
        let properties = Arc::new(
            WriterProperties::builder()
                .set_statistics_enabled(EnabledStatistics::None)
                .build(),
        );
        SerializedFileWriter::new(&mut bytes, schema, properties)
            .unwrap()
            .close()
            .unwrap();
        let mut p_control = Planning(&planning);
        let prepared = prepare_owned(
            Arc::<[u8]>::from(bytes),
            (),
            PhysicalLimits::default(),
            &mut p_control,
        )
        .unwrap();
        let values = prepared.owned_arrow_schema(&mut p_control).unwrap();
        let values_weak = Arc::downgrade(&values);
        let schema_weak = Arc::downgrade(values.schema());
        let mut w_control = Control::new(); // Synthetic W component, explicitly not actual SDK W.
        let raw = RecordBatch::try_new(
            values.schema().clone(),
            vec![Arc::new(Int64Array::from(vec![11_i64, 22]))],
        )
        .unwrap();
        let lease = w_control.reserve(73).unwrap();
        let input =
            value_alias::attach(Input::new(raw, lease), Limits::default(), &mut w_control).unwrap();
        let output = slice(&input, 1, Limits::default(), &mut w_control).unwrap();
        assert!(Arc::ptr_eq(values.schema(), output.schema_ref()));
        let mut retainer = RowRetainer::with_value_owner(
            Some(RetainedValueOwner::from_arc(values.clone())),
            values.schema().clone(),
            TabularRetention {
                rows: 1,
                cell_characters: 64,
                bytes: 1024 * 1024,
            },
        )
        .unwrap();
        retainer.offer(&output).unwrap();
        let mut retained = retainer.finish();
        drop(output);
        drop(input);
        assert!(w_control.live() > 0);
        if trim_all {
            assert!(retained.trim_to(retained.schema_bytes()).unwrap());
            assert_eq!(retained.rows, 0);
            assert!(retained.batches.is_empty());
            assert_eq!(w_control.live(), 0); // Row S/B W gone; original schema P is still required.
        }
        drop(values);
        drop(prepared);
        drop(planning);
        drop(task);
        assert!(task_weak.upgrade().is_none());
        assert!(values_weak.upgrade().is_some());
        assert!(schema_weak.upgrade().is_some());
        assert_eq!(pool.reserved(), original_p);
        assert!(retained.encode_to(FailSink).is_err());
        assert_eq!(pool.reserved(), original_p);
        assert!(values_weak.upgrade().is_some());
        assert!(!retained.encode().unwrap().is_empty());
        drop(retained);
        assert_eq!(w_control.live(), 0);
        assert!(values_weak.upgrade().is_none());
        assert!(schema_weak.upgrade().is_none());
        assert_eq!(pool.reserved(), 0);
    }
}

#[test]
fn borrowed_error_kind_preserves_real_quote_work_and_fallible_classes() {
    let mut control = Control::new();
    let input = admitted(&mut control);
    let error = quote(
        &input,
        0,
        Limits {
            work: 0,
            ..Limits::default()
        },
        &mut control,
    )
    .unwrap_err();
    assert_eq!(error.kind(), Kind::Limit);
    assert!(error.classification().contains("work"));
    drop(error);
    drop(input);
    assert_eq!(control.live(), 0);
    for (cause, expected) in [
        (
            Cause::Alias(AliasError::Limit("requested storage")),
            Kind::Limit,
        ),
        (
            Cause::Alias(AliasError::Unsupported("type")),
            Kind::Unsupported,
        ),
        (Cause::Alias(AliasError::Allocation), Kind::Allocation),
        (Cause::Bounds("row index"), Kind::Malformed),
        (
            Cause::Alias(AliasError::Interrupted(ControlError::Original(()))),
            Kind::Interrupted,
        ),
    ] {
        let error: Error<(), ()> = unpaid(cause);
        assert_eq!(error.kind(), expected);
    }
}
