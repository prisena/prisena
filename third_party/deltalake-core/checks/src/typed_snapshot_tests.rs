//! A conforming, finite, trusted-fixture caller of the process-only typed seed.
//! The original 96 MiB caller reservation is acquired BEFORE typed input copies
//! and retained by the caller/control/activity until all aliases/errors die.
//! This is no native layout bound or automatic owner propagation through Arrow.
use super::*;
use datafusion::execution::memory_pool::{MemoryConsumer, MemoryReservation};
use delta_kernel::engine::arrow_expression::ArrowEvaluationHandler;
use delta_kernel::snapshot::Snapshot as KernelSnapshot;
use deltalake_core::delta_datafusion::{DeltaMetadataActivity, DeltaScanConfig};
use deltalake_core::kernel::{
    Add, ReconciledSnapshotControl, ReconciledSnapshotLayout, ReconciledSnapshotReservation,
    Snapshot,
};
use futures::TryStreamExt;

#[derive(Debug)]
struct OriginalPayment(Mutex<MemoryReservation>);
#[derive(Debug)]
struct SeedControl {
    payment: Arc<OriginalPayment>,
    layout: Mutex<Option<ReconciledSnapshotLayout>>,
    checks: AtomicUsize,
    fail_at: Mutex<Option<usize>>,
    reject: AtomicBool,
}
impl SeedControl {
    fn new(session: &SessionContext) -> TestResult<Arc<Self>> {
        let reservation = MemoryConsumer::new("typed-seed-finite-caller")
            .register(&session.runtime_env().memory_pool);
        reservation.try_grow(96 * 1024 * 1024)?;
        Ok(Arc::new(Self {
            payment: Arc::new(OriginalPayment(Mutex::new(reservation))),
            layout: Mutex::new(None),
            checks: AtomicUsize::new(0),
            fail_at: Mutex::new(None),
            reject: AtomicBool::new(false),
        }))
    }
}
impl ReconciledSnapshotControl for SeedControl {
    fn checkpoint(&self) -> deltalake_core::DeltaResult<()> {
        let ordinal = self.checks.fetch_add(1, Ordering::SeqCst);
        if *self.fail_at.lock().unwrap() == Some(ordinal) {
            return Err(deltalake_core::DeltaTableError::Generic(
                "original typed checkpoint".into(),
            ));
        }
        Ok(())
    }
    fn reserve(
        &self,
        layout: ReconciledSnapshotLayout,
    ) -> deltalake_core::DeltaResult<Arc<dyn ReconciledSnapshotReservation>> {
        if self.reject.load(Ordering::SeqCst) {
            return Err(deltalake_core::DeltaTableError::Generic(
                "original typed admission".into(),
            ));
        }
        // The caller already paid this complete finite scope, including inputs,
        // official schema/config/evaluator/seed and owning errors. No new credit.
        assert_eq!(self.payment.0.lock().unwrap().size(), 96 * 1024 * 1024);
        *self.layout.lock().unwrap() = Some(layout);
        Ok(self.payment.clone())
    }
}
#[derive(Debug, Default)]
struct ActivityState {
    active: AtomicUsize,
    starts: AtomicUsize,
    cancelled: AtomicBool,
    gate: Mutex<Option<Arc<AdmissionGate>>>,
    failure: Mutex<Option<OriginalMetadataError>>,
    registration_failure: Mutex<Option<OriginalMetadataError>>,
}
#[derive(Debug)]
struct Activity {
    state: Arc<ActivityState>,
    #[cfg(feature = "checked-data")]
    control_probe: Option<Arc<control_layout_tests::Probe>>,
    // Original caller payment covers even genuinely queued work after awaiter
    // cancellation; dropping the facade is not this activity's cleanup.
    _control: Arc<SeedControl>,
}
impl DeltaMetadataActivity for Activity {
    fn checkpoint(&self) -> DfResult<()> {
        let ordinal = self.state.starts.fetch_add(1, Ordering::SeqCst);
        #[cfg(not(feature = "checked-data"))]
        let _ = ordinal;
        if let Some(failure) = self.state.failure.lock().unwrap().take() {
            return Err(DataFusionError::External(Box::new(failure)));
        }
        let gate = self.state.gate.lock().unwrap().clone();
        if let Some(gate) = gate {
            gate.wait();
        }
        if self.state.cancelled.load(Ordering::SeqCst) {
            return Err(refused("original metadata activity stop"));
        }
        #[cfg(feature = "checked-data")]
        if ordinal == 0
            && let Some(probe) = &self.control_probe
        {
            probe.begin_producer();
        }
        Ok(())
    }
}
impl Drop for Activity {
    fn drop(&mut self) {
        assert!(self.state.active.fetch_sub(1, Ordering::SeqCst) > 0);
    }
}
#[derive(Debug)]
struct SeedContext {
    route: RoutingContext,
    control: Arc<SeedControl>,
    activities: Arc<ActivityState>,
    allow_activity: bool,
    forbidden_io: Arc<AtomicUsize>,
    #[cfg(feature = "checked-data")]
    control_probe: Option<Arc<control_layout_tests::Probe>>,
}
impl SeedContext {
    fn new(opened: &Opened, control: Arc<SeedControl>) -> Self {
        Self {
            route: RoutingContext::new(opened, Refusal::None),
            control,
            activities: Arc::default(),
            allow_activity: true,
            forbidden_io: Arc::default(),
            #[cfg(feature = "checked-data")]
            control_probe: None,
        }
    }
}
impl DeltaReadContext for SeedContext {
    fn checkpoint(&self) -> DfResult<()> {
        #[cfg(feature = "checked-data")]
        if let Some(probe) = &self.control_probe {
            probe.finish_main();
        }
        self.route.checkpoint()
    }
    fn metadata_activity(&self) -> DfResult<Option<Box<dyn DeltaMetadataActivity>>> {
        if let Some(failure) = self.activities.registration_failure.lock().unwrap().take() {
            let error = DataFusionError::External(Box::new(failure));
            #[cfg(feature = "checked-data")]
            if let Some(probe) = &self.control_probe {
                probe.begin_main();
            }
            return Err(error);
        }
        if !self.allow_activity {
            return Ok(None);
        }
        self.activities.active.fetch_add(1, Ordering::SeqCst);
        let activity = Box::new(Activity {
            state: self.activities.clone(),
            #[cfg(feature = "checked-data")]
            control_probe: self.control_probe.clone(),
            _control: self.control.clone(),
        });
        #[cfg(feature = "checked-data")]
        if let Some(probe) = &self.control_probe {
            probe.begin_main();
        }
        Ok(Some(activity))
    }
    fn kernel_engine(&self, _session: &dyn Session) -> DfResult<Arc<dyn Engine>> {
        Ok(Arc::new(DenyIoEngine {
            io: Arc::new(DenyIo(self.forbidden_io.clone())),
            #[cfg(feature = "checked-data")]
            control_probe: self.control_probe.clone(),
        }))
    }
    fn parquet_reader_factory(
        &self,
        session: &dyn Session,
        url: &ObjectStoreUrl,
    ) -> DfResult<Arc<dyn ParquetFileReaderFactory>> {
        self.route.parquet_reader_factory(session, url)
    }
    fn deletion_vector_metadata<'a>(
        &'a self,
        session: &'a dyn Session,
        url: &'a ObjectStoreUrl,
        meta: &'a ObjectMeta,
    ) -> BoxFuture<'a, DfResult<Arc<ParquetMetaData>>> {
        self.route.deletion_vector_metadata(session, url, meta)
    }
    fn admit_data_file(&self, url: &Url, bytes: u64) -> DfResult<()> {
        self.route.admit_data_file(url, bytes)
    }
    fn admit_deletion_vector(&self, _url: &Url, _dv: &DeletionVectorDescriptor) -> DfResult<()> {
        #[cfg(feature = "checked-data")]
        if let Some(probe) = &self.control_probe {
            probe.dv_calls.fetch_add(1, Ordering::SeqCst);
        }
        Err(refused("typed NoDV"))
    }
}
#[derive(Debug)]
struct DenyIo(Arc<AtomicUsize>);
impl DenyIo {
    fn no<T>(&self) -> DeltaResult<T> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(delta_kernel::Error::generic(
            "typed metadata IO fallback forbidden",
        ))
    }
}
#[derive(Debug)]
struct DenyIoEngine {
    io: Arc<DenyIo>,
    #[cfg(feature = "checked-data")]
    control_probe: Option<Arc<control_layout_tests::Probe>>,
}
impl Engine for DenyIoEngine {
    fn evaluation_handler(&self) -> Arc<dyn EvaluationHandler> {
        #[cfg(feature = "checked-data")]
        if let Some(probe) = &self.control_probe {
            probe.finish_producer();
        }
        Arc::new(ArrowEvaluationHandler {})
    }
    fn storage_handler(&self) -> Arc<dyn StorageHandler> {
        self.io.clone()
    }
    fn json_handler(&self) -> Arc<dyn JsonHandler> {
        self.io.clone()
    }
    fn parquet_handler(&self) -> Arc<dyn ParquetHandler> {
        self.io.clone()
    }
}
impl StorageHandler for DenyIo {
    fn list_from(
        &self,
        _path: &Url,
    ) -> DeltaResult<Box<dyn Iterator<Item = DeltaResult<FileMeta>>>> {
        self.no()
    }
    fn read_files(
        &self,
        _files: Vec<(Url, Option<Range<u64>>)>,
    ) -> DeltaResult<Box<dyn Iterator<Item = DeltaResult<Bytes>>>> {
        self.no()
    }
    fn copy_atomic(&self, _src: &Url, _dest: &Url) -> DeltaResult<()> {
        self.no()
    }
    fn put(&self, _path: &Url, _data: Bytes, _overwrite: bool) -> DeltaResult<()> {
        self.no()
    }
    fn head(&self, _path: &Url) -> DeltaResult<FileMeta> {
        self.no()
    }
    fn delete(&self, _path: &Url) -> DeltaResult<()> {
        self.no()
    }
}
impl JsonHandler for DenyIo {
    fn parse_json(
        &self,
        _data: Box<dyn EngineData>,
        _schema: KernelSchemaRef,
    ) -> DeltaResult<Box<dyn EngineData>> {
        self.no()
    }
    fn read_json_files(
        &self,
        _files: &[FileMeta],
        _schema: KernelSchemaRef,
        _predicate: Option<PredicateRef>,
    ) -> DeltaResult<FileDataReadResultIterator> {
        self.no()
    }
    fn write_json_file(
        &self,
        _path: &Url,
        _data: DeltaResultIterator<'_, FilteredEngineData>,
        _overwrite: bool,
    ) -> DeltaResult<FileSize> {
        self.no()
    }
}
impl ParquetHandler for DenyIo {
    fn read_parquet_files(
        &self,
        _files: &[FileMeta],
        _schema: KernelSchemaRef,
        _predicate: Option<PredicateRef>,
    ) -> DeltaResult<FileDataReadResultIterator> {
        self.no()
    }
    fn write_parquet_file(
        &self,
        _path: Url,
        _data: DeltaResultIteratorStatic<Box<dyn EngineData>>,
    ) -> DeltaResult<()> {
        self.no()
    }
    fn read_parquet_footer(&self, _file: &FileMeta) -> DeltaResult<ParquetFooter> {
        self.no()
    }
}
async fn open_generated_empty() -> TestResult<Opened> {
    let bytes = br#"{"protocol":{"minReaderVersion":1,"minWriterVersion":2}}
{"metaData":{"id":"typed-empty-v0","format":{"provider":"parquet","options":{}},"schemaString":"{\"type\":\"struct\",\"fields\":[{\"name\":\"value\",\"type\":\"long\",\"nullable\":true,\"metadata\":{}}]}","partitionColumns":[],"configuration":{}}}
"#;
    let memory = Arc::new(InMemory::new());
    let path = "_delta_log/00000000000000000000.json";
    memory
        .put(&Path::from(path), Bytes::from_static(bytes).into())
        .await?;
    let store = Arc::new(ReadOnlyAuditStore::new(memory));
    let location = Url::parse("memory:///")?;
    let table = deltalake::DeltaTableBuilder::from_url(location.clone())?
        .with_storage_backend(store.clone(), location)
        .with_version(0)
        .load()
        .await?;
    Ok(Opened {
        table,
        store,
        allowed_keys: Arc::new(BTreeSet::from([path.to_owned()])),
        source_sizes: Arc::new(BTreeMap::from([(path.to_owned(), bytes.len() as u64)])),
    })
}
struct FixtureInput(BTreeMap<String, Arc<[u8]>>);
impl prisena_delta::DeltaInput for FixtureInput {
    type Error = std::io::Error;
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn list_log(
        &mut self,
        limits: prisena_delta::DeltaListingLimits,
    ) -> Result<Vec<prisena_delta::DeltaLogEntry>, Self::Error> {
        let has_sidecars = self
            .0
            .keys()
            .any(|p| p.starts_with("_delta_log/_sidecars/"));
        let count = self
            .0
            .keys()
            .filter(|p| {
                p.strip_prefix("_delta_log/")
                    .is_some_and(|p| !p.contains('/'))
            })
            .count()
            + usize::from(has_sidecars);
        if count > limits.max_entries {
            return Err(std::io::Error::other("fixture listing ceiling"));
        }
        let mut out = Vec::with_capacity(count);
        for (path, bytes) in &self.0 {
            if let Some(name) = path
                .strip_prefix("_delta_log/")
                .filter(|p| !p.contains('/'))
            {
                if name.len() > limits.max_name_bytes {
                    return Err(std::io::Error::other("fixture name ceiling"));
                }
                out.push(prisena_delta::DeltaLogEntry {
                    name: name.into(),
                    kind: prisena_delta::DeltaLogEntryKind::File,
                    bytes: bytes.len() as u64,
                });
            }
        }
        if has_sidecars {
            out.push(prisena_delta::DeltaLogEntry {
                name: "_sidecars".into(),
                kind: prisena_delta::DeltaLogEntryKind::Directory,
                bytes: 0,
            });
        }
        Ok(out)
    }
    fn capture(&mut self, path: &str, max: usize) -> Result<Arc<[u8]>, Self::Error> {
        let bytes = self
            .0
            .get(path)
            .ok_or_else(|| std::io::Error::other("unlisted fixture member"))?;
        if !path.starts_with("_delta_log/") || bytes.len() > max {
            return Err(std::io::Error::other("fixture capture ceiling"));
        }
        Ok(bytes.clone())
    }
}
impl prisena_delta::DeltaCheckpointInput for FixtureInput {
    fn capture_checkpoint_member(
        &mut self,
        request: &prisena_delta::DeltaCheckpointMemberRequest,
    ) -> Result<Arc<[u8]>, Self::Error> {
        use prisena_delta::DeltaInput as _;
        let bytes = self.capture(&request.relative_path, request.max_bytes)?;
        if bytes.len() as u64 != request.declared_size {
            return Err(std::io::Error::other("fixture size witness"));
        }
        Ok(bytes)
    }
}
fn bounded_leaf(fixture: &str, version: u64) -> TestResult<prisena_delta::DeltaInspection> {
    let prefix = format!("{fixture}/");
    let files = verified_official_fixtures()?
        .into_iter()
        .filter_map(|(path, bytes)| {
            path.strip_prefix(&prefix)
                .map(|p| (p.to_owned(), Arc::from(bytes)))
        })
        .collect();
    Ok(prisena_delta::inspect_with_checkpoint_replay_at_version(
        &mut FixtureInput(files),
        &prisena_delta::DeltaOpenBudget::default(),
        version,
    )?)
}
fn leaf_adds(leaf: &prisena_delta::DeltaInspection) -> TestResult<Vec<Add>> {
    leaf.active_files
        .iter()
        .map(|f| {
            if f.deletion_vector.is_some() || f.identity.deletion_vector.is_some() {
                return Err("NoDV typed input".into());
            }
            Ok(Add {
                path: f.relative_path.clone(),
                size: i64::try_from(f.size)?,
                modification_time: f
                    .modification_time
                    .ok_or("real Add modificationTime required")?,
                data_change: f.data_change,
                stats: f.stats_raw.clone(),
                partition_values: f.partition_values.clone().into_iter().collect(),
                // The leaf's empty-map representation does not retain absent-vs-empty
                // tags. Both are read-equivalent in this NoDV/no-row-tracking profile;
                // this does not assert byte/presence fidelity for absent tags.
                tags: Some(f.tags.clone().into_iter().collect()),
                deletion_vector: None,
                base_row_id: f.base_row_id.map(i64::try_from).transpose()?,
                default_row_commit_version: f
                    .default_row_commit_version
                    .map(i64::try_from)
                    .transpose()?,
                clustering_provider: f.clustering_provider.clone(),
            })
        })
        .collect()
}
fn row_scalars(batches: &[RecordBatch]) -> DfResult<Vec<Vec<datafusion::scalar::ScalarValue>>> {
    batches
        .iter()
        .flat_map(|b| {
            (0..b.num_rows()).map(move |row| {
                b.columns()
                    .iter()
                    .map(|column| datafusion::scalar::ScalarValue::try_from_array(column, row))
                    .collect()
            })
        })
        .collect()
}

