// Format-neutral selected Worker host. Concrete format behavior remains in
// Worker adapters; this module owns only Window-scoped request/display state.

pub mod application_preferences;
pub mod application_settings;
#[allow(dead_code)]
pub mod connection_registry;
pub mod open_budget_config;
#[path = "selected_workspace.rs"]
pub mod workspace_root;

pub mod model {
    pub use prisena_model::{CommandResult, FileStamp, OpenBudgetPolicy};
}

pub use prisena_model::CommandResult;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use prisena_format_plugin_contract::grpc::valid_wire_id;
use prisena_format_plugin_contract::grpc_wire::{
    AckDisposition, JobReference, JobState, OwnerKind, OwnerReference, ResultDisposition,
    ResultReference, SubmissionDisposition, SubmissionSnapshot,
};
use prisena_format_plugin_contract::{
    MAX_OPERATION_PRIVATE_PAYLOAD_BYTES, OperationClassV1, OperationDeclarationV1,
    WorkerJobSettingsV1, validate_worker_job_settings_v1,
};
use prisena_format_plugin_host::{
    FrozenHostJobPolicy, HostJobRequest, HostJobResult, HostSubmission, PreparedHostJob,
    WorkerConnection, WorkerConnectionError,
};
use serde::{Deserialize, Serialize};

