//! Resolved, caller-supplied policy. There are deliberately no D8 defaults.
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::contract::*;
use super::wire::*;

/// Original fixed lease/control header share; bounded copies and floor are separate.
pub(super) const LEASE_CONTROL_HEADER_BYTES: usize = 16 * 1024;

pub(crate) fn failure(code: BrowserErrorCode) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code,
        limiting_axis: None,
    }
}

pub(crate) fn limited(axis: BrowserLimitReason) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code: BrowserErrorCode::Limit,
        limiting_axis: Some(axis),
    }
}

pub(crate) fn issue(failure: BrowserFailure) -> BrowserIssue {
    BrowserIssue {
        qualification_reason: failure.qualification_reason,
        code: failure.code,
        recovery: failure.code.recovery(),
        message: format!("{:?}", failure.code),
    }
}

pub(crate) fn refusal(error: BrowserFailure) -> BrowserCommandRefusal {
    BrowserCommandRefusal::Unavailable {
        issue: issue(error),
    }
}

// A process-wide allocation domain: no historical map and no reuse on release.
static ID: AtomicU64 = AtomicU64::new(0);
pub(crate) fn next_id() -> Result<u64, BrowserFailure> {
    ID.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
        n.checked_add(1).filter(|n| *n <= MAX_BROWSER_SEQUENCE)
    })
    .map(|n| n + 1)
    .map_err(|_| limited(BrowserLimitReason::ResourceCapacity))
}

pub(crate) fn directory_epoch() -> Result<DirectoryBindingEpoch, BrowserFailure> {
    DirectoryBindingEpoch::after(next_id()? - 1)
        .ok_or_else(|| limited(BrowserLimitReason::DirectoryCapacity))
}

pub(crate) fn after(now: Tick, duration: Duration) -> Tick {
    Tick(
        now.0
            .saturating_add(u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)),
    )
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Policy {
    pub epoch: PolicyEpoch,
    pub projection: ProjectionLimits,
    pub locators: LocatorLimits,
    pub protocol: ProtocolInputLimits,
    pub slice: SliceLimits,
    pub cleanup: CleanupLimits,
    pub ipc: IpcLimits,
    pub queues: QueueLimits,
    pub probes: ProbeLimits,
    pub hints: ChangeHintLimits,
    pub quarantine: QuarantineLimits,
    pub scheduler: SchedulerLimits,
    pub calibration: CalibrationLimits,
}

fn decided<T: Copy>(value: &PolicyValue<T>) -> Result<T, BrowserFailure> {
    match value {
        PolicyValue::Decided(value) => Ok(*value),
        PolicyValue::PendingD8 => Err(limited(BrowserLimitReason::ResourceCapacity)),
    }
}

