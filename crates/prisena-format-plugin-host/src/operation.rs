use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io, mem,
    net::Shutdown,
    os::{
        fd::{AsRawFd, RawFd},
        unix::net::UnixStream as StdUnixStream,
    },
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use hyper_util::rt::TokioIo;
use prisena_format_plugin_contract::{
    ArtifactIdentity, CandidateAuditV1, CommitAcknowledgedV1, OperationAccountingV1,
    OperationBudgetV1, OperationCatalogV1, OperationContractIdentity, OperationDeclarationV1,
    OperationFailureCodeV1, OperationFailureV1, OperationGrantKindV1, OperationOwnerV1,
    OperationProtocolPolicyV1, STARTUP_SHUTDOWN_TIMEOUT_MILLIS,
    grpc::{
        BULK_ENCODED_MESSAGE_BYTES, CONTROL_ENCODED_MESSAGE_BYTES, HANDSHAKE_TIMEOUT_MILLIS,
        HTTP2_FLOW_CONTROL_WINDOW_BYTES, TransferValidator,
    },
    grpc_wire::{
        AckDisposition, ApplyAdmissionPolicyRequest, ArtifactIdentity as WireArtifactIdentity,
        CallContext, CancelJobRequest, ContractIdentity, ControlAck, FetchResultRequest,
        JobReference, Lane, LaneBinding, LaneHelloRequest, PolicyValue, PollJobsRequest,
        ResultReference, RevokeConnectionRevisionRequest, ShutdownRequest, SubmitJobRequest,
        TransferChunk, WatchLaneRequest, bulk_lane_client::BulkLaneClient,
        control_lane_client::ControlLaneClient,
    },
    managed_operation_protocol_policy_v1, operation_catalog_sha256, validate_operation_catalog_v1,
};
use tokio::{net::UnixStream, runtime::Runtime};
use tokio_stream::iter;
use tokio_util::sync::CancellationToken;
use tonic::{
    Code, Status,
    transport::{Channel, Endpoint},
};
use tower::service_fn;

const NONCE_BYTES: usize = 32;
const TRANSPORT_PROBE_RESULT_ID: &str = "transport-probe";

pub trait RemoteSourcePort: Send + Sync + 'static {
    fn read_range(&self, offset: u64, length: u32) -> io::Result<Vec<u8>>;
    fn list(&self, prefix: &str, limit: u16) -> io::Result<Vec<String>>;
    fn revoke(&self);
}

pub trait HelperPort: Send + Sync + 'static {
    fn invoke(&self, request: &[u8]) -> io::Result<Vec<u8>>;
    fn revoke(&self);
}

/// Transitional source/output values retained only so the non-shipping
/// selected-host crate continues to compile until the next ordered Job issue.
/// The gRPC transport never serializes or sends these values.
pub enum HostGrant {
    LocalFileRead(File),
    LocalDirectoryRead {
        directory: File,
        allowed_files: BTreeSet<String>,
    },
    RemoteRead(Arc<dyn RemoteSourcePort>),
    OutputTransaction(File),
    Helper {
        helper_id: String,
        port: Arc<dyn HelperPort>,
    },
    Spill(File),
}

impl HostGrant {
    #[allow(dead_code)]
    fn kind(&self) -> OperationGrantKindV1 {
        match self {
            Self::LocalFileRead(_) => OperationGrantKindV1::LocalFileRead,
            Self::LocalDirectoryRead { .. } => OperationGrantKindV1::LocalDirectoryRead,
            Self::RemoteRead(_) => OperationGrantKindV1::RemoteRead,
            Self::OutputTransaction(_) => OperationGrantKindV1::OutputTransaction,
            Self::Helper { .. } => OperationGrantKindV1::Helper,
            Self::Spill(_) => OperationGrantKindV1::Spill,
        }
    }
}

