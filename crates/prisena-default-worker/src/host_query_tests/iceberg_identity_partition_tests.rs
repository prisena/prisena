//! Actual Manifest Identity slots -> original transformer / registered Query.
//! The mechanism subdivisions below are fixtures, never a production C/P/W bill.
use super::*;
use datafusion::arrow::array::{Array, ArrayRef, BooleanArray, Float64Array, Int32Array};
use datafusion::arrow::buffer::Buffer;
use datafusion::parquet::file::reader::{FileReader, SerializedFileReader};
use prisena_plugin_iceberg::capture_probe::{
    IdentityPartitionFixture as Mode, write_identity_partition_row_fixture,
};
use prisena_plugin_iceberg::row_runtime::inline_read::ProjectedBatchProbe;
use prisena_plugin_iceberg::row_runtime::query_execution::{CheckedQuery, prepay_probe_guard};
use prisena_plugin_sdk::adapter::{GuardFuture, QueryTable, QueryTableGuard, RetainedValueOwner};
use prisena_plugin_sdk::query_funding::PlanningLease;
use std::io::Write;
const WORKING: usize = 64 * 1024 * 1024;
fn physical_region(row: usize) -> Option<String> {
    match row % 4 {
        0 => None,
        1 => Some(String::new()),
        2 => Some(format!("physical-WEST-{row:03}")),
        _ => Some(format!("物理-{row:03}")),
    }
}
fn expected_region(mode: Mode, part: usize, row: usize) -> Option<String> {
    if matches!(mode, Mode::PhysicalWins | Mode::WrongPhysicalId) {
        return physical_region(row);
    }
    if part == 0 && matches!(mode, Mode::NullAndUnicode | Mode::RequiredNull) {
        None
    } else if part == 0 {
        Some(String::new())
    } else {
        Some("分区-東".into())
    }
}
fn fixture(mode: Mode) -> CompleteSource {
    let present = matches!(mode, Mode::PhysicalWins | Mode::WrongPhysicalId);
    let mut fields = vec![
        Field::new("id", DataType::Int64, true)
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.into(), "1".into())].into()),
    ];
    if present {
        fields.push(
            Field::new("region", DataType::Utf8, true).with_metadata(
                [(
                    PARQUET_FIELD_ID_META_KEY.into(),
                    if mode == Mode::WrongPhysicalId {
                        "99".into()
                    } else {
                        "2".into()
                    },
                )]
                .into(),
            ),
        )
    }
    let schema = Arc::new(Schema::new(fields));
    let mut columns: Vec<ArrayRef> = vec![Arc::new(Int64Array::from_iter_values(0i64..257))];
    if present {
        columns.push(Arc::new(StringArray::from_iter(
            (0..257).map(physical_region),
        )))
    }
    let batch = RecordBatch::try_new(schema.clone(), columns).unwrap();
    let properties = WriterProperties::builder()
        .set_compression(Compression::UNCOMPRESSED)
        .set_dictionary_enabled(false)
        .set_encoding(Encoding::PLAIN)
        .set_statistics_enabled(EnabledStatistics::None)
        .set_max_row_group_row_count(Some(256))
        .build();
    let options = ArrowWriterOptions::new()
        .with_skip_arrow_metadata(true)
        .with_properties(properties);
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new_with_options(&mut bytes, schema, options).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    let root = std::env::temp_dir().join(format!(
        "prisena-identity-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).unwrap();
    write_identity_partition_row_fixture(&root, &bytes, 257, mode).unwrap();
    for part in [0, 1] {
        let reader = SerializedFileReader::new(
            std::fs::File::open(root.join(format!("data/part-{part}.parquet"))).unwrap(),
        )
        .unwrap();
        assert_eq!(
            reader
                .metadata()
                .row_groups()
                .iter()
                .map(|g| g.num_rows())
                .collect::<Vec<_>>(),
            [256, 1]
        );
        assert_eq!(
            reader
                .metadata()
                .file_metadata()
                .schema_descr()
                .num_columns(),
            1 + usize::from(present)
        );
    }
    let root = root.canonicalize().unwrap();
    let members = [
        "metadata/selected.json",
        "metadata/list.avro",
        "metadata/manifest.avro",
        "data/part-0.parquet",
        "data/part-1.parquet",
    ]
    .iter()
    .map(|p| {
        let m = std::fs::metadata(root.join(p)).unwrap();
        (m.dev(), m.ino())
    })
    .collect();
    CompleteSource { root, members }
}
#[derive(Default)]
struct Raw {
    closed: bool,
    values: Option<Buffer>,
    offsets: Option<Buffer>,
}
struct Cleanup(Arc<Mutex<Raw>>);
impl Cleanup {
    fn clear(&self) {
        let mut a = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        a.closed = true;
        a.values = None;
        a.offsets = None;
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
        if let Some(c) = &self.cleanup {
            c.clear();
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
            .expect("one actual identity fixture final validation")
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
type Mutation = (Arc<std::sync::atomic::AtomicBool>, Arc<std::path::PathBuf>);
fn query(
    observations: Arc<Mutex<Vec<Observation>>>,
    observing: bool,
    raw: Arc<Mutex<Raw>>,
    drops: Arc<AtomicUsize>,
    final_seen: Arc<std::sync::atomic::AtomicBool>,
    mutate: Option<Mutation>,
) -> QueryCallback {
    Arc::new(move |sessions, session, request| {
        let held = sessions
            .owned(session, Some(&request.window_id), "identity-test")
            .unwrap();
        assert_eq!(held.table_metadata().current_schema_id(), 0);
        let header = held.occurrences()[0].manifest().metadata();
        assert_eq!(header.schema.schema_id(), 0);
        assert_eq!(header.partition_spec.fields().len(), 5);
        assert_eq!(header.partition_spec.fields()[0].source_id, 2);
        assert_eq!(header.partition_spec.fields()[0].field_id, 1000);
        assert_eq!(header.partition_spec.fields()[0].name, "part_region");
        assert_eq!(
            held.table_metadata()
                .current_schema()
                .as_struct()
                .fields()
                .len(),
            6
        );
        assert_eq!(request.task_context.session_config().batch_size(), 8192);
        let witness = request.query_job.as_ref().unwrap();
        witness
            .validate(request.task_context, &request.context)
            .unwrap();
        let account = witness.account().clone();
        let job = witness.job_id().to_owned();
        let p = QueryPlanningOwner::admit(request.task_context, 32 * 1024 * 1024).unwrap();
        let source =
            QuerySource::new_ordinary(sessions, session, &request, p.clone(), read_limits())
                .unwrap();
        let provider = PaidProvider::new_ordinary(&source, &request).unwrap();
        let aliases = raw.clone();
        let probe = ProjectedBatchProbe {
            on_batch: Arc::new(move |batch| {
                let mut a = aliases.lock().unwrap();
                if observing && !a.closed && a.values.is_none() {
                    let index = batch.schema_ref().index_of("region").unwrap();
                    let array = batch
                        .column(index)
                        .as_any()
                        .downcast_ref::<StringArray>()
                        .unwrap();
                    assert_eq!(array.null_count(), 0);
                    // This is the ORIGINAL official newly repeated constant's
                    // values AND offsets, not a fake/output-decoded batch.
                    a.values = Some(array.values().clone());
                    a.offsets = Some(array.offsets().inner().inner().clone());
                }
            }),
            reader_drops: drops.clone(),
        };
        let q = if observing {
            CheckedQuery::new_with_projected_probe(
                &source,
                provider,
                request.task_context,
                WORKING,
                probe,
            )
        } else {
            CheckedQuery::new(&source, provider, request.task_context, WORKING)
        }
        .unwrap();
        let provider = q.provider();
        let inner = q.into_guard();
        assert!(inner.retained_value_owner().is_some());
        let owner = Arc::downgrade(&inner);
        observations.lock().unwrap().push((
            account.clone(),
            job.clone(),
            owner,
            Arc::downgrade(request.task_context),
        ));
        let finish = inner.clone();
        let aliases = raw.clone();
        let read_drops = drops.clone();
        let seen = final_seen.clone();
        let mutation = mutate.clone();
        let validation = prepay_probe_guard(&p, async move {
            let cleanup = observing.then(|| Cleanup(aliases.clone()));
            if let Some((once, path)) = &mutation
                && once.swap(false, Ordering::AcqRel)
            {
                let snapshot = source.snapshot();
                assert_eq!(
                    (snapshot.data_in_flight, snapshot.metadata_in_flight),
                    (0, 0)
                );
                assert!(snapshot.data_delivered > 0 && snapshot.metadata_delivered > 0);
                std::fs::OpenOptions::new()
                    .append(true)
                    .open(path.as_ref())
                    .unwrap()
                    .write_all(b" ")
                    .unwrap();
            }
            let result = finish.validate_after_execution().await;
            if result.is_ok() && observing {
                let fence = source.snapshot();
                assert_eq!((fence.metadata_in_flight, fence.data_in_flight), (0, 0));
                assert!(!fence.accounting_incomplete);
                assert!(fence.metadata_delivered > 0 && fence.data_delivered > 0);
                assert!(account.belongs_to(&job));
                assert_eq!(read_drops.load(Ordering::Acquire), 0);
                let mut a = aliases.lock().unwrap();
                a.closed = true;
                let values = a.values.take().unwrap();
                let last = a.offsets.take().unwrap();
                drop(a);
                let before = account.reserved();
                drop(values);
                assert_eq!(read_drops.load(Ordering::Acquire), 0);
                assert_eq!(before, account.reserved());
                drop(last);
                assert_eq!(read_drops.load(Ordering::Acquire), 1);
                assert_eq!(before - account.reserved(), WORKING as u64);
                seen.store(true, Ordering::Release);
            }
            drop(cleanup);
            result
        })
        .unwrap();
        let prefix = "iceberg-complete-sha256:";
        let length = prefix.len() + 64;
        let fixed = std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
            .extend(std::alloc::Layout::new::<Guard>())
            .unwrap()
            .0
            .pad_to_align()
            .size();
        let payment = p.reserve(2 * length + fixed + 64).unwrap();
        let mut revision = String::with_capacity(length);
        revision.push_str(prefix);
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in held.revision() {
            revision.push(HEX[(byte >> 4) as usize] as char);
            revision.push(HEX[(byte & 15) as usize] as char);
        }
        let source_revision = revision.clone();
        revision.replace_range(prefix.len() - 1..prefix.len(), "-");
        assert!(prisena_format_plugin_contract::grpc::valid_wire_id(
            &revision, 160
        ));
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
                cleanup: observing.then(|| Cleanup(raw.clone())),
                _payment: payment,
            }),
        })
    })
}
fn assert_retired(records: &Mutex<Vec<Observation>>) {
    for (account, job, owner, task) in records.lock().unwrap().iter() {
        assert_eq!(account.reserved(), 0);
        assert!(!account.belongs_to(job));
        assert!(owner.upgrade().is_none());
        assert!(task.upgrade().is_none());
    }
}

