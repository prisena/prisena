//! Bounded asynchronous Job runtime for first-party Format Workers.
//!
//! This crate owns the exact inherited-lane server, common message bounds,
//! submission and result lifecycle, scheduling and private adapter dispatch.

mod control_read;
mod descriptor_lane;
mod evidence;
mod generation;
mod grpc;
mod hdfs_bootstrap;
mod hdfs_control;
mod hdfs_execution;
mod hdfs_owned_outcome;
mod hdfs_reader_serve;
mod hdfs_reader_startup;
pub use hdfs_owned_outcome::{
    HdfsOwnedOutcomeLayouts, OwnedHdfsOpenFailure, OwnedHdfsOpenOutcome, OwnedHdfsOpenSuccess,
    OwnedHdfsOpenSuccessRefused, OwnedHdfsProjectionFailure, OwnedHdfsProjectionOutcome,
    OwnedHdfsProjectionSuccess, OwnedHdfsProjectionSuccessRefused, OwnedHdfsSessionId,
    hdfs_owned_outcome_layouts,
};
mod hdfs_value_retirement;
mod job;
mod local_execution;
mod local_tree;
mod native;
mod native_hdfs_context;
pub use native_hdfs_context::{
    HdfsNativeHandoffLayouts, HdfsSessionNativeBases, HdfsSessionNativeBasesRefused,
    RetainedHdfsProjection, hdfs_native_handoff_layouts,
};
mod native_hdfs_base;
pub use native_hdfs_base::{
    NativeFactoryBase, NativeHdfsBaseCensus, NativeHdfsBaseOwner, NativeHdfsBaseRetireRefused,
    NativeHdfsBaseRetirement, NativeHdfsBaseRoot, NativeHdfsBaseSourceLayouts,
    NativeHdfsBaseTracker, NativeHdfsBaseUse, NativeProjectionBaseUse,
};
mod payload;
mod projection_memory;
mod query_policy;
mod query_resources;
mod reader_description;
/// Actual independently compiled import quantities for the finite financial
/// pair harness. This readonly view creates no Source/caller qualification.
#[cfg(feature = "hdfs-reader-test-barriers")]
pub fn financial_pair_import_layouts_for_test()
-> Result<prisena_format_plugin_contract::grpc_wire::ReaderImportLayouts, HdfsExecutionError> {
    reader_description::import_layouts()
}

mod reader_job;
mod reader_retirement;
mod retained_current;
pub use retained_current::{
    NativeCurrentProfileResolver, NativeCurrentResourceProfile, NativeRetainedCodec,
};
mod reservation_book;
mod sandbox;
mod source;
// Metadata-only import kernel; actual Source/Job account installation follows
// in the same HD-13b branch, before enabling any Reader source.
#[allow(dead_code)]
mod source_metadata;
pub mod source_range;
pub use source_metadata::NativePredecodeProfile;
/// Exact compiled funding-only metadata preparation quantities; never a full
/// Reader source/profile or an original financial issuer.
#[cfg(feature = "hdfs-reader-test-barriers")]
pub fn known_structural_preparation_requirements()->Result<
prisena_format_plugin_contract::reader_open_requirements::KnownStructuralPreparationRequirements,HdfsExecutionError>{
    source_metadata::known_structural_preparation_requirements()
}

mod timing;

pub use hdfs_bootstrap::{HdfsBootstrapLoan, HdfsBootstrapScope};
pub use hdfs_control::HdfsControlLoan;
pub use hdfs_execution::{
    HdfsAllocationLoan, HdfsExecutionError, HdfsExecutionHandle, HdfsExecutionUsage,
    HdfsOpenResourceProfile, NativeHdfsSessionCommit,
};
pub use hdfs_value_retirement::{OriginalValueRegistrationRefused, OriginalValueRetirement};

pub use local_execution::{
    LocalExecutionError, LocalExecutionHandle, LocalExecutionResourceProfile, LocalExecutionUsage,
};

pub use query_resources::{
    QueryMemoryAccount, QueryMemoryError, QueryMemoryLedger, QueryMemoryUsage,
};

