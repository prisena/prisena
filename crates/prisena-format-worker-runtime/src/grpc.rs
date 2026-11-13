use crate::payload::{AdapterPayload, SharedResultBytes};
use std::{
    future::Future,
    io,
    os::unix::net::{UnixDatagram as StdUnixDatagram, UnixStream as StdUnixStream},
    pin::Pin,
    sync::{Arc, Weak},
    task::{Context, Poll},
};

use futures_util::{Stream, StreamExt, stream};
use prisena_format_plugin_contract::{
    OperationCatalogV1, OperationContractIdentity, Sha256Digest,
    grpc::{
        AGGREGATE_BULK_BUFFER_BYTES, BULK_CHUNK_PAYLOAD_BYTES, BULK_CONCURRENT_STREAMS,
        BULK_ENCODED_MESSAGE_BYTES, CONTROL_CONCURRENT_STREAMS, CONTROL_ENCODED_MESSAGE_BYTES,
        HTTP2_FLOW_CONTROL_WINDOW_BYTES, TransferValidationError, TransferValidator,
        valid_sha256_hex, valid_wire_id,
    },
    grpc_wire::{
        ApplyAdmissionPolicyReply, ApplyAdmissionPolicyRequest, CallContext, ContractIdentity,
        ControlAck, DescribeHdfsOpenReply, DescribeHdfsOpenRequest, FetchResultRequest, JobRequest,
        Lane, LaneBinding, LaneHelloReply, LaneHelloRequest, LaneWatchEvent,
        ProjectRetainedRequest, ProjectionChunk, ReleaseOwnerRequest, ReleaseSessionRequest,
        RevokeConnectionRevisionRequest, ShutdownReply, ShutdownRequest, TransferChunk,
        TransferReceipt, WatchLaneRequest,
        bulk_lane_server::{BulkLane, BulkLaneServer},
        control_lane_server::{ControlLane, ControlLaneServer},
    },
    managed_operation_protocol_policy_v1, operation_catalog_sha256, validate_operation_catalog_v1,
};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::UnixStream,
    sync::{Semaphore, mpsc},
};
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::CancellationToken;
use tonic::{Request, Response, Status, transport::Server};

use crate::descriptor_lane::DescriptorInbox;
use crate::job::{
    FormatWorkerAdapter, JobRuntime, JobRuntimePolicy, ResultObject, rejecting_adapter,
};

#[cfg(test)]
use prisena_format_plugin_contract::grpc_wire::JobEvent;

mod job_channel;
#[cfg(test)]
mod known_structural_subset_tests;
mod native_retained;
mod native_runtime_retirement;
pub(crate) mod raw_control;
pub(crate) mod raw_request;
mod raw_response;
mod raw_router;

/// Exact independent fixed controls for the actual raw Job-channel source
/// plan. The separate queue/Task/backends must be quoted at their own getters.
pub(crate) fn raw_job_channel_control_requested_layouts() -> [std::alloc::Layout; 3] {
    [
        raw_request::RawRequestReader::requested_layout(),
        raw_response::RawEventsBody::requested_layout(),
        raw_router::RunJobsRouter::requested_layout(),
    ]
}

/// Exact fixed retained caller layouts for independent static source selection.
/// Quantities alone grant no codec, profile, source, constructor or payment.
pub struct NativeRetainedSourceLayouts {
    pub router: std::alloc::Layout,
    pub call: std::alloc::Layout,
    pub output: std::alloc::Layout,
    pub frame: std::alloc::Layout,
    pub envelope_work: std::alloc::Layout,
    pub borrowed_validation_work: std::alloc::Layout,
    pub projection_callback: tokio::native_current_funding::NativeBlockingTaskLayouts,
}
pub fn native_retained_source_layouts() -> NativeRetainedSourceLayouts {
    NativeRetainedSourceLayouts {
        router: native_retained::NativeBulkRouter::requested_layout(),
        call: native_retained::NativeCall::requested_layout(),
        output: native_retained::NativeOutput::requested_layout(),
        frame: native_retained::frame_layout(),
        envelope_work: std::alloc::Layout::new::<crate::retained_current::codec::Envelope>(),
        borrowed_validation_work: crate::retained_current::codec::validation_layout(),
        projection_callback: native_retained::blocking_layouts(),
    }
}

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
    pub operation_catalog: OperationCatalogV1,
    pub worker_group_id: String,
    pub launch_nonce: String,
    pub process_epoch: String,
    pub connection_epoch: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GrpcRuntimeError {
    InvalidConfiguration,
    TransportFailure,
}

pub struct GrpcWorkerRuntime {
    control: StdUnixStream,
    bulk: StdUnixStream,
    /// The descriptor lane (ADR-0165); without it a local Open is refused.
    descriptors: Option<StdUnixDatagram>,
    diagnostics: Option<Arc<prisena_worker_diagnostics::Endpoint>>,
    config: GrpcWorkerRuntimeConfig,
    policy: JobRuntimePolicy,
    adapter: Arc<dyn FormatWorkerAdapter>,
    native_current_profile: Option<crate::NativeCurrentProfileResolver>,
    native_predecode_profile: Option<crate::source_metadata::NativePredecodeSelection>,
    known_structural_preparation: bool,
    native_process_source: Option<(
        prisena_format_plugin_contract::NativeWorkerProcessSourceGrant,
        prisena_format_plugin_contract::NativeWorkerProcessSourceRequirements,
    )>,
}

struct ObservedUnixStream {
    stream: UnixStream,
    shutdown: CancellationToken,
    // SAME existing control task and existing runtime; no extra native queue,
    // task, FD, lane or startup HDFS-only heap allocation.
    control_read: Option<Arc<JobRuntime>>,
}

