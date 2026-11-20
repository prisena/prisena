//! Core's authority and result fence for an explicitly opened remote file.

use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use chrono::{DateTime, SecondsFormat};
use prisena_format_plugin_contract::OperationClassV1;
use prisena_format_plugin_contract::grpc_wire::{
    CredentialRequest, JobSnapshot, JobState, RangeSourceFacts, ResultDisposition,
};
use prisena_format_plugin_host::{
    HostChannelJob, HostRangeService, RangeServiceEnd, WorkerConnectionError, range_job_failure,
};
use prisena_storage_access::{
    BoundFile, LIVE_READ_ENVELOPE, OPEN_ENVELOPE, OperationEnvelope, QUERY_ENVELOPE, RemoteLocator,
    RequestScope, RevisionWitness, StatKind, StatRequest, StorageAccess, StorageFailure,
    StorageSessionHandle, StorageSessionKey,
};
use sha2::{Digest, Sha256};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::{SelectedHostError, SelectedHostErrorCode};

/// An exact file selected by a native caller inside an authorized Storage
/// Session. Display fields are evidence and are never opened as paths.
pub struct RemoteRangeSelection {
    pub session: StorageSessionHandle,
    pub locator: RemoteLocator,
    pub protocol: String,
    pub source_name: String,
    pub source_path: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemoteRangeFence {
    Revoked,
    TrustChanged,
}

impl RemoteRangeFence {
    fn reason(self) -> StorageFailure {
        match self {
            Self::Revoked => StorageFailure::Revoked,
            Self::TrustChanged => StorageFailure::TrustChanged,
        }
    }
}

#[derive(Default)]
pub(crate) struct RangeSources {
    storage: Option<Arc<StorageAccess>>,
    sources: Vec<Weak<RangeIdentity>>,
}

impl RangeSources {
    pub(crate) fn storage(&mut self) -> Result<Arc<StorageAccess>, SelectedHostError> {
        if let Some(storage) = &self.storage {
            return Ok(storage.clone());
        }
        let storage =
            Arc::new(StorageAccess::new().map_err(|_| range_error(StorageFailure::Internal))?);
        self.storage = Some(storage.clone());
        Ok(storage)
    }

    pub(crate) fn bind(
        &mut self,
        selection: RemoteRangeSelection,
    ) -> Result<Arc<RangeBinding>, SelectedHostError> {
        let storage = self.storage()?;
        let key = storage
            .session_key(selection.session)
            .map_err(|error| range_error(error.reason))?;
        let fields = [
            &selection.source_name,
            &selection.source_path,
            &selection.protocol,
        ];
        if fields.into_iter().any(|value| {
            value.is_empty() || value.trim() != value || value.chars().any(char::is_control)
        }) || selection.source_name.len() > 1_024
            || selection.source_path.len() > 8_192
            || selection.protocol.len() > 64
            || !selection
                .protocol
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(range_error(StorageFailure::Protocol));
        }
        let display_location = url::Url::parse(&selection.source_path)
            .map_err(|_| range_error(StorageFailure::Protocol))?;
        if display_location.scheme() != selection.protocol
            || !display_location.username().is_empty()
            || display_location.password().is_some()
            || display_location.query().is_some()
            || display_location.fragment().is_some()
            || !display_location.path().starts_with('/')
        {
            return Err(range_error(StorageFailure::Protocol));
        }
        let identity = Arc::new(RangeIdentity {
            storage,
            selection,
            key,
            fence: watch::channel(None).0,
        });
        self.sources.retain(|source| source.strong_count() > 0);
        self.sources.push(Arc::downgrade(&identity));
        Ok(Arc::new(RangeBinding {
            identity,
            observed: Mutex::default(),
        }))
    }

    pub(crate) fn fence(&mut self, handle: StorageSessionHandle, cause: RemoteRangeFence) {
        let reason = cause.reason();
        self.sources.retain(|source| {
            let Some(identity) = source.upgrade() else {
                return false;
            };
            if identity.selection.session == handle {
                identity.fence.send_if_modified(|current| {
                    if current.is_some() {
                        return false;
                    }
                    *current = Some(reason.clone());
                    true
                });
            }
            true
        });
        if let Some(storage) = &self.storage {
            match cause {
                RemoteRangeFence::Revoked => storage.revoke_session(handle),
                RemoteRangeFence::TrustChanged => storage.invalidate_trust(handle),
            }
        }
    }
}

struct RangeIdentity {
    storage: Arc<StorageAccess>,
    selection: RemoteRangeSelection,
    key: StorageSessionKey,
    fence: watch::Sender<Option<StorageFailure>>,
}