use crate::application_preferences::WorkerJobPolicyConstraint;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SelectedHostErrorCode {
    InvalidIdentity,
    InvalidCatalog,
    DuplicateWorker,
    DuplicateOperation,
    UnknownWorker,
    UnknownOperation,
    OwnerMismatch,
    InvalidAuthority,
    RequestConflict,
    ReferenceNotFound,
    InvalidState,
    PermissionDenied,
    PayloadTooLarge,
    CapacityExceeded,
    OperationInFlight,
    OperationCancelled,
    WorkerFailure,
    WorkerEpochFailed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectedHostError {
    pub code: SelectedHostErrorCode,
    pub subject: String,
}

impl SelectedHostError {
    pub(crate) fn new(code: SelectedHostErrorCode, subject: &str) -> Self {
        Self {
            code,
            subject: safe_subject(subject),
        }
    }
}

impl From<WorkerConnectionError> for SelectedHostError {
    fn from(error: WorkerConnectionError) -> Self {
        let (code, subject) = match error {
            WorkerConnectionError::InvalidConfiguration
            | WorkerConnectionError::InvalidRequest
            | WorkerConnectionError::HandshakeMismatch => {
                (SelectedHostErrorCode::InvalidIdentity, "worker-request")
            }
            WorkerConnectionError::Conflict => {
                (SelectedHostErrorCode::RequestConflict, "job-conflict")
            }
            WorkerConnectionError::NotFound => {
                (SelectedHostErrorCode::ReferenceNotFound, "worker-reference")
            }
            WorkerConnectionError::FailedPrecondition => {
                (SelectedHostErrorCode::InvalidState, "worker-state")
            }
            WorkerConnectionError::PermissionDenied => {
                (SelectedHostErrorCode::PermissionDenied, "worker-owner")
            }
            WorkerConnectionError::CapacityExceeded => {
                (SelectedHostErrorCode::CapacityExceeded, "worker-capacity")
            }
            WorkerConnectionError::ControlTimeout | WorkerConnectionError::TransferTimeout => {
                (SelectedHostErrorCode::OperationInFlight, "worker-deadline")
            }
            WorkerConnectionError::HandshakeTimeout
            | WorkerConnectionError::ProtocolFailure
            | WorkerConnectionError::WorkerLost => {
                (SelectedHostErrorCode::WorkerEpochFailed, "worker-epoch")
            }
        };
        Self::new(code, subject)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PrivateFormatPayload(Vec<u8>);

impl PrivateFormatPayload {
    pub fn new(bytes: Vec<u8>) -> Result<Self, SelectedHostError> {
        if bytes.len() > MAX_OPERATION_PRIVATE_PAYLOAD_BYTES as usize {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::PayloadTooLarge,
                "private-payload",
            ))
        } else {
            Ok(Self(bytes))
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FormatJobTarget {
    Opening { open_request_id: String },
    Session { session_id: String },
    Generation { generation_id: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormatJobSubmission {
    pub sequence: u64,
    pub disposition: SubmissionDisposition,
    pub job_id: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WorkbenchOwnershipSnapshot {
    pub prepared_submissions: usize,
    pub jobs: usize,
    pub sessions: usize,
    pub delivered_results: usize,
    pub closed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormatOperationDescriptor {
    pub worker_group_id: String,
    pub function_id: String,
    pub class: OperationClassV1,
}

#[derive(Clone)]
struct RoutedOperation {
    worker_group_id: String,
    declaration: OperationDeclarationV1,
    worker: Arc<WorkerConnection>,
}

fn same_worker_epoch(left: &RoutedOperation, right: &RoutedOperation) -> bool {
    left.worker_group_id == right.worker_group_id && Arc::ptr_eq(&left.worker, &right.worker)
}

struct WorkerRegistryState {
    workers: BTreeMap<String, Arc<WorkerConnection>>,
    operations: BTreeMap<String, RoutedOperation>,
    policy_revision: u64,
    policy_settings: WorkerJobSettingsV1,
    applied_policy_revision: Option<u64>,
    policy_constraint: Option<WorkerJobPolicyConstraint>,
}

impl Default for WorkerRegistryState {
    fn default() -> Self {
        Self {
            workers: BTreeMap::new(),
            operations: BTreeMap::new(),
            policy_revision: 0,
            policy_settings: WorkerJobSettingsV1::default(),
            applied_policy_revision: None,
            policy_constraint: Some(WorkerJobPolicyConstraint::WorkerUnavailable),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorkerPolicyStatus {
    pub committed_revision: u64,
    pub applied_revision: Option<u64>,
    pub constraint: Option<WorkerJobPolicyConstraint>,
}

#[derive(Default)]
pub struct FormatWorkerRegistry {
    state: Mutex<WorkerRegistryState>,
}

impl FormatWorkerRegistry {
    pub fn register_connection(
        &self,
        worker_group_id: String,
        worker: Arc<WorkerConnection>,
    ) -> Result<(), SelectedHostError> {
        if !valid_id(&worker_group_id) || !worker.is_live() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "worker-group",
            ));
        }
        let declarations = worker.operation_declarations().cloned().collect::<Vec<_>>();
        if declarations.is_empty() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidCatalog,
                "worker-catalog",
            ));
        }
        let mut state = lock(&self.state)?;
        if let Some(existing) = state.workers.get(&worker_group_id) {
            if Arc::ptr_eq(existing, &worker) {
                return Ok(());
            }
            if existing.is_live() {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::DuplicateWorker,
                    "worker-group",
                ));
            }
            state.workers.remove(&worker_group_id);
            state
                .operations
                .retain(|_, route| route.worker_group_id != worker_group_id);
        }
        if declarations
            .iter()
            .any(|declaration| state.operations.contains_key(&declaration.operation_key))
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::DuplicateOperation,
                "operation",
            ));
        }
        let existing_workers_are_current = state.workers.is_empty()
            || state.applied_policy_revision == Some(state.policy_revision);
        worker
            .apply_worker_job_settings(state.policy_revision, state.policy_settings)
            .map_err(SelectedHostError::from)?;
        for declaration in declarations {
            state.operations.insert(
                declaration.operation_key.clone(),
                RoutedOperation {
                    worker_group_id: worker_group_id.clone(),
                    declaration,
                    worker: Arc::clone(&worker),
                },
            );
        }
        state.workers.insert(worker_group_id, worker);
        if existing_workers_are_current {
            state.applied_policy_revision = Some(state.policy_revision);
            state.policy_constraint = None;
        }
        Ok(())
    }

    pub fn apply_worker_job_settings(
        &self,
        document_revision: u64,
        settings: WorkerJobSettingsV1,
    ) -> Result<(), SelectedHostError> {
        validate_worker_job_settings_v1(&settings).map_err(|_| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidCatalog, "worker-job-policy")
        })?;
        let workers = {
            let mut state = lock(&self.state)?;
            if document_revision < state.policy_revision
                || document_revision == state.policy_revision && settings != state.policy_settings
            {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::RequestConflict,
                    "worker-job-policy-revision",
                ));
            }
            state.policy_revision = document_revision;
            state.policy_settings = settings;
            if state.workers.is_empty() {
                state.applied_policy_revision = None;
                state.policy_constraint = Some(WorkerJobPolicyConstraint::WorkerUnavailable);
                return Ok(());
            }
            state.policy_constraint = Some(WorkerJobPolicyConstraint::AcknowledgementPending);
            state.workers.values().cloned().collect::<Vec<_>>()
        };
        for worker in workers {
            if let Err(error) = worker.apply_worker_job_settings(document_revision, settings) {
                if let Ok(mut state) = self.state.lock()
                    && state.policy_revision == document_revision
                    && state.policy_settings == settings
                {
                    state.policy_constraint = Some(match error {
                        WorkerConnectionError::ControlTimeout => {
                            WorkerJobPolicyConstraint::AcknowledgementTimedOut
                        }
                        WorkerConnectionError::WorkerLost => {
                            WorkerJobPolicyConstraint::WorkerUnavailable
                        }
                        WorkerConnectionError::Conflict
                        | WorkerConnectionError::InvalidRequest
                        | WorkerConnectionError::FailedPrecondition
                        | WorkerConnectionError::CapacityExceeded => {
                            WorkerJobPolicyConstraint::PolicyRejected
                        }
                        _ => WorkerJobPolicyConstraint::WorkerProtocolFailed,
                    });
                }
                return Err(error.into());
            }
        }
        let mut state = lock(&self.state)?;
        if state.policy_revision == document_revision && state.policy_settings == settings {
            state.applied_policy_revision = Some(document_revision);
            state.policy_constraint = None;
        }
        Ok(())
    }

    pub fn worker_policy_status(&self) -> Result<WorkerPolicyStatus, SelectedHostError> {
        let state = lock(&self.state)?;
        Ok(WorkerPolicyStatus {
            committed_revision: state.policy_revision,
            applied_revision: state.applied_policy_revision,
            constraint: state.policy_constraint,
        })
    }

    pub fn operation_descriptor(&self, operation_key: &str) -> Option<FormatOperationDescriptor> {
        let state = self.state.lock().ok()?;
        let route = state.operations.get(operation_key)?;
        Some(FormatOperationDescriptor {
            worker_group_id: route.worker_group_id.clone(),
            function_id: route.declaration.function_id.clone(),
            class: route.declaration.class,
        })
    }

    fn route(&self, operation_key: &str) -> Result<RoutedOperation, SelectedHostError> {
        let state = lock(&self.state)?;
        if state.applied_policy_revision != Some(state.policy_revision) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "worker-job-policy-pending",
            ));
        }
        let route = state
            .operations
            .get(operation_key)
            .cloned()
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::UnknownOperation, "operation")
            })?;
        if route.worker.is_live() {
            Ok(route)
        } else {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerEpochFailed,
                "worker",
            ))
        }
    }
}

