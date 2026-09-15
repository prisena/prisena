// Format-neutral Selected Worker Cohort implementation. Concrete format
// adapters are intentionally absent from this compilation unit.

pub mod application_preferences;
pub mod application_settings;
#[allow(dead_code)] // Remote lease material is consumed as format cutovers add source ports.
pub mod connection_registry;
pub mod open_budget_config;
#[path = "selected_lifecycle.rs"]
mod selected_lifecycle;
#[path = "selected_workspace.rs"]
pub mod workspace_root;
pub use selected_lifecycle::ProcessLifecycleSnapshot;
#[path = "selected_output.rs"]
mod selected_output;
pub use selected_output::FormatOutputTransaction;

pub mod model {
    pub use prisena_model::{CommandResult, FileStamp, OpenBudgetPolicy};
}

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use prisena_format_plugin_contract::{
    CandidateAuditV1, CommitAcknowledgedV1, MAX_OPERATION_PRIVATE_PAYLOAD_BYTES,
    OperationAccountingV1, OperationBudgetV1, OperationClassV1, OperationDeclarationV1,
    OperationFailureV1, OperationGrantKindV1, OperationOwnerV1,
};
use prisena_format_plugin_host::{
    HelperPort, HostGrant, HostOperationOutcome, HostOperationProgress, HostOperationRequest,
    RemoteSourcePort, WorkerCall, WorkerCallCancellation, WorkerConnection,
};
use serde::{Deserialize, Serialize};

pub use prisena_model::CommandResult;

const DEFAULT_OPERATION_BYTES: u64 = 64 * 1024 * 1024;
const DEFAULT_HOST_REQUESTS: u16 = 128;
const DEFAULT_OPERATION_DEADLINE: Duration = Duration::from_secs(30);
const MAX_OWNER_RECORDS: usize = 4_096;
const MAX_RETAINED_PROGRESS_UPDATES: usize = 128;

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
    PayloadTooLarge,
    CapacityExceeded,
    OperationInFlight,
    OperationCancelled,
    CandidateUnavailable,
    WorkerFailure,
    WorkerEpochFailed,
    OutputConflict,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectedHostError {
    pub code: SelectedHostErrorCode,
    pub subject: String,
}

impl SelectedHostError {
    fn new(code: SelectedHostErrorCode, subject: &str) -> Self {
        Self {
            code,
            subject: safe_subject(subject),
        }
    }
}

