//! Candidate checks only. No native adoption/SourceOrigin/total quote claim.
//! The real fixture store has local `file:///` URL identity, backed by the
//! explicitly registered finite InMemory audit store. It proves clone geometry,
//! NOT native filesystem closure or held-FD/revision authority.
use super::*;
use crate::allocation_probe::{self, Trace};
use crate::checked_file_source::PreviewFscFixtureSource;
use datafusion::common::stats::Precision;
use datafusion::common::{ColumnStatistics, ScalarValue};
use datafusion::execution::TaskContext;
use datafusion::physical_optimizer::{PhysicalOptimizerRule, limit_pushdown::LimitPushdown};
use datafusion::physical_plan::{PlanProperties, limit::GlobalLimitExec};
use datafusion_datasource::file_groups::FileGroup;
use datafusion_datasource::file_scan_config::FileScanConfig;
use datafusion_datasource::source::{DataSource, DataSourceExec};
use deltalake_core::delta_datafusion::native_layout::{self, ReconciledInputLayout};
use deltalake_core::delta_datafusion::{DeltaFileSource, DeltaFileSourceRequest};
use std::alloc::Layout;
use std::sync::Weak;

#[derive(Debug)]
struct LocalContext {
    seed: SeedContext,
    file: PreviewFscFixtureSource,
    sizes: Arc<BTreeMap<String, u64>>,
}
impl DeltaReadContext for LocalContext {
    fn checkpoint(&self) -> DfResult<()> {
        self.seed.checkpoint()?;
        self.file.checkpoint()
    }
    fn metadata_activity(&self) -> DfResult<Option<Box<dyn DeltaMetadataActivity>>> {
        self.seed.metadata_activity()
    }
    fn kernel_engine(&self, session: &dyn Session) -> DfResult<Arc<dyn Engine>> {
        self.file.validate_session(session)?;
        self.seed.kernel_engine(session)
    }
    fn validate_execution(&self, actual: &TaskContext) -> DfResult<()> {
        self.file.validate_execution(actual)
    }
    fn bind_execution_task(&self, actual: &Arc<TaskContext>) -> DfResult<()> {
        self.file.bind(actual)
    }
    fn parquet_reader_factory(
        &self,
        _: &dyn Session,
        _: &ObjectStoreUrl,
    ) -> DfResult<Arc<dyn ParquetFileReaderFactory>> {
        Err(DataFusionError::Plan(
            "original checked custom source is required".into(),
        ))
    }
    fn deletion_vector_metadata<'a>(
        &'a self,
        _: &'a dyn Session,
        _: &'a ObjectStoreUrl,
        _: &'a ObjectMeta,
    ) -> BoxFuture<'a, DfResult<Arc<ParquetMetaData>>> {
        Box::pin(async { Err(DataFusionError::Plan("NoDV fixture".into())) })
    }
    fn admit_deletion_vector(&self, _: &Url, _: &DeletionVectorDescriptor) -> DfResult<()> {
        Err(DataFusionError::Plan("NoDV fixture".into()))
    }
    fn admit_data_file(&self, url: &Url, bytes: u64) -> DfResult<()> {
        let path = Path::from_url_path(url.path())?;
        if url.scheme() != "file"
            || url.host_str().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || self.sizes.get(path.as_ref()) != Some(&bytes)
        {
            return Err(DataFusionError::Plan(
                "unknown exact local fixture Add".into(),
            ));
        }
        Ok(())
    }
    fn file_source(
        &self,
        session: &dyn Session,
        request: DeltaFileSourceRequest<'_>,
    ) -> DfResult<DeltaFileSource> {
        self.checkpoint()?;
        if request.store_url.as_str() != "file:///" {
            return Err(DataFusionError::Plan("one local store required".into()));
        }
        Ok(DeltaFileSource::FileSource(
            self.file.source(request.table_schema.clone(), session)?,
        ))
    }
}

