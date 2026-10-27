//! Genuine Runtime/Host descriptor and Job binding; finite mechanism budgets
//! are fixtures, never a claimed production P/W invoice or Rows admission.
use super::*;
use datafusion::arrow::array::{Int64Array, StringArray};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::parquet::arrow::{
    ArrowWriter, PARQUET_FIELD_ID_META_KEY, arrow_writer::ArrowWriterOptions,
};
use datafusion::parquet::basic::{Compression, Encoding};
use datafusion::parquet::file::properties::{EnabledStatistics, WriterProperties};
use futures_util::StreamExt;
use prisena_format_worker_runtime::{AdapterFailure, LocalExecutionResourceProfile};
use prisena_plugin_iceberg::capture_probe::ready_read::{self, QueryCallback, ReadCallback};
use prisena_plugin_iceberg::row_runtime::{
    bootstrap::PaidProvider,
    funded_reader::funded_ready_source,
    ranges::{QuerySource, RangeError},
    schema_escrow::QuerySchemas,
};
use prisena_plugin_sdk::adapter::{LocalExecutionOptions, LocalLiveReadProfile};
use prisena_plugin_sdk::local_table::query_reads::QueryReadLimits;
use prisena_plugin_sdk::query_funding::QueryPlanningOwner;
use std::sync::atomic::AtomicUsize;

fn read_limits() -> QueryReadLimits {
    QueryReadLimits {
        metadata_bytes: 4 * 1024 * 1024,
        data_bytes: 4 * 1024 * 1024,
        total_bytes: 8 * 1024 * 1024,
    }
}
fn profile() -> LocalLiveReadProfile {
    LocalLiveReadProfile {
        resources: LocalExecutionResourceProfile::new(128 * 1024 * 1024, 1).unwrap(),
        execution: LocalExecutionOptions {
            executor_threads: 1,
            target_partitions: 1,
            batch_size: 256,
            enforce_batch_size_in_joins: true,
        },
    }
}
fn fixture(rows: usize) -> CompleteSource {
    fixture_regions(
        rows,
        Arc::new(StringArray::from_iter_values(std::iter::repeat_n(
            "east", rows,
        ))),
    )
}
fn fixture_regions(rows: usize, regions: Arc<StringArray>) -> CompleteSource {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, true)
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), "1".to_owned())].into()),
        Field::new("region", DataType::Utf8, true)
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), "2".to_owned())].into()),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Int64Array::from_iter_values((0..rows).map(|n| n as i64))),
            regions,
        ],
    )
    .unwrap();
    let options = ArrowWriterOptions::new()
        .with_skip_arrow_metadata(true)
        .with_properties(
            WriterProperties::builder()
                .set_compression(Compression::UNCOMPRESSED)
                .set_dictionary_enabled(false)
                .set_encoding(Encoding::PLAIN)
                .set_statistics_enabled(EnabledStatistics::None)
                .build(),
        );
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new_with_options(&mut bytes, schema, options).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    let root = std::env::temp_dir().join(format!(
        "prisena-iceberg-ready-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).unwrap();
    prisena_plugin_iceberg::capture_probe::write_row_fixture(&root, &bytes, rows as u64).unwrap();
    let root = root.canonicalize().unwrap();
    let members = [
        "metadata/selected.json",
        "metadata/list.avro",
        "metadata/manifest.avro",
        "data/part-0.parquet",
        "data/part-1.parquet",
    ]
    .into_iter()
    .map(|p| {
        let m = std::fs::metadata(root.join(p)).unwrap();
        (m.dev(), m.ino())
    })
    .collect();
    CompleteSource { root, members }
}
fn ordinary_body(n: usize) -> CompleteSource {
    let regions = StringArray::from(
        (0..n)
            .map(|i| match i % 4 {
                0 => None,
                1 => Some(""),
                2 => Some("元"),
                _ => Some("east"),
            })
            .collect::<Vec<_>>(),
    );
    fixture_regions(n, Arc::new(regions))
}
/// Ordinary generated-factory success fixture for the exhaustive catalog test.
/// This receives the existing real Host; no probe/fixture profile/Task is injected.
pub(super) fn ordinary_conformance(hosted: &HostedPlugin, function: &str) {
    use datafusion::arrow::array::Array as _;
    let source = ordinary_body(257);
    let request = format!("conformance-{}", function.replace('.', "-"));
    let (job, terminal) = submit(hosted, &source, &request);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let open: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&result.private_result).unwrap();
    open.validate().unwrap();
    assert_eq!(open.overview.source_path, source.root.display().to_string());
    assert_eq!(open.overview.query_columns, ["id", "region"]);
    let session = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    match function {
        "iceberg.physical" => {
            use prisena_model::document::{Block, DocumentPageResultV1, LinkTarget, Value};
            let members = hosted.project(
                "iceberg.metadata.v1",
                &session,
                br#"{"completeSection":"members","offset":0}"#,
            );
            let members: DocumentPageResultV1 = serde_json::from_value(members).unwrap();
            let descriptor = members
                .page
                .blocks
                .into_iter()
                .find_map(|b| match b {
                    Block::Table { rows, .. } => rows
                        .into_iter()
                        .flat_map(|r| r.into_iter())
                        .find_map(|v| match v {
                            Value::Link {
                                target: LinkTarget::DeferredPage { page },
                                ..
                            } if page.load.function_id == "iceberg.physical" => Some(page),
                            _ => None,
                        }),
                    _ => None,
                })
                .unwrap();
            let bytes = hosted
                .live_read("iceberg.physical.v1", &session, descriptor.load.request)
                .unwrap();
            let page: DocumentPageResultV1 = serde_json::from_slice(&bytes).unwrap();
            page.validate().unwrap();
            assert_eq!(page.page.id, descriptor.id);
            let rows = page
                .page
                .blocks
                .iter()
                .find_map(|b| match b {
                    Block::KeyValues {
                        title: Some(t),
                        rows,
                        ..
                    } if t == "Source read counters" => Some(rows),
                    _ => None,
                })
                .unwrap();
            assert!(rows.iter().any(|r| r.label == "Metadata bytes returned" && matches!(&r.value, Value::Text { value, .. } if value.parse::<u64>().unwrap() > 0)));
            assert!(rows.iter().any(|r| r.label == "Data bytes returned"
                && matches!(&r.value, Value::Text { value, .. } if value == "0")));
        }
        "iceberg.preview" => {
            let frame = hosted
                .live_read(
                    "iceberg.preview.v1",
                    &session,
                    json!({"request":{},"offset":0,"limit":100}),
                )
                .unwrap();
            let (header, schema, batches) = decode_frame(&frame);
            assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
            assert_eq!(header["retainedRows"], 100);
            assert!(header["total"].is_null());
            assert_eq!(schema.field(0).name(), "id");
            let mut next = 0_i64;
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
                    assert_eq!(ids.value(row), next);
                    match next % 4 {
                        0 => assert!(regions.is_null(row)),
                        1 => assert_eq!(regions.value(row), ""),
                        2 => assert_eq!(regions.value(row), "元"),
                        _ => assert_eq!(regions.value(row), "east"),
                    };
                    next += 1;
                }
            }
            assert_eq!(next, 100);
        }
        #[cfg(feature = "query")]
        "iceberg.query" => {
            let result = hosted.claim_function_query(
                function,
                &session,
                "SELECT COUNT(*) AS n, SUM(id) AS total_id, COUNT(region) AS nonnull FROM data",
            );
            let (header, _, batches) = decode_frame(&result.frame);
            assert_eq!(header["tables"], json!(["data"]));
            assert_eq!(rows(&batches), 1);
            let values = (0..3)
                .map(|c| {
                    batches[0]
                        .column(c)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap()
                        .value(0)
                })
                .collect::<Vec<_>>();
            assert_eq!(values, [514, 65792, 384]);
            assert_eq!(result.plan_phases().len(), 4);
        }
        other => panic!("unexpected ordinary Iceberg conformance {other}"),
    }
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, SessionReferenceKind::File)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while source.descriptors() != 0 && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert_eq!(
        source.descriptors(),
        0,
        "same real ordinary fixture descriptors retire"
    );
    assert!(hosted.connection.is_live());
}
fn fixture_positions(rows: usize, regions: Arc<StringArray>, empty: bool) -> CompleteSource {
    // All disposable writer/Value work precedes Open and every observation.
    fn physical_body(batch: RecordBatch, row_group_rows: Option<usize>) -> Vec<u8> {
        let options = ArrowWriterOptions::new()
            .with_skip_arrow_metadata(true)
            .with_properties(
                WriterProperties::builder()
                    .set_compression(Compression::UNCOMPRESSED)
                    .set_dictionary_enabled(false)
                    .set_encoding(Encoding::PLAIN)
                    .set_statistics_enabled(EnabledStatistics::None)
                    .set_max_row_group_row_count(row_group_rows)
                    .build(),
            );
        let mut bytes = Vec::new();
        let mut writer =
            ArrowWriter::try_new_with_options(&mut bytes, batch.schema(), options).unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
        bytes
    }
    fn body(paths: Vec<&str>, positions: Vec<i64>) -> Vec<u8> {
        let schema = Arc::new(Schema::new(vec![
            Field::new("file_path", DataType::Utf8, true).with_metadata(
                [(
                    PARQUET_FIELD_ID_META_KEY.to_owned(),
                    "2147483546".to_owned(),
                )]
                .into(),
            ),
            Field::new("pos", DataType::Int64, true).with_metadata(
                [(
                    PARQUET_FIELD_ID_META_KEY.to_owned(),
                    "2147483545".to_owned(),
                )]
                .into(),
            ),
        ]));
        physical_body(
            RecordBatch::try_new(
                schema,
                vec![
                    Arc::new(StringArray::from_iter_values(paths)),
                    Arc::new(Int64Array::from_iter_values(positions)),
                ],
            )
            .unwrap(),
            None,
        )
    }
    let mut fixture = fixture_regions(rows, regions.clone());
    let data_schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, true)
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), "1".to_owned())].into()),
        Field::new("region", DataType::Utf8, true)
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), "2".to_owned())].into()),
    ]));
    let data_bytes = physical_body(
        RecordBatch::try_new(
            data_schema,
            vec![
                Arc::new(Int64Array::from_iter_values((0..rows).map(|id| id as i64))),
                regions,
            ],
        )
        .unwrap(),
        Some(129),
    );
    // Data has TWO physical Row Groups129+128; a global position256 lies in
    // the second group. The separate260-row delete body crosses batch256.
    for index in 0..2 {
        std::fs::write(
            fixture.root.join(format!("data/part-{index}.parquet")),
            &data_bytes,
        )
        .unwrap();
    }
    // Existing5 applies to old data0/seq5, NOT later data1/seq7. It contains a
    // data1 position deliberately, so a leaked shared path index changes the
    // real SQL oracle when the original planner reads old data0 first.
    let older = if empty {
        body(Vec::new(), Vec::new())
    } else {
        body(
            vec!["data/part-0.parquet", "data/part-1.parquet"],
            vec![1, 2],
        )
    };
    let mut paths = vec![
        "data/part-0.parquet",
        "data/part-1.parquet",
        "data/part-0.parquet",
        "data/part-1.parquet",
    ];
    let mut positions = vec![0, 0, 256, 256];
    for n in 0..256 {
        paths.push(if n % 2 == 0 {
            "data/part-0.parquet"
        } else {
            "data/part-1.parquet"
        });
        positions.push(3); // duplicates and alternating runs across batch256
    }
    let newer = if empty {
        body(Vec::new(), Vec::new())
    } else {
        body(paths, positions)
    };
    prisena_plugin_iceberg::capture_probe::add_position_delete_row_fixture(
        &fixture.root,
        &data_bytes,
        rows as u64,
        [
            (&older, if empty { 0 } else { 2 }),
            (&newer, if empty { 0 } else { 260 }),
        ],
    )
    .unwrap();
    fixture.members.extend(
        [
            "metadata/positions-manifest.avro",
            "delete/positions-0.parquet",
            "delete/positions-1.parquet",
        ]
        .into_iter()
        .map(|path| {
            let metadata = std::fs::metadata(fixture.root.join(path)).unwrap();
            (metadata.dev(), metadata.ino())
        }),
    );
    fixture
}

