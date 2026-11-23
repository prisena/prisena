//! Core's authority and result fence for an explicitly opened remote file.

#[cfg(feature = "development-loopback")]
use std::fs::File;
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
#[cfg(feature = "hdfs-kerberos")]
use prisena_storage_access::hdfs::HdfsKeytabSource;
#[cfg(feature = "s3")]
use prisena_storage_access::s3::S3CredentialSource;
use prisena_storage_access::{
    BoundFile, LIVE_READ_ENVELOPE, OPEN_ENVELOPE, OperationEnvelope, QUERY_ENVELOPE, RemoteLocator,
    RequestScope, RevisionWitness, StatKind, StatRequest, StorageAccess, StorageError,
    StorageFailure, StorageSessionHandle, StorageSessionKey, UnsupportedSource,
};
use sha2::{Digest, Sha256};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::{SelectedHostError, SelectedHostErrorCode};

/// An exact file selected by a native caller inside an authorized Storage
/// Session. Display fields are evidence and are never opened as paths.
pub struct RemoteRangeSelection {
    pub session_key: StorageSessionKey,
    pub resolve_session: Box<RemoteRangeSessionResolver>,
    pub locator: RemoteLocator,
    pub picked_file: Option<PickedRangeFile>,
    pub protocol: String,
    pub source_name: String,
    pub source_path: String,
}

/// An opening's previously observed identity, checked once against the
/// first full witness. A local descriptor prevents inode reuse in the picker.
pub struct PickedRangeFile {
    identity: PickedFileIdentity,
}

enum PickedFileIdentity {
    #[cfg(feature = "development-loopback")]
    Loopback {
        device: u64,
        inode: u64,
        _descriptor: File,
    },
    #[cfg(feature = "hdfs")]
    Hdfs {
        file_id: u64,
        length: u64,
        modified: (i64, i64),
    },
}

impl PickedRangeFile {
    #[cfg(feature = "development-loopback")]
    pub(crate) fn new(descriptor: File, device: u64, inode: u64) -> Self {
        Self {
            identity: PickedFileIdentity::Loopback {
                device,
                inode,
                _descriptor: descriptor,
            },
        }
    }

    #[cfg(feature = "hdfs")]
    pub(crate) fn hdfs(file_id: u64, length: u64, modified: (i64, i64)) -> Self {
        Self {
            identity: PickedFileIdentity::Hdfs {
                file_id,
                length,
                modified,
            },
        }
    }

    fn matches(&self, witness: &RevisionWitness) -> bool {
        match (&self.identity, witness) {
            #[cfg(feature = "development-loopback")]
            (
                PickedFileIdentity::Loopback { device, inode, .. },
                RevisionWitness::Loopback {
                    device: actual_device,
                    inode: actual_inode,
                    ..
                },
            ) => (device, inode) == (actual_device, actual_inode),
            #[cfg(feature = "hdfs")]
            (
                PickedFileIdentity::Hdfs {
                    file_id,
                    length,
                    modified,
                },
                RevisionWitness::Hdfs(actual),
            ) => {
                (*file_id, *length, *modified)
                    == (
                        actual.file_id(),
                        actual.file_len(),
                        witness.modified_unix_time(),
                    )
            }
            #[cfg(any(feature = "hdfs", not(feature = "development-loopback")))]
            _ => false,
        }
    }
}

/// Recheck the original Binding and get or create its session instance.
/// This prepares in-memory state only; sign-in runs inside the observed operation.
pub type RemoteRangeSessionResolver = dyn Fn(&StorageAccess, &StorageSessionKey) -> Result<StorageSessionHandle, StorageError>
    + Send
    + Sync;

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
    vault_locked: bool,
    sources: Vec<Weak<RangeIdentity>>,
    #[cfg(feature = "hdfs-kerberos")]
    hdfs_keytabs: Option<Arc<dyn HdfsKeytabSource>>,
    #[cfg(feature = "s3")]
    s3_credentials: Option<Arc<dyn S3CredentialSource>>,
    #[cfg(feature = "hdfs-kerberos")]
    settings_authority_revoked: bool,
}

