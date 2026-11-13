//! Fixture payer tests only: no original production account/source qualification.
use bytes::native_funding::{
    AllocationOwner, AllocationScope, Charge, Error, RequestedLayout, Role, ScopeRef,
};
use bytes::{BufMut, Bytes, BytesMut};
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
static PHASES: [AtomicUsize; 256] = [const { AtomicUsize::new(0) }; 256];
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
static POINTERS: [AtomicUsize; 256] = [const { AtomicUsize::new(0) }; 256];
static SIZES: [AtomicUsize; 256] = [const { AtomicUsize::new(0) }; 256];
static ALIGNS: [AtomicUsize; 256] = [const { AtomicUsize::new(0) }; 256];
static FREED: [AtomicBool; 256] = [const { AtomicBool::new(false) }; 256];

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
    requests: Mutex<Vec<[RequestedLayout; 3]>>,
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
    fn reserve(&self, actual: &[RequestedLayout]) -> Result<Charge, Error> {
        let _fixture_reserve = PhaseGuard::enter(FIXTURE_RESERVE);
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.panic_reserve.load(Ordering::SeqCst) {
            panic!("fixture payer panicked before allocation");
        }
        if self.deny.load(Ordering::SeqCst) {
            return Err(Error::Refused);
        }
        assert_eq!(actual.len(), 3);
        assert_eq!(
            [actual[0].role, actual[1].role, actual[2].role],
            [Role::Backing, Role::Shared, Role::Invoice]
        );
        {
            let mut requests = {
                let _lock = PhaseGuard::enter(FIXTURE_REQUESTS_LOCK);
                self.requests.lock().map_err(|_| Error::Refused)?
            };
            // Capacity was allocated by State::new before capture. Any surprise
            // growth is FIXTURE_RESERVE and rejected by native capture binding.
            requests.push(actual.try_into().unwrap());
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
#[cfg(target_os = "macos")]
fn assert_fixture_mutex_layout(a: Allocation) {
    assert_layout(a, Layout::from_size_align(64, 8).unwrap());
}
#[cfg(not(target_os = "macos"))]
fn assert_fixture_mutex_layout(_a: Allocation) {
    panic!("unexpected fixture mutex allocation on the selected futex target");
}

/// Bind actual allocator generations by the real constructor/callback phase.
/// Fixture lock controls are observed separately and never become native fees.
fn native_generations(allocations: std::ops::Range<usize>, native_count: usize) -> Vec<Allocation> {
    let mut native = Vec::new();
    let mut controllers = 0usize;
    let mut requests_locks = 0usize;
    let mut expected_locks = 0usize;
    for i in allocations {
        let a = allocation(i);
        match PHASES[i].load(Ordering::SeqCst) {
            NATIVE => native.push(a),
            PAYER_CONTROLLER => {
                assert_layout(a, Layout::new::<Payment>());
                controllers += 1;
            }
            phase @ (FIXTURE_REQUESTS_LOCK | FIXTURE_EXPECTED_LOCK) => {
                // Selected Rust 1.98.1 Darwin lazy native Mutex: one separately
                // allocated 64-byte/alignment-8 control on its first actual lock.
                // Linux's selected futex Mutex must allocate no such control.
                assert_fixture_mutex_layout(a);
                assert!(
                    !released(a),
                    "fixture lock controller unexpectedly retired during its scope"
                );
                if phase == FIXTURE_REQUESTS_LOCK {
                    requests_locks += 1;
                } else {
                    expected_locks += 1;
                }
                eprintln!(
                    "fixture-only {} lazy Mutex: generation={} size={} align={} (not native paid backing)",
                    if phase == FIXTURE_REQUESTS_LOCK {
                        "requests"
                    } else {
                        "expected"
                    },
                    i,
                    SIZES[i].load(Ordering::SeqCst),
                    ALIGNS[i].load(Ordering::SeqCst)
                );
            }
            phase => panic!(
                "unexpected allocation in fixture/native phase {phase}: generation={i}, size={}, align={}",
                SIZES[i].load(Ordering::SeqCst),
                ALIGNS[i].load(Ordering::SeqCst)
            ),
        }
    }
    assert!(requests_locks <= 1);
    assert!(expected_locks <= 1);
    assert_eq!(
        controllers, 1,
        "one actual concrete payer controller per charge"
    );
    assert_eq!(
        native.len(),
        native_count,
        "exact library native allocation count"
    );
    native
}
fn tracked_native(state: &State, allocations: std::ops::Range<usize>) -> [Allocation; 3] {
    let native = native_generations(allocations, 3);
    // Exact library constructor order, after the completed original payment.
    let invoice = native[0];
    let shared = native[1];
    let backing = native[2];
    let request = *state.requests.lock().unwrap().last().unwrap();
    assert_layout(backing, request[0].layout);
    assert_layout(shared, request[1].layout);
    assert_layout(invoice, request[2].layout);
    let owned = [backing, shared, invoice];
    *state.expected.lock().unwrap().last_mut().unwrap() = owned.to_vec();
    owned
}
fn multi_original_physical_oracle() {
    let first = State::new();
    let first_scope = first.scope();
    let second = State::new();
    let second_scope = second.scope();
    let (mut value, first_allocations) =
        capture(|| BytesMut::try_with_native_capacity(97, &first_scope).unwrap());
    let first_owned = tracked_native(&first, first_allocations);
    value
        .try_extend_from_slice_native(b"several aliases", &first_scope)
        .unwrap();
    let (_, second_allocations) = capture(|| value.try_attach_native_scope(&second_scope).unwrap());
    let second_native = native_generations(second_allocations, 1);
    let second_invoice = second_native[0];
    assert_layout(second_invoice, second.requests.lock().unwrap()[0][2].layout);
    // B's invoice shares the real full Backing/Shared, but NOT A's Invoice.
    *second.expected.lock().unwrap().last_mut().unwrap() =
        vec![first_owned[0], first_owned[1], second_invoice];
    assert_eq!(second.requests.lock().unwrap()[0][0].layout.size(), 97);
    let first_alias = value.split_to(3).freeze();
    let last_alias = value.freeze();
    let another = last_alias.clone();
    drop(first_alias);
    drop(last_alias);
    assert!(first_owned.iter().all(|a| !released(*a)));
    assert!(!released(second_invoice));
    drop(another);
    assert!(first_owned.iter().all(|a| released(*a)));
    assert!(released(second_invoice));
    assert_eq!(first.live.load(Ordering::SeqCst), 0);
    assert_eq!(second.live.load(Ordering::SeqCst), 0);
}
fn grown_alias_physical_oracle() {
    let state = State::new();
    let scope = state.scope();
    let (mut value, old_allocations) =
        capture(|| BytesMut::try_with_native_capacity(8, &scope).unwrap());
    let old_owned = tracked_native(&state, old_allocations);
    value
        .try_extend_from_slice_native(b"12345678", &scope)
        .unwrap();
    let old_alias = value.split_off(4).freeze();
    let old_live = state.live.load(Ordering::SeqCst);
    state.peak.store(old_live, Ordering::SeqCst);
    let (_, new_allocations) = capture(|| value.try_reserve_native(9, &scope).unwrap());
    let new_owned = tracked_native(&state, new_allocations);
    assert_eq!(value.capacity(), 13);
    assert_eq!(&value[..], b"1234");
    assert!(old_owned.iter().all(|a| !released(*a)));
    assert!(new_owned.iter().all(|a| !released(*a)));
    let both_live = state.live.load(Ordering::SeqCst);
    assert!(both_live > old_live);
    assert!(state.peak.load(Ordering::SeqCst) >= both_live);
    drop(old_alias);
    // A's old exact generations retire while the new actual backing/controllers
    // remain alive. Its invoice must not wait for the later allocation.
    assert!(old_owned.iter().all(|a| released(*a)));
    assert!(new_owned.iter().all(|a| !released(*a)));
    assert!(state.live.load(Ordering::SeqCst) > 0);
    let frozen = value.freeze();
    let last_alias = frozen.clone();
    drop(frozen);
    assert!(new_owned.iter().all(|a| !released(*a)));
    drop(last_alias);
    assert!(new_owned.iter().all(|a| released(*a)));
    assert_eq!(state.live.load(Ordering::SeqCst), 0);
}
#[test]
fn checked_real_source_ownership_and_refusal() {
    let _serial = TEST_SERIAL.lock().unwrap();
    assert_eq!(
        std::mem::size_of::<Bytes>(),
        4 * std::mem::size_of::<usize>()
    );
    assert_eq!(
        std::mem::size_of::<BytesMut>(),
        4 * std::mem::size_of::<usize>()
    );
    let state = State::new();
    let scope = state.scope();
    let same_scope = scope.clone();
    let distinct_state_with_equal_values = State::new();
    let distinct_scope = distinct_state_with_equal_values.scope();
    assert!(scope.is_same_scope(&same_scope));
    assert!(scope.is_same_scope(&state.scope()));
    assert!(!scope.is_same_scope(&distinct_scope));
    assert_eq!(format!("{scope:?}"), "ScopeRef { .. }");
    state.deny.store(true, Ordering::SeqCst);
    let (refused, allocations) = capture(|| BytesMut::try_with_native_capacity(8192, &scope));
    assert!(matches!(refused, Err(Error::Refused)));
    assert!(allocations.is_empty());
    let mut ordinary = BytesMut::with_capacity(1024);
    ordinary.extend_from_slice(b"original");
    let p = ordinary.as_ptr();
    let cap = ordinary.capacity();
    let (result, allocations) = capture(|| unsafe { ordinary.try_adopt_native(&scope) });
    assert_eq!(result, Err(Error::Refused));
    assert!(allocations.is_empty());
    assert_eq!(ordinary.as_ptr(), p);
    assert_eq!(ordinary.capacity(), cap);
    assert_eq!(&ordinary[..], b"original");
    state.deny.store(false, Ordering::SeqCst);
    // Unknown shared ordinary aliases refuse even if payer would accept.
    let mut ordinary_alias = ordinary.split_to(2);
    assert_eq!(
        unsafe { ordinary_alias.try_adopt_native(&scope) },
        Err(Error::UnknownOwnership)
    );
    drop(ordinary_alias);
    drop(ordinary);

    let (mut value, allocations) =
        capture(|| BytesMut::try_with_native_capacity(4096, &scope).unwrap());
    assert_eq!(value.capacity(), 4096);
    assert_eq!(
        state.requests.lock().unwrap().last().unwrap()[0]
            .layout
            .size(),
        4096
    );
    value
        .try_extend_from_slice_native(b"abcdef", &scope)
        .unwrap();
    tracked_native(&state, allocations);
    // In-capacity BufMut has no implicit extra native allocation.
    assert_eq!(value.remaining_mut(), 4090);
    value.put_slice(b"g");
    let left = value.split_to(2).freeze();
    let right = value.freeze();
    let alias = right.clone();
    let sub = alias.slice(1..3);
    assert!(right.is_native_funded());
    assert!(right.clone().try_into_native_vec().is_err());
    assert!(right.clone().try_into_mut().is_err());
    drop(left);
    drop(right);
    drop(alias);
    assert_ne!(state.live.load(Ordering::SeqCst), 0);
    drop(sub);
    assert_eq!(state.live.load(Ordering::SeqCst), 0);

    // Exact old/new overlap is visible to the payer BEFORE either backing dies.
    for expected in state.expected.lock().unwrap().iter_mut() {
        expected.clear();
    }
    let mut a = BytesMut::try_copy_native(b"12345678", &scope).unwrap();
    let old_live = state.live.load(Ordering::SeqCst);
    state.peak.store(old_live, Ordering::SeqCst);
    let old_ptr = a.as_ptr();
    let old_capacity = a.capacity();
    state.panic_reserve.store(true, Ordering::SeqCst);
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        a.try_reserve_native(9, &scope)
    }));
    assert!(panic.is_err());
    assert_eq!(a.as_ptr(), old_ptr);
    assert_eq!(a.capacity(), old_capacity);
    assert_eq!(&a[..], b"12345678");
    assert_eq!(state.live.load(Ordering::SeqCst), old_live);
    state.panic_reserve.store(false, Ordering::SeqCst);
    state.deny.store(true, Ordering::SeqCst);
    let (result, allocations) = capture(|| a.try_reserve_native(9, &scope));
    assert_eq!(result, Err(Error::Refused));
    assert!(allocations.is_empty());
    assert_eq!(a.as_ptr(), old_ptr);
    assert_eq!(&a[..], b"12345678");
    state.deny.store(false, Ordering::SeqCst);
    a.try_reserve_native(9, &scope).unwrap();
    let new_live = state.live.load(Ordering::SeqCst);
    assert!(state.peak.load(Ordering::SeqCst) >= old_live + new_live);
    assert_eq!(a.capacity(), 17);
    assert_eq!(&a[..], b"12345678");
    assert!(a.try_into_native_vec().is_err());
    assert_eq!(state.live.load(Ordering::SeqCst), 0);

    // Multiple independent originals pay full backing; populated multi-original
    // growth refuses rather than laundering A-owned bytes into B-only funding.
    let other = State::new();
    let other_scope = other.scope();
    let mut a = BytesMut::try_copy_native(b"abcd", &scope).unwrap();
    a.try_attach_native_scope(&other_scope).unwrap();
    assert_eq!(other.requests.lock().unwrap()[0][0].layout.size(), 4);
    let p = a.as_ptr();
    let before = other.live.load(Ordering::SeqCst);
    assert_eq!(
        a.try_reserve_native(1, &other_scope),
        Err(Error::ScopeMismatch)
    );
    assert_eq!(a.as_ptr(), p);
    assert_eq!(other.live.load(Ordering::SeqCst), before);
    let a = a.freeze();
    let alias = a.clone();
    drop(a);
    assert_ne!(state.live.load(Ordering::SeqCst), 0);
    drop(alias);
    assert_eq!(state.live.load(Ordering::SeqCst), 0);
    assert_eq!(other.live.load(Ordering::SeqCst), 0);

    // Proven unique adoption pays actual FULL capacity, not eight visible bytes.
    let mut ordinary = BytesMut::with_capacity(777);
    ordinary.extend_from_slice(b"adoption");
    unsafe {
        ordinary.try_adopt_native(&scope).unwrap();
    }
    assert_eq!(
        state.requests.lock().unwrap().last().unwrap()[0]
            .layout
            .size(),
        777
    );
    drop(ordinary);
    assert_eq!(state.live.load(Ordering::SeqCst), 0);

    // Unknown retirement does not clear original debt; this fake deliberately
    // retains its payment owner exactly as a poisoned original ledger must.
    let poison = State::new();
    let poison_scope = poison.scope();
    let a = BytesMut::try_copy_native(b"poison", &poison_scope).unwrap();
    let debt = poison.live.load(Ordering::SeqCst);
    poison.poison.store(true, Ordering::SeqCst);
    drop(a);
    assert_eq!(poison.live.load(Ordering::SeqCst), debt);

    multi_original_physical_oracle();
    grown_alias_physical_oracle();

    // Ordinary source compatibility and public handle sizes remain unchanged.
    let mut normal = BytesMut::with_capacity(1);
    normal.put_slice(b"ordinary growth");
    let frozen = normal.freeze();
    let clone = frozen.clone();
    drop(frozen);
    assert_eq!(Vec::<u8>::from(clone), b"ordinary growth");
}

