//! Iceberg operations exercised through the compiled Worker and Host harness.
mod conformance;
pub(crate) mod document;
mod recording;

use crate::host_query_tests::plugin_test_support::{Driver, RecordingEntry};

pub(crate) fn driver() -> Option<Driver> {
    Some(conformance::driver())
}

pub(crate) fn recorder() -> Option<RecordingEntry> {
    Some(RecordingEntry::regular(recording::record))
}
