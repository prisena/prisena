//! The JSON Schemas of every type that crosses the WebView boundary
//! (ADR-0155 decision 6, phase P6).
//!
//! Rust is the only definition of a wire type. This crate names the root
//! types — Tauri command requests and responses, event payloads and the
//! Worker's private payloads the frontend decodes — derives their draft-07
//! JSON Schemas with `schemars`, and writes one file per root under
//! `schemas/`. `scripts/generate-types.ts` turns those files into the checked
//! in TypeScript types and standalone validators under `src/generated/wire/`;
//! `bun run wire:write` runs both steps and `bun run wire:check` fails on any
//! drift.
//!
//! The schemas state exactly what crosses the boundary, in both directions:
//! every object is closed, a property is required unless it may be omitted,
//! and an omitted property is never `null`. schemars observes only whether a
//! field has a default and whether that default would be skipped, so the Rust
//! types say which case a field is:
//!
//! - skipped when absent (`skip_serializing_if`, or for a request field the
//!   frontend omits, `#[schemars(skip_serializing_if = …)]`): optional and
//!   never `null`;
//! - always present but possibly `null` (an `Option<T>` output field without a
//!   skip rule, or a request field whose `null` means "unset"):
//!   `#[schemars(default)]` makes it required and nullable;
//! - everything else: required, as schemars derives it.
//!
//! A root's direction decides only whether the frontend validates it: an
//! **output** (Rust to WebView) gets a generated validator, an **input**
//! (WebView to Rust) only its type, because Rust validates it on receipt.
//!
//! Every integer is bounded to the exact range of a JSON number
//! ([`MAX_EXACT_INTEGER`]): a larger value cannot cross into the WebView
//! without losing precision, so the frontend refuses it. Property names are
//! camelCase, and every definition name is the unique, deliberate name of one
//! Rust type (`#[schemars(rename = "…")]` where the Rust name is too generic);
//! either rule failing aborts the export.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use schemars::r#gen::{SchemaGenerator, SchemaSettings};
use serde_json::{Map, Value};

pub mod registry;

/// Integers cross to the WebView as JSON numbers, which are exact to 2^53.
pub const MAX_EXACT_INTEGER: u64 = (1 << 53) - 1;

const DEFINITIONS_PREFIX: &str = "#/definitions/";
const DRAFT_07: &str = "http://json-schema.org/draft-07/schema#";

/// Which way a root crosses the WebView boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    /// Rust to WebView: a command response, an event payload or a Worker
    /// payload. The frontend validates it with a generated validator.
    Output,
    /// WebView to Rust: a command request the frontend constructs; Rust
    /// validates it on receipt, so only its TypeScript type is generated.
    Input,
}

impl Direction {
    fn name(self) -> &'static str {
        match self {
            Self::Output => "output",
            Self::Input => "input",
        }
    }
}

/// One root type of the registry.
pub struct Root {
    /// The TypeScript name, the schema's `title` and the Rust schema name.
    pub name: String,
    pub direction: Direction,
    /// Fills the shared generator and returns the root's `$ref`.
    subschema: fn(&mut SchemaGenerator) -> schemars::schema::Schema,
}

impl Root {
    pub fn output<T: JsonSchema>() -> Self {
        Self {
            name: T::schema_name(),
            direction: Direction::Output,
            subschema: |generator| generator.subschema_for::<T>(),
        }
    }

    pub fn input<T: JsonSchema>() -> Self {
        Self {
            name: T::schema_name(),
            direction: Direction::Input,
            subschema: |generator| generator.subschema_for::<T>(),
        }
    }

    /// `schemas/<file_name>`.
    pub fn file_name(&self) -> String {
        format!("{}.schema.json", kebab_case(&self.name))
    }
}

/// One rendered schema file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RenderedSchema {
    pub file_name: String,
    pub contents: String,
}

/// Render every root of [`registry::roots`], in registry order.
pub fn render() -> Result<Vec<RenderedSchema>, String> {
    render_roots(registry::roots())
}

