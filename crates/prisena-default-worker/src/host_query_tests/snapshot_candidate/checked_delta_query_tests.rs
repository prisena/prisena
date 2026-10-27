//! Actual ordinary Preview/SQL planning and official Delta execution over one
//! strict held source. Explicit source fixture P/W is not full native funding.
use super::*;
use prisena_plugin_delta::logical_component_fixture::same_session_probe;

#[derive(Clone, Copy)]
enum QueryColumns {
    Physical,
    Mapping,
    DeletionVector,
    Partition(Option<&'static str>),
    MappedPartition(Option<&'static str>),
    MissingNullable,
}
#[derive(Clone, Copy)]
enum QueryConstructor {
    Legacy,
    CurrentNoSubscriber,
}
enum RetainedQueryValue {
    Array {
        _array: datafusion::arrow::array::ArrayRef,
    },
    Buffer {
        _buffer: datafusion::arrow::buffer::Buffer,
    },
}

// Caller-paid inspection of the exact planned Arc, never a rebuilt metrics
// surrogate. Used after real execution/final fence for the negative topology.
fn original_delta_node(
    plan: &Arc<dyn datafusion::physical_plan::ExecutionPlan>,
) -> Option<Arc<dyn datafusion::physical_plan::ExecutionPlan>> {
    if plan
        .downcast_ref::<prisena_plugin_delta::logical_component_fixture::query_execution::CheckedDeltaScanExec>()
        .is_some()
    {
        return Some(plan.clone());
    }
    plan.children().into_iter().find_map(original_delta_node)
}

impl JoinedInputAdapter {
    fn run_checked_query(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
        held: HeldFixtureOpen,
        columns: QueryColumns,
        constructor: QueryConstructor,
    ) -> Result<AdapterResult, AdapterFailure> {
        let account = job.local_execution.as_ref().unwrap();
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        self.delegate.0.constructors.fetch_add(1, Ordering::AcqRel);
        {
            let mut observed = self.delegate.0.observed.lock().unwrap();
            observed.handles.push(account.clone());
            observed.task = Some(Arc::downgrade(actual.task_context));
            observed.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        let quote = match constructor {
            QueryConstructor::Legacy => held.joined_input_planning(),
            QueryConstructor::CurrentNoSubscriber => held.native_joined_input_planning(),
        }
        .unwrap();
        let parts = trace::capture_inspect(
            || match constructor {
                QueryConstructor::Legacy => held.metadata_planning_parts(),
                QueryConstructor::CurrentNoSubscriber => held.native_metadata_planning_parts(),
            },
            |_, trace, _| assert_eq!(trace.count, 0),
        )
        .unwrap();
        assert!(parts.kernel.physical_field_paths > 0);
        let total_p = QueryPlanningOwner::control_bytes().unwrap() + quote.total + 48 * 1024 * 1024;
        let p = QueryPlanningOwner::admit(actual.task_context, total_p).unwrap();
        let limits = QueryReadLimits {
            metadata_bytes: 4 * 1024 * 1024,
            data_bytes: 8 * 1024 * 1024,
            total_bytes: 12 * 1024 * 1024,
        };
        let input = match constructor {
            QueryConstructor::Legacy => {
                held.funded_query_input(&actual, &job, context, p.clone(), limits)
            }
            QueryConstructor::CurrentNoSubscriber => {
                held.funded_native_query_input(&actual, &job, context, p.clone(), limits)
            }
        }
        .unwrap();
        let payment = input.payment_weak();
        let query = input.checked_query(&actual, 8 * 1024 * 1024).unwrap();
        // This uses the same centrally constructed Session. Physical collection
        // explicitly passes its original Arc<TaskContext>; DataFrame::collect
        // would manufacture another TaskContext and is deliberately not used.
        let frame = actual.session.read_table(query.provider()).unwrap();
        let frame = match columns {
            QueryColumns::Physical | QueryColumns::Mapping | QueryColumns::DeletionVector => frame,
            QueryColumns::Partition(_) | QueryColumns::MappedPartition(_) => {
                frame.select_columns(&["region"]).unwrap()
            }
            QueryColumns::MissingNullable => frame
                .select_columns(&["flag", "small", "added", "label", "payload"])
                .unwrap(),
        };
        let preview = frame.limit(5, Some(7)).unwrap();
        let plan = actual
            .runtime
            .block_on(preview.create_physical_plan())
            .unwrap();
        let original_scan = original_delta_node(&plan).expect("actual official Delta node");
        let batches = actual
            .runtime
            .block_on(datafusion::physical_plan::collect(
                plan.clone(),
                actual.task_context.clone(),
            ))
            .unwrap();
        let mut expected = if matches!(columns, QueryColumns::DeletionVector) {
            6i64
        } else {
            5i64
        };
        for batch in &batches {
            match columns {
                QueryColumns::Physical | QueryColumns::Mapping | QueryColumns::DeletionVector => {
                    let values = batch
                        .column(0)
                        .as_any()
                        .downcast_ref::<datafusion::arrow::array::Int64Array>()
                        .unwrap();
                    for index in 0..values.len() {
                        assert_eq!(values.value(index), expected);
                        expected += 1;
                    }
                }
                QueryColumns::Partition(value) | QueryColumns::MappedPartition(value) => {
                    let values = batch
                        .column(0)
                        .as_any()
                        .downcast_ref::<datafusion::arrow::array::StringArray>()
                        .unwrap();
                    for actual in values.iter() {
                        assert_eq!(actual, value);
                        expected += 1;
                    }
                }
                QueryColumns::MissingNullable => {
                    assert_eq!(batch.num_columns(), 5);
                    for (column, expected_type) in batch.columns().iter().zip([
                        DataType::Boolean,
                        DataType::Int32,
                        DataType::Int64,
                        DataType::Utf8,
                        DataType::Binary,
                    ]) {
                        assert_eq!(column.data_type(), &expected_type);
                        assert_eq!(column.null_count(), batch.num_rows());
                    }
                    expected += batch.num_rows() as i64;
                }
            }
        }
        assert_eq!(
            expected,
            if matches!(columns, QueryColumns::DeletionVector) {
                13
            } else {
                12
            }
        );
        let alias = batches
            .last()
            .unwrap()
            .column(match columns {
                QueryColumns::MissingNullable => 4, // generated Binary offsets/null bitmap
                _ => 0,
            })
            .clone();
        let alias = if matches!(columns, QueryColumns::MappedPartition(_)) {
            // This is generated by the original partition transform, not an
            // input physical array. Retain its actual offset Buffer through
            // producer join/final fence and the original account-zero checks.
            let buffer = alias.to_data().buffers()[0].clone();
            drop(alias);
            RetainedQueryValue::Buffer { _buffer: buffer }
        } else if matches!(
            columns,
            QueryColumns::DeletionVector | QueryColumns::Mapping
        ) {
            let buffer = alias
                .as_any()
                .downcast_ref::<datafusion::arrow::array::Int64Array>()
                .unwrap()
                .values()
                .inner()
                .clone();
            drop(alias);
            RetainedQueryValue::Buffer { _buffer: buffer }
        } else {
            RetainedQueryValue::Array { _array: alias }
        };
        drop(batches);
        drop(plan);
        drop(preview);
        actual
            .session
            .register_table("data", query.provider())
            .unwrap();
        let sql = actual
            .runtime
            .block_on(
                actual
                    .session
                    .sql("SELECT COUNT(*) AS n, SUM(value) AS total FROM data"),
            )
            .unwrap();
        let plan = actual.runtime.block_on(sql.create_physical_plan()).unwrap();
        let rows = actual
            .runtime
            .block_on(datafusion::physical_plan::collect(
                plan.clone(),
                actual.task_context.clone(),
            ))
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].num_rows(), 1);
        let count = rows[0]
            .column(0)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::Int64Array>()
            .unwrap();
        let sum = rows[0]
            .column(1)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::Int64Array>()
            .unwrap();
        let removed = if matches!(columns, QueryColumns::DeletionVector) {
            3
        } else {
            0
        };
        let removed_sum = if matches!(columns, QueryColumns::DeletionVector) {
            0 + 255 + 8191
        } else {
            0
        };
        assert_eq!(count.value(0), 16_384 - removed);
        assert_eq!(sum.value(0), 134_209_536 - removed_sum);
        drop(rows);
        drop(plan);
        drop(sql);
        if matches!(columns, QueryColumns::MappedPartition(_)) {
            // COUNT alone asks for no data field or mapping key. Its real
            // cardinality still comes from the original checked row carrier.
            let count = actual
                .runtime
                .block_on(actual.session.sql("SELECT COUNT(*) AS n FROM data"))
                .unwrap();
            let count_plan = actual
                .runtime
                .block_on(count.create_physical_plan())
                .unwrap();
            let count_batches = actual
                .runtime
                .block_on(datafusion::physical_plan::collect(
                    count_plan.clone(),
                    actual.task_context.clone(),
                ))
                .unwrap();
            assert_eq!(
                count_batches
                    .iter()
                    .map(|batch| batch.num_rows())
                    .sum::<usize>(),
                1
            );
            assert_eq!(
                count_batches[0]
                    .column(0)
                    .as_any()
                    .downcast_ref::<datafusion::arrow::array::Int64Array>()
                    .unwrap()
                    .value(0),
                16_384
            );
            drop(count_batches);
            drop(count_plan);
            drop(count);
        }
        actual.session.deregister_table("data").unwrap();
        let fence = actual.runtime.block_on(query.finish()).unwrap();
        assert!(fence.metadata_delivered > 0);
        assert!(fence.data_delivered > 2 * 65536);
        {
            use datafusion::physical_expr::{Distribution, Partitioning};
            use datafusion::physical_plan::{
                ChildrenPropertiesMode, ExecutionPlan, ReplaceChildrenOptions,
                repartition::RepartitionExec,
            };
            let native = original_scan
                .downcast_ref::<prisena_plugin_delta::logical_component_fixture::query_execution::CheckedDeltaScanExec>()
                .unwrap();
            assert!(matches!(
                native
                    .input_distribution_requirements()
                    .into_per_child()
                    .as_slice(),
                [Distribution::SinglePartition]
            ));
            assert_eq!(native.benefits_from_input_partitioning(), vec![false]);
            assert!(
                native
                    .repartitioned(2, actual.task_context.session_config().options())
                    .unwrap()
                    .is_none()
            );
            // An independently constructed repartition wrapper is not an
            // admitted physical child, even with the same-source input. The
            // DV topology guard can reject it before the native source guard.
            let foreign: Arc<dyn ExecutionPlan> = Arc::new(
                RepartitionExec::try_new(native.input().clone(), Partitioning::RoundRobinBatch(2))
                    .unwrap(),
            );
            let error = original_scan
                .clone()
                .replace_children(
                    vec![foreign],
                    ReplaceChildrenOptions::new(ChildrenPropertiesMode::Recompute),
                )
                .unwrap_err();
            let expected = if matches!(columns, QueryColumns::DeletionVector) {
                "DV child contains unsupported node RepartitionExec"
            } else {
                "actual original checked file source"
            };
            assert!(error.to_string().contains(expected), "{error}");
        }
        drop(original_scan);
        drop(query);
        drop(p);
        drop(held);
        assert!(
            actual.task_context.memory_pool().reserved() > total_p,
            "retained ordinary Preview ArrayRef still keeps original helper W after producer join/final fence"
        );
        drop(alias);
        assert_eq!(
            actual.task_context.memory_pool().reserved(),
            total_p,
            "ordinary plans/readers have dropped; only actual Job original C/P escrow remains"
        );
        *self.payment.lock().unwrap() = Some(payment);
        self.completed.store(true, Ordering::Release);
        Err(AdapterFailure::new(
            "checkedDeltaQueryComplete",
            "mechanism-only",
        ))
    }
}

fn add_evolved_fields(root: &std::path::Path, nullable: bool) {
    let log = root.join("_delta_log/00000000000000000000.json");
    let mut actions: Vec<serde_json::Value> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let mut fields = vec![json!({"name":"value","type":"long","nullable":false,"metadata":{}})];
    for (name, kind) in [
        ("flag", "boolean"),
        ("small", "integer"),
        ("added", "long"),
        ("label", "string"),
        ("payload", "binary"),
    ] {
        fields.push(json!({"name":name,"type":kind,"nullable":nullable,"metadata":{}}));
    }
    actions[1]["metaData"]["schemaString"] =
        json!(json!({"type":"struct","fields":fields}).to_string());
    std::fs::write(
        log,
        actions
            .iter()
            .map(|action| action.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
}

fn run_actual_query(columns: QueryColumns, constructor: QueryConstructor, jobs: usize) {
    prisena_plugin_delta::logical_component_fixture::prepare_fixed_constructor_bootstrap();
    let source = Source::new();
    let root = range_fixture(&source);
    let dv_path = if matches!(columns, QueryColumns::DeletionVector) {
        use crate::host_query_tests::delta_dv_fixtures as dv;
        let raw = dv::payload(dv::Kind::Array);
        dv::install(&root, &raw, 3, false, None)
    } else {
        None
    };
    if let QueryColumns::Partition(value) = columns {
        // Modify only this new disposable metadata. The real file has no
        // region column: every output region buffer must be newly generated by
        // the official Delta transformer, never an input column alias.
        let log = root.join("_delta_log/00000000000000000000.json");
        let mut actions: Vec<serde_json::Value> = std::fs::read_to_string(&log)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let schema = json!({"type":"struct","fields":[
            {"name":"value","type":"long","nullable":false,"metadata":{}},
            {"name":"region","type":"string","nullable":true,"metadata":{}}
        ]});
        actions[1]["metaData"]["schemaString"] = json!(schema.to_string());
        actions[1]["metaData"]["partitionColumns"] = json!(["region"]);
        actions[2]["add"]["partitionValues"] = json!({"region":value});
        std::fs::write(
            log,
            actions
                .iter()
                .map(|action| action.to_string() + "\n")
                .collect::<String>(),
        )
        .unwrap();
    }
    if let QueryColumns::MissingNullable = columns {
        add_evolved_fields(&root, true);
    }
    if matches!(
        columns,
        QueryColumns::Mapping | QueryColumns::MappedPartition(_)
    ) {
        mapped_alias_fixture(&root);
    }
    if let QueryColumns::MappedPartition(value) = columns {
        mapped_partition_alias_fixture(&root, value);
    }
    let path = root.join("part.parquet");
    let mut probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
    Arc::get_mut(&mut probe)
        .unwrap()
        .profile
        .execution
        .batch_size = 256;
    let recorded = Arc::new(JoinedInputAdapter {
        delegate: LocalAdapter(probe.clone()),
        held: Mutex::new(None),
        one_less: false,
        completed: AtomicBool::new(false),
        payment: Mutex::new(None),
    });
    let callback_record = recorded.clone();
    let callback: same_session_probe::SameSessionInputProbe =
        Arc::new(move |job, context, actual, held| {
            callback_record.run_checked_query(job, context, actual, held, columns, constructor)
        });
    let adapter = same_session_probe::create(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &root,
        probe.profile,
        callback,
    );
    let assembly = crate::adapter::assemble_worker(
        &native_platform(),
        adapter,
        Some(&same_session_probe::MANIFEST),
    )
    .unwrap();
    let declared = assembly
        .catalog()
        .operation_catalog()
        .operations
        .iter()
        .find(|operation| operation.operation_key == same_session_probe::OPERATION)
        .unwrap();
    assert_eq!(
        declared.class,
        prisena_format_plugin_contract::OperationClassV1::LiveRead
    );
    let hosted = HostedPlugin::serve(
        "delta",
        same_session_probe::MANIFEST.provider_id(),
        assembly,
        None,
    );
    let (session, _) = open_table(&hosted, &root, "original-preview-query-open", b"{}").unwrap();
    for round in 0..jobs {
        if round != 0 {
            assert!(!prisena_plugin_delta::logical_component_fixture::constructor_candidate_diagnostics_off());
        }
        let job = hosted
            .workbench
            .submit_job(
                same_session_probe::OPERATION,
                &prisena_core::FormatJobTarget::Session {
                    session_handle: session.clone(),
                },
                prisena_core::PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap();
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("checkedDeltaQueryComplete")
        );
        assert!(recorded.completed.swap(false, Ordering::AcqRel));
        assert_eq!(probe.constructors.load(Ordering::Acquire), round + 1);
        assert_zero(&probe);
        assert!(
            recorded
                .payment
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .upgrade()
                .is_none()
        );
        assert_eq!(source_descriptor_count::<8>(&path), 1);
        if let Some(dv) = &dv_path {
            assert_eq!(source_descriptor_count::<8>(dv), 1);
        }
    }
    assert_eq!(probe.observed.lock().unwrap().handles.len(), jobs);
    assert_eq!(source_descriptor_count::<8>(&path), 1);
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    wait_source_closed(&path);
    if let Some(dv) = &dv_path {
        wait_source_closed(dv);
    }
    assert!(hosted.connection.is_live());
    assert!(
        !prisena_plugin_delta::logical_component_fixture::constructor_candidate_diagnostics_off(),
        "ordinary metadata dispatch has set the process-wide history flag"
    );
}

#[test]
fn actual_same_delta_session_preview_and_sql_execute_official_provider_over_funded_fn4() {
    // Official metadata dispatch sets tracing's process-wide ever flag even
    // with NoSubscriber. Keep this C diagnostics-off fixture in a fresh child;
    // do not reset tracing or relax the constructor's admission predicate.
    const CHILD: &str = "PRISENA_CHECKED_DELTA_QUERY_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::actual_same_delta_session_preview_and_sql_execute_official_provider_over_funded_fn4"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "fresh Query child failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        eprintln!(
            "Query child stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    assert!(
        prisena_plugin_delta::logical_component_fixture::constructor_candidate_diagnostics_off()
    );
    run_actual_query(QueryColumns::Physical, QueryConstructor::Legacy, 1);
}
#[test]
fn actual_partition_only_derived_arrays_keep_original_w_through_last_alias() {
    const CHILD: &str = "PRISENA_CHECKED_DELTA_PARTITION_CHILD";
    // 1024 UTF-8 bytes exceeds the old unproved256-byte row constant. The
    // physical file still has no region field; all its output bytes are made
    // by the ordinary Delta transformer and must retain the same original W.
    const LONG_PARTITION: &str = concat!(
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    );
    assert_eq!(LONG_PARTITION.len(), 1024);
    let cases = [
        Some("a"),
        None,
        Some(""),
        Some("null"),
        Some(LONG_PARTITION),
    ];
    if let Ok(case) = std::env::var(CHILD) {
        let index = case.parse::<usize>().unwrap();
        assert!(
            prisena_plugin_delta::logical_component_fixture::constructor_candidate_diagnostics_off(
            )
        );
        run_actual_query(
            QueryColumns::Partition(cases[index]),
            QueryConstructor::Legacy,
            1,
        );
        return;
    }
    let full = concat!(
        module_path!(),
        "::actual_partition_only_derived_arrays_keep_original_w_through_last_alias"
    );
    let exact = full.split_once("::").unwrap().1;
    for index in 0..cases.len() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, index.to_string())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "fresh partition child {index} failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        eprintln!(
            "partition child {index} stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn actual_second_delta_job_after_metadata_uses_current_no_subscriber_c_on_same_session() {
    // Child isolation protects unrelated legacy C fixtures, while the actual
    // test deliberately runs two complete Jobs in that same process/Host/File
    // Session. Each receives its own original central Task/P/C, never a cached
    // context/payment. The second starts after official metadata's ever flag.
    const CHILD: &str = "PRISENA_CURRENT_NO_SUBSCRIBER_DELTA_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::actual_second_delta_job_after_metadata_uses_current_no_subscriber_c_on_same_session"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "same-process Query child failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        eprintln!(
            "same-process Query child stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    run_actual_query(
        QueryColumns::Physical,
        QueryConstructor::CurrentNoSubscriber,
        2,
    );
}

