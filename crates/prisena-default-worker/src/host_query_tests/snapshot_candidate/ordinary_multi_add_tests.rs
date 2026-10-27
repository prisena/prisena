//! Genuine V0 multi-Add source through the ordinary factory/current Job.
//! Every oracle is generated physical data, never an Add Stats cardinality.
use super::*;
use datafusion::arrow::array::StringArray;
use datafusion::parquet::file::reader::{FileReader as _, SerializedFileReader};

// Caller-paid observation aliases the existing account; it never opens a
// replacement account/Task or retains the source/provider/result owner.
struct CompletedJob {
    id: String,
    account: prisena_format_worker_runtime::QueryMemoryAccount,
    task: std::sync::Weak<datafusion::execution::TaskContext>,
    guard: std::sync::Weak<dyn prisena_plugin_sdk::adapter::QueryTableGuard>,
}
type JobObservations = Arc<std::sync::Mutex<Vec<CompletedJob>>>;
struct ObserveMulti {
    inner: Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter>,
    jobs: JobObservations,
}
impl prisena_plugin_sdk::adapter::DefaultFormatAdapter for ObserveMulti {
    fn contribution(
        &self,
        platform: &prisena_format_plugin_contract::PlatformIdentity,
    ) -> prisena_plugin_sdk::catalog::AdapterContribution {
        self.inner.contribution(platform)
    }
    fn execute(
        &self,
        job: prisena_format_worker_runtime::AdapterJob,
        context: prisena_format_worker_runtime::JobExecutionContext,
    ) -> Result<
        prisena_format_worker_runtime::AdapterResult,
        prisena_format_worker_runtime::AdapterFailure,
    > {
        self.inner.execute(job, context)
    }
    fn table_provider(
        &self,
        session_id: &str,
        request: prisena_plugin_sdk::adapter::QueryTableRequest<'_>,
    ) -> Result<
        prisena_plugin_sdk::adapter::QueryTable,
        prisena_format_worker_runtime::AdapterFailure,
    > {
        let witness = request.query_job.as_ref().unwrap();
        // The binder receives the retained Session, not the operation's
        // Function id (checked by submit_ordinary_query_with_settings).
        assert_eq!(session_id, witness.session_id());
        witness
            .validate(request.task_context, &request.context)
            .unwrap();
        assert_eq!(request.task_context.session_config().batch_size(), 8_192);
        assert_eq!(
            request.task_context.session_config().target_partitions(),
            OrdinarySettings::Defaults.observed_partitions()
        );
        let job_id = witness.job_id().to_owned();
        let account = witness.account().clone();
        let task = Arc::downgrade(request.task_context);
        let table = self.inner.table_provider(session_id, request)?;
        assert!(table.guard.retained_value_owner().is_some());
        self.jobs.lock().unwrap().push(CompletedJob {
            id: job_id,
            account,
            task,
            guard: Arc::downgrade(&table.guard),
        });
        Ok(table)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &prisena_format_plugin_contract::grpc_wire::OwnerReference) {
        self.inner.release_owner(owner);
    }
}
fn multi_host(root: &Path) -> (HostedPlugin, JobObservations) {
    let jobs = Arc::new(std::sync::Mutex::new(Vec::new()));
    let inner = ordinary_query_probe::create(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        root,
        ordinary_query_probe::FixtureBudget {
            planning_bytes: 48 * 1024 * 1024,
            native_preparation_bytes: 8 * 1024 * 1024,
            source_reads: QueryReadLimits {
                metadata_bytes: 4 * 1024 * 1024,
                data_bytes: 8 * 1024 * 1024,
                total_bytes: 12 * 1024 * 1024,
            },
        },
    );
    let adapter = Arc::new(ObserveMulti {
        inner,
        jobs: jobs.clone(),
    });
    let assembly = crate::adapter::assemble_worker(
        &native_platform(),
        adapter,
        Some(&ordinary_query_probe::MANIFEST),
    )
    .unwrap();
    (
        HostedPlugin::serve(
            "delta",
            ordinary_query_probe::MANIFEST.provider_id(),
            assembly,
            None,
        ),
        jobs,
    )
}
fn assert_jobs_released(jobs: &std::sync::Mutex<Vec<CompletedJob>>) {
    let jobs = jobs.lock().unwrap();
    assert!(!jobs.is_empty());
    for job in jobs.iter() {
        assert_eq!(job.account.reserved(), 0, "{}", job.id);
        assert!(!job.account.belongs_to(&job.id));
        assert!(job.task.upgrade().is_none());
        assert!(job.guard.upgrade().is_none());
    }
}

