//! Explicit test-support ordinary Query factory over the actual held Session.
//! The generated metadata-only declaration and production None stay unchanged.
use super::{
    DeltaAdapter, HeldFixtureOpen, declaration, query_execution::CheckedQuery, row_source,
};
use prisena_format_plugin_contract::{
    OperationClassV1, PlatformIdentity, grpc_wire::OwnerReference,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext,
};
use prisena_plugin_sdk::{
    adapter::{
        DefaultFormatAdapter, GuardFuture, QueryResultOwner, QueryTable, QueryTableGuard,
        QueryTableRequest,
    },
    catalog::AdapterContribution,
    local_table::query_reads::QueryReadLimits,
    plugin::{DeclaredFunction, PluginManifest},
    plugin_support::declared_contribution,
    query_funding::QueryPlanningOwner,
    session_admission::SessionAdmission,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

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
/// Setup is owned before Open. No root is reconstructed from observed values,
/// and the ordinary request never acquires a LocalLiveRead account or runtime.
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
    expected_root: &Path,
    budget: FixtureBudget,
    after_checked_batch: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Arc<dyn DefaultFormatAdapter> {
    let mut adapter = DeltaAdapter::new(admission);
    adapter.row_source_policy = row_source::RowSourcePolicy::STRICT_CANDIDATE;
    Arc::new(OrdinaryQueryProbe {
        inner: declaration::DeltaPlugin(adapter),
        expected_root: Arc::new(expected_root.to_owned()),
        budget,
        after_checked_batch,
    })
}
struct OrdinaryQueryProbe {
    inner: declaration::DeltaPlugin<DeltaAdapter>,
    expected_root: Arc<PathBuf>,
    budget: FixtureBudget,
    after_checked_batch: Option<Arc<dyn Fn() + Send + Sync>>,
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
        current.profiles.extend(query.profiles);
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
        let witness = request
            .query_job
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("queryAccountInvalid", "delta-query"))?;
        witness.validate(request.task_context, &request.context)?;
        if witness.session_id() != id || witness.window_id() != request.window_id {
            return Err(AdapterFailure::new("sessionOwnerMismatch", "delta-query"));
        }
        let session = self
            .inner
            .0
            .sessions
            .owned(id, Some(&request.window_id), "delta-query")?;
        let authority = request
            .source
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "delta-query"))?;
        if authority.is_remote()
            || authority.source_reference() != session.source_reference
            || authority.local_table_root_path() != Some(self.expected_root.as_path())
        {
            return Err(AdapterFailure::new("sessionSourceMismatch", "delta-query"));
        }
        session.source.bind_current_source(authority)?;
        request.context.authorize_read_attempt()?;
        let held = HeldFixtureOpen {
            session,
            root: self.expected_root.clone(),
        };
        let planning = QueryPlanningOwner::admit(request.task_context, self.budget.planning_bytes)
            .map_err(|_| AdapterFailure::new("queryMemoryExhausted", "delta-query-planning"))?;
        // Only these native QueryTable provenance clones and the guard Arc are
        // priced here; the Worker's later independent Run-fact/envelope copies
        // remain its existing framework bill. QueryTable drops these Strings
        // before its last guard/payment field.
        // Frame provenance clones and the guard Arc are real native requests,
        // separately prepaid before their first allocation. They are not an
        // unexplained subtraction from the fixture subdivision.
        let provenance_bytes = held
            .session
            .source_revision
            .len()
            .checked_add(held.session.query_revision.len())
            .and_then(|n| {
                super::constructor_sum([
                    n,
                    deltalake_core::delta_datafusion::native_layout::arc_bytes::<Guard>().ok()?,
                ])
                .ok()
            })
            .ok_or_else(|| AdapterFailure::new("queryBudgetOverflow", "delta-query"))?;
        let provenance = planning
            .reserve(provenance_bytes)
            .map_err(|_| AdapterFailure::new("queryMemoryExhausted", "delta-query-provenance"))?;
        let revision_id = held.session.query_revision.clone();
        let source_revision = held.session.source_revision.clone();
        let input = held
            .funded_ordinary_query_input(&request, planning, self.budget.source_reads)
            .map_err(|error| binding_failure(&error, "original-input"))?;
        let query = input
            .checked_query_for_task(
                request.task_context,
                self.budget.native_preparation_bytes,
                self.after_checked_batch.clone(),
            )
            .map_err(|error| binding_failure(&error, "native-preparation"))?;
        let provider = query.provider();
        let guard = Arc::new(Guard {
            query,
            _provenance: provenance,
        });
        Ok(QueryTable {
            provider,
            metadata: Vec::new(),
            source_revision,
            revision_id,
            binding_profile_id: "target.delta.session.v1",
            guard,
        })
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner);
    }
}
struct Guard {
    query: CheckedQuery,
    _provenance: prisena_plugin_sdk::query_funding::PlanningLease,
}
impl QueryTableGuard for Guard {
    fn result_owner(&self) -> Option<Arc<dyn QueryResultOwner>> {
        Some(self.query.result_owner())
    }
    fn request_stop(&self) {
        self.query.request_stop();
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async {
            self.query.finish().await.map(|_| ()).map_err(|_| {
                self.query
                    .explain_failure("deltaSourceValidationFailed", "delta-query")
            })
        })
    }
    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        self.query.explain_failure(code, subject)
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.query.request_stop();
    }
}

// Preserve the original bounded source/Job category while converting to the
// runtime DTO. This walk borrows paid causes; it never renders a path or SQL.
fn binding_failure(
    error: &(dyn std::error::Error + 'static),
    subject: &'static str,
) -> AdapterFailure {
    let mut cause = error;
    loop {
        if let Some(original) = cause.downcast_ref::<super::FixtureSourceFailure>() {
            return original.0.clone();
        }
        if let Some(read) =
            cause.downcast_ref::<prisena_plugin_sdk::local_table::query_reads::TableReadError>()
        {
            if let Some(original) = read.adapter_failure() {
                return original.clone();
            }
            if read.refusal()
                == Some(
                    prisena_plugin_sdk::local_table::query_reads::TableReadRefusal::SourceChanged,
                )
            {
                return AdapterFailure::new("sourceChanged", "delta-query");
            }
        }
        let Some(next) = cause.source() else { break };
        cause = next;
    }
    AdapterFailure::new("deltaCheckedQueryRefused", subject)
}
