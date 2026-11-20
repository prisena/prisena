use prisena_model::document::{DocumentPageResultV1, OperationRef};
use serde_json::json;

use crate::host_query_tests::plugin_test_support::record_document_payloads;

pub(super) fn record() {
    record_document_payloads(
        "orc",
        "orc.open.v1",
        "orc-index-v1.orc",
        "SELECT * FROM data LIMIT 100",
        None,
        |recorder| {
            // The bounded crawl follows two inventory links. Record the
            // other two Streams, UTF-8 Bloom and DATA, and their live windows.
            for stream in [2, 3] {
                let operation = OperationRef::with_request(
                    "orc.streams",
                    json!({ "stripe": 0, "stream": stream }),
                );
                if let Some(value) = recorder.project(&operation) {
                    let result: DocumentPageResultV1 = serde_json::from_value(value).unwrap();
                    recorder.page(&result.page);
                }
            }
        },
    );
}
