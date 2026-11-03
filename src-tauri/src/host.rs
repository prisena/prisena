//! The Tauri shell: Window creation, native pickers, the application menu and
//! the command facade over the format-neutral host in `prisena-core`.

use crate::job_events::{JobCredentials, JobEventChannel, JobEventHub};
use crate::{
    connection_runtime, editor_windows, format_plugin_runtime, native_shell_copy, remote_roots,
};
use prisena_core::remote_discovery::S3DiscoveryClient;
use prisena_core::workspace_browser::application::{BrowserCommandKind, BrowserEventSink};
use prisena_core::workspace_browser::wire::{
    BrowserCommandReceipt, BrowserCommandRefusal, BrowserErrorCode, BrowserEvent,
    BrowserReceiptOutcome,
};
use prisena_core::workspace_root::RemoteRootFacts;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use prisena_core::application_preferences::{
    EffectiveQueryEngine, WorkerJobApplicationProjection, WorkerJobCatalogState,
    WorkerJobPolicyConstraint, WorkerJobPolicyState, plugin_setting_key,
};
use prisena_core::host_api::{
    FormatDispatchRequest, FormatDispatchResponse, FormatGenerationRequest,
    FormatJobEvidenceChunkEnvelope, FormatJobIdRequest, FormatJobReceipt, FormatJobResultEnvelope,
    FormatJobResultRequest, FormatPayloadKind, FormatQueryRequest, LocalOpenSourceRequest,
    LocalOpenSourceResponse, NativeMenuEventTarget, NewPluginOperationKind,
    NewPluginOperationSelection, PickGenerationDirectoryResponse, PickWorkspaceRootResponse,
    PluginPerformanceOperation, PluginPerformanceOutcome, PluginPerformanceStage,
    PrivatePayloadObject, PublishedGenerationDirectoryRequest, PublishedGenerationOutputRequest,
    RetainedProjectionEnvelope, RetainedProjectionRequest, SessionPresentationResponse,
    SessionSourceReopenRequest, WorkspaceSourceRequest, encode_framed_response,
};
use prisena_core::workspace_root::{
    SelectedWorkspaceRegistry, WorkspaceEntryPage, WorkspaceEntryRecognitionBatch,
    WorkspaceFormatRecognizer, WorkspaceRootSummary,
};
use prisena_core::{
    FormatJobTarget, HostEvidenceChunk, PrivateFormatPayload, ProcessWorkbenchRuntime,
    SelectedHostError, SessionReferenceKind, Workbench, WorkspaceSourceSelection,
};
#[cfg(test)]
use prisena_format_plugin_host::contract::WorkerJobSettingsV1;
use prisena_format_plugin_host::contract::grpc::valid_wire_id;
use prisena_format_plugin_host::contract::grpc_wire::ResultReference;
use prisena_format_plugin_host::contract::{
    QueryImplementationDeclarationV1, QuerySettingDescriptorV1, QuerySettingValueV1,
    QuerySettingsSnapshotV1, validate_query_settings_v1,
};
use tauri::menu::{IsMenuItem, Menu, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, Runtime, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

const OPEN_FILE_MENU_ID: &str = "prisena.file.open";
const OPEN_FOLDER_MENU_ID: &str = "prisena.file.open-folder";
const NEW_WINDOW_MENU_ID: &str = "prisena.file.new-window";
const OPEN_SETTINGS_MENU_ID: &str = "prisena.app.settings";
const OPEN_FILE_EVENT: &str = "prisena://native-menu/open-file";
const OPEN_FOLDER_EVENT: &str = "prisena://native-menu/open-folder";
const OPEN_SETTINGS_EVENT: &str = "prisena://native-menu/open-settings";

#[derive(Clone)]
pub(crate) struct SelectedHostState {
    inner: Arc<SelectedHostStateInner>,
}

struct SelectedHostStateInner {
    #[cfg(test)]
    browser_fixture: AtomicBool,
    process: Arc<ProcessWorkbenchRuntime>,
    // Ownership order: windows -> Workbench -> Root state -> operation slot.
    // Root preparation/I/O, native window dispatch and resource drops run outside.
    windows: Mutex<SelectedWindowRegistry>,
    next_window: AtomicU64,
    catalog_verified: AtomicBool,
    /// Every dispatched Job's event delivery, one watch per Worker connection.
    jobs: JobEventHub,
}

#[derive(Default)]
struct SelectedWindowRegistry {
    workbenches: BTreeMap<String, Arc<Workbench>>,
    workspace_paths: BTreeMap<PathBuf, String>,
    /// Mounted Root owners by Mount id, the object-store twin of the paths.
    mounted_owners: BTreeMap<String, String>,
    pending_windows: BTreeMap<String, Arc<OnceLock<bool>>>,
}

impl Default for SelectedHostState {
    fn default() -> Self {
        Self {
            inner: Arc::new(SelectedHostStateInner {
                #[cfg(test)]
                browser_fixture: AtomicBool::new(false),
                process: Arc::new(ProcessWorkbenchRuntime::default()),
                windows: Mutex::new(SelectedWindowRegistry::default()),
                next_window: AtomicU64::new(1),
                catalog_verified: AtomicBool::new(false),
                jobs: JobEventHub::default(),
            }),
        }
    }
}

/// Everything one object-store mount needs to become a Workspace Root: the
/// non-secret facts, the display identities, and the engine-free client.
/// Only tests clone it: a production copy would share one client and
/// AccessLease between two Roots and defer that lease's cleanup.
#[cfg_attr(test, derive(Clone))]
pub(crate) struct RemoteWorkspaceBinding {
    pub(crate) facts: RemoteRootFacts,
    pub(crate) display_name: String,
    pub(crate) display_path: String,
    pub(crate) client: Arc<S3DiscoveryClient>,
    pub(crate) recognition: prisena_core::workspace_root::RemoteRecognition,
}

/// One SFTP Mounted Root for the opt-in Storage Browser (WP10b): registry
/// facts only, without a client, lease or secret.
pub(crate) struct BrowserRemoteBinding {
    pub(crate) facts: RemoteRootFacts,
    pub(crate) display_name: String,
    pub(crate) display_path: String,
    pub(crate) recognition: prisena_core::workspace_root::RemoteRecognition,
    pub(crate) hdfs_activation:
        Option<prisena_core::workspace_browser::application::HdfsRootActivationSeed>,
}

impl SelectedHostState {
    fn browser_enabled(&self) -> bool {
        #[cfg(test)]
        if self.inner.browser_fixture.load(Ordering::Acquire) {
            return true;
        }
        prisena_core::workspace_browser::application::enabled()
    }

    #[cfg(test)]
    fn with_catalog_verified(catalog_verified: bool) -> Self {
        Self {
            inner: Arc::new(SelectedHostStateInner {
                #[cfg(test)]
                browser_fixture: AtomicBool::new(false),
                process: Arc::new(ProcessWorkbenchRuntime::default()),
                windows: Mutex::new(SelectedWindowRegistry::default()),
                next_window: AtomicU64::new(1),
                catalog_verified: AtomicBool::new(catalog_verified),
                jobs: JobEventHub::default(),
            }),
        }
    }

    async fn register_worker_connections(
        &self,
        connections: Vec<(
            String,
            String,
            String,
            Arc<prisena_format_plugin_host::WorkerConnection>,
        )>,
    ) -> Result<(), String> {
        let state = self.clone();
        tauri::async_runtime::spawn_blocking(move || {
            for (worker_group_id, entry_reference, epoch_reference, connection) in connections {
                state
                    .inner
                    .process
                    .worker_registry()
                    .register_connection(
                        worker_group_id,
                        entry_reference,
                        epoch_reference,
                        connection,
                    )
                    .map_err(command_error)?;
                state.inner.catalog_verified.store(true, Ordering::Release);
            }
            Ok(())
        })
        .await
        .map_err(|_| "formatPluginRegistrationFailed".to_owned())?
    }

    fn workbench(&self, window_id: &str) -> Result<Arc<Workbench>, String> {
        // An Editor Window's own invoke arrives as its opener (ADR-0120); a
        // label from the minted popup namespace must never grow a Workbench.
        if editor_windows::is_editor_window_label(window_id) {
            return Err(r#"{"code":"invalidAuthority","subject":"editor-window"}"#.to_owned());
        }
        let mut windows = self
            .inner
            .windows
            .lock()
            .map_err(|_| "selectedHostStateUnavailable".to_owned())?;
        if let Some(workbench) = windows.workbenches.get(window_id) {
            return Ok(Arc::clone(workbench));
        }
        let workbench = Arc::new(
            self.inner
                .process
                .create_workbench(window_id)
                .map_err(command_error)?,
        );
        windows
            .workbenches
            .insert(window_id.into(), Arc::clone(&workbench));
        Ok(workbench)
    }

    /// Source acquisition never creates an owner for a delayed invocation.
    /// Native setup/window builders register each live Workbench in advance.
    pub(crate) fn source_workbench<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
    ) -> Result<Arc<Workbench>, String> {
        self.registered_source_workbench(window.label(), || {
            window
                .app_handle()
                .get_webview_window(window.label())
                .is_some()
        })
    }

    fn registered_source_workbench(
        &self,
        window_id: &str,
        has_native_window: impl FnOnce() -> bool,
    ) -> Result<Arc<Workbench>, String> {
        // This presence snapshot alone takes Host -> Manager locks; binding
        // now creates/focuses native windows outside the Host lock. Presence
        // and the existing owner lookup must share this critical
        // section: a legacy lazy lookup cannot substitute a new owner between
        // an old presence observation and this acquisition's owner lookup.
        let windows = self
            .inner
            .windows
            .lock()
            .map_err(|_| "selectedHostStateUnavailable".to_owned())?;
        if !has_native_window() {
            return Err("sourceOwnerWindowUnavailable".into());
        }
        windows
            .workbenches
            .get(window_id)
            .cloned()
            .ok_or_else(|| "sourceOwnerWindowUnavailable".into())
    }

    /// Follow one dispatched Job on its Channel until its terminal event;
    /// the watch answers the Job's credential requests through `credentials`.
    fn watch_job(
        &self,
        workbench: Arc<Workbench>,
        dispatched: &FormatDispatchResponse,
        on_event: JobEventChannel,
        credentials: &connection_runtime::ApplicationRegistryState,
    ) {
        let credentials: Arc<dyn JobCredentials> = Arc::new(credentials.clone());
        self.inner
            .jobs
            .watch(workbench, dispatched, on_event, credentials);
    }

    pub(crate) async fn apply_worker_job_settings(
        &self,
        document_revision: u64,
        settings: prisena_format_plugin_host::contract::WorkerJobSettingsV1,
    ) -> Result<(), String> {
        let process = Arc::clone(&self.inner.process);
        tauri::async_runtime::spawn_blocking(move || {
            process
                .worker_registry()
                .apply_worker_job_settings(document_revision, settings)
                .map_err(command_error)
        })
        .await
        .map_err(|_| "formatPluginPolicyApplicationFailed".to_owned())?
    }

    /// An SFTP host-key observation was cleared without trusting it: every
    /// Window's Browser Root of that Connection rebinds (D4).
    pub(crate) fn browser_connection_trust_cleared(&self, connection_id: &str) {
        let workbenches = self
            .inner
            .windows
            .lock()
            .map(|windows| windows.workbenches.values().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        for workbench in workbenches {
            workbench.browser_connection_trust_cleared(connection_id);
        }
    }

    pub(crate) fn reconcile_open_copies(&self) {
        let owners = self
            .inner
            .windows
            .lock()
            .map(|windows| windows.workbenches.values().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        for owner in owners {
            owner.reconcile_open_copies();
        }
    }

    pub(crate) fn install_worker_revision_fences(
        &self,
        revisions: &[String],
    ) -> Result<(), String> {
        let workbenches = self
            .inner
            .windows
            .lock()
            .map_err(|_| "selectedHostStateUnavailable".to_owned())?
            .workbenches
            .values()
            .cloned()
            .collect::<Vec<_>>();
        let mut first_error = None;
        for revision in revisions {
            for workbench in &workbenches {
                workbench.revoke_browser_revision(revision);
                if let Err(error) = workbench.revoke_connection_revision(revision)
                    && first_error.is_none()
                {
                    first_error = Some(command_error(error));
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    pub(crate) fn worker_query_resources_projection(
        &self,
    ) -> Vec<prisena_core::application_preferences::WorkerQueryResourceProjection> {
        self.inner
            .process
            .worker_registry()
            .worker_query_resource_status()
            .unwrap_or_default()
    }

    pub(crate) fn worker_job_application_projection(&self) -> WorkerJobApplicationProjection {
        if !self.inner.catalog_verified.load(Ordering::Acquire) {
            return WorkerJobApplicationProjection::default();
        }
        let Ok(status) = self.inner.process.worker_registry().worker_policy_status() else {
            return WorkerJobApplicationProjection {
                catalog_state: WorkerJobCatalogState::Verified,
                policy_state: WorkerJobPolicyState::Pending,
                applied_document_revision: None,
                constraint: Some(WorkerJobPolicyConstraint::WorkerProtocolFailed),
            };
        };
        WorkerJobApplicationProjection {
            catalog_state: WorkerJobCatalogState::Verified,
            policy_state: if status.applied_revision == Some(status.committed_revision)
                && status.constraint.is_none()
            {
                WorkerJobPolicyState::Applied
            } else {
                WorkerJobPolicyState::Pending
            },
            applied_document_revision: status.applied_revision,
            constraint: status.constraint,
        }
    }

    fn retire_window(&self, window_id: &str) {
        let retired = self.inner.windows.lock().ok().and_then(|mut windows| {
            windows
                .workspace_paths
                .retain(|_, owner| owner != window_id);
            windows.mounted_owners.retain(|_, owner| owner != window_id);
            if let Some(ready) = windows.pending_windows.remove(window_id) {
                let _ = ready.set(false);
            }
            let workbench = windows.workbenches.remove(window_id)?;
            workbench.fence();
            let detached = workbench
                .workspace()
                .current()
                .ok()
                .flatten()
                .and_then(|root| workbench.workspace().detach(&root.root_id).ok().flatten());
            Some((workbench, detached))
        });
        crate::local_source_picker::retire_owner(window_id);
        if let Some((workbench, detached)) = retired {
            workbench.close_browser();
            tauri::async_runtime::spawn_blocking(move || {
                drop(detached);
                let _ = workbench.shutdown();
            });
        }
    }

    fn shutdown(&self) {
        self.inner.process.shutdown();
        let workbenches = self
            .inner
            .windows
            .lock()
            .map(|mut windows| {
                windows.workspace_paths.clear();
                windows.mounted_owners.clear();
                for ready in std::mem::take(&mut windows.pending_windows).into_values() {
                    let _ = ready.set(false);
                }
                std::mem::take(&mut windows.workbenches)
                    .into_values()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for workbench in workbenches {
            workbench.close_browser();
            if let Ok(Some(root)) = workbench.workspace().current() {
                let _ = workbench.workspace().remove(&root.root_id);
            }
            let _ = workbench.shutdown();
        }
        // All owner/source fences precede the only process-wide picker reset.
        crate::local_source_picker::shutdown();
    }

    fn release_workspace(&self, window_id: &str, root_id: &str) -> Result<bool, String> {
        let (detached, workbench) = {
            let mut windows = self
                .inner
                .windows
                .lock()
                .map_err(|_| "selectedHostStateUnavailable".to_owned())?;
            let workbench = windows
                .workbenches
                .get(window_id)
                .cloned()
                .ok_or_else(|| "selectedWorkspaceOwnerUnavailable".to_owned())?;
            let detached = workbench
                .workspace()
                .detach(root_id)
                .map_err(command_error)?;
            if detached.is_some() {
                windows
                    .workspace_paths
                    .retain(|_, owner| owner != window_id);
                windows.mounted_owners.retain(|_, owner| owner != window_id);
            }
            (detached, workbench)
        };
        // ReadDir/client destruction must not extend the process lock scope.
        if detached.is_some() {
            workbench.remove_browser_root(root_id);
        }
        Ok(detached.is_some())
    }

    /// Mount one object-store Root with the local picker's ownership policy.
    pub(crate) fn bind_remote_workspace<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        caller_window_id: &str,
        disposition: prisena_core::host_api::OpenRootDisposition,
        binding: RemoteWorkspaceBinding,
    ) -> Result<PickWorkspaceRootResponse, String> {
        self.bind_remote_workspace_with(app, caller_window_id, disposition, binding, |id| {
            build_workbench_window(app, id)
        })
    }

    fn bind_remote_workspace_with<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        caller_window_id: &str,
        disposition: prisena_core::host_api::OpenRootDisposition,
        binding: RemoteWorkspaceBinding,
        build: impl FnOnce(&str) -> tauri::Result<WebviewWindow<R>>,
    ) -> Result<PickWorkspaceRootResponse, String> {
        let mount_id = binding.facts.mount_id.clone();
        let prepared = SelectedWorkspaceRegistry::prepare_remote(
            binding.facts,
            binding.display_name,
            binding.display_path,
            binding.client,
            binding.recognition,
        );
        self.bind_prepared_mount_with(
            app,
            caller_window_id,
            disposition,
            mount_id,
            prepared,
            build,
        )
    }

    /// Mount one SFTP Root for the opt-in Storage Browser (WP10b). Memory
    /// only: no connection, vault read or client; each Browser operation
    /// later acquires from the original Binding.
    pub(crate) fn bind_browser_remote_workspace<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        caller_window_id: &str,
        disposition: prisena_core::host_api::OpenRootDisposition,
        binding: BrowserRemoteBinding,
    ) -> Result<PickWorkspaceRootResponse, String> {
        let mount_id = binding.facts.mount_id.clone();
        let prepared = SelectedWorkspaceRegistry::prepare_browser_remote(
            binding.facts,
            binding.display_name,
            binding.display_path,
            binding.recognition,
        );
        let prepared = if let Some(seed) = binding.hdfs_activation {
            prepared.with_hdfs_activation(seed).map_err(command_error)?
        } else {
            prepared
        };
        self.bind_prepared_mount_with(
            app,
            caller_window_id,
            disposition,
            mount_id,
            prepared,
            |id| build_workbench_window(app, id),
        )
    }

    /// One Mounted Root's Window ownership: an owner Window is focused, an
    /// empty caller binds it, an occupied caller opens another Window.
    fn bind_prepared_mount_with<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        caller_window_id: &str,
        disposition: prisena_core::host_api::OpenRootDisposition,
        mount_id: String,
        prepared: prisena_core::workspace_root::PreparedWorkspaceRoot,
        build: impl FnOnce(&str) -> tauri::Result<WebviewWindow<R>>,
    ) -> Result<PickWorkspaceRootResponse, String> {
        let mut retried_pending = false;
        loop {
            let mut windows = self
                .inner
                .windows
                .lock()
                .map_err(|_| "selectedHostStateUnavailable".to_owned())?;
            if let Some(owner) = windows.mounted_owners.get(&mount_id).cloned() {
                let ready = windows.pending_windows.get(&owner).cloned();
                drop(windows);
                if let Some(response) = focus_workspace_owner(app, owner, ready)? {
                    return Ok(response);
                }
                if retried_pending {
                    return Err("selectedWorkspaceOwnerUnavailable".into());
                }
                retried_pending = true;
                continue;
            }
            let caller = windows
                .workbenches
                .get(caller_window_id)
                .cloned()
                .ok_or_else(|| "selectedWorkspaceOwnerUnavailable".to_owned())?;
            let bind_here = matches!(
                disposition,
                prisena_core::host_api::OpenRootDisposition::FocusOrOpen
            ) && caller
                .workspace()
                .current()
                .map_err(command_error)?
                .is_none();
            if bind_here {
                let root = caller
                    .workspace()
                    .bind_prepared(prepared)
                    .map_err(command_error)?;
                windows
                    .mounted_owners
                    .insert(mount_id, caller_window_id.into());
                return Ok(PickWorkspaceRootResponse::BoundCaller { root });
            }
            let window_id = self.next_window_label()?;
            let workbench = Arc::new(
                self.inner
                    .process
                    .create_workbench(&window_id)
                    .map_err(command_error)?,
            );
            let root = workbench
                .workspace()
                .bind_prepared(prepared)
                .map_err(command_error)?;
            let ready = Arc::new(OnceLock::new());
            windows
                .pending_windows
                .insert(window_id.clone(), Arc::clone(&ready));
            windows
                .workbenches
                .insert(window_id.clone(), Arc::clone(&workbench));
            windows.mounted_owners.insert(mount_id, window_id.clone());
            drop(windows);
            return self.open_workspace_window(window_id, root, workbench, ready, build);
        }
    }

    fn bind_local_workspace<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        caller_window_id: &str,
        selected_path: PathBuf,
        recognizer: &dyn WorkspaceFormatRecognizer,
    ) -> Result<PickWorkspaceRootResponse, String> {
        self.bind_local_workspace_with(app, caller_window_id, selected_path, recognizer, |id| {
            build_workbench_window(app, id)
        })
    }

    fn bind_local_workspace_with<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        caller_window_id: &str,
        selected_path: PathBuf,
        recognizer: &dyn WorkspaceFormatRecognizer,
        build: impl FnOnce(&str) -> tauri::Result<WebviewWindow<R>>,
    ) -> Result<PickWorkspaceRootResponse, String> {
        let canonical = SelectedWorkspaceRegistry::canonical_local_path(&selected_path)
            .map_err(command_error)?;
        let mut prepared = None;
        let mut retried_pending = false;
        loop {
            let mut windows = self
                .inner
                .windows
                .lock()
                .map_err(|_| "selectedHostStateUnavailable".to_owned())?;
            if let Some(owner) = windows.workspace_paths.get(&canonical).cloned() {
                let ready = windows.pending_windows.get(&owner).cloned();
                drop(windows);
                if let Some(response) = focus_workspace_owner(app, owner, ready)? {
                    return Ok(response);
                }
                if retried_pending {
                    return Err("selectedWorkspaceOwnerUnavailable".into());
                }
                retried_pending = true;
                continue;
            }
            if prepared.is_none() {
                drop(windows);
                prepared = Some(
                    SelectedWorkspaceRegistry::prepare_local(canonical.clone(), recognizer)
                        .map_err(command_error)?,
                );
                continue;
            }
            let caller = windows
                .workbenches
                .get(caller_window_id)
                .cloned()
                .ok_or_else(|| "selectedWorkspaceOwnerUnavailable".to_owned())?;
            if caller
                .workspace()
                .current()
                .map_err(command_error)?
                .is_none()
            {
                let root = caller
                    .workspace()
                    .bind_prepared(prepared.take().expect("root prepared outside windows lock"))
                    .map_err(command_error)?;
                windows
                    .workspace_paths
                    .insert(canonical, caller_window_id.into());
                return Ok(PickWorkspaceRootResponse::BoundCaller { root });
            }
            let window_id = self.next_window_label()?;
            let workbench = Arc::new(
                self.inner
                    .process
                    .create_workbench(&window_id)
                    .map_err(command_error)?,
            );
            let root = workbench
                .workspace()
                .bind_prepared(prepared.take().expect("root prepared outside windows lock"))
                .map_err(command_error)?;
            let ready = Arc::new(OnceLock::new());
            windows
                .pending_windows
                .insert(window_id.clone(), Arc::clone(&ready));
            windows
                .workbenches
                .insert(window_id.clone(), Arc::clone(&workbench));
            windows.workspace_paths.insert(canonical, window_id.clone());
            drop(windows);
            return self.open_workspace_window(window_id, root, workbench, ready, build);
        }
    }

    fn open_workspace_window<R: Runtime>(
        &self,
        window_id: String,
        root: WorkspaceRootSummary,
        workbench: Arc<Workbench>,
        ready: Arc<OnceLock<bool>>,
        build: impl FnOnce(&str) -> Result<WebviewWindow<R>, tauri::Error>,
    ) -> Result<PickWorkspaceRootResponse, String> {
        let window = match build(&window_id) {
            Ok(window) => window,
            Err(_) => {
                self.retire_window(&window_id);
                let _ = ready.set(false);
                return Err("selectedWindowCreateFailed".into());
            }
        };
        let published = self.inner.windows.lock().ok().is_some_and(|mut windows| {
            let current = windows
                .workbenches
                .get(&window_id)
                .is_some_and(|current| Arc::ptr_eq(current, &workbench))
                && windows
                    .pending_windows
                    .get(&window_id)
                    .is_some_and(|current| Arc::ptr_eq(current, &ready))
                && workbench
                    .workspace()
                    .current()
                    .ok()
                    .flatten()
                    .is_some_and(|current| current.root_id == root.root_id);
            if current {
                windows.pending_windows.remove(&window_id);
                let _ = ready.set(true);
            }
            current
        });
        if !published {
            self.retire_window(&window_id);
            let _ = ready.set(false);
            let _ = window.close();
            return Err("selectedWorkspaceOwnerUnavailable".into());
        }
        Ok(PickWorkspaceRootResponse::OpenedWindow { window_id, root })
    }

    fn next_window_label(&self) -> Result<String, String> {
        let sequence = self
            .inner
            .next_window
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                current.checked_add(1)
            })
            .map_err(|_| "selectedWindowIdentityExhausted".to_owned())?;
        Ok(format!("prisena-window-{sequence}"))
    }
}

/// None means the pending creator failed; the caller may retry binding once.
fn focus_workspace_owner<R: Runtime>(
    app: &AppHandle<R>,
    owner: String,
    ready: Option<Arc<OnceLock<bool>>>,
) -> Result<Option<PickWorkspaceRootResponse>, String> {
    if let Some(ready) = ready
        && !wait_for_workspace_window(&ready)?
    {
        return Ok(None);
    }
    let window = app
        .get_webview_window(&owner)
        .ok_or_else(|| "selectedWorkspaceOwnerUnavailable".to_owned())?;
    window
        .set_focus()
        .map_err(|_| "selectedWorkspaceFocusFailed".to_owned())?;
    Ok(Some(PickWorkspaceRootResponse::FocusedExisting {
        window_id: owner,
    }))
}

fn wait_for_workspace_window(ready: &OnceLock<bool>) -> Result<bool, String> {
    if let Some(ready) = ready.get() {
        return Ok(*ready);
    }
    // open_mounted_root has a synchronous binding seam on Tauri's multi-thread
    // Tokio runtime. Hand its scheduler worker off before waiting; plain
    // blocking callers can use the same path without entering a runtime.
    // A current-thread async runtime cannot service a synchronous wait.
    if tokio::runtime::Handle::try_current().is_ok_and(|runtime| {
        runtime.runtime_flavor() == tokio::runtime::RuntimeFlavor::CurrentThread
    }) {
        return Err(command_error(SelectedHostError::new(
            prisena_core::SelectedHostErrorCode::WorkerFailure,
            "workspace-window",
        )));
    }
    Ok(tokio::task::block_in_place(|| *ready.wait()))
}

fn fetched_worker_job_id(reference: &ResultReference) -> Result<String, &'static str> {
    reference
        .job
        .as_ref()
        .and_then(|job| job.job_id.as_deref())
        .filter(|job_id| valid_wire_id(job_id, 96))
        .map(str::to_owned)
        .ok_or("formatPluginPrivateResponseInvalid")
}

