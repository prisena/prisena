//! Synthetic retained providers exercise the real shared Query executor.
//! This grants no native-format source or reader-budget authority.
use super::*;
use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use datafusion::arrow::array::{ArrayRef, UInt64Array};
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::catalog::Session;
use datafusion::error::{DataFusionError, Result as EngineResult};
use datafusion::logical_expr::{Expr, TableType};
use datafusion::physical_plan::stream::RecordBatchStreamAdapter;
use datafusion::physical_plan::{
    DisplayAs, DisplayFormatType, ExecutionPlan, PlanProperties, SendableRecordBatchStream,
};
use prisena_plugin_sdk::adapter::{
    GuardFuture, QueryCatalog, QueryTableGuard, RetainedTable, SchemaQueryTable,
};

#[derive(Debug, Default)]
struct Observations {
    tasks: Mutex<Vec<usize>>,
    stopped: AtomicBool,
    final_checks: AtomicUsize,
    final_failure: AtomicBool,
}

impl QueryTableGuard for Observations {
    fn request_stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async {
            self.final_checks.fetch_add(1, Ordering::SeqCst);
            if self.final_failure.load(Ordering::SeqCst) {
                Err(AdapterFailure::new("sourceChanged", "catalog"))
            } else {
                Ok(())
            }
        })
    }
}

#[derive(Debug)]
struct ObservedTable {
    inner: RetainedTable,
    observations: Arc<Observations>,
    pending: bool,
}

impl TableProvider for ObservedTable {
    fn schema(&self) -> SchemaRef {
        self.inner.schema()
    }
    fn table_type(&self) -> TableType {
        TableType::Base
    }
    fn scan<'a, 'b, 'c, 'd, 'e>(
        &'a self,
        state: &'b dyn Session,
        projection: Option<&'c [usize]>,
        filters: &'d [Expr],
        limit: Option<usize>,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = EngineResult<Arc<dyn ExecutionPlan>>> + Send + 'e>,
    >
    where
        'a: 'e,
        'b: 'e,
        'c: 'e,
        'd: 'e,
        Self: 'e,
    {
        Box::pin(async move {
            assert!(!state.config_options().catalog.information_schema);
            let inner = self.inner.scan(state, projection, filters, limit).await?;
            Ok(Arc::new(ObservedExec {
                inner,
                observations: Arc::clone(&self.observations),
                pending: self.pending,
            }) as Arc<dyn ExecutionPlan>)
        })
    }
}

#[derive(Debug)]
struct ObservedExec {
    inner: Arc<dyn ExecutionPlan>,
    observations: Arc<Observations>,
    pending: bool,
}
impl DisplayAs for ObservedExec {
    fn fmt_as(&self, _: DisplayFormatType, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CatalogObservedExec")
    }
}
impl ExecutionPlan for ObservedExec {
    fn apply_expressions(
        &self,
        f: &mut dyn FnMut(
            &Arc<dyn datafusion::physical_expr::PhysicalExpr>,
        )
            -> EngineResult<datafusion::common::tree_node::TreeNodeRecursion>,
    ) -> EngineResult<datafusion::common::tree_node::TreeNodeRecursion> {
        self.inner.apply_expressions(f)
    }
    fn name(&self) -> &str {
        "CatalogObservedExec"
    }
    fn properties(&self) -> &Arc<PlanProperties> {
        self.inner.properties()
    }
    fn children(&self) -> Vec<&Arc<dyn ExecutionPlan>> {
        vec![&self.inner]
    }
    fn with_new_children(
        self: Arc<Self>,
        children: Vec<Arc<dyn ExecutionPlan>>,
    ) -> EngineResult<Arc<dyn ExecutionPlan>> {
        let [inner] = children
            .try_into()
            .map_err(|_| DataFusionError::Internal("one child required".into()))?;
        Ok(Arc::new(Self {
            inner,
            observations: Arc::clone(&self.observations),
            pending: self.pending,
        }))
    }
    fn execute(
        &self,
        partition: usize,
        context: Arc<TaskContext>,
    ) -> EngineResult<SendableRecordBatchStream> {
        assert!(
            !context
                .session_config()
                .options()
                .catalog
                .information_schema
        );
        self.observations
            .tasks
            .lock()
            .unwrap()
            .push(Arc::as_ptr(&context) as usize);
        if self.pending {
            Ok(Box::pin(RecordBatchStreamAdapter::new(
                self.schema(),
                futures_util::stream::pending(),
            )))
        } else {
            self.inner.execute(partition, context)
        }
    }
}

