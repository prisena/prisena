use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_plugin_harness::{decode_frame, state};

use crate::host_query_tests::plugin_test_support::{
    HostedPlugin, demo_fixture, failure_code, rows,
};

/// A metadata-table Query through the real Parquet adapter: a `COUNT(*)` is
/// answered from the table's row count (a placeholder row in its plan, no
/// scan), names the one table it read, and a narrow projection reads its
/// column. Once the opened file changes, a Query that reads only metadata
/// fails `sourceChanged` as any Query of the Session does.
#[test]
fn parquet_metadata_queries_count_from_the_retained_rows_and_keep_the_revision() {
    use datafusion::arrow::array::Array;
    let directory = std::env::temp_dir().join(format!(
        "prisena-parquet-metadata-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("changing.parquet");
    std::fs::copy(demo_fixture(), &path).unwrap();
    let path = path.canonicalize().unwrap();
    let hosted = HostedPlugin::start("parquet");
    let (session, _) = hosted.open_file("parquet.open.v1", &path, b"{}").unwrap();

    let sql = "SELECT COUNT(*) AS n FROM pages";
    let claimed = hosted.claim_function_query("parquet.query", &session, sql);
    let (header, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(header["tables"], serde_json::json!(["pages"]));
    let pages = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<datafusion::arrow::array::Int64Array>()
        .unwrap()
        .value(0);
    assert_eq!(pages, 888);
    let plan = serde_json::to_string(&claimed.plan_phases()).unwrap();
    assert!(plan.contains("PlaceholderRowExec"), "{plan}");
    assert!(!plan.contains("DataSourceExec"), "{plan}");

    let sql = "SELECT page, compressed_bytes FROM pages ORDER BY row_group, column, page LIMIT 3";
    let (header, schema, batches) =
        decode_frame(&hosted.function_query("parquet.query", &session, sql));
    assert_eq!(header["tables"], serde_json::json!(["pages"]));
    assert_eq!(rows(&batches), 3);
    assert_eq!(
        schema
            .fields()
            .iter()
            .map(|field| field.name().as_str())
            .collect::<Vec<_>>(),
        ["page", "compressed_bytes"]
    );

    std::fs::write(&path, b"no longer the opened Parquet file").unwrap();
    let changed =
        hosted.submit_function_query("parquet.query", &session, "SELECT COUNT(*) AS n FROM pages");
    let snapshot = hosted.wait_terminal(&changed);
    assert_eq!(state(&snapshot), JobState::Failed);
    assert_eq!(failure_code(&snapshot).as_deref(), Some("sourceChanged"));
    drop(hosted);
    std::fs::remove_dir_all(&directory).unwrap();
}