/// The JSON encoding of one plugin-private request object, within the
/// private payload bound.
fn private_payload(object: &PrivatePayloadObject) -> Result<PrivateFormatPayload, String> {
    let bytes =
        serde_json::to_vec(object).map_err(|_| "formatPluginPrivatePayloadInvalid".to_owned())?;
    PrivateFormatPayload::new(bytes).map_err(command_error)
}

/// Submit one prepared Job on its connection's Job channel (ADR-0168), which
/// accepts or refuses it outright.
fn submit_prepared_job(
    workbench: &Workbench,
    sequence: u64,
) -> Result<FormatDispatchResponse, SelectedHostError> {
    Ok(FormatDispatchResponse {
        job_id: workbench.submit_prepared(sequence)?,
    })
}

#[tauri::command]
async fn dispatch_format_operation<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    settings: State<'_, connection_runtime::ApplicationRegistryState>,
    request: FormatDispatchRequest,
    on_event: JobEventChannel,
) -> Result<FormatDispatchResponse, String> {
    let diagnostic_started = crate::plugin_performance::started();
    let diagnostic_operation = match &request.target {
        FormatJobTarget::Opening { .. } => PluginPerformanceOperation::Open,
        _ => PluginPerformanceOperation::Job,
    };
    let mut diagnostic_vault_wait = None;
    let workbench = state.workbench(window.label())?;
    let operation_key = request.operation_key;
    let target = request.target;
    let captured_copy = workbench
        .is_captured_copy_target(&target)
        .map_err(command_error)?;
    struct CopyAcceptanceGuard(Option<(Arc<Workbench>, String)>);
    impl Drop for CopyAcceptanceGuard {
        fn drop(&mut self) {
            if let Some((owner, id)) = &self.0 {
                let _ = owner.close_pending_opening(id);
            }
        }
    }
    let mut copy_guard = CopyAcceptanceGuard(if captured_copy {
        let FormatJobTarget::Opening { open_request_id } = &target else {
            return Err("storageBrowserInvalidRequest".into());
        };
        Some((workbench.clone(), open_request_id.clone()))
    } else {
        None
    });
    let payload = private_payload(&request.private_payload)?;
    let policy = settings.frozen_worker_job_policy().await?;
    if captured_copy {
        let cancellation = workbench
            .captured_open_cancellation(&target)
            .map_err(command_error)?;
        let validating = workbench.clone();
        let validating_target = target.clone();
        tauri::async_runtime::spawn_blocking(move || {
            validating.validate_captured_open(&validating_target)
        })
        .await
        .map_err(|_| "formatPluginDispatchFailed".to_owned())?
        .map_err(command_error)?;
        let vault = window.state::<crate::credential_vault::CredentialVaultState>();
        vault
            .ensure_ready_for_copy(&window, &cancellation)
            .await
            .map_err(command_error)?;
    }
    if !captured_copy
        && workbench
            .target_requires_vault(&target)
            .map_err(command_error)?
    {
        let vault = window.state::<crate::credential_vault::CredentialVaultState>();
        let wait_started = crate::plugin_performance::started();
        let ready = vault.ensure_ready(&window).await;
        let wait_ms = crate::plugin_performance::elapsed_if_collecting(wait_started);
        if matches!(ready, Ok(true)) {
            diagnostic_vault_wait = Some((wait_started, wait_ms));
        } else {
            crate::plugin_performance::observe_vault_wait(
                wait_started,
                wait_ms,
                window.label(),
                diagnostic_operation,
                None,
                match &ready {
                    Ok(false) => PluginPerformanceOutcome::Canceled,
                    _ => PluginPerformanceOutcome::Failed,
                },
            );
        }
        if !ready? {
            return Err("vaultCanceled".to_owned());
        }
    }
    let availability = format_plugins.inner().clone();
    let selection = match workbench
        .accepted_operation_selection(&operation_key, &target)
        .map_err(command_error)?
    {
        Some(selected) => selected,
        None => {
            let worker_group_id = workbench
                .operation_provider(&operation_key, &target)
                .map_err(command_error)?;
            availability.select_operation(&operation_key, Some(&worker_group_id))?
        }
    };
    let owner = window.label().to_owned();
    if captured_copy {
        format_plugins.validate_captured_copy_source(&selection)?;
    }
    let ready = tauri::async_runtime::spawn_blocking(move || {
        availability.acquire_operation(&selection, &owner)
    })
    .await
    .map_err(|_| "formatPluginAvailabilityFailed".to_owned())??;
    state
        .register_worker_connections(vec![(
            ready.worker_group_id,
            ready.entry_reference,
            ready.epoch_reference,
            ready.connection,
        )])
        .await?;
    if captured_copy {
        let progress_channel = on_event.clone();
        let sink: prisena_core::workspace_browser::application::OpenCopyEventSink =
            Arc::new(move |event| progress_channel.send(event).is_ok());
        let reserve_workbench = workbench.clone();
        let reserve_operation = operation_key.clone();
        let copy_job = tauri::async_runtime::spawn_blocking(move || {
            reserve_workbench.reserve_open_copy(&reserve_operation, &target, sink)
        })
        .await
        .map_err(|_| "formatPluginDispatchFailed".to_owned())?
        .map_err(command_error)?;
        if !crate::job_events::copy_submitted(&workbench, &copy_job, &on_event) {
            workbench.abandon_open_copy(&copy_job);
            return Err("formatPluginDispatchFailed".into());
        }
        let response = FormatDispatchResponse {
            job_id: copy_job.job_id().into(),
        };
        copy_guard.0 = None;
        let settings = settings.inner().clone();
        let hub = state.inner.jobs.clone();
        tauri::async_runtime::spawn(async move {
            let outcome = workbench
                .run_open_copy(copy_job.clone(), operation_key, payload, policy)
                .await;
            match outcome {
                Ok(job_id) => hub.watch_after_copy(
                    workbench,
                    &FormatDispatchResponse { job_id },
                    on_event,
                    Arc::new(settings),
                ),
                Err(error) => {
                    workbench.abandon_open_copy(&copy_job);
                    crate::job_events::copy_failed(&workbench, &copy_job, &on_event, &error);
                }
            }
        });
        return Ok(response);
    }
    let dispatch_workbench = Arc::clone(&workbench);
    let response = tauri::async_runtime::spawn_blocking(move || {
        let sequence = dispatch_workbench.prepare_job(&operation_key, &target, payload, policy)?;
        submit_prepared_job(&dispatch_workbench, sequence)
    })
    .await
    .map_err(|_| "formatPluginDispatchFailed".to_owned())?
    .map_err(command_error)?;
    state.watch_job(workbench, &response, on_event, &settings);
    if let Some((start, duration)) = diagnostic_vault_wait {
        crate::plugin_performance::observe_vault_wait(
            start,
            duration,
            window.label(),
            diagnostic_operation,
            Some(response.job_id.as_str()),
            PluginPerformanceOutcome::Observed,
        );
    }
    crate::plugin_performance::observe(
        diagnostic_started,
        window.label(),
        diagnostic_operation,
        PluginPerformanceStage::NativeDispatch,
        Some(response.job_id.as_str()),
        None,
        PluginPerformanceOutcome::Observed,
    );
    Ok(response)
}

