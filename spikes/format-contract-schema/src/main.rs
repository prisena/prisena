#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

const SCHEMA_FILE: &str = "startup-admission.schema.json";
const DIGEST_FILE: &str = "startup-admission.schema.sha256";
const TYPESCRIPT_FILE: &str = "startup-admission.d.ts";

#[derive(JsonSchema, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StartupAdmissionEnvelope {
    contract: ContractIdentity,
    functions: Vec<FunctionDecision>,
}

#[derive(JsonSchema, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ContractIdentity {
    contract_version: String,
    contract_digest_sha256: String,
}

#[derive(JsonSchema, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FunctionDecision {
    function_id: String,
    decision: FunctionDecisionKind,
}

#[derive(JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
enum FunctionDecisionKind {
    Available,
    NotSelected,
}

#[derive(JsonSchema)]
#[schemars(rename = "StartupAdmissionEnvelope")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StartupAdmissionEnvelopeWithField {
    contract: ContractIdentity,
    functions: Vec<FunctionDecision>,
    launch_nonce: String,
}

#[derive(JsonSchema)]
#[schemars(rename = "StartupAdmissionEnvelope")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StartupAdmissionEnvelopeWithNumber {
    contract: ContractIdentity,
    functions: Vec<FunctionDecision>,
    sequence: u64,
}

#[derive(JsonSchema)]
#[schemars(rename = "StartupAdmissionEnvelope")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StartupAdmissionEnvelopeWithEnum {
    contract: ContractIdentity,
    functions: Vec<FunctionDecisionWithEnum>,
}

#[derive(JsonSchema)]
#[schemars(rename = "FunctionDecision")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FunctionDecisionWithEnum {
    function_id: String,
    decision: FunctionDecisionKindWithEnum,
}

#[derive(JsonSchema)]
#[schemars(rename = "FunctionDecisionKind")]
#[serde(rename_all = "camelCase")]
enum FunctionDecisionKindWithEnum {
    Available,
    NotSelected,
    Incompatible,
}

#[derive(Debug, Eq, PartialEq)]
struct Artifacts {
    schema_file: Vec<u8>,
    digest_file: Vec<u8>,
    typescript_file: Vec<u8>,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("format-contract-schema: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let command = env::args().nth(1).unwrap_or_else(|| "verify".to_owned());
    let output_dir = env::args()
        .nth(2)
        .map(PathBuf::from)
        .unwrap_or_else(default_output_dir);

    match command.as_str() {
        "generate" => {
            let artifacts = artifacts_for::<StartupAdmissionEnvelope>()?;
            write_artifacts(&output_dir, &artifacts)?;
            println!("generated {}", output_dir.display());
            println!("schemaSha256={}", digest_text(&artifacts));
            Ok(())
        }
        "verify" => verify(&output_dir),
        _ => Err(format!(
            "unknown command {command:?}; expected `generate` or `verify`"
        )),
    }
}

fn default_output_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("generated")
}

fn verify(output_dir: &Path) -> Result<(), String> {
    let first = artifacts_for::<StartupAdmissionEnvelope>()?;
    let second = artifacts_for::<StartupAdmissionEnvelope>()?;
    if first != second {
        return Err("two baseline generations were not byte-identical".to_owned());
    }

    compare_checked(output_dir, &first)?;

    let field_changed = artifacts_for::<StartupAdmissionEnvelopeWithField>()?;
    assert_all_changed("field", &first, &field_changed)?;

    let enum_changed = artifacts_for::<StartupAdmissionEnvelopeWithEnum>()?;
    assert_all_changed("enum", &first, &enum_changed)?;

    println!("baselineSchemaSha256={}", digest_text(&first));
    println!("fieldChangeSchemaSha256={}", digest_text(&field_changed));
    println!("enumChangeSchemaSha256={}", digest_text(&enum_changed));
    println!("repeatedGenerationByteIdentical=true");
    println!("fieldChangeChangedSchemaDigestAndTypescript=true");
    println!("enumChangeChangedSchemaDigestAndTypescript=true");
    println!("checkedArtifactsMatch=true");
    Ok(())
}

