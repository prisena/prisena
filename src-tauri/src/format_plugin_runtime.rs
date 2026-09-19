use std::path::PathBuf;
use std::sync::Arc;
#[cfg(feature = "compatibility-all")]
use std::sync::Mutex;

use prisena_core::workspace_root::{
    BoundWorkspaceFormatRecognizer, WorkspaceFormatRecognition, WorkspaceFormatRecognizer,
};
#[cfg(feature = "selected-worker")]
use prisena_format_plugin_host::contract::{
    FormatCapabilityDirectoryV1, FormatFunctionDecision, FormatFunctionDecisionKind,
    StartupAdmissionEnvelope,
};
use prisena_format_plugin_host::contract::{
    PlatformIdentity, StartupAdmissionDiagnostic, StartupAdmissionDiagnosticCode,
    StartupAdmissionState, managed_startup_contract_identity_v1,
};
#[cfg(feature = "compatibility-all")]
use prisena_format_plugin_host::managed_embedded_migration_provider_v1;
#[cfg(feature = "selected-worker")]
use prisena_format_plugin_host::{
    AvailabilityError, AvailabilityErrorCode, FormatCapabilitySupervisor, ReadyWorker,
};
use prisena_format_plugin_host::{
    ExplicitInventoryProvider, HostCatalog, RecognitionOutcome, RecognitionRejectionCode,
    RecognitionRoot,
};
#[cfg(feature = "compatibility-all")]
use prisena_format_plugin_host::{
    FunctionRuntimeStatus, RecognitionCatalog, StartedInventory, StartupOutcome,
    start_inventory_with_operations,
};
#[cfg(feature = "selected-worker")]
use serde::Deserialize;
#[cfg(feature = "selected-worker")]
use tauri::{AppHandle, Emitter};
use tauri::{Runtime, State};

const INVENTORY_FILE: &str = "inventory.json";
const BLOCKED_INVOKE_CODE: &str = "formatPluginStartupBlocked";
#[cfg(feature = "compatibility-all")]
pub(crate) const FUNCTION_UNAVAILABLE_CODE: &str = "formatPluginFunctionUnavailable";
#[cfg(feature = "compatibility-all")]
pub(crate) const WORKER_EPOCH_FAILED_CODE: &str = "formatPluginWorkerEpochFailed";
#[cfg(feature = "selected-worker")]
pub(crate) const CAPABILITY_DIRECTORY_CHANGED_EVENT: &str = "format-capability-directory-changed";

#[derive(Clone)]
pub(crate) struct FormatPluginRuntime {
    inner: Arc<RuntimeInner>,
}

struct RuntimeInner {
    presentation: StartupAdmissionState,
    #[cfg(feature = "compatibility-all")]
    recognition_catalog: Option<RecognitionCatalog>,
    #[cfg(feature = "compatibility-all")]
    owner: Mutex<RuntimeOwner>,
    #[cfg(feature = "selected-worker")]
    supervisor: Option<FormatCapabilitySupervisor>,
}

#[cfg(feature = "compatibility-all")]
enum RuntimeOwner {
    Started(StartedInventory),
    EpochFailed,
    Draining,
    Drained,
}

#[cfg(feature = "compatibility-all")]
enum FunctionGate {
    Available,
    NotSelected,
    WorkerEpochFailed,
    StartupBlocked,
}

struct BoundFormatRecognizer {
    runtime: FormatPluginRuntime,
    #[cfg(feature = "compatibility-all")]
    catalog: RecognitionCatalog,
    root: RecognitionRoot,
}

impl WorkspaceFormatRecognizer for FormatPluginRuntime {
    fn bind_local_root(
        &self,
        root: &std::path::Path,
    ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
        let root = RecognitionRoot::open_authorized(root)
            .map_err(|_| "formatPluginRecognitionRootUnavailable".to_owned())?;
        #[cfg(feature = "compatibility-all")]
        let catalog = self
            .inner
            .recognition_catalog
            .clone()
            .ok_or_else(|| "formatPluginStartupBlocked".to_owned())?;
        Ok(Arc::new(BoundFormatRecognizer {
            runtime: self.clone(),
            #[cfg(feature = "compatibility-all")]
            catalog,
            root,
        }))
    }
}

