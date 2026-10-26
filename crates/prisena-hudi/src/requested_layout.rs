// Shared test-only requested-Layout observer extracted unchanged from properties tests.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Profile {
    enabled: bool,
    pub live: usize,
    pub peak: usize,
    pub requests: usize,
    pub reallocations: usize,
    pub requested: usize,
    fail_at: usize,
}

thread_local! {
    static PROFILE: Cell<Profile> = const { Cell::new(Profile {
        enabled: false, live: 0, peak: 0, requests: 0, reallocations: 0, requested:0, fail_at:0,
    }) };
}

fn allocated(bytes: usize) {
    let _ = PROFILE.try_with(|state| {
        let mut profile = state.get();
        if profile.enabled {
            profile.live = profile.live.saturating_add(bytes);
            profile.peak = profile.peak.max(profile.live);
            state.set(profile);
        }
    });
}

// Pre-observe the actual requested Layout, including failed reservations.
// Existing measure() selects fail_at=0 and keeps its original return contract.
fn request(bytes: usize, reallocation: bool) -> bool {
    PROFILE
        .try_with(|state| {
            let mut profile = state.get();
            if !profile.enabled {
                return false;
            }
            profile.requests = profile.requests.saturating_add(1);
            profile.requested = profile.requested.saturating_add(bytes);
            profile.peak = profile.peak.max(profile.live.saturating_add(bytes));
            profile.reallocations = profile
                .reallocations
                .saturating_add(usize::from(reallocation));
            let fail = profile.fail_at == profile.requests;
            state.set(profile);
            fail
        })
        .unwrap_or(false)
}

fn released(bytes: usize) {
    let _ = PROFILE.try_with(|state| {
        let mut profile = state.get();
        if profile.enabled {
            profile.live = profile.live.checked_sub(bytes).unwrap_or(usize::MAX);
            state.set(profile);
        }
    });
}

struct ObservedSystem;

// This test-only observer records the System allocator's requested Layout
// sizes. It never allocates/logs; the explicit failure mode returns null before
// the chosen reservation. The default mode delegates original pointers/Layouts.
unsafe impl GlobalAlloc for ObservedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if request(layout.size(), false) {
            return std::ptr::null_mut();
        }
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            allocated(layout.size());
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if request(layout.size(), false) {
            return std::ptr::null_mut();
        }
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            allocated(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        released(layout.size());
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, old: Layout, size: usize) -> *mut u8 {
        if request(size, true) {
            return std::ptr::null_mut();
        }
        let replacement = unsafe { System.realloc(pointer, old, size) };
        if !replacement.is_null() {
            released(old.size());
            allocated(size);
        }
        replacement
    }
}

#[global_allocator]
static ALLOCATOR: ObservedSystem = ObservedSystem;

pub(crate) fn measure<T>(action: impl FnOnce() -> T) -> (T, Profile) {
    measure_with_failure(0, action)
}

pub(crate) fn measure_with_failure<T>(fail_at: usize, action: impl FnOnce() -> T) -> (T, Profile) {
    PROFILE.with(|state| {
        assert!(
            !state.get().enabled,
            "requested-Layout observers cannot nest"
        );
        state.set(Profile {
            enabled: true,
            fail_at,
            ..Profile::default()
        });
    });
    let value = action();
    let profile = PROFILE.with(|state| state.replace(Profile::default()));
    (value, profile)
}
