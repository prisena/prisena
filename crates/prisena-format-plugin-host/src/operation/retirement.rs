//! Independent original-paid native retirement subscriptions (ADR-0255).
//! Native Prepared/accepted-Job identity binds every incoming fact; a decoded
//! field cannot mint its expected identity, payment, Source or qualification.
use super::{ConnectionInner, HostChannelJob, PreparedHostJob, WorkerConnectionError};
use prisena_format_plugin_contract::{
    grpc::valid_wire_id,
    reader_grant::{NativeIdentity, native_identity_fingerprint},
    reader_partition::{FormatPartitionGrant, ReaderAliasesReleased, ReaderWorkRetired},
    reader_retirement::{ImportEnd, JobBinding, Kind, Message, RETIREMENT_FRAME_BYTES, Role},
};
use std::{
    alloc::Layout,
    any::Any,
    sync::{Arc, Weak},
};

pub use crate::hdfs_reader_startup::{
    AuthenticatedReaderValuesReleased as AuthenticatedReaderAliasesReleased,
    AuthenticatedReaderWorkRetired,
};
pub use prisena_format_plugin_contract::reader_retirement::Role as RetirementRole;
type Result<T> = std::result::Result<T, WorkerConnectionError>;
const FAILURE: WorkerConnectionError = WorkerConnectionError::ProtocolFailure;
const ID_BYTES: usize = 128;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct NativeId {
    bytes: [u8; ID_BYTES],
    len: u8,
}
impl NativeId {
    pub(super) fn new(value: &str) -> Result<Self> {
        if !valid_wire_id(value, ID_BYTES) {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let mut bytes = [0; ID_BYTES];
        bytes[..value.len()].copy_from_slice(value.as_bytes());
        Ok(Self {
            bytes,
            len: value.len() as u8,
        })
    }
    pub(crate) fn get(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).expect("admitted native ID")
    }
}

/// Read-only original source identity from actual native preparation. It is
/// not source authority, money, native qualification or an input from a frame.
/// Its Weak/backing overlap belongs in the original caller's prepaid census.
pub struct ReaderRetirementSource {
    connection: Weak<ConnectionInner>,
    prepared: u64,
    epoch: NativeId,
    source: NativeId,
    pregrant: [u8; 32],
    initial_pregrant: [u8; 32],
    revision: NativeId,
    metadata_profile: [u8; 32],
    readiness: [u8; 32],
    release: [u8; 32],
    connection_fingerprint: [u8; 32],
    binding_fingerprint: [u8; 32],
    source_epoch: u64,
    witness: [u8; 32],
}
impl ReaderRetirementSource {
    pub fn source_reference(&self) -> &str {
        self.source.get()
    }
    pub fn worker_epoch(&self) -> &str {
        self.epoch.get()
    }
    pub fn pregrant_nonce(&self) -> &[u8; 32] {
        &self.pregrant
    }
    pub fn from_prepared(prepared: &PreparedHostJob) -> Result<Self> {
        let native = prepared
            .native_reader
            .as_ref()
            .ok_or(WorkerConnectionError::InvalidRequest)?;
        let header = native.header();
        let source = &header.source;
        let operation = &header.operation;
        let connection = prepared
            .connection
            .upgrade()
            .ok_or(WorkerConnectionError::WorkerLost)?;
        let epoch = connection
            .call_context
            .worker_epoch
            .as_deref()
            .ok_or(WorkerConnectionError::InvalidRequest)?;
        if source.worker_epoch != epoch
            || prepared.request.source_reference.as_deref() != Some(source.source_reference)
            || prepared.request.connection_revision.is_some()
            || prepared
                .request
                .owner
                .as_ref()
                .and_then(|o| o.window_id.as_deref())
                != Some(operation.window_id)
            || prepared.request.operation_key.as_deref() != Some(operation.operation_key)
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        Ok(Self {
            connection: prepared.connection.clone(),
            prepared: prepared.sequence,
            epoch: NativeId::new(epoch)?,
            source: NativeId::new(source.source_reference)?,
            pregrant: operation.operation_pregrant_nonce,
            initial_pregrant: source.initial_source_pregrant_nonce,
            revision: NativeId::new(source.connection_revision)?,
            metadata_profile: source.metadata_profile_digest,
            readiness: source.source_readiness,
            release: source.release_nonce,
            connection_fingerprint: native_identity_fingerprint(
                NativeIdentity::Connection,
                source.connection_id,
            )
            .map_err(|_| WorkerConnectionError::InvalidRequest)?,
            binding_fingerprint: native_identity_fingerprint(
                NativeIdentity::CredentialBinding,
                source.credential_binding_id,
            )
            .map_err(|_| WorkerConnectionError::InvalidRequest)?,
            source_epoch: source.source_correlation_epoch,
            witness: source.witness_fingerprint,
        })
    }
    pub(super) fn duplicate(&self) -> Self {
        Self {
            connection: self.connection.clone(),
            prepared: self.prepared,
            epoch: self.epoch,
            source: self.source,
            pregrant: self.pregrant,
            initial_pregrant: self.initial_pregrant,
            revision: self.revision,
            metadata_profile: self.metadata_profile,
            readiness: self.readiness,
            release: self.release,
            connection_fingerprint: self.connection_fingerprint,
            binding_fingerprint: self.binding_fingerprint,
            source_epoch: self.source_epoch,
            witness: self.witness,
        }
    }
    fn check_partition(&self, job: &str, original: &FormatPartitionGrant) -> Result<()> {
        original
            .validate(0)
            .map_err(|_| WorkerConnectionError::InvalidRequest)?;
        let c = &original.source.correlation;
        let digest = |kind, value| {
            native_identity_fingerprint(kind, value)
                .map_err(|_| WorkerConnectionError::InvalidRequest)
        };
        if c.job != digest(NativeIdentity::Job, job)?
            || c.format_worker_epoch != digest(NativeIdentity::FormatWorkerEpoch, self.epoch.get())?
            || c.source != digest(NativeIdentity::RetainedSource, self.source.get())?
            || c.connection != self.connection_fingerprint
            || c.binding != self.binding_fingerprint
            || c.connection_revision != self.source_epoch
            || c.source_readiness != self.readiness
            || c.witness_fingerprint != self.witness
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        Ok(())
    }
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
}

