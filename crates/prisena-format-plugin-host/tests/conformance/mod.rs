//! Test-only authoring seam. Private requests and result oracles live with
//! each plugin; the package harness owns process and authority assertions.

use prisena_format_plugin_host::FormatCapabilitySupervisor;
use serde_json::Value;

#[path = "../../../../plugins/formats/parquet-basic/tests/conformance.rs"]
mod basic;
#[path = "../../../../plugins/formats/parquet/tests/conformance.rs"]
mod parquet;
#[path = "../../../../plugins/formats/parquet-verifier/tests/conformance.rs"]
mod verifier;

#[path = "../../../../plugins/formats/parquet-auditor/tests/conformance.rs"]
mod auditor;

#[path = "../../../../plugins/test-support/parquet-preview.rs"]
mod parquet_preview;

pub type Check = Result<(), String>;

#[derive(Clone, Copy)]
pub struct Case {
    pub request: &'static [u8],
    pub verify: fn(&Value, u64) -> Check,
}

#[derive(Clone, Copy)]
pub struct QueryControls {
    pub hold_request: &'static [u8],
    pub hold_phase: &'static str,
    pub fail_request: &'static [u8],
    pub failure_code: &'static str,
}

pub struct Driver {
    pub manifest: &'static str,
    pub wire_contract: &'static str,
    pub read_generated: Option<fn(&std::path::Path) -> Check>,
    pub fixture: &'static str,
    pub open: Case,
    pub metadata: Option<Case>,
    pub preview: Option<Case>,
    pub query: Option<Case>,
    pub generate: Option<Case>,
    pub controls: Option<QueryControls>,
}

const DRIVERS: [&Driver; 4] = [
    &parquet::DRIVER,
    &basic::DRIVER,
    &verifier::DRIVER,
    &auditor::DRIVER,
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Capabilities {
    pub metadata: bool,
    pub preview: bool,
    pub query: bool,
    pub generate: bool,
}

impl Capabilities {
    pub fn admitted(supervisor: &FormatCapabilitySupervisor, provider: &str) -> Self {
        let has = |function| supervisor.declares_function_for_provider(provider, function);
        Self {
            metadata: has("parquet.schema"),
            preview: has("parquet.preview"),
            query: has("parquet.query"),
            generate: has("parquet.generate"),
        }
    }
}

impl Driver {
    pub fn validate_wire(&self, operation: &str, direction: &str, value: &Value) -> Check {
        let contract: Value =
            serde_json::from_str(self.wire_contract).map_err(|_| "invalid private schema")?;
        let schema = contract["operations"]
            .get(operation)
            .and_then(|operation| operation.get(direction))
            .ok_or("private operation schema is missing")?;
        validate_schema(schema, value, 0)
    }

    pub fn provider_id(&self) -> String {
        let manifest: Value = serde_json::from_str(self.manifest).expect("driver source manifest");
        manifest["native"]["workerGroupId"]
            .as_str()
            .expect("manifest declares its provider")
            .to_owned()
    }

    /// A build may omit an optional source capability, but every admitted
    /// capability needs an executable private oracle before any Worker starts.
    pub fn check_capabilities(&self, capabilities: Capabilities) -> Check {
        let manifest: Value = serde_json::from_str(self.manifest).map_err(|e| e.to_string())?;
        let declared = manifest["capabilities"]
            .as_array()
            .ok_or("driver manifest lacks capabilities")?;
        for (name, admitted, oracle) in [
            ("open", true, true),
            (
                "metadataPreview",
                capabilities.metadata,
                self.metadata.is_some(),
            ),
            ("dataPreview", capabilities.preview, self.preview.is_some()),
            ("query", capabilities.query, self.query.is_some()),
            ("generate", capabilities.generate, self.generate.is_some()),
        ] {
            if admitted && (!declared.iter().any(|value| value == name) || !oracle) {
                return Err(format!(
                    "admitted {name} lacks a declared conformance oracle"
                ));
            }
        }
        if capabilities.generate && self.read_generated.is_none() {
            return Err("Generate lacks independent readback".into());
        }
        if self.controls.is_some() && self.query.is_none() {
            return Err("deterministic Query controls require a Query oracle".into());
        }
        Ok(())
    }
}

/// Registration names drivers, never private payload variants. A new plugin
/// cannot receive a successful conformance result without registering an oracle.
pub fn driver(plugin_id: &str) -> Result<&'static Driver, String> {
    DRIVERS
        .into_iter()
        .find(|driver| {
            let manifest: Value = serde_json::from_str(driver.manifest).unwrap();
            manifest["id"] == plugin_id
        })
        .ok_or_else(|| format!("plugin {plugin_id} has no conformance driver"))
}

