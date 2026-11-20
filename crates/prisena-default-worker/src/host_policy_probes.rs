//! Ignored runtime-policy measurements (plugin follow-up phase 5): bounded,
//! real-SQL Queries through the Host API against the Parquet plugin, served
//! in-process (`HostedPlugin::start`) and as the built Worker binary the Host
//! spawns, confines and supervises (`HostedPlugin::spawn`,
//! `PRISENA_SMOKE_WORKER`).
//!
//! Both modes run the same workloads, one warm-up round and then
//! `PRISENA_PROBE_ROUNDS`: metadata-table Queries at the Page cap; a CPU-bound
//! join aggregation at the engine's default target partitions and at one; a
//! longer join run alone, cancelled while it runs, and run in one Window
//! while a second Window's short Query waits, at the default Query
//! concurrency and at 2 (applied as the managed settings are). The fixtures
//! are `representative` and `pages_at_cap` from `PRISENA_PROBE_FIXTURE_DIR`
//! and the tracked demo; run it through
//! `scripts/probe-plugin-runtime.py --stages spawned`, which builds the Worker
//! binary as the product build does. Records carry workload names, never
//! paths, SQL text or data.
//!
//! Job states are read by polling a Workbench every millisecond, so their
//! times are sampled bounds, not exact queue or acknowledgement edges.
//! Process readings come from `proc_pid_rusage`: of the Worker child when
//! spawned; of this test process in-process, where they mix the Host, the
//! harness and the Worker runtime.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use datafusion::arrow::array::{Array, Int64Array};
use prisena_format_plugin_contract::{
    QuerySettingValueV1, QuerySettingsSnapshotV1, default_query_settings_v1,
};
use serde_json::{Value, json};

use super::metadata_probes::{fixtures, milliseconds, setting};
use super::spawned_worker::{one_spawned_worker_at_a_time, worker_binary, worker_children};
use super::*;

/// The Page-cap fixture's metadata Queries (phase 2's corpus names).
const METADATA: &[(&str, &str)] = &[
    ("pages_count", "SELECT COUNT(*) AS n FROM pages"),
    ("pages_narrow_limit", "SELECT page FROM pages LIMIT 10"),
    ("pages_star_limit", "SELECT * FROM pages LIMIT 10"),
];

/// `representative` (32,768 rows) joined with itself on `c00 % 64`, whose 64
/// buckets hold 512 rows each: 16,777,216 pairs aggregated into 64 rows.
const CPU_AGGREGATION: &str = "SELECT a.c00 % 64 AS bucket, COUNT(*) AS pairs, \
     SUM(a.c01 + b.c02) AS total FROM data a JOIN data b ON a.c00 % 64 = b.c00 % 64 \
     GROUP BY a.c00 % 64 ORDER BY bucket";
const CPU_AGGREGATION_PAIRS: i64 = 16_777_216;
/// The pairs' `a.c01 + b.c02`, summed, as DuckDB computes it from the file.
const CPU_AGGREGATION_TOTAL: i64 = 17_041_960_468_480;

/// The same join on `c00 % 4`: 4 buckets of 8,192 rows. Long enough that a
/// cancel sent 200 ms after it is seen Running, or a second Window's Query
/// submitted 50 ms after, arrives while it runs.
const LONG_JOIN: &str = "SELECT COUNT(*) AS pairs FROM data a JOIN data b ON a.c00 % 4 = b.c00 % 4";
const LONG_JOIN_PAIRS: i64 = 268_435_456;

/// The second Window's Query, on the demo fixture.
const SHORT_COUNT: &str = "SELECT COUNT(*) AS n FROM data";
const DEMO_ROWS: i64 = 6_000;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    InProcess,
    Spawned,
}

/// One process's CPU time and memory from `proc_pid_rusage`, and its
/// thread count from `proc_pidinfo`.
#[derive(Clone, Copy)]
struct Usage {
    /// User plus system time, in the call's own unit (see [`CpuUnit`]).
    cpu_units: u64,
    footprint: u64,
    resident: u64,
    /// The process's largest footprint since it started: it only grows, so
    /// it never belongs to one workload.
    lifetime_max_footprint: u64,
    threads: i32,
}

pub(super) fn resource_cpu_unit() -> Value {
    CpuUnit::measure().record
}
pub(super) fn resource_process_sample(pid: libc::pid_t) -> Value {
    usage(pid).map(|u|json!({"cpu_native_units":u.cpu_units,"footprint_bytes":u.footprint,"resident_bytes":u.resident,"lifetime_max_footprint_bytes":u.lifetime_max_footprint,"threads":u.threads})).unwrap_or(Value::Null)
}