impl AsyncRead for ObservedUnixStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let filled = buffer.filled().len();
        let shutdown = self.shutdown.clone();
        let admission = self.control_read.as_ref().map(Arc::clone);
        let result = if let Some(admission) = admission {
            crate::control_read::poll_before_copy(&mut self.stream, context, buffer, || {
                admission.before_control_copy()
            })
        } else {
            Pin::new(&mut self.stream).poll_read(context, buffer)
        };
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
        Self::with_adapter(
            control,
            bulk,
            config,
            JobRuntimePolicy::default(),
            rejecting_adapter(),
        )
    }

    pub fn with_adapter(
        control: StdUnixStream,
        bulk: StdUnixStream,
        config: GrpcWorkerRuntimeConfig,
        policy: JobRuntimePolicy,
        adapter: Arc<dyn FormatWorkerAdapter>,
    ) -> Result<Self, GrpcRuntimeError> {
        if control.peer_addr().and_then(|_| bulk.peer_addr()).is_err()
            || !valid_wire_id(&config.operation_contract.operation_contract_version, 96)
            || !valid_digest(&config.operation_contract.operation_contract_digest_sha256)
            || !valid_digest(&config.operation_contract.protobuf_descriptor_sha256)
            || !valid_digest(&config.operation_contract.semantic_revisions_sha256)
            || config.operation_catalog.operation_contract != config.operation_contract
            || validate_operation_catalog_v1(
                &config.operation_catalog,
                &config.operation_contract,
                &managed_operation_protocol_policy_v1(),
            )
            .is_err()
            || !valid_sha256_hex(&config.launch_nonce)
            || !valid_wire_id(&config.process_epoch, 96)
            || config.connection_epoch == 0
            || policy.validate().is_err()
        {
            return Err(GrpcRuntimeError::InvalidConfiguration);
        }
        Ok(Self {
            control,
            bulk,
            descriptors: None,
            diagnostics: None,
            config,
            policy,
            adapter,
            native_current_profile: None,
            native_predecode_profile: None,
            known_structural_preparation: false,
            native_process_source: None,
        })
    }

    /// Receive the descriptors of local grants on `lane`, the datagram
    /// socket whose other end the Host sends them on.
    pub fn with_diagnostics(
        mut self,
        diagnostics: Option<Arc<prisena_worker_diagnostics::Endpoint>>,
    ) -> Self {
        self.diagnostics = diagnostics;
        self
    }

    /// Independently compiled static current profile. Default None is closed;
    /// descriptors/adapter declarations cannot supply source qualification.
    pub fn with_native_current_profile(
        mut self,
        profile: crate::NativeCurrentProfileResolver,
    ) -> Self {
        self.native_current_profile = Some(profile);
        self
    }

    /// Static source/caller qualification only. An absent resolver fails closed.
    pub fn with_native_predecode_profile(mut self, profile: crate::NativePredecodeProfile) -> Self {
        self.native_predecode_profile = Some(
            crate::source_metadata::NativePredecodeSelection::Legacy(profile),
        );
        self
    }

    /// Select the actual fully qualified raw Reading constructor family.
    ///
    /// # Safety
    /// The exact source/artifact/platform factory has completed ALL source
    /// qualification gates, including each original's independent before144
    /// raw64K body/DTO/scheduler/Task funding and both epoch stage originals.
    /// The resolver must return only those complete profiles. This method
    /// creates no profile/payment/Source proof, and no current caller selects
    /// it while the whole-source qualification factory is closed.
    pub unsafe fn with_source_qualified_raw_predecode_profile(
        mut self,
        profile: crate::NativePredecodeProfile,
    ) -> Self {
        self.native_predecode_profile =
            Some(crate::source_metadata::NativePredecodeSelection::RawReading(profile));
        self
    }

    /// Enable ONLY the source-compiled known structural financial preparation.
    /// No Reader profile/Source/Submit/readiness is selected; normal Reading
    /// resolver remains independent and absent in this finite acceptance mode.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub fn with_known_structural_preparation(mut self) -> Self {
        self.known_structural_preparation = true;
        self
    }

    pub fn with_descriptor_lane(mut self, lane: StdUnixDatagram) -> Self {
        self.descriptors = Some(lane);
        self
    }

    /// Only native.rs supplies this after actual inherited startup validation.
    pub(crate) fn with_native_process_source(
        mut self,
        source: Option<(
            prisena_format_plugin_contract::NativeWorkerProcessSourceGrant,
            prisena_format_plugin_contract::NativeWorkerProcessSourceRequirements,
        )>,
    ) -> Self {
        self.native_process_source = source;
        self
    }

    pub(crate) fn prepare_process_source(self) -> Result<PreparedGrpcRuntime, GrpcRuntimeError> {
        // Move SAME already existing memory ledger/Notify/shutdown construction
        // out of JobRuntime::new; never create a second issuer or budget.
        let shutdown = CancellationToken::new();
        let changed = Arc::new(tokio::sync::Notify::new());
        let ledger = crate::projection_memory::PayloadMemoryLedger::new(
            self.policy.owned_payload_memory_bytes,
            self.policy.owned_payload_operations,
            shutdown.clone(),
            changed.clone(),
        );
        let mut custody = None;
        let source = match self.native_process_source.as_ref() {
            Some((grant, expected)) => {
                let base = unsafe {
                    ledger.import_original_process_base(
                        grant,
                        *expected,
                        &self.config.process_epoch,
                        self.config.connection_epoch,
                        &self.config.launch_nonce,
                    )
                }
                .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
                self.adapter
                    .install_native_factory_roots(&crate::NativeFactoryBase(&base))
                    .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
                let mut pending=crate::projection_memory::NativeConnectionBaseCustody::new(crate::projection_memory::connection_base::NativeConnectionBaseLease::from_storage(base.clone_storage()));
                pending
                    .prepare_source_scopes()
                    .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
                pending
                    .prepay_process_metadata_source()
                    .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
                pending
                    .adopt_shared_root()
                    .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
                custody = Some(pending);
                Some(
                    crate::projection_memory::ProcessSourceFunding::new(base)
                        .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?,
                )
            }
            None => None,
        };
        Ok(PreparedGrpcRuntime {
            inner: self,
            ledger,
            changed,
            shutdown,
            source,
            custody,
        })
    }
    pub fn run(self) -> Result<(), GrpcRuntimeError> {
        self.prepare_process_source()?
            .run_deferred()?
            .finish_after_operation_thread()
    }

    async fn serve(
        self,
        ledger: Arc<crate::projection_memory::PayloadMemoryLedger>,
        changed: Arc<tokio::sync::Notify>,
        shutdown: CancellationToken,
        process_source: Option<crate::projection_memory::ProcessSourceFunding>,
        mut process_custody: Option<crate::projection_memory::NativeConnectionBaseCustody>,
    ) -> Result<ProcessServeExit, GrpcRuntimeError> {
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
        let lane_shutdown = shutdown.clone();
        let abort_work = match process_source.as_ref() {
            Some(source) => Some(
                source
                    .reserve_abort_lanes_work()
                    .map_err(|_| GrpcRuntimeError::TransportFailure)?,
            ),
            None => None,
        };
        let abort = abort_lanes_source(lane_shutdown, control_abort, bulk_abort);
        if let Some(source) = process_source.as_ref() {
            match unsafe {
                tokio::native_current_funding::spawn_unit_native(abort, &source.scope())
            } {
                Ok(join) => drop(join),
                Err((_error, future)) => {
                    drop(future);
                    return Err(GrpcRuntimeError::TransportFailure);
                }
            }
        } else {
            drop(tokio::spawn(abort));
        }
        drop(abort_work);
        let call_context = CallContext {
            worker_epoch: Some(self.config.process_epoch.clone()),
            connection_epoch: self.config.connection_epoch,
        };
        let jobs = JobRuntime::new_with_process_memory(
            &self.config.operation_catalog,
            self.policy,
            self.adapter,
            call_context,
            self.config.worker_group_id.clone(),
            shutdown.clone(),
            match self.descriptors {
                Some(lane) => DescriptorInbox::new(lane)
                    .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?,
                None => DescriptorInbox::default(),
            },
            Some((ledger, changed, process_source.clone())),
        )
        .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
        if let Some(profile) = self.native_current_profile {
            jobs.set_native_current_profile(profile);
        }
        if let Some(profile) = self.native_predecode_profile {
            match profile {
                crate::source_metadata::NativePredecodeSelection::Legacy(profile) => {
                    jobs.set_native_predecode_profile(profile)
                }
                crate::source_metadata::NativePredecodeSelection::RawReading(profile) => {
                    jobs.set_native_raw_predecode_profile(profile)
                }
            }
        }
        if self.known_structural_preparation {
            jobs.enable_known_structural_preparation()
                .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
        }
        if let Some(endpoint) = &self.diagnostics {
            jobs.set_diagnostic_sampler(endpoint.sampler());
        }
        if let Some(custody) = process_custody.as_mut() {
            custody
                .bind_prepaid_process_metadata_runtime(
                    Arc::as_ptr(&jobs) as usize,
                    jobs.metadata_runtime_context(),
                )
                .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
        }
        let shared_payment = match process_source.as_ref() {
            Some(source) => Some(
                source
                    .reserve_shared_state()
                    .map_err(|_| GrpcRuntimeError::TransportFailure)?,
            ),
            None => None,
        };
        let bulk_payment = match process_source.as_ref() {
            Some(source) => Some(
                source
                    .reserve_bulk_semaphore()
                    .map_err(|_| GrpcRuntimeError::TransportFailure)?,
            ),
            None => None,
        };
        let shared = Arc::new(SharedState {
            source_payment: std::mem::ManuallyDrop::new(shared_payment),
            bulk_payment: std::mem::ManuallyDrop::new(bulk_payment),
            expected: self.config,
            binding: Some(Box::new(std::sync::Mutex::new(BindingState {
                partial_base: process_custody.take().map(|c| c.into_storage()),
                ..BindingState::default()
            }))),
            shutdown: shutdown.clone(),
            jobs,
            bulk_buffer: Arc::new(Semaphore::new(AGGREGATE_BULK_BUFFER_BYTES)),
            job_channel: job_channel::JobChannelSlot::default(),
        });
        if self.native_current_profile.is_some()
            || self.native_predecode_profile.is_some()
            || self.known_structural_preparation
            || process_source.is_some()
        {
            let sink: Arc<dyn crate::job::NativeServerOriginSink> = shared.clone();
            shared
                .jobs
                .set_native_origin_sink(Arc::downgrade(&sink))
                .map_err(|_| GrpcRuntimeError::InvalidConfiguration)?;
        }
        let control_incoming = stream::iter([Ok::<_, io::Error>(ObservedUnixStream {
            stream: control,
            shutdown: shutdown.clone(),
            control_read: Some(Arc::clone(&shared.jobs)),
        })])
        .chain(stream::pending());
        let bulk_incoming = stream::iter([Ok::<_, io::Error>(ObservedUnixStream {
            stream: bulk,
            shutdown: shutdown.clone(),
            control_read: Some(Arc::clone(&shared.jobs)),
        })])
        .chain(stream::pending());
        let control_builder = if self.native_current_profile.is_some()
            || self.native_predecode_profile.is_some()
            || self.known_structural_preparation
            || process_source.is_some()
        {
            let registry: Arc<dyn tonic::transport::server::NativeCurrentReadResolver> =
                shared.jobs.clone();
            let hook = unsafe {
                tonic::transport::server::NativeCurrentReadHook::from_existing_control_registry(
                    registry,
                )
            };
            Server::builder().native_current_read_hook(hook)
        } else {
            Server::builder()
        };
        let mut control_builder = control_builder
            .initial_stream_window_size(HTTP2_FLOW_CONTROL_WINDOW_BYTES)
            .initial_connection_window_size(HTTP2_FLOW_CONTROL_WINDOW_BYTES)
            .http2_adaptive_window(Some(false))
            .max_concurrent_streams(CONTROL_CONCURRENT_STREAMS)
            .concurrency_limit_per_connection(CONTROL_CONCURRENT_STREAMS as usize);
        let control_service = ControlLaneServer::new(ControlService(Arc::clone(&shared)))
            .max_decoding_message_size(CONTROL_ENCODED_MESSAGE_BYTES)
            .max_encoding_message_size(CONTROL_ENCODED_MESSAGE_BYTES);
        let raw_source_selected =
            self.native_predecode_profile.is_some() || process_source.is_some();
        let control_shared = shared.clone();
        let control_shutdown = shutdown.clone();
        let control_funding = process_source
            .as_ref()
            .map(|source| source.server_funding());
        let control_server = async move {
            if let Some(funding) = control_funding {
                unsafe {
                    control_builder.serve_qualified_native_with_incoming_shutdown(
                        raw_router::RunJobsRouter::new(control_shared, control_service),
                        control_incoming,
                        control_shutdown.cancelled_owned(),
                        funding,
                        tonic::transport::server::NativeServerLane::Control,
                    )
                }
                .await
                .map_err(|_| GrpcRuntimeError::TransportFailure)
            } else if raw_source_selected {
                // SAFETY: this fixed selected route stays unavailable to native
                // activity until all independent Source/Task/current gates pass.
                // It keeps actual Incoming and affine fixed response data; no
                // trait/configuration alone supplies any original allowance.
                unsafe {
                    control_builder.serve_native_with_incoming_shutdown(
                        raw_router::RunJobsRouter::new(control_shared, control_service),
                        control_incoming,
                        control_shutdown.cancelled_owned(),
                    )
                }
                .await
                .map_err(|_| GrpcRuntimeError::TransportFailure)
            } else {
                control_builder
                    .add_service(control_service)
                    .serve_with_incoming_shutdown(
                        control_incoming,
                        control_shutdown.cancelled_owned(),
                    )
                    .await
                    .map_err(|_| GrpcRuntimeError::TransportFailure)
            }
        };
        let bulk_builder = if self.native_current_profile.is_some()
            || self.native_predecode_profile.is_some()
            || self.known_structural_preparation
            || process_source.is_some()
        {
            // Coerce a clone of the SAME existing registry Arc. No new carrier
            // Arc, connection, lane, task, account or opaque amount is created.
            let registry: Arc<dyn tonic::transport::server::NativeCurrentReadResolver> =
                shared.jobs.clone();
            // SAFETY: this explicit profile path remains unavailable at Ready
            // and at matching frame lookup until actual source installation.
            // It cannot emit a native scope from descriptors or peer amounts.
            let hook = unsafe {
                tonic::transport::server::NativeCurrentReadHook::from_existing_bulk_registry(
                    registry,
                )
            };
            Server::builder().native_current_read_hook(hook)
        } else {
            Server::builder()
        };
        let mut bulk_builder = bulk_builder
            .initial_stream_window_size(HTTP2_FLOW_CONTROL_WINDOW_BYTES)
            .initial_connection_window_size(HTTP2_FLOW_CONTROL_WINDOW_BYTES)
            .http2_adaptive_window(Some(false))
            .max_concurrent_streams(BULK_CONCURRENT_STREAMS)
            .concurrency_limit_per_connection(BULK_CONCURRENT_STREAMS as usize);
        let bulk_service = BulkLaneServer::new(BulkService(Arc::clone(&shared)))
            .max_decoding_message_size(BULK_ENCODED_MESSAGE_BYTES)
            .max_encoding_message_size(BULK_ENCODED_MESSAGE_BYTES);
        let retained_selected = self.native_current_profile.is_some();
        let bulk_shared = shared.clone();
        let bulk_shutdown = shutdown.clone();
        let bulk_funding = process_source
            .as_ref()
            .map(|source| source.server_funding());
        let bulk_server = async move {
            if let Some(funding) = bulk_funding {
                unsafe {
                    bulk_builder.serve_qualified_native_with_incoming_shutdown(
                        native_retained::NativeBulkRouter::new(bulk_shared, bulk_service),
                        bulk_incoming,
                        bulk_shutdown.cancelled_owned(),
                        funding,
                        tonic::transport::server::NativeServerLane::Bulk,
                    )
                }
                .await
                .map_err(|_| GrpcRuntimeError::TransportFailure)
            } else if retained_selected {
                // SAME existing Bulk connection/task/routes; native input and
                // affine output keep their actual prepaid source owners.
                unsafe {
                    bulk_builder.serve_native_with_incoming_shutdown(
                        native_retained::NativeBulkRouter::new(bulk_shared, bulk_service),
                        bulk_incoming,
                        bulk_shutdown.cancelled_owned(),
                    )
                }
                .await
                .map_err(|_| GrpcRuntimeError::TransportFailure)
            } else {
                bulk_builder
                    .add_service(bulk_service)
                    .serve_with_incoming_shutdown(bulk_incoming, bulk_shutdown.cancelled_owned())
                    .await
                    .map_err(|_| GrpcRuntimeError::TransportFailure)
            }
        };
        let result = tokio::try_join!(control_server, bulk_server)
            .map(|_| ())
            .map_err(|_| GrpcRuntimeError::TransportFailure);
        // Explicitly break every strong source origin edge while the existing
        // outer owner still exists, BEFORE source scope/physical keeper teardown.
        shared.jobs.detach_native_origin_sink();
        let origins = {
            let mut binding = shared.binding().lock().unwrap();
            std::mem::take(&mut binding.server_origins)
        };
        drop(origins);
        if process_source.is_some() {
            let custody = native_runtime_retirement::finish_for_process(shared).await?;
            Ok(ProcessServeExit {
                result,
                custody,
                drain: std::time::Duration::ZERO,
            })
        } else {
            let physical = native_runtime_retirement::finish(shared).await;
            Ok(ProcessServeExit {
                result: result.and(physical),
                custody: native_runtime_retirement::ProcessBaseRetirement::empty(),
                drain: std::time::Duration::ZERO,
            })
        }
    }
}

