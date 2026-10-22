use crate::budget::{DeltaLimit, Meter, limit};
use crate::json::{self, invalid};
use crate::{DeltaError, DeltaInput, DeltaSchema, DeltaSchemaNode};
use serde_json::Value;
use std::collections::BTreeSet;

pub(crate) fn parse<I: DeltaInput>(
    raw: String,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<DeltaSchema, DeltaError<I::Error>> {
    limit(
        DeltaLimit::SchemaBytes,
        raw.len(),
        meter.budget.max_schema_bytes,
    )?;
    let value = json::parse(raw.as_bytes(), "schema JSON", input, meter)?;
    if value.get("type").and_then(Value::as_str) != Some("struct") {
        return Err(invalid("schema", "root type must be struct"));
    }
    let mut nodes = Vec::new();
    let mut ids = BTreeSet::new();
    visit(
        &value, "root", None, None, None, 0, &mut nodes, &mut ids, input, meter,
    )?;
    Ok(DeltaSchema {
        raw,
        json: crate::DeltaJsonValue::admitted(value),
        nodes,
    })
}
#[allow(clippy::too_many_arguments)]
fn visit<I: DeltaInput>(
    value: &Value,
    name: &str,
    parent: Option<usize>,
    nullable: Option<bool>,
    metadata: Option<&Value>,
    depth: usize,
    nodes: &mut Vec<DeltaSchemaNode>,
    ids: &mut BTreeSet<u64>,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<(), DeltaError<I::Error>> {
    input.checkpoint().map_err(DeltaError::Input)?;
    limit(
        DeltaLimit::SchemaDepth,
        depth,
        meter.budget.max_schema_depth,
    )?;
    limit(
        DeltaLimit::SchemaNodes,
        nodes.len().saturating_add(1),
        meter.budget.max_schema_nodes,
    )?;
    let kind = match value {
        Value::String(s) => s.as_str(),
        Value::Object(o) => o
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("schema", "missing type"))?,
        _ => return Err(invalid("schema", "type must be a string or object")),
    };
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err(invalid("schema", "empty/control field name"));
    }
    let mapping_id = metadata
        .and_then(|v| v.get("delta.columnMapping.id"))
        .map(|v| {
            v.as_u64()
                .filter(|id| *id > 0)
                .ok_or_else(|| invalid("schema", "invalid column mapping ID"))
        })
        .transpose()?;
    if mapping_id.is_some_and(|id| !ids.insert(id)) {
        return Err(invalid("schema", "duplicate column mapping ID"));
    }
    let physical_name = metadata
        .and_then(|v| v.get("delta.columnMapping.physicalName"))
        .map(|v| {
            v.as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| invalid("schema", "invalid physical field name"))
        })
        .transpose()?;
    if mapping_id.is_some() != physical_name.is_some() {
        return Err(invalid("schema", "incomplete column mapping metadata"));
    }
    meter.retain(
        (std::mem::size_of::<DeltaSchemaNode>()
            + name.len()
            + kind.len()
            + physical_name.map_or(0, str::len)
            + 64) as u64,
    )?;
    nodes
        .try_reserve_exact(1)
        .map_err(|_| DeltaError::Allocation)?;
    let ordinal = nodes.len();
    nodes.push(DeltaSchemaNode {
        ordinal,
        parent,
        name: name.into(),
        data_type: kind.into(),
        nullable,
        mapping_id,
        physical_name: physical_name.map(str::to_owned),
    });
    match kind {
        "struct" => {
            let fields = value
                .get("fields")
                .and_then(Value::as_array)
                .ok_or_else(|| invalid("schema", "struct fields must be an array"))?;
            let mut names = BTreeSet::new();
            let mut physical_names = BTreeSet::new();
            for field in fields {
                let name = field
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| invalid("schema", "missing field name"))?;
                if !names.insert(name) {
                    return Err(invalid("schema", "duplicate field name"));
                }
                let nullable = field
                    .get("nullable")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| invalid("schema", "missing field nullability"))?;
                let metadata = field.get("metadata");
                if metadata.is_some_and(|v| !v.is_object()) {
                    return Err(invalid("schema", "field metadata must be an object"));
                }
                if let Some(physical) = metadata
                    .and_then(|v| v.get("delta.columnMapping.physicalName"))
                    .and_then(Value::as_str)
                    && !physical_names.insert(physical)
                {
                    return Err(invalid("schema", "duplicate physical field name"));
                }
                let typ = field
                    .get("type")
                    .ok_or_else(|| invalid("schema", "missing field type"))?;
                visit(
                    typ,
                    name,
                    Some(ordinal),
                    Some(nullable),
                    metadata,
                    depth + 1,
                    nodes,
                    ids,
                    input,
                    meter,
                )?;
            }
        }
        "array" => {
            let element = value
                .get("elementType")
                .ok_or_else(|| invalid("schema", "array element type missing"))?;
            let null = value
                .get("containsNull")
                .and_then(Value::as_bool)
                .ok_or_else(|| invalid("schema", "array nullability missing"))?;
            visit(
                element,
                "element",
                Some(ordinal),
                Some(null),
                None,
                depth + 1,
                nodes,
                ids,
                input,
                meter,
            )?;
        }
        "map" => {
            let key = value
                .get("keyType")
                .ok_or_else(|| invalid("schema", "map key type missing"))?;
            let val = value
                .get("valueType")
                .ok_or_else(|| invalid("schema", "map value type missing"))?;
            let null = value
                .get("valueContainsNull")
                .and_then(Value::as_bool)
                .ok_or_else(|| invalid("schema", "map nullability missing"))?;
            visit(
                key,
                "key",
                Some(ordinal),
                Some(false),
                None,
                depth + 1,
                nodes,
                ids,
                input,
                meter,
            )?;
            visit(
                val,
                "value",
                Some(ordinal),
                Some(null),
                None,
                depth + 1,
                nodes,
                ids,
                input,
                meter,
            )?;
        }
        _ => {} // Primitive spelling is retained evidence; no Arrow/row conversion is admitted.
    }
    Ok(())
}
