//! Shared fixture operations for plugin-owned tests compiled into this Worker.
//!
//! `HostedPlugin` starts the selected adapter through the real assembly and
//! Host. `Driver` and `case` describe conformance fixtures checked against
//! the resulting catalog. The readers exercise the Host and acknowledge a
//! Job result after its decoder succeeds.
#![allow(unused_imports)] // A feature selection may have no registered plugin tests.

#[cfg(any(feature = "plugin-delta", feature = "plugin-iceberg"))]
pub(crate) use super::fixture_export::export as export_fixture;
#[cfg(feature = "query")]
pub(crate) use super::operation_conformance::{
    COUNT_DATA_SQL, query_count, query_value, single_count,
};
pub(crate) use super::operation_conformance::{
    CaseContext, ConformanceCheck, ConformanceException, Driver, FixtureRequest, ResolvedJson,
    case, claim, outline, page, read,
};
pub(crate) use super::record_document_payloads;
#[cfg(feature = "query")]
pub(crate) use super::run_evidence_segment;
#[cfg(all(target_os = "macos", feature = "plugin-csv"))]
pub(crate) use super::spawned_worker::one_spawned_worker_at_a_time;
pub(crate) use super::{
    HostedPlugin, RECORDED_MODIFIED_MILLIS, demo_fixture, failure_code, fixture, rows,
};