use prisena_format_plugin_contract::connection_control_base::RuntimeBindingStorage as BindingState;

struct SharedState {
    expected: GrpcWorkerRuntimeConfig,
    binding: Option<Box<std::sync::Mutex<BindingState>>>,
    shutdown: CancellationToken,
    jobs: Arc<JobRuntime>,
    bulk_buffer: Arc<Semaphore>,
    job_channel: job_channel::JobChannelSlot,
    source_payment: std::mem::ManuallyDrop<
        Option<crate::projection_memory::connection_base::NativeConnectionBaseLoan>,
    >,
    bulk_payment: std::mem::ManuallyDrop<
        Option<crate::projection_memory::connection_base::NativeConnectionBaseLoan>,
    >,
}

impl SharedState {
    fn binding(&self) -> &std::sync::Mutex<BindingState> {
        self.binding.as_deref().expect("actual binding controller")
    }
}
impl Drop for SharedState {
    fn drop(&mut self) {
        let Some(controller) = self.binding.take() else {
            return;
        };
        if std::thread::panicking() || controller.is_poisoned() {
            std::mem::forget(controller);
            return; // preserve WHOLE actual owner
        }
        #[allow(clippy::boxed_local)]
        #[inline(never)]
        fn unbox(value: Box<std::sync::Mutex<BindingState>>) -> std::sync::Mutex<BindingState> {
            *value
        }
        let mut binding = match unbox(controller).into_inner() {
            Ok(binding) => binding,
            Err(poison) => {
                std::mem::forget(poison.into_inner());
                return;
            }
        }; // actual controller Box AND actual selected native backend free
        let partial = binding.partial_base.take();
        drop(binding); // actual remaining origin aliases/data outside any lock
        if let Some(storage) = partial {
            let mut custody =
                crate::projection_memory::NativeConnectionBaseCustody::from_storage(storage);
            unsafe {
                custody.shared_root_physically_freed();
            }
            let _ = custody.try_retire();
        }
    }
}

impl crate::job::NativeServerOriginSink for SharedState {
    fn metadata_epilogue_permit(
        &self,
        runtime_identity: usize,
        context: &CallContext,
    ) -> Result<crate::projection_memory::NativeMetadataEpiloguePermit, crate::PayloadMemoryError>
    {
        if runtime_identity != Arc::as_ptr(&self.jobs) as usize
            || context.connection_epoch != self.expected.connection_epoch
            || context.worker_epoch.as_deref() != Some(self.expected.process_epoch.as_str())
        {
            return Err(crate::PayloadMemoryError::Foreign);
        }
        let binding = self
            .binding()
            .lock()
            .map_err(|_| crate::PayloadMemoryError::Invariant)?;
        if !binding.control_bound
            || !binding.bulk_bound
            || binding.server_origins.iter().any(Option::is_none)
        {
            return Err(crate::PayloadMemoryError::Closed);
        }
        let storage = binding
            .partial_base
            .as_ref()
            .ok_or(crate::PayloadMemoryError::Closed)?;
        let permit=crate::projection_memory::NativeConnectionBaseCustody::storage_metadata_epilogue_permit(storage,context)?;
        permit.validate(runtime_identity, context)?;
        Ok(permit)
    }

