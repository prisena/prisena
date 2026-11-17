//! Ordinary generated Delta through actual Host process supervision/Seatbelt.
use super::*;
use crate::host_query_tests::spawned_worker::{
    self,
    table_rows::{Probe, assert_data_file_page, assert_failed, assert_profile},
};
use datafusion::arrow::array::{Int64Array, StringArray};
use serde_json::json;

fn preview(hosted: &HostedPlugin, session: &str) {
    let frame = hosted
        .live_read(
            "delta.preview.v1",
            session,
            json!({"request":{},"offset":1,"limit":3}),
        )
        .unwrap();
    let (header, schema, batches) = decode_frame(&frame);
    assert_eq!(header["offset"], 1);
    assert_eq!(header["retainedRows"], 3);
    assert!(header["total"].is_null());
    assert_eq!(schema.fields().len(), 6);
    let mut next = 1;
    for batch in batches {
        let ids = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        let regions = batch
            .column(5)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        for row in 0..batch.num_rows() {
            assert_eq!(ids.value(row), next);
            assert_eq!(regions.value(row), "east");
            next += 1;
        }
    }
    assert_eq!(next, 4);
}
fn query(hosted: &HostedPlugin, session: &str) {
    let result = hosted.claim_function_query(
        "delta.query",
        session,
        "SELECT COUNT(*) AS n, SUM(id) AS total_id FROM data",
    );
    let (_, _, batches) = decode_frame(&result.frame);
    assert_eq!(rows(&batches), 1);
    let scalar = |c| {
        batches[0]
            .column(c)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0)
    };
    assert_eq!((scalar(0), scalar(1)), (601, 180300));
    assert_profile(&result);
}
/// The retained log as SQL tables beside `data` (ADR-0234), through the
/// confined Worker: one active Add and one captured commit.
fn metadata(hosted: &HostedPlugin, session: &str) {
    let result = hosted.claim_function_query(
        "delta.query",
        session,
        "SELECT COUNT(*) AS n, MIN(f.path) AS path, MIN(h.add_actions) AS adds \
         FROM files f CROSS JOIN history h",
    );
    let (header, _, batches) = decode_frame(&result.frame);
    assert_eq!(header["tables"], json!(["files", "history"]));
    assert_eq!(rows(&batches), 1);
    let n = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    let path = batches[0]
        .column(1)
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap();
    let adds = batches[0]
        .column(2)
        .as_any()
        .downcast_ref::<datafusion::arrow::array::UInt64Array>()
        .unwrap();
    assert_eq!(
        (n.value(0), path.value(0), adds.value(0)),
        (1, "part.parquet", 1)
    );
}
fn footer(hosted: &HostedPlugin, session: &str, revision: &str) -> Vec<u8> {
    let bytes = hosted
        .live_read(
            "delta.physical.v1",
            session,
            json!({"activeFile":0,"section":"file","offset":0,"rowGroup":null,"revision":revision}),
        )
        .unwrap();
    assert_data_file_page(&bytes, 601);
    bytes
}
#[test]
#[ignore = "requires a current source-bound delta-development Worker on PRISENA_SMOKE_WORKER; actual confined rows/footer"]
fn spawned_delta_ordinary_rows_sql_profile_footer_revision_and_reap() {
    use std::io::Write;
    let _serial = spawned_worker::one_spawned_worker_at_a_time();
    let source = Source::new();
    let root = source.root.join("spawned-ordinary-rows");
    ordinary_fixture::fixture(&root, "normal");
    let root = root.canonicalize().unwrap();
    let original = std::fs::read(root.join("part.parquet")).unwrap();
    let hosted = HostedPlugin::spawn("delta");
    let mut probe = Probe::started(&hosted);
    let (session, bytes) = open_table(&hosted, &root, "spawned-rows", b"{}").unwrap();
    let open: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    open.validate().unwrap();
    assert_eq!(
        open.overview.query_columns,
        ["id", "label", "payload", "enabled", "narrow", "region"]
    );
    probe.source_open(&root);
    preview(&hosted, &session);
    query(&hosted, &session);
    probe.query_idle(&hosted);
    metadata(&hosted, &session);
    probe.query_idle(&hosted);
    let retained_footer = footer(&hosted, &session, &open.overview.source_revision);
    let readonly = hosted.submit_function_query("delta.query", &session, "DELETE FROM data");
    assert_failed(&hosted.wait_terminal(&readonly), "queryPlanningFailed");
    probe.query_idle(&hosted);
    std::fs::OpenOptions::new()
        .append(true)
        .open(root.join("part.parquet"))
        .unwrap()
        .write_all(&[1])
        .unwrap();
    let changed = hosted
        .live_read(
            "delta.preview.v1",
            &session,
            json!({"request":{},"offset":0,"limit":1}),
        )
        .unwrap_err();
    assert_failed(&changed, "sourceChanged");
    let changed_footer = hosted.live_read("delta.physical.v1", &session,
        json!({"activeFile":0,"section":"file","offset":0,"rowGroup":null,"revision":open.overview.source_revision})).unwrap_err();
    assert_failed(&changed_footer, "sourceChanged");
    let changed =
        hosted.submit_function_query("delta.query", &session, "SELECT COUNT(*) FROM data");
    assert_failed(&hosted.wait_terminal(&changed), "sourceChanged");
    probe.query_idle(&hosted);
    let changed =
        hosted.submit_function_query("delta.query", &session, "SELECT COUNT(*) FROM files");
    assert_failed(&hosted.wait_terminal(&changed), "sourceChanged");
    probe.query_idle(&hosted);
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    probe.source_closed(&root);
    assert_data_file_page(&retained_footer, 601); // already-claimed pure bytes, no source owner
    std::fs::write(root.join("part.parquet"), &original).unwrap();
    let (fresh, bytes) = open_table(&hosted, &root, "spawned-rows-reopen", b"{}").unwrap();
    let next: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    assert_ne!(next.overview.source_revision, open.overview.source_revision);
    preview(&hosted, &fresh);
    query(&hosted, &fresh);
    probe.query_idle(&hosted);
    metadata(&hosted, &fresh);
    probe.query_idle(&hosted);
    footer(&hosted, &fresh, &next.overview.source_revision);
    assert!(
        hosted
            .workbench
            .release_session_reference(&fresh, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    probe.source_closed(&root);
    probe.finish(hosted);
}
