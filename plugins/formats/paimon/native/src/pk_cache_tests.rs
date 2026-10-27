//! Isolated value/funding units using the real funded driver. They grant no
//! captured member, source, Job, physical-reader or native row authority.
use super::*;
use datafusion::arrow::array::{ArrayRef, Int8Array, Int32Array, Int64Array, StringArray};
use datafusion::arrow::buffer::{Buffer, OffsetBuffer};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::execution::config::SessionConfig;
use datafusion::execution::context::SessionContext;
use datafusion::execution::memory_pool::{GreedyMemoryPool, MemoryPool};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::physical_plan::common::collect;
use prisena_plugin_sdk::blocking_source::{
    BlockingBatches, funded_blocking_batch_source, funded_source_execution_control_bytes,
};
use prisena_plugin_sdk::query_funding::QueryPlanningOwner;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

const P: usize = 1024 * 1024;
const PHYSICAL_FIXTURE: usize = 256 * 1024;
fn columns() -> [merge::Column; 2] {
    [
        merge::Column {
            kind: merge::Kind::Int,
            nullable: false,
        },
        merge::Column {
            kind: merge::Kind::String,
            nullable: true,
        },
    ]
}
fn mapping() -> Mapping {
    let mut values = [0; COLUMNS];
    values[0] = 3;
    values[1] = 4;
    Mapping {
        key: 0,
        sequence: 1,
        kind: 2,
        values,
        source_columns: {
            let mut c = [merge::Column {
                kind: merge::Kind::Unsupported,
                nullable: true,
            }; COLUMNS];
            c[..2].copy_from_slice(&columns());
            c
        },
        source_count: 2,
        target_reads: {
            let mut r = [FieldRead::MissingNull; COLUMNS];
            r[0] = FieldRead::Identity { file_field: 0 };
            r[1] = FieldRead::Identity { file_field: 1 };
            r
        },
        target_count: 2,
        selected_count: 5,
    }
}
fn live() -> Result<(), Infallible> {
    Ok(())
}
async fn with_working<F: Fn(&QueryWorkingOwner) + Send + Sync + 'static>(bytes: usize, action: F) {
    with_target(bytes, 8192, action).await;
}
async fn with_target<F: Fn(&QueryWorkingOwner) + Send + Sync + 'static>(
    bytes: usize,
    target: usize,
    action: F,
) {
    let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(P + bytes));
    let runtime = RuntimeEnvBuilder::new()
        .with_memory_pool(Arc::clone(&pool))
        .build_arc()
        .unwrap();
    let context =
        SessionContext::new_with_config_rt(SessionConfig::new().with_batch_size(target), runtime);
    let planning = QueryPlanningOwner::admit(&context.task_ctx(), P).unwrap();
    let metadata = planning.reserve(64 * 1024).unwrap();
    let schema = Arc::new(Schema::new(vec![Field::new(
        "unit",
        DataType::Int32,
        false,
    )]));
    let source = funded_blocking_batch_source(
        schema,
        bytes,
        planning.clone(),
        move |batch_rows, _, working| -> datafusion::common::Result<BlockingBatches> {
            assert_eq!(batch_rows, target);
            action(&working);
            Ok(Box::new(std::iter::empty()))
        },
    )
    .unwrap();
    assert!(
        collect(source.execute(context.task_ctx()))
            .await
            .unwrap()
            .is_empty()
    );
    source.drain.close_and_wait().await.unwrap();
    drop(source);
    drop(metadata);
    drop(planning);
    drop(context);
    assert_eq!(
        pool.reserved(),
        0,
        "actual isolated pool must return P+W after drain"
    );
}
fn working_bytes() -> usize {
    quote(&columns()).unwrap().requested_storage_bytes
        + super::super::pk_output::maximum_storage_bytes(&columns()).unwrap()
        + PHYSICAL_FIXTURE
        + funded_source_execution_control_bytes().unwrap()
        + 4096
}
#[derive(Default)]
struct Observed {
    live: AtomicUsize,
    paid_drops: AtomicUsize,
    early: AtomicUsize,
}
struct Raw {
    buffer: Buffer,
    observed: Arc<Observed>,
}
impl AsRef<[u8]> for Raw {
    fn as_ref(&self) -> &[u8] {
        self.buffer.as_slice()
    }
}
impl Drop for Raw {
    fn drop(&mut self) {
        self.observed.live.fetch_sub(1, Ordering::AcqRel);
    }
}
struct Physical {
    observed: Arc<Observed>,
    _storage: WorkingLease,
}
impl Drop for Physical {
    fn drop(&mut self) {
        if self.observed.live.load(Ordering::Acquire) != 0 {
            self.observed.early.fetch_add(1, Ordering::AcqRel);
        }
        self.observed.paid_drops.fetch_add(1, Ordering::AcqRel);
    }
}
fn batch(
    working: &QueryWorkingOwner,
    observed: &Arc<Observed>,
    keys: &[i32],
    sequences: &[i64],
    kinds: &[i8],
    logical_keys: &[Option<i32>],
    texts: &[Option<&str>],
    first: u64,
) -> LeasedBatch<Physical> {
    // Caller-paid literal fixture allowance, not a production decoder quote.
    let storage = working.reserve(PHYSICAL_FIXTURE).unwrap();
    let strings = StringArray::from(texts.to_vec());
    observed.live.fetch_add(1, Ordering::AcqRel);
    let values = Buffer::from(bytes::Bytes::from_owner(Raw {
        buffer: strings.values().clone(),
        observed: Arc::clone(observed),
    }));
    let strings = StringArray::try_new(
        OffsetBuffer::new(strings.offsets().inner().clone()),
        values,
        strings.nulls().cloned(),
    )
    .unwrap();
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(Int32Array::from(keys.to_vec())),
        Arc::new(Int64Array::from(sequences.to_vec())),
        Arc::new(Int8Array::from(kinds.to_vec())),
        Arc::new(Int32Array::from(logical_keys.to_vec())),
        Arc::new(strings),
    ];
    let schema = Arc::new(Schema::new(vec![
        Field::new("key", DataType::Int32, false),
        Field::new("sequence", DataType::Int64, false),
        Field::new("kind", DataType::Int8, false),
        Field::new("id", DataType::Int32, true),
        Field::new("value", DataType::Utf8, true),
    ]));
    LeasedBatch::from_parts((
        RecordBatch::try_new(schema, arrays).unwrap(),
        first,
        Physical {
            observed: Arc::clone(observed),
            _storage: storage,
        },
    ))
}

