//! Explicit, bounded, data-free native timing output for the P02 local gate.
//! The application writes only validated records to its inherited stderr when
//! PRISENA_TRACE_PLUGIN_PERF is present at process startup.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use prisena_core::host_api::{
    MAX_PLUGIN_PERFORMANCE_BYTES as MAX_OBSERVED_BYTES, MAX_PLUGIN_PERFORMANCE_CALLS as MAX_CALLS,
    MAX_PLUGIN_PERFORMANCE_DURATION_MS as MAX_DURATION_MS,
    MAX_PLUGIN_PERFORMANCE_RECORDS as MAX_RECORDS, PLUGIN_PERFORMANCE_SCHEMA_V1 as SCHEMA,
    PluginPerformanceOperation as Operation, PluginPerformanceOutcome as Outcome,
    PluginPerformanceRealm as Realm, PluginPerformanceRecord, PluginPerformanceStage as Stage,
};

#[cfg(test)]
const MAX_BATCH_BYTES: usize = 2 * 1024 * 1024;
const PREFIX: &str = "prisena-plugin-performance ";
static ENABLED: OnceLock<bool> = OnceLock::new();
static COLLECTING: AtomicBool = AtomicBool::new(false);
static EMITTED: AtomicUsize = AtomicUsize::new(0);
static REPORTED_WIRE_JOBS: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();
static REPORTED_WORKER_STAGES: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();

pub(crate) fn stderr_enabled() -> bool {
    *ENABLED.get_or_init(|| std::env::var_os("PRISENA_TRACE_PLUGIN_PERF").is_some())
}

pub(crate) fn set_collecting(enabled: bool) {
    COLLECTING.store(enabled, Ordering::Release);
}
pub(crate) fn collecting() -> bool {
    stderr_enabled() || COLLECTING.load(Ordering::Relaxed)
}
fn deliver(
    owner: &str,
    record: &PluginPerformanceRecord,
    start: Option<Instant>,
    partial: bool,
    capture_calls: Option<u64>,
) {
    emit(record);
    if COLLECTING.load(Ordering::Relaxed) {
        let recorder = crate::performance_capture::recorder();
        let absolute = start.map(|start| {
            recorder
                .now_us()
                .saturating_sub(start.elapsed().as_micros().min(u64::MAX as u128) as u64)
        });
        let mut capture_record;
        let record = if let Some(calls) = capture_calls {
            capture_record = record.clone();
            capture_record.calls = Some(calls);
            &capture_record
        } else {
            record
        };
        recorder.ingest(owner, record, absolute, partial);
    }
}
pub(crate) fn emit_segment_record(
    record: &prisena_core::performance_capture::PerformanceSegmentRecordV1,
) {
    emit(&PluginPerformanceRecord {
        schema_version: SCHEMA.into(),
        realm: Realm::Webview,
        operation: record.operation,
        stage: record.stage,
        duration_ms: record.duration_ms,
        provider_id: record.provider_id.clone(),
        epoch_reference: record.epoch_reference.clone(),
        attempt_id: record.attempt_id.clone(),
        job_id: record.job_id.clone(),
        bytes: record.bytes,
        calls: record.calls,
        outcome: record.outcome,
        safe_code: record.safe_code,
    });
}
pub(crate) fn started() -> Option<Instant> {
    collecting().then(Instant::now)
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
}

fn emit(record: &PluginPerformanceRecord) {
    if !stderr_enabled() || !valid(record, record.realm) {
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
        write_v1_line(&marker, &mut std::io::stderr().lock());
        return;
    }
    write_v1_line(record, &mut std::io::stderr().lock());
}
fn write_v1_line(record: &PluginPerformanceRecord, writer: &mut impl std::io::Write) {
    if let Ok(json) = serde_json::to_string(record) {
        let _ = writeln!(writer, "{PREFIX}{json}");
    }
}

