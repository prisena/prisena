//! Explicit, bounded, data-free native timing output for the P02 local gate.
//! The application writes only validated records to its inherited stderr when
//! PRISENA_TRACE_PLUGIN_PERF is present at process startup.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use prisena_core::host_api::{
    MAX_PLUGIN_PERFORMANCE_BYTES as MAX_OBSERVED_BYTES, MAX_PLUGIN_PERFORMANCE_CALLS as MAX_CALLS,
    MAX_PLUGIN_PERFORMANCE_DURATION_MS as MAX_DURATION_MS,
    MAX_PLUGIN_PERFORMANCE_RECORDS as MAX_RECORDS, PLUGIN_PERFORMANCE_SCHEMA_V1 as SCHEMA,
    PluginPerformanceOperation as Operation, PluginPerformanceOutcome as Outcome,
    PluginPerformanceRealm as Realm, PluginPerformanceRecord, PluginPerformanceSnapshot,
    PluginPerformanceStage as Stage,
};

const MAX_BATCH_BYTES: usize = 2 * 1024 * 1024;
const PREFIX: &str = "prisena-plugin-performance ";
static ENABLED: OnceLock<bool> = OnceLock::new();
static EMITTED: AtomicUsize = AtomicUsize::new(0);
static REPORTED_WORKER_STAGES: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();

pub(crate) fn enabled() -> bool {
    *ENABLED.get_or_init(|| std::env::var_os("PRISENA_TRACE_PLUGIN_PERF").is_some())
}

pub(crate) fn started() -> Option<Instant> {
    enabled().then(Instant::now)
}

fn safe_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 96
        && bytes[0].is_ascii_alphabetic()
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-'))
}

fn safe_code(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_alphabetic()
        && bytes[1..].iter().all(u8::is_ascii_alphanumeric)
}

/// The bounds the record's schema states; its vocabulary is its type.
fn valid(record: &PluginPerformanceRecord, expected_realm: Realm) -> bool {
    record.schema_version == SCHEMA
        && record.realm == expected_realm
        && record.duration_ms.is_finite()
        && (0.0..=MAX_DURATION_MS).contains(&record.duration_ms)
        && record.provider_id.as_deref().is_none_or(safe_id)
        && record.epoch_reference.as_deref().is_none_or(safe_id)
        && record.attempt_id.as_deref().is_none_or(safe_id)
        && record.job_id.as_deref().is_none_or(safe_id)
        && record.bytes.is_none_or(|bytes| bytes <= MAX_OBSERVED_BYTES)
        && record.calls.is_none_or(|calls| calls <= MAX_CALLS)
        && record.safe_code.as_deref().is_none_or(safe_code)
}

fn emit(record: &PluginPerformanceRecord) {
    if !enabled() || !valid(record, record.realm) {
        return;
    }
    let index = EMITTED.fetch_add(1, Ordering::Relaxed);
    if index > MAX_RECORDS {
        return;
    }
    if index == MAX_RECORDS {
        let marker = PluginPerformanceRecord {
            stage: Stage::Truncated,
            operation: Operation::Job,
            duration_ms: 0.0,
            provider_id: None,
            epoch_reference: None,
            attempt_id: None,
            job_id: None,
            bytes: None,
            calls: None,
            outcome: None,
            safe_code: None,
            ..record.clone()
        };
        if let Ok(json) = serde_json::to_string(&marker) {
            eprintln!("{PREFIX}{json}");
        }
        return;
    }
    if let Ok(json) = serde_json::to_string(record) {
        eprintln!("{PREFIX}{json}");
    }
}

pub(crate) fn observe(
    started: Option<Instant>,
    operation: Operation,
    stage: Stage,
    job_id: Option<&str>,
    bytes: Option<u64>,
    outcome: Outcome,
) {
    let Some(started) = started else { return };
    let record = PluginPerformanceRecord {
        schema_version: SCHEMA.into(),
        realm: Realm::NativeHost,
        operation,
        stage,
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        provider_id: None,
        epoch_reference: None,
        attempt_id: None,
        job_id: job_id.map(str::to_owned),
        bytes,
        calls: Some(1),
        outcome: Some(outcome),
        safe_code: None,
    };
    emit(&record);
}

