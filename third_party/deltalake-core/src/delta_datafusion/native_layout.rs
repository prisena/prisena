//! Pure requested-Layout components for the closed native reconciled profile.
//! No pool, constructor, registry, I/O or user-derived global cache lives here.
//! Component arithmetic does not itself grant source/provider/row authority.
use arrow::array::builder::{
    ArrayBuilder, Int32Builder, Int64Builder, MapBuilder, StringBuilder, StructBuilder,
};
use arrow::array::{
    ArrayData, ArrayRef, Int32Array, Int64Array, MapArray, RecordBatch, StringArray, StructArray,
};
use arrow::buffer::Buffer;
use delta_kernel::expressions::{Scalar, StructData};
use delta_kernel::schema::{DataType, StructField, StructType};
use std::alloc::Layout;
use std::mem::{align_of, size_of, size_of_val};
use std::sync::atomic::AtomicUsize;

#[path = "native_layout_datafusion.rs"]
mod datafusion_layout;
#[path = "native_layout_foreign.rs"]
mod foreign;
#[path = "native_layout_transport.rs"]
mod transport;
pub use transport::{
    ClosedNoDvMetadataTransport, closed_nodv_metadata_transport_upper,
    metadata_transport_native_mutex_bytes,
};

/// Only an allocation-free, fixed refusal crosses this pre-constructor API.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeLayoutError {
    /// A checked size, alignment or capacity operation overflowed.
    Arithmetic,
    /// The selected native compiler/target Layout witness is not admitted.
    Platform,
    /// Borrowed dimensions exceed the closed native input profile.
    Profile,
}
impl std::fmt::Display for NativeLayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Arithmetic => "Delta requested Layout overflow",
            Self::Platform => "Delta requested Layout backend is unverified",
            Self::Profile => "Delta requested Layout profile is unadmitted",
        })
    }
}
impl std::error::Error for NativeLayoutError {}
type R<T> = std::result::Result<T, NativeLayoutError>;
fn add(a: usize, b: usize) -> R<usize> {
    a.checked_add(b).ok_or(NativeLayoutError::Arithmetic)
}
fn mul(a: usize, b: usize) -> R<usize> {
    a.checked_mul(b).ok_or(NativeLayoutError::Arithmetic)
}
fn sum<const N: usize>(values: [usize; N]) -> R<usize> {
    values.into_iter().try_fold(0, add)
}
fn up(n: usize, a: usize) -> R<usize> {
    if !a.is_power_of_two() {
        return Err(NativeLayoutError::Platform);
    }
    Ok(add(n, a - 1)? & !(a - 1))
}
/// The selected ArcInner repr(C), independently of its source payload.
pub fn arc_bytes<T>() -> R<usize> {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(l, _)| l.pad_to_align().size())
        .map_err(|_| NativeLayoutError::Arithmetic)
}
/// Public type witnesses accompanying the caller's actual compiler/build gate.
/// This performs no allocation or constructor; capacity/requested-Layout
/// witnesses are independently exercised under that exact locked compiler.
pub fn public_layout_supported() -> bool {
    cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) && size_of::<usize>() == 8
        && size_of::<String>() == 24
        && size_of::<std::sync::Arc<()>>() == 8
        && size_of::<std::collections::HashMap<String, String>>() == 48
        && size_of::<indexmap::IndexMap<String, StructField>>() == 72
        && align_of::<StructField>() <= 8
        && align_of::<Scalar>() <= 8
        && align_of::<ArrayData>() <= 8
}
fn group() -> R<usize> {
    if cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) {
        Ok(8)
    } else {
        Err(NativeLayoutError::Platform)
    }
}
/// Exact hashbrown0.17.1 capacity/layout selected by Rust1.98.1 std and IndexMap2.14.
/// The native caller separately verifies the actual compiler commit/build.
pub fn hash_bytes(n: usize, item_size: usize, item_align: usize) -> R<usize> {
    let g = group()?;
    if n == 0 {
        return Ok(0);
    }
    let buckets = if n < 15 {
        let n = n.max(if g == 16 && item_size <= 1 {
            14
        } else if g == 16 && item_size <= 3 || g == 8 && item_size <= 1 {
            7
        } else {
            3
        });
        if n < 4 {
            4
        } else if n < 8 {
            8
        } else {
            16
        }
    } else {
        mul(n, 8)?
            .checked_div(7)
            .and_then(usize::checked_next_power_of_two)
            .ok_or(NativeLayoutError::Arithmetic)?
    };
    sum([up(mul(buckets, item_size)?, item_align.max(g))?, buckets, g])
}
fn h<T>(n: usize) -> R<usize> {
    hash_bytes(n, size_of::<T>(), align_of::<T>())
}
fn growing_hash<T>(n: usize) -> R<usize> {
    mul(2, h::<T>(n)?)
}
fn vec_peak<T>(initial: usize, final_count: usize) -> R<usize> {
    if size_of::<T>() == 0 {
        return Ok(0);
    }
    if final_count <= initial {
        return mul(initial, size_of::<T>());
    }
    let minimum = if size_of::<T>() == 1 {
        8
    } else if size_of::<T>() <= 1024 {
        4
    } else {
        1
    };
    mul(
        2,
        mul(
            initial.max(mul(2, final_count)?).max(minimum),
            size_of::<T>(),
        )?,
    )
}
fn bitmap(initial: usize, final_count: usize) -> R<usize> {
    let a = up(add(initial, 7)? / 8, 64)?;
    let b = up(add(final_count, 7)? / 8, 64)?;
    if b <= a {
        Ok(a)
    } else {
        mul(2, a.max(mul(2, b)?))
    }
}
fn string_builder(a: usize, n: usize, bytes: usize) -> R<usize> {
    sum([
        vec_peak::<u8>(1024, bytes)?,
        vec_peak::<i32>(add(a, 1)?, add(n, 1)?)?,
        bitmap(a, n)?,
    ])
}
fn primitive_builder<T>(a: usize) -> R<usize> {
    add(mul(a, size_of::<T>())?, bitmap(a, a)?)
}
fn index_map<K, V>(n: usize) -> R<usize> {
    // Bucket{hash:usize,key:K,value:V}; all selected fields align8, so no
    // private repr(Rust) field permutation changes their total padded size.
    if align_of::<K>() > 8 || align_of::<V>() > 8 {
        return Err(NativeLayoutError::Platform);
    }
    if n == 0 {
        return Ok(0);
    }
    let buckets = if n < 4 {
        4
    } else if n < 8 {
        8
    } else if n < 15 {
        16
    } else {
        mul(n, 8)?
            .checked_div(7)
            .and_then(usize::checked_next_power_of_two)
            .ok_or(NativeLayoutError::Arithmetic)?
    };
    let usable = if buckets < 8 {
        buckets - 1
    } else {
        buckets / 8 * 7
    };
    let stride = up(
        sum([size_of::<usize>(), size_of::<K>(), size_of::<V>()])?,
        8,
    )?;
    mul(2, add(h::<usize>(n)?, mul(n.max(usable), stride)?)?)
}
fn schema_unit(fields: usize, names: usize) -> R<usize> {
    sum([
        index_map::<String, StructField>(fields)?,
        vec_peak::<StructField>(0, fields)?,
        growing_hash::<String>(fields)?,
        mul(3, names)?,
        12,
        mul(14, fields)?,
    ])
}
fn field_clone(field: &StructField) -> R<usize> {
    add(field.name().len(), type_clone(field.data_type())?)
}
fn struct_clone(schema: &StructType) -> R<usize> {
    let fields = schema.fields().len();
    // IndexMap owns its key independently of StructField.name. Both
    // String payloads clone, while primitive types have no nested heap.
    let dynamic = schema
        .fields()
        .try_fold(0, |n, f| add(n, add(f.name().len(), field_clone(f)?)?))?;
    sum([index_map::<String, StructField>(fields)?, dynamic, 6])
}
fn type_clone(t: &DataType) -> R<usize> {
    match t {
        DataType::Primitive(_) => Ok(0),
        DataType::Struct(s) => add(size_of::<StructType>(), struct_clone(s)?),
        DataType::Map(m) => sum([
            size_of_val(m.as_ref()),
            m.type_name.len(),
            type_clone(m.key_type())?,
            type_clone(m.value_type())?,
        ]),
        DataType::Array(a) => sum([
            size_of_val(a.as_ref()),
            a.type_name.len(),
            type_clone(a.element_type())?,
        ]),
        _ => Err(NativeLayoutError::Profile),
    }
}
/// Borrowed extents; no allocation is needed to collect these counters.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReconciledInputLayout {
    /// Logical flat field count.
    pub fields: usize,
    /// Sum of original logical field-name byte lengths.
    pub field_name_bytes: usize,
    /// Complete active Add count at the fixed Version.
    pub active_adds: usize,
    /// Selected metadata member count, including retained sidecar evidence.
    pub recipe_members: usize,
    /// Original schemaString UTF-8 byte length.
    pub schema_json_bytes: usize,
    /// Sum of original source string byte lengths.
    pub source_string_bytes: usize,
    /// Configuration plus active partition/tag entry count.
    pub map_entries: usize,
    /// Active Add partition map entry count.
    pub partition_entries: usize,
    /// Active Add tag map entry count.
    pub tag_entries: usize,
    /// Sum of once-decoded active Add path byte lengths.
    pub path_bytes: usize,
    /// Sum of retained raw Add stats string byte lengths.
    pub stats_bytes: usize,
    /// Sum of partition key byte lengths across active Adds.
    pub partition_key_bytes: usize,
    /// Sum of present partition value byte lengths across active Adds.
    pub partition_value_bytes: usize,
    /// Sum of tag key byte lengths across active Adds.
    pub tag_key_bytes: usize,
    /// Sum of present tag value byte lengths across active Adds.
    pub tag_value_bytes: usize,
    /// Declared partition column count; native kernel profile admits at most one.
    pub partition_columns: usize,
    /// Upper byte length of the genuine encoded local root URL.
    pub root_url_bytes: usize,
    /// Sum of selected metadata relative path byte lengths.
    pub recipe_path_bytes: usize,
}
/// Explicit constructor components. This is not a total native planning bill:
/// actual scan/future/private controls and native wrappers must also be paid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReconciledConstructorLayout {
    /// Actual snapshot/cache/admission Arc controls and their one seed slice.
    pub controls: usize,
    /// Fresh fixed Metadata/Format IntoStructData schema/scalar controls.
    pub metadata_scalar: usize,
    /// Logical, physical and no-partition schema constructor storage.
    pub schema: usize,
    /// Genuine typed Protocol/Metadata/Add input copies and maps.
    pub typed_inputs: usize,
    /// Canonical scalar rows and nested owned type clones.
    pub canonical_scalars: usize,
    /// Canonical seed builder buffer requested extents.
    pub seed_payload: usize,
    /// Named seed builders, arrays, ArrayData and pointer vectors.
    pub seed_controls: usize,
    /// Genuine selected recipe URL and ParsedLogPath copies.
    pub recipe: usize,
}

