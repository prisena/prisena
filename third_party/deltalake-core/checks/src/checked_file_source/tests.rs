//! Excluded actual-data tests. Log replay and DV decoding below deliberately
//! delegate trusted fixtures; the custom data reader never uses a raw factory.
use std::collections::HashMap;
use std::error::Error;
use std::sync::{Condvar, mpsc};
use std::time::Duration;

use arrow_array::{Array, Int32Array, Int64Array, StringArray};
use arrow_schema::Schema;
use datafusion::catalog::TableProvider;
use datafusion::common::tree_node::TreeNodeRecursion;
use datafusion::datasource::physical_plan::parquet::ParquetFileReaderFactory;
use datafusion::execution::memory_pool::{GreedyMemoryPool, MemoryPool};
use datafusion::execution::object_store::ObjectStoreUrl;
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::physical_expr::{expressions::Literal, projection::ProjectionExprs};
use datafusion::physical_plan::{ExecutionPlan, collect};
use datafusion::prelude::{SessionConfig, SessionContext};
use datafusion_datasource_parquet::metadata::DFParquetMetadata;
use delta_kernel::Engine;
use deltalake_core::delta_datafusion::{
    DeltaFileSource, DeltaFileSourceRequest, DeltaReadContext, DeltaScanExec,
    engine::DataFusionEngine,
};
use deltalake_core::kernel::DeletionVectorDescriptor;
use futures::{TryStreamExt, future::BoxFuture};
use object_store::{ObjectMeta, ObjectStoreExt, memory::InMemory, path::Path as StorePath};
use parquet::arrow::ArrowWriter;
use parquet::basic::Compression;
use parquet::file::metadata::{PageIndexPolicy, ParquetMetaData};
use parquet::file::properties::WriterProperties;
use prisena_delta_plugin_route_spike::{ReadOnlyAuditStore, fixtures::verified_official_fixtures};
use serde_json::{Value, json};
use url::Url;

use super::*;

type TestResult<T = ()> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Copy, Debug, Default)]
enum Choice {
    #[default]
    Checked,
    Ranges,
    Error,
    WrongRoles,
    Preprojected,
    Filtered,
    Repartitioned,
}

// Test-only scheduling gate in the real DeltaReadContext execution hook.
// It pauses an otherwise valid complete plan before any child can open a file.
#[derive(Debug)]
struct ExecutionGate {
    entered: mpsc::SyncSender<()>,
    released: Mutex<bool>,
    resume: Condvar,
}

impl ExecutionGate {
    fn wait(&self) -> Result<()> {
        self.entered.try_send(()).map_err(|error| {
            DataFusionError::Execution(format!("execution gate signal failed: {error}"))
        })?;
        let released = self.released.lock().unwrap();
        let (released, timeout) = self
            .resume
            .wait_timeout_while(released, Duration::from_secs(10), |released| !*released)
            .unwrap();
        if timeout.timed_out() && !*released {
            return Err(DataFusionError::Execution(
                "execution gate timed out".to_owned(),
            ));
        }
        Ok(())
    }

    fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.resume.notify_all();
    }
}

struct ExecutionRelease(Arc<ExecutionGate>);

impl Drop for ExecutionRelease {
    fn drop(&mut self) {
        self.0.release();
    }
}

#[derive(Debug)]
struct CheckpointFault {
    at: usize,
    error: Weak<DataFusionError>,
}

#[derive(Debug)]
struct Context {
    scope: Arc<Scope>,
    store: Arc<ReadOnlyAuditStore>,
    choice: Choice,
    old_factory_calls: AtomicUsize,
    choice_calls: AtomicUsize,
    execution_gate: Option<Arc<ExecutionGate>>,
    actual_handoff: Option<Arc<ActualHandoff>>,
    rebuild_refusal: Mutex<Option<Arc<DataFusionError>>>,
    rebuild_calls: AtomicUsize,
    checkpoints: AtomicUsize,
    checkpoint_failure: Mutex<Option<CheckpointFault>>,
}

impl DeltaReadContext for Context {
    fn checkpoint(&self) -> Result<()> {
        self.scope.checkpoint()?;
        let current = self.checkpoints.fetch_add(1, Ordering::AcqRel);
        if let Some(fault) = self.checkpoint_failure.lock().unwrap().as_ref()
            && fault.at == current
        {
            let error = fault
                .error
                .upgrade()
                .expect("the test caller keeps its actual injection alive until receipt");
            return Err(DataFusionError::Shared(error));
        }
        Ok(())
    }

    fn validate_execution(&self, context: &TaskContext) -> Result<()> {
        match &self.actual_handoff {
            Some(handoff) => {
                self.scope.checkpoint()?;
                handoff.validate(context)?;
            }
            None => self.scope.validate_execution(context)?,
        }
        if let Some(gate) = &self.execution_gate {
            gate.wait()?;
        }
        Ok(())
    }

    fn bind_execution_task(&self, actual: &Arc<TaskContext>) -> Result<()> {
        match &self.actual_handoff {
            Some(handoff) => handoff.bind(actual),
            None => Ok(()),
        }
    }

    fn before_plan_rebuild(
        &self,
        _: &DeltaScanExec,
        _: &Arc<dyn ExecutionPlan>,
        _: bool,
    ) -> Result<()> {
        self.rebuild_calls.fetch_add(1, Ordering::AcqRel);
        match self.rebuild_refusal.lock().unwrap().as_ref() {
            Some(error) => Err(DataFusionError::Shared(error.clone())),
            None => Ok(()),
        }
    }

    fn kernel_engine(&self, session: &dyn Session) -> Result<Arc<dyn Engine>> {
        // Bind the actual scan Session even when the active-file inventory is
        // empty and core correctly builds no FileSource. Metadata remains
        // trusted delegation, without a checked JSON/kernel claim.
        match &self.actual_handoff {
            Some(handoff) => handoff.validate_session(session)?,
            None => {
                self.scope.bind_execution(session.task_ctx())?;
            }
        }
        Ok(DataFusionEngine::new_from_session(session))
    }

    fn parquet_reader_factory(
        &self,
        _session: &dyn Session,
        _store: &ObjectStoreUrl,
    ) -> Result<Arc<dyn ParquetFileReaderFactory>> {
        self.old_factory_calls.fetch_add(1, Ordering::AcqRel);
        Err(unsupported(
            "raw factory must never run for a custom data source",
        ))
    }

    fn file_source(
        &self,
        session: &dyn Session,
        request: DeltaFileSourceRequest<'_>,
    ) -> Result<DeltaFileSource> {
        self.checkpoint()?;
        self.choice_calls.fetch_add(1, Ordering::AcqRel);
        if request.store_url != &ObjectStoreUrl::parse("memory:///")? {
            return Err(unsupported("foreign physical store"));
        }
        if matches!(self.choice, Choice::Error) {
            return Err(DataFusionError::Plan(
                "checked custom choice failed".to_owned(),
            ));
        }
        let mut source = CheckedFileSource::with_handoff(
            request.table_schema.clone(),
            Arc::clone(&self.scope),
            session,
            self.actual_handoff.clone(),
        )?;
        if matches!(self.choice, Choice::Ranges) {
            source.mode = ReadMode::Ranges;
        }
        let source: Arc<dyn FileSource> = Arc::new(source);
        let source = match self.choice {
            Choice::Checked | Choice::Ranges => source,
            _ => Arc::new(InvalidSource::new(source, self.choice)),
        };
        Ok(DeltaFileSource::FileSource(source))
    }

    fn deletion_vector_metadata<'a>(
        &'a self,
        _session: &'a dyn Session,
        store_url: &'a ObjectStoreUrl,
        object_meta: &'a ObjectMeta,
    ) -> BoxFuture<'a, Result<Arc<ParquetMetaData>>> {
        Box::pin(async move {
            if store_url != &ObjectStoreUrl::parse("memory:///")?
                || !self.scope.files.contains_key(object_meta.location.as_ref())
            {
                return Err(unsupported("unknown trusted DV-footer fixture"));
            }
            // A trusted footer routing control, not the future production
            // checked metadata/DV implementation.
            DFParquetMetadata::new(self.store.as_ref(), object_meta)
                .with_page_index_policy(Some(PageIndexPolicy::Skip))
                .fetch_metadata()
                .await
        })
    }

    fn admit_data_file(&self, file: &Url, declared_size: u64) -> Result<()> {
        if file.scheme() != "memory"
            || file.host_str().is_some()
            || file.query().is_some()
            || file.fragment().is_some()
        {
            return Err(unsupported("outside finite data inventory"));
        }
        let key = file.path().strip_prefix('/').unwrap_or("");
        if self
            .scope
            .files
            .get(key)
            .is_none_or(|bytes| bytes.len() as u64 != declared_size)
        {
            return Err(unsupported("unknown exact data inventory witness"));
        }
        Ok(())
    }

    fn admit_deletion_vector(&self, _file: &Url, _dv: &DeletionVectorDescriptor) -> Result<()> {
        // Existing immutable DV fixture only. This is not adversarial DV
        // framing/Roaring/mask resource admission.
        self.checkpoint()
    }
}

