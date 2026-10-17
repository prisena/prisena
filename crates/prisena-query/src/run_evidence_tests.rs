//! Native-engine regression tests for freezing the exact executed graph.

use std::any::Any;
use std::cell::Cell;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use datafusion::arrow::datatypes::Schema;
use datafusion::common::Result;
use datafusion::common::tree_node::TreeNodeRecursion;
use datafusion::execution::TaskContext;
use datafusion::physical_expr::PhysicalExpr;
use datafusion::physical_plan::empty::EmptyExec;
use datafusion::physical_plan::metrics::{
    Count, CustomMetricValue, Gauge, Label, Metric, MetricCategory, MetricType, MetricValue,
    MetricsSet, PruningMetrics, RatioMergeStrategy, RatioMetrics, Time, Timestamp,
};
use datafusion::physical_plan::{
    DisplayAs, DisplayFormatType, ExecutionPlan, PlanProperties, SendableRecordBatchStream,
};
use datafusion::prelude::SessionContext;
use futures::TryStreamExt;
use serde_json::{Value, json};

use crate::run_evidence::{
    ExecutedPlan, FreezeFailureKind, FrozenRuntimeEvidence, freeze_runtime_evidence,
    inventory_runtime_evidence,
};

const BUDGET: u64 = 16 * 1024 * 1024;
const AWKWARD: &str = "a\n\r\0\t\"\\中文\u{2028}";

#[derive(Debug)]
struct TestPlan {
    base: Arc<dyn ExecutionPlan>,
    children: Vec<Arc<dyn ExecutionPlan>>,
    metrics: Option<MetricsSet>,
    execute_calls: AtomicUsize,
    metrics_calls: AtomicUsize,
    name: String,
    label: String,
}

impl DisplayAs for TestPlan {
    fn fmt_as(&self, _: DisplayFormatType, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

impl ExecutionPlan for TestPlan {
    fn name(&self) -> &str {
        &self.name
    }

    fn properties(&self) -> &Arc<PlanProperties> {
        self.base.properties()
    }

    fn children(&self) -> Vec<&Arc<dyn ExecutionPlan>> {
        self.children.iter().collect()
    }

    fn with_new_children(
        self: Arc<Self>,
        _: Vec<Arc<dyn ExecutionPlan>>,
    ) -> Result<Arc<dyn ExecutionPlan>> {
        panic!("freezing must not rebuild the executed graph")
    }

    fn execute(
        &self,
        partition: usize,
        context: Arc<TaskContext>,
    ) -> Result<SendableRecordBatchStream> {
        self.execute_calls.fetch_add(1, Ordering::SeqCst);
        self.base.execute(partition, context)
    }

    fn apply_expressions(
        &self,
        _: &mut dyn FnMut(&Arc<dyn PhysicalExpr>) -> Result<TreeNodeRecursion>,
    ) -> Result<TreeNodeRecursion> {
        Ok(TreeNodeRecursion::Continue)
    }

    fn metrics(&self) -> Option<MetricsSet> {
        self.metrics_calls.fetch_add(1, Ordering::SeqCst);
        self.metrics.clone()
    }
}

fn plan(
    partitions: usize,
    children: Vec<Arc<dyn ExecutionPlan>>,
    metrics: Option<MetricsSet>,
) -> Arc<TestPlan> {
    Arc::new(TestPlan {
        base: Arc::new(EmptyExec::new(Arc::new(Schema::empty())).with_partitions(partitions)),
        children,
        metrics,
        execute_calls: AtomicUsize::new(0),
        metrics_calls: AtomicUsize::new(0),
        name: "FreezeTestPlan".into(),
        label: format!("FreezeTestPlan {AWKWARD}"),
    })
}

fn erased(plan: &Arc<TestPlan>) -> Arc<dyn ExecutionPlan> {
    plan.clone()
}

fn metric_set(values: impl IntoIterator<Item = MetricValue>) -> MetricsSet {
    let mut metrics = MetricsSet::new();
    for value in values {
        metrics.push(Arc::new(Metric::new(value, None)));
    }
    metrics
}

fn count(value: usize) -> Count {
    let count = Count::new();
    count.add(value);
    count
}

fn gauge(value: usize) -> Gauge {
    let gauge = Gauge::new();
    gauge.set(value);
    gauge
}

fn time(nanos: u64) -> Time {
    let time = Time::new();
    if nanos != 0 {
        time.add_duration(Duration::from_nanos(nanos));
    }
    time
}

fn ratio(part: usize, total: usize, strategy: RatioMergeStrategy, raw: bool) -> RatioMetrics {
    let ratio = RatioMetrics::new()
        .with_merge_strategy(strategy)
        .with_display_raw_values(raw);
    ratio.set_part(part);
    ratio.set_total(total);
    ratio
}

fn records(frozen: &FrozenRuntimeEvidence) -> Vec<Value> {
    let bytes = frozen.encoded_records();
    assert!(bytes.ends_with(b"\n"));
    let records = bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).expect("each complete line is one JSON record"))
        .collect::<Vec<Value>>();
    let order = records
        .iter()
        .map(|record| match record["record"].as_str().unwrap() {
            "operator" => 0,
            "observation" => 1,
            "summary" => 2,
            other => panic!("unexpected runtime record kind {other}"),
        })
        .collect::<Vec<_>>();
    assert!(
        order.is_sorted(),
        "operators precede observations, then summaries"
    );
    records
}

