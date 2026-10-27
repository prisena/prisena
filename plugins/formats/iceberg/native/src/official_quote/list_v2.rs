//! Complete input-owned V2 list normalization quote for the guarded semantic
//! subset. The exact actual writer and already Complete/funded Values are
//! borrowed; no parser, source, cache, DTO, error String or global is built.
//! This quote does not pay the original Values or grant source/row authority.
use super::dimensions::{Dimensions, Refusal, dimensions};
use apache_avro::{Schema, types::Value};
use iceberg::spec::checked_records::requested_layouts::constructor_layouts;
use iceberg::spec::{FieldSummary, FormatVersion, ManifestFile};
use std::alloc::Layout;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unsupported {
    Version,
    Writer,
    Shape,
    Required,
    Range,
    Optional,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Unsupported(Unsupported),
    Arithmetic,
}
impl From<Refusal> for Error {
    fn from(_: Refusal) -> Self {
        Self::Arithmetic
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Quote {
    pub dto_root: usize,
    pub output_root: usize,
    pub summary_vectors: usize,
    pub copied_payload: usize,
    pub copied_field_names: usize,
    pub total: usize,
}
fn unsupported<T>(why: Unsupported) -> Result<T, Error> {
    Err(Error::Unsupported(why))
}
fn add(a: usize, b: usize) -> Result<usize, Error> {
    a.checked_add(b)
        .filter(|&n| n <= isize::MAX as usize)
        .ok_or(Error::Arithmetic)
}
fn mul(a: usize, b: usize) -> Result<usize, Error> {
    a.checked_mul(b)
        .filter(|&n| n <= isize::MAX as usize)
        .ok_or(Error::Arithmetic)
}
fn vector(n: usize, t: Layout) -> Result<usize, Error> {
    if n == 0 || t.size() == 0 {
        return Ok(0);
    }
    let minimum = if t.size() == 1 {
        8
    } else if t.size() <= 1024 {
        4
    } else {
        1
    };
    // Fresh geometric allocation requests sum below twice final capacity;
    // c_final <= max(minimum,2*n). min-capacity request is counted once.
    mul(mul(n, 4)?.max(minimum), t.size())
}
fn writer(schema: &Schema, depth: usize) -> Result<(), Error> {
    if depth > 64 {
        return unsupported(Unsupported::Writer);
    }
    match schema {
        Schema::Null
        | Schema::Boolean
        | Schema::Int
        | Schema::Long
        | Schema::Float
        | Schema::Double
        | Schema::Bytes
        | Schema::String => Ok(()),
        Schema::Array(a) => writer(&a.items, depth + 1),
        Schema::Record(r) => {
            for (i, f) in r.fields.iter().enumerate() {
                if r.fields[..i].iter().any(|prior| prior.name == f.name) {
                    return unsupported(Unsupported::Writer);
                }
                writer(&f.schema, depth + 1)?;
            }
            Ok(())
        }
        Schema::Union(u) => {
            let branches = u.variants();
            if branches.len() != 2
                || branches
                    .iter()
                    .filter(|s| matches!(s, Schema::Null))
                    .count()
                    != 1
            {
                return unsupported(Unsupported::Writer);
            }
            for s in branches {
                writer(s, depth + 1)?
            }
            Ok(())
        }
        _ => unsupported(Unsupported::Writer),
    }
}
fn shape(value: &Value, schema: &Schema, depth: usize) -> Result<(), Error> {
    if depth > 64 {
        return unsupported(Unsupported::Shape);
    }
    match (value, schema) {
        (Value::Null, Schema::Null)
        | (Value::Boolean(_), Schema::Boolean)
        | (Value::Int(_), Schema::Int)
        | (Value::Long(_), Schema::Long)
        | (Value::Float(_), Schema::Float)
        | (Value::Double(_), Schema::Double)
        | (Value::Bytes(_), Schema::Bytes)
        | (Value::String(_), Schema::String) => Ok(()),
        (Value::Record(values), Schema::Record(record)) => {
            if values.len() != record.fields.len() {
                return unsupported(Unsupported::Shape);
            }
            for ((name, v), field) in values.iter().zip(&record.fields) {
                if *name != field.name {
                    return unsupported(Unsupported::Shape);
                }
                shape(v, &field.schema, depth + 1)?;
            }
            Ok(())
        }
        (Value::Array(values), Schema::Array(array)) => {
            for v in values {
                shape(v, &array.items, depth + 1)?
            }
            Ok(())
        }
        (Value::Union(index, value), Schema::Union(union)) => {
            let s = union
                .variants()
                .get(*index as usize)
                .ok_or(Error::Unsupported(Unsupported::Shape))?;
            shape(value, s, depth + 1)
        }
        _ => unsupported(Unsupported::Shape),
    }
}
fn unwrapped(mut value: &Value) -> &Value {
    while let Value::Union(_, inner) = value {
        value = inner
    }
    value
}
fn fields(value: &Value) -> Result<&[(String, Value)], Error> {
    match unwrapped(value) {
        Value::Record(f) => Ok(f),
        _ => unsupported(Unsupported::Shape),
    }
}
fn field<'a>(fields: &'a [(String, Value)], name: &str) -> Option<&'a Value> {
    fields.iter().find(|(key, _)| key == name).map(|(_, v)| v)
}
fn required<'a>(fields: &'a [(String, Value)], name: &str) -> Result<&'a Value, Error> {
    field(fields, name).ok_or(Error::Unsupported(Unsupported::Required))
}
fn integer(v: &Value) -> Result<i64, Error> {
    match unwrapped(v) {
        Value::Int(n) => Ok(i64::from(*n)),
        Value::Long(n) => Ok(*n),
        _ => unsupported(Unsupported::Shape),
    }
}
fn i64_field(f: &[(String, Value)], name: &str) -> Result<i64, Error> {
    integer(required(f, name)?)
}
fn i32_field(f: &[(String, Value)], name: &str) -> Result<i32, Error> {
    i32::try_from(i64_field(f, name)?).map_err(|_| Error::Unsupported(Unsupported::Range))
}
fn aliases_nonnegative(f: &[(String, Value)], new: &str, old: &str) -> Result<(), Error> {
    let value = match (field(f, new), field(f, old)) {
        (Some(v), None) | (None, Some(v)) => v,
        _ => return unsupported(Unsupported::Required),
    };
    let n = integer(value)?;
    if !(0..=i64::from(i32::MAX)).contains(&n) {
        return unsupported(Unsupported::Range);
    }
    Ok(())
}
fn optional<'a>(f: &'a [(String, Value)], name: &str) -> Result<Option<&'a Value>, Error> {
    match field(f, name) {
        None => Ok(None),
        Some(Value::Union(_, inner)) => match inner.as_ref() {
            Value::Null => Ok(None),
            v => Ok(Some(v)),
        },
        _ => unsupported(Unsupported::Optional),
    }
}
fn summary(value: &Value) -> Result<(), Error> {
    let f = fields(value)?;
    if !matches!(unwrapped(required(f, "contains_null")?), Value::Boolean(_)) {
        return unsupported(Unsupported::Shape);
    }
    if optional(f, "contains_nan")?.is_some_and(|v| !matches!(v, Value::Boolean(_))) {
        return unsupported(Unsupported::Optional);
    }
    for name in ["lower_bound", "upper_bound"] {
        if optional(f, name)?.is_some_and(|v| !matches!(v, Value::Bytes(_))) {
            return unsupported(Unsupported::Optional);
        }
    }
    Ok(())
}
fn entry(value: &Value) -> Result<(), Error> {
    let f = fields(value)?;
    if !matches!(unwrapped(required(f, "manifest_path")?), Value::String(_)) {
        return unsupported(Unsupported::Shape);
    }
    for name in ["manifest_length", "added_snapshot_id"] {
        let _ = i64_field(f, name)?;
    }
    let _ = i32_field(f, "partition_spec_id")?;
    // These three upstream V2 defaults are real; absent fields are not invented
    // into Values. Present values must be convertible to their actual DTO type.
    if let Some(v) = field(f, "content")
        && !(0..=1).contains(&integer(v)?)
    {
        return unsupported(Unsupported::Range);
    }
    for name in ["sequence_number", "min_sequence_number"] {
        if let Some(v) = field(f, name) {
            let _ = integer(v)?;
        }
    }
    for (new, old) in [
        ("added_files_count", "added_data_files_count"),
        ("existing_files_count", "existing_data_files_count"),
        ("deleted_files_count", "deleted_data_files_count"),
    ] {
        aliases_nonnegative(f, new, old)?;
    }
    for name in [
        "added_rows_count",
        "existing_rows_count",
        "deleted_rows_count",
    ] {
        if i64_field(f, name)? < 0 {
            return unsupported(Unsupported::Range);
        }
    }
    if let Some(v) = optional(f, "partitions")? {
        let Value::Array(values) = v else {
            return unsupported(Unsupported::Optional);
        };
        for value in values {
            summary(value)?
        }
    }
    if optional(f, "key_metadata")?.is_some_and(|v| !matches!(v, Value::Bytes(_))) {
        return unsupported(Unsupported::Optional);
    }
    Ok(())
}
/// A positive, source-derived requested-sum envelope (therefore also a live
/// old+new peak bound) of the entire actual official V2 checked-list call.
///
/// All official Result::Err branches are excluded BEFORE constructing them by
/// the borrowed writer/shape/semantic guard: V3, missing fields, bad union
/// Option shape, invalid content and integer conversion failures. This is an
/// explicit intermediate supported-input subset, never a corruption label.
/// Unknown fields retain writer shape and use the official ignored visitor.
/// Original callback errors and source/Value owners retain their own permits.
/// No canonical V1 Lazy, resolver, regex, Datum, schema cache, anyhow or
/// Iceberg Error constructor is reachable in this V2 success source family.
pub fn quote(schema: &Schema, values: &[Value], version: FormatVersion) -> Result<Quote, Error> {
    if version != FormatVersion::V2 {
        return unsupported(Unsupported::Version);
    }
    if !matches!(schema, Schema::Record(_)) {
        return unsupported(Unsupported::Writer);
    }
    writer(schema, 0)?;
    for value in values {
        shape(value, schema, 0)?;
        entry(value)?;
    }
    let d: Dimensions = dimensions(values)?;
    let layouts = constructor_layouts();
    let dto = layouts
        .manifest_list_dtos
        .iter()
        .find(|v| v.name == "ManifestFileV2")
        .ok_or(Error::Arithmetic)?
        .layout;
    let dto_root = vector(values.len(), dto)?;
    let output_root = vector(values.len(), Layout::new::<ManifestFile>())?;
    let summary_vectors = mul(d.array_growth_slots, std::mem::size_of::<FieldSummary>())?;
    // serde/de.rs RecordDeserializer::next_key_seed CLONES each actual field
    // name, including ignored fields and nested records. No free key visitor.
    let copied_field_names = d.field_name_bytes;
    let copied_payload = d.payload_bytes;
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

mod v1;
/// Canonical V1 source family, using the already funded original canonical
/// schema. This pure guard uses upstream's default structural comparator and
/// does not touch Schema PartialEq's permanent OnceLock or initialize a Lazy.
pub fn quote_v1(schema: &Schema, values: &[Value], canonical: &Schema) -> Result<Quote, Error> {
    v1::quote(schema, values, canonical)
}
