//! Parquet operations exercised through the compiled Worker and Host harness.
mod conformance;
mod document;
#[cfg(feature = "query")]
mod metadata_query;
mod page_bytes;

use crate::host_query_tests::plugin_test_support::Driver;

pub(crate) fn driver() -> Option<Driver> {
    Some(conformance::driver())
}
