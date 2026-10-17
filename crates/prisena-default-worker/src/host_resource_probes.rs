//! Opt-in B2 observations of the real, confined release Worker. Job polling
//! and explicit policy-ACK readings are measurement sampling, never UI APIs.
use super::spawned_worker::{
    one_spawned_worker_at_a_time, set_diagnostic_capture, worker_binary, worker_children,
};
use super::*;
use datafusion::arrow::array::{Array, Int64Array};
use prisena_format_plugin_contract::{QuerySettingValueV1, default_query_settings_v1};
use serde_json::{Value, json};

const CPU: &str = "SELECT COUNT(*) AS pairs FROM data a JOIN data b ON a.c00 % 4 = b.c00 % 4";
const SHORT_CPU: &str =
    "SELECT COUNT(*) AS pairs FROM data a JOIN data b ON a.c00 % 64 = b.c00 % 64";
const MEMORY: &str =
    "SELECT SUM(LENGTH(a.payload)+LENGTH(b.payload)) AS n FROM data a JOIN data b ON a.id=b.id";
const SORT: &str = "SELECT id,payload FROM data ORDER BY payload DESC";
fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}
fn payload(sql: &str) -> PrivateFormatPayload {
    PrivateFormatPayload::new(
        serde_json::to_vec(&json!({"sql":sql,"captureProfile":{"runtimeMetrics":"collect"}}))
            .unwrap(),
    )
    .unwrap()
}
fn terminal(s: &JobSnapshot) -> bool {
    matches!(
        state(s),
        JobState::Succeeded | JobState::Failed | JobState::Canceled
    )
}
fn submit(
    w: &Workbench,
    session: &str,
    sql: &str,
    k: i64,
    local: Option<i64>,
    spill: bool,
    partitions: i64,
) -> String {
    let declaration = w
        .session_query_declaration("parquet.query", session)
        .unwrap();
    let mut settings = default_query_settings_v1(&declaration);
    for setting in &mut settings.values {
        match setting {
            QuerySettingValueV1::Integer { key, value } if key == "queryEngine.executorThreads" => {
                *value = k
            }
            QuerySettingValueV1::Integer { key, value }
                if key == "queryEngine.targetPartitions" =>
            {
                *value = partitions
            }
            QuerySettingValueV1::NullableInteger { key, value }
                if key == "queryEngine.memoryLimitMib" =>
            {
                *value = local
            }
            QuerySettingValueV1::Boolean { key, value } if key == "queryEngine.diskSpill" => {
                *value = spill
            }
            _ => {}
        }
    }
    let policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1 {
            query_execution_seconds: Some(120),
            ..WorkerJobSettingsV1::default()
        },
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap();
    let prepared = w
        .prepare_session_query_with_settings(
            "parquet.query",
            session,
            payload(sql),
            settings,
            policy,
        )
        .unwrap();
    w.submit_prepared(prepared).unwrap()
}
fn apply(h: &HostedPlugin, revision: u64, settings: WorkerJobSettingsV1) -> Value {
    let started = Instant::now();
    h._process
        .worker_registry()
        .apply_worker_job_settings(revision, settings)
        .unwrap();
    json!({ "ack_ms": ms(started.elapsed()), "readings": h._process.worker_registry().worker_query_resource_status().unwrap() })
}
fn open(w: &Workbench, id: &str, path: &std::path::Path) -> String {
    open_in(w, "parquet.open.v1", id, path, b"{}").unwrap().0
}
fn sample(pid: libc::pid_t) -> Value {
    super::policy_probes::resource_process_sample(pid)
}
struct Watched<'a> {
    window: &'a Workbench,
    id: String,
    label: &'static str,
    started: Instant,
    running: Option<f64>,
    terminal: Option<JobSnapshot>,
    finished: Option<f64>,
}
impl Watched<'_> {
    fn update(&mut self) {
        if self.terminal.is_some() {
            return;
        }
        let s = self.window.poll_job(&self.id).unwrap().unwrap();
        if state(&s) == JobState::Running && self.running.is_none() {
            self.running = Some(ms(self.started.elapsed()));
        }
        if terminal(&s) {
            self.finished = Some(ms(self.started.elapsed()));
            self.terminal = Some(s);
        }
    }
    fn claim(&self) -> Value {
        let snapshot = self.terminal.as_ref().unwrap();
        let mut result = json!({ "workload":self.label, "running_seen_ms":self.running, "terminal_seen_ms":self.finished,
            "state":format!("{:?}",state(snapshot)), "failure_code":snapshot.failure.as_ref().and_then(|f|f.code.as_deref()), "worker_execution_micros":snapshot.worker_timing.as_ref().and_then(|t|t.execution_micros), "worker_finalization_micros":snapshot.worker_timing.as_ref().and_then(|t|t.finalization_micros) });
        if state(snapshot) == JobState::Succeeded {
            let frame = self.window.fetch_result(&self.id).unwrap().unwrap();
            let (header, _, batches) = decode_frame(&frame.private_result);
            let mut spill_metrics = Vec::new();
            for artifact in header["planEvidence"]["artifacts"].as_array().unwrap() {
                if let Some(projections) = artifact["projections"].as_array() {
                    for projection in projections {
                        if let Some(nodes) = projection["nodes"].as_array() {
                            for node in nodes {
                                if let Some(metrics) = node["metrics"].as_array() {
                                    for metric in metrics {
                                        if metric["name"]
                                            .as_str()
                                            .is_some_and(|name| name.contains("spill"))
                                        {
                                            spill_metrics.push(json!({"artifact_kind":artifact["kind"],"node_id":node["id"],"metric":metric}));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            result["spill_metrics"] = json!(spill_metrics);
            result["total_rows"] = json!(
                frame
                    .query_run
                    .as_ref()
                    .unwrap()
                    .result_coverage
                    .as_ref()
                    .unwrap()
                    .total_rows
            );
            result["run_resources"] = json!(frame.query_run.as_ref().unwrap().resources);
            result["retained_rows"] =
                json!(batches.iter().map(RecordBatch::num_rows).sum::<usize>());
            if self.label.contains("cpu") {
                let count = batches[0]
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap();
                assert_eq!(count.null_count(), 0);
                assert!(matches!(count.value(0), 268_435_456 | 16_777_216));
                result["pairs"] = json!(count.value(0));
            }
            if self.label.ends_with("_recovery") {
                let count = batches[0]
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap();
                assert_eq!(count.value(0), 32_768);
                result["count"] = json!(count.value(0));
            }
            self.window
                .accept_decoded_result(&self.id, snapshot.result.clone().unwrap())
                .unwrap();
        }
        result
    }
}
#[derive(Clone, Copy)]
struct QueryConfiguration {
    executor_threads: i64,
    local_memory_mib: Option<i64>,
    spill: bool,
    partitions: i64,
}
fn watch<'a>(
    w: &'a Workbench,
    session: &str,
    sql: &str,
    label: &'static str,
    configuration: QueryConfiguration,
) -> Watched<'a> {
    let started = Instant::now();
    let id = submit(
        w,
        session,
        sql,
        configuration.executor_threads,
        configuration.local_memory_mib,
        configuration.spill,
        configuration.partitions,
    );
    Watched {
        window: w,
        id,
        label,
        started,
        running: None,
        terminal: None,
        finished: None,
    }
}
fn observe(
    h: &HostedPlugin,
    pid: libc::pid_t,
    revision: u64,
    settings: WorkerJobSettingsV1,
    jobs: &mut [Watched<'_>],
) -> Value {
    let started = Instant::now();
    let mut samples = Vec::new();
    let mut next_read = Instant::now();
    let mut simultaneous = false;
    while jobs.iter().any(|j| j.terminal.is_none()) {
        for job in jobs.iter_mut() {
            job.update();
        }
        simultaneous |= jobs
            .iter()
            .filter(|j| j.running.is_some() && j.terminal.is_none())
            .count()
            >= 2;
        if Instant::now() >= next_read {
            samples.push(json!({"seen_ms":ms(started.elapsed()),"worker":sample(pid),"resources":apply(h,revision,settings)}));
            next_read = Instant::now() + Duration::from_millis(50);
        }
        assert!(
            started.elapsed() < Duration::from_secs(150),
            "bounded resource probe exceeded its deadline"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let zero = apply(h, revision, settings);
    let readings = h
        ._process
        .worker_registry()
        .worker_query_resource_status()
        .unwrap();
    for reading in readings {
        let s = reading.status.unwrap();
        assert_eq!(s.memory_reserved_bytes, 0);
        assert_eq!(s.execution_units_in_use, 0);
    }
    let origin = jobs.iter().map(|job| job.started).min().unwrap();
    let runs = jobs
        .iter()
        .map(|job| {
            let mut run = job.claim();
            let offset = ms(job.started.duration_since(origin));
            run["submit_offset_ms"] = json!(offset);
            run["running_seen_from_first_submit_ms"] =
                json!(job.running.map(|running| offset + running));
            run["terminal_seen_from_first_submit_ms"] =
                json!(job.finished.map(|finished| offset + finished));
            run
        })
        .collect::<Vec<_>>();
    json!({"runs":runs,"simultaneous_running_formed":simultaneous,"samples":samples,"after_terminal":zero})
}
#[test]
#[ignore = "real release Worker resource probes; scripts/probe-plugin-runtime.py --stages resources"]
fn runtime_probe_query_resources() {
    let _serial = one_spawned_worker_at_a_time();
    let fixtures = std::path::PathBuf::from(std::env::var_os("PRISENA_PROBE_FIXTURE_DIR").unwrap());
    let pressure = std::path::PathBuf::from(
        std::env::var_os("PRISENA_RESOURCE_PRESSURE_FIXTURE")
            .expect("bounded synthetic pressure fixture required"),
    );
    let h = HostedPlugin::spawn("parquet");
    let pid = match worker_children(&worker_binary())[..] {
        [pid] => pid,
        ref others => panic!("one Worker, {others:?}"),
    };
    let b = h._process.create_workbench("resource-window-b").unwrap();
    let c = h._process.create_workbench("resource-window-c").unwrap();
    let a_cpu = open(
        &h.workbench,
        "cpu-a",
        &fixtures.join("representative.parquet"),
    );
    let b_cpu = open(&b, "cpu-b", &fixtures.join("representative.parquet"));
    let c_cpu = open(&c, "cpu-c", &fixtures.join("representative.parquet"));
    let a_next = open(
        &h.workbench,
        "cpu-a-next",
        &fixtures.join("representative.parquet"),
    );
    let pressure_a = open(&h.workbench, "pressure-a", &pressure);
    let pressure_b = open(&b, "pressure-b", &pressure);
    let mut revision = 1;
    let mut records = Vec::new();
    for k in [1, 2, 4] {
        for memory in [None, Some(256)] {
            let settings = WorkerJobSettingsV1 {
                query_concurrency: 2,
                query_memory_mib: memory,
                ..WorkerJobSettingsV1::default()
            };
            let ack = apply(&h, revision, settings);
            let before = sample(pid);
            let mut jobs = [
                watch(
                    &h.workbench,
                    &a_cpu,
                    CPU,
                    "long_cpu_a",
                    QueryConfiguration {
                        executor_threads: k,
                        local_memory_mib: None,
                        spill: true,
                        partitions: 0,
                    },
                ),
                watch(
                    &b,
                    &b_cpu,
                    CPU,
                    "long_cpu_b",
                    QueryConfiguration {
                        executor_threads: k,
                        local_memory_mib: None,
                        spill: true,
                        partitions: 0,
                    },
                ),
            ];
            let observation = observe(&h, pid, revision, settings, &mut jobs);
            records.push(json!({"kind":"two_long_cpu_queries","executor_threads":k,"shared_memory_mib":memory,"partitions":0,"ack":ack,"before":before,"after":sample(pid),"observation":observation}));
            revision += 1;
        }
    }
    // Necessary one-partition control and actual long-join cancellation.
    for k in [1, 2, 4] {
        // A canceled source read can retire that Session's Revision fence.
        // Give each cancellation its own legal Open/Session; keep the CPU
        // Sessions for the later fairness/cohort observations intact.
        let cancel_session = open(
            &h.workbench,
            &format!("cancel-cpu-k{k}"),
            &fixtures.join("representative.parquet"),
        );
        let settings = WorkerJobSettingsV1 {
            query_concurrency: 2,
            query_memory_mib: Some(256),
            query_execution_units: Some(k as u64),
            ..WorkerJobSettingsV1::default()
        };
        let ack = apply(&h, revision, settings);
        let mut job = watch(
            &h.workbench,
            &cancel_session,
            CPU,
            "cancel_long_cpu",
            QueryConfiguration {
                executor_threads: k,
                local_memory_mib: None,
                spill: true,
                partitions: 1,
            },
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while job.running.is_none() && job.terminal.is_none() {
            job.update();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(200));
        job.update();
        let formed = job.terminal.is_none();
        let canceled = Instant::now();
        let cancel_submitted_ms = ms(canceled.duration_since(job.started));
        if formed {
            h.workbench.cancel_job(&job.id).unwrap();
        }
        let cancel_call_ack_ms = if formed {
            Some(ms(canceled.elapsed()))
        } else {
            None
        };
        let observation = observe(&h, pid, revision, settings, std::slice::from_mut(&mut job));
        let cancel_to_terminal = if formed {
            Some(job.finished.unwrap() - cancel_submitted_ms)
        } else {
            None
        };
        let configuration = QueryConfiguration {
            executor_threads: 1,
            local_memory_mib: None,
            spill: true,
            partitions: 1,
        };
        let mut same = watch(
            &h.workbench,
            &cancel_session,
            "SELECT COUNT(*) FROM data",
            "same_session_recovery",
            configuration,
        );
        let same_session_recovery =
            observe(&h, pid, revision, settings, std::slice::from_mut(&mut same));
        let reopened = open(
            &h.workbench,
            &format!("reopen-after-cancel-k{k}"),
            &fixtures.join("representative.parquet"),
        );
        let mut recovery = watch(
            &h.workbench,
            &reopened,
            "SELECT COUNT(*) FROM data",
            "reopened_recovery",
            configuration,
        );
        let reopened_recovery = observe(
            &h,
            pid,
            revision,
            settings,
            std::slice::from_mut(&mut recovery),
        );
        assert_eq!(
            state(recovery.terminal.as_ref().unwrap()),
            JobState::Succeeded,
            "reopened source must execute normally after cancellation"
        );
        records.push(json!({"kind":"long_join_cancel","executor_threads":k,"partitions":1,"cancel_formed":formed,"cancel_submitted_ms":cancel_submitted_ms,"cancel_call_ack_ms":cancel_call_ack_ms,"cancel_to_terminal_seen_ms":cancel_to_terminal,"ack":ack,"observation":observation,"same_session_recovery":same_session_recovery,"reopened_recovery":reopened_recovery}));
        revision += 1;
    }
    // Both kinds of exhaustion, spill enabled/disabled, and shared pressure
    // from two legal Sessions. Final typed codes are recorded, never guessed.
    for (shared, local, spill, sql, label, concurrent) in [
        (None, Some(256), false, MEMORY, "local_memory", false),
        (Some(256), None, false, MEMORY, "shared_memory", false),
        (Some(256), None, true, MEMORY, "shared_memory_spill", false),
        (Some(256), None, true, SORT, "shared_sort_spill", false),
        (Some(256), None, false, MEMORY, "shared_two_memory", true),
    ] {
        let settings = WorkerJobSettingsV1 {
            query_concurrency: 2,
            query_memory_mib: shared,
            ..WorkerJobSettingsV1::default()
        };
        let ack = apply(&h, revision, settings);
        let mut jobs = vec![watch(
            &h.workbench,
            &pressure_a,
            sql,
            label,
            QueryConfiguration {
                executor_threads: 2,
                local_memory_mib: local,
                spill,
                partitions: 1,
            },
        )];
        if concurrent {
            jobs.push(watch(
                &b,
                &pressure_b,
                sql,
                label,
                QueryConfiguration {
                    executor_threads: 2,
                    local_memory_mib: local,
                    spill,
                    partitions: 1,
                },
            ));
        }
        records.push(json!({"kind":"memory_pressure","shared_memory_mib":shared,"local_memory_mib":local,"disk_spill":spill,"ack":ack,"observation":observe(&h,pid,revision,settings,&mut jobs)}));
        revision += 1;
    }
    // Actual owning Windows and distinct Sessions. Keep class slots at one
    // until all heads exist; raising slots does not change the resource cohort.
    let one = WorkerJobSettingsV1 {
        query_concurrency: 1,
        query_execution_units: Some(4),
        query_memory_mib: Some(256),
        ..WorkerJobSettingsV1::default()
    };
    apply(&h, revision, one);
    let mut first = watch(
        &h.workbench,
        &a_cpu,
        CPU,
        "weighted_cpu_a1",
        QueryConfiguration {
            executor_threads: 2,
            local_memory_mib: None,
            spill: true,
            partitions: 0,
        },
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while first.running.is_none() && first.terminal.is_none() {
        first.update();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    let formed = first.terminal.is_none();
    assert!(
        formed,
        "long Query must still be Running when queue heads form"
    );
    let heavy = watch(
        &h.workbench,
        &a_next,
        SHORT_CPU,
        "weighted_cpu_a2_heavy",
        QueryConfiguration {
            executor_threads: 4,
            local_memory_mib: None,
            spill: true,
            partitions: 0,
        },
    );
    let small_b = watch(
        &b,
        &b_cpu,
        SHORT_CPU,
        "weighted_cpu_b1",
        QueryConfiguration {
            executor_threads: 1,
            local_memory_mib: None,
            spill: true,
            partitions: 0,
        },
    );
    let small_c = watch(
        &c,
        &c_cpu,
        SHORT_CPU,
        "weighted_cpu_c1",
        QueryConfiguration {
            executor_threads: 1,
            local_memory_mib: None,
            spill: true,
            partitions: 0,
        },
    );
    revision += 1;
    let settings = WorkerJobSettingsV1 {
        query_concurrency: 3,
        ..one
    };
    let ack = apply(&h, revision, settings);
    let mut jobs = [first, heavy, small_b, small_c];
    let observation = observe(&h, pid, revision, settings, &mut jobs);
    assert!(
        jobs.iter()
            .all(|job| state(job.terminal.as_ref().unwrap()) == JobState::Succeeded),
        "weighted CPU Queries must succeed; source failures cannot prove weighted fairness"
    );
    records.push(json!({"kind":"weighted_window_rotation","initial_long_running_formed":formed,"ack":ack,"observation":observation}));
    revision += 1;
    // A real active-cohort change acknowledges immediately, preserves the
    // queued job's old weight, and refreshes AlreadyApplied after cleanup.
    let old = WorkerJobSettingsV1 {
        query_concurrency: 1,
        query_memory_mib: Some(256),
        query_execution_units: Some(4),
        ..WorkerJobSettingsV1::default()
    };
    apply(&h, revision, old);
    let mut first = watch(
        &h.workbench,
        &a_cpu,
        CPU,
        "cohort_cpu_active",
        QueryConfiguration {
            executor_threads: 4,
            local_memory_mib: None,
            spill: true,
            partitions: 0,
        },
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while first.running.is_none() && first.terminal.is_none() {
        first.update();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    let formed = first.terminal.is_none();
    let queued = watch(
        &b,
        &b_cpu,
        SHORT_CPU,
        "cohort_cpu_queued_old_k4",
        QueryConfiguration {
            executor_threads: 4,
            local_memory_mib: None,
            spill: true,
            partitions: 0,
        },
    );
    revision += 1;
    let target = WorkerJobSettingsV1 {
        query_memory_mib: Some(512),
        query_execution_units: Some(1),
        ..old
    };
    let ack = apply(&h, revision, target);
    let mut jobs = [first, queued];
    let observation = observe(&h, pid, revision, target, &mut jobs);
    assert!(
        jobs.iter()
            .all(|job| state(job.terminal.as_ref().unwrap()) == JobState::Succeeded),
        "old-cohort CPU Queries must succeed; source failures cannot prove grandfathering"
    );
    records.push(json!({"kind":"cohort_change","active_condition_formed":formed,"ack":ack,"observation":observation}));
    println!(
        "PRISENA_RUNTIME_PROBE {}",
        json!({"schemaVersion":1,"kind":"query_resources","cpu_unit":super::policy_probes::resource_cpu_unit(),"records":records,
        "scope":"one real release Worker under Host confinement; legal Sessions and owning Windows; Job states every 1 ms and policy-ACK/process samples every 50 ms; ACK sampling adds control work; no WKWebView",
        "limits":"fallible reservation capacity only; peak/reserved/overcommit from the authoritative ledger; sampled threads/footprint do not establish an RSS or thread upper bound; 120 s per-Query backstop for bounded measurement"})
    );
    drop(c);
    drop(b);
    drop(h);
}

#[test]
#[ignore = "real confined FD202 / Host mapping / exact Arc Sort spill; requires PRISENA_RESOURCE_PRESSURE_FIXTURE"]
fn spawned_worker_capture_maps_streams_resources_and_spill() {
    use prisena_core::host_api::PluginPerformanceStage as Stage;
    use prisena_core::performance_capture::PerformanceCaptureControlRequestV1 as Control;
    use prisena_core::performance_recorder::{MonotonicPerformanceClock, PerformanceRecorder};
    let _serial = one_spawned_worker_at_a_time();
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            set_diagnostic_capture(None, 0);
        }
    }
    let _off = Off;
    // Crowded parent FD table exercises source normalization above198..202.
    let crowded = (0..220)
        .map(|_| std::fs::File::open("/dev/null").unwrap())
        .collect::<Vec<_>>();
    let recorder = PerformanceRecorder::new(Arc::new(MonotonicPerformanceClock::default()));
    recorder
        .control(
            "window-spawned",
            Control::Record {
                extend_until_jobs_settle: false,
            },
        )
        .unwrap();
    set_diagnostic_capture(Some("window-spawned"), 1);
    let h = HostedPlugin::spawn("parquet");
    let pid = worker_children(&worker_binary())[0];
    let pressure =
        std::path::PathBuf::from(std::env::var_os("PRISENA_RESOURCE_PRESSURE_FIXTURE").unwrap());
    let session = open(&h.workbench, "diagnostic-pressure", &pressure);
    apply(
        &h,
        1,
        WorkerJobSettingsV1 {
            query_concurrency: 1,
            query_memory_mib: Some(256),
            ..Default::default()
        },
    );
    let job = submit(&h.workbench, &session, SORT, 2, None, true, 1);
    let maximum_uncertainty = std::cell::Cell::new(0u64);
    let drain = |inputs: Vec<prisena_format_plugin_host::WorkerDiagnosticObservation>| {
        let before = prisena_format_plugin_host::diagnostic_monotonic_ns();
        let now = recorder.now_us();
        let after = prisena_format_plugin_host::diagnostic_monotonic_ns();
        let native = before + after.saturating_sub(before) / 2;
        for mut input in inputs {
            if input.clock_proved
                && let Some(error) = input.clock_uncertainty_us.as_mut()
            {
                *error = error.saturating_add(after.saturating_sub(before).div_ceil(1000));
                maximum_uncertainty.set(maximum_uncertainty.get().max(*error));
            }
            recorder.ingest_worker_stream(input, native, now);
        }
    };
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        drain(prisena_format_plugin_host::drain_worker_diagnostics());
        let snapshot = h.workbench.poll_job(&job).unwrap().unwrap();
        if terminal(&snapshot) {
            assert_eq!(state(&snapshot), JobState::Succeeded, "{snapshot:?}");
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(30));
    drain(prisena_format_plugin_host::drain_worker_diagnostics());
    drain(set_diagnostic_capture(None, 0));
    recorder.control("window-spawned", Control::Stop).unwrap();
    std::thread::sleep(Duration::from_millis(1010));
    recorder.tick();
    let token = recorder
        .view("window-spawned", false)
        .capture_token
        .unwrap();
    let frozen = recorder.frozen("window-spawned", &token).unwrap();
    let records = &frozen.records;
    println!(
        "capture coverage={:?} endpointOpen={} observations={:?}",
        frozen.preview.coverage,
        h.connection.diagnostic_endpoint().unwrap().counters().open,
        records
            .iter()
            .map(|r| (r.stage, r.job, r.attempt, r.code, r.dur_us))
            .collect::<Vec<_>>()
    );
    assert!(
        records
            .iter()
            .any(|r| r.stage == Stage::WorkerSandboxInit && r.start_us.is_some()),
        "bootstrap starts must be real"
    );
    assert!(
        records
            .iter()
            .any(|r| r.stage == Stage::WorkerPhaseQueryExecute
                && r.job != 0
                && r.attempt != 0
                && r.dur_us > 0)
    );
    assert!(
        records
            .iter()
            .any(|r| r.stage == Stage::QueryReservationPeak && r.bytes.is_some_and(|n| n > 0))
    );
    let spill = records
        .iter()
        .find(|r| r.stage == Stage::QuerySpill)
        .expect("exact executed Arc spill sample");
    assert!(
        spill.calls.is_some_and(|n| n > 0) && spill.bytes.is_some_and(|n| n > 0),
        "real Sort must spill: {spill:?}"
    );
    assert!(records.iter().any(|r| r.stage == Stage::QuerySpilledRows
        && r.calls.is_none()
        && r.calls_log2.is_some()));
    let bytes = prisena_core::performance_capture_file::encode(
        records,
        &frozen.preview,
        frozen.environment,
        frozen.clocks,
        frozen.facts,
    )
    .unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let json: Value = serde_json::from_str(&text).unwrap();
    let events = json["traceEvents"].as_array().unwrap();
    for (stage, phase) in [
        (Stage::WorkerSandboxInit, "X"),
        (Stage::WorkerPhaseQueryExecute, "X"),
        (Stage::QueryReservationPeak, "C"),
        (Stage::QuerySpill, "C"),
    ] {
        let name = serde_json::to_value(stage).unwrap();
        assert!(
            events
                .iter()
                .any(|e| e["pid"] == 4 && e["ph"] == phase && e["name"] == name),
            "real confined stage {stage:?} must appear in the exported timeline"
        );
    }
    let clock = json["prisena"]["manifest"]["clocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["clock"] == 1)
        .unwrap();
    assert_eq!(clock["aligned"], true);
    assert!(clock["uncertaintyUs"].as_u64().is_some_and(|n| n > 0));
    assert_eq!(clock["uncertaintyUs"], maximum_uncertainty.get());
    for record in records
        .iter()
        .filter(|r| matches!(r.stage, Stage::WorkerPhaseQueryExecute | Stage::QuerySpill))
    {
        let event = events
            .iter()
            .find(|e| e["args"]["seq"] == record.seq)
            .unwrap();
        assert_eq!(event["ts"], record.start_us.unwrap());
        assert_eq!(event["args"]["job"], record.job);
        assert_eq!(event["args"]["epoch"], record.epoch);
        if record.stage == Stage::QuerySpill {
            assert_eq!(event["args"]["bytes"], record.bytes.unwrap());
            assert_eq!(event["args"]["calls"], record.calls.unwrap());
        } else {
            assert_eq!(event["dur"], record.dur_us);
        }
    }
    for sentinel in [
        pressure.to_str().unwrap(),
        SORT,
        "window-spawned",
        job.as_str(),
        "1791244800000",
        "diagnostic-pressure",
    ] {
        assert!(!text.contains(sentinel));
        assert!(!frozen.preview.summary.contains(sentinel));
    }
    println!(
        "confined capture records={} spill_count={:?} spill_bytes={:?}",
        records.len(),
        spill.calls,
        spill.bytes
    );
    h.connection.diagnostic_endpoint().unwrap().retire();
    assert!(!h.query(&session, "SELECT COUNT(*) FROM data").is_empty());
    assert_eq!(worker_children(&worker_binary()), vec![pid]);
    drop(h);
    assert_ne!(unsafe { libc::kill(pid, 0) }, 0);
    drop(crowded);
}