#[tokio::test]
async fn copied_utf8_and_full_global_merge_outlive_original_physical_payload_payment() {
    with_working(working_bytes(), |working| {
        let observed = Arc::new(Observed::default());
        let mut cache = Cache::new(&columns(), 0, 1, working).unwrap();
        let mut work = Work::new(WORK).unwrap();
        let map = mapping();
        cache
            .ingest(
                batch(
                    working,
                    &observed,
                    &[1, 2, 1],
                    &[1, 2, 3],
                    &[0, 0, 2],
                    &[Some(1), Some(2), Some(1)],
                    &[Some("old"), Some("gone"), Some("new中🚀")],
                    0,
                ),
                &map,
                0,
                &mut work,
                &mut live,
            )
            .unwrap();
        assert_eq!(observed.live.load(Ordering::Acquire), 0);
        assert_eq!(observed.paid_drops.load(Ordering::Acquire), 1);
        assert_eq!(observed.early.load(Ordering::Acquire), 0);
        assert_eq!(cache.winner_count(), None);
        cache
            .ingest(
                batch(working, &observed, &[2], &[4], &[3], &[None], &[None], 3),
                &map,
                0,
                &mut work,
                &mut live,
            )
            .unwrap();
        cache
            .complete_file(0, 4, Some(4), &mut work, &mut live)
            .unwrap();
        let stats = cache.finish(&mut work, &mut live).unwrap();
        assert_eq!(stats.supplied_rows, 4);
        assert_eq!(stats.logical_adds, 1);
        assert_eq!(cache.winner_count(), Some(1));
        let row = cache.winner(0).unwrap();
        assert_eq!(
            (
                row.key,
                row.sequence,
                row.kind,
                row.file,
                row.physical_ordinal
            ),
            (1, 3, 2, 0, 2)
        );
        assert!(matches!(
            cache.winner_value(0, 1),
            Some(merge::Value::String("new中🚀"))
        ));
        assert!(
            work.used() > 0 && work.used() < 64 * 1024 * 1024,
            "successful actual merge work is debited, not a fresh full quota"
        );
        assert!(Cache::control_bytes() > 0);
        assert_eq!(observed.paid_drops.load(Ordering::Acquire), 2);
        assert_eq!(observed.early.load(Ordering::Acquire), 0);
    })
    .await;
}

#[tokio::test]
async fn physical_omission_wrong_eof_and_post_error_reuse_cannot_publish_winners() {
    with_working(working_bytes(), |working| {
        for mode in 0..3 {
            let mut cache =
                Cache::new(&columns(), 0, if mode == 0 { 2 } else { 1 }, working).unwrap();
            let mut work = Work::new(WORK).unwrap();
            let observed = Arc::new(Observed::default());
            cache
                .ingest(
                    batch(
                        working,
                        &observed,
                        &[1],
                        &[0],
                        &[0],
                        &[Some(1)],
                        &[Some("a")],
                        0,
                    ),
                    &mapping(),
                    0,
                    &mut work,
                    &mut live,
                )
                .unwrap();
            if mode == 2 {
                assert!(matches!(
                    cache.complete_file(0, 1, Some(2), &mut work, &mut live),
                    Err(Error::Invalid("physical EOF/count"))
                ));
            } else if mode == 1 {
                assert!(matches!(
                    cache.complete_file(0, 2, Some(2), &mut work, &mut live),
                    Err(Error::Invalid("physical EOF/count"))
                ));
            } else {
                cache
                    .complete_file(0, 1, Some(1), &mut work, &mut live)
                    .unwrap();
            }
            assert!(cache.finish(&mut work, &mut live).is_err());
            assert_eq!(cache.winner_count(), None);
            assert!(matches!(
                cache.finish(&mut work, &mut live),
                Err(Error::Invalid("cache phase"))
            ));
        }
    })
    .await;
}

#[tokio::test]
async fn malformed_kind_or_mapping_refuses_and_drops_actual_input_before_payment() {
    with_working(working_bytes(), |working| {
        for mode in 0..3 {
            let observed = Arc::new(Observed::default());
            let mut cache = Cache::new(&columns(), 0, 1, working).unwrap();
            let mut work = Work::new(WORK).unwrap();
            let mut map = mapping();
            if mode == 1 {
                map.kind = 34;
            }
            if mode == 2 {
                map.kind = map.key;
            }
            let result = cache.ingest(
                batch(
                    working,
                    &observed,
                    &[1],
                    &[0],
                    &[if mode == 0 { 4 } else { 0 }],
                    &[Some(1)],
                    &[Some("a")],
                    0,
                ),
                &map,
                0,
                &mut work,
                &mut live,
            );
            assert!(matches!(result, Err(Error::Invalid(_))));
            assert_eq!(cache.winner_count(), None);
            assert_eq!(observed.paid_drops.load(Ordering::Acquire), 1);
            assert_eq!(observed.early.load(Ordering::Acquire), 0);
        }
    })
    .await;
}

