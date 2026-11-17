//! Explicit local probes through the production confined Session/Job path.
//! No GUI, OS cache flush, source text or raw identities enter their output.
use super::spawned_worker::{one_spawned_worker_at_a_time, worker_binary, worker_children};
use super::*;
use datafusion::arrow::array::{Array, Int64Array};
use prisena_core::performance_capture::{
    PerformanceCaptureControlRequestV1 as Control, PerformanceCapturePhaseV1 as Phase,
    PerformancePlacementV1,
};
use prisena_core::performance_recorder::{MonotonicPerformanceClock, PerformanceRecorder};
use prisena_format_plugin_contract::performance_baseline::*;
use prisena_format_plugin_contract::{QuerySettingValueV1, default_query_settings_v1};
use prisena_model::document::OpenDocumentResultV1;
use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex};
use std::thread::JoinHandle;
#[derive(Default)]
struct PumpState {
    active: bool,
    stop: bool,
    jobs: BTreeMap<(u64, String), u8>,
}
type PumpSignal = Arc<(Mutex<PumpState>, Condvar)>;

const OWNER: &str = "window-spawned";
const SQL: &str = "SELECT COUNT(*) AS n, SUM(c000) AS total FROM data";
fn require_phase(recorder: &PerformanceRecorder, mode: PerformanceBaselineModeV1) {
    let expected = match mode {
        PerformanceBaselineModeV1::Off => Phase::Off,
        PerformanceBaselineModeV1::Recording => Phase::Recording,
        PerformanceBaselineModeV1::Watching => Phase::Watching,
        _ => unreachable!(),
    };
    assert_eq!(
        recorder.view(OWNER, false).phase,
        expected,
        "samples cannot cross capture cutoff"
    );
}

