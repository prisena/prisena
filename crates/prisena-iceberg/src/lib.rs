//! A deliberately small JSON-only metadata admission path. No filesystem,
//! catalogs, manifests, OCF, data readers, or source authority live here.
//!
//! One immutable tree retains every admitted declaration, including unknown
//! fields. Accessors borrow that tree; projections never clone its collections.

pub mod snapshot_recipe;

use std::fmt;
use std::mem::size_of;

pub use prisena_json::JsonError;
use prisena_json::{JsonLimits, JsonStats};
use serde_json::{Map, Value};

pub const MAX_METADATA_BYTES: usize = 64 * 1024;
pub const MAX_JSON_NODES: usize = 4096;
pub const MAX_CONTAINER_ITEMS: usize = 256;
pub const MAX_JSON_DEPTH: usize = 24;
/// Covers the shared preflight's decoded keys/geometric key-index scratch.
/// Every key/item requires source grammar bytes (the Delta lexical policy).
pub const LEXICAL_WORKING_BYTES: u64 = MAX_METADATA_BYTES as u64 * 256;
/// The immutable Value tree and semantic validation scratch have a distinct
/// node/string policy, checked before serde_json constructs any collection.
pub const SEMANTIC_WORKING_BYTES: u64 = 16 * 1024 * 1024;

const JSON_NODE_ALLOWANCE: u64 = 2048;

// Reject known serde Value representation keys before construction. These are
// caller-local input restrictions, independent of the selected feature mode.
const REJECTED_VALUE_REPRESENTATION_KEYS: [&str; 2] = [
    "$serde_json::private::RawValue",
    "$serde_json::private::Number",
];
// Match the locked serde_json BTreeMap and feature-unified preserve_order
// IndexMap policy used by Delta. Number lexemes are bounded to 32 bytes.
const _: () = assert!(
    size_of::<String>() <= 24
        && 11 * (size_of::<String>() + size_of::<Value>()) + 12 * size_of::<usize>() + 64 <= 2048
        && 4 * (size_of::<String>() + size_of::<Value>() + size_of::<usize>() + 16) + 64 <= 2048
);

#[derive(Debug)]
pub enum IcebergError<E> {
    Interrupted(E),
    Json(JsonError<E>),
    Invalid(&'static str),
    Unsupported(&'static str),
    Allowance,
}
impl<E: fmt::Display> fmt::Display for IcebergError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(e) => write!(f, "Iceberg metadata admission interrupted: {e}"),
            Self::Json(e) => e.fmt(f),
            Self::Invalid(reason) => write!(f, "Invalid Iceberg metadata: {reason}"),
            Self::Unsupported(reason) => write!(f, "Unsupported Iceberg metadata: {reason}"),
            Self::Allowance => f.write_str("Iceberg metadata storage allowance exceeded"),
        }
    }
}
impl<E: fmt::Debug + fmt::Display> std::error::Error for IcebergError<E> {}

/// Owns one immutable, preflighted metadata tree. Its allowance is independent
/// of raw source ownership, which stays with the caller's captured input.
#[derive(Debug)]
pub struct IcebergInspection {
    metadata: Value,
    stats: JsonStats,
    format_version: u32,
    current_schema_id: Option<i64>,
    current_snapshot_id: Option<i64>,
}
impl IcebergInspection {
    pub fn metadata(&self) -> &Map<String, Value> {
        self.metadata.as_object().expect("admitted object")
    }
    pub fn format_version(&self) -> u32 {
        self.format_version
    }
    pub fn current_schema_id(&self) -> Option<i64> {
        self.current_schema_id
    }
    /// This optional value alone does not distinguish an absent declaration
    /// from explicit null or -1. Use `current_snapshot_declaration` for that
    /// evidence. None never establishes a table row count.
    pub fn current_snapshot_id(&self) -> Option<i64> {
        self.current_snapshot_id
    }
    pub fn current_snapshot_declaration(&self) -> CurrentSnapshotDeclaration {
        match self.metadata().get("current-snapshot-id") {
            None => CurrentSnapshotDeclaration::NotDeclared,
            Some(Value::Null) => CurrentSnapshotDeclaration::ExplicitNull,
            Some(value) if value.as_i64() == Some(-1) => CurrentSnapshotDeclaration::ExplicitNone,
            Some(_) => self.current_snapshot_id.map_or(
                CurrentSnapshotDeclaration::NotDeclared,
                CurrentSnapshotDeclaration::Selected,
            ),
        }
    }
    pub fn stats(&self) -> JsonStats {
        self.stats
    }
    /// Independently audit surviving String/Vec capacities and the immutable
    /// map's policy nodes. This never reuses the construction quote or grants
    /// mutation of a private serde_json Map's unobservable spare capacity.
    pub fn semantic_retained_allowance(&self) -> Option<u64> {
        (size_of::<Self>() as u64).checked_add(value_retained_allowance(&self.metadata)?)
    }
    pub fn array(&self, key: &str) -> &[Value] {
        self.metadata()
            .get(key)
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }
    pub fn schemas(&self) -> &[Value] {
        if let Some(Value::Array(schemas)) = self.metadata().get("schemas") {
            schemas
        } else {
            std::slice::from_ref(&self.metadata()["schema"])
        }
    }
    pub fn properties(&self) -> Option<&Map<String, Value>> {
        self.metadata().get("properties").and_then(Value::as_object)
    }
}

