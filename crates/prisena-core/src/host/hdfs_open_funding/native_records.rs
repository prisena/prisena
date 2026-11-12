//! Native records occupy the SAME original funding state. They never enter
//! an ordinary BTreeMap or the four Reader completion slots. Every view keeps
//! the actual funding mutex borrowed; the stored records have no back-edge.
use super::*;
use std::ops::{Deref, DerefMut};

pub(super) struct NativeJobFacts {
    pub(super) sequence: u64,
    pub(super) channel_ended: bool,
    #[cfg(target_os = "macos")]
    pub(super) close: Option<NativeHdfsMetadataCloseOwner>,
}
pub(super) struct NativeStoredJob {
    pub(super) id: String,
    pub(super) record: Option<JobRecord>,
    pub(super) facts: Option<NativeJobFacts>,
    pub(super) output: NativeOutputState,
    pub(super) _payment: Option<super::native_record_copy::CopyPayment>,
}
impl NativeStoredJob {
    /// MOVE the operational close owner while retaining the source-issued
    /// fixed positive End fact in this SAME already-paid inline record shell.
    /// None never upgrades a missing End into a completion fact.
    fn take_operational_facts(&mut self) -> Option<NativeJobFacts> {
        let facts = self.facts.as_mut()?;
        Some(NativeJobFacts {
            sequence: facts.sequence,
            channel_ended: facts.channel_ended,
            #[cfg(target_os = "macos")]
            close: facts.close.take(),
        })
    }
}
#[derive(Default)]
pub(super) struct NativeOutputState {
    fetched: bool,
    publishing: bool,
    unknown: bool,
    acknowledge: bool,
    pending: Option<super::native_output_copy::NativeSessionCandidate>,
    // Semantic ACK alone is not End. This owns the full paid reference until
    // the actual channel End promotes it into the replay/TTL receipt below.
    committed: Option<NativeSettlementFact>,
    unknown_reference: Option<crate::host::retained_current::native_result::NativeReceiptReference>,
    receipt: Option<NativeSettlementFact>,
}
struct NativeSettlementFact {
    acknowledge: bool,
    disposition: AckDisposition,
    attached: bool,
    settled_at: Instant,
    reference: crate::host::retained_current::native_result::NativeReceiptReference,
}
impl NativeSettlementFact {
    fn expired(&self, now: Instant) -> bool {
        if !self.reference.has_complete_owned_operand() {
            return false;
        }
        let reference = self.reference.borrow();
        let valid = reference.object_sha256.len() == 32
            && reference
                .result_id
                .as_deref()
                .is_some_and(|id| valid_wire_id(id, 128))
            && (!self.attached
                || self.acknowledge
                    && matches!(
                        self.disposition,
                        AckDisposition::Claimed | AckDisposition::AlreadyApplied
                    ));
        valid && now.saturating_duration_since(self.settled_at) >= SETTLEMENT_RECEIPT_TTL
    }
}
pub(super) struct NativeStoredSession {
    pub(super) id: String,
    pub(super) record: Option<SessionRecord>,
    pub(super) _payment: Option<super::native_record_copy::CopyPayment>,
}

