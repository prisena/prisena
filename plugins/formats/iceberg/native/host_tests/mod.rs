//! Iceberg operations exercised through the compiled Worker and Host harness.
mod conformance;
pub(crate) mod document;

use crate::host_query_tests::plugin_test_support::Driver;

pub(crate) fn driver() -> Option<Driver> {
    Some(conformance::driver())
}
