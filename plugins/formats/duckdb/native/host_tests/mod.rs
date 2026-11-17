//! DuckDB operations through the compiled Worker and Host harness on macOS.
use crate::host_query_tests::plugin_test_support::Driver;

#[cfg(target_os = "macos")]
mod conformance;
#[cfg(target_os = "macos")]
mod document;
#[cfg(target_os = "macos")]
pub(crate) mod fixtures;
#[cfg(all(target_os = "macos", feature = "query"))]
mod preview;

pub(crate) fn driver() -> Option<Driver> {
    #[cfg(target_os = "macos")]
    {
        Some(conformance::driver())
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}
