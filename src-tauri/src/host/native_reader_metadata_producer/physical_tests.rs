//! Actual producer owners and the real Core original, independently observed
//! through System. This does not qualify a Source, accepted Job or native CF.
use super::*;
use prisena_core::NativeRetainedUiFinancialOriginal as RetainedFixture;
use prisena_core::hdfs_account::NativeMetadataFinancialFixture as Fixture;
use std::alloc::{GlobalAlloc, System};
use std::cell::{Cell, RefCell};
use std::sync::atomic::AtomicUsize;

struct ObservedSystem;
#[global_allocator]
static ALLOCATOR: ObservedSystem = ObservedSystem;
// Diagnostic watch capacity only, not a product resource limit. The complete
// controlled retained path has 27 observed allocations including error bytes.
const N: usize = 64;
static SERIAL: Mutex<()> = Mutex::new(());
static POINTER: [AtomicUsize; N] = [const { AtomicUsize::new(0) }; N];
static SIZE: [AtomicUsize; N] = [const { AtomicUsize::new(0) }; N];
static ALIGN: [AtomicUsize; N] = [const { AtomicUsize::new(0) }; N];
static FREED: [AtomicBool; N] = [const { AtomicBool::new(false) }; N];
static COUNT: AtomicUsize = AtomicUsize::new(0);
static CREDIT_CHECKS: AtomicUsize = AtomicUsize::new(0);
static REQUIRE_ALL: AtomicBool = AtomicBool::new(false);
// Recorded only for an exact watched pointer AFTER actual System.dealloc.
// Unavailable/try_borrow failure stays false; allocator observation never asserts.
static RETAINED_DEBT_OBSERVED: [AtomicBool; N] = [const { AtomicBool::new(false) }; N];
struct RetainedFreeObserver {
    fixture: RetainedFixture,
    expected_future: (usize, usize, usize, bool, bool),
    expected_live: prisena_core::hdfs_account::Live,
}
thread_local! {
    static CAPTURE: Cell<bool> = const { Cell::new(false) };
    static CAPTURE_ALL: Cell<bool> = const { Cell::new(false) };
    static RETAINED_AT_FREE: RefCell<Option<RetainedFreeObserver>> = const { RefCell::new(None) };
    static CAPTURE_SIZE: Cell<usize> = const { Cell::new(0) };
    static CAPTURE_ALIGN: Cell<usize> = const { Cell::new(0) };
    static CAPTURE_OVERFLOW: Cell<bool> = const { Cell::new(false) };
    static ALLOCATION_COUNT: Cell<usize> = const { Cell::new(0) };
}
fn observe_alloc(pointer: *mut u8, layout: Layout) {
    let _ = ALLOCATION_COUNT.try_with(|n| n.set(n.get().saturating_add(1)));
    let capture = CAPTURE.try_with(Cell::get).unwrap_or(false);
    if !capture || pointer.is_null() {
        return;
    }
    let matches = CAPTURE_ALL.with(Cell::get)
        || (CAPTURE_SIZE.with(Cell::get) == layout.size()
            && CAPTURE_ALIGN.with(Cell::get) == layout.align());
    if matches {
        let index = COUNT.fetch_add(1, Ordering::SeqCst);
        if index >= N {
            CAPTURE_OVERFLOW.with(|v| v.set(true));
            return;
        }
        SIZE[index].store(layout.size(), Ordering::SeqCst);
        ALIGN[index].store(layout.align(), Ordering::SeqCst);
        POINTER[index].store(pointer as usize, Ordering::SeqCst);
    }
}
// SAFETY: every call forwards exactly to System and consumes the exact watched
// pointer/Layout before free. Counters use atomics/const Cell TLS. The optional
// retained-original observer uses dropping RefCell TLS: try_with/try_borrow
// failure during shutdown or an active borrow records unavailable (false),
// never a passed check. Exact-free observation performs no allocation, assert,
// formatting, panic or production callback; assertions run outside the allocator.
unsafe impl GlobalAlloc for ObservedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        fullchain::before_allocation(layout);
        let p = unsafe { System.alloc(layout) };
        observe_alloc(p, layout);
        p
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        fullchain::before_allocation(layout);
        let p = unsafe { System.alloc_zeroed(layout) };
        observe_alloc(p, layout);
        p
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        fullchain::reallocation_seen();
        let p = unsafe { System.realloc(p, layout, size) };
        if let Ok(layout) = Layout::from_size_align(size, layout.align()) {
            observe_alloc(p, layout);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        let captured: [bool; N] = std::array::from_fn(|index| {
            index < COUNT.load(Ordering::SeqCst).min(N)
                && SIZE[index].load(Ordering::SeqCst) == layout.size()
                && ALIGN[index].load(Ordering::SeqCst) == layout.align()
                && POINTER[index]
                    .compare_exchange(p as usize, 0, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
        });
        unsafe {
            System.dealloc(p, layout);
        }
        for (index, captured) in captured.into_iter().enumerate() {
            if captured {
                fullchain::after_free(index);
                // Reading the real original after physical free catches a
                // reversed credit-before-free implementation. It does not
                // manufacture or substitute any production retirement fact.
                let observed = RETAINED_AT_FREE
                    .try_with(|slot| {
                        let Ok(observer) = slot.try_borrow() else {
                            return false;
                        };
                        let Some(observer) = observer.as_ref() else {
                            return false;
                        };
                        let snapshot = observer.fixture.snapshot();
                        observer.fixture.future_state() == Some(observer.expected_future)
                            && snapshot.live == observer.expected_live
                            && !snapshot.accounting_fault
                    })
                    .unwrap_or(false);
                RETAINED_DEBT_OBSERVED[index].store(observed, Ordering::SeqCst);
                FREED[index].store(true, Ordering::SeqCst);
            }
        }
    }
}
fn begin() {
    assert_eq!(COUNT.swap(0, Ordering::SeqCst), 0);
    for index in 0..N {
        assert_eq!(POINTER[index].load(Ordering::SeqCst), 0);
        FREED[index].store(false, Ordering::SeqCst);
        RETAINED_DEBT_OBSERVED[index].store(false, Ordering::SeqCst);
    }
    CREDIT_CHECKS.store(0, Ordering::SeqCst);
    REQUIRE_ALL.store(false, Ordering::SeqCst);
}
fn capture<T>(layout: Layout, f: impl FnOnce() -> T) -> T {
    assert!(!CAPTURE.with(Cell::get));
    assert!(!CAPTURE_ALL.with(Cell::get));
    CAPTURE_SIZE.with(|v| v.set(layout.size()));
    CAPTURE_ALIGN.with(|v| v.set(layout.align()));
    CAPTURE_OVERFLOW.with(|v| v.set(false));
    CAPTURE.with(|v| v.set(true));
    let value = f();
    CAPTURE.with(|v| v.set(false));
    assert!(!CAPTURE_OVERFLOW.with(Cell::get));
    value
}
fn watch(pointer: usize, layout: Layout) {
    let index = COUNT.fetch_add(1, Ordering::SeqCst);
    assert!(index < N);
    assert_ne!(pointer, 0);
    POINTER[index].store(pointer, Ordering::SeqCst);
    SIZE[index].store(layout.size(), Ordering::SeqCst);
    ALIGN[index].store(layout.align(), Ordering::SeqCst);
}
fn all_freed() -> bool {
    let n = COUNT.load(Ordering::SeqCst);
    n > 0 && n <= N && FREED[..n].iter().all(|v| v.load(Ordering::SeqCst))
}
fn before_credit() {
    if REQUIRE_ALL.load(Ordering::SeqCst) {
        assert!(
            all_freed(),
            "actual controller/observer/backend System frees must precede original loan credit"
        );
        CREDIT_CHECKS.fetch_add(1, Ordering::SeqCst);
    }
}
fn end() {
    Fixture::set_credit_observer(None);
    REQUIRE_ALL.store(false, Ordering::SeqCst);
    assert!(all_freed());
    for i in 0..COUNT.swap(0, Ordering::SeqCst) {
        assert_eq!(POINTER[i].load(Ordering::SeqCst), 0);
        FREED[i].store(false, Ordering::SeqCst);
    }
}
fn workbench() -> Arc<Workbench> {
    Arc::new(
        Arc::new(prisena_core::ProcessWorkbenchRuntime::default())
            .create_workbench("actual-ui-producer-test")
            .unwrap(),
    )
}