impl BoundWorkspaceFormatRecognizer for BoundFormatRecognizer {
    fn recognize(&self, candidate_relative_path: &std::path::Path) -> WorkspaceFormatRecognition {
        #[cfg(feature = "compatibility-all")]
        if !self.runtime.commands_are_ready() {
            return WorkspaceFormatRecognition::Unavailable {
                code: WORKER_EPOCH_FAILED_CODE.into(),
                retryable: false,
            };
        }
        #[cfg(feature = "compatibility-all")]
        let outcome = self
            .catalog
            .recognize_relative(&self.root, candidate_relative_path);
        #[cfg(feature = "selected-worker")]
        let outcome = self
            .runtime
            .supervisor()
            .map(|supervisor| {
                supervisor
                    .recognition_catalog()
                    .recognize_relative(&self.root, candidate_relative_path)
            })
            .unwrap_or(RecognitionOutcome::NotRecognized);
        match outcome {
            RecognitionOutcome::NotRecognized => WorkspaceFormatRecognition::NotTarget,
            RecognitionOutcome::Recognized { format_id, .. } => {
                WorkspaceFormatRecognition::Candidate { format_id }
            }
            RecognitionOutcome::Ambiguous { .. } => WorkspaceFormatRecognition::Unavailable {
                code: "ambiguousFormatRecognition".into(),
                retryable: false,
            },
            RecognitionOutcome::Rejected(rejection) => {
                let retryable = matches!(
                    rejection.code,
                    RecognitionRejectionCode::CandidateUnavailable
                        | RecognitionRejectionCode::CandidateChanged
                        | RecognitionRejectionCode::SourceIo
                );
                WorkspaceFormatRecognition::Unavailable {
                    code: "localReadFailed".into(),
                    retryable,
                }
            }
        }
    }
}

impl FormatPluginRuntime {
    pub(crate) fn initialize() -> Self {
        let platform = host_platform();
        let Some(platform_directory) = platform_directory(&platform) else {
            return Self::blocked(StartupAdmissionDiagnosticCode::PlatformMismatch, "platform");
        };
        let base = select_resource_base(
            std::env::current_exe()
                .ok()
                .as_deref()
                .and_then(packaged_resources_directory),
            cfg!(debug_assertions),
        );
        let Some(base) = base else {
            return Self::blocked(
                StartupAdmissionDiagnosticCode::InventoryUnavailable,
                "format-plugins",
            );
        };
        Self::from_resource_root(base.join(platform_directory), platform)
    }

    fn from_resource_root(resource_root: PathBuf, platform: PlatformIdentity) -> Self {
        let catalog = match configured_host_catalog() {
            Ok(catalog) => catalog,
            Err(_) => {
                return Self::blocked(
                    StartupAdmissionDiagnosticCode::InvalidInventory,
                    "host-catalog",
                );
            }
        };
        let provider = ExplicitInventoryProvider::new(
            resource_root,
            INVENTORY_FILE.into(),
            managed_startup_contract_identity_v1(&platform),
            catalog.sha256().clone(),
            platform,
        );
        #[cfg(feature = "compatibility-all")]
        match start_inventory_with_operations(&provider, &catalog) {
            StartupOutcome::Ready(started) => {
                let presentation = started.presentation();
                let recognition_catalog = started.recognition_catalog();
                Self {
                    inner: Arc::new(RuntimeInner {
                        presentation,
                        recognition_catalog: Some(recognition_catalog),
                        owner: Mutex::new(RuntimeOwner::Started(started)),
                    }),
                }
            }
            StartupOutcome::Blocked(blocked) => Self {
                inner: Arc::new(RuntimeInner {
                    presentation: blocked.presentation(),
                    recognition_catalog: None,
                    owner: Mutex::new(RuntimeOwner::Drained),
                }),
            },
        }
        #[cfg(feature = "selected-worker")]
        {
            let supervisor = FormatCapabilitySupervisor::new(provider, catalog.clone());
            let presentation = selected_startup_presentation(&supervisor, &catalog);
            Self {
                inner: Arc::new(RuntimeInner {
                    presentation,
                    supervisor: Some(supervisor),
                }),
            }
        }
    }

    fn blocked(code: StartupAdmissionDiagnosticCode, subject: &str) -> Self {
        Self {
            inner: Arc::new(RuntimeInner {
                presentation: StartupAdmissionState::Blocked {
                    diagnostics: vec![StartupAdmissionDiagnostic {
                        code,
                        subject: subject.into(),
                    }],
                },
                #[cfg(feature = "compatibility-all")]
                recognition_catalog: None,
                #[cfg(feature = "compatibility-all")]
                owner: Mutex::new(RuntimeOwner::Drained),
                #[cfg(feature = "selected-worker")]
                supervisor: None,
            }),
        }
    }

    pub(crate) fn presentation(&self) -> StartupAdmissionState {
        self.inner.presentation.clone()
    }

    #[cfg(feature = "selected-worker")]
    fn supervisor(&self) -> Option<&FormatCapabilitySupervisor> {
        self.inner.supervisor.as_ref()
    }

    #[cfg(feature = "selected-worker")]
    pub(crate) fn install_directory_events<R: Runtime>(&self, app: AppHandle<R>) {
        if let Some(supervisor) = self.supervisor() {
            supervisor.set_directory_listener(move |event| {
                let _ = app.emit(CAPABILITY_DIRECTORY_CHANGED_EVENT, event);
            });
            supervisor.start();
        }
    }