    fn capture(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        origin: tonic::transport::server::NativeConnectionOrigin,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::{NativeCurrentReadError, NativeServerLane};
        if self.shutdown.is_cancelled() {
            return Err(NativeCurrentReadError);
        }
        let index = match lane {
            NativeServerLane::Control => 0,
            NativeServerLane::Bulk => 1,
        };
        let mut binding = self.binding().lock().map_err(|_| NativeCurrentReadError)?;
        if binding.server_origins[index].is_some() {
            return Err(NativeCurrentReadError);
        }
        if binding.server_origins[1 - index]
            .as_ref()
            .is_some_and(|other| other.is_same_connection(&origin))
        {
            return Err(NativeCurrentReadError);
        }
        binding.server_origins[index] = Some(origin);
        Ok(())
    }
    fn check_raw_job_origin(
        &self,
        origin: &tonic::transport::server::NativeConnectionOrigin,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::NativeCurrentReadError;
        if self.shutdown.is_cancelled() {
            return Err(NativeCurrentReadError);
        }
        let binding = self.binding().lock().map_err(|_| NativeCurrentReadError)?;
        if !binding.server_origins[0]
            .as_ref()
            .is_some_and(|actual| actual.is_same_connection(origin))
        {
            return Err(NativeCurrentReadError);
        }
        Ok(())
    }
    fn notify_raw_read_ready(
        &self,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::NativeCurrentReadError;
        let origin = {
            let binding = self.binding().lock().map_err(|_| NativeCurrentReadError)?;
            binding.server_origins[0]
                .clone()
                .ok_or(NativeCurrentReadError)?
        };
        origin.notify_raw_read_ready()
    }
    fn process_raw_response_control_base(
        &self,
        origin: &tonic::transport::server::NativeConnectionOrigin,
    ) -> Result<
        bytes::native_funding::ConnectionControlScopeRef,
        tonic::transport::server::NativeCurrentReadError,
    > {
        use tonic::transport::server::NativeCurrentReadError as E;
        self.check_raw_job_origin(origin)?;
        let binding = self.binding().lock().map_err(|_| E)?;
        let storage = binding.partial_base.as_ref().ok_or(E)?;
        if !self.jobs.has_process_source_base_storage(storage) {
            return Err(E);
        }
        let scopes =
            crate::projection_memory::NativeConnectionBaseCustody::storage_source_scopes(storage)
                .map_err(|_| E)?;
        Ok(scopes[0].clone())
    }
    fn check_raw_stage_proof(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        proof: &tonic::transport::server::NativeRawReadStageProof,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::{
            NativeConnectionOrigin, NativeCurrentReadError, NativeServerLane,
        };
        if lane != NativeServerLane::Control
            || self.shutdown.is_cancelled()
            || proof.requested_layout() != NativeConnectionOrigin::raw_read_stage_requested_layout()
            || proof.fixed_ipc_bytes() != NativeConnectionOrigin::raw_read_stage_fixed_ipc_bytes()
        {
            return Err(NativeCurrentReadError);
        }
        let binding = self.binding().lock().map_err(|_| NativeCurrentReadError)?;
        let origin = binding.server_origins[0]
            .as_ref()
            .ok_or(NativeCurrentReadError)?;
        if !proof.is_same_connection(origin) {
            return Err(NativeCurrentReadError);
        }
        Ok(())
    }
    fn check_ping_stage_proof(
        &self,
        lane: tonic::transport::server::NativeServerLane,
        proof: &tonic::transport::server::NativePingOrdinaryStageProof,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::{NativeCurrentReadError, NativeServerLane};
        if self.shutdown.is_cancelled() {
            return Err(NativeCurrentReadError);
        }
        let index = match lane {
            NativeServerLane::Control => 0,
            NativeServerLane::Bulk => 1,
        };
        let binding = self.binding().lock().map_err(|_| NativeCurrentReadError)?;
        let origin = binding.server_origins[index]
            .as_ref()
            .ok_or(NativeCurrentReadError)?;
        if !proof.is_same_connection(origin) {
            return Err(NativeCurrentReadError);
        }
        Ok(())
    }
    fn has_origin(
        &self,
        lane: tonic::transport::server::NativeServerLane,
    ) -> Result<bool, tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::{NativeCurrentReadError, NativeServerLane};
        if self.shutdown.is_cancelled() {
            return Err(NativeCurrentReadError);
        }
        let index = match lane {
            NativeServerLane::Control => 0,
            NativeServerLane::Bulk => 1,
        };
        Ok(self
            .binding()
            .lock()
            .map_err(|_| NativeCurrentReadError)?
            .server_origins[index]
            .is_some())
    }
    fn check_partial_binding(
        &self,
        frame: &prisena_format_plugin_contract::connection_control_base::Frame<'_>,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::NativeCurrentReadError;
        if self.shutdown.is_cancelled() {
            return Err(NativeCurrentReadError);
        }
        let binding = self.binding().lock().map_err(|_| NativeCurrentReadError)?;
        if !binding.control_bound
            || !binding.bulk_bound
            || binding.generation_labels
                != [Some(frame.control_generation), Some(frame.bulk_generation)]
            || binding
                .partial_base
                .as_ref()
                .is_some_and(|storage| !self.jobs.has_process_source_base_storage(storage))
        {
            return Err(NativeCurrentReadError);
        }
        let control = binding.server_origins[0]
            .as_ref()
            .ok_or(NativeCurrentReadError)?;
        let bulk = binding.server_origins[1]
            .as_ref()
            .ok_or(NativeCurrentReadError)?;
        if control.is_same_connection(bulk) {
            return Err(NativeCurrentReadError);
        }
        Ok(())
    }
    fn install_process_base(&self) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::NativeCurrentReadError;
        let storage = {
            let mut binding = self.binding().lock().map_err(|_| NativeCurrentReadError)?;
            let storage = binding.partial_base.take().ok_or(NativeCurrentReadError)?;
            if !self.jobs.has_process_source_base_storage(&storage) {
                binding.partial_base = Some(storage);
                return Err(NativeCurrentReadError);
            }
            storage
        };
        self.install_partial(
            crate::projection_memory::NativeConnectionBaseCustody::from_storage(storage),
        )
    }
    fn install_partial_ended(
        &self,
        custody: crate::projection_memory::NativeConnectionBaseCustody,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::NativeCurrentReadError;
        let custody = std::mem::ManuallyDrop::new(custody);
        let mut binding = self.binding().lock().map_err(|_| NativeCurrentReadError)?;
        if binding.partial_base.is_some() {
            return Err(NativeCurrentReadError);
        }
        binding.partial_base = Some(std::mem::ManuallyDrop::into_inner(custody).into_storage());
        Ok(())
    }
    fn install_partial(
        &self,
        custody: crate::projection_memory::NativeConnectionBaseCustody,
    ) -> Result<(), tonic::transport::server::NativeCurrentReadError> {
        use tonic::transport::server::NativeCurrentReadError;
        // Lock/refusal/panic keeps the whole actual owner, never an inner
        // partial loan or a replacement financial envelope.
        let custody = std::mem::ManuallyDrop::new(custody);
        let mut binding = self.binding().lock().map_err(|_| NativeCurrentReadError)?;
        if binding.partial_base.is_some() {
            return Err(NativeCurrentReadError);
        }
        binding.partial_base = Some(std::mem::ManuallyDrop::into_inner(custody).into_storage());
        let scopes = crate::projection_memory::NativeConnectionBaseCustody::storage_source_scopes(
            binding
                .partial_base
                .as_ref()
                .ok_or(NativeCurrentReadError)?,
        )
        .map_err(|_| NativeCurrentReadError)?;
        let origins = [
            binding.server_origins[0]
                .as_ref()
                .ok_or(NativeCurrentReadError)?
                .clone(),
            binding.server_origins[1]
                .as_ref()
                .ok_or(NativeCurrentReadError)?
                .clone(),
        ];
        drop(binding); // no binding -> h2Inner edge
        for origin in &origins {
            origin
                .known_stream_and_frame_capacities_4_8()
                .map_err(|_| NativeCurrentReadError)?;
        }
        for (index, (origin, scope)) in origins.iter().zip(&scopes[..2]).enumerate() {
            // Actual captured source identity and its prepriced fixed outside
            // slot, never a peer label/Role/generic body choosing the payer.
            let keeper = unsafe { origin.try_adopt_inner_control(origin, scope) }
                .map_err(|_| NativeCurrentReadError)?;
            let keeper = std::mem::ManuallyDrop::new(keeper);
            {
                let mut binding = self.binding().lock().map_err(|_| NativeCurrentReadError)?;
                let partial = binding
                    .partial_base
                    .as_mut()
                    .ok_or(NativeCurrentReadError)?;
                if partial.inner_retirements[index].is_some() {
                    return Err(NativeCurrentReadError);
                }
                partial.inner_retirements[index] = Some(std::mem::ManuallyDrop::into_inner(keeper));
            } // no binding->Inner lock edge
            origin
                .try_install_known_stream_and_frame_base_4_8(scope)
                .map_err(|_| NativeCurrentReadError)?;
        }
        Ok(()) // financial partial only; caller MUST reply Unavailable
    }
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
        let mut state = self.binding().lock().unwrap();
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
        let index = match expected_lane {
            Lane::Control => 0,
            Lane::Bulk => 1,
            Lane::Unspecified => return Err(Status::invalid_argument("lane is required")),
        };
        state.generation_labels[index] = Some(
            prisena_format_plugin_contract::grpc::lane_binding_sha256(&binding),
        );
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
                != operation_catalog_sha256(&expected.operation_catalog).0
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
        let state = self.binding().lock().unwrap();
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
        let state = self.binding().lock().unwrap();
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

    async fn release_session(
        &self,
        request: Request<ReleaseSessionRequest>,
    ) -> Result<Response<ControlAck>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        let owner = request
            .owner
            .ok_or_else(|| Status::invalid_argument("owner is required"))?;
        let session = request
            .session
            .ok_or_else(|| Status::invalid_argument("Session is required"))?;
        self.0
            .jobs
            .release_session(owner, session)
            .map(Response::new)
    }

    async fn release_owner(
        &self,
        request: Request<ReleaseOwnerRequest>,
    ) -> Result<Response<ControlAck>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        let owner = request
            .owner
            .ok_or_else(|| Status::invalid_argument("owner is required"))?;
        self.0.jobs.release_owner(owner).map(Response::new)
    }

    async fn revoke_connection_revision(
        &self,
        request: Request<RevokeConnectionRevisionRequest>,
    ) -> Result<Response<ControlAck>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        self.0
            .jobs
            .revoke_connection_revision(request)
            .map(Response::new)
    }

    async fn apply_admission_policy(
        &self,
        request: Request<ApplyAdmissionPolicyRequest>,
    ) -> Result<Response<ApplyAdmissionPolicyReply>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        self.0.jobs.apply_policy(request).map(Response::new)
    }

    async fn describe_hdfs_open(
        &self,
        request: Request<DescribeHdfsOpenRequest>,
    ) -> Result<Response<DescribeHdfsOpenReply>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        let operation_key = required(&request.operation_key, "operation key")?;
        let (profile, layouts) = self.0.jobs.describe_hdfs_open(operation_key)?;
        let expected = &self.0.expected;
        let contract = &expected.operation_contract;
        Ok(Response::new(DescribeHdfsOpenReply {
            context: Some(self.0.call_context()),
            operation_key: Some(operation_key.to_owned()),
            build_id: Some(prisena_format_plugin_contract::BUILD_ID.into()),
            contract: Some(ContractIdentity {
                version: Some(contract.operation_contract_version.clone()),
                descriptor_sha256: Some(contract.protobuf_descriptor_sha256.0.clone()),
                semantic_sha256: Some(contract.semantic_revisions_sha256.0.clone()),
                contract_sha256: Some(contract.operation_contract_digest_sha256.0.clone()),
            }),
            catalog_sha256: Some(operation_catalog_sha256(&expected.operation_catalog).0),
            target_operating_system: Some(std::env::consts::OS.into()),
            target_architecture: Some(std::env::consts::ARCH.into()),
            target_pointer_width: usize::BITS,
            metadata_profile_digest: profile.metadata_profile_digest.to_vec(),
            requirements: Some(profile.requirements()),
            import_layouts: Some(layouts),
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
        let clean = self.0.jobs.shutdown().await;
        let shutdown = self.0.shutdown.clone();
        tokio::spawn(async move {
            // Let tonic encode and enqueue the acknowledgement before closing
            // both watched lanes after the Job runtime has drained.
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            shutdown.cancel();
        });
        Ok(Response::new(ShutdownReply {
            shutdown_nonce: Some(nonce),
            clean,
        }))
    }

    type RunJobsStream = job_channel::OrdinaryEventStream;

    async fn run_jobs(
        &self,
        request: Request<tonic::Streaming<JobRequest>>,
    ) -> Result<Response<Self::RunJobsStream>, Status> {
        self.0.require_both_lanes().await?;
        let channel = self.0.job_channel.claim()?;
        let (events, receiver) = mpsc::channel(job_channel::JOB_CHANNEL_EVENTS);
        tokio::spawn(job_channel::serve(
            Arc::clone(&self.0),
            channel,
            request.into_inner(),
            events,
        ));
        Ok(Response::new(job_channel::OrdinaryEventStream(
            ReceiverStream::new(receiver),
        )))
    }
}

#[derive(Clone)]
struct BulkService(Arc<SharedState>);

struct ResultTransferGuard {
    jobs: Weak<JobRuntime>,
    job_id: String,
    result_id: String,
    object: ResultObject,
    completed: bool,
}

impl Drop for ResultTransferGuard {
    fn drop(&mut self) {
        if let Some(jobs) = self.jobs.upgrade() {
            jobs.finish_result_transfer(&self.job_id, &self.result_id, self.object, self.completed);
        }
    }
}

struct GuardedTransferStream {
    inner: ReceiverStream<Result<TransferChunk, Status>>,
    _guard: ResultTransferGuard,
}

impl Stream for GuardedTransferStream {
    type Item = Result<TransferChunk, Status>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let next = Pin::new(&mut self.inner).poll_next(context);
        if matches!(next, Poll::Ready(None)) {
            self._guard.completed = true;
        }
        next
    }
}

