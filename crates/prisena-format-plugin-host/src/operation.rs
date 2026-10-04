use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    future::Future,
    io::{self, IoSlice},
    mem,
    net::Shutdown,
    os::{
        fd::{AsRawFd, BorrowedFd, RawFd},
        unix::ffi::OsStrExt,
        unix::net::{UnixDatagram as StdUnixDatagram, UnixStream as StdUnixStream},
    },
    path::Path,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};

use hyper_util::rt::TokioIo;
use prisena_format_plugin_contract::{
    GENERATION_RESULT_ENVELOPE_SCHEMA_V1, GenerationResultEnvelopeV1, InspectionTargetKindV1,
    MAX_GENERATION_RESULT_ENVELOPE_BYTES, MAX_QUERY_RUN_ENVELOPE_BYTES,
    MAX_QUERY_SETTINGS_SNAPSHOT_BYTES, OperationCatalogV1, OperationClassV1,
    OperationContractIdentity, OperationDeclarationV1, OperationProtocolPolicyV1,
    QUERY_RUN_ENVELOPE_SCHEMA_V1, QueryRunEnvelopeV1, QuerySettingsSnapshotV1, WorkerCallPolicyV1,
    WorkerJobPolicyV1, WorkerJobSettingsV1, WorkerOpenReadPolicyV1, default_query_settings_v1,
    encode_worker_call_policy_v1, encode_worker_job_policy_v1, encode_worker_job_settings_v1,
    grpc::{
        BULK_CHUNK_PAYLOAD_BYTES, BULK_ENCODED_MESSAGE_BYTES, CONTROL_ENCODED_MESSAGE_BYTES,
        HANDSHAKE_TIMEOUT_MILLIS, HTTP2_FLOW_CONTROL_WINDOW_BYTES, MAX_TRANSFER_OBJECT_BYTES,
        TransferValidator, submission_envelope_sha256, valid_wire_id,
    },
    grpc_wire::{
        AckDisposition, ApplyAdmissionPolicyReply, ApplyAdmissionPolicyRequest, CallContext,
        CallPolicySnapshot, CancelJobRequest, ContractIdentity, ControlAck,
        DelegatedOutputAuthority, FetchResultRequest, GenerationOutputDisposition,
        JobPolicySnapshot, JobReference, JobState, Lane, LaneBinding, LaneHelloRequest,
        LookupSubmissionRequest, OwnerKind, OwnerReference, PollJobsReply, PollJobsRequest,
        ProjectRetainedRequest, ReleaseOwnerRequest, ReleaseSessionRequest, ResultDisposition,
        ResultReference, RetireSubmissionsRequest, RevokeConnectionRevisionRequest,
        SessionReference, ShutdownRequest, SourceAuthority, SubmissionDisposition,
        SubmissionReference, SubmissionSnapshot, SubmitJobReply, SubmitJobRequest,
        SupplyCredentialsRequest, TransferChunk, TransferReference, WatchLaneRequest,
        bulk_lane_client::BulkLaneClient, control_lane_client::ControlLaneClient,
    },
    managed_operation_protocol_policy_v1, operation_catalog_sha256, validate_operation_catalog_v1,
    validate_query_settings_v1, validate_worker_job_policy_v1, validate_worker_job_settings_v1,
    worker_job_policy_schema_sha256_v1, worker_policy_revision_v1,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::UnixStream,
    runtime::Runtime,
};
use tokio_stream::iter;
use tokio_util::sync::CancellationToken;
use tonic::{
    Code, Status,
    transport::{Channel, Endpoint},
};
use tower::service_fn;

mod job_channel;

pub use job_channel::HostChannelJob;
use job_channel::JobChannel;

const NONCE_BYTES: usize = 32;
const INLINE_PRIVATE_JSON_BYTES: usize = 32 * 1024;
/// The Host's fixed ceiling on one connection's unretired submissions: a
/// prepared submission enters the connection's ledger and leaves it only when
/// a retirement watermark passes it, so a connection whose ledger is full
/// refuses new dispatches until settled submissions are retired.
pub const MAX_UNRETIRED_SUBMISSIONS: usize = 4_096;
const STAGED_INPUT_TTL: Duration = Duration::from_secs(30);
static NEXT_HOST_SUBMISSION: AtomicU64 = AtomicU64::new(1);

