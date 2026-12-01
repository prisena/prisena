use super::value_alias::*;
use arrow_array::{
    Array, ArrayRef, BinaryArray, BooleanArray, DictionaryArray, Int32Array, Int64Array, ListArray,
    MapArray, RecordBatch, StringArray, StructArray, UInt32Array, types::Int32Type,
};
use arrow_buffer::{Buffer, NullBuffer, OffsetBuffer, ScalarBuffer};
use arrow_data::ArrayData;
use arrow_schema::{DataType, Field, Schema};
use prisena_parquet_admission::physical::{PhysicalControl, PhysicalLimits, prepare_owned};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy)]
struct Event {
    size: usize,
    align: usize,
    fallible: bool,
    ptr: usize,
}
const EMPTY: Event = Event {
    size: 0,
    align: 0,
    fallible: false,
    ptr: 0,
};
#[derive(Clone, Copy)]
struct Observation {
    active: bool,
    fail_at: usize,
    ordinal: usize,
    total: usize,
    live: usize,
    peak: usize,
    events: [Event; 4096],
    fallible: bool,
}
static OFF: Observation = Observation {
    active: false,
    fail_at: usize::MAX,
    ordinal: 0,
    total: 0,
    live: 0,
    peak: 0,
    events: [EMPTY; 4096],
    fallible: false,
};
thread_local! { static OBS: Cell<Observation> = const { Cell::new(OFF) }; }
struct Allocator;
// Delegated by this native crate's existing one global test allocator.
static ALLOC: Allocator = Allocator;
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let fail = OBS
            .try_with(|cell| {
                let mut s = cell.get();
                if !s.active {
                    return false;
                }
                let i = s.ordinal;
                s.ordinal += 1;
                assert!(i < s.events.len(), "observer capacity");
                s.events[i] = Event {
                    size: layout.size(),
                    align: layout.align(),
                    fallible: s.fallible,
                    ptr: 0,
                };
                let fail = s.fail_at == i;
                if fail {
                    assert!(
                        s.fallible,
                        "cannot inject global OOM into infallible upstream call"
                    );
                } else {
                    s.total += layout.size();
                    s.live += layout.size();
                    s.peak = s.peak.max(s.live);
                }
                cell.set(s);
                fail
            })
            .unwrap_or(false);
        if fail {
            std::ptr::null_mut()
        } else {
            let p = unsafe { System.alloc(layout) };
            let _ = OBS.try_with(|cell| {
                let mut s = cell.get();
                if s.active {
                    let i = s.ordinal - 1;
                    s.events[i].ptr = p as usize;
                    cell.set(s);
                }
            });
            p
        }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { self.alloc(layout) };
        if !p.is_null() {
            unsafe {
                p.write_bytes(0, layout.size());
            }
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        let _ = OBS.try_with(|cell| {
            let mut s = cell.get();
            // Only deallocate requests this observer actually saw. Original
            // payload and control objects were allocated before observation.
            if s.active {
                if let Some(e) = s.events[..s.ordinal]
                    .iter_mut()
                    .find(|e| e.ptr == p as usize && e.ptr != 0)
                {
                    assert_eq!(e.size, layout.size());
                    e.ptr = 0;
                    s.live -= layout.size();
                }
                cell.set(s);
            }
        });
        unsafe {
            System.dealloc(p, layout);
        }
    }
    unsafe fn realloc(&self, p: *mut u8, old: Layout, n: usize) -> *mut u8 {
        // No production bridge operation reallocates; test observer still records
        // any unexpected request so its cumulative bound cannot hide one.
        let new = Layout::from_size_align(n, old.align()).unwrap();
        let q = unsafe { self.alloc(new) };
        if !q.is_null() {
            unsafe {
                std::ptr::copy_nonoverlapping(p, q, old.size().min(n));
                self.dealloc(p, old)
            }
        }
        q
    }
}
pub(crate) fn observing() -> bool {
    OBS.try_with(|cell| cell.get().active).unwrap_or(false)
}
pub(crate) unsafe fn alloc(layout: Layout) -> *mut u8 {
    unsafe { ALLOC.alloc(layout) }
}
pub(crate) unsafe fn alloc_zeroed(layout: Layout) -> *mut u8 {
    unsafe { ALLOC.alloc_zeroed(layout) }
}
pub(crate) unsafe fn dealloc(pointer: *mut u8, layout: Layout) {
    unsafe { ALLOC.dealloc(pointer, layout) }
}
pub(crate) unsafe fn realloc(pointer: *mut u8, layout: Layout, bytes: usize) -> *mut u8 {
    unsafe { ALLOC.realloc(pointer, layout, bytes) }
}
pub(crate) fn fallible<T>(f: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            OBS.with(|cell| {
                let mut state = cell.get();
                state.fallible = self.0;
                cell.set(state);
            });
        }
    }
    let previous = OBS.with(|cell| {
        let mut state = cell.get();
        let previous = state.fallible;
        state.fallible = true;
        cell.set(state);
        previous
    });
    let restore = Restore(previous);
    let value = f();
    drop(restore);
    value
}
fn observe<T>(fail: usize, f: impl FnOnce() -> T) -> (T, Observation) {
    struct Restore(Observation);
    impl Drop for Restore {
        fn drop(&mut self) {
            OBS.with(|cell| cell.set(self.0));
        }
    }
    assert!(
        !crate::test_alloc::is_measuring(),
        "overlapping native allocation observer"
    );
    let previous = OBS.with(Cell::get);
    assert!(!previous.active, "overlapping alias allocation observer");
    OBS.with(|cell| {
        cell.set(Observation {
            active: true,
            fail_at: fail,
            ..OFF
        })
    });
    let restore = Restore(previous);
    let value = f();
    let observed = OBS.with(Cell::get);
    drop(restore);
    (value, observed)
}
#[derive(Debug)]
struct OriginalError(Arc<()>);
#[derive(Default)]
struct State {
    live: u64,
    checks: usize,
    reserves: usize,
    cancel_at: Option<usize>,
    refuse: bool,
}
#[derive(Clone)]
struct Control {
    state: Arc<Mutex<State>>,
    identity: Arc<()>,
}
impl Default for Control {
    fn default() -> Self {
        let c = Self {
            state: Arc::new(Mutex::new(State::default())),
            identity: Arc::new(()),
        };
        // macOS std Mutex lazily allocates its platform control on first use.
        // Caller-owned checkpoint storage is initialized outside measurement.
        drop(c.state.lock().unwrap());
        c
    }
}
struct Permit {
    state: Arc<Mutex<State>>,
    bytes: u64,
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.state.lock().unwrap().live -= self.bytes;
    }
}
impl PhysicalControl for Control {
    type Permit = Permit;
    type Error = OriginalError;
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        let mut s = self.state.lock().unwrap();
        let n = s.checks;
        s.checks += 1;
        if s.cancel_at == Some(n) {
            Err(OriginalError(self.identity.clone()))
        } else {
            Ok(())
        }
    }
    fn reserve(&mut self, bytes: u64) -> Result<Permit, Self::Error> {
        let mut s = self.state.lock().unwrap();
        s.reserves += 1;
        if s.refuse {
            return Err(OriginalError(self.identity.clone()));
        }
        s.live += bytes;
        Ok(Permit {
            state: self.state.clone(),
            bytes,
        })
    }
}
impl Control {
    fn live(&self) -> u64 {
        self.state.lock().unwrap().live
    }
}
struct OriginalLease {
    _permit: Permit,
    dropped: Arc<AtomicBool>,
}
impl Drop for OriginalLease {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Release);
    }
}
fn lease(c: &mut Control) -> (OriginalLease, Arc<AtomicBool>) {
    let dropped = Arc::new(AtomicBool::new(false));
    (
        OriginalLease {
            _permit: c.reserve(73).unwrap(),
            dropped: dropped.clone(),
        },
        dropped,
    )
}
fn batch(columns: Vec<ArrayRef>) -> RecordBatch {
    let schema = Arc::new(Schema::new(
        columns
            .iter()
            .enumerate()
            .map(|(i, c)| Field::new(format!("c{i}"), c.data_type().clone(), true))
            .collect::<Vec<_>>(),
    ));
    RecordBatch::try_new(schema, columns).unwrap()
}
fn fixture() -> RecordBatch {
    let bools = BooleanArray::from(vec![Some(true), None, Some(false), Some(true), Some(false)])
        .slice(1, 3);
    let ints = Int32Array::from(vec![Some(10), None, Some(30), Some(40), Some(50)]).slice(1, 3);
    let longs = Int64Array::from(vec![Some(9), Some(8), None, Some(6), Some(5)]).slice(1, 3);
    let binary = BinaryArray::from(vec![
        Some(b"prefix".as_slice()),
        Some(b"".as_slice()),
        None,
        Some(b"abc".as_slice()),
        Some(b"suffix".as_slice()),
    ])
    .slice(1, 3);
    let strings = StringArray::from(vec![
        Some("prefix"),
        Some(""),
        None,
        Some("字🙂"),
        Some("suffix"),
    ])
    .slice(1, 3);
    let list = ListArray::new(
        Arc::new(Field::new("item", DataType::Int32, true)),
        OffsetBuffer::new(ScalarBuffer::from(vec![0, 1, 2, 4, 5, 6])),
        Arc::new(Int32Array::from(vec![1, 2, 3, 4, 5, 6])),
        Some(NullBuffer::from(vec![true, true, false, true, true])),
    )
    .slice(1, 3);
    let entries = StructArray::new(
        vec![
            Arc::new(Field::new("key", DataType::Utf8, false)),
            Arc::new(Field::new("value", DataType::Int64, true)),
        ]
        .into(),
        vec![
            Arc::new(StringArray::from(vec!["a", "b", "c", "d", "e"])),
            Arc::new(Int64Array::from(vec![
                Some(1),
                None,
                Some(3),
                Some(4),
                Some(5),
            ])),
        ],
        None,
    );
    let map = MapArray::new(
        Arc::new(Field::new("entries", entries.data_type().clone(), false)),
        OffsetBuffer::new(ScalarBuffer::from(vec![0, 1, 2, 3, 4, 5])),
        entries,
        None,
        false,
    )
    .slice(1, 3);
    let structure = StructArray::new(
        vec![
            Arc::new(Field::new("a", DataType::Int32, true)),
            Arc::new(Field::new("b", DataType::Utf8, true)),
        ]
        .into(),
        vec![Arc::new(ints.clone()), Arc::new(strings.clone())],
        Some(NullBuffer::from(vec![true, false, true])),
    );
    batch(vec![
        Arc::new(bools),
        Arc::new(ints),
        Arc::new(longs),
        Arc::new(binary),
        Arc::new(strings),
        Arc::new(list),
        Arc::new(map),
        Arc::new(structure),
    ])
}
fn buffers(data: &ArrayData, out: &mut Vec<Buffer>) {
    out.extend(data.buffers().iter().filter(|b| !b.is_empty()).cloned());
    if let Some(n) = data.nulls()
        && !n.inner().inner().is_empty()
    {
        out.push(n.inner().inner().clone());
    }
    for child in data.child_data() {
        buffers(child, out);
    }
}
fn aliases(batch: &RecordBatch) -> Vec<Buffer> {
    let mut out = Vec::new();
    for a in batch.columns() {
        buffers(&a.to_data(), &mut out);
    }
    out
}