#[test]
fn actual_projection_last_alias_frees_arc_and_all_four_mutex_backends_before_original_credit() {
    let _serial = SERIAL.lock().unwrap();
    begin();
    let fixture = Fixture::new().unwrap();
    let owner = workbench();
    let baseline = fixture.snapshot().live;
    let projection = fixture
        .with_constructor_finance(|payer| Projection::new(payer, &owner, 17).unwrap())
        .unwrap();
    let alias = projection.clone();
    let inner = projection.actual();
    let (arc_layout, offset) = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<Inner>())
        .unwrap();
    watch(
        Arc::as_ptr(projection.0.as_ref().unwrap()) as usize - offset,
        arc_layout.pad_to_align(),
    );
    capture(Layout::from_size_align(MUTEX_CONTROL, 8).unwrap(), || {
        drop(inner.state.as_ref().unwrap().lock().unwrap());
        drop(inner.channel.as_ref().unwrap().lock().unwrap());
        drop(inner.emitter.as_ref().unwrap().lock().unwrap());
        drop(inner.job.as_ref().unwrap().lock().unwrap());
    });
    assert_eq!(
        COUNT.load(Ordering::SeqCst),
        5,
        "one actual Arc and four actual selected Darwin Mutex backends"
    );
    fixture.close_admission();
    let held = fixture.snapshot().live;
    drop(projection);
    assert_eq!(fixture.snapshot().live, held);
    assert!(!all_freed());
    Fixture::set_credit_observer(Some(before_credit));
    REQUIRE_ALL.store(true, Ordering::SeqCst);
    drop(alias);
    assert_eq!(CREDIT_CHECKS.load(Ordering::SeqCst), 5);
    assert_eq!(fixture.snapshot().live, baseline);
    assert!(!fixture.snapshot().accounting_fault);
    end();
}

