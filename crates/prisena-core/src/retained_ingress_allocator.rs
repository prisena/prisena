//! Test-only System oracle for the exact paid Host ingress Box. Never product
//! accounting, an allocator/RSS bound, or a substitute for a native free proof.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
struct ObservedSystem;
#[global_allocator]
static ALLOCATOR: ObservedSystem = ObservedSystem;
std::thread_local! {
    // Const, non-dropping TLS prevents allocations and cross-test noise.
    static ALLOCATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
pub(crate) fn allocations() -> usize {
    ALLOCATIONS.with(std::cell::Cell::get)
}
fn observe_allocation() {
    let _ = ALLOCATIONS.try_with(|counter| counter.set(counter.get().saturating_add(1)));
}
const WATCHES: usize = 4;
static POINTER: [AtomicUsize; WATCHES] = [const { AtomicUsize::new(0) }; WATCHES];
static SIZE: [AtomicUsize; WATCHES] = [const { AtomicUsize::new(0) }; WATCHES];
static ALIGN: [AtomicUsize; WATCHES] = [const { AtomicUsize::new(0) }; WATCHES];
static FREED: [AtomicBool; WATCHES] = [const { AtomicBool::new(false) }; WATCHES];
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
pub(crate) fn watch(pointer: usize, layout: Layout) {
    watch_all(&[(pointer, layout)]);
}
pub(crate) fn watch_all(actual: &[(usize, Layout)]) {
    assert!(!actual.is_empty() && actual.len() <= WATCHES);
    assert_eq!(ACTIVE.load(Ordering::SeqCst), 0);
    for (index, (pointer, layout)) in actual.iter().copied().enumerate() {
        assert_ne!(pointer, 0);
        assert_eq!(POINTER[index].load(Ordering::SeqCst), 0);
        FREED[index].store(false, Ordering::SeqCst);
        SIZE[index].store(layout.size(), Ordering::SeqCst);
        ALIGN[index].store(layout.align(), Ordering::SeqCst);
        POINTER[index].store(pointer, Ordering::SeqCst);
    }
    ACTIVE.store(actual.len(), Ordering::SeqCst);
}
pub(crate) fn watched_allocation_freed() -> bool {
    let count = ACTIVE.load(Ordering::SeqCst);
    count > 0
        && FREED[..count]
            .iter()
            .all(|freed| freed.load(Ordering::SeqCst))
}
pub(crate) fn clear() {
    let count = ACTIVE.swap(0, Ordering::SeqCst);
    assert!(count > 0);
    for index in 0..count {
        assert_eq!(POINTER[index].load(Ordering::SeqCst), 0);
        assert!(FREED[index].swap(false, Ordering::SeqCst));
    }
}
// SAFETY: every operation forwards the exact pointer/layout to System. This
// observer uses only nonallocating atomics/const TLS and never unwinds in allocator code.
unsafe impl GlobalAlloc for ObservedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        observe_allocation();
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        observe_allocation();
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        observe_allocation();
        unsafe { System.realloc(pointer, layout, size) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // Capture and consume the exact allocation identity BEFORE free. A
        // concurrent allocation can immediately reuse pointer after System
        // returns; it cannot claim this already consumed watch afterward.
        let count = ACTIVE.load(Ordering::SeqCst);
        let captured: [bool; WATCHES] = std::array::from_fn(|index| {
            index < count
                && layout.size() == SIZE[index].load(Ordering::SeqCst)
                && layout.align() == ALIGN[index].load(Ordering::SeqCst)
                && POINTER[index]
                    .compare_exchange(pointer as usize, 0, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
        });
        unsafe {
            System.dealloc(pointer, layout);
        }
        for (index, captured) in captured.into_iter().enumerate() {
            if captured {
                FREED[index].store(true, Ordering::SeqCst);
            }
        }
    }
}