#[expect(
    deprecated,
    reason = "The published full Add conversion is the trusted source oracle; hand-copying its private file constants would weaken fidelity"
)]
fn official_add(view: deltalake_core::kernel::LogicalFileView) -> Add {
    view.add_action()
}

struct TrustedInputs {
    core: Snapshot,
    kernel: Arc<KernelSnapshot>,
    adds: Vec<Add>,
}
async fn inputs(
    opened: &Opened,
    session: &SessionContext,
    version: u64,
) -> TestResult<TrustedInputs> {
    // Unmodified stock replay is an independent trusted-fixture reference only.
    let engine = DataFusionEngine::new_from_session(&session.state());
    let kernel = KernelSnapshot::builder_for("memory:///")
        .at_version(version)
        .build(engine.as_ref())?;
    let core =
        Snapshot::try_new_with_engine(engine, Url::parse("memory:///")?, Some(version)).await?;
    let adds = core
        .file_views(opened.table.log_store().as_ref(), None)
        .map_ok(official_add)
        .try_collect::<Vec<_>>()
        .await?;
    Ok(TrustedInputs { core, kernel, adds })
}
fn import(input: &TrustedInputs, adds: &[Add], control: Arc<SeedControl>) -> TestResult<Snapshot> {
    let original = input.kernel.log_segment();
    let segment = delta_kernel::log_segment::LogSegment::try_new(
        delta_kernel::log_segment::LogSegmentFiles {
            ascending_commit_files: original.listed.ascending_commit_files.clone(),
            checkpoint_parts: original.listed.checkpoint_parts.clone(),
            latest_commit_file: original.listed.latest_commit_file.clone(),
            max_published_version: original.listed.max_published_version,
            ..Default::default()
        },
        original.log_root.clone(),
        Some(input.core.version()),
        None,
    )?;
    Ok(Snapshot::try_from_reconciled_no_dv(
        &Url::parse("memory:///")?,
        input.core.version(),
        &segment,
        input.core.protocol(),
        input.core.metadata(),
        adds,
        control,
    )?)
}
fn config() -> DeltaScanConfig {
    DeltaScanConfig {
        schema_force_view_types: false,
        wrap_partition_values: false,
        enable_parquet_pushdown: false,
        ..DeltaScanConfig::new()
    }
}
async fn run(
    session: &SessionContext,
    snapshot: Snapshot,
    route: Arc<SeedContext>,
    sql: &str,
) -> TestResult<(Vec<RecordBatch>, Arc<dyn ExecutionPlan>)> {
    let provider = DeltaScanNext::new(snapshot, config())?.with_read_context(route);
    session.deregister_table("typed_data")?;
    session.register_table("typed_data", Arc::new(provider))?;
    let plan = session.sql(sql).await?.create_physical_plan().await?;
    assert!(contains_delta(&plan), "full real DeltaScanExec is required");
    let rows = collect(plan.clone(), session.task_ctx()).await?;
    Ok((rows, plan))
}

