//! Fixture payer tests only: no original production account/source qualification.
use bytes::native_funding::{
    AllocationOwner, AllocationScope, Charge, Error, RequestedLayout, Role, ScopeRef,
};
use bytes::{BufMut, Bytes, BytesMut};
use http::{HeaderMap, HeaderName, HeaderValue};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

struct Observed;
#[global_allocator]
static ALLOCATOR: Observed = Observed;
static TEST_SERIAL: Mutex<()> = Mutex::new(());
static PHASE: AtomicUsize = AtomicUsize::new(0);
static PHASES: [AtomicUsize; 2048] = [const { AtomicUsize::new(0) }; 2048];
const NATIVE: usize = 1;
const FIXTURE_RESERVE: usize = 2;
const FIXTURE_REQUESTS_LOCK: usize = 3;
const FIXTURE_EXPECTED_LOCK: usize = 4;
const PAYER_CONTROLLER: usize = 5;
struct PhaseGuard(usize);
impl PhaseGuard {
    fn enter(phase: usize) -> Self {
        Self(PHASE.swap(phase, Ordering::SeqCst))
    }
}
impl Drop for PhaseGuard {
    fn drop(&mut self) {
        PHASE.store(self.0, Ordering::SeqCst);
    }
}
static TRACK: AtomicBool = AtomicBool::new(false);
static USED: AtomicUsize = AtomicUsize::new(0);
static POINTERS: [AtomicUsize; 2048] = [const { AtomicUsize::new(0) }; 2048];
static SIZES: [AtomicUsize; 2048] = [const { AtomicUsize::new(0) }; 2048];
static ALIGNS: [AtomicUsize; 2048] = [const { AtomicUsize::new(0) }; 2048];
static FREED: [AtomicBool; 2048] = [const { AtomicBool::new(false) }; 2048];

