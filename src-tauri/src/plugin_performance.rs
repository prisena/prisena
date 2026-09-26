//! Explicit, bounded, data-free native timing output for the P02 local gate.
//! The application writes only validated records to its inherited stderr when
//! PRISENA_TRACE_PLUGIN_PERF is present at process startup.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use serde::{Deserialize, Serialize};

const SCHEMA: &str = "prisena-plugin-performance-v1";
const MAX_RECORDS: usize = 2_048;
const MAX_BATCH_BYTES: usize = 2 * 1024 * 1024;
const MAX_DURATION_MS: f64 = 60.0 * 60.0 * 1000.0;
const MAX_OBSERVED_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_CALLS: u64 = 1_000_000;
const PREFIX: &str = "prisena-plugin-performance ";
static ENABLED: OnceLock<bool> = OnceLock::new();
static EMITTED: AtomicUsize = AtomicUsize::new(0);
static REPORTED_WORKER_STAGES: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    schema_version: String,
    realm: String,
    operation: String,
    stage: String,
    duration_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    epoch_reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attempt_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    job_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    calls: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outcome: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    safe_code: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Snapshot {
    schema_version: String,
    dropped: u64,
    records: Vec<Record>,
}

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

fn valid(record: &Record, expected_realm: &str) -> bool {
    record.schema_version == SCHEMA
        && matches!(expected_realm, "webview" | "nativeHost" | "worker")
        && record.realm == expected_realm
        && matches!(
            record.operation.as_str(),
            "job" | "open" | "metadataPreview" | "dataPreview" | "query" | "generate"
        )
        && matches!(
            record.stage.as_str(),
            "dispatch"
                | "jobRead"
                | "firstJobReading"
                | "terminalObserved"
                | "resultBridge"
                | "jsonDecode"
                | "pluginDecode"
                | "ack"
                | "cancel"
                | "cancelControl"
                | "cancelDrain"
                | "statePublish"
                | "renderCommit"
                | "firstFrameOpportunity"
                | "renderProbeExpired"
                | "feedbackCommit"
                | "firstFeedbackFrame"
                | "cancelFeedbackCommit"
                | "firstCancelFeedbackFrame"
                | "frameApiSupport"
                | "frameGapMax"
                | "nativeDispatch"
                | "nativePoll"
                | "nativeFetch"
                | "nativeCancel"
                | "workerExecute"
                | "workerFinalize"
                | "retainedSessions"
                | "retainedLiveSessions"
                | "retainedFileTabs"
                | "retainedRunTabs"
                | "retainedLatestReferences"
                | "retainedLogicalRuns"
                | "retainedRunObjects"
                | "retainedPayloadObjects"
                | "retainedEncodedBytes"
                | "retainedUnknownBytes"
                | "retainedLiveLeases"
                | "controlReadTotal"
                | "controlWrittenTotal"
                | "bulkReadTotal"
                | "bulkWrittenTotal"
                | "truncated"
        )
        && record.duration_ms.is_finite()
        && (0.0..=MAX_DURATION_MS).contains(&record.duration_ms)
        && record.provider_id.as_deref().is_none_or(safe_id)
        && record.epoch_reference.as_deref().is_none_or(safe_id)
        && record.attempt_id.as_deref().is_none_or(safe_id)
        && record.job_id.as_deref().is_none_or(safe_id)
        && record.bytes.is_none_or(|bytes| bytes <= MAX_OBSERVED_BYTES)
        && record.calls.is_none_or(|calls| calls <= MAX_CALLS)
        && record
            .outcome
            .as_deref()
            .is_none_or(|outcome| matches!(outcome, "observed" | "failed" | "canceled"))
        && record.safe_code.as_deref().is_none_or(safe_code)
}

