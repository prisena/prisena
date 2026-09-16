//! Bounded gRPC transport runtime for first-party Format Workers.
//!
//! The asynchronous Job state machine and adapter dispatch land in the next
//! ordered issue. This crate currently owns the exact inherited-lane server,
//! common message bounds, lane correlation and transport-only lifecycle probe.

mod grpc;

pub use grpc::{GrpcRuntimeError, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig};
