//! Read-path routing controls over bounded trusted fixtures.
//!
//! Delegation below deliberately uses the published decoders. It proves that
//! the seam is called, not that those decoders are admitted for arbitrary input.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::Duration;

use arrow_array::{Int64Array, RecordBatch};
use bytes::Bytes;
use datafusion::catalog::{Session, TableProvider};
use datafusion::common::{DataFusionError, Result as DfResult};
use datafusion::datasource::physical_plan::parquet::{
    DefaultParquetFileReaderFactory, ParquetFileReaderFactory,
};
use datafusion::execution::object_store::ObjectStoreUrl;
use datafusion::physical_plan::metrics::ExecutionPlanMetricsSet;
use datafusion::physical_plan::{ExecutionPlan, collect};
use datafusion::prelude::{SessionConfig, SessionContext};
use datafusion_datasource::PartitionedFile;
use datafusion_datasource_parquet::metadata::DFParquetMetadata;
use delta_kernel::schema::SchemaRef as KernelSchemaRef;
use delta_kernel::{
    DeltaResult, DeltaResultIterator, DeltaResultIteratorStatic, Engine, EngineData,
    EvaluationHandler, FileDataReadResultIterator, FileMeta, FileSize, FilteredEngineData,
    JsonHandler, ParquetFooter, ParquetHandler, PredicateRef, StorageHandler,
};
use deltalake::DeltaTable;
use deltalake_core::delta_datafusion::{
    DeltaReadContext, DeltaScanExec, DeltaScanNext, engine::DataFusionEngine,
};
use deltalake_core::kernel::DeletionVectorDescriptor;
use futures::future::BoxFuture;
use object_store::{ObjectMeta, ObjectStoreExt, memory::InMemory, path::Path};
use parquet::arrow::arrow_reader::ArrowReaderOptions;
use parquet::arrow::async_reader::AsyncFileReader;
use parquet::file::metadata::{PageIndexPolicy, ParquetMetaData};
use prisena_delta_plugin_route_spike::{ReadOnlyAuditStore, fixtures::verified_official_fixtures};
use serde_json::{Value, json};
use url::Url;

type TestResult<T = ()> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Refusal {
    #[default]
    None,
    Engine,
    Factory,
    DvFooter,
    DvAdmission,
    DataRead,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct SessionSeen {
    id: String,
    batch_size: usize,
    target_partitions: usize,
    pushdown_filters: bool,
}

impl SessionSeen {
    fn capture(session: &dyn Session) -> Self {
        Self {
            id: session.session_id().to_owned(),
            batch_size: session.config().batch_size(),
            target_partitions: session.config().target_partitions(),
            pushdown_filters: session.config_options().execution.parquet.pushdown_filters,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Event {
    Engine(SessionSeen),
    Json(Vec<String>),
    MetadataParquet(Vec<String>),
    Factory(SessionSeen, String),
    ReaderCreated(usize, String),
    ReaderDropped(usize),
    ReaderFault(usize),
    DataFile(String, u64),
    DvFooter(String),
    DvAdmission(String, DeletionVectorDescriptor),
}

type Events = Arc<Mutex<Vec<Event>>>;

fn record(events: &Events, event: Event) {
    events.lock().unwrap().push(event);
}

fn refused(surface: &str) -> DataFusionError {
    DataFusionError::Plan(format!("read-context fixture refused {surface}"))
}

#[derive(Debug)]
struct AdmissionGate {
    entered: mpsc::SyncSender<()>,
    released: Mutex<bool>,
    release_changed: Condvar,
}

impl AdmissionGate {
    fn wait(&self) {
        let _ = self.entered.try_send(());
        let mut released = self.released.lock().unwrap();
        while !*released {
            released = self.release_changed.wait(released).unwrap();
        }
    }

    fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.release_changed.notify_all();
    }
}

struct GateRelease(Arc<AdmissionGate>);

impl Drop for GateRelease {
    fn drop(&mut self) {
        self.0.release();
    }
}

#[derive(Debug)]
struct RoutingContext {
    store: Arc<ReadOnlyAuditStore>,
    allowed_keys: Arc<BTreeSet<String>>,
    source_sizes: Arc<BTreeMap<String, u64>>,
    events: Events,
    refusal: Refusal,
    cancelled: Arc<AtomicBool>,
    next_reader: Arc<AtomicUsize>,
    gate: Option<Arc<AdmissionGate>>,
    original_execution_dv: bool,
}

impl RoutingContext {
    fn new(opened: &Opened, refusal: Refusal) -> Self {
        Self {
            store: Arc::clone(&opened.store),
            allowed_keys: Arc::clone(&opened.allowed_keys),
            source_sizes: Arc::clone(&opened.source_sizes),
            events: Arc::new(Mutex::new(Vec::new())),
            refusal,
            cancelled: Arc::new(AtomicBool::new(false)),
            next_reader: Arc::new(AtomicUsize::new(0)),
            gate: None,
            original_execution_dv: false,
        }
    }

    fn assert_store(&self, store_url: &ObjectStoreUrl) -> DfResult<()> {
        if store_url != &ObjectStoreUrl::parse("memory:///")? {
            return Err(refused("unknown store identity"));
        }
        Ok(())
    }

    fn snapshot_events(&self) -> Vec<Event> {
        self.events.lock().unwrap().clone()
    }
}

impl DeltaReadContext for RoutingContext {
    fn deletion_vector_read_mode(
        &self,
    ) -> deltalake_core::delta_datafusion::DeltaDeletionVectorReadMode {
        if self.original_execution_dv {
            deltalake_core::delta_datafusion::DeltaDeletionVectorReadMode::OriginalExecution
        } else {
            deltalake_core::delta_datafusion::DeltaDeletionVectorReadMode::KernelPlanning
        }
    }
    fn input_batch_policy(&self) -> deltalake_core::delta_datafusion::DeltaInputBatchPolicy {
        if self.original_execution_dv {
            deltalake_core::delta_datafusion::DeltaInputBatchPolicy::PreserveOriginalBatches
        } else {
            deltalake_core::delta_datafusion::DeltaInputBatchPolicy::AllowRebatching
        }
    }
    fn checkpoint(&self) -> DfResult<()> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(refused("cancelled scope"));
        }
        Ok(())
    }

    fn admit_data_file(&self, file_url: &Url, declared_size: u64) -> DfResult<()> {
        record(
            &self.events,
            Event::DataFile(file_url.to_string(), declared_size),
        );
        if file_url.query().is_some() || file_url.fragment().is_some() {
            return Err(refused("data URL query or fragment"));
        }
        if file_url.scheme() != "memory" || file_url.host_str().is_some() {
            return Err(refused("outside finite data source"));
        }
        let key = file_url
            .path()
            .strip_prefix('/')
            .ok_or_else(|| refused("data relative identity"))?;
        if self.source_sizes.get(key) != Some(&declared_size) {
            return Err(refused("unknown declared data identity"));
        }
        Ok(())
    }

    fn kernel_engine(&self, session: &dyn Session) -> DfResult<Arc<dyn Engine>> {
        record(&self.events, Event::Engine(SessionSeen::capture(session)));
        if self.refusal == Refusal::Engine {
            return Err(refused("metadata engine"));
        }
        Ok(Arc::new(TracingEngine {
            inner: DataFusionEngine::new_from_session(session),
            events: Arc::clone(&self.events),
        }))
    }

    fn parquet_reader_factory(
        &self,
        session: &dyn Session,
        store_url: &ObjectStoreUrl,
    ) -> DfResult<Arc<dyn ParquetFileReaderFactory>> {
        self.assert_store(store_url)?;
        record(
            &self.events,
            Event::Factory(SessionSeen::capture(session), store_url.to_string()),
        );
        if self.refusal == Refusal::Factory {
            return Err(refused("data reader factory"));
        }
        Ok(Arc::new(TracingFactory {
            inner: DefaultParquetFileReaderFactory::new(self.store.clone()),
            allowed_keys: Arc::clone(&self.allowed_keys),
            events: Arc::clone(&self.events),
            next_reader: Arc::clone(&self.next_reader),
            fail_data_reads: self.refusal == Refusal::DataRead,
        }))
    }

    fn deletion_vector_metadata<'a>(
        &'a self,
        _session: &'a dyn Session,
        store_url: &'a ObjectStoreUrl,
        object_meta: &'a ObjectMeta,
    ) -> BoxFuture<'a, DfResult<Arc<ParquetMetaData>>> {
        Box::pin(async move {
            self.assert_store(store_url)?;
            record(
                &self.events,
                Event::DvFooter(object_meta.location.to_string()),
            );
            if self.refusal == Refusal::DvFooter {
                return Err(refused("DV physical footer"));
            }
            if !self.allowed_keys.contains(object_meta.location.as_ref()) {
                return Err(refused("unknown DV data file"));
            }
            // Trusted-fixture control only. Production must supply its checked
            // constructor rather than delegate this standard materializer.
            DFParquetMetadata::new(self.store.as_ref(), object_meta)
                .with_page_index_policy(Some(PageIndexPolicy::Skip))
                .fetch_metadata()
                .await
        })
    }

    fn admit_deletion_vector(
        &self,
        file_url: &Url,
        descriptor: &DeletionVectorDescriptor,
    ) -> DfResult<()> {
        record(
            &self.events,
            Event::DvAdmission(file_url.to_string(), descriptor.clone()),
        );
        if let Some(gate) = &self.gate {
            gate.wait();
            self.checkpoint()?;
        }
        if self.refusal == Refusal::DvAdmission {
            return Err(refused("DV descriptor before conversion"));
        }
        Ok(())
    }
}

