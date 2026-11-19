//! Real V2 manifest -> original planner -> NativeReader -> official equality
//! parser/binder/Arrow filter, through submitted ordinary Jobs. Explicit finite
//! fixture subdivisions do not activate Rows or qualify all P6 families.
use super::*;
#[cfg(feature = "query")]
use datafusion::arrow::array::Array;
use datafusion::arrow::array::{ArrayRef, BooleanArray, Float64Array, Int32Array};
use datafusion::arrow::buffer::Buffer;
use datafusion::parquet::file::reader::{FileReader, SerializedFileReader};
use prisena_plugin_iceberg::row_runtime::inline_read::ProjectedBatchProbe;
#[cfg(feature = "query")]
use prisena_plugin_iceberg::row_runtime::query_execution::{CheckedQuery, prepay_probe_guard};
#[cfg(feature = "query")]
use prisena_plugin_sdk::adapter::QueryTable;
use prisena_plugin_sdk::adapter::{GuardFuture, QueryTableGuard, RetainedValueOwner};
use prisena_plugin_sdk::query_funding::PlanningLease;
use std::collections::HashSet;

const WORKING: usize = 64 * 1024 * 1024;
const CHILD: &str = "PRISENA_ACTUAL_EQUALITY_NATIVE_CHILD";
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Key(Option<bool>, Option<i32>, Option<i64>, Option<&'static str>);
fn keys() -> [Key; 8] {
    [
        Key(Some(true), Some(1), Some(10), Some("x")),
        Key(Some(true), Some(1), Some(10), Some("x")),
        Key(Some(false), Some(2), Some(20), Some("y")),
        Key(None, Some(2), Some(20), Some("y")),
        Key(Some(true), None, Some(30), None),
        Key(Some(true), Some(3), None, Some("")),
        Key(Some(false), Some(4), Some(40), None),
        Key(None, None, None, None),
    ]
}
/// Independent tuple/set oracle. No SQL predicate, native Predicate, Arrow
/// comparison, manifest record_count or actual output feeds this computation.
fn oracle(existing_sequence: i64) -> Vec<i64> {
    let keys = keys();
    let delete_rows = [
        (5, vec![keys[0], keys[0], keys[7]]),
        (7, vec![keys[2], keys[4], keys[5]]),
    ];
    let mut ids = Vec::new();
    for (file, sequence) in [existing_sequence, 7].into_iter().enumerate() {
        let deleted = delete_rows
            .iter()
            .filter(|(seq, _)| *seq > sequence)
            .flat_map(|(_, rows)| rows.iter().copied())
            .collect::<HashSet<_>>();
        ids.extend(keys.iter().enumerate().filter_map(|(row, key)| {
            (!deleted.contains(key)).then_some((file as i64) * 100 + row as i64)
        }));
    }
    ids
}
fn field(name: &str, datatype: DataType, id: i32) -> Field {
    Field::new(name, datatype, true)
        .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), id.to_string())].into())
}
fn body(batch: RecordBatch, row_group_rows: usize) -> Vec<u8> {
    let options = ArrowWriterOptions::new()
        .with_skip_arrow_metadata(true)
        .with_properties(
            WriterProperties::builder()
                .set_compression(Compression::UNCOMPRESSED)
                .set_dictionary_enabled(false)
                .set_encoding(Encoding::PLAIN)
                .set_statistics_enabled(EnabledStatistics::None)
                .set_max_row_group_row_count(Some(row_group_rows))
                .build(),
        );
    let mut bytes = Vec::new();
    let mut writer =
        ArrowWriter::try_new_with_options(&mut bytes, batch.schema(), options).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    bytes
}
fn data_body(file: i64) -> Vec<u8> {
    let keys = keys();
    let schema = Arc::new(Schema::new(vec![
        field("id", DataType::Int64, 1),
        field("flag", DataType::Boolean, 2),
        field("small", DataType::Int32, 3),
        field("big", DataType::Int64, 4),
        field("text", DataType::Utf8, 5),
        field("floating", DataType::Float64, 6),
    ]));
    // Float data is legal but NEVER an equality key. Distinct NaN/zero values
    // are writer input only; no illegal floating-key semantics are claimed.
    let float = [f64::NAN, 0.0, -0.0, 1.0, -1.0, f64::INFINITY, 3.0, 4.0];
    let columns: Vec<ArrayRef> = vec![
        Arc::new(Int64Array::from_iter_values(
            (0..8).map(|row| file * 100 + row),
        )),
        Arc::new(BooleanArray::from(
            keys.iter().map(|key| key.0).collect::<Vec<_>>(),
        )),
        Arc::new(Int32Array::from(
            keys.iter().map(|key| key.1).collect::<Vec<_>>(),
        )),
        Arc::new(Int64Array::from(
            keys.iter().map(|key| key.2).collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            keys.iter().map(|key| key.3).collect::<Vec<_>>(),
        )),
        Arc::new(Float64Array::from_iter_values(float)),
    ];
    body(
        RecordBatch::try_new(schema, columns).unwrap(),
        if file == 0 { 4 } else { 5 },
    )
}
fn delete_body(rows: &[Key], wrong_id: bool) -> Vec<u8> {
    // Physical key order differs from equality_ids [3,5,2,4] and data order.
    // All association must come from REAL Parquet field IDs. Names intentionally
    // differ while retaining identical field IDs/types/optional status.
    let schema = Arc::new(Schema::new(vec![
        field("old_text", DataType::Utf8, if wrong_id { 99 } else { 5 }),
        field("old_flag", DataType::Boolean, 2),
        field("old_big", DataType::Int64, 4),
        field("old_small", DataType::Int32, 3),
    ]));
    let columns: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(
            rows.iter().map(|key| key.3).collect::<Vec<_>>(),
        )),
        Arc::new(BooleanArray::from(
            rows.iter().map(|key| key.0).collect::<Vec<_>>(),
        )),
        Arc::new(Int64Array::from(
            rows.iter().map(|key| key.2).collect::<Vec<_>>(),
        )),
        Arc::new(Int32Array::from(
            rows.iter().map(|key| key.1).collect::<Vec<_>>(),
        )),
    ];
    body(RecordBatch::try_new(schema, columns).unwrap(), 2)
}
const SCHEMA: &str = r#"{"type":"struct","schema-id":0,"fields":[
{"id":1,"name":"id","required":false,"type":"long"},
{"id":2,"name":"flag","required":false,"type":"boolean"},
{"id":3,"name":"small","required":false,"type":"int"},
{"id":4,"name":"big","required":false,"type":"long"},
{"id":5,"name":"text","required":false,"type":"string"},
{"id":6,"name":"floating","required":false,"type":"double"}]}"#;
fn write_fixture(sequence: i64, illegal_key: bool, wrong_id: bool) -> CompleteSource {
    let root = std::env::temp_dir().join(format!(
        "prisena-iceberg-equality-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).unwrap();
    let data = [data_body(0), data_body(1)];
    let keys = keys();
    let deletes = [
        delete_body(&[keys[0], keys[0], keys[7]], wrong_id),
        delete_body(&[keys[2], keys[4], keys[5]], wrong_id),
    ];
    prisena_plugin_iceberg::capture_probe::write_equality_row_fixture(
        &root,
        [(&data[0], 8), (&data[1], 8)],
        [(&deletes[0], 3), (&deletes[1], 3)],
        if illegal_key { &[6] } else { &[3, 5, 2, 4] },
        SCHEMA,
        sequence,
    )
    .unwrap();
    // Corroborate the disposable writer geometry and exact physical IDs from
    // actual Parquet metadata, not the manifest row-count declarations.
    for (index, expected) in [[4i64, 4], [5, 3]].into_iter().enumerate() {
        let reader = SerializedFileReader::new(
            std::fs::File::open(root.join(format!("data/part-{index}.parquet"))).unwrap(),
        )
        .unwrap();
        let metadata = reader.metadata();
        assert_eq!(metadata.num_row_groups(), 2);
        assert_eq!(
            metadata
                .row_groups()
                .iter()
                .map(|rg| rg.num_rows())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            metadata
                .file_metadata()
                .schema_descr()
                .columns()
                .iter()
                .map(|leaf| leaf.self_type().get_basic_info().id())
                .collect::<Vec<_>>(),
            [1, 2, 3, 4, 5, 6]
        );
    }
    for index in 0..2 {
        let reader = SerializedFileReader::new(
            std::fs::File::open(root.join(format!("delete/equality-{index}.parquet"))).unwrap(),
        )
        .unwrap();
        let metadata = reader.metadata();
        assert_eq!(
            metadata
                .row_groups()
                .iter()
                .map(|rg| rg.num_rows())
                .collect::<Vec<_>>(),
            [2, 1]
        );
        assert_eq!(
            metadata
                .file_metadata()
                .schema_descr()
                .columns()
                .iter()
                .map(|leaf| leaf.self_type().get_basic_info().id())
                .collect::<Vec<_>>(),
            [if wrong_id { 99 } else { 5 }, 2, 4, 3]
        );
    }
    source(root.canonicalize().unwrap())
}
fn source(root: PathBuf) -> CompleteSource {
    let members = [
        "metadata/selected.json",
        "metadata/list.avro",
        "metadata/manifest.avro",
        "metadata/equality-manifest.avro",
        "data/part-0.parquet",
        "data/part-1.parquet",
        "delete/equality-0.parquet",
        "delete/equality-1.parquet",
    ]
    .into_iter()
    .map(|name| {
        let metadata = std::fs::metadata(root.join(name)).unwrap();
        (metadata.dev(), metadata.ino())
    })
    .collect();
    CompleteSource { root, members }
}
#[derive(Default)]
struct Alias {
    closed: bool,
    buffer: Option<Buffer>,
}
struct Cleanup(Arc<Mutex<Alias>>);
impl Cleanup {
    fn clear(&self) {
        let mut alias = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        alias.closed = true;
        alias.buffer = None;
    }
}
impl Drop for Cleanup {
    fn drop(&mut self) {
        self.clear();
    }
}
struct Guard {
    inner: Arc<dyn QueryTableGuard>,
    validation: Mutex<Option<GuardFuture<'static>>>,
    cleanup: Option<Cleanup>,
    _payment: PlanningLease,
}
impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(cleanup) = &self.cleanup {
            cleanup.clear();
        }
        self.inner.request_stop();
    }
}
impl QueryTableGuard for Guard {
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        self.inner.retained_value_owner()
    }
    fn request_stop(&self) {
        self.inner.request_stop();
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        self.validation
            .lock()
            .unwrap()
            .take()
            .expect("one actual fixture final validation")
    }
    fn source_failure(&self) -> Option<AdapterFailure> {
        self.inner.source_failure()
    }
    fn engine_failure_subject(&self) -> Option<&'static str> {
        self.inner.engine_failure_subject()
    }
}
type Observation = (
    prisena_format_worker_runtime::QueryMemoryAccount,
    String,
    std::sync::Weak<dyn QueryTableGuard>,
    std::sync::Weak<datafusion::execution::TaskContext>,
);
fn arc_bytes<T>() -> usize {
    std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
        .extend(std::alloc::Layout::new::<T>())
        .unwrap()
        .0
        .pad_to_align()
        .size()
}
fn assert_retired(observations: &Mutex<Vec<Observation>>) {
    for (account, job, owner, task) in observations.lock().unwrap().iter() {
        assert_eq!(account.reserved(), 0);
        assert!(!account.belongs_to(job));
        assert!(owner.upgrade().is_none());
        assert!(task.upgrade().is_none());
    }
}
fn release(hosted: &HostedPlugin, capture: &CaptureProbe, fixture: &CompleteSource, session: &str) {
    let lease = capture.take_lease().unwrap();
    let (sent, received) = std::sync::mpsc::sync_channel(1);
    capture.after_next_release(move || sent.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(lease);
    assert_eq!(
        fixture.descriptors(),
        0,
        "Host remains alive after actual source drain/release"
    );
}
#[cfg(feature = "query")]
#[test]
fn actual_equality_native_field_ids_sequences_null_duplicates_projection_count_and_last_alias() {
    let roots = if let Some(value) = std::env::var_os(CHILD) {
        serde_json::from_str::<Vec<PathBuf>>(&value.into_string().unwrap()).unwrap()
    } else {
        let fixtures = [
            write_fixture(4, false, false),
            write_fixture(5, false, false),
            write_fixture(4, true, false),
        ];
        let roots = fixtures
            .iter()
            .map(|fixture| &fixture.root)
            .collect::<Vec<_>>();
        let name = format!(
            "{}::actual_equality_native_field_ids_sequences_null_duplicates_projection_count_and_last_alias",
            module_path!().split_once("::").expect("crate and module").1
        );
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name, "--nocapture"])
            .env(CHILD, serde_json::to_string(&roots).unwrap())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        loop {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap();
                let output = child.wait_with_output().unwrap();
                panic!(
                    "bounded actual EQ child timeout: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.contains("1 passed; 0 failed"), "{stdout}");
        print!("{stdout}");
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        return;
    };
    assert_eq!(roots.len(), 3);
    let fixtures = roots.into_iter().map(source).collect::<Vec<_>>();
    let alias = Arc::new(Mutex::new(Alias::default()));
    drop(alias.lock().unwrap());
    let capture_alias = alias.clone();
    let enabled = Arc::new(AtomicBool::new(false));
    let observing = enabled.clone();
    let reader_drops = Arc::new(AtomicUsize::new(0));
    let drops = reader_drops.clone();
    let probe = ProjectedBatchProbe {
        on_batch: Arc::new(move |batch| {
            let mut alias = capture_alias.lock().unwrap();
            if alias.closed || alias.buffer.is_some() {
                return;
            }
            assert_eq!(
                batch.num_columns(),
                1,
                "actual COUNT(id) excludes every EQ key"
            );
            assert_eq!(batch.schema_ref().field(0).name(), "id");
            let ids = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            assert!(!ids.is_empty());
            alias.buffer = Some(ids.values().inner().clone());
        }),
        reader_drops: reader_drops.clone(),
    };
    let observations = Arc::new(Mutex::new(Vec::<Observation>::new()));
    let records = observations.clone();
    let future_alias = alias.clone();
    let fence_seen = Arc::new(AtomicUsize::new(0));
    let fenced = fence_seen.clone();
    let query: QueryCallback = Arc::new(move |sessions, id, request| {
        let observing = observing.load(Ordering::Acquire);
        let witness = request.query_job.as_ref().unwrap();
        witness
            .validate(request.task_context, &request.context)
            .unwrap();
        let account = witness.account().clone();
        let job = witness.job_id().to_owned();
        let p = QueryPlanningOwner::admit(request.task_context, 32 * 1024 * 1024).unwrap();
        let source =
            QuerySource::new_ordinary(sessions, id, &request, p.clone(), read_limits()).unwrap();
        let provider = PaidProvider::new_ordinary(&source, &request).unwrap();
        let query = if observing {
            CheckedQuery::new_with_projected_probe(
                &source,
                provider,
                request.task_context,
                WORKING,
                probe.clone(),
            )
            .unwrap()
        } else {
            CheckedQuery::new(&source, provider, request.task_context, WORKING).unwrap()
        };
        let provider = query.provider();
        let inner = query.into_guard();
        assert!(inner.retained_value_owner().is_some());
        let owner = Arc::downgrade(&inner);
        records.lock().unwrap().push((
            account.clone(),
            job.clone(),
            owner,
            Arc::downgrade(request.task_context),
        ));
        let future_inner = inner.clone();
        let aliases = future_alias.clone();
        let drops = drops.clone();
        let seen = fenced.clone();
        let validation = prepay_probe_guard(&p, async move {
            let cleanup = observing.then(|| Cleanup(aliases.clone()));
            let result = future_inner.validate_after_execution().await;
            if result.is_ok() && observing {
                let snapshot = source.snapshot();
                assert_eq!(
                    (snapshot.metadata_in_flight, snapshot.data_in_flight),
                    (0, 0)
                );
                assert!(!snapshot.accounting_incomplete);
                assert!(snapshot.metadata_delivered > 0 && snapshot.data_delivered > 0);
                assert!(account.belongs_to(&job));
                assert_eq!(drops.load(Ordering::Acquire), 0);
                let mut alias = aliases.lock().unwrap();
                alias.closed = true;
                let buffer = alias
                    .buffer
                    .take()
                    .expect("actual key-excluding projected output");
                drop(alias);
                let before = account.reserved();
                drop(buffer);
                assert_eq!(drops.load(Ordering::Acquire), 1);
                assert_eq!(
                    before - account.reserved(),
                    WORKING as u64,
                    "last raw buffer releases original W after source quiescence"
                );
                seen.fetch_add(1, Ordering::AcqRel);
            }
            drop(cleanup);
            result
        })
        .unwrap();
        let prefix = "iceberg-complete-sha256:";
        let length = prefix.len() + 64;
        let payment = p.reserve(2 * length + arc_bytes::<Guard>() + 64).unwrap();
        let held = sessions
            .owned(id, Some(&request.window_id), "equality-oracle")
            .unwrap();
        let mut revision = String::with_capacity(length);
        revision.push_str(prefix);
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in held.revision() {
            revision.push(HEX[(byte >> 4) as usize] as char);
            revision.push(HEX[(byte & 15) as usize] as char);
        }
        let source_revision = revision.clone();
        revision.replace_range(prefix.len() - 1..prefix.len(), "-");
        let validation = Mutex::new(Some(validation));
        drop(validation.lock().unwrap());
        Ok(QueryTable {
            provider,
            metadata: Vec::new(),
            source_revision,
            revision_id: revision,
            binding_profile_id: "target.iceberg.session.v1",
            guard: Arc::new(Guard {
                inner,
                validation,
                cleanup: observing.then(|| Cleanup(future_alias.clone())),
                _payment: payment,
            }),
        })
    });
    let read: ReadCallback = Arc::new(|_, _, _, _| {
        Err(AdapterFailure::new(
            "unexpectedLocalRead",
            "equality-oracle",
        ))
    });
    let (hosted, capture, admission) = start_ready(read, query);
    for (index, sequence) in [4, 5].into_iter().enumerate() {
        let fixture = &fixtures[index];
        let session = open_ready(&hosted, fixture);
        let expected = oracle(sequence);
        assert_eq!(expected.len(), if sequence == 4 { 10 } else { 13 });
        for _ in 0..2 {
            let result = hosted.claim_function_query(
                ready_read::QUERY,
                &session,
                "SELECT id FROM data ORDER BY id",
            );
            let (_, schema, batches) = decode_frame(&result.frame);
            assert_eq!(schema.fields().len(), 1);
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
            assert_eq!(actual, expected);
            assert_eq!(result.plan_phases().len(), 4);
        }
        for sql in [
            "SELECT COUNT(*) AS n FROM data",
            "SELECT COUNT(id) AS n FROM data",
        ] {
            let result = hosted.claim_function_query(ready_read::QUERY, &session, sql);
            let (_, _, batches) = decode_frame(&result.frame);
            assert_eq!(rows(&batches), 1);
            assert_eq!(
                batches[0]
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .value(0),
                expected.len() as i64
            );
        }
        release(&hosted, &capture, fixture, &session);
        assert_retired(&observations);
    }
    // Illegal floating equality key is a real selected manifest declaration.
    // It must fail before literal/predicate construction; data floats above do
    // not grant identifier authority. Recover on the SAME running Host.
    let invalid = &fixtures[2];
    let session = open_ready(&hosted, invalid);
    let job =
        hosted.submit_function_query(ready_read::QUERY, &session, "SELECT COUNT(*) FROM data");
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("queryExecutionFailed")
    );
    let reference = terminal.result.expect("real failed Run evidence");
    assert_eq!(reference.encoded_bytes, 0);
    let (envelope, segment) = run_evidence_segment(&hosted, &job);
    assert!(envelope.result_coverage.is_none());
    assert!(
        segment_records(&segment)
            .iter()
            .any(|record| record["record"] == "planPhase")
    );
    hosted
        .workbench
        .accept_decoded_result(&job, reference)
        .unwrap();
    release(&hosted, &capture, invalid, &session);
    assert_retired(&observations);
    let fixture = &fixtures[0];
    let session = open_ready(&hosted, fixture);
    {
        let mut alias = alias.lock().unwrap();
        assert!(alias.buffer.is_none());
        alias.closed = false;
    }
    enabled.store(true, Ordering::Release);
    let result = hosted.claim_function_query(
        ready_read::QUERY,
        &session,
        "SELECT COUNT(id) AS n FROM data",
    );
    let (_, _, batches) = decode_frame(&result.frame);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        10
    );
    assert_eq!(fence_seen.load(Ordering::Acquire), 1);
    assert_eq!(reader_drops.load(Ordering::Acquire), 1);
    release(&hosted, &capture, fixture, &session);
    assert_retired(&observations);
    assert_eq!(
        admission
            .retained_headroom(capture.policy().unwrap())
            .unwrap(),
        full(&capture)
    );
}

