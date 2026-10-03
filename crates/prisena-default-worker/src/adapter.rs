use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use datafusion::catalog::TableProvider;
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1, PlatformIdentity};
use prisena_format_worker_runtime::{
    AdapterCredential, AdapterFailure, AdapterJob, AdapterResult, AdapterSourceAuthority,
    FormatWorkerAdapter, JobExecutionContext, RetainedProjectionRequest,
};

use crate::catalog::{
    AdapterContribution, CatalogError, ValidatedDefaultWorkerCatalog, validate_adapter_catalog,
};
use crate::plugin::PluginManifest;

/// What the runtime hands an adapter to bind one Query to its Session: the
/// Job's owner Window, its delegated source authority and fresh credential,
/// and the Job context that gates every source read.
// Which fields a build reads depends on its compiled plugins: a local-only
// plugin takes no credential, and an Open-only build binds no table at all.
#[allow(dead_code)]
pub(crate) struct QueryTableRequest {
    pub window_id: String,
    pub source: Option<AdapterSourceAuthority>,
    pub credential: Option<AdapterCredential>,
    pub context: JobExecutionContext,
}

pub(crate) type GuardFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(), AdapterFailure>> + Send + 'a>>;

/// The plugin's hold on the source reads of one Query.
pub(crate) trait QueryTableGuard: Send + Sync {
    /// Final format-native Revision validation after the plan fully drained.
    fn validate_after_execution(&self) -> GuardFuture<'_>;

    /// The source failure that explains an engine error, when the plugin
    /// recorded one; otherwise the given failure.
    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure;
}

/// A table whose rows come from retained memory and need no source guard.
#[cfg_attr(not(feature = "lifecycle-test-adapter"), allow(dead_code))]
pub(crate) struct UnguardedTable;

impl QueryTableGuard for UnguardedTable {
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async { Ok(()) })
    }

    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        AdapterFailure::new(code, subject)
    }
}

/// One Session registered as the Query table `data`.
pub(crate) struct QueryTable {
    pub provider: Arc<dyn TableProvider>,
    /// The Session Revision as the plugin published it; restated in the
    /// result header so a Run names what it read.
    pub source_revision: String,
    /// The same Revision as a bounded wire identifier for the Run envelope.
    pub revision_id: String,
    /// Private binding profile of the Session target.
    pub binding_profile_id: &'static str,
    pub guard: Arc<dyn QueryTableGuard>,
}

/// The adapter a Worker process serves: a repository plugin's generated
/// `<Plugin>Plugin` wrapper over its `<Plugin>Functions` implementation, or
/// the non-shipping lifecycle adapter.
pub trait DefaultFormatAdapter: Send + Sync + 'static {
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution;

    /// Serve every declared operation except engine-backed ones, which the
    /// shared Query executor runs from [`DefaultFormatAdapter::table_provider`].
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure>;

    /// Bind one retained Session as a DataFusion table for one Query Job.
    /// The runtime owns the `SessionContext`, the read-only SQL guard, the
    /// bounds, cancellation and the result encoding; the plugin supplies only
    /// the table, its Revision and its source guard.
    fn table_provider(
        &self,
        session_id: &str,
        request: QueryTableRequest,
    ) -> Result<QueryTable, AdapterFailure> {
        let _ = (session_id, request);
        Err(AdapterFailure::new("unsupported", "query"))
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let _ = request;
        Err(AdapterFailure::new("unsupported", "projection"))
    }

    fn release_session(&self, _session_id: &str) {}

    fn release_owner(&self, _owner: &OwnerReference) {}

    fn revoke_connection_revision(&self, _connection_revision: &str) -> Result<(), AdapterFailure> {
        Ok(())
    }
}

pub struct WorkerAssembly {
    catalog: ValidatedDefaultWorkerCatalog,
    adapter: Arc<AssembledAdapter>,
}

impl WorkerAssembly {
    pub fn catalog(&self) -> &ValidatedDefaultWorkerCatalog {
        &self.catalog
    }

    pub fn runtime_adapter(&self) -> Arc<dyn FormatWorkerAdapter> {
        self.adapter.clone()
    }
}

