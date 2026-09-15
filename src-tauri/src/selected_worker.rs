// Format-neutral Selected Worker Cohort facade. Concrete format commands are
// intentionally absent: every worker call crosses `dispatch_format_operation`.

mod format_plugin_runtime;
#[cfg(target_os = "macos")]
mod macos_credential_sheet;
#[cfg(target_os = "macos")]
mod macos_keychain;
mod native_shell_copy;
mod selected_connection_runtime;
mod workspace_webview;

use std::collections::BTreeMap;
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use prisena_core::workspace_root::{
    SelectedWorkspaceRegistry, WorkspaceEntryPage, WorkspaceEntryRecognitionBatch,
    WorkspaceFormatRecognizer, WorkspaceRootSummary,
};
use prisena_core::{
    FormatOperationAuthority, FormatOperationDisposition, FormatOperationTarget,
    FormatWorkerRegistry, PrivateFormatPayload, ProcessWorkbenchRuntime, SelectedHostError,
    Workbench, default_operation_budget,
};
use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, Runtime, State, WebviewUrl, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

const OPEN_FILE_MENU_ID: &str = "prisena.file.open";
const OPEN_FOLDER_MENU_ID: &str = "prisena.file.open-folder";
const NEW_WINDOW_MENU_ID: &str = "prisena.file.new-window";
const OPEN_SETTINGS_MENU_ID: &str = "prisena.app.settings";
const OPEN_FILE_EVENT: &str = "prisena://native-menu/open-file";
const OPEN_FOLDER_EVENT: &str = "prisena://native-menu/open-folder";
const OPEN_SETTINGS_EVENT: &str = "prisena://native-menu/open-settings";

#[derive(Clone)]
struct SelectedHostState {
    inner: Arc<SelectedHostStateInner>,
}

struct SelectedHostStateInner {
    process: Arc<ProcessWorkbenchRuntime>,
    windows: Mutex<SelectedWindowRegistry>,
    next_window: AtomicU64,
}

#[derive(Default)]
struct SelectedWindowRegistry {
    workbenches: BTreeMap<String, Arc<Workbench>>,
    workspace_paths: BTreeMap<PathBuf, String>,
}

impl Default for SelectedHostState {
    fn default() -> Self {
        Self {
            inner: Arc::new(SelectedHostStateInner {
                process: Arc::new(ProcessWorkbenchRuntime::default()),
                windows: Mutex::new(SelectedWindowRegistry::default()),
                next_window: AtomicU64::new(1),
            }),
        }
    }
}

impl SelectedHostState {
    fn with_worker_connections(
        connections: Vec<(String, Arc<prisena_format_plugin_host::WorkerConnection>)>,
    ) -> Result<Self, SelectedHostError> {
        let workers = Arc::new(FormatWorkerRegistry::default());
        for (worker_group_id, connection) in connections {
            workers.register_connection(worker_group_id, connection)?;
        }
        Ok(Self {
            inner: Arc::new(SelectedHostStateInner {
                process: Arc::new(ProcessWorkbenchRuntime::new(workers)),
                windows: Mutex::new(SelectedWindowRegistry::default()),
                next_window: AtomicU64::new(1),
            }),
        })
    }

