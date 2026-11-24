//! Host-owned delivery of Worker Job events (ADR-0155 decision 7).
//!
//! A dispatch command hands its Job and the WebView's Channel to the
//! [`JobEventHub`]. The hub runs one watch task per Worker connection epoch.
//! It reads all of that connection's watched Jobs at once when a Job joins,
//! whenever the connection's Job channel pushes a snapshot (ADR-0168), and
//! at least every [`JOB_EVENT_INTERVAL`]; a reading is the snapshot last
//! pushed and costs no call. The hub pushes each Job's events in order:
//! `submitted`, `progress` whenever the reading changed, then exactly one
//! terminal event, after which the Job leaves the watch and its Channel is
//! dropped. A lost connection fails the Jobs it carried that had not settled.
//!
//! The watch also forgets what has settled (see [`forget_settled`]): at every
//! read for each Window it reads, and again whenever a result is
//! acknowledged or discarded.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use prisena_core::host_api::{
    FormatDispatchResponse, FormatJobEvent, FormatJobProgressState, FormatJobWorkerTiming,
    PluginPerformanceOutcome,
};
use prisena_core::{
    SelectedHostError, SelectedHostErrorCode, Workbench, WorkerPresentationBinding,
};
use prisena_format_plugin_host::contract::grpc_wire::{JobSnapshot, JobState, ResultDisposition};
use tauri::ipc::Channel;
use tokio::sync::Notify;

/// How often the Host reads a connection's watched Jobs when nothing wakes
/// it sooner. A Job that joins a watch is read at once, and so is every
/// snapshot the connection's Job channel pushes (ADR-0168); a reading costs
/// no call.
pub(crate) const JOB_EVENT_INTERVAL: Duration = Duration::from_millis(150);

/// The WebView's end of one dispatch: the Job's ordered events.
pub(crate) type JobEventChannel = Channel<FormatJobEvent>;

/// Every watched Job of the application, grouped by Worker connection epoch.
#[derive(Clone, Default)]
pub(crate) struct JobEventHub {
    inner: Arc<Mutex<HubState>>,
}

#[derive(Default)]
struct HubState {
    next_watch: u64,
    connections: BTreeMap<WorkerPresentationBinding, ConnectionWatch>,
}

struct ConnectionWatch {
    jobs: Vec<WatchedJob>,
    wake: Arc<Notify>,
}

struct WatchedJob {
    owner: String,
    id: u64,
    workbench: Arc<Workbench>,
    job_id: String,
    channel: JobEventChannel,
    last_progress: Option<FormatJobEvent>,
    started: Option<Instant>,
    readings: u64,
}

/// One read's batch of one connection: each watched Job with its Window.
type WatchBatch = Vec<(u64, Arc<Workbench>, String)>;

/// One reading of a watched Job.
struct Reading {
    job_id: String,
    reading: Result<Option<JobSnapshot>, SelectedHostError>,
}

impl JobEventHub {
    /// Follow one dispatched Job on its Channel. The Job is announced with
    /// `submitted` before this returns.
    pub(crate) fn watch(
        &self,
        workbench: Arc<Workbench>,
        dispatched: &FormatDispatchResponse,
        channel: JobEventChannel,
    ) {
        self.watch_inner(workbench, dispatched, channel, true);
    }

    #[cfg(prisena_remote_sources)]
    pub(crate) fn watch_after_copy(
        &self,
        workbench: Arc<Workbench>,
        dispatched: &FormatDispatchResponse,
        channel: JobEventChannel,
    ) {
        self.watch_inner(workbench, dispatched, channel, false);
    }

    fn watch_inner(
        &self,
        workbench: Arc<Workbench>,
        dispatched: &FormatDispatchResponse,
        channel: JobEventChannel,
        announce: bool,
    ) {
        let job_id = dispatched.job_id.clone();
        if announce {
            crate::performance_capture::recorder().job_started(workbench.window_id(), &job_id);
            let _ = channel.send(FormatJobEvent::Submitted {
                job_id: job_id.clone(),
            });
        }
        let Some(worker) = workbench.job_worker(&job_id) else {
            crate::performance_capture::recorder().job_settled(workbench.window_id(), &job_id);
            let _ = channel.send(host_failure(
                job_id,
                &SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"),
            ));
            return;
        };
        let Ok(mut state) = self.inner.lock() else {
            return;
        };
        state.next_watch += 1;
        let id = state.next_watch;
        let start = !state.connections.contains_key(&worker);
        let watch = state
            .connections
            .entry(worker.clone())
            .or_insert_with(|| ConnectionWatch {
                jobs: Vec::new(),
                wake: Arc::new(Notify::new()),
            });
        watch.jobs.push(WatchedJob {
            owner: workbench.window_id().to_owned(),
            id,
            workbench,
            job_id,
            channel,
            last_progress: None,
            started: crate::plugin_performance::started(),
            readings: 0,
        });
        // A running watch reads the new Job at once; a new one starts by reading.
        if !start {
            watch.wake.notify_one();
        }
        drop(state);
        if start {
            tauri::async_runtime::spawn(self.clone().run(worker));
        }
    }