fn settings() -> DataFusionSettings {
    DataFusionSettings {
        memory_limit_mib: None,
        disk_spill: false,
        target_partitions: 1,
        executor_threads: 1,
        batch_size: 2,
        engine_options: vec![],
        enforce_batch_size_in_joins: true,
    }
}

fn relation(
    schema: &str,
    name: &str,
    rows: &[u64],
    observations: &Arc<Observations>,
    pending: bool,
) -> SchemaQueryTable {
    let schema_ref = Arc::new(Schema::new(vec![Field::new("id", DataType::UInt64, false)]));
    let batch = RecordBatch::try_new(
        Arc::clone(&schema_ref),
        vec![Arc::new(UInt64Array::from(rows.to_vec())) as ArrayRef],
    )
    .unwrap();
    SchemaQueryTable {
        schema: schema.to_owned(),
        table: name.to_owned(),
        provider: Arc::new(ObservedTable {
            inner: RetainedTable::new(schema_ref, move || Ok(batch.clone())),
            observations: Arc::clone(observations),
            pending,
        }),
    }
}

fn binding(tables: Vec<SchemaQueryTable>, observations: &Arc<Observations>) -> BoundQueryBinding {
    BoundQueryBinding::admit(
        QueryBinding::Schemas(QueryCatalog {
            tables,
            source_revision: "catalog-revision".into(),
            revision_id: "catalog-revision".into(),
            binding_profile_id: "target.catalog-test.v1",
            guard: observations.clone(),
        }),
        QueryTableLayoutV1::SchemaQualified,
    )
    .unwrap()
}

fn run(
    tables: Vec<SchemaQueryTable>,
    observations: &Arc<Observations>,
    sql: &str,
) -> Result<DataFusionQueryOutput, AdapterFailure> {
    let binding = binding(tables, observations);
    let options = settings();
    let runtime = current_thread_runtime("catalog-test").unwrap();
    let prior_tasks = observations.tasks.lock().unwrap().len();
    runtime.block_on(async {
        let prepared =
            prepare_query_context_for_layout(&options, None, QueryTableLayoutV1::SchemaQualified)
                .unwrap();
        let address = Arc::as_ptr(&prepared.task_context) as usize;
        let (planned, verdict) = execute_table_query_with_lifecycle(
            prepared,
            &binding,
            sql,
            "catalog-run",
            options,
            ExecutionRetentionLimits::managed_defaults(100),
            QueryExecutionResources::default(),
            None,
        )
        .await?;
        let result = settle_in_place(planned, verdict);
        assert!(
            observations
                .tasks
                .lock()
                .unwrap()
                .iter()
                .skip(prior_tasks)
                .all(|actual| *actual == address)
        );
        result
    })
}

#[test]
fn qualified_join_and_subqueries_report_exact_registered_relations_once_in_order() {
    let observations = Arc::new(Observations::default());
    let tables = || {
        vec![
            relation("left", "items", &[1, 2], &observations, false),
            relation("right", "items", &[2, 3], &observations, false),
        ]
    };
    let output = run(
        tables(),
        &observations,
        "SELECT l.id FROM \"left\".items l JOIN \"right\".items r ON l.id=r.id",
    )
    .unwrap();
    assert_eq!(output.tables, ["\"left\".\"items\"", "\"right\".\"items\""]);
    assert_eq!(output.execution.total_rows, 1);
    assert_eq!(
        output.execution.retained.batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<UInt64Array>()
            .unwrap()
            .value(0),
        2
    );
    assert!(observations.tasks.lock().unwrap().len() >= 2);
    assert_eq!(
        run(tables(), &observations, "SELECT id FROM \"right\".items")
            .unwrap()
            .tables,
        ["\"right\".\"items\""]
    );
    for sql in [
        "WITH x AS (SELECT * FROM \"right\".items) SELECT * FROM x WHERE id IN (SELECT id FROM \"left\".items)",
        "SELECT (SELECT MAX(id) FROM \"right\".items) FROM \"left\".items a JOIN \"left\".items b ON a.id=b.id",
    ] {
        assert_eq!(
            run(tables(), &observations, sql).unwrap().tables,
            ["\"left\".\"items\"", "\"right\".\"items\""]
        );
    }
    assert_eq!(observations.final_checks.load(Ordering::SeqCst), 4);
}

