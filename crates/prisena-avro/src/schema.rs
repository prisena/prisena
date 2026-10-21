use crate::{AvroOpenBudget, reserve_one};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::mem::size_of;

/// One actual writer-schema type, including union branches and named references.
/// The original JSON remains available on the Inspection as the source evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvroSchemaNode {
    pub id: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub path: String,
    pub kind: String,
    pub full_name: Option<String>,
    pub logical_type: Option<String>,
    pub nullable: bool,
    pub reference: Option<u32>,
    pub children: Vec<u32>,
    /// Parsed schema attributes, including defaults, aliases, symbols and docs.
    pub attributes: Vec<(String, String)>,
}

impl AvroSchemaNode {
    pub(crate) fn owned_bytes(&self) -> u64 {
        (self.name.capacity() + self.path.capacity() + self.kind.capacity()) as u64
            + self.full_name.as_ref().map_or(0, |s| s.capacity() as u64)
            + self
                .logical_type
                .as_ref()
                .map_or(0, |s| s.capacity() as u64)
            + (self.children.capacity() * size_of::<u32>()) as u64
            + (self.attributes.capacity() * size_of::<(String, String)>()) as u64
            + self
                .attributes
                .iter()
                .map(|(k, v)| (k.capacity() + v.capacity()) as u64)
                .sum::<u64>()
    }
}

/// Preflight JSON structure/string allocation before serde_json constructs Values.
/// JSON nodes are capped at 16 per admitted schema node; JSON nesting at three
/// times schema depth (at most 96), below serde_json's own recursion ceiling.
fn preflight(
    text: &str,
    budget: &AvroOpenBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<(), String> {
    let bytes = text.as_bytes();
    let mut at = 0;
    let mut nodes = 0usize;
    let mut depth = 0usize;
    // Object keys are decoded individually to detect duplicates even when one
    // spelling uses JSON escapes. Their total source size is Header-bounded.
    let mut objects: Vec<Option<(bool, BTreeSet<String>)>> = Vec::new();
    while at < bytes.len() {
        if at % 1024 == 0 {
            checkpoint()?;
        }
        match bytes[at] {
            b'"' => {
                nodes += 1;
                let quote = at;
                at += 1;
                let start = at;
                let mut escaped = false;
                while at < bytes.len() {
                    let b = bytes[at];
                    if !escaped && b == b'"' {
                        break;
                    }
                    escaped = !escaped && b == b'\\';
                    at += 1;
                    if at - start > budget.max_string_bytes {
                        return Err("Avro schema string exceeds its byte budget".into());
                    }
                    if at % 1024 == 0 {
                        checkpoint()?;
                    }
                }
                if at == bytes.len() {
                    return Err("Avro schema has an unterminated JSON string".into());
                }
                at += 1;
                if let Some(Some((expect_key, keys))) = objects.last_mut()
                    && *expect_key
                {
                    let key: String = serde_json::from_slice(&bytes[quote..at])
                        .map_err(|e| format!("Invalid Avro schema JSON key: {e}"))?;
                    if !keys.insert(key) {
                        return Err("Avro schema JSON repeats an object key".into());
                    }
                    *expect_key = false;
                }
            }
            b'{' | b'[' => {
                objects.push(if bytes[at] == b'{' {
                    Some((true, BTreeSet::new()))
                } else {
                    None
                });
                nodes += 1;
                depth += 1;
                if depth > budget.max_schema_depth * 3 {
                    return Err("Avro schema JSON nesting exceeds its depth budget".into());
                }
                at += 1;
            }
            b'}' | b']' => {
                objects.pop();
                depth = depth
                    .checked_sub(1)
                    .ok_or("Avro schema JSON has an unexpected closing delimiter")?;
                at += 1;
            }
            b',' => {
                if let Some(Some((expect_key, _))) = objects.last_mut() {
                    *expect_key = true;
                }
                at += 1;
            }
            b':' | b' ' | b'\n' | b'\r' | b'\t' => at += 1,
            _ => {
                nodes += 1;
                while at < bytes.len()
                    && !matches!(
                        bytes[at],
                        b',' | b':' | b' ' | b'\n' | b'\r' | b'\t' | b'}' | b']'
                    )
                {
                    at += 1;
                }
            }
        }
        if nodes > budget.max_schema_nodes * 16 {
            return Err("Avro schema JSON allocation-node budget exceeded".into());
        }
    }
    if depth != 0 {
        return Err("Avro schema JSON has unclosed containers".into());
    }
    checkpoint()
}

pub(crate) fn capture(
    text: &str,
    budget: &AvroOpenBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<Vec<AvroSchemaNode>, String> {
    preflight(text, budget, checkpoint)?;
    let value: Value =
        serde_json::from_str(text).map_err(|e| format!("Invalid Avro writer-schema JSON: {e}"))?;
    let mut capture = SchemaCapture {
        nodes: Vec::new(),
        named: BTreeMap::new(),
        budget,
        checkpoint,
    };
    capture.visit(&value, None, "Writer Schema", "$", "", 1)?;
    Ok(capture.nodes)
}

struct SchemaCapture<'a> {
    nodes: Vec<AvroSchemaNode>,
    named: BTreeMap<String, u32>,
    budget: &'a AvroOpenBudget,
    checkpoint: &'a mut dyn FnMut() -> Result<(), String>,
}

fn primitive(kind: &str) -> bool {
    matches!(
        kind,
        "null" | "boolean" | "int" | "long" | "float" | "double" | "bytes" | "string"
    )
}
fn valid_name(name: &str) -> bool {
    let mut chars = name.bytes();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == b'_')
}
fn valid_full_name(name: &str) -> bool {
    name.split('.').all(valid_name)
}
fn required_string<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("Avro schema requires a string {key:?}"))
}

