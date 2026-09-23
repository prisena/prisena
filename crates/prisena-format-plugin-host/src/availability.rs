use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use prisena_format_plugin_contract::{
    CAPABILITY_DIRECTORY_SCHEMA_V1, CapabilityDirectoryInvalidationV1,
    CapabilityDirectoryRootStatusV1, CapabilityDirectoryRootV1, FormatCapabilityDirectoryV1,
    InspectionTargetKindV1, MAX_ARTIFACT_FILES_PER_INVENTORY, MAX_ARTIFACT_FILES_PER_PACKAGE,
    MAX_ARTIFACT_TOTAL_BYTES_PER_INVENTORY, MAX_ARTIFACT_TOTAL_BYTES_PER_PACKAGE,
    MAX_CAPABILITY_DIRECTORY_BYTES, MAX_FORMATS_PER_PROVIDER, MAX_FUNCTION_IMPLEMENTATIONS,
    MAX_INVENTORY_BYTES, MAX_QUERY_TARGET_KINDS, MAX_RECOGNITION_BYTES_PER_CANDIDATE,
    MAX_RECOGNITION_RULES_PER_INVENTORY, MAX_SELECTED_PACKAGES, OperationCatalogV1,
    OperationClassV1, PluginInventoryV1, QualifiedFunctionImplementationV1, SelectedPackageV1,
    SelectedWorkerDeclarationV1, SelectedWorkerOperationV1, StartupAdmissionDiagnostic,
    StartupAdmissionDiagnosticCode, WorkerAvailabilityStatusV1, WorkerCapabilityEntryV1,
    WorkerLaunchPolicyV1, WorkerRecoveryStateV1,
};

use crate::WorkerConnection;
use crate::admission::{
    AdmissionOutcome, AdmittedPackage, AdmittedProvider, ExplicitInventoryProvider,
    InventoryProvider, PendingWorkerInventory, admit_loaded_package, inventory_fs_code,
    load_package_manifest, ready, valid_worker_display_name, validate_inventory_header,
};
use crate::catalog::HostCatalog;
use crate::diagnostic::diagnostic;
use crate::recognition::{CompiledFormatRecognition, RecognitionCatalog};
use crate::secure_fs::SecureDirectory;
use crate::supervision::{StartedInventory, supervise_pending_workers};
use crate::validation::{parse_decimal_u64, valid_digest, valid_id, valid_relative_path};

const MAX_PENDING_START_REQUESTS: usize = 4_096;
const PROCESS_LOSS_MONITOR_MILLIS: u64 = 20;
const STREAM_RANDOM_BYTES: usize = 16;

type DirectoryListener = Arc<dyn Fn(CapabilityDirectoryInvalidationV1) + Send + Sync + 'static>;

#[derive(Clone, Copy, Debug)]
pub struct AvailabilitySupervisorConfig {
    pub attach_operation_lanes: bool,
    pub package_verification_timeout: Duration,
    #[doc(hidden)]
    pub verification_start_delay: Duration,
    #[doc(hidden)]
    pub verification_delay_entry_id: Option<&'static str>,
}

