//! Delta operations exercised through the compiled Worker and Host harness.
mod actions_tests;
pub(crate) mod checkpoint_fixtures;
pub(crate) mod checkpoint_tests;
mod conformance;
mod document;
pub(crate) mod fixtures;
#[cfg(all(feature = "query", target_os = "macos"))]
mod footer_host_tests;
mod large_version_tests;
#[cfg(all(feature = "query", target_os = "macos"))]
mod normal_rows_tests;
pub(crate) mod ordinary_fixture;
mod recording;
mod row_source_tests;

use crate::host_query_tests::plugin_test_support::{Driver, RecordingEntry};

pub(crate) fn driver() -> Option<Driver> {
    Some(conformance::driver())
}

pub(crate) fn recorder() -> Option<RecordingEntry> {
    Some(RecordingEntry::regular(recording::record))
}