struct TracingEngine {
    inner: Arc<dyn Engine>,
    events: Events,
}

impl Engine for TracingEngine {
    fn evaluation_handler(&self) -> Arc<dyn EvaluationHandler> {
        self.inner.evaluation_handler()
    }

    fn storage_handler(&self) -> Arc<dyn StorageHandler> {
        self.inner.storage_handler()
    }

    fn json_handler(&self) -> Arc<dyn JsonHandler> {
        Arc::new(TracingJson {
            inner: self.inner.json_handler(),
            events: Arc::clone(&self.events),
        })
    }

    fn parquet_handler(&self) -> Arc<dyn ParquetHandler> {
        Arc::new(TracingMetadataParquet {
            inner: self.inner.parquet_handler(),
            events: Arc::clone(&self.events),
        })
    }
}

struct TracingJson {
    inner: Arc<dyn JsonHandler>,
    events: Events,
}

impl JsonHandler for TracingJson {
    fn parse_json(
        &self,
        strings: Box<dyn EngineData>,
        schema: KernelSchemaRef,
    ) -> DeltaResult<Box<dyn EngineData>> {
        self.inner.parse_json(strings, schema)
    }

    fn read_json_files(
        &self,
        files: &[FileMeta],
        schema: KernelSchemaRef,
        predicate: Option<PredicateRef>,
    ) -> DeltaResult<FileDataReadResultIterator> {
        record(
            &self.events,
            Event::Json(files.iter().map(|file| file.location.to_string()).collect()),
        );
        self.inner.read_json_files(files, schema, predicate)
    }

    fn write_json_file(
        &self,
        _path: &Url,
        _data: DeltaResultIterator<'_, FilteredEngineData>,
        _overwrite: bool,
    ) -> DeltaResult<FileSize> {
        Err(delta_kernel::Error::generic("read-only routing fixture"))
    }
}

struct TracingMetadataParquet {
    inner: Arc<dyn ParquetHandler>,
    events: Events,
}