    /// The number of Jobs currently watched on every connection.
    #[cfg(test)]
    fn watched(&self) -> usize {
        self.inner.lock().map_or(0, |state| {
            state
                .connections
                .values()
                .map(|watch| watch.jobs.len())
                .sum()
        })
    }

    async fn run(self, worker: WorkerPresentationBinding) {
        // What the connection's Job channel delivers wakes the watch at once.
        let mut pushed = None;
        loop {
            let Some((batch, wake)) = self.batch(&worker) else {
                return;
            };
            if pushed.is_none() {
                pushed = batch
                    .iter()
                    .find_map(|(_, workbench, _)| workbench.worker_job_changes(&worker));
            }
            // Mark what arrived so far as read before reading it.
            if let Some(pushed) = &mut pushed {
                pushed.borrow_and_update();
            }
            let reader = worker.clone();
            let readings = tauri::async_runtime::spawn_blocking(move || read(batch, &reader))
                .await
                .unwrap_or_default();
            self.apply(&worker, readings);
            if self.retire_if_idle(&worker) {
                return;
            }
            tokio::select! {
                () = wake.notified() => {}
                () = next_push(&mut pushed) => {}
                () = tokio::time::sleep(JOB_EVENT_INTERVAL) => {}
            }
        }
    }

    /// What this read covers, or `None` once the connection has no Job left
    /// (the watch is then removed under the same lock `watch` inserts under).
    fn batch(&self, worker: &WorkerPresentationBinding) -> Option<(WatchBatch, Arc<Notify>)> {
        let mut state = self.inner.lock().ok()?;
        let watch = state.connections.get(worker)?;
        if watch.jobs.is_empty() {
            state.connections.remove(worker);
            return None;
        }
        let batch = watch
            .jobs
            .iter()
            .map(|job| (job.id, Arc::clone(&job.workbench), job.job_id.clone()))
            .collect();
        Some((batch, Arc::clone(&watch.wake)))
    }

    fn retire_if_idle(&self, worker: &WorkerPresentationBinding) -> bool {
        let Ok(mut state) = self.inner.lock() else {
            return true;
        };
        match state.connections.get(worker) {
            Some(watch) if watch.jobs.is_empty() => {
                state.connections.remove(worker);
                true
            }
            Some(_) => false,
            None => true,
        }
    }

    /// Deliver the latest events. Terminal Jobs leave the watch.
    fn apply(&self, worker: &WorkerPresentationBinding, readings: Vec<(u64, Reading)>) {
        let mut deliveries = Vec::new();
        {
            let Ok(mut state) = self.inner.lock() else {
                return;
            };
            let Some(watch) = state.connections.get_mut(worker) else {
                return;
            };
            for (id, reading) in readings {
                let Some(position) = watch.jobs.iter().position(|job| job.id == id) else {
                    continue;
                };
                let job = &mut watch.jobs[position];
                job.readings += 1;
                let mut events = job.observe(reading);
                if let Some(FormatJobEvent::Failed {
                    worker: binding, ..
                }) = events.last_mut()
                {
                    *binding = Some(Box::new(worker.clone()));
                }
                let terminal = events.last().is_some_and(FormatJobEvent::is_terminal);
                if terminal {
                    let job = watch.jobs.remove(position);
                    job.observe_terminal(events.last());
                    deliveries.push((job.channel, events));
                } else if !events.is_empty() {
                    deliveries.push((job.channel.clone(), events));
                }
            }
        }
        for (channel, events) in deliveries {
            for event in events {
                let _ = channel.send(event);
            }
        }
    }
}

impl WatchedJob {
    fn observe(&mut self, reading: Reading) -> Vec<FormatJobEvent> {
        let Reading { job_id, reading } = reading;
        match reading {
            Err(error) => vec![host_failure(job_id, &error)],
            Ok(None) => vec![host_failure(
                job_id,
                &SelectedHostError::new(SelectedHostErrorCode::ReferenceNotFound, "job"),
            )],
            Ok(Some(snapshot)) => self.reading_events(&job_id, &snapshot),
        }
    }

    /// `progress` when the nonterminal reading differs from the last one sent,
    /// or the terminal event.
    fn reading_events(&mut self, job_id: &str, snapshot: &JobSnapshot) -> Vec<FormatJobEvent> {
        let event = reading_event(job_id, snapshot);
        if event.is_terminal() {
            return vec![event];
        }
        if self.last_progress.as_ref() == Some(&event) {
            return Vec::new();
        }
        self.last_progress = Some(event.clone());
        vec![event]
    }

