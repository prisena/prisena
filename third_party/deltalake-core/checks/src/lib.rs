//! Excluded read-context seam checks over trusted, inventoried fixtures.
//!
//! These tests use the actual DeltaScanNext and DataFusion executor. Delegated
//! published handlers are test-only routing controls, never production parser
//! admission, source confinement or a native plugin acceptance.

#[cfg(test)]
#[path = "../../../../spikes/delta-plugin-reintroduction/tests/correctness.rs"]
mod published_correctness;

#[cfg(test)]
#[path = "../../../../spikes/delta-plugin-reintroduction/tests/generated.rs"]
mod published_schema_semantics;

#[cfg(test)]
mod read_context;

#[cfg(all(test, feature = "checked-data"))]
mod checked_file_source;

#[cfg(all(test, feature = "checked-data"))]
mod allocation_probe;