pub struct WorkerConnectionConfig {
    pub operation_contract: OperationContractIdentity,
    pub operation_catalog: OperationCatalogV1,
    pub launch_nonce: String,
    pub process_epoch: String,
    pub connection_epoch: u64,
    pub selected_function_ids: BTreeSet<String>,
    pub policy: OperationProtocolPolicyV1,
    /// This connection's bound on unretired submissions, from 1 to
    /// [`MAX_UNRETIRED_SUBMISSIONS`]; production uses the ceiling itself.
    pub unretired_submissions: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HostJobRequest {
    pub operation_key: String,
    pub owner: OwnerReference,
    pub session_id: Option<String>,
    pub private_request: Vec<u8>,
    pub source_reference: Option<String>,
    pub connection_revision: Option<String>,
    pub source_authority: Option<SourceAuthority>,
    pub output_authority: Option<DelegatedOutputAuthority>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrozenHostJobPolicy {
    document_revision: u64,
    settings: WorkerJobSettingsV1,
    values: WorkerJobPolicyV1,
}

#[derive(Clone, Debug)]
pub struct PreparedHostJob {
    request: SubmitJobRequest,
    retryable_staged_input: Option<Arc<RetryableStagedInput>>,
}

#[derive(Debug)]
struct RetryableStagedInput {
    transfer_id: String,
    bytes: Mutex<Option<Arc<Vec<u8>>>>,
    staged_at: Mutex<Instant>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HostSubmission {
    pub submission: SubmissionReference,
    pub disposition: SubmissionDisposition,
    pub job: Option<JobReference>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HostJobResult {
    pub reference: ResultReference,
    pub private_result: Vec<u8>,
    pub query_run: Option<QueryRunEnvelopeV1>,
    pub generation_result: Option<GenerationResultEnvelopeV1>,
}

impl PreparedHostJob {
    pub fn submission(&self) -> &SubmissionReference {
        self.request
            .submission
            .as_ref()
            .expect("prepared Job has one submission identity")
    }

    pub fn operation_key(&self) -> &str {
        self.request
            .operation_key
            .as_deref()
            .expect("prepared Job has one operation key")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerConnectionError {
    InvalidConfiguration,
    HandshakeTimeout,
    HandshakeMismatch,
    ControlTimeout,
    TransferTimeout,
    InvalidRequest,
    Conflict,
    NotFound,
    FailedPrecondition,
    PermissionDenied,
    CapacityExceeded,
    ProtocolFailure,
    WorkerLost,
}

/// A retained projection can fail in its domain without losing its transport.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RetainedProjectionError {
    Transport(WorkerConnectionError),
    Operation(prisena_format_plugin_contract::OperationFailureV1),
}
impl From<WorkerConnectionError> for RetainedProjectionError {
    fn from(error: WorkerConnectionError) -> Self {
        Self::Transport(error)
    }
}
fn map_projection_status(status: Status) -> RetainedProjectionError {
    match prisena_format_plugin_contract::OperationFailureV1::from_status(&status) {
        Some(Ok(failure)) => RetainedProjectionError::Operation(failure),
        Some(Err(_)) => WorkerConnectionError::ProtocolFailure.into(),
        None => map_bulk_status(status).into(),
    }
}

impl FrozenHostJobPolicy {
    pub fn new(
        document_revision: u64,
        settings: WorkerJobSettingsV1,
        open_read: WorkerOpenReadPolicyV1,
    ) -> Result<Self, WorkerConnectionError> {
        validate_worker_job_settings_v1(&settings)
            .map_err(|_| WorkerConnectionError::InvalidRequest)?;
        let values = settings.job_policy(open_read);
        validate_worker_job_policy_v1(values).map_err(|_| WorkerConnectionError::InvalidRequest)?;
        Ok(Self {
            document_revision,
            settings,
            values,
        })
    }

    pub const fn document_revision(&self) -> u64 {
        self.document_revision
    }

    pub const fn values(&self) -> WorkerJobPolicyV1 {
        self.values
    }
}

#[derive(Clone)]
pub struct WorkerConnection {
    inner: Arc<ConnectionInner>,
}

struct ConnectionInner {
    runtime: Arc<Runtime>,
    control: Mutex<ControlLaneClient<Channel>>,
    bulk: Mutex<BulkLaneClient<Channel>>,
    declarations: BTreeMap<String, OperationDeclarationV1>,
    inspection_target_kinds: Vec<InspectionTargetKindV1>,
    live: AtomicBool,
    closing: AtomicBool,
    control_connector: Arc<ConnectorCounts>,
    bulk_connector: Arc<ConnectorCounts>,
    call_context: CallContext,
    control_abort: Mutex<Option<StdUnixStream>>,
    bulk_abort: Mutex<Option<StdUnixStream>>,
    monitor_stop: CancellationToken,
    next_transfer: AtomicU64,
    retirement_watermark: AtomicU64,
    unretired_submissions: usize,
    submissions: Mutex<BTreeMap<u64, HostSubmissionRecord>>,
    policies: Mutex<HostPolicyState>,
    /// The Host end of the descriptor lane (ADR-0165), once attached.
    descriptors: Mutex<Option<StdUnixDatagram>>,
    /// The connection's Job channel (ADR-0168), once opened.
    job_channel: Mutex<Option<Arc<JobChannel>>>,
    /// Counts what the channel delivered: each pushed snapshot and its end.
    job_changes: Arc<tokio::sync::watch::Sender<u64>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct HostPolicyState {
    settings: WorkerJobSettingsV1,
    revision: u64,
    acknowledged_settings: WorkerJobSettingsV1,
    acknowledged_revision: u64,
    maximum_accepted_cancel_drain_seconds: u64,
}

struct HostSubmissionRecord {
    owner: OwnerReference,
    reconciled: bool,
    encoded_bytes: u64,
    retryable_staged_input: Option<Arc<RetryableStagedInput>>,
}

impl HostSubmissionRecord {
    fn reconcile(&mut self) {
        self.reconciled = true;
        self.encoded_bytes = 0;
        if let Some(retryable) = &self.retryable_staged_input
            && let Ok(mut bytes) = retryable.bytes.lock()
        {
            *bytes = None;
        }
    }
}

#[derive(Default)]
struct ConnectorCounts {
    supplied: AtomicU32,
    wire_enabled: bool,
    read_bytes: AtomicU64,
    written_bytes: AtomicU64,
}

/// Cumulative bytes actually read/written through the two inherited Unix
/// streams. These are plugin-process/lane totals, not per-Job attribution.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WorkerWireCounts {
    pub control_read_bytes: u64,
    pub control_written_bytes: u64,
    pub bulk_read_bytes: u64,
    pub bulk_written_bytes: u64,
}

struct CountedIo<T> {
    stream: T,
    counts: Arc<ConnectorCounts>,
}

impl<T: AsyncRead + Unpin> AsyncRead for CountedIo<T> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let before = buffer.filled().len();
        let result = Pin::new(&mut this.stream).poll_read(cx, buffer);
        if this.counts.wire_enabled && matches!(&result, Poll::Ready(Ok(()))) {
            this.counts
                .read_bytes
                .fetch_add((buffer.filled().len() - before) as u64, Ordering::Relaxed);
        }
        result
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for CountedIo<T> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let result = Pin::new(&mut this.stream).poll_write(cx, bytes);
        if let Poll::Ready(Ok(written)) = &result
            && this.counts.wire_enabled
        {
            this.counts
                .written_bytes
                .fetch_add(*written as u64, Ordering::Relaxed);
        }
        result
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffers: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let result = Pin::new(&mut this.stream).poll_write_vectored(cx, buffers);
        if let Poll::Ready(Ok(written)) = &result
            && this.counts.wire_enabled
        {
            this.counts
                .written_bytes
                .fetch_add(*written as u64, Ordering::Relaxed);
        }
        result
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_shutdown(cx)
    }
}

impl ConnectionInner {
    fn retire_lanes(&self) {
        self.monitor_stop.cancel();
        for socket in [&self.control_abort, &self.bulk_abort] {
            if let Ok(mut socket) = socket.lock()
                && let Some(socket) = socket.take()
            {
                let _ = socket.shutdown(Shutdown::Both);
            }
        }
    }
}

impl WorkerConnection {
    pub fn operation_declarations(&self) -> impl ExactSizeIterator<Item = &OperationDeclarationV1> {
        self.inner.declarations.values()
    }

    pub fn inspection_target_kinds(
        &self,
    ) -> impl ExactSizeIterator<Item = &InspectionTargetKindV1> + '_ {
        self.inner.inspection_target_kinds.iter()
    }

    pub fn process_epoch(&self) -> Option<&str> {
        self.inner.call_context.worker_epoch.as_deref()
    }

    pub fn is_live(&self) -> bool {
        self.inner.live.load(Ordering::Acquire) && !self.inner.closing.load(Ordering::Acquire)
    }

    fn control_timeout(&self) -> Result<Duration, WorkerConnectionError> {
        self.inner
            .policies
            .lock()
            .map(|policy| Duration::from_secs(policy.acknowledged_settings.control_timeout_seconds))
            .map_err(|_| WorkerConnectionError::ProtocolFailure)
    }

    fn transfer_timeout(&self) -> Result<Duration, WorkerConnectionError> {
        self.inner
            .policies
            .lock()
            .map(|policy| {
                Duration::from_secs(policy.acknowledged_settings.transfer_timeout_seconds)
            })
            .map_err(|_| WorkerConnectionError::ProtocolFailure)
    }

    fn call_policy_snapshot(&self) -> Result<(u64, WorkerCallPolicyV1), WorkerConnectionError> {
        self.inner
            .policies
            .lock()
            .map(|policy| {
                (
                    policy.acknowledged_revision,
                    policy.acknowledged_settings.call_policy(),
                )
            })
            .map_err(|_| WorkerConnectionError::ProtocolFailure)
    }

    fn attach_call_policy(
        &self,
        reference: &mut ResultReference,
    ) -> Result<WorkerCallPolicyV1, WorkerConnectionError> {
        let (revision, policy) = self.call_policy_snapshot()?;
        reference.call_policy = Some(CallPolicySnapshot {
            settings_revision: Some(worker_policy_revision_v1(revision)),
            policy_schema_sha256: Some(worker_job_policy_schema_sha256_v1().0),
            values: encode_worker_call_policy_v1(policy),
        });
        Ok(policy)
    }

    pub fn connect(
        control: StdUnixStream,
        bulk: StdUnixStream,
        config: WorkerConnectionConfig,
    ) -> Result<Self, WorkerConnectionError> {
        Self::connect_until(
            control,
            bulk,
            config,
            Instant::now() + Duration::from_millis(HANDSHAKE_TIMEOUT_MILLIS),
        )
    }

    pub(crate) fn connect_until(
        control: StdUnixStream,
        bulk: StdUnixStream,
        config: WorkerConnectionConfig,
        deadline: Instant,
    ) -> Result<Self, WorkerConnectionError> {
        if config.connection_epoch == 0
            || !(1..=MAX_UNRETIRED_SUBMISSIONS).contains(&config.unretired_submissions)
            || !streams_are_distinct(&control, &bulk).unwrap_or(false)
            || config.policy != managed_operation_protocol_policy_v1()
            || validate_operation_catalog_v1(
                &config.operation_catalog,
                &config.operation_contract,
                &config.policy,
            )
            .is_err()
            || config.operation_catalog.operations.iter().any(|operation| {
                !config
                    .selected_function_ids
                    .contains(&operation.function_id)
            })
        {
            return Err(WorkerConnectionError::InvalidConfiguration);
        }
        let control_abort = control
            .try_clone()
            .map_err(|_| WorkerConnectionError::InvalidConfiguration)?;
        let bulk_abort = bulk
            .try_clone()
            .map_err(|_| WorkerConnectionError::InvalidConfiguration)?;
        control
            .set_nonblocking(true)
            .and_then(|_| bulk.set_nonblocking(true))
            .map_err(|_| WorkerConnectionError::InvalidConfiguration)?;
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .map_err(|_| WorkerConnectionError::InvalidConfiguration)?,
        );
        let wire_enabled = std::env::var_os("PRISENA_TRACE_PLUGIN_PERF").is_some();
        let control_connector = Arc::new(ConnectorCounts {
            wire_enabled,
            ..ConnectorCounts::default()
        });
        let bulk_connector = Arc::new(ConnectorCounts {
            wire_enabled,
            ..ConnectorCounts::default()
        });
        let channel_budget = remaining(deadline)?;
        let (control_channel, bulk_channel) = runtime
            .block_on(async {
                tokio::time::timeout(channel_budget, async {
                    tokio::try_join!(
                        inherited_channel(control, Arc::clone(&control_connector), channel_budget,),
                        inherited_channel(bulk, Arc::clone(&bulk_connector), channel_budget,),
                    )
                })
                .await
            })
            .map_err(|_| WorkerConnectionError::HandshakeTimeout)??;
        let mut control_client = ControlLaneClient::new(control_channel)
            .max_decoding_message_size(CONTROL_ENCODED_MESSAGE_BYTES)
            .max_encoding_message_size(CONTROL_ENCODED_MESSAGE_BYTES);
        let mut bulk_client = BulkLaneClient::new(bulk_channel)
            .max_decoding_message_size(BULK_ENCODED_MESSAGE_BYTES)
            .max_encoding_message_size(BULK_ENCODED_MESSAGE_BYTES);
        let bootstrap_nonce =
            random_nonce().map_err(|_| WorkerConnectionError::InvalidConfiguration)?;
        let catalog_sha256 = operation_catalog_sha256(&config.operation_catalog);
        let control_binding = binding(&config, &catalog_sha256.0, &bootstrap_nonce, Lane::Control);
        let bulk_binding = binding(&config, &catalog_sha256.0, &bootstrap_nonce, Lane::Bulk);
        let call_context = CallContext {
            worker_epoch: Some(config.process_epoch.clone()),
            connection_epoch: config.connection_epoch,
        };
        let hello_budget = remaining(deadline)?;
        let (control_reply, bulk_reply) = runtime
            .block_on(async {
                tokio::time::timeout(hello_budget, async {
                    tokio::try_join!(
                        control_client.hello(LaneHelloRequest {
                            binding: Some(control_binding.clone()),
                        }),
                        bulk_client.hello(LaneHelloRequest {
                            binding: Some(bulk_binding.clone()),
                        }),
                    )
                })
                .await
            })
            .map_err(|_| WorkerConnectionError::HandshakeTimeout)?
            .map_err(map_handshake_status)?;
        let control_reply = control_reply.into_inner();
        let bulk_reply = bulk_reply.into_inner();
        if control_reply.binding != Some(control_binding)
            || bulk_reply.binding != Some(bulk_binding)
            || control_reply.worker_pid == 0
            || bulk_reply.worker_pid != control_reply.worker_pid
            || control_connector.supplied.load(Ordering::Acquire) != 1
            || bulk_connector.supplied.load(Ordering::Acquire) != 1
        {
            return Err(WorkerConnectionError::HandshakeMismatch);
        }
        let watch_budget = remaining(deadline)?;
        let (mut control_watch, mut bulk_watch) = runtime
            .block_on(async {
                tokio::time::timeout(watch_budget, async {
                    tokio::try_join!(
                        control_client.watch_lane(WatchLaneRequest {
                            context: Some(call_context.clone()),
                            bootstrap_nonce: Some(bootstrap_nonce.clone()),
                        }),
                        bulk_client.watch_lane(WatchLaneRequest {
                            context: Some(call_context.clone()),
                            bootstrap_nonce: Some(bootstrap_nonce),
                        }),
                    )
                })
                .await
            })
            .map_err(|_| WorkerConnectionError::HandshakeTimeout)?
            .map_err(map_handshake_status)
            .map(|(control, bulk)| (control.into_inner(), bulk.into_inner()))?;
        let watch_hello_budget = remaining(deadline)?;
        let (control_watch_hello, bulk_watch_hello) = runtime
            .block_on(async {
                tokio::time::timeout(watch_hello_budget, async {
                    tokio::try_join!(control_watch.message(), bulk_watch.message())
                })
                .await
            })
            .map_err(|_| WorkerConnectionError::HandshakeTimeout)?
            .map_err(map_handshake_status)?;
        if control_watch_hello.is_none_or(|event| {
            event.lane != Lane::Control as i32 || event.context != Some(call_context.clone())
        }) || bulk_watch_hello.is_none_or(|event| {
            event.lane != Lane::Bulk as i32 || event.context != Some(call_context.clone())
        }) {
            return Err(WorkerConnectionError::HandshakeMismatch);
        }
        let monitor_stop = CancellationToken::new();
        let inspection_target_kinds = config.operation_catalog.inspection_target_kinds.clone();
        let inner = Arc::new(ConnectionInner {
            runtime,
            control: Mutex::new(control_client),
            bulk: Mutex::new(bulk_client),
            declarations: config
                .operation_catalog
                .operations
                .into_iter()
                .map(|operation| (operation.operation_key.clone(), operation))
                .collect(),
            inspection_target_kinds,
            live: AtomicBool::new(true),
            closing: AtomicBool::new(false),
            control_connector,
            bulk_connector,
            call_context,
            control_abort: Mutex::new(Some(control_abort)),
            bulk_abort: Mutex::new(Some(bulk_abort)),
            monitor_stop: monitor_stop.clone(),
            next_transfer: AtomicU64::new(1),
            retirement_watermark: AtomicU64::new(0),
            unretired_submissions: config.unretired_submissions,
            submissions: Mutex::new(BTreeMap::new()),
            policies: Mutex::new(HostPolicyState {
                settings: WorkerJobSettingsV1::default(),
                revision: 0,
                acknowledged_settings: WorkerJobSettingsV1::default(),
                acknowledged_revision: 0,
                maximum_accepted_cancel_drain_seconds: 0,
            }),
            descriptors: Mutex::new(None),
            job_channel: Mutex::new(None),
            job_changes: Arc::new(tokio::sync::watch::Sender::new(0)),
        });
        monitor_lane(Arc::downgrade(&inner), control_watch, monitor_stop.clone());
        monitor_lane(Arc::downgrade(&inner), bulk_watch, monitor_stop);
        Ok(Self { inner })
    }

    /// Send the descriptors of local grants on `lane`, the datagram socket
    /// whose other end the Worker receives them on (ADR-0165).
    pub fn attach_descriptor_lane(&self, lane: StdUnixDatagram) {
        if let Ok(mut descriptors) = self.inner.descriptors.lock() {
            *descriptors = Some(lane);
        }
    }

    /// Deliver `descriptor` to the Worker under a fresh ticket and return the
    /// ticket, which the grant of the Job prepared next names. Delivery
    /// precedes the Job's submission, so the Worker finds it on accepting it.
    pub fn deliver_descriptor(
        &self,
        descriptor: BorrowedFd<'_>,
    ) -> Result<String, WorkerConnectionError> {
        if !self.is_live() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        let descriptors = self
            .inner
            .descriptors
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        let lane = descriptors
            .as_ref()
            .ok_or(WorkerConnectionError::FailedPrecondition)?;
        let ticket = crate::descriptor_lane::mint_ticket()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        crate::descriptor_lane::send(lane, &ticket, descriptor)
            .map_err(|_| WorkerConnectionError::ControlTimeout)?;
        Ok(ticket)
    }

    pub fn prepare_job(
        &self,
        request: HostJobRequest,
    ) -> Result<PreparedHostJob, WorkerConnectionError> {
        let frozen = {
            let policy = self
                .inner
                .policies
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            if policy.revision != policy.acknowledged_revision {
                return Err(WorkerConnectionError::FailedPrecondition);
            }
            FrozenHostJobPolicy::new(
                policy.revision,
                policy.settings,
                WorkerOpenReadPolicyV1::default(),
            )?
        };
        self.prepare_job_with_policy(request, frozen)
    }

    pub fn prepare_job_with_policy(
        &self,
        request: HostJobRequest,
        frozen: FrozenHostJobPolicy,
    ) -> Result<PreparedHostJob, WorkerConnectionError> {
        self.prepare_job_with_optional_query_settings(request, None, frozen)
    }

    pub fn prepare_query_job_with_policy(
        &self,
        request: HostJobRequest,
        settings: QuerySettingsSnapshotV1,
        frozen: FrozenHostJobPolicy,
    ) -> Result<PreparedHostJob, WorkerConnectionError> {
        self.prepare_job_with_optional_query_settings(request, Some(settings), frozen)
    }

    fn prepare_job_with_optional_query_settings(
        &self,
        request: HostJobRequest,
        query_settings: Option<QuerySettingsSnapshotV1>,
        frozen: FrozenHostJobPolicy,
    ) -> Result<PreparedHostJob, WorkerConnectionError> {
        if !self.is_live() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        {
            let policy = self
                .inner
                .policies
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            if frozen.document_revision > policy.acknowledged_revision {
                return Err(WorkerConnectionError::FailedPrecondition);
            }
        }
        let settings_revision = worker_policy_revision_v1(frozen.document_revision);
        let job_policy_values = encode_worker_job_policy_v1(frozen.values);
        let declaration = self
            .inner
            .declarations
            .get(&request.operation_key)
            .ok_or(WorkerConnectionError::InvalidRequest)?;
        match (declaration.class, request.output_authority.as_ref()) {
            (OperationClassV1::Generation, Some(authority))
                if valid_output_authority(
                    authority,
                    declaration,
                    &request.owner,
                    self.process_epoch(),
                ) => {}
            (OperationClassV1::Generation, _) | (_, Some(_)) => {
                return Err(WorkerConnectionError::InvalidRequest);
            }
            _ => {}
        }
        let query_settings_json = match (&declaration.query, query_settings) {
            (Some(query), settings) => {
                let settings = settings.unwrap_or_else(|| default_query_settings_v1(query));
                validate_query_settings_v1(query, &settings)
                    .map_err(|_| WorkerConnectionError::InvalidRequest)?;
                let encoded = serde_json::to_vec(&settings)
                    .map_err(|_| WorkerConnectionError::InvalidRequest)?;
                if encoded.len() > MAX_QUERY_SETTINGS_SNAPSHOT_BYTES {
                    return Err(WorkerConnectionError::InvalidRequest);
                }
                Some(encoded)
            }
            (None, None) => None,
            (None, Some(_)) => return Err(WorkerConnectionError::InvalidRequest),
        };
        if request.private_request.len() > declaration.max_request_bytes as usize
            || request
                .session_id
                .as_deref()
                .is_some_and(|session| !valid_wire_id(session, 96))
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let parameter_bytes = request
            .private_request
            .len()
            .checked_add(query_settings_json.as_ref().map_or(0, Vec::len))
            .and_then(|bytes| u64::try_from(bytes).ok())
            .ok_or(WorkerConnectionError::InvalidRequest)?;
        let sequence = next_identity(&NEXT_HOST_SUBMISSION)?;
        let retryable_staged_input = (request.private_request.len() > INLINE_PRIVATE_JSON_BYTES)
            .then(|| {
                Arc::new(RetryableStagedInput {
                    transfer_id: format!(
                        "input-{}-{sequence}",
                        self.inner.call_context.connection_epoch
                    ),
                    bytes: Mutex::new(Some(Arc::new(request.private_request.clone()))),
                    staged_at: Mutex::new(Instant::now()),
                })
            });
        self.reserve_pending_request(
            sequence,
            &request.owner,
            parameter_bytes,
            retryable_staged_input.clone(),
            frozen.settings.admission_policy(),
        )?;
        let staged_input = if let Some(retryable) = &retryable_staged_input {
            let bytes = retryable
                .bytes
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?
                .clone()
                .ok_or(WorkerConnectionError::ProtocolFailure)?;
            match self.stage_input(retryable.transfer_id.clone(), bytes.as_slice()) {
                Ok(reference) => Some(reference),
                Err(error) => {
                    self.abandon_submission(sequence);
                    return Err(error);
                }
            }
        } else {
            None
        };
        if let Some(retryable) = &retryable_staged_input {
            *retryable
                .staged_at
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)? = Instant::now();
        }
        let mut wire = SubmitJobRequest {
            context: None,
            submission: Some(SubmissionReference {
                sequence,
                envelope_sha256: Vec::new(),
            }),
            owner: Some(request.owner),
            session: request.session_id.map(|session_id| SessionReference {
                session_id: Some(session_id),
            }),
            operation_key: Some(declaration.operation_key.clone()),
            function_id: Some(declaration.function_id.clone()),
            inline_private_json: if staged_input.is_some() {
                Vec::new()
            } else {
                request.private_request
            },
            staged_input,
            policy: Some(JobPolicySnapshot {
                settings_revision: Some(settings_revision),
                policy_schema_sha256: Some(worker_job_policy_schema_sha256_v1().0),
                values: job_policy_values,
            }),
            source_reference: request.source_reference,
            connection_revision: request.connection_revision,
            source_authority: request.source_authority,
            query_settings_json,
            output_authority: request.output_authority,
        };
        wire.submission.as_mut().unwrap().envelope_sha256 = submission_envelope_sha256(&wire);
        let mut policy = self.inner.policies.lock().map_err(|_| {
            self.abandon_submission(sequence);
            WorkerConnectionError::ProtocolFailure
        })?;
        policy.maximum_accepted_cancel_drain_seconds = policy
            .maximum_accepted_cancel_drain_seconds
            .max(frozen.values.cancel_drain_seconds);
        Ok(PreparedHostJob {
            request: wire,
            retryable_staged_input,
        })
    }

