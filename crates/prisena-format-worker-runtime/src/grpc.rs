use std::{
    future::Future,
    io,
    os::unix::net::UnixStream as StdUnixStream,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    task::{Context, Poll},
};

use futures_util::{Stream, StreamExt, stream};
use prisena_format_plugin_contract::{
    ArtifactIdentity, OperationContractIdentity, Sha256Digest,
    grpc::{
        AGGREGATE_BULK_BUFFER_BYTES, BULK_CONCURRENT_STREAMS, BULK_ENCODED_MESSAGE_BYTES,
        CONTROL_CONCURRENT_STREAMS, CONTROL_ENCODED_MESSAGE_BYTES, HTTP2_FLOW_CONTROL_WINDOW_BYTES,
        TransferValidationError, TransferValidator, valid_sha256_hex, valid_wire_id,
    },
    grpc_wire::{
        AckDisposition, ApplyAdmissionPolicyReply, ApplyAdmissionPolicyRequest, CallContext,
        CancelJobRequest, ControlAck, FetchResultRequest, JobProgress, JobReference, JobState,
        Lane, LaneBinding, LaneHelloReply, LaneHelloRequest, LaneWatchEvent,
        LookupSubmissionRequest, PollJobsReply, PollJobsRequest, ProjectRetainedRequest,
        ProjectionChunk, ReleaseOwnerRequest, ReleaseSessionRequest, ResourceReport, ResourceUsage,
        ResultReference, RetireSubmissionsRequest, RevokeConnectionRevisionRequest, ShutdownReply,
        ShutdownRequest, SubmissionSnapshot, SubmitJobReply, SubmitJobRequest,
        SupplyCredentialsRequest, TransferChunk, TransferReceipt, WatchLaneRequest,
        bulk_lane_server::{BulkLane, BulkLaneServer},
        control_lane_server::{ControlLane, ControlLaneServer},
    },
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::UnixStream,
    sync::{Semaphore, mpsc},
};
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;
use tonic::{Request, Response, Status, transport::Server};

const TRANSPORT_PROBE_RESULT_ID: &str = "transport-probe";
const TRANSPORT_PROBE_CHUNKS: u32 = 256;
const TRANSPORT_PROBE_CHUNK_BYTES: usize = 128 * 1024;
const TRANSPORT_PROBE_SHA256: [u8; 32] = [
    0xed, 0xea, 0xde, 0xc8, 0xf6, 0x38, 0x05, 0x56, 0x89, 0xd5, 0xbe, 0x63, 0xb4, 0xbc, 0xf2, 0x65,
    0x4f, 0xb6, 0x4b, 0xf9, 0x1f, 0xb6, 0x65, 0x1e, 0x9a, 0x92, 0x4f, 0x05, 0x2a, 0x9c, 0x7d, 0xb0,
];

const _: () = assert!(
    CONTROL_CONCURRENT_STREAMS as usize * CONTROL_ENCODED_MESSAGE_BYTES
        <= prisena_format_plugin_contract::grpc::AGGREGATE_CONTROL_BUFFER_BYTES
);
const _: () = assert!(
    BULK_CONCURRENT_STREAMS as usize * BULK_ENCODED_MESSAGE_BYTES <= AGGREGATE_BULK_BUFFER_BYTES
);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GrpcWorkerRuntimeConfig {
    pub operation_contract: OperationContractIdentity,
    pub operation_catalog_sha256: Sha256Digest,
    pub artifact: ArtifactIdentity,
    pub launch_nonce: String,
    pub process_epoch: String,
    pub connection_epoch: u64,
    /// Enables the non-shipping bounded bulk stream used by the lifecycle
    /// sidecar. Production workers leave this false.
    pub transport_probe: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GrpcRuntimeError {
    InvalidConfiguration,
    TransportFailure,
}

pub struct GrpcWorkerRuntime {
    control: StdUnixStream,
    bulk: StdUnixStream,
    config: GrpcWorkerRuntimeConfig,
}

struct ObservedUnixStream {
    stream: UnixStream,
    shutdown: CancellationToken,
}

impl AsyncRead for ObservedUnixStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let filled = buffer.filled().len();
        let shutdown = self.shutdown.clone();
        let result = Pin::new(&mut self.stream).poll_read(context, buffer);
        if matches!(&result, Poll::Ready(Err(_)))
            || matches!(&result, Poll::Ready(Ok(()))) && buffer.filled().len() == filled
        {
            shutdown.cancel();
        }
        result
    }
}