#[derive(Clone)]
struct InvalidSource {
    inner: Arc<dyn FileSource>,
    schema: TableSchema,
    projection: Option<ProjectionExprs>,
    filter: Option<Arc<dyn PhysicalExpr>>,
    repartitioned: bool,
}

impl InvalidSource {
    fn new(inner: Arc<dyn FileSource>, choice: Choice) -> Self {
        let schema = if matches!(choice, Choice::WrongRoles) {
            TableSchema::builder(Arc::clone(inner.table_schema().table_schema())).build()
        } else {
            inner.table_schema().clone()
        };
        let projection = matches!(choice, Choice::Preprojected)
            .then(|| ProjectionExprs::from_indices(&[0], schema.table_schema()));
        let filter = matches!(choice, Choice::Filtered).then(|| {
            Arc::new(Literal::new(ScalarValue::Boolean(Some(true)))) as Arc<dyn PhysicalExpr>
        });
        Self {
            inner,
            schema,
            projection,
            filter,
            repartitioned: matches!(choice, Choice::Repartitioned),
        }
    }
}

impl FileSource for InvalidSource {
    fn create_file_opener(
        &self,
        store: Arc<dyn ObjectStore>,
        config: &FileScanConfig,
        partition: usize,
    ) -> Result<Arc<dyn FileOpener>> {
        self.inner.create_file_opener(store, config, partition)
    }
    fn table_schema(&self) -> &TableSchema {
        &self.schema
    }
    fn with_batch_size(&self, _batch: usize) -> Arc<dyn FileSource> {
        Arc::new(self.clone())
    }
    fn filter(&self) -> Option<Arc<dyn PhysicalExpr>> {
        self.filter.clone()
    }
    fn projection(&self) -> Option<&ProjectionExprs> {
        self.projection.as_ref()
    }
    fn metrics(&self) -> &ExecutionPlanMetricsSet {
        self.inner.metrics()
    }
    fn file_type(&self) -> &str {
        "invalid-checked-source-control"
    }
    fn supports_repartitioning(&self) -> bool {
        self.repartitioned
    }
    fn apply_expressions(
        &self,
        _f: &mut dyn FnMut(&Arc<dyn PhysicalExpr>) -> Result<TreeNodeRecursion>,
    ) -> Result<TreeNodeRecursion> {
        Ok(TreeNodeRecursion::Continue)
    }
}

struct Opened {
    table: deltalake::DeltaTable,
    store: Arc<ReadOnlyAuditStore>,
    scope: Arc<Scope>,
}

impl Opened {
    fn context(&self, choice: Choice) -> Arc<Context> {
        Arc::new(Context {
            scope: Arc::clone(&self.scope),
            store: Arc::clone(&self.store),
            choice,
            old_factory_calls: AtomicUsize::new(0),
            choice_calls: AtomicUsize::new(0),
            execution_gate: None,
            actual_handoff: None,
            rebuild_refusal: Mutex::new(None),
            rebuild_calls: AtomicUsize::new(0),
            checkpoints: AtomicUsize::new(0),
            checkpoint_failure: Mutex::new(None),
        })
    }
}

fn log(actions: &[Value]) -> TestResult<Vec<u8>> {
    let mut bytes = actions
        .iter()
        .map(serde_json::to_string)
        .collect::<std::result::Result<Vec<_>, _>>()?
        .join("\n");
    bytes.push('\n');
    Ok(bytes.into_bytes())
}

fn metadata(fields: Vec<Value>, configuration: Value) -> Value {
    json!({"metaData": {
        "id":"a1a1a1a1-2222-4333-8444-555555555555",
        "format":{"provider":"parquet","options":{}},
        "schemaString":json!({"type":"struct","fields":fields}).to_string(),
        "partitionColumns":[], "configuration":configuration, "createdTime":1
    }})
}

fn delta_field(name: &str, kind: &str) -> Value {
    json!({"name":name,"type":kind,"nullable":true,"metadata":{}})
}

fn add(name: &str, bytes: usize, rows: usize) -> Value {
    json!({"add": {
        "path":name, "partitionValues":{}, "size":bytes,
        "modificationTime":1, "dataChange":true,
        "stats":json!({"numRecords":rows}).to_string()
    }})
}

fn write(batch: &RecordBatch) -> TestResult<Vec<u8>> {
    let properties = WriterProperties::builder()
        .set_compression(Compression::UNCOMPRESSED)
        .set_dictionary_enabled(false)
        .set_max_row_group_row_count(Some(2))
        .build();
    let mut writer = ArrowWriter::try_new(Vec::new(), batch.schema(), Some(properties))?;
    writer.write(batch)?;
    Ok(writer.into_inner()?)
}

fn integer_file(name: &str, start: i64, rows: usize) -> TestResult<Vec<u8>> {
    let batch = RecordBatch::try_new(
        Arc::new(Schema::new(vec![Field::new(name, DataType::Int64, false)])),
        vec![Arc::new(Int64Array::from_iter_values(
            start..start + rows as i64,
        ))],
    )?;
    write(&batch)
}

async fn open_seed(seed: BTreeMap<String, Vec<u8>>, version: u64) -> TestResult<Opened> {
    let mut files = BTreeMap::new();
    let store = Arc::new(InMemory::new());
    for (key, bytes) in seed {
        if key.ends_with(".parquet") && !key.starts_with("_delta_log/") {
            files.insert(key.clone(), Arc::<[u8]>::from(bytes.clone()));
        }
        store.put(&StorePath::from(key), bytes.into()).await?;
    }
    let store = Arc::new(ReadOnlyAuditStore::new(store));
    let location = Url::parse("memory:///")?;
    let table = deltalake::DeltaTableBuilder::from_url(location.clone())?
        .with_storage_backend(store.clone(), location)
        .with_version(version)
        .load()
        .await?;
    Ok(Opened {
        table,
        store,
        scope: Scope::new(files)?,
    })
}

async fn integers() -> TestResult<Opened> {
    let data = integer_file("value", 0, 6)?;
    let actions = vec![
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        metadata(vec![delta_field("value", "long")], json!({})),
        add("part.parquet", data.len(), 6),
    ];
    open_seed(
        BTreeMap::from([
            ("part.parquet".to_owned(), data),
            (
                "_delta_log/00000000000000000000.json".to_owned(),
                log(&actions)?,
            ),
        ]),
        0,
    )
    .await
}

fn session(opened: &Opened, pool: Option<Arc<dyn MemoryPool>>) -> TestResult<SessionContext> {
    let config = SessionConfig::new()
        .with_batch_size(1)
        .with_target_partitions(1)
        .set_bool(
            "datafusion.execution.parquet.schema_force_view_types",
            false,
        );
    let session = if let Some(pool) = pool {
        let runtime = RuntimeEnvBuilder::new()
            .with_memory_pool(pool)
            .build_arc()?;
        SessionContext::new_with_config_rt(config, runtime)
    } else {
        SessionContext::new_with_config(config)
    };
    opened.table.update_datafusion_session(&session.state())?;
    Ok(session)
}

async fn register(opened: &Opened, session: &SessionContext, context: Arc<Context>) -> TestResult {
    let provider = opened
        .table
        .table_provider()
        .with_session(Arc::new(session.state()))
        .with_read_context(context)
        .build()
        .await?;
    session.register_table("data", Arc::new(provider))?;
    Ok(())
}

fn delta(plan: &Arc<dyn ExecutionPlan>) -> Option<Arc<dyn ExecutionPlan>> {
    if plan.downcast_ref::<DeltaScanExec>().is_some() {
        return Some(Arc::clone(plan));
    }
    plan.children().into_iter().find_map(delta)
}

