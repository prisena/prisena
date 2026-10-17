//! Native prerequisites for ADR-0181. `ExecutedPlan` retains the exact root
//! used for execution; inventory keeps metric handles so plan cleanup can
//! finish before their values are frozen.
//! Neither helper establishes a terminal barrier or claims completeness.
//! The current Worker does not call the complete-evidence freezer yet.

use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::TryReserveError;
use std::fmt;
use std::io::{self, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Weak};
use std::time::Duration;

use datafusion::common::tree_node::{Transformed, TreeNode};
use datafusion::execution::TaskContext;
use datafusion::physical_plan::coalesce_partitions::CoalescePartitionsExec;
use datafusion::physical_plan::metrics::{
    Count, Gauge, MetricCategory, MetricType, MetricValue, MetricsSet, PruningMetrics,
    RatioMergeStrategy, RatioMetrics, Time, Timestamp,
};
use datafusion::physical_plan::scalar_subquery::ScalarSubqueryExec;
use datafusion::physical_plan::{
    ChildrenPropertiesMode, ExecutionPlan, ExecutionPlanProperties, ReplaceChildrenOptions,
    SendableRecordBatchStream, displayable, execute_stream,
};
use prisena_model::run_evidence::{
    MetricCategoryV1, MetricLabelV1, MetricTypeV1, ObservedValueV1, OperatorMetricsV1,
    OperatorParentV1, RatioMergeStrategyV1, RunEvidenceRecordV1, SummaryRuleV1, SummaryValueV1,
};

/// The actual execution root and every wrapper Prisena placed exactly where
/// DataFusion would otherwise build a temporary one whose metrics no plan
/// reaches: the `CoalescePartitionsExec` of a multi-partition root, and those
/// [`coalesce_scalar_subquery_inputs`] gives multi-partition scalar subquery
/// inputs. The freezer marks their operator records `implicit`.
pub struct ExecutedPlan {
    root: Arc<dyn ExecutionPlan>,
    implicit_root: bool,
    wrappers: ImplicitWrappers,
}

/// The `CoalescePartitionsExec` wrappers [`coalesce_scalar_subquery_inputs`]
/// placed, by allocation identity. It keeps no plan alive: each weak
/// reference only pins its allocation, so its address cannot be reused.
#[derive(Debug, Default)]
pub struct ImplicitWrappers {
    nodes: HashMap<usize, Weak<dyn ExecutionPlan>>,
}

impl ImplicitWrappers {
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    fn contains(&self, plan: &Arc<dyn ExecutionPlan>) -> bool {
        self.nodes
            .get(&identity(plan))
            .is_some_and(|wrapper| Weak::ptr_eq(wrapper, &Arc::downgrade(plan)))
    }
}

/// DataFusion 55.1.0's `ScalarSubqueryExec` executes each subquery input (every
/// child after the first, which is its main input) through `execute_stream`, which
/// merges a multi-partition input with a temporary `CoalescePartitionsExec`
/// that no plan reaches, so its metrics would be lost. Give each such input
/// that wrapper in the plan itself, before the Planned phase is drawn: the
/// wrapper then executes as the one instance both physical phases draw, and
/// `execute_stream` finds a single partition and adds nothing.
/// `ScalarSubqueryExec::replace_children` keeps the results container its
/// expressions share. A plan without such an input is returned as the same
/// `Arc`, with no wrappers.
pub fn coalesce_scalar_subquery_inputs(
    plan: Arc<dyn ExecutionPlan>,
) -> datafusion::common::Result<(Arc<dyn ExecutionPlan>, ImplicitWrappers)> {
    let mut wrappers = ImplicitWrappers::default();
    let plan = plan
        .transform_up(|plan| {
            let Some(exec) = plan.downcast_ref::<ScalarSubqueryExec>() else {
                return Ok(Transformed::no(plan));
            };
            let children = plan.children();
            // Only the engine's own layout: the main input, then each
            // subquery input in link order.
            let engine_layout = children.len() == 1 + exec.subqueries().len()
                && children
                    .iter()
                    .skip(1)
                    .zip(exec.subqueries())
                    .all(|(child, link)| Arc::ptr_eq(child, &link.plan));
            let merged =
                |child: &Arc<dyn ExecutionPlan>| child.output_partitioning().partition_count() >= 2;
            if !engine_layout || !children.iter().skip(1).any(|child| merged(child)) {
                return Ok(Transformed::no(plan));
            }
            let mut inputs = Vec::with_capacity(children.len());
            for (index, child) in children.into_iter().enumerate() {
                if index > 0 && merged(child) {
                    let wrapper: Arc<dyn ExecutionPlan> =
                        Arc::new(CoalescePartitionsExec::new(Arc::clone(child)));
                    wrappers
                        .nodes
                        .insert(identity(&wrapper), Arc::downgrade(&wrapper));
                    inputs.push(wrapper);
                } else {
                    inputs.push(Arc::clone(child));
                }
            }
            // The wrapped inputs have one partition: recompute properties.
            let options = ReplaceChildrenOptions::new(ChildrenPropertiesMode::Recompute);
            Ok(Transformed::yes(plan.replace_children(inputs, options)?))
        })?
        .data;
    Ok((plan, wrappers))
}

