//! Bounded asynchronous Job runtime for first-party Format Workers.
//!
//! This crate owns the exact inherited-lane server, common message bounds,
//! submission and result lifecycle, scheduling and private adapter dispatch.

mod grpc;
mod job;

pub use grpc::{GrpcRuntimeError, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig};
pub use job::{
    AdapterCredential, AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter,
    JobExecutionContext, JobRuntimePolicy, RetainedProjectionRequest,
};
