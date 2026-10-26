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
    // Parallel fixed TLS avoids padding each 24-byte Request to 32 bytes.
    // Every initialized record writes its domain before count is published.
    static REQUEST_DOMAINS: RefCell<[u8; MAX_REQUESTS]> = const { RefCell::new([3; MAX_REQUESTS]) };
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
                    let domain_recorded = REQUEST_DOMAINS
                        .try_with(|domains| {
                            if let Ok(mut domains) = domains.try_borrow_mut() {
                                domains[count] = request_constructor_domain();
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);
                    if !domain_recorded {
                        log.overflow = true;
                        return;
                    }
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
fn request_constructor_domain() -> u8 {
    #[cfg(feature = "plugin-delta")]
    if CONSTRUCTOR_ACTIVE.try_with(Cell::get).unwrap_or(false) {
        return CONSTRUCTOR_DOMAIN.try_with(Cell::get).unwrap_or(3);
    }
    3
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
    REQUEST_DOMAINS.with(|_| {});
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
/// Inspect fixed TLS after capture stops; return only the original value.
/// No observer body is constructed/cloned/returned on the caller's stack.
/// The parallel domain slice covers exactly the current initialized records.
pub(super) fn capture_inspect<R>(
    run: impl FnOnce() -> R,
    inspect: impl FnOnce(&R, &Trace, &[u8]),
) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ENABLED.with(|v| v.set(false));
        }
    }
    ENABLED.with(|v| assert!(!v.get(), "nested requested-Layout capture"));
    REQUEST_DOMAINS.with(|_| {});
    LOG.with(|log| {
        let mut log = log.borrow_mut();
        log.count = 0;
        log.bytes = 0;
        log.overflow = false;
    });
    ENABLED.with(|v| v.set(true));
    let reset = Reset;
    let value = run();
    drop(reset);
    LOG.with(|log| {
        let log = log.borrow();
        assert!(
            !log.overflow,
            "requested-Layout trace overflow, proof unavailable"
        );
        REQUEST_DOMAINS.with(|domains| inspect(&value, &log, &domains.borrow()[..log.count]));
    });
    value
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
    fn reset(&mut self) {
        self.family_count = 0;
        self.requests = 0;
        self.requested_bytes = 0;
        self.overflow = false;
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
    #[cfg(feature = "plugin-delta")]
    note_constructor(layout);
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

/// Post-capture borrowed family inspection, without a by-value array result.
pub(super) fn capture_families_inspect<R>(
    run: impl FnOnce() -> R,
    inspect: impl FnOnce(&R, &FamilyTrace),
) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            FAMILY_ENABLED.with(|v| v.set(false));
        }
    }
    FAMILY_ENABLED.with(|v| assert!(!v.get(), "nested Layout-family capture"));
    LOG.with(|_| {});
    REQUEST_DOMAINS.with(|_| {});
    FAMILY_LOG.with(|v| v.borrow_mut().reset());
    FAMILY_FAULT.with(|v| v.set(false));
    FAMILY_ENABLED.with(|v| v.set(true));
    let reset = Reset;
    let value = run();
    drop(reset);
    FAMILY_LOG.with(|v| {
        let log = v.borrow();
        assert!(
            !log.overflow && !FAMILY_FAULT.with(Cell::get),
            "Layout-family observer overflow/reentrance; proof unavailable"
        );
        inspect(&value, &log);
    });
    value
}

/// Arm this same allocator after an external native constructor hook is set up.
/// This gate qualifies only the all-five Worker cohort, not Iceberg-only builds.
/// The caller must end on this thread before recording vectors or taking locks.
#[cfg(all(
    feature = "plugin-parquet",
    feature = "plugin-orc",
    feature = "plugin-avro",
    feature = "plugin-delta",
    feature = "plugin-iceberg",
    feature = "query"
))]
pub(in crate::host_query_tests) fn begin_external_constructor() {
    ENABLED.with(|v| assert!(!v.get(), "nested requested-Layout capture"));
    FAMILY_ENABLED.with(|v| assert!(!v.get(), "nested Layout-family capture"));
    CONSTRUCTOR_ACTIVE.with(|v| assert!(!v.get(), "nested direct-constructor observation"));
    // Initialize the fixed observer cells before arming the measured region.
    LOG.with(|_| {});
    REQUEST_DOMAINS.with(|_| {});
    FAMILY_LOG.with(|v| v.borrow_mut().reset());
    FAMILY_FAULT.with(|v| v.set(false));
    FAMILY_ENABLED.with(|v| v.set(true));
}

/// Stop before returning only scalars; no Trace clone or report allocation.
#[cfg(all(
    feature = "plugin-parquet",
    feature = "plugin-orc",
    feature = "plugin-avro",
    feature = "plugin-delta",
    feature = "plugin-iceberg",
    feature = "query"
))]
pub(in crate::host_query_tests) fn end_external_constructor() -> (usize, usize, bool) {
    let active = FAMILY_ENABLED.with(|v| v.replace(false));
    assert!(active, "external constructor observation was not active");
    FAMILY_LOG.with(|v| {
        let log = v.borrow();
        (
            log.requests,
            log.requested_bytes,
            log.overflow || FAMILY_FAULT.with(Cell::get),
        )
    })
}

