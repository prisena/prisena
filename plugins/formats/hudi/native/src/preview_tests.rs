use super::*;

#[test]
fn preview_failures_use_fixed_typed_or_stage_details() {
    let guard = prisena_plugin_sdk::adapter::UnguardedTable;
    let fallback = "The Hudi Preview stream failed while producing a batch";
    let budget = DataFusionError::Context(
        "synthetic engine context".into(),
        Box::new(DataFusionError::ResourcesExhausted(
            "synthetic budget detail".into(),
        )),
    );
    let opaque =
        DataFusionError::External(Box::new(std::io::Error::other("synthetic provider detail")));
    for (cause, explanation) in [
        (
            budget,
            "Managed resources refused the Hudi Preview operation",
        ),
        (opaque, fallback),
    ] {
        let failure = preview_execution_failure(&guard, cause, fallback);
        let expected = AdapterFailure::new("hudiPreviewExecutionFailed", "datafusion")
            .with_static_developer_detail(explanation);
        assert_eq!(failure, expected);
        assert_eq!(
            failure.developer_detail().map(|detail| detail.message()),
            expected.developer_detail().map(|detail| detail.message())
        );
        assert!(!failure.owns_developer_detail());
    }
}

#[test]
fn only_the_explicit_preview_operation_gets_the_finite_profile() {
    let Some(profile) = profile(OPERATION) else {
        panic!("closed profile")
    };
    assert_eq!(profile.resources.memory_bytes(), LOCAL_MEMORY_BYTES);
    assert_eq!(profile.resources.max_active(), 1);
    assert_eq!(profile.execution.executor_threads, 1);
    assert_eq!(profile.execution.target_partitions, 1);
    assert_eq!(profile.execution.batch_size, 1024);
    assert!(profile.execution.enforce_batch_size_in_joins);
    for operation in ["hudi.open.v1", "hudi.query.v1", "parquet.preview.v1", ""] {
        assert!(super::profile(operation).is_none());
    }
}
#[test]
fn window_bounds_include_skip_and_keep_the_requested_limit_exact() {
    let max =
        PhysicalLimits::hudi_v6_cow().footer.max_rows * crate::cow_capture::MAX_SELECTED as u64;
    assert_eq!(checked_window(0, 100, 100).unwrap(), (0, 100));
    assert_eq!(
        checked_window(max - 1, 1, 100).unwrap(),
        ((max - 1) as usize, 1)
    );
    assert!(checked_window(max, 1, 100).is_err());
    assert!(checked_window(u64::MAX, 1, 100).is_err());
    assert!(checked_window(0, 101, 101).is_err());
    assert!(checked_window(0, 0, 100).is_err());
    assert!(checked_window(0, 2, 1).is_err());
}
#[test]
fn private_request_is_closed_and_has_no_sql_or_source_override() {
    assert_eq!(serde_json::from_str::<Request>("{}").unwrap().slice, None);
    assert_eq!(
        serde_json::from_str::<Request>(r#"{"slice":3}"#)
            .unwrap()
            .slice,
        Some(3)
    );
    for source in [
        r#"{"sql":"select 1"}"#,
        r#"{"source":"/tmp/table"}"#,
        r#"{"limit":1}"#,
        r#"{"slice":-1}"#,
        r#"{"slice":"0"}"#,
        r#"{"slice":0,"file":0}"#,
    ] {
        assert!(serde_json::from_str::<Request>(source).is_err());
    }
}

// These are real SDK P/W pool and container-Layout component tests. Their input
// arrays are ordinary prebuilt test fixtures, not a native source/Some invoice.
// Actual generated Hudi source/account/receiver qualification remains separate.
use arrow_array::{Int64Array, RecordBatch};
use arrow_schema::{DataType, Field, Schema};
use datafusion::execution::{
    TaskContext,
    memory_pool::{GreedyMemoryPool, MemoryPool},
    runtime_env::RuntimeEnvBuilder,
};
use datafusion::prelude::{SessionConfig, SessionContext};

struct FundedStaging {
    pool: Arc<GreedyMemoryPool>,
    context: SessionContext,
    task: Arc<TaskContext>,
    planning: QueryPlanningOwner,
    working: QueryWorkingOwner,
}
fn funded_staging(capacity: usize, short_by: usize) -> FundedStaging {
    let quote = rows_staging_quote(capacity).unwrap();
    let p_bytes = QueryPlanningOwner::control_bytes().unwrap();
    let w_bytes = quote.working_bytes() - short_by;
    let pool = Arc::new(GreedyMemoryPool::new(p_bytes + w_bytes));
    let runtime = RuntimeEnvBuilder::new()
        .with_memory_pool(pool.clone())
        .build_arc()
        .unwrap();
    let context = SessionContext::new_with_config_rt(SessionConfig::new(), runtime);
    let task = context.task_ctx();
    let planning = QueryPlanningOwner::admit(&task, p_bytes).unwrap();
    let mut scope = QueryEncodingScope::bind(&planning, &task, w_bytes).unwrap();
    let working = scope.enter(&planning, &task).unwrap();
    FundedStaging {
        pool,
        context,
        task,
        planning,
        working,
    }
}
fn fixture_batch(rows: usize) -> RecordBatch {
    let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::Int64, false)]));
    RecordBatch::try_new(
        schema,
        vec![Arc::new(Int64Array::from_iter_values(0..rows as i64))],
    )
    .unwrap()
}

