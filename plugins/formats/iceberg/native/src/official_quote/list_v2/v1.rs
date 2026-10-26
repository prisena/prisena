//! Canonical V1 normalization only: no alternate resolver/decoder or warmup.
use super::*;
use apache_avro::schema_equality::{SchemataEq, StructFieldEq};

pub(super) fn quote(schema: &Schema, values: &[Value], canonical: &Schema) -> Result<Quote, Error> {
    // Exactly the existing upstream default implementation, called directly on
    // stack for this pure guard. The real Schema Eq still runs in checked_records.
    if !(StructFieldEq {
        include_attributes: false,
    })
    .compare(schema, canonical)
    {
        return unsupported(Unsupported::Writer);
    }
    writer(schema, 0)?;
    for value in values {
        shape(value, schema, 0)?;
        let fields = fields(value)?;
        if !matches!(
            unwrapped(required(fields, "manifest_path")?),
            Value::String(_)
        ) {
            return unsupported(Unsupported::Shape);
        }
        let _ = i64_field(fields, "manifest_length")?;
        let _ = i64_field(fields, "added_snapshot_id")?;
        let _ = i32_field(fields, "partition_spec_id")?;
        for name in [
            "added_data_files_count",
            "existing_data_files_count",
            "deleted_data_files_count",
        ] {
            if let Some(value) = optional(fields, name)? {
                let value = integer(value)?;
                if !(0..=i64::from(i32::MAX)).contains(&value) {
                    return unsupported(Unsupported::Range);
                }
            }
        }
        for name in [
            "added_rows_count",
            "existing_rows_count",
            "deleted_rows_count",
        ] {
            if let Some(value) = optional(fields, name)?
                && integer(value)? < 0
            {
                return unsupported(Unsupported::Range);
            }
        }
        if let Some(value) = optional(fields, "partitions")? {
            let Value::Array(values) = value else {
                return unsupported(Unsupported::Optional);
            };
            for value in values {
                summary(value)?;
            }
        }
        if optional(fields, "key_metadata")?.is_some_and(|v| !matches!(v, Value::Bytes(_))) {
            return unsupported(Unsupported::Optional);
        }
    }
    let d = dimensions(values)?;
    let layouts = constructor_layouts();
    let dto = layouts
        .manifest_list_dtos
        .iter()
        .find(|v| v.name == "ManifestFileV1")
        .ok_or(Error::Arithmetic)?
        .layout;
    let dto_root = vector(values.len(), dto)?;
    let output_root = vector(values.len(), Layout::new::<ManifestFile>())?;
    let summary_vectors = mul(d.array_growth_slots, std::mem::size_of::<FieldSummary>())?;
    let copied_payload = d.payload_bytes;
    let copied_field_names = d.field_name_bytes;
    let total = [
        dto_root,
        output_root,
        summary_vectors,
        copied_payload,
        copied_field_names,
    ]
    .into_iter()
    .try_fold(0, add)?;
    Ok(Quote {
        dto_root,
        output_root,
        summary_vectors,
        copied_payload,
        copied_field_names,
        total,
    })
}
