//! Pure original-W source requests before official flat parquet_read_plan/fixup.
//! No matching here grants mapping/source/row authority. Native authenticates
//! original metadata/Task and retains the same fee through all raw aliases.
//! Caller also preserves actual NoSubscriber/OFF and disabled-backtrace cohort.
use std::alloc::Layout;
use std::mem::{align_of, size_of};

use delta_kernel::engine::arrow_utils::ReorderIndex;
use delta_kernel::schema::{
    ColumnMetadataKey, DataType as KernelType, MetadataValue, StructField, StructType,
};
use deltalake_core::arrow::array::{
    ArrayRef, BinaryArray, BooleanArray, Int32Array, Int64Array, RecordBatch, StringArray,
};
use deltalake_core::arrow::buffer::Buffer;
use deltalake_core::arrow::datatypes::{DataType, Field, FieldRef, Fields};
use deltalake_core::delta_datafusion::native_layout;
use deltalake_core::parquet::arrow::PARQUET_FIELD_ID_META_KEY;
use deltalake_core::parquet::arrow::arrow_reader::ArrowReaderMetadata;

use super::range_reader::RangeError;
type Result<T> = std::result::Result<T, RangeError>;
fn invalid() -> RangeError {
    RangeError::Invalid("mapping quote closed flat profile")
}
fn add(a: usize, b: usize) -> Result<usize> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(RangeError::Invalid("mapping quote arithmetic"))
}
fn mul(a: usize, b: usize) -> Result<usize> {
    a.checked_mul(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(RangeError::Invalid("mapping quote arithmetic"))
}
fn sum(parts: impl IntoIterator<Item = usize>) -> Result<usize> {
    parts.into_iter().try_fold(0, add)
}
fn arc<T>() -> Result<usize> {
    native_layout::arc_bytes::<T>().map_err(|_| invalid())
}
fn exact<T>(n: usize) -> Result<usize> {
    mul(n, size_of::<T>())
}
/// Complete requested histories of empty Vec collect/push with locked RawVec
/// doubling/minimum, not an allocator observation or usable-capacity estimate.
fn growing<T>(n: usize) -> Result<usize> {
    if n == 0 || size_of::<T>() == 0 {
        return Ok(0);
    }
    let minimum = if size_of::<T>() == 1 {
        8
    } else if size_of::<T>() <= 1024 {
        4
    } else {
        1
    };
    exact::<T>(mul(4, n)?.max(minimum))
}
fn hash<T>(n: usize) -> Result<usize> {
    native_layout::hash_bytes(n, size_of::<T>(), align_of::<T>()).map_err(|_| invalid())
}
fn growing_hash<T>(n: usize) -> Result<usize> {
    if n == 0 {
        return Ok(0);
    }
    // Complete std insert-only growth, including metadata maps wider than the
    // requested field count. Initial usable3, then7/14/28/56/... for this source.
    let mut capacity = 3usize;
    let mut q = hash::<T>(n.min(capacity))?;
    while n > capacity {
        q = add(q, hash::<T>(add(capacity, 1)?)?)?;
        capacity = match capacity {
            3 => 7,
            7 => 14,
            _ => mul(capacity, 2)?,
        };
    }
    Ok(q)
}
fn field_slice(n: usize) -> Result<usize> {
    add(arc::<[FieldRef; 0]>()?, exact::<FieldRef>(n)?)
}
fn same(kernel: &KernelType, arrow: &DataType) -> bool {
    matches!(
        (kernel, arrow),
        (&KernelType::BOOLEAN, DataType::Boolean)
            | (&KernelType::INTEGER, DataType::Int32)
            | (&KernelType::LONG, DataType::Int64)
            | (&KernelType::STRING, DataType::Utf8)
            | (&KernelType::BINARY, DataType::Binary)
    )
}
fn scalar(arrow: &DataType) -> bool {
    matches!(
        arrow,
        DataType::Boolean | DataType::Int32 | DataType::Int64 | DataType::Utf8 | DataType::Binary
    )
}
fn id(field: &StructField) -> Option<i64> {
    match field.get_config_value(&ColumnMetadataKey::ParquetFieldId) {
        Some(MetadataValue::Number(n)) => Some(*n),
        _ => None,
    }
}
fn file_id(field: &Field) -> Option<i64> {
    field
        .metadata()
        .get(PARQUET_FIELD_ID_META_KEY)
        .and_then(|v| v.parse().ok())
}
fn quote_platform() -> bool {
    // Only the actual request types used below. The legacy global witness also
    // constrains unrelated Scalar/ArrayData layouts, which this path never
    // materializes. Preserve that older witness and qualify this cohort anew.
    cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) && size_of::<usize>() == 8
        && size_of::<String>() == 24
        && align_of::<StructField>() <= 8
        && native_layout::hash_bytes(1, size_of::<usize>(), align_of::<usize>()).is_ok()
}
fn requested_profile(requested: &StructType) -> Result<()> {
    if requested.num_fields() == 0 || requested.num_fields() > 16 || !quote_platform() {
        return Err(invalid());
    }
    for (i, f) in requested.fields().enumerate() {
        if f.name().is_empty()
            || !matches!(f.data_type(), KernelType::Primitive(_))
            || ![
                DataType::Boolean,
                DataType::Int32,
                DataType::Int64,
                DataType::Utf8,
                DataType::Binary,
            ]
            .iter()
            .any(|t| same(f.data_type(), t))
            || requested.fields().take(i).any(|old| {
                old.name() == f.name() || id(f).zip(id(old)).is_some_and(|(a, b)| a == b)
            })
        {
            return Err(invalid());
        }
        if let Some(value) = f.get_config_value(&ColumnMetadataKey::ParquetFieldId)
            && !matches!(value,MetadataValue::Number(n) if *n>0 && *n<=i64::from(i32::MAX))
        {
            return Err(invalid());
        }
        if f.metadata().iter().any(|(key, value)| {
            matches!(value, MetadataValue::Other(_))
                || [
                    ColumnMetadataKey::MetadataSpec,
                    ColumnMetadataKey::ColumnMappingNestedIds,
                    ColumnMetadataKey::ParquetFieldNestedIds,
                    ColumnMetadataKey::CurrentDefault,
                    ColumnMetadataKey::TypeChanges,
                ]
                .iter()
                .any(|excluded| key == excluded.as_ref())
        }) {
            return Err(invalid());
        }
    }
    Ok(())
}
fn selected_index(requested: &StructType, physical: &Field) -> Option<usize> {
    file_id(physical)
        .and_then(|physical_id| requested.fields().position(|f| id(f) == Some(physical_id)))
        .or_else(|| requested.fields().position(|f| f.name() == physical.name()))
}
/// Borrowed shape proof only. It mirrors the official ID-map/name fallback to
/// prove which scalar/missing constructor branches are reachable; it emits no
/// values/renamed schema, readplan or mapping authority.
struct Shape {
    missing: [bool; 16],
    matched: usize,
}
fn shape(requested: &StructType, fields: &Fields) -> Result<Shape> {
    requested_profile(requested)?;
    if fields.is_empty() || fields.len() > 16 {
        return Err(invalid());
    }
    let mut occurrences = [0usize; 16];
    for (i, physical) in fields.iter().enumerate() {
        if physical.name().is_empty()
            || !scalar(physical.data_type())
            || fields[..i].iter().any(|f| {
                f.name() == physical.name()
                    || file_id(f)
                        .zip(file_id(physical))
                        .is_some_and(|(a, b)| a == b)
            })
        {
            return Err(invalid());
        }
        let selected = selected_index(requested, physical);
        if let Some(index) = selected {
            let target = requested.fields().nth(index).ok_or_else(invalid)?;
            if !same(target.data_type(), physical.data_type()) {
                return Err(invalid());
            }
            occurrences[index] += 1;
            if occurrences[index] > 1 {
                return Err(invalid());
            }
        }
    }
    let mut answer = Shape {
        missing: [false; 16],
        matched: 0,
    };
    for (i, f) in requested.fields().enumerate() {
        answer.missing[i] = occurrences[i] == 0;
        if answer.missing[i] && !f.nullable {
            return Err(invalid());
        }
        answer.matched += usize::from(!answer.missing[i]);
    }
    Ok(answer)
}
/// Independent actual request families. Caller reserves total on its original
/// W BEFORE each corresponding official call; policy space is not an invoice.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Parts {
    pub indices: usize,
    pub ordering: usize,
    pub lookup_maps: usize,
    pub projection_mask: usize,
    pub variant_comparisons: usize,
    pub missing_fields: usize,
    pub input_clone: usize,
    pub input_struct: usize,
    pub reorder_controls: usize,
    pub null_arrays: usize,
    pub null_mask_wrappers: usize,
    pub schema_application: usize,
    pub field_metadata: usize,
    pub output_schema: usize,
    pub first_error: usize,
    // First official error's source-free Box; strings are the separate family.
    pub error_owner: usize,
}
impl Parts {
    pub(super) fn total(self) -> Result<usize> {
        sum([
            self.indices,
            self.ordering,
            self.lookup_maps,
            self.projection_mask,
            self.variant_comparisons,
            self.missing_fields,
            self.input_clone,
            self.input_struct,
            self.reorder_controls,
            self.null_arrays,
            self.null_mask_wrappers,
            self.schema_application,
            self.field_metadata,
            self.output_schema,
            self.first_error,
            self.error_owner,
        ])
    }
}
fn metadata(field: &StructField) -> Result<usize> {
    let mut q = growing_hash::<(String, String)>(field.metadata().len())?;
    for (key, value) in field.metadata() {
        q = add(
            q,
            if key == ColumnMetadataKey::ParquetFieldId.as_ref() {
                PARQUET_FIELD_ID_META_KEY.len()
            } else {
                key.len()
            },
        )?;
        q = add(
            q,
            match value {
                MetadataValue::String(v) => v.len(),
                // serde_json151::to_string -> to_vec starts with capacity128.
                // Every actual Number/Bool here fits that single source request.
                MetadataValue::Number(_) | MetadataValue::Boolean(_) => 128,
                MetadataValue::Other(_) => return Err(invalid()),
            },
        )?;
    }
    Ok(q)
}
fn field(field: &StructField) -> Result<usize> {
    add(arc::<Field>()?, field.name().len())
}
fn variant_comparison() -> Result<usize> {
    // get_indices constructs DataType::unshredded_variant for EACH matched
    // scalar comparison. schema! uses a growing Vec of two StructFields, then
    // new_unchecked builds one2-entry IndexMap (first table4 / Vec capacity3),
    // independent name/key clones + "struct", and a Box<StructType>. No Lazy.
    if align_of::<StructField>() > 8 {
        return Err(invalid());
    }
    let stride = add(
        add(size_of::<usize>(), size_of::<String>())?,
        size_of::<StructField>(),
    )?;
    sum([
        growing::<StructField>(2)?,
        hash::<usize>(2)?,
        mul(3, stride)?,
        2 * ("metadata".len() + "value".len()),
        "struct".len(),
        size_of::<StructType>(),
    ])
}
pub(super) fn plan(requested: &StructType, actual: &ArrowReaderMetadata) -> Result<Parts> {
    let fields = actual.schema().fields();
    let descriptor = actual.parquet_schema();
    if fields.len() != descriptor.num_columns()
        || descriptor
            .root_schema()
            .get_fields()
            .iter()
            .any(|f| !f.is_primitive())
    {
        return Err(invalid());
    }
    let s = shape(requested, fields)?;
    let n = requested.num_fields();
    let mut q = Parts {
        error_owner: super::range_reader::mapping_failure_owner_bytes(),
        indices: growing::<usize>(s.matched)?,
        ordering: exact::<ReorderIndex>(n)?,
        lookup_maps: hash::<&String>(n)?,
        variant_comparisons: mul(s.matched, variant_comparison()?)?,
        ..Parts::default()
    };
    if fields.iter().any(|f| file_id(f).is_some()) {
        q.lookup_maps = add(
            q.lookup_maps,
            growing_hash::<(i64, &String)>(requested.fields().filter(|f| id(f).is_some()).count())?,
        )?;
    }
    if s.matched != descriptor.num_columns() {
        q.projection_mask = add(
            exact::<usize>(s.matched)?,
            exact::<bool>(descriptor.num_columns())?,
        )?;
    }
    for (i, f) in requested.fields().enumerate() {
        if s.missing[i] {
            q.missing_fields = add(q.missing_fields, field(f)?)?;
            q.field_metadata = add(q.field_metadata, metadata(f)?)?;
        }
    }
    q.total()?;
    Ok(q)
}
fn array_layout(ty: &DataType) -> Result<Layout> {
    Ok(match ty {
        DataType::Boolean => Layout::new::<BooleanArray>(),
        DataType::Int32 => Layout::new::<Int32Array>(),
        DataType::Int64 => Layout::new::<Int64Array>(),
        DataType::Utf8 => Layout::new::<StringArray>(),
        DataType::Binary => Layout::new::<BinaryArray>(),
        _ => return Err(invalid()),
    })
}
fn typed_arc(ty: &DataType) -> Result<usize> {
    let layout = array_layout(ty)?;
    Layout::new::<[usize; 2]>()
        .extend(layout)
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| invalid())
}
fn null_array(ty: &DataType, rows: usize) -> Result<usize> {
    let bits = add(rows, 7)? / 8;
    let (payload, buffers) = match ty {
        DataType::Boolean => (bits, 1),
        DataType::Int32 => (mul(rows, 4)?, 1),
        DataType::Int64 => (mul(rows, 8)?, 1),
        DataType::Utf8 | DataType::Binary => (mul(add(rows, 1)?, 4)?, 2),
        _ => return Err(invalid()),
    };
    let header = native_layout::arrow_buffer_owner_bytes().map_err(|_| invalid())?;
    // ArrayData::new_null: exact zeroed payloads, validity, Vec<Buffer> and
    // one Bytes owner for EVERY buffer including the zero-byte value buffer.
    sum([
        typed_arc(ty)?,
        payload,
        bits,
        mul(buffers + 1, header)?,
        exact::<Buffer>(buffers)?,
    ])
}
fn formatted(literal: usize, args: usize) -> Result<usize> {
    // fmt initial<=2*literal; RawVec doubling complete request sum <=4max.
    mul(4, mul(2, literal)?.max(add(literal, args)?))
}
fn first_error(requested: &StructType, raw: &RecordBatch) -> Result<usize> {
    let mut q = 0;
    // apply_schema's ID conflict is preserved as an actual official failure.
    // No error stringification, anyhow/source Box or generic diagnostic margin.
    for (index, f) in requested.fields().enumerate() {
        let Some((source_index, source)) = raw
            .schema_ref()
            .fields()
            .iter()
            .enumerate()
            .find(|(_, source)| selected_index(requested, source) == Some(index))
        else {
            // A genuinely missing field was proven nullable before construction.
            continue;
        };
        if !f.nullable && raw.column(source_index).null_count() > 0 {
            let debug_name = add(mul(6, f.name().len())?, 2)?;
            q = q.max(formatted(
                "Found unmasked nulls for non-nullable StructArray field ".len(),
                debug_name,
            )?);
        }
        if let (Some(target_id), Some(input)) =
            (id(f), source.metadata().get(PARQUET_FIELD_ID_META_KEY))
        {
            let target_digits = target_id.ilog10() as usize + 1;
            if input.parse::<i64>() != Ok(target_id) || input.len() != target_digits {
                q = q.max(formatted(
                    "Field '': input field ID  conflicts with target field ID ".len(),
                    sum([f.name().len(), input.len(), target_digits])?,
                )?);
            }
        }
    }
    Ok(q)
}
pub(super) fn batch(requested: &StructType, raw: &RecordBatch) -> Result<Parts> {
    let s = shape(requested, raw.schema_ref().fields())?;
    if raw.num_rows() > 256 {
        return Err(invalid());
    }
    let n = requested.num_fields();
    let mut q = Parts {
        error_owner: super::range_reader::mapping_failure_owner_bytes(),
        // Caller explicitly invokes fixup(raw.clone()) while retaining original
        // HeldRangeBatch. Its new columns Vec is distinct from batch.into's Vec.
        input_clone: exact::<ArrayRef>(raw.num_columns())?,
        input_struct: exact::<ArrayRef>(raw.num_columns())?,
        reorder_controls: sum([
            exact::<Option<(FieldRef, ArrayRef)>>(n)?,
            growing::<FieldRef>(n)?,
            growing::<ArrayRef>(n)?,
            field_slice(n)?,
        ])?,
        // Flat root has no parent nulls. NullBuffer::union(None,child) only
        // Arc-clones validity. Each scalar to_data does allocate a Buffer Vec,
        // and make_array creates a fresh typed Array Arc, even for no reorder.
        null_mask_wrappers: growing::<ArrayRef>(n)?,
        schema_application: sum([
            exact::<ArrayRef>(n)?,
            growing::<Field>(n)?,
            growing::<ArrayRef>(n)?,
            growing::<FieldRef>(n)?,
            field_slice(n)?,
        ])?,
        output_schema: arc::<deltalake_core::arrow::datatypes::Schema>()?,
        first_error: first_error(requested, raw)?,
        ..Parts::default()
    };
    for (i, f) in requested.fields().enumerate() {
        let ty = match *f.data_type() {
            KernelType::BOOLEAN => DataType::Boolean,
            KernelType::INTEGER => DataType::Int32,
            KernelType::LONG => DataType::Int64,
            KernelType::STRING => DataType::Utf8,
            KernelType::BINARY => DataType::Binary,
            _ => return Err(invalid()),
        };
        if s.missing[i] {
            q.null_arrays = add(q.null_arrays, null_array(&ty, raw.num_rows())?)?;
        }
        let buffers = if matches!(ty, DataType::Utf8 | DataType::Binary) {
            2
        } else {
            1
        };
        q.null_mask_wrappers = add(
            q.null_mask_wrappers,
            add(typed_arc(&ty)?, exact::<Buffer>(buffers)?)?,
        )?;
        q.schema_application = add(q.schema_application, field(f)?)?;
        q.field_metadata = add(q.field_metadata, metadata(f)?)?;
    }
    q.total()?;
    Ok(q)
}

