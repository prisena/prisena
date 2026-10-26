//! Keep the canonical value owner around one complete owned Query continuation.
//! This module creates no allowance, source authority, callback or reaper.
use std::sync::Arc;

use prisena_format_worker_runtime::{AdapterFailure, AdapterResult};
use prisena_plugin_sdk::adapter::{QueryBinding, QueryTableGuard, RetainedValueOwner};

/// A body-local guard stops sources before owned runtime captures unwind,
/// including a binding rejected before planning begins.
pub(super) struct StopQuerySource(Arc<dyn QueryTableGuard>);
impl StopQuerySource {
    pub fn new(binding: &QueryBinding) -> Self {
        Self(Arc::clone(match binding {
            QueryBinding::Data(table) => &table.guard,
            QueryBinding::Schemas(catalog) => &catalog.guard,
        }))
    }
    pub fn value_owner(&self) -> Option<RetainedValueOwner> {
        self.0.retained_value_owner()
    }
    pub fn request_stop(&self) {
        self.0.request_stop();
    }
}
impl Drop for StopQuerySource {
    fn drop(&mut self) {
        self.request_stop();
    }
}

/// Synchronous FnOnce capture destruction completes before this named owner
/// parameter drops, on return or unwind. The closed output contains encoded
/// bytes, never a source Arrow alias. Do not generalize it to arbitrary T.
/// There is no second getter/finalizer or account mutation. A refusing concrete
/// keeper retains its original value/payment state; the existing Job account
/// fence then rejects nonzero credit before publishing any terminal result.
pub(super) fn with_query_value_owner(
    _owner: Option<RetainedValueOwner>,
    work: impl FnOnce() -> Result<AdapterResult, AdapterFailure>,
) -> Result<AdapterResult, AdapterFailure> {
    work()
}

#[cfg(test)]
#[path = "query_values_tests.rs"]
mod tests;