impl Policy {
    /// Local D8 value, adopted under the owner's delegated authorization
    /// (2026-10-31) and revisable by measurement: coalesce a dirty follow-up
    /// for 100 ms (twice #923's
    /// measured 50 ms FSEvents setting). Rate/permit limits still fund actual
    /// work. Polling keeps CR-1's 5/15/60 s value; a running Local watch uses
    /// the slower fallback below. Other sources do not inherit this cadence.
    pub fn local_dirty_interval(&self) -> Duration {
        self.scheduler
            .foreground_direct
            .max_wait
            .min(Duration::from_millis(100))
    }
    pub fn calibration_interval(&self, interest: BrowserInterest) -> Duration {
        match interest {
            BrowserInterest::ForegroundDirect | BrowserInterest::VisibleDirectory => {
                self.calibration.visible_interval
            }
            BrowserInterest::ExpandedDirectory => self.calibration.expanded_interval,
            _ => self.calibration.background_interval,
        }
    }
    pub fn local_tracking_interval(&self, interest: BrowserInterest) -> Duration {
        self.calibration_interval(interest).max(match interest {
            BrowserInterest::ForegroundDirect | BrowserInterest::VisibleDirectory => {
                local::VISIBLE_CALIBRATION
            }
            BrowserInterest::ExpandedDirectory => local::EXPANDED_CALIBRATION,
            _ => local::BACKGROUND_CALIBRATION,
        })
    }
    pub fn recovery_interval(
        &self,
        error: &BrowserFailure,
        failures: u32,
        interest: BrowserInterest,
    ) -> Duration {
        match error.code.recovery() {
            BrowserRecovery::BudgetedPermissionRecheck => {
                self.calibration.permission_recheck_interval
            }
            BrowserRecovery::BoundedBackoff => self
                .calibration_interval(interest)
                .saturating_mul(2u32.saturating_pow(failures.saturating_sub(1)))
                .min(self.calibration.backoff_max),
            BrowserRecovery::AwaitCapacityOrScopeChange
                if error.limiting_axis == Some(BrowserLimitReason::Requests) =>
            {
                self.scheduler.rate_interval
            }
            _ => self.calibration.backoff_max,
        }
    }
    pub fn resolve(policy: &BrowserPolicy) -> Result<Self, BrowserFailure> {
        let p = Self {
            epoch: policy.epoch,
            projection: decided(&policy.projection)?,
            locators: decided(&policy.locators)?,
            protocol: decided(&policy.protocol)?,
            slice: decided(&policy.slice)?,
            cleanup: decided(&policy.cleanup)?,
            ipc: decided(&policy.ipc)?,
            queues: decided(&policy.queues)?,
            probes: decided(&policy.probes)?,
            hints: decided(&policy.change_hints)?,
            quarantine: decided(&policy.quarantine)?,
            scheduler: decided(&policy.scheduler)?,
            calibration: decided(&policy.calibration)?,
        };
        if policy.version != BROWSER_POLICY_VERSION
            || policy.epoch.0 == 0
            || policy.epoch.0 > MAX_BROWSER_SEQUENCE
            || p.projection.ui_window.count == 0
            || p.projection.ui_window.count > MAX_BROWSER_EVENT_ROWS
            || p.projection.native_batch.count == 0
            || p.projection.resident.count == 0
            || p.projection.directories.count == 0
            || p.projection.cursors.count == 0
            || p.projection.pass_baseline_bytes < p.projection.resident.bytes
            || p.projection.acknowledged_baseline_bytes < p.projection.resident.bytes
            || p.projection.snapshot_staging_bytes < p.projection.resident.bytes
            || p.locators.raw_name_bytes == 0
            || p.locators.raw_name_bytes > MAX_BROWSER_RAW_NAME_BYTES
            || p.ipc.unconfirmed_per_owner == 0
            || p.ipc.confirmation_timeout.is_zero()
            || p.ipc.event.count == 0
            || p.ipc.event.count > MAX_BROWSER_EVENT_ROWS
            || p.ipc.event.bytes == 0
            || p.ipc.event.bytes > MAX_BROWSER_EVENT_BYTES
            || p.ipc.snapshot_total.count > MAX_BROWSER_SNAPSHOT_ROWS
            || p.ipc.snapshot_total.bytes > MAX_BROWSER_SNAPSHOT_BYTES
            || p.ipc.in_flight.count == 0
            || p.ipc.unacknowledged.count < p.projection.ui_window.count
            || p.ipc.reset_control.count == 0
            || p.ipc.request_receipts.count == 0
            || p.ipc.request_payload_bytes == 0
            || p.ipc.request_payload_bytes > p.ipc.request_receipts.bytes
            || p.scheduler.rate_interval.is_zero()
            || p.calibration.visible_interval.is_zero()
            || p.calibration.expanded_interval.is_zero()
            || p.calibration.background_interval.is_zero()
            || p.calibration.permission_recheck_interval.is_zero()
            || p.calibration.backoff_max.is_zero()
            || p.scheduler.process.permits == 0
            || p.slice.connect.is_zero()
            || p.slice.handshake_input_bytes == 0
            || p.slice.wall.is_zero()
            || p.slice.physical_attempts == 0
            || p.slice.batches == 0
        {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        let minimum_root = p
            .lease_bytes()?
            .checked_mul(p.projection.directories.count as u64)
            .and_then(|n| n.checked_add(p.slice.retained_bytes))
            .ok_or_else(|| limited(BrowserLimitReason::ResourceCapacity))?;
        let minimum_window = minimum_root
            .checked_mul(2)
            .ok_or_else(|| limited(BrowserLimitReason::ResourceCapacity))?;
        let minimum_process = minimum_window
            .checked_mul(2)
            .and_then(|n| n.checked_add(p.scheduler.foreground_read_reserved.bytes))
            .ok_or_else(|| limited(BrowserLimitReason::ResourceCapacity))?;
        let fits = super::scheduler::fits;
        let q = p.quarantine.per_endpoint;
        let op = p.scheduler.per_pass;
        if !fits(op, p.scheduler.per_root) || op == p.scheduler.per_root
            || !fits(p.scheduler.per_root, p.scheduler.per_window)
            || !fits(p.scheduler.per_window, p.scheduler.process)
            || p.scheduler.per_root.bytes < minimum_root
            || p.scheduler.per_connection.bytes < minimum_root
            || p.scheduler.per_window.bytes < minimum_window
            || p.scheduler.process.bytes < minimum_process
            || p.ipc.snapshot_total.count < p.projection.ui_window.count
            || p.ipc.unacknowledged.bytes < p.projection.ui_window.bytes
            || p.ipc.snapshot_chunks < p.projection.ui_window.count.div_ceil(p.ipc.event.count)
            || p.ipc.snapshot_chunks.saturating_add(2) > p.ipc.in_flight.count
            || p.ipc.reset_control.count < 2
            || p.ipc.in_flight.bytes < p.ipc.snapshot_total.bytes
            // A single full operation must leave endpoint quarantine headroom.
            || q.bytes <= p.slice.retained_bytes || q.tasks <= op.tasks
            || q.sockets <= op.sockets || q.file_descriptors <= op.file_descriptors
            || q.permits <= 1 || !fits(q, p.quarantine.process)
            || p.scheduler.credential_interval < Duration::from_secs(60)
            || p.scheduler.credential_acquisitions_per_binding == 0
            || p.calibration.stream_backpressure.is_zero()
        {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }

        Ok(p)
    }

    pub fn source_limits(&self, endpoint: EndpointKind) -> (SliceLimits, CleanupLimits) {
        let mut slice = self.slice;
        let mut cleanup = self.cleanup;
        if endpoint == EndpointKind::Hdfs {
            let h = HDFS_DISCOVERY_CEILINGS;
            slice.wall = slice.wall.min(h.wall);
            slice.connect = slice.connect.min(h.connect);
            slice.batches = slice.batches.min(u64::from(h.batches));
            slice.logical_requests = slice.logical_requests.min(u64::from(h.batches));
            slice.physical_attempts = slice.physical_attempts.min(u64::from(h.attempts));
            slice.source_bytes = slice.source_bytes.min(h.socket_bytes);
            // HDFS has no newly approved handshake sublimit: use its original
            // aggregate socket allowance, not the generic 1 MiB value.
            slice.handshake_input_bytes = slice.source_bytes;
            slice.entries = slice.entries.min(h.visible_per_directory as u64);
            slice.retained_bytes = slice
                .retained_bytes
                .min(h.retained_host_discovery_bytes as u64);
            cleanup.grace = cleanup.grace.min(h.cleanup_grace);
        }
        (slice, cleanup)
    }

    /// SFTP v3 calibration cadence (WP10b). See the SFTP section below.
    pub fn sftp_calibration_interval(&self, interest: BrowserInterest) -> Duration {
        self.calibration_interval(interest).max(match interest {
            BrowserInterest::ForegroundDirect | BrowserInterest::VisibleDirectory => {
                sftp::VISIBLE_CALIBRATION
            }
            BrowserInterest::ExpandedDirectory => sftp::EXPANDED_CALIBRATION,
            _ => sftp::BACKGROUND_CALIBRATION,
        })
    }

    /// SFTP recovery after `failures` consecutive failed operations (WP10b
    /// review; D8 value adopted under the owner's delegated authorization on
    /// 2026-10-31, revisable by measurement): exponential from the
    /// interest's calibration floor, `min(floor × 2^(failures−1), max(floor,
    /// 30 min))`, so a visible directory waits 60, 120, 240 s … up to 30 min;
    /// one success resets it. Every attempt is a new connection and login.
    pub fn sftp_recovery_interval(&self, interest: BrowserInterest, failures: u32) -> Duration {
        let floor = self.sftp_calibration_interval(interest);
        let cap = floor.max(sftp::RECOVERY_CAP);
        let doublings = failures.saturating_sub(1).min(31);
        floor.saturating_mul(1u32 << doublings).min(cap)
    }

    /// The SFTP Mounted Root Check's finite operation: one connection and one
    /// LSTAT (one READDIR batch for `/`) inside the generic SFTP Slice.
    pub fn sftp_root_check_limits(&self) -> (SliceLimits, CleanupLimits) {
        let (mut slice, cleanup) = self.source_limits(EndpointKind::Sftp);
        slice.wall = slice.wall.min(sftp::ROOT_CHECK_WALL);
        slice.batches = slice.batches.min(1);
        (slice, cleanup)
    }

    /// ADR-0245 D-H5: only activated visible/expanded HDFS scopes calibrate.
    /// Background interests have no cadence and are rejected by the launch gate.
    pub fn hdfs_calibration_interval(&self, interest: BrowserInterest) -> Duration {
        let floor = match interest {
            BrowserInterest::ForegroundDirect | BrowserInterest::VisibleDirectory => {
                hdfs::VISIBLE_CALIBRATION
            }
            BrowserInterest::ExpandedDirectory => hdfs::EXPANDED_CALIBRATION,
            _ => return Duration::MAX,
        };
        self.calibration_interval(interest).max(floor)
    }

    pub fn hdfs_recovery_interval(
        &self,
        interest: BrowserInterest,
        error: &BrowserFailure,
        failures: u32,
    ) -> Duration {
        if error.code == BrowserErrorCode::PermissionDenied {
            return self
                .calibration
                .permission_recheck_interval
                .max(hdfs::PERMISSION_RECHECK);
        }
        let floor = self.hdfs_calibration_interval(interest);
        let cap = floor.max(hdfs::RECOVERY_CAP);
        floor
            .saturating_mul(1u32 << failures.saturating_sub(1).min(31))
            .min(cap)
    }

    /// FTPS calibration cadence (WP11b). See the FTPS section below.
    pub fn ftps_calibration_interval(&self, interest: BrowserInterest) -> Duration {
        self.calibration_interval(interest).max(match interest {
            BrowserInterest::ForegroundDirect | BrowserInterest::VisibleDirectory => {
                ftps::VISIBLE_CALIBRATION
            }
            BrowserInterest::ExpandedDirectory => ftps::EXPANDED_CALIBRATION,
            _ => ftps::BACKGROUND_CALIBRATION,
        })
    }

    /// FTPS recovery after `failures` consecutive failed operations (WP11b;
    /// the owner accepted this rule for SFTP on 2026-10-31 and FTPS follows
    /// it): exponential from the interest's calibration floor,
    /// `min(floor × 2^(failures−1), max(floor, 30 min))`; one success resets
    /// it. Every attempt is a new control connection, TLS handshake and
    /// sign-in. The floors themselves are D8 values (adopted 2026-10-31 under
    /// the owner's delegated authorization, revisable by measurement).
    pub fn ftps_recovery_interval(&self, interest: BrowserInterest, failures: u32) -> Duration {
        let floor = self.ftps_calibration_interval(interest);
        let cap = floor.max(ftps::RECOVERY_CAP);
        let doublings = failures.saturating_sub(1).min(31);
        floor.saturating_mul(1u32 << doublings).min(cap)
    }

    /// The FTPS Mounted Root Check's finite operation: one control
    /// connection, one MLST and one MLSD of the Mount path inside the
    /// generic FTPS Slice, cut after one native batch of names plus one
    /// look-ahead name. The second batch step reads past a full first batch
    /// far enough to see how the listing goes on (WP11b review F1b): a legal
    /// end, an unauthenticated end, or at least one more name (the
    /// look-ahead), so a stop at the check's own limit is never confused
    /// with a failed listing.
    pub fn ftps_root_check_limits(&self) -> (SliceLimits, CleanupLimits) {
        let (mut slice, cleanup) = self.source_limits(EndpointKind::Ftps);
        slice.wall = slice.wall.min(ftps::ROOT_CHECK_WALL);
        slice.batches = slice.batches.min(2);
        slice.entries = slice.entries.min(
            u64::try_from(self.projection.native_batch.count)
                .unwrap_or(u64::MAX)
                .saturating_add(1),
        );
        (slice, cleanup)
    }

    /// Fixed lease/control state only. Dynamic rows, baselines and realized
    /// delivery windows grow their original reservation before allocation.
    /// 64 KiB floor (D8, adopted under the owner's delegated authorization on
    /// 2026-10-31, revisable by measurement): bounded root/query/locator
    /// copies plus control/native container headers; never a 118 MiB empty lease.
    pub fn lease_bytes(&self) -> Result<u64, BrowserFailure> {
        self.locators
            .locator_bytes
            .checked_mul(4)
            .and_then(|n| n.checked_add(self.locators.metadata_bytes.checked_mul(4)?))
            .and_then(|n| {
                n.checked_add(LEASE_CONTROL_HEADER_BYTES + 8 * MAX_BROWSER_REFERENCE_BYTES)
            })
            .map(|n| n.max(64 * 1024) as u64)
            .ok_or_else(|| limited(BrowserLimitReason::Bytes))
    }
}

/// PS-A Local watch fallback / idle pump D8 values:
/// 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
/// A running watch supplies invalidations during CatchingUp/Tracking;
/// network volumes and unavailable watches keep the policy's polling cadence.
pub(crate) mod local {
    use std::time::Duration;
    pub(crate) const VISIBLE_CALIBRATION: Duration = Duration::from_secs(60);
    pub(crate) const EXPANDED_CALIBRATION: Duration = Duration::from_secs(300);
    pub(crate) const BACKGROUND_CALIBRATION: Duration = Duration::from_secs(600);

