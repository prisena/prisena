//! Window-owned Open requests. Correlation ids never grant source authority.
use super::open_scheduler::OpenScheduler;
use super::{
    OpenAttemptRecord, OpenAttemptSnapshot, OpenAttemptStatus, OpenAttemptTerminal, OpenWaitReason,
    Workbench, validate_open_request_id,
};
use prisena_model::{
    CommandResult, MAX_TERMINAL_OPEN_REQUESTS, MAX_WINDOW_PENDING_OPENS, OpenBudgetPolicy,
};
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

#[derive(Default)]
pub(super) struct OpenRequests {
    records: Mutex<Registry>,
    picker: Arc<std::sync::atomic::AtomicBool>,
}
#[derive(Default)]
struct Registry {
    records: BTreeMap<String, Arc<RequestRecord>>,
    order: VecDeque<String>,
}

pub(super) struct RequestRecord {
    pub(super) id: String,
    ticket: u64,
    window: u64,
    scheduler: OpenScheduler,
    submitted: Instant,
    state: Mutex<RequestState>,
}
pub(super) struct RequestState {
    pub(super) capture: Option<OpenAttemptRecord>,
    pub(super) status: OpenAttemptStatus,
    pub(super) canceled: bool,
    started: Option<Instant>,
    finished: Option<Instant>,
    policy: Option<OpenBudgetPolicy>,
    source_name: Option<String>,
    failure: Option<String>,
}