impl ParquetHandler for TracingMetadataParquet {
    fn read_parquet_files(
        &self,
        files: &[FileMeta],
        schema: KernelSchemaRef,
        predicate: Option<PredicateRef>,
    ) -> DeltaResult<FileDataReadResultIterator> {
        record(
            &self.events,
            Event::MetadataParquet(files.iter().map(|file| file.location.to_string()).collect()),
        );
        self.inner.read_parquet_files(files, schema, predicate)
    }

    fn write_parquet_file(
        &self,
        _location: Url,
        _data: DeltaResultIteratorStatic<Box<dyn EngineData>>,
    ) -> DeltaResult<()> {
        Err(delta_kernel::Error::generic("read-only routing fixture"))
    }

    fn read_parquet_footer(&self, file: &FileMeta) -> DeltaResult<ParquetFooter> {
        self.inner.read_parquet_footer(file)
    }
}

#[derive(Debug)]
struct TracingFactory {
    inner: DefaultParquetFileReaderFactory,
    allowed_keys: Arc<BTreeSet<String>>,
    events: Events,
    next_reader: Arc<AtomicUsize>,
    fail_data_reads: bool,
}

impl ParquetFileReaderFactory for TracingFactory {
    fn create_reader(
        &self,
        partition: usize,
        file: PartitionedFile,
        hint: Option<usize>,
        metrics: &ExecutionPlanMetricsSet,
    ) -> DfResult<Box<dyn AsyncFileReader + Send>> {
        let key = file.object_meta.location.to_string();
        if !self.allowed_keys.contains(&key) {
            return Err(refused("unknown data key"));
        }
        let inner = self.inner.create_reader(partition, file, hint, metrics)?;
        let id = self.next_reader.fetch_add(1, Ordering::Relaxed);
        record(&self.events, Event::ReaderCreated(id, key));
        Ok(Box::new(TracingReader {
            inner,
            id,
            events: Arc::clone(&self.events),
            fail_data_reads: self.fail_data_reads,
        }))
    }
}

struct TracingReader {
    inner: Box<dyn AsyncFileReader + Send>,
    id: usize,
    events: Events,
    fail_data_reads: bool,
}

impl Drop for TracingReader {
    fn drop(&mut self) {
        record(&self.events, Event::ReaderDropped(self.id));
    }
}

impl AsyncFileReader for TracingReader {
    fn get_bytes(&mut self, range: Range<u64>) -> BoxFuture<'_, parquet::errors::Result<Bytes>> {
        if self.fail_data_reads {
            record(&self.events, Event::ReaderFault(self.id));
            return Box::pin(async {
                Err(parquet::errors::ParquetError::General(
                    "read-context fixture data source failed".to_owned(),
                ))
            });
        }
        self.inner.get_bytes(range)
    }

    fn get_byte_ranges(
        &mut self,
        ranges: Vec<Range<u64>>,
    ) -> BoxFuture<'_, parquet::errors::Result<Vec<Bytes>>> {
        if self.fail_data_reads {
            record(&self.events, Event::ReaderFault(self.id));
            return Box::pin(async {
                Err(parquet::errors::ParquetError::General(
                    "read-context fixture data source failed".to_owned(),
                ))
            });
        }
        self.inner.get_byte_ranges(ranges)
    }

    fn get_metadata<'a>(
        &'a mut self,
        options: Option<&'a ArrowReaderOptions>,
    ) -> BoxFuture<'a, parquet::errors::Result<Arc<ParquetMetaData>>> {
        self.inner.get_metadata(options)
    }
}

#[derive(Clone, Copy, Debug, Default)]
enum Mutation {
    #[default]
    None,
    WrongPhysicalCount,
    ShortInlineDv,
    PresignedDataPath,
    FragmentDataPath,
    ForeignAbsoluteDataPath,
}

struct Opened {
    table: DeltaTable,
    store: Arc<ReadOnlyAuditStore>,
    allowed_keys: Arc<BTreeSet<String>>,
    source_sizes: Arc<BTreeMap<String, u64>>,
}

fn mutate(relative: &str, bytes: Vec<u8>, mutation: Mutation) -> TestResult<Vec<u8>> {
    if !relative.ends_with(".json") || relative.contains(".checkpoint.") {
        return Ok(bytes);
    }
    if matches!(mutation, Mutation::None) {
        return Ok(bytes);
    }
    let mut output = String::new();
    for line in std::str::from_utf8(&bytes)?.lines() {
        let mut action: Value = serde_json::from_str(line)?;
        if let Some(add) = action.get_mut("add").and_then(Value::as_object_mut) {
            match mutation {
                Mutation::None => {}
                Mutation::WrongPhysicalCount => {
                    let mut stats: Value =
                        serde_json::from_str(add.get("stats").and_then(Value::as_str).unwrap())?;
                    stats["numRecords"] = json!(9999);
                    add.insert("stats".to_owned(), Value::String(stats.to_string()));
                }
                Mutation::ShortInlineDv => {
                    if add.contains_key("deletionVector") {
                        add.insert(
                            "deletionVector".to_owned(),
                            json!({
                                "storageType":"i", "pathOrInlineDv":"",
                                "sizeInBytes":0, "cardinality":2
                            }),
                        );
                    }
                }
                Mutation::PresignedDataPath
                | Mutation::FragmentDataPath
                | Mutation::ForeignAbsoluteDataPath => {
                    let path = add.get("path").and_then(Value::as_str).unwrap();
                    add.insert(
                        "path".to_owned(),
                        Value::String(match mutation {
                            Mutation::PresignedDataPath => {
                                format!("memory:///{path}?signature=fixture")
                            }
                            Mutation::FragmentDataPath => format!("memory:///{path}#fixture"),
                            Mutation::ForeignAbsoluteDataPath => {
                                format!("https://outside.example/{path}")
                            }
                            _ => unreachable!(),
                        }),
                    );
                }
            }
        }
        output.push_str(&serde_json::to_string(&action)?);
        output.push('\n');
    }
    Ok(output.into_bytes())
}

