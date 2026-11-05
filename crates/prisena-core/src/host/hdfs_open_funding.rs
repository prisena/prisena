//! The original accounts of one accepted native HDFS Open intention.
//! An observation is metadata, not Source authority. Pending sources cannot
//! pass ordinary preparation until HD13b supplies the actual source grant.
#![forbid(unsafe_code)]

use super::*;
use crate::connection_registry::hdfs_access::{ControlArc, HdfsFileObservation};
use crate::hdfs_account::reading::{FrozenReadingOperation, ReadingOperationAccount};
use crate::hdfs_account::{
    HdfsAggregate, MUTEX_BACKING_BYTES, OperationAccount, Permit, RootAccount, RootReservation,
};
use prisena_format_plugin_contract::hdfs_reader::Operation;
use std::alloc::Layout;

mod identity;
pub use identity::HdfsSourceCorrelation;
mod browser_intent;
mod native_dispatch;
mod native_execution;
mod native_metadata;
pub use browser_intent::PreparedBrowserHdfsSource;
mod source_import;
#[cfg(test)]
pub(crate) use native_dispatch::NativeAckProbe;
pub(crate) use native_dispatch::{NativeReaderDispatchAck, NativeReaderIntentionCapture};
pub(crate) use native_metadata::NativeMetadataPreparation;
pub(crate) use native_metadata::selected_metadata_layouts;
pub(crate) use source_import::OriginalHdfsSourceCustody;
pub use source_import::PreparedNativeHdfsSource;

const ID_BYTES: usize = 96;
const WORKER_ID_BYTES: usize = 128;

struct Identity {
    window: String,
    open: String,
    source: String,
    connection: String,
    revision: String,
    binding: String,
    source_epoch: identity::SourceEpoch,
}
enum Phase {
    Accepted,
    Prepared {
        sequence: u64,
        worker: std::sync::Weak<WorkerConnection>,
        epoch: String,
    },
    Submitted {
        sequence: u64,
        worker: std::sync::Weak<WorkerConnection>,
        epoch: String,
        job: String,
    },
    Closed,
}
enum Custody {
    Pending,
    Native,
}
struct State {
    phase: Phase,
    custody: Custody,
    metadata_encoded: bool,
    stopped: bool,
    // Burn before the first Submit can leave Host. Losing records or a Job
    // handle never establishes Source release or actual Worker epoch reap.
    remote_attempted: bool,
    submission_queue: Option<Permit>,
    // Never copied into a new account. The eventual Reader adapter must MOVE
    // this once, only after its genuine source/readiness/qualification gates.
    reading: Option<ReadingOperationAccount>,
    observation: Option<HdfsFileObservation>,
}
struct Inner {
    identity: Option<Identity>,
    state: Option<Mutex<State>>,
    original_job: Option<OperationAccount>,
    source_account: Option<RootAccount>,
    control: Option<RootReservation>,
}
impl Inner {
    fn original_job(&self) -> &OperationAccount {
        self.original_job
            .as_ref()
            .expect("original reading account")
    }
    fn source_account(&self) -> &RootAccount {
        self.source_account
            .as_ref()
            .expect("original Source account")
    }
    fn state(&self) -> Result<MutexGuard<'_, State>, SelectedHostError> {
        self.state
            .as_ref()
            .expect("one original funding state")
            .lock()
            .map_err(|_| funding_error(SelectedHostErrorCode::WorkerFailure))
    }
}
impl Drop for Inner {
    fn drop(&mut self) {
        let native = self.state.as_mut().is_some_and(|mutex| {
            mutex
                .get_mut()
                .is_ok_and(|state| matches!(state.custody, Custody::Native))
        });
        if native {
            // The sealed custody move transferred the actual reading/source
            // owners to their independent native actors before any FD/Submit.
            // This last pending/header alias owns only its local controller;
            // it must not cancel the live Reader or invent remote retirement.
            drop(self.state.take());
            drop(self.identity.take());
            drop(self.original_job.take());
            drop(self.source_account.take());
            return;
        }
        // Stop new work; this is not a producer-join or remote release proof.
        self.original_job().close_admission();
        let unresolved = self
            .state
            .as_mut()
            .is_some_and(|mutex| match mutex.get_mut() {
                Ok(state) => state.remote_attempted,
                Err(_) => true,
            });
        if unresolved {
            // Pending-source production cannot reach Submit yet. Once the
            // complete Source importer is wired, its independent authenticated
            // release/reap watcher must own this custody. Until that genuine
            // producer exists, an attempted transfer's last-handle loss is
            // Unknown: retain the ACTUAL original accounts and queue, not an
            // amount, JobAck or async session-id release as a fake proof.
            std::mem::forget(self.state.take());
            std::mem::forget(self.identity.take());
            std::mem::forget(self.original_job.take());
            std::mem::forget(self.source_account.take());
            std::mem::forget(self.control.take());
            return;
        }
        // ControlArc freed its backing before this destructor. Destroy real
        // metadata, account aliases, identity strings and the native mutex
        // before returning this Source's control reservation.
        drop(self.state.take());
        drop(self.identity.take());
        drop(self.original_job.take());
        drop(self.source_account.take());
        drop(self.control.take());
    }
}