    fn workbench(&self, window_id: &str) -> Result<Arc<Workbench>, String> {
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

    fn retire_window(&self, window_id: &str) {
        let workbench = self.inner.windows.lock().ok().and_then(|mut windows| {
            windows
                .workspace_paths
                .retain(|_, owner| owner != window_id);
            windows.workbenches.remove(window_id)
        });
        if let Some(workbench) = workbench {
            tauri::async_runtime::spawn_blocking(move || {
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
                std::mem::take(&mut windows.workbenches)
                    .into_values()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for workbench in workbenches {
            let _ = workbench.shutdown();
        }
    }

    fn release_workspace(&self, window_id: &str) {
        if let Ok(mut windows) = self.inner.windows.lock() {
            windows
                .workspace_paths
                .retain(|_, owner| owner != window_id);
        }
    }

    fn bind_local_workspace<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        caller_window_id: &str,
        selected_path: PathBuf,
        recognizer: &dyn WorkspaceFormatRecognizer,
    ) -> Result<PickWorkspaceRootResponse, String> {
        let canonical = SelectedWorkspaceRegistry::canonical_local_path(&selected_path)
            .map_err(command_error)?;
        let mut windows = self
            .inner
            .windows
            .lock()
            .map_err(|_| "selectedHostStateUnavailable".to_owned())?;
        if let Some(owner) = windows.workspace_paths.get(&canonical).cloned() {
            let owner_window = app
                .get_webview_window(&owner)
                .ok_or_else(|| "selectedWorkspaceOwnerUnavailable".to_owned())?;
            owner_window
                .set_focus()
                .map_err(|_| "selectedWorkspaceFocusFailed".to_owned())?;
            return Ok(PickWorkspaceRootResponse::FocusedExisting { window_id: owner });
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
                .bind_local(canonical.clone(), recognizer)
                .map_err(command_error)?;
            windows
                .workspace_paths
                .insert(canonical, caller_window_id.into());
            return Ok(PickWorkspaceRootResponse::BoundCaller { root });
        }

        let window_id = self.next_window_label()?;
        let window = build_workbench_window(app, &window_id)
            .map_err(|_| "selectedWindowCreateFailed".to_owned())?;
        let workbench = match self.inner.process.create_workbench(&window_id) {
            Ok(workbench) => Arc::new(workbench),
            Err(error) => {
                drop(windows);
                let _ = window.close();
                return Err(command_error(error));
            }
        };
        let root = match workbench
            .workspace()
            .bind_local(canonical.clone(), recognizer)
            .map_err(command_error)
        {
            Ok(root) => root,
            Err(error) => {
                drop(windows);
                let _ = window.close();
                return Err(error);
            }
        };
        windows.workbenches.insert(window_id.clone(), workbench);
        windows.workspace_paths.insert(canonical, window_id.clone());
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FormatOperationCommandRequest {
    operation_key: String,
    target: FormatOperationTarget,
    private_payload_json: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FormatOperationCommandResponse {
    disposition: FormatOperationDisposition,
    #[serde(skip_serializing_if = "Option::is_none")]
    private_payload_json: Option<String>,
    progress: Vec<prisena_core::FormatOperationProgress>,
    accounting: prisena_format_plugin_host::contract::OperationAccountingV1,
    #[serde(skip_serializing_if = "Option::is_none")]
    run_id: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FormatOpenPublicationResponse {
    session_id: String,
    accounting: prisena_format_plugin_host::contract::OperationAccountingV1,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PreparedFormatOpenResponse {
    private_payload_json: String,
}

#[tauri::command]
async fn dispatch_format_operation<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    request: FormatOperationCommandRequest,
) -> Result<FormatOperationCommandResponse, String> {
    let workbench = state.workbench(window.label())?;
    let descriptor = workbench
        .process_worker_registry()
        .operation_descriptor(&request.operation_key)
        .ok_or_else(|| "formatPluginOperationUnavailable".to_owned())?;
    format_plugins
        .require_function(&descriptor.function_id)
        .map_err(str::to_owned)?;
    serde_json::from_str::<serde_json::Value>(&request.private_payload_json)
        .map_err(|_| "formatPluginPrivatePayloadInvalid".to_owned())?;
    let payload = PrivateFormatPayload::new(request.private_payload_json.into_bytes())
        .map_err(command_error)?;
    let operation_key = request.operation_key;
    let target = request.target;
    let dispatch_workbench = Arc::clone(&workbench);
    let result = tauri::async_runtime::spawn_blocking(move || {
        dispatch_workbench.dispatch_operation(&operation_key, &target, payload)
    })
    .await
    .map_err(|_| "formatPluginDispatchFailed".to_owned())?
    .map_err(command_error)?;
    let run_id = result.run_id;
    let private_payload_json = result
        .private_payload
        .map(PrivateFormatPayload::into_bytes)
        .map(String::from_utf8)
        .transpose();
    let private_payload_json = match private_payload_json {
        Ok(payload)
            if payload.as_ref().is_none_or(|payload| {
                serde_json::from_str::<serde_json::Value>(payload).is_ok()
            }) =>
        {
            payload
        }
        _ => {
            if let Some(run_id) = &run_id {
                let _ = workbench.discard_run(run_id);
            }
            return Err("formatPluginPrivateResponseInvalid".to_owned());
        }
    };
    Ok(FormatOperationCommandResponse {
        disposition: result.disposition,
        private_payload_json,
        progress: result.progress,
        accounting: result.accounting,
        run_id,
    })
}

#[tauri::command]
async fn begin_local_format_open<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    operation_key: String,
) -> Result<Option<String>, String> {
    let workbench = state.workbench(window.label())?;
    let descriptor = workbench
        .process_worker_registry()
        .operation_descriptor(&operation_key)
        .ok_or_else(|| "formatPluginOperationUnavailable".to_owned())?;
    if descriptor.class != prisena_format_plugin_host::contract::OperationClassV1::Open {
        return Err("formatPluginOperationClassMismatch".into());
    }
    format_plugins
        .require_function(&descriptor.function_id)
        .map_err(str::to_owned)?;
    let app = window.app_handle().clone();
    let parent = window.clone();
    let selected = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_parent(&parent)
            .set_title(native_shell_copy::OPEN_FORMAT_TARGET)
            .blocking_pick_file()
    })
    .await
    .map_err(|_| "formatPluginPickerFailed".to_owned())?;
    let Some(path) = selected else {
        return Ok(None);
    };
    let path = path
        .into_path()
        .map_err(|_| "formatPluginPickerNonLocal".to_owned())?;
    let file = File::open(path).map_err(|_| "formatPluginSourceUnavailable".to_owned())?;
    let authority = FormatOperationAuthority::default()
        .with_local_file(file)
        .map_err(command_error)?;
    workbench
        .accept_open(
            &descriptor.worker_group_id,
            default_operation_budget(),
            authority,
        )
        .map(Some)
        .map_err(command_error)
}

#[tauri::command]
async fn read_prepared_format_open<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    open_request_id: String,
) -> Result<PreparedFormatOpenResponse, String> {
    let workbench = state.workbench(window.label())?;
    tauri::async_runtime::spawn_blocking(move || {
        let prepared = workbench
            .prepared_open(&open_request_id)
            .map_err(command_error)?;
        let private_payload_json = match String::from_utf8(prepared.private_payload.into_bytes()) {
            Ok(payload) if serde_json::from_str::<serde_json::Value>(&payload).is_ok() => payload,
            _ => {
                let _ = workbench.abort_open(&open_request_id);
                return Err("formatPluginPrivateResponseInvalid".to_owned());
            }
        };
        Ok(PreparedFormatOpenResponse {
            private_payload_json,
        })
    })
    .await
    .map_err(|_| "formatPluginPreparedOpenReadFailed".to_owned())?
}

#[tauri::command]
async fn commit_format_open<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    open_request_id: String,
) -> Result<FormatOpenPublicationResponse, String> {
    let workbench = state.workbench(window.label())?;
    let commit_workbench = Arc::clone(&workbench);
    let published = tauri::async_runtime::spawn_blocking(move || {
        commit_workbench.commit_open(&open_request_id)
    })
    .await
    .map_err(|_| "formatPluginCommitFailed".to_owned())?
    .map_err(command_error)?;
    Ok(FormatOpenPublicationResponse {
        session_id: published.session_id,
        accounting: published.accounting,
    })
}

#[tauri::command]
async fn abort_format_open<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    open_request_id: String,
) -> Result<bool, String> {
    let workbench = state.workbench(window.label())?;
    tauri::async_runtime::spawn_blocking(move || workbench.abort_open(&open_request_id))
        .await
        .map_err(|_| "formatPluginAbortFailed".to_owned())?
        .map_err(command_error)
}

#[tauri::command]
async fn cancel_open_attempt<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    open_request_id: String,
) -> Result<bool, String> {
    abort_format_open(window, state, open_request_id).await
}

