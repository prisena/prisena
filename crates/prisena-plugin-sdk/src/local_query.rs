//! Ordinary single-file Query binding and a descriptor-backed DataFusion
//! file scan. Formats with funded sources supply their own binding and guard.

use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::catalog::{Session, TableProvider};
use datafusion::common::Result as DataFusionResult;
use datafusion::datasource::TableType;
use datafusion::datasource::physical_plan::{FileScanConfigBuilder, FileSource};
use datafusion::datasource::source::DataSourceExec;
use datafusion::error::DataFusionError;
use datafusion::logical_expr::Expr;
use datafusion::physical_plan::ExecutionPlan;
use prisena_format_worker_runtime::{AdapterFailure, DeveloperDetailStorage, JobExecutionContext};

use crate::adapter::{GuardFuture, QueryTable, QueryTableGuard, QueryTableRequest};
use crate::blocking_source::SourceDrain;
use crate::local_source::LocalSource;
use crate::operation_scope::bind_local_file_session;
use crate::session_store::SessionStore;

/// An ordinary Query that has bound its Session's descriptor and passed read
/// admission for its actual Job.
pub struct LocalQueryScope {
    guard: LocalQueryGuard,
}

impl LocalQueryScope {
    pub fn bind<S>(
        store: &SessionStore<S>,
        session_id: &str,
        request: QueryTableRequest<'_>,
        subject: &str,
        binding: impl Fn(&S) -> (&str, &LocalSource),
    ) -> Result<(Arc<S>, Self), AdapterFailure> {
        let session = bind_local_file_session(
            store,
            session_id,
            Some(&request.window_id),
            request.source.as_ref(),
            subject,
            &binding,
        )?;
        request.context.authorize_read_attempt()?;
        let (_, source) = binding(&session);
        let guard = LocalQueryGuard::new(source.clone(), request.context);
        Ok((session, Self { guard }))
    }

    /// Register only the Session's file as `data` under the declared profile.
    pub fn table(
        self,
        provider: Arc<dyn TableProvider>,
        source_revision: &str,
        revision_id: &str,
        binding_profile_id: &'static str,
    ) -> QueryTable {
        QueryTable {
            provider,
            metadata: Vec::new(),
            source_revision: source_revision.to_owned(),
            revision_id: revision_id.to_owned(),
            binding_profile_id,
            guard: Arc::new(self.guard),
        }
    }
}

/// Final read admission and Revision fence over an ordinary local file.
/// The shared executor maps engine failures at the engine's own Origin.
pub struct LocalQueryGuard {
    source: LocalSource,
    context: JobExecutionContext,
    drain: Option<Drain>,
}

type Drain = (SourceDrain, fn(DataFusionError) -> AdapterFailure);

impl LocalQueryGuard {
    pub fn new(source: LocalSource, context: JobExecutionContext) -> Self {
        Self {
            source,
            context,
            drain: None,
        }
    }

    /// Finish only after a blocking reader's source-owning producers drop.
    /// The adapter supplies its existing failure for a drain invariant error.
    pub fn with_drain(
        mut self,
        drain: SourceDrain,
        failure: fn(DataFusionError) -> AdapterFailure,
    ) -> Self {
        self.drain = Some((drain, failure));
        self
    }
}

impl QueryTableGuard for LocalQueryGuard {
    fn request_stop(&self) {
        if let Some((drain, _)) = &self.drain {
            let _ = drain.request_close();
        }
    }

    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(finish_local_query(
            &self.source,
            self.drain.as_ref(),
            || self.context.admit_read_completion(),
        ))
    }

    fn source_failure(&self) -> Option<AdapterFailure> {
        self.source.ensure_unchanged().err()
    }

    fn developer_detail_storage(&self) -> DeveloperDetailStorage {
        DeveloperDetailStorage::Owned
    }
}