    #[cfg(feature = "selected-worker")]
    pub(crate) fn acquire_operation(
        &self,
        operation_key: &str,
        owner: &str,
    ) -> Result<ReadyWorker, String> {
        let supervisor = self
            .supervisor()
            .ok_or_else(|| BLOCKED_INVOKE_CODE.to_owned())?;
        let request = supervisor
            .begin_operation_request(operation_key, owner)
            .map_err(availability_error)?;
        supervisor
            .wait_for_request(&request)
            .map_err(availability_error)
    }

    #[cfg(feature = "selected-worker")]
    pub(crate) fn cancel_owner(&self, owner: &str) -> usize {
        self.supervisor()
            .map_or(0, |supervisor| supervisor.cancel_owner(owner))
    }

    #[cfg(feature = "compatibility-all")]
    pub(crate) fn commands_are_ready(&self) -> bool {
        if !matches!(self.inner.presentation, StartupAdmissionState::Ready { .. }) {
            return false;
        }
        let mut owner = self
            .inner
            .owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let live = match &mut *owner {
            RuntimeOwner::Started(started) => started.worker_epochs_are_live(),
            RuntimeOwner::EpochFailed | RuntimeOwner::Draining | RuntimeOwner::Drained => false,
        };
        if !live && matches!(*owner, RuntimeOwner::Started(_)) {
            let failed = std::mem::replace(&mut *owner, RuntimeOwner::EpochFailed);
            drop(owner);
            drop(failed);
        }
        live
    }

    #[cfg(all(test, feature = "compatibility-all"))]
    pub(crate) fn allows_invoke(&self, command: &str) -> bool {
        self.invoke_rejection_code(command).is_none()
    }

    #[cfg(feature = "selected-worker")]
    fn invoke_rejection_code(&self, _command: &str) -> Option<&'static str> {
        None
    }

    #[cfg(feature = "compatibility-all")]
    fn invoke_rejection_code(&self, command: &str) -> Option<&'static str> {
        if command == "get_format_plugin_startup" {
            return None;
        }
        if self.commands_are_ready() {
            return None;
        }
        let owner = self
            .inner
            .owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Some(if matches!(*owner, RuntimeOwner::EpochFailed) {
            WORKER_EPOCH_FAILED_CODE
        } else {
            BLOCKED_INVOKE_CODE
        })
    }

    #[cfg(all(test, feature = "compatibility-all"))]
    pub(crate) fn is_function_available(&self, function_id: &str) -> bool {
        matches!(self.function_gate(function_id), FunctionGate::Available)
    }

    #[cfg(feature = "compatibility-all")]
    pub(crate) fn require_function(&self, function_id: &str) -> Result<(), &'static str> {
        match self.function_selection(function_id)? {
            true => Ok(()),
            false => Err(FUNCTION_UNAVAILABLE_CODE),
        }
    }

    #[cfg(feature = "compatibility-all")]
    pub(crate) fn function_selection(&self, function_id: &str) -> Result<bool, &'static str> {
        match self.function_gate(function_id) {
            FunctionGate::Available => Ok(true),
            FunctionGate::NotSelected => Ok(false),
            FunctionGate::WorkerEpochFailed => Err(WORKER_EPOCH_FAILED_CODE),
            FunctionGate::StartupBlocked => Err(BLOCKED_INVOKE_CODE),
        }
    }

    #[cfg(feature = "compatibility-all")]
    fn function_gate(&self, function_id: &str) -> FunctionGate {
        let mut owner = self
            .inner
            .owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let status = match &mut *owner {
            RuntimeOwner::Started(started) => started.function_runtime_status(function_id),
            RuntimeOwner::EpochFailed => return FunctionGate::WorkerEpochFailed,
            RuntimeOwner::Draining | RuntimeOwner::Drained => return FunctionGate::StartupBlocked,
        };
        match status {
            FunctionRuntimeStatus::Available => FunctionGate::Available,
            FunctionRuntimeStatus::NotSelected => FunctionGate::NotSelected,
            FunctionRuntimeStatus::WorkerEpochFailed => {
                let failed = std::mem::replace(&mut *owner, RuntimeOwner::EpochFailed);
                drop(owner);
                drop(failed);
                FunctionGate::WorkerEpochFailed
            }
        }
    }

    #[cfg(all(test, feature = "compatibility-all"))]
    pub(crate) fn checked_for_test() -> Self {
        let platform = host_platform();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources/format-plugins")
            .join(platform_directory(&platform).expect("tests run on a supported macOS target"));
        Self::from_resource_root(root, platform)
    }

    #[cfg(feature = "selected-worker")]
    pub(crate) fn shutdown_pending(&self) -> bool {
        self.supervisor()
            .is_some_and(FormatCapabilitySupervisor::shutdown_pending)
    }

    #[cfg(feature = "compatibility-all")]
    pub(crate) fn shutdown_pending(&self) -> bool {
        matches!(
            *self
                .inner
                .owner
                .lock()
                .expect("format plugin owner poisoned"),
            RuntimeOwner::Started(_) | RuntimeOwner::Draining
        )
    }

    #[cfg(feature = "selected-worker")]
    pub(crate) fn shutdown(&self) -> Result<(), StartupAdmissionDiagnostic> {
        if let Some(supervisor) = self.supervisor() {
            supervisor.shutdown();
        }
        Ok(())
    }

    #[cfg(feature = "compatibility-all")]
    pub(crate) fn shutdown(&self) -> Result<(), StartupAdmissionDiagnostic> {
        let started = {
            let mut owner = self
                .inner
                .owner
                .lock()
                .expect("format plugin owner poisoned");
            let current = std::mem::replace(&mut *owner, RuntimeOwner::Draining);
            match current {
                RuntimeOwner::Started(started) => Some(started),
                RuntimeOwner::Draining => {
                    *owner = RuntimeOwner::Draining;
                    None
                }
                RuntimeOwner::Drained => {
                    *owner = RuntimeOwner::Drained;
                    return Ok(());
                }
                RuntimeOwner::EpochFailed => {
                    *owner = RuntimeOwner::EpochFailed;
                    return Ok(());
                }
            }
        };
        let result = match started {
            Some(started) => started.shutdown(),
            None => return Ok(()),
        };
        *self
            .inner
            .owner
            .lock()
            .expect("format plugin owner poisoned") = RuntimeOwner::Drained;
        result
    }

    /// Selected supervision reaches its terminal state inside `shutdown`.
    #[cfg(feature = "selected-worker")]
    pub(crate) fn ensure_shutdown_terminal(&self) {}

    /// End the exit latch even if the blocking shutdown task panicked. Dropping
    /// a still-started inventory invokes its process-group abort path.
    #[cfg(feature = "compatibility-all")]
    pub(crate) fn ensure_shutdown_terminal(&self) {
        let mut owner = self
            .inner
            .owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let previous = std::mem::replace(&mut *owner, RuntimeOwner::Drained);
        drop(previous);
    }
}

