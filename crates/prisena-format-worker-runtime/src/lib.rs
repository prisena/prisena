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
#[cfg(feature = "m0-memory-probe")]
pub mod m0_probe;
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
#[cfg(feature = "developer-detail")]
#[doc(hidden)]
pub use failure_reporter::development_note as __development_note;
#[cfg(feature = "developer-detail")]
#[doc(hidden)]
pub use failure_reporter::development_note_allowed as __development_note_allowed;

/// Write a bounded first-party observation to the current development Job or
/// retained projection's Worker Log. Use a literal or already funded string.
/// The expression is evaluated only when
/// the compiled Worker and the callback's grant permit developer diagnostics.
#[cfg(feature = "developer-detail")]
#[macro_export]
macro_rules! development_note {
    ($message:expr $(,)?) => {{
        if $crate::__development_note_allowed() {
            $crate::__development_note($message);
        }
    }};
}

/// Write a bounded first-party observation to a development Worker Log.
#[cfg(not(feature = "developer-detail"))]
#[macro_export]
macro_rules! development_note {
    ($message:expr $(,)?) => {{}};
}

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