impl ExecutedPlan {
    pub fn new(planned: Arc<dyn ExecutionPlan>) -> Self {
        Self::with_implicit_wrappers(planned, ImplicitWrappers::default())
    }

    /// `planned` as [`coalesce_scalar_subquery_inputs`] returned it, with the
    /// wrappers it placed.
    pub fn with_implicit_wrappers(
        planned: Arc<dyn ExecutionPlan>,
        wrappers: ImplicitWrappers,
    ) -> Self {
        let implicit_root = planned.output_partitioning().partition_count() > 1;
        let root = if implicit_root {
            Arc::new(CoalescePartitionsExec::new(planned)) as Arc<dyn ExecutionPlan>
        } else {
            planned
        };
        Self {
            root,
            implicit_root,
            wrappers,
        }
    }

    pub fn root(&self) -> &Arc<dyn ExecutionPlan> {
        &self.root
    }
    pub fn implicit_root(&self) -> bool {
        self.implicit_root
    }
    /// The implicit scalar subquery input wrappers of this plan.
    pub fn implicit_wrappers(&self) -> &ImplicitWrappers {
        &self.wrappers
    }

    /// Whether `plan` is a wrapper Prisena added: the implicit root or an
    /// implicit scalar subquery input wrapper of this plan.
    pub fn is_implicit(&self, plan: &Arc<dyn ExecutionPlan>) -> bool {
        (self.implicit_root && Arc::ptr_eq(plan, &self.root)) || self.wrappers.contains(plan)
    }