impl RangeSources {
    pub(crate) fn storage(&mut self) -> Result<Arc<StorageAccess>, SelectedHostError> {
        if let Some(storage) = &self.storage {
            return Ok(storage.clone());
        }
        let storage =
            Arc::new(StorageAccess::new().map_err(|_| range_error(StorageFailure::Internal))?);
        storage.set_vault_locked(self.vault_locked);
        #[cfg(feature = "hdfs-kerberos")]
        if self.settings_authority_revoked {
            storage.revoke_settings_authority();
        }
        #[cfg(feature = "hdfs-kerberos")]
        if let Some(source) = self.hdfs_keytabs.take() {
            storage
                .install_hdfs_keytab_source(source)
                .map_err(range_error)?;
        }
        #[cfg(feature = "s3")]
        if let Some(source) = self.s3_credentials.take() {
            storage
                .install_s3_credential_source(source)
                .map_err(range_error)?;
        }
        self.storage = Some(storage.clone());
        Ok(storage)
    }

    #[cfg(feature = "hdfs-kerberos")]
    pub(crate) fn install_hdfs_keytab_source(
        &mut self,
        source: Arc<dyn HdfsKeytabSource>,
    ) -> Result<(), SelectedHostError> {
        if let Some(storage) = &self.storage {
            return storage
                .install_hdfs_keytab_source(source)
                .map_err(range_error);
        }
        if self.hdfs_keytabs.is_some() {
            return Err(range_error(StorageFailure::Internal));
        }
        self.hdfs_keytabs = Some(source);
        Ok(())
    }

    pub(crate) fn set_vault_locked(&mut self, locked: bool) {
        self.vault_locked = locked;
        if let Some(storage) = &self.storage {
            storage.set_vault_locked(locked);
        }
    }

    #[cfg(feature = "s3")]
    pub(crate) fn install_s3_credential_source(
        &mut self,
        source: Arc<dyn S3CredentialSource>,
    ) -> Result<(), SelectedHostError> {
        if let Some(storage) = &self.storage {
            return storage
                .install_s3_credential_source(source)
                .map_err(range_error);
        }
        if self.s3_credentials.is_some() {
            return Err(range_error(StorageFailure::Internal));
        }
        self.s3_credentials = Some(source);
        Ok(())
    }

    #[cfg(feature = "hdfs-kerberos")]
    pub(crate) fn revoke_settings_authority(&mut self) {
        self.settings_authority_revoked = true;
        self.fence_sources(|_| true, StorageFailure::Revoked);
        if let Some(storage) = &self.storage {
            storage.revoke_settings_authority();
        }
    }

    #[cfg(feature = "hdfs-kerberos")]
    pub(crate) fn settings_authority_revoked(&self) -> bool {
        self.settings_authority_revoked
    }

    pub(crate) fn bind(
        &mut self,
        selection: RemoteRangeSelection,
    ) -> Result<Arc<RangeBinding>, SelectedHostError> {
        self.bind_selection(
            selection,
            #[cfg(feature = "s3")]
            None,
        )
    }

    pub(crate) fn bind_selection(
        &mut self,
        mut selection: RemoteRangeSelection,
        #[cfg(feature = "s3")] s3_credential_source: Option<
            crate::application_settings::CredentialSource,
        >,
    ) -> Result<Arc<RangeBinding>, SelectedHostError> {
        #[cfg(feature = "hdfs-kerberos")]
        if self.settings_authority_revoked {
            return Err(range_error(StorageFailure::Revoked));
        }
        self.sources.retain(|source| source.strong_count() > 0);
        for identity in self.sources.iter().filter_map(Weak::upgrade) {
            if identity.selection.session_key == selection.session_key
                && let Some(reason) = identity.hard_failure()
            {
                return Err(range_error(reason));
            }
        }
        let fields = [&selection.source_path, &selection.protocol];
        if !prisena_format_plugin_contract::range_channel::valid_source_name(
            &selection.source_name,
            &selection.source_path,
        ) || fields.into_iter().any(|value| {
            value.is_empty() || value.trim() != value || value.chars().any(char::is_control)
        }) || selection.source_path.len() > 8_192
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
        let picked_file = selection.picked_file.take();
        let identity = Arc::new(RangeIdentity {
            storage: self.storage()?,
            selection,
            #[cfg(feature = "s3")]
            s3_credential_source,
            fence: watch::channel(None).0,
        });
        self.sources.push(Arc::downgrade(&identity));
        Ok(Arc::new(RangeBinding {
            identity,
            observed: Mutex::new(Observed {
                picked_file,
                ..Default::default()
            }),
        }))
    }