/// One watched Job's whole Host watch, emitted once at its terminal event:
/// the elapsed time from dispatch to the terminal reading and the number of
/// batched readings that covered the Job.
pub(crate) fn observe_watch(
    started: Option<Instant>,
    job_id: &str,
    readings: u64,
    outcome: Outcome,
) {
    let Some(started) = started else { return };
    emit(&PluginPerformanceRecord {
        schema_version: SCHEMA.into(),
        realm: Realm::NativeHost,
        operation: Operation::Job,
        stage: Stage::NativeWatch,
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        provider_id: None,
        epoch_reference: None,
        attempt_id: None,
        job_id: Some(job_id.to_owned()),
        bytes: None,
        calls: Some(readings.min(MAX_CALLS)),
        outcome: Some(outcome),
        safe_code: None,
    });
}

/// Diagnostic-only Worker durations arrive with a terminal snapshot. The
/// public Host Job handle correlates them to the WebView without interpreting
/// them as admission, publication or cancellation facts.
pub(crate) fn observe_worker_timing(
    snapshot: &prisena_format_plugin_host::contract::grpc_wire::JobSnapshot,
    host_job_id: &str,
) {
    if !enabled() || !safe_id(host_job_id) {
        return;
    }
    let Some(timing) = &snapshot.worker_timing else {
        return;
    };
    let seen = REPORTED_WORKER_STAGES.get_or_init(|| Mutex::new(BTreeSet::new()));
    for record in worker_timing_records(timing, host_job_id) {
        let key = format!("{host_job_id}:{:?}", record.stage);
        let Ok(mut records) = seen.lock() else { return };
        if records.len() >= MAX_RECORDS * 2 || !records.insert(key) {
            continue;
        }
        drop(records);
        emit(&record);
    }
}

fn worker_timing_records<'a>(
    timing: &'a prisena_format_plugin_host::contract::grpc_wire::WorkerJobTiming,
    host_job_id: &'a str,
) -> impl Iterator<Item = PluginPerformanceRecord> + 'a {
    [
        (Stage::WorkerExecute, timing.execution_micros),
        (Stage::WorkerFinalize, timing.finalization_micros),
        (Stage::WorkerOpenSource, timing.open_source_micros),
        (Stage::WorkerOpenRead, timing.open_read_micros),
        (Stage::WorkerOpenDecode, timing.open_decode_micros),
        (Stage::WorkerOpenCapture, timing.open_capture_micros),
        (Stage::WorkerOpenDocument, timing.open_document_micros),
        (Stage::WorkerQueryQueueWait, timing.query_queue_wait_micros),
        (Stage::WorkerQueryPlan, timing.query_plan_micros),
        (Stage::WorkerQueryExecute, timing.query_execute_micros),
        (Stage::WorkerQueryEncode, timing.query_encode_micros),
        (Stage::WorkerQueryMetrics, timing.query_metrics_micros),
    ]
    .into_iter()
    .filter_map(move |(stage, micros)| {
        let micros = micros?;
        Some(PluginPerformanceRecord {
            schema_version: SCHEMA.into(),
            realm: Realm::Worker,
            operation: Operation::Job,
            stage,
            duration_ms: micros as f64 / 1000.0,
            provider_id: None,
            epoch_reference: None,
            attempt_id: None,
            job_id: Some(host_job_id.into()),
            bytes: if stage == Stage::WorkerFinalize {
                timing.private_result_bytes
            } else {
                None
            },
            calls: Some(1),
            outcome: Some(Outcome::Observed),
            safe_code: None,
        })
    })
}

