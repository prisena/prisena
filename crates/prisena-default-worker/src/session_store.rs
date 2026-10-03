//! The Sessions one plugin adapter retains in its Worker process.
//!
//! Every document plugin keeps the same bookkeeping around its own Session
//! facts: publication admits the retained bytes under the Open's frozen
//! policy and refuses an id already held, a Session-bound read checks the
//! Window that owns it, and releasing a Session or a whole owner returns its
//! admission. The store owns that; an adapter keeps only what its format
//! retains (`S`). The common runtime's own Session registry stays the
//! authority on which Sessions exist in this epoch.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_worker_runtime::{AdapterFailure, AdapterReadPolicy};

use crate::session_admission::SessionAdmission;

struct Retained<S> {
    window_id: String,
    session: Arc<S>,
}

pub(crate) struct SessionStore<S> {
    sessions: Mutex<BTreeMap<String, Retained<S>>>,
    admission: Arc<SessionAdmission>,
}

impl<S> SessionStore<S> {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
        }
    }

    /// The retained bytes this Worker epoch still admits under `policy`,
    /// which an Open can bound its capture by before it publishes.
    #[cfg(any(feature = "plugin-parquet", test))]
    pub(crate) fn retained_headroom(
        &self,
        policy: AdapterReadPolicy,
    ) -> Result<u64, AdapterFailure> {
        self.admission.retained_headroom(policy)
    }

    /// Publish one complete, validated Session for the Window that opened
    /// it: admit `retained_bytes` under `policy`, refuse an id this store
    /// already holds, and keep it until it is released.
    pub(crate) fn publish(
        &self,
        session_id: &str,
        window_id: &str,
        retained_bytes: u64,
        policy: AdapterReadPolicy,
        session: S,
    ) -> Result<(), AdapterFailure> {
        let reservation = self.admission.reserve(session_id, retained_bytes, policy)?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        if sessions.contains_key(session_id) {
            return Err(AdapterFailure::new("duplicateSession", "session"));
        }
        sessions.insert(
            session_id.to_owned(),
            Retained {
                window_id: window_id.to_owned(),
                session: Arc::new(session),
            },
        );
        reservation.commit();
        Ok(())
    }

    /// The Session `session_id`, whichever Window holds it: a retained
    /// projection, whose owner the Host already checked.
    pub(crate) fn get(&self, session_id: &str, subject: &str) -> Result<Arc<S>, AdapterFailure> {
        self.find(session_id, subject, |_| Ok(()))
    }

    /// The Session `session_id` as the Job's owner Window holds it; a Job
    /// that names no Window, or another one, is refused.
    pub(crate) fn owned(
        &self,
        session_id: &str,
        window_id: Option<&str>,
        subject: &str,
    ) -> Result<Arc<S>, AdapterFailure> {
        self.find(session_id, subject, |owner| {
            if window_id == Some(owner) {
                Ok(())
            } else {
                Err(AdapterFailure::new("sessionOwnerMismatch", subject))
            }
        })
    }

    fn find(
        &self,
        session_id: &str,
        subject: &str,
        owner: impl FnOnce(&str) -> Result<(), AdapterFailure>,
    ) -> Result<Arc<S>, AdapterFailure> {
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", subject))?;
        let retained = sessions
            .get(session_id)
            .ok_or_else(|| AdapterFailure::new("unknownSession", subject))?;
        owner(&retained.window_id)?;
        Ok(Arc::clone(&retained.session))
    }

    /// Drop one Session and return its admission.
    pub(crate) fn release_session(&self, session_id: &str) {
        let removed = self
            .sessions
            .lock()
            .is_ok_and(|mut sessions| sessions.remove(session_id).is_some());
        if removed {
            self.admission.release(session_id);
        }
    }

    /// Drop what one owner holds: a Session, or (owner kind `process`) every
    /// Session of a closing Window. Repeating a release changes nothing.
    pub(crate) fn release_owner(&self, owner: &OwnerReference) {
        let Ok(mut sessions) = self.sessions.lock() else {
            return;
        };
        let mut released = Vec::new();
        match OwnerKind::try_from(owner.kind).ok() {
            Some(OwnerKind::Process) => sessions.retain(|session_id, retained| {
                let keep = Some(retained.window_id.as_str()) != owner.window_id.as_deref();
                if !keep {
                    released.push(session_id.clone());
                }
                keep
            }),
            Some(OwnerKind::Session) => {
                if let Some(session_id) = &owner.owner_id
                    && sessions.remove(session_id).is_some()
                {
                    released.push(session_id.clone());
                }
            }
            _ => {}
        }
        drop(sessions);
        for session_id in released {
            self.admission.release(&session_id);
        }
    }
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

    fn owner(kind: OwnerKind, window: &str, id: &str) -> OwnerReference {
        OwnerReference {
            kind: kind as i32,
            window_id: Some(window.into()),
            owner_id: Some(id.into()),
        }
    }

    #[test]
    fn publication_admits_once_and_owned_reads_check_the_window() {
        let store = SessionStore::new(Arc::new(SessionAdmission::default()));
        store.publish("s1", "w1", 128, policy(4), "facts").unwrap();
        assert_eq!(
            store
                .publish("s1", "w1", 128, policy(4), "again")
                .unwrap_err()
                .code,
            "duplicateSession"
        );
        assert_eq!(*store.owned("s1", Some("w1"), "read").unwrap(), "facts");
        assert_eq!(*store.get("s1", "projection").unwrap(), "facts");
        for window in [Some("w2"), None] {
            let refused = store.owned("s1", window, "read").unwrap_err();
            assert_eq!(
                (refused.code.as_str(), refused.subject.as_str()),
                ("sessionOwnerMismatch", "read")
            );
        }
        assert_eq!(
            store.get("s2", "projection").unwrap_err().code,
            "unknownSession"
        );
    }

    #[test]
    fn releases_return_admission_by_session_and_by_closing_window() {
        let store = SessionStore::new(Arc::new(SessionAdmission::default()));
        store.publish("s1", "w1", 128, policy(2), ()).unwrap();
        store.publish("s2", "w2", 128, policy(2), ()).unwrap();
        // The process admits two Sessions; a third waits for a release.
        assert_eq!(
            store
                .publish("s3", "w1", 128, policy(2), ())
                .unwrap_err()
                .code,
            "workerSessionLimit"
        );

        store.release_owner(&owner(OwnerKind::Process, "w1", "process-1"));
        assert!(store.get("s1", "read").is_err());
        assert!(store.get("s2", "read").is_ok());
        store.publish("s3", "w1", 128, policy(2), ()).unwrap();

        store.release_owner(&owner(OwnerKind::Session, "w2", "s2"));
        store.release_owner(&owner(OwnerKind::Session, "w2", "s2"));
        store.release_session("s3");
        store.release_session("s3");
        assert_eq!(store.retained_headroom(policy(2)).unwrap(), 2 * 1024 * 1024);
    }
}
