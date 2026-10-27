//! One test-only System allocator for native component witnesses. Fixed TLS
//! records requested Layouts of fresh allocations in a synchronous region;
//! pre-existing payloads, other threads, allocator metadata and RSS are outside
//! this observer. Every retained alias must be dropped inside a measured region
//! when asserting its live total. Overflow/reentrance makes proof unavailable.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};
use std::fmt;

const CAPACITY: usize = 2048;
#[derive(Clone, Copy)]
pub(crate) struct Request {
    pub address: usize,
    pub size: usize,
    pub align: usize,
    pub live: bool,
}
impl Request {
    const EMPTY: Self = Self {
        address: 0,
        size: 0,
        align: 0,
        live: false,
    };
}
#[derive(Clone)]
pub(crate) struct Trace {
    pub requests: [Request; CAPACITY],
    pub count: usize,
    pub requested: usize,
    pub live: usize,
    pub peak: usize,
    pub freed: usize,
    fault: bool,
}
impl fmt::Debug for Trace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestedLayouts")
            .field("count", &self.count)
            .field("requested", &self.requested)
            .field("live", &self.live)
            .field("peak", &self.peak)
            .field("freed", &self.freed)
            .field("fault", &self.fault)
            .finish()
    }
}
impl Trace {
    const fn empty() -> Self {
        Self {
            requests: [Request::EMPTY; CAPACITY],
            count: 0,
            requested: 0,
            live: 0,
            peak: 0,
            freed: 0,
            fault: false,
        }
    }
    fn allocated(&mut self, pointer: *mut u8, layout: Layout) {
        if pointer.is_null() {
            return;
        }
        if self.count == CAPACITY {
            self.fault = true;
            return;
        }
        let Some(requested) = self.requested.checked_add(layout.size()) else {
            self.fault = true;
            return;
        };
        let Some(live) = self.live.checked_add(layout.size()) else {
            self.fault = true;
            return;
        };
        self.requests[self.count] = Request {
            address: pointer as usize,
            size: layout.size(),
            align: layout.align(),
            live: true,
        };
        self.count += 1;
        self.requested = requested;
        self.live = live;
        self.peak = self.peak.max(live);
    }
    fn released_at(&mut self, index: usize, layout: Layout) {
        let request = &mut self.requests[index];
        if request.size != layout.size() || request.align != layout.align() {
            self.fault = true;
            return;
        }
        request.live = false;
        let Some(live) = self.live.checked_sub(request.size) else {
            self.fault = true;
            return;
        };
        let Some(freed) = self.freed.checked_add(request.size) else {
            self.fault = true;
            return;
        };
        self.live = live;
        self.freed = freed;
    }
    fn position(&self, pointer: *mut u8) -> Option<usize> {
        self.requests[..self.count]
            .iter()
            .position(|r| r.live && r.address == pointer as usize)
    }
    pub(crate) fn matching(&self, layout: Layout) -> usize {
        self.requests[..self.count]
            .iter()
            .filter(|r| r.size == layout.size() && r.align == layout.align())
            .count()
    }
}
thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static REQUESTS: Cell<usize> = const { Cell::new(0) };
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static LOG: RefCell<Trace> = const { RefCell::new(Trace::empty()) };
    static REENTRANT: Cell<bool> = const { Cell::new(false) };
}
fn note_count() {
    if COUNTING.try_with(Cell::get).unwrap_or(false) {
        let _ = REQUESTS.try_with(|n| n.set(n.get().saturating_add(1)));
    }
}
fn with_trace(run: impl FnOnce(&mut Trace)) {
    if !ENABLED.try_with(Cell::get).unwrap_or(false) {
        return;
    }
    let _ = LOG.try_with(|log| {
        if let Ok(mut log) = log.try_borrow_mut() {
            run(&mut log);
        } else {
            let _ = REENTRANT.try_with(|v| v.set(true));
        }
    });
}
struct Allocator;
#[global_allocator]
static ALLOCATOR: Allocator = Allocator;
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_count();
        let pointer = unsafe { System.alloc(layout) };
        with_trace(|log| log.allocated(pointer, layout));
        pointer
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note_count();
        let pointer = unsafe { System.alloc_zeroed(layout) };
        with_trace(|log| log.allocated(pointer, layout));
        pointer
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        with_trace(|log| {
            if let Some(index) = log.position(pointer) {
                log.released_at(index, layout);
            }
        });
        unsafe { System.dealloc(pointer, layout) };
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        note_count();
        let next = unsafe { System.realloc(pointer, layout, size) };
        if !next.is_null() {
            with_trace(|log| {
                let old = log.position(pointer);
                match Layout::from_size_align(size, layout.align()) {
                    Ok(new_layout) => log.allocated(next, new_layout),
                    Err(_) => log.fault = true,
                }
                // Conservatively count both old and new requested blocks at
                // the realloc peak, including an in-place reallocation.
                if let Some(index) = old {
                    log.released_at(index, layout);
                }
            });
        }
        next
    }
}
/// Preserve the existing successful-binding audit's allocation-count witness.
pub(crate) fn measured<R>(run: impl FnOnce() -> R) -> (R, usize) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            COUNTING.with(|v| v.set(false));
        }
    }
    COUNTING.with(|v| assert!(!v.get(), "nested allocation count"));
    REQUESTS.with(|v| v.set(0));
    COUNTING.with(|v| v.set(true));
    let reset = Reset;
    let result = run();
    drop(reset);
    (result, REQUESTS.with(Cell::get))
}
pub(crate) fn capture<R>(run: impl FnOnce() -> R) -> (R, Trace) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ENABLED.with(|v| v.set(false));
        }
    }
    ENABLED.with(|v| assert!(!v.get(), "nested requested Layout capture"));
    LOG.with(|v| *v.borrow_mut() = Trace::empty());
    REENTRANT.with(|v| v.set(false));
    ENABLED.with(|v| v.set(true));
    let reset = Reset;
    let result = run();
    drop(reset);
    let trace = LOG.with(|v| v.borrow().clone());
    assert!(
        !trace.fault && !REENTRANT.with(Cell::get),
        "requested Layout observation unavailable: {trace:?}"
    );
    (result, trace)
}
/// Test-induced panic formatting belongs to the test harness. Restore the
/// source region BEFORE unwinding its paid containers, so their frees count.
pub(crate) fn test_framework<R>(run: impl FnOnce() -> R) -> R {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            ENABLED.with(|v| v.set(self.0));
        }
    }
    let reset = Reset(ENABLED.with(|v| v.replace(false)));
    let value = run();
    drop(reset);
    value
}

pub(crate) fn live_bytes() -> usize {
    assert!(
        ENABLED.with(Cell::get),
        "live snapshot requires its original region"
    );
    LOG.with(|v| v.borrow().live)
}
