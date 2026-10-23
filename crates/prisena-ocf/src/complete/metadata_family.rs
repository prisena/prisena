//! Neutral nested OCF construction family; format meaning remains caller-owned.
//! No canonical Iceberg field names, IDs or parser authority live in this module.
use super::admission::Cause;
use crate::OcfInspection;
use prisena_json::JsonStats;
use serde_json::Value;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FamilyId {
    AcyclicNullableMetadataV1,
}
#[derive(Debug)]
pub(crate) struct ValidatedMetadata {
    pub family: FamilyId,
    pub stats: JsonStats,
    pub root_fields: usize,
    pub expanded_nodes: usize,
    pub record_fields: usize,
    pub map_nodes: usize,
    pub initial_buffers: usize,
    pub expanded_attributes: usize,
}
fn refuse<E, T>(reason: &'static str) -> Result<T, Cause<E>> {
    Err(Cause::Unsupported(reason))
}
fn syntax<E>(value: &Value, depth: usize) -> Result<(), Cause<E>> {
    if depth > 16 {
        return refuse("metadata type depth");
    }
    match value {
        Value::String(_) => Ok(()),
        Value::Array(branches) => {
            if branches.len() != 2
                || branches
                    .iter()
                    .filter(|v| v.as_str() == Some("null"))
                    .count()
                    != 1
            {
                return refuse("metadata unions must be exact nullable pairs");
            }
            for branch in branches {
                syntax(branch, depth + 1)?;
            }
            Ok(())
        }
        Value::Object(object) => {
            let kind = object
                .get("type")
                .and_then(Value::as_str)
                .ok_or(Cause::Unsupported("metadata wrapper type must be string"))?;
            for (key, value) in object {
                match key.as_str() {
                    "fields" if kind == "record" => {
                        for field in value
                            .as_array()
                            .ok_or(Cause::Unsupported("metadata fields array"))?
                        {
                            let field = field
                                .as_object()
                                .ok_or(Cause::Unsupported("metadata field object"))?;
                            if !field.get("name").is_some_and(Value::is_string) {
                                return refuse("metadata field name");
                            }
                            let field_type = field
                                .get("type")
                                .ok_or(Cause::Unsupported("metadata field type"))?;
                            syntax(field_type, depth + 1)?;
                            for (key, value) in field {
                                if !matches!(key.as_str(), "name" | "type") {
                                    attribute(key, value)?;
                                }
                            }
                        }
                    }
                    "items" if kind == "array" => syntax(value, depth + 1)?,
                    "values" if kind == "map" => syntax(value, depth + 1)?,
                    "type" => {}
                    _ => attribute(key, value)?,
                }
            }
            Ok(())
        }
        _ => refuse("metadata schema type shape"),
    }
}
fn attribute<E>(key: &str, value: &Value) -> Result<(), Cause<E>> {
    if key == "aliases" {
        if value
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_string))
        {
            return Ok(());
        }
        return refuse("metadata aliases must be bounded strings");
    }
    if matches!(value, Value::Array(_) | Value::Object(_)) {
        return refuse("metadata attributes/defaults must be scalar");
    }
    Ok(())
}
fn integer<E>(n: &crate::OcfSchemaNode, key: &str) -> Result<u64, Cause<E>> {
    n.attributes
        .iter()
        .find(|(k, _)| k == key)
        .and_then(|(_, v)| v.parse().ok())
        .ok_or(Cause::Unsupported("metadata integer schema attribute"))
}
fn defaults<E>(node: &crate::OcfSchemaNode, input: &OcfInspection) -> Result<(), Cause<E>> {
    for (_, value) in node.attributes.iter().filter(|(k, _)| k == "default") {
        let mut target = node;
        let mut done = false;
        for _ in 0..32 {
            if let Some(id) = target.reference {
                target = input
                    .schema
                    .get(id as usize)
                    .ok_or(Cause::Unsupported("metadata default reference"))?;
            } else if target.kind == "union" {
                target = target
                    .children
                    .first()
                    .and_then(|id| input.schema.get(*id as usize))
                    .ok_or(Cause::Unsupported("metadata default first branch"))?;
            } else {
                done = true;
                break;
            }
        }
        if !done {
            return refuse("metadata recursive default target");
        }
        if value == "null" && target.kind == "null" {
            continue;
        }
        if value == "0" && matches!(target.kind.as_str(), "int" | "long") {
            continue;
        }
        return refuse("metadata default must be first-branch null or integer zero");
    }
    Ok(())
}
pub(crate) fn validate<E>(
    input: &OcfInspection,
    mut check: impl FnMut() -> Result<(), Cause<E>>,
) -> Result<ValidatedMetadata, Cause<E>> {
    if input.writer_schema.len() > 16 * 1024 {
        return refuse("metadata schema bytes");
    }
    let stats = prisena_json::preflight(
        input.writer_schema.as_bytes(),
        &prisena_json::JsonLimits {
            max_input_bytes: 16 * 1024,
            max_depth: 32,
            max_nodes: 2048,
            max_string_bytes: 16 * 1024,
            max_total_string_bytes: 16 * 1024,
            max_container_items: 2048,
            max_total_container_items: 2048,
            max_number_bytes: 20,
            max_work_steps: 16 * 1024 * 64,
        },
        &mut check,
    )
    .map_err(|e| match e {
        prisena_json::JsonError::Interrupted(cause) => cause,
        _ => Cause::Unsupported("metadata raw schema profile"),
    })?;
    check()?;
    // The SAME held capture temporary permit covers this sequential Value tree.
    let raw: Value = serde_json::from_str(&input.writer_schema)
        .map_err(|_| Cause::Unsupported("metadata raw schema JSON"))?;
    syntax(&raw, 0)?;
    check()?;
    if input.schema.first().is_none_or(|n| n.kind != "record") {
        return refuse("metadata root record");
    }
    let mut result = ValidatedMetadata {
        family: FamilyId::AcyclicNullableMetadataV1,
        stats,
        root_fields: input.schema[0].children.len(),
        expanded_nodes: 0,
        record_fields: 0,
        map_nodes: 0,
        initial_buffers: 0,
        expanded_attributes: 0,
    };
    fn walk<E, F: FnMut() -> Result<(), Cause<E>>>(
        id: u32,
        input: &OcfInspection,
        path: &mut [u32; 32],
        depth: usize,
        out: &mut ValidatedMetadata,
        check: &mut F,
    ) -> Result<(), Cause<E>> {
        check()?;
        if depth >= 16 || path[..depth].contains(&id) {
            return refuse("metadata recursive/deep named expansion");
        }
        let node = input
            .schema
            .get(id as usize)
            .ok_or(Cause::Unsupported("metadata reference outside graph"))?;
        out.expanded_nodes += 1;
        if out.expanded_nodes > 256 {
            return refuse("metadata expanded node ceiling");
        }
        let own = node.name.len()
            + node.path.len()
            + node.full_name.as_ref().map_or(0, String::len)
            + node.logical_type.as_ref().map_or(0, String::len)
            + node
                .attributes
                .iter()
                .map(|(k, v)| k.len() + v.len())
                .sum::<usize>();
        out.expanded_attributes = out
            .expanded_attributes
            .checked_add(own)
            .ok_or(Cause::Unsupported("metadata attributes overflow"))?;
        if out.expanded_attributes > 64 * 1024 {
            return refuse("metadata expanded attribute ceiling");
        }
        defaults(node, input)?;
        let logical = node.logical_type.as_deref();
        let allowed = match node.kind.as_str() {
            "int" => matches!(logical, None | Some("date" | "time-millis")),
            "long" => matches!(
                logical,
                None | Some(
                    "time-micros"
                        | "timestamp-millis"
                        | "timestamp-micros"
                        | "timestamp-nanos"
                        | "local-timestamp-millis"
                        | "local-timestamp-micros"
                        | "local-timestamp-nanos"
                )
            ),
            "string" => matches!(logical, None | Some("uuid")),
            "bytes" => matches!(logical, None | Some("decimal")),
            "fixed" => matches!(logical, None | Some("decimal" | "uuid")),
            "array" => matches!(logical, None | Some("map")),
            _ => logical.is_none(),
        };
        if !allowed {
            return refuse("metadata unsupported logical pairing");
        }
        let base = match node.kind.as_str() {
            "null" | "reference" => 0,
            "boolean" => 128,
            "int" | "float" => 4096,
            "long" | "double" => 8192,
            "string" if logical == Some("uuid") => 1024,
            "bytes" if logical == Some("decimal") => 32768,
            "string" | "bytes" => 4100 + 1024,
            "fixed" => {
                let size = integer(node, "size")?;
                if size == 0 || size > 64 * 1024 {
                    return refuse("metadata fixed width profile");
                }
                if logical == Some("decimal") && size > 32 {
                    return refuse("metadata decimal fixed width");
                }
                if logical == Some("uuid") && size != 16 {
                    return refuse("metadata fixed UUID width");
                }
                if logical == Some("decimal") {
                    32768
                } else {
                    1024
                }
            }
            "record" => {
                out.record_fields += node.children.len();
                0
            }
            "array" => 4100,
            "map" => {
                out.map_nodes += 1;
                2 * 4100 + 1024
            }
            "union" => {
                if node.children.len() != 2
                    || node
                        .children
                        .iter()
                        .filter(|&&id| input.schema[id as usize].kind == "null")
                        .count()
                        != 1
                {
                    return refuse("metadata nullable graph pair");
                }
                128
            }
            _ => return refuse("metadata unsupported schema kind"),
        };
        if logical == Some("decimal") {
            let p = integer(node, "precision")?;
            let scale = node
                .attributes
                .iter()
                .find(|(k, _)| k == "scale")
                .map(|(_, v)| v.parse::<u64>())
                .transpose()
                .map_err(|_| Cause::Unsupported("metadata decimal scale"))?
                .unwrap_or(0);
            if p == 0 || p > 76 || scale > p {
                return refuse("metadata decimal precision/scale");
            }
        }
        out.initial_buffers = out
            .initial_buffers
            .checked_add(base)
            .ok_or(Cause::Unsupported("metadata initial buffers overflow"))?;
        path[depth] = id;
        if let Some(target) = node.reference {
            walk(target, input, path, depth + 1, out, check)?;
        }
        for &child in &node.children {
            walk(child, input, path, depth + 1, out, check)?;
        }
        Ok(())
    }
    walk(0, input, &mut [u32::MAX; 32], 0, &mut result, &mut check)?;
    Ok(result)
}