#[tauri::command]
async fn dispatch_format_generation<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    settings: State<'_, connection_runtime::ApplicationRegistryState>,
    request: FormatGenerationRequest,
    on_event: JobEventChannel,
) -> Result<FormatDispatchResponse, String> {
    let payload = private_payload(&request.private_payload)?;
    let policy = settings.frozen_worker_job_policy().await?;
    let workbench = state.workbench(window.label())?;
    let operation_key = request.operation_key;
    let availability = format_plugins.inner().clone();
    let selection =
        availability.select_operation(&operation_key, request.worker_group_id.as_deref())?;
    let acquire_selection = selection.clone();
    let owner = window.label().to_owned();
    let ready = tauri::async_runtime::spawn_blocking(move || {
        availability.acquire_operation(&acquire_selection, &owner)
    })
    .await
    .map_err(|_| "formatPluginAvailabilityFailed".to_owned())??;
    state
        .register_worker_connections(vec![(
            ready.worker_group_id,
            ready.entry_reference,
            ready.epoch_reference,
            ready.connection,
        )])
        .await?;
    let dispatch_workbench = Arc::clone(&workbench);
    let response = tauri::async_runtime::spawn_blocking(move || {
        let sequence = dispatch_workbench.prepare_generation_qualified(
            &selection,
            &request.generation_id,
            &request.destination,
            &request.directory_name,
            payload,
            policy,
        )?;
        submit_prepared_job(&dispatch_workbench, sequence)
    })
    .await
    .map_err(|_| "formatPluginGenerationDispatchFailed".to_owned())?
    .map_err(command_error)?;
    state.watch_job(workbench, &response, on_event, &settings);
    Ok(response)
}

#[tauri::command]
async fn dispatch_format_query<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    settings: State<'_, connection_runtime::ApplicationRegistryState>,
    request: FormatQueryRequest,
    on_event: JobEventChannel,
) -> Result<FormatDispatchResponse, String> {
    let diagnostic_started = crate::plugin_performance::started();
    let mut diagnostic_vault_wait = None;
    let workbench = state.workbench(window.label())?;
    let payload = private_payload(&request.private_payload)?;
    let declaration = workbench
        .session_query_declaration(&request.function_id, &request.session_handle)
        .map_err(command_error)?;
    if workbench
        .target_requires_vault(&FormatJobTarget::Session {
            session_handle: request.session_handle.clone(),
        })
        .map_err(command_error)?
    {
        let vault = window.state::<crate::credential_vault::CredentialVaultState>();
        let wait_started = crate::plugin_performance::started();
        let ready = vault.ensure_ready(&window).await;
        let wait_ms = crate::plugin_performance::elapsed_if_collecting(wait_started);
        if matches!(ready, Ok(true)) {
            diagnostic_vault_wait = Some((wait_started, wait_ms));
        } else {
            crate::plugin_performance::observe_vault_wait(
                wait_started,
                wait_ms,
                window.label(),
                PluginPerformanceOperation::Query,
                None,
                match &ready {
                    Ok(false) => PluginPerformanceOutcome::Canceled,
                    _ => PluginPerformanceOutcome::Failed,
                },
            );
        }
        if !ready? {
            return Err("vaultCanceled".to_owned());
        }
    }
    let (effective_settings, policy) = settings.frozen_query_configuration().await?;
    let query_settings = freeze_query_settings(&declaration, effective_settings)?;
    let dispatch_workbench = Arc::clone(&workbench);
    let response = tauri::async_runtime::spawn_blocking(move || {
        let sequence = dispatch_workbench.prepare_session_query_with_settings(
            &request.function_id,
            &request.session_handle,
            payload,
            query_settings,
            policy,
        )?;
        submit_prepared_job(&dispatch_workbench, sequence)
    })
    .await
    .map_err(|_| "formatPluginQueryDispatchFailed".to_owned())?
    .map_err(command_error)?;
    state.watch_job(workbench, &response, on_event, &settings);
    if let Some((start, duration)) = diagnostic_vault_wait {
        crate::plugin_performance::observe_vault_wait(
            start,
            duration,
            window.label(),
            PluginPerformanceOperation::Query,
            Some(response.job_id.as_str()),
            PluginPerformanceOutcome::Observed,
        );
    }
    crate::plugin_performance::observe(
        diagnostic_started,
        window.label(),
        PluginPerformanceOperation::Query,
        PluginPerformanceStage::NativeDispatch,
        Some(response.job_id.as_str()),
        None,
        PluginPerformanceOutcome::Observed,
    );
    Ok(response)
}

fn freeze_query_settings(
    declaration: &QueryImplementationDeclarationV1,
    effective: EffectiveQueryEngine,
) -> Result<QuerySettingsSnapshotV1, String> {
    let mut values = Vec::with_capacity(declaration.settings.len());
    for descriptor in &declaration.settings {
        let value = match (descriptor.key(), descriptor) {
            ("queryEngine.memoryLimitMib", QuerySettingDescriptorV1::NullableInteger { .. }) => {
                QuerySettingValueV1::NullableInteger {
                    key: descriptor.key().into(),
                    value: effective
                        .memory_limit_mib
                        .map(i64::try_from)
                        .transpose()
                        .map_err(|_| "queryEngineSettingsInvalid".to_owned())?,
                }
            }
            ("queryEngine.diskSpill", QuerySettingDescriptorV1::Boolean { .. }) => {
                QuerySettingValueV1::Boolean {
                    key: descriptor.key().into(),
                    value: effective.disk_spill,
                }
            }
            ("queryEngine.executorThreads", QuerySettingDescriptorV1::Integer { .. }) => {
                QuerySettingValueV1::Integer {
                    key: descriptor.key().into(),
                    value: i64::from(effective.executor_threads),
                }
            }
            ("queryEngine.targetPartitions", QuerySettingDescriptorV1::Integer { .. }) => {
                QuerySettingValueV1::Integer {
                    key: descriptor.key().into(),
                    value: i64::from(effective.target_partitions),
                }
            }
            ("queryEngine.batchSize", QuerySettingDescriptorV1::Integer { .. }) => {
                QuerySettingValueV1::Integer {
                    key: descriptor.key().into(),
                    value: i64::from(effective.batch_size),
                }
            }
            // A plugin's own switch: the stored value, else its declared default.
            (key, QuerySettingDescriptorV1::Boolean { default, .. })
                if key
                    .strip_prefix("queryEngine.")
                    .is_some_and(plugin_setting_key) =>
            {
                QuerySettingValueV1::Boolean {
                    key: key.into(),
                    value: effective
                        .plugin_settings
                        .get(&key["queryEngine.".len()..])
                        .copied()
                        .unwrap_or(*default),
                }
            }
            _ => return Err("queryEngineSettingsProfileUnsupported".into()),
        };
        values.push(value);
    }
    let snapshot = QuerySettingsSnapshotV1 {
        schema: declaration.settings_schema.clone(),
        values,
    };
    validate_query_settings_v1(declaration, &snapshot)
        .map_err(|_| "queryEngineSettingsInvalid".to_owned())?;
    Ok(snapshot)
}

#[tauri::command]
async fn cancel_format_job<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatJobIdRequest,
) -> Result<FormatJobReceipt, String> {
    let workbench = state.workbench(window.label())?;
    let diagnostic_started = crate::plugin_performance::started();
    let diagnostic_job_id = request.job_id.clone();
    let disposition =
        tauri::async_runtime::spawn_blocking(move || workbench.cancel_job(&request.job_id))
            .await
            .map_err(|_| "formatPluginCancelFailed".to_owned())?
            .map_err(command_error)?;
    crate::plugin_performance::observe(
        diagnostic_started,
        window.label(),
        PluginPerformanceOperation::Job,
        PluginPerformanceStage::NativeCancel,
        Some(&diagnostic_job_id),
        None,
        PluginPerformanceOutcome::Observed,
    );
    Ok(FormatJobReceipt {
        disposition: disposition.into(),
        attachment: None,
        published_generation: None,
    })
}

/// A private JSON result must be UTF-8 JSON before the WebView parses it.
fn is_json(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .ok()
        .is_some_and(|text| serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok())
}

/// One framed evidence chunk: the chunk envelope, then the chunk's raw
/// bytes, which follow no record or UTF-8 boundary (ADR-0181).
fn framed_evidence_chunk(chunk: HostEvidenceChunk) -> Result<Vec<u8>, String> {
    let envelope = FormatJobEvidenceChunkEnvelope {
        worker_job_id: chunk.worker_job_id,
        payload_kind: FormatPayloadKind::Binary,
        payload_bytes: chunk.bytes.len() as u64,
        ordinal: chunk.ordinal,
        offset: chunk.offset,
        final_chunk: chunk.final_chunk,
    };
    encode_framed_response(&envelope, &chunk.bytes)
        .map_err(|_| "formatPluginPrivateResponseInvalid".to_owned())
}

/// The framed claimable result of one terminal Job: `[u32 BE envelope
/// length][JSON envelope][private payload]`, returned as raw bytes the
/// WebView receives as one `ArrayBuffer`. A JSON payload stays UTF-8 text
/// and a binary payload stays the Worker's tabular frame; neither is
/// re-encoded. The Results object may be fetched again while the result is
/// retained. With `evidenceChunk`, the reply is instead that chunk of the
/// Query Run's evidence segment, framed with its chunk envelope: fetched
/// after the result, once each and in order, always `binary`. A chunk that
/// cannot be delivered discards nothing, so the Results stay claimable.
#[tauri::command]
async fn fetch_format_job_result<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatJobResultRequest,
) -> Result<tauri::ipc::Response, String> {
    let workbench = state.workbench(window.label())?;
    let diagnostic_started = crate::plugin_performance::started();
    let diagnostic_job_id = request.job_id.clone();
    if let Some(ordinal) = request.evidence_chunk {
        if request.payload_kind != FormatPayloadKind::Binary {
            return Err("formatPluginResultRequestInvalid".to_owned());
        }
        let frame = tauri::async_runtime::spawn_blocking(move || {
            workbench
                .fetch_evidence_chunk(&request.job_id, ordinal)
                .map_err(command_error)?
                .ok_or_else(|| "formatPluginResultUnavailable".to_owned())
                .and_then(framed_evidence_chunk)
        })
        .await
        .map_err(|_| "formatPluginFetchFailed".to_owned())?;
        crate::plugin_performance::observe(
            diagnostic_started,
            window.label(),
            PluginPerformanceOperation::Job,
            PluginPerformanceStage::NativeFetch,
            Some(&diagnostic_job_id),
            frame.as_ref().ok().map(|frame| frame.len() as u64),
            if frame.is_ok() {
                PluginPerformanceOutcome::Observed
            } else {
                PluginPerformanceOutcome::Failed
            },
        );
        return frame.map(tauri::ipc::Response::new);
    }
    let frame = tauri::async_runtime::spawn_blocking(move || {
        let result = workbench
            .fetch_result(&request.job_id)
            .map_err(command_error)?
            .ok_or_else(|| "formatPluginResultUnavailable".to_owned())?;
        let invalid = |code: &str| {
            // The result may have expired since fetch. Discard is best
            // effort; neither absence nor expiry licenses another ID.
            let _ = workbench.discard_result(&request.job_id, result.reference.clone());
            code.to_owned()
        };
        let worker_job_id = fetched_worker_job_id(&result.reference).map_err(invalid)?;
        if request.payload_kind == FormatPayloadKind::Json && !is_json(&result.private_result) {
            return Err(invalid("formatPluginPrivateResponseInvalid"));
        }
        let envelope = FormatJobResultEnvelope {
            worker_job_id,
            payload_kind: request.payload_kind,
            payload_bytes: result.private_result.len() as u64,
            publishes_session: result.reference.published_session.is_some(),
            query_run: result.query_run.clone(),
            generation_result: result.generation_result.clone(),
        };
        encode_framed_response(&envelope, &result.private_result)
            .map_err(|_| invalid("formatPluginPrivateResponseInvalid"))
    })
    .await
    .map_err(|_| "formatPluginFetchFailed".to_owned())?;
    crate::plugin_performance::observe(
        diagnostic_started,
        window.label(),
        PluginPerformanceOperation::Job,
        PluginPerformanceStage::NativeFetch,
        Some(&diagnostic_job_id),
        frame.as_ref().ok().map(|frame| frame.len() as u64),
        if frame.is_ok() {
            PluginPerformanceOutcome::Observed
        } else {
            PluginPerformanceOutcome::Failed
        },
    );
    frame.map(tauri::ipc::Response::new)
}

#[tauri::command]
async fn acknowledge_format_job_result<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatJobIdRequest,
) -> Result<FormatJobReceipt, String> {
    change_format_job_result(window, state, request, true).await
}

#[tauri::command]
async fn discard_format_job_result<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatJobIdRequest,
) -> Result<FormatJobReceipt, String> {
    change_format_job_result(window, state, request, false).await
}

async fn change_format_job_result<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: FormatJobIdRequest,
    acknowledge: bool,
) -> Result<FormatJobReceipt, String> {
    let workbench = state.workbench(window.label())?;
    let receipt = tauri::async_runtime::spawn_blocking(move || {
        let worker = workbench.job_worker(&request.job_id);
        let receipt = workbench
            .settle_job_result(&request.job_id, acknowledge)
            .map_err(command_error)?;
        // The Window forgets what this settlement, or an expiry, settled.
        if let Some(worker) = worker {
            crate::job_events::forget_settled(&workbench, &worker);
        }
        Ok::<_, String>(receipt)
    })
    .await
    .map_err(|_| "formatPluginReceiptFailed".to_owned())??;
    Ok(FormatJobReceipt {
        disposition: receipt.disposition.into(),
        attachment: receipt.attachment,
        published_generation: receipt.published_generation,
    })
}

/// One retained projection, framed like a Job result: its envelope, then the
/// plugin's private JSON as raw UTF-8 bytes.
#[tauri::command]
async fn project_retained_format_evidence<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: RetainedProjectionRequest,
) -> Result<tauri::ipc::Response, String> {
    let workbench = state.workbench(window.label())?;
    let private_payload = private_payload(&request.private_payload)?;
    let projected = tauri::async_runtime::spawn_blocking(move || {
        workbench.project_retained(
            &request.operation_key,
            &request.session_handle,
            private_payload,
        )
    })
    .await
    .map_err(|_| "formatPluginProjectionFailed".to_owned())?
    .map_err(command_error)?
    .into_bytes();
    if !is_json(&projected) {
        return Err("formatPluginPrivateResponseInvalid".to_owned());
    }
    let envelope = RetainedProjectionEnvelope {
        payload_kind: FormatPayloadKind::Json,
        payload_bytes: projected.len() as u64,
    };
    encode_framed_response(&envelope, &projected)
        .map(tauri::ipc::Response::new)
        .map_err(|_| "formatPluginPrivateResponseInvalid".to_owned())
}

#[tauri::command]
async fn close_format_session<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    session_handle: String,
) -> Result<bool, String> {
    let workbench = state.workbench(window.label())?;
    tauri::async_runtime::spawn_blocking(move || {
        workbench.release_session_reference(&session_handle, SessionReferenceKind::File)
    })
    .await
    .map_err(|_| "formatPluginSessionCloseFailed".to_owned())?
    .map_err(command_error)
}

#[tauri::command]
async fn pick_local_workspace_root<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
) -> Result<PickWorkspaceRootResponse, String> {
    let app = window.app_handle().clone();
    let parent = window.clone();
    let selected = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_parent(&parent)
            .set_title(native_shell_copy::OPEN_WORKSPACE_ROOT)
            .blocking_pick_folder()
    })
    .await
    .map_err(|_| "workspacePickerFailed".to_owned())?;
    let Some(path) = selected else {
        return Ok(PickWorkspaceRootResponse::Canceled);
    };
    let path = path
        .into_path()
        .map_err(|_| "workspacePickerNonLocal".to_owned())?;
    let state = state.inner().clone();
    let format_plugins = format_plugins.inner().clone();
    let app = window.app_handle().clone();
    let window_id = window.label().to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        state.bind_local_workspace(&app, &window_id, path, &format_plugins)
    })
    .await
    .map_err(|_| "workspacePickerFailed".to_owned())?
}

#[tauri::command]
async fn pick_generation_directory<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
) -> Result<PickGenerationDirectoryResponse, String> {
    let app = window.app_handle().clone();
    let parent = window.clone();
    let selected = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_parent(&parent)
            .set_title("Select Generation Output Folder")
            .blocking_pick_folder()
    })
    .await
    .map_err(|_| "generationPickerFailed".to_owned())?;
    let Some(path) = selected else {
        return Ok(PickGenerationDirectoryResponse::Canceled);
    };
    let path = path
        .into_path()
        .map_err(|_| "generationPickerNonLocal".to_owned())?;
    let workbench = state.workbench(window.label())?;
    let directory =
        tauri::async_runtime::spawn_blocking(move || workbench.select_generation_directory(path))
            .await
            .map_err(|_| "generationPickerFailed".to_owned())?
            .map_err(command_error)?;
    Ok(PickGenerationDirectoryResponse::Selected { directory })
}

#[tauri::command]
fn accept_published_generation_output<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    request: PublishedGenerationOutputRequest,
) -> Result<String, String> {
    let workbench = state.source_workbench(&window)?;
    let guard =
        crate::local_source_picker::PickerGuard::reserve(&workbench, &request.open_request_id)?;
    guard.accept_source(|| {
        let selected = format_plugins
            .select_operation(&request.operation_key, request.worker_group_id.as_deref())?;
        workbench
            .accept_published_output_source_qualified(
                &selected,
                &request.open_request_id,
                &request.output_reference,
            )
            .map_err(command_error)
    })
}

#[tauri::command]
async fn reveal_published_generation<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: PublishedGenerationDirectoryRequest,
) -> Result<(), String> {
    let workbench = state.workbench(window.label())?;
    let path = tauri::async_runtime::spawn_blocking(move || {
        workbench.resolve_published_generation_directory(&request.generation_id)
    })
    .await
    .map_err(|_| "generationRevealFailed".to_owned())?
    .map_err(command_error)?;
    tauri::async_runtime::spawn_blocking(move || {
        let status = std::process::Command::new("/usr/bin/open")
            .arg("-R")
            .arg(path)
            .status()
            .map_err(|_| "generationRevealFailed".to_owned())?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| "generationRevealFailed".to_owned())
    })
    .await
    .map_err(|_| "generationRevealFailed".to_owned())?
}

