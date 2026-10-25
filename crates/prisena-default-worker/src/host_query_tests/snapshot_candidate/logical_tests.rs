//! Include as a CHILD of snapshot_clone_tests.rs in a disposable legal stage.
//! Reuses its unique fixed TLS allocator and actual Host/central Job harness.
//! No replacement Session, rule pipeline or physical plan is constructed.
//! These logical mechanism probes do not admit or fund complete Delta Preview.

use super::*;
use datafusion::catalog::{Session, TableProvider};
use datafusion::common::Constraints;
use datafusion::logical_expr::{Expr, LogicalPlan, TableType};
use datafusion::physical_plan::ExecutionPlan;
use std::borrow::Cow;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};

#[path = "logical_quote.rs"]
mod logical_quote;
use logical_quote::{Dimensions, Error, Required};

fn fixed_schema(n: usize, wide: bool) -> Arc<Schema> {
    Arc::new(Schema::new(
        (0..n)
            .map(|i| {
                let name = if wide {
                    format!("f{i:02}{}", "x".repeat(61))
                } else {
                    format!("f{i}")
                };
                assert!(name.len() <= 64);
                let kind = match i % 5 {
                    0 => DataType::Boolean,
                    1 => DataType::Int32,
                    2 => DataType::Int64,
                    3 => DataType::Utf8,
                    _ => DataType::Binary,
                };
                Field::new(name, kind, true)
            })
            .collect::<Vec<_>>(),
    ))
}

#[test]
fn logical_component_source_counts_distinguish_initial_and_rebuilt_zero_skip() {
    let schema = fixed_schema(16, true);
    let zero = Dimensions::inspect(&schema, 16, 0, 100).unwrap();
    let nonzero = Dimensions::inspect(&schema, 16, (1_u64 << 53) - 1, 100).unwrap();
    let z = logical_quote::counts(zero, false).unwrap();
    let n = logical_quote::counts(nonzero, false).unwrap();
    assert_eq!(zero.name_bytes, 16 * 64);
    assert_eq!(z.passes_upper, 2);
    assert_eq!(
        (z.schema_callbacks_upper, z.constraints_callbacks_upper),
        (6, 3)
    );
    assert_eq!(
        (
            z.get_logical_plan_callbacks,
            z.provider_scan_callbacks,
            z.filter_pushdown_callbacks
        ),
        (1, 0, 0)
    );
    assert_eq!((z.limit_expr_boxes, n.limit_expr_boxes), (7, 10));
    assert_eq!(
        (
            z.simplify_literal_calls_upper,
            n.simplify_literal_calls_upper
        ),
        (3, 4)
    );
    assert_eq!((z.check_names_upper, z.input_ref_vecs_upper), (10, 36));
    let debug = logical_quote::counts(zero, true).unwrap();
    assert_eq!(
        (debug.check_names_upper, debug.input_ref_vecs_upper),
        (60, 186)
    );
}

#[test]
fn logical_component_dimension_guard_is_borrowed_and_rejects_before_materialization() {
    let schema = fixed_schema(16, true);
    let (d, sample) = trace::capture(|| Dimensions::inspect(&schema, 16, 0, 100));
    assert!(d.is_ok());
    assert_eq!(sample.count, 0);
    for (adds, offset, limit, expected) in [
        (0, 0, 100, Error::Shape),
        (17, 0, 100, Error::Shape),
        (16, 1_u64 << 53, 100, Error::Window),
        (16, 0, 0, Error::Window),
        (16, 0, 101, Error::Window),
    ] {
        let (result, sample) = trace::capture(|| Dimensions::inspect(&schema, adds, offset, limit));
        assert_eq!(result, Err(expected));
        assert_eq!(sample.count, 0);
    }
    let duplicate = Schema::new(vec![
        Field::new("x", DataType::Int64, true),
        Field::new("x", DataType::Int64, true),
    ]);
    let metadata = Schema::new_with_metadata(
        vec![Field::new("x", DataType::Int64, true)],
        std::collections::HashMap::from([("source".into(), "present".into())]),
    );
    assert_eq!(Dimensions::inspect(&duplicate, 1, 0, 1), Err(Error::Names));
    assert_eq!(
        Dimensions::inspect(&metadata, 1, 0, 1),
        Err(Error::Metadata)
    );
}