async fn open(fixture: &str, version: u64, mutation: Mutation) -> TestResult<Opened> {
    let seed = Arc::new(InMemory::new());
    let mut allowed_keys = BTreeSet::new();
    let mut source_sizes = BTreeMap::new();
    let prefix = format!("{fixture}/");
    for (path, bytes) in verified_official_fixtures()? {
        if let Some(relative) = path.strip_prefix(&prefix) {
            source_sizes.insert(relative.to_owned(), bytes.len() as u64);
            seed.put(
                &Path::from(relative),
                mutate(relative, bytes, mutation)?.into(),
            )
            .await?;
            allowed_keys.insert(relative.to_owned());
        }
    }
    let store = Arc::new(ReadOnlyAuditStore::new(seed));
    let location = Url::parse("memory:///")?;
    let table = deltalake::DeltaTableBuilder::from_url(location.clone())?
        .with_storage_backend(store.clone(), location)
        .with_version(version)
        .load()
        .await?;
    Ok(Opened {
        table,
        store,
        allowed_keys: Arc::new(allowed_keys),
        source_sizes: Arc::new(source_sizes),
    })
}

fn session(
    opened: &Opened,
    batch: usize,
    partitions: usize,
    pushdown: bool,
) -> TestResult<SessionContext> {
    let config = SessionConfig::new()
        .with_batch_size(batch)
        .with_target_partitions(partitions)
        .set_bool("datafusion.execution.parquet.pushdown_filters", pushdown);
    let session = SessionContext::new_with_config(config);
    // A checked provider does not acquire an ambient store. This explicit
    // fixture setup registers only the caller's finite in-memory audit store.
    opened.table.update_datafusion_session(&session.state())?;
    Ok(session)
}

async fn provider(opened: &Opened, context: Arc<RoutingContext>) -> TestResult<DeltaScanNext> {
    Ok(opened
        .table
        .table_provider()
        .with_read_context(context)
        .build()
        .await?)
}

fn scalar(batches: &[RecordBatch]) -> i64 {
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].num_rows(), 1);
    batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap()
        .value(0)
}

fn delta_node(plan: &Arc<dyn ExecutionPlan>) -> Arc<dyn ExecutionPlan> {
    if plan.downcast_ref::<DeltaScanExec>().is_some() {
        return Arc::clone(plan);
    }
    for child in plan.children() {
        if contains_delta(child) {
            return delta_node(child);
        }
    }
    panic!("the actual physical plan must retain DeltaScanExec: {plan:?}")
}

fn contains_delta(plan: &Arc<dyn ExecutionPlan>) -> bool {
    plan.downcast_ref::<DeltaScanExec>().is_some()
        || plan.children().into_iter().any(contains_delta)
}

fn is_data_read(path: &str) -> bool {
    path.ends_with(".parquet") && !path.contains("_delta_log/")
}

#[tokio::test]
async fn actual_scan_sessions_reach_fresh_engine_and_reader_factories() -> TestResult {
    let opened = open("table-with-dv-small", 0, Mutation::None).await?;
    let route = Arc::new(RoutingContext::new(&opened, Refusal::None));
    let provider = provider(&opened, Arc::clone(&route)).await?;
    for (batch, partitions, pushdown) in [(2, 1, false), (7, 3, true)] {
        let session = session(&opened, batch, partitions, pushdown)?;
        let seen = SessionSeen::capture(&session.state());
        let plan = provider.scan(&session.state(), None, &[], None).await?;
        assert!(contains_delta(&plan));
        let batches = collect(plan, session.task_ctx()).await?;
        assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 10);
        let events = route.snapshot_events();
        assert!(events.contains(&Event::Engine(seen.clone())));
        assert!(events.contains(&Event::Factory(seen, "memory:///".to_owned())));
    }
    let events = route.snapshot_events();
    let created: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::ReaderCreated(id, key) => {
                assert!(opened.allowed_keys.contains(key));
                Some(*id)
            }
            _ => None,
        })
        .collect();
    let dropped: BTreeSet<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::ReaderDropped(id) => Some(*id),
            _ => None,
        })
        .collect();
    assert!(created.len() >= 2);
    assert_eq!(
        created.iter().copied().collect::<BTreeSet<_>>().len(),
        created.len()
    );
    assert!(created.iter().all(|id| dropped.contains(id)));
    assert_eq!(opened.store.denied_mutations(), 0);
    Ok(())
}

#[tokio::test]
async fn engine_refusal_precedes_reader_construction_and_data_io() -> TestResult {
    let opened = open("table-with-dv-small", 0, Mutation::None).await?;
    let route = Arc::new(RoutingContext::new(&opened, Refusal::Engine));
    let provider = provider(&opened, Arc::clone(&route)).await?;
    let session = session(&opened, 2, 1, false)?;
    let before = opened.store.read_paths().len();
    let error = provider
        .scan(&session.state(), None, &[], None)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("refused metadata engine"));
    assert_eq!(opened.store.read_paths().len(), before);
    assert_eq!(route.snapshot_events().len(), 1);
    Ok(())
}

#[tokio::test]
async fn data_factory_refusal_has_no_standard_reader_fallback() -> TestResult {
    let opened = open("table-with-dv-small", 0, Mutation::None).await?;
    let route = Arc::new(RoutingContext::new(&opened, Refusal::Factory));
    let provider = provider(&opened, Arc::clone(&route)).await?;
    let session = session(&opened, 2, 1, false)?;
    let before = opened.store.read_paths().len();
    let error = provider
        .scan(&session.state(), None, &[], None)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("refused data reader factory"));
    assert!(
        opened.store.read_paths()[before..]
            .iter()
            .all(|path| !is_data_read(path))
    );
    assert!(
        route
            .snapshot_events()
            .iter()
            .any(|event| matches!(event, Event::Factory(_, _)))
    );
    assert!(
        !route
            .snapshot_events()
            .iter()
            .any(|event| matches!(event, Event::ReaderCreated(_, _)))
    );
    Ok(())
}

