//! Finite trusted-fixture proof, not a production constructor or RSS allowance.
use super::*;
use apache_avro::{Codec, Reader};
use datafusion::execution::memory_pool::{MemoryConsumer, MemoryPool, MemoryReservation};
use datafusion::prelude::SessionContext;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::error::Error;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, Weak};

// The ordinary test allocator remains System. Disabled on every thread except
// the precise synchronous Value-copy interval in one fixture proof. No flags,
// alternate target/profile, global allocation bound or native authority follows.
#[derive(Clone, Copy, Default)]
struct Allocations {
    active: bool,
    requested: usize,
    allocations: usize,
    reallocations: usize,
}
thread_local! {
    static ALLOCATIONS: Cell<Allocations> = const { Cell::new(Allocations { active: false, requested: 0, allocations: 0, reallocations: 0 }) };
    static WHOLE_IMPORT: Cell<Allocations> = const { Cell::new(Allocations { active: false, requested: 0, allocations: 0, reallocations: 0 }) };
}
struct RequestedSystem;
fn requested(bytes: usize, realloc: bool) {
    fn record(slot: &Cell<Allocations>, bytes: usize, realloc: bool) {
        let mut state = slot.get();
        if state.active {
            state.requested = state.requested.saturating_add(bytes);
            state.allocations += usize::from(!realloc);
            state.reallocations += usize::from(realloc);
            slot.set(state);
        }
    }
    let _ = ALLOCATIONS.try_with(|slot| record(slot, bytes, realloc));
    let _ = WHOLE_IMPORT.try_with(|slot| record(slot, bytes, realloc));
}
// SAFETY: all allocation behavior delegates unchanged to System; the const TLS
// instrumentation only records integer request facts and performs no allocation.
unsafe impl GlobalAlloc for RequestedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        requested(layout.size(), false);
        // SAFETY: the caller supplies the GlobalAlloc layout contract.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        requested(layout.size(), false);
        // SAFETY: the caller supplies the GlobalAlloc layout contract.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        requested(new_size, true);
        // SAFETY: the pointer/layout/new-size contract is delegated unchanged.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the original allocation/layout contract is delegated unchanged.
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static TEST_ALLOCATOR: RequestedSystem = RequestedSystem;
fn allocation_start() {
    ALLOCATIONS.with(|slot| {
        slot.set(Allocations {
            active: true,
            ..Allocations::default()
        })
    });
}
fn allocation_stop() -> Option<Allocations> {
    ALLOCATIONS.with(|slot| {
        let old = slot.replace(Allocations::default());
        old.active.then_some(old)
    })
}

// A conservative finite-fixture observation of the ENTIRE synchronous import:
// source/Complete/Value allocations are counted too, so the official constructor
// subset cannot exceed this sum. Admission is still the ORIGINAL prior payment;
// this observation never authorizes a later constructor or a production input.
fn whole_import_start() {
    WHOLE_IMPORT.with(|slot| {
        slot.set(Allocations {
            active: true,
            ..Allocations::default()
        })
    });
}
fn whole_import_within_prepaid_fixture_scope() {
    let sample = WHOLE_IMPORT.with(|slot| slot.replace(Allocations::default()));
    assert!(sample.active && sample.allocations > 0);
    assert!(
        sample.requested <= OFFICIAL,
        "finite fixture import requested {} bytes, declared prior scope {}",
        sample.requested,
        OFFICIAL
    );
}