/// Render `roots` with one generator, so every definition name denotes one
/// Rust type across all files.
pub fn render_roots(roots: Vec<Root>) -> Result<Vec<RenderedSchema>, String> {
    let mut generator = SchemaGenerator::new(SchemaSettings::draft07());
    let mut names = BTreeSet::new();
    let mut references = Vec::new();
    for root in &roots {
        if !names.insert(root.name.clone()) {
            return Err(format!("the registry names {} twice", root.name));
        }
        let reference = serde_json::to_value((root.subschema)(&mut generator))
            .map_err(|error| error.to_string())?;
        let target = reference
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|reference| reference.strip_prefix(DEFINITIONS_PREFIX))
            .ok_or_else(|| format!("{} is not a referenceable type", root.name))?
            .to_owned();
        if target != root.name {
            return Err(format!(
                "{} was exported as {target}; another type already uses that name",
                root.name
            ));
        }
        references.push(target);
    }
    let definitions: Map<String, Value> = generator
        .definitions()
        .iter()
        .map(|(name, schema)| Ok((name.clone(), serde_json::to_value(schema)?)))
        .collect::<Result<_, serde_json::Error>>()
        .map_err(|error| error.to_string())?;
    reject_collisions(&definitions)?;

    let mut shared: BTreeMap<String, (String, Value)> = BTreeMap::new();
    let mut rendered = Vec::with_capacity(roots.len());
    for (root, name) in roots.iter().zip(references) {
        let mut closure = BTreeMap::new();
        collect_closure(&name, &definitions, &mut closure)?;
        for schema in closure.values_mut() {
            shape(schema);
        }
        for (definition, schema) in &closure {
            check_names(definition, schema)?;
            match shared.get(definition) {
                Some((first, existing))
                    if canonical(existing.clone()) != canonical(schema.clone()) =>
                {
                    return Err(format!(
                        "{definition} differs between {first} and {}: a type shared by an output and \
                         an input root must not depend on the direction (split it or mark its fields)",
                        root.name
                    ));
                }
                Some(_) => {}
                None => {
                    shared.insert(definition.clone(), (root.name.clone(), schema.clone()));
                }
            }
        }
        let document = canonical(root_document(root, &name, closure)?);
        let mut contents =
            serde_json::to_string_pretty(&document).map_err(|error| error.to_string())?;
        contents.push('\n');
        rendered.push(RenderedSchema {
            file_name: root.file_name(),
            contents,
        });
    }
    Ok(rendered)
}

/// The root's own schema at the top level, the definitions it reaches below.
fn root_document(
    root: &Root,
    name: &str,
    mut closure: BTreeMap<String, Value>,
) -> Result<Value, String> {
    let recursive = closure
        .iter()
        .any(|(definition, schema)| definition != name && references(schema).contains(name));
    let own = if recursive || references(&closure[name]).contains(name) {
        closure[name].clone()
    } else {
        closure
            .remove(name)
            .ok_or_else(|| format!("{name} has no definition"))?
    };
    let Value::Object(own) = own else {
        return Err(format!("{name} is not an object schema"));
    };
    let mut document = Map::new();
    document.insert("$schema".into(), Value::from(DRAFT_07));
    document.insert("title".into(), Value::from(root.name.clone()));
    document.insert(
        "x-prisena-direction".into(),
        Value::from(root.direction.name()),
    );
    if root.name == "BrowserEvent" {
        use prisena_core::workspace_browser::wire::*;
        document.insert(
            "x-prisena-constants".into(),
            serde_json::json!({
                "BROWSER_WIRE_VERSION": BROWSER_WIRE_VERSION,
                "MAX_BROWSER_SEQUENCE": MAX_BROWSER_SEQUENCE,
                "MAX_BROWSER_REFERENCE_BYTES": MAX_BROWSER_REFERENCE_BYTES,
                "MAX_BROWSER_RAW_NAME_BYTES": MAX_BROWSER_RAW_NAME_BYTES,
                "MAX_BROWSER_RAW_NAME_HEX_CHARS": MAX_BROWSER_RAW_NAME_HEX_CHARS,
                "MAX_BROWSER_DISPLAY_NAME_BYTES": MAX_BROWSER_DISPLAY_NAME_BYTES,
                "MAX_BROWSER_TEXT_BYTES": MAX_BROWSER_TEXT_BYTES,
                "MAX_BROWSER_EVENT_ROWS": MAX_BROWSER_EVENT_ROWS,
                "MAX_BROWSER_SNAPSHOT_ROWS": MAX_BROWSER_SNAPSHOT_ROWS,
                "MAX_BROWSER_PIN_INTENTS": MAX_BROWSER_PIN_INTENTS,
                "MAX_BROWSER_CANDIDATES": MAX_BROWSER_CANDIDATES,
                "MAX_BROWSER_FORMAT_ID_BYTES": MAX_BROWSER_FORMAT_ID_BYTES,
                "MAX_BROWSER_EVENT_BYTES": MAX_BROWSER_EVENT_BYTES,
                "MAX_BROWSER_SNAPSHOT_BYTES": MAX_BROWSER_SNAPSHOT_BYTES,
                "REFERENCE_PATTERN": REFERENCE_PATTERN,
            }),
        );
    }
    for (key, value) in own {
        if key != "title" {
            document.insert(key, value);
        }
    }
    if !closure.is_empty() {
        document.insert(
            "definitions".into(),
            Value::Object(closure.into_iter().collect()),
        );
    }
    Ok(Value::Object(document))
}

