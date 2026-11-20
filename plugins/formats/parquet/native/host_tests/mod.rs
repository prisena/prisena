//! Parquet operations exercised through the compiled Worker and Host harness.
mod conformance;
mod document;
#[cfg(feature = "query")]
mod metadata_query;
mod page_bytes;
mod recording;

use crate::host_query_tests::plugin_test_support::{Driver, RecordingEntry};

#[cfg(feature = "query")]
pub(crate) use recording::BROWSER_MOCK_QUERY;

pub(crate) fn driver() -> Option<Driver> {
    Some(conformance::driver())
}

pub(crate) fn recorder() -> Option<RecordingEntry> {
    Some(recording::entry())
}