#[derive(Default)]
struct ProcessState {
    windows: BTreeSet<String>,
    closed: bool,
}

pub struct ProcessWorkbenchRuntime {
    workers: Arc<FormatWorkerRegistry>,
    state: Mutex<ProcessState>,
}

impl Default for ProcessWorkbenchRuntime {
    fn default() -> Self {
        Self::new(Arc::new(FormatWorkerRegistry::default()))
    }
}

impl ProcessWorkbenchRuntime {
    pub fn new(workers: Arc<FormatWorkerRegistry>) -> Self {
        Self {
            workers,
            state: Mutex::new(ProcessState::default()),
        }
    }

    pub fn worker_registry(&self) -> &Arc<FormatWorkerRegistry> {
        &self.workers
    }

    pub fn create_workbench(
        self: &Arc<Self>,
        window_id: &str,
    ) -> Result<Workbench, SelectedHostError> {
        if !valid_id(window_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "window",
            ));
        }
        let mut state = lock(&self.state)?;
        if state.closed || !state.windows.insert(window_id.into()) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "window",
            ));
        }
        Ok(Workbench {
            window_id: window_id.into(),
            process: Arc::clone(self),
            workspace: workspace_root::SelectedWorkspaceRegistry::default(),
            state: Mutex::new(WorkbenchState::default()),
            closed: AtomicBool::new(false),
            shutdown_started: AtomicBool::new(false),
        })
    }

    pub fn shutdown(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.closed = true;
            state.windows.clear();
        }
    }

    fn release_window(&self, window_id: &str) {
        if let Ok(mut state) = self.state.lock() {
            state.windows.remove(window_id);
        }
    }
}

#[derive(Clone)]
struct PreparedRecord {
    route: RoutedOperation,
    prepared: PreparedHostJob,
    session_id: Option<String>,
}

#[derive(Clone)]
struct JobRecord {
    route: RoutedOperation,
    submission_sequence: u64,
    retirable: bool,
    fetched_result: Option<HostJobResult>,
    result_validated: bool,
    session_id: Option<String>,
}

struct DeliveredResult {
    route: RoutedOperation,
    result: HostJobResult,
    session_id: Option<String>,
}

#[derive(Clone)]
struct SessionRecord {
    route: RoutedOperation,
    opening_job_id: String,
    claimed: bool,
}

#[derive(Default)]
struct WorkbenchState {
    prepared: BTreeMap<u64, PreparedRecord>,
    jobs: BTreeMap<String, JobRecord>,
    sessions: BTreeMap<String, SessionRecord>,
    delivered_results: BTreeMap<String, DeliveredResult>,
    retirement_watermarks: Vec<(Arc<WorkerConnection>, u64)>,
}

pub struct Workbench {
    window_id: String,
    process: Arc<ProcessWorkbenchRuntime>,
    workspace: workspace_root::SelectedWorkspaceRegistry,
    state: Mutex<WorkbenchState>,
    closed: AtomicBool,
    shutdown_started: AtomicBool,
}

impl Workbench {
    pub fn window_id(&self) -> &str {
        &self.window_id
    }

    pub fn workspace(&self) -> &workspace_root::SelectedWorkspaceRegistry {
        &self.workspace
    }

    pub fn process_worker_registry(&self) -> &Arc<FormatWorkerRegistry> {
        self.process.worker_registry()
    }

    pub fn ownership_snapshot(&self) -> WorkbenchOwnershipSnapshot {
        let Ok(state) = self.state.lock() else {
            return WorkbenchOwnershipSnapshot::default();
        };
        WorkbenchOwnershipSnapshot {
            prepared_submissions: state.prepared.len(),
            jobs: state.jobs.len(),
            sessions: state.sessions.len(),
            delivered_results: state.delivered_results.len(),
            closed: self.closed.load(Ordering::Acquire),
        }
    }

