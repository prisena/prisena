use super::{Case, Driver, QueryControls, require, verify_source};

pub static DRIVER: Driver = Driver {
    manifest: include_str!("../plugin.json"),
    wire_contract: include_str!("../wire-contract.json"),
    read_generated: Some(super::read_region_with_duckdb),
    fixture: "test-data/prisena-demo.parquet",
    open: Case {
        request: b"{}",
        verify: |value, _expected| {
            verify_source(value)?;
            require(
                value["schemaVersion"] == "prisena-parquet-auditor-open-result-v1"
                    && value["overview"]["auditorModel"] == "parquet-auditor-open-v1"
                    && value["overview"]["rowCount"] == _expected,
                "invalid auditor Open",
            )
        },
    },
    metadata: Some(Case {
        request: b"{}",
        verify: |value, _| {
            require(
                value["status"] == "available"
                    && value["items"].as_array().is_some_and(|items| {
                        items.iter().any(|field| field["name"] == "vendor_id")
                    }),
                "auditor Schema lacks fixture field",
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
                "invalid auditor Preview",
            )
        },
    }),
    query: Some(Case {
        request: br#"{"sql":"select count(*) as total from data"}"#,
        verify: |value, expected| {
            require(
                value["schemaVersion"] == "prisena-parquet-auditor-query-result-v1"
                    && value["result"]["fields"]
                        .as_array()
                        .is_some_and(|fields| fields.len() == 1)
                    && value["result"]["fields"][0]["label"] == "total"
                    && value["result"]["total"] == 1
                    && value["result"]["cells"] == serde_json::json!([[expected.to_string()]])
                    && value.get("output").is_none(),
                "invalid auditor count result",
            )
        },
    }),
    generate: Some(Case {
        request: br#"{"scaleFactor":"0.001","tables":["region"],"formats":["parquet"]}"#,
        verify: |value, _| {
            require(
                value["schemaVersion"] == "prisena-parquet-auditor-generation-result-v1"
                    && value["complete"] == true
                    && value["outputCount"] == 1,
                "invalid auditor Generate",
            )
        },
    }),
    controls: Some(QueryControls {
        hold_request: br#"{"sql":"/* prisena-auditor:hold */ select count(*) from data"}"#,
        hold_phase: "auditorHold",
        fail_request: br#"{"sql":"/* prisena-auditor:fail */ select 1"}"#,
        failure_code: "auditorInjectedFailure",
    }),
};
