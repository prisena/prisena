//! Paimon operations exercised through the compiled Worker and Host harness.
mod conformance;
mod document;
mod file_preview_tests;
pub(crate) mod fixtures;
mod footer_host_tests;
#[cfg(feature = "query")]
mod metadata_table_tests;
#[cfg(feature = "query")]
pub(crate) mod query_fixtures;
#[cfg(feature = "query")]
mod query_tests;
mod recording;

use crate::host_query_tests::plugin_test_support::{Driver, RecordingEntry};

pub(crate) fn driver() -> Option<Driver> {
    Some(conformance::driver())
}

pub(crate) fn recorder() -> Option<RecordingEntry> {
    Some(RecordingEntry::regular(recording::record))
}