/// Four cumulative socket counters for one plugin process, sampled when a
/// terminal Job is observed. Concurrent Jobs share them; no per-Job byte claim
/// follows from the handle used to locate the process.
pub(crate) fn observe_wire_counts(
    provider_id: &str,
    host_job_id: &str,
    counts: prisena_format_plugin_host::WorkerWireCounts,
) {
    if !enabled() || !safe_id(provider_id) || !safe_id(host_job_id) {
        return;
    }
    let seen = REPORTED_WORKER_STAGES.get_or_init(|| Mutex::new(BTreeSet::new()));
    let Ok(mut records) = seen.lock() else { return };
    if records.len() >= MAX_RECORDS * 2 || !records.insert(format!("{host_job_id}:wire")) {
        return;
    }
    drop(records);
    for (stage, bytes) in [
        (Stage::ControlReadTotal, counts.control_read_bytes),
        (Stage::ControlWrittenTotal, counts.control_written_bytes),
        (Stage::BulkReadTotal, counts.bulk_read_bytes),
        (Stage::BulkWrittenTotal, counts.bulk_written_bytes),
    ] {
        emit(&PluginPerformanceRecord {
            schema_version: SCHEMA.into(),
            realm: Realm::NativeHost,
            operation: Operation::Job,
            stage,
            duration_ms: 0.0,
            provider_id: Some(provider_id.into()),
            epoch_reference: None,
            attempt_id: None,
            job_id: Some(host_job_id.into()),
            bytes: Some(bytes),
            calls: None,
            outcome: Some(Outcome::Observed),
            safe_code: None,
        });
    }
}

#[tauri::command]
pub(crate) fn plugin_performance_mode() -> bool {
    enabled()
}

fn parse_snapshot(snapshot_json: &str) -> Result<PluginPerformanceSnapshot, &'static str> {
    if snapshot_json.len() > MAX_BATCH_BYTES {
        return Err("pluginPerformanceBatchTooLarge");
    }
    let snapshot: PluginPerformanceSnapshot =
        serde_json::from_str(snapshot_json).map_err(|_| "pluginPerformanceBatchInvalid")?;
    if snapshot.schema_version != SCHEMA
        || snapshot.records.len() > MAX_RECORDS
        || snapshot.dropped > MAX_CALLS
        || snapshot
            .records
            .iter()
            .any(|record| !valid(record, Realm::Webview))
    {
        return Err("pluginPerformanceBatchInvalid");
    }
    Ok(snapshot)
}

