use std::sync::Mutex;
use std::time::Duration;

use super::*;

pub(super) fn failure(code: BrowserErrorCode) -> BrowserFailure {
    BrowserFailure {
        code,
        limiting_axis: None,
    }
}

pub(super) fn limited(axis: BrowserLimitReason) -> BrowserFailure {
    BrowserFailure {
        code: BrowserErrorCode::Limit,
        limiting_axis: Some(axis),
    }
}

/// Typed acquisition results, never provider e-text. Stage E must preserve
/// these distinctions from the admitted Host acquisition caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AcquisitionError {
    Unreachable,
    Timeout,
    Preauthentication,
    KeyVersion,
    PrincipalUnknown,
    CredentialUnavailable,
    Revoked,
    Cancelled,
    Protection,
}

impl AcquisitionError {
    pub fn browser(self) -> BrowserFailure {
        failure(match self {
            Self::Unreachable | Self::Timeout => BrowserErrorCode::EndpointUnavailable,
            Self::Preauthentication | Self::KeyVersion | Self::PrincipalUnknown => {
                BrowserErrorCode::Unauthorized
            }
            Self::CredentialUnavailable => BrowserErrorCode::CredentialUnavailable,
            Self::Revoked => BrowserErrorCode::Revoked,
            Self::Cancelled => BrowserErrorCode::Cancelled,
            Self::Protection => BrowserErrorCode::TrustChanged,
        })
    }
}

pub(super) fn nn_failure(error: prisena_hdfs_nn::Failure) -> BrowserFailure {
    use prisena_hdfs_nn::Failure as N;
    failure(match error {
        N::Connect | N::Io | N::Eof | N::Deadline => BrowserErrorCode::EndpointUnavailable,
        N::AccessDenied => BrowserErrorCode::PermissionDenied,
        N::NotFound => BrowserErrorCode::NotFound,
        N::NotDirectory | N::UnsupportedPath => BrowserErrorCode::UnsupportedPath,
        N::Canceled => BrowserErrorCode::Cancelled,
        N::Revoked | N::InvalidBinding | N::InvalidScope => BrowserErrorCode::Revoked,
        N::Expired => BrowserErrorCode::Expired,
        N::WrongCredential => BrowserErrorCode::Unauthorized,
        N::Protection => BrowserErrorCode::TrustChanged,
        N::Funding | N::Limit => return limited(BrowserLimitReason::ResourceCapacity),
        N::WrongOperation | N::Clock | N::Entropy | N::Protocol | N::Remote | N::Terminal => {
            BrowserErrorCode::Protocol
        }
    })
}

#[derive(Clone, Copy)]
pub(super) struct AcquisitionPolicy {
    pub count: u32,
    pub interval: Duration,
    pub backoff: Duration,
}

impl AcquisitionPolicy {
    /// D3 numbers remain placeholders in BrowserPolicy. Pending is refusal,
    /// never an unlimited budget or an invented default. WP-H2 owns activation.
    pub fn from_browser(policy: &BrowserPolicy) -> Option<Self> {
        let (PolicyValue::Decided(scheduler), PolicyValue::Decided(calibration)) =
            (&policy.scheduler, &policy.calibration)
        else {
            return None;
        };
        (scheduler.credential_acquisitions_per_binding > 0
            && !scheduler.rate_interval.is_zero()
            && !calibration.backoff_max.is_zero())
        .then_some(Self {
            count: scheduler.credential_acquisitions_per_binding,
            interval: scheduler.rate_interval,
            backoff: calibration.backoff_max,
        })
    }
}

#[derive(Default)]
struct Acquisitions {
    window: Option<Tick>,
    count: u32,
    retry_after: Option<Tick>,
    paused: Option<BrowserFailure>,
}

/// One original Binding, shared by all of its directory Drivers/Windows.
/// No secret, automatic timer, Generation cache or unbounded key map.
pub(crate) struct BindingBudget {
    pub(super) binding: BindingRevision,
    policy: Option<AcquisitionPolicy>,
    state: Mutex<Acquisitions>,
}

impl BindingBudget {
    #[cfg(test)]
    pub(super) fn for_fixture(
        binding: BindingRevision,
        count: u32,
        interval: Duration,
        backoff: Duration,
    ) -> Self {
        Self {
            binding,
            policy: Some(AcquisitionPolicy {
                count,
                interval,
                backoff,
            }),
            state: Mutex::default(),
        }
    }

    pub fn from_browser(binding: BindingRevision, policy: &BrowserPolicy) -> Self {
        Self {
            binding,
            policy: AcquisitionPolicy::from_browser(policy),
            state: Mutex::default(),
        }
    }

    pub(super) fn admit(&self, now: Tick) -> Result<(), BrowserFailure> {
        let policy = self
            .policy
            .ok_or_else(|| limited(BrowserLimitReason::Authorization))?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| failure(BrowserErrorCode::Protocol))?;
        if let Some(failure) = &state.paused {
            return Err(failure.clone());
        }
        if state.retry_after.is_some_and(|until| now < until) {
            return Err(failure(BrowserErrorCode::EndpointUnavailable));
        }
        let interval = millis(policy.interval)?;
        if state
            .window
            .is_none_or(|start| now.0.saturating_sub(start.0) >= interval)
        {
            state.window = Some(now);
            state.count = 0;
        }
        if state.count >= policy.count {
            return Err(limited(BrowserLimitReason::Authorization));
        }
        state.count += 1;
        Ok(())
    }

    pub(super) fn failed(&self, error: &BrowserFailure, now: Tick) {
        if let Ok(mut state) = self.state.lock() {
            match error.code {
                BrowserErrorCode::Unauthorized
                | BrowserErrorCode::TrustChanged
                | BrowserErrorCode::Revoked => {
                    state.paused = Some(error.clone());
                }
                BrowserErrorCode::EndpointUnavailable => {
                    state.retry_after =
                        self.policy.and_then(|policy| add(now, policy.backoff).ok());
                }
                _ => {}
            }
        }
    }
}

pub(super) fn millis(duration: Duration) -> Result<u64, BrowserFailure> {
    u64::try_from(duration.as_millis()).map_err(|_| limited(BrowserLimitReason::Deadline))
}

pub(super) fn add(now: Tick, duration: Duration) -> Result<Tick, BrowserFailure> {
    now.0
        .checked_add(millis(duration)?)
        .map(Tick)
        .ok_or_else(|| limited(BrowserLimitReason::Deadline))
}

pub(super) fn clamp_limits(limits: &mut SliceLimits) {
    let caps = HDFS_DISCOVERY_CEILINGS;
    limits.wall = limits.wall.min(caps.wall);
    limits.batches = limits.batches.min(u64::from(caps.batches));
    limits.logical_requests = limits.logical_requests.min(u64::from(caps.batches));
    limits.physical_attempts = limits.physical_attempts.min(u64::from(caps.attempts));
    limits.entries = limits.entries.min(caps.visible_per_directory as u64);
    limits.source_bytes = limits.source_bytes.min(caps.socket_bytes);
    limits.retained_bytes = limits
        .retained_bytes
        .min(caps.retained_host_discovery_bytes as u64);
}