#[test]
fn native_identifier_components_and_information_schema_are_never_engine_aliases() {
    for (schema, table) in [
        ("public", "data"),
        ("information_schema", "tables"),
        ("datafusion", "select"),
        ("system", "MiXeD"),
        ("a.b", "雪\" dots.table"),
    ] {
        let observations = Arc::new(Observations::default());
        let reference = prisena_model::document::quote_query_relation(
            &prisena_model::document::QueryRelationV1 {
                schema: schema.into(),
                table: table.into(),
            },
        );
        let output = run(
            vec![relation(schema, table, &[7], &observations, false)],
            &observations,
            &format!("SELECT id FROM {reference}"),
        )
        .unwrap();
        assert_eq!(output.execution.total_rows, 1);
        assert_eq!(output.tables, [reference]);
    }
    let observations = Arc::new(Observations::default());
    let output = run(vec![], &observations, "SELECT 1").unwrap();
    assert!(output.tables.is_empty());
    for sql in [
        "SELECT * FROM data",
        "SELECT * FROM information_schema.tables",
    ] {
        assert_eq!(
            run(vec![], &observations, sql)
                .err()
                .expect("an unknown table fails planning")
                .code,
            "queryPlanningFailed"
        );
    }
    // DataFusion 56 would answer every SHOW from its virtual information
    // schema even while that schema is off; the planner keeps refusing them,
    // an EXPLAIN ANALYZE that would run one included.
    for sql in [
        "SHOW TABLES",
        "SHOW ALL",
        "SHOW FUNCTIONS",
        "SHOW datafusion.execution.batch_size",
        "EXPLAIN ANALYZE SHOW TABLES",
    ] {
        let failure = run(vec![], &observations, sql)
            .err()
            .expect("schema-qualified Query disables the virtual information schema");
        assert_eq!(failure.code, "queryPlanningFailed", "{sql}");
        assert!(failure.diagnostic().is_none(), "{sql}: {failure:?}");
    }
}

#[test]
fn catalog_refusals_stop_the_aggregate_guard_without_registering_partial_sets() {
    for case in 0..7 {
        let observations = Arc::new(Observations::default());
        let mut tables = vec![relation("s", "t", &[1], &observations, false)];
        let layout = if case == 6 {
            QueryTableLayoutV1::DataWithMetadata
        } else {
            QueryTableLayoutV1::SchemaQualified
        };
        match case {
            0 => tables.push(relation("s", "t", &[2], &observations, false)),
            1 => tables[0].schema = String::new(),
            2 => tables[0].table = "x\0y".into(),
            3 => {
                while tables.len() <= prisena_model::document::MAX_QUERY_CATALOG_TABLES {
                    tables.push(relation(
                        "s",
                        &format!("t{}", tables.len()),
                        &[1],
                        &observations,
                        false,
                    ));
                }
            }
            4 => {
                tables[0].schema =
                    "s".repeat(prisena_model::document::MAX_QUERY_IDENTIFIER_BYTES + 1)
            }
            5 => {
                tables[0].table =
                    "é".repeat(prisena_model::document::MAX_QUERY_IDENTIFIER_BYTES / 2 + 1)
            }
            _ => {}
        }
        let outcome = BoundQueryBinding::admit(
            QueryBinding::Schemas(QueryCatalog {
                tables,
                source_revision: "r".into(),
                revision_id: "r".into(),
                binding_profile_id: "target.catalog-test.v1",
                guard: observations.clone(),
            }),
            layout,
        );
        assert!(outcome.is_err());
        assert!(observations.stopped.load(Ordering::SeqCst));
        assert!(observations.tasks.lock().unwrap().is_empty());
    }
}

#[test]
fn exact_catalog_and_utf8_component_limits_are_accepted_without_truncation() {
    let observations = Arc::new(Observations::default());
    let schema = "é".repeat(prisena_model::document::MAX_QUERY_IDENTIFIER_BYTES / 2);
    let tables = (0..prisena_model::document::MAX_QUERY_CATALOG_TABLES)
        .map(|ordinal| relation(&schema, &format!("t{ordinal}"), &[1], &observations, false))
        .collect();
    let bound = binding(tables, &observations);
    let prepared =
        prepare_query_context_for_layout(&settings(), None, QueryTableLayoutV1::SchemaQualified)
            .unwrap();
    bound.register(&prepared.context).unwrap();
    let catalog = prepared.context.catalog("datafusion").unwrap();
    assert_eq!(
        catalog.schema(&schema).unwrap().table_names().len(),
        prisena_model::document::MAX_QUERY_CATALOG_TABLES
    );
    assert!(!observations.stopped.load(Ordering::SeqCst));
    drop(bound);
    assert!(observations.stopped.load(Ordering::SeqCst));
}