pub(crate) struct RangeBinding {
    identity: Arc<RangeIdentity>,
    observed: Mutex<Observed>,
}

#[derive(Default)]
struct Observed {
    witness: Option<RevisionWitness>,
    drift: Option<StorageFailure>,
}

impl RangeBinding {
    pub(crate) fn new_opening(&self) -> Arc<Self> {
        Arc::new(Self {
            identity: self.identity.clone(),
            observed: Mutex::default(),
        })
    }

    fn hard_failure(&self) -> Option<StorageFailure> {
        self.identity.fence.borrow().clone()
    }

    pub(crate) fn authorize_live(&self) -> Result<(), SelectedHostError> {
        self.current_failure()
            .map_or(Ok(()), |failure| Err(range_error(failure)))
    }

    fn current_failure(&self) -> Option<StorageFailure> {
        self.hard_failure()
            .or_else(|| lock(&self.observed).drift.clone())
    }

    fn remember_drift(&self, reason: &StorageFailure) {
        if matches!(
            reason,
            StorageFailure::SourceChanged | StorageFailure::NotFound
        ) {
            lock(&self.observed)
                .drift
                .get_or_insert_with(|| reason.clone());
        }
    }

    async fn observe(
        &self,
        scope: RequestScope,
        opening: bool,
    ) -> Result<BoundFile, StorageFailure> {
        if let Some(reason) = self.current_failure() {
            return Err(reason);
        }
        let locator = self.identity.selection.locator.clone();
        let reading = self
            .identity
            .storage
            .stat(StatRequest {
                scope,
                locator: locator.clone(),
                kind: StatKind::FileWitness,
            })
            .await
            .map_err(|error| error.reason);
        let witness = match reading {
            Ok(reply) => reply.value.witness.ok_or(StorageFailure::Protocol)?,
            Err(reason) => {
                self.remember_drift(&reason);
                return Err(reason);
            }
        };
        let mut observed = lock(&self.observed);
        if let Some(reason) = self.hard_failure().or_else(|| observed.drift.clone()) {
            return Err(reason);
        }
        match observed.witness.as_ref() {
            None if opening => observed.witness = Some(witness.clone()),
            Some(expected) if *expected == witness => {}
            _ => {
                observed.drift = Some(StorageFailure::SourceChanged);
                return Err(StorageFailure::SourceChanged);
            }
        }
        Ok(BoundFile { locator, witness })
    }

    fn facts(&self, witness: &RevisionWitness) -> Result<RangeSourceFacts, StorageFailure> {
        let selection = &self.identity.selection;
        let revision = self.identity.key.connection_revision.as_bytes();
        let mut hash = Sha256::new();
        hash.update((revision.len() as u64).to_be_bytes());
        hash.update(revision);
        hash.update(witness.canonical_bytes());
        let hex = hex::encode(hash.finalize());
        let (seconds, nanos) = witness.modified_unix_time();
        let modified_at = u32::try_from(nanos)
            .ok()
            .and_then(|nanos| DateTime::from_timestamp(seconds, nanos))
            .ok_or(StorageFailure::Protocol)?
            .to_rfc3339_opts(SecondsFormat::AutoSi, true);
        Ok(RangeSourceFacts {
            source_length: Some(witness.file_len()),
            source_name: selection.source_name.clone(),
            source_path: selection.source_path.clone(),
            source_revision: format!("{}-{}", selection.protocol, &hex[..24]),
            modified_at,
        })
    }
}

pub(crate) struct RangeJob {
    state: Arc<WatchState>,
    owner_channel: OnceLock<Weak<HostChannelJob>>,
}

struct WatchState {
    source: Arc<RangeBinding>,
    gate: Mutex<Gate>,
    owner_released: CancellationToken,
    canceled: CancellationToken,
}

#[derive(Default)]
enum Gate {
    #[default]
    Waiting,
    Verified,
    WorkerTerminal,
    Canceled,
    Failed(StorageFailure),
}

enum Stop {
    Release,
    Cancel,
    WorkerEnd,
    DiscardSucceeded,
    WorkerLost,
    Fail(StorageFailure),
}

impl RangeJob {
    pub(crate) fn new(source: Arc<RangeBinding>) -> Self {
        Self {
            state: Arc::new(WatchState {
                source,
                gate: Mutex::default(),
                owner_released: CancellationToken::new(),
                canceled: CancellationToken::new(),
            }),
            owner_channel: OnceLock::new(),
        }
    }

