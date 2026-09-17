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
    InspectionTargetKindV1, MAX_OPERATION_PRIVATE_PAYLOAD_BYTES, OperationClassV1,
    OperationDeclarationV1, QueryImplementationDeclarationV1, QueryRunEnvelopeV1,
    QuerySettingsSnapshotV1, QuerySourceBindingKindV1, WorkerJobSettingsV1,
    default_query_settings_v1, validate_query_run_envelope_v1, validate_worker_job_settings_v1,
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

const MAX_SQL_DRAFT_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionReferenceKind {
    File,
    Run,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionPresentationState {
    Live,
    Lost,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostSessionAttachment {
    pub session_handle: String,
    pub worker: WorkerPresentationBinding,
    pub source_reference: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionPresentationRecord {
    pub attachment: HostSessionAttachment,
    pub state: SessionPresentationState,
    pub private_overview: PrivateFormatPayload,
    pub sql_draft: String,
    pub validated_route_intent: Option<PrivateFormatPayload>,
    pub latest_run_id: Option<String>,
    pub file_references: u32,
    pub run_references: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReopenPresentationSeed {
    pub open_request_id: String,
    pub source_reference: String,
    pub sql_draft: String,
    pub requested_route_intent: Option<PrivateFormatPayload>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormatResultReceipt {
    pub disposition: AckDisposition,
    pub attachment: Option<HostSessionAttachment>,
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
    Session { session_handle: String },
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

/// Safe presentation correlation for one exact admitted Worker epoch.
///
/// These references can be shown to the renderer, but they are not routing
/// authority. Native dispatch still resolves a Window-owned Host Session
/// Handle and its private Worker Session identity.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerPresentationBinding {
    pub worker_group_id: String,
    pub entry_reference: String,
    pub epoch_reference: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeliveredQueryRun {
    pub job_id: String,
    pub session_handle: String,
    pub worker: WorkerPresentationBinding,
    pub envelope: QueryRunEnvelopeV1,
}

#[derive(Clone)]
struct RoutedOperation {
    worker: WorkerPresentationBinding,
    declaration: OperationDeclarationV1,
    connection: Arc<WorkerConnection>,
}

fn same_worker_epoch(left: &RoutedOperation, right: &RoutedOperation) -> bool {
    left.worker == right.worker && Arc::ptr_eq(&left.connection, &right.connection)
}

struct WorkerRegistryState {
    workers: BTreeMap<String, RegisteredWorker>,
    operations: BTreeMap<(String, String), RoutedOperation>,
    inspection_owners: BTreeMap<InspectionTargetKindV1, String>,
    policy_revision: u64,
    policy_settings: WorkerJobSettingsV1,
    applied_policy_revision: Option<u64>,
    policy_constraint: Option<WorkerJobPolicyConstraint>,
}

struct RegisteredWorker {
    binding: WorkerPresentationBinding,
    connection: Arc<WorkerConnection>,
}

impl Default for WorkerRegistryState {
    fn default() -> Self {
        Self {
            workers: BTreeMap::new(),
            operations: BTreeMap::new(),
            inspection_owners: BTreeMap::new(),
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
        entry_reference: String,
        epoch_reference: String,
        connection: Arc<WorkerConnection>,
    ) -> Result<(), SelectedHostError> {
        if !valid_id(&worker_group_id)
            || !valid_id(&entry_reference)
            || !valid_id(&epoch_reference)
            || !connection.is_live()
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "worker-group",
            ));
        }
        let binding = WorkerPresentationBinding {
            worker_group_id: worker_group_id.clone(),
            entry_reference,
            epoch_reference,
        };
        let declarations = connection
            .operation_declarations()
            .cloned()
            .collect::<Vec<_>>();
        let inspection_target_kinds = connection.inspection_target_kinds().collect::<Vec<_>>();
        if declarations.is_empty() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidCatalog,
                "worker-catalog",
            ));
        }
        let mut state = lock(&self.state)?;
        if let Some(existing) = state.workers.get(&worker_group_id) {
            if Arc::ptr_eq(&existing.connection, &connection) {
                return if existing.binding == binding {
                    Ok(())
                } else {
                    Err(SelectedHostError::new(
                        SelectedHostErrorCode::RequestConflict,
                        "worker-epoch-binding",
                    ))
                };
            }
            if existing.connection.is_live() {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::DuplicateWorker,
                    "worker-group",
                ));
            }
            state.workers.remove(&worker_group_id);
            state
                .operations
                .retain(|_, route| route.worker.worker_group_id != worker_group_id);
            state
                .inspection_owners
                .retain(|_, owner| owner != &worker_group_id);
        }
        if inspection_target_kinds.iter().any(|target| {
            state
                .inspection_owners
                .get(target)
                .is_some_and(|owner| owner != &worker_group_id)
        }) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::DuplicateWorker,
                "inspection-owner",
            ));
        }
        let existing_workers_are_current = state.workers.is_empty()
            || state.applied_policy_revision == Some(state.policy_revision);
        connection
            .apply_worker_job_settings(state.policy_revision, state.policy_settings)
            .map_err(SelectedHostError::from)?;
        for declaration in declarations {
            state.operations.insert(
                (worker_group_id.clone(), declaration.operation_key.clone()),
                RoutedOperation {
                    worker: binding.clone(),
                    declaration,
                    connection: Arc::clone(&connection),
                },
            );
        }
        for target in inspection_target_kinds {
            state
                .inspection_owners
                .insert(target, worker_group_id.clone());
        }
        state.workers.insert(
            worker_group_id,
            RegisteredWorker {
                binding,
                connection,
            },
        );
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
            state
                .workers
                .values()
                .map(|worker| Arc::clone(&worker.connection))
                .collect::<Vec<_>>()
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
        let mut routes = state
            .operations
            .values()
            .filter(|route| route.declaration.operation_key == operation_key);
        let route = routes.next()?;
        if routes.next().is_some() {
            return None;
        }
        Some(FormatOperationDescriptor {
            worker_group_id: route.worker.worker_group_id.clone(),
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
        let mut routes = state
            .operations
            .values()
            .filter(|route| route.declaration.operation_key == operation_key);
        let route = routes.next().cloned().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::UnknownOperation, "operation")
        })?;
        if routes.next().is_some() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::DuplicateOperation,
                "qualified-operation",
            ));
        }
        if route.connection.is_live() {
            Ok(route)
        } else {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerEpochFailed,
                "worker",
            ))
        }
    }

    fn route_session_query(
        &self,
        worker_group_id: &str,
        target_kind: InspectionTargetKindV1,
        function_id: &str,
    ) -> Result<RoutedOperation, SelectedHostError> {
        let state = lock(&self.state)?;
        if state.applied_policy_revision != Some(state.policy_revision) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "worker-job-policy-pending",
            ));
        }
        if state
            .inspection_owners
            .get(&target_kind)
            .map(String::as_str)
            != Some(worker_group_id)
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::OwnerMismatch,
                "inspection-owner",
            ));
        }
        let mut routes = state.operations.values().filter(|route| {
            route.worker.worker_group_id == worker_group_id
                && route.declaration.function_id == function_id
                && route.declaration.query.as_ref().is_some_and(|query| {
                    query.default_for_owned_session
                        && query.accepted_target_kinds.contains(&target_kind)
                        && query
                            .source_binding_kinds
                            .contains(&QuerySourceBindingKindV1::OwnedSessionRevision)
                })
        });
        let route = routes.next().cloned().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::UnknownOperation, "session-query")
        })?;
        if routes.next().is_some() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidCatalog,
                "session-query-overlap",
            ));
        }
        if route.connection.is_live() {
            Ok(route)
        } else {
            Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerEpochFailed,
                "session-owner",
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
    worker_session_id: Option<String>,
    session_handle: Option<String>,
    open_request_id: Option<String>,
    source: Option<DelegatedSource>,
    query_settings: Option<QuerySettingsSnapshotV1>,
    job_policy: prisena_format_plugin_contract::WorkerJobPolicyV1,
}

#[derive(Clone)]
struct JobRecord {
    route: RoutedOperation,
    submission_sequence: u64,
    retirable: bool,
    fetched_result: Option<HostJobResult>,
    result_validated: bool,
    worker_session_id: Option<String>,
    session_handle: Option<String>,
    open_request_id: Option<String>,
    pending_session_handle: Option<String>,
    source: Option<DelegatedSource>,
    credential_resolution_nonce: Option<String>,
    query_settings: Option<QuerySettingsSnapshotV1>,
    job_policy: prisena_format_plugin_contract::WorkerJobPolicyV1,
}

struct DeliveredResult {
    job_id: String,
    route: RoutedOperation,
    result: HostJobResult,
    session_handle: Option<String>,
    source: Option<DelegatedSource>,
}

#[derive(Clone)]
struct SessionRecord {
    route: RoutedOperation,
    target_kind: InspectionTargetKindV1,
    worker_session_id: String,
    opening_job_id: String,
    source: DelegatedSource,
    presentation: SessionPresentationRecord,
}

#[derive(Clone)]
struct OpeningRecord {
    route: RoutedOperation,
    open_request_id: String,
    source: DelegatedSource,
    prepared_sequence: Option<u64>,
    job_id: Option<String>,
    reopen: Option<ReopenRecord>,
}