    fn observe_terminal(&self, event: Option<&FormatJobEvent>) {
        let (job_id, outcome) = match event {
            Some(FormatJobEvent::Completed { job_id, .. }) => {
                (job_id, PluginPerformanceOutcome::Observed)
            }
            Some(FormatJobEvent::Canceled { job_id, .. }) => {
                (job_id, PluginPerformanceOutcome::Canceled)
            }
            Some(FormatJobEvent::Failed { job_id, .. }) => {
                (job_id, PluginPerformanceOutcome::Failed)
            }
            _ => return,
        };
        crate::plugin_performance::observe_watch(
            self.started,
            &self.owner,
            job_id,
            self.readings,
            outcome,
        );
        crate::performance_capture::recorder().job_settled(&self.owner, job_id);
    }
}

/// Resolves when the connection's Job channel delivers a snapshot or ends;
/// never without a subscription, or once the connection is gone.
async fn next_push(pushed: &mut Option<tokio::sync::watch::Receiver<u64>>) {
    match pushed {
        Some(receiver) => {
            if receiver.changed().await.is_err() {
                *pushed = None;
                std::future::pending::<()>().await;
            }
        }
        None => std::future::pending().await,
    }
}

/// Forget what has settled for one Window on one Worker connection epoch:
/// its Jobs whose results were acknowledged, discarded, attached, never
/// produced or left unclaimed past their frozen `unclaimed_result_seconds`
/// (`Workbench::forget_settled_jobs`). Blocking.
pub(crate) fn forget_settled(workbench: &Workbench, worker: &WorkerPresentationBinding) {
    let _ = workbench.forget_settled_jobs(worker);
}

/// Read one batch: every watched Job of each Window, from what its channel
/// last pushed. Then forget what has
/// settled for every Window read. Blocking.
fn read(batch: WatchBatch, worker: &WorkerPresentationBinding) -> Vec<(u64, Reading)> {
    /// One Window's watched Jobs: watch ids and Host Job ids.
    struct WindowJobs {
        workbench: Arc<Workbench>,
        jobs: Vec<(u64, String)>,
    }
    let mut readings = Vec::with_capacity(batch.len());
    let mut windows: Vec<WindowJobs> = Vec::new();
    for (id, workbench, job_id) in batch {
        match windows
            .iter_mut()
            .find(|window| Arc::ptr_eq(&window.workbench, &workbench))
        {
            Some(window) => window.jobs.push((id, job_id)),
            None => windows.push(WindowJobs {
                workbench,
                jobs: vec![(id, job_id)],
            }),
        }
    }
    for WindowJobs { workbench, jobs } in windows {
        let job_ids = jobs
            .iter()
            .map(|(_, job_id)| job_id.clone())
            .collect::<Vec<_>>();
        let polled = workbench.poll_jobs(&job_ids);
        for ((id, job_id), reading) in jobs.into_iter().zip(polled) {
            if let Ok(Some(snapshot)) = &reading {
                observe_worker_diagnostics(&workbench, &job_id, snapshot);
                #[cfg(prisena_remote_sources)]
                if snapshot.state == JobState::Succeeded as i32
                    && let Some(grace) = workbench.copy_result_grace(&job_id)
                {
                    let pending = Arc::downgrade(&workbench);
                    let worker = worker.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(grace).await;
                        if let Some(workbench) = pending.upgrade() {
                            let _ = tauri::async_runtime::spawn_blocking(move || {
                                workbench.forget_settled_jobs(&worker)
                            })
                            .await;
                        }
                    });
                }
            }
            #[cfg(prisena_remote_sources)]
            if !matches!(&reading, Ok(Some(_))) {
                workbench.retire_lost_copy_job(&job_id);
            }
            readings.push((id, Reading { job_id, reading }));
        }
        forget_settled(&workbench, worker);
    }
    readings
}

fn observe_worker_diagnostics(workbench: &Workbench, job_id: &str, snapshot: &JobSnapshot) {
    if !crate::plugin_performance::collecting() {
        return;
    }
    workbench.bind_job_diagnostics(job_id);
    if snapshot.worker_timing.is_none() {
        return;
    }
    let binding = workbench.job_worker(job_id);
    crate::plugin_performance::observe_worker_timing(
        snapshot,
        job_id,
        workbench.window_id(),
        binding.as_ref(),
    );
    if let Ok(Some((provider, counts))) = workbench.wire_counts_for_job(job_id) {
        crate::plugin_performance::observe_wire_counts(
            workbench.window_id(),
            &provider,
            job_id,
            counts,
            binding
                .as_ref()
                .map(|binding| binding.epoch_reference.as_str()),
        );
    }
}

