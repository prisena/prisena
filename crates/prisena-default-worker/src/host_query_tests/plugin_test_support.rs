//! Shared fixture operations for plugin-owned tests compiled into this Worker.
//!
//! `HostedPlugin` starts the selected adapter through the real assembly and
//! Host. `Driver` and `case` describe conformance fixtures checked against
//! the resulting catalog. The readers exercise the Host and acknowledge a
//! Job result after its decoder succeeds.
#![allow(unused_imports)] // A feature selection may have no registered plugin tests.

pub(crate) use super::operation_conformance::{Driver, case, outline, page, read};
#[cfg(feature = "query")]
pub(crate) use super::operation_conformance::{claim, query_count, query_value};
pub(crate) use super::{HostedPlugin, failure_code, fixture, rows};
