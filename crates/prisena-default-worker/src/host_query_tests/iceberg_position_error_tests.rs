//! Actual malformed Parquet -> NativeReader -> official position parser.
//! The following bodies are writer inputs, never substituted reader batches.
use super::*;
use datafusion::error::DataFusionError;
use prisena_plugin_iceberg::row_runtime::inline_read::ProjectedBatchProbe;
use prisena_plugin_iceberg::row_runtime::reader::{NativeReader, PositionParserErrorKind};
use prisena_plugin_sdk::blocking_source::funded_task_table_blocking_batch_source;
use prisena_plugin_sdk::query_funding::PlanningLease;

#[derive(Clone, Copy, Debug)]
enum PositionBody {
    NullPath,
    NullPosition,
    NegativePosition,
    UnboundPath,
}
fn position_body_fixture(mode: PositionBody) -> CompleteSource {
    let mut fixture = fixture(257);
    let data_bytes = std::fs::read(fixture.root.join("data/part-0.parquet")).unwrap();
    let (paths, positions) = match mode {
        PositionBody::NullPath => (
            vec![Some("data/part-0.parquet"), None],
            vec![Some(1), Some(2)],
        ),
        PositionBody::NullPosition => (vec![Some("data/part-0.parquet"); 2], vec![Some(1), None]),
        PositionBody::NegativePosition => (
            vec![Some("data/part-0.parquet"); 2],
            vec![Some(1), Some(-1)],
        ),
        // The official parser may index paths irrelevant to this selected task.
        // Such opaque values grant no native source read; they are not forged
        // into an error or used to open an undeclared data member.
        PositionBody::UnboundPath => (
            vec![Some("data/not-admitted.parquet"); 2],
            vec![Some(0), Some(256)],
        ),
    };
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
    let body = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(StringArray::from(paths)),
            Arc::new(Int64Array::from(positions)),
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
    writer.write(&body).unwrap();
    writer.close().unwrap();
    prisena_plugin_iceberg::capture_probe::add_position_delete_row_fixture(
        &fixture.root,
        &data_bytes,
        257,
        [(&bytes, 2), (&bytes, 2)],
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
    assert!(!fixture.root.join("data/not-admitted.parquet").exists());
    fixture
}
struct ProviderSlot {
    provider: Mutex<Option<PaidProvider>>,
    _payment: PlanningLease,
}
// Test-owned shell only; the error/cause inside remains the real original
// SDK/native/parser error. Each alias extends that same Arc, never a fake cause.
struct ErrorAlias {
    error: DataFusionError,
    _shell: PlanningLease,
}
fn arc_bytes<T>() -> usize {
    std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
        .extend(std::alloc::Layout::new::<T>())
        .unwrap()
        .0
        .pad_to_align()
        .size()
}
#[test]
fn actual_native_position_null_and_negative_errors_keep_physical_schema_p_and_original_w_until_last_alias_then_same_host_recovers()
 {
    let fixtures = [
        PositionBody::NullPath,
        PositionBody::NullPosition,
        PositionBody::NegativePosition,
        PositionBody::UnboundPath,
    ]
    .map(position_body_fixture);
    let selected = Arc::new(AtomicUsize::new(0));
    let mode = selected.clone();
    let finished = Arc::new(AtomicUsize::new(0));
    let completed = finished.clone();
    let accounts = Arc::new(Mutex::new(Vec::new()));
    let account_records = accounts.clone();
    let drops = Arc::new(AtomicUsize::new(0));
    let reader_drops = drops.clone();
    let published = Arc::new(AtomicUsize::new(0));
    let rows_seen = published.clone();
    // These observation Arcs/callback are caller-owned before Open. Only the
    // existing independent atomic enters ReaderOwner; no alias/callback cycle.
    let probe = ProjectedBatchProbe {
        on_batch: Arc::new(move |batch| {
            rows_seen.fetch_add(batch.num_rows(), Ordering::AcqRel);
        }),
        reader_drops,
    };
    let read: ReadCallback = Arc::new(move |job, context, actual, held| {
        let index = mode.load(Ordering::Acquire);
        let invalid = index < 3;
        account_records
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
        // Independent test shell/control prior payments, not source budget
        // padding. The actual native/schema/parser receipts remain unchanged.
        let slot_payment = p.reserve(arc_bytes::<ProviderSlot>() + 64).unwrap();
        let alias_payment = p.reserve(arc_bytes::<ErrorAlias>()).unwrap();
        let slot = Arc::new(ProviderSlot {
            provider: Mutex::new(Some(provider)),
            _payment: slot_payment,
        });
        drop(slot.provider.lock().unwrap());
        let factory_source = source.clone();
        let actual_probe = probe.clone();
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
                    .probe_projected_batches(expected.clone(), rows, actual_probe.clone())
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
        if invalid {
            let error = actual.runtime.block_on(stream.next()).unwrap().unwrap_err();
            assert!(
                actual.runtime.block_on(stream.next()).is_none(),
                "only the real first parser failure is returned"
            );
            let alias = Arc::new(ErrorAlias {
                error,
                _shell: alias_payment,
            });
            let last = alias.clone();
            let addresses = {
                let original = NativeReader::probe_position_error(&alias.error).expect(
                    "actual NativeReader PositionPayment<ReaderOwner>/DeleteStreamOwner chain",
                );
                assert_eq!(original.kind(), PositionParserErrorKind::DataInvalid);
                assert!(!original.retryable());
                assert_eq!(original.raw_schema_field_count(), 2);
                assert_eq!(original.raw_schema_name(0), Some("file_path"));
                assert_eq!(original.raw_schema_name(1), Some("pos"));
                assert_eq!(original.raw_schema_id(0), Some("2147483546"));
                assert_eq!(original.raw_schema_id(1), Some("2147483545"));
                if index < 2 {
                    assert_eq!(original.message(), "null values in delete file");
                } else {
                    assert_eq!(
                        original.message(),
                        "negative position in delete file data/part-0.parquet: -1"
                    );
                }
                let counts = original.paid_owner_counts();
                assert!(counts.0 > 0 && counts.1 > 0);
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
            let final_error = actual.runtime.block_on(source.finish()).unwrap_err();
            let RangeError::Source(original) = &final_error else {
                panic!("actual failed producer must retain a refused final fence: {final_error:?}");
            };
            assert_eq!(
                original.refusal(),
                Some(prisena_plugin_sdk::local_table::query_reads::TableReadRefusal::Accounting)
            );
            assert!(source.snapshot().accounting_incomplete);
            assert!(
                source.snapshot().metadata_delivered > 0 && source.snapshot().data_delivered > 0
            );
            drop(final_error);
            drop(funded);
            drop(schemas);
            drop(source);
            assert_eq!(probe.reader_drops.load(Ordering::Acquire), 0);
            assert!(actual.task_context.memory_pool().reserved() > 0);
            drop(alias);
            let original = NativeReader::probe_position_error(&last.error).unwrap();
            assert_eq!(
                (
                    original.original_address(),
                    original.schema_payment_address(),
                    original.raw_schema_address()
                ),
                addresses
            );
            assert!(
                original.paid_owner_counts().1 > 0,
                "actual physical schema P still lives after source/stream teardown"
            );
            assert_eq!(probe.reader_drops.load(Ordering::Acquire), 0);
            drop(last);
            assert_eq!(
                probe.reader_drops.load(Ordering::Acquire),
                1,
                "the last actual error alias releases its original reader/schema/W chain"
            );
        } else {
            // Same Host after all malformed sources closed. Unknown path values
            // are a valid ignored index entry, not a new source or a fabricated
            // parser refusal. Both real data files remain unchanged/decoded.
            drop(alias_payment);
            let (mut rows, mut sum) = (0, 0i64);
            actual.runtime.block_on(async {
                while let Some(batch) = stream.next().await {
                    let batch = batch.unwrap();
                    rows += batch.num_rows();
                    let ids = batch
                        .column(0)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap();
                    sum += ids.values().iter().sum::<i64>();
                }
            });
            assert_eq!((rows, sum), (514, 65792));
            drop(stream);
            actual
                .runtime
                .block_on(funded.drain.close_and_wait())
                .unwrap();
            let final_source = actual.runtime.block_on(source.finish()).unwrap();
            assert!(!final_source.accounting_incomplete);
            assert!(final_source.metadata_delivered > 0 && final_source.data_delivered > 0);
            drop(funded);
            drop(schemas);
            drop(source);
            assert_eq!(probe.reader_drops.load(Ordering::Acquire), 1);
        }
        drop(p);
        assert_eq!(actual.task_context.memory_pool().reserved(), 0);
        completed.fetch_add(1, Ordering::AcqRel);
        Err(AdapterFailure::new(
            "icebergPositionBodyLifetimeComplete",
            "mechanism-only",
        ))
    });
    let query: QueryCallback =
        Arc::new(|_, _, _| Err(AdapterFailure::new("unexpectedQuery", "probe")));
    let (hosted, capture, admission) = start_ready(read, query);
    for (index, fixture) in fixtures.iter().enumerate() {
        selected.store(index, Ordering::Release);
        drops.store(0, Ordering::Release);
        published.store(0, Ordering::Release);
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
            Some("icebergPositionBodyLifetimeComplete")
        );
        assert!(terminal.result.is_none());
        assert_eq!(finished.load(Ordering::Acquire), index + 1);
        assert_eq!(drops.load(Ordering::Acquire), 1);
        assert_eq!(
            published.load(Ordering::Acquire),
            if index < 3 { 0 } else { 514 }
        );
        let usage = accounts.lock().unwrap()[index].usage();
        assert_eq!(
            (usage.reserved, usage.registrations, usage.fault),
            (0, 0, false)
        );
        let lease = capture.take_lease().unwrap();
        let (sent, received) = std::sync::mpsc::sync_channel(1);
        capture.after_next_release(move || sent.send(()).unwrap());
        hosted
            .workbench
            .release_session_reference(&session, SessionReferenceKind::File)
            .unwrap();
        received.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(
            fixture.descriptors() > 0,
            "held original Snapshot still owns its declared inputs"
        );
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