fn values(batches: &[RecordBatch]) -> Vec<i64> {
    batches
        .iter()
        .flat_map(|batch| match batch.column(0).data_type() {
            DataType::Int32 => batch
                .column(0)
                .as_any()
                .downcast_ref::<Int32Array>()
                .unwrap()
                .values()
                .iter()
                .map(|value| i64::from(*value))
                .collect::<Vec<_>>(),
            DataType::Int64 => batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .values()
                .to_vec(),
            other => panic!("unexpected integer assertion type: {other}"),
        })
        .collect()
}

#[tokio::test]
async fn actual_checked_rows_keep_the_official_plan_and_exact_metrics_arc() -> TestResult {
    actual_checked_rows_keep_the_official_plan_and_exact_metrics_arc_mode(Choice::Checked).await
}

#[tokio::test]
async fn range_actual_checked_rows_keep_the_official_plan_and_exact_metrics_arc() -> TestResult {
    actual_checked_rows_keep_the_official_plan_and_exact_metrics_arc_mode(Choice::Ranges).await
}

async fn actual_checked_rows_keep_the_official_plan_and_exact_metrics_arc_mode(
    choice: Choice,
) -> TestResult {
    let opened = integers().await?;
    let context = opened.context(choice);
    let session = session(&opened, None)?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let plan = session
        .sql("SELECT value FROM data")
        .await?
        .create_physical_plan()
        .await?;
    let node = delta(&plan).expect("actual official DeltaScanExec");
    let batches = collect(Arc::clone(&plan), session.task_ctx()).await?;
    assert_eq!(values(&batches), vec![0, 1, 2, 3, 4, 5]);
    assert!(Arc::ptr_eq(&node, &delta(&plan).unwrap()));
    assert_eq!(node.metrics().unwrap().output_rows(), Some(6));
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    assert_eq!(opened.scope.constructed.load(Ordering::Acquire), 1);
    assert_eq!(opened.scope.observed_rows.load(Ordering::Acquire), 6);
    Ok(())
}

#[tokio::test]
async fn residual_filter_precedes_limit_on_the_custom_source() -> TestResult {
    residual_filter_precedes_limit_on_the_custom_source_mode(Choice::Checked).await
}

#[tokio::test]
async fn range_residual_filter_precedes_limit_on_the_custom_source() -> TestResult {
    residual_filter_precedes_limit_on_the_custom_source_mode(Choice::Ranges).await
}

async fn residual_filter_precedes_limit_on_the_custom_source_mode(choice: Choice) -> TestResult {
    let opened = integers().await?;
    let context = opened.context(choice);
    let session = session(&opened, None)?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let batches = session
        .sql("SELECT value FROM data WHERE value >= 4 LIMIT 1")
        .await?
        .collect()
        .await?;
    assert_eq!(values(&batches), vec![4]);
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    opened.scope.drain().await?;
    Ok(())
}

#[tokio::test]
async fn empty_count_projection_still_reads_checked_physical_rows() -> TestResult {
    empty_count_projection_still_reads_checked_physical_rows_mode(Choice::Checked).await
}

#[tokio::test]
async fn range_empty_count_projection_still_reads_checked_physical_rows() -> TestResult {
    empty_count_projection_still_reads_checked_physical_rows_mode(Choice::Ranges).await
}

async fn empty_count_projection_still_reads_checked_physical_rows_mode(
    choice: Choice,
) -> TestResult {
    let opened = integers().await?;
    let context = opened.context(choice);
    let session = session(&opened, None)?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let plan = session
        .sql("SELECT COUNT(*) FROM data")
        .await?
        .create_physical_plan()
        .await?;
    assert!(delta(&plan).is_some());
    let result = collect(plan, session.task_ctx()).await?;
    assert_eq!(values(&result), vec![6]);
    assert_eq!(opened.scope.observed_rows.load(Ordering::Acquire), 6);
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    Ok(())
}

#[tokio::test]
async fn repeated_scans_build_fresh_checked_cursors() -> TestResult {
    repeated_scans_build_fresh_checked_cursors_mode(Choice::Checked).await
}

#[tokio::test]
async fn range_repeated_scans_build_fresh_checked_cursors() -> TestResult {
    repeated_scans_build_fresh_checked_cursors_mode(Choice::Ranges).await
}

async fn repeated_scans_build_fresh_checked_cursors_mode(choice: Choice) -> TestResult {
    let opened = integers().await?;
    let context = opened.context(choice);
    let session = session(&opened, None)?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let result = session
        .sql("SELECT COUNT(*) FROM data a JOIN data b ON a.value=b.value")
        .await?
        .collect()
        .await?;
    assert_eq!(values(&result), vec![6]);
    assert!(opened.scope.constructed.load(Ordering::Acquire) >= 2);
    assert!(opened.scope.observed_rows.load(Ordering::Acquire) >= 12);
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    Ok(())
}

#[tokio::test]
async fn source_contract_refusals_never_construct_a_default_reader() -> TestResult {
    for (choice, message) in [
        (Choice::Error, "checked custom choice failed"),
        (Choice::WrongRoles, "schema roles"),
        (Choice::Preprojected, "unprojected and unfiltered"),
        (Choice::Filtered, "unprojected and unfiltered"),
        (Choice::Repartitioned, "disable byte-range repartitioning"),
    ] {
        let opened = integers().await?;
        let context = opened.context(choice);
        let session = session(&opened, None)?;
        register(&opened, &session, Arc::clone(&context)).await?;
        let outcome = session.sql("SELECT value FROM data").await?.collect().await;
        let error = outcome.expect_err("invalid custom source must fail closed");
        assert!(error.to_string().contains(message), "{choice:?}: {error}");
        assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
        assert_eq!(opened.scope.constructed.load(Ordering::Acquire), 0);
    }
    Ok(())
}

#[tokio::test]
async fn physical_name_mapping_uses_the_checked_file_schema() -> TestResult {
    physical_name_mapping_uses_the_checked_file_schema_mode(Choice::Checked).await
}

#[tokio::test]
async fn range_physical_name_mapping_uses_the_checked_file_schema() -> TestResult {
    physical_name_mapping_uses_the_checked_file_schema_mode(Choice::Ranges).await
}

async fn physical_name_mapping_uses_the_checked_file_schema_mode(choice: Choice) -> TestResult {
    let field = Field::new("col-a", DataType::Int64, false).with_metadata(HashMap::from([(
        "PARQUET:field_id".to_owned(),
        "1".to_owned(),
    )]));
    let batch = RecordBatch::try_new(
        Arc::new(Schema::new(vec![field])),
        vec![Arc::new(Int64Array::from(vec![10, 20, 30]))],
    )?;
    let data = write(&batch)?;
    let logical = json!({"name":"value","type":"long","nullable":true,
        "metadata":{"delta.columnMapping.id":1,"delta.columnMapping.physicalName":"col-a"}});
    let actions = vec![
        json!({"protocol":{"minReaderVersion":2,"minWriterVersion":5}}),
        metadata(
            vec![logical],
            json!({"delta.columnMapping.mode":"name","delta.columnMapping.maxColumnId":"1"}),
        ),
        add("mapped.parquet", data.len(), 3),
    ];
    let opened = open_seed(
        BTreeMap::from([
            ("mapped.parquet".to_owned(), data),
            (
                "_delta_log/00000000000000000000.json".to_owned(),
                log(&actions)?,
            ),
        ]),
        0,
    )
    .await?;
    let context = opened.context(choice);
    let session = session(&opened, None)?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let batches = session
        .sql("SELECT value FROM data WHERE value >= 20 ORDER BY value")
        .await?
        .collect()
        .await?;
    assert_eq!(values(&batches), vec![20, 30]);
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    Ok(())
}

#[tokio::test]
async fn additive_nullable_fields_are_null_only_in_older_physical_files() -> TestResult {
    additive_nullable_fields_are_null_only_in_older_physical_files_mode(Choice::Checked).await
}

#[tokio::test]
async fn range_additive_nullable_fields_are_null_only_in_older_physical_files() -> TestResult {
    additive_nullable_fields_are_null_only_in_older_physical_files_mode(Choice::Ranges).await
}