#[tauri::command]
async fn cancel_open_request<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    open_request_id: String,
) -> Result<&'static str, String> {
    Ok(
        if abort_format_open(window, state, open_request_id).await? {
            "accepted"
        } else {
            "notRegistered"
        },
    )
}

#[tauri::command]
async fn close_format_session<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    session_id: String,
) -> Result<bool, String> {
    let workbench = state.workbench(window.label())?;
    tauri::async_runtime::spawn_blocking(move || workbench.close_session(&session_id))
        .await
        .map_err(|_| "formatPluginSessionCloseFailed".to_owned())?
        .map_err(command_error)
}

#[tauri::command]
async fn close_inspection_session<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    session_id: String,
) -> Result<bool, String> {
    close_format_session(window, state, session_id).await
}

#[tauri::command]
fn discard_format_run<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    run_id: String,
) -> Result<bool, String> {
    state
        .workbench(window.label())?
        .discard_run(&run_id)
        .map_err(command_error)
}

#[tauri::command]
fn close_format_generation<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    generation_id: String,
) -> Result<bool, String> {
    state
        .workbench(window.label())?
        .close_generation(&generation_id)
        .map_err(command_error)
}

#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum PickWorkspaceRootResponse {
    Canceled,
    BoundCaller {
        root: WorkspaceRootSummary,
    },
    FocusedExisting {
        window_id: String,
    },
    OpenedWindow {
        window_id: String,
        root: WorkspaceRootSummary,
    },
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
    state.bind_local_workspace(
        window.app_handle(),
        window.label(),
        path,
        format_plugins.inner(),
    )
}

