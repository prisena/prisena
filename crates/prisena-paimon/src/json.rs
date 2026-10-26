//! One bounded Paimon declaration, with no I/O or row authority.
//!
//! The caller must prepay lexical scratch, serde/typed construction, errors and
//! retained owners before calling. These limits are not Complete provenance or
//! a complete P/W allowance. The outer capture debits all original documents
//! against MAX_AGGREGATE_JSON_BYTES before invoking either stateless parser.

use prisena_json::{JsonLimits, JsonStats};
use serde_json::{Map, Value};
use std::{collections::BTreeMap, fmt};

pub const MAX_JSON_DOCUMENT_BYTES: usize = 64 * 1024;
pub const MAX_AGGREGATE_JSON_BYTES: usize = 256 * 1024;
pub const MAX_JSON_NODES: usize = 4096;
pub const MAX_JSON_DEPTH: usize = 24;
pub const MAX_SCHEMA_FIELDS: usize = 512;
pub const MAX_OPTIONS: usize = 256;
pub const MAX_NAME_BYTES: usize = 255;
pub const MAX_REFERENCE_BYTES: usize = 255;
pub const MAX_TYPE_TEXT_BYTES: usize = 1024;
pub const MAX_STRING_BYTES: usize = 8192;
pub const MAX_JSON_WORK_STEPS: usize = 4 * 1024 * 1024;
const REJECTED_KEYS: [&str; 2] = [
    "$serde_json::private::RawValue",
    "$serde_json::private::Number",
];

#[derive(Clone, Debug, PartialEq)]
pub enum JsonError<E> {
    Interrupted(E),
    Preflight(prisena_json::JsonError<E>),
    Invalid {
        field: &'static str,
        reason: &'static str,
    },
    Limit(&'static str),
    UnsupportedVersion,
    UnsupportedConstructedType,
    IdMismatch {
        expected: i64,
        actual: i64,
    },
}

impl<E> fmt::Display for JsonError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(_) => f.write_str("Paimon JSON parsing interrupted"),
            Self::Preflight(_) => f.write_str("Paimon JSON failed bounded syntax admission"),
            Self::Invalid { field, reason } => write!(f, "Invalid Paimon {field}: {reason}"),
            Self::Limit(axis) => write!(f, "Paimon JSON {axis} limit exceeded"),
            Self::UnsupportedVersion => {
                f.write_str("Only observed Paimon JSON version 3 is admitted")
            }
            Self::UnsupportedConstructedType => {
                f.write_str("Unsupported Paimon constructed type declaration")
            }
            Self::IdMismatch { expected, actual } => write!(
                f,
                "Paimon document ID {actual} differs from selected filename ID {expected}"
            ),
        }
    }
}
impl<E: fmt::Debug> std::error::Error for JsonError<E> {}

