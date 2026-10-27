//! Requested-Layout components of the fixed DF55.1 file/column route.
//! This retains official work-stealing/morsel logic. Only unnameable foreign
//! controls use complete source-field/variant uppers; public types use Layout.
//! No constructor is invoked and no scheduler allocation is hidden here.
use super::foreign::{foreign_fields, foreign_variants};
use super::{
    R, ReconciledInputLayout, add, arc_bytes, growing_hash, index_map, mul, sum, vec_peak,
};
use arrow::array::RecordBatch;
use chrono::{DateTime, Utc};
use datafusion::common::{ColumnStatistics, Statistics};
use datafusion::physical_expr::equivalence::EquivalenceClass;
use datafusion::physical_expr::projection::{ProjectionExpr, ProjectionTargets};
use datafusion::physical_expr::{PhysicalExpr, expressions::Column};
use datafusion::physical_plan::PlanProperties;
use datafusion::physical_plan::coop::CooperativeStream;
use datafusion::physical_plan::empty::EmptyExec;
use datafusion::physical_plan::limit::LocalLimitExec;
use datafusion::physical_plan::metrics::{Metric, MetricsSet};
use datafusion::physical_plan::projection::ProjectionExec;
use datafusion_datasource::PartitionedFile;
use datafusion_datasource::file_scan_config::FileScanConfig;
use datafusion_datasource::file_stream::{
    FileOpenFuture, FileOpener, FileStream, FileStreamMetrics, OnError,
};
use datafusion_datasource::morsel::{Morsel, MorselPlanner, Morselizer, PendingMorselPlanner};
use datafusion_datasource::source::DataSourceExec;
use futures::stream::BoxStream;
use std::alloc::Layout;
use std::any::Any;
use std::collections::VecDeque;
use std::mem::size_of;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug)]
pub(super) struct Components {
    pub(super) scan_controls: usize,
    pub(super) scan_dynamic: usize,
    pub(super) execution_controls: usize,
    pub(super) execution_dynamic: usize,
    pub(super) metric_set: usize,
    pub(super) metric_record: usize,
}

// datafusion-datasource55.1/src/file_stream/scan_state.rs:65--95 and
// work_source.rs:32--63. Only Local/Shared source variants exist. Shared inner
// is exactly one parking_lot Mutex<VecDeque<PartitionedFile>>, not std native
// mutex Boxes. Include both full variants in the inline WorkSource upper.
fn scan_state() -> R<Layout> {
    let work_source = foreign_variants([
        Layout::new::<VecDeque<PartitionedFile>>(),
        Layout::new::<Arc<()>>(),
    ])?;
    foreign_fields([
        work_source,
        Layout::new::<Option<usize>>(),
        Layout::new::<Box<dyn Morselizer>>(),
        Layout::new::<OnError>(),
        Layout::new::<VecDeque<Box<dyn MorselPlanner>>>(),
        Layout::new::<VecDeque<Box<dyn Morsel>>>(),
        Layout::new::<Option<BoxStream<'static, datafusion::error::Result<RecordBatch>>>>(),
        Layout::new::<Option<PendingMorselPlanner>>(),
        Layout::new::<FileStreamMetrics>(),
    ])
}
// morsel/adapters.rs:59--105: Unopened(opener,Box<PartitionedFile>) or
// ReadyStream(BoxStream). The anonymous I/O future captures opener/file, may
// hold one FileOpenFuture over its sole await, then produces one boxed planner.
// All source locals/return variants plus one word of generator state are used
// as a field-order upper. This is not an asserted foreign private ABI Layout.
fn planner() -> R<Layout> {
    foreign_variants([
        foreign_fields([
            Layout::new::<Arc<dyn FileOpener>>(),
            Layout::new::<Box<PartitionedFile>>(),
        ])?,
        Layout::new::<BoxStream<'static, datafusion::error::Result<RecordBatch>>>(),
    ])
}
fn planner_future() -> R<Layout> {
    foreign_fields([
        Layout::new::<Arc<dyn FileOpener>>(),
        Layout::new::<Box<PartitionedFile>>(),
        Layout::new::<FileOpenFuture>(),
        Layout::new::<datafusion::error::Result<Box<dyn MorselPlanner>>>(),
        Layout::new::<usize>(),
    ])
}

