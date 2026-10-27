//! Original-account quote for the actual official checked Manifest constructor.
//!
//! Source: inventoried iceberg0.10.1 manifest/checked_records.rs, _serde.rs,
//! values/serde.rs and datum.rs; Apache0.22 serde/de.rs and the existing
//! source-qualified locked collection policy. No reader/DTO/Datum/error is
//! constructed by this borrowed guard. No source or row authority is granted.
use std::alloc::Layout;
use std::sync::Arc;

use apache_avro::{Schema as WriterSchema, types::Value};
use iceberg::spec::checked_records::requested_layouts::{NamedLayout, constructor_layouts};
use iceberg::spec::{
    Datum, FormatVersion, ManifestEntry, ManifestFile, ManifestMetadata, PrimitiveType, Type,
};

use super::dimensions::dimensions;
use super::layout_math as m;

/// Explicit intermediate compatibility limits, separate from Complete/source
/// limits. Known bound IDs are at most the16 admitted flat primitive fields.
pub const MAX_PRIMITIVE_FIELDS: usize = 16;
pub const MAX_METRIC_ENTRIES: usize = 16;
/// Existing Complete metadata-record ceiling, not a new source authority.
pub const MAX_RECORDS: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unsupported {
    Version,
    Records,
    Writer,
    Shape,
    Required,
    Range,
    Partition,
    Parent,
    Lineage,
    Schema,
    FileFormat,
    MetricShape,
    MetricDuplicate,
    MetricCount,
    MetricLimit,
    EvolvedBound,
    BoundRepresentation,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Unsupported(Unsupported),
    Arithmetic,
}
impl From<m::Overflow> for Error {
    fn from(_: m::Overflow) -> Self {
        Self::Arithmetic
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Quote {
    pub entry_vector: usize,
    pub output_reference_vector: usize,
    pub output_arcs: usize,
    pub dto_arrays: usize,
    pub raw_record_vectors: usize,
    pub raw_partition_projection: usize,
    pub metric_maps: usize,
    pub copied_field_names: usize,
    pub copied_payload: usize,
    pub datum_payload: usize,
    pub key_metadata_copy: usize,
    pub format_lowercase: usize,
    /// Actual local partition StructType construction plus its name cache used
    /// by RawLiteral conversion; the legacy field name is preserved for callers.
    /// Existing input-schema caches have their earlier constructor payment.
    pub new_schema_cache_bytes: usize,
    pub typed_partition_stores: usize,
    pub total: usize,
}
fn unsupported<T>(why: Unsupported) -> Result<T, Error> {
    Err(Error::Unsupported(why))
}
fn named(values: &[NamedLayout], name: &str) -> Result<Layout, Error> {
    values
        .iter()
        .find(|value| value.name == name)
        .map(|value| value.layout)
        .ok_or(Error::Arithmetic)
}
fn larger(a: Layout, b: Layout) -> Layout {
    if a.size() >= b.size() { a } else { b }
}

// These two fixed-error borrowed traversals deliberately do not call the
// official validators: those would allocate typed failures before original q.
fn writer(value: &WriterSchema, depth: usize) -> Result<(), Error> {
    if depth > 64 {
        return unsupported(Unsupported::Writer);
    }
    match value {
        WriterSchema::Null
        | WriterSchema::Boolean
        | WriterSchema::Int
        | WriterSchema::Long
        | WriterSchema::Float
        | WriterSchema::Double
        | WriterSchema::Bytes
        | WriterSchema::String => Ok(()),
        WriterSchema::Array(array) => writer(&array.items, depth + 1),
        WriterSchema::Record(record) => {
            for (index, field) in record.fields.iter().enumerate() {
                if record.fields[..index]
                    .iter()
                    .any(|prior| prior.name == field.name)
                {
                    return unsupported(Unsupported::Writer);
                }
                writer(&field.schema, depth + 1)?;
            }
            Ok(())
        }
        WriterSchema::Union(union) => {
            let variants = union.variants();
            if variants.len() != 2
                || variants.iter().any(|v| matches!(v, WriterSchema::Union(_)))
                || variants
                    .iter()
                    .filter(|v| matches!(v, WriterSchema::Null))
                    .count()
                    != 1
            {
                return unsupported(Unsupported::Writer);
            }
            for value in variants {
                writer(value, depth + 1)?;
            }
            Ok(())
        }
        _ => unsupported(Unsupported::Writer),
    }
}
fn shape(value: &Value, schema: &WriterSchema, depth: usize) -> Result<(), Error> {
    if depth > 64 {
        return unsupported(Unsupported::Shape);
    }
    match (value, schema) {
        (Value::Null, WriterSchema::Null)
        | (Value::Boolean(_), WriterSchema::Boolean)
        | (Value::Int(_), WriterSchema::Int)
        | (Value::Long(_), WriterSchema::Long)
        | (Value::Float(_), WriterSchema::Float)
        | (Value::Double(_), WriterSchema::Double)
        | (Value::String(_), WriterSchema::String)
        | (Value::Bytes(_), WriterSchema::Bytes) => Ok(()),
        (Value::Record(values), WriterSchema::Record(record)) => {
            if values.len() != record.fields.len() {
                return unsupported(Unsupported::Shape);
            }
            for ((name, value), field) in values.iter().zip(&record.fields) {
                if *name != field.name {
                    return unsupported(Unsupported::Shape);
                }
                shape(value, &field.schema, depth + 1)?;
            }
            Ok(())
        }
        (Value::Array(values), WriterSchema::Array(array)) => {
            for value in values {
                shape(value, &array.items, depth + 1)?;
            }
            Ok(())
        }
        (Value::Union(index, value), WriterSchema::Union(union)) => {
            let variant = union
                .variants()
                .get(*index as usize)
                .ok_or(Error::Unsupported(Unsupported::Shape))?;
            shape(value, variant, depth + 1)
        }
        _ => unsupported(Unsupported::Shape),
    }
}
fn unwrapped(mut value: &Value) -> &Value {
    while let Value::Union(_, inner) = value {
        value = inner;
    }
    value
}
fn fields(value: &Value) -> Result<&[(String, Value)], Error> {
    match unwrapped(value) {
        Value::Record(fields) => Ok(fields),
        _ => unsupported(Unsupported::Shape),
    }
}
fn field<'a>(values: &'a [(String, Value)], name: &str) -> Option<&'a Value> {
    values
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| unwrapped(value))
}
fn required<'a>(values: &'a [(String, Value)], name: &str) -> Result<&'a Value, Error> {
    field(values, name).ok_or(Error::Unsupported(Unsupported::Required))
}
fn optional<'a>(values: &'a [(String, Value)], name: &str) -> Option<&'a Value> {
    field(values, name).filter(|value| !matches!(value, Value::Null))
}
fn integer(value: &Value) -> Result<i64, Error> {
    match unwrapped(value) {
        Value::Int(value) => Ok(i64::from(*value)),
        Value::Long(value) => Ok(*value),
        _ => unsupported(Unsupported::Shape),
    }
}
fn integer32(value: &Value) -> Result<i32, Error> {
    i32::try_from(integer(value)?).map_err(|_| Error::Unsupported(Unsupported::Range))
}
fn optional_integer(values: &[(String, Value)], name: &str, narrow: bool) -> Result<(), Error> {
    if let Some(value) = optional(values, name) {
        if narrow {
            let _ = integer32(value)?;
        } else {
            let _ = integer(value)?;
        }
    }
    Ok(())
}
fn optional_array<'a>(
    values: &'a [(String, Value)],
    name: &str,
) -> Result<Option<&'a [Value]>, Error> {
    match optional(values, name) {
        None => Ok(None),
        Some(Value::Array(values)) => Ok(Some(values)),
        _ => unsupported(Unsupported::Shape),
    }
}
fn schema(metadata: &ManifestMetadata) -> Result<(), Error> {
    let fields = metadata.schema.as_struct().fields();
    if fields.len() > MAX_PRIMITIVE_FIELDS {
        return unsupported(Unsupported::Schema);
    }
    for (index, field) in fields.iter().enumerate() {
        if field.id <= 0
            || fields[..index]
                .iter()
                .any(|prior| prior.id == field.id || prior.name == field.name)
        {
            return unsupported(Unsupported::Schema);
        }
        if !matches!(
            field.field_type.as_ref(),
            Type::Primitive(
                PrimitiveType::Boolean
                    | PrimitiveType::Int
                    | PrimitiveType::Long
                    | PrimitiveType::Float
                    | PrimitiveType::Double
                    | PrimitiveType::String
                    | PrimitiveType::Binary
            )
        ) {
            return unsupported(Unsupported::Schema);
        }
    }
    Ok(())
}
fn bound(bytes: &[u8], primitive: &PrimitiveType) -> Result<usize, Error> {
    match primitive {
        // Preserve the official boolean conversion: only exactly[0] is false;
        // all other byte representations are true. Do not invent width rules.
        PrimitiveType::Boolean => Ok(0),
        PrimitiveType::Int | PrimitiveType::Float if bytes.len() == 4 => Ok(0),
        PrimitiveType::Long | PrimitiveType::Double if matches!(bytes.len(), 4 | 8) => Ok(0),
        PrimitiveType::String => {
            std::str::from_utf8(bytes)
                .map_err(|_| Error::Unsupported(Unsupported::BoundRepresentation))?;
            Ok(bytes.len())
        }
        PrimitiveType::Binary => Ok(bytes.len()),
        _ => unsupported(Unsupported::BoundRepresentation),
    }
}
#[derive(Default)]
struct Terms {
    projection: usize,
    metric_maps: usize,
    datum_payload: usize,
    key_copy: usize,
    lowercase: usize,
    partition: usize,
}
fn metric(
    values: &[(String, Value)],
    name: &str,
    metadata: &ManifestMetadata,
    bounds: bool,
    terms: &mut Terms,
) -> Result<(), Error> {
    let Some(values) = optional_array(values, name)? else {
        return Ok(());
    };
    if values.len() > MAX_METRIC_ENTRIES {
        return unsupported(Unsupported::MetricLimit);
    }
    for (index, value) in values.iter().enumerate() {
        let item = fields(value).map_err(|_| Error::Unsupported(Unsupported::MetricShape))?;
        let key = integer32(required(item, "key")?)?;
        for prior in &values[..index] {
            if integer32(required(fields(prior)?, "key")?)? == key {
                return unsupported(Unsupported::MetricDuplicate);
            }
        }
        let value = required(item, "value")?;
        if bounds {
            let Value::Bytes(bytes) = value else {
                return unsupported(Unsupported::MetricShape);
            };
            // Unknown/reserved IDs would enter metadata_columns' fixed Lazies
            // or construct-and-drop an official Error. This initial family
            // explicitly refuses them BEFORE those calls, never as corruption.
            let field = metadata
                .schema
                .field_by_id(key)
                .ok_or(Error::Unsupported(Unsupported::EvolvedBound))?;
            let Type::Primitive(primitive) = field.field_type.as_ref() else {
                return unsupported(Unsupported::Schema);
            };
            let bytes = bound(bytes, primitive)?;
            // checked_records validates a temporary Datum; parse_bytes_entry
            // later makes the actual Datum. Each owns its String/Binary copy.
            terms.datum_payload = m::add(terms.datum_payload, m::mul(bytes, 2)?)?;
        } else if integer(value)? < 0 {
            return unsupported(Unsupported::MetricCount);
        }
    }
    let element = if bounds {
        Layout::new::<(i32, Datum)>()
    } else {
        Layout::new::<(i32, u64)>()
    };
    terms.metric_maps = m::add(terms.metric_maps, m::hash(values.len(), element)?)?;
    Ok(())
}
fn entry(
    value: &Value,
    metadata: &ManifestMetadata,
    raw_record: Layout,
    terms: &mut Terms,
) -> Result<(), Error> {
    let values = fields(value)?;
    if !(0..=2).contains(&integer32(required(values, "status")?)?) {
        return unsupported(Unsupported::Range);
    }
    match metadata.format_version {
        FormatVersion::V1 => {
            let _ = integer(required(values, "snapshot_id")?)?;
        }
        FormatVersion::V2 => {
            for name in ["snapshot_id", "sequence_number", "file_sequence_number"] {
                optional_integer(values, name, false)?;
            }
        }
        FormatVersion::V3 => return unsupported(Unsupported::Version),
    }
    let values = fields(required(values, "data_file")?)?;
    if let Some(value) = field(values, "content")
        && !(0..=2).contains(&integer32(value)?)
    {
        return unsupported(Unsupported::Range);
    }
    if !matches!(required(values, "file_path")?, Value::String(_)) {
        return unsupported(Unsupported::Shape);
    }
    let Value::String(format) = required(values, "file_format")? else {
        return unsupported(Unsupported::FileFormat);
    };
    if !["avro", "orc", "parquet", "puffin"]
        .iter()
        .any(|known| format.eq_ignore_ascii_case(known))
    {
        return unsupported(Unsupported::FileFormat);
    }
    // Known formats are ASCII. The successful upstream to_lowercase creates
    // a real fresh String; use the locked requested-sum byte-Vec envelope.
    terms.lowercase = m::add(
        terms.lowercase,
        m::vector(format.len(), Layout::new::<u8>())?,
    )?;
    for name in ["record_count", "file_size_in_bytes"] {
        if integer(required(values, name)?)? < 0 {
            return unsupported(Unsupported::Range);
        }
    }
    match required(values, "partition")? {
        Value::Null if metadata.partition_spec.fields().is_empty() => (),
        Value::Record(fields) => {
            // The REAL RawLiteral project_by_name preserves target field order,
            // drops unknown writer names and fills missing optional slots NULL.
            // Its slow path owns a map + output raw-entry Vec + cloned target
            // names. Charging these even on the exact-order fast path is an
            // explicit source branch upper, not an unrelated envelope.
            terms.projection = m::add(terms.projection, m::hash(fields.len(), raw_record)?)?;
            let n = metadata.partition_spec.fields().len();
            terms.projection = m::add(terms.projection, m::vector(n, raw_record)?)?;
            let typed = Layout::new::<Option<iceberg::spec::Literal>>();
            // Result's GenericShunt preserves SourceIter/InPlaceIterable.
            // Locked std can reuse this raw entry Vec ONLY for equal alignments
            // and source-size>=destination-size (one-to-one Map). That branch
            // may request shrink<=its source backing; otherwise a new typed Vec
            // is allocated. Price that real branch independently of raw DTO and
            // projection stores. The final unadvanced Vec IntoIter->Struct
            // then reuses the completed Vec with no second request.
            let converted =
                if raw_record.align() == typed.align() && raw_record.size() >= typed.size() {
                    m::vector(n, raw_record)?
                } else {
                    m::vector(n, typed)?
                };
            terms.partition = m::add(terms.partition, converted)?;
            for p in metadata.partition_spec.fields() {
                terms.projection = m::add(terms.projection, p.name.len())?;
                let source = metadata
                    .schema
                    .as_struct()
                    .fields()
                    .iter()
                    .find(|f| f.id == p.source_id)
                    .ok_or(Error::Unsupported(Unsupported::Partition))?;
                let value = field(fields, &p.name).map(unwrapped);
                let valid = matches!(
                    (source.field_type.as_ref(), value),
                    (_, None | Some(Value::Null))
                        | (
                            Type::Primitive(PrimitiveType::Boolean),
                            Some(Value::Boolean(_))
                        )
                        | (Type::Primitive(PrimitiveType::Int), Some(Value::Int(_)))
                        | (Type::Primitive(PrimitiveType::Long), Some(Value::Long(_)))
                        | (
                            Type::Primitive(PrimitiveType::Double),
                            Some(Value::Double(_))
                        )
                        | (
                            Type::Primitive(PrimitiveType::String),
                            Some(Value::String(_))
                        )
                );
                if !valid {
                    return unsupported(Unsupported::Partition);
                }
            }
        }
        _ => return unsupported(Unsupported::Partition),
    }
    for name in [
        "column_sizes",
        "value_counts",
        "null_value_counts",
        "nan_value_counts",
    ] {
        metric(values, name, metadata, false, terms)?;
    }
    for name in ["lower_bounds", "upper_bounds"] {
        metric(values, name, metadata, true, terms)?;
    }
    match optional(values, "key_metadata") {
        Some(Value::Bytes(bytes)) => terms.key_copy = m::add(terms.key_copy, bytes.len())?,
        None => (),
        _ => return unsupported(Unsupported::Shape),
    }
    for (name, narrow) in [("split_offsets", false), ("equality_ids", true)] {
        if let Some(values) = optional_array(values, name)? {
            for value in values {
                if narrow {
                    let _ = integer32(value)?;
                } else {
                    let _ = integer(value)?;
                }
            }
        }
    }
    optional_integer(values, "sort_order_id", true)?;
    for name in ["content_offset", "content_size_in_bytes"] {
        optional_integer(values, name, false)?;
    }
    if optional(values, "referenced_data_file")
        .is_some_and(|value| !matches!(value, Value::String(_)))
    {
        return unsupported(Unsupported::Shape);
    }
    if optional(values, "first_row_id").is_some() {
        return unsupported(Unsupported::Lineage);
    }
    Ok(())
}

