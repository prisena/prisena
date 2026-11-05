//! Test-thread-local requested allocation count; no production allocator change.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
thread_local! {
    static TRACK: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    static REQUESTED: Cell<usize> = const { Cell::new(0) };
    static WATCHED: Cell<([usize; 8], usize)> = const { Cell::new(([0; 8], 0)) };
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
        // Record AFTER actual System deallocation. Interior value pointers
        // identify their enclosing Arc backing without creating a Weak alias.
        let _ = WATCHED.try_with(|watch| {
            let (mut addresses, count) = watch.get();
            for address in &mut addresses[..count] {
                if *address >= ptr.addr() && *address < ptr.addr().saturating_add(layout.size()) {
                    *address = 0;
                }
            }
            watch.set((addresses, count));
        });
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
}

pub(crate) fn watch_deallocation(addresses: &[usize]) {
    assert!(addresses.len() <= 8);
    let mut watched = [0; 8];
    watched[..addresses.len()].copy_from_slice(addresses);
    WATCHED.with(|watch| watch.set((watched, addresses.len())));
}
pub(crate) fn assert_watched_deallocated() {
    WATCHED.with(|watch| {
        let (addresses, count) = watch.get();
        assert!(
            addresses[..count].iter().all(|address| *address == 0),
            "actual canonical/schema/Field/metadata backing must deallocate before loan refund"
        );
    });
}
pub(crate) fn clear_deallocation_watch() {
    WATCHED.with(|watch| watch.set(([0; 8], 0)));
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