/// One exact allocator generation, never an arbitrary historical equal address.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Allocation {
    generation: usize,
    pointer: usize,
}
fn record_allocation(p: *mut u8, layout: Layout) -> Allocation {
    let i = USED.fetch_add(1, Ordering::SeqCst);
    assert!(i < POINTERS.len());
    POINTERS[i].store(p as usize, Ordering::SeqCst);
    PHASES[i].store(PHASE.load(Ordering::SeqCst), Ordering::SeqCst);
    SIZES[i].store(layout.size(), Ordering::SeqCst);
    ALIGNS[i].store(layout.align(), Ordering::SeqCst);
    FREED[i].store(false, Ordering::SeqCst);
    Allocation {
        generation: i,
        pointer: p as usize,
    }
}
fn allocation(i: usize) -> Allocation {
    Allocation {
        generation: i,
        pointer: POINTERS[i].load(Ordering::SeqCst),
    }
}
fn latest_generation(p: usize) -> Option<Allocation> {
    (0..USED.load(Ordering::SeqCst).min(POINTERS.len()))
        .rev()
        .find(|&i| POINTERS[i].load(Ordering::SeqCst) == p)
        .map(allocation)
}
fn released(a: Allocation) -> bool {
    assert_eq!(POINTERS[a.generation].load(Ordering::SeqCst), a.pointer);
    FREED[a.generation].load(Ordering::SeqCst)
}
fn assert_layout(a: Allocation, layout: Layout) {
    assert_eq!(SIZES[a.generation].load(Ordering::SeqCst), layout.size());
    assert_eq!(ALIGNS[a.generation].load(Ordering::SeqCst), layout.align());
}
unsafe impl GlobalAlloc for Observed {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if TRACK.load(Ordering::SeqCst) && !p.is_null() {
            record_allocation(p, layout);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { deallocate_observed(p, layout, || {}) };
    }
}
fn mark_deallocation_completed(captured: Option<Allocation>) {
    if let Some(a) = captured {
        assert_eq!(POINTERS[a.generation].load(Ordering::SeqCst), a.pointer);
        FREED[a.generation].store(true, Ordering::SeqCst);
    }
}
// Shared by the actual GlobalAlloc path and the deterministic interleave replay.
// Capture this exact still-live generation BEFORE System can recycle its address.
// Only after real System.dealloc returns may that captured token be marked free.
// The callback is a no-op for every real native gate; only the isolated recorder
// regression inserts a synthetic concurrent allocation record at this boundary.
unsafe fn deallocate_observed(p: *mut u8, layout: Layout, after_free: impl FnOnce()) {
    let captured = latest_generation(p as usize);
    unsafe { System.dealloc(p, layout) };
    after_free();
    mark_deallocation_completed(captured);
}
struct CaptureGuard;
impl Drop for CaptureGuard {
    fn drop(&mut self) {
        TRACK.store(false, Ordering::SeqCst);
    }
}
fn capture<T>(f: impl FnOnce() -> T) -> (T, std::ops::Range<usize>) {
    let start = USED.load(Ordering::SeqCst);
    TRACK.store(true, Ordering::SeqCst);
    let guard = CaptureGuard;
    let phase = PhaseGuard::enter(NATIVE);
    let result = f();
    drop(phase);
    drop(guard);
    (result, start..USED.load(Ordering::SeqCst))
}
#[test]
fn address_reuse_oracle_regression() {
    let _serial = TEST_SERIAL.lock().unwrap();
    // Deterministically replay a stale completed generation at the address of
    // an actual CURRENT System allocation. This avoids relying on malloc's
    // nondeterministic address reuse. Only the history checkpoint is synthetic;
    // the current Box is genuinely live and its release uses System.dealloc.
    let current_box = Box::new(1234u64);
    let p = (&*current_box as *const u64).cast_mut().cast::<u8>();
    let stale = record_allocation(p, Layout::new::<u64>());
    FREED[stale.generation].store(true, Ordering::SeqCst);
    let current = record_allocation(p, Layout::new::<u64>());
    assert!(released(stale));
    assert_eq!(latest_generation(p as usize), Some(current));
    assert!(
        !released(current),
        "a historical same-address free hid a live generation"
    );
    drop(current_box);
    assert!(
        released(current),
        "current generation did not observe real System deallocation"
    );
}
#[test]
fn deallocation_interleave_marks_only_the_captured_generation() {
    let _serial = TEST_SERIAL.lock().unwrap();
    // This old allocation and its System.dealloc are real. The new-generation
    // checkpoint alone is synthetic, modelling another thread recording an
    // allocation at the recycled address between System.free and observation.
    // Native physical gates never install this callback or synthetic record.
    let old_box = Box::new(9876u64);
    let p = Box::into_raw(old_box).cast::<u8>();
    let old = record_allocation(p, Layout::new::<u64>());
    let mut replacement = None;
    unsafe {
        deallocate_observed(p, Layout::new::<u64>(), || {
            assert!(
                !released(old),
                "the pending old generation was marked before observation"
            );
            let new = record_allocation(p, Layout::new::<u64>());
            assert!(!released(new));
            replacement = Some(new);
        });
    }
    let replacement = replacement.unwrap();
    assert_eq!(latest_generation(p as usize), Some(replacement));
    assert!(
        released(old),
        "the exact deallocated generation was not observed"
    );
    assert!(
        !released(replacement),
        "a concurrent new live generation was falsely marked freed"
    );
}