    // PS-C D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
    pub(crate) const RECOGNITION_BATCH_ROWS: usize = 32;
    pub(crate) const RECOGNITION_BATCH_WALL: Duration = Duration::from_millis(20);
    // Existing base recognition quote; directory markers add the peak of the
    // selected compiled LocalFd rules. No aggregate/operation cap grows.
    pub(crate) const RECOGNITION_FDS: u32 = 6;
}

/// Process pump D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
/// The 5 s cap bounds missed notifications and system-wake detection even
/// when all source deadlines are distant; idle/resource retries keep 1 s.
pub(crate) const IDLE_PUMP_INTERVAL: Duration = Duration::from_secs(1);
pub(crate) const MAX_PUMP_SLEEP: Duration = Duration::from_secs(5);

/// SFTP v3 (WP10b) — D8 values adopted under the owner's delegated
/// authorization (2026-10-31), revisable by measurement; not measurements.
///
/// SFTP cannot continue a listing across connections (complete design §6.2):
/// every calibration is a new finite operation with its own SSH connection
/// and login, and a RestartOnly pass that relists the directory. Each login
/// debits the Binding's shared budget (four per minute, ADR-0238), the same
/// budget explicit gestures use. The generic 5/15/60 s cadence would spend
/// that budget on refreshes, so SFTP floors are visible 60 s, expanded
/// 300 s, other interests 600 s, and a non-gesture launch keeps one login of
/// the current interval for explicit work. The Slice itself (45 s wall,
/// entries, bytes, read-ahead) stays the generic D8 value, whose SFTP
/// basis is #928; the Mounted Root Check is capped at 20 s and one batch.
pub(crate) mod sftp {
    use std::time::Duration;