pub fn driver_for_provider(provider: &str) -> Result<&'static Driver, String> {
    DRIVERS
        .into_iter()
        .find(|driver| driver.provider_id() == provider)
        .ok_or_else(|| format!("provider {provider} has no conformance driver"))
}

pub fn require(condition: bool, message: &str) -> Check {
    condition.then_some(()).ok_or_else(|| message.to_owned())
}

pub fn verify_source(value: &Value) -> Check {
    require(
        value["overview"]["sourceRevision"]
            .as_str()
            .is_some_and(|v| !v.is_empty())
            && value["overview"]["sessionId"]
                .as_str()
                .is_some_and(|v| !v.is_empty()),
        "Open lacks its Session/Revision identity",
    )
}

/// The deliberately small declarative subset used by these test-owned schemas.
/// Values never enter an error message or a diagnostic log.
fn validate_schema(schema: &Value, value: &Value, depth: usize) -> Check {
    if depth > 64 {
        return Err("private schema nesting exceeds the test bound".into());
    }
    if let Some(expected) = schema.get("const") {
        require(value == expected, "private schema constant mismatch")?;
    }
    let matches_type = |kind: &str| match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "integer" => value.is_u64() || value.is_i64(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => false,
    };
    if let Some(kind) = schema.get("type") {
        let valid = kind.as_str().is_some_and(matches_type)
            || kind.as_array().is_some_and(|kinds| {
                kinds
                    .iter()
                    .any(|kind| kind.as_str().is_some_and(matches_type))
            });
        require(valid, "private schema type mismatch")?;
    }
    if let Some(minimum) = schema.get("minimum").and_then(Value::as_f64) {
        require(
            value.as_f64().is_some_and(|value| value >= minimum),
            "private schema minimum violated",
        )?;
    }
    if let Some(object) = value.as_object() {
        if let Some(required) = schema.get("required").and_then(Value::as_array) {
            for key in required {
                require(
                    key.as_str().is_some_and(|key| object.contains_key(key)),
                    "private schema required field missing",
                )?;
            }
        }
        for (key, value) in object {
            if let Some(field) = schema["properties"].get(key) {
                validate_schema(field, value, depth + 1)?;
            } else if schema["additionalProperties"] == false {
                return Err("private schema contains an undeclared field".into());
            }
        }
    }
    Ok(())
}

