//! Process-wide admission for published Session structure accounts.
//!
//! Windows retain their own Sessions. Each published account owns one permit
//! from this shared ledger; closing the Session or dropping its Workbench
//! releases the permit without requiring an async cleanup task.

use std::sync::{Arc, Mutex};

use prisena_capture::RetainedAccount;
use prisena_model::{CommandResult, OpenBudgetPolicy};

#[derive(Clone, Default)]
pub(super) struct ProcessSessionAdmission {
    usage: Arc<Mutex<Usage>>,
}

#[derive(Default)]
struct Usage {
    sessions: u64,
    retained_bytes: u64,
}

pub(super) struct PublishedSessionAccount {
    pub(super) account: RetainedAccount,
    usage: Arc<Mutex<Usage>>,
}

impl ProcessSessionAdmission {
    /// Check the shared Session count before any format begins capture. The
    /// returned retained-byte headroom is consumed only by local standalone
    /// Parquet Opens. This does not reserve capacity: concurrent Opens still
    /// compete at `admit`, and later closes do not enlarge an existing hint.
    pub(super) fn remaining_at_open(&self, policy: &OpenBudgetPolicy) -> CommandResult<u64> {
        let usage = self
            .usage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if usage.sessions >= u64::from(policy.process.sessions) {
            return Err(format!(
                "Open process admission rejected Session count: attempted {}, limit {} under policy `{}`",
                usage.sessions.saturating_add(1),
                policy.process.sessions,
                policy.policy_version
            ));
        }
        Ok(policy
            .process
            .retained_bytes
            .saturating_sub(usage.retained_bytes))
    }

    /// Reserve against the publishing attempt's frozen policy. The returned
    /// account rolls back the reservation if publication loses to cancellation.
    pub(super) fn admit(
        &self,
        account: RetainedAccount,
        policy: &OpenBudgetPolicy,
    ) -> CommandResult<PublishedSessionAccount> {
        let mut usage = self
            .usage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let sessions = usage
            .sessions
            .checked_add(1)
            .ok_or_else(|| "Open process Session accounting overflowed".to_string())?;
        if sessions > u64::from(policy.process.sessions) {
            return Err(format!(
                "Open process admission rejected Session count: attempted {sessions}, limit {} under policy `{}`",
                policy.process.sessions, policy.policy_version
            ));
        }
        let retained_bytes = usage
            .retained_bytes
            .checked_add(account.retained.retained_bytes)
            .ok_or_else(|| "Open process retained-byte accounting overflowed".to_string())?;
        if retained_bytes > policy.process.retained_bytes {
            return Err(format!(
                "Open process admission rejected retained bytes: attempted {retained_bytes}, limit {} under policy `{}`",
                policy.process.retained_bytes, policy.policy_version
            ));
        }
        usage.sessions = sessions;
        usage.retained_bytes = retained_bytes;
        Ok(PublishedSessionAccount {
            account,
            usage: Arc::clone(&self.usage),
        })
    }
}

