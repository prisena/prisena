//! Causal checks for capturing membership before final execution-owner cleanup.
use super::*;
use std::any::Any;
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::common::tree_node::TreeNodeRecursion;
use datafusion::logical_expr::JoinType;
use datafusion::physical_expr::{PhysicalExpr, expressions::Column};
use datafusion::physical_plan::empty::EmptyExec;
use datafusion::physical_plan::joins::{HashJoinExecBuilder, PartitionMode};
use datafusion::physical_plan::metrics::{
    BaselineMetrics, CustomMetricValue, ExecutionPlanMetricsSet, Metric,
};
use datafusion::physical_plan::{DisplayAs, DisplayFormatType, PlanProperties};
use datafusion::prelude::SessionContext;
use futures::StreamExt;
use serde_json::{Value, json};

const BUDGET: u64 = 16 * 1024 * 1024;

#[derive(Debug)]
struct InventoryPlan {
    base: Arc<dyn ExecutionPlan>,
    children: Vec<Arc<dyn ExecutionPlan>>,
    metrics: ExecutionPlanMetricsSet,
    _baseline: Option<BaselineMetrics>,
    final_count: Option<Count>,
    metrics_calls: Arc<AtomicUsize>,
    label_calls: Arc<AtomicUsize>,
    panic_label: bool,
    pending: bool,
}
impl Drop for InventoryPlan {
    fn drop(&mut self) {
        if let Some(count) = &self.final_count {
            count.add(37);
        }
        // The native BaselineMetrics field drops after this body and records
        // end_time through the handles already captured by inventory.
    }
}
impl DisplayAs for InventoryPlan {
    fn fmt_as(&self, _: DisplayFormatType, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.label_calls.fetch_add(1, Ordering::SeqCst);
        assert!(!self.panic_label, "native label sentinel");
        f.write_str("InventoryPlan")
    }
}
impl ExecutionPlan for InventoryPlan {
    fn name(&self) -> &str {
        "InventoryPlan"
    }
    fn properties(&self) -> &Arc<PlanProperties> {
        self.base.properties()
    }
    fn children(&self) -> Vec<&Arc<dyn ExecutionPlan>> {
        self.children.iter().collect()
    }
    fn apply_expressions(
        &self,
        _: &mut dyn FnMut(&Arc<dyn PhysicalExpr>) -> datafusion::common::Result<TreeNodeRecursion>,
    ) -> datafusion::common::Result<TreeNodeRecursion> {
        Ok(TreeNodeRecursion::Continue)
    }
    fn with_new_children(
        self: Arc<Self>,
        _: Vec<Arc<dyn ExecutionPlan>>,
    ) -> datafusion::common::Result<Arc<dyn ExecutionPlan>> {
        panic!("inventory never rebuilds the executed graph")
    }
    fn execute(
        &self,
        partition: usize,
        context: Arc<TaskContext>,
    ) -> datafusion::common::Result<SendableRecordBatchStream> {
        if self.pending {
            Ok(Box::pin(
                datafusion::physical_plan::stream::RecordBatchStreamAdapter::new(
                    self.schema(),
                    futures::stream::pending(),
                ),
            ))
        } else {
            self.base.execute(partition, context)
        }
    }
    fn metrics(&self) -> Option<MetricsSet> {
        self.metrics_calls.fetch_add(1, Ordering::SeqCst);
        Some(self.metrics.clone_inner())
    }
}
fn source(children: Vec<Arc<dyn ExecutionPlan>>, cleanup: bool) -> Arc<InventoryPlan> {
    let metrics = ExecutionPlanMetricsSet::new();
    let baseline = cleanup.then(|| BaselineMetrics::new(&metrics, 0));
    let final_count = cleanup.then(|| {
        let count = Count::new();
        metrics.register(Arc::new(Metric::new(
            MetricValue::Count {
                name: "final_cleanup".into(),
                count: count.clone(),
            },
            None,
        )));
        count
    });
    Arc::new(InventoryPlan {
        base: Arc::new(EmptyExec::new(Arc::new(Schema::new(vec![Field::new(
            "id",
            DataType::Int64,
            false,
        )])))),
        children,
        metrics,
        _baseline: baseline,
        final_count,
        metrics_calls: Arc::new(AtomicUsize::new(0)),
        label_calls: Arc::new(AtomicUsize::new(0)),
        panic_label: false,
        pending: false,
    })
}
fn erased(source: &Arc<InventoryPlan>) -> Arc<dyn ExecutionPlan> {
    source.clone()
}
fn records(frozen: &FrozenRuntimeEvidence) -> Vec<Value> {
    frozen
        .encoded_records()
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).unwrap())
        .collect()
}
fn observations(records: &[Value]) -> impl Iterator<Item = &Value> {
    records
        .iter()
        .filter(|record| record["record"] == "observation")
}

