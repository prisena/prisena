//! The SQL metadata tables beside a row-admitted Paimon Session's `data`
//! (ADR-0234): read from the retained inspection with no source read, paid
//! from the Query's exact P, stated by Open and named by the Run. Every
//! `claimed` statement also checks the Query ledger drained to zero.
use datafusion::arrow::array::{
    Array, Int64Array, StringArray, TimestampMillisecondArray, UInt64Array,
};
use datafusion::arrow::datatypes::{DataType, TimeUnit};
use datafusion::arrow::record_batch::RecordBatch;
use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_model::document::{Block, Page, Value};
use prisena_plugin_harness::{decode_frame, state};
use serde_json::{Value as JsonValue, json};

use crate::host_query_tests::plugin_test_support::failure_code;

use super::fixtures::{Source, open, projected, value};
use super::query_fixtures::{claimed, data_files, hosted, no_results, result_rows, zero};

/// The texts of one column of a page's listing table, in its order.
fn listed(page: &Page, column: &str) -> Vec<String> {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { columns, rows, .. } => {
                let at = columns.iter().position(|c| c.id == column)?;
                Some(
                    rows.iter()
                        .map(|row| match &row[at] {
                            Value::Text { value, .. } => value.clone(),
                            other => panic!("{column} lists text, not {other:?}"),
                        })
                        .collect(),
                )
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no listing names {column}"))
}
fn number(page: &Page, label: &str) -> f64 {
    match value(page, label) {
        Value::Number { value, .. } => *value,
        other => panic!("{label} is a number, not {other:?}"),
    }
}
fn texts(batches: &[RecordBatch], column: usize) -> Vec<String> {
    batches
        .iter()
        .flat_map(|batch| {
            let array = batch
                .column(column)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            (0..array.len())
                .map(|row| array.value(row).to_owned())
                .collect::<Vec<_>>()
        })
        .collect()
}
fn int64s(batches: &[RecordBatch], column: usize) -> Vec<i64> {
    batches
        .iter()
        .flat_map(|batch| {
            let array = batch
                .column(column)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            (0..array.len())
                .map(|row| array.value(row))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn paimon_metadata_tables_state_the_retained_recipe_beside_data_and_retire_their_payments() {
    for (table, rows) in [("append", 4), ("pk_mor", 4)] {
        let source = Source::new(table);
        let (hosted, ledger) = hosted();
        let (session, opened) = open(&hosted, &source, "metadata-tables").unwrap();
        // Open states the tables the Query registers, column for column.
        let stated = opened
            .overview
            .query_tables
            .iter()
            .map(|t| (t.name.as_str(), t.columns.len()))
            .collect::<Vec<_>>();
        assert_eq!(
            stated,
            [
                ("snapshots", 13),
                ("schemas", 8),
                ("manifests", 8),
                ("files", 12)
            ],
            "{table}"
        );

        // The selected Snapshot, as its page states it.
        let snapshot = projected(&hosted, &session, json!({"section":"snapshot"}));
        let run = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT snapshot_id, schema_id, commit_kind, commit_time FROM snapshots",
            "off",
        );
        let (header, _, batches) = decode_frame(&run.frame);
        assert_eq!(header["tables"], json!(["snapshots"]));
        assert_eq!(
            int64s(&batches, 0),
            [number(&snapshot, "Snapshot ID") as i64]
        );
        assert_eq!(int64s(&batches, 1), [number(&snapshot, "Schema ID") as i64]);
        let commit_time = batches[0]
            .column(3)
            .as_any()
            .downcast_ref::<TimestampMillisecondArray>()
            .unwrap();
        assert_eq!(
            commit_time.data_type(),
            &DataType::Timestamp(TimeUnit::Millisecond, Some("UTC".into()))
        );

        // The active data-file declarations, in the Data files page's order.
        let files = projected(&hosted, &session, json!({"section":"files"}));
        let run = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT entry, file_name, kind FROM files",
            "off",
        );
        let (_, _, batches) = decode_frame(&run.frame);
        assert_eq!(texts(&batches, 1), listed(&files, "file"), "{table}");
        assert!(texts(&batches, 2).iter().all(|kind| kind == "ADD"));
        let entries = batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<UInt64Array>()
            .unwrap();
        assert_eq!(entries.len(), listed(&files, "file").len());

        // Every manifest-list record, in the Manifests page's order.
        let manifests = projected(&hosted, &session, json!({"section":"manifests"}));
        let run = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT file_name, list_role FROM manifests",
            "off",
        );
        let (_, _, batches) = decode_frame(&run.frame);
        assert_eq!(texts(&batches, 0), listed(&manifests, "name"));
        assert_eq!(texts(&batches, 1), listed(&manifests, "role"));

        // The selected schema first, as the Schemas page lists them.
        let run = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT schema_id FROM schemas LIMIT 1",
            "off",
        );
        let (_, _, batches) = decode_frame(&run.frame);
        assert_eq!(int64s(&batches, 0), [number(&snapshot, "Schema ID") as i64]);

        // A table joins `data`, and a self join scans one table twice.
        let run = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT COUNT(*) AS n FROM data CROSS JOIN snapshots",
            "collect",
        );
        let (header, _, _) = decode_frame(&run.frame);
        assert_eq!(header["tables"], json!(["data", "snapshots"]));
        assert_eq!(result_rows(&run), vec![vec![json!(rows)]], "{table}");
        let run = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT COUNT(*) AS n FROM files a JOIN files b ON a.entry = b.entry",
            "off",
        );
        assert_eq!(
            result_rows(&run),
            vec![vec![json!(listed(&files, "file").len())]]
        );
        // The binder admits four full scans of each table on its exact P.
        let run = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT COUNT(*) AS n FROM manifests a CROSS JOIN manifests b \
             CROSS JOIN manifests c CROSS JOIN manifests d",
            "off",
        );
        assert_eq!(
            result_rows(&run),
            vec![vec![json!(listed(&manifests, "name").len().pow(4))]]
        );
    }
}

#[test]
fn paimon_metadata_tables_follow_data_source_changes_and_refused_rows() {
    // A statement that reads only a metadata table still binds `data`'s
    // Required source, so a changed data file refuses it.
    let source = Source::new("append");
    let (hosted, ledger) = hosted();
    let (session, _) = open(&hosted, &source, "metadata-changed").unwrap();
    let path = data_files(&source).remove(0);
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[0] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    let job = hosted.submit_function_query("paimon.query", &session, "SELECT * FROM files");
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
    zero(&ledger);
    no_results(&hosted, &job, &terminal);
    let recovered = Source::new("append");
    let (next, _) = open(&hosted, &recovered, "metadata-recovered").unwrap();
    let run = claimed(
        &hosted,
        &ledger,
        &next,
        "SELECT COUNT(*) AS n FROM files",
        "off",
    );
    assert!(matches!(result_rows(&run)[0][0], JsonValue::Number(_)));

    // Refused rows keep no Query, so no metadata table either (D13).
    let source = Source::new("pk_mor");
    let path = source.0.join("schema/schema-0");
    let mut schema: JsonValue = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    schema["options"]["merge-engine"] = json!("partial-update");
    std::fs::write(path, serde_json::to_vec(&schema).unwrap()).unwrap();
    let (session, opened) = open(&hosted, &source, "metadata-refused").unwrap();
    assert!(opened.overview.query_tables.is_empty());
    let job = hosted.submit_function_query("paimon.query", &session, "SELECT * FROM files");
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("paimonRowsUnavailable")
    );
    zero(&ledger);
}