#[cfg(target_os = "macos")]
pub(in crate::host) struct NativeMetadataView<'a> {
    pub(in crate::host) funding: &'a HdfsOpenFundingOwner,
    pub(in crate::host) sequence: u64,
    pub(in crate::host) close: Option<&'a NativeHdfsMetadataCloseOwner>,
}
pub(in crate::host) enum JobRef<'a> {
    Ordinary {
        id: &'a str,
        record: &'a JobRecord,
    },
    Native {
        funding: &'a HdfsOpenFundingOwner,
        state: MutexGuard<'a, State>,
    },
}
pub(in crate::host) enum JobMut<'a> {
    Ordinary(&'a mut JobRecord),
    Native { state: MutexGuard<'a, State> },
}
impl Deref for JobRef<'_> {
    type Target = JobRecord;
    fn deref(&self) -> &JobRecord {
        match self {
            Self::Ordinary { record, .. } => record,
            Self::Native { state, .. } => state
                .native_job
                .as_ref()
                .and_then(|job| job.record.as_ref())
                .expect("borrowed actual native Job"),
        }
    }
}
impl Deref for JobMut<'_> {
    type Target = JobRecord;
    fn deref(&self) -> &JobRecord {
        match self {
            Self::Ordinary(record) => record,
            Self::Native { state, .. } => state
                .native_job
                .as_ref()
                .and_then(|job| job.record.as_ref())
                .expect("borrowed actual native Job"),
        }
    }
}
impl DerefMut for JobMut<'_> {
    fn deref_mut(&mut self) -> &mut JobRecord {
        match self {
            Self::Ordinary(record) => record,
            Self::Native { state, .. } => state
                .native_job
                .as_mut()
                .and_then(|job| job.record.as_mut())
                .expect("borrowed actual native Job"),
        }
    }
}
impl<'a> JobRef<'a> {
    pub(in crate::host) fn native_settlement_retry_allowed(&self, acknowledge: bool) -> bool {
        let Self::Native { state, .. } = self else {
            return false;
        };
        state.native_job.as_ref().is_some_and(|stored| {
            stored.output.publishing
                && stored.output.unknown
                && stored.output.acknowledge == acknowledge
                && stored.output.receipt.is_none()
        })
    }
    pub(in crate::host) fn native_pending_dto(
        &self,
        permit: &crate::host::retained_current::native_result::NativeResultCopyPermit,
    ) -> Result<Option<super::native_output_copy::NativeOwnedOutputDto>, SelectedHostError> {
        let Self::Native { state, .. } = self else {
            return Ok(None);
        };
        state
            .native_job
            .as_ref()
            .and_then(|stored| stored.output.pending.as_ref())
            .map(|candidate| candidate.returned_dto(permit))
            .transpose()
    }
    pub(in crate::host) fn id(&self) -> &str {
        match self {
            Self::Ordinary { id, .. } => id,
            Self::Native { state, .. } => {
                &state
                    .native_job
                    .as_ref()
                    .expect("actual native Job slot")
                    .id
            }
        }
    }
    pub(in crate::host) fn funding(&self) -> Option<&'a HdfsOpenFundingOwner> {
        match self {
            Self::Ordinary { record, .. } => record.hdfs_funding.as_ref(),
            Self::Native { funding, .. } => Some(funding),
        }
    }
    #[cfg(target_os = "macos")]
    pub(in crate::host) fn native_metadata(&self) -> Option<NativeMetadataView<'_>> {
        match self {
            Self::Ordinary { record, .. } => {
                record
                    .native_metadata
                    .as_ref()
                    .map(|native| NativeMetadataView {
                        funding: &native.funding,
                        sequence: native.sequence,
                        close: native.close.as_ref(),
                    })
            }
            Self::Native { funding, state } => {
                state
                    .native_job
                    .as_ref()?
                    .facts
                    .as_ref()
                    .map(|facts| NativeMetadataView {
                        funding,
                        sequence: facts.sequence,
                        close: facts.close.as_ref(),
                    })
            }
        }
    }
    pub(in crate::host) fn settled_at(&self, now: Instant) -> bool {
        #[cfg(target_os = "macos")]
        if self
            .native_metadata()
            .is_some_and(|native| native.close.is_some())
        {
            return false;
        }
        if matches!(self, Self::Native { .. }) {
            let ended = match self {
                Self::Native { state, .. } => state
                    .native_job
                    .as_ref()
                    .and_then(|stored| stored.facts.as_ref())
                    .is_some_and(|facts| facts.channel_ended),
                _ => false,
            };
            return ended && !self.settlement_in_flight && self.channel_job.settled();
        }
        self.deref().settled_at(now)
    }
    #[cfg(target_os = "macos")]
    pub(super) fn native_channel_is_current(
        &self,
        window: &str,
        original: &crate::hdfs_account::NativeReaderTestChannelOriginal,
    ) -> bool {
        let Self::Native { funding, state } = self else {
            return false;
        };
        let Some(native) = state.native_job.as_ref().and_then(|job| job.facts.as_ref()) else {
            return false;
        };
        if funding.identity().window != window
            || self.open_request_id.as_deref() != Some(funding.identity().open.as_str())
            || !original.belongs_to(funding.0.original_job())
            || self
                .source
                .as_ref()
                .is_none_or(|source| source.source_reference() != funding.identity().source)
            || state.early_reader_input.as_ref().is_none_or(|early| {
                !early.prepared
                    || !early.acknowledged
                    || early.task.is_some()
                    || early.cancellation.is_some()
            })
        {
            return false;
        }
        let Phase::Submitted {
            sequence,
            worker,
            epoch,
            job,
        } = &state.phase
        else {
            return false;
        };
        native.sequence == *sequence
            && job == &self.worker_job_id
            && self.route.connection.process_epoch() == Some(epoch.as_str())
            && worker
                .upgrade()
                .is_some_and(|actual| Arc::ptr_eq(&actual, &self.route.connection))
    }
}