#[tokio::test]
async fn exact_original_w_cache_request_and_one_less_precede_all_heap_constructors() {
    with_working(working_bytes(), |working| {
        let quote = quote(&columns()).unwrap();
        assert!(quote.temporary_view_bytes > 0);
        assert_eq!(quote.cell_slots, ROWS * 2);
        assert_eq!(quote.text_bytes, VALUE_BYTES);
        for less in [true, false] {
            let available = quote.requested_storage_bytes - usize::from(less);
            let ballast = working
                .reserve(
                    working_bytes() - funded_source_execution_control_bytes().unwrap() - available,
                )
                .unwrap();
            let (result, trace) =
                super::super::append_test_alloc::capture(|| Cache::new(&columns(), 0, 0, working));
            if less {
                assert!(matches!(
                    result,
                    Err(Error::Funding(FundingError::Capacity))
                ));
                assert_eq!(trace.count, 0);
            } else {
                let cache = result.unwrap();
                assert!(trace.peak <= quote.requested_storage_bytes);
                drop(cache);
            }
            drop(ballast);
        }
    })
    .await;
}

#[tokio::test]
async fn same_rank_unequal_adds_and_invalid_surviving_keys_return_no_prefix() {
    with_working(working_bytes(), |working| {
        for mismatch in [false, true] {
            let observed = Arc::new(Observed::default());
            let mut cache = Cache::new(&columns(), 0, 1, working).unwrap();
            let mut work = Work::new(WORK).unwrap();
            let keys = if mismatch {
                vec![Some(2), Some(2)]
            } else {
                vec![Some(1), Some(1)]
            };
            cache
                .ingest(
                    batch(
                        working,
                        &observed,
                        &[1, 1],
                        &[1, 1],
                        &[0, 2],
                        &keys,
                        &[Some("A"), Some(if mismatch { "A" } else { "B" })],
                        0,
                    ),
                    &mapping(),
                    0,
                    &mut work,
                    &mut live,
                )
                .unwrap();
            cache
                .complete_file(0, 2, None, &mut work, &mut live)
                .unwrap();
            if mismatch {
                assert!(matches!(
                    cache.finish(&mut work, &mut live),
                    Err(Error::Invalid("surviving logical/stored key"))
                ));
            } else {
                assert!(matches!(
                    cache.finish(&mut work, &mut live),
                    Err(Error::Merge(merge::Refusal::AmbiguousEqualSequence))
                ));
            }
            assert_eq!(cache.winner_count(), None);
        }
    })
    .await;
}

#[tokio::test]
async fn every_cache_and_merge_checkpoint_returns_the_original_owning_cause_without_results() {
    with_working(working_bytes(), |working| {
        let observed = Arc::new(Observed::default());
        let mut cache = Cache::new(&columns(), 0, 1, working).unwrap();
        let mut work = Work::new(WORK).unwrap();
        let mut checkpoints = 0;
        let mut count = || {
            checkpoints += 1;
            Ok::<_, Box<u64>>(())
        };
        cache
            .ingest(
                batch(
                    working,
                    &observed,
                    &[1, 1, 2],
                    &[0, 0, 1],
                    &[0, 2, 0],
                    &[Some(1), Some(1), Some(2)],
                    &[Some("same中🚀"), Some("same中🚀"), Some("other")],
                    0,
                ),
                &mapping(),
                0,
                &mut work,
                &mut count,
            )
            .unwrap();
        cache
            .complete_file(0, 3, Some(3), &mut work, &mut count)
            .unwrap();
        cache.finish(&mut work, &mut count).unwrap();
        drop(cache);
        for stop in 0..checkpoints {
            let observed = Arc::new(Observed::default());
            let mut cache = Cache::new(&columns(), 0, 1, working).unwrap();
            let mut work = Work::new(WORK).unwrap();
            let cause = Box::new(77u64);
            let pointer = &*cause as *const u64;
            let mut cause = Some(cause);
            let mut current = 0;
            let mut checkpoint = || {
                let ordinal = current;
                current += 1;
                if ordinal == stop {
                    Err(cause.take().unwrap())
                } else {
                    Ok(())
                }
            };
            let result = (|| {
                cache.ingest(
                    batch(
                        working,
                        &observed,
                        &[1, 1, 2],
                        &[0, 0, 1],
                        &[0, 2, 0],
                        &[Some(1), Some(1), Some(2)],
                        &[Some("same中🚀"), Some("same中🚀"), Some("other")],
                        0,
                    ),
                    &mapping(),
                    0,
                    &mut work,
                    &mut checkpoint,
                )?;
                cache.complete_file(0, 3, Some(3), &mut work, &mut checkpoint)?;
                cache.finish(&mut work, &mut checkpoint)
            })();
            match result {
                Err(Error::Interrupted(cause)) => {
                    assert_eq!(&*cause as *const u64, pointer);
                    assert_eq!(*cause, 77);
                }
                other => panic!("checkpoint{stop}: {other:?}"),
            }
            assert_eq!(cache.winner_count(), None, "checkpoint{stop}");
            assert_eq!(observed.live.load(Ordering::Acquire), 0);
            assert_eq!(observed.paid_drops.load(Ordering::Acquire), 1);
            assert_eq!(observed.early.load(Ordering::Acquire), 0);
        }
    })
    .await;
}

