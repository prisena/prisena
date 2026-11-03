use std::sync::Mutex;
use std::time::Duration;

use super::*;

/// Incomplete synthetic policies retain a finite explicit-operation cooldown.
/// This is not the production Host acquisition budget or automatic authority.
const PENDING_POLICY_BACKOFF_MAX: Duration = Duration::from_secs(15);

pub(super) fn failure(code: BrowserErrorCode) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code,
        limiting_axis: None,
    }
}

pub(super) fn limited(axis: BrowserLimitReason) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code: BrowserErrorCode::Limit,
        limiting_axis: Some(axis),
    }
}

/// Typed acquisition results, never provider e-text. Stage E must preserve
/// these distinctions from the admitted Host acquisition caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AcquisitionError {
    Host(crate::connection_registry::hdfs_access::HdfsAccessFailure),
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
            Self::Host(error) => return super::runtime::access_failure(error),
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
    use prisena_hdfs_nn::{Failure as N, LimitReason as L};
    failure(match error {
        N::Connect | N::Io | N::Eof | N::Deadline => BrowserErrorCode::EndpointUnavailable,
        N::AccessDenied => BrowserErrorCode::PermissionDenied,
        N::NotFound => BrowserErrorCode::NotFound,
        N::NotDirectory | N::UnresolvedPath | N::UnsupportedEntry(_) | N::UnsupportedPath => {
            BrowserErrorCode::UnsupportedPath
        }
        N::Canceled => BrowserErrorCode::Cancelled,
        N::Revoked => BrowserErrorCode::Revoked,
        N::InvalidBinding | N::InvalidScope => BrowserErrorCode::UnsupportedPath,
        N::Expired => BrowserErrorCode::Expired,
        N::WrongCredential => BrowserErrorCode::Unauthorized,
        N::Protection => BrowserErrorCode::TrustChanged,
        N::Funding => return limited(BrowserLimitReason::ResourceCapacity),
        N::Limit(reason) => {
            return limited(match reason {
                L::InspectedEntries | L::VisibleEntries => BrowserLimitReason::Entries,
                L::Batches | L::ConnectionCalls => BrowserLimitReason::Requests,
                L::ConnectionStreamBytes | L::ConnectionLogicalBytes => BrowserLimitReason::Bytes,
                L::ConnectionResources | L::RetainedBytes => BrowserLimitReason::ResourceCapacity,
                // The frozen Browser contract has no separate path-size/depth
                // axes. These and per-response bounds are ProtocolInput; none
                // proves the original traversal's entries/requests exhausted.
                L::StatusesPerBatch
                | L::Frame
                | L::Protobuf
                | L::PrivateRecords
                | L::ChildNameBytes
                | L::PathDepth
                | L::PathBytes => BrowserLimitReason::ProtocolInput,
            });
        }
        N::InvalidChildName
        | N::WrongOperation
        | N::Clock
        | N::Entropy
        | N::Protocol
        | N::Remote
        | N::Terminal => BrowserErrorCode::Protocol,
    })
}

/// Facts established by the caller's original traversal counters. The leaf's
/// own typed limits are mapped separately and never reclassified from these.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TraversalLimit {
    Entries,
    Batches,
    SourceBytes,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NnError {
    Leaf(prisena_hdfs_nn::Failure),
    Traversal(TraversalLimit),
}

impl From<prisena_hdfs_nn::Failure> for NnError {
    fn from(error: prisena_hdfs_nn::Failure) -> Self {
        Self::Leaf(error)
    }
}

impl NnError {
    pub fn browser(self) -> BrowserFailure {
        match self {
            Self::Leaf(error) => nn_failure(error),
            Self::Traversal(TraversalLimit::Entries) => limited(BrowserLimitReason::Entries),
            Self::Traversal(TraversalLimit::Batches) => limited(BrowserLimitReason::Requests),
            Self::Traversal(TraversalLimit::SourceBytes) => limited(BrowserLimitReason::Bytes),
        }
    }
}

/// Interim Driver rule, pending a BrowserInterest CR: explicit means ONLY
/// ForegroundDirect. WP2/WP7 must derive it from native gesture commands and
/// apply a foreground rate limit; a caller/renderer interest label is no grant.
/// ExpandedDirectory describes retained interest, not a fresh expansion gesture.
pub(super) fn automatic(class: BrowserInterest) -> bool {
    class != BrowserInterest::ForegroundDirect
}

