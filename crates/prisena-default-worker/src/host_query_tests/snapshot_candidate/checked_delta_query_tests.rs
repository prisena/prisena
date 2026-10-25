//! Actual ordinary Preview/SQL planning and official Delta execution over one
//! strict held source. Explicit source fixture P/W is not full native funding.
use super::*;
use prisena_plugin_delta::logical_component_fixture::same_session_probe;

#[derive(Clone, Copy)]
enum QueryColumns {
    Physical,
    Partition(Option<&'static str>),
}
impl JoinedInputAdapter {
    fn run_checked_query(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
        held: HeldFixtureOpen,
        columns: QueryColumns,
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
        let quote = held.joined_input_planning().unwrap();
        let parts = trace::capture_inspect(
            || held.metadata_planning_parts(),
            |_, trace, _| assert_eq!(trace.count, 0),
        )
        .unwrap();
        assert!(parts.kernel.physical_field_paths > 0);
        let total_p = QueryPlanningOwner::control_bytes().unwrap() + quote.total + 48 * 1024 * 1024;
        let p = QueryPlanningOwner::admit(actual.task_context, total_p).unwrap();
        let input = held
            .funded_query_input(
                &actual,
                &job,
                context,
                p.clone(),
                QueryReadLimits {
                    metadata_bytes: 4 * 1024 * 1024,
                    data_bytes: 8 * 1024 * 1024,
                    total_bytes: 12 * 1024 * 1024,
                },
            )
            .unwrap();
        let payment = input.payment_weak();
        let query = input.checked_query(&actual, 8 * 1024 * 1024).unwrap();
        // This uses the same centrally constructed Session. Physical collection
        // explicitly passes its original Arc<TaskContext>; DataFrame::collect
        // would manufacture another TaskContext and is deliberately not used.
        let frame = actual.session.read_table(query.provider()).unwrap();
        let frame = match columns {
            QueryColumns::Physical => frame,
            QueryColumns::Partition(_) => frame.select_columns(&["region"]).unwrap(),
        };
        let preview = frame.limit(5, Some(7)).unwrap();
        let plan = actual
            .runtime
            .block_on(preview.create_physical_plan())
            .unwrap();
        let batches = actual
            .runtime
            .block_on(datafusion::physical_plan::collect(
                plan.clone(),
                actual.task_context.clone(),
            ))
            .unwrap();
        let mut expected = 5i64;
        for batch in &batches {
            match columns {
                QueryColumns::Physical => {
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
                QueryColumns::Partition(value) => {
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
            }
        }
        assert_eq!(expected, 12);
        let alias = batches.last().unwrap().column(0).clone();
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
        assert_eq!(count.value(0), 16_384);
        assert_eq!(sum.value(0), 134_209_536);
        drop(rows);
        drop(plan);
        drop(sql);
        actual.session.deregister_table("data").unwrap();
        let fence = actual.runtime.block_on(query.finish()).unwrap();
        assert!(fence.metadata_delivered > 0);
        assert!(fence.data_delivered > 2 * 65536);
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

fn run_actual_query(columns: QueryColumns) {
    prisena_plugin_delta::logical_component_fixture::prepare_fixed_constructor_bootstrap();
    let source = Source::new();
    let root = range_fixture(&source);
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
            callback_record.run_checked_query(job, context, actual, held, columns)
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
    assert!(recorded.completed.load(Ordering::Acquire));
    assert_eq!(probe.constructors.load(Ordering::Acquire), 1);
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
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    wait_source_closed(&path);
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
    run_actual_query(QueryColumns::Physical);
}
#[test]
fn actual_partition_only_derived_arrays_keep_original_w_through_last_alias() {
    const CHILD: &str = "PRISENA_CHECKED_DELTA_PARTITION_CHILD";
    let cases = [Some("a"), None, Some(""), Some("null")];
    if let Ok(case) = std::env::var(CHILD) {
        let index = case.parse::<usize>().unwrap();
        assert!(
            prisena_plugin_delta::logical_component_fixture::constructor_candidate_diagnostics_off(
            )
        );
        run_actual_query(QueryColumns::Partition(cases[index]));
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