    pub(crate) fn start(
        &self,
        channel: &Arc<HostChannelJob>,
        reference: String,
        class: OperationClassV1,
        wait: Duration,
    ) -> Result<(), WorkerConnectionError> {
        let envelope = match class {
            OperationClassV1::Open => OPEN_ENVELOPE,
            OperationClassV1::LiveRead => LIVE_READ_ENVELOPE,
            OperationClassV1::EngineExecution => QUERY_ENVELOPE,
            _ => return Err(WorkerConnectionError::InvalidRequest),
        };
        self.owner_channel
            .set(Arc::downgrade(channel))
            .map_err(|_| WorkerConnectionError::InvalidRequest)?;
        let state = self.state.clone();
        let job = channel.clone();
        let opening = class == OperationClassV1::Open;
        channel.spawn_host_watch(async move {
            state.watch(job, reference, opening, envelope, wait).await;
        })
    }

    pub(crate) fn cancel(&self) {
        self.state.canceled.cancel();
    }

    pub(crate) fn reading(
        &self,
        channel: &HostChannelJob,
    ) -> Result<Option<JobSnapshot>, WorkerConnectionError> {
        let gate = lock(&self.state.gate);
        if matches!(*gate, Gate::Failed(_) | Gate::Canceled) {
            let mut snapshot = channel.snapshot().unwrap_or_default();
            snapshot.job = Some(channel.job().clone());
            snapshot.state = if matches!(*gate, Gate::Canceled) {
                JobState::Canceled
            } else {
                JobState::Failed
            } as i32;
            snapshot.result_disposition = ResultDisposition::Unspecified as i32;
            snapshot.result = None;
            snapshot.credential_request = None;
            snapshot.failure = match &*gate {
                Gate::Failed(reason) => Some(range_job_failure(reason).to_wire()),
                _ => None,
            };
            return Ok(Some(snapshot));
        }
        let mut reading = channel.current()?;
        if let Some(snapshot) = &mut reading
            && terminal(snapshot)
            && (self.state.source.hard_failure().is_some()
                || (snapshot.state == JobState::Succeeded as i32
                    && !matches!(*gate, Gate::Verified))
                || (snapshot.state != JobState::Succeeded as i32
                    && !matches!(*gate, Gate::WorkerTerminal)))
        {
            snapshot.state = JobState::Running as i32;
            snapshot.result_disposition = ResultDisposition::Unspecified as i32;
            snapshot.result = None;
            snapshot.failure = None;
            snapshot.worker_timing = None;
        }
        Ok(reading)
    }

    pub(crate) fn result_allowed(&self) -> Result<(), SelectedHostError> {
        if let Some(reason) = self.state.source.hard_failure() {
            return Err(range_error(reason));
        }
        match &*lock(&self.state.gate) {
            Gate::Verified | Gate::WorkerTerminal => Ok(()),
            Gate::Waiting => Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "range-verification",
            )),
            Gate::Canceled => Err(SelectedHostError::new(
                SelectedHostErrorCode::OperationCancelled,
                "range-job",
            )),
            Gate::Failed(reason) => Err(range_error(reason.clone())),
        }
    }
}

impl Drop for RangeJob {
    fn drop(&mut self) {
        self.state.owner_released.cancel();
        if let Some(job) = self.owner_channel.get().and_then(Weak::upgrade) {
            job.release_without_waiting();
        }
    }
}

struct Operation {
    storage: Arc<StorageAccess>,
    scope: RequestScope,
}

impl Drop for Operation {
    fn drop(&mut self) {
        self.storage.finish_operation(self.scope.operation);
    }
}

impl WatchState {
    async fn wake_on_stop(&self) -> Stop {
        let mut authority = self.source.identity.fence.subscribe();
        tokio::select! {
            biased;
            () = self.owner_released.cancelled() => Stop::Release,
            reason = authority.wait_for(Option::is_some) => {
                Stop::Fail(reason.ok().and_then(|reason| reason.clone()).unwrap_or(StorageFailure::Revoked))
            }
            () = self.canceled.cancelled() => Stop::Cancel,
        }
    }