#[tauri::command]
fn get_window_workspace_root<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
) -> Result<Option<WorkspaceRootSummary>, String> {
    state
        .workbench(window.label())?
        .workspace()
        .current()
        .map_err(command_error)
}

#[tauri::command]
fn list_workspace_entries<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    root_id: String,
    parent_entry_id: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
) -> Result<WorkspaceEntryPage, String> {
    state
        .workbench(window.label())?
        .workspace()
        .list(
            &root_id,
            parent_entry_id.as_deref(),
            cursor.as_deref(),
            limit,
        )
        .map_err(command_error)
}

#[tauri::command]
fn recognize_workspace_entries<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    root_id: String,
    generation: u64,
    limit: Option<usize>,
) -> Result<WorkspaceEntryRecognitionBatch, String> {
    state
        .workbench(window.label())?
        .workspace()
        .recognize(&root_id, generation, limit)
        .map_err(command_error)
}

#[tauri::command]
fn remove_workspace_root<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
    root_id: String,
) -> Result<bool, String> {
    let removed = state
        .workbench(window.label())?
        .workspace()
        .remove(&root_id)
        .map_err(command_error)?;
    if removed {
        state.release_workspace(window.label());
    }
    Ok(removed)
}

#[tauri::command]
fn close_workspace_path<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
) -> Result<bool, String> {
    let workbench = state.workbench(window.label())?;
    let Some(root) = workbench.workspace().current().map_err(command_error)? else {
        return Ok(false);
    };
    let removed = workbench
        .workspace()
        .remove(&root.root_id)
        .map_err(command_error)?;
    if removed {
        state.release_workspace(window.label());
    }
    Ok(removed)
}

