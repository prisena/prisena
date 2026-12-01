//! Trusted stream fixtures verify only the official execution seam: exact Task,
//! original plan metrics/fetch and refusal without FileIO fallback. Native
//! source, P/W, decoder/delete semantics and drain remain separate gates.
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use arrow_array::{Int64Array, RecordBatch};
use datafusion::catalog::TableProvider;
use datafusion::error::{DataFusionError, Result};
use datafusion::execution::{SendableRecordBatchStream, TaskContext};
use datafusion::physical_plan::metrics::{ExecutionPlanMetricsSet, MetricBuilder};
use datafusion::physical_plan::stream::RecordBatchStreamAdapter;
use datafusion::prelude::SessionContext;
use iceberg::TableIdent;
use iceberg::scan::ScanMetadataReader;
use iceberg_datafusion::IcebergStaticTableProvider;
use iceberg_datafusion::read::{
    IcebergDataSource, LazyFileScanTaskProvider, QueryScanStream, QueryScanStreamFactory,
};

use super::exact_snapshot_query::{SNAPSHOT_ID, build_fixture, cache_disabled_static_table};
use crate::frozen_storage::FrozenInventory;

/// Opt-in scans keep their snapshot, projection and predicate in lazy discovery.
fn lazy_discovery(source: &IcebergDataSource) -> &LazyFileScanTaskProvider {
    let provider: &dyn std::any::Any = source.file_scan_task_provider();
    provider
        .downcast_ref::<LazyFileScanTaskProvider>()
        .expect("opt-in scans discover files lazily")
}

#[derive(Debug)]
struct Hook {
    task: Weak<TaskContext>,
    calls: Arc<AtomicUsize>,
    refuse: bool,
}
impl QueryScanStreamFactory for Hook {
    fn for_scan(&self) -> Result<Arc<dyn QueryScanStream>> {
        Ok(Arc::new(Scan {
            task: self.task.clone(),
            metrics: ExecutionPlanMetricsSet::new(),
            calls: self.calls.clone(),
            refuse: self.refuse,
        }))
    }
}
#[derive(Debug)]
struct Scan {
    task: Weak<TaskContext>,
    metrics: ExecutionPlanMetricsSet,
    calls: Arc<AtomicUsize>,
    refuse: bool,
}
impl QueryScanStream for Scan {
    fn metrics(&self) -> ExecutionPlanMetricsSet {
        self.metrics.clone()
    }
    fn open(
        &self,
        source: &IcebergDataSource,
        partition: usize,
        task: Arc<TaskContext>,
        metrics: &ExecutionPlanMetricsSet,
        metadata_reader: Option<Arc<dyn ScanMetadataReader>>,
    ) -> Result<SendableRecordBatchStream> {
        assert!(std::ptr::eq(self.task.as_ptr(), task.as_ref()));
        let discovery = lazy_discovery(source);
        assert_eq!(discovery.snapshot_id(), Some(SNAPSHOT_ID));
        assert_eq!(discovery.projection(), &["id".to_owned()]);
        assert_eq!(source.fetch(), Some(1));
        assert!(metadata_reader.is_none());
        self.calls.fetch_add(1, Ordering::Relaxed);
        MetricBuilder::new(metrics)
            .counter("actual_scan_hook_open", partition)
            .add(1);
        if self.refuse {
            return Err(DataFusionError::Execution("checked stream refused".into()));
        }
        let schema = source.schema();
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![Arc::new(Int64Array::from(vec![41, 42]))],
        )?;
        Ok(Box::pin(RecordBatchStreamAdapter::new(
            schema,
            futures::stream::iter([Ok(batch)]),
        )))
    }
}
#[tokio::test]
async fn real_static_provider_keeps_exact_task_original_plan_metrics_and_fetch_on_opt_in() {
    let fixture = build_fixture().await;
    // No fixture bytes are exposed to this route. Any stock fallback must fail.
    let inventory = FrozenInventory::new(BTreeMap::new());
    let table = cache_disabled_static_table(
        fixture.metadata,
        TableIdent::from_strs(["prisena", "original_data_source_exec"]).unwrap(),
        inventory.file_io(),
    );
    let context = SessionContext::new();
    let task = context.task_ctx();
    let hook = Arc::new(Hook {
        task: Arc::downgrade(&task),
        calls: Arc::new(AtomicUsize::new(0)),
        refuse: false,
    });
    let provider = IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID)
        .unwrap()
        .with_scan_stream_factory(hook.clone());
    let plan = provider
        .scan(&context.state(), Some(&[0][..]), &[], Some(1))
        .await
        .unwrap();
    let executed = plan.clone();
    let batches = datafusion::physical_plan::collect(executed, task)
        .await
        .unwrap();
    assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 1);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        41
    );
    assert_eq!(hook.calls.load(Ordering::Relaxed), 1);
    let actual_metrics = plan.metrics().unwrap();
    assert_eq!(
        actual_metrics
            .sum_by_name("actual_scan_hook_open")
            .unwrap()
            .as_usize(),
        1
    );
    assert_eq!(inventory.reads(), 0);
    assert_eq!(inventory.denied_reads(), 0);
}
#[tokio::test]
async fn checked_stream_refusal_has_no_legacy_fileio_or_second_execution_fallback() {
    let fixture = build_fixture().await;
    let inventory = FrozenInventory::new(BTreeMap::new());
    let table = cache_disabled_static_table(
        fixture.metadata,
        TableIdent::from_strs(["prisena", "stream_refusal"]).unwrap(),
        inventory.file_io(),
    );
    let context = SessionContext::new();
    let task = context.task_ctx();
    let hook = Arc::new(Hook {
        task: Arc::downgrade(&task),
        calls: Arc::new(AtomicUsize::new(0)),
        refuse: true,
    });
    let provider = IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID)
        .unwrap()
        .with_scan_stream_factory(hook.clone());
    let plan = provider
        .scan(&context.state(), Some(&[0][..]), &[], Some(1))
        .await
        .unwrap();
    assert!(
        datafusion::physical_plan::collect(plan, task)
            .await
            .unwrap_err()
            .to_string()
            .contains("checked stream refused")
    );
    assert_eq!(hook.calls.load(Ordering::Relaxed), 1);
    assert_eq!(inventory.reads(), 0);
    assert_eq!(inventory.denied_reads(), 0);
}

