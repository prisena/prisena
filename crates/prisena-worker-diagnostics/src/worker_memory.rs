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
/// runtime's one native startup admission. A single word serializes arming
/// with outstanding reservations made by earlier bootstrap allocations.
pub mod allocator {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use prisena_format_plugin_contract::worker_memory::WorkerMemoryCeilingV1;

    use super::WorkerMemoryRecord;

    const ARMED: usize = 1 << (usize::BITS - 1);
    const USED: usize = ARMED - 1;
    const LIMIT: usize =
        WorkerMemoryCeilingV1::DeltaDevelopment.rust_request_limit_bytes() as usize;

    struct Account(AtomicUsize);

    impl Account {
        fn arm(&self) -> usize {
            self.0.fetch_or(ARMED, Ordering::AcqRel) & USED
        }

        fn reserve(&self, bytes: usize) -> Option<(bool, usize)> {
            let mut value = self.0.load(Ordering::Relaxed);
            loop {
                let armed = value & ARMED != 0;
                let used = (value & USED).checked_add(bytes)?;
                if used > if armed { LIMIT } else { USED } {
                    return None;
                }
                match self.0.compare_exchange_weak(
                    value,
                    (value & ARMED) | used,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => return Some((armed, used)),
                    Err(actual) => value = actual,
                }
            }
        }

        fn release(&self, bytes: usize) {
            self.0.fetch_sub(bytes, Ordering::Relaxed);
        }
    }

    static ACCOUNT: Account = Account(AtomicUsize::new(0));
    static RECORD: OnceLock<WorkerMemoryRecord> = OnceLock::new();

    /// Called once before any Job can be accepted. The binary has counted
    /// its Rust bootstrap requests from the start of the process.
    pub fn arm(record: WorkerMemoryRecord) -> bool {
        if RECORD.set(record).is_err() {
            return false;
        }
        let used = ACCOUNT.arm();
        if let Some(record) = RECORD.get() {
            record.record_rust_peak(used as u64);
            if used > LIMIT {
                record.record_rust_limit();
            }
        }
        true
    }

    pub fn active() -> bool {
        ACCOUNT.0.load(Ordering::Acquire) & ARMED != 0
    }

    pub fn limit_refused() -> bool {
        RECORD
            .get()
            .is_some_and(WorkerMemoryRecord::rust_limit_recorded)
    }

    pub fn reserve(bytes: usize) -> bool {
        match ACCOUNT.reserve(bytes) {
            Some((armed, used)) => {
                if armed && let Some(record) = RECORD.get() {
                    record.record_rust_peak(used as u64);
                }
                true
            }
            None => {
                if active()
                    && let Some(record) = RECORD.get()
                {
                    // Every rejecting caller publishes the same fixed word
                    // before returning null, including in a concurrent abort.
                    record.record_rust_limit();
                }
                false
            }
        }
    }

    pub fn release(bytes: usize) {
        ACCOUNT.release(bytes);
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn charges_bootstrap_and_refuses_growth_without_changing_the_counter() {
            let account = Account(AtomicUsize::new(0));
            assert_eq!(account.reserve(LIMIT - 10), Some((false, LIMIT - 10)));
            assert_eq!(account.arm(), LIMIT - 10);
            assert_eq!(account.reserve(10), Some((true, LIMIT)));
            assert_eq!(account.reserve(1), None);
            assert_eq!(account.reserve(usize::MAX), None);
            assert_eq!(account.0.load(Ordering::Relaxed), ARMED | LIMIT);
            account.release(10);
            assert_eq!(account.reserve(10), Some((true, LIMIT)));
        }
    }
}