macro_rules! unavailable_command {
    ($($name:ident),+ $(,)?) => {
        $(
            #[tauri::command]
            async fn $name() -> Result<(), String> {
                Err("selectedWorkerHostOperationUnavailable".into())
            }
        )+
    };
}

unavailable_command!(
    discover_buckets,
    resolve_aws_bucket_region,
    check_mounted_root,
    open_mounted_root,
    activate_workspace_entry,
    get_open_attempt,
    get_open_requests,
    get_quick_look_account,
    get_workspace_window_geometry,
    present_editor_window,
    focus_workspace_window,
    close_editor_window,
    open_latest_revision,
);

#[tauri::command]
fn new_workbench_window<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, SelectedHostState>,
) -> Result<String, String> {
    let label = state.next_window_label()?;
    let window = build_workbench_window(&app, &label)
        .map_err(|_| "selectedWindowCreateFailed".to_owned())?;
    if let Err(error) = state.workbench(&label) {
        let _ = window.close();
        return Err(error);
    }
    Ok(label)
}

#[tauri::command]
fn close_workbench_window<R: Runtime>(
    window: WebviewWindow<R>,
    _state: State<'_, SelectedHostState>,
) -> Result<(), String> {
    window
        .close()
        .map_err(|_| "selectedWindowCloseFailed".to_owned())
}

fn command_error(error: SelectedHostError) -> String {
    serde_json::to_string(&error).unwrap_or_else(|_| "selectedHostFailure".into())
}

fn build_workbench_window<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
) -> tauri::Result<WebviewWindow<R>> {
    let builder = workspace_webview::workspace_webview_builder(app, label, WebviewUrl::default())
        .title(native_shell_copy::SELECTED_HOST_TITLE)
        .inner_size(1440.0, 920.0)
        .min_inner_size(1080.0, 700.0)
        .resizable(true)
        .decorations(true);
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(14.0, 17.0));
    builder.build()
}

fn application_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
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
    let open_file = MenuItem::with_id(
        app,
        OPEN_FILE_MENU_ID,
        native_shell_copy::OPEN_FILE,
        true,
        Some("CmdOrCtrl+O"),
    )?;
    let open_folder = MenuItem::with_id(
        app,
        OPEN_FOLDER_MENU_ID,
        native_shell_copy::OPEN_FOLDER,
        true,
        Some("CmdOrCtrl+Shift+O"),
    )?;
    let new_window = MenuItem::with_id(
        app,
        NEW_WINDOW_MENU_ID,
        native_shell_copy::NEW_WINDOW,
        true,
        Some("CmdOrCtrl+Shift+N"),
    )?;
    let settings = MenuItem::with_id(
        app,
        OPEN_SETTINGS_MENU_ID,
        native_shell_copy::SETTINGS,
        true,
        Some("CmdOrCtrl+,"),
    )?;
    let separator = PredefinedMenuItem::separator(app)?;
    file.prepend_items(&[&new_window, &open_file, &open_folder, &settings, &separator])?;
    Ok(menu)
}

fn dispatch_menu<R: Runtime>(app: &AppHandle<R>, id: &str) {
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
    if let Some(window) = app
        .webview_windows()
        .values()
        .find(|window| window.is_focused().unwrap_or(false))
    {
        let _ = window.emit(event, ());
    }
}

