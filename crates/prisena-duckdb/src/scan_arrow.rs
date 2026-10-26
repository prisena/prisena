//! Copy one bounded native chunk window into paid Arrow59 primitive buffers.
use super::*;
use arrow_array::types::*;
use arrow_array::{BinaryArray, BooleanArray, NullArray, PrimitiveArray, StringArray};
use arrow_buffer::{BooleanBuffer, NullBuffer, OffsetBuffer, ScalarBuffer};
use std::mem::size_of;

#[derive(Clone, Copy, Default)]
struct Stats {
    payload: usize,
    nulls: usize,
}

fn invalid(subject: &'static str) -> Error {
    Error::new(ErrorCode::NativeProtocol, subject)
}
fn limit(subject: &'static str) -> Error {
    Error::new(ErrorCode::CapacityExceeded, subject)
}
fn width(kind: PrimitiveType) -> usize {
    use PrimitiveType::*;
    match kind {
        Int8 | UInt8 => 1,
        Int16 | UInt16 => 2,
        Int32 | UInt32 | Float32 | Date32 => 4,
        Int64 | UInt64 | Float64 | Timestamp { .. } => 8,
        _ => 0,
    }
}
fn valid(vector: ffi::duckdb_vector, row: usize) -> bool {
    unsafe {
        ffi::duckdb_validity_row_is_valid(ffi::duckdb_vector_get_validity(vector), row as u64)
    }
}
fn string(vector: ffi::duckdb_vector, row: usize) -> Result<ffi::duckdb_string_t> {
    let data = unsafe { ffi::duckdb_vector_get_data(vector) }.cast::<ffi::duckdb_string_t>();
    if data.is_null() {
        return Err(invalid("scan-string-data"));
    }
    Ok(unsafe { data.add(row).read_unaligned() })
}
fn checked_bytes(kind: PrimitiveType, rows: usize, stats: Stats) -> Result<usize> {
    let nulls = if stats.nulls != 0 {
        rows.div_ceil(8)
    } else {
        0
    };
    let data = match kind {
        PrimitiveType::Null => 0,
        PrimitiveType::Boolean => rows.div_ceil(8),
        PrimitiveType::Utf8 | PrimitiveType::Binary => (rows + 1)
            .checked_mul(4)
            .and_then(|n| n.checked_add(stats.payload))
            .ok_or_else(|| limit("scan-buffer-layout"))?,
        kind => rows
            .checked_mul(width(kind))
            .ok_or_else(|| limit("scan-buffer-layout"))?,
    };
    data.checked_add(nulls)
        .ok_or_else(|| limit("scan-buffer-layout"))
}

