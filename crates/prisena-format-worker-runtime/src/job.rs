use crate::payload::{AdapterPayload, SharedResultBytes};
use crate::projection_memory::{
    OpenResultReceiver, PayloadMemoryLedger, RetainedProjectionContext,
};
use crate::source_metadata::SourceInfoExt;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::File;
use std::os::fd::OwnedFd;
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use prisena_format_plugin_contract::grpc::{
    MAX_RESULT_ENVELOPE_BYTES, MAX_TRANSFER_OBJECT_BYTES, valid_descriptor_ticket,
    valid_sha256_hex, valid_wire_id,
};
use prisena_format_plugin_contract::grpc_wire::{
    AckDisposition, ApplyAdmissionPolicyReply, ApplyAdmissionPolicyRequest, CallContext,
    CallPolicySnapshot, CancelJobRequest, ControlAck, CredentialAvailability, CredentialKind,
    CredentialRequest, EvidenceSegmentReference, GenerationOutputDisposition, JobFailure,
    JobPolicySnapshot, JobProgress, JobReference, JobSnapshot, JobState, OwnerKind, OwnerReference,
    ProjectRetainedRequest, QueryResourceStatus, ResourceReport, ResourceUsage, ResultDisposition,
    ResultReference, RevokeConnectionRevisionRequest, SessionReference, SubmitJobRequest,
    SupplyCredentialsRequest, SupplyReaderCompletionRequest, SupplyReaderPartitionRequest,
    SupplyReaderRangeRequest, TransferReference, WorkerJobTiming, source_authority,
};
use prisena_format_plugin_contract::{
    GenerationOutputDispositionV1, GenerationResultEnvelopeV1, InspectionTargetKindV1,
    MAX_CONTROL_TIMEOUT_SECONDS, MAX_GENERATED_OUTPUTS, MAX_QUERY_SETTINGS_SNAPSHOT_BYTES, MIB,
    OperationAuthorityKindV1, OperationCatalogV1, OperationClassV1, OperationDeclarationV1,
    QueryResourceSnapshotV1, QueryRunEnvelopeV1, QueryRunTerminalV1, QuerySettingsSnapshotV1,
    QuerySourceBindingKindV1, WorkerCallPolicyV1, WorkerJobPolicyV1, WorkerJobSettingsV1,
    decode_worker_call_policy_v1, decode_worker_job_policy_v1, decode_worker_job_settings_v1,
    encode_worker_call_policy_v1, parse_worker_policy_revision_v1,
    validate_generation_result_envelope_v1, validate_query_run_envelope_v1,
    validate_query_settings_v1, worker_job_policy_schema_sha256_v1, worker_policy_revision_v1,
};
use sha2::{Digest, Sha256};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tonic::Status;
use zeroize::Zeroizing;

use crate::{
    descriptor_lane::{DescriptorClaimError, DescriptorInbox},
    evidence::{
        DEFAULT_STAGED_EVIDENCE_LIMIT_BYTES, EvidenceSegmentWriter, QueryRunEvidence,
        RunCaptureControl, RunEvidenceSlot, SealedEvidenceSegment, StagedEvidenceLedger,
    },
    generation::{AdapterOutputAuthority, GenerationPublicationControl, PublicationFenceOutcome},
    local_execution::{LocalExecutionHandle, LocalExecutionOwner, LocalExecutionResourceProfile},
    query_policy::{ProtectedHead, QueryLimits, QueryResourceState},
    query_resources::{QueryMemoryAccount, QueryMemoryLedger},
    sandbox::SandboxExtension,
    source::{AdapterLocalSourceForm, AdapterSourceAccessError, AdapterSourceAuthority},
    timing::{WorkerStageTiming, WorkerTimingStage, saturating_micros},
};

#[path = "job/ended_body.rs"]
pub(crate) mod ended_body;
#[path = "job/native_admission.rs"]
mod native_admission;
#[path = "job/native_controls.rs"]
pub(crate) mod native_controls;
#[path = "job/native_execution.rs"]
pub(crate) mod native_execution;
#[path = "job/native_policy.rs"]
mod native_policy;
pub(crate) mod native_retained;
mod native_retained_retirement;
#[path = "job/native_store.rs"]
mod native_store;
#[path = "job/reader.rs"]
mod reader;
#[path = "job/rejected_retirement.rs"]
mod rejected_retirement;
#[path = "job/request_registration.rs"]
pub(crate) mod request_registration;
#[path = "job/retirement_driver.rs"]
mod retirement_driver;
pub(crate) use rejected_retirement::RejectedRole;
#[path = "job/retirement_group.rs"]
mod retirement_group;

#[path = "job/adapter_execution.rs"]
mod adapter_execution;
use adapter_execution::AdapterExecutionOutcome;

#[cfg(test)]
use prisena_format_plugin_contract::WorkerOpenReadPolicyV1;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);
const MAX_PROGRESS_VALUE_BYTES: usize = 64;
const MAX_FAILURE_VALUE_BYTES: usize = 96;
const MAX_CREDENTIAL_ACCESS_KEY_BYTES: usize = 8 * 1024;
const MAX_CREDENTIAL_SECRET_BYTES: usize = 16 * 1024;
const MAX_CREDENTIAL_TOKEN_BYTES: usize = 32 * 1024;
const MAX_REVOKED_CONNECTION_REVISIONS: usize = 4_096;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobRuntimePolicy {
    pub open_concurrency: u32,
    pub query_concurrency: u32,
    pub generate_concurrency: u32,
    pub live_read_concurrency: u32,
    pub retained_projection_concurrency: u32,
    /// Rust-only bound shared by native projection work and Open response receivers.
    pub owned_payload_memory_bytes: u64,
    /// Counts callbacks and responses with original outstanding leases, even zero-byte.
    pub owned_payload_operations: usize,
    pub queued_jobs: usize,
    pub queued_jobs_per_window: usize,
    pub queued_parameter_bytes: u64,
    pub credential_wait: Duration,
    pub cancel_drain: Duration,
    pub query_execution: Option<Duration>,
    pub generate_execution: Option<Duration>,
    pub result_payload_bytes: u64,
    pub unclaimed_result_ttl: Duration,
    pub unclaimed_results: usize,
    pub unclaimed_result_bytes: u64,
    pub staged_input_ttl: Duration,
    /// The Worker-wide bound on Query Run Evidence segments waiting to be
    /// fetched (ADR-0181 decision 4, ADR-0183): every byte of every sealed segment
    /// counts, and a segment is sealed only when it fits whole. Never
    /// checked at admission.
    pub staged_evidence_bytes: u64,
}

impl Default for JobRuntimePolicy {
    fn default() -> Self {
        Self {
            open_concurrency: 2,
            query_concurrency: 1,
            generate_concurrency: 1,
            live_read_concurrency: 2,
            retained_projection_concurrency: 4,
            owned_payload_memory_bytes: 64 * MIB,
            owned_payload_operations: 64,
            queued_jobs: 64,
            queued_jobs_per_window: 32,
            queued_parameter_bytes: 64 * 1024 * 1024,
            credential_wait: Duration::from_secs(15),
            cancel_drain: Duration::from_secs(30),
            query_execution: None,
            generate_execution: None,
            result_payload_bytes: 8 * 1024 * 1024,
            unclaimed_result_ttl: Duration::from_secs(600),
            unclaimed_results: 64,
            unclaimed_result_bytes: 64 * 1024 * 1024,
            staged_input_ttl: Duration::from_secs(30),
            staged_evidence_bytes: DEFAULT_STAGED_EVIDENCE_LIMIT_BYTES,
        }
    }
}

impl JobRuntimePolicy {
    // Only apply_policy calls this with decoded settings; catalog bounds fit
    // these counters and MiB conversions on both supported macOS targets.
    fn apply_decoded_settings(&mut self, settings: WorkerJobSettingsV1) {
        self.open_concurrency = settings.open_concurrency as u32;
        self.query_concurrency = settings.query_concurrency as u32;
        self.generate_concurrency = settings.generate_concurrency as u32;
        self.live_read_concurrency = settings.live_read_concurrency as u32;
        self.queued_jobs = settings.queued_jobs as usize;
        self.queued_jobs_per_window = settings.queued_jobs_per_window as usize;
        self.queued_parameter_bytes = settings.queued_parameters_mib * MIB;
        self.credential_wait = Duration::from_secs(settings.credential_wait_seconds);
        self.cancel_drain = Duration::from_secs(settings.cancel_drain_seconds);
        self.query_execution = settings.query_execution_seconds.map(Duration::from_secs);
        self.generate_execution = settings.generate_execution_seconds.map(Duration::from_secs);
        self.result_payload_bytes = settings.result_payload_mib * MIB;
        self.unclaimed_result_ttl = Duration::from_secs(settings.unclaimed_result_seconds);
        self.unclaimed_results = settings.unclaimed_results as usize;
        self.unclaimed_result_bytes = settings.unclaimed_result_mib * MIB;
        self.staged_evidence_bytes = settings.staged_evidence_mib * MIB;
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.open_concurrency == 0
            || self.query_concurrency == 0
            || self.generate_concurrency == 0
            || self.live_read_concurrency == 0
            || self.retained_projection_concurrency == 0
            || self.owned_payload_memory_bytes == 0
            || self.owned_payload_operations == 0
            || self.queued_jobs == 0
            || self.queued_jobs_per_window == 0
            || self.queued_jobs_per_window > self.queued_jobs
            || self.queued_parameter_bytes == 0
            || self.queued_parameter_bytes > 512 * MIB
            || self.credential_wait.is_zero()
            || self.cancel_drain.is_zero()
            || self
                .query_execution
                .is_some_and(|timeout| timeout.is_zero())
            || self
                .generate_execution
                .is_some_and(|timeout| timeout.is_zero())
            || self.result_payload_bytes == 0
            || self.unclaimed_result_ttl.is_zero()
            || self.unclaimed_results == 0
            || self.unclaimed_result_bytes == 0
            || self.result_payload_bytes > self.unclaimed_result_bytes
            || self.staged_input_ttl.is_zero()
            || self.staged_evidence_bytes == 0
        {
            Err("job-runtime-policy")
        } else {
            Ok(())
        }
    }
}

pub enum AdapterCredential {
    Anonymous {
        generation: String,
        expires_unix_seconds: Option<u64>,
    },
    AwsStatic {
        generation: String,
        access_key_id: Zeroizing<Vec<u8>>,
        secret_access_key: Zeroizing<Vec<u8>>,
        session_token: Zeroizing<Vec<u8>>,
        expires_unix_seconds: Option<u64>,
    },
}

impl AdapterCredential {
    pub fn generation(&self) -> &str {
        match self {
            Self::Anonymous { generation, .. } | Self::AwsStatic { generation, .. } => generation,
        }
    }

    pub fn expires_unix_seconds(&self) -> Option<u64> {
        match self {
            Self::Anonymous {
                expires_unix_seconds,
                ..
            }
            | Self::AwsStatic {
                expires_unix_seconds,
                ..
            } => *expires_unix_seconds,
        }
    }
}

pub struct AdapterJob {
    pub job_id: String,
    pub operation_key: String,
    pub function_id: String,
    pub worker_group_id: String,
    pub process_epoch: String,
    pub owner: OwnerReference,
    pub session_id: Option<String>,
    pub private_request: Vec<u8>,
    pub query_settings: Option<QuerySettingsSnapshotV1>,
    pub query_resources: Option<QueryResourceSnapshotV1>,
    pub query_memory: Option<QueryMemoryAccount>,
    /// Optional compiled LiveRead resource core; minted only by this real Job.
    pub local_execution: Option<LocalExecutionHandle>,
    pub hdfs_execution: Option<crate::HdfsExecutionHandle>,
    pub hdfs_native_bases: Option<crate::HdfsSessionNativeBases>,
    pub reader_input: Option<crate::source_range::HdfsReaderInput>,
    pub policy_revision: String,
    pub job_policy: WorkerJobPolicyV1,
    pub admission_policy_revision: String,
    pub target_kind: Option<InspectionTargetKindV1>,
    pub result_policy: AdapterResultPolicy,
    pub read_policy: AdapterReadPolicy,
    pub source: Option<AdapterSourceAuthority>,
    pub credential: Option<AdapterCredential>,
    pub output_authority: Option<AdapterOutputAuthority>,
    // Drop actual adapter children before both independent invoices. This
    // strong DTO alias is the SAME original decoded request invoice.
    _native_payment: Option<native_admission::NativeAdapterPayment>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdapterResultPolicy {
    pub rows: u64,
    pub batch_summaries: u64,
    pub cell_characters: u64,
    pub payload_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdapterReadPolicy {
    pub session_retained_mib: u64,
    pub process_retained_mib: u64,
    pub process_sessions: u64,
    pub open_deadline_seconds: u64,
    pub evidence_window_rows: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdapterResult {
    pub private_result: AdapterPayload,
    pub published_session_id: Option<String>,
    pub query_run: Option<QueryRunEnvelopeV1>,
    pub generation_result: Option<GenerationResultEnvelopeV1>,
}

/// A successful adapter result with what its finalization computes from the
/// result alone: the SHA-256 of its exact bytes and the JSON its envelope is
/// carried as. It is prepared on the blocking pool before `finish_execution`
/// takes the state lock, so a large result's digest no longer holds the lock
/// or an async worker. Everything that depends on the Job's state (identity,
/// policy, coverage, budget, source, cancellation, Session, publication) is
/// still checked under the lock. Envelope byte bounds use this prepared JSON
/// rather than serializing the same immutable envelope again.
struct PreparedResult {
    private_result: AdapterPayload,
    object_sha256: Vec<u8>,
    published_session_id: Option<String>,
    query_run: Option<PreparedEnvelope<QueryRunEnvelopeV1>>,
    generation_result: Option<PreparedEnvelope<GenerationResultEnvelopeV1>>,
}

/// A result envelope and the JSON a result carries it as (`None` when it
/// does not serialize, which finalization fails as before).
struct PreparedEnvelope<T> {
    envelope: T,
    json: Option<Vec<u8>>,
}

impl PreparedResult {
    fn prepare(result: AdapterResult) -> Self {
        let AdapterResult {
            private_result,
            published_session_id,
            query_run,
            generation_result,
        } = result;
        Self {
            object_sha256: Sha256::digest(&private_result).to_vec(),
            private_result,
            published_session_id,
            query_run: query_run.map(PreparedEnvelope::new),
            generation_result: generation_result.map(PreparedEnvelope::new),
        }
    }
}

impl<T: serde::Serialize> PreparedEnvelope<T> {
    fn new(envelope: T) -> Self {
        let json = serde_json::to_vec(&envelope).ok();
        Self { envelope, json }
    }
}

/// The Run Evidence a Query adapter staged, with its interrupted Run's
/// envelope prepared as JSON before finalization takes the state lock.
struct PreparedRunEvidence {
    segment: SealedEvidenceSegment,
    interrupted_run: Option<PreparedEnvelope<QueryRunEnvelopeV1>>,
}

impl PreparedRunEvidence {
    fn prepare(evidence: QueryRunEvidence) -> Self {
        let QueryRunEvidence {
            segment,
            interrupted_run,
        } = evidence;
        Self {
            segment,
            interrupted_run: interrupted_run.map(PreparedEnvelope::new),
        }
    }
}

/// How a Query that kept partial Run Evidence ended.
enum Interruption {
    Failed(AdapterFailure),
    Canceled,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdapterFailure {
    pub code: String,
    pub subject: String,
    pub diagnostic: Option<prisena_format_plugin_contract::OperationDiagnosticV1>,
}

impl AdapterFailure {
    pub fn new(code: &str, subject: &str) -> Self {
        Self {
            code: safe_value(code, MAX_FAILURE_VALUE_BYTES),
            subject: safe_value(subject, MAX_FAILURE_VALUE_BYTES),
            diagnostic: None,
        }
    }

    pub fn with_diagnostic(
        mut self,
        diagnostic: Option<prisena_format_plugin_contract::OperationDiagnosticV1>,
    ) -> Self {
        self.diagnostic = diagnostic.filter(|value| value.is_valid());
        self
    }

    fn into_operation_failure(self) -> prisena_format_plugin_contract::OperationFailureV1 {
        prisena_format_plugin_contract::OperationFailureV1 {
            code: self.code,
            subject: self.subject,
            diagnostic: self.diagnostic,
            detail_omitted: false,
        }
    }

    pub fn canceled() -> Self {
        Self::new("canceled", "job")
    }
}

fn source_failure(error: AdapterSourceAccessError) -> AdapterFailure {
    match error {
        AdapterSourceAccessError::Revoked => {
            AdapterFailure::new("connectionRevisionRevoked", "source")
        }
        AdapterSourceAccessError::Released => AdapterFailure::new("sourceReleased", "source"),
        AdapterSourceAccessError::OutsideScope => {
            AdapterFailure::new("sourceOutsideScope", "source")
        }
        AdapterSourceAccessError::SourceChanged => AdapterFailure::new("sourceChanged", "source"),
    }
}

pub struct RetainedProjectionRequest {
    pub operation_key: String,
    pub session_id: String,
    pub private_request: Vec<u8>,
    /// Minted for the actual Worker callback, with no source/Query/Job authority.
    /// Direct legacy adapter unit fixtures may omit it; funded paths must refuse None.
    pub memory: Option<RetainedProjectionContext>,
    pub hdfs_session: Option<crate::RetainedHdfsProjection>,
    pub native_base: Option<crate::NativeProjectionBaseUse>,
}

pub trait FormatWorkerAdapter: Send + Sync + 'static {
    /// Only the selected native factory has typed roots to install.
    fn install_native_factory_roots(
        &self,
        _base: &crate::NativeFactoryBase<'_>,
    ) -> Result<(), crate::HdfsExecutionError> {
        Ok(())
    }

    fn execute_hdfs_open(
        &self,
        _job: AdapterJob,
        context: JobExecutionContext,
    ) -> crate::OwnedHdfsOpenOutcome {
        crate::OwnedHdfsOpenOutcome::Failure(
            context.owned_hdfs_open_failure("unsupported", "reader"),
        )
    }
    fn project_hdfs_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> crate::OwnedHdfsProjectionOutcome {
        crate::OwnedHdfsProjectionOutcome::Failure(
            request.owned_hdfs_projection_failure("unsupported", "reader"),
        )
    }

    /// Native compiled opt-in, frozen at Worker startup. Requirements alone
    /// create no account/source/qualification; current declarations do not yet
    /// register ReaderRange sources and every existing adapter returns None.
    fn hdfs_open_resource_profile(
        &self,
        _operation_key: &str,
    ) -> Option<crate::HdfsOpenResourceProfile> {
        None
    }

    /// Resolved once for declared operations at startup, outside runtime locks.
    /// Only LiveRead without a Query permit may opt in. Default is unchanged.
    fn local_live_read_profile(
        &self,
        _operation_key: &str,
    ) -> Option<LocalExecutionResourceProfile> {
        None
    }

    /// One authoritative ledger shared by this adapter's Query executions.
    fn query_memory_ledger(&self) -> Option<Arc<QueryMemoryLedger>> {
        None
    }

    /// Called only after declaration validation; the engine owns settings decoding.
    fn query_execution_weight(
        &self,
        _operation_key: &str,
        _settings: &QuerySettingsSnapshotV1,
    ) -> Result<u64, AdapterFailure> {
        Ok(1)
    }

    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure>;

    fn project_retained(
        &self,
        _request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        Err(AdapterFailure::new("unsupported", "projection"))
    }

    /// Only an actual consuming native store unlink may return success.
    fn release_hdfs_session(
        &self,
        _session_id: &str,
        _original: &crate::HdfsExecutionHandle,
    ) -> Result<(), crate::NativeHdfsSessionReleaseError> {
        Err(crate::NativeHdfsSessionReleaseError::Unsupported)
    }

    fn release_session(&self, _session_id: &str) {}

    fn release_owner(&self, _owner: &OwnerReference) {}

    fn revoke_connection_revision(&self, _connection_revision: &str) -> Result<(), AdapterFailure> {
        Ok(())
    }
}

struct RejectingAdapter;

impl FormatWorkerAdapter for RejectingAdapter {
    fn execute(
        &self,
        _job: AdapterJob,
        _context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        Err(AdapterFailure::new("adapterUnavailable", "operation"))
    }
}

pub(crate) fn rejecting_adapter() -> Arc<dyn FormatWorkerAdapter> {
    Arc::new(RejectingAdapter)
}

#[derive(Clone)]
pub struct JobExecutionContext {
    cancellation: crate::retained_current::ProjectionCancellation,
    progress: Arc<dyn Fn(JobProgress) + Send + Sync>,
    source: Option<AdapterSourceAuthority>,
    credential_expiry: Option<u64>,
    unix_clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    publication: Option<Arc<GenerationPublicationControl>>,
    timing: Arc<WorkerStageTiming>,
    diagnostics: Option<prisena_worker_diagnostics::Sampler>,
    diagnostic_job: u64,
    diagnostic_generation: u64,
    /// A Query Job's evidence deposit (ADR-0181); `None` for every other class.
    run_evidence: Option<Arc<RunEvidenceSlot>>,
    /// A Query Job's capture claim; `None` for every other class.
    capture: Option<Arc<RunCaptureControl>>,
    /// Only this actual Open dispatch may reserve response receiver ownership.
    open_result_receiver: Option<OpenResultReceiver>,
    /// Distinct issuer only for this actual compiled local LiveRead callback.
    live_read_result_receiver: Option<crate::LiveReadResultReceiver>,
    hdfs_execution: Option<crate::HdfsExecutionHandle>,
    // Last: contexts free timing/progress/source children before this invoice.
    _native_control: Option<native_execution::NativeExecutionControl>,
}

impl JobExecutionContext {
    pub(crate) fn original_hdfs_execution(&self) -> Option<&crate::HdfsExecutionHandle> {
        self.hdfs_execution.as_ref()
    }
    pub(crate) fn validate_bound_native_base(
        &self,
        base: &crate::NativeHdfsBaseUse,
    ) -> Result<(), crate::HdfsExecutionError> {
        let actual = self
            .hdfs_execution
            .as_ref()
            .ok_or(crate::HdfsExecutionError::Authority)?;
        if !base.is_same_original(actual) {
            return Err(crate::HdfsExecutionError::Authority);
        }
        actual.check_current()
    }

    /// Allocation identity of this real execution and its borrowed/cloned
    /// contexts. The runtime creates one timing owner per dispatched Job;
    /// retaining either context prevents allocation-address reuse.
    pub fn is_same_execution(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.timing, &other.timing)
    }

    pub fn validate_original_hdfs_execution(
        &self,
        execution: &crate::HdfsExecutionHandle,
    ) -> Result<(), crate::HdfsExecutionError> {
        if !self.has_original_hdfs_execution(execution) {
            return Err(crate::HdfsExecutionError::Authority);
        }
        execution.check_current()
    }

    pub(crate) fn has_original_hdfs_execution(
        &self,
        execution: &crate::HdfsExecutionHandle,
    ) -> bool {
        self.hdfs_execution
            .as_ref()
            .is_some_and(|original| original.is_same_original(execution))
    }

    /// The actual Open's source-free receiver; None for Query/LiveRead/Generate.
    /// Native code must reserve before rebinding previously paid bytes and keep
    /// the original receiver permit through the response's last alias.
    pub fn open_result_receiver(&self) -> Option<&OpenResultReceiver> {
        self.open_result_receiver
            .as_ref()
            .filter(|receiver| receiver.same_execution(&self.timing))
    }

    /// Source-free encoded output only for the actual compiled local LiveRead.
    /// None for Open/Query/Generate and legacy LiveReads without a local core.
    pub fn live_read_result_receiver(&self) -> Option<&crate::LiveReadResultReceiver> {
        self.live_read_result_receiver
            .as_ref()
            .filter(|receiver| receiver.same_execution(&self.timing))
    }

    /// Optional real begin/end scope; sampler failures affect diagnostics only.
    pub fn diagnostic_scope(
        &self,
        stage: prisena_format_plugin_contract::worker_diagnostics::Stage,
    ) -> Option<prisena_worker_diagnostics::Scope> {
        self.diagnostics.as_ref()?.scope(self.diagnostic_job, stage)
    }
    pub fn diagnostic_missing_begin(
        &self,
        stage: prisena_format_plugin_contract::worker_diagnostics::Stage,
    ) {
        if let Some(s) = &self.diagnostics {
            s.end_without_begin(self.diagnostic_job, stage);
        }
    }
    pub fn diagnostics_enabled(&self) -> bool {
        self.diagnostics
            .as_ref()
            .is_some_and(|s| s.generation() != 0)
    }
    pub fn diagnostic_summary(
        &self,
        stage: prisena_format_plugin_contract::worker_diagnostics::Stage,
        value: u64,
        auxiliary: u64,
        partial: bool,
    ) {
        let Some(s) = &self.diagnostics else { return };
        let generation = s.generation();
        s.record(
            generation,
            prisena_format_plugin_contract::worker_diagnostics::Record {
                job: self.diagnostic_job,
                scope: 0,
                tick: 0,
                value,
                auxiliary,
                stage,
                edge: prisena_format_plugin_contract::worker_diagnostics::Edge::Summary,
                flags: u8::from(partial || generation != self.diagnostic_generation),
            },
        );
    }

    /// Record one coarse, Worker-local monotonic duration. The first report
    /// per stage wins (including a measured zero); missing remains unavailable.
    /// Conversion saturates at u64::MAX. The fixed terminal accumulator performs
    /// no allocation or locking. Enabled read/decode streaming additionally
    /// performs bounded optional try-send; diagnostics cannot change Job outcomes.
    pub fn report_timing(&self, stage: WorkerTimingStage, elapsed: Duration) {
        self.timing.report(stage, elapsed);
        if let Some(stage) = match stage {
            WorkerTimingStage::OpenRead => {
                Some(prisena_format_plugin_contract::worker_diagnostics::Stage::OpenRead)
            }
            WorkerTimingStage::OpenDecode => {
                Some(prisena_format_plugin_contract::worker_diagnostics::Stage::OpenDecode)
            }
            _ => None,
        } {
            self.diagnostic_summary(stage, saturating_micros(elapsed), 0, false);
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.hdfs_execution
            .as_ref()
            .and_then(crate::HdfsExecutionHandle::native_cancellation)
            .is_some_and(|token| token.is_cancelled())
            || self.cancellation.is_cancelled()
    }

    /// Wake an in-flight engine computation when this exact Job is canceled.
    pub async fn cancelled(&self) {
        if let Some(token) = self
            .hdfs_execution
            .as_ref()
            .and_then(crate::HdfsExecutionHandle::native_cancellation)
        {
            tokio::select! {_ = token.cancelled()=>(),_ = self.cancellation.cancelled()=>()}
        } else {
            self.cancellation.cancelled().await;
        }
    }

    pub fn check_cancelled(&self) -> Result<(), AdapterFailure> {
        if self.is_cancelled() {
            Err(AdapterFailure::canceled())
        } else {
            Ok(())
        }
    }

    /// Gates every cache lookup, new request and retry for a source-reading Job.
    pub fn authorize_read_attempt(&self) -> Result<(), AdapterFailure> {
        self.check_cancelled()?;
        let Some(source) = &self.source else {
            return Err(AdapterFailure::new("sourceUnavailable", "source"));
        };
        source.authorize_live().map_err(source_failure)?;
        if self
            .credential_expiry
            .is_some_and(|expiry| (self.unix_clock)() >= expiry)
        {
            return Err(AdapterFailure::new("credentialExpired", "credential"));
        }
        Ok(())
    }

    /// Expiry does not retract an already-dispatched request; release,
    /// cancellation and Revision revocation still reject its late completion.
    pub fn admit_read_completion(&self) -> Result<(), AdapterFailure> {
        self.check_cancelled()?;
        let Some(source) = &self.source else {
            return Err(AdapterFailure::new("sourceUnavailable", "source"));
        };
        source.authorize_live().map_err(source_failure)
    }

    pub fn report_progress(&self, phase: &str, completed: u64, total: Option<u64>) {
        (self.progress)(JobProgress {
            phase: Some(safe_value(phase, MAX_PROGRESS_VALUE_BYTES)),
            completed: Some(completed.to_string()),
            total: total.map(|value| value.to_string()),
            current_table: None,
            current_format: None,
            acknowledged_rows: None,
            completed_outputs: None,
            total_outputs: None,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn report_generation_progress(
        &self,
        phase: &str,
        current_table: Option<&str>,
        current_format: Option<&str>,
        acknowledged_rows: u64,
        completed_outputs: u32,
        total_outputs: u32,
    ) {
        (self.progress)(JobProgress {
            phase: Some(safe_value(phase, MAX_PROGRESS_VALUE_BYTES)),
            completed: Some(completed_outputs.to_string()),
            total: Some(total_outputs.to_string()),
            current_table: current_table.map(|value| safe_value(value, MAX_PROGRESS_VALUE_BYTES)),
            current_format: current_format.map(|value| safe_value(value, MAX_PROGRESS_VALUE_BYTES)),
            acknowledged_rows: Some(acknowledged_rows),
            completed_outputs: Some(completed_outputs),
            total_outputs: Some(total_outputs),
        });
    }

    pub fn claim_generation_publication(&self) -> Result<(), AdapterFailure> {
        self.publication_control()?.claim()
    }

    /// The writer of this Query Run's evidence segment (ADR-0181), under the
    /// Job's frozen per-Run budget and the Worker's staged evidence limit.
    /// Handed out once, and only to a Query Job.
    pub fn evidence_writer(&self) -> Option<EvidenceSegmentWriter> {
        self.run_evidence.as_ref()?.writer()
    }

    /// Keep this succeeded Query Run's runtime metrics capture: the one
    /// claim at which keeping it and the reader's cancel race (ADR-0180
    /// decision 11). True when the capture is now kept, after which the
    /// reader's cancel is too late for it (`AlreadyApplied`, `kept`); false
    /// when that cancel, or any other, came first, and the capture is then
    /// not kept (canceled while keeping). A context without the claim keeps
    /// it unless its Job was canceled.
    pub fn keep_run_capture(&self) -> bool {
        !self.is_cancelled() && self.capture.as_ref().is_none_or(|capture| capture.keep())
    }

    /// Stage this Query Run's sealed evidence, once, before `execute`
    /// returns. Beside a successful result `interrupted_run` is `None`; a Run
    /// that fails or is canceled after it kept partial evidence states its
    /// terminal envelope there and returns its failure, and its result is
    /// then the segment alone. Only a segment written by this context's own
    /// writer is accepted; refused evidence is dropped and its ledger bytes
    /// released.
    pub fn stage_run_evidence(&self, evidence: QueryRunEvidence) -> Result<(), AdapterFailure> {
        self.run_evidence
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("runEvidenceUnavailable", "query"))?
            .stage(evidence)
    }

    pub(crate) fn publication_control(
        &self,
    ) -> Result<&Arc<GenerationPublicationControl>, AdapterFailure> {
        self.publication
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("publicationUnavailable", "publication"))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ScheduleClass {
    Open,
    Query,
    Generate,
    LiveRead,
}

/// Pending windows rotate independently in each class. Only pending windows
/// occupy buckets; one bounded cursor survives an empty queue so an owner
/// cannot regain the next turn by briefly emptying its queue.
#[derive(Default)]
struct WindowTurns {
    pending: VecDeque<String>,
    last_started: Option<WindowCursor>,
}

/// The same one Window cursor, represented inline so native fairness never
/// creates an unpriced String outside its original constructor lifetime.
struct WindowCursor {
    bytes: [u8; 128],
    len: u8,
}
impl WindowCursor {
    fn new(value: &str) -> Option<Self> {
        if value.len() > 128 {
            return None;
        }
        let mut bytes = [0; 128];
        bytes[..value.len()].copy_from_slice(value.as_bytes());
        Some(Self {
            bytes,
            len: value.len() as u8,
        })
    }
}
impl std::ops::Deref for WindowCursor {
    type Target = str;
    fn deref(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).expect("validated Window cursor")
    }
}

impl WindowTurns {
    fn sync(&mut self, windows: impl Iterator<Item = String>) {
        let mut pending = Vec::new();
        for window in windows {
            if !pending.contains(&window) {
                pending.push(window);
            }
        }
        self.pending.retain(|window| pending.contains(window));
        for window in pending {
            if !self.pending.contains(&window) {
                self.pending.push_back(window);
            }
        }
    }

    #[cfg(test)]
    fn choose(&self, eligible: impl Fn(&str) -> bool) -> Option<&str> {
        let skip = usize::from(
            self.pending.len() > 1
                && self.pending.front().map(String::as_str) == self.last_started.as_deref(),
        );
        self.pending
            .iter()
            .skip(skip)
            .chain(self.pending.iter().take(skip))
            .find(|window| eligible(window))
            .map(String::as_str)
    }

    fn started(&mut self, window: String) {
        self.started_borrowed(&window);
    }

    fn started_borrowed(&mut self, window: &str) {
        if let Some(index) = self.pending.iter().position(|pending| pending == window) {
            self.pending.rotate_left(index + 1);
        }
        self.last_started = WindowCursor::new(window);
    }

    fn release_window(&mut self, window: &str) {
        self.pending.retain(|pending| pending != window);
        if self.last_started.as_deref() == Some(window) {
            self.last_started = None;
        }
    }
}

impl ScheduleClass {
    fn index(self) -> usize {
        match self {
            Self::Open => 0,
            Self::Query => 1,
            Self::Generate => 2,
            Self::LiveRead => 3,
        }
    }
    fn from_declaration(declaration: &OperationDeclarationV1) -> Result<Self, Status> {
        match declaration.class {
            OperationClassV1::Open => Ok(Self::Open),
            OperationClassV1::EngineExecution => Ok(Self::Query),
            OperationClassV1::Generation => Ok(Self::Generate),
            OperationClassV1::LiveRead => Ok(Self::LiveRead),
            OperationClassV1::RetainedProjection | OperationClassV1::Control => Err(
                Status::failed_precondition("operation is not an asynchronous Job"),
            ),
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct OwnerKey {
    kind: OwnerKind,
    window_id: String,
    owner_id: String,
}

impl OwnerKey {
    fn parse(owner: &OwnerReference) -> Result<Self, Status> {
        let kind = OwnerKind::try_from(owner.kind)
            .ok()
            .filter(|kind| *kind != OwnerKind::Unspecified)
            .ok_or_else(|| Status::invalid_argument("owner kind is required"))?;
        let window_id = required_id(&owner.window_id, "window id")?;
        let owner_id = required_id(&owner.owner_id, "owner id")?;
        Ok(Self {
            kind,
            window_id: window_id.into(),
            owner_id: owner_id.into(),
        })
    }
}

enum StagedInputState {
    Receiving,
    Ready(Vec<u8>),
    OrdinaryRequest {
        channel: u64,
        bytes: Vec<u8>,
        source_issued: bool,
        reader_claimed: bool,
    },
}

struct StagedInput {
    total: u64,
    digest: Vec<u8>,
    expires_at: Instant,
    state: StagedInputState,
}

struct ClaimedPrivateRequest {
    bytes: Vec<u8>,
    total: u64,
    staged: bool,
}

struct ResultData {
    result_id: String,
    bytes: Option<SharedResultBytes>,
    encoded_bytes: u64,
    object_sha256: Vec<u8>,
    /// False for an interrupted Query's evidence-only result, whose Results
    /// object is empty: no Results frame was staged.
    results_frame: bool,
    /// A transfer of the Results object completed; evidence chunks follow it.
    results_fetched: bool,
    expires_at: Instant,
    transfer_allowance_deadline: Option<Instant>,
    receipt_allowance: Option<Duration>,
    receipt_deadline: Option<Instant>,
    /// Transfers in flight, of the Results object and of evidence chunks.
    transfers: u32,
    transfer_completed: bool,
    published_session_id: Option<String>,
    query_run_envelope_json: Option<Vec<u8>>,
    generation_result_envelope_json: Option<Vec<u8>>,
    orphan_session_released: bool,
    /// A Query Run's evidence segment, the result's second part (ADR-0181).
    evidence: Option<ResultEvidence>,
}

impl ResultData {
    /// Whether the result still holds bytes: its Results object or staged
    /// evidence chunks.
    fn retains_bytes(&self) -> bool {
        self.bytes.is_some()
            || self
                .evidence
                .as_ref()
                .is_some_and(|evidence| evidence.staged.is_some())
    }
}

/// The evidence part of a result: the segment's identity, which outlives its
/// chunks so a late acknowledgement or discard still matches, the chunks
/// staged until the result is released, and the next chunk a fetch may take.
/// Each chunk is served once, in order, and only after the Results object.
struct ResultEvidence {
    reference: EvidenceSegmentReference,
    staged: Option<SealedEvidenceSegment>,
    next_chunk: u32,
}

impl ResultEvidence {
    fn new(segment: SealedEvidenceSegment) -> Self {
        Self {
            reference: EvidenceSegmentReference {
                encoded_bytes: segment.encoded_bytes(),
                chunks: segment.chunk_count(),
                segment_sha256: segment.segment_sha256().to_vec(),
            },
            staged: Some(segment),
            next_chunk: 0,
        }
    }
}

/// The object one result transfer carries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ResultObject {
    /// The Results object (zero bytes for an evidence-only result).
    Results,
    /// One chunk of the result's evidence segment, by ordinal.
    EvidenceChunk(u32),
}

pub(crate) struct JobRecord {
    raw_request: Option<request_registration::RawKnownBinding>,
    id: String,
    owner: OwnerReference,
    owner_key: OwnerKey,
    worker_group_id: String,
    process_epoch: String,
    admission_policy_revision: String,
    target_kind: Option<InspectionTargetKindV1>,
    session_id: Option<String>,
    source_reference: Option<String>,
    connection_revision: Option<String>,
    source: Option<AdapterSourceAuthority>,
    output_authority: Option<AdapterOutputAuthority>,
    publication: Option<Arc<GenerationPublicationControl>>,
    /// A Query's claim at which keeping its runtime metrics and its
    /// reader's cancel race (ADR-0180 decision 11); `None` for other classes.
    capture: Option<Arc<RunCaptureControl>>,
    credential_generation: Option<String>,
    declaration: OperationDeclarationV1,
    class: ScheduleClass,
    private_request: Option<Vec<u8>>,
    query_settings: Option<QuerySettingsSnapshotV1>,
    query_resources: Option<QueryResourceSnapshotV1>,
    query_memory: Option<QueryMemoryAccount>,
    local_profile: Option<LocalExecutionResourceProfile>,
    local_execution: Option<LocalExecutionOwner>,
    reader: Option<crate::reader_job::ReaderJob>,
    units_reserved: bool,
    parameter_bytes: u64,
    result_reservation: u64,
    policy: AcceptedJobPolicy,
    state: JobState,
    result_disposition: ResultDisposition,
    progress: Option<JobProgress>,
    pending_progress: Option<JobProgress>,
    progress_updated_at: Option<Instant>,
    progress_flush_scheduled: bool,
    failure: Option<JobFailure>,
    result: Option<ResultData>,
    credential_request: Option<CredentialRequest>,
    credential: Option<AdapterCredential>,
    cancellation: crate::retained_current::ProjectionCancellation,
    cancel_cause: Option<CancelCause>,
    slot_reserved: bool,
    terminal_reserved: bool,
    owner_released: bool,
    /// The Job channel that submitted the Job.
    channel: u64,
    /// That channel still reports the Job, so the Job is not reaped before
    /// the channel has sent its settled snapshot.
    channel_open: bool,
    /// A Reader source has one supply attempt per original Job. Refusal burns
    /// that attempt too; no fresh ticket/Reader/Generation can retry this Job.
    reader_range_attempted: bool,
    terminal_at: Option<Instant>,
    received_at: Instant,
    execution_micros: Option<u64>,
    finalization_micros: Option<u64>,
    phase_timing: WorkerJobTiming,
    diagnostic_admission_generation: u64,
    diagnostic_peak: Option<u64>,
    diagnostic_cohort_peak: Option<u64>,
    diagnostic_queue: Option<(u64, u64)>,
    diagnostic_reasons: u8,
    // SAME original-owned deep snapshot; never a generic reported BTree entry.
    native_last_snapshot: Option<crate::NativeJobEventSnapshot>,
    // Record owned children free before their separate original metadata loan;
    // moved DTO children additionally retain the original decoder invoice LAST.
    native_execution: Option<native_execution::NativeExecutionRecord>,
    native_failure: Option<crate::OwnedHdfsOpenFailure>,
    _native_metadata_payment: Option<crate::native_job_events::NativeInputPayment>,
    _native_dto_payment: Option<crate::native_job_events::NativeRequestPayment>,
}

/// Why a running Job is Canceling. Only the reader's own cancel can be
/// overtaken by a Query whose Results were already in: that Run succeeds
/// and only its capture stops (ADR-0180 decision 11). Closing its owner,
/// revoking its source or shutting down still cancels it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CancelCause {
    Requested,
    Released,
    Revoked,
}

#[derive(Clone, Debug)]
struct AcceptedJobPolicy {
    revision: String,
    document_revision: u64,
    values: WorkerJobPolicyV1,
}

#[derive(Clone, Copy, Debug)]
struct AcceptedCallPolicy {
    document_revision: u64,
    values: WorkerCallPolicyV1,
}

impl JobRecord {
    pub(crate) fn native_store_id(&self) -> &String {
        &self.id
    }
    pub(crate) fn native_store_event_original(&self) -> Option<&crate::NativeJobEventOriginal> {
        self.reader
            .as_ref()
            .and_then(|reader| reader.native_events.as_ref())
    }
    pub(crate) fn native_store_original(&self) -> Option<crate::HdfsExecutionHandle> {
        self.reader
            .as_ref()
            .filter(|reader| reader.native_events.is_some())
            .map(|reader| reader.execution.handle())
    }

    fn cancel_native_owner(&self) {
        if let Some(reader) = &self.reader {
            reader.execution.block_native_publication();
            if let Some(token) = reader.execution.native_cancellation() {
                token.cancel();
                return;
            }
        }
        self.cancellation.cancel();
    }
    fn terminal(&self) -> bool {
        matches!(
            self.state,
            JobState::Succeeded | JobState::Failed | JobState::Canceled
        )
    }

    /// Drop what the result retains, its Results object and its staged
    /// evidence chunks with their ledger bytes, and return the result
    /// allowance this releases.
    fn release_result_bytes(&mut self) -> u64 {
        if let Some(result) = self.result.as_mut() {
            result.bytes = None;
            if let Some(evidence) = result.evidence.as_mut() {
                evidence.staged = None;
            }
        }
        std::mem::take(&mut self.result_reservation)
    }

    fn native_snapshot_heap_quote(&self, context: &CallContext) -> Option<usize> {
        let mut bytes = self
            .id
            .len()
            .checked_add(self.policy.revision.len())?
            .checked_add(self.admission_policy_revision.len())?;
        let mut add = |n: usize| {
            bytes = bytes.checked_add(n)?;
            Some(())
        };
        if let Some(progress) = &self.progress {
            for value in [
                &progress.phase,
                &progress.completed,
                &progress.total,
                &progress.current_table,
                &progress.current_format,
            ]
            .into_iter()
            .flatten()
            {
                add(value.len())?;
            }
        }
        if let Some(failure) = &self.failure {
            for value in [&failure.code, &failure.subject].into_iter().flatten() {
                add(value.len())?;
            }
            if let Some(diagnostic) = &failure.diagnostic {
                add(diagnostic.message.len())?;
            }
        }
        if let Some(failure) = &self.native_failure {
            add(failure.code().len())?;
            add(failure.subject().len())?;
        }
        if let Some(result) = &self.result {
            if let Some(epoch) = &context.worker_epoch {
                add(epoch.len())?;
            }
            add(self.id.len())?;
            add(result.result_id.len())?;
            add(result.object_sha256.len())?;
            if let Some(session) = &result.published_session_id {
                add(session.len())?;
            }
            for value in [
                &result.query_run_envelope_json,
                &result.generation_result_envelope_json,
            ]
            .into_iter()
            .flatten()
            {
                add(value.len())?;
            }
            if let Some(evidence) = &result.evidence {
                add(evidence.reference.segment_sha256.len())?;
            }
        }
        if let Some(credentials) = &self.credential_request {
            if let Some(job) = &credentials.job
                && let Some(id) = &job.job_id
            {
                add(id.len())?;
            }
            for value in [
                &credentials.readiness_nonce,
                &credentials.source_reference,
                &credentials.connection_revision,
            ]
            .into_iter()
            .flatten()
            {
                add(value.len())?;
            }
        }
        if let Some(ready) = self
            .reader
            .as_ref()
            .and_then(|reader| reader.readiness.as_ref())
        {
            if let Some(job) = &ready.job
                && let Some(id) = &job.job_id
            {
                add(id.len())?;
            }
            for value in [
                &ready.source_reference,
                &ready.connection_revision,
                &ready.worker_epoch,
            ]
            .into_iter()
            .flatten()
            {
                add(value.len())?;
            }
            for value in [
                &ready.readiness_nonce,
                &ready.source_readiness,
                &ready.witness_fingerprint,
                &ready.metadata_profile_digest,
            ] {
                add(value.len())?;
            }
            if let Some(requirements) = &ready.requirements {
                add(requirements.execution_profile_digest.len())?;
            }
        }
        Some(bytes)
    }
    fn snapshot(&self, context: &CallContext) -> JobSnapshot {
        let result = self.result.as_ref().map(|result| ResultReference {
            context: Some(context.clone()),
            job: Some(JobReference {
                job_id: Some(self.id.clone()),
            }),
            result_id: Some(result.result_id.clone()),
            encoded_bytes: result.encoded_bytes,
            object_sha256: result.object_sha256.clone(),
            published_session: result.published_session_id.as_ref().map(|session_id| {
                SessionReference {
                    session_id: Some(session_id.clone()),
                }
            }),
            call_policy: None,
            query_run_envelope_json: result.query_run_envelope_json.clone(),
            generation_result_envelope_json: result.generation_result_envelope_json.clone(),
            evidence_segment: result
                .evidence
                .as_ref()
                .map(|evidence| evidence.reference.clone()),
        });
        JobSnapshot {
            job: Some(JobReference {
                job_id: Some(self.id.clone()),
            }),
            state: self.state as i32,
            result_disposition: self.result_disposition as i32,
            progress: self.progress.clone(),
            failure: self.failure.clone().or_else(|| {
                self.native_failure.as_ref().map(|failure| JobFailure {
                    code: Some(failure.code().to_owned()),
                    subject: Some(failure.subject().to_owned()),
                    diagnostic: None,
                    detail_omitted: false,
                })
            }),
            result,
            credential_request: self.credential_request.clone(),
            reader_readiness: self
                .reader
                .as_ref()
                .and_then(|reader| reader.readiness.clone()),
            job_policy_revision: Some(self.policy.revision.clone()),
            admission_policy_revision: Some(self.admission_policy_revision.clone()),
            generation_output_disposition: self.publication.as_ref().map_or(
                GenerationOutputDisposition::Unspecified,
                |publication| match publication.disposition() {
                    GenerationOutputDispositionV1::NotPublished => {
                        GenerationOutputDisposition::NotPublished
                    }
                    GenerationOutputDispositionV1::Published => {
                        GenerationOutputDisposition::Published
                    }
                    GenerationOutputDispositionV1::Unknown => GenerationOutputDisposition::Unknown,
                },
            ) as i32,
            worker_timing: (self.terminal()
                && (self.execution_micros.is_some()
                    || self.finalization_micros.is_some()
                    || self.phase_timing != WorkerJobTiming::default()))
            .then(|| WorkerJobTiming {
                execution_micros: self.execution_micros,
                finalization_micros: self.finalization_micros,
                // An evidence-only result staged no Results frame.
                private_result_bytes: self
                    .result
                    .as_ref()
                    .filter(|result| result.results_frame)
                    .map(|result| result.encoded_bytes),
                ..self.phase_timing
            }),
        }
    }
}

#[derive(Default)]
struct ActiveCounts {
    open: u32,
    query: u32,
    generate: u32,
    live_read: u32,
    local_live_read: u32,
    execution_permits: u32,
}

struct SessionOwner {
    window_id: String,
    claimed: bool,
    source: AdapterSourceAuthority,
    target_kind: InspectionTargetKindV1,
}

impl ActiveCounts {
    fn get(&self, class: ScheduleClass) -> u32 {
        match class {
            ScheduleClass::Open => self.open,
            ScheduleClass::Query => self.query,
            ScheduleClass::Generate => self.generate,
            ScheduleClass::LiveRead => self.live_read,
        }
    }

    fn increment(&mut self, class: ScheduleClass) {
        match class {
            ScheduleClass::Open => self.open += 1,
            ScheduleClass::Query => self.query += 1,
            ScheduleClass::Generate => self.generate += 1,
            ScheduleClass::LiveRead => self.live_read += 1,
        }
    }
}

/// Strong source origins stay on the existing OUTER service owner. Resolver
/// holds only a Weak back to it: Inner/Stream/Hook cannot cycle through Runtime.
pub(crate) trait NativeServerOriginSink: Send + Sync {
    fn metadata_epilogue_permit(
        &self,
        _runtime_identity: usize,
        _context: &CallContext,
    ) -> Result<crate::projection_memory::NativeMetadataEpiloguePermit, crate::PayloadMemoryError>
    {
        Err(crate::PayloadMemoryError::Closed)
    }
    fn capture(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        origin: tonic::transport::server::NativeConnectionOrigin,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError>;
    fn check_raw_job_origin(
        &self,
        _origin: &tonic::transport::server::NativeConnectionOrigin,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        Err(tonic::transport::server::NativeCurrentReadError)
    }
    fn process_raw_response_control_base(
        &self,
        _origin: &tonic::transport::server::NativeConnectionOrigin,
    ) -> Result<
        bytes::native_funding::ConnectionControlScopeRef,
        tonic::transport::server::NativeCurrentReadError,
    > {
        Err(tonic::transport::server::NativeCurrentReadError)
    }
    fn check_raw_stage_proof(
        &self,
        _lane: tonic::transport::server::NativeServerLane,
        _proof: &tonic::transport::server::NativeRawReadStageProof,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        Err(tonic::transport::server::NativeCurrentReadError)
    }
    fn notify_raw_read_ready(
        &self,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        Err(tonic::transport::server::NativeCurrentReadError)
    }
    fn check_ping_stage_proof(
        &self,
        _lane: tonic::transport::server::NativeServerLane,
        _proof: &tonic::transport::server::NativePingOrdinaryStageProof,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        Err(tonic::transport::server::NativeCurrentReadError)
    }
    fn has_origin(
        &self,
        lane: tonic::transport::server::NativeServerLane,
    ) -> Result<bool, tonic::transport::server::NativeCurrentReadError>;
    fn check_partial_binding(
        &self,
        _frame: &prisena_format_plugin_contract::connection_control_base::Frame<'_>,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        Err(tonic::transport::server::NativeCurrentReadError)
    }
    fn install_process_base(&self) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        Err(tonic::transport::server::NativeCurrentReadError)
    }
    fn install_partial_ended(
        &self,
        custody: crate::projection_memory::NativeConnectionBaseCustody,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        std::mem::forget(custody);
        Err(tonic::transport::server::NativeCurrentReadError)
    }
    fn install_partial(
        &self,
        custody: crate::projection_memory::NativeConnectionBaseCustody,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        // Unknown outside owner preserves WHOLE original custody/debt.
        std::mem::forget(custody);
        Err(tonic::transport::server::NativeCurrentReadError)
    }
}
/// Existing synchronous512 call's prepaid temporary, not another persistent
/// slot/queue/async future. It leaves RuntimeState before ANY h2Inner access.
pub(crate) struct DeferredNativeBase {
    custody: Option<crate::projection_memory::NativeConnectionBaseCustody>,
    process_bind: bool,
    sink: Arc<dyn NativeServerOriginSink>,
    original: Option<crate::HdfsExecutionHandle>,
    reply: [u8; prisena_format_plugin_contract::connection_control_base::FRAME_BYTES],
    payment: DeferredBasePayment,
}
#[expect(
    clippy::large_enum_variant,
    reason = "DeferredNativeBase::actual_layout covers the existing inline Open/Process loan and its finalizer; another Box would add ownership outside the pre-h2-Inner original reservation"
)]
pub(crate) enum DeferredBasePayment {
    Open(crate::HdfsBootstrapLoan),
    Process(crate::projection_memory::connection_base::NativeConnectionBaseLoan),
}
impl DeferredBasePayment {
    fn finish(self) {
        match self {
            Self::Open(payment) => drop(payment),
            Self::Process(payment) => drop(payment),
        }
    }
}
impl DeferredNativeBase {
    pub(crate) fn actual_layout() -> std::alloc::Layout {
        std::alloc::Layout::new::<Self>()
    }
    #[inline(never)]
    fn complete(self, descriptors: &DescriptorInbox) -> (std::io::Result<()>, DeferredBasePayment) {
        let Self {
            custody,
            process_bind,
            sink,
            original,
            reply,
            payment,
        } = self;
        if process_bind {
            if sink.install_process_base().is_err() {
                drop(sink);
                drop(original);
                return (Err(std::io::ErrorKind::PermissionDenied.into()), payment);
            }
        } else if let Some(custody) = custody {
            if original
                .as_ref()
                .is_none_or(|original| original.check_current().is_ok())
            {
                let _ = sink.install_partial(custody);
            } else {
                let _ = sink.install_partial_ended(custody);
            }
        }
        let result = descriptors.send_native_reply(&reply).and_then(|sent| {
            if sent {
                Ok(())
            } else {
                Err(std::io::ErrorKind::PermissionDenied.into())
            }
        });
        drop(sink);
        drop(original);
        (result, payment)
    }
}
struct RuntimeState {
    raw_job_channel: Option<request_registration::RawJobChannelBinding>,
    policy: JobRuntimePolicy,
    managed_settings: WorkerJobSettingsV1,
    admission_revision: u64,
    query_resource_reading_sequence: u64,
    next_job: u64,
    next_readiness: u64,
    jobs: native_store::JobStore,
    queue: VecDeque<String>,
    window_turns: [WindowTurns; 4],
    query_resources: QueryResourceState,
    staged_inputs: BTreeMap<String, StagedInput>,
    staged_transfer_active: u32,
    queued_parameter_bytes: u64,
    terminal_reservations: usize,
    result_reserved_bytes: u64,
    active: ActiveCounts,
    session_owners: BTreeMap<String, SessionOwner>,
    reader_retirements: [Option<retirement_group::RetirementGroup>; 64],
    retirement_control: Option<
        prisena_format_plugin_contract::connection_control_base::MetadataEpilogueSlotStorage,
    >,
    revoked_connection_revisions: BTreeSet<String>,
    retained_projection_active: u32,
    native_currents: crate::retained_current::PendingCurrents,
    native_origin_sink: Option<std::sync::Weak<dyn NativeServerOriginSink>>,
    native_pregrant_highwater: prisena_format_plugin_contract::reader_pregrant::DispatchHighWater,
    native_base_preparation_attempted: bool,
    shutting_down: bool,
}

struct ResolvedOperation {
    declaration: OperationDeclarationV1,
    local_profile: Option<LocalExecutionResourceProfile>,
    hdfs_profile: Option<crate::HdfsOpenResourceProfile>,
}

/// Rights claimed by one authenticated submission before any admission check.
/// Dropping a rejected submission closes every claimed right.
pub(crate) struct SubmissionDescriptors {
    source: Option<OwnedFd>,
    output: Option<OwnedFd>,
    native_open: Option<crate::source_metadata::PreparedOpen>,
}

pub(crate) struct JobRuntime {
    state: Mutex<RuntimeState>,
    retirement_pending: AtomicBool,
    diagnostics: std::sync::OnceLock<prisena_worker_diagnostics::Sampler>,
    native_current_profile: std::sync::OnceLock<crate::NativeCurrentProfileResolver>,
    native_predecode_profile: std::sync::OnceLock<crate::source_metadata::NativePredecodeSelection>,
    known_structural_preparation: std::sync::OnceLock<prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements>,
    adapter: Arc<dyn FormatWorkerAdapter>,
    query_memory: Arc<QueryMemoryLedger>,
    payload_memory: Arc<PayloadMemoryLedger>,
    process_source: Option<crate::projection_memory::ProcessSourceFunding>,
    /// Every Run Evidence byte being frozen or waiting to be fetched; kept
    /// outside the state lock so writers reserve pages without it.
    staged_evidence: Arc<StagedEvidenceLedger>,
    /// Descriptors the Host delivered for the local grants of Opens.
    descriptors: DescriptorInbox,
    declarations: BTreeMap<String, ResolvedOperation>,
    context: CallContext,
    worker_group_id: String,
    worker_shutdown: CancellationToken,
    state_changed: Arc<Notify>,
    cleanup_active: Arc<AtomicU32>,
    unix_clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// Called on the blocking pool as a successful result's preparation
    /// starts, so a test can hold a result there and act on its Job.
    #[cfg(test)]
    preparation_hook: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    #[cfg(test)]
    finalization_hook: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

struct ExecutionLaunch {
    job: AdapterJob,
    reader: Option<crate::reader_job::ReaderLaunch>,
    cancellation: crate::retained_current::ProjectionCancellation,
    publication: Option<Arc<GenerationPublicationControl>>,
    execution_timeout: Option<Duration>,
    cancel_drain: Duration,
    /// A Query's frozen per-Run metrics budget; its context then hands out an
    /// evidence writer.
    run_evidence_budget: Option<u64>,
    /// A Query's capture claim, shared with its record's cancel.
    capture: Option<Arc<RunCaptureControl>>,
}

impl JobRuntime {
    #[cfg(test)]
    pub(crate) fn new(
        catalog: &OperationCatalogV1,
        policy: JobRuntimePolicy,
        adapter: Arc<dyn FormatWorkerAdapter>,
        context: CallContext,
        worker_group_id: String,
        worker_shutdown: CancellationToken,
        descriptors: DescriptorInbox,
    ) -> Result<Arc<Self>, &'static str> {
        Self::new_with_process_memory(
            catalog,
            policy,
            adapter,
            context,
            worker_group_id,
            worker_shutdown,
            descriptors,
            None,
        )
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "Catalog, policy, adapter, call identity, worker owner, shutdown and descriptor inbox remain distinct from the already-paid process-source tuple; this boundary must not hide source adoption in an ordinary constructor"
    )]
    pub(crate) fn new_with_process_memory(
        catalog: &OperationCatalogV1,
        policy: JobRuntimePolicy,
        adapter: Arc<dyn FormatWorkerAdapter>,
        context: CallContext,
        worker_group_id: String,
        worker_shutdown: CancellationToken,
        descriptors: DescriptorInbox,
        prepared: Option<(
            Arc<PayloadMemoryLedger>,
            Arc<Notify>,
            Option<crate::projection_memory::ProcessSourceFunding>,
        )>,
    ) -> Result<Arc<Self>, &'static str> {
        policy.validate()?;
        // Compiled adapter code is queried only here, before any runtime
        // state/account lock exists. Accepted Jobs use this frozen resolution.
        let mut local_core = None;
        let mut declarations = BTreeMap::new();
        for declaration in &catalog.operations {
            let hdfs_profile = adapter.hdfs_open_resource_profile(&declaration.operation_key);
            if let Some(profile) = hdfs_profile
                && (declaration.class != OperationClassV1::Open || profile.validate().is_err())
            {
                return Err("job-runtime-hdfs-profile");
            }
            let local_profile = adapter.local_live_read_profile(&declaration.operation_key);
            if let Some(profile) = local_profile {
                if declaration.class != OperationClassV1::LiveRead
                    || declaration.requires_execution_permit
                    || local_core.is_some_and(|core| core != profile)
                {
                    return Err("job-runtime-local-profile");
                }
                local_core = Some(profile);
            }
            declarations.insert(
                declaration.operation_key.clone(),
                ResolvedOperation {
                    declaration: declaration.clone(),
                    local_profile,
                    hdfs_profile,
                },
            );
        }
        if declarations.len() != catalog.operations.len() {
            return Err("job-runtime-catalog");
        }
        let query_memory = adapter.query_memory_ledger().unwrap_or_default();
        let staged_evidence = StagedEvidenceLedger::new(policy.staged_evidence_bytes);
        let (payload_memory, state_changed, process_source) = match prepared {
            Some((ledger, changed, source)) => (ledger, changed, source),
            None => {
                let changed = Arc::new(Notify::new());
                (
                    PayloadMemoryLedger::new(
                        policy.owned_payload_memory_bytes,
                        policy.owned_payload_operations,
                        worker_shutdown.clone(),
                        changed.clone(),
                    ),
                    changed,
                    None,
                )
            }
        };
        let runtime = Arc::new(Self {
            retirement_pending: AtomicBool::new(false),
            diagnostics: std::sync::OnceLock::new(),
            native_current_profile: std::sync::OnceLock::new(),
            native_predecode_profile: std::sync::OnceLock::new(),
            known_structural_preparation: std::sync::OnceLock::new(),
            state: Mutex::new(RuntimeState {
                raw_job_channel: None,
                policy,
                managed_settings: WorkerJobSettingsV1::default(),
                admission_revision: 0,
                query_resource_reading_sequence: 0,
                next_job: 1,
                next_readiness: 1,
                jobs: Default::default(),
                queue: VecDeque::new(),
                window_turns: std::array::from_fn(|_| WindowTurns::default()),
                query_resources: QueryResourceState::default(),
                staged_inputs: BTreeMap::new(),
                staged_transfer_active: 0,
                queued_parameter_bytes: 0,
                terminal_reservations: 0,
                result_reserved_bytes: 0,
                active: ActiveCounts::default(),
                session_owners: BTreeMap::new(),
                reader_retirements: std::array::from_fn(|_| None),
                retirement_control: None,
                revoked_connection_revisions: BTreeSet::new(),
                retained_projection_active: 0,
                native_currents: crate::retained_current::PendingCurrents::default(),
                native_origin_sink: None,
                native_pregrant_highwater: Default::default(),
                native_base_preparation_attempted: false,
                shutting_down: false,
            }),
            adapter,
            query_memory,
            payload_memory,
            process_source,
            staged_evidence,
            descriptors,
            declarations,
            context,
            worker_group_id,
            worker_shutdown,
            state_changed,
            cleanup_active: Arc::new(AtomicU32::new(0)),
            unix_clock: Arc::new(unix_seconds),
            #[cfg(test)]
            preparation_hook: Mutex::new(None),
            #[cfg(test)]
            finalization_hook: Mutex::new(None),
        });
        runtime.watch_query_memory()?;
        Ok(runtime)
    }

    pub(crate) fn set_diagnostic_sampler(&self, sampler: prisena_worker_diagnostics::Sampler) {
        let _ = self.diagnostics.set(sampler);
    }

    pub(crate) fn reserve_staged_input(
        &self,
        transfer_id: &str,
        total: u64,
        digest: &[u8],
    ) -> Result<(), Status> {
        if !valid_wire_id(transfer_id, 96)
            || digest.len() != 32
            || total > MAX_TRANSFER_OBJECT_BYTES
        {
            return Err(Status::invalid_argument("invalid staged input identity"));
        }
        let mut state = self.lock()?;
        self.reap_locked(&mut state, Instant::now());
        if state.shutting_down {
            return Err(Status::unavailable("Worker is shutting down"));
        }
        if state.staged_inputs.contains_key(transfer_id) {
            return Err(Status::already_exists("staged input already exists"));
        }
        let next = state
            .queued_parameter_bytes
            .checked_add(total)
            .ok_or_else(|| Status::resource_exhausted("queued parameter bytes overflow"))?;
        if next > state.policy.queued_parameter_bytes {
            return Err(Status::resource_exhausted(
                "queued parameter byte capacity is full",
            ));
        }
        let expires_at = Instant::now() + state.policy.staged_input_ttl;
        state.staged_transfer_active = state
            .staged_transfer_active
            .checked_add(1)
            .ok_or_else(|| Status::resource_exhausted("staged transfer count overflow"))?;
        state.queued_parameter_bytes = next;
        state.staged_inputs.insert(
            transfer_id.into(),
            StagedInput {
                total,
                digest: digest.to_vec(),
                expires_at,
                state: StagedInputState::Receiving,
            },
        );
        Ok(())
    }

    pub(crate) fn commit_staged_input(
        &self,
        reference: &TransferReference,
        bytes: Vec<u8>,
    ) -> Result<(), Status> {
        let transfer_id = required_id(&reference.transfer_id, "transfer id")?;
        let mut state = self.lock()?;
        let staged_input_ttl = state.policy.staged_input_ttl;
        let staged = state
            .staged_inputs
            .get_mut(transfer_id)
            .ok_or_else(|| Status::not_found("staged input reservation is absent"))?;
        if !matches!(staged.state, StagedInputState::Receiving)
            || staged.total != reference.encoded_bytes
            || staged.digest != reference.object_sha256
            || bytes.len() as u64 != reference.encoded_bytes
        {
            return Err(Status::failed_precondition(
                "staged input does not match its reservation",
            ));
        }
        staged.state = StagedInputState::Ready(bytes);
        staged.expires_at = Instant::now() + staged_input_ttl;
        state.staged_transfer_active = state.staged_transfer_active.saturating_sub(1);
        drop(state);
        self.state_changed.notify_waiters();
        Ok(())
    }

    pub(crate) fn abandon_staged_input(&self, transfer_id: &str) {
        if let Ok(mut state) = self.state.lock() {
            if state.staged_inputs.get(transfer_id).is_some_and(|staged| {
                matches!(
                    staged.state,
                    StagedInputState::OrdinaryRequest {
                        source_issued: true,
                        ..
                    } | StagedInputState::OrdinaryRequest {
                        reader_claimed: true,
                        ..
                    }
                )
            }) {
                return;
            }
            let Some(staged) = state.staged_inputs.remove(transfer_id) else {
                return;
            };
            if matches!(staged.state, StagedInputState::Receiving) {
                state.staged_transfer_active = state.staged_transfer_active.saturating_sub(1);
            }
            state.queued_parameter_bytes =
                state.queued_parameter_bytes.saturating_sub(staged.total);
            drop(state);
            self.state_changed.notify_waiters();
        }
    }

    /// Admit a Job submitted on the connection's Job channel `channel`. The
    /// channel reports it until it settles, and the Job is reaped only after
    /// that. Returns the new Job's id.
    #[cfg(test)]
    pub(crate) fn submit_on_channel(
        self: &Arc<Self>,
        channel: u64,
        request: SubmitJobRequest,
    ) -> Result<String, Status> {
        let descriptors = self.claim_submission_descriptors(&request)?;
        self.submit_claimed_on_channel(channel, request, descriptors)
    }

    pub(crate) fn claim_submission_descriptors(
        &self,
        request: &SubmitJobRequest,
    ) -> Result<SubmissionDescriptors, Status> {
        // The SAME RuntimeState lock orders every descriptor consumer with both
        // before-copy readers. Pending-only claims cannot receive/drop metadata.
        let mut state = self.lock()?;
        let mut deferred = None;
        let drained = self.drain_native_with_state(&mut state, &mut deferred);
        let claim = |ticket: Option<&str>, subject: &str| {
            // Even a malformed ticket drains malformed lane deliveries, whose
            // rights must not wait for a later valid Open to be closed.
            let ticket = ticket.unwrap_or_default();
            let descriptor = self.descriptors.claim_pending_only(ticket);
            if descriptor
                .as_ref()
                .is_err_and(|error| *error == DescriptorClaimError::LaneFailed)
            {
                self.worker_shutdown.cancel();
            }
            if !valid_descriptor_ticket(ticket) {
                return Err(Status::invalid_argument(format!(
                    "{subject} descriptor ticket is required"
                )));
            }
            descriptor.map_err(|_| {
                Status::failed_precondition(format!("delegated {subject} is unavailable"))
            })
        };
        let mut native_open = None;
        let source = match request
            .source_authority
            .as_ref()
            .and_then(|authority| authority.scope.as_ref())
        {
            Some(source_authority::Scope::Local(local)) => {
                claim(local.descriptor_ticket.as_deref(), "local source").map(Some)
            }
            // A captured copy's read-only descriptor is a Submit-owned right
            // exactly like a local file's (ADR-0216, ADR-0242).
            Some(source_authority::Scope::CapturedCopy(copy)) => {
                claim(copy.descriptor_ticket.as_deref(), "captured copy").map(Some)
            }
            Some(source_authority::Scope::ReaderRange(reader)) => {
                let ticket = reader
                    .metadata_descriptor_ticket
                    .as_deref()
                    .unwrap_or_default();
                let claimed = state.jobs.native_prejobs.claim_for_submit(ticket);
                if claimed.is_err() {
                    Err(Status::failed_precondition(
                        "native Reader preparation ended",
                    ))
                } else {
                    native_open = claimed.unwrap_or(None);
                    if native_open.is_some() {
                        self.descriptors
                            .release_native_pending()
                            .map_err(|_| Status::unavailable("native pending accounting fault"))?;
                        Ok(None)
                    } else {
                        // Legacy direct metadata fixtures have no native pregrant.
                        // Production never falls back to a second late decode/import.
                        #[cfg(test)]
                        {
                            claim(Some(ticket), "Reader metadata").map(Some)
                        }
                        #[cfg(not(test))]
                        {
                            Err(Status::failed_precondition(
                                "native Reader preparation is unavailable",
                            ))
                        }
                    }
                }
            }
            _ => Ok(None),
        };
        // Attempt both claims before returning either failure: an invalid
        // source must also retire an extraneous output delivery, and vice versa.
        let output = request
            .output_authority
            .as_ref()
            .map(|output| claim(output.descriptor_ticket.as_deref(), "output directory"))
            .transpose();
        // Both claims are complete before request validation/order rejection.
        // Native preparation moves out while its SAME paid Node stays retained.
        drop(state);
        let completed = if drained.is_ok() {
            self.complete_native_base(deferred)
        } else {
            drop(deferred);
            Ok(())
        };
        // Prepared value moved from SAME retained original Node; no unbox.

        drained
            .map_err(|_| Status::failed_precondition("native descriptor preparation refused"))?;
        completed.map_err(|_| Status::failed_precondition("native base preparation refused"))?;
        let source = source?;
        let output = output?;
        Ok(SubmissionDescriptors {
            source,
            output,
            native_open,
        })
    }

    pub(crate) fn set_native_origin_sink(
        &self,
        sink: std::sync::Weak<dyn NativeServerOriginSink>,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| tonic::transport::server::NativeCurrentReadError)?;
        if state.native_origin_sink.is_some() {
            return Err(tonic::transport::server::NativeCurrentReadError);
        }
        state.native_origin_sink = Some(sink);
        Ok(())
    }
    pub(crate) fn detach_native_origin_sink(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.native_origin_sink.take();
        }
    }
    fn check_native_server_origin(
        &self,
        lane: tonic::transport::server::NativeServerLane,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        let sink = self
            .state
            .lock()
            .map_err(|_| tonic::transport::server::NativeCurrentReadError)?
            .native_origin_sink
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .ok_or(tonic::transport::server::NativeCurrentReadError)?;
        if !sink.has_origin(lane)? {
            return Err(tonic::transport::server::NativeCurrentReadError);
        }
        Ok(())
    }
    pub(crate) fn set_native_current_profile(&self, profile: crate::NativeCurrentProfileResolver) {
        let _ = self.native_current_profile.set(profile);
    }
    pub(crate) fn set_native_predecode_profile(&self, profile: crate::NativePredecodeProfile) {
        let _ = self.native_predecode_profile.set(
            crate::source_metadata::NativePredecodeSelection::Legacy(profile),
        );
    }
    pub(crate) fn set_native_raw_predecode_profile(&self, profile: crate::NativePredecodeProfile) {
        let _ = self
            .native_predecode_profile
            .set(crate::source_metadata::NativePredecodeSelection::RawReading(profile));
    }
    pub(crate) fn enable_known_structural_preparation(
        &self,
    ) -> Result<(), crate::HdfsExecutionError> {
        let requirements = crate::source_metadata::known_structural_preparation_requirements()?;
        self.known_structural_preparation
            .set(requirements)
            .map_err(|_| crate::HdfsExecutionError::Authority)
    }
    /// Both existing reader tasks serialize native Prepare consumption under
    /// the existing RuntimeState. Inbox callbacks run without its own mutex.
    pub(crate) fn before_control_copy(&self) -> std::io::Result<()> {
        let deny = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let mut state = self.state.lock().map_err(|_| deny())?;
        let mut deferred = None;
        self.drain_native_with_state(&mut state, &mut deferred)?;
        drop(state);
        self.complete_native_base(deferred)
    }
    fn complete_native_base(&self, deferred: Option<DeferredNativeBase>) -> std::io::Result<()> {
        if let Some(deferred) = deferred {
            let (result, payment) = deferred.complete(&self.descriptors);
            payment.finish();
            result
        } else {
            Ok(())
        }
    }
    fn drain_native_with_state(
        &self,
        state: &mut RuntimeState,
        deferred: &mut Option<DeferredNativeBase>,
    ) -> std::io::Result<()> {
        let deny = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        state
            .native_currents
            .flush_ready(&self.descriptors)
            .map_err(|_| deny())?;
        state
            .jobs
            .native_prejobs
            .flush_metadata_ready(&self.descriptors)?;
        if state.retirement_control.is_some() {
            return Ok(());
        }
        self.descriptors.drain_before_native_copy_until(|delivery| {
            let dispatched=(|| { match delivery {
                crate::descriptor_lane::NativeDelivery::Metadata(frame, descriptor, frozen) => {
                    // Burn before any variable owner/import, including refused
                    // preparation. Only actual connection teardown resets it.
                    state
                        .native_pregrant_highwater
                        .admit(frame.dispatch_ordinal)
                        .map_err(|_| deny())?;
                    if state.jobs.native_prejobs.preparation_closed() {
                        drop(descriptor);
                        return Ok(()); // native epoch sealed; ordinary sessions remain live
                    }
                    if state.shutting_down || state.jobs.native_prejobs.contains_ticket(&frame.ticket) {
                        return Err(deny());
                    }
                    let compiled=crate::source_metadata::PredecodeProfiles{
                        reading:self.native_predecode_profile.get().copied().map(crate::source_metadata::NativePredecodeSelection::resolver),
                        financial:self.known_structural_preparation.get().copied(),
                    };
                    if compiled.reading.is_none()&&compiled.financial.is_none(){return Err(deny());}
                    let epoch = self.context.worker_epoch.as_deref().ok_or_else(deny)?;
                    self.descriptors.reserve_native_pending()?;
                    let mut validated_deadline=None;
                    let prepared = crate::source_metadata::Plan::predecode_observing_original(
                        descriptor,
                        frame,
                        epoch,
                        compiled,
                        self.worker_shutdown.clone(), // read-only preparation fence
                        self.worker_shutdown.clone(),
                        &mut |deadline| validated_deadline=Some(deadline),
                    );
                    if let Some(deadline)=validated_deadline {
                        state.jobs.native_prejobs.record_validated_epoch_original(frozen,deadline).map_err(|_|deny())?;
                    }
                    let raw_mode = self.native_predecode_profile.get().copied()
                        .is_some_and(crate::source_metadata::NativePredecodeSelection::is_raw_reading)
                        && prepared.as_ref().is_ok_and(|plan|!plan.is_financial_only());
                    let prepared=prepared.and_then(|plan| if raw_mode {
                        state.jobs.native_prejobs.insert_frozen_for_raw(plan,frozen)
                    } else {state.jobs.native_prejobs.insert_frozen(plan,frozen)});
                    if let Err(error) = prepared {
                        self.descriptors.release_native_pending()?;
                        if error == crate::source_metadata::NativePredecodeError::Ended {
                            // Full source/header/epoch/profile checks already
                            // passed before this typed normal end. Host's SENT
                            // original retirement node retains the real fixedraw
                            // debit until reap; no new financial owner exists.
                            state.jobs.native_prejobs.seal_preparation();
                            return Ok(());
                        }
                        return Err(deny()); // identity/build/protocol stays fatal
                    }
                    // Bootstrap observation only. Source/base/codec Ready have
                    // independent actual installation gates and stay closed.
                    state.jobs.native_prejobs.flush_metadata_ready(&self.descriptors)
                }
                crate::descriptor_lane::NativeDelivery::ConnectionBase(frame, frozen) => {
                    use prisena_format_plugin_contract::connection_control_base::{
                        FRAME_BYTES, Kind, PreparationOwnerKind, Rejection,
                    };
                    if frame.preparation_owner == PreparationOwnerKind::ProcessStartup {
                        if frame.kind!=Kind::Prepare || frame.preparation_deadline_ns!=0
                            || self.context.worker_epoch.as_deref()!=Some(frame.worker_epoch)
                            || self.context.connection_epoch!=frame.connection_epoch || state.native_base_preparation_attempted {return Err(deny())}
                        let process=self.process_source.as_ref().ok_or_else(deny)?;
                        let sink=state.native_origin_sink.as_ref().and_then(std::sync::Weak::upgrade).ok_or_else(deny)?;
                        sink.check_partial_binding(&frame).map_err(|_|deny())?;
                        state.native_base_preparation_attempted=true; // affine bind attempt
                        let payment=process.reserve_deferred_base().map_err(|_|deny())?;
                        let _bound=self.payload_memory.bind_process_base(&frame).map_err(|_|deny())?;
                        let mut reply=frame;reply.kind=Kind::Ready;reply.rejection=None;
                        let mut bytes=[0;FRAME_BYTES];reply.encode(&mut bytes).map_err(|_|deny())?;
                        if deferred.is_some(){return Err(deny())}
                        *deferred=Some(DeferredNativeBase{custody:None,process_bind:true,sink,original:None,reply:bytes,payment:DeferredBasePayment::Process(payment)});
                        return Ok(());
                    }
                    if frame.kind != Kind::Prepare
                        || frame.preparation_owner != PreparationOwnerKind::OriginalOpenPreJob
                        || self.context.worker_epoch.as_deref() != Some(frame.worker_epoch)
                        || self.context.connection_epoch != frame.connection_epoch
                    {
                        return Err(deny());
                    }
                    // Match independently compiled named financial quantities;
                    // received amounts never choose capacity or issue money.
                    let profile = crate::projection_memory::KnownStructuralSubset::compiled()
                        .map_err(|_| deny())?;
                    if !profile.matches_frame(&frame) || state.native_base_preparation_attempted {
                        return Err(deny());
                    }
                    let sink = state.native_origin_sink.as_ref()
                        .and_then(std::sync::Weak::upgrade).ok_or_else(deny)?;
                    sink.check_partial_binding(&frame).map_err(|_| deny())?;
                    // Burn before import/partial IO. A new nonce, Open or
                    // stronger profile cannot upgrade/refinance this epoch.
                    state.jobs.native_prejobs.register_base_ping(&frame,frozen).map_err(|_|deny())?;
                    state.native_base_preparation_attempted = true;
                    let original = match state.jobs.native_prejobs.borrow_preparation(
                        &frame.preparation_nonce,
                        frame.worker_epoch,
                        frame.preparation_deadline_ns,
                    ) {
                        Ok(original) => original,
                        Err(crate::source_metadata::NativePredecodeError::Ended) => return Ok(()),
                        Err(_) => return Err(deny()),
                    };
                    if let Err(error) = original.check_current() {
                        return match error {
                            crate::HdfsExecutionError::Authority | crate::HdfsExecutionError::Deadline => Ok(()),
                            _ => Err(deny()),
                        };
                    }
                    let mut epoch = [0; 128];
                    epoch[..frame.worker_epoch.len()].copy_from_slice(frame.worker_epoch.as_bytes());
                    let identity = crate::projection_memory::ConnectionBaseIdentity {
                        worker_epoch: epoch,
                        worker_epoch_len: frame.worker_epoch.len() as u8,
                        connection_epoch: frame.connection_epoch,
                        control_generation: frame.control_generation,
                        bulk_generation: frame.bulk_generation,
                        nonce: frame.base_nonce,
                        profile: profile.digest,
                    };
                    // SAFETY: genuine SAME before-Submit original and deadline
                    // were resolved above; trusted inherited descriptor lane,
                    // actual distinct outside Origins + exact validated Hello
                    // labels are checked by the sink. The Host producer retains
                    // its SAME aggregate-paid affine lease before sending512;
                    // only these independent compile-time parts are imported.
                    let imported = unsafe {
                        crate::projection_memory::AuthenticatedBaseImport::from_source_checked_original(
                            identity, profile.parts,
                        )
                    };
                    // Pay the COMPLETE actual existing synchronous temporary,
                    // including custody/Arc refs/reply512/loan bookkeeping,
                    // before constructing it. No wire amount sets this quote.
                    let payment = original.scope().reserve(std::alloc::Layout::new::<DeferredNativeBase>(), FRAME_BYTES)
                        .map_err(|_| deny())?;
                    let custody = match self.payload_memory.import_original_connection_base(imported) {
                        Ok(base) => {
                            let mut custody = crate::projection_memory::NativeConnectionBaseCustody::new(base);
                            let _ = custody.prepare_source_scopes();
                            if custody.prepare_metadata_epilogue_source(self as *const Self as usize, &self.context).is_err() { std::mem::forget(custody); return Err(deny()); }
                            if custody.adopt_shared_root().is_err() { std::mem::forget(custody); return Err(deny()); }
                            Some(custody)
                        }
                        Err(_) => None,
                    };
                    let mut reply = frame;
                    reply.kind = Kind::Rejected;
                    reply.rejection = Some(Rejection::Unavailable);
                    let mut bytes = [0; FRAME_BYTES];
                    reply.encode(&mut bytes).map_err(|_| deny())?;
                    if deferred.is_some() { return Err(deny()); }
                    *deferred = Some(DeferredNativeBase { custody, process_bind:false, sink, original: Some(original.original_handle()), reply: bytes, payment: DeferredBasePayment::Open(payment) });
                    Ok(())
                    // Financial-only partial install is never full Source,
                    // SelectedNativeStartupQualification or positive Ready.
                }
                crate::descriptor_lane::NativeDelivery::Current(frame, frozen) => {
                    let profile=self.native_current_profile.get().and_then(|resolve|resolve(frame.operation,&frame.current_profile_digest));
                    self.prepare_native_retained_locked(state,frame,frozen,profile).map_err(|_|deny())
                }
            }})();
            dispatched?;
            Ok(state.retirement_control.is_none() && deferred.is_none())
        })
    }

    #[cfg(test)]
    pub(crate) fn payload_reserved_for_test(&self) -> u64 {
        self.payload_memory.usage().reserved
    }

    pub(crate) fn close_descriptor_lane(&self) {
        self.descriptors.close();
    }

    pub(crate) fn submit_claimed_on_channel(
        self: &Arc<Self>,
        channel: u64,
        mut request: SubmitJobRequest,
        mut descriptors: SubmissionDescriptors,
    ) -> Result<String, Status> {
        let received_at = Instant::now();
        let (job_id, launches) = {
            let mut state = self.lock()?;
            self.reap_locked(&mut state, Instant::now());
            if state.shutting_down {
                return Err(Status::unavailable("Worker is shutting down"));
            }
            self.admit_locked(
                &mut state,
                &mut request,
                &mut descriptors,
                channel,
                received_at,
            )?
        };
        self.spawn_launches(launches);
        self.state_changed.notify_waiters();
        Ok(job_id)
    }

    /// Whether the Worker knows `job_id` as a Job that the Job channel
    /// `channel` did not submit.
    pub(crate) fn channel_foreign(&self, channel: u64, job_id: &str) -> Result<bool, Status> {
        Ok(self
            .lock()?
            .jobs
            .get(job_id)
            .is_some_and(|job| job.channel != channel))
    }

    pub(crate) fn native_event_original_before_submit(
        &self,
        request_id: u64,
        request: &SubmitJobRequest,
    ) -> Result<Option<crate::NativeJobEventOriginal>, crate::NativeJobEventError> {
        if !matches!(
            request
                .source_authority
                .as_ref()
                .and_then(|v| v.scope.as_ref()),
            Some(source_authority::Scope::ReaderRange(_))
        ) {
            return Ok(None);
        }
        if request.context.as_ref() != Some(&self.context) {
            return Err(crate::NativeJobEventError::Original);
        }
        let state = self
            .state
            .lock()
            .map_err(|_| crate::NativeJobEventError::Invariant)?;
        state
            .jobs
            .native_prejobs
            .native_event_for_submit(request_id, request, &self.context)
            .map_err(|_| crate::NativeJobEventError::Original)
    }
    pub(crate) fn native_event_original(
        &self,
        channel: u64,
        job_id: &str,
    ) -> Result<Option<crate::NativeJobEventOriginal>, crate::NativeJobEventError> {
        let state = self
            .state
            .lock()
            .map_err(|_| crate::NativeJobEventError::Invariant)?;
        let Some(job) = state.jobs.get(job_id) else {
            return Ok(None);
        };
        if job.channel != channel {
            return Err(crate::NativeJobEventError::Original);
        }
        Ok(job
            .reader
            .as_ref()
            .and_then(|reader| reader.native_events.clone()))
    }
    pub(crate) fn prepare_native_event_snapshot(
        &self,
        channel: u64,
        job_id: &str,
    ) -> Result<crate::NativeJobEventSnapshot, crate::NativeJobEventError> {
        let state = self
            .state
            .lock()
            .map_err(|_| crate::NativeJobEventError::Invariant)?;
        let job = state
            .jobs
            .get(job_id)
            .ok_or(crate::NativeJobEventError::Original)?;
        if job.channel != channel || job.class != ScheduleClass::Open {
            return Err(crate::NativeJobEventError::Original);
        }
        let original = job
            .reader
            .as_ref()
            .and_then(|reader| reader.native_events.as_ref())
            .ok_or(crate::NativeJobEventError::Original)?;
        let quote = job
            .native_snapshot_heap_quote(&self.context)
            .ok_or(crate::NativeJobEventError::Capacity)?;
        original.prepare_snapshot(quote, || job.snapshot(&self.context))
    }

    /// ONE source-paid native event at a time, scanned in the existing merged
    /// record store. No new map/list/queue or cloned Job-ID collection exists.
    pub(crate) fn next_native_channel_report(
        &self,
        channel: u64,
    ) -> Result<Option<crate::NativeJobEventFrame>, crate::NativeJobEventError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| crate::NativeJobEventError::Invariant)?;
        if state.shutting_down {
            return Err(crate::NativeJobEventError::Closed);
        }
        for job in state.jobs.values_mut() {
            if job.channel != channel || !job.channel_open {
                continue;
            }
            let Some(original) = job.native_store_event_original().cloned() else {
                continue;
            };
            if job.class != ScheduleClass::Open {
                return Err(crate::NativeJobEventError::Original);
            }
            // Expiry/claimed-Session cleanup is driven before report by the
            // SAME raw role and original record; it never closes all Jobs.
            // The SAME existing raw channel owns native progress cadence.
            // No auxiliary Tokio timer task or cloned job ID is constructed.
            let now = Instant::now();
            if job.pending_progress.is_some()
                && job
                    .progress_updated_at
                    .is_none_or(|last| now.saturating_duration_since(last) >= PROGRESS_INTERVAL)
            {
                flush_pending_progress(job, now);
            }
            let quote = job
                .native_snapshot_heap_quote(&self.context)
                .ok_or(crate::NativeJobEventError::Capacity)?;
            let mut snapshot = original.prepare_snapshot(quote, || job.snapshot(&self.context))?;
            snapshot.normalize_for_output()?;
            if job
                .native_last_snapshot
                .as_ref()
                .is_some_and(|old| old.snapshot() == snapshot.snapshot())
            {
                continue;
            }
            let frame = snapshot.encode_retained()?;
            job.native_last_snapshot = Some(snapshot);
            return Ok(Some(frame));
        }
        Ok(None)
    }

    /// Earliest work already retained on this channel's existing native
    /// records. This is a borrowed scan, with no collection or ID clone.
    pub(crate) fn native_channel_recheck_at(
        &self,
        channel: u64,
    ) -> Result<Option<Instant>, crate::NativeJobEventError> {
        let state = self
            .state
            .lock()
            .map_err(|_| crate::NativeJobEventError::Invariant)?;
        let mut at: Option<Instant> = None;
        for job in state.jobs.values() {
            if job.channel != channel
                || !job.channel_open
                || job.native_store_event_original().is_none()
            {
                continue;
            }
            if job.pending_progress.is_some() {
                let next = job
                    .progress_updated_at
                    .and_then(|last| last.checked_add(PROGRESS_INTERVAL))
                    .unwrap_or_else(Instant::now);
                at = Some(at.map_or(next, |old| old.min(next)));
            }
            if job.result_disposition == ResultDisposition::Available
                && let Some(result) = &job.result
            {
                at = Some(at.map_or(result.expires_at, |old| old.min(result.expires_at)));
            }
        }
        Ok(at)
    }

    /// The snapshot of each of a channel's Jobs (`None` once one is gone), and
    /// the next instant at which an available result of theirs may expire,
    /// when the channel must look again.
    pub(crate) fn channel_view<'a>(
        &self,
        jobs: impl IntoIterator<Item = &'a String>,
    ) -> Result<(Vec<Option<JobSnapshot>>, Option<Instant>), Status> {
        let now = Instant::now();
        let mut state = self.lock()?;
        self.reap_locked(&mut state, now);
        let mut recheck_at: Option<Instant> = None;
        let snapshots = jobs
            .into_iter()
            .map(|job_id| {
                let job = state.jobs.get(job_id)?;
                if job.result_disposition == ResultDisposition::Available
                    && let Some(result) = &job.result
                {
                    for instant in [
                        Some(result.expires_at),
                        result.transfer_allowance_deadline,
                        result.receipt_deadline,
                    ]
                    .into_iter()
                    .flatten()
                    .filter(|instant| *instant > now)
                    {
                        recheck_at = Some(recheck_at.map_or(instant, |at| at.min(instant)));
                    }
                }
                Some(job.snapshot(&self.context))
            })
            .collect();
        Ok((snapshots, recheck_at))
    }

    /// The channel sent the Job's settled snapshot, after which the Job may
    /// be reaped.
    pub(crate) fn close_channel_job(&self, job_id: &str) {
        if let Ok(mut state) = self.state.lock() {
            if let Some(job) = state.jobs.get_mut(job_id) {
                job.channel_open = false;
            }
            self.collect_releasable_locked(&mut state);
        }
    }

    /// Give up Jobs of a channel that released them or ended: each
    /// unfinished one is canceled and an available result discarded, as an
    /// owner release does, and none is reported any longer.
    pub(crate) fn release_channel_jobs(self: &Arc<Self>, jobs: Vec<String>) -> Result<(), Status> {
        let launches = {
            let mut state = self.lock()?;
            for job_id in &jobs {
                if let Some(job) = state.jobs.get_mut(job_id) {
                    job.channel_open = false;
                }
            }
            let (launches, _) = self.release_jobs_locked(&mut state, jobs)?;
            self.collect_releasable_locked(&mut state);
            launches
        };
        self.spawn_launches(launches);
        self.state_changed.notify_waiters();
        Ok(())
    }

    /// Notified after every change to a Job.
    pub(crate) fn state_changed(&self) -> &Notify {
        &self.state_changed
    }

    /// Validate and queue a submission of the Job channel `channel`,
    /// returning the new Job's id and the executions to launch.
    fn admit_locked(
        self: &Arc<Self>,
        state: &mut RuntimeState,
        request: &mut SubmitJobRequest,
        descriptors: &mut SubmissionDescriptors,
        channel: u64,
        received_at: Instant,
    ) -> Result<(String, Vec<ExecutionLaunch>), Status> {
        let owner = request
            .owner
            .clone()
            .ok_or_else(|| Status::invalid_argument("owner is required"))?;
        let owner_key = OwnerKey::parse(&owner)?;
        let operation_key = required_id(&request.operation_key, "operation key")?;
        let resolved = self
            .declarations
            .get(operation_key)
            .ok_or_else(|| Status::not_found("unknown operation"))?;
        let declaration = resolved.declaration.clone();
        let local_profile = resolved.local_profile;
        let hdfs_profile = resolved.hdfs_profile;
        if request.function_id.as_deref() != Some(declaration.function_id.as_str()) {
            return Err(Status::failed_precondition(
                "operation declaration identity mismatch",
            ));
        }
        let class = ScheduleClass::from_declaration(&declaration)?;
        validate_owner_for_class(class, &owner_key, request.session.as_ref())?;
        let query_settings = match (
            class,
            declaration.query.as_ref(),
            request.query_settings_json.as_deref(),
        ) {
            (ScheduleClass::Query, Some(query), Some(encoded))
                if encoded.len() <= MAX_QUERY_SETTINGS_SNAPSHOT_BYTES =>
            {
                let settings: QuerySettingsSnapshotV1 = serde_json::from_slice(encoded)
                    .map_err(|_| Status::invalid_argument("Query settings are invalid"))?;
                validate_query_settings_v1(query, &settings).map_err(|_| {
                    Status::failed_precondition("Query settings do not match the declaration")
                })?;
                Some(settings)
            }
            (ScheduleClass::Query, _, _) => {
                return Err(Status::failed_precondition(
                    "Query settings snapshot is required",
                ));
            }
            (_, _, None) => None,
            (_, _, Some(_)) => {
                return Err(Status::invalid_argument(
                    "non-Query Job carries Query settings",
                ));
            }
        };
        self.reconcile_query_resources_locked(state)?;
        let query_weight = if class == ScheduleClass::Query {
            if QueryLimits::from(state.managed_settings) != state.query_resources.effective {
                return Err(Status::failed_precondition("queryResourcePolicyDraining"));
            }
            let usage = self.query_memory.usage();
            if usage.fault {
                self.worker_shutdown.cancel();
                return Err(Status::unavailable("queryResourceAccountingFault"));
            }
            if usage.overcommitted {
                return Err(Status::resource_exhausted("queryMemoryOvercommitted"));
            }
            let weight = self
                .adapter
                .query_execution_weight(
                    operation_key,
                    query_settings.as_ref().expect("validated Query settings"),
                )
                .map_err(|_| Status::invalid_argument("querySettingsInvalid"))?;
            if !(1..=16).contains(&weight) {
                return Err(Status::invalid_argument("queryExecutionWeightInvalid"));
            }
            if state
                .managed_settings
                .query_execution_units
                .is_some_and(|limit| weight > limit)
            {
                return Err(Status::resource_exhausted("queryExecutionBudgetExceeded"));
            }
            weight
        } else {
            0
        };
        let session_id = request
            .session
            .as_ref()
            .and_then(|session| session.session_id.clone());
        let mut session_target_kind = None;
        let candidate_job_id = format!("job-{}", state.next_job);
        let mut reader_plan = None;
        let carries_reader = request
            .source_authority
            .as_ref()
            .and_then(|authority| authority.scope.as_ref())
            .is_some_and(|scope| matches!(scope, source_authority::Scope::ReaderRange(_)));
        if class == ScheduleClass::Open && carries_reader {
            if hdfs_profile.is_none() {
                return Err(Status::failed_precondition(
                    "Reader Open compiled resource profile is absent",
                ));
            }
            // Move the already-decoded bounded native description into its
            // plan. Do not allocate duplicate String/Vec payloads merely to
            // re-decode an authority while constructing the original account.
            let authority = request
                .source_authority
                .take()
                .ok_or_else(|| Status::invalid_argument("Reader source is required"))?;
            let reference = authority
                .source_reference
                .filter(|value| valid_wire_id(value, 96))
                .ok_or_else(|| Status::invalid_argument("source reference is invalid"))?;
            let Some(source_authority::Scope::ReaderRange(_)) = authority.scope else {
                return Err(Status::invalid_argument("Reader source is required"));
            };
            reader_plan = Some(if let Some(prepared) = descriptors.native_open.take() {
                // Move the SAME prior original bootstrap/frame/SHA; do not
                // release future event ownership before ACK/terminal events.
                prepared
                    .bind(
                        &reference,
                        &owner_key.window_id,
                        self.context
                            .worker_epoch
                            .as_deref()
                            .ok_or_else(|| Status::internal("Worker epoch is absent"))?,
                        operation_key,
                        hdfs_profile.ok_or_else(|| {
                            Status::failed_precondition("Reader profile is absent")
                        })?,
                        &candidate_job_id,
                    )
                    .map_err(|_| {
                        Status::failed_precondition("native Reader preparation binding refused")
                    })?
            } else {
                #[cfg(not(test))]
                {
                    return Err(Status::failed_precondition(
                        "native Reader preparation is absent",
                    ));
                }
                #[cfg(test)]
                {
                    let ordinary = CancellationToken::new();
                    crate::source_metadata::Plan::decode(
                        descriptors.source.take().ok_or_else(|| {
                            Status::failed_precondition("Reader metadata descriptor is unavailable")
                        })?,
                        crate::source_metadata::NativeMetadataImport {
                            source_reference: &reference,
                            actual_window: &owner_key.window_id,
                            actual_worker_epoch: self
                                .context
                                .worker_epoch
                                .as_deref()
                                .ok_or_else(|| Status::internal("Worker epoch is absent"))?,
                            actual_operation: operation_key,
                            profile: hdfs_profile.ok_or_else(|| {
                                Status::failed_precondition("Reader profile is absent")
                            })?,
                            actual_job: &candidate_job_id,
                            cancellation: ordinary,
                            shutdown: self.worker_shutdown.clone(),
                        },
                    )?
                }
            });
        }
        if let Some(plan) = &reader_plan
            && (state
                .jobs
                .values()
                .any(|job| job.source_reference.as_deref() == Some(&plan.info.source_reference))
                || state
                    .session_owners
                    .values()
                    .any(|session| session.source.source_reference() == plan.info.source_reference))
        {
            return Err(Status::already_exists("source reference is already owned"));
        }
        let source = if let Some(session_id) = &session_id {
            if request.source_authority.is_some() {
                return Err(Status::invalid_argument(
                    "Session Job carries a new source authority",
                ));
            }
            let source = match state.session_owners.get(session_id) {
                Some(session) if session.window_id != owner_key.window_id => {
                    return Err(Status::permission_denied(
                        "Session belongs to another Window",
                    ));
                }
                Some(session) if !session.claimed => {
                    return Err(Status::failed_precondition(
                        "Session result has not been claimed",
                    ));
                }
                Some(session) => {
                    session_target_kind = Some(session.target_kind.clone());
                    session.source.clone()
                }
                None => return Err(Status::not_found("unknown Session")),
            };
            if request.source_reference.as_deref() != Some(source.source_reference())
                || request.connection_revision.as_deref() != source.connection_revision()
            {
                return Err(Status::failed_precondition(
                    "Session source correlation mismatch",
                ));
            }
            Some(source)
        } else if class == ScheduleClass::Open {
            let native_pregrant = reader_plan
                .as_ref()
                .is_some_and(|plan| plan.native_events.is_some());
            if request.connection_revision.is_some()
                || (!native_pregrant && request.source_reference.is_some())
            {
                return Err(Status::invalid_argument(
                    "Open source correlation must be carried by its authority",
                ));
            }
            if native_pregrant
                && reader_plan.as_ref().is_some_and(|plan| {
                    request.source_reference.as_deref() != Some(plan.info.source_reference.as_str())
                })
            {
                return Err(Status::failed_precondition(
                    "native Open source correlation mismatch",
                ));
            }
            if reader_plan.is_some() {
                None
            } else {
                let source = AdapterSourceAuthority::decode_claimed(
                    request
                        .source_authority
                        .clone()
                        .ok_or_else(|| Status::invalid_argument("Open source is required"))?,
                    descriptors.source.take(),
                )?;
                if state.jobs.values().any(|job| {
                    job.source.as_ref().is_some_and(|existing| {
                        existing.source_reference() == source.source_reference()
                    })
                }) || state
                    .session_owners
                    .values()
                    .any(|session| session.source.source_reference() == source.source_reference())
                {
                    return Err(Status::already_exists("source reference is already owned"));
                }
                Some(source)
            }
        } else {
            if request.source_authority.is_some()
                || request.source_reference.is_some()
                || request.connection_revision.is_some()
            {
                return Err(Status::invalid_argument(
                    "source-free Job carries source authority",
                ));
            }
            None
        };
        if class == ScheduleClass::Query {
            let query = declaration
                .query
                .as_ref()
                .ok_or_else(|| Status::failed_precondition("Query declaration is missing"))?;
            let target_kind = session_target_kind.as_ref().ok_or_else(|| {
                Status::failed_precondition("Query requires an owned Session Revision")
            })?;
            if !query.default_for_owned_session
                || !query
                    .source_binding_kinds
                    .contains(&QuerySourceBindingKindV1::OwnedSessionRevision)
                || !query.accepted_target_kinds.contains(target_kind)
            {
                return Err(Status::failed_precondition(
                    "Query declaration does not match the owned Session target",
                ));
            }
        }
        if source
            .as_ref()
            .is_some_and(|source| !source_allowed_for_declaration(source, &declaration))
            || source.is_none()
                && reader_plan.is_none()
                && declaration.required_authority.iter().any(|authority| {
                    matches!(
                        authority,
                        OperationAuthorityKindV1::LocalFileRead
                            | OperationAuthorityKindV1::LocalDirectoryRead
                            | OperationAuthorityKindV1::RemoteRead
                            | OperationAuthorityKindV1::CapturedCopyRead
                    )
                })
        {
            return Err(Status::permission_denied(
                "source authority does not satisfy the operation declaration",
            ));
        }
        if let Some(policy) = &declaration.local_file_read_lease {
            source
                .as_ref()
                .ok_or_else(|| Status::permission_denied("file read lease source is required"))?
                .validate_file_read_lease_installation(policy)?;
        }
        let process_epoch = self
            .context
            .worker_epoch
            .clone()
            .ok_or_else(|| Status::internal("Worker epoch is absent"))?;
        let (output_authority, publication) = match (class, request.output_authority.clone()) {
            (ScheduleClass::Generate, Some(authority)) => {
                // The parent directory the Host opened and delivered
                // ahead of this Job (ADR-0166).
                let parent = File::from(descriptors.output.take().ok_or_else(|| {
                    Status::failed_precondition("delegated output directory is unavailable")
                })?);
                // A confined Worker writes beneath the parent only under
                // the extension the Host issued for it (ADR-0167).
                let extension = if crate::sandbox::is_confined() {
                    Some(
                        authority
                            .sandbox_extension
                            .as_deref()
                            .and_then(SandboxExtension::consume)
                            .ok_or_else(|| {
                                Status::failed_precondition(
                                    "output directory is not granted to the confined Worker",
                                )
                            })?,
                    )
                } else {
                    None
                };
                let authority = AdapterOutputAuthority::decode(
                    authority,
                    parent,
                    extension,
                    &owner_key.window_id,
                    &owner_key.owner_id,
                    &self.worker_group_id,
                    &process_epoch,
                    &declaration.function_id,
                    &declaration.operation_key,
                )
                .map_err(|_| Status::invalid_argument("Generation output authority is invalid"))?;
                (
                    Some(authority),
                    Some(Arc::new(GenerationPublicationControl::default())),
                )
            }
            (ScheduleClass::Generate, None) => {
                return Err(Status::invalid_argument(
                    "Generation output authority is required",
                ));
            }
            (_, Some(_)) => {
                return Err(Status::invalid_argument(
                    "non-Generation Job carries output authority",
                ));
            }
            (_, None) => (None, None),
        };
        let source_reference = source
            .as_ref()
            .map(|source| source.source_reference().to_owned())
            .or_else(|| {
                reader_plan
                    .as_ref()
                    .map(|plan| plan.info.source_reference.clone())
            });
        let connection_revision = source
            .as_ref()
            .and_then(AdapterSourceAuthority::connection_revision)
            .map(str::to_owned)
            .or_else(|| {
                reader_plan
                    .as_ref()
                    .map(|plan| plan.info.connection_revision.clone())
            });
        if connection_revision
            .as_ref()
            .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
        {
            return Err(Status::permission_denied("Connection Revision is revoked"));
        }
        if class == ScheduleClass::Query
            && state.jobs.values().any(|job| {
                job.class == ScheduleClass::Query && !job.terminal() && job.session_id == session_id
            })
        {
            return Err(Status::already_exists(
                "Session already has an unfinished Query",
            ));
        }
        if class == ScheduleClass::Generate
            && state.jobs.values().any(|job| {
                job.class == ScheduleClass::Generate
                    && !job.terminal()
                    && job.owner_key.window_id == owner_key.window_id
            })
        {
            return Err(Status::already_exists(
                "Window already has an unfinished Generation",
            ));
        }
        let queued = state
            .jobs
            .values()
            .filter(|job| job.state == JobState::Queued)
            .count();
        let queued_for_window = state
            .jobs
            .values()
            .filter(|job| {
                job.state == JobState::Queued && job.owner_key.window_id == owner_key.window_id
            })
            .count();
        if queued >= state.policy.queued_jobs
            || queued_for_window >= state.policy.queued_jobs_per_window
        {
            return Err(Status::resource_exhausted("Job queue is full"));
        }
        let policy = validate_job_policy(request.policy.as_ref())?;
        if policy.document_revision > state.admission_revision {
            return Err(Status::failed_precondition(
                "Job policy revision is not acknowledged",
            ));
        }
        let result_allowance = result_allowance(&declaration, policy.values.result_payload_mib);
        if state.terminal_reservations >= state.policy.unclaimed_results
            || state
                .result_reserved_bytes
                .checked_add(result_allowance)
                .is_none_or(|bytes| bytes > state.policy.unclaimed_result_bytes)
        {
            return Err(Status::resource_exhausted("result pool is full"));
        }
        let job_id = candidate_job_id;
        let next_job = state
            .next_job
            .checked_add(1)
            .ok_or_else(|| Status::resource_exhausted("Job identity exhausted"))?;
        let query_settings_bytes = request
            .query_settings_json
            .as_ref()
            .map_or(0_u64, |encoded| encoded.len() as u64);
        let inline_private_bytes = request.inline_private_json.len() as u64;
        let additional_queued_bytes = if request.staged_input.is_some() {
            query_settings_bytes
        } else {
            inline_private_bytes.saturating_add(query_settings_bytes)
        };
        if state
            .queued_parameter_bytes
            .checked_add(additional_queued_bytes)
            .is_none_or(|bytes| bytes > state.policy.queued_parameter_bytes)
        {
            return Err(Status::resource_exhausted(
                "queued parameter byte capacity is full",
            ));
        }
        let claim = claim_private_request(state, request, &declaration)?;
        let was_staged = claim.staged;
        let parameter_bytes = claim
            .total
            .checked_add(query_settings_bytes)
            .ok_or_else(|| Status::resource_exhausted("queued parameter byte overflow"))?;
        let private_request = claim.bytes;
        let query_memory = if class == ScheduleClass::Query {
            Some(self.query_memory.open(&job_id).map_err(|_| {
                self.worker_shutdown.cancel();
                Status::unavailable("queryResourceAccountingFault")
            })?)
        } else {
            None
        };
        let query_resources =
            (class == ScheduleClass::Query).then(|| state.query_resources.snapshot(query_weight));
        state.next_job = next_job;
        let reader = reader_plan
            .map(|prepared| -> Result<_, Status> {
                let crate::source_metadata::AdmittedPlan {
                    plan,
                    execution,
                    cancellation_control,
                    native_events,
                } = prepared;
                let retirement_group = state
                    .reader_retirements
                    .iter()
                    .position(Option::is_none)
                    .ok_or_else(|| {
                        Status::resource_exhausted("Reader original retirement slots are full")
                    })?;
                execution
                    .prepare_retirements(channel, &plan.info, &self.state_changed)
                    .map_err(hdfs_execution_status)?;
                let control = execution
                    .handle()
                    .reserve_open_control(
                        crate::reader_job::ReaderGate::control_layout()
                            .map_err(hdfs_execution_status)?,
                    )
                    .map_err(hdfs_execution_status)?;
                let gate = crate::reader_job::ReaderGateRef::new(&execution.handle(), control)
                    .map_err(hdfs_execution_status)?;
                let source = execution
                    .take_prepared_retirement(
                        prisena_format_plugin_contract::reader_retirement::Role::SourceRoot,
                    )
                    .map_err(hdfs_execution_status)?;
                let import = execution
                    .take_prepared_retirement(
                        prisena_format_plugin_contract::reader_retirement::Role::OpenImport,
                    )
                    .map_err(hdfs_execution_status)?;
                let native_events = if let Some(seed) = native_events {
                    let (reference, keeper) = seed.into_owners();
                    if !reference.belongs_to(&execution.handle()) {
                        return Err(Status::failed_precondition(
                            "foreign canonical native event original",
                        ));
                    }
                    import
                        .as_ref()
                        .ok_or_else(|| Status::unavailable("native event retirement owner absent"))?
                        .retain_native_events(keeper)
                        .map_err(|(error, keeper)| {
                            std::mem::forget(keeper);
                            hdfs_execution_status(error)
                        })?;
                    Some(reference)
                } else {
                    None
                };
                if let Some(control) = cancellation_control {
                    import
                        .as_ref()
                        .ok_or_else(|| {
                            Status::unavailable("native initial control retirement is absent")
                        })?
                        .retain_initial_cancellation(control)
                        .map_err(hdfs_execution_status)?;
                }
                state.reader_retirements[retirement_group] =
                    Some(retirement_group::RetirementGroup {
                        channel,
                        source,
                        import,
                        format: None,
                        format_reserved: true,
                    });
                self.retirement_pending.store(true, Ordering::Release);
                Ok(crate::reader_job::ReaderJob {
                    retirement_group,
                    plan: Some(plan),
                    execution,
                    gate: Some(gate),
                    native_events,
                    readiness: None,
                    readiness_payment: None,
                })
            })
            .transpose()?;
        // Native custody is already on the original import-retirement actor.
        // Only now clone the SAME actual Job token; early admission failures
        // cannot strand its outside keeper behind a temporary scheduler alias.
        let cancellation = reader
            .as_ref()
            .map(|reader| reader.execution.prejob_cancellation())
            .unwrap_or_else(|| CancellationToken::new().into());
        state.terminal_reservations += 1;
        state.result_reserved_bytes += result_allowance;
        state.queued_parameter_bytes += if was_staged {
            query_settings_bytes
        } else {
            parameter_bytes
        };
        let admission_policy_revision = worker_policy_revision_v1(state.admission_revision);
        state
            .jobs
            .insert(
                job_id.clone(),
                JobRecord {
                    raw_request: None,
                    id: job_id.clone(),
                    owner,
                    owner_key,
                    worker_group_id: self.worker_group_id.clone(),
                    process_epoch,
                    admission_policy_revision,
                    target_kind: declaration
                        .opened_target_kind
                        .clone()
                        .or(session_target_kind),
                    session_id,
                    source_reference,
                    connection_revision,
                    source,
                    output_authority,
                    publication,
                    capture: (class == ScheduleClass::Query)
                        .then(|| Arc::new(RunCaptureControl::default())),
                    credential_generation: None,
                    declaration,
                    class,
                    private_request: Some(private_request),
                    query_settings,
                    query_resources,
                    query_memory,
                    local_profile,
                    local_execution: None,
                    reader,
                    units_reserved: false,
                    parameter_bytes,
                    result_reservation: result_allowance,
                    policy,
                    state: JobState::Queued,
                    result_disposition: ResultDisposition::Unspecified,
                    progress: None,
                    pending_progress: None,
                    progress_updated_at: None,
                    progress_flush_scheduled: false,
                    failure: None,
                    result: None,
                    credential_request: None,
                    credential: None,
                    cancellation,
                    cancel_cause: None,
                    slot_reserved: false,
                    terminal_reserved: true,
                    owner_released: false,
                    channel,
                    channel_open: true,
                    reader_range_attempted: false,
                    terminal_at: None,
                    received_at,
                    execution_micros: None,
                    finalization_micros: None,
                    phase_timing: WorkerJobTiming::default(),
                    diagnostic_admission_generation: self
                        .diagnostics
                        .get()
                        .map_or(0, |s| s.generation()),
                    diagnostic_peak: None,
                    diagnostic_cohort_peak: None,
                    diagnostic_queue: self.diagnostics.get().and_then(|s| {
                        s.deferred_scope_begin(
                            job_id
                                .strip_prefix("job-")
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(0),
                            prisena_format_plugin_contract::worker_diagnostics::Stage::Queue,
                            false,
                        )
                    }),
                    diagnostic_reasons: 0,
                    native_last_snapshot: None,
                    native_execution: None,
                    native_failure: None,
                    _native_metadata_payment: None,
                    _native_dto_payment: None,
                },
            )
            .map_err(|_| Status::internal("original Job storage binding refused"))?;
        state.queue.push_back(job_id.clone());
        let launches = self.select_launches_locked(state)?;
        Ok((job_id, launches))
    }

    pub(crate) fn cancel(
        self: &Arc<Self>,
        request: CancelJobRequest,
    ) -> Result<ControlAck, Status> {
        required_id(&request.cancellation_nonce, "cancellation nonce")?;
        let job_id = request
            .job
            .and_then(|job| job.job_id)
            .ok_or_else(|| Status::invalid_argument("Job is required for cancel"))?;
        let launches = {
            let mut state = self.lock()?;
            self.reap_locked(&mut state, Instant::now());
            let Some(job) = state.jobs.get_mut(&job_id) else {
                return Ok(ack(AckDisposition::NotFound, "job"));
            };
            if job.terminal() {
                return Ok(ack(AckDisposition::AlreadyApplied, "terminal"));
            }
            if !job.declaration.cancellable {
                return Err(Status::failed_precondition("Job is not cancellable"));
            }
            if job.state == JobState::Canceling {
                return Ok(ack(AckDisposition::AlreadyApplied, "canceling"));
            }
            // A Query that already kept its Results and its runtime metrics
            // capture has nothing left a cancel could stop: the cancel is
            // too late, as for a Generation that published (ADR-0180
            // decision 11). Otherwise the capture is fenced first, so the
            // Run cannot keep it after this cancel.
            if job.capture.as_ref().is_some_and(|capture| !capture.fence()) {
                return Ok(ack(AckDisposition::AlreadyApplied, "kept"));
            }
            if let Some(publication) = &job.publication {
                match publication.install_fence() {
                    PublicationFenceOutcome::Installed | PublicationFenceOutcome::AlreadyFenced => {
                    }
                    PublicationFenceOutcome::PublicationWon => {
                        return Ok(ack(AckDisposition::AlreadyApplied, "published"));
                    }
                    PublicationFenceOutcome::Invalid => {
                        self.worker_shutdown.cancel();
                        return Err(Status::unavailable(
                            "Generation publication state is invalid",
                        ));
                    }
                }
            }
            let active_execution = job.state == JobState::Running;
            let cancel_drain = Duration::from_secs(job.policy.values.cancel_drain_seconds);
            job.cancel_native_owner();
            job.cancel_cause = Some(CancelCause::Requested);
            job.state = JobState::Canceling;
            job.credential_request = None;
            if !active_execution {
                self.finish_canceled_locked(&mut state, &job_id);
            } else {
                self.spawn_cancel_deadline(job_id.clone(), cancel_drain);
            }
            let launches = self.select_launches_locked(&mut state)?;
            (ack(AckDisposition::Fenced, "job"), launches)
        };
        self.spawn_launches(launches.1);
        self.state_changed.notify_waiters();
        Ok(launches.0)
    }

    pub(crate) fn supply_credentials(
        self: &Arc<Self>,
        request: SupplyCredentialsRequest,
    ) -> Result<ControlAck, Status> {
        let (acknowledgement, launch) = {
            let mut state = self.lock()?;
            self.reap_locked(&mut state, Instant::now());
            let job_id = request
                .job
                .as_ref()
                .and_then(|job| job.job_id.as_deref())
                .ok_or_else(|| Status::invalid_argument("Job id is required"))?;
            let job = state
                .jobs
                .get(job_id)
                .ok_or_else(|| Status::not_found("unknown Job"))?;
            if job.state != JobState::AwaitingCredentials {
                return Ok(ack(AckDisposition::AlreadyApplied, "credentials"));
            }
            let expected = job
                .credential_request
                .as_ref()
                .ok_or_else(|| Status::internal("credential request is absent"))?;
            if request.readiness_nonce != expected.readiness_nonce
                || request.source_reference != expected.source_reference
                || request.connection_revision != expected.connection_revision
            {
                return Err(Status::failed_precondition(
                    "credential readiness correlation mismatch",
                ));
            }
            if job
                .connection_revision
                .as_ref()
                .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
            {
                self.finish_failure_locked(
                    &mut state,
                    job_id,
                    AdapterFailure::new("connectionRevisionRevoked", "source"),
                );
                let launches = self.select_launches_locked(&mut state)?;
                drop(state);
                self.spawn_launches(launches);
                self.state_changed.notify_waiters();
                return Ok(ack(AckDisposition::Fenced, "credentials"));
            }
            match CredentialAvailability::try_from(request.availability)
                .ok()
                .filter(|availability| *availability != CredentialAvailability::Unspecified)
                .ok_or_else(|| Status::invalid_argument("credential availability is required"))?
            {
                CredentialAvailability::Unavailable => {
                    if request.material.is_some() {
                        return Err(Status::invalid_argument(
                            "unavailable credentials carry material",
                        ));
                    }
                    self.finish_failure_locked(
                        &mut state,
                        job_id,
                        AdapterFailure::new("credentialUnavailable", "credential"),
                    );
                    let launches = self.select_launches_locked(&mut state)?;
                    drop(state);
                    self.spawn_launches(launches);
                    self.state_changed.notify_waiters();
                    return Ok(ack(AckDisposition::Unavailable, "credentials"));
                }
                CredentialAvailability::Available => {}
                CredentialAvailability::Unspecified => unreachable!(),
            }
            let generation =
                required_id(&request.credential_generation, "credential generation")?.to_owned();
            if state
                .jobs
                .values()
                .any(|job| job.credential_generation.as_deref() == Some(generation.as_str()))
            {
                return Err(Status::already_exists(
                    "credential generation was already consumed",
                ));
            }
            let credential = decode_credential(
                &generation,
                request
                    .material
                    .ok_or_else(|| Status::invalid_argument("credential material is required"))?,
                (self.unix_clock)(),
            )?;
            let job = state
                .jobs
                .get_mut(job_id)
                .ok_or_else(|| Status::not_found("unknown Job"))?;
            job.credential = Some(credential);
            job.credential_generation = Some(generation);
            job.credential_request = None;
            job.state = JobState::Running;
            let launch = take_execution_locked(&mut state, job_id)?;
            (ack(AckDisposition::Installed, "credentials"), launch)
        };
        self.spawn_execution(launch);
        self.state_changed.notify_waiters();
        Ok(acknowledgement)
    }

    #[cfg(test)]
    pub(crate) fn result_reference(
        &self,
        reference: &ResultReference,
    ) -> Result<SharedResultBytes, Status> {
        self.result_object(reference, ResultObject::Results)
    }

    /// Begin one transfer of `object` under the current call policy, as a
    /// test fetches it.
    #[cfg(test)]
    pub(crate) fn result_object(
        &self,
        reference: &ResultReference,
        object: ResultObject,
    ) -> Result<SharedResultBytes, Status> {
        let policy = {
            let state = self.lock()?;
            AcceptedCallPolicy {
                document_revision: state.admission_revision,
                values: state.managed_settings.call_policy(),
            }
        };
        self.result_object_with_accepted_policy(reference, policy, object)
    }

    #[cfg(test)]
    pub(crate) fn result_reference_with_policy(
        &self,
        reference: &ResultReference,
        policy: Option<&CallPolicySnapshot>,
    ) -> Result<SharedResultBytes, Status> {
        self.result_object_with_policy(reference, policy, ResultObject::Results)
    }

    /// Begin one transfer of a result's `object`. The Results object may be
    /// fetched again while the result is available; each evidence chunk is
    /// served once, in order, after a completed transfer of the Results
    /// object (ADR-0181). A repeated, out-of-order or out-of-range chunk, or
    /// one asked for after the result expired or was released, is refused
    /// as a failed precondition.
    pub(crate) fn result_object_with_policy(
        &self,
        reference: &ResultReference,
        policy: Option<&CallPolicySnapshot>,
        object: ResultObject,
    ) -> Result<SharedResultBytes, Status> {
        self.result_object_with_accepted_policy(reference, validate_call_policy(policy)?, object)
    }

    fn result_object_with_accepted_policy(
        &self,
        reference: &ResultReference,
        policy: AcceptedCallPolicy,
        object: ResultObject,
    ) -> Result<SharedResultBytes, Status> {
        let job_id = reference
            .job
            .as_ref()
            .and_then(|job| job.job_id.as_deref())
            .ok_or_else(|| Status::invalid_argument("result Job id is required"))?;
        let result_id = required_id(&reference.result_id, "result id")?;
        let mut state = self.lock()?;
        if state.shutting_down {
            return Err(Status::unavailable("Worker is shutting down"));
        }
        if policy.document_revision > state.admission_revision {
            return Err(Status::failed_precondition(
                "Call policy revision is not acknowledged",
            ));
        }
        let now = Instant::now();
        self.reap_locked(&mut state, now);
        let transfer_allowance = policy
            .values
            .transfer_timeout_seconds
            .checked_add(policy.values.control_timeout_seconds)
            .map(Duration::from_secs)
            .ok_or_else(|| Status::invalid_argument("Call policy allowance overflows"))?;
        let job = state
            .jobs
            .get_mut(job_id)
            .ok_or_else(|| Status::not_found("unknown Job"))?;
        if job.result_disposition != ResultDisposition::Available {
            return Err(Status::failed_precondition("result is not available"));
        }
        let result = job
            .result
            .as_mut()
            .filter(|result| result.result_id == result_id)
            .ok_or_else(|| Status::not_found("unknown result"))?;
        if now >= result.expires_at {
            return Err(Status::failed_precondition(
                "new result transfer window expired",
            ));
        }
        let deadline = result
            .transfer_allowance_deadline
            .get_or_insert(result.expires_at + transfer_allowance);
        result
            .receipt_allowance
            .get_or_insert(Duration::from_secs(policy.values.control_timeout_seconds));
        if now >= *deadline {
            return Err(Status::failed_precondition(
                "result transfer allowance expired",
            ));
        }
        if !result_reference_matches(result, reference) {
            return Err(Status::failed_precondition("result identity mismatch"));
        }
        // Everything is checked before the transfer is counted; serving a
        // chunk then consumes its ordinal.
        let bytes = match object {
            ResultObject::Results => result
                .bytes
                .as_ref()
                .cloned()
                .ok_or_else(|| Status::failed_precondition("result bytes were released"))?,
            ResultObject::EvidenceChunk(ordinal) => {
                let evidence = result
                    .evidence
                    .as_ref()
                    .ok_or_else(|| Status::failed_precondition("result has no evidence segment"))?;
                if ordinal >= evidence.reference.chunks {
                    return Err(Status::failed_precondition(
                        "evidence chunk is out of range",
                    ));
                }
                if ordinal < evidence.next_chunk {
                    return Err(Status::failed_precondition(
                        "evidence chunk was already fetched",
                    ));
                }
                if ordinal > evidence.next_chunk {
                    return Err(Status::failed_precondition(
                        "evidence chunks are fetched in order",
                    ));
                }
                if !result.results_fetched {
                    return Err(Status::failed_precondition(
                        "the Results object is fetched first",
                    ));
                }
                evidence
                    .staged
                    .as_ref()
                    .and_then(|segment| segment.chunk(ordinal))
                    .map(SharedResultBytes::Bytes)
                    .ok_or_else(|| Status::failed_precondition("evidence was released"))?
            }
        };
        let transfers = result
            .transfers
            .checked_add(1)
            .ok_or_else(|| Status::resource_exhausted("result transfer count overflow"))?;
        if result.transfers == 0 {
            result.receipt_deadline = None;
            result.transfer_completed = false;
        }
        result.transfers = transfers;
        if let (ResultObject::EvidenceChunk(_), Some(evidence)) = (object, result.evidence.as_mut())
        {
            evidence.next_chunk += 1;
        }
        Ok(bytes)
    }

    pub(crate) fn finish_result_transfer(
        &self,
        job_id: &str,
        result_id: &str,
        object: ResultObject,
        completed: bool,
    ) {
        if let Ok(mut state) = self.state.lock() {
            let mut released = 0;
            let mut terminal_released = false;
            if let Some(job) = state.jobs.get_mut(job_id)
                && let Some(result) = job.result.as_mut()
                && result.result_id == result_id
            {
                result.transfer_completed |= completed;
                result.results_fetched |= completed && object == ResultObject::Results;
                result.transfers = result.transfers.saturating_sub(1);
                if result.transfers == 0 && Instant::now() >= result.expires_at {
                    let receipt_deadline = if result.transfer_completed {
                        Instant::now()
                            + result
                                .receipt_allowance
                                .unwrap_or_else(|| Duration::from_secs(MAX_CONTROL_TIMEOUT_SECONDS))
                    } else {
                        Instant::now()
                    };
                    result.receipt_deadline = Some(
                        result
                            .transfer_allowance_deadline
                            .map_or(receipt_deadline, |absolute| absolute.min(receipt_deadline)),
                    );
                }
                let idle = result.transfers == 0;
                if idle
                    && matches!(
                        job.result_disposition,
                        ResultDisposition::Claimed
                            | ResultDisposition::Discarded
                            | ResultDisposition::Expired
                    )
                {
                    released = job.release_result_bytes();
                }
                if idle && job.owner_released && job.terminal_reserved {
                    job.terminal_reserved = false;
                    terminal_released = true;
                }
            }
            state.result_reserved_bytes = state.result_reserved_bytes.saturating_sub(released);
            if terminal_released {
                state.terminal_reservations = state.terminal_reservations.saturating_sub(1);
            }
            self.reap_locked(&mut state, Instant::now());
            self.collect_releasable_locked(&mut state);
        }
        self.state_changed.notify_waiters();
    }

    pub(crate) fn acknowledge_result(
        &self,
        mut reference: ResultReference,
    ) -> Result<ControlAck, Status> {
        self.attach_current_call_policy(&mut reference)?;
        let acknowledgement = self.change_result_disposition(reference, true);
        self.state_changed.notify_waiters();
        acknowledgement
    }

    pub(crate) fn discard_result(
        &self,
        mut reference: ResultReference,
    ) -> Result<ControlAck, Status> {
        self.attach_current_call_policy(&mut reference)?;
        let acknowledgement = self.change_result_disposition(reference, false);
        self.state_changed.notify_waiters();
        acknowledgement
    }

    fn attach_current_call_policy(&self, reference: &mut ResultReference) -> Result<(), Status> {
        if reference.call_policy.is_some() {
            return Ok(());
        }
        let state = self.lock()?;
        reference.call_policy = Some(CallPolicySnapshot {
            settings_revision: Some(worker_policy_revision_v1(state.admission_revision)),
            policy_schema_sha256: Some(worker_job_policy_schema_sha256_v1().0),
            values: encode_worker_call_policy_v1(state.managed_settings.call_policy()),
        });
        Ok(())
    }

    fn release_jobs_locked(
        self: &Arc<Self>,
        state: &mut RuntimeState,
        jobs: Vec<String>,
    ) -> Result<(Vec<ExecutionLaunch>, bool), Status> {
        let mut orphan_released = false;
        for job_id in jobs {
            if let Some(job) = state.jobs.get_mut(&job_id)
                && job.native_store_event_original().is_some()
            {
                native_controls::fence_native_management(job, CancelCause::Released);
                continue;
            }
            if state.jobs.get(&job_id).is_some_and(JobRecord::terminal) {
                orphan_released |= self.discard_for_release_locked(state, &job_id);
            } else {
                self.cancel_for_release_locked(state, &job_id);
            }
        }
        Ok((self.select_launches_locked(state)?, orphan_released))
    }

    pub(crate) fn release_session(
        self: &Arc<Self>,
        owner: OwnerReference,
        session: SessionReference,
    ) -> Result<ControlAck, Status> {
        let session_id = required_id(&session.session_id, "session id")?.to_owned();
        let owner_key = OwnerKey::parse(&owner)?;
        if owner_key.kind != OwnerKind::Session || owner_key.owner_id != session_id {
            return Err(Status::failed_precondition(
                "Session release owner does not match the Session",
            ));
        }
        let launches = {
            let mut state = self.lock()?;
            if state.shutting_down {
                return Err(Status::unavailable("Worker is shutting down"));
            }
            let mut native = false;
            for job in state.jobs.values_mut() {
                if native_controls::native_owner_matches(job, &owner_key) {
                    native_controls::fence_native_management(job, CancelCause::Released);
                    native = true;
                }
            }
            if native {
                // Logical owner fence only. The existing raw role supplies the
                // actual consuming SDK/drain receipt on its original Job route.
                drop(state);
                self.state_changed.notify_waiters();
                return Ok(ack(AckDisposition::Released, "session"));
            }
            if state
                .session_owners
                .get(&session_id)
                .is_none_or(|session| session.window_id != owner_key.window_id)
            {
                return Ok(ack(AckDisposition::NotFound, "session"));
            }
            if let Some(session) = state.session_owners.remove(&session_id) {
                session.source.release();
            }
            let jobs = state
                .jobs
                .values()
                .filter(|job| job.native_store_event_original().is_none())
                .filter(|job| {
                    job.session_id.as_deref() == Some(session_id.as_str())
                        || job.result.as_ref().is_some_and(|result| {
                            result.published_session_id.as_deref() == Some(session_id.as_str())
                        })
                })
                .map(|job| job.id.clone())
                .collect::<Vec<_>>();
            let (launches, orphan_released) = self.release_jobs_locked(&mut state, jobs)?;
            if !orphan_released {
                self.reserve_cleanup_locked(&state)?;
                self.spawn_session_release_reserved(session_id.clone());
            }
            launches
        };
        self.spawn_launches(launches);
        self.state_changed.notify_waiters();
        Ok(ack(AckDisposition::Released, "session"))
    }

    pub(crate) fn release_owner(
        self: &Arc<Self>,
        owner: OwnerReference,
    ) -> Result<ControlAck, Status> {
        let owner_key = OwnerKey::parse(&owner)?;
        let launches = {
            let mut state = self.lock()?;
            if state.shutting_down {
                return Err(Status::unavailable("Worker is shutting down"));
            }
            let process_release = owner_key.kind == OwnerKind::Process;
            let native_match = state
                .jobs
                .values()
                .any(|job| native_controls::native_owner_matches(job, &owner_key));
            let ordinary_match = state.jobs.values().any(|job| {
                job.native_store_event_original().is_none()
                    && (if process_release {
                        job.owner_key.window_id == owner_key.window_id
                    } else {
                        job.owner_key == owner_key
                    })
            }) || state.session_owners.iter().any(|(id, session)| {
                session.window_id == owner_key.window_id
                    && (process_release
                        || owner_key.kind == OwnerKind::Session && id == &owner_key.owner_id)
            });
            for job in state.jobs.values_mut() {
                if native_controls::native_owner_matches(job, &owner_key) {
                    native_controls::fence_native_management(job, CancelCause::Released);
                }
            }
            if process_release {
                for turns in &mut state.window_turns {
                    turns.release_window(&owner_key.window_id);
                }
                state.session_owners.retain(|_, session| {
                    let retain = session.window_id != owner_key.window_id;
                    if !retain {
                        session.source.release();
                    }
                    retain
                });
            } else if owner_key.kind == OwnerKind::Session
                && let Some(session) = state.session_owners.remove(&owner_key.owner_id)
            {
                session.source.release();
            }
            let jobs = state
                .jobs
                .values()
                .filter(|job| job.native_store_event_original().is_none())
                .filter(|job| {
                    if process_release {
                        job.owner_key.window_id == owner_key.window_id
                    } else {
                        job.owner_key == owner_key
                    }
                })
                .map(|job| job.id.clone())
                .collect::<Vec<_>>();
            let launches = self.release_jobs_locked(&mut state, jobs)?.0;
            // A native-only owner uses no ordinary cleanup Task. Unknown
            // ordinary owners retain their existing idempotent callback.
            if !native_match || ordinary_match {
                self.reserve_cleanup_locked(&state)?;
                self.spawn_owner_release_reserved(owner.clone());
            }
            launches
        };
        self.spawn_launches(launches);
        self.state_changed.notify_waiters();
        Ok(ack(AckDisposition::Released, "owner"))
    }

    pub(crate) fn revoke_connection_revision(
        self: &Arc<Self>,
        request: RevokeConnectionRevisionRequest,
    ) -> Result<ControlAck, Status> {
        let revision = required_id(&request.connection_revision, "Connection Revision")?.to_owned();
        let nonce = required_id(&request.revocation_nonce, "revocation nonce")?.to_owned();
        let (already_applied, launches, cancel_deadlines) = {
            let mut state = self.lock()?;
            if state.shutting_down {
                return Err(Status::unavailable("Worker is shutting down"));
            }
            let already_applied = state.revoked_connection_revisions.contains(&revision);
            if !already_applied
                && state.revoked_connection_revisions.len() >= MAX_REVOKED_CONNECTION_REVISIONS
            {
                self.worker_shutdown.cancel();
                return Err(Status::resource_exhausted(
                    "Connection Revision fence capacity is exhausted",
                ));
            }
            state.revoked_connection_revisions.insert(revision.clone());
            for job in state.jobs.values_mut() {
                if job.native_store_event_original().is_some()
                    && job.connection_revision.as_deref() == Some(revision.as_str())
                {
                    native_controls::fence_native_management(job, CancelCause::Revoked);
                }
            }
            for session in state.session_owners.values() {
                if session.source.connection_revision() == Some(revision.as_str()) {
                    session.source.install_revocation();
                }
            }
            let matching = state
                .jobs
                .values()
                .filter(|job| {
                    job.native_store_event_original().is_none()
                        && job.connection_revision.as_deref() == Some(revision.as_str())
                })
                .map(|job| job.id.clone())
                .collect::<Vec<_>>();
            let mut cancel_deadlines = Vec::new();
            let mut released_result_bytes = 0u64;
            for job_id in matching {
                let Some(job) = state.jobs.get_mut(&job_id) else {
                    continue;
                };
                if let Some(source) = &job.source {
                    source.install_revocation();
                }
                if job.terminal() {
                    if job.result_disposition == ResultDisposition::Available {
                        job.result_disposition = ResultDisposition::Discarded;
                        if job
                            .result
                            .as_ref()
                            .is_some_and(|result| result.transfers == 0)
                        {
                            released_result_bytes =
                                released_result_bytes.saturating_add(job.release_result_bytes());
                        }
                    }
                    continue;
                }
                let running = matches!(job.state, JobState::Running | JobState::Canceling);
                job.cancel_native_owner();
                job.credential_request = None;
                if job.cancel_cause != Some(CancelCause::Released) {
                    job.cancel_cause = Some(CancelCause::Revoked);
                }
                if running {
                    job.state = JobState::Canceling;
                    cancel_deadlines.push((
                        job_id.clone(),
                        Duration::from_secs(job.policy.values.cancel_drain_seconds),
                    ));
                } else {
                    self.finish_failure_locked(
                        &mut state,
                        &job_id,
                        AdapterFailure::new("connectionRevisionRevoked", "source"),
                    );
                }
            }
            state.result_reserved_bytes = state
                .result_reserved_bytes
                .saturating_sub(released_result_bytes);
            let orphan_jobs = state
                .jobs
                .iter()
                .filter(|(_, job)| job.native_store_event_original().is_none())
                .filter(|(_, job)| {
                    job.connection_revision.as_deref() == Some(revision.as_str())
                        && job.result_disposition == ResultDisposition::Discarded
                })
                .map(|(job_id, _)| job_id.clone())
                .collect::<Vec<_>>();
            for job_id in orphan_jobs {
                self.release_orphan_session_locked(&mut state, &job_id);
            }
            let launches = self.select_launches_locked(&mut state)?;
            (already_applied, launches, cancel_deadlines)
        };
        for (job_id, timeout) in cancel_deadlines {
            self.spawn_cancel_deadline(job_id, timeout);
        }
        self.spawn_launches(launches);
        let adapter = Arc::clone(&self.adapter);
        let adapter_revision = revision.clone();
        let installed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            adapter.revoke_connection_revision(&adapter_revision)
        }))
        .ok()
        .and_then(Result::ok)
        .is_some();
        if !installed {
            self.worker_shutdown.cancel();
            return Err(Status::unavailable(
                "adapter could not install the Connection Revision fence",
            ));
        }
        self.state_changed.notify_waiters();
        Ok(ack(
            if already_applied {
                AckDisposition::AlreadyApplied
            } else {
                AckDisposition::Installed
            },
            nonce,
        ))
    }

    pub(crate) fn apply_policy(
        self: &Arc<Self>,
        request: ApplyAdmissionPolicyRequest,
    ) -> Result<ApplyAdmissionPolicyReply, Status> {
        let revision_text = required_id(&request.policy_revision, "policy revision")?.to_owned();
        let revision = parse_worker_policy_revision_v1(&revision_text)
            .ok_or_else(|| Status::invalid_argument("policy revision is invalid"))?;
        let settings = decode_worker_job_settings_v1(&request.values)
            .map_err(|_| Status::invalid_argument("admission policy values are invalid"))?;
        let (reply, launches) = {
            let mut state = self.lock()?;
            if revision < state.admission_revision {
                return Err(Status::failed_precondition(
                    "admission policy revision is stale",
                ));
            }
            let disposition = if revision == state.admission_revision {
                if settings != state.managed_settings {
                    return Err(Status::failed_precondition(
                        "admission policy revision changed values",
                    ));
                }
                AckDisposition::AlreadyApplied
            } else {
                let mut policy = state.policy.clone();
                policy.apply_decoded_settings(settings);
                if state.policy.query_concurrency != policy.query_concurrency {
                    state.query_resources.protected = None;
                }
                if QueryLimits::from(state.managed_settings) != QueryLimits::from(settings)
                    && QueryLimits::from(settings) == state.query_resources.effective
                {
                    state.query_resources.protected = None;
                }
                state.policy = policy;
                // A lowered limit evicts nothing staged; later segments are
                // admitted against it.
                self.staged_evidence
                    .set_limit(state.policy.staged_evidence_bytes);
                state.managed_settings = settings;
                state.admission_revision = revision;
                AckDisposition::Accepted
            };
            self.reconcile_query_resources_locked(&mut state)?;
            state.query_resource_reading_sequence = state
                .query_resource_reading_sequence
                .checked_add(1)
                .ok_or_else(|| {
                    self.worker_shutdown.cancel();
                    Status::unavailable("queryResourceAccountingFault")
                })?;
            let reply = ApplyAdmissionPolicyReply {
                acknowledgement: Some(ack(disposition, revision_text.clone())),
                resources: Some(self.resource_report_locked(&state, revision_text.clone())),
            };
            let launches = self.select_launches_locked(&mut state)?;
            (reply, launches)
        };
        self.spawn_launches(launches);
        self.state_changed.notify_waiters();
        Ok(reply)
    }

    #[cfg(test)]
    pub(crate) fn project_retained(
        self: &Arc<Self>,
        request: ProjectRetainedRequest,
    ) -> Result<AdapterPayload, Status> {
        self.project_retained_with_cancellation(request, CancellationToken::new())
    }

    pub(crate) fn projection_call_cancellation(
        &self,
        request: &ProjectRetainedRequest,
    ) -> Result<crate::retained_current::ProjectionCancellation, Status> {
        let state = self.lock()?;
        let session_id = request
            .session
            .as_ref()
            .and_then(|s| s.session_id.as_deref())
            .unwrap_or_default();
        let Some(session) = state.session_owners.get(session_id).filter(|s| s.claimed) else {
            return Err(Status::not_found("unknown Session"));
        };
        if session.source.is_reader_range() {
            let actual = crate::retained_current::ActualCurrent {
                worker_epoch: self.context.worker_epoch.as_deref().ok_or_else(|| {
                    Status::failed_precondition("native Worker epoch unavailable")
                })?,
                connection_epoch: self.context.connection_epoch,
                window: &session.window_id,
                session: session_id,
                operation: request.operation_key.as_deref().unwrap_or_default(),
            };
            state
                .native_currents
                .cancellation_for_callback(
                    actual,
                    request.transfer_id.as_deref().unwrap_or_default(),
                )
                .map_err(|_| {
                    Status::failed_precondition("native cancellation original unavailable")
                })
        } else {
            Ok(CancellationToken::new().into())
        }
    }

    pub(crate) fn project_retained_with_cancellation(
        self: &Arc<Self>,
        request: ProjectRetainedRequest,
        cancellation: impl Into<crate::retained_current::ProjectionCancellation>,
    ) -> Result<AdapterPayload, Status> {
        let cancellation = cancellation.into();
        let session_id = request
            .session
            .as_ref()
            .and_then(|session| session.session_id.as_deref())
            .ok_or_else(|| Status::invalid_argument("session id is required"))?
            .to_owned();
        let operation_key = required_id(&request.operation_key, "operation key")?.to_owned();
        let declaration = self
            .declarations
            .get(&operation_key)
            .map(|resolved| &resolved.declaration)
            .filter(|declaration| declaration.class == OperationClassV1::RetainedProjection)
            .cloned()
            .ok_or_else(|| Status::failed_precondition("operation is not a retained projection"))?;
        if (request.staged_input.is_some() && !request.inline_private_json.is_empty())
            || request.inline_private_json.len() > declaration.max_request_bytes as usize
        {
            return Err(Status::invalid_argument("invalid projection request"));
        }
        let (private_request, memory_owner, reader_retained) = {
            let mut state = self.lock()?;
            if state.shutting_down {
                return Err(Status::unavailable("Worker is shutting down"));
            }
            if state
                .session_owners
                .get(&session_id)
                .is_none_or(|session| !session.claimed)
            {
                return Err(Status::not_found("unknown Session"));
            }
            let reader_retained = state
                .session_owners
                .get(&session_id)
                .is_some_and(|session| session.source.is_reader_range());
            if !reader_retained
                && state.retained_projection_active >= state.policy.retained_projection_concurrency
            {
                return Err(Status::resource_exhausted(
                    "retained projection capacity is full",
                ));
            }
            let private_request = if let Some(reference) = request.staged_input.as_ref() {
                let claim = claim_staged_input(
                    &mut state,
                    reference,
                    declaration.max_request_bytes as usize,
                )?;
                state.queued_parameter_bytes =
                    state.queued_parameter_bytes.saturating_sub(claim.total);
                claim.bytes
            } else {
                request.inline_private_json
            };

            let memory_owner = if reader_retained {
                let RuntimeState {
                    session_owners,
                    native_currents,
                    ..
                } = &mut *state;
                let session = session_owners
                    .get(&session_id)
                    .ok_or_else(|| Status::not_found("unknown Session"))?;
                let actual = crate::retained_current::ActualCurrent {
                    worker_epoch: self.context.worker_epoch.as_deref().ok_or_else(|| {
                        Status::failed_precondition("native current Worker is invalid")
                    })?,
                    connection_epoch: self.context.connection_epoch,
                    window: &session.window_id,
                    session: &session_id,
                    operation: &operation_key,
                };
                native_currents
                    .claim_for_callback(
                        actual,
                        request.transfer_id.as_deref().unwrap_or_default(),
                        cancellation,
                    )
                    .map_err(|_| {
                        Status::failed_precondition("native current is not raw-validated")
                    })?
            } else {
                let crate::retained_current::ProjectionCancellation::Ordinary(cancellation) =
                    cancellation
                else {
                    return Err(Status::failed_precondition("foreign native cancellation"));
                };
                let owner = self
                    .payload_memory
                    .open(cancellation)
                    .map_err(projection_memory_status)?;
                state.retained_projection_active += 1;
                owner
            };
            (private_request, memory_owner, reader_retained)
        };
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let hdfs_session = if reader_retained {
                Some(
                    crate::RetainedHdfsProjection::for_actual_retained_session(
                        &session_id,
                        memory_owner.context(),
                    )
                    .map_err(|_| AdapterFailure::new("readerAuthorityEnded", "projection"))?,
                )
            } else {
                None
            };
            self.adapter.project_retained(RetainedProjectionRequest {
                operation_key,
                session_id,
                private_request,
                memory: Some(memory_owner.context()),
                hdfs_session,
                native_base: None,
            })
        }))
        .unwrap_or_else(|_| Err(AdapterFailure::new("adapterPanic", "projection")));
        let payload_identity = outcome.as_ref().map_or(Ok(()), |result| {
            result
                .private_result
                .validate_current_projection(&memory_owner.context())
        });
        let final_checkpoint = if reader_retained {
            memory_owner.context().checkpoint()
        } else {
            Ok(())
        };
        // The actual native callback has ended. No escaped context may grow
        // while runtime validation/framing retains its already paid values.
        drop(memory_owner);
        let mut state = self.lock()?;
        state.retained_projection_active = state
            .retained_projection_active
            .checked_sub(1)
            .ok_or_else(|| Status::unavailable("retained projection active accounting fault"))?;
        drop(state);
        self.state_changed.notify_waiters();
        final_checkpoint.map_err(projection_memory_status)?;
        payload_identity.map_err(projection_memory_status)?;
        let result = outcome.map_err(adapter_status)?;
        if result.published_session_id.is_some() {
            self.worker_shutdown.cancel();
            return Err(Status::failed_precondition(
                "retained projection published a Session",
            ));
        }
        if result.private_result.len() > declaration.max_response_bytes as usize {
            return Err(Status::resource_exhausted("projection result is too large"));
        }
        Ok(result.private_result)
    }

    pub(crate) async fn shutdown(self: &Arc<Self>) -> bool {
        self.payload_memory.stop();
        let unsubmitted = {
            let mut state = match self.state.lock() {
                Ok(state) => state,
                Err(_) => return false,
            };
            state.shutting_down = true;
            state.native_currents.take_unsubmitted()
        };
        let destroyed = unsubmitted.destroy();
        if let Ok(mut state) = self.state.lock() {
            state.retained_projection_active = state
                .retained_projection_active
                .saturating_sub(destroyed.count() as u32);
        }
        let cancel_drain = {
            let mut state = match self.state.lock() {
                Ok(state) => state,
                Err(_) => return false,
            };
            state.shutting_down = true;
            for job in state.jobs.values_mut() {
                if job.native_store_event_original().is_some() {
                    native_controls::fence_native_management(job, CancelCause::Released);
                }
            }
            for session in state.session_owners.values() {
                session.source.release();
            }
            for job in state.jobs.values() {
                if let Some(reader) = &job.reader {
                    reader.execution.block_native_publication();
                }
                if let Some(source) = &job.source {
                    source.release();
                }
            }
            let abandoned_staged_bytes = state
                .staged_inputs
                .values()
                .filter(|staged| !matches!(staged.state, StagedInputState::Receiving))
                .map(|staged| staged.total)
                .sum::<u64>();
            state
                .staged_inputs
                .retain(|_, staged| matches!(staged.state, StagedInputState::Receiving));
            state.queued_parameter_bytes = state
                .queued_parameter_bytes
                .saturating_sub(abandoned_staged_bytes);
            let completed = state
                .jobs
                .values()
                .filter(|job| job.native_store_event_original().is_none() && job.terminal())
                .map(|job| job.id.clone())
                .collect::<Vec<_>>();
            for job_id in completed {
                self.discard_for_release_locked(&mut state, &job_id);
            }
            let jobs = state
                .jobs
                .values()
                .filter(|job| job.native_store_event_original().is_none() && !job.terminal())
                .map(|job| job.id.clone())
                .collect::<Vec<_>>();
            let cancel_drain = state
                .jobs
                .values()
                .filter(|job| !job.terminal())
                .map(|job| Duration::from_secs(job.policy.values.cancel_drain_seconds))
                .max()
                .unwrap_or(Duration::from_secs(1));
            for job_id in jobs {
                self.cancel_for_release_locked(&mut state, &job_id);
            }
            cancel_drain
        };
        self.state_changed.notify_waiters();
        let deadline = tokio::time::Instant::now() + cancel_drain;
        loop {
            if self.worker_shutdown.is_cancelled() {
                return false;
            }
            let notified = self.state_changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let drained = self
                .state
                .lock()
                .map(|state| {
                    state.jobs.values().all(|job| {
                        if job.native_store_event_original().is_some() {
                            native_controls::native_release_settled(job)
                        } else {
                            job.terminal()
                        }
                    }) && state.jobs.values().all(|job| {
                        job.result
                            .as_ref()
                            .is_none_or(|result| result.transfers == 0)
                    }) && state.staged_transfer_active == 0
                        && state.retained_projection_active == 0
                        && self.payload_memory.usage().operations == 0
                        && self.cleanup_active.load(Ordering::Acquire) == 0
                })
                .unwrap_or(false);
            if drained {
                return true;
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                self.worker_shutdown.cancel();
                return false;
            }
        }
    }

    fn watch_query_memory(self: &Arc<Self>) -> Result<(), &'static str> {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return Ok(());
        };
        let work = match self.process_source.as_ref() {
            Some(source) => Some(
                source
                    .reserve_query_watcher_work()
                    .map_err(|_| "native-query-watch-source")?,
            ),
            None => None,
        };
        let future = watch_query_memory_source(
            Arc::downgrade(self),
            Arc::clone(&self.query_memory),
            self.worker_shutdown.clone(),
        );
        if let Some(source) = self.process_source.as_ref() {
            match unsafe {
                tokio::native_current_funding::spawn_unit_native(future, &source.scope())
            } {
                Ok(join) => drop(join),
                Err((_error, future)) => {
                    drop(future);
                    return Err("native-query-watch-source");
                }
            }
        } else {
            drop(handle.spawn(future));
        }
        drop(work); // actual constructor work ended; Cell has its own invoice
        Ok(())
    }

    fn reconcile_query_resources_locked(&self, state: &mut RuntimeState) -> Result<(), Status> {
        let target = QueryLimits::from(state.managed_settings);
        let usage = self.query_memory.usage();
        if usage.fault {
            self.worker_shutdown.cancel();
            return Err(Status::unavailable("queryResourceAccountingFault"));
        }
        if target == state.query_resources.effective {
            // Also handles withdrawal to the effective values. Frozen Runs stay unchanged.
            state.query_resources.effective_revision = state.admission_revision;
            return Ok(());
        }
        if state
            .jobs
            .values()
            .any(|job| job.class == ScheduleClass::Query && !job.terminal())
        {
            return Ok(());
        }
        if state.query_resources.units_in_use != 0
            || usage.accounts != 0
            || usage.reserved != 0
            || usage.registrations != 0
        {
            self.query_memory.poison();
            self.worker_shutdown.cancel();
            return Err(Status::unavailable("queryResourceAccountingFault"));
        }
        let cohort = state.query_resources.cohort.checked_add(1).ok_or_else(|| {
            self.worker_shutdown.cancel();
            Status::unavailable("queryResourceAccountingFault")
        })?;
        self.query_memory
            .activate(target.memory_mib.map(|mib| mib * MIB))
            .map_err(|_| {
                self.worker_shutdown.cancel();
                Status::unavailable("queryResourceAccountingFault")
            })?;
        state.query_resources.effective = target;
        state.query_resources.effective_revision = state.admission_revision;
        state.query_resources.cohort = cohort;
        state.query_resources.protected = None;
        Ok(())
    }

    fn query_resource_status_locked(&self, state: &RuntimeState) -> QueryResourceStatus {
        let usage = self.query_memory.usage();
        let target = QueryLimits::from(state.managed_settings);
        QueryResourceStatus {
            cohort_id: format!("query-cohort-{}", state.query_resources.cohort),
            target_revision: worker_policy_revision_v1(state.admission_revision),
            effective_revision: worker_policy_revision_v1(state.query_resources.effective_revision),
            target_memory_mib: target.memory_mib,
            effective_memory_mib: state.query_resources.effective.memory_mib,
            target_execution_units: target.execution_units,
            effective_execution_units: state.query_resources.effective.execution_units,
            draining_queries: if target == state.query_resources.effective {
                0
            } else {
                state
                    .jobs
                    .values()
                    .filter(|job| job.class == ScheduleClass::Query && !job.terminal())
                    .count() as u64
            },
            execution_units_in_use: state.query_resources.units_in_use,
            memory_reserved_bytes: usage.reserved,
            memory_peak_bytes: usage.peak,
            overcommitted: usage.overcommitted,
            accounting_fault: usage.fault,
            reading_sequence: state.query_resource_reading_sequence,
        }
    }

    fn diagnostic_queue_reason(
        &self,
        state: &mut RuntimeState,
        class: ScheduleClass,
        only: Option<usize>,
        reason: prisena_format_plugin_contract::worker_diagnostics::QueueReason,
    ) {
        use prisena_format_plugin_contract::worker_diagnostics::{Edge, Record, Stage};
        let Some(sampler) = self.diagnostics.get() else {
            return;
        };
        let generation = sampler.generation();
        if generation == 0 {
            return;
        }
        for (index, id) in state.queue.iter().enumerate() {
            if only.is_some_and(|only| only != index) {
                continue;
            }
            let Some(job) = state.jobs.get_mut(id) else {
                continue;
            };
            if job.class != class {
                continue;
            }
            let numeric = job
                .id
                .strip_prefix("job-")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            if job.diagnostic_queue.is_none_or(|(g, _)| g != generation) {
                job.diagnostic_queue = sampler.deferred_scope_begin(numeric, Stage::Queue, true);
                job.diagnostic_reasons = 0;
            }
            let bit = 1u8 << (reason as u8 - 1);
            if job.diagnostic_reasons & bit != 0 {
                continue;
            }
            job.diagnostic_reasons |= bit;
            sampler.defer_record(
                generation,
                Record {
                    job: numeric,
                    scope: 0,
                    tick: 0,
                    value: reason as u64,
                    auxiliary: 0,
                    stage: Stage::Queue,
                    edge: Edge::Summary,
                    flags: 0,
                },
            );
        }
    }

    fn choose_class_head(&self, state: &mut RuntimeState, class: ScheduleClass) -> Option<usize> {
        if state.queue.iter().any(|id| !state.jobs.contains_key(id)) {
            self.worker_shutdown.cancel();
            return None;
        }
        if state.active.get(class) >= class_limit(&state.policy, class) {
            self.diagnostic_queue_reason(
                state,
                class,
                None,
                prisena_format_plugin_contract::worker_diagnostics::QueueReason::ClassLimit,
            );
            return None;
        }
        if class == ScheduleClass::Open
            && state.jobs.values().any(|job| {
                job.class == class
                    && job.state == JobState::Queued
                    && job.native_store_event_original().is_some()
            })
        {
            let head = native_execution::fair_open_head(state)?;
            return state.queue.iter().position(|id| id == &head.id);
        }
        let turns = &state.window_turns[class.index()];
        let skip = usize::from(
            turns.pending.len() > 1
                && turns.pending.front().map(String::as_str) == turns.last_started.as_deref(),
        );
        let heads = turns
            .pending
            .iter()
            .skip(skip)
            .chain(turns.pending.iter().take(skip))
            .filter_map(|window| {
                state.queue.iter().position(|id| {
                    state
                        .jobs
                        .get(id)
                        .is_some_and(|job| job.class == class && job.owner_key.window_id == *window)
                })
            })
            .collect::<Vec<_>>();
        if class == ScheduleClass::Query {
            let usage = self.query_memory.usage();
            if usage.overcommitted || usage.fault {
                if !usage.fault {
                    self.diagnostic_queue_reason(state,class,None,prisena_format_plugin_contract::worker_diagnostics::QueueReason::MemoryOvercommit);
                }
                return None;
            }
            if state.query_resources.effective.execution_units.is_none() {
                state.query_resources.protected = None;
            }
            if state
                .query_resources
                .protected
                .as_ref()
                .is_some_and(|protected| {
                    !heads
                        .iter()
                        .any(|index| state.queue[*index] == protected.job_id)
                })
            {
                state.query_resources.protected = None;
            }
            if let Some(protected) = &state.query_resources.protected {
                let index = *heads
                    .iter()
                    .find(|index| state.queue[**index] == protected.job_id)?;
                let job = state.jobs.get(state.queue.get(index)?)?;
                let weight = job.query_resources.as_ref()?.execution_weight;
                if state.query_resources.fits(weight)
                    && (!job.declaration.requires_execution_permit
                        || state.active.execution_permits < state.policy.query_concurrency)
                {
                    return Some(index);
                }
                if protected.bypass_remaining == 0 {
                    self.diagnostic_queue_reason(state,class,None,prisena_format_plugin_contract::worker_diagnostics::QueueReason::ProtectedHead);
                    return None;
                }
            }
        }
        for index in heads.iter().copied() {
            let job = state.jobs.get(state.queue.get(index)?)?;
            if job
                .local_profile
                .is_some_and(|profile| state.active.local_live_read >= profile.max_active())
            {
                continue;
            }
            if job.declaration.requires_execution_permit
                && state.active.execution_permits >= state.policy.query_concurrency
            {
                self.diagnostic_queue_reason(state,class,Some(index),prisena_format_plugin_contract::worker_diagnostics::QueueReason::ExecutionPermit);
                continue;
            }
            if class == ScheduleClass::Query
                && !state
                    .query_resources
                    .fits(job.query_resources.as_ref()?.execution_weight)
            {
                let protected_id = job.id.clone();
                self.diagnostic_queue_reason(
                    state,
                    class,
                    Some(index),
                    prisena_format_plugin_contract::worker_diagnostics::QueueReason::WeightedUnits,
                );
                if state.query_resources.protected.is_none() {
                    state.query_resources.protected = Some(ProtectedHead {
                        job_id: protected_id,
                        bypass_remaining: heads.len().saturating_sub(1),
                    });
                }
                if state
                    .query_resources
                    .protected
                    .as_ref()
                    .is_some_and(|head| head.bypass_remaining == 0)
                {
                    return None;
                }
                continue;
            }
            for other in heads.iter().copied().filter(|other| *other != index) {
                let candidate = state.jobs.get(state.queue.get(other)?)?;
                if candidate
                    .local_profile
                    .is_some_and(|profile| state.active.local_live_read >= profile.max_active())
                {
                    continue;
                }
                if candidate.declaration.requires_execution_permit
                    && state.active.execution_permits >= state.policy.query_concurrency
                {
                    continue;
                }
                if class == ScheduleClass::Query
                    && !candidate
                        .query_resources
                        .as_ref()
                        .is_some_and(|q| state.query_resources.fits(q.execution_weight))
                {
                    continue;
                }
                self.diagnostic_queue_reason(
                    state,
                    class,
                    Some(other),
                    prisena_format_plugin_contract::worker_diagnostics::QueueReason::WindowRotation,
                );
            }
            return Some(index);
        }
        None
    }

    fn select_launches_locked(
        self: &Arc<Self>,
        state: &mut RuntimeState,
    ) -> Result<Vec<ExecutionLaunch>, Status> {
        let accounting_fault = || {
            self.query_memory.poison();
            self.worker_shutdown.cancel();
            Status::unavailable("queryResourceAccountingFault")
        };
        self.reconcile_query_resources_locked(state)?;
        if state.shutting_down || self.worker_shutdown.is_cancelled() {
            return Ok(Vec::new());
        }
        let mut launches = Vec::new();
        // Remove retired entries before choosing heads. Jobs stay in the one
        // bounded admission queue; the rotation owns no capacity or Job state.
        state.queue.retain(|id| {
            state
                .jobs
                .get(id)
                .is_some_and(|job| job.state == JobState::Queued)
        });
        loop {
            for class in [
                ScheduleClass::Open,
                ScheduleClass::Query,
                ScheduleClass::Generate,
                ScheduleClass::LiveRead,
            ] {
                state.window_turns[class.index()].sync(state.queue.iter().filter_map(|id| {
                    let job = state.jobs.get(id)?;
                    (job.class == class).then(|| job.owner_key.window_id.clone())
                }));
            }
            // Preserve cross-class eligibility: a full class or unavailable
            // execution permit never prevents another class from starting.
            let mut considered = [false; 4];
            let classes = state
                .queue
                .iter()
                .filter_map(|id| state.jobs.get(id).map(|job| job.class))
                .collect::<Vec<_>>();
            let selected = classes.into_iter().find_map(|class| {
                if considered[class.index()] {
                    return None;
                }
                considered[class.index()] = true;
                self.choose_class_head(state, class)
            });
            let Some(index) = selected else {
                break;
            };
            let job_id = state.queue.remove(index).expect("selected Job is queued");
            let job = state.jobs.get(&job_id).ok_or_else(|| {
                self.worker_shutdown.cancel();
                Status::internal("queued Job disappeared")
            })?;
            let requires_credentials = job.source.as_ref().is_some_and(|source| source.is_remote());
            state.window_turns[job.class.index()].started(job.owner_key.window_id.clone());
            if job.class == ScheduleClass::Query {
                let weight = job
                    .query_resources
                    .as_ref()
                    .ok_or_else(accounting_fault)?
                    .execution_weight;
                state.query_resources.units_in_use = state
                    .query_resources
                    .units_in_use
                    .checked_add(weight)
                    .ok_or_else(accounting_fault)?;
                if let Some(protected) = &mut state.query_resources.protected {
                    if protected.job_id == job_id {
                        state.query_resources.protected = None;
                    } else {
                        protected.bypass_remaining = protected
                            .bypass_remaining
                            .checked_sub(1)
                            .ok_or_else(accounting_fault)?;
                    }
                }
            }
            let local_execution = if let Some(profile) = job.local_profile {
                state.active.local_live_read =
                    state.active.local_live_read.checked_add(1).ok_or_else(|| {
                        self.worker_shutdown.cancel();
                        Status::unavailable("localExecutionAccountingFault")
                    })?;
                Some(LocalExecutionOwner::new(
                    profile,
                    &job.id,
                    &job.worker_group_id,
                    &job.process_epoch,
                    self.worker_shutdown.clone(),
                ))
            } else {
                None
            };
            state.active.increment(job.class);
            if job.declaration.requires_execution_permit {
                state.active.execution_permits += 1;
            }
            let job = state
                .jobs
                .get_mut(&job_id)
                .ok_or_else(|| Status::internal("queued Job disappeared"))?;
            if let (Some(sampler), Some((generation, scope))) =
                (self.diagnostics.get(), job.diagnostic_queue.take())
            {
                sampler.defer_record(
                    generation,
                    prisena_format_plugin_contract::worker_diagnostics::Record {
                        job: job
                            .id
                            .strip_prefix("job-")
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(0),
                        scope,
                        tick: 0,
                        value: 0,
                        auxiliary: 0,
                        stage: prisena_format_plugin_contract::worker_diagnostics::Stage::Queue,
                        edge: prisena_format_plugin_contract::worker_diagnostics::Edge::End,
                        flags: 0,
                    },
                );
            }
            job.local_execution = local_execution;
            job.slot_reserved = true;
            job.units_reserved = job.class == ScheduleClass::Query;
            if job.class == ScheduleClass::Query {
                job.phase_timing.query_queue_wait_micros =
                    Some(saturating_micros(job.received_at.elapsed()));
            }
            if requires_credentials {
                let source_reference = job
                    .source_reference
                    .clone()
                    .ok_or_else(|| Status::internal("remote Job source binding is absent"))?;
                let connection_revision = job
                    .connection_revision
                    .clone()
                    .ok_or_else(|| Status::internal("remote Job Connection Revision is absent"))?;
                let readiness_nonce = format!("readiness-{}", state.next_readiness);
                state.next_readiness = state
                    .next_readiness
                    .checked_add(1)
                    .ok_or_else(|| Status::resource_exhausted("readiness identity exhausted"))?;
                job.state = JobState::AwaitingCredentials;
                job.credential_request = Some(CredentialRequest {
                    job: Some(JobReference {
                        job_id: Some(job.id.clone()),
                    }),
                    readiness_nonce: Some(readiness_nonce),
                    source_reference: Some(source_reference),
                    connection_revision: Some(connection_revision),
                });
                self.spawn_credential_deadline(
                    job.id.clone(),
                    Duration::from_secs(job.policy.values.credential_wait_seconds),
                );
                continue;
            }
            job.state = JobState::Running;
            launches.push(take_execution_locked(state, &job_id)?);
        }
        Ok(launches)
    }

    fn spawn_launches(self: &Arc<Self>, launches: Vec<ExecutionLaunch>) {
        for launch in launches {
            self.spawn_execution(launch);
        }
    }

    fn spawn_execution(self: &Arc<Self>, mut launch: ExecutionLaunch) {
        // This strong slot moves into the outcome. Adapter handles carry Weak;
        // timeout/detachment cannot separate an owning panic from this payment.
        let unwind_escrow = launch
            .job
            .local_execution
            .as_mut()
            .map(LocalExecutionHandle::prepare_unwind_escrow);
        let runtime = Arc::clone(self);
        let adapter = Arc::clone(&self.adapter);
        let job_id = launch.job.job_id.clone();
        let weak = Arc::downgrade(self);
        let progress_job = job_id.clone();
        let phase_timing = Arc::new(WorkerStageTiming::default());
        let run_evidence = launch.run_evidence_budget.map(|budget| {
            Arc::new(RunEvidenceSlot::new(
                Arc::clone(&self.staged_evidence),
                budget,
            ))
        });
        let context = JobExecutionContext {
            cancellation: launch.cancellation.clone(),
            progress: Arc::new(move |progress| {
                if let Some(runtime) = weak.upgrade() {
                    runtime.update_progress(&progress_job, progress);
                }
            }),
            source: launch.job.source.clone(),
            credential_expiry: launch
                .job
                .credential
                .as_ref()
                .and_then(AdapterCredential::expires_unix_seconds),
            unix_clock: Arc::clone(&self.unix_clock),
            publication: launch.publication.clone(),
            timing: Arc::clone(&phase_timing),
            diagnostics: self.diagnostics.get().cloned(),
            diagnostic_job: job_id
                .strip_prefix("job-")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            diagnostic_generation: self.diagnostics.get().map_or(0, |s| s.generation()),
            run_evidence: run_evidence.clone(),
            capture: launch.capture.clone(),
            open_result_receiver: None,
            live_read_result_receiver: None,
            hdfs_execution: launch.job.hdfs_execution.clone(),
            _native_control: None,
        };
        let is_open = self
            .declarations
            .get(&launch.job.operation_key)
            .is_some_and(|resolved| resolved.declaration.class == OperationClassV1::Open);
        let live_read_result_bounds = self
            .declarations
            .get(&launch.job.operation_key)
            .filter(|resolved| resolved.declaration.class == OperationClassV1::LiveRead)
            .filter(|_| launch.job.local_execution.is_some())
            .map(|_| launch.job.result_policy);
        let receiver_ledger = self.payload_memory.clone();
        let receiver_cancellation = launch.cancellation.clone();
        let receiver_origin = phase_timing.clone();
        let execution_timeout = launch.execution_timeout;
        let cancel_drain = launch.cancel_drain;
        let cancellation = launch.cancellation.clone();
        let publication = launch.publication.clone();
        let query_memory = launch.job.query_memory.clone();
        let has_local_execution = launch.job.local_execution.is_some();
        let has_hdfs_execution = launch.job.hdfs_execution.is_some();
        let execution_duration = Arc::new(AtomicU64::new(0));
        let reported_duration = Arc::clone(&execution_duration);
        tokio::spawn(async move {
            let runtime_for_reader = Arc::clone(&runtime);
            let job_id_for_reader = job_id.clone();
            let mut task = tokio::task::spawn_blocking(move || {
                let started = Instant::now();
                let scope = context.diagnostic_scope(
                    prisena_format_plugin_contract::worker_diagnostics::Stage::Job,
                );
                let outcome = AdapterExecutionOutcome::capture(unwind_escrow, || {
                    let mut context = context;
                    if let Some(reader) = launch.reader.take() {
                        let source = runtime_for_reader.import_reader_source(
                            &launch.job.job_id,
                            reader.plan,
                            &reader.execution,
                        )?;
                        launch.job.source = Some(source.clone());
                        context.source = Some(source.clone());
                        let (descriptor, partition) = reader
                            .gate
                            .take_descriptor(&reader.execution)
                            .map_err(hdfs_execution_failure)?;
                        launch.job.reader_input = Some(
                            crate::source_range::HdfsReaderInput::bind(
                                descriptor,
                                partition,
                                reader.execution,
                                source,
                                reader.gate,
                            )
                            .map_err(|_| AdapterFailure::new("readerSourceRefused", "reader"))?,
                        );
                    }
                    let reader_fence = launch.job.hdfs_execution.clone();
                    let reader_gate = runtime_for_reader.reader_gate(&launch.job.job_id)?;
                    let receiver_owner = if is_open {
                        let native_original = {
                            let state = runtime_for_reader.state.lock().map_err(|_| {
                                AdapterFailure::new("readerAccountingFault", "reader")
                            })?;
                            state
                                .jobs
                                .get(&launch.job.job_id)
                                .and_then(JobRecord::native_store_event_original)
                                .cloned()
                        };
                        let (owner, receiver) = match native_original {
                            Some(original) => receiver_ledger.open_native_hdfs_result_receiver(
                                &original,
                                launch.job.hdfs_execution.as_ref().ok_or_else(|| {
                                    AdapterFailure::new("readerAuthorityEnded", "reader")
                                })?,
                                receiver_cancellation.clone(),
                                receiver_origin.clone(),
                            ),
                            None => receiver_ledger.open_result_receiver(
                                receiver_cancellation.clone(),
                                receiver_origin.clone(),
                            ),
                        }
                        .map_err(payload_memory_failure)?;
                        context.open_result_receiver = Some(receiver);
                        Some(owner)
                    } else {
                        None
                    };
                    let (live_read_owner, live_read_receiver) = match live_read_result_bounds {
                        Some(bounds) => {
                            let (owner, receiver) = receiver_ledger
                                .live_read_result_receiver(
                                    receiver_cancellation,
                                    receiver_origin,
                                    bounds,
                                )
                                .map_err(payload_memory_failure)?;
                            context.live_read_result_receiver = Some(receiver.clone());
                            (Some(owner), Some(receiver))
                        }
                        None => (None, None),
                    };
                    let result = adapter.execute(launch.job, context).and_then(|result| {
                        // Nominal local-result payloads cannot cross Job/phase
                        // boundaries even when their lengths happen to match.
                        // Original adapter failures/panics keep their own cause.
                        result
                            .private_result
                            .validate_live_read_result(live_read_receiver.as_ref())
                            .map_err(payload_memory_failure)?;
                        Ok(result)
                    });
                    drop(live_read_owner);
                    // Close growth immediately on this actual callback outcome;
                    // original returned/panic values retain their own permits.
                    drop(receiver_owner);
                    if result.is_ok()
                        && let (Some(execution), Some(gate)) = (reader_fence, reader_gate)
                        && let Err(error) = gate.require_completion(&execution)
                    {
                        if let Ok(candidate) = &result
                            && let Some(session) = &candidate.published_session_id
                        {
                            runtime_for_reader.release_unpublished_reader_session(
                                &job_id_for_reader,
                                session,
                                adapter.as_ref(),
                            )?;
                        }
                        return Err(hdfs_execution_failure(error));
                    }
                    result
                });
                // Keep prior panic diagnostic/timing behavior. The original
                // payload is owned by outcome, unchanged, until final discard.
                if !outcome.panicked() {
                    if let Some(scope) = scope {
                        scope.finish(outcome.failed());
                    }
                    reported_duration.store(
                        started.elapsed().as_micros().min(u64::MAX as u128) as u64,
                        Ordering::Release,
                    );
                }
                outcome
            });
            let mut panicked = false;
            let outcome = match execution_timeout {
                Some(timeout) => match tokio::time::timeout(timeout, &mut task).await {
                    Ok(Ok(outcome)) => outcome.into_result(&mut panicked),
                    Ok(Err(_)) => {
                        panicked = true;
                        Err(AdapterFailure::new("adapterPanic", "operation"))
                    }
                    Err(_) => {
                        let publication_won = match publication
                            .as_ref()
                            .map(|publication| publication.install_fence())
                        {
                            Some(PublicationFenceOutcome::PublicationWon) => true,
                            Some(PublicationFenceOutcome::Invalid) => {
                                runtime.worker_shutdown.cancel();
                                return;
                            }
                            _ => false,
                        };
                        if publication_won {
                            match tokio::time::timeout(cancel_drain, &mut task).await {
                                Ok(Ok(outcome)) => outcome.into_result(&mut panicked),
                                Ok(Err(_)) => {
                                    panicked = true;
                                    Err(AdapterFailure::new("adapterPanic", "operation"))
                                }
                                Err(_) => {
                                    runtime.worker_shutdown.cancel();
                                    return;
                                }
                            }
                        } else {
                            cancellation.cancel();
                            // Whatever the adapter returned, the Job timed
                            // out; partial evidence it staged with an
                            // interrupted envelope during the drain stays.
                            match tokio::time::timeout(cancel_drain, &mut task).await {
                                Ok(joined) => {
                                    panicked = match joined {
                                        Ok(outcome) => outcome.panicked(),
                                        Err(_) => true,
                                    };
                                    // The outcome is dropped before sealing;
                                    // its Drop discards payload before payment.
                                    Err(AdapterFailure::new("executionTimeout", "operation"))
                                }
                                Err(_) => {
                                    runtime.worker_shutdown.cancel();
                                    return;
                                }
                            }
                        }
                    }
                },
                None => match task.await {
                    Ok(outcome) => outcome.into_result(&mut panicked),
                    Err(_) => {
                        panicked = true;
                        Err(AdapterFailure::new("adapterPanic", "operation"))
                    }
                },
            };
            // The adapter's outcome is final: take what it staged and refuse
            // any later stage. A panicked adapter's evidence is dropped.
            let evidence = run_evidence
                .as_ref()
                .and_then(|slot| slot.close())
                .filter(|_| !panicked);
            if query_memory
                .as_ref()
                .is_some_and(|account| account.verify_zero().is_err())
            {
                runtime.worker_shutdown.cancel();
                return;
            }
            if has_local_execution && runtime.seal_local_execution(&job_id).is_err() {
                runtime.worker_shutdown.cancel();
                return;
            }
            // Finalization starts here and includes the result's preparation:
            // the Worker's reported finalization still covers the digest.
            let finalize_scope = runtime.diagnostics.get().and_then(|s| {
                s.scope(
                    job_id
                        .strip_prefix("job-")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0),
                    prisena_format_plugin_contract::worker_diagnostics::Stage::Finalize,
                )
            });
            let finalization_started = Instant::now();
            let outcome = match outcome {
                Ok(result) => runtime.prepare_result(result).await,
                Err(failure) => Err(failure),
            };
            // Both the original adapter callback and the existing blocking
            // result-preparation producer have actually joined now. Keep the
            // SAME original WORK/task reservation through both sequential phases.
            if has_hdfs_execution && runtime.reader_producer_joined(&job_id).is_err() {
                runtime.worker_shutdown.cancel();
                return;
            }
            let evidence = evidence.map(PreparedRunEvidence::prepare);
            runtime.finish_execution(
                &job_id,
                outcome,
                evidence,
                execution_duration.load(Ordering::Acquire),
                finalization_started,
                phase_timing.snapshot(),
                finalize_scope,
            );
        });
    }

    fn seal_local_execution(&self, job_id: &str) -> Result<(), Status> {
        let state = self.lock()?;
        let job = state
            .jobs
            .get(job_id)
            .ok_or_else(|| Status::unavailable("localExecutionAccountingFault"))?;
        if let Some(owner) = &job.local_execution {
            owner
                .seal_zero()
                .map_err(|_| Status::unavailable("localExecutionAccountingFault"))?;
        }
        Ok(())
    }

    /// Prepare a successful result on the blocking pool, after the execution
    /// timeout no longer applies (it covers the adapter alone, as before),
    /// and off the async workers and the state lock.
    async fn prepare_result(
        &self,
        result: AdapterResult,
    ) -> Result<PreparedResult, AdapterFailure> {
        #[cfg(test)]
        let hook = self.preparation_hook.lock().unwrap().clone();
        let prepared = tokio::task::spawn_blocking(move || {
            #[cfg(test)]
            if let Some(hook) = hook {
                hook();
            }
            PreparedResult::prepare(result)
        })
        .await;
        prepared.map_err(|_| {
            // Preparation keeps an envelope that does not serialize for
            // finalization to fail as before; only a panic ends here. That
            // breaks an invariant, and the result it held may already be
            // published (a Session, a Generation's outputs), so the Worker
            // stops rather than report a failure that leaves them behind.
            self.worker_shutdown.cancel();
            AdapterFailure::new("resultPreparationFailed", "result")
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_execution(
        self: &Arc<Self>,
        job_id: &str,
        outcome: Result<PreparedResult, AdapterFailure>,
        evidence: Option<PreparedRunEvidence>,
        execution_micros: u64,
        finalization_started: Instant,
        mut phase_timing: WorkerJobTiming,
        finalize_scope: Option<prisena_worker_diagnostics::Scope>,
    ) {
        #[cfg(test)]
        if let Some(hook) = self.finalization_hook.lock().unwrap().clone() {
            hook();
        }
        let launches = {
            let Ok(mut state) = self.state.lock() else {
                self.worker_shutdown.cancel();
                return;
            };
            if let Some(job) = state.jobs.get_mut(job_id) {
                job.execution_micros = (execution_micros > 0).then_some(execution_micros);
                phase_timing.query_queue_wait_micros = job.phase_timing.query_queue_wait_micros;
                job.phase_timing = phase_timing;
            }
            let canceled = state.jobs.get(job_id).is_some_and(|job| {
                job.state == JobState::Canceling
                    // The reader's cancel reached a Query after its Results
                    // were in: the adapter kept them and the Run succeeds;
                    // only its capture stopped (ADR-0180 decision 11).
                    && !(outcome.is_ok()
                        && job.class == ScheduleClass::Query
                        && job.cancel_cause == Some(CancelCause::Requested))
            });
            if canceled {
                if outcome
                    .as_ref()
                    .is_ok_and(|result| result.generation_result.is_some())
                {
                    self.worker_shutdown.cancel();
                }
                if let Ok(result) = &outcome
                    && let Some(session_id) = &result.published_session_id
                {
                    let is_unambiguous_open = state
                        .jobs
                        .get(job_id)
                        .is_some_and(|job| job.class == ScheduleClass::Open)
                        && !state.session_owners.contains_key(session_id);
                    if is_unambiguous_open {
                        if self.reserve_teardown_cleanup_locked().is_ok() {
                            self.spawn_session_release_reserved(session_id.clone());
                        }
                    } else {
                        self.worker_shutdown.cancel();
                    }
                }
                // A canceled Query keeps the partial evidence it staged with
                // its interrupted envelope for its owner to claim, unless
                // the owner released it, its source was fenced or the
                // Worker is shutting down: then nobody claims it.
                let claimable = match evidence {
                    Some(evidence)
                        if outcome.is_err()
                            && evidence.interrupted_run.is_some()
                            && !state.shutting_down
                            && state.jobs.get(job_id).is_some_and(|job| {
                                !job.owner_released
                                    && job
                                        .source
                                        .as_ref()
                                        .is_none_or(|source| source.admit_completion())
                            }) =>
                    {
                        Some(evidence)
                    }
                    _ => None,
                };
                match claimable {
                    Some(evidence) => self.finish_interrupted_locked(
                        &mut state,
                        job_id,
                        Interruption::Canceled,
                        evidence,
                    ),
                    None => self.finish_canceled_locked(&mut state, job_id),
                }
            } else {
                let source_failure = state
                    .jobs
                    .get(job_id)
                    .and_then(|job| job.source.as_ref())
                    .filter(|source| !source.admit_completion())
                    .map(|source| {
                        source
                            .authorize_live()
                            .err()
                            .map(source_failure)
                            .unwrap_or_else(|| AdapterFailure::new("sourceFenced", "source"))
                    })
                    .or_else(|| {
                        if outcome.is_err() {
                            return None;
                        }
                        state
                            .jobs
                            .get(job_id)
                            .and_then(|job| job.reader.as_ref())
                            .and_then(|reader| reader.execution.verify_publication().err())
                            .map(hdfs_execution_failure)
                    });
                let (outcome, evidence) = if let Some(failure) = source_failure {
                    if let Ok(result) = &outcome
                        && let Some(session_id) = &result.published_session_id
                    {
                        let is_unambiguous_open = state
                            .jobs
                            .get(job_id)
                            .is_some_and(|job| job.class == ScheduleClass::Open)
                            && !state.session_owners.contains_key(session_id);
                        if is_unambiguous_open {
                            if self.reserve_teardown_cleanup_locked().is_ok() {
                                self.spawn_session_release_reserved(session_id.clone());
                            }
                        } else {
                            self.worker_shutdown.cancel();
                        }
                    }
                    // A fenced source keeps no evidence, as its revocation
                    // discards available results.
                    (Err(failure), None)
                } else {
                    (outcome, evidence)
                };
                match (outcome, evidence) {
                    (Ok(result), evidence) => {
                        self.finish_success_locked(&mut state, job_id, result, evidence)
                    }
                    (Err(failure), Some(evidence)) if evidence.interrupted_run.is_some() => self
                        .finish_interrupted_locked(
                            &mut state,
                            job_id,
                            Interruption::Failed(failure),
                            evidence,
                        ),
                    // Evidence staged beside a result the Run did not return
                    // is dropped with its ledger bytes.
                    (Err(failure), _) => self.finish_failure_locked(&mut state, job_id, failure),
                }
            }
            if let Some(job) = state.jobs.get_mut(job_id) {
                job.finalization_micros = Some(
                    finalization_started
                        .elapsed()
                        .as_micros()
                        .min(u64::MAX as u128) as u64,
                );
            }
            if let Some(scope) = finalize_scope {
                let terminal = state.jobs.get(job_id).map(|j| j.state);
                scope.defer_finish(
                    terminal == Some(JobState::Failed),
                    terminal == Some(JobState::Canceled),
                    !matches!(
                        terminal,
                        Some(JobState::Succeeded | JobState::Failed | JobState::Canceled)
                    ),
                );
            }
            if let (Some(sampler), Some(job)) = (self.diagnostics.get(), state.jobs.get(job_id)) {
                let generation = sampler.generation();
                if generation != 0
                    && let (Some(peak), Some(cohort_peak)) =
                        (job.diagnostic_peak, job.diagnostic_cohort_peak)
                {
                    let numeric = job_id
                        .strip_prefix("job-")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                    let flags = u8::from(
                        job.state != JobState::Succeeded
                            || generation != job.diagnostic_admission_generation,
                    );
                    for (stage,value) in [
                        (prisena_format_plugin_contract::worker_diagnostics::Stage::QueryReservation,peak),
                        (prisena_format_plugin_contract::worker_diagnostics::Stage::CohortReservation,cohort_peak),
                    ] {
                        sampler.defer_record(generation,prisena_format_plugin_contract::worker_diagnostics::Record {
                            job:numeric,scope:0,tick:0,value,auxiliary:0,stage,
                            edge:prisena_format_plugin_contract::worker_diagnostics::Edge::Summary,flags,
                        });
                    }
                }
            }
            self.select_launches_locked(&mut state).unwrap_or_else(|_| {
                self.worker_shutdown.cancel();
                Vec::new()
            })
        };
        self.spawn_launches(launches);
        self.state_changed.notify_waiters();
    }

    fn finish_success_locked(
        &self,
        state: &mut RuntimeState,
        job_id: &str,
        result: PreparedResult,
        evidence: Option<PreparedRunEvidence>,
    ) {
        if release_running_resources(state, job_id, &self.query_memory).is_err() {
            self.worker_shutdown.cancel();
            return;
        }
        let (
            class,
            declaration,
            result_reservation,
            result_payload_limit,
            window_id,
            published_source,
            unclaimed_result_ttl,
            worker_group_id,
            process_epoch,
            admission_policy_revision,
            target_kind,
            job_policy_revision,
            job_policy,
            query_settings,
            query_resources,
            output_authority,
            publication,
        ) = {
            let Some(job) = state.jobs.get(job_id) else {
                return;
            };
            (
                job.class,
                job.declaration.clone(),
                job.result_reservation,
                result_allowance(&job.declaration, job.policy.values.result_payload_mib),
                job.owner_key.window_id.clone(),
                job.source.clone(),
                Duration::from_secs(job.policy.values.unclaimed_result_seconds),
                job.worker_group_id.clone(),
                job.process_epoch.clone(),
                job.admission_policy_revision.clone(),
                job.target_kind.clone(),
                job.policy.revision.clone(),
                job.policy.values,
                job.query_settings.clone(),
                job.query_resources.clone(),
                job.output_authority.clone(),
                job.publication.clone(),
            )
        };
        let PreparedResult {
            private_result,
            object_sha256,
            published_session_id,
            query_run,
            generation_result,
        } = result;
        // The envelope states the segment the adapter staged (ADR-0181).
        let staged_segment = evidence.as_ref().map(|evidence| {
            (
                evidence.segment.encoded_bytes(),
                evidence.segment.chunk_count(),
            )
        });
        let published_session_id = match (class, published_session_id) {
            (ScheduleClass::Open, Some(session_id))
                if valid_wire_id(&session_id, 96)
                    && !state.session_owners.contains_key(&session_id) =>
            {
                Some(session_id)
            }
            (ScheduleClass::Open, Some(_)) => {
                self.worker_shutdown.cancel();
                self.finish_failure_locked(
                    state,
                    job_id,
                    AdapterFailure::new("invalidSessionPublication", "session"),
                );
                return;
            }
            (ScheduleClass::Open, None) => {
                self.finish_failure_locked(
                    state,
                    job_id,
                    AdapterFailure::new("missingSessionPublication", "session"),
                );
                return;
            }
            (_, None) => None,
            (_, Some(_)) => {
                self.worker_shutdown.cancel();
                self.finish_failure_locked(
                    state,
                    job_id,
                    AdapterFailure::new("unexpectedSessionPublication", "session"),
                );
                return;
            }
        };
        let query_run_envelope_json = match (class, query_run) {
            (ScheduleClass::Query, Some(PreparedEnvelope { envelope, json })) => {
                let Some(query) = declaration.query.as_ref() else {
                    self.worker_shutdown.cancel();
                    self.finish_failure_locked(
                        state,
                        job_id,
                        AdapterFailure::new("invalidQueryDeclaration", "query"),
                    );
                    return;
                };
                let Some(target_kind) = target_kind else {
                    self.worker_shutdown.cancel();
                    self.finish_failure_locked(
                        state,
                        job_id,
                        AdapterFailure::new("missingQueryTarget", "query"),
                    );
                    return;
                };
                if json
                    .as_ref()
                    .is_some_and(|bytes| bytes.len() > MAX_RESULT_ENVELOPE_BYTES)
                    || validate_query_run_envelope_v1(
                        &envelope,
                        query,
                        &declaration.operation_key,
                        &declaration.function_id,
                        &worker_group_id,
                        &process_epoch,
                        &target_kind,
                        QueryRunTerminalV1::Succeeded,
                    )
                    .is_err()
                    || envelope.job_policy_revision != job_policy_revision
                    || envelope.job_policy != job_policy
                    || envelope.admission_policy_revision != admission_policy_revision
                    || query_resources.as_ref() != Some(&envelope.resources)
                    || query_settings.as_ref() != Some(&envelope.settings)
                    || envelope.result_coverage.as_ref().is_none_or(|coverage| {
                        coverage.result_payload_bytes != private_result.len() as u64
                            || coverage.result_payload_limit_bytes != result_payload_limit
                    })
                    // The envelope states the segment staged beside the
                    // Results, or none (no byte, no chunk) when the staged
                    // evidence admitted nothing of it.
                    || staged_segment.unwrap_or((0, 0))
                        != (
                            envelope.evidence_segment.bytes,
                            envelope.evidence_segment.chunks,
                        )
                {
                    self.worker_shutdown.cancel();
                    self.finish_failure_locked(
                        state,
                        job_id,
                        AdapterFailure::new("invalidQueryRunEnvelope", "query"),
                    );
                    return;
                }
                match json {
                    Some(bytes) => Some(bytes),
                    None => {
                        self.finish_failure_locked(
                            state,
                            job_id,
                            AdapterFailure::new("invalidQueryRunEnvelope", "serialization"),
                        );
                        return;
                    }
                }
            }
            (ScheduleClass::Query, None) => {
                self.finish_failure_locked(
                    state,
                    job_id,
                    AdapterFailure::new("missingQueryRunEnvelope", "query"),
                );
                return;
            }
            (_, None) => None,
            (_, Some(_)) => {
                self.worker_shutdown.cancel();
                self.finish_failure_locked(
                    state,
                    job_id,
                    AdapterFailure::new("unexpectedQueryRunEnvelope", "operation"),
                );
                return;
            }
        };
        // A successful Query's evidence segment is its result's second part
        // (ADR-0181); an envelope of an interrupted Run beside a result
        // contradicts it. No other class can stage evidence.
        let evidence = match (class, evidence) {
            (_, None) => None,
            (
                ScheduleClass::Query,
                Some(PreparedRunEvidence {
                    segment,
                    interrupted_run: None,
                }),
            ) => Some(segment),
            (ScheduleClass::Query, Some(_)) => {
                self.worker_shutdown.cancel();
                self.finish_failure_locked(
                    state,
                    job_id,
                    AdapterFailure::new("invalidQueryRunEnvelope", "query"),
                );
                return;
            }
            (_, Some(_)) => {
                self.worker_shutdown.cancel();
                self.finish_failure_locked(
                    state,
                    job_id,
                    AdapterFailure::new("unexpectedRunEvidence", "operation"),
                );
                return;
            }
        };
        let generation_result_envelope_json = match (class, generation_result) {
            (ScheduleClass::Generate, Some(PreparedEnvelope { envelope, json })) => {
                let Some(authority) = output_authority.as_ref() else {
                    self.worker_shutdown.cancel();
                    self.finish_failure_locked(
                        state,
                        job_id,
                        AdapterFailure::new("missingOutputAuthority", "generation"),
                    );
                    return;
                };
                if publication.as_ref().map(|value| value.disposition())
                    != Some(GenerationOutputDispositionV1::Published)
                    || json
                        .as_ref()
                        .is_some_and(|bytes| bytes.len() > MAX_RESULT_ENVELOPE_BYTES)
                    || validate_generation_result_envelope_v1(
                        &envelope,
                        &declaration.operation_key,
                        &declaration.function_id,
                        &worker_group_id,
                        &process_epoch,
                        &authority.generation_id,
                        &authority.authority_id,
                        &authority.child_name,
                    )
                    .is_err()
                    || envelope.job_policy_revision != job_policy_revision
                    || envelope.job_policy != job_policy
                    || envelope.admission_policy_revision != admission_policy_revision
                {
                    self.worker_shutdown.cancel();
                    self.finish_failure_locked(
                        state,
                        job_id,
                        AdapterFailure::new("invalidGenerationResultEnvelope", "generation"),
                    );
                    return;
                }
                match json {
                    Some(bytes) => Some(bytes),
                    None => {
                        self.worker_shutdown.cancel();
                        self.finish_failure_locked(
                            state,
                            job_id,
                            AdapterFailure::new("invalidGenerationResultEnvelope", "serialization"),
                        );
                        return;
                    }
                }
            }
            (ScheduleClass::Generate, None) => {
                self.finish_failure_locked(
                    state,
                    job_id,
                    AdapterFailure::new("missingGenerationResultEnvelope", "generation"),
                );
                return;
            }
            (_, None) => None,
            (_, Some(_)) => {
                self.worker_shutdown.cancel();
                self.finish_failure_locked(
                    state,
                    job_id,
                    AdapterFailure::new("unexpectedGenerationResultEnvelope", "operation"),
                );
                return;
            }
        };
        if private_result.len() as u64 > result_reservation {
            if let Some(session_id) = published_session_id
                && self.reserve_teardown_cleanup_locked().is_ok()
            {
                self.spawn_session_release_reserved(session_id);
            }
            self.finish_failure_locked(
                state,
                job_id,
                AdapterFailure::new("resultTooLarge", "result"),
            );
            return;
        }
        if let Some(session_id) = &published_session_id {
            let Some(source) = published_source else {
                self.worker_shutdown.cancel();
                self.finish_failure_locked(
                    state,
                    job_id,
                    AdapterFailure::new("missingSessionSource", "source"),
                );
                return;
            };
            state.session_owners.insert(
                session_id.clone(),
                SessionOwner {
                    window_id,
                    claimed: false,
                    source,
                    target_kind: declaration
                        .opened_target_kind
                        .clone()
                        .expect("validated Open declaration has a target kind"),
                },
            );
        }
        let Some(job) = state.jobs.get_mut(job_id) else {
            return;
        };
        flush_pending_progress(job, Instant::now());
        let result_id = format!("result-{}", job.id);
        job.state = JobState::Succeeded;
        job.result_disposition = ResultDisposition::Available;
        job.result = Some(ResultData {
            result_id,
            encoded_bytes: private_result.len() as u64,
            bytes: Some(private_result.into_shared()),
            object_sha256,
            results_frame: true,
            results_fetched: false,
            expires_at: Instant::now() + unclaimed_result_ttl,
            transfer_allowance_deadline: None,
            receipt_allowance: None,
            receipt_deadline: None,
            transfers: 0,
            transfer_completed: false,
            published_session_id,
            query_run_envelope_json,
            generation_result_envelope_json,
            orphan_session_released: false,
            evidence: evidence.map(ResultEvidence::new),
        });
        job.terminal_at = Some(Instant::now());
    }

    /// A Query that failed or was canceled after it kept partial Run
    /// Evidence (ADR-0181): finish it as a failure or a cancellation does,
    /// then, in the same lock hold, install its evidence-only result (an
    /// empty Results object beside the segment and the Run's envelope). Its
    /// terminal snapshot therefore already shows the result available, and
    /// its last snapshot follows the claim, discard or expiry (ADR-0168).
    /// The result rides on the Job's terminal reservation; the Results
    /// allowance is released as for any failure. An envelope that does not
    /// correlate with the Job fails the Worker, as a forged one does on
    /// success, and the evidence is dropped.
    fn finish_interrupted_locked(
        &self,
        state: &mut RuntimeState,
        job_id: &str,
        interruption: Interruption,
        evidence: PreparedRunEvidence,
    ) {
        let PreparedRunEvidence {
            segment,
            interrupted_run,
        } = evidence;
        let terminal = match &interruption {
            Interruption::Failed(_) => QueryRunTerminalV1::Failed,
            Interruption::Canceled => QueryRunTerminalV1::Canceled,
        };
        let json = state.jobs.get(job_id).zip(interrupted_run).and_then(
            |(job, PreparedEnvelope { envelope, json })| {
                json.filter(|json| {
                    interrupted_run_correlates(job, &envelope, json, terminal, &segment)
                })
            },
        );
        if json.is_none() {
            self.worker_shutdown.cancel();
        }
        match interruption {
            Interruption::Failed(failure) => self.finish_failure_locked(state, job_id, failure),
            Interruption::Canceled => self.finish_canceled_locked(state, job_id),
        }
        let Some(json) = json else {
            return;
        };
        let Some(job) = state.jobs.get_mut(job_id) else {
            return;
        };
        // An accounting fault left the Job unfinished and the Worker failing.
        if !matches!(job.state, JobState::Failed | JobState::Canceled) {
            return;
        }
        job.result_disposition = ResultDisposition::Available;
        job.result = Some(ResultData {
            result_id: format!("result-{}", job.id),
            bytes: Some(SharedResultBytes::Bytes(Arc::new(Vec::new()))),
            encoded_bytes: 0,
            object_sha256: Sha256::digest(b"").to_vec(),
            results_frame: false,
            results_fetched: false,
            expires_at: Instant::now()
                + Duration::from_secs(job.policy.values.unclaimed_result_seconds),
            transfer_allowance_deadline: None,
            receipt_allowance: None,
            receipt_deadline: None,
            transfers: 0,
            transfer_completed: false,
            published_session_id: None,
            query_run_envelope_json: Some(json),
            generation_result_envelope_json: None,
            orphan_session_released: false,
            evidence: Some(ResultEvidence::new(segment)),
        });
    }

    fn reserve_cleanup_locked(&self, state: &RuntimeState) -> Result<(), Status> {
        if state.shutting_down {
            return Err(Status::unavailable("Worker is shutting down"));
        }
        self.reserve_teardown_cleanup_locked()
    }

    /// Already-owned session teardown remains mandatory after shutdown starts.
    /// Call only under the runtime state lock for internal cleanup; this does
    /// not admit a Job, projection, source read or public release request.
    fn reserve_teardown_cleanup_locked(&self) -> Result<(), Status> {
        self.cleanup_active
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |active| {
                active.checked_add(1)
            })
            .map(|_| ())
            .map_err(|_| {
                self.worker_shutdown.cancel();
                Status::unavailable("cleanup accounting exhausted")
            })
    }

    fn spawn_session_release_reserved(&self, session_id: String) {
        let adapter = Arc::clone(&self.adapter);
        self.spawn_cleanup_reserved(move || adapter.release_session(&session_id));
    }

    fn spawn_owner_release_reserved(&self, owner: OwnerReference) {
        let adapter = Arc::clone(&self.adapter);
        self.spawn_cleanup_reserved(move || adapter.release_owner(&owner));
    }

    fn spawn_cleanup_reserved(&self, cleanup: impl FnOnce() + Send + 'static) {
        let cleanup_active = Arc::clone(&self.cleanup_active);
        let state_changed = Arc::clone(&self.state_changed);
        let worker_shutdown = self.worker_shutdown.clone();
        tokio::task::spawn_blocking(move || {
            let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(cleanup)).is_err();
            if failed {
                worker_shutdown.cancel();
            }
            cleanup_active.fetch_sub(1, Ordering::AcqRel);
            state_changed.notify_waiters();
        });
    }

    fn unavailable_diagnostic_spill(&self, job: &JobRecord) {
        if job.class != ScheduleClass::Query {
            return;
        }
        if let Some(s) = self.diagnostics.get() {
            let generation = s.generation();
            if generation != 0 {
                s.defer_record(
                    generation,
                    prisena_format_plugin_contract::worker_diagnostics::Record {
                        job: job
                            .id
                            .strip_prefix("job-")
                            .and_then(|id| id.parse().ok())
                            .unwrap_or(0),
                        scope: 0,
                        tick: 0,
                        value: 0,
                        auxiliary: 0,
                        stage: prisena_format_plugin_contract::worker_diagnostics::Stage::Spill,
                        edge: prisena_format_plugin_contract::worker_diagnostics::Edge::Partial,
                        flags: 1,
                    },
                );
            }
        }
    }
    fn finish_diagnostic_queue(&self, job: &mut JobRecord) {
        if let (Some(s), Some((generation, scope))) =
            (self.diagnostics.get(), job.diagnostic_queue.take())
        {
            s.defer_record(
                generation,
                prisena_format_plugin_contract::worker_diagnostics::Record {
                    job: job
                        .id
                        .strip_prefix("job-")
                        .and_then(|id| id.parse().ok())
                        .unwrap_or(0),
                    scope,
                    tick: 0,
                    value: 0,
                    auxiliary: 0,
                    stage: prisena_format_plugin_contract::worker_diagnostics::Stage::Queue,
                    edge: prisena_format_plugin_contract::worker_diagnostics::Edge::End,
                    flags: 1,
                },
            );
        }
    }
    fn finish_failure_locked(
        &self,
        state: &mut RuntimeState,
        job_id: &str,
        failure: AdapterFailure,
    ) {
        if release_running_resources(state, job_id, &self.query_memory).is_err() {
            self.worker_shutdown.cancel();
            return;
        }
        let Some(job) = state.jobs.get_mut(job_id) else {
            return;
        };
        self.finish_diagnostic_queue(job);
        self.unavailable_diagnostic_spill(job);
        if job.class == ScheduleClass::Open
            && let Some(source) = &job.source
        {
            source.release();
        }
        flush_pending_progress(job, Instant::now());
        job.state = JobState::Failed;
        job.failure = Some(failure.into_operation_failure().to_wire());
        job.terminal_at = Some(Instant::now());
        state.result_reserved_bytes = state
            .result_reserved_bytes
            .saturating_sub(job.result_reservation);
        job.result_reservation = 0;
        if job.owner_released && job.terminal_reserved {
            job.terminal_reserved = false;
            state.terminal_reservations = state.terminal_reservations.saturating_sub(1);
        }
    }

    fn finish_canceled_locked(&self, state: &mut RuntimeState, job_id: &str) {
        if release_running_resources(state, job_id, &self.query_memory).is_err() {
            self.worker_shutdown.cancel();
            return;
        }
        let Some(job) = state.jobs.get_mut(job_id) else {
            return;
        };
        self.finish_diagnostic_queue(job);
        self.unavailable_diagnostic_spill(job);
        if job.class == ScheduleClass::Open
            && let Some(source) = &job.source
        {
            source.release();
        }
        flush_pending_progress(job, Instant::now());
        job.state = JobState::Canceled;
        job.failure = None;
        job.terminal_at = Some(Instant::now());
        state.result_reserved_bytes = state
            .result_reserved_bytes
            .saturating_sub(job.result_reservation);
        job.result_reservation = 0;
        if job.owner_released && job.terminal_reserved {
            job.terminal_reserved = false;
            state.terminal_reservations = state.terminal_reservations.saturating_sub(1);
        }
    }

    fn update_progress(self: &Arc<Self>, job_id: &str, progress: JobProgress) {
        let now = Instant::now();
        let mut flush_after = None;
        let mut published = false;
        let mut invalid = false;
        if let Ok(mut state) = self.state.lock()
            && let Some(job) = state.jobs.get_mut(job_id)
            && !job.terminal()
        {
            if job.class == ScheduleClass::Generate
                && !valid_generation_progress_transition(
                    job.pending_progress.as_ref().or(job.progress.as_ref()),
                    &progress,
                )
            {
                invalid = true;
            } else {
                match job.progress_updated_at {
                    None => {
                        job.progress = Some(progress);
                        job.progress_updated_at = Some(now);
                        published = true;
                    }
                    Some(last) if now.duration_since(last) >= PROGRESS_INTERVAL => {
                        job.progress = Some(progress);
                        job.pending_progress = None;
                        job.progress_updated_at = Some(now);
                        published = true;
                    }
                    Some(last) => {
                        job.pending_progress = Some(progress);
                        if !job.progress_flush_scheduled {
                            job.progress_flush_scheduled = true;
                            if job.native_store_event_original().is_some() {
                                // Wake the SAME raw channel so it observes the
                                // inline deadline. It already owns the timer,
                                // queue and native task's original invoice.
                                published = true;
                            } else {
                                flush_after = Some(PROGRESS_INTERVAL - now.duration_since(last));
                            }
                        }
                    }
                }
            }
        }
        if invalid {
            self.worker_shutdown.cancel();
            return;
        }
        if published {
            self.state_changed.notify_waiters();
        }
        if let Some(delay) = flush_after {
            let runtime = Arc::downgrade(self);
            let job_id = job_id.to_owned();
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                let Some(runtime) = runtime.upgrade() else {
                    return;
                };
                let published = runtime.state.lock().ok().is_some_and(|mut state| {
                    let Some(job) = state.jobs.get_mut(&job_id) else {
                        return false;
                    };
                    job.progress_flush_scheduled = false;
                    if job.terminal() || job.pending_progress.is_none() {
                        return false;
                    }
                    flush_pending_progress(job, Instant::now());
                    true
                });
                if published {
                    runtime.state_changed.notify_waiters();
                }
            });
        }
    }

    fn spawn_credential_deadline(self: &Arc<Self>, job_id: String, timeout: Duration) {
        let runtime = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(timeout).await;
            let Some(runtime) = runtime.upgrade() else {
                return;
            };
            let launches = {
                let Ok(mut state) = runtime.state.lock() else {
                    runtime.worker_shutdown.cancel();
                    return;
                };
                if state
                    .jobs
                    .get(&job_id)
                    .is_some_and(|job| job.state == JobState::AwaitingCredentials)
                {
                    runtime.finish_failure_locked(
                        &mut state,
                        &job_id,
                        AdapterFailure::new("credentialTimeout", "credential"),
                    );
                }
                runtime
                    .select_launches_locked(&mut state)
                    .unwrap_or_default()
            };
            runtime.spawn_launches(launches);
            runtime.state_changed.notify_waiters();
        });
    }

    fn spawn_cancel_deadline(self: &Arc<Self>, job_id: String, timeout: Duration) {
        let runtime = Arc::downgrade(self);
        tokio::spawn(async move {
            tokio::time::sleep(timeout).await;
            if let Some(runtime) = runtime.upgrade()
                && runtime
                    .state
                    .lock()
                    .ok()
                    .and_then(|state| state.jobs.get(&job_id).map(|job| job.state))
                    == Some(JobState::Canceling)
            {
                runtime.worker_shutdown.cancel();
            }
        });
    }

    fn cancel_for_release_locked(&self, state: &mut RuntimeState, job_id: &str) {
        let active_execution = if let Some(job) = state.jobs.get_mut(job_id) {
            if let Some(publication) = &job.publication {
                match publication.install_fence() {
                    PublicationFenceOutcome::PublicationWon => {
                        job.owner_released = true;
                        return;
                    }
                    PublicationFenceOutcome::Invalid => {
                        self.worker_shutdown.cancel();
                    }
                    PublicationFenceOutcome::Installed | PublicationFenceOutcome::AlreadyFenced => {
                    }
                }
            }
            let active_execution = matches!(job.state, JobState::Running | JobState::Canceling);
            job.owner_released = true;
            job.cancel_native_owner();
            job.cancel_cause = Some(CancelCause::Released);
            job.state = JobState::Canceling;
            job.credential_request = None;
            active_execution
        } else {
            return;
        };
        if !active_execution {
            self.finish_canceled_locked(state, job_id);
        }
    }

    fn discard_for_release_locked(&self, state: &mut RuntimeState, job_id: &str) -> bool {
        let mut released = 0;
        let mut terminal_released = false;
        if let Some(job) = state.jobs.get_mut(job_id) {
            job.owner_released = true;
            if job.result_disposition == ResultDisposition::Available {
                job.result_disposition = ResultDisposition::Discarded;
            }
            if job
                .result
                .as_ref()
                .is_some_and(|result| result.transfers == 0)
            {
                released = job.release_result_bytes();
            }
            let cleanup_complete = job
                .result
                .as_ref()
                .is_none_or(|result| result.transfers == 0);
            if cleanup_complete && job.terminal_reserved {
                job.terminal_reserved = false;
                terminal_released = true;
            }
        }
        state.result_reserved_bytes = state.result_reserved_bytes.saturating_sub(released);
        if terminal_released {
            state.terminal_reservations = state.terminal_reservations.saturating_sub(1);
        }
        let orphan_released = self.release_orphan_session_locked(state, job_id);
        self.collect_releasable_locked(state);
        orphan_released
    }

    fn release_orphan_session_locked(&self, state: &mut RuntimeState, job_id: &str) -> bool {
        let release = state.jobs.get_mut(job_id).and_then(|job| {
            if job.native_store_event_original().is_some() {
                return None;
            }
            if job.class != ScheduleClass::Open
                || job.result_disposition == ResultDisposition::Claimed
            {
                return None;
            }
            let result = job.result.as_mut()?;
            if result.orphan_session_released {
                return None;
            }
            let session_id = result.published_session_id.clone()?;
            result.orphan_session_released = true;
            Some((session_id, job.owner_key.window_id.clone()))
        });
        if let Some((session_id, window_id)) = release {
            if state
                .session_owners
                .get(&session_id)
                .is_some_and(|session| session.window_id == window_id && !session.claimed)
                && let Some(session) = state.session_owners.remove(&session_id)
            {
                session.source.release();
            }
            if self.reserve_teardown_cleanup_locked().is_ok() {
                self.spawn_session_release_reserved(session_id);
                true
            } else {
                false
            }
        } else {
            false
        }
    }

    fn change_result_disposition(
        &self,
        reference: ResultReference,
        acknowledge: bool,
    ) -> Result<ControlAck, Status> {
        let call_policy = validate_call_policy(reference.call_policy.as_ref())?;
        let job_id = reference
            .job
            .as_ref()
            .and_then(|job| job.job_id.as_deref())
            .ok_or_else(|| Status::invalid_argument("result Job id is required"))?;
        let result_id = required_id(&reference.result_id, "result id")?;
        let mut state = self.lock()?;
        if state.shutting_down {
            return Err(Status::unavailable("Worker is shutting down"));
        }
        if call_policy.document_revision > state.admission_revision {
            return Err(Status::failed_precondition(
                "Call policy revision is not acknowledged",
            ));
        }
        self.reap_locked(&mut state, Instant::now());
        let (disposition, released, terminal_released) = {
            let job = state
                .jobs
                .get_mut(job_id)
                .ok_or_else(|| Status::not_found("unknown Job"))?;
            let result = job
                .result
                .as_ref()
                .filter(|result| result.result_id == result_id)
                .ok_or_else(|| Status::not_found("unknown result"))?;
            if !result_reference_matches(result, &reference) {
                return Err(Status::failed_precondition("result identity mismatch"));
            }
            let disposition = if acknowledge {
                match job.result_disposition {
                    ResultDisposition::Available => {
                        job.result_disposition = ResultDisposition::Claimed;
                        AckDisposition::Claimed
                    }
                    ResultDisposition::Claimed => AckDisposition::AlreadyApplied,
                    ResultDisposition::Discarded | ResultDisposition::Expired => {
                        AckDisposition::Unavailable
                    }
                    ResultDisposition::Unspecified => AckDisposition::Unavailable,
                }
            } else {
                match job.result_disposition {
                    ResultDisposition::Available => {
                        job.result_disposition = ResultDisposition::Discarded;
                        AckDisposition::Discarded
                    }
                    ResultDisposition::Discarded | ResultDisposition::Claimed => {
                        AckDisposition::AlreadyApplied
                    }
                    ResultDisposition::Expired | ResultDisposition::Unspecified => {
                        AckDisposition::Unavailable
                    }
                }
            };
            let released = if matches!(
                job.result_disposition,
                ResultDisposition::Claimed
                    | ResultDisposition::Discarded
                    | ResultDisposition::Expired
            ) && job
                .result
                .as_ref()
                .is_some_and(|result| result.transfers == 0)
            {
                // One acknowledgement or discard settles both parts.
                job.release_result_bytes()
            } else {
                0
            };
            let terminal_released = job.terminal_reserved;
            job.terminal_reserved = false;
            (disposition, released, terminal_released)
        };
        state.result_reserved_bytes = state.result_reserved_bytes.saturating_sub(released);
        if terminal_released {
            state.terminal_reservations = state.terminal_reservations.saturating_sub(1);
        }
        if acknowledge
            && matches!(
                disposition,
                AckDisposition::Claimed | AckDisposition::AlreadyApplied
            )
            && let Some((session_id, window_id)) = state.jobs.get(job_id).and_then(|job| {
                job.result.as_ref().and_then(|result| {
                    result
                        .published_session_id
                        .as_ref()
                        .map(|session_id| (session_id.clone(), job.owner_key.window_id.clone()))
                })
            })
        {
            match state.session_owners.get_mut(&session_id) {
                Some(session) if session.window_id == window_id => session.claimed = true,
                None if disposition == AckDisposition::AlreadyApplied => {}
                _ => {
                    self.worker_shutdown.cancel();
                    return Err(Status::failed_precondition(
                        "published Session ownership changed before receipt",
                    ));
                }
            }
        }
        let _ = self.release_orphan_session_locked(&mut state, job_id);
        self.collect_releasable_locked(&mut state);
        Ok(ack(disposition, result_id))
    }

    fn reap_locked(&self, state: &mut RuntimeState, now: Instant) {
        let expired_staged = state
            .staged_inputs
            .iter()
            .filter(|(_, staged)| {
                staged.expires_at <= now
                    && matches!(
                        staged.state,
                        StagedInputState::Ready(_)
                            | StagedInputState::OrdinaryRequest {
                                source_issued: false,
                                ..
                            }
                    )
            })
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in expired_staged {
            if let Some(staged) = state.staged_inputs.remove(&id) {
                state.queued_parameter_bytes =
                    state.queued_parameter_bytes.saturating_sub(staged.total);
            }
        }
        let mut expired_results = Vec::new();
        let mut terminal_releases = 0_usize;
        for job in state.jobs.values_mut() {
            if job.native_store_event_original().is_some() {
                continue;
            }
            if job.result_disposition == ResultDisposition::Available
                && job.result.as_ref().is_some_and(|result| {
                    result.expires_at <= now
                        && (if result.transfers > 0 {
                            result
                                .transfer_allowance_deadline
                                .is_some_and(|deadline| deadline <= now)
                        } else {
                            result
                                .receipt_deadline
                                .is_none_or(|deadline| deadline <= now)
                        })
                })
            {
                job.result_disposition = ResultDisposition::Expired;
                if job.terminal_reserved {
                    job.terminal_reserved = false;
                    terminal_releases += 1;
                }
                expired_results.push(job.id.clone());
                if job
                    .result
                    .as_ref()
                    .is_some_and(|result| result.transfers == 0)
                {
                    let reservation = job.release_result_bytes();
                    state.result_reserved_bytes =
                        state.result_reserved_bytes.saturating_sub(reservation);
                }
            }
        }
        state.terminal_reservations = state
            .terminal_reservations
            .saturating_sub(terminal_releases);
        for job_id in expired_results {
            let _ = self.release_orphan_session_locked(state, &job_id);
        }
        self.collect_releasable_locked(state);
    }

    fn collect_releasable_locked(&self, state: &mut RuntimeState) {
        let removable = state
            .jobs
            .iter()
            .filter(|(_, job)| {
                job.native_store_event_original().is_none()
                    && !job.channel_open
                    && !job
                        .raw_request
                        .as_ref()
                        .is_some_and(request_registration::RawKnownBinding::in_flight)
                    && job.terminal()
                    && job
                        .result
                        .as_ref()
                        .is_none_or(|result| !result.retains_bytes())
                    && job.result_disposition != ResultDisposition::Available
            })
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in removable {
            if let Some(job) = state.jobs.remove(&id) {
                if job.terminal_reserved {
                    state.terminal_reservations = state.terminal_reservations.saturating_sub(1);
                }
                state.result_reserved_bytes = state
                    .result_reserved_bytes
                    .saturating_sub(job.result_reservation);
            }
        }
    }

    fn resource_report_locked(&self, state: &RuntimeState, revision: String) -> ResourceReport {
        let payload_memory = self.payload_memory.usage();
        ResourceReport {
            policy_revision: Some(revision),
            query_resources: Some(self.query_resource_status_locked(state)),
            usage: vec![
                resource_usage(
                    "worker",
                    "active-open-jobs",
                    u64::from(state.active.open),
                    0,
                    u64::from(state.policy.open_concurrency),
                ),
                resource_usage(
                    "worker",
                    "active-query-jobs",
                    u64::from(state.active.query),
                    0,
                    u64::from(state.policy.query_concurrency),
                ),
                resource_usage(
                    "worker",
                    "active-generation-jobs",
                    u64::from(state.active.generate),
                    0,
                    u64::from(state.policy.generate_concurrency),
                ),
                resource_usage(
                    "worker",
                    "active-live-read-jobs",
                    u64::from(state.active.live_read),
                    0,
                    u64::from(state.policy.live_read_concurrency),
                ),
                resource_usage(
                    "worker",
                    "execution-permits",
                    u64::from(state.active.execution_permits),
                    0,
                    u64::from(state.policy.query_concurrency),
                ),
                resource_usage(
                    "worker",
                    "queued-jobs",
                    state.queue.len() as u64,
                    0,
                    state.policy.queued_jobs as u64,
                ),
                resource_usage(
                    "worker",
                    "queued-parameter-bytes",
                    state.queued_parameter_bytes,
                    0,
                    state.policy.queued_parameter_bytes,
                ),
                resource_usage(
                    "worker",
                    "result-reserved-bytes",
                    state.result_reserved_bytes,
                    0,
                    state.policy.unclaimed_result_bytes,
                ),
                resource_usage(
                    "worker",
                    "terminal-reservations",
                    state.terminal_reservations as u64,
                    0,
                    state.policy.unclaimed_results as u64,
                ),
                resource_usage(
                    "worker",
                    "owned-payload-memory-bytes",
                    payload_memory.reserved,
                    0,
                    state.policy.owned_payload_memory_bytes,
                ),
                resource_usage(
                    "worker",
                    "owned-payload-operations",
                    payload_memory.operations as u64,
                    0,
                    state.policy.owned_payload_operations as u64,
                ),
                resource_usage(
                    "worker",
                    "retained-projections",
                    u64::from(state.retained_projection_active),
                    0,
                    u64::from(state.policy.retained_projection_concurrency),
                ),
                // Segments being frozen count with those waiting to be
                // fetched; in use may stand above a lowered limit.
                resource_usage(
                    "worker",
                    "staged-evidence-bytes",
                    self.staged_evidence.staged(),
                    0,
                    self.staged_evidence.limit(),
                ),
            ],
        }
    }

    fn lock(&self) -> Result<MutexGuard<'_, RuntimeState>, Status> {
        self.state
            .lock()
            .map_err(|_| Status::internal("Job runtime state is unavailable"))
    }
}

fn class_limit(policy: &JobRuntimePolicy, class: ScheduleClass) -> u32 {
    match class {
        ScheduleClass::Open => policy.open_concurrency,
        ScheduleClass::Query => policy.query_concurrency,
        ScheduleClass::Generate => policy.generate_concurrency,
        ScheduleClass::LiveRead => policy.live_read_concurrency,
    }
}

/// Whether the envelope of a Query Run that failed or was canceled with
/// partial evidence correlates with its Job as a successful Run's must, and
/// states no Results: its JSON within the result envelope bound, its route,
/// identity and frozen policy, resources and settings the Job's own, and a
/// Results at all, and the segment the adapter staged.
fn interrupted_run_correlates(
    job: &JobRecord,
    envelope: &QueryRunEnvelopeV1,
    json: &[u8],
    terminal: QueryRunTerminalV1,
    segment: &SealedEvidenceSegment,
) -> bool {
    let (Some(query), Some(target_kind)) =
        (job.declaration.query.as_ref(), job.target_kind.as_ref())
    else {
        return false;
    };
    job.class == ScheduleClass::Query
        && json.len() <= MAX_RESULT_ENVELOPE_BYTES
        && validate_query_run_envelope_v1(
            envelope,
            query,
            &job.declaration.operation_key,
            &job.declaration.function_id,
            &job.worker_group_id,
            &job.process_epoch,
            target_kind,
            terminal,
        )
        .is_ok()
        && envelope.run_id == job.id
        && envelope.job_policy_revision == job.policy.revision
        && envelope.job_policy == job.policy.values
        && envelope.admission_policy_revision == job.admission_policy_revision
        && job.query_resources.as_ref() == Some(&envelope.resources)
        && job.query_settings.as_ref() == Some(&envelope.settings)
        && envelope.result_coverage.is_none()
        && envelope.evidence_segment.bytes == segment.encoded_bytes()
        && envelope.evidence_segment.chunks == segment.chunk_count()
}

fn result_reference_matches(result: &ResultData, reference: &ResultReference) -> bool {
    reference.encoded_bytes == result.encoded_bytes
        && reference.object_sha256 == result.object_sha256
        && reference
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.as_deref())
            == result.published_session_id.as_deref()
        // The segment's identity outlives its chunks, so a late receipt of
        // a released result still matches.
        && reference.evidence_segment.as_ref()
            == result.evidence.as_ref().map(|evidence| &evidence.reference)
}

fn validate_owner_for_class(
    class: ScheduleClass,
    owner: &OwnerKey,
    session: Option<&SessionReference>,
) -> Result<(), Status> {
    let valid = match class {
        ScheduleClass::Open => owner.kind == OwnerKind::Open && session.is_none(),
        ScheduleClass::Generate => owner.kind == OwnerKind::Generation && session.is_none(),
        ScheduleClass::Query | ScheduleClass::LiveRead => {
            owner.kind == OwnerKind::Session
                && session
                    .and_then(|session| session.session_id.as_deref())
                    .is_some_and(|session_id| session_id == owner.owner_id)
        }
    };
    if valid {
        Ok(())
    } else {
        Err(Status::failed_precondition(
            "owner does not match the operation class",
        ))
    }
}

fn claim_private_request(
    state: &mut RuntimeState,
    request: &SubmitJobRequest,
    declaration: &OperationDeclarationV1,
) -> Result<ClaimedPrivateRequest, Status> {
    if let Some(reference) = &request.staged_input {
        if !request.inline_private_json.is_empty() {
            return Err(Status::invalid_argument(
                "inline and staged private input are mutually exclusive",
            ));
        }
        return claim_staged_input(state, reference, declaration.max_request_bytes as usize);
    }
    if request.inline_private_json.len() > declaration.max_request_bytes as usize {
        return Err(Status::resource_exhausted("private request is too large"));
    }
    let bytes = request.inline_private_json.clone();
    let total = bytes.len() as u64;
    let next = state
        .queued_parameter_bytes
        .checked_add(total)
        .ok_or_else(|| Status::resource_exhausted("queued parameter byte overflow"))?;
    if next > state.policy.queued_parameter_bytes {
        return Err(Status::resource_exhausted(
            "queued parameter byte capacity is full",
        ));
    }
    Ok(ClaimedPrivateRequest {
        bytes,
        total,
        staged: false,
    })
}

fn claim_staged_input(
    state: &mut RuntimeState,
    reference: &TransferReference,
    max_request_bytes: usize,
) -> Result<ClaimedPrivateRequest, Status> {
    let transfer_id = required_id(&reference.transfer_id, "transfer id")?;
    let staged = state
        .staged_inputs
        .remove(transfer_id)
        .ok_or_else(|| Status::not_found("staged input is absent"))?;
    if staged.total != reference.encoded_bytes || staged.digest != reference.object_sha256 {
        state.staged_inputs.insert(transfer_id.into(), staged);
        return Err(Status::failed_precondition("staged input identity changed"));
    }
    let (total, digest, expires_at, bytes) = match staged {
        StagedInput {
            total,
            digest,
            expires_at,
            state: StagedInputState::Ready(bytes),
        } => (total, digest, expires_at, bytes),
        staged => {
            state.staged_inputs.insert(transfer_id.into(), staged);
            return Err(Status::failed_precondition("staged input is incomplete"));
        }
    };
    if bytes.len() > max_request_bytes {
        state.staged_inputs.insert(
            transfer_id.into(),
            StagedInput {
                total,
                digest,
                expires_at,
                state: StagedInputState::Ready(bytes),
            },
        );
        return Err(Status::resource_exhausted("private request is too large"));
    }
    Ok(ClaimedPrivateRequest {
        bytes,
        total,
        staged: true,
    })
}

/// The result payload one Job reserves and may return. An operation declares
/// its fixed ceiling; the Job's frozen `resultPayloadMib` narrows it but never
/// refuses it (ADR-0142).
fn result_allowance(declaration: &OperationDeclarationV1, result_payload_mib: u64) -> u64 {
    u64::from(declaration.max_response_bytes).min(result_payload_mib.saturating_mul(MIB))
}

fn validate_job_policy(policy: Option<&JobPolicySnapshot>) -> Result<AcceptedJobPolicy, Status> {
    let policy = policy.ok_or_else(|| Status::invalid_argument("Job policy is required"))?;
    let revision = required_id(&policy.settings_revision, "settings revision")?;
    let document_revision = parse_worker_policy_revision_v1(revision)
        .ok_or_else(|| Status::invalid_argument("settings revision is invalid"))?;
    let schema = policy
        .policy_schema_sha256
        .as_deref()
        .filter(|schema| valid_sha256_hex(schema))
        .ok_or_else(|| Status::invalid_argument("policy schema identity is required"))?;
    let expected = worker_job_policy_schema_sha256_v1();
    if schema != expected.0 {
        return Err(Status::failed_precondition("Job policy schema mismatch"));
    }
    let values = decode_worker_job_policy_v1(&policy.values)
        .map_err(|_| Status::invalid_argument("Job policy values are invalid"))?;
    Ok(AcceptedJobPolicy {
        revision: revision.into(),
        document_revision,
        values,
    })
}

fn validate_call_policy(policy: Option<&CallPolicySnapshot>) -> Result<AcceptedCallPolicy, Status> {
    let policy = policy.ok_or_else(|| Status::invalid_argument("Call policy is required"))?;
    let revision = required_id(&policy.settings_revision, "settings revision")?;
    let document_revision = parse_worker_policy_revision_v1(revision)
        .ok_or_else(|| Status::invalid_argument("settings revision is invalid"))?;
    let schema = policy
        .policy_schema_sha256
        .as_deref()
        .filter(|schema| valid_sha256_hex(schema))
        .ok_or_else(|| Status::invalid_argument("policy schema identity is required"))?;
    if schema != worker_job_policy_schema_sha256_v1().0 {
        return Err(Status::failed_precondition("Call policy schema mismatch"));
    }
    let values = decode_worker_call_policy_v1(&policy.values)
        .map_err(|_| Status::invalid_argument("Call policy values are invalid"))?;
    Ok(AcceptedCallPolicy {
        document_revision,
        values,
    })
}

fn take_execution_locked(
    state: &mut RuntimeState,
    job_id: &str,
) -> Result<ExecutionLaunch, Status> {
    let job = state
        .jobs
        .get_mut(job_id)
        .ok_or_else(|| Status::not_found("unknown Job"))?;
    // Native adapter cloning is independently prepaid before taking ANY
    // moved child or constructing a clone. Legacy/ordinary jobs remain None.
    let native_payment = native_admission::NativeAdapterPayment::prepare(job)
        .map_err(|_| Status::failed_precondition("native adapter construction refused"))?;
    let private_request = job
        .private_request
        .take()
        .ok_or_else(|| Status::internal("Job parameters were already consumed"))?;
    state.queued_parameter_bytes = state
        .queued_parameter_bytes
        .saturating_sub(job.parameter_bytes);
    job.parameter_bytes = 0;
    let reader = job
        .reader
        .as_mut()
        .map(|reader| -> Result<_, Status> {
            let plan = reader.plan.take().ok_or_else(|| {
                Status::failed_precondition("Reader metadata import was already launched")
            })?;
            Ok(crate::reader_job::ReaderLaunch {
                plan,
                execution: reader
                    .execution
                    .begin_import()
                    .map_err(hdfs_execution_status)?,
                gate: reader.gate.clone().ok_or_else(|| {
                    Status::failed_precondition("Reader supply attempt is closed")
                })?,
            })
        })
        .transpose()?;
    Ok(ExecutionLaunch {
        reader,
        job: AdapterJob {
            job_id: job.id.clone(),
            operation_key: job.declaration.operation_key.clone(),
            function_id: job.declaration.function_id.clone(),
            worker_group_id: job.worker_group_id.clone(),
            process_epoch: job.process_epoch.clone(),
            owner: job.owner.clone(),
            session_id: job.session_id.clone(),
            private_request,
            query_settings: job.query_settings.clone(),
            query_resources: job.query_resources.clone(),
            query_memory: job.query_memory.clone(),
            local_execution: job
                .local_execution
                .as_ref()
                .map(LocalExecutionOwner::launch)
                .transpose()
                .map_err(|_| Status::unavailable("localExecutionAccountingFault"))?,
            hdfs_execution: job.reader.as_ref().map(|reader| reader.execution.handle()),
            hdfs_native_bases: None,
            reader_input: None,
            policy_revision: job.policy.revision.clone(),
            job_policy: job.policy.values,
            admission_policy_revision: job.admission_policy_revision.clone(),
            target_kind: job.target_kind.clone(),
            result_policy: AdapterResultPolicy {
                rows: job.policy.values.result_rows,
                batch_summaries: job.policy.values.result_batch_summaries,
                cell_characters: job.policy.values.result_cell_characters,
                payload_bytes: result_allowance(
                    &job.declaration,
                    job.policy.values.result_payload_mib,
                ),
            },
            read_policy: AdapterReadPolicy {
                session_retained_mib: job.policy.values.open_read.session_retained_mib,
                process_retained_mib: job.policy.values.open_read.process_retained_mib,
                process_sessions: job.policy.values.open_read.process_sessions,
                open_deadline_seconds: job.policy.values.open_read.open_deadline_seconds,
                evidence_window_rows: job.policy.values.open_read.evidence_window_rows,
            },
            source: job.source.clone(),
            credential: job.credential.take(),
            output_authority: job.output_authority.clone(),
            _native_payment: native_payment,
        },
        cancellation: job.cancellation.clone(),
        publication: job.publication.clone(),
        execution_timeout: match job.class {
            ScheduleClass::Query => job.policy.values.query_execution_seconds,
            ScheduleClass::Generate => job.policy.values.generate_execution_seconds,
            ScheduleClass::Open | ScheduleClass::LiveRead => None,
        }
        .map(Duration::from_secs),
        cancel_drain: Duration::from_secs(job.policy.values.cancel_drain_seconds),
        // The Job policy froze this Run's `runMetricsMib` (ADR-0181 decision 4).
        run_evidence_budget: (job.class == ScheduleClass::Query)
            .then_some(job.policy.values.run_metrics_mib.saturating_mul(MIB)),
        capture: job.capture.clone(),
    })
}

fn hdfs_execution_status(error: crate::HdfsExecutionError) -> Status {
    match error {
        crate::HdfsExecutionError::Capacity => {
            Status::resource_exhausted("Reader original resource share exhausted")
        }
        crate::HdfsExecutionError::Deadline => {
            Status::deadline_exceeded("Reader original operation expired")
        }
        crate::HdfsExecutionError::Authority => {
            Status::failed_precondition("Reader original authority ended")
        }
        crate::HdfsExecutionError::Invariant => {
            Status::unavailable("Reader original accounting fault")
        }
    }
}
fn hdfs_execution_failure(error: crate::HdfsExecutionError) -> AdapterFailure {
    let code = match error {
        crate::HdfsExecutionError::Capacity => "readerResourceLimit",
        crate::HdfsExecutionError::Deadline => "readerDeadline",
        crate::HdfsExecutionError::Authority => "readerAuthorityEnded",
        crate::HdfsExecutionError::Invariant => "readerAccountingFault",
    };
    AdapterFailure::new(code, "reader")
}

fn source_allowed_for_declaration(
    source: &AdapterSourceAuthority,
    declaration: &OperationDeclarationV1,
) -> bool {
    // A plugin reads a captured copy only when it declares the source; a
    // copy never satisfies a local-file or remote declaration (ADR-0242).
    if source.is_captured_copy() {
        declaration
            .required_authority
            .contains(&OperationAuthorityKindV1::CapturedCopyRead)
    } else if source.is_remote() {
        declaration
            .required_authority
            .contains(&OperationAuthorityKindV1::RemoteRead)
    } else {
        match source.local_form() {
            Some(AdapterLocalSourceForm::StandaloneFile) => declaration
                .required_authority
                .contains(&OperationAuthorityKindV1::LocalFileRead),
            Some(
                AdapterLocalSourceForm::TableRoot | AdapterLocalSourceForm::TableRootWithMetadata,
            ) => declaration
                .required_authority
                .contains(&OperationAuthorityKindV1::LocalDirectoryRead),
            None => false,
        }
    }
}

fn release_running_resources(
    state: &mut RuntimeState,
    job_id: &str,
    ledger: &QueryMemoryLedger,
) -> Result<(), Status> {
    let failure = || {
        ledger.poison();
        Status::unavailable("queryResourceAccountingFault")
    };
    reader::retire_unlaunched_reader(state, job_id)?;
    let job = state.jobs.get(job_id).ok_or_else(failure)?;
    // Validate every decrement before closing the account or releasing any
    // capacity. An invariant fault preserves all outstanding reservations.
    let units = if job.units_reserved {
        let weight = job
            .query_resources
            .as_ref()
            .ok_or_else(failure)?
            .execution_weight;
        state
            .query_resources
            .units_in_use
            .checked_sub(weight)
            .ok_or_else(failure)?
    } else {
        state.query_resources.units_in_use
    };
    let active = if job.slot_reserved {
        Some(
            state
                .active
                .get(job.class)
                .checked_sub(1)
                .ok_or_else(failure)?,
        )
    } else {
        None
    };
    let permits = if job.slot_reserved && job.declaration.requires_execution_permit {
        state
            .active
            .execution_permits
            .checked_sub(1)
            .ok_or_else(failure)?
    } else {
        state.active.execution_permits
    };
    let parameters = state
        .queued_parameter_bytes
        .checked_sub(job.parameter_bytes)
        .ok_or_else(failure)?;
    let local_active = if job.local_execution.is_some() {
        if !job.slot_reserved || job.class != ScheduleClass::LiveRead {
            return Err(Status::unavailable("localExecutionAccountingFault"));
        }
        state
            .active
            .local_live_read
            .checked_sub(1)
            .ok_or_else(|| Status::unavailable("localExecutionAccountingFault"))?
    } else {
        state.active.local_live_read
    };
    // Close the unique local owner before any slot or terminal capacity is
    // released. Awaiting-credentials may retire an unlaunched empty account.
    if let Some(owner) = &job.local_execution {
        owner
            .close()
            .map_err(|_| Status::unavailable("localExecutionAccountingFault"))?;
    }
    let peaks = job
        .query_memory
        .as_ref()
        .map(|account| account.close_with_peaks())
        .transpose()
        .map_err(|_| failure())?;
    let job = state.jobs.get_mut(job_id).ok_or_else(failure)?;
    job.diagnostic_peak = peaks.map(|p| p.query);
    job.diagnostic_cohort_peak = peaks.map(|p| p.cohort);
    job.query_memory = None;
    job.local_execution = None;
    state.active.local_live_read = local_active;
    state.query_resources.units_in_use = units;
    job.units_reserved = false;
    if let Some(active) = active {
        match job.class {
            ScheduleClass::Open => state.active.open = active,
            ScheduleClass::Query => state.active.query = active,
            ScheduleClass::Generate => state.active.generate = active,
            ScheduleClass::LiveRead => state.active.live_read = active,
        }
    }
    state.active.execution_permits = permits;
    job.slot_reserved = false;
    state.queued_parameter_bytes = parameters;
    job.parameter_bytes = 0;
    job.private_request = None;
    job.credential_request = None;
    job.credential = None;
    Ok(())
}

fn flush_pending_progress(job: &mut JobRecord, now: Instant) {
    if let Some(progress) = job.pending_progress.take() {
        job.progress = Some(progress);
        job.progress_updated_at = Some(now);
    }
    job.progress_flush_scheduled = false;
}

fn valid_generation_progress_transition(
    previous: Option<&JobProgress>,
    next: &JobProgress,
) -> bool {
    let (Some(acknowledged_rows), Some(completed_outputs), Some(total_outputs)) = (
        next.acknowledged_rows,
        next.completed_outputs,
        next.total_outputs,
    ) else {
        return false;
    };
    if total_outputs == 0
        || total_outputs as usize > MAX_GENERATED_OUTPUTS
        || completed_outputs > total_outputs
        || next.completed.as_deref() != Some(completed_outputs.to_string().as_str())
        || next.total.as_deref() != Some(total_outputs.to_string().as_str())
        || next.current_table.is_some() != next.current_format.is_some()
        || !matches!(
            next.phase.as_deref(),
            Some("preparing" | "generating" | "verifying" | "publishing" | "cleaning")
        )
    {
        return false;
    }
    previous.is_none_or(|previous| {
        let rows_continue = previous
            .acknowledged_rows
            .is_some_and(|value| acknowledged_rows >= value);
        // Rows are counted within the current output. The next writer starts
        // at zero after the prior output has advanced the completed count.
        let next_output_starts = acknowledged_rows == 0
            && next.phase.as_deref() == Some("generating")
            && previous.current_table.is_some()
            && next.current_table.is_some()
            && (previous.current_table != next.current_table
                || previous.current_format != next.current_format)
            && previous.completed_outputs.is_some_and(|value| {
                value > 0 && value == completed_outputs && value < total_outputs
            });
        (rows_continue || next_output_starts)
            && previous
                .completed_outputs
                .is_some_and(|value| completed_outputs >= value)
            && previous.total_outputs == Some(total_outputs)
    })
}

fn decode_credential(
    generation: &str,
    material: prisena_format_plugin_contract::grpc_wire::CredentialMaterial,
    now_unix_seconds: u64,
) -> Result<AdapterCredential, Status> {
    match CredentialKind::try_from(material.kind)
        .ok()
        .filter(|kind| *kind != CredentialKind::Unspecified)
        .ok_or_else(|| Status::invalid_argument("credential kind is required"))?
    {
        CredentialKind::Anonymous => {
            if !material.access_key_id.is_empty()
                || !material.secret_access_key.is_empty()
                || !material.session_token.is_empty()
            {
                return Err(Status::invalid_argument(
                    "anonymous credentials carry secret material",
                ));
            }
            if material
                .expires_unix_seconds
                .is_some_and(|expires| expires <= now_unix_seconds)
            {
                return Err(Status::failed_precondition("credentials are expired"));
            }
            Ok(AdapterCredential::Anonymous {
                generation: generation.into(),
                expires_unix_seconds: material.expires_unix_seconds,
            })
        }
        CredentialKind::AwsStatic => {
            if material.access_key_id.is_empty()
                || material.access_key_id.len() > MAX_CREDENTIAL_ACCESS_KEY_BYTES
                || material.secret_access_key.is_empty()
                || material.secret_access_key.len() > MAX_CREDENTIAL_SECRET_BYTES
                || material.session_token.len() > MAX_CREDENTIAL_TOKEN_BYTES
            {
                return Err(Status::invalid_argument(
                    "static credential component is invalid",
                ));
            }
            if material
                .expires_unix_seconds
                .is_some_and(|expires| expires <= now_unix_seconds)
            {
                return Err(Status::failed_precondition("credentials are expired"));
            }
            Ok(AdapterCredential::AwsStatic {
                generation: generation.into(),
                access_key_id: Zeroizing::new(material.access_key_id),
                secret_access_key: Zeroizing::new(material.secret_access_key),
                session_token: Zeroizing::new(material.session_token),
                expires_unix_seconds: material.expires_unix_seconds,
            })
        }
        CredentialKind::Unspecified => unreachable!(),
    }
}

fn ack(disposition: AckDisposition, revision: impl Into<String>) -> ControlAck {
    ControlAck {
        disposition: disposition as i32,
        state_revision: Some(revision.into()),
    }
}

fn resource_usage(
    scope: &str,
    resource: &str,
    in_use: u64,
    reserved: u64,
    limit: u64,
) -> ResourceUsage {
    ResourceUsage {
        scope: Some(scope.into()),
        resource: Some(resource.into()),
        in_use,
        reserved,
        limit: Some(limit),
    }
}

fn adapter_status(failure: AdapterFailure) -> Status {
    failure.into_operation_failure().into_status()
}

fn required_id<'a>(value: &'a Option<String>, subject: &str) -> Result<&'a str, Status> {
    required_id_from_string(value.as_ref(), subject)
}

fn required_id_from_string<'a>(
    value: Option<&'a String>,
    subject: &str,
) -> Result<&'a str, Status> {
    value
        .map(String::as_str)
        .filter(|value| valid_wire_id(value, 128))
        .ok_or_else(|| Status::invalid_argument(format!("{subject} is required")))
}

fn safe_value(value: &str, maximum: usize) -> String {
    if !value.is_empty() && value.len() <= maximum && value.is_ascii() {
        value.into()
    } else {
        "invalid".into()
    }
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

fn projection_memory_status(error: crate::ProjectionMemoryError) -> Status {
    match error {
        crate::ProjectionMemoryError::Capacity => {
            Status::resource_exhausted("retained projection memory capacity is full")
        }
        crate::ProjectionMemoryError::Canceled => {
            Status::cancelled("retained projection call was canceled")
        }
        crate::ProjectionMemoryError::Shutdown => Status::unavailable("Worker is shutting down"),
        crate::ProjectionMemoryError::Closed | crate::ProjectionMemoryError::Foreign => {
            Status::failed_precondition("retained projection context is invalid")
        }
        crate::ProjectionMemoryError::Invariant => {
            Status::unavailable("retained projection memory accounting fault")
        }
    }
}

fn payload_memory_failure(error: crate::PayloadMemoryError) -> AdapterFailure {
    let code = match error {
        crate::PayloadMemoryError::Capacity => "resultMemoryCapacity",
        crate::PayloadMemoryError::Canceled => "canceled",
        crate::PayloadMemoryError::Shutdown => "workerShuttingDown",
        crate::PayloadMemoryError::Closed | crate::PayloadMemoryError::Foreign => {
            "resultMemoryInvalid"
        }
        crate::PayloadMemoryError::Invariant => "resultMemoryAccountingFault",
    };
    AdapterFailure::new(code, "result")
}

impl AdapterJob {
    pub fn take_hdfs_native_bases(
        &mut self,
        context: &JobExecutionContext,
    ) -> Result<crate::HdfsSessionNativeBases, crate::HdfsExecutionError> {
        let actual = self
            .hdfs_execution
            .as_ref()
            .ok_or(crate::HdfsExecutionError::Authority)?;
        context.validate_original_hdfs_execution(actual)?;
        self.hdfs_native_bases
            .as_ref()
            .ok_or(crate::HdfsExecutionError::Authority)?
            .validate(context)?;
        self.hdfs_native_bases
            .take()
            .ok_or(crate::HdfsExecutionError::Authority)
    }
}
impl RetainedProjectionRequest {
    pub fn take_native_hdfs_base(
        &mut self,
    ) -> Result<crate::NativeProjectionBaseUse, crate::PayloadMemoryError> {
        self.hdfs_session
            .as_ref()
            .ok_or(crate::PayloadMemoryError::Foreign)?
            .validate(self)?;
        crate::native_hdfs_context::validate_projection_base(
            self,
            self.native_base
                .as_ref()
                .ok_or(crate::PayloadMemoryError::Foreign)?,
        )?;
        self.native_base
            .take()
            .ok_or(crate::PayloadMemoryError::Foreign)
    }
}

// SAFETY: actual same-connection literal9B identity selects a prior original
// canonical scope. Separate installed-source Ready is checked BEFORE payload,
// HPACK/decoder/Prost constructors. Missing source coverage never falls ordinary.
unsafe impl tonic::transport::server::NativeCurrentReadResolver for JobRuntime {
    fn adopt_raw_staging_on_server(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        proof: &tonic::transport::server::NativeRawReadStageProof,
    ) -> Result<
        Option<tonic::transport::server::NativeRawStagePriorCustody>,
        tonic::transport::server::NativeCurrentReadError,
    > {
        use tonic::transport::server::{
            NativeCurrentReadError, NativeRawStagePriorCustody, NativeServerLane,
        };
        self.check_native_server_origin(lane)?;
        if self.process_source.is_some() {
            if lane == NativeServerLane::Bulk {
                return Ok(None);
            }
            let expected = crate::native_worker_fixed_epoch_stage_requirements();
            if proof.requested_layout() != expected.raw_stage
                || proof.fixed_ipc_bytes() != expected.raw_stage_ipc
            {
                return Err(NativeCurrentReadError);
            }
            let sink = self
                .state
                .lock()
                .map_err(|_| NativeCurrentReadError)?
                .native_origin_sink
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
                .ok_or(NativeCurrentReadError)?;
            sink.check_raw_stage_proof(lane, proof)?;
            // SAFETY: actual inherited startup imported independently compiled
            // process original; Host RemoteRawStage token preceded child spawn
            // and survives true remote epoch reap. Body144 stays independent.
            return unsafe {
                NativeRawStagePriorCustody::from_remote_source_checked_process_epoch_original(
                    proof,
                    self.context.connection_epoch,
                )
                .map(Some)
            };
        }

        // Hook installation also covers actual ordinary setup and Bulk. These
        // paths have no raw sponsor to adopt. Returning None here cannot grant
        // ordinary body routing: FramedRead still refuses Required(raw) DATA
        // without both a real raw prior and the actual prepared source role.
        if lane == NativeServerLane::Bulk
            || !self
                .native_predecode_profile
                .get()
                .copied()
                .is_some_and(crate::source_metadata::NativePredecodeSelection::is_raw_reading)
        {
            return Ok(None);
        }
        // The actual Host source committed independently reserved REMOTE stage
        // principal before its true ordinal1 send, then awaited the real PING
        // ACK before opening this HTTP stream. Drain/validate the same source;
        // no first-pending account, local Host charge or old PING8 is borrowed.
        self.before_control_copy()
            .map_err(|_| NativeCurrentReadError)?;
        let (sink, header, deadline) = {
            let state = self.state.lock().map_err(|_| NativeCurrentReadError)?;
            let sink = state
                .native_origin_sink
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
                .ok_or(NativeCurrentReadError)?;
            let (header, deadline) = state
                .jobs
                .native_prejobs
                .remote_raw_stage_sponsor()
                .map_err(|_| NativeCurrentReadError)?;
            (sink, header, deadline)
        };
        sink.check_raw_stage_proof(lane, proof)?;
        if deadline == 0 || self.context.connection_epoch == 0 {
            return Err(NativeCurrentReadError);
        }
        // SAFETY: actual immutable ordinal1 Header/original/profile validation
        // and same physical connection/complete source getter are joined above.
        // Fixed Host caller owns a DISTINCT original remote reserve before144
        // until actual Worker epoch reap. This is attribution only: no local
        // Charge credit, Scope, current input or Source8/Ready is constructed.
        unsafe {
            NativeRawStagePriorCustody::from_remote_source_checked_metadata_header_original(
                proof,
                header,
                self.context.connection_epoch,
            )
            .map(Some)
        }
    }
    fn raw_message_kind_on_server(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        stream: u32,
    ) -> Result<
        Option<tonic::transport::server::NativeRawPrefixKind>,
        tonic::transport::server::NativeCurrentReadError,
    > {
        use tonic::transport::server::{
            NativeCurrentReadError, NativeRawPrefixKind, NativeServerLane,
        };
        self.check_native_server_origin(lane)?;
        match lane {
            NativeServerLane::Control => self
                .raw_request_stream_matches(stream)
                .map(|raw| raw.then_some(NativeRawPrefixKind::Request))
                .map_err(|_| NativeCurrentReadError),
            NativeServerLane::Bulk => Ok(None),
        }
    }
    fn prepare_raw_prefix_on_server(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        stream: u32,
        kind: tonic::transport::server::NativeRawPrefixKind,
        prefix: &[u8],
    ) -> Result<
        tonic::transport::server::NativeRawPrefixScope,
        tonic::transport::server::NativeCurrentReadError,
    > {
        use tonic::transport::server::{
            NativeCurrentReadError, NativeRawPrefixKind, NativeRawPrefixScope, NativeServerLane,
        };
        self.check_native_server_origin(lane)?;
        if lane != NativeServerLane::Control || kind != NativeRawPrefixKind::Request {
            return Err(NativeCurrentReadError);
        }
        let prefix: &[u8; prisena_format_plugin_contract::native_job_request_prefix::PREFIX_BYTES] =
            prefix.try_into().map_err(|_| NativeCurrentReadError)?;
        match self.prepare_raw_request_on_stream(stream, prefix) {
            Ok(request_registration::PreparedRawRequest::Bound(original)) => {
                Ok(NativeRawPrefixScope::Bound(original))
            }
            Ok(request_registration::PreparedRawRequest::RegisteredOrdinary) => {
                Ok(NativeRawPrefixScope::RegisteredOrdinary)
            }
            Ok(request_registration::PreparedRawRequest::KnownEnded) => {
                Ok(NativeRawPrefixScope::Discard)
            }
            Err(request_registration::RequestAuthorityError::Busy) => {
                Ok(NativeRawPrefixScope::SourcePending)
            }
            Err(_) => Err(NativeCurrentReadError),
        }
    }
    fn raw_discard_chunk_on_server(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        stream: u32,
        prefix: &[u8],
        chunk: &[u8],
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::{NativeCurrentReadError, NativeServerLane};
        self.check_native_server_origin(lane)?;
        if lane != NativeServerLane::Control {
            return Err(NativeCurrentReadError);
        }
        self.append_raw_known_discard(stream, prefix, chunk)
            .map_err(|_| NativeCurrentReadError)
    }
    fn finish_raw_discard_on_server(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        stream: u32,
        prefix: &[u8],
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::{NativeCurrentReadError, NativeServerLane};
        self.check_native_server_origin(lane)?;
        if lane != NativeServerLane::Control {
            return Err(NativeCurrentReadError);
        }
        self.finish_raw_known_discard(stream, prefix)
            .map_err(|_| NativeCurrentReadError)
    }
    fn check_raw_message_current_on_server(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        stream: u32,
        kind: tonic::transport::server::NativeRawPrefixKind,
        prefix: &[u8],
        expected: Option<&bytes::native_funding::ScopeRef>,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::{
            NativeCurrentReadError, NativeRawPrefixKind, NativeServerLane,
        };
        self.check_native_server_origin(lane)?;
        if lane != NativeServerLane::Control || kind != NativeRawPrefixKind::Request {
            return Err(NativeCurrentReadError);
        }
        self.check_prepared_raw_request_current(stream, prefix, expected)
            .map_err(|_| NativeCurrentReadError)
    }
    fn server_connection_origin(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        origin: tonic::transport::server::NativeConnectionOrigin,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        let sink = self
            .state
            .lock()
            .map_err(|_| tonic::transport::server::NativeCurrentReadError)?
            .native_origin_sink
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .ok_or(tonic::transport::server::NativeCurrentReadError)?;
        sink.capture(lane, origin)
    }
    fn adopt_ping_staging_on_server(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        proof: &tonic::transport::server::NativePingOrdinaryStageProof,
    ) -> Result<
        Option<tonic::transport::server::NativePingStagePriorCustody>,
        tonic::transport::server::NativeCurrentReadError,
    > {
        use tonic::transport::server::{
            NativeCurrentReadError, NativePingEpochStage, NativePingStagePriorCustody,
        };

        if self.process_source.is_some() {
            self.check_native_server_origin(lane)?;
            let expected = crate::native_worker_fixed_epoch_stage_requirements();
            if proof.requested_layout() != expected.ping_stage {
                return Err(NativeCurrentReadError);
            }
            let sink = self
                .state
                .lock()
                .map_err(|_| NativeCurrentReadError)?
                .native_origin_sink
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
                .ok_or(NativeCurrentReadError)?;
            sink.check_ping_stage_proof(lane, proof)?;
            // SAME remote Host PingStages token covers both exact boxes; no
            // second Worker Shared debit or zero metadata-header substitute.
            return unsafe {
                NativePingStagePriorCustody::from_process_epoch_original(
                    proof,
                    self.context.connection_epoch,
                )
                .map(Some)
            };
        }
        self.before_control_copy()
            .map_err(|_| NativeCurrentReadError)?;
        let state = self.state.lock().map_err(|_| NativeCurrentReadError)?;
        let sink = state
            .native_origin_sink
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .ok_or(NativeCurrentReadError)?;
        sink.check_ping_stage_proof(lane, proof)?;
        if proof.requested_layout() != NativePingEpochStage::requested_layout() {
            return Err(NativeCurrentReadError);
        }
        let Some(original) = state.jobs.native_prejobs.epoch_ping_original() else {
            return Ok(None);
        };
        // SAFETY: SAME actual once-sent metadata/frame/header/static-profile
        // observer bound first epoch original; trusted producer's real prior
        // loan preceded144. Actual source ordinary-born slot/origin/lane and
        // complete source Layout independently checked. This mints no money.
        unsafe {
            NativePingStagePriorCustody::from_source_checked_original(
                proof,
                original.frozen_metadata_sha256,
                self.context.connection_epoch,
            )
            .map(Some)
        }
    }
    fn before_ping_on_server(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        selector: &[u8; 8],
        ack: bool,
    ) -> Result<
        tonic::transport::server::NativePingReadScope,
        tonic::transport::server::NativeCurrentReadError,
    > {
        use tonic::transport::server::{NativeCurrentReadError, NativeServerLane};
        self.check_native_server_origin(lane)?;
        if ack {
            return Err(NativeCurrentReadError);
        }
        let mut state = self.state.lock().map_err(|_| NativeCurrentReadError)?;
        let epoch = self
            .context
            .worker_epoch
            .as_deref()
            .ok_or(NativeCurrentReadError)?;
        match lane {
            NativeServerLane::Control => state
                .jobs
                .native_prejobs
                .resolve_ping(selector, epoch)
                .map_err(|_| NativeCurrentReadError),
            NativeServerLane::Bulk => self
                .resolve_native_current_ping_locked(&mut state, selector)
                .map_err(|_| NativeCurrentReadError),
        }
    }
    fn before_frame_on_server(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        header: &[u8; 9],
    ) -> Result<
        Option<bytes::native_funding::ScopeRef>,
        tonic::transport::server::NativeCurrentReadError,
    > {
        self.check_native_server_origin(lane)?;
        match lane {
            tonic::transport::server::NativeServerLane::Control => Ok(None),
            tonic::transport::server::NativeServerLane::Bulk => self.before_frame(header),
        }
    }
    fn expected_write_scope_on_server(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        id: u32,
    ) -> Result<
        Option<bytes::native_funding::ScopeRef>,
        tonic::transport::server::NativeCurrentReadError,
    > {
        self.check_native_server_origin(lane)?;
        match lane {
            tonic::transport::server::NativeServerLane::Control => Ok(None),
            tonic::transport::server::NativeServerLane::Bulk => self.expected_write_scope(id),
        }
    }
    fn expected_header_write_scope_on_server(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        id: u32,
    ) -> Result<
        Option<bytes::native_funding::ScopeRef>,
        tonic::transport::server::NativeCurrentReadError,
    > {
        self.check_native_server_origin(lane)?;
        match lane {
            tonic::transport::server::NativeServerLane::Control => {
                // Independent writer expectation: actual registry binding and
                // canonical process source, not a HeaderMap or received scope.
                self.process_raw_response_header_write_scope(id)
            }
            tonic::transport::server::NativeServerLane::Bulk => self.expected_write_scope(id),
        }
    }
    fn before_raw_message_on_server(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        id: u32,
        raw: &[u8],
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        self.check_native_server_origin(lane)?;
        match lane {
            tonic::transport::server::NativeServerLane::Control => {
                Err(tonic::transport::server::NativeCurrentReadError)
            }
            tonic::transport::server::NativeServerLane::Bulk => self.before_raw_message(id, raw),
        }
    }
    fn before_frame(
        &self,
        header: &[u8; 9],
    ) -> Result<
        Option<bytes::native_funding::ScopeRef>,
        tonic::transport::server::NativeCurrentReadError,
    > {
        use tonic::transport::server::NativeCurrentReadError;
        let mut state = self.state.lock().map_err(|_| NativeCurrentReadError)?;
        if state.shutting_down {
            return Err(NativeCurrentReadError);
        }
        let id = u32::from_be_bytes(
            header[5..9]
                .try_into()
                .map_err(|_| NativeCurrentReadError)?,
        ) & 0x7fff_ffff;
        if self
            .no_import_stream_locked(&state, id)
            .map_err(|_| NativeCurrentReadError)?
        {
            return Err(NativeCurrentReadError);
        }
        let scope = state
            .native_currents
            .canonical_scope_for_stream(self.context.connection_epoch, id)
            .map_err(|_| NativeCurrentReadError)?;
        let Some(scope) = scope else {
            return Ok(None);
        };
        state
            .native_currents
            .ready_for_bound_frame(self.context.connection_epoch, id, header[3])
            .map_err(|_| NativeCurrentReadError)?;
        if header[3] == 1 {
            let selected = state
                .native_currents
                .bind_actual_headers(self.context.connection_epoch, header)
                .map_err(|_| NativeCurrentReadError)?;
            if selected.is_none() {
                return Err(NativeCurrentReadError);
            }
        }
        Ok(Some(scope))
    }
    fn expected_write_scope(
        &self,
        id: u32,
    ) -> Result<
        Option<bytes::native_funding::ScopeRef>,
        tonic::transport::server::NativeCurrentReadError,
    > {
        use tonic::transport::server::NativeCurrentReadError;
        let state = self.state.lock().map_err(|_| NativeCurrentReadError)?;
        if state.shutting_down {
            return Err(NativeCurrentReadError);
        }
        if self
            .no_import_stream_locked(&state, id)
            .map_err(|_| NativeCurrentReadError)?
        {
            return Err(NativeCurrentReadError);
        }
        let scope = state
            .native_currents
            .canonical_scope_for_stream(self.context.connection_epoch, id)
            .map_err(|_| NativeCurrentReadError)?;
        if scope.is_some() {
            state
                .native_currents
                .ready_write_for_stream(self.context.connection_epoch, id)
                .map_err(|_| NativeCurrentReadError)?;
        }
        Ok(scope)
    }
    fn before_raw_message(
        &self,
        id: u32,
        raw: &[u8],
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::NativeCurrentReadError;
        let mut state = self.state.lock().map_err(|_| NativeCurrentReadError)?;
        if state.shutting_down {
            return Err(NativeCurrentReadError);
        }
        state
            .native_currents
            .ready_for_stream(self.context.connection_epoch, id)
            .map_err(|_| NativeCurrentReadError)?;
        state
            .native_currents
            .validate_actual_raw_message(self.context.connection_epoch, id, raw)
            .map_err(|_| NativeCurrentReadError)
    }
}

async fn watch_query_memory_source(
    weak: std::sync::Weak<JobRuntime>,
    memory: Arc<QueryMemoryLedger>,
    shutdown: CancellationToken,
) {
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            _ = memory.changed().notified() => {}
        }
        let Some(runtime) = weak.upgrade() else {
            break;
        };
        if memory.usage().fault {
            shutdown.cancel();
            break;
        }
        let launches = {
            let Ok(mut state) = runtime.lock() else {
                shutdown.cancel();
                break;
            };
            match runtime.select_launches_locked(&mut state) {
                Ok(launches) => launches,
                Err(_) => {
                    shutdown.cancel();
                    break;
                }
            }
        };
        runtime.spawn_launches(launches);
        runtime.state_changed.notify_waiters();
    }
}
pub(crate) fn native_query_watcher_source_layouts() -> (
    std::alloc::Layout,
    [tokio::native_current_funding::NativeUnitTaskLayouts; 2],
) {
    fn quote<F: std::future::Future<Output = ()> + Send + 'static>(
        _: fn(std::sync::Weak<JobRuntime>, Arc<QueryMemoryLedger>, CancellationToken) -> F,
    ) -> (
        std::alloc::Layout,
        [tokio::native_current_funding::NativeUnitTaskLayouts; 2],
    ) {
        (
            std::alloc::Layout::new::<F>(),
            [
                tokio::native_current_funding::unit_task_requested_layouts::<F>(),
                tokio::native_current_funding::unit_task_multi_thread_requested_layouts::<F>(),
            ],
        )
    }
    quote(watch_query_memory_source)
}

impl JobRuntime {
    pub(crate) fn has_process_source_base_storage(
        &self,
        storage: &prisena_format_plugin_contract::connection_control_base::StructuralCustodyStorage,
    ) -> bool {
        self.process_source.as_ref().is_some_and(|source| {
            let actual = source.base().clone_storage();
            actual.identity == storage.base.identity
                && Arc::ptr_eq(&actual.ledger.owner, &storage.base.ledger.owner)
        })
    }
}

impl JobRuntime {
    pub(crate) fn native_raw_process_source(
        &self,
    ) -> Option<crate::projection_memory::ProcessSourceFunding> {
        self.process_source.clone()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    include!("job/request_registration_tests.rs");
    include!("job/native_store_tests.rs");
    #[tokio::test]
    async fn first_expired_native_preparation_seals_only_native_epoch_and_ordinary_job_continues() {
        use std::os::fd::AsFd;
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
        runtime.set_native_predecode_profile(crate::source_metadata::tests::compiled_predecode);
        let epoch = runtime.context.worker_epoch.as_deref().unwrap();
        let (fd, frame) =
            crate::source_metadata::tests::pregrant_fixture_with(Some(1), Some(epoch));
        let mut bytes = [0; prisena_format_plugin_contract::reader_pregrant::PREGRANT_FRAME_BYTES];
        frame.encode(&mut bytes).unwrap();
        HOST_LANE.with(|lane| {
            crate::descriptor_lane::tests::send(
                lane.borrow().as_ref().unwrap(),
                &bytes,
                &[fd.as_fd()],
            )
        });
        drop(fd);
        let constructions = crate::hdfs_execution::prejob_account_constructions_for_test();
        runtime.before_control_copy().unwrap();
        assert_eq!(
            crate::hdfs_execution::prejob_account_constructions_for_test(),
            constructions
        );
        assert!(
            runtime
                .state
                .lock()
                .unwrap()
                .jobs
                .native_prejobs
                .preparation_closed()
        );
        assert!(!runtime.worker_shutdown.is_cancelled());
        let selector = prisena_format_plugin_contract::native_ping_selector::Selector::derive(
            prisena_format_plugin_contract::native_ping_selector::Purpose::ControlMetadata,
            &bytes,
        )
        .unwrap();
        {
            let mut state = runtime.state.lock().unwrap();
            let receipt = state.jobs.native_prejobs.epoch_ping_original().unwrap();
            assert_eq!(receipt.immutable_deadline_ns, 1);
            assert_eq!(receipt.selector, *selector.as_bytes());
            assert!(matches!(
                state
                    .jobs
                    .native_prejobs
                    .resolve_ping(selector.as_bytes(), epoch)
                    .unwrap(),
                tonic::transport::server::NativePingReadScope::Discard { .. }
            ));
            assert!(
                state
                    .jobs
                    .native_prejobs
                    .resolve_ping(selector.as_bytes(), epoch)
                    .is_err()
            );
        }
        assert_eq!(
            crate::hdfs_execution::prejob_account_constructions_for_test(),
            constructions
        );
        // The scalar is neither reset nor reminted by this normal end.
        assert!(
            runtime
                .state
                .lock()
                .unwrap()
                .native_pregrant_highwater
                .admit(frame.dispatch_ordinal)
                .is_err()
        );
        let request = request(
            &catalog,
            1,
            "lifecycle.open",
            owner(OwnerKind::Open, "window-ordinary", "open-ordinary"),
            None,
            b"open",
        );
        assert!(
            runtime.submit_on_channel(1, request).is_ok(),
            "ordinary Local source is still usable"
        );
        assert!(!runtime.worker_shutdown.is_cancelled());
    }
    #[tokio::test]
    async fn server_origin_sink_uses_weak_outer_owner_and_refuses_after_that_owner_drops() {
        struct Sink(Arc<std::sync::atomic::AtomicBool>);
        impl Drop for Sink {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        impl NativeServerOriginSink for Sink {
            fn capture(
                &self,
                _: tonic::transport::server::NativeServerLane,
                _: tonic::transport::server::NativeConnectionOrigin,
            ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
                Err(tonic::transport::server::NativeCurrentReadError)
            }
            fn has_origin(
                &self,
                _: tonic::transport::server::NativeServerLane,
            ) -> Result<bool, tonic::transport::server::NativeCurrentReadError> {
                Ok(false)
            }
        }
        let (runtime, _, _) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
        let gone = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let sink: Arc<dyn NativeServerOriginSink> = Arc::new(Sink(gone.clone()));
        let before = Arc::strong_count(&sink);
        runtime
            .set_native_origin_sink(Arc::downgrade(&sink))
            .unwrap();
        assert_eq!(
            Arc::strong_count(&sink),
            before,
            "resolver must not create strong source-origin backedge"
        );
        drop(sink);
        assert!(gone.load(Ordering::SeqCst));
        use tonic::transport::server::{NativeCurrentReadResolver, NativeServerLane};
        assert!(
            runtime
                .before_frame_on_server(NativeServerLane::Control, &[0; 9])
                .is_err()
        );
        assert!(
            runtime
                .before_frame_on_server(NativeServerLane::Bulk, &[0; 9])
                .is_err()
        );
        runtime.detach_native_origin_sink();
    }
    mod captured_copy_tests;
    #[cfg(target_os = "macos")]
    mod descriptor_rejection_tests;
    mod hdfs_reader_tests;
    mod layout_authority_tests;
    mod live_read_result_tests;
    mod local_live_read_tests;

    use super::*;
    use crate::{
        EvidenceSegmentParts, GenerationExecution, GenerationOutputIdentity, GenerationPlan,
        GenerationStaging, GenerationWrittenOutput, execute_generation_job,
    };
    use prisena_format_plugin_contract::grpc::{
        CONTROL_ENCODED_MESSAGE_BYTES, MAX_RESULT_ENVELOPE_BYTES, RESULT_SNAPSHOT_RESERVE_BYTES,
        encoded_message_bytes,
    };
    use prisena_format_plugin_contract::grpc_wire::{
        AwsRegionalEndpoint, ConnectionDefaultRegion, CredentialMaterial, DelegatedOutputAuthority,
        JobRequest, LocalSourceAuthority, LocalSourceForm, RemoteAddressing, RemoteEndpoint,
        RemoteRegionBinding, RemoteSelectionKind, RemoteSourceAuthority, RemoteTransportSecurity,
        SourceAuthority, job_event, job_request, remote_endpoint, remote_region_binding,
        source_authority,
    };
    use prisena_format_plugin_contract::{
        InspectionTargetKindV1, InspectionTargetShapeV1, MAX_GENERATION_RESULT_ENVELOPE_BYTES,
        MAX_PROCESS_EPOCH_BYTES, PlatformIdentity, QUERY_RUN_ENVELOPE_SCHEMA_V1,
        QueryCaptureNotKeptReasonV1, QueryCaptureOutcomeV1, QueryEngineBindingV1,
        QueryEngineVersionV1, QueryEvidenceBudgetV1, QueryEvidenceKindV1, QueryEvidenceOutcomeV1,
        QueryEvidenceSegmentV1, QueryExecutionLocusV1, QueryPlanPhaseBudgetV1,
        QueryPlanPhaseNotKeptV1, QueryProfileIdentityV1, QueryResultCoverageV1, QueryRunEnvelopeV1,
        QueryTargetBindingV1, QueryWorkerBindingV1, Sha256Digest, bound_job_snapshot_event,
        default_query_settings_v1, lifecycle_test_operation_catalog_v1,
    };
    use std::os::{
        unix::ffi::{OsStrExt, OsStringExt},
        unix::fs::MetadataExt,
    };
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

    std::thread_local! {
        /// The Host end of the descriptor lane of this thread's test runtime.
        static HOST_LANE: std::cell::RefCell<Option<std::os::unix::net::UnixDatagram>> =
            const { std::cell::RefCell::new(None) };
    }

    /// A descriptor inbox whose Host end this thread's Open requests send on.
    fn test_inbox() -> DescriptorInbox {
        let (host, worker) = std::os::unix::net::UnixDatagram::pair().unwrap();
        HOST_LANE.with(|lane| *lane.borrow_mut() = Some(host));
        DescriptorInbox::new(worker).unwrap()
    }

    /// Deliver an opened descriptor of `path` as the Host does, naming it by
    /// a fresh ticket.
    fn deliver(path: &Path) -> String {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let ticket = format!("{:032x}", NEXT.fetch_add(1, Ordering::Relaxed));
        let opened = std::fs::File::open(path).unwrap();
        HOST_LANE.with(|lane| {
            crate::descriptor_lane::tests::send(
                lane.borrow().as_ref().expect("the test runtime has a lane"),
                ticket.as_bytes(),
                &[std::os::fd::AsFd::as_fd(&opened)],
            )
        });
        ticket
    }

    #[test]
    fn generation_progress_must_be_complete_monotonic_and_bounded() {
        let progress = |rows: u64, complete: u32, total: u32| JobProgress {
            phase: Some("generating".into()),
            completed: Some(complete.to_string()),
            total: Some(total.to_string()),
            current_table: Some("region".into()),
            current_format: Some("parquet".into()),
            acknowledged_rows: Some(rows),
            completed_outputs: Some(complete),
            total_outputs: Some(total),
        };
        let first = progress(5, 1, 3);
        assert!(valid_generation_progress_transition(None, &first));
        assert!(valid_generation_progress_transition(
            Some(&first),
            &progress(10, 2, 3)
        ));
        assert!(!valid_generation_progress_transition(
            Some(&first),
            &progress(4, 2, 3)
        ));
        assert!(!valid_generation_progress_transition(
            Some(&first),
            &progress(10, 2, 4)
        ));
        assert!(!valid_generation_progress_transition(
            None,
            &progress(0, 0, MAX_GENERATED_OUTPUTS as u32 + 1)
        ));
        let next_table = |rows: u64, complete: u32| JobProgress {
            current_table: Some("nation".into()),
            ..progress(rows, complete, 3)
        };
        assert!(valid_generation_progress_transition(
            Some(&first),
            &next_table(0, 1)
        ));
        assert!(valid_generation_progress_transition(
            Some(&next_table(0, 1)),
            &next_table(10, 1)
        ));
        assert!(!valid_generation_progress_transition(
            Some(&first),
            &next_table(0, 0)
        ));
        assert!(!valid_generation_progress_transition(
            Some(&first),
            &next_table(4, 1)
        ));
        let next_format = JobProgress {
            current_format: Some("second-format".into()),
            ..progress(0, 1, 3)
        };
        assert!(valid_generation_progress_transition(
            Some(&first),
            &next_format
        ));
    }

    struct TestSessionHold {
        _file: File,
        _admission: tokio::sync::OwnedSemaphorePermit,
    }

    struct TestAdapter {
        released: AtomicBool,
        ignore_cancel: AtomicBool,
        executions: AtomicUsize,
        last_result_payload_bytes: AtomicU64,
        released_sessions: Mutex<Vec<String>>,
        revoked_revisions: Mutex<Vec<String>>,
        cleanup_delay_millis: AtomicUsize,
        /// The result envelope the last Generation stated before publishing.
        stated_envelope: Mutex<Option<GenerationResultEnvelopeV1>>,
        /// What evidence Queries saw: refused metric lines and stages.
        evidence_events: Mutex<Vec<String>>,
        owned_payload: Mutex<Option<AdapterPayload>>,
        fund_projection: AtomicBool,
        fund_open: AtomicBool,
        fund_hdfs: AtomicBool,
        pending_open_hold: Mutex<Option<TestSessionHold>>,
        session_holds: Mutex<BTreeMap<String, TestSessionHold>>,
        session_release_entered: Mutex<Option<std::sync::mpsc::SyncSender<()>>>,
        session_release_wait: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    }

    impl TestAdapter {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                released: AtomicBool::new(false),
                ignore_cancel: AtomicBool::new(false),
                executions: AtomicUsize::new(0),
                last_result_payload_bytes: AtomicU64::new(0),
                released_sessions: Mutex::new(Vec::new()),
                revoked_revisions: Mutex::new(Vec::new()),
                cleanup_delay_millis: AtomicUsize::new(0),
                stated_envelope: Mutex::new(None),
                evidence_events: Mutex::new(Vec::new()),
                owned_payload: Mutex::new(None),
                fund_projection: AtomicBool::new(false),
                fund_open: AtomicBool::new(false),
                fund_hdfs: AtomicBool::new(false),
                pending_open_hold: Mutex::new(None),
                session_holds: Mutex::new(BTreeMap::new()),
                session_release_entered: Mutex::new(None),
                session_release_wait: Mutex::new(None),
            })
        }

        fn evidence_events(&self) -> Vec<String> {
            self.evidence_events.lock().unwrap().clone()
        }

        /// A lifecycle Query that keeps Run Evidence (ADR-0181), as its
        /// private request names: `evidence` succeeds with its Results and
        /// the test segment; `evidence-fail` and `evidence-cancel` (which
        /// holds until canceled) end with the segment and an interrupted
        /// envelope; `evidence-interrupted-success` states an interrupted
        /// envelope beside a result; `evidence-forged-interruption` fails
        /// with an envelope of another Worker; `evidence-foreign` also tries
        /// a second writer and a segment of its own ledger before staging;
        /// `evidence-panic` stages, then panics; `evidence-cancel-while-keeping`
        /// has its Results in and holds until canceled before it keeps its
        /// capture, as a cancel during a succeeded Run's terminal barrier
        /// arrives.
        fn execute_with_evidence(
            &self,
            job: AdapterJob,
            context: &JobExecutionContext,
        ) -> Result<AdapterResult, AdapterFailure> {
            let mode = job.private_request["evidence".len()..].to_vec();
            if mode == b"-cancel" || mode == b"-cancel-while-keeping" {
                while !context.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            let writer = context
                .evidence_writer()
                .ok_or_else(|| AdapterFailure::new("missingEvidenceWriter", "query"))?;
            // A succeeded Run keeps its capture only unless the reader's
            // cancel came first; an ended Run's partial capture is its own.
            let succeeds = matches!(
                mode.as_slice(),
                b"" | b"-foreign" | b"-panic" | b"-cancel-while-keeping"
            );
            let (segment, staged) = write_test_segment(&writer, &self.evidence_events, || {
                !succeeds || context.keep_run_capture()
            });
            if mode == b"-foreign" {
                self.evidence_events.lock().unwrap().push(format!(
                    "second writer: {}",
                    context.evidence_writer().is_some()
                ));
                let mut foreign = EvidenceSegmentWriter::standalone(MIB, MIB);
                foreign.write_head(b"head").unwrap();
                let foreign = foreign.finish(b"end").unwrap();
                let refused = context
                    .stage_run_evidence(QueryRunEvidence {
                        segment: foreign,
                        interrupted_run: None,
                    })
                    .unwrap_err();
                self.evidence_events.lock().unwrap().push(refused.code);
            }
            let interrupted_run = match mode.as_slice() {
                b"-fail" | b"-cancel" | b"-interrupted-success" => {
                    Some(test_interrupted_run(&job, staged))
                }
                b"-forged-interruption" => {
                    let mut run = test_interrupted_run(&job, staged);
                    run.worker.worker_group_id = "forged.worker".into();
                    Some(run)
                }
                _ => None,
            };
            // A segment the staged evidence admitted nothing of is not
            // staged: a succeeded Run's envelope states it absent, and an
            // ended Run keeps no evidence.
            match segment {
                Some(segment) => context.stage_run_evidence(QueryRunEvidence {
                    segment,
                    interrupted_run,
                })?,
                None => self
                    .evidence_events
                    .lock()
                    .unwrap()
                    .push("segment absent".into()),
            }
            match mode.as_slice() {
                b"-panic" => panic!("controlled adapter unwind after staging evidence"),
                b"-fail" | b"-forged-interruption" => {
                    Err(AdapterFailure::new("queryExecutionFailed", "query"))
                }
                b"-cancel" => Err(AdapterFailure::canceled()),
                _ => Ok(AdapterResult {
                    query_run: Some(test_query_run(&job, staged)),
                    private_result: job.private_request.into(),
                    published_session_id: None,
                    generation_result: None,
                }),
            }
        }

        fn release(&self) {
            self.released.store(true, Ordering::Release);
        }
    }

    impl FormatWorkerAdapter for TestAdapter {
        fn hdfs_open_resource_profile(
            &self,
            operation: &str,
        ) -> Option<crate::HdfsOpenResourceProfile> {
            (operation == "lifecycle.open" && self.fund_hdfs.load(Ordering::Acquire)).then_some(
                crate::HdfsOpenResourceProfile {
                    bootstrap: prisena_format_plugin_contract::reader_open_requirements::BootstrapRequirements { live_bytes: 32 * 1024, ipc_bytes: 16 * 1024 },
                    metadata_profile_digest: [5; 32],
                    execution_profile_digest: [6; 32],
                    planning_bytes: 512,
                    working_bytes: 512,
                    quarantine_bytes: 512,
                    control_bytes: 2048,
                    control_ipc_bytes: 512,
                    output_ipc_bytes: 256,
                },
            )
        }
        fn query_execution_weight(
            &self,
            _operation: &str,
            settings: &QuerySettingsSnapshotV1,
        ) -> Result<u64, AdapterFailure> {
            // This synthetic engine's declared batch size is its test weight;
            // production AssembledAdapter decodes the frozen executorThreads.
            Ok(settings
                .values
                .iter()
                .find_map(|setting| match setting {
                    prisena_format_plugin_contract::QuerySettingValueV1::Integer { key, value }
                        if key == "queryEngine.batchSize" =>
                    {
                        Some(*value as u64 / 8_192)
                    }
                    _ => None,
                })
                .unwrap_or(1))
        }

        fn execute(
            &self,
            job: AdapterJob,
            context: JobExecutionContext,
        ) -> Result<AdapterResult, AdapterFailure> {
            self.executions.fetch_add(1, Ordering::Relaxed);
            if matches!(
                job.private_request.as_slice(),
                b"timing" | b"timing-failure"
            ) {
                context.report_timing(WorkerTimingStage::OpenSource, Duration::from_micros(17));
                context.report_timing(WorkerTimingStage::OpenRead, Duration::MAX);
                context.report_timing(WorkerTimingStage::OpenRead, Duration::from_micros(99));
                if job.private_request == b"timing-failure" {
                    return Err(AdapterFailure::new("controlledFailure", "timing"));
                }
            }
            self.last_result_payload_bytes
                .store(job.result_policy.payload_bytes, Ordering::Release);
            // A Generation reports its own phases; any other progress from it
            // fails the Worker.
            if job.operation_key != "lifecycle.generate" {
                context.report_progress("running", 1, Some(2));
            }
            if job.operation_key == "lifecycle.query"
                && job.private_request.starts_with(b"evidence")
            {
                return self.execute_with_evidence(job, &context);
            }
            if matches!(
                job.private_request.as_slice(),
                b"leak-error" | b"leak-panic" | b"leak-success"
            ) {
                let account = job.query_memory.as_ref().unwrap();
                account.register(71).unwrap();
                account.grow(71, 32, true).unwrap();
                if job.private_request == b"leak-panic" {
                    panic!("controlled adapter unwind with a retained reservation");
                }
                if job.private_request == b"leak-error" {
                    return Err(AdapterFailure::new("controlledFailure", "query"));
                }
            }
            if matches!(
                job.private_request.as_slice(),
                b"block" | b"slow-cancel" | b"ignore-cancel" | b"publish-after-cancel"
            ) {
                while !self.released.load(Ordering::Acquire) {
                    if !matches!(
                        job.private_request.as_slice(),
                        b"ignore-cancel" | b"publish-after-cancel"
                    ) && context.is_cancelled()
                    {
                        if job.private_request == b"slow-cancel" {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        return Err(AdapterFailure::canceled());
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            if job.private_request != b"publish-after-cancel" {
                context.check_cancelled()?;
            }
            if job.operation_key == "lifecycle.generate" {
                let private_result = job.private_request.clone();
                let outputs = generated_outputs(&job);
                if job.private_request == b"at-budget" {
                    let authority = job.output_authority.as_ref().unwrap();
                    *self.stated_envelope.lock().unwrap() =
                        Some(stated_envelope(&job, authority, &outputs));
                }
                let plan = GenerationPlan {
                    outputs: outputs
                        .iter()
                        .map(|output| GenerationOutputIdentity {
                            output_key: output.output_key.clone(),
                            table: output.table.clone(),
                            format: output.format.clone(),
                            target_kind: output.target_kind.clone(),
                            target_shape: output.target_shape,
                            relative_output_path: output.relative_output_path.clone(),
                            relative_open_path: output.relative_open_path.clone(),
                        })
                        .collect(),
                };
                return execute_generation_job(
                    &job,
                    &context,
                    plan,
                    &move |_: &GenerationPlan,
                           staging: &GenerationStaging<'_>,
                           context: &JobExecutionContext| {
                        context.check_cancelled()?;
                        for output in &outputs {
                            std::io::Write::write_all(
                                &mut staging.create_file(&output.relative_output_path)?,
                                &vec![b'x'; output.byte_count as usize],
                            )
                            .map_err(|_| AdapterFailure::new("writeFailed", "output"))?;
                        }
                        Ok(GenerationExecution {
                            private_result: private_result.clone(),
                            outputs: outputs.clone(),
                        })
                    },
                );
            }
            let published_session_id =
                (job.operation_key == "lifecycle.open").then(|| format!("session-{}", job.job_id));
            let query_run = if job.operation_key == "lifecycle.query" {
                // Every Query states the segment it staged: here the plan
                // phases alone, as a Run with metrics off (ADR-0181).
                let staged = stage_plan_only_segment(&context)?;
                match job.private_request.as_slice() {
                    b"missing-query-envelope" => None,
                    b"mismatched-query-envelope" => {
                        let mut run = test_query_run(&job, staged);
                        run.worker.worker_group_id = "forged.worker".into();
                        Some(run)
                    }
                    _ => Some(test_query_run(&job, staged)),
                }
            } else {
                None
            };
            if self.fund_open.load(Ordering::Acquire) && job.operation_key == "lifecycle.query" {
                assert!(
                    context.open_result_receiver().is_none(),
                    "a real Query cannot borrow Open receiver authority"
                );
            }
            let private_result = if self.fund_open.load(Ordering::Acquire)
                && job.operation_key == "lifecycle.open"
            {
                let receiver = context
                    .open_result_receiver()
                    .ok_or_else(|| AdapterFailure::new("missingOpenReceiver", "result"))?;
                let quote = funded_open_quote(job.private_request.capacity());
                let payment = receiver.reserve(quote).map_err(payload_memory_failure)?;
                AdapterPayload::from_shared_owner(Arc::new(FundedOpenPayload {
                    bytes: job.private_request,
                    _payment: payment,
                }))
            } else {
                self.owned_payload
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap_or_else(|| job.private_request.into())
            };
            if let Some(session_id) = &published_session_id {
                let hold = self.pending_open_hold.lock().unwrap().take();
                if let Some(hold) = hold {
                    self.session_holds
                        .lock()
                        .unwrap()
                        .insert(session_id.clone(), hold);
                }
            }
            Ok(AdapterResult {
                private_result,
                published_session_id,
                query_run,
                generation_result: None,
            })
        }

        fn project_retained(
            &self,
            request: RetainedProjectionRequest,
        ) -> Result<AdapterResult, AdapterFailure> {
            if self.fund_projection.load(Ordering::Acquire) {
                let current = request
                    .memory
                    .as_ref()
                    .ok_or_else(|| AdapterFailure::new("missingProjectionMemory", "projection"))?;
                let quote = funded_projection_quote(request.private_request.capacity());
                let payment = current
                    .reserve(quote)
                    .map_err(|_| AdapterFailure::new("projectionMemoryCapacity", "projection"))?;
                if request.private_request == b"funded-panic" {
                    std::panic::panic_any(payment);
                }
                let payload = Arc::new(FundedProjectionPayload {
                    bytes: request.private_request,
                    _payment: payment,
                });
                return Ok(AdapterResult {
                    private_result: AdapterPayload::from_shared_owner(payload),
                    published_session_id: None,
                    query_run: None,
                    generation_result: None,
                });
            }
            if request.private_request == b"block-projection" {
                while !self.released.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            let private_result = self
                .owned_payload
                .lock()
                .unwrap()
                .take()
                .unwrap_or_else(|| request.private_request.into());
            Ok(AdapterResult {
                private_result,
                published_session_id: None,
                query_run: None,
                generation_result: None,
            })
        }

        fn release_session(&self, session_id: &str) {
            std::thread::sleep(Duration::from_millis(
                self.cleanup_delay_millis.load(Ordering::Acquire) as u64,
            ));
            let entered = self.session_release_entered.lock().unwrap().take();
            if let Some(entered) = entered {
                entered.send(()).unwrap();
            }
            let wait = self.session_release_wait.lock().unwrap().take();
            if let Some(wait) = wait {
                wait.recv().unwrap();
            }
            let hold = self.session_holds.lock().unwrap().remove(session_id);
            drop(hold);
            self.released_sessions
                .lock()
                .unwrap()
                .push(session_id.into());
        }

        fn revoke_connection_revision(
            &self,
            connection_revision: &str,
        ) -> Result<(), AdapterFailure> {
            self.revoked_revisions
                .lock()
                .unwrap()
                .push(connection_revision.into());
            Ok(())
        }
    }

    /// One output under its own root: two path components long, `fill`
    /// characters in its file name (each in both of its paths) and `pad` in
    /// its key.
    fn budget_output(ordinal: usize, fill: usize, pad: usize) -> GenerationWrittenOutput {
        let path = format!(
            "d{ordinal:02}/{}/{}/f{}.parquet",
            "a".repeat(120),
            "b".repeat(120),
            "c".repeat(fill)
        );
        GenerationWrittenOutput {
            output_key: format!("o{ordinal:02}{}", "k".repeat(pad)),
            table: format!("t{ordinal:02}"),
            format: "parquet".into(),
            target_kind: InspectionTargetKindV1::from_static("parquetFile"),
            target_shape: InspectionTargetShapeV1::File,
            row_count: 1,
            byte_count: 1,
            relative_output_path: path.clone(),
            relative_open_path: path,
        }
    }

    /// The envelope a Generation of `outputs` states before it publishes.
    fn stated_envelope(
        job: &AdapterJob,
        authority: &crate::AdapterOutputAuthority,
        outputs: &[GenerationWrittenOutput],
    ) -> GenerationResultEnvelopeV1 {
        crate::generation::result_envelope(
            job,
            authority,
            outputs.iter().map(|output| output.row_count).sum(),
            outputs.iter().map(|output| output.byte_count).sum(),
            outputs.to_vec(),
        )
    }

    /// What a lifecycle Generation writes: one region file; for
    /// `over-budget`, as many outputs as a plan may state, every path and key
    /// at its bound, which no result envelope can carry; for `at-budget`, as
    /// many outputs sized so that the envelope is exactly the budget.
    fn generated_outputs(job: &AdapterJob) -> Vec<GenerationWrittenOutput> {
        match job.private_request.as_slice() {
            b"over-budget" => (0..MAX_GENERATED_OUTPUTS)
                .map(|ordinal| {
                    let path = (0..4)
                        .map(|component| format!("{ordinal:02}{component}{}", "p".repeat(124)))
                        .collect::<Vec<_>>()
                        .join("/");
                    GenerationWrittenOutput {
                        output_key: format!("o{ordinal:02}{}", "k".repeat(125)),
                        table: format!("t{ordinal:02}{}", "t".repeat(125)),
                        relative_output_path: path.clone(),
                        relative_open_path: path,
                        ..budget_output(ordinal, 0, 0)
                    }
                })
                .collect(),
            b"at-budget" => {
                let authority = job.output_authority.as_ref().unwrap();
                let bytes = |outputs: &[GenerationWrittenOutput]| {
                    serde_json::to_vec(&stated_envelope(job, authority, outputs))
                        .unwrap()
                        .len()
                };
                let build = |fills: &[usize], pads: &[usize]| {
                    (0..MAX_GENERATED_OUTPUTS)
                        .map(|ordinal| budget_output(ordinal, fills[ordinal], pads[ordinal]))
                        .collect::<Vec<_>>()
                };
                let mut fills = [0; MAX_GENERATED_OUTPUTS];
                let mut pads = [0; MAX_GENERATED_OUTPUTS];
                let mut missing =
                    MAX_GENERATION_RESULT_ENVELOPE_BYTES - bytes(&build(&fills, &pads));
                for fill in &mut fills {
                    *fill = (missing / 2).min(119);
                    missing -= 2 * *fill;
                }
                for pad in &mut pads {
                    *pad = missing.min(125);
                    missing -= *pad;
                }
                assert_eq!(missing, 0, "the budget is out of this shape's reach");
                let outputs = build(&fills, &pads);
                assert_eq!(bytes(&outputs), MAX_GENERATION_RESULT_ENVELOPE_BYTES);
                outputs
            }
            _ => vec![GenerationWrittenOutput {
                output_key: "region-parquet".into(),
                table: "region".into(),
                format: "parquet".into(),
                target_kind: InspectionTargetKindV1::from_static("parquetFile"),
                target_shape: InspectionTargetShapeV1::File,
                row_count: 5,
                byte_count: 4,
                relative_output_path: "parquet/region.parquet".into(),
                relative_open_path: "parquet/region.parquet".into(),
            }],
        }
    }

    /// What a test Query's envelope states about the segment it staged.
    #[derive(Clone, Copy, Debug, Default)]
    struct TestSegment {
        bytes: u64,
        chunks: u32,
        /// The metric lines kept, `None` when the segment holds no metrics.
        observations: Option<u64>,
        /// The staged evidence limit that refused the metric lines.
        refused_by: Option<u64>,
        /// The reader's cancel came before the capture was kept.
        canceled_while_keeping: bool,
        /// The staged evidence limit that refused even the head and the
        /// plan phase: the segment is absent.
        absent: Option<u64>,
    }

    impl TestSegment {
        fn of(segment: &SealedEvidenceSegment, kept: Result<u64, u64>) -> Self {
            Self {
                bytes: segment.encoded_bytes(),
                chunks: segment.chunk_count(),
                observations: kept.ok().filter(|kept| *kept > 0),
                refused_by: kept.err(),
                ..Self::default()
            }
        }

        fn capture(self, interrupted: bool) -> (QueryCaptureOutcomeV1, QueryEvidenceSegmentV1) {
            let staged_mib = |limit_bytes: u64| {
                (limit_bytes / MIB).clamp(
                    prisena_format_plugin_contract::MIN_STAGED_EVIDENCE_MIB,
                    prisena_format_plugin_contract::MAX_STAGED_EVIDENCE_MIB,
                )
            };
            let kept = self.observations.unwrap_or(0);
            let capture = match (self.observations, self.refused_by) {
                _ if self.canceled_while_keeping => QueryCaptureOutcomeV1::NotKept {
                    reason: QueryCaptureNotKeptReasonV1::CanceledWhileKeeping,
                    budget: None,
                    budget_mib: None,
                    at_least_observations: None,
                },
                (_, Some(limit_bytes)) => QueryCaptureOutcomeV1::NotKept {
                    reason: QueryCaptureNotKeptReasonV1::ExceedsBudget,
                    budget: Some(QueryEvidenceBudgetV1::StagedEvidence),
                    budget_mib: Some(staged_mib(limit_bytes)),
                    at_least_observations: Some(TEST_METRIC_LINES as u64),
                },
                (Some(_), None) if interrupted => QueryCaptureOutcomeV1::Partial,
                (Some(_), None) => QueryCaptureOutcomeV1::Complete,
                (None, None) => QueryCaptureOutcomeV1::NotCollected,
            };
            let keeps = capture.keeps_runtime_metrics();
            let segment = QueryEvidenceSegmentV1 {
                bytes: self.bytes,
                chunk_bytes: prisena_format_plugin_contract::QUERY_EVIDENCE_CHUNK_BYTES,
                chunks: self.chunks,
                plan_phases: u32::from(self.absent.is_none()),
                operator_instances: u32::from(keeps),
                observations: if keeps { kept } else { 0 },
                summaries: 0,
                plan_phases_not_kept: self
                    .absent
                    .map(|limit_bytes| QueryPlanPhaseNotKeptV1 {
                        phase: 0,
                        budget: QueryPlanPhaseBudgetV1::StagedEvidence,
                        budget_mib: staged_mib(limit_bytes),
                    })
                    .into_iter()
                    .collect(),
            };
            (capture, segment)
        }
    }

    /// Stage a segment of one plan line and no metrics, as a Run with metrics
    /// off leaves.
    fn stage_plan_only_segment(
        context: &JobExecutionContext,
    ) -> Result<TestSegment, AdapterFailure> {
        let mut writer = context
            .evidence_writer()
            .ok_or_else(|| AdapterFailure::new("missingEvidenceWriter", "query"))?;
        writer.write_head(br#"{"record":"head"}"#).unwrap();
        writer
            .write_plan_line(br#"{"record":"planPhase"}"#)
            .unwrap();
        let segment = writer.finish(br#"{"record":"end"}"#).unwrap();
        let staged = TestSegment::of(&segment, Ok(0));
        // As the Query adapter does, a succeeded Run takes its capture claim
        // though it kept no metrics: a later cancel is answered alike.
        context.keep_run_capture();
        context.stage_run_evidence(QueryRunEvidence {
            segment,
            interrupted_run: None,
        })?;
        Ok(staged)
    }

    fn test_query_run(job: &AdapterJob, staged: TestSegment) -> QueryRunEnvelopeV1 {
        let (capture, evidence_segment) = staged.capture(false);
        let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        });
        let declaration = catalog
            .operations
            .iter()
            .find(|operation| operation.operation_key == "lifecycle.query")
            .and_then(|operation| operation.query.as_ref())
            .expect("lifecycle Query declaration");
        QueryRunEnvelopeV1 {
            schema_version: QUERY_RUN_ENVELOPE_SCHEMA_V1.into(),
            run_id: job.job_id.clone(),
            function_id: job.function_id.clone(),
            worker: QueryWorkerBindingV1 {
                worker_group_id: job.worker_group_id.clone(),
                process_epoch: job.process_epoch.clone(),
                operation_key: job.operation_key.clone(),
            },
            target: QueryTargetBindingV1 {
                target_kind: job
                    .target_kind
                    .clone()
                    .unwrap_or(InspectionTargetKindV1::from_static("parquetFile")),
                private_binding_schema: QueryProfileIdentityV1 {
                    profile_id: "target.lifecycle.v1".into(),
                    sha256: test_digest(b"target.lifecycle.v1"),
                },
                revision: "revision-test".into(),
            },
            engine: QueryEngineBindingV1 {
                engine_id: "datafusion".into(),
                version: QueryEngineVersionV1::Available {
                    version: "54.1.0".into(),
                },
                execution_locus: QueryExecutionLocusV1::WorkerProcess,
            },
            job_policy_revision: job.policy_revision.clone(),
            job_policy: job.job_policy,
            admission_policy_revision: job.admission_policy_revision.clone(),
            resources: job.query_resources.clone().unwrap_or_default(),
            settings: job
                .query_settings
                .clone()
                .expect("Query jobs carry their frozen settings"),
            result_coverage: Some(QueryResultCoverageV1 {
                total_rows: 0,
                retained_rows: 0,
                total_batches: 0,
                retained_batch_summaries: 0,
                total_cells: 0,
                retained_cells: 0,
                total_plan_artifacts: 1,
                retained_plan_artifacts: u64::from(evidence_segment.plan_phases),
                cell_character_limit: job.result_policy.cell_characters,
                result_payload_bytes: job.private_request.len() as u64,
                result_payload_limit_bytes: job.result_policy.payload_bytes,
                complete_execution: true,
            }),
            evidence: declaration
                .evidence
                .iter()
                .map(|item| {
                    let (availability, reason) = match item.kind {
                        QueryEvidenceKindV1::Metrics | QueryEvidenceKindV1::Profile => {
                            prisena_format_plugin_contract::runtime_evidence_availability_v1(
                                &capture,
                            )
                        }
                        _ => prisena_format_plugin_contract::plan_evidence_availability_v1(
                            &evidence_segment,
                        ),
                    };
                    QueryEvidenceOutcomeV1 {
                        kind: item.kind,
                        profile: item.profile.clone(),
                        execution_binding: item.execution_binding,
                        availability,
                        reason: reason.map(Into::into),
                    }
                })
                .collect(),
            capture,
            evidence_segment,
        }
    }

    /// The envelope of a lifecycle Query that ends failed or canceled with
    /// partial evidence: no Results at all, its capture partial or not kept.
    fn test_interrupted_run(job: &AdapterJob, staged: TestSegment) -> QueryRunEnvelopeV1 {
        let mut run = test_query_run(job, staged);
        let (capture, evidence_segment) = staged.capture(true);
        run.result_coverage = None;
        run.capture = capture;
        run.evidence_segment = evidence_segment;
        run
    }

    /// The test segment's metric lines; past the staged evidence limit the
    /// segment is sealed without them, never with a subset.
    const TEST_METRIC_LINES: usize = 8;
    const TEST_METRIC_LINE_BYTES: usize = 300_000;

    /// The test segment, as the Query adapter composes one (ADR-0181
    /// decision 4): its head, plan phase, metric lines and end — three
    /// chunks — while the staged evidence admits them all and `keep` keeps
    /// the capture; else its head, plan phase and end alone; else, when the
    /// staged evidence admits not even those, none at all.
    fn write_test_segment(
        writer: &EvidenceSegmentWriter,
        events: &Mutex<Vec<String>>,
        keep: impl Fn() -> bool,
    ) -> (Option<SealedEvidenceSegment>, TestSegment) {
        let head: &[u8] = br#"{"record":"head"}"#;
        let plan = [b'p'; 1_000];
        let end: &[u8] = br#"{"record":"end"}"#;
        let mut metrics = Vec::new();
        for ordinal in 0..TEST_METRIC_LINES {
            metrics.extend(vec![b'a' + ordinal as u8; TEST_METRIC_LINE_BYTES]);
            metrics.push(b'\n');
        }
        let phases: [&[u8]; 1] = [&plan];
        let parts = |metrics| EvidenceSegmentParts {
            head,
            plan_phases: &phases,
            metrics,
            end,
        };
        let mut outcome = TestSegment::default();
        match writer.seal(&parts(&metrics)) {
            Ok(segment) if keep() => {
                outcome.observations = Some(TEST_METRIC_LINES as u64);
                outcome.bytes = segment.encoded_bytes();
                outcome.chunks = segment.chunk_count();
                return (Some(segment), outcome);
            }
            Ok(segment) => {
                drop(segment);
                outcome.canceled_while_keeping = true;
                events.lock().unwrap().push("canceled while keeping".into());
            }
            Err(error) => {
                events.lock().unwrap().push(format!("{error:?}"));
                outcome.refused_by = Some(writer.staged_limit_bytes());
            }
        }
        match writer.seal(&parts(&[])) {
            Ok(segment) => {
                outcome.bytes = segment.encoded_bytes();
                outcome.chunks = segment.chunk_count();
                (Some(segment), outcome)
            }
            Err(error) => {
                events.lock().unwrap().push(format!("{error:?}"));
                outcome.absent = Some(writer.staged_limit_bytes());
                (None, outcome)
            }
        }
    }

    /// The bytes of the test segment when its metrics were kept.
    fn test_segment_bytes() -> Vec<u8> {
        let mut bytes = br#"{"record":"head"}"#.to_vec();
        bytes.push(b'\n');
        bytes.extend([b'p'; 1_000]);
        bytes.push(b'\n');
        for ordinal in 0..TEST_METRIC_LINES {
            bytes.extend(vec![b'a' + ordinal as u8; TEST_METRIC_LINE_BYTES]);
            bytes.push(b'\n');
        }
        bytes.extend(br#"{"record":"end"}"#);
        bytes.push(b'\n');
        bytes
    }

    fn test_digest(bytes: &[u8]) -> Sha256Digest {
        Sha256Digest(format!("{:x}", Sha256::digest(bytes)))
    }

    fn catalog() -> OperationCatalogV1 {
        lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: "macos".into(),
            architecture: "aarch64".into(),
        })
    }

    fn runtime(
        policy: JobRuntimePolicy,
        adapter: Arc<TestAdapter>,
    ) -> (Arc<JobRuntime>, CancellationToken, OperationCatalogV1) {
        runtime_with_catalog(policy, adapter, catalog())
    }

    fn runtime_with_catalog(
        policy: JobRuntimePolicy,
        adapter: Arc<TestAdapter>,
        catalog: OperationCatalogV1,
    ) -> (Arc<JobRuntime>, CancellationToken, OperationCatalogV1) {
        let shutdown = CancellationToken::new();
        let runtime = JobRuntime::new(
            &catalog,
            policy,
            adapter,
            CallContext {
                worker_epoch: Some("test-epoch".into()),
                connection_epoch: 1,
            },
            "test.worker".into(),
            shutdown.clone(),
            test_inbox(),
        )
        .unwrap();
        (runtime, shutdown, catalog)
    }

    fn owner(kind: OwnerKind, window: &str, id: &str) -> OwnerReference {
        OwnerReference {
            kind: kind as i32,
            window_id: Some(window.into()),
            owner_id: Some(id.into()),
        }
    }

    fn call_policy_snapshot(revision: u64, policy: WorkerCallPolicyV1) -> CallPolicySnapshot {
        CallPolicySnapshot {
            settings_revision: Some(worker_policy_revision_v1(revision)),
            policy_schema_sha256: Some(worker_job_policy_schema_sha256_v1().0),
            values: encode_worker_call_policy_v1(policy),
        }
    }

    fn request(
        catalog: &OperationCatalogV1,
        sequence: u64,
        operation_key: &str,
        owner: OwnerReference,
        session_id: Option<&str>,
        payload: &[u8],
    ) -> SubmitJobRequest {
        let declaration = catalog
            .operations
            .iter()
            .find(|declaration| declaration.operation_key == operation_key)
            .unwrap();
        let output_authority = (declaration.class == OperationClassV1::Generation)
            .then(|| generation_output_authority(&owner, operation_key, &declaration.function_id));
        SubmitJobRequest {
            context: None,
            owner: Some(owner),
            session: session_id.map(|session_id| SessionReference {
                session_id: Some(session_id.into()),
            }),
            operation_key: Some(operation_key.into()),
            function_id: Some(declaration.function_id.clone()),
            inline_private_json: payload.to_vec(),
            staged_input: None,
            policy: Some(JobPolicySnapshot {
                settings_revision: Some("settings-0".into()),
                policy_schema_sha256: Some(
                    prisena_format_plugin_contract::grpc::in_memory_job_policy_schema_sha256(),
                ),
                values: prisena_format_plugin_contract::encode_worker_job_policy_v1(
                    WorkerJobSettingsV1::default().job_policy(WorkerOpenReadPolicyV1::default()),
                ),
            }),
            source_reference: session_id.map(|session_id| {
                let job_id = session_id
                    .strip_prefix("session-job-")
                    .expect("test Session identity follows its opening Job");
                format!("source-{job_id}")
            }),
            connection_revision: None,
            source_authority: (declaration.class == OperationClassV1::Open).then(|| {
                let path = std::env::current_exe().unwrap().canonicalize().unwrap();
                SourceAuthority {
                    source_reference: Some(format!("source-{sequence}")),
                    scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
                        form: LocalSourceForm::StandaloneFile as i32,
                        canonical_path: path.as_os_str().as_bytes().to_vec(),
                        canonical_metadata_path: Vec::new(),
                        descriptor_ticket: Some(deliver(&path)),
                        sandbox_extension: None,
                    })),
                }
            }),
            query_settings_json: declaration
                .query
                .as_ref()
                .map(default_query_settings_v1)
                .map(|settings| serde_json::to_vec(&settings).unwrap()),
            output_authority,
        }
    }

    fn generation_output_authority(
        owner: &OwnerReference,
        operation_key: &str,
        function_id: &str,
    ) -> DelegatedOutputAuthority {
        static DIRECTORY: OnceLock<tempfile::TempDir> = OnceLock::new();
        let directory = DIRECTORY.get_or_init(|| tempfile::tempdir().unwrap());
        generation_output_authority_in(directory.path(), owner, operation_key, function_id)
    }

    /// A grant of a new child of `parent`, delivered as the Host delivers it.
    fn generation_output_authority_in(
        parent: &Path,
        owner: &OwnerReference,
        operation_key: &str,
        function_id: &str,
    ) -> DelegatedOutputAuthority {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let parent = parent.canonicalize().unwrap();
        let metadata = parent.metadata().unwrap();
        let suffix = NEXT.fetch_add(1, Ordering::Relaxed);
        DelegatedOutputAuthority {
            authority_id: Some(format!("output-authority-{suffix}")),
            owner_window_id: owner.window_id.clone(),
            generation_id: owner.owner_id.clone(),
            worker_group_id: Some("test.worker".into()),
            process_epoch: Some("test-epoch".into()),
            function_id: Some(function_id.into()),
            operation_key: Some(operation_key.into()),
            canonical_parent: parent.as_os_str().as_bytes().to_vec(),
            parent_device: metadata.dev(),
            parent_inode: metadata.ino(),
            child_name: Some(format!("generated-{suffix}")),
            descriptor_ticket: Some(deliver(&parent)),
            sandbox_extension: None,
        }
    }

    fn remote_source(reference: &str, revision: &str) -> SourceAuthority {
        SourceAuthority {
            source_reference: Some(reference.into()),
            scope: Some(source_authority::Scope::Remote(Box::new(
                RemoteSourceAuthority {
                    connection_id: Some(format!("connection-{reference}")),
                    connection_revision: Some(revision.into()),
                    credential_binding_id: Some(format!("binding-{reference}")),
                    mount_id: Some(format!("mount-{reference}")),
                    endpoint: Some(RemoteEndpoint {
                        kind: Some(remote_endpoint::Kind::AwsRegional(AwsRegionalEndpoint {
                            region: Some("us-east-1".into()),
                        })),
                    }),
                    addressing: RemoteAddressing::PathStyle as i32,
                    transport: RemoteTransportSecurity::HttpsSystemTrust as i32,
                    region_binding: Some(RemoteRegionBinding {
                        kind: Some(remote_region_binding::Kind::ConnectionDefault(
                            ConnectionDefaultRegion {},
                        )),
                    }),
                    bucket: Some("bucket".into()),
                    authorized_prefix: Some(String::new()),
                    selection_kind: RemoteSelectionKind::Object as i32,
                    selected_key: Some("data.parquet".into()),
                },
            ))),
        }
    }

    fn with_job_policy(
        mut request: SubmitJobRequest,
        policy: WorkerJobPolicyV1,
    ) -> SubmitJobRequest {
        request.policy.as_mut().unwrap().values =
            prisena_format_plugin_contract::encode_worker_job_policy_v1(policy);
        request
    }

    /// The Job channel the tests submit on.
    const TEST_CHANNEL: u64 = 1;

    /// Submit `request` on the test Job channel, answering with the Job's id.
    fn submit(runtime: &Arc<JobRuntime>, request: SubmitJobRequest) -> Result<String, Status> {
        runtime.submit_on_channel(TEST_CHANNEL, request)
    }

    /// The Job's snapshot as its channel reads it.
    fn snapshot(runtime: &JobRuntime, job_id: &str) -> JobSnapshot {
        runtime
            .channel_view([&job_id.to_owned()])
            .unwrap()
            .0
            .pop()
            .flatten()
            .expect("the Job is known")
    }

    /// Reap as reading the channel's view does.
    fn reap(runtime: &JobRuntime) {
        let mut state = runtime.lock().unwrap();
        runtime.reap_locked(&mut state, Instant::now());
    }

    async fn wait_for_state(runtime: &JobRuntime, job_id: &str, expected: JobState) {
        tokio::time::timeout(Duration::from_secs(2), async {
            while JobState::try_from(snapshot(runtime, job_id).state).ok() != Some(expected) {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
    }

    /// Running reserves a runtime slot before the blocking adapter is entered.
    /// These two drain tests require the real callback to have started first.
    async fn wait_for_adapter_entry(adapter: &TestAdapter) {
        tokio::time::timeout(Duration::from_secs(2), async {
            while adapter.executions.load(Ordering::Acquire) == 0 {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .expect("the actual adapter callback must start before this cancellation");
        assert_eq!(adapter.executions.load(Ordering::Acquire), 1);
    }

    async fn open_session(
        runtime: &Arc<JobRuntime>,
        catalog: &OperationCatalogV1,
        sequence: u64,
        window_id: &str,
    ) -> String {
        let id = submit(
            runtime,
            request(
                catalog,
                sequence,
                "lifecycle.open",
                owner(OwnerKind::Open, window_id, &format!("open-{sequence}")),
                None,
                b"open",
            ),
        )
        .unwrap();
        wait_for_state(runtime, &id, JobState::Succeeded).await;
        let result = snapshot(runtime, &id).result.unwrap();
        let session_id = result
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.clone())
            .unwrap();
        assert_eq!(
            AckDisposition::try_from(runtime.acknowledge_result(result).unwrap().disposition)
                .unwrap(),
            AckDisposition::Claimed
        );
        session_id
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn terminal_timings_merge_first_reports_without_changing_success_or_failure() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        for (sequence, payload, expected) in [
            (1, b"timing".as_slice(), JobState::Succeeded),
            (2, b"timing-failure".as_slice(), JobState::Failed),
        ] {
            let id = submit(
                &runtime,
                request(
                    &catalog,
                    sequence,
                    "lifecycle.open",
                    owner(OwnerKind::Open, "window-1", &format!("open-{sequence}")),
                    None,
                    payload,
                ),
            )
            .unwrap();
            wait_for_state(&runtime, &id, expected).await;
            let snapshot = snapshot(&runtime, &id);
            let timing = snapshot.worker_timing.unwrap();
            assert_eq!(timing.open_source_micros, Some(17));
            assert_eq!(timing.open_read_micros, Some(u64::MAX));
            assert_eq!(timing.open_decode_micros, None);
            assert_eq!(timing.query_queue_wait_micros, None);
            assert_eq!(timing.query_plan_micros, None);
            if expected == JobState::Succeeded {
                assert!(snapshot.result.is_some());
                assert!(snapshot.failure.is_none());
            } else {
                assert!(snapshot.result.is_none());
                assert_eq!(
                    snapshot.failure.unwrap().code.as_deref(),
                    Some("controlledFailure")
                );
            }
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn queue_wait_ends_at_the_permit_and_is_missing_for_a_queued_cancellation() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(
            JobRuntimePolicy {
                query_concurrency: 1,
                ..JobRuntimePolicy::default()
            },
            Arc::clone(&adapter),
        );
        let (host_socket, worker_socket) = prisena_worker_diagnostics::pair().unwrap();
        let diag_host = prisena_worker_diagnostics::Endpoint::host(host_socket).unwrap();
        let diag_worker = prisena_worker_diagnostics::Endpoint::worker(worker_socket, 1).unwrap();
        runtime.set_diagnostic_sampler(diag_worker.sampler());
        assert!(diag_host.set_generation(1));
        let first = open_session(&runtime, &catalog, 1, "window-1").await;
        let second = open_session(&runtime, &catalog, 2, "window-2").await;
        let query = |sequence, window, session, payload: &[u8]| {
            request(
                &catalog,
                sequence,
                "lifecycle.query",
                owner(OwnerKind::Session, window, session),
                Some(session),
                payload,
            )
        };
        let running = submit(&runtime, query(3, "window-1", &first, b"block")).unwrap();
        wait_for_state(&runtime, &running, JobState::Running).await;
        let canceled = submit(&runtime, query(4, "window-2", &second, b"echo")).unwrap();
        wait_for_state(&runtime, &canceled, JobState::Queued).await;
        assert!(snapshot(&runtime, &running).worker_timing.is_none());
        assert!(snapshot(&runtime, &canceled).worker_timing.is_none());
        runtime
            .cancel(CancelJobRequest {
                context: Some(runtime.context.clone()),
                job: Some(JobReference {
                    job_id: Some(canceled.clone()),
                }),
                cancellation_nonce: Some("cancel-timing-4".into()),
            })
            .unwrap();
        wait_for_state(&runtime, &canceled, JobState::Canceled).await;
        assert!(snapshot(&runtime, &canceled).worker_timing.is_none());
        let queued = submit(&runtime, query(5, "window-2", &second, b"echo")).unwrap();
        wait_for_state(&runtime, &queued, JobState::Queued).await;
        tokio::time::sleep(Duration::from_millis(10)).await;
        adapter.release();
        wait_for_state(&runtime, &running, JobState::Succeeded).await;
        wait_for_state(&runtime, &queued, JobState::Succeeded).await;
        let timing = snapshot(&runtime, &queued).worker_timing.unwrap();
        assert!(timing.query_queue_wait_micros.unwrap() >= 10_000);
        assert!(timing.query_execute_micros.is_none());
        assert!(timing.open_source_micros.is_none());
        tokio::time::sleep(Duration::from_millis(30)).await;
        let packets = diag_host.drain();
        let records = packets.iter().flat_map(|p| &p.records).collect::<Vec<_>>();
        let canceled_numeric = canceled
            .strip_prefix("job-")
            .unwrap()
            .parse::<u64>()
            .unwrap();
        assert!(records.iter().any(|r| r.job == canceled_numeric
            && r.stage == prisena_worker_diagnostics::Stage::Queue
            && r.edge == prisena_worker_diagnostics::Edge::End
            && r.flags == 1));
        assert!(records.iter().any(|r| r.job == canceled_numeric
            && r.stage == prisena_worker_diagnostics::Stage::Queue
            && r.edge == prisena_worker_diagnostics::Edge::Summary
            && r.value == 1));
        assert!(!runtime.worker_shutdown.is_cancelled());
    }

    #[test]
    fn window_turns_survive_empty_queues_rotate_three_owners_and_reap_buckets() {
        let mut turns = WindowTurns::default();
        let sync = |turns: &mut WindowTurns, windows: &[&str]| {
            turns.sync(windows.iter().map(|window| (*window).to_owned()));
        };
        sync(&mut turns, &["A"]);
        turns.started("A".into());
        sync(&mut turns, &[]);
        assert!(turns.pending.is_empty());
        assert_eq!(turns.last_started.as_deref(), Some("A"));
        sync(&mut turns, &["A", "A", "B", "C"]);
        for expected in ["B", "C", "A", "B", "C", "A"] {
            let next = turns.choose(|_| true).unwrap().to_owned();
            assert_eq!(next, expected);
            turns.started(next);
        }
        assert_eq!(turns.pending.len(), 3);
        assert_eq!(turns.choose(|window| window != "B"), Some("C"));
        turns.release_window("A");
        assert!(turns.last_started.is_none());
        sync(&mut turns, &["C"]);
        assert_eq!(
            turns.pending.iter().map(String::as_str).collect::<Vec<_>>(),
            ["C"]
        );
        sync(&mut turns, &[]);
        assert!(turns.choose(|_| true).is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn query_windows_rotate_legal_sessions_keep_fifo_and_cleanup_closed_owners() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let mut sessions = Vec::new();
        for (index, window) in [
            "window-a", "window-a", "window-a", "window-b", "window-b", "window-c",
        ]
        .into_iter()
        .enumerate()
        {
            sessions.push(open_session(&runtime, &catalog, index as u64 + 1, window).await);
        }
        let mut ids = Vec::new();
        for (index, window) in [
            "window-a", "window-a", "window-a", "window-b", "window-b", "window-c",
        ]
        .into_iter()
        .enumerate()
        {
            ids.push(
                submit(
                    &runtime,
                    request(
                        &catalog,
                        index as u64 + 20,
                        "lifecycle.query",
                        owner(OwnerKind::Session, window, &sessions[index]),
                        Some(&sessions[index]),
                        b"block",
                    ),
                )
                .unwrap(),
            );
        }
        let cancel = |id: &str| {
            runtime
                .cancel(CancelJobRequest {
                    context: None,
                    job: Some(JobReference {
                        job_id: Some(id.into()),
                    }),
                    cancellation_nonce: Some(format!("cancel-{id}")),
                })
                .unwrap()
        };
        wait_for_state(&runtime, &ids[0], JobState::Running).await;
        // A was the only pending Window when it got the first slot. It must
        // not get the next slot merely because its queue was briefly empty.
        cancel(&ids[0]);
        wait_for_state(&runtime, &ids[3], JobState::Running).await;
        assert_eq!(snapshot(&runtime, &ids[1]).state, JobState::Queued as i32);
        cancel(&ids[3]);
        wait_for_state(&runtime, &ids[5], JobState::Running).await;
        cancel(&ids[5]);
        wait_for_state(&runtime, &ids[1], JobState::Running).await;
        cancel(&ids[1]);
        wait_for_state(&runtime, &ids[4], JobState::Running).await;
        // Closing B retires its Sessions and cancels its running Job before A
        // can take the permit. A's second queued Session stays behind A's first.
        runtime
            .release_owner(owner(OwnerKind::Process, "window-b", "window-b"))
            .unwrap();
        wait_for_state(&runtime, &ids[2], JobState::Running).await;
        assert!(
            !runtime.lock().unwrap().window_turns[ScheduleClass::Query.index()]
                .pending
                .iter()
                .any(|window| window == "window-b")
        );
        cancel(&ids[2]);
        wait_for_state(&runtime, &ids[2], JobState::Canceled).await;
        let state = runtime.lock().unwrap();
        assert!(state.queue.is_empty());
        assert!(
            state
                .window_turns
                .iter()
                .all(|turns| turns.pending.is_empty())
        );
        assert_eq!(state.active.query, 0);
        assert_eq!(state.active.execution_permits, 0);
    }

    fn resource_policy(
        runtime: &Arc<JobRuntime>,
        revision: u64,
        settings: WorkerJobSettingsV1,
    ) -> QueryResourceStatus {
        runtime
            .apply_policy(ApplyAdmissionPolicyRequest {
                context: None,
                policy_revision: Some(worker_policy_revision_v1(revision)),
                values: prisena_format_plugin_contract::encode_worker_job_settings_v1(&settings),
            })
            .unwrap()
            .resources
            .unwrap()
            .query_resources
            .unwrap()
    }

    fn weighted_request(
        catalog: &OperationCatalogV1,
        sequence: u64,
        window: &str,
        session: &str,
        weight: u64,
        payload: &[u8],
    ) -> SubmitJobRequest {
        let mut request = request(
            catalog,
            sequence,
            "lifecycle.query",
            owner(OwnerKind::Session, window, session),
            Some(session),
            payload,
        );
        let mut settings: QuerySettingsSnapshotV1 =
            serde_json::from_slice(request.query_settings_json.as_ref().unwrap()).unwrap();
        for setting in &mut settings.values {
            if let prisena_format_plugin_contract::QuerySettingValueV1::Integer { key, value } =
                setting
                && key == "queryEngine.batchSize"
            {
                *value = (8_192 * weight) as i64;
            }
        }
        request.query_settings_json = Some(serde_json::to_vec(&settings).unwrap());
        request
    }

    fn resource_cancel(runtime: &Arc<JobRuntime>, id: &str) {
        runtime
            .cancel(CancelJobRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(id.into()),
                }),
                cancellation_nonce: Some(format!("cancel-{id}")),
            })
            .unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn releasing_overcommit_wakes_an_already_queued_query_without_refresh_or_submit() {
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
        let a = open_session(&runtime, &catalog, 1, "a").await;
        let b = open_session(&runtime, &catalog, 2, "b").await;
        let settings = WorkerJobSettingsV1 {
            query_memory_mib: Some(256),
            ..WorkerJobSettingsV1::default()
        };
        resource_policy(&runtime, 1, settings);
        let first = submit(
            &runtime,
            weighted_request(&catalog, 10, "a", &a, 1, b"block"),
        )
        .unwrap();
        wait_for_state(&runtime, &first, JobState::Running).await;
        let account = runtime.lock().unwrap().jobs[&first]
            .query_memory
            .clone()
            .unwrap();
        account.register(72).unwrap();
        account
            .grow(72, 256 * prisena_format_plugin_contract::MIB + 1, false)
            .unwrap();
        assert!(runtime.query_memory.usage().overcommitted);
        let rejected =
            submit(&runtime, weighted_request(&catalog, 11, "b", &b, 1, b"ok")).unwrap_err();
        assert_eq!(rejected.message(), "queryMemoryOvercommitted");
        // This job was accepted before overcommit, under the old single slot.
        account.shrink(72, 1).unwrap();
        let second = submit(&runtime, weighted_request(&catalog, 12, "b", &b, 1, b"ok")).unwrap();
        account.grow(72, 1, false).unwrap();
        resource_policy(
            &runtime,
            2,
            WorkerJobSettingsV1 {
                query_concurrency: 2,
                ..settings
            },
        );
        assert_eq!(snapshot(&runtime, &second).state, JobState::Queued as i32);
        account
            .shrink(72, 256 * prisena_format_plugin_contract::MIB + 1)
            .unwrap();
        account.unregister(72).unwrap();
        wait_for_state(&runtime, &second, JobState::Succeeded).await;
        assert_eq!(snapshot(&runtime, &first).state, JobState::Running as i32);
        assert!(!shutdown.is_cancelled());
        resource_cancel(&runtime, &first);
        wait_for_state(&runtime, &first, JobState::Canceled).await;
        assert_eq!(runtime.query_memory.usage().reserved, 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn reservation_fault_after_error_or_unwind_never_emits_terminal_or_releases_capacity() {
        for payload in [b"leak-error".as_slice(), b"leak-panic".as_slice()] {
            let (runtime, shutdown, catalog) =
                runtime(JobRuntimePolicy::default(), TestAdapter::new());
            let a = open_session(&runtime, &catalog, 1, "a").await;
            let first = submit(
                &runtime,
                weighted_request(&catalog, 10, "a", &a, 1, payload),
            )
            .unwrap();
            tokio::time::timeout(Duration::from_secs(2), shutdown.cancelled())
                .await
                .unwrap();
            let state = runtime.lock().unwrap();
            assert!(!state.jobs[&first].terminal());
            assert!(state.jobs[&first].slot_reserved);
            assert_eq!(state.active.query, 1);
            assert_eq!(state.query_resources.units_in_use, 1);
            assert_eq!(runtime.query_memory.usage().reserved, 32);
            assert!(runtime.query_memory.usage().fault);
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn resource_update_and_completion_race_activate_only_latest_target_after_zero_cleanup() {
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
        let a = open_session(&runtime, &catalog, 1, "a").await;
        let first = submit(
            &runtime,
            weighted_request(&catalog, 10, "a", &a, 1, b"block"),
        )
        .unwrap();
        wait_for_state(&runtime, &first, JobState::Running).await;
        let cancel = Arc::clone(&runtime);
        let first_id = first.clone();
        let cancel = tokio::spawn(async move {
            tokio::task::yield_now().await;
            resource_cancel(&cancel, &first_id);
        });
        for revision in 1..=40 {
            let settings = WorkerJobSettingsV1 {
                query_memory_mib: Some(if revision % 2 == 0 { 512 } else { 256 }),
                query_execution_units: Some(if revision % 2 == 0 { 2 } else { 1 }),
                ..WorkerJobSettingsV1::default()
            };
            let status = resource_policy(&runtime, revision, settings);
            assert!(
                prisena_format_plugin_contract::valid_query_resource_status_v1(
                    &status, revision, settings
                )
            );
            tokio::task::yield_now().await;
        }
        cancel.await.unwrap();
        wait_for_state(&runtime, &first, JobState::Canceled).await;
        let settings = WorkerJobSettingsV1 {
            query_memory_mib: Some(512),
            query_execution_units: Some(2),
            ..WorkerJobSettingsV1::default()
        };
        let fresh = resource_policy(&runtime, 40, settings);
        assert_eq!(fresh.draining_queries, 0);
        assert_eq!(fresh.effective_revision, "settings-40");
        assert_eq!(fresh.execution_units_in_use, 0);
        assert_eq!(fresh.memory_reserved_bytes, 0);
        assert_eq!(runtime.query_memory.usage().accounts, 0);
        assert!(!shutdown.is_cancelled());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn credential_wait_is_an_old_query_cohort_member_and_keeps_its_weight() {
        let mut catalog = catalog();
        catalog
            .operations
            .iter_mut()
            .find(|op| op.operation_key == "lifecycle.query")
            .unwrap()
            .required_authority = vec![OperationAuthorityKindV1::RemoteRead];
        let shutdown = CancellationToken::new();
        let runtime = JobRuntime::new(
            &catalog,
            JobRuntimePolicy::default(),
            TestAdapter::new(),
            CallContext {
                worker_epoch: Some("test-epoch".into()),
                connection_epoch: 1,
            },
            "test.worker".into(),
            shutdown.clone(),
            test_inbox(),
        )
        .unwrap();
        let session = open_session(&runtime, &catalog, 1, "remote-window").await;
        // The synthetic adapter's claimed Session receives a validated remote
        // grant, without adding another scheduling/credential capacity path.
        runtime
            .lock()
            .unwrap()
            .session_owners
            .get_mut(&session)
            .unwrap()
            .source = AdapterSourceAuthority::decode(
            remote_source("source-resource", "revision-resource"),
            // Remote grants own no delegated descriptor. A second test_inbox
            // would replace HOST_LANE and close this runtime's actual peer.
            &DescriptorInbox::default(),
        )
        .unwrap();
        let old = WorkerJobSettingsV1 {
            query_execution_units: Some(4),
            ..WorkerJobSettingsV1::default()
        };
        resource_policy(&runtime, 1, old);
        let mut request = weighted_request(&catalog, 10, "remote-window", &session, 4, b"ok");
        request.source_reference = Some("source-resource".into());
        request.connection_revision = Some("revision-resource".into());
        let query = submit(&runtime, request).unwrap();
        wait_for_state(&runtime, &query, JobState::AwaitingCredentials).await;
        let latest = WorkerJobSettingsV1 {
            query_execution_units: Some(1),
            ..old
        };
        let status = resource_policy(&runtime, 2, latest);
        assert_eq!(status.draining_queries, 1);
        assert_eq!(status.execution_units_in_use, 4);
        assert_eq!(status.effective_execution_units, Some(4));
        resource_cancel(&runtime, &query);
        wait_for_state(&runtime, &query, JobState::Canceled).await;
        let fresh = resource_policy(&runtime, 2, latest);
        assert_eq!(fresh.effective_execution_units, Some(1));
        assert_eq!(fresh.execution_units_in_use, 0);
        assert_eq!(runtime.query_memory.usage().accounts, 0);
        assert!(!shutdown.is_cancelled());
    }

    #[test]
    fn invalid_admission_values_leave_the_policy_and_revision_unchanged() {
        let (runtime, _, _) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
        let defaults = WorkerJobSettingsV1::default();
        for invalid in [
            WorkerJobSettingsV1 {
                open_concurrency: 0,
                ..defaults
            },
            WorkerJobSettingsV1 {
                queued_jobs_per_window: defaults.queued_jobs + 1,
                ..defaults
            },
            WorkerJobSettingsV1 {
                unclaimed_result_mib: defaults.result_payload_mib - 1,
                ..defaults
            },
        ] {
            let error = runtime
                .apply_policy(ApplyAdmissionPolicyRequest {
                    context: None,
                    policy_revision: Some(worker_policy_revision_v1(1)),
                    values: prisena_format_plugin_contract::encode_worker_job_settings_v1(&invalid),
                })
                .unwrap_err();
            assert_eq!(error.code(), tonic::Code::InvalidArgument);
            let state = runtime.state.lock().unwrap();
            assert_eq!(state.admission_revision, 0);
            assert_eq!(state.managed_settings, defaults);
            assert_eq!(state.policy, JobRuntimePolicy::default());
        }
    }

    #[test]
    fn actual_resource_ack_and_report_fit_the_unchanged_control_message_budget() {
        let (runtime, _, _) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
        let catalog = prisena_format_plugin_contract::managed_worker_job_settings_catalog_v1();
        let values =
            catalog
                .settings
                .iter()
                .map(|setting| {
                    prisena_format_plugin_contract::grpc_wire::PolicyValue {
                key: Some(setting.key.clone()),
                value: Some(
                    prisena_format_plugin_contract::grpc_wire::policy_value::Value::UnsignedInteger(
                        setting.maximum,
                    ),
                ),
            }
                })
                .collect::<Vec<_>>();
        assert_eq!(
            values.len(),
            prisena_format_plugin_contract::WORKER_JOB_SETTING_COUNT
        );
        let settings = decode_worker_job_settings_v1(&values).unwrap();
        let request = ApplyAdmissionPolicyRequest {
            context: Some(CallContext {
                worker_epoch: Some("e".repeat(96)),
                connection_epoch: u64::MAX,
            }),
            policy_revision: Some(worker_policy_revision_v1(u64::MAX)),
            values,
        };
        let request_bytes = prisena_format_plugin_contract::grpc::encoded_message_bytes(&request);
        assert!(
            request_bytes <= prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES
        );
        let reply = runtime.apply_policy(request).unwrap();
        let bytes = prisena_format_plugin_contract::grpc::encoded_message_bytes(&reply);
        assert!(bytes <= prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES);
        let mut widest = reply.resources.clone().unwrap();
        let status = widest.query_resources.as_mut().unwrap();
        status.cohort_id = "c".repeat(96);
        status.effective_revision = worker_policy_revision_v1(u64::MAX - 1);
        status.effective_memory_mib = Some(65_535);
        status.draining_queries = 1_024;
        status.execution_units_in_use = 256;
        status.reading_sequence = u64::MAX;
        status.memory_reserved_bytes = u64::MAX;
        status.memory_peak_bytes = u64::MAX;
        status.overcommitted = true;
        assert!(
            prisena_format_plugin_contract::valid_query_resource_status_v1(
                status,
                u64::MAX,
                settings,
            )
        );
        for usage in &mut widest.usage {
            usage.in_use = u64::MAX;
            usage.reserved = u64::MAX;
        }
        while widest.usage.len() < 64 {
            let prefix = format!("scope-{}-", widest.usage.len());
            widest.usage.push(ResourceUsage {
                scope: Some(format!("{prefix}{}", "s".repeat(96 - prefix.len()))),
                resource: Some("r".repeat(96)),
                in_use: u64::MAX,
                reserved: u64::MAX,
                limit: Some(u64::MAX),
            });
        }
        let widest_reply = ApplyAdmissionPolicyReply {
            resources: Some(widest.clone()),
            ..reply
        };
        assert!(
            prisena_format_plugin_contract::grpc::encoded_message_bytes(&widest_reply)
                <= prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES
        );
        assert!(
            prisena_format_plugin_contract::grpc::encoded_message_bytes(&widest)
                <= prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES
        );
        println!(
            "widest {}-setting apply: {request_bytes} bytes; actual ACK: {bytes} bytes; widest report/reply: {}/{} bytes",
            prisena_format_plugin_contract::WORKER_JOB_SETTING_COUNT,
            prisena_format_plugin_contract::grpc::encoded_message_bytes(&widest),
            prisena_format_plugin_contract::grpc::encoded_message_bytes(&widest_reply)
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn nonzero_account_blocks_preparation_even_for_a_successful_adapter_outcome() {
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
        let session = open_session(&runtime, &catalog, 1, "a").await;
        let prepared = Arc::new(AtomicBool::new(false));
        let observation = Arc::clone(&prepared);
        *runtime.preparation_hook.lock().unwrap() = Some(Arc::new(move || {
            observation.store(true, Ordering::SeqCst);
        }));
        let job = submit(
            &runtime,
            weighted_request(&catalog, 10, "a", &session, 1, b"leak-success"),
        )
        .unwrap();
        tokio::time::timeout(Duration::from_secs(2), shutdown.cancelled())
            .await
            .unwrap();
        assert!(
            !prepared.load(Ordering::SeqCst),
            "unsafe account reached result preparation"
        );
        assert!(!runtime.lock().unwrap().jobs[&job].terminal());
        assert_eq!(runtime.query_memory.usage().reserved, 32);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cohort_activation_waits_for_main_runtime_preparation_through_a_late_cancel() {
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
        let session = open_session(&runtime, &catalog, 1, "a").await;
        let old = WorkerJobSettingsV1 {
            query_memory_mib: Some(256),
            query_execution_units: Some(4),
            ..WorkerJobSettingsV1::default()
        };
        resource_policy(&runtime, 1, old);
        let hold = PreparationHold::install(&runtime);
        let job = submit(
            &runtime,
            weighted_request(&catalog, 10, "a", &session, 4, b"ok"),
        )
        .unwrap();
        hold.entered().await;
        let target = WorkerJobSettingsV1 {
            query_memory_mib: Some(512),
            query_execution_units: Some(1),
            ..old
        };
        let status = resource_policy(&runtime, 2, target);
        assert_eq!(status.draining_queries, 1);
        assert_eq!(status.execution_units_in_use, 4);
        assert_eq!(status.memory_reserved_bytes, 0);
        // The adapter had already returned the Query's Results, and taken
        // its capture claim, when the cancel arrived during their
        // preparation: the cancel is too late and the Run stays running
        // (ADR-0180 decision 11).
        let acknowledged = runtime
            .cancel(CancelJobRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(job.clone()),
                }),
                cancellation_nonce: Some(format!("cancel-{job}")),
            })
            .unwrap();
        assert_eq!(
            acknowledged.disposition,
            AckDisposition::AlreadyApplied as i32
        );
        assert_eq!(snapshot(&runtime, &job).state, JobState::Running as i32);
        assert_eq!(
            resource_policy(&runtime, 2, target).effective_memory_mib,
            Some(256)
        );
        hold.release.store(true, Ordering::Release);
        // The Run succeeds with its Results, and its resources are released.
        wait_for_state(&runtime, &job, JobState::Succeeded).await;
        let fresh = resource_policy(&runtime, 2, target);
        assert_eq!(fresh.draining_queries, 0);
        assert_eq!(fresh.effective_memory_mib, Some(512));
        assert_eq!(fresh.execution_units_in_use, 0);
        assert_eq!(runtime.query_memory.usage().accounts, 0);
        assert!(!shutdown.is_cancelled());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn resource_barrier_grandfathers_running_and_queued_weights_and_ignores_pure_results() {
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
        let a = open_session(&runtime, &catalog, 1, "a").await;
        let b = open_session(&runtime, &catalog, 2, "b").await;
        let c = open_session(&runtime, &catalog, 3, "c").await;
        let retained = submit(&runtime, weighted_request(&catalog, 10, "a", &a, 1, b"ok")).unwrap();
        wait_for_state(&runtime, &retained, JobState::Succeeded).await;
        let old_result = snapshot(&runtime, &retained).result.unwrap();
        let first = submit(
            &runtime,
            weighted_request(&catalog, 11, "a", &a, 4, b"block"),
        )
        .unwrap();
        let next = submit(
            &runtime,
            weighted_request(&catalog, 12, "b", &b, 4, b"block"),
        )
        .unwrap();
        wait_for_state(&runtime, &first, JobState::Running).await;
        let target = WorkerJobSettingsV1 {
            query_memory_mib: Some(256),
            query_execution_units: Some(1),
            ..Default::default()
        };
        let started = Instant::now();
        let pending = resource_policy(&runtime, 1, target);
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "ACK must not wait for long Query drain"
        );
        assert_eq!(pending.draining_queries, 2);
        assert_eq!(pending.effective_execution_units, None);
        assert_eq!(pending.target_execution_units, Some(1));
        assert_eq!(pending.execution_units_in_use, 4);
        let error =
            submit(&runtime, weighted_request(&catalog, 13, "c", &c, 1, b"ok")).unwrap_err();
        assert_eq!(error.message(), "queryResourcePolicyDraining");
        // Open remains usable while new Query submissions are paused.
        let _new_session = open_session(&runtime, &catalog, 14, "d").await;
        resource_cancel(&runtime, &first);
        wait_for_state(&runtime, &next, JobState::Running).await;
        assert_eq!(
            runtime.lock().unwrap().jobs[&next]
                .query_resources
                .as_ref()
                .unwrap()
                .query_execution_units,
            None
        );
        resource_cancel(&runtime, &next);
        wait_for_state(&runtime, &next, JobState::Canceled).await;
        let effective = resource_policy(&runtime, 1, target);
        assert!(effective.reading_sequence > pending.reading_sequence);
        assert_eq!(effective.effective_execution_units, Some(1));
        assert_eq!(effective.effective_memory_mib, Some(256));
        assert_eq!(effective.draining_queries, 0);
        assert_eq!(effective.execution_units_in_use, 0);
        assert_eq!(runtime.query_memory.usage().accounts, 0);
        assert_eq!(
            snapshot(&runtime, &retained).result.unwrap(),
            old_result,
            "old pure Run/result is not resized or evicted"
        );
        let counts = runtime.lock().unwrap().jobs.len();
        let error =
            submit(&runtime, weighted_request(&catalog, 15, "c", &c, 4, b"ok")).unwrap_err();
        assert_eq!(error.message(), "queryExecutionBudgetExceeded");
        assert_eq!(
            runtime.lock().unwrap().jobs.len(),
            counts,
            "rejection consumes no admission capacity"
        );
        let last = submit(&runtime, weighted_request(&catalog, 16, "c", &c, 1, b"ok")).unwrap();
        wait_for_state(&runtime, &last, JobState::Succeeded).await;
        runtime.worker_shutdown.cancel();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn resource_target_updates_withdrawal_and_unrelated_settings_do_not_resize_live_queries()
    {
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
        let a = open_session(&runtime, &catalog, 1, "a").await;
        let first = submit(
            &runtime,
            weighted_request(&catalog, 10, "a", &a, 4, b"block"),
        )
        .unwrap();
        wait_for_state(&runtime, &first, JobState::Running).await;
        let frozen = runtime.lock().unwrap().jobs[&first].query_resources.clone();
        for (revision, target) in [(1, Some(4)), (2, Some(1)), (3, Some(8))] {
            let pending = resource_policy(
                &runtime,
                revision,
                WorkerJobSettingsV1 {
                    query_execution_units: target,
                    ..Default::default()
                },
            );
            assert_eq!(pending.draining_queries, 1);
            assert_eq!(pending.effective_execution_units, None);
            assert_eq!(pending.cohort_id, "query-cohort-0");
        }
        let withdrawn = resource_policy(&runtime, 4, WorkerJobSettingsV1::default());
        assert_eq!(withdrawn.draining_queries, 0);
        assert_eq!(withdrawn.effective_revision, "settings-4");
        assert_eq!(runtime.lock().unwrap().jobs[&first].query_resources, frozen);
        let unrelated = resource_policy(
            &runtime,
            5,
            WorkerJobSettingsV1 {
                result_rows: 10,
                ..Default::default()
            },
        );
        assert_eq!(unrelated.draining_queries, 0);
        assert_eq!(unrelated.cohort_id, "query-cohort-0");
        resource_cancel(&runtime, &first);
        wait_for_state(&runtime, &first, JobState::Canceled).await;
        for (revision, memory, units) in [
            (6, Some(256), Some(4)),
            (7, Some(512), Some(8)),
            (8, None, None),
        ] {
            let effective = resource_policy(
                &runtime,
                revision,
                WorkerJobSettingsV1 {
                    query_memory_mib: memory,
                    query_execution_units: units,
                    ..Default::default()
                },
            );
            assert_eq!(effective.effective_memory_mib, memory);
            assert_eq!(effective.effective_execution_units, units);
            assert_eq!(effective.draining_queries, 0);
        }
        runtime.worker_shutdown.cancel();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn weighted_bypass_is_bounded_and_same_window_fifo_survives_new_arrivals() {
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
        let windows = ["a", "a", "a", "b", "b", "c", "b"];
        let mut sessions = Vec::new();
        for (index, window) in windows.iter().enumerate() {
            sessions.push(open_session(&runtime, &catalog, index as u64 + 1, window).await);
        }
        let mut policy = WorkerJobSettingsV1 {
            query_execution_units: Some(4),
            ..Default::default()
        };
        resource_policy(&runtime, 1, policy);
        let weights = [3, 4, 1, 1, 1, 1];
        let ids = (0..6)
            .map(|index| {
                submit(
                    &runtime,
                    weighted_request(
                        &catalog,
                        index as u64 + 20,
                        windows[index],
                        &sessions[index],
                        weights[index],
                        b"block",
                    ),
                )
                .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(snapshot(&runtime, &ids[0]).state, JobState::Running as i32);
        policy.query_concurrency = 3;
        resource_policy(&runtime, 2, policy);
        wait_for_state(&runtime, &ids[3], JobState::Running).await;
        assert_eq!(runtime.lock().unwrap().query_resources.units_in_use, 4);
        resource_cancel(&runtime, &ids[0]);
        wait_for_state(&runtime, &ids[5], JobState::Running).await;
        wait_for_state(&runtime, &ids[4], JobState::Running).await;
        assert_eq!(
            snapshot(&runtime, &ids[2]).state,
            JobState::Queued as i32,
            "same-Window small A3 cannot pass A2"
        );
        let arriving = submit(
            &runtime,
            weighted_request(&catalog, 30, "b", &sessions[6], 1, b"block"),
        )
        .unwrap();
        resource_cancel(&runtime, &ids[3]);
        wait_for_state(&runtime, &ids[3], JobState::Canceled).await;
        assert_eq!(
            snapshot(&runtime, &arriving).state,
            JobState::Queued as i32,
            "new arrivals cannot renew the heavy head's exhausted bypass credits"
        );
        let extra = open_session(&runtime, &catalog, 40, "open-window").await;
        assert!(
            !extra.is_empty(),
            "other classes continue while Query deliberately leaves capacity unused"
        );
        resource_cancel(&runtime, &ids[5]);
        resource_cancel(&runtime, &ids[4]);
        wait_for_state(&runtime, &ids[1], JobState::Running).await;
        assert_eq!(runtime.lock().unwrap().query_resources.units_in_use, 4);
        resource_cancel(&runtime, &ids[1]);
        wait_for_state(&runtime, &arriving, JobState::Running).await;
        wait_for_state(&runtime, &ids[2], JobState::Running).await;
        runtime
            .release_owner(owner(OwnerKind::Process, "a", "a"))
            .unwrap();
        runtime
            .release_owner(owner(OwnerKind::Process, "b", "b"))
            .unwrap();
        wait_for_state(&runtime, &arriving, JobState::Canceled).await;
        wait_for_state(&runtime, &ids[2], JobState::Canceled).await;
        let state = runtime.lock().unwrap();
        assert_eq!(state.query_resources.units_in_use, 0);
        assert!(state.query_resources.protected.is_none());
        assert_eq!(runtime.query_memory.usage().accounts, 0);
        runtime.worker_shutdown.cancel();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn increasing_slots_selects_rotating_windows_without_preemption() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let mut sessions = Vec::new();
        let windows = ["window-a", "window-a", "window-a", "window-b", "window-c"];
        for (index, window) in windows.iter().enumerate() {
            sessions.push(open_session(&runtime, &catalog, index as u64 + 1, window).await);
        }
        let jobs = windows
            .iter()
            .enumerate()
            .map(|(index, window)| {
                submit(
                    &runtime,
                    request(
                        &catalog,
                        index as u64 + 20,
                        "lifecycle.query",
                        owner(OwnerKind::Session, window, &sessions[index]),
                        Some(&sessions[index]),
                        b"block",
                    ),
                )
                .unwrap()
            })
            .collect::<Vec<_>>();
        runtime
            .apply_policy(ApplyAdmissionPolicyRequest {
                context: None,
                policy_revision: Some(worker_policy_revision_v1(1)),
                values: prisena_format_plugin_contract::encode_worker_job_settings_v1(
                    &WorkerJobSettingsV1 {
                        query_concurrency: 3,
                        ..WorkerJobSettingsV1::default()
                    },
                ),
            })
            .unwrap();
        for index in [0, 3, 4] {
            wait_for_state(&runtime, &jobs[index], JobState::Running).await;
        }
        for index in [1, 2] {
            assert_eq!(
                snapshot(&runtime, &jobs[index]).state,
                JobState::Queued as i32
            );
        }
        runtime
            .apply_policy(ApplyAdmissionPolicyRequest {
                context: None,
                policy_revision: Some(worker_policy_revision_v1(2)),
                values: prisena_format_plugin_contract::encode_worker_job_settings_v1(
                    &WorkerJobSettingsV1::default(),
                ),
            })
            .unwrap();
        assert_eq!(runtime.lock().unwrap().active.query, 3);
        // Reducing capacity does not preempt those starts or reset the cursor.
        for index in [0, 3, 4] {
            runtime
                .cancel(CancelJobRequest {
                    context: None,
                    job: Some(JobReference {
                        job_id: Some(jobs[index].clone()),
                    }),
                    cancellation_nonce: Some(format!("cancel-{}", jobs[index])),
                })
                .unwrap();
        }
        wait_for_state(&runtime, &jobs[1], JobState::Running).await;
        assert_eq!(snapshot(&runtime, &jobs[2]).state, JobState::Queued as i32);
        runtime
            .release_owner(owner(OwnerKind::Process, "window-a", "window-a"))
            .unwrap();
        wait_for_state(&runtime, &jobs[1], JobState::Canceled).await;
        wait_for_state(&runtime, &jobs[2], JobState::Canceled).await;
        let state = runtime.lock().unwrap();
        assert!(state.queue.is_empty());
        assert!(
            state
                .window_turns
                .iter()
                .all(|turns| turns.pending.is_empty())
        );
        assert_eq!(state.active.execution_permits, 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn session_job_requires_exact_source_correlation() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let session_id = open_session(&runtime, &catalog, 1, "window-1").await;
        let mut missing = request(
            &catalog,
            2,
            "lifecycle.query",
            owner(OwnerKind::Session, "window-1", &session_id),
            Some(&session_id),
            b"echo",
        );
        missing.source_reference = None;
        assert_eq!(
            submit(&runtime, missing).unwrap_err().code(),
            tonic::Code::FailedPrecondition
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn query_success_requires_one_exactly_correlated_run_envelope() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let (diagnostic_host, _diagnostic_worker) = diagnostic_pair(&runtime);
        let session_id = open_session(&runtime, &catalog, 1, "window-1").await;

        for (sequence, payload, expected_code) in [
            (
                2,
                b"missing-query-envelope".as_slice(),
                "missingQueryRunEnvelope",
            ),
            (
                3,
                b"mismatched-query-envelope".as_slice(),
                "invalidQueryRunEnvelope",
            ),
        ] {
            let id = submit(
                &runtime,
                request(
                    &catalog,
                    sequence,
                    "lifecycle.query",
                    owner(OwnerKind::Session, "window-1", &session_id),
                    Some(&session_id),
                    payload,
                ),
            )
            .unwrap();
            wait_for_state(&runtime, &id, JobState::Failed).await;
            let snapshot = snapshot(&runtime, &id);
            assert_eq!(
                snapshot.failure.and_then(|failure| failure.code).as_deref(),
                Some(expected_code)
            );
            let end = diagnostic_end(&diagnostic_host, &id).await;
            assert_eq!(
                end.flags,
                1 | prisena_format_plugin_contract::worker_diagnostics::FAILED
            );
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_job_policy_narrows_a_larger_declared_result_maximum() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let session_id = open_session(&runtime, &catalog, 1, "window-1").await;
        // Every lifecycle operation declares 2 MiB; these Jobs' policy allows 1 MiB.
        let narrow = |mut submit: SubmitJobRequest| {
            let settings = WorkerJobSettingsV1 {
                result_payload_mib: 1,
                ..WorkerJobSettingsV1::default()
            };
            submit.policy.as_mut().unwrap().values =
                prisena_format_plugin_contract::encode_worker_job_policy_v1(
                    settings.job_policy(WorkerOpenReadPolicyV1::default()),
                );
            submit
        };

        let query = submit(
            &runtime,
            narrow(request(
                &catalog,
                2,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-1", &session_id),
                Some(&session_id),
                b"echo",
            )),
        )
        .unwrap();
        // The adapter and its Run envelope both see the narrowed allowance.
        wait_for_state(&runtime, &query, JobState::Succeeded).await;
        assert_eq!(
            adapter.last_result_payload_bytes.load(Ordering::Acquire),
            MIB
        );

        let open = submit(
            &runtime,
            narrow(request(
                &catalog,
                3,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-2", "open-2"),
                None,
                b"block",
            )),
        )
        .unwrap();
        wait_for_state(&runtime, &open, JobState::Running).await;
        assert_eq!(runtime.lock().unwrap().jobs[&open].result_reservation, MIB);
        adapter.release();
        wait_for_state(&runtime, &open, JobState::Succeeded).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn one_unfinished_query_per_session_and_fifo_capacity_survive_cancel_drain() {
        let adapter = TestAdapter::new();
        let policy = JobRuntimePolicy {
            query_concurrency: 1,
            ..JobRuntimePolicy::default()
        };
        let (runtime, _, catalog) = runtime(policy, Arc::clone(&adapter));
        let first_session = open_session(&runtime, &catalog, 1, "window-1").await;
        let second_session = open_session(&runtime, &catalog, 2, "window-2").await;
        let first_id = submit(
            &runtime,
            request(
                &catalog,
                3,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-1", &first_session),
                Some(&first_session),
                b"slow-cancel",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &first_id, JobState::Running).await;
        let duplicate_session = request(
            &catalog,
            4,
            "lifecycle.query",
            owner(OwnerKind::Session, "window-1", &first_session),
            Some(&first_session),
            b"echo",
        );
        assert_eq!(
            submit(&runtime, duplicate_session).unwrap_err().code(),
            tonic::Code::AlreadyExists
        );
        let second_id = submit(
            &runtime,
            request(
                &catalog,
                5,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-2", &second_session),
                Some(&second_session),
                b"echo",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &second_id, JobState::Queued).await;
        runtime
            .cancel(CancelJobRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(first_id.clone()),
                }),
                cancellation_nonce: Some("cancel-1".into()),
            })
            .unwrap();
        assert_eq!(
            AckDisposition::try_from(
                runtime
                    .cancel(CancelJobRequest {
                        context: None,
                        job: Some(JobReference {
                            job_id: Some(first_id.clone()),
                        }),
                        cancellation_nonce: Some("cancel-2".into()),
                    })
                    .unwrap()
                    .disposition
            )
            .unwrap(),
            AckDisposition::AlreadyApplied
        );
        let canceling = snapshot(&runtime, &first_id);
        assert_eq!(
            JobState::try_from(canceling.state).unwrap(),
            JobState::Canceling
        );
        wait_for_state(&runtime, &first_id, JobState::Canceled).await;
        wait_for_state(&runtime, &second_id, JobState::Succeeded).await;
        assert_eq!(adapter.executions.load(Ordering::Acquire), 4);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_query_whose_results_were_in_succeeds_through_a_late_cancel() {
        // ADR-0180 decision 11: the reader's cancel reached the Query after
        // its adapter kept the Results; the Run succeeds with them.
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let session = open_session(&runtime, &catalog, 1, "window-1").await;
        let id = submit(
            &runtime,
            request(
                &catalog,
                2,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-1", &session),
                Some(&session),
                b"publish-after-cancel",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Running).await;
        runtime
            .cancel(CancelJobRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(id.clone()),
                }),
                cancellation_nonce: Some("late-cancel".into()),
            })
            .unwrap();
        assert_eq!(
            JobState::try_from(snapshot(&runtime, &id).state).unwrap(),
            JobState::Canceling
        );
        adapter.release();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        assert!(snapshot(&runtime, &id).result.is_some());
        assert!(!shutdown.is_cancelled());
    }

    /// Acceptance finding 3, at the runtime's claim: a reader's cancel that
    /// reaches a Query after its Results are in but before it kept its
    /// runtime metrics — here during what stands for its terminal barrier —
    /// fences the capture. The Run still succeeds with its Results and its
    /// plan phase; its capture is `notKept` (canceled while keeping).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_cancel_before_a_query_kept_its_capture_stops_only_the_capture() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let session = open_session(&runtime, &catalog, 1, "window-1").await;
        let id = submit(
            &runtime,
            query_request(&catalog, 2, &session, b"evidence-cancel-while-keeping"),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Running).await;
        let acknowledged = runtime
            .cancel(CancelJobRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(id.clone()),
                }),
                cancellation_nonce: Some("cancel-while-keeping".into()),
            })
            .unwrap();
        assert_eq!(acknowledged.disposition, AckDisposition::Fenced as i32);
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let reference = snapshot(&runtime, &id).result.unwrap();
        let envelope = serde_json::from_slice::<QueryRunEnvelopeV1>(
            reference.query_run_envelope_json.as_deref().unwrap(),
        )
        .unwrap();
        assert_eq!(
            envelope.capture,
            QueryCaptureOutcomeV1::NotKept {
                reason: QueryCaptureNotKeptReasonV1::CanceledWhileKeeping,
                budget: None,
                budget_mib: None,
                at_least_observations: None,
            }
        );
        assert_eq!(envelope.evidence_segment.observations, 0);
        assert!(envelope.result_coverage.is_some());
        let (results, segment) = fetch_evidence(&runtime, &reference);
        assert_eq!(results, b"evidence-cancel-while-keeping");
        let plan = br#"{"record":"head"}"#.len() + 1 + 1_001 + br#"{"record":"end"}"#.len() + 1;
        assert_eq!(segment.len(), plan);
        assert_eq!(adapter.evidence_events(), ["canceled while keeping"]);
        assert!(!shutdown.is_cancelled());
    }

    /// A cancel that arrives after a succeeded Query kept its capture — its
    /// result is being prepared — has nothing left to stop: it is too late,
    /// as for a Generation that published, and the Run succeeds with every
    /// metric it kept.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_cancel_after_a_query_kept_its_capture_is_too_late() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let session = open_session(&runtime, &catalog, 1, "window-1").await;
        let hold = PreparationHold::install(&runtime);
        let id = submit(&runtime, query_request(&catalog, 2, &session, b"evidence")).unwrap();
        hold.entered().await;
        let acknowledged = runtime
            .cancel(CancelJobRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(id.clone()),
                }),
                cancellation_nonce: Some("cancel-after-keeping".into()),
            })
            .unwrap();
        assert_eq!(
            acknowledged.disposition,
            AckDisposition::AlreadyApplied as i32
        );
        assert_eq!(
            JobState::try_from(snapshot(&runtime, &id).state).unwrap(),
            JobState::Running
        );
        hold.release();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let reference = snapshot(&runtime, &id).result.unwrap();
        let envelope = serde_json::from_slice::<QueryRunEnvelopeV1>(
            reference.query_run_envelope_json.as_deref().unwrap(),
        )
        .unwrap();
        assert_eq!(envelope.capture, QueryCaptureOutcomeV1::Complete);
        assert_eq!(fetch_evidence(&runtime, &reference).1, test_segment_bytes());
        assert!(adapter.evidence_events().is_empty());
        assert!(!shutdown.is_cancelled());
    }

    /// The answer to a late cancel does not depend on what the Run's
    /// capture kept (acceptance review): a Run with metrics (`evidence`) and
    /// one with none (`plain`, metrics off) both take their capture claim,
    /// so a cancel after it is too late for either and the Run succeeds as
    /// it was kept, while a cancel before it is fenced for either and the
    /// Run still succeeds with its Results.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_late_cancel_is_answered_alike_whatever_the_capture_kept() {
        for (request, kept) in [
            (&b"evidence"[..], QueryCaptureOutcomeV1::Complete),
            (&b"plain"[..], QueryCaptureOutcomeV1::NotCollected),
        ] {
            let adapter = TestAdapter::new();
            let (runtime, shutdown, catalog) =
                runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
            let session = open_session(&runtime, &catalog, 1, "window-1").await;
            let hold = PreparationHold::install(&runtime);
            let id = submit(&runtime, query_request(&catalog, 2, &session, request)).unwrap();
            hold.entered().await;
            let acknowledged = runtime
                .cancel(CancelJobRequest {
                    context: None,
                    job: Some(JobReference {
                        job_id: Some(id.clone()),
                    }),
                    cancellation_nonce: Some("cancel-after-the-claim".into()),
                })
                .unwrap();
            assert_eq!(
                (
                    acknowledged.disposition,
                    acknowledged.state_revision.as_deref()
                ),
                (AckDisposition::AlreadyApplied as i32, Some("kept")),
                "{}",
                String::from_utf8_lossy(request)
            );
            hold.release();
            wait_for_state(&runtime, &id, JobState::Succeeded).await;
            let reference = snapshot(&runtime, &id).result.unwrap();
            let envelope = serde_json::from_slice::<QueryRunEnvelopeV1>(
                reference.query_run_envelope_json.as_deref().unwrap(),
            )
            .unwrap();
            assert_eq!(envelope.capture, kept);
            assert!(!shutdown.is_cancelled());
        }
        // Before the claim: fenced alike, and the Run succeeds either way.
        for request in [
            &b"evidence-cancel-while-keeping"[..],
            &b"publish-after-cancel"[..],
        ] {
            let adapter = TestAdapter::new();
            let (runtime, shutdown, catalog) =
                runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
            let session = open_session(&runtime, &catalog, 1, "window-1").await;
            let id = submit(&runtime, query_request(&catalog, 2, &session, request)).unwrap();
            wait_for_state(&runtime, &id, JobState::Running).await;
            let acknowledged = runtime
                .cancel(CancelJobRequest {
                    context: None,
                    job: Some(JobReference {
                        job_id: Some(id.clone()),
                    }),
                    cancellation_nonce: Some("cancel-before-the-claim".into()),
                })
                .unwrap();
            assert_eq!(
                acknowledged.disposition,
                AckDisposition::Fenced as i32,
                "{}",
                String::from_utf8_lossy(request)
            );
            adapter.release();
            wait_for_state(&runtime, &id, JobState::Succeeded).await;
            assert!(!shutdown.is_cancelled());
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn closing_a_querys_owner_cancels_it_even_when_its_results_were_in() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let session = open_session(&runtime, &catalog, 1, "window-1").await;
        let id = submit(
            &runtime,
            request(
                &catalog,
                2,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-1", &session),
                Some(&session),
                b"publish-after-cancel",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Running).await;
        runtime
            .cancel(CancelJobRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(id.clone()),
                }),
                cancellation_nonce: Some("cancel-before-close".into()),
            })
            .unwrap();
        runtime
            .release_owner(owner(OwnerKind::Process, "window-1", "window-1"))
            .unwrap();
        adapter.release();
        wait_for_state(&runtime, &id, JobState::Canceled).await;
        assert!(!shutdown.is_cancelled());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn canceled_open_releases_a_session_returned_during_drain() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"publish-after-cancel",
            ),
        )
        .unwrap();
        let session_id = format!("session-{id}");
        wait_for_state(&runtime, &id, JobState::Running).await;
        wait_for_adapter_entry(&adapter).await;
        runtime
            .cancel(CancelJobRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(id.clone()),
                }),
                cancellation_nonce: Some("cancel-open-1".into()),
            })
            .unwrap();
        adapter.release();
        wait_for_state(&runtime, &id, JobState::Canceled).await;
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if adapter
                    .released_sessions
                    .lock()
                    .unwrap()
                    .contains(&session_id)
                {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        assert!(runtime.state.lock().unwrap().session_owners.is_empty());
        assert!(!shutdown.is_cancelled());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn final_source_fence_releases_a_session_returned_by_the_adapter() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let mut open = request(
            &catalog,
            1,
            "lifecycle.open",
            owner(OwnerKind::Open, "window-1", "open-fenced"),
            None,
            b"publish-after-cancel",
        );
        open.source_authority = Some(remote_source("source-fenced", "revision-fenced"));
        let id = submit(&runtime, open).unwrap();
        let session_id = format!("session-{id}");
        wait_for_state(&runtime, &id, JobState::AwaitingCredentials).await;
        let readiness = snapshot(&runtime, &id).credential_request.unwrap();
        runtime
            .supply_credentials(SupplyCredentialsRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(id.clone()),
                }),
                readiness_nonce: readiness.readiness_nonce,
                source_reference: readiness.source_reference,
                connection_revision: readiness.connection_revision,
                credential_generation: Some("generation-fenced".into()),
                availability: CredentialAvailability::Available as i32,
                material: Some(CredentialMaterial {
                    kind: CredentialKind::Anonymous as i32,
                    access_key_id: Vec::new(),
                    secret_access_key: Vec::new(),
                    session_token: Vec::new(),
                    expires_unix_seconds: None,
                }),
                unavailable_code: None,
            })
            .unwrap();
        wait_for_state(&runtime, &id, JobState::Running).await;
        runtime
            .state
            .lock()
            .unwrap()
            .jobs
            .get(&id)
            .unwrap()
            .source
            .as_ref()
            .unwrap()
            .install_revocation();
        adapter.release();
        wait_for_state(&runtime, &id, JobState::Failed).await;
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if adapter
                    .released_sessions
                    .lock()
                    .unwrap()
                    .contains(&session_id)
                {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        let snapshot = snapshot(&runtime, &id);
        assert_eq!(
            snapshot.failure.unwrap().code.as_deref(),
            Some("connectionRevisionRevoked")
        );
        assert!(runtime.state.lock().unwrap().session_owners.is_empty());
        assert!(!shutdown.is_cancelled());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn one_unfinished_generation_per_window_preserves_another_windows_fifo_place() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let first_id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.generate",
                owner(OwnerKind::Generation, "window-1", "generation-1"),
                None,
                b"block",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &first_id, JobState::Running).await;
        assert_eq!(
            submit(
                &runtime,
                request(
                    &catalog,
                    2,
                    "lifecycle.generate",
                    owner(OwnerKind::Generation, "window-1", "generation-2"),
                    None,
                    b"echo",
                )
            )
            .unwrap_err()
            .code(),
            tonic::Code::AlreadyExists
        );
        let peer_id = submit(
            &runtime,
            request(
                &catalog,
                3,
                "lifecycle.generate",
                owner(OwnerKind::Generation, "window-2", "generation-3"),
                None,
                b"echo",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &peer_id, JobState::Queued).await;
        adapter.release();
        wait_for_state(&runtime, &first_id, JobState::Succeeded).await;
        wait_for_state(&runtime, &peer_id, JobState::Succeeded).await;
    }

    /// A Generation whose result envelope no snapshot could carry fails
    /// before its publication claim: nothing is published or left staged,
    /// the Worker keeps running and the next Generation publishes.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_undeliverable_generation_fails_before_it_publishes() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let parent = tempfile::tempdir().unwrap();
        let generation = |sequence: u64, payload: &[u8]| {
            let mut submitted = request(
                &catalog,
                sequence,
                "lifecycle.generate",
                owner(
                    OwnerKind::Generation,
                    "window-1",
                    &format!("generation-{sequence}"),
                ),
                None,
                payload,
            );
            submitted.output_authority = Some(generation_output_authority_in(
                parent.path(),
                submitted.owner.as_ref().unwrap(),
                "lifecycle.generate",
                submitted.function_id.as_deref().unwrap(),
            ));
            submitted
        };

        let refused = submit(&runtime, generation(1, b"over-budget")).unwrap();
        wait_for_state(&runtime, &refused, JobState::Failed).await;
        let reading = snapshot(&runtime, &refused);
        let failure = reading.failure.unwrap();
        assert_eq!(
            (failure.code.as_deref(), failure.subject.as_deref()),
            (Some("resultTooLarge"), Some("result-envelope"))
        );
        assert_eq!(
            GenerationOutputDisposition::try_from(reading.generation_output_disposition),
            Ok(GenerationOutputDisposition::NotPublished)
        );
        // Neither the child nor its staging sibling remains.
        assert_eq!(std::fs::read_dir(parent.path()).unwrap().count(), 0);
        assert!(!shutdown.is_cancelled());

        let next = submit(&runtime, generation(2, b"echo")).unwrap();
        wait_for_state(&runtime, &next, JobState::Succeeded).await;
        assert_eq!(
            GenerationOutputDisposition::try_from(
                snapshot(&runtime, &next).generation_output_disposition
            ),
            Ok(GenerationOutputDisposition::Published)
        );
        assert!(!shutdown.is_cancelled());
    }

    /// A Generation whose result envelope is exactly the budget publishes,
    /// delivers the envelope it stated before its claim, and its snapshot is
    /// sent.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_generation_at_the_envelope_budget_delivers_what_it_stated() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let submitted = request(
            &catalog,
            1,
            "lifecycle.generate",
            owner(OwnerKind::Generation, "window-1", "generation-1"),
            None,
            b"at-budget",
        );
        let authority = submitted.output_authority.clone().unwrap();
        let job_id = submit(&runtime, submitted).unwrap();
        wait_for_state(&runtime, &job_id, JobState::Succeeded).await;

        let reading = snapshot(&runtime, &job_id);
        assert_eq!(
            GenerationOutputDisposition::try_from(reading.generation_output_disposition),
            Ok(GenerationOutputDisposition::Published)
        );
        let delivered = reading
            .result
            .as_ref()
            .and_then(|result| result.generation_result_envelope_json.clone())
            .unwrap();
        let stated = adapter.stated_envelope.lock().unwrap().clone().unwrap();
        assert_eq!(delivered.len(), MAX_GENERATION_RESULT_ENVELOPE_BYTES);
        assert_eq!(delivered, serde_json::to_vec(&stated).unwrap());
        bound_job_snapshot_event(reading).expect("its snapshot is sent");
        let published = PathBuf::from(std::ffi::OsString::from_vec(authority.canonical_parent))
            .join(authority.child_name.unwrap());
        for output in &stated.outputs {
            assert!(published.join(&output.relative_output_path).is_file());
        }
        assert!(!shutdown.is_cancelled());
    }

    /// A wire identity of exactly `bytes` bytes.
    fn widest(prefix: &str, bytes: usize) -> String {
        format!("{prefix}{}", "9".repeat(bytes - prefix.len()))
    }

    /// The results whose snapshots the widest-snapshot test bounds.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum WidestResult {
        Generation,
        Query,
        /// A failed Query whose result is its partial Run Evidence: the one
        /// snapshot that carries both a failure and a result.
        InterruptedQuery,
    }

    /// A finished Job whose every snapshot field is at its widest, its result
    /// carrying an envelope of the whole budget: a Query's Run envelope and
    /// evidence segment identity, or a Generation's result envelope.
    fn widest_result_record(kind: WidestResult) -> JobRecord {
        let query = kind != WidestResult::Generation;
        let catalog = catalog();
        let operation_key = if query {
            "lifecycle.query"
        } else {
            "lifecycle.generate"
        };
        let declaration = catalog
            .operations
            .iter()
            .find(|operation| operation.operation_key == operation_key)
            .unwrap()
            .clone();
        let id = widest("job-", 128);
        let owner = owner(OwnerKind::Generation, "window-1", "generation-1");
        let publication = Arc::new(GenerationPublicationControl::default());
        publication.claim().unwrap();
        publication.mark_published().unwrap();
        let envelope = vec![b'x'; MAX_RESULT_ENVELOPE_BYTES];
        JobRecord {
            raw_request: None,
            owner_key: OwnerKey::parse(&owner).unwrap(),
            owner,
            worker_group_id: "test.worker".into(),
            process_epoch: "test-epoch".into(),
            admission_policy_revision: widest("admission-", 128),
            target_kind: None,
            session_id: None,
            source_reference: None,
            connection_revision: None,
            source: None,
            output_authority: None,
            // A Query has no publication; stating one only widens it.
            publication: Some(publication),
            capture: None,
            credential_generation: None,
            class: ScheduleClass::from_declaration(&declaration).unwrap(),
            declaration,
            private_request: None,
            query_settings: None,
            query_resources: None,
            query_memory: None,
            local_profile: None,
            local_execution: None,
            reader: None,
            units_reserved: false,
            parameter_bytes: 0,
            result_reservation: 0,
            policy: AcceptedJobPolicy {
                revision: widest("policy-", 128),
                document_revision: 0,
                values: WorkerJobPolicyV1::default(),
            },
            state: if kind == WidestResult::InterruptedQuery {
                JobState::Failed
            } else {
                JobState::Succeeded
            },
            result_disposition: ResultDisposition::Available,
            progress: Some(JobProgress {
                phase: Some("p".repeat(MAX_PROGRESS_VALUE_BYTES)),
                completed: Some(u64::MAX.to_string()),
                total: Some(u64::MAX.to_string()),
                current_table: Some("t".repeat(MAX_PROGRESS_VALUE_BYTES)),
                current_format: Some("f".repeat(MAX_PROGRESS_VALUE_BYTES)),
                acknowledged_rows: Some(u64::MAX),
                completed_outputs: Some(u32::MAX),
                total_outputs: Some(u32::MAX),
            }),
            pending_progress: None,
            progress_updated_at: None,
            progress_flush_scheduled: false,
            failure: (kind == WidestResult::InterruptedQuery).then(|| {
                AdapterFailure::new(&"c".repeat(MAX_FAILURE_VALUE_BYTES), &"s".repeat(96))
                    .with_diagnostic(
                        prisena_format_plugin_contract::OperationDiagnosticV1::public_message(
                            prisena_format_plugin_contract::OperationFailureStage::Execution,
                            &"x".repeat(
                                prisena_format_plugin_contract::MAX_OPERATION_DIAGNOSTIC_BYTES,
                            ),
                        ),
                    )
                    .into_operation_failure()
                    .to_wire()
            }),
            result: Some(ResultData {
                result_id: format!("result-{id}"),
                bytes: None,
                encoded_bytes: u64::MAX,
                object_sha256: vec![0xff; 32],
                // An evidence-only result staged no frame; stating one only
                // widens the snapshot's timing.
                results_frame: true,
                results_fetched: false,
                expires_at: Instant::now() + Duration::from_secs(3_600),
                transfer_allowance_deadline: None,
                receipt_allowance: None,
                receipt_deadline: None,
                transfers: 0,
                transfer_completed: false,
                // Only an Open's result publishes a Session; stating one only
                // widens the snapshot.
                published_session_id: Some(widest("session-", 96)),
                query_run_envelope_json: query.then(|| envelope.clone()),
                generation_result_envelope_json: (!query).then_some(envelope),
                orphan_session_released: false,
                evidence: query.then(|| ResultEvidence {
                    reference: EvidenceSegmentReference {
                        encoded_bytes: u64::MAX,
                        chunks: u32::MAX,
                        segment_sha256: vec![0xff; 32],
                    },
                    staged: None,
                    next_chunk: 0,
                }),
            }),
            // Installed credentials clear the request; stating it only widens
            // the snapshot.
            credential_request: Some(CredentialRequest {
                job: Some(JobReference {
                    job_id: Some(id.clone()),
                }),
                readiness_nonce: Some(widest("readiness-", 128)),
                source_reference: Some(widest("source-", 96)),
                connection_revision: Some(widest("revision-", 96)),
            }),
            credential: None,
            cancellation: CancellationToken::new().into(),
            cancel_cause: None,
            slot_reserved: false,
            terminal_reserved: true,
            owner_released: false,
            channel: TEST_CHANNEL,
            channel_open: true,
            reader_range_attempted: false,
            terminal_at: Some(Instant::now()),
            received_at: Instant::now(),
            execution_micros: Some(u64::MAX),
            finalization_micros: Some(u64::MAX),
            phase_timing: WorkerJobTiming {
                open_source_micros: Some(u64::MAX),
                open_read_micros: Some(u64::MAX),
                open_decode_micros: Some(u64::MAX),
                open_capture_micros: Some(u64::MAX),
                open_document_micros: Some(u64::MAX),
                query_queue_wait_micros: Some(u64::MAX),
                query_plan_micros: Some(u64::MAX),
                query_execute_micros: Some(u64::MAX),
                query_encode_micros: Some(u64::MAX),
                query_metrics_micros: Some(u64::MAX),
                ..Default::default()
            },
            diagnostic_admission_generation: 0,
            diagnostic_peak: None,
            diagnostic_cohort_peak: None,
            diagnostic_queue: None,
            diagnostic_reasons: 0,
            native_last_snapshot: None,
            native_execution: None,
            native_failure: None,
            _native_metadata_payment: None,
            _native_dto_payment: None,
            id,
        }
    }

    /// Every snapshot of a result fits one control message: the channel's
    /// own `JobRecord::snapshot` builds the widest one, with an envelope of
    /// the whole budget, and the channel's bound encodes it. The exhaustive
    /// patterns fail to compile when a snapshot message gains a field; give
    /// it its widest value in `widest_result_record` before naming it here.
    #[test]
    fn the_widest_result_snapshot_fits_one_control_message() {
        let context = CallContext {
            worker_epoch: Some(widest("epoch-", MAX_PROCESS_EPOCH_BYTES)),
            connection_epoch: u64::MAX,
        };
        for kind in [
            WidestResult::Generation,
            WidestResult::Query,
            WidestResult::InterruptedQuery,
        ] {
            let query = kind != WidestResult::Generation;
            let snapshot = widest_result_record(kind).snapshot(&context);
            // State and dispositions are one-byte enumerations.
            let JobSnapshot {
                job,
                state: _,
                result_disposition: _,
                progress,
                failure,
                result,
                credential_request,
                job_policy_revision,
                admission_policy_revision,
                generation_output_disposition,
                worker_timing,
                reader_readiness,
            } = &snapshot;
            // Result publication follows actual join, which clears readiness;
            // preserve this widest-result cohort rather than weakening its bound.
            assert!(reader_readiness.is_none());
            assert_eq!(
                job.as_ref()
                    .and_then(|job| job.job_id.as_deref())
                    .map(str::len),
                Some(128)
            );
            let JobProgress {
                phase,
                completed,
                total,
                current_table,
                current_format,
                acknowledged_rows,
                completed_outputs,
                total_outputs,
            } = progress.as_ref().unwrap();
            for value in [phase, current_table, current_format] {
                assert_eq!(
                    value.as_deref().map(str::len),
                    Some(MAX_PROGRESS_VALUE_BYTES)
                );
            }
            for value in [completed, total] {
                assert_eq!(value.as_deref(), Some("18446744073709551615"));
            }
            assert_eq!(
                (*acknowledged_rows, *completed_outputs, *total_outputs),
                (Some(u64::MAX), Some(u32::MAX), Some(u32::MAX))
            );
            // Only a Query that failed with partial evidence carries both a
            // failure and a result; `bound_job_snapshot_event` bounds a
            // failure's detail.
            assert_eq!(failure.is_some(), kind == WidestResult::InterruptedQuery);
            let ResultReference {
                context: result_context,
                job: result_job,
                result_id,
                encoded_bytes,
                object_sha256,
                published_session,
                call_policy,
                query_run_envelope_json,
                generation_result_envelope_json,
                evidence_segment,
            } = result.as_ref().unwrap();
            assert_eq!(result_context.as_ref(), Some(&context));
            assert_eq!(result_job, job);
            assert_eq!(result_id.as_deref().map(str::len), Some(135));
            assert_eq!((*encoded_bytes, object_sha256.len()), (u64::MAX, 32));
            assert_eq!(
                published_session
                    .as_ref()
                    .and_then(|session| session.session_id.as_deref())
                    .map(str::len),
                Some(96)
            );
            // Requests carry a call policy; a snapshot never does.
            assert!(call_policy.is_none());
            let (carried, absent) = if query {
                (query_run_envelope_json, generation_result_envelope_json)
            } else {
                (generation_result_envelope_json, query_run_envelope_json)
            };
            assert_eq!(
                carried.as_ref().map(Vec::len),
                Some(MAX_RESULT_ENVELOPE_BYTES)
            );
            assert!(absent.is_none());
            // A Query result names its evidence segment at its widest.
            assert_eq!(
                evidence_segment.as_ref().map(|segment| (
                    segment.encoded_bytes,
                    segment.chunks,
                    segment.segment_sha256.len()
                )),
                query.then_some((u64::MAX, u32::MAX, 32))
            );
            let CredentialRequest {
                job: requested,
                readiness_nonce,
                source_reference,
                connection_revision,
            } = credential_request.as_ref().unwrap();
            assert_eq!(requested, job);
            assert_eq!(
                [readiness_nonce, source_reference, connection_revision]
                    .map(|value| value.as_deref().map(str::len)),
                [Some(128), Some(96), Some(96)]
            );
            assert_eq!(
                [job_policy_revision, admission_policy_revision]
                    .map(|value| value.as_deref().map(str::len)),
                [Some(128), Some(128)]
            );
            assert_eq!(
                GenerationOutputDisposition::try_from(*generation_output_disposition),
                Ok(GenerationOutputDisposition::Published)
            );
            let WorkerJobTiming {
                execution_micros,
                finalization_micros,
                private_result_bytes,
                open_source_micros,
                open_read_micros,
                open_decode_micros,
                open_capture_micros,
                open_document_micros,
                query_queue_wait_micros,
                query_plan_micros,
                query_execute_micros,
                query_encode_micros,
                query_metrics_micros,
            } = worker_timing.as_ref().unwrap();
            assert_eq!(
                [
                    *execution_micros,
                    *finalization_micros,
                    *private_result_bytes,
                    *open_source_micros,
                    *open_read_micros,
                    *open_decode_micros,
                    *open_capture_micros,
                    *open_document_micros,
                    *query_queue_wait_micros,
                    *query_plan_micros,
                    *query_execute_micros,
                    *query_encode_micros,
                    *query_metrics_micros,
                ],
                [Some(u64::MAX); 13]
            );

            let event =
                bound_job_snapshot_event(snapshot.clone()).expect("the widest snapshot is sent");
            let bytes = encoded_message_bytes(&event);
            let rest = bytes - MAX_RESULT_ENVELOPE_BYTES;
            assert!(bytes <= CONTROL_ENCODED_MESSAGE_BYTES);
            assert!(
                rest <= RESULT_SNAPSHOT_RESERVE_BYTES,
                "the rest of a result snapshot takes {rest} bytes"
            );
            // Only the failure's detail may give way, never the result.
            let Some(job_event::Event::Snapshot(sent)) = &event.event else {
                panic!("a snapshot event carries its snapshot");
            };
            assert_eq!(sent.result, snapshot.result);
            let detail_omitted = sent
                .failure
                .as_ref()
                .is_some_and(|failure| failure.detail_omitted && failure.diagnostic.is_none());
            println!(
                "widest {kind:?} result snapshot: {bytes} bytes, {rest} beside its envelope, {} bytes remaining{}",
                CONTROL_ENCODED_MESSAGE_BYTES - bytes,
                if detail_omitted {
                    ", its failure's detail omitted"
                } else {
                    ""
                },
            );
        }
    }

    /// The widest credentials the runtime accepts fit the one control
    /// message that carries them.
    #[test]
    fn the_widest_credentials_fit_one_control_message() {
        let request = JobRequest {
            request: u64::MAX,
            body: Some(job_request::Body::Credentials(SupplyCredentialsRequest {
                context: Some(CallContext {
                    worker_epoch: Some(widest("epoch-", MAX_PROCESS_EPOCH_BYTES)),
                    connection_epoch: u64::MAX,
                }),
                job: Some(JobReference {
                    job_id: Some(widest("job-", 128)),
                }),
                readiness_nonce: Some(widest("readiness-", 128)),
                source_reference: Some(widest("source-", 96)),
                connection_revision: Some(widest("revision-", 96)),
                credential_generation: Some(widest("generation-", 128)),
                availability: CredentialAvailability::Available as i32,
                material: Some(CredentialMaterial {
                    kind: CredentialKind::AwsStatic as i32,
                    access_key_id: vec![b'a'; MAX_CREDENTIAL_ACCESS_KEY_BYTES],
                    secret_access_key: vec![b's'; MAX_CREDENTIAL_SECRET_BYTES],
                    session_token: vec![b't'; MAX_CREDENTIAL_TOKEN_BYTES],
                    expires_unix_seconds: Some(u64::MAX),
                }),
                // Only unavailable credentials name a code; stating one only
                // widens the request.
                unavailable_code: Some(widest("code-", 96)),
            })),
        };
        let bytes = encoded_message_bytes(&request);
        assert!(
            bytes <= CONTROL_ENCODED_MESSAGE_BYTES,
            "the widest credentials take {bytes} bytes"
        );
        println!("widest credentials: {bytes} bytes");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn logical_preview_shares_the_query_execution_permit() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let session_id = open_session(&runtime, &catalog, 1, "window-1").await;
        let query_id = submit(
            &runtime,
            request(
                &catalog,
                2,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-1", &session_id),
                Some(&session_id),
                b"block",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &query_id, JobState::Running).await;
        let preview_id = submit(
            &runtime,
            request(
                &catalog,
                3,
                "lifecycle.logical-preview",
                owner(OwnerKind::Session, "window-1", &session_id),
                Some(&session_id),
                b"echo",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &preview_id, JobState::Queued).await;
        adapter.release();
        wait_for_state(&runtime, &query_id, JobState::Succeeded).await;
        wait_for_state(&runtime, &preview_id, JobState::Succeeded).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_channel_job_stays_until_its_channel_lets_go() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let open = |sequence: u64| {
            request(
                &catalog,
                sequence,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", &format!("open-{sequence}")),
                None,
                b"block",
            )
        };
        let other = runtime.submit_on_channel(8, open(1)).unwrap();
        let channeled = runtime.submit_on_channel(7, open(2)).unwrap();
        // A channel answers for its own Jobs; a gone Job is the runtime's to
        // answer.
        assert!(runtime.channel_foreign(7, &other).unwrap());
        assert!(!runtime.channel_foreign(7, &channeled).unwrap());
        assert!(runtime.channel_foreign(8, &channeled).unwrap());
        assert!(!runtime.channel_foreign(7, "job-404").unwrap());
        let view =
            |runtime: &JobRuntime| runtime.channel_view([&channeled]).unwrap().0.pop().unwrap();
        runtime
            .cancel(CancelJobRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(channeled.clone()),
                }),
                cancellation_nonce: Some("cancel-channel".into()),
            })
            .unwrap();
        wait_for_state(&runtime, &channeled, JobState::Canceled).await;
        // Settled, yet kept while its channel still reports it.
        let canceled = view(&runtime).unwrap();
        assert_eq!(canceled.state, JobState::Canceled as i32);
        runtime.close_channel_job(&channeled);
        assert_eq!(view(&runtime), None);
        adapter.release();
        wait_for_state(&runtime, &other, JobState::Succeeded).await;
    }

    struct FundedOpenPayload {
        bytes: Vec<u8>,
        _payment: crate::OpenResultPermit,
    }
    impl AsRef<[u8]> for FundedOpenPayload {
        fn as_ref(&self) -> &[u8] {
            &self.bytes
        }
    }
    fn funded_open_quote(capacity: usize) -> u64 {
        let shared = std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
            .extend(std::alloc::Layout::new::<FundedOpenPayload>())
            .unwrap()
            .0
            .pad_to_align()
            .size();
        u64::try_from(capacity.checked_add(shared).unwrap()).unwrap()
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn actual_open_receiver_retains_original_result_alias_and_shutdown_discards_unclaimed_hold()
     {
        let adapter = TestAdapter::new();
        adapter.fund_open.store(true, Ordering::Release);
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "receiver-open"),
                None,
                b"receiver",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let reference = snapshot(&runtime, &id).result.unwrap();
        let alias = runtime.result_reference(&reference).unwrap();
        runtime.finish_result_transfer(
            &id,
            reference.result_id.as_deref().unwrap(),
            ResultObject::Results,
            true,
        );
        assert!(runtime.payload_memory.usage().reserved > 0);
        let closing = runtime.clone();
        let waiter = tokio::spawn(async move { closing.shutdown().await });
        tokio::time::timeout(Duration::from_secs(1), async {
            while !runtime.payload_memory.usage().closing {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(
            runtime.payload_memory.usage().reserved > 0,
            "discarding the runtime hold cannot refund an escaped original result alias"
        );
        assert_eq!(alias.as_slice(), b"receiver");
        assert!(!waiter.is_finished());
        drop(alias);
        assert!(waiter.await.unwrap());
        assert_eq!(runtime.payload_memory.usage().reserved, 0);
        assert_eq!(runtime.payload_memory.usage().operations, 0);
        assert!(!shutdown.is_cancelled());
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutdown_discards_unclaimed_funded_open_without_waiting_for_unusable_result() {
        let adapter = TestAdapter::new();
        adapter.fund_open.store(true, Ordering::Release);
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "unclaimed-receiver"),
                None,
                b"unclaimed",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        assert_eq!(runtime.payload_memory.usage().operations, 1);
        assert!(runtime.shutdown().await);
        assert_eq!(runtime.payload_memory.usage().reserved, 0);
        assert_eq!(runtime.payload_memory.usage().operations, 0);
        assert!(!shutdown.is_cancelled());
    }

    fn descriptors_for_exact_test_file(path: &std::path::Path) -> usize {
        let original = std::fs::metadata(path).unwrap();
        let id = (original.dev(), original.ino());
        std::fs::read_dir("/dev/fd")
            .unwrap()
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().to_str()?.parse::<libc::c_int>().ok())
            .filter_map(|fd| {
                let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
                // SAFETY: fstat borrows the enumerated descriptor and writes stat on success.
                // A descriptor closed during enumeration is skipped; none is owned or closed.
                if unsafe { libc::fstat(fd, stat.as_mut_ptr()) } == 0 {
                    // SAFETY: successful fstat initialized the complete stat value.
                    Some(unsafe { stat.assume_init() })
                } else {
                    None
                }
            })
            .filter(|stat| stat.st_dev == id.0 as libc::dev_t && stat.st_ino == id.1 as libc::ino_t)
            .count()
    }

    #[test]
    fn exact_test_file_descriptor_count_tracks_open_duplicate_and_release() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("descriptor-observation.bin");
        let other = root.path().join("another-inode.bin");
        std::fs::write(&path, b"observed").unwrap();
        std::fs::write(&other, b"unrelated").unwrap();
        let unrelated = File::open(&other).unwrap();
        assert_eq!(descriptors_for_exact_test_file(&path), 0);
        let original = File::open(&path).unwrap();
        assert_eq!(descriptors_for_exact_test_file(&path), 1);
        let duplicate = original.try_clone().unwrap();
        assert_eq!(descriptors_for_exact_test_file(&path), 2);
        drop(original);
        assert_eq!(descriptors_for_exact_test_file(&path), 1);
        drop(duplicate);
        assert_eq!(descriptors_for_exact_test_file(&path), 0);
        assert_eq!(descriptors_for_exact_test_file(&other), 1);
        drop(unrelated);
        assert_eq!(descriptors_for_exact_test_file(&other), 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutdown_unclaimed_open_waits_for_actual_adapter_session_file_and_admission_cleanup() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("actual-session-hold.bin");
        std::fs::write(&path, b"actual adapter-owned Session resource").unwrap();
        let admission = Arc::new(tokio::sync::Semaphore::new(1));
        let hold = TestSessionHold {
            _file: File::open(&path).unwrap(),
            _admission: admission.clone().acquire_owned().await.unwrap(),
        };
        let adapter = TestAdapter::new();
        adapter.fund_open.store(true, Ordering::Release);
        *adapter.pending_open_hold.lock().unwrap() = Some(hold);
        let (entered, entry) = std::sync::mpsc::sync_channel(1);
        let (release, wait) = std::sync::mpsc::sync_channel(1);
        *adapter.session_release_entered.lock().unwrap() = Some(entered);
        *adapter.session_release_wait.lock().unwrap() = Some(wait);
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter.clone());
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "unclaimed-owned-session"),
                None,
                b"unclaimed",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let session = snapshot(&runtime, &id)
            .result
            .unwrap()
            .published_session
            .unwrap()
            .session_id
            .unwrap();
        assert!(adapter.session_holds.lock().unwrap().contains_key(&session));
        assert_eq!(descriptors_for_exact_test_file(&path), 1);
        assert_eq!(admission.available_permits(), 0);
        // A real running Job supplies the existing normal cancel-drain window;
        // the test does not alter the clock or fake a runtime-owned record.
        let blocking = submit(
            &runtime,
            request(
                &catalog,
                2,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "cleanup-drain-window"),
                None,
                b"block",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &blocking, JobState::Running).await;
        let closing = runtime.clone();
        let waiter = tokio::spawn(async move { closing.shutdown().await });
        entry
            .recv_timeout(Duration::from_secs(2))
            .expect("shutdown must actually invoke adapter.release_session");
        assert!(
            !waiter.is_finished(),
            "clean shutdown must wait for the actual blocked adapter teardown"
        );
        assert_eq!(runtime.cleanup_active.load(Ordering::Acquire), 1);
        assert_eq!(descriptors_for_exact_test_file(&path), 1);
        assert_eq!(admission.available_permits(), 0);
        assert!(adapter.session_holds.lock().unwrap().contains_key(&session));
        assert_eq!(
            runtime
                .release_session(
                    owner(OwnerKind::Session, "window-1", &session),
                    SessionReference {
                        session_id: Some(session.clone())
                    }
                )
                .unwrap_err()
                .code(),
            tonic::Code::Unavailable
        );
        assert_eq!(
            submit(
                &runtime,
                request(
                    &catalog,
                    3,
                    "lifecycle.open",
                    owner(OwnerKind::Open, "window-1", "new-work-after-shutdown"),
                    None,
                    b"new"
                )
            )
            .unwrap_err()
            .code(),
            tonic::Code::Unavailable
        );
        assert_eq!(
            runtime.cleanup_active.load(Ordering::Acquire),
            1,
            "external requests gain no teardown admission"
        );
        release.send(()).unwrap();
        assert!(waiter.await.unwrap());
        assert_eq!(
            adapter.released_sessions.lock().unwrap().as_slice(),
            [session]
        );
        assert!(adapter.session_holds.lock().unwrap().is_empty());
        assert_eq!(descriptors_for_exact_test_file(&path), 0);
        assert_eq!(admission.available_permits(), 1);
        assert_eq!(runtime.cleanup_active.load(Ordering::Acquire), 0);
        assert_eq!(runtime.payload_memory.usage().reserved, 0);
        assert_eq!(runtime.payload_memory.usage().operations, 0);
        assert!(!shutdown.is_cancelled());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn actual_query_context_has_no_open_receiver_and_uses_no_payload_account() {
        let adapter = TestAdapter::new();
        adapter.fund_open.store(true, Ordering::Release);
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let session = open_session(&runtime, &catalog, 1, "window-1").await;
        assert_eq!(runtime.payload_memory.usage().operations, 0);
        let query = submit(
            &runtime,
            request(
                &catalog,
                2,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-1", &session),
                Some(&session),
                b"query",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &query, JobState::Succeeded).await;
        assert_eq!(runtime.payload_memory.usage().operations, 0);
        assert_eq!(runtime.payload_memory.usage().reserved, 0);
        runtime
            .discard_result(snapshot(&runtime, &query).result.unwrap())
            .unwrap();
        assert!(!shutdown.is_cancelled());
    }

    struct FundedProjectionPayload {
        bytes: Vec<u8>,
        _payment: crate::RetainedProjectionPermit,
    }
    impl AsRef<[u8]> for FundedProjectionPayload {
        fn as_ref(&self) -> &[u8] {
            &self.bytes
        }
    }
    fn funded_projection_quote(capacity: usize) -> u64 {
        let shared = std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
            .extend(std::alloc::Layout::new::<FundedProjectionPayload>())
            .unwrap()
            .0
            .pad_to_align()
            .size();
        u64::try_from(capacity.checked_add(shared).unwrap()).unwrap()
    }
    fn funded_projection_request(session: &str, payload: &[u8]) -> ProjectRetainedRequest {
        ProjectRetainedRequest {
            context: None,
            session: Some(SessionReference {
                session_id: Some(session.into()),
            }),
            operation_key: Some("lifecycle.project".into()),
            inline_private_json: payload.to_vec(),
            staged_input: None,
            transfer_id: Some("funded-projection".into()),
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn actual_projection_aggregate_accounts_outlive_callbacks_and_recover_after_last_payload()
    {
        let adapter = TestAdapter::new();
        adapter.fund_projection.store(true, Ordering::Release);
        let q = funded_projection_quote(b"funded".len());
        let (runtime, shutdown, catalog) = runtime(
            JobRuntimePolicy {
                owned_payload_memory_bytes: q * 2,
                owned_payload_operations: 3,
                ..JobRuntimePolicy::default()
            },
            adapter,
        );
        let session = open_session(&runtime, &catalog, 1, "window-1").await;
        let first = runtime
            .project_retained(funded_projection_request(&session, b"funded"))
            .unwrap();
        let second = runtime
            .project_retained(funded_projection_request(&session, b"funded"))
            .unwrap();
        assert_eq!(runtime.lock().unwrap().retained_projection_active, 0);
        assert_eq!(runtime.payload_memory.usage().reserved, q * 2);
        assert_eq!(runtime.payload_memory.usage().operations, 2);
        assert_eq!(
            runtime
                .project_retained(funded_projection_request(&session, b"funded"))
                .unwrap_err()
                .code(),
            tonic::Code::FailedPrecondition
        );
        assert_eq!(
            runtime.payload_memory.usage().operations,
            2,
            "failed callback account closes without losing existing owners"
        );
        let alias = first.clone();
        drop(first);
        assert_eq!(runtime.payload_memory.usage().reserved, q * 2);
        drop(alias);
        assert_eq!(runtime.payload_memory.usage().reserved, q);
        let recovery = runtime
            .project_retained(funded_projection_request(&session, b"funded"))
            .unwrap();
        assert_eq!(recovery.as_slice(), b"funded");
        drop(second);
        drop(recovery);
        assert_eq!(runtime.payload_memory.usage().reserved, 0);
        assert_eq!(runtime.payload_memory.usage().operations, 0);
        assert!(!shutdown.is_cancelled());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn actual_projection_shutdown_waits_for_original_framing_alias_and_denies_new_work() {
        let adapter = TestAdapter::new();
        adapter.fund_projection.store(true, Ordering::Release);
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let session = open_session(&runtime, &catalog, 1, "window-1").await;
        let payload = runtime
            .project_retained(funded_projection_request(&session, b"funded"))
            .unwrap();
        let alias = payload.clone();
        let closing = runtime.clone();
        let waiter = tokio::spawn(async move { closing.shutdown().await });
        tokio::time::timeout(Duration::from_secs(1), async {
            while !runtime.payload_memory.usage().closing {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(!waiter.is_finished());
        assert_eq!(
            runtime
                .project_retained(funded_projection_request(&session, b"funded"))
                .unwrap_err()
                .code(),
            tonic::Code::Unavailable
        );
        drop(payload);
        assert!(runtime.payload_memory.usage().reserved > 0);
        assert!(!waiter.is_finished());
        drop(alias);
        assert!(waiter.await.unwrap());
        assert_eq!(runtime.payload_memory.usage().reserved, 0);
        assert_eq!(runtime.payload_memory.usage().operations, 0);
        assert!(!shutdown.is_cancelled());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn actual_projection_canceled_admission_and_owning_panic_release_without_source_work() {
        let adapter = TestAdapter::new();
        adapter.fund_projection.store(true, Ordering::Release);
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let session = open_session(&runtime, &catalog, 1, "window-1").await;
        let canceled = CancellationToken::new();
        canceled.cancel();
        assert_eq!(
            runtime
                .project_retained_with_cancellation(
                    funded_projection_request(&session, b"funded"),
                    canceled
                )
                .unwrap_err()
                .code(),
            tonic::Code::Cancelled
        );
        assert_eq!(runtime.payload_memory.usage().operations, 0);
        assert!(
            runtime
                .project_retained(funded_projection_request(&session, b"funded-panic"))
                .is_err()
        );
        assert_eq!(runtime.payload_memory.usage().reserved, 0);
        assert_eq!(runtime.payload_memory.usage().operations, 0);
        let recovery = runtime
            .project_retained(funded_projection_request(&session, b"funded"))
            .unwrap();
        drop(recovery);
        assert_eq!(runtime.payload_memory.usage().operations, 0);
        assert!(!shutdown.is_cancelled());
    }

    struct OriginalResultOwner {
        bytes: Vec<u8>,
        drops: Arc<AtomicUsize>,
    }
    impl AsRef<[u8]> for OriginalResultOwner {
        fn as_ref(&self) -> &[u8] {
            &self.bytes
        }
    }
    impl Drop for OriginalResultOwner {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::AcqRel);
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn owned_result_survives_preparation_retention_discard_and_last_actual_transfer_alias() {
        let adapter = TestAdapter::new();
        let drops = Arc::new(AtomicUsize::new(0));
        let original = Arc::new(OriginalResultOwner {
            bytes: b"original funded result".to_vec(),
            drops: drops.clone(),
        });
        let ptr = original.bytes.as_ptr();
        let weak = Arc::downgrade(&original);
        *adapter.owned_payload.lock().unwrap() = Some(AdapterPayload::from_shared_owner(original));
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "owned-open"),
                None,
                b"request",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let reference = snapshot(&runtime, &id).result.unwrap();
        assert_eq!(
            reference.object_sha256,
            Sha256::digest(b"original funded result").to_vec()
        );
        let first = runtime.result_reference(&reference).unwrap();
        let second = runtime.result_reference(&reference).unwrap();
        assert_eq!(first.as_slice().as_ptr(), ptr);
        assert_eq!(second.as_slice().as_ptr(), ptr);
        runtime.discard_result(reference.clone()).unwrap();
        assert!(weak.upgrade().is_some());
        runtime.finish_result_transfer(
            &id,
            reference.result_id.as_deref().unwrap(),
            ResultObject::Results,
            false,
        );
        drop(first);
        assert_eq!(drops.load(Ordering::Acquire), 0);
        runtime.finish_result_transfer(
            &id,
            reference.result_id.as_deref().unwrap(),
            ResultObject::Results,
            false,
        );
        assert_eq!(runtime.lock().unwrap().result_reserved_bytes, 0);
        assert!(
            weak.upgrade().is_some(),
            "the last transfer value still owns its original payment"
        );
        assert_eq!(second.as_slice(), b"original funded result");
        drop(second);
        assert!(weak.upgrade().is_none());
        assert_eq!(drops.load(Ordering::Acquire), 1);
        assert!(!shutdown.is_cancelled());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn retained_projection_returns_the_original_owner_without_vec_extraction() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter.clone());
        let session_id = open_session(&runtime, &catalog, 1, "window-1").await;
        let drops = Arc::new(AtomicUsize::new(0));
        let original = Arc::new(OriginalResultOwner {
            bytes: b"original projection".to_vec(),
            drops: drops.clone(),
        });
        let ptr = original.bytes.as_ptr();
        let weak = Arc::downgrade(&original);
        *adapter.owned_payload.lock().unwrap() = Some(AdapterPayload::from_shared_owner(original));
        let result = runtime
            .project_retained(ProjectRetainedRequest {
                context: None,
                session: Some(SessionReference {
                    session_id: Some(session_id),
                }),
                operation_key: Some("lifecycle.project".into()),
                inline_private_json: b"{}".to_vec(),
                staged_input: None,
                transfer_id: Some("owned-projection".into()),
            })
            .unwrap();
        assert_eq!(runtime.lock().unwrap().retained_projection_active, 0);
        assert_eq!(result.as_slice().as_ptr(), ptr);
        assert!(weak.upgrade().is_some());
        assert_eq!(drops.load(Ordering::Acquire), 0);
        drop(result);
        assert!(weak.upgrade().is_none());
        assert_eq!(drops.load(Ordering::Acquire), 1);
        assert!(!shutdown.is_cancelled());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn result_fetch_is_repeatable_and_receipt_is_idempotent() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"result",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let result = snapshot(&runtime, &id).result.unwrap();
        let session_id = result
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.clone())
            .unwrap();
        assert_eq!(
            submit(
                &runtime,
                request(
                    &catalog,
                    2,
                    "lifecycle.query",
                    owner(OwnerKind::Session, "window-1", &session_id),
                    Some(&session_id),
                    b"query",
                )
            )
            .unwrap_err()
            .code(),
            tonic::Code::FailedPrecondition
        );
        assert_eq!(
            runtime.result_reference(&result).unwrap().as_slice(),
            b"result"
        );
        runtime.finish_result_transfer(
            &id,
            result.result_id.as_deref().unwrap(),
            ResultObject::Results,
            true,
        );
        assert_eq!(
            runtime.result_reference(&result).unwrap().as_slice(),
            b"result"
        );
        runtime.finish_result_transfer(
            &id,
            result.result_id.as_deref().unwrap(),
            ResultObject::Results,
            true,
        );
        assert_eq!(
            AckDisposition::try_from(
                runtime
                    .acknowledge_result(result.clone())
                    .unwrap()
                    .disposition
            )
            .unwrap(),
            AckDisposition::Claimed
        );
        assert_eq!(
            AckDisposition::try_from(
                runtime
                    .acknowledge_result(result.clone())
                    .unwrap()
                    .disposition
            )
            .unwrap(),
            AckDisposition::AlreadyApplied
        );
        // Once its channel has sent the settled snapshot, nothing keeps the
        // Job for a late receipt.
        runtime.close_channel_job(&id);
        assert!(!runtime.state.lock().unwrap().jobs.contains_key(&id));
        assert_eq!(
            runtime.acknowledge_result(result).unwrap_err().code(),
            tonic::Code::NotFound
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn discarding_an_open_result_releases_its_orphan_session_once() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"result",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let result = snapshot(&runtime, &id).result.unwrap();
        assert_eq!(
            AckDisposition::try_from(runtime.discard_result(result.clone()).unwrap().disposition)
                .unwrap(),
            AckDisposition::Discarded
        );
        assert_eq!(
            AckDisposition::try_from(runtime.discard_result(result.clone()).unwrap().disposition)
                .unwrap(),
            AckDisposition::AlreadyApplied
        );
        assert_eq!(
            AckDisposition::try_from(runtime.acknowledge_result(result).unwrap().disposition)
                .unwrap(),
            AckDisposition::Unavailable
        );
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if adapter.released_sessions.lock().unwrap().len() == 1 {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        assert!(runtime.state.lock().unwrap().session_owners.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn unclaimed_result_expiry_does_not_renew_on_poll() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"result",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        runtime
            .state
            .lock()
            .unwrap()
            .jobs
            .get_mut(&id)
            .unwrap()
            .result
            .as_mut()
            .unwrap()
            .expires_at = Instant::now() + Duration::from_millis(25);
        tokio::time::sleep(Duration::from_millis(40)).await;
        let snapshot = snapshot(&runtime, &id);
        assert_eq!(
            ResultDisposition::try_from(snapshot.result_disposition).unwrap(),
            ResultDisposition::Expired
        );
        assert_eq!(
            runtime
                .result_reference(&snapshot.result.unwrap())
                .unwrap_err()
                .code(),
            tonic::Code::FailedPrecondition
        );
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if adapter.released_sessions.lock().unwrap().len() == 1 {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        assert!(runtime.state.lock().unwrap().session_owners.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_transfer_crossing_expiry_gets_one_bounded_receipt_allowance() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"result",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        runtime
            .state
            .lock()
            .unwrap()
            .jobs
            .get_mut(&id)
            .unwrap()
            .result
            .as_mut()
            .unwrap()
            .expires_at = Instant::now() + Duration::from_millis(25);
        let result = snapshot(&runtime, &id).result.unwrap();
        runtime.result_reference(&result).unwrap();
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert_eq!(
            ResultDisposition::try_from(snapshot(&runtime, &id).result_disposition).unwrap(),
            ResultDisposition::Available
        );
        assert_eq!(
            runtime.result_reference(&result).unwrap_err().code(),
            tonic::Code::FailedPrecondition
        );
        runtime.finish_result_transfer(
            &id,
            result.result_id.as_deref().unwrap(),
            ResultObject::Results,
            true,
        );
        assert_eq!(
            AckDisposition::try_from(runtime.acknowledge_result(result).unwrap().disposition)
                .unwrap(),
            AckDisposition::Claimed
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_in_flight_result_transfer_keeps_its_frozen_call_allowance() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-call-policy"),
                None,
                b"result",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        runtime
            .state
            .lock()
            .unwrap()
            .jobs
            .get_mut(&id)
            .unwrap()
            .result
            .as_mut()
            .unwrap()
            .expires_at = Instant::now() + Duration::from_millis(25);
        let mut result = snapshot(&runtime, &id).result.unwrap();
        result.call_policy = Some(call_policy_snapshot(
            0,
            WorkerJobSettingsV1::default().call_policy(),
        ));
        runtime
            .result_reference_with_policy(&result, result.call_policy.as_ref())
            .unwrap();

        let shorter = WorkerJobSettingsV1 {
            control_timeout_seconds: 1,
            transfer_timeout_seconds: 1,
            ..WorkerJobSettingsV1::default()
        };
        runtime
            .apply_policy(ApplyAdmissionPolicyRequest {
                context: None,
                policy_revision: Some(worker_policy_revision_v1(1)),
                values: prisena_format_plugin_contract::encode_worker_job_settings_v1(&shorter),
            })
            .unwrap();
        tokio::time::sleep(Duration::from_millis(40)).await;
        runtime.finish_result_transfer(
            &id,
            result.result_id.as_deref().unwrap(),
            ResultObject::Results,
            true,
        );

        let receipt_deadline = runtime
            .state
            .lock()
            .unwrap()
            .jobs
            .get(&id)
            .unwrap()
            .result
            .as_ref()
            .unwrap()
            .receipt_deadline
            .unwrap();
        assert!(
            receipt_deadline >= Instant::now() + Duration::from_secs(4),
            "the later one-second policy must not shorten the accepted five-second receipt window"
        );
        runtime.acknowledge_result(result).unwrap();
    }

    #[test]
    fn diagnostic_text_bounds_are_exact() {
        assert_eq!(safe_value(&"p".repeat(64), 64), "p".repeat(64));
        assert_eq!(safe_value(&"p".repeat(65), 64), "invalid");
        assert_eq!(
            AdapterFailure::new(&"f".repeat(96), &"s".repeat(96)).code,
            "f".repeat(96)
        );
        assert_eq!(
            AdapterFailure::new(&"f".repeat(97), "subject").code,
            "invalid"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn staged_input_expiry_releases_its_parameter_reservation() {
        let adapter = TestAdapter::new();
        let (runtime, _, _) = runtime(
            JobRuntimePolicy {
                staged_input_ttl: Duration::from_millis(20),
                ..JobRuntimePolicy::default()
            },
            adapter,
        );
        let bytes = b"staged".to_vec();
        let digest = Sha256::digest(&bytes).to_vec();
        runtime
            .reserve_staged_input("input-1", bytes.len() as u64, &digest)
            .unwrap();
        runtime
            .commit_staged_input(
                &TransferReference {
                    transfer_id: Some("input-1".into()),
                    encoded_bytes: bytes.len() as u64,
                    object_sha256: digest,
                },
                bytes,
            )
            .unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
        reap(&runtime);
        let state = runtime.state.lock().unwrap();
        assert!(state.staged_inputs.is_empty());
        assert_eq!(state.queued_parameter_bytes, 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn receiving_staged_input_owns_its_reservation_across_the_ready_ttl() {
        let adapter = TestAdapter::new();
        let (runtime, _, _) = runtime(
            JobRuntimePolicy {
                staged_input_ttl: Duration::from_millis(20),
                ..JobRuntimePolicy::default()
            },
            adapter,
        );
        let bytes = b"receiving".to_vec();
        let digest = Sha256::digest(&bytes).to_vec();
        runtime
            .reserve_staged_input("input-receiving", bytes.len() as u64, &digest)
            .unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
        reap(&runtime);
        {
            let state = runtime.state.lock().unwrap();
            assert!(state.staged_inputs.contains_key("input-receiving"));
            assert_eq!(state.staged_transfer_active, 1);
        }
        runtime.abandon_staged_input("input-receiving");
        let state = runtime.state.lock().unwrap();
        assert!(state.staged_inputs.is_empty());
        assert_eq!(state.staged_transfer_active, 0);
        assert_eq!(state.queued_parameter_bytes, 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn credential_unavailable_fails_only_its_remote_job() {
        let adapter = TestAdapter::new();
        let mut catalog = catalog();
        let remote = catalog
            .operations
            .iter_mut()
            .find(|operation| operation.operation_key == "lifecycle.open")
            .unwrap();
        remote.required_authority = vec![OperationAuthorityKindV1::RemoteRead];
        let shutdown = CancellationToken::new();
        let runtime = JobRuntime::new(
            &catalog,
            JobRuntimePolicy {
                open_concurrency: 1,
                ..JobRuntimePolicy::default()
            },
            adapter,
            CallContext {
                worker_epoch: Some("test-epoch".into()),
                connection_epoch: 1,
            },
            "test.worker".into(),
            shutdown.clone(),
            test_inbox(),
        )
        .unwrap();
        let mut remote_request = request(
            &catalog,
            1,
            "lifecycle.open",
            owner(OwnerKind::Open, "window-1", "open-1"),
            None,
            b"remote",
        );
        remote_request.source_authority = Some(remote_source("source-1", "revision-1"));
        let id = submit(&runtime, remote_request).unwrap();
        wait_for_state(&runtime, &id, JobState::AwaitingCredentials).await;
        let mut competitor = request(
            &catalog,
            2,
            "lifecycle.open",
            owner(OwnerKind::Open, "window-2", "open-2"),
            None,
            b"remote-2",
        );
        competitor.source_authority = Some(remote_source("source-2", "revision-2"));
        let competitor_id = submit(&runtime, competitor).unwrap();
        wait_for_state(&runtime, &competitor_id, JobState::Queued).await;
        let snapshot = snapshot(&runtime, &id);
        let readiness = snapshot.credential_request.unwrap();
        runtime
            .supply_credentials(SupplyCredentialsRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(id.clone()),
                }),
                readiness_nonce: readiness.readiness_nonce,
                source_reference: readiness.source_reference,
                connection_revision: readiness.connection_revision,
                credential_generation: None,
                availability: CredentialAvailability::Unavailable as i32,
                material: None,
                unavailable_code: Some("locked".into()),
            })
            .unwrap();
        wait_for_state(&runtime, &id, JobState::Failed).await;
        wait_for_state(&runtime, &competitor_id, JobState::AwaitingCredentials).await;
        assert!(!shutdown.is_cancelled());
    }

    #[test]
    fn credential_decoder_distinguishes_unknown_future_and_expired_generations() {
        let anonymous = |expires_unix_seconds| CredentialMaterial {
            kind: CredentialKind::Anonymous as i32,
            access_key_id: Vec::new(),
            secret_access_key: Vec::new(),
            session_token: Vec::new(),
            expires_unix_seconds,
        };
        assert!(decode_credential("generation-unknown", anonymous(None), 10).is_ok());
        assert!(decode_credential("generation-future", anonymous(Some(11)), 10).is_ok());
        assert_eq!(
            decode_credential("generation-expired", anonymous(Some(10)), 10)
                .err()
                .unwrap()
                .code(),
            tonic::Code::FailedPrecondition
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn credential_generation_identity_cannot_be_reused_by_a_peer_job() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(
            JobRuntimePolicy {
                open_concurrency: 2,
                ..JobRuntimePolicy::default()
            },
            adapter,
        );
        let submit_remote = |sequence: u64, revision: &str| {
            let mut request = request(
                &catalog,
                sequence,
                "lifecycle.open",
                owner(
                    OwnerKind::Open,
                    &format!("window-{sequence}"),
                    &format!("open-{sequence}"),
                ),
                None,
                b"remote",
            );
            request.source_authority = Some(remote_source(&format!("source-{sequence}"), revision));
            submit(&runtime, request).unwrap()
        };
        let first_id = submit_remote(1, "revision-1");
        let second_id = submit_remote(2, "revision-2");
        wait_for_state(&runtime, &first_id, JobState::AwaitingCredentials).await;
        wait_for_state(&runtime, &second_id, JobState::AwaitingCredentials).await;
        let readiness = |job_id: &str| snapshot(&runtime, job_id).credential_request.unwrap();
        let supply = |job_id: &str, readiness: CredentialRequest, generation: &str| {
            runtime.supply_credentials(SupplyCredentialsRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(job_id.into()),
                }),
                readiness_nonce: readiness.readiness_nonce,
                source_reference: readiness.source_reference,
                connection_revision: readiness.connection_revision,
                credential_generation: Some(generation.into()),
                availability: CredentialAvailability::Available as i32,
                material: Some(CredentialMaterial {
                    kind: CredentialKind::Anonymous as i32,
                    access_key_id: Vec::new(),
                    secret_access_key: Vec::new(),
                    session_token: Vec::new(),
                    expires_unix_seconds: None,
                }),
                unavailable_code: None,
            })
        };
        supply(&first_id, readiness(&first_id), "generation-shared").unwrap();
        wait_for_state(&runtime, &first_id, JobState::Succeeded).await;
        assert_eq!(
            supply(&second_id, readiness(&second_id), "generation-shared")
                .unwrap_err()
                .code(),
            tonic::Code::AlreadyExists
        );
        supply(&second_id, readiness(&second_id), "generation-distinct").unwrap();
        wait_for_state(&runtime, &second_id, JobState::Succeeded).await;
    }

    #[test]
    #[ignore = "local release actual JobExecutionContext Off gate and fixed report cost"]
    fn observability_execution_off_microbaseline() {
        use prisena_format_plugin_contract::performance_baseline::*;
        use prisena_format_plugin_contract::performance_micro_series as bench;
        let (_host, socket) = prisena_worker_diagnostics::pair().unwrap();
        let worker = prisena_worker_diagnostics::Endpoint::worker(socket, 0).unwrap();
        let context = JobExecutionContext {
            cancellation: CancellationToken::new().into(),
            progress: Arc::new(|_| {}),
            source: None,
            credential_expiry: None,
            unix_clock: Arc::new(|| 0),
            publication: None,
            timing: Arc::new(WorkerStageTiming::default()),
            diagnostics: Some(worker.sampler()),
            diagnostic_job: 1,
            diagnostic_generation: 0,
            run_evidence: None,
            capture: None,
            open_result_receiver: None,
            live_read_result_receiver: None,
            hdfs_execution: None,
            _native_control: None,
        };
        let before = worker.counters();
        let stage = prisena_format_plugin_contract::worker_diagnostics::Stage::OpenRead;
        let series = vec![
            bench!(
                PerformanceBaselineProducerV1::Worker,
                PerformanceBaselineMetricV1::WorkerExecutionGate,
                PerformanceBaselineModeV1::Off,
                100_000,
                || context.diagnostics_enabled(),
                || false
            ),
            bench!(
                PerformanceBaselineProducerV1::Worker,
                PerformanceBaselineMetricV1::WorkerExecutionSummary,
                PerformanceBaselineModeV1::Off,
                100_000,
                || context.diagnostic_summary(stage, 0, 0, false),
                || ()
            ),
            bench!(
                PerformanceBaselineProducerV1::WorkerTiming,
                PerformanceBaselineMetricV1::WorkerReportTimingDuplicate,
                PerformanceBaselineModeV1::Off,
                100_000,
                || context.report_timing(WorkerTimingStage::OpenRead, Duration::ZERO),
                || ()
            ),
        ];
        assert_eq!(worker.counters().clocks, before.clocks);
        assert_eq!(worker.counters().received, before.received);
        println!(
            "prisena-performance-baseline {}",
            baseline_line(series).unwrap()
        );
    }

    #[test]
    fn borrowed_execution_identity_distinguishes_clones_from_foreign_jobs() {
        let context = JobExecutionContext {
            cancellation: CancellationToken::new().into(),
            progress: Arc::new(|_| {}),
            source: None,
            credential_expiry: None,
            unix_clock: Arc::new(|| 0),
            publication: None,
            timing: Arc::new(WorkerStageTiming::default()),
            diagnostics: None,
            diagnostic_job: 0,
            diagnostic_generation: 0,
            run_evidence: None,
            capture: None,
            open_result_receiver: None,
            live_read_result_receiver: None,
            hdfs_execution: None,
            _native_control: None,
        };
        let alias = context.clone();
        assert!(context.is_same_execution(&alias));
        let mut foreign = context.clone();
        foreign.timing = Arc::new(WorkerStageTiming::default());
        assert!(!context.is_same_execution(&foreign));
        assert!(!foreign.is_same_execution(&alias));
    }

    #[test]
    fn fake_clock_separates_attempt_expiry_from_late_completion_fences() {
        let source = AdapterSourceAuthority::decode(
            remote_source("source-clock", "revision-clock"),
            &DescriptorInbox::default(),
        )
        .unwrap();
        let clock = Arc::new(AtomicU64::new(9));
        let observed_clock = Arc::clone(&clock);
        let context = JobExecutionContext {
            cancellation: CancellationToken::new().into(),
            progress: Arc::new(|_| {}),
            source: Some(source.clone()),
            credential_expiry: Some(10),
            unix_clock: Arc::new(move || observed_clock.load(Ordering::Acquire)),
            publication: None,
            timing: Arc::new(WorkerStageTiming::default()),
            diagnostics: None,
            diagnostic_job: 0,
            diagnostic_generation: 0,
            run_evidence: None,
            capture: None,
            open_result_receiver: None,
            live_read_result_receiver: None,
            hdfs_execution: None,
            _native_control: None,
        };

        assert!(context.authorize_read_attempt().is_ok());
        clock.store(10, Ordering::Release);
        assert_eq!(
            context.authorize_read_attempt().unwrap_err(),
            AdapterFailure::new("credentialExpired", "credential")
        );
        assert!(context.admit_read_completion().is_ok());

        source.install_revocation();
        assert_eq!(
            context.admit_read_completion().unwrap_err(),
            AdapterFailure::new("connectionRevisionRevoked", "source")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn revision_revocation_fences_matching_jobs_and_preserves_local_peers() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) = runtime(
            JobRuntimePolicy {
                open_concurrency: 2,
                ..JobRuntimePolicy::default()
            },
            Arc::clone(&adapter),
        );
        let mut remote_request = request(
            &catalog,
            1,
            "lifecycle.open",
            owner(OwnerKind::Open, "window-1", "open-remote"),
            None,
            b"remote",
        );
        remote_request.source_authority = Some(remote_source("source-revoke", "revision-revoke"));
        let remote_id = submit(&runtime, remote_request).unwrap();
        wait_for_state(&runtime, &remote_id, JobState::AwaitingCredentials).await;

        let acknowledgement = runtime
            .revoke_connection_revision(RevokeConnectionRevisionRequest {
                context: None,
                connection_revision: Some("revision-revoke".into()),
                revocation_nonce: Some("revoke-1".into()),
            })
            .unwrap();
        assert_eq!(
            AckDisposition::try_from(acknowledgement.disposition).unwrap(),
            AckDisposition::Installed
        );
        assert_eq!(
            adapter.revoked_revisions.lock().unwrap().as_slice(),
            ["revision-revoke"]
        );
        wait_for_state(&runtime, &remote_id, JobState::Failed).await;
        let remote_snapshot = snapshot(&runtime, &remote_id);
        assert_eq!(
            remote_snapshot.failure.unwrap().code.as_deref(),
            Some("connectionRevisionRevoked")
        );

        let mut fenced = request(
            &catalog,
            2,
            "lifecycle.open",
            owner(OwnerKind::Open, "window-2", "open-fenced"),
            None,
            b"fenced",
        );
        fenced.source_authority = Some(remote_source("source-fenced", "revision-revoke"));
        assert_eq!(
            submit(&runtime, fenced).unwrap_err().code(),
            tonic::Code::PermissionDenied
        );

        let local = submit(
            &runtime,
            request(
                &catalog,
                3,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-3", "open-local"),
                None,
                b"local",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &local, JobState::Succeeded).await;
        assert!(!shutdown.is_cancelled());
    }

    #[test]
    fn revision_fence_capacity_exhaustion_fails_the_worker_epoch() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, _) = runtime(JobRuntimePolicy::default(), adapter);
        {
            let mut state = runtime.state.lock().unwrap();
            state.revoked_connection_revisions = (0..MAX_REVOKED_CONNECTION_REVISIONS)
                .map(|index| format!("revision-{index}"))
                .collect();
        }
        assert_eq!(
            runtime
                .revoke_connection_revision(RevokeConnectionRevisionRequest {
                    context: None,
                    connection_revision: Some("revision-overflow".into()),
                    revocation_nonce: Some("revoke-overflow".into()),
                })
                .unwrap_err()
                .code(),
            tonic::Code::ResourceExhausted
        );
        assert!(shutdown.is_cancelled());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn result_capacity_is_reserved_before_a_job_enters_the_queue() {
        let adapter = TestAdapter::new();
        let policy = JobRuntimePolicy {
            result_payload_bytes: 2 * 1024 * 1024,
            unclaimed_result_bytes: 2 * 1024 * 1024,
            unclaimed_results: 1,
            ..JobRuntimePolicy::default()
        };
        let (runtime, _, catalog) = runtime(policy, Arc::clone(&adapter));
        let first = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"block",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &first, JobState::Running).await;
        assert_eq!(
            submit(
                &runtime,
                request(
                    &catalog,
                    2,
                    "lifecycle.open",
                    owner(OwnerKind::Open, "window-2", "open-2"),
                    None,
                    b"echo",
                )
            )
            .unwrap_err()
            .code(),
            tonic::Code::ResourceExhausted
        );
        adapter.release();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn acknowledged_pool_reduction_preserves_an_old_result_reservation() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let defaults = WorkerJobSettingsV1::default();
        let applied = runtime
            .apply_policy(ApplyAdmissionPolicyRequest {
                context: None,
                policy_revision: Some(worker_policy_revision_v1(1)),
                values: prisena_format_plugin_contract::encode_worker_job_settings_v1(&defaults),
            })
            .unwrap();
        assert_eq!(
            AckDisposition::try_from(applied.acknowledgement.unwrap().disposition).unwrap(),
            AckDisposition::Accepted
        );

        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"block",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Running).await;

        let reduced = WorkerJobSettingsV1 {
            result_payload_mib: 1,
            unclaimed_result_mib: 1,
            ..defaults
        };
        let applied = runtime
            .apply_policy(ApplyAdmissionPolicyRequest {
                context: None,
                policy_revision: Some(worker_policy_revision_v1(2)),
                values: prisena_format_plugin_contract::encode_worker_job_settings_v1(&reduced),
            })
            .unwrap();
        let report = applied.resources.unwrap();
        let pool = report
            .usage
            .iter()
            .find(|usage| usage.resource.as_deref() == Some("result-reserved-bytes"))
            .unwrap();
        assert!(pool.in_use > pool.limit.unwrap());

        adapter.release();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        assert!(!shutdown.is_cancelled());
        assert_eq!(
            runtime
                .apply_policy(ApplyAdmissionPolicyRequest {
                    context: None,
                    policy_revision: Some(worker_policy_revision_v1(1)),
                    values: prisena_format_plugin_contract::encode_worker_job_settings_v1(
                        &defaults,
                    ),
                })
                .unwrap_err()
                .code(),
            tonic::Code::FailedPrecondition
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn running_job_and_retained_result_keep_their_accepted_policy_snapshot() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let accepted_policy = WorkerJobPolicyV1 {
            unclaimed_result_seconds: 10,
            ..WorkerJobSettingsV1::default().job_policy(WorkerOpenReadPolicyV1::default())
        };
        let id = submit(
            &runtime,
            with_job_policy(
                request(
                    &catalog,
                    1,
                    "lifecycle.open",
                    owner(OwnerKind::Open, "window-1", "open-1"),
                    None,
                    b"block",
                ),
                accepted_policy,
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Running).await;
        let accepted_admission_revision = snapshot(&runtime, &id).admission_policy_revision;

        let current = WorkerJobSettingsV1 {
            unclaimed_result_seconds: 5,
            control_timeout_seconds: 1,
            transfer_timeout_seconds: 1,
            ..WorkerJobSettingsV1::default()
        };
        runtime
            .apply_policy(ApplyAdmissionPolicyRequest {
                context: None,
                policy_revision: Some(worker_policy_revision_v1(1)),
                values: prisena_format_plugin_contract::encode_worker_job_settings_v1(&current),
            })
            .unwrap();
        let running = snapshot(&runtime, &id);
        adapter.release();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let completed = snapshot(&runtime, &id);
        assert_eq!(
            running.admission_policy_revision,
            accepted_admission_revision
        );
        assert_eq!(
            completed.admission_policy_revision,
            accepted_admission_revision
        );
        let state = runtime.state.lock().unwrap();
        let job = state.jobs.get(&id).unwrap();
        assert_eq!(job.policy.values, accepted_policy);
        assert!(job.result.as_ref().unwrap().expires_at >= Instant::now() + Duration::from_secs(9));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancel_drain_timeout_fails_the_worker_epoch() {
        let adapter = TestAdapter::new();
        adapter.ignore_cancel.store(true, Ordering::Release);
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let id = submit(
            &runtime,
            with_job_policy(
                request(
                    &catalog,
                    1,
                    "lifecycle.open",
                    owner(OwnerKind::Open, "window-1", "open-1"),
                    None,
                    b"ignore-cancel",
                ),
                WorkerJobPolicyV1 {
                    cancel_drain_seconds: 1,
                    ..WorkerJobSettingsV1::default().job_policy(WorkerOpenReadPolicyV1::default())
                },
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Running).await;
        wait_for_adapter_entry(&adapter).await;
        runtime
            .cancel(CancelJobRequest {
                context: None,
                job: Some(JobReference { job_id: Some(id) }),
                cancellation_nonce: Some("cancel-1".into()),
            })
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), shutdown.cancelled())
            .await
            .unwrap();
        adapter.release();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn ordinary_session_release_waits_for_cleanup_without_inheriting_cancel_kill_scope() {
        let adapter = TestAdapter::new();
        let policy = JobRuntimePolicy {
            cancel_drain: Duration::from_millis(10),
            ..JobRuntimePolicy::default()
        };
        let (runtime, shutdown, catalog) = runtime(policy, Arc::clone(&adapter));
        let session_id = open_session(&runtime, &catalog, 1, "window-1").await;
        let query_id = submit(
            &runtime,
            request(
                &catalog,
                2,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-1", &session_id),
                Some(&session_id),
                b"slow-cancel",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &query_id, JobState::Running).await;
        runtime
            .release_session(
                owner(OwnerKind::Session, "window-1", &session_id),
                SessionReference {
                    session_id: Some(session_id),
                },
            )
            .unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!shutdown.is_cancelled());
        wait_for_state(&runtime, &query_id, JobState::Canceled).await;
        assert!(!shutdown.is_cancelled());
        {
            let state = runtime.state.lock().unwrap();
            assert_eq!(state.terminal_reservations, 0);
            let report = runtime.resource_report_locked(&state, "policy-1".into());
            assert_eq!(
                report
                    .usage
                    .iter()
                    .find(|usage| usage.resource.as_deref() == Some("terminal-reservations"))
                    .unwrap()
                    .in_use,
                0
            );
        }
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if adapter.released_sessions.lock().unwrap().len() == 1 {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutdown_stops_projection_admission_and_waits_for_an_admitted_projection() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(
            JobRuntimePolicy {
                cancel_drain: Duration::from_secs(1),
                retained_projection_concurrency: 1,
                ..JobRuntimePolicy::default()
            },
            Arc::clone(&adapter),
        );
        let session_id = open_session(&runtime, &catalog, 1, "window-1").await;
        let source = runtime
            .state
            .lock()
            .unwrap()
            .session_owners
            .get(&session_id)
            .unwrap()
            .source
            .clone();
        let projection_runtime = Arc::clone(&runtime);
        let projection_session = session_id.clone();
        let projection = std::thread::spawn(move || {
            projection_runtime.project_retained(ProjectRetainedRequest {
                context: None,
                session: Some(SessionReference {
                    session_id: Some(projection_session),
                }),
                operation_key: Some("lifecycle.project".into()),
                inline_private_json: b"block-projection".to_vec(),
                staged_input: None,
                transfer_id: Some("projection-test".into()),
            })
        });
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if runtime.state.lock().unwrap().retained_projection_active == 1 {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            runtime
                .project_retained(ProjectRetainedRequest {
                    context: None,
                    session: Some(SessionReference {
                        session_id: Some(session_id.clone()),
                    }),
                    operation_key: Some("lifecycle.project".into()),
                    inline_private_json: br#"{}"#.to_vec(),
                    staged_input: None,
                    transfer_id: Some("projection-saturated".into()),
                })
                .unwrap_err()
                .code(),
            tonic::Code::ResourceExhausted
        );
        let shutdown_runtime = Arc::clone(&runtime);
        let shutdown = tokio::spawn(async move { shutdown_runtime.shutdown().await });
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if runtime.state.lock().unwrap().shutting_down {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            source.authorize_live().unwrap_err(),
            AdapterSourceAccessError::Released
        );
        assert_eq!(
            runtime
                .project_retained(ProjectRetainedRequest {
                    context: None,
                    session: Some(SessionReference {
                        session_id: Some(session_id),
                    }),
                    operation_key: Some("lifecycle.project".into()),
                    inline_private_json: br#"{}"#.to_vec(),
                    staged_input: None,
                    transfer_id: Some("projection-late".into()),
                })
                .unwrap_err()
                .code(),
            tonic::Code::Unavailable
        );
        assert!(!shutdown.is_finished());
        adapter.release();
        projection.join().unwrap().unwrap();
        assert!(shutdown.await.unwrap());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutdown_waits_for_admitted_owner_cleanup() {
        let adapter = TestAdapter::new();
        adapter.cleanup_delay_millis.store(200, Ordering::Release);
        let (runtime, _, catalog) = runtime(
            JobRuntimePolicy {
                cancel_drain: Duration::from_secs(1),
                ..JobRuntimePolicy::default()
            },
            Arc::clone(&adapter),
        );
        let session_id = open_session(&runtime, &catalog, 1, "window-1").await;
        runtime
            .release_session(
                owner(OwnerKind::Session, "window-1", &session_id),
                SessionReference {
                    session_id: Some(session_id),
                },
            )
            .unwrap();
        let started = Instant::now();
        assert!(runtime.shutdown().await);
        assert!(started.elapsed() >= Duration::from_millis(150));
        assert_eq!(adapter.released_sessions.lock().unwrap().len(), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn optional_execution_timeout_cancels_drains_and_fails_only_the_job() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let session_id = open_session(&runtime, &catalog, 1, "window-1").await;
        let id = submit(
            &runtime,
            with_job_policy(
                request(
                    &catalog,
                    2,
                    "lifecycle.query",
                    owner(OwnerKind::Session, "window-1", &session_id),
                    Some(&session_id),
                    b"block",
                ),
                WorkerJobPolicyV1 {
                    query_execution_seconds: Some(1),
                    cancel_drain_seconds: 1,
                    ..WorkerJobSettingsV1::default().job_policy(WorkerOpenReadPolicyV1::default())
                },
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Failed).await;
        let snapshot = snapshot(&runtime, &id);
        assert_eq!(
            snapshot.failure.and_then(|failure| failure.code).as_deref(),
            Some("executionTimeout")
        );
        assert!(!shutdown.is_cancelled());
    }

    #[test]
    fn static_credential_bounds_are_checked_before_adapter_dispatch() {
        let credential = decode_credential(
            "generation-1",
            CredentialMaterial {
                kind: CredentialKind::AwsStatic as i32,
                access_key_id: vec![b'a'; MAX_CREDENTIAL_ACCESS_KEY_BYTES + 1],
                secret_access_key: vec![b's'; 1],
                session_token: Vec::new(),
                expires_unix_seconds: None,
            },
            unix_seconds(),
        );
        assert_eq!(
            credential.err().unwrap().code(),
            tonic::Code::InvalidArgument
        );
    }

    /// Holds the first successful result's preparation on the blocking pool
    /// until released (or dropped); later preparations pass.
    struct PreparationHold {
        entered: Arc<AtomicBool>,
        release: Arc<AtomicBool>,
    }

    impl PreparationHold {
        fn install(runtime: &JobRuntime) -> Self {
            let entered = Arc::new(AtomicBool::new(false));
            let release = Arc::new(AtomicBool::new(false));
            let first = AtomicBool::new(true);
            let (seen, open) = (Arc::clone(&entered), Arc::clone(&release));
            *runtime.preparation_hook.lock().unwrap() = Some(Arc::new(move || {
                if !first.swap(false, Ordering::AcqRel) {
                    return;
                }
                seen.store(true, Ordering::Release);
                while !open.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }));
            Self { entered, release }
        }

        async fn entered(&self) {
            tokio::time::timeout(Duration::from_secs(2), async {
                while !self.entered.load(Ordering::Acquire) {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await
            .expect("a result reached its preparation");
        }

        fn release(&self) {
            self.release.store(true, Ordering::Release);
        }
    }

    impl Drop for PreparationHold {
        fn drop(&mut self) {
            self.release();
        }
    }

    async fn wait_for_released_session(adapter: &TestAdapter, session_id: &str) {
        tokio::time::timeout(Duration::from_secs(2), async {
            while !adapter
                .released_sessions
                .lock()
                .unwrap()
                .iter()
                .any(|released| released == session_id)
            {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .expect("the adapter released the Session");
    }

    fn diagnostic_pair(
        runtime: &JobRuntime,
    ) -> (
        Arc<prisena_worker_diagnostics::Endpoint>,
        Arc<prisena_worker_diagnostics::Endpoint>,
    ) {
        let (a, b) = prisena_worker_diagnostics::pair().unwrap();
        let host = prisena_worker_diagnostics::Endpoint::host(a).unwrap();
        let worker = prisena_worker_diagnostics::Endpoint::worker(b, 1).unwrap();
        runtime.set_diagnostic_sampler(worker.sampler());
        assert!(host.set_generation(1));
        (host, worker)
    }
    async fn diagnostic_end(
        host: &prisena_worker_diagnostics::Endpoint,
        id: &str,
    ) -> prisena_worker_diagnostics::Record {
        let job = id.strip_prefix("job-").unwrap().parse::<u64>().unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if let Some(record) = host.drain().into_iter().flat_map(|p| p.records).find(|r| {
                    r.job == job
                        && r.stage == prisena_worker_diagnostics::Stage::Finalize
                        && r.edge == prisena_worker_diagnostics::Edge::End
                }) {
                    return record;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .unwrap()
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn finalization_scope_includes_terminal_state_lock_wait_and_finishes_after_commit() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let (host, _worker) = diagnostic_pair(&runtime);
        let hold = PreparationHold::install(&runtime);
        let (sender, receiver) = std::sync::mpsc::channel();
        *runtime.finalization_hook.lock().unwrap() = Some(Arc::new(move || {
            sender.send(()).unwrap();
        }));
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"open",
            ),
        )
        .unwrap();
        hold.entered().await;
        let state = runtime.state.lock().unwrap();
        hold.release();
        receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        let numeric = id.strip_prefix("job-").unwrap().parse::<u64>().unwrap();
        assert!(
            !host
                .drain()
                .into_iter()
                .flat_map(|p| p.records)
                .any(|r| r.job == numeric
                    && r.stage == prisena_worker_diagnostics::Stage::Finalize
                    && r.edge == prisena_worker_diagnostics::Edge::End)
        );
        let release_tick = prisena_worker_diagnostics::monotonic_ns();
        drop(state);
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let end = diagnostic_end(&host, &id).await;
        assert!(
            end.tick >= release_tick,
            "Finalize ends after state lock wait and terminal commit"
        );
        assert_eq!(end.flags, 0);
        assert!(!shutdown.is_cancelled());
    }
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn finalization_without_a_terminal_commit_does_not_invent_a_failed_outcome() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let (host, _worker) = diagnostic_pair(&runtime);
        let hold = PreparationHold::install(&runtime);
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"open",
            ),
        )
        .unwrap();
        hold.entered().await;
        // Inject an existing business accounting fault before completion. The
        // terminal helper refuses commit; diagnostics must describe only that
        // incomplete boundary, without inventing Failed/Canceled.
        runtime.state.lock().unwrap().active.open = 0;
        hold.release();
        let end = diagnostic_end(&host, &id).await;
        assert_eq!(end.flags, 1);
        assert!(shutdown.is_cancelled());
        assert_eq!(
            runtime.state.lock().unwrap().jobs[&id].state,
            JobState::Running
        );
    }

    /// A result is prepared before finalization takes the state lock: while
    /// its preparation is held the lock is free and the Job still runs. The
    /// digest it reports is of the very bytes it keeps, and the Worker's
    /// reported finalization still covers the preparation.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_result_is_prepared_off_the_state_lock() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let hold = PreparationHold::install(&runtime);
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"prepared-open",
            ),
        )
        .unwrap();
        hold.entered().await;
        assert!(
            runtime.state.try_lock().is_ok(),
            "a result's preparation does not hold the state lock"
        );
        let reading = snapshot(&runtime, &id);
        assert_eq!(JobState::try_from(reading.state), Ok(JobState::Running));
        assert!(reading.result.is_none());
        tokio::time::sleep(Duration::from_millis(20)).await;
        hold.release();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;

        let reading = snapshot(&runtime, &id);
        let reference = reading.result.clone().unwrap();
        let kept = runtime.state.lock().unwrap().jobs[&id]
            .result
            .as_ref()
            .and_then(|result| result.bytes.clone())
            .unwrap();
        assert_eq!(kept.as_slice(), b"prepared-open");
        assert_eq!(reference.encoded_bytes, kept.len() as u64);
        assert_eq!(
            reference.object_sha256,
            Sha256::digest(kept.as_slice()).to_vec()
        );
        let finalization = reading
            .worker_timing
            .and_then(|timing| timing.finalization_micros)
            .unwrap();
        assert!(
            finalization >= 20_000,
            "finalization ({finalization} µs) includes the held preparation"
        );
        assert!(!shutdown.is_cancelled());
    }

    /// A Query result carries the JSON its own Run envelope serializes to,
    /// prepared with its digest before finalization.
    #[tokio::test]
    async fn a_query_result_carries_the_json_of_its_own_envelope() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let session = open_session(&runtime, &catalog, 1, "window-1").await;
        let id = submit(
            &runtime,
            request(
                &catalog,
                2,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-1", &session),
                Some(&session),
                b"query",
            ),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let reference = snapshot(&runtime, &id).result.unwrap();
        let json = reference.query_run_envelope_json.unwrap();
        let envelope = serde_json::from_slice::<QueryRunEnvelopeV1>(&json).unwrap();
        assert_eq!(serde_json::to_vec(&envelope).unwrap(), json);
        assert_eq!(envelope.run_id, id);
        assert_eq!(
            envelope
                .result_coverage
                .as_ref()
                .map(|coverage| coverage.result_payload_bytes),
            Some(5)
        );
        assert_eq!(reference.object_sha256, Sha256::digest(b"query").to_vec());
        // Every Query states its segment: here its plan phases alone.
        assert_eq!(envelope.capture, QueryCaptureOutcomeV1::NotCollected);
        assert_eq!(
            reference
                .evidence_segment
                .as_ref()
                .map(|segment| (segment.encoded_bytes, segment.chunks)),
            Some((
                envelope.evidence_segment.bytes,
                envelope.evidence_segment.chunks
            ))
        );
    }

    /// One lifecycle Query of `payload` on `session`, owned in `window-1`.
    fn query_request(
        catalog: &OperationCatalogV1,
        sequence: u64,
        session: &str,
        payload: &[u8],
    ) -> SubmitJobRequest {
        request(
            catalog,
            sequence,
            "lifecycle.query",
            owner(OwnerKind::Session, "window-1", session),
            Some(session),
            payload,
        )
    }

    /// One whole transfer of `object`, finished as a completed stream
    /// finishes it.
    fn transfer(
        runtime: &JobRuntime,
        reference: &ResultReference,
        object: ResultObject,
    ) -> Result<SharedResultBytes, Status> {
        let bytes = runtime.result_object(reference, object)?;
        runtime.finish_result_transfer(
            reference
                .job
                .as_ref()
                .and_then(|job| job.job_id.as_deref())
                .unwrap(),
            reference.result_id.as_deref().unwrap(),
            object,
            true,
        );
        Ok(bytes)
    }

    /// Why a transfer of `object` is refused.
    fn refusal(
        runtime: &JobRuntime,
        reference: &ResultReference,
        object: ResultObject,
    ) -> (tonic::Code, String) {
        let status = runtime.result_object(reference, object).unwrap_err();
        (status.code(), status.message().to_owned())
    }

    /// The staged evidence the Worker reports: in use and its limit.
    fn staged_evidence_usage(runtime: &JobRuntime) -> (u64, Option<u64>) {
        let state = runtime.lock().unwrap();
        let report = runtime.resource_report_locked(&state, "policy-1".into());
        report
            .usage
            .iter()
            .find(|usage| usage.resource.as_deref() == Some("staged-evidence-bytes"))
            .map(|usage| (usage.in_use, usage.limit))
            .unwrap()
    }

    fn settle(
        runtime: &JobRuntime,
        reference: &ResultReference,
        acknowledge: bool,
    ) -> AckDisposition {
        let acknowledgement = if acknowledge {
            runtime.acknowledge_result(reference.clone())
        } else {
            runtime.discard_result(reference.clone())
        };
        AckDisposition::try_from(acknowledgement.unwrap().disposition).unwrap()
    }

    /// The Results object, then every evidence chunk, joined.
    fn fetch_evidence(runtime: &JobRuntime, reference: &ResultReference) -> (Vec<u8>, Vec<u8>) {
        let results = transfer(runtime, reference, ResultObject::Results).unwrap();
        let chunks = reference.evidence_segment.as_ref().unwrap().chunks;
        let segment = (0..chunks)
            .flat_map(|ordinal| {
                transfer(runtime, reference, ResultObject::EvidenceChunk(ordinal))
                    .unwrap()
                    .as_slice()
                    .to_vec()
            })
            .collect();
        (results.as_slice().to_vec(), segment)
    }

    /// A successful Query's result is its Results object and its evidence
    /// segment (ADR-0181): the snapshot names the segment, each chunk is
    /// served once and in order after a completed transfer of the Results
    /// object, the Results object stays repeatable, and one acknowledgement
    /// releases both parts and their staged evidence bytes.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_query_result_serves_each_evidence_chunk_once_in_order_and_one_receipt_settles_both()
    {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let session = open_session(&runtime, &catalog, 1, "window-1").await;
        let id = submit(&runtime, query_request(&catalog, 2, &session, b"evidence")).unwrap();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let reading = snapshot(&runtime, &id);
        let reference = reading.result.clone().unwrap();
        let expected = test_segment_bytes();
        assert_eq!(
            reference.evidence_segment,
            Some(EvidenceSegmentReference {
                encoded_bytes: expected.len() as u64,
                chunks: 3,
                segment_sha256: Sha256::digest(&expected).to_vec(),
            })
        );
        assert_eq!(
            reading
                .worker_timing
                .and_then(|timing| timing.private_result_bytes),
            Some(b"evidence".len() as u64)
        );
        assert_eq!(
            staged_evidence_usage(&runtime),
            (
                expected.len() as u64,
                Some(DEFAULT_STAGED_EVIDENCE_LIMIT_BYTES)
            )
        );

        let precondition = |message: &str| (tonic::Code::FailedPrecondition, message.to_owned());
        assert_eq!(
            refusal(&runtime, &reference, ResultObject::EvidenceChunk(0)),
            precondition("the Results object is fetched first")
        );
        // A Results transfer that did not complete does not open the chunks.
        runtime
            .result_object(&reference, ResultObject::Results)
            .unwrap();
        runtime.finish_result_transfer(
            &id,
            reference.result_id.as_deref().unwrap(),
            ResultObject::Results,
            false,
        );
        assert_eq!(
            refusal(&runtime, &reference, ResultObject::EvidenceChunk(0)),
            precondition("the Results object is fetched first")
        );
        assert_eq!(
            transfer(&runtime, &reference, ResultObject::Results)
                .unwrap()
                .as_slice(),
            b"evidence"
        );
        assert_eq!(
            refusal(&runtime, &reference, ResultObject::EvidenceChunk(1)),
            precondition("evidence chunks are fetched in order")
        );
        let mut joined = Vec::new();
        for ordinal in 0..3 {
            let chunk =
                transfer(&runtime, &reference, ResultObject::EvidenceChunk(ordinal)).unwrap();
            assert_eq!(
                chunk.len() as u64,
                if ordinal < 2 {
                    MIB
                } else {
                    expected.len() as u64 - 2 * MIB
                }
            );
            joined.extend_from_slice(&chunk);
            assert_eq!(
                refusal(&runtime, &reference, ResultObject::EvidenceChunk(ordinal)),
                precondition("evidence chunk was already fetched")
            );
        }
        assert_eq!(joined, expected);
        assert_eq!(
            refusal(&runtime, &reference, ResultObject::EvidenceChunk(3)),
            precondition("evidence chunk is out of range")
        );
        // The Results object stays repeatable.
        assert_eq!(
            transfer(&runtime, &reference, ResultObject::Results)
                .unwrap()
                .as_slice(),
            b"evidence"
        );
        // A reference that names another segment is another result.
        let mut forged = reference.clone();
        forged.evidence_segment.as_mut().unwrap().segment_sha256[0] ^= 1;
        assert_eq!(
            refusal(&runtime, &forged, ResultObject::Results),
            precondition("result identity mismatch")
        );

        assert_eq!(settle(&runtime, &reference, true), AckDisposition::Claimed);
        assert_eq!(staged_evidence_usage(&runtime).0, 0);
        for object in [ResultObject::Results, ResultObject::EvidenceChunk(0)] {
            assert_eq!(
                refusal(&runtime, &reference, object),
                precondition("result is not available")
            );
        }
        // A repeated receipt still matches the released segment.
        assert_eq!(
            settle(&runtime, &reference, true),
            AckDisposition::AlreadyApplied
        );
        assert!(adapter.evidence_events().is_empty());
        assert!(!shutdown.is_cancelled());
    }

    /// Staged evidence goes at every release point: a discard without any
    /// fetch, an acknowledgement once the chunk transfer in flight ends,
    /// unclaimed expiry, and the release of the Session that owns the Job.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn discard_receipt_expiry_and_release_drop_staged_evidence() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let session = open_session(&runtime, &catalog, 1, "window-1").await;
        let staged = test_segment_bytes().len() as u64;
        let finished = |sequence: u64| {
            let runtime = Arc::clone(&runtime);
            let request = query_request(&catalog, sequence, &session, b"evidence");
            async move {
                let id = submit(&runtime, request).unwrap();
                wait_for_state(&runtime, &id, JobState::Succeeded).await;
                assert_eq!(staged_evidence_usage(&runtime).0, staged);
                (id.clone(), snapshot(&runtime, &id).result.unwrap())
            }
        };

        let (_, discarded) = finished(2).await;
        assert_eq!(
            settle(&runtime, &discarded, false),
            AckDisposition::Discarded
        );
        assert_eq!(staged_evidence_usage(&runtime).0, 0);

        let (claimed_id, claimed) = finished(3).await;
        transfer(&runtime, &claimed, ResultObject::Results).unwrap();
        let in_flight = runtime
            .result_object(&claimed, ResultObject::EvidenceChunk(0))
            .unwrap();
        assert_eq!(settle(&runtime, &claimed, true), AckDisposition::Claimed);
        // The chunk in flight keeps the evidence until its transfer ends.
        assert_eq!(staged_evidence_usage(&runtime).0, staged);
        runtime.finish_result_transfer(
            &claimed_id,
            claimed.result_id.as_deref().unwrap(),
            ResultObject::EvidenceChunk(0),
            true,
        );
        assert_eq!(staged_evidence_usage(&runtime).0, 0);
        assert_eq!(in_flight.len() as u64, MIB);

        let (expired_id, expired) = finished(4).await;
        runtime
            .state
            .lock()
            .unwrap()
            .jobs
            .get_mut(&expired_id)
            .unwrap()
            .result
            .as_mut()
            .unwrap()
            .expires_at = Instant::now() + Duration::from_millis(25);
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert_eq!(
            refusal(&runtime, &expired, ResultObject::EvidenceChunk(0)),
            (
                tonic::Code::FailedPrecondition,
                "result is not available".to_owned()
            )
        );
        assert_eq!(
            ResultDisposition::try_from(snapshot(&runtime, &expired_id).result_disposition)
                .unwrap(),
            ResultDisposition::Expired
        );
        assert_eq!(staged_evidence_usage(&runtime).0, 0);

        let (released_id, _) = finished(5).await;
        runtime
            .release_session(
                owner(OwnerKind::Session, "window-1", &session),
                SessionReference {
                    session_id: Some(session.clone()),
                },
            )
            .unwrap();
        assert_eq!(staged_evidence_usage(&runtime).0, 0);
        assert_eq!(
            ResultDisposition::try_from(snapshot(&runtime, &released_id).result_disposition)
                .unwrap(),
            ResultDisposition::Discarded
        );
        assert!(!shutdown.is_cancelled());
    }

    /// A Query that fails or is canceled after it kept partial evidence ends
    /// with an evidence-only result (ADR-0181): an empty Results object and
    /// the segment beside the Run's envelope, installed with the terminal
    /// state, so its terminal snapshot is not its last; that follows its
    /// claim or discard (ADR-0168).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_failed_or_canceled_query_leaves_only_its_evidence_to_claim() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let session = open_session(&runtime, &catalog, 1, "window-1").await;
        let expected = test_segment_bytes();
        let evidence_only = |reading: &JobSnapshot| {
            let reference = reading.result.clone().unwrap();
            assert_eq!(
                ResultDisposition::try_from(reading.result_disposition).unwrap(),
                ResultDisposition::Available
            );
            assert_eq!(reference.encoded_bytes, 0);
            assert_eq!(reference.object_sha256, Sha256::digest(b"").to_vec());
            assert!(reference.published_session.is_none());
            assert!(reference.generation_result_envelope_json.is_none());
            assert_eq!(
                reference
                    .evidence_segment
                    .as_ref()
                    .map(|segment| segment.encoded_bytes),
                Some(expected.len() as u64)
            );
            let envelope = serde_json::from_slice::<QueryRunEnvelopeV1>(
                reference.query_run_envelope_json.as_deref().unwrap(),
            )
            .unwrap();
            assert!(envelope.result_coverage.is_none());
            // No Results frame was staged.
            assert_eq!(
                reading
                    .worker_timing
                    .as_ref()
                    .and_then(|timing| timing.private_result_bytes),
                None
            );
            reference
        };

        let failed = submit(
            &runtime,
            query_request(&catalog, 2, &session, b"evidence-fail"),
        )
        .unwrap();
        wait_for_state(&runtime, &failed, JobState::Failed).await;
        let reading = snapshot(&runtime, &failed);
        assert_eq!(
            reading
                .failure
                .as_ref()
                .and_then(|failure| failure.code.as_deref()),
            Some("queryExecutionFailed")
        );
        let reference = evidence_only(&reading);
        assert_eq!(staged_evidence_usage(&runtime).0, expected.len() as u64);
        // Its channel keeps reporting it, and nothing reaps it, until the
        // result settles.
        runtime.close_channel_job(&failed);
        reap(&runtime);
        assert!(runtime.lock().unwrap().jobs.contains_key(&failed));
        let (results, segment) = fetch_evidence(&runtime, &reference);
        assert!(results.is_empty());
        assert_eq!(segment, expected);
        assert_eq!(settle(&runtime, &reference, true), AckDisposition::Claimed);
        assert_eq!(staged_evidence_usage(&runtime).0, 0);
        reap(&runtime);
        assert!(!runtime.lock().unwrap().jobs.contains_key(&failed));

        let canceled = submit(
            &runtime,
            query_request(&catalog, 3, &session, b"evidence-cancel"),
        )
        .unwrap();
        wait_for_state(&runtime, &canceled, JobState::Running).await;
        resource_cancel(&runtime, &canceled);
        wait_for_state(&runtime, &canceled, JobState::Canceled).await;
        let reading = snapshot(&runtime, &canceled);
        assert!(reading.failure.is_none());
        let reference = evidence_only(&reading);
        // A discard needs no fetch; a late cancel is already applied.
        assert_eq!(
            AckDisposition::try_from(
                runtime
                    .cancel(CancelJobRequest {
                        context: None,
                        job: Some(JobReference {
                            job_id: Some(canceled.clone()),
                        }),
                        cancellation_nonce: Some("cancel-again".into()),
                    })
                    .unwrap()
                    .disposition
            )
            .unwrap(),
            AckDisposition::AlreadyApplied
        );
        assert_eq!(
            settle(&runtime, &reference, false),
            AckDisposition::Discarded
        );
        assert_eq!(staged_evidence_usage(&runtime).0, 0);
        {
            // Each evidence-only result rode on its Job's terminal
            // reservation, which its settlement released.
            let state = runtime.lock().unwrap();
            assert_eq!(state.result_reserved_bytes, 0);
            assert_eq!(state.terminal_reservations, 0);
        }
        assert!(!shutdown.is_cancelled());
    }

    /// Evidence nobody can claim is dropped with its ledger bytes: a Query
    /// canceled by its Session's release or by shutdown ends without a
    /// result, a panicking adapter's deposit goes with it, and an adapter
    /// gets one writer and cannot stage a segment of another ledger.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn evidence_nobody_can_claim_is_dropped() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let session = open_session(&runtime, &catalog, 1, "window-1").await;

        let foreign = submit(
            &runtime,
            query_request(&catalog, 2, &session, b"evidence-foreign"),
        )
        .unwrap();
        wait_for_state(&runtime, &foreign, JobState::Succeeded).await;
        assert_eq!(
            adapter.evidence_events(),
            ["second writer: false", "runEvidenceForeign"]
        );
        let reference = snapshot(&runtime, &foreign).result.unwrap();
        assert!(reference.evidence_segment.is_some());
        assert_eq!(
            settle(&runtime, &reference, false),
            AckDisposition::Discarded
        );

        let panicked = submit(
            &runtime,
            query_request(&catalog, 3, &session, b"evidence-panic"),
        )
        .unwrap();
        wait_for_state(&runtime, &panicked, JobState::Failed).await;
        let reading = snapshot(&runtime, &panicked);
        assert_eq!(
            reading.failure.and_then(|failure| failure.code).as_deref(),
            Some("adapterPanic")
        );
        assert!(reading.result.is_none());
        assert_eq!(staged_evidence_usage(&runtime).0, 0);

        let released = submit(
            &runtime,
            query_request(&catalog, 4, &session, b"evidence-cancel"),
        )
        .unwrap();
        wait_for_state(&runtime, &released, JobState::Running).await;
        runtime
            .release_session(
                owner(OwnerKind::Session, "window-1", &session),
                SessionReference {
                    session_id: Some(session.clone()),
                },
            )
            .unwrap();
        wait_for_state(&runtime, &released, JobState::Canceled).await;
        assert!(snapshot(&runtime, &released).result.is_none());
        assert_eq!(staged_evidence_usage(&runtime).0, 0);

        let other = open_session(&runtime, &catalog, 5, "window-1").await;
        let stopped = submit(
            &runtime,
            query_request(&catalog, 6, &other, b"evidence-cancel"),
        )
        .unwrap();
        wait_for_state(&runtime, &stopped, JobState::Running).await;
        assert!(runtime.shutdown().await);
        assert_eq!(
            runtime.lock().unwrap().jobs[&stopped].state,
            JobState::Canceled
        );
        assert!(runtime.lock().unwrap().jobs[&stopped].result.is_none());
        assert_eq!(staged_evidence_usage(&runtime).0, 0);
        assert!(!shutdown.is_cancelled());
    }

    /// An interrupted Run's envelope beside a result, or one that does not
    /// correlate with its Job, fails the Worker as a forged envelope does,
    /// and its evidence is dropped.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_contradictory_interrupted_envelope_fails_the_worker_and_drops_its_evidence() {
        for (payload, state, code) in [
            (
                b"evidence-interrupted-success".as_slice(),
                JobState::Failed,
                "invalidQueryRunEnvelope",
            ),
            (
                b"evidence-forged-interruption".as_slice(),
                JobState::Failed,
                "queryExecutionFailed",
            ),
        ] {
            let adapter = TestAdapter::new();
            let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter);
            let session = open_session(&runtime, &catalog, 1, "window-1").await;
            let id = submit(&runtime, query_request(&catalog, 2, &session, payload)).unwrap();
            wait_for_state(&runtime, &id, state).await;
            let reading = snapshot(&runtime, &id);
            assert_eq!(
                reading.failure.and_then(|failure| failure.code).as_deref(),
                Some(code)
            );
            assert!(reading.result.is_none());
            assert_eq!(staged_evidence_usage(&runtime).0, 0);
            assert!(shutdown.is_cancelled());
        }
    }

    /// Acceptance finding 2, through the runtime: the staged evidence limit
    /// counts every byte of every pending segment — head, plan phase,
    /// metric lines and end — and no segment is staged past it, yet it never
    /// turns a submission away and never fails a Run (ADR-0183).
    /// With one Run's segment pending, the next one's metrics do not fit:
    /// it keeps its plan phase and states its capture `notKept` (staged
    /// evidence). Lowered beneath what is staged, the limit evicts nothing
    /// and admits nothing: a Run then keeps its Results and states its
    /// segment absent and its plan phase not kept.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn staged_evidence_is_never_passed_and_never_refuses_a_submission() {
        let adapter = TestAdapter::new();
        let limit = 4 * MIB;
        let (runtime, shutdown, catalog) = runtime(
            JobRuntimePolicy {
                staged_evidence_bytes: limit,
                ..JobRuntimePolicy::default()
            },
            Arc::clone(&adapter),
        );
        let envelope = |reference: &ResultReference| {
            serde_json::from_slice::<QueryRunEnvelopeV1>(
                reference.query_run_envelope_json.as_deref().unwrap(),
            )
            .unwrap()
        };
        let staged_not_kept = QueryCaptureOutcomeV1::NotKept {
            reason: QueryCaptureNotKeptReasonV1::ExceedsBudget,
            budget: Some(QueryEvidenceBudgetV1::StagedEvidence),
            budget_mib: Some(prisena_format_plugin_contract::MIN_STAGED_EVIDENCE_MIB),
            at_least_observations: Some(TEST_METRIC_LINES as u64),
        };
        let session = open_session(&runtime, &catalog, 1, "window-1").await;
        let first = submit(&runtime, query_request(&catalog, 2, &session, b"evidence")).unwrap();
        wait_for_state(&runtime, &first, JobState::Succeeded).await;
        let kept = test_segment_bytes().len() as u64;
        assert_eq!(staged_evidence_usage(&runtime), (kept, Some(limit)));

        // The first segment leaves less room than a second one's metrics.
        let second = submit(&runtime, query_request(&catalog, 3, &session, b"evidence")).unwrap();
        wait_for_state(&runtime, &second, JobState::Succeeded).await;
        let plan =
            (br#"{"record":"head"}"#.len() + 1 + 1_001 + br#"{"record":"end"}"#.len() + 1) as u64;
        let plan_only = snapshot(&runtime, &second).result.unwrap();
        assert_eq!(
            plan_only
                .evidence_segment
                .as_ref()
                .map(|segment| (segment.encoded_bytes, segment.chunks)),
            Some((plan, 1))
        );
        let stated = envelope(&plan_only);
        assert_eq!(stated.capture, staged_not_kept);
        assert_eq!(stated.evidence_segment.plan_phases, 1);
        assert!(stated.evidence_segment.plan_phases_not_kept.is_empty());
        assert_eq!(staged_evidence_usage(&runtime), (kept + plan, Some(limit)));
        assert!(kept + plan <= limit);

        // Lowered beneath what is staged: nothing is evicted, nothing more
        // admitted, and the Run still succeeds with its Results.
        runtime.staged_evidence.set_limit(MIB);
        let third = submit(&runtime, query_request(&catalog, 4, &session, b"evidence")).unwrap();
        wait_for_state(&runtime, &third, JobState::Succeeded).await;
        let absent = snapshot(&runtime, &third).result.unwrap();
        assert!(absent.evidence_segment.is_none());
        let stated = envelope(&absent);
        assert_eq!(stated.capture, staged_not_kept);
        assert_eq!(
            stated.evidence_segment,
            QueryEvidenceSegmentV1 {
                bytes: 0,
                chunk_bytes: prisena_format_plugin_contract::QUERY_EVIDENCE_CHUNK_BYTES,
                chunks: 0,
                plan_phases: 0,
                operator_instances: 0,
                observations: 0,
                summaries: 0,
                plan_phases_not_kept: vec![QueryPlanPhaseNotKeptV1 {
                    phase: 0,
                    budget: QueryPlanPhaseBudgetV1::StagedEvidence,
                    budget_mib: prisena_format_plugin_contract::MIN_STAGED_EVIDENCE_MIB,
                }],
            }
        );
        assert_eq!(staged_evidence_usage(&runtime), (kept + plan, Some(MIB)));
        let results = transfer(&runtime, &absent, ResultObject::Results).unwrap();
        assert_eq!(results.as_slice(), b"evidence");
        assert_eq!(
            refusal(&runtime, &absent, ResultObject::EvidenceChunk(0)).1,
            "result has no evidence segment"
        );
        assert_eq!(settle(&runtime, &absent, true), AckDisposition::Claimed);
        assert_eq!(
            adapter.evidence_events(),
            [
                format!(
                    "{:?}",
                    crate::EvidenceWriteError::StagingFull { limit_bytes: limit }
                ),
                format!(
                    "{:?}",
                    crate::EvidenceWriteError::StagingFull { limit_bytes: MIB }
                ),
                format!(
                    "{:?}",
                    crate::EvidenceWriteError::StagingFull { limit_bytes: MIB }
                ),
                "segment absent".to_owned(),
            ]
        );
        // The first Run's evidence is still served whole.
        let first_reference = snapshot(&runtime, &first).result.unwrap();
        assert_eq!(
            fetch_evidence(&runtime, &first_reference).1,
            test_segment_bytes()
        );
        assert_eq!(
            settle(&runtime, &first_reference, true),
            AckDisposition::Claimed
        );
        assert_eq!(settle(&runtime, &plan_only, true), AckDisposition::Claimed);
        assert_eq!(staged_evidence_usage(&runtime), (0, Some(MIB)));
        assert!(!shutdown.is_cancelled());
    }

    /// A revoked Connection Revision discards a finished Query's staged
    /// evidence, and a running Query it cancels keeps none.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn revocation_discards_staged_evidence_and_a_revoked_run_keeps_none() {
        let adapter = TestAdapter::new();
        // The lifecycle Query reads only local sources; this one also reads
        // a remote Session's, whose Connection Revision can be revoked.
        let mut catalog = catalog();
        for operation in &mut catalog.operations {
            if operation.operation_key == "lifecycle.query" {
                operation
                    .required_authority
                    .push(OperationAuthorityKindV1::RemoteRead);
            }
        }
        let (runtime, shutdown, catalog) =
            runtime_with_catalog(JobRuntimePolicy::default(), adapter, catalog);
        let mut open = request(
            &catalog,
            1,
            "lifecycle.open",
            owner(OwnerKind::Open, "window-1", "open-remote"),
            None,
            b"remote",
        );
        open.source_authority = Some(remote_source("source-remote", "revision-remote"));
        let open_id = submit(&runtime, open).unwrap();
        wait_for_state(&runtime, &open_id, JobState::AwaitingCredentials).await;
        supply_anonymous(&runtime, &open_id);
        wait_for_state(&runtime, &open_id, JobState::Succeeded).await;
        let opened = snapshot(&runtime, &open_id).result.unwrap();
        let session = opened
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.clone())
            .unwrap();
        assert_eq!(settle(&runtime, &opened, true), AckDisposition::Claimed);
        let remote_query = |sequence: u64, payload: &[u8]| {
            let mut query = query_request(&catalog, sequence, &session, payload);
            query.source_reference = Some("source-remote".into());
            query.connection_revision = Some("revision-remote".into());
            query
        };
        let finished = submit(&runtime, remote_query(2, b"evidence")).unwrap();
        wait_for_state(&runtime, &finished, JobState::AwaitingCredentials).await;
        supply_anonymous(&runtime, &finished);
        wait_for_state(&runtime, &finished, JobState::Succeeded).await;
        assert_eq!(
            staged_evidence_usage(&runtime).0,
            test_segment_bytes().len() as u64
        );
        let running = submit(&runtime, remote_query(3, b"evidence-cancel")).unwrap();
        wait_for_state(&runtime, &running, JobState::AwaitingCredentials).await;
        supply_anonymous(&runtime, &running);
        wait_for_state(&runtime, &running, JobState::Running).await;

        runtime
            .revoke_connection_revision(RevokeConnectionRevisionRequest {
                context: None,
                connection_revision: Some("revision-remote".into()),
                revocation_nonce: Some("revoke-evidence".into()),
            })
            .unwrap();
        wait_for_state(&runtime, &running, JobState::Canceled).await;
        assert!(snapshot(&runtime, &running).result.is_none());
        assert_eq!(
            ResultDisposition::try_from(snapshot(&runtime, &finished).result_disposition).unwrap(),
            ResultDisposition::Discarded
        );
        assert_eq!(staged_evidence_usage(&runtime).0, 0);
        assert!(!shutdown.is_cancelled());
    }

    /// A cancel that arrives while a result is prepared still wins, because
    /// finalization reads the Job's state under the lock: the Job is
    /// canceled, the Session its Open published is released, and its slot
    /// and result reservation go to the next Job.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_cancel_during_preparation_cancels_and_releases_the_session() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) = runtime(
            JobRuntimePolicy {
                open_concurrency: 1,
                ..JobRuntimePolicy::default()
            },
            Arc::clone(&adapter),
        );
        let (diagnostic_host, _diagnostic_worker) = diagnostic_pair(&runtime);
        let hold = PreparationHold::install(&runtime);
        let open = |sequence: u64| {
            request(
                &catalog,
                sequence,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", &format!("open-{sequence}")),
                None,
                b"open",
            )
        };
        let first = submit(&runtime, open(1)).unwrap();
        hold.entered().await;
        let second = submit(&runtime, open(2)).unwrap();
        assert_eq!(
            JobState::try_from(snapshot(&runtime, &second).state),
            Ok(JobState::Queued)
        );
        let acknowledged = runtime
            .cancel(CancelJobRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(first.clone()),
                }),
                cancellation_nonce: Some("cancel-prepared".into()),
            })
            .unwrap();
        assert_eq!(acknowledged.disposition, AckDisposition::Fenced as i32);
        hold.release();
        wait_for_state(&runtime, &first, JobState::Canceled).await;
        wait_for_state(&runtime, &second, JobState::Succeeded).await;
        let session = format!("session-{first}");
        wait_for_released_session(&adapter, &session).await;
        {
            let state = runtime.state.lock().unwrap();
            assert!(!state.session_owners.contains_key(&session));
            assert!(state.jobs[&first].result.is_none());
            assert_eq!(state.jobs[&first].result_reservation, 0);
            assert_eq!(
                state.result_reserved_bytes,
                state.jobs[&second].result_reservation
            );
        }
        assert!(!shutdown.is_cancelled());
        let end = diagnostic_end(&diagnostic_host, &first).await;
        assert_eq!(
            end.flags,
            1 | prisena_format_plugin_contract::worker_diagnostics::CANCELED
        );
    }

    /// Anonymous credentials for the remote Job's pending readiness.
    fn supply_anonymous(runtime: &Arc<JobRuntime>, job_id: &str) {
        let readiness = snapshot(runtime, job_id).credential_request.unwrap();
        runtime
            .supply_credentials(SupplyCredentialsRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(job_id.into()),
                }),
                readiness_nonce: readiness.readiness_nonce,
                source_reference: readiness.source_reference,
                connection_revision: readiness.connection_revision,
                credential_generation: Some(format!("generation-{job_id}")),
                availability: CredentialAvailability::Available as i32,
                material: Some(CredentialMaterial {
                    kind: CredentialKind::Anonymous as i32,
                    access_key_id: Vec::new(),
                    secret_access_key: Vec::new(),
                    session_token: Vec::new(),
                    expires_unix_seconds: None,
                }),
                unavailable_code: None,
            })
            .unwrap();
    }

    /// A source fence installed while a result is prepared fails the Job at
    /// finalization and releases the Session its Open published.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_source_fence_during_preparation_fails_and_releases_the_session() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let hold = PreparationHold::install(&runtime);
        let mut open = request(
            &catalog,
            1,
            "lifecycle.open",
            owner(OwnerKind::Open, "window-1", "open-fenced"),
            None,
            b"open",
        );
        open.source_authority = Some(remote_source("source-fenced", "revision-fenced"));
        let id = submit(&runtime, open).unwrap();
        wait_for_state(&runtime, &id, JobState::AwaitingCredentials).await;
        supply_anonymous(&runtime, &id);
        hold.entered().await;
        runtime.state.lock().unwrap().jobs[&id]
            .source
            .as_ref()
            .unwrap()
            .install_revocation();
        hold.release();
        wait_for_state(&runtime, &id, JobState::Failed).await;
        let session = format!("session-{id}");
        wait_for_released_session(&adapter, &session).await;
        assert_eq!(
            snapshot(&runtime, &id).failure.unwrap().code.as_deref(),
            Some("connectionRevisionRevoked")
        );
        assert!(runtime.state.lock().unwrap().session_owners.is_empty());
        assert!(!shutdown.is_cancelled());
    }

    /// Releasing the Job's owner while its result is prepared cancels it and
    /// releases the Session its Open published.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_owner_release_during_preparation_releases_the_session() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let hold = PreparationHold::install(&runtime);
        let id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-released"),
                None,
                b"open",
            ),
        )
        .unwrap();
        hold.entered().await;
        runtime
            .release_owner(owner(OwnerKind::Open, "window-1", "open-released"))
            .unwrap();
        hold.release();
        let session = format!("session-{id}");
        wait_for_released_session(&adapter, &session).await;
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let settled = runtime
                    .state
                    .lock()
                    .unwrap()
                    .jobs
                    .get(&id)
                    .is_none_or(|job| job.state == JobState::Canceled && job.result.is_none());
                if settled {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .expect("the released Job settles canceled, with no result");
        let state = runtime.state.lock().unwrap();
        assert!(state.session_owners.is_empty());
        assert_eq!(state.result_reserved_bytes, 0);
        drop(state);
        assert!(!shutdown.is_cancelled());
    }

    /// A Generation already published when a cancel arrives during its
    /// result's preparation is not reported failed: the cancel is already
    /// applied, the Job succeeds with the envelope it stated, and the Worker
    /// keeps running.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_published_generation_survives_a_cancel_during_preparation() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let hold = PreparationHold::install(&runtime);
        let job_id = submit(
            &runtime,
            request(
                &catalog,
                1,
                "lifecycle.generate",
                owner(OwnerKind::Generation, "window-1", "generation-1"),
                None,
                b"at-budget",
            ),
        )
        .unwrap();
        hold.entered().await;
        let acknowledged = runtime
            .cancel(CancelJobRequest {
                context: None,
                job: Some(JobReference {
                    job_id: Some(job_id.clone()),
                }),
                cancellation_nonce: Some("cancel-published".into()),
            })
            .unwrap();
        assert_eq!(
            acknowledged.disposition,
            AckDisposition::AlreadyApplied as i32
        );
        hold.release();
        wait_for_state(&runtime, &job_id, JobState::Succeeded).await;
        let reading = snapshot(&runtime, &job_id);
        assert_eq!(
            GenerationOutputDisposition::try_from(reading.generation_output_disposition),
            Ok(GenerationOutputDisposition::Published)
        );
        let stated = adapter.stated_envelope.lock().unwrap().clone().unwrap();
        assert_eq!(
            reading.result.unwrap().generation_result_envelope_json,
            Some(serde_json::to_vec(&stated).unwrap())
        );
        assert!(!shutdown.is_cancelled());
    }

    /// Ignored measurements of the runtime's state lock (plugin follow-up
    /// phase 2), not product tests: how long a finished Job's finalization
    /// holds the lock as its result grows and what a waiter meanwhile waits,
    /// and what the channel's view costs inside the lock as more Jobs hold
    /// results. `scripts/probe-plugin-runtime.py --stages lock` runs them.
    mod runtime_probes {
        use super::*;
        use std::sync::TryLockError;

        const MIB: usize = 1024 * 1024;

        fn elapsed_ms(since: Instant) -> f64 {
            since.elapsed().as_secs_f64() * 1000.0
        }

        fn milliseconds(duration: Duration) -> f64 {
            duration.as_secs_f64() * 1000.0
        }

        /// Opens return a result of the size their request states and record
        /// when they returned it.
        #[derive(Default)]
        struct PayloadAdapter {
            returned: Mutex<Option<Instant>>,
        }

        impl FormatWorkerAdapter for PayloadAdapter {
            fn execute(
                &self,
                job: AdapterJob,
                _context: JobExecutionContext,
            ) -> Result<AdapterResult, AdapterFailure> {
                let bytes = std::str::from_utf8(&job.private_request)
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                let private_result = vec![b' '; bytes];
                *self.returned.lock().unwrap() = Some(Instant::now());
                Ok(AdapterResult {
                    private_result: private_result.into(),
                    published_session_id: Some(format!("session-{}", job.job_id)),
                    query_run: None,
                    generation_result: None,
                })
            }

            fn project_retained(
                &self,
                _: RetainedProjectionRequest,
            ) -> Result<AdapterResult, AdapterFailure> {
                Err(AdapterFailure::new("unsupported", "projection"))
            }
        }

        /// Every interval of more than 20 µs during which the state lock was
        /// held by someone else, seen by spinning on `try_lock`.
        struct LockSpinner {
            stop: Arc<AtomicBool>,
            thread: Option<std::thread::JoinHandle<Vec<(Instant, Instant)>>>,
        }

        impl LockSpinner {
            fn start(runtime: Arc<JobRuntime>) -> Self {
                let stop = Arc::new(AtomicBool::new(false));
                let stopping = Arc::clone(&stop);
                let thread = std::thread::spawn(move || {
                    let mut holds = Vec::new();
                    let mut held_since = None;
                    while !stopping.load(Ordering::Acquire) {
                        match runtime.state.try_lock() {
                            Ok(guard) => {
                                drop(guard);
                                if let Some(since) = held_since.take() {
                                    let until = Instant::now();
                                    if until - since > Duration::from_micros(20) {
                                        holds.push((since, until));
                                    }
                                }
                            }
                            Err(TryLockError::WouldBlock) => {
                                held_since.get_or_insert_with(Instant::now);
                            }
                            Err(TryLockError::Poisoned(_)) => panic!("the state lock is poisoned"),
                        }
                        std::hint::spin_loop();
                    }
                    holds
                });
                Self {
                    stop,
                    thread: Some(thread),
                }
            }

            fn finish(mut self) -> Vec<(Instant, Instant)> {
                self.stop.store(true, Ordering::Release);
                self.thread.take().unwrap().join().unwrap()
            }
        }

        /// A reader that takes the lock as the channel's report does, every
        /// 200 µs, recording how long each read took.
        struct LockWaiter {
            stop: Arc<AtomicBool>,
            thread: Option<std::thread::JoinHandle<Vec<f64>>>,
        }

        impl LockWaiter {
            fn start(runtime: Arc<JobRuntime>) -> Self {
                let stop = Arc::new(AtomicBool::new(false));
                let stopping = Arc::clone(&stop);
                let thread = std::thread::spawn(move || {
                    let mut reads = Vec::new();
                    let none: Vec<String> = Vec::new();
                    while !stopping.load(Ordering::Acquire) {
                        let started = Instant::now();
                        runtime.channel_view(&none).unwrap();
                        reads.push(elapsed_ms(started));
                        std::thread::sleep(Duration::from_micros(200));
                    }
                    reads
                });
                Self {
                    stop,
                    thread: Some(thread),
                }
            }

            fn finish(mut self) -> Vec<f64> {
                self.stop.store(true, Ordering::Release);
                self.thread.take().unwrap().join().unwrap()
            }
        }

        fn wide_policy() -> JobRuntimePolicy {
            JobRuntimePolicy {
                queued_jobs: 1_024,
                queued_jobs_per_window: 1_024,
                result_payload_bytes: 64 * MIB as u64,
                unclaimed_results: 1_024,
                unclaimed_result_bytes: 1_024 * MIB as u64,
                ..JobRuntimePolicy::default()
            }
        }

        fn job_policy(result_payload_mib: u64) -> WorkerJobPolicyV1 {
            WorkerJobSettingsV1 {
                result_payload_mib,
                unclaimed_result_mib: 1_024,
                ..WorkerJobSettingsV1::default()
            }
            .job_policy(WorkerOpenReadPolicyV1::default())
        }

        async fn wait_terminal(runtime: &JobRuntime, job_id: &str) -> (JobSnapshot, Instant) {
            let deadline = Instant::now() + Duration::from_secs(120);
            loop {
                let snapshot = snapshot(runtime, job_id);
                if matches!(
                    JobState::try_from(snapshot.state),
                    Ok(JobState::Succeeded | JobState::Failed | JobState::Canceled)
                ) {
                    return (snapshot, Instant::now());
                }
                assert!(Instant::now() < deadline, "Job {job_id} did not finish");
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        #[ignore = "state lock measurements; use scripts/probe-plugin-runtime.py"]
        async fn runtime_probe_state_lock() {
            let rounds = std::env::var("PRISENA_PROBE_ROUNDS")
                .ok()
                .and_then(|rounds| rounds.parse::<usize>().ok())
                .unwrap_or(5)
                .clamp(1, 11);

            // Finalization against result size: an Open declaring the largest
            // response the contract allows.
            let mut wide = catalog();
            for operation in &mut wide.operations {
                if operation.operation_key == "lifecycle.open" {
                    operation.max_response_bytes = u32::try_from(64 * MIB).unwrap();
                }
            }
            let adapter = Arc::new(PayloadAdapter::default());
            let runtime = JobRuntime::new(
                &wide,
                wide_policy(),
                Arc::clone(&adapter) as Arc<dyn FormatWorkerAdapter>,
                CallContext {
                    worker_epoch: Some("test-epoch".into()),
                    connection_epoch: 1,
                },
                "test.worker".into(),
                CancellationToken::new(),
                test_inbox(),
            )
            .unwrap();
            let mut finalization = Vec::new();
            let mut sequence = 1;
            for bytes in [64 * 1024, MIB, 8 * MIB, 64 * MIB] {
                let mut samples = Vec::new();
                for round in 0..rounds {
                    *adapter.returned.lock().unwrap() = None;
                    let spinner = LockSpinner::start(Arc::clone(&runtime));
                    let waiter = LockWaiter::start(Arc::clone(&runtime));
                    sequence += 1;
                    let id = submit(
                        &runtime,
                        with_job_policy(
                            request(
                                &wide,
                                sequence,
                                "lifecycle.open",
                                owner(OwnerKind::Open, "window-lock", &format!("open-{sequence}")),
                                None,
                                bytes.to_string().as_bytes(),
                            ),
                            job_policy(64),
                        ),
                    )
                    .unwrap();
                    let (finished, seen) = wait_terminal(&runtime, &id).await;
                    let holds = spinner.finish();
                    let reads = waiter.finish();
                    assert_eq!(
                        JobState::try_from(finished.state),
                        Ok(JobState::Succeeded),
                        "{finished:?}"
                    );
                    let returned = adapter.returned.lock().unwrap().unwrap();
                    let hold = holds
                        .iter()
                        .filter(|(since, until)| *until > returned && *since < seen)
                        .map(|(since, until)| milliseconds(*until - *since))
                        .fold(0.0, f64::max);
                    let payload = vec![b' '; bytes];
                    let hashed = Instant::now();
                    let digest = Sha256::digest(&payload);
                    let sha256_ms = elapsed_ms(hashed);
                    assert_eq!(digest.len(), 32);
                    samples.push(serde_json::json!({
                        "round": round,
                        "longest_hold_ms": hold,
                        "worker_finalization_ms": finished
                            .worker_timing
                            .as_ref()
                            .and_then(|timing| timing.finalization_micros)
                            .map(|micros| micros as f64 / 1000.0),
                        "sha256_ms": sha256_ms,
                        "waiter_reads": reads.len(),
                        "waiter_longest_ms": reads.iter().copied().fold(0.0, f64::max),
                        "adapter_return_to_terminal_seen_ms": milliseconds(seen - returned),
                    }));
                    runtime.discard_result(finished.result.unwrap()).unwrap();
                }
                finalization.push(serde_json::json!({"result_bytes": bytes, "samples": samples}));
            }

            // The channel's view, in the lock, of N Jobs holding results.
            let mut views = Vec::new();
            for (kind, counts) in [
                ("open", &[1_usize, 64, 256, 1_024][..]),
                ("query", &[1, 64, 256, 1_024][..]),
                ("generation_at_budget", &[1, 16, 64, 128][..]),
            ] {
                for &count in counts {
                    let adapter = TestAdapter::new();
                    let (runtime, _, catalog) = super::runtime(wide_policy(), adapter);
                    let session = if kind == "query" {
                        Some(open_session(&runtime, &catalog, 1, "window-view").await)
                    } else {
                        None
                    };
                    let mut ids = Vec::with_capacity(count);
                    for index in 0..count {
                        let sequence = 10 + index as u64;
                        let request = match kind {
                            "open" => request(
                                &catalog,
                                sequence,
                                "lifecycle.open",
                                owner(OwnerKind::Open, "window-view", &format!("open-{sequence}")),
                                None,
                                b"open",
                            ),
                            "query" => {
                                let session = session.as_deref().unwrap();
                                request(
                                    &catalog,
                                    sequence,
                                    "lifecycle.query",
                                    owner(OwnerKind::Session, "window-view", session),
                                    Some(session),
                                    b"query",
                                )
                            }
                            _ => request(
                                &catalog,
                                sequence,
                                "lifecycle.generate",
                                owner(
                                    OwnerKind::Generation,
                                    &format!("window-{index}"),
                                    &format!("generation-{index}"),
                                ),
                                None,
                                b"at-budget",
                            ),
                        };
                        let id = submit(&runtime, with_job_policy(request, job_policy(1))).unwrap();
                        // A Session runs one Query at a time.
                        if kind == "query" {
                            wait_terminal(&runtime, &id).await;
                        }
                        ids.push(id);
                    }
                    for id in &ids {
                        let (finished, _) = wait_terminal(&runtime, id).await;
                        assert_eq!(
                            JobState::try_from(finished.state),
                            Ok(JobState::Succeeded),
                            "{finished:?}"
                        );
                    }
                    let mut view_ms = Vec::new();
                    for _ in 0..rounds {
                        let started = Instant::now();
                        runtime.channel_view(&ids).unwrap();
                        view_ms.push(elapsed_ms(started));
                    }
                    let (snapshots, _) = runtime.channel_view(&ids).unwrap();
                    let snapshots = snapshots
                        .into_iter()
                        .map(Option::unwrap)
                        .collect::<Vec<_>>();
                    let cloned = Instant::now();
                    let copies = snapshots.clone();
                    let clone_ms = elapsed_ms(cloned);
                    let encoded = Instant::now();
                    let events = copies
                        .into_iter()
                        .map(|snapshot| bound_job_snapshot_event(snapshot).unwrap())
                        .collect::<Vec<_>>();
                    let encode_ms = elapsed_ms(encoded);
                    let event_bytes = events.iter().map(encoded_message_bytes).sum::<usize>();
                    views.push(serde_json::json!({
                        "kind": kind,
                        "jobs": count,
                        "view_in_lock_ms": view_ms,
                        "clone_ms": clone_ms,
                        "bound_and_encode_check_ms": encode_ms,
                        "event_bytes": event_bytes,
                        "mean_event_bytes": event_bytes / count,
                    }));
                }
            }
            println!(
                "PRISENA_RUNTIME_PROBE {}",
                serde_json::json!({
                    "schemaVersion": 1,
                    "kind": "state_lock",
                    "rounds": rounds,
                    "finalization": finalization,
                    "channel_view": views,
                    "scope": "JobRuntime in-process on a two-worker Tokio runtime as the Worker's; holds seen by a thread spinning on try_lock (gaps over 20 µs), waits by a thread reading the channel view every 200 µs; worker_finalization_ms is the runtime's own lock wait plus finalization, not the hold",
                })
            );
        }
    }
}