/// HDFS has no background-class discovery. Automatic work is only visible or
/// expanded scope, under the original native Root activation and Host budget.
pub(super) fn supported_class(class: BrowserInterest) -> bool {
    matches!(
        class,
        BrowserInterest::ForegroundDirect
            | BrowserInterest::VisibleDirectory
            | BrowserInterest::ExpandedDirectory
    )
}

pub(super) fn reachability_axis(axis: BrowserLimitReason, server_remaining: bool) -> bool {
    matches!(
        axis,
        BrowserLimitReason::Requests | BrowserLimitReason::Entries | BrowserLimitReason::Bytes
    ) || (axis == BrowserLimitReason::Deadline && server_remaining)
}

#[derive(Clone, Copy)]
pub(super) struct AcquisitionPolicy {
    pub count: u32,
    pub interval: Duration,
}

impl AcquisitionPolicy {
    /// The synthetic Driver fallback uses D-H5's independent automatic
    /// interval. Production uses the shared Host budget instead of this debit;
    /// the generic request-rate window is never a credential interval.
    pub fn from_browser(policy: &BrowserPolicy) -> Option<Self> {
        let (PolicyValue::Decided(scheduler), PolicyValue::Decided(calibration)) =
            (&policy.scheduler, &policy.calibration)
        else {
            return None;
        };
        (scheduler.credential_acquisitions_per_binding > 0
            && scheduler.rate_interval.as_millis() > 0
            && calibration.backoff_max.as_millis() > 0)
            .then_some(Self {
                count: crate::workspace_browser::policy::hdfs::AUTOMATIC_ACQUISITIONS,
                interval: crate::workspace_browser::policy::hdfs::AUTOMATIC_INTERVAL,
            })
    }
}

struct Acquisitions {
    next_automatic: Option<Tick>,
    retry_after: Option<Tick>,
    consecutive_failures: u32,
    paused: Option<BrowserFailure>,
    failure_epoch: Option<u64>,
}

impl Default for Acquisitions {
    fn default() -> Self {
        Self {
            next_automatic: None,
            retry_after: None,
            consecutive_failures: 0,
            paused: None,
            failure_epoch: Some(0),
        }
    }
}

