//! Private owned 256-row logical output from a completely sealed PK cache.
//! No physical ordinal is fabricated and no source/Task/runtime owner escapes.
//! Entire-batch quotes precede all Arrow/Vec/Arc constructors and original W.

use super::append_arrays::{self, LeasedBatch};
use super::pk_cache::{COLUMNS, Cache, Error, ROWS, VALUE_BYTES, Work, from_static};
use datafusion::arrow::array::{
    ArrayRef, BooleanArray, Int32Array, Int64Array, RecordBatch, StringArray,
};
use datafusion::arrow::buffer::{BooleanBuffer, Buffer, NullBuffer, OffsetBuffer, ScalarBuffer};
use datafusion::arrow::datatypes::{DataType, SchemaRef};
use datafusion::execution::memory_pool::MemoryPool;
use prisena_paimon::merge;
use prisena_plugin_sdk::query_funding::{QueryWorkingOwner, WorkingLease};
use std::alloc::Layout;
use std::convert::Infallible;
use std::mem::size_of;
use std::sync::{Arc, Mutex, atomic::AtomicUsize};

// This source profile is fixed256, independently of DF downstream target.
pub(super) const BATCH: usize = 256;
struct OutputLease {
    _storage: WorkingLease,
}
#[derive(Clone, Copy, Default)]
struct ColumnPlan {
    bytes: usize,
    nulls: bool,
}
struct Prepared {
    start: usize,
    rows: usize,
    columns: usize,
    plan: [ColumnPlan; COLUMNS],
    bytes: usize,
}
struct Hold {
    columns: Vec<ArrayRef>,
    storage: Option<WorkingLease>,
}
fn add<E>(a: usize, b: usize) -> Result<usize, Error<E>> {
    a.checked_add(b).ok_or(Error::Limit("output storage"))
}
fn mul<E>(a: usize, b: usize) -> Result<usize, Error<E>> {
    a.checked_mul(b).ok_or(Error::Limit("output storage"))
}
fn arc<E, T>() -> Result<usize, Error<E>> {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(l, _)| l.pad_to_align().size())
        .map_err(|_| Error::Limit("output storage"))
}
fn buffer_control<E>() -> Result<usize, Error<E>> {
    // Same selected Arrow59.3 private Bytes/optional pool-lock upper as the
    // existing append constructors. This is requested storage, not RSS/ABI proof.
    arc::<E, ([usize; 6], Mutex<Option<Arc<dyn MemoryPool>>>)>()
}
fn kind(data: &DataType) -> Option<merge::Kind> {
    match data {
        DataType::Boolean => Some(merge::Kind::Boolean),
        DataType::Int32 => Some(merge::Kind::Int),
        DataType::Int64 => Some(merge::Kind::BigInt),
        DataType::Utf8 => Some(merge::Kind::String),
        _ => None,
    }
}
fn array_control<E>(kind: merge::Kind) -> Result<usize, Error<E>> {
    match kind {
        merge::Kind::Boolean => arc::<E, BooleanArray>(),
        merge::Kind::Int => arc::<E, Int32Array>(),
        merge::Kind::BigInt => arc::<E, Int64Array>(),
        merge::Kind::String => arc::<E, StringArray>(),
        merge::Kind::Unsupported => Err(Error::Invalid("output kind")),
    }
}
fn raw_bytes<E>(kind: merge::Kind, plan: ColumnPlan, rows: usize) -> Result<usize, Error<E>> {
    let (data, buffers) = match kind {
        merge::Kind::Boolean => (rows.div_ceil(8), 1),
        merge::Kind::Int => (mul(rows, 4)?, 1),
        merge::Kind::BigInt => (mul(rows, 8)?, 1),
        merge::Kind::String => (add(mul(add(rows, 1)?, 4)?, plan.bytes)?, 2),
        merge::Kind::Unsupported => return Err(Error::Invalid("output kind")),
    };
    let null = if plan.nulls { rows.div_ceil(8) } else { 0 };
    add(
        add(add(data, null)?, array_control(kind)?)?,
        mul(buffer_control()?, buffers + usize::from(plan.nulls))?,
    )
}
/// Conservative aggregate original output request, including all last aliases.
/// Null fixed-width slots are paid independently from NULL=0 logical extents.
pub(super) fn maximum_storage_bytes(columns: &[merge::Column]) -> Result<usize, Error<Infallible>> {
    if columns.is_empty() || columns.len() > COLUMNS {
        return Err(Error::Invalid("output columns"));
    }
    let batches = ROWS.div_ceil(BATCH);
    let mut total = mul(mul(columns.len(), batches)?, size_of::<ArrayRef>())?;
    let mut strings = false;
    for column in columns {
        let (values, buffers) = match column.kind {
            merge::Kind::Boolean => (mul(batches, BATCH.div_ceil(8))?, 1),
            merge::Kind::Int => (mul(ROWS, 4)?, 1),
            merge::Kind::BigInt => (mul(ROWS, 8)?, 1),
            merge::Kind::String => {
                strings = true;
                (mul(add(ROWS, batches)?, 4)?, 2)
            }
            merge::Kind::Unsupported => return Err(Error::Invalid("output kind")),
        };
        let null = if column.nullable {
            mul(batches, BATCH.div_ceil(8))?
        } else {
            0
        };
        let controls = mul(
            batches,
            add(
                array_control(column.kind)?,
                mul(buffer_control()?, buffers + usize::from(column.nullable))?,
            )?,
        )?;
        total = add(total, add(add(values, null)?, controls)?)?;
    }
    if strings {
        total = add(total, VALUE_BYTES)?;
    }
    let wrapper = append_arrays::maximum_wrapper_bytes::<OutputLease>().map_err(Error::Forward)?;
    add(total, mul(batches, wrapper)?)
}
pub(super) fn control_bytes() -> usize {
    size_of::<Prepared>() + size_of::<Hold>()
}
fn prepare<E, F: FnMut() -> Result<(), E>>(
    cache: &Cache,
    start: usize,
    rows: usize,
    schema: &SchemaRef,
    work: &mut Work,
    checkpoint: &mut F,
) -> Result<Prepared, Error<E>> {
    work.charge(1, checkpoint)?;
    let available = cache
        .winner_count()
        .ok_or(Error::Invalid("unsealed output"))?;
    let end = start
        .checked_add(rows)
        .filter(|n| *n <= available)
        .ok_or(Error::Invalid("output window"))?;
    if rows == 0
        || rows > BATCH
        || !start.is_multiple_of(BATCH)
        || rows != BATCH.min(available - start)
        || schema.fields().len() != cache.columns().len()
    {
        return Err(Error::Invalid("output shape"));
    }
    let mut prepared = Prepared {
        start,
        rows,
        columns: cache.columns().len(),
        plan: [ColumnPlan::default(); COLUMNS],
        bytes: mul(cache.columns().len(), size_of::<ArrayRef>())?,
    };
    for (column, declared) in cache.columns().iter().enumerate() {
        work.charge(1, checkpoint)?;
        let field = &schema.fields()[column];
        if field.name().len() > 255
            || kind(field.data_type()) != Some(declared.kind)
            || field.is_nullable() != declared.nullable
        {
            return Err(Error::Invalid("output schema"));
        }
        let mut plan = ColumnPlan::default();
        for ordinal in start..end {
            work.charge(1, checkpoint)?;
            let value = cache
                .winner_value(ordinal, column)
                .ok_or(Error::Invalid("output value"))?;
            match value {
                merge::Value::Null => {
                    if !declared.nullable {
                        return Err(Error::Invalid("null surviving output"));
                    }
                    plan.nulls = true;
                }
                merge::Value::Boolean(_) if declared.kind == merge::Kind::Boolean => {}
                merge::Value::Int(_) if declared.kind == merge::Kind::Int => {}
                merge::Value::BigInt(_) if declared.kind == merge::Kind::BigInt => {}
                merge::Value::String(text) if declared.kind == merge::Kind::String => {
                    plan.bytes = add(plan.bytes, text.len())?;
                }
                _ => return Err(Error::Invalid("output value type")),
            }
        }
        if plan.bytes > VALUE_BYTES {
            return Err(Error::Limit("output text"));
        }
        prepared.bytes = add(prepared.bytes, raw_bytes(declared.kind, plan, rows)?)?;
        prepared.plan[column] = plan;
        // Four full UTF8 operations: copy, initial StringArray validation,
        // forwarding explicit from_utf8, rebuilt StringArray validation.
        // Fixed scalar/null/offset and bounded name checks are additional.
        let fixed = add(mul(rows, 16)?, mul(field.name().len(), 2)?)?;
        work.charge(add(fixed, mul(plan.bytes, 4)?)?, checkpoint)?;
    }
    Ok(prepared)
}
#[cfg(test)]
pub(super) fn requested_storage_bytes<E, F: FnMut() -> Result<(), E>>(
    cache: &Cache,
    start: usize,
    rows: usize,
    schema: &SchemaRef,
    work: &mut Work,
    checkpoint: &mut F,
) -> Result<usize, Error<E>> {
    Ok(prepare(cache, start, rows, schema, work, checkpoint)?.bytes)
}

