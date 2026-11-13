use std::path::PathBuf;
use std::sync::Arc;

use prisena_core::application_preferences::{
    PluginDefaultCandidate, PluginDefaultsSection, plugin_setting_key,
};
use prisena_core::host_api::RetryFormatCapabilityEntryRequest;
use prisena_core::workspace_root::{
    BoundWorkspaceFormatRecognizer, RemoteRecognition, WorkspaceFormatRecognition,
    WorkspaceFormatRecognizer,
};
use prisena_format_plugin_host::contract::{
    FormatCapabilityDirectoryV1, PlatformIdentity, QuerySettingDescriptorV1, SourceMode,
    StartupAdmissionDiagnostic, function_format, plugin_provider_id, valid_format_identifier,
    valid_plugin_id,
};
use prisena_format_plugin_host::{
    AvailabilityError, AvailabilityErrorCode, FormatCapabilitySupervisor, ReadyWorker,
    ValidatedOperationSelection,
};
use prisena_format_plugin_host::{
    RecognitionOutcome, RecognitionRejectionCode, RecognitionRoot, WorkerDescription,
    describe_worker_binary, worker_executable_beside,
};
use tauri::{AppHandle, Emitter};
use tauri::{Runtime, State};

const BLOCKED_INVOKE_CODE: &str = "formatPluginStartupBlocked";
pub(crate) const CAPABILITY_DIRECTORY_CHANGED_EVENT: &str = "format-capability-directory-changed";

#[derive(Clone)]
pub(crate) struct FormatPluginRuntime {
    inner: Arc<RuntimeInner>,
}

/// Only an old ordinary availability route is weak. Task/Source/Channel and
/// original money remain strong affine owners. No AppHandle/WB ring is retained.
#[cfg(target_os = "macos")]
pub(crate) struct NativeMetadataRuntimeRoute(std::sync::Weak<RuntimeInner>);
#[cfg(target_os = "macos")]
impl NativeMetadataRuntimeRoute {
    pub(crate) fn acquire_registered(
        &self,
        owner: &Arc<prisena_core::Workbench>,
        selection: &ValidatedOperationSelection,
        context: &prisena_core::NativeHdfsMetadataTaskContext<'_, '_>,
    ) -> Result<(), prisena_core::SelectedHostError> {
        context.checkpoint()?;
        let unavailable = || {
            prisena_core::SelectedHostError::new(
                prisena_core::SelectedHostErrorCode::InvalidState,
                "native-worker-route",
            )
        };
        // Same registered Task stack only. Missing config is a refusal, never
        // proof that any producer/source/original obligation was retired.
        let runtime = self.0.upgrade().ok_or_else(unavailable)?;
        let supervisor = runtime.supervisor.as_ref().ok_or_else(unavailable)?;
        context.acquire_already_registered_ready(owner, selection, supervisor)
    }
}

struct RuntimeInner {
    #[cfg(test)]
    test_worker: Option<ReadyWorker>,
    /// Absent only on an unsupported platform, where no Worker is described.
    supervisor: Option<FormatCapabilitySupervisor>,
}

struct BoundFormatRecognizer {
    catalog: Option<prisena_format_plugin_host::RecognitionCatalog>,
    root: RecognitionRoot,
}

impl WorkspaceFormatRecognizer for FormatPluginRuntime {
    fn bind_shared_root(
        &self,
        handle: Arc<prisena_format_plugin_host::root_handle::RootHandle>,
    ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
        Ok(Arc::new(BoundFormatRecognizer {
            catalog: self.supervisor().map(|s| s.recognition_catalog()),
            root: RecognitionRoot::from_handle(handle),
        }))
    }
    fn bind_local_root(
        &self,
        root: &std::path::Path,
    ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
        let root = RecognitionRoot::open_authorized(root)
            .map_err(|_| "formatPluginRecognitionRootUnavailable".to_owned())?;
        Ok(Arc::new(BoundFormatRecognizer {
            catalog: self.supervisor().map(|s| s.recognition_catalog()),
            root,
        }))
    }
}