fn configured_host_catalog() -> Result<HostCatalog, prisena_format_plugin_host::CatalogError> {
    #[cfg(feature = "compatibility-all")]
    {
        HostCatalog::managed([managed_embedded_migration_provider_v1()])
    }
    #[cfg(feature = "selected-worker")]
    {
        HostCatalog::managed(Vec::new())
    }
}

#[cfg(feature = "selected-worker")]
fn selected_startup_presentation(
    supervisor: &FormatCapabilitySupervisor,
    catalog: &HostCatalog,
) -> StartupAdmissionState {
    let Ok(directory) = supervisor.read_directory() else {
        return StartupAdmissionState::Blocked {
            diagnostics: vec![StartupAdmissionDiagnostic {
                code: StartupAdmissionDiagnosticCode::InventoryBoundsExceeded,
                subject: "capability-directory".into(),
            }],
        };
    };
    let selected = directory
        .workers
        .iter()
        .flat_map(|worker| worker.expected_function_ids.iter().cloned())
        .collect::<std::collections::BTreeSet<_>>();
    StartupAdmissionState::Ready {
        snapshot: StartupAdmissionEnvelope {
            startup_contract: directory.root.startup_contract,
            function_catalog_sha256: directory.root.function_catalog_sha256,
            functions: catalog
                .functions()
                .map(|function| FormatFunctionDecision {
                    function_id: function.function_id.clone(),
                    owner_format_id: function.owner_format_id.clone(),
                    decision: if selected.contains(&function.function_id) {
                        FormatFunctionDecisionKind::Available
                    } else {
                        FormatFunctionDecisionKind::NotSelected
                    },
                })
                .collect(),
        },
    }
}

#[cfg(feature = "selected-worker")]
fn availability_error(error: AvailabilityError) -> String {
    match error.code {
        AvailabilityErrorCode::RootUnavailable => "formatCapabilityDirectoryUnavailable",
        AvailabilityErrorCode::UnknownEntry => "formatCapabilityEntryUnknown",
        AvailabilityErrorCode::UnknownFunction => "formatPluginOperationUnavailable",
        AvailabilityErrorCode::Unavailable => "formatPluginWorkerUnavailable",
        AvailabilityErrorCode::Canceled => "formatPluginAvailabilityRequestCanceled",
        AvailabilityErrorCode::StaleStateRevision => "formatCapabilityStateRevisionStale",
        AvailabilityErrorCode::RetryNotAllowed => "formatCapabilityRetryNotAllowed",
        AvailabilityErrorCode::ShuttingDown => "formatPluginShutdownInProgress",
        AvailabilityErrorCode::BoundsExceeded => "formatCapabilityBoundsExceeded",
        AvailabilityErrorCode::Internal => "formatCapabilityInternalFailure",
    }
    .into()
}