impl From<OperationFailureV1> for SelectedHostError {
    fn from(error: OperationFailureV1) -> Self {
        if error.code == prisena_format_plugin_contract::OperationFailureCodeV1::Cancelled {
            return Self::new(SelectedHostErrorCode::OperationCancelled, "operation");
        }
        Self::new(
            SelectedHostErrorCode::WorkerFailure,
            &format!("{:?}", error.code),
        )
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
pub enum FormatOperationTarget {
    Process,
    Opening { open_request_id: String },
    Session { session_id: String },
    Generation { generation_id: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatOperationProgress {
    pub phase: String,
    pub completed: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FormatOperationDisposition {
    Complete,
    Prepared,
    RunPublished,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormatOperationResult {
    pub disposition: FormatOperationDisposition,
    pub private_payload: Option<PrivateFormatPayload>,
    pub progress: Vec<FormatOperationProgress>,
    pub accounting: OperationAccountingV1,
    pub run_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishedFormatSession {
    pub session_id: String,
    pub private_payload: PrivateFormatPayload,
    pub accounting: OperationAccountingV1,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreparedFormatOpen {
    pub private_payload: PrivateFormatPayload,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishedFormatRun {
    pub run_id: String,
    pub session_id: String,
    pub private_payload: PrivateFormatPayload,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WorkbenchOwnershipSnapshot {
    pub openings: usize,
    pub sessions: usize,
    pub generations: usize,
    pub runs: usize,
    pub in_flight_operations: usize,
    pub closed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormatOperationDescriptor {
    pub worker_group_id: String,
    pub function_id: String,
    pub class: OperationClassV1,
}

trait FormatWorkerClient: Send + Sync + 'static {
    fn is_live(&self) -> bool {
        true
    }

    fn operation_declarations(&self) -> Vec<OperationDeclarationV1>;

    fn call(
        &self,
        request: HostOperationRequest,
        progress: &mut dyn FnMut(HostOperationProgress),
    ) -> Result<HostOperationOutcome, OperationFailureV1>;

    fn begin_call(
        &self,
        request: HostOperationRequest,
    ) -> Result<Box<dyn PendingFormatWorkerCall>, OperationFailureV1> {
        let mut progress = Vec::new();
        let outcome = self.call(request, &mut |update| progress.push(update))?;
        Ok(Box::new(CompletedFormatWorkerCall {
            outcome: Some(outcome),
            progress,
        }))
    }

    fn commit_candidate(
        &self,
        operation_id: u64,
        audit: &CandidateAuditV1,
        claim_id: &str,
        session_id: &str,
    ) -> Result<CommitAcknowledgedV1, OperationFailureV1>;

    fn abort_candidate(
        &self,
        operation_id: u64,
        candidate_id: &str,
    ) -> Result<(), OperationFailureV1>;

    fn release_subject(
        &self,
        operation_id: u64,
        subject_id: &str,
    ) -> Result<(), OperationFailureV1>;
}

trait FormatWorkerCancellation: Send + Sync {
    fn cancel(&self) -> Result<(), OperationFailureV1>;
}

trait PendingFormatWorkerCall: Send {
    fn cancellation(&self) -> Option<Arc<dyn FormatWorkerCancellation>>;
    fn wait(
        self: Box<Self>,
        progress: &mut dyn FnMut(HostOperationProgress),
    ) -> Result<HostOperationOutcome, OperationFailureV1>;
}

struct CompletedFormatWorkerCall {
    outcome: Option<HostOperationOutcome>,
    progress: Vec<HostOperationProgress>,
}

impl PendingFormatWorkerCall for CompletedFormatWorkerCall {
    fn cancellation(&self) -> Option<Arc<dyn FormatWorkerCancellation>> {
        None
    }

    fn wait(
        mut self: Box<Self>,
        progress: &mut dyn FnMut(HostOperationProgress),
    ) -> Result<HostOperationOutcome, OperationFailureV1> {
        for update in self.progress.drain(..) {
            progress(update);
        }
        Ok(self.outcome.take().expect("completed call has one outcome"))
    }
}

struct ConnectedFormatWorkerCall {
    call: Option<WorkerCall>,
    cancellation: Arc<ConnectedFormatWorkerCancellation>,
}

struct ConnectedFormatWorkerCancellation(WorkerCallCancellation);

impl FormatWorkerCancellation for ConnectedFormatWorkerCancellation {
    fn cancel(&self) -> Result<(), OperationFailureV1> {
        self.0.cancel()
    }
}

impl PendingFormatWorkerCall for ConnectedFormatWorkerCall {
    fn cancellation(&self) -> Option<Arc<dyn FormatWorkerCancellation>> {
        Some(self.cancellation.clone())
    }

    fn wait(
        mut self: Box<Self>,
        progress: &mut dyn FnMut(HostOperationProgress),
    ) -> Result<HostOperationOutcome, OperationFailureV1> {
        self.call
            .take()
            .expect("connected call is consumed once")
            .wait_with_progress(progress)
    }
}

impl FormatWorkerClient for WorkerConnection {
    fn is_live(&self) -> bool {
        WorkerConnection::is_live(self)
    }

    fn operation_declarations(&self) -> Vec<OperationDeclarationV1> {
        self.operation_declarations().cloned().collect()
    }

    fn call(
        &self,
        request: HostOperationRequest,
        progress: &mut dyn FnMut(HostOperationProgress),
    ) -> Result<HostOperationOutcome, OperationFailureV1> {
        WorkerConnection::begin_call(self, request)?.wait_with_progress(progress)
    }

    fn begin_call(
        &self,
        request: HostOperationRequest,
    ) -> Result<Box<dyn PendingFormatWorkerCall>, OperationFailureV1> {
        let call = WorkerConnection::begin_call(self, request)?;
        let cancellation = Arc::new(ConnectedFormatWorkerCancellation(
            call.cancellation_handle(),
        ));
        Ok(Box::new(ConnectedFormatWorkerCall {
            call: Some(call),
            cancellation,
        }))
    }

    fn commit_candidate(
        &self,
        operation_id: u64,
        audit: &CandidateAuditV1,
        claim_id: &str,
        session_id: &str,
    ) -> Result<CommitAcknowledgedV1, OperationFailureV1> {
        self.commit_candidate(operation_id, audit, claim_id, session_id)
    }

    fn abort_candidate(
        &self,
        operation_id: u64,
        candidate_id: &str,
    ) -> Result<(), OperationFailureV1> {
        self.abort_candidate(operation_id, candidate_id)
    }

    fn release_subject(
        &self,
        operation_id: u64,
        subject_id: &str,
    ) -> Result<(), OperationFailureV1> {
        self.release_subject(operation_id, subject_id)
    }
}

#[derive(Clone)]
enum GrantAuthority {
    LocalFile(Arc<File>),
    LocalDirectory {
        directory: Arc<File>,
        allowed_files: Arc<BTreeSet<String>>,
    },
    Remote(Arc<dyn RemoteSourcePort>),
    Output(Arc<File>),
    Helper {
        helper_id: String,
        port: Arc<dyn HelperPort>,
    },
    Spill(Arc<File>),
}

impl GrantAuthority {
    fn kind(&self) -> OperationGrantKindV1 {
        match self {
            Self::LocalFile(_) => OperationGrantKindV1::LocalFileRead,
            Self::LocalDirectory { .. } => OperationGrantKindV1::LocalDirectoryRead,
            Self::Remote(_) => OperationGrantKindV1::RemoteRead,
            Self::Output(_) => OperationGrantKindV1::OutputTransaction,
            Self::Helper { .. } => OperationGrantKindV1::Helper,
            Self::Spill(_) => OperationGrantKindV1::Spill,
        }
    }

    fn materialize(&self) -> Result<HostGrant, SelectedHostError> {
        let clone = |file: &Arc<File>| {
            file.try_clone().map_err(|_| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "descriptor")
            })
        };
        match self {
            Self::LocalFile(file) => clone(file).map(HostGrant::LocalFileRead),
            Self::LocalDirectory {
                directory,
                allowed_files,
            } => Ok(HostGrant::LocalDirectoryRead {
                directory: clone(directory)?,
                allowed_files: (**allowed_files).clone(),
            }),
            Self::Remote(remote) => Ok(HostGrant::RemoteRead(Arc::clone(remote))),
            Self::Output(directory) => clone(directory).map(HostGrant::OutputTransaction),
            Self::Helper { helper_id, port } => Ok(HostGrant::Helper {
                helper_id: helper_id.clone(),
                port: Arc::clone(port),
            }),
            Self::Spill(directory) => clone(directory).map(HostGrant::Spill),
        }
    }
}

#[derive(Clone, Default)]
pub struct FormatOperationAuthority {
    grants: BTreeMap<OperationGrantKindV1, GrantAuthority>,
}

impl FormatOperationAuthority {
    fn insert(mut self, authority: GrantAuthority) -> Result<Self, SelectedHostError> {
        if self.grants.insert(authority.kind(), authority).is_some() {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidAuthority,
                "duplicate-grant",
            ))
        } else {
            Ok(self)
        }
    }

    pub fn with_local_file(self, file: File) -> Result<Self, SelectedHostError> {
        self.insert(GrantAuthority::LocalFile(Arc::new(file)))
    }

    pub fn with_local_directory(
        self,
        directory: File,
        allowed_files: BTreeSet<String>,
    ) -> Result<Self, SelectedHostError> {
        self.insert(GrantAuthority::LocalDirectory {
            directory: Arc::new(directory),
            allowed_files: Arc::new(allowed_files),
        })
    }

    pub fn with_remote(self, remote: Arc<dyn RemoteSourcePort>) -> Result<Self, SelectedHostError> {
        self.insert(GrantAuthority::Remote(remote))
    }

    pub fn with_output(self, directory: File) -> Result<Self, SelectedHostError> {
        self.insert(GrantAuthority::Output(Arc::new(directory)))
    }

    pub fn with_helper(
        self,
        helper_id: String,
        port: Arc<dyn HelperPort>,
    ) -> Result<Self, SelectedHostError> {
        if !valid_id(&helper_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "helper",
            ));
        }
        self.insert(GrantAuthority::Helper { helper_id, port })
    }

    pub fn with_spill(self, directory: File) -> Result<Self, SelectedHostError> {
        self.insert(GrantAuthority::Spill(Arc::new(directory)))
    }

    fn materialize(
        &self,
        required: &[OperationGrantKindV1],
    ) -> Result<Vec<HostGrant>, SelectedHostError> {
        required
            .iter()
            .map(|kind| {
                self.grants
                    .get(kind)
                    .ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::InvalidAuthority,
                            "missing-grant",
                        )
                    })?
                    .materialize()
            })
            .collect()
    }
}

#[derive(Clone)]
struct RoutedOperation {
    worker_group_id: String,
    declaration: OperationDeclarationV1,
    worker: Arc<dyn FormatWorkerClient>,
}

#[derive(Default)]
struct WorkerRegistryState {
    worker_groups: BTreeSet<String>,
    failed_worker_groups: BTreeSet<String>,
    operations: BTreeMap<String, RoutedOperation>,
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
        if !worker.is_live() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerFailure,
                "worker",
            ));
        }
        self.register_worker(worker_group_id, worker)
    }

    fn register_worker(
        &self,
        worker_group_id: String,
        worker: Arc<dyn FormatWorkerClient>,
    ) -> Result<(), SelectedHostError> {
        if !valid_id(&worker_group_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "worker-group",
            ));
        }
        let declarations = worker.operation_declarations();
        let declaration_keys = declarations
            .iter()
            .map(|declaration| declaration.operation_key.as_str())
            .collect::<BTreeSet<_>>();
        if declarations.is_empty() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidCatalog,
                "worker-catalog",
            ));
        }
        if declaration_keys.len() != declarations.len() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::DuplicateOperation,
                "worker-catalog",
            ));
        }
        let mut state = lock(&self.state)?;
        if state.worker_groups.contains(&worker_group_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::DuplicateWorker,
                "worker-group",
            ));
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
        state.worker_groups.insert(worker_group_id);
        Ok(())
    }

    pub fn operation_class(&self, operation_key: &str) -> Option<OperationClassV1> {
        self.state
            .lock()
            .ok()?
            .operations
            .get(operation_key)
            .map(|route| route.declaration.class)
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
        let route = lock(&self.state)?
            .operations
            .get(operation_key)
            .cloned()
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::UnknownOperation, "operation")
            })?;
        self.ensure_live(route)
    }

    fn route_for_group(
        &self,
        worker_group_id: &str,
        class: OperationClassV1,
    ) -> Result<RoutedOperation, SelectedHostError> {
        let route = lock(&self.state)?
            .operations
            .values()
            .find(|route| {
                route.worker_group_id == worker_group_id && route.declaration.class == class
            })
            .cloned()
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::UnknownOperation, "operation")
            })?;
        self.ensure_live(route)
    }

    fn has_worker(&self, worker_group_id: &str) -> Result<bool, SelectedHostError> {
        let state = lock(&self.state)?;
        if !state.worker_groups.contains(worker_group_id)
            || state.failed_worker_groups.contains(worker_group_id)
        {
            return Ok(false);
        }
        let worker = state
            .operations
            .values()
            .find(|route| route.worker_group_id == worker_group_id)
            .map(|route| Arc::clone(&route.worker));
        drop(state);
        let Some(worker) = worker else {
            return Ok(false);
        };
        if worker.is_live() {
            Ok(true)
        } else {
            lock(&self.state)?
                .failed_worker_groups
                .insert(worker_group_id.into());
            Ok(false)
        }
    }

    fn ensure_live(&self, route: RoutedOperation) -> Result<RoutedOperation, SelectedHostError> {
        if lock(&self.state)?
            .failed_worker_groups
            .contains(&route.worker_group_id)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerEpochFailed,
                "worker-group",
            ));
        }
        if route.worker.is_live() {
            Ok(route)
        } else {
            lock(&self.state)?
                .failed_worker_groups
                .insert(route.worker_group_id.clone());
            Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerEpochFailed,
                "worker-group",
            ))
        }
    }

    fn observe_failure(
        &self,
        worker_group_id: &str,
        error: &OperationFailureV1,
        worker_is_live: bool,
    ) {
        if matches!(
            error.code,
            prisena_format_plugin_contract::OperationFailureCodeV1::WorkerLost
                | prisena_format_plugin_contract::OperationFailureCodeV1::Shutdown
        ) && !worker_is_live
            && let Ok(mut state) = self.state.lock()
        {
            state.failed_worker_groups.insert(worker_group_id.into());
        }
    }
}

#[derive(Clone)]
struct OwnerBinding {
    worker_group_id: String,
    budget: OperationBudgetV1,
    authority: FormatOperationAuthority,
}

#[derive(Clone)]
struct PendingOpen {
    operation_id: u64,
    audit: CandidateAuditV1,
    response: PrivateFormatPayload,
    accounting: OperationAccountingV1,
}

struct OpeningRecord {
    binding: OwnerBinding,
    in_flight: bool,
    publication_claimed: bool,
    cancellation_requested: bool,
    active_call: Option<Arc<dyn FormatWorkerCancellation>>,
    pending: Option<PendingOpen>,
}

struct SessionRecord {
    binding: OwnerBinding,
    candidate_operation_id: u64,
    subject_id: String,
    active_operations: usize,
    closing: bool,
}

#[derive(Clone)]
struct GenerationRecord {
    binding: OwnerBinding,
    in_flight: bool,
    closing: bool,
    active_call: Option<Arc<dyn FormatWorkerCancellation>>,
}

#[derive(Default)]
struct WorkbenchState {
    closed: bool,
    openings: BTreeMap<String, OpeningRecord>,
    sessions: BTreeMap<String, SessionRecord>,
    generations: BTreeMap<String, GenerationRecord>,
    runs: BTreeMap<String, PublishedFormatRun>,
}