#[tokio::test]
async fn partial_copy_unwind_preserves_payload_before_physical_payment_and_poisoned_cache() {
    with_working(working_bytes(), |working| {
        let observed = Arc::new(Observed::default());
        let mut cache = Cache::new(&columns(), 0, 1, working).unwrap();
        let mut work = Work::new(WORK).unwrap();
        let mut steps = 0;
        let input = batch(
            working,
            &observed,
            &[1],
            &[0],
            &[0],
            &[Some(1)],
            &[Some("copy中🚀")],
            0,
        );
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            cache.ingest(input, &mapping(), 0, &mut work, &mut || {
                steps += 1;
                if steps == 11 {
                    panic!("original copy unwind");
                }
                Ok::<_, Infallible>(())
            })
        }));
        assert!(result.is_err());
        assert_eq!(cache.winner_count(), None);
        assert_eq!(observed.live.load(Ordering::Acquire), 0);
        assert_eq!(observed.paid_drops.load(Ordering::Acquire), 1);
        assert_eq!(observed.early.load(Ordering::Acquire), 0);
        assert!(matches!(
            cache.complete_file(0, 1, Some(1), &mut work, &mut live),
            Err(Error::Invalid("cache phase"))
        ));
    })
    .await;
}

#[tokio::test]
async fn owned_output_last_raw_alias_keeps_its_independent_original_w_after_cache_drop() {
    use super::super::pk_output;
    with_working(working_bytes(), |working| {
        for alias in 0..3 {
            let text = "x".repeat(64 * 1024);
            let observed = Arc::new(Observed::default());
            let mut cache = Cache::new(&columns(), 0, 1, working).unwrap();
            let mut work = Work::new(WORK).unwrap();
            cache
                .ingest(
                    batch(
                        working,
                        &observed,
                        &[1, 2],
                        &[0, 1],
                        &[0, 0],
                        &[Some(1), Some(2)],
                        &[Some(&text), None],
                        0,
                    ),
                    &mapping(),
                    0,
                    &mut work,
                    &mut live,
                )
                .unwrap();
            cache
                .complete_file(0, 2, Some(2), &mut work, &mut live)
                .unwrap();
            cache.finish(&mut work, &mut live).unwrap();
            let schema = Arc::new(Schema::new(vec![
                Field::new("id", DataType::Int32, false),
                Field::new("value", DataType::Utf8, true),
            ]));
            let raw_quote =
                pk_output::requested_storage_bytes(&cache, 0, 2, &schema, &mut work, &mut live)
                    .unwrap();
            let batch = pk_output::build(
                &cache,
                0,
                2,
                Arc::clone(&schema),
                working,
                &mut work,
                &mut live,
            )
            .unwrap();
            let strings = batch
                .column(1)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            assert_eq!(strings.value(0), text);
            assert!(strings.is_null(1));
            let retained = match alias {
                0 => strings.values().slice_with_length(0, 0),
                1 => strings.offsets().inner().inner().clone(),
                _ => strings.nulls().unwrap().inner().inner().clone(),
            };
            drop(batch);
            drop(schema);
            drop(cache);
            assert!(
                raw_quote > 32 * 1024,
                "large literal payload dominates wrapper controls"
            );
            let remaining = working_bytes() - funded_source_execution_control_bytes().unwrap();
            assert!(
                matches!(
                    working.reserve(remaining - raw_quote + 1),
                    Err(FundingError::Capacity)
                ),
                "original raw payment must remain, not merely small wrapper credit"
            );
            drop(retained);
            let returned = working.reserve(remaining).unwrap();
            drop(returned);
            assert!(pk_output::control_bytes() > 0);
            assert_eq!(observed.early.load(Ordering::Acquire), 0);
        }
    })
    .await;
}

#[tokio::test]
async fn owned_output_quote_one_less_refuses_before_constructor_requests() {
    use super::super::pk_output;
    with_working(working_bytes(), |working| {
        let observed = Arc::new(Observed::default());
        let mut cache = Cache::new(&columns(), 0, 1, working).unwrap();
        let mut work = Work::new(WORK).unwrap();
        cache
            .ingest(
                batch(
                    working,
                    &observed,
                    &[1],
                    &[0],
                    &[0],
                    &[Some(1)],
                    &[Some("中🚀")],
                    0,
                ),
                &mapping(),
                0,
                &mut work,
                &mut live,
            )
            .unwrap();
        cache
            .complete_file(0, 1, Some(1), &mut work, &mut live)
            .unwrap();
        cache.finish(&mut work, &mut live).unwrap();
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int32, false),
            Field::new("value", DataType::Utf8, true),
        ]));
        let raw = pk_output::requested_storage_bytes(&cache, 0, 1, &schema, &mut work, &mut live)
            .unwrap();
        let available = raw - 1;
        let used = quote(&columns()).unwrap().requested_storage_bytes;
        let ballast = working
            .reserve(
                working_bytes()
                    - funded_source_execution_control_bytes().unwrap()
                    - used
                    - available,
            )
            .unwrap();
        let (result, trace) = super::super::append_test_alloc::capture(|| {
            pk_output::build(
                &cache,
                0,
                1,
                Arc::clone(&schema),
                working,
                &mut work,
                &mut live,
            )
        });
        assert!(matches!(
            result,
            Err(Error::Funding(FundingError::Capacity))
        ));
        assert_eq!(trace.count, 0);
        drop(ballast);
    })
    .await;
}