#[test]
fn logical_component_unknown_cohort_still_returns_err_before_any_engine_call() {
    let schema = fixed_schema(16, true);
    let d = Dimensions::inspect(&schema, 16, 0, 100).unwrap();
    let (result, sample) = trace::capture(|| logical_quote::complete_component_quote(d));
    assert_eq!(
        result,
        Err(Error::Missing(
            Required::CentralConstructorAndDefaultRuleAllocationIdentities
        ))
    );
    assert_eq!(sample.count, 0);
    assert_eq!(logical_quote::REQUIRED.len(), 9);
    let (_, covered) = logical_quote::conditional_parts(d, cfg!(debug_assertions)).unwrap();
    assert!(covered.conditional_covered_families_sum().unwrap() > 0);
    // This number is never converted to a Budget or lease; missing families and
    // actual source/cohort evidence cannot be replaced by exact/one-less theater.
}

#[test]
fn logical_component_hashbrown_017_neon_eight_small_item_and_no_final_rounding() {
    assert_eq!(
        logical_quote::hashbrown_017_bytes(1, Layout::new::<u8>()).unwrap(),
        24
    );
    assert_eq!(
        logical_quote::hashbrown_017_bytes(3, Layout::new::<usize>()).unwrap(),
        44
    );
    assert_eq!(
        logical_quote::hashbrown_017_bytes(16, Layout::new::<usize>()).unwrap(),
        296
    );
    let tuple = Layout::new::<(u8, u128)>();
    assert_eq!((tuple.size(), tuple.align()), (32, 16));
    assert_eq!(logical_quote::hashbrown_017_bytes(1, tuple).unwrap(), 140);
    assert_eq!(
        logical_quote::hashbrown_017_bytes(usize::MAX, tuple),
        Err(Error::Arithmetic)
    );
    assert_eq!(logical_quote::mul(usize::MAX, 2), Err(Error::Arithmetic));
}

#[test]
fn logical_component_btree_complete_field_upper_has_one_real_split_threshold() {
    let leaf = logical_quote::conditional_name_check_bytes(1).unwrap();
    assert_eq!(leaf, 200);
    assert_eq!(
        logical_quote::conditional_name_check_bytes(11).unwrap(),
        leaf
    );
    assert_eq!(
        logical_quote::conditional_name_check_bytes(12).unwrap(),
        696
    );
    assert_eq!(
        logical_quote::conditional_name_check_bytes(16).unwrap(),
        696
    );
    assert_eq!(
        logical_quote::conditional_name_check_bytes(17),
        Err(Error::Shape)
    );
}

#[test]
fn logical_component_actual_check_names_requests_fit_complete_field_inventory() {
    for n in [1, 11, 12, 16] {
        let raw = fixed_schema(n, true);
        let schema = datafusion::common::DFSchema::try_from_qualified_schema(
            datafusion::common::TableReference::bare("fixed"),
            &raw,
        )
        .unwrap();
        let (checked, sample) = trace::capture(|| schema.check_names());
        checked.unwrap();
        assert_eq!(sample.count, if n <= 11 { 1 } else { 3 });
        assert!(sample.bytes <= logical_quote::conditional_name_check_bytes(n).unwrap());
    }
}