#[tokio::test]
async fn two_scans_from_one_provider_keep_distinct_original_plan_metrics() {
    let fixture = build_fixture().await;
    let inventory = FrozenInventory::new(BTreeMap::new());
    let table = cache_disabled_static_table(
        fixture.metadata,
        TableIdent::from_strs(["prisena", "independent_scan_metrics"]).unwrap(),
        inventory.file_io(),
    );
    let context = SessionContext::new();
    let task = context.task_ctx();
    let hook = Arc::new(Hook {
        task: Arc::downgrade(&task),
        calls: Arc::new(AtomicUsize::new(0)),
        refuse: false,
    });
    let provider = IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID)
        .unwrap()
        .with_scan_stream_factory(hook.clone());
    let a = provider
        .scan(&context.state(), Some(&[0][..]), &[], Some(1))
        .await
        .unwrap();
    let b = provider
        .scan(&context.state(), Some(&[0][..]), &[], Some(1))
        .await
        .unwrap();
    assert!(!Arc::ptr_eq(&a, &b));
    let opens = |plan: &Arc<dyn datafusion::physical_plan::ExecutionPlan>| {
        plan.metrics()
            .unwrap()
            .sum_by_name("actual_scan_hook_open")
            .map_or(0, |v| v.as_usize())
    };
    assert_eq!((opens(&a), opens(&b)), (0, 0));
    datafusion::physical_plan::collect(a.clone(), task.clone())
        .await
        .unwrap();
    assert_eq!((opens(&a), opens(&b)), (1, 0));
    datafusion::physical_plan::collect(b.clone(), task)
        .await
        .unwrap();
    assert_eq!((opens(&a), opens(&b)), (1, 1));
    assert_eq!(hook.calls.load(Ordering::Relaxed), 2);
    assert_eq!(inventory.reads(), 0);
    assert_eq!(inventory.denied_reads(), 0);
}

