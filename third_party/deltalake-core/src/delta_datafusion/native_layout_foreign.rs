//! Foreign requested-Layout components for the exact same-Version seed route.
//!
//! This is arithmetic, not a constructor, reader, semantic replay implementation,
//! or a total production allowance. It requires the caller's already admitted
//! flat <=16-field, <=16-Add, <=1 nullable STRING partition profile, no metadata
//! fields, NoMapping/NoDV, StatsOptions::none(), no predicate/projection forwarded,
//! default raw partition output, and one complete seed batch (zero when empty).
//! In particular, no dataSkippingStatsColumns property reaches StateInfo.
//!
//! Source: buoyant_kernel 0.28.1, Rust 1.98.1 commit
//! 48a229ceaefd4985c50990b14116b6d856af0985. Public types use their actual Layout;
//! erased private controls use the source's complete field/variant inventory.
//! Compiled fixed LazyLock schemas/expressions are the separate bootstrap cohort;
//! every fresh clone, map, String, Vec and expression below remains source funded.
//! Arrow evaluate/apply_schema output controls and payloads, transport, native
//! adapters and owning failures are separate components of the caller's bill.

use std::alloc::Layout;
use std::collections::HashSet;
use std::mem::{align_of, size_of};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::time::Instant;

use delta_kernel::engine::arrow_expression::DefaultExpressionEvaluator;
use delta_kernel::engine_data::GetData;
use delta_kernel::expressions::{
    ColumnName, Expression, ExpressionFieldPatch, ExpressionRef, PredicateRef, Scalar,
};
use delta_kernel::log_replay::FileActionKey;
use delta_kernel::metrics::MetricId;
use delta_kernel::scan::log_replay::ScanLogReplayProcessor;
use delta_kernel::schema::{SchemaRef, StructField, StructType};
use delta_kernel::table_features::ColumnMappingMode;
use delta_kernel::{CancellationTokenRef, EngineData, ExpressionEvaluator};

use super::{
    NativeLayoutError, R, ReconciledInputLayout, add, arc_bytes, arc_layout, growing_hash, h,
    hash_bytes, index_map, mul, schema_unit, struct_clone, sum, type_clone, up, vec_peak,
};

/// Each member is a distinct heap allocation family. Inline fields are included
/// in their owning heap object, never charged again as independent allocations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ForeignComponents {
    pub(super) kernel_scan_arc: usize,
    pub(super) opaque_iterator_box: usize,
    pub(super) state_info_arc: usize,
    pub(super) transform_spec_arc_and_vec: usize,
    pub(super) evaluator_arcs: usize,
    pub(super) metrics_arc: usize,
    pub(super) schema_payload: usize,
    pub(super) expression_payload: usize,
    pub(super) map_payload: usize,
    pub(super) string_payload: usize,
    pub(super) row_metadata_payload: usize,
    pub(super) dedup_table: usize,
}

/// A field-order-independent repr(Rust) upper. Round every field to the common
/// maximum alignment before Layout::extend, so any source field permutation
/// fits. This can exceed the selected compiler's request but invents no fields.
pub(super) fn foreign_fields<const N: usize>(fields: [Layout; N]) -> R<Layout> {
    let alignment = fields.iter().map(Layout::align).max().unwrap_or(1);
    let mut result =
        Layout::from_size_align(0, alignment).map_err(|_| NativeLayoutError::Arithmetic)?;
    for field in fields {
        let padded = Layout::from_size_align(up(field.size(), alignment)?, alignment)
            .map_err(|_| NativeLayoutError::Arithmetic)?;
        result = result
            .extend(padded)
            .map_err(|_| NativeLayoutError::Arithmetic)?
            .0;
    }
    Ok(result.pad_to_align())
}

/// These source enums have 2--5 variants and no repr/custom alignment. One
/// machine-word tag covers the selected compiler's discriminant without relying
/// on niche packing. Heap allocations behind a variant are accounted elsewhere.
pub(super) fn foreign_variants<const N: usize>(variants: [Layout; N]) -> R<Layout> {
    let alignment = variants.iter().map(Layout::align).max().unwrap_or(1);
    let bytes = variants.iter().map(Layout::size).max().unwrap_or(0);
    let payload = Layout::from_size_align(up(bytes, alignment)?, alignment)
        .map_err(|_| NativeLayoutError::Arithmetic)?;
    foreign_fields([payload, Layout::new::<usize>()])
}
pub(super) fn optional(payload: Layout) -> R<Layout> {
    foreign_variants([Layout::new::<()>(), payload])
}
fn growing_table(count: usize, item: Layout) -> R<usize> {
    mul(2, hash_bytes(count, item.size(), item.align())?)
}