#[tokio::test]
async fn downstream_target_sizes_do_not_change_fixed_256_source_windows_or_lose_rows() {
    use super::super::pk_output;
    let bill = working_bytes();
    for target in [1, 3, 256, 8192] {
        assert_eq!(bill, working_bytes());
        with_target(bill, target, |working| {
            let observed = Arc::new(Observed::default());
            let mut cache = Cache::new(&columns(), 0, 1, working).unwrap();
            let mut work = Work::new(WORK).unwrap();
            for first in [0usize, 256, 512] {
                let n = 256.min(515 - first);
                let keys: Vec<_> = (first..first + n).map(|n| n as i32).collect();
                let sequences = vec![0i64; n];
                let kinds = vec![0i8; n];
                let logical: Vec<_> = keys.iter().copied().map(Some).collect();
                let text = vec![Some("row"); n];
                cache
                    .ingest(
                        batch(
                            working,
                            &observed,
                            &keys,
                            &sequences,
                            &kinds,
                            &logical,
                            &text,
                            first as u64,
                        ),
                        &mapping(),
                        0,
                        &mut work,
                        &mut live,
                    )
                    .unwrap();
            }
            cache
                .complete_file(0, 515, Some(515), &mut work, &mut live)
                .unwrap();
            cache.finish(&mut work, &mut live).unwrap();
            let schema = Arc::new(Schema::new(vec![
                Field::new("id", DataType::Int32, false),
                Field::new("value", DataType::Utf8, true),
            ]));
            let consumer_storage = working.reserve(64 * 1024).unwrap();
            let mut actual = Vec::new();
            let mut sizes = Vec::new();
            for start in [0usize, 256, 512] {
                let n = pk_output::BATCH.min(515 - start);
                let batch = pk_output::build(
                    &cache,
                    start,
                    n,
                    Arc::clone(&schema),
                    working,
                    &mut work,
                    &mut live,
                )
                .unwrap();
                sizes.push(batch.num_rows());
                let id = batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int32Array>()
                    .unwrap();
                actual.extend(id.values().iter().copied());
            }
            assert_eq!(sizes, [256, 256, 3]);
            assert_eq!(actual, (0..515).collect::<Vec<i32>>());
            // A consumer target1 does not become an owned source allocation1.
            assert!(matches!(
                pk_output::requested_storage_bytes(&cache, 0, 1, &schema, &mut work, &mut live),
                Err(Error::Invalid("output shape"))
            ));
            drop(actual);
            drop(sizes);
            drop(consumer_storage);
        })
        .await;
    }
}

#[tokio::test]
async fn owned_utf8_output_work_pays_four_full_passes_and_exact_one_less_boundary() {
    use super::super::pk_output;
    with_working(working_bytes(), |working| {
        let text = "x".repeat(4096);
        let observed = Arc::new(Observed::default());
        let mut cache = Cache::new(&columns(), 0, 1, working).unwrap();
        let mut work = Work::new(WORK).unwrap();
        cache
            .ingest(
                batch(
                    working,
                    &observed,
                    &[1],
                    &[0],
                    &[0],
                    &[Some(1)],
                    &[Some(&text)],
                    0,
                ),
                &mapping(),
                0,
                &mut work,
                &mut live,
            )
            .unwrap();
        cache
            .complete_file(0, 1, Some(1), &mut work, &mut live)
            .unwrap();
        cache.finish(&mut work, &mut live).unwrap();
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int32, false),
            Field::new("value", DataType::Utf8, true),
        ]));
        let before = work.used();
        let output = pk_output::build(
            &cache,
            0,
            1,
            Arc::clone(&schema),
            working,
            &mut work,
            &mut live,
        )
        .unwrap();
        let required = work.used() - before;
        drop(output);
        assert!(
            required >= 4 * text.len() as u64,
            "pinned copy+two try_new+explicit forwarding validation all consume bytes"
        );
        // Independent output-budget replays on the same immutable sealed input;
        // production uses one cumulative Work through input/merge/output.
        for less in [true, false] {
            let mut output_work = Work::new(required - u64::from(less)).unwrap();
            let result = pk_output::build(
                &cache,
                0,
                1,
                Arc::clone(&schema),
                working,
                &mut output_work,
                &mut live,
            );
            if less {
                assert!(matches!(result, Err(Error::Limit("work"))));
            } else {
                assert_eq!(result.unwrap().num_rows(), 1);
            }
            let remaining = working_bytes()
                - funded_source_execution_control_bytes().unwrap()
                - quote(&columns()).unwrap().requested_storage_bytes;
            let returned = working.reserve(remaining).unwrap();
            drop(returned);
        }
    })
    .await;
}