// Public Metric owns a MetricValue, labels and partition inline. This route's
// labels are empty and all names are borrowed literals. Every value is either
// Arc<AtomicUsize> or Timestamp's Arc<parking Mutex<Option<DateTime<Utc>>>>.
// No arbitrary string slot or global metrics allocation exemption is used.
pub(super) fn metrics_set() -> R<usize> {
    arc_bytes::<parking_lot::Mutex<MetricsSet>>()
}
pub(super) fn metric_record() -> R<usize> {
    add(
        arc_bytes::<Metric>()?,
        arc_bytes::<AtomicUsize>()?.max(arc_bytes::<parking_lot::Mutex<Option<DateTime<Utc>>>>()?),
    )
}

// The sole count_files_scanned Gauge is registered into a fresh Vec. The
// selected Rust Vec<Arc<Metric>>::push minimum is four pointer slots. Its
// Metric/value controls are the separately priced metadata metric_record.
pub(super) fn initial_metric_slots() -> R<usize> {
    Ok(Layout::array::<Arc<Metric>>(4)
        .map_err(|_| super::NativeLayoutError::Arithmetic)?
        .size())
}

// BaselineMetrics::new registers exactly two Timestamp and four Count/Time
// values, each in its own Metric Arc. Empty labels and enum metric names own
// no Strings. The ordinal is the checked caller's actual total execute count;
// any one Delta plan's shared metrics Vec has at most one initial gauge plus
// six records per such execution, even when rebuilds share that Vec. Pricing
// its complete geometric request history at each call covers fresh and shared
// sets without assuming execution order or borrowing another request family.
pub(super) fn execution_metrics(ordinal: usize) -> R<[usize; 2]> {
    if ordinal == 0 {
        return Err(super::NativeLayoutError::Profile);
    }
    let records = sum([
        mul(6, arc_bytes::<Metric>()?)?,
        mul(4, arc_bytes::<AtomicUsize>()?)?,
        mul(2, arc_bytes::<parking_lot::Mutex<Option<DateTime<Utc>>>>()?)?,
    ])?;
    let slots = vec_peak::<Arc<Metric>>(0, add(1, mul(6, ordinal)?)?)?;
    Ok([records, slots])
}

// Exact source mapping callsites for a <=16 pure-Column native projection:
// ProjectionMapping owns an IndexMap<Expr,ProjectionTargets>, then normalize
// owns a second mapping; EqGroup creates new_classes plus disjoint IndexSets
// and its final lookup/classes. No old equality/order/filter/function input
// enters: DeltaScanExec constructs empty EquivalenceProperties. Consequently
// projected_orderings/dependency-map remain empty, constants are absent and
// each target belongs to one disjoint class (no bridge allocation expansion).
fn projection(fields: usize, names: usize, classes: usize) -> R<usize> {
    type E = Arc<dyn PhysicalExpr>;
    let mapping = index_map::<E, ProjectionTargets>(fields)?;
    let targets = mul(fields, vec_peak::<(E, usize)>(0, fields)?)?;
    let class_sets = mul(fields, index_map::<E, ()>(fields)?)?;
    sum([
        arc_bytes::<ProjectionExec>()?,
        arc_bytes::<PlanProperties>()?,
        vec_peak::<ProjectionExpr>(0, fields)?,
        vec_peak::<(E, String)>(0, fields)?,
        mul(3, mapping)?,
        mul(3, targets)?,
        classes,
        class_sets,
        index_map::<E, usize>(fields)?,
        mul(2, vec_peak::<EquivalenceClass>(0, fields)?)?,
        mul(mul(3, fields)?, arc_bytes::<Column>()?)?,
        mul(6, names)?,
        // projected_constraints collects indices; empty Vec-backed
        // Constraints itself needs no further heap allocation.
        vec_peak::<usize>(0, fields)?,
    ])
}

pub(super) fn components(
    input: &ReconciledInputLayout,
    core: &super::CoreControls,
) -> R<Components> {
    input.validate()?;
    components_with_classes(
        input,
        core,
        index_map::<Arc<dyn PhysicalExpr>, EquivalenceClass>(input.fields)?,
    )
}