fn usage(pid: libc::pid_t) -> Option<Usage> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: the V4 flavor fills a `rusage_info_v4`.
    let status =
        unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, info.as_mut_ptr().cast()) };
    if status != 0 {
        return None;
    }
    // SAFETY: filled above.
    let info = unsafe { info.assume_init() };
    let mut task = std::mem::MaybeUninit::<libc::proc_taskinfo>::zeroed();
    let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: the task-info flavor fills a `proc_taskinfo` of `size` bytes.
    let filled = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTASKINFO,
            0,
            task.as_mut_ptr().cast(),
            size,
        )
    };
    (filled == size).then(|| Usage {
        cpu_units: info.ri_user_time + info.ri_system_time,
        footprint: info.ri_phys_footprint,
        resident: info.ri_resident_size,
        lifetime_max_footprint: info.ri_lifetime_max_phys_footprint,
        // SAFETY: filled above.
        threads: unsafe { task.assume_init() }.pti_threadnum,
    })
}

fn own_pid() -> libc::pid_t {
    std::process::id() as libc::pid_t
}

/// This process's user plus system CPU time from `getrusage`, in µs.
pub(super) fn getrusage_cpu_micros() -> u64 {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: `getrusage` fills the zeroed struct for this process.
    let usage = unsafe {
        libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr());
        usage.assume_init()
    };
    let micros = |time: libc::timeval| time.tv_sec as u64 * 1_000_000 + time.tv_usec as u64;
    micros(usage.ru_utime) + micros(usage.ru_stime)
}

/// The length of `proc_pid_rusage`'s CPU time unit, measured rather than
/// assumed: the fields count Mach absolute time, which is nanoseconds only
/// where the timebase is 1/1. A busy spin of this process is read both ways.
struct CpuUnit {
    nanoseconds: f64,
    record: Value,
}

impl CpuUnit {
    fn measure() -> Self {
        let before = (usage(own_pid()).unwrap().cpu_units, getrusage_cpu_micros());
        let started = Instant::now();
        let mut state = 0_u64;
        while started.elapsed() < Duration::from_millis(300) {
            state = std::hint::black_box(
                state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1),
            );
        }
        let wall = started.elapsed();
        let units = usage(own_pid()).unwrap().cpu_units - before.0;
        let micros = getrusage_cpu_micros() - before.1;
        let nanoseconds = micros as f64 * 1000.0 / units as f64;
        assert!(nanoseconds.is_finite() && nanoseconds > 0.0);
        Self {
            nanoseconds,
            record: json!({
                "nanoseconds_per_unit": nanoseconds,
                "spin_wall_ms": milliseconds(wall),
                "spin_getrusage_cpu_us": micros,
                "spin_proc_pid_rusage_units": units,
            }),
        }
    }
}

