//! Requested-layout upper envelope for the FIRST flat direct-scalar cohort.
//! Each count names an exact source ownership path; this is not a byte ratio.
use super::flat_family::{Scalar, ValidatedFlat};
use super::requested_layouts::{Overflow, arc_layout, hash_map_bound, vec_bound};
use crate::OcfInspection;
use arrow_array::{
    BinaryArray, BooleanArray, Float32Array, Float64Array, Int32Array, Int64Array, NullArray,
    StringArray,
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
pub(crate) struct Costs {
    pub serde: usize,
    pub codec_and_arrow_schema: usize,
    pub decoder_slots: usize,
    pub header: usize,
    pub block_overlap: usize,
    pub all_output_and_refresh: usize,
    pub control: usize,
    pub errors: usize,
    pub total: usize,
}
// Fixed-source struct UPPERS, not only observed private size_of. Alignment is8
// in this64-bit cohort. Schema=max(enum payload192)+tag8; typedField=name16+
// doc24+Schema200+actualOptionValue+aliases24 =264+actualOptionValue.
// AvroDataType=nullability8+HashMap48+Codec48+OptionResolution96=200;
// AvroField=String24+200=224. Decoder<=Union256+tag8=264 (see audit).
const SCHEMA: usize = 200;
const AVRO_FIELD: usize = 224;
const DECODER: usize = 264;
pub(crate) const ROWS: usize = 4096;
pub(crate) const BATCH: usize = 64;
pub(crate) fn calculate<E>(input: &OcfInspection, flat: &ValidatedFlat) -> Result<Costs, Overflow> {
    let r = flat.stats;
    if !cfg!(all(target_os = "macos", target_arch = "aarch64"))
        || size_of::<usize>() != 8
        || size_of::<serde_json::Value>() > 80
        || size_of::<arrow_schema::Field>() > 112
        || size_of::<arrow_schema::DataType>() > 24
    {
        return Err(Overflow);
    }
    let content = sum(&[
        mul(mul(r.container_items, 6)?, 64)?,
        mul(r.string_decoded_bytes, 3)?,
        mul(r.strings, 8)?,
    ])?;
    // serde1.0.229 Schema outer Content + tagged/consumed Content per active
    // schema ancestor, plus one sequential TypeName retry (no4^depth).
    let serde_content = mul(content, add(mul(add(r.depth, 1)?, 2)?, 1)?)?;
    // Record/Attributes flatten buffers: two vectors per active ancestor,
    // slots Option<(Content,Content)><=72. Empty/failed alternatives sequential.
    let flatten = mul(
        mul(mul(r.container_items, 6)?, 72)?,
        mul(add(r.depth, 1)?, 2)?,
    )?;
    let typed_field = add(264, size_of::<Option<serde_json::Value>>())?;
    let typed = sum(&[
        vec_bound(0, flat.len, typed_field)?.old_plus_new_peak_bytes,
        mul(flat.len, vec_bound(0, 2, SCHEMA)?.old_plus_new_peak_bytes)?,
        // Value defaults are only inline null/zero; this conservative Value
        // tree category also covers failed sequential enum alternatives.
        mul(mul(r.container_items, 6)?, size_of::<serde_json::Value>())?,
        mul(add(r.container_items, 1)?, 752)?,
        mul(r.string_decoded_bytes, 4)?,
    ])?;
    let serde = sum(&[serde_content, flatten, typed])?;
    let names = r.string_decoded_bytes;
    // One root Codec Struct Arc slice (child clones SHARE it), conversion Vec
    // overlap, one named-root resolver entry and root metadata original+clone.
    // Direct primitive fields have no attributes; Arrow field conversion runs
    // once per field (flat), and Schema retains only those fields.
    let codec_and_arrow_schema = sum(&[
        vec_bound(0, flat.len, AVRO_FIELD)?.old_plus_new_peak_bytes,
        add(16, mul(flat.len, AVRO_FIELD)?)?,
        hash_map_bound(1, 232, 8)?.old_plus_new_peak_bytes,
        mul(hash_map_bound(2, 48, 8)?.old_plus_new_peak_bytes, 2)?,
        mul(names, 4)?, // field names +root/namespace owned strings+resolver key
        // Vec<Field> +Arc<Field> +Vec<FieldRef> +Arc<[FieldRef]> overlap.
        add(
            mul(
                flat.len,
                add(mul(size_of::<arrow_schema::Field>(), 2)?, 32)?,
            )?,
            16,
        )?,
        add(16, size_of::<arrow_schema::Schema>())?,
        // Generated keys avro.name/avro.namespace, plus resolver dotted key.
        add(128, names)?,
    ])?;
    let decoder_slots = sum(&[
        mul(flat.len, DECODER)?, // Vec<Decoder>
        mul(flat.len, 88)?,      // Vec<Option<AvroLiteral>>: literal<=80 +option tag<=8
        mul(
            flat.fields[..flat.len]
                .iter()
                .filter(|f| f.nullable)
                .count(),
            DECODER,
        )?, // boxed child
        vec_bound(0, 32, size_of::<u32>())?.old_plus_new_peak_bytes, // ensure_row_schema stack
    ])?;
    let h = input
        .metadata
        .iter()
        .try_fold(0, |n, m| add(n, add(m.key.len(), m.value.len())?))?;
    let header = sum(&[
        input.header_data.len(),
        8192,                                        // replay exactVec +BufReader
        vec_bound(0, h, 1)?.old_plus_new_peak_bytes, // Arrow Header meta_buf
        vec_bound(0, mul(input.metadata.len(), 2)?, size_of::<usize>())?.old_plus_new_peak_bytes,
    ])?;
    let stored = input
        .blocks
        .iter()
        .map(|b| b.stored_bytes as usize)
        .max()
        .unwrap_or(0);
    // Old Reader block<=2S; next BlockDecoder reserve can hold old+new<=3S,
    // plus transferred Vec<=S at replacement. Null codec never decompresses.
    let block_overlap = mul(stored, 6)?;
    let rows = usize::try_from(input.total_rows).map_err(|_| Overflow)?;
    let batches = rows.div_ceil(BATCH);
    let mut base = 0;
    let mut controls = 0;
    for field in &flat.fields[..flat.len] {
        base = add(
            base,
            add(field.scalar.base(), if field.nullable { 128 } else { 0 })?,
        )?;
        let array = match field.scalar {
            Scalar::Null => size_of::<NullArray>(),
            Scalar::Boolean => size_of::<BooleanArray>(),
            Scalar::Int => size_of::<Int32Array>(),
            Scalar::Long => size_of::<Int64Array>(),
            Scalar::Float => size_of::<Float32Array>(),
            Scalar::Double => size_of::<Float64Array>(),
            Scalar::String => size_of::<StringArray>(),
            Scalar::Bytes => size_of::<BinaryArray>(),
        };
        let buffers = match field.scalar {
            Scalar::Null => 0,
            Scalar::String | Scalar::Bytes => 2,
            _ => 1,
        } + usize::from(field.nullable);
        // ArrowBuffer60.2 no-pool: Arc<Bytes{ptr8,len8,Deallocation24}>=56.
        controls = add(controls, add(add(array, 16)?, mul(buffers, 56)?)?)?;
    }
    // The token covers ALL emitted storage even if visitor retains aliases.
    // Primitive/offset vectors never grow: BATCH64<=initial1024. A single
    // string-byte Vec may grow; all copied bytes across ALL batches<=exact
    // null-codec source bytes. RawVec retained+realloc peak<=3*that total.
    let all_output_and_refresh = sum(&[
        mul(add(batches, 1)?, base)?, // every old output plus current refresh base
        mul(input.file_size as usize, 3)?, // aggregate byte-vector realloc
        mul(
            batches,
            add(
                controls,
                vec_bound(0, flat.len, size_of::<Arc<dyn arrow_array::Array>>())?
                    .old_plus_new_peak_bytes,
            )?,
        )?,
    ])?;
    // First typed-error slot+observed position+F mutex in shared read_batches+
    // decode-checkpoint Arc closure (captures one Arc). All BEFORE creation.
    let control = sum(&[
        arc_layout(
            size_of::<Mutex<Option<E>>>(),
            align_of::<Mutex<Option<E>>>(),
        )?,
        arc_layout(size_of::<AtomicU64>(), align_of::<AtomicU64>())?,
        arc_layout(
            size_of::<Mutex<(super::admission::OwnedCheck<E>, Arc<Mutex<Option<E>>>)>>(),
            align_of::<usize>(),
        )?,
        arc_layout(size_of::<Arc<()>>(), align_of::<usize>())?,
        // Exact Rust1.98.1 macOS pthread path: each Mutex's first lock
        // initializes OnceBox<pal::Mutex>. repr(C) pthread_mutex_t is64B.
        // Slot Mutex and read_batches F Mutex each request one native Box.
        // Synchronous first-use excludes duplicate race initializers.
        2 * 64,
    ])?;
    // Flat path errors format only bounded schema/debug operands, value UTF8
    // positions and integer counts. Cover dependency String, ArrowError->String
    // bridge, and String realloc overlap as separate simultaneous owners.
    let text = sum(&[mul(input.writer_schema.len(), 6)?, mul(flat.len, 128)?, 512])?;
    let errors = mul(vec_bound(256, text, 1)?.old_plus_new_peak_bytes, 3)?;
    let total = sum(&[
        serde,
        codec_and_arrow_schema,
        decoder_slots,
        header,
        block_overlap,
        all_output_and_refresh,
        control,
        errors,
    ])?;
    Ok(Costs {
        serde,
        codec_and_arrow_schema,
        decoder_slots,
        header,
        block_overlap,
        all_output_and_refresh,
        control,
        errors,
        total,
    })
}