impl AsyncWrite for ObservedUnixStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<Result<usize, io::Error>> {
        let shutdown = self.shutdown.clone();
        let result = Pin::new(&mut self.stream).poll_write(context, buffer);
        if matches!(&result, Poll::Ready(Err(_)))
            || !buffer.is_empty() && matches!(&result, Poll::Ready(Ok(0)))
        {
            shutdown.cancel();
        }
        result
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Result<(), io::Error>> {
        let shutdown = self.shutdown.clone();
        let result = Pin::new(&mut self.stream).poll_flush(context);
        if matches!(&result, Poll::Ready(Err(_))) {
            shutdown.cancel();
        }
        result
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Result<(), io::Error>> {
        let shutdown = self.shutdown.clone();
        let result = Pin::new(&mut self.stream).poll_shutdown(context);
        if matches!(&result, Poll::Ready(Err(_))) {
            shutdown.cancel();
        }
        result
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffers: &[io::IoSlice<'_>],
    ) -> Poll<Result<usize, io::Error>> {
        let has_bytes = buffers.iter().any(|buffer| !buffer.is_empty());
        let shutdown = self.shutdown.clone();
        let result = Pin::new(&mut self.stream).poll_write_vectored(context, buffers);
        if matches!(&result, Poll::Ready(Err(_)))
            || has_bytes && matches!(&result, Poll::Ready(Ok(0)))
        {
            shutdown.cancel();
        }
        result
    }
}

impl Drop for ObservedUnixStream {
    fn drop(&mut self) {
        self.shutdown.cancel();
    }
}

impl tonic::transport::server::Connected for ObservedUnixStream {
    type ConnectInfo = ();

    fn connect_info(&self) -> Self::ConnectInfo {}
}

impl GrpcWorkerRuntime {
    pub fn new(
        control: StdUnixStream,
        bulk: StdUnixStream,
        config: GrpcWorkerRuntimeConfig,
    ) -> Result<Self, GrpcRuntimeError> {
        if control.peer_addr().and_then(|_| bulk.peer_addr()).is_err()
            || !valid_wire_id(&config.operation_contract.operation_contract_version, 96)
            || !valid_digest(&config.operation_contract.operation_contract_digest_sha256)
            || !valid_digest(&config.operation_contract.protobuf_descriptor_sha256)
            || !valid_digest(&config.operation_contract.semantic_revisions_sha256)
            || !valid_digest(&config.operation_catalog_sha256)
            || !valid_digest(&config.artifact.manifest_sha256)
            || !valid_digest(&config.artifact.content_sha256)
            || !valid_sha256_hex(&config.launch_nonce)
            || !valid_wire_id(&config.process_epoch, 96)
            || config.connection_epoch == 0
        {
            return Err(GrpcRuntimeError::InvalidConfiguration);
        }
        Ok(Self {
            control,
            bulk,
            config,
        })
    }

    pub fn run(self) -> Result<(), GrpcRuntimeError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|_| GrpcRuntimeError::TransportFailure)?;
        runtime.block_on(self.serve())
    }

    async fn serve(self) -> Result<(), GrpcRuntimeError> {
        self.control
            .set_nonblocking(true)
            .and_then(|_| self.bulk.set_nonblocking(true))
            .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
        let control_abort = self
            .control
            .try_clone()
            .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
        let bulk_abort = self
            .bulk
            .try_clone()
            .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
        let control = UnixStream::from_std(self.control)
            .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
        let bulk =
            UnixStream::from_std(self.bulk).map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
        let shutdown = CancellationToken::new();
        let lane_shutdown = shutdown.clone();
        tokio::spawn(async move {
            lane_shutdown.cancelled().await;
            let _ = control_abort.shutdown(std::net::Shutdown::Both);
            let _ = bulk_abort.shutdown(std::net::Shutdown::Both);
        });
        let shared = Arc::new(SharedState {
            expected: self.config,
            binding: tokio::sync::Mutex::new(BindingState::default()),
            shutdown: shutdown.clone(),
            cancel_calls: AtomicU32::new(0),
            revoke_calls: AtomicU32::new(0),
            bulk_buffer: Arc::new(Semaphore::new(AGGREGATE_BULK_BUFFER_BYTES)),
            bulk_generated: AtomicU32::new(0),
            bulk_waiting: AtomicBool::new(false),
            bulk_done: AtomicBool::new(false),
        });
        let control_incoming = stream::iter([Ok::<_, io::Error>(ObservedUnixStream {
            stream: control,
            shutdown: shutdown.clone(),
        })])
        .chain(stream::pending());
        let bulk_incoming = stream::iter([Ok::<_, io::Error>(ObservedUnixStream {
            stream: bulk,
            shutdown: shutdown.clone(),
        })])
        .chain(stream::pending());
        let control_server = Server::builder()
            .initial_stream_window_size(HTTP2_FLOW_CONTROL_WINDOW_BYTES)
            .initial_connection_window_size(HTTP2_FLOW_CONTROL_WINDOW_BYTES)
            .http2_adaptive_window(Some(false))
            .max_concurrent_streams(CONTROL_CONCURRENT_STREAMS)
            .concurrency_limit_per_connection(CONTROL_CONCURRENT_STREAMS as usize)
            .add_service(
                ControlLaneServer::new(ControlService(Arc::clone(&shared)))
                    .max_decoding_message_size(CONTROL_ENCODED_MESSAGE_BYTES)
                    .max_encoding_message_size(CONTROL_ENCODED_MESSAGE_BYTES),
            )
            .serve_with_incoming_shutdown(control_incoming, shutdown.clone().cancelled_owned());
        let bulk_server = Server::builder()
            .initial_stream_window_size(HTTP2_FLOW_CONTROL_WINDOW_BYTES)
            .initial_connection_window_size(HTTP2_FLOW_CONTROL_WINDOW_BYTES)
            .http2_adaptive_window(Some(false))
            .max_concurrent_streams(BULK_CONCURRENT_STREAMS)
            .concurrency_limit_per_connection(BULK_CONCURRENT_STREAMS as usize)
            .add_service(
                BulkLaneServer::new(BulkService(Arc::clone(&shared)))
                    .max_decoding_message_size(BULK_ENCODED_MESSAGE_BYTES)
                    .max_encoding_message_size(BULK_ENCODED_MESSAGE_BYTES),
            )
            .serve_with_incoming_shutdown(bulk_incoming, shutdown.cancelled_owned());
        tokio::try_join!(control_server, bulk_server)
            .map(|_| ())
            .map_err(|_| GrpcRuntimeError::TransportFailure)
    }
}