async fn additive_nullable_fields_are_null_only_in_older_physical_files_mode(
    choice: Choice,
) -> TestResult {
    let old = integer_file("value", 0, 2)?;
    let batch = RecordBatch::try_new(
        Arc::new(Schema::new(vec![
            Field::new("value", DataType::Int64, false),
            Field::new("label", DataType::Utf8, true),
        ])),
        vec![
            Arc::new(Int64Array::from(vec![2, 3])),
            Arc::new(StringArray::from(vec!["two", "three"])),
        ],
    )?;
    let new = write(&batch)?;
    let log0 = log(&[
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        metadata(vec![delta_field("value", "long")], json!({})),
        add("old.parquet", old.len(), 2),
    ])?;
    let log1 = log(&[
        metadata(
            vec![delta_field("value", "long"), delta_field("label", "string")],
            json!({}),
        ),
        add("new.parquet", new.len(), 2),
    ])?;
    let opened = open_seed(
        BTreeMap::from([
            ("old.parquet".to_owned(), old),
            ("new.parquet".to_owned(), new),
            ("_delta_log/00000000000000000000.json".to_owned(), log0),
            ("_delta_log/00000000000000000001.json".to_owned(), log1),
        ]),
        1,
    )
    .await?;
    let opened = Opened {
        scope: Scope::with_evolution(
            opened.scope.files.clone(),
            BTreeMap::from([(
                "old.parquet".to_owned(),
                Arc::new(BTreeSet::from(["label".to_owned()])),
            )]),
        )?,
        ..opened
    };
    let context = opened.context(choice);
    let session = session(&opened, None)?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let batches = session
        .sql("SELECT value,label FROM data ORDER BY value")
        .await?
        .collect()
        .await?;
    assert_eq!(values(&batches), vec![0, 1, 2, 3]);
    let labels: Vec<Option<String>> = batches
        .iter()
        .flat_map(|batch| {
            let column = batch
                .column(1)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            column
                .iter()
                .map(|v| v.map(str::to_owned))
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(
        labels,
        vec![None, None, Some("two".to_owned()), Some("three".to_owned())]
    );
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    Ok(())
}

#[tokio::test]
async fn real_dv_applies_global_positions_across_checked_row_groups() -> TestResult {
    real_dv_applies_global_positions_across_checked_row_groups_mode(Choice::Checked).await
}

#[tokio::test]
async fn range_real_dv_applies_global_positions_across_checked_row_groups() -> TestResult {
    real_dv_applies_global_positions_across_checked_row_groups_mode(Choice::Ranges).await
}

async fn real_dv_applies_global_positions_across_checked_row_groups_mode(
    choice: Choice,
) -> TestResult {
    // The immutable table declares Delta `integer` (Int32). Keep its exact
    // physical type while changing only row-group layout, with DV bytes intact.
    let replacement = write(&RecordBatch::try_new(
        Arc::new(Schema::new(vec![Field::new(
            "value",
            DataType::Int32,
            false,
        )])),
        vec![Arc::new(Int32Array::from_iter_values(0..10))],
    )?)?;
    let original = verified_official_fixtures()?;
    let prefix = "table-with-dv-small/";
    let mut seed = BTreeMap::new();
    let mut data_count = 0;
    for (path, mut bytes) in original {
        let Some(relative) = path.strip_prefix(prefix) else {
            continue;
        };
        if relative.ends_with(".parquet") && !relative.starts_with("_delta_log/") {
            bytes = replacement.clone();
            data_count += 1;
        } else if relative.ends_with(".json") {
            let mut lines = Vec::new();
            for line in std::str::from_utf8(&bytes)?.lines() {
                let mut action: Value = serde_json::from_str(line)?;
                if let Some(add) = action.get_mut("add").and_then(Value::as_object_mut) {
                    add.insert("size".to_owned(), json!(replacement.len()));
                }
                lines.push(action);
            }
            bytes = log(&lines)?;
        }
        seed.insert(relative.to_owned(), bytes);
    }
    assert_eq!(
        data_count, 1,
        "one replaced data file; immutable DV bytes unchanged"
    );
    let opened = open_seed(seed, 1).await?;
    let context = opened.context(choice);
    let session = session(&opened, None)?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let batches = session
        .sql("SELECT value FROM data ORDER BY value")
        .await?
        .collect()
        .await?;
    assert_eq!(values(&batches), vec![1, 2, 3, 4, 5, 6, 7, 8]);
    let positions = opened.scope.checked_positions.lock().unwrap().clone();
    assert_eq!(positions, (0..10).collect::<Vec<_>>());
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    Ok(())
}

#[tokio::test]
async fn malformed_physical_bytes_refuse_before_any_checked_output() -> TestResult {
    let opened = integers().await?;
    let mut files = opened.scope.files.clone();
    let mut bytes = files["part.parquet"].to_vec();
    bytes[..4].copy_from_slice(b"BAD!");
    files.insert("part.parquet".to_owned(), Arc::from(bytes));
    let scope = Scope::new(files)?;
    let context = Arc::new(Context {
        scope: Arc::clone(&scope),
        store: Arc::clone(&opened.store),
        choice: Choice::Checked,
        old_factory_calls: AtomicUsize::new(0),
        choice_calls: AtomicUsize::new(0),
        execution_gate: None,
        actual_handoff: None,
        rebuild_refusal: Mutex::new(None),
        rebuild_calls: AtomicUsize::new(0),
        checkpoints: AtomicUsize::new(0),
        checkpoint_failure: Mutex::new(None),
    });
    let session = session(&opened, None)?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let error = session
        .sql("SELECT value FROM data")
        .await?
        .collect()
        .await
        .expect_err("bad PAR1 must refuse");
    assert!(error.to_string().contains("plain PAR1"));
    assert_eq!(scope.observed_rows.load(Ordering::Acquire), 0);
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    Ok(())
}

#[tokio::test]
async fn current_query_pool_refusal_precedes_the_checked_reader_factory() -> TestResult {
    current_query_pool_refusal_precedes_the_checked_reader_factory_mode(Choice::Checked).await
}

#[tokio::test]
async fn range_current_query_pool_refusal_precedes_the_checked_reader_factory() -> TestResult {
    current_query_pool_refusal_precedes_the_checked_reader_factory_mode(Choice::Ranges).await
}

async fn current_query_pool_refusal_precedes_the_checked_reader_factory_mode(
    choice: Choice,
) -> TestResult {
    let opened = integers().await?;
    let context = opened.context(choice);
    let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(WORKING_BYTES - 1));
    let session = session(&opened, Some(Arc::clone(&pool)))?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let error = session
        .sql("SELECT value FROM data")
        .await?
        .collect()
        .await
        .expect_err("prior working admission must fail");
    assert!(
        error.to_string().contains("Resources exhausted")
            || error.to_string().contains("BlockingSourceWorking"),
        "{error}"
    );
    assert_eq!(opened.scope.constructed.load(Ordering::Acquire), 0);
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    assert_eq!(pool.reserved(), 0);
    Ok(())
}

#[tokio::test]
async fn leased_buffers_keep_the_same_pool_charge_after_stream_and_producer_drain() -> TestResult {
    leased_buffers_keep_the_same_pool_charge_after_stream_and_producer_drain_mode(Choice::Checked)
        .await
}

#[tokio::test]
async fn range_leased_buffers_keep_the_same_pool_charge_after_stream_and_producer_drain()
-> TestResult {
    leased_buffers_keep_the_same_pool_charge_after_stream_and_producer_drain_mode(Choice::Ranges)
        .await
}

async fn leased_buffers_keep_the_same_pool_charge_after_stream_and_producer_drain_mode(
    choice: Choice,
) -> TestResult {
    let opened = integers().await?;
    let context = opened.context(choice);
    let scope = Arc::clone(&opened.scope);
    let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(2 * WORKING_BYTES));
    let session = session(&opened, Some(Arc::clone(&pool)))?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let plan = session
        .sql("SELECT value FROM data")
        .await?
        .create_physical_plan()
        .await?;
    let batches = collect(Arc::clone(&plan), session.task_ctx()).await?;
    let array_alias = Arc::clone(batches[0].column(0));
    scope.drain().await?;
    assert_eq!(values(&batches), vec![0, 1, 2, 3, 4, 5]);
    assert_eq!(
        pool.reserved(),
        WORKING_BYTES,
        "one prior charge is retained, not a second reservation"
    );
    drop(batches);
    drop(plan);
    drop(session);
    drop(context);
    drop(opened);
    assert_eq!(
        array_alias
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .values(),
        &[0],
        "a raw Arrow array alias remains readable after stream/producer drain"
    );
    assert_eq!(
        pool.reserved(),
        WORKING_BYTES,
        "the explicit current-Query Scope must outlive every raw array alias"
    );
    drop(array_alias);
    assert_eq!(
        pool.reserved(),
        WORKING_BYTES,
        "Scope still owns the leases"
    );
    drop(scope);
    assert_eq!(
        pool.reserved(),
        0,
        "last leased buffer owner releases the one charge"
    );
    Ok(())
}