/// Fixed inline readiness copied from the actual accepted Job's borrowed
/// authenticated snapshot, never an unmetered DTO clone or a qualification.
pub struct HostReaderReadiness {
    connection: Weak<ConnectionInner>,
    prepared: u64,
    job: NativeId,
    source: NativeId,
    epoch: NativeId,
    revision: NativeId,
    nonce: [u8; 32],
    source_readiness: [u8; 32],
    pregrant: [u8; 32],
    witness: [u8; 32],
    metadata_profile: [u8; 32],
    execution_profile: [u8; 32],
    requirements: [u64; 6],
}
impl HostReaderReadiness {
    pub(super) fn matches_snapshot(&self, other: &Self) -> bool {
        self.prepared == other.prepared
            && self.job == other.job
            && self.source == other.source
            && self.epoch == other.epoch
            && self.revision == other.revision
            && self.nonce == other.nonce
            && self.source_readiness == other.source_readiness
            && self.pregrant == other.pregrant
            && self.witness == other.witness
            && self.metadata_profile == other.metadata_profile
            && self.execution_profile == other.execution_profile
            && self.requirements == other.requirements
            && Weak::ptr_eq(&self.connection, &other.connection)
    }
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
    pub fn belongs_to_job(&self, job: &HostChannelJob) -> bool {
        self.prepared == job.prepared_sequence
            && self.job.get() == job.job_id
            && Weak::ptr_eq(&self.connection, &Arc::downgrade(&job.connection.inner))
    }
    pub fn job(&self) -> &str {
        self.job.get()
    }
    pub fn source_reference(&self) -> &str {
        self.source.get()
    }
    pub fn worker_epoch(&self) -> &str {
        self.epoch.get()
    }
    pub fn connection_revision(&self) -> &str {
        self.revision.get()
    }
    pub fn readiness_nonce(&self) -> &[u8; 32] {
        &self.nonce
    }
    pub fn source_readiness(&self) -> &[u8; 32] {
        &self.source_readiness
    }
    pub fn pregrant_nonce(&self) -> &[u8; 32] {
        &self.pregrant
    }
    pub fn witness_fingerprint(&self) -> &[u8; 32] {
        &self.witness
    }
    pub fn metadata_profile_digest(&self) -> &[u8; 32] {
        &self.metadata_profile
    }
    pub fn execution_profile_digest(&self) -> &[u8; 32] {
        &self.execution_profile
    }
    pub fn planning_bytes(&self) -> u64 {
        self.requirements[0]
    }
    pub fn working_bytes(&self) -> u64 {
        self.requirements[1]
    }
    pub fn quarantine_bytes(&self) -> u64 {
        self.requirements[2]
    }
    pub fn control_bytes(&self) -> u64 {
        self.requirements[3]
    }
    pub fn control_ipc_bytes(&self) -> u64 {
        self.requirements[4]
    }
    pub fn output_ipc_bytes(&self) -> u64 {
        self.requirements[5]
    }
    /// Pure equality against the caller's independently selected expectation;
    /// neither side of this comparison is Source, payment or qualification.
    pub fn matches_execution_requirements(
        &self,
        expected: &prisena_format_plugin_contract::reader_metadata_header::ExecutionRequirements,
    ) -> bool {
        self.execution_profile == expected.profile_digest
            && self.requirements
                == [
                    expected.planning_bytes,
                    expected.working_bytes,
                    expected.quarantine_bytes,
                    expected.control_bytes,
                    expected.control_ipc_bytes,
                    expected.output_ipc_bytes,
                ]
    }
}
fn readiness_requirements(
    requirements: &prisena_format_plugin_contract::grpc_wire::ReaderFormatRequirements,
) -> [u64; 6] {
    [
        requirements.planning_bytes,
        requirements.working_bytes,
        requirements.quarantine_bytes,
        requirements.control_bytes,
        requirements.control_ipc_bytes,
        requirements.output_ipc_bytes,
    ]
}
/// Borrowed native readiness wait on the existing watch channel. It owns no
/// Job handle and has no release-on-Drop action; cloning its existing receiver
/// creates no DTO, RPC, task, watcher allocation or alternate Job ownership.
pub struct NativeReaderReadinessWaiter {
    source: ReaderRetirementSource,
    job: NativeId,
    view: super::native_job_view::Receiver,
}
impl NativeReaderReadinessWaiter {
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
    pub fn wait_settled(&mut self, timeout: std::time::Duration) -> Result<bool> {
        let connection = self
            .source
            .connection
            .upgrade()
            .ok_or(WorkerConnectionError::WorkerLost)?;
        {
            let view = self.view.borrow();
            if let Some(error) = view.loss() {
                return Err(error);
            }
            if view.is_settled() {
                return Ok(true);
            }
        }
        match connection
            .runtime
            .block_on(async { tokio::time::timeout(timeout, self.view.changed()).await })
        {
            Ok(Ok(())) => {
                let view = self.view.borrow_and_update();
                if let Some(error) = view.loss() {
                    return Err(error);
                }
                Ok(view.is_settled())
            }
            Ok(Err(_)) => Err(WorkerConnectionError::WorkerLost),
            Err(_) => Ok(false),
        }
    }
    pub fn wait(&mut self, timeout: std::time::Duration) -> Result<HostReaderReadiness> {
        let until = std::time::Instant::now()
            .checked_add(timeout)
            .ok_or(WorkerConnectionError::InvalidRequest)?;
        loop {
            let connection = self
                .source
                .connection
                .upgrade()
                .ok_or(WorkerConnectionError::WorkerLost)?;
            if !connection.live.load(std::sync::atomic::Ordering::Acquire) {
                return Err(WorkerConnectionError::WorkerLost);
            }
            {
                let view = self.view.borrow();
                if let Some(error) = view.loss() {
                    return Err(error);
                }
                if view.reader_cannot_become_ready() {
                    return Err(WorkerConnectionError::FailedPrecondition);
                }
                if view.reader_readiness().is_some() {
                    return readiness_from_view(
                        self.job.get(),
                        self.source.prepared,
                        &self.source,
                        &view,
                    );
                }
            }
            let remaining = until
                .checked_duration_since(std::time::Instant::now())
                .ok_or(WorkerConnectionError::ControlTimeout)?;
            match connection
                .runtime
                .block_on(async { tokio::time::timeout(remaining, self.view.changed()).await })
            {
                Ok(Ok(())) => {}
                Ok(Err(_)) => return Err(WorkerConnectionError::WorkerLost),
                Err(_) => return Err(WorkerConnectionError::ControlTimeout),
            }
        }
    }
}
impl HostChannelJob {
    pub fn reader_readiness_waiter(
        &self,
        source: &ReaderRetirementSource,
    ) -> Result<NativeReaderReadinessWaiter> {
        if source.prepared != self.prepared_sequence
            || !Weak::ptr_eq(&source.connection, &Arc::downgrade(&self.connection.inner))
            || !self.connection.is_live()
        {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        Ok(NativeReaderReadinessWaiter {
            source: source.duplicate(),
            job: NativeId::new(&self.job_id)?,
            view: self.view.clone(),
        })
    }
    pub fn wait_reader_readiness(
        &self,
        source: &ReaderRetirementSource,
        timeout: std::time::Duration,
    ) -> Result<HostReaderReadiness> {
        self.reader_readiness_waiter(source)?.wait(timeout)
    }
    pub fn reader_readiness(&self, source: &ReaderRetirementSource) -> Result<HostReaderReadiness> {
        if source.prepared != self.prepared_sequence
            || !Weak::ptr_eq(&source.connection, &Arc::downgrade(&self.connection.inner))
            || !self.connection.is_live()
        {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        let view = self.view.borrow();
        if let Some(error) = view.loss() {
            return Err(error);
        }
        if view.reader_cannot_become_ready() {
            return Err(WorkerConnectionError::FailedPrecondition);
        }
        readiness_from_view(&self.job_id, self.prepared_sequence, source, &view)
    }
}
fn validate_reader_readiness(
    ready: &prisena_format_plugin_contract::grpc_wire::ReaderReadiness,
    job: &str,
    source: &ReaderRetirementSource,
) -> Result<()> {
    if ready.job.as_ref().and_then(|j| j.job_id.as_deref()) != Some(job)
        || ready.source_reference.as_deref() != Some(source.source.get())
        || ready.worker_epoch.as_deref() != Some(source.epoch.get())
        || ready.connection_revision.as_deref() != Some(source.revision.get())
        || ready.source_readiness.as_slice() != source.readiness
        || ready.witness_fingerprint.as_slice() != source.witness
        || ready.metadata_profile_digest.as_slice() != source.metadata_profile
    {
        return Err(WorkerConnectionError::ProtocolFailure);
    }
    let requirements = ready.requirements.as_ref().ok_or(FAILURE)?;
    for digest in [
        ready.readiness_nonce.as_slice(),
        requirements.execution_profile_digest.as_slice(),
    ] {
        if digest.len() != 32 || digest == [0; 32] {
            return Err(FAILURE);
        }
    }
    Ok(())
}

fn readiness_from_view(
    job: &str,
    prepared: u64,
    source: &ReaderRetirementSource,
    view: &super::job_channel::JobView,
) -> Result<HostReaderReadiness> {
    let ready = view
        .reader_readiness()
        .ok_or(WorkerConnectionError::FailedPrecondition)?;
    validate_reader_readiness(ready, job, source)?;
    let requirements = ready
        .requirements
        .as_ref()
        .ok_or(WorkerConnectionError::ProtocolFailure)?;
    let nonce = ready
        .readiness_nonce
        .as_slice()
        .try_into()
        .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
    let execution_profile = requirements
        .execution_profile_digest
        .as_slice()
        .try_into()
        .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
    Ok(HostReaderReadiness {
        connection: source.connection.clone(),
        prepared,
        job: NativeId::new(job)?,
        source: source.source,
        epoch: source.epoch,
        revision: source.revision,
        nonce,
        source_readiness: source.readiness,
        pregrant: source.pregrant,
        witness: source.witness,
        metadata_profile: source.metadata_profile,
        execution_profile,
        requirements: readiness_requirements(requirements),
    })
}

pub struct AuthenticatedOpenImportWorkRetired {
    source: NativeId,
    epoch: NativeId,
    job: NativeId,
    pregrant: [u8; 32],
    end: ImportEnd,
}
impl AuthenticatedOpenImportWorkRetired {
    pub fn source_reference(&self) -> &str {
        self.source.get()
    }
    pub fn worker_epoch(&self) -> &str {
        self.epoch.get()
    }
    pub fn job(&self) -> &str {
        self.job.get()
    }
    pub fn pregrant_nonce(&self) -> &[u8; 32] {
        &self.pregrant
    }
    pub fn end(&self) -> ImportEnd {
        self.end
    }
}
/// Minted only by the actual independently installed Open-import subscription.
/// The known Host permit/Prepared binding, full native peer/build/epoch and
/// original source/pregrant are checked before this opaque fact exists.
pub struct AuthenticatedOpenImportBootstrapValuesRetired {
    source: NativeId,
    epoch: NativeId,
    job: Option<NativeId>,
    pregrant: [u8; 32],
}
impl AuthenticatedOpenImportBootstrapValuesRetired {
    pub fn source_reference(&self) -> &str {
        self.source.get()
    }
    pub fn worker_epoch(&self) -> &str {
        self.epoch.get()
    }
    pub fn accepted_job(&self) -> Option<&str> {
        self.job.as_ref().map(NativeId::get)
    }
    pub fn pregrant_nonce(&self) -> &[u8; 32] {
        &self.pregrant
    }
}
pub struct AuthenticatedNoAcceptedJobRetired {
    source: NativeId,
    epoch: NativeId,
    pregrant: [u8; 32],
    role: Role,
}
impl AuthenticatedNoAcceptedJobRetired {
    pub fn source_reference(&self) -> &str {
        self.source.get()
    }
    pub fn worker_epoch(&self) -> &str {
        self.epoch.get()
    }
    pub fn pregrant_nonce(&self) -> &[u8; 32] {
        &self.pregrant
    }
    pub fn role(&self) -> Role {
        self.role
    }
}
/// Only the actual sole Format process waiter may populate this through its
/// native subscription. No wire decoder, PID/epoch string or Reader reap can.
pub struct AuthenticatedSubscriptionEpochReaped {
    role: Role,
    source: NativeId,
    epoch: NativeId,
    pregrant: [u8; 32],
    job: Option<NativeId>,
    partition: Option<FormatPartitionGrant>,
}
impl AuthenticatedSubscriptionEpochReaped {
    pub fn role(&self) -> Role {
        self.role
    }
    pub fn source_reference(&self) -> &str {
        self.source.get()
    }
    pub fn worker_epoch(&self) -> &str {
        self.epoch.get()
    }
    pub fn pregrant_nonce(&self) -> &[u8; 32] {
        &self.pregrant
    }
    pub fn accepted_job(&self) -> Option<&str> {
        self.job.as_ref().map(NativeId::get)
    }
    pub fn into_source_epoch(self: Box<Self>) -> Option<crate::ActualFormatWorkerEpochReaped> {
        let Self { role, epoch, .. } = *self;
        (role == Role::SourceRoot).then(|| {
            crate::source_retirement::ActualFormatWorkerEpochReaped::from_native_subscription(epoch)
        })
    }
    /// The same actual Format-process waiter fact, limited to the original
    /// Open-import subscription. Free this proof Box before ledger settlement.
    pub fn into_import_epoch(self: Box<Self>) -> Option<crate::ActualFormatWorkerEpochReaped> {
        let Self { role, epoch, .. } = *self;
        (role == Role::OpenImport).then(|| {
            crate::source_retirement::ActualFormatWorkerEpochReaped::from_native_subscription(epoch)
        })
    }
    pub fn into_format_epoch(
        self: Box<Self>,
    ) -> Option<crate::hdfs_reader_startup::AuthenticatedReaderFormatEpochReaped> {
        let Self {
            role, partition, ..
        } = *self;
        partition.filter(|_| role == Role::Format).map(|p| {
            crate::hdfs_reader_startup::AuthenticatedReaderFormatEpochReaped {
                correlation: p.source.correlation,
            }
        })
    }
}

pub enum RetirementFact {
    Source(crate::AuthenticatedSourceReleased),
    Values(AuthenticatedReaderAliasesReleased),
    Work(AuthenticatedReaderWorkRetired),
    ImportWork(AuthenticatedOpenImportWorkRetired),
    ImportBootstrapValues(AuthenticatedOpenImportBootstrapValuesRetired),
    NoAcceptedJob(AuthenticatedNoAcceptedJobRetired),
    EpochReaped(Box<AuthenticatedSubscriptionEpochReaped>),
}

/// Concrete Core implementations retain independent original debt, never a
/// strong execution owner. No amount/payer callback or reserve factory exists.
pub trait NativeRetirementSink: Any + Send {
    fn observed(&mut self, fact: RetirementFact) -> Result<()>;
    fn unresolved(&mut self);
    fn receiver_retired(self, proof: NativeReceiverRetired) -> Result<()>;
}
pub struct NativeReceiverRetired {
    role: Role,
    job: Option<NativeId>,
    epoch: NativeId,
    source: NativeId,
    pregrant: [u8; 32],
    partition: Option<FormatPartitionGrant>,
    never_attempted: bool,
    uninstalled: bool,
    never_supplied: bool,
}
impl NativeReceiverRetired {
    /// Local destruction of an owned Prepared before any FD/Submit attempt.
    /// This is neither a remote NoAcceptedJob receipt nor producer join.
    pub fn never_attempted(&self) -> bool {
        self.never_attempted
    }
    /// Only unused local Format registration/endpoint and observer retired.
    /// This is not a remote WORK/VALUES/join fact.
    pub fn never_supplied(&self) -> bool {
        self.never_supplied
    }
    pub fn uninstalled(&self) -> bool {
        self.uninstalled
    }
    pub fn role(&self) -> Role {
        self.role
    }
    pub fn accepted_job(&self) -> Option<&str> {
        self.job.as_ref().map(NativeId::get)
    }
    pub fn worker_epoch(&self) -> &str {
        self.epoch.get()
    }
    pub fn source_reference(&self) -> &str {
        self.source.get()
    }
    pub fn pregrant_nonce(&self) -> &[u8; 32] {
        &self.pregrant
    }
    pub fn format_correlation(
        &self,
    ) -> Option<&prisena_format_plugin_contract::hdfs_reader::Correlation> {
        self.partition.as_ref().map(|p| &p.source.correlation)
    }
    pub fn into_format_control(
        self,
    ) -> Option<crate::hdfs_reader_startup::ReaderSettlementControlRetired> {
        self.partition.map(
            |p| crate::hdfs_reader_startup::ReaderSettlementControlRetired {
                correlation: p.source.correlation,
            },
        )
    }
}

#[derive(Clone, Copy)]
enum Binding {
    Pending,
    Accepted(NativeId),
    Rejected,
}
pub(super) const EARLY_RETIREMENT_FRAMES: usize = 3;
type EarlyRetirementFrames = [[u8; RETIREMENT_FRAME_BYTES]; EARLY_RETIREMENT_FRAMES];
pub(super) struct Identity {
    source: ReaderRetirementSource,
    role: Role,
    role_nonce: [u8; 32],
    binding: Binding,
    prepared: u64,
    request: Option<u64>,
    partition: Option<FormatPartitionGrant>,
    next_ordinal: u8,
    facts: u8,
    control: bool,
    fault: bool,
    early: EarlyRetirementFrames,
    early_len: u8,
    physically_reaped: bool,
    never_attempted: bool,
    uninstalled: bool,
    never_supplied: bool,
}
impl Identity {
    fn check_snapshot_readiness(
        &self,
        ready: &prisena_format_plugin_contract::grpc_wire::ReaderReadiness,
    ) -> Result<()> {
        let Binding::Accepted(job) = &self.binding else {
            return Err(FAILURE);
        };
        if self.role != Role::OpenImport || self.fault || self.physically_reaped {
            return Err(FAILURE);
        }
        validate_reader_readiness(ready, job.get(), &self.source)
    }

    fn matches(&self, message: &Message<'_>) -> bool {
        self.role == message.role
            && self.role_nonce == message.role_nonce
            && self.source.source.get() == message.source_reference
            && self.source.epoch.get() == message.worker_epoch
            && self.source.pregrant == message.pregrant_nonce
    }
    fn fact(&mut self, frame: &[u8; RETIREMENT_FRAME_BYTES]) -> Result<Option<RetirementFact>> {
        let value = Message::decode(frame).map_err(|_| FAILURE)?;
        if !self.matches(&value) || self.fault || self.control {
            return Err(FAILURE);
        }
        if matches!(self.binding, Binding::Pending) {
            if usize::from(self.early_len) == self.early.len()
                || value.ordinal != self.next_ordinal + self.early_len
            {
                return Err(FAILURE);
            }
            self.early[usize::from(self.early_len)] = *frame;
            self.early_len += 1;
            return Ok(None);
        }
        match (self.binding, value.job) {
            (Binding::Accepted(actual), JobBinding::Accepted(job)) if actual.get() == job => {}
            (Binding::Rejected, JobBinding::NoAcceptedJob) => {}
            _ => return Err(FAILURE),
        }
        if value.ordinal != self.next_ordinal {
            return Err(FAILURE);
        }
        let fact = match value.kind {
            Kind::SourceReleased if self.facts == 0 => {
                if value.payload[..32] != self.source.readiness
                    || value.payload[32..] != self.source.release
                {
                    return Err(FAILURE);
                }
                self.facts = 1;
                Some(RetirementFact::Source(
                    crate::source_retirement::AuthenticatedSourceReleased::from_native_subscription(
                        self.source.source,
                        self.source.epoch,
                        self.source.readiness,
                        self.source.release,
                    ),
                ))
            }
            Kind::ImportWorkRetired if self.facts == 0 => {
                let Binding::Accepted(job) = self.binding else {
                    return Err(FAILURE);
                };
                self.facts = 1;
                Some(RetirementFact::ImportWork(
                    AuthenticatedOpenImportWorkRetired {
                        source: self.source.source,
                        epoch: self.source.epoch,
                        job,
                        pregrant: self.source.pregrant,
                        end: if value.payload == [1] {
                            ImportEnd::Joined
                        } else {
                            ImportEnd::NeverRegisteredDestroyed
                        },
                    },
                ))
            }
            Kind::NoAcceptedJobRetired
                if self.facts == 0 && matches!(self.binding, Binding::Rejected) =>
            {
                self.facts = 1;
                Some(RetirementFact::NoAcceptedJob(
                    AuthenticatedNoAcceptedJobRetired {
                        source: self.source.source,
                        epoch: self.source.epoch,
                        pregrant: self.source.pregrant,
                        role: self.role,
                    },
                ))
            }
            Kind::BootstrapValuesRetired if self.role == Role::OpenImport && self.facts == 1 => {
                self.facts |= 2;
                Some(RetirementFact::ImportBootstrapValues(
                    AuthenticatedOpenImportBootstrapValuesRetired {
                        source: self.source.source,
                        epoch: self.source.epoch,
                        job: match self.binding {
                            Binding::Accepted(job) => Some(job),
                            Binding::Rejected => None,
                            Binding::Pending => return Err(FAILURE),
                        },
                        pregrant: self.source.pregrant,
                    },
                ))
            }
            Kind::WorkRetired if self.facts & 1 == 0 => {
                let original = self.partition.as_ref().ok_or(FAILURE)?;
                let retired =
                    ReaderWorkRetired::decode(value.payload, original).map_err(|_| FAILURE)?;
                self.facts |= 1;
                Some(RetirementFact::Work(
                    AuthenticatedReaderWorkRetired::from_native_channel(retired),
                ))
            }
            Kind::ValuesReleased if self.facts & 2 == 0 => {
                let original = self.partition.as_ref().ok_or(FAILURE)?;
                let retired =
                    ReaderAliasesReleased::decode(value.payload, original).map_err(|_| FAILURE)?;
                self.facts |= 2;
                Some(RetirementFact::Values(
                    AuthenticatedReaderAliasesReleased::from_native_channel(retired),
                ))
            }
            Kind::ControlRetired
                if self.facts == if self.role == Role::SourceRoot { 1 } else { 3 } =>
            {
                self.control = true;
                None
            }
            _ => return Err(FAILURE),
        };
        self.next_ordinal = self.next_ordinal.checked_add(1).ok_or(FAILURE)?;
        Ok(fact)
    }
}

/// Every rejection returns the SAME concrete unused node. Dropping an error
/// cannot establish physical cleanup; consume node.discard_uninstalled() only
/// after the caller has retained its original independent debt.
pub struct NativeRetirementInstallRefused<S: NativeRetirementSink> {
    pub error: WorkerConnectionError,
    pub node: Box<RetirementNode<S>>,
}
impl<S: NativeRetirementSink> std::fmt::Debug for NativeRetirementInstallRefused<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeRetirementInstallRefused")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}
/// Every simultaneous node, keeper and retained-native backing is quoted and
/// prepaid by its role's original Core owner before Box allocation/installation.
pub struct RetirementNode<S: NativeRetirementSink> {
    identity: Identity,
    next: Option<Box<dyn ErasedNode>>,
    sink: Option<Box<S>>,
    pending: [Option<RetirementFact>; 2],
    preparation: Option<super::reader_preparation::Preparation>,
    native_observer: super::native_job_snapshot_observer::Slot,
    native_view: Option<super::native_job_view::Sender>,
}
impl<S: NativeRetirementSink> RetirementNode<S> {
    pub fn discard_uninstalled(mut self: Box<Self>) -> Result<()> {
        let identity = &mut self.identity;
        if identity.request.is_some()
            || identity.control
            || identity.fault
            || identity.facts != 0
            || identity.early_len != 0
            || self.next.is_some()
            || self.pending.iter().any(Option::is_some)
        {
            return Err(FAILURE);
        }
        identity.uninstalled = true;
        identity.control = true;
        self.finish()
    }
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
    pub fn keeper_layout() -> Layout {
        Layout::new::<S>()
    }
    /// Actual persistent early wire-frame storage, independent from value/control memory.
    pub const fn early_ipc_capacity_bytes() -> usize {
        std::mem::size_of::<EarlyRetirementFrames>()
    }
    /// Additional latent native-waiter proof backing, prepaid by the SAME
    /// original role before installation; never allocated from a wire amount.
    pub fn epoch_proof_layout() -> Layout {
        Layout::new::<AuthenticatedSubscriptionEpochReaped>()
    }
    pub fn retained_connection_layout() -> Result<Layout> {
        Layout::new::<[usize; 2]>()
            .extend(Layout::new::<ConnectionInner>())
            .map(|(l, _)| l.pad_to_align())
            .map_err(|_| WorkerConnectionError::CapacityExceeded)
    }
    pub fn for_prepared_source(prepared: &PreparedHostJob, sink: S) -> Result<Self> {
        Self::prepared(prepared, Role::SourceRoot, sink)
    }
    pub fn for_prepared_import(prepared: &PreparedHostJob, sink: S) -> Result<Self> {
        Self::prepared(prepared, Role::OpenImport, sink)
    }
    fn prepared(prepared: &PreparedHostJob, role: Role, sink: S) -> Result<Self> {
        let mut source = ReaderRetirementSource::from_prepared(prepared)?;
        if role == Role::SourceRoot {
            source.pregrant = source.initial_pregrant;
        }
        let role_nonce = if role == Role::SourceRoot {
            source.release
        } else {
            source.pregrant
        };
        let mut node = Self::new(
            source,
            role,
            role_nonce,
            Binding::Pending,
            prepared.sequence,
            None,
            sink,
        );
        if role == Role::OpenImport {
            node.preparation = prepared.native_preparation.clone();
        }
        Ok(node)
    }
    pub fn for_format_job(
        source: &ReaderRetirementSource,
        job: &HostChannelJob,
        original: FormatPartitionGrant,
        sink: S,
        prepay_receiver: impl FnOnce() -> Result<()>,
    ) -> Result<Self> {
        if source.prepared != job.prepared_sequence
            || !Weak::ptr_eq(&source.connection, &Arc::downgrade(&job.connection.inner))
            || !job.connection.is_live()
        {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        source.check_partition(&job.job_id, &original)?;
        let view = job.view.borrow();
        let readiness = view
            .reader_readiness()
            .ok_or(WorkerConnectionError::FailedPrecondition)?;
        if readiness.readiness_nonce.as_slice()
            != original.source.correlation.format_worker_readiness
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let job_id = NativeId::new(&job.job_id)?;
        drop(view);
        prepay_receiver()?;
        Ok(Self::new(
            source.duplicate(),
            Role::Format,
            original.partition_nonce,
            Binding::Accepted(job_id),
            job.prepared_sequence,
            Some(original),
            sink,
        ))
    }
    fn new(
        source: ReaderRetirementSource,
        role: Role,
        role_nonce: [u8; 32],
        binding: Binding,
        prepared: u64,
        partition: Option<FormatPartitionGrant>,
        sink: S,
    ) -> Self {
        Self {
            identity: Identity {
                source,
                role,
                role_nonce,
                binding,
                prepared,
                request: None,
                partition,
                next_ordinal: 1,
                facts: 0,
                control: false,
                fault: false,
                early: [[0; RETIREMENT_FRAME_BYTES]; EARLY_RETIREMENT_FRAMES],
                early_len: 0,
                physically_reaped: false,
                never_attempted: false,
                uninstalled: false,
                never_supplied: false,
            },
            next: None,
            preparation: None,
            native_observer: super::native_job_snapshot_observer::Slot::default(),
            native_view: None,
            sink: Some(Box::new(sink)),
            pending: [None, None],
        }
    }
    fn complete_reap(&mut self) -> Result<()> {
        self.identity.early = [[0; RETIREMENT_FRAME_BYTES]; 3];
        self.identity.early_len = 0;
        let complete = if self.identity.role == Role::SourceRoot {
            1
        } else {
            3
        };
        if self.identity.facts != complete || self.identity.fault || self.pending() {
            // A pending ordinary notification is superseded by the stronger
            // actual epoch fact, without requiring another pending slot.
            self.pending = [None, None];
            // This exact Box backing was included in the original role quote
            // before installation; the actual waiter is its sole constructor.
            let proof = AuthenticatedSubscriptionEpochReaped {
                role: self.identity.role,
                source: self.identity.source.source,
                epoch: self.identity.source.epoch,
                pregrant: self.identity.source.pregrant,
                job: match self.identity.binding {
                    Binding::Accepted(job) => Some(job),
                    _ => None,
                },
                partition: self.identity.partition,
            };
            self.queue_fact(Some(RetirementFact::EpochReaped(Box::new(proof))))?;
        }
        self.identity.control = true;
        Ok(())
    }
    fn queue_fact(&mut self, fact: Option<RetirementFact>) -> Result<()> {
        if let Some(fact) = fact {
            *self
                .pending
                .iter_mut()
                .find(|slot| slot.is_none())
                .ok_or(FAILURE)? = Some(fact);
        }
        Ok(())
    }
}
// Free the actual sink backing before the original settlement callback.
#[allow(clippy::boxed_local)]
#[inline(never)]
fn unbox_retirement_sink<S: NativeRetirementSink>(sink: Box<S>) -> S {
    *sink
}

impl<S: NativeRetirementSink> Drop for RetirementNode<S> {
    fn drop(&mut self) {
        if let Some(sink) = &mut self.sink {
            sink.unresolved();
        }
    }
}
pub(super) trait ErasedNode: Send {
    fn reader_identity(&self) -> Option<&Identity>;
    fn take_event_finalizer_work(
        &mut self,
    ) -> Result<Option<Box<dyn super::native_job_event::NativeJobEventFinalizerWork>>> {
        Ok(None)
    }
    fn prepare_native_publication(
        &self,
        _: &super::native_job_event::NativeJobEventQuote<'_>,
    ) -> Result<()> {
        Err(FAILURE)
    }
    fn native_view(&mut self) -> Option<&mut Option<super::native_job_view::Sender>> {
        None
    }
    fn native_observer(&mut self) -> Option<&mut super::native_job_snapshot_observer::Slot> {
        None
    }
    fn native_event_scope(&self) -> Option<&bytes::native_funding::ScopeRef> {
        None
    }
    fn reserve_native_event_source(
        &self,
        _: &super::native_job_event::NativeJobEventQuote<'_>,
    ) -> Result<bytes::native_funding::Charge> {
        Err(FAILURE)
    }
    fn native_event_record(&self) -> Option<&super::native_job_event::Record> {
        None
    }
    fn native_event_metadata_committed(&self) -> bool {
        false
    }
    fn native_event_metadata_matches(
        &self,
        _: &[u8; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES],
        _: u64,
    ) -> bool {
        false
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    fn financial_identity(&self) -> Option<super::NativeConnectionControlIdentity> {
        None
    }
    fn complete(&self) -> bool {
        self.reader_identity()
            .is_some_and(|id| id.control && !id.fault && !self.pending())
    }
    fn metadata_reply(
        &self,
        frame: &[u8; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES],
    ) -> Result<bool>;
    fn base_reply(
        &self,
        frame: &[u8; prisena_format_plugin_contract::connection_control_base::FRAME_BYTES],
    ) -> Result<bool>;
    fn next(&mut self) -> &mut Option<Box<dyn ErasedNode>>;
    fn next_ref(&self) -> Option<&dyn ErasedNode>;
    fn request(&mut self, request: u64) -> Result<()>;
    fn ack(&mut self, job: Option<&str>) -> Result<()>;
    fn reverse(&mut self, frame: &[u8; RETIREMENT_FRAME_BYTES]) -> Result<()>;
    fn pending(&self) -> bool;
    fn take_notification(&mut self) -> Option<Notification> {
        None
    }
    fn restore_notification(&mut self, _: Notification, _: Result<()>) -> Result<()> {
        Err(FAILURE)
    }
    fn finish(self: Box<Self>) -> Result<()>;
    fn event_controls_ready(&mut self) -> Result<bool> {
        Ok(true)
    }
    fn reaped(&mut self) -> Result<()>;
    fn never_attempted(&mut self) -> Result<()>;
    fn never_supplied(&mut self) -> Result<()>;
}
impl<S: NativeRetirementSink> ErasedNode for RetirementNode<S> {
    fn take_event_finalizer_work(
        &mut self,
    ) -> Result<Option<Box<dyn super::native_job_event::NativeJobEventFinalizerWork>>> {
        match self.preparation.as_mut() {
            Some(preparation) if self.identity.role == Role::OpenImport => {
                preparation.take_retired_event_work()
            }
            _ => Ok(None),
        }
    }
    fn prepare_native_publication(
        &self,
        quote: &super::native_job_event::NativeJobEventQuote<'_>,
    ) -> Result<()> {
        if self.identity.role != Role::OpenImport || self.native_view.is_some() {
            return Err(FAILURE);
        }
        self.preparation
            .as_ref()
            .ok_or(FAILURE)?
            .prepare_native_event_publication(quote)
    }
    fn native_view(&mut self) -> Option<&mut Option<super::native_job_view::Sender>> {
        if self.identity.role == Role::OpenImport {
            Some(&mut self.native_view)
        } else {
            None
        }
    }
    fn native_observer(&mut self) -> Option<&mut super::native_job_snapshot_observer::Slot> {
        if self.identity.role == Role::OpenImport
            && self
                .preparation
                .as_ref()
                .is_some_and(|preparation| preparation.has_event_scope())
        {
            Some(&mut self.native_observer)
        } else {
            None
        }
    }
    fn reader_identity(&self) -> Option<&Identity> {
        Some(&self.identity)
    }
    fn reserve_native_event_source(
        &self,
        quote: &super::native_job_event::NativeJobEventQuote<'_>,
    ) -> Result<bytes::native_funding::Charge> {
        if self.identity.role != Role::OpenImport {
            return Err(FAILURE);
        }
        self.preparation
            .as_ref()
            .ok_or(FAILURE)?
            .reserve_native_event_source(quote)
    }
    fn native_event_record(&self) -> Option<&super::native_job_event::Record> {
        if self.identity.role != Role::OpenImport {
            return None;
        }
        self.preparation.as_ref()?.native_event_record()
    }
    fn native_event_metadata_committed(&self) -> bool {
        self.identity.role == Role::OpenImport
            && self
                .preparation
                .as_ref()
                .is_some_and(|preparation| preparation.native_event_metadata_committed())
    }
    fn native_event_metadata_matches(
        &self,
        metadata: &[u8; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES],
        deadline: u64,
    ) -> bool {
        self.identity.role == Role::OpenImport
            && self.preparation.as_ref().is_some_and(|preparation| {
                preparation.native_event_metadata_matches(metadata, deadline)
            })
    }
    fn native_event_scope(&self) -> Option<&bytes::native_funding::ScopeRef> {
        if self.identity.role != Role::OpenImport {
            return None;
        }
        self.preparation.as_ref()?.native_event_scope()
    }
    fn event_controls_ready(&mut self) -> Result<bool> {
        if self.native_view.is_some() || self.native_observer.busy() {
            return Ok(false);
        }
        let Some(preparation) = self.preparation.as_mut() else {
            return Ok(true);
        };
        if !preparation.has_event_scope() {
            return Ok(true);
        }
        // Wire control cannot retire the persistent original event stage.
        if !self.identity.physically_reaped
            && !self.identity.never_attempted
            && !self.identity.uninstalled
        {
            return Ok(false);
        }
        match preparation.try_retire_event_scope() {
            Ok(ready) => Ok(ready),
            Err(error) => {
                self.identity.fault = true;
                Err(error)
            }
        }
    }
    fn metadata_reply(
        &self,
        frame: &[u8; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES],
    ) -> Result<bool> {
        match &self.preparation {
            Some(preparation) => preparation.observe(frame),
            None => Ok(false),
        }
    }
    fn base_reply(
        &self,
        frame: &[u8; prisena_format_plugin_contract::connection_control_base::FRAME_BYTES],
    ) -> Result<bool> {
        match &self.preparation {
            Some(preparation) => preparation.observe_base(frame),
            None => Ok(false),
        }
    }
    fn next(&mut self) -> &mut Option<Box<dyn ErasedNode>> {
        &mut self.next
    }
    fn next_ref(&self) -> Option<&dyn ErasedNode> {
        self.next.as_deref()
    }
    fn request(&mut self, request: u64) -> Result<()> {
        if self.identity.request.is_some() || !matches!(self.identity.binding, Binding::Pending) {
            return Err(WorkerConnectionError::Conflict);
        }
        self.identity.request = Some(request);
        Ok(())
    }
    fn ack(&mut self, job: Option<&str>) -> Result<()> {
        if !matches!(self.identity.binding, Binding::Pending) {
            return Err(FAILURE);
        }
        self.identity.binding = match job {
            Some(job) => Binding::Accepted(NativeId::new(job)?),
            None => Binding::Rejected,
        };
        let count = std::mem::take(&mut self.identity.early_len);
        for index in 0..usize::from(count) {
            let frame =
                std::mem::replace(&mut self.identity.early[index], [0; RETIREMENT_FRAME_BYTES]);
            let fact = self.identity.fact(&frame)?;
            self.queue_fact(fact)?;
        }
        Ok(())
    }
    fn reverse(&mut self, frame: &[u8; RETIREMENT_FRAME_BYTES]) -> Result<()> {
        let fact = self.identity.fact(frame)?;
        self.queue_fact(fact)
    }
    fn pending(&self) -> bool {
        self.sink.is_none() || self.pending.iter().any(Option::is_some)
    }
    fn take_notification(&mut self) -> Option<Notification> {
        self.sink.as_ref()?;
        let fact = self.pending.iter_mut().find_map(Option::take)?;
        let epoch = matches!(fact, RetirementFact::EpochReaped(_));
        Some(Notification {
            identity: std::ptr::from_ref(&self.identity).addr(),
            sink: Some(self.sink.take().expect("same available retirement sink")),
            fact: Some(fact),
            epoch,
            started_reaped: self.identity.physically_reaped,
        })
    }
    fn restore_notification(
        &mut self,
        mut notification: Notification,
        result: Result<()>,
    ) -> Result<()> {
        if self.sink.is_some() || notification.fact.is_some() {
            return Err(FAILURE);
        }
        let sink: Box<dyn Any + Send> = notification.sink.take().ok_or(FAILURE)?;
        self.sink = Some(sink.downcast().map_err(|sink| {
            std::mem::forget(sink);
            FAILURE
        })?);
        if result.is_err() {
            self.identity.fault = true;
        } else if notification.epoch && self.identity.physically_reaped {
            // The concrete ledger accepted the real physical alternative.
            // Accounting poison remains that ledger's independent fault.
            self.identity.fault = false;
        }
        if !notification.started_reaped && self.identity.physically_reaped {
            self.complete_reap()?;
        }
        Ok(())
    }
    fn never_attempted(&mut self) -> Result<()> {
        let id = &mut self.identity;
        if id.role == Role::Format
            || id.request.is_some()
            || !matches!(id.binding, Binding::Pending)
            || id.fault
            || id.control
            || id.early_len != 0
            || self.pending.iter().any(Option::is_some)
        {
            return Err(FAILURE);
        }
        id.never_attempted = true;
        id.control = true;
        Ok(())
    }
    fn never_supplied(&mut self) -> Result<()> {
        let id = &mut self.identity;
        if id.role != Role::Format
            || !matches!(id.binding, Binding::Accepted(_))
            || id.partition.is_none()
            || id.request.is_some()
            || id.fault
            || id.control
            || id.facts != 0
            || id.early_len != 0
            || self.pending()
        {
            return Err(FAILURE);
        }
        let id = &mut self.identity;
        id.never_supplied = true;
        id.control = true;
        Ok(())
    }
    fn reaped(&mut self) -> Result<()> {
        if self.identity.physically_reaped {
            return Ok(());
        }
        self.identity.physically_reaped = true;
        if self.sink.is_some() {
            self.complete_reap()?;
        }
        Ok(())
    }
    fn finish(mut self: Box<Self>) -> Result<()> {
        if !self.identity.control || self.identity.fault || self.pending() || self.next.is_some() {
            return Err(FAILURE);
        }
        let proof = NativeReceiverRetired {
            role: self.identity.role,
            job: match self.identity.binding {
                Binding::Accepted(job) => Some(job),
                _ => None,
            },
            epoch: self.identity.source.epoch,
            source: self.identity.source.source,
            pregrant: self.identity.source.pregrant,
            partition: self.identity.partition,
            never_attempted: self.identity.never_attempted,
            uninstalled: self.identity.uninstalled,
            never_supplied: self.identity.never_supplied,
        };
        let sink = self.sink.take().ok_or(FAILURE)?;
        drop(self); // actual Box/native Weak/frame storage before keeper callback
        let sink = unbox_retirement_sink(sink);
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            sink.receiver_retired(proof)
        }))
        .unwrap_or(Err(FAILURE))
    }
}
#[derive(Default)]
pub(super) struct Registry {
    head: Option<Box<dyn ErasedNode>>,
}
pub(super) struct Delivery {
    node: Box<dyn ErasedNode>,
}

/// Move only the prepaid sink and its one fact out of ChannelState. The
/// original node stays linked for its response record, Scope and controls.
pub(super) struct Notification {
    // The node's pending state retains this allocation through restoration.
    identity: usize,
    sink: Option<Box<dyn NativeRetirementSink>>,
    fact: Option<RetirementFact>,
    epoch: bool,
    started_reaped: bool,
}
impl Notification {
    pub(super) fn deliver(&mut self) -> Result<()> {
        let fact = self.fact.take().ok_or(FAILURE)?;
        let sink = self.sink.as_mut().ok_or(FAILURE)?;
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sink.observed(fact)))
            .unwrap_or(Err(FAILURE))
    }
}
impl Drop for Notification {
    fn drop(&mut self) {
        if let Some(sink) = &mut self.sink {
            sink.unresolved();
        }
    }
}

