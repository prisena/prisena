//! Actual Host Job + original strict Delta source, finite physical mechanism only.
use super::*;
use datafusion::arrow::array::Array;
use futures_util::TryStreamExt;
use prisena_plugin_delta::logical_component_fixture::range_reader::{HeldRangeBatch, RangeError};
use prisena_plugin_sdk::local_table::TABLE_READ_QUANTUM;
use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::Write;

fn range_fixture(source: &Source) -> std::path::PathBuf {
    let root = source.root.join("range-fixture");
    std::fs::create_dir_all(root.join("_delta_log")).unwrap();
    let schema = Arc::new(Schema::new(vec![Field::new(
        "value",
        DataType::Int64,
        false,
    )]));
    let values = datafusion::arrow::array::Int64Array::from_iter_values(0..16_384);
    let batch = RecordBatch::try_new(schema.clone(), vec![Arc::new(values)]).unwrap();
    let properties = datafusion::parquet::file::properties::WriterProperties::builder()
        .set_max_row_group_row_count(Some(8_192))
        .set_dictionary_enabled(false)
        .set_encoding(datafusion::parquet::basic::Encoding::PLAIN)
        .set_compression(datafusion::parquet::basic::Compression::UNCOMPRESSED)
        .build();
    let mut payload = Vec::new();
    {
        let mut writer = datafusion::parquet::arrow::ArrowWriter::try_new(
            &mut payload,
            schema,
            Some(properties),
        )
        .unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
    }
    assert!(payload.len() > 2 * TABLE_READ_QUANTUM);
    std::fs::write(root.join("part.parquet"), &payload).unwrap();
    // Keep the helper's admitted row ceiling and verify the real writer
    // geometry still exercises chunk reads across the 64-KiB callback bound.
    {
        use datafusion::parquet::file::reader::{FileReader as _, SerializedFileReader};
        let generated =
            SerializedFileReader::new(std::fs::File::open(root.join("part.parquet")).unwrap())
                .unwrap();
        let metadata = generated.metadata();
        assert_eq!(metadata.file_metadata().num_rows(), 16_384);
        assert_eq!(metadata.num_row_groups(), 2);
        for group in metadata.row_groups() {
            assert_eq!(group.num_rows(), 8_192);
            assert!(group.column(0).compressed_size() > TABLE_READ_QUANTUM as i64);
        }
    }
    let schema = json!({"type":"struct","fields":[{"name":"value","type":"long","nullable":false,"metadata":{}}]}).to_string();
    let actions = [
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        json!({"metaData":{"id":"range-v0","format":{"provider":"parquet","options":{}},"schemaString":schema,"partitionColumns":[],"configuration":{}}}),
        json!({"add":{"path":"part.parquet","partitionValues":{},"size":payload.len(),"modificationTime":0,"dataChange":true}}),
    ];
    std::fs::write(
        root.join("_delta_log/00000000000000000000.json"),
        actions
            .iter()
            .map(|a| a.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
    root.canonicalize().unwrap()
}
fn range_table(source: &Source) -> (HostedPlugin, String, HeldFixtureOpen) {
    let root = range_fixture(source);
    let (adapter, inbox) = create_strict_fixture_probe(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &root,
    );
    let metadata_host = HostedPlugin::start_with_adapter("delta", move |_| adapter);
    let (session, _) = open_table(&metadata_host, &root, "physical-range-open", b"{}").unwrap();
    (metadata_host, session, inbox.take().unwrap())
}
// The SDK transports a bare RecordBatch through its single-slot queue. Keep
// the corresponding original helper owner until that exact batch is consumed.
// The ring covers the received batch before the consumer claims its owner,
// one queued batch, and one producer-side batch waiting for queue capacity.
// Once claimed, the consumer releases its batch/owner before receiving again.
const PENDING_BATCHES: usize = 3;
fn check_received_batch(batch: &RecordBatch, owner: &HeldRangeBatch, next: &mut u64) {
    assert!(Arc::ptr_eq(&batch.schema(), &owner.batch().schema()));
    assert_eq!(batch.num_columns(), 1);
    assert!(
        Arc::ptr_eq(batch.column(0), owner.batch().column(0)),
        "the received Arrow alias keeps its exact original helper owner"
    );
    assert_eq!(owner.first_physical_row(), *next);
    let values = batch
        .column(0)
        .as_any()
        .downcast_ref::<datafusion::arrow::array::Int64Array>()
        .unwrap();
    for i in 0..values.len() {
        assert_eq!(values.value(i), (*next + i as u64) as i64);
    }
    *next += batch.num_rows() as u64;
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum RangeMode {
    Positive,
    Change,
    Cancel,
    DropConsumer,
}
#[derive(Default)]
struct RangeSignal {
    ready: AtomicBool,
    proceed: AtomicBool,
    completed: AtomicBool,
    helper_armed: AtomicBool,
    helper_entered: AtomicBool,
    original_stop_returned: AtomicBool,
}
struct ProceedRange(Arc<RangeSignal>);
impl Drop for ProceedRange {
    fn drop(&mut self) {
        self.0.proceed.store(true, Ordering::Release);
    }
}
struct RangeAdapter {
    delegate: LocalAdapter,
    held: Mutex<Option<HeldFixtureOpen>>,
    mode: RangeMode,
    signal: Arc<RangeSignal>,
}
impl DefaultFormatAdapter for RangeAdapter {
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalLiveReadProfile> {
        self.delegate.local_live_read_profile(operation)
    }
    fn contribution(&self, p: &PlatformIdentity) -> AdapterContribution {
        self.delegate.contribution(p)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.delegate.execute(job, context)
    }
    fn release_session(&self, id: &str) {
        self.delegate.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.delegate.release_owner(owner);
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        let account = job.local_execution.as_ref().unwrap();
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        self.delegate.0.constructors.fetch_add(1, Ordering::AcqRel);
        {
            let mut o = self.delegate.0.observed.lock().unwrap();
            o.handles.push(account.clone());
            o.task = Some(Arc::downgrade(actual.task_context));
            o.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        let held = self
            .held
            .lock()
            .unwrap()
            .take()
            .expect("one original strict Session");
        let p = QueryPlanningOwner::admit(actual.task_context, 32 * 1024 * 1024).unwrap();
        // Explicit trusted finite setup/alias containers; no whole P/W bound.
        let setup = p.reserve(4 * 1024 * 1024).unwrap();
        let scope = held
            .range_scope(
                &actual,
                &job,
                context.clone(),
                p.clone(),
                QueryReadLimits {
                    metadata_bytes: 4 * 1024 * 1024,
                    data_bytes: 4 * 1024 * 1024,
                    total_bytes: 8 * 1024 * 1024,
                },
            )
            .unwrap();
        assert!(scope.prepare_metadata(usize::MAX).is_err());
        let q = QueryTableReads::read_storage_bytes(TABLE_READ_QUANTUM).unwrap() as u64;
        let bytes = scope
            .metadata_range(0, 0..TABLE_READ_QUANTUM as u64, q)
            .unwrap();
        assert_eq!(&bytes[..4], b"PAR1");
        let alias = bytes.clone();
        drop(bytes);
        assert_eq!(alias.len(), TABLE_READ_QUANTUM);
        drop(alias);
        let before = scope.snapshot();
        for (start, end, scratch) in [
            (3, 2, q),
            (0, 65537, q),
            (0, u64::MAX, q),
            (0, 65536, q - 1),
        ] {
            assert!(scope.metadata_range(0, start..end, scratch).is_err());
        }
        assert_eq!(
            scope.snapshot().metadata_delivered,
            before.metadata_delivered
        );
        assert_eq!(scope.snapshot().data_delivered, 0);
        let metadata = scope.prepare_metadata(0).unwrap();
        assert_eq!(metadata.schema().num_columns(), 1);
        assert_eq!(metadata.io_stats().column_chunk_requests, 0);
        assert_eq!(scope.snapshot().data_delivered, 0);
        assert!(metadata.reader(&[0], 256, Arc::new(|| Ok(()))).is_err());
        drop(metadata);
        if self.mode == RangeMode::Change {
            self.signal.ready.store(true, Ordering::Release);
            wait_flag(&self.signal.proceed);
            let error = scope.metadata_range(0, 0..4, q).unwrap_err();
            assert!(
                matches!(&error,RangeError::Source(e) if e.adapter_failure().is_some_and(|f| f.code=="sourceChanged")),
                "{error:?}"
            );
            drop(error);
            scope.request_close();
            drop(scope);
            drop(setup);
            drop(p);
            assert_eq!(actual.task_context.memory_pool().reserved(), 0);
            self.signal.completed.store(true, Ordering::Release);
            return Err(AdapterFailure::new("heldRangeNegativeComplete", "fixture"));
        }
        // Same Task/pool/options do not make a second independently admitted P
        // the original payment. The actual factory's W must reject it.
        let foreign_p = QueryPlanningOwner::admit(actual.task_context, 8 * 1024 * 1024).unwrap();
        let foreign_scope = held
            .range_scope(
                &actual,
                &job,
                context.clone(),
                foreign_p.clone(),
                QueryReadLimits {
                    metadata_bytes: 1024 * 1024,
                    data_bytes: 1024 * 1024,
                    total_bytes: 2 * 1024 * 1024,
                },
            )
            .unwrap();
        let pending: Arc<Mutex<VecDeque<HeldRangeBatch>>> =
            Arc::new(Mutex::new(VecDeque::with_capacity(PENDING_BATCHES)));
        let rows = pending.clone();
        let peak_pending = Arc::new(AtomicUsize::new(0));
        let factory_peak = peak_pending.clone();
        let original_stop = Arc::new(Mutex::new(None));
        let factory_stop = original_stop.clone();
        let factory_scope = scope.clone();
        let schema = Arc::new(Schema::new(vec![Field::new(
            "value",
            DataType::Int64,
            false,
        )]));
        let mode = self.mode;
        let signal = self.signal.clone();
        let source = funded_table_blocking_batch_source(
            schema,
            64 * 1024 * 1024,
            p.clone(),
            scope.reads(),
            move |batch, checkpoint, w| {
                let wrong = foreign_scope.prepare_execution(0, w.clone()).err().expect("independent P must refuse original W");
                assert!(matches!(wrong.into_interrupted(), Some(RangeError::Source(e)) if e.refusal() == Some(prisena_plugin_sdk::local_table::query_reads::TableReadRefusal::DifferentPlanningOwner)));
                let prepared = factory_scope.prepare_execution(0, w).map_err(|e| factory_scope.execution_error(e))?;
                let helper_signal = signal.clone();
                let before_checkpoint = Arc::new(move || {
                    if mode == RangeMode::DropConsumer && helper_signal.helper_armed.swap(false, Ordering::AcqRel) {
                        // This runs in Control::checkpoint, after the outer SDK
                        // producer checkpoint and after a real batch exists.
                        helper_signal.helper_entered.store(true, Ordering::Release);
                        wait_flag(&helper_signal.proceed);
                    }
                });
                let mut reader = prepared.reader_with_checkpoint_hook(&[0], batch.min(256), checkpoint, before_checkpoint).map_err(|e| factory_scope.execution_error(e))?;
                let rows = rows.clone();
                let peak = factory_peak.clone();
                let signal = signal.clone();
                let stopped = factory_stop.clone();
                let job_context = factory_scope.clone();
                Ok(Box::new(std::iter::from_fn(move || match reader.next() {
                    Some(Ok(owner)) => {
                        let batch = owner.batch().clone();
                        let first = owner.first_physical_row() == 0;
                        {
                            let mut pending = rows.lock().unwrap();
                            assert!(pending.len() < PENDING_BATCHES, "single-slot source must not create unbounded pending aliases");
                            pending.push_back(owner);
                            peak.fetch_max(pending.len(), Ordering::AcqRel);
                        }
                        if mode == RangeMode::DropConsumer && first {
                            signal.helper_armed.store(true, Ordering::Release);
                        }
                        if mode == RangeMode::Cancel && first {
                            // A genuine checked column and batch now exist on the
                            // original W. The real Host cancels this current Job.
                            signal.ready.store(true, Ordering::Release);
                            wait_flag(&signal.proceed);
                            let error = job_context.metadata_range(0, 0..4, q).unwrap_err();
                            return Some(Err(datafusion::error::DataFusionError::External(Box::new(error))));
                        }
                        Some(Ok(batch))
                    }
                    Some(Err(error)) => {
                        let error = job_context.execution_error(error);
                        if mode == RangeMode::DropConsumer {
                            let datafusion::error::DataFusionError::Shared(original) = &error else { panic!("the genuine helper checkpoint must return its original SDK Shared cause"); };
                            // This additional alias is of that exact original,
                            // already funded SDK cause, not a reconstructed one.
                            *stopped.lock().unwrap() = Some(datafusion::error::DataFusionError::Shared(original.clone()));
                            signal.original_stop_returned.store(true, Ordering::Release);
                        }
                        Some(Err(error))
                    }
                    None => {
                        assert!(reader.is_complete(), "real checked physical EOF");
                        assert!(reader.io_stats().column_chunk_requests >= 4, "two chunks each cross the 64-KiB callback boundary");
                        None
                    }
                })))
            },
        )
        .unwrap();
        let mut next = 0u64;
        let mut received_batches = 0usize;
        let mut last = None;
        let mut raw = None;
        let mut stream = Some(source.execute(actual.task_context.clone()));
        loop {
            match actual.runtime.block_on(stream.as_mut().unwrap().try_next()) {
                Ok(Some(batch)) => {
                    let owner = pending
                        .lock()
                        .unwrap()
                        .pop_front()
                        .expect("producer registers each exact owner before delivery");
                    check_received_batch(&batch, &owner, &mut next);
                    received_batches += 1;
                    let keep_last = self.mode == RangeMode::DropConsumer || next == 16_384;
                    if keep_last {
                        assert!(last.is_none());
                        raw = Some(batch.column(0).clone());
                        drop(batch);
                        last = Some(owner);
                    } else {
                        // Release the delivered Arrow alias before its exact
                        // owner. Queued/prefetched aliases remain in pending.
                        drop(batch);
                        drop(owner);
                    }
                    if self.mode == RangeMode::DropConsumer {
                        wait_flag(&self.signal.helper_entered);
                        drop(stream.take()); // WHILE genuine helper checkpoint waits.
                        self.signal.proceed.store(true, Ordering::Release);
                        wait_flag(&self.signal.original_stop_returned);
                        break;
                    }
                }
                Ok(None) => {
                    assert_eq!(self.mode, RangeMode::Positive);
                    assert_eq!(next, 16_384);
                    assert_eq!(received_batches, 64);
                    break;
                }
                Err(error) => {
                    assert_eq!(self.mode, RangeMode::Cancel, "{error:?}");
                    assert!(context.is_cancelled());
                    drop(error);
                    break;
                }
            }
        }
        drop(stream);
        actual
            .runtime
            .block_on(source.drain.close_and_wait())
            .unwrap();
        if self.mode == RangeMode::DropConsumer {
            assert!(self.signal.helper_entered.load(Ordering::Acquire));
            assert!(self.signal.original_stop_returned.load(Ordering::Acquire));
        }
        let final_reads = if self.mode == RangeMode::Cancel {
            assert!(
                actual.runtime.block_on(scope.finish()).is_err(),
                "cancel cannot mint a successful final fence"
            );
            scope.snapshot()
        } else {
            actual.runtime.block_on(scope.finish()).unwrap()
        };
        assert!(final_reads.metadata_delivered > 65536 && final_reads.data_delivered > 65536);
        if self.mode == RangeMode::Positive {
            assert!(final_reads.data_delivered > 2 * 65536);
        }
        if self.mode == RangeMode::Cancel {
            // This genuine first batch was registered before Host cancellation
            // refused delivery. Drain has now dropped its unsent Arrow clone.
            let owner = pending
                .lock()
                .unwrap()
                .pop_front()
                .expect("canceled producer's original first batch");
            check_received_batch(owner.batch(), &owner, &mut next);
            raw = Some(owner.batch().column(0).clone());
            last = Some(owner);
        }
        assert!(
            pending.lock().unwrap().is_empty(),
            "no unconsumed naked aliases or owners remain after actual producer drain"
        );
        let pending_peak = peak_pending.load(Ordering::Acquire);
        assert!((1..=PENDING_BATCHES).contains(&pending_peak));
        eprintln!(
            "[held-range-bounded] mode={:?} rows={next} received_batches={received_batches} peak_pending={pending_peak}",
            self.mode
        );
        let last = last.expect("only the final observed batch remains for last-alias testing");
        let raw = raw.expect("the retained raw alias remains paired with its owner");
        drop(pending);
        drop(source);
        drop(peak_pending);
        // Move only the already-funded SDK error out; free observer storage
        // while its finite setup payment is still present.
        let stopped_error = original_stop.lock().unwrap().take();
        drop(original_stop);
        drop(scope);
        drop(setup);
        drop(p);
        drop(foreign_p);
        assert!(
            actual.task_context.memory_pool().reserved() >= 64 * 1024 * 1024,
            "last RangeBatchLease retains original W/P after producer stop and source cleanup"
        );
        drop(raw);
        drop(last);
        if self.mode == RangeMode::DropConsumer {
            assert!(
                actual.task_context.memory_pool().reserved() >= 64 * 1024 * 1024,
                "original SDK Shared error independently retains its original W/P after the last batch lease"
            );
            assert!(stopped_error.is_some());
        } else {
            assert!(stopped_error.is_none());
        }
        drop(stopped_error);
        assert_eq!(actual.task_context.memory_pool().reserved(), 0);
        self.signal.completed.store(true, Ordering::Release);
        Err(AdapterFailure::new("heldRangePositiveComplete", "fixture"))
    }
}
fn run_range(mode: RangeMode) {
    let source = Source::new();
    let (metadata_host, metadata_session, held) = range_table(&source);
    let path = source.root.join("range-fixture/part.parquet");
    assert_eq!(source_descriptor_count::<8>(&path), 1);
    let signal = Arc::new(RangeSignal::default());
    let _proceed = ProceedRange(signal.clone());
    let mut probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
    Arc::get_mut(&mut probe)
        .unwrap()
        .profile
        .execution
        .batch_size = 256;
    let adapter = Arc::new(RangeAdapter {
        delegate: LocalAdapter(probe.clone()),
        held: Mutex::new(Some(held.clone())),
        mode,
        signal: signal.clone(),
    });
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), adapter.clone(), None).unwrap();
    let hosted = HostedPlugin::serve(
        "parquet",
        "prisena.format.parquet.v1".into(),
        assembly,
        None,
    );
    let _unblock = Unblock(probe.clone());
    let session = open(&hosted, &source);
    let job = submit_local(&hosted, &session);
    if matches!(mode, RangeMode::Change | RangeMode::Cancel) {
        wait_flag(&signal.ready);
        if mode == RangeMode::Change {
            OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap()
                .write_all(b"\0")
                .unwrap();
        } else {
            hosted.workbench.cancel_job(&job).unwrap();
        }
        signal.proceed.store(true, Ordering::Release);
    }
    let terminal = hosted.wait_terminal(&job);
    assert!(
        matches!(state(&terminal), JobState::Failed | JobState::Canceled),
        "{terminal:?}"
    );
    assert!(signal.completed.load(Ordering::Acquire));
    assert_zero(&probe);
    assert!(hosted.connection.is_live());
    assert!(
        metadata_host
            .workbench
            .release_session_reference(&metadata_session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    assert!(adapter.held.lock().unwrap().is_none());
    assert_eq!(
        source_descriptor_count::<8>(&path),
        1,
        "opaque source owner remains after live File release"
    );
    drop(held);
    wait_source_closed(&path);
    assert!(hosted.connection.is_live());
}
#[test]
fn actual_held_ranges_route_original_p_w_and_preserve_rows_and_last_lease() {
    run_range(RangeMode::Positive);
}
#[test]
fn actual_held_ranges_refuse_changed_source() {
    run_range(RangeMode::Change);
}
#[test]
fn actual_held_ranges_stop_on_current_job_cancel() {
    run_range(RangeMode::Cancel);
}

#[test]
fn actual_held_ranges_consumer_drop_joins_before_final_fence_and_last_lease() {
    run_range(RangeMode::DropConsumer);
}

#[path = "joined_input_funding_tests.rs"]
mod joined_input_funding_tests;
