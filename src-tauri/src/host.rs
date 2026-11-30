//! The Tauri shell: Window creation, native pickers, the application menu and
//! the command facade over the format-neutral host in `prisena-core`.

#[cfg(target_os = "macos")]
use crate::finder_open::{self, FinderOpenQueue};
use crate::job_events::{JobEventChannel, JobEventHub};
use crate::{
    application_settings_runtime, editor_windows, format_plugin_runtime, native_shell_copy,
};
use prisena_core::workspace_browser::application::{BrowserCommandKind, BrowserEventSink};
use prisena_core::workspace_browser::wire::{
    BrowserCommandReceipt, BrowserCommandRefusal, BrowserErrorCode, BrowserEvent,
    BrowserReceiptOutcome,
};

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
    SessionSourceReopenRequest, encode_framed_response,
};
use prisena_core::workspace_root::{
    SelectedWorkspaceRegistry, WorkspaceFormatRecognizer, WorkspaceRootSummary,
};
use prisena_core::{
    FormatJobTarget, HostEvidenceChunk, PrivateFormatPayload, ProcessWorkbenchRuntime,
    SelectedHostError, SessionReferenceKind, Workbench,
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

#[cfg(prisena_remote_sources)]
mod open_copy;

const OPEN_FILE_MENU_ID: &str = "prisena.file.open";
#[cfg(prisena_loopback)]
const OPEN_LOOPBACK_FILE_MENU_ID: &str = "prisena.file.open-loopback";
const OPEN_FOLDER_MENU_ID: &str = "prisena.file.open-folder";
const NEW_WINDOW_MENU_ID: &str = "prisena.file.new-window";
const OPEN_SETTINGS_MENU_ID: &str = "prisena.app.settings";
const OPEN_FILE_EVENT: &str = "prisena://native-menu/open-file";
#[cfg(prisena_loopback)]
const OPEN_LOOPBACK_FILE_EVENT: &str = "prisena://native-menu/open-loopback";
const OPEN_FOLDER_EVENT: &str = "prisena://native-menu/open-folder";
const OPEN_SETTINGS_EVENT: &str = "prisena://native-menu/open-settings";

#[derive(Clone)]
pub(crate) struct SelectedHostState {
    inner: Arc<SelectedHostStateInner>,
}

struct SelectedHostStateInner {
    process: Arc<ProcessWorkbenchRuntime>,
    // Ownership order: windows -> Workbench -> Root selection state.
    // Root preparation/I/O, native window dispatch and resource drops run outside.
    windows: Mutex<SelectedWindowRegistry>,
    next_window: AtomicU64,
    catalog_verified: AtomicBool,
    /// Every dispatched Job's event delivery, one watch per Worker connection.
    jobs: JobEventHub,
    #[cfg(target_os = "macos")]
    finder_opens: FinderOpenQueue,
}

#[derive(Default)]
struct SelectedWindowRegistry {
    workbenches: BTreeMap<String, Arc<Workbench>>,
    workspace_paths: BTreeMap<PathBuf, String>,
    pending_windows: BTreeMap<String, Arc<OnceLock<bool>>>,
}

impl Default for SelectedHostState {
    fn default() -> Self {
        Self {
            inner: Arc::new(SelectedHostStateInner {
                process: Arc::new(ProcessWorkbenchRuntime::default()),
                windows: Mutex::new(SelectedWindowRegistry::default()),
                next_window: AtomicU64::new(1),
                catalog_verified: AtomicBool::new(false),
                jobs: JobEventHub::default(),
                #[cfg(target_os = "macos")]
                finder_opens: FinderOpenQueue::default(),
            }),
        }
    }
}

impl SelectedHostState {
    #[cfg(test)]
    fn with_catalog_verified(catalog_verified: bool) -> Self {
        Self {
            inner: Arc::new(SelectedHostStateInner {
                process: Arc::new(ProcessWorkbenchRuntime::default()),
                windows: Mutex::new(SelectedWindowRegistry::default()),
                next_window: AtomicU64::new(1),
                catalog_verified: AtomicBool::new(catalog_verified),
                jobs: JobEventHub::default(),
                #[cfg(target_os = "macos")]
                finder_opens: FinderOpenQueue::default(),
            }),
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn finder_opens(&self) -> &FinderOpenQueue {
        &self.inner.finder_opens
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
    /// the watch delivers the Worker's last pushed snapshot.
    fn watch_job(
        &self,
        workbench: Arc<Workbench>,
        dispatched: &FormatDispatchResponse,
        on_event: JobEventChannel,
    ) {
        self.inner.jobs.watch(workbench, dispatched, on_event);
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
        #[cfg(target_os = "macos")]
        self.finder_opens().retire_owner(window_id);
        if let Some((workbench, detached)) = retired {
            workbench.close_browser();
            tauri::async_runtime::spawn_blocking(move || {
                drop(detached);
                let _ = workbench.shutdown();
            });
        }
    }

    fn shutdown(&self) {
        #[cfg(target_os = "macos")]
        self.finder_opens().stop();
        self.inner.process.shutdown();
        let workbenches = self
            .inner
            .windows
            .lock()
            .map(|mut windows| {
                windows.workspace_paths.clear();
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
            }
            (detached, workbench)
        };
        // Native descriptor/lease destruction must not extend the process lock scope.
        if detached.is_some() {
            workbench.remove_browser_root(root_id);
        }
        Ok(detached.is_some())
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

    #[cfg(prisena_remote_sources)]
    pub(crate) fn process(&self) -> &ProcessWorkbenchRuntime {
        &self.inner.process
    }

    #[cfg(prisena_remote_sources)]
    pub(crate) fn attach_remote_settings_fence(
        &self,
        settings: &mut prisena_core::application_settings::NativeSettings,
    ) {
        let host = Arc::downgrade(&self.inner);
        settings.fence_indeterminate_commit_with(move || {
            if let Some(inner) = host.upgrade() {
                Self { inner }.revoke_remote_settings_authority();
            }
        });
    }

    #[cfg(prisena_remote_sources)]
    pub(crate) fn revoke_remote_settings_authority(&self) {
        self.inner.process.revoke_remote_settings_authority();
        let workbenches: Vec<_> = self
            .inner
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .workbenches
            .values()
            .cloned()
            .collect();
        for workbench in workbenches {
            if let Some(browser) = workbench.existing_storage_browser() {
                browser.revoke_hdfs_settings_authority();
                browser.revoke_s3_settings_authority();
                browser.revoke_sftp_settings_authority();
                browser.revoke_ftps_settings_authority();
            }
        }
    }

    #[cfg(prisena_remote_sources)]
    pub(crate) fn bind_hdfs_workspace<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        mount: prisena_core::workspace_root::HdfsWorkspaceMount,
    ) -> Result<prisena_core::workspace_root::WorkspaceRootSummary, String> {
        self.bind_remote_workspace(window, |workspace| workspace.bind_hdfs(mount))
    }

    #[cfg(prisena_remote_sources)]
    pub(crate) fn bind_s3_workspace<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        mount: prisena_core::workspace_root::S3WorkspaceMount,
    ) -> Result<prisena_core::workspace_root::WorkspaceRootSummary, String> {
        self.bind_remote_workspace(window, |workspace| workspace.bind_s3(mount))
    }

    #[cfg(prisena_remote_sources)]
    pub(crate) fn bind_sftp_workspace<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        mount: prisena_core::workspace_root::SftpWorkspaceMount,
    ) -> Result<prisena_core::workspace_root::WorkspaceRootSummary, String> {
        self.bind_remote_workspace(window, |workspace| workspace.bind_sftp(mount))
    }

    #[cfg(prisena_remote_sources)]
    pub(crate) fn bind_ftps_workspace<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        mount: prisena_core::workspace_root::FtpsWorkspaceMount,
    ) -> Result<prisena_core::workspace_root::WorkspaceRootSummary, String> {
        self.bind_remote_workspace(window, |workspace| workspace.bind_ftps(mount))
    }

    #[cfg(prisena_remote_sources)]
    fn bind_remote_workspace<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        bind: impl FnOnce(
            &prisena_core::workspace_root::SelectedWorkspaceRegistry,
        ) -> Result<
            prisena_core::workspace_root::WorkspaceRootSummary,
            prisena_core::SelectedHostError,
        >,
    ) -> Result<prisena_core::workspace_root::WorkspaceRootSummary, String> {
        let workbench = self.source_workbench(window)?;
        let (summary, previous) = {
            let mut windows = self
                .inner
                .windows
                .lock()
                .map_err(|_| "selectedWorkspaceOwnerUnavailable".to_owned())?;
            if !windows
                .workbenches
                .get(window.label())
                .is_some_and(|owner| Arc::ptr_eq(owner, &workbench))
            {
                return Err("selectedWorkspaceOwnerUnavailable".to_owned());
            }
            let previous = workbench.workspace().current().map_err(command_error)?;
            let summary = bind(workbench.workspace()).map_err(command_error)?;
            windows
                .workspace_paths
                .retain(|_, owner| owner != window.label());
            (summary, previous)
        };
        if let Some(previous) = previous {
            workbench.remove_browser_root(&previous.root_id);
        }
        Ok(summary)
    }

    #[cfg(prisena_remote_sources)]
    pub(crate) fn reconcile_hdfs_settings(
        &self,
        previous: &prisena_core::application_settings::SettingsSnapshot,
        current: &prisena_core::application_settings::SettingsSnapshot,
    ) {
        use prisena_core::workspace_root::{HdfsConnectionBinding, HdfsWorkspaceMount};

        let workbenches: Vec<_> = self
            .inner
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .workbenches
            .values()
            .cloned()
            .collect();
        for workbench in workbenches {
            let workspace = workbench.workspace();
            let Ok(Some(root)) = workspace.current() else {
                continue;
            };
            let Ok(Some(old)) = workspace.hdfs_source(&root.root_id) else {
                continue;
            };
            match HdfsWorkspaceMount::select(current, &old.mount_id) {
                Ok(next) => {
                    let source_changed =
                        next.connection.key != old.connection.key || next.path != old.path;
                    if (source_changed
                        || next.display_name != old.display_name
                        || next.connection.display_name != old.connection.display_name)
                        && let Ok(summary) =
                            workspace.rebind_hdfs(&root.root_id, &old, next.clone())
                        && source_changed
                        && let Some(browser) = workbench.existing_storage_browser()
                    {
                        if summary.root_id == root.root_id {
                            browser.rebind_hdfs_root(&root.root_id, &next);
                        } else {
                            browser.remove_root(&root.root_id);
                        }
                    }
                }
                Err(_) => {
                    if workspace.remove(&root.root_id).unwrap_or(false)
                        && let Some(browser) = workbench.existing_storage_browser()
                    {
                        browser.remove_root(&root.root_id);
                    }
                }
            }
        }
        for record in previous.connections() {
            let Ok(old) = HdfsConnectionBinding::select(previous, &record.connection_id) else {
                continue;
            };
            match HdfsConnectionBinding::select(current, &record.connection_id) {
                Ok(next) if old.key != next.key => {
                    let _ = self.inner.process.drain_remote_storage_session(&old.key);
                    if old.key.credential_binding != next.key.credential_binding {
                        let _ = self.inner.process.forget_replaced_hdfs_binding(&old.key);
                    }
                }
                Err(_) => {
                    let _ = self
                        .inner
                        .process
                        .revoke_remote_storage_connection(&record.connection_id);
                }
                Ok(_) => {}
            }
        }
    }

    #[cfg(prisena_remote_sources)]
    pub(crate) fn reconcile_s3_settings(
        &self,
        previous: &prisena_core::application_settings::SettingsSnapshot,
        current: &prisena_core::application_settings::SettingsSnapshot,
    ) {
        use prisena_core::workspace_root::{S3ConnectionBinding, S3WorkspaceMount};

        for record in previous.connections() {
            let Ok(old) = S3ConnectionBinding::select(previous, &record.connection_id) else {
                continue;
            };
            match S3ConnectionBinding::select(current, &record.connection_id) {
                Ok(next) if old.key.credential_binding != next.key.credential_binding => {
                    let _ = self.inner.process.revoke_remote_credential_binding(
                        &old.key.connection_id,
                        &old.key.credential_binding,
                    );
                }
                Ok(next) if old.key != next.key => {
                    let _ = self.inner.process.drain_remote_storage_session(&old.key);
                }
                Err(_) => {
                    let _ = self
                        .inner
                        .process
                        .revoke_remote_storage_connection(&record.connection_id);
                }
                Ok(_) => {}
            }
        }
        let workbenches: Vec<_> = self
            .inner
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .workbenches
            .values()
            .cloned()
            .collect();
        for workbench in workbenches {
            let workspace = workbench.workspace();
            let Ok(Some(root)) = workspace.current() else {
                continue;
            };
            let Ok(Some(old)) = workspace.s3_source(&root.root_id) else {
                continue;
            };
            match S3WorkspaceMount::select(current, &old.mount_id) {
                Ok(next) => {
                    let source_changed = !next.same_source(&old);
                    if (source_changed
                        || next.display_name != old.display_name
                        || next.connection.display_name != old.connection.display_name)
                        && let Ok(summary) = workspace.rebind_s3(&root.root_id, &old, next.clone())
                        && source_changed
                        && let Some(browser) = workbench.existing_storage_browser()
                    {
                        if summary.root_id == root.root_id {
                            browser.rebind_s3_root(&root.root_id, &next);
                        } else {
                            browser.remove_root(&root.root_id);
                        }
                    }
                }
                Err(_) => {
                    if workspace.remove(&root.root_id).unwrap_or(false)
                        && let Some(browser) = workbench.existing_storage_browser()
                    {
                        browser.remove_root(&root.root_id);
                    }
                }
            }
        }
    }

    #[cfg(prisena_remote_sources)]
    pub(crate) fn reconcile_sftp_settings(
        &self,
        previous: &prisena_core::application_settings::SettingsSnapshot,
        current: &prisena_core::application_settings::SettingsSnapshot,
    ) {
        use prisena_core::workspace_root::{SftpConnectionBinding, SftpWorkspaceMount};

        for record in previous.connections() {
            let Ok(old) = SftpConnectionBinding::select(previous, &record.connection_id) else {
                continue;
            };
            match SftpConnectionBinding::select(current, &record.connection_id) {
                Ok(next) if old.key.credential_binding != next.key.credential_binding => {
                    let _ = self.inner.process.revoke_remote_credential_binding(
                        &old.key.connection_id,
                        &old.key.credential_binding,
                    );
                }
                Ok(next) if old.key.trust_epoch != next.key.trust_epoch => {
                    if let Ok(storage) = self.inner.process.storage_access() {
                        storage.revoke_session_key(&old.key);
                    }
                }
                Ok(next) if old.key != next.key => {
                    let _ = self.inner.process.drain_remote_storage_session(&old.key);
                }
                Err(_) => {
                    let _ = self
                        .inner
                        .process
                        .revoke_remote_storage_connection(&record.connection_id);
                }
                Ok(_) => {}
            }
        }
        let workbenches: Vec<_> = self
            .inner
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .workbenches
            .values()
            .cloned()
            .collect();
        for workbench in workbenches {
            let workspace = workbench.workspace();
            let Ok(Some(root)) = workspace.current() else {
                continue;
            };
            let Ok(Some(old)) = workspace.sftp_source(&root.root_id) else {
                continue;
            };
            match SftpWorkspaceMount::select(
                current,
                &old.mount_id,
                Arc::clone(&old.binding_source),
            ) {
                Ok(next) => {
                    let source_changed = !next.same_source(&old);
                    if (source_changed
                        || next.display_name != old.display_name
                        || next.connection.display_name != old.connection.display_name)
                        && let Ok(summary) =
                            workspace.rebind_sftp(&root.root_id, &old, next.clone())
                        && source_changed
                        && let Some(browser) = workbench.existing_storage_browser()
                    {
                        if summary.root_id == root.root_id {
                            browser.rebind_sftp_root(&root.root_id, &next);
                        } else {
                            workbench.remove_browser_root(&root.root_id);
                        }
                    }
                }
                Err(_) => {
                    if workspace.remove(&root.root_id).unwrap_or(false) {
                        workbench.remove_browser_root(&root.root_id);
                    }
                }
            }
        }
    }

    #[cfg(prisena_remote_sources)]
    pub(crate) fn refresh_sftp_roots(&self, connection_id: &str) {
        let workbenches: Vec<_> = self
            .inner
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .workbenches
            .values()
            .cloned()
            .collect();
        for workbench in workbenches {
            let workspace = workbench.workspace();
            if let Ok(Some(root)) = workspace.current()
                && let Ok(Some(mount)) = workspace.sftp_source(&root.root_id)
                && mount.connection.key.connection_id == connection_id
                && let Some(browser) = workbench.existing_storage_browser()
            {
                browser.rebind_sftp_root(&root.root_id, &mount);
            }
        }
    }

    #[cfg(prisena_remote_sources)]
    pub(crate) fn reconcile_ftps_settings(
        &self,
        previous: &prisena_core::application_settings::SettingsSnapshot,
        current: &prisena_core::application_settings::SettingsSnapshot,
    ) {
        use prisena_core::workspace_root::{FtpsConnectionBinding, FtpsWorkspaceMount};

        for record in previous.connections() {
            let Ok(old) = FtpsConnectionBinding::select(previous, &record.connection_id) else {
                continue;
            };
            match FtpsConnectionBinding::select(current, &record.connection_id) {
                Ok(next) if old.key.credential_binding != next.key.credential_binding => {
                    let _ = self.inner.process.revoke_remote_credential_binding(
                        &old.key.connection_id,
                        &old.key.credential_binding,
                    );
                }
                Ok(next) if old.key.trust_epoch != next.key.trust_epoch => {
                    if let Ok(storage) = self.inner.process.storage_access() {
                        storage.revoke_session_key(&old.key);
                    }
                }
                Ok(next) if old.key != next.key => {
                    let _ = self.inner.process.drain_remote_storage_session(&old.key);
                }
                Err(_) => {
                    let _ = self
                        .inner
                        .process
                        .revoke_remote_storage_connection(&record.connection_id);
                }
                Ok(_) => {}
            }
        }
        let workbenches: Vec<_> = self
            .inner
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .workbenches
            .values()
            .cloned()
            .collect();
        for workbench in workbenches {
            let workspace = workbench.workspace();
            let Ok(Some(root)) = workspace.current() else {
                continue;
            };
            let Ok(Some(old)) = workspace.ftps_source(&root.root_id) else {
                continue;
            };
            match FtpsWorkspaceMount::select(
                current,
                &old.mount_id,
                Arc::clone(&old.binding_source),
            ) {
                Ok(next) => {
                    let source_changed = !next.same_source(&old);
                    if (source_changed
                        || next.display_name != old.display_name
                        || next.connection.display_name != old.connection.display_name)
                        && workbench
                            .rebind_ftps_workspace(&root.root_id, &old, next.clone())
                            .is_ok()
                        && source_changed
                        && let Some(browser) = workbench.existing_storage_browser()
                    {
                        browser.rebind_ftps_root(&root.root_id, &next);
                    }
                }
                Err(_) => {
                    if workspace.remove(&root.root_id).unwrap_or(false) {
                        workbench.remove_browser_root(&root.root_id);
                    }
                }
            }
        }
    }

    #[cfg(prisena_remote_sources)]
    pub(crate) fn refresh_ftps_roots(&self, connection_id: &str) {
        let workbenches: Vec<_> = self
            .inner
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .workbenches
            .values()
            .cloned()
            .collect();
        for workbench in workbenches {
            let workspace = workbench.workspace();
            if let Ok(Some(root)) = workspace.current()
                && let Ok(Some(mount)) = workspace.ftps_source(&root.root_id)
                && mount.connection.key.connection_id == connection_id
                && let Some(browser) = workbench.existing_storage_browser()
            {
                browser.rebind_ftps_root(&root.root_id, &mount);
            }
        }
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
    settings: State<'_, application_settings_runtime::ApplicationSettingsState>,
    request: FormatDispatchRequest,
    on_event: JobEventChannel,
) -> Result<FormatDispatchResponse, String> {
    let diagnostic_started = crate::plugin_performance::started();
    let diagnostic_operation = match &request.target {
        FormatJobTarget::Opening { .. } => PluginPerformanceOperation::Open,
        _ => PluginPerformanceOperation::Job,
    };
    let workbench = state.workbench(window.label())?;
    let operation_key = request.operation_key;
    let target = request.target;
    let payload = private_payload(&request.private_payload)?;
    let policy = settings.frozen_worker_job_policy().await?;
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
    #[cfg(prisena_remote_sources)]
    if let Some(job) = workbench
        .reserve_open_copy(&target)
        .map_err(command_error)?
    {
        return open_copy::dispatch(open_copy::Dispatch {
            window,
            host: state.inner().clone(),
            workbench,
            job,
            selection,
            availability,
            operation_key,
            target,
            payload,
            policy,
            on_event,
        });
    }
    let owner = window.label().to_owned();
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
    let dispatch_workbench = Arc::clone(&workbench);
    let response = tauri::async_runtime::spawn_blocking(move || {
        let sequence = dispatch_workbench.prepare_job(&operation_key, &target, payload, policy)?;
        submit_prepared_job(&dispatch_workbench, sequence)
    })
    .await
    .map_err(|_| "formatPluginDispatchFailed".to_owned())?
    .map_err(command_error)?;
    state.watch_job(workbench, &response, on_event);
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
    settings: State<'_, application_settings_runtime::ApplicationSettingsState>,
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
    state.watch_job(workbench, &response, on_event);
    Ok(response)
}

#[tauri::command]
async fn dispatch_format_query<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    settings: State<'_, application_settings_runtime::ApplicationSettingsState>,
    request: FormatQueryRequest,
    on_event: JobEventChannel,
) -> Result<FormatDispatchResponse, String> {
    let diagnostic_started = crate::plugin_performance::started();
    let workbench = state.workbench(window.label())?;
    let payload = private_payload(&request.private_payload)?;
    let declaration = workbench
        .session_query_declaration(&request.function_id, &request.session_handle)
        .map_err(command_error)?;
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
    state.watch_job(workbench, &response, on_event);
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

async fn observe_browser<R: Runtime>(
    window: WebviewWindow<R>,
    state: &SelectedHostState,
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
    let browser = match workbench.storage_browser() {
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
    let preparation = {
        match browser.reserve_preparation(&document) {
            Err(refusal) => Err(refusal),
            Ok(permit) => {
                let stop = permit.stop_handle();
                let version = browser.preparation_version();
                let deadline = browser.acquisition_timeout();
                let source_browser = browser.clone();
                let source_document = document.clone();
                #[cfg(prisena_remote_sources)]
                let process = Arc::clone(&state.inner.process);
                #[cfg(prisena_remote_sources)]
                let app = window.app_handle().clone();
                let prepare = tauri::async_runtime::spawn(async move {
                    #[cfg(prisena_remote_sources)]
                    let copy_recognition = || {
                        app.try_state::<format_plugin_runtime::FormatPluginRuntime>()
                            .and_then(|plugins| plugins.captured_copy_recognition())
                    };
                    #[cfg(prisena_remote_sources)]
                    if workbench
                        .workspace()
                        .s3_source(&root)
                        .ok()
                        .flatten()
                        .is_some()
                    {
                        let storage = process
                            .storage_access()
                            .map_err(|_| browser_unavailable(BrowserErrorCode::UnknownCause))?;
                        return source_browser
                            .prepare_s3_source(workbench, source_document, root, &permit, storage)
                            .await;
                    }
                    #[cfg(prisena_remote_sources)]
                    if workbench
                        .workspace()
                        .sftp_source(&root)
                        .ok()
                        .flatten()
                        .is_some()
                    {
                        let storage = process
                            .storage_access()
                            .map_err(|_| browser_unavailable(BrowserErrorCode::UnknownCause))?;
                        return source_browser
                            .prepare_sftp_source(
                                workbench,
                                source_document,
                                root,
                                &permit,
                                storage,
                                copy_recognition(),
                            )
                            .await;
                    }
                    #[cfg(prisena_remote_sources)]
                    if workbench
                        .workspace()
                        .ftps_source(&root)
                        .ok()
                        .flatten()
                        .is_some()
                    {
                        let storage = process
                            .storage_access()
                            .map_err(|_| browser_unavailable(BrowserErrorCode::UnknownCause))?;
                        return source_browser
                            .prepare_ftps_source(
                                workbench,
                                source_document,
                                root,
                                &permit,
                                storage,
                                copy_recognition(),
                            )
                            .await;
                    }
                    #[cfg(prisena_remote_sources)]
                    if workbench
                        .workspace()
                        .hdfs_source(&root)
                        .ok()
                        .flatten()
                        .is_some()
                    {
                        let storage = process
                            .storage_access()
                            .map_err(|_| browser_unavailable(BrowserErrorCode::UnknownCause))?;
                        return source_browser
                            .prepare_hdfs_source(workbench, source_document, root, &permit, storage)
                            .await;
                    }
                    source_browser
                        .prepare_local_source(
                            workbench,
                            source_document,
                            root,
                            matches!(kind, BrowserCommandKind::Gesture),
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
    request: serde_json::Value,
    on_event: Option<tauri::ipc::JavaScriptChannelId>,
) -> Result<BrowserCommandReceipt, String> {
    Ok(observe_browser(
        window,
        &state,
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
    request: serde_json::Value,
    on_event: Option<tauri::ipc::JavaScriptChannelId>,
) -> Result<BrowserCommandReceipt, String> {
    Ok(observe_browser(
        window,
        &state,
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
    request: prisena_core::host_api::BrowserSourceRequest,
) -> Result<prisena_core::SourceAcceptance, String> {
    request
        .validate()
        .map_err(|_| "storageBrowserInvalidRequest".to_owned())?;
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
    #[cfg(prisena_remote_sources)]
    if source.is_captured_copy() {
        let consent = request
            .copy
            .ok_or_else(|| "storageBrowserInvalidRequest".to_owned())?;
        format_plugins.validate_captured_copy_source(&selected)?;
        let check = open_copy::binding_check(&window);
        return tauri::async_runtime::spawn_blocking(move || {
            guard.accept_source(|| {
                workbench
                    .accept_browser_copy_source(
                        &selected,
                        &request.open_request_id,
                        source,
                        consent,
                        check,
                    )
                    .map_err(command_error)
            })
        })
        .await
        .map_err(|_| "formatPluginSourceAcceptanceFailed".to_owned())?;
    }
    if request.copy.is_some() {
        return Err("storageBrowserInvalidRequest".to_owned());
    }
    if source.is_remote_range() {
        format_plugins.validate_range_file_source(&selected)?;
    } else {
        format_plugins.validate_local_source_shape(
            &selected,
            if source.is_directory() {
                prisena_format_plugin_host::contract::InspectionTargetShapeV1::Directory
            } else {
                prisena_format_plugin_host::contract::InspectionTargetShapeV1::File
            },
        )?;
    }
    #[cfg(prisena_remote_sources)]
    let settings = window
        .app_handle()
        .state::<application_settings_runtime::ApplicationSettingsState>()
        .startup
        .clone();
    tauri::async_runtime::spawn_blocking(move || {
        guard.accept_source(|| {
            #[cfg(prisena_remote_sources)]
            let _settings_owner = if source.is_s3() {
                let mut startup = settings.blocking_lock();
                let settings = application_settings_runtime::ready_settings(&mut startup)?;
                if settings.is_commit_indeterminate() {
                    return Err("connectionCommitIndeterminate".to_owned());
                }
                source
                    .verify_s3_open(workbench.workspace(), settings.snapshot())
                    .map_err(command_error)?;
                Some(startup)
            } else {
                None
            };
            workbench
                .accept_browser_source_qualified(&selected, &request.open_request_id, source)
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

/// Resolve the plugin for new independent work on `format_id` once, before any
/// picker, startup or queue wait: the Settings choice when it names a described
/// plugin of that format, otherwise the format's described plugin with the
/// lowest `open.order`. The frontend retains this immutable request choice and
/// all later source / Job commands independently validate its qualified
/// provider. This conveys no source authority and never launches a process.
#[tauri::command]
async fn resolve_new_plugin_operation(
    settings: State<'_, application_settings_runtime::ApplicationSettingsState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    format_id: String,
    kind: NewPluginOperationKind,
) -> Result<NewPluginOperationSelection, String> {
    let defaults = settings.plugin_defaults().await?;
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
    pick_open_source(
        window,
        state,
        format_plugins,
        request,
        crate::local_source_picker::PickedReadMode::Local,
    )
    .await
}

#[cfg(prisena_loopback)]
#[tauri::command]
async fn pick_loopback_open_source<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    request: LocalOpenSourceRequest,
) -> Result<LocalOpenSourceResponse, String> {
    if request.kind != prisena_core::host_api::LocalPickKind::File
        || request.operation_keys.len() != 1
        || !request.operation_keys.contains_key("parquet")
    {
        return Err("formatPluginSourceSelectionMismatch".into());
    }
    pick_open_source(
        window,
        state,
        format_plugins,
        request,
        crate::local_source_picker::PickedReadMode::Loopback,
    )
    .await
}

async fn pick_open_source<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    request: LocalOpenSourceRequest,
    mode: crate::local_source_picker::PickedReadMode,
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
        mode,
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
    #[cfg(prisena_remote_sources)]
    let copy_route = if matches!(
        workbench
            .session_source_access(&request.session_handle)
            .map_err(command_error)?,
        prisena_core::HostSessionSourceAccess::CapturedCopy { .. }
    ) {
        Some(
            workbench
                .session_open_operation(&request.session_handle)
                .map_err(command_error)?,
        )
    } else {
        None
    };
    let operation = request.operation_key.as_deref();
    let provider = request.worker_group_id.as_deref();
    #[cfg(prisena_remote_sources)]
    let (operation, provider) = copy_route
        .as_ref()
        .map_or((operation, provider), |(group, key)| {
            (operation.or(Some(key)), provider.or(Some(group)))
        });
    let selected = operation
        .map(|key| format_plugins.select_operation(key, provider))
        .transpose()?;
    #[cfg(prisena_remote_sources)]
    if let (Some(_), Some(selection)) = (&copy_route, &selected) {
        format_plugins.validate_captured_copy_source(selection)?;
    }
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

pub(crate) fn command_error(mut error: SelectedHostError) -> String {
    if !crate::format_plugin_runtime::developer_detail_enabled()
        && let Some(failure) = &mut error.operation_failure
    {
        failure.clear_developer_detail();
    }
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

fn new_workbench_window<R: Runtime>(
    app: &AppHandle<R>,
    host: &SelectedHostState,
) -> Option<WebviewWindow<R>> {
    let label = host.next_window_label().ok()?;
    let window = build_workbench_window(app, &label).ok()?;
    if host.workbench(&label).is_err() {
        let _ = window.close();
        return None;
    }
    Some(window)
}

#[cfg(target_os = "macos")]
fn deliver_finder_opens<R: Runtime>(app: &AppHandle<R>) {
    let host = app.state::<SelectedHostState>();
    if !host.finder_opens().delivery_is_scheduled() {
        return;
    }
    let directory = app.state::<editor_windows::EditorWindowDirectory>();
    let can_receive = |window: &WebviewWindow<R>| {
        !directory.is_owner_closing(window.label()) && host.source_workbench(window).is_ok()
    };
    let window = directory
        .focused_window_menu_target(app)
        .and_then(|(_, owner)| app.get_webview_window(&owner))
        .filter(can_receive)
        .or_else(|| app.get_webview_window("main").filter(can_receive))
        .or_else(|| {
            app.webview_windows()
                .into_values()
                .filter(can_receive)
                .min_by(|left, right| left.label().cmp(right.label()))
        })
        .or_else(|| new_workbench_window(app, &host));

    if host
        .finder_opens()
        .assign_pending(window.as_ref().map(|window| window.label()))
        && let Some(window) = window
    {
        let _ = window.unminimize();
        let _ = window.set_focus();
        let _ = app.emit_to(
            tauri::EventTarget::webview_window(window.label()),
            finder_open::PENDING_EVENT,
            (),
        );
    }
}

#[cfg(target_os = "macos")]
fn schedule_finder_open_delivery<R: Runtime>(app: &AppHandle<R>, queue: &FinderOpenQueue) {
    if queue.schedule_delivery() {
        let app = app.clone();
        // AppKit may synchronously report focus while creating or activating a
        // window. Deliver outside the event-loop callback.
        dispatch2::DispatchQueue::main().exec_async(move || deliver_finder_opens(&app));
    }
}

fn file_menu_items(opens_files: bool) -> Vec<(&'static str, &'static str, Option<&'static str>)> {
    let mut items = vec![(
        NEW_WINDOW_MENU_ID,
        native_shell_copy::NEW_WINDOW,
        Some("CmdOrCtrl+Shift+N"),
    )];
    if opens_files {
        items.push((
            OPEN_FILE_MENU_ID,
            native_shell_copy::OPEN_FILE,
            Some("CmdOrCtrl+O"),
        ));
        #[cfg(prisena_loopback)]
        items.push((
            OPEN_LOOPBACK_FILE_MENU_ID,
            native_shell_copy::OPEN_LOOPBACK_FILE,
            None,
        ));
    }
    items.extend([
        (
            OPEN_FOLDER_MENU_ID,
            native_shell_copy::OPEN_FOLDER,
            Some("CmdOrCtrl+Shift+O"),
        ),
        (
            OPEN_SETTINGS_MENU_ID,
            native_shell_copy::SETTINGS,
            Some("CmdOrCtrl+,"),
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
        .map(|(id, text, accelerator)| MenuItem::with_id(app, id, text, true, accelerator))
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
        let _ = new_workbench_window(app, &app.state::<SelectedHostState>());
        return;
    }
    let event = match id {
        OPEN_FILE_MENU_ID => OPEN_FILE_EVENT,
        #[cfg(prisena_loopback)]
        OPEN_LOOPBACK_FILE_MENU_ID => OPEN_LOOPBACK_FILE_EVENT,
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
/// Settings and Window facades. A Job's progress and
/// terminal state arrive on its dispatch's Channel, not through a command.
fn application_commands<R: Runtime>() -> Box<tauri::ipc::InvokeHandler<R>> {
    Box::new(tauri::generate_handler![
        crate::performance_capture::performance_capture_state,
        crate::performance_capture::control_performance_capture,
        crate::performance_capture::performance_clock_probe,
        crate::performance_capture::submit_performance_segment,
        crate::performance_capture::preview_performance_capture,
        crate::performance_capture::export_performance_capture,
        crate::worker_log::read_worker_log,
        crate::worker_log::export_worker_log,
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
        accept_browser_entry_source,
        describe_browser_selection,
        pick_local_open_source,
        #[cfg(target_os = "macos")]
        finder_open::next_finder_open,
        #[cfg(target_os = "macos")]
        finder_open::claim_finder_open,
        #[cfg(prisena_loopback)]
        pick_loopback_open_source,
        cancel_local_open_source,
        resolve_new_plugin_operation,
        read_session_presentation,
        reopen_session_source,
        pick_local_workspace_root,
        pick_generation_directory,
        accept_published_generation_output,
        reveal_published_generation,
        get_window_workspace_root,
        storage_browser_observe,
        storage_browser_gesture,
        storage_browser_advance,
        storage_browser_receipt_received,
        storage_browser_release,
        storage_browser_ack,
        storage_browser_reset,
        remove_workspace_root,
        application_settings_runtime::read_application_settings,
        application_settings_runtime::read_local_plugin_default,
        application_settings_runtime::read_engine_options,
        application_settings_runtime::apply_application_settings_mutation,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::get_connection_registry,
        #[cfg(prisena_remote_sources)]
        crate::credential_vault::get_credential_vault,
        #[cfg(prisena_remote_sources)]
        crate::credential_vault::manage_credential_vault,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::apply_connection_mutation,
        #[cfg(all(prisena_remote_sources, target_os = "macos"))]
        application_settings_runtime::connections::hdfs_configuration::pick_hdfs_configuration,
        #[cfg(all(prisena_remote_sources, target_os = "macos"))]
        application_settings_runtime::connections::hdfs_keytab::save_hdfs_keytab,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::recover_connection_registry,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::hdfs::open_hdfs_mounted_root,
        #[cfg(all(prisena_remote_sources, target_os = "macos"))]
        application_settings_runtime::connections::s3::open_s3_mounted_root,
        #[cfg(all(prisena_remote_sources, target_os = "macos"))]
        application_settings_runtime::connections::s3::save_s3_credential,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::sftp::open_sftp_mounted_root,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::sftp::check_sftp_mounted_root,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::sftp::save_sftp_credential,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::sftp::read_sftp_trust,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::sftp::check_sftp_connection,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::sftp::confirm_sftp_host_key,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::sftp::dismiss_sftp_host_key,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::ftps::save_ftps_credential,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::ftps::open_ftps_mounted_root,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::ftps::check_ftps_mounted_root,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::ftps::read_ftps_trust,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::ftps::check_ftps_connection,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::ftps::confirm_ftps_certificate,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::ftps::dismiss_ftps_certificate,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::hdfs::check_hdfs_connection,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::hdfs::check_hdfs_mounted_root,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::hdfs::cancel_hdfs_check,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::portable::export_connection_settings,
        #[cfg(prisena_remote_sources)]
        application_settings_runtime::connections::portable::import_connection_settings,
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
    let _ = format_plugins.shutdown();
}

fn finish_terminal_exit(event: &tauri::RunEvent, shutdown: impl FnOnce()) {
    if matches!(event, tauri::RunEvent::Exit) {
        shutdown();
    }
}

pub fn run() {
    let format_plugins = format_plugin_runtime::FormatPluginRuntime::initialize();
    #[cfg(target_os = "macos")]
    let opens_local_parquet = format_plugins.opens_local_parquet_files();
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
        .setup(move |app| {
            #[cfg(prisena_remote_sources)]
            {
                let process = Arc::clone(&setup_host.inner.process);
                tauri::async_runtime::spawn_blocking(move || {
                    let _ = process.initialize_capture_store();
                });
            }
            application_settings_runtime::install_application_settings(app)
                .map_err(std::io::Error::other)?;
            crate::workbench_state::install_workbench_state(app);
            crate::performance_capture::install(app.handle().clone());
            let registry = app.state::<application_settings_runtime::ApplicationSettingsState>();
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
                #[cfg(prisena_remote_sources)]
                if let Some(settings) =
                    webview.try_state::<application_settings_runtime::ApplicationSettingsState>()
                {
                    settings.hdfs_checks.retire_window(webview.label());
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
                if !editor_windows::is_editor_window_label(window.label()) {
                    window_plugins.cancel_owner(window.label());
                    window_host.retire_window(window.label());
                }
                #[cfg(prisena_remote_sources)]
                if let Some(settings) =
                    app.try_state::<application_settings_runtime::ApplicationSettingsState>()
                {
                    settings.hdfs_checks.retire_window(window.label());
                }
                crate::performance_capture::retire_owner(window.label());
                crate::performance_capture::refresh_gates();
            }
        })
        .invoke_handler(format_plugin_runtime::guard_invoke_handler(
            application_commands::<tauri::Wry>(),
        ))
        .build(tauri::generate_context!())
        .expect("error while building the Selected Worker host")
        .run(move |app, event| {
            #[cfg(target_os = "macos")]
            match &event {
                tauri::RunEvent::Ready => {
                    shutdown_host.finder_opens().mark_ready();
                    schedule_finder_open_delivery(app, shutdown_host.finder_opens());
                }
                tauri::RunEvent::Opened { urls } if opens_local_parquet => {
                    shutdown_host.finder_opens().receive(urls);
                    schedule_finder_open_delivery(app, shutdown_host.finder_opens());
                }
                _ => {}
            }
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

    #[test]
    fn workspace_commands_keep_window_ownership_after_root_path_rename() {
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
            let peer = state.workbench("peer").unwrap();
            let directory = tempfile::tempdir().unwrap();
            let selected = directory.path().join("selected");
            std::fs::create_dir(&selected).unwrap();
            let root = main
                .workspace()
                .bind_local(selected.clone(), &NoFormats)
                .unwrap();
            let peer_root = peer
                .workspace()
                .bind_local(directory.path().to_owned(), &NoFormats)
                .unwrap();
            std::fs::rename(selected, directory.path().join("renamed")).unwrap();
            // This command is the native selection projection, not a path liveness probe.
            assert_eq!(
                get_window_workspace_root(window.clone(), window.state()).unwrap(),
                Some(root.clone())
            );
            if retire {
                state.retire_window("main");
            } else {
                assert!(
                    tauri::async_runtime::block_on(remove_workspace_root(
                        window.clone(),
                        window.state(),
                        root.root_id,
                    ))
                    .unwrap()
                );
            }
            assert!(main.workspace().current().unwrap().is_none());
            assert_eq!(peer.workspace().current().unwrap(), Some(peer_root));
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

    fn check_pending_bind(outcome: PendingCreation) {
        use std::sync::mpsc;
        use std::time::Duration;
        // Only the shutdown outcome resets the process-wide picker registry.
        let _serial = matches!(outcome, PendingCreation::Shutdown)
            .then(crate::local_source_picker::serial_test_guard);
        let (app, state, _occupied) = occupied_workspace();
        let local = tempfile::tempdir().unwrap();
        let binding = local.path().to_owned();
        let (entered, started) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let creating = state.clone();
        let first_binding = binding.clone();
        let handle = app.handle().clone();
        let creation = std::thread::spawn(move || {
            creating.bind_local_workspace_with(&handle, "main", first_binding, &NoFormats, |id| {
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
        // synchronous bind called by the async local picker command.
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
                .send(duplicate_state.bind_local_workspace_with(
                    &handle,
                    "main",
                    binding,
                    &NoFormats,
                    |id| build_workbench_window(&handle, id),
                ))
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
            "pending bind blocked Tokio's only worker: outcome={outcome:?}"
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
    fn pending_local_binds_keep_the_tokio_worker_available() {
        check_pending_bind(PendingCreation::Ready);
    }

    #[test]
    fn failed_pending_local_binds_retry_window_creation() {
        check_pending_bind(PendingCreation::Failed);
    }

    #[test]
    fn pending_local_binds_refuse_publication_after_shutdown() {
        check_pending_bind(PendingCreation::Shutdown);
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
    fn native_file_menu_offers_open_file_only_for_a_file_target() {
        for opens_files in [true, false] {
            let ids = file_menu_items(opens_files)
                .into_iter()
                .map(|(id, _, _)| id)
                .collect::<Vec<_>>();
            assert_eq!(ids.contains(&OPEN_FILE_MENU_ID), opens_files);
            assert_eq!(
                ids.contains(&"prisena.file.open-loopback"),
                opens_files && cfg!(prisena_loopback)
            );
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
                    file.iter().all(|(_, _, owned)| *owned != Some(accelerator)),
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
