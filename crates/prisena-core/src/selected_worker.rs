// Format-neutral selected Worker host. Concrete format behavior remains in
// Worker adapters; this module owns only Window-scoped request/display state.

pub mod application_preferences;
pub mod application_settings;
#[allow(dead_code)]
pub mod connection_registry;
pub mod open_budget_config;
#[path = "selected_source_authority.rs"]
mod source_authority;
#[path = "selected_workspace.rs"]
pub mod workspace_root;
pub use source_authority::{LocalSourceSelection, RemoteSourceSelection};

pub mod model {
    pub use prisena_model::{CommandResult, FileStamp, OpenBudgetPolicy};
}

pub use prisena_model::CommandResult;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use prisena_format_plugin_contract::grpc::valid_wire_id;
use prisena_format_plugin_contract::grpc_wire::{
    AckDisposition, CredentialAvailability, JobReference, JobState, OwnerKind, OwnerReference,
    ResultDisposition, ResultReference, SubmissionDisposition, SubmissionSnapshot,
    SupplyCredentialsRequest,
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
use crate::connection_registry::{AccessLease, SessionAccessIntent, SessionSourceAuthority};
use crate::source_authority::{DelegatedSource, ResolvedCredential};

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
pub enum WorkspaceSourceSelection {
    StandaloneFile {
        root_id: String,
        entry_id: String,
    },
    TableRoot {
        root_id: String,
        entry_id: String,
    },
    TableRootWithMetadata {
        root_id: String,
        root_entry_id: String,
        metadata_entry_id: String,
    },
}

#[derive(Clone)]
pub struct PendingCredentialResolution {
    job_id: String,
    readiness_nonce: String,
    source_reference: String,
    connection_revision: String,
    intent: SessionAccessIntent,
    route: RoutedOperation,
}

impl PendingCredentialResolution {
    pub fn intent(&self) -> SessionAccessIntent {
        self.intent.clone()
    }
}

impl std::fmt::Debug for PendingCredentialResolution {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("PendingCredentialResolution([REDACTED])")
    }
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
    source: Option<DelegatedSource>,
}

#[derive(Clone)]
struct JobRecord {
    route: RoutedOperation,
    submission_sequence: u64,
    retirable: bool,
    fetched_result: Option<HostJobResult>,
    result_validated: bool,
    session_id: Option<String>,
    source: Option<DelegatedSource>,
    credential_resolution_nonce: Option<String>,
}

struct DeliveredResult {
    route: RoutedOperation,
    result: HostJobResult,
    session_id: Option<String>,
    source: Option<DelegatedSource>,
}

#[derive(Clone)]
struct SessionRecord {
    route: RoutedOperation,
    opening_job_id: String,
    claimed: bool,
    source: DelegatedSource,
}

#[derive(Clone)]
struct SourceRecord {
    route: RoutedOperation,
    open_request_id: String,
    source: DelegatedSource,
}

#[derive(Default)]
struct WorkbenchState {
    prepared: BTreeMap<u64, PreparedRecord>,
    jobs: BTreeMap<String, JobRecord>,
    sessions: BTreeMap<String, SessionRecord>,
    delivered_results: BTreeMap<String, DeliveredResult>,
    sources: BTreeMap<String, SourceRecord>,
    revoked_connection_revisions: BTreeSet<String>,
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

    pub fn accept_local_source(
        &self,
        operation_key: &str,
        open_request_id: &str,
        selection: LocalSourceSelection<'_>,
    ) -> Result<String, SelectedHostError> {
        self.ensure_open()?;
        let route = self.process.workers.route(operation_key)?;
        ensure_open_route(&route)?;
        let reference = mint_private_identity("source")?;
        let source = DelegatedSource::local(reference.clone(), selection)?;
        self.install_source(open_request_id, route, source)?;
        Ok(reference)
    }