/// Shared only as the SAME actual original owner along existing Host records.
/// There is no renderer importer, arbitrary-account constructor or raw Arc.
pub(crate) struct HdfsOpenFundingOwner(ControlArc<Inner>);
impl Clone for HdfsOpenFundingOwner {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl HdfsOpenFundingOwner {
    fn reserve_accepted(
        window: &str,
        open: &str,
        source: &str,
        observation: HdfsFileObservation,
        frozen: FrozenReadingOperation,
    ) -> Result<Self, SelectedHostError> {
        if ![window, open, source]
            .into_iter()
            .all(|id| valid_wire_id(id, ID_BYTES))
            || ![
                &observation.identity().connection_id,
                &observation.identity().connection_revision,
                &observation.identity().credential_binding_id,
            ]
            .into_iter()
            .all(|id| valid_wire_id(id, WORKER_ID_BYTES))
            || frozen.requested_reader_budget().operation != Operation::Open
            || observation
                .content()
                .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?
                .is_none()
        {
            return Err(funding_error(SelectedHostErrorCode::InvalidAuthority));
        }
        let source_account = HdfsAggregate::global()
            .begin_root()
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let reading = HdfsAggregate::global()
            .begin_reading_operation(frozen)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let (arc, _) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Inner>())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let strings = [
            window.len(),
            open.len(),
            source.len(),
            observation.identity().connection_id.len(),
            observation.identity().connection_revision.len(),
            observation.identity().credential_binding_id.len(),
            2 * WORKER_ID_BYTES,
        ];
        let base = arc
            .pad_to_align()
            .size()
            .checked_add(MUTEX_BACKING_BYTES)
            .and_then(|n| n.checked_add(std::mem::size_of::<Self>()))
            .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let bytes = strings
            .into_iter()
            .try_fold(base, usize::checked_add)
            .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let control = source_account
            .reserve_owned(bytes)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let submission_queue = reading
            .preparation_account()
            .reserve_queue(std::mem::size_of::<HdfsOpenSubmission>())
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        // Both original accounts and the complete actual control invoice exist
        // before any copied identity/Arc/mutex. The frozen request is NOT money.
        let identity = Identity {
            source_epoch: identity::next_source_epoch()?,
            window: copy_id(window)?,
            open: copy_id(open)?,
            source: copy_id(source)?,
            connection: copy_id(&observation.identity().connection_id)?,
            revision: copy_id(&observation.identity().connection_revision)?,
            binding: copy_id(&observation.identity().credential_binding_id)?,
        };
        let original_job = reading.preparation_account().clone();
        let inner = ControlArc::new(Inner {
            identity: Some(identity),
            state: Some(Mutex::new(State {
                phase: Phase::Accepted,
                custody: Custody::Pending,
                metadata_encoded: false,
                stopped: false,
                remote_attempted: false,
                submission_queue: Some(submission_queue),
                reading: Some(reading),
                observation: Some(observation),
            })),
            original_job: Some(original_job),
            source_account: Some(source_account),
            control: Some(control),
        });
        drop(inner.state()?);
        Ok(Self(inner))
    }