impl HdfsOpenFundingOwner {
    pub(in crate::host) fn same_source(&self, other: &Self) -> bool {
        self.0.same(&other.0)
    }
    pub(in crate::host) fn native_result_reference_current(
        &self,
        connection: &Arc<WorkerConnection>,
        reference: &ResultReference,
        expected_stamp: prisena_format_plugin_host::NativeSnapshotStamp,
        expected_policy: prisena_format_plugin_host::NativeSelectedCallPolicy,
    ) -> Result<(), SelectedHostError> {
        let handle = {
            let state = self.0.state()?;
            if state.stopped || !connection.is_live() {
                return Err(funding_error(SelectedHostErrorCode::InvalidState));
            }
            let Phase::Submitted {
                sequence,
                worker,
                epoch,
                job,
            } = &state.phase
            else {
                return Err(funding_error(SelectedHostErrorCode::InvalidState));
            };
            let custody = state
                .native_record_custody
                .as_ref()
                .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
            let record = state
                .native_job
                .as_ref()
                .and_then(|stored| stored.record.as_ref())
                .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
            if !custody.matches_native_source(*sequence, connection)
                || connection.process_epoch() != Some(epoch.as_str())
                || worker
                    .upgrade()
                    .is_none_or(|actual| !Arc::ptr_eq(&actual, connection))
                || reference.job.as_ref().and_then(|job| job.job_id.as_deref())
                    != Some(job.as_str())
                || record.result_settled
            {
                return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
            }
            record.channel_job.clone()
        };
        // No State/Funding guard and no finance under the short actual watch
        // borrow. The source-issued stamp/policy must still be this same event.
        handle
            .with_native_snapshot_source(|source| {
                let Some((stamp, snapshot, policy)) = source else {
                    return false;
                };
                *stamp == expected_stamp
                    && policy == expected_policy
                    && snapshot
                        .result
                        .as_ref()
                        .is_some_and(|actual| same_native_result_operand(actual, reference))
            })
            .map_err(|_| funding_error(SelectedHostErrorCode::WorkerEpochFailed))?
            .then_some(())
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))
    }
    pub(in crate::host) fn has_native_session(&self) -> bool {
        self.0
            .state()
            .map(|state| {
                state
                    .native_session
                    .as_ref()
                    .is_some_and(|session| session.record.is_some())
            })
            .unwrap_or(true)
    }
    pub(in crate::host) fn native_records_retired(&self) -> bool {
        self.0.state().is_ok_and(|state| {
            state
                .native_job
                .as_ref()
                .is_some_and(|job| job.record.is_none())
                && state.native_job.as_ref().is_none_or(|job| {
                    job.output.committed.is_none()
                        && job.output.unknown_reference.is_none()
                        && job.output.pending.is_none()
                        && !job.output.publishing
                        && job
                            .output
                            .receipt
                            .as_ref()
                            .is_none_or(|receipt| receipt.expired(Instant::now()))
                })
                && state
                    .native_session
                    .as_ref()
                    .is_none_or(|session| session.record.is_none())
        })
    }
    pub(in crate::host) fn take_native_job(&self) -> Option<JobRecord> {
        let mut state = self.0.state().ok()?;
        let stored = state.native_job.as_mut()?;
        let mut record = stored.record.take()?;
        let facts = stored.take_operational_facts();
        drop(state);
        record.hdfs_funding = Some(self.clone());
        #[cfg(target_os = "macos")]
        {
            record.native_metadata = facts.map(|facts| NativeMetadataRecord {
                funding: self.clone(),
                sequence: facts.sequence,
                close: facts.close,
            });
        }
        #[cfg(not(target_os = "macos"))]
        let _ = facts;
        Some(record)
    }
    pub(in crate::host) fn take_settled_native_job(
        &self,
        worker: Option<&WorkerPresentationBinding>,
        _now: Instant,
    ) -> Option<JobRecord> {
        let mut state = self.0.state().ok()?;
        let stored = state.native_job.as_ref()?;
        let record = stored.record.as_ref()?;
        #[cfg(target_os = "macos")]
        if stored
            .facts
            .as_ref()
            .is_some_and(|facts| facts.close.is_some())
        {
            return None;
        }
        if worker.is_some_and(|worker| &record.route.worker != worker)
            || stored
                .facts
                .as_ref()
                .is_none_or(|facts| !facts.channel_ended)
            || record.settlement_in_flight
            || !record.channel_job.settled()
        {
            return None;
        }
        // Positive SAME Source Channel End is distinct from the Worker's
        // semantic terminal snapshot and from every physical finalizer.
        let stored = state.native_job.as_mut()?;
        if let Some(mut receipt) = stored.output.committed.take() {
            receipt.settled_at = Instant::now();
            stored.output.receipt = Some(receipt);
        }
        drop(state);
        self.take_native_job()
    }
}
impl<'a> JobMut<'a> {
    #[cfg(target_os = "macos")]
    pub(super) fn take_native_close(
        &mut self,
        original: &crate::hdfs_account::NativeReaderTestChannelOriginal,
    ) -> Option<NativeHdfsMetadataCloseOwner> {
        match self {
            Self::Ordinary(record) => {
                let close = &mut record.native_metadata.as_mut()?.close;
                if close.as_ref().is_some_and(|close| close.matches(original)) {
                    close.take()
                } else {
                    None
                }
            }
            Self::Native { state, .. } => {
                let stored = state.native_job.as_mut()?;
                let facts = stored.facts.as_mut()?;
                if facts
                    .close
                    .as_ref()
                    .is_some_and(|close| close.matches(original))
                {
                    facts.channel_ended = true;
                    let close = facts.close.take();
                    if let Some(mut receipt) = stored.output.committed.take() {
                        receipt.settled_at = Instant::now();
                        stored.output.receipt = Some(receipt);
                    }
                    close
                } else {
                    None
                }
            }
        }
    }
}