impl Delivery {
    #[inline(never)]
    pub(super) fn finish_with_work(
        mut self,
    ) -> Result<Option<Box<dyn super::native_job_event::NativeJobEventFinalizerWork>>> {
        let work = self.node.take_event_finalizer_work()?;
        if let Err(error) = self.node.finish() {
            if let Some(work) = work {
                work.poison_original();
                std::mem::forget(work);
            }
            return Err(error);
        }
        Ok(work)
    }
    pub(super) fn finish(self) -> Result<()> {
        let work = self.finish_with_work()?; // carrier/helper/actual node have ended
        if let Some(work) = work {
            work.destroy();
        }
        Ok(())
    }
}
impl Registry {
    pub(super) fn take_complete_for_prepared(&mut self, prepared: u64) -> Result<Option<Delivery>> {
        let mut cursor = &mut self.head;
        while cursor.is_some() {
            let selected = cursor
                .as_ref()
                .and_then(|node| node.reader_identity())
                .is_some_and(|id| id.prepared == prepared);
            if selected && cursor.as_ref().is_some_and(|node| node.complete()) {
                let ready = cursor
                    .as_mut()
                    .expect("same original node")
                    .event_controls_ready()?;
                if ready {
                    let mut node = cursor.take().expect("same original node");
                    *cursor = node.next().take();
                    return Ok(Some(Delivery { node }));
                }
            }
            cursor = cursor.as_mut().expect("same traversed node").next();
        }
        Ok(None)
    }
    pub(super) fn prepare_native_publication(
        &self,
        prepared: u64,
        job: &str,
    ) -> Result<bytes::native_funding::ScopeRef> {
        let mut found = None;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if let Some(id) = node.reader_identity()
                && id.role == Role::OpenImport
                && id.prepared == prepared
                && !id.fault
                && !id.physically_reaped
            {
                if found.is_some() {
                    return Err(FAILURE);
                }
                found = Some(node);
            }
            cursor = node.next_ref();
        }
        let node = found.ok_or(FAILURE)?;
        node.prepare_native_publication(
            &super::native_job_event::NativeJobEventQuote::publication(job),
        )?;
        Ok(node.native_event_scope().ok_or(FAILURE)?.clone())
    }
    pub(super) fn install_native_view(
        &mut self,
        prepared: u64,
        sender: super::native_job_view::Sender,
    ) -> std::result::Result<(), (WorkerConnectionError, super::native_job_view::Sender)> {
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if node
                .reader_identity()
                .is_some_and(|id| id.role == Role::OpenImport && id.prepared == prepared)
            {
                let Some(slot) = node.native_view() else {
                    return Err((FAILURE, sender));
                };
                if slot.is_some() {
                    return Err((FAILURE, sender));
                }
                *slot = Some(sender);
                return Ok(());
            }
            cursor = node.next();
        }
        Err((FAILURE, sender))
    }
    pub(super) fn publish_native_view(
        &mut self,
        prepared: u64,
        view: super::job_channel::JobView,
    ) -> Result<super::job_channel::JobView> {
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if let Some(identity) = node
                .reader_identity()
                .filter(|id| id.role == Role::OpenImport && id.prepared == prepared)
            {
                if let Some(ready) = view.reader_readiness() {
                    identity.check_snapshot_readiness(ready)?;
                }
                return Ok(node
                    .native_view()
                    .and_then(|view| view.as_ref())
                    .ok_or(FAILURE)?
                    .send_replace(view));
            }
            cursor = node.next();
        }
        Err(FAILURE)
    }
    pub(super) fn take_native_view_for_reap(&mut self) -> Option<super::native_job_view::Sender> {
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if node
                .reader_identity()
                .is_some_and(|id| id.role == Role::OpenImport && id.physically_reaped)
                && let Some(sender) = node.native_view().and_then(Option::take)
            {
                return Some(sender);
            }
            cursor = node.next();
        }
        None
    }
    pub(super) fn fail_native_views(&mut self, error: WorkerConnectionError) {
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if let Some(sender) = node.native_view().and_then(|view| view.as_ref()) {
                sender.send_loss(error);
            }
            cursor = node.next();
        }
    }
    pub(super) fn install_native_observer(
        &mut self,
        job: &HostChannelJob,
        owner: Box<dyn super::native_job_snapshot_observer::NativeJobSnapshotObserver>,
    ) -> std::result::Result<
        (),
        super::native_job_snapshot_observer::NativeJobSnapshotObserverInstallRefused,
    > {
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if node.reader_identity().is_some_and(|id| {
                id.role == Role::OpenImport
                    && id.prepared == job.prepared_sequence
                    && matches!(id.binding,Binding::Accepted(actual) if actual.get()==job.job_id)
                    && Weak::ptr_eq(
                        &id.source.connection,
                        &Arc::downgrade(&job.connection.inner),
                    )
                    && !id.fault
                    && !id.physically_reaped
            }) {
                let Some(slot) = node.native_observer() else {
                    return Err(super::native_job_snapshot_observer::NativeJobSnapshotObserverInstallRefused{error:FAILURE,observer:owner});
                };
                return slot.install(owner, &job.view);
            }
            cursor = node.next();
        }
        Err(
            super::native_job_snapshot_observer::NativeJobSnapshotObserverInstallRefused {
                error: WorkerConnectionError::NotFound,
                observer: owner,
            },
        )
    }
    pub(super) fn take_native_observer(
        &mut self,
        prepared: u64,
    ) -> Option<super::native_job_snapshot_observer::Delivery> {
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if node.reader_identity().is_some_and(|id| {
                id.role == Role::OpenImport
                    && id.prepared == prepared
                    && !id.fault
                    && !id.physically_reaped
            }) {
                return node.native_observer()?.take(prepared);
            }
            cursor = node.next();
        }
        None
    }
    pub(super) fn restore_native_observer(
        &mut self,
        delivery: super::native_job_snapshot_observer::Delivery,
    ) -> Result<Option<super::native_job_snapshot_observer::Delivery>> {
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if node
                .reader_identity()
                .is_some_and(|id| id.role == Role::OpenImport && id.prepared == delivery.prepared)
            {
                let Some(slot) = node.native_observer() else {
                    delivery.poison();
                    std::mem::forget(delivery);
                    return Err(FAILURE);
                };
                return slot.restore(delivery);
            }
            cursor = node.next();
        }
        delivery.poison();
        std::mem::forget(delivery);
        Err(FAILURE)
    }
    pub(super) fn detach_native_observer(
        &mut self,
        prepared: u64,
    ) -> Result<(
        super::native_job_snapshot_observer::NativeJobSnapshotObserverDetach,
        Option<super::native_job_snapshot_observer::Delivery>,
    )> {
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if node
                .reader_identity()
                .is_some_and(|id| id.role == Role::OpenImport && id.prepared == prepared)
            {
                return Ok(node.native_observer().ok_or(FAILURE)?.detach(prepared));
            }
            cursor = node.next();
        }
        Err(WorkerConnectionError::NotFound)
    }
    pub(super) fn take_native_observer_for_shutdown(
        &mut self,
    ) -> Option<super::native_job_snapshot_observer::Delivery> {
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            let prepared = node
                .reader_identity()
                .filter(|id| id.role == Role::OpenImport)
                .map(|id| id.prepared);
            if let Some(prepared) = prepared
                && let Some(slot) = node.native_observer()
            {
                let (_, delivery) = slot.detach(prepared);
                if delivery.is_some() {
                    return delivery;
                }
            }
            cursor = node.next();
        }
        None
    }
    pub(super) fn reserve_event_source(
        &self,
        prepared: u64,
        quote: &super::native_job_event::NativeJobEventQuote<'_>,
    ) -> Result<bytes::native_funding::Charge> {
        let mut found = None;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if let Some(id) = node.reader_identity()
                && id.role == Role::OpenImport
                && id.prepared == prepared
            {
                if found.is_some() || id.fault || id.physically_reaped {
                    return Err(FAILURE);
                }
                found = Some(node);
            }
            cursor = node.next_ref();
        }
        found.ok_or(FAILURE)?.reserve_native_event_source(quote)
    }
    fn raw_event_node(
        &self,
        raw: &prisena_format_plugin_contract::native_job_event_prelude::RawPrefix<'_>,
    ) -> Result<&dyn ErasedNode> {
        use prisena_format_plugin_contract::native_job_event_prelude::Kind;
        let mut found = None;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if let Some(id) = node.reader_identity()
                && id.role == Role::OpenImport
                && match raw.kind {
                    Kind::Ack => {
                        id.request == Some(raw.request)
                            || matches!(id.binding,Binding::Accepted(job) if Some(job.get())==raw.job)
                    }
                    Kind::Snapshot => {
                        matches!(id.binding,Binding::Accepted(job) if Some(job.get())==raw.job)
                            || matches!(id.binding, Binding::Pending)
                                && node.native_event_record().is_some_and(|record| {
                                    record.canonical_ack_job(raw.job)
                                        && record.expected_sequence().ok()
                                            == Some(raw.event_sequence)
                                })
                    }
                }
            {
                if found.is_some()
                    || id.fault
                    || id.physically_reaped
                    || !node.native_event_metadata_committed()
                {
                    return Err(FAILURE);
                }
                if let Binding::Accepted(job) = id.binding
                    && raw.job != Some(job.get())
                {
                    return Err(FAILURE);
                }
                found = Some(node);
            }
            cursor = node.next_ref();
        }
        found.ok_or(FAILURE)
    }
    pub(super) fn prepare_event(
        &self,
        actual_stream: u32,
        raw: &prisena_format_plugin_contract::native_job_event_prelude::RawPrefix<'_>,
        initial_prepared: Option<u64>,
    ) -> Result<Option<bytes::native_funding::ScopeRef>> {
        let node = self.raw_event_node(raw)?;
        if initial_prepared.is_some_and(|prepared| {
            node.reader_identity()
                .is_none_or(|id| id.prepared != prepared)
        }) {
            return Err(FAILURE);
        }
        let record = node.native_event_record().ok_or(FAILURE)?;
        let scope = node.native_event_scope().ok_or(FAILURE)?;
        if !record.matches_raw(raw) {
            // Only this already-canonical original's exactly NEXT datagram
            // may wait for its actual sole observer. Foreign/replay never waits.
            return if raw.event_sequence == record.expected_sequence()? {
                Ok(None)
            } else {
                Err(FAILURE)
            };
        }
        record.prepare(actual_stream)?;
        Ok(Some(scope.clone()))
    }
    pub(super) fn check_event_source(
        &self,
        actual_stream: u32,
        raw: &prisena_format_plugin_contract::native_job_event_prelude::RawPrefix<'_>,
        expected: &bytes::native_funding::ScopeRef,
    ) -> Result<()> {
        let node = self.raw_event_node(raw)?;
        let record = node.native_event_record().ok_or(FAILURE)?;
        if !record.matches_raw(raw)
            || !record.source_is_current(actual_stream)
            || !node
                .native_event_scope()
                .is_some_and(|scope| scope.is_same_scope(expected))
        {
            return Err(FAILURE);
        }
        // Delivery of this already committed/paid event is fenced by SAME
        // record/job/request/seq and scope, independently of new Source activity.
        Ok(())
    }
    pub(super) fn claim_event(
        &mut self,
        actual_stream: u32,
        raw: &prisena_format_plugin_contract::native_job_event_prelude::RawPrefix<'_>,
    ) -> Result<(u64, bytes::native_funding::ScopeRef, [u8; 32])> {
        let mut found = None;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if let Some(record) = node.native_event_record()
                && record.matches_raw(raw)
            {
                let id = node.reader_identity().ok_or(FAILURE)?;
                if found.is_some() || id.fault || id.physically_reaped {
                    return Err(FAILURE);
                }
                found = Some((id.prepared, node, record));
            }
            cursor = node.next_ref();
        }
        let (prepared, node, record) = found.ok_or(FAILURE)?;
        let scope = node.native_event_scope().ok_or(FAILURE)?.clone();
        let hash = record.claim(actual_stream)?;
        Ok((prepared, scope, hash))
    }
    pub(super) fn complete_event(&mut self, prepared: u64) -> Result<()> {
        let mut found = None;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if node
                .reader_identity()
                .is_some_and(|id| id.role == Role::OpenImport && id.prepared == prepared)
            {
                if found.is_some() {
                    return Err(FAILURE);
                }
                found = Some(node.native_event_record().ok_or(FAILURE)?);
            }
            cursor = node.next_ref();
        }
        found.ok_or(FAILURE)?.completed()
    }
    fn canonical_event_node(
        &self,
        prelude: &prisena_format_plugin_contract::native_job_event_prelude::Prelude<'_>,
        context: &prisena_format_plugin_contract::grpc_wire::CallContext,
    ) -> Result<&dyn ErasedNode> {
        use prisena_format_plugin_contract::native_job_event_prelude::Kind as EventKind;
        if prelude.connection_epoch != context.connection_epoch
            || context.worker_epoch.as_deref() != Some(prelude.worker_epoch)
        {
            return Err(FAILURE);
        }
        let mut found = None;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if let Some(id) = node.reader_identity()
                && id.role == Role::OpenImport
                && id.source.source.get() == prelude.source_reference
                && id.source.epoch.get() == prelude.worker_epoch
                && id.source.source_epoch == prelude.source_correlation_epoch
                && node
                    .native_event_metadata_matches(prelude.metadata, prelude.absolute_deadline_ns)
            {
                if found.is_some() || id.fault || id.physically_reaped {
                    return Err(FAILURE);
                }
                match (id.binding, prelude.kind) {
                    (Binding::Pending, EventKind::Ack) if id.request == Some(prelude.request) => {}
                    (Binding::Pending, EventKind::Snapshot)
                        if node.native_event_record().is_some_and(|record| {
                            record.canonical_ack_job(prelude.job)
                                && record.expected_sequence().ok() == Some(prelude.event_sequence)
                        }) =>
                    {
                        // Peek-only known busy correlation. The actual ACK DTO
                        // has not bound this Job; its occupied record cannot be
                        // consumed/replaced and no new source Scope is issued.
                    }
                    (Binding::Accepted(actual), _) if prelude.job == Some(actual.get()) => {}
                    _ => return Err(FAILURE),
                }
                found = Some(node);
            }
            cursor = node.next_ref();
        }
        found.ok_or(FAILURE)
    }
    /// Peek eligibility is checked before consume using the same receive scratch.
    /// Only a canonical next event at a known busy record exerts backpressure.
    pub(super) fn event_can_receive(
        &self,
        frame: &[u8; prisena_format_plugin_contract::native_job_event_prelude::FRAME_BYTES],
        context: &prisena_format_plugin_contract::grpc_wire::CallContext,
    ) -> Result<bool> {
        let prelude =
            prisena_format_plugin_contract::native_job_event_prelude::Prelude::decode(frame)
                .map_err(|_| FAILURE)?;
        let node = self.canonical_event_node(&prelude, context)?;
        let record = node.native_event_record().ok_or(FAILURE)?;
        if prelude.event_sequence != record.expected_sequence()? {
            return Err(FAILURE);
        }
        Ok(!record.is_busy())
    }
    pub(super) fn install_event(
        &mut self,
        frame: &[u8; prisena_format_plugin_contract::native_job_event_prelude::FRAME_BYTES],
        context: &prisena_format_plugin_contract::grpc_wire::CallContext,
    ) -> Result<()> {
        let prelude =
            prisena_format_plugin_contract::native_job_event_prelude::Prelude::decode(frame)
                .map_err(|_| FAILURE)?;
        let node = self.canonical_event_node(&prelude, context)?;
        node.native_event_record()
            .ok_or(FAILURE)?
            .install(frame, prelude.event_sequence)
    }
    pub(super) fn has_native_request(&self, request: u64) -> bool {
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if node
                .reader_identity()
                .is_some_and(|id| id.role == Role::OpenImport && id.request == Some(request))
            {
                return true;
            }
            cursor = node.next_ref();
        }
        false
    }
    pub(super) fn request_event_binding(
        &self,
        prepared: Option<u64>,
        job: Option<&str>,
    ) -> Result<Option<(u64, bytes::native_funding::ScopeRef)>> {
        let mut found = None;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            if let Some(id) = node.reader_identity()
                && id.role == Role::OpenImport
                && (prepared.is_some_and(|prepared| prepared == id.prepared)
                    || job.is_some_and(|job| matches!(id.binding, Binding::Accepted(actual) if actual.get() == job))) {
                if found.is_some() || id.fault || id.physically_reaped { return Err(FAILURE); }
                found=Some((id.prepared,node.native_event_scope().ok_or(WorkerConnectionError::FailedPrecondition)?.clone()));
            }
            cursor = node.next_ref();
        }
        Ok(found)
    }
    pub(super) fn request_event_scope(
        &self,
        prepared: Option<u64>,
        job: Option<&str>,
    ) -> Result<Option<bytes::native_funding::ScopeRef>> {
        Ok(self
            .request_event_binding(prepared, job)?
            .map(|(_, scope)| scope))
    }
    pub(super) fn base_reply(
        &self,
        frame: &[u8; prisena_format_plugin_contract::connection_control_base::FRAME_BYTES],
    ) -> Result<()> {
        let mut found = false;
        let mut next = self.head.as_deref();
        while let Some(node) = next {
            if node.base_reply(frame)? {
                if found {
                    return Err(FAILURE);
                }
                found = true;
            }
            next = node.next_ref();
        }
        if found { Ok(()) } else { Err(FAILURE) }
    }
    pub(super) fn metadata_reply(
        &self,
        frame: &[u8; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES],
    ) -> Result<()> {
        let mut found = false;
        let mut next = self.head.as_deref();
        while let Some(node) = next {
            if node.metadata_reply(frame)? {
                if found {
                    return Err(FAILURE);
                }
                found = true;
            }
            next = node.next_ref();
        }
        if found { Ok(()) } else { Err(FAILURE) }
    }
    pub(super) fn take_never_supplied(
        &mut self,
        job: &HostChannelJob,
        original: &FormatPartitionGrant,
    ) -> Result<Delivery> {
        let mut cursor = &mut self.head;
        loop {
            let matches = cursor.as_ref().is_some_and(|node| {
                let Some(id) = node.reader_identity() else {
                    return false;
                };
                id.role == Role::Format
                    && id.prepared == job.prepared_sequence
                    && matches!(id.binding, Binding::Accepted(actual) if actual.get() == job.job_id)
                    && Weak::ptr_eq(
                        &id.source.connection,
                        &Arc::downgrade(&job.connection.inner),
                    )
                    && id.partition.as_ref() == Some(original)
            });
            if matches {
                let id = cursor
                    .as_ref()
                    .ok_or(FAILURE)?
                    .reader_identity()
                    .ok_or(FAILURE)?;
                if id.request.is_some()
                    || id.fault
                    || id.control
                    || id.facts != 0
                    || id.early_len != 0
                    || cursor.as_ref().ok_or(FAILURE)?.pending()
                {
                    return Err(FAILURE);
                }
                let mut node = cursor.take().ok_or(FAILURE)?;
                *cursor = node.next().take();
                node.never_supplied()?;
                return Ok(Delivery { node });
            }
            match cursor {
                Some(node) => cursor = node.next(),
                None => return Err(FAILURE),
            }
        }
    }
    pub(super) fn check_never_attempted(&self, prepared: u64) -> Result<()> {
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            let Some(id) = node.reader_identity() else {
                cursor = node.next_ref();
                continue;
            };
            if id.prepared == prepared
                && (id.role == Role::Format
                    || id.request.is_some()
                    || !matches!(id.binding, Binding::Pending)
                    || id.fault
                    || id.control
                    || id.early_len != 0
                    || node.pending())
            {
                return Err(FAILURE);
            }
            cursor = node.next_ref();
        }
        Ok(())
    }
    pub(super) fn take_never_attempted(&mut self, prepared: u64) -> Result<Option<Delivery>> {
        let mut cursor = &mut self.head;
        loop {
            if cursor.as_ref().is_some_and(|node| {
                node.reader_identity()
                    .is_some_and(|id| id.prepared == prepared)
            }) {
                let mut node = cursor.take().ok_or(FAILURE)?;
                *cursor = node.next().take();
                node.never_attempted()?;
                return Ok(Some(Delivery { node }));
            }
            match cursor {
                Some(node) => cursor = node.next(),
                None => return Ok(None),
            }
        }
    }
    pub(super) fn install<S: NativeRetirementSink>(
        &mut self,
        mut node: Box<RetirementNode<S>>,
        prepared: &PreparedHostJob,
    ) -> std::result::Result<(), NativeRetirementInstallRefused<S>> {
        let preflight = (|| {
            if prepared
                .attempted
                .load(std::sync::atomic::Ordering::Acquire)
                || node.identity.role == Role::Format
                || node.identity.prepared != prepared.sequence
                || !Weak::ptr_eq(&node.identity.source.connection, &prepared.connection)
            {
                return Err(WorkerConnectionError::InvalidRequest);
            }
            self.unique(&node.identity)
        })();
        if let Err(error) = preflight {
            return Err(NativeRetirementInstallRefused { error, node });
        }
        node.next = self.head.take();
        self.head = Some(node);
        Ok(())
    }
    pub(super) fn install_format<S: NativeRetirementSink>(
        &mut self,
        mut node: Box<RetirementNode<S>>,
        job: &HostChannelJob,
    ) -> std::result::Result<super::NativeFormatRegistration, NativeRetirementInstallRefused<S>>
    {
        let preflight = (|| {
            if node.identity.role != Role::Format
                || !matches!(node.identity.binding, Binding::Accepted(id) if id.get() == job.job_id)
                || !Weak::ptr_eq(
                    &node.identity.source.connection,
                    &Arc::downgrade(&job.connection.inner),
                )
            {
                return Err(WorkerConnectionError::InvalidRequest);
            }
            self.unique(&node.identity)?;
            super::NativeFormatRegistration::installed(
                job,
                node.identity.partition.ok_or(FAILURE)?,
                &node.identity.source,
            )
        })();
        let registration = match preflight {
            Ok(registration) => registration,
            Err(error) => return Err(NativeRetirementInstallRefused { error, node }),
        };
        node.next = self.head.take();
        self.head = Some(node);
        Ok(registration)
    }
    fn unique(&self, identity: &Identity) -> Result<()> {
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            let Some(other) = node.reader_identity() else {
                cursor = node.next_ref();
                continue;
            };
            if other.role == identity.role
                && ((identity.role == Role::Format && other.prepared == identity.prepared)
                    || (other.role_nonce == identity.role_nonce
                        && other.source.source == identity.source.source))
            {
                return Err(WorkerConnectionError::Conflict);
            }
            cursor = node.next_ref();
        }
        Ok(())
    }
    pub(super) fn require(&self, prepared: u64) -> Result<()> {
        let mut roles = 0;
        let mut cursor = self.head.as_deref();
        while let Some(node) = cursor {
            let Some(id) = node.reader_identity() else {
                cursor = node.next_ref();
                continue;
            };
            if id.prepared == prepared
                && id.request.is_none()
                && matches!(id.binding, Binding::Pending)
                && !id.fault
            {
                roles |= match id.role {
                    Role::SourceRoot => 1,
                    Role::OpenImport => 2,
                    Role::Format => 0,
                };
            }
            cursor = node.next_ref();
        }
        if roles == 3 {
            Ok(())
        } else {
            Err(WorkerConnectionError::FailedPrecondition)
        }
    }
    pub(super) fn request(&mut self, prepared: u64, request: u64) -> Result<()> {
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if node
                .reader_identity()
                .is_some_and(|id| id.prepared == prepared && id.role != Role::Format)
            {
                node.request(request)?;
            }
            cursor = node.next();
        }
        Ok(())
    }
    pub(super) fn ack(&mut self, request: u64, job: Option<&str>) -> Result<()> {
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if node
                .reader_identity()
                .is_some_and(|id| id.request == Some(request))
            {
                node.ack(job)?;
            }
            cursor = node.next();
        }
        Ok(())
    }
    pub(super) fn reverse(&mut self, frame: &[u8; RETIREMENT_FRAME_BYTES]) -> Result<()> {
        let message = Message::decode(frame).map_err(|_| FAILURE)?;
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if node
                .reader_identity()
                .is_some_and(|id| id.matches(&message))
            {
                return node.reverse(frame);
            }
            cursor = node.next();
        }
        Err(FAILURE)
    }
    // With all facts on the native reverse lane, even the first fact can
    // arrive without another gRPC event. One existing-driver timer is active
    // only while independently prepaid subscriptions are actually pending.
    pub(super) fn reaped(&mut self, actual: &super::WorkerConnection) -> Result<()> {
        let native = Arc::downgrade(&actual.inner);
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if let Some(id) = node.reader_identity() {
                if !Weak::ptr_eq(&id.source.connection, &native) {
                    return Err(FAILURE);
                }
            } else {
                #[cfg(feature = "hdfs-reader-test-barriers")]
                {
                    if !actual.inner.native_host_base.identity_is_bound() {
                        return Err(FAILURE);
                    }
                    let identity = actual.inner.native_host_base.bind_connection_identity()?;
                    if node.financial_identity() != Some(identity) {
                        return Err(FAILURE);
                    }
                }
                #[cfg(not(feature = "hdfs-reader-test-barriers"))]
                return Err(FAILURE);
            }
            node.reaped()?;
            cursor = node.next();
        }
        Ok(())
    }
    pub(super) fn control_wait(&self) -> bool {
        self.head.is_some()
    }
    pub(super) fn take_notification(&mut self) -> Option<Notification> {
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if let Some(notification) = node.take_notification() {
                return Some(notification);
            }
            cursor = node.next();
        }
        None
    }
    pub(super) fn restore_notification(
        &mut self,
        notification: Notification,
        result: Result<()>,
    ) -> Result<()> {
        let mut cursor = &mut self.head;
        while let Some(node) = cursor {
            if node
                .reader_identity()
                .is_some_and(|id| std::ptr::from_ref(id).addr() == notification.identity)
            {
                return node.restore_notification(notification, result);
            }
            cursor = node.next();
        }
        Err(FAILURE)
    }
    pub(super) fn take_complete(&mut self) -> Result<Option<Delivery>> {
        let mut cursor = &mut self.head;
        loop {
            let Some(node) = cursor.as_deref_mut() else {
                return Ok(None);
            };
            if node.complete() && node.event_controls_ready()? {
                let mut node = cursor.take().ok_or(FAILURE)?;
                *cursor = node.next().take();
                return Ok(Some(Delivery { node }));
            }
            cursor = cursor.as_mut().ok_or(FAILURE)?.next();
        }
    }
}

