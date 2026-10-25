//! Actual native bridge refusal/order tests. Source and working permits use one
//! real CaptureRuntime. No official constructor quota or success authority is
//! supplied here: every official reservation deliberately refuses.
use super::*;
use apache_avro::{Codec, Writer};
use prisena_capture::{CaptureLimits, CaptureReservation, CaptureRuntime, ResourceDelta};
use std::alloc::Layout;
use std::alloc::{GlobalAlloc, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, Default)]
struct Requests {
    active: bool,
    requested: usize,
    count: usize,
}
thread_local! {
    static REQUESTS: Cell<Requests> = const { Cell::new(Requests { active: false, requested: 0, count: 0 }) };
}
#[derive(Clone, Copy, Default)]
struct LiveRequests {
    active: bool,
    live: usize,
    requested: usize,
    invalid_subtraction: bool,
}
thread_local! {
    static LIVE_REQUESTS: Cell<LiveRequests> = const { Cell::new(LiveRequests { active: false, live: 0, requested: 0, invalid_subtraction: false }) };
}
fn live_change(removed: usize, added: usize) {
    let _ = LIVE_REQUESTS.try_with(|slot| {
        let mut value = slot.get();
        if value.active {
            if let Some(old) = value.live.checked_sub(removed) {
                value.live = old.saturating_add(added);
            } else {
                value.invalid_subtraction = true;
            }
            value.requested = value.requested.saturating_add(added);
            slot.set(value);
        }
    });
}
struct RequestedSystem;
fn record_request(bytes: usize) {
    let _ = REQUESTS.try_with(|slot| {
        let mut value = slot.get();
        if value.active {
            value.requested = value.requested.saturating_add(bytes);
            value.count = value.count.saturating_add(1);
            slot.set(value);
        }
    });
}
// SAFETY: the allocator delegates unchanged to System. Its const TLS observer
// records only integers and itself allocates nothing; no flags or custom heap.
unsafe impl GlobalAlloc for RequestedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_request(layout.size());
        live_change(0, layout.size());
        // SAFETY: original caller contract is delegated unchanged.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_request(layout.size());
        live_change(0, layout.size());
        // SAFETY: original caller contract is delegated unchanged.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_request(new_size);
        live_change(layout.size(), new_size);
        // SAFETY: original caller pointer/layout/size contract is unchanged.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        live_change(layout.size(), 0);
        // SAFETY: original caller pointer/layout contract is unchanged.
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static TEST_ALLOCATOR: RequestedSystem = RequestedSystem;
fn observed<T>(action: impl FnOnce() -> T) -> (T, Requests) {
    REQUESTS.with(|slot| {
        assert!(!slot.get().active);
        slot.set(Requests {
            active: true,
            ..Requests::default()
        });
    });
    struct StopObservation;
    impl Drop for StopObservation {
        fn drop(&mut self) {
            let _ = REQUESTS.try_with(|slot| slot.set(Requests::default()));
        }
    }
    let guard = StopObservation;
    let value = action();
    let requests = REQUESTS.with(|slot| slot.replace(Requests::default()));
    drop(guard);
    (value, requests)
}
fn live_observed<T>(action: impl FnOnce() -> T) -> (T, LiveRequests) {
    LIVE_REQUESTS.with(|slot| {
        assert!(!slot.get().active);
        slot.set(LiveRequests {
            active: true,
            ..LiveRequests::default()
        });
    });
    struct StopLiveObservation;
    impl Drop for StopLiveObservation {
        fn drop(&mut self) {
            let _ = LIVE_REQUESTS.try_with(|slot| slot.set(LiveRequests::default()));
        }
    }
    let guard = StopLiveObservation;
    let value = action();
    let sample = LIVE_REQUESTS.with(|slot| slot.replace(LiveRequests::default()));
    drop(guard);
    (value, sample)
}
fn finite_fixture_observation(sample: Requests) {
    assert!(sample.active && sample.count > 0);
    // All requests in the native synchronous import, including Complete and
    // harness traces, are included. No source attribution or production q.
    assert!(sample.requested <= FIXTURE_OFFICIAL as usize);
}