struct State {
    deny: AtomicBool,
    panic_reserve: AtomicBool,
    live: AtomicUsize,
    peak: AtomicUsize,
    calls: AtomicUsize,
    requests: Mutex<Vec<Vec<RequestedLayout>>>,
    expected: Mutex<Vec<Vec<Allocation>>>,
    poison: AtomicBool,
}
impl State {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            deny: AtomicBool::new(false),
            panic_reserve: AtomicBool::new(false),
            live: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
            requests: Mutex::new(Vec::with_capacity(32)),
            expected: Mutex::new(Vec::with_capacity(32)),
            poison: AtomicBool::new(false),
        })
    }
    fn scope(self: &Arc<Self>) -> ScopeRef {
        // Fixture-only seam, deliberately not a production/account constructor.
        unsafe { ScopeRef::from_prepaid_scope(self.clone()) }
    }
}
struct Payment {
    state: Arc<State>,
    amount: usize,
    id: usize,
    controller: Option<Allocation>,
}
#[expect(
    clippy::boxed_local,
    reason = "the real charge Box shell must be freed before the physical refund oracle runs"
)]
#[inline(never)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
unsafe impl AllocationOwner for Payment {
    fn destroy(self: Box<Self>) {
        let payment = unbox(self);
        if payment.state.poison.load(Ordering::SeqCst) {
            // Unknown/poison conservatively keeps original debt and owner.
            std::mem::forget(payment);
            return;
        }
        let controller = payment
            .controller
            .expect("published charge has no actual controller generation");
        assert!(
            released(controller),
            "charge controller generation was not physically freed"
        );
        // An original payment owns only its own native allocation generations.
        // Another original's later invoice or a later grown backing is excluded.
        for &a in &payment.state.expected.lock().unwrap()[payment.id] {
            assert!(
                released(a),
                "this charge's backing or Shared/invoice generation still live at refund"
            );
        }
        payment
            .state
            .live
            .fetch_sub(payment.amount, Ordering::SeqCst);
    }
}
unsafe impl AllocationScope for State {
    fn reserve_request(
        self: Arc<Self>,
        request: bytes::native_funding::AllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        assert_eq!(request.ipc, bytes::native_funding::IpcCharge::Control);
        request.total_ipc_bytes()?;
        self.reserve(request.actual)
    }
    fn reserve(&self, actual: &[RequestedLayout]) -> Result<Charge, Error> {
        let _fixture_reserve = PhaseGuard::enter(FIXTURE_RESERVE);
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.panic_reserve.load(Ordering::SeqCst) {
            panic!("fixture payer panicked before allocation");
        }
        if self.deny.load(Ordering::SeqCst) {
            return Err(Error::Refused);
        }
        let roles: Vec<_> = actual.iter().map(|request| request.role).collect();
        assert!(
            roles == [Role::Backing, Role::Shared, Role::Invoice]
                || roles == [Role::Backing, Role::Backing, Role::Backing, Role::Invoice],
            "only actual selected bytes or HTTP source allocation families"
        );
        {
            let mut requests = {
                let _lock = PhaseGuard::enter(FIXTURE_REQUESTS_LOCK);
                self.requests.lock().map_err(|_| Error::Refused)?
            };
            // Capacity was allocated by State::new before capture. Any surprise
            // growth is FIXTURE_RESERVE and rejected by native capture binding.
            requests.push(actual.to_vec());
        }
        // The test constructs Arc<State> before these checks. Fixture-only raw
        // self retention recreates that existing Arc, never production authority.
        unsafe {
            Arc::increment_strong_count(self as *const Self);
        }
        let state = unsafe { Arc::from_raw(self as *const Self) };
        let amount =
            actual.iter().map(|p| p.layout.size()).sum::<usize>() + std::mem::size_of::<Payment>();
        let live = self.live.fetch_add(amount, Ordering::SeqCst) + amount;
        self.peak.fetch_max(live, Ordering::SeqCst);
        let id = {
            let mut expected = {
                let _lock = PhaseGuard::enter(FIXTURE_EXPECTED_LOCK);
                self.expected.lock().map_err(|_| Error::Refused)?
            };
            let id = expected.len();
            expected.push(Vec::new());
            id
        };
        let _controller = PhaseGuard::enter(PAYER_CONTROLLER);
        let before = USED.load(Ordering::SeqCst);
        let mut owner = Box::new(Payment {
            state,
            amount,
            id,
            controller: None,
        });
        let pointer = (&*owner as *const Payment) as usize;
        owner.controller = if TRACK.load(Ordering::SeqCst) {
            let actual = latest_generation(pointer).filter(|a| a.generation >= before);
            assert!(
                actual.is_some(),
                "captured charge controller lacks an actual allocation generation"
            );
            actual
        } else {
            // This Box is a genuine just-completed System allocation even when
            // its enclosing logical test does not capture native buffer layouts.
            Some(record_allocation(
                pointer as *mut u8,
                Layout::new::<Payment>(),
            ))
        };
        Ok(unsafe { Charge::from_prepaid_owner(owner) })
    }
}