    async fn watch(
        &self,
        job: Arc<HostChannelJob>,
        reference: String,
        opening: bool,
        envelope: OperationEnvelope,
        wait: Duration,
    ) {
        let mut updates = job.changes();
        let mut operation = None;
        let mut service = None;
        let mut outcome = self
            .run(
                &job,
                &mut updates,
                &reference,
                opening,
                envelope,
                wait,
                &mut operation,
                &mut service,
            )
            .await;
        match outcome {
            Stop::WorkerEnd => {
                if let Some(service) = &service {
                    service.release();
                }
            }
            Stop::Cancel => {
                if let Some(service) = &service {
                    service.cancel();
                }
            }
            Stop::Fail(ref reason) => {
                self.source.remember_drift(reason);
                if let Some(service) = &service {
                    service.fail(reason.clone());
                }
            }
            Stop::Release | Stop::WorkerLost | Stop::DiscardSucceeded => {
                if let Some(service) = &service {
                    service.release();
                }
            }
        }
        if let Some(service) = service
            && let RangeServiceEnd::Failed(reason) = service.ended().await
            && !matches!(outcome, Stop::Release | Stop::Fail(_))
        {
            outcome = Stop::Fail(reason);
        }
        drop(operation);
        if matches!(outcome, Stop::Cancel) {
            outcome = self.after_cancel(&job, &mut updates).await;
        }
        if matches!(
            outcome,
            Stop::Release | Stop::Fail(_) | Stop::DiscardSucceeded
        ) {
            let release = job.clone();
            let _ = tokio::task::spawn_blocking(move || release.release_job()).await;
        }
        let mut gate = lock(&self.gate);
        match outcome {
            Stop::Fail(reason) => {
                self.source.remember_drift(&reason);
                *gate = Gate::Failed(reason);
            }
            Stop::WorkerEnd if !matches!(*gate, Gate::Verified) => {
                if let Some(code) = job
                    .snapshot()
                    .and_then(|snapshot| snapshot.failure)
                    .and_then(|failure| failure.code)
                {
                    match code.as_str() {
                        "sourceChanged" => {
                            self.source.remember_drift(&StorageFailure::SourceChanged)
                        }
                        "objectUnavailable" => {
                            self.source.remember_drift(&StorageFailure::NotFound)
                        }
                        _ => {}
                    }
                }
                *gate = Gate::WorkerTerminal;
            }
            Stop::DiscardSucceeded => *gate = Gate::Canceled,
            _ => {}
        }
        drop(gate);
        job.notify_host_change();
    }

