//! Test-only fixed TLS requested-Layout trace; never a production allocator.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};

const MAX_REQUESTS: usize = 4096;
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Request {
    pub address: usize,
    pub size: usize,
    pub align: usize,
}
#[derive(Clone, Debug)]
pub(super) struct Trace {
    pub requests: [Request; MAX_REQUESTS],
    pub count: usize,
    pub bytes: usize,
    pub overflow: bool,
}
impl Trace {
    const fn empty() -> Self {
        Self {
            requests: [Request {
                address: 0,
                size: 0,
                align: 0,
            }; MAX_REQUESTS],
            count: 0,
            bytes: 0,
            overflow: false,
        }
    }
    pub(super) fn matching(&self, layout: Layout) -> usize {
        self.requests[..self.count]
            .iter()
            .filter(|r| r.size == layout.size() && r.align == layout.align())
            .count()
    }
    pub(super) fn unique_address(&self, layout: Layout) -> Option<usize> {
        let mut matches = self.requests[..self.count]
            .iter()
            .filter(|r| r.size == layout.size() && r.align == layout.align());
        let first = matches.next()?.address;
        matches.next().is_none().then_some(first)
    }
}
thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static LOG: RefCell<Trace> = const { RefCell::new(Trace::empty()) };
    static WATCH: Cell<[usize; 2]> = const { Cell::new([0; 2]) };
    static FREED: Cell<[bool; 2]> = const { Cell::new([false; 2]) };
}
struct Allocator;
fn note(pointer: *mut u8, layout: Layout) {
    if pointer.is_null() {
        return;
    }
    note_family(layout);
    let _ = ENABLED.try_with(|enabled| {
        if enabled.get() {
            let _ = LOG.try_with(|log| {
                if let Ok(mut log) = log.try_borrow_mut() {
                    let count = log.count;
                    if count == MAX_REQUESTS {
                        log.overflow = true;
                        return;
                    }
                    log.requests[count] = Request {
                        address: pointer as usize,
                        size: layout.size(),
                        align: layout.align(),
                    };
                    log.count += 1;
                    match log.bytes.checked_add(layout.size()) {
                        Some(bytes) => log.bytes = bytes,
                        None => log.overflow = true,
                    }
                }
            });
        }
    });
}
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        note(pointer, layout);
        pointer
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        note(pointer, layout);
        pointer
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let next = unsafe { System.realloc(pointer, layout, size) };
        if let Ok(next_layout) = Layout::from_size_align(size, layout.align()) {
            note(next, next_layout);
        }
        next
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        let _ = WATCH.try_with(|watch| {
            let addresses = watch.get();
            let _ = FREED.try_with(|freed| {
                let mut seen = freed.get();
                for i in 0..2 {
                    if addresses[i] == pointer as usize {
                        seen[i] = true;
                    }
                }
                freed.set(seen);
            });
        });
        unsafe { System.dealloc(pointer, layout) };
    }
}
#[global_allocator]
static ALLOCATOR: Allocator = Allocator;

pub(super) fn capture<R>(run: impl FnOnce() -> R) -> (R, Trace) {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            ENABLED.with(|enabled| enabled.set(self.0));
        }
    }
    // Fixed TLS owns all observer storage; it does not allocate in the region.
    LOG.with(|log| *log.borrow_mut() = Trace::empty());
    let old = ENABLED.with(|enabled| enabled.replace(true));
    let reset = Reset(old);
    let value = run();
    drop(reset);
    let log = LOG.with(|log| log.borrow().clone());
    assert!(
        !log.overflow,
        "requested-Layout trace overflow, proof unavailable"
    );
    (value, log)
}
pub(super) fn watch(addresses: [usize; 2]) {
    WATCH.with(|v| v.set(addresses));
    FREED.with(|v| v.set([false; 2]));
}
pub(super) fn watched_freed() -> [bool; 2] {
    FREED.with(Cell::get)
}
pub(super) fn clear_watch() {
    WATCH.with(|v| v.set([0; 2]));
}

