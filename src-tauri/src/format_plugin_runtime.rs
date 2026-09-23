use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use prisena_core::workspace_root::{
    BoundWorkspaceFormatRecognizer, WorkspaceFormatRecognition, WorkspaceFormatRecognizer,
};
use prisena_format_plugin_host::contract::{
    FormatCapabilityDirectoryV1, FormatFunctionDecision, FormatFunctionDecisionKind, SourceMode,
    StartupAdmissionEnvelope,
};
use prisena_format_plugin_host::contract::{
    PlatformIdentity, StartupAdmissionDiagnostic, StartupAdmissionDiagnosticCode,
    StartupAdmissionState, managed_startup_contract_identity_v1,
};
use prisena_format_plugin_host::{
    AvailabilityError, AvailabilityErrorCode, FormatCapabilitySupervisor, ReadyWorker,
    ValidatedOperationSelection,
};
use prisena_format_plugin_host::{
    ExplicitInventoryProvider, HostCatalog, RecognitionOutcome, RecognitionRejectionCode,
    RecognitionRoot,
};
use serde::Deserialize;
use tauri::{AppHandle, Emitter};
use tauri::{Runtime, State};

const INVENTORY_FILE: &str = "inventory.json";
const BLOCKED_INVOKE_CODE: &str = "formatPluginStartupBlocked";
pub(crate) const CAPABILITY_DIRECTORY_CHANGED_EVENT: &str = "format-capability-directory-changed";

#[derive(Clone)]
pub(crate) struct FormatPluginRuntime {
    inner: Arc<RuntimeInner>,
}

struct RuntimeInner {
    presentation: StartupAdmissionState,
    supervisor: Option<FormatCapabilitySupervisor>,
}

struct BoundFormatRecognizer {
    runtime: FormatPluginRuntime,
    root: RecognitionRoot,
}

impl WorkspaceFormatRecognizer for FormatPluginRuntime {
    fn bind_local_root(
        &self,
        root: &std::path::Path,
    ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
        let root = RecognitionRoot::open_authorized(root)
            .map_err(|_| "formatPluginRecognitionRootUnavailable".to_owned())?;
        Ok(Arc::new(BoundFormatRecognizer {
            runtime: self.clone(),
            root,
        }))
    }
}