pub struct WorkerConnectionConfig {
    pub operation_contract: OperationContractIdentity,
    pub operation_catalog: OperationCatalogV1,
    pub artifact: ArtifactIdentity,
    pub launch_nonce: String,
    pub process_epoch: String,
    pub connection_epoch: u64,
    pub selected_function_ids: BTreeSet<String>,
    pub policy: OperationProtocolPolicyV1,
}

pub struct HostOperationRequest {
    pub operation_key: String,
    pub owner: OperationOwnerV1,
    pub private_request: Vec<u8>,
    pub budget: OperationBudgetV1,
    pub grants: Vec<HostGrant>,
    pub deadline: Duration,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostOperationOutcome {
    pub operation_id: u64,
    pub private_response: Vec<u8>,
    pub accounting: OperationAccountingV1,
    pub candidate: Option<CandidateAuditV1>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostOperationProgress {
    pub phase: String,
    pub completed: String,
    pub total: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerConnectionError {
    InvalidConfiguration,
    HandshakeTimeout,
    HandshakeMismatch,
    ProtocolFailure,
    WorkerLost,
}

pub struct WorkerConnection {
    inner: Arc<ConnectionInner>,
}

struct ConnectionInner {
    runtime: Arc<Runtime>,
    control: Mutex<ControlLaneClient<Channel>>,
    bulk: Mutex<BulkLaneClient<Channel>>,
    declarations: BTreeMap<String, OperationDeclarationV1>,
    live: AtomicBool,
    closing: AtomicBool,
    control_connector: Arc<ConnectorCounts>,
    bulk_connector: Arc<ConnectorCounts>,
    call_context: CallContext,
    control_abort: Mutex<Option<StdUnixStream>>,
    bulk_abort: Mutex<Option<StdUnixStream>>,
    monitor_stop: CancellationToken,
}

#[derive(Default)]
struct ConnectorCounts {
    attempts: AtomicU32,
    supplied: AtomicU32,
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

    pub fn is_live(&self) -> bool {
        self.inner.live.load(Ordering::Acquire) && !self.inner.closing.load(Ordering::Acquire)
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
        let control_connector = Arc::new(ConnectorCounts::default());
        let bulk_connector = Arc::new(ConnectorCounts::default());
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
            live: AtomicBool::new(true),
            closing: AtomicBool::new(false),
            control_connector,
            bulk_connector,
            call_context,
            control_abort: Mutex::new(Some(control_abort)),
            bulk_abort: Mutex::new(Some(bulk_abort)),
            monitor_stop: monitor_stop.clone(),
        });
        monitor_lane(Arc::downgrade(&inner), control_watch, monitor_stop.clone());
        monitor_lane(Arc::downgrade(&inner), bulk_watch, monitor_stop);
        Ok(Self { inner })
    }

    /// The full asynchronous Job adapter lands in the next ordered issue.
    /// Returning a typed closed result prevents the transitional selected host
    /// from inventing a legacy framed or in-process fallback.
    pub fn begin_call(&self, _: HostOperationRequest) -> Result<WorkerCall, OperationFailureV1> {
        Err(job_runtime_pending())
    }

    pub fn call(
        &self,
        _: HostOperationRequest,
    ) -> Result<HostOperationOutcome, OperationFailureV1> {
        Err(job_runtime_pending())
    }

    pub fn commit_candidate(
        &self,
        _: u64,
        _: &CandidateAuditV1,
        _: &str,
        _: &str,
    ) -> Result<CommitAcknowledgedV1, OperationFailureV1> {
        Err(job_runtime_pending())
    }

    pub fn abort_candidate(&self, _: u64, _: &str) -> Result<(), OperationFailureV1> {
        Err(job_runtime_pending())
    }

    pub fn release_subject(&self, _: u64, _: &str) -> Result<(), OperationFailureV1> {
        Err(job_runtime_pending())
    }

    pub fn shutdown(&self) -> Result<(), WorkerConnectionError> {
        self.shutdown_until(Instant::now() + Duration::from_millis(STARTUP_SHUTDOWN_TIMEOUT_MILLIS))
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

    #[doc(hidden)]
    pub fn poll_transport(&self) -> Result<(), WorkerConnectionError> {
        if !self.is_live() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        self.transport_probe_status().map(|_| ())
    }

    #[doc(hidden)]
    pub fn transport_probe_status(&self) -> Result<TransportProbeStatus, WorkerConnectionError> {
        let mut control = self
            .inner
            .control
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        let response = self
            .inner
            .runtime
            .block_on(control.poll_jobs(PollJobsRequest {
                context: Some(self.inner.call_context.clone()),
                jobs: Vec::new(),
            }))
            .map_err(|_| {
                self.inner.live.store(false, Ordering::Release);
                WorkerConnectionError::WorkerLost
            })?
            .into_inner();
        let progress = response
            .jobs
            .into_iter()
            .next()
            .and_then(|snapshot| snapshot.progress)
            .ok_or(WorkerConnectionError::ProtocolFailure)?;
        let completed = progress
            .completed
            .as_deref()
            .and_then(|value| value.parse().ok())
            .ok_or(WorkerConnectionError::ProtocolFailure)?;
        Ok(TransportProbeStatus {
            phase: progress
                .phase
                .ok_or(WorkerConnectionError::ProtocolFailure)?,
            completed,
        })
    }

    #[doc(hidden)]
    pub fn cancel_transport_probe(&self) -> Result<AckDisposition, WorkerConnectionError> {
        let mut control = self
            .inner
            .control
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        let acknowledgement = self
            .inner
            .runtime
            .block_on(control.cancel_job(CancelJobRequest {
                context: Some(self.inner.call_context.clone()),
                submission: None,
                job: Some(JobReference {
                    job_id: Some(TRANSPORT_PROBE_RESULT_ID.into()),
                }),
                cancellation_nonce: Some("transport-cancel".into()),
            }))
            .map_err(|_| WorkerConnectionError::WorkerLost)?
            .into_inner();
        decode_ack(acknowledgement)
    }

    #[doc(hidden)]
    pub fn revoke_transport_probe(&self) -> Result<AckDisposition, WorkerConnectionError> {
        let mut control = self
            .inner
            .control
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        let acknowledgement = self
            .inner
            .runtime
            .block_on(
                control.revoke_connection_revision(RevokeConnectionRevisionRequest {
                    context: Some(self.inner.call_context.clone()),
                    connection_revision: Some("transport-revision".into()),
                    revocation_nonce: Some("transport-revoke".into()),
                }),
            )
            .map_err(|_| WorkerConnectionError::WorkerLost)?
            .into_inner();
        decode_ack(acknowledgement)
    }

    #[doc(hidden)]
    pub fn oversized_control_probe(&self) -> Result<Code, WorkerConnectionError> {
        let mut control = self
            .inner
            .control
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .clone()
            .max_encoding_message_size(CONTROL_ENCODED_MESSAGE_BYTES * 2);
        let result = self.inner.runtime.block_on(control.apply_admission_policy(
            ApplyAdmissionPolicyRequest {
                context: Some(self.inner.call_context.clone()),
                policy_revision: Some("transport-oversized".into()),
                values: vec![PolicyValue {
                    key: Some("transport.payload".into()),
                    value: Some(
                        prisena_format_plugin_contract::grpc_wire::policy_value::Value::Text(
                            "x".repeat(CONTROL_ENCODED_MESSAGE_BYTES),
                        ),
                    ),
                }],
            },
        ));
        result
            .err()
            .map(|status| status.code())
            .ok_or(WorkerConnectionError::ProtocolFailure)
    }

    #[doc(hidden)]
    pub fn pending_job_probe(&self) -> Result<Code, WorkerConnectionError> {
        let mut control = self
            .inner
            .control
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        let result = self
            .inner
            .runtime
            .block_on(control.submit_job(SubmitJobRequest {
                context: Some(self.inner.call_context.clone()),
                submission: None,
                owner: None,
                session: None,
                operation_key: None,
                function_id: None,
                private_request_schema_sha256: None,
                inline_private_json: Vec::new(),
                staged_input: None,
                policy: None,
            }));
        result
            .err()
            .map(|status| status.code())
            .ok_or(WorkerConnectionError::ProtocolFailure)
    }

    #[doc(hidden)]
    pub fn stage_transport_input(
        &self,
        mut chunks: Vec<TransferChunk>,
    ) -> Result<u32, WorkerConnectionError> {
        let expected_chunks =
            u32::try_from(chunks.len()).map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        let expected_transfer = chunks.first().map(|chunk| {
            (
                chunk.transfer_id.clone(),
                chunk.encoded_total,
                chunk.object_sha256.clone(),
            )
        });
        for chunk in &mut chunks {
            if chunk.context.is_none() {
                chunk.context = Some(self.inner.call_context.clone());
            }
        }
        let mut bulk = self
            .inner
            .bulk
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        let receipt = self
            .inner
            .runtime
            .block_on(bulk.stage_input(iter(chunks)))
            .map_err(|_| WorkerConnectionError::ProtocolFailure)
            .map(|response| response.into_inner())?;
        let transfer = receipt
            .transfer
            .ok_or(WorkerConnectionError::ProtocolFailure)?;
        if receipt.chunks != expected_chunks
            || expected_transfer.is_none_or(|(id, total, digest)| {
                transfer.transfer_id != id
                    || transfer.encoded_bytes != total
                    || transfer.object_sha256 != digest
            })
        {
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        Ok(receipt.chunks)
    }

    #[doc(hidden)]
    pub fn fetch_transport_probe(&self) -> Result<WorkerBulkStream, WorkerConnectionError> {
        let mut bulk = self
            .inner
            .bulk
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        let stream = self
            .inner
            .runtime
            .block_on(bulk.fetch_result(FetchResultRequest {
                context: Some(self.inner.call_context.clone()),
                result: Some(ResultReference {
                    context: Some(self.inner.call_context.clone()),
                    job: None,
                    result_id: Some(TRANSPORT_PROBE_RESULT_ID.into()),
                }),
                transfer_id: Some("transport-fetch".into()),
            }))
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .into_inner();
        Ok(WorkerBulkStream {
            runtime: Arc::clone(&self.inner.runtime),
            stream,
            context: self.inner.call_context.clone(),
            inner: Arc::downgrade(&self.inner),
            validator: Some(TransferValidator::default()),
            finished: false,
        })
    }

    #[doc(hidden)]
    pub fn connector_counts(&self) -> ((u32, u32), (u32, u32)) {
        (
            (
                self.inner
                    .control_connector
                    .attempts
                    .load(Ordering::Acquire),
                self.inner
                    .control_connector
                    .supplied
                    .load(Ordering::Acquire),
            ),
            (
                self.inner.bulk_connector.attempts.load(Ordering::Acquire),
                self.inner.bulk_connector.supplied.load(Ordering::Acquire),
            ),
        )
    }
}

impl Drop for WorkerConnection {
    fn drop(&mut self) {
        if Arc::strong_count(&self.inner) == 1 && self.is_live() {
            self.abort();
        }
    }
}

pub struct WorkerBulkStream {
    runtime: Arc<Runtime>,
    stream: tonic::Streaming<TransferChunk>,
    context: CallContext,
    inner: std::sync::Weak<ConnectionInner>,
    validator: Option<TransferValidator>,
    finished: bool,
}

#[doc(hidden)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransportProbeStatus {
    pub phase: String,
    pub completed: u32,
}

impl WorkerBulkStream {
    #[doc(hidden)]
    pub fn next_chunk(&mut self) -> Result<Option<TransferChunk>, WorkerConnectionError> {
        if self.finished {
            return Ok(None);
        }
        let chunk = self
            .runtime
            .block_on(self.stream.message())
            .map_err(|_| self.fail(WorkerConnectionError::WorkerLost))?;
        let Some(chunk) = chunk else {
            let validator = self
                .validator
                .take()
                .ok_or_else(|| self.fail(WorkerConnectionError::ProtocolFailure))?;
            if validator.finish().is_err() {
                return Err(self.fail(WorkerConnectionError::ProtocolFailure));
            }
            self.finished = true;
            return Ok(None);
        };
        let Some(validator) = self.validator.as_mut() else {
            return Err(self.fail(WorkerConnectionError::ProtocolFailure));
        };
        if validator.observe(&chunk, &self.context).is_err() {
            return Err(self.fail(WorkerConnectionError::ProtocolFailure));
        }
        Ok(Some(chunk))
    }

    fn fail(&self, error: WorkerConnectionError) -> WorkerConnectionError {
        if let Some(inner) = self.inner.upgrade() {
            inner.live.store(false, Ordering::Release);
            inner.retire_lanes();
        }
        error
    }
}

pub struct WorkerCall {
    operation_id: u64,
}

#[derive(Clone)]
pub struct WorkerCallCancellation {
    operation_id: u64,
}

impl WorkerCallCancellation {
    pub fn operation_id(&self) -> u64 {
        self.operation_id
    }

    pub fn cancel(&self) -> Result<(), OperationFailureV1> {
        Err(job_runtime_pending())
    }
}

impl WorkerCall {
    pub fn operation_id(&self) -> u64 {
        self.operation_id
    }

    pub fn cancellation_handle(&self) -> WorkerCallCancellation {
        WorkerCallCancellation {
            operation_id: self.operation_id,
        }
    }

    pub fn cancel(&self) -> Result<(), OperationFailureV1> {
        Err(job_runtime_pending())
    }

    pub fn revoke(&self) -> Result<(), OperationFailureV1> {
        Err(job_runtime_pending())
    }

    pub fn wait(self) -> Result<HostOperationOutcome, OperationFailureV1> {
        Err(job_runtime_pending())
    }

    pub fn wait_with_progress(
        self,
        _: impl FnMut(HostOperationProgress),
    ) -> Result<HostOperationOutcome, OperationFailureV1> {
        Err(job_runtime_pending())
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
        counts.attempts.fetch_add(1, Ordering::Relaxed);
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
        async move { result.map(TokioIo::new) }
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
        artifact: Some(WireArtifactIdentity {
            manifest_sha256: Some(config.artifact.manifest_sha256.0.clone()),
            content_sha256: Some(config.artifact.content_sha256.0.clone()),
        }),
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

fn decode_ack(acknowledgement: ControlAck) -> Result<AckDisposition, WorkerConnectionError> {
    AckDisposition::try_from(acknowledgement.disposition)
        .ok()
        .filter(|disposition| *disposition != AckDisposition::Unspecified)
        .ok_or(WorkerConnectionError::ProtocolFailure)
}

fn job_runtime_pending() -> OperationFailureV1 {
    OperationFailureV1 {
        code: OperationFailureCodeV1::OperationNotSelected,
        subject: "job-runtime-pending".into(),
    }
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
    use prisena_format_plugin_contract::{
        PlatformIdentity, Sha256Digest, lifecycle_test_operation_catalog_v1,
    };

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
            artifact: ArtifactIdentity {
                manifest_sha256: Sha256Digest("a".repeat(64)),
                content_sha256: Sha256Digest("b".repeat(64)),
            },
            launch_nonce: "1".repeat(64),
            process_epoch: "deadline-test".into(),
            connection_epoch: 1,
            selected_function_ids: BTreeSet::from(["parquet.recognize".into()]),
            policy: managed_operation_protocol_policy_v1(),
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