#[path = "query_preparation_tests.rs"]
mod query_preparation_tests;

#[path = "ordinary_query_tests.rs"]
mod ordinary_query_tests;

#[test]
fn actual_missing_nullable_fields_keep_original_w_through_last_generated_alias() {
    const CHILD: &str = "PRISENA_CHECKED_DELTA_EVOLVED_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::actual_missing_nullable_fields_keep_original_w_through_last_generated_alias"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "evolution child failed: {stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(stdout.contains("test result: ok. 1 passed; 0 failed; 0 ignored;"));
        eprintln!(
            "missing nullable child stdout={stdout} stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    run_actual_query(QueryColumns::MissingNullable, QueryConstructor::Legacy, 1);
}

#[test]
fn actual_delta_dv_derived_buffer_alias_keeps_original_c_p_w_after_fence() {
    const CHILD: &str = "PRISENA_CHECKED_DELTA_DV_ALIAS_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::actual_delta_dv_derived_buffer_alias_keeps_original_c_p_w_after_fence"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "DV alias child failed: {stdout}\n{stderr}"
        );
        assert!(
            stdout.contains("test result: ok. 1 passed; 0 failed; 0 ignored;"),
            "{stdout}"
        );
        eprintln!("DV alias child stdout={stdout} stderr={stderr}");
        return;
    }
    // Same original central context/Task/P/C and Fn4 W. Retain an actual
    // official-filter-derived ArrayRef through producer join/final Required,
    // then prove last alias alone releases W, followed by current Job account0.
    run_actual_query(
        QueryColumns::DeletionVector,
        QueryConstructor::CurrentNoSubscriber,
        1,
    );
}