// Actual inventoried classic fixture, official stock replay -> official typed
// NoStats import. Root/location remain file:/// consistently in log members,
// kernel Snapshot, reconciled seed and actual generated FileScanConfig.
struct Fixture {
    session: SessionContext,
    control: Arc<SeedControl>,
    context: Arc<LocalContext>,
    provider: Arc<DeltaScanNext>,
    actual: Arc<TaskContext>,
    input: ReconciledInputLayout,
}
async fn fixture() -> TestResult<Fixture> {
    fixture_with_partition(false).await
}
async fn fixture_with_partition(partitioned: bool) -> TestResult<Fixture> {
    let memory = Arc::new(InMemory::new());
    let mut sizes = BTreeMap::new();
    let mut keys = BTreeSet::new();
    if partitioned {
        // Existing tracked generator: genuine five-file nullable String
        // partition source at V0. Later evolution commits are present but V0
        // selection is explicit; no remapped/fabricated PartitionedFile exists.
        let generated = open_generated_partitions_and_evolution(false).await?;
        for relative in generated.allowed_keys.iter() {
            let bytes = generated
                .store
                .get(&Path::parse(relative)?)
                .await?
                .bytes()
                .await?;
            sizes.insert(relative.clone(), bytes.len() as u64);
            keys.insert(relative.clone());
            memory.put(&Path::parse(relative)?, bytes.into()).await?;
        }
    } else {
        for (path, bytes) in verified_official_fixtures()? {
            if let Some(relative) = path.strip_prefix("simple_table_with_checkpoint/") {
                sizes.insert(relative.to_owned(), bytes.len() as u64);
                keys.insert(relative.to_owned());
                memory.put(&Path::from(relative), bytes.into()).await?;
            }
        }
    }
    let store = Arc::new(ReadOnlyAuditStore::new(memory));
    let location = Url::parse("file:///")?;
    let table = deltalake::DeltaTableBuilder::from_url(location.clone())?
        .with_storage_backend(store.clone(), location.clone())
        .with_version(0)
        .load()
        .await?;
    let opened = Opened {
        table,
        store,
        allowed_keys: Arc::new(keys),
        source_sizes: Arc::new(sizes),
    };
    let session = session(&opened, 100, 1, false)?;
    // Default RuntimeEnv already has a filesystem store, and the published
    // ensure_object_store_registered helper only inserts when absent. Explicitly
    // replace THIS fixture runtime's file:/// entry before any stock engine read.
    session
        .runtime_env()
        .register_object_store(&location, opened.store.clone());
    let actual = session.task_ctx(); // original; retained and reused, never rebuilt
    let control = SeedControl::new(&session)?; // genuine existing 96MiB BEFORE inputs
    let engine = DataFusionEngine::new_from_session(&session.state());
    let kernel = KernelSnapshot::builder_for("file:///")
        .at_version(0)
        .build(engine.as_ref())?;
    let core = Snapshot::try_new_with_engine(engine, location.clone(), Some(0)).await?;
    let adds = core
        .file_views(opened.table.log_store().as_ref(), None)
        .map_ok(official_add)
        .try_collect::<Vec<_>>()
        .await?;
    assert!((1..=16).contains(&adds.len()));
    let original = kernel.log_segment();
    let segment = delta_kernel::log_segment::LogSegment::try_new(
        delta_kernel::log_segment::LogSegmentFiles {
            ascending_commit_files: original.listed.ascending_commit_files.clone(),
            checkpoint_parts: original.listed.checkpoint_parts.clone(),
            latest_commit_file: original.listed.latest_commit_file.clone(),
            max_published_version: original.listed.max_published_version,
            ..Default::default()
        },
        original.log_root.clone(),
        Some(0),
        None,
    )?;
    let typed = Snapshot::try_from_reconciled_no_dv(
        &location,
        0,
        &segment,
        core.protocol(),
        core.metadata(),
        &adds,
        control.clone(),
    )?;
    let mut files = BTreeMap::new();
    for add in &adds {
        let bytes = opened
            .store
            .get(&Path::parse(&add.path)?)
            .await?
            .bytes()
            .await?;
        files.insert(add.path.clone(), Arc::<[u8]>::from(bytes.as_ref()));
    }
    let file = PreviewFscFixtureSource::new(files, &actual)?;
    let data_sizes = adds
        .iter()
        .map(|add| Ok((add.path.clone(), u64::try_from(add.size)?)))
        .collect::<TestResult<BTreeMap<_, _>>>()?;
    let context = Arc::new(LocalContext {
        seed: SeedContext::new(&opened, control.clone()),
        file,
        sizes: Arc::new(data_sizes),
    });
    let provider =
        Arc::new(DeltaScanNext::new(typed, config())?.with_read_context(context.clone()));
    let fields = provider.schema().fields().len();
    let path_bytes = adds.iter().map(|add| add.path.len()).sum();
    let actual_seed_layout = control
        .layout
        .lock()
        .unwrap()
        .expect("real successful seed admission");
    let input = ReconciledInputLayout {
        fields,
        field_name_bytes: provider
            .schema()
            .fields()
            .iter()
            .map(|f| f.name().len())
            .sum(),
        active_adds: adds.len(),
        recipe_members: actual_seed_layout.recipe_files,
        schema_json_bytes: actual_seed_layout.schema_json_bytes,
        source_string_bytes: actual_seed_layout.declared_string_bytes,
        map_entries: actual_seed_layout.map_entries,
        path_bytes,
        partition_columns: core.metadata().partition_columns().len(),
        root_url_bytes: location.as_str().len(),
        ..Default::default()
    };
    Ok(Fixture {
        session,
        control,
        context,
        provider,
        actual,
        input,
    })
}
fn source(plan: &Arc<dyn ExecutionPlan>) -> Arc<dyn ExecutionPlan> {
    if plan.downcast_ref::<DataSourceExec>().is_some() {
        return plan.clone();
    }
    for child in plan.children() {
        if has_source(child) {
            return source(child);
        }
    }
    panic!("real generated DataSourceExec is required")
}
fn has_source(plan: &Arc<dyn ExecutionPlan>) -> bool {
    plan.downcast_ref::<DataSourceExec>().is_some()
        || plan.children().iter().any(|child| has_source(child))
}
fn fsc(plan: &Arc<dyn ExecutionPlan>) -> &FileScanConfig {
    plan.downcast_ref::<DataSourceExec>()
        .unwrap()
        .data_source()
        .downcast_ref::<FileScanConfig>()
        .unwrap()
}
fn arc_layout<T>() -> Layout {
    Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .unwrap()
        .0
        .pad_to_align()
}
fn traced<T>(run: impl FnOnce() -> T) -> (T, Trace) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            allocation_probe::cancel_trace();
        }
    }
    let reset = Reset;
    allocation_probe::begin_trace();
    let value = run();
    let trace = allocation_probe::end_trace();
    drop(reset);
    eprintln!("preview actual FSC/Exec allocations: {trace:?}");
    (value, trace)
}
fn actual_sum(trace: &Trace) -> usize {
    trace.requests[..trace.count]
        .iter()
        .try_fold(0usize, |n, r| n.checked_add(r.size))
        .unwrap()
}
fn request_bag(trace: &Trace) -> BTreeMap<(usize, usize), usize> {
    let mut bag = BTreeMap::new();
    for r in &trace.requests[..trace.count] {
        *bag.entry((r.size, r.align)).or_default() += 1;
    }
    bag
}
fn expected_clone_bag(c: &FileScanConfig, recompute: bool) -> BTreeMap<(usize, usize), usize> {
    let mut bag = BTreeMap::new();
    let mut push = |layout: Layout| {
        if layout.size() > 0 {
            *bag.entry((layout.size(), layout.align())).or_default() += 1;
        }
    };
    push(Layout::array::<u8>("file:///".len()).unwrap());
    push(Layout::array::<FileGroup>(1).unwrap());
    push(Layout::array::<PartitionedFile>(c.file_groups[0].len()).unwrap());
    for file in c.file_groups[0].iter() {
        push(Layout::array::<u8>(file.object_meta.location.as_ref().len()).unwrap());
        push(Layout::array::<ScalarValue>(1).unwrap());
        push(Layout::new::<datafusion::arrow::datatypes::DataType>());
        push(Layout::new::<ScalarValue>());
        let ScalarValue::Dictionary(_, value) = &file.partition_values[0] else {
            panic!("real ID dictionary")
        };
        let ScalarValue::Utf8(Some(id)) = value.as_ref() else {
            panic!("real compact ID")
        };
        push(Layout::array::<u8>(id.len()).unwrap());
    }
    push(
        Layout::array::<ColumnStatistics>(
            c.file_source.table_schema().table_schema().fields().len(),
        )
        .unwrap(),
    );
    push(arc_layout::<FileScanConfig>());
    push(arc_layout::<DataSourceExec>());
    push(arc_layout::<
        std::sync::OnceLock<Option<Arc<dyn std::any::Any + Send + Sync>>>,
    >());
    if recompute {
        push(arc_layout::<PlanProperties>());
    }
    bag
}
fn validate_actual_generated_shape(c: &FileScanConfig, original: &FileScanConfig) -> bool {
    // TEST consistency check only, after whole fixture C already paid. It is
    // not the unavailable production source-origin/capacity witness.
    if c.object_store_url.as_str() != "file:///"
        || c.file_groups.len() != 1
        || c.file_groups[0].is_empty()
        || c.file_groups[0].len() > 16
        || !c.constraints.is_empty()
        || !c.output_ordering.is_empty()
        || c.output_partitioning.is_some()
        || c.file_source.projection().is_some()
        || c.file_source.filter().is_some()
        || c.file_source.supports_repartitioning()
        || !Arc::ptr_eq(&c.file_source, &original.file_source)
    {
        return false;
    }
    let stats = c.statistics(); // explicitly paid TEST observation, not a pure prior getter
    stats.column_statistics.len() == c.file_source.table_schema().table_schema().fields().len()
        && stats.column_statistics.iter().all(|s| {
            matches!(s.min_value, Precision::Absent)
                && matches!(s.max_value, Precision::Absent)
                && matches!(s.sum_value, Precision::Absent)
        })
        && matches!(stats.num_rows, Precision::Absent)
        && c.file_groups[0].iter().all(|p| {
            p.range.is_none()
                && p.ordering.is_none()
                && p.extensions.is_empty()
                && p.arrow_schema.is_none()
                && p.table_reference.is_none()
                && p.metadata_size_hint.is_none()
                && p.object_meta.e_tag.is_none()
                && p.object_meta.version.is_none()
                && p.partition_values.len() == 1
        })
}
struct Credits {
    constructor: MemoryReservation,
    mutation: Option<MemoryReservation>,
    owner: Arc<OriginalPayment>,
    last_requested: Option<usize>,
}
fn leave_available(owner: Arc<OriginalPayment>, allowed: usize) -> Credits {
    let constructor = {
        let r = owner.0.lock().unwrap();
        assert!(r.size() >= allowed);
        r.split(r.size() - allowed)
    };
    Credits {
        constructor,
        mutation: None,
        owner,
        last_requested: None,
    }
}
fn admit_before_clone(credits: &mut Credits, requested: usize) -> bool {
    credits.last_requested = Some(requested);
    if credits.mutation.is_some() {
        return false;
    }
    let r = credits.owner.0.lock().unwrap();
    if r.size() < requested {
        return false;
    }
    credits.mutation = Some(r.split(requested));
    true
}
fn assert_original_credit_is_live(credits: &Credits) {
    let available = credits.owner.0.lock().unwrap().size();
    let split = credits
        .constructor
        .size()
        .checked_add(credits.mutation.as_ref().map_or(0, MemoryReservation::size))
        .unwrap();
    assert_eq!(
        available.checked_add(split).unwrap(),
        96 * 1024 * 1024,
        "the SAME original constructor, mutation and available credits remain fully held"
    );
}
struct FixtureAliases {
    provider: Weak<DeltaScanNext>,
    context: Weak<LocalContext>,
    actual: Weak<TaskContext>,
}
impl FixtureAliases {
    fn capture(fixture: &Fixture) -> Self {
        Self {
            provider: Arc::downgrade(&fixture.provider),
            context: Arc::downgrade(&fixture.context),
            actual: Arc::downgrade(&fixture.actual),
        }
    }
    fn assert_payloads_dropped(&self) {
        assert!(
            self.provider.upgrade().is_none(),
            "actual provider/snapshot owner still lives"
        );
        assert!(
            self.context.upgrade().is_none(),
            "actual source context still lives"
        );
        assert!(
            self.actual.upgrade().is_none(),
            "actual original execution Task still lives"
        );
    }
}
struct PlanAliases {
    plans: Vec<Weak<dyn ExecutionPlan>>,
    sources: Vec<Weak<dyn DataSource>>,
    properties: Vec<Weak<PlanProperties>>,
}
impl PlanAliases {
    fn capture(plans: &[&Arc<dyn ExecutionPlan>]) -> Self {
        Self {
            plans: plans.iter().map(|plan| Arc::downgrade(*plan)).collect(),
            sources: plans
                .iter()
                .filter_map(|plan| {
                    plan.downcast_ref::<DataSourceExec>()
                        .map(|source| Arc::downgrade(source.data_source()))
                })
                .collect(),
            properties: plans
                .iter()
                .map(|plan| Arc::downgrade(plan.properties()))
                .collect(),
        }
    }
    fn assert_payloads_dropped(&self) {
        assert!(
            self.plans.iter().all(|p| p.upgrade().is_none()),
            "actual old/new physical plan still lives"
        );
        assert!(
            self.sources.iter().all(|p| p.upgrade().is_none()),
            "actual old/new source config still lives"
        );
        assert!(
            self.properties.iter().all(|p| p.upgrade().is_none()),
            "actual old/new plan properties still live"
        );
    }
}
// Weak witnesses themselves can keep Arc allocation control storage alive:
// callers explicitly drop every witness BEFORE releasing the original payment.
struct AliasWindow {
    plans: Vec<Weak<dyn ExecutionPlan>>,
    properties: Weak<PlanProperties>,
    credit: Credits,
}
impl AliasWindow {
    fn no_aliases(&self) -> bool {
        self.plans.iter().all(|p| p.upgrade().is_none()) && self.properties.upgrade().is_none()
    }
}

