//! Worker-epoch Session retention admission shared by every format adapter.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use prisena_format_worker_runtime::{AdapterFailure, AdapterReadPolicy};

const MIB: u64 = 1024 * 1024;

#[derive(Default)]
pub struct SessionAdmission {
    sessions: Mutex<AdmissionState>,
    native_base: prisena_format_worker_runtime::NativeHdfsBaseTracker,
}

// One existing policy-wide index, not another Session allowance. HDFS uses
// this inline source-enumerated index and cached totals without touching old
// legacy BTree nodes. The actual enclosing Arc/control is separately funded.
const INDEX_CAPACITY: usize = prisena_format_plugin_contract::MAX_PROCESS_SESSIONS as usize;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SessionId {
    bytes: [u8; 128],
    len: u8,
}
impl SessionId {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        if !prisena_format_plugin_contract::grpc::valid_wire_id(value, 128) {
            return None;
        }
        let mut bytes = [0; 128];
        bytes[..value.len()].copy_from_slice(value.as_bytes());
        Some(Self {
            bytes,
            len: value.len() as u8,
        })
    }
    pub(crate) fn new(value: &str) -> Result<Self, AdapterFailure> {
        if !prisena_format_plugin_contract::grpc::valid_wire_id(value, 128) {
            return Err(AdapterFailure::new("sessionIdentity", "session"));
        }
        let mut bytes = [0; 128];
        bytes[..value.len()].copy_from_slice(value.as_bytes());
        Ok(Self {
            bytes,
            len: value.len() as u8,
        })
    }
    pub(crate) fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)])
            .expect("validated native Session ID")
    }
}
#[derive(Clone, Copy)]
struct IndexRecord {
    id: SessionId,
    retained: u64,
    ownership: AdmissionOwnership,
    generation: u64,
}
struct AdmissionState {
    legacy: BTreeMap<String, AdmissionRecord>,
    index: [Option<IndexRecord>; INDEX_CAPACITY],
    retained: u64,
    count: usize,
    next_generation: u64,
}
impl Default for AdmissionState {
    fn default() -> Self {
        Self {
            legacy: BTreeMap::new(),
            index: [None; INDEX_CAPACITY],
            retained: 0,
            count: 0,
            next_generation: 1,
        }
    }
}
impl std::ops::Deref for AdmissionState {
    type Target = BTreeMap<String, AdmissionRecord>;
    fn deref(&self) -> &Self::Target {
        &self.legacy
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HdfsAdmissionError {
    Duplicate,
    Overflow,
    SessionLimit,
    ProcessCount,
    ProcessBytes,
    Generation,
    Authority,
    Invariant,
}
impl HdfsAdmissionError {
    fn adapter(self) -> AdapterFailure {
        let (code, subject) = match self {
            Self::Duplicate => ("duplicateSession", "session"),
            Self::Overflow => ("openBudgetOverflow", "session"),
            Self::SessionLimit => ("sessionRetentionLimit", "open"),
            Self::ProcessCount => ("workerSessionLimit", "open"),
            Self::ProcessBytes => ("workerRetentionLimit", "open"),
            Self::Generation => ("sessionGenerationExhausted", "session"),
            Self::Authority => ("readerAuthorityEnded", "session"),
            Self::Invariant => ("adapterState", "session"),
        };
        AdapterFailure::new(code, subject)
    }
}
impl AdmissionState {
    fn reserve_index(
        &mut self,
        id: SessionId,
        retained: u64,
        ownership: AdmissionOwnership,
        policy: AdapterReadPolicy,
    ) -> Result<u64, HdfsAdmissionError> {
        if self.index.iter().flatten().any(|record| record.id == id) {
            return Err(HdfsAdmissionError::Duplicate);
        }
        let session_limit = policy
            .session_retained_mib
            .checked_mul(MIB)
            .ok_or(HdfsAdmissionError::Overflow)?;
        let limit = policy
            .process_retained_mib
            .checked_mul(MIB)
            .ok_or(HdfsAdmissionError::Overflow)?;
        if retained > session_limit {
            return Err(HdfsAdmissionError::SessionLimit);
        }
        if self.count as u64 >= policy.process_sessions {
            return Err(HdfsAdmissionError::ProcessCount);
        }
        let total = self
            .retained
            .checked_add(retained)
            .filter(|total| *total <= limit)
            .ok_or(HdfsAdmissionError::ProcessBytes)?;
        let generation = self.next_generation;
        let next = generation
            .checked_add(1)
            .ok_or(HdfsAdmissionError::Generation)?;
        let slot = self
            .index
            .iter_mut()
            .find(|slot| slot.is_none())
            .ok_or(HdfsAdmissionError::ProcessCount)?;
        *slot = Some(IndexRecord {
            id,
            retained,
            ownership,
            generation,
        });
        self.retained = total;
        self.count += 1;
        self.next_generation = next;
        Ok(generation)
    }
    fn release_index(
        &mut self,
        id: &SessionId,
        ownership: AdmissionOwnership,
        generation: Option<u64>,
    ) -> bool {
        let Some(slot) = self.index.iter().position(|slot| {
            slot.is_some_and(|record| {
                record.id == *id
                    && record.ownership == ownership
                    && generation.is_none_or(|expected| expected == record.generation)
            })
        }) else {
            return false;
        };
        let record = self.index[slot].expect("selected actual admission record");
        let Some(retained) = self.retained.checked_sub(record.retained) else {
            return false;
        };
        let Some(count) = self.count.checked_sub(1) else {
            return false;
        };
        self.index[slot] = None;
        self.retained = retained;
        self.count = count;
        true
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AdmissionOwnership {
    Legacy,
    Owned,
    Hdfs,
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
        let retained = sessions.retained;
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
        let id = SessionId::new(keys.id())?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        let ownership = match &keys {
            ReservationKeys::Legacy(_) => AdmissionOwnership::Legacy,
            ReservationKeys::Owned { .. } => AdmissionOwnership::Owned,
        };
        sessions
            .reserve_index(id, retained_bytes, ownership, policy)
            .map_err(HdfsAdmissionError::adapter)?;
        let (record_key, token_key, ownership) = keys.into_owned();
        // Existing epoch-map node/split bookkeeping is shared SDK framework
        // storage. New source-owned key payloads arrive prepaid from the Open.
        sessions.legacy.insert(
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
            && let Ok(id) = SessionId::new(session_id)
            && sessions.release_index(&id, ownership, None)
        {
            sessions.legacy.remove(session_id);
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

impl prisena_format_worker_runtime::NativeHdfsBaseRoot for SessionAdmission {
    fn native_hdfs_tracker(&self) -> &prisena_format_worker_runtime::NativeHdfsBaseTracker {
        &self.native_base
    }
    fn native_hdfs_tracker_mut(
        &mut self,
    ) -> &mut prisena_format_worker_runtime::NativeHdfsBaseTracker {
        &mut self.native_base
    }
    fn native_hdfs_components(
        &self,
        census: &mut prisena_format_worker_runtime::NativeHdfsBaseCensus,
    ) -> Result<(), prisena_format_worker_runtime::HdfsExecutionError> {
        census.eager_or_lazy_native_mutex(&self.sessions)
    }
}

/// Private current-source publication admission. It inserts no BTree node,
/// creates no String/Arc/native mutex and shares the exact existing policy caps.
pub(crate) struct HdfsSessionAdmission {
    admission: Arc<SessionAdmission>,
    id: SessionId,
    generation: u64,
}
impl SessionAdmission {
    pub(crate) fn reserve_hdfs(
        self: &Arc<Self>,
        execution: &prisena_format_worker_runtime::HdfsExecutionHandle,
        base: &prisena_format_worker_runtime::NativeHdfsBaseUse,
        id: SessionId,
        retained: u64,
        policy: AdapterReadPolicy,
    ) -> Result<HdfsSessionAdmission, HdfsAdmissionError> {
        base.validate_root(execution, self.as_ref())
            .map_err(|_| HdfsAdmissionError::Authority)?;
        base.validate_mutex(execution, &self.sessions)
            .map_err(|_| HdfsAdmissionError::Authority)?;
        let generation = self
            .sessions
            .lock()
            .map_err(|_| HdfsAdmissionError::Invariant)?
            .reserve_index(id, retained, AdmissionOwnership::Hdfs, policy)?;
        Ok(HdfsSessionAdmission {
            admission: self.clone(),
            id,
            generation,
        })
    }
}
impl Drop for HdfsSessionAdmission {
    fn drop(&mut self) {
        // A concrete value destructor interrupted by unwind proves no physical
        // retirement and cannot return shared logical Session capacity.
        if std::thread::panicking() {
            return;
        }
        if let Ok(mut state) = self.admission.sessions.lock() {
            state.release_index(&self.id, AdmissionOwnership::Hdfs, Some(self.generation));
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

    #[test]
    fn one_cached_index_preserves_legacy_owned_hdfs_caps_duplicates_and_generation_aba() {
        let admission = Arc::new(SessionAdmission::default());
        admission
            .reserve("legacy", 101, policy(4))
            .unwrap()
            .commit();
        let owned = admission
            .reserve_owned("owned".into(), "owned".into(), 202, policy(4))
            .unwrap()
            .commit_owned();
        let id = SessionId::parse("hdfs").unwrap();
        let generation = {
            let mut state = admission.sessions.lock().unwrap();
            assert_eq!(
                state.reserve_index(
                    SessionId::parse("legacy").unwrap(),
                    1,
                    AdmissionOwnership::Hdfs,
                    policy(4)
                ),
                Err(HdfsAdmissionError::Duplicate)
            );
            assert_eq!(
                state.reserve_index(
                    SessionId::parse("owned").unwrap(),
                    1,
                    AdmissionOwnership::Hdfs,
                    policy(4)
                ),
                Err(HdfsAdmissionError::Duplicate)
            );
            state
                .reserve_index(id, 303, AdmissionOwnership::Hdfs, policy(4))
                .unwrap()
        };
        assert_eq!(
            admission.retained_headroom(policy(4)).unwrap(),
            2 * MIB - 606
        );
        assert_eq!(
            admission.reserve("hdfs", 1, policy(4)).err().unwrap().code,
            "duplicateSession"
        );
        assert_eq!(
            admission
                .reserve("lowered", 1, policy(2))
                .err()
                .unwrap()
                .code,
            "workerSessionLimit"
        );
        let mut lowered = policy(4);
        lowered.process_retained_mib = 0;
        assert_eq!(admission.retained_headroom(lowered).unwrap(), 0);
        assert_eq!(
            admission.reserve("lowered", 1, lowered).err().unwrap().code,
            "workerRetentionLimit"
        );
        let next = {
            let mut state = admission.sessions.lock().unwrap();
            assert!(state.release_index(&id, AdmissionOwnership::Hdfs, Some(generation)));
            let next = state
                .reserve_index(id, 404, AdmissionOwnership::Hdfs, policy(4))
                .unwrap();
            assert!(!state.release_index(&id, AdmissionOwnership::Hdfs, Some(generation)));
            assert_eq!(state.retained, 707);
            assert_eq!(state.count, 3);
            next
        };
        admission.release("legacy");
        drop(owned);
        {
            let mut state = admission.sessions.lock().unwrap();
            assert_eq!(state.retained, 404);
            assert_eq!(state.count, 1);
            assert!(state.release_index(&id, AdmissionOwnership::Hdfs, Some(next)));
            assert_eq!(state.retained, 0);
            assert_eq!(state.count, 0);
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
        let records = match admission.sessions.lock() {
            Err(poisoned) => poisoned.into_inner(),
            Ok(_) => panic!("the injected admission poison must remain"),
        };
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
