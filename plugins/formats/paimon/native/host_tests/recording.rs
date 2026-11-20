use crate::host_query_tests::plugin_test_support::{
    HostedPlugin, copy_recording_tree, fixture, neutral_recording_root,
    record_open_document_payloads,
};

pub(super) fn record() {
    let root = neutral_recording_root("paimon-standard-v1-append");
    copy_recording_tree(&fixture("paimon-standard-v1/append"), &root);
    let hosted = HostedPlugin::start("paimon");
    let (session, open) = hosted
        .open_table_root("paimon.open.v1", &root.canonicalize().unwrap(), b"{}")
        .unwrap();
    record_open_document_payloads(
        &hosted,
        "paimon",
        "test-data/paimon-standard-v1/append",
        ("paimon.open.v1", session, open),
        Some("SELECT id, value FROM data ORDER BY id"),
        None,
        |_| {},
    );
}