#[cfg(test)]
mod tests {
    use super::super::query_validation::tests::{Requests, observed};
    use super::*;
    use delta_kernel::engine::arrow_utils::{fixup_parquet_read, parquet_read_plan};
    use deltalake_core::arrow::datatypes::Schema;
    use deltalake_core::parquet::arrow::arrow_reader::ArrowReaderOptions;
    use deltalake_core::parquet::file::metadata::{FileMetaData, ParquetMetaData};
    use deltalake_core::parquet::schema::{parser::parse_message_type, types::SchemaDescriptor};
    use std::sync::Arc;
    fn requested(nullable: bool, missing: bool) -> Arc<StructType> {
        let mut fields = vec![
            StructField::new("physical_x", KernelType::LONG, nullable).add_metadata([
                (
                    ColumnMetadataKey::ParquetFieldId.as_ref().to_owned(),
                    MetadataValue::Number(7),
                ),
                (
                    ColumnMetadataKey::ColumnMappingId.as_ref().to_owned(),
                    MetadataValue::Number(7),
                ),
                (
                    ColumnMetadataKey::ColumnMappingPhysicalName
                        .as_ref()
                        .to_owned(),
                    MetadataValue::String("physical_x".into()),
                ),
            ]),
        ];
        if missing {
            fields.push(StructField::nullable("added", KernelType::STRING));
        }
        Arc::new(StructType::try_new(fields).unwrap())
    }
    fn metadata() -> ArrowReaderMetadata {
        let descriptor = Arc::new(SchemaDescriptor::new(Arc::new(
            parse_message_type("message source { OPTIONAL INT64 stored_x = 7; }").unwrap(),
        )));
        let metadata = Arc::new(ParquetMetaData::new(
            FileMetaData::new(1, 0, None, None, descriptor, None),
            vec![],
        ));
        ArrowReaderMetadata::try_new(
            metadata,
            ArrowReaderOptions::new().with_skip_arrow_metadata(true),
        )
        .unwrap()
    }
    fn raw(name: &str, id: i32) -> RecordBatch {
        let field = Field::new(name, DataType::Int64, true)
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), id.to_string())].into());
        RecordBatch::try_new(
            Arc::new(Schema::new(vec![field])),
            vec![Arc::new(Int64Array::from(vec![Some(1), None, Some(3)]))],
        )
        .unwrap()
    }
    #[test]
    fn original_flat_plan_and_fixup_quotes_allocate_zero_and_cover_named_actual_source_requests() {
        let requested = requested(true, true);
        let metadata = metadata();
        let raw = raw("stored_x", 7);
        let (p, read) = observed(|| plan(&requested, &metadata));
        assert_eq!(read, Requests::default());
        let p = p.unwrap();
        assert!(p.variant_comparisons > 0 && p.missing_fields > 0);
        let ((ordering, mask), read) =
            observed(|| parquet_read_plan(&requested, &metadata).unwrap());
        assert!(read.bytes <= p.total().unwrap());
        assert!(mask.is_none());
        let (q, read) = observed(|| batch(&requested, &raw));
        assert_eq!(read, Requests::default());
        let q = q.unwrap();
        assert!(q.null_arrays > 0 && q.field_metadata > 0 && q.null_mask_wrappers > 0);
        let (output, read) = observed(|| {
            fixup_parquet_read(raw.clone(), &ordering, None, None, Some(&requested)).unwrap()
        });
        assert!(read.bytes <= q.total().unwrap(), "{read:?}; {q:?}");
        let output = output.record_batch();
        assert_eq!(output.num_rows(), 3);
        assert_eq!(output.schema().field(0).name(), "physical_x");
        assert_eq!(output.column(0).null_count(), 1);
        assert_eq!(output.column(1).null_count(), 3);
    }
    #[test]
    fn all_missing_optional_with_real_carrier_has_actual_null_payload_quote() {
        let requested = Arc::new(
            StructType::try_new([StructField::nullable("added", KernelType::STRING)]).unwrap(),
        );
        let metadata = metadata();
        let raw = raw("carrier", 7);
        let p = plan(&requested, &metadata).unwrap();
        assert!(p.projection_mask > 0 && p.missing_fields > 0);
        let (ordering, _) = parquet_read_plan(&requested, &metadata).unwrap();
        let q = batch(&requested, &raw).unwrap();
        let output =
            fixup_parquet_read(raw.clone(), &ordering, None, None, Some(&requested)).unwrap();
        assert_eq!(output.record_batch().num_rows(), 3);
        assert_eq!(output.record_batch().column(0).null_count(), 3);
        assert!(q.null_arrays > 0);
    }
    #[test]
    fn actual_required_null_and_conflicting_id_failures_have_separate_prequoted_payloads() {
        for (nullable, name, id) in [(false, "stored_x", 7), (true, "physical_x", 9)] {
            let requested = requested(nullable, false);
            let raw = raw(name, id);
            let quote = batch(&requested, &raw).unwrap();
            assert!(quote.first_error > 0);
            // Metadata name/ID is a trusted fixture here; native separately
            // authenticates actual helper metadata/Task before this call.
            let descriptor = Arc::new(SchemaDescriptor::new(Arc::new(
                parse_message_type(&format!(
                    "message source {{ OPTIONAL INT64 {name} = {id}; }}"
                ))
                .unwrap(),
            )));
            let metadata = Arc::new(ParquetMetaData::new(
                FileMetaData::new(1, 0, None, None, descriptor, None),
                vec![],
            ));
            let metadata = ArrowReaderMetadata::try_new(
                metadata,
                ArrowReaderOptions::new().with_skip_arrow_metadata(true),
            )
            .unwrap();
            let (ordering, _) = parquet_read_plan(&requested, &metadata).unwrap();
            let error = match fixup_parquet_read(raw, &ordering, None, None, Some(&requested)) {
                Ok(_) => panic!("actual malformed null/id must retain official failure"),
                Err(e) => e,
            };
            let message = error.to_string();
            assert!(
                if nullable {
                    message.contains("conflicts with target field ID")
                } else {
                    message.contains("Found unmasked nulls")
                },
                "{message}"
            );
        }
    }
    #[test]
    fn quote_rejects_casts_required_missing_nested_and_arithmetic_without_materializing() {
        let raw = raw("stored_x", 7);
        for requested in [
            StructType::try_new([StructField::nullable("stored_x", KernelType::INTEGER)]).unwrap(),
            StructType::try_new([StructField::not_null("absent", KernelType::LONG)]).unwrap(),
            StructType::try_new([StructField::nullable(
                "nested",
                KernelType::try_struct_type([StructField::nullable("child", KernelType::LONG)])
                    .unwrap(),
            )])
            .unwrap(),
        ] {
            let (result, read) = observed(|| batch(&requested, &raw));
            assert!(result.is_err());
            assert_eq!(read, Requests::default());
        }
        assert!(mul(usize::MAX, 2).is_err());
        assert!(
            Parts {
                indices: usize::MAX,
                ..Parts::default()
            }
            .total()
            .is_err()
        );
    }
}
