//! The Sessions one plugin adapter retains in its Worker process.
//!
//! Every document plugin keeps the same bookkeeping around its own Session
//! facts: publication admits the retained bytes under the Open's frozen
//! policy and refuses an id already held, a Session-bound read checks the
//! Window that owns it. Legacy releases return admission immediately; opt-in
//! covered Sessions keep the one original admission through last actual Drop.
//! The store owns that; an adapter keeps only what its format retains (`S`). The common runtime's own Session registry stays the
//! authority on which Sessions exist in this epoch.

use std::collections::BTreeMap;
use std::mem::size_of;
use std::ops::Deref;
use std::sync::{Arc, Mutex};

use prisena_capture::{CaptureFailure, CaptureRuntime, ResourceDelta, RetainedAudit};

use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_worker_runtime::{AdapterFailure, AdapterReadPolicy};

use crate::query_funding::arc_layout;
use crate::session_admission::{AdmissionOwnership, CommittedSessionAdmission, SessionAdmission};

struct Retained<S> {
    window_id: String,
    session: Arc<S>,
    ownership: AdmissionOwnership,
}

/// Estimate an ordinary retained Session from its inline value and the
/// plugin's allowances for separately retained storage. Saturation keeps
/// overflow above any admitted Session budget.
pub fn estimate_retained_session<S>(heap_bytes: impl IntoIterator<Item = u64>) -> u64 {
    heap_bytes
        .into_iter()
        .fold(std::mem::size_of::<S>() as u64, u64::saturating_add)
}

pub struct SessionStore<S> {
    sessions: Mutex<BTreeMap<String, Retained<S>>>,
    admission: Arc<SessionAdmission>,
}

impl<S> SessionStore<S> {
    pub fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
        }
    }

    /// The retained bytes this Worker epoch still admits under `policy`,
    /// which an Open can bound its capture by before it publishes.
    pub fn retained_headroom(&self, policy: AdapterReadPolicy) -> Result<u64, AdapterFailure> {
        self.admission.retained_headroom(policy)
    }

    /// Publish one complete, validated Session for the Window that opened
    /// it: admit `retained_bytes` under `policy`, refuse an id this store
    /// already holds, and keep it until it is released.
    pub fn publish(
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
                ownership: AdmissionOwnership::Legacy,
            },
        );
        reservation.commit();
        Ok(())
    }

    /// The Session `session_id`, whichever Window holds it: a retained
    /// projection, whose owner the Host already checked.
    pub fn get(&self, session_id: &str, subject: &str) -> Result<Arc<S>, AdapterFailure> {
        self.find(session_id, subject, |_| Ok(()))
    }

    /// The Session `session_id` as the Job's owner Window holds it; a Job
    /// that names no Window, or another one, is refused.
    pub fn owned(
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

    /// Remove lookup immediately. Legacy admission is returned as before;
    /// covered admission remains with the last actual covered Session owner.
    pub fn release_session(&self, session_id: &str) {
        let removed = self
            .sessions
            .lock()
            .ok()
            .and_then(|mut sessions| sessions.remove_entry(session_id));
        if let Some((id, retained)) = removed {
            self.release_removed(id, retained);
        }
    }

    /// Drop what one owner holds. Destructors run outside the store lock and
    /// repeated cleanup cannot release an owned record behind its live token.
    pub fn release_owner(&self, owner: &OwnerReference) {
        let Ok(mut sessions) = self.sessions.lock() else {
            return;
        };
        // This bounded list is existing shared registry cleanup bookkeeping,
        // not source payload, another retention pool or a per-Session lock.
        let mut removed = Vec::new();
        match OwnerKind::try_from(owner.kind).ok() {
            Some(OwnerKind::Process) => sessions.retain(|id, retained| {
                let keep = Some(retained.window_id.as_str()) != owner.window_id.as_deref();
                if !keep {
                    // Clone only the existing Arc counter. This ensures map
                    // removal cannot run the final format destructor in lock.
                    // The bounded key copy is the pre-existing cleanup-list
                    // bookkeeping; no source-owned Window string is cloned.
                    removed.push((id.clone(), retained.session.clone(), retained.ownership));
                }
                keep
            }),
            Some(OwnerKind::Session) => {
                if let Some(id) = &owner.owner_id
                    && let Some((id, retained)) = sessions.remove_entry(id)
                {
                    removed.push((id, retained.session, retained.ownership));
                }
            }
            _ => {}
        }
        drop(sessions);
        for (id, session, ownership) in removed {
            match ownership {
                AdmissionOwnership::Owned => {
                    // The Session-owner branch moved the ORIGINAL paid key;
                    // the process branch holds only its framework copy. Both
                    // can die before the last covered value/token is dropped.
                    drop(id);
                    drop(session);
                }
                AdmissionOwnership::Legacy => {
                    drop(session);
                    self.admission.release(&id);
                }
            }
        }
    }

    fn release_removed(&self, id: String, retained: Retained<S>) {
        // No format destructor runs under the store lock. An owned original
        // store-key is itself paid payload and must die before token refund.
        match retained.ownership {
            AdmissionOwnership::Owned => {
                drop(id);
                drop(retained);
            }
            AdmissionOwnership::Legacy => {
                drop(retained);
                self.admission.release(&id);
            }
        }
    }
}