pub(in crate::host) enum SessionRef<'a> {
    Ordinary(&'a SessionRecord),
    Native {
        funding: &'a HdfsOpenFundingOwner,
        state: MutexGuard<'a, State>,
    },
}
pub(in crate::host) enum SessionMut<'a> {
    Ordinary(&'a mut SessionRecord),
    Native {
        funding: &'a HdfsOpenFundingOwner,
        state: MutexGuard<'a, State>,
    },
}
impl Deref for SessionRef<'_> {
    type Target = SessionRecord;
    fn deref(&self) -> &SessionRecord {
        match self {
            Self::Ordinary(record) => record,
            Self::Native { state, .. } => state
                .native_session
                .as_ref()
                .and_then(|session| session.record.as_ref())
                .expect("actual native Session"),
        }
    }
}
impl Deref for SessionMut<'_> {
    type Target = SessionRecord;
    fn deref(&self) -> &SessionRecord {
        match self {
            Self::Ordinary(record) => record,
            Self::Native { state, .. } => state
                .native_session
                .as_ref()
                .and_then(|session| session.record.as_ref())
                .expect("actual native Session"),
        }
    }
}
impl DerefMut for SessionMut<'_> {
    fn deref_mut(&mut self) -> &mut SessionRecord {
        match self {
            Self::Ordinary(record) => record,
            Self::Native { state, .. } => state
                .native_session
                .as_mut()
                .and_then(|session| session.record.as_mut())
                .expect("actual native Session"),
        }
    }
}
impl<'a> SessionRef<'a> {
    pub(in crate::host) fn funding(&self) -> Option<&'a HdfsOpenFundingOwner> {
        match self {
            Self::Ordinary(record) => record.hdfs_funding.as_ref(),
            Self::Native { funding, .. } => Some(funding),
        }
    }
}
impl SessionMut<'_> {
    pub(in crate::host) fn funding(&self) -> Option<&HdfsOpenFundingOwner> {
        match self {
            Self::Ordinary(record) => record.hdfs_funding.as_ref(),
            Self::Native { funding, .. } => Some(funding),
        }
    }
}

impl WorkbenchState {
    pub(in crate::host) fn job(&self, id: &str) -> Option<JobRef<'_>> {
        if let Some((id, record)) = self.jobs.get_key_value(id) {
            return Some(JobRef::Ordinary { id, record });
        }
        self.openings
            .values()
            .filter_map(|opening| opening.hdfs_funding.as_ref())
            .find_map(|funding| {
                let state = funding.0.state().ok()?;
                if state
                    .native_job
                    .as_ref()
                    .is_none_or(|job| job.id != id || job.record.is_none())
                {
                    return None;
                }
                Some(JobRef::Native { funding, state })
            })
    }
    pub(in crate::host) fn job_mut(&mut self, id: &str) -> Option<JobMut<'_>> {
        if let Some(record) = self.jobs.get_mut(id) {
            return Some(JobMut::Ordinary(record));
        }
        self.openings
            .values()
            .filter_map(|opening| opening.hdfs_funding.as_ref())
            .find_map(|funding| {
                let state = funding.0.state().ok()?;
                if state
                    .native_job
                    .as_ref()
                    .is_none_or(|job| job.id != id || job.record.is_none())
                {
                    return None;
                }
                Some(JobMut::Native { state })
            })
    }
    pub(in crate::host) fn jobs(&self) -> impl Iterator<Item = JobRef<'_>> {
        self.jobs
            .iter()
            .map(|(id, record)| JobRef::Ordinary { id, record })
            .chain(
                self.openings
                    .values()
                    .filter_map(|opening| opening.hdfs_funding.as_ref())
                    .filter_map(|funding| {
                        let state = funding.0.state().ok()?;
                        state.native_job.as_ref()?.record.as_ref()?;
                        Some(JobRef::Native { funding, state })
                    }),
            )
    }
    pub(in crate::host) fn jobs_mut(&mut self) -> impl Iterator<Item = JobMut<'_>> {
        self.jobs.values_mut().map(JobMut::Ordinary).chain(
            self.openings
                .values()
                .filter_map(|opening| opening.hdfs_funding.as_ref())
                .filter_map(|funding| {
                    let state = funding.0.state().ok()?;
                    state.native_job.as_ref()?.record.as_ref()?;
                    Some(JobMut::Native { state })
                }),
        )
    }
    pub(in crate::host) fn job_contains(&self, id: &str) -> bool {
        self.job(id).is_some()
    }
    pub(in crate::host) fn job_count(&self) -> usize {
        self.jobs().count()
    }
    pub(in crate::host) fn job_remove(&mut self, id: &str) -> Option<JobRecord> {
        if let Some(record) = self.jobs.remove(id) {
            return Some(record);
        }
        for funding in self
            .openings
            .values()
            .filter_map(|opening| opening.hdfs_funding.as_ref())
        {
            let Ok(mut state) = funding.0.state() else {
                continue;
            };
            let Some(stored) = state.native_job.as_mut().filter(|job| job.id == id) else {
                continue;
            };
            let mut record = stored.record.take()?;
            let facts = stored.take_operational_facts();
            // The ACTUAL stored value leaves the mutex before any exterior
            // alias is reconstructed. No stored record owns its own State.
            drop(state);
            record.hdfs_funding = Some(funding.clone());
            #[cfg(target_os = "macos")]
            {
                record.native_metadata = facts.map(|facts| NativeMetadataRecord {
                    funding: funding.clone(),
                    sequence: facts.sequence,
                    close: facts.close,
                });
            }
            #[cfg(not(target_os = "macos"))]
            let _ = facts;
            return Some(record);
        }
        None
    }
    pub(in crate::host) fn session(&self, id: &str) -> Option<SessionRef<'_>> {
        if let Some(record) = self.sessions.get(id) {
            return Some(SessionRef::Ordinary(record));
        }
        self.openings
            .values()
            .filter_map(|opening| opening.hdfs_funding.as_ref())
            .find_map(|funding| {
                let state = funding.0.state().ok()?;
                if state
                    .native_session
                    .as_ref()
                    .is_none_or(|session| session.id != id || session.record.is_none())
                {
                    return None;
                }
                Some(SessionRef::Native { funding, state })
            })
    }
    pub(in crate::host) fn session_mut(&mut self, id: &str) -> Option<SessionMut<'_>> {
        if let Some(record) = self.sessions.get_mut(id) {
            return Some(SessionMut::Ordinary(record));
        }
        self.openings
            .values()
            .filter_map(|opening| opening.hdfs_funding.as_ref())
            .find_map(|funding| {
                let state = funding.0.state().ok()?;
                if state
                    .native_session
                    .as_ref()
                    .is_none_or(|session| session.id != id || session.record.is_none())
                {
                    return None;
                }
                Some(SessionMut::Native { funding, state })
            })
    }
    pub(in crate::host) fn sessions(&self) -> impl Iterator<Item = SessionRef<'_>> {
        self.sessions.values().map(SessionRef::Ordinary).chain(
            self.openings
                .values()
                .filter_map(|opening| opening.hdfs_funding.as_ref())
                .filter_map(|funding| {
                    let state = funding.0.state().ok()?;
                    state.native_session.as_ref()?.record.as_ref()?;
                    Some(SessionRef::Native { funding, state })
                }),
        )
    }
    pub(in crate::host) fn sessions_mut(&mut self) -> impl Iterator<Item = SessionMut<'_>> {
        self.sessions.values_mut().map(SessionMut::Ordinary).chain(
            self.openings
                .values()
                .filter_map(|opening| opening.hdfs_funding.as_ref())
                .filter_map(|funding| {
                    let state = funding.0.state().ok()?;
                    state.native_session.as_ref()?.record.as_ref()?;
                    Some(SessionMut::Native { funding, state })
                }),
        )
    }
    pub(in crate::host) fn session_contains(&self, id: &str) -> bool {
        self.session(id).is_some()
    }
    pub(in crate::host) fn session_count(&self) -> usize {
        self.sessions().count()
    }
    pub(in crate::host) fn session_remove(&mut self, id: &str) -> Option<SessionRecord> {
        if let Some(record) = self.sessions.remove(id) {
            return Some(record);
        }
        for funding in self
            .openings
            .values()
            .filter_map(|opening| opening.hdfs_funding.as_ref())
        {
            let Ok(mut state) = funding.0.state() else {
                continue;
            };
            if state
                .native_session
                .as_ref()
                .is_none_or(|session| session.id != id || session.record.is_none())
            {
                continue;
            }
            let mut record = state.native_session.as_mut()?.record.take()?;
            drop(state);
            record.hdfs_funding = Some(funding.clone());
            return Some(record);
        }
        None
    }
}

