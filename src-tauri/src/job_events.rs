//! Host-owned delivery of Worker Job events (ADR-0155 decision 7).
//!
//! A dispatch command hands its Job and the WebView's Channel to the
//! [`JobEventHub`]. The hub runs one watch task per Worker connection epoch.
//! It reads all of that connection's watched Jobs at once when a Job joins,
//! whenever the connection's Job channel pushes a snapshot (ADR-0168), and
//! at least every [`JOB_EVENT_INTERVAL`]. A channel Job reads the snapshot
//! last pushed, without a call; any other Job is read with one batched
//! `PollJobs` call per owning Window. The hub answers credential requests and
//! pushes each Job's events in order: `submitted`, `progress` whenever the
//! reading changed, then exactly one terminal event, after which the Job
//! leaves the watch and its Channel is dropped. A lost connection fails the
//! Jobs it carried. An uncertain dispatch is resolved here through its
//! submission sequence, so the WebView never looks a submission up itself;
//! one the Worker never saw is fenced so that no late copy can run.
//!
//! The watch also retires what has settled (see [`retire_settled`]): at every
//! tick for each Window it reads, and again whenever a result is
//! acknowledged or discarded. A connection's ledger of unretired submissions
//! is bounded ([`prisena_format_plugin_host::MAX_UNRETIRED_SUBMISSIONS`]), so
//! without retirement a long session would eventually refuse every dispatch.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use prisena_core::connection_registry::{AccessLease, SessionAccessIntent};
use prisena_core::host_api::{
    FormatDispatchDisposition, FormatDispatchResponse, FormatJobEvent, FormatJobProgressState,
    PluginPerformanceOutcome,
};
use prisena_core::{
    PendingCredentialResolution, SelectedHostError, SelectedHostErrorCode, Workbench,
    WorkerPresentationBinding,
};
use prisena_format_plugin_host::contract::grpc_wire::{JobState, SubmissionSnapshot};
use tauri::ipc::Channel;
use tokio::sync::{Notify, oneshot};

/// How often the Host reads a connection's watched Jobs when nothing wakes
/// it sooner. A Job that joins a watch is read at once, and so is every
/// snapshot the connection's Job channel pushes (ADR-0168); a channel Job's
/// reading costs no call.
pub(crate) const JOB_EVENT_INTERVAL: Duration = Duration::from_millis(150);

/// One timeout may be a delayed read. Three consecutive timeouts justify
/// canceling that same Job, without treating an observation as its outcome.
const POLL_TIMEOUTS_BEFORE_CANCEL: u8 = 3;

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
    #[cfg(test)]
    read_override: Option<Arc<TestRead>>,
    #[cfg(test)]
    clock_override: Option<Arc<dyn Fn() -> Instant + Send + Sync>>,
}

#[cfg(test)]
type TestRead = dyn Fn(WatchBatch, &WorkerPresentationBinding) -> Vec<(u64, Reading)> + Send + Sync;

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
    target: WatchTarget,
    channel: JobEventChannel,
    credentials: Arc<dyn JobCredentials>,
    last_progress: Option<FormatJobEvent>,
    started: Option<Instant>,
    readings: u64,
    poll_timeouts: u8,
    recovery: Option<ObservationRecovery>,
}

struct ObservationRecovery {
    deadline: Instant,
    cancel_acknowledged: bool,
    /// Dropping the watch or observing its terminal stops the watchdog.
    _watchdog_cancel: oneshot::Sender<()>,
}

enum RecoveryAction {
    Cancel,
    Fence,
}

struct RecoveryTask {
    watch: u64,
    job_id: String,
    workbench: Arc<Workbench>,
    action: RecoveryAction,
    deadline: Instant,
    watchdog: Option<oneshot::Receiver<()>>,
}

enum WatchTask {
    Credentials(Box<CredentialTask>),
    Recovery(RecoveryTask),
}

#[derive(Clone)]
enum WatchTarget {
    Job(String),
    /// An uncertain dispatch: only its prepared submission sequence is known.
    Submission(u64),
}

/// One tick's reads of one connection: each watched Job with its Window.
type WatchBatch = Vec<(u64, Arc<Workbench>, WatchTarget)>;

/// One blocking read of one watched Job.
enum Reading {
    Job {
        job_id: String,
        polled: Box<PolledJob>,
    },
    Submission {
        sequence: u64,
        lookup: Box<Result<SubmissionSnapshot, SelectedHostError>>,
    },
}