// These are declared, actually prepaid fixture constructor scopes, NOT measured
// Apache/Iceberg layout bounds or product defaults. Value payload storage below
// has its separate exact two-pass/same-original-ledger admission and probe.
const ORIGINAL: usize = 512 * 1024 * 1024;
const OFFICIAL: usize = 96 * 1024 * 1024;
#[derive(Debug)]
struct Ledger {
    live: AtomicUsize,
    peak: AtomicUsize,
    writer_dropped: AtomicBool,
    _payment: Mutex<MemoryReservation>,
}
impl Drop for Ledger {
    fn drop(&mut self) {
        // Drop runs before the real MemoryReservation field refunds its pool.
        // Default true leaves unrelated fixtures unarmed; the slice test arms
        // this only around the actual parsed Schema's owning Drop observer.
        assert!(
            self.writer_dropped.load(Ordering::SeqCst),
            "actual parsed writer Schema must Drop before original MemoryReservation refund"
        );
    }
}
#[derive(Debug)]
struct Lease {
    ledger: Arc<Ledger>,
    bytes: usize,
    source_body: Option<Weak<[u8]>>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(body) = self.source_body.take() {
            assert_eq!(
                body.strong_count(),
                0,
                "source bytes must Drop before their original source-credit refund"
            );
            // This is the only test observer Weak. Release the control block
            // before refund too, rather than extending its allocation ourselves.
            drop(body);
        }
        assert!(self.ledger.live.fetch_sub(self.bytes, Ordering::SeqCst) >= self.bytes);
    }
}
#[derive(Debug)]
struct StopError {
    reason: &'static str,
    identity: Arc<()>,
}
impl fmt::Display for StopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason)
    }
}
impl Error for StopError {}
struct Current {
    ledger: Arc<Ledger>,
    identity: Arc<()>,
    cancelled: Arc<AtomicBool>,
    requests: Vec<usize>,
    constructors: Vec<Constructor>,
    value_requests: Vec<(usize, ValueCost)>,
    root_request: Option<(usize, usize)>,
    limit: Option<(usize, usize)>,
    refuse_official: bool,
    cancel_on_official: bool,
    cancel_on_wrapper: bool,
    cancel_on_normalize: bool,
    track_allocations: bool,
    arm_allocations: bool,
    copied_allocations: Vec<Allocations>,
    inputs: Vec<OfficialInput>,
}
impl Current {
    fn new() -> (Self, Arc<dyn MemoryPool>) {
        let session = SessionContext::new();
        let pool = session.runtime_env().memory_pool.clone();
        let reservation =
            MemoryConsumer::new("iceberg-ocf-original-fixture-planning").register(&pool);
        reservation.try_grow(ORIGINAL).unwrap();
        let ledger = Arc::new(Ledger {
            live: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            writer_dropped: AtomicBool::new(true),
            _payment: Mutex::new(reservation),
        });
        (
            Self {
                ledger,
                identity: Arc::new(()),
                cancelled: Arc::new(AtomicBool::new(false)),
                requests: Vec::with_capacity(256),
                constructors: Vec::with_capacity(128),
                value_requests: Vec::with_capacity(64),
                root_request: None,
                limit: None,
                refuse_official: false,
                cancel_on_official: false,
                cancel_on_wrapper: false,
                cancel_on_normalize: false,
                track_allocations: false,
                arm_allocations: false,
                copied_allocations: Vec::with_capacity(64),
                inputs: Vec::with_capacity(4),
            },
            pool,
        )
    }
    fn error(&self, reason: &'static str) -> StopError {
        StopError {
            reason,
            identity: self.identity.clone(),
        }
    }
    fn lease(&self, bytes: usize) -> Result<Lease, StopError> {
        self.ledger
            .live
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |live| {
                live.checked_add(bytes).filter(|next| *next <= ORIGINAL)
            })
            .map_err(|_| self.error("original fixture subdivision refused"))?;
        let live = self.ledger.live.load(Ordering::SeqCst);
        self.ledger.peak.fetch_max(live, Ordering::SeqCst);
        Ok(Lease {
            ledger: self.ledger.clone(),
            bytes,
            source_body: None,
        })
    }
    fn alive(&self) -> CompleteCheck<StopError> {
        let cancelled = self.cancelled.clone();
        let identity = self.identity.clone();
        Arc::new(move || {
            if cancelled.load(Ordering::SeqCst) {
                Err(StopError {
                    reason: "original current stopped",
                    identity: identity.clone(),
                })
            } else {
                Ok(())
            }
        })
    }
}
impl CompleteControl for Current {
    type Error = StopError;
    type Permit = Lease;
    fn checkpoint(&mut self) -> Result<(), StopError> {
        if self.arm_allocations {
            allocation_start();
            self.arm_allocations = false;
        } else if let Some(sample) = allocation_stop() {
            self.copied_allocations.push(sample);
        }
        if self.cancelled.load(Ordering::SeqCst) {
            return Err(self.error("original current stopped"));
        }
        Ok(())
    }
    fn reserve_working(&mut self, bytes: u64) -> Result<Lease, StopError> {
        let bytes = usize::try_from(bytes).map_err(|_| self.error("fixture arithmetic"))?;
        let index = self.requests.len();
        self.requests.push(bytes);
        if self
            .limit
            .is_some_and(|(request, limit)| request == index && bytes > limit)
        {
            return Err(self.error("original one-less split refused"));
        }
        let lease = self.lease(bytes)?;
        if self.cancel_on_wrapper && index == 0 {
            self.cancelled.store(true, Ordering::SeqCst);
        }
        Ok(lease)
    }
}
impl Control for Current {
    fn reserve_official(&mut self, input: OfficialInput) -> Result<Lease, StopError> {
        if self.refuse_official {
            return Err(self.error("original official scope refused"));
        }
        self.inputs.push(input);
        let lease = self.lease(OFFICIAL)?;
        if self.cancel_on_official {
            self.cancelled.store(true, Ordering::SeqCst);
        }
        Ok(lease)
    }
    fn constructor(&mut self, point: Constructor) {
        self.constructors.push(point);
        if matches!(point, Constructor::Normalize) && self.cancel_on_normalize {
            self.cancelled.store(true, Ordering::SeqCst);
        }
        match point {
            Constructor::ValueBatch(cost) => {
                self.value_requests.push((self.requests.len() - 1, cost));
                self.arm_allocations = self.track_allocations;
            }
            Constructor::ValueRoot { bytes, .. } => {
                self.root_request = Some((self.requests.len() - 1, bytes))
            }
            _ => {}
        }
    }
}
struct SourcePayment {
    data: Arc<[u8]>,
    _body: Lease,
}
struct SourceOwner {
    payment: Arc<SourcePayment>,
    // Outside the Arc it covers: Arc storage is freed before this refund.
    _container: Lease,
}
fn arc_layout<T>() -> usize {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .unwrap()
        .0
        .pad_to_align()
        .size()
}
fn source(control: &Current, bytes: &[u8]) -> (Arc<[u8]>, SourceOwner) {
    let body = Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::array::<u8>(bytes.len()).unwrap())
        .unwrap()
        .0
        .pad_to_align()
        .size();
    let mut body_permit = control.lease(body).unwrap();
    let container = control.lease(arc_layout::<SourcePayment>()).unwrap();
    let data: Arc<[u8]> = Arc::from(bytes);
    body_permit.source_body = Some(Arc::downgrade(&data));
    let owner = SourceOwner {
        payment: Arc::new(SourcePayment {
            data: data.clone(),
            _body: body_permit,
        }),
        _container: container,
    };
    assert!(Arc::ptr_eq(&data, &owner.payment.data));
    (data, owner)
}
type FixtureResult<T> = Imported<T, Current, SourceOwner>;
fn decode(fixture: &fixtures::Fixture, control: &mut Current) -> FixtureResult<Vec<Value>> {
    let (bytes, owner) = source(control, &fixture.bytes);
    let alive = control.alive();
    decoded_values(bytes, owner, CompleteCodec::Null, control, alive)
}
fn list(
    fixture: &fixtures::Fixture,
    version: FormatVersion,
    control: &mut Current,
) -> FixtureResult<ManifestList> {
    let (bytes, owner) = source(control, &fixture.bytes);
    let alive = control.alive();
    manifest_list(bytes, owner, CompleteCodec::Null, control, alive, version)
}
fn entries(
    fixture: &fixtures::Fixture,
    parent: &ManifestFile,
    control: &mut Current,
) -> FixtureResult<Manifest> {
    let (bytes, owner) = source(control, &fixture.bytes);
    let alive = control.alive();
    manifest(bytes, owner, CompleteCodec::Null, control, alive, parent)
}
fn same_value(left: &Value, right: &Value) {
    match (left, right) {
        (Value::Float(a), Value::Float(b)) => assert_eq!(a.to_bits(), b.to_bits()),
        (Value::Double(a), Value::Double(b)) => assert_eq!(a.to_bits(), b.to_bits()),
        (Value::Record(a), Value::Record(b)) => {
            assert_eq!(a.len(), b.len());
            for ((an, av), (bn, bv)) in a.iter().zip(b) {
                assert_eq!(an, bn);
                same_value(av, bv);
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len());
            for (a, b) in a.iter().zip(b) {
                same_value(a, b);
            }
        }
        (Value::Union(ai, a), Value::Union(bi, b)) => {
            assert_eq!(ai, bi);
            same_value(a, b);
        }
        _ => assert_eq!(left, right),
    }
}
#[test]
fn primitive_writer_values_match_actual_apache_oracle_in_both_union_orders_and_exact_copy_layout() {
    for null_first in [true, false] {
        let fixture = fixtures::rich_fixture(null_first, Codec::Null);
        let reader = Reader::new(fixture.bytes.as_slice()).unwrap();
        assert_eq!(reader.writer_schema(), &fixture.writer);
        let raw = reader.collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(fixture.values.len(), 3);
        assert_eq!(raw.len(), 3, "absolute trusted writer/reader row oracle");
        let (mut current, pool) = Current::new();
        current.track_allocations = true;
        let checked = decode(&fixture, &mut current).unwrap();
        assert_eq!(checked.get().len(), 3);
        assert_eq!(checked.observation().rows, 3);
        assert_eq!(checked.get().len(), raw.len());
        for (left, right) in checked.get().iter().zip(&raw) {
            same_value(left, right);
        }
        for (left, right) in raw.iter().zip(&fixture.values) {
            same_value(left, right);
        }
        assert_eq!(
            checked.observation().physical_eof,
            fixture.bytes.len() as u64
        );
        assert_eq!(
            current.value_requests.len(),
            current.copied_allocations.len()
        );
        for ((_, cost), actual) in current
            .value_requests
            .iter()
            .zip(&current.copied_allocations)
        {
            assert_eq!(
                actual.requested, cost.heap,
                "real System allocation requests equal the prior two-pass Value split"
            );
            assert!(actual.allocations > 0);
            assert_eq!(
                actual.reallocations, 0,
                "fresh exact containers need no hidden overlapping reallocation"
            );
            assert!(
                cost.records > 0
                    && cost.arrays > 0
                    && cost.union_boxes > 0
                    && cost.binary_bytes > 0
            );
        }
        let weak = Arc::downgrade(&current.ledger);
        drop(current);
        assert_eq!(pool.reserved(), ORIGINAL);
        drop(checked);
        assert!(weak.upgrade().is_none());
        assert_eq!(pool.reserved(), 0);
    }
}
#[test]
fn list_v1_v2_complete_bridge_matches_raw_official_reader_without_reader_schema_reencoding() {
    for version in [FormatVersion::V1, FormatVersion::V2] {
        for null_first in [true, false] {
            let fixture = fixtures::list_fixture(version, null_first, Codec::Null);
            // Trusted bootstrap BEFORE Current/probe: V1 initializes the
            // official process-global canonical schema. That static state is
            // excluded from Query payment, never claimed refunded at pool zero.
            let oracle = ManifestList::parse_with_version(&fixture.bytes, version).unwrap();
            let (mut current, pool) = Current::new();
            whole_import_start();
            let checked = list(&fixture, version, &mut current).unwrap();
            whole_import_within_prepaid_fixture_scope();
            assert_eq!(checked.get(), &oracle);
            assert!(current.constructors.contains(&Constructor::Normalize));
            drop(current);
            drop(checked);
            assert_eq!(pool.reserved(), 0);
        }
    }
}
#[tokio::test]
async fn manifest_v1_v2_complete_bridge_keeps_actual_parent_occurrences_and_empty_partitions() {
    for version in [FormatVersion::V1, FormatVersion::V2] {
        for null_first in [true, false] {
            for empty in [false, true] {
                let (fixture, parent) = if empty {
                    fixtures::empty_partition_fixture(version, null_first, Codec::Null)
                } else {
                    fixtures::manifest_fixture(version, null_first, Codec::Null)
                };
                let raw = Manifest::parse_avro(&fixture.bytes).unwrap();
                let (mut current, pool) = Current::new();
                whole_import_start();
                let checked = entries(&fixture, &parent, &mut current).unwrap();
                whole_import_within_prepaid_fixture_scope();
                assert_eq!(checked.get().metadata(), raw.metadata());
                assert_eq!(checked.get().entries().len(), raw.entries().len());
                for (actual, original) in checked.get().entries().iter().zip(raw.entries()) {
                    assert_eq!(actual.data_file(), original.data_file());
                    assert_eq!(
                        actual.snapshot_id(),
                        original.snapshot_id().or(Some(parent.added_snapshot_id))
                    );
                }
                // Compare to the actual public raw ManifestReader, which applies
                // official inheritance, rather than copy those rules in a plugin.
                let fixture_table = crate::exact_snapshot_query::build_fixture().await;
                let inventory = crate::frozen_storage::FrozenInventory::new(
                    std::collections::BTreeMap::from([(
                        parent.manifest_path.clone(),
                        bytes::Bytes::copy_from_slice(&fixture.bytes),
                    )]),
                );
                let table = crate::exact_snapshot_query::cache_disabled_static_table(
                    fixture_table.metadata,
                    iceberg::TableIdent::from_strs(["proof", "manifest"]).unwrap(),
                    inventory.file_io(),
                );
                let oracle = table.manifest_reader().read(&parent).await.unwrap();
                assert_eq!(checked.get(), &oracle);
                drop(current);
                drop(checked);
                assert_eq!(pool.reserved(), 0);
            }
        }
    }
}
#[test]
fn exact_value_and_root_splits_refuse_one_less_before_their_real_constructors() {
    let fixture = fixtures::rich_fixture(true, Codec::Null);
    let (mut current, pool) = Current::new();
    let successful = decode(&fixture, &mut current).unwrap();
    let root = current.root_request.unwrap();
    let value = current.value_requests[0];
    drop(successful);
    drop(current);
    assert_eq!(pool.reserved(), 0);
    for (request, bytes, value_boundary) in [(root.0, root.1, false), (value.0, value.1.heap, true)]
    {
        assert!(bytes > 0);
        let (mut current, pool) = Current::new();
        current.limit = Some((request, bytes - 1));
        let failure = decode(&fixture, &mut current).unwrap_err();
        assert!(matches!(
            failure.complete().unwrap().cause(),
            CompleteCause::Resource(_)
        ));
        assert!(
            !current
                .constructors
                .iter()
                .any(|point| matches!(point, Constructor::ValueBatch(_)))
        );
        if !value_boundary {
            assert!(
                !current
                    .constructors
                    .iter()
                    .any(|point| matches!(point, Constructor::ValueRoot { .. }))
            );
        }
        let identity = current.identity.clone();
        let CompleteCause::Resource(original) = failure.complete().unwrap().cause() else {
            unreachable!()
        };
        assert!(Arc::ptr_eq(&identity, &original.identity));
        drop(current);
        assert_eq!(pool.reserved(), ORIGINAL);
        drop(failure);
        assert_eq!(pool.reserved(), 0);
    }
}
#[test]
fn failure_wrapper_layout_is_paid_before_capture_and_its_refusal_keeps_the_original_source_owner() {
    let fixture = fixtures::rich_fixture(true, Codec::Null);
    let (mut current, pool) = Current::new();
    let output = decode(&fixture, &mut current).unwrap();
    let wrapper = current.requests[0];
    assert_eq!(
        wrapper,
        Layout::new::<FailureContents<StopError, Lease>>().size()
    );
    drop(output);
    drop(current);
    assert_eq!(pool.reserved(), 0);
    let (mut current, pool) = Current::new();
    current.limit = Some((0, wrapper - 1));
    whole_import_start();
    let failure = decode(&fixture, &mut current).unwrap_err();
    let sample = WHOLE_IMPORT.with(|slot| slot.replace(Allocations::default()));
    assert!(matches!(&failure.inner, FailureKind::BeforeCapture { .. }));
    assert!(current.constructors.is_empty());
    assert!(failure.complete().is_none() && failure.semantic().is_none());
    let original = failure
        .source()
        .unwrap()
        .downcast_ref::<StopError>()
        .unwrap();
    assert!(Arc::ptr_eq(&original.identity, &current.identity));
    // Only the prepaid source body + its opaque owner and the trusted caller's
    // owned liveness callback were allocated by decode; no refused failure Box
    // or capture/schema/Value constructor runs.
    assert_eq!(sample.allocations, 3);
    assert_eq!(sample.reallocations, 0);
    let weak = Arc::downgrade(&current.ledger);
    drop(current);
    assert_eq!(pool.reserved(), ORIGINAL);
    assert!(weak.upgrade().is_some());
    drop(failure);
    assert!(weak.upgrade().is_none());
    assert_eq!(pool.reserved(), 0);
}