// scan/state_info.rs:21--51. PhysicalPredicate's Some variant is two thin
// Arcs; the active None branch still occupies its enum's full inline Layout.
fn state_info_layout() -> R<Layout> {
    let predicate = foreign_variants([
        foreign_fields([Layout::new::<PredicateRef>(), Layout::new::<SchemaRef>()])?,
        Layout::new::<()>(),
        Layout::new::<()>(),
    ])?;
    foreign_fields([
        Layout::new::<SchemaRef>(),
        Layout::new::<SchemaRef>(),
        predicate,
        Layout::new::<Option<Arc<()>>>(),
        Layout::new::<ColumnMappingMode>(),
        Layout::new::<Option<SchemaRef>>(),
        Layout::new::<Option<SchemaRef>>(),
        Layout::new::<HashSet<ColumnName>>(),
        Layout::new::<bool>(),
        Layout::new::<bool>(),
    ])
}

// scan/transform_spec.rs:32--75. The profile creates only MetadataDerivedColumn,
// but a Vec slot must fit all five variants of the actual foreign enum.
fn field_transform_layout() -> R<Layout> {
    foreign_variants([
        foreign_fields([
            Layout::new::<Option<String>>(),
            Layout::new::<ExpressionRef>(),
        ])?,
        Layout::new::<String>(),
        foreign_fields([Layout::new::<String>(), Layout::new::<String>()])?,
        foreign_fields([Layout::new::<usize>(), Layout::new::<Option<String>>()])?,
        foreign_fields([
            Layout::new::<usize>(),
            Layout::new::<String>(),
            Layout::new::<Option<String>>(),
        ])?,
    ])
}

// The only kernel Box is the same-V scan_metadata_inner return at scan/mod.rs
// 947--958. Its complete inline chain is:
// Map<Box<dyn Iterator<EngineData>>, {Arc<dyn ExpressionEvaluator>}>;
// CancellableIterator {inner, Option<CancellationTokenRef>, done};
// Map {iter, {ScanLogReplayProcessor}}; Filter {iter, zero-capture predicate};
// Option<I>::IntoIter -> FlattenCompat {Fuse<outer>, Option<I>, Option<I>};
// OnComplete {inner, Option<{metrics,operation_id,catalog,correlation,start}>}.
// Exact std fields: core iter/adapters/{map:61,filter:21,fuse:17,flatten:357},
// core/option.rs:2487,2621 at the selected commit. Three processor control slots
// are inline in Flatten; its dedup/evaluator/state heap ownership is NOT tripled.
fn same_version_iterator_layout() -> R<Layout> {
    type Input = Box<dyn Iterator<Item = Box<dyn EngineData>>>;
    let restored = foreign_fields([
        Layout::new::<Input>(),
        Layout::new::<Arc<dyn ExpressionEvaluator>>(),
    ])?;
    let cancellable = foreign_fields([
        restored,
        Layout::new::<Option<CancellationTokenRef>>(),
        Layout::new::<bool>(),
    ])?;
    let processed = foreign_fields([cancellable, Layout::new::<ScanLogReplayProcessor>()])?;
    let filtered = foreign_fields([processed, Layout::new::<()>()])?;
    let outer = optional(filtered)?; // Option<I>::IntoIter's Item<I>.
    let flattened = foreign_fields([optional(outer)?, optional(filtered)?, optional(filtered)?])?;
    let completed = foreign_fields([
        Layout::new::<Arc<()>>(),
        Layout::new::<MetricId>(),
        Layout::new::<bool>(),
        Layout::new::<Option<Arc<str>>>(),
        Layout::new::<Instant>(),
    ])?;
    foreign_fields([flattened, optional(completed)?])
}

// ScanMetrics is private: scan/metrics.rs:13--36 inventories precisely nine
// AtomicU64 counters and one AtomicUsize. There is no dynamic metric map.
fn metrics_layout() -> R<Layout> {
    foreign_fields([
        Layout::new::<[AtomicU64; 9]>(),
        Layout::new::<AtomicUsize>(),
    ])
}