#[tokio::test]
async fn actual_dv_scan_uses_admission_footer_and_data_reader_hooks() -> TestResult {
    let opened = open("table-with-dv-small", 1, Mutation::None).await?;
    let route = Arc::new(RoutingContext::new(&opened, Refusal::None));
    let provider = provider(&opened, Arc::clone(&route)).await?;
    let session = session(&opened, 2, 1, false)?;
    let plan = provider.scan(&session.state(), None, &[], None).await?;
    let executed_delta = delta_node(&plan);
    let batches = collect(Arc::clone(&plan), session.task_ctx()).await?;
    assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 8);
    assert_eq!(executed_delta.metrics().unwrap().output_rows(), Some(8));
    assert!(Arc::ptr_eq(&executed_delta, &delta_node(&plan)));
    let events = route.snapshot_events();
    assert!(events.iter().any(|event| match event {
        Event::DvAdmission(file, descriptor) => {
            file.starts_with("memory:///") && descriptor.cardinality == 2
        }
        _ => false,
    }));
    assert!(events.iter().any(|event| match event {
        Event::DvFooter(key) => opened.allowed_keys.contains(key),
        _ => false,
    }));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::ReaderCreated(_, _)))
    );
    assert!(
        opened
            .store
            .read_paths()
            .iter()
            .any(|path| path.ends_with(".bin"))
    );
    assert_eq!(opened.store.denied_mutations(), 0);
    Ok(())
}

#[tokio::test]
async fn refusing_dv_footer_never_reaches_default_physical_metadata() -> TestResult {
    let opened = open("table-with-dv-small", 1, Mutation::None).await?;
    let route = Arc::new(RoutingContext::new(&opened, Refusal::DvFooter));
    let provider = provider(&opened, Arc::clone(&route)).await?;
    let session = session(&opened, 2, 1, false)?;
    let before = opened.store.read_paths().len();
    let error = provider
        .scan(&session.state(), None, &[], None)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("refused DV physical footer"));
    assert!(
        opened.store.read_paths()[before..]
            .iter()
            .all(|path| !is_data_read(path))
    );
    assert!(
        route
            .snapshot_events()
            .iter()
            .any(|event| matches!(event, Event::DvFooter(_)))
    );
    Ok(())
}

#[tokio::test]
async fn dv_admission_refuses_external_and_short_inline_payload_before_conversion() -> TestResult {
    for mutation in [Mutation::None, Mutation::ShortInlineDv] {
        let opened = open("table-with-dv-small", 1, mutation).await?;
        let route = Arc::new(RoutingContext::new(&opened, Refusal::DvAdmission));
        let provider = provider(&opened, Arc::clone(&route)).await?;
        let session = session(&opened, 2, 1, false)?;
        let before = opened.store.read_paths().len();
        let error = provider
            .scan(&session.state(), None, &[], None)
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("refused DV descriptor before conversion")
        );
        assert!(
            opened.store.read_paths()[before..]
                .iter()
                .all(|path| !path.ends_with(".bin") && !is_data_read(path))
        );
        let events = route.snapshot_events();
        assert!(events.iter().any(|event| match event {
            Event::DvAdmission(_, descriptor) => match mutation {
                Mutation::None => descriptor.size_in_bytes > 0,
                Mutation::ShortInlineDv => {
                    descriptor.path_or_inline_dv.is_empty() && descriptor.size_in_bytes == 0
                }
                _ => unreachable!(),
            },
            _ => false,
        }));
    }
    Ok(())
}

#[tokio::test]
async fn checked_count_reads_rows_instead_of_folding_unverified_add_statistics() -> TestResult {
    let opened = open("table-with-dv-small", 0, Mutation::WrongPhysicalCount).await?;
    let route = Arc::new(RoutingContext::new(&opened, Refusal::None));
    let provider = provider(&opened, Arc::clone(&route)).await?;
    let session = session(&opened, 2, 1, false)?;
    session.register_table("data", Arc::new(provider))?;
    let frame = session.sql("SELECT COUNT(*) FROM data").await?;
    let plan = frame.create_physical_plan().await?;
    assert!(
        contains_delta(&plan),
        "COUNT must execute the real source-backed Delta plan"
    );
    let executed_delta = delta_node(&plan);
    let batches = collect(Arc::clone(&plan), session.task_ctx()).await?;
    assert_eq!(scalar(&batches), 10);
    assert_eq!(executed_delta.metrics().unwrap().output_rows(), Some(10));
    assert!(Arc::ptr_eq(&executed_delta, &delta_node(&plan)));
    assert!(
        route
            .snapshot_events()
            .iter()
            .any(|event| matches!(event, Event::ReaderCreated(_, _)))
    );
    Ok(())
}

#[tokio::test]
async fn self_join_builds_independent_consumable_readers() -> TestResult {
    let opened = open("table-with-dv-small", 0, Mutation::None).await?;
    let route = Arc::new(RoutingContext::new(&opened, Refusal::None));
    let provider = provider(&opened, Arc::clone(&route)).await?;
    let session = session(&opened, 2, 1, false)?;
    session.register_table("data", Arc::new(provider))?;
    let batches = session
        .sql("SELECT COUNT(*) FROM data a JOIN data b ON a.value = b.value")
        .await?
        .collect()
        .await?;
    assert_eq!(scalar(&batches), 10);
    let events = route.snapshot_events();
    let engines = events
        .iter()
        .filter(|event| matches!(event, Event::Engine(_)))
        .count();
    let readers: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::ReaderCreated(id, _) => Some(*id),
            _ => None,
        })
        .collect();
    assert!(engines >= 2);
    assert!(readers.len() >= 2);
    assert_eq!(
        readers.iter().copied().collect::<BTreeSet<_>>().len(),
        readers.len()
    );
    Ok(())
}

