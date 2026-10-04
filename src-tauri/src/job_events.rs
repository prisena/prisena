//! Host-owned delivery of Worker Job events (ADR-0155 decision 7).
//!
//! A dispatch command hands its Job and the WebView's Channel to the
//! [`JobEventHub`]. The hub runs one watch task per Worker connection epoch.
//! It reads all of that connection's watched Jobs at once when a Job joins,
//! whenever the connection's Job channel pushes a snapshot (ADR-0168), and
//! at least every [`JOB_EVENT_INTERVAL`]; a reading is the snapshot last
//! pushed and costs no call. The hub answers credential requests and pushes
//! each Job's events in order: `submitted`, `progress` whenever the reading
//! changed, then exactly one terminal event, after which the Job leaves the
//! watch and its Channel is dropped. A lost connection fails the Jobs it
//! carried that had not settled.
//!
//! The watch also forgets what has settled (see [`forget_settled`]): at every
//! read for each Window it reads, and again whenever a result is
//! acknowledged or discarded.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use prisena_core::connection_registry::{AccessLease, SessionAccessIntent};
use prisena_core::host_api::{
    FormatDispatchResponse, FormatJobEvent, FormatJobProgressState, PluginPerformanceOutcome,
};
use prisena_core::{
    PendingCredentialResolution, SelectedHostError, SelectedHostErrorCode, Workbench,
    WorkerPresentationBinding,
};
use prisena_format_plugin_host::contract::grpc_wire::{JobState, SubmissionSnapshot};
use tauri::ipc::Channel;
use tokio::sync::Notify;

/// How often the Host reads a connection's watched Jobs when nothing wakes
/// it sooner. A Job that joins a watch is read at once, and so is every
/// snapshot the connection's Job channel pushes (ADR-0168); a reading costs
/// no call.
pub(crate) const JOB_EVENT_INTERVAL: Duration = Duration::from_millis(150);

/// The WebView's end of one dispatch: the Job's ordered events.
pub(crate) type JobEventChannel = Channel<FormatJobEvent>;

pub(crate) type CredentialFuture =
    Pin<Box<dyn Future<Output = Result<AccessLease, &'static str>> + Send>>;

/// Resolves the fresh credentials a remote Job asks for at readiness. Local
/// and anonymous Jobs never ask.
pub(crate) trait JobCredentials: Send + Sync + 'static {
    fn resolve(&self, intent: SessionAccessIntent) -> CredentialFuture;
}

impl JobCredentials for crate::connection_runtime::ApplicationRegistryState {
    fn resolve(&self, intent: SessionAccessIntent) -> CredentialFuture {
        let registry = self.clone();
        Box::pin(async move { registry.resolve_worker_job_credentials(intent).await })
    }
}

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
    id: u64,
    workbench: Arc<Workbench>,
    job_id: String,
    channel: JobEventChannel,
    credentials: Arc<dyn JobCredentials>,
    last_progress: Option<FormatJobEvent>,
    started: Option<Instant>,
    readings: u64,
}

/// One read's batch of one connection: each watched Job with its Window.
type WatchBatch = Vec<(u64, Arc<Workbench>, String)>;

/// One reading of one watched Job, and the credential request it carries.
struct Reading {
    job_id: String,
    reading: Result<Option<SubmissionSnapshot>, SelectedHostError>,
    credentials: Result<Option<PendingCredentialResolution>, SelectedHostError>,
}

/// One credential request to answer for one watch.
struct CredentialTask {
    watch: u64,
    job_id: String,
    workbench: Arc<Workbench>,
    credentials: Arc<dyn JobCredentials>,
    pending: PendingCredentialResolution,
}

