//! The adapter a Worker process serves, and what a plugin hands the
//! runtime's Query service.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::error::ArrowError;
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::catalog::{Session, TableProvider};
use datafusion::datasource::TableType;
use datafusion::datasource::memory::MemorySourceConfig;
use datafusion::logical_expr::Expr;
use datafusion::physical_plan::ExecutionPlan;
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

/// One more table a plugin registers beside `data` for its Session's Query:
/// metadata the Session retained, read with no source I/O, such as Parquet's
/// `row_groups`. Its name is a lowercase SQL identifier other than `data`
/// (`prisena_model::document::valid_query_table_name`); the executor refuses
/// a Query whose tables break that. The plugin's Open states the same tables
/// with [`crate::document_support::query_tables`].
pub struct MetadataTable {
    pub name: &'static str,
    pub provider: Arc<dyn TableProvider>,
}

/// A metadata table whose one batch is built from retained memory only when
/// a Query's plan scans it, so a Query that never names the table pays
/// nothing for it. The plan reads the batch in slices of the Query's batch
/// size, which share its buffers.
pub struct RetainedTable {
    schema: SchemaRef,
    build: Arc<dyn Fn() -> Result<RecordBatch, ArrowError> + Send + Sync>,
}

impl RetainedTable {
    pub fn new(
        schema: SchemaRef,
        build: impl Fn() -> Result<RecordBatch, ArrowError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            schema,
            build: Arc::new(build),
        }
    }
}

impl std::fmt::Debug for RetainedTable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RetainedTable")
            .field("schema", &self.schema)
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl TableProvider for RetainedTable {
    fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema)
    }

    fn table_type(&self) -> TableType {
        TableType::Base
    }

    async fn scan(
        &self,
        state: &dyn Session,
        projection: Option<&Vec<usize>>,
        _filters: &[Expr],
        _limit: Option<usize>,
    ) -> datafusion::error::Result<Arc<dyn ExecutionPlan>> {
        let batch = (self.build)()?;
        let size = state.config().batch_size().max(1);
        let slices = (0..batch.num_rows())
            .step_by(size)
            .map(|offset| batch.slice(offset, size.min(batch.num_rows() - offset)))
            .collect::<Vec<_>>();
        let plan: Arc<dyn ExecutionPlan> =
            MemorySourceConfig::try_new_exec(&[slices], self.schema(), projection.cloned())?;
        Ok(plan)
    }
}

/// One Session registered as the Query table `data`.
pub struct QueryTable {
    pub provider: Arc<dyn TableProvider>,
    /// The tables registered beside `data`, in the order the plugin states them.
    pub metadata: Vec<MetadataTable>,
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use datafusion::arrow::array::UInt64Array;
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::prelude::{SessionConfig, SessionContext};

    use super::*;
    use crate::plugin_support::current_thread_runtime;

    /// A Query that never names the table builds nothing; one that scans it
    /// builds the batch once and reads it in batch-size slices.
    #[test]
    fn a_retained_table_is_built_only_by_a_plan_that_scans_it() {
        let builds = Arc::new(AtomicUsize::new(0));
        let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::UInt64, false)]));
        let table = {
            let builds = Arc::clone(&builds);
            let schema = Arc::clone(&schema);
            RetainedTable::new(Arc::clone(&schema), move || {
                builds.fetch_add(1, Ordering::SeqCst);
                RecordBatch::try_new(
                    Arc::clone(&schema),
                    vec![Arc::new((0..10_u64).collect::<UInt64Array>())],
                )
            })
        };
        let context = SessionContext::new_with_config(SessionConfig::new().with_batch_size(4));
        context.register_table("numbers", Arc::new(table)).unwrap();
        current_thread_runtime("test").unwrap().block_on(async {
            context
                .sql("select 1")
                .await
                .unwrap()
                .collect()
                .await
                .unwrap();
            assert_eq!(builds.load(Ordering::SeqCst), 0);
            let batches = context
                .sql("select n from numbers")
                .await
                .unwrap()
                .collect()
                .await
                .unwrap();
            assert_eq!(builds.load(Ordering::SeqCst), 1);
            assert!(batches.iter().all(|batch| batch.num_rows() <= 4));
            assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 10);
        });
    }
}
