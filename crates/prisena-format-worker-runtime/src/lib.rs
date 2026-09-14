//! Common worker-side mechanics for first-party Format Plugin adapters.
//!
//! Adapters register format-private operation keys and receive bounded private
//! request bytes plus an [`OperationContext`]. The runtime owns framing,
//! scheduling, host-port correlation, cancellation, accounting, candidate
//! controls, and shutdown; adapters never read the transport directly.

mod candidate;
mod runtime;
mod wire;

pub use runtime::{
    AdapterOutcome, FormatWorkerAdapter, OperationContext, RuntimeError, WorkerRuntime,
    WorkerRuntimeConfig, WorkerSubject,
};