#[test]
fn staging_layout_is_exact_and_one_less_refuses_before_any_vec_request() {
    let ((quote, requests), peak, reallocations) = crate::test_alloc::measure(|| {
        let quote = rows_staging_quote(3);
        (quote, crate::test_alloc::requests())
    });
    let quote = quote.unwrap();
    assert_eq!(requests, 0);
    assert_eq!((peak, reallocations), (0, 0));
    assert_eq!(
        quote.scratch_bytes(),
        std::alloc::Layout::array::<RecordBatch>(3).unwrap().size()
    );
    let fixture = funded_staging(3, 1);
    let ((refused, requests), peak, reallocations) = crate::test_alloc::measure(|| {
        let result = StagedBatches::new(&fixture.working, 3);
        (
            matches!(result, Err(StagingError::Budget)),
            crate::test_alloc::requests(),
        )
    });
    assert!(refused);
    assert_eq!((requests, peak, reallocations), (0, 0, 0));
    let pool = fixture.pool.clone();
    drop(fixture);
    assert_eq!(pool.reserved(), 0);
}

#[test]
fn paid_staging_keeps_same_original_p_w_after_context_retirement_until_container_drop() {
    let fixture = funded_staging(3, 0);
    let (stage, peak, reallocations) =
        crate::test_alloc::measure(|| StagedBatches::new(&fixture.working, 3).unwrap());
    assert_eq!(peak, rows_staging_quote(3).unwrap().scratch_bytes());
    assert_eq!(reallocations, 0);
    assert_eq!(stage.batches.capacity(), 3);
    let pool = fixture.pool.clone();
    drop(fixture.working);
    drop(fixture.planning);
    drop(fixture.task);
    drop(fixture.context);
    assert!(
        pool.reserved() > 0,
        "real original P/W stays charged through staging"
    );
    drop(stage);
    assert_eq!(pool.reserved(), 0);
}

#[test]
fn staging_moves_only_limited_batches_and_never_requests_the_next_one_after_full() {
    let fixture = funded_staging(3, 0);
    let mut stage = StagedBatches::new(&fixture.working, 3).unwrap();
    let first = fixture_batch(1);
    let original_column = first.column(0).clone();
    let mut source = [
        Ok(first),
        Ok(fixture_batch(2)),
        Err(refused("must-not-read")),
    ]
    .into_iter();
    stage.collect(&mut source, 3, 2, || Ok(())).unwrap();
    assert_eq!(stage.counts.rows, 3);
    assert_eq!(stage.batches.len(), 2);
    assert!(Arc::ptr_eq(stage.batches[0].column(0), &original_column));
    assert_eq!(
        source.next().unwrap().unwrap_err(),
        refused("must-not-read")
    );
    assert_eq!(stage.batches.capacity(), 3);
}

#[test]
fn staging_bounds_zero_batch_work_and_rejects_a_producer_row_overrun() {
    let fixture = funded_staging(3, 0);
    let mut stage = StagedBatches::new(&fixture.working, 3).unwrap();
    let empty = fixture_batch(0);
    let source = [Ok(empty.clone()), Ok(empty.clone()), Ok(empty)].into_iter();
    assert_eq!(
        stage.collect(source, 3, 2, || Ok(())).unwrap_err(),
        budget("empty-batch-work")
    );
    assert!(stage.batches.is_empty());
    assert_eq!(stage.counts.empty, 3);
    let mut counts = StageCounts::default();
    assert_eq!(
        counts.offer(4, 3, 2).unwrap_err(),
        refused("source-row-window")
    );
    assert_eq!((counts.rows, counts.nonempty), (0, 0));
    assert!(empty_batch_limit().unwrap() > 0);
}

#[test]
fn staging_cancellation_precedes_next_and_original_source_error_is_unchanged() {
    let fixture = funded_staging(3, 0);
    let mut stage = StagedBatches::new(&fixture.working, 3).unwrap();
    let mut never = std::iter::from_fn(|| -> Option<Result<RecordBatch, AdapterFailure>> {
        panic!("canceled source iterator was polled")
    });
    assert_eq!(
        stage
            .collect(&mut never, 3, 2, || Err(AdapterFailure::canceled()))
            .unwrap_err(),
        AdapterFailure::canceled()
    );
    let original = AdapterFailure::new("sourceChanged", "actual-held-member");
    assert_eq!(
        stage
            .collect(std::iter::once(Err(original.clone())), 3, 2, || Ok(()))
            .unwrap_err(),
        original
    );
    assert!(stage.batches.is_empty());
}