#[cfg(feature = "hdfs-reader-test-barriers")]
impl Registry {
    pub(super) fn install_financial(
        &mut self,
        mut node: Box<super::known_structural_preparation::FinancialPreparationNode>,
    ) -> std::result::Result<
        (),
        (
            WorkerConnectionError,
            Box<super::known_structural_preparation::FinancialPreparationNode>,
        ),
    > {
        let mut next = self.head.as_deref();
        let mut count = 0usize;
        while let Some(existing) = next {
            count += 1;
            if existing.financial_identity().is_some()
                || count >= prisena_format_plugin_contract::grpc::MAX_PENDING_DESCRIPTORS
            {
                return Err((WorkerConnectionError::Conflict, node));
            }
            next = existing.next_ref();
        }
        node.set_next(self.head.take());
        self.head = Some(node);
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use prisena_format_plugin_contract::{hdfs_reader::Correlation, reader_range::FrozenSource};
    use std::alloc::{GlobalAlloc, System};
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    static WATCH: AtomicUsize = AtomicUsize::new(0);
    static FREED: AtomicBool = AtomicBool::new(false);
    static SERIAL: Mutex<()> = Mutex::new(());
    static WATCH_SECOND: AtomicUsize = AtomicUsize::new(0);
    static FREED_SECOND: AtomicBool = AtomicBool::new(false);
    pub(crate) fn watch_two(first: usize, second: usize) -> std::sync::MutexGuard<'static, ()> {
        let guard = SERIAL.lock().unwrap();
        FREED.store(false, Ordering::Release);
        FREED_SECOND.store(false, Ordering::Release);
        WATCH.store(first, Ordering::Release);
        WATCH_SECOND.store(second, Ordering::Release);
        guard
    }
    pub(crate) fn both_freed() -> bool {
        FREED.load(Ordering::Acquire) && FREED_SECOND.load(Ordering::Acquire)
    }
    pub(crate) fn clear_two() {
        WATCH.store(0, Ordering::Release);
        WATCH_SECOND.store(0, Ordering::Release);
    }

