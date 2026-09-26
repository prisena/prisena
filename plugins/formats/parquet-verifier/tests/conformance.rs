use super::{Case, Driver, QueryControls, require, verify_source};

pub static DRIVER: Driver = Driver {
    manifest: include_str!("../plugin.json"),
    wire_contract: include_str!("../wire-contract.json"),
    read_generated: Some(super::read_region_with_duckdb),
    fixture: "test-data/prisena-demo.parquet",
    open: Case {
        request: b"{}",
        verify: |value, _| {
            verify_source(value)?;
            require(
                value["schemaVersion"] == "prisena-parquet-verifier-open-result-v1"
                    && value["overview"]["verifierModel"] == "parquet-verifier-open-v1"
                    && value["overview"].get("rowCount").is_none(),
                "invalid verifier Open",
            )
        },
    },
    metadata: None,
    preview: None,
    query: Some(Case {
        request: br#"{"sql":"select count(*) as total from data"}"#,
        verify: |value, expected| {
            require(
                value["schemaVersion"] == "prisena-parquet-verifier-query-result-v1"
                    && value["result"]["fields"]
                        .as_array()
                        .is_some_and(|fields| fields.len() == 1)
                    && value["result"]["fields"][0]["label"] == "total"
                    && value["result"]["total"] == 1
                    && value["result"]["cells"] == serde_json::json!([[expected.to_string()]])
                    && value.get("output").is_none(),
                "invalid verifier count result",
            )
        },
    }),
    generate: Some(Case {
        request: br#"{"scaleFactor":"0.001","tables":["region"],"formats":["parquet"]}"#,
        verify: |value, _| {
            require(
                value["schemaVersion"] == "prisena-parquet-verifier-generation-result-v1"
                    && value["complete"] == true
                    && value["outputCount"] == 1,
                "invalid verifier Generate",
            )
        },
    }),
    controls: Some(QueryControls {
        hold_request: br#"{"sql":"/* prisena-verifier:hold */ select count(*) from data"}"#,
        hold_phase: "verifierHold",
        fail_request: br#"{"sql":"/* prisena-verifier:fail */ select 1"}"#,
        failure_code: "verifierInjectedFailure",
    }),
};
