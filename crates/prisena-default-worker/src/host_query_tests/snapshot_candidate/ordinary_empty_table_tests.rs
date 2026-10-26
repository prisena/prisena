//! Genuine no-Add table: no Parquet file, fabricated row, count hint or carrier.
use super::*;
use prisena_format_worker_runtime::QueryMemoryAccount;
use prisena_plugin_delta::logical_component_fixture::same_session_probe;
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, QueryTable, QueryTableGuard, QueryTableRequest,
};
use prisena_plugin_sdk::catalog::AdapterContribution;
use std::sync::{
    Mutex, Weak,
    atomic::{AtomicUsize, Ordering},
};

fn empty_table_fixture(source: &Source) -> std::path::PathBuf {
    let root = source.root.join("genuine-empty-table");
    std::fs::create_dir_all(root.join("_delta_log")).unwrap();
    let fields = [
        ("value", "long", false),
        ("flag", "boolean", true),
        ("small", "integer", true),
        ("added", "long", true),
        ("label", "string", true),
        ("payload", "binary", true),
    ]
    .map(
        |(name, kind, nullable)| json!({"name":name,"type":kind,"nullable":nullable,"metadata":{}}),
    );
    let schema = json!({"type":"struct","fields":fields}).to_string();
    let actions = [
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        json!({"metaData":{"id":"genuine-empty-v0","format":{"provider":"parquet","options":{}},"schemaString":schema,"partitionColumns":["label"],"configuration":{}}}),
    ];
    std::fs::write(
        root.join("_delta_log/00000000000000000000.json"),
        actions
            .iter()
            .map(|action| action.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
    let entries = std::fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    assert_eq!(entries, vec![std::ffi::OsString::from("_delta_log")]);
    assert_eq!(
        std::fs::read_dir(root.join("_delta_log")).unwrap().count(),
        1
    );
    root.canonicalize().unwrap()
}

impl JoinedInputAdapter {
    fn run_empty_joined(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
        held: HeldFixtureOpen,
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
        let quote = trace::capture_inspect(
            || held.native_joined_input_planning(),
            |_, log, _| assert_eq!(log.count, 0),
        )
        .unwrap();
        assert_eq!(
            quote.total,
            quote.constructor + quote.source.total + quote.bridge.total
        );
        const FUTURE_NATIVE: usize = 48 * 1024 * 1024;
        let total = QueryPlanningOwner::control_bytes().unwrap() + quote.total + FUTURE_NATIVE
            - usize::from(self.one_less);
        let planning = QueryPlanningOwner::admit(actual.task_context, total).unwrap();
        // Explicit later source policy allowance is unavailable to C: q-1 must
        // still request the same complete prefix before any typed/seed copy.
        let future_native = planning.reserve(FUTURE_NATIVE).unwrap();
        let result = trace::capture_inspect(
            || {
                held.funded_native_query_input(
                    &actual,
                    &job,
                    context,
                    planning.clone(),
                    QueryReadLimits {
                        metadata_bytes: 1024 * 1024,
                        data_bytes: 1024 * 1024,
                        total_bytes: 2 * 1024 * 1024,
                    },
                )
            },
            |result, log, _| {
                if self.one_less {
                    assert!(matches!(
                        result,
                        Err(QueryInputFailure::Constructor(FixtureError::Funding(
                            FundingError::Capacity
                        )))
                    ));
                    assert_eq!(
                        log.count, 0,
                        "the same complete C/source request precedes every copy at q-1"
                    );
                }
            },
        );
        if self.one_less {
            assert!(matches!(
                result,
                Err(QueryInputFailure::Constructor(FixtureError::Funding(
                    FundingError::Capacity
                )))
            ));
            drop(future_native);
        } else {
            drop(future_native);
            let input = result.unwrap();
            assert_eq!(input.reconciled_seed_file_count(), Some(0));
            assert_eq!(input.source_snapshot(), QueryReadSnapshot::default());
            assert!(matches!(input.ranges().metadata_range(0,0..4,4),Err(prisena_plugin_delta::logical_component_fixture::range_reader::RangeError::Invalid("unknown active Add"))));
            assert_eq!(
                input.source_snapshot(),
                QueryReadSnapshot::default(),
                "no phantom file was opened or charged"
            );
            let schema = input.provider().schema();
            assert_empty_schema(&schema);
            let payment = input.payment_weak();
            let query = input.checked_query(&actual, 8 * 1024 * 1024).unwrap();
            let frame = actual.session.read_table(query.provider()).unwrap();
            let plan = actual
                .runtime
                .block_on(frame.create_physical_plan())
                .unwrap();
            let original_scan = original_delta_node(&plan).expect("genuine empty Delta transform");
            let batches = actual
                .runtime
                .block_on(datafusion::physical_plan::collect(
                    plan.clone(),
                    actual.task_context.clone(),
                ))
                .unwrap();
            assert_eq!(rows(&batches), 0);
            let value_owner = query.retained_value_owner();
            drop(batches);
            drop(plan);
            drop(frame);
            let fence = actual.runtime.block_on(query.finish()).unwrap();
            assert_eq!(fence.metadata_delivered, 0);
            assert_eq!(fence.data_delivered, 0);
            // Equal shape is no origin witness. The real context accepts only
            // its actual original EmptyExec Arc beneath official slice limits.
            {
                use datafusion::physical_plan::{
                    ChildrenPropertiesMode, ExecutionPlan, ReplaceChildrenOptions, empty::EmptyExec,
                };
                let native=original_scan.downcast_ref::<prisena_plugin_delta::logical_component_fixture::query_execution::CheckedDeltaScanExec>().unwrap();
                let mut leaf = native.input();
                loop {
                    if let Some(limit) =
                        leaf.downcast_ref::<datafusion::physical_plan::limit::LocalLimitExec>()
                    {
                        leaf = limit.input();
                    } else if let Some(limit) =
                        leaf.downcast_ref::<datafusion::physical_plan::limit::GlobalLimitExec>()
                    {
                        leaf = limit.input();
                    } else {
                        break;
                    }
                }
                assert!(leaf.is::<EmptyExec>());
                let foreign: Arc<dyn ExecutionPlan> =
                    Arc::new(EmptyExec::new(native.input().schema()));
                let error = original_scan
                    .clone()
                    .replace_children(
                        vec![foreign],
                        ReplaceChildrenOptions::new(ChildrenPropertiesMode::Recompute),
                    )
                    .unwrap_err();
                assert!(
                    error
                        .to_string()
                        .contains("actual original empty seed plan"),
                    "{error}"
                );
            }
            drop(original_scan);
            drop(query);
            assert_eq!(
                actual.task_context.memory_pool().reserved(),
                total,
                "empty source creates no W"
            );
            drop(value_owner);
            assert!(
                payment.upgrade().is_some(),
                "original actual Job escrow still covers bare schema use"
            );
            assert_eq!(actual.task_context.memory_pool().reserved(), total);
            assert_empty_schema(&schema);
            drop(schema);
            *self.payment.lock().unwrap() = Some(payment);
        }
        drop(planning);
        drop(held);
        self.completed.store(true, Ordering::Release);
        Err(AdapterFailure::new(
            "emptyDeltaInputFundingComplete",
            "mechanism-only",
        ))
    }
}

fn assert_empty_schema(schema: &Schema) {
    assert_eq!(schema.fields().len(), 6);
    for ((field, name), kind) in schema
        .fields()
        .iter()
        .zip(["value", "flag", "small", "added", "label", "payload"])
        .zip([
            DataType::Int64,
            DataType::Boolean,
            DataType::Int32,
            DataType::Int64,
            DataType::Utf8,
            DataType::Binary,
        ])
    {
        assert_eq!(field.name(), name);
        assert_eq!(field.data_type(), &kind);
    }
}

#[test]
fn actual_delta_empty_table_constructor_prepays_q_and_refuses_one_less_without_phantom_file() {
    if !exact_child(
        concat!(
            module_path!(),
            "::actual_delta_empty_table_constructor_prepays_q_and_refuses_one_less_without_phantom_file"
        ),
        "PRISENA_DELTA_EMPTY_TABLE_Q_CHILD",
    ) {
        return;
    }
    prisena_plugin_delta::logical_component_fixture::prepare_fixed_constructor_bootstrap();
    for one_less in [true, false] {
        let source = Source::new();
        let root = empty_table_fixture(&source);
        let log = root.join("_delta_log/00000000000000000000.json");
        let probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
        let recorded = Arc::new(JoinedInputAdapter {
            delegate: LocalAdapter(probe.clone()),
            held: Mutex::new(None),
            one_less,
            completed: AtomicBool::new(false),
            payment: Mutex::new(None),
        });
        let callback_record = recorded.clone();
        let callback: same_session_probe::SameSessionInputProbe =
            Arc::new(move |job, context, actual, held| {
                callback_record.run_empty_joined(job, context, actual, held)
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
        let hosted = HostedPlugin::serve(
            "delta",
            same_session_probe::MANIFEST.provider_id(),
            assembly,
            None,
        );
        let (session, _) = open_table(&hosted, &root, "empty-q-original-open", b"{}").unwrap();
        assert_eq!(source_descriptor_count::<8>(&log), 1);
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
            Some("emptyDeltaInputFundingComplete")
        );
        assert!(recorded.completed.load(Ordering::Acquire));
        assert_eq!(probe.constructors.load(Ordering::Acquire), 1);
        assert_zero(&probe);
        if let Some(payment) = recorded.payment.lock().unwrap().as_ref() {
            assert!(payment.upgrade().is_none());
        }
        assert_eq!(source_descriptor_count::<8>(&log), 1);
        release_file(&hosted, &session, &log);
    }
}

struct Observation {
    job: String,
    account: QueryMemoryAccount,
    task: Weak<datafusion::execution::TaskContext>,
    schema: Option<Weak<Schema>>,
    guard: Option<Weak<dyn QueryTableGuard>>,
}
struct ObserveEmptyQuery {
    inner: Arc<dyn DefaultFormatAdapter>,
    observed: Arc<Mutex<Vec<Observation>>>,
}
impl DefaultFormatAdapter for ObserveEmptyQuery {
    fn contribution(
        &self,
        platform: &prisena_format_plugin_contract::PlatformIdentity,
    ) -> AdapterContribution {
        self.inner.contribution(platform)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(job, context)
    }
    fn table_provider(
        &self,
        id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        let witness = request.query_job.as_ref().unwrap();
        witness
            .validate(request.task_context, &request.context)
            .unwrap();
        let job = witness.job_id().to_owned();
        let account = witness.account().clone();
        let task = Arc::downgrade(request.task_context);
        let table = self.inner.table_provider(id, request);
        let (schema, guard) = if let Ok(table) = &table {
            assert!(table.guard.retained_value_owner().is_some());
            (
                Some(Arc::downgrade(&table.provider.schema())),
                Some(Arc::downgrade(&table.guard)),
            )
        } else {
            (None, None)
        };
        self.observed.lock().unwrap().push(Observation {
            job,
            account,
            task,
            schema,
            guard,
        });
        table
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id)
    }
    fn release_owner(&self, owner: &prisena_format_plugin_contract::grpc_wire::OwnerReference) {
        self.inner.release_owner(owner)
    }
}

fn assert_empty_accounts_retired(observed: &Mutex<Vec<Observation>>) {
    for actual in observed.lock().unwrap().iter() {
        assert_eq!(actual.account.reserved(), 0);
        assert!(!actual.account.belongs_to(&actual.job));
        assert!(actual.task.upgrade().is_none());
        if let Some(schema) = &actual.schema {
            assert!(schema.upgrade().is_none());
        }
        if let Some(owner) = &actual.guard {
            assert!(owner.upgrade().is_none());
        }
    }
}
fn source_changed_without_data(hosted: &HostedPlugin, session: &str) {
    let job = submit_ordinary_query_with_settings(
        hosted,
        ordinary_query_probe::FUNCTION,
        session,
        "SELECT COUNT(*) AS n FROM data",
        OrdinarySettings::Defaults,
    );
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
    if let Some(reference) = terminal.result {
        assert_eq!(reference.encoded_bytes, 0);
        let (envelope, _) = run_evidence_segment(hosted, &job);
        assert!(envelope.result_coverage.is_none());
        hosted
            .workbench
            .accept_decoded_result(&job, reference)
            .unwrap();
    }
}

#[test]
fn actual_delta_empty_table_defaults_keep_schema_count_zero_source_fence_and_account_cleanup() {
    if !exact_child(
        concat!(
            module_path!(),
            "::actual_delta_empty_table_defaults_keep_schema_count_zero_source_fence_and_account_cleanup"
        ),
        "PRISENA_DELTA_EMPTY_TABLE_QUERY_CHILD",
    ) {
        return;
    }
    let source = Source::new();
    let root = empty_table_fixture(&source);
    let log = root.join("_delta_log/00000000000000000000.json");
    let raw = std::fs::read(&log).unwrap();
    let mtime = std::fs::metadata(&log).unwrap().modified().unwrap();
    let decoded = Arc::new(AtomicUsize::new(0));
    let hook_counter = decoded.clone();
    let inner = ordinary_query_probe::create_with_batch_checkpoint_hook(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &root,
        ordinary_query_probe::FixtureBudget {
            planning_bytes: 48 * 1024 * 1024,
            native_preparation_bytes: 8 * 1024 * 1024,
            source_reads: QueryReadLimits {
                metadata_bytes: 4 * 1024 * 1024,
                data_bytes: 8 * 1024 * 1024,
                total_bytes: 12 * 1024 * 1024,
            },
        },
        Arc::new(move || {
            hook_counter.fetch_add(1, Ordering::AcqRel);
        }),
    );
    let observed = Arc::new(Mutex::new(Vec::new()));
    let adapter: Arc<dyn DefaultFormatAdapter> = Arc::new(ObserveEmptyQuery {
        inner,
        observed: observed.clone(),
    });
    let assembly = crate::adapter::assemble_worker(
        &native_platform(),
        adapter,
        Some(&ordinary_query_probe::MANIFEST),
    )
    .unwrap();
    let hosted = HostedPlugin::serve(
        "delta",
        ordinary_query_probe::MANIFEST.provider_id(),
        assembly,
        None,
    );
    let (session, document) = open_table(&hosted, &root, "empty-table-query-open", b"{}").unwrap();
    let original: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&document).unwrap();
    assert_eq!(source_descriptor_count::<8>(&log), 1);
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n, SUM(value) AS total FROM data",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(rows(&batches), 1);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        0
    );
    assert!(batches[0].column(1).is_null(0));
    drop(batches);
    drop(claimed);
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT value, flag, small, added, label, payload FROM data",
        OrdinarySettings::Defaults,
    );
    let (_, schema, batches) = decode_frame(&claimed.frame);
    assert_empty_schema(&schema);
    assert_eq!(rows(&batches), 0);
    drop(batches);
    drop(schema);
    drop(claimed);
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n FROM data",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        0
    );
    drop(batches);
    drop(claimed);
    assert_empty_accounts_retired(&observed);
    // The empty physical plan still requires the same original metadata recipe.
    OpenOptions::new()
        .append(true)
        .open(&log)
        .unwrap()
        .write_all(b"\n")
        .unwrap();
    source_changed_without_data(&hosted, &session);
    std::fs::write(&log, &raw).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&log)
        .unwrap()
        .set_times(std::fs::FileTimes::new().set_modified(mtime + Duration::from_secs(1)))
        .unwrap();
    assert_eq!(std::fs::read(&log).unwrap(), raw);
    source_changed_without_data(&hosted, &session);
    release_file(&hosted, &session, &log);
    let (recovered, document) =
        open_table(&hosted, &root, "empty-table-recovery-open", b"{}").unwrap();
    let document: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&document).unwrap();
    assert_ne!(
        document.overview.source_revision,
        original.overview.source_revision
    );
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &recovered,
        "SELECT COUNT(*) AS n FROM data",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        0
    );
    assert_eq!(
        claimed.envelope.target.revision,
        prisena_plugin_sdk::plugin_support::query_revision(&document.overview.source_revision)
    );
    drop(batches);
    drop(claimed);
    assert_eq!(observed.lock().unwrap().len(), 6);
    assert_empty_accounts_retired(&observed);
    assert_eq!(
        decoded.load(Ordering::Acquire),
        0,
        "no data-file factory produced a batch"
    );
    assert_eq!(
        std::fs::read_dir(&root).unwrap().count(),
        1,
        "the table has only its real log directory"
    );
    release_file(&hosted, &recovered, &log);
}
