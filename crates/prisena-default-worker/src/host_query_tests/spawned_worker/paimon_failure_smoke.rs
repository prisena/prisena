use serde_json::json;

use super::failure_smoke_support::assert_owned_failure_logs;
use super::table_rows::Probe;
use super::*;
use crate::plugin_host_tests::plugin_paimon::fixtures::{Source, footers, open};

const PRODUCER: &str = "plugins/formats/paimon/native/src/";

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
    assert!(
        origin
            .strip_prefix(PRODUCER)
            .is_some_and(|site| site.starts_with(file)),
        "{origin}"
    );
    assert_eq!(
        failure
            .developer_detail
            .as_ref()
            .map(|d| d.message.as_str()),
        detail,
        "{failure:?}",
    );
}

#[test]
#[ignore = "requires a source-bound paimon-development Worker with Developer Detail"]
fn paimon_reports_local_failure_boundaries_with_the_original_accounts() {
    let _serial = one_spawned_worker_at_a_time();
    for allow_detail in [true, false] {
        let hosted = HostedPlugin::spawn_with_detail("paimon", allow_detail);
        let mut probe = Probe::started(&hosted);
        let append = Source::new("append");
        hosted
            .workbench
            .accept_local_source(
                "paimon.open.v1",
                "paimon-invalid-open",
                LocalSourceSelection::TableRoot(&append.0),
            )
            .unwrap();
        let invalid = hosted
            .workbench
            .submit_job(
                "paimon.open.v1",
                &FormatJobTarget::Opening {
                    open_request_id: "paimon-invalid-open".into(),
                },
                PrivateFormatPayload::new(b"[]".to_vec()).unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap();
        let invalid = hosted.wait_terminal(&invalid);
        assert_job_failure(
            &invalid,
            "privateSchemaMismatch",
            "paimon-open",
            "lib.rs:",
            allow_detail.then_some("Paimon operation requests must be JSON objects"),
        );
        let (session, doc) = open(&hosted, &append, "paimon-diagnostics-append").unwrap();
        probe.source_open(&append.0);

        let raw = hosted
            .workbench
            .project_retained(
                "paimon.page.v1",
                &session,
                PrivateFormatPayload::new(br#"{"section":"raw","member":65535}"#.to_vec()).unwrap(),
            )
            .unwrap_err()
            .operation_failure
            .unwrap();
        assert_eq!(
            (raw.code.as_str(), raw.subject.as_str()),
            ("invalidWindow", "paimon-raw-member")
        );
        assert!(
            raw.origin
                .as_deref()
                .unwrap()
                .starts_with("plugins/formats/paimon/native/src/document.rs:")
        );
        assert_eq!(
            raw.developer_detail.as_ref().map(|d| d.message.as_str()),
            allow_detail
                .then_some("The requested Paimon metadata member is outside the retained capture"),
        );

        let (descriptor, _) = footers(&hosted, &session).remove(0);
        let request = descriptor.load.request;
        let mut stale = request.clone();
        stale["revision"] = json!("different-revision");
        let footer = hosted
            .live_read("paimon.physical.v1", &session, stale)
            .unwrap_err();
        assert_job_failure(
            &footer,
            "sourceChanged",
            "paimon-physical-revision",
            "footer.rs:",
            allow_detail.then_some(
                "The requested footer revision differs from the Paimon Session revision",
            ),
        );
        hosted
            .live_read("paimon.physical.v1", &session, request)
            .unwrap();

        let file = hosted
            .live_read(
                "paimon.preview.v1",
                &session,
                json!({"request":{"entry":65535},"offset":0,"limit":1}),
            )
            .unwrap_err();
        assert_job_failure(
            &file,
            "paimonPreviewFileUnavailable",
            "paimon-preview",
            "append_preview.rs:",
            allow_detail
                .then_some("A file-scoped Paimon Preview requires an entry held for append rows"),
        );

        let metadata = Source::new("pk_mor");
        let path = metadata.0.join("schema/schema-0");
        let mut schema: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        schema["options"]["merge-engine"] = json!("partial-update");
        std::fs::write(&path, serde_json::to_vec(&schema).unwrap()).unwrap();
        let (metadata_session, metadata_doc) =
            open(&hosted, &metadata, "paimon-diagnostics-metadata").unwrap();
        assert!(metadata_doc.overview.query_columns.is_empty());
        let preview = hosted
            .live_read(
                "paimon.preview.v1",
                &metadata_session,
                json!({"request":{},"offset":0,"limit":1}),
            )
            .unwrap_err();
        assert_job_failure(
            &preview,
            "unsupported",
            "paimon-preview",
            "append_preview.rs:",
            allow_detail.then_some("No row source is admitted"),
        );
        let query = hosted.submit_function_query(
            "paimon.query",
            &metadata_session,
            "SELECT COUNT(*) FROM data",
        );
        let query = hosted.wait_terminal(&query);
        assert_job_failure(
            &query,
            "paimonRowsUnavailable",
            "paimon-query",
            "append_read.rs:",
            allow_detail.then_some("The Paimon Session has no admitted row source"),
        );
        probe.query_idle(&hosted);

        assert_owned_failure_logs(
            &hosted,
            PRODUCER,
            &[
                ("paimon.open.v1", &invalid),
                ("paimon.physical.v1", &footer),
                ("paimon.preview.v1", &file),
                ("paimon.preview.v1", &preview),
                ("paimon.query.v1", &query),
            ],
        );
        let spawned = hosted.spawned();
        let log = spawned
            .supervisor
            .worker_log_snapshot(&spawned.entry_reference, None)
            .unwrap()
            .unwrap();
        assert!(
            log.records.iter().any(|record| {
                matches!(&record.event, WorkerLogEvent::Failure(failure)
                if matches!(&failure.scope, WorkerFailureScope::Projection(worker_session)
                    if worker_session == &doc.overview.session_id)
                    && failure.operation == "paimon.page.v1"
                    && failure.code == raw.code
                    && failure.origin == raw.origin)
            }),
            "{raw:?}"
        );

        for (session, root) in [(&session, &append.0), (&metadata_session, &metadata.0)] {
            assert!(
                hosted
                    .workbench
                    .release_session_reference(session, prisena_core::SessionReferenceKind::File)
                    .unwrap()
            );
            probe.source_closed(root);
        }
        probe.finish(hosted);
    }
}