impl Default for AvailabilitySupervisorConfig {
    fn default() -> Self {
        Self {
            attach_operation_lanes: true,
            package_verification_timeout: Duration::from_millis(
                prisena_format_plugin_contract::PACKAGE_VERIFICATION_TIMEOUT_MILLIS,
            ),
            verification_start_delay: Duration::ZERO,
            verification_delay_entry_id: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AvailabilityErrorCode {
    RootUnavailable,
    UnknownEntry,
    UnknownFunction,
    AmbiguousProvider,
    SelectionMismatch,
    Unavailable,
    Canceled,
    StaleStateRevision,
    RetryNotAllowed,
    ShuttingDown,
    BoundsExceeded,
    Internal,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AvailabilityError {
    pub code: AvailabilityErrorCode,
    pub subject: &'static str,
}

impl AvailabilityError {
    fn new(code: AvailabilityErrorCode, subject: &'static str) -> Self {
        Self { code, subject }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerAvailabilityRequest {
    pub request_reference: String,
    pub entry_reference: String,
}

/// A choice from this supervisor's trusted, fixed inventory. It binds an
/// operation before source acceptance without claiming its package is ready.
/// Only the supervisor can construct it; another inventory cannot reuse it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedOperationSelection {
    stream_id: String,
    entry_reference: String,
    worker_group_id: String,
    operation: SelectedWorkerOperationV1,
}

impl ValidatedOperationSelection {
    pub fn entry_reference(&self) -> &str {
        &self.entry_reference
    }
    pub fn worker_group_id(&self) -> &str {
        &self.worker_group_id
    }
    pub fn operation_key(&self) -> &str {
        &self.operation.operation_key
    }
    pub fn function_id(&self) -> &str {
        &self.operation.function_id
    }
    pub fn class(&self) -> OperationClassV1 {
        self.operation.class
    }
}

#[derive(Clone)]
pub struct ReadyWorker {
    pub entry_reference: String,
    pub worker_group_id: String,
    pub epoch_reference: String,
    pub connection: Arc<WorkerConnection>,
}

impl std::fmt::Debug for ReadyWorker {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ReadyWorker")
            .field("entry_reference", &self.entry_reference)
            .field("worker_group_id", &self.worker_group_id)
            .field("epoch_reference", &self.epoch_reference)
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub struct FormatCapabilitySupervisor {
    inner: Arc<SupervisorInner>,
}

struct SupervisorInner {
    provider: ExplicitInventoryProvider,
    catalog: HostCatalog,
    config: AvailabilitySupervisorConfig,
    state: Mutex<SupervisorState>,
    changed: Condvar,
    listener: Mutex<Option<DirectoryListener>>,
}

struct SupervisorState {
    stream_id: String,
    revision: u64,
    root_status: CapabilityDirectoryRootStatusV1,
    root_diagnostics: Vec<StartupAdmissionDiagnostic>,
    resource_root: Option<SecureDirectory>,
    entries: Vec<EntryState>,
    initial_started: bool,
    stopping: bool,
    next_request: u64,
    waiters: BTreeMap<u64, WaitingRequest>,
    active_tasks: usize,
}

struct EntryState {
    selection: SelectedPackageV1,
    entry_reference: String,
    state_revision: u64,
    status: WorkerAvailabilityStatusV1,
    recovery: WorkerRecoveryStateV1,
    epoch_reference: Option<String>,
    diagnostics: Vec<StartupAdmissionDiagnostic>,
    expected: Option<PackageExpectation>,
    verified: Option<PackageFacts>,
    pending: Option<PendingWorkerInventory>,
    started: Option<StartedInventory>,
    attempt: u64,
}

#[derive(Clone)]
struct PackageExpectation {
    package_id: String,
    worker_group_id: String,
    artifact: prisena_format_plugin_contract::ArtifactIdentity,
    format_ids: Vec<String>,
    inspection_target_kinds: Vec<InspectionTargetKindV1>,
    provided_function_ids: Vec<String>,
    function_ids: Vec<String>,
    operations: Vec<SelectedWorkerOperationV1>,
    artifact_paths: Vec<String>,
    artifact_files: usize,
    artifact_bytes: u64,
    recognition_rule_count: usize,
    recognition_magic_bytes: usize,
}

#[derive(Clone)]
struct PackageFacts {
    package_id: String,
    worker_group_id: String,
    artifact: prisena_format_plugin_contract::ArtifactIdentity,
    format_ids: Vec<String>,
    provided_function_ids: Vec<String>,
    function_ids: Vec<String>,
    operation_catalog: OperationCatalogV1,
    recognitions: Vec<CompiledFormatRecognition>,
    artifact_paths: Vec<String>,
    artifact_files: usize,
    artifact_bytes: u64,
    recognition_rule_count: usize,
    recognition_magic_bytes: usize,
}

struct VerificationSuccess {
    package: AdmittedPackage,
    artifact_paths: Vec<String>,
    artifact_files: usize,
    artifact_bytes: u64,
}

struct WaitingRequest {
    owner: String,
    entry_index: usize,
    attempt: u64,
}

#[derive(Clone, Copy)]
enum VerificationPurpose {
    FirstUse,
    Retry,
}

impl FormatCapabilitySupervisor {
    pub fn new(provider: ExplicitInventoryProvider, catalog: HostCatalog) -> Self {
        Self::with_config(provider, catalog, AvailabilitySupervisorConfig::default())
    }

    pub fn with_config(
        provider: ExplicitInventoryProvider,
        catalog: HostCatalog,
        config: AvailabilitySupervisorConfig,
    ) -> Self {
        let state = load_fixed_inventory(&provider, &catalog, config.attach_operation_lanes);
        Self {
            inner: Arc::new(SupervisorInner {
                provider,
                catalog,
                config,
                state: Mutex::new(state),
                changed: Condvar::new(),
                listener: Mutex::new(None),
            }),
        }
    }

    pub fn set_directory_listener(
        &self,
        listener: impl Fn(CapabilityDirectoryInvalidationV1) + Send + Sync + 'static,
    ) {
        *lock(&self.inner.listener) = Some(Arc::new(listener));
    }

    /// Begin all fixed-entry artifact checks once. The bounded declaration and
    /// ownership graph was established while loading the fixed inventory, so
    /// each entry can finish and launch without waiting for a peer's artifact
    /// tree or handshake.
    pub fn start(&self) {
        let checks = {
            let mut state = lock(&self.inner.state);
            if state.initial_started || state.stopping {
                return;
            }
            state.initial_started = true;
            if state.root_status != CapabilityDirectoryRootStatusV1::Ready {
                return;
            }
            let checks = state
                .entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    (entry.status == WorkerAvailabilityStatusV1::Checking)
                        .then_some((index, entry.attempt))
                })
                .collect::<Vec<_>>();
            state.active_tasks = state.active_tasks.saturating_add(checks.len());
            checks
        };
        for (index, attempt) in checks {
            spawn_verification(Arc::clone(&self.inner), index, attempt, None, true);
        }
    }

    pub fn read_directory(&self) -> Result<FormatCapabilityDirectoryV1, AvailabilityError> {
        let directory = {
            let state = lock(&self.inner.state);
            project_directory(&state, &self.inner.provider)
        };
        let encoded = serde_json::to_vec(&directory)
            .map_err(|_| AvailabilityError::new(AvailabilityErrorCode::Internal, "directory"))?;
        if encoded.len() > MAX_CAPABILITY_DIRECTORY_BYTES {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::BoundsExceeded,
                "directory",
            ));
        }
        Ok(directory)
    }

    pub fn directory_invalidation(&self) -> CapabilityDirectoryInvalidationV1 {
        let state = lock(&self.inner.state);
        invalidation(&state)
    }

    pub fn recognition_catalog(&self) -> RecognitionCatalog {
        let state = lock(&self.inner.state);
        let recognitions = state
            .entries
            .iter()
            .filter_map(|entry| entry.verified.as_ref())
            .flat_map(|verified| verified.recognitions.iter().cloned())
            .collect();
        RecognitionCatalog::new(recognitions)
    }

    pub fn begin_function_request(
        &self,
        function_id: &str,
        owner: impl Into<String>,
    ) -> Result<WorkerAvailabilityRequest, AvailabilityError> {
        let entry_index = {
            let state = lock(&self.inner.state);
            unique_entry(
                state
                    .entries
                    .iter()
                    .enumerate()
                    .filter_map(|(index, entry)| {
                        entry
                            .selection
                            .selected_functions
                            .iter()
                            .any(|candidate| candidate == function_id)
                            .then_some(index)
                    }),
                "function",
            )?
        };
        self.begin_entry_request(entry_index, owner.into())
    }

    pub fn begin_operation_request(
        &self,
        operation_key: &str,
        owner: impl Into<String>,
    ) -> Result<WorkerAvailabilityRequest, AvailabilityError> {
        let selection = self.resolve_operation(operation_key)?;
        self.begin_validated_operation_request(&selection, owner)
    }

    pub fn begin_function_request_for_provider(
        &self,
        worker_group_id: &str,
        function_id: &str,
        owner: impl Into<String>,
    ) -> Result<WorkerAvailabilityRequest, AvailabilityError> {
        let index = {
            let state = lock(&self.inner.state);
            unique_entry(
                state
                    .entries
                    .iter()
                    .enumerate()
                    .filter_map(|(index, entry)| {
                        entry
                            .expected
                            .as_ref()
                            .is_some_and(|expected| {
                                expected.worker_group_id == worker_group_id
                                    && expected.function_ids.iter().any(|id| id == function_id)
                            })
                            .then_some(index)
                    }),
                "function",
            )?
        };
        self.begin_entry_request(index, owner.into())
    }

    /// Legacy lookup succeeds only when the fixed inventory names one owner.
    /// Worker liveness never breaks a tie or selects a fallback provider.
    pub fn resolve_operation(
        &self,
        operation_key: &str,
    ) -> Result<ValidatedOperationSelection, AvailabilityError> {
        self.resolve_operation_selection(None, operation_key)
    }

    pub fn resolve_operation_for_provider(
        &self,
        worker_group_id: &str,
        operation_key: &str,
    ) -> Result<ValidatedOperationSelection, AvailabilityError> {
        self.resolve_operation_selection(Some(worker_group_id), operation_key)
    }

    /// Resolve an accepted semantic operation without starting its provider.
    pub fn resolve_function_for_provider(
        &self,
        worker_group_id: &str,
        function_id: &str,
    ) -> Result<ValidatedOperationSelection, AvailabilityError> {
        self.resolve_selection(Some(worker_group_id), |operation| {
            operation.function_id == function_id
        })
    }

    /// Settings can name a selected contribution even while it requires repair
    /// or explicit retry. This inspects only trusted fixed-inventory facts.
    pub fn declares_function_for_provider(&self, worker_group_id: &str, function_id: &str) -> bool {
        let state = lock(&self.inner.state);
        state.root_status == CapabilityDirectoryRootStatusV1::Ready
            && state.entries.iter().any(|entry| {
                entry.expected.as_ref().is_some_and(|expected| {
                    expected.worker_group_id == worker_group_id
                        && expected.function_ids.iter().any(|id| id == function_id)
                })
            })
    }

    fn resolve_operation_selection(
        &self,
        provider: Option<&str>,
        operation_key: &str,
    ) -> Result<ValidatedOperationSelection, AvailabilityError> {
        self.resolve_selection(provider, |operation| {
            operation.operation_key == operation_key
        })
    }

    fn resolve_selection(
        &self,
        provider: Option<&str>,
        matches: impl Fn(&SelectedWorkerOperationV1) -> bool,
    ) -> Result<ValidatedOperationSelection, AvailabilityError> {
        let state = lock(&self.inner.state);
        if state.stopping {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::ShuttingDown,
                "worker",
            ));
        }
        if state.root_status != CapabilityDirectoryRootStatusV1::Ready {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::RootUnavailable,
                "inventory",
            ));
        }
        let index = unique_entry(
            state
                .entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    entry
                        .expected
                        .as_ref()
                        .is_some_and(|expected| {
                            provider.is_none_or(|id| id == expected.worker_group_id)
                                && expected.operations.iter().any(|operation| {
                                    matches(operation)
                                        && expected.function_ids.contains(&operation.function_id)
                                })
                        })
                        .then_some(index)
                }),
            "operation",
        )?;
        let entry = &state.entries[index];
        if matches!(
            entry.status,
            WorkerAvailabilityStatusV1::Failed | WorkerAvailabilityStatusV1::Stopping
        ) {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::Unavailable,
                "worker",
            ));
        }
        let expected = entry.expected.as_ref().expect("resolved an expected entry");
        let mut operations = expected.operations.iter().filter(|operation| {
            matches(operation) && expected.function_ids.contains(&operation.function_id)
        });
        let operation = operations
            .next()
            .expect("resolved an expected operation")
            .clone();
        if operations.next().is_some() {
            return Err(AvailabilityError::new(
                AvailabilityErrorCode::AmbiguousProvider,
                "function-operation",
            ));
        }
        Ok(ValidatedOperationSelection {
            stream_id: state.stream_id.clone(),
            entry_reference: entry.entry_reference.clone(),
            worker_group_id: expected.worker_group_id.clone(),
            operation,
        })
    }

    pub fn begin_validated_operation_request(
        &self,
        selection: &ValidatedOperationSelection,
        owner: impl Into<String>,
    ) -> Result<WorkerAvailabilityRequest, AvailabilityError> {
        let index = {
            let state = lock(&self.inner.state);
            if state.stream_id != selection.stream_id {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::SelectionMismatch,
                    "inventory",
                ));
            }
            state
                .entries
                .iter()
                .position(|entry| {
                    entry.entry_reference == selection.entry_reference
                        && entry.expected.as_ref().is_some_and(|expected| {
                            expected.worker_group_id == selection.worker_group_id
                                && expected
                                    .function_ids
                                    .contains(&selection.operation.function_id)
                                && expected.operations.contains(&selection.operation)
                        })
                })
                .ok_or_else(|| {
                    AvailabilityError::new(AvailabilityErrorCode::SelectionMismatch, "operation")
                })?
        };
        self.begin_entry_request(index, owner.into())
    }

    fn begin_entry_request(
        &self,
        entry_index: usize,
        owner: String,
    ) -> Result<WorkerAvailabilityRequest, AvailabilityError> {
        let mut verification = None;
        let (request, event) = {
            let mut state = lock(&self.inner.state);
            if state.stopping {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::ShuttingDown,
                    "worker",
                ));
            }
            if state.root_status != CapabilityDirectoryRootStatusV1::Ready {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::RootUnavailable,
                    "inventory",
                ));
            }
            if state.waiters.len() >= MAX_PENDING_START_REQUESTS {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::BoundsExceeded,
                    "startup-requests",
                ));
            }
            if entry_index >= state.entries.len() {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::UnknownEntry,
                    "entry",
                ));
            }
            if matches!(
                state.entries[entry_index].status,
                WorkerAvailabilityStatusV1::Failed | WorkerAvailabilityStatusV1::Stopping
            ) {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::Unavailable,
                    "worker",
                ));
            }
            let request_id = state.next_request;
            state.next_request = state.next_request.checked_add(1).ok_or_else(|| {
                AvailabilityError::new(AvailabilityErrorCode::BoundsExceeded, "request")
            })?;
            let mut event = None;
            if state.entries[entry_index].status == WorkerAvailabilityStatusV1::NotStarted {
                let entry = &mut state.entries[entry_index];
                entry.attempt = entry.attempt.saturating_add(1);
                entry.status = WorkerAvailabilityStatusV1::Checking;
                entry.recovery = WorkerRecoveryStateV1::None;
                entry.diagnostics.clear();
                entry.pending = None;
                entry.state_revision = entry.state_revision.saturating_add(1);
                verification = Some((entry_index, entry.attempt));
                state.active_tasks = state.active_tasks.saturating_add(1);
                event = Some(commit(&mut state));
            }
            let request_attempt = state.entries[entry_index].attempt;
            state.waiters.insert(
                request_id,
                WaitingRequest {
                    owner,
                    entry_index,
                    attempt: request_attempt,
                },
            );
            (
                WorkerAvailabilityRequest {
                    request_reference: format!("request-{request_id}"),
                    entry_reference: state.entries[entry_index].entry_reference.clone(),
                },
                event,
            )
        };
        if let Some(event) = event {
            emit(&self.inner, event);
        }
        if let Some((index, attempt)) = verification {
            spawn_verification(
                Arc::clone(&self.inner),
                index,
                attempt,
                Some(VerificationPurpose::FirstUse),
                true,
            );
        }
        Ok(request)
    }

    pub fn wait_for_request(
        &self,
        request: &WorkerAvailabilityRequest,
    ) -> Result<ReadyWorker, AvailabilityError> {
        let request_id = parse_request_reference(&request.request_reference)?;
        let mut state = lock(&self.inner.state);
        loop {
            let Some(waiting) = state.waiters.get(&request_id) else {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::Canceled,
                    "request",
                ));
            };
            let entry_index = waiting.entry_index;
            if request.entry_reference != state.entries[entry_index].entry_reference {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::SelectionMismatch,
                    "entry",
                ));
            }
            if waiting.attempt != state.entries[entry_index].attempt {
                state.waiters.remove(&request_id);
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::Unavailable,
                    "worker-attempt",
                ));
            }
            let entry = &mut state.entries[entry_index];
            match entry.status {
                WorkerAvailabilityStatusV1::Ready => {
                    let verified = entry.verified.as_ref().ok_or_else(|| {
                        AvailabilityError::new(AvailabilityErrorCode::Internal, "worker")
                    })?;
                    let started = entry.started.as_ref().ok_or_else(|| {
                        AvailabilityError::new(AvailabilityErrorCode::Internal, "worker")
                    })?;
                    let connection = started
                        .worker_connections()
                        .into_iter()
                        .find_map(|(worker_group_id, connection)| {
                            (worker_group_id == verified.worker_group_id).then_some(connection)
                        })
                        .ok_or_else(|| {
                            AvailabilityError::new(AvailabilityErrorCode::Unavailable, "worker")
                        })?;
                    let ready = ReadyWorker {
                        entry_reference: entry.entry_reference.clone(),
                        worker_group_id: verified.worker_group_id.clone(),
                        epoch_reference: entry.epoch_reference.clone().ok_or_else(|| {
                            AvailabilityError::new(AvailabilityErrorCode::Internal, "epoch")
                        })?,
                        connection,
                    };
                    state.waiters.remove(&request_id);
                    return Ok(ready);
                }
                WorkerAvailabilityStatusV1::Failed => {
                    state.waiters.remove(&request_id);
                    return Err(AvailabilityError::new(
                        AvailabilityErrorCode::Unavailable,
                        "worker",
                    ));
                }
                WorkerAvailabilityStatusV1::Stopping => {
                    state.waiters.remove(&request_id);
                    return Err(AvailabilityError::new(
                        AvailabilityErrorCode::ShuttingDown,
                        "worker",
                    ));
                }
                WorkerAvailabilityStatusV1::Checking
                | WorkerAvailabilityStatusV1::NotStarted
                | WorkerAvailabilityStatusV1::Starting => {
                    state = self
                        .inner
                        .changed
                        .wait(state)
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                }
            }
        }
    }

    pub fn cancel_request(&self, request_reference: &str) -> bool {
        let Ok(request_id) = parse_request_reference(request_reference) else {
            return false;
        };
        let removed = lock(&self.inner.state)
            .waiters
            .remove(&request_id)
            .is_some();
        if removed {
            self.inner.changed.notify_all();
        }
        removed
    }

    pub fn cancel_owner(&self, owner: &str) -> usize {
        let removed = {
            let mut state = lock(&self.inner.state);
            let before = state.waiters.len();
            state.waiters.retain(|_, waiting| waiting.owner != owner);
            before - state.waiters.len()
        };
        if removed > 0 {
            self.inner.changed.notify_all();
        }
        removed
    }

    pub fn retry_failed_entry(
        &self,
        entry_reference: &str,
        expected_state_revision: u64,
    ) -> Result<CapabilityDirectoryInvalidationV1, AvailabilityError> {
        let (index, attempt, event) = {
            let mut state = lock(&self.inner.state);
            if state.stopping {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::ShuttingDown,
                    "worker",
                ));
            }
            let index = state
                .entries
                .iter()
                .position(|entry| entry.entry_reference == entry_reference)
                .ok_or_else(|| {
                    AvailabilityError::new(AvailabilityErrorCode::UnknownEntry, "entry")
                })?;
            if state.entries[index].state_revision != expected_state_revision {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::StaleStateRevision,
                    "entry-revision",
                ));
            }
            if state.entries[index].status != WorkerAvailabilityStatusV1::Failed
                || state.entries[index].recovery != WorkerRecoveryStateV1::Retryable
            {
                return Err(AvailabilityError::new(
                    AvailabilityErrorCode::RetryNotAllowed,
                    "entry",
                ));
            }
            let attempt = {
                let entry = &mut state.entries[index];
                entry.attempt = entry.attempt.saturating_add(1);
                entry.status = WorkerAvailabilityStatusV1::Checking;
                entry.recovery = WorkerRecoveryStateV1::None;
                entry.epoch_reference = None;
                entry.diagnostics.clear();
                entry.pending = None;
                entry.state_revision = entry.state_revision.saturating_add(1);
                entry.attempt
            };
            state.active_tasks = state.active_tasks.saturating_add(1);
            let event = commit(&mut state);
            (index, attempt, event)
        };
        emit(&self.inner, event.clone());
        spawn_verification(
            Arc::clone(&self.inner),
            index,
            attempt,
            Some(VerificationPurpose::Retry),
            true,
        );
        Ok(event)
    }

    pub fn ready_connections(&self) -> Vec<(String, Arc<WorkerConnection>)> {
        let state = lock(&self.inner.state);
        state
            .entries
            .iter()
            .filter_map(|entry| entry.started.as_ref())
            .flat_map(StartedInventory::worker_connections)
            .collect()
    }

    pub fn shutdown_pending(&self) -> bool {
        let state = lock(&self.inner.state);
        !state.stopping
    }

    pub fn shutdown(&self) {
        let (started, event) = {
            let mut state = lock(&self.inner.state);
            if state.stopping {
                return;
            }
            state.stopping = true;
            state.root_status = CapabilityDirectoryRootStatusV1::Stopping;
            state.waiters.clear();
            let mut started = Vec::new();
            for entry in &mut state.entries {
                entry.attempt = entry.attempt.saturating_add(1);
                entry.status = WorkerAvailabilityStatusV1::Stopping;
                entry.recovery = WorkerRecoveryStateV1::None;
                entry.epoch_reference = None;
                entry.pending = None;
                entry.state_revision = entry.state_revision.saturating_add(1);
                if let Some(worker) = entry.started.take() {
                    started.push(worker);
                }
            }
            let event = commit(&mut state);
            (started, event)
        };
        self.inner.changed.notify_all();
        emit(&self.inner, event);

        let shutdowns = started
            .into_iter()
            .map(|worker| std::thread::spawn(move || worker.shutdown()))
            .collect::<Vec<_>>();
        for shutdown in shutdowns {
            let _ = shutdown.join();
        }

        let mut state = lock(&self.inner.state);
        while state.active_tasks > 0 {
            state = self
                .inner
                .changed
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}

fn load_fixed_inventory(
    provider: &ExplicitInventoryProvider,
    catalog: &HostCatalog,
    require_operation_catalog: bool,
) -> SupervisorState {
    let stream_id = random_reference("availability");
    let failure = |code| SupervisorState {
        stream_id: stream_id.clone(),
        revision: 1,
        root_status: CapabilityDirectoryRootStatusV1::Failed,
        root_diagnostics: vec![diagnostic(code, "inventory")],
        resource_root: None,
        entries: Vec::new(),
        initial_started: false,
        stopping: false,
        next_request: 1,
        waiters: BTreeMap::new(),
        active_tasks: 0,
    };
    if !provider.resource_root().is_absolute()
        || !valid_relative_path(provider.inventory_relative_path())
    {
        return failure(StartupAdmissionDiagnosticCode::InvalidInventoryLocation);
    }
    if catalog.sha256() != provider.expected_function_catalog_sha256() {
        return failure(StartupAdmissionDiagnosticCode::FunctionCatalogMismatch);
    }
    let root = match SecureDirectory::open_root(provider.resource_root()) {
        Ok(root) => root,
        Err(error) => return failure(inventory_fs_code(error.kind)),
    };
    let bytes =
        match root.read_file_bounded(provider.inventory_relative_path(), MAX_INVENTORY_BYTES) {
            Ok(bytes) => bytes,
            Err(error) => return failure(inventory_fs_code(error.kind)),
        };
    let inventory: PluginInventoryV1 = match serde_json::from_slice(&bytes) {
        Ok(inventory) => inventory,
        Err(_) => return failure(StartupAdmissionDiagnosticCode::InvalidInventory),
    };
    let mut header_diagnostics = Vec::new();
    validate_inventory_header(&inventory, provider, &mut header_diagnostics);
    if !header_diagnostics.is_empty() {
        return failure(header_diagnostics[0].code);
    }
    if inventory.packages.len() > MAX_SELECTED_PACKAGES {
        return failure(StartupAdmissionDiagnosticCode::InventoryBoundsExceeded);
    }
    let mut entry_ids = BTreeSet::new();
    if inventory.packages.iter().any(|entry| {
        !valid_id(&entry.entry_id)
            || !valid_worker_display_name(&entry.display_name)
            || !entry_ids.insert(entry.entry_id.clone())
    }) {
        return failure(StartupAdmissionDiagnosticCode::InvalidIdentifier);
    }

    let mut entries = inventory
        .packages
        .into_iter()
        .map(|selection| {
            let expected = package_expectation(&selection, catalog, require_operation_catalog).ok();
            EntryState {
                selection,
                entry_reference: random_reference("worker-entry"),
                state_revision: 1,
                status: WorkerAvailabilityStatusV1::Checking,
                recovery: WorkerRecoveryStateV1::None,
                epoch_reference: None,
                diagnostics: Vec::new(),
                expected,
                verified: None,
                pending: None,
                started: None,
                attempt: 1,
            }
        })
        .collect::<Vec<_>>();

    let mut implicated = BTreeMap::<usize, StartupAdmissionDiagnosticCode>::new();
    let mut manifest_paths = BTreeMap::<String, Vec<usize>>::new();
    for (index, entry) in entries.iter().enumerate() {
        if !valid_relative_path(&entry.selection.manifest_path) {
            implicated
                .entry(index)
                .or_insert(StartupAdmissionDiagnosticCode::InvalidManifestPath);
        } else {
            manifest_paths
                .entry(entry.selection.manifest_path.to_ascii_lowercase())
                .or_default()
                .push(index);
        }
        if !valid_digest(&entry.selection.expected_artifact.manifest_sha256)
            || !valid_digest(&entry.selection.expected_artifact.content_sha256)
        {
            implicated
                .entry(index)
                .or_insert(StartupAdmissionDiagnosticCode::InvalidDigest);
        }
        if entry.selection.selected_functions.is_empty() {
            implicated
                .entry(index)
                .or_insert(StartupAdmissionDiagnosticCode::EmptyFunctionSelection);
        }
        let mut functions = BTreeSet::new();
        if entry.selection.selected_functions.iter().any(|function| {
            !valid_id(function)
                || catalog.function(function).is_none()
                || !functions.insert(function.as_str())
        }) {
            implicated
                .entry(index)
                .or_insert(StartupAdmissionDiagnosticCode::UnknownFunction);
        }
        if let Err(code) = package_expectation(&entry.selection, catalog, require_operation_catalog)
        {
            implicated.entry(index).or_insert(code);
        }
    }
    for indices in manifest_paths.values().filter(|indices| indices.len() > 1) {
        for index in indices {
            implicated
                .entry(*index)
                .or_insert(StartupAdmissionDiagnosticCode::DuplicateManifestPath);
        }
    }
    for (index, code) in implicated {
        fail_entry(
            &mut entries[index],
            code,
            WorkerRecoveryStateV1::RepairRequired,
        );
    }

    let root_failure = if entries.iter().any(|entry| entry.expected.is_none()) {
        Some(StartupAdmissionDiagnosticCode::InvalidInventory)
    } else {
        validate_initial_declaration_graph(
            &mut entries,
            catalog,
            provider.inventory_relative_path(),
        )
    };
    if let Some(code) = root_failure {
        for entry in &mut entries {
            if entry.status == WorkerAvailabilityStatusV1::Checking {
                fail_entry(entry, code, WorkerRecoveryStateV1::RepairRequired);
            }
        }
    }
    SupervisorState {
        stream_id,
        revision: 1,
        root_status: if root_failure.is_some() {
            CapabilityDirectoryRootStatusV1::Failed
        } else {
            CapabilityDirectoryRootStatusV1::Ready
        },
        root_diagnostics: root_failure
            .map(|code| vec![diagnostic(code, "inventory")])
            .unwrap_or_default(),
        resource_root: Some(root),
        entries,
        initial_started: false,
        stopping: false,
        next_request: 1,
        waiters: BTreeMap::new(),
        active_tasks: 0,
    }
}

fn package_expectation(
    selection: &SelectedPackageV1,
    catalog: &HostCatalog,
    require_operations: bool,
) -> Result<PackageExpectation, StartupAdmissionDiagnosticCode> {
    let SelectedWorkerDeclarationV1 {
        package_id,
        worker_group_id,
        format_ids,
        inspection_target_kinds,
        provided_function_ids,
        operations,
        artifact_paths,
        artifact_file_count,
        artifact_total_bytes,
        recognition_rule_count,
        recognition_magic_bytes,
    } = selection
        .expected_worker
        .as_ref()
        .ok_or(StartupAdmissionDiagnosticCode::InvalidInventory)?;
    if !valid_id(package_id) || !valid_id(worker_group_id) {
        return Err(StartupAdmissionDiagnosticCode::InvalidIdentifier);
    }
    let mut expected_formats = format_ids.clone();
    expected_formats.sort();
    if expected_formats.is_empty()
        || expected_formats.len() > MAX_FORMATS_PER_PROVIDER
        || expected_formats
            .iter()
            .any(|format| !valid_id(format) || catalog.format(format).is_none())
        || expected_formats.windows(2).any(|pair| pair[0] == pair[1])
    {
        return Err(StartupAdmissionDiagnosticCode::InvalidIdentifier);
    }
    let expected_format_set = expected_formats.iter().collect::<BTreeSet<_>>();
    let mut expected_targets = inspection_target_kinds.clone();
    expected_targets.sort();
    if expected_targets.len() > MAX_QUERY_TARGET_KINDS
        || expected_targets.windows(2).any(|pair| pair[0] == pair[1])
    {
        return Err(StartupAdmissionDiagnosticCode::DuplicateFormatOwner);
    }
    let mut expected_provided = provided_function_ids.clone();
    expected_provided.sort();
    if expected_provided.is_empty()
        || expected_provided.iter().any(|function| {
            !valid_id(function)
                || catalog.function(function).is_none_or(|definition| {
                    !expected_format_set.contains(&definition.owner_format_id)
                })
        })
        || expected_provided.windows(2).any(|pair| pair[0] == pair[1])
    {
        return Err(StartupAdmissionDiagnosticCode::UnknownFunction);
    }
    let expected_provided_set = expected_provided.iter().collect::<BTreeSet<_>>();
    let mut selected = selection.selected_functions.clone();
    selected.sort();
    if selected.is_empty()
        || selected.iter().any(|function| {
            !valid_id(function)
                || catalog.function(function).is_none()
                || !expected_provided_set.contains(function)
        })
        || selected.windows(2).any(|pair| pair[0] == pair[1])
    {
        return Err(StartupAdmissionDiagnosticCode::FunctionNotProvided);
    }
    let mut expected_operations = operations.clone();
    expected_operations.sort_by(|left, right| {
        left.operation_key
            .cmp(&right.operation_key)
            .then_with(|| left.function_id.cmp(&right.function_id))
    });
    if (require_operations && expected_operations.is_empty())
        || expected_operations.len() > MAX_FUNCTION_IMPLEMENTATIONS
        || expected_operations.iter().any(|operation| {
            !valid_id(&operation.operation_key)
                || !expected_provided_set.contains(&operation.function_id)
                || (operation.class == OperationClassV1::EngineExecution)
                    != catalog
                        .function(&operation.function_id)
                        .is_some_and(|function| {
                            function.build_group
                                == prisena_format_plugin_contract::CoarseBuildGroupKind::Query
                        })
        })
        || expected_operations
            .windows(2)
            .any(|pair| pair[0].operation_key == pair[1].operation_key)
    {
        return Err(StartupAdmissionDiagnosticCode::WorkerProtocolFailure);
    }
    let artifact_bytes = parse_decimal_u64(artifact_total_bytes)
        .ok_or(StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded)?;
    if *artifact_file_count > MAX_ARTIFACT_FILES_PER_PACKAGE
        || artifact_paths.len() != *artifact_file_count
        || artifact_bytes > MAX_ARTIFACT_TOTAL_BYTES_PER_PACKAGE
    {
        return Err(StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded);
    }
    let package_directory = Path::new(&selection.manifest_path)
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or(StartupAdmissionDiagnosticCode::InvalidManifestPath)?;
    let mut expected_artifact_paths = artifact_paths.clone();
    expected_artifact_paths.sort();
    let mut case_folded_paths = BTreeSet::new();
    for artifact_path in &expected_artifact_paths {
        let path = Path::new(artifact_path);
        if !valid_relative_path(artifact_path)
            || !path.starts_with(package_directory)
            || path == Path::new(&selection.manifest_path)
        {
            return Err(StartupAdmissionDiagnosticCode::InvalidArtifactPath);
        }
        if !case_folded_paths.insert(artifact_path.to_ascii_lowercase()) {
            return Err(StartupAdmissionDiagnosticCode::DuplicateArtifactPath);
        }
    }
    Ok(PackageExpectation {
        package_id: package_id.clone(),
        worker_group_id: worker_group_id.clone(),
        artifact: selection.expected_artifact.clone(),
        format_ids: expected_formats,
        inspection_target_kinds: expected_targets,
        provided_function_ids: expected_provided,
        function_ids: selected,
        operations: expected_operations,
        artifact_paths: expected_artifact_paths,
        artifact_files: *artifact_file_count,
        artifact_bytes,
        recognition_rule_count: *recognition_rule_count,
        recognition_magic_bytes: *recognition_magic_bytes,
    })
}

fn spawn_verification(
    inner: Arc<SupervisorInner>,
    index: usize,
    attempt: u64,
    purpose: Option<VerificationPurpose>,
    task_counted: bool,
) {
    std::thread::spawn(move || {
        let inputs = {
            let state = lock(&inner.state);
            if state.stopping
                || state
                    .entries
                    .get(index)
                    .is_none_or(|entry| entry.attempt != attempt)
            {
                None
            } else {
                state.resource_root.as_ref().and_then(|root| {
                    root.try_clone().ok().map(|root| {
                        (
                            root,
                            state.entries[index].selection.clone(),
                            inner.provider.expected_startup_contract().clone(),
                            inner.provider.host_platform().clone(),
                        )
                    })
                })
            }
        };
        let result = if let Some((root, selection, startup_contract, platform)) = inputs {
            if !inner.config.verification_start_delay.is_zero()
                && inner
                    .config
                    .verification_delay_entry_id
                    .is_none_or(|entry_id| entry_id == selection.entry_id)
            {
                std::thread::sleep(inner.config.verification_start_delay);
            }
            let (sender, receiver) = std::sync::mpsc::sync_channel(1);
            let catalog = inner.catalog.clone();
            let attach_operations = inner.config.attach_operation_lanes;
            std::thread::spawn(move || {
                let outcome = verify_entry(
                    root,
                    selection,
                    &startup_contract,
                    &platform,
                    &catalog,
                    attach_operations,
                );
                let _ = sender.send(outcome);
            });
            receiver
                .recv_timeout(inner.config.package_verification_timeout)
                .unwrap_or_else(|_| {
                    Err(diagnostic(
                        StartupAdmissionDiagnosticCode::PackageVerificationTimeout,
                        "worker-entry",
                    ))
                })
        } else {
            Err(diagnostic(
                StartupAdmissionDiagnosticCode::InventoryUnavailable,
                "worker-entry",
            ))
        };

        match purpose {
            None => complete_initial_verification(&inner, index, attempt, result),
            Some(purpose) => complete_reverification(&inner, index, attempt, purpose, result),
        }
        if task_counted {
            finish_task(&inner);
        }
    });
}

fn verify_entry(
    root: SecureDirectory,
    selection: SelectedPackageV1,
    startup_contract: &prisena_format_plugin_contract::StartupContractIdentity,
    platform: &prisena_format_plugin_contract::PlatformIdentity,
    catalog: &HostCatalog,
    attach_operations: bool,
) -> Result<VerificationSuccess, StartupAdmissionDiagnostic> {
    let loaded = load_package_manifest(&root, &selection, startup_contract, platform)?;
    let mut artifact_paths = loaded
        .manifest
        .artifact_files
        .iter()
        .map(|artifact| artifact.path.clone())
        .collect::<Vec<_>>();
    artifact_paths.sort();
    let artifact_files = loaded.manifest.artifact_files.len();
    let artifact_bytes = loaded
        .manifest
        .artifact_files
        .iter()
        .try_fold(0u64, |total, artifact| {
            parse_decimal_u64(&artifact.bytes).and_then(|bytes| total.checked_add(bytes))
        })
        .ok_or_else(|| {
            diagnostic(
                StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded,
                "worker-entry",
            )
        })?;
    let package = admit_loaded_package(&root, &loaded, catalog)?;
    if !matches!(package.provider, AdmittedProvider::WorkerGroup { .. }) {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::InvalidManifest,
            "worker-entry",
        ));
    }
    if attach_operations
        && package
            .verified_worker
            .as_ref()
            .and_then(|worker| worker.operation_catalog.as_ref())
            .is_none()
    {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::WorkerProtocolFailure,
            "worker-entry",
        ));
    }
    Ok(VerificationSuccess {
        package,
        artifact_paths,
        artifact_files,
        artifact_bytes,
    })
}