fn assert_all_changed(
    label: &str,
    baseline: &Artifacts,
    changed: &Artifacts,
) -> Result<(), String> {
    let outcomes = [
        ("schema", baseline.schema_file != changed.schema_file),
        ("digest", baseline.digest_file != changed.digest_file),
        (
            "TypeScript",
            baseline.typescript_file != changed.typescript_file,
        ),
    ];
    let unchanged = outcomes
        .into_iter()
        .filter_map(|(name, did_change)| (!did_change).then_some(name))
        .collect::<Vec<_>>();
    if unchanged.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{label} change did not change {}",
            unchanged.join(", ")
        ))
    }
}

fn compare_checked(output_dir: &Path, expected: &Artifacts) -> Result<(), String> {
    for (name, bytes) in [
        (SCHEMA_FILE, expected.schema_file.as_slice()),
        (DIGEST_FILE, expected.digest_file.as_slice()),
        (TYPESCRIPT_FILE, expected.typescript_file.as_slice()),
    ] {
        let path = output_dir.join(name);
        let actual =
            fs::read(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
        if actual != bytes {
            return Err(format!(
                "{} is stale; run the `generate` command",
                path.display()
            ));
        }
    }
    Ok(())
}

fn write_artifacts(output_dir: &Path, artifacts: &Artifacts) -> Result<(), String> {
    fs::create_dir_all(output_dir)
        .map_err(|error| format!("create {}: {error}", output_dir.display()))?;
    for (name, bytes) in [
        (SCHEMA_FILE, artifacts.schema_file.as_slice()),
        (DIGEST_FILE, artifacts.digest_file.as_slice()),
        (TYPESCRIPT_FILE, artifacts.typescript_file.as_slice()),
    ] {
        let path = output_dir.join(name);
        fs::write(&path, bytes).map_err(|error| format!("write {}: {error}", path.display()))?;
    }
    Ok(())
}

fn artifacts_for<T: JsonSchema>() -> Result<Artifacts, String> {
    let schema = schemars::schema_for!(T);
    let schema_value = serde_json::to_value(schema).map_err(|error| error.to_string())?;
    let canonical_value = canonicalize(schema_value);
    let canonical_json = serde_json::to_vec(&canonical_value).map_err(|error| error.to_string())?;
    let digest = hex::encode(Sha256::digest(&canonical_json));
    let typescript = typescript_from_schema(&canonical_value)?;

    let mut schema_file = canonical_json;
    schema_file.push(b'\n');

    Ok(Artifacts {
        schema_file,
        digest_file: format!("{digest}\n").into_bytes(),
        typescript_file: typescript.into_bytes(),
    })
}

fn canonicalize(value: Value) -> Value {
    match value {
        Value::Object(object) => {
            let sorted = object
                .into_iter()
                .map(|(key, value)| (key, canonicalize(value)))
                .collect::<BTreeMap<_, _>>();
            Value::Object(sorted.into_iter().collect::<Map<_, _>>())
        }
        Value::Array(values) => Value::Array(values.into_iter().map(canonicalize).collect()),
        scalar => scalar,
    }
}

fn typescript_from_schema(root: &Value) -> Result<String, String> {
    let object = root
        .as_object()
        .ok_or_else(|| "root schema is not an object".to_owned())?;
    let definitions = object
        .get("definitions")
        .and_then(Value::as_object)
        .ok_or_else(|| "root schema has no definitions".to_owned())?;

    let mut output = String::from(
        "// @generated by format-contract-schema; do not edit.\n\
         // The schema and this file have the same Rust JsonSchema source.\n\n",
    );

    for (name, schema) in definitions {
        output.push_str(&typescript_declaration(name, schema)?);
        output.push('\n');
    }

    let root_name = object
        .get("title")
        .and_then(Value::as_str)
        .ok_or_else(|| "root schema has no title".to_owned())?;
    output.push_str(&typescript_declaration(root_name, root)?);
    Ok(output)
}

fn typescript_declaration(name: &str, schema: &Value) -> Result<String, String> {
    if schema.get("type").and_then(Value::as_str) == Some("object") {
        let object = schema
            .as_object()
            .ok_or_else(|| format!("schema {name} is not an object"))?;
        let properties = object
            .get("properties")
            .and_then(Value::as_object)
            .ok_or_else(|| format!("object schema {name} has no properties"))?;
        let required = object
            .get("required")
            .and_then(Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<BTreeSet<_>>()
            })
            .unwrap_or_default();

        let mut declaration = format!("export interface {name} {{\n");
        for (property_name, property_schema) in properties {
            let optional = if required.contains(property_name.as_str()) {
                ""
            } else {
                "?"
            };
            declaration.push_str(&format!(
                "  {property_name}{optional}: {};\n",
                typescript_type(property_schema)?
            ));
        }
        declaration.push_str("}\n");
        Ok(declaration)
    } else {
        Ok(format!(
            "export type {name} = {};\n",
            typescript_type(schema)?
        ))
    }
}