impl ReconciledInputLayout {
    fn validate(&self) -> R<()> {
        group()?;
        if size_of::<String>() != 24
            || size_of::<usize>() != 8
            || self.fields == 0
            || self.fields > 16
            || self.active_adds > 16
            || self.recipe_members > 128
            || self.schema_json_bytes > 8192
            || self.source_string_bytes > 256 * 1024
            || self.map_entries > 1024
            || self.partition_columns > self.fields
        {
            return Err(NativeLayoutError::Profile);
        }
        Ok(())
    }
    /// Compute constructor components before constructing original typed inputs.
    /// This is not a complete native provider/scan or process-memory allowance.
    pub fn constructor_components(self) -> R<ReconciledConstructorLayout> {
        self.validate()?;
        let a = self.active_adds;
        let snapshots = crate::kernel::native_snapshot_control_layouts();
        let controls = sum([
            arc_layout(snapshots[0])?,
            arc_layout(snapshots[1])?,
            arc_layout(snapshots[2])?,
            arc_layout(snapshots[3])?,
            // MaterializedFiles::full converts Vec<RecordBatch> to Arc<[..]>.
            // Both the original one-element Vec and new slice can coexist.
            slice_arc_bytes::<RecordBatch>(usize::from(a != 0))?,
            mul(usize::from(a != 0), size_of::<RecordBatch>())?,
            // Exact v2 native protocol profile: one reader and <=five writer
            // feature enums, retained in original/configuration/cache copies.
            mul(
                3,
                vec_peak::<delta_kernel::table_features::TableFeature>(0, 6)?,
            )?,
            vec_peak::<String>(0, 6)?,
        ])?;
        let metadata_scalar = metadata_scalar_controls(self.partition_columns)?;
        // At most one configuration map plus partition/tag maps for each Add.
        // B(n)<=4n with selected48B pairs; old/new table growth overlaps.
        let maps = mul(
            2,
            add(
                mul(mul(4, self.map_entries)?, 49)?,
                mul(15, add(1, mul(2, a)?)?)?,
            )?,
        )?;
        let typed_inputs = sum([
            mul(3, maps)?,
            mul(4, self.source_string_bytes)?,
            mul(a, size_of::<crate::kernel::Add>())?,
            size_of::<delta_kernel::actions::Protocol>(),
            size_of::<delta_kernel::actions::Metadata>(),
        ])?;
        // Parsed logical, physical and both no-partition schemas. Each clone
        // fits the validating schema unit, which also covers its input Vec.
        let schema = sum([
            mul(
                4,
                add(
                    arc_bytes::<StructType>()?,
                    schema_unit(self.fields, self.field_name_bytes)?,
                )?,
            )?,
            // serde_json StrRead's escaped-string scratch grows no further
            // than the complete original input; old/new Vec overlap is prepaid.
            vec_peak::<u8>(0, self.schema_json_bytes)?,
        ])?;
        let canonical = delta_kernel::scan::scan_row_schema();
        let fixed_type = struct_clone(&canonical)?;
        let scalars = mul(
            a,
            sum([
                mul(2, struct_clone(&canonical)?)?,
                mul(canonical.fields().len(), size_of::<Scalar>())?,
                size_of::<StructData>(),
            ])?,
        )?;
        // Null-DV and nested constants validation create fresh canonical type
        // owners while original row fields and Scalars are still alive.
        let scalar_pairs = mul(
            2,
            mul(
                add(self.map_entries, mul(4, add(1, mul(2, a)?)?)?)?,
                size_of::<(Scalar, Scalar)>(),
            )?,
        )?;
        let canonical_scalars = sum([
            scalars,
            mul(mul(2, a)?, fixed_type)?,
            scalar_pairs,
            mul(3, self.source_string_bytes)?,
            mul(2, self.path_bytes)?,
        ])?;
        let seed_payload = if a == 0 {
            0
        } else {
            sum([
                string_builder(a, a, mul(3, self.path_bytes)?)?,
                string_builder(a, a, self.stats_bytes)?,
                mul(3, string_builder(a, a, 0)?)?,
                string_builder(a, self.partition_entries, self.partition_key_bytes)?,
                string_builder(a, self.partition_entries, self.partition_value_bytes)?,
                string_builder(a, self.tag_entries, self.tag_key_bytes)?,
                string_builder(a, self.tag_entries, self.tag_value_bytes)?,
                mul(5, primitive_builder::<i64>(a)?)?,
                mul(2, primitive_builder::<i32>(a)?)?,
                mul(2, add(mul(add(a, 1)?, 4)?, bitmap(a, a)?)?)?,
                mul(2, bitmap(a, a)?)?,
            ])?
        };
        let seed_controls = seed_control_bytes()?;
        // Native+core selected and revalidated recipe URL copies are distinct
        // from the fixed schema cache; every URL can contain root+encoded path.
        let urls = add(
            mul(add(self.recipe_members, 1)?, self.root_url_bytes)?,
            mul(3, self.recipe_path_bytes)?,
        )?;
        let recipe = add(
            mul(4, urls)?,
            mul(
                add(self.recipe_members, 1)?,
                size_of::<delta_kernel::path::ParsedLogPath>(),
            )?,
        )?;
        Ok(ReconciledConstructorLayout {
            controls,
            metadata_scalar,
            schema,
            typed_inputs,
            canonical_scalars,
            seed_payload,
            seed_controls,
            recipe,
        })
    }
}
impl ReconciledInputLayout {
    /// Selected zero-through-sixteen-Add direct constructor prefix. The older public
    /// seven-component calculator stays unchanged. With no Add, reconciled.rs
    /// skips every scan_value/StructData row and the entire create_many builder
    /// branch, including private ARROW_HANDLER access; those three seed terms
    /// are therefore zero rather than unused one-row funding headroom.
    pub fn direct_constructor_components(self) -> R<ReconciledConstructorLayout> {
        if self.active_adds > 16
            || !(1..=64).contains(&self.recipe_members)
            || self.partition_columns > 1
        {
            return Err(NativeLayoutError::Profile);
        }
        self.direct_components()
    }
    /// Source-reflected counterpart for an actual complete checkpoint recipe.
    /// Counters must come from the caller's original captured recipe; no caller
    /// dimensions alone grant source/row or original-payment authority.
    pub fn checkpoint_constructor_components(
        self,
        recipe: CheckpointRecipeLayout,
    ) -> R<ReconciledConstructorLayout> {
        recipe.validate(self)?;
        self.direct_components()
    }
    fn direct_components(self) -> R<ReconciledConstructorLayout> {
        let mut parts = self.constructor_components()?;
        if self.active_adds == 0 {
            parts.canonical_scalars = 0;
            parts.seed_payload = 0;
            parts.seed_controls = 0;
        }
        Ok(parts)
    }
}
fn slice_arc_bytes<T>(count: usize) -> R<usize> {
    let body = Layout::array::<T>(count).map_err(|_| NativeLayoutError::Arithmetic)?;
    arc_layout(body)
}
fn metadata_scalar_controls(partitions: usize) -> R<usize> {
    // buoyant_kernel_derive1.2.0 IntoStructData expands to to_schema() then
    // from_values_unchecked. Metadata's eight fields include a nested Format
    // schema; converting the actual Format value builds its own two fields.
    // This fresh work is not a fixed LazyLock/bootstrap schema.
    let names = [
        "id",
        "name",
        "description",
        "format",
        "schemaString",
        "partitionColumns",
        "createdTime",
        "configuration",
    ]
    .into_iter()
    .map(str::len)
    .sum();
    let format_names = "provider".len() + "options".len();
    sum([
        schema_unit(8, names)?,
        mul(2, schema_unit(2, format_names)?)?,
        vec_peak::<Scalar>(0, 8)?,
        vec_peak::<Scalar>(0, 2)?,
        vec_peak::<Scalar>(0, partitions)?,
        // Three schema MapType Boxes, one schema ArrayType Box, and their
        // owned fixed type_name Strings; the scalar types own names inline.
        mul(3, size_of::<delta_kernel::schema::MapType>())?,
        size_of::<delta_kernel::schema::ArrayType>(),
        size_of::<StructType>(),
        5 * "map".len() + 2 * "array".len(),
        4 * "parquet".len(),
    ])
}

fn seed_control_bytes() -> R<usize> {
    // Exactly20 builder Boxes:9string,5long,2int,2struct,2map. There is no
    // top-level StructBuilder: create_many owns a Vec of6 fat pointers.
    let builders = sum([
        mul(9, size_of::<StringBuilder>())?,
        mul(5, size_of::<Int64Builder>())?,
        mul(2, size_of::<Int32Builder>())?,
        mul(2, size_of::<StructBuilder>())?,
        mul(
            2,
            size_of::<MapBuilder<Box<dyn ArrayBuilder>, Box<dyn ArrayBuilder>>>(),
        )?,
        mul(16, size_of::<Box<dyn ArrayBuilder>>())?,
    ])?;
    let arrays = sum([
        mul(9, arc_bytes::<StringArray>()?)?,
        mul(5, arc_bytes::<Int64Array>()?)?,
        mul(2, arc_bytes::<Int32Array>()?)?,
        mul(4, arc_bytes::<StructArray>()?)?,
        mul(2, arc_bytes::<MapArray>()?)?,
    ])?;
    // Initial builder finish and map entries into_data/from_data are two
    // distinct reconstruction phases. The complete22-node envelope bounds
    // each; shared payload is counted once in seed_payload.
    let array_data = mul(
        22,
        sum([vec_peak::<Buffer>(0, 4)?, vec_peak::<ArrayData>(0, 5)?])?,
    )?;
    let record = sum([
        mul(6, size_of::<ArrayRef>())?,
        size_of::<delta_kernel::engine::arrow_data::ArrowEngineData>(),
    ])?;
    let shape = ArrowShape::schema(&delta_kernel::scan::scan_row_schema())?;
    sum([
        builders,
        mul(2, arrays)?,
        mul(2, array_data)?,
        record,
        mul(11, 16)?,
        shape.schema_storage()?,
        mul(3 * 22, arrow_buffer_control()?)?,
    ])
}

/// Format-owned requests in one actual Delta stream-construction prefix.
/// This excludes the child DataFusion executor and every decoded row buffer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeExecutionParts {
    /// Actual DeltaScanStream Box payload.
    pub stream_box: usize,
    /// Clone of this plan's actual synthetic file-ID String.
    pub file_id_string: usize,
    /// Six Metric Arcs, four Count/Time Arcs and two Timestamp Arcs.
    pub metric_records: usize,
    /// Source-derived shared metric Vec request-history upper.
    pub metric_slots: usize,
    /// Default then Delta-specific schema-adapter factory Arc requests.
    pub schema_factories: usize,
    /// Checked sum of the independent requests above.
    pub total: usize,
}

/// Initial pointer backing requested by the fresh format metric registry.
/// Its Metric/Gauge controls are separately included in metadata components.
pub fn native_metadata_metric_slots_bytes() -> R<usize> {
    datafusion_layout::initial_metric_slots()
}

pub(crate) fn native_execution_metric_parts(ordinal: usize) -> R<[usize; 2]> {
    datafusion_layout::execution_metrics(ordinal)
}

/// Actual core-owned control Layouts. Dynamic Vec/Map/string storage remains
/// separately dimensioned; fields embedded in these objects are not heap
/// allocations of their own. Foreign kernel erasure uses a separate upper.
#[derive(Clone, Copy, Debug)]
pub struct CoreControls {
    /// Official provider ArcInner requested extent.
    pub provider_arc: usize,
    /// Exact monomorphized official scan future Box payload.
    pub scan_future_box: usize,
    /// Official KernelScanPlan ArcInner requested extent.
    pub plan_arc: usize,
    /// Official DeltaScanExec ArcInner requested extent.
    pub exec_arc: usize,
    /// Official DeltaScanStream Box payload.
    pub exec_stream_box: usize,
    /// One public replay file-context Vec element stride.
    pub file_context_stride: usize,
    /// One private visiting file-context Vec element stride.
    pub file_context_inner_stride: usize,
    /// Actual checked ScopedEngine ArcInner requested extent.
    pub scoped_engine_arc: usize,
    /// Actual merged metadata receiver stream Box payload.
    pub metadata_stream_box: usize,
    /// Actual merged empty-NoDV receiver stream Box payload.
    pub dv_stream_box: usize,
    /// Actual metadata producer dispatcher closure payload, excluding scheduler header.
    pub metadata_blocking_payload: usize,
    /// Actual private SharedRecordBatchIter Box payload.
    pub seed_iterator_box: usize,
    /// Actual official raw-seed evaluation adapter Box payload.
    pub seed_adapter_box: usize,
    /// Actual existing consumer error Box with its static diagnostic callsite.
    pub metadata_error_box: usize,
    /// Actual extra map adapter Box around the metadata receiver stream.
    pub metadata_map_box: usize,
    /// Actual Once<Ready<Result<ScanMetadata>>> refusal Box payload.
    pub metadata_refusal_box: usize,
    /// Actual producer GenericError Box<DataFusionError> payload.
    pub metadata_producer_error_box: usize,
    /// Selected std RcInner around the replay RefCell<Option<DeltaTableError>>.
    pub metadata_error_slot_rc: usize,
    /// Source-field upper for the sealed zero/one-seed NoDV route only.
    pub metadata_transport: ClosedNoDvMetadataTransport,
}
fn arc_layout(layout: Layout) -> R<usize> {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(layout)
        .map(|(l, _)| l.pad_to_align().size())
        .map_err(|_| NativeLayoutError::Arithmetic)
}
/// Reflect actual core-owned heap controls without constructing work.
pub fn core_controls() -> R<CoreControls> {
    let next = crate::delta_datafusion::table_provider::next::native_control_layouts();
    let seeded = crate::kernel::native_seeded_error_layouts();
    // std RcInner is repr(C): two Cell<usize> counters then its data.
    // The caller's exact compiler/cohort gate and allocator witness still apply.
    let error_slot = Layout::new::<[std::cell::Cell<usize>; 2]>()
        .extend(seeded[2])
        .map_err(|_| NativeLayoutError::Arithmetic)?
        .0
        .pad_to_align();
    Ok(
        CoreControls {
            provider_arc: arc_layout(next[0])?,
            scan_future_box: next[1].size(),
            plan_arc: arc_layout(next[2])?,
            exec_arc: arc_layout(next[3])?,
            exec_stream_box: next[4].size(),
            file_context_stride: next[5].size(),
            file_context_inner_stride: next[6].size(),
            scoped_engine_arc: arc_layout(
                crate::delta_datafusion::read_context::native_scoped_engine_layout(),
            )?,
            metadata_stream_box: crate::kernel::ReceiverStreamBuilder::<
                delta_kernel::scan::ScanMetadata,
            >::merged_stream_layout()
            .size(),
            dv_stream_box: crate::kernel::ReceiverStreamBuilder::<(
                url::Url,
                Option<Vec<bool>>,
                Option<u64>,
                i64,
            )>::merged_stream_layout()
            .size(),
            metadata_blocking_payload: crate::kernel::native_seeded_work_layouts()[3].size(),
            seed_iterator_box: crate::kernel::native_seeded_work_layouts()[1].size(),
            seed_adapter_box: crate::kernel::native_seeded_work_layouts()[4].size(),
            metadata_error_box:
                crate::delta_datafusion::read_context::native_metadata_error_layout().size(),
            metadata_map_box:
                crate::delta_datafusion::table_provider::next::DeltaScan::native_metadata_map_layout().size(),
            metadata_refusal_box: seeded[0].size(),
            metadata_producer_error_box: seeded[1].size(),
            metadata_error_slot_rc: error_slot.size(),
            metadata_transport: closed_nodv_metadata_transport_upper()?,
        },
    )
}