#[derive(Default)]
struct BindingState {
    bootstrap_nonce: Option<String>,
    control_bound: bool,
    bulk_bound: bool,
}

struct SharedState {
    expected: GrpcWorkerRuntimeConfig,
    binding: tokio::sync::Mutex<BindingState>,
    shutdown: CancellationToken,
    cancel_calls: AtomicU32,
    revoke_calls: AtomicU32,
    bulk_buffer: Arc<Semaphore>,
    bulk_generated: AtomicU32,
    bulk_waiting: AtomicBool,
    bulk_done: AtomicBool,
}

impl SharedState {
    async fn hello(
        &self,
        request: LaneHelloRequest,
        expected_lane: Lane,
    ) -> Result<Response<LaneHelloReply>, Status> {
        match self.admit_hello(request, expected_lane).await {
            Ok(reply) => Ok(reply),
            Err(error) => self.fence(error),
        }
    }

    async fn admit_hello(
        &self,
        request: LaneHelloRequest,
        expected_lane: Lane,
    ) -> Result<Response<LaneHelloReply>, Status> {
        let binding = request
            .binding
            .ok_or_else(|| Status::invalid_argument("lane binding is required"))?;
        self.validate_binding(&binding, expected_lane)?;
        let bootstrap_nonce = required(&binding.bootstrap_nonce, "bootstrap nonce")?;
        if !valid_sha256_hex(bootstrap_nonce) {
            return Err(Status::invalid_argument("bootstrap nonce is invalid"));
        }
        let mut state = self.binding.lock().await;
        if state
            .bootstrap_nonce
            .as_ref()
            .is_some_and(|current| current != bootstrap_nonce)
        {
            return Err(Status::failed_precondition(
                "lane bootstrap correlation mismatch",
            ));
        }
        let already_bound = match expected_lane {
            Lane::Control => &mut state.control_bound,
            Lane::Bulk => &mut state.bulk_bound,
            Lane::Unspecified => return Err(Status::invalid_argument("lane is required")),
        };
        if *already_bound {
            self.shutdown.cancel();
            return Err(Status::already_exists("lane is already bound"));
        }
        *already_bound = true;
        state.bootstrap_nonce = Some(bootstrap_nonce.to_owned());
        Ok(Response::new(LaneHelloReply {
            binding: Some(binding),
            worker_pid: std::process::id(),
        }))
    }

    fn fence<T>(&self, status: Status) -> Result<T, Status> {
        self.shutdown.cancel();
        Err(status)
    }