/// Positive q for the ENTIRE actual checked_records::manifest call on this
/// guarded source family. Existing metadata/Schema/Values and caller errors
/// have their independent original payments; no additional body copy is made.
///
/// Both v1/v2, either nullable order, actual parent occurrence inheritance,
/// unpartitioned or admitted finite Identity target, flat0..16 primitive schema, all six bounded metric
/// arrays and typed Datum conversions, optional keys/offsets/equality/ref-path
/// fields and dropped writer partition fields are supported. The fixed-error
/// borrowed guards exclude every reachable official typed Err branch before
/// constructing it. Unknown bound IDs, other nonempty specs, V3 lineage and wider
/// representations remain explicit intermediate unsupported inputs.
///
/// The admitted Identity path separately pays its typed Struct conversion and
/// first StructType name lookup. No metadata_columns Lazy, V1-list resolver,
/// Schema/Datum error/backtrace, formatter or FileIO/cache is reachable here.
pub fn quote(
    writer_schema: &WriterSchema,
    metadata: &ManifestMetadata,
    values: &[Value],
    parent: &ManifestFile,
) -> Result<Quote, Error> {
    if values.len() > MAX_RECORDS {
        return unsupported(Unsupported::Records);
    }
    if !matches!(
        metadata.format_version,
        FormatVersion::V1 | FormatVersion::V2
    ) {
        return unsupported(Unsupported::Version);
    }
    if parent.first_row_id.is_some() {
        return unsupported(Unsupported::Lineage);
    }
    if parent.partition_spec_id != metadata.partition_spec.spec_id()
        || parent.content != metadata.content
    {
        return unsupported(Unsupported::Parent);
    }
    let partition = super::identity_partition::spec(&metadata.partition_spec, &metadata.schema)
        .map_err(|_| Error::Unsupported(Unsupported::Partition))?;
    let partition_type_stores = m::add(
        super::identity_partition::derived_type(partition, false).map_err(|_| Error::Arithmetic)?,
        super::identity_partition::name_cache(partition).map_err(|_| Error::Arithmetic)?,
    )?;
    schema(metadata)?;
    if !matches!(writer_schema, WriterSchema::Record(_)) {
        return unsupported(Unsupported::Writer);
    }
    writer(writer_schema, 0)?;
    let layouts = constructor_layouts();
    let raw_record = named(&layouts.raw_literal, "RawRequiredEntry")?;
    let raw_list = named(&layouts.raw_literal, "RawListEntry")?;
    let mut terms = Terms::default();
    for value in values {
        shape(value, writer_schema, 0)?;
        entry(value, metadata, raw_record, &mut terms)?;
    }
    let d = dimensions(values).map_err(|_| Error::Arithmetic)?;
    // Each input Array becomes at most one typed DTO/RawLiteral Vec. The
    // reflected maximum element Layout covers count/bound/offset/equality and
    // arbitrary already-admitted RawLiteral arrays in dropped partition data.
    let array_element = larger(
        larger(
            named(&layouts.manifest_dtos, "I64Entry")?,
            named(&layouts.manifest_dtos, "BytesEntry")?,
        ),
        larger(larger(Layout::new::<i64>(), Layout::new::<i32>()), raw_list),
    );
    let dto_arrays = m::mul(d.array_growth_slots, array_element.size())?;
    let raw_record_vectors = m::mul(d.record_growth_slots, raw_record.size())?;
    let entry_vector = m::vector(values.len(), Layout::new::<ManifestEntry>())?;
    let output_reference_vector = m::vector(values.len(), Layout::new::<Arc<ManifestEntry>>())?;
    let output_arcs = m::mul(values.len(), m::arc(Layout::new::<ManifestEntry>())?)?;
    // Apache RecordDeserializer next_key_seed clones EVERY field name,
    // including ignored fields and RawLiteral/metric children. RawLiteral keys
    // then move that same String; no second key copy is invented or omitted.
    let copied_field_names = d.field_name_bytes;
    let copied_payload = d.payload_bytes;
    let total = m::sum(&[
        entry_vector,
        output_reference_vector,
        output_arcs,
        dto_arrays,
        raw_record_vectors,
        terms.projection,
        terms.metric_maps,
        copied_field_names,
        copied_payload,
        terms.datum_payload,
        terms.key_copy,
        terms.lowercase,
        terms.partition,
        partition_type_stores,
    ])?;
    Ok(Quote {
        entry_vector,
        output_reference_vector,
        output_arcs,
        dto_arrays,
        raw_record_vectors,
        raw_partition_projection: terms.projection,
        metric_maps: terms.metric_maps,
        copied_field_names,
        copied_payload,
        datum_payload: terms.datum_payload,
        key_metadata_copy: terms.key_copy,
        format_lowercase: terms.lowercase,
        new_schema_cache_bytes: partition_type_stores,
        typed_partition_stores: terms.partition,
        total,
    })
}