/// A known Job's batched reading and the credential request it carries.
struct PolledJob {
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
    /// Follow one dispatched Job on its Channel. A known Job is announced
    /// with `submitted` before this returns; an `uncertain` dispatch is
    /// resolved through its submission sequence; a dispatch the Host refused
    /// without a Job registers nothing and drops the Channel.
    pub(crate) fn watch(
        &self,
        workbench: Arc<Workbench>,
        dispatched: &FormatDispatchResponse,
        channel: JobEventChannel,
        credentials: Arc<dyn JobCredentials>,
    ) {
        let (target, worker) = match (&dispatched.job_id, dispatched.disposition) {
            (Some(job_id), _) => {
                let _ = channel.send(FormatJobEvent::Submitted {
                    job_id: job_id.clone(),
                    submission_sequence: dispatched.submission_sequence,
                });
                (
                    WatchTarget::Job(job_id.clone()),
                    workbench.job_worker(job_id),
                )
            }
            (None, FormatDispatchDisposition::Uncertain) => (
                WatchTarget::Submission(dispatched.submission_sequence),
                workbench.submission_worker(dispatched.submission_sequence),
            ),
            (None, _) => return,
        };
        let Some(worker) = worker else {
            let job_id = match &target {
                WatchTarget::Job(job_id) => Some(job_id.clone()),
                WatchTarget::Submission(_) => None,
            };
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
            target,
            channel,
            credentials,
            last_progress: None,
            started: crate::plugin_performance::started(),
            readings: 0,
            poll_timeouts: 0,
            recovery: None,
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
            #[cfg(test)]
            let read_override = self.read_override.clone();
            let readings = tauri::async_runtime::spawn_blocking(move || {
                #[cfg(test)]
                if let Some(read_override) = read_override {
                    return read_override(batch, &reader);
                }
                read(batch, &reader)
            })
            .await
            .unwrap_or_default();
            let tasks = self.apply(&worker, readings);
            let mut recoveries = tokio::task::JoinSet::new();
            for task in tasks {
                match task {
                    WatchTask::Credentials(task) => self.answer_credentials(&worker, *task).await,
                    WatchTask::Recovery(task) => {
                        let hub = self.clone();
                        let worker = worker.clone();
                        recoveries
                            .spawn(async move { hub.recover_observation(&worker, task).await });
                    }
                }
            }
            while recoveries.join_next().await.is_some() {}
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

    /// What this tick reads, or `None` once the connection has no Job left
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
            .map(|job| (job.id, Arc::clone(&job.workbench), job.target.clone()))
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

    /// Turn one tick's readings into events, push them, and return the
    /// credential requests to answer. Terminal Jobs leave the watch.
    fn apply(
        &self,
        worker: &WorkerPresentationBinding,
        readings: Vec<(u64, Reading)>,
    ) -> Vec<WatchTask> {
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
                #[cfg(test)]
                let now = self
                    .clock_override
                    .as_ref()
                    .map_or_else(Instant::now, |clock| clock());
                #[cfg(not(test))]
                let now = Instant::now();
                let recovery = job.recovery_action(&reading, worker, now);
                let (events, pending) = match recovery {
                    Ok(recovery) => {
                        if let Some(mut task) = recovery {
                            if let Some(stop) = task.watchdog.take() {
                                self.start_recovery_watchdog(
                                    worker.clone(),
                                    task.watch,
                                    task.deadline,
                                    stop,
                                );
                            }
                            tasks.push(WatchTask::Recovery(task));
                        }
                        job.observe(reading)
                    }
                    Err(error) => {
                        let job_id = match &job.target {
                            WatchTarget::Job(job_id) => Some(job_id.clone()),
                            WatchTarget::Submission(_) => None,
                        };
                        (vec![host_failure(job_id, &error)], None)
                    }
                };
                if let Some((job_id, pending)) = pending {
                    tasks.push(WatchTask::Credentials(Box::new(CredentialTask {
                        watch: id,
                        job_id,
                        workbench: Arc::clone(&job.workbench),
                        credentials: Arc::clone(&job.credentials),
                        pending,
                    })));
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

    /// Independent of the batching loop, credential waits and cancellation
    /// RPCs. It holds no Window after its watch is gone, and a stale timer
    /// can act only on the original watch id, epoch and recovery deadline.
    fn start_recovery_watchdog(
        &self,
        worker: WorkerPresentationBinding,
        watch_id: u64,
        deadline: Instant,
        stop: oneshot::Receiver<()>,
    ) {
        let weak = Arc::downgrade(&self.inner);
        tauri::async_runtime::spawn(async move {
            tokio::select! {
                biased;
                _ = stop => return,
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)) => {},
            }
            let Some(inner) = weak.upgrade() else { return };
            let task = inner.lock().ok().and_then(|state| {
                let job = state
                    .connections
                    .get(&worker)?
                    .jobs
                    .iter()
                    .find(|job| job.id == watch_id)?;
                if job.recovery.as_ref()?.deadline != deadline {
                    return None;
                }
                let WatchTarget::Job(job_id) = &job.target else {
                    return None;
                };
                Some(RecoveryTask {
                    watch: watch_id,
                    job_id: job_id.clone(),
                    workbench: Arc::clone(&job.workbench),
                    action: RecoveryAction::Fence,
                    deadline,
                    watchdog: None,
                })
            });
            if let Some(task) = task {
                let hub = JobEventHub {
                    inner,
                    #[cfg(test)]
                    read_override: None,
                    #[cfg(test)]
                    clock_override: None,
                };
                hub.recover_observation(&worker, task).await;
            }
        });
    }

    async fn recover_observation(&self, worker: &WorkerPresentationBinding, task: RecoveryTask) {
        let workbench = Arc::clone(&task.workbench);
        let job_id = task.job_id.clone();
        let expected = worker.clone();
        match task.action {
            RecoveryAction::Cancel => {
                let outcome = tauri::async_runtime::spawn_blocking(move || {
                    workbench.cancel_job_for_observation_recovery(&job_id, &expected)
                })
                .await;
                if matches!(outcome, Ok(Ok(_)))
                    && let Ok(mut state) = self.inner.lock()
                    && let Some(job) = state
                        .connections
                        .get_mut(worker)
                        .and_then(|watch| watch.jobs.iter_mut().find(|job| job.id == task.watch))
                    && let Some(recovery) = &mut job.recovery
                {
                    recovery.cancel_acknowledged = true;
                }
                // A timed-out cancel may already have applied. Retry only
                // this idempotent cancel, keep polling, and retain the same
                // absolute recovery deadline until a real terminal reading.
            }
            RecoveryAction::Fence => {
                let inner = Arc::clone(&self.inner);
                let watch_id = task.watch;
                let deadline = task.deadline;
                let outcome = tauri::async_runtime::spawn_blocking(move || {
                    let state = inner.lock().ok()?;
                    let watched = state
                        .connections
                        .get(&expected)?
                        .jobs
                        .iter()
                        .find(|job| job.id == watch_id)?;
                    if watched.recovery.as_ref()?.deadline != deadline {
                        return None;
                    }
                    // Keep this watch stable through the local fence; no RPC
                    // is performed here. Workbench also checks the exact
                    // route and any terminal another caller already read.
                    Some(workbench.fence_unobservable_job_worker(&job_id, &expected))
                })
                .await;
                let event = match outcome {
                    Ok(Some(Ok(Some(snapshot)))) => Some(reading_event(&task.job_id, &snapshot)),
                    Ok(Some(Ok(None))) => Some(host_failure(
                        Some(task.job_id),
                        &SelectedHostError::new(
                            SelectedHostErrorCode::WorkerEpochFailed,
                            "job-observation-deadline",
                        ),
                    )),
                    Ok(Some(Err(error))) => Some(host_failure(Some(task.job_id), &error)),
                    Ok(None) | Err(_) => None,
                };
                if let Some(event) = event {
                    self.finish_watch(worker, task.watch, event);
                }
            }
        }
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
    fn recovery_action(
        &mut self,
        reading: &Reading,
        worker: &WorkerPresentationBinding,
        now: Instant,
    ) -> Result<Option<RecoveryTask>, SelectedHostError> {
        let Reading::Job { job_id, polled } = reading else {
            return Ok(None);
        };
        match &polled.reading {
            Err(error) if poll_timed_out(error) => {
                self.poll_timeouts = self.poll_timeouts.saturating_add(1);
            }
            Ok(Some(snapshot)) if polled.credentials.is_ok() => {
                self.poll_timeouts = 0;
                if matches!(
                    JobState::try_from(snapshot.state),
                    Ok(JobState::Succeeded | JobState::Failed | JobState::Canceled)
                ) {
                    self.recovery = None;
                    return Ok(None);
                }
            }
            _ => return Ok(None),
        }
        let mut watchdog = None;
        if self.recovery.is_none() && self.poll_timeouts >= POLL_TIMEOUTS_BEFORE_CANCEL {
            let (stop, stopped) = oneshot::channel();
            watchdog = Some(stopped);
            self.recovery = Some(ObservationRecovery {
                deadline: now
                    + self
                        .workbench
                        .job_observation_recovery_budget(job_id, worker)?,
                cancel_acknowledged: false,
                _watchdog_cancel: stop,
            });
        }
        let action = match &self.recovery {
            Some(recovery) if now >= recovery.deadline => RecoveryAction::Fence,
            Some(recovery) if !recovery.cancel_acknowledged => RecoveryAction::Cancel,
            _ => return Ok(None),
        };
        Ok(Some(RecoveryTask {
            watch: self.id,
            job_id: job_id.clone(),
            workbench: Arc::clone(&self.workbench),
            action,
            deadline: self
                .recovery
                .as_ref()
                .expect("recovery action has a deadline")
                .deadline,
            watchdog,
        }))
    }

    /// The events one reading asks for, and a credential request to answer.
    fn observe(
        &mut self,
        reading: Reading,
    ) -> (
        Vec<FormatJobEvent>,
        Option<(String, PendingCredentialResolution)>,
    ) {
        match reading {
            Reading::Job { job_id, polled } => match (polled.reading, polled.credentials) {
                (Err(error), _) if poll_timed_out(&error) => (Vec::new(), None),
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
            },
            Reading::Submission { sequence, lookup } => match *lookup {
                Err(error) => (vec![host_failure(None, &error)], None),
                Ok(snapshot) => match snapshot.job.as_ref().and_then(|job| job.job_id.clone()) {
                    Some(job_id) => {
                        self.target = WatchTarget::Job(job_id.clone());
                        let mut events = vec![FormatJobEvent::Submitted {
                            job_id: job_id.clone(),
                            submission_sequence: sequence,
                        }];
                        events.extend(self.reading_events(&job_id, &snapshot));
                        (events, None)
                    }
                    None => (vec![unsubmitted_event(&snapshot)], None),
                },
            },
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

fn poll_timed_out(error: &SelectedHostError) -> bool {
    error.code == SelectedHostErrorCode::OperationInFlight && error.subject == "worker-deadline"
}

/// Retire what has settled for one Window on one Worker connection epoch:
/// its terminal submissions whose results were acknowledged, discarded,
/// attached, never produced or left unclaimed past their frozen
/// `unclaimed_result_seconds`, contiguously through the highest such sequence
/// (`Workbench::retire_settled_submissions`). A result that still waits for
/// acknowledgement within that time holds the watermark below it. Blocking;
/// a refusal leaves the ledger as it was and the next pass retries.
pub(crate) fn retire_settled(workbench: &Workbench, worker: &WorkerPresentationBinding) {
    let _ = workbench.retire_settled_submissions(worker);
}

/// Read one tick's batch: every watched Job of one Window with one batched
/// poll, and each uncertain submission by its sequence; then retire what has
/// settled for every Window read. Blocking.
fn read(batch: WatchBatch, worker: &WorkerPresentationBinding) -> Vec<(u64, Reading)> {
    /// One Window's watched Jobs: watch ids and Host Job ids.
    struct WindowJobs {
        workbench: Arc<Workbench>,
        jobs: Vec<(u64, String)>,
    }
    let mut readings = Vec::with_capacity(batch.len());
    let mut windows: Vec<WindowJobs> = Vec::new();
    let mut read_windows: Vec<Arc<Workbench>> = Vec::new();
    for (id, workbench, target) in batch {
        if !read_windows
            .iter()
            .any(|window| Arc::ptr_eq(window, &workbench))
        {
            read_windows.push(Arc::clone(&workbench));
        }
        match target {
            WatchTarget::Submission(sequence) => {
                let lookup = workbench.lookup_submission(sequence);
                // A submission the Worker never saw is fenced, so a late copy
                // of the timed-out submit cannot run unwatched and the ledger
                // can retire past it. Its event stays `failed` `unseen`.
                if lookup.as_ref().is_ok_and(|snapshot| {
                    snapshot.job.is_none()
                        && snapshot
                            .failure
                            .as_ref()
                            .and_then(|failure| failure.code.as_deref())
                            == Some("unseen")
                }) {
                    let _ = workbench.cancel_submission(sequence);
                }
                readings.push((
                    id,
                    Reading::Submission {
                        sequence,
                        lookup: Box::new(lookup),
                    },
                ));
            }
            WatchTarget::Job(job_id) => {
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
                Reading::Job {
                    job_id,
                    polled: Box::new(PolledJob {
                        reading,
                        credentials,
                    }),
                },
            ));
        }
    }
    for workbench in read_windows {
        retire_settled(&workbench, worker);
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

/// The terminal event of a submission the Worker names no Job for: fenced
/// (canceled before its Job existed) or never seen or already retired.
fn unsubmitted_event(snapshot: &SubmissionSnapshot) -> FormatJobEvent {
    let failure = snapshot.failure.as_ref();
    let code = failure.and_then(|failure| failure.code.clone());
    if JobState::try_from(snapshot.state) == Ok(JobState::Canceled)
        || code.as_deref() == Some("fenced")
    {
        return FormatJobEvent::Canceled { job_id: None };
    }
    FormatJobEvent::Failed {
        job_id: None,
        code: code.unwrap_or_else(|| "unspecified".to_owned()),
        subject: failure.and_then(|failure| failure.subject.clone()),
        diagnostic: failure
            .and_then(|failure| {
                prisena_format_plugin_host::contract::OperationFailureV1::from_wire(failure).ok()
            })
            .and_then(|failure| failure.diagnostic),
        detail_omitted: failure.is_some_and(|failure| failure.detail_omitted),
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
            4096,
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
                retire_settled(&workbench, &binding);
            }
        }
        println!(
            "PRISENA_RUNTIME_PROBE {}",
            serde_json::json!({"schemaVersion":1,"kind":"watch_lag",
            "poll_interval_ms":JOB_EVENT_INTERVAL.as_millis(),"samples":samples,
            "scope":"actual JobEventHub + in-process lifecycle Worker + recording Channel, one Window/Job at a time",
            "clock":"monotonic Instant recorded in adapter return and Channel callback",
            "includes":"runtime finalization + batched PollJobs scheduling/RPC + Channel delivery; not pure poll-only or WebView rendering"})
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

    /// Lose the RPC response before Workbench observes a snapshot. The
    /// Worker remains connected and its Job continues independently.
    fn timed_out_readings(batch: WatchBatch) -> Vec<(u64, Reading)> {
        batch
            .into_iter()
            .map(|(id, _, target)| {
                let error =
                    prisena_format_plugin_host::WorkerConnectionError::ControlTimeout.into();
                let reading = match target {
                    WatchTarget::Job(job_id) => Reading::Job {
                        job_id,
                        polled: Box::new(PolledJob {
                            reading: Err(error),
                            credentials: Ok(None),
                        }),
                    },
                    WatchTarget::Submission(sequence) => Reading::Submission {
                        sequence,
                        lookup: Box::new(Err(error)),
                    },
                };
                (id, reading)
            })
            .collect()
    }

    #[test]
    fn recovery_uses_an_already_observed_terminal_without_fencing_its_worker() {
        use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

        let worker = TestWorker::start("epoch-events-known-terminal");
        let (_process, workbench) = worker.workbench("window-events-known-terminal");
        let sequence = prepare_open(
            &workbench,
            "open-known-terminal",
            r#"{"holdUntilCanceled":true}"#,
        );
        let dispatched = submit(&workbench, sequence);
        let job_id = dispatched.job_id.clone().unwrap();
        let reader_workbench = Arc::clone(&workbench);
        let reader_job = job_id.clone();
        let reads = AtomicUsize::new(0);
        let elapsed = Arc::new(AtomicU64::new(0));
        let read_elapsed = Arc::clone(&elapsed);
        let started = Instant::now();
        let hub = JobEventHub {
            read_override: Some(Arc::new(move |batch, _worker| {
                if reads.fetch_add(1, Ordering::SeqCst) >= 3 {
                    let snapshot = reader_workbench.poll_job(&reader_job).unwrap().unwrap();
                    if JobState::try_from(snapshot.state) == Ok(JobState::Canceled) {
                        read_elapsed.store(151, Ordering::SeqCst);
                    }
                }
                timed_out_readings(batch)
            })),
            clock_override: Some(Arc::new(move || {
                started + Duration::from_secs(elapsed.load(Ordering::SeqCst))
            })),
            ..JobEventHub::default()
        };
        let events = watch(&hub, &workbench, &dispatched);
        let deadline = Instant::now() + Duration::from_secs(3);
        let events = wait_until(&events, |events| {
            terminal(events) || Instant::now() >= deadline
        });
        assert_eq!(
            events.last().unwrap(),
            &serde_json::json!({"kind":"canceled", "jobId":job_id})
        );
        assert!(
            worker.connection.is_live(),
            "a proven terminal Job did not need an epoch fence"
        );
    }

    #[test]
    fn recovery_deadline_fences_the_actual_epoch_before_a_terminal_failure() {
        use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

        let worker = TestWorker::start("epoch-events-recovery-deadline");
        let (_process, workbench) = worker.workbench("window-events-recovery-deadline");
        let sequence = prepare_open(
            &workbench,
            "open-recovery-deadline",
            r#"{"holdUntilCanceled":true}"#,
        );
        let dispatched = submit(&workbench, sequence);
        let job_id = dispatched.job_id.clone().unwrap();
        let binding = workbench.job_worker(&job_id).unwrap();
        assert_eq!(
            workbench
                .job_observation_recovery_budget(&job_id, &binding)
                .unwrap(),
            Duration::from_secs(150)
        );
        let mut different_epoch = binding.clone();
        different_epoch.epoch_reference.push_str("-different");
        assert!(
            workbench
                .fence_unobservable_job_worker(&job_id, &different_epoch)
                .is_err()
        );
        assert!(
            worker.connection.is_live(),
            "a stale epoch identity closed a live connection"
        );
        let reads = AtomicUsize::new(0);
        let elapsed = Arc::new(AtomicU64::new(0));
        let read_elapsed = Arc::clone(&elapsed);
        let started = Instant::now();
        let hub = JobEventHub {
            read_override: Some(Arc::new(move |batch, _worker| {
                if reads.fetch_add(1, Ordering::SeqCst) >= 3 {
                    read_elapsed.store(151, Ordering::SeqCst);
                }
                timed_out_readings(batch)
            })),
            clock_override: Some(Arc::new(move || {
                started + Duration::from_secs(elapsed.load(Ordering::SeqCst))
            })),
            ..JobEventHub::default()
        };
        let events = wait_until(&watch(&hub, &workbench, &dispatched), terminal);
        assert_eq!(
            events.last().unwrap(),
            &serde_json::json!({
                "kind":"failed", "jobId":job_id, "code":"workerEpochFailed", "subject":"job-observation-deadline"
            })
        );
        assert!(
            !worker.connection.is_live(),
            "the terminal event must follow an actual connection fence"
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event["kind"] == "submitted")
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event["kind"] == "failed")
                .count(),
            1
        );
    }

    #[test]
    fn recovery_watchdog_does_not_wait_for_a_blocked_poll_batch() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let worker = TestWorker::start("epoch-events-watchdog");
        let (_process, workbench) = worker.workbench("window-events-watchdog");
        let sequence = prepare_open(&workbench, "open-watchdog", r#"{"holdUntilCanceled":true}"#);
        let dispatched = submit(&workbench, sequence);
        let reads = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&reads);
        let (resume, resumed) = std::sync::mpsc::channel();
        let resumed = Mutex::new(resumed);
        // Freeze the recovery clock so its normal 150 s budget expires in
        // 600 ms of wall time, while the fourth blocking poll is still held.
        let recovery_now = Instant::now() - Duration::from_millis(149_400);
        let hub = JobEventHub {
            read_override: Some(Arc::new(move |batch, _worker| {
                if observed.fetch_add(1, Ordering::SeqCst) == 3 {
                    let _ = resumed.lock().unwrap().recv_timeout(Duration::from_secs(3));
                }
                timed_out_readings(batch)
            })),
            clock_override: Some(Arc::new(move || recovery_now)),
            ..JobEventHub::default()
        };
        let events = watch(&hub, &workbench, &dispatched);
        let limit = Instant::now() + Duration::from_secs(2);
        let observed = wait_until(&events, |events| {
            terminal(events) || Instant::now() >= limit
        });
        let _ = resume.send(());
        assert!(reads.load(Ordering::SeqCst) >= 4);
        assert!(
            terminal(&observed),
            "the watchdog waited for the blocked batch: {observed:?}"
        );
        assert_eq!(observed.last().unwrap()["code"], "workerEpochFailed");
        assert!(!worker.connection.is_live());
    }

    #[test]
    fn a_successful_poll_resets_consecutive_timeouts_without_canceling_the_job() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let worker = TestWorker::start("epoch-events-intermittent-timeout");
        let (_process, workbench) = worker.workbench("window-events-intermittent-timeout");
        let reads = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&reads);
        let hub = JobEventHub {
            read_override: Some(Arc::new(move |batch, worker| {
                if observed.fetch_add(1, Ordering::SeqCst).is_multiple_of(2) {
                    timed_out_readings(batch)
                } else {
                    read(batch, worker)
                }
            })),
            ..JobEventHub::default()
        };
        let sequence = prepare_open(
            &workbench,
            "open-intermittent-timeout",
            r#"{"holdUntilCanceled":true}"#,
        );
        let dispatched = submit(&workbench, sequence);
        let job_id = dispatched.job_id.clone().unwrap();
        let events = watch(&hub, &workbench, &dispatched);
        let seen = wait_until(&events, |events| {
            reads.load(Ordering::SeqCst) >= 7 || terminal(events)
        });
        assert!(
            !terminal(&seen),
            "separated timeouts must not accumulate: {seen:?}"
        );
        assert_eq!(
            JobState::try_from(workbench.poll_job(&job_id).unwrap().unwrap().state),
            Ok(JobState::Running)
        );
        workbench.cancel_job(&job_id).unwrap();
        let events = wait_until(&events, terminal);
        assert_eq!(events.last().unwrap()["kind"], "canceled");
        assert!(worker.connection.is_live());
    }

    #[test]
    fn repeated_poll_timeouts_cancel_only_the_original_job_and_wait_for_its_terminal() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let worker = TestWorker::start("epoch-events-repeated-timeout");
        let (process, workbench) = worker.workbench("window-events-repeated-timeout");
        let peer = Arc::new(
            process
                .create_workbench("window-events-timeout-peer")
                .unwrap(),
        );
        let peer_sequence =
            prepare_open(&peer, "open-timeout-peer", r#"{"holdUntilCanceled":true}"#);
        let peer_job = submit(&peer, peer_sequence).job_id.unwrap();
        let reads = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&reads);
        let watchdog_at = Instant::now() + Duration::from_millis(1500);
        let recovery_now = watchdog_at - Duration::from_secs(150);
        let hub = JobEventHub {
            read_override: Some(Arc::new(move |batch, worker| {
                let ordinal = observed.fetch_add(1, Ordering::SeqCst);
                if ordinal < 3 {
                    timed_out_readings(batch)
                } else {
                    read(batch, worker)
                }
            })),
            clock_override: Some(Arc::new(move || recovery_now)),
            ..JobEventHub::default()
        };
        let sequence = prepare_open(
            &workbench,
            "open-repeated-timeout",
            r#"{"holdUntilCanceled":true}"#,
        );
        let dispatched = submit(&workbench, sequence);
        let job_id = dispatched.job_id.clone().unwrap();
        let events = watch(&hub, &workbench, &dispatched);
        let deadline = Instant::now() + Duration::from_secs(3);
        let events = wait_until(&events, |events| {
            terminal(events) || Instant::now() >= deadline
        });
        assert_eq!(
            events.last().unwrap(),
            &serde_json::json!({"kind":"canceled", "jobId":job_id}),
            "persistent observation timeouts did not cancel and settle the original Job"
        );
        assert!(
            worker.connection.is_live(),
            "ordinary recovery killed the shared Worker"
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event["kind"] == "submitted")
                .count(),
            1
        );
        assert_progress_between(&events, &job_id);
        // A late watchdog must not fence the shared epoch after the first
        // Job's real terminal removed its watch.
        while Instant::now() < watchdog_at + Duration::from_millis(50) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(worker.connection.is_live());
        assert_eq!(
            JobState::try_from(peer.poll_job(&peer_job).unwrap().unwrap().state),
            Ok(JobState::Running)
        );
        peer.cancel_job(&peer_job).unwrap();
    }