impl Drop for PublishedSessionAccount {
    fn drop(&mut self) {
        let mut usage = self
            .usage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let owned_session = usage.sessions >= 1;
        let owned_bytes = usage.retained_bytes >= self.account.retained.retained_bytes;
        usage.sessions = usage.sessions.saturating_sub(1);
        usage.retained_bytes = usage
            .retained_bytes
            .saturating_sub(self.account.retained.retained_bytes);
        drop(usage);

        // Restore both ledger axes and release the lock before diagnosing an
        // invariant violation. A destructor running during unwind must not
        // turn the original panic into a double-panic process abort.
        if !std::thread::panicking() {
            debug_assert!(
                owned_session,
                "a published Session account owns one process permit"
            );
            debug_assert!(
                owned_bytes,
                "a published Session account retains its process byte permit"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use prisena_capture::RetainedAudit;

    use super::*;

    fn account(retained_bytes: u64) -> RetainedAccount {
        RetainedAccount {
            policy_version: "test-process-admission".to_owned(),
            retained: RetainedAudit {
                retained_bytes,
                witnessed_subjects: 1,
                provider_paths: 1,
                opaque_handles: 0,
            },
            paimon_retained: Default::default(),
            iceberg_retained: Default::default(),
            delta_retained: Default::default(),
            hudi_retained: Default::default(),
            peak_accounted_bytes: retained_bytes,
            metadata_source_read_bytes: 0,
            peak_blocking_tasks: 0,
            peak_open_subjects: 0,
            elapsed_millis: 0,
        }
    }

    #[test]
    fn opening_snapshot_does_not_reserve_and_final_admission_remains_authoritative() {
        let admission = ProcessSessionAdmission::default();
        let mut policy = OpenBudgetPolicy::default();
        policy.process.sessions = 1;
        let first_snapshot = admission
            .remaining_at_open(&policy)
            .expect("first independent Open can observe free capacity");
        let second_snapshot = admission
            .remaining_at_open(&policy)
            .expect("observing capacity does not reserve a Session slot");
        assert_eq!(first_snapshot, second_snapshot);
        let published = admission
            .admit(account(8), &policy)
            .expect("one candidate wins final admission");
        assert!(admission.admit(account(8), &policy).is_err());
        assert!(admission.remaining_at_open(&policy).is_err());
        drop(published);
        assert_eq!(
            admission.remaining_at_open(&policy).unwrap(),
            first_snapshot,
            "closing the winner restores capacity for a new Open"
        );
    }

    #[test]
    fn drop_clears_both_axes_and_unlocks_before_diagnosing_underflow() {
        for (sessions, retained_bytes, expected_sessions, expected_bytes) in
            [(0, 16, 0, 8), (2, 0, 1, 0)]
        {
            let admission = ProcessSessionAdmission::default();
            let published = admission
                .admit(account(8), &OpenBudgetPolicy::default())
                .expect("create one real process permit");
            {
                let mut usage = admission.usage.lock().unwrap();
                usage.sessions = sessions;
                usage.retained_bytes = retained_bytes;
            }
            let result = catch_unwind(AssertUnwindSafe(|| drop(published)));
            assert_eq!(result.is_err(), cfg!(debug_assertions));
            let usage = admission
                .usage
                .lock()
                .expect("the debug diagnostic runs after releasing the ledger lock");
            assert_eq!(usage.sessions, expected_sessions);
            assert_eq!(usage.retained_bytes, expected_bytes);
        }
    }

    #[test]
    fn drop_during_unwind_preserves_the_original_panic() {
        const CHILD_MARKER: &str = "PRISENA_PROCESS_ADMISSION_UNWIND_CHILD";
        const TEST_NAME: &str =
            "session_admission::tests::drop_during_unwind_preserves_the_original_panic";
        if std::env::var(CHILD_MARKER).as_deref() != Ok(TEST_NAME) {
            // Isolate the deliberate invariant violation so a regression that
            // double-panics fails this test instead of aborting the whole suite.
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", TEST_NAME, "--nocapture"])
                .env(CHILD_MARKER, TEST_NAME)
                .output()
                .expect("run the isolated destructor-unwind scenario");
            assert!(
                output.status.success(),
                "the destructor aborted during unwind: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }

        let admission = ProcessSessionAdmission::default();
        let published = admission
            .admit(account(8), &OpenBudgetPolicy::default())
            .expect("create one real process permit");
        {
            let mut usage = admission.usage.lock().unwrap();
            usage.sessions = 0;
            usage.retained_bytes = 0;
        }
        let result = catch_unwind(AssertUnwindSafe(move || {
            let _published = published;
            panic!("original operation panic");
        }));
        let error = result.expect_err("the original operation still unwinds");
        assert_eq!(
            error.downcast_ref::<&str>(),
            Some(&"original operation panic")
        );
        let usage = admission
            .usage
            .lock()
            .expect("destructor cleanup leaves the ledger lock usable");
        assert_eq!(usage.sessions, 0);
        assert_eq!(usage.retained_bytes, 0);
    }
}
