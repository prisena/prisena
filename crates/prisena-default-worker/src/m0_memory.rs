use std::io::Write;

use prisena_default_worker::m0_usage::usage;

#[cfg(feature = "m0-counted")]
mod counted {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicUsize, Ordering};

    const DEFAULT_LIMIT: usize = 2 * 1024 * 1024 * 1024;
    static LIMIT: AtomicUsize = AtomicUsize::new(DEFAULT_LIMIT);
    static LIVE: AtomicUsize = AtomicUsize::new(0);
    static PEAK: AtomicUsize = AtomicUsize::new(0);
    static REQUESTED: AtomicUsize = AtomicUsize::new(0);
    static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

    struct Counting;

    #[global_allocator]
    static ALLOCATOR: Counting = Counting;

    fn reserve(bytes: usize) -> bool {
        let limit = LIMIT.load(Ordering::Relaxed);
        match LIVE.fetch_update(Ordering::AcqRel, Ordering::Relaxed, |live| {
            live.checked_add(bytes).filter(|next| *next <= limit)
        }) {
            Ok(previous) => {
                PEAK.fetch_max(previous + bytes, Ordering::Relaxed);
                true
            }
            Err(_) => false,
        }
    }

    fn finish(pointer: *mut u8, reserved: usize, requested: usize) -> *mut u8 {
        if pointer.is_null() {
            LIVE.fetch_sub(reserved, Ordering::AcqRel);
        } else {
            REQUESTED.fetch_add(requested, Ordering::Relaxed);
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        pointer
    }

    // SAFETY: all calls use the original pointer/Layout contract of System.
    // The additional failed-growth case preserves the old allocation.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            if !reserve(layout.size()) {
                return std::ptr::null_mut();
            }
            // SAFETY: the caller supplied a valid Layout.
            finish(
                unsafe { System.alloc(layout) },
                layout.size(),
                layout.size(),
            )
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            if !reserve(layout.size()) {
                return std::ptr::null_mut();
            }
            // SAFETY: the caller supplied a valid Layout.
            finish(
                unsafe { System.alloc_zeroed(layout) },
                layout.size(),
                layout.size(),
            )
        }

        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            // SAFETY: the caller owns this pointer with the supplied Layout.
            unsafe { System.dealloc(pointer, layout) };
            LIVE.fetch_sub(layout.size(), Ordering::AcqRel);
        }

        unsafe fn realloc(&self, pointer: *mut u8, old: Layout, new: usize) -> *mut u8 {
            let growth = new.saturating_sub(old.size());
            if growth != 0 && !reserve(growth) {
                return std::ptr::null_mut();
            }
            // SAFETY: same realloc arguments and ownership as GlobalAlloc.
            let changed = unsafe { System.realloc(pointer, old, new) };
            if !changed.is_null() && new < old.size() {
                LIVE.fetch_sub(old.size() - new, Ordering::AcqRel);
            }
            finish(changed, growth, new)
        }
    }

    pub(super) fn stats(start: bool) -> (usize, usize, usize, usize) {
        if start {
            PEAK.swap(0, Ordering::AcqRel);
        }
        let live = LIVE.load(Ordering::Acquire);
        if start {
            PEAK.fetch_max(live, Ordering::Relaxed);
        }
        (
            live,
            PEAK.load(Ordering::Acquire),
            REQUESTED.load(Ordering::Relaxed),
            ALLOCATIONS.load(Ordering::Relaxed),
        )
    }

    pub(super) fn configure() {
        if let Some(value) = option_env!("PRISENA_M0_HARD_LIMIT_BYTES") {
            let limit = value.parse::<usize>().expect("numeric M0 limit");
            assert!(limit > LIVE.load(Ordering::Acquire));
            LIMIT.store(limit, Ordering::Release);
        }
    }

    pub(super) fn check_limit() -> bool {
        let live = LIVE.load(Ordering::Acquire);
        LIMIT.store(live + 128, Ordering::Release);
        let small_layout = Layout::from_size_align(64, 8).unwrap();
        let excessive = Layout::from_size_align(256, 8).unwrap();
        // SAFETY: standalone probe allocations with valid Layouts. No
        // measured Worker runs on this code path.
        let rejected = unsafe { GlobalAlloc::alloc(&ALLOCATOR, excessive) };
        if !rejected.is_null() {
            unsafe { GlobalAlloc::dealloc(&ALLOCATOR, rejected, excessive) };
        }
        let small = unsafe { GlobalAlloc::alloc(&ALLOCATOR, small_layout) };
        if !small.is_null() {
            unsafe { GlobalAlloc::dealloc(&ALLOCATOR, small, small_layout) };
        }
        LIMIT.store(DEFAULT_LIMIT, Ordering::Release);
        rejected.is_null() && !small.is_null() && LIVE.load(Ordering::Acquire) == live
    }
}

fn stats(start: bool) -> (usize, usize, usize, usize) {
    #[cfg(feature = "m0-counted")]
    {
        counted::stats(start)
    }
    #[cfg(not(feature = "m0-counted"))]
    {
        let _ = start;
        (0, 0, 0, 0)
    }
}

pub(crate) fn install() {
    #[cfg(feature = "m0-counted")]
    counted::configure();
    prisena_format_worker_runtime::m0_probe::install(record);
}

#[cfg(feature = "m0-counted")]
pub(crate) fn check_limit() -> ! {
    let passed = counted::check_limit();
    println!("PRISENA_M0_ALLOCATOR_LIMIT passed={passed}");
    std::process::exit(i32::from(!passed));
}

fn ticks() -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: the timespec is writable and the clock is process-independent.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) } != 0 {
        return 0;
    }
    (time.tv_sec as u64) * 1_000_000_000 + time.tv_nsec as u64
}

fn record(label: &'static str, start: bool) {
    let (live, peak, requested, allocations) = stats(start);
    let pid = std::process::id();
    let tick = ticks();
    let Some(usage) = usage(pid as libc::pid_t) else {
        return;
    };
    // The inherited CLI stderr is a measurement channel for this spike.
    // Keep I/O and formatting outside GlobalAlloc. A closed sink is harmless.
    let _ = writeln!(
        std::io::stderr(),
        "PRISENA_M0 {label} {} {pid} {tick} {} {} {} {} {live} {peak} {requested} {allocations}",
        if start { "start" } else { "end" },
        usage.cpu_units,
        usage.footprint,
        usage.resident,
        usage.lifetime_max_footprint,
    );
}
