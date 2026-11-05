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
    NativeHdfsBaseCensus, NativeHdfsBaseOwner, NativeHdfsBaseRetireRefused,
    NativeHdfsBaseRetirement, NativeHdfsBaseRoot, NativeHdfsBaseTracker, NativeHdfsBaseUse,
    NativeProjectionBaseUse,
};
mod payload;
mod projection_memory;
mod query_policy;
mod query_resources;
mod reader_description;
mod reader_job;
mod reader_retirement;
mod reservation_book;
mod sandbox;
mod source;
// Metadata-only import kernel; actual Source/Job account installation follows
// in the same HD-13b branch, before enabling any Reader source.
#[allow(dead_code)]
mod source_metadata;
pub mod source_range;
pub use source_metadata::NativePredecodeProfile;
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
