//! Worker-epoch Session retention admission shared by every format adapter.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use prisena_format_worker_runtime::{AdapterFailure, AdapterReadPolicy};

const MIB: u64 = 1024 * 1024;

#[derive(Default)]
pub struct SessionAdmission {
    sessions: Mutex<BTreeMap<String, AdmissionRecord>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AdmissionOwnership {
    Legacy,
    Owned,
}

#[derive(Debug)]
struct AdmissionRecord {
    retained_bytes: u64,
    ownership: AdmissionOwnership,
}

enum ReservationKeys<'a> {
    Legacy(&'a str),
    Owned {
        record_key: String,
        token_key: String,
    },
}
impl ReservationKeys<'_> {
    fn id(&self) -> &str {
        match self {
            Self::Legacy(id) => id,
            Self::Owned { record_key, .. } => record_key,
        }
    }
    fn into_owned(self) -> (String, String, AdmissionOwnership) {
        match self {
            Self::Legacy(id) => (id.to_owned(), id.to_owned(), AdmissionOwnership::Legacy),
            Self::Owned {
                record_key,
                token_key,
            } => (record_key, token_key, AdmissionOwnership::Owned),
        }
    }
}

impl SessionAdmission {
    pub fn retained_headroom(&self, policy: AdapterReadPolicy) -> Result<u64, AdapterFailure> {
        let process_limit = process_limit(policy)?;
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        let retained = retained_total(&sessions)?;
        Ok(process_limit.saturating_sub(retained))
    }

    pub fn reserve(
        self: &Arc<Self>,
        session_id: &str,
        retained_bytes: u64,
        policy: AdapterReadPolicy,
    ) -> Result<SessionReservation, AdapterFailure> {
        self.reserve_keys(ReservationKeys::Legacy(session_id), retained_bytes, policy)
    }

    // Keys are already paid and allocated by the original Open. No String clone
    // or new per-Session Arc/lock is hidden in this transition.
    pub(crate) fn reserve_owned(
        self: &Arc<Self>,
        record_key: String,
        token_key: String,
        retained_bytes: u64,
        policy: AdapterReadPolicy,
    ) -> Result<OwnedSessionReservation, AdapterFailure> {
        if record_key != token_key {
            return Err(AdapterFailure::new("sessionAdmissionMismatch", "session"));
        }
        self.reserve_keys(
            ReservationKeys::Owned {
                record_key,
                token_key,
            },
            retained_bytes,
            policy,
        )
        .map(OwnedSessionReservation)
    }

    fn reserve_keys(
        self: &Arc<Self>,
        keys: ReservationKeys<'_>,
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
        if sessions.contains_key(keys.id()) {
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
        let (record_key, token_key, ownership) = keys.into_owned();
        // Existing epoch-map node/split bookkeeping is shared SDK framework
        // storage. New source-owned key payloads arrive prepaid from the Open.
        sessions.insert(
            record_key,
            AdmissionRecord {
                retained_bytes,
                ownership,
            },
        );
        Ok(SessionReservation {
            admission: Arc::clone(self),
            session_id: Some(token_key),
            ownership,
        })
    }

    /// Return a legacy publication's admission. An owned publication can only
    /// return its original record through its private unique RAII token.
    pub fn release(&self, session_id: &str) {
        self.release_if(session_id, AdmissionOwnership::Legacy);
    }

    fn release_if(&self, session_id: &str, ownership: AdmissionOwnership) {
        // A poisoned account stays conservatively charged. Drop must not panic
        // or erase unknown state to make capacity available again.
        if let Ok(mut sessions) = self.sessions.lock()
            && sessions
                .get(session_id)
                .is_some_and(|record| record.ownership == ownership)
        {
            sessions.remove(session_id);
        }
    }

    fn owned_bytes(&self, session_id: &str) -> Result<u64, AdapterFailure> {
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        sessions
            .get(session_id)
            .filter(|record| record.ownership == AdmissionOwnership::Owned)
            .map(|record| record.retained_bytes)
            .ok_or_else(|| AdapterFailure::new("sessionAdmissionMismatch", "session"))
    }
}

pub struct SessionReservation {
    admission: Arc<SessionAdmission>,
    session_id: Option<String>,
    ownership: AdmissionOwnership,
}

impl SessionReservation {
    pub fn commit(mut self) {
        self.session_id = None;
    }
}

impl Drop for SessionReservation {
    fn drop(&mut self) {
        if let Some(session_id) = self.session_id.take() {
            self.admission.release_if(&session_id, self.ownership);
        }
    }
}

/// The unique, non-cloneable owner of one original Session retention record.
/// It grants no source authority. Covered Session storage drops before this
/// token; removing a lookup does not release this bill.
pub struct CommittedSessionAdmission {
    admission: Arc<SessionAdmission>,
    session_id: String,
}

pub(crate) struct OwnedSessionReservation(SessionReservation);

impl OwnedSessionReservation {
    pub(crate) fn commit_owned(mut self) -> CommittedSessionAdmission {
        let session_id = self
            .0
            .session_id
            .take()
            .expect("an owned Session reservation commits only once");
        CommittedSessionAdmission {
            admission: Arc::clone(&self.0.admission),
            session_id,
        }
    }
}

impl CommittedSessionAdmission {
    pub(crate) fn id(&self) -> &str {
        &self.session_id
    }