#[test]
fn reserve_armed_first_stop_drops_source_bytes_before_source_credit_and_keeps_the_paid_error_box() {
    let fixture = fixtures::rich_fixture(true, Codec::Null);
    let (mut current, pool) = Current::new();
    current.cancel_on_wrapper = true;
    let failure = decode(&fixture, &mut current).unwrap_err();
    assert!(matches!(&failure.inner, FailureKind::Captured { .. }));
    assert!(failure.complete().is_none());
    assert!(current.constructors.is_empty());
    assert_eq!(failure.partial_values().len(), 0);
    let Some(Semantic::Current(original)) = failure.semantic() else {
        panic!("original current cause")
    };
    assert!(Arc::ptr_eq(&original.identity, &current.identity));
    // Every source lease checks the body's strong count at its own Drop, not
    // merely eventual pool zero. The boxed error still owns its original split.
    let weak = Arc::downgrade(&current.ledger);
    drop(current);
    assert_eq!(pool.reserved(), ORIGINAL);
    assert!(weak.upgrade().is_some());
    drop(failure);
    assert!(weak.upgrade().is_none());
    assert_eq!(pool.reserved(), 0);
}

#[test]
fn official_prior_refusal_and_reserve_armed_current_stop_precede_writer_construction() {
    let fixture = fixtures::rich_fixture(true, Codec::Null);
    for cancellation in [false, true] {
        let (mut current, pool) = Current::new();
        current.refuse_official = !cancellation;
        current.cancel_on_official = cancellation;
        let failure = decode(&fixture, &mut current).unwrap_err();
        assert!(!current.constructors.contains(&Constructor::WriterSchema));
        let cause = failure.complete().unwrap().cause();
        assert!(matches!(
            cause,
            CompleteCause::Resource(_) | CompleteCause::Interrupted(_)
        ));
        drop(current);
        drop(failure);
        assert_eq!(pool.reserved(), 0);
    }
}
#[test]
fn current_stop_after_complete_keeps_original_typed_cause_and_provisional_values_until_error_drop()
{
    let fixture = fixtures::list_fixture(FormatVersion::V1, true, Codec::Null);
    // Bootstrap the canonical process-global V1 reader schema outside payment.
    ManifestList::parse_with_version(&fixture.bytes, FormatVersion::V1).unwrap();
    let (mut current, pool) = Current::new();
    current.cancel_on_normalize = true;
    let failure = list(&fixture, FormatVersion::V1, &mut current).unwrap_err();
    assert!(
        failure.complete().is_none(),
        "physical Complete succeeded before current stop"
    );
    assert_eq!(failure.partial_values().len(), 1);
    let Some(Semantic::Current(original)) = failure.semantic() else {
        panic!("original current cause must survive without a fake Complete failure")
    };
    assert!(Arc::ptr_eq(&original.identity, &current.identity));
    let weak = Arc::downgrade(&current.ledger);
    drop(current);
    assert_eq!(pool.reserved(), ORIGINAL);
    assert!(weak.upgrade().is_some());
    drop(failure);
    assert!(weak.upgrade().is_none());
    assert_eq!(pool.reserved(), 0);
}