    fn identity(&self) -> &Identity {
        self.0.identity.as_ref().expect("original Open identity")
    }
    pub(super) fn revision(&self) -> &str {
        &self.identity().revision
    }
    pub(super) fn matches_open(&self, window: &str, open: &str, source: &str) -> bool {
        let identity = self.identity();
        identity.window == window && identity.open == open && identity.source == source
    }
    pub(super) fn cancel(&self) {
        self.0.original_job().close_admission();
        if let Ok(mut state) = self.0.state() {
            state.stopped = true;
        }
    }
    pub(super) fn current(&self) -> Result<(), SelectedHostError> {
        self.0
            .original_job()
            .checkpoint()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidState))?;
        let state = self.0.state()?;
        if state.stopped {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        match &state.phase {
            Phase::Closed => return Err(funding_error(SelectedHostErrorCode::InvalidState)),
            Phase::Prepared { worker, epoch, .. } | Phase::Submitted { worker, epoch, .. } => {
                if worker.upgrade().is_none_or(|actual| {
                    !actual.is_live() || actual.process_epoch() != Some(epoch.as_str())
                }) {
                    return Err(funding_error(SelectedHostErrorCode::WorkerEpochFailed));
                }
            }
            Phase::Accepted => {}
        }
        Ok(())
    }
    /// Prepaid custody exists before any Submit/FD transfer. All fallible
    /// native binding checks precede the one-way remote-attempt marker.
    pub(super) fn begin_submission(
        &self,
        prepared: &PreparedHostJob,
        connection: &Arc<WorkerConnection>,
    ) -> Result<HdfsOpenSubmission, SelectedHostError> {
        self.current()?;
        let mut state = self.0.state()?;
        let Phase::Prepared {
            sequence,
            worker,
            epoch,
        } = &state.phase
        else {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        };
        if *sequence != prepared.sequence()
            || !std::sync::Weak::ptr_eq(worker, &Arc::downgrade(connection))
            || connection.process_epoch() != Some(epoch.as_str())
            || !connection.is_live()
            || !prepared.belongs_to_connection(connection)
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        if state.remote_attempted || state.submission_queue.is_none() || state.stopped {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        }
        state.remote_attempted = true;
        Ok(HdfsOpenSubmission {
            _funding: self.clone(),
        })
    }
    pub(super) fn prepared(
        &self,
        sequence: u64,
        connection: &Arc<WorkerConnection>,
    ) -> Result<(), SelectedHostError> {
        self.current()?;
        let epoch = connection
            .process_epoch()
            .filter(|id| valid_wire_id(id, WORKER_ID_BYTES))
            .ok_or_else(|| funding_error(SelectedHostErrorCode::WorkerEpochFailed))?;
        let mut state = self.0.state()?;
        if sequence == 0 || !connection.is_live() || !matches!(state.phase, Phase::Accepted) {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        }
        // This String capacity was included in the original control prepayment.
        state.phase = Phase::Prepared {
            sequence,
            worker: Arc::downgrade(connection),
            epoch: copy_id(epoch)?,
        };
        Ok(())
    }
    pub(super) fn submitted(
        &self,
        prepared: &PreparedHostJob,
        connection: &Arc<WorkerConnection>,
        job: &HostChannelJob,
    ) -> Result<(), SelectedHostError> {
        self.current()?;
        let id = job
            .job()
            .job_id
            .as_deref()
            .filter(|id| valid_wire_id(id, WORKER_ID_BYTES))
            .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?;
        let mut state = self.0.state()?;
        if !state.remote_attempted {
            return Err(funding_error(SelectedHostErrorCode::InvalidState));
        }
        if let Phase::Submitted {
            sequence,
            worker,
            epoch,
            job: original,
        } = &state.phase
        {
            let repeated = *sequence == prepared.sequence()
                && original == id
                && std::sync::Weak::ptr_eq(worker, &Arc::downgrade(connection))
                && connection.process_epoch() == Some(epoch.as_str());
            return Err(funding_error(if repeated {
                SelectedHostErrorCode::RequestConflict
            } else {
                SelectedHostErrorCode::OwnerMismatch
            }));
        }
        let Phase::Prepared {
            sequence: expected,
            worker,
            epoch,
        } = &state.phase
        else {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        };
        if *expected != prepared.sequence()
            || !connection.is_live()
            || !std::sync::Weak::ptr_eq(worker, &Arc::downgrade(connection))
            || connection.process_epoch() != Some(epoch.as_str())
            || !job.belongs_to_connection(connection)
            || !job.was_submitted_from(prepared)
        {
            return Err(funding_error(SelectedHostErrorCode::OwnerMismatch));
        }
        let job_id = copy_id(id)?;
        let Phase::Prepared {
            sequence,
            worker,
            epoch,
        } = std::mem::replace(&mut state.phase, Phase::Closed)
        else {
            unreachable!("checked native preparation")
        };
        state.phase = Phase::Submitted {
            sequence,
            worker,
            epoch,
            job: job_id,
        };
        Ok(())
    }

    /// No metadata payment is reinterpreted as a Worker Source grant. HD13b's
    /// full witness/profile and genuine source import must close this seam.
    pub(super) fn pending_source(&self) -> SelectedHostError {
        funding_error(SelectedHostErrorCode::InvalidAuthority)
    }

    pub(super) fn encode_metadata(&self) -> Result<HdfsOpenMetadataFrame, SelectedHostError> {
        use prisena_format_plugin_contract::{
            hdfs_reader_source::Block, hdfs_source_metadata::MetadataSpec,
        };
        self.current()?;
        let mut state = self.0.state()?;
        if state.metadata_encoded || state.reading.is_none() {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        }
        state.metadata_encoded = true;
        let observation = state
            .observation
            .as_ref()
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidState))?;
        let content = observation
            .content()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?
            .ok_or_else(|| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        let spec = MetadataSpec {
            file_id: content.file_id(),
            length: content.length(),
            modified: content.modification_time(),
            blocks: (0..content.block_count()).map(|i| {
                let block = content
                    .block(i)
                    .expect("complete immutable admitted witness");
                Block {
                    pool: block.pool_id,
                    id: block.block_id,
                    generation: block.generation_stamp,
                    offset: block.offset,
                    length: block.length,
                }
            }),
        };
        let length = spec
            .encoded_len()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        let quote = length
            .checked_add(std::mem::size_of::<HdfsOpenMetadataFrame>())
            .ok_or_else(|| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let payment = self
            .0
            .source_account()
            .reserve_ipc_owned(quote)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(length)
            .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
        if bytes.capacity() != length {
            return Err(funding_error(SelectedHostErrorCode::CapacityExceeded));
        }
        bytes.resize(length, 0);
        spec.encode(&mut bytes)
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        let fingerprint = spec
            .fingerprint()
            .map_err(|_| funding_error(SelectedHostErrorCode::InvalidAuthority))?;
        drop(state);
        self.current()?;
        Ok(HdfsOpenMetadataFrame {
            bytes,
            fingerprint,
            _funding: self.clone(),
            _payment: payment,
        })
    }
}

