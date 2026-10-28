//! Ordinary generated Iceberg through actual Host process supervision/Seatbelt.
use super::*;
use crate::host_query_tests::spawned_worker::{
    self,
    table_rows::{Probe, assert_data_file_page, assert_failed, assert_profile},
};
use datafusion::arrow::array::Array;
use prisena_model::document::{
    Block, DocumentPageResultV1, LinkTarget, OpenDocumentResultV1, Value,
};
fn open_source(
    hosted: &HostedPlugin,
    source: &CompleteSource,
    name: &str,
) -> (String, OpenDocumentResultV1) {
    let (job, terminal) = submit(hosted, source, name);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let open: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
    open.validate().unwrap();
    let session = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    (session, open)
}
fn preview(hosted: &HostedPlugin, session: &str) {
    let frame = hosted
        .live_read(
            "iceberg.preview.v1",
            session,
            json!({"request":{},"offset":0,"limit":100}),
        )
        .unwrap();
    let (header, _, batches) = decode_frame(&frame);
    assert_eq!(header["retainedRows"], 100);
    assert!(header["total"].is_null());
    let mut next = 0;
    for batch in batches {
        let ids = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        let regions = batch
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        for row in 0..batch.num_rows() {
            assert_eq!(ids.value(row), next);
            match next % 4 {
                0 => assert!(regions.is_null(row)),
                1 => assert_eq!(regions.value(row), ""),
                2 => assert_eq!(regions.value(row), "元"),
                _ => assert_eq!(regions.value(row), "east"),
            }
            next += 1;
        }
    }
    assert_eq!(next, 100);
}
fn query(hosted: &HostedPlugin, session: &str) {
    let result = hosted.claim_function_query(
        "iceberg.query",
        session,
        "SELECT COUNT(*) AS n, SUM(id) AS total_id, COUNT(region) AS nonnull FROM data",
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
    assert_eq!((scalar(0), scalar(1), scalar(2)), (514, 65792, 384));
    assert_profile(&result);
}
fn footer_request(hosted: &HostedPlugin, session: &str) -> serde_json::Value {
    let page: DocumentPageResultV1 = serde_json::from_value(hosted.project(
        "iceberg.metadata.v1",
        session,
        br#"{"completeSection":"members","offset":0}"#,
    ))
    .unwrap();
    page.validate().unwrap();
    page.page
        .blocks
        .into_iter()
        .filter_map(|b| match b {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .flatten()
        .find_map(|v| match v {
            Value::Link {
                target: LinkTarget::DeferredPage { page },
                ..
            } if page.load.function_id == "iceberg.physical"
                && page.load.request["role"] == "data" =>
            {
                Some(page.load.request)
            }
            _ => None,
        })
        .unwrap()
}
#[test]
#[ignore = "requires a current source-bound iceberg-development Worker on PRISENA_SMOKE_WORKER; actual confined rows/footer"]
fn spawned_iceberg_ordinary_rows_sql_profile_footer_revision_and_reap() {
    use std::io::Write;
    let _serial = spawned_worker::one_spawned_worker_at_a_time();
    let source = ordinary_body(257); // exact original two-member writer/manifest fixture
    let original = std::fs::read(source.root.join("data/part-0.parquet")).unwrap();
    let hosted = HostedPlugin::spawn("iceberg");
    let mut probe = Probe::started(&hosted);
    let (session, open) = open_source(&hosted, &source, "spawned-icb-rows");
    assert_eq!(open.overview.query_columns, ["id", "region"]);
    probe.source_open(&source.root);
    preview(&hosted, &session);
    query(&hosted, &session);
    probe.query_idle(&hosted);
    let request = footer_request(&hosted, &session);
    let retained_footer = hosted
        .live_read("iceberg.physical.v1", &session, request.clone())
        .unwrap();
    assert_data_file_page(&retained_footer, 257);
    let readonly = hosted.submit_function_query("iceberg.query", &session, "DELETE FROM data");
    assert_failed(&hosted.wait_terminal(&readonly), "queryPlanningFailed");
    probe.query_idle(&hosted);
    std::fs::OpenOptions::new()
        .append(true)
        .open(source.root.join("data/part-0.parquet"))
        .unwrap()
        .write_all(&[1])
        .unwrap();
    let changed = hosted
        .live_read(
            "iceberg.preview.v1",
            &session,
            json!({"request":{},"offset":0,"limit":1}),
        )
        .unwrap_err();
    assert_failed(&changed, "sourceChanged");
    let changed_footer = hosted
        .live_read("iceberg.physical.v1", &session, request)
        .unwrap_err();
    assert_failed(&changed_footer, "sourceChanged");
    let changed =
        hosted.submit_function_query("iceberg.query", &session, "SELECT COUNT(*) FROM data");
    assert_failed(&hosted.wait_terminal(&changed), "sourceChanged");
    probe.query_idle(&hosted);
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, SessionReferenceKind::File)
            .unwrap()
    );
    probe.source_closed(&source.root);
    assert_data_file_page(&retained_footer, 257);
    std::fs::write(source.root.join("data/part-0.parquet"), &original).unwrap();
    let (fresh, reopened) = open_source(&hosted, &source, "spawned-icb-reopen");
    // Iceberg's parent digest is metadata-only; unchanged metadata need not get a new digest.
    assert_eq!(
        reopened.overview.source_revision,
        open.overview.source_revision
    );
    assert_ne!(fresh, session);
    preview(&hosted, &fresh);
    query(&hosted, &fresh);
    probe.query_idle(&hosted);
    let request = footer_request(&hosted, &fresh);
    assert_data_file_page(
        &hosted
            .live_read("iceberg.physical.v1", &fresh, request)
            .unwrap(),
        257,
    );
    assert!(
        hosted
            .workbench
            .release_session_reference(&fresh, SessionReferenceKind::File)
            .unwrap()
    );
    probe.source_closed(&source.root);
    probe.finish(hosted);
}