pub(super) fn native_components(
    input: &ReconciledInputLayout,
    core: &super::CoreControls,
) -> R<Components> {
    native_components_for(input, core, 64)
}
pub(super) fn checkpoint_components(
    input: &ReconciledInputLayout,
    core: &super::CoreControls,
    recipe: super::CheckpointRecipeLayout,
) -> R<Components> {
    recipe.validate(*input)?;
    native_components_for(input, core, 128)
}
fn native_components_for(
    input: &ReconciledInputLayout,
    core: &super::CoreControls,
    recipe_limit: usize,
) -> R<Components> {
    input.validate()?;
    if !cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) || std::mem::align_of::<datafusion::scalar::ScalarValue>() != 16
        || std::mem::align_of::<EquivalenceClass>() != 16
        || input.active_adds > 16
        || !(1..=recipe_limit).contains(&input.recipe_members)
    {
        return Err(super::NativeLayoutError::Platform);
    }
    let mut parts = components_with_classes(input, core, native_equivalence_map(input.fields)?)?;
    // to_partitioned_file first creates file_value, then clones it into the
    // one-element partition_values Vec. The shared legacy scalar term prices
    // that Vec plus its cloned key/value Boxes/String; the original temporary
    // independently owns another key DataType Box, ScalarValue Box and ID.
    // Compact IDs 0..15 use at most two bytes each. Do not borrow transform-map
    // String or Vec storage for these two actual original Box requests.
    parts.scan_dynamic = add(
        parts.scan_dynamic,
        mul(
            input.active_adds,
            sum([
                size_of::<arrow::datatypes::DataType>(),
                size_of::<datafusion::scalar::ScalarValue>(),
                2,
            ])?,
        )?,
    )?;
    // scan::partitioned_files_to_file_groups_with_limit debug-only ownership
    // check creates an independent HashMap<String,usize>, one Path Display
    // String and its cloned key for every actual file. Release builds do not
    // enter this block; neither URL payload nor another map pays this family.
    if cfg!(debug_assertions) {
        let paths = add(
            mul(input.active_adds, input.root_url_bytes)?,
            mul(3, input.path_bytes)?,
        )?;
        parts.scan_dynamic = add(
            parts.scan_dynamic,
            sum([
                growing_hash::<(String, usize)>(input.active_adds)?,
                mul(2, paths)?,
            ])?,
        )?;
    }
    // Legacy components retain their original byte contract. In the native
    // multi-file route the adapters create a future/planner/morsel per file,
    // not once for the entire DataSourceExec. They may run sequentially, but
    // each request is independently prepaid before the official execution.
    let additional = input.active_adds.saturating_sub(1);
    parts.execution_controls = add(
        parts.execution_controls,
        mul(additional, per_file_controls()?)?,
    )?;
    // Ready planner/morsel queues can retain up to A entries, and each file's
    // ReadyStream independently creates its one Box<Morsel> Vec.
    if additional != 0 {
        parts.execution_dynamic = sum([
            parts.execution_dynamic,
            vec_peak::<Box<dyn MorselPlanner>>(0, input.active_adds)?,
            vec_peak::<Box<dyn Morsel>>(0, input.active_adds)?,
            mul(additional, size_of::<Box<dyn Morsel>>())?,
        ])?;
    }
    Ok(parts)
}
fn per_file_controls() -> R<usize> {
    sum([
        planner_future()?.size(),
        size_of::<
            futures::future::BoxFuture<'static, datafusion::error::Result<Box<dyn MorselPlanner>>>,
        >(),
        mul(2, planner()?.size())?,
        size_of::<BoxStream<'static, datafusion::error::Result<RecordBatch>>>(),
        size_of::<PartitionedFile>(),
    ])
}

fn native_equivalence_map(count: usize) -> R<usize> {
    // IndexMap2.14 IndexMapCore owns HashTable<usize> plus Vec<Bucket<K,V>>.
    // Bucket has precisely hash:usize, key:E, value:EquivalenceClass. The
    // latter contains Option<AcrossPartitions::Uniform(Option<ScalarValue>)>,
    // so Decimal128 keeps alignment16 even when constants are actually None.
    // Pay the complete field-permutation upper and real alignment, separately
    // from the older helper's unchanged alignment<=8 source profile.
    let bucket = foreign_fields([
        Layout::new::<usize>(),
        Layout::new::<Arc<dyn PhysicalExpr>>(),
        Layout::new::<EquivalenceClass>(),
    ])?;
    if count == 0 {
        return Ok(0);
    }
    let buckets = if count < 4 {
        4
    } else if count < 8 {
        8
    } else if count < 15 {
        16
    } else {
        count
            .checked_mul(8)
            .and_then(|n| n.checked_div(7))
            .and_then(usize::checked_next_power_of_two)
            .ok_or(super::NativeLayoutError::Arithmetic)?
    };
    let usable = if buckets < 8 {
        buckets - 1
    } else {
        buckets / 8 * 7
    };
    let entries = mul(count.max(usable), bucket.size())?;
    // As in the existing IndexMap source family, old/new table and entry
    // storage may overlap on growth. There is no borrowed unrelated margin.
    mul(
        2,
        add(
            super::hash_bytes(count, size_of::<usize>(), std::mem::align_of::<usize>())?,
            entries,
        )?,
    )
}