    struct ObservedAllocator;
    unsafe impl GlobalAlloc for ObservedAllocator {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            super::super::host_native_base::tests::observe_allocation(l);
            super::super::native_job_request::observe_native_preconstructor_allocation();
            unsafe { System.alloc(l) }
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            super::super::host_native_base::tests::observe_allocation(l);
            super::super::native_job_request::observe_native_preconstructor_allocation();
            unsafe { System.alloc_zeroed(l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            super::super::native_job_request::observe_native_preconstructor_allocation();
            unsafe { System.realloc(p, l, n) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            unsafe {
                System.dealloc(p, l);
            }
            super::super::host_native_base::tests::observe_deallocation(p as usize);
            if WATCH.load(Ordering::Acquire) == p as usize {
                FREED.store(true, Ordering::Release);
            }
            if WATCH_SECOND.load(Ordering::Acquire) == p as usize {
                FREED_SECOND.store(true, Ordering::Release);
            }
        }
    }
    #[global_allocator]
    static ALLOCATOR: ObservedAllocator = ObservedAllocator;
    #[derive(Default)]
    struct Seen {
        facts: Vec<(Role, Kind)>,
        local: Vec<Role>,
        local_flags: Vec<(bool, bool, bool)>,
        lost: usize,
        panic: bool,
    }
    struct Sink {
        role: Role,
        seen: Arc<Mutex<Seen>>,
        watch_deallocation: bool,
    }
    impl NativeRetirementSink for Sink {
        fn observed(&mut self, fact: RetirementFact) -> Result<()> {
            let panic = self.seen.lock().unwrap().panic;
            if panic {
                panic!("injected original sink panic");
            }
            let kind = match fact {
                RetirementFact::Source(_) => Kind::SourceReleased,
                RetirementFact::ImportWork(_) => Kind::ImportWorkRetired,
                RetirementFact::ImportBootstrapValues(_) => Kind::BootstrapValuesRetired,
                RetirementFact::Work(_) => Kind::WorkRetired,
                RetirementFact::Values(_) => Kind::ValuesReleased,
                RetirementFact::NoAcceptedJob(_) => Kind::NoAcceptedJobRetired,
                RetirementFact::EpochReaped(_) => panic!("a wire frame cannot mint an epoch reap"),
            };
            self.seen.lock().unwrap().facts.push((self.role, kind));
            Ok(())
        }
        fn unresolved(&mut self) {
            self.seen.lock().unwrap().lost += 1;
        }
        fn receiver_retired(self, proof: NativeReceiverRetired) -> Result<()> {
            assert_eq!(proof.role(), self.role);
            if self.watch_deallocation {
                assert!(
                    both_freed(),
                    "node and sink backing must free before settlement"
                );
            }
            self.seen.lock().unwrap().local_flags.push((
                proof.never_attempted(),
                proof.uninstalled(),
                proof.never_supplied(),
            ));
            self.seen.lock().unwrap().local.push(proof.role());
            Ok(())
        }
    }
    fn source() -> ReaderRetirementSource {
        ReaderRetirementSource {
            connection: Weak::new(),
            prepared: 77,
            epoch: NativeId::new("native-epoch").unwrap(),
            source: NativeId::new("source-original").unwrap(),
            pregrant: [4; 32],
            initial_pregrant: [4; 32],
            revision: NativeId::new("opaque-revision").unwrap(),
            metadata_profile: [9; 32],
            readiness: [2; 32],
            release: [3; 32],
            connection_fingerprint: [5; 32],
            binding_fingerprint: [6; 32],
            source_epoch: 7,
            witness: [8; 32],
        }
    }
    #[test]
    fn local_never_attempted_destroys_receivers_without_remote_facts_or_join() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let mut registry = Registry::default();
        add(&mut registry, node(Role::SourceRoot, &seen));
        add(&mut registry, node(Role::OpenImport, &seen));
        registry.check_never_attempted(77).unwrap();
        while let Some(delivery) = registry.take_never_attempted(77).unwrap() {
            assert!(
                delivery
                    .node
                    .reader_identity()
                    .expect("actual reader delivery")
                    .never_attempted
            );
            delivery.finish().unwrap();
        }
        assert!(registry.head.is_none());
        let observed = seen.lock().unwrap();
        assert_eq!(observed.local.len(), 2);
        assert!(observed.facts.is_empty());
        assert_eq!(observed.lost, 0);
    }
    #[test]
    fn any_real_submit_attempt_or_early_remote_frame_forbids_local_cleanup() {
        for early in [false, true] {
            let seen = Arc::new(Mutex::new(Seen::default()));
            let mut registry = Registry::default();
            let mut original = node(Role::OpenImport, &seen);
            if early {
                original.identity.early_len = 1;
            } else {
                original.identity.request = Some(9);
            }
            add(&mut registry, original);
            assert!(registry.check_never_attempted(77).is_err());
            assert!(registry.head.is_some());
            assert!(seen.lock().unwrap().local.is_empty());
        }
    }
    fn partition() -> FormatPartitionGrant {
        FormatPartitionGrant {
            source: FrozenSource {
                correlation: Correlation {
                    launch_nonce: [1; 32],
                    reader_epoch: [2; 32],
                    format_worker_epoch: [3; 32],
                    format_worker_readiness: [4; 32],
                    job: [5; 32],
                    connection: [6; 32],
                    binding: [7; 32],
                    source: [8; 32],
                    source_readiness: [9; 32],
                    witness_fingerprint: [10; 32],
                    credential_generation: [11; 32],
                    funding_partition: [12; 32],
                    connection_revision: 7,
                },
                length: 8,
                operation_deadline_ns: 10_000,
                generation_deadline_ns: 20_000,
                remaining_range_requests: 8,
                remaining_ipc_stream_bytes: 8192,
            },
            partition_nonce: [15; 32],
            format_bytes: 1024,
            quarantine_bytes: 1024,
            ipc_live_bytes: 1024,
            owned_tasks: 1,
            queued_operations: 1,
        }
    }
    // Pure registry fixtures have no actual Source, native connection, original
    // account, permit or production constructor/qualification.
    fn node(role: Role, seen: &Arc<Mutex<Seen>>) -> Box<RetirementNode<Sink>> {
        let key = source();
        let nonce = match role {
            Role::SourceRoot => key.release,
            Role::OpenImport => key.pregrant,
            Role::Format => [15; 32],
        };
        Box::new(RetirementNode::new(
            key,
            role,
            nonce,
            if role == Role::Format {
                Binding::Accepted(NativeId::new("job-actual").unwrap())
            } else {
                Binding::Pending
            },
            77,
            (role == Role::Format).then(partition),
            Sink {
                role,
                seen: Arc::clone(seen),
                watch_deallocation: false,
            },
        ))
    }
    #[test]
    fn snapshot_readiness_requires_the_exact_accepted_native_open_subscription() {
        use prisena_format_plugin_contract::grpc_wire::{
            CallContext, JobReference, JobSnapshot, JobState, ReaderFormatRequirements,
            ReaderReadiness,
        };

        let seen = Arc::new(Mutex::new(Seen::default()));
        let mut original = node(Role::OpenImport, &seen);
        let source = &original.identity.source;
        let job = JobReference {
            job_id: Some("job-actual".into()),
        };
        let ready = ReaderReadiness {
            job: Some(job.clone()),
            readiness_nonce: vec![1; 32],
            source_reference: Some(source.source.get().into()),
            connection_revision: Some(source.revision.get().into()),
            worker_epoch: Some(source.epoch.get().into()),
            source_readiness: source.readiness.to_vec(),
            witness_fingerprint: source.witness.to_vec(),
            metadata_profile_digest: source.metadata_profile.to_vec(),
            requirements: Some(ReaderFormatRequirements {
                execution_profile_digest: vec![5; 32],
                ..Default::default()
            }),
        };
        let snapshot = JobSnapshot {
            job: Some(job),
            state: JobState::Running as i32,
            reader_readiness: Some(ready.clone()),
            ..Default::default()
        };
        let context = CallContext::default();
        assert!(!super::super::valid_job_snapshot(&snapshot, &context));
        assert!(super::super::valid_job_snapshot_fields(&snapshot, &context));
        assert_eq!(
            original.identity.check_snapshot_readiness(&ready),
            Err(FAILURE)
        );
        original.identity.binding = Binding::Accepted(NativeId::new("job-actual").unwrap());
        assert_eq!(original.identity.check_snapshot_readiness(&ready), Ok(()));
        for mutate in [
            (|r: &mut ReaderReadiness| r.job.as_mut().unwrap().job_id = Some("foreign-job".into()))
                as fn(&mut ReaderReadiness),
            |r| r.source_reference = Some("foreign-source".into()),
            |r| r.worker_epoch = Some("foreign-epoch".into()),
            |r| r.connection_revision = Some("foreign-revision".into()),
            |r| r.source_readiness[0] ^= 1,
            |r| r.witness_fingerprint[0] ^= 1,
            |r| r.metadata_profile_digest[0] ^= 1,
            |r| r.readiness_nonce.fill(0),
            |r| {
                r.requirements
                    .as_mut()
                    .unwrap()
                    .execution_profile_digest
                    .pop();
            },
        ] {
            let mut wrong = ready.clone();
            mutate(&mut wrong);
            assert_eq!(
                original.identity.check_snapshot_readiness(&wrong),
                Err(FAILURE)
            );
        }
    }