/// The event one reading of a known Job states.
fn reading_event(job_id: &str, snapshot: &JobSnapshot) -> FormatJobEvent {
    let job_id = job_id.to_owned();
    // A failed or canceled Query may leave its partial Run Evidence to claim
    // (ADR-0181).
    let result_available = snapshot.result.is_some()
        && snapshot.result_disposition == ResultDisposition::Available as i32;
    let progress_state = match JobState::try_from(snapshot.state) {
        Ok(JobState::Succeeded) => {
            return FormatJobEvent::Completed {
                job_id,
                worker_timing: worker_timing(snapshot),
            };
        }
        Ok(JobState::Canceled) => {
            return FormatJobEvent::Canceled {
                job_id,
                result_available,
            };
        }
        Ok(JobState::Failed) => {
            let failure = snapshot.failure.as_ref();
            let mut evidence = failure
                .and_then(|failure| {
                    prisena_format_plugin_host::contract::OperationFailureV1::from_wire(failure)
                        .ok()
                })
                .unwrap_or_default();
            if !crate::format_plugin_runtime::developer_detail_enabled() {
                evidence.clear_developer_detail();
            }
            return FormatJobEvent::Failed {
                job_id,
                code: failure
                    .and_then(|failure| failure.code.clone())
                    .unwrap_or_else(|| "unspecified".to_owned()),
                subject: failure.and_then(|failure| failure.subject.clone()),
                diagnostic: evidence.diagnostic,
                detail_omitted: failure.is_some_and(|failure| failure.detail_omitted),
                origin: evidence.origin,
                developer_detail: evidence.developer_detail,
                developer_detail_omitted: evidence.developer_detail_omitted,
                worker: None,
                worker_timing: worker_timing(snapshot),
                result_available,
            };
        }
        Ok(JobState::Queued) => FormatJobProgressState::Queued,
        Ok(JobState::AwaitingCredentials) => FormatJobProgressState::AwaitingCredentials,
        Ok(JobState::Running) => FormatJobProgressState::Running,
        Ok(JobState::Canceling) => FormatJobProgressState::Canceling,
        Ok(JobState::Unspecified) | Err(_) => {
            return host_failure(
                job_id,
                &SelectedHostError::new(SelectedHostErrorCode::InvalidState, "job-state"),
            );
        }
    };
    let progress = snapshot.progress.clone().unwrap_or_default();
    FormatJobEvent::Progress {
        job_id,
        state: progress_state,
        phase: progress.phase,
        completed: progress.completed,
        total: progress.total,
        current_table: progress.current_table,
        current_format: progress.current_format,
        acknowledged_rows: progress.acknowledged_rows,
        completed_outputs: progress.completed_outputs,
        total_outputs: progress.total_outputs,
    }
}

/// The Worker's diagnostic timing a terminal event forwards: its bounded
/// numbers, never text, and nothing when it reported none.
fn worker_timing(snapshot: &JobSnapshot) -> Option<FormatJobWorkerTiming> {
    snapshot
        .worker_timing
        .as_ref()
        .and_then(FormatJobWorkerTiming::from_worker)
}