fn of_kind<'a>(records: &'a [Value], kind: &'a str) -> impl Iterator<Item = &'a Value> {
    records
        .iter()
        .filter(move |record| record["record"] == kind)
}

fn frozen(plan: &Arc<TestPlan>) -> FrozenRuntimeEvidence {
    freeze_runtime_evidence(&ExecutedPlan::new(erased(plan)), BUDGET, || false).unwrap()
}

#[derive(Debug)]
struct CustomText {
    text: String,
    panic: bool,
    chunks: usize,
    writes: Option<Arc<AtomicUsize>>,
    ignore_write_error: bool,
    return_error: bool,
}

impl fmt::Display for CustomText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        assert!(!self.panic, "custom formatter sentinel");
        f.write_str("custom-prefix:")?;
        for _ in 0..self.chunks {
            if let Some(writes) = &self.writes {
                writes.fetch_add(1, Ordering::SeqCst);
            }
            let result = f.write_str(&self.text);
            if !self.ignore_write_error {
                result?;
            }
        }
        if self.return_error {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

impl CustomMetricValue for CustomText {
    fn new_empty(&self) -> Arc<dyn CustomMetricValue> {
        panic!("Custom values must never be summarized")
    }

    fn aggregate(&self, _: Arc<dyn CustomMetricValue>) {
        panic!("Custom values must never be aggregated")
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn is_eq(&self, _: &Arc<dyn CustomMetricValue>) -> bool {
        false
    }
}

fn custom(text: String, panic: bool) -> MetricValue {
    MetricValue::Custom {
        name: "custom".into(),
        value: Arc::new(CustomText {
            text,
            panic,
            chunks: 1,
            writes: None,
            ignore_write_error: false,
            return_error: false,
        }),
    }
}

#[tokio::test]
async fn implicit_root_is_the_same_coalesce_instance_that_executes_and_freezes() {
    let source = plan(3, Vec::new(), Some(MetricsSet::new()));
    let executed = ExecutedPlan::new(erased(&source));
    assert!(executed.implicit_root());
    assert_eq!(executed.root().name(), "CoalescePartitionsExec");
    assert!(Arc::ptr_eq(executed.root().children()[0], &erased(&source)));
    let batches = executed
        .execute(SessionContext::new().task_ctx())
        .unwrap()
        .try_collect::<Vec<_>>()
        .await
        .unwrap();
    assert!(batches.is_empty());
    assert_eq!(source.execute_calls.load(Ordering::SeqCst), 3);
    let frozen = freeze_runtime_evidence(&executed, BUDGET, || false).unwrap();
    assert_eq!(source.execute_calls.load(Ordering::SeqCst), 3);
    assert_eq!(frozen.instance_of(executed.root()), Some(0));
    assert_eq!(frozen.instance_of(&erased(&source)), Some(1));
    let records = records(&frozen);
    let operators = of_kind(&records, "operator").collect::<Vec<_>>();
    assert_eq!(operators.len(), 2);
    assert_eq!(operators[0]["implicit"], true);
    assert_eq!(operators[0]["nativeKind"], "CoalescePartitionsExec");
    assert_eq!(operators[0]["outputPartitions"], "1");
    assert_eq!(operators[1]["implicit"], false);
    assert_eq!(operators[1]["parents"], json!([{"parent":0,"input":0}]));
    assert!(of_kind(&records, "observation").any(|record| record["instance"] == 0));
}

#[tokio::test]
async fn zero_and_single_partition_roots_are_preserved_without_an_extra_execution() {
    for partitions in [0, 1] {
        let source = plan(partitions, Vec::new(), None);
        let executed = ExecutedPlan::new(erased(&source));
        assert!(!executed.implicit_root());
        assert!(Arc::ptr_eq(executed.root(), &erased(&source)));
        let stream = executed.execute(SessionContext::new().task_ctx()).unwrap();
        assert!(stream.try_collect::<Vec<_>>().await.unwrap().is_empty());
        let frozen = freeze_runtime_evidence(&executed, BUDGET, || false).unwrap();
        assert_eq!(source.execute_calls.load(Ordering::SeqCst), partitions);
        let records = records(&frozen);
        let operator = of_kind(&records, "operator").next().unwrap();
        assert_eq!(operator["outputPartitions"], partitions.to_string());
        assert_eq!(operator["metrics"], "notExposed");
        assert_eq!(operator["observations"], 0);
    }
}

#[test]
fn all_observations_labels_duplicates_and_native_fields_survive_old_limits() {
    let mut metrics = MetricsSet::new();
    let big = 9_007_199_254_740_993_usize;
    let partition = u32::MAX as usize + 1;
    for position in 0..70 {
        let metric = Metric::new_with_labels(
            MetricValue::Count {
                name: AWKWARD.repeat(100).into(),
                count: count(big),
            },
            Some(partition),
            (0..20)
                .map(|index| Label::new("repeated", format!("{index}:{AWKWARD}")))
                .collect(),
        );
        metrics.push(Arc::new(match position {
            0 => metric
                .with_type(MetricType::Summary)
                .with_category(MetricCategory::Uncategorized),
            1 => metric.with_category(MetricCategory::Rows),
            2 => metric.with_category(MetricCategory::Bytes),
            3 => metric.with_category(MetricCategory::Timing),
            _ => metric,
        }));
    }
    let mut source = plan(1, Vec::new(), Some(metrics));
    let mutable = Arc::get_mut(&mut source).unwrap();
    mutable.name = AWKWARD.repeat(100);
    mutable.label = AWKWARD.repeat(200);
    let frozen = frozen(&source);
    assert_eq!(frozen.counts().observations, 70);
    assert_eq!(frozen.counts().summaries, 1);
    assert_eq!(source.metrics_calls.load(Ordering::SeqCst), 1);
    assert_eq!(source.execute_calls.load(Ordering::SeqCst), 0);
    let records = records(&frozen);
    let observations = of_kind(&records, "observation").collect::<Vec<_>>();
    assert_eq!(observations.len(), 70);
    for (position, observation) in observations.iter().enumerate() {
        assert_eq!(observation["position"], position);
        assert_eq!(observation["name"], AWKWARD.repeat(100));
        assert_eq!(observation["partition"], partition as u64);
        assert_eq!(
            observation["value"],
            json!({"variant":"count","count":big.to_string()})
        );
        let labels = observation["labels"].as_array().unwrap();
        assert_eq!(labels.len(), 20);
        for (index, label) in labels.iter().enumerate() {
            assert_eq!(
                label,
                &json!({"name":"repeated","value":format!("{index}:{AWKWARD}")})
            );
        }
    }
    assert_eq!(observations[0]["metricType"], "summary");
    assert_eq!(observations[0]["category"], "uncategorized");
    assert_eq!(observations[1]["metricType"], "dev");
    assert_eq!(observations[1]["category"], "rows");
    assert_eq!(observations[2]["category"], "bytes");
    assert_eq!(observations[3]["category"], "timing");
    assert!(observations[4].get("category").is_none());
    let summary = of_kind(&records, "summary").next().unwrap();
    assert_eq!(summary["metricType"], "summary");
    assert_eq!(summary["sources"], json!((0..70).collect::<Vec<_>>()));
    assert_eq!(summary["value"]["count"], (big * 70).to_string());
    let operator = of_kind(&records, "operator").next().unwrap();
    assert_eq!(operator["nativeKind"], source.name);
    assert_eq!(
        operator["nativeLabel"],
        datafusion::physical_plan::displayable(source.as_ref())
            .one_line()
            .to_string()
    );
    assert_eq!(operator["observations"], 70);
}

#[test]
fn all_seventeen_engine_variants_keep_exact_values_and_engine_native_displays() {
    let pruning = PruningMetrics::new();
    pruning.add_pruned(2);
    pruning.add_matched(3);
    pruning.add_fully_matched(1);
    let values = vec![
        MetricValue::OutputRows(count(1)),
        MetricValue::ElapsedCompute(time(0)),
        MetricValue::SpillCount(count(2)),
        MetricValue::SpilledBytes(count(3)),
        MetricValue::OutputBytes(count(4)),
        MetricValue::OutputBatches(count(5)),
        MetricValue::SpilledRows(count(6)),
        MetricValue::CurrentMemoryUsage(gauge(7)),
        MetricValue::Count {
            name: "count".into(),
            count: count(8),
        },
        MetricValue::Gauge {
            name: "gauge".into(),
            gauge: gauge(9),
        },
        MetricValue::PeakMemoryUsage {
            name: "peak".into(),
            gauge: gauge(10),
        },
        MetricValue::Time {
            name: "time".into(),
            time: time(11),
        },
        MetricValue::StartTimestamp(Timestamp::new()),
        MetricValue::EndTimestamp(Timestamp::new()),
        MetricValue::PruningMetrics {
            name: "pruning".into(),
            pruning_metrics: pruning,
        },
        MetricValue::Ratio {
            name: "ratio".into(),
            ratio_metrics: ratio(2, 3, RatioMergeStrategy::AddPartAddTotal, true),
        },
        custom(AWKWARD.repeat(200), false),
    ];
    let displays = values.iter().map(ToString::to_string).collect::<Vec<_>>();
    let summary_displays = values[..16]
        .iter()
        .map(|value| {
            let mut aggregate = value.new_empty();
            aggregate.aggregate(value);
            aggregate.to_string()
        })
        .collect::<Vec<_>>();
    let expected = [
        json!({"variant":"outputRows","count":"1"}),
        json!({"variant":"elapsedCompute","nanos":"0"}),
        json!({"variant":"spillCount","count":"2"}),
        json!({"variant":"spilledBytes","count":"3"}),
        json!({"variant":"outputBytes","count":"4"}),
        json!({"variant":"outputBatches","count":"5"}),
        json!({"variant":"spilledRows","count":"6"}),
        json!({"variant":"currentMemoryUsage","gauge":"7"}),
        json!({"variant":"count","count":"8"}),
        json!({"variant":"gauge","gauge":"9"}),
        json!({"variant":"peakMemoryUsage","gauge":"10"}),
        json!({"variant":"time","nanos":"11"}),
        json!({"variant":"startTimestamp","timestamp":null}),
        json!({"variant":"endTimestamp","timestamp":null}),
        json!({"variant":"pruningMetrics","pruned":"2","matched":"3","fullyMatched":"1"}),
        json!({"variant":"ratio","part":"2","total":"3","mergeStrategy":"addPartAddTotal","displayRawValues":true}),
        json!({"variant":"custom"}),
    ];
    let frozen = frozen(&plan(1, Vec::new(), Some(metric_set(values))));
    assert_eq!(frozen.counts().observations, 17);
    assert_eq!(frozen.counts().summaries, 16);
    let records = records(&frozen);
    let observations = of_kind(&records, "observation").collect::<Vec<_>>();
    for (index, observation) in observations.iter().enumerate() {
        assert_eq!(observation["value"], expected[index]);
        assert_eq!(observation["nativeDisplay"], displays[index]);
        assert!(observation.get("partition").is_none());
    }
    let summaries = of_kind(&records, "summary").collect::<Vec<_>>();
    for index in 0..16 {
        let summary = summaries
            .iter()
            .copied()
            .find(|summary| summary["sources"] == json!([index]))
            .unwrap();
        assert_eq!(summary["nativeDisplay"], summary_displays[index]);
        if index != 1 {
            assert_eq!(summary["value"], expected[index]);
        }
    }
    for (source, nanos) in [(1, Some("1")), (12, None), (13, None)] {
        let summary = summaries
            .iter()
            .copied()
            .find(|summary| summary["sources"] == json!([source]))
            .unwrap();
        assert_eq!(summary["recorded"], 0);
        if let Some(nanos) = nanos {
            assert_eq!(summary["value"]["nanos"], nanos);
        }
    }
}

#[test]
fn summaries_group_by_variant_and_use_native_peak_and_zero_time_rules() {
    let frozen = frozen(&plan(
        1,
        Vec::new(),
        Some(metric_set([
            MetricValue::Count {
                name: "same".into(),
                count: count(2),
            },
            MetricValue::Gauge {
                name: "same".into(),
                gauge: gauge(3),
            },
            MetricValue::Count {
                name: "same".into(),
                count: count(5),
            },
            MetricValue::PeakMemoryUsage {
                name: "peak".into(),
                gauge: gauge(3),
            },
            MetricValue::PeakMemoryUsage {
                name: "peak".into(),
                gauge: gauge(5),
            },
            MetricValue::Time {
                name: "zero".into(),
                time: time(0),
            },
            MetricValue::Time {
                name: "zero".into(),
                time: time(0),
            },
            MetricValue::Time {
                name: "zero".into(),
                time: time(5),
            },
        ])),
    ));
    let records = records(&frozen);
    let summaries = of_kind(&records, "summary").collect::<Vec<_>>();
    assert_eq!(summaries.len(), 4);
    let summary = |variant: &str| {
        summaries
            .iter()
            .copied()
            .find(|record| record["value"]["variant"] == variant)
            .unwrap()
    };
    assert_eq!(summary("count")["value"]["count"], "7");
    assert_eq!(summary("count")["sources"], json!([0, 2]));
    assert_eq!(summary("gauge")["value"]["gauge"], "3");
    assert_eq!(summary("peakMemoryUsage")["value"]["gauge"], "8");
    assert_eq!(summary("time")["value"]["nanos"], "7");
    assert_eq!(summary("time")["recorded"], 1);
}

#[test]
fn ratios_keep_first_strategy_and_display_options_and_last_set_component() {
    for (strategy, wire_strategy, part, total) in [
        (
            RatioMergeStrategy::AddPartAddTotal,
            "addPartAddTotal",
            "5",
            "30",
        ),
        (
            RatioMergeStrategy::AddPartSetTotal,
            "addPartSetTotal",
            "5",
            "20",
        ),
        (
            RatioMergeStrategy::SetPartAddTotal,
            "setPartAddTotal",
            "3",
            "30",
        ),
    ] {
        let frozen = frozen(&plan(
            1,
            Vec::new(),
            Some(metric_set([
                MetricValue::Ratio {
                    name: "ratio".into(),
                    ratio_metrics: ratio(2, 10, strategy, false),
                },
                MetricValue::Ratio {
                    name: "ratio".into(),
                    ratio_metrics: ratio(3, 20, RatioMergeStrategy::AddPartAddTotal, true),
                },
            ])),
        ));
        let records = records(&frozen);
        let summary = of_kind(&records, "summary").next().unwrap();
        assert_eq!(summary["rule"], "ratio");
        assert_eq!(summary["sources"], json!([0, 1]));
        assert_eq!(
            summary["value"],
            json!({
                "variant":"ratio","part":part,"total":total,
                "mergeStrategy":wire_strategy,"displayRawValues":false,
            })
        );
        assert!(!summary["nativeDisplay"].as_str().unwrap().contains('('));
    }
}

#[test]
fn timestamps_keep_missing_distinct_from_recorded_and_use_earliest_and_latest() {
    let early = Timestamp::new();
    early.set("1970-01-01T00:00:00Z".parse().unwrap());
    let late = Timestamp::new();
    late.set(early.value().unwrap() + Duration::from_secs(1));
    let frozen = frozen(&plan(
        1,
        Vec::new(),
        Some(metric_set([
            MetricValue::StartTimestamp(late.clone()),
            MetricValue::StartTimestamp(Timestamp::new()),
            MetricValue::StartTimestamp(early.clone()),
            MetricValue::EndTimestamp(early),
            MetricValue::EndTimestamp(Timestamp::new()),
            MetricValue::EndTimestamp(late),
        ])),
    ));
    let records = records(&frozen);
    let observations = of_kind(&records, "observation").collect::<Vec<_>>();
    assert_eq!(observations[1]["value"]["timestamp"], Value::Null);
    assert_eq!(observations[4]["value"]["timestamp"], Value::Null);
    let summaries = of_kind(&records, "summary").collect::<Vec<_>>();
    for (rule, expected) in [("earliest", observations[2]), ("latest", observations[5])] {
        let summary = summaries
            .iter()
            .copied()
            .find(|summary| summary["rule"] == rule)
            .unwrap();
        assert_eq!(summary["recorded"], 2);
        assert_eq!(summary["value"], expected["value"]);
    }
    assert_eq!(
        observations[2]["value"]["timestamp"],
        "1970-01-01T00:00:00.000000000Z"
    );
    for observation in [
        observations[0],
        observations[2],
        observations[3],
        observations[5],
    ] {
        let timestamp = observation["value"]["timestamp"].as_str().unwrap();
        assert_eq!(timestamp.len(), 30);
        assert!(timestamp.ends_with('Z'));
    }
}

#[test]
fn shared_instances_are_numbered_once_but_every_parent_input_edge_survives() {
    let shared = plan(
        1,
        Vec::new(),
        Some(metric_set([MetricValue::OutputRows(count(7))])),
    );
    let left = plan(
        1,
        vec![erased(&shared), erased(&shared)],
        Some(MetricsSet::new()),
    );
    let right = plan(1, vec![erased(&shared)], None);
    let root = plan(
        1,
        vec![erased(&left), erased(&right)],
        Some(MetricsSet::new()),
    );
    let executed = ExecutedPlan::new(erased(&root));
    let frozen = freeze_runtime_evidence(&executed, BUDGET, || false).unwrap();
    assert_eq!(frozen.counts().operator_instances, 4);
    assert_eq!(frozen.counts().observations, 1);
    assert_eq!(frozen.instance_of(&erased(&root)), Some(0));
    assert_eq!(frozen.instance_of(&erased(&left)), Some(1));
    assert_eq!(frozen.instance_of(&erased(&shared)), Some(2));
    assert_eq!(frozen.instance_of(&erased(&right)), Some(3));
    assert_eq!(
        frozen.instance_of(&erased(&plan(1, Vec::new(), None))),
        None
    );
    let records = records(&frozen);
    let operators = of_kind(&records, "operator").collect::<Vec<_>>();
    assert_eq!(
        operators
            .iter()
            .map(|operator| operator["instance"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 3]
    );
    assert_eq!(operators[0]["parents"], json!([]));
    assert_eq!(
        operators[2]["parents"],
        json!([
            {"parent":1,"input":0}, {"parent":1,"input":1}, {"parent":3,"input":0},
        ])
    );
    assert_eq!(operators[1]["metrics"], "exposed");
    assert_eq!(operators[3]["metrics"], "notExposed");
    for plan in [&root, &left, &right, &shared] {
        assert_eq!(plan.metrics_calls.load(Ordering::SeqCst), 1);
        assert_eq!(plan.execute_calls.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn exact_encoded_budget_succeeds_and_one_byte_less_discards_the_runtime_snapshot() {
    let source = plan(
        1,
        Vec::new(),
        Some(metric_set([custom(AWKWARD.repeat(200), false)])),
    );
    let executed = ExecutedPlan::new(erased(&source));
    let baseline = freeze_runtime_evidence(&executed, BUDGET, || false).unwrap();
    let exact = baseline.encoded_records().len() as u64;
    let retained = freeze_runtime_evidence(&executed, exact, || false).unwrap();
    assert_eq!(retained.encoded_records(), baseline.encoded_records());
    let failure = freeze_runtime_evidence(&executed, exact - 1, || false).unwrap_err();
    assert_eq!(failure.kind(), FreezeFailureKind::ExceedsBudget);
    assert!(failure.at_least_observations() >= 1);
    assert_eq!(source.execute_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn budget_stops_custom_formatting_before_materializing_its_unbounded_display() {
    let writes = Arc::new(AtomicUsize::new(0));
    let source = plan(
        1,
        Vec::new(),
        Some(metric_set([MetricValue::Custom {
            name: "streaming".into(),
            value: Arc::new(CustomText {
                text: AWKWARD.into(),
                panic: false,
                chunks: 100_000,
                writes: Some(writes.clone()),
                ignore_write_error: false,
                return_error: false,
            }),
        }])),
    );
    let failure =
        freeze_runtime_evidence(&ExecutedPlan::new(erased(&source)), 1024, || false).unwrap_err();
    assert_eq!(failure.kind(), FreezeFailureKind::ExceedsBudget);
    assert!(writes.load(Ordering::SeqCst) < 100_000);
}

#[test]
fn cancellation_during_capture_and_panicking_custom_formatters_return_typed_failures() {
    let source = plan(
        1,
        Vec::new(),
        Some(metric_set(
            (0..100).map(|_| MetricValue::OutputRows(count(1))),
        )),
    );
    let executed = ExecutedPlan::new(erased(&source));
    let checks = Cell::new(0);
    let failure = freeze_runtime_evidence(&executed, BUDGET, || {
        checks.set(checks.get() + 1);
        checks.get() >= 5
    })
    .unwrap_err();
    assert_eq!(failure.kind(), FreezeFailureKind::Canceled);
    assert!(checks.get() >= 5);
    let panic_source = plan(
        1,
        Vec::new(),
        Some(metric_set([custom(String::new(), true)])),
    );
    let failure =
        freeze_runtime_evidence(&ExecutedPlan::new(erased(&panic_source)), BUDGET, || false)
            .unwrap_err();
    assert_eq!(failure.kind(), FreezeFailureKind::FormatterPanicked);
    assert_eq!(panic_source.execute_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn swallowed_formatter_write_errors_discard_the_entire_runtime_evidence() {
    let source = plan(
        1,
        Vec::new(),
        Some(metric_set([MetricValue::Custom {
            name: "swallowed-error".into(),
            value: Arc::new(CustomText {
                text: "x".repeat(16_384),
                panic: false,
                chunks: 1,
                writes: None,
                ignore_write_error: true,
                return_error: false,
            }),
        }])),
    );
    let failure =
        freeze_runtime_evidence(&ExecutedPlan::new(erased(&source)), 1024, || false).unwrap_err();
    assert_eq!(failure.kind(), FreezeFailureKind::ExceedsBudget);
    assert_eq!(failure.at_least_observations(), 1);
}

#[test]
fn formatter_error_without_budget_exhaustion_is_a_typed_formatting_failure() {
    let source = plan(
        1,
        Vec::new(),
        Some(metric_set([MetricValue::Custom {
            name: "formatter-error".into(),
            value: Arc::new(CustomText {
                text: "small value".into(),
                panic: false,
                chunks: 1,
                writes: None,
                ignore_write_error: false,
                return_error: true,
            }),
        }])),
    );
    let failure =
        freeze_runtime_evidence(&ExecutedPlan::new(erased(&source)), BUDGET, || false).unwrap_err();
    assert_eq!(failure.kind(), FreezeFailureKind::FormattingFailed);
}

#[test]
fn frozen_records_and_summaries_are_isolated_from_later_engine_metric_mutation() {
    let original = count(3);
    let source = plan(
        1,
        Vec::new(),
        Some(metric_set([
            MetricValue::OutputRows(original.clone()),
            MetricValue::OutputRows(original.clone()),
        ])),
    );
    let frozen = frozen(&source);
    assert_eq!(
        original.value(),
        3,
        "summary accumulation must not mutate its input Arcs"
    );
    let original_bytes = frozen.encoded_records().to_vec();
    original.add(100);
    assert_eq!(frozen.encoded_records(), original_bytes);
    let records = records(&frozen);
    assert!(of_kind(&records, "observation").all(|record| record["value"]["count"] == "3"));
    assert_eq!(
        of_kind(&records, "summary").next().unwrap()["value"]["count"],
        "6"
    );
}

/// Produce real engine records for the frontend decoder's optional cross-stack
/// regression. The explicit path must not exist; this never updates a repository
/// fixture. It exercises a fully drained in-memory graph, not the Worker's
/// pending terminal barrier or segmented delivery.
#[tokio::test]
#[ignore = "set PRISENA_RUN_EVIDENCE_EXPORT to a new output file for decoder validation"]
async fn export_real_run_evidence_for_decoder() {
    use std::io::Write;

    use datafusion::arrow::array::Int64Array;
    use datafusion::arrow::datatypes::{DataType, Field};
    use datafusion::arrow::record_batch::RecordBatch;
    use datafusion::datasource::MemTable;
    use datafusion::physical_plan::ExecutionPlanProperties;
    use prisena_model::query_result::{PlanProducer, QueryCaptureProfileV1, RuntimeMetricsCapture};
    use prisena_model::run_evidence::{
        PlanEvidenceHeadV1, RUN_EVIDENCE_SCHEMA_V1, RunEvidenceRecordV1, RunPlanEvidenceLimitsV1,
    };

    let export_path = std::env::var_os("PRISENA_RUN_EVIDENCE_EXPORT")
        .filter(|path| !path.is_empty())
        .expect("set PRISENA_RUN_EVIDENCE_EXPORT to an explicit new output file");
    let schema = Arc::new(Schema::new(vec![Field::new(
        "value",
        DataType::Int64,
        false,
    )]));
    let partitions = (0..4)
        .map(|partition| {
            vec![
                RecordBatch::try_new(
                    schema.clone(),
                    vec![Arc::new(Int64Array::from(vec![
                        partition * 2,
                        partition * 2 + 1,
                    ]))],
                )
                .unwrap(),
            ]
        })
        .collect::<Vec<_>>();
    let context = SessionContext::new();
    context
        .register_table(
            "data",
            Arc::new(MemTable::try_new(schema, partitions).unwrap()),
        )
        .unwrap();
    const SQL: &str = "SELECT value, value * 2 AS doubled FROM data WHERE value >= 0";
    let planned = context
        .sql(SQL)
        .await
        .unwrap()
        .create_physical_plan()
        .await
        .unwrap();
    assert!(planned.output_partitioning().partition_count() > 1);
    let executed = ExecutedPlan::new(planned);
    assert!(executed.implicit_root());
    let batches = executed
        .execute(context.task_ctx())
        .unwrap()
        .try_collect::<Vec<_>>()
        .await
        .unwrap();
    assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 8);
    let inventory = inventory_runtime_evidence(&executed, BUDGET, || false).unwrap();
    assert_eq!(inventory.instance_of(executed.root()), Some(0));
    let weak = Arc::downgrade(executed.root());
    drop(executed);
    drop(context);
    assert_eq!(weak.strong_count(), 0);
    let frozen = inventory.freeze(BUDGET, || false).unwrap();
    let counts = frozen.counts();
    let native_records = records(&frozen);
    assert_eq!(
        of_kind(&native_records, "operator").count() as u32,
        counts.operator_instances
    );
    assert_eq!(
        of_kind(&native_records, "observation").count() as u64,
        counts.observations
    );
    assert_eq!(
        of_kind(&native_records, "summary").count() as u64,
        counts.summaries
    );
    assert!(counts.observations > 0);

    let producer = PlanProducer {
        namespace: "datafusion",
        engine_version: datafusion::DATAFUSION_VERSION,
    };
    let head = RunEvidenceRecordV1::Head {
        schema_version: RUN_EVIDENCE_SCHEMA_V1,
        run_id: "native-decoder-regression",
        sql: SQL,
        target_revision: "in-memory-native-regression",
        engine_version: datafusion::DATAFUSION_VERSION,
        capture_profile: QueryCaptureProfileV1 {
            runtime_metrics: RuntimeMetricsCapture::Collect,
        },
        plan: PlanEvidenceHeadV1 {
            schema_version: 1,
            producer: &producer,
            limits: RunPlanEvidenceLimitsV1::PRODUCTION,
            warnings: &[],
        },
    };
    let end = RunEvidenceRecordV1::End {
        plan_phases: 0,
        operator_instances: counts.operator_instances,
        observations: counts.observations,
        summaries: counts.summaries,
    };
    let mut segment = Vec::new();
    serde_json::to_writer(&mut segment, &head).unwrap();
    segment.push(b'\n');
    segment.extend_from_slice(frozen.encoded_records());
    serde_json::to_writer(&mut segment, &end).unwrap();
    segment.push(b'\n');
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&export_path)
        .expect("PRISENA_RUN_EVIDENCE_EXPORT must name a new writable output file");
    file.write_all(&segment).unwrap();
}
