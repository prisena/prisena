//! Explicit flat output copies on one prior whole-Row-Group reservation.
//! Decoder/checked Page storage keeps the unchanged generic working admission.
use super::cursor::{add, arc_bytes};
use super::levels::Leaf;
use super::{PhysicalControl, PhysicalError};
use arrow_array::builder::{
    BinaryBuilder, BooleanBuilder, Float64Builder, Int32Builder, Int64Builder, StringBuilder,
};
use arrow_array::{
    Array, ArrayRef, BinaryArray, BooleanArray, Float64Array, Int32Array, Int64Array, RecordBatch,
    StringArray,
};
use arrow_schema::DataType;
use parquet::basic::Type;
use parquet::schema::types::SchemaDescriptor;
use std::alloc::Layout;
use std::any::Any;
use std::mem::size_of;
use std::sync::{Arc, Mutex};

type Result<T, E> = std::result::Result<T, PhysicalError<E>>;
fn mul<E>(left: u64, right: u64) -> Result<u64, E> {
    left.checked_mul(right)
        .ok_or(PhysicalError::Limit("flat-output-arithmetic"))
}

// Published arrow-buffer59.3 Bytes: pointer, length, Deallocation and optional
// pool Mutex. The enum upper includes its tag AND both variants' payloads.
// Both feature branches are covered without a private source/layout getter.
// These are explicit field upper bounds, not a scratch or allocator margin.
#[repr(C)]
struct BufferBodyUpper {
    _pointer: *const u8,
    _length: usize,
    _tag: usize,
    _standard: Layout,
    _custom: (Arc<dyn Any + Send + Sync>, usize),
    _pool: Mutex<Option<Box<dyn Any + Send + Sync>>>,
}
#[repr(C)]
struct BufferViewUpper {
    _data: Arc<()>,
    _pointer: *const u8,
    _length: usize,
}
fn buffer_control<E>() -> Result<u64, E> {
    // The selected macOS std Mutex backing box, even if a pool-enabled branch
    // initializes it. No reservation object or external pool operation is made.
    add(arc_bytes::<BufferBodyUpper, E>()?, 64)
}
fn array_control<E>(kind: Type) -> Result<u64, E> {
    let array = match kind {
        Type::BOOLEAN => arc_bytes::<BooleanArray, E>()?,
        Type::INT32 => arc_bytes::<Int32Array, E>()?,
        Type::INT64 => arc_bytes::<Int64Array, E>()?,
        Type::DOUBLE => arc_bytes::<Float64Array, E>()?,
        // Both actual concrete byte-array bodies have the same field Layout.
        Type::BYTE_ARRAY => arc_bytes::<StringArray, E>()?.max(arc_bytes::<BinaryArray, E>()?),
        _ => return Err(PhysicalError::Unsupported("flat-owned-scalar")),
    };
    // Value/offset/validity headers: three is a deliberate field count upper
    // for these six concrete types. ArrayDataBuilder.add_buffer's Vec starts
    // at std's four slots; it drains during finish, before the next array.
    let controls = add(array, mul(3, buffer_control()?)?)?;
    let controls = add(controls, (4 * size_of::<BufferViewUpper>()) as u64)?;
    // GenericByteBuilder::finish resets its moved offsets with one push into
    // an empty Vec<i32>, whose minimum nonzero capacity is exactly four.
    add(controls, (4 * size_of::<i32>()) as u64)
}

pub(super) fn require_flat<E>(schema: &SchemaDescriptor, selected: &[Leaf]) -> Result<(), E> {
    if !cfg!(target_os = "macos") || size_of::<usize>() != 8 {
        return Err(PhysicalError::Unsupported("flat-owned-platform"));
    }
    for leaf in selected {
        let column = schema
            .columns()
            .get(leaf.column)
            .ok_or(PhysicalError::Invalid("flat-owned-column"))?;
        if column.path().parts().len() != 1
            || column.max_rep_level() != 0
            || !(0..=1).contains(&column.max_def_level())
        {
            return Err(PhysicalError::Unsupported("flat-owned-root-fields"));
        }
        if !matches!(
            column.physical_type(),
            Type::BOOLEAN | Type::INT32 | Type::INT64 | Type::DOUBLE | Type::BYTE_ARRAY
        ) {
            return Err(PhysicalError::Unsupported("flat-owned-scalar"));
        }
    }
    Ok(())
}

