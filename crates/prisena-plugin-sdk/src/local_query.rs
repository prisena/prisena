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
use crate::operation_scope::{checked_read_failure, with_local_file_session};
use crate::session_store::SessionStore;

/// An ordinary Query that has bound its Session's descriptor and passed read
/// admission for its actual Job.
pub struct LocalQueryScope {
    guard: LocalQueryGuard<LocalFileFence>,
}

impl LocalQueryScope {
    pub fn bind<S>(
        store: &SessionStore<S>,
        session_id: &str,
        request: QueryTableRequest<'_>,
        subject: &str,
        binding: impl FnOnce(&S) -> (&str, &LocalSource),
    ) -> Result<(Arc<S>, Self), AdapterFailure> {
        let (session, (), scope) =
            Self::bind_with(store, session_id, request, subject, binding, |_| Ok(()))?;
        Ok((session, scope))
    }

    /// Prepare retained facts such as the checked row schema after binding
    /// the Session and before admitting a new read.
    pub fn bind_with<S, T>(
        store: &SessionStore<S>,
        session_id: &str,
        request: QueryTableRequest<'_>,
        subject: &str,
        binding: impl FnOnce(&S) -> (&str, &LocalSource),
        prepare: impl FnOnce(&S) -> Result<T, AdapterFailure>,
    ) -> Result<(Arc<S>, T, Self), AdapterFailure> {
        let (session, (prepared, guard)) = with_local_file_session(
            store,
            session_id,
            Some(&request.window_id),
            request.source.as_ref(),
            subject,
            binding,
            |session, source| {
                let prepared = prepare(session)?;
                request.context.authorize_read_attempt()?;
                let guard = LocalQueryGuard::new(LocalFileFence {
                    source: source.clone(),
                    context: request.context,
                    checked_reader_failure: None,
                });
                Ok((prepared, guard))
            },
        )?;
        Ok((session, prepared, Self { guard }))
    }

    /// Clone the already admitted Job context for a format's checked decoder.
    pub fn reader_context(&self) -> JobExecutionContext {
        self.guard.fence.context.clone()
    }

    /// Finish only after a blocking reader's source-owning producers drop.
    /// The adapter classifies any drain invariant failure.
    pub fn with_drain(
        mut self,
        drain: SourceDrain,
        failure: fn(DataFusionError) -> AdapterFailure,
    ) -> Self {
        self.guard = self.guard.with_drain(drain, failure);
        self
    }

    /// Let a checked reader report its remembered failure after the current
    /// Revision and read admission have been checked.
    pub fn with_checked_reader_failure(
        mut self,
        failure: impl Fn() -> Option<AdapterFailure> + Send + Sync + 'static,
    ) -> Self {
        self.guard.fence.checked_reader_failure = Some(Box::new(failure));
        self
    }

    /// Bind the provider to the same file the guard will verify.
    pub fn table(
        self,
        provider: impl FnOnce(&LocalSource) -> Arc<dyn TableProvider>,
        source_revision: &str,
        revision_id: &str,
        binding_profile_id: &'static str,
    ) -> QueryTable {
        QueryTable {
            provider: provider(&self.guard.fence.source),
            metadata: Vec::new(),
            source_revision: source_revision.to_owned(),
            revision_id: revision_id.to_owned(),
            binding_profile_id,
            guard: Arc::new(self.guard),
        }
    }
}

/// The final fence and failure attribution for an already-bound local
/// source. Readers with per-delivery accounting keep those checks here.
pub trait LocalQuerySource: Send + Sync + 'static {
    fn finish(&self) -> Result<(), AdapterFailure>;
    fn source_failure(&self) -> Option<AdapterFailure>;
}

/// Final read verification shared by ordinary local sources. When a reader
/// uses blocking producers, finish after their drain.
pub struct LocalQueryGuard<S> {
    fence: S,
    drain: Option<Drain>,
}

impl<S: LocalQuerySource> LocalQueryGuard<S> {
    pub fn new(fence: S) -> Self {
        Self { fence, drain: None }
    }

    pub fn with_drain(
        mut self,
        drain: SourceDrain,
        failure: fn(DataFusionError) -> AdapterFailure,
    ) -> Self {
        self.drain = Some((drain, failure));
        self
    }
}

struct LocalFileFence {
    source: LocalSource,
    context: JobExecutionContext,
    checked_reader_failure: Option<Box<dyn Fn() -> Option<AdapterFailure> + Send + Sync>>,
}

type Drain = (SourceDrain, fn(DataFusionError) -> AdapterFailure);

impl<S: LocalQuerySource> QueryTableGuard for LocalQueryGuard<S> {
    fn request_stop(&self) {
        if let Some((drain, _)) = &self.drain {
            let _ = drain.request_close();
        }
    }

    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(finish_with_drain(self.drain.as_ref(), || {
            self.fence.finish()
        }))
    }

    fn source_failure(&self) -> Option<AdapterFailure> {
        self.fence.source_failure()
    }

    fn developer_detail_storage(&self) -> DeveloperDetailStorage {
        DeveloperDetailStorage::Owned
    }
}

