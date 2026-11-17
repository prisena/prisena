//! Mechanism-only local engine probes through real Host Jobs/TableRoot capture.
//! The four-byte source is a synthetic reader, not a Delta/Iceberg provider.
use super::*;
use crate::catalog::{CatalogError, CatalogErrorCode};
use datafusion::arrow::array::{ArrayRef, UInt8Array};
use datafusion::arrow::buffer::{Buffer, ScalarBuffer};
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::catalog::streaming::StreamingTable;
use datafusion::execution::TaskContext;
use datafusion::execution::memory_pool::{MemoryConsumer, MemoryReservation};
use datafusion::physical_plan::streaming::PartitionStream;
use datafusion::physical_plan::{SendableRecordBatchStream, collect};
use prisena_format_plugin_contract::PlatformIdentity;
use prisena_format_worker_runtime::{LocalExecutionHandle, LocalExecutionResourceProfile};
use prisena_plugin_sdk::adapter::{
    LocalExecutionOptions, LocalLiveReadContext, LocalLiveReadProfile,
};
use prisena_plugin_sdk::blocking_source::{
    BlockingBatchSource, SourceDrain, funded_table_blocking_batch_source,
};
use prisena_plugin_sdk::document_support::{RowsWindow, encode_rows_frame};
use prisena_plugin_sdk::query_funding::{QueryWorkingOwner, WorkingLease};
use std::alloc::Layout;
use std::sync::Weak;