impl ReconciledInputLayout {
    /// Source-derived foreign controls in this order: KernelScan Arc, erased
    /// iterator Box, StateInfo Arc, transform Vec/Arc, evaluators, metrics,
    /// schema clones, expressions, maps, strings, per-row metadata, dedup.
    /// This does not include Arrow evaluation, core/native or channel costs.
    /// Legacy alignment<=8 kernel request families; this is not a total caller bill.
    pub fn kernel_components(self) -> R<[usize; 12]> {
        self.validate()?;
        let c = foreign::components(&self)?;
        Ok([
            c.kernel_scan_arc,
            c.opaque_iterator_box,
            c.state_info_arc,
            c.transform_spec_arc_and_vec,
            c.evaluator_arcs,
            c.metrics_arc,
            c.schema_payload,
            c.expression_payload,
            c.map_payload,
            c.string_payload,
            c.row_metadata_payload,
            c.dedup_table,
        ])
    }
}

/// Sealed NoDV/NoStats metadata source parts on the actual native align16
/// cohort. These parts still exclude native context/engine, physical planning,
/// source/producer controls, first errors and the caller's full P/W bill.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeMetadataKernelParts {
    /// The twelve source-owned kernel families, in the legacy documented order.
    pub kernel: [usize; 12],
    /// StateInfo independently calls StructField::make_physical for each
    /// ordinary flat field. Each fresh MakePhysical pushes one &str path into
    /// its own cap4 Vec. It does not enter a root Struct, so sibling stack stays
    /// empty. Existing schema/string envelopes do not pay this request family.
    pub physical_field_paths: usize,
    /// The later ScanFile visitor's independent raw partition map and its
    /// original UTF-8 key/value copies; not borrowed from DF stats or C.
    pub scan_file_partition_map: usize,
}
impl ReconciledInputLayout {
    /// Sealed native Expr/Scalar-align16 metadata families and independent
    /// StateInfo paths; grants no complete planning/execution or row authority.
    pub fn native_metadata_kernel_components(self) -> R<NativeMetadataKernelParts> {
        self.metadata_kernel_parts(foreign::native_components(&self)?)
    }
    /// Same selected native families for an explicitly validated original
    /// checkpoint/base-plus-tail recipe; JSON-only entry keeps its own domain.
    pub fn checkpoint_metadata_kernel_components(
        self,
        recipe: CheckpointRecipeLayout,
    ) -> R<NativeMetadataKernelParts> {
        self.metadata_kernel_parts(foreign::checkpoint_components(&self, recipe)?)
    }
    fn metadata_kernel_parts(self, c: foreign::ForeignComponents) -> R<NativeMetadataKernelParts> {
        Ok(NativeMetadataKernelParts {
            kernel: [
                c.kernel_scan_arc,
                c.opaque_iterator_box,
                c.state_info_arc,
                c.transform_spec_arc_and_vec,
                c.evaluator_arcs,
                c.metrics_arc,
                c.schema_payload,
                c.expression_payload,
                c.map_payload,
                c.string_payload,
                c.row_metadata_payload,
                c.dedup_table,
            ],
            physical_field_paths: mul(self.fields, array::<&str>(4)?)?,
            scan_file_partition_map: foreign::scan_file_partition_map(&self)?,
        })
    }
}

impl ReconciledInputLayout {
    /// Concrete DF55.1 components in this order: per-scan control/dynamic,
    /// per-execution control/dynamic, one metrics set, one metric record/value.
    /// Native limits, source controls, Arrow evaluation, and engine ownership
    /// boundaries must be applied separately; this is not a total admission.
    pub fn datafusion_components(self) -> R<[usize; 6]> {
        self.validate()?;
        let c = datafusion_layout::components(&self, &core_controls()?)?;
        Ok([
            c.scan_controls,
            c.scan_dynamic,
            c.execution_controls,
            c.execution_dynamic,
            c.metric_set,
            c.metric_record,
        ])
    }
    /// Native DF ScalarValue/EquivalenceClass-align16 projection components.
    /// This narrow 0..16-Add recipe grants no complete caller or row authority.
    pub fn native_metadata_datafusion_components(self) -> R<[usize; 6]> {
        self.validate()?;
        self.metadata_datafusion_parts(datafusion_layout::native_components(
            &self,
            &core_controls()?,
        )?)
    }
    /// Native checkpoint metadata uses the same actual DF types and source
    /// families, with separate checked recipe geometry; no global gate changes.
    pub fn checkpoint_metadata_datafusion_components(
        self,
        recipe: CheckpointRecipeLayout,
    ) -> R<[usize; 6]> {
        self.validate()?;
        self.metadata_datafusion_parts(datafusion_layout::checkpoint_components(
            &self,
            &core_controls()?,
            recipe,
        )?)
    }
    fn metadata_datafusion_parts(self, c: datafusion_layout::Components) -> R<[usize; 6]> {
        Ok([
            c.scan_controls,
            c.scan_dynamic,
            c.execution_controls,
            c.execution_dynamic,
            c.metric_set,
            c.metric_record,
        ])
    }
}
impl ReconciledInputLayout {
    /// Prior source-derived storage for one native format plan rebuild attempt,
    /// including the actual generated DF child FileGroup/path/scalar clone.
    /// Call before child.with_fetch/repartitioned, even if it later returns None.
    /// Generic user optimizer/executor nodes are outside this selected profile.
    pub fn file_plan_rebuild_bytes(self) -> R<usize> {
        datafusion_layout::file_plan_rebuild(&self)
    }
}

#[derive(Clone, Copy, Default)]
struct ArrowShape {
    fields: usize,
    names: usize,
    structs: usize,
    maps: usize,
    max_children: usize,
}
impl ArrowShape {
    fn schema(schema: &StructType) -> R<Self> {
        let mut facts = Self {
            fields: schema.fields().len(),
            structs: 1,
            max_children: schema.fields().len(),
            ..Self::default()
        };
        for field in schema.fields() {
            facts.names = add(facts.names, field.name().len())?;
            facts.merge_type(field.data_type())?;
        }
        Ok(facts)
    }
    fn merge(&mut self, new: Self) -> R<()> {
        self.fields = add(self.fields, new.fields)?;
        self.names = add(self.names, new.names)?;
        self.structs = add(self.structs, new.structs)?;
        self.maps = add(self.maps, new.maps)?;
        self.max_children = self.max_children.max(new.max_children);
        Ok(())
    }
    fn merge_type(&mut self, t: &DataType) -> R<()> {
        match t {
            DataType::Primitive(_) => Ok(()),
            DataType::Struct(schema) => self.merge(Self::schema(schema)?),
            DataType::Map(map) => {
                // Arrow's map adds an entries Field and its key/value Fields, plus
                // an entries Struct Fields slice. Canonical maps have scalar leaves.
                self.fields = add(self.fields, 3)?;
                self.maps = add(self.maps, 1)?;
                self.structs = add(self.structs, 1)?;
                self.names = add(self.names, "key_value".len() + "key".len() + "value".len())?;
                self.max_children = self.max_children.max(2);
                self.merge_type(map.key_type())?;
                self.merge_type(map.value_type())
            }
            _ => Err(NativeLayoutError::Profile),
        }
    }
    fn schema_storage(self) -> R<usize> {
        sum([
            // try_kernel_struct_to_arrow_fields first collects Field values, then
            // Fields converts them into Field Arcs and an Arc<[FieldRef]>.
            mul(self.fields, arc_bytes::<arrow::datatypes::Field>()?)?,
            vec_peak::<arrow::datatypes::Field>(0, self.fields)?,
            vec_peak::<arrow::datatypes::FieldRef>(0, self.fields)?,
            mul(
                self.structs,
                slice_arc_bytes::<arrow::datatypes::FieldRef>(self.max_children)?,
            )?,
            self.names,
            arc_bytes::<arrow::datatypes::Schema>()?,
            // kernel_field_into_arrow creates key_path/value_path for each map.
            mul(self.maps, mul(2, vec_peak::<u8>(0, add(self.names, 6)?)?)?)?,
        ])
    }
    fn array_controls(self) -> R<usize> {
        let nodes = add(self.fields, 1)?; // include the evaluated root StructArray.
        let max_array = [
            arc_bytes::<StringArray>()?,
            arc_bytes::<Int32Array>()?,
            arc_bytes::<Int64Array>()?,
            arc_bytes::<StructArray>()?,
            arc_bytes::<MapArray>()?,
        ]
        .into_iter()
        .max()
        .ok_or(NativeLayoutError::Profile)?;
        sum([
            mul(nodes, max_array)?,
            vec_peak::<ArrayRef>(0, nodes)?,
            // Every actual ArrayData node has <=two buffers and at most the
            // observed fixed schema fanout. Leaves use fewer/zero child slots.
            mul(
                nodes,
                add(
                    vec_peak::<Buffer>(0, 2)?,
                    vec_peak::<ArrayData>(0, self.max_children)?,
                )?,
            )?,
        ])
    }
}
fn arrow_buffer_control() -> R<usize> {
    // arrow-buffer59.3 bytes.rs:48--60: ptr, len, Deallocation(three words),
    // and optional pool Mutex<Option<Box<dyn MemoryReservation>>>. Pay the
    // complete union of feature shapes, using a real fat-pointer Mutex Layout;
    // no native constructor here invokes a user pool claim. Its potential std
    // native lock is covered too, not hidden inside size_of<Buffer>.
    let payload = foreign::foreign_fields([
        Layout::new::<[usize; 5]>(),
        Layout::new::<std::sync::Mutex<Option<Box<dyn std::any::Any + Send + Sync>>>>(),
    ])?;
    add(arc_layout(payload)?, 64)
}
fn metadata_arrow_evaluation(input: &ReconciledInputLayout) -> R<usize> {
    let canonical = delta_kernel::scan::scan_row_schema();
    let shape = ArrowShape::schema(&canonical)?;
    // Raw-seed selector, official same-Version restoration, and checkpoint-like
    // NoStats transformation each call evaluate_expression then apply_schema.
    // Each call has those TWO concrete field/array reconstruction phases. The
    // unused log transformation evaluator is constructed but never evaluated.
    let one = sum([
        mul(2, shape.schema_storage()?)?,
        mul(2, shape.array_controls()?)?,
        mul(
            2,
            size_of::<delta_kernel::engine::arrow_data::ArrowEngineData>(),
        )?,
        // DefaultExpressionEvaluator/Arrow wrappers have at most three fresh
        // buffer owners per String/nullable primitive in this finite schema.
        mul(mul(3, shape.fields)?, arrow_buffer_control()?)?,
    ])?;
    let null_stats = if input.active_adds == 0 {
        0
    } else {
        string_builder(input.active_adds, input.active_adds, 0)?
    };
    // Core's all-true selection still constructs its BooleanArray bitmap and
    // output column Vec; it never relies on Add.numRecords or reads stats JSON.
    sum([
        mul(3, one)?,
        null_stats,
        up(input.active_adds.div_ceil(8), 64)?,
        vec_peak::<ArrayRef>(0, 6)?,
    ])
}
fn parsed_input_schema(input: &ReconciledInputLayout) -> R<usize> {
    let f = input.fields;
    let names = input.field_name_bytes;
    // scan_row_in_eval intentionally retains the official Full input schema,
    // even though NoStats reads no stats datum. Stats construction creates a
    // source subset, nullable base, nullCount, min, max, and the four-field root.
    // Arrow conversion and back-to-kernel each own their corresponding fields.
    let fixed_stats_names =
        "numRecords".len() + "nullCount".len() + "minValues".len() + "maxValues".len();
    let stats_family = sum([
        mul(5, schema_unit(f, names)?)?,
        schema_unit(4, fixed_stats_names)?,
        mul(4, arc_bytes::<StructType>()?)?,
        mul(3, size_of::<StructType>())?,
        vec_peak::<String>(0, 1)?,
        names,
    ])?;
    let canonical = delta_kernel::scan::scan_row_schema();
    let canonical_shape = ArrowShape::schema(&canonical)?;
    let stats_fields = add(4, mul(3, f)?)?;
    let stats_names = add(fixed_stats_names, mul(3, names)?)?;
    let stats_arrow = ArrowShape {
        fields: stats_fields,
        names: stats_names,
        structs: 4,
        maps: 0,
        max_children: f.max(4),
    };
    // Kernel input root has raw six columns plus stats_parsed and optional
    // partitionValues_parsed. Root fanout is eight; nested canonical schemas
    // and both map types remain genuine official types.
    let raw_root_names = canonical
        .fields()
        .try_fold(0, |n, field| add(n, field.name().len()))?;
    sum([
        stats_family,
        mul(2, stats_arrow.schema_storage()?)?,
        canonical_shape.schema_storage()?,
        schema_unit(
            8,
            add(
                raw_root_names,
                "stats_parsed".len() + "partitionValues_parsed".len(),
            )?,
        )?,
        // These are the official conversion's fixed nested canonical clones;
        // include their root too as an upper, without constructing a new type.
        struct_clone(&canonical)?,
        mul(3, schema_unit(f, names)?)?,
        schema_unit(4, fixed_stats_names)?,
        mul(5, size_of::<StructType>())?,
        arc_bytes::<StructType>()?,
        // Initial parsed-input partition schema and later NoStats partition
        // parsing each construct one single-column schema; P=0 uses less.
        mul(
            2,
            schema_unit(input.partition_columns, mul(input.partition_columns, 64)?)?,
        )?,
        mul(2, arc_bytes::<StructType>()?)?,
        // Core's raw evaluator retains its own output_type deep clone and Arc.
        add(size_of::<StructType>(), struct_clone(&canonical)?)?,
        arc_bytes::<delta_kernel::engine::arrow_expression::DefaultExpressionEvaluator>()?,
    ])
}
impl ReconciledInputLayout {
    /// Official Arrow input-schema/evaluation components, ordered as parsed
    /// schema/evaluator storage then metadata Arrow work. Physical data and
    /// native per-batch adaptation are separate original-W components.
    pub fn arrow_components(self) -> R<[usize; 2]> {
        self.validate()?;
        Ok([
            parsed_input_schema(&self)?,
            metadata_arrow_evaluation(&self)?,
        ])
    }
}