#[tauri::command]
pub(crate) fn get_format_plugin_startup(
    state: State<'_, FormatPluginRuntime>,
) -> StartupAdmissionState {
    state.presentation()
}

#[cfg(feature = "selected-worker")]
#[tauri::command]
pub(crate) fn read_format_capability_directory(
    state: State<'_, FormatPluginRuntime>,
) -> Result<FormatCapabilityDirectoryV1, String> {
    state
        .supervisor()
        .ok_or_else(|| BLOCKED_INVOKE_CODE.to_owned())?
        .read_directory()
        .map_err(availability_error)
}

#[cfg(feature = "selected-worker")]
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RetryFormatCapabilityEntryRequest {
    entry_reference: String,
    state_revision: String,
}

#[cfg(feature = "selected-worker")]
#[tauri::command]
pub(crate) fn retry_format_capability_entry(
    state: State<'_, FormatPluginRuntime>,
    request: RetryFormatCapabilityEntryRequest,
) -> Result<FormatCapabilityDirectoryV1, String> {
    let state_revision = request
        .state_revision
        .parse::<u64>()
        .ok()
        .filter(|revision| revision.to_string() == request.state_revision)
        .ok_or_else(|| "formatCapabilityStateRevisionInvalid".to_owned())?;
    let supervisor = state
        .supervisor()
        .ok_or_else(|| BLOCKED_INVOKE_CODE.to_owned())?;
    supervisor
        .retry_failed_entry(&request.entry_reference, state_revision)
        .map_err(availability_error)?;
    supervisor.read_directory().map_err(availability_error)
}

pub(crate) fn guard_invoke_handler<R: Runtime>(
    commands: Box<tauri::ipc::InvokeHandler<R>>,
) -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        let rejection = invoke
            .message
            .state_ref()
            .get::<FormatPluginRuntime>()
            .invoke_rejection_code(invoke.message.command());
        match rejection {
            None => commands(invoke),
            Some(code) => {
                invoke.resolver.reject(code);
                true
            }
        }
    }
}

#[cfg(feature = "compatibility-all")]
pub(crate) fn open_function_id(format_id: &str) -> Option<&'static str> {
    match format_id {
        "parquet" => Some("parquet.open"),
        "paimon" => Some("paimon.open"),
        _ => None,
    }
}

#[cfg(feature = "compatibility-all")]
pub(crate) fn query_function_id(format_id: &str) -> Option<&'static str> {
    match format_id {
        "parquet" => Some("parquet.query"),
        "paimon" => Some("paimon.query"),
        _ => None,
    }
}

fn host_platform() -> PlatformIdentity {
    PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    }
}

fn select_resource_base(resource_dir: Option<PathBuf>, debug_build: bool) -> Option<PathBuf> {
    match resource_dir {
        Some(resource_dir) => Some(resource_dir.join("format-plugins")),
        _ if debug_build => Some(debug_resource_base()),
        None => None,
    }
}

fn debug_resource_base() -> PathBuf {
    #[cfg(feature = "compatibility-all")]
    {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/format-plugins")
    }
    #[cfg(feature = "selected-worker")]
    {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("src-tauri is directly under the repository root")
            .join(".scratch/format-build/staging/active/format-plugins")
    }
}

fn packaged_resources_directory(executable: &std::path::Path) -> Option<PathBuf> {
    let macos = executable.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("app")))
    .then(|| contents.join("Resources"))
}

fn platform_directory(platform: &PlatformIdentity) -> Option<String> {
    if platform.operating_system != "macos"
        || !matches!(platform.architecture.as_str(), "aarch64" | "x86_64")
    {
        return None;
    }
    Some(format!(
        "{}-{}",
        platform.operating_system, platform.architecture
    ))
}

#[cfg(all(test, feature = "compatibility-all"))]
mod tests {
    use std::fs;

    use super::*;
    use tauri::ipc::{CallbackFn, InvokeBody, InvokeHandler};
    use tauri::test::{
        INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
    };
    use tauri::webview::InvokeRequest;
    use tauri::{WebviewUrl, WebviewWindowBuilder};

