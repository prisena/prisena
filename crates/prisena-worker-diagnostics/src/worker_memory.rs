//! The single fatal record of a supervised Worker, backed by an unnamed
//! file shared only by that Worker and its Host.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};

const RUST_LIMIT_RECORD: u64 = u64::from_le_bytes(*b"RUSTMEM1");

#[repr(C)]
struct MemoryRecord {
    rust_limit: AtomicU64,
    rust_peak: AtomicU64,
}

pub struct WorkerMemoryRecord(NonNull<MemoryRecord>);

// The two aligned words are only accessed atomically. The owned mapping
// stays live for every borrow, including concurrent readers on the Host.
unsafe impl Send for WorkerMemoryRecord {}
unsafe impl Sync for WorkerMemoryRecord {}

impl WorkerMemoryRecord {
    pub const BYTES: u64 = size_of::<MemoryRecord>() as u64;

    /// Map the private, unlinked record created by the Host.
    ///
    /// # Safety
    /// The file starts zero-filled and never changes length. The two peers
    /// read and write its contents exclusively through these atomic fields.
    pub unsafe fn map(file: &File) -> io::Result<Self> {
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.nlink() != 0 || metadata.len() != Self::BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid Worker memory record descriptor",
            ));
        }
        let mapped = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size_of::<MemoryRecord>(),
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if mapped == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let Some(mapped) = NonNull::new(mapped.cast()) else {
            unsafe { libc::munmap(mapped, size_of::<MemoryRecord>()) };
            return Err(io::Error::other("null Worker memory record mapping"));
        };
        let record = Self(mapped);
        // Touch the record during admission, independent of allocator refusal.
        let _ = record.rust_limit_recorded();
        Ok(record)
    }

    fn state(&self) -> &MemoryRecord {
        unsafe { self.0.as_ref() }
    }

    pub fn record_rust_limit(&self) {
        self.state()
            .rust_limit
            .store(RUST_LIMIT_RECORD, Ordering::Release);
    }

    pub fn rust_limit_recorded(&self) -> bool {
        self.state().rust_limit.load(Ordering::Acquire) == RUST_LIMIT_RECORD
    }

    pub fn record_rust_peak(&self, bytes: u64) {
        let peak = &self.state().rust_peak;
        if bytes > peak.load(Ordering::Relaxed) {
            peak.fetch_max(bytes, Ordering::Relaxed);
        }
    }

    pub fn rust_peak_bytes(&self) -> Option<u64> {
        let bytes = self.state().rust_peak.load(Ordering::Relaxed);
        (bytes != 0).then_some(bytes)
    }
}

impl Drop for WorkerMemoryRecord {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.0.as_ptr().cast(), size_of::<MemoryRecord>()) };
    }
}

/// Observe a live process before the caller releases its PID ownership.
/// The caller must bind the reading to its own supervised process identity.
#[cfg(target_os = "macos")]
pub fn process_rusage(pid: libc::pid_t) -> Option<libc::rusage_info_v4> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    let result =
        unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, usage.as_mut_ptr().cast()) };
    (result == 0).then(|| unsafe { usage.assume_init() })
}

/// Engine-free allocator accounting shared by the bin's GlobalAlloc and the
/// runtime's one native startup admission. A single word serializes the
/// epoch's accounting choice with reservations made during bootstrap.
pub mod allocator {
    use std::ptr::null_mut;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use prisena_format_plugin_contract::worker_memory::WorkerMemoryCeilingV1;

    use super::WorkerMemoryRecord;

    const ARMED: usize = 1 << (usize::BITS - 1);
    const DISABLED: usize = ARMED >> 1;
    const USED: usize = DISABLED - 1;
    const LIMIT: usize =
        WorkerMemoryCeilingV1::DeltaDevelopment.rust_request_limit_bytes() as usize;
    const SOFT_LIMIT: usize =
        WorkerMemoryCeilingV1::DeltaDevelopment.rust_request_soft_limit_bytes() as usize;

    struct Account {
        outstanding: AtomicUsize,
        record: OnceLock<WorkerMemoryRecord>,
    }