/// One original Binding, shared by all of its directory Drivers/Windows.
/// No secret, automatic timer, Generation cache or unbounded key map.
pub(crate) struct BindingBudget {
    pub(super) binding: BindingRevision,
    policy: Option<AcquisitionPolicy>,
    backoff_max: Duration,
    permission_recheck: Option<Duration>,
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
            policy: Some(AcquisitionPolicy { count, interval }),
            backoff_max: backoff,
            permission_recheck: Some(interval),
            state: Mutex::default(),
        }
    }

    pub fn from_browser(binding: BindingRevision, policy: &BrowserPolicy) -> Self {
        let calibration = match &policy.calibration {
            PolicyValue::Decided(value) => Some(value),
            PolicyValue::PendingD8 => None,
        };
        Self {
            binding,
            policy: AcquisitionPolicy::from_browser(policy),
            // Synthetic fallback only: a finite failure cooldown, never the
            // production Host's D-H5 budget/backoff or an acquisition grant.
            // Incomplete policies admit no automatic acquisition.
            backoff_max: calibration
                .filter(|value| value.backoff_max.as_millis() > 0)
                .map_or(PENDING_POLICY_BACKOFF_MAX, |value| value.backoff_max),
            permission_recheck: calibration
                .filter(|value| value.permission_recheck_interval.as_millis() > 0)
                .map(|value| {
                    value
                        .permission_recheck_interval
                        .max(crate::workspace_browser::policy::hdfs::PERMISSION_RECHECK)
                }),
            state: Mutex::default(),
        }
    }

    fn check(
        &self,
        state: &Acquisitions,
        now: Tick,
        class: BrowserInterest,
    ) -> Result<(), BrowserFailure> {
        if let Some(failure) = &state.paused {
            return Err(failure.clone());
        }
        if state.retry_after.is_some_and(|until| now < until) {
            return Err(failure(BrowserErrorCode::EndpointUnavailable));
        }
        if automatic(class)
            && (self.policy.is_none() || state.next_automatic.is_some_and(|next| now < next))
        {
            return Err(limited(BrowserLimitReason::Authorization));
        }
        Ok(())
    }

    /// Pure preflight BEFORE a channel wait; no acquisition debit or reservation.
    pub(super) fn preflight(
        &self,
        now: Tick,
        class: BrowserInterest,
    ) -> Result<(), BrowserFailure> {
        let state = self
            .state
            .lock()
            .map_err(|_| failure(BrowserErrorCode::Protocol))?;
        self.check(&state, now, class)
    }

    pub(super) fn admit(&self, now: Tick, class: BrowserInterest) -> Result<(), BrowserFailure> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| failure(BrowserErrorCode::Protocol))?;
        self.check(&state, now, class)?;
        if automatic(class) {
            let policy = self
                .policy
                .ok_or_else(|| limited(BrowserLimitReason::Authorization))?;
            // A constant-space, no-burst rate: at most count in ANY half-open
            // interval, including across fixed-window boundaries. No token
            // refill can admit two adjacent bursts; explicit gestures use none.
            let spacing = millis(policy.interval)?.div_ceil(u64::from(policy.count));
            state.next_automatic = Some(add(now, Duration::from_millis(spacing))?);
        }
        Ok(())
    }

    pub(super) fn permission_retry_after(&self, now: Tick) -> Option<Tick> {
        self.permission_recheck
            .map(|interval| add(now, interval).unwrap_or(Tick(u64::MAX)))
    }

    pub(super) fn failed(&self, error: &BrowserFailure, now: Tick) {
        let mut entropy = [0; 8];
        if error.code == BrowserErrorCode::EndpointUnavailable
            && getrandom::fill(&mut entropy).is_err()
        {
            self.failed_with_entropy(error, now, None);
            return;
        }
        self.failed_with_entropy(error, now, Some(u64::from_ne_bytes(entropy)));
    }

    pub(super) fn failed_with_entropy(
        &self,
        error: &BrowserFailure,
        now: Tick,
        sample: Option<u64>,
    ) {
        if let Ok(mut state) = self.state.lock() {
            match error.code {
                BrowserErrorCode::Unauthorized
                | BrowserErrorCode::TrustChanged
                | BrowserErrorCode::Revoked => {
                    state.paused = Some(error.clone());
                }
                BrowserErrorCode::EndpointUnavailable => {
                    state.failure_epoch =
                        state.failure_epoch.and_then(|epoch| epoch.checked_add(1));
                    let maximum = millis(self.backoff_max).unwrap_or(u64::MAX).max(1);
                    let exponent = state.consecutive_failures.min(5);
                    let cap = maximum
                        .div_ceil(32)
                        .saturating_mul(1 << exponent)
                        .min(maximum);
                    let low = cap.div_ceil(2);
                    // Jitter entropy is not authentication. On entropy loss,
                    // wait the finite maximum without jitter, never latch a
                    // permanent Protocol/authentication pause.
                    let delay = sample.map_or(maximum, |value| low + value % (cap - low + 1));
                    state.retry_after =
                        Some(add(now, Duration::from_millis(delay)).unwrap_or(Tick(u64::MAX)));
                    state.consecutive_failures = state.consecutive_failures.saturating_add(1);
                }
                _ => {}
            }
        }
    }

    #[cfg(test)]
    pub(super) fn failed_with_sample(&self, error: &BrowserFailure, now: Tick, sample: u64) {
        self.failed_with_entropy(error, now, Some(sample));
    }

    pub(super) fn recovery_epoch(&self) -> Result<Option<u64>, BrowserFailure> {
        Ok(self
            .state
            .lock()
            .map_err(|_| failure(BrowserErrorCode::Protocol))?
            .failure_epoch)
    }

    pub(super) fn succeeded(&self, observed_epoch: Option<u64>) {
        // A delayed finish of an older successful traversal cannot erase
        // another directory's newer network failure. Exhaustion fails shut.
        if let Ok(mut state) = self.state.lock()
            && observed_epoch.is_some()
            && observed_epoch == state.failure_epoch
        {
            state.consecutive_failures = 0;
            state.retry_after = None;
            // Never clear a hard authentication/revocation pause here.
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
    limits.connect = limits.connect.min(HDFS_DISCOVERY_CEILINGS.connect);
    limits.handshake_input_bytes = limits
        .handshake_input_bytes
        .min(HDFS_DISCOVERY_CEILINGS.socket_bytes)
        .min(limits.source_bytes);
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
