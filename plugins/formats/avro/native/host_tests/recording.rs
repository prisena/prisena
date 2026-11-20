use prisena_model::document::OperationRef;
use serde_json::json;

use crate::host_query_tests::plugin_test_support::record_document_payloads;

pub(super) fn record() {
    record_document_payloads(
        "avro",
        "avro.open.v1",
        "avro-demo-v1.avro",
        "SELECT * FROM data LIMIT 10",
        None,
        |recorder| {
            // A completed detail embeds its first byte windows. Also record
            // the lazy reads for original framing and decoded payloads.
            for block in [0, 1] {
                for view in ["stored", "decoded"] {
                    recorder.project(&OperationRef::with_request(
                        "avro.block-bytes",
                        json!({"request":{"block":block,"view":view},"window":0}),
                    ));
                }
            }
        },
    );
}