    #[tauri::command]
    fn forbidden_probe() -> &'static str {
        "must-not-run"
    }

    fn checked_resource_root() -> PathBuf {
        let platform = host_platform();
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources/format-plugins")
            .join(platform_directory(&platform).unwrap())
    }

    #[test]
    fn checked_embedded_inventory_is_ready_before_any_renderer() {
        let runtime =
            FormatPluginRuntime::from_resource_root(checked_resource_root(), host_platform());
        let StartupAdmissionState::Ready { snapshot } = runtime.presentation() else {
            panic!("checked startup inventory was blocked");
        };
        // The envelope names the complete managed catalog; the compatibility
        // inventory selects only the two in-process formats' functions.
        assert_eq!(
            snapshot.functions.len(),
            prisena_format_plugin_host::contract::managed_function_catalog_v1()
                .functions
                .len()
        );
        assert_eq!(
            snapshot
                .functions
                .iter()
                .filter(|function| {
                    function.decision
                        == prisena_format_plugin_host::contract::FormatFunctionDecisionKind::Available
                })
                .count(),
            33
        );
        assert!(runtime.commands_are_ready());
        assert!(runtime.is_function_available("parquet.open"));
        assert!(runtime.is_function_available("paimon.query"));
        assert!(!runtime.is_function_available("unknown.function"));
        assert!(runtime.allows_invoke("pick_parquet"));
        assert!(runtime.shutdown_pending());
        runtime.shutdown().unwrap();
        assert!(!runtime.shutdown_pending());
        assert!(!runtime.commands_are_ready());
    }

    #[test]
    fn checked_catalog_executes_parquet_magic_and_paimon_marker_rules() {
        let runtime = FormatPluginRuntime::checked_for_test();
        let root = tempfile::tempdir().unwrap();
        fs::copy(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test-data/prisena-demo.parquet"),
            root.path().join("sample.parquet"),
        )
        .unwrap();
        fs::write(root.path().join("fake.parquet"), b"not parquet").unwrap();
        fs::create_dir(root.path().join("table")).unwrap();
        fs::create_dir(root.path().join("table/schema")).unwrap();
        fs::write(root.path().join("table/schema/schema-7"), b"{}").unwrap();
        let bound = runtime.bind_local_root(root.path()).unwrap();

        assert!(matches!(
            bound.recognize(std::path::Path::new("sample.parquet")),
            WorkspaceFormatRecognition::Candidate { ref format_id } if format_id == "parquet"
        ));
        assert_eq!(
            bound.recognize(std::path::Path::new("fake.parquet")),
            WorkspaceFormatRecognition::NotTarget
        );
        assert!(matches!(
            bound.recognize(std::path::Path::new("table")),
            WorkspaceFormatRecognition::Candidate { ref format_id } if format_id == "paimon"
        ));
        runtime.shutdown().unwrap();
    }

    #[test]
    fn packaged_debug_builds_never_fall_back_to_repository_resources() {
        let executable = PathBuf::from("/tmp/Prisena.app/Contents/MacOS/prisena");
        let packaged = packaged_resources_directory(&executable).unwrap();
        assert_eq!(
            select_resource_base(Some(packaged.clone()), true),
            Some(packaged.join("format-plugins"))
        );
        assert!(
            packaged_resources_directory(std::path::Path::new("/tmp/target/debug/prisena"))
                .is_none()
        );
        let development =
            select_resource_base(None, true).expect("unbundled debug uses the fixed prepared tree");
        assert_eq!(
            development,
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/format-plugins")
        );
        assert_eq!(select_resource_base(None, false), None);
    }

    #[test]
    fn missing_or_tampered_resources_block_every_application_command() {
        let missing = FormatPluginRuntime::from_resource_root(
            std::env::temp_dir().join("prisena-missing-format-plugin-root"),
            host_platform(),
        );
        assert!(matches!(
            missing.presentation(),
            StartupAdmissionState::Blocked { .. }
        ));
        assert!(missing.allows_invoke("get_format_plugin_startup"));
        assert!(!missing.allows_invoke("plugin:dialog|open"));
        assert!(!missing.allows_invoke("pick_parquet"));
        assert!(!missing.allows_invoke("start_generation"));
        assert!(!missing.is_function_available("parquet.open"));

        let temporary = tempfile::tempdir().unwrap();
        let source = checked_resource_root();
        let destination = temporary.path();
        fs::create_dir_all(destination.join("packages/prisena-embedded-parquet-paimon-v1"))
            .unwrap();
        fs::copy(
            source.join("inventory.json"),
            destination.join("inventory.json"),
        )
        .unwrap();
        let manifest = "packages/prisena-embedded-parquet-paimon-v1/manifest.json";
        fs::copy(source.join(manifest), destination.join(manifest)).unwrap();
        fs::write(destination.join(manifest), b"{}").unwrap();
        let tampered =
            FormatPluginRuntime::from_resource_root(destination.to_path_buf(), host_platform());
        assert!(matches!(
            tampered.presentation(),
            StartupAdmissionState::Blocked { .. }
        ));
        assert!(!tampered.allows_invoke("run_query"));
        assert!(!tampered.shutdown_pending());
    }

    #[test]
    fn recognize_only_inventory_keeps_open_query_and_generate_unavailable() {
        let temporary = tempfile::tempdir().unwrap();
        let source = checked_resource_root();
        let destination = temporary.path();
        let manifest = "packages/prisena-embedded-parquet-paimon-v1/manifest.json";
        fs::create_dir_all(destination.join(manifest).parent().unwrap()).unwrap();
        fs::copy(source.join(manifest), destination.join(manifest)).unwrap();
        let mut inventory: prisena_format_plugin_host::contract::PluginInventoryV1 =
            serde_json::from_slice(&fs::read(source.join("inventory.json")).unwrap()).unwrap();
        inventory.packages[0].selected_functions = vec!["parquet.recognize".into()];
        fs::write(
            destination.join("inventory.json"),
            serde_json::to_vec_pretty(&inventory).unwrap(),
        )
        .unwrap();

        let runtime =
            FormatPluginRuntime::from_resource_root(destination.to_path_buf(), host_platform());
        assert!(runtime.commands_are_ready());
        assert!(runtime.is_function_available("parquet.recognize"));
        for function_id in [
            "parquet.open",
            "parquet.query",
            "parquet.generate",
            "paimon.open",
        ] {
            assert!(!runtime.is_function_available(function_id));
        }
        runtime.shutdown().unwrap();
    }

    #[test]
    fn fenced_worker_epoch_stays_selected_but_rejects_runtime_authority() {
        let runtime = FormatPluginRuntime::checked_for_test();
        assert!(matches!(
            runtime.presentation(),
            StartupAdmissionState::Ready { .. }
        ));
        let previous = {
            let mut owner = runtime.inner.owner.lock().unwrap();
            std::mem::replace(&mut *owner, RuntimeOwner::EpochFailed)
        };
        drop(previous);

        assert!(!runtime.commands_are_ready());
        assert_eq!(
            runtime.require_function("parquet.open"),
            Err(WORKER_EPOCH_FAILED_CODE)
        );
        assert!(matches!(
            runtime.presentation(),
            StartupAdmissionState::Ready { .. }
        ));
    }

    #[test]
    fn blocked_handler_exposes_only_the_startup_terminal() {
        let runtime = FormatPluginRuntime::blocked(
            StartupAdmissionDiagnosticCode::InventoryUnavailable,
            "format-plugins",
        );
        let commands: Box<InvokeHandler<MockRuntime>> = Box::new(tauri::generate_handler![
            get_format_plugin_startup,
            forbidden_probe
        ]);
        let app = mock_builder()
            .manage(runtime)
            .invoke_handler(guard_invoke_handler(commands))
            .build(mock_context(noop_assets()))
            .unwrap();
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let request = |command: &str| InvokeRequest {
            cmd: command.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: InvokeBody::Json(serde_json::json!({})),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        };

        let startup = get_ipc_response(&webview, request("get_format_plugin_startup"))
            .unwrap()
            .deserialize::<serde_json::Value>()
            .unwrap();
        assert_eq!(startup["status"], "blocked");
        assert_eq!(startup["diagnostics"][0]["code"], "inventoryUnavailable");

        let rejected = get_ipc_response(&webview, request("forbidden_probe")).unwrap_err();
        assert!(rejected.to_string().contains(BLOCKED_INVOKE_CODE));
    }
}