#[derive(Debug)]
struct Stop {
    reason: &'static str,
    identity: Arc<()>,
}
impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason)
    }
}
impl std::error::Error for Stop {}
struct Current {
    runtime: CaptureRuntime,
    identity: Arc<()>,
    requests: Vec<u64>,
    constructors: Vec<Constructor>,
    official_calls: usize,
    refuse_first: bool,
    // Explicit finite trusted-fixture scope only; never a production default.
    fixture_official: bool,
    stop_at_normalize: bool,
    trace_constructors: bool,
}
impl Current {
    fn new() -> Self {
        Self {
            runtime: CaptureRuntime::new(
                "iceberg-native-refusal-test-v1",
                CaptureLimits {
                    retained_bytes: 1024 * 1024,
                    accounted_high_water_bytes: 128 * 1024 * 1024,
                    metadata_source_read_bytes: 1024 * 1024,
                    witnessed_subjects: 1,
                    provider_paths: 1,
                    opaque_handles: 1,
                    deadline_millis: 60_000,
                    max_blocking_tasks: 1,
                    max_open_subjects: 1,
                },
            )
            .unwrap(),
            identity: Arc::new(()),
            requests: Vec::new(),
            constructors: Vec::new(),
            official_calls: 0,
            refuse_first: false,
            fixture_official: false,
            stop_at_normalize: false,
            trace_constructors: true,
        }
    }
    fn stop(&self, reason: &'static str) -> Stop {
        Stop {
            reason,
            identity: self.identity.clone(),
        }
    }
    fn alive(&self) -> CompleteCheck<Stop> {
        let runtime = self.runtime.clone();
        let identity = self.identity.clone();
        Arc::new(move || {
            runtime.check_live().map_err(|_| Stop {
                reason: "original current stopped",
                identity: identity.clone(),
            })
        })
    }
}
impl CompleteControl for Current {
    type Error = Stop;
    type Permit = CaptureReservation;
    fn checkpoint(&mut self) -> Result<(), Stop> {
        self.runtime
            .check_live()
            .map_err(|_| self.stop("original current stopped"))
    }
    fn reserve_working(&mut self, bytes: u64) -> Result<Self::Permit, Stop> {
        self.requests.push(bytes);
        if self.refuse_first && self.requests.len() == 1 {
            return Err(self.stop("original wrapper refused"));
        }
        self.runtime
            .reserve(ResourceDelta::default().working_bytes(bytes))
            .map_err(|_| self.stop("original working refused"))
    }
}
impl Control for Current {
    fn reserve_official(&mut self, input: OfficialInput<'_>) -> Result<Self::Permit, Stop> {
        self.official_calls += 1;
        if self.fixture_official {
            // Source-driven general constructor admission is still required.
            // These few immutable fixtures have a separate explicit original
            // payment; whole-entry System observation below is conservative
            // and includes Complete/SDK/harness allocations, with no source
            // attribution or production-bound claim.
            return self
                .runtime
                .reserve(ResourceDelta::default().working_bytes(FIXTURE_OFFICIAL))
                .map_err(|_| self.stop("original fixture scope refused"));
        }
        let OfficialInput::WriterSchema { header } = input else {
            panic!("only actual writer Header expected")
        };
        assert!(!header.writer_schema.is_empty());
        Err(self.stop("original official refused"))
    }
    fn constructor(&mut self, point: Constructor) {
        if self.trace_constructors {
            self.constructors.push(point);
        }
        if self.stop_at_normalize && matches!(point, Constructor::Normalize) {
            let _ = self.runtime.request_cancel();
        }
    }
}
struct SourceOwner {
    bytes: Arc<[u8]>,
    _permit: CaptureReservation,
    dropped: Arc<AtomicUsize>,
}
impl Drop for SourceOwner {
    fn drop(&mut self) {
        assert_eq!(
            Arc::strong_count(&self.bytes),
            1,
            "external source aliases must drain first"
        );
        self.dropped.fetch_add(1, Ordering::SeqCst);
    }
}
fn source(current: &Current, bytes: &[u8]) -> (Arc<[u8]>, SourceOwner, Arc<AtomicUsize>) {
    let layout = Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::array::<u8>(bytes.len()).unwrap())
        .unwrap()
        .0
        .pad_to_align();
    let permit = current
        .runtime
        .reserve(ResourceDelta::default().working_bytes(layout.size() as u64))
        .unwrap();
    let bytes: Arc<[u8]> = Arc::from(bytes);
    let dropped = Arc::new(AtomicUsize::new(0));
    let owner = SourceOwner {
        bytes: bytes.clone(),
        _permit: permit,
        dropped: dropped.clone(),
    };
    (bytes, owner, dropped)
}
fn empty_records(rows: usize, block_each: bool) -> Vec<u8> {
    let schema = Schema::parse_str(r#"{"type":"record","name":"empty","fields":[]}"#).unwrap();
    let mut writer = Writer::with_codec(&schema, Vec::new(), Codec::Null).unwrap();
    for _ in 0..rows {
        writer.append_value(Value::Record(Vec::new())).unwrap();
        if block_each {
            writer.flush().unwrap();
        }
    }
    writer.into_inner().unwrap()
}
fn list(
    current: &mut Current,
    bytes: &[u8],
) -> (
    Failure<Stop, CaptureReservation, SourceOwner>,
    Arc<AtomicUsize>,
) {
    let (bytes, owner, dropped) = source(current, bytes);
    let alive = current.alive();
    let failure = manifest_list(
        bytes,
        owner,
        CompleteCodec::Null,
        current,
        alive,
        FormatVersion::V2,
    )
    .unwrap_err();
    (failure, dropped)
}
#[test]
fn official_refusal_precedes_every_real_apache_and_iceberg_constructor() {
    let mut current = Current::new();
    let (failure, source_dropped) = list(&mut current, &empty_records(1, false));
    assert_eq!(current.official_calls, 1);
    assert!(current.constructors.is_empty());
    let Some(complete) = failure.complete() else {
        panic!("owning Complete failure expected")
    };
    let CompleteCause::Resource(error) = complete.cause() else {
        panic!("original resource error expected")
    };
    assert_eq!(error.reason, "original official refused");
    assert!(Arc::ptr_eq(&error.identity, &current.identity));
    assert!(failure.partial_values().is_empty());
    assert_eq!(source_dropped.load(Ordering::SeqCst), 1);
    assert!(current.runtime.progress().working_bytes > 0);
    drop(failure);
    assert_eq!(current.runtime.progress().working_bytes, 0);
    assert_eq!(current.runtime.progress().outstanding_reservations, 0);
}
#[test]
fn actual_list_row_ceiling_refuses_before_official_payment_or_construction() {
    let mut current = Current::new();
    let (failure, _) = list(
        &mut current,
        &empty_records(MAX_MANIFEST_LIST_ROWS + 1, false),
    );
    assert_eq!(current.official_calls, 0);
    assert!(current.constructors.is_empty());
    assert!(matches!(
        failure.semantic(),
        Some(Semantic::Shape(ShapeError::Range))
    ));
    drop(failure);
    assert_eq!(current.runtime.progress().working_bytes, 0);
}
#[test]
fn tiny_physical_blocks_each_receive_an_actual_batch_permit_slot() {
    let mut current = Current::new();
    let blocks = MAX_MANIFEST_LIST_ROWS;
    let (failure, _) = list(&mut current, &empty_records(blocks, true));
    // Header requests this exact native Permit Vec before official admission.
    // 128 one-record blocks require 128 slots, whereas ceil(total/64) is only2.
    let slots = values::array_layout::<CaptureReservation>(blocks + 3).unwrap() as u64;
    assert!(current.requests.contains(&slots));
    assert_eq!(current.official_calls, 1);
    assert!(current.constructors.is_empty());
    drop(failure);
    assert_eq!(current.runtime.progress().working_bytes, 0);
}
#[test]
fn wrapper_refusal_keeps_source_and_original_error_together_until_last_drop() {
    let mut current = Current::new();
    current.refuse_first = true;
    let (failure, source_dropped) = list(&mut current, &empty_records(1, false));
    assert_eq!(source_dropped.load(Ordering::SeqCst), 0);
    assert_eq!(current.official_calls, 0);
    let FailureKind::BeforeCapture { cause, .. } = &failure.inner else {
        panic!("pre-capture refusal expected")
    };
    assert!(Arc::ptr_eq(&cause.identity, &current.identity));
    assert_eq!(cause.reason, "original wrapper refused");
    assert!(current.runtime.progress().working_bytes > 0);
    drop(failure);
    assert_eq!(source_dropped.load(Ordering::SeqCst), 1);
    assert_eq!(current.runtime.progress().working_bytes, 0);
}

const FIXTURE_OFFICIAL: u64 = 16 * 1024 * 1024;

#[test]
fn v2_real_complete_list_and_manifest_normalization_preserve_actual_parent_occurrences() {
    for null_first in [true, false] {
        let fixture = fixtures::list_fixture(FormatVersion::V2, null_first, Codec::Null);
        let oracle = ManifestList::parse_with_version(&fixture.bytes, FormatVersion::V2).unwrap();
        let expected_values = apache_avro::Reader::new(&fixture.bytes[..])
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(expected_values, fixture.values);
        assert!(matches!(fixture.writer, Schema::Record(_)));
        let mut current = Current::new();
        current.fixture_official = true;
        let (bytes, owner, source_dropped) = source(&current, &fixture.bytes);
        let alive = current.alive();
        let (output, sample) = observed(|| {
            manifest_list(
                bytes,
                owner,
                CompleteCodec::Null,
                &mut current,
                alive,
                FormatVersion::V2,
            )
        });
        finite_fixture_observation(sample);
        let output = output.unwrap();
        assert_eq!(output.get(), &oracle);
        assert_eq!(current.official_calls, 2); // actual Header and actual EOF Values
        assert_eq!(source_dropped.load(Ordering::SeqCst), 1);
        drop(output);
        assert_eq!(current.runtime.progress().working_bytes, 0);
        for empty in [true, false] {
            let (fixture, mut parent) = if empty {
                fixtures::empty_partition_fixture(FormatVersion::V2, null_first, Codec::Null)
            } else {
                fixtures::manifest_fixture(FormatVersion::V2, null_first, Codec::Null)
            };
            let raw = Manifest::parse_avro(&fixture.bytes).unwrap();
            for (snapshot, sequence) in [(99, 7), (100, 8)] {
                parent.added_snapshot_id = snapshot;
                parent.sequence_number = sequence;
                let mut current = Current::new();
                current.fixture_official = true;
                let (bytes, owner, _) = source(&current, &fixture.bytes);
                let alive = current.alive();
                let (output, sample) = observed(|| {
                    manifest(
                        bytes,
                        owner,
                        CompleteCodec::Null,
                        &mut current,
                        alive,
                        &parent,
                    )
                });
                finite_fixture_observation(sample);
                let output = output.unwrap();
                assert_eq!(output.get().metadata(), raw.metadata());
                assert_eq!(output.get().entries().len(), raw.entries().len());
                for (actual, original) in output.get().entries().iter().zip(raw.entries()) {
                    assert_eq!(actual.data_file(), original.data_file());
                    assert_eq!(
                        actual.snapshot_id(),
                        original.snapshot_id().or(Some(snapshot))
                    );
                }
                assert_eq!(output.get().entries()[0].sequence_number(), Some(sequence));
                assert_eq!(current.official_calls, 3); // writer/metadata/EOF normalizer
                assert!(current.constructors.contains(&Constructor::SchemaCache));
                // This exact retained schema is already warm. Disable only the
                // caller-owned trace Vec, then observe actual second lookups.
                current.trace_constructors = false;
                let alive = current.alive();
                let (repeat, cached) = observed(|| {
                    super::super::schema_cache::schema(
                        &output.get().metadata().schema,
                        &mut current,
                        &alive,
                    )
                });
                repeat.unwrap();
                assert_eq!(cached.requested, 0);
                assert_eq!(cached.count, 0);
                drop(output);
                assert_eq!(current.runtime.progress().working_bytes, 0);
                assert_eq!(current.runtime.progress().outstanding_reservations, 0);
            }
        }
    }
}
#[test]
fn actual_eof_values_stay_owned_when_current_stops_before_official_normalization() {
    let fixture = fixtures::list_fixture(FormatVersion::V2, true, Codec::Null);
    let mut current = Current::new();
    current.fixture_official = true;
    current.stop_at_normalize = true;
    let (bytes, owner, source_dropped) = source(&current, &fixture.bytes);
    let alive = current.alive();
    let failure = manifest_list(
        bytes,
        owner,
        CompleteCodec::Null,
        &mut current,
        alive,
        FormatVersion::V2,
    )
    .unwrap_err();
    let Some(Semantic::Current(error)) = failure.semantic() else {
        panic!("original current cause expected")
    };
    assert!(Arc::ptr_eq(&error.identity, &current.identity));
    assert_eq!(failure.partial_values().len(), fixture.values.len());
    assert_eq!(current.official_calls, 2);
    assert_eq!(source_dropped.load(Ordering::SeqCst), 1);
    assert!(current.runtime.progress().working_bytes > 0);
    drop(failure);
    assert_eq!(current.runtime.progress().working_bytes, 0);
    assert_eq!(current.runtime.progress().outstanding_reservations, 0);
}

#[test]
fn original_paid_cache_preparation_warms_nested_struct_list_and_map_indexes_once() {
    let schema: iceberg::spec::Schema = serde_json::from_str(r#"{
        "type":"struct","schema-id":0,"fields":[
            {"id":1,"name":"outer","required":true,"type":{"type":"struct","fields":[
                {"id":2,"name":"id","required":true,"type":"long"}
            ]}},
            {"id":3,"name":"list","required":false,"type":{"type":"list","element-id":4,"element-required":false,"element":{"type":"struct","fields":[
                {"id":5,"name":"label","required":false,"type":"string"}
            ]}}},
            {"id":6,"name":"map","required":false,"type":{"type":"map","key-id":7,"value-id":8,"key":"string","value-required":false,"value":{"type":"struct","fields":[
                {"id":9,"name":"number","required":false,"type":"long"}
            ]}}}
        ]
    }"#).unwrap();
    let mut current = Current::new();
    current.trace_constructors = false;
    // Existing trusted fixture objects are caller-owned. This original real
    // account payment precedes all cache constructors; it is not a production
    // general Schema-construction quote or an allocation/RSS bound.
    let payment = current
        .runtime
        .reserve(ResourceDelta::default().working_bytes(FIXTURE_OFFICIAL))
        .unwrap();
    let alive = current.alive();
    let (first, initial) =
        observed(|| super::super::schema_cache::schema(&schema, &mut current, &alive));
    first.unwrap();
    assert!(initial.requested > 0);
    assert!(initial.requested <= FIXTURE_OFFICIAL as usize);
    let (second, repeated) =
        observed(|| super::super::schema_cache::schema(&schema, &mut current, &alive));
    second.unwrap();
    assert_eq!(repeated.count, 0);
    assert_eq!(repeated.requested, 0);
    assert_eq!(current.runtime.progress().working_bytes, FIXTURE_OFFICIAL);
    drop(schema);
    drop(payment);
    assert_eq!(current.runtime.progress().working_bytes, 0);
}

#[test]
fn actual_official_entry_alias_keeps_its_explicit_original_owner_through_last_drop() {
    let (fixture, parent) = fixtures::manifest_fixture(FormatVersion::V2, true, Codec::Null);
    let mut current = Current::new();
    current.fixture_official = true;
    let (bytes, owner, source_dropped) = source(&current, &fixture.bytes);
    let alive = current.alive();
    let output = manifest(
        bytes,
        owner,
        CompleteCodec::Null,
        &mut current,
        alive,
        &parent,
    )
    .unwrap();
    assert_eq!(source_dropped.load(Ordering::SeqCst), 1);
    let wrapping = Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<Owned<Manifest, CaptureReservation>>())
        .unwrap()
        .0
        .pad_to_align();
    let wrapper = current
        .runtime
        .reserve(ResourceDelta::default().working_bytes(wrapping.size() as u64))
        .unwrap();
    let output = Arc::new(output);
    struct EntryAlias {
        entry: iceberg::spec::ManifestEntryRef,
        owner: Arc<Owned<Manifest, CaptureReservation>>,
        // All actual payload/Arc aliases die before this prior wrapper payment.
        _wrapper: CaptureReservation,
    }
    let alias = EntryAlias {
        entry: output.get().entries()[0].clone(),
        owner: output.clone(),
        _wrapper: wrapper,
    };
    let original = current.runtime.clone();
    let before = original.progress().working_bytes;
    assert!(before > 0);
    drop(output);
    drop(current);
    assert_eq!(original.progress().working_bytes, before);
    assert_eq!(
        alias.entry.file_path(),
        alias.owner.get().entries()[0].file_path()
    );
    drop(alias);
    assert_eq!(original.progress().working_bytes, 0);
    assert_eq!(original.progress().outstanding_reservations, 0);
    // A bare stock entry Arc does not carry this funding owner automatically.
}