#[derive(Debug)]
struct ResidualHook {
    calls: Arc<AtomicUsize>,
}
#[derive(Debug)]
struct ResidualScan {
    calls: Arc<AtomicUsize>,
    metrics: ExecutionPlanMetricsSet,
}
impl QueryScanStreamFactory for ResidualHook {
    fn for_scan(&self) -> Result<Arc<dyn QueryScanStream>> {
        Ok(Arc::new(ResidualScan {
            calls: self.calls.clone(),
            metrics: ExecutionPlanMetricsSet::new(),
        }))
    }
}
impl QueryScanStream for ResidualScan {
    fn metrics(&self) -> ExecutionPlanMetricsSet {
        self.metrics.clone()
    }
    fn open(
        &self,
        source: &IcebergDataSource,
        partition: usize,
        _task: Arc<TaskContext>,
        metrics: &ExecutionPlanMetricsSet,
        metadata_reader: Option<Arc<dyn ScanMetadataReader>>,
    ) -> Result<SendableRecordBatchStream> {
        let discovery = lazy_discovery(source);
        assert!(
            discovery.predicate().is_none(),
            "WHERE remains a real DataFusion residual"
        );
        assert!(
            source.fetch().is_none(),
            "LIMIT must not precede an unapplied residual WHERE"
        );
        assert_eq!(discovery.snapshot_id(), Some(SNAPSHOT_ID));
        assert!(metadata_reader.is_none());
        self.calls.fetch_add(1, Ordering::SeqCst);
        MetricBuilder::new(metrics)
            .counter("actual_residual_scan", partition)
            .add(1);
        let schema = source.schema();
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![Arc::new(Int64Array::from(vec![1, 2, 3, 4]))],
        )?;
        Ok(Box::pin(RecordBatchStreamAdapter::new(
            schema,
            futures::stream::iter([Ok(batch)]),
        )))
    }
}

#[tokio::test]
async fn residual_only_filter_policy_keeps_where_before_limit_on_the_original_plan() {
    use datafusion::logical_expr::TableProviderFilterPushDown;
    use datafusion::prelude::{col, lit};
    let fixture = build_fixture().await;
    let inventory = FrozenInventory::new(BTreeMap::new());
    let table = cache_disabled_static_table(
        fixture.metadata,
        TableIdent::from_strs(["prisena", "residual_original_plan"]).unwrap(),
        inventory.file_io(),
    );
    let ordinary =
        IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID).unwrap();
    let filter = col("id").eq(lit(4i64));
    assert_eq!(
        ordinary.supports_filters_pushdown(&[&filter]).unwrap(),
        vec![TableProviderFilterPushDown::Inexact]
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let provider = ordinary
        .with_residual_filters()
        .with_scan_stream_factory(Arc::new(ResidualHook {
            calls: calls.clone(),
        }));
    assert_eq!(
        provider.supports_filters_pushdown(&[&filter]).unwrap(),
        vec![TableProviderFilterPushDown::Unsupported]
    );
    let context = SessionContext::new();
    context.register_table("data", Arc::new(provider)).unwrap();
    let frame = context
        .sql("SELECT id FROM data WHERE id = 4 LIMIT 1")
        .await
        .unwrap();
    let plan = frame.create_physical_plan().await.unwrap();
    let shown = datafusion::physical_plan::displayable(plan.as_ref())
        .indent(false)
        .to_string();
    assert!(shown.contains("format=iceberg"), "{shown}");
    assert!(shown.contains("FilterExec"), "{shown}");
    let batches = datafusion::physical_plan::collect(plan, context.task_ctx())
        .await
        .unwrap();
    let ids = batches
        .iter()
        .flat_map(|b| {
            b.column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .values()
                .iter()
                .copied()
        })
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![4], "the first raw row1 must not consume LIMIT1");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(inventory.reads(), 0);
    assert_eq!(inventory.denied_reads(), 0);
}

#[tokio::test]
async fn residual_only_provider_refuses_a_direct_pushed_filter_without_open_or_fallback() {
    use datafusion::prelude::{col, lit};
    let fixture = build_fixture().await;
    let inventory = FrozenInventory::new(BTreeMap::new());
    let table = cache_disabled_static_table(
        fixture.metadata,
        TableIdent::from_strs(["prisena", "reject_pushed_filter"]).unwrap(),
        inventory.file_io(),
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let provider = IcebergStaticTableProvider::try_new_from_table_snapshot(table, SNAPSHOT_ID)
        .unwrap()
        .with_residual_filters()
        .with_scan_stream_factory(Arc::new(ResidualHook {
            calls: calls.clone(),
        }));
    let context = SessionContext::new();
    let filter = col("id").eq(lit(4i64));
    assert!(
        provider
            .scan(&context.state(), Some(&[0][..]), &[filter], Some(1))
            .await
            .is_err()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(inventory.reads(), 0);
    assert_eq!(inventory.denied_reads(), 0);
}