    pub fn submit_prepared(
        &self,
        prepared: &PreparedHostJob,
    ) -> Result<HostSubmission, WorkerConnectionError> {
        let timeout = self.control_timeout()?;
        self.refresh_staged_input(prepared)?;
        let mut request = prepared.request.clone();
        request.context = Some(self.inner.call_context.clone());
        let outcome = self.control_rpc(timeout, |mut client, timeout| {
            let mut request = tonic::Request::new(request);
            request.set_timeout(timeout);
            async move { client.submit_job(request).await }
        });
        match outcome {
            Ok(reply) => {
                self.reconcile_submission(prepared.submission().sequence);
                decode_submission(prepared, reply).inspect_err(|_| self.fail_protocol())
            }
            Err(error @ WorkerConnectionError::ControlTimeout) => Err(error),
            Err(error) => {
                self.reconcile_submission(prepared.submission().sequence);
                Err(error)
            }
        }
    }

    /// Submit a prepared Job on the connection's Job channel instead of
    /// `SubmitJob` (ADR-0168). The Worker pushes the Job's snapshots to the
    /// returned handle, which steers the Job. The channel leaves nothing
    /// uncertain, so the submission is reconciled whatever the outcome; a
    /// submit the Worker does not answer in time fails the connection.
    pub fn submit_on_channel(
        &self,
        prepared: &PreparedHostJob,
    ) -> Result<HostChannelJob, WorkerConnectionError> {
        let timeout = self.control_timeout()?;
        let outcome = self.refresh_staged_input(prepared).and_then(|()| {
            let channel = self.job_channel()?;
            let mut request = prepared.request.clone();
            request.context = Some(self.inner.call_context.clone());
            request.submission = None;
            channel
                .call(
                    prisena_format_plugin_contract::grpc_wire::job_request::Body::Submit(Box::new(
                        request,
                    )),
                    None,
                    timeout,
                )
                .map(|answer| (channel, answer))
        });
        self.reconcile_submission(prepared.submission().sequence);
        let (channel, answer) = match outcome {
            Ok(submitted) => submitted,
            Err(error @ WorkerConnectionError::ControlTimeout) => {
                self.fail_protocol();
                return Err(error);
            }
            Err(error) => return Err(error),
        };
        answer.outcome.map_err(map_rpc_status)?;
        let (job_id, mut view) = answer
            .submitted
            .ok_or(WorkerConnectionError::ProtocolFailure)?;
        // The Job's first snapshot follows its answer at once; waiting for it
        // means a handle always has a reading.
        let first = self.inner.runtime.block_on(async {
            tokio::time::timeout(timeout, async {
                view.wait_for(|view| view.has_snapshot_or_loss())
                    .await
                    .map(|view| view.loss())
            })
            .await
        });
        match first {
            Ok(Ok(None)) => {}
            Ok(Ok(Some(error))) => return Err(error),
            Ok(Err(_)) => return Err(WorkerConnectionError::WorkerLost),
            Err(_) => {
                self.fail_protocol();
                return Err(WorkerConnectionError::ControlTimeout);
            }
        }
        Ok(HostChannelJob {
            connection: self.clone(),
            channel,
            job: JobReference {
                job_id: Some(job_id.clone()),
            },
            job_id,
            view,
            released: false,
        })
    }