#[tokio::test]
async fn preview_real_two_clones_match_complete_requested_layout_bags_and_original_p() -> TestResult
{
    for partitioned in [false, true] {
        check_two_real_clones(partitioned).await?;
    }
    Ok(())
}
async fn check_two_real_clones(partitioned: bool) -> TestResult {
    let fixture = fixture_with_partition(partitioned).await?;
    let plan = fixture
        .provider
        .scan(&fixture.session.state(), None, &[], Some(3))
        .await?;
    let original = source(&plan);
    let c0 = fsc(&original);
    assert!(validate_actual_generated_shape(c0, c0));
    assert!(fixture.context.file.task_is_not_retained_by_planning());
    let (parts, pure) =
        allocation_probe::calls(|| fixture.input.preview_limit_source_components(0).unwrap());
    assert_eq!(pure, 0);
    assert_eq!(parts.statistics_width_upper, fixture.input.fields + 1);
    let actual_width = c0.file_source.table_schema().table_schema().fields().len();
    assert_eq!(
        actual_width + usize::from(partitioned),
        parts.statistics_width_upper,
        "logical N+1 upper includes the <=1 partition injected above the physical file source"
    );
    assert_eq!(parts.empty_properties_dynamic, 0);
    let q = parts.total()?;
    let mut credits = leave_available(fixture.control.payment.clone(), q);
    assert!(admit_before_clone(&mut credits, q));
    assert_eq!(fixture.control.payment.0.lock().unwrap().size(), 0);
    let expected_fetch = expected_clone_bag(c0, false);
    let expected_preserve = expected_clone_bag(c0, true);
    let (f1, fetch) = traced(|| original.with_fetch(Some(3)).unwrap());
    let (f2, preserve) = traced(|| f1.with_preserve_order(false).unwrap());
    assert_eq!(
        request_bag(&fetch),
        expected_fetch,
        "first semantic RED must be preserved"
    );
    assert_eq!(
        request_bag(&preserve),
        expected_preserve,
        "same-valued preserve_order still clones"
    );
    assert!(
        actual_sum(&fetch)
            .checked_add(actual_sum(&preserve))
            .unwrap()
            <= q
    );
    assert!(
        validate_actual_generated_shape(fsc(&f1), c0)
            && validate_actual_generated_shape(fsc(&f2), c0)
    );
    assert!(
        Arc::ptr_eq(original.properties(), f1.properties()),
        "fetch shares old properties Arc"
    );
    assert!(
        !Arc::ptr_eq(f1.properties(), f2.properties()),
        "preserve rebuild computes one new properties Arc"
    );
    let a = &fsc(&f1).file_groups[0].files()[0];
    let b = &fsc(&f2).file_groups[0].files()[0];
    assert_eq!(a.object_meta, b.object_meta);
    assert_ne!(
        a.object_meta.location.as_ref().as_ptr(),
        b.object_meta.location.as_ref().as_ptr()
    );
    assert!(
        Arc::ptr_eq(
            a.statistics.as_ref().unwrap(),
            b.statistics.as_ref().unwrap()
        ),
        "PF statistics are shared"
    );
    let properties = f2.properties().clone();
    let window = AliasWindow {
        plans: vec![Arc::downgrade(&f1), Arc::downgrade(&f2)],
        properties: Arc::downgrade(&properties),
        credit: credits,
    };
    let pool = fixture.session.runtime_env().memory_pool.clone();
    drop(f1);
    drop(f2);
    drop(original);
    drop(plan);
    fixture.context.file.drain().await?;
    drop(fixture);
    assert!(
        !window.no_aliases() && pool.reserved() > 0,
        "bare properties alias is still covered by original cumulative window"
    );
    drop(properties);
    assert!(window.no_aliases());
    assert!(
        window.credit.mutation.as_ref().unwrap().size() == q
            && window.credit.constructor.size() > 0
    );
    drop(window);
    assert_eq!(pool.reserved(), 0);
    Ok(())
}