#[cfg(all(feature = "plugin-parquet", feature = "query"))]
#[test]
fn native_admission_rejects_a_layout_owned_option_hidden_from_the_generator() {
    let compiled = crate::plugin_factories::COMPILED
        .iter()
        .find(|plugin| {
            plugin.manifest.functions.iter().any(|function| {
                function.class == prisena_format_plugin_contract::OperationClassV1::EngineExecution
            })
        })
        .expect("the selected Query cohort has a native engine declaration");
    let manifest = prisena_plugin_sdk::plugin::PluginManifest {
        query_settings: &[DeclaredQuerySetting {
            key: "exposeInformationSchema",
            display_name: "Override layout policy",
            default: true,
            engine_keys: &["datafusion.catalog.information_schema"],
        }],
        ..compiled.manifest
    };
    let mut contribution = prisena_plugin_sdk::plugin_support::declared_contribution(&manifest);
    crate::catalog::retain_compiled(&mut contribution, &manifest);
    let failure = crate::catalog::validate_adapter_catalog(
        &crate::native_platform(),
        &contribution,
        Some(&manifest),
    )
    .expect_err("native declarations cannot bypass the layout-owned option policy");
    assert_eq!(
        failure.code,
        crate::catalog::CatalogErrorCode::ManifestMismatch
    );
    assert_eq!(failure.subject, "query-layout-setting");
}

#[test]
fn final_source_failure_and_interrupted_join_release_every_provider_and_actual_account() {
    let observations = Arc::new(Observations::default());
    observations.final_failure.store(true, Ordering::SeqCst);
    assert_eq!(
        run(
            vec![relation("s", "t", &[1], &observations, false)],
            &observations,
            "SELECT * FROM s.t"
        )
        .err()
        .expect("the final source fence refuses results"),
        AdapterFailure::new("sourceChanged", "catalog")
    );

    let observations = Arc::new(Observations::default());
    let tables = vec![
        relation("s", "a", &[1], &observations, true),
        relation("s", "b", &[1], &observations, true),
    ];
    let providers = tables
        .iter()
        .map(|table| Arc::downgrade(&table.provider))
        .collect::<Vec<_>>();
    let bound = binding(tables, &observations);
    let ledger = Arc::new(prisena_format_worker_runtime::QueryMemoryLedger::default());
    ledger.activate(Some(16 << 20)).unwrap();
    let memory = ledger.open("catalog-cancel").unwrap();
    let options = settings();
    let runtime = query_runtime(1).unwrap();
    let mut planned = runtime
        .block_on(prepare_query_with_resources_async(
            bound.guard.retained_value_owner(),
            prepare_query_context_for_layout(
                &options,
                Some(memory.clone()),
                QueryTableLayoutV1::SchemaQualified,
            )
            .unwrap(),
            |context| bound.register(context),
            "SELECT * FROM s.a JOIN s.b ON a.id=b.id",
            "catalog-cancel",
            options,
            ExecutionRetentionLimits::managed_defaults(100),
            QueryExecutionResources::default(),
            None,
            ExecutionErrorFormatting::Omit,
        ))
        .unwrap();
    runtime.block_on(async {
        assert!(
            tokio::time::timeout(
                Duration::from_millis(25),
                planned.drain(ExecutionErrorFormatting::Omit),
            )
            .await
            .is_err()
        );
    });
    assert!(!observations.tasks.lock().unwrap().is_empty());
    let settled = settle_query_attempt(
        planned,
        DrainVerdict::Canceled,
        bound,
        runtime,
        &CaptureSettings {
            budget_bytes: DEFAULT_RUN_METRICS_BYTES,
            cancel_drain: Duration::from_secs(5),
            cancellation: None,
        },
    )
    .unwrap();
    assert!(matches!(settled.verdict, DrainVerdict::Canceled));
    drop(settled);
    assert!(
        providers
            .iter()
            .all(|provider| provider.upgrade().is_none())
    );
    assert!(observations.stopped.load(Ordering::SeqCst));
    assert_eq!(observations.final_checks.load(Ordering::SeqCst), 0);
    memory.verify_zero().unwrap();
    memory.close().unwrap();
}

