// Format-neutral Selected Worker Cohort facade. Concrete format commands are
// intentionally absent: every worker call crosses `dispatch_format_operation`.

mod format_plugin_runtime;
#[cfg(target_os = "macos")]
mod macos_credential_sheet;
#[cfg(target_os = "macos")]
mod macos_keychain;
mod selected_connection_runtime;
mod workspace_webview;

use std::collections::BTreeMap;
use std::fs::File;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use prisena_core::workspace_root::{
    WorkspaceEntryPage, WorkspaceEntryRecognitionBatch, WorkspaceRootSummary,
};
use prisena_core::{
    FormatOperationAuthority, FormatOperationDisposition, FormatOperationTarget,
    PrivateFormatPayload, ProcessWorkbenchRuntime, SelectedHostError, Workbench,
    default_operation_budget,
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
    workbenches: Mutex<BTreeMap<String, Arc<Workbench>>>,
    next_window: AtomicU64,
}

impl Default for SelectedHostState {
    fn default() -> Self {
        Self {
            inner: Arc::new(SelectedHostStateInner {
                process: Arc::new(ProcessWorkbenchRuntime::default()),
                workbenches: Mutex::new(BTreeMap::new()),
                next_window: AtomicU64::new(1),
            }),
        }
    }
}

impl SelectedHostState {
    fn workbench(&self, window_id: &str) -> Result<Arc<Workbench>, String> {
        let mut workbenches = self
            .inner
            .workbenches
            .lock()
            .map_err(|_| "selectedHostStateUnavailable".to_owned())?;
        if let Some(workbench) = workbenches.get(window_id) {
            return Ok(Arc::clone(workbench));
        }
        let workbench = Arc::new(
            self.inner
                .process
                .create_workbench(window_id)
                .map_err(command_error)?,
        );
        workbenches.insert(window_id.into(), Arc::clone(&workbench));
        Ok(workbench)
    }

    fn remove_window(&self, window_id: &str) {
        if let Ok(mut workbenches) = self.inner.workbenches.lock() {
            workbenches.remove(window_id);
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
    private_payload_json: String,
    accounting: prisena_format_plugin_host::contract::OperationAccountingV1,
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
            if payload
                .as_ref()
                .is_none_or(|payload| serde_json::from_str::<serde_json::Value>(payload).is_ok()) =>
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
            .set_title("Open a format target")
            .blocking_pick_file()
    })
    .await
    .map_err(|_| "formatPluginPickerFailed".to_owned())?;
    let Some(path) = selected else { return Ok(None) };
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
    let session_id = published.session_id;
    let private_payload_json = match String::from_utf8(published.private_payload.into_bytes()) {
        Ok(payload) if serde_json::from_str::<serde_json::Value>(&payload).is_ok() => payload,
        _ => {
            let close_workbench = Arc::clone(&workbench);
            let close_session_id = session_id.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                close_workbench.close_session(&close_session_id)
            })
            .await;
            return Err("formatPluginPrivateResponseInvalid".to_owned());
        }
    };
    Ok(FormatOpenPublicationResponse {
        session_id,
        private_payload_json,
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

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum PickWorkspaceRootResponse {
    Canceled,
    BoundCaller { root: WorkspaceRootSummary },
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
            .set_title("Open Workspace Folder")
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
    let workbench = state.workbench(window.label())?;
    let root = workbench
        .workspace()
        .bind_local(path, format_plugins.inner())
        .map_err(command_error)?;
    Ok(PickWorkspaceRootResponse::BoundCaller { root })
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
    state
        .workbench(window.label())?
        .workspace()
        .remove(&root_id)
        .map_err(command_error)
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
    workbench
        .workspace()
        .remove(&root.root_id)
        .map_err(command_error)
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
);

#[tauri::command]
fn new_workbench_window<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, SelectedHostState>,
) -> Result<String, String> {
    let label = state.next_window_label()?;
    build_workbench_window(&app, &label).map_err(|_| "selectedWindowCreateFailed".to_owned())?;
    state.workbench(&label)?;
    Ok(label)
}

#[tauri::command]
fn close_workbench_window<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, SelectedHostState>,
) -> Result<(), String> {
    state.remove_window(window.label());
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
        .title("Prisena — Selected Worker Prototype")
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
    let file = menu
        .items()?
        .into_iter()
        .find_map(|item| match item {
            MenuItemKind::Submenu(menu) if menu.text().ok().as_deref() == Some("File") => Some(menu),
            _ => None,
        });
    let file = match file {
        Some(file) => file,
        None => {
            let file = Submenu::new(app, "File", true)?;
            menu.insert(&file, usize::from(cfg!(target_os = "macos")))?;
            file
        }
    };
    let open_file = MenuItem::with_id(app, OPEN_FILE_MENU_ID, "Open File…", true, Some("CmdOrCtrl+O"))?;
    let open_folder = MenuItem::with_id(
        app,
        OPEN_FOLDER_MENU_ID,
        "Open Folder…",
        true,
        Some("CmdOrCtrl+Shift+O"),
    )?;
    let new_window = MenuItem::with_id(
        app,
        NEW_WINDOW_MENU_ID,
        "New Window",
        true,
        Some("CmdOrCtrl+Shift+N"),
    )?;
    let settings = MenuItem::with_id(
        app,
        OPEN_SETTINGS_MENU_ID,
        "Settings…",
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
            && build_workbench_window(app, &label).is_ok()
        {
            let _ = state.workbench(&label);
        }
        return;
    }
    let event = match id {
        OPEN_FILE_MENU_ID => OPEN_FILE_EVENT,
        OPEN_FOLDER_MENU_ID => OPEN_FOLDER_EVENT,
        OPEN_SETTINGS_MENU_ID => OPEN_SETTINGS_EVENT,
        _ => return,
    };
    if let Some(window) = app.webview_windows().values().find(|window| window.is_focused().unwrap_or(false)) {
        let _ = window.emit(event, ());
    }
}

pub fn run() {
    let format_plugins = format_plugin_runtime::FormatPluginRuntime::initialize();
    let format_shutdown = format_plugins.clone();
    let host = SelectedHostState::default();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(format_plugins)
        .manage(host.clone())
        .setup(move |app| {
            selected_connection_runtime::install_application_registry(app);
            build_workbench_window(app.handle(), "main")?;
            host.workbench("main").map_err(std::io::Error::other)?;
            Ok(())
        })
        .menu(application_menu)
        .on_menu_event(|app, event| dispatch_menu(app, event.id().as_ref()))
        .invoke_handler({
            let commands: Box<tauri::ipc::InvokeHandler<tauri::Wry>> =
                Box::new(tauri::generate_handler![
                    format_plugin_runtime::get_format_plugin_startup,
                    dispatch_format_operation,
                    begin_local_format_open,
                    commit_format_open,
                    abort_format_open,
                    close_format_session,
                    pick_local_workspace_root,
                    get_window_workspace_root,
                    list_workspace_entries,
                    recognize_workspace_entries,
                    remove_workspace_root,
                    close_workspace_path,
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
                tauri::async_runtime::spawn(async move {
                    let terminal = shutdown.clone();
                    let _ = tauri::async_runtime::spawn_blocking(move || terminal.shutdown()).await;
                    shutdown.ensure_shutdown_terminal();
                    app.exit(code.unwrap_or(0));
                });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