/// Caller text is parsed, validated and reserialized. No raw WebView text is
/// printed, including on rejection. This command never accepts a file path.
#[tauri::command]
pub(crate) fn submit_plugin_performance_snapshot(snapshot_json: String) -> Result<(), String> {
    if !enabled() {
        return Err("pluginPerformanceDisabled".into());
    }
    let snapshot = parse_snapshot(&snapshot_json).map_err(str::to_owned)?;
    for record in &snapshot.records {
        emit(record);
    }
    if snapshot.dropped > 0 {
        emit(&PluginPerformanceRecord {
            schema_version: SCHEMA.into(),
            realm: Realm::Webview,
            operation: Operation::Job,
            stage: Stage::Truncated,
            duration_ms: 0.0,
            provider_id: None,
            epoch_reference: None,
            attempt_id: None,
            job_id: None,
            bytes: None,
            calls: Some(snapshot.dropped),
            outcome: None,
            safe_code: None,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_rejects_sensitive_fields_and_invalid_identifiers_without_exposing_them() {
        let good = serde_json::json!({
            "schemaVersion": SCHEMA,
            "realm": "webview",
            "operation": "query",
            "stage": "jsonDecode",
            "durationMs": 4.0,
            "providerId": "prisena.plugin.parquet.v1",
            "epochReference": "plugin-parquet:epoch-1",
            "jobId": "job-1",
            "bytes": 32,
        });
        let decoded: PluginPerformanceRecord = serde_json::from_value(good.clone()).unwrap();
        assert!(valid(&decoded, Realm::Webview));
        for altered in [
            serde_json::json!({"sourcePath": "/private/secret"}),
            serde_json::json!({"sql": "SELECT secret FROM data"}),
            serde_json::json!({"privatePayload": "secret"}),
        ] {
            let mut invalid = good.clone();
            invalid
                .as_object_mut()
                .unwrap()
                .extend(altered.as_object().unwrap().clone());
            assert!(serde_json::from_value::<PluginPerformanceRecord>(invalid).is_err());
        }
        let mut invalid = good;
        invalid["providerId"] = serde_json::json!("secret/path");
        assert!(!valid(
            &serde_json::from_value(invalid).unwrap(),
            Realm::Webview
        ));
        let mut invalid_epoch = serde_json::json!({
            "schemaVersion": SCHEMA,
            "realm": "webview",
            "operation": "query",
            "stage": "jsonDecode",
            "durationMs": 4.0,
            "epochReference": "/private/secret",
        });
        assert!(!valid(
            &serde_json::from_value(invalid_epoch.clone()).unwrap(),
            Realm::Webview
        ));
        invalid_epoch["epochReference"] = serde_json::json!("plugin-parquet:epoch-2");
        assert!(valid(
            &serde_json::from_value(invalid_epoch).unwrap(),
            Realm::Webview
        ));

        let baseline = serde_json::json!({
            "schemaVersion": SCHEMA,
            "dropped": 0,
            "records": [{
                "schemaVersion": SCHEMA,
                "realm": "webview",
                "operation": "query",
                "stage": "jsonDecode",
                "durationMs": 4.0,
            }],
        });
        assert!(parse_snapshot(&baseline.to_string()).is_ok());
        for stage in [
            "envelopeParse",
            "envelopeValidate",
            "pluginValidate",
            "pluginModel",
            "tabularDecode",
            "gridFirstVisible",
            "scrollGesture",
            "scrollGestureFrameGapMax",
            "statePublish",
            "renderCommit",
            "firstFrameOpportunity",
            "renderProbeExpired",
            "feedbackCommit",
            "firstFeedbackFrame",
            "cancelFeedbackCommit",
            "firstCancelFeedbackFrame",
            "cancelControl",
            "cancelDrain",
            "frameApiSupport",
            "frameGapMax",
        ] {
            let mut record = baseline.clone();
            record["records"][0]["stage"] = serde_json::json!(stage);
            assert!(parse_snapshot(&record.to_string()).is_ok());
        }
        let mut wrong_realm = baseline.clone();
        wrong_realm["records"][0]["realm"] = serde_json::json!("nativeHost");
        assert_eq!(
            parse_snapshot(&wrong_realm.to_string()).err(),
            Some("pluginPerformanceBatchInvalid")
        );
        let mut overflowing = baseline.clone();
        overflowing["records"] =
            serde_json::Value::Array(vec![baseline["records"][0].clone(); MAX_RECORDS + 1]);
        assert_eq!(
            parse_snapshot(&overflowing.to_string()).err(),
            Some("pluginPerformanceBatchInvalid")
        );
        for replacement in [
            serde_json::json!({"sql": "SELECT secret FROM data"}),
            serde_json::json!({"sourcePath": "/private/secret.parquet"}),
        ] {
            let mut invalid = baseline.clone();
            invalid["records"][0]
                .as_object_mut()
                .unwrap()
                .extend(replacement.as_object().unwrap().clone());
            assert_eq!(
                parse_snapshot(&invalid.to_string()).err(),
                Some("pluginPerformanceBatchInvalid")
            );
        }
        assert_eq!(
            parse_snapshot(&"x".repeat(MAX_BATCH_BYTES + 1)).err(),
            Some("pluginPerformanceBatchTooLarge")
        );
    }

    #[test]
    fn explicit_native_mode_emits_only_validated_records() {
        if !enabled() {
            return;
        }
        let before = EMITTED.load(Ordering::Relaxed);
        observe(
            Some(Instant::now()),
            Operation::Query,
            Stage::NativeDispatch,
            Some("job-1"),
            Some(32),
            Outcome::Observed,
        );
        assert_eq!(EMITTED.load(Ordering::Relaxed), before + 1);
        observe(
            Some(Instant::now()),
            Operation::Query,
            Stage::NativeDispatch,
            Some("/private/secret.parquet"),
            Some(32),
            Outcome::Observed,
        );
        assert_eq!(EMITTED.load(Ordering::Relaxed), before + 1);
    }

    #[test]
    fn worker_substage_records_keep_their_mapping_and_finalization_bytes() {
        let timing = prisena_format_plugin_host::contract::grpc_wire::WorkerJobTiming {
            execution_micros: Some(2_500),
            finalization_micros: Some(200),
            private_result_bytes: Some(64),
            open_source_micros: Some(1_000),
            open_read_micros: Some(2_000),
            open_decode_micros: Some(3_000),
            open_capture_micros: Some(4_000),
            open_document_micros: Some(5_000),
            query_queue_wait_micros: Some(6_000),
            query_plan_micros: Some(7_000),
            query_execute_micros: Some(8_000),
            query_encode_micros: Some(9_000),
            query_metrics_micros: Some(10_000),
        };
        let records = worker_timing_records(&timing, "job-substages").collect::<Vec<_>>();
        assert_eq!(
            records
                .iter()
                .map(|record| (record.stage, record.duration_ms))
                .collect::<Vec<_>>(),
            vec![
                (Stage::WorkerExecute, 2.5),
                (Stage::WorkerFinalize, 0.2),
                (Stage::WorkerOpenSource, 1.0),
                (Stage::WorkerOpenRead, 2.0),
                (Stage::WorkerOpenDecode, 3.0),
                (Stage::WorkerOpenCapture, 4.0),
                (Stage::WorkerOpenDocument, 5.0),
                (Stage::WorkerQueryQueueWait, 6.0),
                (Stage::WorkerQueryPlan, 7.0),
                (Stage::WorkerQueryExecute, 8.0),
                (Stage::WorkerQueryEncode, 9.0),
                (Stage::WorkerQueryMetrics, 10.0),
            ]
        );
        for record in records {
            assert!(valid(&record, Realm::Worker));
            assert_eq!(record.operation, Operation::Job);
            assert_eq!(record.job_id.as_deref(), Some("job-substages"));
            assert_eq!(record.calls, Some(1));
            assert_eq!(record.outcome, Some(Outcome::Observed));
            assert_eq!(
                record.bytes,
                (record.stage == Stage::WorkerFinalize).then_some(64)
            );
        }
    }

    #[test]
    fn worker_substage_records_omit_absent_fields_and_keep_measured_zero() {
        let mut timing =
            prisena_format_plugin_host::contract::grpc_wire::WorkerJobTiming::default();
        assert_eq!(worker_timing_records(&timing, "job-absent").count(), 0);
        timing.open_read_micros = Some(0);
        timing.query_metrics_micros = Some(0);
        timing.private_result_bytes = Some(64);
        let records = worker_timing_records(&timing, "job-zero").collect::<Vec<_>>();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].stage, Stage::WorkerOpenRead);
        assert_eq!(records[1].stage, Stage::WorkerQueryMetrics);
        for record in records {
            assert_eq!(record.duration_ms, 0.0);
            assert_eq!(record.bytes, None);
            assert!(valid(&record, Realm::Worker));
        }
    }

    #[test]
    fn worker_substage_durations_preserve_existing_rejection_bounds() {
        let maximum_micros = (MAX_DURATION_MS * 1000.0) as u64;
        let timing = prisena_format_plugin_host::contract::grpc_wire::WorkerJobTiming {
            open_source_micros: Some(maximum_micros),
            open_read_micros: Some(maximum_micros + 1),
            query_execute_micros: Some(u64::MAX),
            ..Default::default()
        };
        let records = worker_timing_records(&timing, "job-bounded").collect::<Vec<_>>();
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].duration_ms, MAX_DURATION_MS);
        assert!(valid(&records[0], Realm::Worker));
        for record in &records[1..] {
            assert!(record.duration_ms.is_finite());
            assert!(record.duration_ms > MAX_DURATION_MS);
            assert!(!valid(record, Realm::Worker));
        }
    }

    #[test]
    fn one_terminal_worker_timing_is_reported_once_per_stage() {
        if !enabled() {
            return;
        }
        let snapshot = prisena_format_plugin_host::contract::grpc_wire::JobSnapshot {
            worker_timing: Some(
                prisena_format_plugin_host::contract::grpc_wire::WorkerJobTiming {
                    execution_micros: Some(2_500),
                    finalization_micros: Some(200),
                    private_result_bytes: Some(64),
                    open_source_micros: Some(1_000),
                    open_read_micros: Some(2_000),
                    open_decode_micros: Some(3_000),
                    open_capture_micros: Some(4_000),
                    open_document_micros: Some(5_000),
                    query_queue_wait_micros: Some(6_000),
                    query_plan_micros: Some(7_000),
                    query_execute_micros: Some(8_000),
                    query_encode_micros: Some(9_000),
                    query_metrics_micros: Some(0),
                },
            ),
            ..Default::default()
        };
        let before = EMITTED.load(Ordering::Relaxed);
        observe_worker_timing(&snapshot, "job-timing-test-1");
        observe_worker_timing(&snapshot, "job-timing-test-1");
        observe_worker_timing(&snapshot, "/private/secret.parquet");
        assert_eq!(EMITTED.load(Ordering::Relaxed), before + 12);
    }

    #[test]
    fn absent_worker_timing_does_not_consume_a_later_stage_observation() {
        if !enabled() {
            return;
        }
        let mut snapshot = prisena_format_plugin_host::contract::grpc_wire::JobSnapshot::default();
        let before = EMITTED.load(Ordering::Relaxed);
        observe_worker_timing(&snapshot, "job-later-stage");
        snapshot.worker_timing = Some(Default::default());
        observe_worker_timing(&snapshot, "job-later-stage");
        assert_eq!(EMITTED.load(Ordering::Relaxed), before);
        snapshot.worker_timing.as_mut().unwrap().open_read_micros = Some(0);
        observe_worker_timing(&snapshot, "job-later-stage");
        observe_worker_timing(&snapshot, "job-later-stage");
        assert_eq!(EMITTED.load(Ordering::Relaxed), before + 1);
        snapshot
            .worker_timing
            .as_mut()
            .unwrap()
            .query_execute_micros = Some(500);
        observe_worker_timing(&snapshot, "job-later-stage");
        observe_worker_timing(&snapshot, "job-later-stage");
        assert_eq!(EMITTED.load(Ordering::Relaxed), before + 2);
    }

    #[test]
    fn cumulative_wire_counts_are_reported_once_for_the_plugin_process() {
        if !enabled() {
            return;
        }
        let counts = prisena_format_plugin_host::WorkerWireCounts {
            control_read_bytes: 10,
            control_written_bytes: 20,
            bulk_read_bytes: 30,
            bulk_written_bytes: 40,
        };
        let before = EMITTED.load(Ordering::Relaxed);
        observe_wire_counts("prisena.plugin.parquet.v1", "job-wire-test-1", counts);
        observe_wire_counts("prisena.plugin.parquet.v1", "job-wire-test-1", counts);
        observe_wire_counts("/private/secret", "job-wire-test-2", counts);
        assert_eq!(EMITTED.load(Ordering::Relaxed), before + 4);
    }
}