/// Footprint, resident size and threads of one process every 10 ms until
/// dropped.
struct Sampler {
    samples: Arc<Mutex<Vec<(Instant, Usage)>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Sampler {
    fn start(pid: libc::pid_t) -> Self {
        let samples = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let samples = Arc::clone(&samples);
            let stop = Arc::clone(&stop);
            move || {
                while !stop.load(Ordering::Acquire) {
                    let Some(reading) = usage(pid) else {
                        return;
                    };
                    samples.lock().unwrap().push((Instant::now(), reading));
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        });
        Self {
            samples,
            stop,
            thread: Some(thread),
        }
    }

    /// The samples from `from` to `to`, and their largest footprint,
    /// resident size and thread count; a short run may fall between two
    /// samples.
    fn peak(&self, record: &mut Value, from: Instant, to: Instant) {
        let samples = self.samples.lock().unwrap();
        let window = samples
            .iter()
            .filter(|(at, _)| (from..=to).contains(at))
            .map(|(_, usage)| usage);
        record["peak_samples"] = json!(window.clone().count());
        record["peak_footprint_bytes"] = json!(window.clone().map(|usage| usage.footprint).max());
        record["peak_resident_bytes"] = json!(window.clone().map(|usage| usage.resident).max());
        record["peak_threads"] = json!(window.map(|usage| usage.threads).max());
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A process reading: the measured process, and this test process.
#[derive(Clone, Copy)]
struct Reading {
    measured: Usage,
    harness: Usage,
}

impl Reading {
    fn of(pid: libc::pid_t) -> Self {
        Self {
            measured: usage(pid).expect("the measured process is running"),
            harness: usage(own_pid()).unwrap(),
        }
    }
}

/// The measured process: the Worker child when spawned; this test process
/// in-process, which is then also the harness.
struct Meter {
    pid: libc::pid_t,
    nanoseconds_per_unit: f64,
    origin: Reading,
    sampler: Sampler,
}

impl Meter {
    fn start(pid: libc::pid_t, unit: &CpuUnit) -> Self {
        Self {
            pid,
            nanoseconds_per_unit: unit.nanoseconds,
            origin: Reading::of(pid),
            sampler: Sampler::start(pid),
        }
    }

    fn shared(&self) -> bool {
        self.pid == own_pid()
    }

    fn read(&self) -> Reading {
        Reading::of(self.pid)
    }

    fn cpu_ms(&self, from: Usage, to: Usage) -> f64 {
        to.cpu_units.saturating_sub(from.cpu_units) as f64 * self.nanoseconds_per_unit / 1e6
    }

    /// The CPU time between two readings as `measured_<name>` and, when the
    /// measured process is the Worker child, `harness_<name>`.
    fn cpu(&self, record: &mut Value, name: &str, from: Reading, to: Reading) {
        record[format!("measured_{name}")] = json!(self.cpu_ms(from.measured, to.measured));
        if !self.shared() {
            record[format!("harness_{name}")] = json!(self.cpu_ms(from.harness, to.harness));
        }
    }

    fn checkpoint(&self, at: &str) -> Value {
        let now = self.read();
        let mut record = json!({
            "at": at,
            "footprint_bytes": now.measured.footprint,
            "resident_bytes": now.measured.resident,
            "lifetime_max_footprint_bytes": now.measured.lifetime_max_footprint,
            "threads": now.measured.threads,
        });
        self.cpu(&mut record, "cpu_ms_since_start", self.origin, now);
        record
    }

    /// The CPU the processes use over 500 ms with no Job running.
    fn idle(&self) -> Value {
        let before = self.read();
        std::thread::sleep(Duration::from_millis(500));
        let mut record = json!({ "window_ms": 500 });
        self.cpu(&mut record, "cpu_ms", before, self.read());
        record
    }

    /// Open one fixture in a Window and claim its Session, timed from the
    /// Host's source acceptance to the claim (the Open is polled every 5 ms).
    fn open(
        &self,
        opens: &mut Vec<Value>,
        workbench: &Workbench,
        fixture: &str,
        path: &Path,
    ) -> String {
        let before = self.read();
        let started = Instant::now();
        let (session, _) = open_in(
            workbench,
            "parquet.open.v1",
            &format!("open-{}", fixture.replace('_', "-")),
            path,
            b"{}",
        )
        .unwrap_or_else(|snapshot| panic!("the {fixture} Open failed: {snapshot:?}"));
        let opened = Instant::now();
        let after = self.read();
        let mut record = json!({
            "fixture": fixture,
            "open_ms": milliseconds(opened - started),
            "footprint_after_bytes": after.measured.footprint,
        });
        self.cpu(&mut record, "cpu_ms", before, after);
        opens.push(record);
        session
    }

    /// Submit one Query, poll it to success, then fetch, decode and claim
    /// its result, timing each step apart.
    fn query(
        &self,
        workbench: &Workbench,
        submit: impl FnOnce() -> String,
    ) -> (Value, Vec<RecordBatch>) {
        let before = self.read();
        let submitted = Instant::now();
        let job = submit();
        let submit_returned = Instant::now();
        let (snapshot, running, finished) = observe(workbench, &job);
        let after = self.read();
        assert_eq!(state(&snapshot), JobState::Succeeded, "{snapshot:?}");
        let fetching = Instant::now();
        let result = workbench.fetch_result(&job).unwrap().unwrap();
        let decoding = Instant::now();
        let (_, _, batches) = decode_frame(&result.private_result);
        let claiming = Instant::now();
        workbench
            .accept_decoded_result(&job, snapshot.result.clone().unwrap())
            .unwrap();
        let claimed = Instant::now();
        let mut record = json!({
            "submit_call_ms": milliseconds(submit_returned - submitted),
            "running_seen_ms": running.map(|at| milliseconds(at - submitted)),
            "terminal_seen_ms": milliseconds(finished - submitted),
            "worker_execution_ms": execution_ms(&snapshot),
            "worker_finalization_ms": finalization_ms(&snapshot),
            "fetch_ms": milliseconds(decoding - fetching),
            "decode_ms": milliseconds(claiming - decoding),
            "claim_ms": milliseconds(claimed - claiming),
            "result_bytes": result.private_result.len(),
            "result_rows": rows(&batches),
        });
        self.cpu(&mut record, "cpu_ms", before, after);
        self.sampler.peak(&mut record, submitted, finished);
        (record, batches)
    }
}

/// A second Window of the same Host process, fenced and shut down before
/// the plugin it shares.
struct SecondWindow(Workbench);

impl Drop for SecondWindow {
    fn drop(&mut self) {
        self.0.fence();
        let _ = self.0.shutdown();
    }
}

/// Each Query's frozen policy: the defaults, except that execution stops
/// after 60 s (the default has no limit), so a stalled run fails the probe
/// instead of holding it.
fn backstop() -> FrozenHostJobPolicy {
    FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1 {
            query_execution_seconds: Some(60),
            ..WorkerJobSettingsV1::default()
        },
        WorkerOpenReadPolicyV1::default(),
    )
    .unwrap()
}

fn sql_payload(sql: &str) -> PrivateFormatPayload {
    PrivateFormatPayload::new(
        serde_json::to_vec(
            &json!({ "sql": sql, "captureProfile": { "runtimeMetrics": "collect" } }),
        )
        .unwrap(),
    )
    .unwrap()
}

fn submit(workbench: &Workbench, session: &str, sql: &str) -> String {
    let declaration = workbench
        .session_query_declaration("parquet.query", session)
        .unwrap();
    submit_with(
        workbench,
        session,
        sql,
        default_query_settings_v1(&declaration),
    )
}

/// The Session's default Query settings with `queryEngine.targetPartitions`
/// set to `partitions`.
fn with_target_partitions(
    workbench: &Workbench,
    session: &str,
    partitions: i64,
) -> QuerySettingsSnapshotV1 {
    let declaration = workbench
        .session_query_declaration("parquet.query", session)
        .unwrap();
    let mut settings = default_query_settings_v1(&declaration);
    let target = settings
        .values
        .iter_mut()
        .find_map(|setting| match setting {
            QuerySettingValueV1::Integer { key, value }
                if key.as_str() == "queryEngine.targetPartitions" =>
            {
                Some(value)
            }
            _ => None,
        })
        .expect("the Parquet Query declares targetPartitions");
    *target = partitions;
    settings
}

fn submit_with(
    workbench: &Workbench,
    session: &str,
    sql: &str,
    mut settings: QuerySettingsSnapshotV1,
) -> String {
    let threads = setting("PRISENA_PROBE_EXECUTOR_THREADS", 1, 16) as i64;
    let mut assigned = false;
    for setting in &mut settings.values {
        if let QuerySettingValueV1::Integer { key, value } = setting
            && key == "queryEngine.executorThreads"
        {
            *value = threads;
            assigned = true;
        }
    }
    assert!(
        assigned,
        "production Query declaration includes executor threads"
    );
    let prepared = workbench
        .prepare_session_query_with_settings(
            "parquet.query",
            session,
            sql_payload(sql),
            settings,
            backstop(),
        )
        .unwrap();
    workbench.submit_prepared(prepared).unwrap()
}

fn terminal(snapshot: &JobSnapshot) -> bool {
    matches!(
        state(snapshot),
        JobState::Succeeded | JobState::Failed | JobState::Canceled
    )
}

/// Poll a Job every millisecond until it is terminal: its terminal snapshot,
/// when it was first seen Running (a short Job may never be), and when it
/// was seen terminal.
fn observe(workbench: &Workbench, job: &str) -> (JobSnapshot, Option<Instant>, Instant) {
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut running = None;
    loop {
        let snapshot = workbench.poll_job(job).unwrap().unwrap();
        let now = Instant::now();
        if terminal(&snapshot) {
            return (snapshot, running, now);
        }
        if running.is_none() && state(&snapshot) == JobState::Running {
            running = Some(now);
        }
        assert!(now < deadline, "Job {job} did not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Poll until the Job is first seen Running, or its terminal snapshot if it
/// ended before it was.
fn wait_running(workbench: &Workbench, job: &str) -> Result<Instant, Box<JobSnapshot>> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let snapshot = workbench.poll_job(job).unwrap().unwrap();
        let now = Instant::now();
        if terminal(&snapshot) {
            return Err(Box::new(snapshot));
        }
        if state(&snapshot) == JobState::Running {
            return Ok(now);
        }
        assert!(now < deadline, "Job {job} was not seen Running");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn job_state(workbench: &Workbench, job: &str) -> JobState {
    state(&workbench.poll_job(job).unwrap().unwrap())
}

/// Fetch, decode and claim a Job's successful result.
fn claim(workbench: &Workbench, job: &str, snapshot: &JobSnapshot) -> Vec<RecordBatch> {
    assert_eq!(state(snapshot), JobState::Succeeded, "{snapshot:?}");
    let result = workbench.fetch_result(job).unwrap().unwrap();
    assert!(result.query_run.as_ref().unwrap().settings.values.contains(
        &QuerySettingValueV1::Integer {
            key: "queryEngine.executorThreads".into(),
            value: setting("PRISENA_PROBE_EXECUTOR_THREADS", 1, 16) as i64,
        }
    ));
    workbench
        .accept_decoded_result(job, snapshot.result.clone().unwrap())
        .unwrap();
    decode_frame(&result.private_result).2
}

fn execution_ms(snapshot: &JobSnapshot) -> Option<f64> {
    let micros = snapshot.worker_timing.as_ref()?.execution_micros?;
    Some(micros as f64 / 1000.0)
}

fn finalization_ms(snapshot: &JobSnapshot) -> Option<f64> {
    let micros = snapshot.worker_timing.as_ref()?.finalization_micros?;
    Some(micros as f64 / 1000.0)
}

/// The sum of an integer result column, which has no nulls.
fn column_sum(batches: &[RecordBatch], column: usize) -> i64 {
    batches
        .iter()
        .map(|batch| {
            let values = batch
                .column(column)
                .as_any()
                .downcast_ref::<Int64Array>()
                .expect("an Int64 column");
            assert_eq!(values.null_count(), 0);
            values.values().iter().sum::<i64>()
        })
        .sum()
}

fn labelled(mut record: Value, workload: &str, round: usize) -> Value {
    record["workload"] = json!(workload);
    record["round"] = json!(round);
    record["warmup"] = json!(round == 0);
    record
}

/// The long join, cancelled after the configured observed-Running dwell and is
/// still Running. A round whose Job ended first records that and is not a
/// cancellation.
fn running_cancel(meter: &Meter, workbench: &Workbench, session: &str) -> Value {
    let before = meter.read();
    let submitted = Instant::now();
    let job = submit(workbench, session, LONG_JOIN);
    let running = wait_running(workbench, &job)
        .unwrap_or_else(|snapshot| panic!("the long join ended unseen Running: {snapshot:?}"));
    std::thread::sleep(Duration::from_millis(
        setting("PRISENA_PROBE_CANCEL_AFTER_MS", 200, 1_000) as u64,
    ));
    let state_before_cancel = job_state(workbench, &job);
    if state_before_cancel != JobState::Running {
        let (snapshot, _, _) = observe(workbench, &job);
        if state(&snapshot) == JobState::Succeeded {
            claim(workbench, &job, &snapshot);
        }
        return json!({
            "cancel_formed": false,
            "state_before_cancel": format!("{state_before_cancel:?}"),
            "terminal_state": format!("{:?}", state(&snapshot)),
        });
    }
    let at_cancel = meter.read();
    let cancel_sent = Instant::now();
    let disposition = workbench.cancel_job(&job).unwrap();
    let cancel_returned = Instant::now();
    let (snapshot, _, terminal_seen) = observe(workbench, &job);
    let at_terminal = meter.read();
    std::thread::sleep(Duration::from_millis(500));
    let settled = meter.read();
    let terminal_state = state(&snapshot);
    if terminal_state == JobState::Succeeded {
        assert_eq!(
            column_sum(&claim(workbench, &job, &snapshot), 0),
            LONG_JOIN_PAIRS
        );
    }
    let mut record = json!({
        "cancel_formed": terminal_state == JobState::Canceled,
        "state_before_cancel": format!("{state_before_cancel:?}"),
        "terminal_state": format!("{terminal_state:?}"),
        "cancel_disposition": format!("{disposition:?}"),
        "running_seen_ms": milliseconds(running - submitted),
        "running_seen_to_cancel_ms": milliseconds(cancel_sent - running),
        "cancel_call_ms": milliseconds(cancel_returned - cancel_sent),
        "cancel_to_terminal_seen_ms": milliseconds(terminal_seen - cancel_sent),
        "worker_execution_ms": execution_ms(&snapshot),
        "worker_finalization_ms": finalization_ms(&snapshot),
    });
    meter.cpu(&mut record, "cpu_ms_before_cancel", before, at_cancel);
    meter.cpu(
        &mut record,
        "cpu_ms_cancel_to_terminal",
        at_cancel,
        at_terminal,
    );
    meter.cpu(
        &mut record,
        "cpu_ms_500ms_after_terminal",
        at_terminal,
        settled,
    );
    meter.sampler.peak(&mut record, submitted, terminal_seen);
    record
}

/// Window A's long join, then Window B's short count once A has been seen
/// Running for 50 ms. The round is contention only when A was Running both
/// before B's submit and after it returned.
fn two_windows(
    meter: &Meter,
    a: (&Workbench, &str),
    b: (&Workbench, &str),
    both_long: bool,
) -> Value {
    let before = meter.read();
    let a_submitted = Instant::now();
    let a_job = submit(a.0, a.1, LONG_JOIN);
    let a_running = wait_running(a.0, &a_job)
        .unwrap_or_else(|snapshot| panic!("the long join ended unseen Running: {snapshot:?}"));
    std::thread::sleep(Duration::from_millis(50));
    let a_before_b = job_state(a.0, &a_job);
    let b_submitted = Instant::now();
    let b_job = submit(b.0, b.1, if both_long { LONG_JOIN } else { SHORT_COUNT });
    let b_submit_returned = Instant::now();
    let a_after_b = job_state(a.0, &a_job);
    let mut a_end = None;
    let mut b_running = None;
    let mut b_end = None;
    let deadline = Instant::now() + Duration::from_secs(120);
    while a_end.is_none() || b_end.is_none() {
        if a_end.is_none() {
            let snapshot = a.0.poll_job(&a_job).unwrap().unwrap();
            if terminal(&snapshot) {
                a_end = Some((snapshot, Instant::now()));
            }
        }
        if b_end.is_none() {
            let snapshot = b.0.poll_job(&b_job).unwrap().unwrap();
            let now = Instant::now();
            if terminal(&snapshot) {
                b_end = Some((snapshot, now));
            } else if b_running.is_none() && state(&snapshot) == JobState::Running {
                b_running = Some(now);
            }
        }
        assert!(
            Instant::now() < deadline,
            "the two Windows' Queries did not finish"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let after = meter.read();
    let (a_snapshot, a_seen_end) = a_end.unwrap();
    let (b_snapshot, b_seen_end) = b_end.unwrap();
    assert_eq!(
        column_sum(&claim(a.0, &a_job, &a_snapshot), 0),
        LONG_JOIN_PAIRS
    );
    assert_eq!(
        column_sum(&claim(b.0, &b_job, &b_snapshot), 0),
        if both_long {
            LONG_JOIN_PAIRS
        } else {
            DEMO_ROWS
        }
    );
    let mut record = json!({
        "contention_formed": a_before_b == JobState::Running && a_after_b == JobState::Running,
        "a_state_before_b_submit": format!("{a_before_b:?}"),
        "a_state_after_b_submit": format!("{a_after_b:?}"),
        "a_running_seen_ms": milliseconds(a_running - a_submitted),
        "a_running_seen_to_b_submit_ms": milliseconds(b_submitted - a_running),
        "b_submit_call_ms": milliseconds(b_submit_returned - b_submitted),
        "b_running_seen_ms": b_running.map(|at| milliseconds(at - b_submitted)),
        "b_terminal_seen_ms": milliseconds(b_seen_end - b_submitted),
        "a_terminal_seen_after_b_submit_ms": milliseconds(a_seen_end - b_submitted),
        "b_terminal_seen_before_a": b_seen_end < a_seen_end,
        "a_worker_execution_ms": execution_ms(&a_snapshot),
        "b_worker_execution_ms": execution_ms(&b_snapshot),
        "b_worker_finalization_ms": finalization_ms(&b_snapshot),
    });
    meter.cpu(&mut record, "cpu_ms", before, after);
    meter
        .sampler
        .peak(&mut record, a_submitted, a_seen_end.max(b_seen_end));
    record
}

/// Five distinct legal Sessions in three owning Windows, all using real SQL.
/// A1 is Running before A2/A3 and B1/C1 arrive. Query concurrency is one.
fn queued_windows(meter: &Meter, sessions: &[(&Workbench, &str); 5]) -> Value {
    let before = meter.read();
    let started = Instant::now();
    let first = submit(sessions[0].0, sessions[0].1, LONG_JOIN);
    wait_running(sessions[0].0, &first).expect("A1 observed Running");
    std::thread::sleep(Duration::from_millis(50));
    let mut jobs = vec![first];
    let mut acknowledgements = Vec::new();
    for (workbench, session) in &sessions[1..] {
        let sent = Instant::now();
        jobs.push(submit(workbench, session, LONG_JOIN));
        acknowledgements.push(milliseconds(sent.elapsed()));
    }
    let formed = job_state(sessions[0].0, &jobs[0]) == JobState::Running
        && sessions
            .iter()
            .zip(&jobs)
            .skip(1)
            .all(|((workbench, _), job)| job_state(workbench, job) == JobState::Queued);
    let mut seen = [None; 5];
    let mut ended = [false; 5];
    let mut order = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(180);
    while ended.iter().any(|ended| !ended) {
        for (index, ((workbench, _), job)) in sessions.iter().zip(&jobs).enumerate() {
            if ended[index] {
                continue;
            }
            let snapshot = workbench.poll_job(job).unwrap().unwrap();
            if seen[index].is_none() && state(&snapshot) == JobState::Running {
                seen[index] = Some(milliseconds(started.elapsed()));
                order.push(index);
            }
            if terminal(&snapshot) {
                assert_eq!(
                    column_sum(&claim(workbench, job, &snapshot), 0),
                    LONG_JOIN_PAIRS
                );
                ended[index] = true;
            }
        }
        assert!(Instant::now() < deadline, "queued Windows did not drain");
        std::thread::sleep(Duration::from_millis(1));
    }
    if formed {
        assert_eq!(
            order,
            [0, 3, 4, 1, 2],
            "owning Windows rotate, A2 precedes A3"
        );
    }
    let mut record = json!({"contention_formed": formed, "labels": ["A1", "A2", "A3", "B1", "C1"],
        "running_seen_order": order, "running_seen_ms": seen, "queued_submit_call_ms": acknowledgements,
        "terminal_seen_ms": milliseconds(started.elapsed())});
    meter.cpu(&mut record, "cpu_ms", before, meter.read());
    meter.sampler.peak(&mut record, started, Instant::now());
    record
}

/// Apply the managed Worker settings with `query_concurrency` at `revision`,
/// as Settings does: through the registry, acknowledged by the Worker.
fn apply_query_concurrency(hosted: &HostedPlugin, revision: u64, query_concurrency: u64) -> Value {
    let started = Instant::now();
    hosted
        .process
        .worker_registry()
        .apply_worker_job_settings(
            revision,
            WorkerJobSettingsV1 {
                query_concurrency,
                ..WorkerJobSettingsV1::default()
            },
        )
        .unwrap();
    json!({
        "revision": revision,
        "query_concurrency": query_concurrency,
        "apply_ms": milliseconds(started.elapsed()),
    })
}

struct Fixtures {
    pages: PathBuf,
    pages_count: i64,
    representative: PathBuf,
}

/// Every workload of one mode, then the plugin's shutdown.
fn measure(mode: Mode, rounds: usize, unit: &CpuUnit, fixtures: &Fixtures) -> Value {
    let started = Instant::now();
    let hosted = match mode {
        Mode::InProcess => HostedPlugin::start("parquet"),
        Mode::Spawned => HostedPlugin::spawn("parquet"),
    };
    let start_ms = milliseconds(started.elapsed());
    let pid = match mode {
        Mode::InProcess => own_pid(),
        Mode::Spawned => match worker_children(&worker_binary())[..] {
            [pid] => pid,
            ref children => panic!("one Worker child per started plugin, not {children:?}"),
        },
    };
    // Declared after `hosted`, so a failure drops them, joining the sampler
    // and closing the second Window, before the Worker stops.
    let meter = Meter::start(pid, unit);
    let second = SecondWindow(hosted.process.create_workbench("window-b").unwrap());
    let a = &hosted.workbench;
    let b = &second.0;
    let mut checkpoints = vec![meter.checkpoint("started")];
    let mut opens = Vec::new();
    let pages = meter.open(&mut opens, a, "pages_at_cap", &fixtures.pages);
    let representative = meter.open(&mut opens, a, "representative", &fixtures.representative);
    let demo = meter.open(&mut opens, b, "canonical", &demo_fixture());
    let third = SecondWindow(hosted.process.create_workbench("window-c").unwrap());
    let a2 = meter.open(&mut opens, a, "representative_a2", &fixtures.representative);
    let a3 = meter.open(&mut opens, a, "representative_a3", &fixtures.representative);
    let b_long = meter.open(&mut opens, b, "representative_b", &fixtures.representative);
    let c_long = meter.open(
        &mut opens,
        &third.0,
        "representative_c",
        &fixtures.representative,
    );
    checkpoints.push(meter.checkpoint("opened"));
    let idle = meter.idle();

    let mut runs = Vec::new();
    for (name, sql) in METADATA {
        for round in 0..=rounds {
            let (record, batches) = meter.query(a, || submit(a, &pages, sql));
            match *name {
                "pages_count" => assert_eq!(column_sum(&batches, 0), fixtures.pages_count),
                _ => assert_eq!(rows(&batches), 10, "{name}"),
            }
            runs.push(labelled(record, name, round));
        }
    }
    checkpoints.push(meter.checkpoint("metadata"));

    let one_partition = with_target_partitions(a, &representative, 1);
    for round in 0..=rounds {
        // Alternated, so drift over the run does not favour either.
        for workload in [
            "cpu_aggregation/default_partitions",
            "cpu_aggregation/one_partition",
        ] {
            let settings = workload
                .ends_with("one_partition")
                .then(|| one_partition.clone());
            let (record, batches) = meter.query(a, || match settings {
                None => submit(a, &representative, CPU_AGGREGATION),
                Some(settings) => submit_with(a, &representative, CPU_AGGREGATION, settings),
            });
            assert_eq!(rows(&batches), 64);
            assert_eq!(column_sum(&batches, 1), CPU_AGGREGATION_PAIRS);
            assert_eq!(column_sum(&batches, 2), CPU_AGGREGATION_TOTAL);
            runs.push(labelled(record, workload, round));
        }
    }
    for round in 0..=rounds {
        let (record, batches) = meter.query(a, || submit(a, &representative, LONG_JOIN));
        assert_eq!(column_sum(&batches, 0), LONG_JOIN_PAIRS);
        runs.push(labelled(record, "long_join", round));
    }
    checkpoints.push(meter.checkpoint("cpu"));

    for round in 0..=rounds {
        let record = running_cancel(&meter, a, &representative);
        runs.push(labelled(record, "running_cancel", round));
    }
    checkpoints.push(meter.checkpoint("cancel"));

    let mut settings = Vec::new();
    for (concurrency, workload) in [
        (1, "two_windows/query_concurrency_1"),
        (2, "two_windows/query_concurrency_2"),
    ] {
        if concurrency == 2 {
            settings.push(apply_query_concurrency(&hosted, 1, 2));
        }
        for round in 0..=rounds {
            let record = two_windows(&meter, (a, &representative), (b, &demo), false);
            runs.push(labelled(record, workload, round));
        }
    }
    for round in 0..=rounds {
        let record = two_windows(&meter, (a, &representative), (b, &b_long), true);
        runs.push(labelled(
            record,
            "two_cpu_queries/query_concurrency_2",
            round,
        ));
    }
    settings.push(apply_query_concurrency(
        &hosted,
        2,
        WorkerJobSettingsV1::default().query_concurrency,
    ));
    checkpoints.push(meter.checkpoint("two_windows"));
    for round in 0..=rounds {
        let record = queued_windows(
            &meter,
            &[
                (a, &representative),
                (a, &a2),
                (a, &a3),
                (b, &b_long),
                (&third.0, &c_long),
            ],
        );
        runs.push(labelled(
            record,
            "three_windows/five_sessions/query_concurrency_1",
            round,
        ));
    }
    checkpoints.push(meter.checkpoint("queued_windows"));

    let record = json!({
        "mode": match mode {
            Mode::InProcess => "in_process",
            Mode::Spawned => "spawned",
        },
        "measured_process": match mode {
            Mode::InProcess => "this test process: Host, harness and the in-process Worker runtime together",
            Mode::Spawned => "the Worker child; harness_* fields are this test process (Host and harness)",
        },
        "start_ms": start_ms,
        "opens": opens,
        "idle": idle,
        "checkpoints": checkpoints,
        "settings_applied": settings,
        "runs": runs,
    });
    drop(third);
    drop(second);
    drop(meter);
    drop(hosted);
    record
}

#[test]
#[ignore = "runtime policy measurements; use scripts/probe-plugin-runtime.py --stages spawned"]
fn runtime_probe_runtime_policy() {
    let rounds = setting("PRISENA_PROBE_ROUNDS", 5, 11);
    // The spawned mode reads its Worker as this process's only child of
    // that binary, as the loss test does.
    let _serial = one_spawned_worker_at_a_time();
    let binary = worker_binary();
    assert!(worker_children(&binary).is_empty());
    let unit = CpuUnit::measure();
    let all = fixtures();
    let named = |name: &str| {
        all.iter()
            .find(|fixture| fixture.name == name)
            .unwrap_or_else(|| panic!("the build probe marked {name} for Queries"))
    };
    let fixtures = Fixtures {
        pages: named("pages_at_cap").path.clone(),
        pages_count: named("pages_at_cap").pages as i64,
        representative: named("representative").path.clone(),
    };
    let mut modes = Vec::new();
    for mode in [Mode::InProcess, Mode::Spawned] {
        modes.push(measure(mode, rounds, &unit, &fixtures));
    }
    // Shutdown drained the lanes and reaped the Worker's process group.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !worker_children(&binary).is_empty() {
        assert!(
            Instant::now() < deadline,
            "the spawned Worker outlived its shutdown"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    println!(
        "PRISENA_RUNTIME_PROBE {}",
        json!({
            "schemaVersion": 1,
            "kind": "runtime_policy",
            "executor_threads": setting("PRISENA_PROBE_EXECUTOR_THREADS", 1, 16),
            "cancel_after_ms": setting("PRISENA_PROBE_CANCEL_AFTER_MS", 200, 1_000),
            "rounds": rounds,
            "warmup_rounds": 1,
            "cpu_unit": unit.record,
            "metadata_corpus": METADATA.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            "query_policy": "defaults except a 60 s Query execution limit (default: none) as a backstop",
            "modes": modes,
            "scope": "Host API to the Parquet plugin; Job states polled every 1 ms, so *_seen_ms are sampled bounds; fetch, decode and claim are timed apart",
            "process": "proc_pid_rusage: CPU converted with the measured cpu_unit; footprint sampled every 10 ms (peak_*), lifetime max cumulative per process",
        })
    );
}
