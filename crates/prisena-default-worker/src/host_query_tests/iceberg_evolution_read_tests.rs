//! Actual old physical IDs -> current schema -> official transformer and Fn4.
//! The mechanism subdivisions below are fixtures, never a production C/P/W bill.
use super::*;
use datafusion::arrow::array::{Array, ArrayRef, Int32Array};
use datafusion::arrow::buffer::Buffer;
use datafusion::parquet::file::reader::{FileReader, SerializedFileReader};
use prisena_plugin_iceberg::capture_probe::{
    FlatEvolutionFixture as Mode, write_flat_evolution_row_fixture,
};
use prisena_plugin_iceberg::row_runtime::inline_read::ProjectedBatchProbe;
use prisena_plugin_iceberg::row_runtime::query_execution::{CheckedQuery, prepay_probe_guard};
use prisena_plugin_sdk::adapter::{GuardFuture, QueryTable, QueryTableGuard, RetainedValueOwner};
use prisena_plugin_sdk::query_funding::PlanningLease;
const WORKING: usize = 64 * 1024 * 1024;
fn id(row: usize) -> Option<i64> {
    match row % 5 {
        0 => Some(i64::from(i32::MIN)),
        1 => Some(i64::from(i32::MAX)),
        2 => None,
        3 => Some(-1),
        _ => Some(0),
    }
}
fn region(row: usize) -> Option<String> {
    match row % 4 {
        0 => None,
        1 => Some(String::new()),
        2 => Some(format!("east-{row:03}")),
        _ => Some(format!("west-{row:03}")),
    }
}
fn fixture(mode: Mode) -> CompleteSource {
    let wide = matches!(mode, Mode::AddNullable | Mode::ReversePromotion);
    let schema = Arc::new(Schema::new(vec![
        Field::new(
            "id",
            if wide {
                DataType::Int64
            } else {
                DataType::Int32
            },
            true,
        )
        .with_metadata(
            [(
                PARQUET_FIELD_ID_META_KEY.into(),
                if mode == Mode::WrongPhysicalId {
                    "99".into()
                } else {
                    "1".into()
                },
            )]
            .into(),
        ),
        Field::new("region", DataType::Utf8, true)
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.into(), "2".into())].into()),
    ]));
    let values: ArrayRef = if wide {
        Arc::new(Int64Array::from_iter((0..257).map(id)))
    } else {
        Arc::new(Int32Array::from_iter(
            (0..257).map(|r| id(r).map(|v| i32::try_from(v).unwrap())),
        ))
    };
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            values,
            Arc::new(StringArray::from_iter((0..257).map(region))),
        ],
    )
    .unwrap();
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
        "prisena-flat-evolution-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).unwrap();
    write_flat_evolution_row_fixture(&root, &bytes, 257, mode).unwrap();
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
                .columns()
                .iter()
                .map(|c| c.self_type().get_basic_info().id())
                .collect::<Vec<_>>(),
            [if mode == Mode::WrongPhysicalId { 99 } else { 1 }, 2]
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
    buffer: Option<Buffer>,
}
struct Cleanup(Arc<Mutex<Raw>>);
impl Cleanup {
    fn clear(&self) {
        let mut a = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        a.closed = true;
        a.buffer = None;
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
            .expect("one actual evolution fixture final validation")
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
fn query(
    observations: Arc<Mutex<Vec<Observation>>>,
    observing: bool,
    raw: Arc<Mutex<Raw>>,
    drops: Arc<AtomicUsize>,
    final_seen: Arc<std::sync::atomic::AtomicBool>,
) -> QueryCallback {
    Arc::new(move |sessions, session, request| {
        let held = sessions
            .owned(session, Some(&request.window_id), "evolution-test")
            .unwrap();
        assert_eq!(held.table_metadata().current_schema_id(), 1);
        assert_eq!(
            held.occurrences()[0]
                .manifest()
                .metadata()
                .schema
                .schema_id(),
            0
        );
        assert_eq!(
            held.table_metadata()
                .current_schema()
                .as_struct()
                .fields()
                .len(),
            7
        );
        assert_eq!(
            held.occurrences()[0]
                .manifest()
                .metadata()
                .schema
                .as_struct()
                .fields()
                .len(),
            2
        );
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
                if !a.closed && a.buffer.is_none() {
                    let index = batch.schema_ref().index_of("added_s").unwrap();
                    let array = batch
                        .column(index)
                        .as_any()
                        .downcast_ref::<StringArray>()
                        .unwrap();
                    assert_eq!(array.null_count(), array.len());
                    a.buffer = Some(array.nulls().unwrap().buffer().clone());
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
        let validation = prepay_probe_guard(&p, async move {
            let cleanup = observing.then(|| Cleanup(aliases.clone()));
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
                let last = a.buffer.take().unwrap();
                drop(a);
                let before = account.reserved();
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
#[test]
fn ordinary_missing_nullable_and_lossless_int_promotion_use_actual_old_file_ids_current_schema_and_complete_rows()
 {
    for mode in [Mode::AddNullable, Mode::PromoteAndAddNullable] {
        let fixture = fixture(mode);
        let records = Arc::new(Mutex::new(Vec::new()));
        let raw = Arc::new(Mutex::new(Raw::default()));
        let drops = Arc::new(AtomicUsize::new(0));
        let final_seen = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let query = query(records.clone(), false, raw, drops, final_seen);
        let read: ReadCallback =
            Arc::new(|_, _, _, _| Err(AdapterFailure::new("unexpectedLocalRead", "evolution")));
        let (hosted, capture, admission) = start_ready(read, query);
        let session = open_ready(&hosted, &fixture);
        let sql = "SELECT id, region, added_b, added_i, added_l, added_d, added_s FROM data ORDER BY region NULLS FIRST, id NULLS FIRST";
        let result = hosted.claim_function_query(ready_read::QUERY, &session, sql);
        let (header, schema, batches) = decode_frame(&result.frame);
        assert_eq!(
            schema
                .fields()
                .iter()
                .map(|f| (f.name().as_str(), f.data_type()))
                .collect::<Vec<_>>(),
            vec![
                ("id", &DataType::Int64),
                ("region", &DataType::Utf8),
                ("added_b", &DataType::Boolean),
                ("added_i", &DataType::Int32),
                ("added_l", &DataType::Int64),
                ("added_d", &DataType::Float64),
                ("added_s", &DataType::Utf8)
            ]
        );
        assert_eq!(header["coverage"]["retainedRows"], 500);
        assert_eq!(header["coverage"]["totalRows"], 514);
        assert_eq!(rows(&batches), 500);
        assert_eq!(result.plan_phases().len(), 4);
        let mut oracle = (0..2)
            .flat_map(|_| (0..257).map(|r| (region(r), id(r))))
            .collect::<Vec<_>>();
        oracle.sort();
        let mut ordinal = 0;
        for batch in &batches {
            let ids = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            let regions = batch
                .column(1)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            for row in 0..batch.num_rows() {
                assert_eq!(ids.is_null(row), oracle[ordinal].1.is_none());
                if let Some(id) = oracle[ordinal].1 {
                    assert_eq!(ids.value(row), id);
                }
                assert_eq!(regions.is_null(row), oracle[ordinal].0.is_none());
                if let Some(region) = &oracle[ordinal].0 {
                    assert_eq!(regions.value(row), region.as_str());
                }
                for column in 2..7 {
                    assert!(batch.column(column).is_null(row));
                }
                ordinal += 1;
            }
        }
        let result=hosted.claim_function_query(ready_read::QUERY,&session,"SELECT COUNT(*) AS n, SUM(id) AS total, COUNT(id) AS nonnull, COUNT(added_s) AS added FROM data");
        let (_, _, batches) = decode_frame(&result.frame);
        for (i, value) in [514, -206, 412, 0].iter().enumerate() {
            assert_eq!(
                batches[0]
                    .column(i)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .value(0),
                *value
            );
        }
        let result = hosted.claim_function_query(
            ready_read::QUERY,
            &session,
            "SELECT COUNT(*) AS n FROM data WHERE id > 0",
        );
        let (_, _, batches) = decode_frame(&result.frame);
        assert_eq!(
            batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            104
        );
        assert_retired(&records);
        let lease = capture.take_lease().unwrap();
        let (sent, received) = std::sync::mpsc::sync_channel(1);
        capture.after_next_release(move || sent.send(()).unwrap());
        hosted
            .workbench
            .release_session_reference(&session, SessionReferenceKind::File)
            .unwrap();
        received.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(lease);
        assert_eq!(fixture.descriptors(), 0);
        assert_eq!(
            admission
                .retained_headroom(capture.policy().unwrap())
                .unwrap(),
            full(&capture)
        );
    }
}
#[test]
fn actual_added_null_validity_last_alias_outlives_native_source_final_fence_inside_original_job() {
    let fixture = fixture(Mode::PromoteAndAddNullable);
    let records = Arc::new(Mutex::new(Vec::new()));
    let raw = Arc::new(Mutex::new(Raw::default()));
    let drops = Arc::new(AtomicUsize::new(0));
    let final_seen = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let read: ReadCallback =
        Arc::new(|_, _, _, _| Err(AdapterFailure::new("unexpectedLocalRead", "evolution")));
    let (hosted, capture, admission) = start_ready(
        read,
        query(
            records.clone(),
            true,
            raw,
            drops.clone(),
            final_seen.clone(),
        ),
    );
    let session = open_ready(&hosted, &fixture);
    let result = hosted.claim_function_query(
        ready_read::QUERY,
        &session,
        "SELECT COUNT(added_s) AS n FROM data",
    );
    let (_, _, batches) = decode_frame(&result.frame);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        0
    );
    assert!(final_seen.load(Ordering::Acquire));
    assert_eq!(drops.load(Ordering::Acquire), 1);
    assert_retired(&records);
    let lease = capture.take_lease().unwrap();
    let (sent, received) = std::sync::mpsc::sync_channel(1);
    capture.after_next_release(move || sent.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(lease);
    assert_eq!(fixture.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(capture.policy().unwrap())
            .unwrap(),
        full(&capture)
    );
}

#[test]
fn actual_missing_required_reverse_cast_and_foreign_field_id_fail_with_run_evidence_then_same_host_recovers()
 {
    let records = Arc::new(Mutex::new(Vec::new()));
    let read: ReadCallback =
        Arc::new(|_, _, _, _| Err(AdapterFailure::new("unexpectedLocalRead", "evolution")));
    let (hosted, capture, admission) = start_ready(
        read,
        query(
            records.clone(),
            false,
            Arc::new(Mutex::new(Raw::default())),
            Arc::new(AtomicUsize::new(0)),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        ),
    );
    for mode in [
        Mode::MissingRequired,
        Mode::ReversePromotion,
        Mode::WrongPhysicalId,
    ] {
        let invalid = fixture(mode);
        let session = open_ready(&hosted, &invalid);
        let job = hosted.submit_function_query(ready_read::QUERY, &session, "SELECT * FROM data");
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        let reference = terminal
            .result
            .expect("source execution failure retains actual failed Run evidence");
        assert_eq!(reference.encoded_bytes, 0);
        let (envelope, segment) = run_evidence_segment(&hosted, &job);
        assert!(envelope.result_coverage.is_none());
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
        let valid = fixture(Mode::PromoteAndAddNullable);
        let session = open_ready(&hosted, &valid);
        let result = hosted.claim_function_query(
            ready_read::QUERY,
            &session,
            "SELECT COUNT(*) AS n FROM data",
        );
        let (_, _, batches) = decode_frame(&result.frame);
        assert_eq!(
            batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            514
        );
        assert_retired(&records);
        release(&hosted, &capture, &admission, &valid, &session);
    }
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
