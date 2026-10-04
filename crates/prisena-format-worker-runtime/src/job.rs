use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::File;
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU32, AtomicU64, Ordering},
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use prisena_format_plugin_contract::grpc::{
    MAX_TRANSFER_OBJECT_BYTES, submission_envelope_sha256, valid_descriptor_ticket,
    valid_sha256_hex, valid_wire_id,
};
use prisena_format_plugin_contract::grpc_wire::{
    AckDisposition, ApplyAdmissionPolicyReply, ApplyAdmissionPolicyRequest, CallContext,
    CallPolicySnapshot, CancelJobRequest, ControlAck, CredentialAvailability, CredentialKind,
    CredentialRequest, GenerationOutputDisposition, JobFailure, JobPolicySnapshot, JobProgress,
    JobReference, JobState, LookupSubmissionRequest, OwnerKind, OwnerReference, PollJobsReply,
    PollJobsRequest, ProjectRetainedRequest, ResourceReport, ResourceUsage, ResultDisposition,
    ResultReference, RetireSubmissionsRequest, RevokeConnectionRevisionRequest, SessionReference,
    SubmissionDisposition, SubmissionReference, SubmissionSnapshot, SubmitJobReply,
    SubmitJobRequest, SupplyCredentialsRequest, TransferReference, WorkerJobTiming,
};
use prisena_format_plugin_contract::{
    GenerationOutputDispositionV1, GenerationResultEnvelopeV1, InspectionTargetKindV1,
    MAX_CONTROL_TIMEOUT_SECONDS, MAX_GENERATED_OUTPUTS, MAX_QUERY_SETTINGS_SNAPSHOT_BYTES, MIB,
    OperationAuthorityKindV1, OperationCatalogV1, OperationClassV1, OperationDeclarationV1,
    QueryRunEnvelopeV1, QuerySettingsSnapshotV1, QuerySourceBindingKindV1, WorkerCallPolicyV1,
    WorkerJobPolicyV1, WorkerJobSettingsV1, decode_worker_call_policy_v1,
    decode_worker_job_policy_v1, decode_worker_job_settings_v1, encode_worker_call_policy_v1,
    parse_worker_policy_revision_v1, validate_generation_result_envelope_v1,
    validate_query_run_envelope_v1, validate_query_settings_v1, validate_worker_job_settings_v1,
    worker_job_policy_schema_sha256_v1, worker_policy_revision_v1,
};
use sha2::{Digest, Sha256};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tonic::Status;
use zeroize::Zeroizing;

use crate::{
    descriptor_lane::DescriptorInbox,
    generation::{AdapterOutputAuthority, GenerationPublicationControl, PublicationFenceOutcome},
    sandbox::SandboxExtension,
    source::{AdapterLocalSourceForm, AdapterSourceAccessError, AdapterSourceAuthority},
};

#[cfg(test)]
use prisena_format_plugin_contract::WorkerOpenReadPolicyV1;

pub(crate) const MAX_POLL_JOBS: usize = 256;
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
    pub queued_jobs: usize,
    pub queued_jobs_per_window: usize,
    pub queued_parameter_bytes: u64,
    pub credential_wait: Duration,
    pub cancel_drain: Duration,
    pub query_execution: Option<Duration>,
    pub generate_execution: Option<Duration>,
    pub result_payload_bytes: u64,
    pub unclaimed_result_ttl: Duration,
    pub result_transfer_allowance: Duration,
    pub unclaimed_results: usize,
    pub unclaimed_result_bytes: u64,
    pub unretired_submissions: usize,
    pub staged_input_ttl: Duration,
}

impl Default for JobRuntimePolicy {
    fn default() -> Self {
        Self {
            open_concurrency: 2,
            query_concurrency: 1,
            generate_concurrency: 1,
            live_read_concurrency: 2,
            retained_projection_concurrency: 4,
            queued_jobs: 64,
            queued_jobs_per_window: 32,
            queued_parameter_bytes: 64 * 1024 * 1024,
            credential_wait: Duration::from_secs(15),
            cancel_drain: Duration::from_secs(30),
            query_execution: None,
            generate_execution: None,
            result_payload_bytes: 8 * 1024 * 1024,
            unclaimed_result_ttl: Duration::from_secs(600),
            result_transfer_allowance: Duration::from_secs(35),
            unclaimed_results: 64,
            unclaimed_result_bytes: 64 * 1024 * 1024,
            unretired_submissions: 4_096,
            staged_input_ttl: Duration::from_secs(30),
        }
    }
}

impl JobRuntimePolicy {
    pub fn apply_managed_settings(
        &mut self,
        settings: WorkerJobSettingsV1,
    ) -> Result<(), &'static str> {
        validate_worker_job_settings_v1(&settings).map_err(|_| "worker-job-settings")?;
        self.open_concurrency =
            u32::try_from(settings.open_concurrency).map_err(|_| "open-concurrency")?;
        self.query_concurrency =
            u32::try_from(settings.query_concurrency).map_err(|_| "query-concurrency")?;
        self.generate_concurrency =
            u32::try_from(settings.generate_concurrency).map_err(|_| "generate-concurrency")?;
        self.live_read_concurrency =
            u32::try_from(settings.live_read_concurrency).map_err(|_| "live-read-concurrency")?;
        self.queued_jobs = usize::try_from(settings.queued_jobs).map_err(|_| "queued-jobs")?;
        self.queued_jobs_per_window = usize::try_from(settings.queued_jobs_per_window)
            .map_err(|_| "queued-jobs-per-window")?;
        self.queued_parameter_bytes = settings
            .queued_parameters_mib
            .checked_mul(MIB)
            .ok_or("queued-parameter-bytes")?;
        self.credential_wait = Duration::from_secs(settings.credential_wait_seconds);
        self.cancel_drain = Duration::from_secs(settings.cancel_drain_seconds);
        self.query_execution = settings.query_execution_seconds.map(Duration::from_secs);
        self.generate_execution = settings.generate_execution_seconds.map(Duration::from_secs);
        self.result_payload_bytes = settings
            .result_payload_mib
            .checked_mul(MIB)
            .ok_or("result-payload-bytes")?;
        self.unclaimed_result_ttl = Duration::from_secs(settings.unclaimed_result_seconds);
        self.result_transfer_allowance = settings
            .control_timeout_seconds
            .checked_add(settings.transfer_timeout_seconds)
            .map(Duration::from_secs)
            .ok_or("result-transfer-allowance")?;
        self.unclaimed_results =
            usize::try_from(settings.unclaimed_results).map_err(|_| "unclaimed-results")?;
        self.unclaimed_result_bytes = settings
            .unclaimed_result_mib
            .checked_mul(MIB)
            .ok_or("unclaimed-result-bytes")?;
        self.validate()
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.open_concurrency == 0
            || self.query_concurrency == 0
            || self.generate_concurrency == 0
            || self.live_read_concurrency == 0
            || self.retained_projection_concurrency == 0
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
            || self.result_transfer_allowance.is_zero()
            || self.unclaimed_results == 0
            || self.unclaimed_result_bytes == 0
            || self.result_payload_bytes > self.unclaimed_result_bytes
            || self.unretired_submissions == 0
            || self.staged_input_ttl.is_zero()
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
    pub policy_revision: String,
    pub job_policy: WorkerJobPolicyV1,
    pub admission_policy_revision: String,
    pub target_kind: Option<InspectionTargetKindV1>,
    pub result_policy: AdapterResultPolicy,
    pub read_policy: AdapterReadPolicy,
    pub source: Option<AdapterSourceAuthority>,
    pub credential: Option<AdapterCredential>,
    pub output_authority: Option<AdapterOutputAuthority>,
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
    pub private_result: Vec<u8>,
    pub published_session_id: Option<String>,
    pub query_run: Option<QueryRunEnvelopeV1>,
    pub generation_result: Option<GenerationResultEnvelopeV1>,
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
}

pub trait FormatWorkerAdapter: Send + Sync + 'static {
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
    cancellation: CancellationToken,
    progress: Arc<dyn Fn(JobProgress) + Send + Sync>,
    source: Option<AdapterSourceAuthority>,
    credential_expiry: Option<u64>,
    unix_clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    publication: Option<Arc<GenerationPublicationControl>>,
}