#[tauri::command]
fn get_window_workspace_root<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
) -> Result<Option<WorkspaceRootSummary>, String> {
    state
        .source_workbench(&window)?
        .workspace()
        .current()
        .map_err(command_error)
}

#[tauri::command]
fn storage_browser_enabled() -> prisena_core::host_api::StorageBrowserModeResponse {
    prisena_core::host_api::StorageBrowserModeResponse(
        prisena_core::workspace_browser::application::enabled(),
    )
}

#[tauri::command]
fn storage_browser_opt_in_enabled() -> prisena_core::host_api::StorageBrowserModeResponse {
    prisena_core::host_api::StorageBrowserModeResponse(
        prisena_core::workspace_browser::application::opt_in_enabled(),
    )
}

fn browser_unavailable(code: BrowserErrorCode) -> BrowserCommandRefusal {
    prisena_core::workspace_browser::application::unavailable(code)
}

fn browser_refusal(
    payload: &serde_json::Value,
    refusal: BrowserCommandRefusal,
) -> BrowserCommandReceipt {
    BrowserCommandReceipt::for_request(
        payload
            .get("requestSequence")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
        BrowserReceiptOutcome::Refused { refusal },
    )
}

impl prisena_core::workspace_browser::application::BrowserMountAccess
    for connection_runtime::ApplicationRegistryState
{
    async fn hdfs_mount_scope(
        &self,
        mount: &str,
        revision: &str,
        account: &prisena_core::hdfs_account::RootAccount,
    ) -> Result<
        prisena_core::connection_registry::hdfs_access::HdfsMountScope,
        prisena_core::connection_registry::hdfs_access::HdfsAccessFailure,
    > {
        connection_runtime::ApplicationRegistryState::hdfs_mount_scope(
            self, mount, revision, account,
        )
        .await
    }
    async fn hdfs_discovery_runtime(
        &self,
    ) -> Result<
        prisena_core::connection_registry::HdfsDiscoveryRuntime,
        prisena_core::connection_registry::hdfs_access::HdfsAccessFailure,
    > {
        self.hdfs_browser_runtime().await
    }
    async fn hdfs_discovery_budget(
        &self,
        connection: &str,
        revision: &str,
        binding: &str,
        account: &prisena_core::hdfs_account::RootAccount,
    ) -> Result<
        prisena_core::connection_registry::hdfs_access::HdfsDiscoveryBudget,
        prisena_core::connection_registry::hdfs_access::HdfsAccessFailure,
    > {
        self.hdfs_browser_budget(connection, revision, binding, account)
            .await
    }
    fn begin_hdfs_discovery(
        &self,
        request: prisena_core::connection_registry::hdfs_access::HdfsDiscoveryRequest,
    ) -> Result<
        prisena_core::connection_registry::hdfs_access::HdfsDiscoveryBegin,
        prisena_core::connection_registry::hdfs_access::HdfsAccessFailure,
    > {
        self.begin_hdfs_browser_discovery(request)
    }
    async fn reacquire(
        &self,
        intent: prisena_core::connection_registry::SessionAccessIntent,
    ) -> Result<
        prisena_core::connection_registry::AccessLease,
        prisena_core::connection_registry::ConnectionAuthorityError,
    > {
        self.reacquire_access_lease(intent).await
    }
    async fn configuration(
        &self,
        mount: &str,
    ) -> Result<
        (
            prisena_core::connection_registry::MountedRootProjection,
            prisena_core::connection_registry::ConnectionProjection,
        ),
        BrowserCommandRefusal,
    > {
        self.mounted_root_binding(mount)
            .await
            .map_err(|_| BrowserCommandRefusal::StaleDirectoryBinding)
    }
    async fn acquire(
        &self,
        intent: prisena_core::connection_registry::AccessIntent,
    ) -> Result<
        prisena_core::connection_registry::AccessLease,
        prisena_core::connection_registry::ConnectionAuthorityError,
    > {
        self.acquire_browser_access_lease(intent).await
    }
    async fn acquire_sftp(
        &self,
        request: prisena_core::connection_registry::sftp_access::SftpBindingRequest,
    ) -> Result<
        prisena_core::connection_registry::sftp_access::SftpAcquiredMaterial,
        prisena_core::connection_registry::sftp_access::SftpAcquisitionError,
    > {
        self.acquire_sftp_material(request).await
    }
    async fn sftp_host_keys(
        &self,
    ) -> Option<Arc<prisena_core::sftp_host_key::SftpHostKeyObservations>> {
        connection_runtime::ApplicationRegistryState::sftp_host_keys(self).await
    }
    async fn acquire_ftps(
        &self,
        request: prisena_core::connection_registry::ftps_access::FtpsBindingRequest,
    ) -> Result<
        prisena_core::connection_registry::ftps_access::FtpsAcquiredMaterial,
        prisena_core::connection_registry::ftps_access::FtpsAcquisitionError,
    > {
        self.acquire_ftps_material(request).await
    }
    async fn admit_ftps_first_contact(
        &self,
        request: prisena_core::connection_registry::ftps_access::FtpsBindingRequest,
    ) -> Result<(), prisena_core::connection_registry::ftps_access::FtpsAcquisitionError> {
        self.admit_ftps_first_contact(request).await
    }
    async fn ftps_certificates(
        &self,
    ) -> Option<Arc<prisena_core::ftps_certificate::FtpsCertificateObservations>> {
        connection_runtime::ApplicationRegistryState::ftps_certificates(self).await
    }
}

async fn observe_browser<R: Runtime>(
    window: WebviewWindow<R>,
    state: &SelectedHostState,
    registry: connection_runtime::ApplicationRegistryState,
    payload: serde_json::Value,
    on_event: Option<tauri::ipc::JavaScriptChannelId>,
    kind: BrowserCommandKind,
) -> BrowserCommandReceipt {
    // Instantiate before early refusals/replays so an unused JS callback gets
    // Tauri's terminal marker. Only a newly created lease retains this sender.
    let on_event: Option<tauri::ipc::Channel<BrowserEvent>> =
        on_event.map(|id| id.channel_on(window.as_ref().clone()));
    let payload = &payload;
    let Ok(workbench) = state.source_workbench(&window) else {
        return browser_refusal(payload, BrowserCommandRefusal::OwnerEpochGone);
    };
    let browser = match workbench
        .storage_browser_for_mode(prisena_core::workspace_browser::application::enabled())
    {
        Ok(browser) => browser,
        Err(refusal) => return browser_refusal(payload, refusal),
    };
    let document = browser.document();
    match browser.preflight(&document, kind, payload) {
        Ok(Some(receipt)) => return receipt,
        Err(refusal) => return browser_refusal(payload, refusal),
        Ok(None) => {}
    }
    if payload
        .get("existing")
        .is_none_or(serde_json::Value::is_null)
        && on_event.is_none()
    {
        return browser.command_deferred(
            &document,
            kind,
            payload,
            None,
            Err(BrowserCommandRefusal::InvalidRequest),
        );
    }
    let root = payload
        .get("root")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let preparation = if !prisena_core::workspace_browser::application::enabled() {
        Err(browser_unavailable(BrowserErrorCode::UnsupportedPath))
    } else {
        match browser.reserve_preparation(&document) {
            Err(refusal) => Err(refusal),
            Ok(permit) => {
                let stop = permit.stop_handle();
                let version = browser.preparation_version();
                let deadline = browser.acquisition_timeout();
                let source_browser = browser.clone();
                let source_document = document.clone();
                let prepare = tauri::async_runtime::spawn(async move {
                    source_browser
                        .prepare_source(
                            workbench,
                            source_document,
                            root,
                            matches!(kind, BrowserCommandKind::Gesture),
                            &registry,
                            &permit,
                        )
                        .await
                });
                // Dropping this JoinHandle detaches; the task retains its original
                // source owners until completion and rechecks document/root publication.
                match tokio::time::timeout(deadline, prepare).await {
                    Ok(Ok(result)) => result,
                    Ok(Err(_)) => Err(browser_unavailable(BrowserErrorCode::UnknownCause)),
                    Err(_) => {
                        stop.stop();
                        browser.cancel_preparation(&document, version);
                        Err(browser_unavailable(BrowserErrorCode::OperationExpired))
                    }
                }
            }
        }
    };
    let sink = on_event
        .map(|channel| Arc::new(move |event| channel.send(event).is_ok()) as BrowserEventSink);
    let receipt = browser.command_deferred(&document, kind, payload, sink, preparation);
    browser.start();
    receipt
}

#[tauri::command]
async fn storage_browser_observe<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    registry: State<'_, connection_runtime::ApplicationRegistryState>,
    request: serde_json::Value,
    on_event: Option<tauri::ipc::JavaScriptChannelId>,
) -> Result<BrowserCommandReceipt, String> {
    Ok(observe_browser(
        window,
        &state,
        registry.inner().clone(),
        request,
        on_event,
        BrowserCommandKind::Observe,
    )
    .await)
}

#[tauri::command]
async fn storage_browser_gesture<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    registry: State<'_, connection_runtime::ApplicationRegistryState>,
    request: serde_json::Value,
    on_event: Option<tauri::ipc::JavaScriptChannelId>,
) -> Result<BrowserCommandReceipt, String> {
    Ok(observe_browser(
        window,
        &state,
        registry.inner().clone(),
        request,
        on_event,
        BrowserCommandKind::Gesture,
    )
    .await)
}

fn browser_control<R: Runtime>(
    window: WebviewWindow<R>,
    state: &SelectedHostState,
    request: tauri::ipc::Request<'_>,
    kind: BrowserCommandKind,
) -> BrowserCommandReceipt {
    let tauri::ipc::InvokeBody::Json(body) = request.body() else {
        return browser_refusal(
            &serde_json::Value::Null,
            BrowserCommandRefusal::InvalidRequest,
        );
    };
    let payload = body.get("request").unwrap_or(&serde_json::Value::Null);
    if !prisena_core::workspace_browser::application::enabled() {
        return browser_refusal(
            payload,
            browser_unavailable(BrowserErrorCode::UnsupportedPath),
        );
    }
    match state
        .source_workbench(&window)
        .ok()
        .and_then(|workbench| workbench.existing_storage_browser())
    {
        Some(browser) => browser.command(&browser.document(), kind, payload, None, Ok(())),
        None => browser_refusal(payload, BrowserCommandRefusal::OwnerEpochGone),
    }
}

#[tauri::command(async)]
fn storage_browser_receipt_received<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    view: prisena_core::workspace_browser::wire::BrowserViewRef,
) -> bool {
    if !prisena_core::workspace_browser::application::enabled() {
        return false;
    }
    let Ok(workbench) = state.source_workbench(&window) else {
        return false;
    };
    let Some(browser) = workbench.existing_storage_browser() else {
        return false;
    };
    browser.confirm_receipt(&browser.document(), &view).is_ok()
}

#[tauri::command(async)]
fn storage_browser_advance<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: tauri::ipc::Request<'_>,
) -> BrowserCommandReceipt {
    browser_control(window, &state, request, BrowserCommandKind::Advance)
}
#[tauri::command(async)]
fn storage_browser_release<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: tauri::ipc::Request<'_>,
) -> BrowserCommandReceipt {
    browser_control(window, &state, request, BrowserCommandKind::Release)
}
#[tauri::command(async)]
fn storage_browser_ack<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: tauri::ipc::Request<'_>,
) -> BrowserCommandReceipt {
    browser_control(window, &state, request, BrowserCommandKind::Ack)
}
#[tauri::command(async)]
fn storage_browser_reset<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: tauri::ipc::Request<'_>,
) -> BrowserCommandReceipt {
    browser_control(window, &state, request, BrowserCommandKind::Reset)
}

/// Listing and recognition may perform bounded remote requests for an
/// object-store Root, so both run off the async runtime's worker threads.
#[tauri::command]
async fn list_workspace_entries<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    root_id: String,
    parent_entry_id: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
) -> Result<WorkspaceEntryPage, String> {
    if prisena_core::workspace_browser::application::enabled() {
        return Err("legacyStorageBrowserDisabled".into());
    }
    let workbench = state.source_workbench(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        workbench
            .workspace()
            .list(
                &root_id,
                parent_entry_id.as_deref(),
                cursor.as_deref(),
                limit,
            )
            .map_err(command_error)
    })
    .await
    .map_err(|_| "workspaceListingFailed".to_owned())?
}

#[tauri::command]
async fn recognize_workspace_entries<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    root_id: String,
    generation: u64,
    limit: Option<usize>,
) -> Result<WorkspaceEntryRecognitionBatch, String> {
    if prisena_core::workspace_browser::application::enabled() {
        return Err("legacyStorageBrowserDisabled".into());
    }
    let workbench = state.source_workbench(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        workbench
            .workspace()
            .recognize(&root_id, generation, limit)
            .map_err(command_error)
    })
    .await
    .map_err(|_| "workspaceRecognitionFailed".to_owned())?
}

#[tauri::command]
async fn remove_workspace_root<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    root_id: String,
) -> Result<bool, String> {
    let state = state.inner().clone();
    let window_id = window.label().to_owned();
    tauri::async_runtime::spawn_blocking(move || state.release_workspace(&window_id, &root_id))
        .await
        .map_err(|_| {
            command_error(SelectedHostError::new(
                prisena_core::SelectedHostErrorCode::WorkerFailure,
                "workspace-root",
            ))
        })?
}

#[tauri::command(async)]
fn describe_browser_selection<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    selection: prisena_core::workspace_browser::wire::BrowserOpenSelection,
) -> Result<prisena_core::host_api::BrowserOpenTarget, String> {
    if !prisena_core::workspace_browser::application::enabled() {
        return Err("storageBrowserOpenUnavailable".into());
    }
    let workbench = state.source_workbench(&window)?;
    let browser = workbench
        .existing_storage_browser()
        .ok_or_else(|| "storageBrowserUnavailable".to_owned())?;
    let (root, entry) = browser
        .selected_entry(&browser.document(), &selection)
        .map_err(|error| {
            prisena_core::workspace_browser::application::open_refusal_code(&error).to_owned()
        })?;
    Ok(prisena_core::host_api::BrowserOpenTarget { root, entry })
}

#[tauri::command]
async fn accept_browser_entry_source<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    registry: State<'_, connection_runtime::ApplicationRegistryState>,
    request: prisena_core::host_api::BrowserSourceRequest,
) -> Result<prisena_core::SourceAcceptance, String> {
    request
        .validate()
        .map_err(|_| "storageBrowserInvalidRequest".to_owned())?;
    if !state.browser_enabled() {
        return Err("storageBrowserOpenUnavailable".into());
    }
    let workbench = state.source_workbench(&window)?;
    let guard =
        crate::local_source_picker::PickerGuard::reserve(&workbench, &request.open_request_id)?;
    let selected = format_plugins
        .select_operation(&request.operation_key, request.worker_group_id.as_deref())?;
    let browser = workbench
        .existing_storage_browser()
        .ok_or_else(|| "storageBrowserUnavailable".to_owned())?;
    let source = browser
        .prepare_open(&browser.document(), &request.selection)
        .map_err(|error| {
            prisena_core::workspace_browser::application::open_refusal_code(&error).to_owned()
        })?;
    source
        .validate_copy_consent(request.copy)
        .map_err(|_| "storageBrowserInvalidRequest".to_owned())?;
    if source.is_captured_copy() {
        format_plugins.validate_captured_copy_source(&selected)?;
        let prepared = workbench
            .prepare_browser_copy_source_qualified(
                &selected,
                &request.open_request_id,
                source,
                request.copy,
                registry.inner(),
                registry.captured_copy_binding_probe(),
            )
            .await
            .map_err(command_error)?;
        return guard.accept_source(|| {
            workbench
                .accept_browser_copy_source(prepared)
                .map_err(command_error)
        });
    }
    let remote = if let Some(intent) = source.remote_intent() {
        Some(registry.bind_worker_session_source(intent).await?)
    } else {
        format_plugins.validate_local_source_shape(
            &selected,
            if source.is_directory() {
                prisena_format_plugin_host::contract::InspectionTargetShapeV1::Directory
            } else {
                prisena_format_plugin_host::contract::InspectionTargetShapeV1::File
            },
        )?;
        None
    };
    tauri::async_runtime::spawn_blocking(move || {
        guard.accept_source(|| {
            workbench
                .accept_browser_source_qualified(
                    &selected,
                    &request.open_request_id,
                    source,
                    remote,
                )
                .map(|reference| {
                    prisena_core::SourceAcceptance::direct(
                        reference,
                        request.open_request_id.clone(),
                    )
                })
                .map_err(command_error)
        })
    })
    .await
    .map_err(|_| "formatPluginSourceAcceptanceFailed".to_owned())?
}