pub(super) fn copy_chunk(
    chunk: ffi::duckdb_data_chunk,
    start: usize,
    types: &[PrimitiveType],
    account: &ScanAccount,
    schema: SchemaRef,
    control: &OperationControl<'_>,
) -> Result<(RecordBatch, usize)> {
    control.check_live()?;
    let limits = account.limits();
    let size = unsafe { ffi::duckdb_data_chunk_get_size(chunk) } as usize;
    let count = unsafe { ffi::duckdb_data_chunk_get_column_count(chunk) } as usize;
    if size == 0
        || size > unsafe { ffi::duckdb_vector_size() } as usize
        || start >= size
        || count != types.len().max(1)
        || types.len() > 64
    {
        return Err(invalid("scan-chunk-shape"));
    }
    let wanted = limits.batch_rows.min(size - start);
    if wanted == 0 {
        return Err(invalid("scan-empty-window"));
    }
    let mut vectors = [ptr::null_mut(); 64];
    for (column, kind) in types.iter().enumerate() {
        let vector = unsafe { ffi::duckdb_data_chunk_get_vector(chunk, column as u64) };
        if vector.is_null() {
            return Err(invalid("scan-column-vector"));
        }
        let mut logical = unsafe { ffi::duckdb_vector_get_column_type(vector) };
        if logical.is_null() {
            return Err(invalid("scan-column-type"));
        }
        let actual = unsafe { ffi::duckdb_get_type_id(logical) };
        unsafe { ffi::duckdb_destroy_logical_type(&mut logical) };
        if TypeSupport::from_capi_type(actual) != TypeSupport::Primitive(*kind) {
            return Err(invalid("scan-column-type"));
        }
        vectors[column] = vector;
    }
    let mut stats = [Stats::default(); 64];
    let mut rows = 0;
    for offset in 0..wanted {
        if offset % 256 == 0 {
            control.check_live()?;
        }
        let mut next = stats;
        let mut total = 0_usize;
        for (column, kind) in types.iter().copied().enumerate() {
            if !valid(vectors[column], start + offset) {
                next[column].nulls += 1;
            } else {
                if kind == PrimitiveType::Null {
                    return Err(invalid("scan-null-type-value"));
                }
                if matches!(kind, PrimitiveType::Utf8 | PrimitiveType::Binary) {
                    let value = string(vectors[column], start + offset)?;
                    let bytes = unsafe { ffi::duckdb_string_t_length(value) } as usize;
                    if bytes > limits.cell_bytes {
                        return Err(limit("scan-cell-bytes"));
                    }
                    next[column].payload = next[column]
                        .payload
                        .checked_add(bytes)
                        .ok_or_else(|| limit("scan-string-layout"))?;
                }
            }
            total = total
                .checked_add(checked_bytes(kind, offset + 1, next[column])?)
                .ok_or_else(|| limit("scan-batch-buffers"))?;
        }
        if total > limits.batch_buffer_bytes {
            if rows == 0 {
                return Err(limit("scan-row-buffers"));
            }
            break;
        }
        stats = next;
        rows += 1;
    }
    if rows == 0 {
        return Err(invalid("scan-no-progress"));
    }
    // Constructor footprint is withheld before allocation. Opaque RecordBatch
    // column containers retain their documented framework boundary, not a
    // fabricated last-Drop/account-zero proof or reusable decoder allowance.
    account
        .budget()
        .retain_control(types.len() * size_of::<arrow_array::ArrayRef>())?;
    let mut columns = Vec::with_capacity(types.len());
    for (column, kind) in types.iter().copied().enumerate() {
        control.check_live()?;
        let nulls = validity(
            vectors[column],
            start,
            rows,
            stats[column].nulls,
            account,
            control,
        )?;
        let array = match kind {
            PrimitiveType::Null => account.array(|| Ok(NullArray::new(rows)))?,
            PrimitiveType::Boolean => {
                let mut bits = account.allocate(rows.div_ceil(8), 1)?;
                let data = unsafe { ffi::duckdb_vector_get_data(vectors[column]) }.cast::<u8>();
                for row in 0..rows {
                    if row % 256 == 0 {
                        control.check_live()?;
                    }
                    if valid(vectors[column], start + row) {
                        if data.is_null() {
                            return Err(invalid("scan-boolean-data"));
                        }
                        let value = unsafe { data.add(start + row).read() };
                        if value > 1 {
                            return Err(invalid("scan-boolean-value"));
                        }
                        if value != 0 {
                            bits.as_mut_slice()[row / 8] |= 1 << (row % 8);
                        }
                    }
                }
                let buffer = account.buffer(bits.finish())?;
                account.array(|| {
                    Ok(BooleanArray::new(
                        BooleanBuffer::new(buffer, 0, rows),
                        nulls,
                    ))
                })?
            }
            PrimitiveType::Utf8 | PrimitiveType::Binary => variable(
                vectors[column],
                start..start + rows,
                kind,
                stats[column].payload,
                nulls,
                account,
                control,
            )?,
            kind => {
                let bytes = fixed(vectors[column], start, rows, kind, account, control)?;
                macro_rules! primitive {
                    ($ty:ty) => {
                        account.array(|| {
                            Ok(PrimitiveArray::<$ty>::new(
                                ScalarBuffer::new(bytes, 0, rows),
                                nulls,
                            ))
                        })?
                    };
                }
                match kind {
                    PrimitiveType::Int8 => primitive!(Int8Type),
                    PrimitiveType::Int16 => primitive!(Int16Type),
                    PrimitiveType::Int32 => primitive!(Int32Type),
                    PrimitiveType::Int64 => primitive!(Int64Type),
                    PrimitiveType::UInt8 => primitive!(UInt8Type),
                    PrimitiveType::UInt16 => primitive!(UInt16Type),
                    PrimitiveType::UInt32 => primitive!(UInt32Type),
                    PrimitiveType::UInt64 => primitive!(UInt64Type),
                    PrimitiveType::Float32 => primitive!(Float32Type),
                    PrimitiveType::Float64 => primitive!(Float64Type),
                    PrimitiveType::Date32 => primitive!(Date32Type),
                    PrimitiveType::Timestamp { unit, utc } => {
                        macro_rules! timestamp {
                            ($ty:ty) => {
                                account.array(|| {
                                    let array = PrimitiveArray::<$ty>::new(
                                        ScalarBuffer::new(bytes, 0, rows),
                                        nulls,
                                    );
                                    Ok(if utc {
                                        array.with_timezone("UTC")
                                    } else {
                                        array
                                    })
                                })?
                            };
                        }
                        match unit {
                            TimestampUnit::Second => timestamp!(TimestampSecondType),
                            TimestampUnit::Millisecond => timestamp!(TimestampMillisecondType),
                            TimestampUnit::Microsecond => timestamp!(TimestampMicrosecondType),
                            TimestampUnit::Nanosecond => timestamp!(TimestampNanosecondType),
                        }
                    }
                    _ => return Err(invalid("scan-fixed-type")),
                }
            }
        };
        columns.push(array);
    }
    control.check_live()?;
    let batch = RecordBatch::try_new_with_options(
        schema,
        columns,
        &arrow_array::RecordBatchOptions::new().with_row_count(Some(rows)),
    )
    .map_err(|_| invalid("scan-arrow-batch"))?;
    Ok((batch, rows))
}