// Fixed observer storage for high-cardinality real source tests. This is the
// SAME existing allocator, not another allocator/pool or native authority.
const MAX_LAYOUT_FAMILIES: usize = 512;
#[derive(Clone, Copy, Debug)]
pub(super) struct LayoutFamily {
    pub size: usize,
    pub align: usize,
    pub count: usize,
}
#[derive(Clone, Debug)]
pub(super) struct FamilyTrace {
    pub families: [LayoutFamily; MAX_LAYOUT_FAMILIES],
    pub family_count: usize,
    pub requests: usize,
    pub requested_bytes: usize,
    pub overflow: bool,
}
impl FamilyTrace {
    const fn empty() -> Self {
        Self {
            families: [LayoutFamily {
                size: 0,
                align: 0,
                count: 0,
            }; MAX_LAYOUT_FAMILIES],
            family_count: 0,
            requests: 0,
            requested_bytes: 0,
            overflow: false,
        }
    }
    fn note(&mut self, layout: Layout) {
        let Some(requests) = self.requests.checked_add(1) else {
            self.overflow = true;
            return;
        };
        let Some(bytes) = self.requested_bytes.checked_add(layout.size()) else {
            self.overflow = true;
            return;
        };
        self.requests = requests;
        self.requested_bytes = bytes;
        if let Some(f) = self.families[..self.family_count]
            .iter_mut()
            .find(|f| f.size == layout.size() && f.align == layout.align())
        {
            if let Some(n) = f.count.checked_add(1) {
                f.count = n
            } else {
                self.overflow = true
            }
        } else if self.family_count < MAX_LAYOUT_FAMILIES {
            self.families[self.family_count] = LayoutFamily {
                size: layout.size(),
                align: layout.align(),
                count: 1,
            };
            self.family_count += 1;
        } else {
            self.overflow = true;
        }
    }
    pub(super) fn matching(&self, layout: Layout) -> usize {
        self.families[..self.family_count]
            .iter()
            .find(|f| f.size == layout.size() && f.align == layout.align())
            .map_or(0, |f| f.count)
    }
}
thread_local! {
    static FAMILY_ENABLED:Cell<bool>=const { Cell::new(false) };
    static FAMILY_LOG:RefCell<FamilyTrace>=const { RefCell::new(FamilyTrace::empty()) };
    static FAMILY_FAULT:Cell<bool>=const { Cell::new(false) };
}
fn note_family(layout: Layout) {
    let _ = FAMILY_ENABLED.try_with(|enabled| {
        if !enabled.get() {
            return;
        }
        let logged = FAMILY_LOG.try_with(|log| {
            if let Ok(mut log) = log.try_borrow_mut() {
                log.note(layout)
            } else {
                let _ = FAMILY_FAULT.try_with(|fault| fault.set(true));
            }
        });
        if logged.is_err() {
            let _ = FAMILY_FAULT.try_with(|fault| fault.set(true));
        }
    });
}
pub(super) fn capture_families<R>(run: impl FnOnce() -> R) -> (R, FamilyTrace) {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            FAMILY_ENABLED.with(|enabled| enabled.set(self.0));
        }
    }
    // Do not nest this observer; no silent per-request truncation is allowed.
    FAMILY_ENABLED.with(|v| assert!(!v.get(), "nested Layout-family capture"));
    FAMILY_LOG.with(|log| *log.borrow_mut() = FamilyTrace::empty());
    FAMILY_FAULT.with(|fault| fault.set(false));
    let old = FAMILY_ENABLED.with(|enabled| enabled.replace(true));
    let reset = Reset(old);
    let value = run();
    drop(reset);
    let log = FAMILY_LOG.with(|log| log.borrow().clone());
    assert!(
        !log.overflow && !FAMILY_FAULT.with(Cell::get),
        "Layout-family observer overflow/reentrance; proof unavailable"
    );
    (value, log)
}