#[test]
fn inventory_releases_all_plan_arcs_before_native_baseline_drop_values_are_frozen() {
    let source = source(vec![], true);
    let weak = Arc::downgrade(&source);
    let metrics_calls = Arc::clone(&source.metrics_calls);
    let label_calls = Arc::clone(&source.label_calls);
    let end = source
        .metrics
        .clone_inner()
        .iter()
        .find_map(|metric| match metric.value() {
            MetricValue::EndTimestamp(timestamp) => Some(timestamp.clone()),
            _ => None,
        })
        .unwrap();
    assert!(end.value().is_none());
    let executed = ExecutedPlan::new(erased(&source));
    let inventory = inventory_runtime_evidence(&executed, BUDGET, || false).unwrap();
    assert_eq!(inventory.instance_of(executed.root()), Some(0));
    assert_eq!(metrics_calls.load(Ordering::SeqCst), 1);
    assert_eq!(label_calls.load(Ordering::SeqCst), 1);
    assert!(
        end.value().is_none(),
        "inventory has not frozen or cleaned up the root"
    );
    drop(source);
    drop(executed);
    assert_eq!(weak.strong_count(), 0);
    assert!(
        weak.upgrade().is_none(),
        "inventory stores no strong plan owner"
    );
    assert!(
        end.value().is_some(),
        "the real DataFusion BaselineMetrics destructor ran"
    );
    let frozen = inventory.freeze(BUDGET, || false).unwrap();
    assert_eq!(
        metrics_calls.load(Ordering::SeqCst),
        1,
        "freeze never revisits ExecutionPlan::metrics"
    );
    assert_eq!(
        label_calls.load(Ordering::SeqCst),
        1,
        "freeze never invokes the live native label formatter"
    );
    let records = records(&frozen);
    assert!(
        observations(&records)
            .any(|record| record["name"] == "final_cleanup" && record["value"]["count"] == "37")
    );
    let timestamp = observations(&records)
        .find(|record| record["value"]["variant"] == "endTimestamp")
        .unwrap();
    assert_eq!(
        timestamp["value"]["timestamp"],
        end.value()
            .unwrap()
            .format("%Y-%m-%dT%H:%M:%S%.9fZ")
            .to_string()
    );
    assert!(records.iter().any(|record| record["record"] == "summary"
        && record["name"] == "final_cleanup"
        && record["value"]["count"] == "37"));
}

#[tokio::test]
async fn real_hash_join_cached_build_future_cleanup_updates_inventory_handles_after_root_drop() {
    let mut left = source(vec![], false);
    Arc::get_mut(&mut left).unwrap().pending = true;
    let right = source(vec![], false);
    let root: Arc<dyn ExecutionPlan> = Arc::new(
        HashJoinExecBuilder::new(
            erased(&left),
            erased(&right),
            vec![(
                Arc::new(Column::new("id", 0)),
                Arc::new(Column::new("id", 0)),
            )],
            JoinType::Inner,
        )
        .with_partition_mode(PartitionMode::CollectLeft)
        .build()
        .unwrap(),
    );
    let weak = Arc::downgrade(&root);
    let executed = ExecutedPlan::new(root);
    let context = SessionContext::new();
    let mut stream = executed.execute(context.task_ctx()).unwrap();
    assert!(futures::poll!(stream.next()).is_pending());
    drop(stream);
    let before = executed
        .root()
        .metrics()
        .unwrap()
        .iter()
        .filter_map(|metric| match metric.value() {
            MetricValue::ElapsedCompute(value) => Some(value.value()),
            _ => None,
        })
        .sum::<usize>();
    let inventory = inventory_runtime_evidence(&executed, BUDGET, || false).unwrap();
    drop(executed);
    drop(left);
    drop(right);
    drop(context);
    assert_eq!(
        weak.strong_count(),
        0,
        "only metric handles survive the executed HashJoin"
    );
    let frozen = inventory.freeze(BUDGET, || false).unwrap();
    let records = records(&frozen);
    let after = observations(&records)
        .filter(|record| record["instance"] == 0 && record["value"]["variant"] == "elapsedCompute")
        .map(|record| {
            record["value"]["nanos"]
                .as_str()
                .unwrap()
                .parse::<usize>()
                .unwrap()
        })
        .sum::<usize>();
    assert!(
        after > before,
        "dropping the cached native build future adds its timer to elapsed_compute"
    );
}