#[tokio::test]
async fn preview_exact_one_less_refuses_before_any_real_source_clone() -> TestResult {
    for offset in [0_usize, 1] {
        // Declared first so local ?/panic cleanup drops later aliases/fixture
        // before these original splits. This does not certify an escaping Err.
        let mut credit_slot = None;
        let fixture = fixture().await?;
        let fixture_aliases = FixtureAliases::capture(&fixture);
        let plan = fixture
            .provider
            .scan(&fixture.session.state(), None, &[], Some(offset + 3))
            .await?;
        let original = source(&plan);
        let plan_aliases = PlanAliases::capture(&[&plan, &original]);
        let q = fixture
            .input
            .preview_limit_source_components(offset)?
            .total()?;
        let credits = credit_slot.insert(leave_available(fixture.control.payment.clone(), q - 1));
        let (returned, trace) = traced(|| {
            if !admit_before_clone(credits, q) {
                return None;
            }
            original.with_fetch(Some(offset + 3))
        });
        assert!(returned.is_none() && credits.mutation.is_none());
        assert_eq!(
            credits.last_requested,
            Some(q),
            "q-1 availability must request the unchanged branch q"
        );
        assert_eq!(
            trace.count, 0,
            "no FSC, paths, Scalar boxes, state or Exec may precede admission"
        );
        assert_eq!(fixture.control.payment.0.lock().unwrap().size(), q - 1);
        assert_original_credit_is_live(credits);
        fixture.context.file.drain().await?;
        let pool = fixture.session.runtime_env().memory_pool.clone();
        drop(returned);
        drop(original);
        drop(plan);
        drop(fixture);
        plan_aliases.assert_payloads_dropped();
        fixture_aliases.assert_payloads_dropped();
        assert_original_credit_is_live(credit_slot.as_ref().unwrap());
        drop(plan_aliases);
        drop(fixture_aliases); // release Weak-held Arc controls too
        drop(credit_slot.take());
        assert_eq!(pool.reserved(), 0); // additional accounting check AFTER real aliases died
    }
    Ok(())
}

