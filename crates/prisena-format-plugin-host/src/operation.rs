use crate::{FileReadLease, FileReadLeaseErrorKind};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::File,
    future::Future,
    io::{self, IoSlice},
    mem,
    net::Shutdown,
    os::{
        fd::{AsRawFd, RawFd},
        unix::ffi::OsStrExt,
        unix::net::{UnixDatagram as StdUnixDatagram, UnixStream as StdUnixStream},
    },
    path::Path,
    pin::Pin,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};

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
        HANDSHAKE_TIMEOUT_MILLIS, HTTP2_FLOW_CONTROL_WINDOW_BYTES,
        MAX_INLINE_PRIVATE_REQUEST_BYTES, MAX_TRANSFER_OBJECT_BYTES, TransferValidator,
        evidence_chunk_bytes, submit_fits_control_message, valid_evidence_segment_reference,
        valid_wire_id,
    },
    grpc_wire::{
        AckDisposition, ApplyAdmissionPolicyReply, ApplyAdmissionPolicyRequest, CallContext,
        CallPolicySnapshot, ContractIdentity, ControlAck, DelegatedOutputAuthority,
        FetchResultRequest, GenerationOutputDisposition, JobPolicySnapshot, JobReference,
        JobSnapshot, JobState, Lane, LaneBinding, LaneHelloRequest, OwnerKind, OwnerReference,
        ProjectRetainedRequest, ReleaseOwnerRequest, ReleaseSessionRequest, ResultDisposition,
        ResultReference, RevokeConnectionRevisionRequest, SessionReference, ShutdownRequest,
        SourceAuthority, SubmitJobRequest, TransferChunk, TransferReference, WatchLaneRequest,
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

pub(crate) mod host_native_base;
use host_native_base::HostThreadRole;
#[cfg(feature = "hdfs-reader-test-barriers")]
pub use host_native_base::NativeSameProcessFinancialHostRoot;
pub use host_native_base::{NativeHostBaseLoan, NativeHostBasePayer};
mod native_connection_control;
pub use native_connection_control::{
    NativeConnectionControlFunding, NativeConnectionControlHostScope,
    NativeConnectionControlIdentity, NativeConnectionControlProfileView,
    NativeConnectionControlScopeKeeper, NativeConnectionControlSourceScope,
    NativeConnectionControlWorkerLease,
};
mod job_channel;
pub(crate) mod retained_current;
pub use retained_current::{
    NativeRetainedCurrentControlHold, NativeRetainedCurrentFailure, NativeRetainedCurrentFunding,
    NativeRetainedCurrentHostScope, NativeRetainedCurrentLoan, NativeRetainedCurrentProfile,
    NativeRetainedCurrentRequest, NativeRetainedCurrentResponse, NativeRetainedCurrentScopeKeeper,
    NativeRetainedCurrentSourceScope, NativeRetainedHostRequirements, NativeRetainedHostSourceRow,
    NativeRetainedSourceBinding, PreparedNativeRetainedCurrent,
    compiled_native_retained_source_plan, matches_native_retained_parker_source_request,
    native_retained_parker_source_requested_layouts, native_retained_runtime_working_layouts,
};
mod reader_delivery;
mod reader_description;
mod reader_expectation;
pub use reader_expectation::{
    NativeReaderBootstrapRequirements, NativeReaderImportLayouts, NativeReaderOpenExpectation,
};
mod reader_metadata;
pub use reader_delivery::{
    NativeFormatRegistration, NativeReaderCompletionAuthority, NativeReaderDelivery,
    NativeReaderSupplyOutcome, NativeReaderSupplyStatus, NativeReaderUnusedSupply,
};
use reader_metadata::MetadataCustody;
mod native_job_event;
mod native_job_queue;
mod native_job_reader;
mod native_job_reply;
#[cfg(feature = "hdfs-reader-test-barriers")]
mod native_metadata_cleanup;
pub use job_channel::native_job_channel_max_outstanding_requests;
pub use native_job_event::matches_native_job_event_transport_source_request;
pub use native_job_reply::{
    native_job_reply_construction_requested_layouts, native_job_reply_requested_layout,
    native_job_reply_wait_parker_requested_layouts,
    native_job_reply_wait_working_requested_layouts,
};
pub use native_job_view::native_job_view_publication_bound_requested_layouts;
#[cfg(feature = "hdfs-reader-test-barriers")]
pub use native_metadata_cleanup::{
    NativeJobReleasedConfirmation, NativeMetadataLifecyclePhase, NativeMetadataLifecycleSignal,
    native_metadata_lifecycle_wait_parker_requested_layouts,
    native_metadata_lifecycle_wait_working_requested_layouts,
    native_metadata_release_fact_requested_layouts,
};
mod native_job_view;
pub use native_job_view::native_job_view_publication_requested_layouts;
mod native_job_snapshot_observer;
pub use native_job_event::{
    NativeJobEventQuote, NativeJobEventSourceFamily,
    native_job_event_owned_envelope_requested_layouts, native_job_event_raw_body_requested_layouts,
    native_job_event_source_working_layout,
};
pub use native_job_snapshot_observer::{
    NativeJobSnapshotObserver, NativeJobSnapshotObserverDetach,
    NativeJobSnapshotObserverInstallRefused, native_job_snapshot_observer_dispatch_working_layout,
};
mod native_job_request;
mod native_job_response;
pub use native_job_request::{
    matches_native_job_request_frame_request, native_job_request_frame_requested_layouts,
};
mod reader_preparation;
pub use native_job_event::{
    NativeJobEventRecord, NativeJobEventScopeKeeper, NativeJobEventScopePair,
    matches_native_job_event_record_request, native_job_event_record_requested_layouts,
};
#[cfg(feature = "hdfs-reader-test-barriers")]
mod known_structural_preparation;
#[cfg(feature = "hdfs-reader-test-barriers")]
pub use known_structural_preparation::{
    KnownStructuralPreparationUnavailable, PreparedKnownStructuralMetadata,
    known_structural_metadata_preparation_layout,
};
mod inherited_connector;
pub use reader_metadata::{
    NativePreparedNeverAttempted, NativeReaderMetadataOwner, native_reader_custody_layouts,
};
pub(crate) mod retirement;
pub use retirement::{
    AuthenticatedNoAcceptedJobRetired, AuthenticatedOpenImportBootstrapValuesRetired,
    AuthenticatedOpenImportWorkRetired, AuthenticatedReaderAliasesReleased,
    AuthenticatedReaderWorkRetired, AuthenticatedSubscriptionEpochReaped, HostReaderReadiness,
    NativeReaderReadinessWaiter, NativeReceiverRetired, NativeRetirementInstallRefused,
    NativeRetirementSink, ReaderRetirementSource, RetirementFact, RetirementNode, RetirementRole,
};

pub use job_channel::HostChannelJob;
use job_channel::JobChannel;
pub use reader_description::{HdfsDescriptionLayouts, HdfsOpenDescription};

const NONCE_BYTES: usize = 32;
const STAGED_INPUT_TTL: Duration = Duration::from_secs(30);
/// Numbers prepared Jobs across the process, so a Window can name one before
/// its Worker does.
static NEXT_PREPARED_JOB: AtomicU64 = AtomicU64::new(1);

pub struct WorkerConnectionConfig {
    pub operation_contract: OperationContractIdentity,
    pub operation_catalog: OperationCatalogV1,
    pub launch_nonce: String,
    pub process_epoch: String,
    pub connection_epoch: u64,
    /// Trusted supervised spawn PID; fixtures/ordinary callers may use None,
    /// which never permits minting a native connection identity.
    pub expected_worker_pid: Option<u32>,
    pub selected_function_ids: BTreeSet<String>,
    pub policy: OperationProtocolPolicyV1,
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

#[derive(Debug)]
pub struct PreparedHostJob {
    connection: std::sync::Weak<ConnectionInner>,
    rights_budget: Arc<AtomicUsize>,
    source_lease_policy: Option<prisena_format_plugin_contract::LocalFileReadLeasePolicyV1>,
    source_admission_deadline: Instant,
    sequence: u64,
    attempted: AtomicBool,
    request: SubmitJobRequest,
    retryable_staged_input: Option<Arc<RetryableStagedInput>>,
    /// Local rights remain Host-owned until this one-shot Submit takes them.
    descriptors: Mutex<Option<PreparedDescriptors>>,
    // Last: request, physical rights and native descriptor mutex must retire
    // before the final original metadata custody/loan owner.
    native_reader: Option<MetadataCustody>,
    native_preparation: Option<reader_preparation::Preparation>,
}

#[derive(Default)]
struct PreparedDescriptors {
    source: Option<PreparedDescriptor>,
    output: Option<PreparedDescriptor>,
}

struct PreparedDescriptor {
    // Field order closes the physical descriptor before returning capacity.
    resource: PreparedFile,
    _reservation: PreparedRightReservation,
}

enum PreparedFile {
    Plain(File),
    Reader {
        file: File,
        _custody: MetadataCustody,
        preparation: Option<reader_preparation::Preparation>,
    },
    Leased(Box<FileReadLease>),
}

struct ReadyDescriptor {
    // Error paths must close the physical right before returning capacity too.
    resource: PreparedFile,
    _reservation: PreparedRightReservation,
}

struct ReadyDescriptors {
    source: Option<ReadyDescriptor>,
    output: Option<ReadyDescriptor>,
}

struct PreparedRightReservation {
    budget: Arc<AtomicUsize>,
    #[cfg(test)]
    on_refund: Option<Box<dyn FnOnce() + Send>>,
}

impl PreparedDescriptor {
    fn reserve(
        resource: PreparedFile,
        budget: &Arc<AtomicUsize>,
    ) -> Result<Self, WorkerConnectionError> {
        budget
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                count.checked_add(1).filter(|next| {
                    *next <= prisena_format_plugin_contract::grpc::MAX_PENDING_DESCRIPTORS
                })
            })
            .map_err(|_| WorkerConnectionError::CapacityExceeded)?;
        Ok(Self {
            resource,
            _reservation: PreparedRightReservation {
                budget: Arc::clone(budget),
                #[cfg(test)]
                on_refund: None,
            },
        })
    }

    fn ready(
        self,
        expected: Option<&prisena_format_plugin_contract::LocalFileReadLeasePolicyV1>,
        deadline: Instant,
    ) -> Result<ReadyDescriptor, WorkerConnectionError> {
        let ready = ReadyDescriptor {
            resource: self.resource,
            _reservation: self._reservation,
        };
        match (&ready.resource, expected) {
            (PreparedFile::Plain(_) | PreparedFile::Reader { .. }, None) => {}
            (PreparedFile::Leased(lease), Some(policy)) if lease.matches_declaration(policy) => {
                lease
                    .verify_before_delivery(deadline)
                    .map_err(|error| WorkerConnectionError::FileReadLease(error.kind))?;
            }
            _ => return Err(WorkerConnectionError::InvalidRequest),
        }
        Ok(ready)
    }
}

impl Drop for PreparedRightReservation {
    fn drop(&mut self) {
        // A private invariant fault closes future admission rather than
        // manufacturing credit; this pure counter owns no Worker/runtime.
        let _ = self
            .budget
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                Some(count.checked_sub(1).unwrap_or(usize::MAX))
            });
        #[cfg(test)]
        if let Some(observe) = self.on_refund.take() {
            observe();
        }
    }
}

impl std::fmt::Debug for PreparedDescriptors {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("PreparedDescriptors([REDACTED])")
    }
}

#[derive(Debug)]
struct RetryableStagedInput {
    transfer_id: String,
    bytes: Mutex<Option<Arc<Vec<u8>>>>,
    staged_at: Mutex<Instant>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HostJobResult {
    pub reference: ResultReference,
    pub private_result: Vec<u8>,
    pub query_run: Option<QueryRunEnvelopeV1>,
    pub generation_result: Option<GenerationResultEnvelopeV1>,
}

impl PreparedHostJob {
    /// Native object identity, before any descriptor or Submit can be sent.
    /// Matching epoch text or a sequence from another connection is insufficient.
    pub fn belongs_to_connection(&self, connection: &WorkerConnection) -> bool {
        std::sync::Weak::ptr_eq(&self.connection, &Arc::downgrade(&connection.inner))
    }