impl<S> Drop for SessionStore<S> {
    fn drop(&mut self) {
        // Exclusive access, NOT a held MutexGuard. Destroy each original key
        // explicitly before its value/token; do not depend on private std tree
        // key/value destruction order. A poisoned store still owns real values.
        // A poisoned ADMISSION ledger remains conservatively charged by token
        // Drop, which never clears or recovers unknown accounting state.
        let sessions = self
            .sessions
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while let Some((id, retained)) = sessions.pop_first() {
            drop(id);
            drop(retained);
        }
        // Preserve legacy whole-store Drop behavior: no new legacy refund API
        // or semantics. Owned values return only their unique original record.
    }
}

/// A format Session and its one original retained-admission owner, in one Arc.
/// No mutable Deref, into_inner or token extraction is exposed. Format payloads
/// and held descriptors drop before the last field returns the original bill.
pub struct CoveredSession<S> {
    value: S,
    admission: CommittedSessionAdmission,
}

impl<S> Deref for CoveredSession<S> {
    type Target = S;

    fn deref(&self) -> &S {
        &self.value
    }
}

/// Preparation preserves either the original capture cause or admission cause.
#[derive(Debug)]
pub enum CoveredSessionError {
    Capture(CaptureFailure),
    Admission(AdapterFailure),
}
impl From<CaptureFailure> for CoveredSessionError {
    fn from(error: CaptureFailure) -> Self {
        Self::Capture(error)
    }
}
impl From<AdapterFailure> for CoveredSessionError {
    fn from(error: AdapterFailure) -> Self {
        Self::Admission(error)
    }
}

/// A fully constructed covered Session, still uncallable until the adapter's
/// independent retained remeasurement, seal and final Job/source gates pass.
/// All publication payloads are prepared before seal; publish only moves them.
pub struct CoveredSessionPublication<S> {
    // Clone of this SAME original Open account, held only until publication.
    // No second runtime/allocation, and no capture owner enters the Session.
    capture: CaptureRuntime,
    store_key: String,
    window_id: String,
    session: Arc<CoveredSession<S>>,
    // The ledger owns this already prepared key after the original reserve.
    // Its capacity cannot change while this unique token is alive.
    record_key_capacity: usize,
    payload_audit: RetainedAudit,
    admitted_audit: RetainedAudit,
}

impl<S> CoveredSessionPublication<S> {
    /// Borrow format facts for an independent native final measurement.
    pub fn session(&self) -> &S {
        &self.session.value
    }

    /// Combine that independent measurement with actual owned bookkeeping.
    /// A changed payload or capacity refuses publication; there is no resize or
    /// second reservation after the original admission.
    pub fn retained_audit(
        &self,
        measured_payload: RetainedAudit,
    ) -> Result<RetainedAudit, AdapterFailure> {
        let extra = covered_storage::<S>(
            self.store_key.capacity(),
            self.window_id.capacity(),
            self.session.admission.id_capacity(),
            self.record_key_capacity,
        )?;
        let measured = add_storage(measured_payload, extra)?;
        if measured_payload != self.payload_audit || measured != self.admitted_audit {
            return Err(AdapterFailure::new(
                "sessionRetentionAuditMismatch",
                "session",
            ));
        }
        Ok(measured)
    }
}