#[test]
fn actual_observer_copy_has_no_allocation_and_box_free_precedes_both_original_loans() {
    let _serial = SERIAL.lock().unwrap();
    begin();
    let fixture = Fixture::new().unwrap();
    let owner = workbench();
    let (projection, mut observer) = fixture
        .with_constructor_finance(|payer| {
            let projection = Projection::new(payer, &owner, 17).unwrap();
            let observer = Projection::observer_plan(payer)
                .unwrap()
                .finish(&projection);
            (projection, observer)
        })
        .unwrap();
    observer.bind_job("actual-observer-job").unwrap();
    let snapshot = JobSnapshot {
        state: JobState::Running as i32,
        ..JobSnapshot::default()
    };
    let before_allocations = ALLOCATION_COUNT.with(Cell::get);
    observer.copy_snapshot(&snapshot).unwrap();
    assert_eq!(
        ALLOCATION_COUNT.with(Cell::get),
        before_allocations,
        "actual Host short-watch copy performs no heap constructor"
    );
    watch(
        (&*observer as *const Observer) as usize,
        Layout::new::<Observer>(),
    );
    projection.close();
    owner.shutdown().unwrap();
    assert!(projection.recipient_fenced());
    fixture.close_admission();
    let held = fixture.snapshot().live;
    Fixture::set_credit_observer(Some(before_credit));
    REQUIRE_ALL.store(true, Ordering::SeqCst);
    observer.destroy();
    assert_eq!(CREDIT_CHECKS.load(Ordering::SeqCst), 2);
    assert!(fixture.snapshot().live.bytes < held.bytes);
    assert!(!fixture.snapshot().accounting_fault);
    end();
    drop(projection);
}