type ResultStream = Pin<Box<dyn Stream<Item = Result<TransferChunk, Status>> + Send + 'static>>;
type ProjectionStream =
    Pin<Box<dyn Stream<Item = Result<ProjectionChunk, Status>> + Send + 'static>>;

struct StagedInputGuard {
    jobs: Weak<JobRuntime>,
    transfer_id: String,
    committed: bool,
}

impl Drop for StagedInputGuard {
    fn drop(&mut self) {
        if !self.committed
            && let Some(jobs) = self.jobs.upgrade()
        {
            jobs.abandon_staged_input(&self.transfer_id);
        }
    }
}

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
        let registration_mode=match request.metadata().get(prisena_format_plugin_contract::native_job_request_prefix::REGISTRATION_METADATA) {
            None=>false,
            Some(value) if value.as_bytes()==prisena_format_plugin_contract::native_job_request_prefix::REGISTRATION_VERSION.as_bytes()=>true,
            Some(_)=>return Err(Status::invalid_argument("unsupported ordinary request registration version")),
        };
        let mut stream = request.into_inner();
        let mut next = stream.message().await?;
        let first = next
            .as_ref()
            .ok_or_else(|| Status::invalid_argument("transfer requires at least one chunk"))?;
        self.0.require_call(first.context.as_ref()).await?;
        let transfer_id = required(&first.transfer_id, "transfer id")?.to_owned();
        self.0.jobs.reserve_staged_input(
            &transfer_id,
            first.encoded_total,
            &first.object_sha256,
        )?;
        let mut reservation = StagedInputGuard {
            jobs: Arc::downgrade(&self.0.jobs),
            transfer_id,
            committed: false,
        };
        let capacity = usize::try_from(first.encoded_total)
            .map_err(|_| Status::resource_exhausted("staged input is too large"))?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(capacity)
            .map_err(|_| Status::resource_exhausted("staged input allocation failed"))?;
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
            bytes.extend_from_slice(&chunk.payload);
            next = stream.message().await?;
        }
        let transfer = validator.finish().map_err(transfer_status)?;
        let reference = prisena_format_plugin_contract::grpc_wire::TransferReference {
            transfer_id: Some(transfer.transfer_id),
            encoded_bytes: transfer.encoded_bytes,
            object_sha256: transfer.object_sha256,
        };
        if registration_mode {
            // Same existing management stream and payload Vec. A version tag
            // cannot mint an ordinary role: validate the actual current channel
            // and complete registered role/receipt before storing the variant.
            let channel = self
                .0
                .job_channel
                .current_channel()
                .ok_or_else(|| Status::failed_precondition("Job channel is not open"))?;
            self.0
                .jobs
                .commit_ordinary_request_registration(channel, &reference, bytes)?;
        } else {
            self.0.jobs.commit_staged_input(&reference, bytes)?;
        }
        reservation.committed = true;
        Ok(Response::new(TransferReceipt {
            transfer: Some(reference),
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
        let result = request
            .result
            .ok_or_else(|| Status::invalid_argument("result reference is required"))?;
        self.0.require_call(result.context.as_ref()).await?;
        let job_id = result
            .job
            .as_ref()
            .and_then(|job| job.job_id.clone())
            .ok_or_else(|| Status::invalid_argument("result Job id is required"))?;
        let result_id = result
            .result_id
            .clone()
            .ok_or_else(|| Status::invalid_argument("result id is required"))?;
        let transfer_id = required(&request.transfer_id, "transfer id")?.to_owned();
        if !valid_wire_id(&transfer_id, 96) {
            return Err(Status::invalid_argument("transfer id is invalid"));
        }
        // An evidence chunk is one more transfer of the same result, each
        // served once (ADR-0181); absent, the Results object.
        let object = request
            .evidence_chunk
            .map_or(ResultObject::Results, ResultObject::EvidenceChunk);
        let bytes =
            self.0
                .jobs
                .result_object_with_policy(&result, result.call_policy.as_ref(), object)?;
        let receiver = transfer_stream(
            bytes,
            transfer_id,
            self.0.call_context(),
            self.0.shutdown.clone(),
        );
        Ok(Response::new(Box::pin(GuardedTransferStream {
            inner: receiver,
            _guard: ResultTransferGuard {
                jobs: Arc::downgrade(&self.0.jobs),
                job_id,
                result_id,
                object,
                completed: false,
            },
        })))
    }

    type ProjectRetainedStream = ProjectionStream;

    async fn project_retained(
        &self,
        request: Request<ProjectRetainedRequest>,
    ) -> Result<Response<Self::ProjectRetainedStream>, Status> {
        let request = request.into_inner();
        self.0.require_call(request.context.as_ref()).await?;
        let transfer_id = required(&request.transfer_id, "transfer id")?.to_owned();
        let jobs = Arc::clone(&self.0.jobs);
        let cancellation = self.0.jobs.projection_call_cancellation(&request)?;
        let mut call_guard = ProjectionCallGuard {
            cancellation: cancellation.clone(),
            completed: false,
        };
        let bytes = tokio::task::spawn_blocking(move || {
            jobs.project_retained_with_cancellation(request, cancellation)
        })
        .await
        .map_err(|_| Status::internal("projection task failed"))??;
        call_guard.completed = true;
        let receiver = projection_stream(
            bytes,
            transfer_id,
            self.0.call_context(),
            self.0.shutdown.clone(),
        );
        Ok(Response::new(Box::pin(receiver)))
    }
}

/// Cancellation belongs to this actual gRPC request, not a Query or old Open.
struct ProjectionCallGuard {
    cancellation: crate::retained_current::ProjectionCancellation,
    completed: bool,
}
impl Drop for ProjectionCallGuard {
    fn drop(&mut self) {
        if !self.completed {
            self.cancellation.cancel();
        }
    }
}

fn transfer_stream(
    bytes: SharedResultBytes,
    transfer_id: String,
    context: CallContext,
    shutdown: CancellationToken,
) -> ReceiverStream<Result<TransferChunk, Status>> {
    let (sender, receiver) = mpsc::channel(1);
    tokio::spawn(async move {
        let total = bytes.len() as u64;
        let digest = Sha256::digest(bytes.as_slice()).to_vec();
        if bytes.is_empty() {
            let _ = sender
                .send(Ok(TransferChunk {
                    context: Some(context),
                    transfer_id: Some(transfer_id),
                    ordinal: 0,
                    offset: 0,
                    encoded_total: 0,
                    payload: Vec::new(),
                    final_chunk: true,
                    object_sha256: digest,
                }))
                .await;
            return;
        }
        for (ordinal, offset) in (0..bytes.len())
            .step_by(BULK_CHUNK_PAYLOAD_BYTES)
            .enumerate()
        {
            let end = offset
                .saturating_add(BULK_CHUNK_PAYLOAD_BYTES)
                .min(bytes.len());
            let chunk = TransferChunk {
                context: Some(context.clone()),
                transfer_id: Some(transfer_id.clone()),
                ordinal: ordinal as u32,
                offset: offset as u64,
                encoded_total: total,
                payload: bytes[offset..end].to_vec(),
                final_chunk: end == bytes.len(),
                object_sha256: digest.clone(),
            };
            tokio::select! {
                _ = shutdown.cancelled() => return,
                result = sender.send(Ok(chunk)) => {
                    if result.is_err() {
                        return;
                    }
                }
            }
        }
    });
    ReceiverStream::new(receiver)
}

fn projection_stream(
    bytes: AdapterPayload,
    transfer_id: String,
    context: CallContext,
    shutdown: CancellationToken,
) -> ReceiverStream<Result<ProjectionChunk, Status>> {
    let (sender, receiver) = mpsc::channel(1);
    tokio::spawn(async move {
        let total = bytes.len() as u64;
        let digest = Sha256::digest(&bytes).to_vec();
        let offsets = if bytes.is_empty() {
            vec![0]
        } else {
            (0..bytes.len())
                .step_by(BULK_CHUNK_PAYLOAD_BYTES)
                .collect::<Vec<_>>()
        };
        for (ordinal, offset) in offsets.into_iter().enumerate() {
            let end = offset
                .saturating_add(BULK_CHUNK_PAYLOAD_BYTES)
                .min(bytes.len());
            let chunk = ProjectionChunk {
                transfer: Some(TransferChunk {
                    context: Some(context.clone()),
                    transfer_id: Some(transfer_id.clone()),
                    ordinal: ordinal as u32,
                    offset: offset as u64,
                    encoded_total: total,
                    payload: bytes[offset..end].to_vec(),
                    final_chunk: end == bytes.len(),
                    object_sha256: digest.clone(),
                }),
            };
            tokio::select! {
                _ = shutdown.cancelled() => return,
                result = sender.send(Ok(chunk)) => {
                    if result.is_err() {
                        return;
                    }
                }
            }
        }
    });
    ReceiverStream::new(receiver)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::{PlatformIdentity, lifecycle_test_operation_catalog_v1};
    use std::time::Duration;

    #[test]
    fn abandoned_projection_call_guard_cancels_its_exact_token_and_success_is_disarmed() {
        let abandoned = CancellationToken::new();
        let other = CancellationToken::new();
        drop(ProjectionCallGuard {
            cancellation: crate::retained_current::ProjectionCancellation::Ordinary(
                abandoned.clone(),
            ),
            completed: false,
        });
        assert!(abandoned.is_cancelled());
        assert!(!other.is_cancelled());
        drop(ProjectionCallGuard {
            cancellation: crate::retained_current::ProjectionCancellation::Ordinary(other.clone()),
            completed: true,
        });
        assert!(!other.is_cancelled());
    }

    struct FundedFramingOwner {
        bytes: Vec<u8>,
        _payment: crate::RetainedProjectionPermit,
    }
    impl AsRef<[u8]> for FundedFramingOwner {
        fn as_ref(&self) -> &[u8] {
            &self.bytes
        }
    }

    #[tokio::test]
    async fn actual_projection_framing_keeps_original_operation_lease_after_callback_close() {
        let bytes = BULK_CHUNK_PAYLOAD_BYTES * 3;
        let shared = std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
            .extend(std::alloc::Layout::new::<FundedFramingOwner>())
            .unwrap()
            .0
            .pad_to_align()
            .size();
        let quote = u64::try_from(bytes.checked_add(shared).unwrap()).unwrap();
        let shutdown = CancellationToken::new();
        let ledger = crate::projection_memory::ProjectionMemoryLedger::new(
            quote,
            1,
            shutdown.clone(),
            Arc::new(tokio::sync::Notify::new()),
        );
        let operation = ledger.open(CancellationToken::new()).unwrap();
        let current = operation.context();
        let payment = current.reserve(quote).unwrap();
        let original = Arc::new(FundedFramingOwner {
            bytes: vec![b'x'; bytes],
            _payment: payment,
        });
        let weak = Arc::downgrade(&original);
        let payload = AdapterPayload::from_shared_owner(original);
        drop(operation);
        assert!(matches!(
            current.reserve(0),
            Err(crate::ProjectionMemoryError::Closed)
        ));
        let mut stream = projection_stream(
            payload,
            "funded-framing".into(),
            CallContext {
                worker_epoch: Some("funded-epoch".into()),
                connection_epoch: 1,
            },
            shutdown.clone(),
        );
        let first = stream.next().await.unwrap().unwrap().transfer.unwrap();
        assert_eq!(first.payload.len(), BULK_CHUNK_PAYLOAD_BYTES);
        assert_eq!(ledger.usage().reserved, quote);
        assert_eq!(ledger.usage().operations, 1);
        assert!(weak.upgrade().is_some());
        drop(stream);
        tokio::time::timeout(Duration::from_secs(2), async {
            while weak.upgrade().is_some() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(ledger.usage().reserved, 0);
        assert_eq!(ledger.usage().operations, 0);
        assert_eq!(
            first.payload,
            vec![b'x'; BULK_CHUNK_PAYLOAD_BYTES],
            "the queued wire copy no longer aliases the native owner"
        );
    }

    struct FramingOwner {
        bytes: Vec<u8>,
        drops: Arc<std::sync::atomic::AtomicUsize>,
    }
    impl AsRef<[u8]> for FramingOwner {
        fn as_ref(&self) -> &[u8] {
            &self.bytes
        }
    }
    impl Drop for FramingOwner {
        fn drop(&mut self) {
            self.drops.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        }
    }
    fn owned_framing_payload() -> (
        AdapterPayload,
        std::sync::Weak<FramingOwner>,
        Arc<std::sync::atomic::AtomicUsize>,
    ) {
        let drops = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let owner = Arc::new(FramingOwner {
            bytes: vec![b'x'; BULK_CHUNK_PAYLOAD_BYTES * 3],
            drops: drops.clone(),
        });
        let weak = Arc::downgrade(&owner);
        (AdapterPayload::from_shared_owner(owner), weak, drops)
    }
    async fn wait_framing_drop(weak: std::sync::Weak<FramingOwner>) {
        tokio::time::timeout(Duration::from_secs(2), async {
            while weak.upgrade().is_some() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn result_framing_keeps_original_owner_while_backpressured_and_drops_on_receiver_close() {
        let (payload, weak, drops) = owned_framing_payload();
        let mut stream = transfer_stream(
            payload.into_shared(),
            "owned-result".into(),
            CallContext {
                worker_epoch: Some("owned-epoch".into()),
                connection_epoch: 1,
            },
            CancellationToken::new(),
        );
        let first = stream.next().await.unwrap().unwrap();
        assert_eq!(first.payload.len(), BULK_CHUNK_PAYLOAD_BYTES);
        assert_eq!(first.ordinal, 0);
        assert!(
            weak.upgrade().is_some(),
            "unframed remaining bytes retain the original owner"
        );
        assert_eq!(drops.load(std::sync::atomic::Ordering::Acquire), 0);
        drop(stream);
        wait_framing_drop(weak).await;
        assert_eq!(drops.load(std::sync::atomic::Ordering::Acquire), 1);
        // This is a separate bounded wire copy, not a raw source-payload alias.
        assert_eq!(first.payload, vec![b'x'; BULK_CHUNK_PAYLOAD_BYTES]);
    }

    #[tokio::test]
    async fn projection_framing_keeps_original_owner_until_last_copy_and_stops_on_shutdown() {
        let (payload, weak, drops) = owned_framing_payload();
        let shutdown = CancellationToken::new();
        let mut stream = projection_stream(
            payload,
            "owned-projection".into(),
            CallContext {
                worker_epoch: Some("owned-epoch".into()),
                connection_epoch: 1,
            },
            shutdown.clone(),
        );
        let first = stream.next().await.unwrap().unwrap().transfer.unwrap();
        assert!(weak.upgrade().is_some());
        assert_eq!(drops.load(std::sync::atomic::Ordering::Acquire), 0);
        shutdown.cancel();
        wait_framing_drop(weak).await;
        assert_eq!(drops.load(std::sync::atomic::Ordering::Acquire), 1);
        assert_eq!(first.offset, 0);
        assert_eq!(first.payload.len(), BULK_CHUNK_PAYLOAD_BYTES);
    }

    #[tokio::test]
    async fn owned_projection_frames_exact_bytes_digest_and_ordinals_before_owner_drop() {
        let (payload, weak, drops) = owned_framing_payload();
        let expected = vec![b'x'; BULK_CHUNK_PAYLOAD_BYTES * 3];
        let digest = Sha256::digest(&expected).to_vec();
        let mut stream = projection_stream(
            payload,
            "owned-complete".into(),
            CallContext {
                worker_epoch: Some("owned-epoch".into()),
                connection_epoch: 1,
            },
            CancellationToken::new(),
        );
        let mut bytes = Vec::new();
        let mut ordinal = 0;
        while let Some(chunk) = stream.next().await {
            let transfer = chunk.unwrap().transfer.unwrap();
            assert_eq!(transfer.ordinal, ordinal);
            assert_eq!(transfer.offset, bytes.len() as u64);
            assert_eq!(transfer.encoded_total, expected.len() as u64);
            assert_eq!(transfer.object_sha256, digest);
            assert_eq!(transfer.final_chunk, ordinal == 2);
            assert!(transfer.payload.len() <= BULK_CHUNK_PAYLOAD_BYTES);
            bytes.extend_from_slice(&transfer.payload);
            ordinal += 1;
        }
        assert_eq!(ordinal, 3);
        assert_eq!(bytes, expected);
        wait_framing_drop(weak).await;
        assert_eq!(drops.load(std::sync::atomic::Ordering::Acquire), 1);
    }

    fn config() -> GrpcWorkerRuntimeConfig {
        let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: "macos".into(),
            architecture: "aarch64".into(),
        });
        GrpcWorkerRuntimeConfig {
            operation_contract: catalog.operation_contract.clone(),
            operation_catalog: catalog,
            worker_group_id: "test.worker".into(),
            launch_nonce: "1".repeat(64),
            process_epoch: "epoch".into(),
            connection_epoch: 1,
        }
    }

    fn binding(lane: Lane, bootstrap: &str) -> LaneBinding {
        let config = config();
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
            catalog_sha256: Some(operation_catalog_sha256(&config.operation_catalog).0),
            launch_nonce: Some("1".repeat(64)),
            worker_epoch: Some("epoch".into()),
            bootstrap_nonce: Some(bootstrap.into()),
            lane: lane as i32,
            connection_epoch: 1,
        }
    }

    pub(super) fn financial_raw_shared(
        jobs: Arc<JobRuntime>,
        context: CallContext,
    ) -> Arc<SharedState> {
        let mut expected = config();
        expected.process_epoch = context.worker_epoch.unwrap();
        expected.connection_epoch = context.connection_epoch;
        let state = Arc::new(SharedState {
            source_payment: std::mem::ManuallyDrop::new(None),
            bulk_payment: std::mem::ManuallyDrop::new(None),
            expected,
            binding: Some(Box::new(std::sync::Mutex::new(BindingState::default()))),
            shutdown: CancellationToken::new(),
            jobs,
            bulk_buffer: Arc::new(Semaphore::new(AGGREGATE_BULK_BUFFER_BYTES)),
            job_channel: job_channel::JobChannelSlot::default(),
        });
        {
            let mut binding = state.binding().lock().unwrap();
            binding.control_bound = true;
            binding.bulk_bound = true;
        }
        state
    }
    fn new_state() -> Arc<SharedState> {
        new_state_with_adapter(rejecting_adapter())
    }

    fn new_state_with_adapter(adapter: Arc<dyn FormatWorkerAdapter>) -> Arc<SharedState> {
        let expected = config();
        let shutdown = CancellationToken::new();
        let jobs = JobRuntime::new(
            &expected.operation_catalog,
            JobRuntimePolicy::default(),
            adapter,
            CallContext {
                worker_epoch: Some(expected.process_epoch.clone()),
                connection_epoch: expected.connection_epoch,
            },
            expected.worker_group_id.clone(),
            shutdown.clone(),
            DescriptorInbox::default(),
        )
        .unwrap();
        Arc::new(SharedState {
            source_payment: std::mem::ManuallyDrop::new(None),
            bulk_payment: std::mem::ManuallyDrop::new(None),
            expected,
            binding: Some(Box::new(std::sync::Mutex::new(BindingState::default()))),
            shutdown,
            jobs,
            bulk_buffer: Arc::new(Semaphore::new(AGGREGATE_BULK_BUFFER_BYTES)),
            job_channel: job_channel::JobChannelSlot::default(),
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

    struct DescriptionAdapter;
    impl FormatWorkerAdapter for DescriptionAdapter {
        fn hdfs_open_resource_profile(&self, key: &str) -> Option<crate::HdfsOpenResourceProfile> {
            (key == "lifecycle.open").then_some(crate::HdfsOpenResourceProfile {
                bootstrap: prisena_format_plugin_contract::reader_open_requirements::BootstrapRequirements { live_bytes: 32 * 1024, ipc_bytes: 16 * 1024 },
                metadata_profile_digest: [5; 32],
                execution_profile_digest: [6; 32],
                planning_bytes: 512,
                working_bytes: 512,
                quarantine_bytes: 512,
                control_bytes: 2048,
                control_ipc_bytes: 512,
                output_ipc_bytes: 256,
            })
        }
        fn execute(
            &self,
            _: crate::AdapterJob,
            _: crate::JobExecutionContext,
        ) -> Result<crate::AdapterResult, crate::AdapterFailure> {
            panic!("read-only description must never execute a Job")
        }
    }

    #[tokio::test]
    async fn hdfs_readonly_description_requires_bound_actual_context_and_returns_actual_identity() {
        let state = new_state_with_adapter(Arc::new(DescriptionAdapter));
        let service = ControlService(Arc::clone(&state));
        let request = || DescribeHdfsOpenRequest {
            context: Some(state.call_context()),
            operation_key: Some("lifecycle.open".into()),
        };
        assert_eq!(
            service
                .describe_hdfs_open(Request::new(request()))
                .await
                .unwrap_err()
                .code(),
            tonic::Code::FailedPrecondition
        );
        bind_both(&state).await;
        let reply = service
            .describe_hdfs_open(Request::new(request()))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(reply.context, Some(state.call_context()));
        assert_eq!(reply.operation_key.as_deref(), Some("lifecycle.open"));
        assert_eq!(
            reply.build_id.as_deref(),
            Some(prisena_format_plugin_contract::BUILD_ID)
        );
        assert_eq!(
            reply.catalog_sha256,
            Some(operation_catalog_sha256(&state.expected.operation_catalog).0)
        );
        assert_eq!(
            reply.contract.unwrap().contract_sha256.as_deref(),
            Some(
                state
                    .expected
                    .operation_contract
                    .operation_contract_digest_sha256
                    .0
                    .as_str()
            )
        );
        assert_eq!(
            reply.target_operating_system.as_deref(),
            Some(std::env::consts::OS)
        );
        assert_eq!(
            reply.target_architecture.as_deref(),
            Some(std::env::consts::ARCH)
        );
        assert_eq!(reply.target_pointer_width, usize::BITS);
        assert_eq!(reply.metadata_profile_digest, [5; 32]);
        assert_eq!(
            reply.requirements.unwrap().execution_profile_digest,
            [6; 32]
        );
        prisena_format_plugin_contract::reader_open_requirements::import_quote(
            &reply.import_layouts.unwrap(),
            256,
        )
        .unwrap();
        assert!(!state.shutdown.is_cancelled());
        let mut stale = request();
        stale.context.as_mut().unwrap().connection_epoch += 1;
        assert_eq!(
            service
                .describe_hdfs_open(Request::new(stale))
                .await
                .unwrap_err()
                .code(),
            tonic::Code::FailedPrecondition
        );
        assert!(state.shutdown.is_cancelled());
    }

    #[cfg(all(target_os = "macos", target_pointer_width = "64"))]
    #[tokio::test]
    async fn actual_controller_and_std_backend_system_free_gate_same_original_after_last_alias() {
        use crate::hdfs_execution::tests::sender_deallocation;
        use crate::projection_memory::{
            AuthenticatedBaseImport, ConnectionBaseIdentity, KnownStructuralSubset,
            NativeConnectionBaseCustody, PayloadMemoryLedger,
        };
        let state = new_state();
        let address =
            &**state.binding.as_ref().unwrap() as *const std::sync::Mutex<BindingState> as usize;
        let native = crate::source_range::hdfs_native_mutex_layout().unwrap();
        let _watch = sender_deallocation::watch_box_and_native(address, native);
        drop(state.binding().lock().unwrap());
        assert!(
            sender_deallocation::finish_native_capture(),
            "actual selected native backend allocation observed during real first ordinary lock"
        );
        let ledger = PayloadMemoryLedger::new(
            64 * 1024 * 1024,
            64,
            CancellationToken::new(),
            Arc::new(tokio::sync::Notify::new()),
        );
        let profile = KnownStructuralSubset::compiled().unwrap();
        let total = profile.parts.iter().sum::<usize>() as u64;
        let mut epoch = [0; 128];
        epoch[..5].copy_from_slice(b"epoch");
        let identity = ConnectionBaseIdentity {
            worker_epoch: epoch,
            worker_epoch_len: 5,
            connection_epoch: 1,
            control_generation: [1; 32],
            bulk_generation: [2; 32],
            nonce: [3; 32],
            profile: profile.digest,
        };
        // Finite component Host-original fixture; never a claim of paired Host
        // aggregate/native Source admission. Actual source/free path is real.
        let base = ledger
            .import_original_connection_base(unsafe {
                AuthenticatedBaseImport::from_source_checked_original(identity, profile.parts)
            })
            .unwrap();
        let mut custody = NativeConnectionBaseCustody::new(base);
        custody.prepare_source_scopes().unwrap();
        custody.adopt_shared_root().unwrap();
        state.binding().lock().unwrap().partial_base = Some(custody.into_storage());
        fn before_credit() {
            assert!(
                sender_deallocation::both_freed(),
                "actual controller Box AND actual native backend System.free before original credit"
            );
        }
        ledger.observe_base_release_for_test(before_credit);
        let alias = state.clone();
        drop(state);
        assert!(
            !sender_deallocation::both_freed(),
            "real late mixed-root alias keeps actual pure controller/backing alive"
        );
        assert_eq!(ledger.usage().reserved, total);
        drop(alias);
        assert!(sender_deallocation::both_freed());
        assert_eq!(ledger.usage().reserved, 0);
        assert!(ledger.native_base_usage().unwrap().is_none());
    }

    #[tokio::test]
    async fn ordinary_origin_lookup_waits_for_existing_binding_lock_without_fabricating_origin() {
        use crate::job::NativeServerOriginSink;
        use tonic::transport::server::NativeServerLane;
        let state = new_state();
        let held = state.binding().lock().unwrap();
        let (entered, entering) = std::sync::mpsc::sync_channel(0);
        let (completed, completion) = std::sync::mpsc::sync_channel(1);
        let reader = state.clone();
        let task = std::thread::spawn(move || {
            entered.send(()).unwrap();
            let result = reader.has_origin(NativeServerLane::Control);
            completed.send(result).unwrap();
        });
        entering.recv().unwrap();
        // Valid ordinary lock contention must wait, not become an identity or
        // ownership refusal. Keep the actual same lock held through observation.
        let premature = completion.recv_timeout(Duration::from_millis(100));
        drop(held);
        let result = match premature {
            Ok(result) => result,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                completion.recv_timeout(Duration::from_secs(2)).unwrap()
            }
            Err(error) => panic!("origin reader disconnected: {error}"),
        };
        task.join().unwrap();
        assert!(
            result.is_ok(),
            "ordinary lock contention is not foreign ownership"
        );
        assert!(
            !result.unwrap(),
            "waiting must not fabricate a missing genuine Origin"
        );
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

    /// A test's end of a Job channel: the requests it sends and the events
    /// it reads.
    type TestJobChannel = (mpsc::Sender<Result<JobRequest, Status>>, TestEventReceiver);
    struct TestEventReceiver(mpsc::Receiver<Result<job_channel::ChannelEvent, Status>>);
    impl TestEventReceiver {
        async fn recv(&mut self) -> Option<Result<JobEvent, Status>> {
            self.0.recv().await.map(|event| {
                event.map(|event| match event {
                    job_channel::ChannelEvent::Ordinary(event) => event,
                    job_channel::ChannelEvent::Native(_) => {
                        panic!("ordinary generated test received native frame")
                    }
                })
            })
        }
    }

    /// Serve a claimed Job channel on `state` from the requests a test sends.
    fn open_job_channel(state: &Arc<SharedState>) -> TestJobChannel {
        let channel = state.job_channel.claim().unwrap();
        let (requests, request_stream) = mpsc::channel(8);
        let (events, received) = mpsc::channel(job_channel::JOB_CHANNEL_EVENTS);
        tokio::spawn(job_channel::serve(
            Arc::clone(state),
            channel,
            ReceiverStream::new(request_stream),
            events,
        ));
        (requests, TestEventReceiver(received))
    }

    fn channel_cancel(request: u64, context: CallContext, job_id: &str) -> JobRequest {
        use prisena_format_plugin_contract::grpc_wire::{
            CancelJobRequest, JobReference, job_request,
        };
        JobRequest {
            request,
            body: Some(job_request::Body::Cancel(CancelJobRequest {
                context: Some(context),
                job: Some(JobReference {
                    job_id: Some(job_id.into()),
                }),
                cancellation_nonce: Some(format!("cancel-{request}")),
            })),
        }
    }

    #[tokio::test]
    async fn a_job_channel_answers_in_order_and_ends_on_a_request_out_of_order() {
        use prisena_format_plugin_contract::grpc_wire::{AckDisposition, job_ack, job_event};
        let state = new_state();
        bind_both(&state).await;
        let (requests, mut events) = open_job_channel(&state);
        // One channel per connection.
        assert_eq!(
            state.job_channel.claim().unwrap_err().code(),
            tonic::Code::FailedPrecondition
        );
        requests
            .send(Ok(channel_cancel(2, state.call_context(), "job-404")))
            .await
            .unwrap();
        // A Job that is gone is answered as for any unknown Job.
        let Some(job_event::Event::Ack(answer)) = events.recv().await.unwrap().unwrap().event
        else {
            panic!("an answer");
        };
        assert_eq!(answer.request, 2);
        assert_eq!(
            answer.job.and_then(|job| job.job_id).as_deref(),
            Some("job-404")
        );
        let Some(job_ack::Outcome::Accepted(acknowledgement)) = answer.outcome else {
            panic!("an accepted request");
        };
        assert_eq!(acknowledgement.disposition, AckDisposition::NotFound as i32);
        requests
            .send(Ok(channel_cancel(2, state.call_context(), "job-404")))
            .await
            .unwrap();
        assert_eq!(
            events.recv().await.unwrap().unwrap_err().code(),
            tonic::Code::InvalidArgument
        );
        assert!(events.recv().await.is_none());
        assert!(state.shutdown.is_cancelled());
        // A new channel belongs to a fresh Worker epoch; descriptor lifetime
        // after this failure is checked with real rights in job_channel tests.
    }

    #[tokio::test]
    async fn a_job_channel_request_from_another_epoch_fences_the_worker() {
        let state = new_state();
        bind_both(&state).await;
        let (requests, mut events) = open_job_channel(&state);
        let stale = CallContext {
            worker_epoch: Some("old-epoch".into()),
            connection_epoch: 1,
        };
        requests
            .send(Ok(channel_cancel(1, stale, "job-1")))
            .await
            .unwrap();
        // The fenced Worker's shutdown ends the channel either way.
        assert!(events.recv().await.unwrap().is_err());
        assert!(state.shutdown.is_cancelled());
    }

    #[tokio::test]
    async fn every_control_call_checks_epoch_before_job_behavior() {
        use prisena_format_plugin_contract::grpc_wire::{
            AckDisposition, OwnerKind, OwnerReference,
        };
        let release = |context| ReleaseOwnerRequest {
            context: Some(context),
            owner: Some(OwnerReference {
                kind: OwnerKind::Open as i32,
                window_id: Some("window-1".into()),
                owner_id: Some("open-1".into()),
            }),
        };
        let state = new_state();
        bind_both(&state).await;
        let service = ControlService(Arc::clone(&state));
        let error = service
            .release_owner(Request::new(release(CallContext {
                worker_epoch: Some("old-epoch".into()),
                connection_epoch: 1,
            })))
            .await
            .unwrap_err();
        assert_eq!(error.code(), tonic::Code::FailedPrecondition);
        assert!(state.shutdown.is_cancelled());

        let state = new_state();
        bind_both(&state).await;
        let service = ControlService(Arc::clone(&state));
        let acknowledgement = service
            .release_owner(Request::new(release(state.call_context())))
            .await
            .unwrap()
            .into_inner();
        assert_eq!(acknowledgement.disposition, AckDisposition::Released as i32);
        assert!(!state.shutdown.is_cancelled());
    }
}

pub(crate) mod native_server_requirements;

pub(crate) struct ProcessServeExit {
    result: Result<(), GrpcRuntimeError>,
    custody: native_runtime_retirement::ProcessBaseRetirement,
    drain: std::time::Duration,
}
impl ProcessServeExit {
    pub(crate) fn finish_after_operation_thread(self) -> Result<(), GrpcRuntimeError> {
        self.finish_after_factory_retirement(|| Ok(()))
    }
    pub(crate) fn finish_after_factory_retirement(
        self,
        retire_roots: impl FnOnce() -> Result<(), GrpcRuntimeError>,
    ) -> Result<(), GrpcRuntimeError> {
        self.result?;
        retire_roots()?;
        self.custody.finish_after_runtime(self.drain)
    }
}

/// SAME existing Grpc runner's prepared fields. No second bank/runtime/role.
pub(crate) struct PreparedGrpcRuntime {
    inner: GrpcWorkerRuntime,
    ledger: Arc<crate::projection_memory::PayloadMemoryLedger>,
    changed: Arc<tokio::sync::Notify>,
    shutdown: CancellationToken,
    source: Option<crate::projection_memory::ProcessSourceFunding>,
    custody: Option<crate::projection_memory::NativeConnectionBaseCustody>,
}
impl PreparedGrpcRuntime {
    pub(crate) fn source_scope(&self) -> Option<bytes::native_funding::ScopeRef> {
        self.source.as_ref().map(|s| s.scope())
    }
    pub(crate) fn run_deferred(self) -> Result<ProcessServeExit, GrpcRuntimeError> {
        let Self {
            inner,
            ledger,
            changed,
            shutdown,
            source,
            custody,
        } = self;
        let drain = inner.policy.cancel_drain;
        // Actual constructor-source quantity is separate from the unchanged
        // Shared12MiB capacity. The SAME original lends it BEFORE Builder's
        // default-name Arc and working value can be constructed.
        let builder_work = source
            .as_ref()
            .map(|source| source.reserve_runtime_builder_work())
            .transpose()
            .map_err(|_| GrpcRuntimeError::TransportFailure)?;
        let runtime = {
            let mut builder = tokio::runtime::Builder::new_multi_thread();
            builder.worker_threads(2).enable_all();
            if let Some(source) = source.as_ref() {
                unsafe {
                    builder.native_blocking_pool_source(&source.scope());
                }
            }
            builder
                .build()
                .map_err(|_| GrpcRuntimeError::TransportFailure)?
        };
        drop(builder_work); // actual closed Builder/default-name Arc already physically gone
        let work = match source.as_ref() {
            Some(source) => Some(
                source
                    .reserve_serve_work()
                    .map_err(|_| GrpcRuntimeError::TransportFailure)?,
            ),
            None => None,
        };
        let future = inner.serve(ledger, changed, shutdown, source.clone(), custody);
        let exit = if let Some(source) = source.as_ref() {
            let scope = source.scope();
            let proof = unsafe { runtime.handle().adopt_native_runtime_seed(&scope) }
                .map_err(|_| GrpcRuntimeError::TransportFailure)?;
            unsafe { runtime.handle().block_on_native(future, &scope, &proof) }
                .map_err(|_| GrpcRuntimeError::TransportFailure)?
        } else {
            runtime.block_on(future)
        };
        drop(work); // named Future/optional Box are truly gone after helper
        drop(runtime); // actual SAME pool/task/thread/TLS joins and owner Drop
        drop(source); // operation-thread fee still owns its own typed original
        let mut exit = exit?;
        exit.drain = drain;
        Ok(exit)
    }
}
/// Actual one named `serve` Future and its exact native threshold Box. Pure
/// source quantity only, no Future/runtime/payer/source construction.
pub fn native_grpc_serve_source_layouts() -> (
    std::alloc::Layout,
    Option<bytes::native_funding::RequestedLayout>,
) {
    type ServeSource<F> = fn(
        GrpcWorkerRuntime,
        Arc<crate::projection_memory::PayloadMemoryLedger>,
        Arc<tokio::sync::Notify>,
        CancellationToken,
        Option<crate::projection_memory::ProcessSourceFunding>,
        Option<crate::projection_memory::NativeConnectionBaseCustody>,
    ) -> F;
    fn quoted<F: std::future::Future>(
        _: ServeSource<F>,
    ) -> (
        std::alloc::Layout,
        Option<bytes::native_funding::RequestedLayout>,
    ) {
        (
            std::alloc::Layout::new::<F>(),
            tokio::native_current_funding::native_block_on_future_box_requested_layout::<F>(),
        )
    }
    quoted(GrpcWorkerRuntime::serve)
}

async fn abort_lanes_source(
    shutdown: CancellationToken,
    control: StdUnixStream,
    bulk: StdUnixStream,
) {
    shutdown.cancelled().await;
    let _ = control.shutdown(std::net::Shutdown::Both);
    let _ = bulk.shutdown(std::net::Shutdown::Both);
}
pub(crate) fn native_abort_lanes_source_layouts() -> (
    std::alloc::Layout,
    [tokio::native_current_funding::NativeUnitTaskLayouts; 2],
) {
    fn quote<F: std::future::Future<Output = ()> + Send + 'static>(
        _: fn(CancellationToken, StdUnixStream, StdUnixStream) -> F,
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
    quote(abort_lanes_source)
}

pub fn native_shared_state_source_layouts() -> (std::alloc::Layout, std::alloc::Layout) {
    use std::alloc::Layout;
    (
        Layout::new::<[usize; 2]>()
            .extend(Layout::new::<SharedState>())
            .expect("fixed source layout")
            .0
            .pad_to_align(),
        Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Semaphore>())
            .expect("fixed source layout")
            .0
            .pad_to_align(),
    )
}