pub fn run() {
    let format_plugins = format_plugin_runtime::FormatPluginRuntime::initialize();
    let format_shutdown = format_plugins.clone();
    let host = match SelectedHostState::with_worker_connections(format_plugins.worker_connections())
    {
        Ok(host) => host,
        Err(_) => {
            format_plugins.mark_epoch_failed();
            SelectedHostState::default()
        }
    };
    let setup_host = host.clone();
    let window_host = host.clone();
    let shutdown_host = host.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(format_plugins)
        .manage(host)
        .setup(move |app| {
            selected_connection_runtime::install_application_registry(app);
            build_workbench_window(app.handle(), "main")?;
            setup_host
                .workbench("main")
                .map_err(std::io::Error::other)?;
            Ok(())
        })
        .menu(application_menu)
        .on_menu_event(|app, event| dispatch_menu(app, event.id().as_ref()))
        .on_window_event(move |window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                window_host.retire_window(window.label());
            }
        })
        .invoke_handler({
            let commands: Box<tauri::ipc::InvokeHandler<tauri::Wry>> =
                Box::new(tauri::generate_handler![
                    format_plugin_runtime::get_format_plugin_startup,
                    dispatch_format_operation,
                    begin_local_format_open,
                    read_prepared_format_open,
                    commit_format_open,
                    abort_format_open,
                    cancel_open_attempt,
                    cancel_open_request,
                    close_format_session,
                    close_inspection_session,
                    discard_format_run,
                    close_format_generation,
                    pick_local_workspace_root,
                    get_window_workspace_root,
                    list_workspace_entries,
                    recognize_workspace_entries,
                    remove_workspace_root,
                    close_workspace_path,
                    get_open_attempt,
                    get_open_requests,
                    get_quick_look_account,
                    open_mounted_root,
                    activate_workspace_entry,
                    selected_connection_runtime::read_application_settings,
                    selected_connection_runtime::read_engine_options,
                    selected_connection_runtime::apply_application_settings_mutation,
                    selected_connection_runtime::get_connection_registry,
                    selected_connection_runtime::recover_connection_registry,
                    selected_connection_runtime::apply_connection_mutation,
                    selected_connection_runtime::check_connection,
                    discover_buckets,
                    resolve_aws_bucket_region,
                    check_mounted_root,
                    selected_connection_runtime::revoke_previous_connection_revisions,
                    selected_connection_runtime::export_connection_settings,
                    selected_connection_runtime::import_connection_settings,
                    selected_connection_runtime::reset_application_settings,
                    new_workbench_window,
                    get_workspace_window_geometry,
                    present_editor_window,
                    focus_workspace_window,
                    close_editor_window,
                    open_latest_revision,
                    close_workbench_window,
                ]);
            format_plugin_runtime::guard_invoke_handler(commands)
        })
        .build(tauri::generate_context!())
        .expect("error while building the Selected Worker host")
        .run(move |app, event| {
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
                        host.shutdown();
                        terminal.shutdown()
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
    fn generic_command_request_is_closed_and_carries_no_operation_class() {
        let request: FormatOperationCommandRequest = serde_json::from_value(serde_json::json!({
            "operationKey": "private.project",
            "target": { "kind": "session", "sessionId": "session-1" },
            "privatePayloadJson": "{}"
        }))
        .unwrap();
        assert_eq!(request.operation_key, "private.project");
        assert!(matches!(
            request.target,
            FormatOperationTarget::Session { ref session_id } if session_id == "session-1"
        ));
        assert!(
            serde_json::from_value::<FormatOperationCommandRequest>(serde_json::json!({
                "operationKey": "private.project",
                "target": { "kind": "session", "sessionId": "session-1" },
                "privatePayloadJson": "{}",
                "class": "retainedProjection"
            }))
            .is_err()
        );
    }

    #[test]
    fn progress_without_a_total_omits_the_optional_wire_field() {
        let response = FormatOperationCommandResponse {
            disposition: FormatOperationDisposition::Complete,
            private_payload_json: Some("{}".into()),
            progress: vec![prisena_core::FormatOperationProgress {
                phase: "capture".into(),
                completed: "1".into(),
                total: None,
            }],
            accounting: prisena_format_plugin_host::contract::OperationAccountingV1::zero(),
            run_id: None,
        };
        let value = serde_json::to_value(response).unwrap();
        assert_eq!(value["progress"][0]["phase"], "capture");
        assert!(value["progress"][0].get("total").is_none());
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
