//! Independent requested-Layout meter for funded-control unit tests only.
//! Const TLS and fixed slots allocate nothing; unrelated threads are excluded.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Stats {
    pub calls: usize,
    pub requested: usize,
    pub system_frees: usize,
    pub live: usize,
    pub peak: usize,
    pub overflow: bool,
}
#[derive(Clone, Copy)]
struct Slot {
    pointer: usize,
    bytes: usize,
}
const EMPTY: Slot = Slot {
    pointer: 0,
    bytes: 0,
};
struct State {
    active: bool,
    stats: Stats,
    slots: [Slot; 256],
}
thread_local! {static STATE:RefCell<State>=const {RefCell::new(State {active:false,stats:Stats {calls:0,requested:0,system_frees:0,live:0,peak:0,overflow:false},slots:[EMPTY;256]})};}
struct Meter;
#[global_allocator]
static ALLOCATOR: Meter = Meter;
fn add(s: &mut State, p: usize, bytes: usize) {
    s.stats.calls += 1;
    s.stats.requested += bytes;
    s.stats.live += bytes;
    s.stats.peak = s.stats.peak.max(s.stats.live);
    if let Some(slot) = s.slots.iter_mut().find(|v| v.pointer == 0) {
        *slot = Slot { pointer: p, bytes };
    } else {
        s.stats.overflow = true;
    }
}
fn remove(s: &mut State, p: usize) {
    if let Some(slot) = s.slots.iter_mut().find(|v| v.pointer == p) {
        s.stats.live -= slot.bytes;
        *slot = EMPTY;
    }
}
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        let _ = STATE.try_with(|s| {
            let mut s = s.borrow_mut();
            if s.active && !p.is_null() {
                add(&mut s, p as usize, l.size());
            }
        });
        p
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(l) };
        let _ = STATE.try_with(|s| {
            let mut s = s.borrow_mut();
            if s.active && !p.is_null() {
                add(&mut s, p as usize, l.size());
            }
        });
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let tracked = STATE
            .try_with(|s| {
                let mut s = s.borrow_mut();
                let tracked = s.active && s.slots.iter().any(|slot| slot.pointer == p as usize);
                if s.active {
                    remove(&mut s, p as usize);
                }
                tracked
            })
            .unwrap_or(false);
        let observed = system_before_free(p as usize, l);
        unsafe { System.dealloc(p, l) };
        system_after_free(observed);
        // Counter observes only actual completed System frees of allocations
        // captured by this active test. It is never a production credit hook.
        if tracked {
            let _ = STATE.try_with(|s| {
                let mut s = s.borrow_mut();
                if s.active {
                    s.stats.system_frees += 1;
                }
            });
        }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let _ = STATE.try_with(|s| {
            let mut s = s.borrow_mut();
            if s.active {
                s.stats.peak = s.stats.peak.max(s.stats.live + n);
            }
        });
        let q = unsafe { System.realloc(p, l, n) };
        let _ = STATE.try_with(|s| {
            let mut s = s.borrow_mut();
            if s.active && !q.is_null() {
                remove(&mut s, p as usize);
                add(&mut s, q as usize, n);
            }
        });
        q
    }
}
pub(crate) fn measure<T>(f: impl FnOnce() -> T) -> (T, Stats) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        assert!(!s.active);
        s.slots = [EMPTY; 256];
        s.stats = Stats::default();
        s.active = true;
    });
    struct End;
    impl Drop for End {
        fn drop(&mut self) {
            STATE.with(|s| s.borrow_mut().active = false);
        }
    }
    let guard = End;
    let value = f();
    drop(guard);
    let stats = STATE.with(|s| s.borrow().stats);
    assert!(!stats.overflow);
    (value, stats)
}

/// Only for explicit current-thread tests; no spawned tasks/thread bootstrap is
/// attributed to the bounded source controls in this isolated channel probe.
pub(crate) async fn measure_async<T>(future: impl std::future::Future<Output = T>) -> (T, Stats) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        assert!(!s.active);
        s.slots = [EMPTY; 256];
        s.stats = Stats::default();
        s.active = true;
    });
    struct End;
    impl Drop for End {
        fn drop(&mut self) {
            STATE.with(|s| s.borrow_mut().active = false);
        }
    }
    let guard = End;
    let output = future.await;
    drop(guard);
    let stats = STATE.with(|s| s.borrow().stats);
    assert!(!stats.overflow);
    (output, stats)
}

/// Actual pointer liveness in the active fixed-slot allocation probe. Test-only
/// observation; no allocation and no production release/capture hook.
pub(crate) fn allocation_is_live(address: usize) -> bool {
    STATE.with(|state| {
        let state = state.borrow();
        state.active && state.slots.iter().any(|slot| slot.pointer == address)
    })
}

/// Exact post-System.free observations for native Session ownership tests.
/// Fixed TLS/generation slots; marks before System.dealloc never count as free.
#[derive(Clone, Copy)]
struct SystemWatchState {
    generation: u64,
    parts: [(usize, usize, usize); 3],
    freed: [bool; 3],
}
thread_local! {static SYSTEM_WATCH:RefCell<SystemWatchState>=const{RefCell::new(SystemWatchState{generation:0,parts:[(0,0,0);3],freed:[false;3]})};}
#[cfg(feature = "hdfs-reader-test-barriers")]
pub(crate) struct SystemWatch(u64);
#[cfg(feature = "hdfs-reader-test-barriers")]
pub(crate) fn watch_system_parts(parts: [(usize, Layout); 3]) -> SystemWatch {
    SYSTEM_WATCH.with(|state| {
        let mut state = state.borrow_mut();
        state.generation = state
            .generation
            .checked_add(1)
            .expect("test watch generation");
        state.parts = parts.map(|(pointer, layout)| (pointer, layout.size(), layout.align()));
        state.freed = [false; 3];
        SystemWatch(state.generation)
    })
}
fn system_before_free(pointer: usize, layout: Layout) -> (u64, [bool; 3]) {
    SYSTEM_WATCH
        .try_with(|state| {
            let state = state.borrow();
            (
                state.generation,
                state
                    .parts
                    .map(|part| part == (pointer, layout.size(), layout.align()) && pointer != 0),
            )
        })
        .unwrap_or((0, [false; 3]))
}
fn system_after_free(observed: (u64, [bool; 3])) {
    let _ = SYSTEM_WATCH.try_with(|state| {
        let mut state = state.borrow_mut();
        if state.generation == observed.0 {
            for (index, yes) in observed.1.into_iter().enumerate() {
                state.freed[index] |= yes;
            }
        }
    });
}
#[cfg(feature = "hdfs-reader-test-barriers")]
pub(crate) fn system_parts_freed() -> [bool; 3] {
    SYSTEM_WATCH.with(|state| state.borrow().freed)
}
#[cfg(feature = "hdfs-reader-test-barriers")]
impl Drop for SystemWatch {
    fn drop(&mut self) {
        SYSTEM_WATCH.with(|state| {
            let mut state = state.borrow_mut();
            if state.generation == self.0 {
                state.parts = [(0, 0, 0); 3];
                state.freed = [false; 3];
            }
        });
    }
}