#[test]
fn actual_paid_observer_stages_known_loss_without_overwriting_a_worker_terminal() {
    use prisena_format_plugin_host::contract::grpc_wire::JobReference;

    const JOB: &str = "actual-observer-loss-job";
    let _serial = SERIAL.lock().unwrap();
    for prior_terminal in [false, true] {
        begin();
        let fixture = Fixture::new().unwrap();
        let owner = workbench();
        let baseline = fixture.snapshot().live;
        let (projection, mut observer) = fixture
            .with_constructor_finance(|payer| {
                let projection = Projection::new_for_evidence(payer, &owner, 17, true).unwrap();
                let observer = Projection::observer_plan(payer)
                    .unwrap()
                    .finish(&projection);
                (projection, observer)
            })
            .unwrap();
        projection.bind_job(JOB).unwrap();
        observer.bind_job(JOB).unwrap();
        assert!(!projection.recipient_fenced());

        let expected = if prior_terminal {
            observer
                .copy_snapshot(&JobSnapshot {
                    job: Some(JobReference {
                        job_id: Some(JOB.into()),
                    }),
                    state: JobState::Succeeded as i32,
                    result_disposition: ResultDisposition::Available as i32,
                    ..JobSnapshot::default()
                })
                .unwrap();
            observer.publish().unwrap();
            ReaderJobEvent::Completed {
                job: JOB,
                timing: None,
            }
        } else {
            ReaderJobEvent::Failed {
                job: JOB,
                failure: ReaderJobFailure {
                    code: "workerEpochFailed",
                    subject: None,
                    diagnostic: None,
                    detail_omitted: false,
                    timing: None,
                    result_available: false,
                },
            }
        };
        observer.publish_channel_loss(E::WorkerLost).unwrap();
        let mut canonical = Canonical::empty();
        canonical.fill(17, expected).unwrap();
        {
            // The financial fixture has no Wry emitter. Check the actual
            // original-paid terminal retained for its eventual evidence/flush.
            let state = projection.actual().state.as_ref().unwrap().lock().unwrap();
            assert!(state.terminal_live);
            assert!(!state.terminal_queued);
            assert!(state.terminal.same_metadata(&canonical));
        }

        watch(
            (&*observer as *const Observer) as usize,
            Layout::new::<Observer>(),
        );
        fixture.close_admission();
        Fixture::set_credit_observer(Some(before_credit));
        REQUIRE_ALL.store(true, Ordering::SeqCst);
        observer.destroy();
        assert_eq!(CREDIT_CHECKS.load(Ordering::SeqCst), 2);
        assert!(!fixture.snapshot().accounting_fault);
        end();
        drop(projection);
        assert_eq!(fixture.snapshot().live, baseline);
        assert!(!fixture.snapshot().accounting_fault);
    }
}