    pub(crate) const VISIBLE_CALIBRATION: Duration = Duration::from_secs(60);
    pub(crate) const EXPANDED_CALIBRATION: Duration = Duration::from_secs(300);
    pub(crate) const BACKGROUND_CALIBRATION: Duration = Duration::from_secs(600);
    /// Logins of each credential interval a background launch leaves free.
    pub(crate) const FOREGROUND_LOGIN_RESERVE: u32 = 1;
    /// Exponential recovery from the calibration floor stops growing here.
    pub(crate) const RECOVERY_CAP: Duration = Duration::from_secs(30 * 60);
    pub(crate) const ROOT_CHECK_WALL: Duration = Duration::from_secs(20);
}

/// HDFS HD-7 candidate: ADR-0245 D-H5's accepted cadence. These values
/// schedule original-Binding work; the Host alone owns the actual 12/60 s
/// acquisition budget, with one automatic acquisition counted inside it.
/// No background-class discovery, independent allowance or credential cache.
pub(crate) mod hdfs {
    use std::time::Duration;

    pub(crate) const VISIBLE_CALIBRATION: Duration = Duration::from_secs(300);
    pub(crate) const EXPANDED_CALIBRATION: Duration = Duration::from_secs(900);
    pub(crate) const PERMISSION_RECHECK: Duration = Duration::from_secs(900);
    pub(crate) const AUTOMATIC_INTERVAL: Duration = Duration::from_secs(60);
    pub(crate) const AUTOMATIC_ACQUISITIONS: u32 = 1;
    pub(crate) const RECOVERY_CAP: Duration = Duration::from_secs(30 * 60);
}

/// FTPS (WP11b) — D8 values adopted under the owner's delegated
/// authorization (2026-10-31), revisable by measurement; not measurements.
///
/// FTP cannot continue a listing across connections (complete design §6.2;
/// ADR-0236 retires every control connection): every calibration is a new
/// finite operation with its own control connection, TLS handshake and
/// sign-in, and a RestartOnly pass that relists the directory through MLSD.
/// Each connection attempt debits the Binding's shared budget (four per
/// minute, ADR-0238), which the owner accepted as a connection-attempt budget
/// for SFTP on 2026-10-31 and FTPS follows. These floors copy the SFTP
/// values (visible 60 s, expanded 300 s, other interests 600 s), a
/// non-gesture launch keeps one attempt of the current interval for explicit
/// work, recovery doubles from the floor up to 30 minutes (the accepted SFTP
/// rule), and the Mounted Root Check is capped at 20 s and one native batch
/// of names plus one look-ahead name (500 + 1, adopted). The
/// Slice itself (45 s wall, entries, bytes) stays the generic D8 value,
/// whose FTPS basis is #925.
pub(crate) mod ftps {
    use std::time::Duration;

