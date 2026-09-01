//! The one adapter from Opening & Resources settings to the Open budget policy.
//!
//! Only the four cross-format limits the settings surface exposes are
//! overlaid; every per-format Parquet and Paimon cap, and every parser-safety
//! rule, stays fixed implementation policy. Replacing the policy affects later
//! Open Attempts only, which is what makes these settings `nextOpen`.

use crate::application_preferences::EffectiveOpenBudget;
use prisena_model::OpenBudgetPolicy;

const BYTES_PER_MEBIBYTE: u64 = 1024 * 1024;
const MILLIS_PER_SECOND: u64 = 1_000;

/// Overlays the settings in effect onto the shipped default policy.
///
/// Values were validated at commit, so the result is valid by construction;
/// the caller still runs the policy's own validation before adopting it.
pub fn open_budget_policy(settings: EffectiveOpenBudget) -> OpenBudgetPolicy {
    let mut policy = OpenBudgetPolicy::default();
    policy.common.session_retained_bytes = settings
        .session_retained_mib
        .saturating_mul(BYTES_PER_MEBIBYTE);
    policy.common.deadline_millis = settings
        .open_deadline_seconds
        .saturating_mul(MILLIS_PER_SECOND);
    policy.process.retained_bytes = settings
        .process_retained_mib
        .saturating_mul(BYTES_PER_MEBIBYTE);
    policy.process.sessions = settings.process_sessions;
    policy
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application_preferences::OpenBudgetSection;

    #[test]
    fn the_registered_defaults_reproduce_the_shipped_policy() {
        let policy = open_budget_policy(OpenBudgetSection::default().effective());
        let shipped = OpenBudgetPolicy::default();

        assert_eq!(
            policy.common.session_retained_bytes,
            shipped.common.session_retained_bytes
        );
        assert_eq!(
            policy.common.deadline_millis,
            shipped.common.deadline_millis
        );
        assert_eq!(
            policy.process.retained_bytes,
            shipped.process.retained_bytes
        );
        assert_eq!(policy.process.sessions, shipped.process.sessions);
        assert!(
            policy.validate().is_ok(),
            "the default overlay must stay a valid policy"
        );
    }

    #[test]
    fn every_exposed_limit_reaches_the_policy() {
        let policy = open_budget_policy(EffectiveOpenBudget {
            session_retained_mib: 192,
            process_retained_mib: 512,
            process_sessions: 4,
            open_deadline_seconds: 30,
        });

        assert_eq!(policy.common.session_retained_bytes, 192 * 1024 * 1024);
        assert_eq!(policy.process.retained_bytes, 512 * 1024 * 1024);
        assert_eq!(policy.process.sessions, 4);
        assert_eq!(policy.common.deadline_millis, 30_000);
        assert!(policy.validate().is_ok());
    }

    #[test]
    fn the_per_format_caps_stay_fixed_policy() {
        let policy = open_budget_policy(EffectiveOpenBudget {
            session_retained_mib: 192,
            process_retained_mib: 512,
            process_sessions: 4,
            open_deadline_seconds: 30,
        });
        let shipped = OpenBudgetPolicy::default();

        assert_eq!(policy.parquet, shipped.parquet);
        assert_eq!(policy.paimon, shipped.paimon);
        assert_eq!(policy.delta, shipped.delta);
        assert_eq!(
            policy.common.witnessed_subjects,
            shipped.common.witnessed_subjects
        );
        assert_eq!(
            policy.common.metadata_source_read_bytes,
            shipped.common.metadata_source_read_bytes
        );
    }

    /// The settings surface must never admit a value the policy then refuses.
    #[test]
    fn every_admitted_range_boundary_produces_a_valid_policy() {
        use crate::application_preferences::{
            MAX_OPEN_DEADLINE_SECONDS, MAX_PROCESS_RETAINED_MIB, MAX_SESSION_RETAINED_MIB,
            MIN_OPEN_DEADLINE_SECONDS, MIN_PROCESS_RETAINED_MIB, MIN_SESSION_RETAINED_MIB,
        };

        for settings in [
            EffectiveOpenBudget {
                session_retained_mib: MIN_SESSION_RETAINED_MIB,
                process_retained_mib: MIN_PROCESS_RETAINED_MIB,
                process_sessions: 1,
                open_deadline_seconds: MIN_OPEN_DEADLINE_SECONDS,
            },
            EffectiveOpenBudget {
                session_retained_mib: MAX_SESSION_RETAINED_MIB,
                process_retained_mib: MAX_PROCESS_RETAINED_MIB,
                process_sessions: 64,
                open_deadline_seconds: MAX_OPEN_DEADLINE_SECONDS,
            },
        ] {
            assert!(
                open_budget_policy(settings).validate().is_ok(),
                "a value the settings surface admits must build a valid policy"
            );
        }
    }
}