#[test]
fn allocation_free_quote_and_exact_prior_control_reservation() {
    let input = fixture();
    let mut c = Control::default();
    let (q, o) = observe(usize::MAX, || {
        quote::<OriginalLease, _>(&input, Limits::default(), &mut c).unwrap()
    });
    assert_eq!(o.ordinal, 0);
    assert!(q.nonempty_buffers > 20);
    assert_eq!(c.state.lock().unwrap().reserves, 0);
    let (original, dropped) = lease(&mut c);
    let (output, o) = observe(usize::MAX, || {
        attach(Input::new(input, original), Limits::default(), &mut c).unwrap()
    });
    assert!(
        o.total <= q.requested_bytes,
        "actual {} quote {}",
        o.total,
        q.requested_bytes
    );
    assert!(o.peak <= q.requested_bytes);
    println!(
        "LAYOUT quote={} requested={} peak={} requests={} nodes={} buffers={} nonempty={} sourceBytes={} schemaBytes={} work={}",
        q.requested_bytes,
        o.total,
        o.peak,
        o.ordinal,
        q.nodes,
        q.buffers,
        q.nonempty_buffers,
        q.source_buffer_bytes,
        q.schema_bytes,
        q.charged_work
    );
    assert_eq!(c.live(), 73 + q.requested_bytes as u64);
    assert_eq!(c.state.lock().unwrap().reserves, 2); // original + exactly one bridge
    assert!(
        o.events[..o.ordinal]
            .iter()
            .all(|e| e.size > 0 && e.align.is_power_of_two())
    );
    assert!(!dropped.load(Ordering::Acquire));
    drop(output);
    assert_eq!(c.live(), 0);
    assert!(dropped.load(Ordering::Acquire));
}
#[test]
fn all_values_types_offsets_nulls_children_and_pointers_are_preserved() {
    let input = fixture();
    let expected = input.clone();
    let before = aliases(&input);
    let schema = input.schema();
    let mut c = Control::default();
    let (l, _) = lease(&mut c);
    let result = attach(Input::new(input, l), Limits::default(), &mut c).unwrap();
    assert!(Arc::ptr_eq(&schema, &result.schema()));
    for (a, b) in expected.columns().iter().zip(result.columns()) {
        assert_eq!(a.to_data(), b.to_data());
    }
    let after = aliases(&result);
    assert_eq!(before.len(), after.len());
    for (a, b) in before.iter().zip(&after) {
        assert_eq!(a.as_ptr(), b.as_ptr());
        assert_eq!(a.len(), b.len());
    }
    drop(result);
    assert!(c.live() > 0);
    drop(after);
    assert_eq!(c.live(), 0);
}
#[test]
fn every_independent_nonempty_alias_retains_one_original_lease() {
    let count = aliases(&fixture()).len();
    for keep in 0..count {
        let mut c = Control::default();
        let (l, d) = lease(&mut c);
        let output = attach(Input::new(fixture(), l), Limits::default(), &mut c).unwrap();
        let mut all = aliases(&output);
        let alias = all.swap_remove(keep);
        drop(all);
        drop(output);
        assert!(!d.load(Ordering::Acquire));
        assert!(c.live() > 73);
        let zero = alias.slice_with_length(alias.len(), 0);
        drop(alias);
        assert!(!d.load(Ordering::Acquire));
        drop(zero);
        assert!(d.load(Ordering::Acquire));
        assert_eq!(c.live(), 0);
    }
}
#[test]
fn arrow_clone_and_slices_including_zero_keep_lease() {
    let mut c = Control::default();
    let (l, d) = lease(&mut c);
    let output = attach(Input::new(fixture(), l), Limits::default(), &mut c).unwrap();
    let a = output.column(4).clone();
    let sliced = a.slice(1, 1);
    let zero = a.slice(3, 0);
    let data = sliced.to_data();
    drop(output);
    drop(a);
    drop(sliced);
    assert!(!d.load(Ordering::Acquire));
    drop(data);
    assert!(!d.load(Ordering::Acquire));
    drop(zero);
    assert!(d.load(Ordering::Acquire));
    assert_eq!(c.live(), 0);
}
#[test]
fn original_callback_error_identity_and_every_prefix_unwind() {
    let mut good = Control::default();
    let (l, _) = lease(&mut good);
    drop(attach(Input::new(fixture(), l), Limits::default(), &mut good).unwrap());
    let checks = good.state.lock().unwrap().checks;
    println!("CANCEL prefixes={checks}");
    for stop in 0..checks {
        let mut c = Control::default();
        let (l, d) = lease(&mut c);
        c.state.lock().unwrap().cancel_at = Some(stop);
        let err = attach(Input::new(fixture(), l), Limits::default(), &mut c).unwrap_err();
        let e = err.into_interrupted().unwrap();
        assert!(Arc::ptr_eq(&e.0, &c.identity));
        assert!(d.load(Ordering::Acquire), "prefix{stop}");
        assert_eq!(c.live(), 0, "prefix{stop}");
    }
}
#[test]
fn original_reservation_error_precedes_all_construction() {
    let mut c = Control::default();
    let (l, d) = lease(&mut c);
    let input = fixture();
    c.state.lock().unwrap().refuse = true;
    let (result, o) = observe(usize::MAX, || {
        attach(Input::new(input, l), Limits::default(), &mut c)
    });
    let e = result.unwrap_err().into_interrupted().unwrap();
    assert!(Arc::ptr_eq(&e.0, &c.identity));
    assert_eq!(o.ordinal, 0);
    assert!(d.load(Ordering::Acquire));
    assert_eq!(c.live(), 0);
}
#[test]
fn every_fallible_original_allocator_failure_unwinds_all_owners() {
    let mut c = Control::default();
    let (l, _) = lease(&mut c);
    let input = fixture();
    let (output, o) = observe(usize::MAX, || {
        attach(Input::new(input, l), Limits::default(), &mut c).unwrap()
    });
    drop(output);
    let positions = o.events[..o.ordinal]
        .iter()
        .enumerate()
        .filter_map(|(i, e)| e.fallible.then_some(i))
        .collect::<Vec<_>>();
    assert!(positions.len() > 10);
    println!("ALLOC fallible original request ordinals={positions:?}");
    for fail in positions {
        let mut c = Control::default();
        let (l, d) = lease(&mut c);
        let input = fixture();
        let (result, seen) = observe(fail, || {
            attach(Input::new(input, l), Limits::default(), &mut c)
        });
        assert!(
            matches!(result, Err(AliasError::Allocation)),
            "ordinal{fail}"
        );
        assert_eq!(seen.ordinal, fail + 1);
        assert!(d.load(Ordering::Acquire));
        assert_eq!(c.live(), 0);
    }
}
#[test]
fn quote_boundaries_refuse_before_any_heap_and_no_widening() {
    let input = fixture();
    let mut c = Control::default();
    let q = quote::<OriginalLease, _>(&input, Limits::default(), &mut c).unwrap();
    let exact = Limits {
        requested_bytes: q.requested_bytes,
        ..Limits::default()
    };
    assert_eq!(quote::<OriginalLease, _>(&input, exact, &mut c).unwrap(), q);
    let cases = [
        Limits {
            columns: 7,
            ..Limits::default()
        },
        Limits {
            nodes: q.nodes - 1,
            ..Limits::default()
        },
        Limits {
            buffers: q.buffers - 1,
            ..Limits::default()
        },
        Limits {
            depth: 1,
            ..Limits::default()
        },
        Limits {
            elements: 2,
            ..Limits::default()
        },
        Limits {
            buffer_bytes: 1,
            ..Limits::default()
        },
        Limits {
            total_buffer_bytes: q.source_buffer_bytes - 1,
            ..Limits::default()
        },
        Limits {
            work: q.charged_work - 1,
            ..Limits::default()
        },
        Limits {
            requested_bytes: q.requested_bytes - 1,
            ..Limits::default()
        },
        Limits {
            nodes: usize::MAX,
            ..Limits::default()
        },
    ];
    for limit in cases {
        let (r, o) = observe(usize::MAX, || {
            quote::<OriginalLease, _>(&input, limit, &mut c)
        });
        assert!(matches!(r, Err(AliasError::Limit(_))));
        assert_eq!(o.ordinal, 0);
    }
}
#[test]
fn dictionaries_and_unsupported_types_refuse_without_allocation() {
    let dictionary = DictionaryArray::<Int32Type>::try_new(
        Int32Array::from(vec![0, 1, 0]),
        Arc::new(StringArray::from(vec!["one", "two"])),
    )
    .unwrap();
    for input in [
        batch(vec![Arc::new(dictionary)]),
        batch(vec![Arc::new(UInt32Array::from(vec![1, 2, 3]))]),
    ] {
        let mut c = Control::default();
        let (r, o) = observe(usize::MAX, || {
            quote::<OriginalLease, _>(&input, Limits::default(), &mut c)
        });
        assert!(matches!(r, Err(AliasError::Unsupported(_))));
        assert_eq!(o.ordinal, 0);
    }
}
#[test]
fn zero_length_buffer_still_constructs_and_retains_original_lease() {
    let input = batch(vec![Arc::new(Int64Array::from(Vec::<i64>::new()))]);
    let mut c = Control::default();
    let q = quote::<OriginalLease, _>(&input, Limits::default(), &mut c).unwrap();
    assert_eq!(q.nonempty_buffers, 0);
    assert_eq!(q.buffers, 1);
    assert!(q.requested_bytes > 0);
    let (l, d) = lease(&mut c);
    let (output, o) = observe(usize::MAX, || {
        attach(Input::new(input, l), Limits::default(), &mut c).unwrap()
    });
    assert!(o.ordinal > 0);
    assert!(o.total <= q.requested_bytes);
    assert_eq!(output.num_rows(), 0);
    assert!(!d.load(Ordering::Acquire));
    drop(output);
    assert!(d.load(Ordering::Acquire));
    assert_eq!(c.live(), 0);
}
#[test]
fn zero_column_input_only_is_zero_construction_with_separate_schema_p() {
    let input = RecordBatch::try_new_with_options(
        Arc::new(Schema::empty()),
        Vec::new(),
        &arrow_array::RecordBatchOptions::new().with_row_count(Some(0)),
    )
    .unwrap();
    let mut c = Control::default();
    let (l, d) = lease(&mut c);
    let (output, o) = observe(usize::MAX, || {
        attach(
            Input::new(input, l),
            Limits {
                requested_bytes: 0,
                ..Limits::default()
            },
            &mut c,
        )
        .unwrap()
    });
    assert_eq!(o.ordinal, 0);
    assert_eq!(output.num_columns(), 0);
    assert!(d.load(Ordering::Acquire));
    assert_eq!(c.live(), 0);
}
#[test]
fn original_checked_physical_batch_lease_survives_producer_and_last_alias() {
    use parquet::basic::Compression;
    use parquet::data_type::Int64Type;
    use parquet::file::properties::{EnabledStatistics, WriterProperties};
    use parquet::file::writer::SerializedFileWriter;
    use parquet::schema::parser::parse_message_type;
    let schema = Arc::new(parse_message_type("message fixture { REQUIRED INT64 value; }").unwrap());
    let props = Arc::new(
        WriterProperties::builder()
            .set_compression(Compression::UNCOMPRESSED)
            .set_dictionary_enabled(false)
            .set_statistics_enabled(EnabledStatistics::None)
            .build(),
    );
    let mut bytes = Vec::new();
    let mut writer = SerializedFileWriter::new(&mut bytes, schema, props).unwrap();
    let mut rg = writer.next_row_group().unwrap();
    let mut col = rg.next_column().unwrap().unwrap();
    col.typed::<Int64Type>()
        .write_batch(&[11, 22, 33], None, None)
        .unwrap();
    col.close().unwrap();
    rg.close().unwrap();
    writer.close().unwrap();
    let mut c = Control::default();
    let prepared = prepare_owned(
        Arc::<[u8]>::from(bytes),
        (),
        PhysicalLimits::default(),
        &mut c,
    )
    .unwrap();
    let mut reader = prepared.reader(&[0], 3, c.clone()).unwrap();
    let actual = reader.next().unwrap().unwrap();
    let (batch, _, actual_original_lease) = actual.into_parts();
    let output = attach(
        Input::new(batch, actual_original_lease),
        Limits::default(),
        &mut c,
    )
    .unwrap();
    let a = output.column(0).clone();
    let buffer = a.to_data().buffers()[0].clone();
    drop(output);
    drop(a);
    drop(reader);
    drop(prepared);
    assert!(c.live() > 0);
    assert_eq!(buffer.typed_data::<i64>(), &[11, 22, 33]);
    drop(buffer);
    assert_eq!(c.live(), 0);
}