#[tauri::command]
async fn accept_workspace_entry_source<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    registry: State<'_, connection_runtime::ApplicationRegistryState>,
    request: WorkspaceSourceRequest,
) -> Result<String, String> {
    let workbench = state.source_workbench(&window)?;
    let guard =
        crate::local_source_picker::PickerGuard::reserve(&workbench, &request.open_request_id)?;
    if guard.canceled()? {
        return Err("localSourceAcceptanceCanceled".into());
    }
    let selected = format_plugins
        .select_operation(&request.operation_key, request.worker_group_id.as_deref())?;
    let root_id = match &request.selection {
        WorkspaceSourceSelection::StandaloneFile { root_id, .. }
        | WorkspaceSourceSelection::TableRoot { root_id, .. }
        | WorkspaceSourceSelection::TableRootWithMetadata { root_id, .. } => root_id.clone(),
    };
    // An object-store Root's entries are opened under the Session Source
    // Authority of its Mount; the Worker resolves the credential itself when
    // the Job runs (ADR-0140).
    let remote_authority = match workbench
        .workspace()
        .remote_root(&root_id)
        .map_err(command_error)?
    {
        Some(facts) => Some(
            registry
                .bind_worker_session_source(prisena_core::connection_registry::AccessIntent {
                    connection_id: facts.connection_id,
                    connection_revision: facts.connection_revision,
                    target: prisena_core::connection_registry::RegistryDerivedTarget::MountedRoot {
                        mount_id: facts.mount_id,
                    },
                })
                .await?,
        ),
        None => {
            crate::local_source_picker::validate_workspace_source_shape(
                &request.selection,
                |shape| format_plugins.validate_local_source_shape(&selected, shape),
            )?;
            None
        }
    };
    tauri::async_runtime::spawn_blocking(move || {
        guard.accept_source(|| {
            workbench
                .accept_workspace_source_qualified(
                    &selected,
                    &request.open_request_id,
                    request.selection,
                    remote_authority,
                )
                .map_err(command_error)
        })
    })
    .await
    .map_err(|_| "formatPluginSourceAcceptanceFailed".to_owned())?
}

/// Resolve the plugin for new independent work on `format_id` once, before any
/// picker, startup or queue wait: the Settings choice when it names a described
/// plugin of that format, otherwise the format's described plugin with the
/// lowest `open.order`. The frontend retains this immutable request choice and
/// all later source / Job commands independently validate its qualified
/// provider. This conveys no source authority and never launches a process.
#[tauri::command]
async fn resolve_new_plugin_operation(
    registry: State<'_, connection_runtime::ApplicationRegistryState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    format_id: String,
    kind: NewPluginOperationKind,
) -> Result<NewPluginOperationSelection, String> {
    let defaults = registry.plugin_defaults().await?;
    let plugin_id = format_plugins.default_plugin(&format_id, &defaults)?;
    let function_id = match kind {
        NewPluginOperationKind::Open => format!("{format_id}.open"),
        NewPluginOperationKind::Generate => format!("{format_id}.generate"),
    };
    let selected = format_plugins.select_plugin_function(&plugin_id, &function_id)?;
    Ok(NewPluginOperationSelection {
        plugin_id,
        worker_group_id: selected.worker_group_id().into(),
        function_id: selected.function_id().into(),
        operation_key: selected.operation_key().into(),
    })
}

#[tauri::command]
async fn pick_local_open_source<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    request: LocalOpenSourceRequest,
) -> Result<LocalOpenSourceResponse, String> {
    if !valid_wire_id(&request.open_request_id, 96) {
        return Err(r#"{"code":"invalidIdentity","subject":"open-request"}"#.to_owned());
    }
    let app = window.app_handle().clone();
    let presenting = {
        let directory = app.state::<editor_windows::EditorWindowDirectory>();
        editor_windows::presenting_window_label(
            window.label(),
            request.presenting_window.as_deref(),
            |label| directory.editor_window_owner(label),
        )
    };
    let parent = presenting
        .and_then(|label| app.get_webview_window(&label))
        .unwrap_or_else(|| window.clone());
    crate::local_source_picker::pick(
        app,
        parent,
        state.source_workbench(&window)?,
        format_plugins.inner().clone(),
        request,
    )
    .await
}

#[tauri::command]
async fn cancel_local_open_source<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    request: prisena_core::host_api::LocalOpenSourceCancelRequest,
) -> Result<prisena_core::host_api::LocalOpenSourceCancelResponse, String> {
    if !valid_wire_id(&request.open_request_id, 96) {
        return Err("invalidOpenRequest".into());
    }
    let workbench = state.source_workbench(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        crate::local_source_picker::cancel(&workbench, &request.open_request_id)
    })
    .await
    .map_err(|_| "localPickerCancellationFailed".to_owned())?
    .map(prisena_core::host_api::LocalOpenSourceCancelResponse)
}

#[tauri::command]
fn read_session_presentation<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    session_handle: String,
) -> Result<SessionPresentationResponse, String> {
    let workbench = state.workbench(window.label())?;
    let record = workbench
        .session_presentation(&session_handle)
        .map_err(command_error)?;
    Ok(SessionPresentationResponse {
        state: record.state,
        worker: record.attachment.worker,
        source_reference: record.attachment.source_reference,
        source_access: record.attachment.source_access,
        file_references: record.file_references,
        run_references: record.run_references,
    })
}

/// Install one attached Session's source under a new Opening: the Session's
/// own Open operation for Open Latest Revision, or a file-format Open
/// operation that reads one member of the table source. Returns the new
/// source reference.
#[tauri::command]
async fn reopen_session_source<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    request: SessionSourceReopenRequest,
) -> Result<prisena_core::SourceAcceptance, String> {
    if !valid_wire_id(&request.open_request_id, 96) {
        return Err(r#"{"code":"invalidIdentity","subject":"open-request"}"#.to_owned());
    }
    let workbench = state.source_workbench(&window)?;
    let guard =
        crate::local_source_picker::PickerGuard::reserve(&workbench, &request.open_request_id)?;
    let captured = matches!(
        workbench
            .session_source_access(&request.session_handle)
            .map_err(command_error)?,
        prisena_core::HostSessionSourceAccess::CapturedCopy { .. }
    );
    let selected = if captured {
        let (provider, operation) = workbench
            .session_open_operation(&request.session_handle)
            .map_err(command_error)?;
        if request.operation_key.is_none() && request.worker_group_id.is_some() {
            return Err("formatPluginProviderSelectionMismatch".into());
        }
        let selected = format_plugins.select_operation(
            request.operation_key.as_deref().unwrap_or(&operation),
            request.worker_group_id.as_deref().or(Some(&provider)),
        )?;
        format_plugins.validate_captured_copy_source(&selected)?;
        Some(selected)
    } else {
        // Preserve the existing direct-source default reopen path. Only an
        // explicit operation selection asks the current capability directory.
        request
            .operation_key
            .as_deref()
            .map(|operation| {
                format_plugins.select_operation(operation, request.worker_group_id.as_deref())
            })
            .transpose()?
    };
    tauri::async_runtime::spawn_blocking(move || {
        guard.accept_source(|| {
            match selected.as_ref() {
                Some(selected) => workbench.reopen_session_source_qualified(
                    &request.session_handle,
                    &request.open_request_id,
                    selected,
                ),
                None if request.worker_group_id.is_none() => workbench.reopen_session_source(
                    &request.session_handle,
                    &request.open_request_id,
                    None,
                ),
                None => return Err("formatPluginProviderSelectionMismatch".into()),
            }
            .map_err(command_error)
        })
    })
    .await
    .map_err(|_| "formatPluginSourceAcceptanceFailed".to_owned())?
}

pub(crate) fn command_error(error: SelectedHostError) -> String {
    serde_json::to_string(&error).unwrap_or_else(|_| "selectedHostFailure".into())
}

fn build_workbench_window<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
) -> tauri::Result<WebviewWindow<R>> {
    let window =
        editor_windows::owner_window_builder(app, label, native_shell_copy::HOST_TITLE).build()?;
    editor_windows::prepare_owner_window(&window)?;
    Ok(window)
}

fn file_menu_items(opens_files: bool) -> Vec<(&'static str, &'static str, &'static str)> {
    let mut items = vec![(
        NEW_WINDOW_MENU_ID,
        native_shell_copy::NEW_WINDOW,
        "CmdOrCtrl+Shift+N",
    )];
    if opens_files {
        items.push((
            OPEN_FILE_MENU_ID,
            native_shell_copy::OPEN_FILE,
            "CmdOrCtrl+O",
        ));
    }
    items.extend([
        (
            OPEN_FOLDER_MENU_ID,
            native_shell_copy::OPEN_FOLDER,
            "CmdOrCtrl+Shift+O",
        ),
        (
            OPEN_SETTINGS_MENU_ID,
            native_shell_copy::SETTINGS,
            "CmdOrCtrl+,",
        ),
    ]);
    items
}

fn application_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let opens_files = app
        .state::<format_plugin_runtime::FormatPluginRuntime>()
        .opens_file_targets();
    let menu = Menu::default(app)?;
    let file = menu.items()?.into_iter().find_map(|item| match item {
        MenuItemKind::Submenu(menu)
            if menu.text().ok().as_deref() == Some(native_shell_copy::FILE) =>
        {
            Some(menu)
        }
        _ => None,
    });
    let file = match file {
        Some(file) => file,
        None => {
            let file = Submenu::new(app, native_shell_copy::FILE, true)?;
            menu.insert(&file, usize::from(cfg!(target_os = "macos")))?;
            file
        }
    };
    let items = file_menu_items(opens_files)
        .into_iter()
        .map(|(id, text, accelerator)| MenuItem::with_id(app, id, text, true, Some(accelerator)))
        .collect::<tauri::Result<Vec<_>>>()?;
    let separator = PredefinedMenuItem::separator(app)?;
    let mut children = items
        .iter()
        .map(|item| item as &dyn IsMenuItem<R>)
        .collect::<Vec<_>>();
    children.push(&separator);
    file.prepend_items(&children)?;
    // The Query menu stands where macOS puts an application's own menus,
    // before the Window menu (#658).
    let query = crate::query_menu::query_submenu(app)?;
    let window_menu = menu
        .items()?
        .iter()
        .position(|item| item.id() == tauri::menu::WINDOW_SUBMENU_ID);
    match window_menu {
        Some(position) => menu.insert(&query, position)?,
        None => menu.append(&query)?,
    }
    let help = menu.items()?.into_iter().find_map(|item| match item {
        MenuItemKind::Submenu(m) if m.text().ok().as_deref() == Some(native_shell_copy::HELP) => {
            Some(m)
        }
        _ => None,
    });
    let help = match help {
        Some(h) => h,
        None => {
            let h = Submenu::new(app, native_shell_copy::HELP, true)?;
            menu.append(&h)?;
            h
        }
    };
    let performance = Submenu::new(app, native_shell_copy::PERFORMANCE, true)?;
    for (id, text) in [
        ("performance-record", native_shell_copy::PERFORMANCE_RECORD),
        (
            "performance-record-extended",
            native_shell_copy::PERFORMANCE_RECORD_JOBS,
        ),
        ("performance-stop", native_shell_copy::PERFORMANCE_STOP),
        ("performance-watch", native_shell_copy::PERFORMANCE_WATCH),
        (
            "performance-save-watch",
            native_shell_copy::PERFORMANCE_SAVE_WATCH,
        ),
    ] {
        performance.append(&MenuItem::with_id(app, id, text, true, None::<&str>)?)?;
    }
    help.append(&performance)?;
    Ok(menu)
}

fn dispatch_menu<R: Runtime>(app: &AppHandle<R>, id: &str) {
    let performance = match id {
        "performance-record" => Some(
            prisena_core::performance_capture::PerformanceCaptureControlRequestV1::Record {
                extend_until_jobs_settle: false,
            },
        ),
        "performance-record-extended" => Some(
            prisena_core::performance_capture::PerformanceCaptureControlRequestV1::Record {
                extend_until_jobs_settle: true,
            },
        ),
        "performance-stop" => {
            Some(prisena_core::performance_capture::PerformanceCaptureControlRequestV1::Stop)
        }
        "performance-watch" => {
            Some(prisena_core::performance_capture::PerformanceCaptureControlRequestV1::Watch)
        }
        "performance-save-watch" => Some(
            prisena_core::performance_capture::PerformanceCaptureControlRequestV1::SaveWatch {
                capture_generation: 0,
            },
        ),
        _ => None,
    };
    if let Some(request) = performance {
        crate::performance_capture::dispatch_menu(app, request);
        return;
    }

    if let Some(command) = crate::query_menu::query_menu_command(id) {
        crate::query_menu::dispatch(app, command);
        return;
    }
    if id == NEW_WINDOW_MENU_ID {
        let state = app.state::<SelectedHostState>();
        if let Ok(label) = state.next_window_label()
            && let Ok(window) = build_workbench_window(app, &label)
            && state.workbench(&label).is_err()
        {
            let _ = window.close();
        }
        return;
    }
    let event = match id {
        OPEN_FILE_MENU_ID => OPEN_FILE_EVENT,
        OPEN_FOLDER_MENU_ID => OPEN_FOLDER_EVENT,
        OPEN_SETTINGS_MENU_ID => OPEN_SETTINGS_EVENT,
        _ => return,
    };
    // The focused presentation may be an Editor Window; its Workspace owner
    // holds the action and presents the picker on the window that asked.
    let directory = app.state::<editor_windows::EditorWindowDirectory>();
    if let Some((native_label, owner)) = directory.focused_window_menu_target(app) {
        if let Some(window) = app.get_webview_window(&owner) {
            let payload = (native_label != owner).then_some(NativeMenuEventTarget {
                presenting_window: native_label,
            });
            let _ = window.emit(event, payload);
        }
        return;
    }
    if let Some(window) = app
        .webview_windows()
        .values()
        .find(|window| window.is_focused().unwrap_or(false))
    {
        let _ = window.emit(event, ());
    }
}

/// Every command the WebView may invoke: the Job, Session, Workspace,
/// Settings, Connection, vault and Window facades. A Job's progress and
/// terminal state arrive on its dispatch's Channel, not through a command.
fn application_commands<R: Runtime>() -> Box<tauri::ipc::InvokeHandler<R>> {
    Box::new(tauri::generate_handler![
        crate::performance_capture::performance_capture_state,
        crate::performance_capture::control_performance_capture,
        crate::performance_capture::performance_clock_probe,
        crate::performance_capture::submit_performance_segment,
        crate::performance_capture::preview_performance_capture,
        crate::performance_capture::export_performance_capture,
        crate::native_hover::update_native_hover,
        format_plugin_runtime::read_format_capability_directory,
        format_plugin_runtime::retry_format_capability_entry,
        dispatch_format_operation,
        dispatch_format_generation,
        dispatch_format_query,
        cancel_format_job,
        fetch_format_job_result,
        acknowledge_format_job_result,
        discard_format_job_result,
        project_retained_format_evidence,
        close_format_session,
        accept_workspace_entry_source,
        accept_browser_entry_source,
        describe_browser_selection,
        pick_local_open_source,
        cancel_local_open_source,
        resolve_new_plugin_operation,
        read_session_presentation,
        reopen_session_source,
        pick_local_workspace_root,
        pick_generation_directory,
        accept_published_generation_output,
        reveal_published_generation,
        get_window_workspace_root,
        storage_browser_enabled,
        storage_browser_opt_in_enabled,
        storage_browser_observe,
        storage_browser_gesture,
        storage_browser_advance,
        storage_browser_receipt_received,
        storage_browser_release,
        storage_browser_ack,
        storage_browser_reset,
        list_workspace_entries,
        recognize_workspace_entries,
        remove_workspace_root,
        remote_roots::open_mounted_root,
        connection_runtime::read_application_settings,
        connection_runtime::read_local_plugin_default,
        connection_runtime::read_engine_options,
        connection_runtime::apply_application_settings_mutation,
        connection_runtime::get_connection_registry,
        crate::credential_vault::get_credential_vault,
        crate::credential_vault::manage_credential_vault,
        connection_runtime::recover_connection_registry,
        connection_runtime::apply_connection_mutation,
        connection_runtime::check_connection,
        connection_runtime::confirm_sftp_host_key,
        connection_runtime::clear_sftp_host_key_observation,
        remote_roots::check_sftp_mounted_root,
        connection_runtime::confirm_ftps_certificate,
        connection_runtime::clear_ftps_certificate_observation,
        remote_roots::check_ftps_mounted_root,
        remote_roots::check_hdfs_mounted_root,
        remote_roots::discover_buckets,
        remote_roots::resolve_aws_bucket_region,
        remote_roots::check_mounted_root,
        connection_runtime::revoke_previous_connection_revisions,
        connection_runtime::export_connection_settings,
        connection_runtime::import_connection_settings,
        connection_runtime::reset_application_settings,
        editor_windows::get_workspace_window_geometry,
        editor_windows::present_editor_window,
        editor_windows::focus_workspace_window,
        editor_windows::close_editor_window,
        crate::workbench_state::read_workbench_state,
        crate::workbench_state::remember_workbench_layout,
        crate::workbench_state::remember_presentation_choice,
        crate::query_menu::update_query_menu,
    ])
}

fn shutdown_selected_host(
    host: &SelectedHostState,
    format_plugins: &format_plugin_runtime::FormatPluginRuntime,
) {
    host.shutdown();
    connection_runtime::shutdown_hdfs_checks();
    let _ = format_plugins.shutdown();
}

fn finish_terminal_exit(event: &tauri::RunEvent, shutdown: impl FnOnce()) {
    if matches!(event, tauri::RunEvent::Exit) {
        shutdown();
    }
}