// Public canonical schema supplies every nested type; no new schema is built.
// RESTORED_ADD_SCHEMA rearranges its ten Add fields under one "add" field
// (scan/mod.rs:600--614). Count its own 1/10-field IndexMaps and two StructType
// Boxes explicitly; canonical root's 6-field map is not a substitute for 10.
fn restored_type_clone() -> R<usize> {
    let canonical = delta_kernel::scan::scan_row_schema();
    let constants = canonical
        .field("fileConstantValues")
        .ok_or(NativeLayoutError::Profile)?
        .data_type();
    let delta_kernel::schema::DataType::Struct(constants) = constants else {
        return Err(NativeLayoutError::Profile);
    };
    let mut dynamic = 0;
    for name in [
        "path",
        "size",
        "modificationTime",
        "stats",
        "deletionVector",
    ] {
        let field = canonical.field(name).ok_or(NativeLayoutError::Profile)?;
        dynamic = sum([
            dynamic,
            mul(2, field.name().len())?,
            type_clone(field.data_type())?,
        ])?;
    }
    for field in constants.fields() {
        dynamic = sum([
            dynamic,
            mul(2, field.name().len())?,
            type_clone(field.data_type())?,
        ])?;
    }
    sum([
        mul(2, size_of::<StructType>())?,
        index_map::<String, StructField>(1)?,
        index_map::<String, StructField>(10)?,
        dynamic,
        2 * 3,
        2 * 6,
    ])
}

// Fixed source paths of get_add_transform_expr in the NoStats/no-parsed-partition
// branch (scan/log_replay.rs:852--863). Each invocation creates nine fresh
// Column Arcs, one Null literal Arc, two Struct Arcs, and Vecs of six/five Arcs.
const ADD_COLUMNS: [&[&str]; 9] = [
    &["add", "path"],
    &["add", "size"],
    &["add", "modificationTime"],
    &["add", "deletionVector"],
    &["add", "partitionValues"],
    &["add", "baseRowId"],
    &["add", "defaultRowCommitVersion"],
    &["add", "tags"],
    &["add", "clusteringProvider"],
];
const GETTER_COLUMNS: [&[&str]; 7] = [
    &["add", "path"],
    &["add", "partitionValues"],
    &["add", "size"],
    &["add", "deletionVector", "storageType"],
    &["add", "deletionVector", "pathOrInlineDv"],
    &["add", "deletionVector", "offset"],
    &["add", "baseRowId"],
];
fn column_storage(parts: &[&str]) -> R<(usize, usize)> {
    let bytes = parts.iter().try_fold(0, |n, part| add(n, part.len()))?;
    Ok((vec_peak::<String>(0, parts.len())?, bytes))
}
fn add_transform_columns() -> R<(usize, usize)> {
    ADD_COLUMNS.iter().try_fold((0, 0), |(v, s), path| {
        let (new_v, new_s) = column_storage(path)?;
        Ok((add(v, new_v)?, add(s, new_s)?))
    })
}

// ArrowEngineData::visit_rows uses HashMap::with_capacity(7*2), seven leaf
// ColumnNames and their parents (nine unique keys), plus Vec<getter> capacity7.
// Every parent() and parent.clone() allocation is counted, even occupied-entry
// probes whose candidate key is immediately dropped. GetData::HasGetter is a
// fat reference; Parent/AwaitingGetter/HasGetter form the full private enum.
fn getter_components() -> R<(usize, usize, usize)> {
    let state = foreign_variants([
        Layout::new::<()>(),
        Layout::new::<&delta_kernel::schema::DataType>(),
        Layout::new::<&dyn GetData<'static>>(),
    ])?;
    let pair = foreign_fields([Layout::new::<ColumnName>(), state])?;
    let table = hash_bytes(14, pair.size(), pair.align())?;
    let mut vectors = vec_peak::<&dyn GetData<'static>>(7, 7)?;
    let mut strings = 0;
    for path in GETTER_COLUMNS {
        let (v, s) = column_storage(path)?;
        vectors = add(vectors, v)?;
        strings = add(strings, s)?;
        for length in 1..path.len() {
            let (v, s) = column_storage(&path[..length])?;
            vectors = add(vectors, mul(2, v)?)?;
            strings = add(strings, mul(2, s)?)?;
        }
    }
    // extract_columns traverses restored Add (root+10 children+5 DV children).
    // Its depth<=3 path Vec is reused; all 16 bounded literal name copies are
    // prepaid, even though at most three coexist. Its columns borrow payloads.
    vectors = add(vectors, vec_peak::<String>(0, 3)?)?;
    let canonical = delta_kernel::scan::scan_row_schema();
    let mut names = 3; // restored root "add".
    for field in canonical.fields() {
        if field.name() == "fileConstantValues" {
            let delta_kernel::schema::DataType::Struct(inner) = field.data_type() else {
                return Err(NativeLayoutError::Profile);
            };
            for nested in inner.fields() {
                names = add(names, nested.name().len())?;
            }
        } else {
            names = add(names, field.name().len())?;
            if let delta_kernel::schema::DataType::Struct(inner) = field.data_type() {
                for nested in inner.fields() {
                    names = add(names, nested.name().len())?;
                }
            }
        }
    }
    strings = add(strings, names)?;
    Ok((table, vectors, strings))
}

