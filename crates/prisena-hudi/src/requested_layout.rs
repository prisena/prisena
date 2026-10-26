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
}

thread_local! {
    static PROFILE: Cell<Profile> = const { Cell::new(Profile {
        enabled: false, live: 0, peak: 0, requests: 0, reallocations: 0,
    }) };
}

fn allocated(bytes: usize) {
    let _ = PROFILE.try_with(|state| {
        let mut profile = state.get();
        if profile.enabled {
            profile.live = profile.live.saturating_add(bytes);
            profile.peak = profile.peak.max(profile.live);
            profile.requests = profile.requests.saturating_add(1);
            state.set(profile);
        }
    });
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
// sizes. It never allocates, logs or changes returned pointers/Layouts.
unsafe impl GlobalAlloc for ObservedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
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
        let replacement = unsafe { System.realloc(pointer, old, size) };
        if !replacement.is_null() {
            let _ = PROFILE.try_with(|state| {
                let mut profile = state.get();
                if profile.enabled {
                    profile.reallocations = profile.reallocations.saturating_add(1);
                    state.set(profile);
                }
            });
            released(old.size());
            allocated(size);
        }
        replacement
    }
}

#[global_allocator]
static ALLOCATOR: ObservedSystem = ObservedSystem;

pub(crate) fn measure<T>(action: impl FnOnce() -> T) -> (T, Profile) {
    PROFILE.with(|state| {
        assert!(
            !state.get().enabled,
            "requested-Layout observers cannot nest"
        );
        state.set(Profile {
            enabled: true,
            ..Profile::default()
        });
    });
    let value = action();
    let profile = PROFILE.with(|state| state.replace(Profile::default()));
    (value, profile)
}