    /// Attach the exact locally opened source without sending it to the Worker.
    /// A prepared local Open cannot be submitted without this original owner.
    /// A captured copy (ADR-0242) attaches its read-only twin the same way;
    /// it must be the unnamed regular file of exactly the length its grant
    /// states, with no writable access.
    pub fn with_source_descriptor(
        mut self,
        descriptor: File,
    ) -> Result<Self, WorkerConnectionError> {
        if self.source_lease_policy.is_some() {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        match self
            .request
            .source_authority
            .as_ref()
            .and_then(|source| source.scope.as_ref())
        {
            Some(prisena_format_plugin_contract::grpc_wire::source_authority::Scope::Local(_)) => {}
            Some(
                prisena_format_plugin_contract::grpc_wire::source_authority::Scope::CapturedCopy(
                    copy,
                ),
            ) => {
                if !crate::captured_copy_descriptor_is_delivery_ready(&descriptor, copy.size) {
                    return Err(WorkerConnectionError::InvalidRequest);
                }
            }
            _ => return Err(WorkerConnectionError::InvalidRequest),
        }
        let descriptors = self
            .descriptors
            .get_mut()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .as_mut()
            .ok_or(WorkerConnectionError::Conflict)?;
        if descriptors.source.is_some() {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        descriptors.source = Some(PreparedDescriptor::reserve(
            PreparedFile::Plain(descriptor),
            &self.rights_budget,
        )?);
        Ok(self)
    }

    /// A policy-bearing Open accepts only the real Host-acquired lease with
    /// the exact declaration policy. No raw-file or boolean proof conversion.
    pub fn with_source_lease(
        mut self,
        lease: FileReadLease,
    ) -> Result<Self, WorkerConnectionError> {
        if !self
            .source_lease_policy
            .as_ref()
            .is_some_and(|policy| lease.matches_declaration(policy))
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        if !self.request.source_authority.as_ref().and_then(|source| source.scope.as_ref())
            .is_some_and(|scope| matches!(scope,
                prisena_format_plugin_contract::grpc_wire::source_authority::Scope::Local(local)
                    if local.form == prisena_format_plugin_contract::grpc_wire::LocalSourceForm::StandaloneFile as i32
                    && lease.matches_selected_path(&local.canonical_path)))
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let descriptors = self
            .descriptors
            .get_mut()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .as_mut()
            .ok_or(WorkerConnectionError::Conflict)?;
        if descriptors.source.is_some() {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        descriptors.source = Some(PreparedDescriptor::reserve(
            PreparedFile::Leased(Box::new(lease)),
            &self.rights_budget,
        )?);
        Ok(self)
    }

    /// Attach a generation parent locally; no remote right exists before Submit.
    pub fn with_output_descriptor(
        mut self,
        descriptor: File,
    ) -> Result<Self, WorkerConnectionError> {
        if self.request.output_authority.is_none() {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let descriptors = self
            .descriptors
            .get_mut()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .as_mut()
            .ok_or(WorkerConnectionError::Conflict)?;
        if descriptors.output.is_some() {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        descriptors.output = Some(PreparedDescriptor::reserve(
            PreparedFile::Plain(descriptor),
            &self.rights_budget,
        )?);
        Ok(self)
    }

    /// The Host's number for this prepared Job, unique in the process.
    pub fn sequence(&self) -> u64 {
        self.sequence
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
    FileReadLease(FileReadLeaseErrorKind),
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
    QueryExecutionBudgetExceeded,
    QueryResourcePolicyDraining,
    QueryMemoryOvercommitted,
    /// A request too large for the one control message that would carry
    /// it, refused before it was sent.
    RequestTooLarge,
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
    /// Native settings freeze before any Host preparation quote. All checks
    /// borrow scalar source values; no catalog, map or diagnostic is allocated.
    /// This method grants no original, qualification or positive profile.
    pub fn new_native(
        document_revision: u64,
        settings: WorkerJobSettingsV1,
        open_read: WorkerOpenReadPolicyV1,
    ) -> Result<Self, WorkerConnectionError> {
        if !prisena_format_plugin_contract::worker_job_settings_valid_native_v1(&settings)
            || !prisena_format_plugin_contract::worker_open_read_policy_valid_native_v1(open_read)
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        Ok(Self {
            document_revision,
            settings,
            values: settings.job_policy(open_read),
        })
    }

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
    native_host_base: host_native_base::NativeHostBaseTracker,
    native_host_threads: host_native_base::NativeHostThreads,
    runtime: Arc<Runtime>,
    control: Mutex<ControlLaneClient<Channel>>,
    bulk: Mutex<BulkLaneClient<Channel>>,
    // SAME actual transport; needed for the prepaid native BULK writer wake.
    native_bulk_channel: Channel,
    native_control_channel: Channel,
    // Source-private actual h2 origins captured only after exact startup binding.
    // These owning proof aliases drop WITH the transport, never in its keeper.
    native_generation: Option<native_connection_control::NativeConnectionGenerations>,
    declarations: BTreeMap<String, OperationDeclarationV1>,
    inspection_target_kinds: Vec<InspectionTargetKindV1>,
    live: AtomicBool,
    closing: AtomicBool,
    control_connector: Arc<ConnectorCounts>,
    bulk_connector: Arc<ConnectorCounts>,
    call_context: CallContext,
    // Moved from the reply only after matching the original local lane binding.
    description_contract: ContractIdentity,
    description_catalog_sha256: String,
    control_abort: Mutex<Option<StdUnixStream>>,
    bulk_abort: Mutex<Option<StdUnixStream>>,
    monitor_stop: CancellationToken,
    next_transfer: AtomicU64,
    // Allocated only while holding the SAME descriptor send mutex. No wrap,
    // retry nonce, CALL, FD or separate registry is introduced.
    next_native_pregrant: AtomicU64,
    policies: Mutex<HostPolicyState>,
    /// The Host end of the descriptor lane (ADR-0165), once attached.
    descriptors: Mutex<Option<StdUnixDatagram>>,
    /// At most the existing lane ceiling of local prepared rights. Reserving
    /// capacity here prevents moving the old bounded inbox into an unbounded
    /// Host preparation map. It counts held rights, not total process FDs.
    prepared_rights: Arc<AtomicUsize>,
    diagnostics: std::sync::OnceLock<(
        Arc<prisena_worker_diagnostics::Endpoint>,
        Arc<crate::streaming_diagnostics::Binding>,
    )>,
    /// The connection's Job channel (ADR-0168), once opened.
    job_channel: Mutex<Option<Arc<JobChannel>>>,
    /// Counts what the channel delivered: each pushed snapshot and its end.
    job_changes: Arc<native_job_changes::Sender>,
}

/// Stack-only first-dispatch guard. The existing BULK mutex protects ordering
/// only until Channel::call has inserted this actual request into its existing
/// Buffer queue. Waiting for response headers would serialize adapter callbacks.
struct BulkDispatch<'a, C = Channel> {
    channel: C,
    gate: Option<std::sync::MutexGuard<'a, BulkLaneClient<Channel>>>,
}
impl<C> tower::Service<tonic::codegen::http::Request<tonic::body::Body>> for BulkDispatch<'_, C>
where
    C: tower::Service<tonic::codegen::http::Request<tonic::body::Body>>,
{
    type Response = C::Response;
    type Error = C::Error;
    type Future = C::Future;
    fn poll_ready(
        &mut self,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), Self::Error>> {
        tower::Service::poll_ready(&mut self.channel, cx)
    }
    fn call(&mut self, request: tonic::codegen::http::Request<tonic::body::Body>) -> Self::Future {
        // Channel::call synchronously enqueues into the already-existing Buffer.
        // Keep the gate through that source operation, then allow other RPCs to
        // enqueue while this response and adapter callback remain in flight.
        let response = tower::Service::call(&mut self.channel, request);
        drop(self.gate.take());
        response
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct HostPolicyState {
    settings: WorkerJobSettingsV1,
    revision: u64,
    acknowledged_settings: WorkerJobSettingsV1,
    acknowledged_revision: u64,
    maximum_accepted_cancel_drain_seconds: u64,
}

// Packed enabled bit + epoch gives an atomic, coherent lifecycle sample.
static WIRE_COUNTING: OnceLock<AtomicU64> = OnceLock::new();
fn wire_gate() -> &'static AtomicU64 {
    WIRE_COUNTING.get_or_init(|| {
        AtomicU64::new(if std::env::var_os("PRISENA_TRACE_PLUGIN_PERF").is_some() {
            3
        } else {
            0
        })
    })
}
fn wire_counting_gate() -> u64 {
    wire_gate().load(Ordering::Relaxed)
}
fn wire_counting_complete(control: u64, bulk: u64, before: u64, after: u64) -> bool {
    before == after && after & 1 != 0 && control == after && bulk == after
}
/// Runtime diagnostic counting only; never changes transport behavior.
pub fn set_wire_counting(enabled: bool) {
    let _ = wire_gate().fetch_update(Ordering::AcqRel, Ordering::Relaxed, |old| {
        if (old & 1 != 0) == enabled {
            None
        } else if enabled {
            Some(((old >> 1).saturating_add(1) << 1) | 1)
        } else {
            Some(old & !1)
        }
    });
}

#[derive(Default)]
struct ConnectorCounts {
    supplied: AtomicU32,
    opened_gate: u64,
    read_bytes: AtomicU64,
    written_bytes: AtomicU64,
}

/// Cumulative bytes actually read/written through the two inherited Unix
/// streams. These are plugin-process/lane totals, not per-Job attribution.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WorkerWireCounts {
    /// False when counting began after connection opening or crossed an off/on boundary.
    pub complete: bool,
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
        if wire_counting_gate() & 1 != 0 && matches!(&result, Poll::Ready(Ok(()))) {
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
            && wire_counting_gate() & 1 != 0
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
            && wire_counting_gate() & 1 != 0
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
        // Business retirement also ends diagnostic participation. Retained
        // Sessions/Runs may hold this connection after its process is gone.
        // Atomics only: never wait for diagnostic socket disposal here.
        if let Some((endpoint, _)) = self.diagnostics.get() {
            endpoint.unavailable();
        }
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
            || config.expected_worker_pid == Some(0)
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
        let opened_gate = wire_counting_gate();
        let control_connector = Arc::new(ConnectorCounts {
            opened_gate,
            ..ConnectorCounts::default()
        });
        let bulk_connector = Arc::new(ConnectorCounts {
            opened_gate,
            ..ConnectorCounts::default()
        });
        let channel_budget = remaining(deadline)?;
        let (mut control_channel, mut bulk_channel) = runtime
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
        let mut control_client = ControlLaneClient::new(control_channel.clone())
            .max_decoding_message_size(CONTROL_ENCODED_MESSAGE_BYTES)
            .max_encoding_message_size(CONTROL_ENCODED_MESSAGE_BYTES);
        let mut bulk_client = BulkLaneClient::new(bulk_channel.clone())
            .max_decoding_message_size(BULK_ENCODED_MESSAGE_BYTES)
            .max_encoding_message_size(BULK_ENCODED_MESSAGE_BYTES);
        let bootstrap_nonce =
            random_nonce().map_err(|_| WorkerConnectionError::InvalidConfiguration)?;
        let catalog_sha256 = operation_catalog_sha256(&config.operation_catalog);
        let control_binding = binding(&config, &catalog_sha256.0, &bootstrap_nonce, Lane::Control);
        let bulk_binding = binding(&config, &catalog_sha256.0, &bootstrap_nonce, Lane::Bulk);
        // Exact validated binding labels, not fresh nonces or pointer hashes.
        // All capture work here is ordinary startup, before HDFS ownership.
        let control_generation_label: [u8; 32] =
            prisena_format_plugin_contract::grpc::lane_binding_sha256(&control_binding);
        let bulk_generation_label: [u8; 32] =
            prisena_format_plugin_contract::grpc::lane_binding_sha256(&bulk_binding);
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
        let mut control_reply = control_reply.into_inner();
        let bulk_reply = bulk_reply.into_inner();
        if control_reply.binding != Some(control_binding)
            || bulk_reply.binding != Some(bulk_binding)
            || control_reply.worker_pid == 0
            || bulk_reply.worker_pid != control_reply.worker_pid
            || config
                .expected_worker_pid
                .is_some_and(|pid| pid != control_reply.worker_pid)
            || control_connector.supplied.load(Ordering::Acquire) != 1
            || bulk_connector.supplied.load(Ordering::Acquire) != 1
        {
            return Err(WorkerConnectionError::HandshakeMismatch);
        }
        let mut described_binding = control_reply
            .binding
            .take()
            .ok_or(WorkerConnectionError::HandshakeMismatch)?;
        let description_contract = described_binding
            .contract
            .take()
            .ok_or(WorkerConnectionError::HandshakeMismatch)?;
        let description_catalog_sha256 = described_binding
            .catalog_sha256
            .take()
            .ok_or(WorkerConnectionError::HandshakeMismatch)?;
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
        let capture_budget = remaining(deadline)?;
        let (control_origin, bulk_origin, control_again, bulk_again) = runtime
            .block_on(async {
                tokio::time::timeout(capture_budget, async {
                    let (control_origin, bulk_origin) = tokio::try_join!(
                        control_channel.capture_native_connection_origin(),
                        bulk_channel.capture_native_connection_origin(),
                    )?;
                    let (control_again, bulk_again) = tokio::try_join!(
                        control_channel.capture_native_connection_origin(),
                        bulk_channel.capture_native_connection_origin(),
                    )?;
                    Ok::<_, tonic::transport::Error>((
                        control_origin,
                        bulk_origin,
                        control_again,
                        bulk_again,
                    ))
                })
                .await
            })
            .map_err(|_| WorkerConnectionError::HandshakeTimeout)?
            .map_err(|_| WorkerConnectionError::HandshakeMismatch)?;
        if !control_origin.is_same_connection(&control_again)
            || !bulk_origin.is_same_connection(&bulk_again)
            || control_origin.is_same_connection(&bulk_origin)
            || control_connector.supplied.load(Ordering::Acquire) != 1
            || bulk_connector.supplied.load(Ordering::Acquire) != 1
        {
            return Err(WorkerConnectionError::HandshakeMismatch);
        }
        // Only the real supervisor's expected process ID enables this seal.
        // Both source tokens are actual h2-owned origins, never an epoch echo.
        let native_generation = config.expected_worker_pid.map(|trusted_worker_pid| {
            native_connection_control::NativeConnectionGenerations {
                control: control_origin,
                bulk: bulk_origin,
                control_label: control_generation_label,
                bulk_label: bulk_generation_label,
                worker_pid: control_reply.worker_pid,
                trusted_worker_pid,
                connection_epoch: config.connection_epoch,
            }
        });
        let monitor_stop = CancellationToken::new();
        let inspection_target_kinds = config.operation_catalog.inspection_target_kinds.clone();
        let inner = Arc::new(ConnectionInner {
            native_host_base: host_native_base::NativeHostBaseTracker::default(),
            native_host_threads: host_native_base::NativeHostThreads::default(),
            runtime,
            control: Mutex::new(control_client),
            bulk: Mutex::new(bulk_client),
            native_bulk_channel: bulk_channel,
            native_control_channel: control_channel,
            native_generation,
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
            description_contract,
            description_catalog_sha256,
            control_abort: Mutex::new(Some(control_abort)),
            bulk_abort: Mutex::new(Some(bulk_abort)),
            monitor_stop: monitor_stop.clone(),
            next_transfer: AtomicU64::new(1),
            next_native_pregrant: AtomicU64::new(1),
            policies: Mutex::new(HostPolicyState {
                settings: WorkerJobSettingsV1::default(),
                revision: 0,
                acknowledged_settings: WorkerJobSettingsV1::default(),
                acknowledged_revision: 0,
                maximum_accepted_cancel_drain_seconds: 0,
            }),
            descriptors: Mutex::new(None),
            prepared_rights: Arc::new(AtomicUsize::new(0)),
            diagnostics: std::sync::OnceLock::new(),
            job_channel: Mutex::new(None),
            job_changes: Arc::new(native_job_changes::Sender::new(0)),
        });
        if let Err(error) = monitor_lane(
            Arc::downgrade(&inner),
            control_watch,
            monitor_stop.clone(),
            HostThreadRole::Control,
        )
        .and_then(|()| {
            monitor_lane(
                Arc::downgrade(&inner),
                bulk_watch,
                monitor_stop,
                HostThreadRole::Bulk,
            )
        }) {
            inner.retire_lanes();
            return Err(error);
        }
        Ok(Self { inner })
    }

    /// Send the descriptors of local grants on `lane`, the datagram socket
    /// whose other end the Worker receives them on (ADR-0165).
    pub fn attach_descriptor_lane(&self, lane: StdUnixDatagram) {
        if let Ok(mut descriptors) = self.inner.descriptors.lock() {
            *descriptors = Some(lane);
        }
    }

    /// Only the one-shot Submit may create a remote descriptor owner.
    fn deliver_prepared_descriptor(
        &self,
        ticket: &str,
        descriptor: &ReadyDescriptor,
        admission_deadline: Instant,
    ) -> Result<(), WorkerConnectionError> {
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
        match &descriptor.resource {
            PreparedFile::Reader {
                file, preparation, ..
            } => {
                let preparation = preparation
                    .as_ref()
                    .ok_or(WorkerConnectionError::FailedPrecondition)?;
                // Same existing send lock serializes the first original payer
                // with the first actual nonzero ordinal and actual144+FD send.
                self.ensure_native_pregrant_highwater_original(preparation)?;
                self.ensure_native_ping_staging_original(preparation)?;
                self.ensure_native_remote_raw_staging_original(preparation)?;
                preparation.send(
                    lane,
                    std::os::fd::AsFd::as_fd(file),
                    &self.inner.next_native_pregrant,
                )?;
                self.commit_native_remote_raw_staging_original(preparation)?;
                // A process-owned Base can share this wake, but not its Open
                // payer or selector. Worker drains the two actual datagrams in
                // order before it reads the Metadata PING.
                use reader_preparation::ProcessBaseBinding;
                let process_base = preparation.send_process_base_before_wake(self, lane)?;
                drop(descriptors); // sole reverse Job reader needs this SAME lane
                let result = (|| {
                    if process_base == ProcessBaseBinding::Follower {
                        preparation.wait_for_process_base(self, false)?;
                    }
                    preparation.wake(self)?;
                    self.open_raw_job_channel_after_commit(preparation)?;
                    while !preparation.ready()? {
                        if !self.is_live() {
                            return Err(WorkerConnectionError::WorkerLost);
                        }
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    match process_base {
                        ProcessBaseBinding::Sender => preparation.wait_for_process_base(self, true),
                        ProcessBaseBinding::Follower => Ok(()),
                        ProcessBaseBinding::Legacy => preparation.bind_connection_base(self),
                    }
                })();
                if process_base == ProcessBaseBinding::Sender && result.is_err() {
                    self.fail_process_base_binding();
                }
                result
            }
            PreparedFile::Plain(file) => {
                crate::descriptor_lane::send(lane, ticket, std::os::fd::AsFd::as_fd(file))
                    .map_err(|_| WorkerConnectionError::ControlTimeout)
            }
            PreparedFile::Leased(lease) => crate::descriptor_lane::send_checked(
                lane,
                ticket,
                lease.delivery_descriptor(),
                || lease.verify_before_delivery(admission_deadline),
            )
            .map_err(|error| match error {
                crate::descriptor_lane::CheckedSendError::Check(error) => {
                    WorkerConnectionError::FileReadLease(error.kind)
                }
                crate::descriptor_lane::CheckedSendError::Io(_) => {
                    WorkerConnectionError::ControlTimeout
                }
            }),
        }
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
        self.prepare_job_with_optional_query_settings(request, None, frozen, None)
    }

    pub fn prepare_query_job_with_policy(
        &self,
        request: HostJobRequest,
        settings: QuerySettingsSnapshotV1,
        frozen: FrozenHostJobPolicy,
    ) -> Result<PreparedHostJob, WorkerConnectionError> {
        self.prepare_job_with_optional_query_settings(request, Some(settings), frozen, None)
    }

    fn prepare_job_with_optional_query_settings(
        &self,
        mut request: HostJobRequest,
        query_settings: Option<QuerySettingsSnapshotV1>,
        frozen: FrozenHostJobPolicy,
        native_reader: Option<MetadataCustody>,
    ) -> Result<PreparedHostJob, WorkerConnectionError> {
        let source_admission_deadline = Instant::now()
            .checked_add(Duration::from_secs(
                frozen.values.open_read.open_deadline_seconds,
            ))
            .ok_or(WorkerConnectionError::InvalidRequest)?;
        if !self.is_live() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        if matches!(
            request
                .source_authority
                .as_ref()
                .and_then(|source| source.scope.as_ref()),
            Some(
                prisena_format_plugin_contract::grpc_wire::source_authority::Scope::ReaderRange(_)
            )
        ) {
            if native_reader.is_none() {
                return Err(WorkerConnectionError::FailedPrecondition);
            }
        } else if native_reader.is_some() {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        // Ticket size is included in every preflight bound, but minting one
        // creates no Worker right. Raw pre-delivered tickets are not accepted.
        if let Some(ticket) = request
            .source_authority
            .as_mut()
            .and_then(source_descriptor_ticket_mut)
        {
            if ticket.is_some() {
                return Err(WorkerConnectionError::InvalidRequest);
            }
            *ticket = Some(if native_reader.is_some() {
                native_submit_construction::mint_native_ticket()?
            } else {
                crate::descriptor_lane::mint_ticket()
                    .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            });
        }
        if let Some(output) = request.output_authority.as_mut() {
            if output.descriptor_ticket.is_some() {
                return Err(WorkerConnectionError::InvalidRequest);
            }
            output.descriptor_ticket = Some(
                crate::descriptor_lane::mint_ticket()
                    .map_err(|_| WorkerConnectionError::ProtocolFailure)?,
            );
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
        let settings_revision = if native_reader.is_some() {
            prisena_format_plugin_contract::worker_policy_revision_native_v1(
                frozen.document_revision,
            )
        } else {
            worker_policy_revision_v1(frozen.document_revision)
        };
        let job_policy_values = if native_reader.is_some() {
            prisena_format_plugin_contract::encode_worker_job_policy_native_v1(frozen.values)
        } else {
            encode_worker_job_policy_v1(frozen.values)
        };
        let declaration = self
            .inner
            .declarations
            .get(&request.operation_key)
            .ok_or(WorkerConnectionError::InvalidRequest)?;
        // A captured copy (ADR-0242) reaches only an Open that declares it,
        // with provenance its Worker accepts: an undeclared plugin is refused
        // here, before any right is attached or sent.
        if let Some(
            prisena_format_plugin_contract::grpc_wire::source_authority::Scope::CapturedCopy(copy),
        ) = request
            .source_authority
            .as_ref()
            .and_then(|source| source.scope.as_ref())
        {
            if declaration.class != OperationClassV1::Open
                || !declaration.required_authority.contains(
                    &prisena_format_plugin_contract::OperationAuthorityKindV1::CapturedCopyRead,
                )
            {
                return Err(WorkerConnectionError::PermissionDenied);
            }
            if prisena_format_plugin_contract::captured_copy::CapturedCopyProvenance::from_wire(
                copy,
            )
            .is_err()
            {
                return Err(WorkerConnectionError::InvalidRequest);
            }
        }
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
        let sequence = next_identity(&NEXT_PREPARED_JOB)?;
        let private_request_bytes = request.private_request.len() as u64;
        let retryable_staged_input =
            (request.private_request.len() > MAX_INLINE_PRIVATE_REQUEST_BYTES).then(|| {
                Arc::new(RetryableStagedInput {
                    transfer_id: format!(
                        "input-{}-{sequence}",
                        self.inner.call_context.connection_epoch
                    ),
                    bytes: Mutex::new(Some(Arc::new(request.private_request.clone()))),
                    staged_at: Mutex::new(Instant::now()),
                })
            });
        if request
            .owner
            .window_id
            .as_deref()
            .is_none_or(|value| !valid_wire_id(value, 96))
            || request
                .owner
                .owner_id
                .as_deref()
                .is_none_or(|value| !valid_wire_id(value, 96))
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let mut wire = SubmitJobRequest {
            context: None,
            owner: Some(request.owner),
            session: request.session_id.map(|session_id| SessionReference {
                session_id: Some(session_id),
            }),
            operation_key: Some(declaration.operation_key.clone()),
            function_id: Some(declaration.function_id.clone()),
            inline_private_json: if retryable_staged_input.is_some() {
                Vec::new()
            } else {
                request.private_request
            },
            // Until it is staged, the reference staging will return: the
            // same transfer id and byte count, and a digest's 32 bytes.
            staged_input: retryable_staged_input
                .as_ref()
                .map(|retryable| TransferReference {
                    transfer_id: Some(retryable.transfer_id.clone()),
                    encoded_bytes: private_request_bytes,
                    object_sha256: vec![0; 32],
                }),
            policy: Some(JobPolicySnapshot {
                settings_revision: Some(settings_revision),
                policy_schema_sha256: Some(if native_reader.is_some() {
                    prisena_format_plugin_contract::native_source_layouts::WORKER_JOB_POLICY_SCHEMA_SHA256.to_owned()
                } else {
                    worker_job_policy_schema_sha256_v1().0
                }),
                values: job_policy_values,
            }),
            source_reference: request.source_reference,
            connection_revision: request.connection_revision,
            source_authority: request.source_authority,
            query_settings_json,
            output_authority: request.output_authority,
        };
        // Refused here, a submit too large for its control message fails
        // alone; sent, it would end the Job channel and the connection.
        if !submit_fits_control_message(&wire, &self.inner.call_context) {
            return Err(WorkerConnectionError::RequestTooLarge);
        }
        if let Some(retryable) = &retryable_staged_input {
            let bytes = retryable
                .bytes
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?
                .clone()
                .ok_or(WorkerConnectionError::ProtocolFailure)?;
            wire.staged_input =
                Some(self.stage_input(retryable.transfer_id.clone(), bytes.as_slice())?);
            *retryable
                .staged_at
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)? = Instant::now();
        }
        let mut policy = self
            .inner
            .policies
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        policy.maximum_accepted_cancel_drain_seconds = policy
            .maximum_accepted_cancel_drain_seconds
            .max(frozen.values.cancel_drain_seconds);
        Ok(PreparedHostJob {
            connection: Arc::downgrade(&self.inner),
            rights_budget: Arc::clone(&self.inner.prepared_rights),
            source_lease_policy: declaration.local_file_read_lease.clone(),
            source_admission_deadline,
            sequence,
            attempted: AtomicBool::new(false),
            request: wire,
            native_reader,
            native_preparation: None,
            retryable_staged_input,
            descriptors: Mutex::new(Some(PreparedDescriptors::default())),
        })
    }

    /// Submit a prepared Job on the connection's Job channel (ADR-0168). The
    /// Worker pushes the Job's snapshots to the returned handle, which steers
    /// the Job; a submit the Worker does not answer in time fails the
    /// connection.
    pub fn submit_on_channel(
        &self,
        prepared: &PreparedHostJob,
    ) -> Result<HostChannelJob, WorkerConnectionError> {
        if !std::sync::Weak::ptr_eq(&prepared.connection, &Arc::downgrade(&self.inner)) {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        prepared
            .attempted
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| WorkerConnectionError::Conflict)?;
        let descriptors = prepared
            .descriptors
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .take()
            .ok_or(WorkerConnectionError::Conflict)?;
        let source_ticket = prepared
            .request
            .source_authority
            .as_ref()
            .and_then(source_descriptor_ticket);
        let output_ticket = prepared
            .request
            .output_authority
            .as_ref()
            .and_then(|output| output.descriptor_ticket.as_deref());
        if source_ticket.is_some() != descriptors.source.is_some()
            || output_ticket.is_some() != descriptors.output.is_some()
        {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let timeout = self.control_timeout()?;
        self.refresh_staged_input(prepared)?;
        let channel = self.job_channel_for_prepared(prepared)?;
        channel.require_reader_retirement(prepared)?;
        // Final admission is completed for every right before the first send.
        // A local refusal drops both source/output owners and keeps the epoch.
        let descriptors = ReadyDescriptors {
            source: descriptors
                .source
                .map(|descriptor| {
                    descriptor.ready(
                        prepared.source_lease_policy.as_ref(),
                        prepared.source_admission_deadline,
                    )
                })
                .transpose()?,
            output: descriptors
                .output
                .map(|descriptor| descriptor.ready(None, prepared.source_admission_deadline))
                .transpose()?,
        };
        let native_submit = prepared
            .native_preparation
            .as_ref()
            .is_some_and(|original| original.has_event_scope());
        let request = if native_submit {
            None
        } else {
            let mut request = prepared.request.clone();
            request.context = Some(self.inner.call_context.clone());
            Some(request)
        };
        let delivery_started = source_ticket.is_some() || output_ticket.is_some();
        let outcome = (|| {
            if let (Some(ticket), Some(descriptor)) = (source_ticket, descriptors.source.as_ref()) {
                self.deliver_prepared_descriptor(
                    ticket,
                    descriptor,
                    prepared.source_admission_deadline,
                )?;
            }
            if let (Some(ticket), Some(descriptor)) = (output_ticket, descriptors.output.as_ref()) {
                self.deliver_prepared_descriptor(
                    ticket,
                    descriptor,
                    prepared.source_admission_deadline,
                )?;
            }
            // The kernel/Worker owns the sent rights from this point. The
            // prepared Host value cannot extend a lock beyond its submission.
            drop(descriptors);
            let answer = if native_submit {
                channel.call_prepared_native_submit(
                    &prepared.request,
                    &self.inner.call_context,
                    timeout,
                    prepared.sequence(),
                )
            } else {
                channel.call_prepared(
                    prisena_format_plugin_contract::grpc_wire::job_request::Body::Submit(Box::new(
                        request.ok_or(WorkerConnectionError::ProtocolFailure)?,
                    )),
                    timeout,
                    prepared.sequence(),
                )
            }?;
            Ok((channel, answer))
        })();
        let (channel, answer) = match outcome {
            Ok(submitted) => submitted,
            // A lease Check is raised only before a send, after zero or more
            // would-block attempts. No right was committed, so keep the epoch.
            Err(error @ WorkerConnectionError::FileReadLease(_)) => return Err(error),
            Err(error)
                if self.is_live()
                    && !self.process_base_binding_failed()
                    && prepared
                        .native_preparation
                        .as_ref()
                        .is_some_and(|original| {
                            original.quarantine_before_base(
                                &error,
                                self.require_native_connection_control_ready().is_ok(),
                            )
                        }) =>
            {
                // A known local before-base cancel/deadline/qualification
                // refusal must not kill the existing Local/S3 Worker epoch.
                // The attempted Prepared cannot produce NeverAttempted; its
                // original installed retirement node retains SAME custody and
                // all original debt until a real matching epoch reap. Neither
                // MetadataRejected nor this branch invents Bootstrap/Control
                // facts, a refund, a replacement account or a remote receipt.
                return Err(error);
            }
            Err(error @ WorkerConnectionError::ControlTimeout) => {
                self.fail_protocol();
                return Err(error);
            }
            Err(error) => {
                if delivery_started {
                    // A sent right without a known admission outcome is not
                    // left queued in a reusable epoch. Supervision reaps it.
                    self.fail_protocol();
                }
                return Err(error);
            }
        };
        answer.outcome.disposition()?;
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
            #[cfg(feature = "hdfs-reader-test-barriers")]
            native_release_state: std::sync::atomic::AtomicU8::new(0),
            prepared_sequence: prepared.sequence(),
            reader_supply_state: std::sync::atomic::AtomicU8::new(reader_delivery::SUPPLY_UNUSED),
        })
    }

    /// Changes whenever the Worker pushes a snapshot of one of the
    /// connection's channel Jobs, and when the channel ends: a watch waits on
    /// it instead of polling, then reads each handle's latest snapshot.
    pub fn job_changes(&self) -> NativeJobChangesReceiver {
        self.inner.job_changes.subscribe()
    }

    /// The connection's Job channel, opened on first use.
    /// Install original caller-prepaid notification storage before the first
    /// metadata descriptor or Submit can leave this native connection. This
    /// accepts no numeric payer or qualification claim and constructs no Source.
    pub fn install_reader_retirement<S: NativeRetirementSink>(
        &self,
        prepared: &PreparedHostJob,
        node: Box<RetirementNode<S>>,
    ) -> Result<(), NativeRetirementInstallRefused<S>> {
        let preflight = (|| {
            if !prepared.belongs_to_connection(self) {
                return Err(WorkerConnectionError::PermissionDenied);
            }
            let descriptors = prepared
                .descriptors
                .lock()
                .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
            if descriptors.is_none() || prepared.attempted.load(Ordering::Acquire) {
                return Err(WorkerConnectionError::Conflict);
            }
            let channel = self.job_channel_for_prepared(prepared)?;
            Ok((channel, descriptors))
        })();
        // Preserve the existing Prepared-descriptor exclusion through actual
        // installation; a refusal still returns the exact never-installed Box.
        let (channel, _descriptors) = match preflight {
            Ok(guarded) => guarded,
            Err(error) => return Err(NativeRetirementInstallRefused { error, node }),
        };
        channel.install_retirement(prepared, node)
    }

    /// Independently paid Format observer, bound before its actual partition
    /// supply. It never waits on the retained Source's eventual last Drop.
    pub fn install_format_retirement<S: NativeRetirementSink>(
        &self,
        job: &HostChannelJob,
        node: Box<RetirementNode<S>>,
    ) -> Result<NativeFormatRegistration, NativeRetirementInstallRefused<S>> {
        let preflight = (|| {
            if !job.belongs_to_connection(self) {
                return Err(WorkerConnectionError::PermissionDenied);
            }
            self.job_channel()
        })();
        let channel = match preflight {
            Ok(channel) => channel,
            Err(error) => return Err(NativeRetirementInstallRefused { error, node }),
        };
        channel.install_format_retirement(job, node)
    }

    pub(crate) fn record_actual_format_reap(
        &self,
        proof: crate::supervision::ActualWorkerReap<'_>,
    ) -> Result<(), WorkerConnectionError> {
        if !Arc::ptr_eq(&self.inner, &proof.connection().inner) {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        self.record_native_worker_base_reap()?;
        let channel = self
            .inner
            .job_channel
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .clone();
        if let Some(channel) = channel {
            channel.actual_reap(self)?;
        }
        Ok(())
    }

    /// Initialize the SAME existing ordinary RunJobs/sole reverse observer
    /// before a feature-only financial fixture creates any HDFS original or
    /// native Host adoption. No fake Submit/Job, new IO, reader, queue or role.
    /// Production's existing lazy startup remains unchanged.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub fn initialize_ordinary_job_channel_for_financial_test(
        &self,
    ) -> Result<(), WorkerConnectionError> {
        let _ordinary = self
            .inner
            .native_host_base
            .enter_ordinary_job_channel_initialization()?;
        drop(self.job_channel()?);
        Ok(())
    }
    fn open_raw_job_channel_after_commit(
        &self,
        original: &reader_preparation::Preparation,
    ) -> Result<(), WorkerConnectionError> {
        let slot = self
            .inner
            .job_channel
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        let channel = slot
            .as_ref()
            .ok_or(WorkerConnectionError::FailedPrecondition)?;
        channel.open_after_committed(self, original)
    }

    fn job_channel_for_prepared(
        &self,
        prepared: &PreparedHostJob,
    ) -> Result<Arc<JobChannel>, WorkerConnectionError> {
        if !prepared.belongs_to_connection(self) {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        let Some(original) = prepared.native_preparation.as_ref() else {
            return self.job_channel();
        };
        if !self.is_live() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        original.check()?;
        // Before returning an ordinary-born channel for first native use too.
        self.ensure_native_raw_staging_original(original)?;
        let mut slot = self
            .inner
            .job_channel
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if let Some(channel) = slot.as_ref() {
            channel.require_prepared_source_route(self, original)?;
            channel.usable()?;
            return Ok(Arc::clone(channel));
        }
        let channel = JobChannel::open_for_prepared(self, original)?;
        *slot = Some(Arc::clone(&channel));
        Ok(channel)
    }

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
        if query_run
            .as_ref()
            .is_some_and(|run| !query_run_states_its_result(run, &reference, bytes.len()))
        {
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
        reference: ResultReference,
    ) -> Result<HostResultStream, WorkerConnectionError> {
        let expected_bytes = reference.encoded_bytes;
        let expected_sha256 = Some(reference.object_sha256.clone());
        self.begin_fetch(reference, None, expected_bytes, expected_sha256)
    }

    /// Fetch chunk `ordinal` of a result's evidence segment (ADR-0181), as
    /// its own transfer on the bulk lane, after the result itself. The
    /// Worker serves each chunk once and in order and refuses a repeated,
    /// out-of-order or expired one as a failed precondition, which leaves
    /// the connection live. Every chunk but the last is exactly
    /// `EVIDENCE_CHUNK_BYTES` long; a chunk of any other length fails the
    /// connection as a malformed transfer does. The chunk's own digest is
    /// the transfer's; the whole segment's SHA-256 is the caller's to check
    /// once every chunk has arrived.
    pub fn fetch_evidence_chunk(
        &self,
        reference: ResultReference,
        ordinal: u32,
    ) -> Result<Vec<u8>, WorkerConnectionError> {
        let expected = reference
            .evidence_segment
            .as_ref()
            .filter(|segment| valid_evidence_segment_reference(segment))
            .and_then(|segment| evidence_chunk_bytes(segment.encoded_bytes, ordinal))
            .ok_or(WorkerConnectionError::InvalidRequest)?;
        let capacity =
            usize::try_from(expected).map_err(|_| WorkerConnectionError::CapacityExceeded)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(capacity)
            .map_err(|_| WorkerConnectionError::CapacityExceeded)?;
        let mut stream = self.begin_fetch(reference, Some(ordinal), expected, None)?;
        while let Some(chunk) = stream.next_chunk()? {
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    /// Begin one result transfer: the result object, or one chunk of its
    /// evidence segment. The stream holds the transfer to exactly
    /// `expected_bytes` and, when given, `expected_sha256`.
    fn begin_fetch(
        &self,
        mut reference: ResultReference,
        evidence_chunk: Option<u32>,
        expected_bytes: u64,
        expected_sha256: Option<Vec<u8>>,
    ) -> Result<HostResultStream, WorkerConnectionError> {
        reference.context = Some(self.inner.call_context.clone());
        let transfer_id = format!(
            "{}-{}-{}",
            if evidence_chunk.is_some() {
                "evidence"
            } else {
                "result"
            },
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
                evidence_chunk,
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
            expected_bytes,
            expected_sha256,
            deadline,
            finished: false,
        })
    }

    /// Release a Session the Worker published: the Worker cancels the
    /// Session's unfinished Jobs and discards their available results.
    pub fn release_session(
        &self,
        owner: OwnerReference,
        session_id: String,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        let acknowledgement =
            self.control_rpc(self.control_timeout()?, |mut client, timeout| {
                let mut request = tonic::Request::new(ReleaseSessionRequest {
                    context: Some(self.inner.call_context.clone()),
                    owner: Some(owner),
                    session: Some(SessionReference {
                        session_id: Some(session_id),
                    }),
                });
                request.set_timeout(timeout);
                async move { client.release_session(request).await }
            })?;
        decode_ack(acknowledgement)
    }

    /// Release an owner: the Worker cancels its unfinished Jobs and discards
    /// their available results.
    pub fn release_owner(
        &self,
        owner: OwnerReference,
    ) -> Result<AckDisposition, WorkerConnectionError> {
        let acknowledgement =
            self.control_rpc(self.control_timeout()?, |mut client, timeout| {
                let mut request = tonic::Request::new(ReleaseOwnerRequest {
                    context: Some(self.inner.call_context.clone()),
                    owner: Some(owner),
                });
                request.set_timeout(timeout);
                async move { client.release_owner(request).await }
            })?;
        decode_ack(acknowledgement)
    }

    /// An optional isolated diagnostic endpoint, never a readiness condition.
    pub fn diagnostic_endpoint(&self) -> Option<Arc<prisena_worker_diagnostics::Endpoint>> {
        self.inner
            .diagnostics
            .get()
            .map(|(endpoint, _)| endpoint.clone())
    }
    /// Called only after the Host accepts this exact epoch's Job mapping.
    pub fn bind_diagnostic_job(
        &self,
        worker_id: &str,
        owner: &str,
        host_id: &str,
        operation: OperationClassV1,
    ) {
        if let Some((_, binding)) = self.inner.diagnostics.get() {
            crate::streaming_diagnostics::bind(binding, worker_id, owner, host_id, operation);
        }
    }
    pub(crate) fn attach_diagnostics(
        &self,
        endpoint: Arc<prisena_worker_diagnostics::Endpoint>,
        binding: Arc<crate::streaming_diagnostics::Binding>,
    ) {
        let _ = self.inner.diagnostics.set((endpoint, binding));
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
                    && report.query_resources.as_ref().is_some_and(|status| {
                        prisena_format_plugin_contract::valid_query_resource_status_v1(
                            status, revision, settings,
                        )
                    })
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
        let staged_input = if private_request.len() > MAX_INLINE_PRIVATE_REQUEST_BYTES {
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

    fn bulk_rpc<'a, T, F, Fut>(
        &'a self,
        timeout: Duration,
        build: F,
    ) -> Result<T, WorkerConnectionError>
    where
        F: FnOnce(BulkLaneClient<BulkDispatch<'a>>, Duration) -> Fut,
        Fut: Future<Output = Result<tonic::Response<T>, Status>>,
    {
        if !self.is_live() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        let gate = self
            .inner
            .bulk
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        let client = BulkLaneClient::new(BulkDispatch {
            channel: self.inner.native_bulk_channel.clone(),
            gate: Some(gate),
        })
        .max_decoding_message_size(BULK_ENCODED_MESSAGE_BYTES)
        .max_encoding_message_size(BULK_ENCODED_MESSAGE_BYTES);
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

    fn projection_rpc<'a, T, F, Fut>(
        &'a self,
        timeout: Duration,
        build: F,
    ) -> Result<T, RetainedProjectionError>
    where
        F: FnOnce(BulkLaneClient<BulkDispatch<'a>>, Duration) -> Fut,
        Fut: Future<Output = Result<tonic::Response<T>, Status>>,
    {
        if !self.is_live() {
            return Err(WorkerConnectionError::WorkerLost.into());
        }
        let gate = self
            .inner
            .bulk
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        let client = BulkLaneClient::new(BulkDispatch {
            channel: self.inner.native_bulk_channel.clone(),
            gate: Some(gate),
        })
        .max_decoding_message_size(BULK_ENCODED_MESSAGE_BYTES)
        .max_encoding_message_size(BULK_ENCODED_MESSAGE_BYTES);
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
        let before = wire_counting_gate();
        let mut counts = WorkerWireCounts {
            complete: false,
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
        };
        let after = wire_counting_gate();
        counts.complete = wire_counting_complete(
            self.inner.control_connector.opened_gate,
            self.inner.bulk_connector.opened_gate,
            before,
            after,
        );
        counts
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
    /// The exact length the reference states for this transfer's object.
    expected_bytes: u64,
    /// The object's digest when the reference states it: a result object's.
    /// An evidence chunk's digest is only the transfer's own.
    expected_sha256: Option<Vec<u8>>,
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
                || transfer.encoded_bytes != self.expected_bytes
                || self
                    .expected_sha256
                    .as_ref()
                    .is_some_and(|digest| transfer.object_sha256 != *digest)
            {
                return Err(self.fail(WorkerConnectionError::ProtocolFailure));
            }
            self.finished = true;
            return Ok(None);
        };
        // Every transport chunk states the object's total; one that differs
        // from the reference fails before its bytes are kept.
        if chunk.transfer_id.as_deref() != Some(self.transfer_id.as_str())
            || chunk.encoded_total != self.expected_bytes
        {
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

const INHERITED_WORKER_ORIGIN: &str = "http://prisena-format-worker.invalid";

async fn inherited_channel(
    stream: StdUnixStream,
    counts: Arc<ConnectorCounts>,
    deadline: Duration,
) -> Result<Channel, WorkerConnectionError> {
    let stream = Arc::new(Mutex::new(Some(
        UnixStream::from_std(stream).map_err(|_| WorkerConnectionError::InvalidConfiguration)?,
    )));
    let connector = inherited_connector::NativeInheritedConnector::new(stream, counts);
    Endpoint::from_static(INHERITED_WORKER_ORIGIN)
        .initial_stream_window_size(HTTP2_FLOW_CONTROL_WINDOW_BYTES)
        .initial_connection_window_size(HTTP2_FLOW_CONTROL_WINDOW_BYTES)
        .http2_adaptive_window(false)
        .connect_timeout(deadline)
        .connect_with_source_named_connector(connector)
        .await
        .map_err(|_| WorkerConnectionError::HandshakeTimeout)
}

fn monitor_lane(
    inner: std::sync::Weak<ConnectionInner>,
    mut stream: tonic::Streaming<prisena_format_plugin_contract::grpc_wire::LaneWatchEvent>,
    stop: CancellationToken,
    role: HostThreadRole,
) -> Result<(), WorkerConnectionError> {
    let connection = inner.upgrade().ok_or(WorkerConnectionError::WorkerLost)?;
    let runtime = Arc::clone(&connection.runtime);
    connection.native_host_threads.start(role, move || {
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
    })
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
    // These are fixed native admission codes, not parsed engine diagnostics.
    match (status.code(), status.message()) {
        (Code::ResourceExhausted, "queryExecutionBudgetExceeded") => {
            return WorkerConnectionError::QueryExecutionBudgetExceeded;
        }
        (Code::FailedPrecondition, "queryResourcePolicyDraining") => {
            return WorkerConnectionError::QueryResourcePolicyDraining;
        }
        (Code::ResourceExhausted, "queryMemoryOvercommitted") => {
            return WorkerConnectionError::QueryMemoryOvercommitted;
        }
        _ => {}
    }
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

/// The checks every snapshot the Job channel pushes for a known Job passes.
fn valid_job_snapshot(snapshot: &JobSnapshot, context: &CallContext) -> bool {
    // An ordinary reply cannot create a native source or readiness subscription.
    snapshot.reader_readiness.is_none() && valid_job_snapshot_fields(snapshot, context)
}

fn valid_job_snapshot_fields(snapshot: &JobSnapshot, context: &CallContext) -> bool {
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
        // A failed or canceled Job's only result is a Query's partial Run
        // Evidence (ADR-0181): an empty Results object beside the segment and
        // the Run's envelope.
        || (matches!(state, Some(JobState::Failed | JobState::Canceled))
            && snapshot
                .result
                .as_ref()
                .is_some_and(|result| !evidence_only_result(result)))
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
        // An evidence segment is only ever a Query Run's, beside its
        // envelope, and states its exact geometry.
        && result.evidence_segment.as_ref().is_none_or(|segment| {
            valid_evidence_segment_reference(segment)
                && result.query_run_envelope_json.is_some()
                && result.generation_result_envelope_json.is_none()
                && result.published_session.is_none()
        })
}

/// Whether a Query Run's envelope states the result the transport carries:
/// its Results object of `results_bytes` (none for a failed or canceled
/// Run) and its evidence segment (ADR-0181), or no segment — no byte, no
/// chunk — when the Worker's staged evidence admitted nothing of it.
fn query_run_states_its_result(
    run: &QueryRunEnvelopeV1,
    reference: &ResultReference,
    results_bytes: usize,
) -> bool {
    let results_agree = match &run.result_coverage {
        Some(coverage) => {
            coverage.result_payload_bytes == reference.encoded_bytes
                && coverage.result_payload_bytes == results_bytes as u64
        }
        // A failed or canceled Run's result holds no Results object.
        None => reference.encoded_bytes == 0 && results_bytes == 0,
    };
    let segment_agrees = match reference.evidence_segment.as_ref() {
        Some(segment) => {
            segment.encoded_bytes == run.evidence_segment.bytes
                && segment.chunks == run.evidence_segment.chunks
        }
        None => run.evidence_segment.bytes == 0 && run.evidence_segment.chunks == 0,
    };
    results_agree && segment_agrees
}

/// The SHA-256 of zero bytes: an evidence-only result's Results object.
const EMPTY_OBJECT_SHA256: [u8; 32] = [
    0xe3, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14, 0x9a, 0xfb, 0xf4, 0xc8, 0x99, 0x6f, 0xb9, 0x24,
    0x27, 0xae, 0x41, 0xe4, 0x64, 0x9b, 0x93, 0x4c, 0xa4, 0x95, 0x99, 0x1b, 0x78, 0x52, 0xb8, 0x55,
];

/// The result of a Query that failed or was canceled after it kept partial
/// evidence: an empty Results object, the Run's envelope and the segment,
/// and nothing a Session or a Generation publishes.
fn evidence_only_result(result: &ResultReference) -> bool {
    result.encoded_bytes == 0
        && result.object_sha256 == EMPTY_OBJECT_SHA256
        && result.evidence_segment.is_some()
        && result.query_run_envelope_json.is_some()
        && result.generation_result_envelope_json.is_none()
        && result.published_session.is_none()
}

fn decode_ack(acknowledgement: ControlAck) -> Result<AckDisposition, WorkerConnectionError> {
    AckDisposition::try_from(acknowledgement.disposition)
        .ok()
        .filter(|disposition| *disposition != AckDisposition::Unspecified)
        .ok_or(WorkerConnectionError::ProtocolFailure)
}

/// The descriptor ticket a source grant names: a local file or table root,
/// or a captured copy (ADR-0242). A remote grant delivers no descriptor.
fn source_descriptor_ticket(source: &SourceAuthority) -> Option<&str> {
    use prisena_format_plugin_contract::grpc_wire::source_authority::Scope;
    match source.scope.as_ref()? {
        Scope::Local(local) => local.descriptor_ticket.as_deref(),
        Scope::CapturedCopy(copy) => copy.descriptor_ticket.as_deref(),
        Scope::ReaderRange(reader) => reader.metadata_descriptor_ticket.as_deref(),
        Scope::Remote(_) => None,
    }
}

/// Where a descriptor-delivering grant states its ticket.
fn source_descriptor_ticket_mut(source: &mut SourceAuthority) -> Option<&mut Option<String>> {
    use prisena_format_plugin_contract::grpc_wire::source_authority::Scope;
    match source.scope.as_mut()? {
        Scope::Local(local) => Some(&mut local.descriptor_ticket),
        Scope::CapturedCopy(copy) => Some(&mut copy.descriptor_ticket),
        Scope::ReaderRange(reader) => Some(&mut reader.metadata_descriptor_ticket),
        Scope::Remote(_) => None,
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
    #[test]
    fn host_request_and_prepared_job_debug_hide_source_bearer_capabilities() {
        use prisena_format_plugin_contract::grpc_wire::{
            LocalSourceAuthority, LocalSourceForm, source_authority,
        };
        let request = super::HostJobRequest {
            operation_key: "synthetic.open.v1".into(),
            owner: Default::default(),
            session_id: None,
            private_request: Vec::new(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(prisena_format_plugin_contract::grpc_wire::SourceAuthority {
                source_reference: Some("source-native".into()),
                scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
                    form: LocalSourceForm::TableRoot as i32,
                    canonical_path: b"/source-path-sentinel".to_vec(),
                    canonical_metadata_path: Vec::new(),
                    descriptor_ticket: Some("a".repeat(32)),
                    sandbox_extension: Some("dummy-token-do-not-log-sentinel".into()),
                })),
            }),
            output_authority: None,
        };
        let prepared = super::PreparedHostJob {
            connection: std::sync::Weak::new(),
            rights_budget: Arc::new(AtomicUsize::new(0)),
            source_lease_policy: None,
            source_admission_deadline: Instant::now(),
            sequence: 1,
            attempted: AtomicBool::new(false),
            request: prisena_format_plugin_contract::grpc_wire::SubmitJobRequest {
                source_authority: request.source_authority.clone(),
                ..Default::default()
            },
            native_reader: None,
            native_preparation: None,
            retryable_staged_input: None,
            descriptors: Mutex::new(Some(PreparedDescriptors::default())),
        };
        for debug in [format!("{request:?}"), format!("{prepared:?}")] {
            assert!(debug.contains("LocalSourceAuthority([REDACTED])"));
            assert!(!debug.contains("dummy-token-do-not-log-sentinel"));
            assert!(!debug.contains("source-path-sentinel"));
        }
    }

    use super::*;
    #[test]
    #[ignore = "local release actual CountedIo Off per-poll wrapper microbenchmark"]
    fn observability_lane_off_microbaseline() {
        use prisena_format_plugin_contract::performance_baseline::*;
        use prisena_format_plugin_contract::performance_micro_series as bench;
        struct ReadyIo {
            pending: bool,
        }
        impl AsyncRead for ReadyIo {
            fn poll_read(
                self: Pin<&mut Self>,
                _: &mut Context<'_>,
                b: &mut ReadBuf<'_>,
            ) -> Poll<io::Result<()>> {
                if self.pending {
                    Poll::Pending
                } else {
                    b.put_slice(&[0]);
                    Poll::Ready(Ok(()))
                }
            }
        }
        impl AsyncWrite for ReadyIo {
            fn poll_write(
                self: Pin<&mut Self>,
                _: &mut Context<'_>,
                b: &[u8],
            ) -> Poll<io::Result<usize>> {
                Poll::Ready(Ok(b.len()))
            }
            fn poll_write_vectored(
                self: Pin<&mut Self>,
                _: &mut Context<'_>,
                b: &[IoSlice<'_>],
            ) -> Poll<io::Result<usize>> {
                Poll::Ready(Ok(b.iter().map(|x| x.len()).sum()))
            }
            fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
                Poll::Ready(Ok(()))
            }
            fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
                Poll::Ready(Ok(()))
            }
        }
        set_wire_counting(false);
        let counts = Arc::new(ConnectorCounts::default());
        let mut counted = CountedIo {
            stream: ReadyIo { pending: false },
            counts: counts.clone(),
        };
        let mut plain = ReadyIo { pending: false };
        let mut series = vec![];
        for pending in [false, true] {
            counted.stream.pending = pending;
            plain.pending = pending;
            let mut left = [0];
            let mut right = [0];
            series.push(bench!(
                PerformanceBaselineProducerV1::HostLane,
                if pending {
                    PerformanceBaselineMetricV1::LanePendingRead
                } else {
                    PerformanceBaselineMetricV1::LaneReadyRead
                },
                PerformanceBaselineModeV1::Off,
                100_000,
                || Pin::new(&mut counted).poll_read(
                    &mut Context::from_waker(std::task::Waker::noop()),
                    &mut ReadBuf::new(&mut left)
                ),
                || Pin::new(&mut plain).poll_read(
                    &mut Context::from_waker(std::task::Waker::noop()),
                    &mut ReadBuf::new(&mut right)
                )
            ));
        }
        let bytes = [0];
        let slices = [IoSlice::new(&bytes)];
        series.push(bench!(
            PerformanceBaselineProducerV1::HostLane,
            PerformanceBaselineMetricV1::LaneReadyWrite,
            PerformanceBaselineModeV1::Off,
            100_000,
            || Pin::new(&mut counted)
                .poll_write(&mut Context::from_waker(std::task::Waker::noop()), &bytes),
            || Pin::new(&mut plain)
                .poll_write(&mut Context::from_waker(std::task::Waker::noop()), &bytes)
        ));
        series.push(bench!(
            PerformanceBaselineProducerV1::HostLane,
            PerformanceBaselineMetricV1::LaneVectoredWrite,
            PerformanceBaselineModeV1::Off,
            100_000,
            || Pin::new(&mut counted)
                .poll_write_vectored(&mut Context::from_waker(std::task::Waker::noop()), &slices),
            || Pin::new(&mut plain)
                .poll_write_vectored(&mut Context::from_waker(std::task::Waker::noop()), &slices)
        ));
        assert_eq!(counts.read_bytes.load(Ordering::Relaxed), 0);
        assert_eq!(counts.written_bytes.load(Ordering::Relaxed), 0);
        println!(
            "prisena-performance-baseline {}",
            baseline_line(series).unwrap()
        );
    }
    use prisena_format_plugin_contract::grpc_wire::{
        EvidenceSegmentReference, JobAck, JobEvent, JobRequest, LaneHelloReply, LaneWatchEvent,
        ProjectionChunk, RejectedJobRequest, ShutdownReply, TransferReceipt,
        bulk_lane_server::{BulkLane, BulkLaneServer},
        control_lane_server::{ControlLane, ControlLaneServer},
        job_ack, job_event,
    };
    use prisena_format_plugin_contract::{PlatformIdentity, lifecycle_test_operation_catalog_v1};

    /// A fake Worker's events in answer to one Job channel request.
    type JobScript = Arc<dyn Fn(&JobRequest) -> Vec<JobEvent> + Send + Sync>;

    /// A fake Worker's answer to one result fetch: its stream, or a refusal.
    type FetchScript = Arc<
        dyn Fn(&FetchResultRequest) -> Result<Vec<Result<TransferChunk, Status>>, Status>
            + Send
            + Sync,
    >;

    /// A fake Worker: a scripted Job channel and result fetch and an
    /// injected projection failure, served by the real tonic server over an
    /// inherited Unix stream, which decodes requests and handles HTTP/2
    /// deadlines.
    #[derive(Clone, Default)]
    struct FakeWorker {
        projection_failure: Arc<Mutex<Option<Status>>>,
        projection_failure_in_stream: Arc<AtomicBool>,
        job_script: Arc<Mutex<Option<JobScript>>>,
        fetch_script: Arc<Mutex<Option<FetchScript>>>,
        fetched: Arc<Mutex<Vec<FetchResultRequest>>>,
    }

    /// The transport chunks a Worker sends for `bytes`, each stating
    /// `encoded_total` as the object's length.
    fn transfer_chunks(
        bytes: &[u8],
        transfer_id: &str,
        encoded_total: u64,
    ) -> Vec<Result<TransferChunk, Status>> {
        let digest = Sha256::digest(bytes).to_vec();
        let chunk = |ordinal: usize, offset: usize, payload: &[u8]| {
            Ok(TransferChunk {
                context: Some(CallContext::default()),
                transfer_id: Some(transfer_id.into()),
                ordinal: ordinal as u32,
                offset: offset as u64,
                encoded_total,
                payload: payload.to_vec(),
                final_chunk: offset + payload.len() == bytes.len(),
                object_sha256: digest.clone(),
            })
        };
        if bytes.is_empty() {
            return vec![chunk(0, 0, &[])];
        }
        bytes
            .chunks(BULK_CHUNK_PAYLOAD_BYTES)
            .enumerate()
            .map(|(ordinal, payload)| chunk(ordinal, ordinal * BULK_CHUNK_PAYLOAD_BYTES, payload))
            .collect()
    }

    macro_rules! fake_control_lane {
        ($($method:ident($request:ty) -> $reply:ty),* $(,)?) => {
            #[tonic::async_trait]
            impl ControlLane for FakeWorker {
                type WatchLaneStream = tokio_stream::Empty<Result<LaneWatchEvent, Status>>;

                async fn watch_lane(
                    &self,
                    _: tonic::Request<WatchLaneRequest>,
                ) -> Result<tonic::Response<Self::WatchLaneStream>, Status> {
                    Err(Status::unimplemented("not used by the fake"))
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
                        .ok_or_else(|| Status::unimplemented("no Job channel script"))?;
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
                    Err(Status::unimplemented("not used by the fake"))
                })*
            }
        };
    }

    fake_control_lane! {
        describe_hdfs_open(prisena_format_plugin_contract::grpc_wire::DescribeHdfsOpenRequest) -> prisena_format_plugin_contract::grpc_wire::DescribeHdfsOpenReply,
        hello(LaneHelloRequest) -> LaneHelloReply,
        release_session(ReleaseSessionRequest) -> ControlAck,
        release_owner(ReleaseOwnerRequest) -> ControlAck,
        revoke_connection_revision(RevokeConnectionRevisionRequest) -> ControlAck,
        apply_admission_policy(ApplyAdmissionPolicyRequest) -> ApplyAdmissionPolicyReply,
        shutdown(ShutdownRequest) -> ShutdownReply,
    }

    #[tonic::async_trait]
    impl BulkLane for FakeWorker {
        type WatchLaneStream = tokio_stream::Empty<Result<LaneWatchEvent, Status>>;
        type FetchResultStream =
            Pin<Box<dyn tokio_stream::Stream<Item = Result<TransferChunk, Status>> + Send>>;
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
            request: tonic::Request<FetchResultRequest>,
        ) -> Result<tonic::Response<Self::FetchResultStream>, Status> {
            let request = request.into_inner();
            self.fetched.lock().unwrap().push(request.clone());
            let script = self
                .fetch_script
                .lock()
                .unwrap()
                .clone()
                .ok_or_else(|| Status::unimplemented("no result fetch script"))?;
            let chunks = script(&request)?;
            Ok(tonic::Response::new(Box::pin(tokio_stream::iter(chunks))))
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

    fn fake_worker_connection() -> (WorkerConnection, Arc<FakeWorker>) {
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
        let server = Arc::new(FakeWorker::default());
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
                native_host_base: host_native_base::NativeHostBaseTracker::default(),
                native_host_threads: host_native_base::NativeHostThreads::default(),
                runtime,
                control: Mutex::new(ControlLaneClient::new(channel.clone())),
                bulk: Mutex::new(BulkLaneClient::new(channel.clone())),
                native_bulk_channel: channel.clone(),
                native_control_channel: channel,
                native_generation: None,
                declarations: BTreeMap::new(),
                inspection_target_kinds: Vec::new(),
                live: AtomicBool::new(true),
                closing: AtomicBool::new(false),
                control_connector: counts,
                bulk_connector: Arc::new(ConnectorCounts::default()),
                call_context: CallContext::default(),
                description_contract: ContractIdentity::default(),
                description_catalog_sha256: String::new(),
                control_abort: Mutex::new(Some(host_abort)),
                bulk_abort: Mutex::new(None),
                monitor_stop: CancellationToken::new(),
                next_transfer: AtomicU64::new(1),
                next_native_pregrant: AtomicU64::new(1),
                policies: Mutex::new(HostPolicyState {
                    settings,
                    revision: 0,
                    acknowledged_settings: settings,
                    acknowledged_revision: 0,
                    maximum_accepted_cancel_drain_seconds: 0,
                }),
                descriptors: Mutex::new(None),
                prepared_rights: Arc::new(AtomicUsize::new(0)),
                diagnostics: std::sync::OnceLock::new(),
                job_channel: Mutex::new(None),
                job_changes: Arc::new(native_job_changes::Sender::new(0)),
            }),
        };
        (connection, server)
    }

    pub(super) fn reader_cleanup_test_connection() -> WorkerConnection {
        let (mut connection, server) = fake_worker_connection();
        let inner = Arc::get_mut(&mut connection.inner).unwrap();
        inner.call_context.worker_epoch = Some("native-cleanup-epoch".into());
        let open = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        })
        .operations
        .into_iter()
        .find(|operation| operation.operation_key == "lifecycle.open")
        .unwrap();
        inner.declarations.insert(open.operation_key.clone(), open);
        *server.job_script.lock().unwrap() = Some(Arc::new(|_| Vec::new()));
        connection
    }
    #[test]
    fn malformed_projection_failure_fences_its_real_connection_on_both_reply_paths() {
        for trailing in [false, true] {
            let (mut connection, server) = fake_worker_connection();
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
    fn job_snapshot_diagnostics_are_validated() {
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
        let snapshot = JobSnapshot {
            job: Some(JobReference {
                job_id: Some("job-1".into()),
            }),
            state: JobState::Failed as i32,
            failure: Some(failure.clone()),
            ..Default::default()
        };
        let context = CallContext::default();
        assert!(valid_job_snapshot(&snapshot, &context));
        for kind in 0..4 {
            let mut malformed = failure.clone();
            match kind {
                0 => malformed.diagnostic.as_mut().unwrap().stage = 99,
                1 => malformed.diagnostic.as_mut().unwrap().message = "bad\0text".into(),
                2 => malformed.diagnostic.as_mut().unwrap().message = "x".repeat(2049),
                _ => malformed.detail_omitted = true,
            }
            let mut reading = snapshot.clone();
            reading.failure = Some(malformed);
            assert!(
                !valid_job_snapshot(&reading, &context),
                "accepted malformed diagnostic {kind}"
            );
        }
    }

    /// A Query Run envelope's JSON, as a result reference carries it.
    fn query_run_json() -> Vec<u8> {
        use prisena_format_plugin_contract::{
            QueryEngineBindingV1, QueryEngineVersionV1, QueryExecutionLocusV1,
            QueryProfileIdentityV1, QueryResultCoverageV1, QueryTargetBindingV1,
            QueryWorkerBindingV1, Sha256Digest,
        };
        let profile = QueryProfileIdentityV1 {
            profile_id: "profile-1".into(),
            sha256: Sha256Digest("0".repeat(64)),
        };
        serde_json::to_vec(&QueryRunEnvelopeV1 {
            schema_version: QUERY_RUN_ENVELOPE_SCHEMA_V1.into(),
            run_id: "job-1".into(),
            function_id: "lifecycle.query".into(),
            worker: QueryWorkerBindingV1 {
                worker_group_id: "worker-1".into(),
                process_epoch: "epoch-1".into(),
                operation_key: "lifecycle.query".into(),
            },
            target: QueryTargetBindingV1 {
                target_kind: InspectionTargetKindV1::from_static("lifecycleFile"),
                private_binding_schema: profile.clone(),
                revision: "revision-1".into(),
            },
            engine: QueryEngineBindingV1 {
                engine_id: "datafusion".into(),
                version: QueryEngineVersionV1::Available {
                    version: "55.1.0".into(),
                },
                execution_locus: QueryExecutionLocusV1::WorkerProcess,
            },
            job_policy_revision: "policy-1".into(),
            job_policy: WorkerJobPolicyV1::default(),
            resources: prisena_format_plugin_contract::QueryResourceSnapshotV1::default(),
            admission_policy_revision: "policy-1".into(),
            settings: QuerySettingsSnapshotV1 {
                schema: profile,
                values: Vec::new(),
            },
            result_coverage: Some(QueryResultCoverageV1 {
                total_rows: 0,
                retained_rows: 0,
                total_batches: 0,
                retained_batch_summaries: 0,
                total_cells: 0,
                retained_cells: 0,
                total_plan_artifacts: 1,
                retained_plan_artifacts: 1,
                cell_character_limit: 1,
                result_payload_bytes: 2,
                result_payload_limit_bytes: 2,
                complete_execution: true,
            }),
            capture: prisena_format_plugin_contract::QueryCaptureOutcomeV1::NotCollected,
            evidence_segment: prisena_format_plugin_contract::QueryEvidenceSegmentV1 {
                bytes: 1,
                chunk_bytes: prisena_format_plugin_contract::QUERY_EVIDENCE_CHUNK_BYTES,
                chunks: 1,
                plan_phases: 1,
                operator_instances: 0,
                observations: 0,
                summaries: 0,
                plan_phases_not_kept: Vec::new(),
            },
            evidence: Vec::new(),
        })
        .unwrap()
    }

    /// A Generation result envelope's JSON, as a result reference carries it.
    fn generation_result_json() -> Vec<u8> {
        use prisena_format_plugin_contract::GenerationWorkerBindingV1;
        serde_json::to_vec(&GenerationResultEnvelopeV1 {
            schema_version: GENERATION_RESULT_ENVELOPE_SCHEMA_V1.into(),
            generation_id: "generation-1".into(),
            function_id: "lifecycle.generate".into(),
            worker: GenerationWorkerBindingV1 {
                worker_group_id: "worker-1".into(),
                process_epoch: "epoch-1".into(),
                operation_key: "lifecycle.generate".into(),
            },
            output_authority_id: "authority-1".into(),
            directory_name: "generated".into(),
            output_disposition:
                prisena_format_plugin_contract::GenerationOutputDispositionV1::Published,
            job_policy_revision: "policy-1".into(),
            job_policy: WorkerJobPolicyV1::default(),
            admission_policy_revision: "policy-1".into(),
            total_rows: 0,
            total_bytes: 0,
            outputs: Vec::new(),
        })
        .unwrap()
    }

    /// The Host holds a result envelope to the budget the Worker holds it
    /// to: one of exactly the budget is accepted, one byte more fails the
    /// connection as any malformed result does.
    #[test]
    fn result_envelopes_are_held_to_the_shared_budget() {
        use prisena_format_plugin_contract::grpc::MAX_RESULT_ENVELOPE_BYTES;
        assert_eq!(MAX_QUERY_RUN_ENVELOPE_BYTES, MAX_RESULT_ENVELOPE_BYTES);
        assert_eq!(
            MAX_GENERATION_RESULT_ENVELOPE_BYTES,
            MAX_RESULT_ENVELOPE_BYTES
        );
        let query = query_run_json();
        let generation = generation_result_json();
        let context = CallContext::default();
        let accepted = |query: Option<Vec<u8>>, generation: Option<Vec<u8>>| {
            valid_result_reference(
                &ResultReference {
                    context: Some(context.clone()),
                    job: Some(JobReference {
                        job_id: Some("job-1".into()),
                    }),
                    result_id: Some("result-job-1".into()),
                    encoded_bytes: 2,
                    object_sha256: vec![0; 32],
                    published_session: None,
                    call_policy: None,
                    query_run_envelope_json: query,
                    generation_result_envelope_json: generation,
                    evidence_segment: None,
                },
                "job-1",
                &context,
            )
        };
        // JSON whitespace pads a valid envelope to an exact length.
        let padded = |envelope: &[u8], bytes: usize| {
            let mut padded = envelope.to_vec();
            padded.resize(bytes, b' ');
            padded
        };
        let budget = MAX_RESULT_ENVELOPE_BYTES;
        assert!(accepted(Some(padded(&query, budget)), None));
        assert!(!accepted(Some(padded(&query, budget + 1)), None));
        assert!(accepted(None, Some(padded(&generation, budget))));
        assert!(!accepted(None, Some(padded(&generation, budget + 1))));
    }

    fn evidence_segment(encoded_bytes: u64, chunks: u32) -> EvidenceSegmentReference {
        EvidenceSegmentReference {
            encoded_bytes,
            chunks,
            segment_sha256: vec![7; 32],
        }
    }

    /// The evidence-only result of a Query that failed or was canceled.
    fn evidence_only_reference(segment: Option<EvidenceSegmentReference>) -> ResultReference {
        ResultReference {
            context: Some(CallContext::default()),
            job: Some(JobReference {
                job_id: Some("job-1".into()),
            }),
            result_id: Some("result-job-1".into()),
            encoded_bytes: 0,
            object_sha256: EMPTY_OBJECT_SHA256.to_vec(),
            published_session: None,
            call_policy: None,
            query_run_envelope_json: Some(query_run_json()),
            generation_result_envelope_json: None,
            evidence_segment: segment,
        }
    }

    /// A Query Run's envelope states the result the transport carries: its
    /// Results object and its segment, or — when the Worker's staged
    /// evidence admitted nothing of the segment — no segment at all, which
    /// the envelope then states as no byte and no chunk (acceptance
    /// finding 2). Any other pairing fails the connection.
    #[test]
    fn a_query_envelope_states_its_segment_or_its_absence() {
        let run = serde_json::from_slice::<QueryRunEnvelopeV1>(&query_run_json()).unwrap();
        let mut succeeded = evidence_only_reference(Some(evidence_segment(1, 1)));
        succeeded.encoded_bytes = 2;
        assert!(query_run_states_its_result(&run, &succeeded, 2));
        assert!(!query_run_states_its_result(&run, &succeeded, 3));
        let mut without_segment = succeeded.clone();
        without_segment.evidence_segment = None;
        assert!(!query_run_states_its_result(&run, &without_segment, 2));
        let mut other_segment = succeeded.clone();
        other_segment.evidence_segment = Some(evidence_segment(2, 1));
        assert!(!query_run_states_its_result(&run, &other_segment, 2));

        let mut absent = run.clone();
        absent.evidence_segment.bytes = 0;
        absent.evidence_segment.chunks = 0;
        assert!(query_run_states_its_result(&absent, &without_segment, 2));
        assert!(!query_run_states_its_result(&absent, &succeeded, 2));
        let mut chunked = absent.clone();
        chunked.evidence_segment.chunks = 1;
        assert!(!query_run_states_its_result(&chunked, &without_segment, 2));
    }

    /// An evidence segment reference states its exact geometry beside a
    /// Query Run's envelope, and a failed or canceled Job's only result is
    /// a Query's partial evidence: an empty Results object and the segment.
    #[test]
    fn evidence_references_and_interrupted_results_have_one_exact_shape() {
        use prisena_format_plugin_contract::grpc::{EVIDENCE_CHUNK_BYTES, MAX_EVIDENCE_CHUNKS};
        assert_eq!(
            EMPTY_OBJECT_SHA256.as_slice(),
            Sha256::digest(b"").as_slice()
        );
        let context = CallContext::default();
        let accepted =
            |reference: &ResultReference| valid_result_reference(reference, "job-1", &context);
        let segment = evidence_segment(EVIDENCE_CHUNK_BYTES + 1, 2);
        assert!(accepted(&evidence_only_reference(Some(segment.clone()))));
        assert!(accepted(&evidence_only_reference(Some(evidence_segment(
            MAX_EVIDENCE_CHUNKS as u64 * EVIDENCE_CHUNK_BYTES,
            MAX_EVIDENCE_CHUNKS
        )))));
        for refused in [
            evidence_segment(EVIDENCE_CHUNK_BYTES + 1, 1),
            evidence_segment(0, 0),
            evidence_segment(
                MAX_EVIDENCE_CHUNKS as u64 * EVIDENCE_CHUNK_BYTES + 1,
                MAX_EVIDENCE_CHUNKS + 1,
            ),
            EvidenceSegmentReference {
                segment_sha256: vec![7; 31],
                ..segment.clone()
            },
        ] {
            assert!(
                !accepted(&evidence_only_reference(Some(refused.clone()))),
                "accepted {refused:?}"
            );
        }
        // A segment belongs to a Query Run alone.
        let mut without_envelope = evidence_only_reference(Some(segment.clone()));
        without_envelope.query_run_envelope_json = None;
        let mut with_session = evidence_only_reference(Some(segment.clone()));
        with_session.published_session = Some(SessionReference {
            session_id: Some("session-1".into()),
        });
        let mut with_generation = evidence_only_reference(Some(segment.clone()));
        with_generation.generation_result_envelope_json = Some(generation_result_json());
        for refused in [without_envelope, with_session, with_generation] {
            assert!(!accepted(&refused));
        }

        let snapshot = |state: JobState, result: ResultReference| JobSnapshot {
            job: Some(JobReference {
                job_id: Some("job-1".into()),
            }),
            state: state as i32,
            result_disposition: ResultDisposition::Available as i32,
            result: Some(result),
            ..Default::default()
        };
        let mut succeeded = evidence_only_reference(Some(segment.clone()));
        succeeded.encoded_bytes = 2;
        succeeded.object_sha256 = vec![0; 32];
        assert!(valid_job_snapshot(
            &snapshot(JobState::Succeeded, succeeded.clone()),
            &context
        ));
        for state in [JobState::Failed, JobState::Canceled] {
            assert!(valid_job_snapshot(
                &snapshot(state, evidence_only_reference(Some(segment.clone()))),
                &context
            ));
            let mut digest = evidence_only_reference(Some(segment.clone()));
            digest.object_sha256 = vec![0; 32];
            for refused in [succeeded.clone(), evidence_only_reference(None), digest] {
                assert!(
                    !valid_job_snapshot(&snapshot(state, refused.clone()), &context),
                    "accepted a {state:?} Job's result {refused:?}"
                );
            }
        }
    }

    /// An evidence chunk is its own transfer of exactly its length: the
    /// connection asks for it by ordinal, a Worker refusal leaves the
    /// connection live, and a chunk of any other length fails it.
    #[test]
    fn an_evidence_chunk_is_its_own_exact_transfer() {
        use prisena_format_plugin_contract::grpc::EVIDENCE_CHUNK_BYTES;
        let (connection, server) = fake_worker_connection();
        let encoded = EVIDENCE_CHUNK_BYTES as usize + 10;
        let segment_bytes = (0..encoded)
            .map(|index| (index % 251) as u8)
            .collect::<Vec<_>>();
        let reference = evidence_only_reference(Some(evidence_segment(encoded as u64, 2)));
        // Past the segment, or for a reference of another geometry, nothing
        // is asked for.
        assert_eq!(
            connection.fetch_evidence_chunk(reference.clone(), 2),
            Err(WorkerConnectionError::InvalidRequest)
        );
        let mut malformed = reference.clone();
        malformed.evidence_segment.as_mut().unwrap().chunks = 1;
        assert_eq!(
            connection.fetch_evidence_chunk(malformed, 0),
            Err(WorkerConnectionError::InvalidRequest)
        );
        assert!(server.fetched.lock().unwrap().is_empty());

        let served = segment_bytes.clone();
        *server.fetch_script.lock().unwrap() = Some(Arc::new(move |request| {
            let ordinal = request
                .evidence_chunk
                .ok_or_else(|| Status::invalid_argument("not a chunk"))?
                as usize;
            let start = ordinal * EVIDENCE_CHUNK_BYTES as usize;
            let end = (start + EVIDENCE_CHUNK_BYTES as usize).min(served.len());
            Ok(transfer_chunks(
                &served[start..end],
                request.transfer_id.as_deref().unwrap(),
                (end - start) as u64,
            ))
        }));
        assert_eq!(
            connection
                .fetch_evidence_chunk(reference.clone(), 0)
                .unwrap(),
            segment_bytes[..EVIDENCE_CHUNK_BYTES as usize]
        );
        assert_eq!(
            connection
                .fetch_evidence_chunk(reference.clone(), 1)
                .unwrap(),
            segment_bytes[EVIDENCE_CHUNK_BYTES as usize..]
        );
        {
            let fetched = server.fetched.lock().unwrap();
            assert_eq!(
                fetched
                    .iter()
                    .map(|request| request.evidence_chunk)
                    .collect::<Vec<_>>(),
                [Some(0), Some(1)]
            );
            for request in fetched.iter() {
                assert!(
                    request
                        .transfer_id
                        .as_deref()
                        .is_some_and(|id| id.starts_with("evidence-"))
                );
                assert_eq!(
                    request
                        .result
                        .as_ref()
                        .and_then(|result| result.evidence_segment.as_ref()),
                    reference.evidence_segment.as_ref()
                );
            }
        }

        *server.fetch_script.lock().unwrap() = Some(Arc::new(|_| {
            Err(Status::failed_precondition(
                "evidence chunk was already fetched",
            ))
        }));
        assert_eq!(
            connection.fetch_evidence_chunk(reference.clone(), 0),
            Err(WorkerConnectionError::FailedPrecondition)
        );
        assert!(connection.is_live());

        *server.fetch_script.lock().unwrap() = Some(Arc::new(|request| {
            Ok(transfer_chunks(
                &[1; 11],
                request.transfer_id.as_deref().unwrap(),
                11,
            ))
        }));
        assert_eq!(
            connection.fetch_evidence_chunk(reference, 1),
            Err(WorkerConnectionError::ProtocolFailure)
        );
        assert!(!connection.is_live());
    }

    /// A submit too large for its control message is refused while it is
    /// prepared, before anything is staged: the request fails alone and the
    /// connection stays live.
    #[test]
    fn a_submit_past_its_control_message_is_refused_before_staging() {
        let (mut connection, _server) = fake_worker_connection();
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
        let request = |private_request: Vec<u8>, path_bytes: usize| {
            HostJobRequest {
            operation_key: "lifecycle.open".into(),
            owner: OwnerReference {
                kind: OwnerKind::Open as i32,
                window_id: Some("window-1".into()),
                owner_id: Some("open-1".into()),
            },
            session_id: None,
            private_request,
            source_reference: None,
            connection_revision: None,
            source_authority: Some(SourceAuthority {
                source_reference: Some("source-1".into()),
                scope: Some(
                    prisena_format_plugin_contract::grpc_wire::source_authority::Scope::Local(
                        prisena_format_plugin_contract::grpc_wire::LocalSourceAuthority {
                            form: prisena_format_plugin_contract::grpc_wire::LocalSourceForm::StandaloneFile
                                as i32,
                            canonical_path: vec![b'p'; path_bytes],
                            canonical_metadata_path: Vec::new(),
                            descriptor_ticket: None,
                            sandbox_extension: None,
                        },
                    ),
                ),
            }),
            output_authority: None,
        }
        };
        // The widest inline request leaves room for any valid source path.
        connection
            .prepare_job(request(
                vec![b' '; MAX_INLINE_PRIVATE_REQUEST_BYTES],
                prisena_format_plugin_contract::MAX_SOURCE_PATH_BYTES,
            ))
            .unwrap();
        // Past the message, inline or staged: refused before the staging
        // transfer, which this fake Worker would fail otherwise.
        for private_request in [
            vec![b' '; MAX_INLINE_PRIVATE_REQUEST_BYTES],
            vec![b' '; MAX_INLINE_PRIVATE_REQUEST_BYTES + 1],
        ] {
            assert_eq!(
                connection
                    .prepare_job(request(private_request, CONTROL_ENCODED_MESSAGE_BYTES))
                    .err(),
                Some(WorkerConnectionError::RequestTooLarge)
            );
        }
        assert!(connection.is_live());
    }

    /// A connection to a fake Worker that answers each Job channel request
    /// with `script`, and an Open prepared on it.
    fn scripted_channel_connection(script: JobScript) -> (WorkerConnection, PreparedHostJob) {
        let (mut connection, server) = fake_worker_connection();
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

    fn prepared_local_right(connection: &WorkerConnection) -> PreparedHostJob {
        connection.prepare_job(HostJobRequest {
            operation_key: "lifecycle.open".into(),
            owner: OwnerReference {
                kind: OwnerKind::Open as i32,
                window_id: Some("window-1".into()),
                owner_id: Some("prepared-only".into()),
            },
            session_id: None,
            private_request: b"{}".to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(SourceAuthority {
                source_reference: Some("source-prepared".into()),
                scope: Some(prisena_format_plugin_contract::grpc_wire::source_authority::Scope::Local(
                    prisena_format_plugin_contract::grpc_wire::LocalSourceAuthority {
                        form: prisena_format_plugin_contract::grpc_wire::LocalSourceForm::StandaloneFile as i32,
                        canonical_path: b"/prepared-only".to_vec(),
                        canonical_metadata_path: Vec::new(),
                        descriptor_ticket: None,
                        sandbox_extension: None,
                    },
                )),
            }),
            output_authority: None,
        }).unwrap()
    }

    #[cfg(target_os = "macos")]
    pub(super) fn lease_policy() -> prisena_format_plugin_contract::LocalFileReadLeasePolicyV1 {
        prisena_format_plugin_contract::LocalFileReadLeasePolicyV1 {
            mode: prisena_format_plugin_contract::LocalFileReadLeaseModeV1::SharedOfdWholeFile,
            maximum_source_bytes: 1024,
            absent_suffixes: vec![".wal".into()],
        }
    }

    #[cfg(target_os = "macos")]
    fn lease_connection() -> WorkerConnection {
        let (mut connection, server) = fake_worker_connection();
        let mut open = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        })
        .operations
        .into_iter()
        .find(|operation| operation.operation_key == "lifecycle.open")
        .unwrap();
        open.required_authority =
            vec![prisena_format_plugin_contract::OperationAuthorityKindV1::LocalFileRead];
        open.local_file_read_lease = Some(lease_policy());
        Arc::get_mut(&mut connection.inner)
            .unwrap()
            .declarations
            .insert(open.operation_key.clone(), open);
        *server.job_script.lock().unwrap() = Some(Arc::new(|_| Vec::new()));
        connection
    }

    #[cfg(target_os = "macos")]
    fn prepared_lease_source(
        connection: &WorkerConnection,
        path: &std::path::Path,
    ) -> PreparedHostJob {
        use std::os::unix::ffi::OsStrExt;
        let mut prepared = prepared_local_right(connection);
        let Some(prisena_format_plugin_contract::grpc_wire::source_authority::Scope::Local(local)) =
            prepared
                .request
                .source_authority
                .as_mut()
                .unwrap()
                .scope
                .as_mut()
        else {
            panic!("local fixture")
        };
        local.canonical_path = path.as_os_str().as_bytes().to_vec();
        prepared
    }

    #[cfg(target_os = "macos")]
    pub(super) fn source_lease(
        path: &std::path::Path,
        policy: &prisena_format_plugin_contract::LocalFileReadLeasePolicyV1,
    ) -> FileReadLease {
        FileReadLease::open(
            path,
            &crate::FileReadLeasePolicy::new(
                policy.mode,
                policy.maximum_source_bytes,
                &policy.absent_suffixes,
            )
            .unwrap(),
            Instant::now() + Duration::from_secs(30),
        )
        .unwrap()
    }

    #[cfg(target_os = "macos")]
    pub(super) fn writer_available(path: &std::path::Path) -> bool {
        use std::os::fd::AsRawFd;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        let mut region: libc::flock = unsafe { std::mem::zeroed() };
        region.l_type = libc::F_WRLCK as _;
        region.l_whence = libc::SEEK_SET as _;
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &region) } == 0 {
            true
        } else {
            assert!(matches!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::EAGAIN | libc::EACCES)
            ));
            false
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_declared_lease_accepts_only_its_exact_policy_path_and_real_owner() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        let path = root.join("selected.db");
        let other = root.join("other.db");
        std::fs::write(&path, b"source").unwrap();
        std::fs::write(&other, b"other").unwrap();
        let connection = lease_connection();
        assert_eq!(
            prepared_lease_source(&connection, &path)
                .with_source_descriptor(File::open(&path).unwrap())
                .err(),
            Some(WorkerConnectionError::InvalidRequest)
        );
        let mut weaker = lease_policy();
        weaker.absent_suffixes.clear();
        assert_eq!(
            prepared_lease_source(&connection, &path)
                .with_source_lease(source_lease(&path, &weaker))
                .err(),
            Some(WorkerConnectionError::InvalidRequest)
        );
        assert_eq!(
            prepared_lease_source(&connection, &path)
                .with_source_lease(source_lease(&other, &lease_policy()))
                .err(),
            Some(WorkerConnectionError::InvalidRequest)
        );
        let prepared = prepared_lease_source(&connection, &path)
            .with_source_lease(source_lease(&path, &lease_policy()))
            .unwrap();
        assert!(!writer_available(&path));
        assert_eq!(connection.inner.prepared_rights.load(Ordering::Acquire), 1);
        drop(prepared);
        assert!(writer_available(&path));
        assert_eq!(connection.inner.prepared_rights.load(Ordering::Acquire), 0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_held_lease_is_revalidated_after_would_block_before_a_later_send() {
        use std::cell::Cell;
        for reason in ["sibling", "source"] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path().canonicalize().unwrap();
            let path = root.join("selected.db");
            std::fs::write(&path, b"source").unwrap();
            let connection = lease_connection();
            let prepared = prepared_lease_source(&connection, &path)
                .with_source_lease(source_lease(&path, &lease_policy()))
                .unwrap();
            let ready = prepared
                .descriptors
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .source
                .unwrap()
                .ready(Some(&lease_policy()), prepared.source_admission_deadline)
                .unwrap();
            let PreparedFile::Leased(lease) = &ready.resource else {
                panic!("lease must retain its parent/proof through retries")
            };
            let (host, receiver) = StdUnixDatagram::pair().unwrap();
            receiver.set_nonblocking(true).unwrap();
            let attempts = Cell::new(0);
            let result = crate::descriptor_lane::send_observing(
                &host,
                "0123456789abcdef0123456789abcdef",
                lease.delivery_descriptor(),
                || lease.verify_before_delivery(prepared.source_admission_deadline),
                |_, _, _| {
                    attempts.set(attempts.get() + 1);
                    assert!(!writer_available(&path));
                    Err(io::Error::from_raw_os_error(libc::EAGAIN))
                },
                || match reason {
                    "sibling" => std::fs::write(root.join("selected.db.wal"), b"wal").unwrap(),
                    _ => std::fs::write(&path, b"changed source").unwrap(),
                },
            );
            let expected = if reason == "sibling" {
                FileReadLeaseErrorKind::RequiredSiblingPresent
            } else {
                FileReadLeaseErrorKind::SourceChanged
            };
            assert!(
                matches!(result, Err(crate::descriptor_lane::CheckedSendError::Check(error)) if error.kind == expected)
            );
            assert_eq!(attempts.get(), 1);
            assert_eq!(
                receiver.recv(&mut [0; 64]).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
            assert!(!writer_available(&path));
            drop(ready);
            assert!(writer_available(&path));
            assert_eq!(connection.inner.prepared_rights.load(Ordering::Acquire), 0);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn late_delivery_refusal_keeps_the_lane_and_original_deadline_for_fresh_admission() {
        for reason in ["sibling", "source", "deadline"] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path().canonicalize().unwrap();
            let path = root.join("selected.db");
            std::fs::write(&path, b"source").unwrap();
            let connection = lease_connection();
            let (host, receiver) = StdUnixDatagram::pair().unwrap();
            receiver.set_nonblocking(true).unwrap();
            connection.attach_descriptor_lane(host);
            let original_deadline = Instant::now()
                + if reason == "deadline" {
                    Duration::from_millis(250)
                } else {
                    Duration::from_secs(30)
                };
            let policy = crate::FileReadLeasePolicy::from_declaration(&lease_policy()).unwrap();
            let lease = FileReadLease::open(&path, &policy, original_deadline).unwrap();
            let prepared = prepared_lease_source(&connection, &path)
                .with_source_lease(lease)
                .unwrap();
            let ready = prepared
                .descriptors
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .source
                .unwrap()
                .ready(Some(&lease_policy()), prepared.source_admission_deadline)
                .unwrap();
            let expected = match reason {
                "sibling" => {
                    std::fs::write(root.join("selected.db.wal"), b"wal").unwrap();
                    FileReadLeaseErrorKind::RequiredSiblingPresent
                }
                "source" => {
                    std::fs::write(&path, b"changed source").unwrap();
                    FileReadLeaseErrorKind::SourceChanged
                }
                _ => {
                    std::thread::sleep(original_deadline.saturating_duration_since(Instant::now()));
                    FileReadLeaseErrorKind::DeadlineExceeded
                }
            };
            assert!(!writer_available(&path));
            assert_eq!(
                connection.deliver_prepared_descriptor(
                    "0123456789abcdef0123456789abcdef",
                    &ready,
                    prepared.source_admission_deadline
                ),
                Err(WorkerConnectionError::FileReadLease(expected))
            );
            assert_eq!(
                receiver.recv(&mut [0; 64]).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
            assert!(connection.is_live());
            drop(ready);
            assert!(writer_available(&path));
            if reason == "sibling" {
                std::fs::remove_file(root.join("selected.db.wal")).unwrap();
            }
            let fresh = prepared_lease_source(&connection, &path)
                .with_source_lease(source_lease(&path, &lease_policy()))
                .unwrap();
            let ready = fresh
                .descriptors
                .lock()
                .unwrap()
                .take()
                .unwrap()
                .source
                .unwrap()
                .ready(Some(&lease_policy()), fresh.source_admission_deadline)
                .unwrap();
            connection
                .deliver_prepared_descriptor(
                    "fedcba9876543210fedcba9876543210",
                    &ready,
                    fresh.source_admission_deadline,
                )
                .unwrap();
            drop(ready);
            assert!(!writer_available(&path)); // the queued right owns the OFD
            let mut payload = [0_u8; 64];
            let mut space =
                [std::mem::MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(2))];
            let mut control = rustix::net::RecvAncillaryBuffer::new(&mut space);
            let received = rustix::net::recvmsg(
                &receiver,
                &mut [std::io::IoSliceMut::new(&mut payload)],
                &mut control,
                rustix::net::RecvFlags::DONTWAIT,
            )
            .unwrap();
            assert_eq!(received.bytes, 32);
            let rights = control
                .drain()
                .flat_map(|message| match message {
                    rustix::net::RecvAncillaryMessage::ScmRights(rights) => {
                        rights.collect::<Vec<_>>()
                    }
                    _ => Vec::new(),
                })
                .collect::<Vec<_>>();
            assert_eq!(rights.len(), 1);
            assert!(!writer_available(&path));
            drop(rights);
            assert!(writer_available(&path));
            assert!(connection.is_live());
            assert_eq!(connection.inner.prepared_rights.load(Ordering::Acquire), 0);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn final_lease_refusal_precedes_every_right_and_keeps_the_epoch_healthy() {
        for reason in ["sibling", "deadline", "source"] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path().canonicalize().unwrap();
            let path = root.join("selected.db");
            std::fs::write(&path, b"source").unwrap();
            let connection = lease_connection();
            let (host, receiver) = StdUnixDatagram::pair().unwrap();
            receiver.set_nonblocking(true).unwrap();
            connection.attach_descriptor_lane(host);
            let mut prepared = prepared_lease_source(&connection, &path)
                .with_source_lease(source_lease(&path, &lease_policy()))
                .unwrap();
            let expected = match reason {
                "sibling" => {
                    std::fs::write(root.join("selected.db.wal"), b"wal").unwrap();
                    FileReadLeaseErrorKind::RequiredSiblingPresent
                }
                "deadline" => {
                    prepared.source_admission_deadline = Instant::now();
                    FileReadLeaseErrorKind::DeadlineExceeded
                }
                _ => {
                    std::fs::write(&path, b"changed source").unwrap();
                    FileReadLeaseErrorKind::SourceChanged
                }
            };
            assert_eq!(
                connection.submit_on_channel(&prepared).err(),
                Some(WorkerConnectionError::FileReadLease(expected)),
                "{reason}"
            );
            assert_eq!(
                receiver.recv(&mut [0; 64]).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
            assert!(connection.is_live());
            assert!(writer_available(&path));
            assert_eq!(connection.inner.prepared_rights.load(Ordering::Acquire), 0);
            assert_eq!(
                connection.submit_on_channel(&prepared).err(),
                Some(WorkerConnectionError::Conflict)
            );
        }
    }

    #[test]
    fn prepared_right_is_not_delivered_and_drop_closes_its_only_local_owner() {
        let (connection, _) = scripted_channel_connection(Arc::new(|_| Vec::new()));
        let (host, worker) = StdUnixDatagram::pair().unwrap();
        worker.set_nonblocking(true).unwrap();
        connection.attach_descriptor_lane(host);
        // A socket is an observable FD-lifetime sentinel, not a source granted
        // to an adapter. EOF proves no hidden local or queued remote owner.
        let (held, mut peer) = StdUnixStream::pair().unwrap();
        peer.set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let prepared = prepared_local_right(&connection)
            .with_source_descriptor(File::from(std::os::fd::OwnedFd::from(held)))
            .unwrap();
        let mut byte = [0_u8];
        assert!(matches!(
            std::io::Read::read(&mut peer, &mut byte)
                .unwrap_err()
                .kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
        ));
        assert_eq!(
            worker.recv(&mut [0; 64]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(prepared);
        assert_eq!(std::io::Read::read(&mut peer, &mut byte).unwrap(), 0);
        assert_eq!(
            worker.recv(&mut [0; 64]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(connection.is_live());
    }

    #[test]
    fn a_missing_prepared_right_refuses_before_send_and_cannot_be_resubmitted() {
        let (connection, _) = scripted_channel_connection(Arc::new(|_| Vec::new()));
        let (host, worker) = StdUnixDatagram::pair().unwrap();
        worker.set_nonblocking(true).unwrap();
        connection.attach_descriptor_lane(host);
        let prepared = prepared_local_right(&connection);
        assert_eq!(
            connection.submit_on_channel(&prepared).err(),
            Some(WorkerConnectionError::InvalidRequest)
        );
        assert_eq!(
            connection.submit_on_channel(&prepared).err(),
            Some(WorkerConnectionError::Conflict)
        );
        assert_eq!(
            worker.recv(&mut [0; 64]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(connection.is_live());
    }

    #[test]
    fn a_prepared_right_cannot_be_sent_on_another_connection_or_epoch() {
        let (owner, _) = scripted_channel_connection(Arc::new(|_| Vec::new()));
        let (foreign, _) = scripted_channel_connection(Arc::new(|_| Vec::new()));
        let (owner_lane, owner_receiver) = StdUnixDatagram::pair().unwrap();
        let (foreign_lane, foreign_receiver) = StdUnixDatagram::pair().unwrap();
        owner_receiver.set_nonblocking(true).unwrap();
        foreign_receiver.set_nonblocking(true).unwrap();
        owner.attach_descriptor_lane(owner_lane);
        foreign.attach_descriptor_lane(foreign_lane);
        let (held, mut peer) = StdUnixStream::pair().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let prepared = prepared_local_right(&owner)
            .with_source_descriptor(File::from(std::os::fd::OwnedFd::from(held)))
            .unwrap();
        assert_eq!(
            foreign.submit_on_channel(&prepared).err(),
            Some(WorkerConnectionError::PermissionDenied)
        );
        assert!(
            prepared
                .descriptors
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .source
                .is_some()
        );
        for receiver in [&owner_receiver, &foreign_receiver] {
            assert_eq!(
                receiver.recv(&mut [0; 64]).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
        }
        assert!(owner.is_live() && foreign.is_live());
        drop(prepared);
        assert_eq!(std::io::Read::read(&mut peer, &mut [0_u8]).unwrap(), 0);
    }

    #[test]
    fn a_failed_ready_closes_the_right_before_refunding_capacity() {
        let budget = Arc::new(AtomicUsize::new(0));
        let (held, mut peer) = StdUnixStream::pair().unwrap();
        peer.set_nonblocking(true).unwrap();
        let mut prepared = PreparedDescriptor::reserve(
            PreparedFile::Plain(File::from(std::os::fd::OwnedFd::from(held))),
            &budget,
        )
        .unwrap();
        let closed_at_refund = Arc::new(AtomicBool::new(false));
        let observed = Arc::clone(&closed_at_refund);
        let returned = Arc::clone(&budget);
        prepared._reservation.on_refund = Some(Box::new(move || {
            assert_eq!(returned.load(Ordering::Acquire), 0);
            observed.store(
                matches!(std::io::Read::read(&mut peer, &mut [0]), Ok(0)),
                Ordering::Release,
            );
        }));
        let policy = prisena_format_plugin_contract::LocalFileReadLeasePolicyV1 {
            mode: prisena_format_plugin_contract::LocalFileReadLeaseModeV1::SharedOfdWholeFile,
            maximum_source_bytes: 1024,
            absent_suffixes: Vec::new(),
        };
        assert_eq!(
            prepared
                .ready(Some(&policy), Instant::now() + Duration::from_secs(1))
                .err(),
            Some(WorkerConnectionError::InvalidRequest)
        );
        assert!(
            closed_at_refund.load(Ordering::Acquire),
            "capacity was visible before the physical right closed"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_expired_ready_releases_its_real_ofd_lease_before_refunding_capacity() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().canonicalize().unwrap().join("source.db");
        std::fs::write(&path, b"original").unwrap();
        let writer = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        let declaration = prisena_format_plugin_contract::LocalFileReadLeasePolicyV1 {
            mode: prisena_format_plugin_contract::LocalFileReadLeaseModeV1::SharedOfdWholeFile,
            maximum_source_bytes: 1024,
            absent_suffixes: Vec::new(),
        };
        let policy = crate::FileReadLeasePolicy::from_declaration(&declaration).unwrap();
        let lease =
            FileReadLease::open(&path, &policy, Instant::now() + Duration::from_secs(30)).unwrap();
        let budget = Arc::new(AtomicUsize::new(0));
        let mut prepared =
            PreparedDescriptor::reserve(PreparedFile::Leased(Box::new(lease)), &budget).unwrap();
        let released_at_refund = Arc::new(AtomicBool::new(false));
        let observed = Arc::clone(&released_at_refund);
        let returned = Arc::clone(&budget);
        prepared._reservation.on_refund = Some(Box::new(move || {
            assert_eq!(returned.load(Ordering::Acquire), 0);
            let mut lock: libc::flock = unsafe { std::mem::zeroed() };
            lock.l_type = libc::F_WRLCK;
            lock.l_whence = libc::SEEK_SET as i16;
            // Darwin's F_OFD_SETLK, matching the admitted primitive.
            let result = unsafe { libc::fcntl(writer.as_raw_fd(), 90, &mut lock) };
            observed.store(result == 0, Ordering::Release);
        }));
        assert!(matches!(
            prepared.ready(Some(&declaration), Instant::now()).err(),
            Some(WorkerConnectionError::FileReadLease(_))
        ));
        assert!(
            released_at_refund.load(Ordering::Acquire),
            "capacity was visible while the original OFD still excluded a writer"
        );
    }

    #[test]
    fn prepared_right_capacity_is_shared_and_returns_after_physical_close() {
        let (connection, _) = scripted_channel_connection(Arc::new(|_| Vec::new()));
        let (held, mut peer) = StdUnixStream::pair().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let file = File::from(std::os::fd::OwnedFd::from(held));
        let limit = prisena_format_plugin_contract::grpc::MAX_PENDING_DESCRIPTORS;
        let mut prepared = (0..limit)
            .map(|_| {
                prepared_local_right(&connection)
                    .with_source_descriptor(file.try_clone().unwrap())
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            connection.inner.prepared_rights.load(Ordering::Acquire),
            limit
        );
        assert_eq!(
            prepared_local_right(&connection)
                .with_source_descriptor(file.try_clone().unwrap())
                .err(),
            Some(WorkerConnectionError::CapacityExceeded)
        );
        drop(prepared.pop());
        assert_eq!(
            connection.inner.prepared_rights.load(Ordering::Acquire),
            limit - 1
        );
        prepared.push(
            prepared_local_right(&connection)
                .with_source_descriptor(file.try_clone().unwrap())
                .unwrap(),
        );
        drop(prepared);
        drop(file);
        assert_eq!(std::io::Read::read(&mut peer, &mut [0_u8]).unwrap(), 0);
        assert_eq!(connection.inner.prepared_rights.load(Ordering::Acquire), 0);
        assert!(connection.is_live());
    }

    /// A connection whose Open does or does not declare captured copies
    /// (ADR-0242), its fake Worker answering every submit with `script`.
    fn captured_copy_connection(declares: bool, script: JobScript) -> WorkerConnection {
        let (mut connection, server) = fake_worker_connection();
        let mut open = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        })
        .operations
        .into_iter()
        .find(|operation| operation.operation_key == "lifecycle.open")
        .unwrap();
        if declares {
            open.required_authority
                .push(prisena_format_plugin_contract::OperationAuthorityKindV1::CapturedCopyRead);
        }
        Arc::get_mut(&mut connection.inner)
            .unwrap()
            .declarations
            .insert(open.operation_key.clone(), open);
        *server.job_script.lock().unwrap() = Some(script);
        connection
    }

    fn captured_copy_request(size: u64) -> HostJobRequest {
        use prisena_format_plugin_contract::captured_copy::{
            CapturedCopyCheck, CapturedCopyLengthBasis, CapturedCopyModifiedTime,
            CapturedCopyProtocol, CapturedCopyProvenance, CapturedCopyTimePrecision,
        };
        let provenance = CapturedCopyProvenance {
            protocol: CapturedCopyProtocol::Sftp,
            endpoint_display: "sftp://files.example.test:22".into(),
            path_display: "sftp://files.example.test:22/data/orders.parquet".into(),
            size,
            content_sha256: [0x11; 32],
            server_modified: CapturedCopyModifiedTime {
                unix_seconds: 1_793_000_000,
                nanoseconds: 0,
                precision: CapturedCopyTimePrecision::Seconds,
            },
            capture_started_unix_millis: 1_793_000_100_000,
            capture_completed_unix_millis: 1_793_000_100_250,
            checks: vec![
                CapturedCopyCheck::SizeAndModifiedTimeUnchanged,
                CapturedCopyCheck::OpenHandleAgreed,
                CapturedCopyCheck::EndOfFileAtSize,
            ],
            length_basis: CapturedCopyLengthBasis::Exact,
        };
        HostJobRequest {
            operation_key: "lifecycle.open".into(),
            owner: OwnerReference {
                kind: OwnerKind::Open as i32,
                window_id: Some("window-1".into()),
                owner_id: Some("open-copy".into()),
            },
            session_id: None,
            private_request: b"{}".to_vec(),
            source_reference: None,
            connection_revision: None,
            source_authority: Some(SourceAuthority {
                source_reference: Some("source-copy".into()),
                scope: Some(
                    prisena_format_plugin_contract::grpc_wire::source_authority::Scope::CapturedCopy(
                        Box::new(provenance.to_wire().unwrap()),
                    ),
                ),
            }),
            output_authority: None,
        }
    }

    fn copy_scope(
        request: &mut SubmitJobRequest,
    ) -> &mut prisena_format_plugin_contract::grpc_wire::CapturedCopySourceAuthority {
        match request
            .source_authority
            .as_mut()
            .and_then(|source| source.scope.as_mut())
        {
            Some(
                prisena_format_plugin_contract::grpc_wire::source_authority::Scope::CapturedCopy(
                    copy,
                ),
            ) => copy,
            _ => panic!("captured copy fixture"),
        }
    }

    /// A read-only twin of a copy whose name is already gone.
    fn unnamed_copy(bytes: &[u8]) -> File {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("copy");
        std::fs::write(&path, bytes).unwrap();
        let copy = File::open(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        copy
    }

    /// B-R25: a captured copy reaches only an Open that declares it, with
    /// provenance its Worker accepts and a ticket only the Host mints.
    #[test]
    fn a_captured_copy_is_prepared_only_for_a_declaring_open() {
        let undeclared = captured_copy_connection(false, Arc::new(|_| Vec::new()));
        assert_eq!(
            undeclared.prepare_job(captured_copy_request(4)).err(),
            Some(WorkerConnectionError::PermissionDenied)
        );
        let connection = captured_copy_connection(true, Arc::new(|_| Vec::new()));
        let mut prepared = connection.prepare_job(captured_copy_request(4)).unwrap();
        let ticket = copy_scope(&mut prepared.request)
            .descriptor_ticket
            .clone()
            .unwrap();
        assert!(prisena_format_plugin_contract::grpc::valid_descriptor_ticket(&ticket));
        let mut preset = captured_copy_request(4);
        if let Some(
            prisena_format_plugin_contract::grpc_wire::source_authority::Scope::CapturedCopy(copy),
        ) = preset
            .source_authority
            .as_mut()
            .and_then(|source| source.scope.as_mut())
        {
            copy.descriptor_ticket = Some("a".repeat(32));
        }
        assert_eq!(
            connection.prepare_job(preset).err(),
            Some(WorkerConnectionError::InvalidRequest)
        );
        let mut misstated = captured_copy_request(4);
        if let Some(
            prisena_format_plugin_contract::grpc_wire::source_authority::Scope::CapturedCopy(copy),
        ) = misstated
            .source_authority
            .as_mut()
            .and_then(|source| source.scope.as_mut())
        {
            copy.endpoint_display = Some("sftp://user@files.example.test:22".into());
        }
        assert_eq!(
            connection.prepare_job(misstated).err(),
            Some(WorkerConnectionError::InvalidRequest)
        );
        assert!(connection.is_live() && undeclared.is_live());
    }

    #[test]
    fn a_captured_copy_attaches_only_its_unnamed_read_only_twin() {
        let connection = captured_copy_connection(true, Arc::new(|_| Vec::new()));
        let directory = tempfile::tempdir().unwrap();
        let named_path = directory.path().join("named");
        std::fs::write(&named_path, b"copy").unwrap();
        let named = File::open(&named_path).unwrap();
        let writable_path = directory.path().join("writable");
        std::fs::write(&writable_path, b"copy").unwrap();
        let writable = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&writable_path)
            .unwrap();
        std::fs::remove_file(&writable_path).unwrap();
        for (descriptor, size) in [
            (named, 4),
            (writable, 4),
            (unnamed_copy(b"copy"), 5),
            (File::open(directory.path()).unwrap(), 0),
        ] {
            let prepared = connection.prepare_job(captured_copy_request(size)).unwrap();
            assert_eq!(
                prepared.with_source_descriptor(descriptor).err(),
                Some(WorkerConnectionError::InvalidRequest)
            );
        }
        assert_eq!(connection.inner.prepared_rights.load(Ordering::Acquire), 0);
        let prepared = connection
            .prepare_job(captured_copy_request(4))
            .unwrap()
            .with_source_descriptor(unnamed_copy(b"copy"))
            .unwrap();
        assert_eq!(connection.inner.prepared_rights.load(Ordering::Acquire), 1);
        drop(prepared);
        assert_eq!(connection.inner.prepared_rights.load(Ordering::Acquire), 0);
    }

    /// The copy's read-only right travels as a Submit-owned right under the
    /// ticket its grant names (ADR-0216); the Host keeps no alias after it.
    #[test]
    fn a_submitted_captured_copy_delivers_its_read_only_right_under_its_ticket() {
        use std::os::fd::AsFd;
        use std::os::unix::fs::MetadataExt;
        let connection = captured_copy_connection(
            true,
            Arc::new(|request| {
                vec![
                    channel_answer(request.request, Some("job-copy")),
                    channel_snapshot("job-copy"),
                ]
            }),
        );
        let (host, receiver) = StdUnixDatagram::pair().unwrap();
        receiver.set_nonblocking(true).unwrap();
        connection.attach_descriptor_lane(host);
        let copy = unnamed_copy(b"copied");
        let identity = copy.metadata().unwrap();
        let mut prepared = connection
            .prepare_job(captured_copy_request(6))
            .unwrap()
            .with_source_descriptor(copy)
            .unwrap();
        let ticket = copy_scope(&mut prepared.request)
            .descriptor_ticket
            .clone()
            .unwrap();
        let job = connection.submit_on_channel(&prepared).unwrap();
        assert_eq!(connection.inner.prepared_rights.load(Ordering::Acquire), 0);
        let mut payload = [0_u8; 64];
        let mut space = [std::mem::MaybeUninit::<u8>::uninit(); rustix::cmsg_space!(ScmRights(2))];
        let mut control = rustix::net::RecvAncillaryBuffer::new(&mut space);
        let received = rustix::net::recvmsg(
            &receiver,
            &mut [std::io::IoSliceMut::new(&mut payload)],
            &mut control,
            rustix::net::RecvFlags::DONTWAIT,
        )
        .unwrap();
        assert_eq!(&payload[..received.bytes], ticket.as_bytes());
        let rights = control
            .drain()
            .flat_map(|message| match message {
                rustix::net::RecvAncillaryMessage::ScmRights(rights) => rights.collect::<Vec<_>>(),
                _ => Vec::new(),
            })
            .collect::<Vec<_>>();
        let [right] = rights.as_slice() else {
            panic!("one right per grant");
        };
        let delivered = File::from(right.as_fd().try_clone_to_owned().unwrap());
        let metadata = delivered.metadata().unwrap();
        assert_eq!(
            (metadata.dev(), metadata.ino()),
            (identity.dev(), identity.ino())
        );
        assert!(crate::captured_copy_descriptor_is_delivery_ready(
            &delivered, 6
        ));
        assert_eq!(
            receiver.recv(&mut [0; 64]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(job);
        assert!(connection.is_live());
    }

    #[test]
    fn a_failed_descriptor_delivery_fences_the_epoch_and_releases_the_host_right() {
        let (connection, _) = scripted_channel_connection(Arc::new(|_| Vec::new()));
        let (held, mut peer) = StdUnixStream::pair().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let prepared = prepared_local_right(&connection)
            .with_source_descriptor(File::from(std::os::fd::OwnedFd::from(held)))
            .unwrap();
        // No descriptor lane was installed: an attempted delivery must fail
        // closed rather than retain an unsubmitted right for a later attempt.
        assert_eq!(
            connection.submit_on_channel(&prepared).err(),
            Some(WorkerConnectionError::FailedPrecondition)
        );
        assert!(!connection.is_live());
        assert!(prepared.attempted.load(Ordering::Acquire));
        assert_eq!(std::io::Read::read(&mut peer, &mut [0_u8]).unwrap(), 0);
        assert_eq!(
            connection.submit_on_channel(&prepared).err(),
            Some(WorkerConnectionError::Conflict)
        );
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

    fn channel_snapshot(job_id: &str) -> JobEvent {
        JobEvent {
            event: Some(job_event::Event::Snapshot(Box::new(JobSnapshot {
                job: Some(JobReference {
                    job_id: Some(job_id.into()),
                }),
                state: JobState::Queued as i32,
                ..Default::default()
            }))),
        }
    }

    #[test]
    fn attempted_submit_burn_forbids_never_attempted_cleanup_even_after_local_refusal() {
        let (connection, _) = scripted_channel_connection(Arc::new(|_| Vec::new()));
        let prepared = prepared_local_right(&connection); // required descriptor is absent
        assert_eq!(
            connection.submit_on_channel(&prepared).err(),
            Some(WorkerConnectionError::InvalidRequest)
        );
        assert!(prepared.attempted.load(Ordering::Acquire));
        assert_eq!(
            prepared.retire_never_attempted().err(),
            Some(WorkerConnectionError::Conflict)
        );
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
                Arc::new(|_| vec![channel_snapshot("job-9")]),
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
    fn lane_counts_require_one_uninterrupted_enabled_epoch() {
        assert!(wire_counting_complete(3, 3, 3, 3));
        for tuple in [
            (0, 0, 3, 3),
            (3, 3, 2, 2),
            (3, 3, 5, 5),
            (3, 3, 3, 5),
            (3, 5, 5, 5),
        ] {
            assert!(!wire_counting_complete(tuple.0, tuple.1, tuple.2, tuple.3));
        }
    }

    #[tokio::test]
    async fn counted_io_records_completed_reads_and_writes() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let (stream, mut peer) = tokio::io::duplex(64);
        set_wire_counting(true);
        let counts = Arc::new(ConnectorCounts {
            opened_gate: wire_counting_gate(),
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
            expected_worker_pid: None,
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

pub use native_job_event::NativeJobEventFinalizerWork;
pub use native_job_view::native_job_view_finalizer_requested_layouts;

pub use job_channel::{
    native_raw_job_channel_container_construction_requested_layouts,
    native_raw_job_channel_container_requested_layouts,
};
pub use native_job_queue::{
    NativeRawJobChannelSourceFamily, classify_native_raw_job_channel_source_request,
    native_raw_job_queue_construction_requested_layouts, native_raw_job_queue_max_live_blocks,
    native_raw_job_queue_requested_layouts,
};
pub use native_job_reply::NativeJobEventAliasRoute;

pub use native_job_reader::native_raw_job_reader_working_requested_layouts;

mod native_encoded_chunk;
mod native_result_request;
mod native_transfer_chunk;
pub use retained_current::NativeRetainedCurrentInput;

mod native_result_policy;
pub use native_job_event::NativeSnapshotStamp;
pub use native_result_policy::{NativeOwnedCallPolicy, NativeSelectedCallPolicy};

mod source_thread;
pub use source_thread::native_raw_reader_thread_requested_layouts;

pub use native_job_event::NativeHostRuntimeSeedOwner;
pub use native_job_reader::native_raw_job_reader_parker_requested_layouts;

mod native_thread_tls;
pub use native_thread_tls::native_raw_reader_thread_tls_requested_layouts;

#[cfg(feature = "hdfs-reader-test-barriers")]
pub use source_thread::{
    NativeRawThreadFinancialObserver, set_native_raw_thread_financial_observer,
};

mod native_job_changes;
pub use native_job_changes::NativeJobChangesReceiver;

mod epoch_staging;
pub use epoch_staging::{
    NativeEpochStageFamily, NativeEpochStageOriginal, matches_native_epoch_stage_request,
    native_epoch_stage_ipc_bytes, native_epoch_stage_requested_layouts,
};

mod native_raw_open;
pub use native_raw_open::{
    matches_native_raw_job_open_callee_request, matches_native_raw_job_open_source_request,
    native_raw_job_metadata_ipc_bytes, native_raw_job_metadata_visit_layouts,
    native_raw_job_open_controller_requested_layouts, native_raw_job_open_fixed_pseudo_ipc_bytes,
    native_raw_job_open_parker_requested_layouts, native_raw_job_open_visit_callee_layouts,
    native_raw_job_open_working_requested_layouts,
};

mod native_submit_construction;
pub use native_submit_construction::NativeSubmitConstructionQuote;

pub use native_job_request::native_job_submit_encode_working_requested_layouts;