#[test]
fn observed_bridge_heap_releases_at_last_alias_and_returns_live_zero() {
    let mut c = Control::default();
    let (l, _) = lease(&mut c);
    let input = fixture();
    let (_, o) = observe(usize::MAX, || {
        let output = attach(Input::new(input, l), Limits::default(), &mut c).unwrap();
        let b = output
            .column(4)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap()
            .values()
            .clone();
        drop(output);
        assert!(c.live() > 73);
        assert!(OBS.with(|s| s.get().live) > 0);
        drop(b);
        assert_eq!(c.live(), 0);
        assert_eq!(OBS.with(|s| s.get().live), 0);
    });
    assert_eq!(o.live, 0);
}

#[test]
fn empty_nested_child_buffer_also_retains_constructed_controls() {
    let values = Arc::new(Int32Array::from(Vec::<i32>::new()));
    let list = ListArray::new(
        Arc::new(Field::new("item", DataType::Int32, true)),
        OffsetBuffer::new(ScalarBuffer::from(vec![0, 0, 0])),
        values,
        None,
    );
    let mut c = Control::default();
    let (l, d) = lease(&mut c);
    let output = attach(
        Input::new(batch(vec![Arc::new(list)]), l),
        Limits::default(),
        &mut c,
    )
    .unwrap();
    let empty = output
        .column(0)
        .as_any()
        .downcast_ref::<ListArray>()
        .unwrap()
        .values()
        .to_data()
        .buffers()[0]
        .clone();
    assert!(empty.is_empty());
    drop(output);
    assert!(!d.load(Ordering::Acquire));
    assert!(c.live() > 73);
    drop(empty);
    assert!(d.load(Ordering::Acquire));
    assert_eq!(c.live(), 0);
}
#[test]
fn bufferless_struct_refuses_before_construction() {
    let input = batch(vec![Arc::new(StructArray::new_empty_fields(3, None))]);
    let mut c = Control::default();
    let (r, o) = observe(usize::MAX, || {
        quote::<OriginalLease, _>(&input, Limits::default(), &mut c)
    });
    assert!(matches!(
        r,
        Err(AliasError::Unsupported("bufferless struct"))
    ));
    assert_eq!(o.ordinal, 0);
}

