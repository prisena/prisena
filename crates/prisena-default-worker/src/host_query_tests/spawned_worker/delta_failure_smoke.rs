use prisena_model::document::OpenDocumentResultV1;
use serde_json::json;

use super::failure_smoke_support::assert_owned_failure_logs;
use super::table_rows::Probe;
use super::*;
use crate::plugin_host_tests::plugin_delta::{
    fixtures::{Source, open_table},
    ordinary_fixture,
};

const PRODUCER: &str = "plugins/formats/delta/native/src/";

fn assert_job_failure(
    snapshot: &JobSnapshot,
    code: &str,
    subject: &str,
    file: &str,
    detail: Option<&str>,
) {
    assert_eq!(state(snapshot), JobState::Failed, "{snapshot:?}");
    assert!(snapshot.result.is_none());
    let failure = snapshot.failure.as_ref().unwrap();
    assert_eq!(failure.code.as_deref(), Some(code), "{failure:?}");
    assert_eq!(failure.subject.as_deref(), Some(subject), "{failure:?}");
    let origin = failure.origin.as_deref().unwrap();
    assert!(origin.starts_with(PRODUCER), "{origin}");
    assert!(origin[PRODUCER.len()..].starts_with(file), "{origin}");
    assert_eq!(
        failure
            .developer_detail
            .as_ref()
            .map(|d| d.message.as_str()),
        detail,
        "{failure:?}"
    );
}

#[test]
#[ignore = "requires a source-bound delta-development Worker with Developer Detail"]
fn delta_reports_local_failure_boundaries_and_preserves_worker_ownership() {
    let _serial = one_spawned_worker_at_a_time();
    for allow_detail in [true, false] {
        let hosted = HostedPlugin::spawn_with_detail("delta", allow_detail);
        let mut probe = Probe::started(&hosted);
        let source = Source::new();
        let ordinary = source.root.join("diagnostics");
        ordinary_fixture::fixture(&ordinary, "normal");
        let ordinary = ordinary.canonicalize().unwrap();

        let open = open_table(&hosted, &ordinary, "delta-invalid-open", b"[]").unwrap_err();
        assert_job_failure(
            &open,
            "privateSchemaMismatch",
            "delta-open",
            "lib.rs:",
            allow_detail.then_some("Delta operation requests must be JSON objects"),
        );
        let (session, document) =
            open_table(&hosted, &ordinary, "delta-diagnostics-retry", b"{}").unwrap();
        let document: OpenDocumentResultV1 = serde_json::from_slice(&document).unwrap();
        document.validate().unwrap();
        probe.source_open(&ordinary);

        let raw = hosted
            .workbench
            .project_retained(
                "delta.raw.v1",
                &session,
                PrivateFormatPayload::new(br#"{"section":"log","version":"70"}"#.to_vec()).unwrap(),
            )
            .unwrap_err()
            .operation_failure
            .unwrap();
        assert_eq!(raw.code, "invalidWindow");
        assert_eq!(raw.subject, "delta-raw-log");
        let raw_origin = raw.origin.as_deref().unwrap();
        assert!(raw_origin.starts_with("plugins/formats/delta/native/src/document.rs:"));
        assert_eq!(
            raw.developer_detail.as_ref().map(|d| d.message.as_str()),
            allow_detail.then_some(
                "This Session has no captured Delta log entry for the requested version"
            )
        );

        let footer = hosted
            .live_read(
                "delta.physical.v1",
                &session,
                json!({"activeFile":0,"section":"file","revision":"different-revision"}),
            )
            .unwrap_err();
        assert_job_failure(
            &footer,
            "sourceChanged",
            "delta-physical-revision",
            "footer_inspection.rs:",
            allow_detail
                .then_some("The requested footer revision differs from the Delta Session revision"),
        );
        hosted
            .live_read(
                "delta.physical.v1",
                &session,
                json!({"activeFile":0,"section":"file","revision":document.overview.source_revision}),
            )
            .unwrap();
        probe.query_idle(&hosted);
        assert!(
            hosted
                .workbench
                .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
                .unwrap()
        );
        probe.source_closed(&ordinary);

        let no_rows = source.root.join("metadata-only");
        ordinary_fixture::fixture(&no_rows, "unsupported");
        let (session, _) = open_table(&hosted, &no_rows, "delta-metadata-only", b"{}").unwrap();
        let preview = hosted
            .live_read(
                "delta.preview.v1",
                &session,
                json!({"request":{},"offset":0,"limit":1}),
            )
            .unwrap_err();
        let unadmitted =
            allow_detail.then_some("This Delta Session has no admitted source for logical rows");
        let profile_reason = "The row reader does not support this table's log or file layout";
        assert_job_failure(
            &preview,
            "deltaRowsUnsupported",
            profile_reason,
            "preview.rs:",
            unadmitted,
        );
        let job =
            hosted.submit_function_query("delta.query", &session, "SELECT COUNT(*) FROM data");
        let query = hosted.wait_terminal(&job);
        assert_job_failure(
            &query,
            "deltaRowsUnsupported",
            profile_reason,
            "checked_query_binding.rs:",
            unadmitted,
        );
        probe.query_idle(&hosted);
        assert!(
            hosted
                .workbench
                .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
                .unwrap()
        );
        probe.source_closed(&no_rows);

        assert_owned_failure_logs(
            &hosted,
            PRODUCER,
            &[("delta.open.v1", &open), ("delta.physical.v1", &footer)],
        );
        let spawned = hosted.spawned();
        let log = spawned
            .supervisor
            .worker_log_snapshot(&spawned.entry_reference, None)
            .unwrap()
            .unwrap();
        assert!(log.records.iter().any(|record| {
            matches!(&record.event, WorkerLogEvent::Failure(failure)
                if matches!(&failure.scope, WorkerFailureScope::Projection(worker_session)
                    if worker_session == &document.overview.session_id)
                    && failure.operation == "delta.raw.v1"
                    && failure.code == raw.code
                    && failure.origin.as_deref() == Some(raw_origin))
        }));
        probe.finish(hosted);
    }
}
