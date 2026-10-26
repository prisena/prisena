//! NEW buffers of the ORIGINAL flat Add(None)/Promote kernels, before they run.
//! No converter/decoder/array is constructed here. This is a per-actual-batch W
//! subtotal; existing task/schema/operation/columns/receipt/forwarding fees stay
//! independent and on the same original owner.
use super::transform_quote::{Refusal, buffer_control_bytes};
use crate::official_quote::layout_math as m;
use arrow_array::{BooleanArray, Float64Array, Int32Array, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Schema};
use datafusion::arrow::buffer::Buffer;
use std::alloc::Layout;

fn math<T>(r: Result<T, m::Overflow>) -> Result<T, Refusal> {
    r.map_err(|_| Refusal::Arithmetic)
}
fn add(a: usize, b: usize) -> Result<usize, Refusal> {
    math(m::add(a, b))
}
fn mul(a: usize, b: usize) -> Result<usize, Refusal> {
    math(m::mul(a, b))
}
fn bits(rows: usize) -> Result<usize, Refusal> {
    Ok(add(rows, 7)? / 8)
}
fn buffer(payload: usize) -> Result<usize, Refusal> {
    // MutableBuffer::into_buffer -> Bytes(Standard(Layout)) -> Arc<Bytes>,
    // including payload0. Reuse the existing same-source NO-pool upper Layout.
    add(payload, buffer_control_bytes()?)
}
fn typed_arc(t: Layout) -> Result<usize, Refusal> {
    math(m::arc(t))
}
/// ArrowData59.3 ArrayData::new_null uses from_len_zeroed (EXACT payload size,
/// alignment64; it is NOT MutableBuffer::with_capacity's64-size rounding).
/// It builds an actual Vec<Buffer> (1 scalar/bool,2 UTF8), no child allocations,
/// a fresh null bitmap, then make_array wraps the actual typed scalar in Arc.
pub(crate) fn null_column_bytes(ty: &DataType, rows: usize) -> Result<usize, Refusal> {
    let (array, data, controls) = match ty {
        DataType::Boolean => (Layout::new::<BooleanArray>(), bits(rows)?, 1),
        DataType::Int32 => (Layout::new::<Int32Array>(), mul(rows, 4)?, 1),
        DataType::Int64 => (Layout::new::<Int64Array>(), mul(rows, 8)?, 1),
        DataType::Float64 => (Layout::new::<Float64Array>(), mul(rows, 8)?, 1),
        DataType::Utf8 => (Layout::new::<StringArray>(), mul(add(rows, 1)?, 4)?, 2),
        _ => return Err(Refusal::ScalarProfile),
    };
    let mut q = add(typed_arc(array)?, buffer(data)?)?;
    // Literal vec![Buffer;1/2] is a distinct exact backing request, not another
    // raw-values buffer or an ArrayData heap owner (the builder itself is stack).
    q = add(
        q,
        Layout::array::<Buffer>(controls)
            .map_err(|_| Refusal::Arithmetic)?
            .size(),
    )?;
    q = add(q, buffer(bits(rows)?)?)?;
    if controls == 2 {
        q = add(q, buffer(0)?)?;
    } // UTF8 empty values still Bytes Arc
    Ok(q)
}
/// cast_numeric_arrays(default safe) -> PrimitiveArray::unary_opt ALWAYS
/// creates a fresh BooleanBufferBuilder and BufferBuilder<i64>, even for this
/// lossless Int32->Int64 case. MutableBuffer::new rounds each to64B; both finish
/// into new Bytes Arcs, then the returned Int64Array is wrapped by cast in Arc.
pub(crate) fn promote_int32_bytes(rows: usize) -> Result<usize, Refusal> {
    add(
        typed_arc(Layout::new::<Int64Array>())?,
        add(
            buffer(math(m::align(bits(rows)?, 64))?)?,
            buffer(math(m::align(mul(rows, 8)?, 64))?)?,
        )?,
    )
}
/// Pure invoice based on the actual physical batch and selected-schema IDs.
/// before_task already checked descriptors/IDs/types and forbids unsupported
/// defaults/deletes/evolution. This function repeats no semantic transformation.
#[cfg(test)]
pub(crate) fn batch_bytes(expected: &Schema, input: &RecordBatch) -> Result<usize, Refusal> {
    batch_bytes_with_identity(
        expected,
        input,
        &super::partition_source::Materializers::default(),
    )
}
pub(super) fn batch_bytes_with_identity(
    expected: &Schema,
    input: &RecordBatch,
    identity: &super::partition_source::Materializers,
) -> Result<usize, Refusal> {
    let key = datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY;
    let schema = input.schema_ref();
    let mut q = 0;
    for (target_index, target) in expected.fields().iter().enumerate() {
        let id = target
            .metadata()
            .get(key)
            .and_then(|id| id.parse::<i32>().ok())
            .filter(|id| super::projection_source::canonical_id(target.metadata().get(key), *id))
            .ok_or(Refusal::ScalarProfile)?;
        let physical = schema.fields().iter().position(|field| {
            super::projection_source::canonical_id(field.metadata().get(key), id)
        });
        let extra = match physical {
            // Invoice the real nonNULL constant on its separate source kernel
            // branch. Do not turn an absent required field into nullable.
            None if identity.fills(target_index) => 0,
            None if target.is_nullable() => {
                null_column_bytes(target.data_type(), input.num_rows())?
            }
            None => return Err(Refusal::ScalarProfile),
            Some(i) if schema.fields()[i].data_type() == target.data_type() => 0,
            Some(i)
                if schema.fields()[i].data_type() == &DataType::Int32
                    && target.data_type() == &DataType::Int64
                    && input.column(i).as_any().is::<Int32Array>() =>
            {
                promote_int32_bytes(input.num_rows())?
            }
            Some(_) => return Err(Refusal::ScalarProfile),
        };
        q = add(q, extra)?;
    }
    Ok(q)
}