pub fn run() {
    let format_plugins = format_plugin_runtime::FormatPluginRuntime::initialize();
    let format_shutdown = format_plugins.clone();
    let window_plugins = format_plugins.clone();
    let host = SelectedHostState::default();
    let setup_host = host.clone();
    let window_host = host.clone();
    let shutdown_host = host.clone();
    let builder = tauri::Builder::default().plugin(tauri_plugin_dialog::init());
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(crate::webview_frame_policy::init());
    builder
        .manage(format_plugins)
        .manage(host)
        .manage(Arc::clone(crate::performance_capture::recorder()))
        .manage(editor_windows::EditorWindowDirectory::default())
        .manage(crate::query_menu::QueryMenuState::default())
        .manage(remote_roots::BucketCursorRegistry::default())
        .setup(move |app| {
            connection_runtime::install_application_registry(app);
            if prisena_core::workspace_browser::application::enabled() {
                // Settings ownership is installed before touching process files.
                if setup_host.inner.process.initialize_captured_copies().is_err() {
                    eprintln!("captured-copy-initialization-unavailable");
                }
                use tauri::Listener;
                let resume_host = setup_host.clone();
                remote_roots::install_browser_vault_resume(app, move || {
                    resume_host
                        .inner
                        .windows
                        .lock()
                        .map(|windows| windows.workbenches.values().cloned().collect::<Vec<_>>())
                        .unwrap_or_default()
                });
                let app_handle = app.handle().clone();
                let host = setup_host.clone();
                app.listen("prisena://connection-registry/changed", move |_| {
                    // The notification is a hint, never authority. Consult the
                    // actual native registry, outside the windows lock.
                    // Tauri runs this handler synchronously on the emitting
                    // thread: it only copies the Workbench list under the
                    // windows lock and spawns; the SFTP host-key notifier
                    // emits from a spawned task, never a Driver's task.
                    let owners = host
                        .inner
                        .windows
                        .lock()
                        .map(|windows| windows.workbenches.values().cloned().collect::<Vec<_>>())
                        .unwrap_or_default();
                    let registry = app_handle
                        .state::<connection_runtime::ApplicationRegistryState>()
                        .inner()
                        .clone();
                    tauri::async_runtime::spawn(async move {
                        for owner in owners {
                            let capture_owner = owner.clone();
                            let _ = tauri::async_runtime::spawn_blocking(move || capture_owner.reconcile_open_copies()).await;
                            let Some(root) = owner.workspace().current().ok().flatten() else {
                                continue;
                            };
                            let Some(facts) = root.remote else {
                                continue;
                            };
                            match registry.mounted_root_binding(&facts.mount_id).await {
                                // An SFTP or FTPS trust epoch is part of its
                                // Binding (at most one exists per protocol).
                                Ok((mount, connection)) => owner.browser_registry_configuration(
                                    connection.connection_revision,
                                    mount.root,
                                    connection
                                        .host_key_trust
                                        .as_ref()
                                        .map(prisena_core::sftp_settings::SftpHostKeyTrustV1::trust_epoch)
                                        .or_else(|| {
                                            connection.certificate_trust.as_ref().map(
                                                prisena_core::ftps_settings::FtpsCertificateTrustV1::trust_epoch,
                                            )
                                        })
                                        .unwrap_or(0),
                                ),
                                Err(_) => owner.browser_registry_unavailable(&root.root_id),
                            }
                        }
                    });
                });
            }
            crate::workbench_state::install_workbench_state(app);
            crate::performance_capture::install(app.handle().clone());
            let registry = app.state::<connection_runtime::ApplicationRegistryState>();
            let _ = tauri::async_runtime::block_on(registry.reconcile_credential_cleanup());
            if let Ok((revision, settings)) =
                tauri::async_runtime::block_on(registry.worker_job_policy())
            {
                tauri::async_runtime::block_on(
                    setup_host.apply_worker_job_settings(revision, settings),
                )
                .map_err(std::io::Error::other)?;
            }
            let format_plugins = app.state::<format_plugin_runtime::FormatPluginRuntime>();
            format_plugins.install_directory_events(app.handle().clone());
            build_workbench_window(app.handle(), "main")?;
            setup_host
                .workbench("main")
                .map_err(std::io::Error::other)?;
            Ok(())
        })
        .menu(application_menu)
        .on_menu_event(|app, event| dispatch_menu(app, event.id().as_ref()))
        .on_page_load(|webview, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Started {
                let state = webview.state::<SelectedHostState>();
                if let Ok(workbench) = state.workbench(webview.label()) {
                    workbench.retire_browser_document();
                }
            }
        })
        .on_window_event(move |window, event| {
            let app = window.app_handle();
            crate::native_hover::observe_window_event(app, window.label(), event);
            let directory = app.state::<editor_windows::EditorWindowDirectory>();
            editor_windows::observe_window_event(app, &directory, window.label(), event);
            crate::query_menu::observe_window_event(app, window.label(), event);
            if matches!(event, tauri::WindowEvent::Destroyed) {
                crate::performance_capture::retire_owner(window.label());
                crate::performance_capture::refresh_gates();
                if !editor_windows::is_editor_window_label(window.label()) {
                    window_plugins.cancel_owner(window.label());
                    window_host.retire_window(window.label());
                }
            }
        })
        .invoke_handler(format_plugin_runtime::guard_invoke_handler(
            application_commands::<tauri::Wry>(),
        ))
        .build(tauri::generate_context!())
        .expect("error while building the Selected Worker host")
        .run(move |app, event| {
            finish_terminal_exit(&event, || {
                shutdown_selected_host(&shutdown_host, &format_shutdown);
            });
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event
                && format_shutdown.shutdown_pending()
            {
                api.prevent_exit();
                let app = app.clone();
                let shutdown = format_shutdown.clone();
                let host = shutdown_host.clone();
                tauri::async_runtime::spawn(async move {
                    let terminal = shutdown.clone();
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        shutdown_selected_host(&host, &terminal);
                    })
                    .await;
                    shutdown.ensure_shutdown_terminal();
                    app.exit(code.unwrap_or(0));
                });
            }
        });
}