async fn finish_local_query(
    source: &LocalSource,
    drain: Option<&Drain>,
    admit: impl FnOnce() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    if let Some((drain, failure)) = drain {
        drain.close_and_wait().await.map_err(failure)?;
    }
    admit()?;
    source.ensure_unchanged()
}

/// Serve a DataFusion file format's schema and scanner over one held file.
/// Every scan registers the same descriptor in its own Query runtime.
pub fn local_file_table(
    source: &LocalSource,
    file_source: impl FileSource + 'static,
) -> Arc<dyn TableProvider> {
    Arc::new(LocalFileTable {
        source: source.clone(),
        file_source: Arc::new(file_source),
    })
}

struct LocalFileTable {
    source: LocalSource,
    file_source: Arc<dyn FileSource>,
}

impl fmt::Debug for LocalFileTable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LocalFileTable")
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl TableProvider for LocalFileTable {
    fn schema(&self) -> SchemaRef {
        Arc::clone(self.file_source.table_schema().table_schema())
    }

    fn table_type(&self) -> TableType {
        TableType::Base
    }

    async fn scan(
        &self,
        state: &dyn Session,
        projection: Option<&Vec<usize>>,
        _filters: &[Expr],
        limit: Option<usize>,
    ) -> DataFusionResult<Arc<dyn ExecutionPlan>> {
        let (store, file) = self.source.register_scan(state)?;
        let config = FileScanConfigBuilder::new(store, Arc::clone(&self.file_source))
            .with_file(file)
            .with_limit(limit)
            .with_projection_indices(projection.cloned())?
            .build();
        Ok(DataSourceExec::from_data_source(config))
    }
}

#[cfg(test)]
mod tests {
    use datafusion::arrow::array::Int64Array;
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::config::CsvOptions;
    use datafusion::datasource::physical_plan::CsvSource;
    use datafusion::prelude::SessionContext;

    use super::*;
    use crate::blocking_source::blocking_source_table;
    use crate::local_source::tests::{observed, scratch};

    #[tokio::test]
    async fn final_local_fence_preserves_admission_or_revision_failure() {
        let path = scratch("local-query-fence", b"id\n1\n");
        let source = observed(&path);
        let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, false)]));
        let table =
            blocking_source_table(schema, 4096, |_, _| Ok(Box::new(std::iter::empty()))).unwrap();
        let drain: Drain = (table.drain, |_| {
            AdapterFailure::new("sourceDrainFailed", "query")
        });
        finish_local_query(&source, Some(&drain), || Ok(()))
            .await
            .unwrap();

        std::fs::write(&path, b"id\n1\n2\n").unwrap();
        let canceled =
            finish_local_query(&source, Some(&drain), || Err(AdapterFailure::canceled())).await;
        assert_eq!(canceled.unwrap_err(), AdapterFailure::canceled());
        let changed = finish_local_query(&source, None, || Ok(())).await;
        assert_eq!(
            changed.unwrap_err(),
            AdapterFailure::new("sourceChanged", "revision")
        );
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[tokio::test]
    async fn local_file_table_scans_the_descriptor_with_projection_and_limit() {
        let path = scratch("local-query-table", b"id,name\n1,a\n2,b\n");
        let source = observed(&path);
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int64, false),
            Field::new("name", DataType::Utf8, false),
        ]));
        let options = CsvOptions {
            has_header: Some(true),
            ..CsvOptions::default()
        };
        let table = local_file_table(&source, CsvSource::new(schema).with_csv_options(options));
        let replacement = path.with_file_name("replacement");
        std::fs::write(&replacement, b"id,name\n50,z\n").unwrap();
        std::fs::rename(replacement, &path).unwrap();

        let context = SessionContext::new();
        context.register_table("data", table).unwrap();
        let batches = context
            .sql("SELECT id FROM data LIMIT 1")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        assert_eq!(batches[0].num_rows(), 1);
        assert_eq!(batches[0].num_columns(), 1);
        let ids = batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        assert_eq!(ids.value(0), 1);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