impl BoundWorkspaceFormatRecognizer for BoundFormatRecognizer {
    fn recognize(&self, candidate_relative_path: &std::path::Path) -> WorkspaceFormatRecognition {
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
                supervisor: None,
            }),
        }
    }

    pub(crate) fn presentation(&self) -> StartupAdmissionState {
        self.inner.presentation.clone()
    }

    pub(crate) fn is_function_selected(&self, function_id: &str) -> bool {
        match &self.inner.presentation {
            StartupAdmissionState::Ready { snapshot } => {
                snapshot.functions.iter().any(|function| {
                    function.function_id == function_id
                        && function.decision == FormatFunctionDecisionKind::Available
                })
            }
            StartupAdmissionState::Blocked { .. } => false,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_test_selected_functions(function_ids: &[&str]) -> Self {
        let platform = host_platform();
        let catalog = configured_host_catalog().expect("managed host catalog");
        let presentation = StartupAdmissionState::Ready {
            snapshot: StartupAdmissionEnvelope {
                startup_contract: managed_startup_contract_identity_v1(&platform),
                function_catalog_sha256: catalog.sha256().clone(),
                functions: catalog
                    .functions()
                    .map(|function| FormatFunctionDecision {
                        function_id: function.function_id.clone(),
                        owner_format_id: function.owner_format_id.clone(),
                        decision: if function_ids.contains(&function.function_id.as_str()) {
                            FormatFunctionDecisionKind::Available
                        } else {
                            FormatFunctionDecisionKind::NotSelected
                        },
                    })
                    .collect(),
            },
        };
        Self {
            inner: Arc::new(RuntimeInner {
                presentation,
                supervisor: None,
            }),
        }
    }

    fn supervisor(&self) -> Option<&FormatCapabilitySupervisor> {
        self.inner.supervisor.as_ref()
    }

    pub(crate) fn remote_recognition_format_ids(&self) -> BTreeSet<String> {
        self.supervisor()
            .map(|supervisor| {
                supervisor
                    .recognition_catalog()
                    .format_ids_for_source_mode(SourceMode::RemoteProxy)
            })
            .unwrap_or_default()
    }

    pub(crate) fn install_directory_events<R: Runtime>(&self, app: AppHandle<R>) {
        if let Some(supervisor) = self.supervisor() {
            supervisor.set_directory_listener(move |event| {
                let _ = app.emit(CAPABILITY_DIRECTORY_CHANGED_EVENT, event);
            });
            supervisor.start();
        }
    }

    pub(crate) fn select_operation(
        &self,
        operation_key: &str,
        worker_group_id: Option<&str>,
    ) -> Result<ValidatedOperationSelection, String> {
        let supervisor = self
            .supervisor()
            .ok_or_else(|| BLOCKED_INVOKE_CODE.to_owned())?;
        match worker_group_id {
            Some(provider) => supervisor.resolve_operation_for_provider(provider, operation_key),
            None => supervisor.resolve_operation(operation_key),
        }
        .map_err(availability_error)
    }

    pub(crate) fn validate_parquet_plugin_choice(&self, plugin_id: &str) -> Result<(), String> {
        let plugin = prisena_format_plugin_host::plugin_source::compiled_plugin_identity(plugin_id)
            .filter(|plugin| plugin.format_id == "parquet")
            .ok_or_else(|| "formatPluginDefaultUnknown".to_owned())?;
        if self.supervisor().is_some_and(|supervisor| {
            supervisor.declares_function_for_provider(&plugin.provider_id, "parquet.open")
        }) {
            Ok(())
        } else {
            Err("formatPluginDefaultNotSelected".to_owned())
        }
    }

    pub(crate) fn select_plugin_function(
        &self,
        plugin_id: &str,
        function_id: &str,
    ) -> Result<ValidatedOperationSelection, String> {
        self.validate_parquet_plugin_choice(plugin_id)?;
        let plugin = prisena_format_plugin_host::plugin_source::compiled_plugin_identity(plugin_id)
            .ok_or_else(|| "formatPluginDefaultUnknown".to_owned())?;
        self.supervisor()
            .ok_or_else(|| BLOCKED_INVOKE_CODE.to_owned())?
            .resolve_function_for_provider(&plugin.provider_id, function_id)
            .map_err(availability_error)
    }

    pub(crate) fn acquire_operation(
        &self,
        selection: &ValidatedOperationSelection,
        owner: &str,
    ) -> Result<ReadyWorker, String> {
        let supervisor = self
            .supervisor()
            .ok_or_else(|| BLOCKED_INVOKE_CODE.to_owned())?;
        let request = supervisor
            .begin_validated_operation_request(selection, owner)
            .map_err(availability_error)?;
        supervisor
            .wait_for_request(&request)
            .map_err(availability_error)
    }

    pub(crate) fn cancel_owner(&self, owner: &str) -> usize {
        self.supervisor()
            .map_or(0, |supervisor| supervisor.cancel_owner(owner))
    }

    fn invoke_rejection_code(&self, _command: &str) -> Option<&'static str> {
        None
    }

    pub(crate) fn shutdown_pending(&self) -> bool {
        self.supervisor()
            .is_some_and(FormatCapabilitySupervisor::shutdown_pending)
    }

    pub(crate) fn shutdown(&self) -> Result<(), StartupAdmissionDiagnostic> {
        if let Some(supervisor) = self.supervisor() {
            supervisor.shutdown();
        }
        Ok(())
    }

    /// Selected supervision reaches its terminal state inside `shutdown`.
    pub(crate) fn ensure_shutdown_terminal(&self) {}
}

fn configured_host_catalog() -> Result<HostCatalog, prisena_format_plugin_host::CatalogError> {
    HostCatalog::managed()
}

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

fn availability_error(error: AvailabilityError) -> String {
    match error.code {
        AvailabilityErrorCode::RootUnavailable => "formatCapabilityDirectoryUnavailable",
        AvailabilityErrorCode::UnknownEntry => "formatCapabilityEntryUnknown",
        AvailabilityErrorCode::UnknownFunction => "formatPluginOperationUnavailable",
        AvailabilityErrorCode::AmbiguousProvider => "formatPluginProviderAmbiguous",
        AvailabilityErrorCode::SelectionMismatch => "formatPluginProviderSelectionMismatch",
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RetryFormatCapabilityEntryRequest {
    entry_reference: String,
    state_revision: String,
}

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

#[cfg(test)]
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
    fn native_menu_selection_requires_an_available_startup_decision() {
        let selected = FormatPluginRuntime::with_test_selected_functions(&["parquet.open"]);
        assert!(selected.is_function_selected("parquet.open"));
        assert!(!selected.is_function_selected("paimon.open"));
        assert!(!empty_runtime().is_function_selected("parquet.open"));
        assert!(
            !FormatPluginRuntime::blocked(
                StartupAdmissionDiagnosticCode::InventoryUnavailable,
                "inventory"
            )
            .is_function_selected("parquet.open")
        );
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