#[tokio::test]
async fn checked_provider_serde_requires_explicit_context_rebinding() -> TestResult {
    let opened = open("table-with-dv-small", 0, Mutation::None).await?;
    let route = Arc::new(RoutingContext::new(&opened, Refusal::None));
    let provider = provider(&opened, Arc::clone(&route)).await?;
    let encoded = serde_json::to_value(&provider)?;
    assert_eq!(encoded.get("read_context_required"), Some(&json!(true)));
    assert!(encoded.get("read_context").is_none());
    let restored: DeltaScanNext = serde_json::from_value(encoded)?;
    let session = session(&opened, 2, 1, false)?;
    let error = restored
        .scan(&session.state(), None, &[], None)
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("non-serializable checked read context")
    );
    let error = restored
        .deletion_vectors(&session.state())
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("non-serializable checked read context")
    );
    assert!(route.snapshot_events().is_empty());
    let rebound = restored.with_read_context(route);
    let plan = rebound.scan(&session.state(), None, &[], None).await?;
    assert_eq!(
        collect(plan, session.task_ctx())
            .await?
            .iter()
            .map(RecordBatch::num_rows)
            .sum::<usize>(),
        10
    );
    Ok(())
}

#[tokio::test]
async fn checked_builder_refuses_implicit_unadmitted_snapshot_loading() -> TestResult {
    let opened = open("table-with-dv-small", 0, Mutation::None).await?;
    let route = Arc::new(RoutingContext::new(&opened, Refusal::None));
    let error = DeltaScanNext::builder()
        .with_log_store(opened.table.log_store())
        .with_read_context(route.clone())
        .build()
        .await
        .unwrap_err();
    assert!(error.to_string().contains("caller-admitted fixed snapshot"));
    assert!(route.snapshot_events().is_empty());
    Ok(())
}