// Caller-paid setup for a real same-Task/final-fence/raw-Buffer ownership test.
// The separate ordinary mapped Host tests generate their first files in parent.
fn mapped_alias_fixture(root: &std::path::Path) {
    use datafusion::parquet::arrow::arrow_writer::{ArrowWriter, ArrowWriterOptions};
    let field = Field::new("unrelated_real_file_name", DataType::Int64, false).with_metadata(
        std::collections::HashMap::from([("PARQUET:field_id".into(), "1".into())]),
    );
    let schema = Arc::new(Schema::new(vec![field]));
    let values = datafusion::arrow::array::Int64Array::from_iter_values(0..16_384);
    let raw = RecordBatch::try_new(schema.clone(), vec![Arc::new(values)]).unwrap();
    let props = datafusion::parquet::file::properties::WriterProperties::builder()
        .set_max_row_group_row_count(Some(8_192))
        .set_dictionary_enabled(false)
        .set_encoding(datafusion::parquet::basic::Encoding::PLAIN)
        .set_compression(datafusion::parquet::basic::Compression::UNCOMPRESSED)
        .build();
    let options = ArrowWriterOptions::new()
        .with_properties(props)
        .with_skip_arrow_metadata(true);
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new_with_options(&mut bytes, schema, options).unwrap();
    writer.write(&raw).unwrap();
    writer.close().unwrap();
    assert!(bytes.len() > 2 * 65536);
    std::fs::write(root.join("part.parquet"), &bytes).unwrap();
    let schema=json!({"type":"struct","fields":[{"name":"value","type":"long","nullable":false,"metadata":{"delta.columnMapping.id":1,"delta.columnMapping.physicalName":"col-v"}}]}).to_string();
    let actions = [
        json!({"protocol":{"minReaderVersion":2,"minWriterVersion":5}}),
        json!({"metaData":{"id":"mapped-alias","format":{"provider":"parquet","options":{}},"schemaString":schema,"partitionColumns":[],"configuration":{"delta.columnMapping.mode":"id","delta.columnMapping.maxColumnId":"1"}}}),
        json!({"add":{"path":"part.parquet","partitionValues":{},"size":bytes.len(),"modificationTime":0,"dataChange":true}}),
    ];
    std::fs::write(
        root.join("_delta_log/00000000000000000000.json"),
        actions
            .iter()
            .map(|a| a.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
}
#[test]
fn actual_delta_id_mapping_raw_buffer_keeps_original_c_p_w_through_final_fence() {
    const CHILD: &str = "PRISENA_CHECKED_DELTA_MAPPING_ALIAS_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::actual_delta_id_mapping_raw_buffer_keeps_original_c_p_w_through_final_fence"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .contains("test result: ok. 1 passed; 0 failed; 0 ignored;")
        );
        return;
    }
    run_actual_query(
        QueryColumns::Mapping,
        QueryConstructor::CurrentNoSubscriber,
        1,
    );
}

