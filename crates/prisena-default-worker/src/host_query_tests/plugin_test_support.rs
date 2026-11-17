//! Shared fixture operations for plugin-owned tests compiled into this Worker.
//!
//! `HostedPlugin` starts the selected adapter through the real assembly and
//! Host. `Driver` and `case` describe conformance fixtures checked against
//! the resulting catalog. The readers exercise the Host and acknowledge a
//! Job result after its decoder succeeds.
#![allow(unused_imports)] // A feature selection may have no registered plugin tests.

#[cfg(any(feature = "query", feature = "generate"))]
pub(crate) use super::operation_conformance::claim;
pub(crate) use super::operation_conformance::{Driver, case, outline, page, read};
#[cfg(feature = "query")]
pub(crate) use super::operation_conformance::{query_count, query_value, single_count};
#[cfg(feature = "query")]
pub(crate) use super::run_evidence_segment;
pub(crate) use super::{HostedPlugin, demo_fixture, failure_code, fixture, rows};