pub struct ProcessWorkbenchRuntime {
    workers: Arc<FormatWorkerRegistry>,
    lifecycle: selected_lifecycle::ProcessLifecycle,
    next_identity: AtomicU64,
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
            lifecycle: selected_lifecycle::ProcessLifecycle::default(),
            next_identity: AtomicU64::new(1),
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
        self.lifecycle
            .register_window(window_id)
            .map_err(lifecycle_error)?;
        Ok(Workbench {
            window_id: window_id.into(),
            process: Arc::clone(self),
            state: Mutex::new(WorkbenchState::default()),
            state_changed: std::sync::Condvar::new(),
            workspace: workspace_root::SelectedWorkspaceRegistry::default(),
        })
    }

    pub fn lifecycle_snapshot(&self) -> ProcessLifecycleSnapshot {
        self.lifecycle.snapshot()
    }

    pub fn shutdown(&self) {
        self.lifecycle.shutdown();
    }

    fn mint(&self, prefix: &str) -> Result<String, SelectedHostError> {
        let sequence = self
            .next_identity
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                current.checked_add(1)
            })
            .map_err(|_| {
                SelectedHostError::new(SelectedHostErrorCode::CapacityExceeded, "identity")
            })?;
        Ok(format!("{prefix}-{sequence}"))
    }
}

