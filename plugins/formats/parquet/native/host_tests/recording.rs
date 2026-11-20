use std::path::PathBuf;

use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_plugin_harness::state;

use crate::host_query_tests::plugin_test_support::{
    HostedPlugin, OutcomeStatements, RecordingEntry, failed_job_event,
    one_spawned_worker_at_a_time, open_in, record_document_payloads,
};

/// The Query the Browser Mock replays: a grouped aggregate (rich plan
/// evidence) whose result spans text, temporal, integer, float, decimal,
/// list and unsigned columns.
pub(crate) const BROWSER_MOCK_QUERY: &str = "SELECT pickup_location.borough AS borough, \
     date_trunc('day', pickup_at) AS pickup_day, \
     count(*) AS trips, \
     round(avg(trip_distance), 2) AS avg_distance, \
     max(fare_amount) AS max_fare, \
     array_agg(DISTINCT payment['type']) AS payment_types, \
     min(trip_id) AS first_trip \
     FROM data \
     GROUP BY 1, 2 \
     ORDER BY trips DESC, borough, pickup_day";

/// The Browser Mock's Run that fails part way through its execution: a
/// division by zero for trips from 10,003,000 on, which the engine meets
/// while it aggregates. It leaves its plan phases and the metrics kept up to
/// the failure (Capture Outcome `partial`), and no Results.
const BROWSER_MOCK_PARTIAL_QUERY: &str = "SELECT pickup_location.borough AS borough, \
     count(*) AS trips, \
     sum(CASE WHEN trip_id >= 10003000 THEN vendor_id / (vendor_id - vendor_id) \
     ELSE vendor_id END) AS vendor_check \
     FROM data \
     GROUP BY 1 \
     ORDER BY trips DESC";

/// The Browser Mock's Run whose metrics are not kept: one grouped branch
/// per two hours of the day, run on the Settings' most target partitions,
/// where each branch repartitions its groups 64 ways (64 × 64 send times
/// alone). Its observations exceed the smallest per-Run metrics budget the
/// Settings allow, so it keeps none (Capture Outcome `notKept`,
/// `exceedsBudget`) while its Results and plan phases are kept.
fn browser_mock_not_kept_query() -> String {
    let branches = (0..24)
        .step_by(2)
        .map(|hour| {
            format!(
                "SELECT {hour} AS from_hour, vendor_id, count(*) AS trips FROM data \
                 WHERE date_part('hour', pickup_at) IN ({hour}, {}) GROUP BY vendor_id",
                hour + 1
            )
        })
        .collect::<Vec<_>>();
    format!(
        "{} ORDER BY from_hour, vendor_id",
        branches.join(" UNION ALL ")
    )
}

pub(super) fn entry() -> RecordingEntry {
    if std::env::var("PRISENA_RECORD_FAILED_OPEN_ONLY").as_deref() == Ok("1") {
        return RecordingEntry {
            run: record_failed_open,
            exclusive: true,
        };
    }
    assert!(
        std::env::var("PRISENA_RECORD_CAPTURED_COPY_ONLY").as_deref() != Ok("1"),
        "Record the Captured Copy fixture on remote-storage-development"
    );
    RecordingEntry::regular(record_document)
}

fn record_document() {
    record_document_payloads(
        "parquet",
        "parquet.open.v1",
        "prisena-demo.parquet",
        BROWSER_MOCK_QUERY,
        Some(OutcomeStatements {
            partial: BROWSER_MOCK_PARTIAL_QUERY,
            not_kept: browser_mock_not_kept_query(),
            partitions: 64,
        }),
        |recorder| {
            // The Quick Look block's renderer projects accounts itself: the
            // target and the first Row Group and Column Chunk, in both states.
            for subject in [
                serde_json::json!({ "kind": "target" }),
                serde_json::json!({ "kind": "parquetRowGroup", "rowGroup": 0 }),
                serde_json::json!({ "kind": "parquetColumnChunk", "rowGroup": 0, "column": 0 }),
            ] {
                for detail in ["folded", "all"] {
                    recorder.project(&prisena_model::document::OperationRef::with_request(
                        "parquet.quick-look",
                        serde_json::json!({ "subject": subject, "detail": detail }),
                    ));
                }
            }
        },
    );
}

fn record_failed_open() {
    use std::io::Write;
    let _serial = one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn_with_detail("parquet", true);
    let path = std::env::temp_dir().join(format!(
        "prisena-record-short-{}.parquet",
        std::process::id()
    ));
    let mut input = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    input.write_all(b"PAR1").unwrap();
    drop(input);
    let result = open_in(
        &hosted.workbench,
        "parquet.open.v1",
        "record-failed-open",
        &path,
        b"{}",
    );
    std::fs::remove_file(path).unwrap();
    let failure = result.unwrap_err();
    assert_eq!(state(&failure), JobState::Failed);
    assert_eq!(
        failure.failure.as_ref().unwrap().code.as_deref(),
        Some("parquetCaptureFailed")
    );
    assert!(
        failure.failure.as_ref().unwrap().developer_detail.is_some(),
        "build the paired Worker with build-configs/parquet-development.json"
    );
    let job = failure.job.as_ref().unwrap().job_id.as_deref().unwrap();
    let mut event = failed_job_event(job, &failure);
    if let prisena_core::host_api::FormatJobEvent::Failed { worker, .. } = &mut event {
        *worker = hosted.workbench.job_worker(job).map(Box::new);
    }
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-data/mock/documents/parquet/open-failed.json");
    let json = serde_json::to_string_pretty(&event).unwrap() + "\n";
    std::fs::write(file, json).unwrap();
}