    pub fn prepare_job(
        &self,
        operation_key: &str,
        target: &FormatJobTarget,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<u64, SelectedHostError> {
        self.ensure_open()?;
        let route = self.process.workers.route(operation_key)?;
        if let FormatJobTarget::Session { session_id } = target {
            let session = lock(&self.state)?
                .sessions
                .get(session_id)
                .cloned()
                .ok_or_else(|| {
                    SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session")
                })?;
            if !session.claimed || !same_worker_epoch(&session.route, &route) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "session-worker",
                ));
            }
        }
        let (owner, session_id) = owner_for_target(&self.window_id, target)?;
        let prepared = route.worker.prepare_job_with_policy(
            HostJobRequest {
                operation_key: operation_key.into(),
                owner: owner.clone(),
                session_id: session_id.clone(),
                private_request: private_payload.into_bytes(),
                source_binding: None,
                connection_revision: None,
            },
            policy,
        )?;
        let sequence = prepared.submission().sequence;
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire) {
            drop(state);
            let worker = Arc::clone(&route.worker);
            let submission = prepared.submission().clone();
            std::thread::spawn(move || {
                let _ = worker.cancel_job(Some(submission), None);
            });
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        if state
            .prepared
            .insert(
                sequence,
                PreparedRecord {
                    route,
                    prepared,
                    session_id,
                },
            )
            .is_some()
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::CapacityExceeded,
                "submission",
            ));
        }
        Ok(sequence)
    }

    pub fn submit_prepared(&self, sequence: u64) -> Result<FormatJobSubmission, SelectedHostError> {
        self.ensure_open()?;
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        let record = state.prepared.get(&sequence).cloned().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "submission")
        })?;
        let submitted = match record.route.worker.submit_prepared(&record.prepared) {
            Ok(submitted) => submitted,
            Err(error) => {
                if error != WorkerConnectionError::ControlTimeout {
                    state.prepared.remove(&sequence);
                }
                return Err(error.into());
            }
        };
        Self::record_submission(&mut state, &record, submitted)
    }

    pub fn submit_job(
        &self,
        operation_key: &str,
        target: &FormatJobTarget,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<FormatJobSubmission, SelectedHostError> {
        let sequence = self.prepare_job(operation_key, target, private_payload, policy)?;
        self.submit_prepared(sequence)
    }

    pub fn lookup_submission(
        &self,
        sequence: u64,
    ) -> Result<SubmissionSnapshot, SelectedHostError> {
        self.ensure_open()?;
        let record = lock(&self.state)?
            .prepared
            .get(&sequence)
            .cloned()
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "submission")
            })?;
        let snapshot = record
            .route
            .worker
            .lookup_submission(&record.prepared)
            .map_err(SelectedHostError::from)?;
        if let Some(job_id) = snapshot.job.as_ref().and_then(|job| job.job_id.clone()) {
            let retirable = snapshot_is_retirable(&snapshot);
            let mut state = lock(&self.state)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "window-closed",
                ));
            }
            state.jobs.entry(job_id).or_insert(JobRecord {
                route: record.route,
                submission_sequence: sequence,
                retirable,
                fetched_result: None,
                result_validated: false,
                session_id: record.session_id,
            });
        }
        Ok(snapshot)
    }

    pub fn poll_job(&self, job_id: &str) -> Result<Option<SubmissionSnapshot>, SelectedHostError> {
        self.ensure_open()?;
        let record = lock(&self.state)?.jobs.get(job_id).cloned();
        let Some(record) = record else {
            return Ok(None);
        };
        let mut reply = record.route.worker.poll_jobs(vec![JobReference {
            job_id: Some(job_id.into()),
        }])?;
        let snapshot = reply.jobs.pop();
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        if snapshot.as_ref().is_some_and(snapshot_is_retirable)
            && let Some(job) = state.jobs.get_mut(job_id)
        {
            job.retirable = true;
        }
        Ok(snapshot)
    }

    pub fn cancel_job(&self, job_id: &str) -> Result<AckDisposition, SelectedHostError> {
        let record = lock(&self.state)?
            .jobs
            .get(job_id)
            .cloned()
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?;
        record
            .route
            .worker
            .cancel_job(
                None,
                Some(JobReference {
                    job_id: Some(job_id.into()),
                }),
            )
            .map_err(Into::into)
    }

    pub fn cancel_submission(&self, sequence: u64) -> Result<AckDisposition, SelectedHostError> {
        let record = lock(&self.state)?
            .prepared
            .get(&sequence)
            .cloned()
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "submission")
            })?;
        record
            .route
            .worker
            .cancel_job(Some(record.prepared.submission().clone()), None)
            .map_err(Into::into)
    }

    pub fn retire_submissions(
        &self,
        contiguous_through: u64,
    ) -> Result<AckDisposition, SelectedHostError> {
        let record = lock(&self.state)?
            .prepared
            .get(&contiguous_through)
            .cloned()
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "submission")
            })?;
        let disposition = record.route.worker.retire_submissions(contiguous_through)?;
        if disposition == AckDisposition::Retired {
            let mut state = lock(&self.state)?;
            if let Some((_, watermark)) = state
                .retirement_watermarks
                .iter_mut()
                .find(|(worker, _)| Arc::ptr_eq(worker, &record.route.worker))
            {
                *watermark = (*watermark).max(contiguous_through);
            } else {
                state
                    .retirement_watermarks
                    .push((Arc::clone(&record.route.worker), contiguous_through));
            }
            state.prepared.retain(|sequence, value| {
                *sequence > contiguous_through || !same_worker_epoch(&value.route, &record.route)
            });
            state.jobs.retain(|_, job| {
                !same_worker_epoch(&job.route, &record.route)
                    || job.submission_sequence > contiguous_through
                    || !job.retirable
            });
        }
        Ok(disposition)
    }

    pub fn fetch_result(&self, job_id: &str) -> Result<Option<HostJobResult>, SelectedHostError> {
        self.ensure_open()?;
        if let Some(result) = lock(&self.state)?
            .delivered_results
            .get(job_id)
            .map(|delivered| delivered.result.clone())
        {
            return Ok(Some(result));
        }
        if let Some(result) = lock(&self.state)?
            .jobs
            .get(job_id)
            .and_then(|job| job.fetched_result.clone())
        {
            return Ok(Some(result));
        }
        let Some(snapshot) = self.poll_job(job_id)? else {
            return Ok(None);
        };
        let Some(reference) = snapshot.result else {
            return Ok(None);
        };
        let record = lock(&self.state)?
            .jobs
            .get(job_id)
            .cloned()
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?;
        let published_session_id = reference
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.clone());
        match (record.route.declaration.class, published_session_id) {
            (OperationClassV1::Open, Some(session_id)) if valid_id(&session_id) => {
                let mut state = lock(&self.state)?;
                if self.closed.load(Ordering::Acquire) {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::InvalidState,
                        "window-closed",
                    ));
                }
                match state.sessions.get(&session_id) {
                    Some(session)
                        if session.opening_job_id == job_id
                            && same_worker_epoch(&session.route, &record.route) => {}
                    Some(_) => {
                        return Err(SelectedHostError::new(
                            SelectedHostErrorCode::OwnerMismatch,
                            "published-session",
                        ));
                    }
                    None => {
                        state.sessions.insert(
                            session_id,
                            SessionRecord {
                                route: record.route.clone(),
                                opening_job_id: job_id.into(),
                                claimed: false,
                            },
                        );
                    }
                }
            }
            (OperationClassV1::Open, None) | (_, Some(_)) => {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidIdentity,
                    "published-session",
                ));
            }
            _ => {}
        }
        let result = record
            .route
            .worker
            .fetch_result(reference)
            .map_err(SelectedHostError::from)?;
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        if let Some(job) = state.jobs.get_mut(job_id) {
            job.fetched_result = Some(result.clone());
            job.result_validated = false;
        }
        Ok(Some(result))
    }

    pub fn validate_fetched_result(&self, job_id: &str) -> Result<(), SelectedHostError> {
        let mut state = lock(&self.state)?;
        let job = state
            .jobs
            .get_mut(job_id)
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?;
        if job.fetched_result.is_none() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "result-not-fetched",
            ));
        }
        job.result_validated = true;
        Ok(())
    }

    pub fn acknowledge_result(
        &self,
        job_id: &str,
        reference: ResultReference,
    ) -> Result<AckDisposition, SelectedHostError> {
        self.ensure_open()?;
        let record = lock(&self.state)?
            .jobs
            .get(job_id)
            .cloned()
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?;
        if !record.result_validated
            || record
                .fetched_result
                .as_ref()
                .is_none_or(|result| result.reference != reference)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "result-not-validated",
            ));
        }
        let published_session_id = reference
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.clone());
        let delivered_result = record
            .fetched_result
            .clone()
            .expect("validated result retains fetched bytes");
        let delivered_session_id = record
            .session_id
            .clone()
            .or_else(|| published_session_id.clone());
        let disposition = record.route.worker.acknowledge_result(reference)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        if let Some(session_id) = published_session_id {
            let mut state = lock(&self.state)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "window-closed",
                ));
            }
            if matches!(
                disposition,
                AckDisposition::Claimed | AckDisposition::AlreadyApplied
            ) {
                let session = state.sessions.get_mut(&session_id).ok_or_else(|| {
                    SelectedHostError::new(
                        SelectedHostErrorCode::OwnerMismatch,
                        "published-session",
                    )
                })?;
                if session.opening_job_id != job_id
                    || !same_worker_epoch(&session.route, &record.route)
                {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::OwnerMismatch,
                        "published-session",
                    ));
                }
                session.claimed = true;
            } else if disposition == AckDisposition::Unavailable
                && state.sessions.get(&session_id).is_some_and(|session| {
                    !session.claimed
                        && session.opening_job_id == job_id
                        && same_worker_epoch(&session.route, &record.route)
                })
            {
                state.sessions.remove(&session_id);
            }
        }
        if matches!(
            disposition,
            AckDisposition::Claimed | AckDisposition::AlreadyApplied
        ) {
            let mut state = lock(&self.state)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "window-closed",
                ));
            }
            state.delivered_results.insert(
                job_id.into(),
                DeliveredResult {
                    route: record.route.clone(),
                    result: delivered_result,
                    session_id: delivered_session_id,
                },
            );
        }
        if matches!(
            disposition,
            AckDisposition::Discarded | AckDisposition::Unavailable
        ) {
            let mut state = lock(&self.state)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "window-closed",
                ));
            }
            if let Some(job) = state.jobs.get_mut(job_id) {
                job.fetched_result = None;
                job.result_validated = false;
            }
        }
        self.mark_job_retirable(job_id)?;
        Ok(disposition)
    }

    pub fn discard_result(
        &self,
        job_id: &str,
        reference: ResultReference,
    ) -> Result<AckDisposition, SelectedHostError> {
        self.ensure_open()?;
        let record = lock(&self.state)?
            .jobs
            .get(job_id)
            .cloned()
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?;
        let published_session_id = reference
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.clone());
        let disposition = record.route.worker.discard_result(reference)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        if let Some(session_id) = published_session_id {
            let mut state = lock(&self.state)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "window-closed",
                ));
            }
            if matches!(
                disposition,
                AckDisposition::Discarded
                    | AckDisposition::Unavailable
                    | AckDisposition::AlreadyApplied
            ) && state.sessions.get(&session_id).is_some_and(|session| {
                !session.claimed
                    && session.opening_job_id == job_id
                    && same_worker_epoch(&session.route, &record.route)
            }) {
                state.sessions.remove(&session_id);
            }
        }
        if matches!(
            disposition,
            AckDisposition::Discarded | AckDisposition::Unavailable
        ) {
            let mut state = lock(&self.state)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "window-closed",
                ));
            }
            if let Some(job) = state.jobs.get_mut(job_id) {
                job.fetched_result = None;
                job.result_validated = false;
            }
        }
        self.mark_job_retirable(job_id)?;
        Ok(disposition)
    }

    pub fn project_retained(
        &self,
        operation_key: &str,
        session_id: &str,
        private_payload: PrivateFormatPayload,
    ) -> Result<PrivateFormatPayload, SelectedHostError> {
        self.ensure_open()?;
        let route = self.process.workers.route(operation_key)?;
        let state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        let session = state.sessions.get(session_id).cloned().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session")
        })?;
        if !session.claimed || !same_worker_epoch(&session.route, &route) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "session-worker",
            ));
        }
        let bytes = route.worker.project_retained(
            operation_key,
            session_id.into(),
            private_payload.into_bytes(),
        )?;
        drop(state);
        PrivateFormatPayload::new(bytes)
    }

    pub fn release_session(&self, session_id: &str) -> Result<bool, SelectedHostError> {
        let session = {
            let mut state = lock(&self.state)?;
            let session = state.sessions.remove(session_id);
            state
                .delivered_results
                .retain(|_, result| result.session_id.as_deref() != Some(session_id));
            session
        };
        let Some(session) = session else {
            return Ok(false);
        };
        let owner = OwnerReference {
            kind: OwnerKind::Session as i32,
            window_id: Some(self.window_id.clone()),
            owner_id: Some(session_id.into()),
        };
        let worker = Arc::clone(&session.route.worker);
        let session_id = session_id.to_owned();
        std::thread::spawn(move || {
            release_session_until_resolved(worker, owner, session_id);
        });
        Ok(true)
    }

    pub fn shutdown(&self) -> Result<(), SelectedHostError> {
        self.fence();
        if self.shutdown_started.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let workers = {
            let state = lock(&self.state)?;
            state
                .jobs
                .values()
                .map(|record| record.route.clone())
                .chain(state.prepared.values().map(|record| record.route.clone()))
                .chain(state.sessions.values().map(|record| record.route.clone()))
                .chain(
                    state
                        .delivered_results
                        .values()
                        .map(|record| record.route.clone()),
                )
                .collect::<Vec<_>>()
        };
        let mut released = Vec::<Arc<WorkerConnection>>::new();
        for route in workers {
            if !released
                .iter()
                .any(|worker| Arc::ptr_eq(worker, &route.worker))
            {
                released.push(Arc::clone(&route.worker));
                let worker = Arc::clone(&route.worker);
                let owner = OwnerReference {
                    kind: OwnerKind::Process as i32,
                    window_id: Some(self.window_id.clone()),
                    owner_id: Some(self.window_id.clone()),
                };
                std::thread::spawn(move || release_owner_until_resolved(worker, owner));
            }
        }
        if let Ok(mut state) = self.state.lock() {
            state.prepared.clear();
            state.jobs.clear();
            state.sessions.clear();
            state.delivered_results.clear();
        }
        self.process.release_window(&self.window_id);
        Ok(())
    }

    pub fn fence(&self) {
        let _state = self.state.lock().ok();
        self.closed.store(true, Ordering::Release);
    }

    fn record_submission(
        state: &mut WorkbenchState,
        record: &PreparedRecord,
        submitted: HostSubmission,
    ) -> Result<FormatJobSubmission, SelectedHostError> {
        let job_id = submitted.job.as_ref().and_then(|job| job.job_id.clone());
        if let Some(job_id) = &job_id {
            state.jobs.insert(
                job_id.clone(),
                JobRecord {
                    route: record.route.clone(),
                    submission_sequence: submitted.submission.sequence,
                    retirable: false,
                    fetched_result: None,
                    result_validated: false,
                    session_id: record.session_id.clone(),
                },
            );
        }
        Ok(FormatJobSubmission {
            sequence: submitted.submission.sequence,
            disposition: submitted.disposition,
            job_id,
        })
    }

    fn mark_job_retirable(&self, job_id: &str) -> Result<(), SelectedHostError> {
        let mut state = lock(&self.state)?;
        let Some(job) = state.jobs.get_mut(job_id) else {
            return Ok(());
        };
        job.retirable = true;
        let worker = Arc::clone(&job.route.worker);
        let sequence = job.submission_sequence;
        let retired = state
            .retirement_watermarks
            .iter()
            .find(|(candidate, _)| Arc::ptr_eq(candidate, &worker))
            .is_some_and(|(_, watermark)| sequence <= *watermark);
        if retired {
            state.jobs.remove(job_id);
        }
        Ok(())
    }

    fn ensure_open(&self) -> Result<(), SelectedHostError> {
        if self.closed.load(Ordering::Acquire) {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "window",
            ))
        } else {
            Ok(())
        }
    }
}