    pub(crate) fn id_capacity(&self) -> usize {
        self.session_id.capacity()
    }

    pub(crate) fn validate(
        &self,
        admission: &Arc<SessionAdmission>,
        session_id: &str,
        retained_bytes: u64,
    ) -> Result<(), AdapterFailure> {
        if !Arc::ptr_eq(&self.admission, admission)
            || self.id() != session_id
            || self.admission.owned_bytes(session_id)? != retained_bytes
        {
            return Err(AdapterFailure::new("sessionAdmissionMismatch", "session"));
        }
        Ok(())
    }
}

impl Drop for CommittedSessionAdmission {
    fn drop(&mut self) {
        self.admission
            .release_if(&self.session_id, AdmissionOwnership::Owned);
    }
}

fn process_limit(policy: AdapterReadPolicy) -> Result<u64, AdapterFailure> {
    policy
        .process_retained_mib
        .checked_mul(MIB)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "worker"))
}

fn retained_total(sessions: &BTreeMap<String, AdmissionRecord>) -> Result<u64, AdapterFailure> {
    sessions.values().try_fold(0_u64, |total, retained| {
        total
            .checked_add(retained.retained_bytes)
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

    #[test]
    fn unique_owned_token_keeps_original_record_and_legacy_release_cannot_refund_it() {
        let admission = Arc::new(SessionAdmission::default());
        let pending = admission
            .reserve_owned("owned".into(), "owned".into(), 333, policy(1))
            .unwrap();
        assert_eq!(
            admission.retained_headroom(policy(1)).unwrap(),
            2 * MIB - 333
        );
        let token = pending.commit_owned();
        admission.release("owned");
        assert_eq!(
            admission.retained_headroom(policy(1)).unwrap(),
            2 * MIB - 333
        );
        assert_eq!(
            admission.reserve("owned", 1, policy(1)).err().unwrap().code,
            "duplicateSession"
        );
        assert_eq!(
            admission.reserve("next", 1, policy(1)).err().unwrap().code,
            "workerSessionLimit"
        );
        token.validate(&admission, "owned", 333).unwrap();
        assert!(token.validate(&admission, "owned", 332).is_err());
        assert!(
            token
                .validate(&Arc::new(SessionAdmission::default()), "owned", 333)
                .is_err()
        );
        drop(token);
        assert_eq!(admission.retained_headroom(policy(1)).unwrap(), 2 * MIB);
        drop(admission.reserve("next", 1, policy(1)).unwrap());
    }

    #[test]
    fn abandoned_owned_reservation_rolls_back_and_owned_keys_must_agree() {
        let admission = Arc::new(SessionAdmission::default());
        assert_eq!(
            admission
                .reserve_owned("record".into(), "other".into(), 1, policy(1))
                .err()
                .unwrap()
                .code,
            "sessionAdmissionMismatch"
        );
        drop(
            admission
                .reserve_owned("pending".into(), "pending".into(), 555, policy(1))
                .unwrap(),
        );
        assert_eq!(admission.retained_headroom(policy(1)).unwrap(), 2 * MIB);
        admission.reserve("legacy", 12, policy(2)).unwrap().commit();
        let token = admission
            .reserve_owned("owned".into(), "owned".into(), 34, policy(2))
            .unwrap()
            .commit_owned();
        admission.release("owned");
        admission.release("legacy");
        assert_eq!(
            admission.retained_headroom(policy(2)).unwrap(),
            2 * MIB - 34
        );
        drop(token);
        assert_eq!(admission.retained_headroom(policy(2)).unwrap(), 2 * MIB);
    }

    #[test]
    fn poisoned_original_admission_is_not_refunded_or_panicked_by_token_drop() {
        let admission = Arc::new(SessionAdmission::default());
        let token = admission
            .reserve_owned("held".into(), "held".into(), 777, policy(1))
            .unwrap()
            .commit_owned();
        let poison = admission.clone();
        assert!(
            std::thread::spawn(move || {
                let _guard = poison.sessions.lock().unwrap();
                panic!("test poison while original record remains owned");
            })
            .join()
            .is_err()
        );
        drop(token);
        admission.release("held");
        assert!(admission.retained_headroom(policy(1)).is_err());
        let records = admission.sessions.lock().unwrap_err().into_inner();
        assert_eq!(records.get("held").unwrap().retained_bytes, 777);
    }

    #[test]
    fn canceled_original_commit_never_returns_reusable_capture_or_global_credit_before_cleanup() {
        use crate::session_store::{CoveredSessionError, SessionStore};
        use prisena_capture::{
            CaptureFailure, CaptureLimits, CaptureRuntime, ResourceDelta, RetainedAudit,
        };
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::{Duration, Instant};
        struct ObserveDrop {
            capture: CaptureRuntime,
            admission: Arc<SessionAdmission>,
            observations: Arc<AtomicUsize>,
        }
        impl Drop for ObserveDrop {
            fn drop(&mut self) {
                let mut observed = 0;
                if self.capture.progress().reserved_retained_bytes == 0 {
                    observed |= 1;
                }
                if matches!(self.capture.check_live(), Err(CaptureFailure::Canceled)) {
                    observed |= 2;
                }
                if matches!(
                    self.capture
                        .reserve(ResourceDelta::default().retained_bytes(1)),
                    Err(CaptureFailure::Canceled)
                ) {
                    observed |= 4;
                }
                if self.admission.retained_headroom(policy(1)).unwrap() < 2 * MIB {
                    observed |= 8;
                }
                self.observations.store(observed, Ordering::Release);
            }
        }
        let admission = Arc::new(SessionAdmission::default());
        let store = Arc::new(SessionStore::new(admission.clone()));
        let capture = CaptureRuntime::new(
            "cancel-owned-commit",
            CaptureLimits {
                retained_bytes: MIB,
                accounted_high_water_bytes: 2 * MIB,
                metadata_source_read_bytes: MIB,
                witnessed_subjects: 100,
                provider_paths: 100,
                opaque_handles: 100,
                deadline_millis: 30_000,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .unwrap();
        let audit = RetainedAudit {
            retained_bytes: std::mem::size_of::<ObserveDrop>() as u64,
            ..RetainedAudit::default()
        };
        capture
            .reserve(ResourceDelta::default().retained_bytes(audit.retained_bytes))
            .unwrap()
            .commit()
            .unwrap();
        let observations = Arc::new(AtomicUsize::new(0));
        let value = ObserveDrop {
            capture: capture.clone(),
            admission: admission.clone(),
            observations: observations.clone(),
        };
        // The actual SDK preparation can prepay/build keys but cannot insert its
        // one original record until this existing admission lock is released.
        let barrier = admission.sessions.lock().unwrap();
        let worker_capture = capture.clone();
        let work = std::thread::spawn(move || {
            store.prepare_covered(
                &worker_capture,
                "commit-cancel",
                "w",
                audit,
                policy(1),
                value,
            )
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        while capture.progress().reserved_retained_bytes == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(capture.progress().reserved_retained_bytes > 0);
        capture.request_cancel();
        drop(barrier);
        assert!(matches!(
            work.join().unwrap(),
            Err(CoveredSessionError::Capture(CaptureFailure::Canceled))
        ));
        assert_eq!(
            observations.load(Ordering::Acquire),
            15,
            "commit rollback is visible at S Drop, but capture is permanently closed and ORIGINAL global bill still covers S"
        );
        assert_eq!(admission.retained_headroom(policy(1)).unwrap(), 2 * MIB);
        assert!(matches!(
            capture.reserve(ResourceDelta::default().retained_bytes(1)),
            Err(CaptureFailure::Canceled)
        ));
    }
}
