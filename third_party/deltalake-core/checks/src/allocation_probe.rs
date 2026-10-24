//! Current-thread requested allocator calls for synchronous control regressions.
//! Never an RSS or asynchronous runtime-wide allocation claim.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};
struct Probe;
thread_local! {
    static ENABLED:Cell<bool>=const{Cell::new(false)};
    static CALLS:Cell<usize>=const{Cell::new(0)};
}
fn record(layout: Layout) {
    let _ = TRACE.try_with(|trace| {
        if let Ok(mut value) = trace.try_borrow_mut()
            && value.active
        {
            value.push(layout);
        }
    });
    let _ = ENABLED.try_with(|enabled| {
        if enabled.get() {
            let _ = CALLS.try_with(|calls| calls.set(calls.get() + 1));
        }
    });
}
unsafe impl GlobalAlloc for Probe {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let value = unsafe { System.alloc(layout) };
        if !value.is_null() {
            record(layout);
        }
        value
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let value = unsafe { System.alloc_zeroed(layout) };
        if !value.is_null() {
            record(layout);
        }
        value
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let value = unsafe { System.realloc(p, layout, size) };
        if !value.is_null() {
            record(Layout::from_size_align(size, layout.align()).expect("System realloc Layout"));
        }
        value
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Probe = Probe;
pub(crate) fn calls<R>(run: impl FnOnce() -> R) -> (R, usize) {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            ENABLED.with(|enabled| enabled.set(self.0));
        }
    }
    CALLS.with(|calls| calls.set(0));
    let reset = Reset(ENABLED.with(|enabled| enabled.replace(true)));
    let output = run();
    drop(reset);
    (output, CALLS.with(Cell::get))
}

// Fixed, caller-owned current-thread recording. No Vec/backtrace/logger or
// allocator reentry runs while armed. Overflow is a test failure, never truncation.
const TRACE_REQUESTS: usize = 4096;
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Request {
    pub size: usize,
    pub align: usize,
}
#[derive(Clone, Copy)]
pub(crate) struct Trace {
    active: bool,
    pub count: usize,
    pub overflow: bool,
    pub requests: [Request; TRACE_REQUESTS],
}
impl std::fmt::Debug for Trace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RequestedLayoutTrace")
            .field("count", &self.count)
            .field("overflow", &self.overflow)
            .field(
                "requests",
                &&self.requests[..self.count.min(TRACE_REQUESTS)],
            )
            .finish()
    }
}
impl Trace {
    const fn new() -> Self {
        Self {
            active: false,
            count: 0,
            overflow: false,
            requests: [Request { size: 0, align: 0 }; TRACE_REQUESTS],
        }
    }
    fn push(&mut self, layout: Layout) {
        if self.count == TRACE_REQUESTS {
            self.overflow = true;
        } else {
            self.requests[self.count] = Request {
                size: layout.size(),
                align: layout.align(),
            };
            self.count += 1;
        }
    }
    pub fn count_layout(&self, size: usize, align: usize) -> usize {
        self.requests[..self.count]
            .iter()
            .filter(|r| r.size == size && r.align == align)
            .count()
    }
}
thread_local! { static TRACE:RefCell<Trace> = const {RefCell::new(Trace::new())}; }
pub(crate) fn begin_trace() {
    TRACE.with(|trace| {
        let mut current = trace.borrow_mut();
        assert!(!current.active, "nested allocator phase");
        let mut value = Trace::new();
        value.active = true;
        *current = value;
    });
}
pub(crate) fn end_trace() -> Trace {
    TRACE.with(|trace| {
        let mut current = trace.borrow_mut();
        current.active = false;
        let value = *current;
        assert!(!value.overflow, "fixed requested-Layout recorder overflow");
        value
    })
}
pub(crate) fn cancel_trace() {
    let _ = TRACE.try_with(|trace| {
        if let Ok(mut current) = trace.try_borrow_mut() {
            current.active = false;
        }
    });
}