pub use evidence::{
    DEFAULT_RUN_METRICS_BUDGET_BYTES, DEFAULT_STAGED_EVIDENCE_LIMIT_BYTES, EvidenceSegmentParts,
    EvidenceSegmentWriter, EvidenceWriteError, QueryRunEvidence, SealedEvidenceSegment,
};
pub use generation::{
    AdapterOutputAuthority, GenerationExecution, GenerationExecutor, GenerationOutputIdentity,
    GenerationPlan, GenerationPublicationControl, GenerationStaging, GenerationWrittenOutput,
    PublicationFenceOutcome, execute_generation_job,
};
pub use grpc::{GrpcRuntimeError, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig};
pub use hdfs_reader_startup::{
    HdfsReaderStartupError, is_hdfs_reader_entry, run_hdfs_reader_startup_process,
};
pub use job::{
    AdapterCredential, AdapterFailure, AdapterJob, AdapterReadPolicy, AdapterResult,
    AdapterResultPolicy, FormatWorkerAdapter, JobExecutionContext, JobRuntimePolicy,
    RetainedProjectionRequest,
};
pub use local_tree::{
    LOCAL_TABLE_LISTING_SCRATCH_BYTES, LocalSourceDirectory, LocalSourceDirectoryEntry,
    LocalSourceDirectoryListing, LocalSourceEntryKind, LocalSourceTreeLimits, LocalSourceWitness,
};
pub use native::{NativeWorkerProcessConfig, NativeWorkerProcessError, run_native_worker_process};
pub use payload::AdapterPayload;
pub use prisena_format_plugin_contract::captured_copy::{
    CapturedCopyCheck, CapturedCopyLengthBasis, CapturedCopyModifiedTime, CapturedCopyProtocol,
    CapturedCopyProvenance, CapturedCopyTimePrecision,
};
pub use prisena_format_plugin_contract::worker_diagnostics::Stage as DiagnosticStage;
pub use sandbox::{Confinement, confine_process, scratch_directory};
pub use source::{
    AdapterLocalSourceForm, AdapterRemoteSelectionKind, AdapterSourceAccessError,
    AdapterSourceAuthority, LocalSourceFile,
};
pub use timing::WorkerTimingStage;

pub use projection_memory::{
    ProjectionMemoryError, ProjectionMemoryUsage, ProjectionPayloadRefused,
    RetainedProjectionContext, RetainedProjectionFutureLoan, RetainedProjectionFutureScope,
    RetainedProjectionPermit,
};

pub use projection_memory::{
    LiveReadMintRefused, LiveReadResultPermit, LiveReadResultReceiver, LiveReadResultWriter,
    LiveReadWriterRefused, OpenResponseError, OpenResponseRefused, OpenResponseRetirement,
    OpenResultPermit, OpenResultReceiver, PayloadMemoryError, PayloadMemoryUsage,
};

mod native_job_events;
pub use native_job_events::{
    NativeJobAckOutcome, NativeJobEventAck, NativeJobEventError, NativeJobEventFrame,
    NativeJobEventOriginal, NativeJobEventProducer, NativeJobEventSnapshot,
};

/// Native Session release has no new allocation or source acquisition. Busy
/// retains the SAME store entry and original; Unknown never means Retired.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeHdfsSessionReleaseError {
    Unsupported,
    Identity,
    Busy,
    Unknown,
    Invariant,
}

/// Component-test original only; supplies no application Source/profile gate.
#[cfg(feature = "hdfs-reader-test-barriers")]
pub use hdfs_execution::test_original::NativeHdfsReadingTestOriginal;

pub use grpc::{NativeRetainedSourceLayouts, native_retained_source_layouts};

pub use hdfs_execution::{HdfsRetainedAliasDropWake, hdfs_session_alias_drop_working_layout};

/// Exact closed native Open driver source quantities, not Source/Some authority.
pub use job::native_execution::{
    NativeOpenExecutionSourceLayouts, native_open_execution_source_layouts,
};

pub use grpc::native_server_requirements::{
    NativeWorkerServerTaskRequirements, native_bulk_server_task_requirements,
    native_control_server_task_requirements,
};

mod native_open_requirements;
pub use native_open_requirements::{
    NativeHdfsOpenSourceRequirements, native_hdfs_open_source_requirements,
    native_hdfs_process_source_requirements,
};

pub use native_open_requirements::{
    native_hdfs_import_source_layouts, native_raw_job_channel_source_layouts,
};

pub use grpc::native_server_requirements::{
    NativeWorkerFixedEpochStageRequirements, native_worker_fixed_epoch_stage_requirements,
};

pub use retained_current::{
    NativeRetainedCompiledRequirements, NativeRetainedRequirementError,
    native_retained_compiled_requirements, native_retained_profile_from_table,
    visit_native_retained_source_rows,
};

pub use retained_current::native_retained_profile_for_operation;

mod native_operation_thread;
pub use grpc::{native_grpc_serve_source_layouts, native_shared_state_source_layouts};
pub use native_operation_thread::native_operation_thread_requested_layouts;
pub use projection_memory::native_process_source_scope_layouts;

pub use hdfs_reader_serve::{
    NativeReaderChildSourceRequirements, native_reader_child_source_requirements,
    visit_native_reader_child_source_rows,
};

mod native_process_source_inputs;
pub use native_process_source_inputs::{
    NativeWorkerProcessSourceRawInputs, native_worker_process_source_raw_inputs,
};
pub use projection_memory::native_process_memory_source_layouts;

pub use grpc::raw_control::{NativeRawProcessSourceLayouts, native_raw_process_source_layouts};
mod native_open_source_inputs;
pub use native_open_source_inputs::{
    NativeHdfsOpenSourceRawInputs, NativeOpenSourceDomain, NativeOpenSourceRow,
    native_hdfs_open_source_raw_inputs,
};