/// A native-only handle to one request in its invoking Window. It is not serializable.
#[derive(Clone)]
pub struct OpenRequest(Arc<Owner>);
struct Owner {
    record: Arc<RequestRecord>,
}
#[derive(Clone)]
pub enum OpenRequestInput {
    New(String),
    Registered(OpenRequest),
}
impl From<String> for OpenRequestInput {
    fn from(value: String) -> Self {
        Self::New(value)
    }
}
impl From<OpenRequest> for OpenRequestInput {
    fn from(value: OpenRequest) -> Self {
        Self::Registered(value)
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum OpenCancelOutcome {
    Accepted,
    AlreadyRequested,
    TooLate,
    NotRegistered,
}

impl OpenRequests {
    fn registry(&self) -> MutexGuard<'_, Registry> {
        self.records
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(super) fn register(&self, state: &Workbench, id: String) -> CommandResult<OpenRequest> {
        validate_open_request_id(&id)?;
        let mut registry = self.registry();
        if registry.records.contains_key(&id) {
            return Err("openRequestId has already been registered and cannot be reused".into());
        }
        // Only terminal summaries are evicted. Active requests always remain addressable.
        let terminal: Vec<_> = registry
            .order
            .iter()
            .filter(|id| {
                registry
                    .records
                    .get(*id)
                    .is_some_and(|r| r.state().finished.is_some())
            })
            .cloned()
            .collect();
        for id in terminal.iter().take(
            terminal
                .len()
                .saturating_sub(MAX_TERMINAL_OPEN_REQUESTS - 1),
        ) {
            registry.records.remove(id);
            registry.order.retain(|candidate| candidate != id);
        }
        let ticket = state
            .process_runtime
            .open_scheduler
            .register(state.open_window)?;
        let record = Arc::new(RequestRecord {
            id: id.clone(),
            ticket,
            window: state.open_window,
            scheduler: state.process_runtime.open_scheduler.clone(),
            submitted: Instant::now(),
            state: Mutex::new(RequestState {
                capture: None,
                status: OpenAttemptStatus::Selecting,
                canceled: false,
                started: None,
                finished: None,
                policy: None,
                source_name: None,
                failure: None,
            }),
        });
        registry.order.push_back(id.clone());
        registry.records.insert(id, record.clone());
        Ok(OpenRequest(Arc::new(Owner { record })))
    }
    pub(super) fn pending(&self) -> bool {
        self.registry()
            .records
            .values()
            .any(|r| r.state().finished.is_none())
    }
    pub(super) fn get(&self, id: &str) -> Option<Arc<RequestRecord>> {
        self.registry().records.get(id).cloned()
    }
    pub(super) async fn shutdown(&self, state: &Workbench) {
        state
            .process_runtime
            .open_scheduler
            .close(state.open_window);
        let records: Vec<_> = self.registry().records.values().cloned().collect();
        for record in &records {
            record.cancel();
        }
        // The command/worker owner retains its ticket until normal settlement or Drop drains it.
        for record in records {
            record.scheduler.wait_released(record.ticket).await;
        }
    }
}

impl RequestRecord {
    pub(super) fn state(&self) -> MutexGuard<'_, RequestState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(super) fn cancel(&self) -> OpenCancelOutcome {
        let mut state = self.state();
        if state.finished.is_some()
            || state
                .capture
                .as_ref()
                .is_some_and(|r| r.publication_claimed)
        {
            return OpenCancelOutcome::TooLate;
        }
        if state.canceled {
            return OpenCancelOutcome::AlreadyRequested;
        }
        state.canceled = true;
        if let Some(capture) = &state.capture {
            capture.runtime.request_cancel();
            capture.remote_cancellation.cancel();
        }
        if state.started.is_some() {
            state.status = OpenAttemptStatus::Canceling;
        }
        drop(state);
        self.scheduler.cancel(self.ticket);
        OpenCancelOutcome::Accepted
    }
    pub(super) fn snapshot(&self) -> OpenAttemptSnapshot {
        let state = self.state();
        let end = state.finished.unwrap_or_else(Instant::now);
        let waiting_millis = state
            .started
            .unwrap_or(end)
            .saturating_duration_since(self.submitted)
            .as_millis() as u64;
        let (queue_position, query) = self.scheduler.waiting(self.ticket);
        let mut snapshot = state
            .capture
            .as_ref()
            .map(OpenAttemptRecord::snapshot)
            .unwrap_or_else(|| OpenAttemptSnapshot {
                open_request_id: self.id.clone(),
                status: state.status,
                progress: None,
                remote_read_progress: None,
                failure: None,
                queue_position: None,
                waiting_millis: 0,
                wait_reason: None,
                deadline_millis: None,
                source_name: None,
            });
        snapshot.status = state.status;
        snapshot.failure = state.failure.clone().or(snapshot.failure);
        snapshot.waiting_millis = waiting_millis;
        snapshot.queue_position = if matches!(state.status, OpenAttemptStatus::Queued) {
            queue_position
        } else {
            None
        };
        snapshot.wait_reason = if matches!(state.status, OpenAttemptStatus::Queued) {
            Some(if query {
                OpenWaitReason::Query
            } else {
                OpenWaitReason::Readers
            })
        } else {
            None
        };
        snapshot.deadline_millis = state.policy.as_ref().map(|p| p.common.deadline_millis);
        snapshot.source_name = state.source_name.clone();
        if let (Some(progress), Some(started)) = (&mut snapshot.progress, state.started) {
            progress.elapsed_millis = end.saturating_duration_since(started).as_millis() as u64;
        }
        snapshot
    }
    async fn complete(&self, failure: Option<String>) {
        let runtime = {
            let state = self.state();
            if state.finished.is_some() {
                return;
            }
            state.capture.as_ref().map(|c| c.runtime.clone())
        };
        if let Some(runtime) = runtime {
            // Draining is also required on an error, not just an accepted user cancel.
            if failure.is_some() || self.state().canceled {
                runtime.cancel_and_drain().await;
            }
        }
        let mut state = self.state();
        if state.finished.is_some() {
            return;
        }
        let published = state
            .capture
            .as_ref()
            .is_some_and(|c| c.publication_claimed);
        state.status = if published {
            OpenAttemptStatus::Succeeded
        } else if state.canceled {
            OpenAttemptStatus::Canceled
        } else if failure.is_some() {
            OpenAttemptStatus::Failed
        } else {
            OpenAttemptStatus::Succeeded
        };
        state.failure = failure.map(|value| value.chars().take(2048).collect());
        let terminal = match state.status {
            OpenAttemptStatus::Succeeded => OpenAttemptTerminal::Succeeded,
            OpenAttemptStatus::Canceled => OpenAttemptTerminal::Canceled,
            _ => OpenAttemptTerminal::Failed(
                state
                    .failure
                    .clone()
                    .unwrap_or_else(|| "Open failed".into()),
            ),
        };
        if let Some(capture) = &mut state.capture {
            capture.terminal = Some(terminal);
        }
        state.finished = Some(Instant::now());
        drop(state);
        self.scheduler.release(self.ticket);
    }
}

impl OpenRequest {
    pub fn is_cancel_requested(&self) -> bool {
        self.0.record.state().canceled
    }
    pub fn remaining_millis(&self) -> CommandResult<u64> {
        self.ensure_live()?;
        let state = self.0.record.state();
        let policy = state.policy.as_ref().ok_or("Open is not dispatched")?;
        let elapsed = state
            .started
            .map(|s| s.elapsed().as_millis() as u64)
            .unwrap_or(0);
        Ok(policy.common.deadline_millis.saturating_sub(elapsed).max(1))
    }
    pub fn id(&self) -> &str {
        &self.0.record.id
    }
    pub(super) fn record(&self) -> &Arc<RequestRecord> {
        &self.0.record
    }
    pub fn set_source_name(&self, name: &str) {
        self.0.record.state().source_name = Some(name.chars().take(2048).collect());
    }
    pub fn ensure_live(&self) -> CommandResult<()> {
        let state = self.0.record.state();
        if state.canceled || state.finished.is_some() {
            return Err("Open request was canceled or has already ended".into());
        }
        if let (Some(started), Some(policy)) = (state.started, &state.policy)
            && started.elapsed().as_millis() >= u128::from(policy.common.deadline_millis)
        {
            return Err("Open capture deadline exceeded".into());
        }
        Ok(())
    }
    pub async fn admit(&self, state: &Workbench) -> CommandResult<OpenBudgetPolicy> {
        if self.0.record.window != state.open_window
            || !state
                .open_requests
                .get(self.id())
                .is_some_and(|r| Arc::ptr_eq(&r, &self.0.record))
        {
            return Err("Open request belongs to another Window".into());
        }
        self.ensure_live()?;
        if let Some(policy) = self.0.record.state().policy.clone() {
            return Ok(policy);
        }
        {
            let mut request = self.0.record.state();
            request.status = OpenAttemptStatus::Queued;
        }
        self.0.record.scheduler.ready(self.0.record.ticket);
        self.0
            .record
            .scheduler
            .acquire(self.0.record.ticket)
            .await?;
        let policy = state.open_budget_policy().await;
        let mut request = self.0.record.state();
        if request.canceled {
            return Err("Open request was canceled".into());
        }
        request.started = Some(Instant::now());
        request.policy = Some(policy.clone());
        request.status = OpenAttemptStatus::Running;
        Ok(policy)
    }
    pub async fn finish<T, E: std::fmt::Display>(&self, result: &Result<T, E>) {
        self.0
            .record
            .complete(result.as_ref().err().map(ToString::to_string))
            .await;
    }
    pub async fn cancel_selection(&self) {
        self.0.record.cancel();
        self.0.record.complete(None).await;
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        if self.record.state().finished.is_some() {
            return;
        }
        let record = self.record.clone();
        if let Some(capture) = &record.state().capture {
            capture.runtime.request_cancel();
            capture.remote_cancellation.cancel();
        }
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                record
                    .complete(Some("Open request stopped before completion".into()))
                    .await;
            });
        } else {
            record.scheduler.cancel(record.ticket);
            record.scheduler.release(record.ticket);
        }
    }
}