fn start_ready(
    read: ReadCallback,
    query: QueryCallback,
) -> (HostedPlugin, Arc<CaptureProbe>, Arc<SessionAdmission>) {
    let capture = Arc::new(CaptureProbe::default());
    let admission = Arc::new(SessionAdmission::default());
    let adapter =
        ready_read::create_ready_probe(admission.clone(), capture.clone(), profile(), read, query);
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), adapter, Some(&ready_read::MANIFEST))
            .unwrap();
    (
        HostedPlugin::serve(
            "iceberg",
            ready_read::MANIFEST.provider_id(),
            assembly,
            None,
        ),
        capture,
        admission,
    )
}
fn open_ready(hosted: &HostedPlugin, source: &CompleteSource) -> String {
    open_ready_with_probe(hosted, source, None)
}
fn open_ready_with_probe(
    hosted: &HostedPlugin,
    source: &CompleteSource,
    probe: Option<&CaptureProbe>,
) -> String {
    let (id, terminal) = submit(hosted, source, "ready-read-open");
    if state(&terminal) != JobState::Succeeded {
        // Test-owned failure stays alive through Display and assertion unwind.
        // No formatting runs inside native source/payment observations.
        let held_failure = probe.and_then(CaptureProbe::take_failure);
        if let Some(cause) = held_failure
            .as_ref()
            .and_then(|held| held.capture_failure())
        {
            assert_eq!(
                state(&terminal),
                JobState::Succeeded,
                "{terminal:?}; original capture failure: {cause}"
            );
        }
        if let Some(cause) = held_failure
            .as_ref()
            .and_then(|held| held.publication_failure())
        {
            assert_eq!(
                state(&terminal),
                JobState::Succeeded,
                "{terminal:?}; original publication failure: {cause}"
            );
        }
    }
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let _ = hosted.workbench.fetch_result(&id).unwrap().unwrap();
    hosted
        .workbench
        .accept_decoded_result(&id, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle
}
#[test]
fn actual_funded_fn4_reader_and_registered_count_decode_held_physical_rows_and_finalize_original_source()
 {
    for row_only in [false, true] {
        let fixture = fixture(257);
        let reached = Arc::new(AtomicBool::new(false));
        let done = reached.clone();
        let account = Arc::new(Mutex::new(None));
        let accounts = account.clone();
        let read: ReadCallback = Arc::new(move |job, context, actual, held| {
            *accounts.lock().unwrap() = job.local_execution.clone();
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
            let expected = schemas
                .expected(&provider, row_only.then_some(&[][..]))
                .unwrap();
            let result_owner = schemas.escrow().clone();
            let weak = Arc::downgrade(&result_owner);
            let funded = funded_ready_source(provider, expected, 64 * 1024 * 1024).unwrap();
            let mut stream = funded.execute(actual.task_context.clone());
            let batches = actual.runtime.block_on(async {
                let mut batches = Vec::new();
                while let Some(batch) = stream.next().await {
                    batches.push(batch.unwrap());
                }
                batches
            });
            assert_eq!(
                batches.iter().map(RecordBatch::num_rows).sum::<usize>(),
                514
            );
            assert!(
                batches
                    .iter()
                    .all(|b| b.num_columns() == if row_only { 0 } else { 2 })
            );
            let value = batches
                .first()
                .and_then(|b| b.columns().first())
                .map(|a| a.to_data().buffers()[0].clone());
            drop(stream);
            actual
                .runtime
                .block_on(funded.drain.close_and_wait())
                .unwrap();
            let fence = actual.runtime.block_on(source.finish()).unwrap();
            assert!(fence.metadata_delivered > 0);
            assert!(fence.data_delivered > 0);
            drop(funded);
            drop(schemas);
            drop(source);
            drop(batches);
            drop(value);
            assert!(
                weak.upgrade().is_some(),
                "precreated result schema token survives active source retirement"
            );
            drop(result_owner);
            assert!(weak.upgrade().is_none());
            drop(p);
            assert_eq!(actual.task_context.memory_pool().reserved(), 0);
            done.store(true, Ordering::Release);
            Err(AdapterFailure::new(
                "icebergReadyReadComplete",
                "mechanism-only",
            ))
        });
        let query: QueryCallback =
            Arc::new(|_, _, _| Err(AdapterFailure::new("unexpectedQuery", "probe")));
        let (hosted, probe, admission) = start_ready(read, query);
        let session = open_ready(&hosted, &fixture);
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
            Some("icebergReadyReadComplete")
        );
        assert!(reached.load(Ordering::Acquire));
        let usage = account.lock().unwrap().as_ref().unwrap().usage();
        assert_eq!(
            (usage.reserved, usage.registrations, usage.fault),
            (0, 0, false)
        );
        let lease = probe.take_lease().unwrap();
        let (sent, received) = std::sync::mpsc::sync_channel(1);
        probe.after_next_release(move || sent.send(()).unwrap());
        hosted
            .workbench
            .release_session_reference(&session, SessionReferenceKind::File)
            .unwrap();
        received.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(lease);
        assert_eq!(fixture.descriptors(), 0);
        assert_eq!(
            admission
                .retained_headroom(probe.policy().unwrap())
                .unwrap(),
            full(&probe)
        );
    }
}
#[cfg(feature = "query")]
#[test]
fn ordinary_query_real_job_witness_binds_current_file_session_and_rejects_missing_foreign_task_window_and_source()
 {
    let fixture = fixture(0);
    let reached = Arc::new(AtomicBool::new(false));
    let done = reached.clone();
    let account = Arc::new(Mutex::new(None));
    let accounts = account.clone();
    let query: QueryCallback = Arc::new(move |sessions, id, mut request| {
        let witness = request.query_job.as_ref().unwrap();
        witness
            .validate(request.task_context, &request.context)
            .unwrap();
        *accounts.lock().unwrap() = Some((witness.account().clone(), witness.job_id().to_owned()));
        let original_task = request.task_context;
        let foreign = Arc::new(datafusion::execution::TaskContext::new(
            original_task.task_id(),
            original_task.session_id(),
            original_task.session_config().clone(),
            original_task.scalar_functions().clone(),
            original_task.higher_order_functions().clone(),
            original_task.aggregate_functions().clone(),
            original_task.window_functions().clone(),
            original_task.runtime_env(),
        ));
        assert!(Arc::ptr_eq(
            foreign.memory_pool(),
            original_task.memory_pool()
        ));
        assert!(Arc::ptr_eq(
            &foreign.runtime_env(),
            &original_task.runtime_env()
        ));
        assert!(witness.validate(&foreign, &request.context).is_err());
        let p = QueryPlanningOwner::admit(request.task_context, 32 * 1024 * 1024).unwrap();
        p.validate_resource_context(&foreign).unwrap();
        drop(foreign);
        let witness = request.query_job.take();
        assert!(matches!(
            QuerySource::new_ordinary(sessions, id, &request, p.clone(), read_limits()),
            Err(RangeError::Refused(_))
        ));
        request.query_job = witness;
        let original = std::mem::replace(&mut request.window_id, "foreign-window".into());
        assert!(matches!(
            QuerySource::new_ordinary(sessions, id, &request, p.clone(), read_limits()),
            Err(RangeError::Refused(_))
        ));
        request.window_id = original;
        let original = request.source.take();
        assert!(matches!(
            QuerySource::new_ordinary(sessions, id, &request, p.clone(), read_limits()),
            Err(RangeError::Refused(_))
        ));
        request.source = original;
        let source =
            QuerySource::new_ordinary(sessions, id, &request, p.clone(), read_limits()).unwrap();
        let provider = PaidProvider::new_ordinary(&source, &request).unwrap();
        drop(provider);
        request.query_runtime.block_on(source.finish()).unwrap();
        drop(source);
        drop(p);
        assert_eq!(request.task_context.memory_pool().reserved(), 0);
        done.store(true, Ordering::Release);
        Err(AdapterFailure::new(
            "icebergOrdinaryBindingComplete",
            "mechanism-only",
        ))
    });
    let read: ReadCallback =
        Arc::new(|_, _, _, _| Err(AdapterFailure::new("unexpectedLocalRead", "probe")));
    let (hosted, probe, admission) = start_ready(read, query);
    let session = open_ready(&hosted, &fixture);
    let job =
        hosted.submit_function_query(ready_read::QUERY, &session, "SELECT COUNT(*) FROM data");
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("icebergOrdinaryBindingComplete")
    );
    assert!(reached.load(Ordering::Acquire));
    {
        let observation = account.lock().unwrap();
        let (original, worker_job) = observation.as_ref().unwrap();
        assert_eq!(original.reserved(), 0);
        assert!(
            !original.belongs_to(worker_job),
            "the original Job account retired"
        );
    }
    let lease = probe.take_lease().unwrap();
    let (sent, received) = std::sync::mpsc::sync_channel(1);
    probe.after_next_release(move || sent.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(lease);
    assert_eq!(fixture.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
}

#[test]
fn real_fn4_unexpected_pending_returns_typed_prepaid_error_and_drops_stream_before_source_drain() {
    use prisena_plugin_iceberg::row_runtime::inline_read::{ProbeStream, ReadFailure};
    use prisena_plugin_sdk::blocking_source::funded_task_table_blocking_batch_source;
    use prisena_plugin_sdk::query_funding::PlanningLease;
    struct DropFlag(Arc<AtomicBool>);
    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    // Deliberately foreign asynchronous fixture, constructed before Open. It
    // supplies no values and claims no original native allocation/source grant.
    let dropped = Arc::new(AtomicBool::new(false));
    let flag = DropFlag(dropped.clone());
    let pending: ProbeStream = Box::pin(futures_util::stream::poll_fn(move |_| {
        let _ = &flag;
        std::task::Poll::Pending
    }));
    let pending = Arc::new(Mutex::new(Some(pending)));
    drop(pending.lock().unwrap());
    let reached = Arc::new(AtomicBool::new(false));
    let done = reached.clone();
    let stream_drop = dropped.clone();
    let read: ReadCallback = Arc::new(move |job, context, actual, held| {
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
        struct ProviderSlot {
            provider: Mutex<Option<PaidProvider>>,
            _payment: PlanningLease,
        }
        let shell = std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
            .extend(std::alloc::Layout::new::<ProviderSlot>())
            .unwrap()
            .0
            .pad_to_align()
            .size()
            + 64;
        let slot = Arc::new(ProviderSlot {
            provider: Mutex::new(Some(provider)),
            _payment: p.reserve(shell).unwrap(),
        });
        drop(slot.provider.lock().unwrap());
        let factory_source = source.clone();
        let pending = pending.clone();
        let schema = expected.schema().clone();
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
                    .probe_ready_stream(expected.clone(), rows, |original| {
                        drop(original);
                        pending.lock().unwrap().take().unwrap()
                    })
                    .unwrap();
                Ok(stream.batches)
            };
        let funded = funded_task_table_blocking_batch_source(
            schema,
            64 * 1024 * 1024,
            p.clone(),
            source.reads(),
            factory,
        )
        .unwrap();
        let mut stream = funded.execute(actual.task_context.clone());
        let error = actual.runtime.block_on(stream.next()).unwrap().unwrap_err();
        let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(&error);
        let mut original_pending = false;
        for _ in 0..8 {
            let Some(current) = cause else { break };
            if let Some(original) = current.downcast_ref::<ReadFailure>() {
                original_pending = original.is_pending();
                break;
            }
            cause = current.source();
        }
        assert!(
            original_pending,
            "original typed native pending cause: {error:?}"
        );
        assert!(
            stream_drop.load(Ordering::Acquire),
            "real pending fixture stream dropped before error delivery"
        );
        assert!(actual.runtime.block_on(stream.next()).is_none());
        drop(stream);
        actual
            .runtime
            .block_on(funded.drain.close_and_wait())
            .unwrap();
        let final_error = actual.runtime.block_on(source.finish()).unwrap_err();
        let RangeError::Source(original) = &final_error else {
            panic!("unexpected Pending final fence: {final_error:?}");
        };
        assert_eq!(
            original.refusal(),
            Some(prisena_plugin_sdk::local_table::query_reads::TableReadRefusal::Accounting)
        );
        let observed = source.snapshot();
        assert_eq!(
            (observed.metadata_delivered, observed.data_delivered),
            (0, 0)
        );
        assert!(
            observed.accounting_incomplete,
            "unknown noncooperative failure cannot claim successful final source verification"
        );
        drop(final_error);
        drop(funded);
        drop(schemas);
        drop(source);
        assert!(
            actual.task_context.memory_pool().reserved() > 0,
            "held original error retains its actual execution owner"
        );
        drop(error);
        drop(p);
        assert_eq!(actual.task_context.memory_pool().reserved(), 0);
        done.store(true, Ordering::Release);
        Err(AdapterFailure::new(
            "icebergPendingRefusalComplete",
            "mechanism-only",
        ))
    });
    let query: QueryCallback =
        Arc::new(|_, _, _| Err(AdapterFailure::new("unexpectedQuery", "probe")));
    let fixture = fixture(1);
    let (hosted, probe, admission) = start_ready(read, query);
    let session = open_ready(&hosted, &fixture);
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
        Some("icebergPendingRefusalComplete")
    );
    assert!(reached.load(Ordering::Acquire));
    assert!(dropped.load(Ordering::Acquire));
    let lease = probe.take_lease().unwrap();
    let (sent, received) = std::sync::mpsc::sync_channel(1);
    probe.after_next_release(move || sent.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(lease);
    assert_eq!(fixture.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
}

#[test]
fn submitted_cancel_after_first_real_native_batch_drains_producer_and_keeps_alias_payment_to_last_drop()
 {
    type Gate = Arc<(Mutex<bool>, std::sync::Condvar)>;
    struct ReleaseGate(Gate);
    impl Drop for ReleaseGate {
        fn drop(&mut self) {
            *self.0.0.lock().unwrap() = true;
            self.0.1.notify_all();
        }
    }
    let fixture = fixture(257);
    let (entered, observed) = std::sync::mpsc::sync_channel(1);
    let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let release = gate.clone();
    let reached = Arc::new(AtomicBool::new(false));
    let done = reached.clone();
    let account = Arc::new(Mutex::new(None));
    let accounts = account.clone();
    let read: ReadCallback = Arc::new(move |job, context, actual, held| {
        *accounts.lock().unwrap() = job.local_execution.clone();
        let p = QueryPlanningOwner::admit(actual.task_context, 32 * 1024 * 1024).unwrap();
        let source = QuerySource::new(
            held,
            &actual,
            actual.task_context,
            &job,
            context.clone(),
            p.clone(),
            read_limits(),
        )
        .unwrap();
        let provider = PaidProvider::new(&source, &actual).unwrap();
        let schemas = QuerySchemas::new(&source).unwrap();
        let expected = schemas.expected(&provider, None).unwrap();
        let funded = funded_ready_source(provider, expected, 64 * 1024 * 1024).unwrap();
        let mut stream = funded.execute(actual.task_context.clone());
        let first = actual.runtime.block_on(stream.next()).unwrap().unwrap();
        assert!(first.num_rows() > 0);
        let alias = first.column(0).to_data().buffers()[0].clone();
        drop(first);
        entered.send(()).unwrap();
        let (lock, wake) = &*release;
        let mut permitted = lock.lock().unwrap();
        while !*permitted {
            permitted = wake.wait(permitted).unwrap();
        }
        drop(permitted);
        actual.runtime.block_on(context.cancelled());
        assert!(
            context.is_cancelled(),
            "the actual Job signal, not the test gate, cancels reads"
        );
        drop(stream);
        actual
            .runtime
            .block_on(funded.drain.close_and_wait())
            .unwrap();
        let error = actual.runtime.block_on(source.finish()).unwrap_err();
        let RangeError::Source(cause) = &error else {
            panic!("final fence lost original SDK cancellation cause: {error:?}");
        };
        eprintln!(
            "actual final source cancellation refusal: {error:?}; kind={:?}",
            cause.refusal()
        );
        assert_eq!(cause.adapter_failure().unwrap().code, "canceled");
        drop(funded);
        drop(schemas);
        drop(source);
        drop(error);
        assert!(
            actual.task_context.memory_pool().reserved() > 32 * 1024 * 1024,
            "real buffer alias still holds original W after producer/source quiescence"
        );
        assert!(!alias.is_empty());
        drop(alias);
        drop(p);
        assert_eq!(actual.task_context.memory_pool().reserved(), 0);
        done.store(true, Ordering::Release);
        Err(AdapterFailure::canceled())
    });
    let query: QueryCallback =
        Arc::new(|_, _, _| Err(AdapterFailure::new("unexpectedQuery", "probe")));
    let (hosted, probe, admission) = start_ready(read, query);
    let _release_on_unwind = ReleaseGate(gate.clone());
    let session = open_ready(&hosted, &fixture);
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
    observed.recv_timeout(Duration::from_secs(5)).unwrap();
    hosted.workbench.cancel_job(&job).unwrap();
    *gate.0.lock().unwrap() = true;
    gate.1.notify_all();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
    assert!(reached.load(Ordering::Acquire));
    let usage = account.lock().unwrap().as_ref().unwrap().usage();
    assert_eq!(
        (usage.reserved, usage.registrations, usage.fault),
        (0, 0, false)
    );
    let lease = probe.take_lease().unwrap();
    let (sent, received) = std::sync::mpsc::sync_channel(1);
    probe.after_next_release(move || sent.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(lease);
    assert_eq!(fixture.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
}

#[test]
fn same_source_closed_member_forwards_original_stop_and_finishes_uncanceled_source() {
    closed_member_source_probe(false);
}

#[test]
fn same_source_closed_member_keeps_prior_original_source_failure_at_final_fence() {
    closed_member_source_probe(true);
}

fn closed_member_source_probe(invalidate_first_read: bool) {
    use prisena_plugin_sdk::blocking_source::{
        BlockingBatches, funded_task_table_blocking_batch_source,
    };
    let fixture = fixture(1);
    let fixture_root = fixture.root.clone();
    let reached = Arc::new(AtomicBool::new(false));
    let done = reached.clone();
    let account = Arc::new(Mutex::new(None));
    let accounts = account.clone();
    let read: ReadCallback = Arc::new(move |job, context, actual, held| {
        *accounts.lock().unwrap() = job.local_execution.clone();
        let p = QueryPlanningOwner::admit(actual.task_context, 32 * 1024 * 1024).unwrap();
        let source = QuerySource::new(
            held.clone(),
            &actual,
            actual.task_context,
            &job,
            context.clone(),
            p.clone(),
            read_limits(),
        )
        .unwrap();
        let foreign = QuerySource::new(
            held,
            &actual,
            actual.task_context,
            &job,
            context.clone(),
            p.clone(),
            read_limits(),
        )
        .unwrap();
        // Different private current-Query source identity, even though this
        // fixture deliberately shares its actual task, Job, input and P.
        actual.runtime.block_on(foreign.finish()).unwrap();
        let provider = PaidProvider::new(&source, &actual).unwrap();
        let schemas = QuerySchemas::new(&source).unwrap();
        let expected = schemas.expected(&provider, None).unwrap();
        let factory_source = source.clone();
        let factory_foreign = foreign.clone();
        let root = fixture_root.clone();
        let funded = funded_task_table_blocking_batch_source(
            expected.schema().clone(),
            64 * 1024 * 1024,
            p.clone(),
            source.reads(),
            move |_, checkpoint, working, task| -> datafusion::error::Result<BlockingBatches> {
                let execution = factory_source.execution(task, working, checkpoint).unwrap();
                let stop = execution
                    .probe_closed_member_stop(&factory_foreign, |path| {
                        if invalidate_first_read {
                            // This disposable source is intentionally changed in
                            // place. The held descriptor must report sourceChanged.
                            std::fs::write(root.join(path), b"x").unwrap();
                        }
                    })
                    .unwrap();
                Err(stop)
            },
        )
        .unwrap();
        let mut stream = funded.execute(actual.task_context.clone());
        assert!(
            actual.runtime.block_on(stream.next()).is_none(),
            "the closed original source publishes no further payload"
        );
        drop(stream);
        actual
            .runtime
            .block_on(funded.drain.close_and_wait())
            .unwrap();
        assert!(
            !context.is_cancelled(),
            "cooperative close is not Job cancellation"
        );
        assert!(!source.snapshot().accounting_incomplete);
        assert_eq!(source.snapshot().data_in_flight, 0);
        let first = source.reads().first_failure();
        let final_fence = actual.runtime.block_on(source.finish());
        if invalidate_first_read {
            let first = first
                .as_ref()
                .expect("actual held read retains its first failure");
            let RangeError::Source(final_cause) = final_fence.unwrap_err() else {
                panic!("final source fence lost its original SDK failure");
            };
            let original = first.adapter_failure().unwrap();
            assert_eq!(original.code, "sourceChanged");
            assert!(
                std::ptr::eq(original, final_cause.adapter_failure().unwrap()),
                "final fence returns the same funded original cause, not Closed or Accounting"
            );
            assert_eq!(source.snapshot().data_delivered, 0);
        } else {
            assert!(
                first.is_none(),
                "Closed is a stop request, not a source failure"
            );
            let fence = final_fence.unwrap();
            assert_eq!(fence.data_delivered, 1);
            assert!(!fence.accounting_incomplete);
        }
        drop(first);
        drop(funded);
        drop(expected);
        drop(schemas);
        drop(provider);
        drop(foreign);
        drop(source);
        drop(p);
        assert_eq!(actual.task_context.memory_pool().reserved(), 0);
        done.store(true, Ordering::Release);
        Err(AdapterFailure::new(
            "icebergClosedMemberComplete",
            "mechanism-only",
        ))
    });
    let query: QueryCallback =
        Arc::new(|_, _, _| Err(AdapterFailure::new("unexpectedQuery", "probe")));
    let (hosted, probe, admission) = start_ready(read, query);
    let session = open_ready(&hosted, &fixture);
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
        Some("icebergClosedMemberComplete")
    );
    assert!(reached.load(Ordering::Acquire));
    let usage = account.lock().unwrap().as_ref().unwrap().usage();
    assert_eq!(
        (usage.reserved, usage.registrations, usage.fault),
        (0, 0, false)
    );
    let lease = probe.take_lease().unwrap();
    let (sent, received) = std::sync::mpsc::sync_channel(1);
    probe.after_next_release(move || sent.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(lease);
    assert_eq!(fixture.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
}

#[cfg(feature = "query")]
#[test]
fn ordinary_sql_uses_original_datasource_fn4_count_and_result_schema_owner_through_framing() {
    use prisena_plugin_iceberg::row_runtime::query_execution::CheckedQuery;
    use prisena_plugin_sdk::adapter::{
        GuardFuture, QueryTable, QueryTableGuard, RetainedValueOwner,
    };
    use prisena_plugin_sdk::query_funding::PlanningLease;
    struct ProvenanceGuard {
        inner: Arc<dyn QueryTableGuard>,
        // QueryTable drops its two original revision Strings before this guard.
        _provenance: PlanningLease,
    }
    impl QueryTableGuard for ProvenanceGuard {
        fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
            self.inner.retained_value_owner()
        }
        fn request_stop(&self) {
            self.inner.request_stop();
        }
        fn validate_after_execution(&self) -> GuardFuture<'_> {
            self.inner.validate_after_execution()
        }
        fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
            self.inner.explain_failure(code, subject)
        }
    }
    type Observed = (
        prisena_format_worker_runtime::QueryMemoryAccount,
        String,
        std::sync::Weak<dyn QueryTableGuard>,
        std::sync::Weak<datafusion::execution::TaskContext>,
    );
    let fixture = fixture(257);
    let observed: Arc<Mutex<Vec<Observed>>> = Arc::new(Mutex::new(Vec::new()));
    let observations = observed.clone();
    let query: QueryCallback = Arc::new(move |sessions, id, request| {
        let witness = request.query_job.as_ref().unwrap();
        witness
            .validate(request.task_context, &request.context)
            .unwrap();
        let original_account = witness.account().clone();
        let original_job = witness.job_id().to_owned();
        // Explicit mechanism subdivision only. Every real native constructor
        // still reserves its own source-derived request before construction;
        // this constant is not a production whole-P/W bound or activation.
        let p = QueryPlanningOwner::admit(request.task_context, 32 * 1024 * 1024).unwrap();
        let source =
            QuerySource::new_ordinary(sessions, id, &request, p.clone(), read_limits()).unwrap();
        let provider = PaidProvider::new_ordinary(&source, &request).unwrap();
        let query =
            CheckedQuery::new(&source, provider, request.task_context, 64 * 1024 * 1024).unwrap();
        let native_provider = query.provider();
        let inner = query.into_guard();
        assert!(inner.retained_value_owner().is_some());
        let owner = Arc::downgrade(&inner);
        observations.lock().unwrap().push((
            original_account,
            original_job,
            owner,
            Arc::downgrade(request.task_context),
        ));
        let prefix = "iceberg-complete-sha256:";
        let length = prefix.len() + 64;
        let guard_layout = std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
            .extend(std::alloc::Layout::new::<ProvenanceGuard>())
            .unwrap()
            .0
            .pad_to_align()
            .size();
        let provenance = p.reserve(2 * length + guard_layout).unwrap();
        let held = sessions
            .owned(id, Some(&request.window_id), "ordinary-test")
            .unwrap();
        let mut revision = String::with_capacity(length);
        revision.push_str(prefix);
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in held.revision() {
            revision.push(HEX[(byte >> 4) as usize] as char);
            revision.push(HEX[(byte & 15) as usize] as char);
        }
        let source_revision = revision.clone();
        // The evidence label keeps its real hash provenance; the Run target
        // uses the same digest in the contract's opaque identifier alphabet.
        assert!(!prisena_format_plugin_contract::grpc::valid_wire_id(
            &revision, 160
        ));
        revision.replace_range(prefix.len() - 1..prefix.len(), "-");
        assert!(prisena_format_plugin_contract::grpc::valid_wire_id(
            &revision, 160
        ));
        assert_eq!(revision.capacity(), length);
        Ok(QueryTable {
            provider: native_provider,
            metadata: Vec::new(),
            source_revision,
            revision_id: revision,
            binding_profile_id: "target.iceberg.session.v1",
            guard: Arc::new(ProvenanceGuard {
                inner,
                _provenance: provenance,
            }),
        })
    });
    let read: ReadCallback =
        Arc::new(|_, _, _, _| Err(AdapterFailure::new("unexpectedLocalRead", "ordinary-test")));
    let (hosted, probe, admission) = start_ready(read, query);
    let session = open_ready(&hosted, &fixture);
    for (sql, expected_rows) in [
        ("SELECT * FROM data LIMIT 5", 5),
        ("SELECT * FROM data WHERE id >= 250 LIMIT 3", 3),
        ("SELECT * FROM data LIMIT 0", 0),
    ] {
        eprintln!("actual Iceberg ordinary SQL: {sql}");
        let result = hosted.claim_function_query(ready_read::QUERY, &session, sql);
        let (header, schema, batches) = decode_frame(&result.frame);
        assert_eq!(header["sql"], sql);
        assert_eq!(schema.fields().len(), 2);
        assert_eq!(rows(&batches), expected_rows);
        assert_eq!(result.plan_phases().len(), 4);
        assert_eq!(header["coverage"]["retainedRows"], expected_rows);
    }
    eprintln!("actual Iceberg ordinary SQL: SELECT COUNT(*) AS n FROM data");
    let result = hosted.claim_function_query(
        ready_read::QUERY,
        &session,
        "SELECT COUNT(*) AS n FROM data",
    );
    let (_, _, batches) = decode_frame(&result.frame);
    assert_eq!(rows(&batches), 1);
    let count = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert_eq!(count.value(0), 514);
    // Same original official transform path, now with a source-derived W
    // task/first-batch subtotal. No duplicate projection kernel/hidden plan.
    for sql in [
        "SELECT region FROM data LIMIT 3",
        "SELECT region, id FROM data LIMIT 3",
    ] {
        let projected = hosted.claim_function_query(ready_read::QUERY, &session, sql);
        let (_, schema, batches) = decode_frame(&projected.frame);
        let expected_columns = if sql.contains("region, id") {
            vec![("region", DataType::Utf8), ("id", DataType::Int64)]
        } else {
            vec![("region", DataType::Utf8)]
        };
        assert_eq!(schema.fields().len(), expected_columns.len());
        for (field, (name, datatype)) in schema.fields().iter().zip(expected_columns) {
            assert_eq!(field.name(), name);
            assert_eq!(field.data_type(), &datatype);
        }
        assert_eq!(rows(&batches), 3);
        let mut ordinal = 0i64;
        for batch in &batches {
            let values = batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            assert!(values.iter().all(|value| value == Some("east")));
            if batch.num_columns() == 2 {
                let ids = batch
                    .column(1)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap();
                for value in ids.iter() {
                    assert_eq!(value, Some(ordinal));
                    ordinal += 1;
                }
            }
        }
    }
    let observations = observed.lock().unwrap();
    assert_eq!(observations.len(), 6);
    for (account, job, owner, task) in observations.iter() {
        assert_eq!(
            account.reserved(),
            0,
            "native source/result charges end after real encoding"
        );
        assert!(!account.belongs_to(job));
        assert!(
            owner.upgrade().is_none(),
            "native guard retired; original account-zero covers canonical value payment"
        );
        assert!(
            task.upgrade().is_none(),
            "result escrow does not retain the executing Task"
        );
    }
    drop(observations);
    let lease = probe.take_lease().unwrap();
    let (sent, received) = std::sync::mpsc::sync_channel(1);
    probe.after_next_release(move || sent.send(()).unwrap());
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    received.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(lease);
    assert_eq!(fixture.descriptors(), 0);
    assert_eq!(
        admission
            .retained_headroom(probe.policy().unwrap())
            .unwrap(),
        full(&probe)
    );
}

#[test]
fn explicit_none_canonical_empty_plan_emits_no_synthetic_rows_and_undeclared_never_admits_rows() {
    for declaration in [
        Some(serde_json::Value::Null),
        Some(serde_json::json!(-1)),
        None,
    ] {
        let source = fixture(1);
        let mut metadata: serde_json::Value =
            serde_json::from_slice(&std::fs::read(source.selected()).unwrap()).unwrap();
        if let Some(value) = &declaration {
            metadata["current-snapshot-id"] = value.clone();
        } else {
            metadata
                .as_object_mut()
                .unwrap()
                .remove("current-snapshot-id");
        }
        metadata["refs"] = serde_json::json!({});
        metadata["snapshot-log"] = serde_json::json!([]);
        // A historical declaration is deliberately unreadable. The real official
        // current=None plan cannot acquire it as current data or a fake snapshot.
        metadata["snapshots"][0]["manifest-list"] =
            serde_json::json!("metadata/missing-history.avro");
        std::fs::write(source.selected(), serde_json::to_vec(&metadata).unwrap()).unwrap();
        let reached = Arc::new(AtomicBool::new(false));
        let done = reached.clone();
        let read: ReadCallback = Arc::new(move |job, context, actual, held| {
            assert!(held.table_metadata().current_snapshot().is_none());
            assert!(held.manifest_list().is_none());
            assert!(held.occurrences().is_empty());
            assert_eq!(held.row_members().unwrap().len(), 0);
            let p = QueryPlanningOwner::admit(actual.task_context, 32 * 1024 * 1024).unwrap();
            let original = QuerySource::new(
                held,
                &actual,
                actual.task_context,
                &job,
                context,
                p.clone(),
                read_limits(),
            )
            .unwrap();
            let provider = PaidProvider::new(&original, &actual).unwrap();
            let schemas = QuerySchemas::new(&original).unwrap();
            let expected = schemas.expected(&provider, Some(&[])).unwrap();
            let funded = funded_ready_source(provider, expected, 64 * 1024 * 1024).unwrap();
            let mut stream = funded.execute(actual.task_context.clone());
            assert!(
                actual.runtime.block_on(stream.next()).is_none(),
                "official empty plan emits no fabricated batch, footer count or dummy row"
            );
            drop(stream);
            actual
                .runtime
                .block_on(funded.drain.close_and_wait())
                .unwrap();
            let fence = actual.runtime.block_on(original.finish()).unwrap();
            assert_eq!((fence.metadata_delivered, fence.data_delivered), (0, 0));
            drop(funded);
            drop(schemas);
            drop(original);
            drop(p);
            assert_eq!(actual.task_context.memory_pool().reserved(), 0);
            done.store(true, Ordering::Release);
            Err(AdapterFailure::new(
                "icebergExplicitEmptyComplete",
                "mechanism-only",
            ))
        });
        let query: QueryCallback =
            Arc::new(|_, _, _| Err(AdapterFailure::new("unexpectedQuery", "probe")));
        let (hosted, probe, admission) = start_ready(read, query);
        if declaration.is_none() {
            let (_, terminal) = submit(&hosted, &source, "undeclared-is-not-empty");
            assert_failed(&terminal, &probe);
            assert!(!reached.load(Ordering::Acquire));
            drop(probe.take_failure());
            assert_eq!(source.descriptors(), 0);
            continue;
        }
        let session = open_ready(&hosted, &source);
        assert_eq!(
            source.descriptors(),
            1,
            "only explicit selected metadata was captured; history and data remain unopened"
        );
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
            Some("icebergExplicitEmptyComplete")
        );
        assert!(reached.load(Ordering::Acquire));
        let lease = probe.take_lease().unwrap();
        let (sent, received) = std::sync::mpsc::sync_channel(1);
        probe.after_next_release(move || sent.send(()).unwrap());
        hosted
            .workbench
            .release_session_reference(&session, SessionReferenceKind::File)
            .unwrap();
        received.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(lease);
        assert_eq!(source.descriptors(), 0);
        assert_eq!(
            admission
                .retained_headroom(probe.policy().unwrap())
                .unwrap(),
            full(&probe)
        );
    }
}