impl ReconciledInputLayout {
    /// Future official flat NoDV row-transform storage: fixed controls for one
    /// nonempty file-ID run, then variable bytes per output row. A conforming
    /// native caller prepays up to one run per physical row, covering real
    /// generic coalescing/repartitioning without assuming one callback batch
    /// remains one Delta run. This never pays already decoded input buffers.
    pub fn flat_row_transform_components(self) -> R<[usize; 2]> {
        self.validate()?;
        if self.partition_columns > 1 || self.field_name_bytes > mul(self.fields, 64)? {
            return Err(NativeLayoutError::Profile);
        }
        let f = self.fields;
        let width = add(f, 1)?;
        let max_array = [
            arc_bytes::<arrow::array::BooleanArray>()?,
            arc_bytes::<Int32Array>()?,
            arc_bytes::<Int64Array>()?,
            arc_bytes::<StringArray>()?,
            arc_bytes::<arrow::array::BinaryArray>()?,
            arc_bytes::<arrow::array::DictionaryArray<arrow::datatypes::UInt16Type>>()?,
        ]
        .into_iter()
        .max()
        .ok_or(NativeLayoutError::Profile)?;
        let mut fixed = sum([
            // split_by_file_id_runs slices flat arrays without copying their
            // payload, owns one <=2-byte compact ID, run Vec and result Vec.
            mul(width, max_array)?,
            vec_peak::<ArrayRef>(0, width)?,
            2,
            vec_peak::<(String, RecordBatch)>(0, 1)?,
            // batch_project results Vec plus pending VecDeque own their actual
            // RecordBatch slots. Worst nonempty fanout has at most one run/row.
            vec_peak::<RecordBatch>(0, 1)?,
            size_of::<RecordBatch>(),
            // Dictionary ArrayData type cloning owns its two boxed types.
            mul(2, size_of::<arrow::datatypes::DataType>())?,
            // Removing synthetic file ID clones only the field-reference Vec
            // and its slice, then creates one Schema Arc.
            vec_peak::<arrow::datatypes::FieldRef>(0, width)?,
            slice_arc_bytes::<arrow::datatypes::FieldRef>(f)?,
            arc_bytes::<arrow::datatypes::Schema>()?,
        ])?;
        let mut variable = 0;
        if self.partition_columns != 0 {
            fixed = add(
                fixed,
                sum([
                    // batch_project_single_file constructs the real evaluator and
                    // one owned logical output_type clone. Its flat primitive
                    // schema has independent IndexMap keys and field names.
                    arc_bytes::<delta_kernel::engine::arrow_expression::DefaultExpressionEvaluator>(
                    )?,
                    size_of::<StructType>(),
                    index_map::<String, StructField>(f)?,
                    mul(2, self.field_name_bytes)?,
                    6,
                    // evaluate_struct_patch_expression then apply_schema rebuild
                    // two sets of Field controls/names and field-reference slices.
                    mul(2, mul(f, arc_bytes::<arrow::datatypes::Field>()?)?)?,
                    mul(2, vec_peak::<arrow::datatypes::Field>(0, f)?)?,
                    mul(2, slice_arc_bytes::<arrow::datatypes::FieldRef>(f)?)?,
                    mul(2, self.field_name_bytes)?,
                    mul(4, vec_peak::<ArrayRef>(0, f)?)?,
                    arc_bytes::<StructArray>()?,
                    arc_bytes::<arrow::datatypes::Schema>()?,
                    size_of::<delta_kernel::engine::arrow_data::ArrowEngineData>(),
                    // Scalar.to_array uses make_builder(String, run_rows). Initial
                    // byte Vec capacity starts1024. RawVec amortized growth
                    // takes max(old*2, required); its request history sums to
                    // <=2048+4*value_bytes*run_rows (no per-value64B rounding).
                    // The one nullable partition's actual UTF-8 bytes come from
                    // this original input; no fixed per-row string bound exists.
                    // Offset capacity rows+1, bitmap <=64+rows. Each finished
                    // buffer owns its actual Arrow control; reset offsets use4i32.
                    size_of::<StringBuilder>(),
                    arc_bytes::<StringArray>()?,
                    vec_peak::<Buffer>(0, 2)?,
                    mul(3, arrow_buffer_control()?)?,
                    2048,
                    4,
                    64,
                    16,
                ])?,
            )?;
            variable = add(mul(4, self.partition_value_bytes)?, 4 + 1)?;
        }
        Ok([fixed, variable])
    }
}

/// Foreign Arrow Buffer owner-header upper from the complete selected source
/// fields, including the optional pool-lock shape. This is not payload storage
/// or a permission to invoke unknown pool/reservation implementations.
pub fn arrow_buffer_owner_bytes() -> R<usize> {
    arrow_buffer_control()
}

/// Pure selected pointer/String witness; this is not source/row admission.
/// Actual getters feed their own public Layouts, not caller-chosen values.
pub fn preview_source_control_layout_supported(
    word: usize,
    thin_arc: usize,
    string: usize,
) -> bool {
    (word, thin_arc, string) == (8, 8, 24)
}
/// One FULL derived FileScanConfig clone of the selected generated NoStats
/// source. Numeric source upper only: not a quote for arbitrary public configs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreviewFscCloneParts {
    /// Complete cloned FileScanConfig Arc request.
    pub config_arc: usize,
    /// Owned local ObjectStoreUrl serialization clone.
    pub object_store_url: usize,
    /// One cloned FileGroup backing slot.
    pub file_group_vector: usize,
    /// Cloned complete PartitionedFile vector backing.
    pub partitioned_file_vector: usize,
    /// Complete owned Path serialization byte upper.
    pub owned_paths_upper: usize,
    /// One owned ScalarValue vector per file.
    pub partition_values_vectors: usize,
    /// One full UInt16 DataType Box per dictionary scalar.
    pub dictionary_key_boxes: usize,
    /// One full nested ScalarValue Box per dictionary scalar.
    pub dictionary_value_boxes: usize,
    /// Canonical decimal file-id String clone bytes.
    pub compact_id_strings: usize,
    /// Owned full-width aggregate ColumnStatistics backing.
    pub aggregate_statistics_vector: usize,
}
impl PreviewFscCloneParts {
    /// Sum these requested-byte components with checked arithmetic.
    pub fn total(self) -> R<usize> {
        sum([
            self.config_arc,
            self.object_store_url,
            self.file_group_vector,
            self.partitioned_file_vector,
            self.owned_paths_upper,
            self.partition_values_vectors,
            self.dictionary_key_boxes,
            self.dictionary_value_boxes,
            self.compact_id_strings,
            self.aggregate_statistics_vector,
        ])
    }
}
/// Partial successful source family for ONE official inner scan under the
/// pinned default LimitPushdown rule and a positive fetch. Offset zero visits
/// the source once (2 clones); positive offset rewraps GlobalLimit and visits
/// its rewritten child again (4 clones). This is not a whole planner budget.
/// Original constructors, ancestors/traversal/stats/errors/metrics and all
/// execution buffers remain separate. Each fetch shares its old properties.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreviewLimitSourceParts {
    /// Named parts for ONE complete source clone.
    pub one_fsc: PreviewFscCloneParts,
    /// Complete FSC clones: 2 at offset zero, 4 at positive offset.
    pub fsc_clone_count: usize,
    /// Fresh DataSourceExec instances: one per complete FSC clone.
    pub data_source_exec_count: usize,
    /// Fresh uninitialized execution OnceLocks: one per cloned Exec.
    pub execution_once_lock_count: usize,
    /// Recomputed properties: 1 at offset zero, 2 at positive offset.
    pub recomputed_properties_count: usize,
    /// Accumulated complete DataSourceExec Arc requests.
    pub data_source_exec_arcs: usize,
    /// Accumulated fresh uninitialized execution OnceLock Arc requests.
    pub execution_once_lock_arcs: usize,
    /// Accumulated fresh properties Arcs; each fetch shares the old cache.
    pub recomputed_properties_arcs: usize,
    /// Zero for the admitted empty equivalence/order/constraint source branch.
    pub empty_properties_dynamic: usize,
    /// Logical field count plus internal ID; an upper for partitioned schemas.
    pub statistics_width_upper: usize,
}
impl PreviewLimitSourceParts {
    /// Requested bytes to prepay before the ordinary rule call.
    pub fn fsc_clone_bytes(self) -> R<usize> {
        mul(self.fsc_clone_count, self.one_fsc.total()?)
    }
    /// Sum these requested-byte components with checked arithmetic.
    pub fn total(self) -> R<usize> {
        sum([
            self.fsc_clone_bytes()?,
            self.data_source_exec_arcs,
            self.execution_once_lock_arcs,
            self.recomputed_properties_arcs,
            self.empty_properties_dynamic,
        ])
    }
}
impl ReconciledInputLayout {
    /// Partial source component BEFORE the real default physical planner runs.
    /// A future selected Preview profile (and the finite trusted fixture) must
    /// establish one genuine official inner NoDV/NoStats/flat source, one local
    /// store/group, the checked FileSource, positive fetch and the pinned default
    /// rule. Its inner scan is unprojected; an outer all-column ProjectionExec
    /// does not become a FileSource projection. Current production stays None.
    /// Offset chooses the source family only: complete window/fetch arithmetic
    /// and source provenance must be admitted by the caller before this quote.
    ///
    /// Genuine source-owned origin is still a caller obligation. Fresh-empty
    /// PF extensions, absent optional fields and owned unknown aggregate stats
    /// follow from the exact selected constructor induction. If runtime stats
    /// inspection is used instead, public FSC::statistics() allocates a clone
    /// and cannot be used as an unpaid prior getter. This
    /// getter neither inspects nor accepts an arbitrary public FileScanConfig.
    /// It does not complete NativeBudget or grant provider/row authority.
    pub fn preview_limit_source_components(self, offset: usize) -> R<PreviewLimitSourceParts> {
        datafusion_layout::preview_limit_source_parts(&self, offset)
    }
}
/// Per executed DataSource sibling-state controls ONLY. Outer SharedWorkSource
/// and inner Arc<parking_lot::Mutex<VecDeque<PartitionedFile>>> are DISTINCT.
/// The first is not the smaller Arc<()> allocation. Queue/source/file payloads,
/// its collection capacities and same actual-task execution remain separate.
pub fn preview_sibling_control_components() -> R<[usize; 2]> {
    datafusion_layout::preview_sibling_controls()
}