    fn validate_binding(&self, binding: &LaneBinding, expected_lane: Lane) -> Result<(), Status> {
        let contract = binding
            .contract
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("contract identity is required"))?;
        let artifact = binding
            .artifact
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("artifact identity is required"))?;
        let expected = &self.expected;
        if binding.lane != expected_lane as i32
            || !valid_wire_id(required(&contract.version, "contract version")?, 96)
            || required(&contract.version, "contract version")?
                != expected.operation_contract.operation_contract_version
            || !valid_sha256_hex(required(&contract.descriptor_sha256, "contract digest")?)
            || required(&contract.descriptor_sha256, "contract digest")?
                != expected.operation_contract.protobuf_descriptor_sha256.0
            || !valid_sha256_hex(required(&contract.semantic_sha256, "semantic digest")?)
            || required(&contract.semantic_sha256, "semantic digest")?
                != expected.operation_contract.semantic_revisions_sha256.0
            || !valid_sha256_hex(required(&contract.contract_sha256, "contract digest")?)
            || required(&contract.contract_sha256, "contract digest")?
                != expected
                    .operation_contract
                    .operation_contract_digest_sha256
                    .0
            || !valid_sha256_hex(required(&binding.catalog_sha256, "catalog digest")?)
            || required(&binding.catalog_sha256, "catalog digest")?
                != expected.operation_catalog_sha256.0
            || !valid_sha256_hex(required(&artifact.manifest_sha256, "manifest digest")?)
            || required(&artifact.manifest_sha256, "manifest digest")?
                != expected.artifact.manifest_sha256.0
            || !valid_sha256_hex(required(&artifact.content_sha256, "content digest")?)
            || required(&artifact.content_sha256, "content digest")?
                != expected.artifact.content_sha256.0
            || !valid_sha256_hex(required(&binding.launch_nonce, "launch nonce")?)
            || required(&binding.launch_nonce, "launch nonce")? != expected.launch_nonce
            || !valid_wire_id(required(&binding.worker_epoch, "worker epoch")?, 96)
            || required(&binding.worker_epoch, "worker epoch")? != expected.process_epoch
            || binding.connection_epoch != expected.connection_epoch
        {
            return Err(Status::failed_precondition("lane identity mismatch"));
        }
        Ok(())
    }

    async fn require_both_lanes(&self) -> Result<(), Status> {
        let state = self.binding.lock().await;
        if state.control_bound && state.bulk_bound {
            Ok(())
        } else {
            Err(Status::failed_precondition("both lanes must be bound"))
        }
    }

    async fn require_call(&self, context: Option<&CallContext>) -> Result<(), Status> {
        self.require_both_lanes().await?;
        let context = match context {
            Some(context) => context,
            None => return self.fence(Status::invalid_argument("call context is required")),
        };
        let worker_epoch = match required(&context.worker_epoch, "worker epoch") {
            Ok(worker_epoch) => worker_epoch,
            Err(error) => return self.fence(error),
        };
        if !valid_wire_id(worker_epoch, 96)
            || worker_epoch != self.expected.process_epoch
            || context.connection_epoch != self.expected.connection_epoch
        {
            return self.fence(Status::failed_precondition("call epoch mismatch"));
        }
        Ok(())
    }

    fn call_context(&self) -> CallContext {
        CallContext {
            worker_epoch: Some(self.expected.process_epoch.clone()),
            connection_epoch: self.expected.connection_epoch,
        }
    }

    async fn watch(
        &self,
        request: WatchLaneRequest,
        lane: Lane,
    ) -> Result<Response<LaneWatchStream>, Status> {
        self.require_call(request.context.as_ref()).await?;
        let nonce = match required(&request.bootstrap_nonce, "bootstrap nonce") {
            Ok(nonce) => nonce,
            Err(error) => return self.fence(error),
        };
        let state = self.binding.lock().await;
        if state.bootstrap_nonce.as_deref() != Some(nonce) {
            return self.fence(Status::failed_precondition(
                "lane bootstrap correlation mismatch",
            ));
        }
        Ok(Response::new(LaneWatchStream {
            first: Some(LaneWatchEvent {
                context: Some(self.call_context()),
                lane: lane as i32,
            }),
            cancelled: Box::pin(self.shutdown.clone().cancelled_owned()),
            shutdown: self.shutdown.clone(),
        }))
    }
}

fn required<'a>(value: &'a Option<String>, subject: &str) -> Result<&'a str, Status> {
    value
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| Status::invalid_argument(format!("{subject} is required")))
}

fn valid_digest(value: &Sha256Digest) -> bool {
    valid_sha256_hex(&value.0)
}

fn transfer_status(error: TransferValidationError) -> Status {
    match error {
        TransferValidationError::ContextMismatch => {
            Status::failed_precondition("transfer epoch mismatch")
        }
        TransferValidationError::BoundsExceeded => {
            Status::resource_exhausted("transfer exceeds a fixed bound")
        }
        TransferValidationError::DigestMismatch => {
            Status::failed_precondition("transfer digest mismatch")
        }
        TransferValidationError::Malformed | TransferValidationError::Incomplete => {
            Status::invalid_argument("malformed or incomplete transfer")
        }
    }
}