struct FileCase {
    name: &'static str,
    encoded: &'static str,
    region: &'static str,
    first: i64,
    rows: usize,
    row_group: usize,
}
const CASES: [FileCase; 3] = [
    FileCase {
        name: "z part.parquet",
        encoded: "z%20part.parquet",
        region: "west",
        first: 10_000,
        rows: 37,
        row_group: 37,
    },
    FileCase {
        name: "a one.parquet",
        encoded: "a%20one.parquet",
        region: "north",
        first: 20_000,
        rows: 513,
        row_group: 128,
    },
    FileCase {
        name: "m row.parquet",
        encoded: "m%20row.parquet",
        region: "south",
        first: 30_000,
        rows: 1_025,
        row_group: 257,
    },
];
fn expected_sum(case: &FileCase) -> i64 {
    (case.first..case.first + case.rows as i64).sum()
}
fn multi_fixture(source: &Source) -> std::path::PathBuf {
    let root = source.root.join("ordinary-multi-add");
    std::fs::create_dir_all(root.join("_delta_log")).unwrap();
    let physical = Arc::new(Schema::new(vec![Field::new(
        "value",
        DataType::Int64,
        false,
    )]));
    let logical = json!({"type":"struct","fields":[
        {"name":"value","type":"long","nullable":false,"metadata":{}},
        {"name":"region","type":"string","nullable":true,"metadata":{}}
    ]})
    .to_string();
    let mut actions = vec![
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        json!({"metaData":{"id":"multi-add-v0","format":{"provider":"parquet","options":{}},"schemaString":logical,"partitionColumns":["region"],"configuration":{}}}),
    ];
    // Deliberately z,a,m rather than either sorted path order or partition order.
    for (index, case) in CASES.iter().enumerate() {
        let path = root.join(case.name);
        let values = Int64Array::from_iter_values(case.first..case.first + case.rows as i64);
        let batch = RecordBatch::try_new(physical.clone(), vec![Arc::new(values)]).unwrap();
        let properties = datafusion::parquet::file::properties::WriterProperties::builder()
            .set_max_row_group_row_count(Some(case.row_group))
            .build();
        let mut writer = datafusion::parquet::arrow::ArrowWriter::try_new(
            std::fs::File::create(&path).unwrap(),
            physical.clone(),
            Some(properties),
        )
        .unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
        let actual = SerializedFileReader::new(std::fs::File::open(&path).unwrap()).unwrap();
        assert_eq!(
            actual.metadata().file_metadata().num_rows(),
            case.rows as i64
        );
        assert_eq!(
            actual.metadata().num_row_groups(),
            case.rows.div_ceil(case.row_group)
        );
        for (group, metadata) in actual.metadata().row_groups().iter().enumerate() {
            assert_eq!(
                metadata.num_rows() as usize,
                (case.rows - group * case.row_group).min(case.row_group)
            );
        }
        let mut add = json!({"add":{"path":case.encoded,"size":std::fs::metadata(&path).unwrap().len(),
            "modificationTime":0,"dataChange":true,"partitionValues":{"region":case.region},
            "stats":json!({"numRecords":999_999,"minValues":{"value":-999},"maxValues":{"value":-999},"nullCount":{"value":0}}).to_string()}});
        if index == 1 {
            add["add"]["tags"] = json!({});
        }
        if index == 2 {
            add["add"]["tags"] = json!({"original":"third"});
        }
        actions.push(add);
    }
    std::fs::write(
        root.join("_delta_log/00000000000000000000.json"),
        actions
            .iter()
            .map(|action| action.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
    root.canonicalize().unwrap()
}
fn assert_aggregate(hosted: &HostedPlugin, session: &str) {
    let claimed = claim_ordinary_query_with_settings(
        hosted,
        ordinary_query_probe::FUNCTION,
        session,
        "SELECT COUNT(*) AS n, SUM(value) AS total FROM data",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(rows(&batches), 1);
    let batch = &batches[0];
    assert_eq!(
        batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        CASES.iter().map(|case| case.rows as i64).sum::<i64>()
    );
    assert_eq!(
        batch
            .column(1)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        CASES.iter().map(expected_sum).sum::<i64>()
    );
    drop(batches);
    drop(claimed);
}
fn release_multi(hosted: &HostedPlugin, session: &str, root: &Path) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    for case in &CASES {
        wait_source_closed(&root.join(case.name));
    }
    assert!(hosted.connection.is_live());
    assert_eq!(
        hosted.workbench.ownership_snapshot().fetched_result_bytes,
        0
    );
}
#[test]
fn actual_delta_ordinary_multi_add_reads_real_files_and_partition_filtered_ids() {
    if !exact_child(
        concat!(
            module_path!(),
            "::actual_delta_ordinary_multi_add_reads_real_files_and_partition_filtered_ids"
        ),
        "PRISENA_ORDINARY_DELTA_MULTI_ADD_CHILD",
    ) {
        return;
    }
    let source = Source::new();
    let root = multi_fixture(&source);
    let (hosted, jobs) = multi_host(&root);
    let (session, _) = open_table(&hosted, &root, "ordinary-multi-open", b"{}").unwrap();
    for case in &CASES {
        assert_eq!(source_descriptor_count::<8>(&root.join(case.name)), 1);
    }
    // Three successive ordinary Jobs retain one original File Session. Repeat
    // the complete aggregate after a cross-file deterministic ordered window.
    assert_aggregate(&hosted, &session);
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT value FROM data ORDER BY value LIMIT 11 OFFSET 35",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    let actual = batches
        .iter()
        .flat_map(|batch| {
            batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .values()
                .iter()
                .copied()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        (10_035..10_037).chain(20_000..20_009).collect::<Vec<_>>()
    );
    drop(batches);
    drop(claimed);
    assert_aggregate(&hosted, &session);
    // Current source filters are Unsupported: these WHERE clauses execute as
    // real engine residuals and verify each file's partition/value association.
    // They do NOT exercise replay pruning or compact-ID renumbering.
    for case in &CASES {
        let sql = format!(
            "SELECT region, COUNT(value) AS n, SUM(value) AS total FROM data WHERE region = '{}' GROUP BY region",
            case.region
        );
        let claimed = claim_ordinary_query_with_settings(
            &hosted,
            ordinary_query_probe::FUNCTION,
            &session,
            &sql,
            OrdinarySettings::Defaults,
        );
        let (_, _, batches) = decode_frame(&claimed.frame);
        assert_eq!(rows(&batches), 1);
        let batch = batches.iter().find(|batch| batch.num_rows() != 0).unwrap();
        assert_eq!(
            batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap()
                .value(0),
            case.region
        );
        assert_eq!(
            batch
                .column(1)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            case.rows as i64
        );
        assert_eq!(
            batch
                .column(2)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            expected_sum(case)
        );
        drop(batches);
        drop(claimed);
    }
    // Real engine residual filtering can exclude every decoded row. This is
    // COUNT0 over physical data, not an official pruned-all EmptyExec witness;
    // the current NoPredicate source still authenticates and reads its files.
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n FROM data WHERE region = 'absent'",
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
    drop(batches);
    drop(claimed);
    assert_jobs_released(&jobs);
    release_multi(&hosted, &session, &root);
}
#[test]
fn actual_delta_ordinary_one_changed_multi_add_refuses_and_new_open_recovers() {
    if !exact_child(
        concat!(
            module_path!(),
            "::actual_delta_ordinary_one_changed_multi_add_refuses_and_new_open_recovers"
        ),
        "PRISENA_ORDINARY_DELTA_MULTI_CHANGED_CHILD",
    ) {
        return;
    }
    let source = Source::new();
    let root = multi_fixture(&source);
    let (hosted, jobs) = multi_host(&root);
    let (session, bytes) = open_table(&hosted, &root, "ordinary-multi-source-open", b"{}").unwrap();
    let original_document: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&bytes).unwrap();
    assert_aggregate(&hosted, &session);
    let path = root.join(CASES[1].name);
    let original = std::fs::read(&path).unwrap();
    let before = std::fs::metadata(&path).unwrap().modified().unwrap();
    OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(&[0])
        .unwrap();
    for round in 0..2 {
        let failed = submit_ordinary_query_with_settings(
            &hosted,
            ordinary_query_probe::FUNCTION,
            &session,
            "SELECT COUNT(*) AS n FROM data",
            OrdinarySettings::Defaults,
        );
        let terminal = hosted.wait_terminal(&failed);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
        assert!(terminal.result.is_none());
        assert!(hosted.connection.is_live());
        if round == 0 {
            std::fs::write(&path, &original).unwrap();
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_times(std::fs::FileTimes::new().set_modified(before + Duration::from_secs(1)))
                .unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), original);
        }
    }
    assert_jobs_released(&jobs);
    release_multi(&hosted, &session, &root);
    let (session, bytes) = open_table(&hosted, &root, "ordinary-multi-reopened", b"{}").unwrap();
    let restored: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&bytes).unwrap();
    assert_ne!(
        restored.overview.source_revision,
        original_document.overview.source_revision
    );
    assert_aggregate(&hosted, &session);
    for case in &CASES {
        assert_eq!(source_descriptor_count::<8>(&root.join(case.name)), 1);
    }
    assert_jobs_released(&jobs);
    release_multi(&hosted, &session, &root);
}

#[path = "ordinary_json_tail_tests.rs"]
mod json_tail;

#[path = "ordinary_checkpoint_rows_tests.rs"]
mod ordinary_checkpoint_rows_tests;

#[path = "ordinary_dv_rows_tests.rs"]
mod ordinary_dv_rows_tests;

#[path = "ordinary_mapping_tests.rs"]
mod ordinary_mapping_tests;