    /// DataFusion's zero-partition Empty stream remains unchanged. Other roots
    /// already have one partition, so execute_stream creates no hidden wrapper.
    pub fn execute(
        &self,
        context: Arc<TaskContext>,
    ) -> datafusion::common::Result<SendableRecordBatchStream> {
        execute_stream(Arc::clone(&self.root), context)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FrozenEvidenceCounts {
    pub operator_instances: u32,
    pub observations: u64,
    pub summaries: u64,
}

/// A bounded snapshot of operator metadata and MetricsSet membership. It keeps
/// metric handles live, so final plan/stream cleanup can update existing values
/// before [`Self::freeze`] reads them. No ExecutionPlan strong Arc is stored.
/// A Custom metric's opaque implementation can itself retain producer objects;
/// this helper cannot prove that arbitrary implementations release their plans.
///
/// Membership is fixed at inventory time. A later registration is absent from
/// this snapshot, even if its ExecutionPlanMetricsSet is still alive. Callers
/// must establish their producer/registration stop proof before inventory; this
/// type never represents or implies complete evidence by itself.
#[derive(Debug)]
pub struct RuntimeEvidenceInventory {
    operator_records: Vec<u8>,
    metrics: Vec<Option<MetricsSet>>,
    operator_instances: u32,
    observations: u64,
    instances: InstanceIndex,
}

impl RuntimeEvidenceInventory {
    pub fn operator_instances(&self) -> u32 {
        self.operator_instances
    }
    pub fn observations(&self) -> u64 {
        self.observations
    }

    /// Link projections while the original executed root is still alive.
    /// Weak allocation identities reject dead graphs and unrelated operators;
    /// neither addresses nor this index are identities for another Run.
    pub fn instance_of(&self, plan: &Arc<dyn ExecutionPlan>) -> Option<u32> {
        self.instances.instance_of(plan)
    }

    /// Read each captured native value into a detached copy once, then encode
    /// observations and native engine summaries. This consumes the live handles
    /// and never calls an ExecutionPlan or its metrics()/native label formatter.
    /// `max_bytes` counts all operator/observation/summary records and LF bytes,
    /// including the operator prefix already encoded by inventory. Other segment
    /// records remain the caller's responsibility, as in the compatibility helper.
    /// Any stop or failure discards the entire output, never a retained subset.
    pub fn freeze(
        self,
        max_bytes: u64,
        is_cancelled: impl Fn() -> bool,
    ) -> Result<FrozenRuntimeEvidence, FreezeFailure> {
        let observed = self.observations;
        catch_unwind(AssertUnwindSafe(|| {
            freeze_inventory(self, max_bytes, &is_cancelled)
        }))
        .unwrap_or(Err(FreezeFailureKind::ProducerPanicked))
        .map_err(|kind| FreezeFailure {
            kind,
            at_least_observations: observed,
        })
    }
}

/// Immutable encoded runtime records, with no live metric values. Weak plan
/// allocation identities keep no engine object alive and are usable only while
/// the original executed root remains alive. Link projections before releasing
/// that root; the encoded records remain usable after it is gone.
///
/// The records' allocation is their encoded length: growth never reserves
/// past the byte allowance and the buffer is shrunk when freezing ends, so
/// the staged-evidence ledger counts `encoded_records().len()` bytes.
#[derive(Debug)]
pub struct FrozenRuntimeEvidence {
    records: Vec<u8>,
    counts: FrozenEvidenceCounts,
    instances: InstanceIndex,
}

impl FrozenRuntimeEvidence {
    pub fn encoded_records(&self) -> &[u8] {
        &self.records
    }
    pub fn counts(&self) -> FrozenEvidenceCounts {
        self.counts
    }
    pub fn instance_of(&self, plan: &Arc<dyn ExecutionPlan>) -> Option<u32> {
        self.instances.instance_of(plan)
    }
}

#[derive(Debug)]
struct InstanceIndex {
    root: Weak<dyn ExecutionPlan>,
    nodes: HashMap<usize, (u32, Weak<dyn ExecutionPlan>)>,
}

impl InstanceIndex {
    fn instance_of(&self, plan: &Arc<dyn ExecutionPlan>) -> Option<u32> {
        let _original_root = self.root.upgrade()?;
        let (instance, original) = self.nodes.get(&identity(plan))?;
        Weak::ptr_eq(original, &Arc::downgrade(plan)).then_some(*instance)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FreezeFailureKind {
    ExceedsBudget,
    Canceled,
    FormattingFailed,
    FormatterPanicked,
    ProducerPanicked,
    EncodingFailed,
    AllocationFailed,
    IdentityOverflow,
}

/// Failure contains no truncated records. The count states observations
/// already known to exist: the walk reads each instance's MetricsSet
/// membership as it reaches it, before charging that instance to the
/// allowance, so a failure counts every instance the walk reached ("at least
/// N observations", ADR-0181 decision 4), and a failure after the walk
/// counts them all.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FreezeFailure {
    kind: FreezeFailureKind,
    at_least_observations: u64,
}

impl FreezeFailure {
    /// An operator's display or metrics panicked outside the freezer.
    pub(crate) fn panicked() -> Self {
        Self {
            kind: FreezeFailureKind::FormatterPanicked,
            at_least_observations: 0,
        }
    }
    pub fn kind(&self) -> FreezeFailureKind {
        self.kind
    }
    pub fn at_least_observations(&self) -> u64 {
        self.at_least_observations
    }
}

type FreezeResult<T> = Result<T, FreezeFailureKind>;

/// Freeze one retained graph after the caller establishes the appropriate
/// execution/capture state. This function never executes a plan, waits for
/// producers, or infers complete/partial/incomplete from a stream's end.
/// `max_bytes` is the caller's remaining runtime-record allowance after
/// accounting for other non-plan bytes such as head/end records. It counts
/// exact encoded operator/observation/summary bytes and their LF separators;
/// this helper neither emits nor budgets the complete segment by itself.
/// A stop or failure discards the whole output, never a retained subset.
pub fn freeze_runtime_evidence(
    executed: &ExecutedPlan,
    max_bytes: u64,
    is_cancelled: impl Fn() -> bool,
) -> Result<FrozenRuntimeEvidence, FreezeFailure> {
    inventory_runtime_evidence(executed, max_bytes, &is_cancelled)?.freeze(max_bytes, is_cancelled)
}

/// Snapshot the actual DAG, its native labels and each operator's MetricsSet
/// membership, without reading native metric values. This function does not
/// execute, retire or wait for producers. DataFusion's metrics() implementation
/// may itself compute derived metrics; those are captured at this window too.
///
/// Temporary graph Arcs are released before this returns. The returned handles
/// can therefore be frozen after the caller drops all plan/context/table owners,
/// including cleanup that changes already registered metrics. Registrations
/// after this call cannot appear in the snapshot. A caller must prove the
/// relevant producer/registration stop, and must separately capture Raw text
/// while the actual plan is alive if it needs that native evidence.
///
/// The allowance is the complete runtime-record budget, not an additional
/// allowance for inventory. Exact operator bytes and safe minimum observation
/// sizes bound inventory scaffolding; final encoding enforces the same total.
pub fn inventory_runtime_evidence(
    executed: &ExecutedPlan,
    max_bytes: u64,
    is_cancelled: impl Fn() -> bool,
) -> Result<RuntimeEvidenceInventory, FreezeFailure> {
    let mut observed = 0;
    catch_unwind(AssertUnwindSafe(|| {
        inventory_inner(executed, max_bytes, &is_cancelled, &mut observed)
    }))
    .unwrap_or(Err(FreezeFailureKind::ProducerPanicked))
    .map_err(|kind| FreezeFailure {
        kind,
        at_least_observations: observed,
    })
}

fn identity(plan: &Arc<dyn ExecutionPlan>) -> usize {
    Arc::as_ptr(plan).cast::<()>() as usize
}

fn check(cancel: &dyn Fn() -> bool) -> FreezeResult<()> {
    if cancel() {
        Err(FreezeFailureKind::Canceled)
    } else {
        Ok(())
    }
}

struct Node {
    plan: Arc<dyn ExecutionPlan>,
    parents: Vec<OperatorParentV1>,
    metrics: Option<MetricsSet>,
    observations: u32,
}

// Safe serialized lower bounds, including every required field. Real IDs,
// names, displays and labels can only make records larger. Charging before
// growing our graph/frontier bounds their scaffolding by the byte budget.
const MIN_OPERATOR_BYTES: u64 = b"{\"record\":\"operator\",\"instance\":0,\"nativeKind\":\"\",\"nativeLabel\":\"\",\"implicit\":true,\"outputPartitions\":\"0\",\"metrics\":\"exposed\",\"observations\":0,\"parents\":[]}\n".len() as u64;
const MIN_PARENT_BYTES: u64 = b"{\"parent\":0,\"input\":0}".len() as u64;
const MIN_OBSERVATION_BYTES: u64 = b"{\"record\":\"observation\",\"instance\":0,\"position\":0,\"name\":\"\",\"metricType\":\"dev\",\"labels\":[],\"nativeDisplay\":\"\",\"value\":{\"variant\":\"custom\"}}\n".len() as u64;
const MIN_LABEL_BYTES: usize = b"{\"name\":\"\",\"value\":\"\"}".len();

fn charge(lower: &mut u64, bytes: u64, maximum: u64) -> FreezeResult<()> {
    *lower = lower
        .checked_add(bytes)
        .ok_or(FreezeFailureKind::ExceedsBudget)?;
    if *lower > maximum {
        Err(FreezeFailureKind::ExceedsBudget)
    } else {
        Ok(())
    }
}

fn inventory_inner(
    executed: &ExecutedPlan,
    max_bytes: u64,
    cancel: &dyn Fn() -> bool,
    observed: &mut u64,
) -> FreezeResult<RuntimeEvidenceInventory> {
    check(cancel)?;
    let mut nodes: Vec<Node> = Vec::new();
    let mut instances = HashMap::new();
    let mut pending = vec![(Arc::clone(executed.root()), None)];
    let mut lower = 0;
    while let Some((plan, parent)) = pending.pop() {
        check(cancel)?;
        let key = identity(&plan);
        if let Some(&(instance, _)) = instances.get(&key) {
            if let Some(parent) = parent {
                let node: &mut Node = &mut nodes[instance as usize];
                node.parents
                    .try_reserve(1)
                    .map_err(|_| FreezeFailureKind::AllocationFailed)?;
                node.parents.push(parent);
            }
            continue;
        }
        // Read this instance's membership before charging it, so a budget
        // failure still reports every observation the walk reached. Public
        // DataFusion metrics() clones its MetricsSet handles. Membership is
        // captured once, and no later plan traversal can add registrations.
        let metrics = plan.metrics();
        let count = metrics.as_ref().map_or(0, |set| set.iter().count());
        *observed = observed
            .checked_add(count as u64)
            .ok_or(FreezeFailureKind::IdentityOverflow)?;
        let observations = u32::try_from(count).map_err(|_| FreezeFailureKind::IdentityOverflow)?;
        charge(&mut lower, MIN_OPERATOR_BYTES, max_bytes)?;
        charge(
            &mut lower,
            (count as u64)
                .checked_mul(MIN_OBSERVATION_BYTES)
                .ok_or(FreezeFailureKind::ExceedsBudget)?,
            max_bytes,
        )?;
        let instance =
            u32::try_from(nodes.len()).map_err(|_| FreezeFailureKind::IdentityOverflow)?;
        nodes
            .try_reserve(1)
            .map_err(|_| FreezeFailureKind::AllocationFailed)?;
        instances
            .try_reserve(1)
            .map_err(|_| FreezeFailureKind::AllocationFailed)?;
        instances.insert(key, (instance, Arc::downgrade(&plan)));
        let mut parents = Vec::new();
        if let Some(parent) = parent {
            parents
                .try_reserve(1)
                .map_err(|_| FreezeFailureKind::AllocationFailed)?;
            parents.push(parent);
        }
        let children = plan.children();
        charge(
            &mut lower,
            (children.len() as u64)
                .checked_mul(MIN_PARENT_BYTES)
                .ok_or(FreezeFailureKind::ExceedsBudget)?,
            max_bytes,
        )?;
        pending
            .try_reserve(children.len())
            .map_err(|_| FreezeFailureKind::AllocationFailed)?;
        for (input, child) in children.into_iter().enumerate().rev() {
            pending.push((
                Arc::clone(child),
                Some(OperatorParentV1 {
                    parent: instance,
                    input: u32::try_from(input).map_err(|_| FreezeFailureKind::IdentityOverflow)?,
                }),
            ));
        }
        nodes.push(Node {
            plan,
            parents,
            metrics,
            observations,
        });
    }
    let mut writer = RecordWriter::new(Vec::new(), max_bytes, cancel);
    let operator_instances =
        u32::try_from(nodes.len()).map_err(|_| FreezeFailureKind::IdentityOverflow)?;
    // Every membership is known now; the observations follow every operator
    // record, so each prefix must leave room for all of their minimums.
    let minimum_observations = observed
        .checked_mul(MIN_OBSERVATION_BYTES)
        .ok_or(FreezeFailureKind::ExceedsBudget)?;
    let mut captured_metrics = Vec::new();
    captured_metrics
        .try_reserve(nodes.len())
        .map_err(|_| FreezeFailureKind::AllocationFailed)?;
    for (index, node) in nodes.into_iter().enumerate() {
        check(cancel)?;
        let label = bounded_display(
            &displayable(node.plan.as_ref()).one_line(),
            writer.remaining(),
            cancel,
        )?;
        writer.record(&RunEvidenceRecordV1::Operator {
            instance: index as u32,
            native_kind: node.plan.name(),
            native_label: &label,
            implicit: executed.is_implicit(&node.plan),
            output_partitions: node
                .plan
                .output_partitioning()
                .partition_count()
                .to_string(),
            metrics: if node.metrics.is_some() {
                OperatorMetricsV1::Exposed
            } else {
                OperatorMetricsV1::NotExposed
            },
            observations: node.observations,
            parents: node.parents,
        })?;
        if minimum_observations > writer.unwritten() {
            return Err(FreezeFailureKind::ExceedsBudget);
        }
        captured_metrics.push(node.metrics);
    }
    Ok(RuntimeEvidenceInventory {
        operator_records: writer.finish(),
        metrics: captured_metrics,
        operator_instances,
        observations: *observed,
        instances: InstanceIndex {
            root: Arc::downgrade(executed.root()),
            nodes: instances,
        },
    })
}

fn freeze_inventory(
    inventory: RuntimeEvidenceInventory,
    max_bytes: u64,
    cancel: &dyn Fn() -> bool,
) -> FreezeResult<FrozenRuntimeEvidence> {
    check(cancel)?;
    let RuntimeEvidenceInventory {
        operator_records,
        metrics,
        operator_instances,
        observations,
        instances,
    } = inventory;
    if operator_records.len() as u64 > max_bytes {
        return Err(FreezeFailureKind::ExceedsBudget);
    }
    let mut writer = RecordWriter::new(operator_records, max_bytes, cancel);
    let mut summaries = Vec::new();
    for (instance, metrics) in metrics.iter().enumerate() {
        let Some(metrics) = metrics else {
            continue;
        };
        let mut grouped: HashMap<(&str, std::mem::Discriminant<MetricValue>), usize> =
            HashMap::new();
        for (position, metric) in metrics.iter().enumerate() {
            check(cancel)?;
            let position =
                u32::try_from(position).map_err(|_| FreezeFailureKind::IdentityOverflow)?;
            let value = metric.value();
            let name = value.name();
            let metric_type = metric_type(metric.metric_type());
            let category = metric.metric_category().map(category);
            let source_labels = metric.labels();
            let frozen = detached(value);
            let native_display =
                bounded_display(frozen.as_ref().unwrap_or(value), writer.remaining(), cancel)?;
            if source_labels.len().saturating_mul(MIN_LABEL_BYTES) > writer.remaining() {
                return Err(FreezeFailureKind::ExceedsBudget);
            }
            let mut labels = Vec::new();
            labels
                .try_reserve(source_labels.len())
                .map_err(|_| FreezeFailureKind::AllocationFailed)?;
            labels.extend(source_labels.iter().map(|label| MetricLabelV1 {
                name: label.name(),
                value: label.value(),
            }));
            let partition = metric
                .partition()
                .map(|partition| {
                    u64::try_from(partition).map_err(|_| FreezeFailureKind::IdentityOverflow)
                })
                .transpose()?;
            if partition.is_some_and(|partition| partition > 9_007_199_254_740_991) {
                return Err(FreezeFailureKind::IdentityOverflow);
            }
            writer.record(&RunEvidenceRecordV1::Observation {
                instance: instance as u32,
                position,
                name,
                metric_type,
                category,
                partition,
                labels,
                native_display: &native_display,
                value: match &frozen {
                    Some(value) => observed_value(value)?,
                    None => ObservedValueV1::Custom,
                },
            })?;
            let Some(frozen) = frozen else { continue };
            let key = (name, std::mem::discriminant(&frozen));
            let index = if let Some(&index) = grouped.get(&key) {
                index
            } else {
                summaries
                    .try_reserve(1)
                    .map_err(|_| FreezeFailureKind::AllocationFailed)?;
                grouped
                    .try_reserve(1)
                    .map_err(|_| FreezeFailureKind::AllocationFailed)?;
                let index = summaries.len();
                summaries.push(Group {
                    instance: instance as u32,
                    name,
                    metric_type,
                    value: frozen.new_empty(),
                    sources: Vec::new(),
                    recorded: recorded(&frozen).map(|_| 0),
                });
                grouped.insert(key, index);
                index
            };
            let group: &mut Group<'_> = &mut summaries[index];
            group
                .sources
                .try_reserve(1)
                .map_err(|_| FreezeFailureKind::AllocationFailed)?;
            group.sources.push(position);
            if let Some(recorded) = &mut group.recorded {
                *recorded += u32::from(self::recorded(&frozen).unwrap_or(false));
            }
            group.value.aggregate(&frozen);
        }
    }
    for group in &mut summaries {
        check(cancel)?;
        let native_display = bounded_display(&group.value, writer.remaining(), cancel)?;
        writer.record(&RunEvidenceRecordV1::Summary {
            instance: group.instance,
            name: group.name,
            metric_type: group.metric_type,
            rule: summary_rule(&group.value),
            sources: std::mem::take(&mut group.sources),
            recorded: group.recorded,
            native_display: &native_display,
            value: summary_value(&group.value)?,
        })?;
    }
    Ok(FrozenRuntimeEvidence {
        records: writer.finish(),
        counts: FrozenEvidenceCounts {
            operator_instances,
            observations,
            summaries: summaries.len() as u64,
        },
        instances,
    })
}

struct Group<'a> {
    instance: u32,
    name: &'a str,
    metric_type: MetricTypeV1,
    value: MetricValue,
    sources: Vec<u32>,
    recorded: Option<u32>,
}

struct RecordWriter<'a> {
    bytes: Vec<u8>,
    maximum: u64,
    cancel: &'a dyn Fn() -> bool,
    stop: Option<FreezeFailureKind>,
}

/// The first reservation of a growing record buffer, within its allowance.
const MIN_RECORD_GROWTH: usize = 8 * 1024;

impl<'a> RecordWriter<'a> {
    fn new(bytes: Vec<u8>, maximum: u64, cancel: &'a dyn Fn() -> bool) -> Self {
        Self {
            bytes,
            maximum,
            cancel,
            stop: None,
        }
    }
    fn remaining(&self) -> usize {
        self.unwritten().min(usize::MAX as u64) as usize
    }
    fn unwritten(&self) -> u64 {
        self.maximum.saturating_sub(self.bytes.len() as u64)
    }
    fn record(&mut self, record: &RunEvidenceRecordV1<'_>) -> FreezeResult<()> {
        serde_json::to_writer(&mut *self, record)
            .map_err(|_| self.stop.unwrap_or(FreezeFailureKind::EncodingFailed))?;
        self.write_all(b"\n")
            .map_err(|_| self.stop.unwrap_or(FreezeFailureKind::EncodingFailed))
    }
    /// Grow geometrically, never past the allowance: amortized appends with a
    /// capacity that stays within `maximum` (the caller already checked that
    /// `additional` fits it), rather than `Vec`'s doubling to nearly twice it.
    fn reserve(&mut self, additional: usize) -> Result<(), TryReserveError> {
        let needed = self.bytes.len().saturating_add(additional);
        if needed <= self.bytes.capacity() {
            return Ok(());
        }
        let ceiling = usize::try_from(self.maximum).unwrap_or(usize::MAX);
        let target = self
            .bytes
            .capacity()
            .saturating_mul(2)
            .max(MIN_RECORD_GROWTH)
            .min(ceiling)
            .max(needed);
        self.bytes.try_reserve_exact(target - self.bytes.len())
    }
    /// The encoded records, holding no capacity past their length.
    fn finish(self) -> Vec<u8> {
        let mut bytes = self.bytes;
        bytes.shrink_to_fit();
        bytes
    }
}

impl Write for RecordWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.stop.is_some() {
            return Err(io::Error::other("Run evidence capture stopped"));
        }
        let error = if (self.cancel)() {
            Some(FreezeFailureKind::Canceled)
        } else if bytes.len() > self.remaining() {
            Some(FreezeFailureKind::ExceedsBudget)
        } else if self.reserve(bytes.len()).is_err() {
            Some(FreezeFailureKind::AllocationFailed)
        } else {
            None
        };
        if let Some(kind) = error {
            self.stop = Some(kind);
            return Err(io::Error::other("Run evidence capture stopped"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn bounded_display(
    value: &impl fmt::Display,
    maximum: usize,
    cancel: &dyn Fn() -> bool,
) -> FreezeResult<String> {
    struct Capture<'a> {
        text: String,
        maximum: usize,
        cancel: &'a dyn Fn() -> bool,
        stop: Option<FreezeFailureKind>,
    }
    impl fmt::Write for Capture<'_> {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            if self.stop.is_some() {
                return Err(fmt::Error);
            }
            let error = if (self.cancel)() {
                Some(FreezeFailureKind::Canceled)
            } else if text.len() > self.maximum.saturating_sub(self.text.len()) {
                Some(FreezeFailureKind::ExceedsBudget)
            } else if self.text.try_reserve(text.len()).is_err() {
                Some(FreezeFailureKind::AllocationFailed)
            } else {
                None
            };
            if let Some(kind) = error {
                self.stop = Some(kind);
                return Err(fmt::Error);
            }
            self.text.push_str(text);
            Ok(())
        }
    }
    let mut capture = Capture {
        text: String::new(),
        maximum,
        cancel,
        stop: None,
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        fmt::write(&mut capture, format_args!("{value}"))
    }))
    .map_err(|_| FreezeFailureKind::FormatterPanicked)?;
    if let Some(kind) = capture.stop {
        return Err(kind);
    }
    result.map_err(|_| FreezeFailureKind::FormattingFailed)?;
    Ok(capture.text)
}

