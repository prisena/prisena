use std::alloc::{GlobalAlloc, Layout, System};

use prisena_worker_diagnostics::worker_memory::allocator::{allocate, release};

pub(super) struct CountedSystem;

unsafe impl GlobalAlloc for CountedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        allocate(layout.size(), || unsafe { System.alloc(layout) })
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        allocate(layout.size(), || unsafe { System.alloc_zeroed(layout) })
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        release(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let growth = size.saturating_sub(layout.size());
        if growth > 0 {
            return allocate(growth, || unsafe { System.realloc(ptr, layout, size) });
        }
        let allocation = unsafe { System.realloc(ptr, layout, size) };
        if !allocation.is_null() && size < layout.size() {
            release(layout.size() - size);
        }
        allocation
    }
}