fn complete_initial_verification(
    inner: &Arc<SupervisorInner>,
    index: usize,
    attempt: u64,
    result: Result<VerificationSuccess, StartupAdmissionDiagnostic>,
) {
    let (event, launch) = {
        let mut state = lock(&inner.state);
        if state.stopping
            || state
                .entries
                .get(index)
                .is_none_or(|entry| entry.attempt != attempt)
        {
            return;
        }
        let mut launch = false;
        match result {
            Ok(success) => {
                let candidate =
                    package_facts_from_success(&success, inner.config.attach_operation_lanes);
                let identity_matches = candidate.as_ref().is_ok_and(|candidate| {
                    state.entries[index]
                        .expected
                        .as_ref()
                        .is_some_and(|expected| facts_match_expectation(candidate, expected))
                });
                if !identity_matches {
                    fail_entry(
                        &mut state.entries[index],
                        StartupAdmissionDiagnosticCode::ArtifactIdentityMismatch,
                        WorkerRecoveryStateV1::RepairRequired,
                    );
                } else if let Err(code) = install_verified_entry(&mut state, inner, index, success)
                {
                    fail_entry(
                        &mut state.entries[index],
                        code,
                        WorkerRecoveryStateV1::RepairRequired,
                    );
                } else {
                    let has_waiter = state
                        .waiters
                        .values()
                        .any(|waiting| waiting.entry_index == index);
                    launch = state.entries[index].selection.launch_policy
                        == WorkerLaunchPolicyV1::Eager
                        || has_waiter;
                    let entry = &mut state.entries[index];
                    entry.status = if launch {
                        WorkerAvailabilityStatusV1::Starting
                    } else {
                        WorkerAvailabilityStatusV1::NotStarted
                    };
                    entry.state_revision = entry.state_revision.saturating_add(1);
                    if launch {
                        state.active_tasks = state.active_tasks.saturating_add(1);
                    }
                }
            }
            Err(error) => {
                let recovery = recovery_for(error.code);
                fail_entry(&mut state.entries[index], error.code, recovery);
            }
        }
        (commit(&mut state), launch.then_some((index, attempt)))
    };
    inner.changed.notify_all();
    emit(inner, event);
    if let Some((index, attempt)) = launch {
        spawn_launch(Arc::clone(inner), index, attempt);
    }
}

