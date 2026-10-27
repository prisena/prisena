//! Thread-local requested-Layout observation for the concrete error families.
//! It measures Rust requests only; allocator internals and RSS are excluded.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static REQUESTS: Cell<usize> = const { Cell::new(0) };
    static FAIL_AT: Cell<usize> = const { Cell::new(0) };
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
    static REALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct Measured;

#[global_allocator]
static ALLOCATOR: Measured = Measured;

fn add(bytes: usize) {
    let _ = ACTIVE.try_with(|active| {
        if active.get() {
            LIVE.with(|live| {
                let next = live.get() + bytes;
                live.set(next);
                PEAK.with(|peak| peak.set(peak.get().max(next)));
            });
        }
    });
}

fn remove(bytes: usize) {
    let _ = ACTIVE.try_with(|active| {
        if active.get() {
            LIVE.with(|live| live.set(live.get().saturating_sub(bytes)));
        }
    });
}

fn fail() -> bool {
    ACTIVE
        .try_with(|active| {
            if !active.get() {
                return false;
            }
            let request = REQUESTS.with(|n| {
                let next = n.get() + 1;
                n.set(next);
                next
            });
            FAIL_AT.with(|n| n.get() != 0 && n.get() == request)
        })
        .unwrap_or(false)
}

unsafe impl GlobalAlloc for Measured {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if crate::row_source::value_alias_tests::observing() {
            return unsafe { crate::row_source::value_alias_tests::alloc(layout) };
        }
        if fail() {
            return std::ptr::null_mut();
        }
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            add(layout.size());
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if crate::row_source::value_alias_tests::observing() {
            return unsafe { crate::row_source::value_alias_tests::alloc_zeroed(layout) };
        }
        if fail() {
            return std::ptr::null_mut();
        }
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            add(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        if crate::row_source::value_alias_tests::observing() {
            return unsafe { crate::row_source::value_alias_tests::dealloc(pointer, layout) };
        }
        remove(layout.size());
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, bytes: usize) -> *mut u8 {
        if crate::row_source::value_alias_tests::observing() {
            return unsafe {
                crate::row_source::value_alias_tests::realloc(pointer, layout, bytes)
            };
        }
        if fail() {
            return std::ptr::null_mut();
        }
        let result = unsafe { System.realloc(pointer, layout, bytes) };
        if !result.is_null() {
            // Conservatively observe old/new requests together, including an
            // in-place System resize. Tests additionally require no growth.
            add(bytes);
            remove(layout.size());
            let _ = ACTIVE.try_with(|active| {
                if active.get() {
                    REALLOCATIONS.with(|count| count.set(count.get() + 1));
                }
            });
        }
        result
    }
}

pub(crate) fn is_measuring() -> bool {
    ACTIVE.try_with(Cell::get).unwrap_or(false)
}

pub(super) fn measure<T>(operation: impl FnOnce() -> T) -> (T, usize, usize) {
    measure_with_failure(0, operation)
}
pub(super) fn requests() -> usize {
    REQUESTS.with(Cell::get)
}
pub(super) fn measure_with_failure<T>(
    fail_at: usize,
    operation: impl FnOnce() -> T,
) -> (T, usize, usize) {
    struct Stop;
    impl Drop for Stop {
        fn drop(&mut self) {
            ACTIVE.with(|active| active.set(false));
            FAIL_AT.with(|at| at.set(0));
        }
    }
    assert!(
        !crate::row_source::value_alias_tests::observing(),
        "overlapping alias allocation observer"
    );
    assert!(!is_measuring(), "overlapping native allocation observer");
    REQUESTS.with(|n| n.set(0));
    FAIL_AT.with(|n| n.set(fail_at));
    LIVE.with(|live| live.set(0));
    PEAK.with(|peak| peak.set(0));
    REALLOCATIONS.with(|count| count.set(0));
    ACTIVE.with(|active| active.set(true));
    let stop = Stop;
    let value = operation();
    drop(stop);
    let peak = PEAK.with(Cell::get);
    let reallocations = REALLOCATIONS.with(Cell::get);
    (value, peak, reallocations)
}
