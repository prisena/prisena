//! Hudi operations exercised through the compiled Worker and Host harness.
mod conformance;
pub(crate) mod cow_fixture;
mod cow_recipe;
mod document;
pub(crate) mod fixtures;
mod footer_host_tests;
mod local_callback_tests;
#[cfg(feature = "query")]
mod metadata_table_tests;
#[path = "../checks/mor_raw_compatibility/ordinary_open_hosted_tests.rs"]
mod mor_raw_compatibility;
mod recording;
mod slice_preview_tests;

use crate::host_query_tests::plugin_test_support::{Driver, RecordingEntry};

pub(crate) fn driver() -> Option<Driver> {
    Some(conformance::driver())
}

pub(crate) fn recorder() -> Option<RecordingEntry> {
    Some(RecordingEntry::regular(recording::record))
}