#[test]
fn field_comparison_work_and_text_are_bounded_without_copy() {
    let field = Arc::new(
        Field::new("long_field", DataType::Int32, true).with_metadata(
            std::collections::HashMap::from([("key".into(), "value".into())]),
        ),
    );
    let a = StructArray::new(
        vec![field].into(),
        vec![Arc::new(Int32Array::from(vec![1, 2]))],
        None,
    );
    let input = batch(vec![Arc::new(a)]);
    let mut c = Control::default();
    let q = quote::<OriginalLease, _>(&input, Limits::default(), &mut c).unwrap();
    assert!(q.schema_bytes >= 18);
    for limits in [
        Limits {
            field_bytes: 9,
            ..Limits::default()
        },
        Limits {
            schema_bytes: q.schema_bytes - 1,
            ..Limits::default()
        },
        Limits {
            metadata_entries: 0,
            ..Limits::default()
        },
    ] {
        let (r, o) = observe(usize::MAX, || {
            quote::<OriginalLease, _>(&input, limits, &mut c)
        });
        assert!(matches!(r, Err(AliasError::Limit(_))));
        assert_eq!(o.ordinal, 0);
    }
}

#[test]
fn nested_dictionary_refusal_releases_input_original_lease() {
    let dict = DictionaryArray::<Int32Type>::try_new(
        Int32Array::from(vec![0, 1]),
        Arc::new(StringArray::from(vec!["a", "b"])),
    )
    .unwrap();
    let a = StructArray::new(
        vec![Arc::new(Field::new(
            "dictionary",
            dict.data_type().clone(),
            true,
        ))]
        .into(),
        vec![Arc::new(dict)],
        None,
    );
    let input = batch(vec![Arc::new(a)]);
    let mut c = Control::default();
    let (l, d) = lease(&mut c);
    let (r, o) = observe(usize::MAX, || {
        attach(Input::new(input, l), Limits::default(), &mut c)
    });
    assert!(matches!(
        r,
        Err(AliasError::Unsupported("Arrow dictionary array"))
    ));
    assert_eq!(o.ordinal, 0);
    assert!(d.load(Ordering::Acquire));
    assert_eq!(c.live(), 0);
}