// Regenerate two real checkpoint parts from the inventoried classic source.
// This trusted fixture construction uses the stock reader only as an oracle;
// the bounded leaf separately decodes both newly written complete parts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_multipart_checkpoint_and_remove_tail_match_stock_leaf_and_typed_rows() -> TestResult {
    use datafusion::arrow::compute::concat_batches;
    use datafusion::scalar::ScalarValue;
    use parquet::arrow::ArrowWriter;
    use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

    const FIRST: &str = "_delta_log/00000000000000000010.checkpoint.0000000001.0000000002.parquet";
    const SECOND: &str = "_delta_log/00000000000000000010.checkpoint.0000000002.0000000002.parquet";
    const TAIL: &str = "_delta_log/00000000000000000011.json";
    let prefix = "simple_table_with_checkpoint/";
    let mut files = verified_official_fixtures()?
        .into_iter()
        .filter_map(|(path, bytes)| path.strip_prefix(prefix).map(|p| (p.to_owned(), bytes)))
        .collect::<BTreeMap<_, _>>();
    let original = files
        .remove("_delta_log/00000000000000000010.checkpoint.parquet")
        .ok_or("inventoried original checkpoint missing")?;
    let first_commit =
        std::str::from_utf8(files.get("_delta_log/00000000000000000000.json").unwrap())?;
    let removed = first_commit
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .find_map(|action| {
            action
                .get("add")
                .and_then(|a| a.get("path"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .ok_or("real Version0 Add missing")?;
    // The inventoried physical sources contain two zeros and values1..9;
    // commit version numbers are not physical row values. Establish that full
    // literal inventory and the removed source's0 independently of core replay.
    let mut all_values = Vec::new();
    for (path, bytes) in &files {
        if !path.starts_with("_delta_log/") && path.ends_with(".parquet") {
            let reader =
                ParquetRecordBatchReaderBuilder::try_new(Bytes::copy_from_slice(bytes))?.build()?;
            let mut values = Vec::new();
            for batch in reader {
                let batch = batch?;
                let column = batch
                    .column_by_name("version")
                    .unwrap()
                    .as_any()
                    .downcast_ref::<arrow_array::Int32Array>()
                    .unwrap();
                values.extend(column.iter().map(|v| v.unwrap()));
            }
            if path == &removed {
                assert_eq!(values, vec![0]);
            }
            all_values.extend(values);
        }
    }
    all_values.sort_unstable();
    assert_eq!(all_values, vec![0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    let builder = ParquetRecordBatchReaderBuilder::try_new(Bytes::from(original))?;
    let schema = builder.schema().clone();
    let batches = builder
        .with_batch_size(1024)
        .build()?
        .collect::<Result<Vec<_>, _>>()?;
    let checkpoint = concat_batches(&schema, &batches)?;
    assert_eq!(checkpoint.num_rows(), 13);
    for (name, count) in [("protocol", 1), ("metaData", 1), ("add", 11)] {
        let column = checkpoint.column_by_name(name).unwrap();
        assert_eq!(column.len() - column.null_count(), count);
    }
    for (path, offset, count) in [(FIRST, 0, 6), (SECOND, 6, 7)] {
        let mut bytes = Vec::new();
        let mut writer = ArrowWriter::try_new(&mut bytes, schema.clone(), None)?;
        writer.write(&checkpoint.slice(offset, count))?;
        writer.close()?;
        files.insert(path.to_owned(), bytes);
    }
    // Earlier JSON is absent, so neither stock nor leaf can silently reconstruct
    // Version10 by replaying its original complete JSON history.
    files.retain(|path, _| !path.ends_with(".json"));
    files.insert(
        "_delta_log/_last_checkpoint".into(),
        serde_json::to_vec(&json!({"version":10,"size":13,"parts":2}))?,
    );
    files.insert(
        TAIL.into(),
        serde_json::to_vec(&json!({"remove":{
            "path":removed,"deletionTimestamp":1615751717000_i64,
            "dataChange":true,"extendedFileMetadata":false
        }}))?,
    );

    let seed = Arc::new(InMemory::new());
    let mut source_sizes = BTreeMap::new();
    for (path, bytes) in &files {
        source_sizes.insert(path.clone(), bytes.len() as u64);
        seed.put(&Path::parse(path)?, bytes.clone().into()).await?;
    }
    let store = Arc::new(ReadOnlyAuditStore::new(seed));
    let location = Url::parse("memory:///")?;
    let table = deltalake::DeltaTableBuilder::from_url(location.clone())?
        .with_storage_backend(store.clone(), location)
        .with_version(11)
        .load()
        .await?;
    let opened = Opened {
        table,
        store,
        allowed_keys: Arc::new(files.keys().cloned().collect()),
        source_sizes: Arc::new(source_sizes),
    };
    let session = session(&opened, 2, 1, false)?;
    let control = SeedControl::new(&session)?;
    let input = inputs(&opened, &session, 11).await?;
    let parts = &input.kernel.log_segment().listed.checkpoint_parts;
    assert_eq!(parts.len(), 2);
    assert_eq!(
        parts
            .iter()
            .map(|p| p.filename.as_str())
            .collect::<Vec<_>>(),
        vec![
            FIRST.rsplit('/').next().unwrap(),
            SECOND.rsplit('/').next().unwrap()
        ]
    );
    let commits = &input.kernel.log_segment().listed.ascending_commit_files;
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].version, 11);
    let leaf = bounded_leaf_from_opened(&opened, 11).await?;
    let base = leaf.recipe.base.as_ref().unwrap();
    assert_eq!(base.version, 10);
    assert_eq!(
        base.instance,
        prisena_delta::DeltaCheckpointInstance::Multipart { parts: 2 }
    );
    assert_eq!(
        base.members
            .iter()
            .map(|p| (p.relative_path.as_str(), p.part))
            .collect::<Vec<_>>(),
        vec![(FIRST, Some(1)), (SECOND, Some(2))]
    );
    assert_eq!(leaf.recipe.tail.as_ref().unwrap().first_version, 11);
    assert_eq!(leaf.recipe.tail.as_ref().unwrap().last_version, 11);
    assert_eq!(leaf.active_files.len(), 10);
    assert_eq!(input.adds.len(), 10);
    assert!(!leaf.active_files.iter().any(|a| a.relative_path == removed));
    let active = leaf_adds(&leaf)?;
    let expected_paths = input
        .adds
        .iter()
        .map(|a| a.path.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        active
            .iter()
            .map(|a| a.path.as_str())
            .collect::<BTreeSet<_>>(),
        expected_paths
    );
    let typed = import(&input, &active, control.clone())?;
    assert_eq!(typed.metadata(), input.core.metadata());
    assert_eq!(typed.protocol(), input.core.protocol());
    assert_eq!(typed.version(), 11);
    let reference = DeltaScanNext::new(input.core.clone(), config())?
        .with_read_context(Arc::new(RoutingContext::new(&opened, Refusal::None)));
    session.register_table("reference_data", Arc::new(reference))?;
    let stock_rows = session
        .sql("SELECT version FROM reference_data ORDER BY version")
        .await?
        .collect()
        .await?;
    let expected_rows = (0..10)
        .map(|v| vec![ScalarValue::Int32(Some(v))])
        .collect::<Vec<_>>();
    assert_eq!(row_scalars(&stock_rows)?, expected_rows);
    let route = Arc::new(SeedContext::new(&opened, control.clone()));
    let (actual, plan) = run(
        &session,
        typed,
        route.clone(),
        "SELECT version FROM typed_data ORDER BY version",
    )
    .await?;
    assert_eq!(row_scalars(&actual)?, expected_rows);
    assert!(!format!("{plan:?}").contains("DeltaScanMetaExec"));
    assert_eq!(route.forbidden_io.load(Ordering::SeqCst), 0);
    assert_eq!(route.activities.active.load(Ordering::SeqCst), 0);
    // Removing a real part cannot succeed via the deliberately absent history.
    files.remove(SECOND);
    assert!(
        prisena_delta::inspect_with_checkpoint_replay_at_version(
            &mut FixtureInput(files.into_iter().map(|(p, b)| (p, Arc::from(b))).collect()),
            &prisena_delta::DeltaOpenBudget::default(),
            11
        )
        .is_err()
    );
    session.deregister_table("reference_data")?;
    session.deregister_table("typed_data")?;
    drop((
        actual, plan, stock_rows, leaf, active, input, route, control,
    ));
    assert_eq!(session.runtime_env().memory_pool.reserved(), 0);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn original_json_v1_checkpoint_v2_sidecars_keep_real_configuration_without_metadata_io()
-> TestResult {
    for (fixture, version) in [
        ("simple_table_with_checkpoint", 0),
        ("simple_table_with_checkpoint", 10),
        ("checkpoint-v2-table", 6),
        ("checkpoint-v2-table", 8),
        ("checkpoint-v2-table", 9),
    ] {
        let opened = open(fixture, version, Mutation::None).await?;
        let session = session(&opened, 2, 1, false)?;
        let control = SeedControl::new(&session)?; // before fresh typed input copies
        let input = inputs(&opened, &session, version).await?;
        let leaf = bounded_leaf(fixture, version)?;
        assert_eq!(leaf.version, input.core.version());
        assert_eq!(leaf.metadata.id, input.core.metadata().id());
        assert_eq!(
            leaf.metadata.created_time,
            input.core.metadata().created_time()
        );
        assert_eq!(
            leaf.metadata.schema.raw,
            *input.core.metadata().schema_string()
        );
        assert_eq!(
            leaf.protocol.min_reader_version as i32,
            input.core.protocol().min_reader_version()
        );
        assert_eq!(
            leaf.protocol.min_writer_version as i32,
            input.core.protocol().min_writer_version()
        );
        assert_eq!(leaf.metadata.name.as_deref(), input.core.metadata().name());
        assert_eq!(
            leaf.metadata.description.as_deref(),
            input.core.metadata().description()
        );
        assert_eq!(
            leaf.metadata.partition_columns,
            input.core.metadata().partition_columns()
        );
        assert_eq!(
            leaf.metadata.configuration.len(),
            input.core.metadata().configuration().len()
        );
        for (key, value) in &leaf.metadata.configuration {
            assert_eq!(
                value.as_ref(),
                input.core.metadata().configuration().get(key)
            );
        }
        for file in &leaf.active_files {
            let official = input
                .adds
                .iter()
                .find(|a| a.path == file.relative_path)
                .unwrap();
            assert_eq!(official.size as u64, file.size);
            assert_eq!(Some(official.modification_time), file.modification_time);
            assert_eq!(
                official.partition_values,
                file.partition_values.clone().into_iter().collect()
            );
        }
        let active = leaf_adds(&leaf)?;
        let typed = import(&input, &active, control.clone())?;
        assert_eq!(typed.version(), input.core.version());
        assert_eq!(typed.protocol(), input.core.protocol());
        assert_eq!(typed.metadata(), input.core.metadata());
        assert_eq!(typed.schema(), input.core.schema());
        assert!(
            serde_json::to_vec(&typed).is_err(),
            "process-only seed cannot become trusted serde"
        );
        let mut expected = active.iter().map(|a| a.path.clone()).collect::<Vec<_>>();
        expected.sort();
        let retained = typed
            .file_views(opened.table.log_store().as_ref(), None)
            .map_ok(official_add)
            .try_collect::<Vec<_>>()
            .await?;
        let mut observed = retained.iter().map(|a| a.path.clone()).collect::<Vec<_>>();
        observed.sort();
        assert_eq!(observed, expected);
        for add in &active {
            let got = retained.iter().find(|a| a.path == add.path).unwrap();
            assert_eq!(got.partition_values, add.partition_values);
            assert_eq!(got.stats, add.stats);
            assert_eq!(got.tags, add.tags);
        }
        let selected = if fixture == "checkpoint-v2-table" {
            "id, name"
        } else {
            "version"
        };
        let order = if fixture == "checkpoint-v2-table" {
            "id"
        } else {
            "version"
        };
        let reference = DeltaScanNext::new(input.core.clone(), config())?
            .with_read_context(Arc::new(RoutingContext::new(&opened, Refusal::None)));
        session.register_table("reference_data", Arc::new(reference))?;
        let expected_rows = session
            .sql(&format!(
                "SELECT {selected} FROM reference_data ORDER BY {order}"
            ))
            .await?
            .collect()
            .await?;
        let route = Arc::new(SeedContext::new(&opened, control.clone()));
        let (actual, plan) = run(
            &session,
            typed,
            route.clone(),
            &format!("SELECT {selected} FROM typed_data ORDER BY {order}"),
        )
        .await?;
        assert_eq!(row_scalars(&actual)?, row_scalars(&expected_rows)?);
        assert!(!format!("{plan:?}").contains("DeltaScanMetaExec"));
        session.deregister_table("reference_data")?;
        assert_eq!(route.forbidden_io.load(Ordering::SeqCst), 0);
        assert_eq!(route.activities.active.load(Ordering::SeqCst), 0);
        session.deregister_table("typed_data")?;
        drop((
            actual,
            plan,
            expected_rows,
            retained,
            expected,
            observed,
            leaf,
            active,
            input,
            route,
            control,
        ));
        assert_eq!(session.runtime_env().memory_pool.reserved(), 0);
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_stats_keeps_genuine_bad_raw_stats_but_count_reads_physical_rows() -> TestResult {
    let opened = open("simple_table_with_checkpoint", 10, Mutation::None).await?;
    let session = session(&opened, 2, 1, false)?;
    let control = SeedControl::new(&session)?;
    let mut input = inputs(&opened, &session, 10).await?;
    // Deliberately contradictory/unparseable declarations prove no hidden stats
    // JSON parsing, pruning or COUNT shortcut. These are explicit test mutations.
    for (index, add) in input.adds.iter_mut().enumerate() {
        add.stats = Some(if index == 0 {
            "{not-json".into()
        } else {
            "{\"numRecords\":9999}".into()
        });
    }
    let typed = import(&input, &input.adds, control.clone())?;
    let route = Arc::new(SeedContext::new(&opened, control.clone()));
    let (rows, _) = run(
        &session,
        typed,
        route.clone(),
        "SELECT COUNT(*) FROM typed_data WHERE version >= 0",
    )
    .await?;
    assert_eq!(
        scalar(&rows),
        input.adds.len() as i64,
        "each inventoried source contains one physical row"
    );
    assert_eq!(route.forbidden_io.load(Ordering::SeqCst), 0);
    assert_eq!(route.activities.active.load(Ordering::SeqCst), 0);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn empty_seed_requires_actual_activity_and_keeps_delta_exec_without_reader() -> TestResult {
    let opened = open_generated_empty().await?;
    let session = session(&opened, 2, 1, false)?;
    let control = SeedControl::new(&session)?;
    let input = inputs(&opened, &session, 0).await?;
    assert!(input.adds.is_empty());
    assert_eq!(input.core.metadata().created_time(), None);
    assert_eq!(
        input.core.reconciled_seed_file_count(),
        None,
        "stock is no process seed"
    );
    let typed = import(&input, &[], control.clone())?;
    assert_eq!(typed.reconciled_seed_file_count(), Some(0));
    assert!(typed.reconciled_seed_path().is_none());
    assert!(typed.reconciled_seed_child_array_references().is_none());
    let route = Arc::new(SeedContext::new(&opened, control.clone()));
    let (rows, plan) = run(
        &session,
        typed,
        route.clone(),
        "SELECT COUNT(*) FROM typed_data",
    )
    .await?;
    assert_eq!(scalar(&rows), 0);
    assert!(format!("{plan:?}").contains("EmptyExec"));
    assert!(
        !route
            .route
            .snapshot_events()
            .iter()
            .any(|e| matches!(e, Event::ReaderCreated(..)))
    );
    let mut missing = SeedContext::new(&opened, control.clone());
    missing.allow_activity = false;
    let typed = import(&input, &[], control.clone())?;
    assert!(
        run(
            &session,
            typed,
            Arc::new(missing),
            "SELECT COUNT(*) FROM typed_data"
        )
        .await
        .err()
        .unwrap()
        .to_string()
        .contains("owned metadata activity")
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn admission_fixed_version_and_every_constructor_checkpoint_refuse_without_retroactive_payment()
-> TestResult {
    let opened = open("simple_table_with_checkpoint", 0, Mutation::None).await?;
    let session = session(&opened, 2, 1, false)?;
    let control = SeedControl::new(&session)?;
    let input = inputs(&opened, &session, 0).await?;
    let typed = import(&input, &input.adds, control.clone())?;
    drop(typed);
    let checks = control.checks.swap(0, Ordering::SeqCst);
    for ordinal in 0..checks {
        *control.fail_at.lock().unwrap() = Some(ordinal);
        control.checks.store(0, Ordering::SeqCst);
        assert!(
            import(&input, &input.adds, control.clone())
                .err()
                .unwrap()
                .to_string()
                .contains("original typed checkpoint")
        );
    }
    *control.fail_at.lock().unwrap() = None;
    control.reject.store(true, Ordering::SeqCst);
    assert!(
        import(&input, &input.adds, control.clone())
            .err()
            .unwrap()
            .to_string()
            .contains("original typed admission")
    );
    control.reject.store(false, Ordering::SeqCst);
    assert!(
        Snapshot::try_from_reconciled_no_dv(
            &Url::parse("memory:///")?,
            1,
            input.kernel.log_segment(),
            input.core.protocol(),
            input.core.metadata(),
            &input.adds,
            control.clone()
        )
        .is_err()
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn aborting_the_awaiter_does_not_drop_the_running_metadata_activity() -> TestResult {
    let opened = open("simple_table_with_checkpoint", 0, Mutation::None).await?;
    let session = session(&opened, 2, 1, false)?;
    let control = SeedControl::new(&session)?;
    let input = inputs(&opened, &session, 0).await?;
    let typed = import(&input, &input.adds, control.clone())?;
    let route = Arc::new(SeedContext::new(&opened, control.clone()));
    let (entered_tx, entered_rx) = mpsc::sync_channel(1);
    let gate = Arc::new(AdmissionGate {
        entered: entered_tx,
        released: Mutex::new(false),
        release_changed: Condvar::new(),
    });
    let _release = GateRelease(gate.clone());
    *route.activities.gate.lock().unwrap() = Some(gate.clone());
    let provider = Arc::new(DeltaScanNext::new(typed, config())?.with_read_context(route.clone()));
    let task = tokio::spawn(async move { provider.scan(&session.state(), None, &[], None).await });
    tokio::task::spawn_blocking(move || entered_rx.recv_timeout(Duration::from_secs(10))).await??;
    task.abort();
    let _ = task.await;
    assert_eq!(
        route.activities.active.load(Ordering::SeqCst),
        1,
        "actual blocking closure still owns the activity"
    );
    route.activities.cancelled.store(true, Ordering::SeqCst);
    gate.release();
    tokio::time::timeout(Duration::from_secs(10), async {
        while route.activities.active.load(Ordering::SeqCst) != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    Ok(())
}

async fn open_generated_partitions_and_evolution(sensitive_paths: bool) -> TestResult<Opened> {
    use arrow_array::ArrayRef;
    use arrow_schema::{DataType, Field, Schema};
    use parquet::arrow::ArrowWriter;
    let memory = Arc::new(InMemory::new());
    let mut keys = BTreeSet::new();
    let mut sizes = BTreeMap::new();
    let mut actions = vec![json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}})];
    let schema = |evolved: bool| {
        let mut fields = vec![
            json!({"name":"id","type":"long","nullable":true,"metadata":{}}),
            json!({"name":"region","type":"string","nullable":true,"metadata":{}}),
        ];
        if evolved {
            fields.push(json!({"name":"extra","type":"string","nullable":true,"metadata":{}}));
        }
        json!({"type":"struct","fields":fields})
    };
    let metadata = |evolved| {
        json!({"metaData":{"id":"typed-partition-evolution",
        "format":{"provider":"parquet","options":{}},"schemaString":schema(evolved).to_string(),
        "partitionColumns":["region"],"configuration":{}}})
    };
    actions.push(metadata(false));
    let mut removes = Vec::new();
    let mut readd = None;
    for (index, region) in [Some("a"), None, Some(""), Some("null"), Some("deleted")]
        .into_iter()
        .enumerate()
    {
        // Genuine source spelling has URI-sensitive characters. Add's actual
        // existing serializer encodes once; no test copy of its codec exists.
        let path = if sensitive_paths {
            format!("part {index}%25%252F#?.parquet")
        } else {
            format!("part-{index}.parquet")
        };
        let arrow_schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, true)]));
        let batch = RecordBatch::try_new(
            arrow_schema.clone(),
            vec![Arc::new(Int64Array::from(vec![index as i64 + 1])) as ArrayRef],
        )?;
        let mut data = Vec::new();
        let mut writer = ArrowWriter::try_new(&mut data, arrow_schema, None)?;
        writer.write(&batch)?;
        writer.close()?;
        let add = Add {
            path: path.clone(),
            size: data.len() as i64,
            modification_time: 12,
            data_change: true,
            partition_values: std::collections::HashMap::from([(
                "region".into(),
                region.map(str::to_owned),
            )]),
            stats: Some("{\"numRecords\":9999}".into()),
            ..Default::default()
        };
        let value = serde_json::to_value(add)?;
        if index == 0 {
            readd = Some(json!({"add": value.clone()}));
        }
        if matches!(index, 0 | 4) {
            removes.push(
                json!({"remove":{"path":value["path"],"deletionTimestamp":13,"dataChange":true}}),
            );
        }
        // The admission hook receives an encoded URL path; the data factory
        // receives the decoded object-store key. Both identities are exact and
        // come from the official Add serializer, not a test codec or fallback.
        let admitted_url_key = value["path"].as_str().unwrap().to_owned();
        actions.push(json!({"add": value}));
        sizes.insert(admitted_url_key, data.len() as u64);
        keys.insert(path.clone());
        memory.put(&Path::parse(path)?, data.into()).await?;
    }
    for (version, values) in [
        (0, actions),
        (1, removes),
        (2, vec![metadata(true), readd.unwrap()]),
    ] {
        let path = format!("_delta_log/{version:020}.json");
        let data = values
            .into_iter()
            .map(|v| v.to_string() + "\n")
            .collect::<String>()
            .into_bytes();
        sizes.insert(path.clone(), data.len() as u64);
        keys.insert(path.clone());
        memory.put(&Path::parse(path)?, data.into()).await?;
    }
    let store = Arc::new(ReadOnlyAuditStore::new(memory));
    let location = Url::parse("memory:///")?;
    let table = deltalake::DeltaTableBuilder::from_url(location.clone())?
        .with_storage_backend(store.clone(), location)
        .with_version(2)
        .load()
        .await?;
    Ok(Opened {
        table,
        store,
        allowed_keys: Arc::new(keys),
        source_sizes: Arc::new(sizes),
    })
}

fn assert_generated_rows(batches: &[RecordBatch], ids: &[i64]) -> DfResult<()> {
    use datafusion::scalar::ScalarValue;
    let actual = row_scalars(batches)?
        .into_iter()
        .map(|row| {
            assert_eq!(row.len(), 3);
            Ok(vec![
                row[0].cast_to(&arrow_schema::DataType::Int64)?,
                row[1].cast_to(&arrow_schema::DataType::Utf8)?,
                row[2].cast_to(&arrow_schema::DataType::Utf8)?,
            ])
        })
        .collect::<DfResult<Vec<_>>>()?;
    let expected = ids
        .iter()
        .map(|&id| {
            let partition = match id {
                1 => Some("a"),
                2 => None,
                3 => Some(""),
                4 => Some("null"),
                _ => panic!("trusted absolute oracle ID"),
            };
            vec![
                ScalarValue::Int64(Some(id)),
                ScalarValue::Utf8(partition.map(str::to_owned)),
                ScalarValue::Utf8(None),
            ]
        })
        .collect::<Vec<_>>();
    assert_eq!(
        actual, expected,
        "absolute source rows, partitions and nullable evolution"
    );
    Ok(())
}
fn assert_generated_schema_and_active(input: &TrustedInputs) -> TestResult {
    assert_eq!(input.core.version(), 2);
    assert_eq!(
        input.adds.len(),
        4,
        "official active inventory is nonempty and complete"
    );
    assert_eq!(
        serde_json::from_str::<Value>(input.core.metadata().schema_string())?,
        json!({"type":"struct","fields":[
            {"name":"id","type":"long","nullable":true,"metadata":{}},
            {"name":"region","type":"string","nullable":true,"metadata":{}},
            {"name":"extra","type":"string","nullable":true,"metadata":{}}
        ]})
    );
    let mut partitions = input
        .adds
        .iter()
        .map(|a| a.partition_values.get("region").unwrap().clone())
        .collect::<Vec<_>>();
    partitions.sort();
    assert_eq!(
        partitions,
        vec![None, Some("".into()), Some("a".into()), Some("null".into())]
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn official_string_partitions_nullable_evolution_and_encoded_paths_keep_full_residual_before_limit()
-> TestResult {
    let opened = open_generated_partitions_and_evolution(true).await?;
    let session = session(&opened, 2, 1, false)?;
    let control = SeedControl::new(&session)?;
    let input = inputs(&opened, &session, 2).await?;
    assert_generated_schema_and_active(&input)?;
    let expected = DeltaScanNext::new(input.core.clone(), config())?
        .with_read_context(Arc::new(RoutingContext::new(&opened, Refusal::None)));
    session.register_table("reference_data", Arc::new(expected))?;
    let all_reference = session
        .sql("SELECT id,region,extra FROM reference_data ORDER BY id")
        .await?
        .collect()
        .await?;
    assert_generated_rows(&all_reference, &[1, 2, 3, 4])?;
    let typed = import(&input, &input.adds, control.clone())?;
    let all_route = Arc::new(SeedContext::new(&opened, control.clone()));
    let (all_typed, _) = run(
        &session,
        typed,
        all_route.clone(),
        "SELECT id,region,extra FROM typed_data ORDER BY id",
    )
    .await?;
    assert_generated_rows(&all_typed, &[1, 2, 3, 4])?;
    assert_eq!(all_route.forbidden_io.load(Ordering::SeqCst), 0);
    assert_eq!(all_route.activities.active.load(Ordering::SeqCst), 0);
    for (filter, ids) in [
        ("TRUE", &[1, 2][..]),
        ("region IS NULL", &[2][..]),
        ("region = ''", &[3][..]),
        ("region = 'null'", &[4][..]),
        ("region = 'a'", &[1][..]),
        ("region = 'deleted'", &[][..]),
    ] {
        let expected = session
            .sql(&format!(
                "SELECT id,region,extra FROM reference_data WHERE {filter} ORDER BY id LIMIT 2"
            ))
            .await?
            .collect()
            .await?;
        assert_generated_rows(&expected, ids)?;
        let typed = import(&input, &input.adds, control.clone())?;
        assert_eq!(
            typed
                .file_views(opened.table.log_store().as_ref(), None)
                .try_collect::<Vec<_>>()
                .await?
                .len(),
            4
        );
        let route = Arc::new(SeedContext::new(&opened, control.clone()));
        let (actual, _) = run(
            &session,
            typed,
            route.clone(),
            &format!("SELECT id,region,extra FROM typed_data WHERE {filter} ORDER BY id LIMIT 2"),
        )
        .await?;
        assert_generated_rows(&actual, ids)?;
        assert_eq!(row_scalars(&actual)?, row_scalars(&expected)?, "{filter}");
        assert_eq!(route.forbidden_io.load(Ordering::SeqCst), 0);
        assert_eq!(route.activities.active.load(Ordering::SeqCst), 0);
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cloned_builder_cannot_reenable_stats_or_bypass_checked_activity_and_context() -> TestResult
{
    let opened = open("simple_table_with_checkpoint", 0, Mutation::None).await?;
    let session = session(&opened, 2, 1, false)?;
    let control = SeedControl::new(&session)?;
    let input = inputs(&opened, &session, 0).await?;
    let typed = import(&input, &input.adds, control.clone())?;
    let engine: Arc<dyn Engine> = Arc::new(DenyIoEngine {
        io: Arc::new(DenyIo(Arc::default())),
        #[cfg(feature = "checked-data")]
        control_probe: None,
    });
    let scan = typed
        .clone()
        .into_scan_builder()
        .with_skip_stats(false)
        .with_kernel_all_struct_stats()
        .build()?;
    let failure = scan
        .scan_metadata(engine)
        .try_collect::<Vec<_>>()
        .await
        .err()
        .unwrap();
    assert!(failure.to_string().contains("checked owned-seed route"));
    let bare = DeltaScanNext::new(typed, config())?;
    assert!(
        bare.scan(&session.state(), None, &[], None)
            .await
            .err()
            .unwrap()
            .to_string()
            .contains("context")
    );
    Ok(())
}

#[test]
fn queued_metadata_owner_registers_before_start_and_preserves_original_stop_after_release()
-> TestResult {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(1)
        .enable_all()
        .build()?;
    let (provider, session, route) = runtime.block_on(async {
        let opened = open("simple_table_with_checkpoint", 0, Mutation::None).await?;
        let session = Arc::new(session(&opened, 2, 1, false)?);
        let control = SeedControl::new(&session)?;
        let input = inputs(&opened, &session, 0).await?;
        let typed = import(&input, &input.adds, control.clone())?;
        let route = Arc::new(SeedContext::new(&opened, control.clone()));
        let provider = DeltaScanNext::new(typed, config())?.with_read_context(route.clone());
        Ok::<_, Box<dyn Error + Send + Sync>>((provider, session, route))
    })?;
    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let (release_tx, release_rx) = mpsc::sync_channel(1);
    let blocker = runtime.spawn_blocking(move || {
        started_tx.send(()).unwrap();
        release_rx.recv().unwrap();
    });
    started_rx.recv_timeout(Duration::from_secs(10))?;
    let actual_session = session.clone();
    let task = runtime.spawn(async move {
        provider
            .scan(&actual_session.state(), None, &[], None)
            .await
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while route.activities.active.load(Ordering::SeqCst) == 0 {
        if std::time::Instant::now() >= deadline {
            return Err("metadata registration deadline".into());
        }
        std::thread::yield_now();
    }
    assert_eq!(
        route.activities.starts.load(Ordering::SeqCst),
        0,
        "the sole blocking slot is genuinely occupied"
    );
    route.activities.cancelled.store(true, Ordering::SeqCst);
    release_tx.send(())?;
    let error = runtime
        .block_on(async {
            blocker.await?;
            task.await
        })?
        .err()
        .unwrap();
    assert!(
        error
            .to_string()
            .contains("original metadata activity stop")
    );
    assert_eq!(route.activities.active.load(Ordering::SeqCst), 0);
    drop(error);
    drop(route);
    assert_eq!(session.runtime_env().memory_pool.reserved(), 0);
    Ok(())
}

const ERROR_CREDIT: usize = 4096;
#[derive(Debug)]
struct OriginalMetadataError {
    identity: Arc<()>,
    dropped: Arc<AtomicBool>,
    // An exact split of the original caller's reservation, not new credit.
    _credit: MemoryReservation,
}
impl std::fmt::Display for OriginalMetadataError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("original metadata activity owning failure")
    }
}
impl Error for OriginalMetadataError {}
impl Drop for OriginalMetadataError {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}
fn original_error_in_chain(error: &(dyn Error + 'static), identity: &Arc<()>) -> bool {
    let mut next = Some(error);
    while let Some(error) = next {
        if error
            .downcast_ref::<OriginalMetadataError>()
            .is_some_and(|e| Arc::ptr_eq(&e.identity, identity))
        {
            return true;
        }
        next = error.source();
    }
    false
}
async fn exercise_original_metadata_error(registration: bool) -> TestResult {
    let opened = open("simple_table_with_checkpoint", 0, Mutation::None).await?;
    let session = session(&opened, 2, 1, false)?;
    let control = SeedControl::new(&session)?;
    let input = inputs(&opened, &session, 0).await?;
    let typed = import(&input, &input.adds, control.clone())?;
    let route = Arc::new(SeedContext::new(&opened, control.clone()));
    let identity = Arc::new(());
    let dropped = Arc::new(AtomicBool::new(false));
    let credit = control.payment.0.lock().unwrap().split(ERROR_CREDIT);
    let failure = OriginalMetadataError {
        identity: identity.clone(),
        dropped: dropped.clone(),
        _credit: credit,
    };
    if registration {
        *route.activities.registration_failure.lock().unwrap() = Some(failure);
    } else {
        *route.activities.failure.lock().unwrap() = Some(failure);
    }
    let provider = DeltaScanNext::new(typed, config())?.with_read_context(route.clone());
    // Public whole-provider path includes the actual queued metadata closure.
    let error = provider
        .scan(&session.state(), None, &[], None)
        .await
        .err()
        .unwrap();
    assert_eq!(route.activities.active.load(Ordering::SeqCst), 0);
    assert_eq!(
        route.activities.starts.load(Ordering::SeqCst),
        usize::from(!registration)
    );
    assert!(route.activities.failure.lock().unwrap().is_none());
    assert!(
        route
            .activities
            .registration_failure
            .lock()
            .unwrap()
            .is_none()
    );
    drop(provider);
    drop(input);
    drop(route);
    drop(control);
    let remaining = session.runtime_env().memory_pool.reserved();
    assert!(
        original_error_in_chain(&error, &identity),
        "original concrete owning error was lost; reserved={remaining}, dropped={}",
        dropped.load(Ordering::SeqCst)
    );
    assert!(!dropped.load(Ordering::SeqCst));
    assert_eq!(
        remaining, ERROR_CREDIT,
        "source cleanup is separate from error last-Drop"
    );
    drop(error);
    assert!(dropped.load(Ordering::SeqCst));
    assert_eq!(session.runtime_env().memory_pool.reserved(), 0);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn original_metadata_activity_error_keeps_its_type_and_original_credit_until_last_drop()
-> TestResult {
    exercise_original_metadata_error(false).await
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn original_metadata_registration_error_keeps_its_type_and_original_credit_until_last_drop()
-> TestResult {
    exercise_original_metadata_error(true).await
}

async fn bounded_leaf_from_opened(
    opened: &Opened,
    version: u64,
) -> TestResult<prisena_delta::DeltaInspection> {
    let metadata = opened
        .source_sizes
        .iter()
        .filter(|(p, _)| p.starts_with("_delta_log/"))
        .collect::<Vec<_>>();
    assert!(metadata.len() <= 128);
    assert!(metadata.iter().map(|(_, size)| **size).sum::<u64>() <= 8 * 1024 * 1024);
    let mut files = BTreeMap::new();
    for (path, size) in metadata {
        let bytes = opened
            .store
            .get(&Path::from(path.as_str()))
            .await?
            .bytes()
            .await?;
        assert_eq!(bytes.len() as u64, *size);
        files.insert(path.clone(), Arc::from(bytes.as_ref()));
    }
    Ok(prisena_delta::inspect_with_checkpoint_replay_at_version(
        &mut FixtureInput(files),
        &prisena_delta::DeltaOpenBudget::default(),
        version,
    )?)
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bounded_leaf_remove_then_same_path_readd_and_evolution_match_official_fixed_version_rows()
-> TestResult {
    // Safe names remain inside the leaf's existing path policy. The separate
    // URI-sensitive core-only instance is not called native/leaf acceptance.
    let opened = open_generated_partitions_and_evolution(false).await?;
    let session = session(&opened, 2, 1, false)?;
    let control = SeedControl::new(&session)?;
    let input = inputs(&opened, &session, 2).await?;
    let leaf = bounded_leaf_from_opened(&opened, 2).await?;
    assert_generated_schema_and_active(&input)?;
    assert_eq!(leaf.version, 2);
    assert_eq!(
        leaf.metadata.schema.raw,
        *input.core.metadata().schema_string()
    );
    assert_eq!(leaf.active_files.len(), 4);
    assert_eq!(
        serde_json::from_str::<Value>(&leaf.metadata.schema.raw)?,
        serde_json::from_str::<Value>(input.core.metadata().schema_string())?
    );
    let leaf_partitions = leaf
        .active_files
        .iter()
        .map(|f| {
            (
                f.relative_path.clone(),
                f.partition_values.get("region").unwrap().clone(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(
        leaf_partitions,
        BTreeMap::from([
            ("part-0.parquet".into(), Some("a".into())),
            ("part-1.parquet".into(), None),
            ("part-2.parquet".into(), Some("".into())),
            ("part-3.parquet".into(), Some("null".into())),
        ])
    );
    assert!(
        !leaf
            .active_files
            .iter()
            .any(|f| f.relative_path == "part-4.parquet")
    );
    let readded = leaf
        .active_files
        .iter()
        .find(|f| f.relative_path == "part-0.parquet")
        .unwrap();
    assert_eq!(readded.added_version, Some(2));
    assert_eq!(
        leaf.history
            .iter()
            .find(|c| c.version == 1)
            .unwrap()
            .counts
            .remove,
        2
    );
    let active = leaf_adds(&leaf)?;
    let typed = import(&input, &active, control.clone())?;
    assert_eq!(
        typed
            .file_views(opened.table.log_store().as_ref(), None)
            .try_collect::<Vec<_>>()
            .await?
            .len(),
        4
    );
    let reference = DeltaScanNext::new(input.core.clone(), config())?
        .with_read_context(Arc::new(RoutingContext::new(&opened, Refusal::None)));
    session.register_table("reference_data", Arc::new(reference))?;
    let expected = session
        .sql("SELECT id,region,extra FROM reference_data ORDER BY id")
        .await?
        .collect()
        .await?;
    let route = Arc::new(SeedContext::new(&opened, control.clone()));
    let (actual, _) = run(
        &session,
        typed,
        route.clone(),
        "SELECT id,region,extra FROM typed_data ORDER BY id",
    )
    .await?;
    assert_generated_rows(&expected, &[1, 2, 3, 4])?;
    assert_generated_rows(&actual, &[1, 2, 3, 4])?;
    assert_eq!(row_scalars(&actual)?, row_scalars(&expected)?);
    let ids = actual
        .iter()
        .flat_map(|b| {
            let a = b.column(0).as_any().downcast_ref::<Int64Array>().unwrap();
            (0..a.len()).map(move |row| a.value(row))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec![1, 2, 3, 4],
        "physical file5 is tombstoned, file1 was genuinely re-added"
    );
    assert_eq!(route.forbidden_io.load(Ordering::SeqCst), 0);
    assert_eq!(route.activities.active.load(Ordering::SeqCst), 0);
    Ok(())
}

#[cfg(feature = "checked-data")]
#[path = "metadata_control_layout_tests.rs"]
mod control_layout_tests;

#[cfg(feature = "checked-data")]
#[path = "preview_fsc_clone_tests.rs"]
mod preview_fsc_clone_tests;