    /// Changes whenever the Worker pushes a snapshot of one of the
    /// connection's channel Jobs, and when the channel ends: a watch waits on
    /// it instead of polling, then reads each handle's latest snapshot.
    pub fn job_changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.inner.job_changes.subscribe()
    }

    /// The connection's Job channel, opened on first use.
    fn job_channel(&self) -> Result<Arc<JobChannel>, WorkerConnectionError> {
        if !self.is_live() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        let mut slot = self
            .inner
            .job_channel
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if let Some(channel) = slot.as_ref() {
            channel.usable()?;
            return Ok(Arc::clone(channel));
        }
        let channel = JobChannel::open(self)?;
        *slot = Some(Arc::clone(&channel));
        Ok(channel)
    }

    pub fn lookup_submission(
        &self,
        prepared: &PreparedHostJob,
    ) -> Result<SubmissionSnapshot, WorkerConnectionError> {
        let submission = prepared
            .request
            .submission
            .clone()
            .ok_or(WorkerConnectionError::ProtocolFailure)?;
        let snapshot = self.control_rpc(self.control_timeout()?, |mut client, timeout| {
            let mut request = tonic::Request::new(LookupSubmissionRequest {
                context: Some(self.inner.call_context.clone()),
                submission: Some(submission),
            });
            request.set_timeout(timeout);
            async move { client.lookup_submission(request).await }
        })?;
        if snapshot.submission.as_ref() != Some(prepared.submission())
            || !valid_submission_snapshot(&snapshot, &self.inner.call_context, true)
        {
            self.fail_protocol();
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        let terminal_observation = snapshot.job.is_some()
            || snapshot
                .failure
                .as_ref()
                .and_then(|failure| failure.code.as_deref())
                .is_some_and(|code| matches!(code, "retired" | "fenced"));
        if terminal_observation {
            self.reconcile_submission(prepared.submission().sequence);
        }
        Ok(snapshot)
    }

    pub fn poll_jobs(
        &self,
        jobs: Vec<JobReference>,
    ) -> Result<PollJobsReply, WorkerConnectionError> {
        let requested = jobs
            .iter()
            .map(|job| {
                job.job_id
                    .as_deref()
                    .filter(|job_id| valid_wire_id(job_id, 128))
                    .map(str::to_owned)
                    .ok_or(WorkerConnectionError::InvalidRequest)
            })
            .collect::<Result<BTreeSet<_>, _>>()?;
        if requested.len() != jobs.len() {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let reply = self.control_rpc(self.control_timeout()?, |mut client, timeout| {
            let mut request = tonic::Request::new(PollJobsRequest {
                context: Some(self.inner.call_context.clone()),
                jobs,
            });
            request.set_timeout(timeout);
            async move { client.poll_jobs(request).await }
        })?;
        let mut observed = BTreeSet::new();
        if reply.jobs.len() > requested.len()
            || reply.jobs.iter().any(|snapshot| {
                let job_id = snapshot.job.as_ref().and_then(|job| job.job_id.as_deref());
                job_id.is_none_or(|job_id| {
                    !requested.contains(job_id)
                        || !observed.insert(job_id.to_owned())
                        || !valid_submission_snapshot(snapshot, &self.inner.call_context, false)
                })
            })
        {
            self.fail_protocol();
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        Ok(reply)
    }

    /// The highest submission sequence this connection has retired. Host and
    /// Worker have forgotten every submission at or below it; a late submit
    /// of one is fenced.
    pub fn retirement_watermark(&self) -> u64 {
        self.inner.retirement_watermark.load(Ordering::Acquire)
    }

    /// Whether the Host knows how this submission ended (its submit reply, a
    /// lookup that named its Job or found it fenced or retired, or a fence of
    /// its own), so that retiring it can lose no late reply. A submission at
    /// or below the watermark was retired; one the ledger does not hold above
    /// it is not known here.
    pub fn submission_reconciled(&self, sequence: u64) -> bool {
        sequence <= self.retirement_watermark()
            || self.inner.submissions.lock().is_ok_and(|submissions| {
                submissions
                    .get(&sequence)
                    .is_some_and(|submission| submission.reconciled)
            })
    }

    /// The number of submissions this connection's ledger holds unretired,
    /// reconciled or not; dispatch is refused at the connection's bound.
    pub fn unretired_submissions(&self) -> usize {
        self.inner
            .submissions
            .lock()
            .map_or(0, |submissions| submissions.len())
    }

    /// Retire every submission at or below `contiguous_through` on Host and
    /// Worker. Refused unless the ledger holds a submission at or above it
    /// and every submission at or below it is reconciled; the watermark
    /// never moves backwards.
    pub fn retire_submissions(
        &self,
        contiguous_through: u64,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        let current = self.inner.retirement_watermark.load(Ordering::Acquire);
        if contiguous_through < current {
            return Err(WorkerConnectionError::FailedPrecondition);
        }
        if contiguous_through > current {
            let submissions = self
                .inner
                .submissions
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            if submissions
                .keys()
                .next_back()
                .is_none_or(|highest| *highest < contiguous_through)
                || submissions
                    .range(..=contiguous_through)
                    .any(|(_, submission)| !submission.reconciled)
            {
                return Err(WorkerConnectionError::FailedPrecondition);
            }
        }
        let acknowledgement =
            self.control_rpc(self.control_timeout()?, |mut client, timeout| {
                let mut request = tonic::Request::new(RetireSubmissionsRequest {
                    context: Some(self.inner.call_context.clone()),
                    contiguous_through,
                });
                request.set_timeout(timeout);
                async move { client.retire_submissions(request).await }
            })?;
        let disposition = match decode_ack(acknowledgement) {
            Ok(disposition) => disposition,
            Err(_) => {
                self.fail_protocol();
                return Err(WorkerConnectionError::WorkerLost);
            }
        };
        if disposition == AckDisposition::Retired {
            self.inner
                .retirement_watermark
                .store(contiguous_through, Ordering::Release);
            if let Ok(mut submissions) = self.inner.submissions.lock() {
                submissions.retain(|sequence, _| *sequence > contiguous_through);
            }
        }
        Ok(disposition)
    }

    /// Cancel the same known Job after observation timeouts. A missing
    /// response is reconciled by the caller's bounded recovery watch.
    pub fn cancel_job_for_observation_recovery(
        &self,
        job: JobReference,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        self.cancel_job_request(None, Some(job), true)
    }

    pub fn cancel_job(
        &self,
        submission: Option<SubmissionReference>,
        job: Option<JobReference>,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        self.cancel_job_request(submission, job, false)
    }

    fn cancel_job_request(
        &self,
        submission: Option<SubmissionReference>,
        job: Option<JobReference>,
        preserve_control_timeout: bool,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        let timeout = self.control_timeout()?;
        if submission.is_none() && job.is_none()
            || submission.as_ref().is_some_and(|submission| {
                submission.sequence == 0 || submission.envelope_sha256.len() != 32
            })
            || job.as_ref().is_some_and(|job| {
                job.job_id
                    .as_deref()
                    .is_none_or(|job_id| !valid_wire_id(job_id, 128))
            })
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let submission_sequence = submission.as_ref().map(|submission| submission.sequence);
        let nonce = format!(
            "cancel-{}",
            random_nonce().map_err(|_| WorkerConnectionError::InvalidConfiguration)?
        );
        let acknowledgement = self.control_rpc(timeout, |mut client, timeout| {
            let mut request = tonic::Request::new(CancelJobRequest {
                context: Some(self.inner.call_context.clone()),
                submission,
                job,
                cancellation_nonce: Some(nonce),
            });
            request.set_timeout(timeout);
            async move { client.cancel_job(request).await }
        });
        let acknowledgement = match acknowledgement {
            Err(WorkerConnectionError::ControlTimeout) if preserve_control_timeout => {
                return Err(WorkerConnectionError::ControlTimeout);
            }
            Err(
                error @ (WorkerConnectionError::InvalidRequest
                | WorkerConnectionError::Conflict
                | WorkerConnectionError::NotFound
                | WorkerConnectionError::FailedPrecondition
                | WorkerConnectionError::PermissionDenied),
            ) => return Err(error),
            Err(_) => {
                self.fail_protocol();
                return Err(WorkerConnectionError::WorkerLost);
            }
            Ok(acknowledgement) => acknowledgement,
        };
        let disposition = match decode_ack(acknowledgement) {
            Ok(disposition) => disposition,
            Err(_) => {
                self.fail_protocol();
                return Err(WorkerConnectionError::WorkerLost);
            }
        };
        let expected = if submission_sequence.is_some() {
            matches!(
                disposition,
                AckDisposition::Fenced | AckDisposition::AlreadyApplied
            )
        } else {
            matches!(
                disposition,
                AckDisposition::Fenced | AckDisposition::AlreadyApplied | AckDisposition::NotFound
            )
        };
        if !expected {
            self.fail_protocol();
            return Err(WorkerConnectionError::WorkerLost);
        }
        if let Some(sequence) = submission_sequence {
            self.reconcile_submission(sequence);
        }
        Ok(disposition)
    }

    pub fn supply_credentials(
        &self,
        mut request: SupplyCredentialsRequest,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        request.context = Some(self.inner.call_context.clone());
        let acknowledgement =
            self.control_rpc(self.control_timeout()?, |mut client, timeout| {
                let mut request = tonic::Request::new(request);
                request.set_timeout(timeout);
                async move { client.supply_credentials(request).await }
            })?;
        decode_ack(acknowledgement)
    }

    pub fn revoke_connection_revision(
        &self,
        connection_revision: String,
        revocation_nonce: String,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        let timeout = self.control_timeout()?;
        if !valid_wire_id(&connection_revision, 96) || !valid_wire_id(&revocation_nonce, 96) {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let expected_nonce = revocation_nonce.clone();
        let outcome = self.control_rpc(timeout, |mut client, timeout| {
            let mut request = tonic::Request::new(RevokeConnectionRevisionRequest {
                context: Some(self.inner.call_context.clone()),
                connection_revision: Some(connection_revision),
                revocation_nonce: Some(revocation_nonce),
            });
            request.set_timeout(timeout);
            async move { client.revoke_connection_revision(request).await }
        });
        let acknowledgement = match outcome {
            Ok(acknowledgement) => acknowledgement,
            Err(_) => {
                self.fail_protocol();
                return Err(WorkerConnectionError::WorkerLost);
            }
        };
        if acknowledgement.state_revision.as_deref() != Some(expected_nonce.as_str()) {
            self.fail_protocol();
            return Err(WorkerConnectionError::WorkerLost);
        }
        let disposition = match decode_ack(acknowledgement) {
            Ok(disposition) => disposition,
            Err(_) => {
                self.fail_protocol();
                return Err(WorkerConnectionError::WorkerLost);
            }
        };
        if !matches!(
            disposition,
            AckDisposition::Installed | AckDisposition::AlreadyApplied
        ) {
            self.fail_protocol();
            return Err(WorkerConnectionError::WorkerLost);
        }
        Ok(disposition)
    }

    pub fn fetch_result(
        &self,
        reference: ResultReference,
    ) -> Result<HostJobResult, WorkerConnectionError> {
        let mut stream = self.begin_fetch_result(reference.clone())?;
        if reference.encoded_bytes > MAX_TRANSFER_OBJECT_BYTES {
            return Err(WorkerConnectionError::CapacityExceeded);
        }
        let capacity = usize::try_from(reference.encoded_bytes)
            .map_err(|_| WorkerConnectionError::CapacityExceeded)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(capacity)
            .map_err(|_| WorkerConnectionError::CapacityExceeded)?;
        while let Some(chunk) = stream.next_chunk()? {
            bytes.extend_from_slice(&chunk);
        }
        let query_run = reference
            .query_run_envelope_json
            .as_deref()
            .map(serde_json::from_slice)
            .transpose()
            .map_err(|_| {
                self.fail_protocol();
                WorkerConnectionError::WorkerLost
            })?;
        let generation_result = reference
            .generation_result_envelope_json
            .as_deref()
            .map(serde_json::from_slice)
            .transpose()
            .map_err(|_| {
                self.fail_protocol();
                WorkerConnectionError::WorkerLost
            })?;
        if reference
            .generation_result_envelope_json
            .as_ref()
            .is_some_and(|encoded| encoded.len() > MAX_GENERATION_RESULT_ENVELOPE_BYTES)
        {
            self.fail_protocol();
            return Err(WorkerConnectionError::WorkerLost);
        }
        if query_run.as_ref().is_some_and(|run: &QueryRunEnvelopeV1| {
            run.result_coverage.result_payload_bytes != reference.encoded_bytes
                || run.result_coverage.result_payload_bytes != bytes.len() as u64
        }) {
            self.fail_protocol();
            return Err(WorkerConnectionError::WorkerLost);
        }
        Ok(HostJobResult {
            reference,
            private_result: bytes,
            query_run,
            generation_result,
        })
    }

    pub fn begin_fetch_result(
        &self,
        mut reference: ResultReference,
    ) -> Result<HostResultStream, WorkerConnectionError> {
        reference.context = Some(self.inner.call_context.clone());
        let transfer_id = format!(
            "result-{}-{}",
            self.inner.call_context.connection_epoch,
            next_identity(&self.inner.next_transfer)?
        );
        let call_policy = self.attach_call_policy(&mut reference)?;
        let transfer_timeout = Duration::from_secs(call_policy.transfer_timeout_seconds);
        let deadline = Instant::now() + transfer_timeout;
        let stream = self.bulk_rpc(transfer_timeout, |mut client, timeout| {
            let mut request = tonic::Request::new(FetchResultRequest {
                context: Some(self.inner.call_context.clone()),
                result: Some(reference.clone()),
                transfer_id: Some(transfer_id.clone()),
            });
            request.set_timeout(timeout);
            async move { client.fetch_result(request).await }
        })?;
        Ok(HostResultStream {
            runtime: Arc::clone(&self.inner.runtime),
            stream,
            context: self.inner.call_context.clone(),
            inner: Arc::downgrade(&self.inner),
            validator: Some(TransferValidator::default()),
            transfer_id,
            reference,
            deadline,
            finished: false,
        })
    }

    pub fn acknowledge_result(
        &self,
        mut reference: ResultReference,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        reference.context = Some(self.inner.call_context.clone());
        let call_policy = self.attach_call_policy(&mut reference)?;
        let acknowledgement = self.control_rpc(
            Duration::from_secs(call_policy.control_timeout_seconds),
            |mut client, timeout| {
                let mut request = tonic::Request::new(reference);
                request.set_timeout(timeout);
                async move { client.acknowledge_result(request).await }
            },
        )?;
        decode_ack(acknowledgement)
    }

    pub fn discard_result(
        &self,
        mut reference: ResultReference,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        reference.context = Some(self.inner.call_context.clone());
        let call_policy = self.attach_call_policy(&mut reference)?;
        let acknowledgement = self.control_rpc(
            Duration::from_secs(call_policy.control_timeout_seconds),
            |mut client, timeout| {
                let mut request = tonic::Request::new(reference);
                request.set_timeout(timeout);
                async move { client.discard_result(request).await }
            },
        )?;
        decode_ack(acknowledgement)
    }

    pub fn release_session(
        &self,
        owner: OwnerReference,
        session_id: String,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        let pending_owner = owner.clone();
        let submission_fence_through = self
            .inner
            .submissions
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .iter()
            .filter(|(_, submission)| !submission.reconciled && submission.owner == pending_owner)
            .map(|(sequence, _)| *sequence)
            .max()
            .unwrap_or(0);
        let acknowledgement =
            self.control_rpc(self.control_timeout()?, |mut client, timeout| {
                let mut request = tonic::Request::new(ReleaseSessionRequest {
                    context: Some(self.inner.call_context.clone()),
                    owner: Some(owner),
                    session: Some(SessionReference {
                        session_id: Some(session_id),
                    }),
                    submission_fence_through,
                });
                request.set_timeout(timeout);
                async move { client.release_session(request).await }
            })?;
        let disposition = decode_ack(acknowledgement)?;
        if matches!(
            disposition,
            AckDisposition::Released | AckDisposition::NotFound | AckDisposition::AlreadyApplied
        ) && let Ok(mut submissions) = self.inner.submissions.lock()
        {
            for submission in submissions
                .values_mut()
                .filter(|submission| submission.owner == pending_owner)
            {
                submission.reconcile();
            }
        }
        Ok(disposition)
    }

    pub fn release_owner(
        &self,
        owner: OwnerReference,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        let pending_owner = owner.clone();
        let process_release = pending_owner.kind
            == prisena_format_plugin_contract::grpc_wire::OwnerKind::Process as i32;
        let submission_fence_through = self
            .inner
            .submissions
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .iter()
            .filter(|(_, submission)| {
                if submission.reconciled {
                    return false;
                }
                if process_release {
                    submission.owner.window_id == pending_owner.window_id
                } else {
                    submission.owner == pending_owner
                }
            })
            .map(|(sequence, _)| *sequence)
            .max()
            .unwrap_or(0);
        let acknowledgement =
            self.control_rpc(self.control_timeout()?, |mut client, timeout| {
                let mut request = tonic::Request::new(ReleaseOwnerRequest {
                    context: Some(self.inner.call_context.clone()),
                    owner: Some(owner),
                    submission_fence_through,
                });
                request.set_timeout(timeout);
                async move { client.release_owner(request).await }
            })?;
        let disposition = decode_ack(acknowledgement)?;
        if matches!(
            disposition,
            AckDisposition::Released | AckDisposition::AlreadyApplied
        ) && let Ok(mut submissions) = self.inner.submissions.lock()
        {
            for submission in submissions.values_mut().filter(|submission| {
                if process_release {
                    submission.owner.window_id == pending_owner.window_id
                } else {
                    submission.owner == pending_owner
                }
            }) {
                submission.reconcile();
            }
        }
        Ok(disposition)
    }

    pub fn apply_worker_job_settings(
        &self,
        revision: u64,
        settings: WorkerJobSettingsV1,
    ) -> Result<ApplyAdmissionPolicyReply, WorkerConnectionError> {
        validate_worker_job_settings_v1(&settings)
            .map_err(|_| WorkerConnectionError::InvalidRequest)?;
        {
            let mut policy = self
                .inner
                .policies
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            if revision < policy.revision
                || revision == policy.revision && settings != policy.settings
            {
                return Err(WorkerConnectionError::Conflict);
            }
            policy.settings = settings;
            policy.revision = revision;
        }
        let expected_revision = worker_policy_revision_v1(revision);
        let timeout = Duration::from_secs(settings.control_timeout_seconds);
        let reply = self.control_rpc(timeout, |mut client, timeout| {
            let mut request = tonic::Request::new(ApplyAdmissionPolicyRequest {
                context: Some(self.inner.call_context.clone()),
                policy_revision: Some(expected_revision.clone()),
                values: encode_worker_job_settings_v1(&settings),
            });
            request.set_timeout(timeout);
            async move { client.apply_admission_policy(request).await }
        })?;
        let mut resources = BTreeSet::new();
        let expected_limits = BTreeMap::from([
            ("active-open-jobs", settings.open_concurrency),
            ("active-query-jobs", settings.query_concurrency),
            ("active-generation-jobs", settings.generate_concurrency),
            ("active-live-read-jobs", settings.live_read_concurrency),
            ("execution-permits", settings.query_concurrency),
            ("queued-jobs", settings.queued_jobs),
            (
                "queued-parameter-bytes",
                settings.queued_parameters_mib * prisena_format_plugin_contract::MIB,
            ),
            (
                "result-reserved-bytes",
                settings.unclaimed_result_mib * prisena_format_plugin_contract::MIB,
            ),
            ("terminal-reservations", settings.unclaimed_results),
        ]);
        let valid = reply
            .acknowledgement
            .as_ref()
            .is_some_and(|acknowledgement| {
                matches!(
                    AckDisposition::try_from(acknowledgement.disposition).ok(),
                    Some(AckDisposition::Accepted | AckDisposition::AlreadyApplied)
                ) && acknowledgement.state_revision.as_deref() == Some(expected_revision.as_str())
            })
            && reply.resources.as_ref().is_some_and(|report| {
                report.policy_revision.as_deref() == Some(expected_revision.as_str())
                    && report.usage.len() <= 64
                    && report.usage.iter().all(|usage| {
                        let Some(scope) = usage.scope.as_deref() else {
                            return false;
                        };
                        let Some(resource) = usage.resource.as_deref() else {
                            return false;
                        };
                        valid_wire_id(scope, 96)
                            && valid_wire_id(resource, 96)
                            && expected_limits
                                .get(resource)
                                .is_none_or(|limit| usage.limit == Some(*limit))
                            && resources.insert((scope.to_owned(), resource.to_owned()))
                    })
            })
            && expected_limits
                .keys()
                .all(|resource| resources.contains(&("worker".to_owned(), (*resource).to_owned())));
        if !valid {
            self.fail_protocol();
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        let mut policy = self
            .inner
            .policies
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if policy.revision == revision && policy.settings == settings {
            policy.acknowledged_revision = revision;
            policy.acknowledged_settings = settings;
        }
        Ok(reply)
    }

    pub fn project_retained(
        &self,
        operation_key: &str,
        session_id: String,
        private_request: Vec<u8>,
    ) -> Result<Vec<u8>, RetainedProjectionError> {
        let declaration = self
            .inner
            .declarations
            .get(operation_key)
            .cloned()
            .ok_or(WorkerConnectionError::InvalidRequest)?;
        if private_request.len() > declaration.max_request_bytes as usize {
            return Err(WorkerConnectionError::CapacityExceeded.into());
        }
        let staged_input = if private_request.len() > INLINE_PRIVATE_JSON_BYTES {
            let input_transfer_id = format!(
                "projection-input-{}-{}",
                self.inner.call_context.connection_epoch,
                next_identity(&self.inner.next_transfer)?
            );
            Some(self.stage_input(input_transfer_id, &private_request)?)
        } else {
            None
        };
        let transfer_id = format!(
            "projection-{}-{}",
            self.inner.call_context.connection_epoch,
            next_identity(&self.inner.next_transfer)?
        );
        let transfer_timeout = self.transfer_timeout()?;
        let deadline = Instant::now() + transfer_timeout;
        let mut stream = self.projection_rpc(transfer_timeout, |mut client, timeout| {
            let mut request = tonic::Request::new(ProjectRetainedRequest {
                context: Some(self.inner.call_context.clone()),
                session: Some(SessionReference {
                    session_id: Some(session_id),
                }),
                operation_key: Some(operation_key.into()),
                inline_private_json: if staged_input.is_some() {
                    Vec::new()
                } else {
                    private_request
                },
                staged_input,
                transfer_id: Some(transfer_id.clone()),
            });
            request.set_timeout(timeout);
            async move { client.project_retained(request).await }
        })?;
        let mut validator = TransferValidator::default();
        let mut bytes = Vec::new();
        loop {
            let remaining = remaining_transfer(deadline)?;
            let projected = self
                .inner
                .runtime
                .block_on(async { tokio::time::timeout(remaining, stream.message()).await })
                .map_err(|_| WorkerConnectionError::TransferTimeout)?
                .map_err(|status| self.projection_status(status))?;
            let Some(projected) = projected else {
                break;
            };
            let Some(chunk) = projected.transfer else {
                self.fail_protocol();
                return Err(WorkerConnectionError::ProtocolFailure.into());
            };
            if chunk.transfer_id.as_deref() != Some(transfer_id.as_str()) {
                self.fail_protocol();
                return Err(WorkerConnectionError::ProtocolFailure.into());
            }
            if validator.observe(&chunk, &self.inner.call_context).is_err() {
                self.fail_protocol();
                return Err(WorkerConnectionError::ProtocolFailure.into());
            }
            if bytes
                .len()
                .checked_add(chunk.payload.len())
                .is_none_or(|length| length > declaration.max_response_bytes as usize)
            {
                self.fail_protocol();
                return Err(WorkerConnectionError::ProtocolFailure.into());
            }
            bytes.extend_from_slice(&chunk.payload);
        }
        if validator.finish().is_err() {
            self.fail_protocol();
            return Err(WorkerConnectionError::ProtocolFailure.into());
        }
        Ok(bytes)
    }

    fn reserve_pending_request(
        &self,
        sequence: u64,
        owner: &OwnerReference,
        encoded_bytes: u64,
        retryable_staged_input: Option<Arc<RetryableStagedInput>>,
        policy: prisena_format_plugin_contract::WorkerAdmissionPolicyV1,
    ) -> Result<(), WorkerConnectionError> {
        let window_id = owner
            .window_id
            .as_deref()
            .filter(|value| valid_wire_id(value, 96))
            .ok_or(WorkerConnectionError::InvalidRequest)?;
        if owner
            .owner_id
            .as_deref()
            .is_none_or(|value| !valid_wire_id(value, 96))
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let mut submissions = self
            .inner
            .submissions
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if submissions.len() >= self.inner.unretired_submissions
            || submissions
                .values()
                .filter(|submission| !submission.reconciled)
                .map(|submission| submission.encoded_bytes)
                .sum::<u64>()
                .checked_add(encoded_bytes)
                .is_none_or(|total| {
                    policy
                        .queued_parameters_mib
                        .checked_mul(prisena_format_plugin_contract::MIB)
                        .is_none_or(|limit| total > limit)
                })
            || submissions
                .values()
                .filter(|submission| !submission.reconciled)
                .count()
                >= usize::try_from(policy.queued_jobs)
                    .map_err(|_| WorkerConnectionError::InvalidConfiguration)?
            || submissions
                .values()
                .filter(|submission| {
                    !submission.reconciled
                        && submission.owner.window_id.as_deref() == Some(window_id)
                })
                .count()
                >= usize::try_from(policy.queued_jobs_per_window)
                    .map_err(|_| WorkerConnectionError::InvalidConfiguration)?
            || submissions.contains_key(&sequence)
        {
            return Err(WorkerConnectionError::CapacityExceeded);
        }
        submissions.insert(
            sequence,
            HostSubmissionRecord {
                owner: owner.clone(),
                reconciled: false,
                encoded_bytes,
                retryable_staged_input,
            },
        );
        Ok(())
    }

    fn reconcile_submission(&self, sequence: u64) {
        if let Ok(mut submissions) = self.inner.submissions.lock()
            && let Some(submission) = submissions.get_mut(&sequence)
        {
            submission.reconcile();
        }
    }

    fn abandon_submission(&self, sequence: u64) {
        if let Ok(mut submissions) = self.inner.submissions.lock() {
            submissions.remove(&sequence);
        }
    }

    fn refresh_staged_input(
        &self,
        prepared: &PreparedHostJob,
    ) -> Result<(), WorkerConnectionError> {
        let Some(retryable) = &prepared.retryable_staged_input else {
            return Ok(());
        };
        let staged_at = *retryable
            .staged_at
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if staged_at.elapsed() < STAGED_INPUT_TTL {
            return Ok(());
        }
        let bytes = retryable
            .bytes
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .clone();
        let Some(bytes) = bytes else {
            return Ok(());
        };
        let reference = self.stage_input(retryable.transfer_id.clone(), bytes.as_slice())?;
        if prepared.request.staged_input.as_ref() != Some(&reference) {
            self.fail_protocol();
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        *retryable
            .staged_at
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)? = Instant::now();
        Ok(())
    }

    fn stage_input(
        &self,
        transfer_id: String,
        bytes: &[u8],
    ) -> Result<TransferReference, WorkerConnectionError> {
        let bytes = Arc::new(bytes.to_vec());
        let digest = Sha256::digest(bytes.as_slice()).to_vec();
        let total = bytes.len() as u64;
        let context = self.inner.call_context.clone();
        let stream_bytes = Arc::clone(&bytes);
        let stream_id = transfer_id.clone();
        let stream_digest = digest.clone();
        let stream = iter(
            (0..stream_bytes.len())
                .step_by(BULK_CHUNK_PAYLOAD_BYTES)
                .enumerate()
                .map(move |(ordinal, offset)| {
                    let end = offset
                        .saturating_add(BULK_CHUNK_PAYLOAD_BYTES)
                        .min(stream_bytes.len());
                    TransferChunk {
                        context: Some(context.clone()),
                        transfer_id: Some(stream_id.clone()),
                        ordinal: ordinal as u32,
                        offset: offset as u64,
                        encoded_total: total,
                        payload: stream_bytes[offset..end].to_vec(),
                        final_chunk: end == stream_bytes.len(),
                        object_sha256: stream_digest.clone(),
                    }
                }),
        );
        let receipt = self.bulk_rpc(self.transfer_timeout()?, |mut client, timeout| {
            let mut request = tonic::Request::new(stream);
            request.set_timeout(timeout);
            async move { client.stage_input(request).await }
        })?;
        let reference = receipt
            .transfer
            .ok_or(WorkerConnectionError::ProtocolFailure)?;
        if reference.transfer_id.as_deref() != Some(transfer_id.as_str())
            || reference.encoded_bytes != total
            || reference.object_sha256 != digest
        {
            self.fail_protocol();
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        Ok(reference)
    }

    fn control_rpc<T, F, Fut>(
        &self,
        timeout: Duration,
        build: F,
    ) -> Result<T, WorkerConnectionError>
    where
        F: FnOnce(ControlLaneClient<Channel>, Duration) -> Fut,
        Fut: Future<Output = Result<tonic::Response<T>, Status>>,
    {
        if !self.is_live() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        let client = self
            .inner
            .control
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .clone();
        self.inner
            .runtime
            .block_on(async { tokio::time::timeout(timeout, build(client, timeout)).await })
            .map_err(|_| WorkerConnectionError::ControlTimeout)?
            .map_err(map_rpc_status)
            .map(tonic::Response::into_inner)
    }

    fn bulk_rpc<T, F, Fut>(&self, timeout: Duration, build: F) -> Result<T, WorkerConnectionError>
    where
        F: FnOnce(BulkLaneClient<Channel>, Duration) -> Fut,
        Fut: Future<Output = Result<tonic::Response<T>, Status>>,
    {
        if !self.is_live() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        let client = self
            .inner
            .bulk
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .clone();
        self.inner
            .runtime
            .block_on(async { tokio::time::timeout(timeout, build(client, timeout)).await })
            .map_err(|_| WorkerConnectionError::TransferTimeout)?
            .map_err(map_bulk_status)
            .map(tonic::Response::into_inner)
    }

    fn projection_status(&self, status: Status) -> RetainedProjectionError {
        let error = map_projection_status(status);
        if matches!(
            error,
            RetainedProjectionError::Transport(WorkerConnectionError::ProtocolFailure)
        ) {
            self.fail_protocol();
        }
        error
    }

    fn projection_rpc<T, F, Fut>(
        &self,
        timeout: Duration,
        build: F,
    ) -> Result<T, RetainedProjectionError>
    where
        F: FnOnce(BulkLaneClient<Channel>, Duration) -> Fut,
        Fut: Future<Output = Result<tonic::Response<T>, Status>>,
    {
        if !self.is_live() {
            return Err(WorkerConnectionError::WorkerLost.into());
        }
        let client = self
            .inner
            .bulk
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .clone();
        self.inner
            .runtime
            .block_on(async { tokio::time::timeout(timeout, build(client, timeout)).await })
            .map_err(|_| WorkerConnectionError::TransferTimeout)?
            .map_err(|status| self.projection_status(status))
            .map(tonic::Response::into_inner)
    }

    fn fail_protocol(&self) {
        self.inner.live.store(false, Ordering::Release);
        self.inner.retire_lanes();
    }

    pub fn shutdown(&self) -> Result<(), WorkerConnectionError> {
        self.shutdown_until(Instant::now() + self.shutdown_timeout()?)
    }

    pub(crate) fn shutdown_timeout(&self) -> Result<Duration, WorkerConnectionError> {
        let policy = self
            .inner
            .policies
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        policy
            .maximum_accepted_cancel_drain_seconds
            .max(1)
            .checked_add(policy.acknowledged_settings.control_timeout_seconds)
            .map(Duration::from_secs)
            .ok_or(WorkerConnectionError::InvalidConfiguration)
    }

    pub(crate) fn shutdown_until(&self, deadline: Instant) -> Result<(), WorkerConnectionError> {
        if self.inner.closing.swap(true, Ordering::AcqRel) {
            return if self.inner.live.load(Ordering::Acquire) {
                Err(WorkerConnectionError::ProtocolFailure)
            } else {
                Ok(())
            };
        }
        let nonce = match random_nonce() {
            Ok(nonce) => nonce,
            Err(()) => {
                self.inner.live.store(false, Ordering::Release);
                self.inner.retire_lanes();
                return Err(WorkerConnectionError::ProtocolFailure);
            }
        };
        let budget = match remaining(deadline) {
            Ok(budget) => budget,
            Err(_) => {
                self.inner.live.store(false, Ordering::Release);
                self.inner.retire_lanes();
                return Err(WorkerConnectionError::WorkerLost);
            }
        };
        let response = {
            let mut control = match self.inner.control.try_lock() {
                Ok(control) => control,
                Err(_) => {
                    self.inner.live.store(false, Ordering::Release);
                    self.inner.retire_lanes();
                    return Err(WorkerConnectionError::ProtocolFailure);
                }
            };
            let mut request = tonic::Request::new(ShutdownRequest {
                context: Some(self.inner.call_context.clone()),
                shutdown_nonce: Some(nonce.clone()),
            });
            request.set_timeout(budget);
            self.inner
                .runtime
                .block_on(async { tokio::time::timeout(budget, control.shutdown(request)).await })
        };
        let outcome = match response {
            Ok(Ok(response))
                if response.get_ref().shutdown_nonce.as_deref() == Some(nonce.as_str())
                    && response.get_ref().clean =>
            {
                Ok(())
            }
            Ok(Ok(_)) => Err(WorkerConnectionError::HandshakeMismatch),
            Ok(Err(_)) | Err(_) => Err(WorkerConnectionError::WorkerLost),
        };
        self.inner.live.store(false, Ordering::Release);
        self.inner.retire_lanes();
        outcome
    }

    pub fn abort(&self) {
        self.inner.closing.store(true, Ordering::Release);
        self.inner.live.store(false, Ordering::Release);
        self.inner.retire_lanes();
    }

    pub fn wire_counts(&self) -> WorkerWireCounts {
        WorkerWireCounts {
            control_read_bytes: self
                .inner
                .control_connector
                .read_bytes
                .load(Ordering::Acquire),
            control_written_bytes: self
                .inner
                .control_connector
                .written_bytes
                .load(Ordering::Acquire),
            bulk_read_bytes: self.inner.bulk_connector.read_bytes.load(Ordering::Acquire),
            bulk_written_bytes: self
                .inner
                .bulk_connector
                .written_bytes
                .load(Ordering::Acquire),
        }
    }
}

impl Drop for WorkerConnection {
    fn drop(&mut self) {
        if Arc::strong_count(&self.inner) == 1 && self.is_live() {
            self.abort();
        }
    }
}

pub struct HostResultStream {
    runtime: Arc<Runtime>,
    stream: tonic::Streaming<TransferChunk>,
    context: CallContext,
    inner: std::sync::Weak<ConnectionInner>,
    validator: Option<TransferValidator>,
    transfer_id: String,
    reference: ResultReference,
    deadline: Instant,
    finished: bool,
}

impl HostResultStream {
    pub fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, WorkerConnectionError> {
        if self.finished {
            return Ok(None);
        }
        let remaining = remaining_transfer(self.deadline)?;
        let chunk = self
            .runtime
            .block_on(async { tokio::time::timeout(remaining, self.stream.message()).await })
            .map_err(|_| WorkerConnectionError::TransferTimeout)?
            .map_err(map_bulk_status)?;
        let Some(chunk) = chunk else {
            let validator = self
                .validator
                .take()
                .ok_or_else(|| self.fail(WorkerConnectionError::ProtocolFailure))?;
            let transfer = validator
                .finish()
                .map_err(|_| self.fail(WorkerConnectionError::ProtocolFailure))?;
            if transfer.transfer_id != self.transfer_id
                || transfer.encoded_bytes != self.reference.encoded_bytes
                || transfer.object_sha256 != self.reference.object_sha256
            {
                return Err(self.fail(WorkerConnectionError::ProtocolFailure));
            }
            self.finished = true;
            return Ok(None);
        };
        if chunk.transfer_id.as_deref() != Some(self.transfer_id.as_str()) {
            return Err(self.fail(WorkerConnectionError::ProtocolFailure));
        }
        let Some(validator) = self.validator.as_mut() else {
            return Err(self.fail(WorkerConnectionError::ProtocolFailure));
        };
        if validator.observe(&chunk, &self.context).is_err() {
            return Err(self.fail(WorkerConnectionError::ProtocolFailure));
        }
        Ok(Some(chunk.payload))
    }

    fn fail(&self, error: WorkerConnectionError) -> WorkerConnectionError {
        if let Some(inner) = self.inner.upgrade() {
            inner.live.store(false, Ordering::Release);
            inner.retire_lanes();
        }
        error
    }
}

async fn inherited_channel(
    stream: StdUnixStream,
    counts: Arc<ConnectorCounts>,
    deadline: Duration,
) -> Result<Channel, WorkerConnectionError> {
    let stream = Arc::new(Mutex::new(Some(
        UnixStream::from_std(stream).map_err(|_| WorkerConnectionError::InvalidConfiguration)?,
    )));
    let connector = service_fn(move |_uri| {
        let result = stream
            .lock()
            .map_err(|_| io::Error::other("connector lock poisoned"))
            .and_then(|mut slot| {
                slot.take().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::NotConnected,
                        "inherited stream consumed; replacement disabled",
                    )
                })
            });
        if result.is_ok() {
            counts.supplied.fetch_add(1, Ordering::Relaxed);
        }
        let wire_counts = Arc::clone(&counts);
        async move {
            result.map(|stream| {
                TokioIo::new(CountedIo {
                    stream,
                    counts: wire_counts,
                })
            })
        }
    });
    Endpoint::from_static("http://prisena-format-worker.invalid")
        .initial_stream_window_size(HTTP2_FLOW_CONTROL_WINDOW_BYTES)
        .initial_connection_window_size(HTTP2_FLOW_CONTROL_WINDOW_BYTES)
        .http2_adaptive_window(false)
        .connect_timeout(deadline)
        .connect_with_connector(connector)
        .await
        .map_err(|_| WorkerConnectionError::HandshakeTimeout)
}

fn monitor_lane(
    inner: std::sync::Weak<ConnectionInner>,
    mut stream: tonic::Streaming<prisena_format_plugin_contract::grpc_wire::LaneWatchEvent>,
    stop: CancellationToken,
) {
    let Some(connection) = inner.upgrade() else {
        return;
    };
    let runtime = Arc::clone(&connection.runtime);
    drop(connection);
    std::thread::spawn(move || {
        runtime.block_on(async {
            tokio::select! {
                _ = stop.cancelled() => {}
                _ = stream.message() => {}
            }
        });
        stop.cancel();
        if let Some(connection) = inner.upgrade() {
            connection.live.store(false, Ordering::Release);
            connection.retire_lanes();
        }
    });
}

fn remaining(deadline: Instant) -> Result<Duration, WorkerConnectionError> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|remaining| !remaining.is_zero())
        .ok_or(WorkerConnectionError::HandshakeTimeout)
}