#[tokio::test]
async fn preview_actual_limit_rule_uses_offset_source_counts_and_same_original_execution_arc()
-> TestResult {
    for offset in [0, 1] {
        let mut credit_slot = None; // local unwind drops later aliases before this payment
        let fixture = fixture().await?;
        let fixture_aliases = FixtureAliases::capture(&fixture);
        // This is the native's REAL inner provider call. Its outer PaidPlan is
        // not compiled/adopted here, so no whole-native ancestor count is claimed.
        let inner = fixture
            .provider
            .scan(&fixture.session.state(), None, &[], Some(offset + 3))
            .await?;
        let original_source = source(&inner);
        let original_config = fsc(&original_source);
        assert!(original_config.file_source.projection().is_none());
        let statement: Arc<dyn ExecutionPlan> =
            Arc::new(GlobalLimitExec::new(inner.clone(), offset, Some(3)));
        let parts = fixture.input.preview_limit_source_components(offset)?;
        let expected_clones = if offset == 0 { 2 } else { 4 };
        assert_eq!(parts.fsc_clone_count, expected_clones);
        assert_eq!(parts.data_source_exec_count, expected_clones);
        assert_eq!(parts.execution_once_lock_count, expected_clones);
        assert_eq!(parts.recomputed_properties_count, expected_clones / 2);
        let q = parts.total()?;
        let credits = credit_slot.insert(leave_available(fixture.control.payment.clone(), q));
        assert!(admit_before_clone(credits, q)); // BEFORE ordinary rule call
        assert_eq!(credits.last_requested, Some(q));
        eprintln!("preview Limit source offset={offset} parts={parts:?} original_q={q}");
        let state = fixture.session.state(); // actual snapshot work outside this source-rule trace
        let options = state.config_options();
        let (optimized, trace) = traced(|| LimitPushdown::new().optimize(statement, options));
        drop(state);
        let optimized = optimized?;
        assert!(contains_delta(&optimized));
        let final_source = source(&optimized);
        let plan_aliases =
            PlanAliases::capture(&[&inner, &original_source, &optimized, &final_source]);
        assert_eq!(fsc(&final_source).limit, Some(offset + 3));
        assert!(!Arc::ptr_eq(
            original_source.properties(),
            final_source.properties()
        ));
        assert_eq!(
            trace.count_layout(
                arc_layout::<FileScanConfig>().size(),
                arc_layout::<FileScanConfig>().align()
            ),
            parts.fsc_clone_count,
            "exact genuine source Arc requests; retain first count RED for source attribution"
        );
        // Whole rule includes stats/traversal/Delta/GlobalLimit allocations paid
        // by the separate ORIGINAL fixture constructor lane, not q above.
        assert!(
            actual_sum(&trace)
                >= parts
                    .fsc_clone_count
                    .checked_mul(parts.one_fsc.config_arc)
                    .unwrap()
        );
        let mut expected_source_bag = expected_clone_bag(original_config, false);
        for (layout, count) in expected_clone_bag(original_config, true) {
            *expected_source_bag.entry(layout).or_default() += count;
        }
        let actual_bag = request_bag(&trace);
        for (layout, count) in expected_source_bag {
            let required = count.checked_mul(parts.fsc_clone_count / 2).unwrap();
            assert!(
                actual_bag.get(&layout).copied().unwrap_or(0) >= required,
                "all complete offset-specific source allocations must occur; other rule work is separate"
            );
        }
        let actual = fixture.actual.clone();
        let weak = Arc::downgrade(&actual);
        let foreign = fixture.session.task_ctx();
        assert!(!Arc::ptr_eq(&actual, &foreign));
        assert!(
            optimized.execute(0, foreign).is_err(),
            "resource-equal foreign task must refuse before checked work"
        );
        assert_eq!(fixture.context.file.binds(), 0);
        let rows = collect(optimized.clone(), actual.clone()).await?;
        assert!(rows.iter().map(RecordBatch::num_rows).sum::<usize>() <= 3);
        assert!(fixture.context.file.all_openers_use(&weak));
        fixture.context.file.drain().await?;
        assert_original_credit_is_live(credit_slot.as_ref().unwrap());
        let pool = fixture.session.runtime_env().memory_pool.clone();
        drop(rows);
        drop(actual);
        drop(final_source);
        drop(original_source);
        drop(inner);
        drop(optimized);
        drop(fixture); // actual provider/context/snapshot must precede payment release too
        plan_aliases.assert_payloads_dropped();
        fixture_aliases.assert_payloads_dropped();
        assert_original_credit_is_live(credit_slot.as_ref().unwrap());
        drop(plan_aliases);
        drop(fixture_aliases);
        drop(weak);
        drop(credit_slot.take());
        assert_eq!(pool.reserved(), 0);
    }
    Ok(())
}