#[tokio::test]
async fn checked_sql_insert_refuses_before_hooks_or_storage_mutations() -> TestResult {
    let opened = open("table-with-dv-small", 0, Mutation::None).await?;
    let route = Arc::new(RoutingContext::new(&opened, Refusal::None));
    let mut original = BTreeMap::new();
    for key in opened.allowed_keys.iter() {
        original.insert(
            key.clone(),
            opened
                .store
                .get(&Path::from(key.clone()))
                .await?
                .bytes()
                .await?,
        );
    }
    assert_eq!(opened.store.denied_mutations(), 0);
    for restored in [false, true] {
        let checked = provider(&opened, Arc::clone(&route)).await?;
        let checked = if restored {
            serde_json::from_value::<DeltaScanNext>(serde_json::to_value(checked)?)?
        } else {
            checked
        };
        let session = session(&opened, 2, 1, false)?;
        session.register_table("data", Arc::new(checked))?;
        // The immutable fixture has exactly one nullable INTEGER field, value.
        // VALUES does not need to scan another source to produce its input.
        let outcome = match session.sql("INSERT INTO data VALUES (42)").await {
            Ok(frame) => frame.collect().await,
            Err(error) => Err(error),
        };
        let error = outcome.expect_err("a checked read context never authorizes SQL INSERT");
        assert!(
            error
                .to_string()
                .contains("checked Delta read context does not authorize writes"),
            "expected the context-specific write refusal, restored={restored}: {error}"
        );
        assert!(
            route.snapshot_events().is_empty(),
            "write planning must not invoke a metadata engine, data admission or reader hook"
        );
        assert_eq!(
            opened.store.denied_mutations(),
            0,
            "refusal precedes every storage mutation surface"
        );
        for (key, bytes) in &original {
            assert_eq!(
                &opened
                    .store
                    .get(&Path::from(key.clone()))
                    .await?
                    .bytes()
                    .await?,
                bytes,
                "the seeded source remains byte-identical after refused INSERT: {key}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn checked_bare_dv_mask_export_refuses_ownerless_buffers() -> TestResult {
    let opened = open("table-with-dv-small", 1, Mutation::None).await?;
    let route = Arc::new(RoutingContext::new(&opened, Refusal::None));
    let provider = provider(&opened, route).await?;
    let session = session(&opened, 2, 1, false)?;
    let error = provider
        .deletion_vectors(&session.state())
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("unowned deletion-vector buffers")
    );
    Ok(())
}

#[tokio::test]
async fn checked_route_refuses_query_and_fragment_before_source_resolution() -> TestResult {
    for mutation in [Mutation::PresignedDataPath, Mutation::FragmentDataPath] {
        let opened = open("table-with-dv-small", 0, mutation).await?;
        let route = Arc::new(RoutingContext::new(&opened, Refusal::None));
        let provider = provider(&opened, Arc::clone(&route)).await?;
        let session = session(&opened, 2, 1, false)?;
        let before = opened.store.read_paths().len();
        let result = match provider.scan(&session.state(), None, &[], None).await {
            Ok(plan) => collect(plan, session.task_ctx()).await,
            Err(error) => Err(error),
        };
        let error =
            result.expect_err("checked Add URLs must not silently lose query/fragment identity");
        assert!(
            error.to_string().contains("data URL query or fragment"),
            "unexpected source-closure refusal: {error}"
        );
        assert!(
            route.snapshot_events().iter().any(|event| match event {
                Event::DataFile(url, size) => {
                    *size > 0 && (url.contains("?signature=fixture") || url.contains("#fixture"))
                }
                _ => false,
            }),
            "the required admission hook must see the complete original URL"
        );
        assert!(
            opened.store.read_paths()[before..]
                .iter()
                .all(|path| !is_data_read(path))
        );
    }
    Ok(())
}

#[tokio::test]
async fn checked_route_refuses_foreign_absolute_add_before_backend_lookup() -> TestResult {
    let opened = open("table-with-dv-small", 0, Mutation::ForeignAbsoluteDataPath).await?;
    let route = Arc::new(RoutingContext::new(&opened, Refusal::None));
    let provider = provider(&opened, Arc::clone(&route)).await?;
    let session = session(&opened, 2, 1, false)?;
    let before = opened.store.read_paths().len();
    let result = match provider.scan(&session.state(), None, &[], None).await {
        Ok(plan) => collect(plan, session.task_ctx()).await,
        Err(error) => Err(error),
    };
    let error = result.expect_err("foreign Add URL cannot acquire ambient backend authority");
    assert!(
        error.to_string().contains("outside finite data source"),
        "unexpected foreign source refusal: {error}",
    );
    assert!(
        route.snapshot_events().iter().any(|event| match event {
            Event::DataFile(url, size) => *size > 0 && url.starts_with("https://outside.example/"),
            _ => false,
        }),
        "the full foreign URL must reach the caller-owned admission hook"
    );
    assert!(
        opened.store.read_paths()[before..]
            .iter()
            .all(|path| !is_data_read(path))
    );
    assert!(
        !route
            .snapshot_events()
            .iter()
            .any(|event| matches!(event, Event::Factory(_, _)))
    );
    Ok(())
}

fn checkpoint_v9_physical_ids(opened: &Opened) -> TestResult<Vec<i64>> {
    // Independent reference: replay the complete, inventoried JSON 0..9 action
    // set, then read only those trusted physical files with standard Parquet.
    // Neither the checked provider nor its output establishes this reference.
    let fixtures = verified_official_fixtures()?;
    let mut active = BTreeMap::<String, Value>::new();
    for version in 0..=9 {
        let key = format!("checkpoint-v2-table/_delta_log/{version:020}.json");
        for line in std::str::from_utf8(&fixtures[&key])?.lines() {
            let action: Value = serde_json::from_str(line)?;
            if let Some(remove) = action.get("remove") {
                active.remove(remove["path"].as_str().unwrap());
            }
            if let Some(add) = action.get("add") {
                active.insert(add["path"].as_str().unwrap().to_owned(), add.clone());
            }
        }
    }
    assert_eq!(active.len(), 8);
    let replay_inventory: BTreeMap<_, _> = active
        .iter()
        .map(|(path, add)| {
            let stats: Value = serde_json::from_str(add["stats"].as_str().unwrap()).unwrap();
            (
                path.clone(),
                (
                    add["size"].as_i64().unwrap(),
                    Some(stats["numRecords"].as_u64().unwrap() as usize),
                ),
            )
        })
        .collect();
    let snapshot = opened.table.snapshot()?;
    assert_eq!(snapshot.version(), 9);
    let selected_inventory: BTreeMap<_, _> = snapshot
        .log_data()
        .iter()
        .map(|file| {
            let path = file.path().into_owned();
            if let Some(rows) = file.num_records() {
                assert_eq!(Some(rows), replay_inventory[&path].1);
            }
            (path, file.size())
        })
        .collect();
    let replay_sizes: BTreeMap<_, _> = replay_inventory
        .iter()
        .map(|(path, (size, _))| (path.clone(), *size))
        .collect();
    assert_eq!(selected_inventory, replay_sizes);
    let inventory: Value = serde_json::from_str(include_str!(
        "../../../../spikes/delta-plugin-reintroduction/fixtures/inventory.json"
    ))?;
    let mut physical_ids = Vec::new();
    let mut physical_rows = 0;
    for (path, add) in &active {
        assert!(add.get("deletionVector").is_none_or(Value::is_null));
        let key = format!("checkpoint-v2-table/{path}");
        let bytes = &fixtures[&key];
        assert_eq!(add["size"].as_u64().unwrap(), bytes.len() as u64);
        let builder = parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(
            Bytes::copy_from_slice(bytes),
        )?;
        let footer_rows = usize::try_from(builder.metadata().file_metadata().num_rows())?;
        let declared_rows = replay_inventory[path].1.unwrap();
        assert_eq!(footer_rows, declared_rows);
        let mut file_ids = Vec::new();
        for batch in builder.build()? {
            let batch = batch?;
            let ids = batch
                .column_by_name("id")
                .unwrap()
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            file_ids.extend(ids.iter().map(|id| id.expect("fixture ID is not null")));
        }
        assert_eq!(file_ids.len(), footer_rows);
        physical_rows += footer_rows;
        let inventory_key = format!("fixtures/{key}");
        let source = inventory["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["path"].as_str() == Some(&inventory_key))
            .unwrap();
        println!(
            "V9 physical reference: {path}, bytes={}, sha256={}, footerRows={footer_rows}, ids={file_ids:?}",
            bytes.len(),
            source["sha256"].as_str().unwrap()
        );
        physical_ids.extend(file_ids);
    }
    physical_ids.sort();
    assert_eq!(physical_rows, 44);
    assert_eq!(physical_ids, (1..=44).collect::<Vec<i64>>());
    println!(
        "V9 independent JSON/snapshot inventory: 8 active files; physical footer/decoded rows=44; exact IDs=1..44"
    );
    Ok(physical_ids)
}

fn sorted_ids(batches: &[RecordBatch]) -> Vec<i64> {
    let mut ids: Vec<_> = batches
        .iter()
        .flat_map(|batch| {
            batch
                .column_by_name("id")
                .unwrap()
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .iter()
                .map(|id| id.expect("fixture ID is not null"))
                .collect::<Vec<_>>()
        })
        .collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn checkpoint_v9_physical_and_default_provider_reference() -> TestResult {
    let opened = open("checkpoint-v2-table", 9, Mutation::None).await?;
    let reference = checkpoint_v9_physical_ids(&opened)?;
    let session = session(&opened, 3, 1, false)?;
    let default_provider = opened.table.table_provider().build().await?;
    let plan = default_provider
        .scan(&session.state(), None, &[], None)
        .await?;
    assert!(contains_delta(&plan));
    let batches = collect(plan, session.task_ctx()).await?;
    let ids = sorted_ids(&batches);
    println!(
        "Default provider without read context, same batch3 Session: rows={}, ids={ids:?}",
        batches.iter().map(RecordBatch::num_rows).sum::<usize>()
    );
    assert_eq!(ids, reference);
    Ok(())
}

#[tokio::test]
async fn actual_checkpoint_replay_reaches_injected_metadata_handlers() -> TestResult {
    let opened = open("checkpoint-v2-table", 9, Mutation::None).await?;
    // The independent JSON/snapshot/physical-file reference and default
    // provider test establish 44 rows with exact IDs 1..44. SUM(id)=990 alone
    // would not distinguish this fixture from a hypothetical extra ID zero.
    let reference = checkpoint_v9_physical_ids(&opened)?;
    let log_store = opened.table.log_store();
    // An EagerSnapshot's full materialized seed legitimately skips replay.
    // Build this trusted cold Snapshot before constructing the context, so
    // bootstrap work cannot be misreported as provider hook traffic. Its
    // retained checkpoint hint may supply root metadata without another root
    // JSON read; the actual JSON9 tail and CP8 sidecar still require replay.
    let cold_snapshot =
        deltalake_core::kernel::Snapshot::try_new(log_store.as_ref(), Some(9)).await?;
    let route = Arc::new(RoutingContext::new(&opened, Refusal::None));
    let provider = DeltaScanNext::builder()
        .with_snapshot(cold_snapshot)
        .with_log_store(log_store)
        .with_read_context(route.clone())
        .build()
        .await?;
    let session = session(&opened, 3, 1, false)?;
    let plan = provider.scan(&session.state(), None, &[], None).await?;
    let batches = collect(plan, session.task_ctx()).await?;
    assert_eq!(
        batches.iter().map(RecordBatch::num_rows).sum::<usize>(),
        reference.len()
    );
    assert_eq!(sorted_ids(&batches), reference);
    let events = route.snapshot_events();
    assert!(
        events.iter().any(|event| match event {
            Event::Json(paths) => paths
                .iter()
                .any(|path| { path.ends_with("_delta_log/00000000000000000009.json") }),
            _ => false,
        }),
        "the actual JSON9 tail must go through the injected Engine handler"
    );
    assert!(
        events.iter().any(|event| match event {
            Event::MetadataParquet(paths) => paths
                .iter()
                .any(|path| { path.contains("_sidecars/00000000000000000008.checkpoint.") }),
            _ => false,
        }),
        "the actual CP8 sidecar must go through the injected Engine handler"
    );
    Ok(())
}

fn query_runtime_builder(multi_thread: bool) -> tokio::runtime::Builder {
    let mut builder = if multi_thread {
        tokio::runtime::Builder::new_multi_thread()
    } else {
        tokio::runtime::Builder::new_current_thread()
    };
    builder.enable_all();
    if multi_thread {
        builder.worker_threads(2);
    }
    builder
}

fn query_runtime(multi_thread: bool) -> std::io::Result<tokio::runtime::Runtime> {
    query_runtime_builder(multi_thread).build()
}

fn planning_cancel_waits_for_started_dv_task(multi_thread: bool) -> TestResult {
    let runtime = query_runtime(multi_thread)?;
    let (entered_tx, entered_rx) = mpsc::sync_channel(1);
    let gate = Arc::new(AdmissionGate {
        entered: entered_tx,
        released: Mutex::new(false),
        release_changed: Condvar::new(),
    });
    let _release_on_failure = GateRelease(Arc::clone(&gate));
    let (weak_context, cancelled) = runtime.block_on(async {
        let opened = open("table-with-dv-small", 1, Mutation::None).await?;
        let mut route = RoutingContext::new(&opened, Refusal::None);
        route.gate = Some(Arc::clone(&gate));
        let route = Arc::new(route);
        let cancelled = Arc::clone(&route.cancelled);
        let weak = Arc::downgrade(&route);
        let provider = provider(&opened, route).await?;
        let session = session(&opened, 2, 1, false)?;
        let state = session.state();
        let planning = tokio::spawn(async move { provider.scan(&state, None, &[], None).await });
        tokio::task::spawn_blocking(move || entered_rx.recv_timeout(Duration::from_secs(10)))
            .await??;
        cancelled.store(true, Ordering::Release);
        planning.abort();
        match planning.await {
            Err(join_error) => assert!(join_error.is_cancelled(), "{join_error}"),
            Ok(Err(error)) => assert!(
                error
                    .to_string()
                    .contains("read-context fixture refused cancelled scope"),
                "only the cooperative scope-cancel race is accepted: {error}"
            ),
            Ok(Ok(plan)) => panic!("cancelled planning unexpectedly succeeded: {plan:?}"),
        }
        assert!(
            weak.upgrade().is_some(),
            "the actual started DV closure retains its context"
        );
        Ok::<_, Box<dyn Error + Send + Sync>>((weak, cancelled))
    })?;
    assert!(cancelled.load(Ordering::Acquire));
    let (stopped_tx, stopped_rx) = mpsc::sync_channel(1);
    let shutdown = std::thread::spawn(move || {
        drop(runtime);
        stopped_tx.send(()).unwrap();
    });
    assert!(
        stopped_rx.recv_timeout(Duration::from_millis(100)).is_err(),
        "runtime shutdown cannot finish while its actual DV blocking task is held"
    );
    assert!(weak_context.upgrade().is_some());
    gate.release();
    stopped_rx.recv_timeout(Duration::from_secs(10))?;
    shutdown.join().unwrap();
    assert!(
        weak_context.upgrade().is_none(),
        "no task or provider retains the finished scope"
    );
    Ok(())
}

#[test]
fn current_thread_planning_cancel_joins_the_actual_started_dv_task() -> TestResult {
    planning_cancel_waits_for_started_dv_task(false)
}

#[test]
fn multi_thread_planning_cancel_joins_the_actual_started_dv_task() -> TestResult {
    planning_cancel_waits_for_started_dv_task(true)
}

mod cleanup;

#[path = "typed_snapshot_tests.rs"]
mod typed_snapshot;