#[test]
fn actual_readonly_layout_reflection_is_zero_allocation_on_first_and_second_calls() {
    let (layouts, sample) = observed(|| {
        let first = iceberg::spec::checked_records::requested_layouts::constructor_layouts();
        let second = iceberg::spec::checked_records::requested_layouts::constructor_layouts();
        (first, second)
    });
    assert_eq!(sample.count, 0);
    assert_eq!(sample.requested, 0);
    assert_eq!(layouts.0, layouts.1);
    assert!(
        layouts
            .0
            .schema
            .iter()
            .any(|value| value.name == "StructAccessor")
    );
}
#[test]
fn actual_cold_and_alias_audit_refusals_are_zero_allocation_and_warmed_capacities_cover_storage() {
    use iceberg::spec::checked_records::retained_storage as storage;
    // Fixed original serde input, not a TableMetadataBuilder/mutated map route.
    // Caller/Runtime/observer setup occurs outside the constructor observation.
    const INPUT: &str = r#"{"type":"struct","schema-id":0,"fields":[
        {"id":1,"name":"one","required":false,"type":"string"},
        {"id":2,"name":"two","required":false,"type":"long"},
        {"id":3,"name":"three","required":false,"type":"long"}
    ]}"#;
    let cold: iceberg::spec::Schema = serde_json::from_str(INPUT).unwrap();
    let (refusal, cold_sample) = observed(|| storage::schema(&cold));
    assert_eq!(refusal, Err(storage::Refusal::CacheNotWarm));
    assert_eq!(cold_sample.requested, 0);
    assert_eq!(cold_sample.count, 0);
    drop(cold);
    let aliases = iceberg::spec::Schema::builder()
        .with_fields([Arc::new(iceberg::spec::NestedField::optional(
            1,
            "id",
            iceberg::spec::Type::Primitive(iceberg::spec::PrimitiveType::Long),
        ))])
        .with_alias([("opaque-alias".to_owned(), 1)].into_iter().collect())
        .build()
        .unwrap();
    let (refusal, alias_sample) = observed(|| storage::schema(&aliases));
    assert_eq!(refusal, Err(storage::Refusal::AliasMap));
    assert_eq!(alias_sample.requested, 0);
    assert_eq!(alias_sample.count, 0);
    drop(aliases);
    let mut current = Current::new();
    current.trace_constructors = false;
    let payment = current
        .runtime
        .reserve(ResourceDelta::default().working_bytes(FIXTURE_OFFICIAL))
        .unwrap();
    let alive = current.alive();
    let (warm, created) = live_observed(|| {
        let value: iceberg::spec::Schema = serde_json::from_str(INPUT).unwrap();
        super::super::schema_cache::schema(&value, &mut current, &alive).unwrap();
        value
    });
    assert!(!created.invalid_subtraction);
    assert!(created.live > 0);
    assert!(created.requested <= FIXTURE_OFFICIAL as usize);
    let ((first, second), audit_sample) =
        observed(|| (storage::schema(&warm), storage::schema(&warm)));
    let first = first.unwrap();
    assert_eq!(Ok(first), second);
    assert_eq!(audit_sample.requested, 0);
    assert_eq!(audit_sample.count, 0);
    // This exact synchronous fixed-input window contains no external object
    // Drop. Its live requested Layout sum conservatively includes all work in
    // the window; it is neither RSS nor a general production constructor bound.
    assert!(first >= std::mem::size_of::<iceberg::spec::Schema>() + created.live);
    drop(warm);
    drop(payment);
    assert_eq!(current.runtime.progress().working_bytes, 0);
}
