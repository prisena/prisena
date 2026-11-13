//! Actual App error owner -> Runtime -> RuntimeWry -> Inputs -> native CF.
//! Component finance only; no Source/accepted Job/WebKit delivery is constructed.
use super::*;
use std::sync::OnceLock;
use tauri::ipc::native_ingress::native_retained_financial_bridge as bridge;
use tauri::ipc::reader_test_native_response::{
    self as wry_native,
    financial::{DataAlias, NativeAlias, Prepared},
};

// One fresh process per case keeps an immutable same-original observer alive
// on every actual CF callback thread. No TLS/thread assumption supplies PASS.
static ORIGINAL: OnceLock<RetainedFixture> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);
static ALLOW_FAULT: AtomicBool = AtomicBool::new(false);
static OBSERVATION_FAILED: AtomicBool = AtomicBool::new(false);
static ALLOCATION_CHECKS: AtomicUsize = AtomicUsize::new(0);
static FREE_CHECKS: AtomicUsize = AtomicUsize::new(0);
static EXACT_MASK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static EXACT_BYTES: AtomicUsize = AtomicUsize::new(0);
static EXACT_LOANS: AtomicUsize = AtomicUsize::new(0);
static EXACT_CHECKS: AtomicUsize = AtomicUsize::new(0);
static INPUT_SIZE: AtomicUsize = AtomicUsize::new(0);
static INPUT_ALIGN: AtomicUsize = AtomicUsize::new(0);
static INPUT_IPC: AtomicUsize = AtomicUsize::new(0);
static ERROR_EXTENT: AtomicUsize = AtomicUsize::new(0);