#[cfg(feature = "query")]
#[test]
fn ordinary_projected_null_empty_values_and_raw_alias_survive_final_source_fence_then_release_inside_original_job()
 {
    use datafusion::arrow::array::Array;
    use datafusion::arrow::buffer::Buffer;
    use prisena_plugin_iceberg::row_runtime::inline_read::ProjectedBatchProbe;
    use prisena_plugin_iceberg::row_runtime::query_execution::{CheckedQuery, prepay_probe_guard};
    use prisena_plugin_sdk::adapter::{
        GuardFuture, QueryTable, QueryTableGuard, RetainedValueOwner,
    };
    use prisena_plugin_sdk::query_funding::PlanningLease;
    const WORKING: usize = 64 * 1024 * 1024;
    fn region(id: usize) -> Option<String> {
        match id % 4 {
            0 => None,
            1 => Some(String::new()),
            2 => Some(format!("east-{id}")),
            _ => Some(format!("west-{id}")),
        }
    }
    #[derive(Default)]
    struct RawAliases {
        closed: bool,
        captured: bool,
        values: Option<Buffer>,
        offsets: Option<Buffer>,
        validity: Option<Buffer>,
    }
    struct AliasCleanup(Arc<Mutex<RawAliases>>);
    impl AliasCleanup {
        fn clear(&self) {
            let mut aliases = self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            aliases.closed = true;
            aliases.values = None;
            aliases.offsets = None;
            aliases.validity = None;
        }
    }
    impl Drop for AliasCleanup {
        fn drop(&mut self) {
            self.clear();
        }
    }
    struct FixtureGuard {
        inner: Arc<dyn QueryTableGuard>,
        validation: Mutex<Option<GuardFuture<'static>>>,
        cleanup: Option<AliasCleanup>,
        _payment: PlanningLease,
    }
    impl Drop for FixtureGuard {
        fn drop(&mut self) {
            // Also close capture on never-polled validation/cancel/unwind. A
            // late producer callback cannot retain another buffer afterwards.
            if let Some(cleanup) = &self.cleanup {
                cleanup.clear();
            }
            self.inner.request_stop();
        }
    }
    impl QueryTableGuard for FixtureGuard {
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
                .expect("one fixture final validation")
        }
        fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
            self.inner.explain_failure(code, subject)
        }
    }
    type Observation = (
        prisena_format_worker_runtime::QueryMemoryAccount,
        String,
        std::sync::Weak<dyn QueryTableGuard>,
        std::sync::Weak<datafusion::execution::TaskContext>,
    );
    for case in 0..4 {
        let renamed = case == 1;
        let positions = case >= 2;
        let applies = case == 2;
        let target_name = if renamed { "region_renamed" } else { "region" };
        let regions = Arc::new(StringArray::from_iter((0..257).map(region)));
        let fixture = if positions {
            fixture_positions(257, regions, !applies)
        } else {
            fixture_regions(257, regions)
        };
        let expected_ids = (0..257)
            .flat_map(|id| {
                (0..2).filter_map(move |file| {
                    let deleted = applies
                        && if file == 0 {
                            matches!(id, 0 | 1 | 3 | 256)
                        } else {
                            matches!(id, 0 | 3 | 256)
                        };
                    (!deleted).then_some(id)
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(expected_ids.len(), if applies { 507 } else { 514 });
        if renamed {
            // Fresh disposable fixture BEFORE Open. Keep immutable schema0 and
            // its manifest/physical old names, add schema1 with the SAME IDs/types,
            // and bind the selected/current snapshot explicitly to schema1.
            let mut metadata: serde_json::Value =
                serde_json::from_slice(&std::fs::read(fixture.selected()).unwrap()).unwrap();
            let mut renamed_schema = metadata["schemas"][0].clone();
            renamed_schema["schema-id"] = serde_json::json!(1);
            let field = renamed_schema["fields"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|field| field["id"] == 2)
                .unwrap();
            field["name"] = serde_json::json!(target_name);
            metadata["schemas"]
                .as_array_mut()
                .unwrap()
                .push(renamed_schema);
            metadata["current-schema-id"] = serde_json::json!(1);
            let selected = metadata["current-snapshot-id"].clone();
            metadata["snapshots"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|snapshot| snapshot["snapshot-id"] == selected)
                .unwrap()["schema-id"] = serde_json::json!(1);
            std::fs::write(fixture.selected(), serde_json::to_vec(&metadata).unwrap()).unwrap();
        }
        let aliases = Arc::new(Mutex::new(RawAliases::default()));
        drop(aliases.lock().unwrap()); // fixture mutex warm before Open
        let observed_aliases = aliases.clone();
        let reader_drops = Arc::new(AtomicUsize::new(0));
        let drop_observation = reader_drops.clone();
        let on_batch = Arc::new(move |batch: &RecordBatch| {
            let mut aliases = observed_aliases.lock().unwrap();
            if aliases.closed || aliases.captured {
                return;
            }
            assert_eq!(
                batch.num_columns(),
                1,
                "actual COUNT(region) source projection"
            );
            assert_eq!(batch.schema().field(0).name(), target_name);
            assert_eq!(batch.schema().field(0).data_type(), &DataType::Utf8);
            let values = batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            assert!(values.iter().any(|value| value.is_none()));
            assert!(values.iter().any(|value| value == Some("")));
            assert!(values.iter().flatten().any(|value| !value.is_empty()));
            // Public typed Buffer borrows only: no to_data(), fresh batch, clone
            // of values, observer-owned W, or raw-schema escape is introduced.
            aliases.values = Some(values.values().clone());
            aliases.offsets = Some(values.offsets().inner().inner().clone());
            aliases.validity = Some(values.nulls().unwrap().buffer().clone());
            aliases.captured = true;
        });
        let probe = ProjectedBatchProbe {
            on_batch,
            reader_drops: reader_drops.clone(),
        };
        let enabled = Arc::new(AtomicBool::new(false));
        let mode = enabled.clone();
        let fence_seen = Arc::new(AtomicBool::new(false));
        let final_seen = fence_seen.clone();
        let accounts: Arc<Mutex<Vec<Observation>>> = Arc::new(Mutex::new(Vec::new()));
        let account_records = accounts.clone();
        let validation_aliases = aliases.clone();
        let query: QueryCallback = Arc::new(move |sessions, id, request| {
            let observing = mode.load(Ordering::Acquire);
            let held = sessions
                .owned(id, Some(&request.window_id), "rename-oracle")
                .unwrap();
            if positions {
                use prisena_plugin_iceberg::row_runtime::MemberRole;
                let members = held.row_members().unwrap();
                assert_eq!(members.len(), 4);
                assert_eq!(
                    members
                        .iter()
                        .filter(|m| m.role == MemberRole::Data)
                        .count(),
                    2
                );
                assert_eq!(
                    members
                        .iter()
                        .filter(|m| m.role == MemberRole::PositionDelete)
                        .count(),
                    2
                );
                assert_eq!(held.occurrences().len(), 2);
                assert!(members.iter().all(|m| m.length > 0));
            }
            let metadata = held.table_metadata();
            assert_eq!(
                metadata
                    .schema_by_id(0)
                    .unwrap()
                    .field_by_id(2)
                    .unwrap()
                    .name,
                "region"
            );
            assert_eq!(metadata.current_schema_id(), if renamed { 1 } else { 0 });
            assert_eq!(
                metadata.current_schema().field_by_id(2).unwrap().name,
                target_name
            );
            assert_eq!(
                held.occurrences()[0]
                    .manifest()
                    .metadata()
                    .schema
                    .schema_id(),
                0
            );
            assert_eq!(
                held.occurrences()[0]
                    .manifest()
                    .metadata()
                    .schema
                    .field_by_id(2)
                    .unwrap()
                    .name,
                "region"
            );
            drop(held);

            let witness = request.query_job.as_ref().unwrap();
            witness
                .validate(request.task_context, &request.context)
                .unwrap();
            let account = witness.account().clone();
            let original_job = witness.job_id().to_owned();
            // Existing finite mechanism fixture only; every native stage still
            // reserves its source quote on original P / actual Fn4 W.
            let p = QueryPlanningOwner::admit(request.task_context, 32 * 1024 * 1024).unwrap();
            let source =
                QuerySource::new_ordinary(sessions, id, &request, p.clone(), read_limits())
                    .unwrap();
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
            account_records.lock().unwrap().push((
                account.clone(),
                original_job.clone(),
                owner,
                Arc::downgrade(request.task_context),
            ));
            let future_inner = inner.clone();
            let future_aliases = validation_aliases.clone();
            let future_drops = drop_observation.clone();
            let future_fence = final_seen.clone();
            let validation = prepay_probe_guard(&p, async move {
                // Cleanup exists before the await, preserving the first original
                // typed failure and dropping aliases even on error/cancel/unwind.
                let cleanup = observing.then(|| AliasCleanup(future_aliases.clone()));
                let result = future_inner.validate_after_execution().await;
                if result.is_ok() && observing {
                    let fence = source.snapshot();
                    assert_eq!((fence.metadata_in_flight, fence.data_in_flight), (0, 0));
                    assert!(!fence.accounting_incomplete);
                    assert!(fence.metadata_delivered > 0 && fence.data_delivered > 0);
                    assert!(
                        account.belongs_to(&original_job),
                        "still inside the original live Job"
                    );
                    assert_eq!(future_drops.load(Ordering::Acquire), 0);
                    let mut aliases = future_aliases.lock().unwrap();
                    assert!(aliases.captured);
                    aliases.closed = true;
                    let values = aliases.values.take().unwrap();
                    let offsets = aliases.offsets.take().unwrap();
                    let validity = aliases.validity.take().unwrap();
                    drop(aliases);
                    let before = account.reserved();
                    drop(values);
                    assert_eq!(future_drops.load(Ordering::Acquire), 0);
                    assert_eq!(account.reserved(), before);
                    drop(offsets);
                    assert_eq!(future_drops.load(Ordering::Acquire), 0);
                    assert_eq!(account.reserved(), before);
                    drop(validity); // LAST raw alias, after real source quiescence
                    assert_eq!(future_drops.load(Ordering::Acquire), 1);
                    assert_eq!(
                        before - account.reserved(),
                        WORKING as u64,
                        "only last raw validity Buffer releases original native W"
                    );
                    future_fence.store(true, Ordering::Release);
                }
                drop(cleanup);
                result // original failure remains untouched
            })
            .unwrap();
            let prefix = "iceberg-complete-sha256:";
            let length = prefix.len() + 64;
            let fixed = std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
                .extend(std::alloc::Layout::new::<FixtureGuard>())
                .unwrap()
                .0
                .pad_to_align()
                .size();
            let payment = p.reserve(2 * length + fixed + 64).unwrap();
            let held = sessions
                .owned(id, Some(&request.window_id), "projected-alias-test")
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
            assert!(prisena_format_plugin_contract::grpc::valid_wire_id(
                &revision, 160
            ));
            let validation = Mutex::new(Some(validation));
            drop(validation.lock().unwrap()); // exact already-paid fixture mutex
            Ok(QueryTable {
                provider,
                metadata: Vec::new(),
                source_revision,
                revision_id: revision,
                binding_profile_id: "target.iceberg.session.v1",
                guard: Arc::new(FixtureGuard {
                    inner,
                    validation,
                    cleanup: observing.then(|| AliasCleanup(validation_aliases.clone())),
                    _payment: payment,
                }),
            })
        });
        let read: ReadCallback = Arc::new(|_, _, _, _| {
            Err(AdapterFailure::new(
                "unexpectedLocalRead",
                "projected-alias-test",
            ))
        });
        let (hosted, capture, admission) = start_ready(read, query);
        let session = open_ready(&hosted, &fixture);
        let result = hosted.claim_function_query(
            ready_read::QUERY,
            &session,
            &format!("SELECT {target_name}, id FROM data ORDER BY id"),
        );
        let (header, schema, batches) = decode_frame(&result.frame);
        assert_eq!(
            schema
                .fields()
                .iter()
                .map(|field| (field.name().as_str(), field.data_type()))
                .collect::<Vec<_>>(),
            vec![(target_name, &DataType::Utf8), ("id", &DataType::Int64)]
        );
        // Original Results cap500 is unchanged; all514 or507 real rows execute.
        assert_eq!(header["coverage"]["totalRows"], expected_ids.len());
        assert_eq!(header["coverage"]["retainedRows"], 500);
        assert_eq!(rows(&batches), 500);
        let mut ordinal = 0usize;
        for batch in &batches {
            let values = batch
                .column(0)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            let ids = batch
                .column(1)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            for row in 0..batch.num_rows() {
                let id = expected_ids[ordinal]; // real file/sequence/physical-position oracle
                assert!(!ids.is_null(row));
                assert_eq!(ids.value(row), id as i64);
                let expected = region(id);
                assert_eq!(values.is_null(row), expected.is_none());
                if let Some(expected) = expected {
                    assert_eq!(values.value(row), expected);
                }
                ordinal += 1;
            }
        }
        assert_eq!(ordinal, 500);
        let phases = result.plan_phases();
        assert_eq!(phases.len(), 4);
        let executed = &phases[3];
        assert_eq!(executed["phase"]["nativeId"], "physical.executed");
        assert_eq!(executed["executionBinding"], "sameExecutionInstance");
        assert!(
            executed["raw"]["text"]
                .as_str()
                .unwrap()
                .contains(target_name)
        );
        assert!(
            executed["raw"]["text"]
                .as_str()
                .unwrap()
                .contains("format=iceberg")
        );
        if renamed || positions {
            // Full same-order projection reaches official NameChangesOnly for a
            // rename, and actual same-Task positional filtering for deletes. Values
            // still belong to physical region/id field IDs, not name coincidence.
            let full = hosted.claim_function_query(
                ready_read::QUERY,
                &session,
                "SELECT * FROM data ORDER BY id LIMIT 3",
            );
            let (_, schema, batches) = decode_frame(&full.frame);
            assert_eq!(
                schema
                    .fields()
                    .iter()
                    .map(|field| (field.name().as_str(), field.data_type()))
                    .collect::<Vec<_>>(),
                vec![("id", &DataType::Int64), (target_name, &DataType::Utf8)]
            );
            assert_eq!(rows(&batches), 3);
            let mut ordinal = 0;
            for batch in &batches {
                let ids = batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap();
                let values = batch
                    .column(1)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                for row in 0..batch.num_rows() {
                    let id = expected_ids[ordinal];
                    assert!(!ids.is_null(row));
                    assert_eq!(ids.value(row), id as i64);
                    let expected = region(id);
                    assert_eq!(values.is_null(row), expected.is_none());
                    if let Some(expected) = expected {
                        assert_eq!(values.value(row), expected);
                    }
                    ordinal += 1;
                }
            }
            let count = hosted.claim_function_query(
                ready_read::QUERY,
                &session,
                "SELECT COUNT(*) AS n FROM data",
            );
            let (_, _, batches) = decode_frame(&count.frame);
            assert_eq!(rows(&batches), 1);
            assert_eq!(
                batches[0]
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .value(0),
                expected_ids.len() as i64
            );
            if positions {
                let sum = hosted.claim_function_query(
                    ready_read::QUERY,
                    &session,
                    "SELECT COUNT(*) AS n, SUM(id) AS sum_id FROM data",
                );
                let (_, _, batches) = decode_frame(&sum.frame);
                assert_eq!(rows(&batches), 1);
                let values = &batches[0];
                assert_eq!(
                    values
                        .column(0)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap()
                        .value(0),
                    if applies { 507 } else { 514 }
                );
                assert_eq!(
                    values
                        .column(1)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap()
                        .value(0),
                    if applies { 65273 } else { 65792 }
                );
                let grouped = hosted.claim_function_query(
                    ready_read::QUERY, &session,
                    "SELECT id, COUNT(*) AS n FROM data WHERE id IN (1, 2, 3, 256) GROUP BY id ORDER BY id",
                );
                let (_, _, batches) = decode_frame(&grouped.frame);
                assert_eq!(rows(&batches), if applies { 2 } else { 4 });
                let actual = batches
                    .iter()
                    .flat_map(|batch| {
                        let ids = batch
                            .column(0)
                            .as_any()
                            .downcast_ref::<Int64Array>()
                            .unwrap();
                        let counts = batch
                            .column(1)
                            .as_any()
                            .downcast_ref::<Int64Array>()
                            .unwrap();
                        (0..batch.num_rows())
                            .map(|row| (ids.value(row), counts.value(row)))
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>();
                assert_eq!(
                    actual,
                    if applies {
                        vec![(1, 1), (2, 2)]
                    } else {
                        vec![(1, 2), (2, 2), (3, 2), (256, 2)]
                    },
                    "old5 position for later data1/seq7 is inapplicable; physical256 is deleted across batches"
                );
            }
        }
        if renamed {
            let old = hosted.submit_function_query(
                ready_read::QUERY,
                &session,
                "SELECT region FROM data",
            );
            let rejected = hosted.wait_terminal(&old);
            assert_eq!(state(&rejected), JobState::Failed, "{rejected:?}");
            assert_eq!(
                failure_code(&rejected).as_deref(),
                Some("queryPlanningFailed")
            );
            assert_eq!(reader_drops.load(Ordering::Acquire), 0);
            assert!(
                !aliases.lock().unwrap().captured,
                "refused old name cannot execute a row reader"
            );
        }
        enabled.store(true, Ordering::Release);
        let count = hosted.claim_function_query(
            ready_read::QUERY,
            &session,
            &format!("SELECT COUNT({target_name}) AS present FROM data"),
        );
        let (_, schema, batches) = decode_frame(&count.frame);
        assert_eq!(schema.field(0).name(), "present");
        assert_eq!(schema.field(0).data_type(), &DataType::Int64);
        assert_eq!(rows(&batches), 1);
        assert_eq!(
            batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            if applies { 381 } else { 384 }
        );
        assert!(
            fence_seen.load(Ordering::Acquire),
            "actual post-fence branch ran inside Job"
        );
        assert_eq!(reader_drops.load(Ordering::Acquire), 1);
        assert!(aliases.lock().unwrap().closed);
        let recorded = accounts.lock().unwrap();
        assert_eq!(
            recorded.len(),
            if positions {
                6
            } else if renamed {
                5
            } else {
                2
            },
            "all genuine ordinary bindings ran"
        );
        for (account, job, result_owner, task) in recorded.iter() {
            assert_eq!(account.reserved(), 0);
            assert!(!account.belongs_to(job));
            assert!(result_owner.upgrade().is_none());
            assert!(task.upgrade().is_none());
        }
        drop(recorded);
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

#[path = "iceberg_position_error_tests.rs"]
mod native_position_errors;

#[path = "iceberg_equality_read_tests.rs"]
mod equality_read_tests;

#[cfg(feature = "query")]
#[path = "iceberg_evolution_read_tests.rs"]
mod flat_evolution_read_tests;

#[cfg(feature = "query")]
#[path = "iceberg_identity_partition_tests.rs"]
mod identity_partition_read_tests;

#[cfg(feature = "query")]
#[path = "iceberg_combination_read_tests.rs"]
mod evolution_delete_combination_tests;

#[cfg(feature = "query")]
#[path = "iceberg_ordinary_read_tests.rs"]
mod ordinary_generated;

#[cfg(all(feature = "query", target_os = "macos"))]
#[path = "iceberg_spawned_rows_tests.rs"]
mod spawned_rows;

#[test]
#[ignore = "exports the existing two257-row ordinary writer to explicit create-new TMP root"]
fn export_ordinary_iceberg_rows_for_native_acceptance() {
    let source = ordinary_body(257);
    crate::host_query_tests::fixture_export::export(
        &source.root,
        "PRISENA_ICEBERG_ROWS_EXPORT_ROOT",
        "iceberg",
        &[
            "metadata/selected.json",
            "metadata/list.avro",
            "metadata/manifest.avro",
            "data/part-0.parquet",
            "data/part-1.parquet",
        ],
        json!({"selectedMetadata":"metadata/selected.json","snapshotId":99,"expectedRows":514,"expectedSumId":65792,"expectedCountRegion":384,"schema":["id","region"]}),
    ).unwrap();
}