#[test]
fn empty_root_records_keep_rows_and_zero_rows_do_not_fabricate_records() {
    for count in [0, 1, 65] {
        let writer = Schema::parse_str(r#"{"type":"record","name":"empty","fields":[]}"#).unwrap();
        let fixture = fixtures::body(writer, vec![Value::Record(vec![]); count], &[], Codec::Null);
        let (mut current, pool) = Current::new();
        let checked = decode(&fixture, &mut current).unwrap();
        assert_eq!(checked.get().len(), count);
        assert_eq!(checked.observation().rows, count as u64);
        assert!(
            checked
                .get()
                .iter()
                .all(|v| matches!(v,Value::Record(v) if v.is_empty()))
        );
        drop(current);
        drop(checked);
        assert_eq!(pool.reserved(), 0);
    }
}

fn rewrite(fixture: &fixtures::Fixture, values: Vec<Value>, codec: Codec) -> fixtures::Fixture {
    let reader = Reader::new(fixture.bytes.as_slice()).unwrap();
    let metadata = reader
        .user_metadata()
        .iter()
        .map(|(k, v)| (k.as_str(), v.clone()))
        .collect::<Vec<_>>();
    fixtures::body(fixture.writer.clone(), values, &metadata, codec)
}
fn raw_field_mut<'a>(value: &'a mut Value, name: &str) -> &'a mut Value {
    if let Value::Union(_, value) = value {
        return raw_field_mut(value, name);
    }
    let Value::Record(fields) = value else {
        panic!("trusted fixture record")
    };
    &mut fields.iter_mut().find(|(key, _)| key == name).unwrap().1
}
fn raw_items_mut(value: &mut Value) -> &mut Vec<Value> {
    if let Value::Union(_, value) = value {
        return raw_items_mut(value);
    }
    let Value::Array(values) = value else {
        panic!("trusted fixture array")
    };
    values
}
#[test]
fn raw_metrics_preserve_array_map_order_and_duplicate_or_negative_values_until_official_refusal() {
    let (fixture, parent) = fixtures::manifest_fixture(FormatVersion::V2, true, Codec::Null);
    for duplicate in [true, false] {
        let mut values = fixture.values.clone();
        let data = raw_field_mut(&mut values[0], "data_file");
        let counts = raw_items_mut(raw_field_mut(data, "value_counts"));
        assert!(counts.len() >= 2);
        if duplicate {
            let key = raw_field_mut(&mut counts[0], "key").clone();
            *raw_field_mut(&mut counts[1], "key") = key;
        } else {
            *raw_field_mut(&mut counts[0], "value") = Value::Long(-1);
        }
        let mutated = rewrite(&fixture, values, Codec::Null);
        // The legacy trusted raw reader still demonstrates the overwrite/drop
        // behavior. The bridge must preserve the raw observations for refusal.
        Manifest::parse_avro(&mutated.bytes).unwrap();
        let (mut current, pool) = Current::new();
        let decoded = decode(&mutated, &mut current).unwrap();
        same_value(&decoded.get()[0], &mutated.values[0]);
        drop(decoded);
        whole_import_start();
        let failure = entries(&mutated, &parent, &mut current).unwrap_err();
        whole_import_within_prepaid_fixture_scope();
        assert!(matches!(failure.semantic(), Some(Semantic::Iceberg(_))));
        assert!(current.constructors.contains(&Constructor::Normalize));
        drop(current);
        assert_eq!(pool.reserved(), ORIGINAL);
        assert!(
            failure
                .source()
                .unwrap()
                .downcast_ref::<Semantic<StopError>>()
                .is_some()
        );
        drop(failure);
        assert_eq!(pool.reserved(), 0);
    }
}
#[test]
fn an_invalid_late_datum_retains_provisional_values_and_errors_without_publishing_a_prefix() {
    let writer = Schema::parse_str(
        r#"{"type":"record","name":"late","fields":[{"name":"flag","type":"boolean"}]}"#,
    )
    .unwrap();
    let record = Value::Record(vec![("flag".to_owned(), Value::Boolean(true))]);
    let mut fixture = fixtures::body(writer, vec![record; 65], &[], Codec::Null);
    let inspection = prisena_ocf::inspect(
        &mut std::io::Cursor::new(&fixture.bytes),
        fixture.bytes.len() as u64,
        &prisena_ocf::OcfOpenBudget::default(),
        &mut || Ok(()),
    )
    .unwrap();
    assert_eq!(inspection.blocks.len(), 1);
    let position = inspection.blocks[0].payload_offset as usize + 64;
    assert_eq!(fixture.bytes[position], 1);
    fixture.bytes[position] = 2; // Same bounded framing/sync, invalid Boolean65.
    let (mut current, pool) = Current::new();
    let failure = decode(&fixture, &mut current).unwrap_err();
    assert_eq!(
        failure.partial_values().len(),
        64,
        "valid prior batch remains provisional failure-owned storage"
    );
    assert!(matches!(
        failure.complete().unwrap().cause(),
        CompleteCause::Invalid(_)
    ));
    let weak: Weak<Ledger> = Arc::downgrade(&current.ledger);
    drop(current);
    assert_eq!(pool.reserved(), ORIGINAL);
    assert!(weak.upgrade().unwrap().live.load(Ordering::SeqCst) > 0);
    drop(failure);
    assert!(weak.upgrade().is_none());
    assert_eq!(pool.reserved(), 0);
}
#[test]
fn incomplete_physical_eof_refuses_instead_of_certifying_declared_rows() {
    let mut fixture = fixtures::rich_fixture(true, Codec::Null);
    fixture.bytes.pop();
    let (mut current, pool) = Current::new();
    let failure = decode(&fixture, &mut current).unwrap_err();
    assert!(failure.complete().is_some());
    assert!(!current.constructors.contains(&Constructor::Normalize));
    drop(current);
    drop(failure);
    assert_eq!(pool.reserved(), 0);
}
#[test]
fn retained_official_entry_alias_requires_and_keeps_its_explicit_original_owner() {
    let (fixture, parent) = fixtures::manifest_fixture(FormatVersion::V2, true, Codec::Null);
    let (mut current, pool) = Current::new();
    let output = entries(&fixture, &parent, &mut current).unwrap();
    let wrapper_permit = current
        .lease(arc_layout::<Owned<Manifest, Lease>>())
        .unwrap();
    let output = Arc::new(output);
    struct EntryAlias {
        entry: iceberg::spec::ManifestEntryRef,
        owner: Arc<Owned<Manifest, Lease>>,
        _wrapper: Lease,
    }
    let alias = EntryAlias {
        entry: output.get().entries()[0].clone(),
        owner: output.clone(),
        _wrapper: wrapper_permit,
    };
    let weak = Arc::downgrade(&current.ledger);
    drop(output);
    drop(current);
    assert_eq!(pool.reserved(), ORIGINAL);
    assert_eq!(
        alias.entry.file_path(),
        alias.owner.get().entries()[0].file_path()
    );
    drop(alias);
    assert!(weak.upgrade().is_none());
    assert_eq!(pool.reserved(), 0);
    // No claim is made that a bare entry Arc alone carries the above owner.
}
#[test]
fn header_embedded_domain_json_is_preflighted_before_official_metadata_constructor() {
    let (fixture, parent) = fixtures::manifest_fixture(FormatVersion::V2, true, Codec::Null);
    let reader = Reader::new(fixture.bytes.as_slice()).unwrap();
    let mut metadata = reader
        .user_metadata()
        .iter()
        .map(|(k, v)| (k.as_str(), v.clone()))
        .collect::<Vec<_>>();
    metadata.iter_mut().find(|(k, _)| *k == "schema").unwrap().1 =
        b"{\"type\":\"struct\",\"type\":\"struct\",\"fields\":[]}".to_vec();
    let mutated = fixtures::body(
        fixture.writer.clone(),
        fixture.values.clone(),
        &metadata,
        Codec::Null,
    );
    let (mut current, pool) = Current::new();
    let failure = entries(&mutated, &parent, &mut current).unwrap_err();
    assert!(matches!(
        failure.semantic(),
        Some(Semantic::Json(prisena_json::JsonError::Syntax {
            kind: prisena_json::JsonSyntax::DuplicateKey,
            ..
        }))
    ));
    assert!(
        !current
            .constructors
            .contains(&Constructor::ManifestMetadata)
    );
    drop(current);
    drop(failure);
    assert_eq!(pool.reserved(), 0);
}
#[test]
fn compiling_a_codec_or_logical_type_does_not_admit_it_for_this_source_profile() {
    let fixture = fixtures::rich_fixture(true, Codec::Deflate(Default::default()));
    let (mut current, pool) = Current::new();
    let failure = decode(&fixture, &mut current).unwrap_err();
    assert!(matches!(
        failure.complete().unwrap().cause(),
        CompleteCause::Unsupported(_)
    ));
    assert!(!current.constructors.contains(&Constructor::WriterSchema));
    drop(current);
    drop(failure);
    assert_eq!(pool.reserved(), 0);
    for schema in [
        r#"{"type":"record","name":"n","fields":[{"name":"v","type":{"type":"map","values":"long"}}]}"#,
        r#"{"type":"record","name":"n","fields":[{"name":"v","type":{"type":"bytes","logicalType":"decimal","precision":8,"scale":2}}]}"#,
        r#"{"type":"record","name":"n","fields":[{"name":"v","type":{"type":"string","logicalType":"uuid"}}]}"#,
        r#"{"type":"record","name":"n","fields":[{"name":"v","type":["null","long","string"]}]}"#,
    ] {
        // Zero rows still must pass the source/representation profile; no Datum
        // encoder tricks are needed to create a well-framed original Header.
        let fixture = fixtures::body(Schema::parse_str(schema).unwrap(), vec![], &[], Codec::Null);
        let (mut current, pool) = Current::new();
        let failure = decode(&fixture, &mut current).unwrap_err();
        assert!(failure.complete().is_some());
        assert!(
            !current
                .constructors
                .iter()
                .any(|c| matches!(c, Constructor::ValueBatch(_)))
        );
        drop(current);
        drop(failure);
        assert_eq!(pool.reserved(), 0);
    }
}
#[cfg(feature = "native-deflate")]
#[test]
fn supported_native_deflate_reuses_the_same_bridge_and_keeps_original_values() {
    for null_first in [true, false] {
        let fixture = fixtures::rich_fixture(null_first, Codec::Deflate(Default::default()));
        let raw = Reader::new(fixture.bytes.as_slice())
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(raw.len(), 3);
        assert_eq!(fixture.values.len(), 3);
        let (mut current, pool) = Current::new();
        let (source, owner) = source(&current, &fixture.bytes);
        let alive = current.alive();
        let checked = decoded_values(
            source,
            owner,
            CompleteCodec::NativeZlibRsDeflateV1,
            &mut current,
            alive,
        )
        .unwrap();
        assert_eq!(checked.get().len(), 3);
        for (left, right) in checked.get().iter().zip(&raw) {
            same_value(left, right);
        }
        for (left, right) in raw.iter().zip(&fixture.values) {
            same_value(left, right);
        }
        assert_eq!(checked.observation().rows, 3);
        drop(current);
        drop(checked);
        assert_eq!(pool.reserved(), 0);
    }
}