fn components_with_classes(
    input: &ReconciledInputLayout,
    core: &super::CoreControls,
    classes: usize,
) -> R<Components> {
    input.validate()?;
    let a = input.active_adds;
    let f = input.fields;
    let width = add(f, 1)?;
    let url_strings = add(mul(a, input.root_url_bytes)?, mul(3, input.path_bytes)?)?;
    let scalar = add(
        size_of::<datafusion::scalar::ScalarValue>(),
        size_of::<arrow::datatypes::DataType>(),
    )?;
    // Core get_data_scan_plan creates one local-store group and one custom
    // DataSourceExec; optional LocalLimit follows it, and native ProjectionExec
    // follows Delta. EmptyExec is a distinct alternate path, also prepaid.
    let scan_controls = sum([
        arc_bytes::<DataSourceExec>()?,
        arc_bytes::<FileScanConfig>()?,
        arc_bytes::<LocalLimitExec>()?,
        arc_bytes::<EmptyExec>()?,
        mul(3, arc_bytes::<PlanProperties>()?)?,
        arc_bytes::<OnceLock<Option<Arc<dyn Any + Send + Sync>>>>()?,
        mul(a, arc_bytes::<Statistics>()?)?,
        projection(f, input.field_name_bytes, classes)?,
    ])?;
    let replay_map = growing_hash::<(
        url::Url,
        (Statistics, Option<delta_kernel::expressions::StructData>),
    )>(a)?;
    let scan_dynamic = sum([
        // Visiting, collected replay, grouped PFs and one file-group vector
        // coexist while inputs move between their official containers.
        mul(
            2,
            vec_peak::<u8>(0, mul(a, core.file_context_inner_stride)?)?,
        )?,
        mul(2, vec_peak::<u8>(0, mul(a, core.file_context_stride)?)?)?,
        replay_map,
        mul(3, vec_peak::<PartitionedFile>(0, a)?)?,
        vec_peak::<datafusion_datasource::file_groups::FileGroup>(0, 1)?,
        // Per-file synthetic Dictionary<UInt16,Utf8> ScalarValue and all
        // genuine URL/decoded Path/store URL temporary owned strings.
        mul(
            a,
            add(
                scalar,
                add(size_of::<datafusion::scalar::ScalarValue>(), 2)?,
            )?,
        )?,
        mul(5, url_strings)?,
        mul(3, input.root_url_bytes)?,
        // Group-by-store key/value; one store even for all sixteen files.
        growing_hash::<(
            (datafusion::execution::object_store::ObjectStoreUrl, bool),
            Vec<PartitionedFile>,
        )>(1)?,
        // NoStats has unknown column stats; current partition statistics have
        // <=1 real nullable string value (min/max copies remain distinct).
        mul(3, vec_peak::<ColumnStatistics>(0, width)?)?,
        growing_hash::<(String, ColumnStatistics)>(input.partition_columns)?,
        mul(4, input.partition_value_bytes)?,
        input.partition_key_bytes,
        vec_peak::<Option<u64>>(0, a)?,
        vec_peak::<bool>(0, a)?,
        // Fresh canonical compact-ID map and transforms; no DV entries or
        // public-file-ID map is populated in the selected private provider.
        growing_hash::<(String, delta_kernel::ExpressionRef)>(a)?,
        mul(2, a)?,
    ])?;
    let execution_controls = sum([
        size_of::<CooperativeStream<FileStream>>(),
        scan_state()?.size(),
        // morsel/adapters.rs FileOpenerMorselizer has one field, the opener
        // Arc. Its enclosing module reexports the concrete type crate-private;
        // use this complete one-field foreign upper, not a fake public Layout.
        foreign_fields([Layout::new::<Arc<dyn FileOpener>>()])?.size(),
        // One shared source control (normal work stealing). The sibling state
        // and its queue are source work, never a scheduler/bootstrap exclusion.
        arc_bytes::<parking_lot::Mutex<VecDeque<PartitionedFile>>>()?,
        // Future .boxed() is boxed again by PendingMorselPlanner::new; the
        // erased first future, fat-pointer second box, planner and morsel all
        // have distinct allocation lifetimes, prepaid even if sequential.
        planner_future()?.size(),
        size_of::<
            futures::future::BoxFuture<'static, datafusion::error::Result<Box<dyn MorselPlanner>>>,
        >(),
        mul(2, planner()?.size())?,
        size_of::<BoxStream<'static, datafusion::error::Result<RecordBatch>>>(),
        size_of::<PartitionedFile>(),
    ])?;
    let execution_dynamic = sum([
        // from_config clones into a Vec, then a queue. FileStreamBuilder also
        // clones the group before choosing Shared; account all overlapping
        // lists and nested path/partition Scalar payloads, not only len(A).
        mul(3, vec_peak::<PartitionedFile>(0, a)?)?,
        mul(3, url_strings)?,
        mul(
            mul(3, a)?,
            add(
                scalar,
                add(size_of::<datafusion::scalar::ScalarValue>(), 2)?,
            )?,
        )?,
        // The official adapter yields one planner and one morsel per file;
        // ready queues retain their allocated minimum four fat-pointer slots.
        vec_peak::<Box<dyn MorselPlanner>>(0, 1)?,
        vec_peak::<Box<dyn Morsel>>(0, 1)?,
        // Each ReadyStream plan allocates vec![Box<Morsel>] separately.
        size_of::<Box<dyn Morsel>>(),
    ])?;
    Ok(Components {
        scan_controls,
        scan_dynamic,
        execution_controls,
        execution_dynamic,
        metric_set: metrics_set()?,
        metric_record: metric_record()?,
    })
}