/// Logical Scalar payload extents and the selected constants-Vec allocation
/// capacities. Pure type reflection does not qualify allocator/backend behavior
/// or relax the older global <=8 profile.
#[derive(Clone, Copy, Debug)]
pub struct DirectConstructorScalarLayouts {
    /// Logical Metadata/Format/row/constants/partition element extents. In
    /// particular logical constants=5 is NOT an allocation-capacity witness.
    pub vectors: [Layout; 5],
    /// Result/GenericShunt collect has lower hint0: constants grow cap4->cap8.
    /// Both requested bodies can coexist during reallocation.
    pub constants_vec_requests: [Layout; 2],
    /// Canonical map entries, which also contain alignment16 Scalars.
    pub pairs: Layout,
}
/// Pure type reflection, not allocator/backend/source admission.
pub fn direct_constructor_scalar_layouts(map_entries: usize) -> R<DirectConstructorScalarLayouts> {
    if map_entries > 1024 {
        return Err(NativeLayoutError::Profile);
    }
    // Selected RawVec MIN_NON_ZERO_CAP is4 for these nonzero <=1024B elements.
    if size_of::<Scalar>() == 0 || size_of::<Scalar>() > 1024 {
        return Err(NativeLayoutError::Platform);
    }
    let array = |n| Layout::array::<Scalar>(n).map_err(|_| NativeLayoutError::Arithmetic);
    Ok(DirectConstructorScalarLayouts {
        vectors: [array(8)?, array(2)?, array(6)?, array(5)?, array(1)?],
        constants_vec_requests: [array(4)?, array(8)?],
        pairs: Layout::array::<(Scalar, Scalar)>(map_entries)
            .map_err(|_| NativeLayoutError::Arithmetic)?,
    })
}
/// Exact selected Worker diagnostics precondition. No dispatcher is installed,
/// no logger/filter is changed and no current-dispatcher TLS cache is created.
/// The source-bound Worker call graph separately excludes setters during C.
pub fn direct_constructor_diagnostics_off() -> bool {
    !tracing::dispatcher::has_been_set()
        && tracing::level_filters::LevelFilter::current()
            == tracing::level_filters::LevelFilter::OFF
        && tracing::log::max_level() == tracing::log::LevelFilter::Off
}
/// Current selected tracing/log filters only. This does not inspect a dispatcher
/// or certify a constructor caller; native code must separately prove its actual
/// NoSubscriber and stable no-setter call tree. The legacy ever-flag gate above
/// intentionally retains its stronger historical refusal.
pub fn direct_constructor_trace_filters_off() -> bool {
    tracing::level_filters::LevelFilter::current() == tracing::level_filters::LevelFilter::OFF
        && tracing::log::max_level() == tracing::log::LevelFilter::Off
}
fn array<T>(n: usize) -> R<usize> {
    Layout::array::<T>(n)
        .map(|layout| layout.size())
        .map_err(|_| NativeLayoutError::Arithmetic)
}

/// Named requests in the original finite flat-schema constructor call tree.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DirectConstructorScratch {
    /// TC::try_new_inner HashSet<&str> plus validate_partition_columns HashSet<&String>.
    pub partition_sets: usize,
    /// MakePhysical's borrowed path/root sibling stack and transformed field carriers.
    pub physical_rewrite: usize,
    /// ColumnDefaultCollector path Vec plus every flat field-name clone, even with no defaults.
    pub column_defaults: usize,
    /// StructData fields: outer six, constants five, and validation's cloned five.
    pub canonical_fields: usize,
}

fn direct_constructor_scratch(input: ReconciledInputLayout) -> R<DirectConstructorScratch> {
    if !(1..=16).contains(&input.fields)
        || input.partition_columns > 1
        || input.field_name_bytes
            > input
                .fields
                .checked_mul(64)
                .ok_or(NativeLayoutError::Arithmetic)?
    {
        return Err(NativeLayoutError::Profile);
    }
    // These fixed source-owned structures are not user dimensions. Refuse a
    // changed canonical schema before using its literal row/constant lengths.
    let canonical = delta_kernel::scan::scan_row_schema();
    let expected = [
        "path",
        "size",
        "modificationTime",
        "stats",
        "deletionVector",
        "fileConstantValues",
    ];
    if !canonical
        .fields()
        .map(|field| field.name().as_str())
        .eq(expected)
    {
        return Err(NativeLayoutError::Platform);
    }
    for name in ["deletionVector", "fileConstantValues"] {
        let Some(field) = canonical.field(name) else {
            return Err(NativeLayoutError::Platform);
        };
        let DataType::Struct(fields) = field.data_type() else {
            return Err(NativeLayoutError::Platform);
        };
        if fields.fields().len() != 5 {
            return Err(NativeLayoutError::Platform);
        }
    }
    Ok(DirectConstructorScratch {
        // p is zero or one: collect/insert allocates either no table or exactly
        // the selected hashbrown first table. Distinct ref strides (16 vs 8).
        partition_sets: add(
            h::<&str>(input.partition_columns)?,
            h::<&String>(input.partition_columns)?,
        )?,
        // MakePhysical always enters the root and each primitive field, even
        // with column mapping None. Both empty Vecs first grow to cap4 and never
        // exceed depth1. map_owned_children_or_else first collects Cow<Field>s;
        // its owned Vec may reuse/shrink that allocation, but both typed bodies
        // are explicitly prepaid without assuming an in-place specialization.
        physical_rewrite: sum([
            array::<&str>(4)?,
            array::<std::collections::HashMap<&str, &str>>(4)?,
            array::<std::borrow::Cow<'_, StructField>>(input.fields)?,
            array::<StructField>(input.fields)?,
        ])?,
        // No CURRENT_DEFAULT is admitted, so defaults stays Vec::new(). path
        // nevertheless pushes/clones every name and retains its first cap4.
        column_defaults: add(array::<String>(4)?, input.field_name_bytes)?,
        // StructData::try_new stores real Vec<StructField>s, not IndexMaps.
        // Scalar::Struct::data_type clones constants fields during validation.
        // Their nested type/string owners remain in canonical_scalars; these
        // three independent Vec bodies have their own requested Layout terms.
        canonical_fields: sum([
            array::<StructField>(6)?,
            array::<StructField>(5)?,
            array::<StructField>(5)?,
        ])?,
    })
}

/// The direct legacy constructor additions, under the private caller's original
/// one V0 commit, zero-or-one Add, flat5/empty-field-metadata/empty-configuration profile.
/// These are candidate source parts: actual allocator/target qualification is
/// independent and must precede use outside the test-support fixture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirectConstructorAdditions {
    /// Independent percent-encoded path Scalar String, including Display growth.
    pub encoded_path_scalar: usize,
    /// Two separate TC partition-name membership/validation reference sets.
    pub configuration_partition_sets: usize,
    /// MakePhysical borrowed path/sibling stacks and transformed field carriers.
    pub physical_rewrite_scratch: usize,
    /// Empty-defaults walk path Vec and all field-name clones.
    pub column_default_walk: usize,
    /// Outer/constants/validation StructData field Vec bodies.
    pub canonical_field_vectors: usize,
    /// Canonical validation MapType Box/name clones beyond the four old envelopes.
    pub canonical_validation_types: usize,
    /// Independent fileConstantValues Vec<Scalar>: cap4 and cap8 requested bodies.
    pub constants_scalar_vector: usize,
    /// create_many separately collects all six borrowed canonical StructFields.
    pub seed_field_references: usize,
    /// Two nested StructBuilder::finish Vec<ArrayRef>, each exactly five children.
    pub nested_array_references: usize,
    /// Two MapBuilder::finish_helper calls allocate fresh entry Arc<Field>.
    pub map_finish_field_arcs: usize,
    /// Per map: cloned key/value/entry names, then a separate entry Field name.
    pub map_finish_name_strings: usize,
    /// Each map's StructArray::from creates a fresh two-FieldRef Arc slice.
    pub map_finish_fields_slices: usize,
    /// Each map's tuple Vec plus unzip FieldRef/ArrayRef Vec bodies.
    pub map_finish_vectors: usize,
    /// Borrowed row-slice Vec alive with scalar rows and Arrow builders.
    pub row_value_references: usize,
    /// Metadata partition-name Vec copies outside the existing Scalar term.
    pub metadata_partition_vectors: usize,
    /// All original/cloned recipe Vec, ParsedLogPath string and URL work.
    /// Replaces, rather than supplements, the old partial `recipe` component.
    pub recipe_and_url: usize,
    /// Independent serde scratch for each selected original active Add line.
    pub tags_presence_scratch: usize,
    /// Escaped original JSON path may need one Cow-owned String per Add; the
    /// sum of decoded token lengths cannot exceed aggregate held JSON bytes.
    pub tags_path_strings: usize,
    /// User logical Arrow conversion and the second physical schema.
    pub provider_schema: usize,
    /// Actual official provider ArcInner; excludes all scan/plan/stream controls.
    pub provider_arc: usize,
}
/// Actual checkpoint naming families plus original tail/sidecar dimensions.
/// Reflection only; no source, payment, publication or row authority.
#[derive(Clone, Copy, Debug, Default)]
pub struct CheckpointRecipeLayout {
    /// Original contiguous JSON tail commits (zero for a base-only recipe).
    pub json_files: usize,
    /// Original classic single-part Parquet checkpoint root (zero or one).
    pub classic_parts: usize,
    /// All original numbered Parquet parts, in their captured part order.
    pub multipart_parts: usize,
    /// Original UUID JSON checkpoint root (zero or one).
    pub uuid_json_parts: usize,
    /// Original UUID Parquet checkpoint root (zero or one).
    pub uuid_parquet_parts: usize,
    /// Held Required sidecars; not parsed checkpoint roots or commits.
    pub sidecars: usize,
    /// Active Adds whose original source row is JSON, including an inline root.
    pub json_origin_adds: usize,
}
impl CheckpointRecipeLayout {
    fn roots(self) -> R<usize> {
        sum([
            self.classic_parts,
            self.multipart_parts,
            self.uuid_json_parts,
            self.uuid_parquet_parts,
        ])
    }
    fn validate(self, input: ReconciledInputLayout) -> R<()> {
        let roots = self.roots()?;
        let kinds = usize::from(self.classic_parts != 0)
            + usize::from(self.multipart_parts != 0)
            + usize::from(self.uuid_json_parts != 0)
            + usize::from(self.uuid_parquet_parts != 0);
        if self.json_files > 64
            || !(1..=32).contains(&roots)
            || self.sidecars > 32
            || kinds != 1
            || self.classic_parts > 1
            || self.uuid_json_parts > 1
            || self.uuid_parquet_parts > 1
            || sum([roots, self.json_files, self.sidecars])? != input.recipe_members
            || input.recipe_members > 128
            || self.json_origin_adds > input.active_adds
            || input.active_adds > 16
            || input.partition_columns > 1
        {
            return Err(NativeLayoutError::Profile);
        }
        Ok(())
    }
    fn bytes(self, canonical_root_bytes: usize) -> R<usize> {
        let root = add(mul(3, canonical_root_bytes)?, 8)?;
        let log_root = add(root, "_delta_log/".len())?;
        let json = "_delta_log/00000000000000000000.json".len();
        let classic = "_delta_log/00000000000000000000.checkpoint.parquet".len();
        let multipart =
            "_delta_log/00000000000000000000.checkpoint.0000000001.0000000032.parquet".len();
        let uuid_json =
            "_delta_log/00000000000000000000.checkpoint.11111111-1111-4111-8111-111111111111.json"
                .len();
        let uuid_parquet="_delta_log/00000000000000000000.checkpoint.11111111-1111-4111-8111-111111111111.parquet".len();
        let families = [
            (self.json_files, json, 1usize, 3usize),
            (self.classic_parts, classic, 2, 7),
            (self.multipart_parts, multipart, 4, 7),
            (self.uuid_json_parts, uuid_json, 3, 4),
            (self.uuid_parquet_parts, uuid_parquet, 3, 7),
        ];
        let mut joins = 0usize;
        let mut url_clones = 0usize;
        let mut names = 0usize;
        let mut suffixes = 0usize;
        for (count, path, suffix, extension) in families {
            let url = add(root, path)?;
            joins = add(joins, mul(count, vec_peak::<u8>(path, url)?)?)?;
            url_clones = add(url_clones, mul(mul(2, count)?, url)?)?; // core clone + core reparse
            names = add(
                names,
                mul(mul(3, count)?, add(path - "_delta_log/".len(), extension)?)?,
            )?; // original/clone/reparse
            suffixes = add(suffixes, mul(mul(2, count)?, vec_peak::<&str>(0, suffix)?)?)?;
        }
        let latest = usize::from(self.json_files != 0);
        // Only genuine tail commits create a latest duplicate. A base-only
        // checkpoint never acquires a fictitious commit/Version0.
        url_clones = add(url_clones, mul(mul(3, latest)?, add(root, json)?)?)?;
        names = add(
            names,
            mul(
                mul(3, latest)?,
                "00000000000000000000.json".len() + "json".len(),
            )?,
        )?;
        suffixes = add(suffixes, mul(latest, vec_peak::<&str>(0, 1)?)?)?;
        let parsed = add(self.roots()?, self.json_files)?;
        sum([
            mul(
                2,
                Layout::array::<delta_kernel::path::ParsedLogPath>(parsed)
                    .map_err(|_| NativeLayoutError::Arithmetic)?
                    .size(),
            )?,
            "file:///".len(),
            vec_peak::<u8>("file:///".len(), root)?,
            vec_peak::<u8>(0, root)?,
            canonical_root_bytes,
            joins,
            url_clones,
            names,
            suffixes,
            // Locked buoyant_kernel0.28.1 parse_path_part::<String> makes this
            // temporary36B UUID value in original AND core reparse, even though
            // ParsedLogPath::file_type retains no UUID String.
            mul(
                mul(2, add(self.uuid_json_parts, self.uuid_parquet_parts)?)?,
                36,
            )?,
            mul(2, vec_peak::<u8>("_delta_log/".len(), log_root)?)?,
            log_root,
            mul(2, root)?,
        ])
    }
}
#[derive(Clone, Copy)]
enum DirectRecipe {
    Json,
    Checkpoint(CheckpointRecipeLayout),
}