const W: usize = P;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Rows,
    Join,
    Transaction,
    BindError,
    BindPanic,
    PlanningError,
    Cancel,
    FinalMutation,
    LeakZero,
    LeakBytes,
    LeakValue,
    LeakError,
    Overgrow,
}
#[derive(Default)]
struct Observed {
    handles: Vec<LocalExecutionHandle>,
    task: Option<Weak<TaskContext>>,
    pool: Option<Weak<dyn MemoryPool>>,
    escaped_zero: Option<MemoryReservation>,
    escaped_value: Option<RecordBatch>,
    escaped_bytes: Option<Bytes>,
    escaped_error: Option<datafusion::error::DataFusionError>,
    metadata: u64,
    data: u64,
}
struct LocalProbe {
    base: Probe,
    mode: Mode,
    profile: LocalLiveReadProfile,
    queued: bool,
    calls: AtomicUsize,
    constructors: AtomicUsize,
    factories: AtomicUsize,
    stops: AtomicUsize,
    finals: AtomicUsize,
    callback_ready: AtomicBool,
    cleaned: AtomicBool,
    async_cleaned: AtomicBool,
    observed: Mutex<Observed>,
}
fn arc_bytes<T>() -> usize {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .unwrap()
        .0
        .pad_to_align()
        .size()
}
fn wait_flag(flag: &AtomicBool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !flag.load(Ordering::Acquire) {
        assert!(
            Instant::now() < until,
            "actual local task did not reach its checkpoint"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
struct Unblock(Arc<LocalProbe>);
impl Drop for Unblock {
    fn drop(&mut self) {
        release(&self.0.base);
    }
}
struct Stop {
    reads: QueryTableReads,
    drain: SourceDrain,
    probe: Arc<LocalProbe>,
    _lease: PlanningLease,
}
impl Drop for Stop {
    fn drop(&mut self) {
        self.reads.request_close();
        let _ = self.drain.request_close();
        self.probe.stops.fetch_add(1, Ordering::AcqRel);
    }
}
struct RowBytes {
    bytes: Bytes,
    _lease: WorkingLease,
}
impl AsRef<[u8]> for RowBytes {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
struct FixtureFailure {
    _lease: WorkingLease,
}
impl std::fmt::Debug for FixtureFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FixtureFailure")
    }
}
impl std::fmt::Display for FixtureFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("synthetic held source failure")
    }
}
impl std::error::Error for FixtureFailure {}
struct Factory {
    session: Arc<CoveredSession<NativeSession>>,
    reads: QueryTableReads,
    current: JobExecutionContext,
    probe: Arc<LocalProbe>,
    schema: SchemaRef,
    _lease: PlanningLease,
}
impl Factory {
    fn rows(
        &self,
        working: QueryWorkingOwner,
    ) -> datafusion::error::Result<prisena_plugin_sdk::blocking_source::BlockingBatches> {
        self.probe.factories.fetch_add(1, Ordering::AcqRel);
        let execution = self.reads.execution(working.clone()).unwrap();
        let bytes = execution
            .read_member(
                &self.session.input,
                self.session.member,
                0..4,
                TableReadClass::Data,
                usize::MAX,
                &self.current,
            )
            .map_err(|_| {
                datafusion::error::DataFusionError::Execution(
                    "actual held data read refused".into(),
                )
            })?;
        assert_eq!(&bytes[..], b"held");
        if self.probe.mode == Mode::LeakError {
            let lease = working
                .reserve(std::mem::size_of::<FixtureFailure>())
                .unwrap();
            return Err(datafusion::error::DataFusionError::External(Box::new(
                FixtureFailure { _lease: lease },
            )));
        }
        // The actual raw byte buffer already owns its W lease. Prepay the
        // synthetic Arrow owner/controls before wrapping it, and retain this
        // lease in Arrow's backing Bytes through every array/batch alias.
        let arrow_control = arc_bytes::<([usize; 6], Mutex<Option<Arc<dyn MemoryPool>>>)>();
        let bytes_owner = Layout::new::<AtomicUsize>()
            .extend(Layout::new::<RowBytes>())
            .unwrap()
            .0
            .pad_to_align()
            .size();
        let lease = working
            .reserve(
                bytes_owner
                    + 2 * arrow_control
                    + arc_bytes::<Bytes>()
                    + 2 * arc_bytes::<UInt8Array>()
                    + std::mem::size_of::<ArrayRef>()
                    + std::mem::size_of::<std::iter::Once<datafusion::error::Result<RecordBatch>>>(
                    ),
            )
            .unwrap();
        let owned = Bytes::from_owner(RowBytes {
            bytes,
            _lease: lease,
        });
        let array: ArrayRef = Arc::new(UInt8Array::new(
            ScalarBuffer::new(Buffer::from(owned), 0, 4),
            None,
        ));
        let batch = RecordBatch::try_new(self.schema.clone(), vec![array])?;
        Ok(Box::new(std::iter::once(Ok(batch))))
    }
}
struct ActualPartition {
    schema: SchemaRef,
    source: BlockingBatchSource,
    task_address: usize,
    pool: Weak<dyn MemoryPool>,
    _lease: PlanningLease,
}
impl std::fmt::Debug for ActualPartition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ActualLocalPartition")
    }
}
impl PartitionStream for ActualPartition {
    fn schema(&self) -> &SchemaRef {
        &self.schema
    }
    fn execute(&self, task: Arc<TaskContext>) -> SendableRecordBatchStream {
        assert_eq!(Arc::as_ptr(&task) as usize, self.task_address);
        assert!(Weak::ptr_eq(
            &self.pool,
            &Arc::downgrade(task.memory_pool())
        ));
        self.source.execute(task)
    }
}
struct TaskCleanup {
    probe: Arc<LocalProbe>,
    asynchronous: bool,
}
impl Drop for TaskCleanup {
    fn drop(&mut self) {
        if self.asynchronous {
            self.probe.async_cleaned.store(true, Ordering::Release);
        } else {
            self.probe.cleaned.store(true, Ordering::Release);
        }
    }
}
struct PendingTask {
    session: Arc<CoveredSession<NativeSession>>,
    _lease: PlanningLease,
    activity: TableActivity,
    // Observe only after actual source/Session/lease/activity fields are gone.
    cleanup: TaskCleanup,
}
impl PendingTask {
    fn run(self) {
        self.cleanup
            .probe
            .base
            .activity_started
            .store(true, Ordering::Release);
        self.cleanup
            .probe
            .callback_ready
            .store(true, Ordering::Release);
        let mut release = self.cleanup.probe.base.release.0.lock().unwrap();
        while !*release {
            release = self.cleanup.probe.base.release.1.wait(release).unwrap();
        }
    }
}
struct LocalAdapter(Arc<LocalProbe>);
impl DefaultFormatAdapter for LocalAdapter {
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalLiveReadProfile> {
        self.0.calls.fetch_add(1, Ordering::AcqRel);
        (operation == "parquet.preview.v1").then_some(self.0.profile)
    }
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        self.0.base.contribution(platform)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        assert_eq!(job.operation_key, "parquet.open.v1");
        self.0.base.execute(job, context)
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        let probe = &self.0;
        let account = job.local_execution.as_ref().unwrap().clone();
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        assert!(
            job.query_memory.is_none()
                && job.query_resources.is_none()
                && job.query_settings.is_none()
        );
        assert!(context.evidence_writer().is_none());
        assert_eq!(
            actual.task_context.memory_pool().name(),
            "LocalLiveReadMemoryPool"
        );
        assert!(
            !actual
                .task_context
                .runtime_env()
                .disk_manager
                .tmp_files_enabled()
        );
        assert_eq!(
            actual.task_context.session_config().batch_size(),
            probe.profile.execution.batch_size
        );
        assert_eq!(
            actual.task_context.session_config().target_partitions(),
            probe.profile.execution.target_partitions
        );
        assert_eq!(
            actual
                .task_context
                .session_config()
                .enforce_batch_size_in_joins(),
            probe.profile.execution.enforce_batch_size_in_joins
        );
        assert_eq!(
            actual.runtime.metrics().num_workers(),
            probe.profile.execution.executor_threads as usize
        );
        if let Ok(current) = tokio::runtime::Handle::try_current() {
            assert_ne!(
                current.id(),
                actual.runtime.handle().id(),
                "callback is outside the new runtime's block_on"
            );
        }
        let planning = QueryPlanningOwner::admit(actual.task_context, P)
            .map_err(|_| AdapterFailure::new("localMemoryExhausted", "planning"))?;
        probe.constructors.fetch_add(1, Ordering::AcqRel);
        {
            let mut observed = probe.observed.lock().unwrap();
            observed.handles.push(account.clone());
            observed.task = Some(Arc::downgrade(actual.task_context));
            observed.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        if probe.mode == Mode::Transaction {
            // Isolated bridge rollback probe. Both genuine reservations charge
            // the one real Job handle; the second temporary inner pool is only
            // this negative transaction test, never a provider/context source.
            let first = MemoryConsumer::new("local-original-pool")
                .register(actual.task_context.memory_pool());
            first
                .try_grow(probe.profile.resources.memory_bytes() as usize - P - 1)
                .unwrap();
            let inner: Arc<dyn MemoryPool> =
                Arc::new(datafusion::execution::memory_pool::GreedyMemoryPool::new(
                    probe.profile.resources.memory_bytes() as usize,
                ));
            let bridge: Arc<dyn MemoryPool> = Arc::new(
                crate::query_memory::QueryMemoryPool::for_local(inner.clone(), account.clone()),
            );
            let second = MemoryConsumer::new("local-rollback-probe").register(&bridge);
            assert!(second.try_grow(2).is_err());
            assert_eq!(
                inner.reserved(),
                0,
                "local-first success was rolled back on original account refusal"
            );
            assert_eq!(
                account.usage().reserved,
                probe.profile.resources.memory_bytes() - 1
            );
            let before = account.usage();
            assert!(
                first.try_grow(2).is_err(),
                "original inner pool refuses its own exhausted capacity"
            );
            assert_eq!(account.usage(), before);
            drop(second);
            drop(bridge);
            drop(inner);
            drop(first);
            drop(planning);
            return Err(AdapterFailure::new(
                "localTransactionProbeFinished",
                "probe",
            ));
        }
        let session = probe.base.sessions.owned(
            job.session_id.as_deref().unwrap(),
            job.owner.window_id.as_deref(),
            "local-probe",
        )?;
        let reads = QueryTableReads::new(
            &session.input,
            planning.clone(),
            actual.task_context,
            QueryReadLimits {
                metadata_bytes: 4,
                data_bytes: 16,
                total_bytes: 20,
            },
        )
        .unwrap();
        reads.verify_required(&session.input, &context).unwrap();
        let metadata = reads
            .planning()
            .read_member(
                &session.input,
                session.member,
                0..4,
                TableReadClass::Metadata,
                usize::MAX,
                &context,
            )
            .unwrap();
        assert_eq!(&metadata[..], b"held");
        if probe.mode == Mode::LeakBytes {
            probe.observed.lock().unwrap().escaped_bytes = Some(metadata.clone());
        }
        drop(metadata);
        // This finite schema fixture is paid before its named allocations. It
        // is not an inventory/admission claim for arbitrary provider schemas.
        let _schema = planning
            .reserve(
                arc_bytes::<Schema>()
                    + arc_bytes::<Field>()
                    + 4
                    + 3 * std::mem::size_of::<Arc<Field>>()
                    + 2 * std::mem::size_of::<Field>(),
            )
            .unwrap();
        let schema = Arc::new(Schema::new(vec![Field::new(
            "byte",
            DataType::UInt8,
            false,
        )]));
        let lease = planning.reserve(arc_bytes::<Factory>()).unwrap();
        let factory = Arc::new(Factory {
            session: session.clone(),
            reads: reads.clone(),
            current: context.clone(),
            probe: probe.clone(),
            schema: schema.clone(),
            _lease: lease,
        });
        let source = funded_table_blocking_batch_source(
            schema.clone(),
            W,
            planning.clone(),
            reads.clone(),
            move |batch, checkpoint, working| {
                checkpoint()?;
                assert!(batch >= 4);
                factory.rows(working)
            },
        )
        .unwrap();
        let stop = Stop {
            reads: reads.clone(),
            drain: source.drain.clone(),
            probe: probe.clone(),
            _lease: planning.reserve(std::mem::size_of::<Stop>()).unwrap(),
        };
        let partition: Arc<dyn PartitionStream> = Arc::new(ActualPartition {
            schema: schema.clone(),
            source,
            task_address: Arc::as_ptr(actual.task_context) as usize,
            pool: Arc::downgrade(actual.task_context.memory_pool()),
            _lease: planning.reserve(arc_bytes::<ActualPartition>()).unwrap(),
        });
        let _table = planning
            .reserve(
                arc_bytes::<StreamingTable>() + 2 * std::mem::size_of::<Arc<dyn PartitionStream>>(),
            )
            .unwrap();
        actual
            .session
            .register_table(
                "data",
                Arc::new(StreamingTable::try_new(schema, vec![partition]).unwrap()),
            )
            .unwrap();
        if matches!(
            probe.mode,
            Mode::BindError | Mode::BindPanic | Mode::PlanningError | Mode::Cancel
        ) {
            if probe.queued {
                let (occupied, ready) = mpsc::sync_channel(1);
                let release = probe.base.release.clone();
                drop(actual.runtime.spawn_blocking(move || {
                    occupied.send(()).unwrap();
                    let mut finished = release.0.lock().unwrap();
                    while !*finished {
                        finished = release.1.wait(finished).unwrap();
                    }
                }));
                ready.recv_timeout(Duration::from_secs(10)).unwrap();
            }
            let async_task = PendingTask {
                session: session.clone(),
                _lease: planning
                    .reserve(std::mem::size_of::<PendingTask>())
                    .unwrap(),
                activity: reads.register_activity().unwrap(),
                cleanup: TaskCleanup {
                    probe: probe.clone(),
                    asynchronous: true,
                },
            };
            drop(actual.runtime.spawn(async move {
                let _task = async_task;
                std::future::pending::<()>().await;
            }));
            let running = PendingTask {
                session: session.clone(),
                _lease: planning
                    .reserve(std::mem::size_of::<PendingTask>())
                    .unwrap(),
                activity: reads.register_activity().unwrap(),
                cleanup: TaskCleanup {
                    probe: probe.clone(),
                    asynchronous: false,
                },
            };
            drop(actual.runtime.spawn_blocking(move || running.run()));
            if probe.queued {
                assert!(!probe.base.activity_started.load(Ordering::Acquire));
                probe.callback_ready.store(true, Ordering::Release);
            } else {
                wait_flag(&probe.callback_ready);
            }
            match probe.mode {
                Mode::BindError => return Err(AdapterFailure::new("bindingFailed", "metadata")),
                Mode::BindPanic => panic!("local binding panic with actual pending work"),
                Mode::PlanningError => {
                    assert!(
                        actual
                            .runtime
                            .block_on(actual.session.sql("SELECT missing_column FROM data"))
                            .is_err()
                    );
                    return Err(AdapterFailure::new("localPlanningFailed", "sql"));
                }
                Mode::Cancel => {
                    actual.runtime.block_on(context.cancelled());
                    return context.check_cancelled().map(|_| unreachable!());
                }
                _ => unreachable!(),
            }
        }
        if probe.mode == Mode::Overgrow {
            let reservation = MemoryConsumer::new("actual-local-overrun")
                .register(actual.task_context.memory_pool());
            reservation.grow(probe.profile.resources.memory_bytes() as usize + 1);
            assert!(account.usage().fault && account.usage().overcommitted);
            assert_eq!(
                actual.task_context.memory_pool().reserved() as u64,
                account.usage().reserved
            );
            assert!(reservation.size() > probe.profile.resources.memory_bytes() as usize);
            return Err(AdapterFailure::new("localOverrunProbe", "memory"));
        }
        let sql = if probe.mode == Mode::Join {
            "SELECT COUNT(*) AS n FROM data a JOIN data b ON a.byte=b.byte"
        } else {
            "SELECT byte FROM data"
        };
        let collected = actual.runtime.block_on(async {
            let frame = actual.session.sql(sql).await?;
            let plan = frame.create_physical_plan().await?;
            collect(plan, Arc::clone(actual.task_context)).await
        });
        let batches = match collected {
            Ok(batches) => batches,
            Err(error) => {
                if probe.mode == Mode::LeakError {
                    assert!(error.to_string().contains("synthetic held source failure"));
                    probe.observed.lock().unwrap().escaped_error = Some(error);
                }
                return Err(AdapterFailure::new("localExecutionFailed", "datafusion"));
            }
        };
        stop.drain.request_close().unwrap();
        actual
            .runtime
            .block_on(stop.drain.close_and_wait())
            .unwrap();
        let quiescent = actual
            .runtime
            .block_on(reads.close().unwrap().wait())
            .unwrap();
        if probe.mode != Mode::Join {
            assert!(
                account.usage().reserved >= (P + W) as u64,
                "real returned Arrow bytes still keep W after source quiescence"
            );
        }
        if probe.mode == Mode::FinalMutation {
            probe.callback_ready.store(true, Ordering::Release);
            let mut release = probe.base.release.0.lock().unwrap();
            while !*release {
                release = probe.base.release.1.wait(release).unwrap();
            }
        }
        match quiescent.verify_final(&session.input, &context) {
            Ok(fence) => {
                assert!(fence.matches_input(&session.input));
                probe.finals.fetch_add(1, Ordering::AcqRel);
            }
            Err(error) => {
                let original = error
                    .adapter_failure()
                    .expect("actual Required mutation retains its source category");
                return Err(original.clone());
            }
        }
        let output_schema = batches[0].schema();
        let frame = encode_rows_frame(
            output_schema.clone(),
            &batches,
            RowsWindow {
                offset: 0,
                limit: 8,
                total: None,
                scope: &[],
                unavailable: None,
                total_columns: output_schema.fields().len() as u64,
                annotations: &[],
                notes: &[],
                warnings: &[],
            },
            job.result_policy.payload_bytes,
        )?;
        {
            let mut observed = probe.observed.lock().unwrap();
            let snapshot = reads.snapshot();
            observed.metadata = snapshot.metadata_delivered;
            observed.data = snapshot.data_delivered;
            if probe.mode == Mode::LeakZero {
                observed.escaped_zero = Some(
                    MemoryConsumer::new("escaped-empty-local")
                        .register(actual.task_context.memory_pool()),
                );
            }
            if probe.mode == Mode::LeakValue {
                observed.escaped_value = Some(batches[0].clone());
            }
        }
        // Mint this fixture's new output while all original source/Arrow
        // payments still cover the existing frame and its producing values.
        let private_result = crate::host_query_tests::mint_test_local_reply(&context, &frame)?;
        drop(frame);
        drop(batches);
        drop(stop);
        drop(reads);
        drop(planning);
        drop(session);
        Ok(AdapterResult {
            private_result,
            published_session_id: None,
            query_run: None,
            generation_result: None,
        })
    }
    fn release_session(&self, id: &str) {
        self.0.base.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.0.base.release_owner(owner);
    }
}