#[test]
fn shared_dag_parent_edges_survive_and_identity_lookup_rejects_a_dead_root() {
    let shared = source(vec![], false);
    let root = source(vec![erased(&shared), erased(&shared)], false);
    let executed = ExecutedPlan::new(erased(&root));
    let inventory = inventory_runtime_evidence(&executed, BUDGET, || false).unwrap();
    assert_eq!(inventory.operator_instances(), 2);
    assert_eq!(inventory.instance_of(&erased(&shared)), Some(1));
    assert_eq!(inventory.instance_of(&erased(&source(vec![], false))), None);
    drop(executed);
    drop(root);
    assert_eq!(
        inventory.instance_of(&erased(&shared)),
        None,
        "a surviving child is not a live original root"
    );
    let frozen = inventory.freeze(BUDGET, || false).unwrap();
    assert_eq!(frozen.instance_of(&erased(&shared)), None);
    let records = records(&frozen);
    assert_eq!(
        records[1]["parents"],
        json!([{"parent":0,"input":0},{"parent":0,"input":1}])
    );
    assert_eq!(shared.metrics_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn inventory_captures_membership_without_claiming_late_registrations_are_complete() {
    let source = source(vec![], false);
    let initial = Count::new();
    source.metrics.register(Arc::new(Metric::new(
        MetricValue::OutputRows(initial.clone()),
        None,
    )));
    let executed = ExecutedPlan::new(erased(&source));
    let inventory = inventory_runtime_evidence(&executed, BUDGET, || false).unwrap();
    initial.add(9);
    source.metrics.register(Arc::new(Metric::new(
        MetricValue::SpillCount(Count::new()),
        None,
    )));
    assert_eq!(source.metrics.clone_inner().iter().count(), 2);
    assert_eq!(inventory.observations(), 1);
    drop(source);
    drop(executed);
    let frozen = inventory.freeze(BUDGET, || false).unwrap();
    assert_eq!(frozen.counts().observations, 1);
    let records = records(&frozen);
    assert_eq!(
        observations(&records).next().unwrap()["value"]["count"],
        "9"
    );
    assert!(!observations(&records).any(|record| record["value"]["variant"] == "spillCount"));
}

#[test]
fn separate_inventory_and_freeze_share_one_exact_budget_and_fail_all_or_nothing() {
    let source = source(vec![], true);
    let executed = ExecutedPlan::new(erased(&source));
    let baseline = inventory_runtime_evidence(&executed, BUDGET, || false)
        .unwrap()
        .freeze(BUDGET, || false)
        .unwrap();
    let exact = baseline.encoded_records().len() as u64;
    let exact_bytes = inventory_runtime_evidence(&executed, exact, || false)
        .unwrap()
        .freeze(exact, || false)
        .unwrap();
    assert_eq!(exact_bytes.encoded_records(), baseline.encoded_records());
    let failure = inventory_runtime_evidence(&executed, BUDGET, || false)
        .unwrap()
        .freeze(exact - 1, || false)
        .unwrap_err();
    assert_eq!(failure.kind(), FreezeFailureKind::ExceedsBudget);
    assert_eq!(
        failure.at_least_observations(),
        baseline.counts().observations
    );
    // An allowance too small for even one operator record still reports the
    // membership the walk read before charging it.
    let failure = inventory_runtime_evidence(&executed, 1, || false).unwrap_err();
    assert_eq!(failure.kind(), FreezeFailureKind::ExceedsBudget);
    assert_eq!(
        failure.at_least_observations(),
        baseline.counts().observations
    );
}

#[test]
fn a_budget_failure_counts_every_membership_the_walk_reached() {
    let leaf = source(vec![], true);
    let root = source(vec![erased(&leaf)], true);
    let executed = ExecutedPlan::new(erased(&root));
    let per_source = root.metrics.clone_inner().iter().count() as u64;
    assert_eq!(per_source, leaf.metrics.clone_inner().iter().count() as u64);
    assert!(per_source > 0);
    let failure = |budget| {
        let failure = inventory_runtime_evidence(&executed, budget, || false).unwrap_err();
        assert_eq!(failure.kind(), FreezeFailureKind::ExceedsBudget);
        failure.at_least_observations()
    };
    // The root's membership is read before its first charge.
    assert_eq!(failure(1), per_source);
    // Room for the root's walk charge only: the leaf is read, then refused.
    let root_charge = MIN_OPERATOR_BYTES + per_source * MIN_OBSERVATION_BYTES + MIN_PARENT_BYTES;
    assert_eq!(failure(root_charge), 2 * per_source);
    // The whole walk fits, its exact records do not: all of them count.
    assert_eq!(
        failure(root_charge + MIN_OPERATOR_BYTES + per_source * MIN_OBSERVATION_BYTES),
        2 * per_source
    );
    let frozen = inventory_runtime_evidence(&executed, BUDGET, || false)
        .unwrap()
        .freeze(BUDGET, || false)
        .unwrap();
    assert_eq!(frozen.counts().observations, 2 * per_source);
}

#[test]
fn retained_record_buffers_hold_their_encoded_length_and_never_grow_past_the_allowance() {
    let source = source(vec![], true);
    let executed = ExecutedPlan::new(erased(&source));
    let inventory = inventory_runtime_evidence(&executed, BUDGET, || false).unwrap();
    assert!(!inventory.operator_records.is_empty());
    assert_eq!(
        inventory.operator_records.capacity(),
        inventory.operator_records.len()
    );
    let frozen = inventory.freeze(BUDGET, || false).unwrap();
    assert_eq!(frozen.records.capacity(), frozen.records.len());
    // Writing a little past each power of two would leave Vec's doubling
    // with nearly twice the bytes; the writer stays within its allowance.
    let maximum = 100_000;
    let mut writer = RecordWriter::new(Vec::new(), maximum, &|| false);
    for _ in 0..(maximum / 100) {
        writer.write_all(&[b'x'; 100]).unwrap();
        assert!(writer.bytes.capacity() as u64 <= maximum);
    }
    assert!(writer.write_all(b"x").is_err(), "the allowance is exact");
    assert_eq!(writer.stop, Some(FreezeFailureKind::ExceedsBudget));
    let bytes = writer.finish();
    assert_eq!((bytes.len(), bytes.capacity()), (100_000, 100_000));
}

#[derive(Debug)]
struct PanicCustom(Arc<AtomicUsize>);
impl fmt::Display for PanicCustom {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fetch_add(1, Ordering::SeqCst);
        panic!("custom metric sentinel")
    }
}
impl CustomMetricValue for PanicCustom {
    fn new_empty(&self) -> Arc<dyn CustomMetricValue> {
        panic!("no custom summary")
    }
    fn aggregate(&self, _: Arc<dyn CustomMetricValue>) {
        panic!("no custom summary")
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn is_eq(&self, _: &Arc<dyn CustomMetricValue>) -> bool {
        false
    }
}

#[test]
fn inventory_and_freeze_have_independent_cancellation_and_formatter_panic_boundaries() {
    let source = source(vec![], true);
    let executed = ExecutedPlan::new(erased(&source));
    assert_eq!(
        inventory_runtime_evidence(&executed, BUDGET, || true)
            .unwrap_err()
            .kind(),
        FreezeFailureKind::Canceled
    );
    let checks = Cell::new(0);
    let failure = inventory_runtime_evidence(&executed, BUDGET, || false)
        .unwrap()
        .freeze(BUDGET, || {
            checks.set(checks.get() + 1);
            checks.get() > 3
        })
        .unwrap_err();
    assert_eq!(failure.kind(), FreezeFailureKind::Canceled);
    let display_calls = Arc::new(AtomicUsize::new(0));
    source.metrics.register(Arc::new(Metric::new(
        MetricValue::Custom {
            name: "panic".into(),
            value: Arc::new(PanicCustom(Arc::clone(&display_calls))),
        },
        None,
    )));
    let inventory = inventory_runtime_evidence(&executed, BUDGET, || false).unwrap();
    assert_eq!(
        display_calls.load(Ordering::SeqCst),
        0,
        "inventory does not format metric values"
    );
    drop(source);
    drop(executed);
    assert_eq!(
        inventory.freeze(BUDGET, || false).unwrap_err().kind(),
        FreezeFailureKind::FormatterPanicked
    );
    assert_eq!(display_calls.load(Ordering::SeqCst), 1);
    let bad_label = source_with_bad_label();
    let executed = ExecutedPlan::new(erased(&bad_label));
    assert_eq!(
        inventory_runtime_evidence(&executed, BUDGET, || false)
            .unwrap_err()
            .kind(),
        FreezeFailureKind::FormatterPanicked
    );
}
fn source_with_bad_label() -> Arc<InventoryPlan> {
    let mut source = source(vec![], false);
    Arc::get_mut(&mut source).unwrap().panic_label = true;
    source
}
