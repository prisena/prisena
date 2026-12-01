//! Source-derived typed NULL payload request bounds for nullable columns absent in an older
//! admitted flat file. No cardinality is inferred here: rows come only from
//! the original checked helper batch/carrier, with its original lease alive.
use super::*;

pub(super) fn requested_bytes(data_type: &DataType, rows: usize) -> Result<usize, RangeError> {
    let bits = rows.div_ceil(8);
    let (payload, buffers) = match data_type {
        DataType::Boolean => (sum(bits, bits)?, 2usize),
        DataType::Int32 => (
            sum(
                rows.checked_mul(4)
                    .ok_or(RangeError::Invalid("null Int32 rows"))?,
                bits,
            )?,
            2,
        ),
        DataType::Int64 => (
            sum(
                rows.checked_mul(8)
                    .ok_or(RangeError::Invalid("null Int64 rows"))?,
                bits,
            )?,
            2,
        ),
        DataType::Utf8 | DataType::Binary => (
            sum(
                rows.checked_add(1)
                    .and_then(|n| n.checked_mul(4))
                    .ok_or(RangeError::Invalid("null offset rows"))?,
                bits,
            )?,
            3,
        ),
        _ => return Err(RangeError::Invalid("missing nullable flat scalar profile")),
    };
    let (body, actual_buffers) = typed_array_bytes(data_type, true)?;
    debug_assert_eq!(buffers, actual_buffers);
    sum(
        sum(payload, body)?,
        buffers
            .checked_mul(
                native_layout::arrow_buffer_owner_bytes()
                    .map_err(|_| RangeError::Invalid("null buffer Layout"))?,
            )
            .ok_or(RangeError::Invalid("null buffer count"))?,
    )
}

// Called only after the exact source request above was accepted by original W.
// Vec::from_elem owns exactly the requested length; Buffer::from_vec consumes
// it without copying (Arrow59.3 immutable.rs130 / mutable.rs879). Each conversion
// constructs one already-counted Arrow Bytes Arc, including the empty value
// Buffer for Utf8/Binary. These concrete constructors create no ArrayData Vec.
pub(super) fn build(data_type: &DataType, rows: usize) -> ArrayRef {
    let nulls = Some(NullBuffer::new(BooleanBuffer::new(
        Buffer::from_vec(vec![0u8; rows.div_ceil(8)]),
        0,
        rows,
    )));
    match data_type {
        DataType::Boolean => Arc::new(BooleanArray::new(
            BooleanBuffer::new(Buffer::from_vec(vec![0u8; rows.div_ceil(8)]), 0, rows),
            nulls,
        )),
        DataType::Int32 => Arc::new(Int32Array::new(ScalarBuffer::from(vec![0i32; rows]), nulls)),
        DataType::Int64 => Arc::new(Int64Array::new(ScalarBuffer::from(vec![0i64; rows]), nulls)),
        DataType::Utf8 => Arc::new(StringArray::new(
            OffsetBuffer::new(ScalarBuffer::from(vec![0i32; rows + 1])),
            Buffer::from_vec(Vec::<u8>::new()),
            nulls,
        )),
        DataType::Binary => Arc::new(BinaryArray::new(
            OffsetBuffer::new(ScalarBuffer::from(vec![0i32; rows + 1])),
            Buffer::from_vec(Vec::<u8>::new()),
            nulls,
        )),
        _ => unreachable!("missing-column requested Layout was validated before allocation"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flat_null_request_bounds_cover_lengths_and_reject_other_types() {
        for data_type in [
            DataType::Boolean,
            DataType::Int32,
            DataType::Int64,
            DataType::Utf8,
            DataType::Binary,
        ] {
            for rows in [0usize, 1, 7, 8, 9, 255, 256] {
                let amount = requested_bytes(&data_type, rows).unwrap();
                assert!(amount > 0);
                let array = build(&data_type, rows);
                assert_eq!(array.data_type(), &data_type);
                assert_eq!(array.len(), rows);
                assert_eq!(array.null_count(), rows);
                assert!(amount >= array.get_buffer_memory_size());
            }
        }
        assert!(requested_bytes(&DataType::Float64, 1).is_err());
        assert!(requested_bytes(&DataType::Int64, usize::MAX).is_err());
        assert!(requested_bytes(&DataType::Utf8, usize::MAX).is_err());
    }
}