/// New copies only. Source/schema alias coverage is the separately added
/// unchanged scan+Arrow envelope, and the actual group-owner Arc is separate.
/// Every accepted batch must have exactly min(batch_rows, rows_remaining) rows;
/// that post-decode guard refuses before copying any unexpected short unit.
pub(super) fn group_copy_bytes<E>(
    schema: &SchemaDescriptor,
    selected: &[Leaf],
    rows: usize,
    batch_rows: usize,
    expanded_binary: u64,
) -> Result<u64, E> {
    require_flat(schema, selected)?;
    if batch_rows == 0 {
        return Err(PhysicalError::Limit("batch-rows"));
    }
    let batches = rows.div_ceil(batch_rows) as u64;
    let rows = rows as u64;
    let mut bytes = expanded_binary;
    // One exact-capacity Vec<ArrayRef> per RecordBatch, no collector growth.
    bytes = add(
        bytes,
        mul(
            mul(batches, selected.len() as u64)?,
            size_of::<ArrayRef>() as u64,
        )?,
    )?;
    for leaf in selected {
        let kind = schema.column(leaf.column).physical_type();
        bytes = add(bytes, mul(batches, array_control(kind)?)?)?;
        // NullBufferBuilder lazily allocates at most one validity buffer.
        // MutableBuffer rounds bytes up to64; rows bytes plus64 per batch
        // bounds bit-packed payload and that exact rounding for every batch.
        let bitmap = add(rows, mul(batches, 64)?)?;
        bytes = add(bytes, bitmap)?;
        bytes = add(
            bytes,
            match kind {
                Type::BOOLEAN => bitmap,
                Type::INT32 => mul(rows, 4)?,
                Type::INT64 | Type::DOUBLE => mul(rows, 8)?,
                Type::BYTE_ARRAY => mul(add(rows, batches)?, 4)?,
                _ => return Err(PhysicalError::Unsupported("flat-owned-scalar")),
            },
        )?;
    }
    Ok(bytes)
}

/// Source-free upper for the additional copying work, before output builders.
pub(super) fn copy_work<E>(batch: &RecordBatch) -> Result<usize, E> {
    let mut work = batch
        .num_rows()
        .checked_mul(batch.num_columns())
        .and_then(|n| n.checked_mul(2))
        .ok_or(PhysicalError::Limit("flat-output-work"))?;
    for column in batch.columns() {
        let bytes = match column.data_type() {
            DataType::Boolean | DataType::Int32 | DataType::Int64 | DataType::Float64 => 0,
            DataType::Utf8 => {
                let array = column
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .ok_or(PhysicalError::Invalid("flat-owned-array"))?;
                array
                    .iter()
                    .flatten()
                    .try_fold(0usize, |sum, value| sum.checked_add(value.len()))
                    .ok_or(PhysicalError::Limit("flat-output-work"))?
            }
            DataType::Binary => {
                let array = column
                    .as_any()
                    .downcast_ref::<BinaryArray>()
                    .ok_or(PhysicalError::Invalid("flat-owned-array"))?;
                array
                    .iter()
                    .flatten()
                    .try_fold(0usize, |sum, value| sum.checked_add(value.len()))
                    .ok_or(PhysicalError::Limit("flat-output-work"))?
            }
            _ => return Err(PhysicalError::Unsupported("flat-owned-arrow-type")),
        };
        work = work
            .checked_add(bytes)
            .ok_or(PhysicalError::Limit("flat-output-work"))?;
    }
    Ok(work)
}

pub(super) fn copy_batch<C: PhysicalControl>(
    batch: &RecordBatch,
    control: &mut C,
) -> Result<RecordBatch, C::Error> {
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let mut columns: Vec<ArrayRef> = Vec::with_capacity(batch.num_columns());
    macro_rules! copy {
        ($column:expr, $array:ty, $builder:expr) => {{
            let input = $column
                .as_any()
                .downcast_ref::<$array>()
                .ok_or(PhysicalError::Invalid("flat-owned-array"))?;
            let mut builder = $builder;
            for (index, value) in input.iter().enumerate() {
                if index % 64 == 0 {
                    control.checkpoint().map_err(PhysicalError::Interrupted)?;
                }
                builder.append_option(value);
            }
            Arc::new(builder.finish()) as ArrayRef
        }};
    }
    for column in batch.columns() {
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        let rows = batch.num_rows();
        let array = match column.data_type() {
            DataType::Boolean => copy!(column, BooleanArray, BooleanBuilder::with_capacity(rows)),
            DataType::Int32 => copy!(column, Int32Array, Int32Builder::with_capacity(rows)),
            DataType::Int64 => copy!(column, Int64Array, Int64Builder::with_capacity(rows)),
            DataType::Float64 => copy!(column, Float64Array, Float64Builder::with_capacity(rows)),
            DataType::Utf8 => {
                let input = column
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .ok_or(PhysicalError::Invalid("flat-owned-array"))?;
                let bytes = input
                    .iter()
                    .flatten()
                    .try_fold(0usize, |sum, value| sum.checked_add(value.len()))
                    .ok_or(PhysicalError::Limit("flat-output-work"))?;
                copy!(
                    column,
                    StringArray,
                    StringBuilder::with_capacity(rows, bytes)
                )
            }
            DataType::Binary => {
                let input = column
                    .as_any()
                    .downcast_ref::<BinaryArray>()
                    .ok_or(PhysicalError::Invalid("flat-owned-array"))?;
                let bytes = input
                    .iter()
                    .flatten()
                    .try_fold(0usize, |sum, value| sum.checked_add(value.len()))
                    .ok_or(PhysicalError::Limit("flat-output-work"))?;
                copy!(
                    column,
                    BinaryArray,
                    BinaryBuilder::with_capacity(rows, bytes)
                )
            }
            _ => return Err(PhysicalError::Unsupported("flat-owned-arrow-type")),
        };
        columns.push(array);
    }
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    RecordBatch::try_new(batch.schema(), columns)
        .map_err(|_| PhysicalError::Invalid("flat-owned-batch"))
}