#[cfg(all(test, feature = "selected-worker"))]
mod selected_tests {
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use prisena_format_plugin_host::contract::{
        CapabilityDirectoryRootStatusV1, FormatFunctionDecisionKind, INVENTORY_SCHEMA_V1,
        PluginInventoryV1,
    };
    use tauri::ipc::{CallbackFn, InvokeBody, InvokeHandler};
    use tauri::test::{
        INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
    };
    use tauri::webview::InvokeRequest;
    use tauri::{Listener, WebviewUrl, WebviewWindowBuilder};

    fn empty_runtime() -> FormatPluginRuntime {
        let root = tempfile::tempdir().unwrap();
        let platform = host_platform();
        let catalog = configured_host_catalog().unwrap();
        let inventory = PluginInventoryV1 {
            schema_version: INVENTORY_SCHEMA_V1.into(),
            startup_contract: managed_startup_contract_identity_v1(&platform),
            function_catalog_sha256: catalog.sha256().clone(),
            packages: Vec::new(),
        };
        fs::write(
            root.path().join(INVENTORY_FILE),
            serde_json::to_vec_pretty(&inventory).unwrap(),
        )
        .unwrap();
        FormatPluginRuntime::from_resource_root(root.path().to_path_buf(), platform)
    }

    #[test]
    fn empty_selected_inventory_is_ready_without_an_embedded_provider() {
        let runtime = empty_runtime();
        let StartupAdmissionState::Ready { snapshot } = runtime.presentation() else {
            panic!("host-only selected inventory was blocked");
        };
        assert_eq!(
            snapshot.functions.len(),
            prisena_format_plugin_host::contract::managed_function_catalog_v1()
                .functions
                .len()
        );
        assert!(
            snapshot
                .functions
                .iter()
                .all(|function| { function.decision == FormatFunctionDecisionKind::NotSelected })
        );
        let directory = runtime.supervisor().unwrap().read_directory().unwrap();
        assert_eq!(
            directory.root.status,
            CapabilityDirectoryRootStatusV1::Ready
        );
        assert!(directory.workers.is_empty());
        assert!(directory.implementations.is_empty());
        runtime.shutdown().unwrap();
    }