    pub fn accept_workspace_source(
        &self,
        operation_key: &str,
        open_request_id: &str,
        selection: WorkspaceSourceSelection,
    ) -> Result<String, SelectedHostError> {
        match selection {
            WorkspaceSourceSelection::StandaloneFile { root_id, entry_id } => {
                let entry = self.workspace.resolve_entry(&root_id, &entry_id)?;
                if entry.structural_kind != workspace_root::WorkspaceStructuralKind::File {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::InvalidAuthority,
                        "workspace-file",
                    ));
                }
                self.accept_local_source(
                    operation_key,
                    open_request_id,
                    LocalSourceSelection::StandaloneFile(&entry.path),
                )
            }
            WorkspaceSourceSelection::TableRoot { root_id, entry_id } => {
                let entry = self.workspace.resolve_entry(&root_id, &entry_id)?;
                if entry.structural_kind != workspace_root::WorkspaceStructuralKind::Directory {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::InvalidAuthority,
                        "workspace-table",
                    ));
                }
                self.accept_local_source(
                    operation_key,
                    open_request_id,
                    LocalSourceSelection::TableRoot(&entry.path),
                )
            }
            WorkspaceSourceSelection::TableRootWithMetadata {
                root_id,
                root_entry_id,
                metadata_entry_id,
            } => {
                let root = self.workspace.resolve_entry(&root_id, &root_entry_id)?;
                let metadata = self.workspace.resolve_entry(&root_id, &metadata_entry_id)?;
                if root.structural_kind != workspace_root::WorkspaceStructuralKind::Directory
                    || metadata.structural_kind != workspace_root::WorkspaceStructuralKind::File
                {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::InvalidAuthority,
                        "workspace-metadata",
                    ));
                }
                self.accept_local_source(
                    operation_key,
                    open_request_id,
                    LocalSourceSelection::TableRootWithMetadata {
                        root: &root.path,
                        metadata: &metadata.path,
                    },
                )
            }
        }
    }

    pub fn accept_remote_source(
        &self,
        operation_key: &str,
        open_request_id: &str,
        authority: Arc<SessionSourceAuthority>,
        selection: RemoteSourceSelection,
    ) -> Result<String, SelectedHostError> {
        self.ensure_open()?;
        let route = self.process.workers.route(operation_key)?;
        ensure_open_route(&route)?;
        let reference = mint_private_identity("source")?;
        let source = DelegatedSource::remote(reference.clone(), authority, selection)?;
        if source.connection_revision().is_some_and(|revision| {
            lock(&self.state)
                .ok()
                .is_some_and(|state| state.revoked_connection_revisions.contains(revision))
        }) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        self.install_source(open_request_id, route, source)?;
        Ok(reference)
    }

    fn install_source(
        &self,
        open_request_id: &str,
        route: RoutedOperation,
        source: DelegatedSource,
    ) -> Result<(), SelectedHostError> {
        if !valid_id(open_request_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "open-request",
            ));
        }
        let mut state = lock(&self.state)?;
        if source
            .connection_revision()
            .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        if self.closed.load(Ordering::Acquire)
            || state.sources.contains_key(open_request_id)
            || state
                .sources
                .values()
                .any(|record| record.source.source_reference() == source.source_reference())
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::RequestConflict,
                "source-authority",
            ));
        }
        state.sources.insert(
            open_request_id.into(),
            SourceRecord {
                route,
                open_request_id: open_request_id.into(),
                source,
            },
        );
        Ok(())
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
        let source = match target {
            FormatJobTarget::Opening { open_request_id } => {
                let record = lock(&self.state)?
                    .sources
                    .get(open_request_id)
                    .cloned()
                    .ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::InvalidAuthority,
                            "open-source",
                        )
                    })?;
                if record.open_request_id != *open_request_id
                    || record.route.declaration.operation_key != route.declaration.operation_key
                    || !same_worker_epoch(&record.route, &route)
                {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::OwnerMismatch,
                        "source-worker",
                    ));
                }
                Some(record.source)
            }
            FormatJobTarget::Session { session_id } => {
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
                Some(session.source)
            }
            FormatJobTarget::Generation { .. } => None,
        };
        if source
            .as_ref()
            .and_then(DelegatedSource::connection_revision)
            .is_some_and(|revision| {
                lock(&self.state)
                    .ok()
                    .is_some_and(|state| state.revoked_connection_revisions.contains(revision))
            })
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        let (owner, session_id) = owner_for_target(&self.window_id, target)?;
        let opening = matches!(target, FormatJobTarget::Opening { .. });
        let prepared = route.worker.prepare_job_with_policy(
            HostJobRequest {
                operation_key: operation_key.into(),
                owner: owner.clone(),
                session_id: session_id.clone(),
                private_request: private_payload.into_bytes(),
                source_reference: (!opening)
                    .then(|| {
                        source
                            .as_ref()
                            .map(|source| source.source_reference().to_owned())
                    })
                    .flatten(),
                connection_revision: (!opening)
                    .then(|| {
                        source
                            .as_ref()
                            .and_then(DelegatedSource::connection_revision)
                            .map(str::to_owned)
                    })
                    .flatten(),
                source_authority: opening
                    .then(|| source.as_ref().map(DelegatedSource::wire))
                    .flatten(),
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
        if source
            .as_ref()
            .and_then(DelegatedSource::connection_revision)
            .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
        {
            drop(state);
            let worker = Arc::clone(&route.worker);
            let submission = prepared.submission().clone();
            std::thread::spawn(move || {
                let _ = worker.cancel_job(Some(submission), None);
            });
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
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
                    source,
                },
            )
            .is_some()
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::CapacityExceeded,
                "submission",
            ));
        }
        if let FormatJobTarget::Opening { open_request_id } = target {
            state.sources.remove(open_request_id);
        }
        Ok(sequence)
    }

    pub fn submit_prepared(&self, sequence: u64) -> Result<FormatJobSubmission, SelectedHostError> {
        self.ensure_open()?;
        let record = {
            let state = lock(&self.state)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "window-closed",
                ));
            }
            let record = state.prepared.get(&sequence).cloned().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "submission")
            })?;
            ensure_source_not_revoked(record.source.as_ref(), &state.revoked_connection_revisions)?;
            record
        };
        let submitted = match record.route.worker.submit_prepared(&record.prepared) {
            Ok(submitted) => submitted,
            Err(error) => {
                if error != WorkerConnectionError::ControlTimeout {
                    lock(&self.state)?.prepared.remove(&sequence);
                }
                return Err(error.into());
            }
        };
        let mut state = lock(&self.state)?;
        let revoked = record
            .source
            .as_ref()
            .and_then(DelegatedSource::connection_revision)
            .is_some_and(|revision| state.revoked_connection_revisions.contains(revision));
        if self.closed.load(Ordering::Acquire) || revoked || !state.prepared.contains_key(&sequence)
        {
            state.prepared.remove(&sequence);
            drop(state);
            let worker = Arc::clone(&record.route.worker);
            let submission = submitted.submission.clone();
            let job = submitted.job.clone();
            std::thread::spawn(move || {
                let _ = worker.cancel_job(Some(submission), job);
            });
            return Err(SelectedHostError::new(
                if revoked {
                    SelectedHostErrorCode::PermissionDenied
                } else {
                    SelectedHostErrorCode::InvalidState
                },
                if revoked {
                    "connection-revoked"
                } else {
                    "window-closed"
                },
            ));
        }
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
        let record = {
            let state = lock(&self.state)?;
            let record = state.prepared.get(&sequence).cloned().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "submission")
            })?;
            ensure_source_not_revoked(record.source.as_ref(), &state.revoked_connection_revisions)?;
            record
        };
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
            ensure_source_not_revoked(record.source.as_ref(), &state.revoked_connection_revisions)?;
            state.jobs.entry(job_id).or_insert(JobRecord {
                route: record.route,
                submission_sequence: sequence,
                retirable,
                fetched_result: None,
                result_validated: false,
                session_id: record.session_id,
                source: record.source,
                credential_resolution_nonce: None,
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
        if !state.jobs.contains_key(job_id)
            || record
                .source
                .as_ref()
                .and_then(DelegatedSource::connection_revision)
                .is_some_and(|revision| state.revoked_connection_revisions.contains(revision))
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "source-fenced",
            ));
        }
        if snapshot.as_ref().is_some_and(snapshot_is_retirable)
            && let Some(job) = state.jobs.get_mut(job_id)
        {
            job.retirable = true;
        }
        Ok(snapshot)
    }

    pub fn begin_credential_resolution(
        &self,
        job_id: &str,
    ) -> Result<Option<PendingCredentialResolution>, SelectedHostError> {
        let Some(snapshot) = self.poll_job(job_id)? else {
            return Ok(None);
        };
        let Some(request) = snapshot.credential_request else {
            return Ok(None);
        };
        let readiness_nonce = request
            .readiness_nonce
            .filter(|value| valid_id(value))
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidIdentity, "credential-ready")
            })?;
        let source_reference = request
            .source_reference
            .filter(|value| valid_id(value))
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidIdentity, "source-reference")
            })?;
        let connection_revision = request
            .connection_revision
            .filter(|value| valid_id(value))
            .ok_or_else(|| {
                SelectedHostError::new(
                    SelectedHostErrorCode::InvalidIdentity,
                    "connection-revision",
                )
            })?;
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire)
            || state
                .revoked_connection_revisions
                .contains(&connection_revision)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        let job = state.jobs.get_mut(job_id).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "credential-job")
        })?;
        let source = job.source.as_ref().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "credential-source")
        })?;
        if source.source_reference() != source_reference
            || source.connection_revision() != Some(connection_revision.as_str())
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "credential-source",
            ));
        }
        if job.credential_resolution_nonce.as_deref() == Some(readiness_nonce.as_str()) {
            return Ok(None);
        }
        let intent = source.credential_intent().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "credential-source")
        })?;
        job.credential_resolution_nonce = Some(readiness_nonce.clone());
        Ok(Some(PendingCredentialResolution {
            job_id: job_id.into(),
            readiness_nonce,
            source_reference,
            connection_revision,
            intent,
            route: job.route.clone(),
        }))
    }

    pub fn supply_resolved_credentials(
        &self,
        pending: PendingCredentialResolution,
        lease: AccessLease,
    ) -> Result<AckDisposition, SelectedHostError> {
        let source = self.validate_pending_credential(&pending)?;
        let resolved = source.resolve_credential(&lease)?;
        self.supply_credential_request(
            pending,
            CredentialAvailability::Available,
            Some(resolved),
            None,
        )
    }

    pub fn supply_unavailable_credentials(
        &self,
        pending: PendingCredentialResolution,
        unavailable_code: &str,
    ) -> Result<AckDisposition, SelectedHostError> {
        if !valid_id(unavailable_code) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "credential-availability",
            ));
        }
        self.validate_pending_credential(&pending)?;
        self.supply_credential_request(
            pending,
            CredentialAvailability::Unavailable,
            None,
            Some(unavailable_code.into()),
        )
    }

    fn validate_pending_credential(
        &self,
        pending: &PendingCredentialResolution,
    ) -> Result<DelegatedSource, SelectedHostError> {
        self.ensure_open()?;
        let state = lock(&self.state)?;
        if state
            .revoked_connection_revisions
            .contains(&pending.connection_revision)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        let job = state.jobs.get(&pending.job_id).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "credential-job")
        })?;
        if !same_worker_epoch(&job.route, &pending.route)
            || job.credential_resolution_nonce.as_deref() != Some(pending.readiness_nonce.as_str())
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "credential-readiness",
            ));
        }
        let source = job.source.clone().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "credential-source")
        })?;
        if source.source_reference() != pending.source_reference
            || source.connection_revision() != Some(pending.connection_revision.as_str())
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "credential-source",
            ));
        }
        Ok(source)
    }

    fn supply_credential_request(
        &self,
        pending: PendingCredentialResolution,
        availability: CredentialAvailability,
        resolved: Option<ResolvedCredential>,
        unavailable_code: Option<String>,
    ) -> Result<AckDisposition, SelectedHostError> {
        self.validate_pending_credential(&pending)?;
        let request = SupplyCredentialsRequest {
            context: None,
            job: Some(JobReference {
                job_id: Some(pending.job_id.clone()),
            }),
            readiness_nonce: Some(pending.readiness_nonce.clone()),
            source_reference: Some(pending.source_reference.clone()),
            connection_revision: Some(pending.connection_revision.clone()),
            credential_generation: (availability == CredentialAvailability::Available)
                .then(|| mint_private_identity("generation"))
                .transpose()?,
            availability: availability as i32,
            material: resolved.map(|resolved| resolved.material),
            unavailable_code,
        };
        let disposition = pending.route.worker.supply_credentials(request)?;
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        if state
            .revoked_connection_revisions
            .contains(&pending.connection_revision)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        if let Some(job) = state.jobs.get_mut(&pending.job_id)
            && job.credential_resolution_nonce.as_deref() == Some(pending.readiness_nonce.as_str())
        {
            job.credential_resolution_nonce = None;
        }
        Ok(disposition)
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
        {
            let state = lock(&self.state)?;
            if let Some(delivered) = state.delivered_results.get(job_id) {
                ensure_source_not_revoked(
                    delivered.source.as_ref(),
                    &state.revoked_connection_revisions,
                )?;
                return Ok(Some(delivered.result.clone()));
            }
            if let Some(job) = state.jobs.get(job_id)
                && let Some(result) = &job.fetched_result
            {
                ensure_source_not_revoked(
                    job.source.as_ref(),
                    &state.revoked_connection_revisions,
                )?;
                return Ok(Some(result.clone()));
            }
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
                        let source = record.source.clone().ok_or_else(|| {
                            SelectedHostError::new(
                                SelectedHostErrorCode::InvalidAuthority,
                                "published-source",
                            )
                        })?;
                        state.sessions.insert(
                            session_id,
                            SessionRecord {
                                route: record.route.clone(),
                                opening_job_id: job_id.into(),
                                claimed: false,
                                source,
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
        ensure_source_not_revoked(record.source.as_ref(), &state.revoked_connection_revisions)?;
        if let Some(job) = state.jobs.get_mut(job_id) {
            job.fetched_result = Some(result.clone());
            job.result_validated = false;
        }
        Ok(Some(result))
    }

    pub fn validate_fetched_result(&self, job_id: &str) -> Result<(), SelectedHostError> {
        let mut state = lock(&self.state)?;
        let source = state
            .jobs
            .get(job_id)
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?
            .source
            .clone();
        ensure_source_not_revoked(source.as_ref(), &state.revoked_connection_revisions)?;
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
        {
            let state = lock(&self.state)?;
            ensure_source_not_revoked(record.source.as_ref(), &state.revoked_connection_revisions)?;
        }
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
        {
            let state = lock(&self.state)?;
            ensure_source_not_revoked(record.source.as_ref(), &state.revoked_connection_revisions)?;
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
                    source: record.source.clone(),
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
        {
            let state = lock(&self.state)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "window-closed",
                ));
            }
            let session = state.sessions.get(session_id).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session")
            })?;
            if !session.claimed || !same_worker_epoch(&session.route, &route) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "session-worker",
                ));
            }
        }
        let bytes = route.worker.project_retained(
            operation_key,
            session_id.into(),
            private_payload.into_bytes(),
        )?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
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

    pub fn revoke_connection_revision(
        &self,
        connection_revision: &str,
    ) -> Result<usize, SelectedHostError> {
        if !valid_id(connection_revision) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "connection-revision",
            ));
        }
        let workers = {
            let mut state = lock(&self.state)?;
            state
                .revoked_connection_revisions
                .insert(connection_revision.into());
            let mut workers = Vec::<Arc<WorkerConnection>>::new();
            for record in state.sources.values() {
                if record.source.connection_revision() == Some(connection_revision)
                    && !workers
                        .iter()
                        .any(|worker| Arc::ptr_eq(worker, &record.route.worker))
                {
                    workers.push(Arc::clone(&record.route.worker));
                }
            }
            for record in state.prepared.values() {
                if record
                    .source
                    .as_ref()
                    .and_then(DelegatedSource::connection_revision)
                    == Some(connection_revision)
                    && !workers
                        .iter()
                        .any(|worker| Arc::ptr_eq(worker, &record.route.worker))
                {
                    workers.push(Arc::clone(&record.route.worker));
                }
            }
            for session in state.sessions.values() {
                if session.source.connection_revision() == Some(connection_revision)
                    && !workers
                        .iter()
                        .any(|worker| Arc::ptr_eq(worker, &session.route.worker))
                {
                    workers.push(Arc::clone(&session.route.worker));
                }
            }
            for job in state.jobs.values_mut() {
                if job
                    .source
                    .as_ref()
                    .and_then(DelegatedSource::connection_revision)
                    == Some(connection_revision)
                {
                    job.credential_resolution_nonce = None;
                    if !workers
                        .iter()
                        .any(|worker| Arc::ptr_eq(worker, &job.route.worker))
                    {
                        workers.push(Arc::clone(&job.route.worker));
                    }
                }
            }
            for result in state.delivered_results.values() {
                if result
                    .source
                    .as_ref()
                    .and_then(DelegatedSource::connection_revision)
                    == Some(connection_revision)
                    && !workers
                        .iter()
                        .any(|worker| Arc::ptr_eq(worker, &result.route.worker))
                {
                    workers.push(Arc::clone(&result.route.worker));
                }
            }
            workers
        };
        let mut first_error = None;
        for worker in &workers {
            let outcome = mint_private_identity("revoke").and_then(|nonce| {
                worker
                    .revoke_connection_revision(connection_revision.into(), nonce)
                    .map(|_| ())
                    .map_err(SelectedHostError::from)
            });
            if let Err(error) = outcome
                && first_error.is_none()
            {
                first_error = Some(error);
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        Ok(workers.len())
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
            state.sources.clear();
        }
        self.process.release_window(&self.window_id);
        Ok(())
    }

    pub fn fence(&self) {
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
                    source: record.source.clone(),
                    credential_resolution_nonce: None,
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

fn ensure_open_route(route: &RoutedOperation) -> Result<(), SelectedHostError> {
    if route.declaration.class == OperationClassV1::Open {
        Ok(())
    } else {
        Err(SelectedHostError::new(
            SelectedHostErrorCode::InvalidAuthority,
            "source-operation",
        ))
    }
}

fn ensure_source_not_revoked(
    source: Option<&DelegatedSource>,
    revoked: &BTreeSet<String>,
) -> Result<(), SelectedHostError> {
    if source
        .and_then(DelegatedSource::connection_revision)
        .is_some_and(|revision| revoked.contains(revision))
    {
        Err(SelectedHostError::new(
            SelectedHostErrorCode::PermissionDenied,
            "connection-revoked",
        ))
    } else {
        Ok(())
    }
}

fn mint_private_identity(prefix: &str) -> Result<String, SelectedHostError> {
    let mut random = [0u8; 18];
    getrandom::fill(&mut random)
        .map_err(|_| SelectedHostError::new(SelectedHostErrorCode::WorkerFailure, "identity"))?;
    let mut identity = String::with_capacity(prefix.len() + 1 + random.len() * 2);
    identity.push_str(prefix);
    identity.push('-');
    for byte in random {
        use std::fmt::Write as _;
        write!(&mut identity, "{byte:02x}").expect("writing to String cannot fail");
    }
    Ok(identity)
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
    use std::path::Path;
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
    use crate::application_settings::{
        Addressing, ConnectionEndpoint, NativeSettings, RegionBinding, SettingsStartup,
        TransportSecurity,
    };
    use crate::connection_registry::{
        AccessIntent, ConnectionAuthority, ConnectionChangeIntent, ConnectionMutationOutcome,
        ConnectionMutationTarget, CredentialSourceIntent, RegistryDerivedTarget,
    };

    struct WorkspaceRecognizer;
    struct BoundWorkspaceRecognizer;

    impl workspace_root::WorkspaceFormatRecognizer for WorkspaceRecognizer {
        fn bind_local_root(
            &self,
            _root: &Path,
        ) -> Result<Arc<dyn workspace_root::BoundWorkspaceFormatRecognizer>, String> {
            Ok(Arc::new(BoundWorkspaceRecognizer))
        }
    }

    impl workspace_root::BoundWorkspaceFormatRecognizer for BoundWorkspaceRecognizer {
        fn recognize(
            &self,
            candidate_relative_path: &Path,
        ) -> workspace_root::WorkspaceFormatRecognition {
            if candidate_relative_path
                .extension()
                .is_some_and(|extension| extension == "test")
            {
                workspace_root::WorkspaceFormatRecognition::Candidate {
                    format_id: "parquet".into(),
                }
            } else {
                workspace_root::WorkspaceFormatRecognition::NotTarget
            }
        }
    }

    fn frozen_policy() -> FrozenHostJobPolicy {
        FrozenHostJobPolicy::new(
            0,
            WorkerJobSettingsV1::default(),
            WorkerOpenReadPolicyV1::default(),
        )
        .unwrap()
    }

    fn bound_remote_source() -> (Arc<SessionSourceAuthority>, String) {
        let directory = tempfile::tempdir().unwrap();
        let settings = match NativeSettings::open(directory.path()).unwrap() {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("isolated settings start empty"),
        };
        let mut authority = ConnectionAuthority::new(settings);
        let created = authority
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
            .unwrap();
        let ConnectionMutationOutcome::Applied(created) = created else {
            panic!("anonymous connection is applied directly")
        };
        let ConnectionMutationTarget::Connection {
            connection_id,
            connection_revision,
            ..
        } = created.target
        else {
            panic!("connection mutation returns identities")
        };
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: connection_id.clone(),
                display_name: "Remote root".into(),
                bucket: "bucket".into(),
                prefix: String::new(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .unwrap();
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("mount is applied directly")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("mount mutation returns identity")
        };
        let source = authority
            .bind_session_source(AccessIntent {
                connection_id,
                connection_revision: connection_revision.clone(),
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .unwrap();
        (Arc::new(source), connection_revision)
    }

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
    fn accepted_workspace_source_survives_refresh_and_remove_but_not_another_window() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker("worker-source", 1);
        registry
            .register_connection("test.parquet.worker".into(), Arc::clone(&worker))
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = process.create_workbench("window-source").unwrap();
        let peer = process.create_workbench("window-peer").unwrap();
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("selected.test"), b"selected").unwrap();
        let root = workbench
            .workspace()
            .bind_local(directory.path().to_path_buf(), &WorkspaceRecognizer)
            .unwrap();
        let first = workbench
            .workspace()
            .list(&root.root_id, None, None, None)
            .unwrap();
        let entry_id = first
            .items
            .iter()
            .find(|entry| entry.name == "selected.test")
            .unwrap()
            .entry_id
            .clone();
        workbench
            .accept_workspace_source(
                "lifecycle.open",
                "open-source",
                WorkspaceSourceSelection::StandaloneFile {
                    root_id: root.root_id.clone(),
                    entry_id,
                },
            )
            .unwrap();

        workbench
            .workspace()
            .list(&root.root_id, None, None, None)
            .unwrap();
        assert!(workbench.workspace().remove(&root.root_id).unwrap());
        let peer_error = peer
            .prepare_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: "open-source".into(),
                },
                PrivateFormatPayload::new(Vec::new()).unwrap(),
                frozen_policy(),
            )
            .unwrap_err();
        assert_eq!(peer_error.code, SelectedHostErrorCode::InvalidAuthority);

        let sequence = workbench
            .prepare_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: "open-source".into(),
                },
                PrivateFormatPayload::new(Vec::new()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let submitted = workbench.submit_prepared(sequence).unwrap();
        assert_eq!(submitted.disposition, SubmissionDisposition::Accepted);
        assert!(submitted.job_id.is_some());

        workbench.fence();
        peer.fence();
        let _ = workbench.shutdown();
        let _ = peer.shutdown();
        let _ = worker.shutdown();
        let _ = runtime.join();
    }

    #[test]
    fn accepted_source_reference_cannot_cross_a_worker_epoch() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (old_worker, old_runtime) = connected_worker("worker-source-old", 1);
        registry
            .register_connection("test.parquet.worker".into(), Arc::clone(&old_worker))
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-source-epoch").unwrap();
        let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
        workbench
            .accept_local_source(
                "lifecycle.open",
                "open-old-epoch",
                LocalSourceSelection::StandaloneFile(&executable),
            )
            .unwrap();

        old_worker.abort();
        let (new_worker, new_runtime) = connected_worker("worker-source-new", 2);
        registry
            .register_connection("test.parquet.worker".into(), Arc::clone(&new_worker))
            .unwrap();
        let error = workbench
            .prepare_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: "open-old-epoch".into(),
                },
                PrivateFormatPayload::new(Vec::new()).unwrap(),
                frozen_policy(),
            )
            .unwrap_err();
        assert_eq!(error.code, SelectedHostErrorCode::OwnerMismatch);
        assert_eq!(error.subject, "source-worker");

        workbench.fence();
        let _ = workbench.shutdown();
        let _ = new_worker.shutdown();
        let _ = old_runtime.join();
        let _ = new_runtime.join();
    }

    #[test]
    fn revision_revocation_fences_a_prepared_open_before_submit() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker("worker-prepared-revoke", 1);
        registry
            .register_connection("test.parquet.worker".into(), Arc::clone(&worker))
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = process.create_workbench("window-prepared-revoke").unwrap();
        let (authority, revision) = bound_remote_source();
        workbench
            .accept_remote_source(
                "lifecycle.open",
                "open-prepared-revoke",
                authority,
                RemoteSourceSelection::Object {
                    relative_key: "data.parquet".into(),
                },
            )
            .unwrap();
        let sequence = workbench
            .prepare_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: "open-prepared-revoke".into(),
                },
                PrivateFormatPayload::new(Vec::new()).unwrap(),
                frozen_policy(),
            )
            .unwrap();

        assert_eq!(workbench.revoke_connection_revision(&revision).unwrap(), 1);
        let error = workbench.submit_prepared(sequence).unwrap_err();
        assert_eq!(error.code, SelectedHostErrorCode::PermissionDenied);
        assert_eq!(error.subject, "connection-revoked");

        workbench.fence();
        let _ = workbench.shutdown();
        let _ = worker.shutdown();
        let _ = runtime.join();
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
                source: DelegatedSource::local(
                    "source-reused".into(),
                    LocalSourceSelection::StandaloneFile(
                        &std::env::current_exe().unwrap().canonicalize().unwrap(),
                    ),
                )
                .unwrap(),
            },
        );

        old_worker.abort();
        let (new_worker, new_runtime) = connected_worker("worker-epoch-new", 2);
        registry
            .register_connection("test.parquet.worker".into(), Arc::clone(&new_worker))
            .unwrap();

        let policy = frozen_policy();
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
                revoke_reply_delay: None,
                revoke_reply_nonce_override: None,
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
