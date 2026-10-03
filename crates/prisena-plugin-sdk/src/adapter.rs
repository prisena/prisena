//! The adapter a Worker process serves, and what a plugin hands the
//! runtime's Query service.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use datafusion::catalog::TableProvider;
use prisena_format_plugin_contract::PlatformIdentity;
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_worker_runtime::{
    AdapterCredential, AdapterFailure, AdapterJob, AdapterResult, AdapterSourceAuthority,
    JobExecutionContext, RetainedProjectionRequest,
};

use crate::catalog::AdapterContribution;

/// What the runtime hands an adapter to bind one Query to its Session: the
/// Job's owner Window, its delegated source authority and fresh credential,
/// and the Job context that gates every source read.
pub struct QueryTableRequest {
    pub window_id: String,
    pub source: Option<AdapterSourceAuthority>,
    pub credential: Option<AdapterCredential>,
    pub context: JobExecutionContext,
}

pub type GuardFuture<'a> = Pin<Box<dyn Future<Output = Result<(), AdapterFailure>> + Send + 'a>>;

/// The plugin's hold on the source reads of one Query.
pub trait QueryTableGuard: Send + Sync {
    /// Final format-native Revision validation after the plan fully drained.
    fn validate_after_execution(&self) -> GuardFuture<'_>;

    /// The source failure that explains an engine error, when the plugin
    /// recorded one; otherwise the given failure.
    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure;
}

/// A table whose rows come from retained memory and need no source guard.
pub struct UnguardedTable;

impl QueryTableGuard for UnguardedTable {
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async { Ok(()) })
    }

    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        AdapterFailure::new(code, subject)
    }
}

/// One Session registered as the Query table `data`.
pub struct QueryTable {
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
/// the Worker's non-shipping lifecycle adapter.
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
