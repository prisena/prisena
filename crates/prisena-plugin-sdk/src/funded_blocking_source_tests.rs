use super::*;
use crate::query_funding::FundingError;
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::execution::config::SessionConfig;
use datafusion::execution::context::SessionContext;
use datafusion::execution::memory_pool::{GreedyMemoryPool, MemoryPool};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use std::sync::atomic::AtomicUsize;

fn context(capacity: usize) -> (Arc<dyn MemoryPool>, SessionContext) {
    let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(capacity));
    let runtime = RuntimeEnvBuilder::new()
        .with_memory_pool(Arc::clone(&pool))
        .build_arc()
        .unwrap();
    (
        pool,
        SessionContext::new_with_config_rt(SessionConfig::new().with_batch_size(2), runtime),
    )
}
fn schema() -> SchemaRef {
    Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, false)]))
}
fn empty(_: usize, _: ScanCheckpoint, _: QueryWorkingOwner) -> Result<BlockingBatches> {
    Ok(Box::new(std::iter::empty()))
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn funded_source_declaration_prepays_native_controls_and_last_drain_clone_keeps_p() {
    let (pool, current) = context(64 * 1024);
    let planning = QueryPlanningOwner::admit(&current.task_ctx(), 32 * 1024).unwrap();
    let before = planning.logical_live();
    let metadata = schema();
    let (source, allocations) = crate::funding_test_alloc::measure(|| {
        funded_blocking_batch_source(metadata, 16 * 1024, planning.clone(), empty).unwrap()
    });
    assert!(allocations.calls > 0);
    let paid = planning.logical_live() - before;
    assert!(allocations.peak <= paid, "{allocations:?}; paid {paid}");
    let drain = source.drain.clone();
    drop(source);
    assert!(
        planning.logical_live() > before,
        "independent drain quota remains held"
    );
    assert!(
        planning.logical_live() < before + paid,
        "factory/partition quota drains independently"
    );
    drop(planning);
    assert_eq!(pool.reserved(), 32 * 1024);
    drop(drain);
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn exact_p_declaration_budget_accepts_and_one_less_refuses_before_native_initializer() {
    type EmptyFactory = fn(usize, ScanCheckpoint, QueryWorkingOwner) -> Result<BlockingBatches>;
    let (pool, current) = context(64 * 1024);
    // The public prior quote keeps refusals in the allocation-free funding type.
    let quote: fn() -> std::result::Result<usize, FundingError> =
        funded_source_declaration_bytes::<EmptyFactory>;
    let (declaration, measured) = crate::funding_test_alloc::measure(|| quote().unwrap());
    assert_eq!(
        measured.calls, 0,
        "the prior declaration quote constructs nothing"
    );
    assert_eq!(pool.reserved(), 0, "the quote precedes planning admission");
    let probe = QueryPlanningOwner::admit(&current.task_ctx(), 32 * 1024).unwrap();
    let required = probe.logical_live() + declaration;
    drop(probe);
    assert_eq!(pool.reserved(), 0);
    for p in [required - 1, required] {
        let planning = QueryPlanningOwner::admit(&current.task_ctx(), p).unwrap();
        let before = FUNDED_DECLARATION_INITIALIZATIONS.with(std::cell::Cell::get);
        let factory: EmptyFactory = empty;
        let result = funded_blocking_batch_source(schema(), 16 * 1024, planning.clone(), factory);
        if p < required {
            assert!(result.is_err());
            assert_eq!(
                FUNDED_DECLARATION_INITIALIZATIONS.with(std::cell::Cell::get),
                before
            );
        } else {
            let source = result.unwrap();
            assert_eq!(
                FUNDED_DECLARATION_INITIALIZATIONS.with(std::cell::Cell::get),
                before + 1
            );
            assert!(matches!(planning.reserve(1), Err(FundingError::Capacity)));
            drop(source);
        }
        drop(planning);
        assert_eq!(pool.reserved(), 0);
    }
}

#[tokio::test]
async fn unchanged_legacy_zero_and_one_byte_paths_do_not_create_a_funded_ledger() {
    for declared in [0, 1] {
        let (pool, current) = context(declared);
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&calls);
        let source = blocking_batch_source(schema(), declared, move |_, _, _owner| {
            observed.fetch_add(1, Ordering::Relaxed);
            Ok(Box::new(std::iter::empty()))
        });
        let mut stream = source.execute(current.task_ctx());
        assert!(stream.next().await.is_none());
        source.drain.close_and_wait().await.unwrap();
        drop(stream);
        drop(source);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(pool.reserved(), 0);
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn actual_execute_joint_refusal_precedes_the_funded_factory() {
    let p = 4 * 1024 * 1024;
    let w = 8 * 1024 * 1024;
    let (pool, current) = context(p + w - 1);
    let planning = QueryPlanningOwner::admit(&current.task_ctx(), p).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&calls);
    let source =
        funded_blocking_batch_source(schema(), w, planning.clone(), move |_, _, _owner| {
            observed.fetch_add(1, Ordering::Relaxed);
            Ok(Box::new(std::iter::empty()))
        })
        .unwrap();
    let mut stream = source.execute(current.task_ctx());
    assert!(stream.next().await.unwrap().is_err());
    source.drain.close_and_wait().await.unwrap();
    drop(stream);
    drop(source);
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert_eq!(pool.reserved(), p);
    drop(planning);
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn exact_fixed_w_runs_empty_factory_and_one_less_refuses_before_sdk_driver_construction() {
    let required = funded_source_execution_control_bytes().unwrap();
    for w in [required - 1, required] {
        let (pool, current) = context(64 * 1024);
        let planning = QueryPlanningOwner::admit(&current.task_ctx(), 16 * 1024).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&calls);
        let source = funded_blocking_batch_source(schema(), w, planning.clone(), move |_, _, _| {
            observed.fetch_add(1, Ordering::Relaxed);
            Ok(Box::new(std::iter::empty()))
        })
        .unwrap();
        let before = FUNDED_DRIVER_CONSTRUCTIONS.with(std::cell::Cell::get);
        let mut stream = source.execute(current.task_ctx());
        if w < required {
            assert!(stream.next().await.unwrap().is_err());
            assert_eq!(calls.load(Ordering::Relaxed), 0);
            assert_eq!(
                FUNDED_DRIVER_CONSTRUCTIONS.with(std::cell::Cell::get),
                before
            );
        } else {
            assert!(stream.next().await.is_none());
            assert_eq!(calls.load(Ordering::Relaxed), 1);
            assert_eq!(
                FUNDED_DRIVER_CONSTRUCTIONS.with(std::cell::Cell::get),
                before + 1
            );
        }
        source.drain.close_and_wait().await.unwrap();
        drop(stream);
        drop(source);
        drop(planning);
        assert_eq!(pool.reserved(), 0);
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn actual_factory_sees_driver_credit_withheld_and_escaped_checkpoint_keeps_p_and_w() {
    let p = 4 * 1024 * 1024;
    let w = 8 * 1024 * 1024;
    let (pool, current) = context(p + w);
    let planning = QueryPlanningOwner::admit(&current.task_ctx(), p).unwrap();
    let escaped = Arc::new(Mutex::new(None));
    let store = Arc::clone(&escaped);
    let entered = Arc::new(Notify::new());
    entered.notify_waiters();
    let signal = Arc::clone(&entered);
    let source = funded_blocking_batch_source(
        schema(),
        w,
        planning.clone(),
        move |_, checkpoint, owner| {
            assert!(owner.logical_live() >= funded_driver_controls()?);
            assert!(matches!(owner.reserve(w), Err(FundingError::Capacity)));
            *store.lock().unwrap() = Some(checkpoint);
            signal.notify_one();
            Ok(Box::new(std::iter::empty()))
        },
    )
    .unwrap();
    let drain = source.drain.clone();
    let stream = source.execute(current.task_ctx());
    tokio::time::timeout(std::time::Duration::from_secs(5), entered.notified())
        .await
        .unwrap();
    // Deliberately escaped Sender keeps the channel open, so EOF is not the
    // signal here. Close actual source producers, then drop the consumer.
    tokio::time::timeout(std::time::Duration::from_secs(5), drain.close_and_wait())
        .await
        .unwrap()
        .unwrap();
    drop(stream);
    drop(source);
    drop(drain);
    drop(planning);
    drop(current);
    assert_eq!(
        pool.reserved(),
        p + w,
        "checkpoint owns channel controls and the same W/P"
    );
    let checkpoint = escaped.lock().unwrap().take().unwrap();
    let (errors, allocations) = crate::funding_test_alloc::measure(|| {
        std::array::from_fn::<_, 4, _>(|_| checkpoint().unwrap_err())
    });
    assert_eq!(
        allocations.calls, 0,
        "repeated static checkpoint failures only clone paid errors"
    );
    drop(checkpoint);
    assert_eq!(
        pool.reserved(),
        p + w,
        "extracted errors outlive their checkpoint"
    );
    drop(errors);
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn unpublished_channel_pays_selected_native_locks_and_relocking_allocates_zero() {
    let (pool, current) = context(64 * 1024);
    let planning = QueryPlanningOwner::admit(&current.task_ctx(), 16 * 1024).unwrap();
    let working = QueryWorkingOwner::admit_with_driver(
        &planning,
        &current.task_ctx(),
        32 * 1024,
        funded_driver_controls().unwrap(),
    )
    .unwrap();
    let (sender, receiver) = mpsc::channel::<Result<RecordBatch>>(1);
    let ((), stats) =
        crate::funding_test_alloc::measure(|| initialize_funded_channel(&sender).unwrap());
    let native = 2 * crate::query_funding_driver::notify_native_bytes().unwrap();
    assert_eq!(stats.calls, native / 64, "{stats:?}");
    assert_eq!(stats.requested, native, "{stats:?}");
    assert_eq!(stats.live, native);
    let ((), again) =
        crate::funding_test_alloc::measure(|| initialize_funded_channel(&sender).unwrap());
    assert_eq!(again.calls, 0, "{again:?}");
    drop(sender);
    drop(receiver);
    drop(working);
    drop(planning);
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn ordinary_channel_whole_backing_matches_source_and_system_frees_precede_original_w_credit() {
    let p = 16 * 1024;
    let w = 32 * 1024;
    let (pool, current) = context(64 * 1024);
    let planning = QueryPlanningOwner::admit(&current.task_ctx(), p).unwrap();
    let working = QueryWorkingOwner::admit_with_driver(
        &planning,
        &current.task_ctx(),
        w,
        funded_driver_controls().unwrap(),
    )
    .unwrap();
    let [channel, block] = crate::query_funding_driver::ordinary_channel_source_layouts().unwrap();
    let native = crate::query_funding_driver::notify_native_bytes().unwrap();
    let expected = channel.size() + block.size() + 2 * native;
    let ((), stats) = crate::funding_test_alloc::measure(|| {
        let (sender, receiver) = mpsc::channel::<Result<RecordBatch>>(1);
        initialize_funded_channel(&sender).unwrap();
        drop(sender);
        drop(receiver);
    });
    assert_eq!(stats.calls, 2 + 2 * usize::from(native != 0), "{stats:?}");
    assert_eq!(stats.requested, expected, "{stats:?}");
    assert_eq!(stats.peak, expected, "{stats:?}");
    assert_eq!(stats.live, 0, "{stats:?}");
    assert_eq!(
        stats.system_frees, stats.calls,
        "actual System frees, not pre-free bookkeeping"
    );
    assert_eq!(
        pool.reserved(),
        p + w,
        "same original P/W remains held through every physical free"
    );
    drop(working);
    assert_eq!(pool.reserved(), p);
    drop(planning);
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test(flavor = "current_thread")]
async fn actual_one_sender_channel_crosses_block_boundaries_within_the_source_driver_envelope() {
    for count in [32, 33, 64, 96] {
        let (pool, current) = context(64 * 1024);
        let planning = QueryPlanningOwner::admit(&current.task_ctx(), 16 * 1024).unwrap();
        let driver = funded_driver_controls().unwrap();
        let working =
            QueryWorkingOwner::admit_with_driver(&planning, &current.task_ctx(), 32 * 1024, driver)
                .unwrap();
        let metadata = Arc::new(Schema::empty());
        tokio::task::yield_now().await;
        let (observed, stats) = crate::funding_test_alloc::measure_async(async {
            let (sender, mut receiver) = mpsc::channel::<Result<RecordBatch>>(1);
            initialize_funded_channel(&sender).unwrap();
            let produce = async move {
                for _ in 0..count {
                    sender
                        .send(Ok(RecordBatch::new_empty(Arc::clone(&metadata))))
                        .await
                        .unwrap();
                }
            };
            let consume = async move {
                let mut rows = 0;
                while let Some(message) = receiver.recv().await {
                    message.unwrap();
                    rows += 1;
                }
                rows
            };
            let ((), rows) = futures_util::future::join(produce, consume).await;
            rows
        })
        .await;
        assert_eq!(observed, count);
        assert!(stats.calls > 0);
        let channel_only = crate::query_funding_driver::ordinary_channel_control_bytes().unwrap();
        assert!(
            stats.peak <= channel_only,
            "{stats:?}; actual source channel {channel_only}"
        );
        assert!(stats.peak <= driver, "{stats:?}; driver {driver}");
        assert_eq!(stats.live, 0, "{stats:?}");
        drop(working);
        drop(planning);
        assert_eq!(pool.reserved(), 0);
    }
}

#[derive(Debug)]
struct OriginalCause {
    payload: Vec<u8>,
    _lease: crate::query_funding::WorkingLease,
}
impl std::fmt::Display for OriginalCause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("original funded source cause")
    }
}
impl std::error::Error for OriginalCause {}
#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn extracted_error_preserves_original_typed_cause_and_payload_lease_after_stream_drop() {
    let p = 4 * 1024 * 1024;
    let w = 8 * 1024 * 1024;
    let (pool, current) = context(p + w);
    let planning = QueryPlanningOwner::admit(&current.task_ctx(), p).unwrap();
    let source = funded_blocking_batch_source(schema(), w, planning.clone(), |_, _, owner| {
        let lease = owner
            .reserve(32 + std::mem::size_of::<OriginalCause>())
            .map_err(FundingError::execution_error)?;
        Err(DataFusionError::External(Box::new(OriginalCause {
            payload: vec![9; 32],
            _lease: lease,
        })))
    })
    .unwrap();
    let drain = source.drain.clone();
    let mut stream = source.execute(current.task_ctx());
    let error = stream.next().await.unwrap().unwrap_err();
    drain.close_and_wait().await.unwrap();
    drop(stream);
    drop(source);
    drop(drain);
    drop(planning);
    drop(current);
    assert_eq!(pool.reserved(), p + w);
    let mut at: &dyn std::error::Error = &error;
    let mut found = false;
    loop {
        if let Some(cause) = at.downcast_ref::<OriginalCause>() {
            assert_eq!(cause.payload, &[9; 32]);
            found = true;
            break;
        }
        if let Some(next) = at.source() {
            at = next
        } else {
            break;
        }
    }
    assert!(found, "original cause remains in source() chain: {error}");
    drop(error);
    assert_eq!(pool.reserved(), 0);
}

struct OnceRow {
    batch: Option<RecordBatch>,
    _lease: crate::query_funding::WorkingLease,
}
impl Iterator for OnceRow {
    type Item = Result<RecordBatch>;
    fn next(&mut self) -> Option<Self::Item> {
        self.batch.take().map(Ok)
    }
}
#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn sdk_generated_schema_batch_and_panic_errors_keep_the_same_w_after_yield() {
    for case in 0..3 {
        let p = 4 * 1024 * 1024;
        let w = 8 * 1024 * 1024;
        let (pool, current) = context(p + w);
        let planning = QueryPlanningOwner::admit(&current.task_ctx(), p).unwrap();
        let metadata = Arc::new(Schema::empty());
        let options = datafusion::arrow::record_batch::RecordBatchOptions::new()
            .with_row_count(Some(if case == 1 { 3 } else { 0 }));
        let fixture =
            RecordBatch::try_new_with_options(Arc::clone(&metadata), vec![], &options).unwrap();
        let expected = if case == 0 { schema() } else { metadata };
        let source =
            funded_blocking_batch_source(expected, w, planning.clone(), move |_, _, owner| {
                if case == 2 {
                    panic!("injected trusted source panic");
                }
                let lease = owner
                    .reserve(std::mem::size_of::<OnceRow>())
                    .map_err(FundingError::execution_error)?;
                Ok(Box::new(OnceRow {
                    batch: Some(fixture.clone()),
                    _lease: lease,
                }))
            })
            .unwrap();
        let drain = source.drain.clone();
        let mut stream = source.execute(current.task_ctx());
        let error = tokio::time::timeout(std::time::Duration::from_secs(5), stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        drain.close_and_wait().await.unwrap();
        drop(stream);
        drop(source);
        drop(drain);
        drop(planning);
        drop(current);
        assert_eq!(
            pool.reserved(),
            p + w,
            "SDK-owned yielded error must retain both charges"
        );
        assert!(error.to_string().contains(match case {
            0 => SCHEMA_ERROR,
            1 => BATCH_ERROR,
            _ => PANIC_ERROR,
        }));
        drop(error);
        assert_eq!(pool.reserved(), 0);
    }
}

struct RepeatingRows {
    batch: RecordBatch,
    reads: Arc<AtomicUsize>,
    dropped: Arc<AtomicBool>,
    _lease: crate::query_funding::WorkingLease,
}
impl Iterator for RepeatingRows {
    type Item = Result<RecordBatch>;
    fn next(&mut self) -> Option<Self::Item> {
        self.reads.fetch_add(1, Ordering::AcqRel);
        Some(Ok(self.batch.clone()))
    }
}
impl Drop for RepeatingRows {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Release);
    }
}
#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn funded_drop_interrupts_the_real_blocked_sender_before_drain_releases_w() {
    let p = 4 * 1024 * 1024;
    let w = 8 * 1024 * 1024;
    let (pool, current) = context(p + w);
    let planning = QueryPlanningOwner::admit(&current.task_ctx(), p).unwrap();
    let metadata = Arc::new(Schema::empty());
    let fixture = RecordBatch::try_new_with_options(
        Arc::clone(&metadata),
        vec![],
        &datafusion::arrow::record_batch::RecordBatchOptions::new().with_row_count(Some(1)),
    )
    .unwrap();
    let reads = Arc::new(AtomicUsize::new(0));
    let dropped = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&reads);
    let cleanup = Arc::clone(&dropped);
    let source = funded_blocking_batch_source(metadata, w, planning.clone(), move |_, _, owner| {
        let lease = owner
            .reserve(std::mem::size_of::<RepeatingRows>())
            .map_err(FundingError::execution_error)?;
        Ok(Box::new(RepeatingRows {
            batch: fixture.clone(),
            reads: Arc::clone(&observed),
            dropped: Arc::clone(&cleanup),
            _lease: lease,
        }))
    })
    .unwrap();
    let drain = source.drain.clone();
    let mut stream = source.execute(current.task_ctx());
    assert_eq!(stream.next().await.unwrap().unwrap().num_rows(), 1);
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while reads.load(Ordering::Acquire) < 3 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!dropped.load(Ordering::Acquire));
    drop(stream);
    tokio::time::timeout(std::time::Duration::from_secs(5), drain.close_and_wait())
        .await
        .unwrap()
        .unwrap();
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(
        pool.reserved(),
        p,
        "actual reader and blocked-send working owner have drained"
    );
    let before = reads.load(Ordering::Acquire);
    let mut late = source.execute(current.task_ctx());
    assert!(late.next().await.unwrap().is_err());
    drop(late);
    assert_eq!(reads.load(Ordering::Acquire), before);
    drop(source);
    drop(drain);
    drop(planning);
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn direct_funded_source_rejects_changed_resources_before_factory_or_new_w() {
    let p = 32 * 1024;
    let w = 32 * 1024;
    let (pool, current) = context(p + w);
    let planning = QueryPlanningOwner::admit(&current.task_ctx(), p).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&calls);
    let source = funded_blocking_batch_source(schema(), w, planning.clone(), move |_, _, _| {
        observed.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(std::iter::empty()))
    })
    .unwrap();
    let (foreign_pool, foreign) = context(p + w);
    let mut stream = source.execute(foreign.task_ctx());
    let error = stream.next().await.unwrap().unwrap_err();
    assert!(error.to_string().contains("resource context differs"));
    source.drain.close_and_wait().await.unwrap();
    drop(stream);
    drop(source);
    drop(planning);
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert_eq!(pool.reserved(), 0);
    assert_eq!(foreign_pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn actual_funded_arrow_column_and_slice_keep_the_original_lease_until_last_buffer_alias() {
    use crate::query_funding::WorkingLease;
    use datafusion::arrow::array::{ArrayRef, Int64Array};
    use datafusion::arrow::buffer::{Buffer, ScalarBuffer};
    use std::alloc::Layout;

    #[derive(Debug)]
    struct RegisteredPool {
        actual: GreedyMemoryPool,
        registrations: AtomicUsize,
    }
    impl fmt::Display for RegisteredPool {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("funded-arrow-alias-pool")
        }
    }
    impl MemoryPool for RegisteredPool {
        fn name(&self) -> &str {
            "funded-arrow-alias-pool"
        }
        fn register(&self, consumer: &MemoryConsumer) {
            self.actual.register(consumer);
            self.registrations.fetch_add(1, Ordering::AcqRel);
        }
        fn unregister(&self, consumer: &MemoryConsumer) {
            self.actual.unregister(consumer);
            self.registrations.fetch_sub(1, Ordering::AcqRel);
        }
        fn grow(&self, reservation: &MemoryReservation, bytes: usize) {
            self.actual.grow(reservation, bytes);
        }
        fn shrink(&self, reservation: &MemoryReservation, bytes: usize) {
            self.actual.shrink(reservation, bytes);
        }
        fn try_grow(&self, reservation: &MemoryReservation, bytes: usize) -> Result<()> {
            self.actual.try_grow(reservation, bytes)
        }
        fn reserved(&self) -> usize {
            self.actual.reserved()
        }
    }
    struct LeasedAlignedBuffer {
        aligned: Buffer,
        dropped: Arc<AtomicBool>,
        // Arrow's backing Bytes owner, rather than a parallel batch registry,
        // keeps this original logical lease and its P/W until final buffer Drop.
        _lease: WorkingLease,
    }
    impl AsRef<[u8]> for LeasedAlignedBuffer {
        fn as_ref(&self) -> &[u8] {
            self.aligned.as_slice()
        }
    }
    impl Drop for LeasedAlignedBuffer {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::Release);
        }
    }

    let p = 4 * 1024 * 1024;
    let w = 8 * 1024 * 1024;
    let pool = Arc::new(RegisteredPool {
        actual: GreedyMemoryPool::new(p + w),
        registrations: AtomicUsize::new(0),
    });
    let actual: Arc<dyn MemoryPool> = pool.clone();
    let runtime = RuntimeEnvBuilder::new()
        .with_memory_pool(actual)
        .build_arc()
        .unwrap();
    let weak_runtime = Arc::downgrade(&runtime);
    let current =
        SessionContext::new_with_config_rt(SessionConfig::new().with_batch_size(2), runtime);
    let planning = QueryPlanningOwner::admit(&current.task_ctx(), p).unwrap();
    let dropped = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&dropped);
    // The schema is the existing caller-owned metadata fixture. This case tests
    // alias ownership, not a complete Arrow/schema allocator-admission profile.
    let metadata = schema();
    let fields = Arc::clone(&metadata);
    let source = funded_blocking_batch_source(metadata, w, planning.clone(), move |_, _, owner| {
        // Pay the value Vec, two Arrow internal Bytes Arc controls, the custom
        // bytes::Owned owner, its Arc<bytes::Bytes>, array+later slice Arcs, the
        // batch's one column slot and the producer iterator before constructors.
        // Arrow59.3 Bytes has ptr+len+Deallocation (<=6 usize words), optionally
        // its pool Mutex field; no pool claim/lock is performed by this path.
        let arrow_bytes_upper =
            arc_layout::<([usize; 6], Mutex<Option<Arc<dyn MemoryPool>>>)>().unwrap();
        let custom_owner = Layout::new::<AtomicUsize>()
            .extend(Layout::new::<LeasedAlignedBuffer>())
            .unwrap()
            .0
            .pad_to_align()
            .size();
        let bytes = 2 * std::mem::size_of::<i64>()
            + 2 * arrow_bytes_upper
            + custom_owner
            + arc_layout::<bytes::Bytes>().unwrap()
            + 2 * arc_layout::<Int64Array>().unwrap()
            + std::mem::size_of::<ArrayRef>()
            + std::mem::size_of::<std::iter::Once<Result<RecordBatch>>>();
        let lease = owner
            .reserve(bytes)
            .map_err(FundingError::execution_error)?;
        let aligned = Buffer::from_vec(vec![11_i64, 22_i64]);
        let address = aligned.as_ptr();
        let owned = bytes::Bytes::from_owner(LeasedAlignedBuffer {
            aligned,
            dropped: Arc::clone(&observed),
            _lease: lease,
        });
        let buffer = Buffer::from(owned);
        assert_eq!(
            buffer.as_ptr(),
            address,
            "ownership handoff preserves aligned storage without a copy"
        );
        let column: ArrayRef = Arc::new(Int64Array::new(ScalarBuffer::new(buffer, 0, 2), None));
        let batch = RecordBatch::try_new(Arc::clone(&fields), vec![column])?;
        Ok(Box::new(std::iter::once(Ok(batch))))
    })
    .unwrap();

    let drain = source.drain.clone();
    let mut stream = source.execute(current.task_ctx());
    let batch = stream.next().await.unwrap().unwrap();
    let column = Arc::clone(batch.column(0));
    let clone = Arc::clone(&column);
    let slice = column.slice(1, 1);
    let last = Arc::clone(&slice);
    drop(batch);
    assert!(
        stream.next().await.is_none(),
        "the actual producer reaches EOF"
    );
    drain.close_and_wait().await.unwrap();
    drop(stream);
    drop(source);
    drop(drain);
    drop(planning);
    drop(current);
    assert!(
        weak_runtime.upgrade().is_none(),
        "no external context/runtime owner funds the aliases"
    );
    assert_eq!(
        column
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .values()
            .as_ref(),
        &[11, 22]
    );
    assert_eq!(
        slice
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .values()
            .as_ref(),
        &[22]
    );
    assert_eq!(pool.reserved(), p + w);
    assert_eq!(pool.registrations.load(Ordering::Acquire), 2);
    assert!(!dropped.load(Ordering::Acquire));
    drop(column);
    assert_eq!(
        clone
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .values()
            .as_ref(),
        &[11, 22]
    );
    assert_eq!(pool.reserved(), p + w);
    assert_eq!(pool.registrations.load(Ordering::Acquire), 2);
    assert!(!dropped.load(Ordering::Acquire));
    drop(clone);
    assert_eq!(
        pool.reserved(),
        p + w,
        "the sliced buffer alone retains both charges"
    );
    assert_eq!(pool.registrations.load(Ordering::Acquire), 2);
    assert!(!dropped.load(Ordering::Acquire));
    drop(slice);
    assert_eq!(
        last.as_any().downcast_ref::<Int64Array>().unwrap().value(0),
        22
    );
    assert_eq!(pool.reserved(), p + w);
    assert_eq!(pool.registrations.load(Ordering::Acquire), 2);
    assert!(!dropped.load(Ordering::Acquire));
    drop(last);
    assert!(dropped.load(Ordering::Acquire));
    assert_eq!(pool.reserved(), 0);
    assert_eq!(pool.registrations.load(Ordering::Acquire), 0);
}

