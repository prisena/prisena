use prisena_format_plugin_contract::OperationFailureV1;
use prisena_format_plugin_contract::grpc_wire::JobFailure;
use serde_json::json;

use super::failure_smoke_support::assert_owned_failure_logs;
use super::table_rows::Probe;
use super::*;
use crate::plugin_host_tests::plugin_iceberg::document::{
    Source,
    complete_capture::ordinary_rows::{
        ordinary_body,
        ordinary_generated::{open_normal, physical_footer::links},
    },
    open,
};

const PRODUCER: &str = "plugins/formats/iceberg/native/src/";

fn assert_job_failure<'a>(
    snapshot: &'a JobSnapshot,
    code: &str,
    subject: &str,
    file: &str,
) -> &'a JobFailure {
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
    failure
}

fn raw_window_failure(hosted: &HostedPlugin, session: &str) -> OperationFailureV1 {
    *hosted
        .workbench
        .project_retained(
            "iceberg.raw.v1",
            session,
            PrivateFormatPayload::new(br#"{"offset":1048576}"#.to_vec()).unwrap(),
        )
        .unwrap_err()
        .operation_failure
        .unwrap()
}

#[test]
#[ignore = "requires a source-bound iceberg-development Worker with Developer Detail"]
fn iceberg_reports_local_failure_boundaries_and_preserves_public_diagnostics() {
    let _serial = one_spawned_worker_at_a_time();
    for allow_detail in [true, false] {
        let hosted = HostedPlugin::spawn_with_detail("iceberg", allow_detail);
        let mut probe = Probe::started(&hosted);
        let json_source = Source::new();
        let (root, metadata) = (&json_source.root, json_source.selected());
        hosted
            .workbench
            .accept_local_source(
                "iceberg.open.v1",
                "iceberg-invalid-open",
                LocalSourceSelection::TableRootWithMetadata {
                    root,
                    metadata: &metadata,
                },
            )
            .unwrap();
        let invalid = hosted
            .workbench
            .submit_job(
                "iceberg.open.v1",
                &FormatJobTarget::Opening {
                    open_request_id: "iceberg-invalid-open".into(),
                },
                PrivateFormatPayload::new(b"[]".to_vec()).unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap();
        let invalid = hosted.wait_terminal(&invalid);
        let failed =
            assert_job_failure(&invalid, "privateSchemaMismatch", "iceberg-open", "lib.rs:");
        assert_eq!(
            failed.developer_detail.as_ref().map(|d| d.message.as_str()),
            allow_detail.then_some("Iceberg operation requests must be JSON objects")
        );

        let (json_session, json_doc) =
            open(&hosted, root, Some(&metadata), "iceberg-json-retry").unwrap();
        let json_raw = raw_window_failure(&hosted, &json_session);
        assert_eq!(
            (json_raw.code.as_str(), json_raw.subject.as_str()),
            ("invalidWindow", "iceberg-raw")
        );
        assert!(
            json_raw
                .origin
                .as_deref()
                .unwrap()
                .starts_with("plugins/formats/iceberg/native/src/document.rs:")
        );
        assert_eq!(
            json_raw
                .developer_detail
                .as_ref()
                .map(|d| d.message.as_str()),
            allow_detail.then_some(
                "The Raw offset must select a UTF-8 boundary within the captured Iceberg metadata"
            )
        );

        let preview = hosted
            .live_read(
                "iceberg.preview.v1",
                &json_session,
                json!({"request":{},"offset":0,"limit":1}),
            )
            .unwrap_err();
        let query = hosted.submit_function_query(
            "iceberg.query",
            &json_session,
            "SELECT COUNT(*) FROM data",
        );
        let query = hosted.wait_terminal(&query);
        for snapshot in [&*preview, &query] {
            let failure = assert_job_failure(
                snapshot,
                "icebergRowsUnavailable",
                "iceberg-metadata",
                "ordinary_rows.rs:",
            );
            assert_eq!(
                failure.diagnostic.as_ref().unwrap().message,
                "This capture contains metadata without a live row descriptor closure"
            );
            assert!(failure.developer_detail.is_none());
        }
        probe.query_idle(&hosted);

        let source = ordinary_body(257);
        let (session, doc) = open_normal(&hosted, &source, "iceberg-diagnostics-complete");
        probe.source_open(&source.root);
        let complete_raw = raw_window_failure(&hosted, &session);
        assert_eq!(
            (complete_raw.code.as_str(), complete_raw.subject.as_str()),
            ("invalidWindow", "iceberg-metadata")
        );
        assert!(
            complete_raw
                .origin
                .as_deref()
                .unwrap()
                .starts_with("plugins/formats/iceberg/native/src/metadata_adapter.rs:")
        );
        assert_eq!(
            complete_raw
                .developer_detail
                .as_ref()
                .map(|d| d.message.as_str()),
            allow_detail
                .then_some("The Iceberg window or occurrence is invalid for the retained capture")
        );
        let request = links(&hosted, &session).remove(0).load.request;
        let mut stale = request.clone();
        stale["revision"] = json!("different-revision");
        let footer = hosted
            .live_read("iceberg.physical.v1", &session, stale)
            .unwrap_err();
        let failed = assert_job_failure(
            &footer,
            "sourceChanged",
            "iceberg-footer-revision",
            "footer_inspection.rs:",
        );
        assert_eq!(
            failed.developer_detail.as_ref().map(|d| d.message.as_str()),
            allow_detail.then_some(
                "The requested footer revision differs from the Iceberg Session revision"
            )
        );
        hosted
            .live_read("iceberg.physical.v1", &session, request)
            .unwrap();
        probe.query_idle(&hosted);

        assert_owned_failure_logs(
            &hosted,
            PRODUCER,
            &[
                ("iceberg.open.v1", &invalid),
                ("iceberg.preview.v1", &preview),
                ("iceberg.query.v1", &query),
                ("iceberg.physical.v1", &footer),
            ],
        );
        let spawned = hosted.spawned();
        let log = spawned
            .supervisor
            .worker_log_snapshot(&spawned.entry_reference, None)
            .unwrap()
            .unwrap();
        for (id, expected) in [
            (&json_doc.overview.session_id, &json_raw),
            (&doc.overview.session_id, &complete_raw),
        ] {
            assert!(
                log.records.iter().any(|record| {
                    matches!(&record.event, WorkerLogEvent::Failure(failure)
                    if matches!(&failure.scope, WorkerFailureScope::Projection(worker_session)
                        if worker_session == id)
                        && failure.operation == "iceberg.raw.v1"
                        && failure.code == expected.code
                        && failure.origin == expected.origin)
                }),
                "{expected:?}"
            );
        }
        for (session, root) in [(&session, &source.root), (&json_session, root)] {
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
