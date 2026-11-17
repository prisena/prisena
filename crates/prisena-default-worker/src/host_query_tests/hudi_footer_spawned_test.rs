//! Held-footer smoke requiring the real Worker supervisor.
use super::*;
use crate::plugin_host_tests::plugin_hudi::cow_fixture::{
    HudiFixture, PHYSICAL, hudi_footers, hudi_open, hudi_selected_rows, release,
};

#[test]
#[ignore = "needs a built hudi-development Worker; reads a held footer through the confined Worker"]
fn hudi_spawned_confined_worker_reads_the_held_base_file_footer_and_recovers() {
    let _serialized = super::super::spawned_worker::one_spawned_worker_at_a_time();
    let fixture = HudiFixture::new();
    let hosted = HostedPlugin::spawn("hudi");
    assert!(hosted.live_reads.iter().any(|id| id == "hudi.physical"));
    let (session, open) = hudi_open(&hosted, &fixture, "spawned-hudi-footer");
    let footers = hudi_footers(&open);
    assert_eq!(footers.len(), 1);
    let bytes = hosted
        .live_read(PHYSICAL, &session, footers[0].load.request.clone())
        .unwrap();
    super::super::spawned_worker::table_rows::assert_data_file_page(
        &bytes,
        hudi_selected_rows(&fixture),
    );
    // A stale Revision refuses alone; the same Session reads again.
    let mut stale = footers[0].load.request.clone();
    stale["revision"] = json!("ff".repeat(32));
    let failed = hosted.live_read(PHYSICAL, &session, stale).unwrap_err();
    assert_eq!(failure_code(&failed).as_deref(), Some("sourceChanged"));
    assert!(failed.result.is_none());
    let again = hosted
        .live_read(PHYSICAL, &session, footers[0].load.request.clone())
        .unwrap();
    super::super::spawned_worker::table_rows::assert_data_file_page(
        &again,
        hudi_selected_rows(&fixture),
    );
    // The file slice's own rows (S6d2): its one base file's, stating the
    // slice and naming that footer page on every row.
    let bytes = hosted
        .live_read(
            "hudi.preview.v1",
            &session,
            json!({ "request": { "slice": 0 }, "offset": 0, "limit": 100 }),
        )
        .unwrap();
    let (header, _, batches) = decode_frame(&bytes);
    let header: prisena_model::document::DocumentRowsHeaderV1 =
        serde_json::from_value(header).unwrap();
    header.validate().unwrap();
    let rows = hudi_selected_rows(&fixture);
    assert_eq!(header.retained_rows, rows);
    assert_eq!(
        batches.iter().map(RecordBatch::num_rows).sum::<usize>(),
        rows as usize
    );
    assert_eq!(header.scope.len(), 1);
    assert_eq!(header.annotations[0].targets[0].page, footers[0]);
    // The retained capture as SQL tables beside `data` (ADR-0234), through
    // the confined Worker's Query.
    #[cfg(feature = "query")]
    {
        let result = hosted.claim_function_query(
            "hudi.query",
            &session,
            "SELECT (SELECT COUNT(*) FROM files) AS files, \
             (SELECT COUNT(*) FROM timeline WHERE state = 'completed') AS completed",
        );
        let (header, _, batches) = decode_frame(&result.frame);
        assert_eq!(header["tables"], json!(["timeline", "files"]));
        let count = |column: usize| {
            batches[0]
                .column(column)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0)
        };
        assert_eq!((count(0), count(1)), (1, 2));
    }
    release(&hosted, &session);
    assert!(hosted.connection.is_live());
}
