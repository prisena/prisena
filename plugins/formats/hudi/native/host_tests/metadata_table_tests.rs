//! The SQL metadata tables beside a row-admitted Hudi Session's `data`
//! (ADR-0234), on the composed v6 COW table: read from the retained capture
//! with no source read, paid from the Query's original P, and stated by Open
//! with the columns `data` actually has (D15).
use std::io::Write;
use std::sync::Arc;

use datafusion::arrow::array::{Array, BooleanArray, Int64Array, StringArray, UInt64Array};
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::record_batch::RecordBatch;
use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_format_worker_runtime::QueryMemoryLedger;
use prisena_model::document::{Block, OpenDocumentResultV1, Page, Value};
use prisena_plugin_harness::{decode_frame, state};
use serde_json::json;

use crate::host_query_tests::plugin_test_support::{HostedPlugin, failure_code};

use super::cow_fixture::{HUDI_SELECTED, HudiFixture, hudi_open, hudi_selected_rows};

fn hosted() -> (HostedPlugin, Arc<QueryMemoryLedger>) {
    HostedPlugin::start_with_query_ledger("hudi")
}
fn zero(ledger: &QueryMemoryLedger) {
    let usage = ledger.usage();
    assert_eq!(
        (usage.reserved, usage.registrations, usage.accounts),
        (0, 0, 0),
        "{usage:?}"
    );
    assert!(!usage.fault && !usage.overcommitted, "{usage:?}");
}
/// One claimed statement's header, schema and rows; its P/W have retired.
fn run(
    hosted: &HostedPlugin,
    ledger: &QueryMemoryLedger,
    session: &str,
    sql: &str,
) -> (serde_json::Value, SchemaRef, Vec<RecordBatch>) {
    let result = hosted.claim_function_query_with("hudi.query", session, sql, "collect");
    zero(ledger);
    decode_frame(&result.frame)
}
fn page<'a>(open: &'a OpenDocumentResultV1, id: &str) -> &'a Page {
    open.document
        .pages
        .iter()
        .find(|page| page.id == id)
        .unwrap_or_else(|| panic!("no page {id}"))
}
/// One column of a page's first listing, as the page states it.
fn listed<'a>(page: &'a Page, column: &str) -> Vec<&'a Value> {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { columns, rows, .. } => {
                let at = columns.iter().position(|c| c.id == column)?;
                Some(rows.iter().map(|row| &row[at]).collect())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no listing names {column}"))
}
fn texts(batches: &[RecordBatch], column: usize) -> Vec<Option<String>> {
    batches
        .iter()
        .flat_map(|batch| {
            let array = batch
                .column(column)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            (0..array.len())
                .map(|row| (!array.is_null(row)).then(|| array.value(row).to_owned()))
                .collect::<Vec<_>>()
        })
        .collect()
}
fn counts(batches: &[RecordBatch], column: usize) -> Vec<u64> {
    batches
        .iter()
        .flat_map(|batch| {
            let array = batch
                .column(column)
                .as_any()
                .downcast_ref::<UInt64Array>()
                .unwrap();
            (0..array.len())
                .map(|row| array.value(row))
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
fn text(value: &Value) -> Option<String> {
    match value {
        Value::Text { value, .. } => Some(value.clone()),
        _ => None,
    }
}

#[test]
fn hudi_metadata_tables_state_the_retained_capture_and_open_states_the_data_columns() {
    let fixture = HudiFixture::new();
    let (hosted, ledger) = hosted();
    let (session, open) = hudi_open(&hosted, &fixture, "hudi-metadata-tables");
    assert_eq!(
        open.overview
            .query_tables
            .iter()
            .map(|table| table.name.as_str())
            .collect::<Vec<_>>(),
        ["timeline", "properties", "files"]
    );
    // Open's column hints are exactly the columns `data` has: the stored meta
    // columns, then the declared ones.
    let (_, schema, _) = run(&hosted, &ledger, &session, "SELECT * FROM data LIMIT 0");
    assert_eq!(
        open.overview.query_columns,
        schema
            .fields()
            .iter()
            .map(|field| field.name().clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(open.overview.query_columns[0], "_hoodie_commit_time");
    // The landing page's snapshot rows name the same columns, each of the
    // kind `data` reads it as (D23).
    let hint = open.document.pages[0]
        .blocks
        .iter()
        .find_map(|block| match block {
            prisena_model::document::Block::Rows { columns_hint, .. } => columns_hint.as_ref(),
            _ => None,
        })
        .expect("the snapshot rows hint their columns");
    assert_eq!(
        hint.iter()
            .map(|column| (column.id.clone(), column.kind))
            .collect::<Vec<_>>(),
        schema
            .fields()
            .iter()
            .map(|field| (
                field.name().clone(),
                prisena_plugin_sdk::document_support::hint_kind(
                    prisena_model::DataTypeFamily::of_arrow(field.data_type())
                )
            ))
            .collect::<Vec<_>>()
    );

    // The active timeline, as its first page lists it.
    let timeline = page(&open, "timeline-0");
    let (header, _, batches) = run(
        &hosted,
        &ledger,
        &session,
        "SELECT name, action, state, requested_time FROM timeline ORDER BY entry",
    );
    assert_eq!(header["tables"], json!(["timeline"]));
    assert_eq!(
        texts(&batches, 0),
        listed(timeline, "name")
            .into_iter()
            .map(text)
            .collect::<Vec<_>>()
    );
    let states = texts(&batches, 2);
    let actions = texts(&batches, 1);
    for (state, action) in states.iter().zip(&actions) {
        if state.as_deref() == Some("completed") {
            assert_eq!(action.as_deref(), Some("commit"));
        }
    }
    assert_eq!(
        states
            .iter()
            .filter(|state| state.as_deref() == Some("completed"))
            .count(),
        2
    );

    // The decoded properties, as their first page lists them.
    let properties = page(&open, "properties-0");
    let (_, _, batches) = run(
        &hosted,
        &ledger,
        &session,
        "SELECT key, value, effective FROM properties ORDER BY occurrence",
    );
    assert_eq!(
        texts(&batches, 0),
        listed(properties, "key")
            .into_iter()
            .map(text)
            .collect::<Vec<_>>()
    );
    let effective = batches
        .iter()
        .flat_map(|batch| {
            let array = batch
                .column(2)
                .as_any()
                .downcast_ref::<BooleanArray>()
                .unwrap();
            (0..array.len())
                .map(|row| array.value(row))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        effective,
        listed(properties, "lookup")
            .into_iter()
            .map(|value| text(value).as_deref() == Some("Last occurrence"))
            .collect::<Vec<_>>()
    );

    // The held base file, as the recipe lists it.
    let recipe = page(&open, "cow-recipe");
    let (_, _, batches) = run(
        &hosted,
        &ledger,
        &session,
        "SELECT path, observed_bytes, instant, kind FROM files",
    );
    assert_eq!(
        texts(&batches, 0),
        listed(recipe, "path")
            .into_iter()
            .map(text)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        counts(&batches, 1)
            .into_iter()
            .map(Value::bytes)
            .collect::<Vec<_>>(),
        listed(recipe, "bytes")
            .into_iter()
            .cloned()
            .collect::<Vec<_>>()
    );
    assert_eq!(
        texts(&batches, 2),
        listed(recipe, "instant")
            .into_iter()
            .map(text)
            .collect::<Vec<_>>()
    );
    assert_eq!(texts(&batches, 3), [Some("base".to_owned())]);
    assert!(
        texts(&batches, 0)[0]
            .as_deref()
            .unwrap()
            .ends_with(HUDI_SELECTED)
    );

    // A table joins `data`, and the binder admits four scans of each table.
    let (header, _, batches) = run(
        &hosted,
        &ledger,
        &session,
        "SELECT COUNT(*) AS n FROM data CROSS JOIN files",
    );
    assert_eq!(header["tables"], json!(["data", "files"]));
    assert_eq!(int64s(&batches, 0), [hudi_selected_rows(&fixture) as i64]);
    let (_, _, batches) = run(
        &hosted,
        &ledger,
        &session,
        "SELECT COUNT(*) AS n FROM timeline a CROSS JOIN timeline b \
         CROSS JOIN timeline c CROSS JOIN timeline d",
    );
    let entries = listed(timeline, "name").len() as i64;
    assert_eq!(int64s(&batches, 0), [entries.pow(4)]);
}

#[test]
fn hudi_metadata_tables_follow_their_data_source() {
    // A statement that reads only a metadata table still binds `data`'s held
    // files, so a grown base file refuses it; a new Open reads again.
    let fixture = HudiFixture::new();
    let (hosted, ledger) = hosted();
    let (session, _) = hudi_open(&hosted, &fixture, "hudi-metadata-changed");
    std::fs::OpenOptions::new()
        .append(true)
        .open(fixture.root.join(HUDI_SELECTED))
        .unwrap()
        .write_all(&[0])
        .unwrap();
    let job = hosted.submit_function_query("hudi.query", &session, "SELECT * FROM properties");
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
    zero(&ledger);
    let fresh = HudiFixture::new();
    let (session, _) = hudi_open(&hosted, &fresh, "hudi-metadata-recovered");
    let (_, _, batches) = run(
        &hosted,
        &ledger,
        &session,
        "SELECT COUNT(*) AS n FROM properties",
    );
    assert!(int64s(&batches, 0)[0] > 0);
}