/// Assemble the one adapter a process serves. A repository plugin's
/// contribution is narrowed to what this binary compiles and checked against
/// its manifest; only the non-shipping lifecycle adapter has none.
pub fn assemble_worker(
    platform: &PlatformIdentity,
    adapter: Arc<dyn DefaultFormatAdapter>,
    manifest: Option<&PluginManifest>,
) -> Result<WorkerAssembly, CatalogError> {
    let mut contribution = adapter.contribution(platform);
    if let Some(manifest) = manifest {
        contribution.retain_compiled(manifest);
    }
    let catalog = validate_adapter_catalog(platform, &contribution, manifest)?;
    let declarations = contribution
        .operations
        .iter()
        .map(|operation| {
            (
                operation.operation.operation_key.clone(),
                operation.operation.clone(),
            )
        })
        .collect();
    Ok(WorkerAssembly {
        catalog,
        adapter: Arc::new(AssembledAdapter {
            adapter,
            declarations,
        }),
    })
}

/// The one adapter a Worker process serves, behind the operations its
/// catalog declares. Its Sessions are the adapter's own (`SessionStore`); the
/// common runtime's registry decides which of them exist in this epoch.
struct AssembledAdapter {
    adapter: Arc<dyn DefaultFormatAdapter>,
    declarations: BTreeMap<String, OperationDeclarationV1>,
}

impl AssembledAdapter {
    fn declaration(&self, operation_key: &str) -> Result<&OperationDeclarationV1, AdapterFailure> {
        self.declarations
            .get(operation_key)
            .ok_or_else(|| AdapterFailure::new("unknownOperation", "operation"))
    }
}

impl FormatWorkerAdapter for AssembledAdapter {
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let declaration = self.declaration(&job.operation_key)?;
        if declaration.class == OperationClassV1::EngineExecution {
            return crate::query_engine::execute_query_job(
                self.adapter.as_ref(),
                declaration,
                job,
                context,
            );
        }
        self.adapter.execute(job, context)
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.declaration(&request.operation_key)?;
        self.adapter.project_retained(request)
    }

    fn release_session(&self, session_id: &str) {
        self.adapter.release_session(session_id);
    }

    fn release_owner(&self, owner: &OwnerReference) {
        self.adapter.release_owner(owner);
    }

    fn revoke_connection_revision(&self, connection_revision: &str) -> Result<(), AdapterFailure> {
        self.adapter.revoke_connection_revision(connection_revision)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[derive(Default)]
    struct CountingAdapter {
        released_sessions: AtomicUsize,
        released_owners: AtomicUsize,
        revocations: AtomicUsize,
    }

    impl DefaultFormatAdapter for CountingAdapter {
        fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
            panic!("the test assembles its declarations directly")
        }

        fn execute(
            &self,
            _job: AdapterJob,
            _context: JobExecutionContext,
        ) -> Result<AdapterResult, AdapterFailure> {
            panic!("the test executes nothing")
        }

        fn release_session(&self, _session_id: &str) {
            self.released_sessions.fetch_add(1, Ordering::Relaxed);
        }

        fn release_owner(&self, _owner: &OwnerReference) {
            self.released_owners.fetch_add(1, Ordering::Relaxed);
        }

        fn revoke_connection_revision(&self, _revision: &str) -> Result<(), AdapterFailure> {
            self.revocations.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
    }

    fn declaration(key: &str) -> OperationDeclarationV1 {
        OperationDeclarationV1 {
            operation_key: key.into(),
            function_id: "first.preview".into(),
            class: OperationClassV1::LiveRead,
            max_request_bytes: 1024,
            max_response_bytes: 1024,
            cancellable: true,
            requires_execution_permit: false,
            required_authority: Vec::new(),
            opened_target_kind: None,
            query: None,
        }
    }

    #[test]
    fn the_one_adapter_serves_its_declared_operations_and_every_release() {
        let counting = Arc::new(CountingAdapter::default());
        let assembled = AssembledAdapter {
            adapter: counting.clone(),
            declarations: BTreeMap::from([(
                "first.preview.v1".to_owned(),
                declaration("first.preview.v1"),
            )]),
        };
        assert!(assembled.declaration("first.preview.v1").is_ok());
        assert_eq!(
            assembled.declaration("second.preview.v1").unwrap_err().code,
            "unknownOperation"
        );

        assembled.release_session("session-1");
        assembled.release_owner(&OwnerReference::default());
        assembled.revoke_connection_revision("revision-1").unwrap();
        assert_eq!(counting.released_sessions.load(Ordering::Relaxed), 1);
        assert_eq!(counting.released_owners.load(Ordering::Relaxed), 1);
        assert_eq!(counting.revocations.load(Ordering::Relaxed), 1);
    }
}