    impl Account {
        const fn new() -> Self {
            Self {
                outstanding: AtomicUsize::new(0),
                record: OnceLock::new(),
            }
        }

        fn arm(&self, record: WorkerMemoryRecord) -> bool {
            if self.record.set(record).is_err() {
                return false;
            }
            let Ok(used) =
                self.outstanding
                    .fetch_update(Ordering::AcqRel, Ordering::Relaxed, |value| {
                        (value < DISABLED).then_some(value | ARMED)
                    })
            else {
                return false;
            };
            if let Some(record) = self.record.get() {
                record.record_rust_peak(used as u64);
                if used > LIMIT {
                    record.record_rust_limit();
                }
            }
            true
        }

        fn disable(&self) -> bool {
            self.outstanding
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                    (value & ARMED == 0).then_some(DISABLED)
                })
                .is_ok()
        }

        fn active(&self) -> bool {
            self.outstanding.load(Ordering::Acquire) & ARMED != 0
        }

        #[inline]
        fn soft_limit_reached(&self) -> bool {
            let value = self.outstanding.load(Ordering::Relaxed);
            value & ARMED != 0 && value & USED >= SOFT_LIMIT
        }

        fn reserve(&self, bytes: usize) -> bool {
            let mut value = self.outstanding.load(Ordering::Relaxed);
            loop {
                if value == DISABLED {
                    return true;
                }
                let armed = value & ARMED != 0;
                let limit = if armed { LIMIT } else { USED };
                let Some(used) = (value & USED)
                    .checked_add(bytes)
                    .filter(|used| *used <= limit)
                else {
                    if armed
                        && self.active()
                        && let Some(record) = self.record.get()
                    {
                        // Publish before every null return. Concurrent
                        // declining callers write the same fixed record.
                        record.record_rust_limit();
                    }
                    return false;
                };
                match self.outstanding.compare_exchange_weak(
                    value,
                    (value & ARMED) | used,
                    if armed {
                        Ordering::Acquire
                    } else {
                        Ordering::Relaxed
                    },
                    Ordering::Relaxed,
                ) {
                    Ok(_) => {
                        if armed && let Some(record) = self.record.get() {
                            record.record_rust_peak(used as u64);
                        }
                        return true;
                    }
                    Err(actual) => value = actual,
                }
            }
        }

        #[inline]
        fn allocate(&self, bytes: usize, backing: impl FnOnce() -> *mut u8) -> *mut u8 {
            if !self.reserve(bytes) {
                return null_mut();
            }
            let allocation = backing();
            if allocation.is_null() {
                self.release(bytes);
            }
            allocation
        }

        #[inline]
        fn release(&self, bytes: usize) {
            let mut value = self.outstanding.load(Ordering::Relaxed);
            loop {
                if value == DISABLED {
                    return;
                }
                if value & ARMED != 0 {
                    // An armed account keeps counting for the epoch.
                    self.outstanding.fetch_sub(bytes, Ordering::Relaxed);
                    return;
                }
                match self.outstanding.compare_exchange_weak(
                    value,
                    value - bytes,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => return,
                    Err(actual) => value = actual,
                }
            }
        }
    }

    static ACCOUNT: Account = Account::new();

    /// Called once before any Job can be accepted. The binary has counted
    /// its Rust bootstrap requests from the start of the process.
    pub fn arm(record: WorkerMemoryRecord) -> bool {
        ACCOUNT.arm(record)
    }

    /// Called at startup when the Host admits the Worker without a ceiling.
    /// Unset epochs discard the bootstrap count and use the backing allocator.
    pub fn disable() -> bool {
        ACCOUNT.disable()
    }

    pub fn active() -> bool {
        ACCOUNT.active()
    }

    /// Observe the Worker-wide outstanding Rust requests at a work checkpoint.
    #[inline]
    pub fn soft_limit_reached() -> bool {
        ACCOUNT.soft_limit_reached()
    }

    pub fn limit_refused() -> bool {
        ACCOUNT
            .record
            .get()
            .is_some_and(WorkerMemoryRecord::rust_limit_recorded)
    }

    #[inline]
    pub fn allocate(bytes: usize, backing: impl FnOnce() -> *mut u8) -> *mut u8 {
        ACCOUNT.allocate(bytes, backing)
    }

    #[inline]
    pub fn release(bytes: usize) {
        ACCOUNT.release(bytes);
    }

    #[cfg(test)]
    mod tests {
        use std::cell::Cell;
        use std::fs::OpenOptions;
        use std::sync::mpsc;
        use std::time::Duration;

        use super::*;

        #[test]
        fn fatal_refusal_does_not_call_the_backing_allocator_or_wait_for_the_reader() {
            let filename = std::env::temp_dir().join(format!(
                "prisena-memory-account-test-{}",
                std::process::id()
            ));
            let file = OpenOptions::new()
                .create_new(true)
                .read(true)
                .write(true)
                .open(&filename)
                .unwrap();
            std::fs::remove_file(filename).unwrap();
            file.set_len(WorkerMemoryRecord::BYTES).unwrap();
            // Each peer owns its mapping. The receiver deliberately makes
            // no reads until the allocator has completed its refusal.
            let receiver = unsafe { WorkerMemoryRecord::map(&file) }.unwrap();
            let publisher = unsafe { WorkerMemoryRecord::map(&file) }.unwrap();
            let account = Account::new();
            assert!(account.reserve(LIMIT - 16));
            assert!(account.arm(publisher));
            assert!(account.reserve(16));
            assert!(!receiver.rust_limit_recorded());

            let (finished, wait) = mpsc::sync_channel(1);
            let thread = std::thread::spawn(move || {
                let calls = Cell::new(0);
                let refused = account
                    .allocate(1, || {
                        calls.set(calls.get() + 1);
                        null_mut()
                    })
                    .is_null();
                let charged = account.outstanding.load(Ordering::Relaxed) & USED;
                finished.send((refused, calls.get(), charged)).unwrap();
            });
            assert_eq!(
                wait.recv_timeout(Duration::from_secs(2)).unwrap(),
                (true, 0, LIMIT)
            );
            assert!(receiver.rust_limit_recorded());
            assert_eq!(receiver.rust_peak_bytes(), Some(LIMIT as u64));
            thread.join().unwrap();
        }

        #[test]
        fn a_failed_backing_allocation_refunds_its_reserved_growth() {
            let account = Account::new();
            account.reserve(33);
            assert!(account.allocate(27, null_mut).is_null());
            assert_eq!(account.outstanding.load(Ordering::Relaxed), 33);
            account.release(33);
            assert_eq!(account.outstanding.load(Ordering::Relaxed), 0);
        }

        #[test]
        fn disabling_discards_bootstrap_charges_and_leaves_backing_requests_unrestricted() {
            let account = Account::new();
            assert!(account.reserve(33));
            let bootstrap = account.allocate(27, || {
                assert!(account.disable());
                null_mut()
            });
            assert!(bootstrap.is_null());
            account.release(33);

            let mut backing = 0_u8;
            let allocation = account.allocate(LIMIT + 1, || &raw mut backing);
            assert_eq!(allocation, &raw mut backing);
            account.release(LIMIT + 1);
            assert!(!account.active());
            assert_eq!(account.outstanding.load(Ordering::Relaxed), DISABLED);
        }

        #[test]
        fn soft_limit_observes_current_requests_only_in_an_armed_epoch() {
            let account = Account::new();
            assert!(account.reserve(SOFT_LIMIT - 1));
            assert!(!account.soft_limit_reached());
            account.outstanding.fetch_or(ARMED, Ordering::Relaxed);
            assert!(!account.soft_limit_reached());
            assert!(account.reserve(1));
            assert!(account.soft_limit_reached());
            account.release(1);
            assert!(!account.soft_limit_reached());

            let unconfigured = Account::new();
            assert!(unconfigured.reserve(SOFT_LIMIT));
            assert!(!unconfigured.soft_limit_reached());
            assert!(unconfigured.disable());
            assert!(!unconfigured.soft_limit_reached());
        }
    }
}