fn empty_task(
    _: usize,
    _: ScanCheckpoint,
    _: QueryWorkingOwner,
    _: &Arc<TaskContext>,
) -> Result<BlockingBatches> {
    Ok(Box::new(std::iter::empty()))
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn exact_task_factory_declaration_quote_is_allocation_free_and_one_less_precedes_initialization() {
    type TaskFactory =
        fn(usize, ScanCheckpoint, QueryWorkingOwner, &Arc<TaskContext>) -> Result<BlockingBatches>;
    let (pool, current) = context(64 * 1024);
    let (declaration, observed) =
        crate::funding_test_alloc::measure(funded_task_source_declaration_bytes::<TaskFactory>);
    assert_eq!(observed.calls, 0);
    let declaration = declaration.unwrap();
    let required = QueryPlanningOwner::control_bytes().unwrap() + declaration;
    for p in [required - 1, required] {
        let planning = QueryPlanningOwner::admit(&current.task_ctx(), p).unwrap();
        let before = FUNDED_DECLARATION_INITIALIZATIONS.with(std::cell::Cell::get);
        let factory: TaskFactory = empty_task;
        let result = funded_task_source(schema(), 16 * 1024, planning.clone(), None, factory);
        if p < required {
            assert!(result.is_err());
            assert_eq!(
                FUNDED_DECLARATION_INITIALIZATIONS.with(std::cell::Cell::get),
                before
            );
        } else {
            let source = result.unwrap();
            assert_eq!(
                FUNDED_DECLARATION_INITIALIZATIONS.with(std::cell::Cell::get),
                before + 1
            );
            drop(source);
        }
        drop(planning);
        assert_eq!(pool.reserved(), 0);
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn task_factory_receives_the_exact_executing_arc_and_original_w_only_after_exact_admission() {
    let required = funded_source_execution_control_bytes().unwrap();
    for w in [required - 1, required] {
        let (pool, current) = context(64 * 1024);
        let task = current.task_ctx();
        let expected = Arc::downgrade(&task);
        let released = expected.clone();
        let planning = QueryPlanningOwner::admit(&task, 16 * 1024).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        let source = funded_task_source(
            schema(),
            w,
            planning.clone(),
            None,
            move |_, checkpoint, owner, actual| {
                checkpoint()?;
                assert!(Arc::ptr_eq(actual, &expected.upgrade().unwrap()));
                owner.validate_resource_context(actual).unwrap();
                observed.fetch_add(1, Ordering::Relaxed);
                Ok(Box::new(std::iter::empty()))
            },
        )
        .unwrap();
        let before = FUNDED_DRIVER_CONSTRUCTIONS.with(std::cell::Cell::get);
        let mut stream = source.execute(task);
        if w < required {
            assert!(stream.next().await.unwrap().is_err());
            assert_eq!(calls.load(Ordering::Relaxed), 0);
            assert_eq!(
                FUNDED_DRIVER_CONSTRUCTIONS.with(std::cell::Cell::get),
                before
            );
        } else {
            assert!(stream.next().await.is_none());
            assert_eq!(calls.load(Ordering::Relaxed), 1);
            assert_eq!(
                FUNDED_DRIVER_CONSTRUCTIONS.with(std::cell::Cell::get),
                before + 1
            );
        }
        source.drain.close_and_wait().await.unwrap();
        drop(stream);
        assert!(
            released.upgrade().is_none(),
            "actual producer task Arc drains before its registration"
        );
        drop(source);
        drop(planning);
        assert_eq!(pool.reserved(), 0);
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn running_task_factory_holds_actual_context_until_its_real_blocking_cleanup() {
    let (pool, current) = context(128 * 1024);
    let task = current.task_ctx();
    let weak = Arc::downgrade(&task);
    let expected = weak.clone();
    let planning = QueryPlanningOwner::admit(&task, 32 * 1024).unwrap();
    let (entered, received) = std::sync::mpsc::sync_channel(1);
    let (release, waiting) = std::sync::mpsc::sync_channel(1);
    let waiting = Mutex::new(waiting);
    let source = funded_task_source(
        schema(),
        32 * 1024,
        planning.clone(),
        None,
        move |_, _, _, actual| {
            assert!(Arc::ptr_eq(actual, &expected.upgrade().unwrap()));
            entered.send(()).unwrap();
            waiting.lock().unwrap().recv().unwrap();
            Ok(Box::new(std::iter::empty()))
        },
    )
    .unwrap();
    let stream = source.execute(task);
    tokio::task::spawn_blocking(move || received.recv().unwrap())
        .await
        .unwrap();
    source.drain.request_close().unwrap();
    drop(stream);
    assert!(
        weak.upgrade().is_some(),
        "closing the consumer is not producer cleanup"
    );
    release.send(()).unwrap();
    source.drain.close_and_wait().await.unwrap();
    assert!(weak.upgrade().is_none());
    drop(source);
    drop(planning);
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn execution_control_prior_quote_allocates_nothing_and_creates_no_registration() {
    let (pool, _) = context(64 * 1024);
    let quote: fn() -> std::result::Result<usize, FundingError> =
        funded_source_execution_control_bytes;
    let (bytes, observed) = crate::funding_test_alloc::measure(quote);
    assert!(bytes.unwrap() > 0);
    assert_eq!(observed.calls, 0);
    assert_eq!(pool.reserved(), 0);
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[test]
fn never_entered_queued_task_keeps_actual_context_until_aborted_consumer_and_drain_finish() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let busy = Arc::new(Notify::new());
    let release = Arc::new(AtomicBool::new(false));
    let blocker = {
        let busy = busy.clone();
        let release = release.clone();
        runtime.spawn_blocking(move || {
            busy.notify_one();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !release.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        })
    };
    runtime.block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(5), busy.notified())
            .await
            .unwrap();
        let (pool, current) = context(128 * 1024);
        let task = current.task_ctx();
        let weak = Arc::downgrade(&task);
        let planning = QueryPlanningOwner::admit(&task, 32 * 1024).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let entered = calls.clone();
        let source = funded_task_source(
            schema(),
            32 * 1024,
            planning.clone(),
            None,
            move |_, _, _, _| {
                entered.fetch_add(1, Ordering::Relaxed);
                Ok(Box::new(std::iter::empty()))
            },
        )
        .unwrap();
        let stream = source.execute(task);
        let consumer = tokio::spawn(async move { stream.collect::<Vec<_>>().await });
        consumer.abort();
        assert!(consumer.await.unwrap_err().is_cancelled());
        let mut closing = Box::pin(source.drain.close_and_wait());
        assert!(
            futures_util::poll!(closing.as_mut()).is_pending(),
            "a real occupied blocking worker leaves this producer queued and registered"
        );
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        assert!(
            weak.upgrade().is_some(),
            "consumer abort does not drop queued task identity"
        );
        assert_eq!(pool.reserved(), 64 * 1024);
        release.store(true, Ordering::Release);
        tokio::time::timeout(std::time::Duration::from_secs(5), closing)
            .await
            .unwrap()
            .unwrap();
        blocker.await.unwrap();
        assert_eq!(
            calls.load(Ordering::Relaxed),
            0,
            "closed queued producer never calls factory"
        );
        assert!(
            weak.upgrade().is_none(),
            "actual queued closure cleanup drops the task Arc"
        );
        assert_eq!(pool.reserved(), 32 * 1024);
        drop(source);
        drop(planning);
        assert_eq!(pool.reserved(), 0);
    });
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn last_factory_capture_drop_panic_releases_actual_task_before_w_and_registrations() {
    use std::sync::Weak;
    use std::time::Duration;

    #[derive(Default)]
    struct ReleaseOrder {
        task: Mutex<Option<Weak<TaskContext>>>,
        drain: Mutex<Option<Weak<DrainState>>>,
        factory_drops: AtomicUsize,
        working_releases: AtomicUsize,
        task_gone_at_working_release: AtomicBool,
        active_at_working_release: AtomicUsize,
        planning_releases: AtomicUsize,
        task_gone_at_planning_release: AtomicBool,
        drain_gone_at_planning_release: AtomicBool,
        registrations: AtomicUsize,
    }
    impl fmt::Debug for ReleaseOrder {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("factory-drop-unwind-release-order")
        }
    }
    impl ReleaseOrder {
        fn task_is_gone(&self) -> bool {
            self.task
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|task| task.upgrade().is_none())
        }
        fn active(&self) -> Option<usize> {
            let drain = self.drain.lock().unwrap().as_ref()?.upgrade()?;
            let active = *drain.active.lock().unwrap();
            Some(active)
        }
        fn drain_is_gone(&self) -> bool {
            self.drain
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|drain| drain.upgrade().is_none())
        }
    }
    #[derive(Debug)]
    struct OrderedPool {
        actual: GreedyMemoryPool,
        order: Arc<ReleaseOrder>,
    }
    impl fmt::Display for OrderedPool {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("factory-drop-unwind-pool")
        }
    }
    impl MemoryPool for OrderedPool {
        fn name(&self) -> &str {
            "factory-drop-unwind-pool"
        }
        fn register(&self, consumer: &MemoryConsumer) {
            self.actual.register(consumer);
            self.order.registrations.fetch_add(1, Ordering::AcqRel);
        }
        fn unregister(&self, consumer: &MemoryConsumer) {
            self.actual.unregister(consumer);
            self.order.registrations.fetch_sub(1, Ordering::AcqRel);
        }
        fn grow(&self, reservation: &MemoryReservation, bytes: usize) {
            self.actual.grow(reservation, bytes);
        }
        fn shrink(&self, reservation: &MemoryReservation, bytes: usize) {
            // Record only: never assert/panic in a hook already running during
            // unwind. The test makes all assertions after real cleanup drains.
            if bytes != 0 {
                match reservation.consumer().name() {
                    "SourceExecutionW" => {
                        self.order.working_releases.fetch_add(1, Ordering::AcqRel);
                        self.order
                            .task_gone_at_working_release
                            .store(self.order.task_is_gone(), Ordering::Release);
                        self.order
                            .active_at_working_release
                            .store(self.order.active().unwrap_or(usize::MAX), Ordering::Release);
                    }
                    "SourcePlanningP" => {
                        self.order.planning_releases.fetch_add(1, Ordering::AcqRel);
                        self.order
                            .task_gone_at_planning_release
                            .store(self.order.task_is_gone(), Ordering::Release);
                        self.order
                            .drain_gone_at_planning_release
                            .store(self.order.drain_is_gone(), Ordering::Release);
                    }
                    _ => (),
                }
            }
            self.actual.shrink(reservation, bytes);
        }
        fn try_grow(&self, reservation: &MemoryReservation, bytes: usize) -> Result<()> {
            self.actual.try_grow(reservation, bytes)
        }
        fn reserved(&self) -> usize {
            self.actual.reserved()
        }
    }
    struct PanicOnLastFactoryDrop {
        order: Arc<ReleaseOrder>,
        entered: Arc<Notify>,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
    }
    impl PanicOnLastFactoryDrop {
        fn wait(&self) {
            self.entered.notify_one();
            self.release
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }
    }
    impl Drop for PanicOnLastFactoryDrop {
        fn drop(&mut self) {
            self.order.factory_drops.fetch_add(1, Ordering::AcqRel);
            panic!("original last factory capture destructor panic");
        }
    }

    // Both funded signatures share this exact producer cleanup. No alternate
    // task, queued producer or synthetic Drop-only stand-in is invoked here.
    for fn4 in [false, true] {
        let p = 32 * 1024;
        let w = 32 * 1024;
        let order = Arc::new(ReleaseOrder::default());
        let pool = Arc::new(OrderedPool {
            actual: GreedyMemoryPool::new(p + w),
            order: order.clone(),
        });
        let actual: Arc<dyn MemoryPool> = pool.clone();
        let runtime = RuntimeEnvBuilder::new()
            .with_memory_pool(actual)
            .build_arc()
            .unwrap();
        let current =
            SessionContext::new_with_config_rt(SessionConfig::new().with_batch_size(2), runtime);
        let task = current.task_ctx();
        let weak_task = Arc::downgrade(&task);
        *order.task.lock().unwrap() = Some(weak_task.clone());
        let planning = QueryPlanningOwner::admit(&task, p).unwrap();
        let entered = Arc::new(Notify::new());
        let (release, waiting) = std::sync::mpsc::sync_channel(1);
        let factory = PanicOnLastFactoryDrop {
            order: order.clone(),
            entered: entered.clone(),
            release: Mutex::new(waiting),
        };
        let expected = weak_task.clone();
        let source = if fn4 {
            funded_task_source(
                schema(),
                w,
                planning.clone(),
                None,
                move |_, _, _, actual| {
                    assert!(Arc::ptr_eq(actual, &expected.upgrade().unwrap()));
                    factory.wait();
                    Ok(Box::new(std::iter::empty()))
                },
            )
            .unwrap()
        } else {
            funded_blocking_batch_source(schema(), w, planning.clone(), move |_, _, _| {
                factory.wait();
                Ok(Box::new(std::iter::empty()))
            })
            .unwrap()
        };
        let drain = source.drain.clone();
        *order.drain.lock().unwrap() = Some(Arc::downgrade(&drain.state));
        let stream = source.execute(task);
        tokio::time::timeout(Duration::from_secs(5), entered.notified())
            .await
            .unwrap();
        assert_eq!(pool.reserved(), p + w);
        assert_eq!(order.registrations.load(Ordering::Acquire), 2);
        assert!(weak_task.upgrade().is_some());
        // Only the producer's Arc<Factory> now owns the Drop-panic capture.
        // Drop its stream W too, so the observed W release is the real last one.
        drop(source);
        drop(planning);
        drop(stream);
        let mut closing = Box::pin(drain.close_and_wait());
        assert!(futures_util::poll!(closing.as_mut()).is_pending());
        assert_eq!(order.factory_drops.load(Ordering::Acquire), 0);
        assert!(
            weak_task.upgrade().is_some(),
            "running callback has not cleaned up"
        );
        release.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(5), closing)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            order.factory_drops.load(Ordering::Acquire),
            1,
            "the actual last factory capture panicked"
        );
        assert_eq!(order.working_releases.load(Ordering::Acquire), 1);
        assert!(
            order.task_gone_at_working_release.load(Ordering::Acquire),
            "Task Arc must die before actual W refund even on factory Drop unwind"
        );
        assert_eq!(
            order.active_at_working_release.load(Ordering::Acquire),
            1,
            "registration outlives task and W cleanup"
        );
        assert_eq!(order.active(), Some(0));
        assert!(weak_task.upgrade().is_none());
        assert_eq!(
            pool.reserved(),
            p,
            "last real drain alias still retains original P"
        );
        assert_eq!(order.registrations.load(Ordering::Acquire), 1);
        assert_eq!(order.planning_releases.load(Ordering::Acquire), 0);
        drop(drain);
        assert_eq!(order.planning_releases.load(Ordering::Acquire), 1);
        assert!(order.task_gone_at_planning_release.load(Ordering::Acquire));
        assert!(order.drain_gone_at_planning_release.load(Ordering::Acquire));
        assert_eq!(order.registrations.load(Ordering::Acquire), 0);
        assert_eq!(pool.reserved(), 0);
    }
}