pub fn register_open_request(state: &Workbench, id: String) -> CommandResult<OpenRequest> {
    state.open_requests.register(state, id)
}
pub(super) fn resolve_open_request(
    state: &Workbench,
    input: impl Into<OpenRequestInput>,
) -> CommandResult<OpenRequest> {
    match input.into() {
        OpenRequestInput::New(id) => register_open_request(state, id),
        OpenRequestInput::Registered(request) => {
            if state
                .open_requests
                .get(request.id())
                .is_some_and(|r| Arc::ptr_eq(&r, request.record()))
            {
                Ok(request)
            } else {
                Err("Open request belongs to another Window".into())
            }
        }
    }
}
pub async fn get_open_requests(
    state: &Workbench,
    ids: Vec<String>,
) -> CommandResult<Vec<OpenAttemptSnapshot>> {
    if ids.len() > MAX_WINDOW_PENDING_OPENS {
        return Err("Too many Open request ids in one snapshot".into());
    }
    for id in &ids {
        validate_open_request_id(id)?;
    }
    Ok(ids
        .iter()
        .filter_map(|id| state.open_requests.get(id).map(|r| r.snapshot()))
        .collect())
}
pub async fn cancel_open_request(
    state: &Workbench,
    id: String,
) -> CommandResult<OpenCancelOutcome> {
    validate_open_request_id(&id)?;
    Ok(state
        .open_requests
        .get(&id)
        .map_or(OpenCancelOutcome::NotRegistered, |r| r.cancel()))
}

