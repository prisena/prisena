use std::path::PathBuf;

use crate::host_query_tests::plugin_test_support::{
    HostedPlugin, copy_recording_file, copy_recording_tree, neutral_recording_root,
    record_open_document_payloads,
};

pub(super) fn record() {
    let hosted = HostedPlugin::start("hudi");
    let root = cow_recording_root();
    let (session, open) = hosted
        .open_table_root("hudi.open.v1", &root, b"{}")
        .unwrap();
    record_open_document_payloads(
        &hosted,
        "hudi",
        COW_RECORDING_SOURCE,
        ("hudi.open.v1", session, open),
        Some(r#"SELECT id, name, "isActive", "longField", "doubleField" FROM data ORDER BY id"#),
        None,
        |_| {},
    );
}

/// The tracked source of the Browser Mock recording: the timeline metadata of
/// the official hudi-rs v6 non-partitioned COW sample table.
const COW_RECORDING_SOURCE: &str = "test-data/hudi-v6-cow";

/// The official hudi-rs v6 non-partitioned COW sample, assembled at the neutral
/// recording location from tracked inputs only: its timeline metadata
/// (`COW_RECORDING_SOURCE`) and its two base-file versions, restored to their
/// original names from their copies in
/// `crates/prisena-parquet-admission/checks/hudi_v6` after each is checked
/// against its recorded SHA-256, beside the empty archive namespace the sample
/// declares.
fn cow_recording_root() -> PathBuf {
    use sha2::{Digest, Sha256};
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = neutral_recording_root("hudi-v6-cow");
    let hoodie = root.join(".hoodie");
    std::fs::create_dir_all(hoodie.join("archived")).unwrap();
    copy_recording_tree(
        &repository.join(COW_RECORDING_SOURCE).join(".hoodie"),
        &hoodie,
    );
    let base = repository.join("crates/prisena-parquet-admission/checks/hudi_v6");
    let provenance: serde_json::Value =
        serde_json::from_slice(&std::fs::read(base.join("FIXTURE_PROVENANCE.json")).unwrap())
            .unwrap();
    let mut restored = 0;
    for file in provenance["files"].as_array().unwrap() {
        let Some(name) = file["member"]
            .as_str()
            .unwrap()
            .strip_prefix("v6_nonpartitioned/")
        else {
            continue;
        };
        let copy = base.join("testdata").join(file["copy"].as_str().unwrap());
        let bytes = std::fs::read(&copy).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            file["sha256"].as_str().unwrap()
        );
        copy_recording_file(&copy, &root.join(name));
        restored += 1;
    }
    assert_eq!(restored, 2, "the sample's two base-file versions");
    root.canonicalize().unwrap()
}