/// Sorted object keys and `required` lists, whichever map and set types the
/// build's feature unification gave schemars and serde_json.
fn canonical(value: Value) -> Value {
    match value {
        Value::Object(object) => {
            let mut entries: Vec<(String, Value)> = object.into_iter().collect();
            entries.sort_by(|left, right| left.0.cmp(&right.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(key, value)| {
                        let value = match (key.as_str(), value) {
                            ("required", Value::Array(mut names)) => {
                                names.sort_by(|left, right| {
                                    left.as_str()
                                        .unwrap_or("")
                                        .cmp(right.as_str().unwrap_or(""))
                                });
                                Value::Array(names)
                            }
                            (_, value) => canonical(value),
                        };
                        (key, value)
                    })
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
        other => other,
    }
}

/// schemars renames the second of two types with one name `Name2`; a wire
/// type needs one deliberate name instead.
fn reject_collisions(definitions: &Map<String, Value>) -> Result<(), String> {
    for name in definitions.keys() {
        let stem = name.trim_end_matches(|character: char| character.is_ascii_digit());
        if stem.len() < name.len() && definitions.contains_key(stem) {
            return Err(format!(
                "two Rust types are named {stem}; give one a distinct #[schemars(rename = \"…\")]"
            ));
        }
    }
    Ok(())
}

fn collect_closure(
    name: &str,
    definitions: &Map<String, Value>,
    closure: &mut BTreeMap<String, Value>,
) -> Result<(), String> {
    if closure.contains_key(name) {
        return Ok(());
    }
    let schema = definitions
        .get(name)
        .ok_or_else(|| format!("no definition named {name}"))?;
    closure.insert(name.to_owned(), schema.clone());
    for reference in references(schema) {
        collect_closure(&reference, definitions, closure)?;
    }
    Ok(())
}

/// The definition names `schema` refers to.
fn references(schema: &Value) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    fn walk(value: &Value, found: &mut BTreeSet<String>) {
        match value {
            Value::Object(object) => {
                if let Some(reference) = object
                    .get("$ref")
                    .and_then(Value::as_str)
                    .and_then(|reference| reference.strip_prefix(DEFINITIONS_PREFIX))
                {
                    found.insert(reference.to_owned());
                }
                object.values().for_each(|child| walk(child, found));
            }
            Value::Array(items) => items.iter().for_each(|child| walk(child, found)),
            _ => {}
        }
    }
    walk(schema, &mut found);
    found
}

/// Apply the boundary rules to one schema, recursively. They are the same for
/// both directions, so a type shared by an output and an input root has one
/// schema.
fn shape(schema: &mut Value) {
    let Value::Object(object) = schema else {
        return;
    };
    bound_integer(object);
    if object.contains_key("properties") {
        property_contract(object);
        object
            .entry("additionalProperties")
            .or_insert(Value::Bool(false));
    }
    for (key, child) in object.iter_mut() {
        match key.as_str() {
            // Keywords whose value is a schema.
            "items"
            | "additionalProperties"
            | "additionalItems"
            | "contains"
            | "not"
            | "if"
            | "then"
            | "else"
            | "propertyNames" => match child {
                Value::Array(items) => items.iter_mut().for_each(shape),
                other => shape(other),
            },
            // Keywords whose value is a list of schemas.
            "allOf" | "anyOf" | "oneOf" => {
                if let Value::Array(items) = child {
                    items.iter_mut().for_each(shape);
                }
            }
            // Keywords whose value maps names to schemas.
            "properties" | "patternProperties" | "definitions" => {
                if let Value::Object(entries) = child {
                    entries.values_mut().for_each(shape);
                }
            }
            _ => {}
        }
    }
}

/// Bound an integer schema to its Rust width and to the exactly
/// representable range of a JSON number.
fn bound_integer(object: &mut Map<String, Value>) {
    let integer = match object.get("type") {
        Some(Value::String(kind)) => kind == "integer",
        Some(Value::Array(kinds)) => kinds.iter().any(|kind| kind == "integer"),
        _ => false,
    };
    if !integer {
        return;
    }
    let exact = MAX_EXACT_INTEGER as f64;
    let (width_lower, width_upper) = match object.get("format").and_then(Value::as_str) {
        Some("uint8") => (0.0, f64::from(u8::MAX)),
        Some("uint16") => (0.0, f64::from(u16::MAX)),
        Some("uint32") => (0.0, f64::from(u32::MAX)),
        Some("uint64" | "uint" | "uint128") => (0.0, exact),
        Some("int8") => (f64::from(i8::MIN), f64::from(i8::MAX)),
        Some("int16") => (f64::from(i16::MIN), f64::from(i16::MAX)),
        Some("int32") => (f64::from(i32::MIN), f64::from(i32::MAX)),
        _ => (-exact, exact),
    };
    let upper = object
        .get("maximum")
        .and_then(Value::as_f64)
        .map_or(width_upper, |existing| existing.min(width_upper))
        .min(exact);
    let lower = object
        .get("minimum")
        .and_then(Value::as_f64)
        .map_or(width_lower, |existing| existing.max(width_lower))
        .max(-exact);
    object.insert("maximum".into(), exact_number(upper));
    object.insert("minimum".into(), exact_number(lower));
}

/// A bound as an integer JSON number where it is one.
fn exact_number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() <= MAX_EXACT_INTEGER as f64 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

/// Which properties of one object schema are required and nullable (see the
/// crate docs).
fn property_contract(object: &mut Map<String, Value>) {
    let mut required: BTreeSet<String> = object
        .get("required")
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if let Some(Value::Object(properties)) = object.get_mut("properties") {
        for (name, property) in properties.iter_mut() {
            let Value::Object(property) = property else {
                continue;
            };
            if property.remove("default").is_some() {
                // A default no skip rule elides: present, possibly `null`.
                required.insert(name.clone());
            } else if !required.contains(name) {
                // Skipped when absent: omitted rather than `null`.
                strip_null(property);
            }
        }
    }
    if !required.is_empty() {
        object.insert(
            "required".into(),
            Value::Array(required.into_iter().map(Value::from).collect()),
        );
    }
}

/// Remove the `null` alternative schemars adds for an `Option<T>`.
fn strip_null(property: &mut Map<String, Value>) {
    if let Some(Value::Array(kinds)) = property.get_mut("type") {
        kinds.retain(|kind| kind != "null");
        if kinds.len() == 1 {
            let kind = kinds.remove(0);
            property.insert("type".into(), kind);
        }
    }
    let Some(Value::Array(alternatives)) = property.get("anyOf") else {
        return;
    };
    let is_null = |schema: &Value| {
        schema.as_object().is_some_and(|schema| {
            schema.len() == 1 && schema.get("type").and_then(Value::as_str) == Some("null")
        })
    };
    if !alternatives.iter().any(is_null) {
        return;
    }
    let mut remaining: Vec<Value> = alternatives
        .iter()
        .filter(|schema| !is_null(schema))
        .cloned()
        .collect();
    property.remove("anyOf");
    if remaining.len() == 1 {
        match remaining.remove(0) {
            Value::Object(only) if property.is_empty() => property.extend(only),
            only => {
                property.insert("allOf".into(), Value::Array(vec![only]));
            }
        }
    } else {
        property.insert("anyOf".into(), Value::Array(remaining));
    }
}

/// Property names are camelCase; anything else means a serde attribute
/// schemars does not understand (such as `rename_all_fields`), so the schema
/// would not match the wire.
fn check_names(definition: &str, schema: &Value) -> Result<(), String> {
    fn walk(definition: &str, value: &Value) -> Result<(), String> {
        match value {
            Value::Object(object) => {
                if let Some(Value::Object(properties)) = object.get("properties") {
                    for name in properties.keys() {
                        let camel = name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                            && name.chars().all(|c| c.is_ascii_alphanumeric());
                        if !camel {
                            return Err(format!(
                                "{definition} has the property {name}, which is not camelCase; \
                                 replace rename_all_fields with a per-variant rename_all"
                            ));
                        }
                    }
                }
                object
                    .values()
                    .try_for_each(|child| walk(definition, child))
            }
            Value::Array(items) => items.iter().try_for_each(|child| walk(definition, child)),
            _ => Ok(()),
        }
    }
    walk(definition, schema)
}

/// `OpenDocumentResultV1` → `open-document-result-v1`.
fn kebab_case(name: &str) -> String {
    let mut kebab = String::with_capacity(name.len() + 8);
    let characters: Vec<char> = name.chars().collect();
    for (index, &character) in characters.iter().enumerate() {
        let previous = index.checked_sub(1).map(|previous| characters[previous]);
        let boundary = character.is_ascii_uppercase()
            && previous.is_some_and(|previous| {
                previous.is_ascii_lowercase()
                    || previous.is_ascii_digit()
                    || previous.is_ascii_uppercase()
                        && characters
                            .get(index + 1)
                            .is_some_and(char::is_ascii_lowercase)
            });
        if boundary {
            kebab.push('-');
        }
        kebab.push(character.to_ascii_lowercase());
    }
    kebab
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn checked_in() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schemas")
    }

    #[test]
    fn the_export_is_deterministic() {
        assert_eq!(render().unwrap(), render().unwrap());
    }

    #[test]
    fn the_checked_in_schemas_are_current() {
        let rendered = render().unwrap();
        let expected: BTreeSet<String> = rendered
            .iter()
            .map(|schema| schema.file_name.clone())
            .collect();
        let present: BTreeSet<String> = std::fs::read_dir(checked_in())
            .expect("schemas/ exists; run `bun run wire:write`")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".schema.json"))
            .collect();
        assert_eq!(
            present, expected,
            "schemas/ lists other roots than the registry; run `bun run wire:write`"
        );
        for schema in rendered {
            let current = std::fs::read_to_string(checked_in().join(&schema.file_name)).unwrap();
            assert!(
                current == schema.contents,
                "schemas/{} is stale; run `bun run wire:write`",
                schema.file_name
            );
        }
    }

    #[test]
    fn browser_contract_bounds_every_string_and_collection_and_excludes_native_authority() {
        fn walk(value: &Value) {
            match value {
                Value::Object(object) => {
                    let kind = object.get("type").and_then(Value::as_str);
                    if kind == Some("string")
                        && !object.contains_key("enum")
                        && !object.contains_key("const")
                    {
                        assert!(
                            object.contains_key("maxLength"),
                            "unbounded browser string: {value}"
                        );
                    }
                    if kind == Some("array") {
                        assert!(
                            object.contains_key("maxItems"),
                            "unbounded browser collection: {value}"
                        );
                    }
                    if let Some(Value::Object(properties)) = object.get("properties") {
                        for forbidden in [
                            "owner",
                            "ownerId",
                            "windowId",
                            "dispatchTicket",
                            "token",
                            "continuation",
                            "providerHandle",
                            "credential",
                            "sourceCheckpoint",
                        ] {
                            assert!(
                                !properties.contains_key(forbidden),
                                "native field {forbidden}"
                            );
                        }
                    }
                    object.values().for_each(walk);
                }
                Value::Array(items) => items.iter().for_each(walk),
                _ => {}
            }
        }
        let browser: Vec<_> = render()
            .unwrap()
            .into_iter()
            .filter(|root| {
                root.file_name.starts_with("browser-")
                    && !root.file_name.starts_with("browser-mock-")
            })
            .collect();
        assert_eq!(
            browser.len(),
            13,
            "register the frozen Browser and ADR-0239 Open roots"
        );
        for root in browser {
            walk(&serde_json::from_str::<Value>(&root.contents).unwrap());
        }
    }

    #[test]
    fn browser_exhaustion_has_no_numeric_echo_and_event_epochs_start_at_one() {
        use prisena_core::workspace_browser::wire::{
            BrowserCommandReceipt, BrowserEvent, MAX_BROWSER_SEQUENCE,
        };
        let rendered = render_roots(vec![
            Root::output::<BrowserCommandReceipt>(),
            Root::output::<BrowserEvent>(),
        ])
        .unwrap();
        let receipt: Value = serde_json::from_str(&rendered[0].contents).unwrap();
        let exhausted = receipt["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|variant| variant["properties"]["kind"]["enum"][0] == "sequenceExhausted")
            .unwrap();
        assert_eq!(exhausted["required"], serde_json::json!(["kind"]));
        assert_eq!(exhausted["properties"].as_object().unwrap().len(), 1);
        assert_eq!(exhausted["additionalProperties"], false);
        let sequenced = receipt["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|variant| variant["properties"]["kind"]["enum"][0] == "sequenced")
            .unwrap();
        assert_eq!(
            sequenced["properties"]["requestSequence"]["maximum"],
            MAX_BROWSER_SEQUENCE
        );
        let event: Value = serde_json::from_str(&rendered[1].contents).unwrap();
        assert_eq!(event["properties"]["epoch"]["minimum"], 1);
        assert_eq!(
            event["properties"]["epoch"]["maximum"],
            MAX_BROWSER_SEQUENCE
        );
    }

    #[test]
    fn open_copy_wire_exposes_only_consent_capability_progress_and_fixed_codes() {
        use prisena_core::host_api::{BrowserSourceRequest, FormatJobEvent, OpenCopyFailureCode};
        use prisena_core::workspace_root::WorkspaceRootSummary;

        let rendered = render_roots(vec![
            Root::output::<WorkspaceRootSummary>(),
            Root::input::<BrowserSourceRequest>(),
            Root::output::<FormatJobEvent>(),
            Root::output::<OpenCopyFailureCode>(),
        ])
        .unwrap();
        let schemas: Vec<Value> = rendered
            .iter()
            .map(|root| serde_json::from_str(&root.contents).unwrap())
            .collect();
        let file_open = &schemas[0]["definitions"]["RemoteRootFileOpen"]["oneOf"];
        let variants = file_open.as_array().unwrap();
        assert_eq!(variants.len(), 3);
        for kind in ["direct", "copy", "none"] {
            let variant = variants
                .iter()
                .find(|variant| variant["properties"]["kind"]["enum"][0] == kind)
                .unwrap();
            assert_eq!(variant["additionalProperties"], false);
            if kind == "copy" {
                assert_eq!(
                    variant["required"],
                    serde_json::json!(["kind", "limitBytes"])
                );
                for keyword in ["type", "format", "minimum", "maximum"] {
                    assert_eq!(
                        variant["properties"]["limitBytes"][keyword],
                        schemas[1]["definitions"]["BrowserSourceCopy"]["properties"]["limitBytes"]
                            [keyword]
                    );
                }
                assert_eq!(variant["properties"]["limitBytes"]["minimum"], 1);
            } else {
                assert_eq!(variant["required"], serde_json::json!(["kind"]));
                assert_eq!(variant["properties"].as_object().unwrap().len(), 1);
            }
        }
        assert!(
            schemas[0]["definitions"]["RemoteRootFacts"]["required"]
                .as_array()
                .unwrap()
                .contains(&serde_json::json!("fileOpen"))
        );
        assert!(
            !schemas[1]["required"]
                .as_array()
                .unwrap()
                .contains(&serde_json::json!("copy"))
        );
        assert_eq!(
            schemas[1]["properties"]["copy"]["allOf"],
            serde_json::json!([{ "$ref": "#/definitions/BrowserSourceCopy" }])
        );
        assert_eq!(
            schemas[1]["definitions"]["BrowserSourceCopy"]["additionalProperties"],
            false
        );
        assert!(
            schemas[2]["definitions"]["FormatJobProgressState"]["enum"]
                .as_array()
                .unwrap()
                .contains(&serde_json::json!("copyingSource"))
        );
        let failed = schemas[2]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .find(|variant| variant["properties"]["kind"]["enum"][0] == "failed")
            .unwrap();
        let bound = prisena_format_plugin_contract::MAX_OPERATION_FAILURE_VALUE_BYTES;
        assert_eq!(failed["properties"]["code"]["maxLength"], bound);
        assert_eq!(schemas[3]["maxLength"], bound);
        assert!(
            schemas[3]["enum"]
                .as_array()
                .unwrap()
                .contains(&serde_json::json!("connectionChanged"))
        );
        assert!(
            schemas[3]["enum"]
                .as_array()
                .unwrap()
                .contains(&serde_json::json!("vaultCanceled"))
        );
    }

    #[test]
    fn file_names_are_kebab_case() {
        assert_eq!(
            kebab_case("OpenDocumentResultV1"),
            "open-document-result-v1"
        );
        assert_eq!(
            kebab_case("FormatJobAckResponse"),
            "format-job-ack-response"
        );
        assert_eq!(
            kebab_case("QueryRunResultHeaderV3"),
            "query-run-result-header-v3"
        );
        assert_eq!(kebab_case("SQLDraft"), "sql-draft");
    }

    #[derive(JsonSchema)]
    #[serde(rename_all = "camelCase")]
    #[allow(dead_code)]
    struct Sample {
        skipped: Option<String>,
        #[schemars(default)]
        nullable: Option<u64>,
        count: u64,
        signed: i32,
    }

    #[test]
    fn an_output_root_states_what_serialize_emits() {
        let rendered = render_roots(vec![Root::output::<Sample>()]).unwrap();
        let schema: Value = serde_json::from_str(&rendered[0].contents).unwrap();
        assert_eq!(schema["additionalProperties"], false);
        assert_eq!(
            schema["required"],
            serde_json::json!(["count", "nullable", "signed"])
        );
        assert_eq!(schema["properties"]["skipped"]["type"], "string");
        assert_eq!(
            schema["properties"]["nullable"]["type"],
            serde_json::json!(["integer", "null"])
        );
        assert_eq!(schema["properties"]["count"]["maximum"], MAX_EXACT_INTEGER);
        assert_eq!(schema["properties"]["count"]["minimum"], 0);
        assert_eq!(schema["properties"]["signed"]["minimum"], i32::MIN);
    }

    #[test]
    fn an_input_root_follows_the_same_contract() {
        let output = render_roots(vec![Root::output::<Sample>()]).unwrap();
        let input = render_roots(vec![Root::input::<Sample>()]).unwrap();
        let strip = |contents: &str| {
            let mut schema: Value = serde_json::from_str(contents).unwrap();
            schema
                .as_object_mut()
                .unwrap()
                .remove("x-prisena-direction");
            schema
        };
        assert_eq!(strip(&output[0].contents), strip(&input[0].contents));
    }

    #[derive(JsonSchema)]
    #[allow(dead_code)]
    struct SnakeCase {
        snake_case: bool,
    }

    #[test]
    fn a_snake_case_property_is_refused() {
        let error = render_roots(vec![Root::output::<SnakeCase>()]).unwrap_err();
        assert!(error.contains("snake_case"), "{error}");
    }
}
