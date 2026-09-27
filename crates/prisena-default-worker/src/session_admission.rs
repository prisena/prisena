//! Worker-epoch Session retention admission shared by every format adapter.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use prisena_format_worker_runtime::{AdapterFailure, AdapterReadPolicy};

const MIB: u64 = 1024 * 1024;

#[derive(Default)]
pub(crate) struct SessionAdmission {
    sessions: Mutex<BTreeMap<String, u64>>,
}

impl SessionAdmission {
    #[cfg(any(feature = "format-parquet", test))]
    pub(crate) fn retained_headroom(
        &self,
        policy: AdapterReadPolicy,
    ) -> Result<u64, AdapterFailure> {
        let process_limit = process_limit(policy)?;
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        let retained = retained_total(&sessions)?;
        Ok(process_limit.saturating_sub(retained))
    }

    pub(crate) fn reserve(
        self: &Arc<Self>,
        session_id: &str,
        retained_bytes: u64,
        policy: AdapterReadPolicy,
    ) -> Result<SessionReservation, AdapterFailure> {
        let session_limit = policy
            .session_retained_mib
            .checked_mul(MIB)
            .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "session"))?;
        let process_limit = process_limit(policy)?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        if retained_bytes > session_limit {
            return Err(AdapterFailure::new("sessionRetentionLimit", "open"));
        }
        if sessions.contains_key(session_id) {
            return Err(AdapterFailure::new("duplicateSession", "session"));
        }
        if sessions.len() as u64 >= policy.process_sessions {
            return Err(AdapterFailure::new("workerSessionLimit", "open"));
        }
        if retained_total(&sessions)?
            .checked_add(retained_bytes)
            .is_none_or(|total| total > process_limit)
        {
            return Err(AdapterFailure::new("workerRetentionLimit", "open"));
        }
        sessions.insert(session_id.to_owned(), retained_bytes);
        Ok(SessionReservation {
            admission: Arc::clone(self),
            session_id: Some(session_id.to_owned()),
        })
    }

    pub(crate) fn release(&self, session_id: &str) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.remove(session_id);
        }
    }
}

pub(crate) struct SessionReservation {
    admission: Arc<SessionAdmission>,
    session_id: Option<String>,
}

impl SessionReservation {
    pub(crate) fn commit(mut self) {
        self.session_id = None;
    }
}

impl Drop for SessionReservation {
    fn drop(&mut self) {
        if let Some(session_id) = self.session_id.take() {
            self.admission.release(&session_id);
        }
    }
}

fn process_limit(policy: AdapterReadPolicy) -> Result<u64, AdapterFailure> {
    policy
        .process_retained_mib
        .checked_mul(MIB)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "worker"))
}

fn retained_total(sessions: &BTreeMap<String, u64>) -> Result<u64, AdapterFailure> {
    sessions.values().try_fold(0_u64, |total, retained| {
        total
            .checked_add(*retained)
            .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "worker"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(process_sessions: u64) -> AdapterReadPolicy {
        AdapterReadPolicy {
            session_retained_mib: 1,
            process_retained_mib: 2,
            process_sessions,
            open_deadline_seconds: 30,
            evidence_window_rows: 100,
        }
    }

    #[test]
    fn reservations_share_one_worker_epoch_and_roll_back_uncommitted_slots() {
        let admission = Arc::new(SessionAdmission::default());
        admission.reserve("first", 128, policy(2)).unwrap().commit();
        assert!(admission.reserve("second", 128, policy(1)).is_err());

        let pending = admission.reserve("second", 128, policy(2)).unwrap();
        drop(pending);
        admission
            .reserve("second", 128, policy(2))
            .unwrap()
            .commit();
        admission.release("first");
        admission.release("second");
        assert_eq!(admission.retained_headroom(policy(2)).unwrap(), 2 * MIB);
    }
}