fn native_probe(mode: Mode, memory: usize, threads: u64, queued: bool) -> Arc<LocalProbe> {
    let compiled = crate::plugin_factories::COMPILED
        .iter()
        .find(|p| p.manifest.id == "parquet")
        .unwrap();
    let native = (compiled.create)(Arc::new(SessionAdmission::default()));
    let mut catalog = native.contribution(&native_platform());
    catalog.inspection_target_kinds = vec![TARGET];
    catalog.operations.retain(|op| {
        matches!(
            op.operation.operation_key.as_str(),
            "parquet.open.v1" | "parquet.preview.v1"
        )
    });
    for op in &mut catalog.operations {
        op.operation.required_authority = vec![OperationAuthorityKindV1::LocalDirectoryRead];
        op.accepted_target_kinds = vec![TARGET];
        if op.operation.class == OperationClassV1::Open {
            op.operation.opened_target_kind = Some(TARGET);
        }
    }
    let functions = catalog
        .operations
        .iter()
        .map(|op| op.operation.function_id.as_str())
        .collect::<Vec<_>>();
    catalog
        .functions
        .retain(|f| functions.contains(&f.function_id.as_str()));
    let admission = Arc::new(SessionAdmission::default());
    Arc::new(LocalProbe {
        base: Probe {
            catalog,
            sessions: SessionStore::new(admission.clone()),
            admission,
            retention_policy: Mutex::new(None),
            single_session: false,
            queued: false,
            activity_started: Arc::new(AtomicBool::new(false)),
            late_refused: Arc::new(AtomicBool::new(false)),
            receipt: Mutex::new(Receipt::default()),
            entered: Mutex::new(None),
            fenced: Mutex::new(None),
            release: Arc::new((Mutex::new(false), Condvar::new())),
            finish: (Mutex::new(false), Condvar::new()),
            cleaned: Arc::new(AtomicBool::new(false)),
            ledger: Arc::new(QueryMemoryLedger::default()),
            observer: None,
            observer_hook: None,
        },
        mode,
        profile: LocalLiveReadProfile {
            resources: LocalExecutionResourceProfile::new(memory as u64, 1).unwrap(),
            execution: LocalExecutionOptions {
                executor_threads: threads,
                target_partitions: 1,
                batch_size: 4,
                enforce_batch_size_in_joins: true,
            },
        },
        queued,
        calls: AtomicUsize::new(0),
        constructors: AtomicUsize::new(0),
        factories: AtomicUsize::new(0),
        stops: AtomicUsize::new(0),
        finals: AtomicUsize::new(0),
        callback_ready: AtomicBool::new(false),
        cleaned: AtomicBool::new(false),
        async_cleaned: AtomicBool::new(false),
        observed: Mutex::new(Observed::default()),
    })
}
struct OneSlot {
    inner: Arc<dyn FormatWorkerAdapter>,
    native: Arc<LocalAdapter>,
    profile: crate::local_live_read::PreparedLocalProfile,
}
impl FormatWorkerAdapter for OneSlot {
    fn local_live_read_profile(&self, key: &str) -> Option<LocalExecutionResourceProfile> {
        self.inner.local_live_read_profile(key)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key == "parquet.preview.v1" {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .max_blocking_threads(1)
                .enable_all()
                .build()
                .unwrap();
            crate::local_live_read::execute_with_runtime(
                self.native.as_ref(),
                &self.profile,
                job,
                context,
                runtime,
            )
        } else {
            self.inner.execute(job, context)
        }
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner);
    }
}
fn local_hosted(probe: &Arc<LocalProbe>) -> HostedPlugin {
    let native = Arc::new(LocalAdapter(probe.clone()));
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), native.clone(), None).unwrap();
    if probe.queued {
        let runtime = Arc::new(OneSlot {
            inner: assembly.runtime_adapter(),
            native,
            profile: crate::local_live_read::PreparedLocalProfile::resolve(probe.profile).unwrap(),
        });
        HostedPlugin::serve_runtime_adapter(
            "parquet",
            "prisena.format.parquet.v1".into(),
            assembly,
            None,
            runtime,
        )
    } else {
        HostedPlugin::serve(
            "parquet",
            "prisena.format.parquet.v1".into(),
            assembly,
            None,
        )
    }
}
fn submit_local(hosted: &HostedPlugin, session: &str) -> String {
    hosted
        .workbench
        .submit_job(
            "parquet.preview.v1",
            &FormatJobTarget::Session {
                session_handle: session.into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap()
}
fn assert_zero(probe: &LocalProbe) {
    let observed = probe.observed.lock().unwrap();
    for handle in &observed.handles {
        let usage = handle.usage();
        assert_eq!(
            (usage.reserved, usage.registrations, usage.fault),
            (0, 0, false)
        );
    }
    assert!(
        observed
            .task
            .as_ref()
            .is_none_or(|task| task.upgrade().is_none())
    );
    assert!(
        observed
            .pool
            .as_ref()
            .is_none_or(|pool| pool.upgrade().is_none())
    );
}
#[test]
fn actual_local_context_reuses_one_task_pool_runtime_and_detaches_only_rows_frame() {
    for threads in [1, 2] {
        for mode in [Mode::Rows, Mode::Join] {
            let source = Source::new();
            let probe = native_probe(mode, 4 * P, threads, false);
            let hosted = local_hosted(&probe);
            let _unblock = Unblock(probe.clone());
            let session = open(&hosted, &source);
            assert_eq!(
                probe.calls.load(Ordering::Acquire),
                2,
                "one combined hook per selected declaration at assembly"
            );
            let job = submit_local(&hosted, &session);
            let terminal = hosted.wait_terminal(&job);
            assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
            assert_zero(&probe);
            assert_eq!(probe.finals.load(Ordering::Acquire), 1);
            assert_eq!(probe.stops.load(Ordering::Acquire), 1);
            let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
            assert!(result.query_run.is_none());
            let (header, _, batches) = decode_frame(&result.private_result);
            assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
            if mode == Mode::Rows {
                assert_eq!(rows(&batches), 4);
                let array = batches[0]
                    .column(0)
                    .as_any()
                    .downcast_ref::<UInt8Array>()
                    .unwrap();
                assert_eq!(array.values().as_ref(), b"held");
                assert_eq!(probe.factories.load(Ordering::Acquire), 1);
            } else {
                let array = batches[0]
                    .column(0)
                    .as_any()
                    .downcast_ref::<datafusion::arrow::array::Int64Array>()
                    .unwrap();
                assert_eq!(array.value(0), 4);
                assert_eq!(
                    probe.factories.load(Ordering::Acquire),
                    2,
                    "fresh executions share original P, reserve separate W"
                );
            }
            assert_eq!(probe.observed.lock().unwrap().metadata, 4);
            assert_eq!(
                probe.observed.lock().unwrap().data,
                if mode == Mode::Join { 8 } else { 4 }
            );
            hosted
                .workbench
                .accept_decoded_result(&job, terminal.result.unwrap())
                .unwrap();
            let second = submit_local(&hosted, &session);
            let terminal = hosted.wait_terminal(&second);
            assert_eq!(state(&terminal), JobState::Succeeded);
            assert_zero(&probe);
            assert_eq!(
                probe.calls.load(Ordering::Acquire),
                2,
                "Jobs use the one cached profile without native reentry"
            );
        }
    }
}
#[test]
fn actual_local_pool_refuses_p_before_constructors_and_w_before_fresh_factory() {
    for memory in [P - 1, P + W - 1] {
        let source = Source::new();
        let probe = native_probe(Mode::Rows, memory, 1, false);
        let hosted = local_hosted(&probe);
        let _unblock = Unblock(probe.clone());
        let session = open(&hosted, &source);
        let job = submit_local(&hosted, &session);
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(
            probe.constructors.load(Ordering::Acquire),
            usize::from(memory >= P)
        );
        assert_eq!(probe.factories.load(Ordering::Acquire), 0);
        assert_zero(&probe);
        assert!(hosted.connection.is_live());
    }
}
#[test]
fn actual_local_callback_errors_panic_planning_and_cancel_join_before_next_job() {
    for mode in [
        Mode::BindError,
        Mode::BindPanic,
        Mode::PlanningError,
        Mode::Cancel,
    ] {
        let source = Source::new();
        let probe = native_probe(mode, 4 * P, 1, false);
        let hosted = local_hosted(&probe);
        let session = open(&hosted, &source);
        let other = hosted
            .process
            .create_workbench("local-next-window")
            .unwrap();
        let other_session = open_other_table(&other, &source);
        let _unblock = Unblock(probe.clone());
        let job = submit_local(&hosted, &session);
        wait_flag(&probe.callback_ready);
        if mode == Mode::Cancel {
            hosted.workbench.cancel_job(&job).unwrap();
        }
        let until = Instant::now() + Duration::from_secs(10);
        while probe.stops.load(Ordering::Acquire) == 0 {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(1));
        }
        let second = other
            .submit_job(
                "parquet.preview.v1",
                &FormatJobTarget::Session {
                    session_handle: other_session,
                },
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap();
        assert_eq!(
            state(&other.poll_job(&second).unwrap().unwrap()),
            JobState::Queued
        );
        assert!(!probe.cleaned.load(Ordering::Acquire));
        assert_eq!(probe.constructors.load(Ordering::Acquire), 1);
        release(&probe.base);
        let terminal = hosted.wait_terminal(&job);
        assert!(
            matches!(state(&terminal), JobState::Failed | JobState::Canceled),
            "{terminal:?}"
        );
        assert!(
            probe.cleaned.load(Ordering::Acquire) && probe.async_cleaned.load(Ordering::Acquire)
        );
        // Cancel the next queued/started Job and permit its already-released
        // actual work to join. No independent runtime or synthetic refund.
        let _ = other.cancel_job(&second);
        let _ = wait_for_in(&other, &second, |snapshot| {
            matches!(
                state(snapshot),
                JobState::Succeeded | JobState::Failed | JobState::Canceled
            )
        });
        assert_zero(&probe);
        drop(other);
    }
}
#[test]
fn actual_local_final_required_fence_refuses_rows_after_last_batch() {
    let source = Source::new();
    let probe = native_probe(Mode::FinalMutation, 4 * P, 1, false);
    let hosted = local_hosted(&probe);
    let session = open(&hosted, &source);
    let _unblock = Unblock(probe.clone());
    let job = submit_local(&hosted, &session);
    wait_flag(&probe.callback_ready);
    std::fs::write(source.root.join("required/new"), b"changed after output").unwrap();
    release(&probe.base);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
    assert!(terminal.result.is_none());
    assert_zero(&probe);
}
#[test]
fn actual_local_zero_registration_value_alias_and_infallible_overrun_fence_epoch() {
    for mode in [
        Mode::LeakZero,
        Mode::LeakBytes,
        Mode::LeakValue,
        Mode::LeakError,
        Mode::Overgrow,
    ] {
        let source = Source::new();
        let probe = native_probe(mode, 4 * P, 1, false);
        let hosted = local_hosted(&probe);
        let session = open(&hosted, &source);
        let _unblock = Unblock(probe.clone());
        // The intentional account fault can fence the epoch before submission returns.
        match hosted.workbench.submit_job(
            "parquet.preview.v1",
            &FormatJobTarget::Session {
                session_handle: session,
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        ) {
            Ok(job) => {
                let until = Instant::now() + Duration::from_secs(10);
                loop {
                    match hosted.workbench.poll_job(&job) {
                        Ok(Some(snapshot)) => assert!(
                            !matches!(
                                state(&snapshot),
                                JobState::Succeeded | JobState::Failed | JobState::Canceled
                            ),
                            "unsafe account cannot publish ordinary terminal"
                        ),
                        Err(error) => {
                            assert_eq!(
                                error.code,
                                prisena_core::SelectedHostErrorCode::WorkerEpochFailed
                            );
                            break;
                        }
                        Ok(None) => panic!("accepted local Job disappeared"),
                    }
                    assert!(Instant::now() < until);
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            Err(error) => assert_eq!(
                error.code,
                prisena_core::SelectedHostErrorCode::WorkerEpochFailed
            ),
        }
        assert!(!hosted.connection.is_live());
        assert_eq!(probe.constructors.load(Ordering::Acquire), 1);
        let mut observed = probe.observed.lock().unwrap();
        assert_eq!(observed.handles.len(), 1);
        let usage = observed.handles.last().unwrap().usage();
        assert!(usage.fault);
        if mode == Mode::LeakZero {
            assert_eq!(usage.reserved, 0);
            assert!(usage.registrations > 0);
        }
        if matches!(mode, Mode::LeakValue | Mode::LeakError) {
            assert!(usage.reserved >= (P + W) as u64);
        }
        if mode == Mode::LeakBytes {
            assert!(usage.reserved >= P as u64);
        }
        if mode == Mode::Overgrow {
            assert!(usage.overcommitted);
        }
        observed.escaped_zero.take();
        observed.escaped_value.take();
        observed.escaped_bytes.take();
        observed.escaped_error.take();
        assert!(
            observed.handles.last().unwrap().usage().fault,
            "late Drop cannot restore a fenced epoch"
        );
    }
}

#[test]
fn actual_local_account_bridge_rolls_back_a_real_local_reservation_on_shared_refusal() {
    let source = Source::new();
    let probe = native_probe(Mode::Transaction, 4 * P, 1, false);
    let hosted = local_hosted(&probe);
    let session = open(&hosted, &source);
    let _unblock = Unblock(probe.clone());
    let job = submit_local(&hosted, &session);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed);
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("localTransactionProbeFinished")
    );
    assert_zero(&probe);
    assert!(hosted.connection.is_live());
}

#[test]
fn local_profile_typed_engine_options_validate_once_before_actual_job_contexts() {
    for (threads, partitions, batch) in [(0, 1, 4), (17, 1, 4), (1, 0, 4), (1, 1, 0)] {
        let mut probe = native_probe(Mode::Rows, 4 * P, 1, false);
        Arc::get_mut(&mut probe).unwrap().profile.execution = LocalExecutionOptions {
            executor_threads: threads,
            target_partitions: partitions,
            batch_size: batch,
            enforce_batch_size_in_joins: false,
        };
        let result = crate::adapter::assemble_worker(
            &native_platform(),
            Arc::new(LocalAdapter(probe.clone())),
            None,
        );
        assert!(matches!(
            result,
            Err(CatalogError {
                code: CatalogErrorCode::InvalidOperationCatalog,
                ..
            })
        ));
        assert_eq!(probe.constructors.load(Ordering::Acquire), 0);
    }
    let source = Source::new();
    let mut probe = native_probe(Mode::Rows, 4 * P, 2, false);
    Arc::get_mut(&mut probe).unwrap().profile.execution = LocalExecutionOptions {
        executor_threads: 2,
        target_partitions: 2,
        batch_size: 8,
        enforce_batch_size_in_joins: false,
    };
    let hosted = local_hosted(&probe);
    let session = open(&hosted, &source);
    let _unblock = Unblock(probe.clone());
    let job = submit_local(&hosted, &session);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    assert_zero(&probe);
}

#[test]
fn configured_one_slot_local_runtime_and_normal_runtime_hold_original_session_until_actual_cleanup()
{
    use prisena_format_plugin_contract::grpc_wire::OwnerKind;
    for queued in [false, true] {
        for process_release in [false, true] {
            let source = Source::new();
            let mut probe = native_probe(Mode::BindError, 4 * P, 1, queued);
            Arc::get_mut(&mut probe).unwrap().base.single_session = true;
            let hosted = local_hosted(&probe);
            let (session, native) = open_native(&hosted, &source);
            let policy = probe.base.retention_policy.lock().unwrap().unwrap();
            let held = probe.base.admission.retained_headroom(policy).unwrap();
            let _unblock = Unblock(probe.clone());
            let job = submit_local(&hosted, &session);
            wait_flag(&probe.callback_ready);
            let until = Instant::now() + Duration::from_secs(10);
            while probe.stops.load(Ordering::Acquire) == 0 {
                assert!(Instant::now() < until);
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(probe.base.activity_started.load(Ordering::Acquire), !queued);
            let member = source.root.join("member");
            assert_eq!(native_fds::descriptor_count(&member), 1);
            if process_release {
                hosted
                    .connection
                    .release_owner(OwnerReference {
                        kind: OwnerKind::Process as i32,
                        window_id: Some("window-e2e".into()),
                        owner_id: Some("window-e2e".into()),
                    })
                    .unwrap();
            } else {
                hosted
                    .connection
                    .release_session(
                        OwnerReference {
                            kind: OwnerKind::Session as i32,
                            window_id: Some("window-e2e".into()),
                            owner_id: Some(native.clone()),
                        },
                        native.clone(),
                    )
                    .unwrap();
            }
            while probe.base.sessions.get(&native, "lookup").is_ok() {
                assert!(Instant::now() < until);
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(
                probe.base.admission.retained_headroom(policy).unwrap(),
                held
            );
            let blocked =
                try_open_named(&hosted, &source, "local-original-credit-held").unwrap_err();
            assert_eq!(
                failure_code(&blocked).as_deref(),
                Some("workerSessionLimit")
            );
            assert!(!probe.cleaned.load(Ordering::Acquire));
            assert_eq!(native_fds::descriptor_count(&member), 1);
            release(&probe.base);
            let terminal = hosted.wait_terminal(&job);
            assert!(
                matches!(state(&terminal), JobState::Failed | JobState::Canceled),
                "{terminal:?}"
            );
            assert!(
                probe.cleaned.load(Ordering::Acquire)
                    && probe.async_cleaned.load(Ordering::Acquire)
            );
            assert!(probe.base.activity_started.load(Ordering::Acquire));
            assert_eq!(native_fds::descriptor_count(&member), 0);
            assert_eq!(
                probe.base.admission.retained_headroom(policy).unwrap(),
                policy.process_retained_mib * 1024 * 1024
            );
            assert_zero(&probe);
            let next = try_open_named(&hosted, &source, "local-after-actual-cleanup").unwrap();
            hosted
                .workbench
                .release_session_reference(&next, prisena_core::SessionReferenceKind::File)
                .unwrap();
        }
    }
}

fn open_other_table(workbench: &Workbench, source: &Source) -> String {
    workbench
        .accept_local_source(
            "parquet.open.v1",
            "local-other-open",
            LocalSourceSelection::TableRoot(&source.root),
        )
        .unwrap();
    let job = workbench
        .submit_job(
            "parquet.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: "local-other-open".into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let terminal = wait_for_in(workbench, &job, |snapshot| {
        matches!(
            state(snapshot),
            JobState::Succeeded | JobState::Failed | JobState::Canceled
        )
    });
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    workbench.fetch_result(&job).unwrap().unwrap();
    workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle
}

// Shared Worker Snapshot regression suite. See snapshot_candidate/README.md.
#[path = "snapshot_candidate/snapshot_clone_tests.rs"]
pub(in crate::host_query_tests) mod snapshot_clone_candidate;
