//! Resolved, caller-supplied policy. There are deliberately no D8 defaults.
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::contract::*;
use super::wire::*;

pub(crate) trait Clock: Send + Sync {
    fn now(&self) -> Tick;
}

pub(crate) fn failure(code: BrowserErrorCode) -> BrowserFailure {
    BrowserFailure {
        code,
        limiting_axis: None,
    }
}

pub(crate) fn limited(axis: BrowserLimitReason) -> BrowserFailure {
    BrowserFailure {
        code: BrowserErrorCode::Limit,
        limiting_axis: Some(axis),
    }
}

pub(crate) fn issue(failure: BrowserFailure) -> BrowserIssue {
    BrowserIssue {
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
    pub fn calibration_interval(&self, interest: BrowserInterest) -> Duration {
        match interest {
            BrowserInterest::ForegroundDirect | BrowserInterest::VisibleDirectory => {
                self.calibration.visible_interval
            }
            BrowserInterest::ExpandedDirectory => self.calibration.expanded_interval,
            _ => self.calibration.background_interval,
        }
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
            || p.locators.raw_name_bytes == 0
            || p.locators.raw_name_bytes > MAX_BROWSER_RAW_NAME_BYTES
            || p.ipc.event.count == 0
            || p.ipc.event.count > MAX_BROWSER_EVENT_ROWS
            || p.ipc.event.bytes == 0
            || p.ipc.event.bytes > MAX_BROWSER_EVENT_BYTES
            || p.ipc.snapshot_total.count > MAX_BROWSER_SNAPSHOT_ROWS
            || p.ipc.snapshot_total.bytes > MAX_BROWSER_SNAPSHOT_BYTES
            || p.ipc.in_flight.count == 0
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
            || p.slice.wall.is_zero()
            || p.slice.physical_attempts == 0
            || p.slice.batches == 0
        {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        p.lease_bytes()?;
        Ok(p)
    }

    pub fn source_limits(&self, endpoint: EndpointKind) -> (SliceLimits, CleanupLimits) {
        let mut slice = self.slice;
        let mut cleanup = self.cleanup;
        if endpoint == EndpointKind::Hdfs {
            let h = HDFS_DISCOVERY_CEILINGS;
            slice.wall = slice.wall.min(h.wall);
            slice.batches = slice.batches.min(u64::from(h.batches));
            slice.physical_attempts = slice.physical_attempts.min(u64::from(h.attempts));
            slice.source_bytes = slice.source_bytes.min(h.socket_bytes);
            slice.entries = slice.entries.min(h.inspected_per_traversal as u64);
            slice.retained_bytes = slice
                .retained_bytes
                .min(h.retained_host_discovery_bytes as u64);
            cleanup.grace = cleanup.grace.min(h.cleanup_grace);
        }
        (slice, cleanup)
    }

    /// Reserve the separate maximum capacities BEFORE creating a projection.
    /// Includes old/target/staging/serialization/receipt/baseline containers.
    pub fn lease_bytes(&self) -> Result<u64, BrowserFailure> {
        let parts = [
            self.projection.resident.bytes,
            self.projection.pinned.bytes,
            self.projection.directories.bytes,
            self.projection.cursors.bytes,
            self.projection.ui_window.bytes,
            self.projection.native_batch.bytes,
            self.projection.snapshot_staging_bytes,
            self.projection.acknowledged_baseline_bytes,
            self.projection.pass_baseline_bytes,
            self.ipc.in_flight.bytes,
            self.ipc.unacknowledged.bytes,
            self.ipc.reset_control.bytes,
            self.ipc.snapshot_total.bytes,
            self.ipc.event.bytes,
            self.queues.dirty.bytes,
            self.queues.probes.bytes,
            self.queues.negative_cache.bytes,
        ];
        parts
            .into_iter()
            .try_fold(0u64, |sum, n| sum.checked_add(n as u64))
            .ok_or_else(|| limited(BrowserLimitReason::Bytes))
    }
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