impl ReconciledInputLayout {
    /// No Snapshot, provider, engine, source read or subscriber is constructed.
    /// Fixed schema caches used by constructor_components must be inventoried
    /// separately under ADR-0209; fresh user-derived work remains payable.
    pub fn direct_constructor_additions(
        self,
        canonical_root_bytes: usize,
        log_bytes: usize,
    ) -> R<DirectConstructorAdditions> {
        self.direct_additions_for_recipe(canonical_root_bytes, log_bytes, DirectRecipe::Json)
    }
    /// Actual checkpoint counterpart, with the same source-owned request
    /// families and exact naming/clone history. Sidecars are held evidence,
    /// never manufactured ParsedLogPaths or another metadata decoder.
    pub fn checkpoint_constructor_additions(
        self,
        canonical_root_bytes: usize,
        json_bytes: usize,
        recipe: CheckpointRecipeLayout,
    ) -> R<DirectConstructorAdditions> {
        recipe.validate(self)?;
        self.direct_additions_for_recipe(
            canonical_root_bytes,
            json_bytes,
            DirectRecipe::Checkpoint(recipe),
        )
    }
    fn direct_additions_for_recipe(
        self,
        canonical_root_bytes: usize,
        log_bytes: usize,
        recipe_kind: DirectRecipe,
    ) -> R<DirectConstructorAdditions> {
        self.validate()?;
        match recipe_kind {
            DirectRecipe::Json if !(1..=64).contains(&self.recipe_members) => {
                return Err(NativeLayoutError::Profile);
            }
            DirectRecipe::Checkpoint(recipe) => recipe.validate(self)?,
            DirectRecipe::Json => {}
        }
        if self.active_adds > 16
            || self.partition_columns > 1
            || canonical_root_bytes > 4096
            || canonical_root_bytes == 0
            || log_bytes > 32768
            || self.field_name_bytes > mul(64, self.fields)?
        {
            return Err(NativeLayoutError::Profile);
        }
        // These selected types are independent of Scalar's wider alignment.
        // Existing IndexMap<String,StructField> arithmetic still requires <=8.
        if align_of::<StructField>() > 8
            || align_of::<ArrayData>() > 8
            || align_of::<Scalar>() != 16
            || align_of::<(Scalar, Scalar)>() != 16
        {
            return Err(NativeLayoutError::Platform);
        }
        let scratch = direct_constructor_scratch(self)?;
        // The zero-row reconciled import still builds metadata/configuration,
        // but never constructs canonical rows or calls Arrow create_many.
        let seed = self.active_adds; // exact selected count0..16, never a grant
        let batch = usize::from(seed != 0);

        let scalar_layouts = direct_constructor_scalar_layouts(self.map_entries)?;
        // reconciled::scan_value collects five Result<Scalar>s. GenericShunt
        // exposes lower hint0; selected Vec grows4->8 at the fifth value.
        // Sum old+new requests explicitly, never borrow map-pair or other slack.
        let constants_scalar_vector = sum([
            scalar_layouts.constants_vec_requests[0].size(),
            scalar_layouts.constants_vec_requests[1].size(),
        ])?;
        // ArrowHandler::create_many schema.fields().collect(): six canonical
        // fields, separate from the one Vec<&[Scalar]> over admitted rows.
        let seed_field_references = Layout::array::<&StructField>(6)
            .map_err(|_| NativeLayoutError::Arithmetic)?
            .size();
        // Arrow59.3 StructBuilder::finish (struct_builder.rs:245) separately
        // collects both five-child nested structs: deletionVector and
        // fileConstantValues. slice::IterMut + Map is TrustedLen; selected
        // Vec::from_iter uses with_capacity(5), one exact body per struct.
        // These ArrayRef Vecs are not builder-pointer Vecs or ArrayData Vecs.
        // Old11*16 remains the 9String+2Map offsets take()/push(0) reset bodies.
        let nested_array_references = mul(
            2,
            Layout::array::<ArrayRef>(5)
                .map_err(|_| NativeLayoutError::Arithmetic)?
                .size(),
        )?;
        // The fixed canonical seed has exactly two maps (partitionValues/tags).
        // make_builder clones key/value/key_value; finish_helper separately
        // clones key_value into its new Field and creates a new Fields slice.
        // Initial canonical Arrow conversion remains paid by old seed_controls;
        // these are its additional two Field Arcs (22+2 total), not Array Arcs.
        let map_finish_field_arcs = mul(2, arc_bytes::<arrow::datatypes::Field>()?)?;
        let map_finish_name_strings = mul(2, "key".len() + "value".len() + 2 * "key_value".len())?;
        let map_finish_fields_slices = mul(2, slice_arc_bytes::<arrow::datatypes::FieldRef>(2)?)?;
        // finish_helper vec![(FieldRef,ArrayRef);2] is exact. Tuple unzip
        // builds independent Vecs; use selected geometric request envelopes,
        // including old/new coexistence, not unexplained old11*16 storage.
        let map_finish_vectors = mul(
            2,
            sum([
                Layout::array::<(arrow::datatypes::FieldRef, ArrayRef)>(2)
                    .map_err(|_| NativeLayoutError::Arithmetic)?
                    .size(),
                vec_peak::<arrow::datatypes::FieldRef>(0, 2)?,
                vec_peak::<ArrayRef>(0, 2)?,
            ])?,
        )?;
        let row_value_references = Layout::array::<&[Scalar]>(seed)
            .map_err(|_| NativeLayoutError::Arithmetic)?
            .size();
        let metadata_partition_vectors = mul(
            4,
            Layout::array::<String>(self.partition_columns)
                .map_err(|_| NativeLayoutError::Arithmetic)?
                .size(),
        )?;
        // Each input byte expands to at most three percent-encoded bytes.
        // file:/// plus a possible trailing slash gives an eight-byte envelope.
        let root = add(mul(3, canonical_root_bytes)?, 8)?;
        let log_root = add(root, "_delta_log/".len())?;
        let member = add(root, "_delta_log/00000000000000000000.json".len())?;
        let n = self.recipe_members;
        let urls = sum([
            // One canonical root parser/mutation/decode and object-store Path.
            "file:///".len(),
            vec_peak::<u8>("file:///".len(), root)?,
            vec_peak::<u8>(0, root)?,
            canonical_root_bytes,
            // Each original selected member gets its own Url::join history.
            mul(
                n,
                vec_peak::<u8>("_delta_log/00000000000000000000.json".len(), member)?,
            )?,
            // Native log root and core root/recipe comparison, independent of N.
            mul(2, vec_peak::<u8>("_delta_log/".len(), log_root)?)?,
            // Native latest1; core listed clone(N+1); per-member reparse(N+1).
            mul(add(mul(2, n)?, 3)?, member)?,
            log_root,
            // TableConfiguration and MaterializedFiles identity root clones.
            mul(2, root)?,
        ])?;
        let recipe = sum([
            // Exact original N-member Vec and core listed Vec clone. Latest
            // remains inline in already-quoted LogSegment/Snapshot controls.
            mul(
                2,
                Layout::array::<delta_kernel::path::ParsedLogPath>(n)
                    .map_err(|_| NativeLayoutError::Arithmetic)?
                    .size(),
            )?,
            // Original N, native latest1, listed clone N+1, reparse N+1.
            mul(
                add(mul(3, n)?, 3)?,
                "00000000000000000000.json".len() + "json".len(),
            )?,
            // Original N parses plus core reparse N+1 each collect a suffix Vec.
            mul(add(mul(2, n)?, 1)?, vec_peak::<&str>(0, 1)?)?,
            urls,
        ])?;
        let (recipe, json_adds) = match recipe_kind {
            DirectRecipe::Json => (recipe, self.active_adds),
            DirectRecipe::Checkpoint(layout) => {
                (layout.bytes(canonical_root_bytes)?, layout.json_origin_adds)
            }
        };
        let f = self.fields;
        let provider_schema = sum([
            // Kernel try_collect<Vec<Field>>, Fields conversion pointer work,
            // and physical_arrow_schema's separate collect_vec<FieldRef>.
            vec_peak::<arrow::datatypes::Field>(0, f)?,
            mul(2, vec_peak::<arrow::datatypes::FieldRef>(0, f)?)?,
            mul(f, arc_bytes::<arrow::datatypes::Field>()?)?,
            mul(2, slice_arc_bytes::<arrow::datatypes::FieldRef>(f)?)?,
            self.field_name_bytes,
            arc_bytes::<arrow::datatypes::Schema>()?,
        ])?;
        let next = crate::delta_datafusion::table_provider::next::native_control_layouts();
        Ok(DirectConstructorAdditions {
            // scan_value(path) calls PercentEncode::to_string. Its String
            // grows independently while Arrow's later data Vec also exists.
            // Every original UTF-8 byte expands by at most3; count this full
            // selected String request history, not the Arrow payload budget.
            encoded_path_scalar: if seed <= 1 {
                vec_peak::<u8>(0, mul(3, self.path_bytes)?)?
            } else {
                // A separate PercentEncode::to_string per Add. Summing the
                // selected min-cap8 old/new envelope gives 16*A +12*sum(path),
                // so many short names cannot borrow one aggregated Vec's minimum.
                add(mul(16, seed)?, mul(12, self.path_bytes)?)?
            },
            configuration_partition_sets: scratch.partition_sets,
            physical_rewrite_scratch: scratch.physical_rewrite,
            column_default_walk: scratch.column_defaults,
            canonical_field_vectors: mul(seed, scratch.canonical_fields)?,
            // Four old canonical deep-clone envelopes contain eight MapType
            // Boxes/name Strings. Successful tags=None creates nine Boxes:
            // row fields2, constants fields2, tags Null1, nested validation2,
            // outer constants validation2. Inline MapData adds one map name;
            // tags=Some instead has eight Boxes and two inline map names.
            // Thus every success needs at most one extra Box and two fixed
            // "map" name Strings. Do not spend unused IndexMap carrier bytes.
            canonical_validation_types: mul(
                seed,
                add(
                    size_of::<delta_kernel::schema::MapType>(),
                    mul(2, "map".len())?,
                )?,
            )?,
            constants_scalar_vector: mul(seed, constants_scalar_vector)?,
            seed_field_references: mul(batch, seed_field_references)?,
            nested_array_references: mul(batch, nested_array_references)?,
            map_finish_field_arcs: mul(batch, map_finish_field_arcs)?,
            map_finish_name_strings: mul(batch, map_finish_name_strings)?,
            map_finish_fields_slices: mul(batch, map_finish_fields_slices)?,
            map_finish_vectors: mul(batch, map_finish_vectors)?,
            row_value_references,
            metadata_partition_vectors,
            recipe_and_url: recipe,
            // A separate SliceRead parser for each active Add's own physical
            // source line. Sum of selected line lengths <= aggregate log bytes;
            // per-line min-cap8 old/new histories cannot borrow one Vec minimum.
            tags_presence_scratch: if json_adds == 0 {
                0
            } else {
                add(mul(16, json_adds)?, mul(4, log_bytes)?)?
            },
            tags_path_strings: if json_adds == 0 { 0 } else { log_bytes },
            provider_schema,
            provider_arc: arc_layout(next[0])?,
        })
    }
}