/// Independent same-owner custody across the actual submit and record install.
/// It survives Opening removal in another thread; terminal/Drop is not release.
pub(super) struct HdfsOpenSubmission {
    _funding: HdfsOpenFundingOwner,
}

/// Full non-secret witness bytes under this original Source account. This is
/// not a descriptor grant, Worker metadata quote or transferable payment.
pub struct HdfsOpenMetadataFrame {
    bytes: Vec<u8>,
    fingerprint: [u8; 32],
    _funding: HdfsOpenFundingOwner,
    _payment: RootReservation,
}
impl HdfsOpenMetadataFrame {
    /// This borrowed complete tuple is the original Source's independent
    /// expected correlation, not source authority or a numeric registry version.
    pub fn source_correlation(&self) -> HdfsSourceCorrelation<'_> {
        identity::correlation(self._funding.identity())
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn fingerprint(&self) -> [u8; 32] {
        self.fingerprint
    }
}

fn copy_id(value: &str) -> Result<String, SelectedHostError> {
    let mut out = String::new();
    out.try_reserve_exact(value.len())
        .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))?;
    if out.capacity() != value.len() {
        return Err(funding_error(SelectedHostErrorCode::CapacityExceeded));
    }
    out.push_str(value);
    Ok(out)
}
fn funding_error(code: SelectedHostErrorCode) -> SelectedHostError {
    SelectedHostError::new(code, "hdfs-open-funding")
}