fn emit(record: &Record) {
    if !enabled() || !valid(record, record.realm.as_str()) {
        return;
    }
    let index = EMITTED.fetch_add(1, Ordering::Relaxed);
    if index > MAX_RECORDS {
        return;
    }
    if index == MAX_RECORDS {
        let marker = Record {
            stage: "truncated".into(),
            operation: "job".into(),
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
    operation: &'static str,
    stage: &'static str,
    job_id: Option<&str>,
    bytes: Option<u64>,
    outcome: &'static str,
) {
    let Some(started) = started else { return };
    let record = Record {
        schema_version: SCHEMA.into(),
        realm: "nativeHost".into(),
        operation: operation.into(),
        stage: stage.into(),
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        provider_id: None,
        epoch_reference: None,
        attempt_id: None,
        job_id: job_id.map(str::to_owned),
        bytes,
        calls: Some(1),
        outcome: Some(outcome.into()),
        safe_code: None,
    };
    emit(&record);
}

/// Diagnostic-only Worker durations arrive with a terminal snapshot. The
/// public Host Job handle correlates them to the WebView without interpreting
/// them as admission, publication or cancellation facts.
pub(crate) fn observe_worker_timing(
    snapshot: &prisena_format_plugin_host::contract::grpc_wire::SubmissionSnapshot,
    host_job_id: &str,
) {
    if !enabled() || !safe_id(host_job_id) {
        return;
    }
    let Some(timing) = &snapshot.worker_timing else {
        return;
    };
    let seen = REPORTED_WORKER_STAGES.get_or_init(|| Mutex::new(BTreeSet::new()));
    for (stage, micros) in [
        ("workerExecute", timing.execution_micros),
        ("workerFinalize", timing.finalization_micros),
    ] {
        let Some(micros) = micros else { continue };
        let key = format!("{host_job_id}:{stage}");
        let Ok(mut records) = seen.lock() else { return };
        if records.len() >= MAX_RECORDS * 2 || !records.insert(key) {
            continue;
        }
        drop(records);
        emit(&Record {
            schema_version: SCHEMA.into(),
            realm: "worker".into(),
            operation: "job".into(),
            stage: stage.into(),
            duration_ms: micros as f64 / 1000.0,
            provider_id: None,
            epoch_reference: None,
            attempt_id: None,
            job_id: Some(host_job_id.into()),
            bytes: if stage == "workerFinalize" {
                timing.private_result_bytes
            } else {
                None
            },
            calls: Some(1),
            outcome: Some("observed".into()),
            safe_code: None,
        });
    }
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
        ("controlReadTotal", counts.control_read_bytes),
        ("controlWrittenTotal", counts.control_written_bytes),
        ("bulkReadTotal", counts.bulk_read_bytes),
        ("bulkWrittenTotal", counts.bulk_written_bytes),
    ] {
        emit(&Record {
            schema_version: SCHEMA.into(),
            realm: "nativeHost".into(),
            operation: "job".into(),
            stage: stage.into(),
            duration_ms: 0.0,
            provider_id: Some(provider_id.into()),
            epoch_reference: None,
            attempt_id: None,
            job_id: Some(host_job_id.into()),
            bytes: Some(bytes),
            calls: None,
            outcome: Some("observed".into()),
            safe_code: None,
        });
    }
}

#[tauri::command]
pub(crate) fn plugin_performance_mode() -> bool {
    enabled()
}

fn parse_snapshot(snapshot_json: &str) -> Result<Snapshot, &'static str> {
    if snapshot_json.len() > MAX_BATCH_BYTES {
        return Err("pluginPerformanceBatchTooLarge");
    }
    let snapshot: Snapshot =
        serde_json::from_str(snapshot_json).map_err(|_| "pluginPerformanceBatchInvalid")?;
    if snapshot.schema_version != SCHEMA
        || snapshot.records.len() > MAX_RECORDS
        || snapshot.dropped > MAX_CALLS
        || snapshot
            .records
            .iter()
            .any(|record| !valid(record, "webview"))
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
        emit(&Record {
            schema_version: SCHEMA.into(),
            realm: "webview".into(),
            operation: "job".into(),
            stage: "truncated".into(),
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
        let decoded: Record = serde_json::from_value(good.clone()).unwrap();
        assert!(valid(&decoded, "webview"));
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
            assert!(serde_json::from_value::<Record>(invalid).is_err());
        }
        let mut invalid = good;
        invalid["providerId"] = serde_json::json!("secret/path");
        assert!(!valid(&serde_json::from_value(invalid).unwrap(), "webview"));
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
            "webview"
        ));
        invalid_epoch["epochReference"] = serde_json::json!("plugin-parquet:epoch-2");
        assert!(valid(
            &serde_json::from_value(invalid_epoch).unwrap(),
            "webview"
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
            "query",
            "nativeDispatch",
            Some("job-1"),
            Some(32),
            "observed",
        );
        assert_eq!(EMITTED.load(Ordering::Relaxed), before + 1);
        observe(
            Some(Instant::now()),
            "query",
            "nativeDispatch",
            Some("/private/secret.parquet"),
            Some(32),
            "observed",
        );
        assert_eq!(EMITTED.load(Ordering::Relaxed), before + 1);
    }

    #[test]
    fn one_terminal_worker_timing_is_reported_once_per_stage() {
        if !enabled() {
            return;
        }
        let snapshot = prisena_format_plugin_host::contract::grpc_wire::SubmissionSnapshot {
            worker_timing: Some(
                prisena_format_plugin_host::contract::grpc_wire::WorkerJobTiming {
                    execution_micros: Some(2_500),
                    finalization_micros: Some(200),
                    private_result_bytes: Some(64),
                },
            ),
            ..Default::default()
        };
        let before = EMITTED.load(Ordering::Relaxed);
        observe_worker_timing(&snapshot, "job-timing-test-1");
        observe_worker_timing(&snapshot, "job-timing-test-1");
        observe_worker_timing(&snapshot, "/private/secret.parquet");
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