    #[cfg(any(feature = "hdfs", feature = "s3"))]
    pub(crate) fn drain_session(&self, key: &StorageSessionKey) {
        if let Some(storage) = &self.storage {
            storage.drain_session_key(key);
        }
    }

    #[cfg(feature = "hdfs-kerberos")]
    pub(crate) fn forget_replaced_hdfs_binding(&self, key: &StorageSessionKey) {
        if let Some(storage) = &self.storage {
            storage.forget_replaced_hdfs_binding(key);
        }
    }

    pub(crate) fn fence(&mut self, key: &StorageSessionKey, cause: RemoteRangeFence) {
        self.fence_sources(|candidate| candidate == key, cause.reason());
        if let Some(storage) = &self.storage {
            match cause {
                RemoteRangeFence::Revoked => storage.revoke_session_key(key),
                RemoteRangeFence::TrustChanged => storage.invalidate_trust_for_key(key),
            }
        }
    }

    #[cfg(any(feature = "hdfs", feature = "s3"))]
    pub(crate) fn revoke_connection(&mut self, connection: &str) {
        self.fence_sources(
            |key| key.connection_id == connection,
            StorageFailure::Revoked,
        );
        if let Some(storage) = &self.storage {
            storage.revoke_connection(connection);
        }
    }

    #[cfg(feature = "s3")]
    pub(crate) fn revoke_credential_binding(&mut self, connection: &str, binding: &str) {
        self.fence_sources(
            |key| key.connection_id == connection && key.credential_binding == binding,
            StorageFailure::Revoked,
        );
        if let Some(storage) = &self.storage {
            storage.revoke_credential_binding(connection, binding);
        }
    }