// StructPatchNode/FieldPatchNode are private, but all of their variants are
// enumerated at struct_patch.rs:192--237. A selected partition can only create
// Keep+insert_after or prepend: no nested/replace/drop branch is executed. The
// enum nevertheless reserves the source's full inline variant/tag upper.
fn patch_builder_pair() -> R<Layout> {
    let op = foreign_variants([
        Layout::new::<()>(),
        Layout::new::<bool>(),
        Layout::new::<ExpressionRef>(),
        Layout::new::<Box<()>>(),
    ])?;
    let node = foreign_fields([op, Layout::new::<Vec<ExpressionRef>>()])?;
    foreign_fields([Layout::new::<String>(), node])
}

fn read_profile(input: &ReconciledInputLayout) -> R<()> {
    input.validate()?;
    if align_of::<ColumnName>() > 8
        || input.partition_columns > 1
        || input.field_name_bytes > mul(input.fields, 64)?
        || input.partition_entries > input.active_adds
        || input.partition_key_bytes > mul(input.partition_entries, 64)?
        || input.partition_value_bytes > mul(input.partition_entries, 64)?
    {
        return Err(NativeLayoutError::Profile);
    }
    Ok(())
}
pub(super) fn components(input: &ReconciledInputLayout) -> R<ForeignComponents> {
    read_profile(input)?;
    // Preserve the old public component's narrower alignment gate.
    if align_of::<Expression>() > 8 {
        return Err(NativeLayoutError::Profile);
    }
    source_components(input)
}
// Native metadata values are counted from the admitted original UTF-8 bodies,
// independently of field/partition-name bounds. The legacy64B value profile
// above remains unchanged. Raw-map materialization and parsed String Scalar
// already use2*(key_bytes+value_bytes) in source_components; neither assumes
// value64. The later ScanFile visitor owns its separate raw map below.
fn native_read_profile(input: &ReconciledInputLayout) -> R<()> {
    input.validate()?;
    if align_of::<ColumnName>() > 8
        || input.partition_columns > 1
        || input.field_name_bytes > mul(input.fields, 64)?
        || input.partition_entries != mul(input.active_adds, input.partition_columns)?
        || input.partition_key_bytes > mul(input.partition_entries, 64)?
        || input.partition_value_bytes > input.source_string_bytes
    {
        return Err(NativeLayoutError::Profile);
    }
    Ok(())
}
// scan/state.rs:213 -> MapItem::materialize (engine_data.rs:205--213)
// creates another HashMap/key/value copy after transform parsing. It is not
// a row transform or the DF partition-statistics scalar family.
pub(super) fn scan_file_partition_map(input: &ReconciledInputLayout) -> R<usize> {
    sum([
        // ScanFile visits each original row separately: even one entry
        // requests its own minimum HashMap body for every file.
        mul(
            input.active_adds,
            h::<(String, String)>(input.partition_columns)?,
        )?,
        input.partition_key_bytes,
        input.partition_value_bytes,
    ])
}

