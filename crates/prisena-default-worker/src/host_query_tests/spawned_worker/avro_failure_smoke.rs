use super::failure_smoke_support::{assert_owned_failure_logs, malformed_open};
use super::*;

#[test]
#[ignore = "needs a paired avro-development Worker with Developer Detail"]
fn avro_reports_truncated_header_and_out_of_scope_block_reads() {
    let _serial = one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn_with_detail("avro", true);
    let operation = &hosted.spawned().open_operation;
    let open_failed = malformed_open(&hosted, "avro-truncated", "avro", b"Obj\x01");
    let failure = open_failed.failure.as_ref().unwrap();
    assert_eq!(state(&open_failed), JobState::Failed);
    assert_eq!(failure.code.as_deref(), Some("avroReadFailed"));
    assert_eq!(failure.subject.as_deref(), Some("metadata"));
    assert_eq!(
        failure
            .diagnostic
            .as_ref()
            .map(|detail| detail.message.as_str()),
        Some("Avro declared extent is outside the source or overflows"),
    );

    let (session, _) = hosted
        .open_file(operation, &fixture("avro-demo-v1.avro"), b"{}")
        .unwrap();
    let block_failed = hosted
        .live_read(
            "avro.block-bytes.v1",
            &session,
            serde_json::json!({ "request": { "block": 999, "view": "stored" }, "window": 0 }),
        )
        .unwrap_err();
    let failure = block_failed.failure.as_ref().unwrap();
    assert_eq!(state(&block_failed), JobState::Failed);
    assert_eq!(failure.code.as_deref(), Some("unknownBlock"));
    assert_eq!(failure.subject.as_deref(), Some("avro"));
    assert_eq!(
        failure
            .developer_detail
            .as_ref()
            .map(|detail| detail.message.as_str()),
        Some("The requested Block is outside the retained Avro framing inventory"),
    );
    assert_owned_failure_logs(
        &hosted,
        "plugins/formats/avro/native/src/lib.rs:",
        &[
            (operation, &open_failed),
            ("avro.block-bytes.v1", &block_failed),
        ],
    );
}