    pub(crate) const VISIBLE_CALIBRATION: Duration = Duration::from_secs(60);
    pub(crate) const EXPANDED_CALIBRATION: Duration = Duration::from_secs(300);
    pub(crate) const BACKGROUND_CALIBRATION: Duration = Duration::from_secs(600);
    /// Connection attempts of each credential interval a background launch
    /// leaves free.
    pub(crate) const FOREGROUND_ATTEMPT_RESERVE: u32 = 1;
    /// Exponential recovery from the calibration floor stops growing here.
    pub(crate) const RECOVERY_CAP: Duration = Duration::from_secs(30 * 60);
    pub(crate) const ROOT_CHECK_WALL: Duration = Duration::from_secs(20);
}

/// Counts JSON bytes without allocating a serialization buffer. The caller
/// reserves storage before a second serialization or constructing a new view.
pub(crate) fn encoded_size<T: serde::Serialize>(
    value: &T,
    limit: usize,
) -> Result<usize, BrowserFailure> {
    struct Counter {
        size: usize,
        limit: usize,
    }
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.size = self
                .size
                .checked_add(bytes.len())
                .filter(|n| *n <= self.limit)
                .ok_or_else(|| std::io::Error::other("browser encoding capacity"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter { size: 0, limit };
    serde_json::to_writer(&mut counter, value).map_err(|_| limited(BrowserLimitReason::Bytes))?;
    Ok(counter.size)
}

impl BrowserPolicy {
    /// CR-1 D8 values for the core (ADR-0238), adopted under the owner's
    /// delegated authorization on 2026-10-31 and revisable by measurement
    /// (`docs/research/storage-browser-performance-20261031.md`). The name
    /// `proposed_v1` is historical; the values themselves are adopted.
    /// Each source Driver derives and validates its own effective limits.
    /// Measurements justify the direction/headroom, not these exact caps or an
    /// RSS guarantee. HDFS remains an original-account sublimit with no new D3
    /// automatic-login authority; source_limits applies its existing ceilings.
    pub fn proposed_v1(epoch: PolicyEpoch) -> Self {
        const MIB: usize = 1024 * 1024;
        let cb = |count, bytes| CountAndBytes { count, bytes };
        // #923: 10k Local entries, 50-row first batch 2.3–3.1 ms, paid peak
        // 650,746 B / 6 FDs. #922: 500 S3 entries serve ten 50-row windows;
        // parser capacity ~91/17 KB and ~75 KB response body. Chosen headroom,
        // not new measurements.
        let projection = ProjectionLimits {
            ui_window: cb(baseline::UI_MAX_ROWS, 4 * MIB),
            native_batch: cb(500, 8 * MIB),
            // Existing Root 20k and Local visible 5k reach is preserved.
            // 32 MiB also covers the bounded 765-byte Local name
            // and its display/hex copies at 5k rows; see the capacity regression.
            resident: cb(baseline::ROOT_ENTRIES, 32 * MIB),
            pinned: cb(MAX_BROWSER_PIN_INTENTS, 4 * MIB),
            directories: cb(baseline::ROOT_CACHED_DIRECTORIES, 256 * 1024),
            cursors: cb(baseline::ROOT_CURSORS, MIB),
            // Adopted 2026-10-31, revisable by measurement: every baseline row is 88 B +
            // its name, smaller than its resident row including native/wire
            // copies. A view is likewise a subset of resident wire values.
            // Thus each allowance follows the 32 MiB resident envelope:
            // 5,000 * (88 + 765) = 4,265,000 B is no longer cut at 4 MiB;
            // the same inequality covers all 20,000 reachable Root rows.
            snapshot_staging_bytes: 32 * MIB,
            acknowledged_baseline_bytes: 32 * MIB,
            pass_baseline_bytes: 32 * MIB,
        };
        // Existing wire/name and Root locator envelopes; the depth and
        // working-space caps keep growth bounded before allocation (#922).
        let locators = LocatorLimits {
            raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
            locator_bytes: 4096,
            metadata_bytes: MAX_BROWSER_TEXT_BYTES,
            depth: 256,
        };
        let protocol = ProtocolInputLimits {
            body_bytes: 8 * MIB,
            packet_bytes: MIB,
            line_bytes: 8192,
            collection_items: 4096,
            decoded_bytes: 8 * MIB,
            native_continuation_bytes: 16 * 1024,
            // #928 measured read-ahead 4–8; the lower concurrency is adopted.
            read_ahead: cb(4, 8 * MIB),
        };
        // #928: 1M SFTP 3.3–7.8 s / ~27 MiB RSS; #925: 1M FTPS
        // ~2.1 s Pure-FTPd / ~30 s ProFTPD / ~11 MB RSS. Adopted 45 s
        // wall and 32 MiB paid ownership headroom, not an RSS bound. 1M/500
        // gives 2000 batches; 4096 request/attempt caps are adopted headroom.
        // WP-P measured that one Slice reaches fewer entries than 1M: an SFTP
        // batch is one READDIR reply (100 names on OpenSSH), so 2000 batches
        // stop at 200k (the 45 s wall at ~167k with +100 ms RTT), and 1M
        // listings carry 155-211 MB, so 64 MiB stops FTPS at ~320k-430k
        // (docs/research/storage-browser-performance-20261031.md, C7).
        let slice = SliceLimits {
            logical_requests: 4096,
            physical_attempts: 4096,
            batches: 2000,
            entries: 1_000_000,
            source_bytes: (64 * MIB) as u64,
            retained_bytes: (32 * MIB) as u64,
            wall: Duration::from_secs(45),
            // Existing HDFS connect 5 s is a conservative adopted remote cap;
            // 1 MiB handshake input is adopted headroom, not measured traffic.
            connect: Duration::from_secs(5),
            handshake_input_bytes: MIB as u64,
        };
        // Existing HDFS 5 s cleanup grace; adopted finite protocol/task/byte
        // headroom for the #925/#928 owned close/drain workflows.
        let cleanup = CleanupLimits {
            calls: 8,
            bytes: MIB as u64,
            tasks: 4,
            grace: Duration::from_secs(5),
        };
        // Adopted 2026-10-31 (revisable by measurement), derived from the existing 500-row
        // UI limit: 128 rows/event gives ceil(500/128) = 4 reachable chunks.
        // 64 in-flight slots cover four chunks + Begin/End; two reserved control
        // slots allow Abort + Reset even after Begin. This is arithmetic
        // headroom, not a measured transport throughput or latency result.
        let ipc = IpcLimits {
            // Coordinator repair values, adopted under the owner's delegated
            // authorization on 2026-10-31 and revisable by measurement.
            unconfirmed_per_owner: 32,
            confirmation_timeout: Duration::from_secs(30),
            event: cb(128, MAX_BROWSER_EVENT_BYTES),
            in_flight: cb(64, 16 * MIB),
            // Adopted 2026-10-31: this is a row bound, so it
            // follows the existing maximum 500-row UI window, not 64 events.
            unacknowledged: cb(baseline::UI_MAX_ROWS, 16 * MIB),
            reset_control: cb(2, 64 * 1024),
            request_receipts: cb(256, MIB),
            request_payload_bytes: 64 * 1024,
            snapshot_total: cb(500, 8 * MIB),
            snapshot_chunks: baseline::UI_MAX_ROWS.div_ceil(128),
        };
        // Existing Root directory/pin bounds; these queue caps and TTLs are
        // adopted bounded scheduling headroom, not benchmark conclusions.
        let queues = QueueLimits {
            dirty: cb(256, MIB),
            probes: cb(500, 2 * MIB),
            negative_cache: cb(500, 2 * MIB),
            negative_ttl: Duration::from_secs(60),
        };
        let probes = ProbeLimits {
            per_operation: cb(50, MIB),
        };
        // #923: events visible in 49–78 ms with configured FSEvents 50 ms.
        // Adopted finite batching/flush headroom; latency is selected separately
        // by LocalLimits (50 ms), never a promise of a source barrier.
        let change_hints = ChangeHintLimits {
            batch: cb(500, 2 * MIB),
            pending_flushes: 4,
        };
        let live = |bytes, file_descriptors, sockets, tasks, permits| LiveResources {
            bytes,
            file_descriptors,
            sockets,
            tasks,
            permits,
        };
        // #923 six-FD peak; #925 two FTPS sockets; #928 owned SSH tasks.
        // Multiples below are adopted aggregate/quarantine headroom, not RSS
        // measurements. A stuck endpoint first exhausts its own allowance.
        let quarantine = QuarantineLimits {
            // Two operation envelopes: 2 * 32 MiB / 8 FD /
            // 2 sockets / 4 tasks / 1 permit; one stuck operation cannot
            // saturate the endpoint merely by reaching its task allowance.
            per_endpoint: live((64 * MIB) as u64, 16, 4, 8, 2),
            process: live((256 * MIB) as u64, 64, 16, 16, 8),
        };
        let fairness = |permits, wait, requests_per_interval| FairnessReservation {
            permits,
            max_wait: Duration::from_millis(wait),
            requests_per_interval,
        };
        let scheduler = SchedulerLimits {
            // Adopted rate/fairness caps; explicit gestures use the same
            // bounded admission and WP7 must derive them from native commands.
            foreground_direct: fairness(4, 100, 512),
            visible_directory: fairness(2, 1000, 256),
            expanded_directory: fairness(1, 2000, 128),
            // WP-P: Local dirty follow-ups and calibration rescans run in this
            // class, and every `getattrlistbulk` refill is one admitted
            // request (13 per 4,000 entries with 20-byte names; longer names
            // need more). At 32 per 1 s window a burst of changes in a
            // 4,000-entry directory cut a rescan with Limit(Requests); the
            // no-progress rule then froze the live view (release build, 4 of
            // 40 changes shown). 512 covers one 10,000-entry rescan per 100 ms
            // dirty interval; one permit still serializes. The window is
            // shared by every directory of a Root, so several dirty
            // ceiling-sized directories can still exceed it (C6). Remote
            // accounts get at most the visible rate from this class
            // (`Scheduler::requests_per_interval`, WP-P review F5) and a
            // WebView Observe cannot select it; remote Drivers never use it.
            background_calibration: fairness(1, 30_000, 512),
            // WP-P (storage-browser-performance-20261031.md): at 16 per 1 s
            // window the default 50-row window took 3.2–4.4 s to recognize
            // (legacy: 2–8 ms) and a 500-row window about 31 s. 256 admits a
            // 50-row window in one interval and 500 rows in two, still one
            // permit at a time. A Local candidate costs about 30 directory
            // opens (C3), so a Root on a network volume may see up to 16x the
            // former metadata round trips per second: not measured. Remote
            // recognition is name-only (no I/O) and is capped at the visible
            // rate like the class above.
            background_recognition: fairness(1, 30_000, 256),
            rate_interval: Duration::from_secs(1),
            // Adopted 2026-10-31, revisable by measurement: at most four acquisitions/login
            // attempts per minute per binding, independent of the 1 s request
            // window. Conservative account-lockout protection, not a benchmark.
            credential_interval: Duration::from_secs(60),
            per_connection: live((512 * MIB) as u64, 32, 8, 16, 4),
            per_root: live((512 * MIB) as u64, 32, 8, 16, 4),
            per_pass: live((256 * MIB) as u64, 8, 2, 4, 1),
            per_window: live((1024 * MIB) as u64, 64, 16, 32, 8),
            process: live((2048 * MIB) as u64, 128, 32, 64, 16),
            foreground_read_reserved: live((64 * MIB) as u64, 8, 2, 4, 2),
            credential_acquisitions_per_binding: 4,
        };
        // Prototypes measure foreground passes, not safe polling frequency.
        // These 5/15/60 s cadences and 5/10 min recovery caps are adopted under
        // the owner's delegated authorization (2026-10-31), revisable by
        // measurement. HDFS stays ExplicitAndManualOnly.
        let calibration = CalibrationLimits {
            visible_interval: Duration::from_secs(5),
            expanded_interval: Duration::from_secs(15),
            background_interval: Duration::from_secs(60),
            permission_recheck_interval: Duration::from_secs(300),
            limited_scope_requalification_interval: Duration::from_secs(600),
            backoff_max: Duration::from_secs(60),
            restart_attempts: 1,
            restart_cost: slice,
            stream_backpressure: Duration::from_secs(2),
        };
        Self {
            version: BROWSER_POLICY_VERSION,
            epoch,
            projection: PolicyValue::Decided(projection),
            locators: PolicyValue::Decided(locators),
            protocol: PolicyValue::Decided(protocol),
            slice: PolicyValue::Decided(slice),
            cleanup: PolicyValue::Decided(cleanup),
            ipc: PolicyValue::Decided(ipc),
            queues: PolicyValue::Decided(queues),
            probes: PolicyValue::Decided(probes),
            change_hints: PolicyValue::Decided(change_hints),
            quarantine: PolicyValue::Decided(quarantine),
            scheduler: PolicyValue::Decided(scheduler),
            calibration: PolicyValue::Decided(calibration),
        }
    }
}

/// Captured copies of SFTP and FTPS files (WP12a, ADR-0242 item 7). Adopted
/// under the owner's delegation (2026-10-31) as D8 proposals; WP-P
/// measurement may revise them. They are not measurements.
///
/// One copy is bounded by its size, wall and paid memory; the process by its
/// live-copy quota, concurrency and the copy volume's free-space floor. The
/// connect, handshake and cleanup values repeat the Browser Slice's proposals
/// (5 s, 1 MiB; 8 messages, 1 MiB, 4 joins, 5 s grace); a test keeps them
/// equal to `BrowserPolicy::proposed_v1`. The reorder budget covers the SFTP
/// read window after measurement (64 × 32 KiB) twice; with one 256 KiB write
/// it leaves the transport 3.75 MiB of the 8 MiB. Besides the memory, the
/// scheduler envelope is the Browser's own per-Pass envelope for the same
/// SFTP/FTPS transport (8 descriptors, 2 sockets, 4 tasks, 1 permit): the
/// connection and session tasks, the address lookup and key decode, and the
/// copy's descriptors and write job.
pub(crate) mod captured_copy {
    use std::time::Duration;

    const MIB: u64 = 1024 * 1024;

    /// One copy, below SFTP's 768 MiB rekey-safe connection ceiling.
    pub(crate) const MAX_COPY_BYTES: u64 = 512 * MIB;
    /// Live copies of the process together.
    pub(crate) const PROCESS_QUOTA_BYTES: u64 = 2048 * MIB;
    /// Captures in progress (or quarantined) in the process.
    pub(crate) const PROCESS_CAPTURES: usize = 2;
    /// Captures in progress (or quarantined) per Binding.
    pub(crate) const BINDING_CAPTURES: usize = 1;
    /// Free space the copy volume keeps after a reservation.
    pub(crate) const FREE_SPACE_FLOOR_BYTES: u64 = 2048 * MIB;
    /// One capture's wall; 512 MiB at 1 MiB/s takes about 8.5 minutes.
    pub(crate) const WALL: Duration = Duration::from_secs(10 * 60);
    pub(crate) const CONNECT: Duration = Duration::from_secs(5);
    pub(crate) const HANDSHAKE_INPUT_BYTES: u64 = MIB;
    /// One bounded `pwrite`, one FTPS read and the largest SFTP `DATA`
    /// payload the sink accepts at once.
    pub(crate) const MAX_WRITE_BYTES: u64 = 256 * 1024;
    pub(crate) const REORDER_BYTES: u64 = 4 * MIB;
    /// Paid memory per copy, inside the process scheduler budget.
    pub(crate) const MEMORY_BYTES: u64 = 8 * MIB;
    /// The SFTP handle's `FSTAT` follows every 64 MiB.
    pub(crate) const REVALIDATION_BYTES: u64 = 64 * MIB;
    pub(crate) const CLEANUP_CALLS: u64 = 8;
    pub(crate) const CLEANUP_BYTES: u64 = MIB;
    pub(crate) const CLEANUP_TASKS: u32 = 4;
    pub(crate) const CLEANUP_GRACE: Duration = Duration::from_secs(5);
    /// The capture runtime's worker threads, never the Tauri main thread.
    pub(crate) const RUNTIME_THREADS: usize = 2;
    /// Blocking threads, two per concurrent capture. A capture's blocking
    /// work is its address lookup (SFTP resolves on this pool, and FTPS's
    /// resolver never runs on the async workers either), its key decode, its
    /// staging and seal, and its one copy write job. These follow each other,
    /// so a capture holds at most two at once. A lookup that never returns
    /// leaves its capture quarantined with its slot, so no third capture
    /// starts beside it.
    pub(crate) const RUNTIME_BLOCKING_THREADS: usize = 4;
    /// The scheduler envelope besides `MEMORY_BYTES`: a Browser Pass's
    /// (`per_pass`) for the same transport.
    pub(crate) const FILE_DESCRIPTORS: u32 = 8;
    pub(crate) const SOCKETS: u32 = 2;
    pub(crate) const TASKS: u32 = 4;
    pub(crate) const PERMITS: u32 = 1;
    /// The Open Job's `copyingSource` events: at most four per second.
    pub(crate) const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);
}
