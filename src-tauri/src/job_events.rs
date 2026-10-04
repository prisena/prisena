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
//! The hub also answers the credential requests its readings carry. Each
//! answer (resolve, then supply) runs as a task the connection's watch owns,
//! so a slow resolution holds back no other Job's events; the watch settles
//! each answer in its own loop and abandons one whose Job left the watch.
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
use prisena_format_plugin_host::contract::grpc_wire::{JobSnapshot, JobState};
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

/// Resolves the fresh credentials a remote Job asks for at readiness. Every
/// remote Job asks, one on an anonymous connection too (and receives an
/// anonymous generation); a local Job never asks.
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
    reading: Result<Option<JobSnapshot>, SelectedHostError>,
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

/// The credential answers one connection's watch has in flight: at most one
/// per watched Job, for the readiness attempt the Workbench handed out (it
/// hands each attempt out once). Each resolves and supplies as a task of
/// this set while the watch keeps reading and pushing the connection's
/// events. The watch settles each answer in its own loop, so its events stay
/// in order, and aborts the answer of a Job that left the watch (terminal,
/// canceled, its Window closed or its connection lost): a resolution still
/// pending is dropped with whatever it held, and nothing is supplied for it.
/// Dropping the set, when the watch retires, aborts every answer.
#[derive(Default)]
struct CredentialAnswers {
    tasks: tokio::task::JoinSet<Answered>,
    /// Each watched Job's answer: its readiness attempt and its task.
    in_flight: BTreeMap<u64, (String, tokio::task::AbortHandle)>,
}

/// One finished answer: the supply's outcome for one readiness attempt.
struct Answered {
    watch: u64,
    readiness_nonce: String,
    job_id: String,
    supplied: Result<(), SelectedHostError>,
}

impl CredentialAnswers {
    /// Answer `task` unless its readiness attempt is already answered; a new
    /// attempt of the same Job replaces the one before it.
    fn start(&mut self, task: CredentialTask) {
        let readiness_nonce = task.pending.readiness_nonce().to_owned();
        if let Some((current, previous)) = self.in_flight.get(&task.watch) {
            if *current == readiness_nonce {
                return;
            }
            previous.abort();
        }
        let watch = task.watch;
        let handle = self.tasks.spawn(answer(task, readiness_nonce.clone()));
        self.in_flight.insert(watch, (readiness_nonce, handle));
    }

    /// Abort the answers of Jobs the watch no longer has.
    fn retain(&mut self, watched: &std::collections::BTreeSet<u64>) {
        self.in_flight.retain(|watch, (_, handle)| {
            let keep = watched.contains(watch);
            if !keep {
                handle.abort();
            }
            keep
        });
    }

    /// The answer that finished, if it is still its Job's current one; an
    /// aborted or replaced answer settles nothing.
    fn finished(&mut self, joined: Result<Answered, tokio::task::JoinError>) -> Option<Answered> {
        let answered = joined.ok()?;
        match self.in_flight.get(&answered.watch) {
            Some((current, _)) if *current == answered.readiness_nonce => {
                self.in_flight.remove(&answered.watch);
                Some(answered)
            }
            _ => None,
        }
    }

    /// Resolves with the next finished answer; never while none is in flight.
    async fn next(&mut self) -> Result<Answered, tokio::task::JoinError> {
        match self.tasks.join_next().await {
            Some(joined) => joined,
            None => std::future::pending().await,
        }
    }
}

/// Resolve one credential request and supply the outcome to the Worker. An
/// unavailable credential is itself an answer the Worker fails the Job with.
async fn answer(task: CredentialTask, readiness_nonce: String) -> Answered {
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
    Answered {
        watch: task.watch,
        readiness_nonce,
        job_id: task.job_id,
        supplied: supplied.map(|_| ()),
    }
}