/// Policy is attached only by the actual selected caller constructor. Every
/// producer-owned operand field is compared exhaustively without a clone.
fn same_native_result_operand(actual: &ResultReference, effective: &ResultReference) -> bool {
    let ResultReference {
        context,
        job,
        result_id,
        encoded_bytes,
        object_sha256,
        published_session,
        call_policy,
        query_run_envelope_json,
        generation_result_envelope_json,
        evidence_segment,
    } = actual;
    call_policy.is_none()
        && effective.call_policy.is_some()
        && context == &effective.context
        && job == &effective.job
        && result_id == &effective.result_id
        && encoded_bytes == &effective.encoded_bytes
        && object_sha256 == &effective.object_sha256
        && published_session == &effective.published_session
        && query_run_envelope_json == &effective.query_run_envelope_json
        && generation_result_envelope_json == &effective.generation_result_envelope_json
        && evidence_segment == &effective.evidence_segment
}

impl<'a> JobMut<'a> {
    pub(in crate::host) fn native_note_fetched(
        &mut self,
        reference: &ResultReference,
    ) -> Result<(), SelectedHostError> {
        let Self::Native { state, .. } = self else {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        };
        if state.stopped {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        let stored = state
            .native_job
            .as_mut()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        if stored.record.as_ref().is_none_or(|record| {
            reference.job.as_ref().and_then(|job| job.job_id.as_deref())
                != Some(record.worker_job_id.as_str())
        }) {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        stored.output.fetched = true;
        Ok(())
    }
    pub(in crate::host) fn native_begin_settlement(
        &mut self,
        acknowledge: bool,
        candidate: &mut Option<super::native_output_copy::NativeSessionCandidate>,
        permit: &crate::host::retained_current::native_result::NativeResultCopyPermit,
    ) -> Result<(), SelectedHostError> {
        let Self::Native { state, .. } = self else {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        };
        if state.stopped {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        let stored = state
            .native_job
            .as_mut()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        if stored.output.publishing
            && !(stored.output.unknown && stored.output.acknowledge == acknowledge)
            || stored.output.receipt.is_some()
            || stored.output.committed.is_some()
            || acknowledge && !stored.output.fetched
            || candidate
                .as_ref()
                .is_some_and(|candidate| !candidate.belongs_to(permit.original()))
        {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        }
        stored.output.publishing = true;
        stored.output.unknown = false;
        stored.output.acknowledge = acknowledge;
        if stored.output.pending.is_none() {
            stored.output.pending = candidate.take();
        }
        if let Some(record) = stored.record.as_mut() {
            record.settlement_in_flight = true;
        }
        Ok(())
    }
    pub(in crate::host) fn native_unknown_settlement(&mut self) {
        if let Self::Native { state, .. } = self
            && let Some(stored) = state.native_job.as_mut()
        {
            // A missing/lost ACK is not NoEffect. The SAME original slot
            // retains the canonical candidate and Job owner for a genuine
            // idempotent retry or the original release/drain/join path.
            stored.output.unknown = true;
        }
    }
}

/// Owning refusal crosses out of both mutex scopes before actual data Drop.
pub(in crate::host) struct NativeCommitRefused {
    pub(in crate::host) error: SelectedHostError,
    candidate: Option<super::native_output_copy::NativeSessionCandidate>,
    reference: Option<crate::host::retained_current::native_result::NativeReceiptReference>,
    prior_reference: Option<crate::host::retained_current::native_result::NativeReceiptReference>,
}
impl NativeCommitRefused {
    pub(in crate::host) fn take_reference(
        &mut self,
    ) -> Option<crate::host::retained_current::native_result::NativeReceiptReference> {
        self.reference.take()
    }
}
impl HdfsOpenFundingOwner {
    #[expect(
        clippy::result_large_err,
        reason = "The affine refusal returns the same paid candidate and receipt owners outside both mutex scopes; boxing adds unpaid ownership."
    )]
    pub(in crate::host) fn commit_native_current_result(
        &self,
        permit: &crate::host::retained_current::native_result::NativeResultCopyPermit,
        reference: crate::host::retained_current::native_result::NativeReceiptReference,
        acknowledge: bool,
        disposition: AckDisposition,
        attached: bool,
    ) -> Result<(), NativeCommitRefused> {
        let mut refused = NativeCommitRefused {
            error: funding_error(SelectedHostErrorCode::OwnerMismatch),
            candidate: None,
            reference: Some(reference),
            prior_reference: None,
        };
        let mut state = match self.0.state() {
            Ok(state) => state,
            Err(error) => {
                refused.error = error;
                return Err(refused);
            }
        };
        let Some(stored) = state.native_job.as_ref() else {
            return Err(refused);
        };
        let Some(record) = stored.record.as_ref() else {
            return Err(refused);
        };
        if state.stopped
            || !stored.output.publishing
            || stored.output.receipt.is_some()
            || stored.output.committed.is_some()
            || !permit.matches_actual(
                &self.identity().window,
                &stored.id,
                self,
                &record.route.connection,
            )
            || refused.reference.as_ref().is_none_or(|value| {
                value
                    .borrow()
                    .job
                    .as_ref()
                    .and_then(|job| job.job_id.as_deref())
                    != Some(record.worker_job_id.as_str())
            })
            || attached
                && (state.native_session.is_some()
                    || stored.output.pending.as_ref().is_none_or(|candidate| {
                        candidate.record().opening_job_id != stored.id
                            || candidate.record().source.source_reference()
                                != self.identity().source
                    }))
        {
            return Err(refused);
        }
        let actual_end = stored
            .facts
            .as_ref()
            .is_some_and(|facts| facts.channel_ended);
        refused.prior_reference = state
            .native_job
            .as_mut()
            .and_then(|stored| stored.output.unknown_reference.take());
        if attached {
            state.native_session = state
                .native_job
                .as_mut()
                .and_then(|stored| stored.output.pending.take())
                .map(|candidate| candidate.into_stored());
        } else {
            refused.candidate = state
                .native_job
                .as_mut()
                .and_then(|stored| stored.output.pending.take());
        }
        let stored = state.native_job.as_mut().expect("source checked same slot");
        let receipt = NativeSettlementFact {
            acknowledge,
            disposition,
            attached,
            settled_at: Instant::now(),
            reference: refused.reference.take().expect("one moved real reference"),
        };
        if actual_end {
            stored.output.receipt = Some(receipt);
        } else {
            stored.output.committed = Some(receipt);
        }
        stored.output.publishing = false;
        stored.output.unknown = false;
        if let Some(record) = stored.record.as_mut() {
            record.settlement_in_flight = false;
            record.result_settled = true;
            record.result_validated = attached;
            record.settled = true;
        }
        drop(state);
        drop(refused);
        Ok(())
    }
}

impl HdfsOpenFundingOwner {
    /// The immutable inline receipt is itself the source after actual channel
    /// End removes the live Job. No Worker liveness or ordinary receipt map is
    /// consulted, and this visit cannot mint currency or a selected policy.
    pub(in crate::host) fn with_native_receipt_source<T>(
        &self,
        window: &str,
        job_id: &str,
        acknowledge: bool,
        visit: impl FnOnce(
            &crate::host::retained_current::native_result::NativeReceiptReference,
            usize,
            bool,
        ) -> Result<T, SelectedHostError>,
    ) -> Result<Option<T>, SelectedHostError> {
        let state = self.0.state()?;
        let Some(stored) = state
            .native_job
            .as_ref()
            .filter(|stored| stored.id == job_id)
        else {
            return Ok(None);
        };
        let (reference, known) = if let Some(receipt) = stored.output.receipt.as_ref() {
            if receipt.acknowledge != acknowledge
                || receipt.expired(Instant::now())
                    && state
                        .native_session
                        .as_ref()
                        .is_none_or(|session| session.record.is_none())
            {
                return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
            }
            (&receipt.reference, true)
        } else if stored.output.unknown && stored.output.acknowledge == acknowledge {
            let Some(reference) = stored.output.unknown_reference.as_ref() else {
                return Ok(None);
            };
            (reference, false)
        } else {
            return Ok(None);
        };
        if state.stopped
            || self.identity().window != window
            || state.native_record_custody.is_none()
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        if !reference.has_complete_owned_operand() {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        let quote = super::native_record_copy::native_receipt_reference_quote(reference.borrow())?;
        visit(reference, quote, known).map(Some)
    }
    pub(in crate::host) fn native_replay_reference_current(
        &self,
        reference: &ResultReference,
        stamp: prisena_format_plugin_host::NativeSnapshotStamp,
        policy: prisena_format_plugin_host::NativeSelectedCallPolicy,
    ) -> Result<(), SelectedHostError> {
        let state = self.0.state()?;
        let stored = state
            .native_job
            .as_ref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        let actual = if let Some(receipt) = stored.output.receipt.as_ref() {
            if receipt.expired(Instant::now())
                && state
                    .native_session
                    .as_ref()
                    .is_none_or(|session| session.record.is_none())
            {
                return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
            }
            &receipt.reference
        } else {
            stored
                .output
                .unknown_reference
                .as_ref()
                .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?
        };
        if state.stopped
            || actual.source.stamp != stamp
            || actual.source.policy != policy
            || actual.borrow() != reference
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        Ok(())
    }
    pub(in crate::host) fn native_replay_dto(
        &self,
        reference: &ResultReference,
        original: &OperationAccount,
    ) -> Result<super::native_output_copy::NativeOwnedOutputDto, SelectedHostError> {
        let state = self.0.state()?;
        let receipt = state
            .native_job
            .as_ref()
            .and_then(|stored| stored.output.receipt.as_ref())
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        if state.stopped || receipt.reference.borrow() != reference {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        let attachment = receipt
            .attached
            .then(|| {
                state
                    .native_session
                    .as_ref()
                    .and_then(|session| session.record.as_ref())
                    .map(|session| &session.presentation.attachment)
            })
            .flatten();
        super::native_output_copy::NativeOwnedOutputDto::replay(
            original,
            receipt.disposition,
            attachment,
        )
    }
    pub(in crate::host) fn native_receipt_revision(&self) -> &str {
        &self.identity().revision
    }
}

impl HdfsOpenFundingOwner {
    pub(in crate::host) fn native_mark_unknown_result(&self) {
        if let Ok(mut state) = self.0.state()
            && let Some(stored) = state
                .native_job
                .as_mut()
                .filter(|stored| stored.output.publishing)
        {
            stored.output.unknown = true;
        }
    }
}
impl WorkbenchState {
    pub(in crate::host) fn native_pending_publication_conflicts(
        &self,
        route: &RoutedOperation,
        worker_session: &str,
        job_id: &str,
    ) -> bool {
        self.openings
            .values()
            .filter_map(|opening| opening.hdfs_funding.as_ref())
            .any(|funding| {
                let Ok(state) = funding.0.state() else {
                    return true;
                };
                let Some(stored) = state.native_job.as_ref() else {
                    return false;
                };
                if stored.id == job_id {
                    return false;
                }
                stored.output.pending.as_ref().is_some_and(|candidate| {
                    candidate.record().worker_session_id == worker_session
                        && same_worker_epoch(&candidate.record().route, route)
                })
            })
    }
    pub(in crate::host) fn native_candidate_publication_conflicts(
        &self,
        candidate: &super::native_output_copy::NativeSessionCandidate,
    ) -> bool {
        let record = candidate.record();
        session_identity_conflicts(
            self,
            &record.route,
            &record.worker_session_id,
            &record.opening_job_id,
        )
    }
}

impl WorkbenchState {
    /// Includes the inline receipt after the live Job record leaves on actual
    /// End. Generic plain-value APIs cannot shed native output ownership.
    pub(in crate::host) fn requires_native_output_custody(&self, id: &str) -> bool {
        self.openings
            .values()
            .filter_map(|opening| opening.hdfs_funding.as_ref())
            .any(|funding| {
                funding
                    .0
                    .state()
                    .map(|state| {
                        state
                            .native_job
                            .as_ref()
                            .is_some_and(|stored| stored.id == id)
                    })
                    .unwrap_or(true)
            })
    }
}

impl HdfsOpenFundingOwner {
    /// Own the actual unknown result operand, including both invoices. A
    /// duplicate never replaces or frees the original pending source in-lock.
    pub(in crate::host) fn native_preserve_unknown_reference(
        &self,
        reference: crate::host::retained_current::native_result::NativeReceiptReference,
    ) -> Option<crate::host::retained_current::native_result::NativeReceiptReference> {
        let Ok(mut state) = self.0.state() else {
            // Poisoned accounting/ownership cannot be treated as free/NoEffect.
            std::mem::forget(reference);
            return None;
        };
        let Some(stored) = state
            .native_job
            .as_mut()
            .filter(|stored| stored.output.publishing)
        else {
            return Some(reference);
        };
        stored.output.unknown = true;
        if stored.output.unknown_reference.is_some() {
            return Some(reference);
        }
        stored.output.unknown_reference = Some(reference);
        None
    }
}

impl SessionRef<'_> {
    pub(in crate::host) fn native_projection_source_ready(&self, owner: &Workbench) -> bool {
        let Self::Native { funding, state } = self else {
            return false;
        };
        !state.stopped
            && funding.identity().window == owner.window_id
            && self.source.source_reference() == funding.identity().source
            && self.source.retained_reader().is_some()
            && self.presentation.state == SessionPresentationState::Live
            && self.route.connection.is_live()
            && state.native_record_custody.is_some()
            && state.native_job.as_ref().is_some_and(|job| {
                job.id == self.opening_job_id
                    && job
                        .output
                        .receipt
                        .as_ref()
                        .is_some_and(|receipt| receipt.attached)
            })
    }
}
impl HdfsOpenFundingOwner {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::host) fn native_projection_current(
        &self,
        window: &str,
        operation: &str,
        handle: &str,
        worker_session: &str,
        worker_epoch: &str,
        connection: &std::sync::Weak<WorkerConnection>,
    ) -> Result<(), SelectedHostError> {
        let state = self.0.state()?;
        let session = state
            .native_session
            .as_ref()
            .filter(|stored| stored.id == handle)
            .and_then(|stored| stored.record.as_ref())
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        if state.stopped
            || self.identity().window != window
            || state.native_record_custody.is_none()
            || session.worker_session_id != worker_session
            || session.route.connection.process_epoch() != Some(worker_epoch)
            || !std::sync::Weak::ptr_eq(connection, &Arc::downgrade(&session.route.connection))
            || session.source.source_reference() != self.identity().source
            || session.source.retained_reader().is_none()
            || session.presentation.state != SessionPresentationState::Live
            || !session.route.connection.is_live()
            || session
                .route
                .connection
                .native_retained_current_profile(operation)
                .is_none()
            || state.native_job.as_ref().is_none_or(|stored| {
                stored.id != session.opening_job_id
                    || stored
                        .output
                        .receipt
                        .as_ref()
                        .is_none_or(|receipt| !receipt.attached)
            })
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        Ok(())
    }
}

/// Copy-only fixture observation of the REAL existing funding state. This is
/// neither a WebView DTO, Source/profile grant, owner nor physical free receipt.
#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeOutputObservation {
    pub pending_opening_channel_ended: bool,
    pub job_present: bool,
    pub source_channel_ended: bool,
    pub worker_snapshot_settled: bool,
    pub result_settled: bool,
    pub settlement_in_flight: bool,
    pub publishing: bool,
    pub unknown: bool,
    pub pending_canonical_session: bool,
    pub canonical_session: bool,
    pub unknown_reference_complete: bool,
    pub committed_reference_complete: bool,
    pub receipt_reference_complete: bool,
}
#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
impl Workbench {
    pub fn observe_native_hdfs_output(
        &self,
        original: &crate::hdfs_account::NativeReaderTestChannelOriginal,
    ) -> Option<NativeOutputObservation> {
        let state = self.state.lock().ok()?;
        for funding in state
            .openings
            .values()
            .filter_map(|opening| opening.hdfs_funding.as_ref())
        {
            if funding.identity().window != self.window_id
                || !original.belongs_to(funding.0.original_job())
            {
                continue;
            }
            let state = funding.0.state().ok()?;
            let job = state.native_job.as_ref();
            let record = job.and_then(|job| job.record.as_ref());
            let output = job.map(|job| &job.output);
            return Some(NativeOutputObservation {
                pending_opening_channel_ended: state
                    .early_reader_input
                    .as_ref()
                    .is_some_and(|early| early.channel_ended),
                job_present: record.is_some(),
                source_channel_ended: job
                    .and_then(|job| job.facts.as_ref())
                    .is_some_and(|facts| facts.channel_ended),
                worker_snapshot_settled: record.is_some_and(|record| record.channel_job.settled()),
                result_settled: record.is_some_and(|record| record.result_settled),
                settlement_in_flight: record.is_some_and(|record| record.settlement_in_flight),
                publishing: output.is_some_and(|output| output.publishing),
                unknown: output.is_some_and(|output| output.unknown),
                pending_canonical_session: output.is_some_and(|output| output.pending.is_some()),
                canonical_session: state
                    .native_session
                    .as_ref()
                    .is_some_and(|session| session.record.is_some()),
                unknown_reference_complete: output
                    .and_then(|output| output.unknown_reference.as_ref())
                    .is_some_and(|reference| reference.has_complete_owned_operand()),
                committed_reference_complete: output
                    .and_then(|output| output.committed.as_ref())
                    .is_some_and(|receipt| receipt.reference.has_complete_owned_operand()),
                receipt_reference_complete: output
                    .and_then(|output| output.receipt.as_ref())
                    .is_some_and(|receipt| receipt.reference.has_complete_owned_operand()),
            });
        }
        None
    }
}