// Only the direct-constructor source qualification uses these three fixed
// domains. This is the SAME allocator, with no allocation/backtrace in callbacks.
// Domains are selected at the real native/core call boundaries, not by a
// whole-entry total minus SDK measurements.
#[cfg(feature = "plugin-delta")]
#[derive(Clone)]
pub(super) struct ConstructorTrace {
    pub constructor: FamilyTrace,
    pub sdk_original_p: FamilyTrace,
    pub fixed_arrow_handler: FamilyTrace,
}
#[cfg(feature = "plugin-delta")]
impl ConstructorTrace {
    const fn empty() -> Self {
        Self {
            constructor: FamilyTrace::empty(),
            sdk_original_p: FamilyTrace::empty(),
            fixed_arrow_handler: FamilyTrace::empty(),
        }
    }
}
#[cfg(feature = "plugin-delta")]
thread_local! {
    static CONSTRUCTOR_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static CONSTRUCTOR_DOMAIN: Cell<u8> = const { Cell::new(0) };
    static CONSTRUCTOR_LOG: RefCell<ConstructorTrace> = const { RefCell::new(ConstructorTrace::empty()) };
    static CONSTRUCTOR_FAULT: Cell<bool> = const { Cell::new(false) };
}
#[cfg(feature = "plugin-delta")]
fn note_constructor(layout: Layout) {
    let _ = CONSTRUCTOR_ACTIVE.try_with(|active| {
        if !active.get() {
            return;
        }
        let recorded = CONSTRUCTOR_DOMAIN.try_with(|domain| {
            CONSTRUCTOR_LOG.try_with(|log| {
                if let Ok(mut log) = log.try_borrow_mut() {
                    match domain.get() {
                        0 => log.constructor.note(layout),
                        1 => log.sdk_original_p.note(layout),
                        2 => log.fixed_arrow_handler.note(layout),
                        _ => {
                            let _ = CONSTRUCTOR_FAULT.try_with(|v| v.set(true));
                        }
                    }
                } else {
                    let _ = CONSTRUCTOR_FAULT.try_with(|v| v.set(true));
                }
            })
        });
        if !matches!(recorded, Ok(Ok(()))) {
            let _ = CONSTRUCTOR_FAULT.try_with(|v| v.set(true));
        }
    });
}
#[cfg(feature = "plugin-delta")]
pub(super) fn constructor_domain(
    event: prisena_plugin_delta::logical_component_fixture::ConstructorAllocationEvent,
) {
    use prisena_plugin_delta::logical_component_fixture::ConstructorAllocationEvent as Event;
    if !CONSTRUCTOR_ACTIVE.with(Cell::get) {
        return;
    }
    let (expected, next) = match event {
        Event::EnterSdkOriginalP => (0, 1),
        Event::LeaveSdkOriginalP => (1, 0),
        Event::EnterFixedArrowHandler => (0, 2),
        Event::LeaveFixedArrowHandler => (2, 0),
        Event::ProviderCreated => {
            // A named C boundary changes no allocator domain and grants no
            // credit. SDK/Arrow entry/exit requests remain independently paid.
            CONSTRUCTOR_DOMAIN.with(|domain| {
                if domain.get() != 0 {
                    CONSTRUCTOR_FAULT.with(|v| v.set(true));
                }
            });
            return;
        }
    };
    CONSTRUCTOR_DOMAIN.with(|domain| {
        if domain.get() != expected {
            CONSTRUCTOR_FAULT.with(|v| v.set(true));
        }
        domain.set(next);
    });
}
#[cfg(feature = "plugin-delta")]
pub(super) fn capture_constructor_inspect<R>(
    run: impl FnOnce() -> R,
    inspect: impl FnOnce(&R, &ConstructorTrace),
) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            CONSTRUCTOR_ACTIVE.with(|v| v.set(false));
        }
    }
    CONSTRUCTOR_ACTIVE.with(|v| assert!(!v.get(), "nested direct-constructor observation"));
    FAMILY_ENABLED.with(|v| assert!(!v.get(), "whole-entry family trace cannot attribute C"));
    // Initialize every fixed observer TLS cell before arming any domain.
    // The nested exact-request observer therefore adds no cold setup to C.
    LOG.with(|_| {});
    REQUEST_DOMAINS.with(|_| {});
    CONSTRUCTOR_LOG.with(|v| {
        let mut log = v.borrow_mut();
        log.constructor.reset();
        log.sdk_original_p.reset();
        log.fixed_arrow_handler.reset();
    });
    CONSTRUCTOR_FAULT.with(|v| v.set(false));
    CONSTRUCTOR_DOMAIN.with(|v| v.set(0));
    CONSTRUCTOR_ACTIVE.with(|v| v.set(true));
    let reset = Reset;
    let result = run();
    drop(reset);
    CONSTRUCTOR_LOG.with(|v| {
        let recorded = v.borrow();
        assert!(
            !CONSTRUCTOR_FAULT.with(Cell::get)
                && CONSTRUCTOR_DOMAIN.with(Cell::get) == 0
                && !recorded.constructor.overflow
                && !recorded.sdk_original_p.overflow
                && !recorded.fixed_arrow_handler.overflow,
            "source allocation attribution overflow/reentrance/unbalanced scope; proof unavailable"
        );
        inspect(&result, &recorded);
    });
    result
}
