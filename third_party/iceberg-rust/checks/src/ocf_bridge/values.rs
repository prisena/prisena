//! Exact decoded-writer-shape walk over borrowed Complete batches.
//! No decoder, schema resolution, casts, row JSON or escaped Arrow alias.
use std::alloc::Layout;

use apache_avro::Schema;
use apache_avro::types::Value;
use arrow_array::{
    Array, ArrayRef, BinaryArray, BooleanArray, Float32Array, Float64Array, Int32Array, Int64Array,
    ListArray, NullArray, RecordBatch, StringArray, StructArray,
};
use arrow_schema::{DataType, Fields};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ShapeError {
    Arithmetic,
    Root,
    Fields,
    Type,
    Range,
    Null,
    Capacity,
    Depth,
}
impl std::fmt::Display for ShapeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "checked OCF writer-value shape refused: {self:?}")
    }
}
impl std::error::Error for ShapeError {}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ValueCost {
    /// New heap storage only. Root Value slots have separate prior admission.
    pub heap: usize,
    pub rows: usize,
    pub records: usize,
    pub arrays: usize,
    pub union_boxes: usize,
    pub string_bytes: usize,
    pub binary_bytes: usize,
}
impl ValueCost {
    fn add(&mut self, bytes: usize) -> Result<(), ShapeError> {
        self.heap = self.heap.checked_add(bytes).ok_or(ShapeError::Arithmetic)?;
        Ok(())
    }
    fn slots<T>(&mut self, count: usize) -> Result<(), ShapeError> {
        self.add(array_layout::<T>(count)?)
    }
}
pub(super) fn array_layout<T>(count: usize) -> Result<usize, ShapeError> {
    Layout::array::<T>(count)
        .map(|l| l.size())
        .map_err(|_| ShapeError::Arithmetic)
}
fn nullable(schema: &Schema) -> bool {
    matches!(schema, Schema::Union(_) | Schema::Null)
}
fn base(schema: &Schema) -> &Schema {
    if let Schema::Union(union) = schema {
        // The Header's official profile already proved exactly one Null branch.
        union
            .variants()
            .iter()
            .find(|s| !matches!(s, Schema::Null))
            .unwrap_or(schema)
    } else {
        schema
    }
}
fn down<T: Array + 'static>(array: &dyn Array) -> Result<&T, ShapeError> {
    array.as_any().downcast_ref::<T>().ok_or(ShapeError::Type)
}
fn fields(
    schema: &Schema,
    actual: &Fields,
    columns: &[ArrayRef],
    depth: usize,
) -> Result<(), ShapeError> {
    let Schema::Record(record) = schema else {
        return Err(ShapeError::Root);
    };
    if record.fields.len() != actual.len() || actual.len() != columns.len() {
        return Err(ShapeError::Fields);
    }
    for ((field, arrow), array) in record.fields.iter().zip(actual).zip(columns) {
        if field.name != *arrow.name() || arrow.is_nullable() != nullable(&field.schema) {
            return Err(ShapeError::Fields);
        }
        shape(&field.schema, array.as_ref(), depth + 1)?;
    }
    Ok(())
}
fn shape(schema: &Schema, array: &dyn Array, depth: usize) -> Result<(), ShapeError> {
    if depth > 32 {
        return Err(ShapeError::Depth);
    }
    match (base(schema), array.data_type()) {
        (Schema::Null, DataType::Null) => {
            down::<NullArray>(array)?;
        }
        (Schema::Boolean, DataType::Boolean) => {
            down::<BooleanArray>(array)?;
        }
        (Schema::Int, DataType::Int32) => {
            down::<Int32Array>(array)?;
        }
        (Schema::Long, DataType::Int64) => {
            down::<Int64Array>(array)?;
        }
        (Schema::Float, DataType::Float32) => {
            down::<Float32Array>(array)?;
        }
        (Schema::Double, DataType::Float64) => {
            down::<Float64Array>(array)?;
        }
        (Schema::Bytes, DataType::Binary) => {
            down::<BinaryArray>(array)?;
        }
        (Schema::String, DataType::Utf8) => {
            down::<StringArray>(array)?;
        }
        (record @ Schema::Record(_), DataType::Struct(actual)) => {
            let array = down::<StructArray>(array)?;
            fields(record, actual, array.columns(), depth)?;
        }
        (Schema::Array(item), DataType::List(field)) => {
            let array = down::<ListArray>(array)?;
            if field.is_nullable() != nullable(&item.items) {
                return Err(ShapeError::Fields);
            }
            shape(&item.items, array.values().as_ref(), depth + 1)?;
        }
        _ => return Err(ShapeError::Type),
    }
    Ok(())
}
fn range(array: &ListArray, row: usize) -> Result<std::ops::Range<usize>, ShapeError> {
    let offsets = array.value_offsets();
    let from = usize::try_from(*offsets.get(row).ok_or(ShapeError::Range)?)
        .map_err(|_| ShapeError::Range)?;
    let to = usize::try_from(*offsets.get(row + 1).ok_or(ShapeError::Range)?)
        .map_err(|_| ShapeError::Range)?;
    if from > to || to > array.values().len() {
        return Err(ShapeError::Range);
    }
    Ok(from..to)
}
fn row(array: &dyn Array, row: usize) -> Result<(), ShapeError> {
    if row >= array.len() {
        return Err(ShapeError::Range);
    }
    Ok(())
}
fn record_cost(
    schema: &Schema,
    columns: &[ArrayRef],
    at: usize,
    out: &mut ValueCost,
    depth: usize,
) -> Result<(), ShapeError> {
    let Schema::Record(record) = schema else {
        return Err(ShapeError::Root);
    };
    out.records = out.records.checked_add(1).ok_or(ShapeError::Arithmetic)?;
    out.slots::<(String, Value)>(record.fields.len())?;
    for (field, array) in record.fields.iter().zip(columns) {
        out.string_bytes = out
            .string_bytes
            .checked_add(field.name.len())
            .ok_or(ShapeError::Arithmetic)?;
        out.add(field.name.len())?;
        cost(&field.schema, array.as_ref(), at, out, depth + 1)?;
    }
    Ok(())
}
fn cost(
    schema: &Schema,
    array: &dyn Array,
    at: usize,
    out: &mut ValueCost,
    depth: usize,
) -> Result<(), ShapeError> {
    if depth > 32 {
        return Err(ShapeError::Depth);
    }
    row(array, at)?;
    if matches!(schema, Schema::Union(_)) {
        out.union_boxes = out
            .union_boxes
            .checked_add(1)
            .ok_or(ShapeError::Arithmetic)?;
        out.add(Layout::new::<Value>().size())?;
        if array.is_null(at) {
            return Ok(());
        }
        return cost(base(schema), array, at, out, depth + 1);
    }
    if !matches!(schema, Schema::Null) && array.is_null(at) {
        return Err(ShapeError::Null);
    }
    match schema {
        Schema::Null
        | Schema::Boolean
        | Schema::Int
        | Schema::Long
        | Schema::Float
        | Schema::Double => {}
        Schema::Bytes => {
            let n = down::<BinaryArray>(array)?.value(at).len();
            out.binary_bytes = out
                .binary_bytes
                .checked_add(n)
                .ok_or(ShapeError::Arithmetic)?;
            out.add(n)?;
        }
        Schema::String => {
            let n = down::<StringArray>(array)?.value(at).len();
            out.string_bytes = out
                .string_bytes
                .checked_add(n)
                .ok_or(ShapeError::Arithmetic)?;
            out.add(n)?;
        }
        Schema::Record(_) => record_cost(
            schema,
            down::<StructArray>(array)?.columns(),
            at,
            out,
            depth,
        )?,
        Schema::Array(item) => {
            let array = down::<ListArray>(array)?;
            let range = range(array, at)?;
            out.arrays = out.arrays.checked_add(1).ok_or(ShapeError::Arithmetic)?;
            out.slots::<Value>(range.len())?;
            for index in range {
                cost(&item.items, array.values().as_ref(), index, out, depth + 1)?;
            }
        }
        _ => return Err(ShapeError::Type),
    }
    Ok(())
}
/// All traversal is borrowed and stack-only. It runs before any Value constructor.
pub(super) fn measure(writer: &Schema, batch: &RecordBatch) -> Result<ValueCost, ShapeError> {
    fields(writer, batch.schema_ref().fields(), batch.columns(), 0)?;
    let mut out = ValueCost {
        rows: batch.num_rows(),
        ..ValueCost::default()
    };
    for at in 0..batch.num_rows() {
        record_cost(writer, batch.columns(), at, &mut out, 0)?;
    }
    Ok(out)
}
fn copy_record(
    schema: &Schema,
    columns: &[ArrayRef],
    at: usize,
    depth: usize,
) -> Result<Value, ShapeError> {
    let Schema::Record(record) = schema else {
        return Err(ShapeError::Root);
    };
    let mut values = Vec::with_capacity(record.fields.len());
    for (field, array) in record.fields.iter().zip(columns) {
        values.push((
            field.name.clone(),
            copy(&field.schema, array.as_ref(), at, depth + 1)?,
        ));
    }
    Ok(Value::Record(values))
}
fn copy(schema: &Schema, array: &dyn Array, at: usize, depth: usize) -> Result<Value, ShapeError> {
    if depth > 32 {
        return Err(ShapeError::Depth);
    }
    row(array, at)?;
    if let Schema::Union(union) = schema {
        let variants = union.variants();
        let null = variants
            .iter()
            .position(|s| matches!(s, Schema::Null))
            .ok_or(ShapeError::Type)?;
        let index = if array.is_null(at) { null } else { 1 - null };
        let value = if index == null {
            Value::Null
        } else {
            copy(&variants[index], array, at, depth + 1)?
        };
        return Ok(Value::Union(index as u32, Box::new(value)));
    }
    if !matches!(schema, Schema::Null) && array.is_null(at) {
        return Err(ShapeError::Null);
    }
    Ok(match schema {
        Schema::Null => Value::Null,
        Schema::Boolean => Value::Boolean(down::<BooleanArray>(array)?.value(at)),
        Schema::Int => Value::Int(down::<Int32Array>(array)?.value(at)),
        Schema::Long => Value::Long(down::<Int64Array>(array)?.value(at)),
        Schema::Float => Value::Float(down::<Float32Array>(array)?.value(at)),
        Schema::Double => Value::Double(down::<Float64Array>(array)?.value(at)),
        Schema::Bytes => Value::Bytes(down::<BinaryArray>(array)?.value(at).to_vec()),
        Schema::String => Value::String(down::<StringArray>(array)?.value(at).to_owned()),
        Schema::Record(_) => copy_record(schema, down::<StructArray>(array)?.columns(), at, depth)?,
        Schema::Array(item) => {
            let array = down::<ListArray>(array)?;
            let range = range(array, at)?;
            let mut values = Vec::with_capacity(range.len());
            for index in range {
                values.push(copy(
                    &item.items,
                    array.values().as_ref(),
                    index,
                    depth + 1,
                )?);
            }
            Value::Array(values)
        }
        _ => return Err(ShapeError::Type),
    })
}
/// Caller has already paid the measured heap and root capacity, then rechecked
/// liveness. Array data is immutable between these two synchronous walks.
pub(super) fn append(
    writer: &Schema,
    batch: &RecordBatch,
    output: &mut Vec<Value>,
) -> Result<(), ShapeError> {
    let required = output
        .len()
        .checked_add(batch.num_rows())
        .ok_or(ShapeError::Arithmetic)?;
    if required > output.capacity() {
        return Err(ShapeError::Capacity);
    }
    for at in 0..batch.num_rows() {
        output.push(copy_record(writer, batch.columns(), at, 0)?);
    }
    Ok(())
}
