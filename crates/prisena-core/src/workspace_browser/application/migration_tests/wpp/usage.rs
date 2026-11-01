//! Whole-process resource usage from libSystem, without a dependency:
//! `getrusage(2)` for CPU, maximum RSS and context switches, and
//! `proc_pid_rusage(3)` (`RUSAGE_INFO_V4`) for wakeups and the physical
//! footprint that Activity Monitor reports. Both layouts are public SDK ABI.
use serde_json::{Value, json};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Timeval {
    seconds: i64,
    microseconds: i32,
}

/// `struct rusage`; the 13 longs after `ru_maxrss` end with `ru_nvcsw` and
/// `ru_nivcsw`. Same shape as the Local Driver test's declaration, so the
/// two extern declarations of `getrusage` agree structurally.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rusage {
    user: Timeval,
    system: Timeval,
    max_rss: i64,
    remaining: [i64; 13],
}

const VOLUNTARY_SWITCHES: usize = 11;
const INVOLUNTARY_SWITCHES: usize = 12;

/// `struct rusage_info_v4`: a 16-byte UUID followed by 35 `uint64_t` fields.
#[allow(dead_code)]
#[repr(C)]
#[derive(Clone, Copy)]
struct RusageInfoV4 {
    uuid: [u8; 16],
    values: [u64; 35],
}

const PKG_IDLE_WAKEUPS: usize = 2;
const INTERRUPT_WAKEUPS: usize = 3;
const RESIDENT_SIZE: usize = 6;
const PHYS_FOOTPRINT: usize = 7;
const LIFETIME_MAX_PHYS_FOOTPRINT: usize = 28;

unsafe extern "C" {
    fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut RusageInfoV4) -> i32;
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Usage {
    pub cpu_user_us: u64,
    pub cpu_system_us: u64,
    pub max_rss_bytes: u64,
    pub voluntary_switches: u64,
    pub involuntary_switches: u64,
    pub pkg_idle_wakeups: u64,
    pub interrupt_wakeups: u64,
    pub resident_bytes: u64,
    pub footprint_bytes: u64,
    pub lifetime_max_footprint_bytes: u64,
}

impl Usage {
    pub fn now() -> Self {
        let mut usage = Rusage::default();
        // SAFETY: RUSAGE_SELF (0) writes exactly one `struct rusage`.
        assert_eq!(unsafe { getrusage(0, &mut usage) }, 0);
        let mut info = RusageInfoV4 {
            uuid: [0; 16],
            values: [0; 35],
        };
        // SAFETY: flavor 4 writes exactly one `struct rusage_info_v4`.
        let written = unsafe { proc_pid_rusage(std::process::id() as i32, 4, &mut info) };
        assert_eq!(written, 0, "proc_pid_rusage");
        let micros = |t: Timeval| t.seconds as u64 * 1_000_000 + t.microseconds as u64;
        Self {
            cpu_user_us: micros(usage.user),
            cpu_system_us: micros(usage.system),
            max_rss_bytes: usage.max_rss as u64,
            voluntary_switches: usage.remaining[VOLUNTARY_SWITCHES] as u64,
            involuntary_switches: usage.remaining[INVOLUNTARY_SWITCHES] as u64,
            pkg_idle_wakeups: info.values[PKG_IDLE_WAKEUPS],
            interrupt_wakeups: info.values[INTERRUPT_WAKEUPS],
            resident_bytes: info.values[RESIDENT_SIZE],
            footprint_bytes: info.values[PHYS_FOOTPRINT],
            lifetime_max_footprint_bytes: info.values[LIFETIME_MAX_PHYS_FOOTPRINT],
        }
    }

    /// Interval counters since `earlier`, plus this snapshot's peaks.
    pub fn since(&self, earlier: &Self, seconds: f64) -> Value {
        let cpu_us = (self.cpu_user_us + self.cpu_system_us)
            .saturating_sub(earlier.cpu_user_us + earlier.cpu_system_us);
        let rate = |now: u64, before: u64| now.saturating_sub(before) as f64 / seconds;
        json!({
            "seconds": seconds,
            "cpu_ms": cpu_us as f64 / 1000.0,
            "cpu_percent": cpu_us as f64 / 10_000.0 / seconds,
            "voluntary_switches_per_s": rate(self.voluntary_switches, earlier.voluntary_switches),
            "involuntary_switches_per_s": rate(self.involuntary_switches, earlier.involuntary_switches),
            "interrupt_wakeups_per_s": rate(self.interrupt_wakeups, earlier.interrupt_wakeups),
            "pkg_idle_wakeups_per_s": rate(self.pkg_idle_wakeups, earlier.pkg_idle_wakeups),
        })
    }

    pub fn peaks(&self) -> Value {
        json!({
            "max_rss_bytes": self.max_rss_bytes,
            "resident_bytes": self.resident_bytes,
            "footprint_bytes": self.footprint_bytes,
            "lifetime_max_footprint_bytes": self.lifetime_max_footprint_bytes,
        })
    }
}