#[tokio::test]
async fn preview_real_default_session_planner_keeps_all_column_source_projection_none() -> TestResult
{
    for partitioned in [false, true] {
        for offset in [0_usize, 1] {
            let mut credit_slot = None; // declared before fixture/frame for local unwind ordering
            let fixture = fixture_with_partition(partitioned).await?;
            let fixture_aliases = FixtureAliases::capture(&fixture);
            let q = fixture
                .input
                .preview_limit_source_components(offset)?
                .total()?;
            let credits = credit_slot.insert(leave_available(fixture.control.payment.clone(), q));
            assert!(admit_before_clone(credits, q)); // before actual read_table/default optimizer
            let provider: Arc<dyn TableProvider> = fixture.provider.clone();
            let frame = fixture
                .session
                .read_table(provider)?
                .limit(offset, Some(3))?;
            let plan = frame.create_physical_plan().await?;
            assert!(contains_delta(&plan));
            let actual_source = source(&plan);
            let plan_aliases = PlanAliases::capture(&[&plan, &actual_source]);
            let config = fsc(&actual_source);
            assert!(
                config.file_source.projection().is_none(),
                "all-column logical projection does not become a FileSource projection"
            );
            assert!(config.file_source.filter().is_none());
            assert!(config.output_ordering.is_empty() && config.output_partitioning.is_none());
            assert_eq!(config.limit, Some(offset + 3));
            let rows = collect(plan.clone(), fixture.actual.clone()).await?;
            assert!(rows.iter().map(RecordBatch::num_rows).sum::<usize>() <= 3);
            let weak = Arc::downgrade(&fixture.actual);
            assert!(fixture.context.file.all_openers_use(&weak));
            fixture.context.file.drain().await?;
            let pool = fixture.session.runtime_env().memory_pool.clone();
            drop(rows);
            drop(actual_source);
            drop(plan);
            drop(fixture);
            plan_aliases.assert_payloads_dropped();
            // create_physical_plan borrows &self: this REAL DataFrame still owns its
            // LogicalPlan/TableSource/provider/snapshot after the physical plan died.
            assert!(fixture_aliases.provider.upgrade().is_some());
            assert!(fixture_aliases.context.upgrade().is_some());
            assert_original_credit_is_live(credit_slot.as_ref().unwrap());
            drop(frame); // explicit last logical/provider alias, never inferred from pool zero
            fixture_aliases.assert_payloads_dropped();
            assert_original_credit_is_live(credit_slot.as_ref().unwrap());
            drop(plan_aliases);
            drop(fixture_aliases);
            drop(weak);
            drop(credit_slot.take());
            assert_eq!(pool.reserved(), 0);
        }
    }
    Ok(())
}

