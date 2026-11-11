//! Native-host supervision of the one first-party Format Worker binary.
//!
//! The Host locates `prisena-default-worker` beside its own executable, runs
//! `--describe` once at application start and publishes one lazy availability
//! entry per described plugin (ADR-0155). Each plugin runs in its own process,
//! started with `--plugin <id>` on first use; the startup Hello proves the
//! same contract build identity, protocol version, plugin and operation
//! catalog before the gRPC lanes carry Jobs. Every plugin fact the Host uses,
//! including its target and offline recognition, comes from that description;
//! the Host compiles no plugin or format table. This crate never scans a
//! plugin directory, searches `PATH`, accepts renderer-selected paths or hashes
//! the Worker binary. [`FormatCapabilitySupervisor`] owns the per-entry
//! availability model shared by every Window.

mod availability;
mod native_availability;
pub use native_availability::{
    NativePaidReadyWorker, NativeReadyWorkerLoan, NativeReadyWorkerPayer, NativeReadyWorkerQuote,
};
mod candidate_fs;
mod captured_copy;
#[cfg(target_os = "macos")]
pub use candidate_fs::root_handle;
mod description;
mod descriptor_lane;
mod diagnostic;
mod file_read_lease;
pub mod hdfs_reader_startup;
mod source_retirement;
pub use source_retirement::{ActualFormatWorkerEpochReaped, AuthenticatedSourceReleased};
mod operation;
mod recognition;
mod sandbox_extension;
mod scratch_directory;
mod shared_worker_layout;
mod spawn_fd_gate;
mod streaming_diagnostics;
pub use spawn_fd_gate::spawn_host_command;
mod supervision;
pub use prisena_worker_diagnostics::monotonic_ns as diagnostic_monotonic_ns;
pub use streaming_diagnostics::{
    NativeStartupStage, WorkerDiagnosticObservation, drain_worker_diagnostics,
    set_worker_diagnostic_capture,
};
mod validation;

pub use availability::{
    AvailabilityError, AvailabilityErrorCode, FormatCapabilitySupervisor, PluginOpener,
    ReadyWorker, ValidatedOperationSelection, WorkerAvailabilityRequest,
};
pub use captured_copy::captured_copy_descriptor_is_delivery_ready;
pub use description::{WorkerDescription, describe_worker_binary, worker_executable_beside};
pub use descriptor_lane::{open_selected_standalone_file, open_without_links};
pub use file_read_lease::{
    FileReadLease, FileReadLeaseError, FileReadLeaseErrorKind, FileReadLeaseMode,
    FileReadLeasePolicy,
};
#[cfg(feature = "hdfs-reader-test-barriers")]
pub use operation::NativeSameProcessFinancialHostRoot;
pub use operation::{
    AuthenticatedNoAcceptedJobRetired, AuthenticatedOpenImportBootstrapValuesRetired,
    AuthenticatedOpenImportWorkRetired, AuthenticatedReaderAliasesReleased,
    AuthenticatedReaderWorkRetired, AuthenticatedSubscriptionEpochReaped, FrozenHostJobPolicy,
    HdfsDescriptionLayouts, HdfsOpenDescription, HostChannelJob, HostJobRequest, HostJobResult,
    HostReaderReadiness, HostResultStream, NativeConnectionControlFunding,
    NativeConnectionControlHostScope, NativeConnectionControlIdentity,
    NativeConnectionControlProfileView, NativeConnectionControlScopeKeeper,
    NativeConnectionControlSourceScope, NativeConnectionControlWorkerLease,
    NativeFormatRegistration, NativeHostBaseLoan, NativeHostBasePayer, NativeJobEventRecord,
    NativeJobEventScopeKeeper, NativeJobEventScopePair, NativePreparedNeverAttempted,
    NativeReaderBootstrapRequirements, NativeReaderCompletionAuthority, NativeReaderDelivery,
    NativeReaderImportLayouts, NativeReaderMetadataOwner, NativeReaderOpenExpectation,
    NativeReaderReadinessWaiter, NativeReaderSupplyOutcome, NativeReaderSupplyStatus,
    NativeReaderUnusedSupply, NativeReceiverRetired, NativeRetainedCurrentControlHold,
    NativeRetainedCurrentFailure, NativeRetainedCurrentFunding, NativeRetainedCurrentHostScope,
    NativeRetainedCurrentLoan, NativeRetainedCurrentProfile, NativeRetainedCurrentRequest,
    NativeRetainedCurrentResponse, NativeRetainedCurrentScopeKeeper,
    NativeRetainedCurrentSourceScope, NativeRetainedHostRequirements, NativeRetainedHostSourceRow,
    NativeRetainedSourceBinding, NativeRetirementInstallRefused, NativeRetirementSink,
    PreparedHostJob, PreparedNativeRetainedCurrent, ReaderRetirementSource,
    RetainedProjectionError, RetirementFact, RetirementNode, RetirementRole, WorkerConnection,
    WorkerConnectionConfig, WorkerConnectionError, WorkerWireCounts,
    compiled_native_retained_source_plan, matches_native_job_event_record_request,
    matches_native_job_request_frame_request, matches_native_retained_parker_source_request,
    native_job_event_record_requested_layouts, native_job_reply_wait_parker_requested_layouts,
    native_job_reply_wait_working_requested_layouts, native_job_request_frame_requested_layouts,
    native_reader_custody_layouts, native_retained_parker_source_requested_layouts,
    native_retained_runtime_working_layouts, set_wire_counting,
};
pub use recognition::{
    DirectoryLayoutRule, RecognitionCatalog, RecognitionOutcome, RecognitionRejection,
    RecognitionRejectionCode, RecognitionRoot,
};
pub use sandbox_extension::{issue_read_only_extension, issue_read_write_extension};