fn zeros<E, T: Clone>(value: T, count: usize) -> Result<Vec<T>, Error<E>> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(count)
        .map_err(|_| Error::Allocation)?;
    if values.capacity() != count {
        return Err(Error::Allocation);
    }
    values.resize(count, value);
    Ok(values)
}
fn make_column<E, F: FnMut() -> Result<(), E>>(
    cache: &Cache,
    column: usize,
    prepared: &Prepared,
    work: &mut Work,
    checkpoint: &mut F,
) -> Result<ArrayRef, Error<E>> {
    let plan = prepared.plan[column];
    let rows = prepared.rows;
    let first = prepared.start;
    let mut valid = if plan.nulls {
        Some(zeros(0u8, rows.div_ceil(8))?)
    } else {
        None
    };
    for row in 0..rows {
        work.charge(1, checkpoint)?;
        if !matches!(
            cache.winner_value(first + row, column),
            Some(merge::Value::Null)
        ) && let Some(bits) = &mut valid
        {
            bits[row / 8] |= 1 << (row % 8);
        }
    }
    let nulls =
        valid.map(|bits| NullBuffer::new(BooleanBuffer::new(Buffer::from_vec(bits), 0, rows)));
    Ok(match cache.columns()[column].kind {
        merge::Kind::Boolean => {
            let mut values = zeros(0u8, rows.div_ceil(8))?;
            for row in 0..rows {
                work.charge(1, checkpoint)?;
                if matches!(
                    cache.winner_value(first + row, column),
                    Some(merge::Value::Boolean(true))
                ) {
                    values[row / 8] |= 1 << (row % 8);
                }
            }
            Arc::new(BooleanArray::new(
                BooleanBuffer::new(Buffer::from_vec(values), 0, rows),
                nulls,
            ))
        }
        merge::Kind::Int => {
            let mut values = zeros(0i32, rows)?;
            for (row, value) in values.iter_mut().enumerate() {
                work.charge(1, checkpoint)?;
                if let Some(merge::Value::Int(v)) = cache.winner_value(first + row, column) {
                    *value = v;
                }
            }
            Arc::new(Int32Array::new(ScalarBuffer::from(values), nulls))
        }
        merge::Kind::BigInt => {
            let mut values = zeros(0i64, rows)?;
            for (row, value) in values.iter_mut().enumerate() {
                work.charge(1, checkpoint)?;
                if let Some(merge::Value::BigInt(v)) = cache.winner_value(first + row, column) {
                    *value = v;
                }
            }
            Arc::new(Int64Array::new(ScalarBuffer::from(values), nulls))
        }
        merge::Kind::String => {
            let mut offsets = zeros(0i32, rows + 1)?;
            let mut values = Vec::new();
            values
                .try_reserve_exact(plan.bytes)
                .map_err(|_| Error::Allocation)?;
            if values.capacity() != plan.bytes {
                return Err(Error::Allocation);
            }
            for row in 0..rows {
                work.charge(1, checkpoint)?;
                if let Some(merge::Value::String(text)) = cache.winner_value(first + row, column) {
                    values.extend_from_slice(text.as_bytes());
                }
                offsets[row + 1] =
                    i32::try_from(values.len()).map_err(|_| Error::Limit("output offsets"))?;
            }
            if values.len() != plan.bytes {
                return Err(Error::Invalid("output quote disagreement"));
            }
            Arc::new(
                StringArray::try_new(
                    OffsetBuffer::new(ScalarBuffer::from(offsets)),
                    Buffer::from_vec(values),
                    nulls,
                )
                .map_err(|_| Error::Invalid("owned UTF8 array"))?,
            )
        }
        merge::Kind::Unsupported => return Err(Error::Invalid("output kind")),
    })
}
/// Returns only complete immutable owned logical output, after every input file
/// reached verified EOF and the complete cache passed global merge.
pub(super) fn build<E, F: FnMut() -> Result<(), E>>(
    cache: &Cache,
    start: usize,
    rows: usize,
    schema: SchemaRef,
    working: &QueryWorkingOwner,
    work: &mut Work,
    checkpoint: &mut F,
) -> Result<RecordBatch, Error<E>> {
    let prepared = prepare(cache, start, rows, &schema, work, checkpoint)?;
    work.charge(cache.columns().len(), checkpoint)?;
    let maximum = maximum_storage_bytes(cache.columns()).map_err(from_static)?;
    if prepared.bytes > maximum {
        return Err(Error::Limit("output storage"));
    }
    let storage = working.reserve(prepared.bytes).map_err(Error::Funding)?;
    let mut hold = Hold {
        columns: Vec::new(),
        storage: Some(storage),
    };
    hold.columns
        .try_reserve_exact(prepared.columns)
        .map_err(|_| Error::Allocation)?;
    if hold.columns.capacity() != prepared.columns {
        return Err(Error::Allocation);
    }
    for column in 0..prepared.columns {
        work.charge(1, checkpoint)?;
        hold.columns
            .push(make_column(cache, column, &prepared, work, checkpoint)?);
    }
    let batch = RecordBatch::try_new(Arc::clone(&schema), std::mem::take(&mut hold.columns))
        .map_err(|_| Error::Invalid("owned logical batch"))?;
    let payment = OutputLease {
        _storage: hold
            .storage
            .take()
            .ok_or(Error::Invalid("output payment"))?,
    };
    let owned = LeasedBatch::from_owned_values(batch, payment);
    // The complete raw payload is already attached to its original W before
    // the next user callback can error or unwind.
    work.charge(0, checkpoint)?;
    append_arrays::forward_owned_values(owned, schema, working).map_err(Error::Forward)
}