#[tokio::test]
async fn preview_sibling_outer_inner_controls_are_separate_from_planning_once_locks() -> TestResult
{
    let fixture = fixture().await?;
    let plan = fixture
        .provider
        .scan(&fixture.session.state(), None, &[], Some(3))
        .await?;
    let actual = source(&plan);
    let config = fsc(&actual);
    let (controls, calls) =
        allocation_probe::calls(|| native_layout::preview_sibling_control_components().unwrap());
    assert_eq!(calls, 0);
    assert_eq!(controls[0], arc_layout::<Arc<()>>().size());
    assert_eq!(
        controls[0], 24,
        "complete thin-Arc body, not the smaller Arc<()> request"
    );
    let state = fixture.session.state();
    let options = state.config_options();
    assert!(options.execution.enable_file_stream_work_stealing);
    let (sibling, trace) = traced(|| config.create_sibling_state(options).unwrap());
    assert!(trace.count_layout(controls[0], std::mem::align_of::<Arc<()>>()) >= 1);
    assert!(
        trace.count_layout(
            controls[1],
            std::mem::align_of::<std::collections::VecDeque<PartitionedFile>>()
        ) >= 1
    );
    // Queue/Path/Scalar payload requests are printed but NOT priced by the two
    // controls-only getter. They remain in the original full fixture boundary.
    let weak = Arc::downgrade(&sibling);
    let alias = sibling.clone();
    let original = fixture.control.payment.clone(); // cumulative owner retained through this state alias
    drop(sibling);
    drop(actual);
    drop(plan);
    drop(state);
    fixture.context.file.drain().await?;
    drop(fixture);
    assert!(weak.upgrade().is_some());
    drop(alias);
    assert!(weak.upgrade().is_none());
    drop(weak); // release Weak-held outer Arc control before its original payment
    drop(original);
    Ok(())
}

