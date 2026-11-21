use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;

use prisena_worker_diagnostics::worker_memory::allocator::{release, reserve};

pub(super) struct CountedSystem;

unsafe impl GlobalAlloc for CountedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !reserve(layout.size()) {
            return null_mut();
        }
        let allocation = unsafe { System.alloc(layout) };
        if allocation.is_null() {
            release(layout.size());
        }
        allocation
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !reserve(layout.size()) {
            return null_mut();
        }
        let allocation = unsafe { System.alloc_zeroed(layout) };
        if allocation.is_null() {
            release(layout.size());
        }
        allocation
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        release(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let growth = size.saturating_sub(layout.size());
        if growth != 0 && !reserve(growth) {
            return null_mut();
        }
        let allocation = unsafe { System.realloc(ptr, layout, size) };
        let refund = if allocation.is_null() {
            growth
        } else {
            layout.size().saturating_sub(size)
        };
        if refund != 0 {
            release(refund);
        }
        allocation
    }
}
