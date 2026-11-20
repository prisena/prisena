use prisena_model::document::{DocumentPageResultV1, OperationRef};
use serde_json::json;

use crate::host_query_tests::plugin_test_support::{HostedPlugin, record_open_document_payloads};

use super::fixtures::{ORDINARY_RECORDING_NAME, open_table, ordinary_recording};

pub(super) fn record() {
    let source = ordinary_recording();
    let hosted = HostedPlugin::start("delta");
    let (session, open) = open_table(&hosted, &source.root, "record-delta", b"{}").unwrap();
    record_open_document_payloads(
        &hosted,
        "delta",
        &format!("test-data/{ORDINARY_RECORDING_NAME}"),
        ("delta.open.v1", session, open),
        Some(
            "SELECT region, count(*) AS rows, sum(id) AS ids FROM data GROUP BY region ORDER BY region",
        ),
        None,
        |recorder| {
            // The tombstone listing beyond the bounded navigation crawl.
            if let Some(value) = recorder.project(&OperationRef::with_request(
                "delta.state",
                json!({"section":"tombstones"}),
            )) {
                let result: DocumentPageResultV1 = serde_json::from_value(value).unwrap();
                result.validate().unwrap();
                recorder.page(&result.page);
            }
        },
    );
}
