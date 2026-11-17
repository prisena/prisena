use super::failure_smoke_support::{assert_owned_failure_logs, malformed_open};
use super::*;

#[test]
#[ignore = "needs a paired orc-development Worker with Developer Detail"]
fn orc_reports_corrupt_open_and_out_of_scope_stream_reads() {
    let _serial = one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn_with_detail("orc", true);
    let spawned = hosted.spawned();
    let open_failed = malformed_open(&hosted, "orc-corrupt", "orc", b"ORC\0");
    let failure = open_failed.failure.as_ref().unwrap();
    assert_eq!(state(&open_failed), JobState::Failed);
    assert_eq!(failure.code.as_deref(), Some("orcInspectionFailed"));
    assert_eq!(failure.subject.as_deref(), Some("metadata"));
    assert_eq!(
        failure
            .diagnostic
            .as_ref()
            .map(|detail| detail.message.as_str()),
        Some("ORC postscript length is invalid or overlaps the header"),
    );

    let (session, _) = hosted
        .open_file(
            &spawned.open_operation,
            &fixture("orc-inspection-v1.orc"),
            b"{}",
        )
        .unwrap();
    let stream_failed = hosted
        .live_read(
            "orc.stream-bytes.v1",
            &session,
            serde_json::json!({ "request": { "stripe": 999, "stream": 0 }, "window": 0 }),
        )
        .unwrap_err();
    let failure = stream_failed.failure.as_ref().unwrap();
    assert_eq!(state(&stream_failed), JobState::Failed);
    assert_eq!(failure.code.as_deref(), Some("unknownStream"));
    assert_eq!(failure.subject.as_deref(), Some("orc"));
    assert_eq!(
        failure
            .developer_detail
            .as_ref()
            .map(|detail| detail.message.as_str()),
        Some("The requested Stripe or Stream is outside the retained ORC metadata"),
    );

    assert_owned_failure_logs(
        &hosted,
        "plugins/formats/orc/native/src/lib.rs:",
        &[
            (spawned.open_operation.as_str(), &open_failed),
            ("orc.stream-bytes.v1", &stream_failed),
        ],
    );
}
