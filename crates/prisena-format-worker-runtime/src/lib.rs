//! Bounded asynchronous Job runtime for first-party Format Workers.
//!
//! This crate owns the exact inherited-lane server, common message bounds,
//! submission and result lifecycle, scheduling and private adapter dispatch.

mod grpc;
mod job;
mod native;

pub use grpc::{GrpcRuntimeError, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig};
pub use job::{
    AdapterCredential, AdapterFailure, AdapterJob, AdapterReadPolicy, AdapterResult,
    AdapterResultPolicy, FormatWorkerAdapter, JobExecutionContext, JobRuntimePolicy,
    RetainedProjectionRequest,
};
pub use native::{NativeWorkerProcessConfig, NativeWorkerProcessError, run_native_worker_process};
