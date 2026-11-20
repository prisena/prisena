use prisena_model::document::{DocumentPageResultV1, OperationRef};
use serde_json::json;

use crate::host_query_tests::plugin_test_support::{HostedPlugin, record_open_document_payloads};

use super::document::{self, FIXTURE_NAME};

pub(super) fn record() {
    let (root, metadata) = document::recording();
    let hosted = HostedPlugin::start("iceberg");
    let (session, open) =
        document::open_payload(&hosted, &root, Some(&metadata), "record-iceberg").unwrap();
    record_open_document_payloads(
        &hosted,
        "iceberg",
        &format!("test-data/{FIXTURE_NAME}"),
        ("iceberg.open.v1", session, open),
        None,
        None,
        |recorder| {
            // Keep the default requests beyond the section and offset
            // requests named by the Document, including captured raw JSON.
            for function in [
                "iceberg.schema",
                "iceberg.snapshots",
                "iceberg.metadata",
                "iceberg.history",
                "iceberg.raw",
            ] {
                if let Some(value) =
                    recorder.project(&OperationRef::with_request(function, json!({})))
                {
                    let result: DocumentPageResultV1 = serde_json::from_value(value).unwrap();
                    result.validate().unwrap();
                    recorder.page(&result.page);
                }
            }
        },
    );
}