fn ingest(
    recorder: &PerformanceRecorder,
    inputs: Vec<prisena_format_plugin_host::WorkerDiagnosticObservation>,
) -> Vec<(u64, String, u8)> {
    if inputs.is_empty() {
        return vec![];
    }
    let before = prisena_format_plugin_host::diagnostic_monotonic_ns();
    let now = recorder.now_us();
    let after = prisena_format_plugin_host::diagnostic_monotonic_ns();
    let valid = before != 0 && after >= before;
    let anchor = before.saturating_add(after.saturating_sub(before) / 2);
    let mut observed = vec![];
    for mut input in inputs {
        input.clock_proved &= valid;
        if input.clock_proved
            && let Some(error) = input.clock_uncertainty_us.as_mut()
        {
            *error = error.saturating_add(after.saturating_sub(before).div_ceil(1000));
        }
        use prisena_format_plugin_contract::worker_diagnostics::{Edge, Stage};
        if input.clock_proved
            && input.owner == OWNER
            && input.record.edge == Edge::End
            && input.record.flags == 0
        {
            let flag = match input.record.stage {
                Stage::Finalize => 1,
                Stage::QueryExecute | Stage::OpenDocument => 2,
                _ => 0,
            };
            if flag != 0
                && let Some(job) = input.job.as_ref()
            {
                observed.push((input.generation, job.clone(), flag));
            }
        }
        if input.clock_proved
            && input.owner == OWNER
            && input.record.edge == Edge::Summary
            && input.record.flags == 0
        {
            let flag = match input.record.stage {
                Stage::QueryReservation => 4,
                Stage::CohortReservation => 8,
                _ => 0,
            };
            if flag != 0
                && let Some(job) = input.job.as_ref()
            {
                observed.push((input.generation, job.clone(), flag));
            }
        }
        recorder.ingest_worker_stream(input, anchor, now);
    }
    observed
}
fn apply_gate(recorder: &PerformanceRecorder) {
    let (revision, capture) = recorder.worker_gate_view();
    let tail = match capture {
        Some((owner, generation)) => prisena_format_plugin_host::set_worker_diagnostic_capture(
            Some(&owner),
            generation,
            revision,
        ),
        None => prisena_format_plugin_host::set_worker_diagnostic_capture(None, 0, revision),
    };
    let _ = ingest(recorder, tail);
    prisena_format_plugin_host::set_wire_counting(recorder.collecting());
}
struct Pump {
    signal: PumpSignal,
    thread: Option<JoinHandle<()>>,
}
impl Pump {
    fn start(recorder: Arc<PerformanceRecorder>) -> Self {
        let signal: PumpSignal = Arc::new((Mutex::new(PumpState::default()), Condvar::new()));
        let shared = signal.clone();
        let thread = std::thread::spawn(move || {
            loop {
                let mut state = shared.0.lock().unwrap();
                while !state.active && !state.stop {
                    state = shared.1.wait(state).unwrap();
                }
                if state.stop {
                    break;
                }
                drop(state);
                if recorder.collecting() {
                    let jobs = ingest(
                        &recorder,
                        prisena_format_plugin_host::drain_worker_diagnostics(),
                    );
                    let mut state = shared.0.lock().unwrap();
                    for (generation, job, flag) in jobs {
                        assert!(
                            state.jobs.len() < 256
                                || state.jobs.contains_key(&(generation, job.clone()))
                        );
                        *state.jobs.entry((generation, job)).or_default() |= flag;
                    }
                    shared.1.notify_all();
                }
                if recorder.has_deadlines() {
                    let sequence = recorder.sequence();
                    recorder.tick();
                    if sequence != recorder.sequence() {
                        apply_gate(&recorder);
                    }
                }
                let state = shared.0.lock().unwrap();
                if !state.stop {
                    drop(
                        shared
                            .1
                            .wait_timeout(state, Duration::from_millis(100))
                            .unwrap(),
                    );
                }
            }
        });
        Self {
            signal,
            thread: Some(thread),
        }
    }
    fn active(&self, active: bool) {
        let mut state = self.signal.0.lock().unwrap();
        state.active = active;
        if active {
            state.jobs.clear();
        }
        self.signal.1.notify_all();
    }
    fn require_tail(&self, recorder: &PerformanceRecorder, job: &str, required: u8) {
        let Some((_, generation)) = recorder.active_identity() else {
            return;
        };
        let mut state = self.signal.0.lock().unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !state
            .jobs
            .get(&(generation, job.into()))
            .is_some_and(|flags| flags & required == required)
        {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .expect("proved complete Worker scope missing");
            state = self.signal.1.wait_timeout(state, remaining).unwrap().0;
        }
    }
}
impl Drop for Pump {
    fn drop(&mut self) {
        self.signal.0.lock().unwrap().stop = true;
        self.signal.1.notify_all();
        self.thread.take().unwrap().join().unwrap();
    }
}
fn begin(recorder: &PerformanceRecorder, mode: PerformanceBaselineModeV1) {
    match mode {
        PerformanceBaselineModeV1::Off => assert_eq!(recorder.view(OWNER, false).phase, Phase::Off),
        PerformanceBaselineModeV1::Recording => recorder
            .control(
                OWNER,
                Control::Record {
                    extend_until_jobs_settle: false,
                },
            )
            .unwrap(),
        PerformanceBaselineModeV1::Watching => recorder.control(OWNER, Control::Watch).unwrap(),
        _ => panic!("only capture arms are measured"),
    }
    apply_gate(recorder);
    // Existing live Workers receive Begin and prove the shared clock outside
    // sample timing. Fresh cold Workers instead use bootstrap generation.
    if mode != PerformanceBaselineModeV1::Off {
        std::thread::sleep(Duration::from_millis(200));
    }
}
fn finish(
    recorder: &PerformanceRecorder,
    mode: PerformanceBaselineModeV1,
    file: &str,
) -> Option<PerformanceBaselineCaptureCoverageV1> {
    if mode == PerformanceBaselineModeV1::Off {
        return None;
    }
    if mode == PerformanceBaselineModeV1::Watching {
        let generation = recorder.view(OWNER, false).capture_generation;
        recorder
            .control(
                OWNER,
                Control::SaveWatch {
                    capture_generation: generation,
                },
            )
            .unwrap();
    } else {
        recorder.control(OWNER, Control::Stop).unwrap();
    }
    apply_gate(recorder);
    let deadline = Instant::now() + Duration::from_secs(3);
    let token = loop {
        let state = recorder.view(OWNER, false);
        if let Some(token) = state.capture_token {
            break token;
        }
        assert!(Instant::now() < deadline, "bounded recorder finalization");
        std::thread::sleep(Duration::from_millis(20));
    };
    let frozen = recorder.frozen(OWNER, &token).unwrap();
    use prisena_core::host_api::PluginPerformanceStage as S;
    for stage in [
        S::WorkerPhaseFinalize,
        if file.starts_with("warm") {
            S::WorkerPhaseQueryExecute
        } else {
            S::WorkerPhaseOpenDocument
        },
    ] {
        let complete_jobs: std::collections::BTreeSet<_> = frozen
            .records
            .iter()
            .filter(|r| {
                r.realm == prisena_core::host_api::PluginPerformanceRealm::Worker
                    && r.stage == stage
                    && r.placement == PerformancePlacementV1::Placed
                    && r.lane_partial != Some(true)
                    && r.code
                        == Some(prisena_core::performance_capture::PluginPerformanceCode::Available)
            })
            .map(|r| (r.window, r.epoch, r.job))
            .collect();
        assert_eq!(
            complete_jobs.len(),
            14,
            "every measured and warmup Job needs an accepted proved complete scope"
        );
    }
    let c = frozen.preview.coverage;
    use PerformanceBaselineCoverageKindV1 as K;
    let result = PerformanceBaselineCaptureCoverageV1 {
        counters: [
            (K::RateLimited, c.rate_limited),
            (K::QuotaExceeded, c.quota_exceeded),
            (K::Invalid, c.invalid),
            (K::Duplicate, c.duplicate),
            (K::LocalOverflow, c.local_overflow),
            (K::AfterCutoff, c.after_cutoff),
            (K::IdentityOverflow, c.identity_overflow),
            (K::MissingSegments, c.missing_segments),
            (K::ClosedRealms, c.closed_realms),
            (K::MissingFinal, c.missing_final),
            (K::WorkerTailUnavailable, c.worker_tail_unavailable),
            (K::ExportOmitted, c.export_omitted),
            (K::ReportOmittedRows, c.report_omitted_rows as u64),
            (K::SummaryOmittedRows, c.summary_omitted_rows as u64),
            (K::ProjectionOmitted, c.projection_omitted),
            (K::SkippedEntries, c.skipped_entries),
            (
                K::SkippedEntriesSaturated,
                u64::from(c.skipped_entries_saturated),
            ),
            (K::OtherOwnerRecords, c.other_owner_records),
            (K::OutsideWindow, c.outside_window),
            (K::UnalignedWindow, c.unaligned_window),
        ]
        .into_iter()
        .map(|(kind, count)| PerformanceBaselineCoverageCountV1 { kind, count })
        .collect(),
        partial_records: frozen
            .records
            .iter()
            .filter(|r| {
                r.lane_partial == Some(true)
                    || matches!(r.code,
            Some(prisena_core::performance_capture::PluginPerformanceCode::Partial |
                prisena_core::performance_capture::PluginPerformanceCode::MissingBegin |
                prisena_core::performance_capture::PluginPerformanceCode::MissingEnd |
                prisena_core::performance_capture::PluginPerformanceCode::StillRunningAtCutoff))
            })
            .count() as u32,
        unplaced_records: frozen
            .records
            .iter()
            .filter(|r| r.placement == PerformancePlacementV1::Unplaced)
            .count() as u32,
        unaligned_records: frozen
            .records
            .iter()
            .filter(|r| r.placement == PerformancePlacementV1::Unaligned)
            .count() as u32,
        max_clock_uncertainty_us: frozen
            .clocks
            .iter()
            .filter_map(|c| c.uncertainty_us)
            .max()
            .unwrap_or(0),
    };
    if let Some(directory) = std::env::var_os("PRISENA_BASELINE_CAPTURE_DIRECTORY") {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let bytes = prisena_core::performance_capture_file::encode(
            &frozen.records,
            &frozen.preview,
            frozen.environment,
            frozen.clocks,
            frozen.facts,
        )
        .unwrap();
        let mut output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(PathBuf::from(directory).join(file))
            .unwrap();
        output.write_all(&bytes).unwrap();
    }
    if mode == PerformanceBaselineModeV1::Watching {
        recorder.control(OWNER, Control::Stop).unwrap();
    }
    recorder
        .control(
            OWNER,
            Control::Discard {
                capture_token: token,
            },
        )
        .unwrap();
    apply_gate(recorder);
    Some(result)
}
async fn terminal_push(w: &Workbench, job: &str) -> JobSnapshot {
    let binding = w.job_worker(job).unwrap();
    let mut changes = w.worker_job_changes(&binding).unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
    loop {
        changes.borrow_and_update();
        if let Some(snapshot) = w.poll_job(job).unwrap()
            && matches!(
                state(&snapshot),
                JobState::Succeeded | JobState::Failed | JobState::Canceled
            )
        {
            return snapshot;
        }
        tokio::time::timeout_at(deadline, changes.changed())
            .await
            .unwrap()
            .unwrap();
    }
}
fn elapsed(start: Instant) -> u64 {
    start.elapsed().as_nanos().min(9_000_000_000_000) as u64
}
fn sample(block: PerformanceBaselineBlockV1, elapsed_ns: u64) -> PerformanceBaselineSampleV1 {
    PerformanceBaselineSampleV1 {
        block,
        iterations: 1,
        elapsed_ns,
        baseline_ns: None,
        outcome: PerformanceBaselineOutcomeV1::Succeeded,
        partial: false,
        dropped_records: 0,
    }
}
fn open(
    h: &HostedPlugin,
    fixture: &std::path::Path,
    runtime: &tokio::runtime::Runtime,
    recorder: &PerformanceRecorder,
) -> (String, u64, u64, String, Instant) {
    let start = Instant::now();
    h.workbench
        .accept_local_source(
            "parquet.open.v1",
            "baseline-open",
            LocalSourceSelection::StandaloneFile(fixture),
        )
        .unwrap();
    let job = h
        .workbench
        .submit_job(
            "parquet.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: "baseline-open".into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    recorder.job_started(OWNER, &job);
    let snapshot = runtime.block_on(terminal_push(&h.workbench, &job));
    let terminal = elapsed(start);
    recorder.job_settled(OWNER, &job);
    assert_eq!(state(&snapshot), JobState::Succeeded);
    let start = Instant::now();
    let result = h.workbench.fetch_result(&job).unwrap().unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
    document.validate().unwrap();
    let receipt = h
        .workbench
        .accept_decoded_result(&job, snapshot.result.unwrap())
        .unwrap();
    let session = receipt.attachment.unwrap().session_handle;
    let claimed_at = Instant::now();
    let claim = claimed_at.duration_since(start).as_nanos() as u64;
    (session, terminal, claim, job, claimed_at)
}
fn query(
    h: &HostedPlugin,
    session: &str,
    runtime: &tokio::runtime::Runtime,
    recorder: &PerformanceRecorder,
) -> (u64, u64, String) {
    let declaration = h
        .workbench
        .session_query_declaration("parquet.query", session)
        .unwrap();
    let mut settings = default_query_settings_v1(&declaration);
    for s in &mut settings.values {
        match s {
            QuerySettingValueV1::Integer { key, value } if key == "queryEngine.executorThreads" => {
                *value = 2
            }
            QuerySettingValueV1::Integer { key, value }
                if key == "queryEngine.targetPartitions" =>
            {
                *value = 1
            }
            _ => {}
        }
    }
    let policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1 {
            query_execution_seconds: Some(120),
            ..Default::default()
        },
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap();
    let payload = PrivateFormatPayload::new(
        serde_json::to_vec(
            &serde_json::json!({"sql": SQL, "captureProfile": {"runtimeMetrics": "collect"}}),
        )
        .unwrap(),
    )
    .unwrap();
    let start = Instant::now();
    let prepared = h
        .workbench
        .prepare_session_query_with_settings("parquet.query", session, payload, settings, policy)
        .unwrap();
    let job = h.workbench.submit_prepared(prepared).unwrap();
    recorder.job_started(OWNER, &job);
    let snapshot = runtime.block_on(terminal_push(&h.workbench, &job));
    let terminal = elapsed(start);
    recorder.job_settled(OWNER, &job);
    assert_eq!(state(&snapshot), JobState::Succeeded);
    let start = Instant::now();
    let result = h.workbench.fetch_result(&job).unwrap().unwrap();
    let (_, _, batches) = decode_frame(&result.private_result);
    let batch = batches.first().unwrap();
    let count = batch
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    let total = batch
        .column(1)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert_eq!(count.value(0), 96_000);
    assert_eq!(total.value(0), 31 * 95_999 * 96_000 / 2);
    h.workbench
        .accept_decoded_result(&job, snapshot.result.unwrap())
        .unwrap();
    let result = elapsed(start);
    (terminal, result, job)
}
fn merge_coverage(
    target: &mut Option<PerformanceBaselineCaptureCoverageV1>,
    next: Option<PerformanceBaselineCaptureCoverageV1>,
) {
    if let Some(n) = next {
        let t = target.get_or_insert_with(Default::default);
        for counter in n.counters {
            if let Some(existing) = t.counters.iter_mut().find(|c| c.kind == counter.kind) {
                existing.count += counter.count;
            } else {
                t.counters.push(counter);
            }
        }
        t.partial_records += n.partial_records;
        t.unplaced_records += n.unplaced_records;
        t.unaligned_records += n.unaligned_records;
        t.max_clock_uncertainty_us = t.max_clock_uncertainty_us.max(n.max_clock_uncertainty_us);
    }
}
#[test]
#[ignore = "balanced real release Worker warm Query and process-cold Open baselines"]
fn observability_spawned_baselines() {
    let _serial = one_spawned_worker_at_a_time();
    let fixture = PathBuf::from(std::env::var_os("PRISENA_BASELINE_FIXTURE").unwrap());
    // Footer/schema validation is untimed and bounded by this disposable fixture.
    let reader =
        datafusion::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(
            std::fs::File::open(&fixture).unwrap(),
        )
        .unwrap();
    assert_eq!(reader.metadata().file_metadata().num_rows(), 96_000);
    assert_eq!(reader.metadata().num_row_groups(), 96);
    assert_eq!(reader.schema().fields().len(), 128);
    for field in reader.schema().fields() {
        assert_eq!(
            field.data_type(),
            &datafusion::arrow::datatypes::DataType::Int32
        );
    }
    drop(reader);
    let workload = std::env::var("PRISENA_BASELINE_WORKLOAD").unwrap();
    assert!(workload == "warm" || workload == "cold");
    let recorder = Arc::new(PerformanceRecorder::new(Arc::new(
        MonotonicPerformanceClock::default(),
    )));
    let pump = Pump::start(recorder.clone());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut series = vec![];
    let on = match std::env::var("PRISENA_BASELINE_CAPTURE_MODE")
        .unwrap()
        .as_str()
    {
        "recording" => PerformanceBaselineModeV1::Recording,
        "watching" => PerformanceBaselineModeV1::Watching,
        _ => panic!("closed capture mode"),
    };
    let modes = [PerformanceBaselineModeV1::Off, on];
    let metrics = if workload == "warm" {
        vec![
            PerformanceBaselineMetricV1::WarmQueryTerminal,
            PerformanceBaselineMetricV1::WarmQueryResult,
        ]
    } else {
        vec![
            PerformanceBaselineMetricV1::ColdSpawnReady,
            PerformanceBaselineMetricV1::ColdOpenTerminal,
            PerformanceBaselineMetricV1::ColdOpenClaim,
            PerformanceBaselineMetricV1::ColdOpenTotal,
        ]
    };
    let mut resolution = u64::MAX;
    for _ in 0..1024 {
        let start = Instant::now();
        let n = elapsed(start);
        if n != 0 {
            resolution = resolution.min(n);
        }
    }
    assert!(resolution <= 1_000_000_000);
    for mode in modes {
        for metric in &metrics {
            series.push(PerformanceBaselineSeriesV1 {
                producer: PerformanceBaselineProducerV1::SpawnedHost,
                metric: *metric,
                mode,
                clock_resolution_ns: None,
                timer_pair_min_ns: resolution,
                capture_coverage: None,
                samples: vec![],
            });
        }
    }
    let warm = if workload == "warm" {
        Some(HostedPlugin::spawn("parquet"))
    } else {
        None
    };
    let session = warm
        .as_ref()
        .map(|h| open(h, &fixture, &runtime, &recorder).0);
    let identity = warm.as_ref().map(|h| {
        (
            worker_children(&worker_binary()),
            h.connection.process_epoch().map(str::to_owned),
        )
    });
    // A fresh invocation balances Off around this one capture condition.
    for (block, mode) in [
        (
            PerformanceBaselineBlockV1::A1,
            PerformanceBaselineModeV1::Off,
        ),
        (PerformanceBaselineBlockV1::B1, on),
        (PerformanceBaselineBlockV1::B2, on),
        (
            PerformanceBaselineBlockV1::A2,
            PerformanceBaselineModeV1::Off,
        ),
    ] {
        begin(&recorder, mode);
        pump.active(mode != PerformanceBaselineModeV1::Off);
        let mut block_jobs = Vec::with_capacity(14);
        // Keep parked, healthy endpoints alive until freeze. Worker shutdown
        // then lies outside its measured Job observation interval; genuine
        // closure before park remains visible and fails this experiment.
        let mut parked_endpoints = Vec::with_capacity(14);
        for index in 0..14 {
            require_phase(&recorder, mode);
            let measured = index >= 2;
            let pacing = Instant::now();
            let values = if let Some(h) = warm.as_ref() {
                let (t, r, job) = query(h, session.as_ref().unwrap(), &runtime, &recorder);
                require_phase(&recorder, mode);
                block_jobs.push(job);
                assert_eq!(
                    &worker_children(&worker_binary()),
                    &identity.as_ref().unwrap().0
                );
                assert_eq!(
                    h.connection.process_epoch(),
                    identity.as_ref().unwrap().1.as_deref()
                );
                vec![t, r]
            } else {
                let total = Instant::now();
                let h = HostedPlugin::spawn("parquet");
                let spawn = elapsed(total);
                let (_, terminal, claim, job, claimed_at) = open(&h, &fixture, &runtime, &recorder);
                let total = claimed_at.duration_since(total).as_nanos() as u64;
                require_phase(&recorder, mode);
                pump.require_tail(&recorder, &job, 3);
                if mode != PerformanceBaselineModeV1::Off {
                    let endpoint = h
                        .connection
                        .diagnostic_endpoint()
                        .expect("a cold On sample needs diagnostics");
                    assert!(
                        endpoint.counters().open,
                        "diagnostics must be healthy before the explicit post-Job cutoff"
                    );
                    assert!(
                        endpoint.set_generation(0),
                        "the Host receiver must acknowledge its parked read set"
                    );
                    assert!(endpoint.counters().parked && endpoint.counters().open);
                    let _ = ingest(
                        &recorder,
                        prisena_format_plugin_host::drain_worker_diagnostics(),
                    );
                    parked_endpoints.push(endpoint);
                }
                drop(h);
                assert!(
                    worker_children(&worker_binary()).is_empty(),
                    "every cold Worker is reaped"
                );
                vec![spawn, terminal, claim, total]
            };
            // Equal minimum start-to-start cadence in both arms. Tail waits and
            // cleanup stay outside timed boundaries, with identical pacing.
            std::thread::sleep(Duration::from_millis(250).saturating_sub(pacing.elapsed()));
            if measured {
                for (metric, value) in metrics.iter().zip(values) {
                    series
                        .iter_mut()
                        .find(|s| s.mode == mode && s.metric == *metric)
                        .unwrap()
                        .samples
                        .push(sample(block, value));
                }
            }
        }
        for job in &block_jobs {
            pump.require_tail(&recorder, job, 15);
        }
        let name = format!("{}-{:?}-{:?}.json", workload, mode, block).to_ascii_lowercase();
        let coverage = finish(&recorder, mode, &name);
        pump.active(false);
        drop(parked_endpoints);
        for s in series.iter_mut().filter(|s| s.mode == mode) {
            merge_coverage(&mut s.capture_coverage, coverage.clone());
        }
    }
    drop(warm);
    drop(pump);
    apply_gate(&recorder);
    assert!(worker_children(&worker_binary()).is_empty());
    assert!(series.iter().all(|s| s.samples.len() == 24));
    println!(
        "prisena-performance-baseline {}",
        baseline_line(series).unwrap()
    );
}