    async fn after_cancel(&self, job: &HostChannelJob, updates: &mut watch::Receiver<u64>) -> Stop {
        let mut authority = self.source.identity.fence.subscribe();
        loop {
            match job.current() {
                Ok(Some(snapshot)) if snapshot.state == JobState::Succeeded as i32 => {
                    return Stop::DiscardSucceeded;
                }
                Ok(Some(snapshot)) if terminal(&snapshot) => return Stop::WorkerEnd,
                Ok(_) => {}
                Err(_) => return Stop::WorkerLost,
            }
            tokio::select! {
                biased;
                () = self.owner_released.cancelled() => return Stop::Release,
                reason = authority.wait_for(Option::is_some) => {
                    return Stop::Fail(reason.ok().and_then(|reason| reason.clone()).unwrap_or(StorageFailure::Revoked));
                }
                change = updates.changed() => {
                    if change.is_err() { return Stop::WorkerLost; }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn run(
        &self,
        job: &Arc<HostChannelJob>,
        updates: &mut watch::Receiver<u64>,
        reference: &str,
        opening: bool,
        envelope: OperationEnvelope,
        wait: Duration,
        operation: &mut Option<Operation>,
        service: &mut Option<Arc<HostRangeService>>,
    ) -> Stop {
        let (ready, received) = match self.readiness(job, updates, reference).await {
            Ok(ready) => ready,
            Err(stop) => return stop,
        };
        let storage = self.source.identity.storage.clone();
        let session = self.source.identity.selection.session;
        let scope =
            match storage.begin_operation(session, envelope, Some(received + envelope.wall_time()))
            {
                Ok(operation) => RequestScope { session, operation },
                Err(error) => return Stop::Fail(error.reason),
            };
        *operation = Some(Operation {
            storage: storage.clone(),
            scope,
        });
        let before_supply = received + wait.saturating_sub(Duration::from_secs(1));
        let file = tokio::select! {
            biased;
            stop = self.wake_on_stop() => return stop,
            result = tokio::time::timeout_at(before_supply.into(), self.source.observe(scope, opening)) =>
                match result {
                    Ok(Ok(file)) => file,
                    Ok(Err(reason)) => return Stop::Fail(reason),
                    Err(_) => return Stop::Fail(StorageFailure::Deadline),
                }
        };
        match job.current() {
            Ok(Some(snapshot)) if snapshot.credential_request.as_ref() == Some(&ready) => {}
            Ok(_) => return Stop::WorkerEnd,
            Err(_) => return Stop::WorkerLost,
        }
        let facts = match self.source.facts(&file.witness) {
            Ok(facts) => facts,
            Err(reason) => return Stop::Fail(reason),
        };
        let supply_job = job.clone();
        let result = tokio::task::spawn_blocking(move || {
            supply_job.supply_ranges(&ready, facts, storage, scope, file)
        })
        .await;
        let channel = match result {
            Ok(Ok(channel)) => Arc::new(channel),
            Ok(Err(WorkerConnectionError::WorkerLost | WorkerConnectionError::ProtocolFailure)) => {
                return Stop::WorkerLost;
            }
            Ok(Err(_)) if self.canceled.is_cancelled() => return Stop::Cancel,
            Ok(Err(_)) if self.owner_released.is_cancelled() => return Stop::Release,
            _ if Instant::now() >= scope.operation.deadline() => {
                return Stop::Fail(StorageFailure::Deadline);
            }
            _ => return Stop::Fail(StorageFailure::EndpointUnavailable),
        };
        *service = Some(channel.clone());

        let mut ended = None;
        loop {
            match job.current() {
                Ok(Some(snapshot)) if snapshot.state == JobState::Succeeded as i32 => break,
                Ok(Some(snapshot)) if terminal(&snapshot) => return Stop::WorkerEnd,
                Ok(_) => {}
                Err(_) => return Stop::WorkerLost,
            }
            tokio::select! {
                biased;
                stop = self.wake_on_stop() => return stop,
                outcome = channel.ended(), if ended.is_none() => {
                    if let RangeServiceEnd::Failed(reason) = outcome { return Stop::Fail(reason); }
                    ended = Some(outcome);
                }
                change = updates.changed() => {
                    if change.is_err() { return Stop::WorkerLost; }
                }
            }
        }
        let final_read = async {
            match channel.drain().await {
                RangeServiceEnd::Drained | RangeServiceEnd::PeerClosed { unfinished: false } => {}
                RangeServiceEnd::Failed(reason) => return Err(reason),
                _ => return Err(StorageFailure::Protocol),
            }
            self.source.observe(scope, false).await
        };
        tokio::select! {
            biased;
            stop = self.wake_on_stop() => return stop,
            result = final_read => {
                if let Err(reason) = result { return Stop::Fail(reason); }
            }
        }

        if job.current().is_err() {
            return Stop::WorkerLost;
        }
        *lock(&self.gate) = Gate::Verified;
        job.notify_host_change();
        drop(operation.take());

        loop {
            if job.settled() {
                return Stop::WorkerEnd;
            }
            tokio::select! {
                biased;
                stop = self.wake_on_stop() => return stop,
                change = updates.changed() => {
                    if change.is_err() || job.current().is_err() { return Stop::WorkerLost; }
                }
            }
        }
    }

    async fn readiness(
        &self,
        job: &Arc<HostChannelJob>,
        updates: &mut watch::Receiver<u64>,
        reference: &str,
    ) -> Result<(CredentialRequest, Instant), Stop> {
        loop {
            if let Ok(Some((snapshot, received))) = job.timed_snapshot() {
                if let Some(ready) = snapshot.credential_request {
                    if ready.job.as_ref() != Some(job.job())
                        || ready.source_reference.as_deref() != Some(reference)
                        || ready.connection_revision.is_some()
                    {
                        return Err(Stop::Fail(StorageFailure::Protocol));
                    }
                    return Ok((ready, received));
                }
                if snapshot.state == JobState::Succeeded as i32 {
                    return Err(Stop::Fail(StorageFailure::Protocol));
                }
                if terminal(&snapshot) {
                    return Err(Stop::WorkerEnd);
                }
            } else if job.current().is_err() {
                return Err(Stop::WorkerLost);
            }
            tokio::select! {
                biased;
                stop = self.wake_on_stop() => return Err(stop),
                change = updates.changed() => {
                    if change.is_err() { return Err(Stop::WorkerLost); }
                }
            }
        }
    }
}

fn terminal(snapshot: &JobSnapshot) -> bool {
    matches!(
        JobState::try_from(snapshot.state),
        Ok(JobState::Succeeded | JobState::Failed | JobState::Canceled)
    )
}

pub(crate) fn range_error(failure: StorageFailure) -> SelectedHostError {
    let operation_failure = range_job_failure(&failure);
    SelectedHostError {
        code: SelectedHostErrorCode::InvalidAuthority,
        subject: operation_failure.subject.clone(),
        operation_failure: Some(Box::new(operation_failure)),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