    fn add(registry: &mut Registry, mut node: Box<RetirementNode<Sink>>) {
        node.next = registry.head.take();
        registry.head = Some(node);
    }
    // Refusal-only identity fixture. It has no Source/event scope; matching
    // an identity must refuse, never downgrade missing payment to ordinary.
    pub(in crate::operation) fn refusal_open_import_registry(
        prepared: u64,
        request: Option<u64>,
        job: Option<&str>,
    ) -> Registry {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let mut original = node(Role::OpenImport, &seen);
        original.identity.prepared = prepared;
        original.identity.request = request;
        original.identity.binding = job.map_or(Binding::Pending, |job| {
            Binding::Accepted(NativeId::new(job).unwrap())
        });
        let mut registry = Registry::default();
        add(&mut registry, original);
        registry
    }
    fn frame(role: Role, kind: Kind, ordinal: u8, no_job: bool) -> [u8; RETIREMENT_FRAME_BYTES] {
        let original = partition();
        let mut payload = [0; 528];
        let extent = match kind {
            Kind::SourceReleased => {
                payload[..32].fill(2);
                payload[32..64].fill(3);
                64
            }
            Kind::ImportWorkRetired => {
                payload[0] = 1;
                1
            }
            Kind::WorkRetired => {
                ReaderWorkRetired {
                    correlation: original.source.correlation,
                    partition_nonce: original.partition_nonce,
                    partition_digest: original.digest().unwrap(),
                    work_nonce: [17; 32],
                }
                .encode(&mut payload, &original)
                .unwrap();
                528
            }
            Kind::ValuesReleased => {
                ReaderAliasesReleased {
                    correlation: original.source.correlation,
                    partition_nonce: original.partition_nonce,
                    partition_digest: original.digest().unwrap(),
                    release_nonce: [18; 32],
                }
                .encode(&mut payload, &original)
                .unwrap();
                528
            }
            _ => 0,
        };
        let mut result = [0; RETIREMENT_FRAME_BYTES];
        Message {
            role,
            kind,
            ordinal,
            job: if no_job {
                JobBinding::NoAcceptedJob
            } else {
                JobBinding::Accepted("job-actual")
            },
            worker_epoch: "native-epoch",
            source_reference: "source-original",
            pregrant_nonce: [4; 32],
            role_nonce: match role {
                Role::SourceRoot => [3; 32],
                Role::OpenImport => [4; 32],
                Role::Format => [15; 32],
            },
            payload: &payload[..extent],
        }
        .encode(&mut result)
        .unwrap();
        result
    }
    fn deliver(registry: &mut Registry) -> Result<()> {
        while let Some(mut notification) = registry.take_notification() {
            let result = notification.deliver();
            registry.restore_notification(notification, result)?;
            result?;
        }
        Ok(())
    }
    #[test]
    fn open_import_stays_routable_during_retirement_callback() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let mut registry = Registry::default();
        add(&mut registry, node(Role::OpenImport, &seen));
        registry.request(77, 3).unwrap();
        registry.ack(3, Some("job-actual")).unwrap();
        let work = frame(Role::OpenImport, Kind::ImportWorkRetired, 1, false);
        let values = frame(Role::OpenImport, Kind::BootstrapValuesRetired, 2, false);
        registry.reverse(&work).unwrap();
        let mut delivery = registry.take_notification().unwrap();