pub struct Workbench {
    window_id: String,
    process: Arc<ProcessWorkbenchRuntime>,
    state: Mutex<WorkbenchState>,
    state_changed: std::sync::Condvar,
    workspace: workspace_root::SelectedWorkspaceRegistry,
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
            openings: state.openings.len(),
            sessions: state.sessions.len(),
            generations: state.generations.len(),
            runs: state.runs.len(),
            in_flight_operations: state
                .openings
                .values()
                .filter(|opening| opening.in_flight)
                .count()
                + state
                    .sessions
                    .values()
                    .map(|session| session.active_operations)
                    .sum::<usize>()
                + state
                    .generations
                    .values()
                    .filter(|generation| generation.in_flight)
                    .count(),
            closed: state.closed,
        }
    }

    pub fn accept_open(
        &self,
        worker_group_id: &str,
        budget: OperationBudgetV1,
        authority: FormatOperationAuthority,
    ) -> Result<String, SelectedHostError> {
        if !valid_id(worker_group_id) || !self.process.workers.has_worker(worker_group_id)? {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::UnknownWorker,
                "worker-group",
            ));
        }
        let open_request_id = self.process.mint("open")?;
        let mut state = lock(&self.state)?;
        if state.closed {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "window",
            ));
        }
        if state.openings.len() >= MAX_OWNER_RECORDS {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::CapacityExceeded,
                "openings",
            ));
        }
        state.openings.insert(
            open_request_id.clone(),
            OpeningRecord {
                binding: OwnerBinding {
                    worker_group_id: worker_group_id.into(),
                    budget,
                    authority,
                },
                in_flight: false,
                publication_claimed: false,
                cancellation_requested: false,
                active_call: None,
                pending: None,
            },
        );
        drop(state);
        if let Err(error) = self
            .process
            .lifecycle
            .register_open(&self.window_id, &open_request_id)
        {
            lock(&self.state)?.openings.remove(&open_request_id);
            return Err(lifecycle_error(error));
        }
        Ok(open_request_id)
    }

    pub fn accept_generation(
        &self,
        worker_group_id: &str,
        budget: OperationBudgetV1,
        authority: FormatOperationAuthority,
    ) -> Result<String, SelectedHostError> {
        if !valid_id(worker_group_id) || !self.process.workers.has_worker(worker_group_id)? {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::UnknownWorker,
                "worker-group",
            ));
        }
        let generation_id = self.process.mint("generation")?;
        let mut state = lock(&self.state)?;
        if state.closed {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "window",
            ));
        }
        if state.generations.len() >= MAX_OWNER_RECORDS {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::CapacityExceeded,
                "generations",
            ));
        }
        state.generations.insert(
            generation_id.clone(),
            GenerationRecord {
                binding: OwnerBinding {
                    worker_group_id: worker_group_id.into(),
                    budget,
                    authority,
                },
                in_flight: false,
                closing: false,
                active_call: None,
            },
        );
        Ok(generation_id)
    }

    pub fn dispatch_operation(
        &self,
        operation_key: &str,
        target: &FormatOperationTarget,
        private_payload: PrivateFormatPayload,
    ) -> Result<FormatOperationResult, SelectedHostError> {
        let route = self.process.workers.route(operation_key)?;
        let (owner, binding) = self.resolve_owner(&route, target)?;
        let mut open_permit = if let FormatOperationTarget::Opening { open_request_id } = target {
            match self.process.lifecycle.acquire_open(open_request_id) {
                Ok(permit) => Some(permit),
                Err(error) => {
                    self.process.lifecycle.finish_open(open_request_id);
                    self.finish_failed_dispatch(route.declaration.class, target);
                    return Err(lifecycle_error(error));
                }
            }
        } else {
            None
        };
        let execution_permit = if route.declaration.requires_execution_permit {
            match self.process.lifecycle.acquire_execution(&self.window_id) {
                Ok(permit) => Some(permit),
                Err(error) => {
                    self.finish_failed_dispatch(route.declaration.class, target);
                    return Err(lifecycle_error(error));
                }
            }
        } else {
            None
        };
        let generation_permit = if route.declaration.class == OperationClassV1::Generation {
            let FormatOperationTarget::Generation { generation_id } = target else {
                self.finish_failed_dispatch(route.declaration.class, target);
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "generation",
                ));
            };
            match self
                .process
                .lifecycle
                .acquire_generation(&self.window_id, generation_id)
            {
                Ok(permit) => Some(permit),
                Err(error) => {
                    self.finish_failed_dispatch(route.declaration.class, target);
                    return Err(lifecycle_error(error));
                }
            }
        } else {
            None
        };
        let grants = match binding
            .authority
            .materialize(&route.declaration.required_grants)
        {
            Ok(grants) => grants,
            Err(error) => {
                self.finish_failed_dispatch(route.declaration.class, target);
                return Err(error);
            }
        };
        let mut progress = Vec::new();
        let mut progress_overflow = false;
        let call = match route.worker.begin_call(HostOperationRequest {
            operation_key: operation_key.into(),
            owner,
            private_request: private_payload.into_bytes(),
            budget: binding.budget,
            grants,
            deadline: DEFAULT_OPERATION_DEADLINE,
        }) {
            Ok(call) => call,
            Err(error) => {
                self.process.workers.observe_failure(
                    &route.worker_group_id,
                    &error,
                    route.worker.is_live(),
                );
                self.finish_failed_dispatch(route.declaration.class, target);
                return Err(error.into());
            }
        };
        let cancel_now = self.install_active_call(target, call.cancellation())?;
        if cancel_now && let Some(cancellation) = call.cancellation() {
            let _ = cancellation.cancel();
        }
        let outcome = match call.wait(&mut |update| {
            if progress.len() < MAX_RETAINED_PROGRESS_UPDATES {
                progress.push(FormatOperationProgress {
                    phase: update.phase,
                    completed: update.completed,
                    total: update.total,
                });
            } else {
                progress_overflow = true;
            }
        }) {
            Ok(outcome) => outcome,
            Err(error) => {
                self.process.workers.observe_failure(
                    &route.worker_group_id,
                    &error,
                    route.worker.is_live(),
                );
                self.finish_failed_dispatch(route.declaration.class, target);
                return Err(error.into());
            }
        };
        drop(generation_permit);
        drop(execution_permit);
        let HostOperationOutcome {
            operation_id,
            private_response,
            accounting,
            candidate,
        } = outcome;
        if progress_overflow {
            if let Some(candidate) = &candidate {
                let _ = route
                    .worker
                    .abort_candidate(operation_id, &candidate.candidate_id);
            }
            self.finish_failed_dispatch(route.declaration.class, target);
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::CapacityExceeded,
                "progress",
            ));
        }
        let response = match PrivateFormatPayload::new(private_response) {
            Ok(response) => response,
            Err(error) => {
                if let Some(candidate) = &candidate {
                    let _ = route
                        .worker
                        .abort_candidate(operation_id, &candidate.candidate_id);
                }
                self.finish_failed_dispatch(route.declaration.class, target);
                return Err(error);
            }
        };
        match (route.declaration.class, target) {
            (OperationClassV1::Open, FormatOperationTarget::Opening { open_request_id }) => {
                let candidate = match candidate {
                    Some(candidate) => candidate,
                    None => {
                        self.finish_failed_dispatch(route.declaration.class, target);
                        return Err(SelectedHostError::new(
                            SelectedHostErrorCode::CandidateUnavailable,
                            "candidate",
                        ));
                    }
                };
                let mut state = match lock(&self.state) {
                    Ok(state) => state,
                    Err(error) => {
                        let _ = route
                            .worker
                            .abort_candidate(operation_id, &candidate.candidate_id);
                        return Err(error);
                    }
                };
                let Some(opening) = state.openings.get_mut(open_request_id) else {
                    drop(state);
                    let _ = route
                        .worker
                        .abort_candidate(operation_id, &candidate.candidate_id);
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::OwnerMismatch,
                        "opening",
                    ));
                };
                opening.in_flight = false;
                opening.active_call = None;
                if opening.pending.is_some() {
                    drop(state);
                    self.state_changed.notify_all();
                    let _ = route
                        .worker
                        .abort_candidate(operation_id, &candidate.candidate_id);
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::OperationInFlight,
                        "opening",
                    ));
                }
                opening.pending = Some(PendingOpen {
                    operation_id,
                    audit: candidate,
                    response,
                    accounting: accounting.clone(),
                });
                drop(state);
                self.state_changed.notify_all();
                if let Some(permit) = open_permit.take() {
                    permit.finish();
                }
                Ok(FormatOperationResult {
                    disposition: FormatOperationDisposition::Prepared,
                    private_payload: None,
                    progress,
                    accounting,
                    run_id: None,
                })
            }
            (OperationClassV1::EngineExecution, FormatOperationTarget::Session { session_id }) => {
                let run_id = match self.process.mint("run") {
                    Ok(run_id) => run_id,
                    Err(error) => {
                        self.finish_failed_dispatch(route.declaration.class, target);
                        return Err(error);
                    }
                };
                let run = PublishedFormatRun {
                    run_id: run_id.clone(),
                    session_id: session_id.clone(),
                    private_payload: response.clone(),
                };
                let mut state = lock(&self.state)?;
                let closed = state.closed;
                let Some(session) = state.sessions.get_mut(session_id) else {
                    self.state_changed.notify_all();
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::OwnerMismatch,
                        "session",
                    ));
                };
                session.active_operations = session.active_operations.saturating_sub(1);
                if closed || session.closing {
                    drop(state);
                    self.state_changed.notify_all();
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::OwnerMismatch,
                        "window",
                    ));
                }
                if state.runs.len() >= MAX_OWNER_RECORDS {
                    drop(state);
                    self.state_changed.notify_all();
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::CapacityExceeded,
                        "runs",
                    ));
                }
                state.runs.insert(run_id.clone(), run);
                drop(state);
                self.state_changed.notify_all();
                Ok(FormatOperationResult {
                    disposition: FormatOperationDisposition::RunPublished,
                    private_payload: Some(response),
                    progress,
                    accounting,
                    run_id: Some(run_id),
                })
            }
            _ => {
                self.finish_successful_dispatch(route.declaration.class, target)?;
                Ok(FormatOperationResult {
                    disposition: FormatOperationDisposition::Complete,
                    private_payload: Some(response),
                    progress,
                    accounting,
                    run_id: None,
                })
            }
        }
    }

    pub fn commit_open(
        &self,
        open_request_id: &str,
    ) -> Result<PublishedFormatSession, SelectedHostError> {
        if !valid_id(open_request_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "opening",
            ));
        }
        let claim_id = self.process.mint("claim")?;
        let session_id = self.process.mint("session")?;
        let (binding, pending) = {
            let state = lock(&self.state)?;
            if state.closed {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "window",
                ));
            }
            let opening = state.openings.get(open_request_id).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "opening")
            })?;
            if opening.in_flight || opening.publication_claimed {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OperationInFlight,
                    "opening",
                ));
            }
            if opening.cancellation_requested {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OperationCancelled,
                    "opening",
                ));
            }
            let pending = opening.pending.clone().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::CandidateUnavailable, "candidate")
            })?;
            (opening.binding.clone(), pending)
        };
        let route = self
            .process
            .workers
            .route_for_group(&binding.worker_group_id, OperationClassV1::Open)?;
        {
            let mut state = lock(&self.state)?;
            if state.closed || state.sessions.len() >= MAX_OWNER_RECORDS {
                return Err(SelectedHostError::new(
                    if state.closed {
                        SelectedHostErrorCode::OwnerMismatch
                    } else {
                        SelectedHostErrorCode::CapacityExceeded
                    },
                    if state.closed { "window" } else { "sessions" },
                ));
            }
            let opening = state.openings.get_mut(open_request_id).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "opening")
            })?;
            if opening.in_flight
                || opening.publication_claimed
                || opening.cancellation_requested
                || opening
                    .pending
                    .as_ref()
                    .is_none_or(|current| current.operation_id != pending.operation_id)
            {
                return Err(SelectedHostError::new(
                    if opening.cancellation_requested {
                        SelectedHostErrorCode::OperationCancelled
                    } else {
                        SelectedHostErrorCode::OperationInFlight
                    },
                    "opening",
                ));
            }
            opening.publication_claimed = true;
            opening.in_flight = true;
        }
        let acknowledgement = match route.worker.commit_candidate(
            pending.operation_id,
            &pending.audit,
            &claim_id,
            &session_id,
        ) {
            Ok(acknowledgement) => acknowledgement,
            Err(error) => {
                self.process.workers.observe_failure(
                    &route.worker_group_id,
                    &error,
                    route.worker.is_live(),
                );
                let _ = route
                    .worker
                    .abort_candidate(pending.operation_id, &pending.audit.candidate_id);
                lock(&self.state)?.openings.remove(open_request_id);
                self.state_changed.notify_all();
                return Err(error.into());
            }
        };
        if acknowledgement.candidate_id != pending.audit.candidate_id
            || acknowledgement.claim_id != claim_id
            || acknowledgement.session_id != session_id
            || !valid_id(&acknowledgement.subject_id)
        {
            if valid_id(&acknowledgement.subject_id) {
                let _ = route
                    .worker
                    .release_subject(pending.operation_id, &acknowledgement.subject_id);
            }
            lock(&self.state)?.openings.remove(open_request_id);
            self.state_changed.notify_all();
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerFailure,
                "commit-acknowledgement",
            ));
        }
        let mut state = match lock(&self.state) {
            Ok(state) => state,
            Err(error) => {
                let _ = route
                    .worker
                    .release_subject(pending.operation_id, &acknowledgement.subject_id);
                return Err(error);
            }
        };
        let publication_closed = state.closed;
        if publication_closed || state.sessions.len() >= MAX_OWNER_RECORDS {
            state.openings.remove(open_request_id);
            drop(state);
            let _ = route
                .worker
                .release_subject(pending.operation_id, &acknowledgement.subject_id);
            self.state_changed.notify_all();
            return Err(SelectedHostError::new(
                if publication_closed {
                    SelectedHostErrorCode::OwnerMismatch
                } else {
                    SelectedHostErrorCode::CapacityExceeded
                },
                "publication",
            ));
        }
        state.sessions.insert(
            session_id.clone(),
            SessionRecord {
                binding,
                candidate_operation_id: pending.operation_id,
                subject_id: acknowledgement.subject_id,
                active_operations: 0,
                closing: false,
            },
        );
        state.openings.remove(open_request_id);
        drop(state);
        self.state_changed.notify_all();
        Ok(PublishedFormatSession {
            session_id,
            private_payload: pending.response,
            accounting: pending.accounting,
        })
    }

    pub fn prepared_open(
        &self,
        open_request_id: &str,
    ) -> Result<PreparedFormatOpen, SelectedHostError> {
        if !valid_id(open_request_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "opening",
            ));
        }
        let state = lock(&self.state)?;
        let opening = state.openings.get(open_request_id).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "opening")
        })?;
        if opening.in_flight {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OperationInFlight,
                "opening",
            ));
        }
        let pending = opening.pending.as_ref().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::CandidateUnavailable, "candidate")
        })?;
        Ok(PreparedFormatOpen {
            private_payload: pending.response.clone(),
        })
    }

    pub fn abort_open(&self, open_request_id: &str) -> Result<bool, SelectedHostError> {
        if !valid_id(open_request_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "opening",
            ));
        }
        let active_call = {
            let mut state = lock(&self.state)?;
            let Some(opening) = state.openings.get_mut(open_request_id) else {
                return Ok(false);
            };
            if opening.publication_claimed {
                return Ok(false);
            }
            opening.cancellation_requested = true;
            opening.active_call.clone()
        };
        self.process
            .lifecycle
            .cancel_open(open_request_id)
            .map_err(lifecycle_error)?;
        if let Some(active_call) = active_call {
            let _ = active_call.cancel();
        }

        let mut state = lock(&self.state)?;
        while state
            .openings
            .get(open_request_id)
            .is_some_and(|opening| opening.in_flight)
        {
            state = self.state_changed.wait(state).map_err(|_| {
                SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "host-state")
            })?;
        }
        let Some(opening) = state.openings.get(open_request_id) else {
            return Ok(true);
        };
        let pending = opening.pending.as_ref().map(|pending| {
            (
                opening.binding.worker_group_id.clone(),
                pending.operation_id,
                pending.audit.candidate_id.clone(),
            )
        });
        if pending.is_none() {
            state.openings.remove(open_request_id);
            drop(state);
            self.process.lifecycle.finish_open(open_request_id);
            return Ok(true);
        }
        drop(state);
        let (worker_group_id, operation_id, candidate_id) = pending.unwrap();
        let route = match self
            .process
            .workers
            .route_for_group(&worker_group_id, OperationClassV1::Open)
        {
            Ok(route) => Some(route),
            Err(error) if error.code == SelectedHostErrorCode::WorkerEpochFailed => None,
            Err(error) => return Err(error),
        };
        if let Some(route) = route
            && let Err(error) = route.worker.abort_candidate(operation_id, &candidate_id)
        {
            self.process.workers.observe_failure(
                &route.worker_group_id,
                &error,
                route.worker.is_live(),
            );
            if route.worker.is_live()
                || !matches!(
                    error.code,
                    prisena_format_plugin_contract::OperationFailureCodeV1::WorkerLost
                        | prisena_format_plugin_contract::OperationFailureCodeV1::Shutdown
                )
            {
                return Err(error.into());
            }
        }
        let mut state = lock(&self.state)?;
        if state.openings.get(open_request_id).is_some_and(|opening| {
            opening.pending.as_ref().is_some_and(|pending| {
                pending.operation_id == operation_id && pending.audit.candidate_id == candidate_id
            })
        }) {
            state.openings.remove(open_request_id);
        }
        drop(state);
        self.process.lifecycle.finish_open(open_request_id);
        Ok(true)
    }

    pub fn close_session(&self, session_id: &str) -> Result<bool, SelectedHostError> {
        if !valid_id(session_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "session",
            ));
        }
        let mut state = lock(&self.state)?;
        let Some(session) = state.sessions.get_mut(session_id) else {
            return Ok(false);
        };
        session.closing = true;
        while state
            .sessions
            .get(session_id)
            .is_some_and(|session| session.active_operations > 0)
        {
            state = self.state_changed.wait(state).map_err(|_| {
                SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "host-state")
            })?;
        }
        let session = state
            .sessions
            .get(session_id)
            .expect("closing Session remains owned until worker acknowledgement");
        let worker_group_id = session.binding.worker_group_id.clone();
        let operation_id = session.candidate_operation_id;
        let subject_id = session.subject_id.clone();
        drop(state);
        let route = match self
            .process
            .workers
            .route_for_group(&worker_group_id, OperationClassV1::Open)
        {
            Ok(route) => Some(route),
            Err(error) if error.code == SelectedHostErrorCode::WorkerEpochFailed => None,
            Err(error) => return Err(error),
        };
        if let Some(route) = route
            && let Err(error) = route.worker.release_subject(operation_id, &subject_id)
        {
            self.process.workers.observe_failure(
                &route.worker_group_id,
                &error,
                route.worker.is_live(),
            );
            if route.worker.is_live()
                || !matches!(
                    error.code,
                    prisena_format_plugin_contract::OperationFailureCodeV1::WorkerLost
                        | prisena_format_plugin_contract::OperationFailureCodeV1::Shutdown
                )
            {
                return Err(error.into());
            }
        }
        let mut state = lock(&self.state)?;
        if state.sessions.get(session_id).is_some_and(|session| {
            session.candidate_operation_id == operation_id && session.subject_id == subject_id
        }) {
            state.sessions.remove(session_id);
        }
        drop(state);
        self.state_changed.notify_all();
        Ok(true)
    }

    pub fn run(&self, run_id: &str) -> Result<Option<PublishedFormatRun>, SelectedHostError> {
        Ok(lock(&self.state)?.runs.get(run_id).cloned())
    }

    pub fn discard_run(&self, run_id: &str) -> Result<bool, SelectedHostError> {
        Ok(lock(&self.state)?.runs.remove(run_id).is_some())
    }

    pub fn close_generation(&self, generation_id: &str) -> Result<bool, SelectedHostError> {
        let active = {
            let mut state = lock(&self.state)?;
            let Some(generation) = state.generations.get_mut(generation_id) else {
                return Ok(false);
            };
            generation.closing = true;
            generation.active_call.clone()
        };
        if let Some(active) = active {
            let _ = active.cancel();
        }
        let mut state = lock(&self.state)?;
        while state
            .generations
            .get(generation_id)
            .is_some_and(|generation| generation.in_flight)
        {
            state = self.state_changed.wait(state).map_err(|_| {
                SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "host-state")
            })?;
        }
        Ok(state.generations.remove(generation_id).is_some())
    }

    /// Fence this Window, cancel the operation classes that admit cancellation,
    /// wait for every accepted call to drain, then release worker subjects.
    pub fn shutdown(&self) -> Result<(), SelectedHostError> {
        let active_cancellations = {
            let mut state = lock(&self.state)?;
            if state.closed {
                return Ok(());
            }
            state.closed = true;
            for opening in state.openings.values_mut() {
                opening.cancellation_requested = true;
            }
            for session in state.sessions.values_mut() {
                session.closing = true;
            }
            for generation in state.generations.values_mut() {
                generation.closing = true;
            }
            state
                .openings
                .values()
                .filter_map(|opening| opening.active_call.clone())
                .chain(
                    state
                        .generations
                        .values()
                        .filter_map(|generation| generation.active_call.clone()),
                )
                .collect::<Vec<_>>()
        };
        self.process.lifecycle.close_window(&self.window_id);
        for cancellation in active_cancellations {
            let _ = cancellation.cancel();
        }
        let (openings, sessions) = {
            let mut state = lock(&self.state)?;
            while state.openings.values().any(|opening| opening.in_flight)
                || state
                    .sessions
                    .values()
                    .any(|session| session.active_operations > 0)
                || state
                    .generations
                    .values()
                    .any(|generation| generation.in_flight)
            {
                state = self.state_changed.wait(state).map_err(|_| {
                    SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "host-state")
                })?;
            }
            state.generations.clear();
            state.runs.clear();
            (
                std::mem::take(&mut state.openings),
                std::mem::take(&mut state.sessions),
            )
        };
        let mut first_error = None;
        for (open_request_id, opening) in openings {
            self.process.lifecycle.finish_open(&open_request_id);
            let Some(pending) = opening.pending else {
                continue;
            };
            let result = self
                .process
                .workers
                .route_for_group(&opening.binding.worker_group_id, OperationClassV1::Open)
                .and_then(|route| {
                    route
                        .worker
                        .abort_candidate(pending.operation_id, &pending.audit.candidate_id)
                        .map_err(SelectedHostError::from)
                });
            if let Err(error) = result
                && first_error.is_none()
            {
                first_error = Some(error);
            }
        }
        for session in sessions.into_values() {
            let result = self
                .process
                .workers
                .route_for_group(&session.binding.worker_group_id, OperationClassV1::Open)
                .and_then(|route| {
                    route
                        .worker
                        .release_subject(session.candidate_operation_id, &session.subject_id)
                        .map_err(SelectedHostError::from)
                });
            if let Err(error) = result
                && first_error.is_none()
            {
                first_error = Some(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    fn resolve_owner(
        &self,
        route: &RoutedOperation,
        target: &FormatOperationTarget,
    ) -> Result<(OperationOwnerV1, OwnerBinding), SelectedHostError> {
        let mut state = lock(&self.state)?;
        let mismatch =
            || SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "operation-owner");
        if state.closed {
            return Err(mismatch());
        }
        match (route.declaration.class, target) {
            (OperationClassV1::Control, FormatOperationTarget::Process) => Ok((
                OperationOwnerV1::Process {
                    process_id: "selected-host".into(),
                },
                OwnerBinding {
                    worker_group_id: route.worker_group_id.clone(),
                    budget: default_operation_budget(),
                    authority: FormatOperationAuthority::default(),
                },
            )),
            (OperationClassV1::Open, FormatOperationTarget::Opening { open_request_id }) => {
                let opening = state
                    .openings
                    .get_mut(open_request_id)
                    .ok_or_else(mismatch)?;
                ensure_route_binding(route, &opening.binding)?;
                if opening.in_flight || opening.pending.is_some() {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::OperationInFlight,
                        "opening",
                    ));
                }
                opening.in_flight = true;
                Ok((
                    OperationOwnerV1::Opening {
                        window_id: self.window_id.clone(),
                        open_request_id: open_request_id.clone(),
                    },
                    opening.binding.clone(),
                ))
            }
            (
                OperationClassV1::RetainedProjection
                | OperationClassV1::LiveRead
                | OperationClassV1::EngineExecution,
                FormatOperationTarget::Session { session_id },
            ) => {
                let session = state.sessions.get_mut(session_id).ok_or_else(mismatch)?;
                ensure_route_binding(route, &session.binding)?;
                if session.closing {
                    return Err(mismatch());
                }
                session.active_operations =
                    session.active_operations.checked_add(1).ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::CapacityExceeded,
                            "session-operations",
                        )
                    })?;
                Ok((
                    OperationOwnerV1::Session {
                        window_id: self.window_id.clone(),
                        session_id: session_id.clone(),
                    },
                    session.binding.clone(),
                ))
            }
            (OperationClassV1::Generation, FormatOperationTarget::Generation { generation_id }) => {
                let generation = state
                    .generations
                    .get_mut(generation_id)
                    .ok_or_else(mismatch)?;
                ensure_route_binding(route, &generation.binding)?;
                if generation.closing || generation.in_flight {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::OperationInFlight,
                        "generation",
                    ));
                }
                generation.in_flight = true;
                Ok((
                    OperationOwnerV1::Generation {
                        window_id: self.window_id.clone(),
                        generation_id: generation_id.clone(),
                    },
                    generation.binding.clone(),
                ))
            }
            _ => Err(mismatch()),
        }
    }

    fn install_active_call(
        &self,
        target: &FormatOperationTarget,
        cancellation: Option<Arc<dyn FormatWorkerCancellation>>,
    ) -> Result<bool, SelectedHostError> {
        let mut state = lock(&self.state)?;
        match target {
            FormatOperationTarget::Opening { open_request_id } => {
                let opening = state.openings.get_mut(open_request_id).ok_or_else(|| {
                    SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "opening")
                })?;
                opening.active_call = cancellation;
                Ok(opening.cancellation_requested)
            }
            FormatOperationTarget::Generation { generation_id } => {
                let generation = state.generations.get_mut(generation_id).ok_or_else(|| {
                    SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "generation")
                })?;
                generation.active_call = cancellation;
                Ok(generation.closing)
            }
            FormatOperationTarget::Process | FormatOperationTarget::Session { .. } => Ok(false),
        }
    }

    fn finish_failed_dispatch(&self, class: OperationClassV1, target: &FormatOperationTarget) {
        if let Ok(mut state) = self.state.lock() {
            match (class, target) {
                (OperationClassV1::Open, FormatOperationTarget::Opening { open_request_id }) => {
                    if let Some(opening) = state.openings.get_mut(open_request_id) {
                        opening.in_flight = false;
                        opening.active_call = None;
                    }
                }
                (
                    OperationClassV1::RetainedProjection
                    | OperationClassV1::LiveRead
                    | OperationClassV1::EngineExecution,
                    FormatOperationTarget::Session { session_id },
                ) => {
                    if let Some(session) = state.sessions.get_mut(session_id) {
                        session.active_operations = session.active_operations.saturating_sub(1);
                    }
                }
                (
                    OperationClassV1::Generation,
                    FormatOperationTarget::Generation { generation_id },
                ) => {
                    if let Some(generation) = state.generations.get_mut(generation_id) {
                        generation.in_flight = false;
                        generation.active_call = None;
                    }
                }
                _ => {}
            }
        }
        self.state_changed.notify_all();
    }

    fn finish_successful_dispatch(
        &self,
        class: OperationClassV1,
        target: &FormatOperationTarget,
    ) -> Result<(), SelectedHostError> {
        let mut state = lock(&self.state)?;
        let closed = state.closed;
        let owner_closing = match (class, target) {
            (
                OperationClassV1::RetainedProjection | OperationClassV1::LiveRead,
                FormatOperationTarget::Session { session_id },
            ) => {
                let session = state.sessions.get_mut(session_id).ok_or_else(|| {
                    SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session")
                })?;
                session.active_operations = session.active_operations.saturating_sub(1);
                session.closing
            }
            (OperationClassV1::Generation, FormatOperationTarget::Generation { generation_id }) => {
                let generation = state.generations.get_mut(generation_id).ok_or_else(|| {
                    SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "generation")
                })?;
                generation.in_flight = false;
                generation.active_call = None;
                generation.closing
            }
            (OperationClassV1::Control, FormatOperationTarget::Process) => false,
            _ => false,
        };
        drop(state);
        self.state_changed.notify_all();
        if closed || owner_closing {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "operation-owner",
            ))
        } else {
            Ok(())
        }
    }
}