impl JobEventHub {
    /// Follow one dispatched Job on its Channel. The Job is announced with
    /// `submitted` before this returns.
    pub(crate) fn watch(
        &self,
        workbench: Arc<Workbench>,
        dispatched: &FormatDispatchResponse,
        channel: JobEventChannel,
        credentials: Arc<dyn JobCredentials>,
    ) {
        let job_id = dispatched.job_id.clone();
        let _ = channel.send(FormatJobEvent::Submitted {
            job_id: job_id.clone(),
        });
        let Some(worker) = workbench.job_worker(&job_id) else {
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
        let mut answers = CredentialAnswers::default();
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
                answers.start(task);
            }
            answers.retain(&self.watched_ids(&worker));
            if self.retire_if_idle(&worker) {
                return;
            }
            tokio::select! {
                () = wake.notified() => {}
                () = next_push(&mut pushed) => {}
                () = tokio::time::sleep(JOB_EVENT_INTERVAL) => {}
                joined = answers.next() => {
                    if let Some(answered) = answers.finished(joined) {
                        self.settle_answer(&worker, answered);
                    }
                }
            }
        }
    }

    /// The watch ids this connection still watches.
    fn watched_ids(&self, worker: &WorkerPresentationBinding) -> std::collections::BTreeSet<u64> {
        self.inner
            .lock()
            .ok()
            .and_then(|state| {
                state
                    .connections
                    .get(worker)
                    .map(|watch| watch.jobs.iter().map(|job| job.id).collect())
            })
            .unwrap_or_default()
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

    /// Only a Host that could not supply an answer ends the watch here; a
    /// supplied answer's outcome arrives with the Job's next reading.
    fn settle_answer(&self, worker: &WorkerPresentationBinding, answered: Answered) {
        if let Err(error) = answered.supplied {
            self.finish_watch(
                worker,
                answered.watch,
                host_failure(answered.job_id, &error),
            );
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
                (vec![host_failure(job_id, &error)], None)
            }
            (Ok(None), _) => (
                vec![host_failure(
                    job_id,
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
            Some(FormatJobEvent::Completed { job_id }) => {
                (job_id, PluginPerformanceOutcome::Observed)
            }
            Some(FormatJobEvent::Canceled { job_id }) => {
                (job_id, PluginPerformanceOutcome::Canceled)
            }
            Some(FormatJobEvent::Failed { job_id, .. }) => {
                (job_id, PluginPerformanceOutcome::Failed)
            }
            _ => return,
        };
        crate::plugin_performance::observe_watch(self.started, job_id, self.readings, outcome);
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

fn observe_worker_diagnostics(workbench: &Workbench, job_id: &str, snapshot: &JobSnapshot) {
    if snapshot.worker_timing.is_none() {
        return;
    }
    crate::plugin_performance::observe_worker_timing(snapshot, job_id);
    if let Ok(Some((provider, counts))) = workbench.wire_counts_for_job(job_id) {
        crate::plugin_performance::observe_wire_counts(&provider, job_id, counts);
    }
}

/// The event one reading of a known Job states.
fn reading_event(job_id: &str, snapshot: &JobSnapshot) -> FormatJobEvent {
    let job_id = job_id.to_owned();
    let progress_state = match JobState::try_from(snapshot.state) {
        Ok(JobState::Succeeded) => return FormatJobEvent::Completed { job_id },
        Ok(JobState::Canceled) => {
            return FormatJobEvent::Canceled { job_id };
        }
        Ok(JobState::Failed) => {
            let failure = snapshot.failure.as_ref();
            return FormatJobEvent::Failed {
                job_id,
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

/// A `failed` event carrying a Host error's fixed code and subject.
fn host_failure(job_id: String, error: &SelectedHostError) -> FormatJobEvent {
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
                let job = dispatched.job_id.clone();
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
        let job_id = dispatched.job_id.clone();
        let events = watch(&hub, &workbench, &dispatched);
        let events = wait_until(&events, terminal);
        assert_eq!(
            events[0],
            serde_json::json!({ "kind": "submitted", "jobId": job_id })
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
        let job_id = dispatched.job_id.clone();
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

    /// Credentials whose every resolution waits until the gate opens, then
    /// answers unavailable. They count the resolutions started and finished,
    /// and the ones dropped before they finished (abandoned).
    struct GatedCredentials {
        open: tokio::sync::watch::Receiver<bool>,
        counts: Arc<GateCounts>,
    }

    #[derive(Default)]
    struct GateCounts {
        started: std::sync::atomic::AtomicUsize,
        finished: std::sync::atomic::AtomicUsize,
        abandoned: std::sync::atomic::AtomicUsize,
    }

    impl GateCounts {
        fn read(&self) -> (usize, usize, usize) {
            use std::sync::atomic::Ordering::SeqCst;
            (
                self.started.load(SeqCst),
                self.finished.load(SeqCst),
                self.abandoned.load(SeqCst),
            )
        }
    }

    /// A resolution in progress: counted abandoned if dropped unfinished.
    struct Unfinished(Option<Arc<GateCounts>>);

    impl Drop for Unfinished {
        fn drop(&mut self) {
            if let Some(counts) = self.0.take() {
                counts
                    .abandoned
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
    }

    impl JobCredentials for GatedCredentials {
        fn resolve(&self, _intent: SessionAccessIntent) -> CredentialFuture {
            let mut open = self.open.clone();
            let counts = Arc::clone(&self.counts);
            Box::pin(async move {
                counts
                    .started
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut unfinished = Unfinished(Some(Arc::clone(&counts)));
                while !*open.borrow_and_update() {
                    if open.changed().await.is_err() {
                        break;
                    }
                }
                unfinished.0 = None;
                counts
                    .finished
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Err("credential-unavailable")
            })
        }
    }

    /// A closed gate and credentials that wait on it.
    fn gated() -> (
        tokio::sync::watch::Sender<bool>,
        Arc<GateCounts>,
        Arc<dyn JobCredentials>,
    ) {
        let (gate, open) = tokio::sync::watch::channel(false);
        let counts = Arc::new(GateCounts::default());
        let credentials = Arc::new(GatedCredentials {
            open,
            counts: Arc::clone(&counts),
        });
        (gate, counts, credentials)
    }

    fn wait_for(condition: impl Fn() -> bool, what: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !condition() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The events pushed for `label`, which must be `submitted`, then
    /// progress, then exactly one terminal event.
    fn label_events(timeline: &Timeline, label: &str) -> Vec<serde_json::Value> {
        let events = timeline
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, owner, _)| owner == label)
            .map(|(_, _, event)| event.clone())
            .collect::<Vec<_>>();
        assert_eq!(events[0]["kind"], "submitted", "{events:?}");
        assert_eq!(
            events
                .iter()
                .filter(|event| terminal(std::slice::from_ref(event)))
                .count(),
            1,
            "{events:?}"
        );
        assert!(terminal(&events), "{events:?}");
        events
    }

    fn job_id_of(timeline: &Timeline, label: &str) -> String {
        timeline
            .lock()
            .unwrap()
            .iter()
            .find(|(_, owner, event)| owner == label && event["kind"] == "submitted")
            .and_then(|(_, _, event)| event["jobId"].as_str().map(str::to_owned))
            .unwrap()
    }

    fn has_terminal(timeline: &Timeline, label: &str) -> bool {
        timeline
            .lock()
            .unwrap()
            .iter()
            .any(|(_, owner, event)| owner == label && terminal(std::slice::from_ref(event)))
    }

    /// While a remote Job's credentials resolve, the same connection's local
    /// Job runs and its completion is pushed; the remote Job's answer comes
    /// once its resolution finishes.
    #[test]
    fn a_slow_credential_answer_holds_back_no_other_job() {
        let worker = TestWorker::start("epoch-events-slow-credentials");
        let (_process, workbenches) = windows(&worker, &["window-slow-credentials"]);
        let workbench = &workbenches[0];
        let (_settings, source) = remote_source();
        let (gate, counts, credentials) = gated();
        let hub = JobEventHub::default();
        let timeline: Timeline = Arc::default();
        dispatch_remote(&hub, workbench, &timeline, "remote", &source, credentials);
        wait_for(|| counts.read().0 == 1, "the remote resolution to start");
        dispatch_local(&hub, workbench, &timeline, "local", 0);
        wait_for(
            || has_terminal(&timeline, "local"),
            "the local completion while the resolution waits",
        );
        assert_eq!(
            label_events(&timeline, "local").last().unwrap()["kind"],
            "completed"
        );
        assert_eq!(counts.read(), (1, 0, 0));
        assert!(!has_terminal(&timeline, "remote"));
        gate.send(true).unwrap();
        wait_terminal_labels(&timeline, &["remote".into()]);
        let remote = label_events(&timeline, "remote");
        assert_eq!(remote.last().unwrap()["code"], "credentialUnavailable");
        assert_eq!(counts.read(), (1, 1, 0));
    }

    /// Two remote Jobs on one connection are answered at once, each readiness
    /// attempt exactly once however often the watch reads it.
    #[test]
    fn two_remote_attempts_are_answered_at_once_and_once_each() {
        let worker = TestWorker::start("epoch-events-two-remote");
        let (_process, workbenches) = windows(&worker, &["window-two-remote"]);
        let workbench = &workbenches[0];
        let (_settings, source) = remote_source();
        let (gate, counts, credentials) = gated();
        let hub = JobEventHub::default();
        let timeline: Timeline = Arc::default();
        for label in ["remote-a", "remote-b"] {
            dispatch_remote(
                &hub,
                workbench,
                &timeline,
                label,
                &source,
                Arc::clone(&credentials),
            );
        }
        wait_for(|| counts.read().0 == 2, "both resolutions to start");
        std::thread::sleep(JOB_EVENT_INTERVAL * 4);
        assert_eq!(counts.read(), (2, 0, 0));
        gate.send(true).unwrap();
        wait_terminal_labels(&timeline, &["remote-a".into(), "remote-b".into()]);
        for label in ["remote-a", "remote-b"] {
            assert_eq!(
                label_events(&timeline, label).last().unwrap()["kind"],
                "failed"
            );
        }
        assert_eq!(counts.read(), (2, 2, 0));
    }

    /// The answer of a Job that leaves the watch while its credentials
    /// resolve is abandoned: the resolution is dropped unfinished, so nothing
    /// is supplied for it, and the Job ends with exactly one terminal event.
    fn abandons_the_answer_when(epoch: &str, end: impl FnOnce(&TestWorker, &Workbench, &str)) {
        let worker = TestWorker::start(epoch);
        let (_process, workbenches) = windows(&worker, &[&format!("window-{epoch}")]);
        let workbench = &workbenches[0];
        let (_settings, source) = remote_source();
        let (gate, counts, credentials) = gated();
        let hub = JobEventHub::default();
        let timeline: Timeline = Arc::default();
        dispatch_remote(&hub, workbench, &timeline, "remote", &source, credentials);
        wait_for(|| counts.read().0 == 1, "the resolution to start");
        end(&worker, workbench, &job_id_of(&timeline, "remote"));
        wait_terminal_labels(&timeline, &["remote".into()]);
        wait_for(|| counts.read().2 == 1, "the answer to be abandoned");
        // Opening the gate finds no resolution left to wake: the hub dropped
        // the abandoned one and, with the Job's watch, its credentials.
        assert!(gate.send(true).is_err());
        std::thread::sleep(JOB_EVENT_INTERVAL * 2);
        assert_eq!(counts.read(), (1, 0, 1));
        label_events(&timeline, "remote");
        let deadline = Instant::now() + Duration::from_secs(5);
        while !hub.inner.lock().unwrap().connections.is_empty() {
            assert!(Instant::now() < deadline, "the watch was not retired");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_canceled_job_abandons_its_credential_answer() {
        abandons_the_answer_when("epoch-events-cancel-credentials", |_, workbench, job_id| {
            workbench.cancel_job(job_id).unwrap();
        });
    }

    #[test]
    fn a_closed_window_abandons_its_credential_answer() {
        abandons_the_answer_when("epoch-events-close-credentials", |_, workbench, _| {
            workbench.fence();
        });
    }

    #[test]
    fn epoch_loss_abandons_the_credential_answer() {
        abandons_the_answer_when("epoch-events-lost-credentials", |worker, _, _| {
            worker.connection.abort();
        });
    }

    /// Credentials that answer after `delay`, always unavailable, recording
    /// when each resolution started and ended. A remote Open fails on the
    /// answer; what is observed is the hub's wait for it.
    struct DelayedCredentials {
        delay: Duration,
        resolutions: Arc<Mutex<Vec<(Instant, Instant)>>>,
    }

    impl JobCredentials for DelayedCredentials {
        fn resolve(&self, _intent: SessionAccessIntent) -> CredentialFuture {
            let delay = self.delay;
            let resolutions = Arc::clone(&self.resolutions);
            Box::pin(async move {
                let started = Instant::now();
                tokio::time::sleep(delay).await;
                resolutions.lock().unwrap().push((started, Instant::now()));
                // A code the production registry answers with.
                Err("credential-unavailable")
            })
        }
    }

    /// The lifecycle adapter, recording when each Open returned by the
    /// `label` its request names.
    struct LabeledAdapter {
        inner: crate::test_worker::LifecycleTestAdapter,
        returned: Arc<Mutex<BTreeMap<String, Instant>>>,
    }

    impl prisena_format_worker_runtime::FormatWorkerAdapter for LabeledAdapter {
        fn execute(
            &self,
            job: prisena_format_worker_runtime::AdapterJob,
            context: prisena_format_worker_runtime::JobExecutionContext,
        ) -> Result<
            prisena_format_worker_runtime::AdapterResult,
            prisena_format_worker_runtime::AdapterFailure,
        > {
            let label = serde_json::from_slice::<serde_json::Value>(&job.private_request)
                .ok()
                .and_then(|request| request["label"].as_str().map(str::to_owned));
            let result = self.inner.execute(job, context);
            if let Some(label) = label {
                self.returned.lock().unwrap().insert(label, Instant::now());
            }
            result
        }

        fn project_retained(
            &self,
            request: prisena_format_worker_runtime::RetainedProjectionRequest,
        ) -> Result<
            prisena_format_worker_runtime::AdapterResult,
            prisena_format_worker_runtime::AdapterFailure,
        > {
            self.inner.project_retained(request)
        }

        fn release_session(&self, session: &str) {
            self.inner.release_session(session);
        }
    }

    /// A remote source bound through an isolated settings directory, as the
    /// core's own tests bind one: an anonymous connection and its root.
    fn remote_source() -> (
        tempfile::TempDir,
        Arc<prisena_core::connection_registry::SessionSourceAuthority>,
    ) {
        use prisena_core::application_settings::{
            Addressing, ConnectionEndpoint, NativeSettings, RegionBinding, SettingsStartup,
            TransportSecurity,
        };
        use prisena_core::connection_registry::{
            AccessIntent, ConnectionAuthority, ConnectionChangeIntent, ConnectionMutationOutcome,
            ConnectionMutationTarget, CredentialSourceIntent, RegistryDerivedTarget,
        };
        let directory = tempfile::tempdir().unwrap();
        let SettingsStartup::FirstRun(settings) = NativeSettings::open(directory.path()).unwrap()
        else {
            panic!("isolated settings start empty")
        };
        let mut authority = ConnectionAuthority::new(settings);
        let ConnectionMutationOutcome::Applied(created) = authority
            .apply(ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Remote".into(),
                presentation_order: 0,
                endpoint: ConnectionEndpoint::AwsRegional {
                    region: "us-east-1".into(),
                },
                addressing: Addressing::VirtualHostedStyle,
                transport: TransportSecurity::HttpsSystemTrust,
                credential_source: CredentialSourceIntent::Anonymous,
            })
            .unwrap()
        else {
            panic!("an anonymous connection applies directly")
        };
        let ConnectionMutationTarget::Connection {
            connection_id,
            connection_revision,
            ..
        } = created.target
        else {
            panic!("a connection mutation names its connection")
        };
        let ConnectionMutationOutcome::Applied(mounted) = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: connection_id.clone(),
                display_name: "Remote root".into(),
                bucket: "bucket".into(),
                prefix: String::new(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .unwrap()
        else {
            panic!("a mount applies directly")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("a mount mutation names its root")
        };
        let source = authority
            .bind_session_source(AccessIntent {
                connection_id,
                connection_revision,
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .unwrap();
        (directory, Arc::new(source))
    }

    /// One process with this Worker registered and a Workbench per Window.
    fn windows(
        worker: &TestWorker,
        names: &[&str],
    ) -> (
        Arc<prisena_core::ProcessWorkbenchRuntime>,
        Vec<Arc<Workbench>>,
    ) {
        let registry = Arc::new(prisena_core::FormatWorkerRegistry::default());
        registry
            .register_connection(
                crate::test_worker::WORKER_GROUP.into(),
                worker.entry_reference.clone(),
                worker.epoch_reference.clone(),
                Arc::clone(&worker.connection),
            )
            .unwrap();
        let process = Arc::new(prisena_core::ProcessWorkbenchRuntime::new(registry));
        let workbenches = names
            .iter()
            .map(|name| Arc::new(process.create_workbench(name).unwrap()))
            .collect();
        (process, workbenches)
    }

    /// Every event the hub pushed, with when and for which labelled Job.
    type Timeline = Arc<Mutex<Vec<(Instant, String, serde_json::Value)>>>;

    fn labelled_channel(timeline: &Timeline, label: &str) -> JobEventChannel {
        let timeline = Arc::clone(timeline);
        let label = label.to_owned();
        Channel::new(move |body| {
            let InvokeResponseBody::Json(json) = body else {
                panic!("a Job event is JSON");
            };
            let event = serde_json::from_str::<serde_json::Value>(&json).unwrap();
            timeline
                .lock()
                .unwrap()
                .push((Instant::now(), label.clone(), event));
            Ok(())
        })
    }

    /// Dispatch one local Open of `label` on `workbench` and watch it.
    fn dispatch_local(
        hub: &JobEventHub,
        workbench: &Arc<Workbench>,
        timeline: &Timeline,
        label: &str,
        hold_millis: u64,
    ) {
        let sequence = prepare_open(
            workbench,
            &format!("open-{label}"),
            &serde_json::json!({"label": label, "holdMillis": hold_millis}).to_string(),
        );
        hub.watch(
            Arc::clone(workbench),
            &submit(workbench, sequence),
            labelled_channel(timeline, label),
            Arc::new(NoCredentials),
        );
    }

    /// Dispatch one remote Open of `label`, its credentials answered by
    /// `credentials`, and watch it.
    fn dispatch_remote(
        hub: &JobEventHub,
        workbench: &Arc<Workbench>,
        timeline: &Timeline,
        label: &str,
        source: &Arc<prisena_core::connection_registry::SessionSourceAuthority>,
        credentials: Arc<dyn JobCredentials>,
    ) {
        let request = format!("open-{label}");
        workbench
            .accept_remote_source(
                "lifecycle.open",
                &request,
                Arc::clone(source),
                prisena_core::RemoteSourceSelection::Object {
                    relative_key: "data.parquet".into(),
                },
            )
            .unwrap();
        let sequence = workbench
            .prepare_job(
                "lifecycle.open",
                &prisena_core::FormatJobTarget::Opening {
                    open_request_id: request,
                },
                prisena_core::PrivateFormatPayload::new(
                    serde_json::json!({"label": label}).to_string().into_bytes(),
                )
                .unwrap(),
                crate::test_worker::job_policy(),
            )
            .unwrap();
        hub.watch(
            Arc::clone(workbench),
            &submit(workbench, sequence),
            labelled_channel(timeline, label),
            credentials,
        );
    }

    fn wait_terminal_labels(timeline: &Timeline, labels: &[String]) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let done = {
                let events = timeline.lock().unwrap();
                labels.iter().all(|label| {
                    events.iter().any(|(_, owner, event)| {
                        owner == label
                            && matches!(
                                event["kind"].as_str(),
                                Some("completed" | "failed" | "canceled")
                            )
                    })
                })
            };
            if done {
                return;
            }
            assert!(Instant::now() < deadline, "the watched Jobs did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The events as `[ms since origin, label, kind, state, failure code]`, in
    /// order.
    fn ordered(timeline: &Timeline, origin: Instant) -> Vec<serde_json::Value> {
        timeline
            .lock()
            .unwrap()
            .iter()
            .map(|(at, label, event)| {
                serde_json::json!([
                    (at.saturating_duration_since(origin).as_secs_f64() * 1000.0 * 10.0).round()
                        / 10.0,
                    label,
                    event["kind"],
                    event["state"],
                    event["code"]
                ])
            })
            .collect()
    }

    /// When the hub pushed `label`'s first event of `kind` (and `state`).
    fn first_event(
        timeline: &Timeline,
        label: &str,
        kind: &str,
        state: Option<&str>,
    ) -> Option<Instant> {
        timeline
            .lock()
            .unwrap()
            .iter()
            .find(|(_, owner, event)| {
                owner == label
                    && event["kind"] == kind
                    && state.is_none_or(|state| event["state"] == state)
            })
            .map(|(at, _, _)| *at)
    }

    fn since_ms(later: Option<Instant>, earlier: Instant) -> Option<f64> {
        later.map(|later| later.saturating_duration_since(earlier).as_secs_f64() * 1000.0)
    }

    /// The JobEventHub under contention (plugin follow-up phase 2): K remote
    /// Opens whose credentials answer only after a configurable delay and one
    /// local Open on the same connection; then one Window's long Jobs and
    /// another Window's short one. The default Job policy holds (two Open
    /// slots); credentials are artificial and the Opens are lifecycle ones,
    /// so nothing here is a real S3 read or a WebView measurement.
    #[test]
    #[ignore = "actual in-process hub contention; use scripts/probe-plugin-runtime.py"]
    fn runtime_probe_job_event_hub_contention() {
        let returned = Arc::new(Mutex::new(BTreeMap::new()));
        let worker = TestWorker::start_with_adapter(
            "epoch-hub-probe",
            Arc::new(LabeledAdapter {
                inner: crate::test_worker::LifecycleTestAdapter::default(),
                returned: Arc::clone(&returned),
            }),
        );
        let (_settings, source) = remote_source();
        let mut credential_runs = Vec::new();
        for remote in [1_usize, 2] {
            for delay_ms in [250_u64, 1_000] {
                let (_process, workbenches) = windows(
                    &worker,
                    &[&format!("window-credentials-{remote}-{delay_ms}")],
                );
                let workbench = &workbenches[0];
                let hub = JobEventHub::default();
                let timeline: Timeline = Arc::default();
                let resolutions = Arc::new(Mutex::new(Vec::new()));
                let credentials: Arc<dyn JobCredentials> = Arc::new(DelayedCredentials {
                    delay: Duration::from_millis(delay_ms),
                    resolutions: Arc::clone(&resolutions),
                });
                let origin = Instant::now();
                let mut labels = Vec::new();
                for index in 0..remote {
                    let label = format!("remote-{remote}-{delay_ms}-{index}");
                    dispatch_remote(
                        &hub,
                        workbench,
                        &timeline,
                        &label,
                        &source,
                        Arc::clone(&credentials),
                    );
                    labels.push(label);
                }
                let local = format!("local-{remote}-{delay_ms}");
                dispatch_local(&hub, workbench, &timeline, &local, 20);
                labels.push(local.clone());
                wait_terminal_labels(&timeline, &labels);
                let local_returned = returned.lock().unwrap().get(&local).copied();
                let completed = first_event(&timeline, &local, "completed", None);
                credential_runs.push(serde_json::json!({
                    "remote_jobs": remote,
                    "credential_delay_ms": delay_ms,
                    "local_running_ms": since_ms(first_event(&timeline, &local, "progress", Some("running")), origin),
                    "local_adapter_return_ms": local_returned.and_then(|at| since_ms(Some(at), origin)),
                    "local_completed_ms": since_ms(completed, origin),
                    "local_return_to_completed_ms": local_returned.and_then(|at| since_ms(completed, at)),
                    "credential_resolutions_ms": resolutions.lock().unwrap().iter().map(|(started, ended)| {
                        serde_json::json!([since_ms(Some(*started), origin), since_ms(Some(*ended), origin)])
                    }).collect::<Vec<_>>(),
                    "events": ordered(&timeline, origin),
                }));
            }
        }
        let mut window_runs = Vec::new();
        for long_jobs in [1_usize, 2] {
            let (_process, workbenches) = windows(
                &worker,
                &[
                    &format!("window-a-{long_jobs}"),
                    &format!("window-b-{long_jobs}"),
                ],
            );
            let hub = JobEventHub::default();
            let timeline: Timeline = Arc::default();
            let origin = Instant::now();
            let mut labels = Vec::new();
            for index in 0..long_jobs {
                let label = format!("a-long-{long_jobs}-{index}");
                dispatch_local(&hub, &workbenches[0], &timeline, &label, 1_500);
                labels.push(label);
            }
            std::thread::sleep(Duration::from_millis(100));
            let short = format!("b-short-{long_jobs}");
            let dispatched = Instant::now();
            dispatch_local(&hub, &workbenches[1], &timeline, &short, 10);
            labels.push(short.clone());
            wait_terminal_labels(&timeline, &labels);
            window_runs.push(serde_json::json!({
                "window_a_long_jobs": long_jobs,
                "long_hold_ms": 1_500,
                "short_dispatched_ms": since_ms(Some(dispatched), origin),
                "short_running_after_dispatch_ms": since_ms(first_event(&timeline, &short, "progress", Some("running")), dispatched),
                "short_completed_after_dispatch_ms": since_ms(first_event(&timeline, &short, "completed", None), dispatched),
                "events": ordered(&timeline, origin),
            }));
        }
        println!(
            "PRISENA_RUNTIME_PROBE {}",
            serde_json::json!({
                "schemaVersion": 1,
                "kind": "job_event_hub",
                "open_slots": prisena_format_worker_runtime::JobRuntimePolicy::default().open_concurrency,
                "watch_interval_ms": JOB_EVENT_INTERVAL.as_millis(),
                "credentials": credential_runs,
                "windows": window_runs,
                "scope": "actual JobEventHub + in-process lifecycle Worker + recording Channels; artificial credentials (always unavailable after the delay); lifecycle Opens, not Queries or S3 reads",
            })
        );
    }
}