fn metric_type(value: MetricType) -> MetricTypeV1 {
    match value {
        MetricType::Summary => MetricTypeV1::Summary,
        MetricType::Dev => MetricTypeV1::Dev,
    }
}
fn category(value: MetricCategory) -> MetricCategoryV1 {
    match value {
        MetricCategory::Rows => MetricCategoryV1::Rows,
        MetricCategory::Bytes => MetricCategoryV1::Bytes,
        MetricCategory::Timing => MetricCategoryV1::Timing,
        MetricCategory::Uncategorized => MetricCategoryV1::Uncategorized,
    }
}
fn strategy(value: &RatioMergeStrategy) -> RatioMergeStrategyV1 {
    match value {
        RatioMergeStrategy::AddPartAddTotal => RatioMergeStrategyV1::AddPartAddTotal,
        RatioMergeStrategy::AddPartSetTotal => RatioMergeStrategyV1::AddPartSetTotal,
        RatioMergeStrategy::SetPartAddTotal => RatioMergeStrategyV1::SetPartAddTotal,
    }
}
fn summary_rule(value: &MetricValue) -> SummaryRuleV1 {
    match value {
        MetricValue::StartTimestamp(_) => SummaryRuleV1::Earliest,
        MetricValue::EndTimestamp(_) => SummaryRuleV1::Latest,
        MetricValue::PruningMetrics { .. } => SummaryRuleV1::PruningSum,
        MetricValue::Ratio { .. } => SummaryRuleV1::Ratio,
        _ => SummaryRuleV1::Sum,
    }
}
fn recorded(value: &MetricValue) -> Option<bool> {
    match value {
        MetricValue::ElapsedCompute(time) | MetricValue::Time { time, .. } => {
            Some(time.value() != 0)
        }
        MetricValue::StartTimestamp(time) | MetricValue::EndTimestamp(time) => {
            Some(time.value().is_some())
        }
        _ => None,
    }
}