    fn fence_sources(
        &mut self,
        matches: impl Fn(&StorageSessionKey) -> bool,
        reason: StorageFailure,
    ) {
        self.sources.retain(|source| {
            let Some(identity) = source.upgrade() else {
                return false;
            };
            if matches(&identity.selection.session_key) {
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
    }
}

struct RangeIdentity {
    storage: Arc<StorageAccess>,
    selection: RemoteRangeSelection,
    #[cfg(feature = "s3")]
    s3_credential_source: Option<crate::application_settings::CredentialSource>,
    fence: watch::Sender<Option<StorageFailure>>,
}

impl RangeIdentity {
    fn hard_failure(&self) -> Option<StorageFailure> {
        self.fence.borrow().clone()
    }

    fn begin(
        &self,
        envelope: OperationEnvelope,
        deadline: Instant,
    ) -> Result<Operation, StorageFailure> {
        // Hold the fence through this local step so an authority revocation
        // closes any instance resolved here before it returns to its caller.
        let fence = self.fence.borrow();
        if let Some(reason) = &*fence {
            return Err(reason.clone());
        }
        let key = &self.selection.session_key;
        let operation = (|| {
            let session = (self.selection.resolve_session)(&self.storage, key)?;
            if self.storage.session_key(session)? != *key {
                return Err(StorageFailure::PermissionDenied.into());
            }
            let operation = self
                .storage
                .begin_operation(session, envelope, Some(deadline))?;
            Ok::<_, StorageError>(Operation {
                storage: self.storage.clone(),
                scope: RequestScope { session, operation },
            })
        })();
        drop(fence);
        operation.map_err(|error| error.reason)
    }
}

pub(crate) struct RangeBinding {
    identity: Arc<RangeIdentity>,
    observed: Mutex<Observed>,
}

#[derive(Default)]
struct Observed {
    picked_file: Option<PickedRangeFile>,
    witness: Option<RevisionWitness>,
    drift: Option<StorageFailure>,
    #[cfg(feature = "hdfs")]
    hdfs_protection: Option<crate::hdfs_checks::HdfsProtectionFacts>,
}

impl RangeBinding {
    pub(crate) fn new_opening(&self) -> Arc<Self> {
        Arc::new(Self {
            identity: self.identity.clone(),
            observed: Mutex::default(),
        })
    }

    fn hard_failure(&self) -> Option<StorageFailure> {
        self.identity.hard_failure()
    }

    pub(crate) fn authorize_live(&self) -> Result<(), SelectedHostError> {
        self.current_failure()
            .map_or(Ok(()), |failure| Err(range_error(failure)))
    }

    #[cfg(feature = "hdfs")]
    pub(crate) fn hdfs_protection(&self) -> Option<crate::hdfs_checks::HdfsProtectionFacts> {
        lock(&self.observed).hdfs_protection.clone()
    }

    pub(crate) fn authorize_publication(&self) -> Result<(), SelectedHostError> {
        self.hard_failure()
            .map_or(Ok(()), |failure| Err(range_error(failure)))
    }

    fn current_failure(&self) -> Option<StorageFailure> {
        self.hard_failure()
            .or_else(|| lock(&self.observed).drift.clone())
    }

    fn remember_drift(&self, reason: &StorageFailure) {
        let mut observed = lock(&self.observed);
        let refused_layout = matches!(
            reason,
            StorageFailure::UnsupportedSource(
                UnsupportedSource::ErasureCoded | UnsupportedSource::EncryptionZone
            )
        );
        if matches!(
            reason,
            StorageFailure::SourceChanged | StorageFailure::NotFound
        ) || (refused_layout && observed.witness.is_some())
        {
            observed.drift.get_or_insert_with(|| reason.clone());
        }
    }

    async fn observe(&self, scope: RequestScope) -> Result<BoundFile, StorageFailure> {
        if let Some(reason) = self.current_failure() {
            return Err(reason);
        }
        #[cfg(feature = "s3")]
        if let Some(credential) = &self.identity.s3_credential_source {
            self.identity
                .storage
                .prepare_opened_s3_source(
                    scope,
                    matches!(
                        credential,
                        crate::application_settings::CredentialSource::VaultStatic {}
                    ),
                )
                .await
                .map_err(|error| error.reason)?;
        }
        let locator = self.identity.selection.locator.clone();
        let reply = self
            .identity
            .storage
            .stat(StatRequest {
                scope,
                locator: locator.clone(),
                kind: StatKind::FileWitness,
            })
            .await
            .map_err(|error| match error.reason {
                StorageFailure::NotFile
                | StorageFailure::UnsupportedSource(UnsupportedSource::Symlink)
                    if lock(&self.observed).witness.is_some() =>
                {
                    StorageFailure::SourceChanged
                }
                reason => reason,
            })?;
        let witness = reply.value.witness.ok_or(StorageFailure::Protocol)?;
        Ok(BoundFile { locator, witness })
    }

    fn verify_observation(
        &self,
        file: &BoundFile,
        opening: bool,
        picked_file: Option<PickedRangeFile>,
    ) -> Result<(), StorageFailure> {
        let mut observed = lock(&self.observed);
        if let Some(reason) = self.hard_failure().or_else(|| observed.drift.clone()) {
            return Err(reason);
        }
        match observed.witness.as_ref() {
            None if opening => {
                if picked_file.is_some_and(|picked| !picked.matches(&file.witness)) {
                    observed.drift = Some(StorageFailure::SourceChanged);
                    return Err(StorageFailure::SourceChanged);
                }
                observed.witness = Some(file.witness.clone());
            }
            Some(expected) if *expected == file.witness => {}
            _ => {
                observed.drift = Some(StorageFailure::SourceChanged);
                return Err(StorageFailure::SourceChanged);
            }
        }
        Ok(())
    }

    fn facts(&self, witness: &RevisionWitness) -> Result<RangeSourceFacts, StorageFailure> {
        let selection = &self.identity.selection;
        let revision = selection.session_key.connection_revision.as_bytes();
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
        #[cfg(feature = "s3")]
        let revision_kind = match witness {
            RevisionWitness::S3(object) if object.version().is_some() => "version",
            RevisionWitness::S3(_) => "etag",
            _ => selection.protocol.as_str(),
        };
        #[cfg(not(feature = "s3"))]
        let revision_kind = selection.protocol.as_str();
        Ok(RangeSourceFacts {
            source_length: Some(witness.file_len()),
            source_name: selection.source_name.clone(),
            source_path: selection.source_path.clone(),
            source_revision: format!("{revision_kind}-{}", &hex[..24]),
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
    picked_file: Mutex<Option<PickedRangeFile>>,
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
    WorkerLost,
    Canceled,
    Failed(StorageFailure),
}

enum Stop {
    Release,
    Cancel,
    WorkerEnd,
    Verified,
    DiscardSucceeded,
    WorkerLost,
    Fail(StorageFailure),
}

impl RangeJob {
    pub(crate) fn new(source: Arc<RangeBinding>) -> Self {
        let picked_file = lock(&source.observed).picked_file.take();
        Self {
            state: Arc::new(WatchState {
                source,
                picked_file: Mutex::new(picked_file),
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
        let mut reading = match channel.current() {
            Ok(reading) => reading,
            Err(WorkerConnectionError::WorkerLost | WorkerConnectionError::ProtocolFailure)
                if matches!(*gate, Gate::Waiting) =>
            {
                // The range watch can own a more precise failure than the
                // lost control epoch, such as expiry during descriptor supply.
                channel.snapshot()
            }
            Err(error) => return Err(error),
        };
        if let Some(snapshot) = &mut reading
            && terminal(snapshot)
            && ((snapshot.result.is_some() && self.state.source.hard_failure().is_some())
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
            Gate::Waiting | Gate::WorkerLost => Err(SelectedHostError::new(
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
        self.storage.cancel_operation(self.scope.operation);
    }
}

#[derive(Clone, Copy)]
struct RangeCompletionDeadline {
    at: Instant,
    ticket_expiry: bool,
}

impl RangeCompletionDeadline {
    fn new(operation: Instant, ticket: Option<Instant>) -> Self {
        match ticket.filter(|ticket| *ticket < operation) {
            Some(at) => Self {
                at,
                ticket_expiry: true,
            },
            None => Self {
                at: operation,
                ticket_expiry: false,
            },
        }
    }

    fn reason(self) -> StorageFailure {
        if self.ticket_expiry {
            StorageFailure::CredentialExpired
        } else {
            StorageFailure::Deadline
        }
    }

    fn expired(self) -> Option<StorageFailure> {
        (Instant::now() >= self.at).then(|| self.reason())
    }

    async fn wait(self) -> StorageFailure {
        tokio::time::sleep_until(self.at.into()).await;
        self.reason()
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
            Stop::Verified | Stop::WorkerEnd => {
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
        if let Some(operation) = &operation
            && matches!(outcome, Stop::Verified)
            && self.source.hard_failure().is_none()
        {
            operation
                .storage
                .finish_operation(operation.scope.operation);
        }
        drop(operation);
        if matches!(outcome, Stop::Cancel) {
            outcome = self.after_cancel(&job, &mut updates).await;
        }
        if matches!(outcome, Stop::Verified | Stop::WorkerEnd) {
            outcome = if let Some(reason) = self.source.hard_failure() {
                Stop::Fail(reason)
            } else {
                let gate = if matches!(outcome, Stop::Verified) {
                    Gate::Verified
                } else {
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
                    Gate::WorkerTerminal
                };
                *lock(&self.gate) = gate;
                job.notify_host_change();
                self.wait_for_settlement(&job, &mut updates).await
            };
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
            Stop::DiscardSucceeded => *gate = Gate::Canceled,
            Stop::WorkerLost => *gate = Gate::WorkerLost,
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
        // Let the watch own the original pick, including failures before
        // readiness or before the first observation returns.
        let picked_file = lock(&self.picked_file).take();
        let (ready, received) = match self.readiness(job, updates, reference).await {
            Ok(ready) => ready,
            Err(stop) => return stop,
        };
        let before_supply = received + wait.saturating_sub(Duration::from_secs(1));
        if Instant::now() >= before_supply {
            return Stop::Fail(StorageFailure::Deadline);
        }
        let started = match self
            .source
            .identity
            .begin(envelope, received + envelope.wall_time())
        {
            Ok(operation) => operation,
            Err(reason) => return Stop::Fail(reason),
        };
        let scope = started.scope;
        let storage = started.storage.clone();
        *operation = Some(started);
        let observation = tokio::select! {
            biased;
            stop = self.wake_on_stop() => return stop,
            result = tokio::time::timeout_at(before_supply.into(), self.source.observe(scope)) =>
                result.unwrap_or(Err(StorageFailure::Deadline)),
        };
        #[cfg(feature = "hdfs-kerberos")]
        let ticket = if self.source.identity.selection.protocol == "hdfs" {
            match storage.hdfs_operation_read_ticket_deadline(scope) {
                Ok(ticket) => ticket,
                Err(error) => return Stop::Fail(error.reason),
            }
        } else {
            None
        };
        #[cfg(not(feature = "hdfs-kerberos"))]
        let ticket = None;
        let completion_deadline = RangeCompletionDeadline::new(scope.operation.deadline(), ticket);
        match job.current() {
            Ok(Some(snapshot)) if snapshot.credential_request.as_ref() == Some(&ready) => {}
            Ok(_) => {
                return self
                    .await_unsupplied_terminal(job, updates, completion_deadline)
                    .await;
            }
            Err(_) => return Stop::WorkerLost,
        }
        if let Some(reason) = completion_deadline.expired() {
            return Stop::Fail(reason);
        }
        if Instant::now() >= before_supply {
            return Stop::Fail(StorageFailure::Deadline);
        }
        let file = match observation {
            Ok(file) => file,
            Err(reason) => return Stop::Fail(reason),
        };
        if let Err(reason) = self.source.verify_observation(&file, opening, picked_file) {
            return Stop::Fail(reason);
        }
        let facts = match self.source.facts(&file.witness) {
            Ok(facts) => facts,
            Err(reason) => return Stop::Fail(reason),
        };
        let supply_job = job.clone();
        let owner_released = self.owner_released.clone();
        let supply_deadline = before_supply.min(completion_deadline.at);
        let result = tokio::task::spawn_blocking(move || {
            if Instant::now() >= supply_deadline {
                return Err(WorkerConnectionError::ControlTimeout);
            }
            supply_job.supply_ranges(
                &ready,
                facts,
                storage,
                scope,
                file,
                owner_released,
                completion_deadline.at,
            )
        })
        .await;
        let channel = match result {
            Ok(Ok(Some(channel))) => Arc::new(channel),
            Ok(Err(_)) if self.canceled.is_cancelled() => return Stop::Cancel,
            Ok(Err(_)) if self.owner_released.is_cancelled() => return Stop::Release,
            _ if Instant::now() >= completion_deadline.at => {
                return Stop::Fail(completion_deadline.reason());
            }
            Ok(Ok(None)) => {
                return self
                    .await_unsupplied_terminal(job, updates, completion_deadline)
                    .await;
            }
            Ok(Err(WorkerConnectionError::WorkerLost | WorkerConnectionError::ProtocolFailure)) => {
                return Stop::WorkerLost;
            }
            Ok(Err(WorkerConnectionError::ControlTimeout)) if Instant::now() >= supply_deadline => {
                return Stop::Fail(
                    completion_deadline
                        .expired()
                        .unwrap_or(StorageFailure::Deadline),
                );
            }
            _ => return Stop::Fail(StorageFailure::EndpointUnavailable),
        };
        *service = Some(channel.clone());

        let mut ended = None;
        loop {
            if let Some(reason) = completion_deadline.expired() {
                return Stop::Fail(reason);
            }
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
                reason = completion_deadline.wait() => {
                    return Stop::Fail(reason);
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
            self.source.observe(scope).await
        };
        let observation = tokio::select! {
            biased;
            stop = self.wake_on_stop() => return stop,
            reason = completion_deadline.wait() => return Stop::Fail(reason),
            result = final_read => result,
        };

        if job.current().is_err() {
            return Stop::WorkerLost;
        }
        if let Some(reason) = completion_deadline.expired() {
            return Stop::Fail(reason);
        }
        match observation.and_then(|file| {
            self.source.verify_observation(&file, false, None)?;
            #[cfg(feature = "hdfs")]
            if opening && matches!(file.witness, RevisionWitness::Hdfs(_)) {
                let observed = self
                    .source
                    .identity
                    .storage
                    .hdfs_operation_protection(scope)
                    .map_err(|error| error.reason)?
                    .ok_or(StorageFailure::Protocol)?;
                lock(&self.source.observed).hdfs_protection = Some(observed.into());
            }
            Ok(())
        }) {
            Ok(()) => completion_deadline
                .expired()
                .map_or(Stop::Verified, Stop::Fail),
            Err(reason) => Stop::Fail(reason),
        }
    }

    async fn await_unsupplied_terminal(
        &self,
        job: &HostChannelJob,
        updates: &mut watch::Receiver<u64>,
        deadline: RangeCompletionDeadline,
    ) -> Stop {
        loop {
            match job.current() {
                Ok(Some(snapshot)) if snapshot.state == JobState::Succeeded as i32 => {
                    return Stop::Fail(StorageFailure::Protocol);
                }
                Ok(Some(snapshot)) if terminal(&snapshot) => return Stop::WorkerEnd,
                Ok(_) => {}
                Err(_) => return Stop::WorkerLost,
            }
            tokio::select! {
                biased;
                stop = self.wake_on_stop() => return stop,
                reason = deadline.wait() => return Stop::Fail(reason),
                change = updates.changed() => {
                    if change.is_err() { return Stop::WorkerLost; }
                }
            }
        }
    }

    async fn wait_for_settlement(
        &self,
        job: &HostChannelJob,
        updates: &mut watch::Receiver<u64>,
    ) -> Stop {
        let mut authority = self.source.identity.fence.subscribe();
        loop {
            if job.settled() {
                return Stop::WorkerEnd;
            }
            tokio::select! {
                biased;
                () = self.owner_released.cancelled() => return Stop::Release,
                reason = authority.wait_for(Option::is_some) => {
                    return Stop::Fail(reason.ok().and_then(|reason| reason.clone()).unwrap_or(StorageFailure::Revoked));
                }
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

#[cfg(all(test, feature = "development-loopback"))]
#[test]
fn dispatch_takes_the_picker_lease_from_the_opening() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory
        .path()
        .canonicalize()
        .unwrap()
        .join("picked.parquet");
    std::fs::write(&path, b"fixture").unwrap();
    let descriptor = File::open(&path).unwrap();
    let selection = crate::loopback_range_selection(&path, &descriptor).unwrap();
    let binding = RangeSources::default().bind(selection).unwrap();
    assert!(lock(&binding.observed).picked_file.is_some());

    let job = RangeJob::new(binding.clone());
    assert!(lock(&job.state.picked_file).is_some());
    assert!(lock(&binding.observed).picked_file.is_none());
    drop(job);
    assert!(lock(&binding.observed).picked_file.is_none());
}

#[cfg(test)]
#[tokio::test]
async fn a_worker_wait_without_io_observes_the_pinned_ticket_cutoff() {
    let start = Instant::now();
    let ticket = RangeCompletionDeadline::new(
        start + Duration::from_secs(5),
        Some(start + Duration::from_millis(20)),
    );
    let outcome = tokio::select! {
        reason = ticket.wait() => reason,
        reason = std::future::pending::<StorageFailure>() => reason,
    };
    assert_eq!(outcome, StorageFailure::CredentialExpired);
    let operation = RangeCompletionDeadline::new(
        start + Duration::from_millis(20),
        Some(start + Duration::from_secs(5)),
    );
    assert_eq!(operation.wait().await, StorageFailure::Deadline);
}