#[test]
fn logical_component_actual_fixed_table_name_exercises_swallowed_owning_sql_error() {
    use datafusion::sql::sqlparser::{dialect::GenericDialect, parser::Parser};
    let parsed = Parser::new(&GenericDialect)
        .try_with_sql("?table?")
        .unwrap()
        .parse_multipart_identifier();
    assert_eq!(
        parsed.unwrap_err().to_string(),
        "sql parser error: Unexpected token in identifier: ?"
    );
    let parts = logical_quote::conditional_parser_parts().unwrap();
    let (reference, sample) =
        trace::capture(|| datafusion::common::TableReference::from("?table?"));
    assert_eq!(reference.table(), "?table?");
    assert!(
        sample.bytes <= parts.conditional_sum().unwrap(),
        "fixed parser source/capacity derivation invalid: {:?}; parts={parts:?}",
        sample
    );
    assert_eq!(
        sample.matching(Layout::new::<datafusion::sql::sqlparser::parser::ParserError>()),
        1,
        "actual DF-common sql feature or owning parser-error path differs"
    );
}

#[derive(Debug, Default)]
struct Calls {
    schema: AtomicUsize,
    constraints: AtomicUsize,
    logical: AtomicUsize,
    scan: AtomicUsize,
    filters: AtomicUsize,
}
#[derive(Debug)]
struct CountedProvider {
    inner: Arc<dyn TableProvider>,
    calls: Arc<Calls>,
}
impl TableProvider for CountedProvider {
    fn schema(&self) -> Arc<Schema> {
        self.calls.schema.fetch_add(1, Ordering::SeqCst);
        self.inner.schema()
    }
    fn table_type(&self) -> TableType {
        self.inner.table_type()
    }
    fn constraints(&self) -> Option<&Constraints> {
        self.calls.constraints.fetch_add(1, Ordering::SeqCst);
        self.inner.constraints()
    }
    fn get_logical_plan(&'_ self) -> Option<Cow<'_, LogicalPlan>> {
        self.calls.logical.fetch_add(1, Ordering::SeqCst);
        self.inner.get_logical_plan()
    }
    fn supports_filters_pushdown(
        &self,
        filters: &[&Expr],
    ) -> datafusion::common::Result<Vec<datafusion::logical_expr::TableProviderFilterPushDown>>
    {
        self.calls.filters.fetch_add(1, Ordering::SeqCst);
        self.inner.supports_filters_pushdown(filters)
    }
    fn scan<'a, 'b, 'c, 'd, 'async_trait>(
        &'a self,
        state: &'b dyn Session,
        projection: Option<&'c Vec<usize>>,
        filters: &'d [Expr],
        limit: Option<usize>,
    ) -> Pin<
        Box<
            dyn Future<Output = datafusion::common::Result<Arc<dyn ExecutionPlan>>>
                + Send
                + 'async_trait,
        >,
    >
    where
        'a: 'async_trait,
        'b: 'async_trait,
        'c: 'async_trait,
        'd: 'async_trait,
        Self: 'async_trait,
    {
        self.calls.scan.fetch_add(1, Ordering::SeqCst);
        self.inner.scan(state, projection, filters, limit)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct LogicalReport {
    rounds: usize,
    whole_optimize_requests: usize,
    whole_optimize_bytes: usize,
}
struct LogicalAdapter {
    delegate: LocalAdapter,
    offset: u64,
    report: Mutex<Option<LogicalReport>>,
    #[cfg(feature = "plugin-delta")]
    fixture: Option<prisena_plugin_delta::logical_component_fixture::HeldFixtureOpen>,
}
impl DefaultFormatAdapter for LogicalAdapter {
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalLiveReadProfile> {
        self.delegate.local_live_read_profile(operation)
    }
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        self.delegate.contribution(platform)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.delegate.execute(job, context)
    }
    fn release_session(&self, id: &str) {
        self.delegate.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.delegate.release_owner(owner);
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        assert!(
            job.query_memory.is_none()
                && job.query_settings.is_none()
                && job.query_resources.is_none()
        );
        let account = job
            .local_execution
            .as_ref()
            .expect("actual original local account")
            .clone();
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        {
            let mut observed = self.delegate.0.observed.lock().unwrap();
            observed.handles.push(account);
            observed.task = Some(Arc::downgrade(actual.task_context));
            observed.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        assert_eq!(
            actual.task_context.memory_pool().name(),
            "LocalLiveReadMemoryPool"
        );
        assert_eq!(actual.task_context.session_config().batch_size(), 100);
        assert_eq!(actual.task_context.session_config().target_partitions(), 1);
        assert!(
            !actual
                .task_context
                .runtime_env()
                .disk_manager
                .tmp_files_enabled()
        );
        actual
            .with_current_default_state(|state| {
                assert_eq!(
                    (
                        state.analyzer().rules.len(),
                        state.optimizers().len(),
                        state.physical_optimizers().len()
                    ),
                    (2, 25, 21)
                );
            })
            .expect("actual central default construction/rule identities");
        context.check_cancelled()?;
        #[cfg(feature = "plugin-delta")]
        if self.fixture.is_some() {
            prisena_plugin_delta::logical_component_fixture::prepare_fixed_constructor_bootstrap();
        }
        #[cfg(feature = "plugin-delta")]
        let fixture_p = self
            .fixture
            .as_ref()
            .map(|_| QueryPlanningOwner::admit(actual.task_context, 128 * 1024 * 1024).unwrap());
        #[cfg(feature = "plugin-delta")]
        let fixture = self.fixture.as_ref().map(|held| {
            let (created, sample) = trace::capture(|| {
                held.reconciled_no_stats(
                    &actual,
                    fixture_p.as_ref().unwrap().clone(),
                    context.clone(),
                )
            });
            // Complete constructor observations only; no quote or automatic
            // cold-minus-warm subtraction follows from these raw requests.
            eprintln!(
                "genuine borrowed constructor: {} requests/{} bytes; requests={:?}",
                sample.count,
                sample.bytes,
                &sample.requests[..sample.count]
            );
            created.unwrap()
        });
        #[cfg(feature = "plugin-delta")]
        let base_provider: Arc<dyn TableProvider> =
            fixture.as_ref().map(|f| f.provider()).unwrap_or_else(|| {
                Arc::new(datafusion::catalog::empty::EmptyTable::new(fixed_schema(
                    16, true,
                )))
            });
        #[cfg(not(feature = "plugin-delta"))]
        let base_provider: Arc<dyn TableProvider> = Arc::new(
            datafusion::catalog::empty::EmptyTable::new(fixed_schema(16, true)),
        );
        let schema = base_provider.schema();
        #[cfg(feature = "plugin-delta")]
        if let Some(fixture) = &fixture {
            fixture.validate_provider_origin(&base_provider).unwrap();
            assert_eq!(fixture.reserve_calls(), 1);
            assert_eq!(fixture.original_layout().active_adds, 1);
            assert_eq!(fixture.original_layout().recipe_files, 2);
            assert!(
                Arc::ptr_eq(&schema, &base_provider.schema()),
                "genuine provider holds its schema Arc"
            );
            assert!(base_provider.constraints().is_none());
            assert!(base_provider.get_logical_plan().is_none());
            let view = fixture.negative_view_provider().unwrap();
            assert!(fixture.validate_provider_origin(&view).is_err());
            assert_eq!(
                Dimensions::inspect(&view.schema(), 1, self.offset, 100),
                Err(Error::Shape)
            );
            let overridden = fixture
                .negative_schema_override_provider(schema.clone())
                .unwrap();
            assert!(
                Dimensions::inspect(&overridden.schema(), 1, self.offset, 100).is_ok(),
                "shape equality alone cannot authenticate config"
            );
            assert!(
                fixture.validate_provider_origin(&overridden).is_err(),
                "schema override is not the original fixed provider"
            );
        }
        #[cfg(feature = "plugin-delta")]
        let adds = if fixture.is_some() { 1 } else { 16 };
        #[cfg(not(feature = "plugin-delta"))]
        let adds = 16;
        let d = Dimensions::inspect(&schema, adds, self.offset, 100).unwrap();
        let mut report = LogicalReport::default();
        for _ in 0..2 {
            let calls = Arc::new(Calls::default());
            let provider = Arc::new(CountedProvider {
                inner: base_provider.clone(),
                calls: calls.clone(),
            });
            let handle = actual.session.state_ref();
            {
                let state = handle.try_read().unwrap();
                let (checked, sample) =
                    trace::capture(|| logical_quote::borrowed_default_precheck(&state));
                checked.unwrap();
                assert_eq!(sample.count, 0);
            }
            // The unchanged real read_table includes the separate Snapshot
            // component. Its whole bytes are deliberately never compared here.
            let (frame, read_sample) =
                trace::capture(|| actual.session.read_table(provider).unwrap());
            assert!(read_sample.count > 0);
            let (frame, limit_sample) =
                trace::capture(|| frame.limit(self.offset as usize, Some(100)).unwrap());
            assert_eq!(
                limit_sample.bytes,
                2 * logical_quote::arc::<LogicalPlan>().unwrap()
                    + d.initial_literals * std::mem::size_of::<Expr>()
            );
            let (snapshot, plan) = frame.into_parts();
            actual
                .validate_snapshot_origin(&snapshot)
                .expect("ordinary read_table keeps original rules/resources");
            {
                let original = handle.try_read().unwrap();
                assert!(Arc::ptr_eq(snapshot.runtime_env(), original.runtime_env()));
                assert!(Arc::ptr_eq(
                    snapshot.config_options(),
                    original.config_options()
                ));
                assert!(Arc::ptr_eq(
                    snapshot.query_planner(),
                    original.query_planner()
                ));
                assert!(Arc::ptr_eq(
                    &snapshot.runtime_env().memory_pool,
                    actual.task_context.memory_pool()
                ));
                for (a, b) in snapshot.optimizers().iter().zip(original.optimizers()) {
                    assert!(Arc::ptr_eq(a, b));
                }
                for (a, b) in snapshot
                    .physical_optimizers()
                    .iter()
                    .zip(original.physical_optimizers())
                {
                    assert!(Arc::ptr_eq(a, b));
                }
            }
            let (owning_clone, clone_sample) = trace::capture(|| plan.clone());
            assert_eq!(
                clone_sample.bytes,
                d.initial_literals * std::mem::size_of::<Expr>()
            );
            drop(owning_clone);
            // Actual SessionState.optimize performs ordinary Analyzer(plan.clone)
            // and all25 original logical rules. No synthetic optimizer executes.
            let (optimized, optimize_sample) = trace::capture(|| snapshot.optimize(&plan).unwrap());
            // Direct source component isolation, still using actual snapshot
            // config/schema. No default/new Session or replacement rule list.
            let simplify_context = datafusion::logical_expr::simplify::SimplifyContext::builder()
                .with_schema(plan.schema().clone())
                .with_config_options(snapshot.config_options().clone())
                .build();
            let simplifier =
                datafusion::optimizer::simplify_expressions::ExprSimplifier::new(simplify_context);
            let ((literal, cycles), literal_sample) = trace::capture(|| {
                simplifier
                    .simplify_with_cycle_count_transformed(datafusion::logical_expr::lit(100_i64))
                    .unwrap()
            });
            assert_eq!(cycles, 1);
            assert!(!literal.transformed);
            assert_eq!(
                literal_sample.count, 2,
                "literal entered an extra source/allocation family"
            );
            assert_eq!(
                literal_sample.bytes,
                logical_quote::arc::<datafusion::common::alias::AliasGenerator>().unwrap() + 8
            );
            let LogicalPlan::Limit(limit) = &optimized else {
                panic!("ordinary optimizer changed fixed topology");
            };
            assert!(
                matches!(limit.skip.as_deref(), Some(Expr::Literal(datafusion::common::ScalarValue::Int64(Some(v)), None)) if *v == self.offset as i64)
            );
            let LogicalPlan::TableScan(scan) = limit.input.as_ref() else {
                panic!("ordinary optimizer added a logical operator");
            };
            assert_eq!(scan.fetch, Some(d.rows_needed));
            assert_eq!(
                scan.projection.as_deref(),
                Some((0..schema.fields().len()).collect::<Vec<_>>().as_slice())
            );
            assert!(scan.filters.is_empty() && scan.statistics_requests.is_empty());
            for (raw, planned) in schema.fields().iter().zip(scan.projected_schema.fields()) {
                assert!(Arc::ptr_eq(raw, planned));
            }
            assert_eq!(
                (
                    calls.schema.load(Ordering::SeqCst),
                    calls.constraints.load(Ordering::SeqCst),
                    calls.logical.load(Ordering::SeqCst)
                ),
                (6, 3, 1)
            );
            assert_eq!(
                (
                    calls.scan.load(Ordering::SeqCst),
                    calls.filters.load(Ordering::SeqCst)
                ),
                (0, 0)
            );
            report.rounds += 1;
            report.whole_optimize_requests += optimize_sample.count;
            report.whole_optimize_bytes += optimize_sample.bytes;
            // Observed totals are diagnostic only. Conditional component bytes
            // do not cover unknown std/log/recursive/first-error cohorts.
            eprintln!(
                "logical component offset={} raw trace={} requests/{} bytes; counts={:?}; conditional-parts={:?}; required={:?}",
                self.offset,
                optimize_sample.count,
                optimize_sample.bytes,
                logical_quote::counts(d, cfg!(debug_assertions)).unwrap(),
                logical_quote::conditional_parts(d, cfg!(debug_assertions))
                    .unwrap()
                    .1,
                logical_quote::REQUIRED
            );
            drop(optimized);
            drop(plan);
            drop(snapshot);
        }
        #[cfg(feature = "plugin-delta")]
        if let Some(fixture) = &fixture {
            fixture.final_required().unwrap();
        }
        #[cfg(feature = "plugin-delta")]
        let payment_weak = fixture.as_ref().map(|f| f.payment_weak());
        drop(schema);
        drop(base_provider);
        #[cfg(feature = "plugin-delta")]
        drop(fixture);
        #[cfg(feature = "plugin-delta")]
        if let Some(weak) = payment_weak {
            assert!(
                weak.upgrade().is_none(),
                "all seeded aliases die before original P refund"
            );
        }
        #[cfg(feature = "plugin-delta")]
        drop(fixture_p);
        assert_eq!(actual.task_context.memory_pool().reserved(), 0);
        *self.report.lock().unwrap() = Some(report);
        Err(AdapterFailure::new(
            "logicalComponentProbeComplete",
            "mechanism-only",
        ))
    }
}
fn run_logical(offset: u64) -> LogicalReport {
    let source = Source::new();
    let mut probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
    Arc::get_mut(&mut probe)
        .unwrap()
        .profile
        .execution
        .batch_size = 100;
    let adapter = Arc::new(LogicalAdapter {
        delegate: LocalAdapter(probe.clone()),
        offset,
        report: Mutex::new(None),
        #[cfg(feature = "plugin-delta")]
        fixture: None,
    });
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), adapter.clone(), None).unwrap();
    let hosted = HostedPlugin::serve(
        "parquet",
        "prisena.format.parquet.v1".into(),
        assembly,
        None,
    );
    let _unblock = Unblock(probe.clone());
    let session = open(&hosted, &source);
    let job = submit_local(&hosted, &session);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_zero(&probe);
    let report = adapter
        .report
        .lock()
        .unwrap()
        .take()
        .expect("actual central callback ran");
    assert!(hosted.connection.is_live());
    report
}
#[test]
fn logical_component_real_central_session_ordinary_optimizer_zero_offset_cold_warm() {
    let report = run_logical(0);
    assert_eq!(report.rounds, 2);
    assert!(report.whole_optimize_requests > 0 && report.whole_optimize_bytes > 0);
}
#[test]
fn logical_component_real_central_session_ordinary_optimizer_max_offset_cold_warm() {
    assert_eq!(run_logical((1_u64 << 53) - 1).rounds, 2);
}