fn mapped_partition_alias_fixture(root: &std::path::Path, value: Option<&str>) {
    let log = root.join("_delta_log/00000000000000000000.json");
    let mut actions: Vec<serde_json::Value> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let mut schema: serde_json::Value =
        serde_json::from_str(actions[1]["metaData"]["schemaString"].as_str().unwrap()).unwrap();
    schema["fields"].as_array_mut().unwrap().push(json!({"name":"region","type":"string","nullable":true,"metadata":{"delta.columnMapping.id":2,"delta.columnMapping.physicalName":"col-region"}}));
    actions[1]["metaData"]["schemaString"] = json!(schema.to_string());
    actions[1]["metaData"]["partitionColumns"] = json!(["region"]);
    actions[1]["metaData"]["configuration"]["delta.columnMapping.maxColumnId"] = json!("2");
    actions[2]["add"]["partitionValues"] = json!({"col-region":value});
    std::fs::write(
        log,
        actions
            .iter()
            .map(|action| action.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
}
#[test]
fn actual_delta_mapped_partition_only_keeps_generated_offset_buffer_through_fence() {
    const CHILD: &str = "PRISENA_CHECKED_DELTA_MAPPED_PARTITION_ALIAS_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::actual_delta_mapped_partition_only_keeps_generated_offset_buffer_through_fence"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .contains("test result: ok. 1 passed; 0 failed; 0 ignored;")
        );
        return;
    }
    // Independent fixtures per run, all under the same real centrally-created
    // Task per invocation. None/empty have real validity/offset buffers too.
    for value in [Some("mapped partition · 真实值"), Some(""), None] {
        run_actual_query(
            QueryColumns::MappedPartition(value),
            QueryConstructor::CurrentNoSubscriber,
            1,
        );
    }
}