#[derive(Clone)]
struct ControlService(Arc<SharedState>);

struct LaneWatchStream {
    first: Option<LaneWatchEvent>,
    cancelled: Pin<Box<dyn Future<Output = ()> + Send + 'static>>,
    shutdown: CancellationToken,
}

impl Stream for LaneWatchStream {
    type Item = Result<LaneWatchEvent, Status>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if let Some(event) = self.first.take() {
            Poll::Ready(Some(Ok(event)))
        } else if self.cancelled.as_mut().poll(context).is_ready() {
            Poll::Ready(None)
        } else {
            Poll::Pending
        }
    }
}

impl Drop for LaneWatchStream {
    fn drop(&mut self) {
        self.shutdown.cancel();
    }
}

#[tonic::async_trait]
impl ControlLane for ControlService {
    async fn hello(
        &self,
        request: Request<LaneHelloRequest>,
    ) -> Result<Response<LaneHelloReply>, Status> {
        self.0.hello(request.into_inner(), Lane::Control).await
    }

    type WatchLaneStream = LaneWatchStream;

    async fn watch_lane(
        &self,
        request: Request<WatchLaneRequest>,
    ) -> Result<Response<Self::WatchLaneStream>, Status> {
        self.0.watch(request.into_inner(), Lane::Control).await
    }

    async fn submit_job(
        &self,
        request: Request<SubmitJobRequest>,
    ) -> Result<Response<SubmitJobReply>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        Err(Status::unimplemented("Job runtime lands in the next issue"))
    }

    async fn lookup_submission(
        &self,
        request: Request<LookupSubmissionRequest>,
    ) -> Result<Response<SubmissionSnapshot>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        Err(Status::unimplemented("Job runtime lands in the next issue"))
    }

    async fn retire_submissions(
        &self,
        request: Request<RetireSubmissionsRequest>,
    ) -> Result<Response<ControlAck>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        Err(Status::unimplemented("Job runtime lands in the next issue"))
    }

    async fn poll_jobs(
        &self,
        request: Request<PollJobsRequest>,
    ) -> Result<Response<PollJobsReply>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        if !self.0.expected.transport_probe {
            return Err(Status::unimplemented("Job runtime lands in the next issue"));
        }
        let jobs = vec![SubmissionSnapshot {
            submission: None,
            job: Some(JobReference {
                job_id: Some(TRANSPORT_PROBE_RESULT_ID.into()),
            }),
            state: JobState::Running as i32,
            result_disposition: 0,
            progress: Some(JobProgress {
                phase: Some(
                    if self.0.bulk_done.load(Ordering::Acquire) {
                        "released"
                    } else if self.0.bulk_waiting.load(Ordering::Acquire) {
                        "waiting"
                    } else {
                        "flowing"
                    }
                    .into(),
                ),
                completed: Some(self.0.bulk_generated.load(Ordering::Acquire).to_string()),
                total: Some(TRANSPORT_PROBE_CHUNKS.to_string()),
            }),
            failure: None,
            result: None,
            credential_request: None,
        }];
        Ok(Response::new(PollJobsReply { jobs }))
    }

    async fn supply_credentials(
        &self,
        request: Request<SupplyCredentialsRequest>,
    ) -> Result<Response<ControlAck>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        Err(Status::unimplemented(
            "credential jobs land in a later issue",
        ))
    }

    async fn cancel_job(
        &self,
        request: Request<CancelJobRequest>,
    ) -> Result<Response<ControlAck>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        if !self.0.expected.transport_probe {
            return Err(Status::unimplemented("Job runtime lands in the next issue"));
        }
        self.0.cancel_calls.fetch_add(1, Ordering::Relaxed);
        Ok(Response::new(ControlAck {
            disposition: AckDisposition::NotFound as i32,
            state_revision: None,
        }))
    }

    async fn acknowledge_result(
        &self,
        request: Request<ResultReference>,
    ) -> Result<Response<ControlAck>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        Err(Status::unimplemented(
            "result ownership lands in the next issue",
        ))
    }

    async fn discard_result(
        &self,
        request: Request<ResultReference>,
    ) -> Result<Response<ControlAck>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        Err(Status::unimplemented(
            "result ownership lands in the next issue",
        ))
    }

    async fn release_session(
        &self,
        request: Request<ReleaseSessionRequest>,
    ) -> Result<Response<ControlAck>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        Err(Status::unimplemented(
            "Session ownership lands in a later issue",
        ))
    }

    async fn release_owner(
        &self,
        request: Request<ReleaseOwnerRequest>,
    ) -> Result<Response<ControlAck>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        Err(Status::unimplemented(
            "owner release lands in the next issue",
        ))
    }

    async fn revoke_connection_revision(
        &self,
        request: Request<RevokeConnectionRevisionRequest>,
    ) -> Result<Response<ControlAck>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        if !self.0.expected.transport_probe {
            return Err(Status::unimplemented(
                "source revocation lands in a later issue",
            ));
        }
        self.0.revoke_calls.fetch_add(1, Ordering::Relaxed);
        Ok(Response::new(ControlAck {
            disposition: AckDisposition::Installed as i32,
            state_revision: None,
        }))
    }

    async fn apply_admission_policy(
        &self,
        request: Request<ApplyAdmissionPolicyRequest>,
    ) -> Result<Response<ApplyAdmissionPolicyReply>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        if !self.0.expected.transport_probe {
            return Err(Status::unimplemented(
                "admission policy lands in the next issue",
            ));
        }
        Ok(Response::new(ApplyAdmissionPolicyReply {
            acknowledgement: Some(ControlAck {
                disposition: AckDisposition::Accepted as i32,
                state_revision: None,
            }),
            resources: Some(ResourceReport {
                policy_revision: request.policy_revision,
                usage: vec![ResourceUsage {
                    scope: Some("transport-probe".into()),
                    resource: Some("bulk-chunks".into()),
                    in_use: u64::from(self.0.bulk_generated.load(Ordering::Acquire)),
                    reserved: 0,
                    limit: Some(u64::from(TRANSPORT_PROBE_CHUNKS)),
                }],
            }),
        }))
    }

    async fn shutdown(
        &self,
        request: Request<ShutdownRequest>,
    ) -> Result<Response<ShutdownReply>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        let nonce = required(&request.shutdown_nonce, "shutdown nonce")?.to_owned();
        if !valid_sha256_hex(&nonce) {
            return Err(Status::invalid_argument("shutdown nonce is invalid"));
        }
        let shutdown = self.0.shutdown.clone();
        tokio::spawn(async move {
            // Let tonic encode and enqueue the acknowledgement before closing
            // both watched lanes. The Job runtime will replace this transport
            // grace with its explicit shutdown/drain state machine.
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            shutdown.cancel();
        });
        Ok(Response::new(ShutdownReply {
            shutdown_nonce: Some(nonce),
            clean: true,
        }))
    }
}

