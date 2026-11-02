//! Requested-allocation observations for synchronous NN receive regressions.
//! Per-thread counters exclude fixture construction; they are not RSS or a proof
//! of untested provider paths. All production caps and original payers are separate.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AllocationStats {
    pub(crate) calls: usize,
    pub(crate) requested_bytes: usize,
    pub(crate) max_request: usize,
    pub(crate) live_requested_bytes: usize,
    pub(crate) peak_requested_bytes: usize,
    pub(crate) unmatched_deallocation_bytes: usize,
}
thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<AllocationStats> = const { Cell::new(AllocationStats {
        calls: 0, requested_bytes: 0, max_request: 0,
        live_requested_bytes: 0, peak_requested_bytes: 0, unmatched_deallocation_bytes: 0,
    }) };
}
struct CountingSystem;
#[global_allocator]
static ALLOCATOR: CountingSystem = CountingSystem;
fn note_allocation(bytes: usize) {
    let _ = COUNTING.try_with(|active| {
        if active.get() {
            let _ = ALLOCATIONS.try_with(|slot| {
                let mut stats = slot.get();
                stats.calls = stats.calls.saturating_add(1);
                stats.requested_bytes = stats.requested_bytes.saturating_add(bytes);
                stats.max_request = stats.max_request.max(bytes);
                stats.live_requested_bytes = stats.live_requested_bytes.saturating_add(bytes);
                stats.peak_requested_bytes =
                    stats.peak_requested_bytes.max(stats.live_requested_bytes);
                slot.set(stats);
            });
        }
    });
}
fn note_deallocation(bytes: usize) {
    let _ = COUNTING.try_with(|active| {
        if active.get() {
            let _ = ALLOCATIONS.try_with(|slot| {
                let mut stats = slot.get();
                stats.unmatched_deallocation_bytes = stats
                    .unmatched_deallocation_bytes
                    .saturating_add(bytes.saturating_sub(stats.live_requested_bytes));
                stats.live_requested_bytes = stats.live_requested_bytes.saturating_sub(bytes);
                slot.set(stats);
            });
        }
    });
}
// Peak accounting uses requested Layout sizes, with old and new realloc blocks
// overlapping conservatively. Test closures keep pre-existing owners alive and
// drop all new owners before the probe ends; this is not process memory or RSS.
// The allocator forwards every allocation unchanged. Per-thread counters cover
// only the synchronous tested call, excluding fixture creation/test reporting.
unsafe impl GlobalAlloc for CountingSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_allocation(layout.size());
        let value = unsafe { System.alloc(layout) };
        if value.is_null() {
            note_deallocation(layout.size());
        }
        value
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note_allocation(layout.size());
        let value = unsafe { System.alloc_zeroed(layout) };
        if value.is_null() {
            note_deallocation(layout.size());
        }
        value
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note_deallocation(layout.size());
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        note_allocation(size);
        let value = unsafe { System.realloc(ptr, layout, size) };
        note_deallocation(if value.is_null() { size } else { layout.size() });
        value
    }
}
pub(crate) fn count_allocations<T>(run: impl FnOnce() -> T) -> (T, AllocationStats) {
    assert!(!COUNTING.with(Cell::get), "allocation probes cannot nest");
    ALLOCATIONS.with(|slot| slot.set(AllocationStats::default()));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            COUNTING.with(|active| active.set(false));
        }
    }
    let reset = Reset;
    COUNTING.with(|active| active.set(true));
    let value = run();
    COUNTING.with(|active| active.set(false));
    let stats = ALLOCATIONS.with(Cell::get);
    drop(reset);
    (value, stats)
}