        // The real Host would now release ChannelState for the callback.
        // Native response validation and direct controls still need the same
        // accepted OpenImport record while that callback is in flight.
        assert!(registry.has_native_request(3));
        assert!(registry.reverse(&work).is_err());
        registry.reverse(&values).unwrap();
        assert!(registry.take_notification().is_none());
        let result = delivery.deliver();
        registry.restore_notification(delivery, result).unwrap();
        result.unwrap();
        deliver(&mut registry).unwrap();
        assert_eq!(
            seen.lock().unwrap().facts,
            [
                (Role::OpenImport, Kind::ImportWorkRetired),
                (Role::OpenImport, Kind::BootstrapValuesRetired),
            ]
        );
    }

    #[test]
    fn early_native_frames_never_bind_their_job_and_source_import_roles_are_independent() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let mut registry = Registry::default();
        add(&mut registry, node(Role::SourceRoot, &seen));
        add(&mut registry, node(Role::OpenImport, &seen));
        registry.require(77).unwrap();
        registry.request(77, 3).unwrap();
        registry
            .reverse(&frame(Role::SourceRoot, Kind::SourceReleased, 1, false))
            .unwrap();
        registry
            .reverse(&frame(Role::SourceRoot, Kind::ControlRetired, 2, false))
            .unwrap();
        assert!(registry.take_notification().is_none());
        assert!(registry.take_complete().unwrap().is_none());
        registry.ack(3, Some("job-actual")).unwrap();
        deliver(&mut registry).unwrap();
        registry.take_complete().unwrap().unwrap().finish().unwrap();
        assert_eq!(seen.lock().unwrap().local, [Role::SourceRoot]);
        assert!(registry.head.is_some());
        registry
            .reverse(&frame(Role::OpenImport, Kind::ImportWorkRetired, 1, false))
            .unwrap();
        deliver(&mut registry).unwrap();
        assert!(registry.take_complete().unwrap().is_none());
        assert!(
            registry
                .reverse(&frame(Role::OpenImport, Kind::ControlRetired, 3, false))
                .is_err()
        );
        registry
            .reverse(&frame(
                Role::OpenImport,
                Kind::BootstrapValuesRetired,
                2,
                false,
            ))
            .unwrap();
        deliver(&mut registry).unwrap();
        registry
            .reverse(&frame(Role::OpenImport, Kind::ControlRetired, 3, false))
            .unwrap();
        registry.take_complete().unwrap().unwrap().finish().unwrap();
        assert!(registry.head.is_none());
    }
    #[test]
    fn format_work_values_and_control_do_not_wait_for_source_release() {
        for order in [
            [Kind::WorkRetired, Kind::ValuesReleased],
            [Kind::ValuesReleased, Kind::WorkRetired],
        ] {
            let seen = Arc::new(Mutex::new(Seen::default()));
            let mut r = Registry::default();
            add(&mut r, node(Role::SourceRoot, &seen));
            add(&mut r, node(Role::Format, &seen));
            for (i, kind) in order.into_iter().enumerate() {
                r.reverse(&frame(Role::Format, kind, i as u8 + 1, false))
                    .unwrap();
                deliver(&mut r).unwrap();
            }
            r.reverse(&frame(Role::Format, Kind::ControlRetired, 3, false))
                .unwrap();
            r.take_complete().unwrap().unwrap().finish().unwrap();
            assert_eq!(seen.lock().unwrap().local, [Role::Format]);
            assert!(r.head.is_some());
            assert!(
                !seen
                    .lock()
                    .unwrap()
                    .facts
                    .iter()
                    .any(|(_, k)| *k == Kind::SourceReleased)
            );
        }
    }
    #[test]
    fn rejected_ack_alone_is_not_cleanup_and_negative_facts_cannot_create_an_accepted_job() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let mut r = Registry::default();
        add(&mut r, node(Role::OpenImport, &seen));
        r.request(77, 3).unwrap();
        r.ack(3, None).unwrap();
        assert!(r.take_complete().unwrap().is_none());
        r.reverse(&frame(
            Role::OpenImport,
            Kind::NoAcceptedJobRetired,
            1,
            true,
        ))
        .unwrap();
        deliver(&mut r).unwrap();
        assert!(r.take_complete().unwrap().is_none());
        assert!(
            r.reverse(&frame(Role::OpenImport, Kind::ControlRetired, 3, true))
                .is_err()
        );
        r.reverse(&frame(
            Role::OpenImport,
            Kind::BootstrapValuesRetired,
            2,
            true,
        ))
        .unwrap();
        deliver(&mut r).unwrap();
        r.reverse(&frame(Role::OpenImport, Kind::ControlRetired, 3, true))
            .unwrap();
        r.take_complete().unwrap().unwrap().finish().unwrap();
        let mut r = Registry::default();
        add(&mut r, node(Role::SourceRoot, &seen));
        r.request(77, 4).unwrap();
        r.reverse(&frame(
            Role::SourceRoot,
            Kind::NoAcceptedJobRetired,
            1,
            true,
        ))
        .unwrap();
        assert!(r.ack(4, Some("job-actual")).is_err());
    }
    #[test]
    fn wrong_duplicate_and_out_of_order_native_facts_never_settle() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let mut r = Registry::default();
        add(&mut r, node(Role::SourceRoot, &seen));
        r.request(77, 3).unwrap();
        r.ack(3, Some("job-actual")).unwrap();
        assert!(
            r.reverse(&frame(Role::SourceRoot, Kind::ControlRetired, 2, false))
                .is_err()
        );
        let mut wrong = frame(Role::SourceRoot, Kind::SourceReleased, 1, false);
        wrong[423] ^= 1;
        assert!(r.reverse(&wrong).is_err());
        r.reverse(&frame(Role::SourceRoot, Kind::SourceReleased, 1, false))
            .unwrap();
        assert!(
            r.reverse(&frame(Role::SourceRoot, Kind::SourceReleased, 1, false))
                .is_err()
        );
        assert!(r.take_complete().unwrap().is_none());
    }
    #[test]
    fn callback_panic_retains_the_independent_node_without_local_control_proof() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        seen.lock().unwrap().panic = true;
        let mut r = Registry::default();
        add(&mut r, node(Role::OpenImport, &seen));
        r.request(77, 3).unwrap();
        r.ack(3, Some("job-actual")).unwrap();
        r.reverse(&frame(Role::OpenImport, Kind::ImportWorkRetired, 1, false))
            .unwrap();
        assert!(deliver(&mut r).is_err());
        assert!(r.head.is_some());
        assert!(r.take_complete().unwrap().is_none());
        assert!(seen.lock().unwrap().local.is_empty());
    }
    #[test]
    fn actual_node_box_deallocation_precedes_the_original_keeper_callback() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let mut r = Registry::default();
        let mut watched = node(Role::SourceRoot, &seen);
        let sink = watched.sink.as_mut().unwrap();
        sink.watch_deallocation = true;
        let sink_address = std::ptr::from_ref(&**sink).addr();
        let node_address = std::ptr::from_ref(&*watched).addr();
        let _serial = watch_two(node_address, sink_address);
        add(&mut r, watched);
        r.request(77, 3).unwrap();
        r.ack(3, Some("job-actual")).unwrap();
        r.reverse(&frame(Role::SourceRoot, Kind::SourceReleased, 1, false))
            .unwrap();
        deliver(&mut r).unwrap();
        r.reverse(&frame(Role::SourceRoot, Kind::ControlRetired, 2, false))
            .unwrap();
        r.take_complete().unwrap().unwrap().finish().unwrap();
        assert!(both_freed());
        clear_two();
        assert_eq!(seen.lock().unwrap().lost, 0);
    }
    #[test]
    fn import_epoch_conversion_is_role_sealed_and_frees_actual_proof_box_before_return() {
        let _serial = SERIAL.lock().unwrap();
        let proof = |role| {
            Box::new(AuthenticatedSubscriptionEpochReaped {
                role,
                source: NativeId::new("source-original").unwrap(),
                epoch: NativeId::new("native-epoch").unwrap(),
                pregrant: [4; 32],
                job: Some(NativeId::new("job-actual").unwrap()),
                partition: None,
            })
        };
        for role in [Role::SourceRoot, Role::Format] {
            assert!(proof(role).into_import_epoch().is_none());
        }
        let original = proof(Role::OpenImport);
        let address = &*original as *const AuthenticatedSubscriptionEpochReaped as usize;
        FREED.store(false, Ordering::Release);
        WATCH.store(address, Ordering::Release);
        let small = original.into_import_epoch().unwrap();
        assert!(
            FREED.load(Ordering::Acquire),
            "actual System::dealloc must precede yielding the ledger proof"
        );
        WATCH.store(0, Ordering::Release);
        assert_eq!(small.worker_epoch(), "native-epoch");
    }
    #[test]
    fn actual_epoch_supersedes_full_pending_facts_without_inventing_an_ack_job() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let mut pending = node(Role::OpenImport, &seen);
        pending.reaped().unwrap();
        let Some(RetirementFact::EpochReaped(proof)) = pending.pending[0].as_ref() else {
            panic!("actual waiter fact required");
        };
        assert!(proof.job.is_none());
        assert!(matches!(pending.identity.binding, Binding::Pending));
        pending.reaped().unwrap();
        assert!(pending.pending[1].is_none());
        let mut format = node(Role::Format, &seen);
        format
            .reverse(&frame(Role::Format, Kind::WorkRetired, 1, false))
            .unwrap();
        format
            .reverse(&frame(Role::Format, Kind::ValuesReleased, 2, false))
            .unwrap();
        assert!(format.pending.iter().all(Option::is_some));
        format.reaped().unwrap();
        assert!(matches!(
            format.pending[0],
            Some(RetirementFact::EpochReaped(_))
        ));
        assert!(format.pending[1].is_none());
    }
    #[test]
    fn in_flight_failed_callback_accepts_only_its_actual_epoch_alternative_on_restore() {
        struct ReapSink {
            seen: Arc<Mutex<(usize, usize, bool)>>,
        }
        impl NativeRetirementSink for ReapSink {
            fn observed(&mut self, fact: RetirementFact) -> Result<()> {
                let mut seen = self.seen.lock().unwrap();
                match fact {
                    RetirementFact::EpochReaped(proof) => {
                        assert_eq!(proof.role, Role::SourceRoot);
                        assert_eq!(proof.job.unwrap().get(), "job-actual");
                        seen.1 += 1;
                        // A real original ledger's accounting poison remains
                        // separate; accepting epoch does not clear that bit.
                        seen.2 = true;
                        Ok(())
                    }
                    _ => {
                        seen.0 += 1;
                        seen.2 = true;
                        Err(FAILURE)
                    }
                }
            }
            fn receiver_retired(self, _: NativeReceiverRetired) -> Result<()> {
                assert!(self.seen.lock().unwrap().2);
                Ok(())
            }
            fn unresolved(&mut self) {}
        }
        let seen = Arc::new(Mutex::new((0, 0, false)));
        let key = source();
        let mut node = Box::new(RetirementNode::new(
            key,
            Role::SourceRoot,
            [3; 32],
            Binding::Accepted(NativeId::new("job-actual").unwrap()),
            77,
            None,
            ReapSink { seen: seen.clone() },
        ));
        node.reverse(&frame(Role::SourceRoot, Kind::SourceReleased, 1, false))
            .unwrap();
        let mut registry = Registry { head: Some(node) };
        let mut delivery = registry.take_notification().unwrap();
        assert!(registry.head.is_some());
        let result = delivery.deliver();
        assert!(result.is_err());
        // The sole waiter can reap while a fact is outside ChannelState.
        registry.head.as_mut().unwrap().reaped().unwrap();
        assert!(registry.take_complete().unwrap().is_none());
        registry.restore_notification(delivery, result).unwrap();
        let mut epoch = registry.take_notification().unwrap();
        let result = epoch.deliver();
        registry.restore_notification(epoch, result).unwrap();
        result.unwrap();
        registry.take_complete().unwrap().unwrap().finish().unwrap();
        assert_eq!(*seen.lock().unwrap(), (1, 1, true));
    }
    #[test]
    fn readiness_snapshot_keeps_output_ipc_and_matches_all_independent_requirements_exactly() {
        use prisena_format_plugin_contract::{
            grpc_wire::ReaderFormatRequirements, reader_metadata_header::ExecutionRequirements,
        };
        let expected = ExecutionRequirements {
            profile_digest: [9; 32],
            planning_bytes: 1024,
            working_bytes: 2048,
            quarantine_bytes: 4096,
            control_bytes: 8192,
            control_ipc_bytes: 512,
            output_ipc_bytes: 256,
        };
        let wire = ReaderFormatRequirements {
            execution_profile_digest: expected.profile_digest.to_vec(),
            planning_bytes: 1024,
            working_bytes: 2048,
            quarantine_bytes: 4096,
            control_bytes: 8192,
            control_ipc_bytes: 512,
            output_ipc_bytes: 256,
        };
        let source = source();
        let mut snapshot = HostReaderReadiness {
            connection: Weak::new(),
            prepared: 77,
            job: NativeId::new("job-actual").unwrap(),
            source: source.source,
            epoch: source.epoch,
            revision: source.revision,
            nonce: [1; 32],
            source_readiness: source.readiness,
            pregrant: source.pregrant,
            witness: source.witness,
            metadata_profile: source.metadata_profile,
            execution_profile: [9; 32],
            requirements: readiness_requirements(&wire),
        };
        assert_eq!(snapshot.output_ipc_bytes(), 256);
        assert_eq!(snapshot.control_ipc_bytes(), 512);
        assert_eq!(snapshot.quarantine_bytes(), 4096);
        assert!(snapshot.matches_execution_requirements(&expected));
        for index in 0..6 {
            snapshot.requirements[index] += 1;
            assert!(
                !snapshot.matches_execution_requirements(&expected),
                "independent scalar {index} must not be replaced by digest equality"
            );
            snapshot.requirements[index] -= 1;
        }
        snapshot.execution_profile[0] ^= 1;
        assert!(!snapshot.matches_execution_requirements(&expected));
    }
    /// Component observer of the real independent node's callbacks. This is
    /// not a Core account, source qualifier or positive native authority.
    pub(in crate::operation) struct PendingDebtSpy {
        observed: Arc<std::sync::atomic::AtomicUsize>,
        receiver: Arc<std::sync::atomic::AtomicUsize>,
        unresolved: Arc<std::sync::atomic::AtomicUsize>,
    }
    impl PendingDebtSpy {
        pub(in crate::operation) fn assert_untouched(&self) {
            assert_eq!(self.observed.load(Ordering::Acquire), 0);
            assert_eq!(self.receiver.load(Ordering::Acquire), 0);
            assert_eq!(self.unresolved.load(Ordering::Acquire), 0);
        }
    }
    pub(in crate::operation) fn pending_drain_debt_fixture() -> (Registry, PendingDebtSpy) {
        struct PendingSink {
            observed: Arc<std::sync::atomic::AtomicUsize>,
            receiver: Arc<std::sync::atomic::AtomicUsize>,
            unresolved: Arc<std::sync::atomic::AtomicUsize>,
        }
        impl NativeRetirementSink for PendingSink {
            fn observed(&mut self, _: RetirementFact) -> Result<()> {
                self.observed.fetch_add(1, Ordering::AcqRel);
                Ok(())
            }
            fn unresolved(&mut self) {
                self.unresolved.fetch_add(1, Ordering::AcqRel);
            }
            fn receiver_retired(self, _: NativeReceiverRetired) -> Result<()> {
                self.receiver.fetch_add(1, Ordering::AcqRel);
                Ok(())
            }
        }
        let spy = PendingDebtSpy {
            observed: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            receiver: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            unresolved: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        };
        let sink = PendingSink {
            observed: Arc::clone(&spy.observed),
            receiver: Arc::clone(&spy.receiver),
            unresolved: Arc::clone(&spy.unresolved),
        };
        let node = RetirementNode::new(
            source(),
            Role::OpenImport,
            [4; 32],
            Binding::Pending,
            77,
            None,
            sink,
        );
        (
            Registry {
                head: Some(Box::new(node)),
            },
            spy,
        )
    }
    #[test]
    fn rejected_install_returns_same_actual_box_and_node_only_cleanup_frees_before_callback() {
        use crate::operation::HostJobRequest;
        use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
        let seen = Arc::new(Mutex::new(Seen::default()));
        let connection = super::super::tests::reader_cleanup_test_connection();
        let prepared = connection
            .prepare_job(HostJobRequest {
                operation_key: "lifecycle.open".into(),
                owner: OwnerReference {
                    kind: OwnerKind::Open as i32,
                    window_id: Some("window-unused-node".into()),
                    owner_id: Some("open-unused-node".into()),
                },
                session_id: None,
                private_request: b"{}".to_vec(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: None,
            })
            .unwrap();
        let mut unpaid_for_dispatch = node(Role::Format, &seen);
        let sink = unpaid_for_dispatch.sink.as_mut().unwrap();
        sink.watch_deallocation = true;
        let sink_address = std::ptr::from_ref(&**sink).addr();
        let address = std::ptr::from_ref(&*unpaid_for_dispatch).addr();
        let _serial = watch_two(address, sink_address);
        let mut registry = Registry::default();
        let refusal = registry
            .install(unpaid_for_dispatch, &prepared)
            .unwrap_err();
        assert_eq!(refusal.error, WorkerConnectionError::InvalidRequest);
        assert_eq!(
            (&*refusal.node) as *const RetirementNode<Sink> as usize,
            address
        );
        assert!(!FREED.load(Ordering::Acquire));
        assert!(registry.head.is_none());
        assert_eq!(seen.lock().unwrap().lost, 0);
        // It was never installed: only actual local observer backing retirement
        // is proven, not Prepared no-send, remote no-Job, WORK, VALUES or join.
        refusal.node.discard_uninstalled().unwrap();
        assert!(FREED.load(Ordering::Acquire));
        clear_two();
        let seen = seen.lock().unwrap();
        assert_eq!(seen.local, [Role::Format]);
        assert_eq!(seen.local_flags, [(false, true, false)]);
        assert!(seen.facts.is_empty());
        assert_eq!(seen.lost, 0);
    }

    #[test]
    fn native_format_local_unused_cleanup_refuses_any_observed_or_ambiguous_dispatch_state() {
        for case in 0..5 {
            let seen = Arc::new(Mutex::new(Seen::default()));
            let mut original = node(Role::Format, &seen);
            match case {
                0 => original.identity.facts = 1,
                1 => original.identity.early_len = 1,
                2 => original.identity.fault = true,
                3 => original.identity.request = Some(1),
                _ => original.identity.control = true,
            }
            assert!(original.never_supplied().is_err());
            assert!(!original.identity.never_supplied);
            assert!(seen.lock().unwrap().local.is_empty());
            assert!(seen.lock().unwrap().facts.is_empty());
        }
    }
}
