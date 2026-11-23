//! Process-wide allocation accounting for the measurements.
//!
//! The spike wraps the system allocator so every Rust allocation (including
//! those made inside russh, russh-sftp and openssh-sftp-client) is counted.
//! It records the live byte total, its peak and the largest single request.
//! The largest single request is the evidence for "bounded before
//! allocation": a client that reserves a server-declared length shows that
//! length here even when the operating system never commits the pages.
//! C allocations made by libssh2/OpenSSL use `malloc` directly and are not
//! visible here; the ssh2 lane relies on resident-set measurements instead.

#![allow(unsafe_code)] // GlobalAlloc is an unsafe trait; this is measurement-only.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};

pub struct Tracking;

static LIVE: AtomicU64 = AtomicU64::new(0);
static PEAK: AtomicU64 = AtomicU64::new(0);
static MAX_SINGLE: AtomicU64 = AtomicU64::new(0);
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);

fn note_alloc(size: u64) {
    ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    MAX_SINGLE.fetch_max(size, Ordering::Relaxed);
    let live = LIVE.fetch_add(size, Ordering::Relaxed) + size;
    PEAK.fetch_max(live, Ordering::Relaxed);
}

// SAFETY: every method forwards to `System` with the caller's layout and only
// updates relaxed counters; no allocation is made inside the allocator.
unsafe impl GlobalAlloc for Tracking {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded unchanged to the system allocator.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            note_alloc(layout.size() as u64);
        } else {
            MAX_SINGLE.fetch_max(layout.size() as u64, Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded unchanged to the system allocator.
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            note_alloc(layout.size() as u64);
        } else {
            MAX_SINGLE.fetch_max(layout.size() as u64, Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: forwarded unchanged to the system allocator.
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size() as u64, Ordering::Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: forwarded unchanged to the system allocator.
        let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
        MAX_SINGLE.fetch_max(new_size as u64, Ordering::Relaxed);
        if !new_ptr.is_null() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            let old = layout.size() as u64;
            let new = new_size as u64;
            if new >= old {
                let live = LIVE.fetch_add(new - old, Ordering::Relaxed) + (new - old);
                PEAK.fetch_max(live, Ordering::Relaxed);
            } else {
                LIVE.fetch_sub(old - new, Ordering::Relaxed);
            }
        }
        new_ptr
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Snapshot {
    pub live_bytes: u64,
    pub peak_live_bytes: u64,
    pub max_single_request: u64,
    pub allocations: u64,
}

pub fn snapshot() -> Snapshot {
    Snapshot {
        live_bytes: LIVE.load(Ordering::Relaxed),
        peak_live_bytes: PEAK.load(Ordering::Relaxed),
        max_single_request: MAX_SINGLE.load(Ordering::Relaxed),
        allocations: ALLOCATIONS.load(Ordering::Relaxed),
    }
}

/// Restart peak and largest-request tracking from the current live total.
pub fn reset_peaks() {
    let live = LIVE.load(Ordering::Relaxed);
    PEAK.store(live, Ordering::Relaxed);
    MAX_SINGLE.store(0, Ordering::Relaxed);
}

impl Snapshot {
    pub fn to_json(self) -> serde_json::Value {
        serde_json::json!({
            "liveBytes": self.live_bytes,
            "peakLiveBytes": self.peak_live_bytes,
            "maxSingleRequestBytes": self.max_single_request,
            "allocations": self.allocations,
        })
    }
}