fn typescript_type(schema: &Value) -> Result<String, String> {
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        return reference
            .strip_prefix("#/definitions/")
            .map(str::to_owned)
            .ok_or_else(|| format!("unsupported schema reference {reference}"));
    }

    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        return values
            .iter()
            .map(|value| match value {
                Value::String(value) => {
                    serde_json::to_string(value).map_err(|error| error.to_string())
                }
                _ => Err("only string enums are supported by this spike".to_owned()),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(|values| values.join(" | "));
    }

    match schema.get("type").and_then(Value::as_str) {
        Some("string") => Ok("string".to_owned()),
        Some("integer") | Some("number") => {
            Err("numeric schema types require explicit lossless wire semantics".to_owned())
        }
        Some("boolean") => Ok("boolean".to_owned()),
        Some("array") => {
            let item = schema
                .get("items")
                .ok_or_else(|| "array schema has no items".to_owned())?;
            Ok(format!("Array<{}>", typescript_type(item)?))
        }
        Some("object") => Err("inline object schemas are outside this spike".to_owned()),
        kind => Err(format!("unsupported schema type {kind:?}")),
    }
}

fn digest_text(artifacts: &Artifacts) -> &str {
    std::str::from_utf8(&artifacts.digest_file)
        .expect("digest is ASCII")
        .trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_generation_is_byte_identical() {
        assert_eq!(
            artifacts_for::<StartupAdmissionEnvelope>().unwrap(),
            artifacts_for::<StartupAdmissionEnvelope>().unwrap()
        );
    }

    #[test]
    fn digest_covers_canonical_schema_without_terminal_lf() {
        let artifacts = artifacts_for::<StartupAdmissionEnvelope>().unwrap();
        let schema = artifacts.schema_file.strip_suffix(b"\n").unwrap();
        assert_eq!(digest_text(&artifacts), hex::encode(Sha256::digest(schema)));
    }

    #[test]
    fn checked_artifacts_match_the_default_generated_directory() {
        let artifacts = artifacts_for::<StartupAdmissionEnvelope>().unwrap();
        compare_checked(&default_output_dir(), &artifacts).unwrap();
    }

    #[test]
    fn field_change_changes_every_artifact() {
        let baseline = artifacts_for::<StartupAdmissionEnvelope>().unwrap();
        let changed = artifacts_for::<StartupAdmissionEnvelopeWithField>().unwrap();
        assert_all_changed("field", &baseline, &changed).unwrap();
        assert!(
            std::str::from_utf8(&changed.typescript_file)
                .unwrap()
                .contains("launchNonce: string;")
        );
    }

    #[test]
    fn numeric_schema_is_rejected_without_lossless_wire_semantics() {
        let error = artifacts_for::<StartupAdmissionEnvelopeWithNumber>().unwrap_err();
        assert_eq!(
            error,
            "numeric schema types require explicit lossless wire semantics"
        );
    }

    #[test]
    fn enum_change_changes_every_artifact() {
        let baseline = artifacts_for::<StartupAdmissionEnvelope>().unwrap();
        let changed = artifacts_for::<StartupAdmissionEnvelopeWithEnum>().unwrap();
        assert_all_changed("enum", &baseline, &changed).unwrap();
        assert!(
            std::str::from_utf8(&changed.typescript_file)
                .unwrap()
                .contains("\"incompatible\"")
        );
    }

    #[test]
    fn generated_typescript_contains_the_admission_envelope() {
        let artifacts = artifacts_for::<StartupAdmissionEnvelope>().unwrap();
        let typescript = std::str::from_utf8(&artifacts.typescript_file).unwrap();
        assert!(typescript.contains("export interface ContractIdentity"));
        assert!(typescript.contains("export type FunctionDecisionKind"));
        assert!(typescript.contains("export interface StartupAdmissionEnvelope"));
        assert!(typescript.contains("functions: Array<FunctionDecision>;"));
    }
}
