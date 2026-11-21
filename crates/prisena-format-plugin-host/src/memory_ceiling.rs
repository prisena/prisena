//! The Host's observations and stop decision for one opted-in launch.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};

use prisena_format_plugin_contract::worker_memory::{
    WorkerMemoryCeilingV1, WorkerMemoryLimitSource, WorkerMemoryReadingV1,
};
use prisena_worker_diagnostics::worker_memory::{WorkerMemoryRecord, process_rusage};

use crate::scratch_directory::ScratchDirectory;
use crate::worker_log::WorkerExit;

#[derive(Clone, Copy, Eq, PartialEq)]
enum WatchdogStop {
    Unrequested,
    SignalRequested,
    FootprintStop,
    OtherExit,
}

pub(crate) struct MemoryCeiling {
    policy: WorkerMemoryCeilingV1,
    record: WorkerMemoryRecord,
    footprint_peak: AtomicU64,
    watchdog: Mutex<WatchdogStop>,
    watchdog_settled: Condvar,
}

impl MemoryCeiling {
    pub(crate) fn create(
        policy: WorkerMemoryCeilingV1,
        scratch: &ScratchDirectory,
    ) -> io::Result<(Self, File)> {
        let dir = scratch.descriptor().as_raw_fd();
        let name = c"worker-memory";
        let fd = unsafe {
            libc::openat(
                dir,
                name.as_ptr(),
                libc::O_RDWR | libc::O_CLOEXEC | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW,
                0o600,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let file = unsafe { File::from_raw_fd(fd) };
        if unsafe { libc::unlinkat(dir, name.as_ptr(), 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
        file.set_len(WorkerMemoryRecord::BYTES)?;
        // The unlinked file has just been sized and cleared. The Host and
        // its paired child use it exclusively through the atomic mapping.
        let record = unsafe { WorkerMemoryRecord::map(&file) }?;
        Ok((
            Self {
                policy,
                record,
                footprint_peak: AtomicU64::new(0),
                watchdog: Mutex::new(WatchdogStop::Unrequested),
                watchdog_settled: Condvar::new(),
            },
            file,
        ))
    }

    pub(crate) fn sample_exceeds_trigger(&self, pid: libc::pid_t) -> bool {
        let Some(usage) = process_rusage(pid) else {
            return false;
        };
        self.footprint_peak.fetch_max(
            usage
                .ri_phys_footprint
                .max(usage.ri_lifetime_max_phys_footprint),
            Ordering::Relaxed,
        );
        usage.ri_phys_footprint > self.policy.footprint_trigger_bytes()
    }

    pub(crate) fn request_watchdog_stop(&self, signal: impl FnOnce() -> bool) {
        let mut watchdog = self.watchdog.lock().unwrap_or_else(|e| e.into_inner());
        if *watchdog == WatchdogStop::Unrequested && !self.record.rust_limit_recorded() && signal()
        {
            *watchdog = WatchdogStop::SignalRequested;
        }
    }

    pub(crate) fn watchdog_pending(&self) -> bool {
        *self.watchdog.lock().unwrap_or_else(|e| e.into_inner()) == WatchdogStop::SignalRequested
    }

    pub(crate) fn retiring(&self) -> bool {
        self.record.rust_limit_recorded()
            || matches!(
                *self.watchdog.lock().unwrap_or_else(|e| e.into_inner()),
                WatchdogStop::SignalRequested | WatchdogStop::FootprintStop
            )
    }

    pub(crate) fn observe_exit(&self, exit: Option<WorkerExit>) {
        let mut watchdog = self.watchdog.lock().unwrap_or_else(|e| e.into_inner());
        if *watchdog == WatchdogStop::SignalRequested {
            *watchdog = if exit == Some(WorkerExit::Signal(libc::SIGKILL)) {
                WatchdogStop::FootprintStop
            } else {
                WatchdogStop::OtherExit
            };
            self.watchdog_settled.notify_all();
        }
    }

    /// Business callers may observe EOF before the reaper sees the exit.
    /// Only the pressured epoch's loss classification waits for that decision.
    pub(crate) fn confirmed_cause(&self) -> Option<WorkerMemoryLimitSource> {
        let watchdog = self.watchdog.lock().unwrap_or_else(|e| e.into_inner());
        let watchdog = self
            .watchdog_settled
            .wait_while(watchdog, |stop| *stop == WatchdogStop::SignalRequested)
            .unwrap_or_else(|e| e.into_inner());
        self.cause_for(*watchdog)
    }

    pub(crate) fn cause(&self) -> Option<WorkerMemoryLimitSource> {
        self.cause_for(*self.watchdog.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn cause_for(&self, watchdog: WatchdogStop) -> Option<WorkerMemoryLimitSource> {
        match watchdog {
            WatchdogStop::SignalRequested => None,
            WatchdogStop::FootprintStop => Some(WorkerMemoryLimitSource::PhysicalFootprint),
            WatchdogStop::Unrequested | WatchdogStop::OtherExit => self
                .record
                .rust_limit_recorded()
                .then_some(WorkerMemoryLimitSource::RustRequests),
        }
    }

    pub(crate) fn reading(&self) -> WorkerMemoryReadingV1 {
        let footprint_peak = self.footprint_peak.load(Ordering::Relaxed);
        WorkerMemoryReadingV1 {
            rust_request_limit_bytes: self.policy.rust_request_limit_bytes(),
            rust_request_peak_bytes: self.record.rust_peak_bytes(),
            footprint_trigger_bytes: self.policy.footprint_trigger_bytes(),
            footprint_peak_bytes: (footprint_peak != 0).then_some(footprint_peak),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watchdog_cause_requires_the_wait_status_of_the_owned_child() {
        let scratch = ScratchDirectory::create().unwrap();
        for (observed_exit, expected) in [
            (Some(WorkerExit::Status(0)), None),
            (Some(WorkerExit::Signal(libc::SIGABRT)), None),
            (None, None),
            (
                Some(WorkerExit::Signal(libc::SIGKILL)),
                Some(WorkerMemoryLimitSource::PhysicalFootprint),
            ),
        ] {
            let (ceiling, _) =
                MemoryCeiling::create(WorkerMemoryCeilingV1::DeltaDevelopment, &scratch).unwrap();
            ceiling.request_watchdog_stop(|| true);
            assert!(ceiling.retiring());
            assert!(ceiling.watchdog_pending());
            assert_eq!(ceiling.cause(), None);
            ceiling.observe_exit(observed_exit);
            assert!(!ceiling.watchdog_pending());
            assert_eq!(ceiling.confirmed_cause(), expected);
        }
    }
}