fn ensure_route_binding(
    route: &RoutedOperation,
    binding: &OwnerBinding,
) -> Result<(), SelectedHostError> {
    if route.worker_group_id == binding.worker_group_id {
        Ok(())
    } else {
        Err(SelectedHostError::new(
            SelectedHostErrorCode::OwnerMismatch,
            "worker-owner",
        ))
    }
}

fn lifecycle_error(error: selected_lifecycle::LifecycleError) -> SelectedHostError {
    let code = match error {
        selected_lifecycle::LifecycleError::Cancelled => SelectedHostErrorCode::OperationCancelled,
        selected_lifecycle::LifecycleError::Capacity => SelectedHostErrorCode::CapacityExceeded,
        selected_lifecycle::LifecycleError::Closed => SelectedHostErrorCode::OwnerMismatch,
        selected_lifecycle::LifecycleError::OperationInFlight => {
            SelectedHostErrorCode::OperationInFlight
        }
    };
    SelectedHostError::new(code, "lifecycle")
}

pub fn default_operation_budget() -> OperationBudgetV1 {
    OperationBudgetV1 {
        source_bytes: DEFAULT_OPERATION_BYTES.to_string(),
        working_bytes: DEFAULT_OPERATION_BYTES.to_string(),
        retained_bytes: DEFAULT_OPERATION_BYTES.to_string(),
        output_bytes: DEFAULT_OPERATION_BYTES.to_string(),
        host_requests: DEFAULT_HOST_REQUESTS,
    }
}