#[test]
fn actual_scope_arc_and_value_retire_after_real_charge_controller_system_free() {
    let _serial = TEST_SERIAL.lock().unwrap();
    struct Probe {
        controller: AtomicUsize,
        value_retired: AtomicBool,
    }
    struct OrderedScope {
        payer: Arc<State>,
        probe: Arc<Probe>,
    }
    unsafe impl AllocationScope for OrderedScope {
        fn reserve(&self, actual: &[RequestedLayout]) -> Result<Charge, Error> {
            let first = USED.load(Ordering::SeqCst);
            let charge = self.payer.reserve(actual)?;
            let controller = (first..USED.load(Ordering::SeqCst))
                .find(|&index| PHASES[index].load(Ordering::SeqCst) == PAYER_CONTROLLER)
                .expect("actual fixture controller generation");
            self.probe.controller.store(controller, Ordering::SeqCst);
            Ok(charge)
        }
    }
    impl Drop for OrderedScope {
        fn drop(&mut self) {
            let controller = allocation(self.probe.controller.load(Ordering::SeqCst));
            assert!(
                released(controller),
                "source scope dropped before actual charge owner Box System::dealloc"
            );
            self.probe.value_retired.store(true, Ordering::SeqCst);
        }
    }
    let payer = State::new();
    let probe = Arc::new(Probe {
        controller: AtomicUsize::new(usize::MAX),
        value_retired: AtomicBool::new(false),
    });
    let concrete = Arc::new(OrderedScope {
        payer: payer.clone(),
        probe: probe.clone(),
    });
    let (scope_layout, offset) = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<OrderedScope>())
        .unwrap();
    let scope_pointer = (Arc::as_ptr(&concrete) as usize)
        .checked_sub(offset)
        .unwrap();
    let scope_generation = record_allocation(scope_pointer as *mut u8, scope_layout.pad_to_align());
    let scope = unsafe { ScopeRef::from_prepaid_scope(concrete.clone()) };
    drop(concrete);
    let (value, allocations) =
        capture(|| BytesMut::try_copy_native(b"actual ordered lease", &scope).unwrap());
    tracked_native(&payer, allocations);
    drop(scope);
    assert!(!probe.value_retired.load(Ordering::SeqCst));
    assert!(!released(scope_generation));
    drop(value);
    assert!(probe.value_retired.load(Ordering::SeqCst));
    assert!(
        released(scope_generation),
        "real scope Arc allocation must be physically freed"
    );
    assert_eq!(payer.live.load(Ordering::SeqCst), 0);
}