#[derive(Clone)]
struct ReopenRecord {
    replaced_session_handle: String,
    sql_draft: String,
}

#[derive(Clone)]
struct PendingPublication {
    route: RoutedOperation,
    job_id: String,
}

#[derive(Default)]
struct WorkbenchState {
    prepared: BTreeMap<u64, PreparedRecord>,
    jobs: BTreeMap<String, JobRecord>,
    sessions: BTreeMap<String, SessionRecord>,
    delivered_results: Vec<DeliveredResult>,
    openings: BTreeMap<String, OpeningRecord>,
    pending_publications: BTreeMap<String, Vec<PendingPublication>>,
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

    pub fn delivered_query_run(&self, job_id: &str) -> Option<DeliveredQueryRun> {
        let state = self.state.lock().ok()?;
        let delivered = state
            .delivered_results
            .iter()
            .find(|delivered| delivered.job_id == job_id)?;
        Some(DeliveredQueryRun {
            job_id: delivered.job_id.clone(),
            session_handle: delivered.session_handle.clone()?,
            worker: delivered.route.worker.clone(),
            envelope: delivered.result.query_run.clone()?,
        })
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
            || state.openings.contains_key(open_request_id)
            || state
                .openings
                .values()
                .any(|record| record.source.source_reference() == source.source_reference())
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::RequestConflict,
                "source-authority",
            ));
        }
        state.openings.insert(
            open_request_id.into(),
            OpeningRecord {
                route,
                open_request_id: open_request_id.into(),
                source,
                prepared_sequence: None,
                job_id: None,
                reopen: None,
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
        if route.declaration.class == OperationClassV1::EngineExecution {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "query-semantic-route-required",
            ));
        }
        self.prepare_routed_job(route, target, private_payload, None, policy)
    }

    pub fn prepare_session_query(
        &self,
        function_id: &str,
        session_handle: &str,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<u64, SelectedHostError> {
        let route = self.resolve_session_query_route(function_id, session_handle)?;
        self.prepare_routed_job(
            route,
            &FormatJobTarget::Session {
                session_handle: session_handle.into(),
            },
            private_payload,
            None,
            policy,
        )
    }

    pub fn prepare_session_query_with_settings(
        &self,
        function_id: &str,
        session_handle: &str,
        private_payload: PrivateFormatPayload,
        settings: QuerySettingsSnapshotV1,
        policy: FrozenHostJobPolicy,
    ) -> Result<u64, SelectedHostError> {
        let route = self.resolve_session_query_route(function_id, session_handle)?;
        self.prepare_routed_job(
            route,
            &FormatJobTarget::Session {
                session_handle: session_handle.into(),
            },
            private_payload,
            Some(settings),
            policy,
        )
    }

    pub fn session_query_declaration(
        &self,
        function_id: &str,
        session_handle: &str,
    ) -> Result<QueryImplementationDeclarationV1, SelectedHostError> {
        self.resolve_session_query_route(function_id, session_handle)?
            .declaration
            .query
            .ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidCatalog, "session-query")
            })
    }

    fn resolve_session_query_route(
        &self,
        function_id: &str,
        session_handle: &str,
    ) -> Result<RoutedOperation, SelectedHostError> {
        self.ensure_open()?;
        if !valid_id(function_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "query-function",
            ));
        }
        let (session_route, target_kind) = {
            let state = lock(&self.state)?;
            let session = state.sessions.get(session_handle).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
            })?;
            (session.route.clone(), session.target_kind)
        };
        let route = self.process.workers.route_session_query(
            &session_route.worker.worker_group_id,
            target_kind,
            function_id,
        )?;
        if !same_worker_epoch(&session_route, &route) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerEpochFailed,
                "session-query-owner",
            ));
        }
        Ok(route)
    }

    fn prepare_routed_job(
        &self,
        route: RoutedOperation,
        target: &FormatJobTarget,
        private_payload: PrivateFormatPayload,
        query_settings: Option<QuerySettingsSnapshotV1>,
        policy: FrozenHostJobPolicy,
    ) -> Result<u64, SelectedHostError> {
        let job_policy = policy.values();
        let (source, owner, worker_session_id, session_handle, open_request_id, opening) =
            match target {
                FormatJobTarget::Opening { open_request_id } => {
                    let record = lock(&self.state)?
                        .openings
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
                        || record.prepared_sequence.is_some()
                    {
                        return Err(SelectedHostError::new(
                            SelectedHostErrorCode::OwnerMismatch,
                            "source-worker",
                        ));
                    }
                    (
                        Some(record.source),
                        owner_reference(OwnerKind::Open, &self.window_id, open_request_id)?,
                        None,
                        None,
                        Some(open_request_id.clone()),
                        true,
                    )
                }
                FormatJobTarget::Session { session_handle } => {
                    let mut state = lock(&self.state)?;
                    let session = state.sessions.get_mut(session_handle).ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::OwnerMismatch,
                            "session-handle",
                        )
                    })?;
                    if !session.route.connection.is_live() {
                        session.presentation.state = SessionPresentationState::Lost;
                    }
                    if session.presentation.state != SessionPresentationState::Live
                        || !same_worker_epoch(&session.route, &route)
                    {
                        return Err(SelectedHostError::new(
                            SelectedHostErrorCode::WorkerEpochFailed,
                            "session-epoch",
                        ));
                    }
                    let worker_session_id = session.worker_session_id.clone();
                    (
                        Some(session.source.clone()),
                        owner_reference(OwnerKind::Session, &self.window_id, &worker_session_id)?,
                        Some(worker_session_id),
                        Some(session_handle.clone()),
                        None,
                        false,
                    )
                }
                FormatJobTarget::Generation { generation_id } => (
                    None,
                    owner_reference(OwnerKind::Generation, &self.window_id, generation_id)?,
                    None,
                    None,
                    None,
                    false,
                ),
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
        let query_settings = match (&route.declaration.query, query_settings) {
            (Some(_), Some(settings)) => Some(settings),
            (Some(query), None) => Some(default_query_settings_v1(query)),
            (None, None) => None,
            (None, Some(_)) => {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidCatalog,
                    "unexpected-query-settings",
                ));
            }
        };
        let request = HostJobRequest {
            operation_key: route.declaration.operation_key.clone(),
            owner: owner.clone(),
            session_id: worker_session_id.clone(),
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
        };
        let prepared = match query_settings.as_ref() {
            Some(settings) => {
                route
                    .connection
                    .prepare_query_job_with_policy(request, settings.clone(), policy)
            }
            None => route.connection.prepare_job_with_policy(request, policy),
        }?;
        let sequence = prepared.submission().sequence;
        let mut state = lock(&self.state)?;
        if self.closed.load(Ordering::Acquire) {
            drop(state);
            let worker = Arc::clone(&route.connection);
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
            let worker = Arc::clone(&route.connection);
            let submission = prepared.submission().clone();
            std::thread::spawn(move || {
                let _ = worker.cancel_job(Some(submission), None);
            });
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                "connection-revoked",
            ));
        }
        if let Some(open_request_id) = open_request_id.as_deref()
            && state.openings.get(open_request_id).is_none_or(|record| {
                record.prepared_sequence.is_some()
                    || !same_worker_epoch(&record.route, &route)
                    || record.source.source_reference()
                        != source
                            .as_ref()
                            .map(DelegatedSource::source_reference)
                            .unwrap_or_default()
            })
        {
            drop(state);
            let worker = Arc::clone(&route.connection);
            let submission = prepared.submission().clone();
            std::thread::spawn(move || {
                let _ = worker.cancel_job(Some(submission), None);
            });
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "opening-closed",
            ));
        }
        if state
            .prepared
            .insert(
                sequence,
                PreparedRecord {
                    route: route.clone(),
                    prepared,
                    worker_session_id,
                    session_handle,
                    open_request_id: open_request_id.clone(),
                    source,
                    query_settings,
                    job_policy,
                },
            )
            .is_some()
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::CapacityExceeded,
                "submission",
            ));
        }
        if let Some(open_request_id) = open_request_id
            && let Some(opening) = state.openings.get_mut(&open_request_id)
        {
            opening.prepared_sequence = Some(sequence);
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
        let submitted = match record.route.connection.submit_prepared(&record.prepared) {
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
            let worker = Arc::clone(&record.route.connection);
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

    pub fn submit_session_query(
        &self,
        function_id: &str,
        session_handle: &str,
        private_payload: PrivateFormatPayload,
        policy: FrozenHostJobPolicy,
    ) -> Result<FormatJobSubmission, SelectedHostError> {
        let sequence =
            self.prepare_session_query(function_id, session_handle, private_payload, policy)?;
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
            .connection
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
            state.jobs.entry(job_id.clone()).or_insert(JobRecord {
                route: record.route.clone(),
                submission_sequence: sequence,
                retirable,
                fetched_result: None,
                result_validated: false,
                worker_session_id: record.worker_session_id,
                session_handle: record.session_handle,
                open_request_id: record.open_request_id.clone(),
                pending_session_handle: None,
                source: record.source,
                credential_resolution_nonce: None,
                query_settings: record.query_settings,
                job_policy: record.job_policy,
            });
            if let Some(open_request_id) = record.open_request_id
                && let Some(opening) = state.openings.get_mut(&open_request_id)
            {
                opening.job_id = Some(job_id);
            }
        }
        Ok(snapshot)
    }

    pub fn poll_job(&self, job_id: &str) -> Result<Option<SubmissionSnapshot>, SelectedHostError> {
        self.ensure_open()?;
        let record = lock(&self.state)?.jobs.get(job_id).cloned();
        let Some(record) = record else {
            return Ok(None);
        };
        let mut reply = record.route.connection.poll_jobs(vec![JobReference {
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
        let disposition = pending.route.connection.supply_credentials(request)?;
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
            .connection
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
            .connection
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
        let disposition = record
            .route
            .connection
            .retire_submissions(contiguous_through)?;
        if disposition == AckDisposition::Retired {
            let mut state = lock(&self.state)?;
            if let Some((_, watermark)) = state
                .retirement_watermarks
                .iter_mut()
                .find(|(worker, _)| Arc::ptr_eq(worker, &record.route.connection))
            {
                *watermark = (*watermark).max(contiguous_through);
            } else {
                state
                    .retirement_watermarks
                    .push((Arc::clone(&record.route.connection), contiguous_through));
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
            let current_route = state.jobs.get(job_id).map(|job| &job.route);
            if let Some(delivered) = state.delivered_results.iter().rev().find(|delivered| {
                delivered.job_id == job_id
                    && current_route.is_none_or(|route| same_worker_epoch(&delivered.route, route))
            }) {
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
        match (
            record.route.declaration.class,
            published_session_id.as_deref(),
        ) {
            (OperationClassV1::Open, Some(session_id)) if valid_id(session_id) => {
                let mut state = lock(&self.state)?;
                ensure_live_opening(&state, &record, job_id)?;
                reserve_pending_publication(&mut state, &record.route, session_id, job_id)?;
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
            .connection
            .fetch_result(reference)
            .map_err(SelectedHostError::from)?;
        let mut state = lock(&self.state)?;
        let source_revoked = record
            .source
            .as_ref()
            .and_then(DelegatedSource::connection_revision)
            .is_some_and(|revision| state.revoked_connection_revisions.contains(revision));
        let opening_closed = record.route.declaration.class == OperationClassV1::Open
            && ensure_live_opening(&state, &record, job_id).is_err();
        if self.closed.load(Ordering::Acquire)
            || source_revoked
            || opening_closed
            || !state.jobs.contains_key(job_id)
        {
            if let Some(session_id) = published_session_id.as_deref() {
                remove_pending_publication(&mut state, &record.route, session_id, job_id);
            }
            drop(state);
            let worker = Arc::clone(&record.route.connection);
            let reference = result.reference.clone();
            std::thread::spawn(move || discard_result_until_resolved(worker, reference));
            return Err(SelectedHostError::new(
                if source_revoked {
                    SelectedHostErrorCode::PermissionDenied
                } else {
                    SelectedHostErrorCode::InvalidState
                },
                if source_revoked {
                    "connection-revoked"
                } else {
                    "opening-closed"
                },
            ));
        }
        let job = state
            .jobs
            .get_mut(job_id)
            .expect("Job presence was checked");
        job.fetched_result = Some(result.clone());
        job.result_validated = false;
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
            .get(job_id)
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?;
        let result = job.fetched_result.as_ref().ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "result-not-fetched")
        })?;
        if job.route.declaration.class == OperationClassV1::EngineExecution {
            let query = job.route.declaration.query.as_ref().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidCatalog, "query-declaration")
            })?;
            let envelope = result.query_run.as_ref().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::InvalidCatalog, "query-run-envelope")
            })?;
            let session_handle = job.session_handle.as_deref().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "query-session")
            })?;
            let session = state.sessions.get(session_handle).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
            })?;
            if !same_worker_epoch(&session.route, &job.route)
                || envelope.run_id != job_id
                || job.query_settings.as_ref() != Some(&envelope.settings)
                || job.job_policy != envelope.job_policy
                || validate_query_run_envelope_v1(
                    envelope,
                    query,
                    &job.route.declaration.operation_key,
                    &job.route.declaration.function_id,
                    &job.route.worker.worker_group_id,
                    job.route.connection.process_epoch().ok_or_else(|| {
                        SelectedHostError::new(
                            SelectedHostErrorCode::WorkerEpochFailed,
                            "worker-epoch",
                        )
                    })?,
                    session.target_kind,
                )
                .is_err()
            {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "query-run-correlation",
                ));
            }
        } else if result.query_run.is_some() {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidCatalog,
                "unexpected-query-run",
            ));
        }
        state
            .jobs
            .get_mut(job_id)
            .expect("Job presence was checked")
            .result_validated = true;
        Ok(())
    }

    /// Accept a result only after its private format decoder has succeeded.
    /// Open receipt and Host Session Attachment are one idempotent native step.
    pub fn accept_decoded_result(
        &self,
        job_id: &str,
        reference: ResultReference,
    ) -> Result<FormatResultReceipt, SelectedHostError> {
        let class = lock(&self.state)?
            .jobs
            .get(job_id)
            .map(|job| job.route.declaration.class)
            .ok_or_else(|| SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job"))?;
        if class == OperationClassV1::Open {
            self.attach_open_result(job_id, reference)
        } else {
            self.validate_fetched_result(job_id)?;
            let disposition = self.acknowledge_result(job_id, reference)?;
            Ok(FormatResultReceipt {
                disposition,
                attachment: None,
            })
        }
    }

    fn attach_open_result(
        &self,
        job_id: &str,
        reference: ResultReference,
    ) -> Result<FormatResultReceipt, SelectedHostError> {
        self.ensure_open()?;
        let (record, worker_session_id, session_handle, overview) = {
            let mut state = lock(&self.state)?;
            let record = state.jobs.get(job_id).cloned().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "job")
            })?;
            if let Some(session) = state.sessions.values().find(|session| {
                session.opening_job_id == job_id && same_worker_epoch(&session.route, &record.route)
            }) {
                if session.route.declaration.class != OperationClassV1::Open {
                    return Err(SelectedHostError::new(
                        SelectedHostErrorCode::OwnerMismatch,
                        "session-attachment",
                    ));
                }
                return Ok(FormatResultReceipt {
                    disposition: AckDisposition::AlreadyApplied,
                    attachment: Some(session.presentation.attachment.clone()),
                });
            }
            if record.route.declaration.class != OperationClassV1::Open {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "open-attachment",
                ));
            }
            ensure_source_not_revoked(record.source.as_ref(), &state.revoked_connection_revisions)?;
            ensure_live_opening(&state, &record, job_id)?;
            let result = record.fetched_result.as_ref().ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "result-not-fetched")
            })?;
            if result.reference != reference {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "result-reference",
                ));
            }
            let worker_session_id = reference
                .published_session
                .as_ref()
                .and_then(|session| session.session_id.clone())
                .filter(|session_id| valid_id(session_id))
                .ok_or_else(|| {
                    SelectedHostError::new(
                        SelectedHostErrorCode::InvalidIdentity,
                        "published-session",
                    )
                })?;
            reserve_pending_publication(&mut state, &record.route, &worker_session_id, job_id)?;
            let session_handle = match state
                .jobs
                .get(job_id)
                .and_then(|job| job.pending_session_handle.clone())
            {
                Some(handle) => handle,
                None => {
                    let handle = mint_private_identity("session-handle")?;
                    state
                        .jobs
                        .get_mut(job_id)
                        .expect("Job presence was checked")
                        .pending_session_handle = Some(handle.clone());
                    handle
                }
            };
            let overview = PrivateFormatPayload::new(result.private_result.clone())?;
            (record, worker_session_id, session_handle, overview)
        };

        let disposition = record
            .route
            .connection
            .acknowledge_result(reference.clone())?;
        if !matches!(
            disposition,
            AckDisposition::Claimed | AckDisposition::AlreadyApplied
        ) {
            let mut state = lock(&self.state)?;
            remove_pending_publication(&mut state, &record.route, &worker_session_id, job_id);
            if let Some(job) = state.jobs.get_mut(job_id) {
                job.pending_session_handle = None;
            }
            return Ok(FormatResultReceipt {
                disposition,
                attachment: None,
            });
        }

        let mut release_new_session = false;
        let mut replaced_session = None;
        let attachment = {
            let mut state = lock(&self.state)?;
            if let Some(session) = state.sessions.values().find(|session| {
                session.opening_job_id == job_id && same_worker_epoch(&session.route, &record.route)
            }) {
                return Ok(FormatResultReceipt {
                    disposition: AckDisposition::AlreadyApplied,
                    attachment: Some(session.presentation.attachment.clone()),
                });
            }
            let opening = record
                .open_request_id
                .as_ref()
                .and_then(|open_request_id| state.openings.get(open_request_id))
                .cloned();
            let valid_destination = !self.closed.load(Ordering::Acquire)
                && opening.as_ref().is_some_and(|opening| {
                    opening.job_id.as_deref() == Some(job_id)
                        && same_worker_epoch(&opening.route, &record.route)
                        && record.source.as_ref().is_some_and(|source| {
                            source.source_reference() == opening.source.source_reference()
                        })
                })
                && state.jobs.get(job_id).is_some_and(|job| {
                    job.pending_session_handle.as_deref() == Some(session_handle.as_str())
                })
                && !state.revoked_connection_revisions.contains(
                    record
                        .source
                        .as_ref()
                        .and_then(DelegatedSource::connection_revision)
                        .unwrap_or_default(),
                );
            if !valid_destination
                || state.sessions.contains_key(&session_handle)
                || session_identity_conflicts(&state, &record.route, &worker_session_id, job_id)
            {
                remove_pending_publication(&mut state, &record.route, &worker_session_id, job_id);
                if let Some(job) = state.jobs.get_mut(job_id) {
                    job.pending_session_handle = None;
                }
                release_new_session = true;
                None
            } else {
                let opening = opening.expect("valid destination has an Opening record");
                let source = record.source.clone().ok_or_else(|| {
                    SelectedHostError::new(
                        SelectedHostErrorCode::InvalidAuthority,
                        "published-source",
                    )
                })?;
                let attachment = HostSessionAttachment {
                    session_handle: session_handle.clone(),
                    worker: record.route.worker.clone(),
                    source_reference: source.source_reference().into(),
                };
                let sql_draft = opening
                    .reopen
                    .as_ref()
                    .map(|reopen| reopen.sql_draft.clone())
                    .unwrap_or_default();
                state.sessions.insert(
                    session_handle.clone(),
                    SessionRecord {
                        target_kind: record.route.declaration.opened_target_kind.ok_or_else(
                            || {
                                SelectedHostError::new(
                                    SelectedHostErrorCode::InvalidCatalog,
                                    "open-target-kind",
                                )
                            },
                        )?,
                        route: record.route.clone(),
                        worker_session_id: worker_session_id.clone(),
                        opening_job_id: job_id.into(),
                        source,
                        presentation: SessionPresentationRecord {
                            attachment: attachment.clone(),
                            state: SessionPresentationState::Live,
                            private_overview: overview,
                            sql_draft,
                            validated_route_intent: None,
                            latest_run_id: None,
                            file_references: 1,
                            run_references: 0,
                        },
                    },
                );
                state.delivered_results.retain(|delivered| {
                    delivered.job_id != job_id
                        || !same_worker_epoch(&delivered.route, &record.route)
                });
                state.delivered_results.push(DeliveredResult {
                    job_id: job_id.into(),
                    route: record.route.clone(),
                    result: record
                        .fetched_result
                        .clone()
                        .expect("fetched Open result was checked"),
                    session_handle: Some(session_handle.clone()),
                    source: record.source.clone(),
                });
                if let Some(job) = state.jobs.get_mut(job_id) {
                    job.result_validated = true;
                    job.retirable = true;
                }
                remove_pending_publication(&mut state, &record.route, &worker_session_id, job_id);
                if let Some(open_request_id) = &record.open_request_id {
                    state.openings.remove(open_request_id);
                }
                if let Some(reopen) = opening.reopen {
                    replaced_session =
                        remove_file_reference(&mut state, &reopen.replaced_session_handle);
                }
                Some(attachment)
            }
        };
        if release_new_session {
            spawn_session_release(
                Arc::clone(&record.route.connection),
                &self.window_id,
                worker_session_id,
            );
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "opening-closed",
            ));
        }
        if let Some(session) = replaced_session {
            spawn_session_record_release(&self.window_id, session);
        }
        Ok(FormatResultReceipt {
            disposition,
            attachment,
        })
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
        if record.route.declaration.class == OperationClassV1::Open {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "open-attachment-required",
            ));
        }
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
        if let (Some(session_handle), Some(worker_session_id)) =
            (&record.session_handle, &record.worker_session_id)
        {
            let state = lock(&self.state)?;
            let session = state.sessions.get(session_handle).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
            })?;
            if session.worker_session_id != *worker_session_id
                || !same_worker_epoch(&session.route, &record.route)
            {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::OwnerMismatch,
                    "session-binding",
                ));
            }
        }
        let delivered_result = record
            .fetched_result
            .clone()
            .expect("validated result retains fetched bytes");
        let disposition = record.route.connection.acknowledge_result(reference)?;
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
            state.delivered_results.retain(|delivered| {
                delivered.job_id != job_id || !same_worker_epoch(&delivered.route, &record.route)
            });
            state.delivered_results.push(DeliveredResult {
                job_id: job_id.into(),
                route: record.route.clone(),
                result: delivered_result,
                session_handle: record.session_handle.clone(),
                source: record.source.clone(),
            });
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
        let disposition = record.route.connection.discard_result(reference)?;
        if self.closed.load(Ordering::Acquire) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "window-closed",
            ));
        }
        if let Some(session_id) = published_session_id {
            let mut state = lock(&self.state)?;
            remove_pending_publication(&mut state, &record.route, &session_id, job_id);
            if let Some(open_request_id) = &record.open_request_id {
                state.openings.remove(open_request_id);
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
        session_handle: &str,
        private_payload: PrivateFormatPayload,
    ) -> Result<PrivateFormatPayload, SelectedHostError> {
        self.ensure_open()?;
        let route = self.process.workers.route(operation_key)?;
        let worker_session_id = {
            let mut state = lock(&self.state)?;
            if self.closed.load(Ordering::Acquire) {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "window-closed",
                ));
            }
            let session = state.sessions.get_mut(session_handle).ok_or_else(|| {
                SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
            })?;
            if !session.route.connection.is_live() {
                session.presentation.state = SessionPresentationState::Lost;
            }
            if session.presentation.state != SessionPresentationState::Live
                || !same_worker_epoch(&session.route, &route)
            {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::WorkerEpochFailed,
                    "session-epoch",
                ));
            }
            session.worker_session_id.clone()
        };
        let bytes = route.connection.project_retained(
            operation_key,
            worker_session_id,
            private_payload.into_bytes(),
        )?;
        if self.closed.load(Ordering::Acquire)
            || lock(&self.state)?
                .sessions
                .get(session_handle)
                .is_none_or(|session| {
                    session.presentation.state != SessionPresentationState::Live
                        || !same_worker_epoch(&session.route, &route)
                })
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "session-closed",
            ));
        }
        PrivateFormatPayload::new(bytes)
    }

    pub fn retain_session_reference(
        &self,
        session_handle: &str,
        kind: SessionReferenceKind,
    ) -> Result<(), SelectedHostError> {
        let mut state = lock(&self.state)?;
        let session = state.sessions.get_mut(session_handle).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
        })?;
        let counter = match kind {
            SessionReferenceKind::File => &mut session.presentation.file_references,
            SessionReferenceKind::Run => &mut session.presentation.run_references,
        };
        *counter = counter.checked_add(1).ok_or_else(|| {
            SelectedHostError::new(
                SelectedHostErrorCode::CapacityExceeded,
                "session-references",
            )
        })?;
        Ok(())
    }

    pub fn release_session_reference(
        &self,
        session_handle: &str,
        kind: SessionReferenceKind,
    ) -> Result<bool, SelectedHostError> {
        let session = {
            let mut state = lock(&self.state)?;
            let Some(session) = state.sessions.get_mut(session_handle) else {
                return Ok(false);
            };
            let counter = match kind {
                SessionReferenceKind::File => &mut session.presentation.file_references,
                SessionReferenceKind::Run => &mut session.presentation.run_references,
            };
            if *counter == 0 {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "session-reference",
                ));
            }
            *counter -= 1;
            if session.presentation.file_references == 0 && session.presentation.run_references == 0
            {
                state.sessions.remove(session_handle)
            } else {
                None
            }
        };
        if let Some(session) = session {
            spawn_session_record_release(&self.window_id, session);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub fn session_presentation(
        &self,
        session_handle: &str,
    ) -> Result<SessionPresentationRecord, SelectedHostError> {
        let mut state = lock(&self.state)?;
        let session = state.sessions.get_mut(session_handle).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
        })?;
        if !session.route.connection.is_live() {
            session.presentation.state = SessionPresentationState::Lost;
        }
        Ok(session.presentation.clone())
    }

    pub fn delivered_result_session_handle(&self, job_id: &str) -> Option<String> {
        self.state
            .lock()
            .ok()?
            .delivered_results
            .iter()
            .rev()
            .find(|result| result.job_id == job_id)?
            .session_handle
            .clone()
    }

    pub fn update_session_presentation(
        &self,
        session_handle: &str,
        sql_draft: String,
        validated_route_intent: Option<PrivateFormatPayload>,
        latest_run_id: Option<String>,
    ) -> Result<(), SelectedHostError> {
        if sql_draft.len() > MAX_SQL_DRAFT_BYTES
            || latest_run_id
                .as_deref()
                .is_some_and(|run_id| !valid_id(run_id))
        {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::PayloadTooLarge,
                "session-presentation",
            ));
        }
        let mut state = lock(&self.state)?;
        let session = state.sessions.get_mut(session_handle).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
        })?;
        session.presentation.sql_draft = sql_draft;
        session.presentation.validated_route_intent = validated_route_intent;
        session.presentation.latest_run_id = latest_run_id;
        Ok(())
    }

    pub fn mark_worker_epoch_lost(
        &self,
        entry_reference: &str,
        epoch_reference: &str,
    ) -> Result<usize, SelectedHostError> {
        if !valid_id(entry_reference) || !valid_id(epoch_reference) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "worker-epoch",
            ));
        }
        let mut state = lock(&self.state)?;
        let mut changed = 0;
        for session in state.sessions.values_mut() {
            if session.route.worker.entry_reference == entry_reference
                && session.route.worker.epoch_reference == epoch_reference
                && session.presentation.state == SessionPresentationState::Live
            {
                session.presentation.state = SessionPresentationState::Lost;
                changed += 1;
            }
        }
        Ok(changed)
    }

    pub fn begin_reopen(
        &self,
        failed_session_handle: &str,
        open_request_id: &str,
    ) -> Result<ReopenPresentationSeed, SelectedHostError> {
        self.ensure_open()?;
        if !valid_id(open_request_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidIdentity,
                "open-request",
            ));
        }
        let (old_route, source, sql_draft, requested_route_intent) = {
            let mut state = lock(&self.state)?;
            let session = state
                .sessions
                .get_mut(failed_session_handle)
                .ok_or_else(|| {
                    SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
                })?;
            if !session.route.connection.is_live() {
                session.presentation.state = SessionPresentationState::Lost;
            }
            if session.presentation.state != SessionPresentationState::Lost
                || session.presentation.file_references == 0
            {
                return Err(SelectedHostError::new(
                    SelectedHostErrorCode::InvalidState,
                    "reopen-session",
                ));
            }
            (
                session.route.clone(),
                session.source.clone(),
                session.presentation.sql_draft.clone(),
                session.presentation.validated_route_intent.clone(),
            )
        };
        let route = self
            .process
            .workers
            .route(&old_route.declaration.operation_key)?;
        ensure_open_route(&route)?;
        if same_worker_epoch(&old_route, &route) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::InvalidState,
                "reopen-worker",
            ));
        }
        let mut state = lock(&self.state)?;
        ensure_source_not_revoked(Some(&source), &state.revoked_connection_revisions)?;
        if state.openings.contains_key(open_request_id) {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::RequestConflict,
                "open-request",
            ));
        }
        state.openings.insert(
            open_request_id.into(),
            OpeningRecord {
                route,
                open_request_id: open_request_id.into(),
                source: source.clone(),
                prepared_sequence: None,
                job_id: None,
                reopen: Some(ReopenRecord {
                    replaced_session_handle: failed_session_handle.into(),
                    sql_draft: sql_draft.clone(),
                }),
            },
        );
        Ok(ReopenPresentationSeed {
            open_request_id: open_request_id.into(),
            source_reference: source.source_reference().into(),
            sql_draft,
            requested_route_intent,
        })
    }

    pub fn validate_reopened_route(
        &self,
        session_handle: &str,
        route_intent: Option<PrivateFormatPayload>,
    ) -> Result<(), SelectedHostError> {
        let mut state = lock(&self.state)?;
        let session = state.sessions.get_mut(session_handle).ok_or_else(|| {
            SelectedHostError::new(SelectedHostErrorCode::OwnerMismatch, "session-handle")
        })?;
        if session.presentation.state != SessionPresentationState::Live {
            return Err(SelectedHostError::new(
                SelectedHostErrorCode::WorkerEpochFailed,
                "session-epoch",
            ));
        }
        session.presentation.validated_route_intent = route_intent;
        Ok(())
    }

    pub fn close_opening(&self, open_request_id: &str) -> Result<bool, SelectedHostError> {
        let (opening, jobs) = {
            let mut state = lock(&self.state)?;
            let Some(opening) = state.openings.remove(open_request_id) else {
                return Ok(false);
            };
            let prepared_sequences = state
                .prepared
                .iter()
                .filter(|(_, record)| record.open_request_id.as_deref() == Some(open_request_id))
                .map(|(sequence, _)| *sequence)
                .collect::<Vec<_>>();
            for sequence in prepared_sequences {
                state.prepared.remove(&sequence);
            }
            let job_ids = state
                .jobs
                .iter()
                .filter(|(_, record)| record.open_request_id.as_deref() == Some(open_request_id))
                .map(|(job_id, _)| job_id.clone())
                .collect::<Vec<_>>();
            let jobs = job_ids
                .into_iter()
                .filter_map(|job_id| state.jobs.remove(&job_id).map(|job| (job_id, job)))
                .collect::<Vec<_>>();
            for (job_id, job) in &jobs {
                if let Some(worker_session_id) = job
                    .fetched_result
                    .as_ref()
                    .and_then(|result| result.reference.published_session.as_ref())
                    .and_then(|session| session.session_id.as_deref())
                {
                    remove_pending_publication(&mut state, &job.route, worker_session_id, job_id);
                }
            }
            (opening, jobs)
        };
        let worker = Arc::clone(&opening.route.connection);
        let owner = owner_reference(OwnerKind::Open, &self.window_id, open_request_id)?;
        std::thread::spawn(move || release_owner_until_resolved(worker, owner));
        for (_, job) in jobs {
            if let Some(result) = job.fetched_result {
                let worker = Arc::clone(&job.route.connection);
                std::thread::spawn(move || discard_result_until_resolved(worker, result.reference));
            }
        }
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
            for record in state.openings.values() {
                if record.source.connection_revision() == Some(connection_revision)
                    && !workers
                        .iter()
                        .any(|worker| Arc::ptr_eq(worker, &record.route.connection))
                {
                    workers.push(Arc::clone(&record.route.connection));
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
                        .any(|worker| Arc::ptr_eq(worker, &record.route.connection))
                {
                    workers.push(Arc::clone(&record.route.connection));
                }
            }
            for session in state.sessions.values() {
                if session.source.connection_revision() == Some(connection_revision)
                    && !workers
                        .iter()
                        .any(|worker| Arc::ptr_eq(worker, &session.route.connection))
                {
                    workers.push(Arc::clone(&session.route.connection));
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
                        .any(|worker| Arc::ptr_eq(worker, &job.route.connection))
                    {
                        workers.push(Arc::clone(&job.route.connection));
                    }
                }
            }
            for result in &state.delivered_results {
                if result
                    .source
                    .as_ref()
                    .and_then(DelegatedSource::connection_revision)
                    == Some(connection_revision)
                    && !workers
                        .iter()
                        .any(|worker| Arc::ptr_eq(worker, &result.route.connection))
                {
                    workers.push(Arc::clone(&result.route.connection));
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
                .chain(state.openings.values().map(|record| record.route.clone()))
                .chain(state.prepared.values().map(|record| record.route.clone()))
                .chain(state.sessions.values().map(|record| record.route.clone()))
                .chain(
                    state
                        .delivered_results
                        .iter()
                        .map(|record| record.route.clone()),
                )
                .collect::<Vec<_>>()
        };
        let mut released = Vec::<Arc<WorkerConnection>>::new();
        for route in workers {
            if !released
                .iter()
                .any(|worker| Arc::ptr_eq(worker, &route.connection))
            {
                released.push(Arc::clone(&route.connection));
                let worker = Arc::clone(&route.connection);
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
            state.openings.clear();
            state.pending_publications.clear();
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
                    worker_session_id: record.worker_session_id.clone(),
                    session_handle: record.session_handle.clone(),
                    open_request_id: record.open_request_id.clone(),
                    pending_session_handle: None,
                    source: record.source.clone(),
                    credential_resolution_nonce: None,
                    query_settings: record.query_settings.clone(),
                    job_policy: record.job_policy,
                },
            );
            if let Some(open_request_id) = &record.open_request_id
                && let Some(opening) = state.openings.get_mut(open_request_id)
            {
                opening.job_id = Some(job_id.clone());
            }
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
        let worker = Arc::clone(&job.route.connection);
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

fn discard_result_until_resolved(worker: Arc<WorkerConnection>, reference: ResultReference) {
    while worker.is_live() {
        match worker.discard_result(reference.clone()) {
            Ok(_) | Err(WorkerConnectionError::WorkerLost | WorkerConnectionError::NotFound) => {
                return;
            }
            Err(WorkerConnectionError::ControlTimeout) => continue,
            Err(_) => return,
        }
    }
}

fn spawn_session_release(
    worker: Arc<WorkerConnection>,
    window_id: &str,
    worker_session_id: String,
) {
    let owner = OwnerReference {
        kind: OwnerKind::Session as i32,
        window_id: Some(window_id.into()),
        owner_id: Some(worker_session_id.clone()),
    };
    std::thread::spawn(move || {
        release_session_until_resolved(worker, owner, worker_session_id);
    });
}

fn spawn_session_record_release(window_id: &str, session: SessionRecord) {
    spawn_session_release(
        Arc::clone(&session.route.connection),
        window_id,
        session.worker_session_id,
    );
}

fn owner_reference(
    kind: OwnerKind,
    window_id: &str,
    owner_id: &str,
) -> Result<OwnerReference, SelectedHostError> {
    if !valid_id(owner_id) {
        return Err(SelectedHostError::new(
            SelectedHostErrorCode::InvalidIdentity,
            "owner",
        ));
    }
    Ok(OwnerReference {
        kind: kind as i32,
        window_id: Some(window_id.into()),
        owner_id: Some(owner_id.into()),
    })
}

fn ensure_live_opening(
    state: &WorkbenchState,
    job: &JobRecord,
    job_id: &str,
) -> Result<(), SelectedHostError> {
    let open_request_id = job.open_request_id.as_deref().ok_or_else(|| {
        SelectedHostError::new(SelectedHostErrorCode::InvalidAuthority, "opening-owner")
    })?;
    let opening = state.openings.get(open_request_id).ok_or_else(|| {
        SelectedHostError::new(SelectedHostErrorCode::InvalidState, "opening-closed")
    })?;
    if opening.open_request_id != open_request_id
        || opening.job_id.as_deref() != Some(job_id)
        || !same_worker_epoch(&opening.route, &job.route)
        || job
            .source
            .as_ref()
            .is_none_or(|source| source.source_reference() != opening.source.source_reference())
    {
        Err(SelectedHostError::new(
            SelectedHostErrorCode::OwnerMismatch,
            "opening-owner",
        ))
    } else {
        Ok(())
    }
}

fn reserve_pending_publication(
    state: &mut WorkbenchState,
    route: &RoutedOperation,
    worker_session_id: &str,
    job_id: &str,
) -> Result<(), SelectedHostError> {
    if session_identity_conflicts(state, route, worker_session_id, job_id) {
        return Err(SelectedHostError::new(
            SelectedHostErrorCode::OwnerMismatch,
            "published-session",
        ));
    }
    let pending = state
        .pending_publications
        .entry(worker_session_id.into())
        .or_default();
    if !pending.iter().any(|publication| {
        publication.job_id == job_id && same_worker_epoch(&publication.route, route)
    }) {
        pending.push(PendingPublication {
            route: route.clone(),
            job_id: job_id.into(),
        });
    }
    Ok(())
}

fn session_identity_conflicts(
    state: &WorkbenchState,
    route: &RoutedOperation,
    worker_session_id: &str,
    job_id: &str,
) -> bool {
    state.sessions.values().any(|session| {
        session.worker_session_id == worker_session_id
            && same_worker_epoch(&session.route, route)
            && session.opening_job_id != job_id
    }) || state
        .pending_publications
        .get(worker_session_id)
        .is_some_and(|pending| {
            pending.iter().any(|publication| {
                same_worker_epoch(&publication.route, route) && publication.job_id != job_id
            })
        })
}

fn remove_pending_publication(
    state: &mut WorkbenchState,
    route: &RoutedOperation,
    worker_session_id: &str,
    job_id: &str,
) {
    if let Some(pending) = state.pending_publications.get_mut(worker_session_id) {
        pending.retain(|publication| {
            publication.job_id != job_id || !same_worker_epoch(&publication.route, route)
        });
        if pending.is_empty() {
            state.pending_publications.remove(worker_session_id);
        }
    }
}

fn remove_file_reference(
    state: &mut WorkbenchState,
    session_handle: &str,
) -> Option<SessionRecord> {
    let session = state.sessions.get_mut(session_handle)?;
    session.presentation.file_references = session.presentation.file_references.saturating_sub(1);
    if session.presentation.file_references == 0 && session.presentation.run_references == 0 {
        state.sessions.remove(session_handle)
    } else {
        None
    }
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
        ArtifactIdentity, InspectionTargetKindV1, PlatformIdentity, QUERY_RUN_ENVELOPE_SCHEMA_V1,
        QueryEngineBindingV1, QueryEngineVersionV1, QueryEvidenceAvailabilityV1,
        QueryEvidenceOutcomeV1, QueryExecutionLocusV1, QueryProfileIdentityV1,
        QueryResultCoverageV1, QueryRunEnvelopeV1, QuerySettingValueV1, QuerySettingsSnapshotV1,
        QueryTargetBindingV1, QueryWorkerBindingV1, Sha256Digest, WorkerOpenReadPolicyV1,
        lifecycle_test_operation_catalog_v1, managed_operation_protocol_policy_v1,
    };
    use prisena_format_plugin_host::WorkerConnectionConfig;
    use prisena_format_worker_runtime::{
        AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, GrpcRuntimeError,
        GrpcWorkerRuntime, GrpcWorkerRuntimeConfig, JobExecutionContext, JobRuntimePolicy,
        RetainedProjectionRequest,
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

    #[derive(Default)]
    struct HostSessionAdapter {
        sessions: Mutex<BTreeSet<String>>,
    }

    impl FormatWorkerAdapter for HostSessionAdapter {
        fn execute(
            &self,
            job: AdapterJob,
            context: JobExecutionContext,
        ) -> Result<AdapterResult, AdapterFailure> {
            context.check_cancelled()?;
            if job.source.is_some() {
                context.authorize_read_attempt()?;
                context.admit_read_completion()?;
            }
            if job.operation_key == "lifecycle.open" {
                let session_id = "worker-session-reused".to_owned();
                let mut sessions = self
                    .sessions
                    .lock()
                    .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
                if !sessions.insert(session_id.clone()) {
                    return Err(AdapterFailure::new("duplicateSession", "session"));
                }
                return Ok(AdapterResult {
                    private_result: serde_json::to_vec(&serde_json::json!({
                        "revision": format!("revision-{}", job.job_id),
                        "overview": "complete",
                    }))
                    .unwrap(),
                    published_session_id: Some(session_id),
                    query_run: None,
                });
            }
            let session_id = job
                .session_id
                .as_deref()
                .ok_or_else(|| AdapterFailure::new("missingSession", "session"))?;
            if !self
                .sessions
                .lock()
                .map_err(|_| AdapterFailure::new("adapterState", "session"))?
                .contains(session_id)
            {
                return Err(AdapterFailure::new("unknownSession", "session"));
            }
            let query_run =
                (job.operation_key == "lifecycle.query").then(|| host_test_query_run(&job));
            Ok(AdapterResult {
                private_result: br#"{"result":"complete"}"#.to_vec(),
                published_session_id: None,
                query_run,
            })
        }

        fn project_retained(
            &self,
            request: RetainedProjectionRequest,
        ) -> Result<AdapterResult, AdapterFailure> {
            if !self
                .sessions
                .lock()
                .map_err(|_| AdapterFailure::new("adapterState", "session"))?
                .contains(&request.session_id)
            {
                return Err(AdapterFailure::new("unknownSession", "session"));
            }
            Ok(AdapterResult {
                private_result: serde_json::to_vec(&serde_json::json!({
                    "kind": "structure",
                    "items": ["retained"],
                }))
                .unwrap(),
                published_session_id: None,
                query_run: None,
            })
        }

        fn release_session(&self, session_id: &str) {
            self.sessions.lock().unwrap().remove(session_id);
        }

        fn release_owner(&self, _owner: &OwnerReference) {
            self.sessions.lock().unwrap().clear();
        }
    }

    fn host_test_query_run(job: &AdapterJob) -> QueryRunEnvelopeV1 {
        let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        });
        let declaration = catalog
            .operations
            .iter()
            .find(|operation| operation.operation_key == "lifecycle.query")
            .and_then(|operation| operation.query.as_ref())
            .expect("lifecycle Query declaration");
        QueryRunEnvelopeV1 {
            schema_version: QUERY_RUN_ENVELOPE_SCHEMA_V1.into(),
            run_id: job.job_id.clone(),
            function_id: job.function_id.clone(),
            worker: QueryWorkerBindingV1 {
                worker_group_id: job.worker_group_id.clone(),
                process_epoch: job.process_epoch.clone(),
                operation_key: job.operation_key.clone(),
            },
            target: QueryTargetBindingV1 {
                target_kind: job
                    .target_kind
                    .unwrap_or(InspectionTargetKindV1::ParquetFile),
                private_binding_schema: QueryProfileIdentityV1 {
                    profile_id: "target.lifecycle.v1".into(),
                    sha256: Sha256Digest("f".repeat(64)),
                },
                revision: "revision-test".into(),
            },
            engine: QueryEngineBindingV1 {
                engine_id: "datafusion".into(),
                version: QueryEngineVersionV1::Available {
                    version: "54.1.0".into(),
                },
                execution_locus: QueryExecutionLocusV1::WorkerProcess,
            },
            job_policy_revision: job.policy_revision.clone(),
            job_policy: job.job_policy,
            admission_policy_revision: job.admission_policy_revision.clone(),
            settings: job
                .query_settings
                .clone()
                .unwrap_or(QuerySettingsSnapshotV1 {
                    schema: declaration.settings_schema.clone(),
                    values: vec![QuerySettingValueV1::Integer {
                        key: "queryEngine.batchSize".into(),
                        value: 8_192,
                    }],
                }),
            result_coverage: QueryResultCoverageV1 {
                total_rows: 0,
                retained_rows: 0,
                total_batches: 0,
                retained_batch_summaries: 0,
                total_cells: 0,
                retained_cells: 0,
                total_plan_artifacts: 0,
                retained_plan_artifacts: 0,
                cell_character_limit: job.result_policy.cell_characters,
                result_payload_bytes: br#"{"result":"complete"}"#.len() as u64,
                result_payload_limit_bytes: job.result_policy.payload_bytes,
                complete_execution: true,
            },
            evidence: declaration
                .evidence
                .iter()
                .map(|item| QueryEvidenceOutcomeV1 {
                    kind: item.kind,
                    profile: item.profile.clone(),
                    execution_binding: item.execution_binding,
                    availability: QueryEvidenceAvailabilityV1::Available,
                    reason: None,
                })
                .collect(),
        }
    }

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
            "sessionHandle": "handle-1"
        }))
        .unwrap();
        assert!(matches!(target, FormatJobTarget::Session { .. }));
        assert!(
            serde_json::from_value::<FormatJobTarget>(serde_json::json!({
                "kind": "session",
                "sessionHandle": "handle-1",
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
            .register_connection(
                "test.parquet.worker".into(),
                "entry-source".into(),
                "epoch-source".into(),
                Arc::clone(&worker),
            )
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
            .register_connection(
                "test.parquet.worker".into(),
                "entry-source".into(),
                "epoch-source-old".into(),
                Arc::clone(&old_worker),
            )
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
            .register_connection(
                "test.parquet.worker".into(),
                "entry-source".into(),
                "epoch-source-new".into(),
                Arc::clone(&new_worker),
            )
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
            .register_connection(
                "test.parquet.worker".into(),
                "entry-revoke".into(),
                "epoch-revoke".into(),
                Arc::clone(&worker),
            )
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
            .register_connection(
                "test.parquet.worker".into(),
                "entry-epoch".into(),
                "epoch-old".into(),
                Arc::clone(&old_worker),
            )
            .unwrap();
        let old_route = registry.route("lifecycle.open").unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-epoch-test").unwrap();
        lock(&workbench.state).unwrap().sessions.insert(
            "handle-reused".into(),
            SessionRecord {
                route: old_route.clone(),
                target_kind: InspectionTargetKindV1::ParquetFile,
                worker_session_id: "session-reused".into(),
                opening_job_id: "opening-job-old".into(),
                source: DelegatedSource::local(
                    "source-reused".into(),
                    LocalSourceSelection::StandaloneFile(
                        &std::env::current_exe().unwrap().canonicalize().unwrap(),
                    ),
                )
                .unwrap(),
                presentation: SessionPresentationRecord {
                    attachment: HostSessionAttachment {
                        session_handle: "handle-reused".into(),
                        worker: old_route.worker,
                        source_reference: "source-reused".into(),
                    },
                    state: SessionPresentationState::Live,
                    private_overview: PrivateFormatPayload::new(Vec::new()).unwrap(),
                    sql_draft: String::new(),
                    validated_route_intent: None,
                    latest_run_id: None,
                    file_references: 1,
                    run_references: 0,
                },
            },
        );

        old_worker.abort();
        let (new_worker, new_runtime) = connected_worker("worker-epoch-new", 2);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-epoch".into(),
                "epoch-new".into(),
                Arc::clone(&new_worker),
            )
            .unwrap();

        let policy = frozen_policy();
        let query = workbench
            .prepare_session_query(
                "parquet.query",
                "handle-reused",
                PrivateFormatPayload::new(Vec::new()).unwrap(),
                policy,
            )
            .unwrap_err();
        assert_eq!(query.code, SelectedHostErrorCode::WorkerEpochFailed);
        assert_eq!(query.subject, "session-query-owner");

        let projection = workbench
            .project_retained(
                "lifecycle.project",
                "handle-reused",
                PrivateFormatPayload::new(Vec::new()).unwrap(),
            )
            .unwrap_err();
        assert_eq!(projection.code, SelectedHostErrorCode::WorkerEpochFailed);
        assert_eq!(projection.subject, "session-epoch");

        workbench.fence();
        let _ = workbench.shutdown();
        let _ = new_worker.shutdown();
        let _ = old_runtime.join();
        let _ = new_runtime.join();
    }

    #[test]
    fn open_receipt_attaches_one_opaque_handle_and_final_tab_close_releases_it() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker("worker-attach", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-attach".into(),
                "epoch-attach".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = Arc::new(process.create_workbench("window-attach").unwrap());
        let peer = process.create_workbench("window-peer-attach").unwrap();
        let (open_job, reference, _) = completed_open(&workbench, &worker, "open-attach");

        let first_workbench = Arc::clone(&workbench);
        let first_reference = reference.clone();
        let first_job = open_job.clone();
        let first = std::thread::spawn(move || {
            first_workbench
                .accept_decoded_result(&first_job, first_reference)
                .unwrap()
        });
        let second = workbench
            .accept_decoded_result(&open_job, reference)
            .unwrap();
        let first = first.join().unwrap();
        let first_attachment = first.attachment.unwrap();
        let second_attachment = second.attachment.unwrap();
        assert_eq!(first_attachment, second_attachment);
        assert_ne!(first_attachment.session_handle, "worker-session-reused");
        assert_eq!(first_attachment.worker.entry_reference, "entry-attach");
        assert_eq!(first_attachment.worker.epoch_reference, "epoch-attach");
        assert_eq!(workbench.ownership_snapshot().sessions, 1);

        let peer_error = peer
            .prepare_session_query(
                "parquet.query",
                &first_attachment.session_handle,
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap_err();
        assert_eq!(peer_error.code, SelectedHostErrorCode::OwnerMismatch);

        let query = workbench
            .submit_session_query(
                "parquet.query",
                &first_attachment.session_handle,
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let query_job = query.job_id.unwrap();
        let query_result = wait_for_result(&worker, &query_job);
        workbench.fetch_result(&query_job).unwrap().unwrap();
        workbench
            .accept_decoded_result(&query_job, query_result)
            .unwrap();
        let delivered_run = workbench.delivered_query_run(&query_job).unwrap();
        assert_eq!(
            delivered_run.session_handle,
            first_attachment.session_handle
        );
        assert_eq!(delivered_run.worker.worker_group_id, "test.parquet.worker");
        assert_eq!(
            delivered_run.envelope.target.target_kind,
            InspectionTargetKindV1::ParquetFile
        );
        assert_eq!(delivered_run.envelope.engine.engine_id, "datafusion");
        assert_eq!(
            delivered_run.envelope.engine.version,
            QueryEngineVersionV1::Available {
                version: "54.1.0".into()
            }
        );
        workbench
            .retain_session_reference(&first_attachment.session_handle, SessionReferenceKind::Run)
            .unwrap();
        assert_eq!(
            workbench.delivered_result_session_handle(&query_job),
            Some(first_attachment.session_handle.clone())
        );
        assert!(
            !workbench
                .release_session_reference(
                    &first_attachment.session_handle,
                    SessionReferenceKind::File,
                )
                .unwrap()
        );
        assert!(
            workbench
                .project_retained(
                    "lifecycle.project",
                    &first_attachment.session_handle,
                    PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                )
                .is_ok()
        );
        assert!(
            workbench
                .release_session_reference(
                    &first_attachment.session_handle,
                    SessionReferenceKind::Run,
                )
                .unwrap()
        );
        assert!(
            workbench
                .session_presentation(&first_attachment.session_handle)
                .is_err()
        );
        assert_eq!(
            workbench.delivered_result_session_handle(&query_job),
            Some(first_attachment.session_handle.clone())
        );
        assert!(workbench.fetch_result(&query_job).unwrap().is_some());
        wait_for_session_release(&worker, "worker-session-reused");

        let _ = worker.shutdown();
        let _ = runtime.join();
        assert_eq!(
            workbench.delivered_query_run(&query_job).unwrap().envelope,
            delivered_run.envelope
        );

        workbench.fence();
        peer.fence();
        let _ = workbench.shutdown();
        let _ = peer.shutdown();
    }

    #[test]
    fn closed_opening_and_private_decode_rejection_release_only_the_orphan() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (worker, runtime) = connected_worker("worker-orphan", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-orphan".into(),
                "epoch-orphan".into(),
                Arc::clone(&worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(registry));
        let workbench = process.create_workbench("window-orphan").unwrap();
        let (_, _, worker_session_id) = completed_open(&workbench, &worker, "open-closed");
        assert!(workbench.close_opening("open-closed").unwrap());
        wait_for_session_release(&worker, &worker_session_id);
        assert_eq!(workbench.ownership_snapshot().sessions, 0);

        let (second_worker, second_runtime) = connected_worker("worker-decode", 2);
        // Replace the cleanly stopped epoch with a fresh one so the test adapter
        // may intentionally reuse its private Session identity.
        worker.abort();
        process
            .worker_registry()
            .register_connection(
                "test.parquet.worker".into(),
                "entry-orphan".into(),
                "epoch-decode".into(),
                Arc::clone(&second_worker),
            )
            .unwrap();
        let (job_id, reference, worker_session_id) =
            completed_open(&workbench, &second_worker, "open-decode");
        workbench.fetch_result(&job_id).unwrap().unwrap();
        assert_eq!(
            workbench.discard_result(&job_id, reference).unwrap(),
            AckDisposition::Discarded
        );
        wait_for_session_release(&second_worker, &worker_session_id);
        assert_eq!(workbench.ownership_snapshot().sessions, 0);

        workbench.fence();
        let _ = workbench.shutdown();
        let _ = second_worker.shutdown();
        let _ = runtime.join();
        let _ = second_runtime.join();
    }

    #[test]
    fn epoch_loss_and_reopen_keep_only_draft_and_freshly_validated_route_intent() {
        let registry = Arc::new(FormatWorkerRegistry::default());
        let (old_worker, old_runtime) = connected_worker("worker-reopen-old", 1);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-reopen".into(),
                "epoch-reopen-old".into(),
                Arc::clone(&old_worker),
            )
            .unwrap();
        let process = Arc::new(ProcessWorkbenchRuntime::new(Arc::clone(&registry)));
        let workbench = process.create_workbench("window-reopen").unwrap();
        let (old_job, old_reference, _) =
            completed_open(&workbench, &old_worker, "open-reopen-old");
        let old_attachment = workbench
            .accept_decoded_result(&old_job, old_reference)
            .unwrap()
            .attachment
            .unwrap();
        workbench
            .update_session_presentation(
                &old_attachment.session_handle,
                "select * from data".into(),
                Some(PrivateFormatPayload::new(br#"{"node":"old"}"#.to_vec()).unwrap()),
                Some("run-old".into()),
            )
            .unwrap();

        old_worker.abort();
        assert_eq!(
            workbench
                .mark_worker_epoch_lost("entry-reopen", "epoch-reopen-old")
                .unwrap(),
            1
        );
        let (new_worker, new_runtime) = connected_worker("worker-reopen-new", 2);
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-reopen".into(),
                "epoch-reopen-new".into(),
                Arc::clone(&new_worker),
            )
            .unwrap();
        let old_call = workbench
            .prepare_session_query(
                "parquet.query",
                &old_attachment.session_handle,
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap_err();
        assert_eq!(old_call.code, SelectedHostErrorCode::WorkerEpochFailed);

        let seed = workbench
            .begin_reopen(&old_attachment.session_handle, "open-reopen-new")
            .unwrap();
        assert_eq!(seed.sql_draft, "select * from data");
        assert_eq!(
            seed.requested_route_intent.unwrap().as_bytes(),
            br#"{"node":"old"}"#
        );
        let (new_job, new_reference, worker_session_id) =
            completed_preaccepted_open(&workbench, &new_worker, "open-reopen-new");
        assert_eq!(worker_session_id, "worker-session-reused");
        let new_attachment = workbench
            .accept_decoded_result(&new_job, new_reference)
            .unwrap()
            .attachment
            .unwrap();
        assert_ne!(new_attachment.session_handle, old_attachment.session_handle);
        let presentation = workbench
            .session_presentation(&new_attachment.session_handle)
            .unwrap();
        assert_eq!(presentation.sql_draft, "select * from data");
        assert_eq!(presentation.latest_run_id, None);
        assert_eq!(presentation.validated_route_intent, None);
        assert!(
            workbench
                .session_presentation(&old_attachment.session_handle)
                .is_err()
        );
        let new_route = PrivateFormatPayload::new(br#"{"node":"new"}"#.to_vec()).unwrap();
        workbench
            .validate_reopened_route(&new_attachment.session_handle, Some(new_route.clone()))
            .unwrap();
        assert_eq!(
            workbench
                .session_presentation(&new_attachment.session_handle)
                .unwrap()
                .validated_route_intent,
            Some(new_route)
        );

        workbench.fence();
        let _ = workbench.shutdown();
        let _ = new_worker.shutdown();
        let _ = old_runtime.join();
        let _ = new_runtime.join();
    }

    #[test]
    fn query_only_worker_never_replaces_the_inspection_owner_for_a_session_route() {
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let owner_catalog = lifecycle_test_operation_catalog_v1(&platform);
        let mut query_only_catalog = owner_catalog.clone();
        query_only_catalog.inspection_target_kinds.clear();
        query_only_catalog
            .operations
            .retain(|operation| operation.operation_key == "lifecycle.query");
        let query = query_only_catalog.operations[0].query.as_mut().unwrap();
        query.default_for_owned_session = false;
        query.source_binding_kinds = vec![QuerySourceBindingKindV1::NamedSource];

        let registry = FormatWorkerRegistry::default();
        let (owner, owner_runtime) = connected_worker_with_catalog(
            "test.parquet.worker",
            "worker-query-owner",
            1,
            owner_catalog,
        );
        registry
            .register_connection(
                "test.parquet.worker".into(),
                "entry-query-owner".into(),
                "epoch-query-owner".into(),
                Arc::clone(&owner),
            )
            .unwrap();
        let (query_only, query_only_runtime) = connected_worker_with_catalog(
            "test.query-only.worker",
            "worker-query-only",
            1,
            query_only_catalog,
        );
        registry
            .register_connection(
                "test.query-only.worker".into(),
                "entry-query-only".into(),
                "epoch-query-only".into(),
                Arc::clone(&query_only),
            )
            .unwrap();

        assert_eq!(
            registry.route("lifecycle.query").err().unwrap().code,
            SelectedHostErrorCode::DuplicateOperation
        );
        let route = registry
            .route_session_query(
                "test.parquet.worker",
                InspectionTargetKindV1::ParquetFile,
                "parquet.query",
            )
            .unwrap();
        assert_eq!(route.worker.worker_group_id, "test.parquet.worker");

        owner.abort();
        let failed = registry
            .route_session_query(
                "test.parquet.worker",
                InspectionTargetKindV1::ParquetFile,
                "parquet.query",
            )
            .err()
            .unwrap();
        assert_eq!(failed.code, SelectedHostErrorCode::WorkerEpochFailed);
        assert_eq!(failed.subject, "session-owner");

        let _ = query_only.shutdown();
        let _ = owner_runtime.join();
        let _ = query_only_runtime.join();
    }

    fn completed_open(
        workbench: &Workbench,
        worker: &WorkerConnection,
        open_request_id: &str,
    ) -> (String, ResultReference, String) {
        let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
        workbench
            .accept_local_source(
                "lifecycle.open",
                open_request_id,
                LocalSourceSelection::StandaloneFile(&executable),
            )
            .unwrap();
        completed_preaccepted_open(workbench, worker, open_request_id)
    }

    fn completed_preaccepted_open(
        workbench: &Workbench,
        worker: &WorkerConnection,
        open_request_id: &str,
    ) -> (String, ResultReference, String) {
        let submission = workbench
            .submit_job(
                "lifecycle.open",
                &FormatJobTarget::Opening {
                    open_request_id: open_request_id.into(),
                },
                PrivateFormatPayload::new(br#"{}"#.to_vec()).unwrap(),
                frozen_policy(),
            )
            .unwrap();
        let job_id = submission.job_id.unwrap();
        let reference = wait_for_result(worker, &job_id);
        let worker_session_id = reference
            .published_session
            .as_ref()
            .and_then(|session| session.session_id.clone())
            .unwrap();
        workbench.fetch_result(&job_id).unwrap().unwrap();
        (job_id, reference, worker_session_id)
    }

    fn wait_for_result(worker: &WorkerConnection, job_id: &str) -> ResultReference {
        worker
            .wait_for_terminal(&JobReference {
                job_id: Some(job_id.into()),
            })
            .unwrap()
            .result
            .unwrap()
    }

    fn wait_for_session_release(worker: &WorkerConnection, worker_session_id: &str) {
        for _ in 0..100 {
            if worker
                .project_retained(
                    "lifecycle.project",
                    worker_session_id.into(),
                    br#"{}"#.to_vec(),
                )
                .is_err()
            {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("Worker Session was not released");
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
        connected_worker_with_catalog(
            "test.parquet.worker",
            process_epoch,
            connection_epoch,
            operation_catalog,
        )
    }

    fn connected_worker_with_catalog(
        worker_group_id: &str,
        process_epoch: &str,
        connection_epoch: u64,
        operation_catalog: prisena_format_plugin_contract::OperationCatalogV1,
    ) -> (
        Arc<WorkerConnection>,
        JoinHandle<Result<(), GrpcRuntimeError>>,
    ) {
        let artifact = ArtifactIdentity {
            manifest_sha256: Sha256Digest("a".repeat(64)),
            content_sha256: Sha256Digest("b".repeat(64)),
        };
        let selected_function_ids = operation_catalog
            .operations
            .iter()
            .map(|operation| operation.function_id.clone())
            .collect();
        let launch_nonce = "c".repeat(64);
        let (host_control, worker_control) = UnixStream::pair().unwrap();
        let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
        let runtime = GrpcWorkerRuntime::with_adapter(
            worker_control,
            worker_bulk,
            GrpcWorkerRuntimeConfig {
                operation_contract: operation_catalog.operation_contract.clone(),
                operation_catalog: operation_catalog.clone(),
                artifact: artifact.clone(),
                worker_group_id: worker_group_id.into(),
                launch_nonce: launch_nonce.clone(),
                process_epoch: process_epoch.into(),
                connection_epoch,
                submit_reply_delay: None,
                cancel_reply_delay: None,
                revoke_reply_delay: None,
                revoke_reply_nonce_override: None,
            },
            JobRuntimePolicy::default(),
            Arc::new(HostSessionAdapter::default()),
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
                selected_function_ids,
                policy: managed_operation_protocol_policy_v1(),
            },
        )
        .unwrap();
        (Arc::new(worker), runtime)
    }
}