/// Original held DV dimensions only, never a source/admission token.
#[derive(Clone, Copy, Debug, Default)]
pub struct ExecutionDvInputLayout {
    /// Actual DV-bearing Adds, at most the actual active Add count.
    pub vectors: usize,
    /// Sum of original encoded inline/UUID path strings.
    pub path_bytes: usize,
}
/// Additional original DV Scalar containers; builder payload is selected in
/// execution_dv_constructor_components, not paid again by this structure.
#[derive(Clone, Copy, Debug)]
pub struct ExecutionDvConstructorParts {
    /// New five-value Result collect: independent cap4 and cap8 bodies.
    pub scalar_vectors: usize,
    /// Original DV fields Vec5 and Scalar::Struct.data_type's separate Vec5.
    pub field_vectors: usize,
    /// Original DV StructData fields clone these actual five canonical names.
    pub field_names: usize,
}
impl ExecutionDvInputLayout {
    fn validate(self, input: ReconciledInputLayout) -> R<()> {
        if self.vectors > input.active_adds
            || self.path_bytes > 32768
            || self.vectors == 0 && self.path_bytes != 0
        {
            return Err(NativeLayoutError::Profile);
        }
        Ok(())
    }
}
impl ReconciledInputLayout {
    /// Direct original-DV constructor counterpart. Other original seven-term
    /// families retain their documented source geometry; the two actual DV
    /// StringBuilder data extents replace their null-only payload branches.
    pub fn execution_dv_constructor_components(
        self,
        recipe: Option<CheckpointRecipeLayout>,
        dv: ExecutionDvInputLayout,
    ) -> R<ReconciledConstructorLayout> {
        dv.validate(self)?;
        let mut parts = match recipe {
            Some(recipe) => self.checkpoint_constructor_components(recipe)?,
            None => self.direct_constructor_components()?,
        };
        let a = self.active_adds;
        parts.seed_payload = if a == 0 {
            0
        } else {
            sum([
                string_builder(a, a, mul(3, self.path_bytes)?)?,
                string_builder(a, a, self.stats_bytes)?,
                string_builder(a, a, dv.vectors)?,
                string_builder(a, a, dv.path_bytes)?,
                string_builder(a, a, 0)?,
                string_builder(a, self.partition_entries, self.partition_key_bytes)?,
                string_builder(a, self.partition_entries, self.partition_value_bytes)?,
                string_builder(a, self.tag_entries, self.tag_key_bytes)?,
                string_builder(a, self.tag_entries, self.tag_value_bytes)?,
                mul(5, primitive_builder::<i64>(a)?)?,
                mul(2, primitive_builder::<i32>(a)?)?,
                mul(2, add(mul(add(a, 1)?, 4)?, bitmap(a, a)?)?)?,
                mul(2, bitmap(a, a)?)?,
            ])?
        };
        Ok(parts)
    }
    /// The additional entered Scalar/field Vec requests for a genuine DV. The
    /// outer type validation's canonical DV StructType IndexMap/name clone is
    /// the same old source family as Null(DVType). DV Some additionally clones
    /// its temporary fields Vec before constructing that type; pay it here.
    pub fn execution_dv_constructor_parts(
        self,
        dv: ExecutionDvInputLayout,
    ) -> R<ExecutionDvConstructorParts> {
        self.validate()?;
        dv.validate(self)?;
        let schema = delta_kernel::scan::scan_row_schema();
        let DataType::Struct(fields) = schema
            .field("deletionVector")
            .ok_or(NativeLayoutError::Platform)?
            .data_type()
        else {
            return Err(NativeLayoutError::Platform);
        };
        if fields.fields().len() != 5 {
            return Err(NativeLayoutError::Platform);
        }
        let names = fields
            .fields()
            .try_fold(0usize, |n, field| add(n, field.name.len()))?;
        Ok(ExecutionDvConstructorParts {
            scalar_vectors: mul(dv.vectors, add(array::<Scalar>(4)?, array::<Scalar>(8)?)?)?,
            field_vectors: mul(dv.vectors, mul(2, array::<StructField>(5)?)?)?,
            field_names: mul(dv.vectors, names)?,
        })
    }
}

impl ReconciledInputLayout {
    /// Original flat transform controls, plus the one real DV row-number column
    /// and its additional remove_column SchemaBuilder. The Boolean filter's
    /// copied payload is separately paid from the authenticated actual batch.
    /// This pure scheduling dimension grants no deletion-vector authority.
    pub fn flat_dv_or_no_dv_transform_components(self, dv: bool) -> R<[usize; 2]> {
        let mut parts = self.flat_row_transform_components()?;
        if !dv {
            return Ok(parts);
        }
        let original_width = add(self.fields, 1)?;
        let width = add(original_width, 1)?;
        let max_array = [
            arc_bytes::<arrow::array::BooleanArray>()?,
            arc_bytes::<Int32Array>()?,
            arc_bytes::<Int64Array>()?,
            arc_bytes::<StringArray>()?,
            arc_bytes::<arrow::array::BinaryArray>()?,
            arc_bytes::<arrow::array::DictionaryArray<arrow::datatypes::UInt16Type>>()?,
        ]
        .into_iter()
        .max()
        .ok_or(NativeLayoutError::Profile)?;
        let run_vec_delta = vec_peak::<ArrayRef>(0, width)?
            .checked_sub(vec_peak::<ArrayRef>(0, original_width)?)
            .ok_or(NativeLayoutError::Arithmetic)?;
        parts[0] = add(
            parts[0],
            sum([
                max_array,
                run_vec_delta,
                vec_peak::<arrow::datatypes::FieldRef>(0, width)?,
                slice_arc_bytes::<arrow::datatypes::FieldRef>(original_width)?,
                arc_bytes::<arrow::datatypes::Schema>()?,
            ])?,
        )?;
        Ok(parts)
    }
}

/// Extra source families entered only by original-execution DVs. None of these
/// terms is borrowed from the old empty-DV/NoStats metadata proof.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutionDvPlanningParts {
    /// Two actual descriptor-path reads: kernel ScanFileVisitor and core view.
    pub descriptor_strings: usize,
    /// Deferred URL markers, URL/compact-ID sets and their live payloads.
    pub deferred_sets: usize,
    /// Original no-mask entries and actual per-file physical identities.
    pub physical_dv_state: usize,
    /// True RowNumber Field/extension metadata, Fields and additional Schema.
    pub virtual_schema: usize,
}
impl ReconciledInputLayout {
    /// Source-only planning additions for the sealed original-execution mode.
    /// <=16 marker messages use the same actual tuple and first32-slot block
    /// already prepaid by CoreControls. No DV task is spawned or mask decoded;
    /// the independent block proof does not authorize the stock async DV route.
    pub fn execution_dv_planning_components(
        self,
        dv: ExecutionDvInputLayout,
    ) -> R<ExecutionDvPlanningParts> {
        self.validate()?;
        dv.validate(self)?;
        if dv.vectors == 0 {
            return Ok(ExecutionDvPlanningParts {
                descriptor_strings: 0,
                deferred_sets: 0,
                physical_dv_state: 0,
                virtual_schema: 0,
            });
        }
        let a = self.active_adds;
        let d = dv.vectors;
        let urls = add(mul(a, self.root_url_bytes)?, mul(3, self.path_bytes)?)?;
        let entry = foreign::foreign_fields([
            Layout::new::<Option<Vec<bool>>>(),
            Layout::new::<Option<u64>>(),
        ])?;
        let entry_bucket = foreign::foreign_fields([Layout::new::<String>(), entry])?;
        let identity = foreign::foreign_fields([
            Layout::new::<datafusion::execution::object_store::ObjectStoreUrl>(),
            Layout::new::<object_store::ObjectMeta>(),
        ])?;
        let identity_bucket = foreign::foreign_fields([Layout::new::<String>(), identity])?;
        let entries = mul(2, hash_bytes(a, entry_bucket.size(), entry_bucket.align())?)?;
        let identities = mul(
            2,
            hash_bytes(a, identity_bucket.size(), identity_bucket.align())?,
        )?;
        let maps = mul(2, arc_bytes::<std::collections::HashMap<String, ()>>()?)?;
        let width = add(self.fields, 2)?;
        let field_name = "__delta_rs_physical_position".len();
        let extension_strings = "ARROW:extension:name".len()
            + "parquet.virtual.row_number".len()
            + "ARROW:extension:metadata".len();
        Ok(ExecutionDvPlanningParts {
            descriptor_strings: add(mul(2, dv.path_bytes)?, d)?,
            deferred_sets: sum([
                mul(2, growing_hash::<String>(d)?)?,
                arc_bytes::<std::collections::HashSet<String>>()?,
                mul(2, urls)?,
                mul(2, d)?,
            ])?,
            physical_dv_state: sum([
                entries,
                identities,
                maps,
                mul(4, a)?,
                urls,
                mul(a, "file:///".len())?,
            ])?,
            virtual_schema: sum([
                arc_bytes::<arrow::datatypes::Field>()?,
                field_name,
                growing_hash::<(String, String)>(2)?,
                extension_strings,
                array::<arrow::datatypes::FieldRef>(1)?,
                slice_arc_bytes::<arrow::datatypes::FieldRef>(1)?,
                vec_peak::<arrow::datatypes::FieldRef>(add(self.fields, 1)?, width)?,
                slice_arc_bytes::<arrow::datatypes::FieldRef>(width)?,
                arc_bytes::<arrow::datatypes::Schema>()?,
                // Per-file no-Stats aggregation now includes the virtual slot.
                mul(
                    3,
                    vec_peak::<datafusion::common::ColumnStatistics>(0, width)?
                        .checked_sub(vec_peak::<datafusion::common::ColumnStatistics>(
                            0,
                            add(self.fields, 1)?,
                        )?)
                        .ok_or(NativeLayoutError::Arithmetic)?,
                )?,
            ])?,
        })
    }
}