fn bind_one(state: &State, allocations: std::ops::Range<usize>) {
    let mut native = Vec::new();
    let mut controls = 0;
    for index in allocations {
        match PHASES[index].load(Ordering::SeqCst) {
            NATIVE => native.push(allocation(index)),
            PAYER_CONTROLLER => {
                assert_layout(allocation(index), Layout::new::<Payment>());
                controls += 1;
            }
            // Deliberately fixture-only record/Mutex storage, never a native
            // allocation exemption or native original backing allowance.
            FIXTURE_RESERVE | FIXTURE_REQUESTS_LOCK | FIXTURE_EXPECTED_LOCK => {}
            phase => panic!("unclassified fixture allocation phase {phase}"),
        }
    }
    assert_eq!(controls, 1);
    let request = state.requests.lock().unwrap().last().unwrap().clone();
    let mut layouts: Vec<_> = request
        .into_iter()
        .filter(|r| r.layout.size() != 0)
        .collect();
    assert_eq!(
        native.len(),
        layouts.len(),
        "unpaid or hidden source allocation"
    );
    for &actual in &native {
        let found = layouts
            .iter()
            .position(|request| {
                SIZES[actual.generation].load(Ordering::SeqCst) == request.layout.size()
                    && ALIGNS[actual.generation].load(Ordering::SeqCst) == request.layout.align()
            })
            .expect("actual System allocation has no exact prior source request");
        layouts.swap_remove(found);
    }
    *state.expected.lock().unwrap().last_mut().unwrap() = native;
}

#[test]
fn native_map_values_clone_and_into_iter_retain_actual_generations_until_system_free() {
    let _serial = TEST_SERIAL.lock().unwrap();
    let state = State::new();
    let scope = state.scope();
    let (mut map, allocations) =
        capture(|| HeaderMap::try_with_native_capacity(1, 0, &scope).unwrap());
    bind_one(&state, allocations);
    let (name, allocations) =
        capture(|| HeaderName::try_from_native_bytes(b"X-Native-Test", &scope).unwrap());
    bind_one(&state, allocations);
    assert_eq!(name.as_str(), "x-native-test");
    let (value, allocations) =
        capture(|| HeaderValue::try_from_native_bytes(b"retained", &scope).unwrap());
    bind_one(&state, allocations);
    let alias = value.clone();
    map.try_insert_native(name, value, &scope).unwrap();
    let (copy, allocations) = capture(|| map.try_clone_native(&scope).unwrap());
    bind_one(&state, allocations);
    let old_live = state.live.load(Ordering::SeqCst);
    let mut entries = map.into_iter();
    let (_, value) = entries.next().unwrap();
    drop(value);
    assert_eq!(state.live.load(Ordering::SeqCst), old_live);
    drop(entries);
    assert!(state.live.load(Ordering::SeqCst) < old_live);
    drop(copy);
    assert!(
        state.live.load(Ordering::SeqCst) > 0,
        "escaped real value alias returned its debt"
    );
    assert_eq!(alias, "retained");
    drop(alias);
    assert_eq!(state.live.load(Ordering::SeqCst), 0);
}