struct ProviderSlot {
    provider: Mutex<Option<PaidProvider>>,
    _payment: PlanningLease,
}
struct ErrorAlias {
    error: datafusion::error::DataFusionError,
    _payment: PlanningLease,
}
#[test]
fn actual_equality_wrong_physical_id_keeps_original_error_schema_and_w_to_last_alias_then_same_host_recovers()
 {
    use prisena_plugin_iceberg::row_runtime::reader::{NativeReader, PositionParserErrorKind};
    use prisena_plugin_sdk::blocking_source::funded_task_table_blocking_batch_source;
    let fixtures = [
        write_fixture(4, false, true),
        write_fixture(4, false, false),
    ];
    let selected = Arc::new(AtomicUsize::new(0));
    let mode = selected.clone();
    let completed = Arc::new(AtomicUsize::new(0));
    let done = completed.clone();
    let accounts = Arc::new(Mutex::new(Vec::new()));
    let records = accounts.clone();
    let drops = Arc::new(AtomicUsize::new(0));
    let observed_drops = drops.clone();
    let probe = ProjectedBatchProbe {
        on_batch: Arc::new(|_| ()),
        reader_drops: drops.clone(),
    };
    let read: ReadCallback = Arc::new(move |job, context, actual, held| {
        let invalid = mode.load(Ordering::Acquire) == 0;
        records
            .lock()
            .unwrap()
            .push(job.local_execution.clone().unwrap());
        assert_eq!(held.row_members().unwrap().len(), 4);
        let p = QueryPlanningOwner::admit(actual.task_context, 32 * 1024 * 1024).unwrap();
        let source = QuerySource::new(
            held,
            &actual,
            actual.task_context,
            &job,
            context,
            p.clone(),
            read_limits(),
        )
        .unwrap();
        let provider = PaidProvider::new(&source, &actual).unwrap();
        let schemas = QuerySchemas::new(&source).unwrap();
        let expected = schemas.expected(&provider, None).unwrap();
        // Observer controls are independently prepaid. No new source, fake
        // batch, alternate parser, external schema owner or larger W is used.
        let slot_payment = p.reserve(arc_bytes::<ProviderSlot>() + 64).unwrap();
        let error_payment = p.reserve(arc_bytes::<ErrorAlias>()).unwrap();
        let slot = Arc::new(ProviderSlot {
            provider: Mutex::new(Some(provider)),
            _payment: slot_payment,
        });
        drop(slot.provider.lock().unwrap());
        let schema = expected.schema().clone();
        let factory_source = source.clone();
        let probe = probe.clone();
        let factory =
            move |rows, checkpoint, working, task: &Arc<datafusion::execution::TaskContext>| {
                let provider = slot.provider.lock().unwrap().take().unwrap();
                let execution = factory_source.execution(task, working, checkpoint).unwrap();
                let planned = provider
                    .prepare_scan(None, std::num::NonZeroUsize::MIN)
                    .unwrap()
                    .plan(execution)
                    .unwrap();
                let stream = planned
                    .probe_projected_batches(expected.clone(), rows, probe.clone())
                    .unwrap();
                Ok(stream.batches)
            };
        let funded = funded_task_table_blocking_batch_source(
            schema,
            WORKING,
            p.clone(),
            source.reads(),
            factory,
        )
        .unwrap();
        let mut stream = funded.execute(actual.task_context.clone());
        if invalid {
            let error = actual.runtime.block_on(async {
                loop {
                    match stream.next().await.expect("real wrong-ID file must fail") {
                        Ok(batch) => drop(batch),
                        Err(error) => break error,
                    }
                }
            });
            assert!(actual.runtime.block_on(stream.next()).is_none());
            let error = Arc::new(ErrorAlias {
                error,
                _payment: error_payment,
            });
            let last = error.clone();
            let addresses = {
                let original = NativeReader::probe_equality_error(&error.error)
                    .expect("actual Payment<ReaderOwner> schema chain");
                assert_eq!(original.kind(), PositionParserErrorKind::PreconditionFailed);
                assert!(!original.retryable());
                assert_eq!(original.raw_schema_field_count(), 4);
                assert_eq!(original.raw_schema_id(0), Some("99"));
                assert!(original.paid_owner_counts().0 > 0 && original.paid_owner_counts().1 > 0);
                (
                    original.original_address(),
                    original.schema_payment_address(),
                    original.raw_schema_address(),
                )
            };
            drop(stream);
            actual
                .runtime
                .block_on(funded.drain.close_and_wait())
                .unwrap();
            let failure = actual.runtime.block_on(source.finish()).unwrap_err();
            let RangeError::Source(cause) = &failure else {
                panic!("original failed producer fence: {failure:?}");
            };
            assert_eq!(
                cause.refusal(),
                Some(prisena_plugin_sdk::local_table::query_reads::TableReadRefusal::Accounting)
            );
            assert!(source.snapshot().accounting_incomplete);
            drop(failure);
            drop(funded);
            drop(schemas);
            drop(source);
            assert_eq!(observed_drops.load(Ordering::Acquire), 0);
            drop(error);
            let original = NativeReader::probe_equality_error(&last.error).unwrap();
            assert_eq!(
                (
                    original.original_address(),
                    original.schema_payment_address(),
                    original.raw_schema_address()
                ),
                addresses
            );
            assert!(original.paid_owner_counts().1 > 0);
            assert!(actual.task_context.memory_pool().reserved() > 0);
            assert_eq!(observed_drops.load(Ordering::Acquire), 0);
            drop(last);
            assert_eq!(observed_drops.load(Ordering::Acquire), 1);
        } else {
            drop(error_payment);
            let mut actual_ids = Vec::new();
            actual.runtime.block_on(async {
                while let Some(batch) = stream.next().await {
                    let batch = batch.unwrap();
                    actual_ids.extend(
                        batch
                            .column(0)
                            .as_any()
                            .downcast_ref::<Int64Array>()
                            .unwrap()
                            .values()
                            .iter()
                            .copied(),
                    );
                }
            });
            actual_ids.sort_unstable();
            assert_eq!(actual_ids, oracle(4));
            drop(stream);
            actual
                .runtime
                .block_on(funded.drain.close_and_wait())
                .unwrap();
            assert!(
                !actual
                    .runtime
                    .block_on(source.finish())
                    .unwrap()
                    .accounting_incomplete
            );
            drop(funded);
            drop(schemas);
            drop(source);
            assert_eq!(observed_drops.load(Ordering::Acquire), 1);
        }
        drop(p);
        assert_eq!(actual.task_context.memory_pool().reserved(), 0);
        done.fetch_add(1, Ordering::AcqRel);
        Err(AdapterFailure::new(
            "icebergEqualityLifetimeComplete",
            "mechanism-only",
        ))
    });
    let query: QueryCallback =
        Arc::new(|_, _, _| Err(AdapterFailure::new("unexpectedQuery", "equality-error")));
    let (hosted, capture, admission) = start_ready(read, query);
    for (index, fixture) in fixtures.iter().enumerate() {
        selected.store(index, Ordering::Release);
        drops.store(0, Ordering::Release);
        let session = open_ready(&hosted, fixture);
        let job = hosted
            .workbench
            .submit_job(
                ready_read::READ,
                &FormatJobTarget::Session {
                    session_handle: session.clone(),
                },
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap();
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("icebergEqualityLifetimeComplete")
        );
        assert!(terminal.result.is_none());
        assert_eq!(completed.load(Ordering::Acquire), index + 1);
        assert_eq!(drops.load(Ordering::Acquire), 1);
        let usage = accounts.lock().unwrap()[index].usage();
        assert_eq!(
            (usage.reserved, usage.registrations, usage.fault),
            (0, 0, false)
        );
        release(&hosted, &capture, fixture, &session);
        assert_eq!(
            admission
                .retained_headroom(capture.policy().unwrap())
                .unwrap(),
            full(&capture)
        );
    }
}

#[path = "iceberg_mixed_read_tests.rs"]
mod mixed_read_tests;
