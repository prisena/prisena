//! S3-only effective refresh limits and shared, credential-free endpoint health.
use super::*;
use crate::workspace_browser::policy::{Policy, after};
use std::sync::{Mutex, OnceLock, Weak};

/// D8 value adopted 2026-10-31 under owner delegation, revisable by measurement: one native page (the WP5 500-entry
/// baseline), at most the existing three attempts. A second handoff lets End
/// describe a completed range without another HTTP request.
pub(super) fn fit_refresh(request: &mut PreparationRequest, page: usize) {
    request.limits.logical_requests = request.limits.logical_requests.min(1);
    request.limits.physical_attempts = request
        .limits
        .physical_attempts
        .min(u64::from(REQUEST_ATTEMPTS));
    request.limits.batches = request.limits.batches.min(2);
    request.limits.entries = request.limits.entries.min(page as u64 + 1);
}

pub(crate) fn interval(policy: Policy, interest: BrowserInterest) -> Duration {
    // D8 value adopted 2026-10-31 under owner delegation, revisable by measurement. The existing four-acquisitions/minute
    // Binding quota rules out the common 5-second visible cadence. Leave room
    // for explicit work: visible 30 s, expanded 60 s, background 120 s. These
    // are quota-derived floors, not a measured latency or freshness SLA.
    policy.calibration_interval(interest).max(match interest {
        BrowserInterest::ForegroundDirect | BrowserInterest::VisibleDirectory => {
            Duration::from_secs(30)
        }
        BrowserInterest::ExpandedDirectory => Duration::from_secs(60),
        _ => Duration::from_secs(120),
    })
}

struct HealthState {
    failures: u32,
    retry_at: Tick,
    code: BrowserErrorCode,
    probe: Option<OperationId>,
}

pub(super) struct EndpointHealth {
    state: Mutex<HealthState>,
    maximum: Duration,
    _payment: Box<dyn RetainedOwnership>,
}

struct Record {
    connection: String,
    revision: String,
    policy: PolicyEpoch,
    health: Weak<EndpointHealth>,
}

impl EndpointHealth {
    #[cfg(test)]
    pub fn failures(&self) -> u32 {
        self.state.lock().unwrap().failures
    }
    pub fn unshared(maximum: Duration) -> Arc<Self> {
        struct Empty;
        impl RetainedOwnership for Empty {
            fn live_resources(&self) -> LiveResources {
                LiveResources::default()
            }
        }
        Arc::new(Self::new(maximum, Box::new(Empty)))
    }
    pub fn shared(
        binding: &BindingRevision,
        policy: S3Policy,
        reserve: &Reserve,
    ) -> Result<Arc<Self>, BrowserFailure> {
        static RECORDS: OnceLock<Mutex<Vec<Record>>> = OnceLock::new();
        let mut records = RECORDS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        records.retain(|record| record.health.strong_count() != 0);
        if let Some(health) = records
            .iter()
            .find(|r| {
                r.connection == binding.connection
                    && r.revision == binding.revision
                    && r.policy == policy.policy_epoch
            })
            .and_then(|r| r.health.upgrade())
        {
            return Ok(health);
        }
        if records.len() >= policy.health_capacity {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        // The process account owns shared pure health state until its last
        // Driver drops. No network client, credential or owner is shared.
        let payment = reserve(
            (std::mem::size_of::<Self>()
                + 2 * std::mem::size_of::<Record>()
                + binding.connection.len()
                + binding.revision.len()) as u64,
        )?;
        let health = Arc::new(Self::new(policy.backoff_max, payment));
        records
            .try_reserve_exact(1)
            .map_err(|_| limited(BrowserLimitReason::Bytes))?;
        records.push(Record {
            connection: binding.connection.clone(),
            revision: binding.revision.clone(),
            policy: policy.policy_epoch,
            health: Arc::downgrade(&health),
        });
        Ok(health)
    }

    pub fn new(maximum: Duration, payment: Box<dyn RetainedOwnership>) -> Self {
        Self {
            state: Mutex::new(HealthState {
                failures: 0,
                retry_at: Tick(0),
                code: BrowserErrorCode::EndpointUnavailable,
                probe: None,
            }),
            maximum,
            _payment: payment,
        }
    }

    pub fn admit(
        self: &Arc<Self>,
        operation: OperationId,
        now: Tick,
    ) -> Result<HealthPermit, BrowserFailure> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if now < state.retry_at || state.probe.is_some() {
            return Err(failure(state.code));
        }
        if state.failures >= REQUEST_ATTEMPTS {
            state.probe = Some(operation);
        }
        Ok(HealthPermit {
            health: self.clone(),
            operation,
        })
    }

    pub fn success(&self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.failures = 0;
        state.retry_at = Tick(0);
        state.probe = None;
    }

    pub fn failed(&self, error: &BrowserFailure, now: Tick, retry_after: Option<Duration>) {
        if !matches!(
            error.code,
            BrowserErrorCode::EndpointUnavailable | BrowserErrorCode::Throttled
        ) {
            return;
        }
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.failures = state.failures.saturating_add(1);
        state.code = error.code;
        if let Some(delay) = retry_after {
            state.retry_at = state.retry_at.max(after(now, delay.min(self.maximum)));
        }
        if state.failures >= REQUEST_ATTEMPTS {
            // D8 value adopted 2026-10-31 under owner delegation, revisable by measurement: trip after the existing three
            // attempts; use the common 5 s calibration baseline, capped at the
            // common 60 s backoff. Equal jitter prevents synchronized probes.
            let ceiling = Duration::from_secs(5)
                .saturating_mul(2u32.saturating_pow(state.failures - REQUEST_ATTEMPTS))
                .min(self.maximum);
            let delay = jitter(ceiling).unwrap_or(ceiling);
            state.retry_at = state.retry_at.max(after(now, delay));
        }
    }
}

pub(super) struct HealthPermit {
    pub health: Arc<EndpointHealth>,
    operation: OperationId,
}
impl HealthPermit {
    pub fn check_dispatch(&self, now: Tick) -> Result<(), BrowserFailure> {
        let state = self.health.state.lock().unwrap_or_else(|p| p.into_inner());
        if now < state.retry_at
            || (state.failures >= REQUEST_ATTEMPTS && state.probe != Some(self.operation))
        {
            Err(failure(state.code))
        } else {
            Ok(())
        }
    }
}
impl Drop for HealthPermit {
    fn drop(&mut self) {
        let mut state = self.health.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.probe == Some(self.operation) {
            state.probe = None;
        }
    }
}

pub(super) fn jitter(ceiling: Duration) -> Result<Duration, BrowserFailure> {
    let mut sample = [0_u8; 8];
    getrandom::fill(&mut sample).map_err(|_| failure(BrowserErrorCode::EndpointUnavailable))?;
    let ceiling = u64::try_from(ceiling.as_millis()).unwrap_or(u64::MAX);
    let floor = ceiling / 2;
    Ok(Duration::from_millis(
        floor + u64::from_le_bytes(sample) % (ceiling - floor + 1),
    ))
}