impl LocalQuerySource for LocalFileFence {
    fn finish(&self) -> Result<(), AdapterFailure> {
        finish_local_read(&self.source, || self.context.admit_read_completion())
    }

    fn source_failure(&self) -> Option<AdapterFailure> {
        match &self.checked_reader_failure {
            Some(failure) => checked_read_failure(&self.source, &self.context).or_else(failure),
            None => self.source.ensure_unchanged().err(),
        }
    }
}

async fn finish_with_drain(
    drain: Option<&Drain>,
    finish: impl FnOnce() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    if let Some((drain, failure)) = drain {
        drain.close_and_wait().await.map_err(failure)?;
    }
    finish()
}

fn finish_local_read(
    source: &LocalSource,
    admit: impl FnOnce() -> Result<(), AdapterFailure>,
) -> Result<(), AdapterFailure> {
    admit()?;
    source.ensure_unchanged()
}

/// Serve a DataFusion file format's schema and scanner over one held file.
/// Every scan registers the same descriptor in its own Query runtime and
/// makes its own file source, including independent scan metrics.
pub fn local_file_table<F, T>(
    source: &LocalSource,
    schema: SchemaRef,
    file_source: F,
) -> Arc<dyn TableProvider>
where
    F: Fn(SchemaRef) -> T + Send + Sync + 'static,
    T: FileSource,
{
    Arc::new(LocalFileTable {
        source: source.clone(),
        schema,
        file_source,
    })
}

struct LocalFileTable<F> {
    source: LocalSource,
    schema: SchemaRef,
    file_source: F,
}

impl<F> fmt::Debug for LocalFileTable<F> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LocalFileTable")
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl<F, T> TableProvider for LocalFileTable<F>
where
    F: Fn(SchemaRef) -> T + Send + Sync + 'static,
    T: FileSource,
{
    fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema)
    }

    fn table_type(&self) -> TableType {
        TableType::Base
    }

    async fn scan(
        &self,
        state: &dyn Session,
        projection: Option<&[usize]>,
        _filters: &[Expr],
        limit: Option<usize>,
    ) -> DataFusionResult<Arc<dyn ExecutionPlan>> {
        let (store, file) = self.source.register_scan(state)?;
        let file_source = (self.file_source)(Arc::clone(&self.schema));
        let config = FileScanConfigBuilder::new(store, Arc::new(file_source))
            .with_file(file)
            .with_limit(limit)
            .with_projection_indices(projection.map(<[usize]>::to_vec))?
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
    use datafusion::physical_plan::collect;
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
        finish_with_drain(Some(&drain), || finish_local_read(&source, || Ok(())))
            .await
            .unwrap();

        std::fs::write(&path, b"id\n1\n2\n").unwrap();
        let canceled = finish_with_drain(Some(&drain), || {
            finish_local_read(&source, || Err(AdapterFailure::canceled()))
        })
        .await;
        assert_eq!(canceled.unwrap_err(), AdapterFailure::canceled());
        let changed = finish_with_drain(None, || finish_local_read(&source, || Ok(()))).await;
        assert_eq!(
            changed.unwrap_err(),
            AdapterFailure::new("sourceChanged", "revision")
        );
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[tokio::test]
    async fn local_file_table_scans_the_descriptor_with_independent_metrics() {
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
        let table = local_file_table(&source, schema, move |schema| {
            CsvSource::new(schema).with_csv_options(options.clone())
        });
        let replacement = path.with_file_name("replacement");
        std::fs::write(&replacement, b"id,name\n50,z\n").unwrap();
        std::fs::rename(replacement, &path).unwrap();

        let context = SessionContext::new();
        let state = context.state();
        let projection = vec![0];
        let limited = table
            .scan(&state, Some(&projection), &[], Some(1))
            .await
            .unwrap();
        let whole = table.scan(&state, None, &[], None).await.unwrap();
        let batches = collect(limited.clone(), context.task_ctx()).await.unwrap();
        assert_eq!(batches[0].num_rows(), 1);
        assert_eq!(batches[0].num_columns(), 1);
        let ids = batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        assert_eq!(ids.value(0), 1);
        assert_eq!(
            limited.metrics().and_then(|metrics| metrics.output_rows()),
            Some(1)
        );
        assert_eq!(
            whole.metrics().and_then(|metrics| metrics.output_rows()),
            None
        );

        collect(whole.clone(), context.task_ctx()).await.unwrap();
        assert_eq!(
            whole.metrics().and_then(|metrics| metrics.output_rows()),
            Some(2)
        );
        assert_eq!(
            limited.metrics().and_then(|metrics| metrics.output_rows()),
            Some(1)
        );
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