impl SchemaCapture<'_> {
    fn visit(
        &mut self,
        value: &Value,
        parent: Option<u32>,
        name: &str,
        path: &str,
        namespace: &str,
        depth: usize,
    ) -> Result<u32, String> {
        (self.checkpoint)()?;
        if depth > self.budget.max_schema_depth {
            return Err("Avro writer-schema type nesting exceeds its depth budget".into());
        }
        if self.nodes.len() >= self.budget.max_schema_nodes {
            return Err("Avro writer-schema node count exceeds its budget".into());
        }
        if path.len() > self.budget.max_string_bytes {
            return Err("Avro schema path exceeds its string byte budget".into());
        }
        let object = value.as_object();
        let kind_value = object.and_then(|o| o.get("type")).unwrap_or(value);
        // A schema object can wrap another schema or a union in its type value.
        if object.is_some() && !kind_value.is_string() {
            return self.visit(kind_value, parent, name, path, namespace, depth + 1);
        }
        let kind = if kind_value.is_array() {
            "union"
        } else {
            kind_value
                .as_str()
                .ok_or("Avro schema must be a type string, object or union array")?
        };
        let id = self.nodes.len() as u32;
        let mut node = AvroSchemaNode {
            id,
            parent,
            name: name.into(),
            path: path.into(),
            kind: kind.into(),
            full_name: None,
            logical_type: None,
            nullable: kind == "null",
            reference: None,
            children: Vec::new(),
            attributes: Vec::new(),
        };
        if let Some(object) = object {
            node.logical_type = object
                .get("logicalType")
                .map(|v| v.as_str().ok_or("Avro logicalType must be a string"))
                .transpose()?
                .map(str::to_owned);
            for (key, value) in object {
                if !matches!(key.as_str(), "type" | "fields" | "items" | "values") {
                    reserve_one(&mut node.attributes)?;
                    node.attributes.push((key.clone(), value.to_string()));
                }
            }
        }
        let mut child_namespace = namespace.to_owned();
        if matches!(kind, "record" | "enum" | "fixed") {
            let object = object
                .ok_or_else(|| format!("Avro named type {kind:?} requires a schema object"))?;
            let local_name = required_string(object, "name")?;
            let given_namespace = object
                .get("namespace")
                .map(|v| v.as_str().ok_or("Avro namespace must be a string"))
                .transpose()?
                .unwrap_or(namespace);
            if !given_namespace.is_empty() && !valid_full_name(given_namespace) {
                return Err("Avro namespace has an invalid name".into());
            }
            let full_name = if local_name.contains('.') || given_namespace.is_empty() {
                local_name.to_owned()
            } else {
                format!("{given_namespace}.{local_name}")
            };
            if !valid_full_name(&full_name) {
                return Err(format!("Avro named type has an invalid name {full_name:?}"));
            }
            if self.named.insert(full_name.clone(), id).is_some() {
                return Err(format!("Avro schema repeats named definition {full_name}"));
            }
            child_namespace = full_name
                .rsplit_once('.')
                .map_or("", |(ns, _)| ns)
                .to_owned();
            node.full_name = Some(full_name);
        } else if !primitive(kind) && !matches!(kind, "array" | "map" | "union") {
            let full_name = if kind.contains('.') || namespace.is_empty() {
                kind.to_owned()
            } else {
                format!("{namespace}.{kind}")
            };
            let target = self.named.get(&full_name).copied().ok_or_else(|| {
                format!("Avro schema references undefined named type {full_name}")
            })?;
            node.kind = "reference".into();
            node.reference = Some(target);
            node.full_name = Some(full_name);
        }
        reserve_one(&mut self.nodes)?;
        self.nodes.push(node);
        match kind {
            "record" => {
                let fields = object
                    .and_then(|o| o.get("fields"))
                    .and_then(Value::as_array)
                    .ok_or("Avro record requires a fields array")?;
                let mut names = BTreeSet::new();
                for field in fields {
                    let field = field
                        .as_object()
                        .ok_or("Avro record field must be an object")?;
                    let field_name = required_string(field, "name")?;
                    if !valid_name(field_name) || !names.insert(field_name) {
                        return Err(format!(
                            "Avro record has an invalid or duplicate field name {field_name:?}"
                        ));
                    }
                    let field_type = field.get("type").ok_or("Avro record field has no type")?;
                    let child = self.visit(
                        field_type,
                        Some(id),
                        field_name,
                        &format!("{path}.{field_name}"),
                        &child_namespace,
                        depth + 1,
                    )?;
                    for (key, value) in field {
                        if !matches!(key.as_str(), "name" | "type") {
                            reserve_one(&mut self.nodes[child as usize].attributes)?;
                            self.nodes[child as usize]
                                .attributes
                                .push((key.clone(), value.to_string()));
                        }
                    }
                    reserve_one(&mut self.nodes[id as usize].children)?;
                    self.nodes[id as usize].children.push(child);
                }
            }
            "array" | "map" => {
                let key = if kind == "array" { "items" } else { "values" };
                let child_type = object
                    .and_then(|o| o.get(key))
                    .ok_or_else(|| format!("Avro {kind} requires {key}"))?;
                let child = self.visit(
                    child_type,
                    Some(id),
                    key,
                    &format!("{path}.{key}"),
                    namespace,
                    depth + 1,
                )?;
                reserve_one(&mut self.nodes[id as usize].children)?;
                self.nodes[id as usize].children.push(child);
            }
            "union" => {
                let branches = kind_value
                    .as_array()
                    .ok_or("Avro union requires an array")?;
                if branches.is_empty() {
                    return Err("Avro union cannot be empty".into());
                }
                let mut seen = BTreeSet::new();
                for (ordinal, branch) in branches.iter().enumerate() {
                    if branch.is_array() {
                        return Err("Avro union cannot contain a direct union branch".into());
                    }
                    let child = self.visit(
                        branch,
                        Some(id),
                        &format!("branch {ordinal}"),
                        &format!("{path}[{ordinal}]"),
                        namespace,
                        depth + 1,
                    )?;
                    let branch_node = &self.nodes[child as usize];
                    let identity = branch_node
                        .full_name
                        .as_deref()
                        .unwrap_or(&branch_node.kind)
                        .to_owned();
                    let nullable = branch_node.kind == "null";
                    if !seen.insert(identity) {
                        return Err("Avro union repeats a branch type".into());
                    }
                    self.nodes[id as usize].nullable |= nullable;
                    reserve_one(&mut self.nodes[id as usize].children)?;
                    self.nodes[id as usize].children.push(child);
                }
            }
            "enum" => {
                let symbols = object
                    .and_then(|o| o.get("symbols"))
                    .and_then(Value::as_array)
                    .ok_or("Avro enum requires a symbols array")?;
                let mut seen = BTreeSet::new();
                if symbols.is_empty() {
                    return Err("Avro enum requires at least one symbol".into());
                }
                for symbol in symbols {
                    let symbol = symbol.as_str().ok_or("Avro enum symbol must be a string")?;
                    if !valid_name(symbol) || !seen.insert(symbol) {
                        return Err("Avro enum symbol is invalid or repeated".into());
                    }
                }
            }
            "fixed" => {
                let _size = object
                    .and_then(|o| o.get("size"))
                    .and_then(Value::as_u64)
                    .ok_or("Avro fixed requires a non-negative integer size")?;
            }
            _ => {}
        }
        let retained = (self.nodes.capacity() * size_of::<AvroSchemaNode>()) as u64
            + self
                .nodes
                .iter()
                .map(AvroSchemaNode::owned_bytes)
                .sum::<u64>();
        if retained > self.budget.max_retained_bytes {
            return Err("Avro schema exceeds the retained byte budget".into());
        }
        Ok(id)
    }
}