#[tokio::test]
async fn unproved_physical_cast_is_an_error_instead_of_a_silent_conversion() -> TestResult {
    let batch = RecordBatch::try_new(
        Arc::new(Schema::new(vec![Field::new(
            "value",
            DataType::Int32,
            false,
        )])),
        vec![Arc::new(Int32Array::from(vec![7, 8]))],
    )?;
    let data = write(&batch)?;
    let actions = vec![
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        metadata(vec![delta_field("value", "long")], json!({})),
        add("part.parquet", data.len(), 2),
    ];
    let opened = open_seed(
        BTreeMap::from([
            ("part.parquet".to_owned(), data),
            (
                "_delta_log/00000000000000000000.json".to_owned(),
                log(&actions)?,
            ),
        ]),
        0,
    )
    .await?;
    let context = opened.context(Choice::Checked);
    let session = session(&opened, None)?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let error = session
        .sql("SELECT value FROM data")
        .await?
        .collect()
        .await
        .expect_err("Int32 to Int64 is not yet in this adapter's constructor proof");
    assert!(
        error.to_string().contains("unproven physical cast"),
        "{error}"
    );
    assert_eq!(opened.scope.observed_rows.load(Ordering::Acquire), 0);
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    Ok(())
}

#[tokio::test]
async fn view_coercion_refuses_before_opening_the_checked_reader() -> TestResult {
    let batch = RecordBatch::try_new(
        Arc::new(Schema::new(vec![Field::new("label", DataType::Utf8, true)])),
        vec![Arc::new(StringArray::from(vec!["safe", "fixture"]))],
    )?;
    let data = write(&batch)?;
    let actions = vec![
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        metadata(vec![delta_field("label", "string")], json!({})),
        add("part.parquet", data.len(), 2),
    ];
    let opened = open_seed(
        BTreeMap::from([
            ("part.parquet".to_owned(), data),
            (
                "_delta_log/00000000000000000000.json".to_owned(),
                log(&actions)?,
            ),
        ]),
        0,
    )
    .await?;
    let context = opened.context(Choice::Checked);
    let config = SessionConfig::new()
        .with_batch_size(1)
        .with_target_partitions(1)
        .set_bool("datafusion.execution.parquet.schema_force_view_types", true);
    let session = SessionContext::new_with_config(config);
    opened.table.update_datafusion_session(&session.state())?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let error = session
        .sql("SELECT label FROM data")
        .await?
        .collect()
        .await
        .expect_err("views need a separate allocation/mapping proof");
    assert!(
        error.to_string().contains("view, nested or extension"),
        "{error}"
    );
    assert_eq!(opened.scope.constructed.load(Ordering::Acquire), 0);
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    Ok(())
}

#[tokio::test]
async fn nullable_absence_without_an_admitted_evolution_rule_is_an_error() -> TestResult {
    let data = integer_file("value", 0, 2)?;
    let actions = vec![
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        metadata(
            vec![delta_field("value", "long"), delta_field("label", "string")],
            json!({}),
        ),
        add("part.parquet", data.len(), 2),
    ];
    let opened = open_seed(
        BTreeMap::from([
            ("part.parquet".to_owned(), data),
            (
                "_delta_log/00000000000000000000.json".to_owned(),
                log(&actions)?,
            ),
        ]),
        0,
    )
    .await?;
    let context = opened.context(Choice::Checked);
    let session = session(&opened, None)?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let error = session
        .sql("SELECT value,label FROM data")
        .await?
        .collect()
        .await
        .expect_err("nullable alone is not a file-specific evolution grant");
    assert!(
        error.to_string().contains("no admitted evolution rule"),
        "{error}"
    );
    assert_eq!(opened.scope.observed_rows.load(Ordering::Acquire), 0);
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    Ok(())
}

fn rebound_task(
    original: &TaskContext,
    session_id: String,
    config: SessionConfig,
    runtime: Arc<datafusion::execution::runtime_env::RuntimeEnv>,
) -> Arc<TaskContext> {
    Arc::new(TaskContext::new(
        original.task_id(),
        session_id,
        config,
        original.scalar_functions().clone(),
        original.higher_order_functions().clone(),
        original.aggregate_functions().clone(),
        original.window_functions().clone(),
        runtime,
    ))
}

#[tokio::test]
async fn actual_delta_plan_refuses_a_different_execution_resource_identity_before_reader_work()
-> TestResult {
    actual_delta_plan_refuses_a_different_execution_resource_identity_before_reader_work_mode(
        Choice::Checked,
    )
    .await
}

#[tokio::test]
async fn range_actual_delta_plan_refuses_a_different_execution_resource_identity_before_reader_work()
-> TestResult {
    actual_delta_plan_refuses_a_different_execution_resource_identity_before_reader_work_mode(
        Choice::Ranges,
    )
    .await
}

async fn actual_delta_plan_refuses_a_different_execution_resource_identity_before_reader_work_mode(
    choice: Choice,
) -> TestResult {
    let opened = integers().await?;
    let context = opened.context(choice);
    let planning_pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(2 * WORKING_BYTES));
    let session = session(&opened, Some(Arc::clone(&planning_pool)))?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let plan = session
        .sql("SELECT value FROM data")
        .await?
        .create_physical_plan()
        .await?;
    assert!(
        delta(&plan).is_some(),
        "collect the complete actual Delta plan"
    );
    let original = session.task_ctx();

    // Keep the Session ID and frozen settings equal so this first case
    // specifically exercises a different real runtime/MemoryPool.
    let foreign_pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(1));
    let foreign_runtime = RuntimeEnvBuilder::new()
        .with_memory_pool(Arc::clone(&foreign_pool))
        .build_arc()?;
    let foreign = rebound_task(
        original.as_ref(),
        original.session_id(),
        original.session_config().clone(),
        foreign_runtime,
    );
    let other_runtime_same_pool = RuntimeEnvBuilder::new()
        .with_memory_pool(Arc::clone(&planning_pool))
        .build_arc()?;
    let same_pool_foreign_runtime = rebound_task(
        original.as_ref(),
        original.session_id(),
        original.session_config().clone(),
        other_runtime_same_pool,
    );
    let changed_settings = rebound_task(
        original.as_ref(),
        original.session_id(),
        original.session_config().clone().with_batch_size(2),
        original.runtime_env(),
    );
    let changed_session = rebound_task(
        original.as_ref(),
        format!("{}-other-query", original.session_id()),
        original.session_config().clone(),
        original.runtime_env(),
    );
    for (label, task) in [
        ("different runtime and pool", foreign),
        (
            "different runtime with the same pool",
            same_pool_foreign_runtime,
        ),
        ("changed frozen settings", changed_settings),
        ("different Session ID", changed_session),
    ] {
        let error = collect(Arc::clone(&plan), task)
            .await
            .expect_err("a complete Delta plan must reject a foreign execution context");
        assert!(
            error.to_string().contains("frozen Query binding"),
            "{label}: {error}"
        );
        assert_eq!(
            opened.scope.constructed.load(Ordering::Acquire),
            0,
            "{label}"
        );
        assert_eq!(
            context.old_factory_calls.load(Ordering::Acquire),
            0,
            "{label}"
        );
        assert_eq!(
            planning_pool.reserved(),
            0,
            "{label}: planning pool must stay uncharged"
        );
        assert_eq!(
            foreign_pool.reserved(),
            0,
            "{label}: execution pool must stay uncharged"
        );
    }

    // Reusing this one Query Scope for planning in another Session is also
    // refused, before a different source can cache another TaskContext.
    let other = SessionContext::new_with_config(
        SessionConfig::new()
            .with_batch_size(1)
            .with_target_partitions(1)
            .set_bool(
                "datafusion.execution.parquet.schema_force_view_types",
                false,
            ),
    );
    let error = match CheckedFileSource::new(
        plan_schema_for_scope(&opened.scope)?,
        Arc::clone(&opened.scope),
        &other.state(),
    ) {
        Ok(_) => panic!("one current-Query Scope cannot be rebound to another Session"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("frozen Query binding"));
    assert_eq!(planning_pool.reserved(), 0);
    assert_eq!(foreign_pool.reserved(), 0);
    Ok(())
}

