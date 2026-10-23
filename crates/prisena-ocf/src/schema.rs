use crate::capture::{CaptureAdmission, SchemaInput};
use crate::{AvroOpenBudget, reserve_one};
use prisena_json::JsonStats;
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

/// Retain Avro's JSON nesting/node/string ceilings while sharing complete JSON
/// syntax admission. Semantic schema/default expansion still belongs below.
fn preflight(
    text: &str,
    budget: &AvroOpenBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<JsonStats, String> {
    let nodes = budget.max_schema_nodes.saturating_mul(16);
    let limits = prisena_json::JsonLimits {
        max_input_bytes: budget.max_header_bytes,
        max_depth: budget.max_schema_depth.saturating_mul(3),
        max_nodes: nodes,
        max_string_bytes: budget.max_string_bytes,
        max_total_string_bytes: budget.max_header_bytes,
        max_container_items: nodes,
        max_total_container_items: nodes,
        max_number_bytes: budget.max_string_bytes,
        max_work_steps: budget.max_header_bytes.saturating_mul(64),
    };
    prisena_json::preflight(text.as_bytes(), &limits, checkpoint).map_err(|error| match error {
        prisena_json::JsonError::Interrupted(reason) => reason,
        error => format!("Avro schema {error}"),
    })
}

pub(crate) fn capture_admitted<C: CaptureAdmission>(
    input: SchemaInput<'_>,
    budget: &AvroOpenBudget,
    control: &mut C,
) -> Result<(Vec<AvroSchemaNode>, C::SchemaPermit), String> {
    let text = input.writer_schema;
    let stats = preflight(text, budget, &mut || control.checkpoint())?;
    let permit = control.before_schema(input, stats, budget)?;
    #[cfg(all(test, feature = "complete-records"))]
    instrumentation::tree_entry();
    let value: Value = serde_json::from_str(text)
        .map_err(|error| format!("Invalid Avro writer-schema JSON: {error}"))?;
    let mut checkpoint = || control.checkpoint();
    #[cfg(all(test, feature = "complete-records"))]
    instrumentation::graph_entry();
    let mut capture = SchemaCapture {
        nodes: Vec::new(),
        named: BTreeMap::new(),
        budget,
        checkpoint: &mut checkpoint,
    };
    capture.visit(&value, None, "Writer Schema", "$", "", 1)?;
    Ok((capture.nodes, permit))
}

#[cfg(all(test, feature = "complete-records"))]
pub(crate) mod instrumentation {
    use std::cell::Cell;
    thread_local! {
        static TREE:Cell<usize>=const{Cell::new(0)};
        static GRAPH:Cell<usize>=const{Cell::new(0)};
    }
    pub(super) fn tree_entry() {
        TREE.with(|count| count.set(count.get() + 1));
    }
    pub(super) fn graph_entry() {
        GRAPH.with(|count| count.set(count.get() + 1));
    }
    pub(crate) fn reset() {
        TREE.with(|count| count.set(0));
        GRAPH.with(|count| count.set(0));
    }
    pub(crate) fn entries() -> (usize, usize) {
        (TREE.with(Cell::get), GRAPH.with(Cell::get))
    }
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

#[cfg(test)]
mod json_preflight_tests {
    use super::*;

    #[test]
    fn shared_preflight_keeps_avros_key_node_depth_and_encoded_string_ceilings() {
        let budget = AvroOpenBudget {
            max_schema_nodes: 1,
            max_schema_depth: 1,
            max_string_bytes: 6,
            ..AvroOpenBudget::default()
        };
        let pass = |text| preflight(text, &budget, &mut || Ok(()));
        // Object plus seven key/value pairs is fifteen allocation nodes.
        assert!(pass(r#"{"a":0,"b":0,"c":0,"d":0,"e":0,"f":0,"g":0}"#).is_ok());
        assert!(pass(r#"{"a":0,"b":0,"c":0,"d":0,"e":0,"f":0,"g":0,"h":0}"#).is_err());
        assert!(pass("[[[0]]]").is_ok());
        assert!(pass("[[[[0]]]]").is_err());
        assert!(pass(r#""\u0061""#).is_ok());
        let smaller = AvroOpenBudget {
            max_string_bytes: 5,
            ..budget
        };
        assert!(preflight(r#""\u0061""#, &smaller, &mut || Ok(())).is_err());
    }

    #[test]
    fn shared_preflight_preserves_exact_caller_cancellation_and_deadline_reasons() {
        let schema = format!("\"{}\"", "a".repeat(8_000));
        for reason in ["avro-read-admission-checkpoint", "avro-checkpoint-deadline"] {
            let mut checks = 0;
            let error = preflight(&schema, &AvroOpenBudget::default(), &mut || {
                checks += 1;
                if checks == 2 {
                    Err(reason.to_owned())
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
            assert_eq!(error, reason);
        }
    }
}