/// A `failed` event carrying a Host error's fixed code and subject.
pub(crate) fn host_failure(job_id: String, error: &SelectedHostError) -> FormatJobEvent {
    FormatJobEvent::Failed {
        job_id,
        code: serde_json::to_value(error.code)
            .ok()
            .and_then(|code| code.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unspecified".to_owned()),
        subject: (!error.subject.is_empty()).then(|| error.subject.clone()),
        diagnostic: None,
        detail_omitted: false,
        origin: None,
        developer_detail: None,
        developer_detail_omitted: false,
        worker: None,
        worker_timing: None,
        // The Host lost the Job: nothing it can claim is left.
        result_available: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_worker::{TestWorker, prepare_open};
    use tauri::ipc::InvokeResponseBody;

    #[test]
    #[ignore = "actual in-process watch timing; use scripts/probe-plugin-runtime.py"]
    fn runtime_probe_watch_observation_lag() {
        use crate::test_worker::LifecycleTestAdapter;
        use prisena_format_worker_runtime::{
            AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, JobExecutionContext,
            RetainedProjectionRequest,
        };
        struct TimedAdapter {
            inner: LifecycleTestAdapter,
            returned: Arc<Mutex<Option<Instant>>>,
        }
        impl FormatWorkerAdapter for TimedAdapter {
            fn execute(
                &self,
                job: AdapterJob,
                context: JobExecutionContext,
            ) -> Result<AdapterResult, AdapterFailure> {
                let result = self.inner.execute(job, context);
                *self.returned.lock().unwrap() = Some(Instant::now());
                result
            }
            fn project_retained(
                &self,
                request: RetainedProjectionRequest,
            ) -> Result<AdapterResult, AdapterFailure> {
                self.inner.project_retained(request)
            }
            fn release_session(&self, session: &str) {
                self.inner.release_session(session);
            }
        }
        let returned = Arc::new(Mutex::new(None));
        let worker = TestWorker::start_with_adapter(
            "epoch-watch-probe",
            Arc::new(TimedAdapter {
                inner: LifecycleTestAdapter::default(),
                returned: Arc::clone(&returned),
            }),
        );
        let (_process, workbench) = worker.workbench("window-watch-probe");
        let hub = JobEventHub::default();
        let mut samples = Vec::new();
        for round in 0..3 {
            for hold_ms in [10, 40, 80, 120, 160, 200, 260] {
                *returned.lock().unwrap() = None;
                let completed = Arc::new(Mutex::new(None));
                let received = Arc::clone(&completed);
                let events = Arc::new(Mutex::new(Vec::new()));
                let captured = Arc::clone(&events);
                let channel = Channel::new(move |body| {
                    let InvokeResponseBody::Json(json) = body else {
                        panic!("JSON event")
                    };
                    let event: serde_json::Value = serde_json::from_str(&json).unwrap();
                    if event["kind"] == "completed" {
                        *received.lock().unwrap() = Some(Instant::now());
                    }
                    captured.lock().unwrap().push(event);
                    Ok(())
                });
                let sequence = prepare_open(
                    &workbench,
                    &format!("open-probe-{round}-{hold_ms}"),
                    &serde_json::json!({"holdMillis":hold_ms}).to_string(),
                );
                let dispatched = submit(&workbench, sequence);
                let job = dispatched.job_id.clone();
                let binding = workbench.job_worker(&job).unwrap();
                hub.watch(Arc::clone(&workbench), &dispatched, channel);
                let seen = wait_until(&events, terminal);
                assert_eq!(seen.last().unwrap()["kind"], "completed");
                let returned = returned.lock().unwrap().unwrap();
                let received = completed.lock().unwrap().unwrap();
                samples.push(serde_json::json!({"requested_hold_ms":hold_ms,"round":round,
                    "adapter_return_to_channel_ms":received.duration_since(returned).as_secs_f64()*1000.0}));
                let reference = workbench.poll_job(&job).unwrap().unwrap().result.unwrap();
                workbench.discard_result(&job, reference).unwrap();
                forget_settled(&workbench, &binding);
            }
        }
        println!(
            "PRISENA_RUNTIME_PROBE {}",
            serde_json::json!({"schemaVersion":1,"kind":"watch_lag",
            "poll_interval_ms":JOB_EVENT_INTERVAL.as_millis(),"samples":samples,
            "scope":"actual JobEventHub + in-process lifecycle Worker + recording Channel, one Window/Job at a time",
            "clock":"monotonic Instant recorded in adapter return and Channel callback",
            "includes":"runtime finalization + Job channel push + watch read + Channel delivery; not WebView rendering"})
        );
    }

    /// A Channel without a WebView that records every event it is sent.
    fn recording_channel() -> (JobEventChannel, Arc<Mutex<Vec<serde_json::Value>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&events);
        let channel = Channel::new(move |body| {
            let InvokeResponseBody::Json(json) = body else {
                panic!("a Job event is JSON");
            };
            recorded
                .lock()
                .unwrap()
                .push(serde_json::from_str::<serde_json::Value>(&json).unwrap());
            Ok(())
        });
        (channel, events)
    }

    fn wait_until(
        events: &Mutex<Vec<serde_json::Value>>,
        done: impl Fn(&[serde_json::Value]) -> bool,
    ) -> Vec<serde_json::Value> {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let seen = events.lock().unwrap().clone();
            if done(&seen) {
                return seen;
            }
            assert!(Instant::now() < deadline, "no such events: {seen:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn terminal(events: &[serde_json::Value]) -> bool {
        events.last().is_some_and(|event| {
            matches!(
                event["kind"].as_str(),
                Some("completed" | "failed" | "canceled")
            )
        })
    }

    fn submit(workbench: &Workbench, sequence: u64) -> FormatDispatchResponse {
        FormatDispatchResponse {
            job_id: workbench.submit_prepared(sequence).unwrap(),
        }
    }

    fn watch(
        hub: &JobEventHub,
        workbench: &Arc<Workbench>,
        dispatched: &FormatDispatchResponse,
    ) -> Arc<Mutex<Vec<serde_json::Value>>> {
        let (channel, events) = recording_channel();
        hub.watch(Arc::clone(workbench), dispatched, channel);
        events
    }

    /// Every event but the first and the last is a nonterminal `progress` of
    /// the same Job, and no two consecutive ones repeat a reading.
    fn assert_progress_between(events: &[serde_json::Value], job_id: &str) {
        let middle = &events[1..events.len() - 1];
        for event in middle {
            assert_eq!(event["kind"], "progress", "{events:?}");
            assert_eq!(event["jobId"], job_id);
            assert!(matches!(
                event["state"].as_str(),
                Some("queued" | "awaitingCredentials" | "running" | "canceling")
            ));
        }
        assert!(
            middle.windows(2).all(|pair| pair[0] != pair[1]),
            "a repeated reading was pushed again: {events:?}"
        );
    }

    #[test]
    fn epoch_loss_finishes_the_watch_once() {
        let worker = TestWorker::start("epoch-events-observed-loss");
        let (_process, workbench) = worker.workbench("window-events-observed-loss");
        let sequence = prepare_open(&workbench, "open-observed-loss", r#"{"holdMillis":500}"#);
        let dispatched = submit(&workbench, sequence);
        worker.connection.abort();
        let events = wait_until(
            &watch(&JobEventHub::default(), &workbench, &dispatched),
            terminal,
        );
        assert_eq!(events.last().unwrap()["code"], "workerEpochFailed");
        assert_eq!(
            events
                .iter()
                .filter(|event| event["kind"] == "failed")
                .count(),
            1
        );
    }

    #[test]
    fn a_completed_job_pushes_submitted_then_changed_progress_then_completed() {
        let worker = TestWorker::start("epoch-events-complete");
        let (_process, workbench) = worker.workbench("window-events-complete");
        let hub = JobEventHub::default();
        let sequence = prepare_open(&workbench, "open-complete", r#"{"holdMillis":400}"#);
        let dispatched = submit(&workbench, sequence);
        let job_id = dispatched.job_id.clone();
        crate::performance_capture::recorder().job_started(workbench.window_id(), &job_id);
        let events = watch(&hub, &workbench, &dispatched);
        let events = wait_until(&events, terminal);
        assert_eq!(
            events[0],
            serde_json::json!({ "kind": "submitted", "jobId": job_id })
        );
        let (completed, timing) = split_worker_timing(events.last().unwrap());
        assert_eq!(
            completed,
            serde_json::json!({ "kind": "completed", "jobId": job_id })
        );
        // The Worker timed the adapter, which held for 400 ms.
        let execution =
            timing.expect("a completed Job forwards its Worker timing")["executionMicros"]
                .as_u64()
                .unwrap();
        assert!(execution >= 400_000, "{execution}");
        assert_progress_between(&events, &job_id);
        assert!(
            events.iter().any(|event| event["kind"] == "progress"
                && event["state"] == "running"
                && event["phase"] == "capture"
                && event["completed"] == "1"
                && event["total"] == "2"),
            "{events:?}"
        );
        // The terminal Job left the watch and the connection's task retired.
        let deadline = Instant::now() + Duration::from_secs(5);
        while hub.watched() > 0 || !hub.inner.lock().unwrap().connections.is_empty() {
            assert!(Instant::now() < deadline, "the watch was not retired");
            std::thread::sleep(Duration::from_millis(5));
        }
        // The result stays claimable after its events: the Job is delivered, not consumed.
        assert!(workbench.fetch_result(&job_id).unwrap().is_some());
    }

    /// A terminal event without its optional Worker timing, and that timing
    /// once checked to hold only numbers: durations and a byte count, under
    /// whatever stage names the Worker reports.
    fn split_worker_timing(
        event: &serde_json::Value,
    ) -> (serde_json::Value, Option<serde_json::Value>) {
        let mut event = event.clone();
        let timing = event.as_object_mut().unwrap().remove("workerTiming");
        if let Some(timing) = &timing {
            let fields = timing.as_object().unwrap();
            assert!(!fields.is_empty());
            for (name, value) in fields {
                assert!(
                    name.ends_with("Micros") || name.ends_with("Bytes"),
                    "{name}"
                );
                assert!(value.is_u64(), "{name}: {value}");
            }
        }
        (event, timing)
    }

    #[test]
    fn terminal_events_forward_only_the_workers_bounded_timing_numbers() {
        use prisena_core::host_api::MAX_JOB_WORKER_TIMING_MICROS;
        use prisena_format_plugin_host::contract::OperationFailureV1;
        use prisena_format_plugin_host::contract::grpc_wire::WorkerJobTiming;
        let timing = WorkerJobTiming {
            execution_micros: Some(1_561_638),
            finalization_micros: Some(MAX_JOB_WORKER_TIMING_MICROS + 1),
            private_result_bytes: Some(32_768),
            open_capture_micros: Some(1_402_116),
            // A saturated phase is no reading.
            open_read_micros: Some(u64::MAX),
            ..Default::default()
        };
        let snapshot = |state: JobState, timing: Option<WorkerJobTiming>| JobSnapshot {
            state: state as i32,
            failure: (state == JobState::Failed).then(|| {
                OperationFailureV1 {
                    code: "sourceChanged".into(),
                    subject: "/private/source.parquet".into(),
                    diagnostic: None,
                    detail_omitted: false,
                    ..Default::default()
                }
                .to_wire()
            }),
            worker_timing: timing,
            ..Default::default()
        };
        let forwarded = serde_json::json!({
            "executionMicros": 1_561_638, "privateResultBytes": 32_768,
            "openCaptureMicros": 1_402_116,
        });
        let event = |state, timing| {
            serde_json::to_value(reading_event("job-1", &snapshot(state, timing))).unwrap()
        };

        let completed = event(JobState::Succeeded, Some(timing));
        assert_eq!(
            completed,
            serde_json::json!({ "kind": "completed", "jobId": "job-1", "workerTiming": forwarded })
        );
        let failed = event(JobState::Failed, Some(timing));
        assert_eq!(failed["workerTiming"], forwarded);
        // The timing carries no text: only the failure's own fields do.
        let (_, failed_timing) = split_worker_timing(&failed);
        assert!(!failed_timing.unwrap().to_string().contains("source"));

        // Without a reported timing, or with nothing in bounds, the field is absent.
        for timing in [
            None,
            Some(WorkerJobTiming {
                execution_micros: Some(u64::MAX),
                ..Default::default()
            }),
        ] {
            for state in [JobState::Succeeded, JobState::Failed] {
                assert!(event(state, timing).get("workerTiming").is_none());
            }
        }
        // Neither a canceled Job nor a progress reading forwards it.
        for state in [JobState::Canceled, JobState::Running] {
            assert!(event(state, Some(timing)).get("workerTiming").is_none());
        }
        // A Host failure has no Worker timing to forward.
        let host = serde_json::to_value(host_failure(
            "job-1".into(),
            &SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "job"),
        ))
        .unwrap();
        assert!(host.get("workerTiming").is_none());
    }

    /// A failed or canceled Query that left its partial Run Evidence to
    /// claim says so on its terminal event (ADR-0181); once that result is
    /// claimed, or when the Host lost the Job, it does not.
    #[test]
    fn an_interrupted_reading_with_claimable_evidence_states_its_result() {
        use prisena_format_plugin_host::contract::grpc_wire::{JobFailure, ResultReference};
        let reading = |state: JobState, disposition: ResultDisposition, result: bool| {
            serde_json::to_value(reading_event(
                "job-1",
                &JobSnapshot {
                    state: state as i32,
                    result_disposition: disposition as i32,
                    failure: (state == JobState::Failed).then(|| JobFailure {
                        code: Some("queryExecutionFailed".into()),
                        subject: Some("query".into()),
                        ..Default::default()
                    }),
                    result: result.then(ResultReference::default),
                    ..Default::default()
                },
            ))
            .unwrap()
        };
        assert_eq!(
            reading(JobState::Failed, ResultDisposition::Available, true),
            serde_json::json!({
                "kind": "failed", "jobId": "job-1", "code": "queryExecutionFailed",
                "subject": "query", "resultAvailable": true,
            })
        );
        assert_eq!(
            reading(JobState::Canceled, ResultDisposition::Available, true),
            serde_json::json!({ "kind": "canceled", "jobId": "job-1", "resultAvailable": true })
        );
        for (state, disposition, result) in [
            (JobState::Failed, ResultDisposition::Claimed, true),
            (JobState::Canceled, ResultDisposition::Discarded, true),
            (JobState::Failed, ResultDisposition::Unspecified, false),
            (JobState::Canceled, ResultDisposition::Unspecified, false),
        ] {
            assert!(
                reading(state, disposition, result)
                    .get("resultAvailable")
                    .is_none()
            );
        }
        let lost = serde_json::to_value(host_failure(
            "job-1".into(),
            &SelectedHostError::new(SelectedHostErrorCode::WorkerEpochFailed, "worker-epoch"),
        ))
        .unwrap();
        assert!(lost.get("resultAvailable").is_none());
    }

    #[test]
    fn terminal_reading_preserves_public_diagnostic_and_explicit_omission() {
        use prisena_format_plugin_host::contract::{
            OperationDiagnosticV1, OperationFailureStage, OperationFailureV1,
        };
        let mut failure = OperationFailureV1 {
            code: "queryPlanningFailed".into(),
            subject: "sql".into(),
            diagnostic: OperationDiagnosticV1::public_message(
                OperationFailureStage::Planning,
                "No field named missing_column.",
            ),
            detail_omitted: false,
            ..Default::default()
        }
        .to_wire();
        let snapshot = |failure| JobSnapshot {
            state: JobState::Failed as i32,
            failure: Some(failure),
            ..Default::default()
        };
        let event =
            serde_json::to_value(reading_event("job-1", &snapshot(failure.clone()))).unwrap();
        assert_eq!(event["code"], "queryPlanningFailed");
        assert_eq!(
            event["diagnostic"]["message"],
            "No field named missing_column."
        );
        assert_eq!(event["diagnostic"]["stage"], "planning");
        failure.diagnostic = None;
        failure.detail_omitted = true;
        let event = serde_json::to_value(reading_event("job-1", &snapshot(failure))).unwrap();
        assert_eq!(event["detailOmitted"], true);
        assert!(event.get("diagnostic").is_none());
    }

    #[test]
    fn a_failed_job_pushes_the_worker_failure_code_and_subject() {
        let worker = TestWorker::start("epoch-events-failed");
        let (_process, workbench) = worker.workbench("window-events-failed");
        let hub = JobEventHub::default();
        let sequence = prepare_open(&workbench, "open-failed", r#"{"fail":"sourceChanged"}"#);
        let dispatched = submit(&workbench, sequence);
        let job_id = dispatched.job_id.clone();
        let binding = workbench.job_worker(&job_id).unwrap();
        crate::performance_capture::recorder().job_started(workbench.window_id(), &job_id);
        let events = wait_until(&watch(&hub, &workbench, &dispatched), terminal);
        assert_eq!(events[0]["kind"], "submitted");
        let (failed, _timing) = split_worker_timing(events.last().unwrap());
        assert_eq!(
            failed,
            serde_json::json!({
                "kind": "failed", "jobId": job_id, "code": "sourceChanged", "subject": "source",
                "worker": binding,
            })
        );
        assert_progress_between(&events, &job_id);
    }

    #[test]
    fn a_canceled_job_pushes_canceled_after_the_cancel_command() {
        let worker = TestWorker::start("epoch-events-canceled");
        let (_process, workbench) = worker.workbench("window-events-canceled");
        let hub = JobEventHub::default();
        let sequence = prepare_open(&workbench, "open-canceled", r#"{"holdUntilCanceled":true}"#);
        let dispatched = submit(&workbench, sequence);
        let job_id = dispatched.job_id.clone();
        crate::performance_capture::recorder().job_started(workbench.window_id(), &job_id);
        let events = watch(&hub, &workbench, &dispatched);
        wait_until(&events, |events| {
            events.iter().any(|event| event["state"] == "running")
        });
        assert!(!terminal(&events.lock().unwrap()));
        workbench.cancel_job(&job_id).unwrap();
        let events = wait_until(&events, terminal);
        assert_eq!(
            events.last().unwrap(),
            &serde_json::json!({ "kind": "canceled", "jobId": job_id })
        );
        assert_progress_between(&events, &job_id);
        assert_eq!(
            events
                .iter()
                .filter(|event| event["kind"] == "submitted")
                .count(),
            1
        );
    }

    /// Dispatch one Open, follow it on the hub to its terminal event, and
    /// return its Host Job id.
    fn complete_open(
        hub: &JobEventHub,
        workbench: &Arc<Workbench>,
        open_request_id: &str,
    ) -> String {
        let sequence = prepare_open(workbench, open_request_id, "{}");
        let dispatched = submit(workbench, sequence);
        let job_id = dispatched.job_id.clone();
        crate::performance_capture::recorder().job_started(workbench.window_id(), &job_id);
        let events = wait_until(&watch(hub, workbench, &dispatched), terminal);
        assert_eq!(events.last().unwrap()["kind"], "completed", "{events:?}");
        job_id
    }

    /// Settle a completed Job as the WebView does when it refuses a result:
    /// read its result reference and discard it.
    fn discard(workbench: &Workbench, job_id: &str) {
        let reference = workbench.poll_job(job_id).unwrap().unwrap().result.unwrap();
        workbench.discard_result(job_id, reference).unwrap();
    }

    #[test]
    fn a_long_session_forgets_each_settled_job() {
        let worker = TestWorker::start("epoch-events-long-session");
        let (_process, workbench) = worker.workbench("window-events-long-session");
        let hub = JobEventHub::default();
        // Each Job is settled after its watch ended and leaves the Window.
        for index in 0..12 {
            let job_id = complete_open(&hub, &workbench, &format!("open-long-session-{index}"));
            discard(&workbench, &job_id);
            assert!(workbench.job_worker(&job_id).is_none());
        }
        complete_open(&hub, &workbench, "open-long-session-final");
    }

    #[test]
    fn an_unacknowledged_result_is_kept_until_it_settles() {
        let worker = TestWorker::start("epoch-events-unacknowledged");
        let (_process, workbench) = worker.workbench("window-events-unacknowledged");
        let hub = JobEventHub::default();
        // The first result is neither acknowledged nor discarded yet; the
        // three after it are settled, each followed by a forgetting pass.
        let pending_job = complete_open(&hub, &workbench, "open-pending");
        let binding = workbench.job_worker(&pending_job).unwrap();
        for name in ["open-settled-1", "open-settled-2", "open-settled-3"] {
            let job_id = complete_open(&hub, &workbench, name);
            discard(&workbench, &job_id);
            forget_settled(&workbench, &binding);
            assert!(workbench.job_worker(&job_id).is_none());
        }
        // The pending result stays claimable and tracked.
        assert!(workbench.fetch_result(&pending_job).unwrap().is_some());
        assert!(workbench.job_worker(&pending_job).is_some());
        // Once settled, it leaves the Window too.
        discard(&workbench, &pending_job);
        forget_settled(&workbench, &binding);
        assert!(workbench.job_worker(&pending_job).is_none());
        complete_open(&hub, &workbench, "open-after-settlement");
    }

    #[test]
    fn a_closed_window_fails_its_jobs() {
        let worker = TestWorker::start("epoch-events-closed");
        let (_process, workbench) = worker.workbench("window-events-closed");
        let hub = JobEventHub::default();
        let sequence = prepare_open(&workbench, "open-closed", r#"{"holdUntilCanceled":true}"#);
        let dispatched = submit(&workbench, sequence);
        let job_id = dispatched.job_id.clone();
        crate::performance_capture::recorder().job_started(workbench.window_id(), &job_id);
        let events = watch(&hub, &workbench, &dispatched);
        wait_until(&events, |events| {
            events.iter().any(|event| event["state"] == "running")
        });
        workbench.fence();
        let events = wait_until(&events, terminal);
        let last = events.last().unwrap();
        assert_eq!(last["kind"], "failed");
        assert_eq!(last["jobId"], job_id);
        assert!(last["code"].is_string());
    }
}
