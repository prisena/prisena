//! Thread-local requested-Layout observation for the concrete error families.
//! It measures Rust requests only; allocator internals and RSS are excluded.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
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

unsafe impl GlobalAlloc for Measured {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            add(layout.size());
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            add(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        remove(layout.size());
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, bytes: usize) -> *mut u8 {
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

pub(super) fn measure<T>(operation: impl FnOnce() -> T) -> (T, usize, usize) {
    struct Stop;
    impl Drop for Stop {
        fn drop(&mut self) {
            ACTIVE.with(|active| active.set(false));
        }
    }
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