    #[test]
    fn native_directory_command_is_full_read_and_retry_revision_is_canonical() {
        assert_eq!(
            CAPABILITY_DIRECTORY_CHANGED_EVENT,
            "format-capability-directory-changed"
        );
        let runtime = empty_runtime();
        runtime.supervisor().unwrap().start();
        let commands: Box<InvokeHandler<MockRuntime>> = Box::new(tauri::generate_handler![
            read_format_capability_directory,
            retry_format_capability_entry
        ]);
        let app = mock_builder()
            .manage(runtime.clone())
            .invoke_handler(commands)
            .build(mock_context(noop_assets()))
            .unwrap();
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let editor = WebviewWindowBuilder::new(&app, "editor", WebviewUrl::default())
            .build()
            .unwrap();
        let request = |command: &str, body: serde_json::Value| InvokeRequest {
            cmd: command.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        };

        let directory = get_ipc_response(
            &webview,
            request("read_format_capability_directory", serde_json::json!({})),
        )
        .unwrap()
        .deserialize::<serde_json::Value>()
        .unwrap();
        assert_eq!(
            directory["schemaVersion"],
            prisena_format_plugin_host::contract::CAPABILITY_DIRECTORY_SCHEMA_V1
        );
        assert_eq!(directory["root"]["status"], "ready");

        let invalid = get_ipc_response(
            &webview,
            request(
                "retry_format_capability_entry",
                serde_json::json!({
                    "request": {
                        "entryReference": "worker-entry-unknown",
                        "stateRevision": "01"
                    }
                }),
            ),
        )
        .unwrap_err();
        assert!(
            invalid
                .to_string()
                .contains("formatCapabilityStateRevisionInvalid")
        );

        let main_events = Arc::new(AtomicUsize::new(0));
        let captured = Arc::clone(&main_events);
        webview.listen(CAPABILITY_DIRECTORY_CHANGED_EVENT, move |_| {
            captured.fetch_add(1, Ordering::Relaxed);
        });
        let editor_events = Arc::new(AtomicUsize::new(0));
        let captured = Arc::clone(&editor_events);
        editor.listen(CAPABILITY_DIRECTORY_CHANGED_EVENT, move |_| {
            captured.fetch_add(1, Ordering::Relaxed);
        });
        runtime.install_directory_events(app.handle().clone());
        runtime.shutdown().unwrap();
        assert_eq!(main_events.load(Ordering::Relaxed), 1);
        assert_eq!(editor_events.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn unbundled_selected_debug_uses_only_the_active_staging_tree() {
        assert_eq!(
            select_resource_base(None, true),
            Some(
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .parent()
                    .unwrap()
                    .join(".scratch/format-build/staging/active/format-plugins")
            )
        );
        assert_eq!(select_resource_base(None, false), None);
    }

    #[test]
    fn directory_failure_does_not_install_an_application_wide_invoke_gate() {
        let root = tempfile::tempdir().unwrap();
        let runtime = FormatPluginRuntime::from_resource_root(
            root.path().join("missing-format-resources"),
            host_platform(),
        );
        assert!(matches!(
            runtime.presentation(),
            StartupAdmissionState::Ready { .. }
        ));
        assert_eq!(
            runtime
                .supervisor()
                .unwrap()
                .read_directory()
                .unwrap()
                .root
                .status,
            CapabilityDirectoryRootStatusV1::Failed
        );
        for command in [
            "cancel_format_job",
            "cancel_format_submission",
            "retire_format_submissions",
            "acknowledge_format_job_result",
            "discard_format_job_result",
            "close_format_session",
            "close_inspection_session",
            "close_workbench_window",
        ] {
            assert_eq!(runtime.invoke_rejection_code(command), None);
        }
        assert_eq!(
            runtime.invoke_rejection_code("dispatch_format_operation"),
            None
        );
    }
}
