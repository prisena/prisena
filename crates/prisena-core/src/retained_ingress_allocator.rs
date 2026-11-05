//! Test-only System oracle for the exact paid Host ingress Box. Never product
//! accounting, an allocator/RSS bound, or a substitute for a native free proof.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
struct ObservedSystem;
#[global_allocator]
static ALLOCATOR: ObservedSystem = ObservedSystem;
static POINTER: AtomicUsize = AtomicUsize::new(0);
static SIZE: AtomicUsize = AtomicUsize::new(0);
static ALIGN: AtomicUsize = AtomicUsize::new(0);
static FREED: AtomicBool = AtomicBool::new(false);

pub(crate) fn watch(pointer: usize, layout: Layout) {
    assert_ne!(pointer, 0);
    assert_eq!(POINTER.load(Ordering::SeqCst), 0);
    FREED.store(false, Ordering::SeqCst);
    SIZE.store(layout.size(), Ordering::SeqCst);
    ALIGN.store(layout.align(), Ordering::SeqCst);
    POINTER.store(pointer, Ordering::SeqCst);
}
pub(crate) fn watched_allocation_freed() -> bool {
    FREED.load(Ordering::SeqCst)
}
pub(crate) fn clear() {
    assert_eq!(POINTER.load(Ordering::SeqCst), 0);
    assert!(FREED.swap(false, Ordering::SeqCst));
}
// SAFETY: every operation forwards the exact pointer/layout to System. This
// observer uses only nonallocating atomics and never unwinds in allocator code.
unsafe impl GlobalAlloc for ObservedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        unsafe { System.realloc(pointer, layout, size) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // Capture and consume the exact allocation identity BEFORE free. A
        // concurrent allocation can immediately reuse pointer after System
        // returns; it cannot claim this already consumed watch afterward.
        let watched = layout.size() == SIZE.load(Ordering::SeqCst)
            && layout.align() == ALIGN.load(Ordering::SeqCst)
            && POINTER
                .compare_exchange(pointer as usize, 0, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok();
        unsafe {
            System.dealloc(pointer, layout);
        }
        if watched {
            FREED.store(true, Ordering::SeqCst);
        }
    }
}