fn plan_schema_for_scope(scope: &Scope) -> Result<TableSchema> {
    // The binding check is independent of schema; reuse a supported full-role
    // fixture schema without executing or opening a new file.
    scope.checkpoint()?;
    let file_id = Arc::new(Field::new(
        "__delta_rs_file_id__",
        DataType::Dictionary(Box::new(DataType::UInt16), Box::new(DataType::Utf8)),
        false,
    ));
    Ok(TableSchema::builder(Arc::new(Schema::new(vec![Field::new(
        "value",
        DataType::Int64,
        true,
    )])))
    .with_table_partition_cols(vec![file_id])
    .build())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn scope_drain_seals_concurrent_and_late_complete_delta_plan_execution() -> TestResult {
    scope_drain_seals_concurrent_and_late_complete_delta_plan_execution_mode(Choice::Checked).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn range_scope_drain_seals_concurrent_and_late_complete_delta_plan_execution() -> TestResult {
    scope_drain_seals_concurrent_and_late_complete_delta_plan_execution_mode(Choice::Ranges).await
}

async fn scope_drain_seals_concurrent_and_late_complete_delta_plan_execution_mode(
    choice: Choice,
) -> TestResult {
    let opened = integers().await?;
    let mut context = opened.context(choice);
    let (entered, receive) = mpsc::sync_channel(1);
    let gate = Arc::new(ExecutionGate {
        entered,
        released: Mutex::new(false),
        resume: Condvar::new(),
    });
    Arc::get_mut(&mut context).unwrap().execution_gate = Some(Arc::clone(&gate));
    // Always release the synchronous test gate if an assertion or timeout fails.
    let release = ExecutionRelease(Arc::clone(&gate));
    let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(2 * WORKING_BYTES));
    let session = session(&opened, Some(Arc::clone(&pool)))?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let plan = session
        .sql("SELECT value FROM data")
        .await?
        .create_physical_plan()
        .await?;
    assert!(
        delta(&plan).is_some(),
        "execute the complete official Delta plan"
    );
    let schema = plan_schema_for_scope(&opened.scope)?;
    let concurrent_plan = Arc::clone(&plan);
    let task = session.task_ctx();
    let running = tokio::spawn(async move { collect(concurrent_plan, task).await });
    tokio::task::spawn_blocking(move || receive.recv_timeout(Duration::from_secs(10))).await??;

    // The complete plan already passed its binding check. Drain must also
    // close future file/source registration rather than only snapshot producers.
    opened.scope.drain().await?;
    assert_eq!(opened.scope.constructed.load(Ordering::Acquire), 0);
    assert_eq!(pool.reserved(), 0);
    gate.release();
    let error = running
        .await?
        .expect_err("drained scope must reject child work");
    assert!(
        error.to_string().contains("checked file scope closed"),
        "{error}"
    );
    assert_eq!(opened.scope.constructed.load(Ordering::Acquire), 0);
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    assert_eq!(pool.reserved(), 0, "no late prior working reservation");
    assert!(opened.scope.registrations.lock().unwrap().drains.is_empty());

    let error = collect(Arc::clone(&plan), session.task_ctx())
        .await
        .expect_err("later complete-plan execution remains refused");
    assert!(
        error.to_string().contains("checked file scope closed"),
        "{error}"
    );
    let error = match CheckedFileSource::new(schema, Arc::clone(&opened.scope), &session.state()) {
        Ok(_) => panic!("closed scope must refuse new source planning too"),
        Err(error) => error,
    };
    assert!(
        error.to_string().contains("checked file scope closed"),
        "{error}"
    );

    // A prior cancellation reason must not be rewritten to generic closing.
    opened.scope.cancelled.store(true, Ordering::Release);
    let error = collect(plan, session.task_ctx())
        .await
        .expect_err("cancelled closed scope remains cancelled");
    assert!(
        error.to_string().contains("checked file scope cancelled"),
        "{error}"
    );
    assert_eq!(opened.scope.constructed.load(Ordering::Acquire), 0);
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    assert_eq!(pool.reserved(), 0);
    drop(release);
    Ok(())
}

#[tokio::test]
async fn empty_active_inventory_counts_zero_without_a_checked_reader_or_source_reservation()
-> TestResult {
    // Empty active-file inventory is ordinary Delta semantics. This does not
    // admit a Parquet file with an empty physical schema or footer-only rows.
    let actions = [
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        metadata(vec![delta_field("value", "long")], json!({})),
    ];
    let opened = open_seed(
        BTreeMap::from([(
            "_delta_log/00000000000000000000.json".to_owned(),
            log(&actions)?,
        )]),
        0,
    )
    .await?;
    assert!(opened.scope.files.is_empty());
    let context = opened.context(Choice::Checked);
    let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(2 * WORKING_BYTES));
    let session = session(&opened, Some(Arc::clone(&pool)))?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let plan = session
        .sql("SELECT COUNT(*) FROM data")
        .await?
        .create_physical_plan()
        .await?;
    assert!(
        delta(&plan).is_some(),
        "empty child keeps the official Delta wrapper"
    );
    let result = collect(plan, session.task_ctx()).await?;
    assert_eq!(values(&result), vec![0]);
    assert!(opened.scope.execution.lock().unwrap().is_some());
    assert_eq!(opened.scope.constructed.load(Ordering::Acquire), 0);
    assert_eq!(opened.scope.observed_rows.load(Ordering::Acquire), 0);
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    assert!(opened.scope.registrations.lock().unwrap().drains.is_empty());
    opened.scope.drain().await?;
    assert_eq!(pool.reserved(), 0);
    Ok(())
}

#[tokio::test]
async fn range_delivery_reports_only_actual_bounded_callback_bytes_and_drains_scratch() -> TestResult
{
    // The Scope's original immutable fixture storage was allocated by open_seed
    // before this Query. Callback counters describe the real range copies below;
    // they are not descriptor I/O, pruning or source discovery evidence.
    let opened = integers().await?;
    let delivery = Arc::clone(&opened.scope.range_delivery);
    let context = opened.context(Choice::Ranges);
    let session = session(&opened, None)?;
    register(&opened, &session, Arc::clone(&context)).await?;
    let plan = session
        .sql("SELECT value FROM data")
        .await?
        .create_physical_plan()
        .await?;
    assert!(delta(&plan).is_some());
    let batches = collect(plan, session.task_ctx()).await?;
    assert_eq!(values(&batches), vec![0, 1, 2, 3, 4, 5]);
    opened.scope.drain().await?;
    assert!(delivery.framing_and_footer_bytes.load(Ordering::Acquire) > 12);
    assert!(delivery.column_bytes.load(Ordering::Acquire) > 0);
    assert!(delivery.requests.load(Ordering::Acquire) > 3);
    assert!(delivery.largest_request.load(Ordering::Acquire) <= 64 * 1024);
    assert_eq!(delivery.live_callback_bytes.load(Ordering::Acquire), 0);
    assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
    Ok(())
}

#[tokio::test]
async fn actual_complete_delta_execution_lends_the_same_arc_to_the_checked_opener_and_releases_it()
-> TestResult {
    for choice in [Choice::Checked, Choice::Ranges] {
        let opened = integers().await?;
        let session = session(&opened, None)?;
        let actual = session.task_ctx();
        let weak = Arc::downgrade(&actual);
        let runtime = Arc::downgrade(&actual.runtime_env());
        let witness = ActualHandoff::new(&actual);
        let mut context = opened.context(choice);
        Arc::get_mut(&mut context).unwrap().actual_handoff = Some(Arc::clone(&witness));
        register(&opened, &session, Arc::clone(&context)).await?;
        let plan = session
            .sql("SELECT value FROM data")
            .await?
            .create_physical_plan()
            .await?;
        assert!(delta(&plan).is_some());
        assert!(
            opened.scope.execution.lock().unwrap().is_none(),
            "actual route does not retain a planning-created replacement task"
        );
        assert_eq!(witness.binds.load(Ordering::Acquire), 0);
        let stream = plan.execute(0, Arc::clone(&actual))?;
        assert_eq!(
            witness.binds.load(Ordering::Acquire),
            1,
            "real outer DeltaScanExec execution handoff"
        );
        drop(actual);
        assert!(
            weak.upgrade().is_some(),
            "the actual complete-plan stream owns the original task during deferred opens"
        );
        let batches = stream.try_collect::<Vec<_>>().await?;
        assert_eq!(values(&batches), vec![0, 1, 2, 3, 4, 5]);
        assert!(!witness.opener_tasks.lock().unwrap().is_empty());
        for opener in witness.opener_tasks.lock().unwrap().iter() {
            assert!(
                Weak::ptr_eq(opener, &weak),
                "FileOpener must receive the same actual Arc allocation"
            );
        }
        opened.scope.drain().await?;
        assert!(
            weak.upgrade().is_none(),
            "task dies after outer stream and actual source work cleanup, while plan/metrics/arrays remain"
        );
        assert!(opened.scope.execution.lock().unwrap().is_none());
        assert_eq!(context.old_factory_calls.load(Ordering::Acquire), 0);
        drop(batches);
        drop(plan);
        drop(context);
        drop(session);
        drop(opened);
        assert!(
            runtime.upgrade().is_none(),
            "no task/runtime/provider cycle remains"
        );
    }
    Ok(())
}