/// Metadata past the entry ceiling, as Arrow 60 stores it: an ordered map
/// that keeps no spare capacity of the map it was built from.
fn over_limit_metadata() -> arrow_schema::Metadata {
    (0..=Limits::default().metadata_entries)
        .map(|i| (format!("k{i}"), "v".to_string()))
        .collect()
}
#[test]
fn field_metadata_entries_are_bounded_before_iteration() {
    let field =
        Arc::new(Field::new("a", DataType::Int32, true).with_metadata(over_limit_metadata()));
    let input = batch(vec![Arc::new(StructArray::new(
        vec![field].into(),
        vec![Arc::new(Int32Array::from(vec![1]))],
        None,
    ))]);
    let mut c = Control::default();
    let (r, o) = observe(usize::MAX, || {
        quote::<OriginalLease, _>(&input, Limits::default(), &mut c)
    });
    assert!(matches!(
        r,
        Err(AliasError::Limit("field metadata entries"))
    ));
    assert_eq!(o.ordinal, 0);
}

#[test]
fn original_payload_is_destroyed_before_covering_lease_on_success_and_refusal() {
    #[repr(C, align(8))]
    struct Payload {
        data: [u8; 24],
        state: Arc<Mutex<State>>,
        dropped: Arc<AtomicBool>,
    }
    impl AsRef<[u8]> for Payload {
        fn as_ref(&self) -> &[u8] {
            &self.data
        }
    }
    impl Drop for Payload {
        fn drop(&mut self) {
            assert!(self.state.lock().unwrap().live >= 73);
            self.dropped.store(true, Ordering::Release);
        }
    }
    struct OrderedLease {
        _permit: Permit,
        payload: Arc<AtomicBool>,
    }
    impl Drop for OrderedLease {
        fn drop(&mut self) {
            assert!(self.payload.load(Ordering::Acquire));
        }
    }
    fn input(c: &mut Control) -> Input<OrderedLease> {
        let payload = Arc::new(AtomicBool::new(false));
        let original = OrderedLease {
            _permit: c.reserve(73).unwrap(),
            payload: payload.clone(),
        };
        let b = Buffer::from(bytes::Bytes::from_owner(Payload {
            data: [0; 24],
            state: c.state.clone(),
            dropped: payload,
        }));
        let data = ArrayData::builder(DataType::Int64)
            .len(3)
            .buffers(vec![b])
            .build()
            .unwrap();
        Input::new(batch(vec![arrow_array::make_array(data)]), original)
    }
    for case in 0..5 {
        let mut c = Control::default();
        let input = input(&mut c);
        let limits = if case == 1 {
            Limits {
                columns: 0,
                ..Limits::default()
            }
        } else {
            Limits::default()
        };
        if case == 2 {
            c.state.lock().unwrap().cancel_at = Some(0);
        }
        if case == 3 {
            c.state.lock().unwrap().refuse = true;
        }
        if case == 4 {
            let (result, _) = observe(1, || attach(input, limits, &mut c));
            assert!(matches!(result, Err(AliasError::Allocation)));
        } else {
            let result = attach(input, limits, &mut c);
            if case == 0 {
                drop(result.unwrap());
            } else {
                assert!(result.is_err());
            }
        }
        assert_eq!(c.live(), 0);
    }
}