impl Drop for Workbench {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

fn snapshot_is_retirable(snapshot: &SubmissionSnapshot) -> bool {
    JobState::try_from(snapshot.state)
        .ok()
        .is_some_and(|state| {
            matches!(
                state,
                JobState::Succeeded | JobState::Failed | JobState::Canceled
            )
        })
        && ResultDisposition::try_from(snapshot.result_disposition)
            .ok()
            .is_none_or(|disposition| disposition != ResultDisposition::Available)
}

fn release_session_until_resolved(
    worker: Arc<WorkerConnection>,
    owner: OwnerReference,
    session_id: String,
) {
    while worker.is_live() {
        match worker.release_session(owner.clone(), session_id.clone()) {
            Ok(_) | Err(WorkerConnectionError::WorkerLost) => return,
            Err(WorkerConnectionError::ControlTimeout) => continue,
            Err(_) => return,
        }
    }
}

fn release_owner_until_resolved(worker: Arc<WorkerConnection>, owner: OwnerReference) {
    while worker.is_live() {
        match worker.release_owner(owner.clone()) {
            Ok(_) | Err(WorkerConnectionError::WorkerLost) => return,
            Err(WorkerConnectionError::ControlTimeout) => continue,
            Err(_) => return,
        }
    }
}

fn owner_for_target(
    window_id: &str,
    target: &FormatJobTarget,
) -> Result<(OwnerReference, Option<String>), SelectedHostError> {
    let (kind, owner_id, session_id) = match target {
        FormatJobTarget::Opening { open_request_id } => {
            (OwnerKind::Open, open_request_id.clone(), None)
        }
        FormatJobTarget::Session { session_id } => (
            OwnerKind::Session,
            session_id.clone(),
            Some(session_id.clone()),
        ),
        FormatJobTarget::Generation { generation_id } => {
            (OwnerKind::Generation, generation_id.clone(), None)
        }
    };
    if !valid_id(&owner_id) {
        return Err(SelectedHostError::new(
            SelectedHostErrorCode::InvalidIdentity,
            "owner",
        ));
    }
    Ok((
        OwnerReference {
            kind: kind as i32,
            window_id: Some(window_id.into()),
            owner_id: Some(owner_id),
        },
        session_id,
    ))
}

fn lock<T>(value: &Mutex<T>) -> Result<MutexGuard<'_, T>, SelectedHostError> {
    value
        .lock()
        .map_err(|_| SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "host-state"))
}