fn validate_initial_declaration_graph(
    entries: &mut [EntryState],
    catalog: &HostCatalog,
    inventory_path: &str,
) -> Option<StartupAdmissionDiagnosticCode> {
    let mut implicated = BTreeMap::<usize, StartupAdmissionDiagnosticCode>::new();
    let mut packages = BTreeMap::<String, Vec<usize>>::new();
    let mut workers = BTreeMap::<String, Vec<usize>>::new();
    let mut inspection_targets = BTreeMap::<InspectionTargetKindV1, Vec<usize>>::new();
    let mut functions = BTreeMap::<String, Vec<usize>>::new();
    let mut resource_paths = BTreeMap::<String, Vec<usize>>::new();
    let mut selected = BTreeSet::<(usize, String)>::new();
    let mut artifact_files = 0usize;
    let mut artifact_bytes = 0u64;
    let mut implementations = 0usize;
    let mut recognition_rules = 0usize;
    let mut recognition_bytes = 0usize;
    for (index, entry) in entries.iter().enumerate() {
        let Some(package) = entry.expected.as_ref() else {
            continue;
        };
        artifact_files = artifact_files.saturating_add(package.artifact_files);
        artifact_bytes = artifact_bytes.saturating_add(package.artifact_bytes);
        recognition_rules = recognition_rules.saturating_add(package.recognition_rule_count);
        recognition_bytes = recognition_bytes.saturating_add(package.recognition_magic_bytes);
        packages
            .entry(package.package_id.clone())
            .or_default()
            .push(index);
        workers
            .entry(package.worker_group_id.clone())
            .or_default()
            .push(index);
        for target in &package.inspection_target_kinds {
            if *target != InspectionTargetKindV1::ParquetFile {
                inspection_targets.entry(*target).or_default().push(index);
            }
        }
        for function in &package.provided_function_ids {
            if catalog.function(function).is_some_and(|definition| {
                definition.owner_format_id != "parquet"
                    && definition.build_group
                        != prisena_format_plugin_contract::CoarseBuildGroupKind::Query
            }) {
                functions.entry(function.clone()).or_default().push(index);
            }
        }
        for function in &package.function_ids {
            selected.insert((index, function.clone()));
        }
        resource_paths
            .entry(entry.selection.manifest_path.to_ascii_lowercase())
            .or_default()
            .push(index);
        for artifact_path in &package.artifact_paths {
            resource_paths
                .entry(artifact_path.to_ascii_lowercase())
                .or_default()
                .push(index);
        }
        implementations = implementations.saturating_add(package.operations.len());
    }
    mark_collisions(
        &packages,
        StartupAdmissionDiagnosticCode::DuplicatePackage,
        &mut implicated,
    );
    mark_collisions(
        &workers,
        StartupAdmissionDiagnosticCode::DuplicateWorkerGroup,
        &mut implicated,
    );
    mark_collisions(
        &inspection_targets,
        StartupAdmissionDiagnosticCode::DuplicateFormatOwner,
        &mut implicated,
    );
    mark_collisions(
        &functions,
        StartupAdmissionDiagnosticCode::DuplicateFunctionOwner,
        &mut implicated,
    );
    mark_collisions(
        &resource_paths,
        StartupAdmissionDiagnosticCode::DuplicateArtifactPath,
        &mut implicated,
    );
    if let Some(indices) = resource_paths.get(&inventory_path.to_ascii_lowercase()) {
        for index in indices {
            implicated.insert(
                *index,
                StartupAdmissionDiagnosticCode::DuplicateArtifactPath,
            );
        }
    }
    for (owner, function) in &selected {
        let definition = catalog
            .function(function)
            .expect("individual admission validated every selected function");
        for requirement in &definition.requires {
            if !selected.contains(&(*owner, requirement.clone())) {
                let provided_elsewhere = selected.iter().any(|(_, id)| id == requirement);
                implicated.insert(
                    *owner,
                    if provided_elsewhere {
                        StartupAdmissionDiagnosticCode::CrossProviderRequirement
                    } else {
                        StartupAdmissionDiagnosticCode::IncompleteFunctionClosure
                    },
                );
            }
        }
    }

    if artifact_files > MAX_ARTIFACT_FILES_PER_INVENTORY
        || artifact_bytes > MAX_ARTIFACT_TOTAL_BYTES_PER_INVENTORY
        || implementations > MAX_FUNCTION_IMPLEMENTATIONS
        || recognition_rules > MAX_RECOGNITION_RULES_PER_INVENTORY
        || recognition_bytes > MAX_RECOGNITION_BYTES_PER_CANDIDATE
    {
        for (index, entry) in entries.iter().enumerate() {
            if entry.expected.is_some() {
                let code = if recognition_rules > MAX_RECOGNITION_RULES_PER_INVENTORY
                    || recognition_bytes > MAX_RECOGNITION_BYTES_PER_CANDIDATE
                {
                    StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded
                } else {
                    StartupAdmissionDiagnosticCode::InventoryBoundsExceeded
                };
                implicated.insert(index, code);
            }
        }
    }

    let root_bound_failure = if artifact_files > MAX_ARTIFACT_FILES_PER_INVENTORY
        || artifact_bytes > MAX_ARTIFACT_TOTAL_BYTES_PER_INVENTORY
        || implementations > MAX_FUNCTION_IMPLEMENTATIONS
    {
        Some(StartupAdmissionDiagnosticCode::InventoryBoundsExceeded)
    } else if recognition_rules > MAX_RECOGNITION_RULES_PER_INVENTORY
        || recognition_bytes > MAX_RECOGNITION_BYTES_PER_CANDIDATE
    {
        Some(StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded)
    } else {
        None
    };
    for (index, code) in implicated {
        if entries[index].status == WorkerAvailabilityStatusV1::Checking {
            fail_entry(
                &mut entries[index],
                code,
                WorkerRecoveryStateV1::RepairRequired,
            );
        }
    }
    root_bound_failure
}