fn remaining_transfer(deadline: Instant) -> Result<Duration, WorkerConnectionError> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|remaining| !remaining.is_zero())
        .ok_or(WorkerConnectionError::TransferTimeout)
}

fn next_identity(counter: &AtomicU64) -> Result<u64, WorkerConnectionError> {
    counter
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |value| {
            value.checked_add(1)
        })
        .map_err(|_| WorkerConnectionError::CapacityExceeded)
}

fn binding(
    config: &WorkerConnectionConfig,
    catalog_sha256: &str,
    bootstrap_nonce: &str,
    lane: Lane,
) -> LaneBinding {
    LaneBinding {
        contract: Some(ContractIdentity {
            version: Some(config.operation_contract.operation_contract_version.clone()),
            descriptor_sha256: Some(
                config
                    .operation_contract
                    .protobuf_descriptor_sha256
                    .0
                    .clone(),
            ),
            semantic_sha256: Some(
                config
                    .operation_contract
                    .semantic_revisions_sha256
                    .0
                    .clone(),
            ),
            contract_sha256: Some(
                config
                    .operation_contract
                    .operation_contract_digest_sha256
                    .0
                    .clone(),
            ),
        }),
        catalog_sha256: Some(catalog_sha256.to_owned()),
        launch_nonce: Some(config.launch_nonce.clone()),
        worker_epoch: Some(config.process_epoch.clone()),
        bootstrap_nonce: Some(bootstrap_nonce.to_owned()),
        lane: lane as i32,
        connection_epoch: config.connection_epoch,
    }
}

