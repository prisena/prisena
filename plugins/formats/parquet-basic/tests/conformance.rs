use super::{Case, Driver, require, verify_source};

pub static DRIVER: Driver = Driver {
    manifest: include_str!("../plugin.json"),
    wire_contract: include_str!("../wire-contract.json"),
    read_generated: None,
    fixture: "test-data/prisena-demo.parquet",
    open: Case {
        request: b"{}",
        verify: |value, _| {
            verify_source(value)?;
            require(
                value["schemaVersion"] == "prisena-parquet-basic-open-result-v1"
                    && value["overview"].get("rowCount").is_none(),
                "invalid Open-only result",
            )
        },
    },
    metadata: None,
    preview: None,
    query: None,
    generate: None,
    controls: None,
};