fn mark_collisions<Key: Ord>(
    values: &BTreeMap<Key, Vec<usize>>,
    code: StartupAdmissionDiagnosticCode,
    implicated: &mut BTreeMap<usize, StartupAdmissionDiagnosticCode>,
) {
    for indices in values.values().filter(|indices| indices.len() > 1) {
        for index in indices {
            implicated.insert(*index, code);
        }
    }
}

fn install_verified_entry(
    state: &mut SupervisorState,
    inner: &SupervisorInner,
    index: usize,
    success: VerificationSuccess,
) -> Result<(), StartupAdmissionDiagnosticCode> {
    let verified = package_facts_from_success(&success, inner.config.attach_operation_lanes)?;
    let root = state
        .resource_root
        .as_ref()
        .ok_or(StartupAdmissionDiagnosticCode::InventoryUnavailable)?
        .try_clone()
        .map_err(|error| inventory_fs_code(error.kind))?;
    let pending = match ready(vec![success.package], &inner.provider, &inner.catalog, root) {
        AdmissionOutcome::PendingWorkers(pending) => pending,
        AdmissionOutcome::Ready(_) | AdmissionOutcome::Blocked(_) => {
            return Err(StartupAdmissionDiagnosticCode::InvalidManifest);
        }
    };
    let entry = &mut state.entries[index];
    entry.verified = Some(verified);
    entry.pending = Some(pending);
    entry.recovery = WorkerRecoveryStateV1::None;
    entry.epoch_reference = None;
    entry.diagnostics.clear();
    Ok(())
}