pub(crate) fn observe(
    started: Option<Instant>,
    owner: &str,
    operation: Operation,
    stage: Stage,
    job_id: Option<&str>,
    bytes: Option<u64>,
    outcome: Outcome,
) {
    if !collecting() {
        return;
    }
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
    deliver(owner, &record, Some(started), false, None);
}

pub(crate) fn observe_vault_wait(
    started: Option<Instant>,
    duration_ms: f64,
    owner: &str,
    operation: Operation,
    job_id: Option<&str>,
    outcome: Outcome,
) {
    if !collecting() {
        return;
    }
    let Some(started) = started else { return };
    deliver(
        owner,
        &PluginPerformanceRecord {
            schema_version: SCHEMA.into(),
            realm: Realm::NativeHost,
            operation,
            stage: Stage::VaultWait,
            duration_ms,
            provider_id: None,
            epoch_reference: None,
            attempt_id: None,
            job_id: job_id.map(str::to_owned),
            bytes: None,
            calls: Some(1),
            outcome: Some(outcome),
            safe_code: None,
        },
        Some(started),
        false,
        None,
    );
}

/// One watched Job's whole Host watch, emitted once at its terminal event:
/// the elapsed time from dispatch to the terminal reading and the number of
/// batched readings that covered the Job.
pub(crate) fn observe_watch(
    started: Option<Instant>,
    owner: &str,
    job_id: &str,
    readings: u64,
    outcome: Outcome,
) {
    if !collecting() {
        return;
    }
    let Some(started) = started else { return };
    deliver(
        owner,
        &PluginPerformanceRecord {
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
        },
        Some(started),
        false,
        Some(readings),
    );
}

/// Diagnostic-only Worker durations arrive with a terminal snapshot. The
/// public Host Job handle correlates them to the WebView without interpreting
/// them as admission, publication or cancellation facts.
pub(crate) fn observe_worker_timing(
    snapshot: &prisena_format_plugin_host::contract::grpc_wire::JobSnapshot,
    host_job_id: &str,
    owner: &str,
    binding: Option<&prisena_core::WorkerPresentationBinding>,
) {
    if !collecting() || !safe_id(host_job_id) {
        return;
    }
    let Some(timing) = &snapshot.worker_timing else {
        return;
    };
    for record in worker_timing_records(timing, host_job_id) {
        if stderr_enabled() {
            let seen = REPORTED_WORKER_STAGES.get_or_init(|| Mutex::new(BTreeSet::new()));
            if let Ok(mut records) = seen.lock() {
                let key = format!("{host_job_id}:{:?}", record.stage);
                if records.len() < MAX_RECORDS * 2 && records.insert(key) {
                    drop(records);
                    emit(&record);
                }
            }
        }
        if COLLECTING.load(Ordering::Relaxed) {
            let record = capture_worker_record(record, snapshot, binding);
            crate::performance_capture::recorder().ingest(owner, &record, None, false);
        }
    }
}

fn capture_worker_record(
    mut record: PluginPerformanceRecord,
    snapshot: &prisena_format_plugin_host::contract::grpc_wire::JobSnapshot,
    binding: Option<&prisena_core::WorkerPresentationBinding>,
) -> PluginPerformanceRecord {
    use prisena_core::performance_capture::PluginPerformanceCode as Code;
    use prisena_format_plugin_host::contract::grpc_wire::JobState;
    record.outcome = Some(match JobState::try_from(snapshot.state) {
        Ok(JobState::Failed) => Outcome::Failed,
        Ok(JobState::Canceled) => Outcome::Canceled,
        _ => Outcome::Observed,
    });
    record.safe_code = snapshot
        .failure
        .as_ref()
        .and_then(|failure| failure.code.as_deref())
        .map(|code| {
            <Code as serde::Deserialize>::deserialize(serde::de::value::StrDeserializer::<
                serde::de::value::Error,
            >::new(code))
            .unwrap_or(Code::OtherFailure)
        });
    if let Some(binding) = binding {
        record.provider_id = Some(binding.worker_group_id.clone());
        record.epoch_reference = Some(binding.epoch_reference.clone());
    }
    record
}

