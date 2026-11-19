//! Real evolution/delete combinations through original planner/reader/Fn4.
//! The mechanism subdivisions below are fixtures, never a production C/P/W bill.
use super::*;
use datafusion::arrow::array::{Array, ArrayRef, Int32Array};
use datafusion::arrow::buffer::Buffer;
use datafusion::parquet::file::reader::{FileReader, SerializedFileReader};
use prisena_plugin_iceberg::capture_probe::{
    EvolutionDeleteFamily as Family, EvolutionDeleteOptions, write_evolution_delete_fixture,
};
use prisena_plugin_iceberg::row_runtime::inline_read::ProjectedBatchProbe;
use prisena_plugin_iceberg::row_runtime::query_execution::{CheckedQuery, prepay_probe_guard};
use prisena_plugin_sdk::adapter::{GuardFuture, QueryTable, QueryTableGuard, RetainedValueOwner};
use prisena_plugin_sdk::query_funding::PlanningLease;
use std::collections::HashSet;
use std::io::Write;
const WORKING: usize = 64 * 1024 * 1024;
#[derive(Clone, Copy, Debug)]
struct Case {
    family: Family,
    identity: bool,
    null_partition_a: bool,
    empty_partition_a: bool,
    required_region: bool,
    physical_region: bool,
    region_key: bool,
    out_of_range_key: Option<i64>,
    sequence_a: i64,
    sequence_b: i64,
}
fn id(row: usize) -> Option<i64> {
    (!row.is_multiple_of(7)).then_some(row as i64)
}
fn region(file: usize, row: usize) -> Option<String> {
    match row % 4 {
        0 => None,
        1 => Some(String::new()),
        2 => Some(format!("physical-{file}-{row:03}")),
        _ => Some(format!("物理-{row:03}")),
    }
}
fn output_region(case: Case, file: usize, row: usize) -> Option<String> {
    if case.physical_region {
        region(file, row)
    } else if case.identity && !(file == 0 && case.null_partition_a) {
        Some(if file == 0 {
            if case.empty_partition_a {
                String::new()
            } else {
                "manifest-A".into()
            }
        } else {
            "分区-B".into()
        })
    } else {
        None
    }
}
fn equality_keys(file: usize, case: Case) -> Vec<(Option<i64>, Option<String>)> {
    if case.region_key {
        let mut rows = if file == 0 {
            vec![
                (None, None),
                (None, Some(String::new())),
                (None, Some("物理-003".into())),
                (None, None),
            ]
        } else {
            vec![(None, Some("physical-1-002".into())), (None, None)]
        };
        if case.required_region {
            rows.retain(|r| r.1.is_some());
        }
        return rows;
    }
    if let Some(value) = case.out_of_range_key
        && file == 0
    {
        return vec![(Some(value), None)];
    }
    if file == 0 {
        vec![
            (Some(0), None),
            (Some(255), None),
            (Some(256), None),
            (Some(3), Some("not-a-null-key".into())),
            (Some(4), Some(String::new())),
            (None, None),
            (Some(255), None),
        ]
    } else {
        vec![
            (Some(1), None),
            (Some(7), None),
            (Some(254), None),
            (None, Some("another-nonnull-key".into())),
        ]
    }
}
fn position_rows(file: usize) -> Vec<(&'static str, i64)> {
    if file == 0 {
        vec![
            ("data/part-0.parquet", 0),
            ("data/part-0.parquet", 255),
            ("data/part-0.parquet", 256),
            ("data/part-0.parquet", 256),
            ("data/part-1.parquet", 1),
            ("data/part-0.parquet", i64::MAX),
        ]
    } else {
        vec![
            ("data/part-0.parquet", 1),
            ("data/part-0.parquet", 254),
            ("data/part-1.parquet", 0),
            ("data/part-1.parquet", 1),
            ("data/part-1.parquet", 256),
            ("data/part-1.parquet", 256),
        ]
    }
}
/// Independent tuple/set membership against actual per-file sequence/partition,
/// including duplicate keys/positions, NULL/empty and original physical ordinal.
fn oracle(case: Case) -> Vec<(usize, usize, Option<i64>, Option<String>)> {
    let mut out = Vec::new();
    for (file, sequence) in [case.sequence_a, case.sequence_b].into_iter().enumerate() {
        let mut deleted_keys = HashSet::new();
        let mut positions = HashSet::new();
        for (delete, seq) in [5i64, 7].into_iter().enumerate() {
            if case.identity && delete != file {
                continue;
            }
            if case.family != Family::Position && seq > sequence {
                deleted_keys.extend(equality_keys(delete, case));
            }
            if case.family != Family::Equality && seq >= sequence {
                let path = if file == 0 {
                    "data/part-0.parquet"
                } else {
                    "data/part-1.parquet"
                };
                positions.extend(
                    position_rows(delete)
                        .into_iter()
                        .filter_map(|(p, row)| (p == path).then_some(row)),
                );
            }
        }
        for row in 0..257usize {
            let key = if case.region_key {
                (None, output_region(case, file, row))
            } else {
                (id(row), None)
            };
            if !positions.contains(&(row as i64)) && !deleted_keys.contains(&key) {
                out.push((file, row, id(row), output_region(case, file, row)));
            }
        }
    }
    out
}
fn field(name: &str, ty: DataType, id: i32) -> Field {
    Field::new(name, ty, true)
        .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), id.to_string())].into())
}
fn body(schema: Arc<Schema>, columns: Vec<ArrayRef>, group: usize) -> Vec<u8> {
    let batch = RecordBatch::try_new(schema.clone(), columns).unwrap();
    let props = WriterProperties::builder()
        .set_compression(Compression::UNCOMPRESSED)
        .set_dictionary_enabled(false)
        .set_encoding(Encoding::PLAIN)
        .set_statistics_enabled(EnabledStatistics::None)
        .set_max_row_group_row_count(Some(group))
        .build();
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new_with_options(
        &mut bytes,
        schema,
        ArrowWriterOptions::new()
            .with_skip_arrow_metadata(true)
            .with_properties(props),
    )
    .unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    bytes
}
fn fixture(case: Case) -> CompleteSource {
    let data = (0..2)
        .map(|file| {
            let mut fields = vec![field("stored_id", DataType::Int32, 1)];
            let mut columns: Vec<ArrayRef> = vec![Arc::new(Int32Array::from_iter(
                (0..257).map(|row| id(row).map(|v| i32::try_from(v).unwrap())),
            ))];
            if case.physical_region {
                fields.push(field("stored_region", DataType::Utf8, 2));
                columns.push(Arc::new(StringArray::from_iter(
                    (0..257).map(|r| region(file, r)),
                )))
            }
            body(Arc::new(Schema::new(fields)), columns, 256)
        })
        .collect::<Vec<_>>();
    let equalities = (0..2)
        .map(|file| {
            let keys = equality_keys(file, case);
            if case.region_key {
                return body(
                    Arc::new(Schema::new(vec![
                        Field::new("old_region", DataType::Utf8, !case.required_region)
                            .with_metadata(
                                [(PARQUET_FIELD_ID_META_KEY.to_owned(), "2".into())].into(),
                            ),
                    ])),
                    vec![Arc::new(StringArray::from_iter(
                        keys.iter().map(|k| k.1.as_deref()),
                    ))],
                    2,
                );
            }
            let wide = case.out_of_range_key.is_some();
            let fields = vec![
                field("old_extra", DataType::Utf8, 3),
                field(
                    "old_id",
                    if wide {
                        DataType::Int64
                    } else {
                        DataType::Int32
                    },
                    1,
                ),
            ];
            let ids: ArrayRef = if wide {
                Arc::new(Int64Array::from_iter(keys.iter().map(|k| k.0)))
            } else {
                Arc::new(Int32Array::from_iter(
                    keys.iter().map(|k| k.0.map(|v| i32::try_from(v).unwrap())),
                ))
            };
            body(
                Arc::new(Schema::new(fields)),
                vec![
                    Arc::new(StringArray::from_iter(keys.iter().map(|k| k.1.as_deref()))),
                    ids,
                ],
                2,
            )
        })
        .collect::<Vec<_>>();
    let positions = (0..2)
        .map(|file| {
            let rows = position_rows(file);
            body(
                Arc::new(Schema::new(vec![
                    field("file_path", DataType::Utf8, 2147483546),
                    field("pos", DataType::Int64, 2147483545),
                ])),
                vec![
                    Arc::new(StringArray::from_iter_values(rows.iter().map(|r| r.0))),
                    Arc::new(Int64Array::from_iter_values(rows.iter().map(|r| r.1))),
                ],
                3,
            )
        })
        .collect::<Vec<_>>();
    let root = std::env::temp_dir().join(format!(
        "prisena-combination-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).unwrap();
    write_evolution_delete_fixture(
        &root,
        [(&data[0], 257), (&data[1], 257)],
        [
            (&equalities[0], equality_keys(0, case).len() as u64),
            (&equalities[1], equality_keys(1, case).len() as u64),
        ],
        [
            (&positions[0], position_rows(0).len() as u64),
            (&positions[1], position_rows(1).len() as u64),
        ],
        if case.region_key { &[2] } else { &[1, 3] },
        EvolutionDeleteOptions {
            family: case.family,
            identity: case.identity,
            null_partition_a: case.null_partition_a,
            empty_partition_a: case.empty_partition_a,
            required_region: case.required_region,
            existing_sequence: case.sequence_a,
            new_data_sequence: case.sequence_b,
        },
    )
    .unwrap();
    for file in 0..2 {
        let reader = SerializedFileReader::new(
            std::fs::File::open(root.join(format!("data/part-{file}.parquet"))).unwrap(),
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
    }
    let root = root.canonicalize().unwrap();
    let mut members = Vec::new();
    for dir in ["metadata", "data", "delete"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let m = entry.unwrap().metadata().unwrap();
            if m.is_file() {
                members.push((m.dev(), m.ino()));
            }
        }
    }
    CompleteSource { root, members }
}
#[derive(Default)]
struct Raw {
    closed: bool,
    values: Option<Buffer>,
    nulls: Option<Buffer>,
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
        a.nulls = None;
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
            .expect("one actual combination fixture final validation")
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
            .owned(session, Some(&request.window_id), "combination-test")
            .unwrap();
        assert_eq!(held.table_metadata().current_schema_id(), 1);
        assert_eq!(
            held.table_metadata()
                .current_schema()
                .as_struct()
                .fields()
                .len(),
            3
        );
        let header = held.occurrences()[0].manifest().metadata();
        assert_eq!(header.schema.schema_id(), 0);
        assert_eq!(
            header.schema.as_struct().fields()[0].name,
            "id_before_rename"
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
                    let index = batch.schema_ref().index_of("extra").unwrap();
                    let extra = batch
                        .column(index)
                        .as_any()
                        .downcast_ref::<StringArray>()
                        .unwrap();
                    assert_eq!(extra.null_count(), extra.len());
                    let values = batch
                        .column(batch.schema_ref().index_of("id").unwrap())
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap();
                    a.values = Some(values.values().inner().clone());
                    a.nulls = Some(extra.nulls().unwrap().buffer().clone());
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
                let last = a.nulls.take().unwrap();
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

fn read_callback() -> ReadCallback {
    Arc::new(|_, _, _, _| Err(AdapterFailure::new("unexpectedLocalRead", "combination")))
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
fn case(family: Family, identity: bool) -> Case {
    Case {
        family,
        identity,
        null_partition_a: false,
        empty_partition_a: false,
        required_region: false,
        physical_region: !identity,
        region_key: false,
        out_of_range_key: None,
        sequence_a: 4,
        sequence_b: 7,
    }
}
fn assert_rows(hosted: &HostedPlugin, session: &str, case: Case) {
    let mut expected = oracle(case);
    expected.sort_by(|a, b| a.2.cmp(&b.2).then(a.3.cmp(&b.3)));
    let result = hosted.claim_function_query(
        ready_read::QUERY,
        session,
        "SELECT id, region, extra FROM data ORDER BY id NULLS FIRST, region NULLS FIRST",
    );
    let (header, schema, batches) = decode_frame(&result.frame);
    assert_eq!(
        schema
            .fields()
            .iter()
            .map(|f| (f.name().as_str(), f.data_type()))
            .collect::<Vec<_>>(),
        [
            ("id", &DataType::Int64),
            ("region", &DataType::Utf8),
            ("extra", &DataType::Utf8)
        ]
    );
    assert_eq!(schema.field(1).is_nullable(), !case.required_region);
    assert_eq!(header["coverage"]["retainedRows"], expected.len().min(500));
    assert_eq!(header["coverage"]["totalRows"], expected.len());
    assert_eq!(rows(&batches), expected.len().min(500));
    assert_eq!(result.plan_phases().len(), 4);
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
            let (_, _, id, region) = &expected[ordinal];
            assert_eq!(ids.is_null(row), id.is_none());
            if let Some(id) = id {
                assert_eq!(ids.value(row), *id)
            }
            assert_eq!(regions.is_null(row), region.is_none());
            if let Some(region) = region {
                assert_eq!(regions.value(row), region)
            }
            assert!(batch.column(2).is_null(row));
            ordinal += 1;
        }
    }
    let result=hosted.claim_function_query(ready_read::QUERY,session,"SELECT COUNT(*) AS n, SUM(id) AS total, COUNT(id) AS ids, COUNT(region) AS regions, COUNT(extra) AS extra FROM data");
    let (_, _, batches) = decode_frame(&result.frame);
    let values = [
        expected.len() as i64,
        expected.iter().filter_map(|r| r.2).sum(),
        expected.iter().filter(|r| r.2.is_some()).count() as i64,
        expected.iter().filter(|r| r.3.is_some()).count() as i64,
        0,
    ];
    for (i, value) in values.into_iter().enumerate() {
        assert_eq!(scalar(&batches[0], i), value, "{case:?}, column{i}")
    }
    // This genuinely executes the zero-column carrier with both actual delete
    // families still selected/paid; record_count is never output row authority.
    let result =
        hosted.claim_function_query(ready_read::QUERY, session, "SELECT COUNT(*) AS n FROM data");
    let (_, _, batches) = decode_frame(&result.frame);
    assert_eq!(scalar(&batches[0], 0), expected.len() as i64);
    let result = hosted.claim_function_query(
        ready_read::QUERY,
        session,
        "SELECT COUNT(*) AS n FROM data WHERE id >= 250",
    );
    let (_, _, batches) = decode_frame(&result.frame);
    assert_eq!(
        scalar(&batches[0], 0),
        expected
            .iter()
            .filter(|r| r.2.is_some_and(|v| v >= 250))
            .count() as i64
    );
}
#[test]
fn ordinary_evolution_position_eq_mixed_and_real_identity_scope_follow_original_ordinals_null_keys_sets_and_sequence()
 {
    let mut cases = vec![
        case(Family::Position, false),
        case(Family::Equality, false),
        case(Family::Mixed, false),
        case(Family::Position, true),
        case(Family::Equality, true),
        case(Family::Mixed, true),
    ];
    cases[2].sequence_a = 5;
    cases[4].sequence_b = 6;
    cases[5].sequence_a = 5;
    cases[5].sequence_b = 6;
    let mut physical = case(Family::Mixed, true);
    physical.physical_region = true;
    physical.region_key = true;
    physical.sequence_b = 6;
    cases.push(physical);
    let mut null_partition = case(Family::Mixed, true);
    null_partition.region_key = true;
    null_partition.null_partition_a = true;
    cases.push(null_partition);
    for case in cases {
        let fixture = fixture(case);
        let records = Arc::new(Mutex::new(Vec::new()));
        let (hosted, capture, admission) = start_ready(read_callback(), ordinary(records.clone()));
        let session = open_ready_with_probe(&hosted, &fixture, Some(&capture));
        assert_rows(&hosted, &session, case);
        // Repeat the actual same provider/Session scan: no per-task set or
        // partition/sequence program may leak from the preceding invocation.
        let result = hosted.claim_function_query(
            ready_read::QUERY,
            &session,
            "SELECT COUNT(*) AS n FROM data",
        );
        let (_, _, batches) = decode_frame(&result.frame);
        assert_eq!(scalar(&batches[0], 0), oracle(case).len() as i64);
        assert_retired(&records);
        release(&hosted, &capture, &admission, &fixture, &session);
    }
}
#[test]
fn actual_mixed_evolution_promoted_values_and_missing_eq_key_null_last_alias_keep_same_w_after_final_required_inside_job()
 {
    for constants in [false, true] {
        let mut case = case(Family::Mixed, true);
        case.sequence_b = 6;
        case.region_key = constants;
        let fixture = fixture(case);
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
        let session = open_ready_with_probe(&hosted, &fixture, Some(&capture));
        let result = hosted.claim_function_query(
            ready_read::QUERY,
            &session,
            "SELECT COUNT(id) AS ids, COUNT(extra) AS extra FROM data",
        );
        let (_, _, batches) = decode_frame(&result.frame);
        assert_eq!(
            scalar(&batches[0], 0),
            oracle(case).iter().filter(|r| r.2.is_some()).count() as i64
        );
        assert_eq!(scalar(&batches[0], 1), 0);
        assert!(seen.load(Ordering::Acquire));
        assert_eq!(drops.load(Ordering::Acquire), 1);
        assert_retired(&records);
        release(&hosted, &capture, &admission, &fixture, &session);
    }
}
#[test]
fn absent_identity_eq_key_uses_actual_typed_nonnull_empty_null_and_required_constants_in_same_host()
{
    let mut nonnull = case(Family::Mixed, true);
    nonnull.region_key = true;
    nonnull.sequence_b = 6;
    let mut empty = nonnull;
    empty.empty_partition_a = true;
    let mut null_equal = nonnull;
    null_equal.null_partition_a = true;
    null_equal.sequence_a = 5;
    let mut required = nonnull;
    required.required_region = true;
    let records = Arc::new(Mutex::new(Vec::new()));
    let (hosted, capture, admission) = start_ready(read_callback(), ordinary(records.clone()));
    for case in [nonnull, empty, null_equal, required] {
        let fixture = fixture(case);
        let session = open_ready_with_probe(&hosted, &fixture, Some(&capture));
        assert_rows(&hosted, &session, case);
        let result = hosted.claim_function_query(
            ready_read::QUERY,
            &session,
            "SELECT COUNT(*) AS n FROM data",
        );
        let (_, _, batches) = decode_frame(&result.frame);
        assert_eq!(scalar(&batches[0], 0), oracle(case).len() as i64);
        assert_retired(&records);
        release(&hosted, &capture, &admission, &fixture, &session);
    }
}

#[test]
fn ordinary_logical_long_eq_keys_bind_in_original_physical_int_domain_above_and_below_limits() {
    for value in [
        i64::MIN,
        i64::from(i32::MIN) - 1,
        i64::from(i32::MAX) + 1,
        i64::MAX,
    ] {
        let mut case = case(Family::Equality, false);
        case.out_of_range_key = Some(value);
        let fixture = fixture(case);
        let records = Arc::new(Mutex::new(Vec::new()));
        let (hosted, capture, admission) = start_ready(read_callback(), ordinary(records.clone()));
        let session = open_ready(&hosted, &fixture);
        // Genuine actual selected schema/field IDs, private checked compiler,
        // same registered Task/Fn4, real footer/old Int32 values and NULLs.
        assert_rows(&hosted, &session, case);
        assert_retired(&records);
        release(&hosted, &capture, &admission, &fixture, &session);
    }
}