fn package_facts_from_success(
    success: &VerificationSuccess,
    _require_operation_catalog: bool,
) -> Result<PackageFacts, StartupAdmissionDiagnosticCode> {
    let operation_catalog = success
        .package
        .verified_worker
        .as_ref()
        .and_then(|worker| worker.operation_catalog.clone())
        .ok_or(StartupAdmissionDiagnosticCode::WorkerProtocolFailure)?;
    package_facts(
        &success.package,
        operation_catalog,
        success.artifact_files,
        success.artifact_bytes,
        success.artifact_paths.clone(),
    )
}

fn package_facts(
    package: &AdmittedPackage,
    operation_catalog: OperationCatalogV1,
    artifact_files: usize,
    artifact_bytes: u64,
    artifact_paths: Vec<String>,
) -> Result<PackageFacts, StartupAdmissionDiagnosticCode> {
    let AdmittedProvider::WorkerGroup { worker_group_id } = &package.provider;
    let mut format_ids = package
        .formats
        .iter()
        .map(|format| format.format_id.clone())
        .collect::<Vec<_>>();
    format_ids.sort();
    Ok(PackageFacts {
        package_id: package.package_id.clone(),
        worker_group_id: worker_group_id.clone(),
        artifact: package.artifact.clone(),
        format_ids,
        provided_function_ids: package.provided_functions.iter().cloned().collect(),
        function_ids: package.selected_functions.iter().cloned().collect(),
        operation_catalog,
        recognitions: package.recognitions.clone(),
        artifact_paths,
        artifact_files,
        artifact_bytes,
        recognition_rule_count: package.recognition_rule_count,
        recognition_magic_bytes: package.recognition_magic_bytes,
    })
}