impl<S> SessionStore<CoveredSession<S>> {
    /// Prepare one opt-in publication under the ORIGINAL Open capture account.
    /// `payload_audit` includes S's inline storage and all its retained arenas,
    /// but no Arc header or this method's ID/Window/token bookkeeping.
    ///
    /// The caller must have funded S's own construction. This method prepays
    /// every additional source-owned allocation before constructing it. Shared
    /// epoch BTree nodes/native lock bootstrap remain SDK framework bookkeeping;
    /// this source contribution is not a whole-process heap/RSS bound.
    pub fn prepare_covered(
        &self,
        capture: &CaptureRuntime,
        session_id: &str,
        window_id: &str,
        payload_audit: RetainedAudit,
        policy: AdapterReadPolicy,
        session: S,
    ) -> Result<CoveredSessionPublication<S>, CoveredSessionError> {
        let storage = covered_storage::<S>(
            session_id.len(),
            window_id.len(),
            session_id.len(),
            session_id.len(),
        )?;
        let payment = capture.reserve(ResourceDelta::default().retained_bytes(storage))?;
        // Exact-capacity String construction is below the prior original Open
        // payment, not a clone made after final seal. No per-key Arc/native lock.
        let store_key = exact_string(session_id)?;
        let window_id = exact_string(window_id)?;
        let token_key = exact_string(session_id)?;
        let record_key = exact_string(session_id)?;
        let record_key_capacity = record_key.capacity();
        let admitted_audit = add_storage(payload_audit, storage)?;
        let token = self
            .admission
            .reserve_owned(record_key, token_key, admitted_audit.retained_bytes, policy)?
            .commit_owned();
        let publication = CoveredSessionPublication {
            capture: capture.clone(),
            store_key,
            window_id,
            session: Arc::new(CoveredSession {
                value: session,
                admission: token,
            }),
            record_key_capacity,
            payload_audit,
            admitted_audit,
        };
        publication.retained_audit(payload_audit)?;
        payment.commit()?;
        Ok(publication)
    }

    /// Publish only after independent remeasurement, capture seal and current
    /// Job/source gates. This moves prepared ownership, never reserves again or
    /// clones a String/allocates another Arc. Existing map nodes remain shared
    /// registry bookkeeping. Refusal drops format payload before its token.
    pub fn publish_covered(
        &self,
        publication: CoveredSessionPublication<S>,
    ) -> Result<(), AdapterFailure> {
        let progress = publication.capture.progress();
        let sealed_audit = RetainedAudit {
            retained_bytes: progress.retained_bytes,
            witnessed_subjects: progress.witnessed_subjects,
            provider_paths: progress.provider_paths,
            opaque_handles: progress.opaque_handles,
        };
        if !progress.sealed || sealed_audit != publication.admitted_audit {
            return Err(AdapterFailure::new("sessionPublicationUnsealed", "session"));
        }
        publication.session.admission.validate(
            &self.admission,
            &publication.store_key,
            publication.admitted_audit.retained_bytes,
        )?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        if sessions.contains_key(&publication.store_key) {
            return Err(AdapterFailure::new("duplicateSession", "session"));
        }
        let CoveredSessionPublication {
            store_key,
            window_id,
            session,
            ..
        } = publication;
        sessions.insert(
            store_key,
            Retained {
                window_id,
                session,
                ownership: AdmissionOwnership::Owned,
            },
        );
        Ok(())
    }
}

fn exact_string(value: &str) -> Result<String, AdapterFailure> {
    let mut owned = String::new();
    owned
        .try_reserve_exact(value.len())
        .map_err(|_| AdapterFailure::new("sessionPublicationAllocation", "session"))?;
    if owned.capacity() != value.len() {
        return Err(AdapterFailure::new("sessionPublicationStorage", "session"));
    }
    owned.push_str(value);
    Ok(owned)
}

fn covered_storage<S>(
    store_key: usize,
    window_id: usize,
    token_key: usize,
    record_key: usize,
) -> Result<u64, AdapterFailure> {
    arc_layout::<CoveredSession<S>>()
        .ok()
        .and_then(|bytes| bytes.checked_sub(size_of::<S>()))
        .and_then(|bytes| bytes.checked_add(store_key))
        .and_then(|bytes| bytes.checked_add(window_id))
        .and_then(|bytes| bytes.checked_add(token_key))
        .and_then(|bytes| bytes.checked_add(record_key))
        .and_then(|bytes| u64::try_from(bytes).ok())
        .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "session"))
}

fn add_storage(mut audit: RetainedAudit, bytes: u64) -> Result<RetainedAudit, AdapterFailure> {
    audit.retained_bytes = audit
        .retained_bytes
        .checked_add(bytes)
        .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "session"))?;
    Ok(audit)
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
    fn ordinary_estimates_count_inline_and_each_heap_allowance() {
        assert_eq!(estimate_retained_session::<[u8; 16]>([2, 6]), 24);
        assert_eq!(estimate_retained_session::<[u8; 16]>([u64::MAX]), u64::MAX);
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

#[cfg(test)]
#[path = "session_store_covered_tests.rs"]
mod covered_tests;
