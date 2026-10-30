//! Only the opt-in core test executable uses this allocator. Each measurement
//! runs in a fresh child process, with its HTTP fixture in the parent process.
//! Bytes are live Rust allocation requests, excluding malloc overhead, direct
//! C allocations, mappings and stacks; they are neither RSS nor reservations.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
struct Measured;
#[global_allocator]
static ALLOCATOR: Measured = Measured;
fn add(bytes: usize) {
    let live = LIVE
        .fetch_add(bytes, Ordering::SeqCst)
        .saturating_add(bytes);
    PEAK.fetch_max(live, Ordering::SeqCst);
}
// SAFETY: every operation delegates the caller's layout/pointer unchanged to
// System. Accounting uses nonallocating atomics and cannot unwind or recurse.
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
        LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
        unsafe {
            System.dealloc(pointer, layout);
        }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let resized = unsafe { System.realloc(pointer, layout, new_size) };
        if !resized.is_null() {
            if new_size >= layout.size() {
                add(new_size - layout.size());
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::SeqCst);
            }
        }
        resized
    }
}
pub(crate) fn start() -> usize {
    let baseline = LIVE.load(Ordering::SeqCst);
    PEAK.store(baseline, Ordering::SeqCst);
    baseline
}
pub(crate) fn peak() -> usize {
    PEAK.load(Ordering::SeqCst)
}
