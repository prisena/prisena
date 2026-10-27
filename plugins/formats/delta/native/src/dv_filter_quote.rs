//! Original-batch bound for Arrow59.3's official DV Boolean selection/filter.
//! This does not decode, trust Add stats, or grant a source. The caller reserves
//! it from the authenticated input batch's W before invoking the core transform.
use super::*;
use deltalake_core::arrow::array::ArrayData;
use std::mem::size_of;

fn product(a: usize, b: usize) -> Result<usize, RangeError> {
    a.checked_mul(b)
        .ok_or(RangeError::Invalid("DV filter arithmetic"))
}
fn rounded64(n: usize) -> Result<usize, RangeError> {
    Ok(sum(n, 63)? & !63)
}
fn growing<T>(n: usize) -> Result<usize, RangeError> {
    if n == 0 {
        return Ok(0);
    }
    // Vec collect/Result shunt: minimum4 (8 for byte), doubling. Before a
    // growth old<n, new<=2*max(n,minimum); old+new<=3*max(n,minimum).
    let minimum = if size_of::<T>() == 1 { 8 } else { 4 };
    product(product(3, n.max(minimum))?, size_of::<T>())
}
fn arc<T>() -> Result<usize, RangeError> {
    native_layout::arc_bytes::<T>().map_err(|_| RangeError::Invalid("DV filter Layout"))
}
pub(super) fn requested_bytes(input: &RecordBatch) -> Result<usize, RangeError> {
    let rows = input.num_rows();
    if rows > 256 || input.num_columns() > 18 {
        return Err(RangeError::Invalid(
            "DV filter original physical batch extent",
        ));
    }
    let bits = rounded64(sum(rows, 7)? / 8)?;
    let header = native_layout::arrow_buffer_owner_bytes()
        .map_err(|_| RangeError::Invalid("DV filter buffer Layout"))?;
    // exec.rs Result<BooleanArray> -> BooleanArray::from_iter -> BooleanBuilder
    // Extend first collects Vec<Option<bool>>, creates two trusted-len bitmaps,
    // then appends to its initially empty value builder. Its non-null validity
    // builder stays lazy. Three distinct buffers are not one reusable margin.
    let selection = sum(
        sum(
            growing::<Option<bool>>(rows)?,
            product(3, sum(bits, header)?)?,
        )?,
        growing::<Buffer>(1)?,
    )?; // BooleanBuilder::finish's add_buffer Vec

    // FilterBuilder::optimize owns either exact Vec<usize>[count], or growing
    // Vec<(usize,usize)> of true runs. Both are bounded by actual input rows.
    let indices = product(rows, size_of::<usize>())?;
    let slices = growing::<(usize, usize)>(rows)?;
    let mut total = sum(selection, indices.max(slices))?;
    // FilterPredicate Result<Vec<ArrayRef>> may use the Result-shunt growth
    // path. Each per-column branch below has a distinct actual Array Arc.
    total = sum(total, growing::<ArrayRef>(input.num_columns())?)?;
    for array in input.columns() {
        let (array_controls, payload, buffers, empty_controls) = match array.data_type() {
            DataType::Boolean => (arc::<BooleanArray>()?, bits, 1, 0),
            DataType::Int32 => (arc::<Int32Array>()?, rounded64(product(rows, 4)?)?, 1, 0),
            DataType::Int64 => (arc::<Int64Array>()?, rounded64(product(rows, 8)?)?, 1, 0),
            DataType::Utf8 => {
                let source = array
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .ok_or(RangeError::Invalid("DV filter UTF8 array"))?;
                let offsets = source.value_offsets();
                let span = usize::try_from(offsets[rows] - offsets[0])
                    .map_err(|_| RangeError::Invalid("DV filter UTF8 span"))?;
                // FilterBytes reserves its selected byte total exactly once;
                // selected slices are disjoint and cannot exceed this real span.
                // The None strategy instead creates a real empty offset buffer
                // with MutableBuffer's64B request and a two-Buffer metadata Vec.
                (
                    arc::<StringArray>()?,
                    sum(product(sum(rows, 1)?, 4)?, span)?,
                    2,
                    64,
                )
            }
            DataType::Binary => {
                let source = array
                    .as_any()
                    .downcast_ref::<BinaryArray>()
                    .ok_or(RangeError::Invalid("DV filter Binary array"))?;
                let offsets = source.value_offsets();
                let span = usize::try_from(offsets[rows] - offsets[0])
                    .map_err(|_| RangeError::Invalid("DV filter Binary span"))?;
                (
                    arc::<BinaryArray>()?,
                    sum(product(sum(rows, 1)?, 4)?, span)?,
                    2,
                    64,
                )
            }
            DataType::Dictionary(key, value)
                if **key == DataType::UInt16 && **value == DataType::Utf8 =>
            {
                // Partial filter copies keys and Arc-clones existing dictionary
                // values. None/new_empty creates its own StringArray, offsets,
                // child ArrayData slot and Buffer metadata; two boxed DataTypes
                // are owned by the dictionary in either path.
                (
                    arc::<DictionaryArray<UInt16Type>>()?,
                    rounded64(product(rows, 2)?)?,
                    1,
                    sum(
                        sum(arc::<StringArray>()?, 64)?,
                        sum(
                            size_of::<ArrayData>(),
                            sum(
                                sum(product(2, size_of::<Buffer>())?, product(3, header)?)?,
                                product(2, size_of::<DataType>())?,
                            )?,
                        )?,
                    )?,
                )
            }
            _ => {
                return Err(RangeError::Invalid(
                    "DV filter flat original scalar profile",
                ));
            }
        };
        // filter_nulls can copy one validity bitmap. It is absent for the
        // generated file-id/ordinal, but included when the real source is null.
        let validity = if array.null_count() != 0 {
            sum(bits, header)?
        } else {
            0
        };
        // The None branch also allocates a Buffer metadata Vec (primitive1,
        // byte2); this is independent of payload and Array/Buffer owners.
        let buffer_vec = product(buffers, size_of::<Buffer>())?;
        // None/new_empty constructs a transient NullBuffer(0), including its
        // zero-payload Buffer owner, even when this original array has no nulls.
        total = sum(total, header)?;
        total = sum(
            total,
            sum(
                sum(array_controls, payload)?,
                sum(
                    validity,
                    sum(product(buffers, header)?, sum(buffer_vec, empty_controls)?)?,
                )?,
            )?,
        )?;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltalake_core::arrow::datatypes::{Field, Schema};
    #[test]
    fn real_byte_spans_and_physical_extent_are_separate_dimensions() {
        let schema = Arc::new(Schema::new(vec![Field::new("s", DataType::Utf8, true)]));
        let short = RecordBatch::try_new(
            schema.clone(),
            vec![Arc::new(StringArray::from(vec![Some("a"), None]))],
        )
        .unwrap();
        let long = RecordBatch::try_new(
            schema,
            vec![Arc::new(StringArray::from(vec![
                Some("a".repeat(1025)),
                None,
            ]))],
        )
        .unwrap();
        assert_eq!(
            requested_bytes(&long).unwrap() - requested_bytes(&short).unwrap(),
            1024
        );
        let schema = Arc::new(Schema::new(vec![Field::new("i", DataType::Int64, false)]));
        let oversized =
            RecordBatch::try_new(schema, vec![Arc::new(Int64Array::from(vec![1; 257]))]).unwrap();
        assert!(requested_bytes(&oversized).is_err());
    }
}