impl JobExecutionContext {
    pub fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }

    /// Wake an in-flight engine computation when this exact Job is canceled.
    pub async fn cancelled(&self) {
        self.cancellation.cancelled().await;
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

impl ScheduleClass {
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

/// How a submission reached the Worker.
#[derive(Clone, Copy)]
enum Submitted<'a> {
    /// A `SubmitJob` call, with its submission identity.
    Call(&'a SubmissionReference),
    /// The connection's Job channel with this number.
    Channel(u64),
}

struct SubmissionRecord {
    digest: Vec<u8>,
    job_id: Option<String>,
    fenced: bool,
}

enum StagedInputState {
    Receiving,
    Ready(Vec<u8>),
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
    bytes: Option<Arc<Vec<u8>>>,
    encoded_bytes: u64,
    object_sha256: Vec<u8>,
    expires_at: Instant,
    transfer_allowance_deadline: Option<Instant>,
    receipt_allowance: Option<Duration>,
    receipt_deadline: Option<Instant>,
    transfers: u32,
    transfer_completed: bool,
    published_session_id: Option<String>,
    query_run_envelope_json: Option<Vec<u8>>,
    generation_result_envelope_json: Option<Vec<u8>>,
    orphan_session_released: bool,
    receipt_reconcile_deadline: Option<Instant>,
}

struct JobRecord {
    id: String,
    submission_sequence: u64,
    submission_digest: Vec<u8>,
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
    credential_generation: Option<String>,
    declaration: OperationDeclarationV1,
    class: ScheduleClass,
    private_request: Option<Vec<u8>>,
    query_settings: Option<QuerySettingsSnapshotV1>,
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
    cancellation: CancellationToken,
    slot_reserved: bool,
    terminal_reserved: bool,
    owner_released: bool,
    submission_retired: bool,
    /// The Job channel that submitted the Job, if one did.
    channel: Option<u64>,
    /// That channel still reports the Job, so the Job is not reaped before
    /// the channel has sent its settled snapshot.
    channel_open: bool,
    terminal_at: Option<Instant>,
    execution_micros: Option<u64>,
    finalization_micros: Option<u64>,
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
    fn terminal(&self) -> bool {
        matches!(
            self.state,
            JobState::Succeeded | JobState::Failed | JobState::Canceled
        )
    }

    fn snapshot(&self, context: &CallContext) -> SubmissionSnapshot {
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
        });
        SubmissionSnapshot {
            // A channel Job has no submission identity.
            submission: (self.submission_sequence != 0).then(|| SubmissionReference {
                sequence: self.submission_sequence,
                envelope_sha256: self.submission_digest.clone(),
            }),
            job: Some(JobReference {
                job_id: Some(self.id.clone()),
            }),
            state: self.state as i32,
            result_disposition: self.result_disposition as i32,
            progress: self.progress.clone(),
            failure: self.failure.clone(),
            result,
            credential_request: self.credential_request.clone(),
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
            worker_timing: (self.execution_micros.is_some() || self.finalization_micros.is_some())
                .then(|| WorkerJobTiming {
                    execution_micros: self.execution_micros,
                    finalization_micros: self.finalization_micros,
                    private_result_bytes: self.result.as_ref().map(|result| result.encoded_bytes),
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

    fn decrement(&mut self, class: ScheduleClass) {
        let value = match class {
            ScheduleClass::Open => &mut self.open,
            ScheduleClass::Query => &mut self.query,
            ScheduleClass::Generate => &mut self.generate,
            ScheduleClass::LiveRead => &mut self.live_read,
        };
        *value = value.saturating_sub(1);
    }
}

struct RuntimeState {
    policy: JobRuntimePolicy,
    managed_settings: WorkerJobSettingsV1,
    admission_revision: u64,
    next_job: u64,
    next_readiness: u64,
    retirement_watermark: u64,
    submissions: BTreeMap<u64, SubmissionRecord>,
    jobs: BTreeMap<String, JobRecord>,
    queue: VecDeque<String>,
    staged_inputs: BTreeMap<String, StagedInput>,
    staged_transfer_active: u32,
    queued_parameter_bytes: u64,
    terminal_reservations: usize,
    result_reserved_bytes: u64,
    active: ActiveCounts,
    owner_fences: BTreeMap<OwnerKey, u64>,
    window_fences: BTreeMap<String, u64>,
    session_owners: BTreeMap<String, SessionOwner>,
    revoked_connection_revisions: BTreeSet<String>,
    retained_projection_active: u32,
    shutting_down: bool,
}

pub(crate) struct JobRuntime {
    state: Mutex<RuntimeState>,
    adapter: Arc<dyn FormatWorkerAdapter>,
    /// Descriptors the Host delivered for the local grants of Opens.
    descriptors: DescriptorInbox,
    declarations: BTreeMap<String, OperationDeclarationV1>,
    context: CallContext,
    worker_group_id: String,
    worker_shutdown: CancellationToken,
    state_changed: Arc<Notify>,
    cleanup_active: Arc<AtomicU32>,
    unix_clock: Arc<dyn Fn() -> u64 + Send + Sync>,
}

struct ExecutionLaunch {
    job: AdapterJob,
    cancellation: CancellationToken,
    publication: Option<Arc<GenerationPublicationControl>>,
    execution_timeout: Option<Duration>,
    cancel_drain: Duration,
}

impl JobRuntime {
    pub(crate) fn new(
        catalog: &OperationCatalogV1,
        policy: JobRuntimePolicy,
        adapter: Arc<dyn FormatWorkerAdapter>,
        context: CallContext,
        worker_group_id: String,
        worker_shutdown: CancellationToken,
        descriptors: DescriptorInbox,
    ) -> Result<Arc<Self>, &'static str> {
        policy.validate()?;
        let declarations = catalog
            .operations
            .iter()
            .cloned()
            .map(|declaration| (declaration.operation_key.clone(), declaration))
            .collect::<BTreeMap<_, _>>();
        if declarations.len() != catalog.operations.len() {
            return Err("job-runtime-catalog");
        }
        Ok(Arc::new(Self {
            state: Mutex::new(RuntimeState {
                policy,
                managed_settings: WorkerJobSettingsV1::default(),
                admission_revision: 0,
                next_job: 1,
                next_readiness: 1,
                retirement_watermark: 0,
                submissions: BTreeMap::new(),
                jobs: BTreeMap::new(),
                queue: VecDeque::new(),
                staged_inputs: BTreeMap::new(),
                staged_transfer_active: 0,
                queued_parameter_bytes: 0,
                terminal_reservations: 0,
                result_reserved_bytes: 0,
                active: ActiveCounts::default(),
                owner_fences: BTreeMap::new(),
                window_fences: BTreeMap::new(),
                session_owners: BTreeMap::new(),
                revoked_connection_revisions: BTreeSet::new(),
                retained_projection_active: 0,
                shutting_down: false,
            }),
            adapter,
            descriptors,
            declarations,
            context,
            worker_group_id,
            worker_shutdown,
            state_changed: Arc::new(Notify::new()),
            cleanup_active: Arc::new(AtomicU32::new(0)),
            unix_clock: Arc::new(unix_seconds),
        }))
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
        if let Ok(mut state) = self.state.lock()
            && let Some(staged) = state.staged_inputs.remove(transfer_id)
        {
            if matches!(staged.state, StagedInputState::Receiving) {
                state.staged_transfer_active = state.staged_transfer_active.saturating_sub(1);
            }
            state.queued_parameter_bytes =
                state.queued_parameter_bytes.saturating_sub(staged.total);
            drop(state);
            self.state_changed.notify_waiters();
        }
    }

    pub(crate) fn submit(
        self: &Arc<Self>,
        request: SubmitJobRequest,
    ) -> Result<SubmitJobReply, Status> {
        let launch = {
            let mut state = self.lock()?;
            self.reap_locked(&mut state, Instant::now());
            if state.shutting_down {
                return Err(Status::unavailable("Worker is shutting down"));
            }
            let submission = request
                .submission
                .as_ref()
                .ok_or_else(|| Status::invalid_argument("submission is required"))?;
            if submission.sequence == 0 || submission.envelope_sha256.len() != 32 {
                return Err(Status::invalid_argument("invalid submission identity"));
            }
            let observed_digest = submission_envelope_sha256(&request);
            if submission.envelope_sha256 != observed_digest {
                return Err(Status::invalid_argument(
                    "submission envelope digest mismatch",
                ));
            }
            if submission.sequence <= state.retirement_watermark {
                return Ok(SubmitJobReply {
                    disposition: SubmissionDisposition::Fenced as i32,
                    job: None,
                });
            }
            if let Some(existing) = state.submissions.get(&submission.sequence) {
                if existing.digest != submission.envelope_sha256 {
                    self.worker_shutdown.cancel();
                    return Err(Status::failed_precondition(
                        "submission identity was reused with changed bytes",
                    ));
                }
                return Ok(SubmitJobReply {
                    disposition: if existing.fenced {
                        SubmissionDisposition::Fenced as i32
                    } else {
                        SubmissionDisposition::Duplicate as i32
                    },
                    job: existing.job_id.as_ref().map(|job_id| JobReference {
                        job_id: Some(job_id.clone()),
                    }),
                });
            }
            if state
                .submissions
                .len()
                .saturating_add(state.owner_fences.len())
                .saturating_add(state.window_fences.len())
                >= state.policy.unretired_submissions
            {
                return Err(Status::resource_exhausted(
                    "unretired submission window is full",
                ));
            }
            let Some((job_id, launches)) =
                self.admit_locked(&mut state, &request, Submitted::Call(submission))?
            else {
                return Ok(SubmitJobReply {
                    disposition: SubmissionDisposition::Fenced as i32,
                    job: None,
                });
            };
            state.submissions.insert(
                submission.sequence,
                SubmissionRecord {
                    digest: submission.envelope_sha256.clone(),
                    job_id: Some(job_id.clone()),
                    fenced: false,
                },
            );
            let reply = SubmitJobReply {
                disposition: SubmissionDisposition::Accepted as i32,
                job: Some(JobReference {
                    job_id: Some(job_id),
                }),
            };
            (reply, launches)
        };
        self.spawn_launches(launch.1);
        self.state_changed.notify_waiters();
        Ok(launch.0)
    }

    /// Admit a Job submitted on the connection's Job channel. It carries no
    /// submission identity, so nothing deduplicates or sequence-fences it;
    /// the channel reports it until it settles, and the Job is reaped only
    /// after that. Returns the new Job's id.
    pub(crate) fn submit_on_channel(
        self: &Arc<Self>,
        channel: u64,
        request: SubmitJobRequest,
    ) -> Result<String, Status> {
        if request.submission.is_some() {
            return Err(Status::invalid_argument(
                "a channel submission carries no submission identity",
            ));
        }
        let (job_id, launches) = {
            let mut state = self.lock()?;
            self.reap_locked(&mut state, Instant::now());
            if state.shutting_down {
                return Err(Status::unavailable("Worker is shutting down"));
            }
            self.admit_locked(&mut state, &request, Submitted::Channel(channel))?
                .ok_or_else(|| Status::internal("a channel submission was fenced"))?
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
            .is_some_and(|job| job.channel != Some(channel)))
    }

    /// The snapshot of each of a channel's Jobs (`None` once one is gone), and
    /// the next instant at which an available result of theirs may expire,
    /// when the channel must look again.
    pub(crate) fn channel_view<'a>(
        &self,
        jobs: impl IntoIterator<Item = &'a String>,
    ) -> Result<(Vec<Option<SubmissionSnapshot>>, Option<Instant>), Status> {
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

    /// Validate and queue one submission, returning the new Job's id and the
    /// executions to launch. `None` when an owner or Window fence refuses a
    /// `SubmitJob` call's sequence; a channel submission has no sequence for
    /// a fence to refuse.
    fn admit_locked(
        self: &Arc<Self>,
        state: &mut RuntimeState,
        request: &SubmitJobRequest,
        submitted: Submitted<'_>,
    ) -> Result<Option<(String, Vec<ExecutionLaunch>)>, Status> {
        let submission = match submitted {
            Submitted::Call(submission) => Some(submission),
            Submitted::Channel(_) => None,
        };
        if state
            .jobs
            .values()
            .filter(|job| {
                !job.terminal_reserved
                    && job
                        .result
                        .as_ref()
                        .is_some_and(|result| result.receipt_reconcile_deadline.is_some())
            })
            .count()
            >= state.policy.unretired_submissions
        {
            return Err(Status::resource_exhausted(
                "result receipt reconciliation window is full",
            ));
        }
        let owner = request
            .owner
            .clone()
            .ok_or_else(|| Status::invalid_argument("owner is required"))?;
        let owner_key = OwnerKey::parse(&owner)?;
        if let Some(submission) = submission
            && (state
                .owner_fences
                .get(&owner_key)
                .is_some_and(|through| submission.sequence <= *through)
                || state
                    .window_fences
                    .get(&owner_key.window_id)
                    .is_some_and(|through| submission.sequence <= *through))
        {
            return Ok(None);
        }
        let operation_key = required_id(&request.operation_key, "operation key")?;
        let declaration = self
            .declarations
            .get(operation_key)
            .cloned()
            .ok_or_else(|| Status::not_found("unknown operation"))?;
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
        let session_id = request
            .session
            .as_ref()
            .and_then(|session| session.session_id.clone());
        let mut session_target_kind = None;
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
            if request.source_reference.is_some() || request.connection_revision.is_some() {
                return Err(Status::invalid_argument(
                    "Open source correlation must be carried by its authority",
                ));
            }
            let source = AdapterSourceAuthority::decode(
                request
                    .source_authority
                    .clone()
                    .ok_or_else(|| Status::invalid_argument("Open source is required"))?,
                &self.descriptors,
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
                && declaration.required_authority.iter().any(|authority| {
                    matches!(
                        authority,
                        OperationAuthorityKindV1::LocalFileRead
                            | OperationAuthorityKindV1::LocalDirectoryRead
                            | OperationAuthorityKindV1::RemoteRead
                    )
                })
        {
            return Err(Status::permission_denied(
                "source authority does not satisfy the operation declaration",
            ));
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
                let ticket = authority
                    .descriptor_ticket
                    .as_deref()
                    .filter(|ticket| valid_descriptor_ticket(ticket))
                    .ok_or_else(|| {
                        Status::invalid_argument("output descriptor ticket is required")
                    })?;
                let parent = File::from(self.descriptors.claim(ticket).map_err(|_| {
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
            .map(|source| source.source_reference().to_owned());
        let connection_revision = source
            .as_ref()
            .and_then(AdapterSourceAuthority::connection_revision)
            .map(str::to_owned);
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
        if policy.values.result_payload_mib.checked_mul(MIB).is_none() {
            return Err(Status::invalid_argument("result payload policy overflows"));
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
        let job_id = format!("job-{}", state.next_job);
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
        state.next_job = next_job;
        let cancellation = CancellationToken::new();
        state.terminal_reservations += 1;
        state.result_reserved_bytes += result_allowance;
        state.queued_parameter_bytes += if was_staged {
            query_settings_bytes
        } else {
            parameter_bytes
        };
        let admission_policy_revision = worker_policy_revision_v1(state.admission_revision);
        state.jobs.insert(
            job_id.clone(),
            JobRecord {
                id: job_id.clone(),
                submission_sequence: submission.map_or(0, |submission| submission.sequence),
                submission_digest: submission
                    .map_or_else(Vec::new, |submission| submission.envelope_sha256.clone()),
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
                credential_generation: None,
                declaration,
                class,
                private_request: Some(private_request),
                query_settings,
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
                slot_reserved: false,
                terminal_reserved: true,
                owner_released: false,
                submission_retired: submission.is_none(),
                channel: match submitted {
                    Submitted::Call(_) => None,
                    Submitted::Channel(channel) => Some(channel),
                },
                channel_open: submission.is_none(),
                terminal_at: None,
                execution_micros: None,
                finalization_micros: None,
            },
        );
        state.queue.push_back(job_id.clone());
        let launches = self.select_launches_locked(state)?;
        Ok(Some((job_id, launches)))
    }

    pub(crate) fn lookup(
        &self,
        request: LookupSubmissionRequest,
    ) -> Result<SubmissionSnapshot, Status> {
        let submission = request
            .submission
            .ok_or_else(|| Status::invalid_argument("submission is required"))?;
        if submission.sequence == 0 || submission.envelope_sha256.len() != 32 {
            return Err(Status::invalid_argument("invalid submission identity"));
        }
        let mut state = self.lock()?;
        self.reap_locked(&mut state, Instant::now());
        if submission.sequence <= state.retirement_watermark {
            return Ok(unseen_snapshot(submission, "retired"));
        }
        let Some(record) = state.submissions.get(&submission.sequence) else {
            return Ok(unseen_snapshot(submission, "unseen"));
        };
        if record.digest != submission.envelope_sha256 {
            self.worker_shutdown.cancel();
            return Err(Status::failed_precondition(
                "submission identity was reused with changed bytes",
            ));
        }
        if record.fenced {
            return Ok(unseen_snapshot(submission, "fenced"));
        }
        let job_id = record
            .job_id
            .as_ref()
            .ok_or_else(|| Status::internal("accepted submission has no Job"))?;
        let job = state
            .jobs
            .get(job_id)
            .ok_or_else(|| Status::not_found("Job was retired"))?;
        Ok(job.snapshot(&self.context))
    }

    pub(crate) fn poll(&self, request: PollJobsRequest) -> Result<PollJobsReply, Status> {
        if request.jobs.len() > MAX_POLL_JOBS {
            return Err(Status::resource_exhausted("poll page is too large"));
        }
        let mut state = self.lock()?;
        self.reap_locked(&mut state, Instant::now());
        let jobs = request
            .jobs
            .iter()
            .filter_map(|reference| reference.job_id.as_deref())
            .filter_map(|job_id| state.jobs.get(job_id))
            .map(|job| job.snapshot(&self.context))
            .collect();
        prisena_format_plugin_contract::bound_poll_diagnostics(PollJobsReply { jobs })
    }

    pub(crate) fn retire(&self, request: RetireSubmissionsRequest) -> Result<ControlAck, Status> {
        let mut state = self.lock()?;
        if request.contiguous_through < state.retirement_watermark {
            return Err(Status::failed_precondition(
                "submission retirement watermark moved backwards",
            ));
        }
        state.retirement_watermark = request.contiguous_through;
        let retired = state
            .submissions
            .range(..=request.contiguous_through)
            .map(|(sequence, record)| (*sequence, record.job_id.clone()))
            .collect::<Vec<_>>();
        for (sequence, job_id) in retired {
            state.submissions.remove(&sequence);
            if let Some(job_id) = job_id
                && let Some(job) = state.jobs.get_mut(&job_id)
            {
                job.submission_retired = true;
            }
        }
        let watermark = state.retirement_watermark;
        state.owner_fences.retain(|_, through| *through > watermark);
        state
            .window_fences
            .retain(|_, through| *through > watermark);
        self.collect_releasable_locked(&mut state);
        Ok(ack(
            AckDisposition::Retired,
            request.contiguous_through.to_string(),
        ))
    }

    pub(crate) fn cancel(
        self: &Arc<Self>,
        request: CancelJobRequest,
    ) -> Result<ControlAck, Status> {
        required_id(&request.cancellation_nonce, "cancellation nonce")?;
        let launches = {
            let mut state = self.lock()?;
            self.reap_locked(&mut state, Instant::now());
            if let Some(submission) = request.submission.as_ref() {
                if submission.sequence == 0 || submission.envelope_sha256.len() != 32 {
                    return Err(Status::invalid_argument("invalid submission identity"));
                }
                if let Some(record) = state.submissions.get(&submission.sequence)
                    && record.digest != submission.envelope_sha256
                {
                    self.worker_shutdown.cancel();
                    return Err(Status::failed_precondition(
                        "cancel reused a submission identity with changed bytes",
                    ));
                }
            }
            let requested_job_id = request.job.as_ref().and_then(|job| job.job_id.clone());
            let submitted_job_id = request.submission.as_ref().and_then(|submission| {
                state
                    .submissions
                    .get(&submission.sequence)
                    .and_then(|record| record.job_id.clone())
            });
            if let (Some(requested), Some(submitted)) =
                (requested_job_id.as_ref(), submitted_job_id.as_ref())
                && requested != submitted
            {
                return Err(Status::failed_precondition(
                    "cancel Job and submission do not match",
                ));
            }
            let job_id = requested_job_id.or(submitted_job_id);
            let Some(job_id) = job_id else {
                let submission = request.submission.ok_or_else(|| {
                    Status::invalid_argument("submission or Job is required for cancel")
                })?;
                if submission.sequence <= state.retirement_watermark {
                    return Ok(ack(AckDisposition::AlreadyApplied, "retired"));
                }
                if state
                    .submissions
                    .len()
                    .saturating_add(state.owner_fences.len())
                    .saturating_add(state.window_fences.len())
                    >= state.policy.unretired_submissions
                {
                    self.worker_shutdown.cancel();
                    return Err(Status::unavailable(
                        "cancel fence could not enter the unretired window",
                    ));
                }
                if submission.envelope_sha256.len() != 32 {
                    return Err(Status::invalid_argument("invalid submission identity"));
                }
                state.submissions.insert(
                    submission.sequence,
                    SubmissionRecord {
                        digest: submission.envelope_sha256,
                        job_id: None,
                        fenced: true,
                    },
                );
                return Ok(ack(AckDisposition::Fenced, "submission"));
            };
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
            job.cancellation.cancel();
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
    ) -> Result<Arc<Vec<u8>>, Status> {
        let policy = {
            let state = self.lock()?;
            AcceptedCallPolicy {
                document_revision: state.admission_revision,
                values: state.managed_settings.call_policy(),
            }
        };
        self.result_reference_with_accepted_policy(reference, policy)
    }

    pub(crate) fn result_reference_with_policy(
        &self,
        reference: &ResultReference,
        policy: Option<&CallPolicySnapshot>,
    ) -> Result<Arc<Vec<u8>>, Status> {
        self.result_reference_with_accepted_policy(reference, validate_call_policy(policy)?)
    }

    fn result_reference_with_accepted_policy(
        &self,
        reference: &ResultReference,
        policy: AcceptedCallPolicy,
    ) -> Result<Arc<Vec<u8>>, Status> {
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
        if result.transfers == 0 {
            result.receipt_deadline = None;
            result.transfer_completed = false;
        }
        result.transfers = result
            .transfers
            .checked_add(1)
            .ok_or_else(|| Status::resource_exhausted("result transfer count overflow"))?;
        result
            .bytes
            .as_ref()
            .map(Arc::clone)
            .ok_or_else(|| Status::failed_precondition("result bytes were released"))
    }

    pub(crate) fn finish_result_transfer(&self, job_id: &str, result_id: &str, completed: bool) {
        if let Ok(mut state) = self.state.lock() {
            let mut released = 0;
            let mut terminal_released = false;
            if let Some(job) = state.jobs.get_mut(job_id)
                && let Some(result) = job.result.as_mut()
                && result.result_id == result_id
            {
                result.transfer_completed |= completed;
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
                if result.transfers == 0
                    && matches!(
                        job.result_disposition,
                        ResultDisposition::Claimed
                            | ResultDisposition::Discarded
                            | ResultDisposition::Expired
                    )
                {
                    result.bytes = None;
                    released = job.result_reservation;
                    job.result_reservation = 0;
                }
                if result.transfers == 0 && job.owner_released && job.terminal_reserved {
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

    fn install_owner_fence_locked(
        &self,
        state: &mut RuntimeState,
        owner: OwnerKey,
        through: u64,
    ) -> Result<(), Status> {
        if through <= state.retirement_watermark {
            return Ok(());
        }
        if !state.owner_fences.contains_key(&owner)
            && unretired_identity_count(state) >= state.policy.unretired_submissions
        {
            self.worker_shutdown.cancel();
            return Err(Status::unavailable(
                "owner fence could not enter the unretired window",
            ));
        }
        state
            .owner_fences
            .entry(owner)
            .and_modify(|current| *current = (*current).max(through))
            .or_insert(through);
        Ok(())
    }

    fn install_window_fence_locked(
        &self,
        state: &mut RuntimeState,
        window_id: String,
        through: u64,
    ) -> Result<(), Status> {
        if through <= state.retirement_watermark {
            return Ok(());
        }
        if !state.window_fences.contains_key(&window_id)
            && unretired_identity_count(state) >= state.policy.unretired_submissions
        {
            self.worker_shutdown.cancel();
            return Err(Status::unavailable(
                "window fence could not enter the unretired window",
            ));
        }
        state
            .window_fences
            .entry(window_id)
            .and_modify(|current| *current = (*current).max(through))
            .or_insert(through);
        Ok(())
    }

    fn release_jobs_locked(
        self: &Arc<Self>,
        state: &mut RuntimeState,
        jobs: Vec<String>,
    ) -> Result<(Vec<ExecutionLaunch>, bool), Status> {
        let mut orphan_released = false;
        for job_id in jobs {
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
        submission_fence_through: u64,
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
            if state
                .session_owners
                .get(&session_id)
                .is_none_or(|session| session.window_id != owner_key.window_id)
            {
                return Ok(ack(AckDisposition::NotFound, "session"));
            }
            self.install_owner_fence_locked(
                &mut state,
                owner_key.clone(),
                submission_fence_through,
            )?;
            if let Some(session) = state.session_owners.remove(&session_id) {
                session.source.release();
            }
            let jobs = state
                .jobs
                .values()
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
        submission_fence_through: u64,
    ) -> Result<ControlAck, Status> {
        let owner_key = OwnerKey::parse(&owner)?;
        let launches = {
            let mut state = self.lock()?;
            if state.shutting_down {
                return Err(Status::unavailable("Worker is shutting down"));
            }
            let process_release = owner_key.kind == OwnerKind::Process;
            if process_release {
                self.install_window_fence_locked(
                    &mut state,
                    owner_key.window_id.clone(),
                    submission_fence_through,
                )?;
                state.session_owners.retain(|_, session| {
                    let retain = session.window_id != owner_key.window_id;
                    if !retain {
                        session.source.release();
                    }
                    retain
                });
            } else {
                self.install_owner_fence_locked(
                    &mut state,
                    owner_key.clone(),
                    submission_fence_through,
                )?;
                if owner_key.kind == OwnerKind::Session
                    && let Some(session) = state.session_owners.remove(&owner_key.owner_id)
                {
                    session.source.release();
                }
            }
            let jobs = state
                .jobs
                .values()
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
            self.reserve_cleanup_locked(&state)?;
            self.spawn_owner_release_reserved(owner.clone());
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
            for session in state.session_owners.values() {
                if session.source.connection_revision() == Some(revision.as_str()) {
                    session.source.install_revocation();
                }
            }
            let matching = state
                .jobs
                .values()
                .filter(|job| job.connection_revision.as_deref() == Some(revision.as_str()))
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
                        if let Some(result) = job.result.as_mut()
                            && result.transfers == 0
                        {
                            released_result_bytes =
                                released_result_bytes.saturating_add(job.result_reservation);
                            job.result_reservation = 0;
                            result.bytes = None;
                        }
                    }
                    continue;
                }
                let running = matches!(job.state, JobState::Running | JobState::Canceling);
                job.cancellation.cancel();
                job.credential_request = None;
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
                policy
                    .apply_managed_settings(settings)
                    .map_err(|_| Status::invalid_argument("admission policy is unsupported"))?;
                state.policy = policy;
                state.managed_settings = settings;
                state.admission_revision = revision;
                AckDisposition::Accepted
            };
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

    pub(crate) fn project_retained(
        self: &Arc<Self>,
        request: ProjectRetainedRequest,
    ) -> Result<Vec<u8>, Status> {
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
            .filter(|declaration| declaration.class == OperationClassV1::RetainedProjection)
            .cloned()
            .ok_or_else(|| Status::failed_precondition("operation is not a retained projection"))?;
        if (request.staged_input.is_some() && !request.inline_private_json.is_empty())
            || request.inline_private_json.len() > declaration.max_request_bytes as usize
        {
            return Err(Status::invalid_argument("invalid projection request"));
        }
        let private_request = {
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
            if state.retained_projection_active >= state.policy.retained_projection_concurrency {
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
            state.retained_projection_active += 1;
            private_request
        };
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.adapter.project_retained(RetainedProjectionRequest {
                operation_key,
                session_id,
                private_request,
            })
        }))
        .unwrap_or_else(|_| Err(AdapterFailure::new("adapterPanic", "projection")));
        let mut state = self.lock()?;
        state.retained_projection_active = state.retained_projection_active.saturating_sub(1);
        drop(state);
        self.state_changed.notify_waiters();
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
        let cancel_drain = {
            let mut state = match self.state.lock() {
                Ok(state) => state,
                Err(_) => return false,
            };
            state.shutting_down = true;
            for session in state.session_owners.values() {
                session.source.release();
            }
            for job in state.jobs.values() {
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
            let jobs = state
                .jobs
                .values()
                .filter(|job| !job.terminal())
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
                    state.jobs.values().all(JobRecord::terminal)
                        && state.jobs.values().all(|job| {
                            job.result
                                .as_ref()
                                .is_none_or(|result| result.transfers == 0)
                        })
                        && state.staged_transfer_active == 0
                        && state.retained_projection_active == 0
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

    fn select_launches_locked(
        self: &Arc<Self>,
        state: &mut RuntimeState,
    ) -> Result<Vec<ExecutionLaunch>, Status> {
        let mut launches = Vec::new();
        let mut index = 0;
        while index < state.queue.len() {
            let job_id = state.queue[index].clone();
            let Some(job) = state.jobs.get(&job_id) else {
                state.queue.remove(index);
                continue;
            };
            if job.state != JobState::Queued {
                state.queue.remove(index);
                continue;
            }
            if state.active.get(job.class) >= class_limit(&state.policy, job.class) {
                index += 1;
                continue;
            }
            if job.declaration.requires_execution_permit
                && state.active.execution_permits >= state.policy.query_concurrency
            {
                index += 1;
                continue;
            }
            let requires_credentials = job.source.as_ref().is_some_and(|source| source.is_remote());
            state.queue.remove(index);
            state.active.increment(job.class);
            if job.declaration.requires_execution_permit {
                state.active.execution_permits += 1;
            }
            let job = state
                .jobs
                .get_mut(&job_id)
                .ok_or_else(|| Status::internal("queued Job disappeared"))?;
            job.slot_reserved = true;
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

    fn spawn_execution(self: &Arc<Self>, launch: ExecutionLaunch) {
        let runtime = Arc::clone(self);
        let adapter = Arc::clone(&self.adapter);
        let job_id = launch.job.job_id.clone();
        let weak = Arc::downgrade(self);
        let progress_job = job_id.clone();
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
        };
        let execution_timeout = launch.execution_timeout;
        let cancel_drain = launch.cancel_drain;
        let cancellation = launch.cancellation.clone();
        let publication = launch.publication.clone();
        let execution_duration = Arc::new(AtomicU64::new(0));
        let reported_duration = Arc::clone(&execution_duration);
        tokio::spawn(async move {
            let mut task = tokio::task::spawn_blocking(move || {
                let started = Instant::now();
                let outcome = adapter.execute(launch.job, context);
                reported_duration.store(
                    started.elapsed().as_micros().min(u64::MAX as u128) as u64,
                    Ordering::Release,
                );
                outcome
            });
            let outcome = match execution_timeout {
                Some(timeout) => match tokio::time::timeout(timeout, &mut task).await {
                    Ok(Ok(outcome)) => outcome,
                    Ok(Err(_)) => Err(AdapterFailure::new("adapterPanic", "operation")),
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
                                Ok(Ok(outcome)) => outcome,
                                Ok(Err(_)) => Err(AdapterFailure::new("adapterPanic", "operation")),
                                Err(_) => {
                                    runtime.worker_shutdown.cancel();
                                    return;
                                }
                            }
                        } else {
                            cancellation.cancel();
                            match tokio::time::timeout(cancel_drain, &mut task).await {
                                Ok(_) => Err(AdapterFailure::new("executionTimeout", "operation")),
                                Err(_) => {
                                    runtime.worker_shutdown.cancel();
                                    return;
                                }
                            }
                        }
                    }
                },
                None => match task.await {
                    Ok(outcome) => outcome,
                    Err(_) => Err(AdapterFailure::new("adapterPanic", "operation")),
                },
            };
            runtime.finish_execution(&job_id, outcome, execution_duration.load(Ordering::Acquire));
        });
    }

    fn finish_execution(
        self: &Arc<Self>,
        job_id: &str,
        outcome: Result<AdapterResult, AdapterFailure>,
        execution_micros: u64,
    ) {
        let finalization_started = Instant::now();
        let launches = {
            let Ok(mut state) = self.state.lock() else {
                self.worker_shutdown.cancel();
                return;
            };
            if let Some(job) = state.jobs.get_mut(job_id) {
                job.execution_micros = (execution_micros > 0).then_some(execution_micros);
            }
            let canceled = state
                .jobs
                .get(job_id)
                .is_some_and(|job| job.state == JobState::Canceling);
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
                        if self.reserve_cleanup_locked(&state).is_ok() {
                            self.spawn_session_release_reserved(session_id.clone());
                        }
                    } else {
                        self.worker_shutdown.cancel();
                    }
                }
                self.finish_canceled_locked(&mut state, job_id);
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
                    });
                let outcome = if let Some(failure) = source_failure {
                    if let Ok(result) = &outcome
                        && let Some(session_id) = &result.published_session_id
                    {
                        let is_unambiguous_open = state
                            .jobs
                            .get(job_id)
                            .is_some_and(|job| job.class == ScheduleClass::Open)
                            && !state.session_owners.contains_key(session_id);
                        if is_unambiguous_open {
                            if self.reserve_cleanup_locked(&state).is_ok() {
                                self.spawn_session_release_reserved(session_id.clone());
                            }
                        } else {
                            self.worker_shutdown.cancel();
                        }
                    }
                    Err(failure)
                } else {
                    outcome
                };
                match outcome {
                    Ok(result) => self.finish_success_locked(&mut state, job_id, result),
                    Err(failure) => self.finish_failure_locked(&mut state, job_id, failure),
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
            self.select_launches_locked(&mut state).unwrap_or_else(|_| {
                self.worker_shutdown.cancel();
                Vec::new()
            })
        };
        self.spawn_launches(launches);
        self.state_changed.notify_waiters();
    }

    fn finish_success_locked(&self, state: &mut RuntimeState, job_id: &str, result: AdapterResult) {
        release_running_resources(state, job_id);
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
                job.output_authority.clone(),
                job.publication.clone(),
            )
        };
        let AdapterResult {
            private_result,
            published_session_id,
            query_run,
            generation_result,
        } = result;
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
            (ScheduleClass::Query, Some(envelope)) => {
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
                if validate_query_run_envelope_v1(
                    &envelope,
                    query,
                    &declaration.operation_key,
                    &declaration.function_id,
                    &worker_group_id,
                    &process_epoch,
                    &target_kind,
                )
                .is_err()
                    || envelope.job_policy_revision != job_policy_revision
                    || envelope.job_policy != job_policy
                    || envelope.admission_policy_revision != admission_policy_revision
                    || query_settings.as_ref() != Some(&envelope.settings)
                    || envelope.result_coverage.result_payload_bytes != private_result.len() as u64
                    || envelope.result_coverage.result_payload_limit_bytes != result_payload_limit
                {
                    self.worker_shutdown.cancel();
                    self.finish_failure_locked(
                        state,
                        job_id,
                        AdapterFailure::new("invalidQueryRunEnvelope", "query"),
                    );
                    return;
                }
                match serde_json::to_vec(&envelope) {
                    Ok(bytes) => Some(bytes),
                    Err(_) => {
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
        let generation_result_envelope_json = match (class, generation_result) {
            (ScheduleClass::Generate, Some(envelope)) => {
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
                match serde_json::to_vec(&envelope) {
                    Ok(bytes) => Some(bytes),
                    Err(_) => {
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
                && self.reserve_cleanup_locked(state).is_ok()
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
        let object_sha256 = Sha256::digest(&private_result).to_vec();
        let result_id = format!("result-{}", job.id);
        job.state = JobState::Succeeded;
        job.result_disposition = ResultDisposition::Available;
        job.result = Some(ResultData {
            result_id,
            encoded_bytes: private_result.len() as u64,
            bytes: Some(Arc::new(private_result)),
            object_sha256,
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
            receipt_reconcile_deadline: None,
        });
        job.terminal_at = Some(Instant::now());
    }

    fn reserve_cleanup_locked(&self, state: &RuntimeState) -> Result<(), Status> {
        if state.shutting_down {
            return Err(Status::unavailable("Worker is shutting down"));
        }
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

    fn finish_failure_locked(
        &self,
        state: &mut RuntimeState,
        job_id: &str,
        failure: AdapterFailure,
    ) {
        release_running_resources(state, job_id);
        let Some(job) = state.jobs.get_mut(job_id) else {
            return;
        };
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
        release_running_resources(state, job_id);
        let Some(job) = state.jobs.get_mut(job_id) else {
            return;
        };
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
                            flush_after = Some(PROGRESS_INTERVAL - now.duration_since(last));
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
            job.cancellation.cancel();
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
            if let Some(result) = job.result.as_mut()
                && result.transfers == 0
            {
                result.bytes = None;
                released = job.result_reservation;
                job.result_reservation = 0;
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
            if self.reserve_cleanup_locked(state).is_ok() {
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
        let now = Instant::now();
        self.reap_locked(&mut state, now);
        let receipt_allowance = call_policy
            .values
            .control_timeout_seconds
            .checked_add(call_policy.values.transfer_timeout_seconds)
            .map(Duration::from_secs)
            .ok_or_else(|| Status::invalid_argument("Call policy allowance overflows"))?;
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
            if let Some(result) = job.result.as_mut() {
                result
                    .receipt_reconcile_deadline
                    .get_or_insert(now + receipt_allowance);
            }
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
                let reservation = job.result_reservation;
                if let Some(result) = job.result.as_mut() {
                    result.bytes = None;
                }
                job.result_reservation = 0;
                reservation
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
                staged.expires_at <= now && matches!(staged.state, StagedInputState::Ready(_))
            })
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in expired_staged {
            if let Some(staged) = state.staged_inputs.remove(&id) {
                state.queued_parameter_bytes =
                    state.queued_parameter_bytes.saturating_sub(staged.total);
            }
        }
        let receipt_allowance = state.policy.result_transfer_allowance;
        let mut expired_results = Vec::new();
        let mut terminal_releases = 0_usize;
        for job in state.jobs.values_mut() {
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
                if let Some(result) = job.result.as_mut() {
                    result
                        .receipt_reconcile_deadline
                        .get_or_insert(now + receipt_allowance);
                }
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
                    let reservation = job.result_reservation;
                    if let Some(result) = job.result.as_mut() {
                        result.bytes = None;
                    }
                    job.result_reservation = 0;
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
        let now = Instant::now();
        let removable = state
            .jobs
            .iter()
            .filter(|(_, job)| {
                job.submission_retired
                    && !job.channel_open
                    && job.terminal()
                    && job.result.as_ref().is_none_or(|result| {
                        result.bytes.is_none()
                            && result
                                .receipt_reconcile_deadline
                                .is_none_or(|deadline| deadline <= now)
                    })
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
        ResourceReport {
            policy_revision: Some(revision),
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
                    "unretired-identities",
                    unretired_identity_count(state) as u64,
                    0,
                    state.policy.unretired_submissions as u64,
                ),
                resource_usage(
                    "worker",
                    "retained-projections",
                    u64::from(state.retained_projection_active),
                    0,
                    u64::from(state.policy.retained_projection_concurrency),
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

fn unretired_identity_count(state: &RuntimeState) -> usize {
    state
        .submissions
        .len()
        .saturating_add(state.owner_fences.len())
        .saturating_add(state.window_fences.len())
}

fn result_reference_matches(result: &ResultData, reference: &ResultReference) -> bool {
    reference.encoded_bytes == result.encoded_bytes
        && reference.object_sha256 == result.object_sha256
        && reference
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.as_deref())
            == result.published_session_id.as_deref()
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
    let private_request = job
        .private_request
        .take()
        .ok_or_else(|| Status::internal("Job parameters were already consumed"))?;
    state.queued_parameter_bytes = state
        .queued_parameter_bytes
        .saturating_sub(job.parameter_bytes);
    job.parameter_bytes = 0;
    Ok(ExecutionLaunch {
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
    })
}

fn source_allowed_for_declaration(
    source: &AdapterSourceAuthority,
    declaration: &OperationDeclarationV1,
) -> bool {
    if source.is_remote() {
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

fn release_running_resources(state: &mut RuntimeState, job_id: &str) {
    let Some(job) = state.jobs.get_mut(job_id) else {
        return;
    };
    if job.slot_reserved {
        state.active.decrement(job.class);
        if job.declaration.requires_execution_permit {
            state.active.execution_permits = state.active.execution_permits.saturating_sub(1);
        }
        job.slot_reserved = false;
    }
    if job.parameter_bytes > 0 {
        state.queued_parameter_bytes = state
            .queued_parameter_bytes
            .saturating_sub(job.parameter_bytes);
        job.parameter_bytes = 0;
        job.private_request = None;
    }
    job.credential_request = None;
    job.credential = None;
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

fn unseen_snapshot(submission: SubmissionReference, reason: &str) -> SubmissionSnapshot {
    SubmissionSnapshot {
        submission: Some(submission),
        job: None,
        state: JobState::Unspecified as i32,
        result_disposition: ResultDisposition::Unspecified as i32,
        progress: None,
        failure: Some(JobFailure {
            code: Some(reason.into()),
            subject: Some("submission".into()),
            ..Default::default()
        }),
        result: None,
        credential_request: None,
        job_policy_revision: None,
        admission_policy_revision: None,
        generation_output_disposition: GenerationOutputDisposition::Unspecified as i32,
        worker_timing: None,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        GenerationExecution, GenerationOutputIdentity, GenerationPlan, GenerationStaging,
        GenerationWrittenOutput, execute_generation_job,
    };
    use prisena_format_plugin_contract::grpc_wire::{
        AwsRegionalEndpoint, ConnectionDefaultRegion, CredentialMaterial, DelegatedOutputAuthority,
        LocalSourceAuthority, LocalSourceForm, PollJobsRequest, RemoteAddressing, RemoteEndpoint,
        RemoteRegionBinding, RemoteSelectionKind, RemoteSourceAuthority, RemoteTransportSecurity,
        SourceAuthority, SubmissionReference, remote_endpoint, remote_region_binding,
        source_authority,
    };
    use prisena_format_plugin_contract::{
        InspectionTargetKindV1, InspectionTargetShapeV1, PlatformIdentity,
        QUERY_RUN_ENVELOPE_SCHEMA_V1, QueryEngineBindingV1, QueryEngineVersionV1,
        QueryEvidenceAvailabilityV1, QueryEvidenceOutcomeV1, QueryExecutionLocusV1,
        QueryProfileIdentityV1, QueryResultCoverageV1, QueryRunEnvelopeV1, QueryTargetBindingV1,
        QueryWorkerBindingV1, Sha256Digest, default_query_settings_v1,
        lifecycle_test_operation_catalog_v1,
    };
    use std::os::{unix::ffi::OsStrExt, unix::fs::MetadataExt};
    use std::path::Path;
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

    struct TestAdapter {
        released: AtomicBool,
        ignore_cancel: AtomicBool,
        executions: AtomicUsize,
        last_result_payload_bytes: AtomicU64,
        released_sessions: Mutex<Vec<String>>,
        revoked_revisions: Mutex<Vec<String>>,
        cleanup_delay_millis: AtomicUsize,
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
            })
        }

        fn release(&self) {
            self.released.store(true, Ordering::Release);
        }
    }

    impl FormatWorkerAdapter for TestAdapter {
        fn execute(
            &self,
            job: AdapterJob,
            context: JobExecutionContext,
        ) -> Result<AdapterResult, AdapterFailure> {
            self.executions.fetch_add(1, Ordering::Relaxed);
            self.last_result_payload_bytes
                .store(job.result_policy.payload_bytes, Ordering::Release);
            context.report_progress("running", 1, Some(2));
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
                let plan = GenerationPlan {
                    outputs: vec![GenerationOutputIdentity {
                        output_key: "region-parquet".into(),
                        table: "region".into(),
                        format: "parquet".into(),
                        target_kind: InspectionTargetKindV1::from_static("parquetFile"),
                        target_shape: InspectionTargetShapeV1::File,
                        relative_output_path: "parquet/region.parquet".into(),
                        relative_open_path: "parquet/region.parquet".into(),
                    }],
                };
                return execute_generation_job(
                    &job,
                    &context,
                    plan,
                    &move |_: &GenerationPlan,
                           staging: &GenerationStaging<'_>,
                           context: &JobExecutionContext| {
                        context.check_cancelled()?;
                        std::io::Write::write_all(
                            &mut staging.create_file("parquet/region.parquet")?,
                            b"fake",
                        )
                        .map_err(|_| AdapterFailure::new("writeFailed", "output"))?;
                        Ok(GenerationExecution {
                            private_result: private_result.clone(),
                            outputs: vec![GenerationWrittenOutput {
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
                        })
                    },
                );
            }
            let published_session_id =
                (job.operation_key == "lifecycle.open").then(|| format!("session-{}", job.job_id));
            let query_run = if job.operation_key == "lifecycle.query" {
                match job.private_request.as_slice() {
                    b"missing-query-envelope" => None,
                    b"mismatched-query-envelope" => {
                        let mut run = test_query_run(&job);
                        run.worker.worker_group_id = "forged.worker".into();
                        Some(run)
                    }
                    _ => Some(test_query_run(&job)),
                }
            } else {
                None
            };
            Ok(AdapterResult {
                private_result: job.private_request,
                published_session_id,
                query_run,
                generation_result: None,
            })
        }

        fn project_retained(
            &self,
            request: RetainedProjectionRequest,
        ) -> Result<AdapterResult, AdapterFailure> {
            if request.private_request == b"block-projection" {
                while !self.released.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            Ok(AdapterResult {
                private_result: request.private_request,
                published_session_id: None,
                query_run: None,
                generation_result: None,
            })
        }

        fn release_session(&self, session_id: &str) {
            std::thread::sleep(Duration::from_millis(
                self.cleanup_delay_millis.load(Ordering::Acquire) as u64,
            ));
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

    fn test_query_run(job: &AdapterJob) -> QueryRunEnvelopeV1 {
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
            settings: job
                .query_settings
                .clone()
                .expect("Query jobs carry their frozen settings"),
            result_coverage: QueryResultCoverageV1 {
                total_rows: 0,
                retained_rows: 0,
                total_batches: 0,
                retained_batch_summaries: 0,
                total_cells: 0,
                retained_cells: 0,
                total_plan_artifacts: 0,
                retained_plan_artifacts: 0,
                cell_character_limit: job.result_policy.cell_characters,
                result_payload_bytes: job.private_request.len() as u64,
                result_payload_limit_bytes: job.result_policy.payload_bytes,
                complete_execution: true,
            },
            evidence: declaration
                .evidence
                .iter()
                .map(|item| QueryEvidenceOutcomeV1 {
                    kind: item.kind,
                    profile: item.profile.clone(),
                    execution_binding: item.execution_binding,
                    availability: QueryEvidenceAvailabilityV1::Available,
                    reason: None,
                })
                .collect(),
        }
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
        let catalog = catalog();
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
        let mut request = SubmitJobRequest {
            context: None,
            submission: Some(SubmissionReference {
                sequence,
                envelope_sha256: Vec::new(),
            }),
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
                    })),
                }
            }),
            query_settings_json: declaration
                .query
                .as_ref()
                .map(default_query_settings_v1)
                .map(|settings| serde_json::to_vec(&settings).unwrap()),
            output_authority,
        };
        request.submission.as_mut().unwrap().envelope_sha256 = submission_envelope_sha256(&request);
        request
    }

    fn generation_output_authority(
        owner: &OwnerReference,
        operation_key: &str,
        function_id: &str,
    ) -> DelegatedOutputAuthority {
        static DIRECTORY: OnceLock<tempfile::TempDir> = OnceLock::new();
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let directory = DIRECTORY.get_or_init(|| tempfile::tempdir().unwrap());
        let parent = directory.path().canonicalize().unwrap();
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
        request.submission.as_mut().unwrap().envelope_sha256.clear();
        request.submission.as_mut().unwrap().envelope_sha256 = submission_envelope_sha256(&request);
        request
    }

    fn job_id(reply: &SubmitJobReply) -> String {
        reply.job.as_ref().unwrap().job_id.clone().unwrap()
    }

    async fn wait_for_state(runtime: &JobRuntime, job_id: &str, expected: JobState) {
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let reply = runtime
                    .poll(PollJobsRequest {
                        context: None,
                        jobs: vec![JobReference {
                            job_id: Some(job_id.into()),
                        }],
                    })
                    .unwrap();
                if reply
                    .jobs
                    .first()
                    .and_then(|job| JobState::try_from(job.state).ok())
                    == Some(expected)
                {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
    }

    async fn open_session(
        runtime: &Arc<JobRuntime>,
        catalog: &OperationCatalogV1,
        sequence: u64,
        window_id: &str,
    ) -> String {
        let reply = runtime
            .submit(request(
                catalog,
                sequence,
                "lifecycle.open",
                owner(OwnerKind::Open, window_id, &format!("open-{sequence}")),
                None,
                b"open",
            ))
            .unwrap();
        let id = job_id(&reply);
        wait_for_state(runtime, &id, JobState::Succeeded).await;
        let result = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference { job_id: Some(id) }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap()
            .result
            .unwrap();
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
    async fn duplicate_submit_reuses_one_job_and_changed_bytes_fail_the_epoch() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let request = request(
            &catalog,
            1,
            "lifecycle.open",
            owner(OwnerKind::Open, "window-1", "open-1"),
            None,
            b"echo",
        );
        let first = runtime.submit(request.clone()).unwrap();
        let duplicate = runtime.submit(request.clone()).unwrap();
        assert_eq!(
            SubmissionDisposition::try_from(first.disposition).unwrap(),
            SubmissionDisposition::Accepted
        );
        assert_eq!(
            SubmissionDisposition::try_from(duplicate.disposition).unwrap(),
            SubmissionDisposition::Duplicate
        );
        assert_eq!(job_id(&first), job_id(&duplicate));
        let snapshot = runtime
            .lookup(LookupSubmissionRequest {
                context: None,
                submission: request.submission.clone(),
            })
            .unwrap();
        assert_eq!(snapshot.submission, request.submission);

        let mut changed = request;
        changed.inline_private_json = b"changed".to_vec();
        changed.submission.as_mut().unwrap().envelope_sha256 = submission_envelope_sha256(&changed);
        assert_eq!(
            runtime.submit(changed).unwrap_err().code(),
            tonic::Code::FailedPrecondition
        );
        assert!(shutdown.is_cancelled());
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
        missing.submission.as_mut().unwrap().envelope_sha256 = submission_envelope_sha256(&missing);
        assert_eq!(
            runtime.submit(missing).unwrap_err().code(),
            tonic::Code::FailedPrecondition
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn query_success_requires_one_exactly_correlated_run_envelope() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), adapter);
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
            let reply = runtime
                .submit(request(
                    &catalog,
                    sequence,
                    "lifecycle.query",
                    owner(OwnerKind::Session, "window-1", &session_id),
                    Some(&session_id),
                    payload,
                ))
                .unwrap();
            let id = job_id(&reply);
            wait_for_state(&runtime, &id, JobState::Failed).await;
            let snapshot = runtime
                .poll(PollJobsRequest {
                    context: None,
                    jobs: vec![JobReference { job_id: Some(id) }],
                })
                .unwrap()
                .jobs
                .pop()
                .unwrap();
            assert_eq!(
                snapshot.failure.and_then(|failure| failure.code).as_deref(),
                Some(expected_code)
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
            submit.submission.as_mut().unwrap().envelope_sha256 =
                submission_envelope_sha256(&submit);
            submit
        };

        let query = runtime
            .submit(narrow(request(
                &catalog,
                2,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-1", &session_id),
                Some(&session_id),
                b"echo",
            )))
            .unwrap();
        let query = job_id(&query);
        // The adapter and its Run envelope both see the narrowed allowance.
        wait_for_state(&runtime, &query, JobState::Succeeded).await;
        assert_eq!(
            adapter.last_result_payload_bytes.load(Ordering::Acquire),
            MIB
        );

        let open = runtime
            .submit(narrow(request(
                &catalog,
                3,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-2", "open-2"),
                None,
                b"block",
            )))
            .unwrap();
        let open = job_id(&open);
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
        let first = runtime
            .submit(request(
                &catalog,
                3,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-1", &first_session),
                Some(&first_session),
                b"slow-cancel",
            ))
            .unwrap();
        let first_id = job_id(&first);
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
            runtime.submit(duplicate_session).unwrap_err().code(),
            tonic::Code::AlreadyExists
        );
        let second = runtime
            .submit(request(
                &catalog,
                5,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-2", &second_session),
                Some(&second_session),
                b"echo",
            ))
            .unwrap();
        let second_id = job_id(&second);
        wait_for_state(&runtime, &second_id, JobState::Queued).await;
        runtime
            .cancel(CancelJobRequest {
                context: None,
                submission: None,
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
                        submission: None,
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
        let canceling = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference {
                    job_id: Some(first_id.clone()),
                }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap();
        assert_eq!(
            JobState::try_from(canceling.state).unwrap(),
            JobState::Canceling
        );
        wait_for_state(&runtime, &first_id, JobState::Canceled).await;
        wait_for_state(&runtime, &second_id, JobState::Succeeded).await;
        assert_eq!(adapter.executions.load(Ordering::Acquire), 4);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn canceled_open_releases_a_session_returned_during_drain() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, catalog) =
            runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let reply = runtime
            .submit(request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"publish-after-cancel",
            ))
            .unwrap();
        let id = job_id(&reply);
        let session_id = format!("session-{id}");
        wait_for_state(&runtime, &id, JobState::Running).await;
        runtime
            .cancel(CancelJobRequest {
                context: None,
                submission: None,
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
        open.submission.as_mut().unwrap().envelope_sha256 = submission_envelope_sha256(&open);
        let reply = runtime.submit(open).unwrap();
        let id = job_id(&reply);
        let session_id = format!("session-{id}");
        wait_for_state(&runtime, &id, JobState::AwaitingCredentials).await;
        let readiness = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference {
                    job_id: Some(id.clone()),
                }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap()
            .credential_request
            .unwrap();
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
        let snapshot = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference { job_id: Some(id) }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap();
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
        let first = runtime
            .submit(request(
                &catalog,
                1,
                "lifecycle.generate",
                owner(OwnerKind::Generation, "window-1", "generation-1"),
                None,
                b"block",
            ))
            .unwrap();
        let first_id = job_id(&first);
        wait_for_state(&runtime, &first_id, JobState::Running).await;
        assert_eq!(
            runtime
                .submit(request(
                    &catalog,
                    2,
                    "lifecycle.generate",
                    owner(OwnerKind::Generation, "window-1", "generation-2"),
                    None,
                    b"echo",
                ))
                .unwrap_err()
                .code(),
            tonic::Code::AlreadyExists
        );
        let peer = runtime
            .submit(request(
                &catalog,
                3,
                "lifecycle.generate",
                owner(OwnerKind::Generation, "window-2", "generation-3"),
                None,
                b"echo",
            ))
            .unwrap();
        let peer_id = job_id(&peer);
        wait_for_state(&runtime, &peer_id, JobState::Queued).await;
        adapter.release();
        wait_for_state(&runtime, &first_id, JobState::Succeeded).await;
        wait_for_state(&runtime, &peer_id, JobState::Succeeded).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn logical_preview_shares_the_query_execution_permit() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let session_id = open_session(&runtime, &catalog, 1, "window-1").await;
        let query = runtime
            .submit(request(
                &catalog,
                2,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-1", &session_id),
                Some(&session_id),
                b"block",
            ))
            .unwrap();
        let query_id = job_id(&query);
        wait_for_state(&runtime, &query_id, JobState::Running).await;
        let preview = runtime
            .submit(request(
                &catalog,
                3,
                "lifecycle.logical-preview",
                owner(OwnerKind::Session, "window-1", &session_id),
                Some(&session_id),
                b"echo",
            ))
            .unwrap();
        let preview_id = job_id(&preview);
        wait_for_state(&runtime, &preview_id, JobState::Queued).await;
        adapter.release();
        wait_for_state(&runtime, &query_id, JobState::Succeeded).await;
        wait_for_state(&runtime, &preview_id, JobState::Succeeded).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_channel_job_has_no_submission_identity_and_stays_until_its_channel_lets_go() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let called = job_id(
            &runtime
                .submit(request(
                    &catalog,
                    1,
                    "lifecycle.open",
                    owner(OwnerKind::Open, "window-1", "open-1"),
                    None,
                    b"block",
                ))
                .unwrap(),
        );
        let mut submitted = request(
            &catalog,
            2,
            "lifecycle.open",
            owner(OwnerKind::Open, "window-1", "open-2"),
            None,
            b"block",
        );
        assert_eq!(
            runtime
                .submit_on_channel(7, submitted.clone())
                .unwrap_err()
                .code(),
            tonic::Code::InvalidArgument
        );
        submitted.submission = None;
        let channeled = runtime.submit_on_channel(7, submitted).unwrap();
        // A channel answers for its own Jobs; a gone Job is the runtime's to
        // answer, as a unary call would.
        assert!(runtime.channel_foreign(7, &called).unwrap());
        assert!(!runtime.channel_foreign(7, &channeled).unwrap());
        assert!(runtime.channel_foreign(8, &channeled).unwrap());
        assert!(!runtime.channel_foreign(7, "job-404").unwrap());
        let view =
            |runtime: &JobRuntime| runtime.channel_view([&channeled]).unwrap().0.pop().unwrap();
        assert_eq!(view(&runtime).unwrap().submission, None);
        runtime
            .cancel(CancelJobRequest {
                context: None,
                submission: None,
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
        wait_for_state(&runtime, &called, JobState::Succeeded).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn result_fetch_is_repeatable_and_receipt_is_idempotent() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let reply = runtime
            .submit(request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"result",
            ))
            .unwrap();
        let id = job_id(&reply);
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let snapshot = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference {
                    job_id: Some(id.clone()),
                }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap();
        let result = snapshot.result.unwrap();
        let session_id = result
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.clone())
            .unwrap();
        assert_eq!(
            runtime
                .submit(request(
                    &catalog,
                    2,
                    "lifecycle.query",
                    owner(OwnerKind::Session, "window-1", &session_id),
                    Some(&session_id),
                    b"query",
                ))
                .unwrap_err()
                .code(),
            tonic::Code::FailedPrecondition
        );
        assert_eq!(
            runtime.result_reference(&result).unwrap().as_slice(),
            b"result"
        );
        runtime.finish_result_transfer(&id, result.result_id.as_deref().unwrap(), true);
        assert_eq!(
            runtime.result_reference(&result).unwrap().as_slice(),
            b"result"
        );
        runtime.finish_result_transfer(&id, result.result_id.as_deref().unwrap(), true);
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
            AckDisposition::try_from(runtime.acknowledge_result(result).unwrap().disposition)
                .unwrap(),
            AckDisposition::AlreadyApplied
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn receipt_retry_survives_submission_retirement_and_a_lost_acknowledgement() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let reply = runtime
            .submit(request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"block",
            ))
            .unwrap();
        let id = job_id(&reply);
        wait_for_state(&runtime, &id, JobState::Running).await;
        runtime
            .retire(RetireSubmissionsRequest {
                context: None,
                contiguous_through: 1,
            })
            .unwrap();
        adapter.release();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let result = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference {
                    job_id: Some(id.clone()),
                }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap()
            .result
            .unwrap();
        runtime.result_reference(&result).unwrap();
        runtime.finish_result_transfer(&id, result.result_id.as_deref().unwrap(), true);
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
        assert!(runtime.state.lock().unwrap().jobs.contains_key(&id));
        assert_eq!(
            AckDisposition::try_from(runtime.acknowledge_result(result).unwrap().disposition)
                .unwrap(),
            AckDisposition::AlreadyApplied
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn receipt_reconciliation_records_are_bounded_and_reaped_after_their_deadline() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(
            JobRuntimePolicy {
                unretired_submissions: 1,
                result_transfer_allowance: Duration::from_millis(20),
                ..JobRuntimePolicy::default()
            },
            adapter,
        );
        let reply = runtime
            .submit(request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"first",
            ))
            .unwrap();
        let id = job_id(&reply);
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let result = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference {
                    job_id: Some(id.clone()),
                }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap()
            .result
            .unwrap();
        runtime.result_reference(&result).unwrap();
        runtime.finish_result_transfer(&id, result.result_id.as_deref().unwrap(), true);
        runtime
            .retire(RetireSubmissionsRequest {
                context: None,
                contiguous_through: 1,
            })
            .unwrap();
        runtime.acknowledge_result(result).unwrap();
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
            .receipt_reconcile_deadline = Some(Instant::now() + Duration::from_millis(20));
        assert_eq!(
            runtime
                .submit(request(
                    &catalog,
                    2,
                    "lifecycle.open",
                    owner(OwnerKind::Open, "window-2", "open-2"),
                    None,
                    b"second",
                ))
                .unwrap_err()
                .code(),
            tonic::Code::ResourceExhausted
        );
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(
            SubmissionDisposition::try_from(
                runtime
                    .submit(request(
                        &catalog,
                        2,
                        "lifecycle.open",
                        owner(OwnerKind::Open, "window-2", "open-2"),
                        None,
                        b"second",
                    ))
                    .unwrap()
                    .disposition
            )
            .unwrap(),
            SubmissionDisposition::Accepted
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn discarding_an_open_result_releases_its_orphan_session_once() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), Arc::clone(&adapter));
        let reply = runtime
            .submit(request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"result",
            ))
            .unwrap();
        let id = job_id(&reply);
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let result = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference { job_id: Some(id) }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap()
            .result
            .unwrap();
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
        let reply = runtime
            .submit(request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"result",
            ))
            .unwrap();
        let id = job_id(&reply);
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
        let snapshot = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference { job_id: Some(id) }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap();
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
        let policy = JobRuntimePolicy {
            result_transfer_allowance: Duration::from_millis(100),
            ..JobRuntimePolicy::default()
        };
        let (runtime, _, catalog) = runtime(policy, adapter);
        let reply = runtime
            .submit(request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"result",
            ))
            .unwrap();
        let id = job_id(&reply);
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
        let result = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference {
                    job_id: Some(id.clone()),
                }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap()
            .result
            .unwrap();
        runtime.result_reference(&result).unwrap();
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert_eq!(
            ResultDisposition::try_from(
                runtime
                    .poll(PollJobsRequest {
                        context: None,
                        jobs: vec![JobReference {
                            job_id: Some(id.clone()),
                        }],
                    })
                    .unwrap()
                    .jobs
                    .pop()
                    .unwrap()
                    .result_disposition
            )
            .unwrap(),
            ResultDisposition::Available
        );
        assert_eq!(
            runtime.result_reference(&result).unwrap_err().code(),
            tonic::Code::FailedPrecondition
        );
        runtime.finish_result_transfer(&id, result.result_id.as_deref().unwrap(), true);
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
        let reply = runtime
            .submit(request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-call-policy"),
                None,
                b"result",
            ))
            .unwrap();
        let id = job_id(&reply);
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
        let mut result = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference {
                    job_id: Some(id.clone()),
                }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap()
            .result
            .unwrap();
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
        runtime.finish_result_transfer(&id, result.result_id.as_deref().unwrap(), true);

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

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn retirement_sustains_more_than_4096_submissions_around_one_live_job() {
        let adapter = TestAdapter::new();
        let policy = JobRuntimePolicy {
            unretired_submissions: 8,
            ..JobRuntimePolicy::default()
        };
        let (runtime, _, catalog) = runtime(policy, Arc::clone(&adapter));
        let live = runtime
            .submit(request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"block",
            ))
            .unwrap();
        let live_id = job_id(&live);
        wait_for_state(&runtime, &live_id, JobState::Running).await;
        runtime
            .retire(RetireSubmissionsRequest {
                context: None,
                contiguous_through: 1,
            })
            .unwrap();
        for sequence in 2..=5_000 {
            let reference = SubmissionReference {
                sequence,
                envelope_sha256: vec![sequence as u8; 32],
            };
            runtime
                .cancel(CancelJobRequest {
                    context: None,
                    submission: Some(reference),
                    job: None,
                    cancellation_nonce: Some(format!("cancel-{sequence}")),
                })
                .unwrap();
            runtime
                .retire(RetireSubmissionsRequest {
                    context: None,
                    contiguous_through: sequence,
                })
                .unwrap();
        }
        wait_for_state(&runtime, &live_id, JobState::Running).await;
        adapter.release();
        wait_for_state(&runtime, &live_id, JobState::Succeeded).await;
    }

    #[test]
    fn poll_page_and_diagnostic_text_bounds_are_exact() {
        let adapter = TestAdapter::new();
        let (runtime, _, _) = runtime(JobRuntimePolicy::default(), adapter);
        let mut jobs = (0..MAX_POLL_JOBS)
            .map(|index| JobReference {
                job_id: Some(format!("job-{index}")),
            })
            .collect::<Vec<_>>();
        assert!(
            runtime
                .poll(PollJobsRequest {
                    context: None,
                    jobs: jobs.clone(),
                })
                .is_ok()
        );
        jobs.push(JobReference {
            job_id: Some("job-overflow".into()),
        });
        assert_eq!(
            runtime
                .poll(PollJobsRequest {
                    context: None,
                    jobs,
                })
                .unwrap_err()
                .code(),
            tonic::Code::ResourceExhausted
        );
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
        runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: Vec::new(),
            })
            .unwrap();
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
        runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: Vec::new(),
            })
            .unwrap();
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
    async fn owner_release_fences_only_the_bounded_unretired_submission_range() {
        let adapter = TestAdapter::new();
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), adapter);
        let released_owner = owner(OwnerKind::Open, "window-1", "open-released");
        runtime
            .release_owner(released_owner.clone(), 5_000)
            .unwrap();
        assert_eq!(runtime.state.lock().unwrap().owner_fences.len(), 1);
        assert_eq!(
            SubmissionDisposition::try_from(
                runtime
                    .submit(request(
                        &catalog,
                        4_000,
                        "lifecycle.open",
                        released_owner.clone(),
                        None,
                        b"old",
                    ))
                    .unwrap()
                    .disposition
            )
            .unwrap(),
            SubmissionDisposition::Fenced
        );
        runtime
            .retire(RetireSubmissionsRequest {
                context: None,
                contiguous_through: 5_000,
            })
            .unwrap();
        assert!(runtime.state.lock().unwrap().owner_fences.is_empty());
        assert_eq!(
            SubmissionDisposition::try_from(
                runtime
                    .submit(request(
                        &catalog,
                        5_001,
                        "lifecycle.open",
                        released_owner,
                        None,
                        b"new",
                    ))
                    .unwrap()
                    .disposition
            )
            .unwrap(),
            SubmissionDisposition::Accepted
        );
    }

    #[test]
    fn cancel_fence_capacity_failure_fails_the_worker_epoch() {
        let adapter = TestAdapter::new();
        let (runtime, shutdown, _) = runtime(
            JobRuntimePolicy {
                unretired_submissions: 1,
                ..JobRuntimePolicy::default()
            },
            adapter,
        );
        runtime
            .cancel(CancelJobRequest {
                context: None,
                submission: Some(SubmissionReference {
                    sequence: 1,
                    envelope_sha256: vec![1; 32],
                }),
                job: None,
                cancellation_nonce: Some("cancel-1".into()),
            })
            .unwrap();
        assert_eq!(
            runtime
                .cancel(CancelJobRequest {
                    context: None,
                    submission: Some(SubmissionReference {
                        sequence: 2,
                        envelope_sha256: vec![2; 32],
                    }),
                    job: None,
                    cancellation_nonce: Some("cancel-2".into()),
                })
                .unwrap_err()
                .code(),
            tonic::Code::Unavailable
        );
        assert!(shutdown.is_cancelled());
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
        remote_request.submission.as_mut().unwrap().envelope_sha256 =
            submission_envelope_sha256(&remote_request);
        let reply = runtime.submit(remote_request).unwrap();
        let id = job_id(&reply);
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
        competitor.submission.as_mut().unwrap().envelope_sha256 =
            submission_envelope_sha256(&competitor);
        let competitor_id = job_id(&runtime.submit(competitor).unwrap());
        wait_for_state(&runtime, &competitor_id, JobState::Queued).await;
        let snapshot = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference {
                    job_id: Some(id.clone()),
                }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap();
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
            request.submission.as_mut().unwrap().envelope_sha256 =
                submission_envelope_sha256(&request);
            job_id(&runtime.submit(request).unwrap())
        };
        let first_id = submit_remote(1, "revision-1");
        let second_id = submit_remote(2, "revision-2");
        wait_for_state(&runtime, &first_id, JobState::AwaitingCredentials).await;
        wait_for_state(&runtime, &second_id, JobState::AwaitingCredentials).await;
        let readiness = |job_id: &str| {
            runtime
                .poll(PollJobsRequest {
                    context: None,
                    jobs: vec![JobReference {
                        job_id: Some(job_id.into()),
                    }],
                })
                .unwrap()
                .jobs
                .pop()
                .unwrap()
                .credential_request
                .unwrap()
        };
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
    fn fake_clock_separates_attempt_expiry_from_late_completion_fences() {
        let source = AdapterSourceAuthority::decode(
            remote_source("source-clock", "revision-clock"),
            &DescriptorInbox::default(),
        )
        .unwrap();
        let clock = Arc::new(AtomicU64::new(9));
        let observed_clock = Arc::clone(&clock);
        let context = JobExecutionContext {
            cancellation: CancellationToken::new(),
            progress: Arc::new(|_| {}),
            source: Some(source.clone()),
            credential_expiry: Some(10),
            unix_clock: Arc::new(move || observed_clock.load(Ordering::Acquire)),
            publication: None,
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
        remote_request.submission.as_mut().unwrap().envelope_sha256 =
            submission_envelope_sha256(&remote_request);
        let remote_id = job_id(&runtime.submit(remote_request).unwrap());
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
        let remote_snapshot = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference {
                    job_id: Some(remote_id),
                }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap();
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
        fenced.submission.as_mut().unwrap().envelope_sha256 = submission_envelope_sha256(&fenced);
        assert_eq!(
            runtime.submit(fenced).unwrap_err().code(),
            tonic::Code::PermissionDenied
        );

        let local = runtime
            .submit(request(
                &catalog,
                3,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-3", "open-local"),
                None,
                b"local",
            ))
            .unwrap();
        wait_for_state(&runtime, &job_id(&local), JobState::Succeeded).await;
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
        let first = runtime
            .submit(request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"block",
            ))
            .unwrap();
        wait_for_state(&runtime, &job_id(&first), JobState::Running).await;
        assert_eq!(
            runtime
                .submit(request(
                    &catalog,
                    2,
                    "lifecycle.open",
                    owner(OwnerKind::Open, "window-2", "open-2"),
                    None,
                    b"echo",
                ))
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

        let reply = runtime
            .submit(request(
                &catalog,
                1,
                "lifecycle.open",
                owner(OwnerKind::Open, "window-1", "open-1"),
                None,
                b"block",
            ))
            .unwrap();
        let id = job_id(&reply);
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
        let reply = runtime
            .submit(with_job_policy(
                request(
                    &catalog,
                    1,
                    "lifecycle.open",
                    owner(OwnerKind::Open, "window-1", "open-1"),
                    None,
                    b"block",
                ),
                accepted_policy,
            ))
            .unwrap();
        let id = job_id(&reply);
        wait_for_state(&runtime, &id, JobState::Running).await;
        let accepted_admission_revision = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference {
                    job_id: Some(id.clone()),
                }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap()
            .admission_policy_revision;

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
        let running = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference {
                    job_id: Some(id.clone()),
                }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap();
        adapter.release();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let completed = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference {
                    job_id: Some(id.clone()),
                }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap();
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
        let reply = runtime
            .submit(with_job_policy(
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
            ))
            .unwrap();
        let id = job_id(&reply);
        wait_for_state(&runtime, &id, JobState::Running).await;
        runtime
            .cancel(CancelJobRequest {
                context: None,
                submission: None,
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
        let query = runtime
            .submit(request(
                &catalog,
                2,
                "lifecycle.query",
                owner(OwnerKind::Session, "window-1", &session_id),
                Some(&session_id),
                b"slow-cancel",
            ))
            .unwrap();
        let query_id = job_id(&query);
        wait_for_state(&runtime, &query_id, JobState::Running).await;
        runtime
            .release_session(
                owner(OwnerKind::Session, "window-1", &session_id),
                SessionReference {
                    session_id: Some(session_id),
                },
                0,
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
                0,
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
        let reply = runtime
            .submit(with_job_policy(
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
            ))
            .unwrap();
        let id = job_id(&reply);
        wait_for_state(&runtime, &id, JobState::Failed).await;
        let snapshot = runtime
            .poll(PollJobsRequest {
                context: None,
                jobs: vec![JobReference { job_id: Some(id) }],
            })
            .unwrap()
            .jobs
            .pop()
            .unwrap();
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
}