fn complete_reverification(
    inner: &Arc<SupervisorInner>,
    index: usize,
    attempt: u64,
    purpose: VerificationPurpose,
    result: Result<VerificationSuccess, StartupAdmissionDiagnostic>,
) {
    let (event, launch) = {
        let mut state = lock(&inner.state);
        if state.stopping
            || state
                .entries
                .get(index)
                .is_none_or(|entry| entry.attempt != attempt)
        {
            return;
        }
        let success = match result {
            Ok(success) => success,
            Err(error) => {
                let recovery = recovery_for(error.code);
                fail_entry(&mut state.entries[index], error.code, recovery);
                let event = commit(&mut state);
                drop(state);
                inner.changed.notify_all();
                emit(inner, event);
                return;
            }
        };
        let candidate =
            match package_facts_from_success(&success, inner.config.attach_operation_lanes) {
                Ok(candidate) => candidate,
                Err(code) => {
                    fail_entry(
                        &mut state.entries[index],
                        code,
                        WorkerRecoveryStateV1::RepairRequired,
                    );
                    let event = commit(&mut state);
                    drop(state);
                    inner.changed.notify_all();
                    emit(inner, event);
                    return;
                }
            };
        // The fixed inventory graph was validated before any launch. A retry
        // can therefore remain local only if complete verification reproduces
        // that immutable declaration exactly; changed ownership or aggregate
        // facts are an artifact identity failure, never a new graph candidate.
        let graph_error = if state.entries[index]
            .expected
            .as_ref()
            .is_none_or(|expected| !facts_match_expectation(&candidate, expected))
        {
            Some(StartupAdmissionDiagnosticCode::ArtifactIdentityMismatch)
        } else {
            None
        };
        if let Some(code) = graph_error {
            fail_entry(
                &mut state.entries[index],
                code,
                WorkerRecoveryStateV1::RepairRequired,
            );
            let event = commit(&mut state);
            drop(state);
            inner.changed.notify_all();
            emit(inner, event);
            return;
        }
        if let Err(code) = install_verified_entry(&mut state, inner, index, success) {
            fail_entry(
                &mut state.entries[index],
                code,
                WorkerRecoveryStateV1::RepairRequired,
            );
            let event = commit(&mut state);
            drop(state);
            inner.changed.notify_all();
            emit(inner, event);
            return;
        }
        let has_waiter = state
            .waiters
            .values()
            .any(|waiting| waiting.entry_index == index);
        let should_launch = matches!(purpose, VerificationPurpose::Retry) || has_waiter;
        let entry = &mut state.entries[index];
        entry.status = if should_launch {
            WorkerAvailabilityStatusV1::Starting
        } else {
            WorkerAvailabilityStatusV1::NotStarted
        };
        entry.state_revision = entry.state_revision.saturating_add(1);
        if should_launch {
            state.active_tasks = state.active_tasks.saturating_add(1);
        }
        (
            commit(&mut state),
            should_launch.then_some((index, attempt)),
        )
    };
    inner.changed.notify_all();
    emit(inner, event);
    if let Some((index, attempt)) = launch {
        spawn_launch(Arc::clone(inner), index, attempt);
    }
}

fn facts_match_expectation(candidate: &PackageFacts, expected: &PackageExpectation) -> bool {
    let mut inspection_target_kinds = candidate.operation_catalog.inspection_target_kinds.clone();
    inspection_target_kinds.sort();
    let mut operations = candidate
        .operation_catalog
        .operations
        .iter()
        .map(|operation| SelectedWorkerOperationV1 {
            operation_key: operation.operation_key.clone(),
            function_id: operation.function_id.clone(),
            class: operation.class,
        })
        .collect::<Vec<_>>();
    operations.sort_by(|left, right| {
        left.operation_key
            .cmp(&right.operation_key)
            .then_with(|| left.function_id.cmp(&right.function_id))
    });
    candidate.package_id == expected.package_id
        && candidate.worker_group_id == expected.worker_group_id
        && candidate.artifact == expected.artifact
        && candidate.format_ids == expected.format_ids
        && inspection_target_kinds == expected.inspection_target_kinds
        && candidate.provided_function_ids == expected.provided_function_ids
        && candidate.function_ids == expected.function_ids
        && operations == expected.operations
        && candidate.artifact_paths == expected.artifact_paths
        && candidate.artifact_files == expected.artifact_files
        && candidate.artifact_bytes == expected.artifact_bytes
        && candidate.recognition_rule_count == expected.recognition_rule_count
        && candidate.recognition_magic_bytes == expected.recognition_magic_bytes
}

fn spawn_launch(inner: Arc<SupervisorInner>, index: usize, attempt: u64) {
    std::thread::spawn(move || {
        let pending = {
            let mut state = lock(&inner.state);
            if state.stopping
                || state.entries.get(index).is_none_or(|entry| {
                    entry.attempt != attempt || entry.status != WorkerAvailabilityStatusV1::Starting
                })
            {
                None
            } else {
                state.entries[index].pending.take()
            }
        };
        let result = pending
            .map(|pending| supervise_pending_workers(pending, inner.config.attach_operation_lanes));
        complete_launch(&inner, index, attempt, result);
        finish_task(&inner);
    });
}

fn complete_launch(
    inner: &Arc<SupervisorInner>,
    index: usize,
    attempt: u64,
    result: Option<Result<StartedInventory, crate::BlockedInventory>>,
) {
    let mut stale_started = None;
    let mut monitor = false;
    let event = {
        let mut state = lock(&inner.state);
        let current = !state.stopping
            && state.entries.get(index).is_some_and(|entry| {
                entry.attempt == attempt && entry.status == WorkerAvailabilityStatusV1::Starting
            });
        if !current {
            if let Some(Ok(started)) = result {
                stale_started = Some(started);
            }
            None
        } else {
            match result {
                Some(Ok(started)) => {
                    let entry = &mut state.entries[index];
                    let worker_group_id = entry
                        .verified
                        .as_ref()
                        .expect("starting entry is verified")
                        .worker_group_id
                        .clone();
                    if let Some(epoch) = started.worker_epoch(&worker_group_id) {
                        entry.epoch_reference = Some(format!("{}:{epoch}", entry.entry_reference));
                        entry.started = Some(started);
                        entry.status = WorkerAvailabilityStatusV1::Ready;
                        entry.recovery = WorkerRecoveryStateV1::None;
                        entry.diagnostics.clear();
                        entry.state_revision = entry.state_revision.saturating_add(1);
                        monitor = true;
                        Some(commit(&mut state))
                    } else {
                        fail_entry(
                            entry,
                            StartupAdmissionDiagnosticCode::WorkerProtocolFailure,
                            WorkerRecoveryStateV1::Retryable,
                        );
                        stale_started = Some(started);
                        Some(commit(&mut state))
                    }
                }
                Some(Err(blocked)) => {
                    let code = blocked.diagnostics.first().map_or(
                        StartupAdmissionDiagnosticCode::WorkerLaunchFailed,
                        |value| value.code,
                    );
                    let recovery = recovery_for(code);
                    fail_entry(&mut state.entries[index], code, recovery);
                    Some(commit(&mut state))
                }
                None => None,
            }
        }
    };
    if let Some(started) = stale_started {
        let _ = started.shutdown();
    }
    if let Some(event) = event {
        inner.changed.notify_all();
        emit(inner, event);
    }
    if monitor {
        spawn_monitor(Arc::clone(inner), index, attempt);
    }
}

