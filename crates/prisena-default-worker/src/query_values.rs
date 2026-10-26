//! Retire current-Query values after all owned consumers have left their scope.
//! This module creates no allowance, source authority or background reaper.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;

use prisena_format_worker_runtime::{AdapterFailure, AdapterResult, QueryMemoryAccount};
use prisena_plugin_sdk::adapter::{QueryBinding, QueryTableGuard, QueryValueRetirement};

/// A body-local guard stops sources before its owned runtime parameters/captures
/// drop during unwind, including a binding rejected before planning begins.
pub(super) struct StopQuerySource(Arc<dyn QueryTableGuard>);

impl StopQuerySource {
    pub fn new(binding: &QueryBinding) -> Self {
        Self(Arc::clone(match binding {
            QueryBinding::Data(table) => &table.guard,
            QueryBinding::Schemas(catalog) => &catalog.guard,
        }))
    }
    pub fn retirement(&self) -> Option<Arc<dyn QueryValueRetirement>> {
        self.0.value_retirement()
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

/// The closed output contains encoded bytes, never a source Arrow alias. The
/// FnOnce owns every engine/provider/output consumer; its return or unwind
/// completes their destruction before retirement is invoked. Do not generalize
/// this to an arbitrary T that could return live Arrow values outside the scope.
pub(super) fn retire_after_query(
    retirement: Arc<dyn QueryValueRetirement>,
    account: QueryMemoryAccount,
    work: impl FnOnce() -> Result<AdapterResult, AdapterFailure>,
) -> Result<AdapterResult, AdapterFailure> {
    let outcome = catch_unwind(AssertUnwindSafe(work));
    let retired = catch_unwind(AssertUnwindSafe(|| retirement.retire_after_consumers()));
    let failure = match retired {
        Ok(Ok(())) => None,
        Ok(Err(_)) | Err(_) => {
            // Freeze the last trustworthy ledger BEFORE dropping value owners.
            // Shrink/unregister and later constructors now refuse; the existing
            // runtime account fence retires the Worker without publishing a
            // successful account-zero or returning unsafe reusable credit.
            account.poison();
            Some(AdapterFailure::new("queryValueRetirementFailed", "query"))
        }
    };
    drop(retirement);
    match outcome {
        Ok(outcome) => match failure {
            Some(failure) => Err(failure),
            None => outcome,
        },
        // Preserve the original adapter panic classification/evidence behavior.
        Err(panic) => resume_unwind(panic),
    }
}

#[cfg(test)]
#[path = "query_values_tests.rs"]
mod tests;