/// Native pickers serialize independently from source readers.
pub struct OpenPickerPermit(Arc<std::sync::atomic::AtomicBool>);
impl Drop for OpenPickerPermit {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}
pub fn claim_open_picker(state: &Workbench) -> CommandResult<OpenPickerPermit> {
    state
        .open_requests
        .picker
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::AcqRel,
            std::sync::atomic::Ordering::Acquire,
        )
        .map_err(|_| "A source picker is already open in this Window".to_string())?;
    Ok(OpenPickerPermit(state.open_requests.picker.clone()))
}
pub fn new_open_request(state: &Workbench, id: Option<String>) -> CommandResult<OpenRequest> {
    register_open_request(
        state,
        id.unwrap_or_else(|| super::next_internal_open_request_id(state)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ProcessWorkbenchRuntime, begin_open_attempt, open_parquet_file_with_request,
        settle_open_result,
    };
    use std::path::PathBuf;
    use std::time::Duration;

    fn fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet")
    }
    #[tokio::test]
    async fn queued_real_file_has_no_capture_until_a_process_reader_drains() {
        let process = ProcessWorkbenchRuntime::default();
        let a = process.new_window_workbench();
        let b = process.new_window_workbench();
        let first = begin_open_attempt(&a, "held-a".to_owned(), a.open_budget_policy().await)
            .await
            .unwrap();
        let second = begin_open_attempt(&a, "held-b".to_owned(), a.open_budget_policy().await)
            .await
            .unwrap();
        let request = register_open_request(&b, "queued-c".into()).unwrap();
        let task = open_parquet_file_with_request(&b, fixture(), request.clone());
        tokio::pin!(task);
        assert!(
            tokio::time::timeout(Duration::from_millis(15), &mut task)
                .await
                .is_err()
        );
        let snapshot = request.record().snapshot();
        assert!(matches!(snapshot.status, OpenAttemptStatus::Queued));
        assert!(snapshot.progress.is_none());
        assert_eq!(snapshot.queue_position, Some(1));
        let worker = first.runtime.open_subject().await.unwrap();
        assert_eq!(
            cancel_open_request(&a, "held-a".into()).await.unwrap(),
            OpenCancelOutcome::Accepted
        );
        let drain = settle_open_result::<()>(&a, &first, Err("cancel".into()));
        tokio::pin!(drain);
        assert!(
            tokio::time::timeout(Duration::from_millis(15), &mut drain)
                .await
                .is_err()
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(15), &mut task)
                .await
                .is_err()
        );
        drop(worker);
        assert!(drain.await.is_err());
        let overview = tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap();
        assert!(b.sessions.read().await.contains_key(overview.session_id()));
        assert!(matches!(
            second.request.record().snapshot().status,
            OpenAttemptStatus::Running
        ));
        let _ = settle_open_result::<()>(&a, &second, Err("test cleanup".into())).await;
    }
    #[tokio::test]
    async fn queued_cancel_prevents_io_and_retry_has_its_own_identity() {
        let state = Workbench::default();
        let query = state
            .process_runtime
            .open_scheduler
            .query(state.open_window)
            .unwrap();
        let request = register_open_request(&state, "queued-cancel".into()).unwrap();
        let task = open_parquet_file_with_request(
            &state,
            PathBuf::from("/this-file-must-never-be-opened.parquet"),
            request.clone(),
        );
        tokio::pin!(task);
        assert!(
            tokio::time::timeout(Duration::from_millis(5), &mut task)
                .await
                .is_err()
        );
        assert_eq!(
            request.record().snapshot().wait_reason,
            Some(OpenWaitReason::Query)
        );
        request.record().cancel();
        assert!(
            task.await
                .err()
                .expect("canceled Open")
                .contains("canceled")
        );
        request.finish(&Err::<(), _>("canceled")).await;
        assert!(request.record().snapshot().progress.is_none());
        assert!(register_open_request(&state, "queued-cancel".into()).is_err());
        drop(query);
        assert!(
            open_parquet_file_with_request(&state, fixture(), "retry-fresh-id".to_owned())
                .await
                .is_ok()
        );
    }
    #[tokio::test]
    async fn dispatch_freezes_policy_after_waiting_and_does_not_spend_the_deadline_in_queue() {
        let state = Workbench::default();
        let query = state
            .process_runtime
            .open_scheduler
            .query(state.open_window)
            .unwrap();
        let request = register_open_request(&state, "policy-wait".into()).unwrap();
        let task = request.admit(&state);
        tokio::pin!(task);
        assert!(
            tokio::time::timeout(Duration::from_millis(15), &mut task)
                .await
                .is_err()
        );
        let mut policy = state.open_budget_policy().await;
        policy.common.deadline_millis = 120_000;
        state.replace_open_budget_policy(policy).await.unwrap();
        drop(query);
        assert_eq!(task.await.unwrap().common.deadline_millis, 120_000);
        let snapshot = request.record().snapshot();
        assert!(snapshot.waiting_millis >= 15);
        assert_eq!(snapshot.deadline_millis, Some(120_000));
        request.finish(&Ok::<(), String>(())).await;
    }
    #[tokio::test]
    async fn shutdown_only_cancels_the_owning_window_and_stale_handles_cannot_restart() {
        let process = ProcessWorkbenchRuntime::default();
        let a = Arc::new(process.new_window_workbench());
        let b = process.new_window_workbench();
        let request = register_open_request(&a, "close-me".into()).unwrap();
        let sibling = register_open_request(&b, "keep-me".into()).unwrap();
        let closing = {
            let a = a.clone();
            tokio::spawn(async move { a.shutdown_opens().await })
        };
        tokio::task::yield_now().await;
        assert!(request.admit(&a).await.is_err());
        request.finish(&Err::<(), _>("closed")).await;
        closing.await.unwrap();
        assert!(register_open_request(&a, "late".into()).is_err());
        assert!(sibling.admit(&b).await.is_ok());
        sibling.finish(&Ok::<(), String>(())).await;
    }
    #[tokio::test]
    async fn a_batch_omits_unknown_ids_without_failing_their_registered_peers() {
        // The frontend polls one batch per Window and retains a cancellation
        // intent for exactly the ids native does not know yet. Failing the
        // batch on one unknown id would stall queue text, elapsed and progress
        // for every other Opening Tab in that Window, and the monitor swallows
        // the rejection, so the stall would be silent.
        let state = Workbench::default();
        let first = register_open_request(&state, "batch-a".into()).unwrap();
        let second = register_open_request(&state, "batch-b".into()).unwrap();
        let ids = vec![
            "batch-a".to_owned(),
            "never-registered".to_owned(),
            "batch-b".to_owned(),
        ];
        let snapshots = get_open_requests(&state, ids).await.unwrap();
        assert_eq!(
            snapshots
                .iter()
                .map(|s| s.open_request_id.as_str())
                .collect::<Vec<_>>(),
            ["batch-a", "batch-b"]
        );
        // A malformed id is still a rejected batch: it cannot be a request this
        // Window ever made, so omitting it would hide a caller's mistake.
        assert!(
            get_open_requests(&state, vec!["not a valid id".into()])
                .await
                .is_err()
        );
        first.finish(&Err::<(), _>("done")).await;
        second.finish(&Err::<(), _>("done")).await;
    }

    #[tokio::test]
    async fn cancellation_reports_every_outcome_it_can_reach() {
        // The frontend keeps a pre-registration cancellation pending for its
        // exact id and must never read `NotRegistered` as a refusal, so all
        // four outcomes are contract rather than implementation detail.
        let state = Workbench::default();
        assert_eq!(
            cancel_open_request(&state, "never-registered".into())
                .await
                .unwrap(),
            OpenCancelOutcome::NotRegistered
        );
        let request = register_open_request(&state, "outcomes".into()).unwrap();
        assert_eq!(
            cancel_open_request(&state, "outcomes".into())
                .await
                .unwrap(),
            OpenCancelOutcome::Accepted
        );
        assert_eq!(
            cancel_open_request(&state, "outcomes".into())
                .await
                .unwrap(),
            OpenCancelOutcome::AlreadyRequested
        );
        request.finish(&Err::<(), _>("canceled")).await;
        assert_eq!(
            cancel_open_request(&state, "outcomes".into())
                .await
                .unwrap(),
            OpenCancelOutcome::TooLate
        );
    }

    #[tokio::test]
    async fn latest_source_grant_survives_closing_the_original_session() {
        let state = Workbench::default();
        let source = crate::open_parquet_file(&state, fixture()).await.unwrap();
        let prepared = crate::prepare_latest_local_open(&state, source.session_id())
            .await
            .unwrap();
        assert!(crate::close_inspection_session(&state, source.session_id()).await);
        let request = register_open_request(&state, "latest-after-close".into()).unwrap();
        let next = prepared.open(&state, request).await.unwrap();
        assert_ne!(source.session_id(), next.session_id());
    }
}