fn spawn_monitor(inner: Arc<SupervisorInner>, index: usize, attempt: u64) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(PROCESS_LOSS_MONITOR_MILLIS));
            let failure = {
                let mut state = lock(&inner.state);
                if state.stopping
                    || state.entries.get(index).is_none_or(|entry| {
                        entry.attempt != attempt
                            || entry.status != WorkerAvailabilityStatusV1::Ready
                    })
                {
                    return;
                }
                let live = state.entries[index]
                    .started
                    .as_mut()
                    .is_some_and(StartedInventory::worker_epochs_are_live);
                if live {
                    None
                } else {
                    let entry = &mut state.entries[index];
                    let started = entry.started.take();
                    entry.status = WorkerAvailabilityStatusV1::Failed;
                    entry.recovery = WorkerRecoveryStateV1::CleanupPending;
                    entry.epoch_reference = None;
                    entry.diagnostics = vec![safe_entry_diagnostic(
                        &entry.selection.entry_id,
                        StartupAdmissionDiagnosticCode::WorkerProtocolFailure,
                    )];
                    entry.state_revision = entry.state_revision.saturating_add(1);
                    state.active_tasks = state.active_tasks.saturating_add(1);
                    Some((started, commit(&mut state)))
                }
            };
            let Some((started, event)) = failure else {
                continue;
            };
            inner.changed.notify_all();
            emit(&inner, event);
            spawn_cleanup(Arc::clone(&inner), index, attempt, started);
            return;
        }
    });
}

fn spawn_cleanup(
    inner: Arc<SupervisorInner>,
    index: usize,
    attempt: u64,
    started: Option<StartedInventory>,
) {
    std::thread::spawn(move || {
        if let Some(started) = started {
            let _ = started.shutdown();
        }
        let event = {
            let mut state = lock(&inner.state);
            if state.stopping
                || state.entries.get(index).is_none_or(|entry| {
                    entry.attempt != attempt
                        || entry.status != WorkerAvailabilityStatusV1::Failed
                        || entry.recovery != WorkerRecoveryStateV1::CleanupPending
                })
            {
                None
            } else {
                let entry = &mut state.entries[index];
                entry.recovery = WorkerRecoveryStateV1::Retryable;
                entry.state_revision = entry.state_revision.saturating_add(1);
                Some(commit(&mut state))
            }
        };
        if let Some(event) = event {
            inner.changed.notify_all();
            emit(&inner, event);
        }
        finish_task(&inner);
    });
}

fn project_directory(
    state: &SupervisorState,
    provider: &ExplicitInventoryProvider,
) -> FormatCapabilityDirectoryV1 {
    let workers = state
        .entries
        .iter()
        .map(|entry| {
            let verified = entry.verified.as_ref();
            WorkerCapabilityEntryV1 {
                entry_reference: entry.entry_reference.clone(),
                entry_id: entry.selection.entry_id.clone(),
                display_name: entry.selection.display_name.clone(),
                state_revision: entry.state_revision.to_string(),
                launch_policy: entry.selection.launch_policy,
                status: entry.status,
                recovery: entry.recovery,
                epoch_reference: entry.epoch_reference.clone(),
                expected_function_ids: entry.selection.selected_functions.clone(),
                verified_package_id: verified.map(|value| value.package_id.clone()),
                verified_worker_group_id: verified.map(|value| value.worker_group_id.clone()),
                verified_format_ids: verified
                    .map_or_else(Vec::new, |value| value.format_ids.clone()),
                verified_function_ids: verified
                    .map_or_else(Vec::new, |value| value.function_ids.clone()),
                diagnostics: entry.diagnostics.clone(),
            }
        })
        .collect();
    let mut implementations = state
        .entries
        .iter()
        .filter_map(|entry| {
            entry.verified.as_ref().map(|verified| {
                verified
                    .operation_catalog
                    .operations
                    .iter()
                    .map(|operation| QualifiedFunctionImplementationV1 {
                        entry_reference: entry.entry_reference.clone(),
                        worker_group_id: verified.worker_group_id.clone(),
                        operation_key: operation.operation_key.clone(),
                        function_id: operation.function_id.clone(),
                        class: operation.class,
                        operation_contract: verified.operation_catalog.operation_contract.clone(),
                        request_schema_sha256: operation.request_schema_sha256.clone(),
                        response_schema_sha256: operation.response_schema_sha256.clone(),
                    })
                    .collect::<Vec<_>>()
            })
        })
        .flatten()
        .collect::<Vec<_>>();
    implementations.sort_by(|left, right| {
        left.operation_key
            .cmp(&right.operation_key)
            .then_with(|| left.entry_reference.cmp(&right.entry_reference))
    });
    FormatCapabilityDirectoryV1 {
        schema_version: CAPABILITY_DIRECTORY_SCHEMA_V1.into(),
        stream_id: state.stream_id.clone(),
        revision: state.revision.to_string(),
        root: CapabilityDirectoryRootV1 {
            status: state.root_status,
            startup_contract: provider.expected_startup_contract().clone(),
            function_catalog_sha256: provider.expected_function_catalog_sha256().clone(),
            diagnostics: state.root_diagnostics.clone(),
        },
        workers,
        implementations,
    }
}

fn fail_entry(
    entry: &mut EntryState,
    code: StartupAdmissionDiagnosticCode,
    recovery: WorkerRecoveryStateV1,
) {
    entry.status = WorkerAvailabilityStatusV1::Failed;
    entry.recovery = recovery;
    entry.epoch_reference = None;
    entry.pending = None;
    entry.started = None;
    entry.diagnostics = vec![safe_entry_diagnostic(&entry.selection.entry_id, code)];
    entry.state_revision = entry.state_revision.saturating_add(1);
}

fn safe_entry_diagnostic(
    entry_id: &str,
    code: StartupAdmissionDiagnosticCode,
) -> StartupAdmissionDiagnostic {
    diagnostic(code, entry_id)
}

fn recovery_for(code: StartupAdmissionDiagnosticCode) -> WorkerRecoveryStateV1 {
    match code {
        StartupAdmissionDiagnosticCode::ManifestUnavailable
        | StartupAdmissionDiagnosticCode::ArtifactUnavailable
        | StartupAdmissionDiagnosticCode::PackageVerificationTimeout
        | StartupAdmissionDiagnosticCode::WorkerLaunchFailed
        | StartupAdmissionDiagnosticCode::WorkerHelloTimeout
        | StartupAdmissionDiagnosticCode::WorkerShutdownFailure => WorkerRecoveryStateV1::Retryable,
        _ => WorkerRecoveryStateV1::RepairRequired,
    }
}

fn commit(state: &mut SupervisorState) -> CapabilityDirectoryInvalidationV1 {
    state.revision = state.revision.saturating_add(1);
    invalidation(state)
}

fn invalidation(state: &SupervisorState) -> CapabilityDirectoryInvalidationV1 {
    CapabilityDirectoryInvalidationV1 {
        stream_id: state.stream_id.clone(),
        revision: state.revision.to_string(),
    }
}

fn emit(inner: &SupervisorInner, event: CapabilityDirectoryInvalidationV1) {
    let listener = lock(&inner.listener).clone();
    if let Some(listener) = listener {
        listener(event);
    }
}

fn finish_task(inner: &SupervisorInner) {
    let mut state = lock(&inner.state);
    state.active_tasks = state.active_tasks.saturating_sub(1);
    inner.changed.notify_all();
}

fn unique_entry(
    mut candidates: impl Iterator<Item = usize>,
    subject: &'static str,
) -> Result<usize, AvailabilityError> {
    let first = candidates
        .next()
        .ok_or_else(|| AvailabilityError::new(AvailabilityErrorCode::UnknownFunction, subject))?;
    if candidates.next().is_some() {
        return Err(AvailabilityError::new(
            AvailabilityErrorCode::AmbiguousProvider,
            subject,
        ));
    }
    Ok(first)
}

fn parse_request_reference(value: &str) -> Result<u64, AvailabilityError> {
    value
        .strip_prefix("request-")
        .filter(|digits| !digits.is_empty() && (*digits == "0" || !digits.starts_with('0')))
        .and_then(|digits| digits.parse().ok())
        .ok_or_else(|| AvailabilityError::new(AvailabilityErrorCode::UnknownEntry, "request"))
}

fn random_reference(prefix: &str) -> String {
    let mut bytes = [0u8; STREAM_RANDOM_BYTES];
    getrandom::fill(&mut bytes).expect("operating-system randomness is required for worker refs");
    let mut value = String::with_capacity(prefix.len() + 1 + bytes.len() * 2);
    value.push_str(prefix);
    value.push('-');
    for byte in bytes {
        use std::fmt::Write;
        write!(&mut value, "{byte:02x}").expect("writing to String cannot fail");
    }
    value
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
