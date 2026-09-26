use super::{Case, Check, Driver, require, verify_source};
use serde_json::Value;

pub static DRIVER: Driver = Driver {
    manifest: include_str!("../plugin.json"),
    wire_contract: include_str!("../wire-contract.json"),
    read_generated: Some(super::read_region_with_duckdb),
    fixture: "test-data/prisena-demo.parquet",
    open: Case {
        request: b"{}",
        verify: |value, rows| {
            verify_source(value)?;
            require(
                value["schemaVersion"] == "prisena-parquet-open-result-v1"
                    && value["overview"]["rowCount"] == rows
                    && value["structureCoverage"]["complete"] == true,
                "invalid full Parquet Open",
            )
        },
    },
    metadata: Some(Case {
        request: b"{}",
        verify: |value, _| {
            require(
                value["status"] == "available" && contains_field(&value["items"], "vendor_id"),
                "Schema lacks fixture vendor_id",
            )
        },
    }),
    preview: Some(Case {
        request: br#"{"scope":{"kind":"file"},"offset":0,"limit":3}"#,
        verify: |value, rows| {
            require(
                value["kind"] == "rows"
                    && value["total"] == rows
                    && value["rows"].as_array().is_some_and(|rows| rows.len() == 3),
                "invalid bounded Parquet Preview",
            )
        },
    }),
    query: Some(Case {
        request: br#"{"sql":"select count(*) as total from data"}"#,
        verify: verify_count,
    }),
    generate: Some(Case {
        request: br#"{"scaleFactor":"0.001","tables":["region"],"formats":["parquet"]}"#,
        verify: |value, _| {
            require(
                value["schemaVersion"] == "prisena-parquet-generation-result-v1",
                "invalid Parquet Generate profile",
            )
        },
    }),
    controls: None,
};

fn contains_field(items: &Value, expected: &str) -> bool {
    items.as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["name"] == expected || contains_field(&item["children"], expected))
    })
}

fn verify_count(value: &Value, expected: u64) -> Check {
    require(
        value["schemaVersion"] == "prisena-datafusion-query-result-v1"
            && value["output"]["execution"]["totalRows"] == 1
            && value["output"]["execution"]["rows"] == serde_json::json!([[expected.to_string()]]),
        "invalid Parquet count result",
    )
}
