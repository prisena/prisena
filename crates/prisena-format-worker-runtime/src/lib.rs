//! Bounded asynchronous Job runtime for first-party Format Workers.
//!
//! This crate owns the exact inherited-lane server, common message bounds,
//! submission and result lifecycle, scheduling and private adapter dispatch.

mod descriptor_lane;
mod evidence;
mod failure_detail;
mod failure_reporter;
mod generation;
mod grpc;
mod job;
mod local_execution;
mod local_tree;
mod native;
mod payload;
mod projection_memory;
mod query_policy;
mod query_resources;
mod reservation_book;
mod sandbox;
mod source;
pub mod source_range;
mod timing;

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
pub use failure_detail::DeveloperDetailStorage;
pub use generation::{
    AdapterOutputAuthority, GenerationExecution, GenerationExecutor, GenerationOutputIdentity,
    GenerationPlan, GenerationPublicationControl, GenerationStaging, GenerationWrittenOutput,
    PublicationFenceOutcome, execute_generation_job,
};
pub use grpc::{GrpcRuntimeError, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig};
pub use job::{
    AdapterCredential, AdapterDeveloperDetail, AdapterFailure, AdapterJob,
    AdapterOperationDiagnostic, AdapterReadPolicy, AdapterResult, AdapterResultPolicy,
    FormatWorkerAdapter, JobExecutionContext, JobRuntimePolicy, RetainedProjectionRequest,
    UnclassifiedDetailScope,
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
    ProjectionMemoryError, ProjectionMemoryUsage, RetainedProjectionContext,
    RetainedProjectionPermit,
};

pub use projection_memory::{
    LiveReadMintRefused, LiveReadResultPermit, LiveReadResultReceiver, LiveReadResultWriter,
    LiveReadWriterRefused, OpenResultPermit, OpenResultReceiver, PayloadMemoryError,
    PayloadMemoryUsage,
};