fn normalization_columns() -> [merge::Column; 5] {
    [
        merge::Column {
            kind: merge::Kind::Int,
            nullable: false,
        },
        merge::Column {
            kind: merge::Kind::BigInt,
            nullable: true,
        },
        merge::Column {
            kind: merge::Kind::String,
            nullable: true,
        },
        merge::Column {
            kind: merge::Kind::String,
            nullable: false,
        },
        merge::Column {
            kind: merge::Kind::BigInt,
            nullable: false,
        },
    ]
}
fn normalization_mapping() -> Mapping {
    let mut map = mapping();
    map.values[..3].copy_from_slice(&[3, 4, 5]);
    map.source_columns[..3].copy_from_slice(&[
        merge::Column {
            kind: merge::Kind::Int,
            nullable: false,
        },
        merge::Column {
            kind: merge::Kind::Int,
            nullable: true,
        },
        merge::Column {
            kind: merge::Kind::BigInt,
            nullable: false,
        },
    ]);
    map.source_count = 3;
    map.target_count = 5;
    map.selected_count = 6;
    map.target_reads[..5].copy_from_slice(&[
        FieldRead::Identity { file_field: 0 },
        FieldRead::IntToBigInt { file_field: 1 },
        FieldRead::MissingNull,
        FieldRead::Partition { partition_field: 0 },
        FieldRead::Identity { file_field: 2 },
    ]);
    map
}
fn normalization_batch(
    working: &QueryWorkingOwner,
    quantities: [i32; 2],
    users: [Option<i64>; 2],
) -> LeasedBatch<WorkingLease> {
    // Isolated caller-owned fixture, not a checked physical-file observation.
    let storage = working.reserve(PHYSICAL_FIXTURE).unwrap();
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(Int32Array::from(vec![1, 1])),
        Arc::new(Int64Array::from(vec![0, 5])),
        Arc::new(Int8Array::from(vec![0, 0])),
        Arc::new(Int32Array::from(vec![1, 1])),
        Arc::new(Int32Array::from(quantities.to_vec())),
        Arc::new(Int64Array::from(users.to_vec())),
    ];
    let schema = Arc::new(Schema::new(vec![
        Field::new("_KEY_id", DataType::Int32, false),
        Field::new("_SEQUENCE_NUMBER", DataType::Int64, false),
        Field::new("_VALUE_KIND", DataType::Int8, false),
        Field::new("id", DataType::Int32, false),
        Field::new("quantity", DataType::Int32, true),
        Field::new("version", DataType::Int64, true),
    ]));
    LeasedBatch::from_parts((RecordBatch::try_new(schema, arrays).unwrap(), 0, storage))
}
fn normalization_working_bytes() -> usize {
    quote(&normalization_columns())
        .unwrap()
        .requested_storage_bytes
        + super::super::pk_output::maximum_storage_bytes(&normalization_columns()).unwrap()
        + PHYSICAL_FIXTURE
        + funded_source_execution_control_bytes().unwrap()
        + 4096
}
#[tokio::test]
async fn normalization_uses_owned_target_cells_user_direction_internal_ties_and_partition_groups() {
    with_working(normalization_working_bytes(), |working| {
        for direction in [merge::Direction::Ascending, merge::Direction::Descending] {
            let mut cache = Cache::new(&normalization_columns(), 0, 2, working).unwrap();
            let mut groups = [0; FILES]; groups[1] = 1;
            let mut work = Work::new(WORK).unwrap();
            cache.configure(groups, 2, Some((4, direction)), &mut work, &mut live).unwrap();
            cache.ingest_mapped(normalization_batch(working, [i32::MIN, 7], [Some(10), Some(9)]),
                &normalization_mapping(), &[partition::Value::String("A")], 0, &mut work, &mut live).unwrap();
            cache.complete_file(0, 2, Some(2), &mut work, &mut live).unwrap();
            cache.ingest_mapped(normalization_batch(working, [i32::MAX, 99], [Some(10), Some(10)]),
                &normalization_mapping(), &[partition::Value::String("B")], 1, &mut work, &mut live).unwrap();
            cache.complete_file(1, 2, Some(2), &mut work, &mut live).unwrap();
            let stats = cache.finish(&mut work, &mut live).unwrap();
            assert_eq!((stats.supplied_rows, stats.distinct_keys, stats.logical_adds), (4, 2, 2));
            assert_eq!(cache.winner_count(), Some(2));
            assert_eq!(cache.winner(0).unwrap().file, 0);
            assert_eq!(cache.winner(1).unwrap().file, 1);
            assert!(matches!(cache.winner_value(0, 1), Some(merge::Value::BigInt(v)) if v == if direction == merge::Direction::Ascending { i64::from(i32::MIN) } else { 7 }));
            assert!(matches!(cache.winner_value(1, 1), Some(merge::Value::BigInt(99))));
            assert!(matches!(cache.winner_value(0, 2), Some(merge::Value::Null)));
            assert!(matches!(cache.winner_value(0, 3), Some(merge::Value::String("A"))));
            assert!(matches!(cache.winner_value(1, 3), Some(merge::Value::String("B"))));
            assert_eq!(cache.source_value_bytes, 4 * (4 + 4 + 8));
            assert_eq!(cache.value_bytes, 4 * (4 + 8 + 1 + 8));
            assert!(stats.charged_work_steps < 64 * 1024 * 1024);
        }
    }).await;
}
#[tokio::test]
async fn user_sequence_null_and_group_order_or_missing_eof_cannot_publish_a_prefix() {
    with_working(normalization_working_bytes(), |working| {
        for mode in 0..3 {
            let mut cache = Cache::new(&normalization_columns(), 0, 2, working).unwrap();
            let mut groups = [0; FILES];
            groups[1] = 1;
            let mut work = Work::new(WORK).unwrap();
            cache
                .configure(
                    groups,
                    2,
                    Some((4, merge::Direction::Ascending)),
                    &mut work,
                    &mut live,
                )
                .unwrap();
            let file = if mode == 1 { 1 } else { 0 };
            cache
                .ingest_mapped(
                    normalization_batch(
                        working,
                        [1, 2],
                        [Some(10), if mode == 0 { None } else { Some(10) }],
                    ),
                    &normalization_mapping(),
                    &[partition::Value::String("A")],
                    file,
                    &mut work,
                    &mut live,
                )
                .unwrap();
            cache
                .complete_file(file, 2, Some(2), &mut work, &mut live)
                .unwrap();
            if mode == 1 {
                assert!(matches!(
                    cache.ingest_mapped(
                        normalization_batch(working, [3, 4], [Some(10), Some(10)]),
                        &normalization_mapping(),
                        &[partition::Value::String("B")],
                        0,
                        &mut work,
                        &mut live
                    ),
                    Err(Error::Invalid("noncontiguous partition visit"))
                ));
            } else if mode == 0 {
                cache
                    .complete_file(1, 0, Some(0), &mut work, &mut live)
                    .unwrap();
                assert!(matches!(
                    cache.finish(&mut work, &mut live),
                    Err(Error::Merge(merge::Refusal::UserSequenceNull))
                ));
            } else {
                assert!(matches!(
                    cache.finish(&mut work, &mut live),
                    Err(Error::Invalid("incomplete selected files"))
                ));
            }
            assert_eq!(cache.winner_count(), None);
        }
    })
    .await;
}