impl JobEventHub {
    /// Follow one dispatched Job on its Channel. The Job is announced with
    /// `submitted` before this returns; a dispatch that names no Job
    /// registers nothing and drops the Channel.
    pub(crate) fn watch(
        &self,
        workbench: Arc<Workbench>,
        dispatched: &FormatDispatchResponse,
        channel: JobEventChannel,
        credentials: Arc<dyn JobCredentials>,
    ) {
        let Some(job_id) = dispatched.job_id.clone() else {
            return;
        };
        let _ = channel.send(FormatJobEvent::Submitted {
            job_id: job_id.clone(),
            submission_sequence: dispatched.submission_sequence,
        });
        let Some(worker) = workbench.job_worker(&job_id) else {
            let _ = channel.send(host_failure(
                Some(job_id),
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
            id,
            workbench,
            job_id,
            channel,
            credentials,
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
            for task in self.apply(&worker, readings) {
                self.answer_credentials(&worker, task).await;
            }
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

    /// Turn one read's readings into events, push them, and return the
    /// credential requests to answer. Terminal Jobs leave the watch.
    fn apply(
        &self,
        worker: &WorkerPresentationBinding,
        readings: Vec<(u64, Reading)>,
    ) -> Vec<CredentialTask> {
        let mut deliveries = Vec::new();
        let mut tasks = Vec::new();
        {
            let Ok(mut state) = self.inner.lock() else {
                return tasks;
            };
            let Some(watch) = state.connections.get_mut(worker) else {
                return tasks;
            };
            for (id, reading) in readings {
                let Some(position) = watch.jobs.iter().position(|job| job.id == id) else {
                    continue;
                };
                let job = &mut watch.jobs[position];
                job.readings += 1;
                let (events, pending) = job.observe(reading);
                if let Some((job_id, pending)) = pending {
                    tasks.push(CredentialTask {
                        watch: id,
                        job_id,
                        workbench: Arc::clone(&job.workbench),
                        credentials: Arc::clone(&job.credentials),
                        pending,
                    });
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
        tasks
    }

    /// Resolve one credential request and supply the outcome to the Worker.
    /// An unavailable credential is itself an answer the Worker fails the
    /// Job with; only a Host that cannot supply ends the watch here.
    async fn answer_credentials(&self, worker: &WorkerPresentationBinding, task: CredentialTask) {
        let resolution = task.credentials.resolve(task.pending.intent()).await;
        let workbench = Arc::clone(&task.workbench);
        let pending = task.pending;
        let supplied = tauri::async_runtime::spawn_blocking(move || match resolution {
            Ok(lease) => workbench.supply_resolved_credentials(pending, lease),
            Err(code) => workbench.supply_unavailable_credentials(pending, code),
        })
        .await
        .unwrap_or_else(|_| {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerFailure,
                "credential-supply",
            ))
        });
        if let Err(error) = supplied {
            self.finish_watch(worker, task.watch, host_failure(Some(task.job_id), &error));
        }
    }

    fn finish_watch(&self, worker: &WorkerPresentationBinding, id: u64, event: FormatJobEvent) {
        let job = self.inner.lock().ok().and_then(|mut state| {
            let watch = state.connections.get_mut(worker)?;
            let position = watch.jobs.iter().position(|job| job.id == id)?;
            Some(watch.jobs.remove(position))
        });
        if let Some(job) = job {
            job.observe_terminal(Some(&event));
            let _ = job.channel.send(event);
        }
    }
}

impl WatchedJob {
    /// The events one reading asks for, and a credential request to answer.
    fn observe(
        &mut self,
        reading: Reading,
    ) -> (
        Vec<FormatJobEvent>,
        Option<(String, PendingCredentialResolution)>,
    ) {
        let Reading {
            job_id,
            reading,
            credentials,
        } = reading;
        match (reading, credentials) {
            (Err(error), _) | (Ok(Some(_)), Err(error)) => {
                (vec![host_failure(Some(job_id), &error)], None)
            }
            (Ok(None), _) => (
                vec![host_failure(
                    Some(job_id),
                    &SelectedHostError::new(SelectedHostErrorCode::ReferenceNotFound, "job"),
                )],
                None,
            ),
            (Ok(Some(snapshot)), Ok(pending)) => {
                let events = self.reading_events(&job_id, &snapshot);
                let pending =
                    pending.filter(|_| !events.last().is_some_and(FormatJobEvent::is_terminal));
                (events, pending.map(|pending| (job_id, pending)))
            }
        }
    }

    /// `progress` when the nonterminal reading differs from the last one sent,
    /// or the terminal event.
    fn reading_events(
        &mut self,
        job_id: &str,
        snapshot: &SubmissionSnapshot,
    ) -> Vec<FormatJobEvent> {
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
            Some(FormatJobEvent::Completed { job_id }) => {
                (Some(job_id), PluginPerformanceOutcome::Observed)
            }
            Some(FormatJobEvent::Canceled { job_id }) => {
                (job_id.as_ref(), PluginPerformanceOutcome::Canceled)
            }
            Some(FormatJobEvent::Failed { job_id, .. }) => {
                (job_id.as_ref(), PluginPerformanceOutcome::Failed)
            }
            _ => return,
        };
        crate::plugin_performance::observe_watch(
            self.started,
            job_id.map(String::as_str),
            self.readings,
            outcome,
        );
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
/// last pushed, with the credential request it carries; then forget what has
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
            let credentials = match &reading {
                Ok(Some(snapshot)) => {
                    observe_worker_diagnostics(&workbench, &job_id, snapshot);
                    workbench.credential_resolution_for(&job_id, snapshot)
                }
                _ => Ok(None),
            };
            readings.push((
                id,
                Reading {
                    job_id,
                    reading,
                    credentials,
                },
            ));
        }
        forget_settled(&workbench, worker);
    }
    readings
}

fn observe_worker_diagnostics(workbench: &Workbench, job_id: &str, snapshot: &SubmissionSnapshot) {
    if snapshot.worker_timing.is_none() {
        return;
    }
    crate::plugin_performance::observe_worker_timing(snapshot, job_id);
    if let Ok(Some((provider, counts))) = workbench.wire_counts_for_job(job_id) {
        crate::plugin_performance::observe_wire_counts(&provider, job_id, counts);
    }
}

/// The event one reading of a known Job states.
fn reading_event(job_id: &str, snapshot: &SubmissionSnapshot) -> FormatJobEvent {
    let job_id = job_id.to_owned();
    let progress_state = match JobState::try_from(snapshot.state) {
        Ok(JobState::Succeeded) => return FormatJobEvent::Completed { job_id },
        Ok(JobState::Canceled) => {
            return FormatJobEvent::Canceled {
                job_id: Some(job_id),
            };
        }
        Ok(JobState::Failed) => {
            let failure = snapshot.failure.as_ref();
            return FormatJobEvent::Failed {
                job_id: Some(job_id),
                code: failure
                    .and_then(|failure| failure.code.clone())
                    .unwrap_or_else(|| "unspecified".to_owned()),
                subject: failure.and_then(|failure| failure.subject.clone()),
                diagnostic: failure
                    .and_then(|failure| {
                        prisena_format_plugin_host::contract::OperationFailureV1::from_wire(failure)
                            .ok()
                    })
                    .and_then(|failure| failure.diagnostic),
                detail_omitted: failure.is_some_and(|failure| failure.detail_omitted),
            };
        }
        Ok(JobState::Queued) => FormatJobProgressState::Queued,
        Ok(JobState::AwaitingCredentials) => FormatJobProgressState::AwaitingCredentials,
        Ok(JobState::Running) => FormatJobProgressState::Running,
        Ok(JobState::Canceling) => FormatJobProgressState::Canceling,
        Ok(JobState::Unspecified) | Err(_) => {
            return host_failure(
                Some(job_id),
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

/// A `failed` event carrying a Host error's fixed code and subject.
fn host_failure(job_id: Option<String>, error: &SelectedHostError) -> FormatJobEvent {
    FormatJobEvent::Failed {
        job_id,
        code: serde_json::to_value(error.code)
            .ok()
            .and_then(|code| code.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unspecified".to_owned()),
        subject: (!error.subject.is_empty()).then(|| error.subject.clone()),
        diagnostic: None,
        detail_omitted: false,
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
                let job = dispatched.job_id.clone().unwrap();
                let binding = workbench.job_worker(&job).unwrap();
                hub.watch(
                    Arc::clone(&workbench),
                    &dispatched,
                    channel,
                    Arc::new(NoCredentials),
                );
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

    /// No test Job reads a remote source, so none asks for credentials.
    struct NoCredentials;

    impl JobCredentials for NoCredentials {
        fn resolve(&self, _intent: SessionAccessIntent) -> CredentialFuture {
            Box::pin(async { Err("credentialUnavailable") })
        }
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
        let submission = workbench.submit_prepared(sequence).unwrap();
        FormatDispatchResponse {
            submission_sequence: submission.sequence,
            disposition: submission.disposition.into(),
            job_id: submission.job_id,
        }
    }

    fn watch(
        hub: &JobEventHub,
        workbench: &Arc<Workbench>,
        dispatched: &FormatDispatchResponse,
    ) -> Arc<Mutex<Vec<serde_json::Value>>> {
        let (channel, events) = recording_channel();
        hub.watch(
            Arc::clone(workbench),
            dispatched,
            channel,
            Arc::new(NoCredentials),
        );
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
        let job_id = dispatched.job_id.clone().unwrap();
        let events = watch(&hub, &workbench, &dispatched);
        let events = wait_until(&events, terminal);
        assert_eq!(
            events[0],
            serde_json::json!({ "kind": "submitted", "jobId": job_id, "submissionSequence": sequence })
        );
        assert_eq!(
            events.last().unwrap(),
            &serde_json::json!({ "kind": "completed", "jobId": job_id })
        );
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
        }
        .to_wire();
        let snapshot = |failure| SubmissionSnapshot {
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
        let job_id = dispatched.job_id.clone().unwrap();
        let events = wait_until(&watch(&hub, &workbench, &dispatched), terminal);
        assert_eq!(events[0]["kind"], "submitted");
        assert_eq!(
            events.last().unwrap(),
            &serde_json::json!({
                "kind": "failed", "jobId": job_id, "code": "sourceChanged", "subject": "source",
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
        let job_id = dispatched.job_id.clone().unwrap();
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

    /// Dispatch one Open with `payload`, follow it on the hub to its terminal
    /// event, and return its submission sequence and Host Job id.
    fn complete_open(
        hub: &JobEventHub,
        workbench: &Arc<Workbench>,
        open_request_id: &str,
    ) -> (u64, String) {
        let sequence = prepare_open(workbench, open_request_id, "{}");
        let dispatched = submit(workbench, sequence);
        let job_id = dispatched.job_id.clone().unwrap();
        let events = wait_until(&watch(hub, workbench, &dispatched), terminal);
        assert_eq!(events.last().unwrap()["kind"], "completed", "{events:?}");
        (sequence, job_id)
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
            let (_, job_id) =
                complete_open(&hub, &workbench, &format!("open-long-session-{index}"));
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
        let (_, pending_job) = complete_open(&hub, &workbench, "open-pending");
        let binding = workbench.job_worker(&pending_job).unwrap();
        for name in ["open-settled-1", "open-settled-2", "open-settled-3"] {
            let (_, job_id) = complete_open(&hub, &workbench, name);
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
    fn a_refused_dispatch_registers_nothing_and_a_closed_window_fails_its_jobs() {
        let worker = TestWorker::start("epoch-events-closed");
        let (_process, workbench) = worker.workbench("window-events-closed");
        let hub = JobEventHub::default();
        let refused = watch(
            &hub,
            &workbench,
            &FormatDispatchResponse {
                submission_sequence: 1,
                disposition: prisena_core::host_api::FormatDispatchDisposition::Fenced,
                job_id: None,
            },
        );
        assert_eq!(hub.watched(), 0);
        assert!(refused.lock().unwrap().is_empty());

        let sequence = prepare_open(&workbench, "open-closed", r#"{"holdUntilCanceled":true}"#);
        let dispatched = submit(&workbench, sequence);
        let job_id = dispatched.job_id.clone().unwrap();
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
