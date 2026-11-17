//! Selected-table Preview through the ordinary assembled DuckDB Worker.
use datafusion::arrow::array::Int64Array;
use prisena_format_plugin_contract::grpc_wire::{JobSnapshot, JobState};
use prisena_model::document::Value;
use prisena_plugin_harness::{decode_frame, state};

use crate::host_query_tests::plugin_test_support::{HostedPlugin, rows as record_batch_rows};

use super::fixtures::{NATIVE, Source, opened, project, release, rows, source_retired};

const PREVIEW: &str = "duckdb.preview.v1";
const MIB: usize = 1024 * 1024;

fn table_ordinal(hosted: &HostedPlugin, session: &str, schema: &str, name: &str) -> u32 {
    let page = project(hosted, session, serde_json::json!({"section":"tables"}));
    let row = rows(&page)
        .iter()
        .find(|r| {
            matches!(&r[1], Value::Code { value, .. } if value == schema)
                && matches!(&r[2], Value::Code { value, .. } if value == name)
        })
        .unwrap();
    let Value::Link {
        target: prisena_model::document::LinkTarget::DeferredPage { page },
        ..
    } = &row[0]
    else {
        panic!("real native ordinal route")
    };
    u32::try_from(page.load.request["table"].as_u64().unwrap()).unwrap()
}
fn preview(
    hosted: &HostedPlugin,
    session: &str,
    table: u32,
    offset: u64,
    limit: u64,
) -> Result<Vec<u8>, Box<JobSnapshot>> {
    hosted.live_read(
        PREVIEW,
        session,
        serde_json::json!({"request":{"table":table},"offset":offset,"limit":limit}),
    )
}

#[test]
fn actual_selected_preview_observes_offsets_empty_eof_and_rejects_invalid_windows() {
    let _serial = NATIVE.lock().unwrap();
    let source = Source::new();
    let hosted = HostedPlugin::start("duckdb");
    let (session, _) = opened(&hosted, &source, "rows-preview");
    let table = table_ordinal(&hosted, &session, "main", "parent");
    let frame = preview(&hosted, &session, table, 1, 1).unwrap();
    assert!(frame.len() <= 2 * MIB);
    let (header, _, batches) = decode_frame(&frame);
    assert_eq!(header["offset"], 1);
    assert_eq!(header["limit"], 1);
    assert_eq!(header["retainedRows"], 1);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .values()
            .as_ref(),
        &[2]
    );
    let empty = preview(&hosted, &session, table, 999, 10).unwrap();
    let (header, _, batches) = decode_frame(&empty);
    assert_eq!(header["offset"], 3);
    assert_eq!(header["total"], 3);
    assert_eq!(record_batch_rows(&batches), 0);
    for (table, offset, limit) in [(table, 0, 0), (table, 0, 101), (u32::MAX, 0, 1)] {
        let failed = preview(&hosted, &session, table, offset, limit).unwrap_err();
        assert_eq!(state(&failed), JobState::Failed);
        assert!(failed.result.is_none());
    }
    let view = table_ordinal(&hosted, &session, "main", "parent_view");
    assert!(
        preview(&hosted, &session, view, 0, 1).is_err(),
        "views never become executable SQL"
    );
    assert!(hosted.connection.is_live());
    release(&hosted, &session);
    source_retired(&source);
}