/// The same source field/variant inventory on the separately qualified native
/// Scalar16/Expression16 profile. This does not relax the older/global gate.
pub(super) fn native_components(input: &ReconciledInputLayout) -> R<ForeignComponents> {
    native_components_for(input, 64)
}
pub(super) fn checkpoint_components(
    input: &ReconciledInputLayout,
    recipe: super::CheckpointRecipeLayout,
) -> R<ForeignComponents> {
    recipe.validate(*input)?;
    native_components_for(input, 128)
}
fn native_components_for(
    input: &ReconciledInputLayout,
    recipe_limit: usize,
) -> R<ForeignComponents> {
    native_read_profile(input)?;
    if !cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) || align_of::<Expression>() != 16
        || align_of::<Scalar>() != 16
        || !(1..=16).contains(&input.fields)
        || input.active_adds > 16
        || !(1..=recipe_limit).contains(&input.recipe_members)
        || input.schema_json_bytes > 8192
    {
        return Err(NativeLayoutError::Profile);
    }
    // foreign_fields rounds every complete field to its actual maximum
    // alignment; foreign_variants adds the source tag and rounds again. Public
    // Scalar-containing Expression Arc/tuple Layouts already retain align16.
    source_components(input)
}
fn source_components(input: &ReconciledInputLayout) -> R<ForeignComponents> {
    let a = input.active_adds;
    let f = input.fields;
    let p = input.partition_columns;
    let canonical = delta_kernel::scan::scan_row_schema();
    let (columns, column_strings) = add_transform_columns()?;
    let (getter_map, getter_vectors, getter_strings) = getter_components()?;

    // StateInfo physically maps one full flat read schema. No predicate and
    // StatsOptions::none route build_data_skipping_schemas to (_,_)=>None at
    // state_info.rs:218--219, and default raw partition output leaves its parsed
    // partition schema None. Therefore the ACTUAL dedup constructor hint is512,
    // not4096. physical_stats_columns is still built and remains paid below.
    let schema_payload = sum([
        arc_bytes::<StructType>()?,
        schema_unit(f, input.field_name_bytes)?,
        restored_type_clone()?,
        mul(2, add(size_of::<StructType>(), struct_clone(&canonical)?)?)?,
    ])?;
    // StateInfo reserves F slots even when the selected transform Vec stays
    // empty. At most one MetadataDerivedColumn owns a predecessor String.
    let transform_spec_arc_and_vec = add(
        mul(f, field_transform_layout()?.size())?,
        if p == 0 { 0 } else { arc_bytes::<Vec<()>>()? },
    )?;
    let expression_payload = sum([
        mul(24, arc_bytes::<Expression>()?)?,
        mul(
            2,
            sum([
                vec_peak::<ExpressionRef>(0, 6)?,
                vec_peak::<ExpressionRef>(0, 5)?,
                columns,
            ])?,
        )?,
        // Each selected file: one literal Scalar Arc + one final StructPatch
        // Arc. Source values move from metadata_values into the literal.
        mul(mul(2, mul(a, p)?)?, arc_bytes::<Expression>()?)?,
    ])?;

    // physical_stats_columns_set: flat default <=F paths, one-component path
    // Vecs plus traversal path/result Vec; no configured/required/requested trie.
    let stats_vectors = sum([
        vec_peak::<ColumnName>(0, f)?,
        mul(f, vec_peak::<String>(0, 1)?)?,
        vec_peak::<String>(0, 1)?,
    ])?;
    let patch_vectors = mul(mul(a, p)?, mul(4, vec_peak::<ExpressionRef>(0, 1)?)?)?;
    let maps_per_file = sum([
        h::<(String, String)>(p)?,
        growing_hash::<(usize, (String, Scalar))>(p)?,
        growing_table(p, patch_builder_pair()?)?,
        h::<(String, ExpressionFieldPatch)>(p)?,
    ])?;
    let map_payload = sum([
        growing_hash::<ColumnName>(f)?,
        getter_map,
        mul(a, maps_per_file)?,
    ])?;
    let string_payload = sum([
        mul(2, column_strings)?,
        getter_strings,
        // make_physical/last_physical_field and stats traversal/owned path
        // copies, plus one transform predecessor per construction.
        mul(4, input.field_name_bytes)?,
        mul(p, 64)?,
        // raw materialized partition map, parsed metadata name/value, and two
        // anchor-key copies (builder+final patch). Null/empty copies use less.
        mul(
            2,
            add(input.partition_key_bytes, input.partition_value_bytes)?,
        )?,
        mul(mul(a, p)?, 2 * 64)?,
        // Checkpoint-like seed does not retain keys in the dedup set, but each
        // FileActionKey::new still owns the currently visited encoded path.
        mul(3, input.path_bytes)?,
    ])?;
    let row_metadata_payload = sum([
        vec_peak::<bool>(0, a)?,
        mul(a, size_of::<u64>())?,
        vec_peak::<Option<ExpressionRef>>(0, if p == 0 { 0 } else { a })?,
        stats_vectors,
        patch_vectors,
        getter_vectors,
    ])?;
    Ok(ForeignComponents {
        kernel_scan_arc: arc_bytes::<delta_kernel::scan::Scan>()?,
        opaque_iterator_box: same_version_iterator_layout()?.size(),
        state_info_arc: arc_layout(state_info_layout()?)?,
        transform_spec_arc_and_vec,
        evaluator_arcs: mul(3, arc_bytes::<DefaultExpressionEvaluator>()?)?,
        metrics_arc: arc_layout(metrics_layout()?)?,
        schema_payload,
        expression_payload,
        map_payload,
        string_payload,
        row_metadata_payload,
        dedup_table: h::<FileActionKey>(512)?,
    })
}