fn live_observed_bytes() -> Option<usize> {
    (0..COUNT.load(Ordering::SeqCst).min(N)).try_fold(0usize, |sum, index| {
        if POINTER[index].load(Ordering::SeqCst) == 0 {
            Some(sum)
        } else {
            sum.checked_add(SIZE[index].load(Ordering::SeqCst))
        }
    })
}
// Called by the actual App System allocator before its physical request.
// No allocation/assert/format/panic/callback or mutation of original currency.
pub(super) fn before_allocation(layout: Layout) {
    if !ACTIVE.load(Ordering::SeqCst) || !CAPTURE.try_with(Cell::get).unwrap_or(false) {
        return;
    }
    let valid = ORIGINAL.get().is_some_and(|original| {
        let Some((bytes, ipc, loans, _, retired)) = original.future_state() else {
            return false;
        };
        let Some(needed) = live_observed_bytes().and_then(|live| live.checked_add(layout.size()))
        else {
            return false;
        };
        let inputs = layout.size() == INPUT_SIZE.load(Ordering::SeqCst)
            && layout.align() == INPUT_ALIGN.load(Ordering::SeqCst);
        !retired
            && loans > 0
            && bytes >= needed
            && (!inputs || ipc >= INPUT_IPC.load(Ordering::SeqCst))
            && !original.snapshot().accounting_fault
    });
    if !valid {
        OBSERVATION_FAILED.store(true, Ordering::SeqCst);
    }
    ALLOCATION_CHECKS.fetch_add(1, Ordering::SeqCst);
}
// No controlled constructor in this closed path requests reallocation.
pub(super) fn reallocation_seen() {
    if ACTIVE.load(Ordering::SeqCst) && CAPTURE.try_with(Cell::get).unwrap_or(false) {
        OBSERVATION_FAILED.store(true, Ordering::SeqCst);
    }
}
// Exact pointer+Layout has been consumed, and System.dealloc already returned.
// Unknown observations are failures; original snapshots are read only.
pub(super) fn after_free(index: usize) {
    if !ACTIVE.load(Ordering::SeqCst) {
        return;
    }
    let valid = ORIGINAL.get().is_some_and(|original| {
        let Some((bytes, _, loans, _, retired)) = original.future_state() else {
            return false;
        };
        let Some(needed) = live_observed_bytes()
            .and_then(|live| live.checked_add(SIZE[index].load(Ordering::SeqCst)))
        else {
            return false;
        };
        let exact = EXACT_MASK.load(Ordering::SeqCst) & (1_u64 << index) != 0;
        if exact {
            EXACT_CHECKS.fetch_add(1, Ordering::SeqCst);
        }
        !retired
            && loans > 0
            && bytes >= needed
            && (!exact
                || (bytes == EXACT_BYTES.load(Ordering::SeqCst)
                    && loans == EXACT_LOANS.load(Ordering::SeqCst)))
            && (ALLOW_FAULT.load(Ordering::SeqCst) || !original.snapshot().accounting_fault)
    });
    if !valid {
        OBSERVATION_FAILED.store(true, Ordering::SeqCst);
    }
    FREE_CHECKS.fetch_add(1, Ordering::SeqCst);
}
fn original() -> &'static RetainedFixture {
    ORIGINAL.get().expect("same actual original initialized")
}
fn recipe() -> Vec<(&'static str, Layout, usize)> {
    let mut rows = Vec::new();
    crate::visit_native_reader_ui_source_layouts(|row| {
        if row.family == "retained.ui"
            && row.role.starts_with("future-")
            && !row.role.starts_with("future-immediate-")
        {
            let (size, align) = row.requested.expect("actual concrete request");
            rows.push((
                row.role,
                Layout::from_size_align(size, align).unwrap(),
                row.ipc_bytes,
            ));
        }
    })
    .unwrap();
    assert_eq!(
        rows.len(),
        26,
        "actual constructors' closed role census, not executed proof"
    );
    rows
}
fn install(capacity: usize, ipc: usize) -> prisena_core::NativeRetainedOwnedError {
    let (fixture, mut refused) =
        RetainedFixture::before_dispatch_error(Layout::from_size_align(capacity, 1).unwrap(), ipc)
            .unwrap();
    let error = refused.try_encode().unwrap();
    let extent = error.borrow_bytes().len();
    ERROR_EXTENT.store(extent, Ordering::SeqCst);
    let rows = recipe();
    let inputs = rows.iter().find(|row| row.0 == "future-inputs").unwrap();
    assert_eq!(
        rows.iter().filter(|row| row.1 == inputs.1).count(),
        1,
        "Inputs IPC admission check is unambiguous in this exact source cohort"
    );
    INPUT_SIZE.store(inputs.1.size(), Ordering::SeqCst);
    INPUT_ALIGN.store(inputs.1.align(), Ordering::SeqCst);
    INPUT_IPC.store(extent + inputs.2, Ordering::SeqCst);
    assert!(
        ORIGINAL.set(fixture).is_ok(),
        "one immutable observer per fresh process"
    );
    watch(
        error.borrow_bytes().as_ptr() as usize,
        Layout::array::<u8>(extent).unwrap(),
    );
    ACTIVE.store(true, Ordering::SeqCst);
    error
}
fn native_error(
    error: prisena_core::NativeRetainedOwnedError,
) -> tauri::ipc::native_response::NativeOwnedResponseBody {
    let mut error = Some(error);
    let body =
        capture_all(|| crate::native_retained_response::owned_native_error(&mut error).unwrap());
    assert!(error.is_none());
    body
}
fn assert_observed() {
    assert!(
        !OBSERVATION_FAILED.load(Ordering::SeqCst),
        "every actual controlled allocation/free requires available same-original payment observation"
    );
}
fn finish() {
    assert_observed();
    assert_eq!(original().future_state(), Some((0, 0, 0, true, true)));
    assert!(!original().snapshot().accounting_fault);
    assert_eq!(
        FREE_CHECKS.load(Ordering::SeqCst),
        COUNT.load(Ordering::SeqCst)
    );
    ACTIVE.store(false, Ordering::SeqCst);
    end();
}
fn index_of(pointer: usize, layout: Layout) -> usize {
    (0..COUNT.load(Ordering::SeqCst))
        .find(|&i| {
            POINTER[i].load(Ordering::SeqCst) == pointer
                && SIZE[i].load(Ordering::SeqCst) == layout.size()
                && ALIGN[i].load(Ordering::SeqCst) == layout.align()
        })
        .expect("exact live constructor identity observed by System")
}
fn all_live() -> bool {
    let count = COUNT.load(Ordering::SeqCst);
    count > 0
        && count <= N
        && FREED[..count]
            .iter()
            .all(|value| !value.load(Ordering::SeqCst))
}
fn run_child(test: &str, variable: &str, value: &str) {
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--test-threads=1"])
        .env(variable, value)
        .status()
        .unwrap();
    assert!(status.success(), "actual fullchain component case {value}");
}
#[test]
fn actual_retained_fullchain_each_original_shortage_returns_genuine_owner_before_unpaid_constructor()
 {
    const CASE: &str = "PRISENA_RETAINED_FULLCHAIN_SHORTAGE";
    let Some(selected) = std::env::var_os(CASE) else {
        let test = "host::native_reader_metadata_producer::physical_tests::fullchain::actual_retained_fullchain_each_original_shortage_returns_genuine_owner_before_unpaid_constructor";
        for index in 0..26 {
            run_child(test, CASE, &index.to_string());
        }
        run_child(test, CASE, "ipc");
        return;
    };
    let _serial = SERIAL.lock().unwrap();
    begin();
    objc2::rc::autoreleasepool(|_| {
        let extent = retained_error_extent();
        let rows = recipe();
        let total = extent + rows.iter().map(|row| row.1.size()).sum::<usize>();
        let (capacity, ipc) = if selected == "ipc" {
            (
                total,
                extent + rows.iter().map(|row| row.2).sum::<usize>() - 1,
            )
        } else {
            let index: usize = selected.to_str().unwrap().parse().unwrap();
            let bytes = extent + rows[..=index].iter().map(|row| row.1.size()).sum::<usize>() - 1;
            (bytes, bytes)
        };
        let error = install(capacity, ipc);
        let bytes = (
            error.borrow_bytes().as_ptr() as usize,
            error.borrow_bytes().len(),
        );
        let uri = error.native_response_uri().as_ptr() as usize;
        let mut error = Some(error);
        let native =
            capture_all(|| crate::native_retained_response::owned_native_error(&mut error));
        match native {
            Err(failure) => {
                assert_eq!(
                    failure,
                    tauri::ipc::native_response::NativeResponseError::Capacity
                );
                let returned = error
                    .as_ref()
                    .expect("actual original owning error restored");
                assert_eq!(
                    (
                        returned.borrow_bytes().as_ptr() as usize,
                        returned.borrow_bytes().len()
                    ),
                    bytes
                );
                assert_eq!(returned.native_response_uri().as_ptr() as usize, uri);
                assert_eq!(
                    COUNT.load(Ordering::SeqCst),
                    1,
                    "no initial Runtime constructor ran"
                );
                drop(error);
            }
            Ok(native) => match capture_all(|| bridge(native)) {
                Err(returned) => {
                    assert_eq!(
                        (
                            returned.borrow_bytes().as_ptr() as usize,
                            returned.borrow_bytes().len()
                        ),
                        bytes
                    );
                    assert_eq!(
                        returned.native_metadata().unwrap().uri.as_ptr() as usize,
                        uri
                    );
                    drop(returned);
                }
                Ok(wry) => match capture_all(|| Prepared::new(wry)) {
                    Ok(_) => panic!(
                        "one-less actual original unexpectedly constructed the complete native response"
                    ),
                    Err((failure, returned)) => {
                        assert_eq!(failure, wry_native::NativeResponseError::Capacity);
                        assert_eq!(
                            (
                                returned.borrow_bytes().as_ptr() as usize,
                                returned.borrow_bytes().len()
                            ),
                            bytes
                        );
                        assert_eq!(
                            returned.native_metadata().unwrap().uri.as_ptr() as usize,
                            uri
                        );
                        // Later refusal may return an Inputs owner, not the
                        // original bridge. Consume exactly that genuine owner.
                        drop(returned);
                    }
                },
            },
        }
        assert!(COUNT.load(Ordering::SeqCst) < 27);
        finish();
    });
}
fn complete() -> (Prepared, DataAlias, NativeAlias, usize) {
    let extent = retained_error_extent();
    let rows = recipe();
    let capacity = extent + rows.iter().map(|row| row.1.size()).sum::<usize>();
    let ipc = extent + rows.iter().map(|row| row.2).sum::<usize>();
    let error = install(capacity, ipc);
    let bytes = (error.borrow_bytes().as_ptr() as usize, extent);
    let native = native_error(error);
    let wry = capture_all(|| bridge(native).unwrap());
    let bridge_ids = wry.test_backing_identities();
    for (pointer, layout) in bridge_ids {
        index_of(pointer, layout);
    }
    let prepared = capture_all(|| Prepared::new(wry).unwrap());
    let identities = prepared.controlled_identities();
    for (pointer, layout) in identities {
        index_of(pointer, layout);
    }
    let byte_info = index_of(identities[1].0, identities[1].1);
    let objects = capture_all(|| prepared.objects().unwrap());
    let native_alias = capture_all(|| objects.native_alias());
    let data_alias = capture_all(|| prepared.data_alias().unwrap());
    assert_eq!(data_alias.controlled_identity(), identities[1]);
    assert_eq!(native_alias.bytes_identity(), bytes);
    assert_eq!(data_alias.bytes_identity(), bytes);
    drop(objects);
    assert_eq!(
        COUNT.load(Ordering::SeqCst),
        27,
        "all actual 26 controlled UI allocations plus original error bytes"
    );
    let mut actual: Vec<_> = (1..27)
        .map(|index| {
            (
                SIZE[index].load(Ordering::SeqCst),
                ALIGN[index].load(Ordering::SeqCst),
            )
        })
        .collect();
    actual.sort();
    let mut expected: Vec<_> = rows
        .iter()
        .map(|row| (row.1.size(), row.1.align()))
        .collect();
    expected.sort();
    assert_eq!(
        actual, expected,
        "actual complete constructor set, including each recursive erased Loan shell"
    );
    assert_eq!(ALLOCATION_CHECKS.load(Ordering::SeqCst), 26);
    assert_eq!(
        original().future_state(),
        Some((capacity, ipc, 27, false, false))
    );
    assert!(all_live());
    assert_observed();
    (prepared, data_alias, native_alias, byte_info)
}
#[test]
fn actual_retained_fullchain_last_native_nsdata_alias_keeps_every_controlled_owner_until_real_free()
{
    const CASE: &str = "PRISENA_RETAINED_FULLCHAIN_NATIVE_ALIAS";
    if std::env::var_os(CASE).is_none() {
        run_child(
            "host::native_reader_metadata_producer::physical_tests::fullchain::actual_retained_fullchain_last_native_nsdata_alias_keeps_every_controlled_owner_until_real_free",
            CASE,
            "child",
        );
        return;
    }
    let _serial = SERIAL.lock().unwrap();
    begin();
    objc2::rc::autoreleasepool(|_| {
        let (prepared, data_alias, native_alias, _) = complete();
        let debt = original().future_state();
        drop(prepared);
        assert_eq!(original().future_state(), debt);
        assert!(all_live());
        drop(data_alias);
        assert_eq!(original().future_state(), debt);
        assert!(
            all_live(),
            "actual native NSData is the sole late alias, no body/CF wrapper keeps it alive"
        );
        drop(native_alias);
        finish();
    });
}
#[test]
fn actual_retained_fullchain_real_rust_unwind_keeps_unknown_original_debt_without_unwinding_across_ffi()
 {
    const CASE: &str = "PRISENA_RETAINED_FULLCHAIN_UNWIND";
    let Some(mode) = std::env::var_os(CASE) else {
        let test = "host::native_reader_metadata_producer::physical_tests::fullchain::actual_retained_fullchain_real_rust_unwind_keeps_unknown_original_debt_without_unwinding_across_ffi";
        for mode in ["native-last", "rust-wrapper"] {
            run_child(test, CASE, mode);
        }
        return;
    };
    let _serial = SERIAL.lock().unwrap();
    begin();
    objc2::rc::autoreleasepool(|_| {
        let (prepared, data_alias, native_alias, info_index) = complete();
        drop(prepared);
        let debt = original().future_state().unwrap();
        let live = original().snapshot().live;
        ALLOW_FAULT.store(true, Ordering::SeqCst);
        EXACT_BYTES.store(debt.0, Ordering::SeqCst);
        EXACT_LOANS.store(debt.2, Ordering::SeqCst);
        EXACT_MASK.store((1_u64 << 27) - 1, Ordering::SeqCst);
        if mode == "native-last" {
            drop(data_alias);
            assert!(all_live());
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _actual_native_alias = native_alias;
                    panic!("actual last NSData alias is released during Rust unwind");
                }))
                .is_err()
            );
            assert!(
                FREED[info_index].load(Ordering::SeqCst),
                "actual CF callback reached ByteInfo unbox; opaque surviving aliases cannot count as this gate"
            );
            assert!(FREE_CHECKS.load(Ordering::SeqCst) > 0);
            assert_eq!(
                EXACT_CHECKS.load(Ordering::SeqCst),
                FREE_CHECKS.load(Ordering::SeqCst)
            );
        } else {
            assert_eq!(mode, "rust-wrapper");
            drop(native_alias);
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _actual_wrapper_alias = data_alias;
                    panic!("actual NativeData wrapper destructor observes Rust unwind");
                }))
                .is_err()
            );
            assert!(
                all_live(),
                "existing panicking NativeData Drop retains unknown native refs"
            );
        }
        assert!(
            !FREED[0].load(Ordering::SeqCst),
            "actual original error bytes stay owned"
        );
        assert_eq!(original().future_state(), Some(debt));
        assert_eq!(original().snapshot().live, live);
        assert!(original().snapshot().accounting_fault);
        assert_observed();
        ACTIVE.store(false, Ordering::SeqCst);
        // Actual unknown native custody/debt is intentionally process-isolated.
    });
}
#[test]
fn actual_retained_single_reservation_frees_its_exact_erasure_before_credit_with_immutable_base_loans()
 {
    const CASE: &str = "PRISENA_RETAINED_SINGLE_ERASURE";
    let Some(mode) = std::env::var_os(CASE) else {
        let test = "host::native_reader_metadata_producer::physical_tests::fullchain::actual_retained_single_reservation_frees_its_exact_erasure_before_credit_with_immutable_base_loans";
        for mode in ["runtime", "wry"] {
            run_child(test, CASE, mode);
        }
        return;
    };
    let _serial = SERIAL.lock().unwrap();
    begin();
    let error = install(65536, 32768);
    let native = native_error(error);
    let requested = Layout::new::<[u8; 128]>();
    if mode == "runtime" {
        let base = original().future_state().unwrap();
        let first = COUNT.load(Ordering::SeqCst);
        let reservation = capture_all(|| native.reserve_future(requested, 0).unwrap());
        assert_eq!(
            COUNT.load(Ordering::SeqCst),
            first + 1,
            "one actual Runtime erased-reservation Box and no hidden constructor"
        );
        let destination = capture_all(|| Box::new([0_u8; 128]));
        let debt = original().future_state().unwrap();
        EXACT_BYTES.store(debt.0, Ordering::SeqCst);
        EXACT_LOANS.store(debt.2, Ordering::SeqCst);
        EXACT_MASK.store((1_u64 << first) | (1_u64 << (first + 1)), Ordering::SeqCst);
        drop(destination);
        drop(reservation);
        assert_eq!(EXACT_CHECKS.load(Ordering::SeqCst), 2);
        assert_eq!(
            original().future_state(),
            Some(base),
            "all immutable base loans remain untouched"
        );
        EXACT_MASK.store(0, Ordering::SeqCst);
        drop(native);
    } else {
        assert_eq!(mode, "wry");
        let wry = capture_all(|| bridge(native).unwrap());
        let base = original().future_state().unwrap();
        let first = COUNT.load(Ordering::SeqCst);
        let reservation = capture_all(|| wry.reserve_future(requested, 0).unwrap());
        let outer = reservation.test_backing_identity();
        let outer_index = index_of(outer.0, outer.1);
        assert_eq!(
            COUNT.load(Ordering::SeqCst),
            first + 3,
            "actual Wry outer shell plus both real nested Runtime shells"
        );
        let destination = capture_all(|| Box::new([0_u8; 128]));
        let destination_index = index_of((&*destination as *const [u8; 128]) as usize, requested);
        let debt = original().future_state().unwrap();
        EXACT_BYTES.store(debt.0, Ordering::SeqCst);
        EXACT_LOANS.store(debt.2, Ordering::SeqCst);
        EXACT_MASK.store(
            (1_u64 << outer_index) | (1_u64 << destination_index),
            Ordering::SeqCst,
        );
        drop(destination);
        drop(reservation);
        assert_eq!(EXACT_CHECKS.load(Ordering::SeqCst), 2);
        assert_eq!(original().future_state(), Some(base));
        EXACT_MASK.store(0, Ordering::SeqCst);
        drop(wry);
    }
    finish();
}

