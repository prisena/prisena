use super::failure_smoke_support::{assert_owned_failure_logs, malformed_open};
use super::*;

#[test]
#[ignore = "needs a paired duckdb-development Worker with Developer Detail"]
fn duckdb_reports_corrupt_open_and_out_of_scope_preview() {
    let _serial = one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn_with_detail("duckdb", true);
    let operation = &hosted.spawned().open_operation;
    let open_failed = malformed_open(
        &hosted,
        "duckdb-malformed",
        "duckdb",
        b"invalid DuckDB file",
    );
    let failure = open_failed.failure.as_ref().unwrap();
    assert_eq!(state(&open_failed), JobState::Failed);
    assert_eq!(failure.code.as_deref(), Some("duckdbNativeOpen"));
    assert_eq!(failure.subject.as_deref(), Some("duckdb"));
    assert!(
        failure
            .diagnostic
            .as_ref()
            .unwrap()
            .message
            .starts_with("duckdbNativeOpen (read-only-descriptor)"),
    );
    assert!(
        failure
            .origin
            .as_deref()
            .unwrap()
            .starts_with("plugins/formats/duckdb/native/src/lib.rs:")
    );

    let (session, _) = hosted
        .open_file(operation, &fixture("duckdb-metadata-small.duckdb"), b"{}")
        .unwrap();
    let preview_failed = hosted
        .live_read(
            "duckdb.preview.v1",
            &session,
            serde_json::json!({ "request": { "table": 999 }, "offset": 0, "limit": 1 }),
        )
        .unwrap_err();
    let failure = preview_failed.failure.as_ref().unwrap();
    assert_eq!(state(&preview_failed), JobState::Failed);
    assert_eq!(failure.code.as_deref(), Some("invalidRequest"));
    assert_eq!(failure.subject.as_deref(), Some("duckdb-table"));
    assert_eq!(
        failure
            .developer_detail
            .as_ref()
            .map(|detail| detail.message.as_str()),
        Some("The requested Preview table is outside the retained DuckDB catalog"),
    );
    assert!(
        failure
            .origin
            .as_deref()
            .unwrap()
            .starts_with("plugins/formats/duckdb/native/src/preview.rs:")
    );
    assert_owned_failure_logs(
        &hosted,
        "plugins/formats/duckdb/native/src/",
        &[
            (operation, &open_failed),
            ("duckdb.preview.v1", &preview_failed),
        ],
    );
}
