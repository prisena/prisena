//! Paimon Query oracles and receipt assertions shared with the Worker probes.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use datafusion::arrow::array::{BooleanArray, Int32Array, Int64Array, StringArray};
use datafusion::arrow::datatypes::DataType;
use datafusion::arrow::record_batch::RecordBatch;
use prisena_format_plugin_contract::grpc_wire::{JobSnapshot, JobState};
use prisena_format_worker_runtime::QueryMemoryLedger;
use prisena_model::document::Page;
use prisena_plugin_harness::{ClaimedQuery, decode_frame, state};
use prisena_plugin_sdk::tabular_frame::QUERY_RUN_RESULT_SCHEMA;
use serde_json::Value as JsonValue;

use crate::host_query_tests::plugin_test_support::{
    HostedPlugin, failure_code, fixture, run_evidence_segment,
};

use super::fixtures::Source;

pub(crate) fn hosted() -> (HostedPlugin, Arc<QueryMemoryLedger>) {
    HostedPlugin::start_with_query_ledger("paimon")
}

pub(crate) fn zero(ledger: &QueryMemoryLedger) {
    let usage = ledger.usage();
    assert_eq!(
        (usage.reserved, usage.registrations, usage.accounts),
        (0, 0, 0),
        "{usage:?}"
    );
    assert!(!usage.fault && !usage.overcommitted, "{usage:?}");
}
pub(crate) fn rows(batches: &[RecordBatch]) -> Vec<Vec<JsonValue>> {
    batches
        .iter()
        .flat_map(|batch| {
            (0..batch.num_rows()).map(|row| {
                batch
                    .columns()
                    .iter()
                    .map(|column| {
                        if column.is_null(row) {
                            return JsonValue::Null;
                        }
                        match column.data_type() {
                            DataType::Int32 => JsonValue::from(
                                column
                                    .as_any()
                                    .downcast_ref::<Int32Array>()
                                    .unwrap()
                                    .value(row),
                            ),
                            DataType::Int64 => JsonValue::from(
                                column
                                    .as_any()
                                    .downcast_ref::<Int64Array>()
                                    .unwrap()
                                    .value(row),
                            ),
                            DataType::Boolean => JsonValue::from(
                                column
                                    .as_any()
                                    .downcast_ref::<BooleanArray>()
                                    .unwrap()
                                    .value(row),
                            ),
                            DataType::Utf8 => JsonValue::from(
                                column
                                    .as_any()
                                    .downcast_ref::<StringArray>()
                                    .unwrap()
                                    .value(row),
                            ),
                            other => panic!("unexpected native Query output {other:?}"),
                        }
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect()
}
pub(crate) fn canonical(mut rows: Vec<Vec<JsonValue>>) -> Vec<Vec<JsonValue>> {
    rows.sort_by_key(|row| serde_json::to_string(row).unwrap());
    rows
}
pub(crate) fn claimed(
    hosted: &HostedPlugin,
    ledger: &QueryMemoryLedger,
    session: &str,
    sql: &str,
    metrics: &str,
) -> ClaimedQuery {
    let result = hosted.claim_function_query_with("paimon.query", session, sql, metrics);
    let (header, schema, batches) = decode_frame(&result.frame);
    assert_eq!(header["schemaVersion"], QUERY_RUN_RESULT_SCHEMA);
    assert_eq!(header["sql"], sql);
    assert_eq!(
        header["columns"].as_array().unwrap().len(),
        schema.fields().len()
    );
    assert_eq!(result.plan_phases().len(), 4);
    assert_eq!(
        header["coverage"]["totalRows"],
        batches.iter().map(RecordBatch::num_rows).sum::<usize>()
    );
    zero(ledger);
    assert_eq!(
        hosted.workbench.ownership_snapshot().fetched_result_bytes,
        0
    );
    result
}
pub(crate) fn result_rows(claimed: &ClaimedQuery) -> Vec<Vec<JsonValue>> {
    let (_, _, batches) = decode_frame(&claimed.frame);
    rows(&batches)
}
pub(crate) fn no_results(hosted: &HostedPlugin, job: &str, terminal: &JobSnapshot) {
    // An executed failure/cancel can keep evidence-only output. It must not
    // publish successful tabular Results, and any evidence is claimed once.
    if let Some(reference) = terminal.result.clone() {
        let result = hosted.workbench.fetch_result(job).unwrap().unwrap();
        assert!(result.private_result.is_empty());
        if let Some(run) = &result.query_run {
            assert!(run.result_coverage.is_none());
        }
        if result.query_run.is_some() {
            let _ = run_evidence_segment(hosted, job);
        }
        hosted
            .workbench
            .accept_decoded_result(job, reference)
            .unwrap();
    }
}
pub(crate) fn failed(hosted: &HostedPlugin, ledger: &QueryMemoryLedger, session: &str, code: &str) {
    let job = hosted.submit_function_query("paimon.query", session, "SELECT * FROM data");
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some(code),
        "{terminal:?}"
    );
    zero(ledger);
    no_results(hosted, &job, &terminal);
}
pub(crate) fn data_files(source: &Source) -> Vec<PathBuf> {
    fn visit(root: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(root).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                visit(&entry.path(), out);
            } else if entry
                .path()
                .extension()
                .is_some_and(|value| value == "parquet")
            {
                out.push(entry.path());
            }
        }
    }
    // Test fixture selection only: the native adapter discovers none of these
    // paths from this traversal; its actual IDs come solely from manifests.
    let mut paths = Vec::new();
    visit(&source.0, &mut paths);
    paths.sort();
    paths
}
/// How many active data-file declarations the Data files page lists.
pub(crate) fn listed_files(page: &Page) -> usize {
    page.blocks
        .iter()
        .find_map(|block| match block {
            prisena_model::document::Block::Table { rows, .. } => Some(rows.len()),
            _ => None,
        })
        .unwrap_or(0)
}
pub(crate) fn oracle(table: &str) -> Vec<Vec<JsonValue>> {
    let report: JsonValue = serde_json::from_slice(
        &std::fs::read(fixture("paimon-append-read-v1/oracle.json")).unwrap(),
    )
    .unwrap();
    report["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| {
            case["table"] == table && (case["snapshotId"] == 2 || case["snapshotId"].is_null())
        })
        .unwrap()["officialBatchRows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row.as_array().unwrap().clone())
        .collect()
}
pub(crate) fn poison_stored_partition(source: &Source) {
    let mut changed = 0;
    for path in data_files(source) {
        let mut bytes = std::fs::read(&path).unwrap();
        let mut at = 0;
        while at + 5 <= bytes.len() {
            if &bytes[at..at + 5] == b"x/y%:" {
                bytes[at..at + 5].copy_from_slice(b"wrong");
                changed += 1;
                at += 5;
            } else {
                at += 1;
            }
        }
        std::fs::write(path, bytes).unwrap();
    }
    assert!(
        changed > 0,
        "the disposable source must really contain wrong physical p"
    );
}

pub(crate) fn pk_reference_rows(table: &str) -> Vec<Vec<JsonValue>> {
    let oracle: JsonValue = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/paimon-standard-v1/METADATA_ORACLE.json"
    )))
    .unwrap();
    let case = oracle["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|case| case["table"] == table)
        .max_by_key(|case| case["snapshotId"].as_u64().unwrap())
        .unwrap();
    assert_eq!(case["literalRowsPassed"], true);
    serde_json::from_value(case["logicalRows"].clone()).unwrap()
}