#[test]
fn native_growth_pays_full_new_private_arrays_while_real_old_arrays_remain_live() {
    let _serial = TEST_SERIAL.lock().unwrap();
    let state = State::new();
    let scope = state.scope();
    let (mut map, allocations) =
        capture(|| HeaderMap::try_with_native_capacity(1, 0, &scope).unwrap());
    bind_one(&state, allocations);
    let before = state.live.load(Ordering::SeqCst);
    let (_, allocations) = capture(|| map.try_reserve_native(128, 64, &scope).unwrap());
    bind_one(&state, allocations);
    assert!(state.peak.load(Ordering::SeqCst) > state.live.load(Ordering::SeqCst));
    assert!(state.live.load(Ordering::SeqCst) > before);
    assert!(map.capacity() >= 128);
    let (value, allocations) =
        capture(|| HeaderValue::try_from_native_bytes(b"one", &scope).unwrap());
    bind_one(&state, allocations);
    map.try_append_native(http::header::CONTENT_TYPE, value, &scope)
        .unwrap();
    let (value, allocations) =
        capture(|| HeaderValue::try_from_native_bytes(b"two", &scope).unwrap());
    bind_one(&state, allocations);
    map.try_append_native(http::header::CONTENT_TYPE, value, &scope)
        .unwrap();
    assert_eq!(map.get_all(http::header::CONTENT_TYPE).iter().count(), 2);
    drop(map);
    assert_eq!(state.live.load(Ordering::SeqCst), 0);
}

#[test]
fn payment_refusal_foreign_scope_and_unfunded_value_refuse_before_native_constructor() {
    let _serial = TEST_SERIAL.lock().unwrap();
    let state = State::new();
    let scope = state.scope();
    state.deny.store(true, Ordering::SeqCst);
    let (refused, allocations) = capture(|| HeaderMap::try_with_native_capacity(32, 8, &scope));
    assert!(refused.is_err());
    assert!(
        allocations
            .into_iter()
            .all(|index| PHASES[index].load(Ordering::SeqCst) != NATIVE)
    );
    assert_eq!(state.live.load(Ordering::SeqCst), 0);
    state.deny.store(false, Ordering::SeqCst);
    let (mut map, allocations) =
        capture(|| HeaderMap::try_with_native_capacity(1, 0, &scope).unwrap());
    bind_one(&state, allocations);
    let other = State::new();
    let foreign = other.scope();
    assert!(map.try_reserve_native(1, 1, &foreign).is_err());
    assert_eq!(other.calls.load(Ordering::SeqCst), 0);
    let ordinary = HeaderValue::from_bytes(b"unfunded").unwrap();
    let before = state.calls.load(Ordering::SeqCst);
    assert!(
        map.try_insert_native(http::header::CONTENT_TYPE, ordinary, &scope)
            .is_err()
    );
    assert_eq!(state.calls.load(Ordering::SeqCst), before);
    let static_value = HeaderValue::from_static("static");
    map.try_insert_native(http::header::CONTENT_TYPE, static_value, &scope)
        .unwrap();
    assert_eq!(map[http::header::CONTENT_TYPE], "static");
    drop(map);
    assert_eq!(state.live.load(Ordering::SeqCst), 0);
}

#[test]
fn source_none_keeps_upstream_map_value_and_ordinary_bytes_semantics() {
    let _serial = TEST_SERIAL.lock().unwrap();
    let mut map = HeaderMap::with_capacity(0);
    for _ in 0..128 {
        map.append("x-ordinary", HeaderValue::from_static("value"));
    }
    let copy = map.clone();
    assert_eq!(copy.get_all("x-ordinary").iter().count(), 128);
    let mut ordinary = BytesMut::with_capacity(0);
    ordinary.put_slice(b"ordinary byte growth");
    let value = HeaderValue::from_maybe_shared(ordinary.freeze()).unwrap();
    assert_eq!(value, "ordinary byte growth");
    let value = HeaderValue::from_maybe_shared(Bytes::from_static(b"static view")).unwrap();
    assert_eq!(value, "static view");
}

#[test]
fn malformed_native_input_returns_copy_error_without_a_panic_or_owned_error() {
    let _serial = TEST_SERIAL.lock().unwrap();
    let state = State::new();
    let scope = state.scope();
    assert!(HeaderValue::try_from_native_bytes(b"bad\n", &scope).is_err());
    assert!(HeaderName::try_from_native_bytes(b"", &scope).is_err());
    assert_eq!(state.calls.load(Ordering::SeqCst), 0);
    assert_eq!(state.live.load(Ordering::SeqCst), 0);
}