fn read_callback() -> ReadCallback {
    Arc::new(|_, _, _, _| Err(AdapterFailure::new("unexpectedLocalRead", "identity")))
}
fn ordinary(records: Arc<Mutex<Vec<Observation>>>) -> QueryCallback {
    query(
        records,
        false,
        Arc::new(Mutex::new(Raw::default())),
        Arc::new(AtomicUsize::new(0)),
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
        None,
    )
}
fn scalar(batch: &RecordBatch, column: usize) -> i64 {
    batch
        .column(column)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap()
        .value(0)
}
#[test]
fn ordinary_identity_uses_typed_manifest_fallback_only_when_physical_id_absent_with_null_empty_unicode_and_default_batch()
 {
    for mode in [
        Mode::PhysicalWins,
        Mode::Constants,
        Mode::NullAndUnicode,
        Mode::RequiredConstants,
    ] {
        let fixture = fixture(mode);
        let records = Arc::new(Mutex::new(Vec::new()));
        let (hosted, capture, admission) = start_ready(read_callback(), ordinary(records.clone()));
        let session = open_ready(&hosted, &fixture);
        let sql = "SELECT id, region, flag, code, serial, measure FROM data ORDER BY id, code";
        // A repeated scan uses independent actual per-task constant maps/state.
        for _ in 0..2 {
            let result = hosted.claim_function_query(ready_read::QUERY, &session, sql);
            let (header, schema, batches) = decode_frame(&result.frame);
            assert_eq!(header["coverage"]["retainedRows"], 500);
            assert_eq!(header["coverage"]["totalRows"], 514);
            assert_eq!(rows(&batches), 500);
            assert_eq!(result.plan_phases().len(), 4);
            assert_eq!(
                schema
                    .fields()
                    .iter()
                    .map(|f| (f.name().as_str(), f.data_type()))
                    .collect::<Vec<_>>(),
                [
                    ("id", &DataType::Int64),
                    ("region", &DataType::Utf8),
                    ("flag", &DataType::Boolean),
                    ("code", &DataType::Int32),
                    ("serial", &DataType::Int64),
                    ("measure", &DataType::Float64)
                ]
            );
            let mut ordinal = 0;
            for batch in &batches {
                let id = batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap();
                let region = batch
                    .column(1)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                let flag = batch
                    .column(2)
                    .as_any()
                    .downcast_ref::<BooleanArray>()
                    .unwrap();
                let code = batch
                    .column(3)
                    .as_any()
                    .downcast_ref::<Int32Array>()
                    .unwrap();
                let serial = batch
                    .column(4)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap();
                let measure = batch
                    .column(5)
                    .as_any()
                    .downcast_ref::<Float64Array>()
                    .unwrap();
                for row in 0..batch.num_rows() {
                    let r = ordinal / 2;
                    let part = ordinal % 2;
                    let expected = expected_region(mode, part, r);
                    assert_eq!(id.value(row), r as i64);
                    assert_eq!(region.is_null(row), expected.is_none());
                    if let Some(value) = expected {
                        assert_eq!(region.value(row), value)
                    }
                    assert_eq!(flag.value(row), part == 0);
                    assert_eq!(code.value(row), if part == 0 { i32::MIN } else { i32::MAX });
                    assert_eq!(
                        serial.value(row),
                        if part == 0 {
                            9_000_000_007
                        } else {
                            -9_000_000_007
                        }
                    );
                    assert_eq!(
                        measure.value(row).to_bits(),
                        if part == 0 {
                            1.5f64.to_bits()
                        } else {
                            (-0.0f64).to_bits()
                        }
                    );
                    for c in 2..6 {
                        assert!(!batch.column(c).is_null(row));
                    }
                    ordinal += 1;
                }
            }
        }
        let result=hosted.claim_function_query(ready_read::QUERY,&session,"SELECT COUNT(*) AS n, SUM(id) AS ids, COUNT(region) AS regions, SUM(code) AS codes, SUM(serial) AS serials FROM data");
        let (_, _, batches) = decode_frame(&result.frame);
        let regions = (0..2)
            .flat_map(|p| (0..257).map(move |r| expected_region(mode, p, r)))
            .flatten()
            .count() as i64;
        for (column, expected) in [514, 65792, regions, -257, 0].into_iter().enumerate() {
            assert_eq!(scalar(&batches[0], column), expected)
        }
        // True zero-column COUNT carrier, not metadata record_count substitution.
        let result = hosted.claim_function_query(
            ready_read::QUERY,
            &session,
            "SELECT COUNT(*) AS n FROM data",
        );
        let (_, _, batches) = decode_frame(&result.frame);
        assert_eq!(scalar(&batches[0], 0), 514);
        let result = hosted.claim_function_query(
            ready_read::QUERY,
            &session,
            "SELECT region FROM data WHERE flag AND id >= 250 ORDER BY id LIMIT 3",
        );
        let (_, _, batches) = decode_frame(&result.frame);
        assert_eq!(rows(&batches), 3);
        let mut ordinal = 250;
        for batch in &batches {
            let a = batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            for row in 0..batch.num_rows() {
                let v = expected_region(mode, 0, ordinal);
                assert_eq!(a.is_null(row), v.is_none());
                if let Some(v) = v {
                    assert_eq!(a.value(row), v)
                }
                ordinal += 1;
            }
        }
        assert_retired(&records);
        release(&hosted, &capture, &admission, &fixture, &session);
    }
}
#[test]
fn actual_identity_constant_values_and_offsets_last_alias_keep_original_w_after_final_required_inside_job()
 {
    let fixture = fixture(Mode::Constants);
    let records = Arc::new(Mutex::new(Vec::new()));
    let drops = Arc::new(AtomicUsize::new(0));
    let seen = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (hosted, capture, admission) = start_ready(
        read_callback(),
        query(
            records.clone(),
            true,
            Arc::new(Mutex::new(Raw::default())),
            drops.clone(),
            seen.clone(),
            None,
        ),
    );
    let session = open_ready(&hosted, &fixture);
    let result = hosted.claim_function_query(
        ready_read::QUERY,
        &session,
        "SELECT COUNT(region) AS n FROM data",
    );
    let (_, _, batches) = decode_frame(&result.frame);
    assert_eq!(scalar(&batches[0], 0), 514);
    assert!(seen.load(Ordering::Acquire));
    assert_eq!(drops.load(Ordering::Acquire), 1);
    assert_retired(&records);
    release(&hosted, &capture, &admission, &fixture, &session);
}
#[test]
fn required_null_and_foreign_physical_id_refuse_without_filling_present_null_then_same_host_recovers()
 {
    let records = Arc::new(Mutex::new(Vec::new()));
    let (hosted, capture, admission) = start_ready(read_callback(), ordinary(records.clone()));
    for mode in [Mode::RequiredNull, Mode::WrongPhysicalId] {
        let invalid = fixture(mode);
        let session = open_ready(&hosted, &invalid);
        let job = hosted.submit_function_query(ready_read::QUERY, &session, "SELECT * FROM data");
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        let reference = terminal.result.expect("actual failed Run evidence");
        assert_eq!(reference.encoded_bytes, 0);
        let (_, segment) = run_evidence_segment(&hosted, &job);
        assert!(
            segment_records(&segment)
                .iter()
                .any(|r| r["record"] == "planPhase")
        );
        hosted
            .workbench
            .accept_decoded_result(&job, reference)
            .unwrap();
        assert_retired(&records);
        release(&hosted, &capture, &admission, &invalid, &session);
        let valid = fixture(Mode::RequiredConstants);
        let session = open_ready(&hosted, &valid);
        let result = hosted.claim_function_query(
            ready_read::QUERY,
            &session,
            "SELECT COUNT(region) AS n FROM data",
        );
        let (_, _, batches) = decode_frame(&result.frame);
        assert_eq!(scalar(&batches[0], 0), 514);
        assert_retired(&records);
        release(&hosted, &capture, &admission, &valid, &session);
    }
}
#[test]
fn identity_final_required_detects_actual_selected_source_mutation_and_same_host_recovers() {
    let invalid = fixture(Mode::Constants);
    let once = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let records = Arc::new(Mutex::new(Vec::new()));
    let (hosted, capture, admission) = start_ready(
        read_callback(),
        query(
            records.clone(),
            false,
            Arc::new(Mutex::new(Raw::default())),
            Arc::new(AtomicUsize::new(0)),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
            Some((
                once.clone(),
                Arc::new(invalid.root.join("metadata/selected.json")),
            )),
        ),
    );
    let session = open_ready(&hosted, &invalid);
    let job = hosted.submit_function_query(
        ready_read::QUERY,
        &session,
        "SELECT COUNT(region) AS n FROM data",
    );
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
    assert!(!once.load(Ordering::Acquire));
    let reference = terminal
        .result
        .expect("final fence actual failed Run evidence");
    assert_eq!(reference.encoded_bytes, 0);
    let (_, segment) = run_evidence_segment(&hosted, &job);
    assert!(
        segment_records(&segment)
            .iter()
            .any(|r| r["record"] == "planPhase")
    );
    hosted
        .workbench
        .accept_decoded_result(&job, reference)
        .unwrap();
    assert_retired(&records);
    release(&hosted, &capture, &admission, &invalid, &session);
    let valid = fixture(Mode::Constants);
    let session = open_ready(&hosted, &valid);
    let result = hosted.claim_function_query(
        ready_read::QUERY,
        &session,
        "SELECT COUNT(*) AS n FROM data",
    );
    let (_, _, batches) = decode_frame(&result.frame);
    assert_eq!(scalar(&batches[0], 0), 514);
    assert_retired(&records);
    release(&hosted, &capture, &admission, &valid, &session);
}

fn release(
    hosted: &HostedPlugin,
    capture: &CaptureProbe,
    admission: &SessionAdmission,
    fixture: &CompleteSource,
    session: &str,
) {
    let lease = capture.take_lease().unwrap();
    let (sent, received) = std::sync::mpsc::sync_channel(1);
    capture.after_next_release(move || sent.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(lease);
    assert_eq!(fixture.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(capture.policy().unwrap())
            .unwrap(),
        full(capture)
    );
}