/// Source extents of the separate closed flat column-mapped NoDV family.
/// A quote is not evidence that a caller has admitted the original metadata.
#[derive(Clone, Copy, Debug, Default)]
pub struct MappedInputLayout {
    pub physical_name_bytes: usize,
    pub id_digits: usize,
    /// Additional non-ASCII lowercase RawVec growth, derived without allocation
    /// from each actual logical name; old initial name body stays separate.
    pub logical_lowercase_growth: usize,
}
#[derive(Clone, Copy, Debug)]
pub struct MappedConstructorParts {
    pub metadata_maps: usize,
    pub metadata_strings: usize,
    pub failed_number_attempts: usize,
    pub logical_lowercase_growth: usize,
    pub mapping_validation: usize,
    pub provider_metadata: usize,
    pub physical_names: usize,
    pub total: usize,
}
fn mapped_metadata_payload(
    fields: usize,
    physical: usize,
    maps_per_field: usize,
    parquet_id: bool,
) -> R<usize> {
    use delta_kernel::schema::MetadataValue;
    let entries = if parquet_id { 3 } else { 2 };
    let keys = "delta.columnMapping.id".len()
        + "delta.columnMapping.physicalName".len()
        + if parquet_id {
            "parquet.field.id".len()
        } else {
            0
        };
    mul(
        maps_per_field,
        sum([
            mul(fields, h::<(String, MetadataValue)>(entries)?)?,
            mul(fields, keys)?,
            physical,
        ])?,
    )
}
impl ReconciledInputLayout {
    /// Additional original-C requests; the old empty-metadata constructor body
    /// is unchanged. Current JSON has exactly two original CM keys per field.
    pub fn mapped_constructor_parts(self, mapped: MappedInputLayout) -> R<MappedConstructorParts> {
        self.validate()?;
        let f = self.fields;
        if mapped.physical_name_bytes == 0
            || mapped.physical_name_bytes > mul(f, 64)?
            || mapped.id_digits < f
            || mapped.id_digits > mul(f, 10)?
            || mapped.logical_lowercase_growth > mul(mul(f, 64)?, 48)?
        {
            return Err(NativeLayoutError::Profile);
        }
        let p = mapped.physical_name_bytes;
        let k2 = "delta.columnMapping.id".len() + "delta.columnMapping.physicalName".len();
        // parse logical; logical_to_physical_metadata clone; with_name clone;
        // logical subset clone. The parsed map can grow, so add its previous
        // table as well. with_metadata's moved map and physical subset each
        // own a three-entry table. No String copy is charged for moved entries.
        let metadata_maps = sum([
            mul(
                mul(5, f)?,
                h::<(String, delta_kernel::schema::MetadataValue)>(2)?,
            )?,
            mul(
                mul(2, f)?,
                h::<(String, delta_kernel::schema::MetadataValue)>(3)?,
            )?,
        ])?;
        // Four original-key copies + physical-subset original keys; inserted
        // parquet key + its subset clone. Untagged String Content and its
        // successful String clone are separate, giving six physical payloads.
        let metadata_strings = sum([
            mul(mul(5, f)?, k2)?,
            mul(mul(2, f)?, "parquet.field.id".len())?,
            mul(6, p)?,
        ])?;
        // MetadataValue is untagged Number,String,... . Every physicalName
        // first tries i64, creates one serde_json owning error, then succeeds
        // as String. Source ErrorCode has only Io(Error), Message(Box<str>) or
        // empty variants; ErrorImpl adds line/column. Format request history
        // includes growth plus into_boxed_str's distinct final shrink body.
        let code = foreign::foreign_variants([
            Layout::new::<std::io::Error>(),
            Layout::new::<Box<str>>(),
        ])?;
        let error =
            foreign::foreign_fields([code, Layout::new::<usize>(), Layout::new::<usize>()])?;
        // Full geometric formatter requests <=4*final, plus final shrink.
        let failed_number_attempts = sum([
            mul(f, error.size())?,
            mul(
                5,
                add(mul(f, "invalid type: string \"\", expected i64".len())?, p)?,
            )?,
        ])?;
        let mapping_validation = sum([
            growing_hash::<(i64, &str)>(f)?,
            growing_hash::<(&str, &str)>(f)?,
        ])?;
        // DeltaScanNext::new's one logical TryIntoArrow: metadata HashMap2,
        // all original keys, physicalName values and serde_json::to_string's
        // Vec::with_capacity(128) for each numeric id (then String reuses it).
        let provider_metadata = sum([
            mul(f, h::<(String, String)>(2)?)?,
            mul(f, k2)?,
            p,
            mul(f, 128)?,
        ])?;
        // Physical root and physical-data subset each own field+IndexMap key.
        // Existing empty-metadata logical-name families remain separate.
        let physical_names = mul(4, p)?;
        let total = sum([
            metadata_maps,
            metadata_strings,
            failed_number_attempts,
            mapping_validation,
            provider_metadata,
            physical_names,
            // Only parsed logical StructType::try_new needs Unicode folding;
            // physical and subset constructors use ASCII/new_unchecked.
            mapped.logical_lowercase_growth,
        ])?;
        Ok(MappedConstructorParts {
            metadata_maps,
            metadata_strings,
            failed_number_attempts,
            logical_lowercase_growth: mapped.logical_lowercase_growth,
            mapping_validation,
            provider_metadata,
            physical_names,
            total,
        })
    }
}
/// Actual selected kernel physical schema projection, prior original W. The
/// public original StructType::project clones metadata; this is not a resolver.
pub fn mapped_projection_bytes(schema: &StructType) -> R<usize> {
    use delta_kernel::schema::{MetadataValue, PrimitiveType};
    let f = schema.fields().len();
    if f > 16
        || schema.fields().any(|field| {
            !matches!(
                field.data_type(),
                DataType::Primitive(
                    PrimitiveType::Boolean
                        | PrimitiveType::Integer
                        | PrimitiveType::Long
                        | PrimitiveType::String
                        | PrimitiveType::Binary
                )
            )
        })
    {
        return Err(NativeLayoutError::Profile);
    }
    let mut dynamic = 0;
    for field in schema.fields() {
        dynamic = add(dynamic, mul(3, field.name().len())?)?;
        dynamic = add(
            dynamic,
            h::<(String, MetadataValue)>(field.metadata().len())?,
        )?;
        for (key, value) in field.metadata() {
            dynamic = add(dynamic, key.len())?;
            match value {
                MetadataValue::Number(_) => {}
                MetadataValue::String(text) => dynamic = add(dynamic, text.len())?,
                _ => return Err(NativeLayoutError::Profile),
            }
        }
    }
    sum([
        arc_bytes::<StructType>()?,
        index_map::<String, StructField>(f)?,
        growing_hash::<String>(f)?,
        vec_peak::<StructField>(0, f)?,
        array::<&str>(f)?,
        dynamic,
        "struct".len(),
    ])
}

#[derive(Clone, Copy, Debug)]
pub struct MappedPlanningParts {
    pub logical_projection: usize,
    pub physical_rewrite: usize,
    pub parsed_metadata: usize,
    pub arrow_metadata: usize,
    pub physical_names: usize,
    pub empty_transform: usize,
    pub total: usize,
}
impl ReconciledInputLayout {
    /// Mapping-dependent additions to the existing finite NoStats scan source
    /// families. Stats schema request units retain their full source upper even
    /// when a nullable/count transform drops annotations. No predicates enter.
    pub fn mapped_planning_parts(self, mapped: MappedInputLayout) -> R<MappedPlanningParts> {
        self.mapped_constructor_parts(mapped)?;
        let f = self.fields;
        let p = mapped.physical_name_bytes;
        let k2 = "delta.columnMapping.id".len() + "delta.columnMapping.physicalName".len();
        let k3 = k2 + "parquet.field.id".len();
        let logical_projection = add(
            mapped_metadata_payload(f, p, 1, false)?,
            mapped.logical_lowercase_growth,
        )?;
        // StateInfo invokes a NEW MakePhysical per field: one seen-id table
        // each, two original-metadata clones and a moved three-key table.
        let physical_rewrite = sum([
            mul(f, h::<(i64, &str)>(1)?)?,
            mapped_metadata_payload(f, p, 2, false)?,
            mul(f, h::<(String, delta_kernel::schema::MetadataValue)>(3)?)?,
            mul(f, "parquet.field.id".len())?,
        ])?;
        // parsed_input_schema's five forward stats units + three conversion
        // units are independently allocated; up to three CM entries survive
        // each source unit. Back-conversion retains the original CM id as a
        // String; parquet.field.id alone is parsed to Number.
        let parsed_metadata = sum([
            mapped_metadata_payload(f, p, 8, true)?,
            mul(3, mapped.id_digits)?,
            // Five forward/three conversion schema source units may each
            // validate original logical names. Keep their fold growth owned
            // by these same units, even when a transform strips annotations.
            mul(8, mapped.logical_lowercase_growth)?,
        ])?;
        // One logical conversion in KernelScanPlan::try_new; two physical
        // conversions (plan and once-only ScanFileStream cache). The existing
        // stats_arrow six field-unit rounds are each bounded by the same
        // actual mapped metadata (three per original field).
        let arrow_metadata = sum([
            mul(f, h::<(String, String)>(2)?)?,
            mul(f, k2)?,
            p,
            mul(f, 128)?,
            mul(
                2,
                sum([
                    mul(f, h::<(String, String)>(3)?)?,
                    mul(f, k3)?,
                    p,
                    mul(mul(2, f)?, 128)?,
                ])?,
            )?,
            mul(
                6,
                sum([
                    mul(f, h::<(String, String)>(3)?)?,
                    mul(f, k3)?,
                    p,
                    mul(mul(2, f)?, 128)?,
                ])?,
            )?,
        ])?;
        // MakePhysical's moved new field name, last_physical_field clone,
        // new StructType key and its ASCII lowercase: four name units. Stats traversal path
        // plus owned ColumnName: two. Plan+replay TryIntoArrow field names:
        // two. At most one partition transform predecessor: bounded by one
        // complete field-name unit. Each is additional to old logical extents.
        let physical_names = sum([mul(4, p)?, mul(2, p)?, mul(2, p)?, p])?;
        // Mapping without a partition still creates Some(Arc<TransformSpec>)
        // and one real empty StructPatch Expression Arc for each active Add.
        let empty_transform = if self.partition_columns == 0 {
            sum([
                arc_bytes::<Vec<()>>()?,
                mul(
                    self.active_adds,
                    arc_bytes::<delta_kernel::expressions::Expression>()?,
                )?,
            ])?
        } else {
            0
        };
        let total = sum([
            logical_projection,
            physical_rewrite,
            parsed_metadata,
            arrow_metadata,
            physical_names,
            empty_transform,
        ])?;
        Ok(MappedPlanningParts {
            logical_projection,
            physical_rewrite,
            parsed_metadata,
            arrow_metadata,
            physical_names,
            empty_transform,
            total,
        })
    }
    /// The actual mapping transform exists even when there is no partition.
    /// Retains old flat_row_transform_components body and DV interpretation.
    pub fn mapped_row_transform_components(self) -> R<[usize; 2]> {
        let [mut fixed, variable] = self.flat_row_transform_components()?;
        if self.partition_columns == 0 {
            let f = self.fields;
            fixed = add(
                fixed,
                sum([
                    arc_bytes::<delta_kernel::engine::arrow_expression::DefaultExpressionEvaluator>(
                    )?,
                    size_of::<StructType>(),
                    index_map::<String, StructField>(f)?,
                    mul(2, self.field_name_bytes)?,
                    6,
                    // Empty StructPatch skips evaluate_expression and directly
                    // invokes apply_schema once. Payload buffers are borrowed.
                    mul(f, arc_bytes::<arrow::datatypes::Field>()?)?,
                    vec_peak::<arrow::datatypes::Field>(0, f)?,
                    slice_arc_bytes::<arrow::datatypes::FieldRef>(f)?,
                    self.field_name_bytes,
                    mul(3, vec_peak::<ArrayRef>(0, f)?)?,
                    arc_bytes::<StructArray>()?,
                    arc_bytes::<arrow::datatypes::Schema>()?,
                    size_of::<delta_kernel::engine::arrow_data::ArrowEngineData>(),
                ])?,
            )?;
        }
        Ok([fixed, variable])
    }
}
/// Additional current logical field-metadata clone, independent of old empty
/// schema controls. Used before DeltaScanStream's output_type and evaluator
/// deep clones. Does not construct an output, adapter or permission.
pub fn mapped_logical_metadata_clone(schema: &StructType) -> R<usize> {
    let mut q = 0;
    for field in schema.fields() {
        q = add(
            q,
            h::<(String, delta_kernel::schema::MetadataValue)>(field.metadata().len())?,
        )?;
        for (key, value) in field.metadata() {
            q = add(q, key.len())?;
            match value {
                delta_kernel::schema::MetadataValue::Number(_) => {}
                delta_kernel::schema::MetadataValue::String(text) => q = add(q, text.len())?,
                _ => return Err(NativeLayoutError::Profile),
            }
        }
    }
    Ok(q)
}