// Capture getters into fresh atomics, never clone a live MetricValue. Named
// variants use an empty detached name: the real name remains in the record
// and grouping key, and neither Display nor aggregate reads the inner name.
fn detached(value: &MetricValue) -> Option<MetricValue> {
    fn count(value: usize) -> Count {
        let result = Count::new();
        result.add(value);
        result
    }
    fn gauge(value: usize) -> Gauge {
        let result = Gauge::new();
        result.set(value);
        result
    }
    fn time(value: usize) -> Time {
        let result = Time::new();
        if value != 0 {
            result.add_duration(Duration::from_nanos(value as u64));
        }
        result
    }
    fn timestamp(value: &Timestamp) -> Timestamp {
        let captured = value.value();
        let result = Timestamp::new();
        if let Some(captured) = captured {
            result.set(captured);
        }
        result
    }
    let name = Cow::Borrowed("");
    Some(match value {
        MetricValue::OutputRows(value) => MetricValue::OutputRows(count(value.value())),
        MetricValue::ElapsedCompute(value) => MetricValue::ElapsedCompute(time(value.value())),
        MetricValue::SpillCount(value) => MetricValue::SpillCount(count(value.value())),
        MetricValue::SpilledBytes(value) => MetricValue::SpilledBytes(count(value.value())),
        MetricValue::OutputBytes(value) => MetricValue::OutputBytes(count(value.value())),
        MetricValue::OutputBatches(value) => MetricValue::OutputBatches(count(value.value())),
        MetricValue::SpilledRows(value) => MetricValue::SpilledRows(count(value.value())),
        MetricValue::CurrentMemoryUsage(value) => {
            MetricValue::CurrentMemoryUsage(gauge(value.value()))
        }
        MetricValue::Count { count: value, .. } => MetricValue::Count {
            name,
            count: count(value.value()),
        },
        MetricValue::Gauge { gauge: value, .. } => MetricValue::Gauge {
            name,
            gauge: gauge(value.value()),
        },
        MetricValue::PeakMemoryUsage { gauge: value, .. } => MetricValue::PeakMemoryUsage {
            name,
            gauge: gauge(value.value()),
        },
        MetricValue::Time { time: value, .. } => MetricValue::Time {
            name,
            time: time(value.value()),
        },
        MetricValue::StartTimestamp(value) => MetricValue::StartTimestamp(timestamp(value)),
        MetricValue::EndTimestamp(value) => MetricValue::EndTimestamp(timestamp(value)),
        MetricValue::PruningMetrics {
            pruning_metrics: value,
            ..
        } => {
            let pruned = value.pruned();
            let matched = value.matched();
            let fully_matched = value.fully_matched();
            let result = PruningMetrics::new();
            result.add_pruned(pruned);
            result.add_matched(matched);
            result.add_fully_matched(fully_matched);
            MetricValue::PruningMetrics {
                name,
                pruning_metrics: result,
            }
        }
        MetricValue::Ratio {
            ratio_metrics: value,
            ..
        } => {
            let part = value.part();
            let total = value.total();
            let result = RatioMetrics::new()
                .with_merge_strategy(value.merge_strategy().clone())
                .with_display_raw_values(value.display_raw_values());
            result.set_part(part);
            result.set_total(total);
            MetricValue::Ratio {
                name,
                ratio_metrics: result,
            }
        }
        MetricValue::Custom { .. } => return None,
    })
}