impl BoundWorkspaceFormatRecognizer for BoundFormatRecognizer {
    fn max_marker_fds(&self) -> u32 {
        self.catalog
            .as_ref()
            .map_or(0, |catalog| catalog.max_marker_fds())
    }
    fn recognize_held(
        &self,
        candidate: &prisena_format_plugin_host::root_handle::HeldCandidate,
    ) -> WorkspaceFormatRecognition {
        workspace_recognition(
            self.catalog
                .as_ref()
                .map(|c| c.recognize_held(candidate))
                .unwrap_or(RecognitionOutcome::NotRecognized),
        )
    }
    fn rule_version(&self) -> [u8; 32] {
        self.catalog
            .as_ref()
            .map(|c| c.rule_version())
            .unwrap_or([0; 32])
    }
    fn recognize(&self, candidate_relative_path: &std::path::Path) -> WorkspaceFormatRecognition {
        workspace_recognition(
            self.catalog
                .as_ref()
                .map(|c| c.recognize_relative(&self.root, candidate_relative_path))
                .unwrap_or(RecognitionOutcome::NotRecognized),
        )
    }
}
fn workspace_recognition(outcome: RecognitionOutcome) -> WorkspaceFormatRecognition {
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
impl FormatPluginRuntime {
    /// Describe the one Worker binary beside this executable once, then
    /// publish one lazy availability entry per described plugin (ADR-0155).
    /// Nothing starts a Worker process here.
    pub(crate) fn initialize() -> Self {
        let platform = host_platform();
        if !supported_platform(&platform) {
            eprintln!(
                "prisena format worker: unsupported platform {}/{}; format plugins are unavailable",
                platform.operating_system, platform.architecture
            );
            return Self::unsupported();
        }
        let executable = std::env::current_exe()
            .ok()
            .and_then(|host| worker_executable_beside(&host));
        Self::from_worker_executable(executable, platform)
    }

    fn from_worker_executable(executable: Option<PathBuf>, platform: PlatformIdentity) -> Self {
        let description = match executable {
            Some(executable) => describe_worker_binary(&executable, &platform),
            None => WorkerDescription::unlocated(),
        };
        // One line names the binary, its build identity and the admitted
        // plugins, or the exact remedy when it cannot be used.
        eprintln!("prisena format worker: {}", description.message());
        Self {
            inner: Arc::new(RuntimeInner {
                #[cfg(test)]
                test_worker: None,
                supervisor: Some(
                    FormatCapabilitySupervisor::new(description)
                        .with_native_process_source_factory(
                            prisena_core::native_worker_process_source_factory(),
                        ),
                ),
            }),
        }
    }

    fn unsupported() -> Self {
        Self {
            inner: Arc::new(RuntimeInner {
                supervisor: None,
                #[cfg(test)]
                test_worker: None,
            }),
        }
    }

    #[cfg(test)]
    pub(crate) fn unavailable_for_test() -> Self {
        Self::unsupported()
    }

    /// Whether an admitted plugin opens a file-shaped target; the native File
    /// menu then offers Open File.
    pub(crate) fn opens_file_targets(&self) -> bool {
        self.supervisor()
            .is_some_and(FormatCapabilitySupervisor::opens_file_targets)
    }

    pub(crate) fn performance_plugins(
        &self,
    ) -> Result<
        (
            Vec<prisena_core::performance_capture::PerformanceDeclaredPluginV1>,
            Vec<prisena_core::performance_capture::PerformanceProviderIdentity>,
        ),
        String,
    > {
        use prisena_core::performance_capture::{
            PerformanceDeclaredPluginV1, PerformanceProviderIdentity,
        };
        let directory = self
            .supervisor()
            .ok_or_else(|| "performanceCaptureUnavailable".to_owned())?
            .read_directory()
            .map_err(|_| "performanceCaptureUnavailable".to_owned())?;
        let mut plugins = Vec::new();
        let mut identities = Vec::new();
        for w in directory
            .workers
            .into_iter()
            .filter(|w| valid_plugin_id(&w.plugin_id))
            .take(32)
        {
            plugins.push(PerformanceDeclaredPluginV1 {
                plugin_id: w.plugin_id.clone(),
                provider: 0,
                epochs: Vec::new(),
            });
            if let Some(provider) = w.verified_worker_group_id {
                identities.push(PerformanceProviderIdentity {
                    plugin_id: w.plugin_id,
                    provider_id: provider,
                    epoch_reference: w.epoch_reference,
                });
            }
        }
        Ok((plugins, identities))
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn native_metadata_route(&self) -> NativeMetadataRuntimeRoute {
        NativeMetadataRuntimeRoute(Arc::downgrade(&self.inner))
    }
    fn supervisor(&self) -> Option<&FormatCapabilitySupervisor> {
        self.inner.supervisor.as_ref()
    }

    /// Object-store recognition from every admitted plugin whose Open accepts
    /// remote sources: its declared extensions, by format.
    pub(crate) fn remote_recognition(&self) -> RemoteRecognition {
        self.supervisor()
            .map(|supervisor| {
                let catalog = supervisor.recognition_catalog();
                RemoteRecognition::new(catalog.extensions_for_source_mode(SourceMode::RemoteProxy))
                    .with_directory_layout_rules(&catalog)
            })
            .unwrap_or_default()
    }
    /// Only the explicit native acceptance build offers this gesture. The
    /// described file operation must support ReaderRange; actual Open still
    /// revalidates native Source qualification and the funded resource profile.
    /// A catalog declaration alone never enables an ordinary product build.
    pub(crate) fn reader_file_open(&self) -> prisena_core::workspace_root::RemoteRootFileOpen {
        if cfg!(feature = "hdfs-reader-test-barriers")
            && prisena_core::workspace_browser::application::opt_in_enabled()
            && self.supervisor().is_some_and(|supervisor| {
                !supervisor
                    .recognition_catalog()
                    .extensions_for_source_mode(SourceMode::ReaderRange)
                    .is_empty()
            })
        {
            prisena_core::workspace_root::RemoteRootFileOpen::Direct
        } else {
            prisena_core::workspace_root::RemoteRootFileOpen::None
        }
    }

    pub(crate) fn reader_recognition(&self) -> RemoteRecognition {
        self.supervisor()
            .map(|supervisor| {
                RemoteRecognition::new(
                    supervisor
                        .recognition_catalog()
                        .extensions_for_source_mode(SourceMode::ReaderRange),
                )
            })
            .unwrap_or_default()
    }

    pub(crate) fn install_directory_events<R: Runtime>(&self, app: AppHandle<R>) {
        if let Some(supervisor) = self.supervisor() {
            supervisor.set_directory_listener(move |event| {
                let _ = app.emit(CAPABILITY_DIRECTORY_CHANGED_EVENT, event);
            });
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

    pub(crate) fn validate_local_source_shape(
        &self,
        selection: &ValidatedOperationSelection,
        shape: prisena_format_plugin_host::contract::InspectionTargetShapeV1,
    ) -> Result<(), String> {
        self.supervisor()
            .ok_or_else(|| BLOCKED_INVOKE_CODE.to_owned())?
            .validate_local_source_shape(selection, shape)
            .map_err(availability_error)
    }

    pub(crate) fn validate_captured_copy_source(
        &self,
        selection: &ValidatedOperationSelection,
    ) -> Result<(), String> {
        self.supervisor()
            .ok_or_else(|| BLOCKED_INVOKE_CODE.to_owned())?
            .validate_captured_copy_source(selection)
            .map_err(|_| {
                crate::host::command_error(prisena_core::SelectedHostError {
                    code: prisena_core::SelectedHostErrorCode::InvalidAuthority,
                    subject: "capturedCopy".into(),
                    operation_failure: Some(
                        prisena_format_plugin_host::contract::OperationFailureV1 {
                            code: "unsupportedPath".into(),
                            subject: "capturedCopy".into(),
                            diagnostic: None,
                            detail_omitted: false,
                        },
                    ),
                })
            })
    }
    pub(crate) fn validate_reader_range_source(
        &self,
        selection: &ValidatedOperationSelection,
    ) -> Result<(), String> {
        self.supervisor()
            .ok_or_else(|| BLOCKED_INVOKE_CODE.to_owned())?
            .validate_reader_range_source(selection)
            .map_err(availability_error)
    }

    /// A whole-plugin default names a described plugin that opens `format_id`.
    pub(crate) fn validate_plugin_default(
        &self,
        format_id: &str,
        plugin_id: &str,
    ) -> Result<(), String> {
        if !valid_format_identifier(format_id) || !valid_plugin_id(plugin_id) {
            return Err("formatPluginDefaultUnknown".to_owned());
        }
        let open = format!("{format_id}.open");
        let supervisor = self
            .supervisor()
            .ok_or_else(|| BLOCKED_INVOKE_CODE.to_owned())?;
        if supervisor
            .plugins_declaring(&open)
            .iter()
            .any(|declared| declared == plugin_id)
        {
            Ok(())
        } else {
            Err("formatPluginDefaultNotSelected".to_owned())
        }
    }

    /// A plugin switch's assignment as the settings document stores it: the
    /// key must name a switch an admitted plugin's Query declares (a Boolean
    /// `queryEngine.<key>` the engine does not own), and its declared default
    /// is stored as the absent key.
    pub(crate) fn plugin_query_setting(
        &self,
        key: &str,
        value: Option<bool>,
    ) -> Result<Option<bool>, String> {
        let supervisor = self
            .supervisor()
            .ok_or_else(|| BLOCKED_INVOKE_CODE.to_owned())?;
        let declared = format!("queryEngine.{key}");
        let default = supervisor
            .query_setting_descriptors()
            .into_iter()
            .filter(|_| plugin_setting_key(key))
            .find_map(|descriptor| match descriptor {
                QuerySettingDescriptorV1::Boolean {
                    key: setting,
                    default,
                    ..
                } if setting == declared => Some(default),
                _ => None,
            })
            .ok_or_else(|| "queryEngineSettingUnknown".to_owned())?;
        Ok(value.filter(|value| *value != default))
    }

    /// Every described plugin a whole-plugin default may name (admitted or
    /// not), with the format it opens and its declared `open.order`.
    pub(crate) fn plugin_default_candidates(&self) -> Vec<PluginDefaultCandidate> {
        self.supervisor()
            .map(|supervisor| {
                supervisor
                    .plugin_openers()
                    .into_iter()
                    .map(|opener| PluginDefaultCandidate {
                        plugin_id: opener.plugin_id,
                        format_id: opener.format_id,
                        open_order: opener.open_order,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The plugin that serves new independent work for `format_id`: the
    /// Settings choice when it names a described plugin of that format,
    /// otherwise the format's described plugin with the lowest `open.order`.
    pub(crate) fn default_plugin(
        &self,
        format_id: &str,
        defaults: &PluginDefaultsSection,
    ) -> Result<String, String> {
        if !valid_format_identifier(format_id) {
            return Err("formatPluginDefaultUnknown".to_owned());
        }
        if self.supervisor().is_none() {
            return Err(BLOCKED_INVOKE_CODE.to_owned());
        }
        let chosen = defaults
            .effective(format_id, &self.plugin_default_candidates())
            .ok_or_else(|| "formatPluginDefaultUnresolved".to_owned())?;
        self.validate_plugin_default(format_id, &chosen)?;
        Ok(chosen)
    }

    pub(crate) fn select_plugin_function(
        &self,
        plugin_id: &str,
        function_id: &str,
    ) -> Result<ValidatedOperationSelection, String> {
        let format_id = function_format(function_id)
            .ok_or_else(|| "formatPluginOperationUnavailable".to_owned())?;
        self.validate_plugin_default(format_id, plugin_id)?;
        self.supervisor()
            .ok_or_else(|| BLOCKED_INVOKE_CODE.to_owned())?
            .resolve_function_for_provider(&plugin_provider_id(plugin_id), function_id)
            .map_err(availability_error)
    }

    pub(crate) fn acquire_operation(
        &self,
        selection: &ValidatedOperationSelection,
        owner: &str,
    ) -> Result<ReadyWorker, String> {
        #[cfg(test)]
        if let Some(worker) = &self.inner.test_worker {
            if selection.entry_reference() != worker.entry_reference
                || selection.worker_group_id() != worker.worker_group_id
            {
                return Err("formatPluginProviderSelectionMismatch".into());
            }
            return Ok(ReadyWorker {
                entry_reference: worker.entry_reference.clone(),
                worker_group_id: worker.worker_group_id.clone(),
                epoch_reference: worker.epoch_reference.clone(),
                connection: worker.connection.clone(),
            });
        }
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
pub(crate) fn read_format_capability_directory(
    state: State<'_, FormatPluginRuntime>,
) -> Result<FormatCapabilityDirectoryV1, String> {
    state
        .supervisor()
        .ok_or_else(|| BLOCKED_INVOKE_CODE.to_owned())?
        .read_directory()
        .map_err(availability_error)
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

/// The application targets macOS on Apple Silicon and Intel only.
fn supported_platform(platform: &PlatformIdentity) -> bool {
    platform.operating_system == "macos"
        && matches!(platform.architecture.as_str(), "aarch64" | "x86_64")
}

#[cfg(test)]
pub(crate) fn in_process_worker_for_test(
    worker: &crate::test_worker::TestWorker,
    catalog: prisena_format_plugin_host::contract::OperationCatalogV1,
) -> FormatPluginRuntime {
    let mut plugin = selected_tests::plugin("parquet");
    plugin.operation_catalog = catalog;
    let provider = plugin.provider_id.clone();
    let mut runtime = selected_tests::described_runtime(vec![plugin]);
    let selected = runtime
        .select_operation("lifecycle.open", Some(&provider))
        .unwrap();
    Arc::get_mut(&mut runtime.inner).unwrap().test_worker = Some(ReadyWorker {
        entry_reference: selected.entry_reference().into(),
        worker_group_id: provider,
        epoch_reference: worker.epoch_reference.clone(),
        connection: worker.connection.clone(),
    });
    runtime
}

#[cfg(test)]
mod selected_tests {
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use prisena_format_plugin_host::contract::{
        BUILD_ID, CapabilityDirectoryRootStatusV1, InspectionTargetShapeV1, PluginRecognitionV1,
        WORKER_EXECUTABLE_NAME, WORKER_PROTOCOL_VERSION, WorkerDescriptionV1,
        WorkerPluginDescriptionV1, lifecycle_test_operation_catalog_v1,
    };
    use std::os::unix::fs::PermissionsExt;
    use tauri::ipc::{CallbackFn, InvokeBody, InvokeHandler};
    use tauri::test::{
        INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
    };
    use tauri::webview::InvokeRequest;
    use tauri::{Listener, WebviewUrl, WebviewWindowBuilder};

    /// A Parquet-like plugin description over the shared lifecycle catalog.
    pub(super) fn plugin(id: &str) -> WorkerPluginDescriptionV1 {
        let operation_catalog = lifecycle_test_operation_catalog_v1(&host_platform());
        let mut functions = operation_catalog
            .operations
            .iter()
            .map(|operation| operation.function_id.clone())
            .chain(["parquet.open".to_owned()])
            .collect::<Vec<_>>();
        functions.sort();
        functions.dedup();
        WorkerPluginDescriptionV1 {
            id: id.into(),
            format_id: "parquet".into(),
            provider_id: plugin_provider_id(id),
            target_kind: operation_catalog.inspection_target_kinds[0].clone(),
            target_shape: InspectionTargetShapeV1::File,
            open_order: 10,
            recognition: PluginRecognitionV1 {
                extensions: vec![".parquet".into()],
                magic_start_hex: None,
                magic_end_hex: None,
                magic_extensionless: false,
                directory: None,
            },
            functions,
            operation_catalog,
        }
    }

    /// A Worker binary that describes itself with no plugin.
    fn empty_runtime() -> FormatPluginRuntime {
        described_runtime(Vec::new())
    }

    pub(super) fn described_runtime(
        plugins: Vec<WorkerPluginDescriptionV1>,
    ) -> FormatPluginRuntime {
        // The description is read once while constructing the runtime, so the
        // temporary binary may disappear afterwards.
        let root = tempfile::tempdir().unwrap();
        let description = WorkerDescriptionV1 {
            build_id: BUILD_ID.into(),
            protocol_version: WORKER_PROTOCOL_VERSION.into(),
            plugins,
        };
        let executable = root.path().join(WORKER_EXECUTABLE_NAME);
        fs::write(
            &executable,
            format!(
                "#!/bin/sh\ncat <<'JSON'\n{}\nJSON\n",
                serde_json::to_string(&description).unwrap()
            ),
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        FormatPluginRuntime::from_worker_executable(Some(executable), host_platform())
    }

    #[test]
    fn reader_open_gesture_needs_the_explicit_build_and_admitted_file_declaration() {
        use prisena_core::workspace_root::RemoteRootFileOpen;
        use prisena_format_plugin_host::contract::{OperationAuthorityKindV1, OperationClassV1};
        const CASE: &str = "PRISENA_READER_ROOT_ELIGIBILITY_CASE";
        let Ok(case) = std::env::var(CASE) else {
            for (case, browser, legacy) in [
                ("default", None, None),
                ("zero", Some("0"), None),
                ("opt-in", Some("1"), None),
                ("legacy", Some("1"), Some("0")),
            ] {
                let mut child = std::process::Command::new(std::env::current_exe().unwrap());
                child.args(["--exact", "format_plugin_runtime::selected_tests::reader_open_gesture_needs_the_explicit_build_and_admitted_file_declaration"])
                    .env(CASE, case).env_remove("PRISENA_STORAGE_BROWSER").env_remove("PRISENA_STORAGE_BROWSER_LEGACY");
                if let Some(value) = browser {
                    child.env("PRISENA_STORAGE_BROWSER", value);
                }
                if let Some(value) = legacy {
                    child.env("PRISENA_STORAGE_BROWSER_LEGACY", value);
                }
                assert!(child.status().unwrap().success(), "{case}");
            }
            return;
        };
        assert_eq!(empty_runtime().reader_file_open(), RemoteRootFileOpen::None);
        assert_eq!(
            described_runtime(vec![plugin("ordinary")]).reader_file_open(),
            RemoteRootFileOpen::None
        );
        let mut reader = plugin("reader");
        for operation in &mut reader.operation_catalog.operations {
            if operation.class == OperationClassV1::Open {
                operation
                    .required_authority
                    .push(OperationAuthorityKindV1::ReaderRangeRead);
            }
        }
        let runtime = described_runtime(vec![reader]);
        assert_eq!(
            runtime.reader_file_open(),
            if cfg!(feature = "hdfs-reader-test-barriers") && case == "opt-in" {
                RemoteRootFileOpen::Direct
            } else {
                RemoteRootFileOpen::None
            }
        );
    }

    #[test]
    fn a_development_orc_file_is_recognized_but_refused_before_capture() {
        let declaration: serde_json::Value =
            serde_json::from_str(include_str!("../../plugins/formats/orc/plugin.json")).unwrap();
        assert_eq!(declaration["sources"], serde_json::json!(["localFile"]));
        let mut orc = plugin("orc");
        orc.format_id = "orc".into();
        orc.target_kind =
            prisena_format_plugin_host::contract::InspectionTargetKindV1::from_static("orcFile");
        orc.recognition.extensions = vec![
            declaration["recognition"]["extensions"][0]
                .as_str()
                .unwrap()
                .into(),
        ];
        orc.recognition.magic_start_hex = Some(
            declaration["recognition"]["magic"]["start"]
                .as_str()
                .unwrap()
                .as_bytes()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        );
        orc.functions = vec!["orc.open".into(), "orc.recognize".into()];
        orc.operation_catalog.inspection_target_kinds = vec![orc.target_kind.clone()];
        orc.operation_catalog.operations.retain(|operation| {
            operation.class == prisena_format_plugin_host::contract::OperationClassV1::Open
        });
        let open = &mut orc.operation_catalog.operations[0];
        open.operation_key = "orc.open.v1".into();
        open.function_id = "orc.open".into();
        open.opened_target_kind = Some(orc.target_kind.clone());
        open.required_authority =
            vec![prisena_format_plugin_host::contract::OperationAuthorityKindV1::LocalFileRead];
        let runtime = described_runtime(vec![orc]);
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("sample.orc"), b"ORCfixture").unwrap();
        assert!(
            matches!(runtime.bind_local_root(root.path()).unwrap().recognize(std::path::Path::new("sample.orc")), WorkspaceFormatRecognition::Candidate { format_id } if format_id == "orc")
        );
        let selected = runtime
            .select_operation("orc.open.v1", Some(&plugin_provider_id("orc")))
            .unwrap();
        let error: serde_json::Value = serde_json::from_str(
            &runtime
                .validate_captured_copy_source(&selected)
                .unwrap_err(),
        )
        .unwrap();
        assert_eq!(error["operationFailure"]["code"], "unsupportedPath");
        assert_eq!(error["operationFailure"]["subject"], "capturedCopy");
    }

    #[test]
    fn empty_description_is_ready_without_an_embedded_provider() {
        let runtime = empty_runtime();
        assert!(!runtime.opens_file_targets());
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
    fn native_open_file_follows_a_described_file_target() {
        assert!(described_runtime(vec![plugin("parquet")]).opens_file_targets());
        assert!(!empty_runtime().opens_file_targets());
        assert!(!FormatPluginRuntime::unsupported().opens_file_targets());
    }

    /// Settings that store `choice` for the Parquet-like format.
    fn choosing(choice: &str) -> PluginDefaultsSection {
        let mut defaults = PluginDefaultsSection::default();
        defaults.set("parquet", Some(choice.to_owned()), &[]);
        defaults
    }

    #[test]
    fn plugin_defaults_resolve_the_setting_or_the_lowest_open_order_plugin() {
        // `parquet-second` and `parquet-undeclared` are synthetic identities
        // that no `plugins/formats` declaration provides.
        let none = PluginDefaultsSection::default();
        let single = described_runtime(vec![plugin("parquet")]);
        assert_eq!(single.default_plugin("parquet", &none).unwrap(), "parquet");
        assert_eq!(
            single
                .default_plugin("parquet", &choosing("parquet-second"))
                .unwrap(),
            "parquet"
        );
        assert_eq!(
            single.plugin_default_candidates(),
            [PluginDefaultCandidate {
                plugin_id: "parquet".into(),
                format_id: "parquet".into(),
                open_order: 10,
            }]
        );
        single
            .validate_plugin_default("parquet", "parquet")
            .unwrap();
        assert_eq!(
            single
                .validate_plugin_default("parquet", "parquet-second")
                .unwrap_err(),
            "formatPluginDefaultNotSelected"
        );
        assert_eq!(
            single
                .validate_plugin_default("csvProbe", "parquet")
                .unwrap_err(),
            "formatPluginDefaultNotSelected"
        );
        assert_eq!(
            single
                .validate_plugin_default("parquet", "Parquet")
                .unwrap_err(),
            "formatPluginDefaultUnknown"
        );

        // Without a choice the lowest `open.order` serves new work; a choice
        // this build does not describe falls back to it too.
        let mut second = plugin("parquet-second");
        second.open_order = 5;
        let pair = described_runtime(vec![plugin("parquet"), second]);
        assert_eq!(
            pair.default_plugin("parquet", &choosing("parquet"))
                .unwrap(),
            "parquet"
        );
        assert_eq!(
            pair.default_plugin("parquet", &none).unwrap(),
            "parquet-second"
        );
        assert_eq!(
            pair.default_plugin("parquet", &choosing("parquet-undeclared"))
                .unwrap(),
            "parquet-second"
        );
        assert_eq!(
            pair.default_plugin("Parquet file", &none).unwrap_err(),
            "formatPluginDefaultUnknown"
        );
        assert_eq!(
            pair.select_plugin_function("parquet-undeclared", "parquet.query")
                .unwrap_err(),
            "formatPluginDefaultNotSelected"
        );
        let selection = pair
            .select_plugin_function("parquet-second", "parquet.query")
            .unwrap();
        assert_eq!(
            selection.worker_group_id(),
            "prisena.plugin.parquet-second.v1"
        );
        assert_eq!(
            empty_runtime()
                .default_plugin("parquet", &none)
                .unwrap_err(),
            "formatPluginDefaultUnresolved"
        );
        assert_eq!(
            FormatPluginRuntime::unsupported()
                .default_plugin("parquet", &none)
                .unwrap_err(),
            BLOCKED_INVOKE_CODE
        );
        assert!(empty_runtime().plugin_default_candidates().is_empty());
    }

    #[test]
    fn native_directory_command_is_full_read_and_retry_revision_is_canonical() {
        assert_eq!(
            CAPABILITY_DIRECTORY_CHANGED_EVENT,
            "format-capability-directory-changed"
        );
        let runtime = empty_runtime();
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
            prisena_format_plugin_host::contract::CAPABILITY_DIRECTORY_SCHEMA_V2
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
    fn directory_failure_does_not_install_an_application_wide_invoke_gate() {
        let root = tempfile::tempdir().unwrap();
        let runtime = FormatPluginRuntime::from_worker_executable(
            Some(root.path().join(WORKER_EXECUTABLE_NAME)),
            host_platform(),
        );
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
            "acknowledge_format_job_result",
            "discard_format_job_result",
            "close_format_session",
        ] {
            assert_eq!(runtime.invoke_rejection_code(command), None);
        }
        assert_eq!(
            runtime.invoke_rejection_code("dispatch_format_operation"),
            None
        );
    }
}