#[tokio::test]
async fn preview_real_config_observation_rejects_shape_changes_and_is_not_provenance() -> TestResult
{
    let fixture = fixture().await?;
    let plan = fixture
        .provider
        .scan(&fixture.session.state(), None, &[], Some(3))
        .await?;
    let actual = source(&plan);
    let original = fsc(&actual);
    let mut changed = original.clone();
    changed.file_groups.push(changed.file_groups[0].clone());
    assert!(!validate_actual_generated_shape(&changed, original));
    let mut changed = original.clone();
    changed.output_partitioning =
        Some(datafusion::physical_expr::Partitioning::UnknownPartitioning(1));
    assert!(!validate_actual_generated_shape(&changed, original));
    let mut changed = original.clone();
    changed.file_source = original.file_source.with_batch_size(1);
    assert!(!validate_actual_generated_shape(&changed, original));
    // The inventoried Extensions safe API has no remove/clear operation:
    // its selected empty value clones without a retained backing. This fact
    // does not turn this test observation into whole source-origin authority.
    assert!(original.file_groups[0].files()[0].extensions.is_empty());
    drop(actual);
    drop(plan);
    fixture.context.file.drain().await?;
    Ok(())
}

#[test]
fn preview_source_quote_rejects_unknown_dimensions_without_allocating_or_widening_public_gate() {
    let supported = native_layout::public_layout_supported(); // historical Scalar16 gate remains unchanged
    let mut input = ReconciledInputLayout {
        fields: 1,
        active_adds: 1,
        source_string_bytes: 4096,
        path_bytes: 16,
        root_url_bytes: 8,
        ..Default::default()
    };
    let (zero, zero_calls) =
        allocation_probe::calls(|| input.preview_limit_source_components(0).unwrap());
    let (positive, positive_calls) =
        allocation_probe::calls(|| input.preview_limit_source_components(1).unwrap());
    assert_eq!((zero_calls, positive_calls), (0, 0));
    assert_eq!(
        (
            zero.fsc_clone_count,
            zero.data_source_exec_count,
            zero.execution_once_lock_count,
            zero.recomputed_properties_count
        ),
        (2, 2, 2, 1)
    );
    assert_eq!(
        (
            positive.fsc_clone_count,
            positive.data_source_exec_count,
            positive.execution_once_lock_count,
            positive.recomputed_properties_count
        ),
        (4, 4, 4, 2)
    );
    assert_eq!(
        positive.fsc_clone_bytes().unwrap(),
        zero.fsc_clone_bytes().unwrap().checked_mul(2).unwrap()
    );
    assert_eq!(
        positive.data_source_exec_arcs,
        zero.data_source_exec_arcs.checked_mul(2).unwrap()
    );
    assert_eq!(
        positive.execution_once_lock_arcs,
        zero.execution_once_lock_arcs.checked_mul(2).unwrap()
    );
    assert_eq!(
        positive.recomputed_properties_arcs,
        zero.recomputed_properties_arcs.checked_mul(2).unwrap()
    );
    assert_eq!(
        positive.total().unwrap(),
        zero.total().unwrap().checked_mul(2).unwrap()
    );
    for (fields, files, partitions, root) in [
        (0, 1, 0, 8),
        (17, 1, 0, 8),
        (1, 0, 0, 8),
        (1, 17, 0, 8),
        (2, 1, 2, 8),
        (1, 1, 0, 0),
        (1, 1, 0, usize::MAX),
    ] {
        input.fields = fields;
        input.active_adds = files;
        input.partition_columns = partitions;
        input.root_url_bytes = root;
        for offset in [0_usize, 1] {
            let (result, calls) =
                allocation_probe::calls(|| input.preview_limit_source_components(offset));
            assert!(result.is_err());
            assert_eq!(calls, 0);
        }
    }
    assert_eq!(native_layout::public_layout_supported(), supported);
    for shape in [(4, 8, 24), (8, 16, 24), (8, 8, 32), (0, 0, 0), (8, 8, 0)] {
        let (accepted, calls) = allocation_probe::calls(|| {
            native_layout::preview_source_control_layout_supported(shape.0, shape.1, shape.2)
        });
        assert!(!accepted);
        assert_eq!(calls, 0);
    }
    // Source helper intentionally does not return Ok(total native budget).
}