#[test]
fn maximum_depth_recursive_validation_requests_fit_prior_quote() {
    let mut a: ArrayRef = Arc::new(Int32Array::from(vec![1, 2, 3]));
    for _ in 0..8 {
        a = Arc::new(StructArray::new(
            vec![Arc::new(Field::new("child", a.data_type().clone(), true))].into(),
            vec![a],
            None,
        ));
    }
    let input = batch(vec![a]);
    let mut c = Control::default();
    let q = quote::<OriginalLease, _>(&input, Limits::default(), &mut c).unwrap();
    let (lease, _) = lease(&mut c);
    let (output, observed) = observe(usize::MAX, || {
        attach(Input::new(input, lease), Limits::default(), &mut c).unwrap()
    });
    println!(
        "DEEP quote={} actual={} requests={}",
        q.requested_bytes, observed.total, observed.ordinal
    );
    println!(
        "DEEP layouts={:?}",
        observed.events[..observed.ordinal]
            .iter()
            .map(|e| (e.size, e.align, e.fallible))
            .collect::<Vec<_>>()
    );
    assert!(observed.total <= q.requested_bytes);
    drop(output);
    assert_eq!(c.live(), 0);
}

#[test]
fn pre_attach_zero_row_slice_of_actual_checked_batch_preserves_original_w() {
    use parquet::basic::Compression;
    use parquet::data_type::Int64Type;
    use parquet::file::properties::{EnabledStatistics, WriterProperties};
    use parquet::file::writer::SerializedFileWriter;
    use parquet::schema::parser::parse_message_type;
    let schema = Arc::new(parse_message_type("message fixture { REQUIRED INT64 value; }").unwrap());
    let props = Arc::new(
        WriterProperties::builder()
            .set_compression(Compression::UNCOMPRESSED)
            .set_dictionary_enabled(false)
            .set_statistics_enabled(EnabledStatistics::None)
            .build(),
    );
    let mut bytes = Vec::new();
    let mut writer = SerializedFileWriter::new(&mut bytes, schema, props).unwrap();
    let mut rg = writer.next_row_group().unwrap();
    let mut col = rg.next_column().unwrap().unwrap();
    col.typed::<Int64Type>()
        .write_batch(&[11, 22, 33], None, None)
        .unwrap();
    col.close().unwrap();
    rg.close().unwrap();
    writer.close().unwrap();
    let mut c = Control::default();
    let prepared = prepare_owned(
        Arc::<[u8]>::from(bytes),
        (),
        PhysicalLimits::default(),
        &mut c,
    )
    .unwrap();
    let mut reader = prepared.reader(&[0], 3, c.clone()).unwrap();
    let actual = reader.next().unwrap().unwrap();
    let (batch, _, actual_original_lease) = actual.into_parts();
    let original_pointer = batch.column(0).to_data().buffers()[0].as_ptr();
    assert!(batch.column(0).to_data().buffers()[0].capacity() > 0);
    let empty = batch.slice(0, 0);
    drop(batch);
    let batch = empty;
    let output = attach(
        Input::new(batch, actual_original_lease),
        Limits::default(),
        &mut c,
    )
    .unwrap();
    let a = output.column(0).clone();
    let buffer = a.to_data().buffers()[0].clone();
    drop(output);
    drop(a);
    drop(reader);
    drop(prepared);
    assert!(c.live() > 0);
    assert!(buffer.is_empty());
    assert_eq!(buffer.as_ptr(), original_pointer);
    drop(buffer);
    assert_eq!(c.live(), 0);
}