pub use operation::matches_native_job_event_transport_source_request;
pub use operation::native_job_view_publication_requested_layouts;
pub use operation::{
    NativeJobEventQuote, NativeJobEventSourceFamily, NativeJobSnapshotObserver,
    NativeJobSnapshotObserverDetach, NativeJobSnapshotObserverInstallRefused,
    native_job_event_owned_envelope_requested_layouts, native_job_event_raw_body_requested_layouts,
    native_job_event_source_working_layout, native_job_snapshot_observer_dispatch_working_layout,
};
pub use prisena_format_plugin_contract as contract;
pub use prisena_format_plugin_contract::{
    StartupAdmissionDiagnostic as AdmissionDiagnostic,
    StartupAdmissionDiagnosticCode as AdmissionDiagnosticCode,
};

#[cfg(feature = "storage-browser-measurements")]
pub mod storage_browser_measurements;

#[cfg(feature = "hdfs-reader-test-barriers")]
pub use operation::{
    KnownStructuralPreparationUnavailable, PreparedKnownStructuralMetadata,
    known_structural_metadata_preparation_layout,
};

#[cfg(any(test, feature = "hdfs-reader-test-barriers"))]
pub use native_availability::{
    NativeReadyAllocation, NativeReadyAllocationKind, set_native_ready_allocation_observer,
};

pub use operation::{NativeJobEventFinalizerWork, native_job_view_finalizer_requested_layouts};

pub use operation::{
    native_job_channel_max_outstanding_requests, native_job_reply_construction_requested_layouts,
    native_job_reply_requested_layout, native_job_view_publication_bound_requested_layouts,
};

pub use operation::{
    NativeJobEventAliasRoute, NativeRawJobChannelSourceFamily,
    classify_native_raw_job_channel_source_request,
    native_raw_job_channel_container_construction_requested_layouts,
    native_raw_job_channel_container_requested_layouts,
    native_raw_job_queue_construction_requested_layouts, native_raw_job_queue_max_live_blocks,
    native_raw_job_queue_requested_layouts,
};

pub use operation::native_raw_job_reader_working_requested_layouts;

pub use operation::NativeRetainedCurrentInput;

pub use operation::{NativeOwnedCallPolicy, NativeSelectedCallPolicy, NativeSnapshotStamp};

pub use operation::native_raw_reader_thread_requested_layouts;

pub use operation::{NativeHostRuntimeSeedOwner, native_raw_job_reader_parker_requested_layouts};

pub use operation::native_raw_reader_thread_tls_requested_layouts;

#[cfg(feature = "hdfs-reader-test-barriers")]
pub use operation::{NativeRawThreadFinancialObserver, set_native_raw_thread_financial_observer};

pub use operation::NativeJobChangesReceiver;

pub use operation::{
    NativeEpochStageFamily, NativeEpochStageOriginal, matches_native_epoch_stage_request,
    native_epoch_stage_ipc_bytes, native_epoch_stage_requested_layouts,
};

pub use operation::{
    matches_native_raw_job_open_callee_request, matches_native_raw_job_open_source_request,
    native_raw_job_metadata_ipc_bytes, native_raw_job_metadata_visit_layouts,
    native_raw_job_open_controller_requested_layouts, native_raw_job_open_fixed_pseudo_ipc_bytes,
    native_raw_job_open_parker_requested_layouts, native_raw_job_open_visit_callee_layouts,
    native_raw_job_open_working_requested_layouts,
};

pub use operation::NativeSubmitConstructionQuote;

mod process_source;
pub use process_source::{
    NativeWorkerProcessSourceContext, NativeWorkerProcessSourceFactory,
    NativeWorkerProcessSourceLease,
};

pub use operation::native_job_submit_encode_working_requested_layouts;

#[cfg(feature = "hdfs-reader-test-barriers")]
pub use operation::{
    NativeJobReleasedConfirmation, NativeMetadataLifecyclePhase, NativeMetadataLifecycleSignal,
    native_metadata_lifecycle_wait_parker_requested_layouts,
    native_metadata_lifecycle_wait_working_requested_layouts,
    native_metadata_release_fact_requested_layouts,
};