fn valid_id(value: &str) -> bool {
    valid_wire_id(value, 96)
}

fn safe_subject(value: &str) -> String {
    if valid_id(value) {
        value.into()
    } else {
        "selected-host".into()
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;
    use std::thread::JoinHandle;

    use prisena_format_plugin_contract::{
        ArtifactIdentity, PlatformIdentity, Sha256Digest, WorkerOpenReadPolicyV1,
        lifecycle_test_operation_catalog_v1, managed_operation_protocol_policy_v1,
    };
    use prisena_format_plugin_host::WorkerConnectionConfig;
    use prisena_format_worker_runtime::{
        GrpcRuntimeError, GrpcWorkerRuntime, GrpcWorkerRuntimeConfig,
    };

    use super::*;

    #[test]
    fn private_payload_and_job_target_are_closed_and_bounded() {
        assert!(PrivateFormatPayload::new(vec![0; 1024]).is_ok());
        assert!(
            PrivateFormatPayload::new(vec![0; MAX_OPERATION_PRIVATE_PAYLOAD_BYTES as usize + 1])
                .is_err()
        );
        let target: FormatJobTarget = serde_json::from_value(serde_json::json!({
            "kind": "session",
            "sessionId": "session-1"
        }))
        .unwrap();
        assert!(matches!(target, FormatJobTarget::Session { .. }));
        assert!(
            serde_json::from_value::<FormatJobTarget>(serde_json::json!({
                "kind": "session",
                "sessionId": "session-1",
                "path": "/tmp/forbidden"
            }))
            .is_err()
        );
    }

    #[test]
    fn worker_failures_keep_actionable_state_and_owner_categories() {
        let conflict = SelectedHostError::from(WorkerConnectionError::Conflict);
        assert_eq!(conflict.code, SelectedHostErrorCode::RequestConflict);
        assert_eq!(conflict.subject, "job-conflict");
        let missing = SelectedHostError::from(WorkerConnectionError::NotFound);
        assert_eq!(missing.code, SelectedHostErrorCode::ReferenceNotFound);
        assert_eq!(missing.subject, "worker-reference");
        let denied = SelectedHostError::from(WorkerConnectionError::PermissionDenied);
        assert_eq!(denied.code, SelectedHostErrorCode::PermissionDenied);
        assert_eq!(denied.subject, "worker-owner");
    }

    #[test]
    fn each_window_is_unique_and_shutdown_releases_its_registration() {
        let process = Arc::new(ProcessWorkbenchRuntime::default());
        let first = process.create_workbench("window-1").unwrap();
        assert!(process.create_workbench("window-1").is_err());
        first.fence();
        assert!(first.ownership_snapshot().closed);
        first.shutdown().unwrap();
        assert!(process.create_workbench("window-1").is_ok());
    }

    #[test]
    fn lazy_policy_state_rejects_changed_values_at_one_document_revision() {
        let registry = FormatWorkerRegistry::default();
        let settings = WorkerJobSettingsV1 {
            queued_jobs: 32,
            queued_jobs_per_window: 16,
            ..WorkerJobSettingsV1::default()
        };
        registry.apply_worker_job_settings(7, settings).unwrap();
        assert_eq!(
            registry.worker_policy_status().unwrap(),
            WorkerPolicyStatus {
                committed_revision: 7,
                applied_revision: None,
                constraint: Some(WorkerJobPolicyConstraint::WorkerUnavailable),
            }
        );

        let error = registry
            .apply_worker_job_settings(
                7,
                WorkerJobSettingsV1 {
                    queued_jobs: 48,
                    queued_jobs_per_window: 16,
                    ..settings
                },
            )
            .unwrap_err();
        assert_eq!(error.code, SelectedHostErrorCode::RequestConflict);
        assert_eq!(
            registry.worker_policy_status().unwrap().committed_revision,
            7
        );
    }

    #[test]
    fn claimed_session_rejects_replacement_epoch_even_when_private_id_is_reused() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (old_worker, old_runtime) = connected_worker("worker-epoch-old", 1);
        registry
            .register_connection("test.parquet.worker".into(), Arc::clone(&old_worker))
            .unwrap();
        let old_route = registry.route("lifecycle.open").unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-epoch-test").unwrap();
        lock(&workbench.state).unwrap().sessions.insert(
            "session-reused".into(),
            SessionRecord {
                route: old_route,
                opening_job_id: "opening-job-old".into(),
                claimed: true,
            },
        );

        old_worker.abort();
        let (new_worker, new_runtime) = connected_worker("worker-epoch-new", 2);
        registry
            .register_connection("test.parquet.worker".into(), Arc::clone(&new_worker))
            .unwrap();

        let policy = FrozenHostJobPolicy::new(
            0,
            WorkerJobSettingsV1::default(),
            WorkerOpenReadPolicyV1::default(),
        )
        .unwrap();
        let query = workbench
            .prepare_job(
                "lifecycle.query",
                &FormatJobTarget::Session {
                    session_id: "session-reused".into(),
                },
                PrivateFormatPayload::new(Vec::new()).unwrap(),
                policy,
            )
            .unwrap_err();
        assert_eq!(query.code, SelectedHostErrorCode::OwnerMismatch);
        assert_eq!(query.subject, "session-worker");

        let projection = workbench
            .project_retained(
                "lifecycle.project",
                "session-reused",
                PrivateFormatPayload::new(Vec::new()).unwrap(),
            )
            .unwrap_err();
        assert_eq!(projection.code, SelectedHostErrorCode::OwnerMismatch);
        assert_eq!(projection.subject, "session-worker");

        workbench.fence();
        let _ = workbench.shutdown();
        let _ = new_worker.shutdown();
        let _ = old_runtime.join();
        let _ = new_runtime.join();
    }

    fn connected_worker(
        process_epoch: &str,
        connection_epoch: u64,
    ) -> (
        Arc<WorkerConnection>,
        JoinHandle<Result<(), GrpcRuntimeError>>,
    ) {
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let operation_catalog = lifecycle_test_operation_catalog_v1(&platform);
        let artifact = ArtifactIdentity {
            manifest_sha256: Sha256Digest("a".repeat(64)),
            content_sha256: Sha256Digest("b".repeat(64)),
        };
        let launch_nonce = "c".repeat(64);
        let (host_control, worker_control) = UnixStream::pair().unwrap();
        let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
        let runtime = GrpcWorkerRuntime::new(
            worker_control,
            worker_bulk,
            GrpcWorkerRuntimeConfig {
                operation_contract: operation_catalog.operation_contract.clone(),
                operation_catalog: operation_catalog.clone(),
                artifact: artifact.clone(),
                launch_nonce: launch_nonce.clone(),
                process_epoch: process_epoch.into(),
                connection_epoch,
                submit_reply_delay: None,
                cancel_reply_delay: None,
            },
        )
        .unwrap();
        let runtime = std::thread::spawn(move || runtime.run());
        let worker = WorkerConnection::connect(
            host_control,
            host_bulk,
            WorkerConnectionConfig {
                operation_contract: operation_catalog.operation_contract.clone(),
                operation_catalog,
                artifact,
                launch_nonce,
                process_epoch: process_epoch.into(),
                connection_epoch,
                selected_function_ids: BTreeSet::from(["parquet.recognize".into()]),
                policy: managed_operation_protocol_policy_v1(),
            },
        )
        .unwrap();
        (Arc::new(worker), runtime)
    }
}