fn validity(
    vector: ffi::duckdb_vector,
    start: usize,
    rows: usize,
    nulls: usize,
    account: &ScanAccount,
    control: &OperationControl<'_>,
) -> Result<Option<NullBuffer>> {
    if nulls == 0 {
        return Ok(None);
    }
    let mut bytes = account.allocate(rows.div_ceil(8), 1)?;
    for row in 0..rows {
        if row % 256 == 0 {
            control.check_live()?;
        }
        if valid(vector, start + row) {
            bytes.as_mut_slice()[row / 8] |= 1 << (row % 8);
        }
    }
    let buffer = account.buffer(bytes.finish())?;
    Ok(Some(NullBuffer::new(BooleanBuffer::new(buffer, 0, rows))))
}
fn fixed(
    vector: ffi::duckdb_vector,
    start: usize,
    rows: usize,
    kind: PrimitiveType,
    account: &ScanAccount,
    control: &OperationControl<'_>,
) -> Result<arrow_buffer::Buffer> {
    let width = width(kind);
    let mut output = account.allocate(rows * width, width)?;
    let data = unsafe { ffi::duckdb_vector_get_data(vector) }.cast::<u8>();
    for row in 0..rows {
        if row % 256 == 0 {
            control.check_live()?;
        }
        if !valid(vector, start + row) {
            continue;
        }
        if data.is_null() {
            return Err(invalid("scan-fixed-data"));
        }
        let source = unsafe { data.add((start + row) * width) };
        if kind == PrimitiveType::Date32 {
            let days = unsafe { source.cast::<i32>().read_unaligned() };
            if !unsafe { ffi::duckdb_is_finite_date(ffi::duckdb_date { days }) } {
                return Err(Error::new(ErrorCode::UnsupportedRows, "non-finite-date"));
            }
        }
        if let PrimitiveType::Timestamp { unit, .. } = kind {
            let value = unsafe { source.cast::<i64>().read_unaligned() };
            let finite = unsafe {
                match unit {
                    TimestampUnit::Second => {
                        ffi::duckdb_is_finite_timestamp_s(ffi::duckdb_timestamp_s {
                            seconds: value,
                        })
                    }
                    TimestampUnit::Millisecond => {
                        ffi::duckdb_is_finite_timestamp_ms(ffi::duckdb_timestamp_ms {
                            millis: value,
                        })
                    }
                    TimestampUnit::Microsecond => {
                        ffi::duckdb_is_finite_timestamp(ffi::duckdb_timestamp { micros: value })
                    }
                    TimestampUnit::Nanosecond => {
                        ffi::duckdb_is_finite_timestamp_ns(ffi::duckdb_timestamp_ns {
                            nanos: value,
                        })
                    }
                }
            };
            if !finite {
                return Err(Error::new(
                    ErrorCode::UnsupportedRows,
                    "non-finite-timestamp",
                ));
            }
        }
        unsafe {
            std::ptr::copy_nonoverlapping(
                source,
                output.as_mut_slice().as_mut_ptr().add(row * width),
                width,
            )
        };
    }
    account.buffer(output.finish())
}
fn variable(
    vector: ffi::duckdb_vector,
    window: std::ops::Range<usize>,
    kind: PrimitiveType,
    payload: usize,
    nulls: Option<NullBuffer>,
    account: &ScanAccount,
    control: &OperationControl<'_>,
) -> Result<arrow_array::ArrayRef> {
    let start = window.start;
    let rows = window.len();
    let mut offsets = account.allocate((rows + 1) * 4, 4)?;
    let mut data = account.allocate(payload, 1)?;
    let mut position = 0_usize;
    for row in 0..rows {
        if row % 256 == 0 {
            control.check_live()?;
        }
        if valid(vector, start + row) {
            let mut value = string(vector, start + row)?;
            let len = unsafe { ffi::duckdb_string_t_length(value) } as usize;
            if len > account.limits().cell_bytes
                || position.checked_add(len).is_none_or(|n| n > payload)
            {
                return Err(invalid("scan-string-window"));
            }
            let pointer = unsafe { ffi::duckdb_string_t_data(&mut value) };
            if len != 0 && pointer.is_null() {
                return Err(invalid("scan-string-pointer"));
            }
            let bytes = if len == 0 {
                &[]
            } else {
                unsafe { std::slice::from_raw_parts(pointer.cast::<u8>(), len) }
            };
            if kind == PrimitiveType::Utf8 && std::str::from_utf8(bytes).is_err() {
                return Err(invalid("scan-utf8-value"));
            }
            data.as_mut_slice()[position..position + len].copy_from_slice(bytes);
            position += len;
        }
        let offset = i32::try_from(position).map_err(|_| limit("scan-offset"))?;
        offsets.as_mut_slice()[(row + 1) * 4..(row + 2) * 4].copy_from_slice(&offset.to_ne_bytes());
    }
    if position != payload {
        return Err(invalid("scan-string-length"));
    }
    let offsets = account.buffer(offsets.finish())?;
    let data = account.buffer(data.finish())?;
    if kind == PrimitiveType::Utf8 {
        account.array(|| {
            StringArray::try_new(
                OffsetBuffer::new(ScalarBuffer::new(offsets, 0, rows + 1)),
                data,
                nulls,
            )
            .map_err(|_| invalid("scan-utf8-array"))
        })
    } else {
        account.array(|| {
            BinaryArray::try_new(
                OffsetBuffer::new(ScalarBuffer::new(offsets, 0, rows + 1)),
                data,
                nulls,
            )
            .map_err(|_| invalid("scan-binary-array"))
        })
    }
}