#[test]
fn aggregate_original_value_hold_survives_unused_relations_and_typed_empty_results() {
    use crate::query_registration::value_drop_tests::{assert_released, fixture};
    use std::sync::atomic::Ordering;

    for metrics in [RuntimeMetricsCapture::Off, RuntimeMetricsCapture::Collect] {
        for (sql, expected_rows) in [
            ("SELECT 1 AS one", Some(1)),
            ("SELECT id FROM \"s\".\"t0\" WHERE false", Some(0)),
            ("SELECT missing FROM \"s\".\"t0\"", None),
        ] {
            let options = settings();
            let runtime = query_runtime(options.executor_threads).unwrap();
            let prepared = runtime
                .block_on(async {
                    prepare_query_context_for_layout(
                        &options,
                        None,
                        QueryTableLayoutV1::SchemaQualified,
                    )
                })
                .unwrap();
            let (input, probe) = fixture(
                &prepared.task_context,
                QueryTableLayoutV1::SchemaQualified,
                false,
            );
            let bound =
                BoundQueryBinding::admit(input, QueryTableLayoutV1::SchemaQualified).unwrap();
            let outcome = runtime.block_on(execute_table_query_with_lifecycle(
                prepared,
                &bound,
                sql,
                "aggregate-original-value-owner",
                options,
                ExecutionRetentionLimits::managed_defaults(8),
                QueryExecutionResources {
                    runtime_metrics: metrics,
                    ..Default::default()
                },
                None,
            ));
            assert_eq!(probe.getters.load(Ordering::SeqCst), 1);
            assert!(
                !probe.schema_before_owner.load(Ordering::SeqCst),
                "schema/SQL planning preceded the canonical value hook"
            );
            if !sql.starts_with("SELECT 1") {
                assert!(probe.schema_calls.load(Ordering::SeqCst) > 0);
            }
            let Some(expected_rows) = expected_rows else {
                assert_eq!(outcome.err().unwrap().code, "queryPlanningFailed");
                drop(bound);
                drop(runtime);
                assert!(probe.task.upgrade().is_none());
                assert_released(&probe);
                continue;
            };
            let (planned, verdict) = outcome.unwrap();
            assert!(matches!(verdict, DrainVerdict::Succeeded));
            assert_eq!(
                probe.getters.load(Ordering::SeqCst),
                1,
                "the REAL caller acquires the sole hold before SQL, even with no scanned relation"
            );
            let settled = settle_query_attempt(
                planned,
                verdict,
                bound,
                runtime,
                &CaptureSettings {
                    budget_bytes: DEFAULT_RUN_METRICS_BYTES,
                    cancel_drain: Duration::from_secs(30),
                    cancellation: None,
                },
            )
            .unwrap();
            assert_eq!(probe.provider_drops.load(Ordering::SeqCst), probe.providers);
            assert!(probe.provider_saw_payment.load(Ordering::SeqCst));
            assert!(probe.guard_dropped.load(Ordering::SeqCst));
            assert!(
                probe.task.upgrade().is_none(),
                "the actual original Task retired"
            );
            assert_eq!(
                probe.owner_drops.load(Ordering::SeqCst),
                0,
                "the independent aggregate value hold survives source/Task/runtime retirement"
            );
            assert_eq!(probe.pool.reserved(), probe.original_bytes);
            let output = settled.into_output().unwrap();
            assert_eq!(output.execution.retained.rows, expected_rows);
            if expected_rows == 1 {
                assert!(output.tables.is_empty(), "SQL has no registered TableScan");
            } else {
                assert_eq!(output.tables, ["\"s\".\"t0\""]);
            }
            // The exact production Results encoder consumes retained output.
            // Both zero rows and SQL that never used a catalog relation must
            // keep the same original owner through schema/finish encoding.
            let encoded = encode_query_frame(
                output,
                QueryFrameFacts {
                    run_id: "aggregate-original-value-owner",
                    sql,
                    target_revision: "original-p-fixture",
                    row_limit: 8,
                    cell_character_limit: 32,
                    payload_limit_bytes: 1_048_576,
                },
            )
            .unwrap();
            assert!(!encoded.bytes.is_empty());
            assert_released(&probe);
        }
    }
}