// FileScanConfig::with_fetch clones this exact generated source profile before
// DataSourceExec creates its new Arc/OnceLock. Source fields are closed by the
// native factory: one local group, full unprojected schema, empty constraints/
// output_ordering and no arbitrary user expression in output_partitioning.
pub(super) fn file_plan_rebuild(input: &ReconciledInputLayout) -> R<usize> {
    input.validate()?;
    let a = input.active_adds;
    let width = add(input.fields, 1)?;
    let paths = add(mul(a, input.root_url_bytes)?, mul(3, input.path_bytes)?)?;
    let scalar_dictionary = sum([
        size_of::<arrow::datatypes::DataType>(),
        size_of::<datafusion::scalar::ScalarValue>(),
        2,
    ])?;
    sum([
        arc_bytes::<DataSourceExec>()?,
        arc_bytes::<FileScanConfig>()?,
        arc_bytes::<OnceLock<Option<Arc<dyn Any + Send + Sync>>>>()?,
        // A current optional LocalLimit also has a bounded source-only clone.
        arc_bytes::<LocalLimitExec>()?,
        arc_bytes::<PlanProperties>()?,
        vec_peak::<datafusion_datasource::file_groups::FileGroup>(0, 1)?,
        vec_peak::<PartitionedFile>(0, a)?,
        paths,
        "file:///".len(),
        // Every PF owns one synthetic dictionary scalar and its Vec. Current
        // whole-file file.range/schema/extensions are all absent or empty.
        mul(
            a,
            add(
                size_of::<datafusion::scalar::ScalarValue>(),
                scalar_dictionary,
            )?,
        )?,
        // FileScanConfig.statistics clones its column Vec. Physical unknown
        // values own nothing; include three bounded dictionary scalars per
        // column as the complete selected scalar-variant upper.
        vec_peak::<ColumnStatistics>(0, width)?,
        mul(mul(3, width)?, scalar_dictionary)?,
    ])
}

