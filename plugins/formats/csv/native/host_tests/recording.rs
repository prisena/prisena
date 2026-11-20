use crate::host_query_tests::plugin_test_support::record_document_payloads;

pub(super) fn record() {
    record_document_payloads(
        "csv",
        "csv.open.v1",
        "csv-standard-v1.csv",
        "SELECT * FROM data LIMIT 100",
        None,
        |_| {},
    );
}