/// Caller must reserve max(LEXICAL_WORKING_BYTES, SEMANTIC_WORKING_BYTES)
/// before invoking this function and retain that payment through construction.
/// The lexical tree is dropped before DOM construction. Every interrupt returns
/// its original caller value; no parser error can disguise cancellation.
pub fn inspect<E>(
    bytes: &[u8],
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<IcebergInspection, IcebergError<E>> {
    inspect_with_funding(bytes, checkpoint, |_, _| Ok(()))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AllocationPhase {
    Lexical,
    Semantic,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CurrentSnapshotDeclaration {
    NotDeclared,
    ExplicitNull,
    ExplicitNone,
    Selected(i64),
}

/// The callback prepays each phase before allocation. Lexical scratch has
/// completely drained before Semantic replaces its working payment. The
/// Semantic quote remains live through construction and final retention.
pub fn inspect_with_funding<E>(
    bytes: &[u8],
    mut checkpoint: impl FnMut() -> Result<(), E>,
    mut fund: impl FnMut(AllocationPhase, u64) -> Result<(), E>,
) -> Result<IcebergInspection, IcebergError<E>> {
    checkpoint().map_err(IcebergError::Interrupted)?;
    if bytes.len() > MAX_METADATA_BYTES {
        return Err(IcebergError::Allowance);
    }
    let lexical_quote = (bytes.len() as u64)
        .checked_mul(256)
        .ok_or(IcebergError::Allowance)?;
    fund(AllocationPhase::Lexical, lexical_quote).map_err(IcebergError::Interrupted)?;
    let limits = JsonLimits {
        max_input_bytes: MAX_METADATA_BYTES,
        max_depth: MAX_JSON_DEPTH,
        max_nodes: MAX_JSON_NODES,
        max_string_bytes: 8192,
        max_total_string_bytes: MAX_METADATA_BYTES,
        max_container_items: MAX_CONTAINER_ITEMS,
        max_total_container_items: MAX_JSON_NODES,
        max_number_bytes: 32,
        max_work_steps: 16 * 1024 * 1024,
    };
    let stats = prisena_json::preflight_with_rejected_keys(
        bytes,
        &limits,
        &REJECTED_VALUE_REPRESENTATION_KEYS,
        &mut checkpoint,
    )
    .map_err(|error| match error {
        JsonError::Interrupted(e) => IcebergError::Interrupted(e),
        error => IcebergError::Json(error),
    })?;
    let semantic_allowance = (stats.nodes as u64)
        .checked_mul(JSON_NODE_ALLOWANCE)
        .and_then(|bytes| bytes.checked_add((stats.string_source_bytes as u64) * 4))
        .and_then(|bytes| bytes.checked_add(size_of::<IcebergInspection>() as u64))
        .ok_or(IcebergError::Allowance)?;
    // One reusable schema ID scratch Vec; no copied strings or semantic trees.
    let semantic_quote = semantic_allowance
        .checked_add((stats.nodes * size_of::<i64>()) as u64)
        .ok_or(IcebergError::Allowance)?;
    if semantic_quote > SEMANTIC_WORKING_BYTES {
        return Err(IcebergError::Allowance);
    }
    fund(AllocationPhase::Semantic, semantic_quote).map_err(IcebergError::Interrupted)?;
    checkpoint().map_err(IcebergError::Interrupted)?;
    #[cfg(test)]
    tests::note_value_constructor();
    let metadata: Value = serde_json::from_slice(bytes)
        .map_err(|_| IcebergError::Invalid("JSON contains an unrepresentable number or value"))?;
    checkpoint().map_err(IcebergError::Interrupted)?;
    let root = object(&metadata, "the root must be an object")?;
    let format_version = integer(
        required(root, "format-version")?,
        "format-version must be an integer",
    )?;
    if !matches!(format_version, 1 | 2) {
        return Err(IcebergError::Unsupported(
            "only format-version 1 and 2 JSON metadata are admitted",
        ));
    }
    let current_schema_id = validate_schemas(root, format_version, stats.nodes, &mut checkpoint)?;
    let current_snapshot_id = validate_snapshots(root, format_version, &mut checkpoint)?;
    validate_specs(root, format_version, &mut checkpoint)?;
    for key in ["location", "table-uuid"] {
        if let Some(value) = root.get(key) {
            string(value, "location/table-uuid must be strings")?;
        }
    }
    for key in ["last-updated-ms", "last-sequence-number"] {
        if let Some(value) = root.get(key) {
            nonnegative(value, "metadata counters must be nonnegative integers")?;
        }
    }
    for key in ["last-column-id", "last-partition-id"] {
        if let Some(value) = root.get(key) {
            nonnegative_i32(
                value,
                "column/partition ID counters must fit nonnegative i32",
            )?;
        }
    }
    if let Some(properties) = root.get("properties") {
        for value in object(properties, "properties must be an object")?.values() {
            checkpoint().map_err(IcebergError::Interrupted)?;
            string(value, "property values must be strings")?;
        }
    }
    for key in ["metadata-log", "snapshot-log"] {
        if let Some(entries) = root.get(key) {
            let mut previous = None;
            for entry in array(entries, "history must be an array")? {
                checkpoint().map_err(IcebergError::Interrupted)?;
                let entry = object(entry, "history entries must be objects")?;
                let timestamp = nonnegative(
                    required(entry, "timestamp-ms")?,
                    "history timestamp must be nonnegative",
                )?;
                if previous.is_some_and(|value| timestamp < value) {
                    return Err(IcebergError::Invalid("history timestamps must be ordered"));
                }
                previous = Some(timestamp);
                if key == "metadata-log" {
                    string(
                        required(entry, "metadata-file")?,
                        "metadata-log reference must be a string",
                    )?;
                } else {
                    // Snapshot-log may refer to expired snapshots absent from
                    // snapshots; preserve it as historical declared evidence.
                    nonnegative(
                        required(entry, "snapshot-id")?,
                        "snapshot-log ID must be nonnegative",
                    )?;
                }
            }
        }
    }
    checkpoint().map_err(IcebergError::Interrupted)?;
    let inspection = IcebergInspection {
        metadata,
        stats,
        format_version: format_version as u32,
        current_schema_id,
        current_snapshot_id,
    };
    if inspection
        .semantic_retained_allowance()
        .is_none_or(|bytes| bytes > semantic_allowance)
    {
        return Err(IcebergError::Allowance);
    }
    Ok(inspection)
}

fn value_retained_allowance(value: &Value) -> Option<u64> {
    match value {
        Value::String(value) => Some(value.capacity() as u64),
        Value::Array(values) => {
            let mut bytes = values.capacity().checked_mul(size_of::<Value>())? as u64;
            for value in values {
                bytes = bytes.checked_add(value_retained_allowance(value)?)?;
            }
            Some(bytes)
        }
        Value::Object(values) => {
            let mut bytes = (values.len() as u64)
                .checked_mul(JSON_NODE_ALLOWANCE)?
                .checked_add(JSON_NODE_ALLOWANCE)?;
            for (key, value) in values {
                bytes = bytes
                    .checked_add(key.capacity() as u64)?
                    .checked_add(value_retained_allowance(value)?)?;
            }
            Some(bytes)
        }
        Value::Number(_) => Some(JSON_NODE_ALLOWANCE),
        Value::Null | Value::Bool(_) => Some(0),
    }
}

fn invalid<E>(reason: &'static str) -> IcebergError<E> {
    IcebergError::Invalid(reason)
}
fn required<'a, E>(
    map: &'a Map<String, Value>,
    key: &'static str,
) -> Result<&'a Value, IcebergError<E>> {
    map.get(key).ok_or_else(|| invalid(key))
}
fn object<'a, E>(
    v: &'a Value,
    why: &'static str,
) -> Result<&'a Map<String, Value>, IcebergError<E>> {
    v.as_object().ok_or_else(|| invalid(why))
}
fn array<'a, E>(v: &'a Value, why: &'static str) -> Result<&'a [Value], IcebergError<E>> {
    v.as_array().map(Vec::as_slice).ok_or_else(|| invalid(why))
}
fn integer<E>(v: &Value, why: &'static str) -> Result<i64, IcebergError<E>> {
    v.as_i64().ok_or_else(|| invalid(why))
}
fn nonnegative<E>(v: &Value, why: &'static str) -> Result<i64, IcebergError<E>> {
    integer(v, why).and_then(|n| if n >= 0 { Ok(n) } else { Err(invalid(why)) })
}
fn nonnegative_i32<E>(v: &Value, why: &'static str) -> Result<i64, IcebergError<E>> {
    let value = nonnegative(v, why)?;
    i32::try_from(value)
        .map(i64::from)
        .map_err(|_| invalid(why))
}
fn string<'a, E>(v: &'a Value, why: &'static str) -> Result<&'a str, IcebergError<E>> {
    v.as_str().ok_or_else(|| invalid(why))
}
fn optional_array<'a, E>(
    root: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a [Value], IcebergError<E>> {
    match root.get(key) {
        Some(v) => array(v, "expected an array"),
        None => Ok(&[]),
    }
}
fn id<E>(v: &Value, key: &'static str) -> Result<i64, IcebergError<E>> {
    nonnegative(
        required(object(v, "expected an object")?, key)?,
        "ID must be a nonnegative integer",
    )
}
fn unique_ids<E>(
    values: &[Value],
    key: &'static str,
    check: &mut impl FnMut() -> Result<(), E>,
) -> Result<(), IcebergError<E>> {
    for (i, value) in values.iter().enumerate() {
        check().map_err(IcebergError::Interrupted)?;
        let own = id(value, key)?;
        for previous in &values[..i] {
            if id(previous, key)? == own {
                return Err(invalid("duplicate declared ID"));
            }
        }
    }
    Ok(())
}
fn schema_id<E>(schema: &Value, v: i64) -> Result<Option<i64>, IcebergError<E>> {
    let schema = object(schema, "schema must be an object")?;
    match schema.get("schema-id") {
        Some(value) => nonnegative_i32(value, "schema-id must fit nonnegative i32").map(Some),
        None if v == 1 => Ok(None),
        None => Err(invalid("schema-id is required in v2")),
    }
}
fn validate_schemas<E>(
    root: &Map<String, Value>,
    version: i64,
    nodes: usize,
    check: &mut impl FnMut() -> Result<(), E>,
) -> Result<Option<i64>, IcebergError<E>> {
    let schemas = match root.get("schemas") {
        Some(v) => array(v, "schemas must be an array")?,
        None if version == 1 => std::slice::from_ref(required(root, "schema")?),
        None => return Err(invalid("schemas is required in v2")),
    };
    if schemas.is_empty() {
        return Err(invalid("schemas must not be empty"));
    }
    let current = match root.get("current-schema-id") {
        Some(v) => Some(nonnegative_i32(
            v,
            "current-schema-id must fit nonnegative i32",
        )?),
        None if version == 1 => None,
        None => return Err(invalid("current-schema-id is required in v2")),
    };
    let mut found = false;
    let mut ids = Vec::new();
    ids.try_reserve_exact(nodes)
        .map_err(|_| IcebergError::Allowance)?;
    for (at, schema) in schemas.iter().enumerate() {
        check().map_err(IcebergError::Interrupted)?;
        let own = schema_id(schema, version)?;
        found |= own.is_some() && own == current;
        for prior in &schemas[..at] {
            if own.is_some() && schema_id(prior, version)? == own {
                return Err(invalid("duplicate schema ID"));
            }
        }
        ids.clear();
        validate_type(schema, &mut ids, check)?;
        let map = object(schema, "schema must be an object")?;
        if let Some(identifiers) = map.get("identifier-field-ids") {
            for value in array(identifiers, "identifier-field-ids must be an array")? {
                check().map_err(IcebergError::Interrupted)?;
                let value = nonnegative_i32(value, "identifier field ID must fit nonnegative i32")?;
                if !ids.contains(&value) {
                    return Err(invalid("identifier field ID is absent from its schema"));
                }
            }
        }
    }
    if current.is_some() && !found {
        return Err(invalid("current-schema-id is absent from schemas"));
    }
    // When both the compatibility schema and history exist, they must agree.
    if let Some(schema) = root.get("schema") {
        let own = schema_id(schema, version)?;
        if own.is_some() && current.is_some() && own != current {
            return Err(invalid(
                "legacy schema does not identify the current schema",
            ));
        }
        ids.clear();
        validate_type(schema, &mut ids, check)?;
        if root.contains_key("schemas")
            && let Some(current) = current
        {
            let canonical = schemas
                .iter()
                .find(|candidate| {
                    candidate.get("schema-id").and_then(Value::as_i64) == Some(current)
                })
                .ok_or_else(|| invalid("current schema missing"))?;
            if schema.get("fields") != canonical.get("fields")
                || schema.get("type") != canonical.get("type")
            {
                return Err(invalid(
                    "legacy schema conflicts with the current schema declaration",
                ));
            }
        }
    }
    if let Some(last) = root.get("last-column-id") {
        let last = nonnegative_i32(last, "last-column-id must fit nonnegative i32")?;
        for schema in schemas {
            ids.clear();
            validate_type(schema, &mut ids, check)?;
            if ids.iter().any(|id| *id > last) {
                return Err(invalid("field ID exceeds last-column-id"));
            }
        }
    }
    Ok(current)
}
fn field_id<E>(v: &Value, ids: &mut Vec<i64>) -> Result<(), IcebergError<E>> {
    let own = nonnegative_i32(v, "field ID must fit positive i32")?;
    if own == 0 || ids.contains(&own) {
        return Err(invalid(
            "field IDs must be positive and unique within a schema",
        ));
    }
    if ids.len() == MAX_JSON_NODES {
        return Err(IcebergError::Allowance);
    }
    ids.push(own);
    Ok(())
}
fn validate_type<E>(
    value: &Value,
    ids: &mut Vec<i64>,
    check: &mut impl FnMut() -> Result<(), E>,
) -> Result<(), IcebergError<E>> {
    check().map_err(IcebergError::Interrupted)?;
    if value.is_string() {
        return Ok(());
    }
    let map = object(value, "field type must be a string or object")?;
    let kind = string(required(map, "type")?, "type kind must be a string")?;
    match kind {
        "struct" => {
            for field in array(required(map, "fields")?, "struct fields must be an array")? {
                let field = object(field, "field must be an object")?;
                field_id(required(field, "id")?, ids)?;
                string(required(field, "name")?, "field name must be a string")?;
                if !required(field, "required")?.is_boolean() {
                    return Err(invalid("field required must be boolean"));
                }
                validate_type(required(field, "type")?, ids, check)?;
            }
        }
        "list" => {
            field_id(required(map, "element-id")?, ids)?;
            if !required(map, "element-required")?.is_boolean() {
                return Err(invalid("element-required must be boolean"));
            }
            validate_type(required(map, "element")?, ids, check)?;
        }
        "map" => {
            field_id(required(map, "key-id")?, ids)?;
            field_id(required(map, "value-id")?, ids)?;
            if !required(map, "value-required")?.is_boolean() {
                return Err(invalid("value-required must be boolean"));
            }
            validate_type(required(map, "key")?, ids, check)?;
            validate_type(required(map, "value")?, ids, check)?;
        }
        _ => {
            return Err(IcebergError::Unsupported(
                "unrecognized structured field type",
            ));
        }
    }
    Ok(())
}
fn validate_snapshots<E>(
    root: &Map<String, Value>,
    version: i64,
    check: &mut impl FnMut() -> Result<(), E>,
) -> Result<Option<i64>, IcebergError<E>> {
    let snapshots = optional_array(root, "snapshots")?;
    unique_ids(snapshots, "snapshot-id", check)?;
    for snapshot in snapshots {
        check().map_err(IcebergError::Interrupted)?;
        let own = id(snapshot, "snapshot-id")?;
        let map = object(snapshot, "snapshot must be an object")?;
        nonnegative(
            required(map, "timestamp-ms")?,
            "snapshot timestamp must be nonnegative",
        )?;
        if version == 2 {
            let sequence = nonnegative(
                required(map, "sequence-number")?,
                "snapshot sequence must be nonnegative",
            )?;
            if let Some(last) = root.get("last-sequence-number")
                && sequence > nonnegative(last, "last-sequence-number must be nonnegative")?
            {
                return Err(invalid("snapshot sequence exceeds last-sequence-number"));
            }
        }
        // Expired parents legitimately need not remain in snapshots.
        if let Some(parent) = map.get("parent-snapshot-id")
            && nonnegative(parent, "parent snapshot ID must be nonnegative")? == own
        {
            return Err(invalid("snapshot cannot be its own parent"));
        }
        if let Some(schema) = map.get("schema-id") {
            let schema = nonnegative_i32(schema, "snapshot schema-id must fit nonnegative i32")?;
            let schemas = match root.get("schemas") {
                Some(v) => array(v, "schemas must be an array")?,
                None => std::slice::from_ref(required(root, "schema")?),
            };
            let mut found = false;
            for candidate in schemas {
                found |= schema_id(candidate, version)? == Some(schema);
            }
            if !found {
                return Err(invalid("snapshot schema-id is absent from schemas"));
            }
        }
        if let Some(list) = map.get("manifest-list") {
            string(list, "manifest-list must be a string")?;
        } else if version == 2 || !map.contains_key("manifests") {
            return Err(invalid(
                "snapshot must declare a manifest list or the v1 manifests array",
            ));
        }
        if let Some(manifests) = map.get("manifests") {
            if version == 2 {
                return Err(invalid("v2 snapshots cannot use v1 manifests arrays"));
            }
            for manifest in array(manifests, "manifests must be an array")? {
                string(manifest, "manifest reference must be a string")?;
            }
        }
        if let Some(summary) = map.get("summary") {
            for value in object(summary, "snapshot summary must be an object")?.values() {
                string(value, "snapshot summary values must be strings")?;
            }
        }
    }
    let current = match root.get("current-snapshot-id") {
        None | Some(Value::Null) => None,
        Some(v) => match integer(v, "current-snapshot-id must be an integer or null")? {
            -1 => None,
            n if n >= 0 => Some(n),
            _ => {
                return Err(invalid(
                    "current-snapshot-id only permits null, -1 or a nonnegative ID",
                ));
            }
        },
    };
    if let Some(current) = current
        && !snapshots
            .iter()
            .any(|v| v.get("snapshot-id").and_then(Value::as_i64) == Some(current))
    {
        return Err(invalid("current-snapshot-id is absent from snapshots"));
    }
    if let Some(refs) = root.get("refs") {
        for reference in object(refs, "refs must be an object")?.values() {
            check().map_err(IcebergError::Interrupted)?;
            let reference = object(reference, "snapshot ref must be an object")?;
            let target = nonnegative(
                required(reference, "snapshot-id")?,
                "snapshot ref ID must be nonnegative",
            )?;
            if !snapshots
                .iter()
                .any(|v| v.get("snapshot-id").and_then(Value::as_i64) == Some(target))
            {
                return Err(invalid("snapshot ref target is absent from snapshots"));
            }
            let reference_type = string(
                required(reference, "type")?,
                "snapshot ref type must be a string",
            )?;
            if !matches!(reference_type, "branch" | "tag") {
                return Err(invalid("snapshot ref type must be branch or tag"));
            }
            if let Some(value) = reference.get("min-snapshots-to-keep") {
                if reference_type == "branch" {
                    nonnegative_i32(
                        value,
                        "branch min-snapshots-to-keep must fit nonnegative i32",
                    )?;
                } else {
                    nonnegative(value, "snapshot ref retention must be nonnegative")?;
                }
            }
            for key in ["max-snapshot-age-ms", "max-ref-age-ms"] {
                if let Some(v) = reference.get(key) {
                    nonnegative(v, "snapshot ref retention must be nonnegative")?;
                }
            }
        }
        if let Some(main) = refs.get("main")
            && (main.get("snapshot-id").and_then(Value::as_i64) != current
                || main.get("type").and_then(Value::as_str) != Some("branch"))
        {
            return Err(invalid("main branch must identify the current snapshot"));
        }
    }
    Ok(current)
}
fn validate_partition_field_id<E>(
    value: &Value,
    previous: &[Value],
    root: &Map<String, Value>,
) -> Result<(), IcebergError<E>> {
    let own = nonnegative_i32(value, "partition field ID must fit positive i32")?;
    if own == 0 {
        return Err(invalid("partition field ID must be positive"));
    }
    for previous in previous {
        if previous.get("field-id").and_then(Value::as_i64) == Some(own) {
            return Err(invalid("duplicate field ID in partition spec"));
        }
    }
    if let Some(last) = root.get("last-partition-id")
        && own > nonnegative_i32(last, "last-partition-id must fit nonnegative i32")?
    {
        return Err(invalid("partition field ID exceeds last-partition-id"));
    }
    Ok(())
}
fn validate_specs<E>(
    root: &Map<String, Value>,
    version: i64,
    check: &mut impl FnMut() -> Result<(), E>,
) -> Result<(), IcebergError<E>> {
    for (list, key, current) in [
        ("partition-specs", "spec-id", "default-spec-id"),
        ("sort-orders", "order-id", "default-sort-order-id"),
    ] {
        let partition_spec = list == "partition-specs";
        let values = optional_array(root, list)?;
        unique_ids(values, key, check)?;
        if let Some(selected) = root.get(current) {
            let selected = if partition_spec {
                nonnegative_i32(selected, "default-spec-id must fit nonnegative i32")?
            } else {
                nonnegative(selected, "default sort order ID must be nonnegative")?
            };
            // Official normalization can supply implicit order0 in V1/V2,
            // and an unpartitioned spec0 in V2. V2's required arrays must
            // still be present; V1's optional sort array may be absent.
            // This admits the original declaration; it never inserts a
            // fabricated spec/order into it.
            let implicit_zero = selected == 0
                && (version == 2 && root.contains_key(list) || version == 1 && !partition_spec);
            if !implicit_zero
                && !values
                    .iter()
                    .any(|v| v.get(key).and_then(Value::as_i64) == Some(selected))
            {
                return Err(invalid(
                    "default spec/order ID is absent from its declarations",
                ));
            }
        } else if version == 2 {
            return Err(invalid("v2 requires default spec and sort order IDs"));
        }
        for value in values {
            check().map_err(IcebergError::Interrupted)?;
            let value = object(value, "spec/order must be an object")?;
            if partition_spec {
                nonnegative_i32(required(value, key)?, "spec-id must fit nonnegative i32")?;
            }
            let fields = array(
                required(value, "fields")?,
                "spec/order fields must be an array",
            )?;
            for (at, field) in fields.iter().enumerate() {
                check().map_err(IcebergError::Interrupted)?;
                let field = object(field, "spec/order field must be an object")?;
                if nonnegative_i32(
                    required(field, "source-id")?,
                    "partition/sort source ID must fit positive i32",
                )? == 0
                {
                    return Err(invalid("partition/sort source ID must be positive"));
                }
                string(required(field, "transform")?, "transform must be a string")?;
                if partition_spec {
                    validate_partition_field_id(required(field, "field-id")?, &fields[..at], root)?;
                    string(required(field, "name")?, "partition name must be a string")?;
                } else {
                    if !matches!(
                        string(
                            required(field, "direction")?,
                            "sort direction must be a string"
                        )?,
                        "asc" | "desc"
                    ) {
                        return Err(invalid("sort direction must be asc or desc"));
                    }
                    if !matches!(
                        string(
                            required(field, "null-order")?,
                            "null-order must be a string"
                        )?,
                        "nulls-first" | "nulls-last"
                    ) {
                        return Err(invalid("invalid sort null order"));
                    }
                }
            }
        }
    }
    if let Some(spec) = root.get("partition-spec") {
        let fields = array(spec, "legacy partition-spec must be an array")?;
        for (at, field) in fields.iter().enumerate() {
            check().map_err(IcebergError::Interrupted)?;
            let field = object(field, "legacy partition field must be an object")?;
            if nonnegative_i32(
                required(field, "source-id")?,
                "legacy partition source ID must fit positive i32",
            )? == 0
            {
                return Err(invalid("legacy partition source ID must be positive"));
            }
            string(
                required(field, "name")?,
                "legacy partition name must be a string",
            )?;
            string(
                required(field, "transform")?,
                "legacy partition transform must be a string",
            )?;
            if let Some(own) = field.get("field-id") {
                validate_partition_field_id(own, &fields[..at], root)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
