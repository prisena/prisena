use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use prisena_core::workspace_root::{
    BoundWorkspaceFormatRecognizer, WorkspaceFormatRecognition, WorkspaceFormatRecognizer,
};
use prisena_format_plugin_host::contract::{
    PlatformIdentity, StartupAdmissionDiagnostic, StartupAdmissionDiagnosticCode,
    StartupAdmissionState, managed_startup_contract_identity_v1,
};
use prisena_format_plugin_host::{
    ExplicitInventoryProvider, FunctionRuntimeStatus, HostCatalog, RecognitionCatalog,
    RecognitionOutcome, RecognitionRejectionCode, RecognitionRoot, StartedInventory,
    StartupOutcome, managed_embedded_migration_provider_v1, start_inventory,
};
use tauri::{Runtime, State};

const INVENTORY_FILE: &str = "inventory.json";
const BLOCKED_INVOKE_CODE: &str = "formatPluginStartupBlocked";
pub(crate) const FUNCTION_UNAVAILABLE_CODE: &str = "formatPluginFunctionUnavailable";
pub(crate) const WORKER_EPOCH_FAILED_CODE: &str = "formatPluginWorkerEpochFailed";

#[derive(Clone)]
pub(crate) struct FormatPluginRuntime {
    inner: Arc<RuntimeInner>,
}

struct RuntimeInner {
    presentation: StartupAdmissionState,
    recognition_catalog: Option<RecognitionCatalog>,
    owner: Mutex<RuntimeOwner>,
}

enum RuntimeOwner {
    Started(StartedInventory),
    EpochFailed,
    Draining,
    Drained,
}

enum FunctionGate {
    Available,
    NotSelected,
    WorkerEpochFailed,
    StartupBlocked,
}

struct BoundFormatRecognizer {
    runtime: FormatPluginRuntime,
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
        let catalog = self
            .inner
            .recognition_catalog
            .clone()
            .ok_or_else(|| "formatPluginStartupBlocked".to_owned())?;
        Ok(Arc::new(BoundFormatRecognizer {
            runtime: self.clone(),
            catalog,
            root,
        }))
    }
}

impl BoundWorkspaceFormatRecognizer for BoundFormatRecognizer {
    fn recognize(&self, candidate_relative_path: &std::path::Path) -> WorkspaceFormatRecognition {
        if !self.runtime.commands_are_ready() {
            return WorkspaceFormatRecognition::Unavailable {
                code: WORKER_EPOCH_FAILED_CODE.into(),
                retryable: false,
            };
        }
        match self
            .catalog
            .recognize_relative(&self.root, candidate_relative_path)
        {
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
        let catalog = match HostCatalog::managed([managed_embedded_migration_provider_v1()]) {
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
        match start_inventory(&provider, &catalog) {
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
                recognition_catalog: None,
                owner: Mutex::new(RuntimeOwner::Drained),
            }),
        }
    }

    pub(crate) fn presentation(&self) -> StartupAdmissionState {
        self.inner.presentation.clone()
    }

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

    #[cfg(test)]
    pub(crate) fn allows_invoke(&self, command: &str) -> bool {
        self.invoke_rejection_code(command).is_none()
    }

    fn invoke_rejection_code(&self, command: &str) -> Option<&'static str> {
        if command == "get_format_plugin_startup" || self.commands_are_ready() {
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

    #[cfg(test)]
    pub(crate) fn is_function_available(&self, function_id: &str) -> bool {
        matches!(self.function_gate(function_id), FunctionGate::Available)
    }

    pub(crate) fn require_function(&self, function_id: &str) -> Result<(), &'static str> {
        match self.function_selection(function_id)? {
            true => Ok(()),
            false => Err(FUNCTION_UNAVAILABLE_CODE),
        }
    }

    pub(crate) fn function_selection(&self, function_id: &str) -> Result<bool, &'static str> {
        match self.function_gate(function_id) {
            FunctionGate::Available => Ok(true),
            FunctionGate::NotSelected => Ok(false),
            FunctionGate::WorkerEpochFailed => Err(WORKER_EPOCH_FAILED_CODE),
            FunctionGate::StartupBlocked => Err(BLOCKED_INVOKE_CODE),
        }
    }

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

    #[cfg(test)]
    pub(crate) fn checked_for_test() -> Self {
        let platform = host_platform();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources/format-plugins")
            .join(platform_directory(&platform).expect("tests run on a supported macOS target"));
        Self::from_resource_root(root, platform)
    }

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

    /// End the exit latch even if the blocking shutdown task panicked. Dropping
    /// a still-started inventory invokes its process-group abort path.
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

#[tauri::command]
pub(crate) fn get_format_plugin_startup(
    state: State<'_, FormatPluginRuntime>,
) -> StartupAdmissionState {
    state.presentation()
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

pub(crate) fn open_function_id(format_id: &str) -> Option<&'static str> {
    match format_id {
        "parquet" => Some("parquet.open"),
        "paimon" => Some("paimon.open"),
        _ => None,
    }
}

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
        _ if debug_build => {
            Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/format-plugins"))
        }
        None => None,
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

#[cfg(test)]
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
        assert_eq!(snapshot.functions.len(), 33);
        assert!(snapshot.functions.iter().all(|function| {
            function.decision
                == prisena_format_plugin_host::contract::FormatFunctionDecisionKind::Available
        }));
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