    #[test]
    fn epoch_loss_still_finishes_the_watch_without_a_recovery_delay() {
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
    fn submission_lookup_and_credential_read_timeouts_keep_their_existing_terminal_policy() {
        for unknown_submission in [false, true] {
            let epoch = format!("epoch-events-outside-recovery-{unknown_submission}");
            let worker = TestWorker::start(&epoch);
            let (_process, workbench) = worker.workbench(&format!("window-{epoch}"));
            let sequence = prepare_open(
                &workbench,
                "open-outside-recovery",
                r#"{"holdUntilCanceled":true}"#,
            );
            let mut dispatched = submit(&workbench, sequence);
            let job_id = dispatched.job_id.clone().unwrap();
            if unknown_submission {
                dispatched.job_id = None;
                dispatched.disposition = FormatDispatchDisposition::Uncertain;
            }
            let hub = JobEventHub {
                read_override: Some(Arc::new(move |batch, worker| {
                    if unknown_submission {
                        return timed_out_readings(batch);
                    }
                    let mut readings = read(batch, worker);
                    for (_, reading) in &mut readings {
                        if let Reading::Job { polled, .. } = reading {
                            polled.credentials = Err(
                                prisena_format_plugin_host::WorkerConnectionError::ControlTimeout
                                    .into(),
                            );
                        }
                    }
                    readings
                })),
                ..JobEventHub::default()
            };
            let events = wait_until(&watch(&hub, &workbench, &dispatched), terminal);
            assert_eq!(events.last().unwrap()["code"], "operationInFlight");
            assert!(worker.connection.is_live());
            workbench.cancel_job(&job_id).unwrap();
        }
    }

    #[test]
    fn a_transient_poll_timeout_preserves_the_watch_and_the_original_jobs_cancel() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let worker = TestWorker::start("epoch-events-timeout-recovery");
        let (_process, workbench) = worker.workbench("window-events-timeout-recovery");
        let reads = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&reads);
        let (resume, resumed) = std::sync::mpsc::channel();
        let resumed = Mutex::new(resumed);
        let hub = JobEventHub {
            read_override: Some(Arc::new(move |batch, worker| {
                let ordinal = observed.fetch_add(1, Ordering::SeqCst);
                if ordinal == 1 {
                    resumed
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(5))
                        .unwrap();
                }
                if ordinal == 0 {
                    timed_out_readings(batch)
                } else {
                    read(batch, worker)
                }
            })),
            ..JobEventHub::default()
        };
        let sequence = prepare_open(
            &workbench,
            "open-timeout-recovery",
            r#"{"holdUntilCanceled":true}"#,
        );
        let dispatched = submit(&workbench, sequence);
        let job_id = dispatched.job_id.clone().unwrap();
        let events = watch(&hub, &workbench, &dispatched);
        let observed = wait_until(&events, |events| {
            reads.load(Ordering::SeqCst) >= 2 || terminal(events)
        });
        assert!(
            !terminal(&observed),
            "a read timeout ended a live Job: {observed:?}"
        );
        assert!(worker.connection.is_live());
        assert_eq!(hub.watched(), 1);
        workbench.cancel_job(&job_id).unwrap();
        resume.send(()).unwrap();
        let events = wait_until(&events, terminal);
        assert_eq!(
            events.last().unwrap(),
            &serde_json::json!({"kind":"canceled", "jobId":job_id})
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event["kind"] == "submitted")
                .count(),
            1
        );
        assert_progress_between(&events, &job_id);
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

    #[test]
    fn an_uncertain_dispatch_is_resolved_by_its_submission_sequence() {
        let worker = TestWorker::start("epoch-events-uncertain");
        let (_process, workbench) = worker.workbench("window-events-uncertain");
        let hub = JobEventHub::default();
        // The Worker accepted the submission, but the dispatch reply lost it.
        let sequence = prepare_open(&workbench, "open-uncertain", "{}");
        let accepted = submit(&workbench, sequence);
        let uncertain = FormatDispatchResponse {
            submission_sequence: sequence,
            disposition: FormatDispatchDisposition::Uncertain,
            job_id: None,
        };
        let events = wait_until(&watch(&hub, &workbench, &uncertain), terminal);
        let job_id = accepted.job_id.unwrap();
        assert_eq!(
            events[0],
            serde_json::json!({ "kind": "submitted", "jobId": job_id, "submissionSequence": sequence })
        );
        assert_eq!(
            events.last().unwrap(),
            &serde_json::json!({ "kind": "completed", "jobId": job_id })
        );

        // A submission the Worker never saw ends without naming a Job.
        let unseen = prepare_open(&workbench, "open-unseen", "{}");
        let events = wait_until(
            &watch(
                &hub,
                &workbench,
                &FormatDispatchResponse {
                    submission_sequence: unseen,
                    disposition: FormatDispatchDisposition::Uncertain,
                    job_id: None,
                },
            ),
            terminal,
        );
        assert_eq!(
            events,
            [serde_json::json!({ "kind": "failed", "code": "unseen", "subject": "submission" })]
        );
        // The watch fenced it: no late copy can run, and the ledger knows how it ended.
        assert!(worker.connection.submission_reconciled(unseen));

        // One canceled before its Job existed ends `canceled`, still without a Job.
        let fenced = prepare_open(&workbench, "open-fenced", "{}");
        workbench.cancel_submission(fenced).unwrap();
        let events = wait_until(
            &watch(
                &hub,
                &workbench,
                &FormatDispatchResponse {
                    submission_sequence: fenced,
                    disposition: FormatDispatchDisposition::Uncertain,
                    job_id: None,
                },
            ),
            terminal,
        );
        assert_eq!(events, [serde_json::json!({ "kind": "canceled" })]);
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
    fn a_long_session_keeps_dispatching_past_the_unretired_ceiling() {
        const LIMIT: usize = 3;
        let worker = TestWorker::start_with_unretired_limit("epoch-events-ceiling", LIMIT);
        let (_process, workbench) = worker.workbench("window-events-ceiling");
        let hub = JobEventHub::default();
        let mut sequences = Vec::new();
        // Four times the ceiling: without retirement the fourth dispatch would
        // be refused. Each Job is settled after its watch ended, and the next
        // dispatch's watch retires it.
        for index in 0..4 * LIMIT {
            let (sequence, job_id) =
                complete_open(&hub, &workbench, &format!("open-ceiling-{index}"));
            discard(&workbench, &job_id);
            sequences.push(sequence);
            assert!(worker.connection.unretired_submissions() <= 2);
        }
        let last = *sequences.last().unwrap();
        let watermark = worker.connection.retirement_watermark();
        assert!(watermark >= sequences[sequences.len() - 2] && watermark < last);
        complete_open(&hub, &workbench, "open-ceiling-final");
        assert!(worker.connection.retirement_watermark() >= last);
    }

    #[test]
    fn unacknowledged_results_are_not_retired() {
        const LIMIT: usize = 4;
        let worker = TestWorker::start_with_unretired_limit("epoch-events-unacknowledged", LIMIT);
        let (_process, workbench) = worker.workbench("window-events-unacknowledged");
        let hub = JobEventHub::default();
        // The first result is neither acknowledged nor discarded yet; the
        // three after it are settled, each followed by a retirement pass.
        let (pending_sequence, pending_job) = complete_open(&hub, &workbench, "open-pending");
        let binding = workbench.job_worker(&pending_job).unwrap();
        let mut settled = Vec::new();
        for name in ["open-settled-1", "open-settled-2", "open-settled-3"] {
            let (sequence, job_id) = complete_open(&hub, &workbench, name);
            discard(&workbench, &job_id);
            retire_settled(&workbench, &binding);
            settled.push(sequence);
        }
        // Nothing was retired past the pending result, which stays claimable
        // and tracked, so the ledger is full and the next dispatch is refused.
        assert!(worker.connection.retirement_watermark() < pending_sequence);
        assert!(workbench.fetch_result(&pending_job).unwrap().is_some());
        assert!(workbench.job_worker(&pending_job).is_some());
        assert_eq!(worker.connection.unretired_submissions(), LIMIT);
        let source = std::env::current_exe().unwrap().canonicalize().unwrap();
        workbench
            .accept_local_source(
                "lifecycle.open",
                "open-refused",
                prisena_core::LocalSourceSelection::StandaloneFile(&source),
            )
            .unwrap();
        let refused = workbench
            .prepare_job(
                "lifecycle.open",
                &prisena_core::FormatJobTarget::Opening {
                    open_request_id: "open-refused".into(),
                },
                prisena_core::PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                crate::test_worker::job_policy(),
            )
            .unwrap_err();
        assert_eq!(refused.code, SelectedHostErrorCode::CapacityExceeded);
        // Once the held result is settled, everything through the last
        // settled submission retires and dispatch is admitted again.
        discard(&workbench, &pending_job);
        retire_settled(&workbench, &binding);
        assert!(worker.connection.retirement_watermark() >= *settled.last().unwrap());
        assert_eq!(worker.connection.unretired_submissions(), 0);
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
                disposition: FormatDispatchDisposition::Fenced,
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