mod matrix;

#[test]
fn constructor_layout_reflection_allocates_nothing_and_initializes_no_lazy() {
    allocation_start();
    let first = iceberg::spec::checked_records::requested_layouts::constructor_layouts();
    let second = iceberg::spec::checked_records::requested_layouts::constructor_layouts();
    let observed = allocation_stop().expect("armed current-thread observation");
    assert_eq!(observed.requested, 0);
    assert_eq!(observed.allocations, 0);
    assert_eq!(observed.reallocations, 0);
    assert_eq!(first, second);
    assert!(first.schema.iter().any(|v| v.name == "StructAccessor"));
    assert!(first.manifest_dtos.iter().any(|v| v.name == "BytesEntry"));
    assert!(
        first
            .raw_literal
            .iter()
            .any(|v| v.name == "RawRequiredEntry")
    );
}

#[test]
fn resident_capacity_reflection_refuses_cold_and_alias_objects_without_allocating() {
    use iceberg::spec::checked_records::retained_storage as storage;
    use iceberg::spec::{NestedField, PrimitiveType, Schema as IcebergSchema, StructType, Type};
    fn warm(value: &StructType) {
        let _ = value.field_by_id(i32::MIN);
        let _ = value.field_by_name("");
        fn kind(value: &Type) {
            match value {
                Type::Struct(value) => warm(value),
                Type::List(value) => kind(&value.element_field.field_type),
                Type::Map(value) => {
                    kind(&value.key_field.field_type);
                    kind(&value.value_field.field_type);
                }
                Type::Primitive(_) | Type::Variant(_) => {}
            }
        }
        for field in value.fields() {
            kind(&field.field_type);
        }
    }
    let schema: IcebergSchema = serde_json::from_str(
        r#"{"type":"struct","schema-id":0,"fields":[
        {"id":1,"name":"id","required":true,"type":"long"},
        {"id":2,"name":"nested","required":false,"type":{"type":"struct","fields":[
            {"id":3,"name":"label","required":false,"type":"string"}
        ]}}
    ]}"#,
    )
    .unwrap();
    allocation_start();
    let cold = storage::schema(&schema);
    let observed = allocation_stop().unwrap();
    assert_eq!(cold, Err(storage::Refusal::CacheNotWarm));
    assert_eq!(observed.requested, 0);
    assert_eq!(observed.allocations, 0);
    assert_eq!(observed.reallocations, 0);
    let (current, pool) = Current::new();
    // Same original finite trusted-fixture payment, not a production quote.
    let payment = current.lease(OFFICIAL).unwrap();
    warm(schema.as_struct());
    allocation_start();
    let first = storage::schema(&schema);
    let second = storage::schema(&schema);
    let observed = allocation_stop().unwrap();
    assert_eq!(first, second);
    assert!(first.unwrap() > std::mem::size_of::<IcebergSchema>());
    assert_eq!(observed.requested, 0);
    assert_eq!(observed.allocations, 0);
    assert_eq!(observed.reallocations, 0);
    let aliases = IcebergSchema::builder()
        .with_fields([Arc::new(NestedField::optional(
            1,
            "id",
            Type::Primitive(PrimitiveType::Long),
        ))])
        .with_alias([("alias".to_owned(), 1)].into_iter().collect())
        .build()
        .unwrap();
    allocation_start();
    let refused = storage::schema(&aliases);
    let observed = allocation_stop().unwrap();
    assert_eq!(refused, Err(storage::Refusal::AliasMap));
    assert_eq!(observed.requested, 0);
    assert_eq!(observed.allocations, 0);
    assert_eq!(observed.reallocations, 0);
    drop(aliases);
    drop(schema);
    drop(payment);
    drop(current);
    assert_eq!(pool.reserved(), 0);
}