#[cfg(test)]
#[path = "host_open_copy_tests.rs"]
mod open_copy_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_core::workspace_root::{
        BoundWorkspaceFormatRecognizer, WorkspaceFormatRecognition,
    };
    use std::path::Path;

    #[test]
    fn direct_open_latest_does_not_require_a_current_selectable_provider() {
        use crate::test_worker::{TestWorker, WORKER_GROUP, prepare_open};
        use tauri::test::{MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets};
        use tauri::{WebviewUrl, WebviewWindowBuilder};
        let _serial = crate::local_source_picker::serial_test_guard();
        let worker = TestWorker::start("direct-reopen-unavailable-provider");
        let state = SelectedHostState::default();
        state
            .inner
            .process
            .worker_registry()
            .register_connection(
                WORKER_GROUP.into(),
                worker.entry_reference.clone(),
                worker.epoch_reference.clone(),
                worker.connection.clone(),
            )
            .unwrap();
        let owner = state.workbench("main").unwrap();
        let job = owner
            .submit_prepared(prepare_open(&owner, "first-direct-open", "{}"))
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let result = loop {
            if let Some(result) = owner
                .poll_job(&job)
                .unwrap()
                .and_then(|snapshot| snapshot.result)
            {
                break result;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        owner.fetch_result(&job).unwrap().unwrap();
        let session = owner
            .accept_decoded_result(&job, result)
            .unwrap()
            .attachment
            .unwrap()
            .session_handle;
        let app = mock_builder()
            .manage(state.clone())
            .manage(format_plugin_runtime::FormatPluginRuntime::unavailable_for_test())
            .invoke_handler(application_commands::<MockRuntime>())
            .build(mock_context(noop_assets()))
            .unwrap();
        let window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let reply = get_ipc_response(
            &window,
            ipc_request(
                "reopen_session_source",
                serde_json::json!({"request":{"sessionHandle":session,"openRequestId":"direct-open-latest"}}),
            ),
        );
        state.shutdown();
        let reply = reply.unwrap().deserialize::<serde_json::Value>().unwrap();
        assert_eq!(reply["kind"], "opening");
        assert_eq!(reply["sourceAccess"]["kind"], "direct");
    }

    #[test]
    fn terminal_exit_joins_cleanup_without_exit_requested() {
        use std::sync::mpsc;
        use std::time::Duration;

        let cleanup_complete = Arc::new(AtomicBool::new(false));
        let callback_cleanup_complete = Arc::clone(&cleanup_complete);
        let (entered, cleanup_entered) = mpsc::sync_channel(1);
        let (release, cleanup_release) = mpsc::sync_channel(1);
        let (returned, callback_returned) = mpsc::sync_channel(1);
        let callback = std::thread::spawn(move || {
            finish_terminal_exit(&tauri::RunEvent::Ready, || {
                panic!("Ready must not trigger shutdown");
            });
            // Native macOS Quit can deliver Exit without ExitRequested.
            finish_terminal_exit(&tauri::RunEvent::Exit, || {
                entered.send(()).unwrap();
                cleanup_release
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap();
                callback_cleanup_complete.store(true, Ordering::Release);
            });
            returned
                .send(callback_cleanup_complete.load(Ordering::Acquire))
                .unwrap();
        });

        let entered = cleanup_entered.recv_timeout(Duration::from_secs(5));
        let returned_while_blocked = callback_returned
            .recv_timeout(Duration::from_millis(100))
            .ok();
        // Always release and join before asserting, including on the red path.
        let _ = release.send(());
        let joined = callback.join();
        assert!(
            entered.is_ok(),
            "terminal Exit skipped cleanup: {entered:?}"
        );
        joined.expect("terminal Exit callback panicked");
        assert!(
            returned_while_blocked.is_none(),
            "terminal Exit callback returned before cleanup completed"
        );
        assert!(cleanup_complete.load(Ordering::Acquire));
        assert!(
            callback_returned
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
        );
    }

    struct NoFormats;
    struct NoFormatsBound;

    impl WorkspaceFormatRecognizer for NoFormats {
        fn bind_local_root(
            &self,
            _root: &Path,
        ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
            Ok(Arc::new(NoFormatsBound))
        }
    }

    impl BoundWorkspaceFormatRecognizer for NoFormatsBound {
        fn recognize(&self, _candidate_relative_path: &Path) -> WorkspaceFormatRecognition {
            WorkspaceFormatRecognition::NotTarget
        }
    }

    struct PausedRecognizer {
        entered: std::sync::mpsc::Sender<()>,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
    }

    struct PausedFormats(Arc<PausedRecognizer>);

    impl WorkspaceFormatRecognizer for PausedFormats {
        fn bind_local_root(
            &self,
            _root: &Path,
        ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
            Ok(self.0.clone())
        }
    }

    impl BoundWorkspaceFormatRecognizer for PausedRecognizer {
        fn recognize(&self, _path: &Path) -> WorkspaceFormatRecognition {
            self.entered.send(()).unwrap();
            self.release
                .lock()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
            WorkspaceFormatRecognition::NotTarget
        }
    }

    #[test]
    fn workspace_commands_and_window_retirement_do_not_wait_for_recognition_io() {
        use std::sync::mpsc;
        use std::time::Duration;
        use tauri::test::{mock_builder, mock_context, noop_assets};
        use tauri::{WebviewUrl, WebviewWindowBuilder};

        for retire in [false, true] {
            let state = SelectedHostState::default();
            let app = mock_builder()
                .manage(state.clone())
                .build(mock_context(noop_assets()))
                .unwrap();
            let window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
                .build()
                .unwrap();
            let main = state.workbench("main").unwrap();
            let directory = tempfile::tempdir().unwrap();
            std::fs::write(directory.path().join("sample.test"), b"data").unwrap();
            let (entered, started) = mpsc::channel();
            let (release, resume) = mpsc::channel();
            let recognizer = PausedFormats(Arc::new(PausedRecognizer {
                entered,
                release: Mutex::new(resume),
            }));
            let root = main
                .workspace()
                .bind_local(directory.path().to_owned(), &recognizer)
                .unwrap();
            let page = main
                .workspace()
                .list(&root.root_id, None, None, None)
                .unwrap();
            let recognizing = Arc::clone(&main);
            let root_id = root.root_id.clone();
            let recognition = std::thread::spawn(move || {
                recognizing
                    .workspace()
                    .recognize(&root_id, page.generation, None)
            });
            started.recv_timeout(Duration::from_secs(5)).unwrap();
            let command_state = state.clone();
            let (returned, result) = mpsc::channel();
            let command = std::thread::spawn(move || {
                let current = get_window_workspace_root(window.clone(), window.state()).unwrap();
                // This takes the process windows lock while the other Root is
                // blocked in its recognizer; no native windows are launched.
                let peer = command_state.workbench("peer").unwrap();
                assert!(peer.workspace().current().unwrap().is_none());
                if retire {
                    command_state.retire_window("main");
                } else {
                    assert!(
                        tauri::async_runtime::block_on(remove_workspace_root(
                            window.clone(),
                            window.state(),
                            root.root_id
                        ))
                        .unwrap()
                    );
                }
                returned.send(current).unwrap();
            });
            let responsive = result.recv_timeout(Duration::from_secs(1));
            let detached_before_drain =
                responsive.is_ok() && main.workspace().current().unwrap().is_none();
            release.send(()).unwrap();
            let outcome = recognition.join().unwrap();
            command.join().unwrap();
            assert!(
                responsive.is_ok(),
                "Root command waited for recognition I/O"
            );
            assert!(detached_before_drain);
            assert!(
                outcome.is_err(),
                "retired recognition published a late result"
            );
        }
    }

    fn remote_workspace_binding() -> (tempfile::TempDir, RemoteWorkspaceBinding) {
        use prisena_core::application_settings::{
            Addressing, ConnectionEndpoint, NativeSettings, RegionBinding, SettingsStartup,
            TransportSecurity,
        };
        use prisena_core::connection_registry::{
            AccessIntent, ConnectionAuthority, ConnectionChangeIntent, CredentialSourceIntent,
            RegistryDerivedTarget,
        };
        let directory = tempfile::tempdir().unwrap();
        let SettingsStartup::FirstRun(settings) = NativeSettings::open(directory.path()).unwrap()
        else {
            panic!("isolated settings start empty");
        };
        let mut authority = ConnectionAuthority::new(settings);
        authority
            .apply(ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Remote".into(),
                presentation_order: 0,
                endpoint: ConnectionEndpoint::Custom {
                    base_url: "http://127.0.0.1:9".into(),
                    signing_region: "us-east-1".into(),
                    default_bucket_region: "us-east-1".into(),
                },
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::Anonymous,
            })
            .unwrap();
        let connection = authority.snapshot().connections.remove(0);
        authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: connection.connection_id.clone(),
                display_name: "Root".into(),
                bucket: "bucket".into(),
                prefix: String::new(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .unwrap();
        let mount = authority.snapshot().mounted_roots.remove(0);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let lease = runtime
            .block_on(authority.acquire(AccessIntent {
                connection_id: connection.connection_id.clone(),
                connection_revision: connection.connection_revision.clone(),
                target: RegistryDerivedTarget::MountedRoot {
                    mount_id: mount.mount_id.clone(),
                },
            }))
            .unwrap();
        (
            directory,
            RemoteWorkspaceBinding {
                facts: RemoteRootFacts {
                    mount_id: mount.mount_id,
                    connection_id: connection.connection_id,
                    connection_name: connection.display_name,
                    connection_revision: connection.connection_revision,
                    transport: TransportSecurity::HttpCleartext.into(),
                    file_open: prisena_core::workspace_root::RemoteRootFileOpen::Direct,
                },
                display_name: mount.display_name,
                display_path: "s3://bucket/".into(),
                client: Arc::new(S3DiscoveryClient::from_access_lease(Arc::new(lease)).unwrap()),
                recognition: prisena_core::workspace_root::RemoteRecognition::default(),
            },
        )
    }

    #[derive(Clone)]
    enum TestWorkspaceBinding {
        Local(PathBuf),
        Remote(Box<RemoteWorkspaceBinding>),
    }

    impl TestWorkspaceBinding {
        fn bind(
            self,
            state: &SelectedHostState,
            app: &AppHandle<tauri::test::MockRuntime>,
            build: impl FnOnce(&str) -> tauri::Result<WebviewWindow<tauri::test::MockRuntime>>,
        ) -> Result<PickWorkspaceRootResponse, String> {
            match self {
                Self::Local(path) => {
                    state.bind_local_workspace_with(app, "main", path, &NoFormats, build)
                }
                Self::Remote(binding) => state.bind_remote_workspace_with(
                    app,
                    "main",
                    prisena_core::host_api::OpenRootDisposition::FocusOrOpen,
                    *binding,
                    build,
                ),
            }
        }
    }

    fn occupied_workspace() -> (
        tauri::App<tauri::test::MockRuntime>,
        SelectedHostState,
        tempfile::TempDir,
    ) {
        use tauri::test::{mock_builder, mock_context, noop_assets};
        use tauri::{WebviewUrl, WebviewWindowBuilder};
        let app = mock_builder().build(mock_context(noop_assets())).unwrap();
        WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let state = SelectedHostState::default();
        state.workbench("main").unwrap();
        let directory = tempfile::tempdir().unwrap();
        state
            .bind_local_workspace(
                app.handle(),
                "main",
                directory.path().to_owned(),
                &NoFormats,
            )
            .unwrap();
        (app, state, directory)
    }

    #[derive(Clone, Copy, Debug)]
    enum PendingCreation {
        Ready,
        Failed,
        Shutdown,
    }

    fn check_pending_bind(remote: bool, outcome: PendingCreation) {
        use std::sync::mpsc;
        use std::time::Duration;
        // Only the shutdown outcome resets the process-wide picker registry.
        let _serial = matches!(outcome, PendingCreation::Shutdown)
            .then(crate::local_source_picker::serial_test_guard);
        let (app, state, _occupied) = occupied_workspace();
        let local = tempfile::tempdir().unwrap();
        let (_settings, remote_binding) = remote_workspace_binding();
        let binding = if remote {
            TestWorkspaceBinding::Remote(Box::new(remote_binding))
        } else {
            TestWorkspaceBinding::Local(local.path().to_owned())
        };
        let (entered, started) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let creating = state.clone();
        let first_binding = binding.clone();
        let handle = app.handle().clone();
        let creation = std::thread::spawn(move || {
            first_binding.bind(&creating, &handle, |id| {
                entered.send(id.to_owned()).unwrap();
                resume.recv_timeout(Duration::from_secs(10)).unwrap();
                if matches!(outcome, PendingCreation::Failed) {
                    return Err(std::io::Error::other("injected window creation failure").into());
                }
                build_workbench_window(&handle, id)
            })
        });
        let first_window = started.recv_timeout(Duration::from_secs(5)).unwrap();
        // Drive a second actual bind on a sole Tokio worker, matching the
        // synchronous bind called by the async open_mounted_root command.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let duplicate_state = state.clone();
        let handle = app.handle().clone();
        let (returned, result) = mpsc::channel();
        let (enter_wait, wait_started) = tokio::sync::oneshot::channel();
        let (heartbeat, heartbeat_received) = mpsc::channel();
        let heartbeat_task = runtime.spawn(async move {
            wait_started.await.unwrap();
            heartbeat.send(()).unwrap();
        });
        let duplicate = runtime.spawn(async move {
            enter_wait.send(()).unwrap();
            returned
                .send(binding.bind(&duplicate_state, &handle, |id| {
                    build_workbench_window(&handle, id)
                }))
                .unwrap();
        });
        let worker_responsive = heartbeat_received.recv_timeout(Duration::from_secs(1));
        let premature = result.try_recv();
        let peer = state.workbench("wp3-peer").unwrap();
        if matches!(outcome, PendingCreation::Shutdown) {
            state.shutdown();
        }
        release.send(()).unwrap();
        let created = creation.join().unwrap();
        let returned_early = premature.is_ok();
        let focused =
            premature.unwrap_or_else(|_| result.recv_timeout(Duration::from_secs(5)).unwrap());
        runtime.block_on(duplicate).unwrap();
        runtime.block_on(heartbeat_task).unwrap();
        assert!(
            worker_responsive.is_ok(),
            "pending bind blocked Tokio's only worker: remote={remote}, outcome={outcome:?}"
        );
        assert!(
            !returned_early,
            "duplicate observed an unfinished native owner"
        );
        assert!(peer.workspace().current().unwrap().is_none());
        match outcome {
            PendingCreation::Ready => {
                assert!(matches!(
                    created.unwrap(),
                    PickWorkspaceRootResponse::OpenedWindow { .. }
                ));
                assert!(
                    matches!(focused.unwrap(), PickWorkspaceRootResponse::FocusedExisting { window_id } if window_id == first_window)
                );
            }
            PendingCreation::Failed => {
                assert_eq!(created.unwrap_err(), "selectedWindowCreateFailed");
                assert!(
                    matches!(focused.unwrap(), PickWorkspaceRootResponse::OpenedWindow { window_id, .. } if window_id != first_window)
                );
            }
            PendingCreation::Shutdown => {
                assert!(created.is_err());
                assert!(focused.is_err());
                assert!(state.inner.windows.lock().unwrap().workbenches.is_empty());
            }
        }
    }

    #[test]
    fn pending_local_and_remote_binds_keep_the_tokio_worker_available() {
        for remote in [true, false] {
            check_pending_bind(remote, PendingCreation::Ready);
        }
    }

    #[test]
    fn failed_pending_local_and_remote_binds_retry_window_creation() {
        for remote in [true, false] {
            check_pending_bind(remote, PendingCreation::Failed);
        }
    }

    #[test]
    fn pending_local_and_remote_binds_refuse_publication_after_shutdown() {
        for remote in [true, false] {
            check_pending_bind(remote, PendingCreation::Shutdown);
        }
    }

    #[tokio::test]
    async fn pending_window_wait_refuses_to_block_a_current_thread_runtime() {
        let ready = OnceLock::new();
        let error = wait_for_workspace_window(&ready).unwrap_err();
        assert!(error.contains("workerFailure"));
        ready.set(true).unwrap();
        assert!(wait_for_workspace_window(&ready).unwrap());
    }

    #[test]
    fn retiring_a_mounted_owner_allows_the_mount_to_open_a_new_window() {
        let (app, state, _occupied) = occupied_workspace();
        let (_settings, binding) = remote_workspace_binding();
        let mount_id = binding.facts.mount_id.clone();
        let first = state
            .bind_remote_workspace(
                app.handle(),
                "main",
                prisena_core::host_api::OpenRootDisposition::FocusOrOpen,
                binding.clone(),
            )
            .unwrap();
        let PickWorkspaceRootResponse::OpenedWindow {
            window_id: first, ..
        } = first
        else {
            panic!("occupied caller needs a new window");
        };
        state.retire_window(&first);
        app.get_webview_window(&first).unwrap().close().unwrap();
        assert!(
            !state
                .inner
                .windows
                .lock()
                .unwrap()
                .mounted_owners
                .contains_key(&mount_id)
        );
        let reopened = state
            .bind_remote_workspace(
                app.handle(),
                "main",
                prisena_core::host_api::OpenRootDisposition::FocusOrOpen,
                binding,
            )
            .unwrap();
        let PickWorkspaceRootResponse::OpenedWindow {
            window_id: second, ..
        } = reopened
        else {
            panic!("retired mount must not focus a destroyed window");
        };
        assert_ne!(first, second);
        assert_eq!(
            state.inner.windows.lock().unwrap().mounted_owners[&mount_id],
            second
        );
    }

    #[test]
    fn native_file_menu_offers_open_file_only_for_a_file_target() {
        for opens_files in [true, false] {
            let ids = file_menu_items(opens_files)
                .into_iter()
                .map(|(id, _, _)| id)
                .collect::<Vec<_>>();
            assert_eq!(ids.contains(&OPEN_FILE_MENU_ID), opens_files);
            for id in [
                NEW_WINDOW_MENU_ID,
                OPEN_FOLDER_MENU_ID,
                OPEN_SETTINGS_MENU_ID,
            ] {
                assert!(ids.contains(&id));
            }
        }
    }

    #[test]
    fn query_menu_keys_and_ids_reuse_nothing_the_file_menu_owns() {
        let file = file_menu_items(true);
        for item in crate::query_menu::query_menu_items() {
            assert!(file.iter().all(|(id, _, _)| *id != item.id));
            if let Some(accelerator) = item.accelerator {
                assert!(
                    file.iter().all(|(_, _, owned)| *owned != accelerator),
                    "{accelerator}"
                );
            }
        }
        for (id, _, _) in file {
            assert_eq!(crate::query_menu::query_menu_command(id), None);
        }
    }

    #[test]
    fn generic_command_request_is_closed_and_carries_no_operation_class() {
        let request: FormatDispatchRequest = serde_json::from_value(serde_json::json!({
            "operationKey": "private.project",
            "target": { "kind": "session", "sessionHandle": "handle-1" },
            "privatePayload": {}
        }))
        .unwrap();
        assert_eq!(request.operation_key, "private.project");
        assert!(matches!(
            request.target,
            FormatJobTarget::Session { ref session_handle } if session_handle == "handle-1"
        ));
        assert!(
            serde_json::from_value::<FormatDispatchRequest>(serde_json::json!({
                "operationKey": "private.project",
                "target": { "kind": "session", "sessionHandle": "handle-1" },
                "privatePayload": {},
                "class": "retainedProjection"
            }))
            .is_err()
        );
    }

    #[test]
    fn a_dispatch_reply_names_only_its_job() {
        let response = FormatDispatchResponse {
            job_id: "job-7".into(),
        };
        assert_eq!(
            serde_json::to_value(response).unwrap(),
            serde_json::json!({ "jobId": "job-7" })
        );
    }

    #[test]
    fn a_result_request_names_how_its_payload_is_decoded() {
        for (kind, expected) in [
            ("json", FormatPayloadKind::Json),
            ("binary", FormatPayloadKind::Binary),
        ] {
            let request: FormatJobResultRequest = serde_json::from_value(serde_json::json!({
                "jobId": "job-1", "payloadKind": kind
            }))
            .unwrap();
            assert_eq!(request.payload_kind, expected);
        }
        // One evidence chunk is named by its ordinal.
        let chunk: FormatJobResultRequest = serde_json::from_value(serde_json::json!({
            "jobId": "job-1", "payloadKind": "binary", "evidenceChunk": 4
        }))
        .unwrap();
        assert_eq!(chunk.evidence_chunk, Some(4));
        for invalid in [
            serde_json::json!({ "jobId": "job-1" }),
            serde_json::json!({ "jobId": "job-1", "payloadKind": "arrow" }),
            serde_json::json!({ "jobId": "job-1", "payloadKind": "binary", "binaryPayload": true }),
            serde_json::json!({ "jobId": "job-1", "payloadKind": "binary", "evidenceChunk": -1 }),
            serde_json::json!({ "jobId": "job-1", "payloadKind": "binary", "evidenceChunk": 1.5 }),
        ] {
            assert!(serde_json::from_value::<FormatJobResultRequest>(invalid).is_err());
        }
    }

    /// A Query's evidence segment crosses the IPC boundary chunk by chunk
    /// after its result (ADR-0181): each chunk one framed raw response with
    /// its chunk envelope, binary only, once each and in order; a refused
    /// chunk discards nothing, and one acknowledgement settles both parts.
    #[test]
    fn an_evidence_chunk_is_one_framed_raw_response_after_its_result() {
        use crate::test_worker::{
            QUERY_RESULTS, TestWorker, WORKER_GROUP, job_policy, prepare_open, query_segment_bytes,
        };
        use tauri::test::{MockRuntime, get_ipc_response, mock_builder, mock_context};
        use tauri::{WebviewUrl, WebviewWindowBuilder};

        // `state.shutdown()` resets the process-wide picker registry.
        let _serial = crate::local_source_picker::serial_test_guard();
        let worker = TestWorker::start("epoch-framed-evidence");
        let state = SelectedHostState::default();
        state
            .inner
            .process
            .worker_registry()
            .register_connection(
                WORKER_GROUP.into(),
                worker.entry_reference.clone(),
                worker.epoch_reference.clone(),
                Arc::clone(&worker.connection),
            )
            .unwrap();
        let workbench = state.workbench("main").unwrap();
        let terminal_result = |job_id: &str| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                if let Some(result) = workbench
                    .poll_job(job_id)
                    .unwrap()
                    .and_then(|snapshot| snapshot.result)
                {
                    return result;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "the Job did not finish"
                );
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        };
        let open = workbench
            .submit_prepared(prepare_open(&workbench, "open-evidence", "{}"))
            .unwrap();
        let opened = terminal_result(&open);
        workbench.fetch_result(&open).unwrap().unwrap();
        let session_handle = workbench
            .accept_decoded_result(&open, opened)
            .unwrap()
            .attachment
            .unwrap()
            .session_handle;
        let query = workbench
            .submit_session_query(
                "parquet.query",
                &session_handle,
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                job_policy(),
            )
            .unwrap();
        terminal_result(&query);

        let app = mock_builder()
            .manage(state.clone())
            .invoke_handler(application_commands::<MockRuntime>())
            .build(mock_context(tauri::test::noop_assets()))
            .unwrap();
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let fetch = |request: serde_json::Value| {
            get_ipc_response(
                &webview,
                ipc_request(
                    "fetch_format_job_result",
                    serde_json::json!({ "request": request }),
                ),
            )
        };
        let chunk = |ordinal: u32| {
            fetch(serde_json::json!({
                "jobId": query, "payloadKind": "binary", "evidenceChunk": ordinal
            }))
        };
        // A chunk is binary only, and follows its result.
        let json_chunk = fetch(serde_json::json!({
            "jobId": query, "payloadKind": "json", "evidenceChunk": 0
        }))
        .unwrap_err();
        assert!(
            json_chunk
                .to_string()
                .contains("formatPluginResultRequestInvalid")
        );
        assert!(
            chunk(0)
                .unwrap_err()
                .to_string()
                .contains("result-not-fetched")
        );
        let (envelope, payload) =
            framed(fetch(serde_json::json!({ "jobId": query, "payloadKind": "binary" })).unwrap());
        assert_eq!(payload, QUERY_RESULTS);
        assert_eq!(envelope["payloadBytes"], QUERY_RESULTS.len());
        let worker_job_id = envelope["workerJobId"].clone();
        assert_eq!(envelope["queryRun"]["runId"], worker_job_id);

        let expected = query_segment_bytes();
        let (first, first_bytes) = framed(chunk(0).unwrap());
        assert_eq!(
            first,
            serde_json::json!({
                "workerJobId": worker_job_id,
                "payloadKind": "binary",
                "payloadBytes": 1_048_576,
                "ordinal": 0,
                "offset": 0,
                "finalChunk": false,
            })
        );
        // A repeat is refused and the delivery goes on.
        assert!(
            chunk(0)
                .unwrap_err()
                .to_string()
                .contains("evidence-chunk-order")
        );
        let (last, last_bytes) = framed(chunk(1).unwrap());
        assert_eq!(
            last,
            serde_json::json!({
                "workerJobId": worker_job_id,
                "payloadKind": "binary",
                "payloadBytes": expected.len() - 1_048_576,
                "ordinal": 1,
                "offset": 1_048_576,
                "finalChunk": true,
            })
        );
        assert_eq!([first_bytes, last_bytes].concat(), expected);

        let receipt = get_ipc_response(
            &webview,
            ipc_request(
                "acknowledge_format_job_result",
                serde_json::json!({ "request": { "jobId": query } }),
            ),
        )
        .unwrap()
        .deserialize::<serde_json::Value>()
        .unwrap();
        assert_eq!(receipt["disposition"], "claimed");
        assert!(
            chunk(2)
                .unwrap_err()
                .to_string()
                .contains("formatPluginResultUnavailable")
        );
        state.shutdown();
    }

    fn ipc_request(command: &str, body: serde_json::Value) -> tauri::webview::InvokeRequest {
        tauri::webview::InvokeRequest {
            cmd: command.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: tauri::ipc::InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.into(),
        }
    }

    fn framed(body: tauri::ipc::InvokeResponseBody) -> (serde_json::Value, Vec<u8>) {
        let tauri::ipc::InvokeResponseBody::Raw(frame) = body else {
            panic!("a framed response is raw bytes, never JSON text");
        };
        let (envelope, payload) = prisena_core::host_api::decode_framed_response(&frame).unwrap();
        (serde_json::from_slice(envelope).unwrap(), payload.to_vec())
    }

    #[test]
    fn the_command_list_routes_live_commands_and_no_retired_one() {
        use tauri::test::{MockRuntime, get_ipc_response, mock_builder, mock_context};
        use tauri::{WebviewUrl, WebviewWindowBuilder};

        let app = mock_builder()
            .manage(SelectedHostState::default())
            .invoke_handler(application_commands::<MockRuntime>())
            .build(mock_context(tauri::test::noop_assets()))
            .unwrap();
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        // A result for no Job is refused; there is no JSON `null` result.
        let absent = get_ipc_response(
            &webview,
            ipc_request(
                "fetch_format_job_result",
                serde_json::json!({ "request": { "jobId": "job-absent", "payloadKind": "binary" } }),
            ),
        )
        .unwrap_err();
        assert!(absent.to_string().contains("formatPluginResultUnavailable"));
        // Job progress is pushed on the dispatch's Channel; no command reads it,
        // and the commands no WebView path called are gone. (The retired poll
        // command's name is assembled so no source names it.)
        for retired in [
            concat!("poll", "_format_job"),
            "lookup_format_submission",
            "fetch_format_job_result_payload",
            "retry_format_submission",
            "retire_format_submissions",
            "close_inspection_session",
            "update_session_presentation",
            "retain_session_reference",
            "release_session_reference",
            "begin_session_reopen",
            "validate_reopened_route",
            "get_current_published_generation",
            "close_workspace_path",
            "new_workbench_window",
            "close_workbench_window",
        ] {
            let error = get_ipc_response(&webview, ipc_request(retired, serde_json::json!({})))
                .unwrap_err();
            assert!(
                error.to_string().contains("not found"),
                "{retired} still answered: {error}"
            );
        }
    }

    #[test]
    fn a_fetched_result_and_a_retained_projection_are_one_framed_raw_response() {
        use crate::test_worker::{TestWorker, WORKER_GROUP, prepare_open};
        use tauri::test::{MockRuntime, get_ipc_response, mock_builder, mock_context};
        use tauri::{WebviewUrl, WebviewWindowBuilder};

        // `state.shutdown()` resets the process-wide picker registry.
        let _serial = crate::local_source_picker::serial_test_guard();
        let worker = TestWorker::start("epoch-framed-result");
        let state = SelectedHostState::default();
        state
            .inner
            .process
            .worker_registry()
            .register_connection(
                WORKER_GROUP.into(),
                worker.entry_reference.clone(),
                worker.epoch_reference.clone(),
                Arc::clone(&worker.connection),
            )
            .unwrap();
        let workbench = state.workbench("main").unwrap();
        let sequence = prepare_open(&workbench, "open-framed", "{}");
        let job_id = workbench.submit_prepared(sequence).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while workbench
            .poll_job(&job_id)
            .unwrap()
            .and_then(|snapshot| snapshot.result)
            .is_none()
        {
            assert!(
                std::time::Instant::now() < deadline,
                "the Open did not finish"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let app = mock_builder()
            .manage(state.clone())
            .invoke_handler(application_commands::<MockRuntime>())
            .build(mock_context(tauri::test::noop_assets()))
            .unwrap();
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let fetch = |kind: &str| {
            get_ipc_response(
                &webview,
                ipc_request(
                    "fetch_format_job_result",
                    serde_json::json!({ "request": { "jobId": job_id, "payloadKind": kind } }),
                ),
            )
            .unwrap()
        };
        let (envelope, payload) = framed(fetch("json"));
        assert_eq!(payload, br#"{"overview":"complete"}"#);
        assert_eq!(envelope["payloadKind"], "json");
        assert_eq!(envelope["payloadBytes"], payload.len());
        assert_eq!(envelope["publishesSession"], true);
        assert!(envelope["workerJobId"].is_string());
        assert_ne!(envelope["workerJobId"], job_id.as_str());
        // Fetch is repeatable; the same bytes can be claimed as a binary payload.
        let (binary, bytes) = framed(fetch("binary"));
        assert_eq!(binary["payloadKind"], "binary");
        assert_eq!(bytes, payload);

        let receipt = get_ipc_response(
            &webview,
            ipc_request(
                "acknowledge_format_job_result",
                serde_json::json!({ "request": { "jobId": job_id } }),
            ),
        )
        .unwrap()
        .deserialize::<serde_json::Value>()
        .unwrap();
        assert_eq!(receipt["disposition"], "claimed");
        assert!(
            workbench.job_worker(&job_id).is_none(),
            "the acknowledgement forgets the settled Job before its IPC reply"
        );
        assert_eq!(workbench.ownership_snapshot().fetched_result_bytes, 0);
        // The first IPC reply could have been lost. Replay the same command
        // after the Job is forgotten, without fetching bytes or attaching a new
        // Session.
        let replay = get_ipc_response(
            &webview,
            ipc_request(
                "acknowledge_format_job_result",
                serde_json::json!({ "request": { "jobId": job_id } }),
            ),
        )
        .unwrap()
        .deserialize::<serde_json::Value>()
        .unwrap();
        assert_eq!(replay, receipt);
        let unavailable = get_ipc_response(
            &webview,
            ipc_request(
                "fetch_format_job_result",
                serde_json::json!({ "request": { "jobId": job_id, "payloadKind": "json" } }),
            ),
        )
        .unwrap_err();
        assert!(
            unavailable
                .to_string()
                .contains("formatPluginResultUnavailable")
        );
        let session_handle = receipt["attachment"]["sessionHandle"].as_str().unwrap();
        let projection = get_ipc_response(
            &webview,
            ipc_request(
                "project_retained_format_evidence",
                serde_json::json!({ "request": {
                    "operationKey": "lifecycle.project",
                    "sessionHandle": session_handle,
                    "privatePayload": { "offset": 0 },
                } }),
            ),
        )
        .unwrap();
        let (envelope, payload) = framed(projection);
        assert_eq!(
            envelope,
            serde_json::json!({ "payloadKind": "json", "payloadBytes": payload.len() })
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&payload).unwrap(),
            serde_json::json!({ "kind": "structure", "items": ["retained"] })
        );
        worker.connection.abort();
        let after_loss = get_ipc_response(
            &webview,
            ipc_request(
                "acknowledge_format_job_result",
                serde_json::json!({ "request": { "jobId": job_id } }),
            ),
        )
        .unwrap()
        .deserialize::<serde_json::Value>()
        .unwrap();
        assert_eq!(after_loss, receipt);
        state.shutdown();
    }

    #[test]
    fn fetched_private_job_identity_requires_both_optional_wire_fields() {
        use prisena_format_plugin_host::contract::grpc_wire::JobReference;

        let mut reference = ResultReference::default();
        assert_eq!(
            fetched_worker_job_id(&reference),
            Err("formatPluginPrivateResponseInvalid")
        );
        reference.job = Some(JobReference::default());
        assert_eq!(
            fetched_worker_job_id(&reference),
            Err("formatPluginPrivateResponseInvalid")
        );
        for job_id in ["", "../untrusted"] {
            reference.job = Some(JobReference {
                job_id: Some(job_id.into()),
            });
            assert_eq!(
                fetched_worker_job_id(&reference),
                Err("formatPluginPrivateResponseInvalid")
            );
        }
        reference.job = Some(JobReference {
            job_id: Some("worker-job-1".into()),
        });
        assert_eq!(fetched_worker_job_id(&reference), Ok("worker-job-1".into()));
    }

    #[test]
    fn provider_hints_belong_to_source_selection_not_session_job_dispatch() {
        let picked: LocalOpenSourceRequest = serde_json::from_value(serde_json::json!({
            "openRequestId": "open-selected", "kind": "file",
            "operationKeys": { "parquet": "parquet.open.v1" },
            "workerGroupIds": { "parquet": "parquet-provider-a" }
        }))
        .unwrap();
        assert_eq!(
            picked.worker_group_ids.get("parquet").map(String::as_str),
            Some("parquet-provider-a")
        );
        let query = serde_json::json!({
            "functionId": "parquet.query", "sessionHandle": "session-a",
            "privatePayload": {}, "workerGroupId": "parquet-provider-b"
        });
        assert!(serde_json::from_value::<FormatQueryRequest>(query).is_err());
        let live = serde_json::json!({
            "operationKey": "parquet.preview.v1",
            "target": { "kind": "session", "sessionHandle": "session-a" },
            "privatePayload": {}, "workerGroupId": "parquet-provider-b"
        });
        assert!(serde_json::from_value::<FormatDispatchRequest>(live).is_err());
    }

    #[test]
    fn each_native_window_gets_one_isolated_format_neutral_workbench() {
        let state = SelectedHostState::default();
        let first = state.workbench("window-a").unwrap();
        let same = state.workbench("window-a").unwrap();
        let second = state.workbench("window-b").unwrap();
        assert!(Arc::ptr_eq(&first, &same));
        assert!(!Arc::ptr_eq(&first, &second));
        assert_eq!(first.window_id(), "window-a");
        assert_eq!(second.window_id(), "window-b");
    }

    #[test]
    fn source_workbench_never_registers_or_recreates_a_retired_native_owner() {
        use tauri::test::{mock_builder, mock_context, noop_assets};
        use tauri::{WebviewUrl, WebviewWindowBuilder};

        let app = mock_builder().build(mock_context(noop_assets())).unwrap();
        let window = WebviewWindowBuilder::new(&app, "source-owner-test", WebviewUrl::default())
            .build()
            .unwrap();
        let state = SelectedHostState::default();
        assert!(state.source_workbench(&window).is_err());
        assert!(state.inner.windows.lock().unwrap().workbenches.is_empty());
        let workbench = state.workbench(window.label()).unwrap();
        assert!(Arc::ptr_eq(
            &workbench,
            &state.source_workbench(&window).unwrap()
        ));
        state.retire_window(window.label());
        // Finish release as well: a lazy lookup could recreate the label now.
        workbench.shutdown().unwrap();
        assert!(state.source_workbench(&window).is_err());
        assert!(state.inner.windows.lock().unwrap().workbenches.is_empty());
        assert!(
            crate::local_source_picker::PickerGuard::reserve(&workbench, "retired-request")
                .is_err()
        );
    }

    #[test]
    fn source_workbench_rechecks_native_presence_after_legacy_owner_recreation() {
        let state = SelectedHostState::default();
        let label = "source-owner-interleaving";
        let old = state.workbench(label).unwrap();
        let native_present = AtomicBool::new(true);
        // Model the reviewed interleaving: a stale observer saw the Window,
        // retirement completed, then an unrelated legacy command recreated
        // the same registry label before the source acquisition continued.
        assert!(native_present.load(Ordering::Acquire));
        {
            let mut windows = state.inner.windows.lock().unwrap();
            old.fence();
            windows.workbenches.remove(label);
        }
        crate::local_source_picker::retire_owner(label);
        old.shutdown().unwrap();
        native_present.store(false, Ordering::Release);
        let recreated = state.workbench(label).unwrap();
        assert!(!Arc::ptr_eq(&old, &recreated));
        let result = state.registered_source_workbench(label, || {
            assert!(matches!(
                state.inner.windows.try_lock(),
                Err(std::sync::TryLockError::WouldBlock)
            ));
            native_present.load(Ordering::Acquire)
        });
        assert!(result.is_err());
        assert!(Arc::ptr_eq(
            &recreated,
            state
                .inner
                .windows
                .lock()
                .unwrap()
                .workbenches
                .get(label)
                .unwrap()
        ));
        recreated.fence();
        state
            .inner
            .windows
            .lock()
            .unwrap()
            .workbenches
            .remove(label);
        crate::local_source_picker::retire_owner(label);
        recreated.shutdown().unwrap();
    }

    #[tokio::test]
    async fn settings_distinguish_unresolved_catalog_from_saved_policy_waiting_for_worker() {
        let unresolved = SelectedHostState::default();
        assert_eq!(
            unresolved.worker_job_application_projection().policy_state,
            WorkerJobPolicyState::Unresolved
        );

        let verified = SelectedHostState::with_catalog_verified(true);
        verified
            .apply_worker_job_settings(7, WorkerJobSettingsV1::default())
            .await
            .unwrap();
        assert_eq!(
            verified.worker_job_application_projection(),
            WorkerJobApplicationProjection {
                catalog_state: WorkerJobCatalogState::Verified,
                policy_state: WorkerJobPolicyState::Pending,
                applied_document_revision: None,
                constraint: Some(WorkerJobPolicyConstraint::WorkerUnavailable),
            }
        );
    }

    #[tokio::test]
    async fn async_command_registers_worker_and_applies_policy_without_nested_runtime() {
        let (worker, runtime) = tokio::task::spawn_blocking(|| {
            use prisena_format_plugin_host::contract::{
                PlatformIdentity, lifecycle_test_operation_catalog_v1,
                managed_operation_protocol_policy_v1,
            };
            use prisena_format_plugin_host::{WorkerConnection, WorkerConnectionConfig};
            use prisena_format_worker_runtime::{GrpcWorkerRuntime, GrpcWorkerRuntimeConfig};
            use std::os::unix::net::UnixStream;
            let catalog = lifecycle_test_operation_catalog_v1(&PlatformIdentity {
                operating_system: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
            });
            let (host_control, worker_control) = UnixStream::pair().unwrap();
            let (host_bulk, worker_bulk) = UnixStream::pair().unwrap();
            let (host_descriptors, worker_descriptors) =
                std::os::unix::net::UnixDatagram::pair().unwrap();
            let runtime = GrpcWorkerRuntime::new(
                worker_control,
                worker_bulk,
                GrpcWorkerRuntimeConfig {
                    operation_contract: catalog.operation_contract.clone(),
                    operation_catalog: catalog.clone(),
                    worker_group_id: "test.parquet.worker".into(),
                    launch_nonce: "c".repeat(64),
                    process_epoch: "epoch-1".into(),
                    connection_epoch: 1,
                },
            )
            .unwrap()
            .with_descriptor_lane(worker_descriptors);
            let thread = std::thread::spawn(move || runtime.run());
            let worker = WorkerConnection::connect(
                host_control,
                host_bulk,
                WorkerConnectionConfig {
                    operation_contract: catalog.operation_contract.clone(),
                    selected_function_ids: catalog
                        .operations
                        .iter()
                        .map(|operation| operation.function_id.clone())
                        .collect(),
                    operation_catalog: catalog,
                    launch_nonce: "c".repeat(64),
                    process_epoch: "epoch-1".into(),
                    connection_epoch: 1,
                    policy: managed_operation_protocol_policy_v1(),
                },
            )
            .unwrap();
            worker.attach_descriptor_lane(host_descriptors);
            (Arc::new(worker), thread)
        })
        .await
        .unwrap();
        let state = SelectedHostState::default();
        state
            .register_worker_connections(vec![(
                "test.parquet.worker".into(),
                "worker-entry-test".into(),
                "worker-entry-test:epoch-1".into(),
                Arc::clone(&worker),
            )])
            .await
            .unwrap();
        state
            .apply_worker_job_settings(7, WorkerJobSettingsV1::default())
            .await
            .unwrap();
        assert_eq!(
            state
                .worker_job_application_projection()
                .applied_document_revision,
            Some(7)
        );
        tokio::task::spawn_blocking(move || {
            worker.shutdown().unwrap();
            runtime.join().unwrap().unwrap();
            drop(state);
        })
        .await
        .unwrap();
    }

    #[test]
    fn query_dispatch_freezes_every_committed_engine_setting_against_the_catalog() {
        let catalog = prisena_format_plugin_host::contract::lifecycle_test_operation_catalog_v1(
            &prisena_format_plugin_host::contract::PlatformIdentity {
                operating_system: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
            },
        );
        let mut declaration = catalog
            .operations
            .iter()
            .find(|operation| operation.operation_key == "lifecycle.query")
            .and_then(|operation| operation.query.as_ref())
            .unwrap()
            .clone();
        declaration.settings = vec![
            QuerySettingDescriptorV1::NullableInteger {
                key: "queryEngine.memoryLimitMib".into(),
                display_name: "Memory".into(),
                minimum: 256,
                maximum: 1_048_576,
                default: None,
            },
            QuerySettingDescriptorV1::Boolean {
                key: "queryEngine.diskSpill".into(),
                display_name: "Spill".into(),
                default: true,
            },
            QuerySettingDescriptorV1::Integer {
                key: "queryEngine.targetPartitions".into(),
                display_name: "Partitions".into(),
                minimum: 0,
                maximum: 64,
                default: 0,
            },
            QuerySettingDescriptorV1::Integer {
                key: "queryEngine.executorThreads".into(),
                display_name: "Executor threads".into(),
                minimum: 1,
                maximum: 16,
                default: 1,
            },
            QuerySettingDescriptorV1::Integer {
                key: "queryEngine.batchSize".into(),
                display_name: "Batch size".into(),
                minimum: 512,
                maximum: 65_536,
                default: 8_192,
            },
            QuerySettingDescriptorV1::Boolean {
                key: "queryEngine.parquetPushdownFilters".into(),
                display_name: "Pushdown".into(),
                default: false,
            },
            QuerySettingDescriptorV1::Boolean {
                key: "queryEngine.pageIndexes".into(),
                display_name: "Page indexes".into(),
                default: true,
            },
        ];
        let snapshot = freeze_query_settings(
            &declaration,
            EffectiveQueryEngine {
                memory_limit_mib: Some(512),
                disk_spill: false,
                target_partitions: 4,
                executor_threads: 2,
                batch_size: 1_024,
                plugin_settings: BTreeMap::from([("parquetPushdownFilters".to_owned(), true)]),
            },
        )
        .unwrap();
        assert_eq!(snapshot.schema, declaration.settings_schema);
        assert_eq!(snapshot.values.len(), declaration.settings.len());
        assert!(snapshot.values.contains(&QuerySettingValueV1::Integer {
            key: "queryEngine.batchSize".into(),
            value: 1_024,
        }));
        assert!(snapshot.values.contains(&QuerySettingValueV1::Integer {
            key: "queryEngine.executorThreads".into(),
            value: 2,
        }));
        let next = freeze_query_settings(&declaration, EffectiveQueryEngine::default()).unwrap();
        assert!(next.values.contains(&QuerySettingValueV1::Integer {
            key: "queryEngine.executorThreads".into(),
            value: 1,
        }));
        assert!(snapshot.values.contains(&QuerySettingValueV1::Integer {
            key: "queryEngine.executorThreads".into(),
            value: 2,
        }));
        // A plugin's switch freezes its stored value, else its declared default.
        assert!(snapshot.values.contains(&QuerySettingValueV1::Boolean {
            key: "queryEngine.parquetPushdownFilters".into(),
            value: true,
        }));
        assert!(snapshot.values.contains(&QuerySettingValueV1::Boolean {
            key: "queryEngine.pageIndexes".into(),
            value: true,
        }));
    }

    #[test]
    fn workspace_paths_focus_their_owner_and_an_occupied_window_opens_another() {
        use tauri::test::{mock_builder, mock_context, noop_assets};
        use tauri::{WebviewUrl, WebviewWindowBuilder};

        let app = mock_builder().build(mock_context(noop_assets())).unwrap();
        let _main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let state = SelectedHostState::default();
        let main = state.workbench("main").unwrap();
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();

        assert!(matches!(
            state
                .bind_local_workspace(app.handle(), "main", first.path().to_path_buf(), &NoFormats,)
                .unwrap(),
            PickWorkspaceRootResponse::BoundCaller { .. }
        ));
        let opened_window = match state
            .bind_local_workspace(
                app.handle(),
                "main",
                second.path().to_path_buf(),
                &NoFormats,
            )
            .unwrap()
        {
            PickWorkspaceRootResponse::OpenedWindow { window_id, .. } => window_id,
            _ => panic!("an occupied Window replaced its Workspace Root"),
        };
        assert_eq!(
            main.workspace().current().unwrap().unwrap().display_path,
            first.path().canonicalize().unwrap().to_string_lossy()
        );
        assert!(matches!(
            state
                .bind_local_workspace(
                    app.handle(),
                    &opened_window,
                    first.path().to_path_buf(),
                    &NoFormats,
                )
                .unwrap(),
            PickWorkspaceRootResponse::FocusedExisting { ref window_id } if window_id == "main"
        ));
    }
}
