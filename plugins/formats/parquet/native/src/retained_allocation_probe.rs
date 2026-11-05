//! Native test-thread-local requested Layout recorder. Never used for admission.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
thread_local! {
    static TRACK: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    static REQUESTED: Cell<usize> = const { Cell::new(0) };

}
struct Probe;
#[global_allocator]
static ALLOCATOR: Probe = Probe;
fn record(bytes: usize) {
    let _ = TRACK.try_with(|track| {
        if track.get() {
            ALLOCATIONS.with(|count| count.set(count.get() + 1));
            REQUESTED.with(|count| {
                count.set(
                    count
                        .get()
                        .checked_add(bytes)
                        .expect("test allocation census overflow"),
                )
            });
        }
    });
}
unsafe impl GlobalAlloc for Probe {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
}

pub(crate) fn measure<T>(run: impl FnOnce() -> T) -> (T, usize) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TRACK.with(|track| track.set(false));
        }
    }
    ALLOCATIONS.with(|count| count.set(0));
    REQUESTED.with(|count| count.set(0));
    TRACK.with(|track| assert!(!track.replace(true)));
    let reset = Reset;
    let value = run();
    drop(reset);
    (value, ALLOCATIONS.with(Cell::get))
}

/// Independent sum of requested allocation/reallocation extents, not a peak,
/// source quote or constructor authority. Production admission never reads it.
pub(crate) fn measure_requested<T>(run: impl FnOnce() -> T) -> (T, usize, usize) {
    let (value, calls) = measure(run);
    (value, calls, REQUESTED.with(Cell::get))
}