pub(crate) fn elapsed_if_collecting(start: Option<Instant>) -> f64 {
    if collecting() {
        start.map_or(0.0, |s| s.elapsed().as_secs_f64() * 1000.0)
    } else {
        0.0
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
    owner: &str,
    provider_id: &str,
    host_job_id: &str,
    counts: prisena_format_plugin_host::WorkerWireCounts,
    epoch_reference: Option<&str>,
) {
    if !collecting() || !safe_id(provider_id) || !safe_id(host_job_id) {
        return;
    }
    let stderr_fresh = if stderr_enabled() {
        let seen = REPORTED_WIRE_JOBS.get_or_init(|| Mutex::new(BTreeSet::new()));
        seen.lock()
            .is_ok_and(|mut s| s.len() < MAX_RECORDS * 2 && s.insert(host_job_id.to_owned()))
    } else {
        false
    };
    for (stage, bytes) in [
        (Stage::ControlReadTotal, counts.control_read_bytes),
        (Stage::ControlWrittenTotal, counts.control_written_bytes),
        (Stage::BulkReadTotal, counts.bulk_read_bytes),
        (Stage::BulkWrittenTotal, counts.bulk_written_bytes),
    ] {
        let record = PluginPerformanceRecord {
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
        };
        if stderr_fresh {
            emit(&record)
        }
        if COLLECTING.load(Ordering::Relaxed) {
            let recorder = crate::performance_capture::recorder();
            let now = recorder.now_us();
            let mut record = record;
            record.epoch_reference = epoch_reference.map(str::to_owned);
            recorder.ingest(owner, &record, Some(now), !counts.complete);
        }
    }
}

#[cfg(test)]
fn parse_snapshot(
    snapshot_json: &str,
) -> Result<prisena_core::host_api::PluginPerformanceSnapshot, &'static str> {
    if snapshot_json.len() > MAX_BATCH_BYTES {
        return Err("pluginPerformanceBatchTooLarge");
    }
    let snapshot: prisena_core::host_api::PluginPerformanceSnapshot =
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sink_probe_record() -> PluginPerformanceRecord {
        PluginPerformanceRecord {
            schema_version: SCHEMA.into(),
            realm: Realm::NativeHost,
            operation: Operation::Query,
            stage: Stage::NativeDispatch,
            duration_ms: 1.0,
            provider_id: None,
            epoch_reference: None,
            attempt_id: None,
            job_id: None,
            bytes: None,
            calls: Some(1),
            outcome: Some(Outcome::Observed),
            safe_code: None,
        }
    }
    #[test]
    fn v1_broken_stderr_cannot_panic_or_change_an_observation() {
        struct Broken;
        impl std::io::Write for Broken {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        write_v1_line(&sink_probe_record(), &mut Broken);
    }
    #[test]
    #[ignore = "local release production Host gate microbenchmark"]
    fn observability_host_off_microbaseline() {
        use prisena_format_plugin_host::contract::performance_baseline::*;
        use prisena_format_plugin_host::contract::performance_micro_series as bench;
        assert!(
            !stderr_enabled(),
            "launch in a fresh process with V1 absent"
        );
        set_collecting(false);
        let _ = collecting();
        let snapshot = prisena_format_plugin_host::contract::grpc_wire::JobSnapshot::default();
        let counts = prisena_format_plugin_host::WorkerWireCounts::default();
        let before = EMITTED.load(Ordering::Relaxed);
        let series = vec![
            bench!(
                PerformanceBaselineProducerV1::NativeHost,
                PerformanceBaselineMetricV1::HostCollecting,
                PerformanceBaselineModeV1::Off,
                100_000,
                || collecting(),
                || false
            ),
            bench!(
                PerformanceBaselineProducerV1::NativeHost,
                PerformanceBaselineMetricV1::HostStarted,
                PerformanceBaselineModeV1::Off,
                100_000,
                || started(),
                || None::<Instant>
            ),
            bench!(
                PerformanceBaselineProducerV1::NativeHost,
                PerformanceBaselineMetricV1::HostObserve,
                PerformanceBaselineModeV1::Off,
                100_000,
                || observe(
                    std::hint::black_box(None::<Instant>),
                    "owner",
                    Operation::Query,
                    Stage::NativeDispatch,
                    None,
                    None,
                    Outcome::Observed
                ),
                || {
                    let _ = std::hint::black_box(None::<Instant>);
                }
            ),
            bench!(
                PerformanceBaselineProducerV1::NativeHost,
                PerformanceBaselineMetricV1::HostWorkerTiming,
                PerformanceBaselineModeV1::Off,
                100_000,
                || observe_worker_timing(std::hint::black_box(&snapshot), "job", "owner", None),
                || ()
            ),
            bench!(
                PerformanceBaselineProducerV1::NativeHost,
                PerformanceBaselineMetricV1::HostWireCounts,
                PerformanceBaselineModeV1::Off,
                100_000,
                || observe_wire_counts("owner", "provider", "job", counts, None),
                || ()
            ),
        ];
        assert_eq!(EMITTED.load(Ordering::Relaxed), before);
        println!(
            "prisena-performance-baseline {}",
            baseline_line(series).unwrap()
        );
    }
    #[test]
    #[ignore = "same executable fresh Off/On processes; parent drains stderr"]
    fn observability_v1_stderr_microbaseline() {
        use prisena_format_plugin_host::contract::performance_baseline::*;
        use prisena_format_plugin_host::contract::performance_micro_series as bench;
        set_collecting(false);
        let on = stderr_enabled();
        let record = sink_probe_record();
        let before = EMITTED.load(Ordering::Relaxed);
        let mode = if on {
            PerformanceBaselineModeV1::StderrOnly
        } else {
            PerformanceBaselineModeV1::Off
        };
        // Exactly 768 emissions while On; below the 2048 V1 lifetime budget.
        let series = bench!(
            PerformanceBaselineProducerV1::NativeHost,
            PerformanceBaselineMetricV1::V1StderrSink,
            mode,
            32,
            || emit(&record),
            || ()
        );
        assert_eq!(
            EMITTED.load(Ordering::Relaxed) - before,
            if on { 768 } else { 0 }
        );
        println!(
            "prisena-performance-baseline {}",
            baseline_line(vec![series]).unwrap()
        );
    }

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
            serde_json::json!({"sql": "SELECT secret FROM data", "captureProfile": {"runtimeMetrics": "collect"}}),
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
            serde_json::json!({"sql": "SELECT secret FROM data", "captureProfile": {"runtimeMetrics": "collect"}}),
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

    static EMISSION_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn explicit_native_mode_emits_only_validated_records() {
        let _guard = EMISSION_TEST_LOCK.lock().unwrap();
        if !stderr_enabled() {
            return;
        }
        let before = EMITTED.load(Ordering::Relaxed);
        observe(
            Some(Instant::now()),
            "main",
            Operation::Query,
            Stage::NativeDispatch,
            Some("job-1"),
            Some(32),
            Outcome::Observed,
        );
        assert_eq!(EMITTED.load(Ordering::Relaxed), before + 1);
        observe(
            Some(Instant::now()),
            "main",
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
        let _guard = EMISSION_TEST_LOCK.lock().unwrap();
        if !stderr_enabled() {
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
        observe_worker_timing(&snapshot, "job-timing-test-1", "main", None);
        observe_worker_timing(&snapshot, "job-timing-test-1", "main", None);
        observe_worker_timing(&snapshot, "/private/secret.parquet", "main", None);
        assert_eq!(EMITTED.load(Ordering::Relaxed), before + 12);
    }

    #[test]
    fn absent_worker_timing_does_not_consume_a_later_stage_observation() {
        let _guard = EMISSION_TEST_LOCK.lock().unwrap();
        if !stderr_enabled() {
            return;
        }
        let mut snapshot = prisena_format_plugin_host::contract::grpc_wire::JobSnapshot::default();
        let before = EMITTED.load(Ordering::Relaxed);
        observe_worker_timing(&snapshot, "job-later-stage", "main", None);
        snapshot.worker_timing = Some(Default::default());
        observe_worker_timing(&snapshot, "job-later-stage", "main", None);
        assert_eq!(EMITTED.load(Ordering::Relaxed), before);
        snapshot.worker_timing.as_mut().unwrap().open_read_micros = Some(0);
        observe_worker_timing(&snapshot, "job-later-stage", "main", None);
        observe_worker_timing(&snapshot, "job-later-stage", "main", None);
        assert_eq!(EMITTED.load(Ordering::Relaxed), before + 1);
        snapshot
            .worker_timing
            .as_mut()
            .unwrap()
            .query_execute_micros = Some(500);
        observe_worker_timing(&snapshot, "job-later-stage", "main", None);
        observe_worker_timing(&snapshot, "job-later-stage", "main", None);
        assert_eq!(EMITTED.load(Ordering::Relaxed), before + 2);
    }

    #[test]
    fn cumulative_wire_counts_are_reported_once_for_the_plugin_process() {
        let _guard = EMISSION_TEST_LOCK.lock().unwrap();
        if !stderr_enabled() {
            return;
        }
        let counts = prisena_format_plugin_host::WorkerWireCounts {
            complete: true,
            control_read_bytes: 10,
            control_written_bytes: 20,
            bulk_read_bytes: 30,
            bulk_written_bytes: 40,
        };
        let before = EMITTED.load(Ordering::Relaxed);
        observe_wire_counts(
            "main",
            "prisena.plugin.parquet.v1",
            "job-wire-test-1",
            counts,
            None,
        );
        observe_wire_counts(
            "main",
            "prisena.plugin.parquet.v1",
            "job-wire-test-1",
            counts,
            None,
        );
        observe_wire_counts("main", "/private/secret", "job-wire-test-2", counts, None);
        assert_eq!(EMITTED.load(Ordering::Relaxed), before + 4);
    }
    #[test]
    fn capture_worker_outcomes_and_exact_epoch_keep_stderr_projection_unchanged() {
        use prisena_format_plugin_host::contract::grpc_wire::{
            JobSnapshot, JobState, WorkerJobTiming,
        };
        let timing = WorkerJobTiming {
            execution_micros: Some(500),
            ..Default::default()
        };
        let binding = prisena_core::WorkerPresentationBinding {
            worker_group_id: "plugin-parquet".into(),
            entry_reference: "entry-1".into(),
            epoch_reference: "epoch-old".into(),
        };
        for (state, outcome) in [
            (JobState::Failed, Outcome::Failed),
            (JobState::Canceled, Outcome::Canceled),
            (JobState::Succeeded, Outcome::Observed),
        ] {
            let snapshot = JobSnapshot {
                state: state as i32,
                ..Default::default()
            };
            let legacy = worker_timing_records(&timing, "job-1").next().unwrap();
            assert_eq!(legacy.outcome, Some(Outcome::Observed));
            assert_eq!(legacy.provider_id, None);
            let capture = capture_worker_record(legacy, &snapshot, Some(&binding));
            assert_eq!(capture.outcome, Some(outcome));
            assert_eq!(capture.provider_id.as_deref(), Some("plugin-parquet"));
            assert_eq!(capture.epoch_reference.as_deref(), Some("epoch-old"));
        }
    }
}