impl Workbench {
    pub fn encode_pending_hdfs_metadata(
        &self,
        open_request_id: &str,
    ) -> Result<HdfsOpenMetadataFrame, SelectedHostError> {
        self.ensure_open()?;
        let funding = {
            let state = lock(&self.state)?;
            state
                .openings
                .get(open_request_id)
                .and_then(|record| record.hdfs_funding.clone())
                .ok_or_else(|| funding_error(SelectedHostErrorCode::OwnerMismatch))?
        };
        // Bounded encoding/allocation is outside the Workbench lock. The real
        // original owner rechecks cancellation before publishing its frame.
        funding.encode_metadata()
    }
    /// Accept a native metadata/Open intention into this real Window lifecycle.
    /// This creates original accounts exactly once, but NO DelegatedSource,
    /// Reader readiness or read authority. The native caller must have published
    /// its activation observation under the current registry/selection fences.
    pub fn accept_hdfs_open_funding(
        &self,
        selection: &ValidatedOperationSelection,
        open_request_id: &str,
        observation: HdfsFileObservation,
        frozen: FrozenReadingOperation,
    ) -> Result<String, SelectedHostError> {
        self.ensure_open()?;
        let route = self
            .process
            .workers
            .opening_route_provider(ProviderOperation::verified(selection))?;
        self.accept_hdfs_open_funding_routed(route, open_request_id, observation, frozen)
    }

    fn accept_hdfs_open_funding_routed(
        &self,
        route: OpeningRoute,
        open_request_id: &str,
        observation: HdfsFileObservation,
        frozen: FrozenReadingOperation,
    ) -> Result<String, SelectedHostError> {
        self.ensure_open()?;
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire)
            || !valid_id(open_request_id)
            || state.openings.contains_key(open_request_id)
            || state
                .revoked_connection_revisions
                .contains(&observation.identity().connection_revision)
        {
            return Err(funding_error(SelectedHostErrorCode::RequestConflict));
        }
        let reference = mint_private_identity("source")?;
        let funding = HdfsOpenFundingOwner::reserve_accepted(
            &self.window_id,
            open_request_id,
            &reference,
            observation,
            frozen,
        )?;
        state.openings.insert(
            open_request_id.into(),
            OpeningRecord {
                route,
                open_request_id: open_request_id.into(),
                source: None,
                source_reference: reference.clone(),
                capture_intent: None,
                capture_factory: None,
                capture_stop: None,
                capture_request: None,
                capture_job: None,
                capture_session: None,
                capture_preparation: None,
                prepared_sequence: None,
                job_id: None,
                hdfs_funding: Some(funding),
            },
        );
        Ok(reference)
    }
}

#[cfg(test)]
mod tests;