#[tokio::test]
async fn same_resources_with_a_foreign_task_arc_refuse_before_actual_handoff_or_checked_work()
-> TestResult {
    let opened = integers().await?;
    let session = session(&opened, None)?;
    let actual = session.task_ctx();
    let foreign = session.task_ctx();
    assert!(!Arc::ptr_eq(&actual, &foreign));
    assert_eq!(actual.session_id(), foreign.session_id());
    assert!(Arc::ptr_eq(&actual.runtime_env(), &foreign.runtime_env()));
    assert!(Arc::ptr_eq(actual.memory_pool(), foreign.memory_pool()));
    assert!(Arc::ptr_eq(
        actual.session_config().options(),
        foreign.session_config().options()
    ));
    let witness = ActualHandoff::new(&actual);
    let mut context = opened.context(Choice::Ranges);
    Arc::get_mut(&mut context).unwrap().actual_handoff = Some(Arc::clone(&witness));
    register(&opened, &session, Arc::clone(&context)).await?;
    let plan = session
        .sql("SELECT value FROM data")
        .await?
        .create_physical_plan()
        .await?;
    let error = collect(Arc::clone(&plan), foreign)
        .await
        .expect_err("resource-equal replacement must not acquire the actual execution identity");
    assert!(error.to_string().contains("frozen Query binding"));
    assert_eq!(witness.binds.load(Ordering::Acquire), 0);
    assert!(witness.opener_tasks.lock().unwrap().is_empty());
    assert_eq!(opened.scope.constructed.load(Ordering::Acquire), 0);
    let batches = collect(plan, Arc::clone(&actual)).await?;
    assert_eq!(
        values(&batches),
        vec![0, 1, 2, 3, 4, 5],
        "original actual Arc still executes correctly after the refusal"
    );
    opened.scope.drain().await?;
    assert_eq!(witness.binds.load(Ordering::Acquire), 1);
    let weak = Arc::downgrade(&actual);
    drop(actual);
    assert!(weak.upgrade().is_none());
    Ok(())
}

#[tokio::test]
async fn self_join_and_repeated_jobs_handoff_each_actual_task_without_cross_job_capture()
-> TestResult {
    let mut opened = integers().await?;
    let session = session(&opened, None)?;
    let first = session.task_ctx();
    let second = session.task_ctx();
    assert!(!Arc::ptr_eq(&first, &second));
    for (index, actual) in [first, second].into_iter().enumerate() {
        if index != 0 {
            session.deregister_table("data")?;
            opened.scope = Scope::new(opened.scope.files.clone())?;
        }
        let weak = Arc::downgrade(&actual);
        let witness = ActualHandoff::new(&actual);
        let mut context = opened.context(Choice::Ranges);
        Arc::get_mut(&mut context).unwrap().actual_handoff = Some(Arc::clone(&witness));
        register(&opened, &session, Arc::clone(&context)).await?;
        let plan = session
            .sql("SELECT COUNT(*) FROM data a JOIN data b ON a.value=b.value")
            .await?
            .create_physical_plan()
            .await?;
        let batches = collect(plan, Arc::clone(&actual)).await?;
        assert_eq!(values(&batches), vec![6]);
        assert_eq!(
            witness.binds.load(Ordering::Acquire),
            2,
            "both complete Delta scans observe this Job's actual Arc"
        );
        assert_eq!(opened.scope.constructed.load(Ordering::Acquire), 2);
        assert_eq!(witness.opener_tasks.lock().unwrap().len(), 2);
        assert!(
            witness
                .opener_tasks
                .lock()
                .unwrap()
                .iter()
                .all(|task| Weak::ptr_eq(task, &weak))
        );
        opened.scope.drain().await?;
        drop(actual);
        assert!(
            weak.upgrade().is_none(),
            "neither provider nor source caches an actual task across Jobs"
        );
    }
    Ok(())
}

#[tokio::test]
async fn actual_task_is_released_after_checked_failure_and_unpolled_cancellation() -> TestResult {
    for malformed in [true, false] {
        let opened = integers().await?;
        let mut files = opened.scope.files.clone();
        if malformed {
            let mut bytes = files["part.parquet"].to_vec();
            bytes[..4].copy_from_slice(b"BAD!");
            files.insert("part.parquet".to_owned(), Arc::from(bytes));
        }
        let scope = Scope::new(files)?;
        let session = session(&opened, None)?;
        let actual = session.task_ctx();
        let weak = Arc::downgrade(&actual);
        let witness = ActualHandoff::new(&actual);
        let mut context = opened.context(Choice::Ranges);
        let editable = Arc::get_mut(&mut context).unwrap();
        editable.scope = Arc::clone(&scope);
        editable.actual_handoff = Some(Arc::clone(&witness));
        register(&opened, &session, Arc::clone(&context)).await?;
        let plan = session
            .sql("SELECT value FROM data")
            .await?
            .create_physical_plan()
            .await?;
        let stream = plan.execute(0, Arc::clone(&actual))?;
        assert_eq!(witness.binds.load(Ordering::Acquire), 1);
        drop(actual);
        assert!(weak.upgrade().is_some());
        if !malformed {
            scope.cancelled.store(true, Ordering::Release);
        }
        let error = stream
            .try_collect::<Vec<_>>()
            .await
            .expect_err("actual route must preserve a physical or cancellation failure");
        if !malformed {
            assert!(error.to_string().contains("checked file scope cancelled"));
        }
        // Source failure may be the producer's terminal reason. Drain still
        // waits all registered work before last-task lifetime is inspected.
        let _terminal_source_reason = scope.drain().await;
        assert!(
            weak.upgrade().is_none(),
            "no TaskContext is retained by the error, plan or closed source"
        );
        let late = session.task_ctx();
        let error = collect(plan, late)
            .await
            .expect_err("closed source cannot register late work");
        assert!(error.to_string().contains(if malformed {
            "checked file scope closed"
        } else {
            "checked file scope cancelled"
        }));
        assert_eq!(
            witness.binds.load(Ordering::Acquire),
            1,
            "closed checkpoint precedes another actual handoff"
        );
    }
    Ok(())
}