// Actual App Owner(Reply::Failure)/Payer -> Runtime constructor regressions.
// These tests do not exercise RuntimeWry/Inputs/CF or native UI acceptance.
fn retained_error(capacity: usize) -> (RetainedFixture, prisena_core::NativeRetainedOwnedError) {
    let (fixture, mut refused) = RetainedFixture::before_dispatch_error(
        Layout::from_size_align(capacity, 1).unwrap(),
        capacity,
    )
    .unwrap();
    let error = refused.try_encode().unwrap();
    assert!(fixture.snapshot().admission_closed);
    assert!(!fixture.snapshot().accounting_fault);
    (fixture, error)
}
fn retained_error_extent() -> usize {
    let (fixture, error) = retained_error(65536);
    let extent = error.borrow_bytes().len();
    drop(error);
    assert_eq!(fixture.future_state(), Some((0, 0, 0, true, true)));
    extent
}
fn capture_all<T>(build: impl FnOnce() -> T) -> T {
    assert!(!CAPTURE.with(Cell::get));
    CAPTURE_OVERFLOW.with(|v| v.set(false));
    CAPTURE_ALL.with(|v| v.set(true));
    CAPTURE.with(|v| v.set(true));
    let value = build();
    CAPTURE.with(|v| v.set(false));
    CAPTURE_ALL.with(|v| v.set(false));
    assert!(!CAPTURE_OVERFLOW.with(Cell::get));
    value
}
#[test]
fn actual_retained_runtime_insufficiency_refuses_before_arc_or_body_and_restores_same_error_owner()
{
    let _serial = SERIAL.lock().unwrap();
    let extent = retained_error_extent();
    let [arc, body] = crate::native_retained_response::financial_runtime_layouts();
    // First Arc request and then Body request each get an independent one-less
    // actual original. A partially issued Arc loan must return on Body refusal.
    for capacity in [
        extent + arc.size() - 1,
        extent + arc.size() + body.size() - 1,
    ] {
        let (fixture, error) = retained_error(capacity);
        let pointer = error.borrow_bytes().as_ptr();
        let uri_pointer = error.native_response_uri().as_ptr();
        let debt = fixture.future_state();
        let live = fixture.snapshot().live;
        let mut error = Some(error);
        let allocations = ALLOCATION_COUNT.with(Cell::get);
        assert_eq!(
            crate::native_retained_response::owned_native_error(&mut error).unwrap_err(),
            tauri::ipc::native_response::NativeResponseError::Capacity,
        );
        assert_eq!(
            ALLOCATION_COUNT.with(Cell::get),
            allocations,
            "both initial reservations precede either actual Arc/Body constructor"
        );
        let returned = error.as_ref().expect("same genuine owning error restored");
        assert_eq!(returned.borrow_bytes().as_ptr(), pointer);
        assert_eq!(returned.native_response_uri().as_ptr(), uri_pointer);
        assert_eq!(fixture.future_state(), debt);
        assert_eq!(fixture.snapshot().live, live);
        assert!(!fixture.snapshot().accounting_fault);
        drop(error);
        assert_eq!(fixture.future_state(), Some((0, 0, 0, true, true)));
    }
}
#[test]
fn actual_retained_runtime_last_alias_physically_frees_arc_and_body_before_same_original_credit() {
    let _serial = SERIAL.lock().unwrap();
    begin();
    let extent = retained_error_extent();
    let [arc, body] = crate::native_retained_response::financial_runtime_layouts();
    let capacity = extent + arc.size() + body.size();
    let (fixture, error) = retained_error(capacity);
    watch(
        error.borrow_bytes().as_ptr() as usize,
        Layout::array::<u8>(extent).unwrap(),
    );
    let mut error = Some(error);
    let native =
        capture_all(|| crate::native_retained_response::owned_native_error(&mut error).unwrap());
    assert!(error.is_none());
    assert_eq!(
        COUNT.load(Ordering::SeqCst),
        3,
        "actual error bytes plus two initial Runtime allocations"
    );
    let mut actual: Vec<_> = (1..3)
        .map(|i| {
            (
                SIZE[i].load(Ordering::SeqCst),
                ALIGN[i].load(Ordering::SeqCst),
            )
        })
        .collect();
    actual.sort();
    let mut expected = [(arc.size(), arc.align()), (body.size(), body.align())];
    expected.sort();
    assert_eq!(actual, expected);
    let alias = native.clone();
    let debt = fixture.future_state().unwrap();
    assert_eq!(debt, (capacity, extent, 3, false, false));
    let live = fixture.snapshot().live;
    drop(native);
    assert_eq!(fixture.future_state(), Some(debt));
    assert!(FREED[..3].iter().all(|value| !value.load(Ordering::SeqCst)));
    RETAINED_AT_FREE.with(|slot| {
        assert!(slot.borrow().is_none());
        *slot.borrow_mut() = Some(RetainedFreeObserver {
            fixture,
            expected_future: debt,
            expected_live: live,
        });
    });
    drop(alias);
    let observer = RETAINED_AT_FREE.with(|slot| slot.borrow_mut().take().unwrap());
    let fixture = observer.fixture;
    assert!(
        RETAINED_DEBT_OBSERVED[..3]
            .iter()
            .all(|value| value.load(Ordering::SeqCst)),
        "after each exact error-byte/Arc/Body System free the same original still holds all three loans and full parent debt"
    );
    assert_eq!(
        fixture.future_state(),
        Some((0, 0, 0, true, true)),
        "real parent-retired state, independent of an inferred zero balance"
    );
    assert!(!fixture.snapshot().accounting_fault);
    end();
}
#[test]
fn actual_retained_runtime_unknown_or_unwind_keeps_real_owner_and_original_debt_in_fresh_process() {
    const CASE: &str = "PRISENA_RETAINED_RUNTIME_UNKNOWN_COMPONENT";
    if let Some(mode) = std::env::var_os(CASE) {
        let _serial = SERIAL.lock().unwrap();
        begin();
        let extent = retained_error_extent();
        let [arc, body] = crate::native_retained_response::financial_runtime_layouts();
        let capacity = extent + arc.size() + body.size();
        let (fixture, error) = retained_error(capacity);
        let mut error = Some(error);
        let native = capture_all(|| {
            crate::native_retained_response::owned_native_error(&mut error).unwrap()
        });
        let debt = fixture.future_state();
        let live = fixture.snapshot().live;
        if mode == "unqualified" {
            native.retain_unqualified();
        } else {
            assert_eq!(mode, "unwind");
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _owned = native;
                    panic!("actual retained Runtime owner unwind component");
                }))
                .is_err()
            );
        }
        assert_eq!(COUNT.load(Ordering::SeqCst), 2);
        assert!(FREED[..2].iter().all(|value| !value.load(Ordering::SeqCst)));
        assert_eq!(fixture.future_state(), debt);
        assert_eq!(fixture.snapshot().live, live);
        assert!(fixture.snapshot().accounting_fault);
        return; // deliberate real unknown debt remains isolated in this process
    }
    let name = "host::native_reader_metadata_producer::physical_tests::actual_retained_runtime_unknown_or_unwind_keeps_real_owner_and_original_debt_in_fresh_process";
    for mode in ["unqualified", "unwind"] {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--test-threads=1"])
            .env(CASE, mode)
            .status()
            .unwrap();
        assert!(status.success(), "isolated genuine retained Runtime {mode}");
    }
}

mod fullchain;
