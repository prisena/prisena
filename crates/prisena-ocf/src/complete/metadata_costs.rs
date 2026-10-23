//! Prior requested-Layout envelope for acyclic nullable nested metadata.
//! Same exact source/toolchain/allowed feature cohort as the scalar proof.
use super::constructor_counts::constructor_counts;
use super::metadata_family::ValidatedMetadata;
use super::requested_layouts::{Overflow, arc_layout, hash_map_bound, vec_bound};
use crate::OcfInspection;
use arrow_array::{
    ArrayRef, BinaryArray, BooleanArray, Decimal128Array, Decimal256Array, FixedSizeBinaryArray,
    Float32Array, Float64Array, Int32Array, Int64Array, ListArray, MapArray, NullArray,
    StringArray, StructArray,
};
use std::mem::{align_of, size_of};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
fn add(a: usize, b: usize) -> Result<usize, Overflow> {
    a.checked_add(b).ok_or(Overflow)
}
fn mul(a: usize, b: usize) -> Result<usize, Overflow> {
    a.checked_mul(b).ok_or(Overflow)
}
fn sum(xs: &[usize]) -> Result<usize, Overflow> {
    xs.iter().try_fold(0, |a, &b| add(a, b))
}
#[derive(Clone, Copy, Debug)]
pub struct Costs {
    pub serde: usize,
    pub codec: usize,
    pub arrow_schema: usize,
    pub decoders: usize,
    pub initial_and_refresh: usize,
    pub all_batch_growth: usize,
    pub all_output_controls: usize,
    pub header_and_blocks: usize,
    pub control: usize,
    pub errors: usize,
    pub total: usize,
}
pub(crate) const BATCH: usize = 64;
pub(crate) const BATCH_BYTES: usize = 2 * 1024 * 1024;
pub(crate) fn calculate<E>(
    input: &OcfInspection,
    family: &ValidatedMetadata,
) -> Result<Costs, Overflow> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64"))
        || size_of::<serde_json::Value>() > 80
        || size_of::<arrow_schema::Field>() > 112
        || size_of::<arrow_schema::DataType>() > 24
    {
        return Err(Overflow);
    }
    let raw = family.stats;
    let counts = constructor_counts(input).map_err(|_| Overflow)?;
    let typed_field = add(264, size_of::<Option<serde_json::Value>>())?;
    let content = sum(&[
        mul(mul(raw.container_items, 6)?, 64)?,
        mul(raw.string_decoded_bytes, 3)?,
        mul(raw.strings, 8)?,
    ])?;
    // Two Content subtree representations per active Schema ancestor plus one
    // current sequential TypeName retry; no simultaneous four-variant product.
    let ancestors = add(mul(add(raw.depth, 1)?, 2)?, 1)?;
    let flatten = mul(
        mul(mul(raw.container_items, 6)?, 72)?,
        mul(add(raw.depth, 1)?, 2)?,
    )?;
    let attribute_hash_per_entry = add(mul(add(16, size_of::<serde_json::Value>())?, 4)?, 12)?;
    let serde = sum(&[
        mul(content, ancestors)?,
        flatten,
        // Record Field and union Schema-vector forests use at most six slots
        // per raw syntax node including minimum-capacity/realloc overlap.
        mul(mul(raw.nodes, 6)?, typed_field)?,
        mul(add(raw.container_items, 1)?, 752)?,
        mul(raw.container_items, attribute_hash_per_entry)?,
        mul(raw.string_decoded_bytes, 4)?,
    ])?;
    let codec_nodes = sum(&[
        counts.expanded.nodes,
        counts.resolver_clones_upper.nodes,
        counts.reference_clones_upper.nodes,
    ])?;
    let codec_fields = sum(&[
        counts.expanded.record_fields,
        counts.resolver_clones_upper.record_fields,
        counts.reference_clones_upper.record_fields,
    ])?;
    let strings = sum(&[
        counts.expanded.metadata_strings,
        counts.resolver_clones_upper.metadata_strings,
        counts.reference_clones_upper.metadata_strings,
    ])?;
    let tables = sum(&[
        counts.expanded.metadata_tables,
        counts.resolver_clones_upper.metadata_tables,
        counts.reference_clones_upper.metadata_tables,
    ])?;
    // AvroDataType<=200, AvroField<=224 source-derived headers. Struct's Arc
    // clone SHARES children; expanding all clone subtrees here overcounts them.
    // Result collection Vec min4, shrink/Arc-slice conversion coexistence is a
    // separate six-slots-per-field forest allowance, not merely224*final len.
    let codec = sum(&[
        mul(codec_nodes, add(200, 16)?)?,
        mul(codec_fields, mul(224, 6)?)?,
        strings,
        tables,
        hash_map_bound(counts.source_named_definitions, 232, 8)?.old_plus_new_peak_bytes,
        // Original +cloned enum/union storage is not used by nullable-only
        // family. Still retain these source inventory quantities as overbounds
        // on scalar attributes named symbols /conversion containers.
        mul(counts.expanded.enum_symbols, 48)?,
        counts.expanded.enum_bytes,
        mul(counts.expanded.union_branches, add(200, 16)?)?,
    ])?;
    let walk = counts.arrow_field_walks_upper;
    let arrow_schema = sum(&[
        mul(
            walk.arrow_fields,
            add(mul(size_of::<arrow_schema::Field>(), 2)?, 32)?,
        )?,
        mul(walk.nodes, 32)?,
        walk.metadata_strings,
        walk.metadata_tables,
        add(16, size_of::<arrow_schema::Schema>())?,
    ])?;
    let decoders = sum(&[
        mul(counts.expanded.nodes, 264)?,
        // Literal enum<=80 plus one optional discriminant <=8; writer-only
        // path never injects reader-schema defaults but allocates None slots.
        mul(counts.expanded.record_fields, 88)?,
        vec_bound(0, 32, size_of::<u32>())?.old_plus_new_peak_bytes,
    ])?;
    let batches = usize::try_from(input.total_rows)
        .map_err(|_| Overflow)?
        .div_ceil(BATCH);
    let initial_and_refresh = mul(add(batches, 1)?, family.initial_buffers)?;
    // Before EVERY append/padding/copy, the selected cursor claims64B/value
    // plus actual copied/padded bytes. Allowed primitive/decimal<=32B, offsets
    //<=8B and bitmaps<=1B/value. Sum of all growing logical buffers in one batch
    // <=BATCH_BYTES; RawVec capacity<=2*logical (+initial base above), plus ONE
    // active realloc old/new<=another logical. Retain ALL module batches.
    let all_batch_growth = mul(add(mul(batches, 2)?, 1)?, BATCH_BYTES)?;
    let largest_array = [
        size_of::<NullArray>(),
        size_of::<BooleanArray>(),
        size_of::<Int32Array>(),
        size_of::<Int64Array>(),
        size_of::<Float32Array>(),
        size_of::<Float64Array>(),
        size_of::<StringArray>(),
        size_of::<BinaryArray>(),
        size_of::<FixedSizeBinaryArray>(),
        size_of::<Decimal128Array>(),
        size_of::<Decimal256Array>(),
        size_of::<StructArray>(),
        size_of::<ListArray>(),
        size_of::<MapArray>(),
    ]
    .into_iter()
    .max()
    .unwrap_or(0);
    let arrays = add(family.expanded_nodes, mul(family.map_nodes, 2)?)?;
    let array_controls = mul(arrays, sum(&[largest_array, 16, 4 * 56, 16])?)?;
    let column_vectors = mul(
        mul(add(family.record_fields, mul(family.map_nodes, 2)?)?, 6)?,
        size_of::<ArrayRef>(),
    )?;
    let all_output_controls = mul(batches, add(array_controls, column_vectors)?)?;
    let meta = input
        .metadata
        .iter()
        .try_fold(0, |n, m| add(n, add(m.key.len(), m.value.len())?))?;
    let largest_block = input
        .blocks
        .iter()
        .map(|b| b.stored_bytes as usize)
        .max()
        .unwrap_or(0);
    // Deflate second decode has old decoded<=M, new Vec realloc old+new<=2M,
    // read wrapper's exact32KiB input staging, and a fresh native State/window.
    // Existing6*C overbounds stored accumulation/current input owners. All are
    // reserved BEFORE ReaderBuilder; prepass state was dropped before this.
    let deflate = if input.compression == "deflate" {
        #[cfg(feature = "complete-native-deflate")]
        {
            sum(&[
                3 * 1024 * 1024,
                32768,
                super::deflate_prepass::NATIVE_STATE_BYTES,
            ])?
        }
        #[cfg(not(feature = "complete-native-deflate"))]
        {
            return Err(Overflow);
        }
    } else {
        0
    };
    let header_and_blocks = sum(&[
        deflate,
        input.header_data.len(),
        8192,
        vec_bound(0, meta, 1)?.old_plus_new_peak_bytes,
        vec_bound(0, mul(input.metadata.len(), 2)?, 8)?.old_plus_new_peak_bytes,
        mul(largest_block, 6)?,
    ])?;
    let control = sum(&[
        arc_layout(
            size_of::<Mutex<Option<E>>>(),
            align_of::<Mutex<Option<E>>>(),
        )?,
        arc_layout(size_of::<AtomicU64>(), align_of::<AtomicU64>())?,
        arc_layout(
            size_of::<Mutex<(super::admission::OwnedCheck<E>, Arc<Mutex<Option<E>>>)>>(),
            8,
        )?,
        arc_layout(size_of::<Arc<()>>(), 8)?,
        128,
    ])?;
    // Explicit bounded schema debug expansion plus value/Fixed error operands;
    // three simultaneously owned error/bridge String growth envelopes.
    let text = sum(&[
        mul(mul(input.writer_schema.len(), family.expanded_nodes)?, 6)?,
        64 * 1024,
        1024,
    ])?;
    let errors = mul(vec_bound(256, text, 1)?.old_plus_new_peak_bytes, 3)?;
    let total = sum(&[
        serde,
        codec,
        arrow_schema,
        decoders,
        initial_and_refresh,
        all_batch_growth,
        all_output_controls,
        header_and_blocks,
        control,
        errors,
    ])?;
    Ok(Costs {
        serde,
        codec,
        arrow_schema,
        decoders,
        initial_and_refresh,
        all_batch_growth,
        all_output_controls,
        header_and_blocks,
        control,
        errors,
        total,
    })
}