#[derive(Clone)]
struct BulkService(Arc<SharedState>);

type ResultStream = Pin<Box<dyn Stream<Item = Result<TransferChunk, Status>> + Send + 'static>>;
type ProjectionStream =
    Pin<Box<dyn Stream<Item = Result<ProjectionChunk, Status>> + Send + 'static>>;

#[tonic::async_trait]
impl BulkLane for BulkService {
    async fn hello(
        &self,
        request: Request<LaneHelloRequest>,
    ) -> Result<Response<LaneHelloReply>, Status> {
        self.0.hello(request.into_inner(), Lane::Bulk).await
    }

    type WatchLaneStream = LaneWatchStream;

    async fn watch_lane(
        &self,
        request: Request<WatchLaneRequest>,
    ) -> Result<Response<Self::WatchLaneStream>, Status> {
        self.0.watch(request.into_inner(), Lane::Bulk).await
    }

    async fn stage_input(
        &self,
        request: Request<tonic::Streaming<TransferChunk>>,
    ) -> Result<Response<TransferReceipt>, Status> {
        self.0.require_both_lanes().await?;
        let mut stream = request.into_inner();
        let mut next = stream.message().await?;
        let first = next
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("transfer requires at least one chunk"))?;
        self.0.require_call(first.context.as_ref()).await?;
        if !self.0.expected.transport_probe {
            return Err(Status::unimplemented(
                "staged Job input lands in the next issue",
            ));
        }
        let expected_context = self.0.call_context();
        let mut validator = TransferValidator::default();
        while let Some(chunk) = next.take() {
            self.0.require_call(chunk.context.as_ref()).await?;
            let _buffer_permit = if chunk.payload.is_empty() {
                None
            } else {
                Some(
                    Arc::clone(&self.0.bulk_buffer)
                        .acquire_many_owned(chunk.payload.len() as u32)
                        .await
                        .map_err(|_| Status::unavailable("bulk buffer is closed"))?,
                )
            };
            validator
                .observe(&chunk, &expected_context)
                .map_err(transfer_status)?;
            next = stream.message().await?;
        }
        let transfer = validator.finish().map_err(transfer_status)?;
        Ok(Response::new(TransferReceipt {
            transfer: Some(
                prisena_format_plugin_contract::grpc_wire::TransferReference {
                    transfer_id: Some(transfer.transfer_id),
                    encoded_bytes: transfer.encoded_bytes,
                    object_sha256: transfer.object_sha256,
                },
            ),
            chunks: transfer.chunks,
        }))
    }

    type FetchResultStream = ResultStream;

    async fn fetch_result(
        &self,
        request: Request<FetchResultRequest>,
    ) -> Result<Response<Self::FetchResultStream>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        if !self.0.expected.transport_probe {
            return Err(Status::unimplemented(
                "result storage lands in the next issue",
            ));
        }
        let result = request
            .result
            .ok_or_else(|| Status::invalid_argument("result reference is required"))?;
        self.0.require_call(result.context.as_ref()).await?;
        let result = result
            .result_id
            .ok_or_else(|| Status::invalid_argument("result id is required"))?;
        if result != TRANSPORT_PROBE_RESULT_ID {
            return Err(Status::not_found("unknown result"));
        }
        let transfer_id = required(&request.transfer_id, "transfer id")?.to_owned();
        let (sender, receiver) = mpsc::channel(1);
        let state = Arc::clone(&self.0);
        state.bulk_generated.store(0, Ordering::Release);
        state.bulk_waiting.store(false, Ordering::Release);
        state.bulk_done.store(false, Ordering::Release);
        tokio::spawn(async move {
            let encoded_total = (TRANSPORT_PROBE_CHUNK_BYTES as u64)
                .saturating_mul(u64::from(TRANSPORT_PROBE_CHUNKS));
            let payload = vec![0xa5; TRANSPORT_PROBE_CHUNK_BYTES];
            let object_sha256 = TRANSPORT_PROBE_SHA256.to_vec();
            for ordinal in 0..TRANSPORT_PROBE_CHUNKS {
                state.bulk_waiting.store(true, Ordering::Release);
                let permit = tokio::select! {
                    _ = state.shutdown.cancelled() => break,
                    permit = sender.reserve() => match permit {
                        Ok(permit) => permit,
                        Err(_) => break,
                    },
                };
                state.bulk_waiting.store(false, Ordering::Release);
                permit.send(Ok(TransferChunk {
                    context: Some(state.call_context()),
                    transfer_id: Some(transfer_id.clone()),
                    ordinal,
                    offset: u64::from(ordinal) * TRANSPORT_PROBE_CHUNK_BYTES as u64,
                    encoded_total,
                    payload: payload.clone(),
                    final_chunk: ordinal + 1 == TRANSPORT_PROBE_CHUNKS,
                    object_sha256: object_sha256.clone(),
                }));
                state.bulk_generated.fetch_add(1, Ordering::Release);
            }
            state.bulk_waiting.store(false, Ordering::Release);
            state.bulk_done.store(true, Ordering::Release);
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(receiver))))
    }

    type ProjectRetainedStream = ProjectionStream;

    async fn project_retained(
        &self,
        request: Request<ProjectRetainedRequest>,
    ) -> Result<Response<Self::ProjectRetainedStream>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        Err(Status::unimplemented(
            "Session projections land in a later issue",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::grpc_wire::{
        ArtifactIdentity as WireArtifactIdentity, ContractIdentity,
    };

    fn digest(byte: char) -> Sha256Digest {
        Sha256Digest(byte.to_string().repeat(64))
    }

    fn config() -> GrpcWorkerRuntimeConfig {
        GrpcWorkerRuntimeConfig {
            operation_contract: OperationContractIdentity {
                operation_contract_version: "contract-v2".into(),
                operation_contract_digest_sha256: digest('a'),
                protobuf_descriptor_sha256: digest('b'),
                semantic_revisions_sha256: digest('c'),
            },
            operation_catalog_sha256: digest('d'),
            artifact: ArtifactIdentity {
                manifest_sha256: digest('e'),
                content_sha256: digest('f'),
            },
            launch_nonce: "1".repeat(64),
            process_epoch: "epoch".into(),
            connection_epoch: 1,
            transport_probe: false,
        }
    }

    fn binding(lane: Lane, bootstrap: &str) -> LaneBinding {
        LaneBinding {
            contract: Some(ContractIdentity {
                version: Some("contract-v2".into()),
                descriptor_sha256: Some("b".repeat(64)),
                semantic_sha256: Some("c".repeat(64)),
                contract_sha256: Some("a".repeat(64)),
            }),
            catalog_sha256: Some("d".repeat(64)),
            artifact: Some(WireArtifactIdentity {
                manifest_sha256: Some("e".repeat(64)),
                content_sha256: Some("f".repeat(64)),
            }),
            launch_nonce: Some("1".repeat(64)),
            worker_epoch: Some("epoch".into()),
            bootstrap_nonce: Some(bootstrap.into()),
            lane: lane as i32,
            connection_epoch: 1,
        }
    }

    fn new_state() -> Arc<SharedState> {
        Arc::new(SharedState {
            expected: config(),
            binding: tokio::sync::Mutex::new(BindingState::default()),
            shutdown: CancellationToken::new(),
            cancel_calls: AtomicU32::new(0),
            revoke_calls: AtomicU32::new(0),
            bulk_buffer: Arc::new(Semaphore::new(AGGREGATE_BULK_BUFFER_BYTES)),
            bulk_generated: AtomicU32::new(0),
            bulk_waiting: AtomicBool::new(false),
            bulk_done: AtomicBool::new(false),
        })
    }

    async fn bind_both(state: &SharedState) {
        let bootstrap = "4".repeat(64);
        state
            .hello(
                LaneHelloRequest {
                    binding: Some(binding(Lane::Control, &bootstrap)),
                },
                Lane::Control,
            )
            .await
            .unwrap();
        state
            .hello(
                LaneHelloRequest {
                    binding: Some(binding(Lane::Bulk, &bootstrap)),
                },
                Lane::Bulk,
            )
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn both_lanes_require_one_bootstrap_correlation() {
        let state = new_state();
        state
            .hello(
                LaneHelloRequest {
                    binding: Some(binding(Lane::Control, &"2".repeat(64))),
                },
                Lane::Control,
            )
            .await
            .unwrap();
        let error = state
            .hello(
                LaneHelloRequest {
                    binding: Some(binding(Lane::Bulk, &"3".repeat(64))),
                },
                Lane::Bulk,
            )
            .await
            .unwrap_err();
        assert_eq!(error.code(), tonic::Code::FailedPrecondition);
        assert!(state.shutdown.is_cancelled());
    }

    #[tokio::test]
    async fn wrong_lane_epoch_and_contract_fail_closed() {
        let mutations: [fn(&mut LaneBinding); 3] = [
            |binding: &mut LaneBinding| binding.lane = Lane::Bulk as i32,
            |binding: &mut LaneBinding| binding.worker_epoch = Some("old-epoch".into()),
            |binding: &mut LaneBinding| {
                binding.contract.as_mut().unwrap().descriptor_sha256 = Some("0".repeat(64));
            },
        ];
        for mutate in mutations {
            let state = new_state();
            let mut request = binding(Lane::Control, &"4".repeat(64));
            mutate(&mut request);
            let error = state
                .hello(
                    LaneHelloRequest {
                        binding: Some(request),
                    },
                    Lane::Control,
                )
                .await
                .unwrap_err();
            assert_eq!(error.code(), tonic::Code::FailedPrecondition);
            assert!(state.shutdown.is_cancelled());
        }
    }

    #[tokio::test]
    async fn missing_binding_or_bootstrap_fences_either_lane() {
        for lane in [Lane::Control, Lane::Bulk] {
            let state = new_state();
            let error = state
                .hello(LaneHelloRequest { binding: None }, lane)
                .await
                .unwrap_err();
            assert_eq!(error.code(), tonic::Code::InvalidArgument);
            assert!(state.shutdown.is_cancelled());

            let state = new_state();
            let mut missing_bootstrap = binding(lane, &"4".repeat(64));
            missing_bootstrap.bootstrap_nonce = None;
            let error = state
                .hello(
                    LaneHelloRequest {
                        binding: Some(missing_bootstrap),
                    },
                    lane,
                )
                .await
                .unwrap_err();
            assert_eq!(error.code(), tonic::Code::InvalidArgument);
            assert!(state.shutdown.is_cancelled());
        }
    }

    #[tokio::test]
    async fn every_control_call_checks_epoch_before_pending_job_behavior() {
        let state = new_state();
        bind_both(&state).await;
        let service = ControlService(Arc::clone(&state));
        let error = service
            .poll_jobs(Request::new(PollJobsRequest {
                context: Some(CallContext {
                    worker_epoch: Some("old-epoch".into()),
                    connection_epoch: 1,
                }),
                jobs: Vec::new(),
            }))
            .await
            .unwrap_err();
        assert_eq!(error.code(), tonic::Code::FailedPrecondition);
        assert!(state.shutdown.is_cancelled());

        let state = new_state();
        bind_both(&state).await;
        let service = ControlService(Arc::clone(&state));
        let error = service
            .poll_jobs(Request::new(PollJobsRequest {
                context: Some(state.call_context()),
                jobs: Vec::new(),
            }))
            .await
            .unwrap_err();
        assert_eq!(error.code(), tonic::Code::Unimplemented);
        assert!(!state.shutdown.is_cancelled());
    }
}