#[test]
fn pre_attach_custom_owner_empty_slice_with_zero_capacity_preserves_w() {
    #[repr(C, align(8))]
    struct Payload {
        bytes: [u8; 24],
        dropped: Arc<AtomicBool>,
    }
    impl AsRef<[u8]> for Payload {
        fn as_ref(&self) -> &[u8] {
            &self.bytes
        }
    }
    impl Drop for Payload {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::Release);
        }
    }
    let payload_dropped = Arc::new(AtomicBool::new(false));
    let mut owned = bytes::Bytes::from_owner(Payload {
        bytes: [0; 24],
        dropped: payload_dropped.clone(),
    });
    let pointer = owned.as_ptr();
    owned.truncate(0); // safe custom owner still owns all 24 backing bytes
    let b = Buffer::from(owned);
    assert_eq!(b.capacity(), 0);
    let empty = b.slice_with_length(0, 0);
    drop(b);
    let data = ArrayData::builder(DataType::Int64)
        .len(0)
        .buffers(vec![empty])
        .build()
        .unwrap();
    let input = batch(vec![arrow_array::make_array(data)]);
    let mut c = Control::default();
    let (l, dropped) = lease(&mut c);
    let output = attach(Input::new(input, l), Limits::default(), &mut c).unwrap();
    let alias = output.column(0).to_data().buffers()[0].clone();
    assert!(alias.is_empty());
    assert_eq!(alias.capacity(), 0);
    assert_eq!(alias.as_ptr(), pointer);
    drop(output);
    assert!(!dropped.load(Ordering::Acquire));
    assert!(!payload_dropped.load(Ordering::Acquire));
    assert!(c.live() > 73);
    drop(alias);
    assert!(dropped.load(Ordering::Acquire));
    assert!(payload_dropped.load(Ordering::Acquire));
    assert_eq!(c.live(), 0);
}
/// The same one-entry metadata built from a map with or without spare
/// capacity. Arrow 60 copies both into identical ordered maps.
fn same_metadata(sparse: bool) -> std::collections::HashMap<String, String> {
    let mut out = if sparse {
        std::collections::HashMap::with_capacity(4096)
    } else {
        std::collections::HashMap::new()
    };
    out.insert("k".into(), "v".into());
    out
}
#[test]
fn complete_equivalent_stored_graphs_are_checked_for_struct_list_map_and_schema() {
    let small =
        Arc::new(Field::new("value", DataType::Int32, true).with_metadata(same_metadata(false)));
    let hidden =
        Arc::new(Field::new("value", DataType::Int32, true).with_metadata(same_metadata(true)));
    let child: ArrayRef = Arc::new(StructArray::new(
        vec![small.clone()].into(),
        vec![Arc::new(Int32Array::from(vec![1]))],
        None,
    ));
    let sparse_struct = DataType::Struct(vec![hidden.clone()].into());
    let small_struct = DataType::Struct(vec![small.clone()].into());
    let parent: ArrayRef = Arc::new(StructArray::new(
        vec![Arc::new(Field::new("inner", sparse_struct.clone(), true))].into(),
        vec![child.clone()],
        None,
    ));
    let small_parent =
        DataType::Struct(vec![Arc::new(Field::new("inner", small_struct.clone(), true))].into());
    let structure = RecordBatch::try_new(
        Arc::new(Schema::new(vec![Field::new("root", small_parent, true)])),
        vec![parent],
    )
    .unwrap();
    let list: ArrayRef = Arc::new(ListArray::new(
        Arc::new(Field::new("item", sparse_struct.clone(), true)),
        OffsetBuffer::new(ScalarBuffer::from(vec![0, 1])),
        child.clone(),
        None,
    ));
    let list = RecordBatch::try_new(
        Arc::new(Schema::new(vec![Field::new(
            "root",
            DataType::List(Arc::new(Field::new("item", small_struct.clone(), true))),
            true,
        )])),
        vec![list],
    )
    .unwrap();
    let key_small =
        Arc::new(Field::new("key", DataType::Utf8, false).with_metadata(same_metadata(false)));
    let key_hidden =
        Arc::new(Field::new("key", DataType::Utf8, false).with_metadata(same_metadata(true)));
    let value = Arc::new(Field::new("value", DataType::Int32, true));
    let entries = StructArray::new(
        vec![key_small.clone(), value.clone()].into(),
        vec![
            Arc::new(StringArray::from(vec!["k"])),
            Arc::new(Int32Array::from(vec![1])),
        ],
        None,
    );
    let map: ArrayRef = Arc::new(MapArray::new(
        Arc::new(Field::new(
            "entries",
            DataType::Struct(vec![key_hidden, value.clone()].into()),
            false,
        )),
        OffsetBuffer::new(ScalarBuffer::from(vec![0, 1])),
        entries,
        None,
        false,
    ));
    let map = RecordBatch::try_new(
        Arc::new(Schema::new(vec![Field::new(
            "root",
            DataType::Map(
                Arc::new(Field::new(
                    "entries",
                    DataType::Struct(vec![key_small, value].into()),
                    false,
                )),
                false,
            ),
            true,
        )])),
        vec![map],
    )
    .unwrap();
    let schema_only = RecordBatch::try_new(
        Arc::new(Schema::new(vec![Field::new("root", sparse_struct, true)])),
        vec![child],
    )
    .unwrap();
    for input in [structure, list, map, schema_only] {
        let mut c = Control::default();
        let (r, o) = observe(usize::MAX, || {
            quote::<OriginalLease, _>(&input, Limits::default(), &mut c)
        });
        // A sparse source map's capacity does not survive the conversion, so
        // the equivalent stored graphs quote like their visible schema.
        assert!(r.is_ok(), "{r:?}");
        let _ = o;
    }
}
#[test]
fn root_schema_metadata_is_bounded_even_for_zero_columns() {
    let input = RecordBatch::try_new_with_options(
        Arc::new(Schema::new_with_metadata(
            Vec::<Field>::new(),
            over_limit_metadata(),
        )),
        Vec::new(),
        &arrow_array::RecordBatchOptions::new().with_row_count(Some(0)),
    )
    .unwrap();
    let mut c = Control::default();
    let (r, o) = observe(usize::MAX, || {
        quote::<OriginalLease, _>(&input, Limits::default(), &mut c)
    });
    assert!(matches!(
        r,
        Err(AliasError::Limit("schema metadata entries"))
    ));
    assert_eq!(o.ordinal, 0);
}
#[test]
fn logical_declaration_occurrence_limits_and_exact_work_are_enforced() {
    let input = fixture();
    let mut c = Control::default();
    let q = quote::<OriginalLease, _>(&input, Limits::default(), &mut c).unwrap();
    assert!(q.type_nodes > q.nodes);
    assert!(q.fields > input.num_columns());
    for limits in [
        Limits {
            type_nodes: q.type_nodes - 1,
            ..Limits::default()
        },
        Limits {
            fields: q.fields - 1,
            ..Limits::default()
        },
        Limits {
            work: q.charged_work - 1,
            ..Limits::default()
        },
    ] {
        let (r, o) = observe(usize::MAX, || {
            quote::<OriginalLease, _>(&input, limits, &mut c)
        });
        assert!(matches!(r, Err(AliasError::Limit(_))));
        assert_eq!(o.ordinal, 0);
    }
    assert!(
        quote::<OriginalLease, _>(
            &input,
            Limits {
                work: q.charged_work,
                type_nodes: q.type_nodes,
                fields: q.fields,
                ..Limits::default()
            },
            &mut c
        )
        .is_ok()
    );
}
#[test]
fn wide_in_place_struct_container_requests_fit_prior_quote() {
    let fields = (0..63)
        .map(|i| Arc::new(Field::new(format!("f{i}"), DataType::Int32, true)))
        .collect::<Vec<_>>();
    let children = (0..63)
        .map(|_| Arc::new(Int32Array::from(vec![1, 2, 3])) as ArrayRef)
        .collect::<Vec<_>>();
    let input = batch(vec![Arc::new(StructArray::new(
        fields.into(),
        children,
        None,
    ))]);
    let mut c = Control::default();
    let q = quote::<OriginalLease, _>(&input, Limits::default(), &mut c).unwrap();
    let (l, _) = lease(&mut c);
    let (out, o) = observe(usize::MAX, || {
        attach(Input::new(input, l), Limits::default(), &mut c).unwrap()
    });
    assert!(o.total <= q.requested_bytes);
    drop(out);
    assert_eq!(c.live(), 0);
}