fn run_normalized_groups<E, F: FnMut() -> Result<(), E>>(
    cache: &mut Cache,
    working: &QueryWorkingOwner,
    work: &mut Work,
    check: &mut F,
) -> Result<merge::Stats, Error<E>> {
    let mut groups = [0; FILES];
    groups[1] = 1;
    cache.configure(
        groups,
        2,
        Some((4, merge::Direction::Ascending)),
        work,
        check,
    )?;
    for (file, name) in [(0, "A"), (1, "B")] {
        cache.ingest_mapped(
            normalization_batch(working, [1, 2], [Some(10), Some(11)]),
            &normalization_mapping(),
            &[partition::Value::String(name)],
            file,
            work,
            check,
        )?;
        cache.complete_file(file, 2, Some(2), work, check)?;
    }
    cache.finish(work, check)
}
#[tokio::test]
async fn normalized_groups_share_exact_one_less_work_and_preserve_every_typed_interrupt() {
    with_working(normalization_working_bytes(), |working| {
        let configured = || Cache::new(&normalization_columns(), 0, 2, working).unwrap();
        let mut cache = configured();
        let mut work = Work::new(WORK).unwrap();
        let mut calls = 0;
        run_normalized_groups(&mut cache, working, &mut work, &mut || {
            calls += 1;
            Ok::<_, Box<u64>>(())
        })
        .unwrap();
        let required = work.used();
        drop(cache);
        for less in [true, false] {
            let mut cache = configured();
            let mut work = Work::new(required - u64::from(less)).unwrap();
            let result = run_normalized_groups(&mut cache, working, &mut work, &mut live);
            assert_eq!(result.is_ok(), !less, "no per-file/group work reset");
            if less {
                assert_eq!(cache.winner_count(), None);
            }
        }
        for stop in 0..calls {
            let mut cache = configured();
            let mut work = Work::new(WORK).unwrap();
            let mut cause = Some(Box::new(912u64));
            let pointer = &**cause.as_ref().unwrap() as *const u64;
            let mut current = 0;
            let result = run_normalized_groups(&mut cache, working, &mut work, &mut || {
                let n = current;
                current += 1;
                if n == stop {
                    Err(cause.take().unwrap())
                } else {
                    Ok(())
                }
            });
            match result {
                Err(Error::Interrupted(cause)) => assert_eq!(&*cause as *const u64, pointer),
                other => panic!("checkpoint {stop}: {other:?}"),
            }
            assert_eq!(cache.winner_count(), None);
        }
    })
    .await;
}

