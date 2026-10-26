//! Explicit test-support ordinary Query factory over the actual held Session.
//! The generated declaration and production profiles are not modified.
use super::{DeltaAdapter, declaration, row_source};
use prisena_format_plugin_contract::{
    OperationClassV1, PlatformIdentity, grpc_wire::OwnerReference,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext,
};
use prisena_plugin_sdk::{
    adapter::{DefaultFormatAdapter, QueryTable, QueryTableRequest},
    catalog::AdapterContribution,
    local_table::query_reads::QueryReadLimits,
    plugin::{DeclaredFunction, PluginManifest},
    plugin_support::declared_contribution,
    session_admission::SessionAdmission,
};
use std::{path::Path, sync::Arc};

pub const FUNCTION: &str = "delta.funded-query";
const FUNCTIONS: &[DeclaredFunction] = &[DeclaredFunction {
    id: FUNCTION,
    class: OperationClassV1::EngineExecution,
}];
const ALL_FUNCTIONS: [DeclaredFunction; declaration::MANIFEST.functions.len() + 1] = {
    let mut functions = [FUNCTIONS[0]; declaration::MANIFEST.functions.len() + 1];
    let mut index = 0;
    while index < declaration::MANIFEST.functions.len() {
        functions[index] = declaration::MANIFEST.functions[index];
        index += 1;
    }
    functions
};
pub const MANIFEST: PluginManifest = PluginManifest {
    functions: &ALL_FUNCTIONS,
    ..declaration::MANIFEST
};

/// Finite mechanism-fixture subdivisions. These are deliberately not presented
/// as whole-query source bounds, production policy, or an admitted row profile.
#[derive(Clone, Copy)]
pub struct FixtureBudget {
    pub planning_bytes: usize,
    pub native_preparation_bytes: usize,
    pub source_reads: QueryReadLimits,
}
/// Compatibility setup path is deliberately unused by binding; Open and the
/// current delegated-source matcher authenticate the original held Session.
/// The ordinary request never acquires a LocalLiveRead account or runtime.
pub fn create(
    admission: Arc<SessionAdmission>,
    expected_root: &Path,
    budget: FixtureBudget,
) -> Arc<dyn DefaultFormatAdapter> {
    create_with_hook(admission, expected_root, budget, None)
}
/// A caller-paid unit harness hook inside the actual row producer, after one
/// real checked batch/data read and before its original SDK checkpoint. This
/// is not BindCancel, a replacement executor, timeout or source capability.
pub fn create_with_batch_checkpoint_hook(
    admission: Arc<SessionAdmission>,
    expected_root: &Path,
    budget: FixtureBudget,
    hook: Arc<dyn Fn() + Send + Sync>,
) -> Arc<dyn DefaultFormatAdapter> {
    create_with_hook(admission, expected_root, budget, Some(hook))
}
fn create_with_hook(
    admission: Arc<SessionAdmission>,
    _expected_root: &Path,
    budget: FixtureBudget,
    after_checked_batch: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Arc<dyn DefaultFormatAdapter> {
    let mut adapter = DeltaAdapter::new(admission);
    adapter.row_source_policy = row_source::RowSourcePolicy::STRICT_CANDIDATE;
    // Caller-paid setup path is not retained by Query binding. The actual
    // covered Session/current delegated-source matcher authenticates its root.
    adapter.checked_query_override = Some(super::checked_query_binding::CheckedQueryPolicy {
        planning_bytes: budget.planning_bytes,
        native_preparation_bytes: budget.native_preparation_bytes,
        source_reads: budget.source_reads,
        working_bytes: super::checked_query_binding::CheckedQueryPolicy::LOCAL_V1.working_bytes,
    });
    adapter.checked_batch_hook = after_checked_batch;
    Arc::new(OrdinaryQueryProbe {
        inner: declaration::DeltaPlugin(adapter),
    })
}
struct OrdinaryQueryProbe {
    inner: declaration::DeltaPlugin<DeltaAdapter>,
}
impl DefaultFormatAdapter for OrdinaryQueryProbe {
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        let mut current = self.inner.contribution(platform);
        let manifest = PluginManifest {
            functions: FUNCTIONS,
            ..declaration::MANIFEST
        };
        let query = declared_contribution(&manifest);
        current.functions.extend(query.functions);
        current.operations.extend(query.operations);
        // The ordinary Query already declares these same format-wide profiles.
        assert_eq!(current.profiles, query.profiles);
        current
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(job, context)
    }
    fn table_provider(
        &self,
        id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        // Exercise the same generated wrapper and concrete binder as the
        // normal factory; only this test's declared contribution differs.
        self.inner.table_provider(id, request)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner);
    }
}
