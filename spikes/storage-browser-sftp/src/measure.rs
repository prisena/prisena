//! Client-side resource observations: resident set, descriptors, threads,
//! tokio tasks and wall time. Each measured scenario runs in its own process,
//! so `ru_maxrss` is that scenario's peak.

#![allow(unsafe_code)] // getrusage is a plain libc call; measurement-only.

use std::time::Instant;

use crate::alloc_track;

/// Peak resident set size of this process in bytes (macOS reports bytes).
pub fn max_rss_bytes() -> u64 {
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: `usage` is a valid, writable rusage for the duration of the call.
    let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    if rc != 0 {
        return 0;
    }
    let raw = usage.ru_maxrss as u64;
    if cfg!(target_os = "macos") {
        raw
    } else {
        raw * 1024
    }
}

/// User + system CPU seconds consumed by this process so far.
#[cfg_attr(not(feature = "ssh2-candidate"), allow(dead_code))]
pub fn cpu_seconds() -> f64 {
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: `usage` is a valid, writable rusage for the duration of the call.
    let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    if rc != 0 {
        return 0.0;
    }
    let t = |tv: libc::timeval| tv.tv_sec as f64 + tv.tv_usec as f64 / 1e6;
    t(usage.ru_utime) + t(usage.ru_stime)
}

/// Current resident set size in bytes, read through `ps` to avoid more FFI.
pub fn current_rss_bytes() -> u64 {
    let pid = std::process::id().to_string();
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &pid])
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .trim()
            .parse::<u64>()
            .map(|kib| kib * 1024)
            .unwrap_or(0),
        Err(_) => 0,
    }
}

/// Open descriptors of this process (entries of /dev/fd minus the one used to list it).
pub fn open_fds() -> u64 {
    match std::fs::read_dir("/dev/fd") {
        Ok(rd) => (rd.count() as u64).saturating_sub(1),
        Err(_) => 0,
    }
}

/// Operating-system threads of this process.
pub fn os_threads() -> u64 {
    let pid = std::process::id().to_string();
    let out = std::process::Command::new("ps")
        .args(["-M", "-p", &pid])
        .output();
    match out {
        Ok(o) => (String::from_utf8_lossy(&o.stdout).lines().count() as u64).saturating_sub(1),
        Err(_) => 0,
    }
}

pub fn tokio_alive_tasks() -> Option<u64> {
    tokio::runtime::Handle::try_current()
        .ok()
        .map(|h| h.metrics().num_alive_tasks() as u64)
}

/// A point-in-time view of client resources.
pub fn resources() -> serde_json::Value {
    serde_json::json!({
        "openFds": open_fds(),
        "osThreads": os_threads(),
        "tokioAliveTasks": tokio_alive_tasks(),
        "currentRssBytes": current_rss_bytes(),
        "maxRssBytes": max_rss_bytes(),
        "rustAlloc": alloc_track::snapshot().to_json(),
    })
}

pub struct Stopwatch(Instant);

impl Stopwatch {
    pub fn start() -> Self {
        Self(Instant::now())
    }
    pub fn ms(&self) -> f64 {
        self.0.elapsed().as_secs_f64() * 1000.0
    }
}