/// Bounded original declaration; this is not an Arrow type or row capability.
#[derive(Clone, Debug, PartialEq)]
pub enum LogicalType {
    Scalar(String),
    Constructed(Value),
}
#[derive(Clone, Debug, PartialEq)]
pub struct SchemaField {
    pub id: i32,
    pub name: String,
    pub logical_type: LogicalType,
    pub description: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Schema {
    pub version: u8,
    pub id: i64,
    pub fields: Vec<SchemaField>,
    pub highest_field_id: i32,
    pub partition_keys: Vec<String>,
    pub primary_keys: Vec<String>,
    pub options: BTreeMap<String, String>,
    pub comment: Option<String>,
    pub time_millis: i64,
    pub admission: JsonStats,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestReference {
    pub name: String,
    pub declared_size: Option<i64>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub version: u8,
    pub id: i64,
    pub schema_id: i64,
    pub base_manifest_list: ManifestReference,
    pub delta_manifest_list: ManifestReference,
    pub changelog_manifest_list: Option<ManifestReference>,
    pub index_manifest: Option<String>,
    pub commit_user: String,
    pub commit_identifier: i64,
    pub commit_kind: String,
    pub time_millis: i64,
    pub total_record_count: Option<i64>,
    /// Signed physical delta: real compaction snapshots declare negative values.
    pub delta_record_count: Option<i64>,
    pub changelog_record_count: Option<i64>,
    pub next_row_id: Option<i64>,
    pub watermark: Option<i64>,
    pub uuid: Option<String>,
    pub writer_version: Option<String>,
    pub statistics: Option<String>,
    pub properties: BTreeMap<String, String>,
    pub log_offsets: BTreeMap<i32, i64>,
    pub admission: JsonStats,
}

fn invalid<E>(field: &'static str, reason: &'static str) -> JsonError<E> {
    JsonError::Invalid { field, reason }
}
fn check<E>(checkpoint: &mut impl FnMut() -> Result<(), E>) -> Result<(), JsonError<E>> {
    checkpoint().map_err(JsonError::Interrupted)
}
fn object<E>(value: Value, field: &'static str) -> Result<Map<String, Value>, JsonError<E>> {
    match value {
        Value::Object(value) => Ok(value),
        _ => Err(invalid(field, "expected an object")),
    }
}
fn take<E>(map: &mut Map<String, Value>, field: &'static str) -> Result<Value, JsonError<E>> {
    map.remove(field)
        .ok_or_else(|| invalid(field, "required property is absent"))
}
fn integer<E>(value: &Value, field: &'static str) -> Result<i64, JsonError<E>> {
    value
        .as_i64()
        .ok_or_else(|| invalid(field, "expected an exact signed 64-bit integer"))
}
fn nonnegative<E>(value: &Value, field: &'static str) -> Result<i64, JsonError<E>> {
    let value = integer(value, field)?;
    if value < 0 {
        return Err(invalid(field, "expected a nonnegative integer"));
    }
    Ok(value)
}
fn optional_integer<E>(
    map: &mut Map<String, Value>,
    field: &'static str,
    signed: bool,
) -> Result<Option<i64>, JsonError<E>> {
    match map.remove(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => if signed {
            integer(&value, field)
        } else {
            nonnegative(&value, field)
        }
        .map(Some),
    }
}
fn text<E>(
    value: Value,
    field: &'static str,
    max: usize,
    nonempty: bool,
) -> Result<String, JsonError<E>> {
    let Value::String(value) = value else {
        return Err(invalid(field, "expected a string"));
    };
    if value.len() > max {
        return Err(JsonError::Limit(field));
    }
    if nonempty && value.is_empty() {
        return Err(invalid(field, "string must not be empty"));
    }
    Ok(value)
}
fn optional_text<E>(
    map: &mut Map<String, Value>,
    field: &'static str,
    max: usize,
) -> Result<Option<String>, JsonError<E>> {
    match map.remove(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => text(value, field, max, false).map(Some),
    }
}
fn valid_name<E>(name: &str, field: &'static str) -> Result<(), JsonError<E>> {
    if name.is_empty() || name.len() > MAX_NAME_BYTES || name.chars().any(char::is_control) {
        return Err(invalid(
            field,
            "name must be nonempty, at most 255 UTF-8 bytes and contain no control characters",
        ));
    }
    Ok(())
}
/// A relative artifact name; the caller still owns no-follow member access.
pub fn validate_reference<E>(name: &str) -> Result<(), JsonError<E>> {
    if name.is_empty()
        || name.len() > MAX_REFERENCE_BYTES
        || matches!(name, "." | "..")
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(invalid(
            "artifact reference",
            "expected one ordinary ASCII basename of at most 255 bytes",
        ));
    }
    Ok(())
}

fn parse_document<E>(
    bytes: &[u8],
    expected_id: i64,
    checkpoint: &mut impl FnMut() -> Result<(), E>,
) -> Result<(Map<String, Value>, JsonStats), JsonError<E>> {
    check(checkpoint)?;
    if expected_id < 0 {
        return Err(invalid(
            "selected filename ID",
            "expected a nonnegative integer",
        ));
    }
    let limits = JsonLimits {
        max_input_bytes: MAX_JSON_DOCUMENT_BYTES,
        max_depth: MAX_JSON_DEPTH,
        max_nodes: MAX_JSON_NODES,
        max_string_bytes: MAX_STRING_BYTES,
        max_total_string_bytes: MAX_JSON_DOCUMENT_BYTES,
        max_container_items: 1024,
        max_total_container_items: MAX_JSON_NODES,
        max_number_bytes: 32,
        max_work_steps: MAX_JSON_WORK_STEPS,
    };
    let admission = prisena_json::preflight_with_rejected_keys(
        bytes,
        &limits,
        &REJECTED_KEYS,
        &mut *checkpoint,
    )
    .map_err(|error| match error {
        prisena_json::JsonError::Interrupted(error) => JsonError::Interrupted(error),
        error => JsonError::Preflight(error),
    })?;
    check(checkpoint)?;
    let value = serde_json::from_slice(bytes)
        .map_err(|_| invalid("document", "bounded JSON value is not representable"))?;
    check(checkpoint)?;
    let mut root = object(value, "document")?;
    // Only v3 is observed in the fixed Java 1.3.1/2.1.0 fixtures and official
    // Rust source. Old migration constants are not v1/v2 admission evidence.
    if integer(&take(&mut root, "version")?, "version")? != 3 {
        return Err(JsonError::UnsupportedVersion);
    }
    let actual = nonnegative(&take(&mut root, "id")?, "id")?;
    if actual != expected_id {
        return Err(JsonError::IdMismatch {
            expected: expected_id,
            actual,
        });
    }
    Ok((root, admission))
}
fn field_id<E>(value: &Value) -> Result<i32, JsonError<E>> {
    i32::try_from(nonnegative(value, "field id")?)
        .map_err(|_| invalid("field id", "expected a nonnegative signed 32-bit integer"))
}
fn observe_field<E>(
    field: &Map<String, Value>,
    ids: &mut Vec<i32>,
    checkpoint: &mut impl FnMut() -> Result<(), E>,
) -> Result<(), JsonError<E>> {
    check(checkpoint)?;
    if ids.len() >= MAX_SCHEMA_FIELDS {
        return Err(JsonError::Limit("aggregate schema fields"));
    }
    let id = field_id(
        field
            .get("id")
            .ok_or_else(|| invalid("field id", "required property is absent"))?,
    )?;
    if ids.contains(&id) {
        return Err(invalid("field id", "duplicate field ID across the schema"));
    }
    ids.push(id);
    let name = field
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("field name", "expected a string"))?;
    valid_name(name, "field name")?;
    if let Some(description) = field.get("description")
        && !description.is_null()
        && !description.is_string()
    {
        return Err(invalid("description", "expected a string or null"));
    }
    validate_type(
        field
            .get("type")
            .ok_or_else(|| invalid("field type", "required property is absent"))?,
        ids,
        checkpoint,
    )
}
fn validate_type<E>(
    value: &Value,
    ids: &mut Vec<i32>,
    checkpoint: &mut impl FnMut() -> Result<(), E>,
) -> Result<(), JsonError<E>> {
    check(checkpoint)?;
    match value {
        Value::String(value) => {
            if value.is_empty()
                || value.len() > MAX_TYPE_TEXT_BYTES
                || value.chars().any(char::is_control)
            {
                return Err(invalid("field type", "invalid bounded scalar declaration"));
            }
        }
        Value::Object(value) => {
            let kind = value
                .get("type")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("constructed type", "missing string type tag"))?;
            match kind.strip_suffix(" NOT NULL").unwrap_or(kind) {
                "ROW" => {
                    let fields = value
                        .get("fields")
                        .and_then(Value::as_array)
                        .ok_or_else(|| invalid("nested fields", "expected an array"))?;
                    for (index, field) in fields.iter().enumerate() {
                        let field = field
                            .as_object()
                            .ok_or_else(|| invalid("nested field", "expected an object"))?;
                        observe_field(field, ids, checkpoint)?;
                        for previous in &fields[..index] {
                            check(checkpoint)?;
                            if previous.get("name") == field.get("name") {
                                return Err(invalid(
                                    "nested field name",
                                    "duplicate sibling field name",
                                ));
                            }
                        }
                    }
                }
                "ARRAY" | "MULTISET" | "VECTOR" => {
                    validate_type(
                        value.get("element").ok_or_else(|| {
                            invalid("element type", "required property is absent")
                        })?,
                        ids,
                        checkpoint,
                    )?;
                    if kind.starts_with("VECTOR") {
                        let length = value.get("length").ok_or_else(|| {
                            invalid("vector length", "required property is absent")
                        })?;
                        if nonnegative(length, "vector length")? == 0 {
                            return Err(invalid(
                                "vector length",
                                "expected a positive declaration",
                            ));
                        }
                    }
                }
                "MAP" => {
                    for field in ["key", "value"] {
                        validate_type(
                            value.get(field).ok_or_else(|| {
                                invalid("map type", "key/value declaration is absent")
                            })?,
                            ids,
                            checkpoint,
                        )?;
                    }
                }
                _ => return Err(JsonError::UnsupportedConstructedType),
            }
        }
        _ => {
            return Err(invalid(
                "field type",
                "expected a scalar string or constructed type object",
            ));
        }
    }
    Ok(())
}
fn keys<E>(
    value: Value,
    field: &'static str,
    fields: &[SchemaField],
    checkpoint: &mut impl FnMut() -> Result<(), E>,
) -> Result<Vec<String>, JsonError<E>> {
    let Value::Array(values) = value else {
        return Err(invalid(field, "expected an array"));
    };
    if values.len() > MAX_SCHEMA_FIELDS {
        return Err(JsonError::Limit(field));
    }
    let mut result = Vec::with_capacity(values.len());
    for value in values {
        check(checkpoint)?;
        let name = text(value, field, MAX_NAME_BYTES, true)?;
        if !fields.iter().any(|entry| entry.name == name) {
            return Err(invalid(field, "key does not name a top-level field"));
        }
        if result.contains(&name) {
            return Err(invalid(field, "key names repeat"));
        }
        result.push(name);
    }
    Ok(result)
}
fn string_map<E>(
    value: Value,
    field: &'static str,
    checkpoint: &mut impl FnMut() -> Result<(), E>,
) -> Result<BTreeMap<String, String>, JsonError<E>> {
    let values = object(value, field)?;
    if values.len() > MAX_OPTIONS {
        return Err(JsonError::Limit(field));
    }
    let mut result = BTreeMap::new();
    for (name, value) in values {
        check(checkpoint)?;
        valid_name(&name, field)?;
        result.insert(name, text(value, field, MAX_STRING_BYTES, false)?);
    }
    Ok(result)
}