#[tokio::test]
async fn dv_masks_all_row_kinds_after_real_eof_and_preserves_cells_arena_and_raw_totals() {
    with_working(working_bytes(), |working| {
        // An intentionally failed finish poisons its Cache. Retire that complete
        // allocation before constructing the positive cache under the same W.
        {
            let mut incomplete = Cache::new(&columns(), 0, 1, working).unwrap();
            let mut work = Work::new(WORK).unwrap();
            incomplete.require_dv(&mut work, &mut live).unwrap();
            incomplete
                .complete_file(0, 0, Some(0), &mut work, &mut live)
                .unwrap();
            assert!(incomplete.finish(&mut work, &mut live).is_err());
            assert!(
                incomplete
                    .apply_file_mask(0, None, &mut work, &mut live)
                    .is_err()
            );
            assert_eq!(incomplete.winner_count(), None);
        }
        let observed = Arc::new(Observed::default());
        let mut cache = Cache::new(&columns(), 0, 1, working).unwrap();
        let mut work = Work::new(WORK).unwrap();
        cache.require_dv(&mut work, &mut live).unwrap();
        cache
            .ingest(
                batch(
                    working,
                    &observed,
                    &[1, 1],
                    &[1, 2],
                    &[0, 3],
                    &[Some(1), Some(1)],
                    &[Some("older"), None],
                    0,
                ),
                &mapping(),
                0,
                &mut work,
                &mut live,
            )
            .unwrap();
        assert_eq!(cache.raw_rows, 2);
        let cells = cache.cells.len();
        let text = cache.text.len();
        let bytes = cache.value_bytes;
        let source = cache.source_value_bytes;
        cache
            .complete_file(0, 2, Some(2), &mut work, &mut live)
            .unwrap();
        assert_eq!(cache.winner_count(), None);
        let mut mask = [0_u64; ROWS.div_ceil(64)];
        mask[0] = 2;
        cache
            .apply_file_mask(0, Some(&mask), &mut work, &mut live)
            .unwrap();
        assert_eq!(
            (
                cache.raw_rows,
                cache.cells.len(),
                cache.text.len(),
                cache.value_bytes,
                cache.source_value_bytes
            ),
            (2, cells, text, bytes, source)
        );
        assert_eq!(cache.versions.len(), 1);
        assert_eq!(cache.versions[0].physical_ordinal, 0);
        cache.finish(&mut work, &mut live).unwrap();
        assert_eq!(cache.winner_count(), Some(1));
    })
    .await;
}
#[tokio::test]
async fn dv_compaction_cannot_refund_global_raw_row_headroom() {
    with_working(working_bytes(), |working| {
        let observed = Arc::new(Observed::default());
        let mut cache = Cache::new(&columns(), 0, 2, working).unwrap();
        let mut work = Work::new(WORK).unwrap();
        cache.require_dv(&mut work, &mut live).unwrap();
        for group in 0..ROWS / 256 {
            let keys = vec![1; 256];
            let sequences = vec![group as i64; 256];
            let kinds = vec![0; 256];
            let logical = vec![Some(1); 256];
            let values = vec![None; 256];
            cache
                .ingest(
                    batch(
                        working,
                        &observed,
                        &keys,
                        &sequences,
                        &kinds,
                        &logical,
                        &values,
                        (group * 256) as u64,
                    ),
                    &mapping(),
                    0,
                    &mut work,
                    &mut live,
                )
                .unwrap();
        }
        cache
            .complete_file(0, ROWS as u64, Some(ROWS as u64), &mut work, &mut live)
            .unwrap();
        cache
            .apply_file_mask(
                0,
                Some(&[u64::MAX; ROWS.div_ceil(64)]),
                &mut work,
                &mut live,
            )
            .unwrap();
        assert!(cache.versions.is_empty());
        assert_eq!(cache.raw_rows, ROWS);
        assert_eq!(cache.cells.len(), ROWS * 2);
        assert!(matches!(
            cache.ingest(
                batch(working, &observed, &[2], &[0], &[0], &[Some(2)], &[None], 0),
                &mapping(),
                1,
                &mut work,
                &mut live
            ),
            Err(Error::Limit(_))
        ));
        assert_eq!(cache.winner_count(), None);
    })
    .await;
}
#[tokio::test]
async fn dv_rejects_bits_past_measured_eof_and_cancelled_compaction_never_seals() {
    with_working(working_bytes(), |working| {
        for cancel in [false, true] {
            let observed = Arc::new(Observed::default());
            let mut cache = Cache::new(&columns(), 0, 1, working).unwrap();
            let mut work = Work::new(WORK).unwrap();
            cache.require_dv(&mut work, &mut live).unwrap();
            cache
                .ingest(
                    batch(
                        working,
                        &observed,
                        &[1, 2],
                        &[1, 2],
                        &[0, 0],
                        &[Some(1), Some(2)],
                        &[Some("a"), Some("b")],
                        0,
                    ),
                    &mapping(),
                    0,
                    &mut work,
                    &mut live,
                )
                .unwrap();
            cache
                .complete_file(0, 2, None, &mut work, &mut live)
                .unwrap();
            let mut mask = [0_u64; ROWS.div_ceil(64)];
            mask[0] = if cancel { 1 } else { 1 << 63 };
            let mut at = 0;
            let result = cache.apply_file_mask(0, Some(&mask), &mut work, &mut || {
                at += 1;
                if cancel && at == 260 { Err(19) } else { Ok(()) }
            });
            if cancel {
                assert!(matches!(result, Err(Error::Interrupted(19))));
            } else {
                assert!(matches!(
                    result,
                    Err(Error::Invalid("DV bit beyond actual EOF"))
                ));
            }
            assert!(!cache.dv_done[0]);
            assert_eq!(cache.winner_count(), None);
            assert!(cache.finish(&mut work, &mut live).is_err());
        }
    })
    .await;
}

#[tokio::test]
async fn dv_middle_gap_preserves_original_ordinals_and_cell_offsets_through_finish() {
    with_working(working_bytes(), |working| {
        let observed = Arc::new(Observed::default());
        let mut cache = Cache::new(&columns(), 0, 1, working).unwrap();
        let mut work = Work::new(WORK).unwrap();
        cache.require_dv(&mut work, &mut live).unwrap();
        cache
            .ingest(
                batch(
                    working,
                    &observed,
                    &[1, 2, 3],
                    &[1, 2, 3],
                    &[0, 0, 0],
                    &[Some(1), Some(2), Some(3)],
                    &[Some("a"), Some("b"), Some("c")],
                    0,
                ),
                &mapping(),
                0,
                &mut work,
                &mut live,
            )
            .unwrap();
        cache
            .complete_file(0, 3, Some(3), &mut work, &mut live)
            .unwrap();
        let before = (
            cache.raw_rows,
            cache.file_rows[0],
            cache.cells.len(),
            cache.text.len(),
            cache.value_bytes,
            cache.source_value_bytes,
        );
        let original = [cache.versions[0], cache.versions[2]];
        let mut mask = [0_u64; ROWS.div_ceil(64)];
        mask[0] = 1 << 1;
        cache
            .apply_file_mask(0, Some(&mask), &mut work, &mut live)
            .unwrap();
        assert_eq!(cache.versions.len(), 2);
        for (kept, old) in cache.versions.iter().zip(original) {
            assert_eq!(
                (kept.file, kept.physical_ordinal, kept.start),
                (old.file, old.physical_ordinal, old.start)
            );
        }
        assert_eq!(
            (
                cache.versions[0].physical_ordinal,
                cache.versions[1].physical_ordinal
            ),
            (0, 2)
        );
        assert_eq!(
            (
                cache.raw_rows,
                cache.file_rows[0],
                cache.cells.len(),
                cache.text.len(),
                cache.value_bytes,
                cache.source_value_bytes
            ),
            before
        );
        cache.finish(&mut work, &mut live).unwrap();
        assert_eq!(cache.winner_count(), Some(2));
    })
    .await;
}