// Partial source family for the future selected Preview profile and finite
// trusted fixture: ONE official inner source, positive fetch, pinned default
// rule. No arbitrary FSC/window is admitted; complete caller proof stays external.
pub(super) fn preview_limit_source_parts(
    input: &ReconciledInputLayout,
    offset: usize,
) -> R<super::PreviewLimitSourceParts> {
    input.validate()?;
    if !super::preview_source_control_layout_supported(
        size_of::<usize>(),
        size_of::<Arc<()>>(),
        size_of::<String>(),
    ) {
        return Err(super::NativeLayoutError::Platform);
    }
    if input.active_adds == 0
        || input.partition_columns > 1
        || input.field_name_bytes > mul(input.fields, 64)?
        || input.path_bytes > input.source_string_bytes
        || input.root_url_bytes < "file:///".len()
        || input.root_url_bytes > 3 * 4096 + 9
    {
        return Err(super::NativeLayoutError::Profile);
    }
    // Zero offset rewrites this source once. With positive global skip the
    // first rewrite rewraps a GlobalLimit; pushdown_limits then recursively
    // visits that rewritten source child, even with satisfied state. Each visit
    // invokes both with_fetch and with_preserve_order(false) before ancestor
    // admission. This is source-derived multiplicity, not a caller count.
    let source_visits = if offset == 0 { 1 } else { 2 };
    let fsc_clone_count = mul(2, source_visits)?;
    let data_source_exec_count = fsc_clone_count;
    let execution_once_lock_count = fsc_clone_count;
    let recomputed_properties_count = source_visits;
    let a = input.active_adds;
    // Physical file fields exclude the <=1 injected Delta partition column;
    // N+1 is therefore an UPPER, not an equality on partitioned schemas.
    let width = add(input.fields, 1)?;
    let path_upper = add(mul(a, input.root_url_bytes)?, mul(3, input.path_bytes)?)?;
    let id_strings = if a <= 10 {
        a
    } else {
        add(10, mul(2, a - 10)?)?
    };
    // Selected Rust1.98.1 Vec::clone uses slice::to_vec_in(len): one exact
    // requested backing for each clone. Use the actual public ScalarValue
    // Layout, independently of the different kernel Scalar global gate.
    fn clone_vector<T>(n: usize) -> R<usize> {
        Ok(Layout::array::<T>(n)
            .map_err(|_| super::NativeLayoutError::Arithmetic)?
            .size())
    }
    Ok(super::PreviewLimitSourceParts {
        one_fsc: super::PreviewFscCloneParts {
            config_arc: arc_bytes::<FileScanConfig>()?,
            object_store_url: "file:///".len(),
            file_group_vector: clone_vector::<datafusion_datasource::file_groups::FileGroup>(1)?,
            partitioned_file_vector: clone_vector::<PartitionedFile>(a)?,
            owned_paths_upper: path_upper,
            partition_values_vectors: mul(a, clone_vector::<datafusion::scalar::ScalarValue>(1)?)?,
            dictionary_key_boxes: mul(a, Layout::new::<arrow::datatypes::DataType>().size())?,
            dictionary_value_boxes: mul(
                a,
                Layout::new::<datafusion::scalar::ScalarValue>().size(),
            )?,
            compact_id_strings: id_strings,
            aggregate_statistics_vector: clone_vector::<ColumnStatistics>(width)?,
        },
        fsc_clone_count,
        data_source_exec_count,
        execution_once_lock_count,
        recomputed_properties_count,
        data_source_exec_arcs: mul(data_source_exec_count, arc_bytes::<DataSourceExec>()?)?,
        execution_once_lock_arcs: mul(
            execution_once_lock_count,
            arc_bytes::<OnceLock<Option<Arc<dyn Any + Send + Sync>>>>()?,
        )?,
        recomputed_properties_arcs: mul(
            recomputed_properties_count,
            arc_bytes::<PlanProperties>()?,
        )?,
        // eq_properties() has empty fresh classes/orders/constraints, no source
        // filter/projection; output_partitioning None -> UnknownPartitioning(1).
        empty_properties_dynamic: 0,
        statistics_width_upper: width,
    })
}
pub(super) fn preview_sibling_controls() -> R<[usize; 2]> {
    super::group()?;
    if !super::preview_source_control_layout_supported(
        size_of::<usize>(),
        size_of::<Arc<()>>(),
        size_of::<String>(),
    ) {
        return Err(super::NativeLayoutError::Platform);
    }
    Ok([
        // SharedWorkSource's COMPLETE one field is a thin Arc; outer allocation
        // is header + this pointer body, not header + zero-sized unit.
        arc_bytes::<Arc<()>>()?,
        // SharedWorkSourceInner's COMPLETE one field has this public Layout.
        arc_bytes::<parking_lot::Mutex<VecDeque<PartitionedFile>>>()?,
    ])
}