fn lock<T>(value: &Mutex<T>) -> Result<MutexGuard<'_, T>, SelectedHostError> {
    value
        .lock()
        .map_err(|_| SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "host-state"))
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'+' | b'-'))
        && !value.contains("..")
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
    use super::*;
    use prisena_format_plugin_contract::{
        OperationFailureCodeV1, Sha256Digest, operation_accounting_sha256,
    };
    use std::sync::Condvar;
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    struct CommitGate {
        started: Mutex<bool>,
        started_changed: Condvar,
        released: Mutex<bool>,
        released_changed: Condvar,
        fail: bool,
    }

    impl CommitGate {
        fn new(fail: bool) -> Arc<Self> {
            Arc::new(Self {
                started: Mutex::new(false),
                started_changed: Condvar::new(),
                released: Mutex::new(false),
                released_changed: Condvar::new(),
                fail,
            })
        }

        fn wait_started(&self) {
            let mut started = self.started.lock().unwrap();
            while !*started {
                started = self.started_changed.wait(started).unwrap();
            }
        }

        fn release(&self) {
            *self.released.lock().unwrap() = true;
            self.released_changed.notify_all();
        }

        fn block(&self) {
            *self.started.lock().unwrap() = true;
            self.started_changed.notify_all();
            let mut released = self.released.lock().unwrap();
            while !*released {
                released = self.released_changed.wait(released).unwrap();
            }
        }
    }

    #[derive(Clone, Debug, Eq, PartialEq)]
    struct ObservedCall {
        key: String,
        owner: OperationOwnerV1,
        grants: Vec<OperationGrantKindV1>,
        payload: Vec<u8>,
    }

    struct FakeWorker {
        declarations: Vec<OperationDeclarationV1>,
        calls: Mutex<Vec<ObservedCall>>,
        commits: Mutex<Vec<(u64, String)>>,
        aborts: Mutex<Vec<(u64, String)>>,
        releases: Mutex<Vec<(u64, String)>>,
        fail_next_abort: AtomicBool,
        fail_next_release: AtomicBool,
        commit_gate: Mutex<Option<Arc<CommitGate>>>,
        next_operation: AtomicUsize,
    }

    impl FakeWorker {
        fn new() -> Self {
            Self {
                declarations: vec![
                    declaration(
                        "private.open",
                        OperationClassV1::Open,
                        &[OperationGrantKindV1::LocalFileRead],
                    ),
                    declaration("private.project", OperationClassV1::RetainedProjection, &[]),
                    declaration(
                        "private.live",
                        OperationClassV1::LiveRead,
                        &[OperationGrantKindV1::LocalFileRead],
                    ),
                    declaration(
                        "private.query",
                        OperationClassV1::EngineExecution,
                        &[OperationGrantKindV1::LocalFileRead],
                    ),
                    declaration(
                        "private.generate",
                        OperationClassV1::Generation,
                        &[OperationGrantKindV1::OutputTransaction],
                    ),
                    declaration("private.control", OperationClassV1::Control, &[]),
                ],
                calls: Mutex::new(Vec::new()),
                commits: Mutex::new(Vec::new()),
                aborts: Mutex::new(Vec::new()),
                releases: Mutex::new(Vec::new()),
                fail_next_abort: AtomicBool::new(false),
                fail_next_release: AtomicBool::new(false),
                commit_gate: Mutex::new(None),
                next_operation: AtomicUsize::new(1),
            }
        }
    }

    impl FormatWorkerClient for FakeWorker {
        fn operation_declarations(&self) -> Vec<OperationDeclarationV1> {
            self.declarations.clone()
        }

        fn call(
            &self,
            request: HostOperationRequest,
            progress: &mut dyn FnMut(HostOperationProgress),
        ) -> Result<HostOperationOutcome, OperationFailureV1> {
            let operation_id = self.next_operation.fetch_add(1, Ordering::Relaxed) as u64;
            let grants = request
                .grants
                .into_iter()
                .map(|grant| match grant {
                    HostGrant::LocalFileRead(_) => OperationGrantKindV1::LocalFileRead,
                    HostGrant::LocalDirectoryRead { .. } => {
                        OperationGrantKindV1::LocalDirectoryRead
                    }
                    HostGrant::RemoteRead(_) => OperationGrantKindV1::RemoteRead,
                    HostGrant::OutputTransaction(_) => OperationGrantKindV1::OutputTransaction,
                    HostGrant::Helper { .. } => OperationGrantKindV1::Helper,
                    HostGrant::Spill(_) => OperationGrantKindV1::Spill,
                })
                .collect::<Vec<_>>();
            self.calls.lock().unwrap().push(ObservedCall {
                key: request.operation_key.clone(),
                owner: request.owner,
                grants,
                payload: request.private_request.clone(),
            });
            let progress_count = if request.private_request == b"progress-overflow" {
                MAX_RETAINED_PROGRESS_UPDATES + 1
            } else {
                1
            };
            for _ in 0..progress_count {
                progress(HostOperationProgress {
                    phase: "dispatch".into(),
                    completed: "1".into(),
                    total: Some("1".into()),
                });
            }
            let accounting = if request.operation_key == "private.open" {
                OperationAccountingV1 {
                    retained_reserved_bytes: "16".into(),
                    ..OperationAccountingV1::zero()
                }
            } else {
                OperationAccountingV1::zero()
            };
            let candidate = (request.operation_key == "private.open").then(|| CandidateAuditV1 {
                candidate_id: format!("candidate-{operation_id}"),
                current_arena_bytes: "8".into(),
                whole_subject_bytes: "16".into(),
                accounting_sha256: operation_accounting_sha256(&accounting),
            });
            Ok(HostOperationOutcome {
                operation_id,
                private_response: if candidate.is_some() {
                    br#"{"kind":"privateOverview"}"#.to_vec()
                } else {
                    request.private_request
                },
                accounting,
                candidate,
            })
        }

        fn commit_candidate(
            &self,
            operation_id: u64,
            audit: &CandidateAuditV1,
            claim_id: &str,
            session_id: &str,
        ) -> Result<CommitAcknowledgedV1, OperationFailureV1> {
            if let Some(gate) = self.commit_gate.lock().unwrap().clone() {
                gate.block();
                if gate.fail {
                    return Err(OperationFailureV1 {
                        code: OperationFailureCodeV1::WorkerLost,
                        subject: "commit".into(),
                    });
                }
            }
            self.commits
                .lock()
                .unwrap()
                .push((operation_id, claim_id.into()));
            Ok(CommitAcknowledgedV1 {
                candidate_id: audit.candidate_id.clone(),
                claim_id: claim_id.into(),
                session_id: session_id.into(),
                subject_id: format!("subject-{operation_id}"),
            })
        }

        fn abort_candidate(
            &self,
            operation_id: u64,
            candidate_id: &str,
        ) -> Result<(), OperationFailureV1> {
            if self.fail_next_abort.swap(false, Ordering::AcqRel) {
                return Err(OperationFailureV1 {
                    code: OperationFailureCodeV1::WorkerLost,
                    subject: "candidate".into(),
                });
            }
            self.aborts
                .lock()
                .unwrap()
                .push((operation_id, candidate_id.into()));
            Ok(())
        }

        fn release_subject(
            &self,
            operation_id: u64,
            subject_id: &str,
        ) -> Result<(), OperationFailureV1> {
            if self.fail_next_release.swap(false, Ordering::AcqRel) {
                return Err(OperationFailureV1 {
                    code: OperationFailureCodeV1::WorkerLost,
                    subject: "subject".into(),
                });
            }
            self.releases
                .lock()
                .unwrap()
                .push((operation_id, subject_id.into()));
            Ok(())
        }
    }

    fn declaration(
        key: &str,
        class: OperationClassV1,
        grants: &[OperationGrantKindV1],
    ) -> OperationDeclarationV1 {
        OperationDeclarationV1 {
            operation_key: key.into(),
            function_id: "parquet.open".into(),
            class,
            request_schema_sha256: Sha256Digest("1".repeat(64)),
            response_schema_sha256: Sha256Digest("2".repeat(64)),
            max_request_bytes: 1024,
            max_response_bytes: 1024,
            cancellable: true,
            requires_execution_permit: class == OperationClassV1::EngineExecution,
            required_grants: grants.to_vec(),
        }
    }

    fn payload(value: &[u8]) -> PrivateFormatPayload {
        PrivateFormatPayload::new(value.to_vec()).unwrap()
    }

    #[test]
    fn host_derives_class_window_owner_grants_and_opaque_session_run_lifecycle() {
        let workers = Arc::new(FormatWorkerRegistry::default());
        let fake = Arc::new(FakeWorker::new());
        workers
            .register_worker("test.worker".into(), fake.clone())
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(workers));
        let first = process.create_workbench("window-a").unwrap();
        let second = process.create_workbench("window-b").unwrap();
        let source = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(source.path(), b"source").unwrap();
        let opening = first
            .accept_open(
                "test.worker",
                default_operation_budget(),
                FormatOperationAuthority::default()
                    .with_local_file(File::open(source.path()).unwrap())
                    .unwrap(),
            )
            .unwrap();

        assert_eq!(
            first
                .dispatch_operation(
                    "private.open",
                    &FormatOperationTarget::Session {
                        session_id: opening.clone(),
                    },
                    payload(b"{}"),
                )
                .unwrap_err()
                .code,
            SelectedHostErrorCode::OwnerMismatch
        );
        let prepared = first
            .dispatch_operation(
                "private.open",
                &FormatOperationTarget::Opening {
                    open_request_id: opening.clone(),
                },
                payload(b"{}"),
            )
            .unwrap();
        assert_eq!(prepared.disposition, FormatOperationDisposition::Prepared);
        assert!(prepared.private_payload.is_none());
        assert_eq!(prepared.progress.len(), 1);
        assert_eq!(
            first
                .prepared_open(&opening)
                .unwrap()
                .private_payload
                .as_bytes(),
            br#"{"kind":"privateOverview"}"#
        );

        let published = first.commit_open(&opening).unwrap();
        assert_eq!(
            published.private_payload.as_bytes(),
            br#"{"kind":"privateOverview"}"#
        );
        assert_eq!(
            second
                .dispatch_operation(
                    "private.project",
                    &FormatOperationTarget::Session {
                        session_id: published.session_id.clone(),
                    },
                    payload(b"{}"),
                )
                .unwrap_err()
                .code,
            SelectedHostErrorCode::OwnerMismatch
        );

        let projected = first
            .dispatch_operation(
                "private.project",
                &FormatOperationTarget::Session {
                    session_id: published.session_id.clone(),
                },
                payload(br#"{"page":1}"#),
            )
            .unwrap();
        assert_eq!(
            projected.private_payload.unwrap().as_bytes(),
            br#"{"page":1}"#
        );
        let query = first
            .dispatch_operation(
                "private.query",
                &FormatOperationTarget::Session {
                    session_id: published.session_id.clone(),
                },
                payload(br#"{"sql":"select 1"}"#),
            )
            .unwrap();
        assert_eq!(query.disposition, FormatOperationDisposition::RunPublished);
        let retained_run = first
            .run(query.run_id.as_deref().unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(retained_run.session_id, published.session_id);
        fake.fail_next_release.store(true, Ordering::Release);
        assert_eq!(
            first.close_session(&published.session_id).unwrap_err().code,
            SelectedHostErrorCode::WorkerFailure
        );
        assert!(first.close_session(&published.session_id).unwrap());
        assert!(first.run(&retained_run.run_id).unwrap().is_some());
        assert!(first.discard_run(&retained_run.run_id).unwrap());

        let output = tempfile::tempdir().unwrap();
        let generation_id = first
            .accept_generation(
                "test.worker",
                default_operation_budget(),
                FormatOperationAuthority::default()
                    .with_output(File::open(output.path()).unwrap())
                    .unwrap(),
            )
            .unwrap();
        let generated = first
            .dispatch_operation(
                "private.generate",
                &FormatOperationTarget::Generation {
                    generation_id: generation_id.clone(),
                },
                payload(b"{}"),
            )
            .unwrap();
        assert_eq!(generated.disposition, FormatOperationDisposition::Complete);
        assert!(first.close_generation(&generation_id).unwrap());

        let calls = fake.calls.lock().unwrap();
        assert!(matches!(
            &calls[0].owner,
            OperationOwnerV1::Opening { window_id, .. } if window_id == "window-a"
        ));
        assert_eq!(calls[0].grants, [OperationGrantKindV1::LocalFileRead]);
        assert!(matches!(
            &calls[1].owner,
            OperationOwnerV1::Session { window_id, .. } if window_id == "window-a"
        ));
        assert!(calls[1].grants.is_empty());
        let commits = fake.commits.lock().unwrap();
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].0, 1);
        assert!(commits[0].1.starts_with("claim-"));
        assert_eq!(
            fake.releases.lock().unwrap().as_slice(),
            &[(1, "subject-1".into())]
        );
    }

    #[test]
    fn registry_and_payload_bounds_fail_before_worker_dispatch() {
        let workers = Arc::new(FormatWorkerRegistry::default());
        let mut empty = FakeWorker::new();
        empty.declarations.clear();
        assert_eq!(
            workers
                .register_worker("empty.worker".into(), Arc::new(empty))
                .unwrap_err()
                .code,
            SelectedHostErrorCode::InvalidCatalog
        );
        let first = Arc::new(FakeWorker::new());
        workers
            .register_worker("test.worker".into(), first.clone())
            .unwrap();
        assert_eq!(
            workers
                .register_worker("test.worker".into(), first.clone())
                .unwrap_err()
                .code,
            SelectedHostErrorCode::DuplicateWorker
        );
        assert_eq!(
            workers
                .register_worker("second.worker".into(), Arc::new(FakeWorker::new()))
                .unwrap_err()
                .code,
            SelectedHostErrorCode::DuplicateOperation
        );
        assert_eq!(
            PrivateFormatPayload::new(vec![0; MAX_OPERATION_PRIVATE_PAYLOAD_BYTES as usize + 1])
                .unwrap_err()
                .code,
            SelectedHostErrorCode::PayloadTooLarge
        );
        assert!(first.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn failed_open_setup_resets_the_owner_and_aborts_a_late_candidate() {
        let workers = Arc::new(FormatWorkerRegistry::default());
        let fake = Arc::new(FakeWorker::new());
        workers
            .register_worker("test.worker".into(), fake.clone())
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(workers));
        let workbench = process.create_workbench("window-a").unwrap();
        let missing_grant = workbench
            .accept_open(
                "test.worker",
                default_operation_budget(),
                FormatOperationAuthority::default(),
            )
            .unwrap();
        for _ in 0..2 {
            assert_eq!(
                workbench
                    .dispatch_operation(
                        "private.open",
                        &FormatOperationTarget::Opening {
                            open_request_id: missing_grant.clone(),
                        },
                        payload(b"{}"),
                    )
                    .unwrap_err()
                    .code,
                SelectedHostErrorCode::InvalidAuthority
            );
        }
        assert!(fake.calls.lock().unwrap().is_empty());

        let source = tempfile::NamedTempFile::new().unwrap();
        let opening = workbench
            .accept_open(
                "test.worker",
                default_operation_budget(),
                FormatOperationAuthority::default()
                    .with_local_file(File::open(source.path()).unwrap())
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(
            workbench
                .dispatch_operation(
                    "private.open",
                    &FormatOperationTarget::Opening {
                        open_request_id: opening.clone(),
                    },
                    payload(b"progress-overflow"),
                )
                .unwrap_err()
                .code,
            SelectedHostErrorCode::CapacityExceeded
        );
        assert_eq!(
            fake.aborts.lock().unwrap().as_slice(),
            &[(1, "candidate-1".into())]
        );
        let prepared = workbench
            .dispatch_operation(
                "private.open",
                &FormatOperationTarget::Opening {
                    open_request_id: opening.clone(),
                },
                payload(b"{}"),
            )
            .unwrap();
        assert_eq!(prepared.disposition, FormatOperationDisposition::Prepared);
        fake.fail_next_abort.store(true, Ordering::Release);
        assert_eq!(
            workbench.abort_open(&opening).unwrap_err().code,
            SelectedHostErrorCode::WorkerFailure
        );
        assert!(workbench.prepared_open(&opening).is_ok());
        assert!(workbench.abort_open(&opening).unwrap());
        assert_eq!(fake.aborts.lock().unwrap().len(), 2);
    }

    #[test]
    fn window_shutdown_releases_published_and_prepared_worker_owners() {
        let workers = Arc::new(FormatWorkerRegistry::default());
        let fake = Arc::new(FakeWorker::new());
        workers
            .register_worker("test.worker".into(), fake.clone())
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(workers));
        let workbench = process.create_workbench("window-a").unwrap();
        let source = tempfile::NamedTempFile::new().unwrap();
        let authority = || {
            FormatOperationAuthority::default()
                .with_local_file(File::open(source.path()).unwrap())
                .unwrap()
        };

        let published_open = workbench
            .accept_open("test.worker", default_operation_budget(), authority())
            .unwrap();
        workbench
            .dispatch_operation(
                "private.open",
                &FormatOperationTarget::Opening {
                    open_request_id: published_open.clone(),
                },
                payload(b"{}"),
            )
            .unwrap();
        let session = workbench.commit_open(&published_open).unwrap();
        let pending_open = workbench
            .accept_open("test.worker", default_operation_budget(), authority())
            .unwrap();
        workbench
            .dispatch_operation(
                "private.open",
                &FormatOperationTarget::Opening {
                    open_request_id: pending_open,
                },
                payload(b"{}"),
            )
            .unwrap();
        let run = workbench
            .dispatch_operation(
                "private.query",
                &FormatOperationTarget::Session {
                    session_id: session.session_id.clone(),
                },
                payload(b"{}"),
            )
            .unwrap();
        let output = tempfile::tempdir().unwrap();
        let generation = workbench
            .accept_generation(
                "test.worker",
                default_operation_budget(),
                FormatOperationAuthority::default()
                    .with_output(File::open(output.path()).unwrap())
                    .unwrap(),
            )
            .unwrap();

        workbench.shutdown().unwrap();

        assert_eq!(
            fake.aborts.lock().unwrap().as_slice(),
            &[(2, "candidate-2".into())]
        );
        assert_eq!(
            fake.releases.lock().unwrap().as_slice(),
            &[(1, "subject-1".into())]
        );
        assert!(
            workbench
                .run(run.run_id.as_deref().unwrap())
                .unwrap()
                .is_none()
        );
        assert!(!workbench.close_generation(&generation).unwrap());
        workbench.shutdown().unwrap();
        assert_eq!(
            workbench
                .accept_open("test.worker", default_operation_budget(), authority())
                .unwrap_err()
                .code,
            SelectedHostErrorCode::OwnerMismatch
        );
        assert_eq!(
            workbench
                .dispatch_operation(
                    "private.project",
                    &FormatOperationTarget::Session {
                        session_id: session.session_id,
                    },
                    payload(b"{}"),
                )
                .unwrap_err()
                .code,
            SelectedHostErrorCode::OwnerMismatch
        );
    }

    #[test]
    fn publication_claim_rejects_late_cancel_lost_ack_and_closed_owner_completion() {
        fn prepared(
            window_id: &str,
        ) -> (
            Arc<FakeWorker>,
            Arc<Workbench>,
            String,
            tempfile::NamedTempFile,
        ) {
            let workers = Arc::new(FormatWorkerRegistry::default());
            let fake = Arc::new(FakeWorker::new());
            workers
                .register_worker("test.worker".into(), fake.clone())
                .unwrap();
            let process = Arc::new(ProcessWorkbenchRuntime::new(workers));
            let workbench = Arc::new(process.create_workbench(window_id).unwrap());
            let source = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(source.path(), b"source").unwrap();
            let opening = workbench
                .accept_open(
                    "test.worker",
                    default_operation_budget(),
                    FormatOperationAuthority::default()
                        .with_local_file(File::open(source.path()).unwrap())
                        .unwrap(),
                )
                .unwrap();
            workbench
                .dispatch_operation(
                    "private.open",
                    &FormatOperationTarget::Opening {
                        open_request_id: opening.clone(),
                    },
                    payload(b"{}"),
                )
                .unwrap();
            (fake, workbench, opening, source)
        }

        let (fake, workbench, opening, _source) = prepared("window-late-cancel");
        let gate = CommitGate::new(false);
        *fake.commit_gate.lock().unwrap() = Some(gate.clone());
        let committing = {
            let workbench = workbench.clone();
            let opening = opening.clone();
            std::thread::spawn(move || workbench.commit_open(&opening))
        };
        gate.wait_started();
        assert!(!workbench.abort_open(&opening).unwrap());
        gate.release();
        let session = committing.join().unwrap().unwrap();
        assert!(workbench.close_session(&session.session_id).unwrap());
        workbench.shutdown().unwrap();

        let (fake, workbench, opening, _source) = prepared("window-lost-ack");
        let gate = CommitGate::new(true);
        *fake.commit_gate.lock().unwrap() = Some(gate.clone());
        let committing = {
            let workbench = workbench.clone();
            let opening = opening.clone();
            std::thread::spawn(move || workbench.commit_open(&opening))
        };
        gate.wait_started();
        gate.release();
        assert_eq!(
            committing.join().unwrap().unwrap_err().code,
            SelectedHostErrorCode::WorkerFailure
        );
        assert_eq!(workbench.ownership_snapshot().openings, 0);
        assert_eq!(fake.aborts.lock().unwrap().len(), 1);
        workbench.shutdown().unwrap();

        let (fake, workbench, opening, _source) = prepared("window-closed-owner");
        let gate = CommitGate::new(false);
        *fake.commit_gate.lock().unwrap() = Some(gate.clone());
        let committing = {
            let workbench = workbench.clone();
            let opening = opening.clone();
            std::thread::spawn(move || workbench.commit_open(&opening))
        };
        gate.wait_started();
        let closing = {
            let workbench = workbench.clone();
            std::thread::spawn(move || workbench.shutdown())
        };
        while !workbench.ownership_snapshot().closed {
            std::thread::yield_now();
        }
        gate.release();
        assert_eq!(
            committing.join().unwrap().unwrap_err().code,
            SelectedHostErrorCode::OwnerMismatch
        );
        closing.join().unwrap().unwrap();
        assert_eq!(workbench.ownership_snapshot().openings, 0);
        assert_eq!(workbench.ownership_snapshot().sessions, 0);
        assert_eq!(fake.releases.lock().unwrap().len(), 1);
    }

    #[test]
    fn worker_failures_are_reduced_to_safe_host_codes() {
        let error: SelectedHostError = OperationFailureV1 {
            code: OperationFailureCodeV1::SourceRejected,
            subject: "/private/source/path".into(),
        }
        .into();
        assert_eq!(error.code, SelectedHostErrorCode::WorkerFailure);
        assert_eq!(error.subject, "SourceRejected");
        assert!(!error.subject.contains('/'));
    }
}