#[test]
fn logical_component_small_schema_merge_pays_actual_destination_qualifier_backing() {
    // Isolate the real analyzer TableScan merge family, not the whole optimizer.
    // Both source and fresh-empty destination are constructed before capture.
    let slot = std::mem::size_of::<Option<datafusion::common::TableReference>>();
    assert!(
        slot > 1 && slot <= 1024,
        "selected fresh-reserve minimum is four slots"
    );
    let mut actual_bytes = [0_usize; 3];
    let mut quoted_bytes = [0_usize; 3];
    for n in 1_usize..=3 {
        let raw = fixed_schema(n, true);
        let source = datafusion::common::DFSchema::try_from_qualified_schema(
            datafusion::common::TableReference::bare("fixed"),
            &raw,
        )
        .unwrap();
        let mut destination = datafusion::common::DFSchema::empty();
        let dimensions = Dimensions::inspect(&raw, 1, 0, 1).unwrap();
        let (_, parts) =
            logical_quote::conditional_parts(dimensions, cfg!(debug_assertions)).unwrap();
        let quoted = parts
            .analyzer_scan_merge_field_and_qualifier_growth
            .checked_add(parts.analyzer_scan_merge_fields_arc)
            .unwrap()
            .checked_add(parts.analyzer_scan_merge_schema_arc)
            .unwrap();
        let ((), sample) = trace::capture(|| destination.merge(&source));
        assert!(!sample.overflow);
        assert_eq!(destination.fields().len(), n);
        for i in 0..n {
            assert!(Arc::ptr_eq(&destination.fields()[i], &raw.fields()[i]));
            assert_eq!(destination.qualified_field(i).0.unwrap().table(), "fixed");
        }
        // This reference points INTO the surviving destination qualifier Vec,
        // not into its shared table-name Arc. Locate the latest allocation that
        // contains it; address reuse in earlier freed requests is not ownership.
        let qualifier = destination.qualified_field(0).0.unwrap();
        let address = qualifier as *const datafusion::common::TableReference as usize;
        let backing = sample.requests[..sample.count]
            .iter()
            .rev()
            .find(|request| {
                request.address <= address
                    && address < request.address.checked_add(request.size).unwrap()
            })
            .expect("real destination qualifier backing is an observed request");
        assert_eq!(
            backing.align,
            std::mem::align_of::<Option<datafusion::common::TableReference>>()
        );
        assert_eq!(
            backing.size,
            4 * slot,
            "fresh destination extend reserves four slots at small N"
        );
        assert!(
            backing.size > n * slot,
            "len-only storage cannot pay this destination backing"
        );
        eprintln!(
            "small schema merge N={n} slot={slot} destination_request={backing:?} actual={} named_merge_quote={quoted} requests={:?}",
            sample.bytes,
            &sample.requests[..sample.count]
        );
        actual_bytes[n - 1] = sample.bytes;
        quoted_bytes[n - 1] = quoted;
    }
    // The old named merge-family formula must fail here for N=1/2/3.
    // The same unchanged test must pass after its real destination reserve is paid.
    assert!(
        actual_bytes
            .iter()
            .zip(quoted_bytes)
            .all(|(&actual, quoted)| actual <= quoted),
        "real merge source family exceeds its quote: actual={actual_bytes:?}, quoted={quoted_bytes:?}"
    );
}

#[cfg(feature = "plugin-delta")]
#[path = "reconciled_provider_tests.rs"]
mod reconciled_provider_tests;