#[test]
fn actual_retained_injected_cf_deallocator_mismatch_keeps_genuine_whole_debt_after_normal_alias_drops()
 {
    const CASE: &str = "PRISENA_RETAINED_CF_MISMATCH_INJECTION";
    if std::env::var_os(CASE).is_none() {
        run_child(
            "host::native_reader_metadata_producer::physical_tests::fullchain::actual_retained_injected_cf_deallocator_mismatch_keeps_genuine_whole_debt_after_normal_alias_drops",
            CASE,
            "child",
        );
        return;
    }
    let _serial = SERIAL.lock().unwrap();
    begin();
    objc2::rc::autoreleasepool(|_| {
        let (prepared, data_alias, native_alias, info_index) = complete();
        let debt = original().future_state().unwrap();
        let live = original().snapshot().live;
        ALLOW_FAULT.store(true, Ordering::SeqCst);
        // One deliberate comparison-only callback argument injection. The
        // actual NativeData owner is borrowed, not replaced by a raw context.
        capture_all(|| data_alias.inject_mismatched_deallocator_for_test()).unwrap();
        assert_eq!(
            COUNT.load(Ordering::SeqCst),
            27,
            "the injected comparison constructs nothing"
        );
        assert!(original().snapshot().accounting_fault);
        assert_eq!(original().future_state(), Some(debt));
        assert_eq!(original().snapshot().live, live);
        assert!(all_live());
        drop(prepared);
        drop(data_alias);
        drop(native_alias);
        assert!(
            all_live(),
            "normal native alias drops after actual callback poison retain every controlled owner"
        );
        assert!(!FREED[info_index].load(Ordering::SeqCst));
        assert!(!FREED[0].load(Ordering::SeqCst));
        assert_eq!(FREE_CHECKS.load(Ordering::SeqCst), 0);
        assert_eq!(original().future_state(), Some(debt));
        assert_eq!(original().snapshot().live, live);
        assert!(original().snapshot().accounting_fault);
        assert_observed();
        ACTIVE.store(false, Ordering::SeqCst);
        // Real poisoned custody/debt remains isolated in this child process.
        // No source/native acceptance or physical-retirement receipt follows.
    });
}