#[test]
fn all_empty_buffer_constructor_refusals_preserve_original_error_and_release() {
    fn input(c: &mut Control) -> (Input<OriginalLease>, Arc<AtomicBool>) {
        let (lease, dropped) = lease(c);
        (
            Input::new(
                batch(vec![Arc::new(Int64Array::from(vec![1, 2, 3]).slice(0, 0))]),
                lease,
            ),
            dropped,
        )
    }
    let mut c = Control::default();
    let (first, _) = input(&mut c);
    let q = quote::<OriginalLease, _>(
        &batch(vec![Arc::new(Int64Array::from(vec![1, 2, 3]).slice(0, 0))]),
        Limits::default(),
        &mut c,
    )
    .unwrap();
    let (out, observation) = observe(usize::MAX, || {
        attach(first, Limits::default(), &mut c).unwrap()
    });
    drop(out);
    assert_eq!(c.live(), 0);
    let checks = c.state.lock().unwrap().checks;
    // A separate run below derives just attach's checkpoint count; quote above
    // is an independently measured prior inspection rather than a bypass token.
    let mut reference = Control::default();
    let (sample, _) = input(&mut reference);
    drop(attach(sample, Limits::default(), &mut reference).unwrap());
    let prefixes = reference.state.lock().unwrap().checks;
    assert!(checks > prefixes);
    for prefix in 0..prefixes {
        let mut c = Control::default();
        let (input, dropped) = input(&mut c);
        c.state.lock().unwrap().cancel_at = Some(prefix);
        let e = attach(input, Limits::default(), &mut c)
            .unwrap_err()
            .into_interrupted()
            .unwrap();
        assert!(Arc::ptr_eq(&e.0, &c.identity));
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(c.live(), 0);
    }
    let failures = observation.events[..observation.ordinal]
        .iter()
        .enumerate()
        .filter_map(|(i, e)| e.fallible.then_some(i))
        .collect::<Vec<_>>();
    for ordinal in &failures {
        let mut c = Control::default();
        let (input, dropped) = input(&mut c);
        let (result, _) = observe(*ordinal, || attach(input, Limits::default(), &mut c));
        assert!(matches!(result, Err(AliasError::Allocation)));
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(c.live(), 0);
    }
    let mut c = Control::default();
    let (input, dropped) = input(&mut c);
    let (r, o) = observe(usize::MAX, || {
        attach(
            input,
            Limits {
                requested_bytes: q.requested_bytes - 1,
                ..Limits::default()
            },
            &mut c,
        )
    });
    assert!(matches!(r, Err(AliasError::Limit("requested storage"))));
    assert_eq!(o.ordinal, 0);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(c.live(), 0);
    println!(
        "ZERO prefixes={prefixes} fallible={failures:?} quote={}",
        q.requested_bytes
    );
}

#[path = "scalar_tests.rs"]
mod scalar_tests;

#[path = "observer_integration_tests.rs"]
mod observer_integration_tests;

#[path = "original_row_fallible_tests.rs"]
mod original_row_fallible_tests;