/// Parse exactly the Schema selected by its schema-N filename.
pub fn parse_schema<E>(
    bytes: &[u8],
    expected_id: i64,
    mut checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<Schema, JsonError<E>> {
    let (mut root, admission) = parse_document(bytes, expected_id, &mut checkpoint)?;
    let Value::Array(values) = take(&mut root, "fields")? else {
        return Err(invalid("fields", "expected an array"));
    };
    if values.is_empty() {
        return Err(invalid("fields", "schema must contain a field"));
    }
    if values.len() > MAX_SCHEMA_FIELDS {
        return Err(JsonError::Limit("aggregate schema fields"));
    }
    let mut fields: Vec<SchemaField> = Vec::with_capacity(values.len());
    let mut ids = Vec::with_capacity(values.len());
    for value in values {
        let mut field = object(value, "field")?;
        observe_field(&field, &mut ids, &mut checkpoint)?;
        let id = field_id(&take(&mut field, "id")?)?;
        let name = text(
            take(&mut field, "name")?,
            "field name",
            MAX_NAME_BYTES,
            true,
        )?;
        if fields.iter().any(|previous| previous.name == name) {
            return Err(invalid("field name", "duplicate sibling field name"));
        }
        let logical_type = match take(&mut field, "type")? {
            Value::String(value) => LogicalType::Scalar(value),
            value => LogicalType::Constructed(value),
        };
        let description = optional_text(&mut field, "description", MAX_STRING_BYTES)?;
        fields.push(SchemaField {
            id,
            name,
            logical_type,
            description,
        });
    }
    let highest_field_id = field_id(&take(&mut root, "highestFieldId")?)?;
    if ids.iter().any(|id| *id > highest_field_id) {
        return Err(invalid(
            "highestFieldId",
            "smaller than an admitted field ID",
        ));
    }
    let partition_keys = keys(
        take(&mut root, "partitionKeys")?,
        "partitionKeys",
        &fields,
        &mut checkpoint,
    )?;
    let primary_keys = keys(
        take(&mut root, "primaryKeys")?,
        "primaryKeys",
        &fields,
        &mut checkpoint,
    )?;
    let options = string_map(take(&mut root, "options")?, "options", &mut checkpoint)?;
    let comment = optional_text(&mut root, "comment", MAX_STRING_BYTES)?;
    let time_millis = nonnegative(&take(&mut root, "timeMillis")?, "timeMillis")?;
    check(&mut checkpoint)?;
    Ok(Schema {
        version: 3,
        id: expected_id,
        fields,
        highest_field_id,
        partition_keys,
        primary_keys,
        options,
        comment,
        time_millis,
        admission,
    })
}
fn manifest<E>(
    root: &mut Map<String, Value>,
    field: &'static str,
    size_field: &'static str,
    required: bool,
) -> Result<Option<ManifestReference>, JsonError<E>> {
    let name = optional_text(root, field, MAX_REFERENCE_BYTES)?;
    let declared_size = optional_integer(root, size_field, false)?;
    match name {
        Some(name) => {
            validate_reference(&name)?;
            Ok(Some(ManifestReference {
                name,
                declared_size,
            }))
        }
        None if required => Err(invalid(field, "required reference is absent")),
        None if declared_size.is_some() => Err(invalid(
            size_field,
            "size has no corresponding artifact reference",
        )),
        None => Ok(None),
    }
}
/// Parse exactly the Snapshot selected by its snapshot-N filename.
pub fn parse_snapshot<E>(
    bytes: &[u8],
    expected_id: i64,
    mut checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<Snapshot, JsonError<E>> {
    let (mut root, admission) = parse_document(bytes, expected_id, &mut checkpoint)?;
    if expected_id == 0 {
        return Err(invalid("snapshot id", "Paimon snapshots begin at one"));
    }
    let schema_id = nonnegative(&take(&mut root, "schemaId")?, "schemaId")?;
    let base_manifest_list = manifest(&mut root, "baseManifestList", "baseManifestListSize", true)?
        .ok_or_else(|| invalid("baseManifestList", "required reference is absent"))?;
    let delta_manifest_list = manifest(
        &mut root,
        "deltaManifestList",
        "deltaManifestListSize",
        true,
    )?
    .ok_or_else(|| invalid("deltaManifestList", "required reference is absent"))?;
    let changelog_manifest_list = manifest(
        &mut root,
        "changelogManifestList",
        "changelogManifestListSize",
        false,
    )?;
    let index_manifest = optional_text(&mut root, "indexManifest", MAX_REFERENCE_BYTES)?;
    if let Some(name) = &index_manifest {
        validate_reference(name)?;
    }
    let statistics = optional_text(&mut root, "statistics", MAX_REFERENCE_BYTES)?;
    if let Some(name) = &statistics {
        validate_reference(name)?;
    }
    let commit_user = text(
        take(&mut root, "commitUser")?,
        "commitUser",
        MAX_NAME_BYTES,
        true,
    )?;
    let commit_identifier = integer(&take(&mut root, "commitIdentifier")?, "commitIdentifier")?;
    let commit_kind = text(
        take(&mut root, "commitKind")?,
        "commitKind",
        MAX_NAME_BYTES,
        true,
    )?;
    let time_millis = nonnegative(&take(&mut root, "timeMillis")?, "timeMillis")?;
    let total_record_count = optional_integer(&mut root, "totalRecordCount", false)?;
    let delta_record_count = optional_integer(&mut root, "deltaRecordCount", true)?;
    let changelog_record_count = optional_integer(&mut root, "changelogRecordCount", false)?;
    let next_row_id = optional_integer(&mut root, "nextRowId", false)?;
    let watermark = optional_integer(&mut root, "watermark", true)?;
    let uuid = optional_text(&mut root, "uuid", MAX_NAME_BYTES)?;
    let writer_version = optional_text(&mut root, "writerVersion", MAX_NAME_BYTES)?;
    let properties = match root.remove("properties") {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(value) => string_map(value, "properties", &mut checkpoint)?,
    };
    let mut log_offsets = BTreeMap::new();
    if let Some(value) = root.remove("logOffsets").filter(|value| !value.is_null()) {
        let offsets = object(value, "logOffsets")?;
        if offsets.len() > MAX_OPTIONS {
            return Err(JsonError::Limit("logOffsets"));
        }
        for (key, value) in offsets {
            check(&mut checkpoint)?;
            let id = key.parse::<i32>().map_err(|_| {
                invalid(
                    "logOffsets key",
                    "expected a canonical nonnegative signed 32-bit integer",
                )
            })?;
            if id < 0 || id.to_string() != key {
                return Err(invalid(
                    "logOffsets key",
                    "expected a canonical nonnegative signed 32-bit integer",
                ));
            }
            log_offsets.insert(id, integer(&value, "logOffsets value")?);
        }
    }
    check(&mut checkpoint)?;
    Ok(Snapshot {
        version: 3,
        id: expected_id,
        schema_id,
        base_manifest_list,
        delta_manifest_list,
        changelog_manifest_list,
        index_manifest,
        commit_user,
        commit_identifier,
        commit_kind,
        time_millis,
        total_record_count,
        delta_record_count,
        changelog_record_count,
        next_row_id,
        watermark,
        uuid,
        writer_version,
        statistics,
        properties,
        log_offsets,
        admission,
    })
}

#[cfg(test)]
#[path = "json_tests.rs"]
mod tests;
