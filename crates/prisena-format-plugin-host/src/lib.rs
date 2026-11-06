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
mod streaming_diagnostics;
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
pub use operation::{
    AuthenticatedNoAcceptedJobRetired, AuthenticatedOpenImportBootstrapValuesRetired,
    AuthenticatedOpenImportWorkRetired, AuthenticatedReaderAliasesReleased,
    AuthenticatedReaderWorkRetired, AuthenticatedSubscriptionEpochReaped, FrozenHostJobPolicy,
    HdfsDescriptionLayouts, HdfsOpenDescription, HostChannelJob, HostJobRequest, HostJobResult,
    HostReaderReadiness, HostResultStream, NativeFormatRegistration, NativeHostBaseLoan,
    NativeHostBasePayer, NativePreparedNeverAttempted, NativeReaderBootstrapRequirements,
    NativeReaderCompletionAuthority, NativeReaderDelivery, NativeReaderImportLayouts,
    NativeReaderMetadataOwner, NativeReaderOpenExpectation, NativeReaderReadinessWaiter,
    NativeReaderSupplyOutcome, NativeReaderSupplyStatus, NativeReaderUnusedSupply,
    NativeReceiverRetired, NativeRetainedCurrentFailure, NativeRetainedCurrentFunding,
    NativeRetainedCurrentHostScope, NativeRetainedCurrentLoan, NativeRetainedCurrentProfile,
    NativeRetainedCurrentRequest, NativeRetainedCurrentResponse, NativeRetainedCurrentScopeKeeper,
    NativeRetainedCurrentSourceScope, NativeRetirementInstallRefused, NativeRetirementSink,
    PreparedHostJob, PreparedNativeRetainedCurrent, ReaderRetirementSource,
    RetainedProjectionError, RetirementFact, RetirementNode, RetirementRole, WorkerConnection,
    WorkerConnectionConfig, WorkerConnectionError, WorkerWireCounts, native_reader_custody_layouts,
    set_wire_counting,
};
pub use recognition::{
    DirectoryLayoutRule, RecognitionCatalog, RecognitionOutcome, RecognitionRejection,
    RecognitionRejectionCode, RecognitionRoot,
};
pub use sandbox_extension::{issue_read_only_extension, issue_read_write_extension};

pub use prisena_format_plugin_contract as contract;
pub use prisena_format_plugin_contract::{
    StartupAdmissionDiagnostic as AdmissionDiagnostic,
    StartupAdmissionDiagnosticCode as AdmissionDiagnosticCode,
};

#[cfg(feature = "storage-browser-measurements")]
pub mod storage_browser_measurements;
