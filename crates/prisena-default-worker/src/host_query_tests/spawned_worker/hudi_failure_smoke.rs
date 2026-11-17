use serde_json::json;

use super::failure_smoke_support::assert_owned_failure_logs;
use super::table_rows::Probe;
use super::*;
use crate::plugin_host_tests::plugin_hudi::{
    cow_fixture::{HudiFixture, PHYSICAL, hudi_footers, hudi_open, release},
    fixtures::{Source, open, raw_bytes, submit},
};

const PRODUCER: &str = "plugins/formats/hudi/native/src/";
const PREVIEW: &str = "hudi.preview.v1";

#[test]
#[ignore = "requires a source-bound hudi-development Worker with Developer Detail"]
fn hudi_reports_local_failure_boundaries_with_the_original_owners() {
    let _serial = one_spawned_worker_at_a_time();
    for allow_detail in [true, false] {
        let hosted = HostedPlugin::spawn_with_detail("hudi", allow_detail);
        let mut probe = Probe::started(&hosted);
        let fixture = HudiFixture::new();
        let root = fixture.root.canonicalize().unwrap();
        let invalid = submit(
            &hosted,
            LocalSourceSelection::TableRoot(&fixture.root),
            "hudi-invalid-open",
            b"[]",
        );
        let invalid = hosted.wait_terminal(&invalid);
        let (session, doc) = hudi_open(&hosted, &fixture, "hudi-diagnostics-cow");
        probe.source_open(&root);

        let request = hudi_footers(&doc).remove(0).load.request;
        let mut stale = request.clone();
        stale["revision"] = json!("different-revision");
        let footer = hosted.live_read(PHYSICAL, &session, stale).unwrap_err();
        hosted.live_read(PHYSICAL, &session, request).unwrap();

        let slice = hosted
            .live_read(
                PREVIEW,
                &session,
                json!({"request":{"slice":65535},"offset":0,"limit":1}),
            )
            .unwrap_err();

        let metadata = Source::new();
        let original_properties = std::fs::read(metadata.properties()).unwrap();
        let (metadata_session, metadata_doc) =
            open(&hosted, &metadata, "hudi-diagnostics-metadata");
        assert!(metadata_doc.overview.query_columns.is_empty());
        let preview = hosted
            .live_read(
                PREVIEW,
                &metadata_session,
                json!({"request":{},"offset":0,"limit":1}),
            )
            .unwrap_err();
        let query = hosted.submit_function_query(
            "hudi.query",
            &metadata_session,
            "SELECT COUNT(*) FROM data",
        );
        let query = hosted.wait_terminal(&query);
        probe.query_idle(&hosted);

        let metadata_detail = "The Hudi Session has metadata without a captured row recipe";
        let cases = [
            (
                "hudi.open.v1",
                &invalid,
                "privateSchemaMismatch",
                "hudi-open",
                "lib.rs:",
                "Hudi Open requests must be JSON objects",
            ),
            (
                PHYSICAL,
                footer.as_ref(),
                "sourceChanged",
                "hudi-physical-revision",
                "footer.rs:",
                "The requested footer revision differs from the Hudi Session revision",
            ),
            (
                PREVIEW,
                slice.as_ref(),
                "hudiPreviewRefused",
                "slice-ordinal",
                "document_slice.rs:",
                "The requested Hudi file slice is outside the Session's captured COW recipe",
            ),
            (
                PREVIEW,
                preview.as_ref(),
                "hudiCowRecipeUnavailable",
                "captured-metadata-only",
                "row_source/query.rs:",
                metadata_detail,
            ),
            (
                "hudi.query.v1",
                &query,
                "hudiCowRecipeUnavailable",
                "captured-metadata-only",
                "row_source/query.rs:",
                metadata_detail,
            ),
        ];
        for (_, snapshot, code, subject, file, detail) in cases {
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
                "{origin}",
            );
            assert_eq!(
                failure
                    .developer_detail
                    .as_ref()
                    .map(|d| d.message.as_str()),
                allow_detail.then_some(detail),
                "{failure:?}",
            );
        }
        assert_owned_failure_logs(
            &hosted,
            PRODUCER,
            &cases.map(|(operation, snapshot, ..)| (operation, snapshot)),
        );

        release(&hosted, &session);
        probe.source_closed(&root);
        release(&hosted, &metadata_session);
        probe.source_closed(&metadata.root);
        assert_eq!(raw_bytes(&metadata_doc), original_properties);
        probe.finish(hosted);
    }
}
