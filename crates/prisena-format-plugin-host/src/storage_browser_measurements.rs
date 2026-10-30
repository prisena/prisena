//! Opt-in benchmark instrumentation, absent from default production builds.
//! Counts calls issued by our code, not hidden libc/std read-ahead syscalls.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
static ENABLED: AtomicBool = AtomicBool::new(false);
static COUNTS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
#[derive(Clone, Copy)]
pub enum Operation {
    DirectoryOpen,
    ReadCall,
    Entry,
    Stat,
    VolumeQuery,
    TypeQuery,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Snapshot {
    pub directory_opens: u64,
    pub read_calls: u64,
    pub entries: u64,
    pub stat_calls: u64,
    pub volume_queries: u64,
    pub type_queries: u64,
}
pub fn record(operation: Operation) {
    if ENABLED.load(Ordering::Relaxed) {
        COUNTS[operation as usize].fetch_add(1, Ordering::Relaxed);
    }
}
pub fn start() {
    ENABLED.store(false, Ordering::SeqCst);
    for counter in &COUNTS {
        counter.store(0, Ordering::Relaxed);
    }
    ENABLED.store(true, Ordering::SeqCst);
}
pub fn finish() -> Snapshot {
    ENABLED.store(false, Ordering::SeqCst);
    let values = COUNTS
        .each_ref()
        .map(|counter| counter.load(Ordering::Relaxed));
    Snapshot {
        directory_opens: values[0],
        read_calls: values[1],
        entries: values[2],
        stat_calls: values[3],
        volume_queries: values[4],
        type_queries: values[5],
    }
}
