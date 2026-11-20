//! DuckDB operations through the compiled Worker and Host harness on macOS.
use crate::host_query_tests::plugin_test_support::{Driver, RecordingEntry};

#[cfg(target_os = "macos")]
mod conformance;
#[cfg(target_os = "macos")]
mod document;
#[cfg(target_os = "macos")]
pub(crate) mod fixtures;
#[cfg(all(target_os = "macos", feature = "query"))]
mod preview;
#[cfg(target_os = "macos")]
mod recording;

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

pub(crate) fn recorder() -> Option<RecordingEntry> {
    #[cfg(target_os = "macos")]
    {
        Some(RecordingEntry::regular(recording::record))
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}