#[derive(Debug)]
struct OriginalRebuildFailure {
    cause: prisena_plugin_sdk::query_funding::FundingError,
    _owner: prisena_plugin_sdk::query_funding::QueryPlanningOwner,
}
impl std::fmt::Display for OriginalRebuildFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.cause, f)
    }
}
impl Error for OriginalRebuildFailure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.cause)
    }
}
#[tokio::test]
async fn actual_nodv_with_fetch_refusal_returns_none_without_erasing_the_original_owning_error()
-> TestResult {
    use prisena_plugin_sdk::query_funding::{FundingError, QueryPlanningOwner};
    let opened = integers().await?;
    let pool = Arc::new(GreedyMemoryPool::new(2 * 1024 * 1024));
    let session = session(&opened, Some(pool.clone()))?;
    let context = opened.context(Choice::Ranges);
    register(&opened, &session, context.clone()).await?;
    let plan = session
        .sql("SELECT value FROM data")
        .await?
        .create_physical_plan()
        .await?;
    let exec = delta(&plan).expect("actual complete DeltaScanExec");
    let owner = QueryPlanningOwner::admit(&session.task_ctx(), 64 * 1024)?;
    let cause = match owner.reserve(usize::MAX) {
        Err(cause) => cause,
        Ok(_) => panic!("impossible reservation must refuse"),
    };
    assert_eq!(cause, FundingError::Arithmetic);
    let failure = Arc::new(DataFusionError::External(Box::new(
        OriginalRebuildFailure {
            cause,
            _owner: owner.clone(),
        },
    )));
    *context.rebuild_refusal.lock().unwrap() = Some(failure.clone());
    let before = context.rebuild_calls.load(Ordering::Acquire);
    let (rebuilt, allocations) = crate::allocation_probe::calls(|| exec.with_fetch(Some(1)));
    assert!(
        rebuilt.is_none(),
        "ExecutionPlan Option API returns None for the real admission refusal"
    );
    assert_eq!(
        allocations, 0,
        "the actual generated DF child cannot deep-clone before the real callback refuses"
    );
    assert_eq!(
        context.rebuild_calls.load(Ordering::Acquire),
        before + 1,
        "the actual core callback runs before clone/allocation"
    );
    assert_eq!(
        opened.scope.constructed.load(Ordering::Acquire),
        0,
        "plan rebuild refuses before a physical opener"
    );
    let mut source: Option<&(dyn Error + 'static)> = Some(failure.as_ref());
    let mut found = false;
    while let Some(error) = source {
        if let Some(funding) = error.downcast_ref::<FundingError>() {
            assert_eq!(*funding, cause);
            found = true;
        }
        source = error.source();
    }
    assert!(found);
    opened.scope.drain().await?;
    drop(exec);
    drop(plan);
    drop(context);
    drop(owner);
    drop(session);
    drop(opened);
    assert_eq!(
        pool.reserved(),
        64 * 1024,
        "retained original cause, not its Display, owns the actual funding"
    );
    drop(failure);
    assert_eq!(pool.reserved(), 0);
    Ok(())
}

// Keep the stock ordinal sweep unchanged, and separately exercise the same
// real metadata adapter through an explicit selected-file scan. In selection
// resolution, for_each_selected_file awaits the metadata stream directly:
// Poll::Pending adds no ScanFileStream checkpoint before its Ready-item map.
// The first metadata-stream conversion therefore has a stable prefix rather
// than competing with a per-poll outer checkpoint. No production hook is added.
async fn actual_metadata_consumer_checkpoint_sites(select_exact_file: bool) -> TestResult<u8> {
    use prisena_plugin_sdk::query_funding::{FundingError, QueryPlanningOwner};
    let baseline = integers().await?;
    let scan_session = session(&baseline, None)?;
    let baseline_context = baseline.context(Choice::Ranges);
    let provider = baseline
        .table
        .table_provider()
        .with_session(Arc::new(scan_session.state()))
        .with_read_context(baseline_context.clone())
        .build()
        .await?;
    let provider = if select_exact_file {
        provider.with_file_paths(["part.parquet"])
    } else {
        provider
    };
    baseline_context.checkpoints.store(0, Ordering::Release);
    let scan = provider
        .scan(&scan_session.state(), None, &[], None)
        .await?;
    let checkpoints = baseline_context.checkpoints.load(Ordering::Acquire);
    assert!(checkpoints > 0);
    baseline.scope.drain().await?;
    drop(scan);
    drop(provider);
    drop(baseline_context);
    drop(scan_session);
    drop(baseline);
    let mut injected = 0;
    let mut crossed_metadata_boundary = false;
    let mut consumer_sites = 0u8;
    for at in 0..checkpoints {
        let opened = integers().await?;
        let pool = Arc::new(GreedyMemoryPool::new(2 * 1024 * 1024));
        let session = session(&opened, Some(pool.clone()))?;
        let context = opened.context(Choice::Ranges);
        let provider = opened
            .table
            .table_provider()
            .with_session(Arc::new(session.state()))
            .with_read_context(context.clone())
            .build()
            .await?;
        let provider = if select_exact_file {
            provider.with_file_paths(["part.parquet"])
        } else {
            provider
        };
        let owner = QueryPlanningOwner::admit(&session.task_ctx(), 64 * 1024)?;
        let failure = Arc::new(DataFusionError::External(Box::new(
            OriginalRebuildFailure {
                cause: FundingError::Capacity,
                _owner: owner.clone(),
            },
        )));
        context.checkpoints.store(0, Ordering::Release);
        let weak_fault = Arc::downgrade(&failure);
        // The injector is a Weak probe, not an additional owning alias hidden
        // in every still-cleaning metadata engine's Context. The real caller
        // holds failure until receipt; returned errors must own it themselves.
        *context.checkpoint_failure.lock().unwrap() = Some(CheckpointFault {
            at,
            error: Arc::downgrade(&failure),
        });
        let error = match provider.scan(&session.state(), None, &[], None).await {
            Err(error) => {
                injected += 1;
                error
            }
            Ok(plan) => {
                // Poll::Pending can add a checkpoint in the baseline and not
                // this independent execution. An unvisited ordinal is not an
                // injected failure. A reached error may NEVER become success.
                assert!(
                    context.checkpoints.load(Ordering::Acquire) <= at,
                    "a reached injected failure was swallowed"
                );
                assert!(delta(&plan).is_some());
                opened.scope.drain().await?;
                drop(plan);
                drop(failure);
                drop(owner);
                drop(provider);
                drop(context);
                drop(session);
                drop(opened);
                assert_eq!(weak_fault.strong_count(), 0);
                assert_eq!(
                    pool.reserved(),
                    0,
                    "the unvisited fault probe owns no retained credit"
                );
                break;
            }
        };
        // Static diagnostics distinguish the actual three production consumer
        // callsites without a public stage API. Original typed errors/credit
        // below remain independently checked; no runtime logic parses Debug.
        let observed = format!("{error:?}");
        for (marker, bit) in [
            ("site: \"metadata-stream-checkpoint\"", 1),
            ("site: \"scan-files-checkpoint\"", 2),
            ("site: \"scan-files-visitor\"", 4),
        ] {
            if observed.contains(marker) {
                consumer_sites |= bit;
            }
        }
        let mut source: Option<&(dyn Error + 'static)> = Some(&error);
        let mut found = false;
        while let Some(next) = source {
            if let Some(funding) = next.downcast_ref::<FundingError>() {
                assert_eq!(*funding, FundingError::Capacity);
                found = true;
            }
            if matches!(
                next.downcast_ref::<deltalake_core::DeltaTableError>(),
                Some(deltalake_core::DeltaTableError::GenericError { .. })
            ) {
                crossed_metadata_boundary = true;
            }
            source = next.source();
        }
        assert!(
            found,
            "metadata checkpoint {at} (select_exact_file={select_exact_file}) erased the original typed source: {error:?}"
        );
        opened.scope.drain().await?;
        drop(failure);
        drop(owner);
        drop(provider);
        drop(context);
        drop(session);
        drop(opened);
        assert_eq!(
            pool.reserved(),
            64 * 1024,
            "checkpoint {at}: only returned original failure owns P"
        );
        drop(error);
        // This assertion concerns the returned error's actual aliases, not
        // quiescence of the legacy trusted metadata producer. That producer
        // may still own Context; the injection slot itself owns no error/P.
        assert_eq!(
            weak_fault.strong_count(),
            0,
            "the returned-error test has no hidden owning injection alias"
        );
        assert_eq!(
            pool.reserved(),
            0,
            "checkpoint {at}: last original error alias releases P"
        );
    }
    assert!(injected > 0);
    assert!(
        crossed_metadata_boundary,
        "exercise the real DF-to-Delta consumer conversion, not only an early direct DF return"
    );
    Ok(consumer_sites)
}

#[tokio::test]
async fn every_actual_metadata_consumer_checkpoint_preserves_original_typed_error_and_payment()
-> TestResult {
    let mut consumer_sites = actual_metadata_consumer_checkpoint_sites(false).await?;
    let selected_file_sites = actual_metadata_consumer_checkpoint_sites(true).await?;
    assert_ne!(
        selected_file_sites & 1,
        0,
        "the actual selected-file metadata consumer must exercise its Ready-item checkpoint conversion"
    );
    consumer_sites |= selected_file_sites;
    assert_eq!(
        consumer_sites, 7,
        "each real metadata-stream, file-stream checkpoint and visitor context-error conversion must actually fire"
    );
    Ok(())
}