fn random_nonce() -> Result<String, ()> {
    let mut bytes = [0_u8; NONCE_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| ())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn map_handshake_status(status: Status) -> WorkerConnectionError {
    match status.code() {
        Code::DeadlineExceeded | Code::Cancelled => WorkerConnectionError::HandshakeTimeout,
        Code::FailedPrecondition | Code::InvalidArgument | Code::AlreadyExists => {
            WorkerConnectionError::HandshakeMismatch
        }
        _ => WorkerConnectionError::ProtocolFailure,
    }
}

fn map_rpc_status(status: Status) -> WorkerConnectionError {
    match status.code() {
        Code::DeadlineExceeded | Code::Cancelled => WorkerConnectionError::ControlTimeout,
        Code::ResourceExhausted | Code::OutOfRange => WorkerConnectionError::CapacityExceeded,
        Code::InvalidArgument => WorkerConnectionError::InvalidRequest,
        Code::AlreadyExists => WorkerConnectionError::Conflict,
        Code::NotFound => WorkerConnectionError::NotFound,
        Code::FailedPrecondition => WorkerConnectionError::FailedPrecondition,
        Code::PermissionDenied => WorkerConnectionError::PermissionDenied,
        Code::Unavailable | Code::Unknown | Code::Internal | Code::DataLoss => {
            WorkerConnectionError::WorkerLost
        }
        _ => WorkerConnectionError::ProtocolFailure,
    }
}

fn map_bulk_status(status: Status) -> WorkerConnectionError {
    match status.code() {
        Code::DeadlineExceeded | Code::Cancelled => WorkerConnectionError::TransferTimeout,
        _ => map_rpc_status(status),
    }
}

fn decode_submission(
    prepared: &PreparedHostJob,
    reply: SubmitJobReply,
) -> Result<HostSubmission, WorkerConnectionError> {
    let disposition = SubmissionDisposition::try_from(reply.disposition)
        .ok()
        .filter(|disposition| *disposition != SubmissionDisposition::Unspecified)
        .ok_or(WorkerConnectionError::ProtocolFailure)?;
    if matches!(
        disposition,
        SubmissionDisposition::Accepted | SubmissionDisposition::Duplicate
    ) != reply.job.is_some()
        || reply.job.as_ref().is_some_and(|job| {
            job.job_id
                .as_deref()
                .is_none_or(|job_id| !valid_wire_id(job_id, 128))
        })
    {
        return Err(WorkerConnectionError::ProtocolFailure);
    }
    Ok(HostSubmission {
        submission: prepared.submission().clone(),
        disposition,
        job: reply.job,
    })
}

fn valid_submission_snapshot(
    snapshot: &SubmissionSnapshot,
    context: &CallContext,
    allow_unseen: bool,
) -> bool {
    if snapshot.failure.as_ref().is_some_and(|failure| {
        prisena_format_plugin_contract::OperationFailureV1::from_wire(failure).is_err()
    }) {
        return false;
    }
    let Some(submission) = snapshot.submission.as_ref() else {
        return false;
    };
    if submission.sequence == 0 || submission.envelope_sha256.len() != 32 {
        return false;
    }
    let state = JobState::try_from(snapshot.state).ok();
    let disposition = ResultDisposition::try_from(snapshot.result_disposition).ok();
    if allow_unseen && snapshot.job.is_none() {
        return state == Some(JobState::Unspecified)
            && disposition == Some(ResultDisposition::Unspecified)
            && GenerationOutputDisposition::try_from(snapshot.generation_output_disposition).ok()
                == Some(GenerationOutputDisposition::Unspecified)
            && snapshot.result.is_none()
            && snapshot.credential_request.is_none()
            && snapshot
                .failure
                .as_ref()
                .and_then(|failure| failure.code.as_deref())
                .is_some_and(|code| matches!(code, "unseen" | "retired" | "fenced"));
    }
    valid_job_snapshot(snapshot, context)
}

/// The checks every snapshot of a known Job passes, whether a lookup, a poll
/// or a Job channel reported it.
fn valid_job_snapshot(snapshot: &SubmissionSnapshot, context: &CallContext) -> bool {
    if snapshot.failure.as_ref().is_some_and(|failure| {
        prisena_format_plugin_contract::OperationFailureV1::from_wire(failure).is_err()
    }) {
        return false;
    }
    let state = JobState::try_from(snapshot.state).ok();
    let disposition = ResultDisposition::try_from(snapshot.result_disposition).ok();
    let Some(job_id) = snapshot
        .job
        .as_ref()
        .and_then(|job| job.job_id.as_deref())
        .filter(|job_id| valid_wire_id(job_id, 128))
    else {
        return false;
    };
    if state.is_none_or(|state| state == JobState::Unspecified)
        || disposition.is_none()
        || GenerationOutputDisposition::try_from(snapshot.generation_output_disposition).is_err()
        || snapshot
            .result
            .as_ref()
            .is_some_and(|result| !valid_result_reference(result, job_id, context))
        || snapshot.credential_request.as_ref().is_some_and(|request| {
            request.job.as_ref() != snapshot.job.as_ref()
                || request
                    .readiness_nonce
                    .as_deref()
                    .is_none_or(|value| !valid_wire_id(value, 128))
                || request
                    .source_reference
                    .as_deref()
                    .is_none_or(|value| !valid_wire_id(value, 96))
                || request
                    .connection_revision
                    .as_deref()
                    .is_none_or(|value| !valid_wire_id(value, 96))
        })
    {
        return false;
    }
    true
}

fn valid_output_authority(
    authority: &DelegatedOutputAuthority,
    declaration: &OperationDeclarationV1,
    owner: &OwnerReference,
    process_epoch: Option<&str>,
) -> bool {
    authority
        .authority_id
        .as_deref()
        .is_some_and(|value| valid_wire_id(value, 128))
        && authority
            .owner_window_id
            .as_deref()
            .is_some_and(|value| valid_wire_id(value, 128))
        && authority
            .generation_id
            .as_deref()
            .is_some_and(|value| valid_wire_id(value, 128))
        && OwnerKind::try_from(owner.kind).ok() == Some(OwnerKind::Generation)
        && authority.owner_window_id == owner.window_id
        && authority.generation_id == owner.owner_id
        && authority
            .worker_group_id
            .as_deref()
            .is_some_and(|value| valid_wire_id(value, 128))
        && authority
            .process_epoch
            .as_deref()
            .is_some_and(|value| valid_wire_id(value, 128) && Some(value) == process_epoch)
        && authority.function_id.as_deref() == Some(declaration.function_id.as_str())
        && authority.operation_key.as_deref() == Some(declaration.operation_key.as_str())
        && !authority.canonical_parent.is_empty()
        && authority.canonical_parent.len() <= prisena_format_plugin_contract::MAX_SOURCE_PATH_BYTES
        && !authority.canonical_parent.contains(&0)
        && Path::new(OsStr::from_bytes(&authority.canonical_parent)).is_absolute()
        && authority.parent_inode != 0
        && authority
            .child_name
            .as_deref()
            .is_some_and(prisena_format_plugin_contract::valid_generation_child_name_v1)
}

fn valid_result_reference(result: &ResultReference, job_id: &str, context: &CallContext) -> bool {
    result.context.as_ref() == Some(context)
        && result.job.as_ref().and_then(|job| job.job_id.as_deref()) == Some(job_id)
        && result
            .result_id
            .as_deref()
            .is_some_and(|value| valid_wire_id(value, 128))
        && result.encoded_bytes <= MAX_TRANSFER_OBJECT_BYTES
        && result.object_sha256.len() == 32
        && result.published_session.as_ref().is_none_or(|session| {
            session
                .session_id
                .as_deref()
                .is_some_and(|value| valid_wire_id(value, 96))
        })
        && result.query_run_envelope_json.as_ref().is_none_or(|bytes| {
            bytes.len() <= MAX_QUERY_RUN_ENVELOPE_BYTES
                && serde_json::from_slice::<QueryRunEnvelopeV1>(bytes)
                    .is_ok_and(|run| run.schema_version == QUERY_RUN_ENVELOPE_SCHEMA_V1)
        })
        && result
            .generation_result_envelope_json
            .as_ref()
            .is_none_or(|bytes| {
                bytes.len() <= MAX_GENERATION_RESULT_ENVELOPE_BYTES
                    && serde_json::from_slice::<GenerationResultEnvelopeV1>(bytes).is_ok_and(
                        |result| result.schema_version == GENERATION_RESULT_ENVELOPE_SCHEMA_V1,
                    )
            })
}

fn decode_ack(acknowledgement: ControlAck) -> Result<AckDisposition, WorkerConnectionError> {
    AckDisposition::try_from(acknowledgement.disposition)
        .ok()
        .filter(|disposition| *disposition != AckDisposition::Unspecified)
        .ok_or(WorkerConnectionError::ProtocolFailure)
}

fn streams_are_distinct(left: &StdUnixStream, right: &StdUnixStream) -> io::Result<bool> {
    fn identity(descriptor: RawFd) -> io::Result<(libc::dev_t, libc::ino_t, libc::mode_t)> {
        let mut status = mem::MaybeUninit::<libc::stat>::zeroed();
        if unsafe { libc::fstat(descriptor, status.as_mut_ptr()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let status = unsafe { status.assume_init() };
        Ok((status.st_dev, status.st_ino, status.st_mode))
    }
    let left = identity(left.as_raw_fd())?;
    let right = identity(right.as_raw_fd())?;
    Ok(left.2 & libc::S_IFMT == libc::S_IFSOCK
        && right.2 & libc::S_IFMT == libc::S_IFSOCK
        && (left.0, left.1) != (right.0, right.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::grpc_wire::{
        JobAck, JobEvent, JobRequest, LaneHelloReply, LaneWatchEvent, ProjectionChunk,
        RejectedJobRequest, ShutdownReply, TransferReceipt,
        bulk_lane_server::{BulkLane, BulkLaneServer},
        control_lane_server::{ControlLane, ControlLaneServer},
        job_ack, job_event,
    };
    use prisena_format_plugin_contract::{PlatformIdentity, lifecycle_test_operation_catalog_v1};

    /// A fake Worker's events in answer to one Job channel request.
    type JobScript = Arc<dyn Fn(&JobRequest) -> Vec<JobEvent> + Send + Sync>;

    #[derive(Clone, Default)]
    struct DelayedCancelServer {
        requests: Arc<Mutex<Vec<CancelJobRequest>>>,
        canceled: Arc<Mutex<BTreeSet<String>>>,
        submissions: Arc<AtomicU64>,
        projection_failure: Arc<Mutex<Option<Status>>>,
        projection_failure_in_stream: Arc<AtomicBool>,
        job_script: Arc<Mutex<Option<JobScript>>>,
    }

    // Only cancellation is under test. The real tonic server still decodes
    // requests and handles HTTP/2 deadlines over an inherited Unix stream.
    macro_rules! cancel_server {
        ($($method:ident($request:ty) -> $reply:ty),* $(,)?) => {
            #[tonic::async_trait]
            impl ControlLane for DelayedCancelServer {
                type WatchLaneStream = tokio_stream::Empty<Result<LaneWatchEvent, Status>>;

                async fn watch_lane(
                    &self,
                    _: tonic::Request<WatchLaneRequest>,
                ) -> Result<tonic::Response<Self::WatchLaneStream>, Status> {
                    Err(Status::unimplemented("not used by cancellation"))
                }

                async fn cancel_job(
                    &self,
                    request: tonic::Request<CancelJobRequest>,
                ) -> Result<tonic::Response<ControlAck>, Status> {
                    let request = request.into_inner();
                    let job = request.job.as_ref().and_then(|job| job.job_id.clone())
                        .ok_or_else(|| Status::invalid_argument("known Job required"))?;
                    self.requests.lock().unwrap().push(request);
                    let first = self.canceled.lock().unwrap().insert(job);
                    if first {
                        // Apply the cancel, then lose its acknowledgement to
                        // the caller's one-second control-call deadline.
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                    Ok(tonic::Response::new(ControlAck {
                        disposition: if first { AckDisposition::Fenced } else { AckDisposition::AlreadyApplied } as i32,
                        state_revision: None,
                    }))
                }

                async fn submit_job(
                    &self,
                    _: tonic::Request<SubmitJobRequest>,
                ) -> Result<tonic::Response<SubmitJobReply>, Status> {
                    self.submissions.fetch_add(1, Ordering::SeqCst);
                    Err(Status::unimplemented("recovery must not submit"))
                }

                type RunJobsStream =
                    Pin<Box<dyn tokio_stream::Stream<Item = Result<JobEvent, Status>> + Send>>;

                async fn run_jobs(
                    &self,
                    request: tonic::Request<tonic::Streaming<JobRequest>>,
                ) -> Result<tonic::Response<Self::RunJobsStream>, Status> {
                    let script = self
                        .job_script
                        .lock()
                        .unwrap()
                        .clone()
                        .ok_or_else(|| Status::unimplemented("not used by cancellation"))?;
                    let mut requests = request.into_inner();
                    let (events, received) = tokio::sync::mpsc::channel(8);
                    tokio::spawn(async move {
                        while let Ok(Some(request)) = requests.message().await {
                            for event in script(&request) {
                                if events.send(Ok(event)).await.is_err() {
                                    return;
                                }
                            }
                        }
                    });
                    Ok(tonic::Response::new(Box::pin(
                        tokio_stream::wrappers::ReceiverStream::new(received),
                    )))
                }

                $(async fn $method(
                    &self,
                    _: tonic::Request<$request>,
                ) -> Result<tonic::Response<$reply>, Status> {
                    Err(Status::unimplemented("not used by cancellation"))
                })*
            }
        };
    }

    cancel_server! {
        hello(LaneHelloRequest) -> LaneHelloReply,
        lookup_submission(LookupSubmissionRequest) -> SubmissionSnapshot,
        retire_submissions(RetireSubmissionsRequest) -> ControlAck,
        poll_jobs(PollJobsRequest) -> PollJobsReply,
        supply_credentials(SupplyCredentialsRequest) -> ControlAck,
        acknowledge_result(ResultReference) -> ControlAck,
        discard_result(ResultReference) -> ControlAck,
        release_session(ReleaseSessionRequest) -> ControlAck,
        release_owner(ReleaseOwnerRequest) -> ControlAck,
        revoke_connection_revision(RevokeConnectionRevisionRequest) -> ControlAck,
        apply_admission_policy(ApplyAdmissionPolicyRequest) -> ApplyAdmissionPolicyReply,
        shutdown(ShutdownRequest) -> ShutdownReply,
    }

    #[tonic::async_trait]
    impl BulkLane for DelayedCancelServer {
        type WatchLaneStream = tokio_stream::Empty<Result<LaneWatchEvent, Status>>;
        type FetchResultStream = tokio_stream::Empty<Result<TransferChunk, Status>>;
        type ProjectRetainedStream =
            Pin<Box<dyn tokio_stream::Stream<Item = Result<ProjectionChunk, Status>> + Send>>;
        async fn hello(
            &self,
            _: tonic::Request<LaneHelloRequest>,
        ) -> Result<tonic::Response<LaneHelloReply>, Status> {
            Err(Status::unimplemented("unused"))
        }
        async fn watch_lane(
            &self,
            _: tonic::Request<WatchLaneRequest>,
        ) -> Result<tonic::Response<Self::WatchLaneStream>, Status> {
            Err(Status::unimplemented("unused"))
        }
        async fn stage_input(
            &self,
            _: tonic::Request<tonic::Streaming<TransferChunk>>,
        ) -> Result<tonic::Response<TransferReceipt>, Status> {
            Err(Status::unimplemented("unused"))
        }
        async fn fetch_result(
            &self,
            _: tonic::Request<FetchResultRequest>,
        ) -> Result<tonic::Response<Self::FetchResultStream>, Status> {
            Err(Status::unimplemented("unused"))
        }
        async fn project_retained(
            &self,
            _: tonic::Request<ProjectRetainedRequest>,
        ) -> Result<tonic::Response<Self::ProjectRetainedStream>, Status> {
            let error = self.projection_failure.lock().unwrap().clone().unwrap();
            if self.projection_failure_in_stream.load(Ordering::SeqCst) {
                Ok(tonic::Response::new(Box::pin(tokio_stream::iter([Err(
                    error,
                )]))))
            } else {
                Err(error)
            }
        }
    }

    fn delayed_cancel_connection() -> (WorkerConnection, Arc<DelayedCancelServer>) {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap(),
        );
        let (host, worker) = StdUnixStream::pair().unwrap();
        host.set_nonblocking(true).unwrap();
        worker.set_nonblocking(true).unwrap();
        let host_abort = host.try_clone().unwrap();
        let server = Arc::new(DelayedCancelServer::default());
        let service = server.as_ref().clone();
        let counts = Arc::new(ConnectorCounts::default());
        let connector_counts = Arc::clone(&counts);
        let channel = runtime.block_on(async move {
            let worker = UnixStream::from_std(worker).unwrap();
            tokio::spawn(async move {
                tonic::transport::Server::builder()
                    .add_service(ControlLaneServer::new(service.clone()))
                    .add_service(BulkLaneServer::new(service))
                    .serve_with_incoming(tokio_stream::iter([Ok::<_, io::Error>(worker)]))
                    .await
                    .unwrap();
            });
            inherited_channel(host, connector_counts, Duration::from_secs(2))
                .await
                .unwrap()
        });
        let settings = WorkerJobSettingsV1 {
            control_timeout_seconds: 1,
            ..WorkerJobSettingsV1::default()
        };
        let connection = WorkerConnection {
            inner: Arc::new(ConnectionInner {
                runtime,
                control: Mutex::new(ControlLaneClient::new(channel.clone())),
                bulk: Mutex::new(BulkLaneClient::new(channel)),
                declarations: BTreeMap::new(),
                inspection_target_kinds: Vec::new(),
                live: AtomicBool::new(true),
                closing: AtomicBool::new(false),
                control_connector: counts,
                bulk_connector: Arc::new(ConnectorCounts::default()),
                call_context: CallContext::default(),
                control_abort: Mutex::new(Some(host_abort)),
                bulk_abort: Mutex::new(None),
                monitor_stop: CancellationToken::new(),
                next_transfer: AtomicU64::new(1),
                retirement_watermark: AtomicU64::new(0),
                unretired_submissions: MAX_UNRETIRED_SUBMISSIONS,
                submissions: Mutex::new(BTreeMap::new()),
                policies: Mutex::new(HostPolicyState {
                    settings,
                    revision: 0,
                    acknowledged_settings: settings,
                    acknowledged_revision: 0,
                    maximum_accepted_cancel_drain_seconds: 0,
                }),
                descriptors: Mutex::new(None),
                job_channel: Mutex::new(None),
                job_changes: Arc::new(tokio::sync::watch::Sender::new(0)),
            }),
        };
        (connection, server)
    }

    #[test]
    fn malformed_projection_failure_fences_its_real_connection_on_both_reply_paths() {
        for trailing in [false, true] {
            let (mut connection, server) = delayed_cancel_connection();
            let declaration = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
                operating_system: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
            })
            .operations
            .into_iter()
            .find(|v| v.class == OperationClassV1::RetainedProjection)
            .unwrap();
            let operation = declaration.operation_key.clone();
            Arc::get_mut(&mut connection.inner)
                .unwrap()
                .declarations
                .insert(operation.clone(), declaration);
            server
                .projection_failure_in_stream
                .store(trailing, Ordering::SeqCst);
            *server.projection_failure.lock().unwrap() = Some(Status::with_details(
                Code::FailedPrecondition,
                prisena_format_plugin_contract::OPERATION_FAILURE_STATUS,
                vec![0xff].into(),
            ));
            assert_eq!(
                connection.project_retained(&operation, "session-1".into(), b"{}".to_vec()),
                Err(RetainedProjectionError::Transport(
                    WorkerConnectionError::ProtocolFailure
                ))
            );
            assert!(
                !connection.is_live(),
                "malformed domain failure left its transport alive (trailing={trailing})"
            );
        }
    }

    #[test]
    fn submission_failure_diagnostics_are_validated_including_unnamed_lookup_replies() {
        use prisena_format_plugin_contract::{
            OperationDiagnosticV1, OperationFailureStage, OperationFailureV1,
        };
        let failure = OperationFailureV1 {
            code: "queryPlanningFailed".into(),
            subject: "sql".into(),
            diagnostic: OperationDiagnosticV1::public_message(
                OperationFailureStage::Planning,
                "No field named missing.",
            ),
            detail_omitted: false,
        }
        .to_wire();
        let snapshot = SubmissionSnapshot {
            submission: Some(SubmissionReference {
                sequence: 1,
                envelope_sha256: vec![0; 32],
            }),
            job: Some(JobReference {
                job_id: Some("job-1".into()),
            }),
            state: JobState::Failed as i32,
            failure: Some(failure.clone()),
            ..Default::default()
        };
        let context = CallContext::default();
        assert!(valid_submission_snapshot(&snapshot, &context, false));
        for kind in 0..4 {
            let mut malformed = failure.clone();
            match kind {
                0 => malformed.diagnostic.as_mut().unwrap().stage = 99,
                1 => malformed.diagnostic.as_mut().unwrap().message = "bad\0text".into(),
                2 => malformed.diagnostic.as_mut().unwrap().message = "x".repeat(2049),
                _ => malformed.detail_omitted = true,
            }
            let mut reply = snapshot.clone();
            reply.failure = Some(malformed);
            assert!(
                !valid_submission_snapshot(&reply, &context, false),
                "accepted malformed diagnostic {kind}"
            );
            reply.job = None;
            reply.state = JobState::Unspecified as i32;
            reply.failure.as_mut().unwrap().code = Some("unseen".into());
            assert!(
                !valid_submission_snapshot(&reply, &context, true),
                "lookup accepted malformed diagnostic {kind}"
            );
        }
    }

    /// A connection to a fake Worker that answers each Job channel request
    /// with `script`, and an Open prepared on it.
    fn scripted_channel_connection(script: JobScript) -> (WorkerConnection, PreparedHostJob) {
        let (mut connection, server) = delayed_cancel_connection();
        let open = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        })
        .operations
        .into_iter()
        .find(|operation| operation.operation_key == "lifecycle.open")
        .unwrap();
        Arc::get_mut(&mut connection.inner)
            .unwrap()
            .declarations
            .insert(open.operation_key.clone(), open);
        *server.job_script.lock().unwrap() = Some(script);
        let prepared = connection
            .prepare_job(HostJobRequest {
                operation_key: "lifecycle.open".into(),
                owner: OwnerReference {
                    kind: OwnerKind::Open as i32,
                    window_id: Some("window-1".into()),
                    owner_id: Some("open-1".into()),
                },
                session_id: None,
                private_request: b"{}".to_vec(),
                source_reference: None,
                connection_revision: None,
                source_authority: None,
                output_authority: None,
            })
            .unwrap();
        (connection, prepared)
    }

    fn channel_answer(request: u64, job: Option<&str>) -> JobEvent {
        JobEvent {
            event: Some(job_event::Event::Ack(JobAck {
                request,
                job: job.map(|job_id| JobReference {
                    job_id: Some(job_id.into()),
                }),
                outcome: Some(job_ack::Outcome::Accepted(ControlAck {
                    disposition: AckDisposition::Accepted as i32,
                    state_revision: Some("job".into()),
                })),
            })),
        }
    }

    fn channel_snapshot(job_id: &str, submission: Option<SubmissionReference>) -> JobEvent {
        JobEvent {
            event: Some(job_event::Event::Snapshot(Box::new(SubmissionSnapshot {
                submission,
                job: Some(JobReference {
                    job_id: Some(job_id.into()),
                }),
                state: JobState::Queued as i32,
                ..Default::default()
            }))),
        }
    }

    #[test]
    fn a_job_channel_that_breaks_its_protocol_fails_the_connection() {
        let scripts: Vec<(&str, JobScript)> = vec![
            (
                "an answer to a later request",
                Arc::new(|request| vec![channel_answer(request.request + 1, Some("job-1"))]),
            ),
            (
                "an accepted submit without its Job",
                Arc::new(|request| vec![channel_answer(request.request, None)]),
            ),
            (
                "a snapshot of a Job it never submitted",
                Arc::new(|_| vec![channel_snapshot("job-9", None)]),
            ),
            (
                "a snapshot with a submission identity",
                Arc::new(|request| {
                    vec![
                        channel_answer(request.request, Some("job-1")),
                        channel_snapshot(
                            "job-1",
                            Some(SubmissionReference {
                                sequence: 1,
                                envelope_sha256: vec![0; 32],
                            }),
                        ),
                    ]
                }),
            ),
            (
                "a rejection with an OK status",
                Arc::new(|request| {
                    vec![JobEvent {
                        event: Some(job_event::Event::Ack(JobAck {
                            request: request.request,
                            job: None,
                            outcome: Some(job_ack::Outcome::Rejected(RejectedJobRequest {
                                code: 0,
                                message: String::new(),
                            })),
                        })),
                    }]
                }),
            ),
        ];
        for (case, script) in scripts {
            let (connection, prepared) = scripted_channel_connection(script);
            assert_eq!(
                connection.submit_on_channel(&prepared).err(),
                Some(WorkerConnectionError::ProtocolFailure),
                "{case}"
            );
            assert!(!connection.is_live(), "{case} left the connection live");
        }
    }

    #[test]
    fn an_unanswered_job_channel_request_fails_the_connection() {
        let scripts: Vec<(&str, JobScript)> = vec![
            ("no answer", Arc::new(|_| Vec::new())),
            (
                "an answer without the Job's first snapshot",
                Arc::new(|request| vec![channel_answer(request.request, Some("job-1"))]),
            ),
        ];
        for (case, script) in scripts {
            let (connection, prepared) = scripted_channel_connection(script);
            let started = Instant::now();
            assert_eq!(
                connection.submit_on_channel(&prepared).err(),
                Some(WorkerConnectionError::ControlTimeout),
                "{case}"
            );
            // The control timeout of the fake Worker's connection.
            assert!(started.elapsed() >= Duration::from_secs(1), "{case}");
            assert!(!connection.is_live(), "{case} left the connection live");
        }
    }

    #[test]
    fn observation_recovery_cancel_timeout_keeps_the_lane_and_retries_only_the_same_job() {
        let (connection, server) = delayed_cancel_connection();
        let job = JobReference {
            job_id: Some("known-job".into()),
        };
        assert_eq!(
            connection.cancel_job_for_observation_recovery(job.clone()),
            Err(WorkerConnectionError::ControlTimeout)
        );
        assert!(connection.is_live());
        assert_eq!(
            connection.cancel_job_for_observation_recovery(job.clone()),
            Ok(AckDisposition::AlreadyApplied)
        );
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(
            requests
                .iter()
                .all(|request| request.job.as_ref() == Some(&job) && request.submission.is_none())
        );
        assert_eq!(server.submissions.load(Ordering::SeqCst), 0);
        connection.abort();
    }

    #[test]
    fn ordinary_cancel_timeout_keeps_its_existing_epoch_failure_semantics() {
        let (connection, server) = delayed_cancel_connection();
        assert_eq!(
            connection.cancel_job(
                None,
                Some(JobReference {
                    job_id: Some("known-job".into())
                })
            ),
            Err(WorkerConnectionError::WorkerLost)
        );
        assert!(!connection.is_live());
        assert_eq!(server.requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn counted_io_records_completed_reads_and_writes() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let (stream, mut peer) = tokio::io::duplex(64);
        let counts = Arc::new(ConnectorCounts {
            wire_enabled: true,
            ..ConnectorCounts::default()
        });
        let mut counted = CountedIo {
            stream,
            counts: Arc::clone(&counts),
        };
        counted.write_all(b"abc").await.unwrap();
        let mut first = [0; 3];
        peer.read_exact(&mut first).await.unwrap();
        assert_eq!(&first, b"abc");

        let vectored = [IoSlice::new(b"d"), IoSlice::new(b"ef")];
        let written = counted.write_vectored(&vectored).await.unwrap();
        let mut second = vec![0; written];
        peer.read_exact(&mut second).await.unwrap();
        assert_eq!(&second, &b"def"[..written]);

        peer.write_all(b"reply").await.unwrap();
        let mut received = [0; 5];
        counted.read_exact(&mut received).await.unwrap();
        assert_eq!(&received, b"reply");
        assert_eq!(
            counts.written_bytes.load(Ordering::Acquire),
            3 + written as u64
        );
        assert_eq!(counts.read_bytes.load(Ordering::Acquire), 5);
    }

    #[test]
    fn absolute_deadline_bounds_an_unresponsive_grpc_handshake() {
        let (host_control, _worker_control) = StdUnixStream::pair().unwrap();
        let (host_bulk, _worker_bulk) = StdUnixStream::pair().unwrap();
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let catalog = lifecycle_test_operation_catalog_v1(&platform);
        let config = WorkerConnectionConfig {
            operation_contract: catalog.operation_contract.clone(),
            operation_catalog: catalog,
            launch_nonce: "1".repeat(64),
            process_epoch: "deadline-test".into(),
            connection_epoch: 1,
            selected_function_ids: BTreeSet::from([
                "parquet.generate".into(),
                "parquet.query".into(),
                "parquet.recognize".into(),
            ]),
            policy: managed_operation_protocol_policy_v1(),
            unretired_submissions: MAX_UNRETIRED_SUBMISSIONS,
        };
        let started = Instant::now();
        let outcome = WorkerConnection::connect_until(
            host_control,
            host_bulk,
            config,
            started + Duration::from_millis(100),
        );
        assert!(matches!(
            outcome,
            Err(WorkerConnectionError::HandshakeTimeout)
        ));
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
