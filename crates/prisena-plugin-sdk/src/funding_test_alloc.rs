//! Independent requested-Layout meter for funded-control unit tests only.
//! Const TLS and fixed slots allocate nothing; unrelated threads are excluded.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Stats {
    pub calls: usize,
    pub requested: usize,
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
thread_local! {static STATE:RefCell<State>=const {RefCell::new(State {active:false,stats:Stats {calls:0,requested:0,live:0,peak:0,overflow:false},slots:[EMPTY;256]})};}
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
        let _ = STATE.try_with(|s| {
            let mut s = s.borrow_mut();
            if s.active {
                remove(&mut s, p as usize);
            }
        });
        unsafe { System.dealloc(p, l) }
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