pub fn read_region_with_duckdb(path: &std::path::Path) -> Check {
    let reader = std::env::var_os("PRISENA_PLUGIN_TEST_DUCKDB").unwrap_or_else(|| "duckdb".into());
    let path = path
        .to_str()
        .ok_or("generated path is not UTF-8")?
        .replace('\'', "''");
    let sql = format!(
        "SELECT count(*) AS rows, min(r_regionkey) AS first_key, max(r_regionkey) AS last_key, list(r_name ORDER BY r_regionkey) AS names FROM read_parquet('{path}')"
    );
    let output = std::process::Command::new(reader)
        .args(["-init", "/dev/null", "-json", "-c", &sql])
        .output()
        .map_err(|_| "independent reader unavailable; configure PRISENA_PLUGIN_TEST_DUCKDB")?;
    require(
        output.status.success(),
        "independent generated-output readback failed",
    )?;
    let rows: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "independent reader returned invalid JSON")?;
    require(
        rows == serde_json::json!([{"rows":5,"first_key":0,"last_key":4,
        "names":["AFRICA","AMERICA","ASIA","EUROPE","MIDDLE EAST"]}]),
        "independent REGION schema/count/value mismatch",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn private_contracts_reject_unknown_request_fields_and_foreign_results() {
        let driver = driver("parquet-verifier").unwrap();
        driver
            .validate_wire("parquet.query.v1", "request", &json!({"sql":"select 1"}))
            .unwrap();
        assert!(
            driver
                .validate_wire(
                    "parquet.query.v1",
                    "request",
                    &json!({"sql":"select 1", "anotherSession":"secret-sentinel"})
                )
                .is_err()
        );
        assert!(
            driver
                .validate_wire(
                    "parquet.query.v1",
                    "result",
                    &json!({"schemaVersion":"foreign"})
                )
                .is_err()
        );
        assert!(
            driver
                .validate_wire("parquet.schema.v1", "result", &json!({}))
                .is_err()
        );
    }

    #[test]
    fn every_admitted_optional_capability_requires_an_oracle() {
        let full = driver("parquet").unwrap();
        let all = Capabilities {
            metadata: true,
            preview: true,
            query: true,
            generate: true,
        };
        full.check_capabilities(all).unwrap();
        full.check_capabilities(Capabilities::default()).unwrap();
        driver("parquet-verifier")
            .unwrap()
            .check_capabilities(Capabilities::default())
            .unwrap();
        for name in ["metadataPreview", "dataPreview", "query", "generate"] {
            let mut missing = Driver { ..parquet::DRIVER };
            match name {
                "metadataPreview" => missing.metadata = None,
                "dataPreview" => missing.preview = None,
                "query" => missing.query = None,
                "generate" => missing.generate = None,
                _ => unreachable!(),
            }
            assert!(missing.check_capabilities(all).unwrap_err().contains(name));
        }
        driver("parquet-basic")
            .unwrap()
            .check_capabilities(Capabilities::default())
            .unwrap();
        assert!(
            driver("parquet-basic")
                .unwrap()
                .check_capabilities(all)
                .is_err()
        );
        assert!(driver("unregistered-plugin").is_err());
    }

    #[test]
    fn preview_oracles_reject_placeholder_rows_wrong_columns_types_and_values() {
        for driver in [&parquet::DRIVER, &auditor::DRIVER] {
            let verify = driver.preview.unwrap().verify;
            let valid = parquet_preview::demo_preview_fixture();
            verify(&valid, 6000).unwrap();
            assert!(
                verify(
                    &json!({"kind":"rows","total":6000,"rows":[null,null,null]}),
                    6000
                )
                .is_err()
            );
            let mut wrong = valid.clone();
            wrong["rows"][0][0] = json!("999");
            assert!(verify(&wrong, 6000).is_err());
            wrong = valid.clone();
            wrong["columns"][0]["name"] = json!("foreign_column");
            assert!(verify(&wrong, 6000).is_err());
            wrong = valid.clone();
            wrong["columns"][0]["type"] = json!("Utf8");
            assert!(verify(&wrong, 6000).is_err());
            wrong = valid.clone();
            wrong["rows"][0] = json!([]);
            assert!(verify(&wrong, 6000).is_err());
            wrong = valid;
            wrong["rows"][0][3] = json!("0");
            assert!(verify(&wrong, 6000).is_err());
        }
    }

    #[test]
    fn metadata_oracle_accepts_evidence_and_rejects_wrong_schema() {
        let case = parquet::DRIVER.metadata.unwrap();
        let valid = json!({"status":"available", "items":[{"name":"vendor_id"}]});
        (case.verify)(&valid, 6000).unwrap();
        assert!((case.verify)(&json!({"status":"available", "items":[]}), 6000).is_err());
        assert!(
            (case.verify)(
                &json!({"status":"available", "items":[{"name":"wrong"}]}),
                6000
            )
            .is_err()
        );
        assert!((case.verify)(&json!({"status":"unavailable"}), 6000).is_err());
    }

    #[test]
    fn query_oracles_reject_foreign_profiles_and_wrong_values() {
        let full = json!({"schemaVersion":"prisena-datafusion-query-result-v1",
            "output":{"execution":{"totalRows":1,"rows":[["6000"]]}}});
        let verifier = json!({"schemaVersion":"prisena-parquet-verifier-query-result-v1",
            "result":{"fields":[{"label":"total","type":"Int64"}],"total":1,"cells":[["6000"]]}});
        let a = parquet::DRIVER.query.unwrap().verify;
        let b = super::verifier::DRIVER.query.unwrap().verify;
        a(&full, 6000).unwrap();
        b(&verifier, 6000).unwrap();
        assert!(a(&verifier, 6000).is_err());
        assert!(b(&full, 6000).is_err());
        assert!(a(&full, 5).is_err());
        assert!(b(&verifier, 5).is_err());
        assert!(a(&json!({"schemaVersion":"unknown"}), 6000).is_err());
        assert!(b(&json!({"schemaVersion":"unknown"}), 6000).is_err());
    }

    #[test]
    fn full_open_uses_the_fixture_count_including_generated_region() {
        let open = json!({"schemaVersion":"prisena-parquet-open-result-v1",
            "overview":{"sessionId":"session-1","sourceRevision":"r1","rowCount":5},
            "structureCoverage":{"complete":true}});
        (parquet::DRIVER.open.verify)(&open, 5).unwrap();
        assert!((parquet::DRIVER.open.verify)(&open, 6000).is_err());
    }
}