fn timestamp_value(value: &Timestamp) -> FreezeResult<Option<String>> {
    value
        .value()
        .map(|value| {
            let text = value.format("%Y-%m-%dT%H:%M:%S%.9fZ").to_string();
            // The wire's four-digit UTC year shape cannot represent Chrono's
            // extended years. Refuse the capture rather than rewrite the value.
            if text.len() != 30 || !text.is_ascii() {
                return Err(FreezeFailureKind::EncodingFailed);
            }
            Ok(text)
        })
        .transpose()
}

macro_rules! wire_value {
    ($value:expr, $wire:ident) => {
        match $value {
            MetricValue::OutputRows(value) => $wire::OutputRows {
                count: value.value().to_string(),
            },
            MetricValue::ElapsedCompute(value) => $wire::ElapsedCompute {
                nanos: value.value().to_string(),
            },
            MetricValue::SpillCount(value) => $wire::SpillCount {
                count: value.value().to_string(),
            },
            MetricValue::SpilledBytes(value) => $wire::SpilledBytes {
                count: value.value().to_string(),
            },
            MetricValue::OutputBytes(value) => $wire::OutputBytes {
                count: value.value().to_string(),
            },
            MetricValue::OutputBatches(value) => $wire::OutputBatches {
                count: value.value().to_string(),
            },
            MetricValue::SpilledRows(value) => $wire::SpilledRows {
                count: value.value().to_string(),
            },
            MetricValue::CurrentMemoryUsage(value) => $wire::CurrentMemoryUsage {
                gauge: value.value().to_string(),
            },
            MetricValue::Count { count: value, .. } => $wire::Count {
                count: value.value().to_string(),
            },
            MetricValue::Gauge { gauge: value, .. } => $wire::Gauge {
                gauge: value.value().to_string(),
            },
            MetricValue::PeakMemoryUsage { gauge: value, .. } => $wire::PeakMemoryUsage {
                gauge: value.value().to_string(),
            },
            MetricValue::Time { time: value, .. } => $wire::Time {
                nanos: value.value().to_string(),
            },
            MetricValue::StartTimestamp(value) => $wire::StartTimestamp {
                timestamp: timestamp_value(value)?,
            },
            MetricValue::EndTimestamp(value) => $wire::EndTimestamp {
                timestamp: timestamp_value(value)?,
            },
            MetricValue::PruningMetrics {
                pruning_metrics: value,
                ..
            } => $wire::PruningMetrics {
                pruned: value.pruned().to_string(),
                matched: value.matched().to_string(),
                fully_matched: value.fully_matched().to_string(),
            },
            MetricValue::Ratio {
                ratio_metrics: value,
                ..
            } => $wire::Ratio {
                part: value.part().to_string(),
                total: value.total().to_string(),
                merge_strategy: strategy(value.merge_strategy()),
                display_raw_values: value.display_raw_values(),
            },
            MetricValue::Custom { .. } => return Err(FreezeFailureKind::EncodingFailed),
        }
    };
}
fn observed_value(value: &MetricValue) -> FreezeResult<ObservedValueV1> {
    Ok(wire_value!(value, ObservedValueV1))
}
fn summary_value(value: &MetricValue) -> FreezeResult<SummaryValueV1> {
    Ok(wire_value!(value, SummaryValueV1))
}

#[cfg(test)]
#[path = "run_evidence_inventory_tests.rs"]
mod inventory_tests;
