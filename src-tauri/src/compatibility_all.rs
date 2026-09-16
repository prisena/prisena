// The static Compatibility Cohort's Tauri facade. Every inspection, evidence,
// and execution behavior remains in `prisena_core`; this shell retains its
// existing command and native lifecycle unchanged during migration.

#[cfg(target_os = "macos")]
mod connection_runtime;
// Connections, the settings document and Mounted Roots are implemented against
// the macOS Keychain, but their commands are registered on every platform. The
// counterpart module answers the same names with one unavailability error so
// the registered surface — and therefore the frontend's command list — does not
// depend on the platform. This is hygiene, not a portability claim.
#[cfg(not(target_os = "macos"))]
#[path = "connection_runtime_unavailable.rs"]
mod connection_runtime;
#[cfg(target_os = "macos")]
mod editor_window_configuration;
#[cfg(target_os = "macos")]
mod editor_window_presentation;
mod format_plugin_runtime;
mod generator_commands;
#[cfg(target_os = "macos")]
mod macos_credential_sheet;
#[cfg(target_os = "macos")]
mod macos_keychain;
mod native_shell_copy;
#[cfg(target_os = "macos")]
mod native_tab_drag_reveal;
#[cfg(target_os = "macos")]
mod native_window_management;
mod window_runtime;
mod workspace_webview;

use connection_runtime::ApplicationRegistryState;
#[cfg(target_os = "macos")]
use prisena_core::application_settings::PORTABLE_SETTINGS_MAX_BYTES;

#[cfg(target_os = "macos")]
use std::fs::File;
#[cfg(target_os = "macos")]
use std::io::{Read, Write};
#[cfg(target_os = "macos")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use prisena_core::avro_inspection::{
    AvroBlockDetail, AvroBlockEvidence, AvroDataPreview, AvroHeaderEvidence, AvroOverview,
    AvroPage, AvroSchemaNode,
};
use prisena_core::csv_inspection::CsvReadContract;
use prisena_core::delta_table::{
    DeltaAccountPageRequest, DeltaArenaRoot, DeltaPage, DeltaRetainedRawRequest,
    DeltaRetainedRawWindow,
};
use prisena_core::hudi_table::{
    HudiAccountPage, HudiArenaRoot, HudiPageRequest, HudiRetainedRawRequest, HudiRetainedRawWindow,
};
use prisena_core::iceberg_table::{
    IcebergAccountPageRequest, IcebergPage, IcebergRetainedValueWindow, IcebergRevisionRoot,
};
use prisena_core::orc_inspection::{
    OrcBloomEntryEvidence, OrcColumnEvidence, OrcDataPreview, OrcOverview, OrcPage,
    OrcRowIndexEntryEvidence, OrcSchemaNode, OrcStoredSample, OrcStreamDetail, OrcStreamEvidence,
    OrcStripeEvidence,
};
use prisena_core::paimon_table::{
    PaimonAccountItemLocationRequest, PaimonAccountPage, PaimonAccountPageRequest,
    PaimonCurrentRevisionRoot, PaimonManifestEntryPage, PaimonManifestPage,
    PaimonRetainedValueWindow,
};
use prisena_core::parquet_inspection::{
    ColumnChunkPage, ParquetDataPreview, ParquetPageDetail, ParquetPagePage, ParquetPreviewScope,
    RowGroupPage,
};
use prisena_core::quick_look::{QuickLookAccount, QuickLookRequest};
use prisena_core::workspace_root::{
    LocalWorkspaceRoot, WorkspaceActivationMode, WorkspaceEntryActivation, WorkspaceEntryPage,
    WorkspaceEntryRecognitionBatch,
};
use prisena_core::{
    CommandResult, FileOverview, FormatLiveReadResult, OpenAttemptSnapshot, OpenFileResponse,
    ParquetLiveReadResult, QueryResult, SessionCommandError,
};
use tauri::menu::{Menu, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, Runtime, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
#[cfg(target_os = "macos")]
use window_runtime::OpenRootDisposition;
use window_runtime::{
    CallerWorkbench, NativeWindowDirectory, OpenRootOutcome, WorkspaceWindowEventKind,
    build_workbench_window, close_editor_window, focus_workspace_window,
    get_workspace_window_geometry, present_editor_window, presenting_window_label,
};

const OPEN_FILE_MENU_ID: &str = "prisena.file.open";
const OPEN_FOLDER_MENU_ID: &str = "prisena.file.open-folder";
const NEW_WINDOW_MENU_ID: &str = "prisena.file.new-window";
const OPEN_FILE_EVENT: &str = "prisena://native-menu/open-file";
const OPEN_FOLDER_EVENT: &str = "prisena://native-menu/open-folder";
const OPEN_SETTINGS_MENU_ID: &str = "prisena.app.settings";
const OPEN_SETTINGS_EVENT: &str = "prisena://native-menu/open-settings";

struct NativeFileMenuItem {
    id: &'static str,
    label: &'static str,
    accelerator: &'static str,
    event: &'static str,
}

const NATIVE_FILE_MENU_ITEMS: [NativeFileMenuItem; 2] = [
    NativeFileMenuItem {
        id: OPEN_FILE_MENU_ID,
        label: native_shell_copy::OPEN_FILE,
        accelerator: "CmdOrCtrl+O",
        event: OPEN_FILE_EVENT,
    },
    NativeFileMenuItem {
        id: OPEN_FOLDER_MENU_ID,
        label: native_shell_copy::OPEN_FOLDER,
        accelerator: "CmdOrCtrl+Shift+O",
        event: OPEN_FOLDER_EVENT,
    },
];

fn native_file_menu_event(menu_id: &str) -> Option<&'static str> {
    NATIVE_FILE_MENU_ITEMS
        .iter()
        .find(|item| item.id == menu_id)
        .map(|item| item.event)
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct NativeFileMenuIntent {
    presenting_window: String,
}

fn dispatch_native_window_menu<R: Runtime>(app: &AppHandle<R>, menu_id: &str) {
    let directory = app.state::<NativeWindowDirectory>();
    let Some((presenting_window, owner)) = directory.focused_window_menu_target(app) else {
        return;
    };
    if menu_id == OPEN_SETTINGS_MENU_ID {
        // Settings owns no source authority; its presentation opens in the
        // actual native Window the reader used, including an Editor Window.
        let _ = app.emit_to(presenting_window, OPEN_SETTINGS_EVENT, ());
    } else if let Some(event_name) = native_file_menu_event(menu_id) {
        // Only this Workspace may open the source. It receives the native
        // presenting Window so its existing picker and Tab placement agree.
        let _ = app.emit_to(
            owner,
            event_name,
            NativeFileMenuIntent { presenting_window },
        );
    }
}

/// Extend Tauri's native desktop menu without replacing its App, Edit, View,
/// Window, or Help behavior. These items emit picker intent back to the
/// WebView; the existing Workspace actions remain the lifecycle owners.
fn application_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let menu = Menu::default(app)?;
    let mut file_menu = None;
    for item in menu.items()? {
        if let MenuItemKind::Submenu(submenu) = item
            && submenu.text()? == native_shell_copy::FILE
        {
            file_menu = Some(submenu);
            break;
        }
    }
    let file_menu = match file_menu {
        Some(file_menu) => file_menu,
        None => {
            let file_menu = Submenu::new(app, native_shell_copy::FILE, true)?;
            menu.insert(&file_menu, usize::from(cfg!(target_os = "macos")))?;
            file_menu
        }
    };
    let open_file_spec = &NATIVE_FILE_MENU_ITEMS[0];
    let open_file = MenuItem::with_id(
        app,
        open_file_spec.id,
        open_file_spec.label,
        true,
        Some(open_file_spec.accelerator),
    )?;
    let open_folder_spec = &NATIVE_FILE_MENU_ITEMS[1];
    let open_folder = MenuItem::with_id(
        app,
        open_folder_spec.id,
        open_folder_spec.label,
        true,
        Some(open_folder_spec.accelerator),
    )?;
    let new_window = MenuItem::with_id(
        app,
        NEW_WINDOW_MENU_ID,
        native_shell_copy::NEW_WINDOW,
        true,
        Some("CmdOrCtrl+Shift+N"),
    )?;
    let window_separator = PredefinedMenuItem::separator(app)?;
    let separator = PredefinedMenuItem::separator(app)?;
    file_menu.prepend_items(&[
        &new_window,
        &window_separator,
        &open_file,
        &open_folder,
        &separator,
    ])?;
    install_settings_menu_item(app, &menu, &file_menu)?;
    Ok(menu)
}

/// Places `Settings…` where the platform expects it: in the application menu
/// on macOS, right after About, and otherwise at the top of File. The item
/// carries the same accelerator the Workbench already answers.
fn install_settings_menu_item<R: Runtime>(
    app: &AppHandle<R>,
    menu: &Menu<R>,
    file_menu: &Submenu<R>,
) -> tauri::Result<()> {
    let settings = MenuItem::with_id(
        app,
        OPEN_SETTINGS_MENU_ID,
        native_shell_copy::SETTINGS,
        true,
        Some("CmdOrCtrl+,"),
    )?;
    let separator = PredefinedMenuItem::separator(app)?;

    if cfg!(target_os = "macos")
        && let Some(MenuItemKind::Submenu(app_menu)) = menu.items()?.into_iter().next()
    {
        // Index 1 lands directly under the predefined About item.
        app_menu.insert_items(&[&settings, &separator], 1)?;
        return Ok(());
    }
    file_menu.prepend_items(&[&settings, &separator])?;
    Ok(())
}

/// Run a native picker off the UI thread and normalize its result to a path.
///
/// The picker is the only thing that may introduce a path; whatever it
/// returns still goes through the kernel's own validation.
async fn pick_path<F>(
    pick: F,
    worker: &str,
    non_local_path_error: &str,
) -> CommandResult<Option<PathBuf>>
where
    F: FnOnce() -> Option<tauri_plugin_dialog::FilePath> + Send + 'static,
{
    let selected = tokio::task::spawn_blocking(pick)
        .await
        .map_err(|error| format!("{worker} failed: {error}"))?;
    let Some(selected) = selected else {
        return Ok(None);
    };
    selected
        .into_path()
        .map(Some)
        .map_err(|_| non_local_path_error.to_string())
}

/// `presenting` is the Window the picker's AppKit sheet is attached to, which
/// is the owner unless the Open was started from one of its Editor Windows.
/// It is only used to end that sheet on cancellation, so it must be the same
/// Window the dialog was given as its parent.
async fn pick_open_path<R: Runtime, F>(
    presenting: &WebviewWindow<R>,
    request: &prisena_core::OpenRequest,
    pick: F,
    worker: &str,
    non_local_path_error: &str,
) -> CommandResult<Option<PathBuf>>
where
    F: FnOnce() -> Option<tauri_plugin_dialog::FilePath> + Send + 'static,
{
    request.ensure_live()?;
    let result = pick_path(pick, worker, non_local_path_error);
    tokio::pin!(result);
    loop {
        tokio::select! {
            value=&mut result=>{if request.is_cancel_requested(){return Ok(None)}return value},
            _=tokio::time::sleep(std::time::Duration::from_millis(50))=>{
                if request.is_cancel_requested(){cancel_open_picker_sheet(presenting);}
            }
        }
    }
}

/// The Window an Open picker is presented on.
///
/// The Command Center of an Editor Window runs the action closures its
/// Workspace owner holds, so `pick_*` always arrives from the owner and the
/// sheet would otherwise open on a Window the reader is not looking at. The
/// renderer may therefore name the Window to present on, but only its own
/// registered child is honoured (ADR-0122): an unknown, stale or foreign label
/// falls back to the owner, and so does a child whose native Window has already
/// gone. Nothing about ownership moves with the sheet — the Workbench, Open
/// budget and resulting Session all stay with the caller.
fn picker_presentation_window<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    state: &NativeWindowDirectory,
    caller: &CallerWorkbench,
    presenting_window: Option<String>,
) -> WebviewWindow<R> {
    presenting_window_label(caller.label(), presenting_window.as_deref(), |label| {
        state.editor_window_owner(label)
    })
    .and_then(|label| owner_window.app_handle().get_webview_window(&label))
    .unwrap_or_else(|| owner_window.clone())
}
fn cancel_open_picker_sheet<R: Runtime>(window: &WebviewWindow<R>) {
    #[cfg(target_os = "macos")]
    {
        let owner = window.clone();
        let _ = window.run_on_main_thread(move || {
            let Ok(pointer) = owner.ns_window() else {
                return;
            };
            if pointer.is_null() {
                return;
            }
            // Only the source picker's AppKit sheet may be ended, never a credential sheet.
            let owner = unsafe { &*pointer.cast::<objc2_app_kit::NSWindow>() };
            if let Some(sheet) = owner.attachedSheet()
                && let Some(class) = objc2::runtime::AnyClass::get(c"NSOpenPanel")
            {
                let is_picker: bool = unsafe { objc2::msg_send![&*sheet,isKindOfClass:class] };
                if is_picker {
                    owner.endSheet_returnCode(&sheet, 0);
                }
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

#[cfg(target_os = "macos")]
#[derive(serde::Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum PortableSettingsExportResponse {
    Canceled,
    Exported { document_revision: u64 },
}

#[cfg(target_os = "macos")]
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RegistryReplacementResponse {
    changed: bool,
    registry: prisena_core::connection_registry::ConnectionRegistrySnapshot,
}

#[cfg(target_os = "macos")]
fn read_portable_settings_file(path: &Path) -> Result<Vec<u8>, String> {
    use rustix::fs::{FileType, Mode, OFlags};

    let descriptor = rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| "portableSettingsReadFailed".to_owned())?;
    let metadata =
        rustix::fs::fstat(&descriptor).map_err(|_| "portableSettingsReadFailed".to_owned())?;
    if !FileType::from_raw_mode(metadata.st_mode).is_file() {
        return Err("portableSettingsNotRegularFile".to_owned());
    }
    let size =
        u64::try_from(metadata.st_size).map_err(|_| "portableSettingsReadFailed".to_owned())?;
    if size > PORTABLE_SETTINGS_MAX_BYTES {
        return Err("portableSettingsTooLarge".to_owned());
    }
    let mut file = File::from(descriptor);
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    Read::by_ref(&mut file)
        .take(PORTABLE_SETTINGS_MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "portableSettingsReadFailed".to_owned())?;
    if bytes.len() as u64 > PORTABLE_SETTINGS_MAX_BYTES {
        return Err("portableSettingsTooLarge".to_owned());
    }
    Ok(bytes)
}

#[cfg(target_os = "macos")]
fn write_portable_settings_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use rustix::fs::{Mode, OFlags};

    if bytes.len() as u64 > PORTABLE_SETTINGS_MAX_BYTES {
        return Err("portableSettingsTooLarge".to_owned());
    }
    let descriptor = rustix::fs::open(
        path,
        OFlags::WRONLY | OFlags::CREATE | OFlags::TRUNC | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )
    .map_err(|_| "portableSettingsWriteFailed".to_owned())?;
    rustix::fs::fchmod(&descriptor, Mode::RUSR | Mode::WUSR)
        .map_err(|_| "portableSettingsWriteFailed".to_owned())?;
    let mut file = File::from(descriptor);
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| "portableSettingsWriteFailed".to_owned())
}

#[cfg(target_os = "macos")]
async fn finalize_registry_replacement<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    registry_state: &ApplicationRegistryState,
    mut replacement: connection_runtime::RegistryReplacement,
) -> RegistryReplacementResponse {
    if replacement.changed {
        for connection_id in &replacement.removed_connection_ids {
            registry_state
                .invalidate_connection_bucket_cursors(connection_id)
                .await;
        }
        owner_window
            .state::<NativeWindowDirectory>()
            .invalidate_mounted_roots(&replacement.removed_mount_ids)
            .await;
        if let Ok(Some(reconciled)) = registry_state.reconcile_credential_cleanup().await {
            replacement.registry = reconciled;
        }
        connection_runtime::emit_connection_registry_changed(
            owner_window,
            replacement.registry.document_revision,
        );
        if let Ok(view) = registry_state.application_settings_view().await {
            if let Some(policy) = registry_state.open_budget_policy().await {
                owner_window
                    .state::<NativeWindowDirectory>()
                    .replace_open_budget_policy(&policy)
                    .await;
            }
            owner_window
                .app_handle()
                .set_theme(connection_runtime::native_appearance(
                    view.appearance.mode.value,
                ));
            connection_runtime::emit_application_settings_changed(owner_window, &view);
        }
    }
    RegistryReplacementResponse {
        changed: replacement.changed,
        registry: replacement.registry,
    }
}

#[cfg(target_os = "macos")]
#[tauri::command]
async fn export_connection_settings<R: Runtime>(
    owner_window: WebviewWindow<R>,
    registry_state: State<'_, ApplicationRegistryState>,
) -> CommandResult<PortableSettingsExportResponse> {
    let app = owner_window.app_handle().clone();
    let picked = pick_path(
        move || {
            app.dialog()
                .file()
                .set_title("Export application settings")
                .set_file_name("prisena-settings.json")
                .add_filter("Prisena application settings", &["json"])
                .blocking_save_file()
        },
        "Connection settings export picker worker",
        "The selected export target is not a local filesystem path",
    )
    .await?;
    let Some(path) = picked else {
        return Ok(PortableSettingsExportResponse::Canceled);
    };
    let exported = registry_state.export_portable_settings().await?;
    tokio::task::spawn_blocking(move || write_portable_settings_file(&path, &exported.bytes))
        .await
        .map_err(|_| "portableSettingsWriteFailed".to_owned())??;
    Ok(PortableSettingsExportResponse::Exported {
        document_revision: exported.document_revision,
    })
}

#[cfg(target_os = "macos")]
#[tauri::command]
async fn import_connection_settings<R: Runtime>(
    owner_window: WebviewWindow<R>,
    registry_state: State<'_, ApplicationRegistryState>,
    expected_document_revision: u64,
) -> CommandResult<Option<RegistryReplacementResponse>> {
    let app = owner_window.app_handle().clone();
    let picked = pick_path(
        move || {
            app.dialog()
                .file()
                .set_title("Import application settings")
                .add_filter("Prisena application settings", &["json"])
                .blocking_pick_file()
        },
        "Connection settings import picker worker",
        "The selected import source is not a local filesystem path",
    )
    .await?;
    let Some(path) = picked else {
        return Ok(None);
    };
    let bytes = tokio::task::spawn_blocking(move || read_portable_settings_file(&path))
        .await
        .map_err(|_| "portableSettingsReadFailed".to_owned())??;
    let replacement = registry_state
        .import_portable_settings(expected_document_revision, &bytes)
        .await?;
    Ok(Some(
        finalize_registry_replacement(&owner_window, &registry_state, replacement).await,
    ))
}

#[cfg(target_os = "macos")]
#[tauri::command]
async fn reset_application_settings<R: Runtime>(
    owner_window: WebviewWindow<R>,
    registry_state: State<'_, ApplicationRegistryState>,
    expected_document_revision: u64,
) -> CommandResult<RegistryReplacementResponse> {
    let replacement = registry_state
        .reset_settings(expected_document_revision)
        .await?;
    Ok(finalize_registry_replacement(&owner_window, &registry_state, replacement).await)
}

/// The four settings and Mounted Root commands defined here are macOS-only for
/// the same reason `connection_runtime` is. They keep their registered names on
/// every platform and answer the module's single unavailability error. Each
/// declares no argument, so an ignored payload field produces that error rather
/// than a deserialization complaint about a type that does not exist here.
#[cfg(not(target_os = "macos"))]
macro_rules! connections_unavailable_command {
    ($($name:ident),+ $(,)?) => {
        $(
            #[tauri::command]
            async fn $name() -> CommandResult<()> {
                connection_runtime::unavailable().await
            }
        )+
    };
}

#[cfg(not(target_os = "macos"))]
connections_unavailable_command!(
    open_mounted_root,
    export_connection_settings,
    import_connection_settings,
    reset_application_settings,
);

#[tauri::command]
async fn pick_local_workspace_root<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    caller: CallerWorkbench,
) -> CommandResult<PickWorkspacePathResponse> {
    let app = owner_window.app_handle().clone();
    let picked = pick_path(
        move || {
            app.dialog()
                .file()
                .set_title("Add a local Workspace Root")
                .blocking_pick_folder()
        },
        "Workspace Root picker worker",
        "The selected Workspace Root is not a local filesystem path",
    )
    .await?;

    let Some(path) = picked else {
        return Ok(PickWorkspacePathResponse::Canceled);
    };
    let prepared = prisena_core::prepare_local_workspace_root(path).await?;
    Ok(
        match state
            .open_local_root(&owner_window, &caller, &prepared)
            .await?
        {
            OpenRootOutcome::BoundCaller { root } => {
                PickWorkspacePathResponse::BoundCaller { root }
            }
            OpenRootOutcome::FocusedExisting { window_id } => {
                PickWorkspacePathResponse::FocusedExisting { window_id }
            }
            OpenRootOutcome::OpenedWindow { window_id, root } => {
                PickWorkspacePathResponse::OpenedWindow { window_id, root }
            }
        },
    )
}

/// Opens one committed Mounted Root without accepting endpoint, bucket,
/// prefix, credential, object key, or target Window from the renderer.
#[cfg(target_os = "macos")]
#[tauri::command]
async fn open_mounted_root<R: Runtime>(
    owner_window: WebviewWindow<R>,
    windows: State<'_, NativeWindowDirectory>,
    caller: CallerWorkbench,
    registry: State<'_, ApplicationRegistryState>,
    mount_id: String,
    disposition: OpenRootDisposition,
) -> CommandResult<PickWorkspacePathResponse> {
    let prepared = registry.prepare_mounted_workspace_root(&mount_id).await?;
    Ok(
        match windows
            .open_mounted_root(&owner_window, &caller, &prepared, disposition)
            .await?
        {
            OpenRootOutcome::BoundCaller { root } => {
                PickWorkspacePathResponse::BoundCaller { root }
            }
            OpenRootOutcome::FocusedExisting { window_id } => {
                PickWorkspacePathResponse::FocusedExisting { window_id }
            }
            OpenRootOutcome::OpenedWindow { window_id, root } => {
                PickWorkspacePathResponse::OpenedWindow { window_id, root }
            }
        },
    )
}

#[derive(serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum PickWorkspacePathResponse {
    Canceled,
    BoundCaller {
        root: LocalWorkspaceRoot,
    },
    FocusedExisting {
        window_id: String,
    },
    OpenedWindow {
        window_id: String,
        root: LocalWorkspaceRoot,
    },
}

#[tauri::command]
async fn get_window_workspace_root(
    caller: CallerWorkbench,
) -> CommandResult<Option<LocalWorkspaceRoot>> {
    let workbench = caller.inner();
    Ok(prisena_core::current_workspace_root(workbench).await)
}

#[tauri::command]
async fn list_workspace_entries(
    caller: CallerWorkbench,
    root_id: String,
    parent_entry_id: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
) -> CommandResult<WorkspaceEntryPage> {
    let workbench = caller.inner();
    prisena_core::list_workspace_entries(workbench, root_id, parent_entry_id, cursor, limit).await
}

#[tauri::command]
async fn recognize_workspace_entries(
    caller: CallerWorkbench,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    root_id: String,
    generation: u64,
    limit: Option<usize>,
) -> CommandResult<WorkspaceEntryRecognitionBatch> {
    let workbench = caller.inner();
    prisena_core::recognize_workspace_entries_with_format_selection(
        workbench,
        root_id,
        generation,
        limit,
        prisena_core::workspace_root::ManagedFormatRecognitionSelection {
            parquet: format_plugins
                .function_selection("parquet.recognize")
                .map_err(str::to_owned)?,
            paimon: format_plugins
                .function_selection("paimon.recognize")
                .map_err(str::to_owned)?,
        },
    )
    .await
}

#[tauri::command]
async fn activate_workspace_entry(
    caller: CallerWorkbench,
    registry: State<'_, connection_runtime::ApplicationRegistryState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    root_id: String,
    entry_id: String,
    mode: WorkspaceActivationMode,
    open_request_id: Option<String>,
) -> Result<WorkspaceEntryActivation, SessionCommandError> {
    let workbench = caller.inner();
    let prepared =
        prisena_core::workspace_root::prepare_workspace_open(workbench, &root_id, &entry_id)
            .await
            .map_err(SessionCommandError::Local)?;
    if let Some(function_id) = prepared
        .startup_format_id()
        .and_then(format_plugin_runtime::open_function_id)
    {
        format_plugins
            .require_function(function_id)
            .map_err(|code| SessionCommandError::Local(code.into()))?;
    }
    let request = prisena_core::new_open_request(workbench, open_request_id)
        .map_err(SessionCommandError::Local)?;
    request.set_source_name(&prepared.source_name());
    let result = async {
        let intent = prepared.access_intent();
        request
            .admit(workbench)
            .await
            .map_err(SessionCommandError::Local)?;
        let lease = match intent {
            Some(intent) => Some(registry.reacquire_session_access(intent).await.map_err(
                |error| prisena_core::remote_open_reacquisition_error(entry_id.clone(), error),
            )?),
            None => None,
        };
        prisena_core::workspace_root::open_prepared_workspace_entry(
            workbench,
            prepared,
            mode,
            request.clone(),
            lease,
        )
        .await
    }
    .await;
    request.finish(&result).await;
    result
}

#[tauri::command]
async fn remove_workspace_root(
    caller: CallerWorkbench,
    state: State<'_, NativeWindowDirectory>,
    root_id: String,
) -> CommandResult<bool> {
    state.remove_workspace_root(&caller, root_id).await
}

/// Preferred one-path command: the invoking Window, not a renderer-supplied
/// Root identity, selects the discovery state to release.
#[tauri::command]
async fn close_workspace_path(
    caller: CallerWorkbench,
    state: State<'_, NativeWindowDirectory>,
) -> CommandResult<bool> {
    Ok(state.close_workspace_path(&caller).await)
}

#[tauri::command]
async fn pick_parquet<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    caller: CallerWorkbench,
    open_request_id: Option<String>,
    presenting_window: Option<String>,
) -> CommandResult<OpenFileResponse> {
    format_plugins
        .require_function("parquet.open")
        .map_err(str::to_owned)?;
    let app = owner_window.app_handle().clone();
    let workbench = caller.inner();
    let request = prisena_core::new_open_request(workbench, open_request_id)?;
    let picker = prisena_core::claim_open_picker(workbench)?;
    let presenting =
        picker_presentation_window(&owner_window, state.inner(), &caller, presenting_window);
    let picker_parent = presenting.clone();
    let picked = pick_open_path(
        &presenting,
        &request,
        move || {
            app.dialog()
                .file()
                .set_parent(&picker_parent)
                .set_title("Open a Parquet file")
                .add_filter("Apache Parquet", &["parquet", "pq"])
                .blocking_pick_file()
        },
        "Parquet picker worker",
        "The selected item is not a local filesystem path",
    )
    .await?;

    let Some(path) = picked else {
        request.cancel_selection().await;
        return Ok(OpenFileResponse::canceled());
    };
    drop(picker);
    let overview = prisena_core::open_parquet_file_with_request(workbench, path, request).await?;
    Ok(OpenFileResponse::opened(overview))
}

#[tauri::command]
async fn pick_orc<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    caller: CallerWorkbench,
    open_request_id: Option<String>,
    presenting_window: Option<String>,
) -> CommandResult<OpenFileResponse> {
    let app = owner_window.app_handle().clone();
    let workbench = caller.inner();
    let request = prisena_core::new_open_request(workbench, open_request_id)?;
    let picker = prisena_core::claim_open_picker(workbench)?;
    let presenting =
        picker_presentation_window(&owner_window, state.inner(), &caller, presenting_window);
    let picker_parent = presenting.clone();
    let picked = pick_open_path(
        &presenting,
        &request,
        move || {
            app.dialog()
                .file()
                .set_parent(&picker_parent)
                .set_title("Open an ORC file")
                .add_filter("Apache ORC", &["orc"])
                .blocking_pick_file()
        },
        "ORC picker worker",
        "The selected item is not a local filesystem path",
    )
    .await?;
    let Some(path) = picked else {
        request.cancel_selection().await;
        return Ok(OpenFileResponse::canceled());
    };
    drop(picker);
    let overview = prisena_core::open_orc_file_with_request(workbench, path, request).await?;
    Ok(OpenFileResponse::opened(overview))
}

#[tauri::command]
async fn pick_avro<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    caller: CallerWorkbench,
    open_request_id: Option<String>,
    presenting_window: Option<String>,
) -> CommandResult<OpenFileResponse> {
    let app = owner_window.app_handle().clone();
    let workbench = caller.inner();
    let request = prisena_core::new_open_request(workbench, open_request_id)?;
    let picker = prisena_core::claim_open_picker(workbench)?;
    let presenting =
        picker_presentation_window(&owner_window, state.inner(), &caller, presenting_window);
    let picker_parent = presenting.clone();
    let picked = pick_open_path(
        &presenting,
        &request,
        move || {
            let dialog = app
                .dialog()
                .file()
                .set_parent(&picker_parent)
                .set_title("Open an Avro OCF file");
            #[cfg(not(target_os = "macos"))]
            let dialog = dialog.add_filter("Apache Avro OCF", &["avro"]);
            dialog.blocking_pick_file()
        },
        "Avro picker worker",
        "The selected item is not a local filesystem path",
    )
    .await?;
    let Some(path) = picked else {
        request.cancel_selection().await;
        return Ok(OpenFileResponse::canceled());
    };
    drop(picker);
    let overview = prisena_core::open_avro_file_with_request(workbench, path, request).await?;
    Ok(OpenFileResponse::opened(overview))
}

#[tauri::command]
async fn pick_csv<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    caller: CallerWorkbench,
    open_request_id: Option<String>,
    presenting_window: Option<String>,
) -> CommandResult<OpenFileResponse> {
    let app = owner_window.app_handle().clone();
    let workbench = caller.inner();
    let request = prisena_core::new_open_request(workbench, open_request_id)?;
    let picker = prisena_core::claim_open_picker(workbench)?;
    let presenting =
        picker_presentation_window(&owner_window, state.inner(), &caller, presenting_window);
    let picker_parent = presenting.clone();
    let picked = pick_open_path(
        &presenting,
        &request,
        move || {
            app.dialog()
                .file()
                .set_parent(&picker_parent)
                .set_title("Open a CSV file with csv-standard-v1")
                .add_filter("CSV", &["csv"])
                .blocking_pick_file()
        },
        "CSV picker worker",
        "The selected item is not a local filesystem path",
    )
    .await?;
    let Some(path) = picked else {
        request.cancel_selection().await;
        return Ok(OpenFileResponse::canceled());
    };
    drop(picker);
    let overview = prisena_core::open_csv_file_with_request(workbench, path, request).await?;
    Ok(OpenFileResponse::opened(overview))
}

/// The picker entry point. `activate_workspace_entry` is the other: it opens a
/// table candidate the Explorer's own discovery already classified (ADR-0021's
/// amendment).
#[tauri::command]
async fn pick_paimon_table<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    caller: CallerWorkbench,
    open_request_id: Option<String>,
    presenting_window: Option<String>,
) -> CommandResult<OpenFileResponse> {
    format_plugins
        .require_function("paimon.open")
        .map_err(str::to_owned)?;
    let app = owner_window.app_handle().clone();
    let workbench = caller.inner();
    let request = prisena_core::new_open_request(workbench, open_request_id)?;
    let picker = prisena_core::claim_open_picker(workbench)?;
    let presenting =
        picker_presentation_window(&owner_window, state.inner(), &caller, presenting_window);
    let picker_parent = presenting.clone();
    let picked = pick_open_path(
        &presenting,
        &request,
        move || {
            app.dialog()
                .file()
                .set_parent(&picker_parent)
                .set_title("Open a Paimon table directory")
                .blocking_pick_folder()
        },
        "Paimon table picker worker",
        "The selected item is not a local filesystem path",
    )
    .await?;

    let Some(path) = picked else {
        request.cancel_selection().await;
        return Ok(OpenFileResponse::canceled());
    };
    drop(picker);
    let overview =
        prisena_core::open_paimon_table_directory_with_request(workbench, path, request).await?;
    Ok(OpenFileResponse::opened(overview))
}

/// The WebView supplies no path or Log Version. Local authority enters through
/// this native picker; remote authority enters only through opaque activation
/// inside an already-committed Mounted Root.
#[tauri::command]
async fn pick_delta_table<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    caller: CallerWorkbench,
    open_request_id: Option<String>,
    presenting_window: Option<String>,
) -> CommandResult<OpenFileResponse> {
    let app = owner_window.app_handle().clone();
    let workbench = caller.inner();
    let request = prisena_core::new_open_request(workbench, open_request_id)?;
    let picker = prisena_core::claim_open_picker(workbench)?;
    let presenting =
        picker_presentation_window(&owner_window, state.inner(), &caller, presenting_window);
    let picker_parent = presenting.clone();
    let picked = pick_open_path(
        &presenting,
        &request,
        move || {
            app.dialog()
                .file()
                .set_parent(&picker_parent)
                .set_title("Open a Delta table directory")
                .blocking_pick_folder()
        },
        "Delta table picker worker",
        "The selected Delta table is not a local filesystem path",
    )
    .await?;
    let Some(path) = picked else {
        request.cancel_selection().await;
        return Ok(OpenFileResponse::canceled());
    };
    drop(picker);
    let overview =
        prisena_core::open_delta_table_directory_with_request(workbench, path, request).await?;
    Ok(OpenFileResponse::opened(overview))
}

/// The WebView supplies no path or Instant; only this native folder picker (or
/// a recognized Workspace entry) introduces local Hudi authority.
#[tauri::command]
async fn pick_hudi_table<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    caller: CallerWorkbench,
    open_request_id: Option<String>,
    presenting_window: Option<String>,
) -> CommandResult<OpenFileResponse> {
    let app = owner_window.app_handle().clone();
    let workbench = caller.inner();
    let request = prisena_core::new_open_request(workbench, open_request_id)?;
    let picker = prisena_core::claim_open_picker(workbench)?;
    let presenting =
        picker_presentation_window(&owner_window, state.inner(), &caller, presenting_window);
    let picker_parent = presenting.clone();
    let picked = pick_open_path(
        &presenting,
        &request,
        move || {
            app.dialog()
                .file()
                .set_parent(&picker_parent)
                .set_title("Open a Hudi table directory")
                .blocking_pick_folder()
        },
        "Hudi table picker worker",
        "The selected Hudi table is not a local filesystem path",
    )
    .await?;
    let Some(path) = picked else {
        request.cancel_selection().await;
        return Ok(OpenFileResponse::canceled());
    };
    drop(picker);
    let overview =
        prisena_core::open_hudi_table_directory_with_request(workbench, path, request).await?;
    Ok(OpenFileResponse::opened(overview))
}

/// Two independent native choices establish Iceberg authority: first a root
/// directory, then one explicit metadata JSON inside it. The WebView supplies
/// neither path nor a Snapshot ID, and no directory listing chooses a latest
/// metadata filename.
#[tauri::command]
async fn pick_iceberg_metadata_json<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    caller: CallerWorkbench,
    open_request_id: Option<String>,
    presenting_window: Option<String>,
) -> CommandResult<OpenFileResponse> {
    let app = owner_window.app_handle().clone();
    let workbench = caller.inner();
    let request = prisena_core::new_open_request(workbench, open_request_id)?;
    let picker = prisena_core::claim_open_picker(workbench)?;
    let presenting =
        picker_presentation_window(&owner_window, state.inner(), &caller, presenting_window);
    let root_app = app.clone();
    let picker_parent = presenting.clone();
    let authorized_root = pick_open_path(
        &presenting,
        &request,
        move || {
            root_app
                .dialog()
                .file()
                .set_parent(&picker_parent)
                .set_title("Authorize an Iceberg table root")
                .blocking_pick_folder()
        },
        "Iceberg root picker worker",
        "The selected Iceberg root is not a local filesystem path",
    )
    .await?;
    let Some(authorized_root) = authorized_root else {
        request.cancel_selection().await;
        return Ok(OpenFileResponse::canceled());
    };
    let initial_directory = authorized_root.clone();
    let picker_parent = presenting.clone();
    let metadata_json = pick_open_path(
        &presenting,
        &request,
        move || {
            app.dialog()
                .file()
                .set_parent(&picker_parent)
                .set_title("Open an explicit Iceberg metadata JSON")
                .set_directory(initial_directory)
                .add_filter("Iceberg metadata JSON", &["json"])
                .blocking_pick_file()
        },
        "Iceberg metadata picker worker",
        "The selected Iceberg metadata item is not a local filesystem path",
    )
    .await?;
    let Some(metadata_json) = metadata_json else {
        request.cancel_selection().await;
        return Ok(OpenFileResponse::canceled());
    };
    drop(picker);
    let overview = prisena_core::open_iceberg_metadata_json_with_request(
        workbench,
        authorized_root,
        metadata_json,
        request,
    )
    .await?;
    Ok(OpenFileResponse::opened(overview))
}

#[tauri::command]
async fn open_latest_revision(
    caller: CallerWorkbench,
    registry: State<'_, connection_runtime::ApplicationRegistryState>,
    session_id: String,
    open_request_id: Option<String>,
) -> Result<FileOverview, SessionCommandError> {
    let workbench = caller.inner();
    let request = prisena_core::new_open_request(workbench, open_request_id)
        .map_err(SessionCommandError::Local)?;
    let result = async {
        if prisena_core::remote_session_access_intent(workbench, &session_id)
            .await
            .map_err(SessionCommandError::Local)?
            .is_some()
        {
            let prepared = prisena_core::prepare_latest_remote_open(workbench, &session_id).await?;
            request
                .admit(workbench)
                .await
                .map_err(SessionCommandError::Local)?;
            let lease = registry
                .reacquire_session_access(prepared.access_intent())
                .await
                .map_err(|error| {
                    prisena_core::remote_open_reacquisition_error(session_id.clone(), error)
                })?;
            prisena_core::open_prepared_remote_latest(workbench, prepared, lease, request.clone())
                .await
        } else {
            let prepared = prisena_core::prepare_latest_local_open(workbench, &session_id)
                .await
                .map_err(SessionCommandError::Local)?;
            prepared
                .open(workbench, request.clone())
                .await
                .map_err(SessionCommandError::Local)
        }
    }
    .await;
    request.finish(&result).await;
    result
}

#[tauri::command]
async fn get_open_requests(
    caller: CallerWorkbench,
    open_request_ids: Vec<String>,
) -> CommandResult<Vec<OpenAttemptSnapshot>> {
    prisena_core::get_open_requests(caller.inner(), open_request_ids).await
}
#[tauri::command]
async fn cancel_open_request(
    caller: CallerWorkbench,
    open_request_id: String,
) -> CommandResult<prisena_core::OpenCancelOutcome> {
    prisena_core::cancel_open_request(caller.inner(), open_request_id).await
}

#[tauri::command]
async fn get_open_attempt(
    caller: CallerWorkbench,
    open_request_id: String,
) -> CommandResult<OpenAttemptSnapshot> {
    let workbench = caller.inner();
    prisena_core::get_open_attempt(workbench, open_request_id).await
}

#[tauri::command]
async fn cancel_open_attempt(
    caller: CallerWorkbench,
    open_request_id: String,
) -> CommandResult<bool> {
    let workbench = caller.inner();
    prisena_core::cancel_open_attempt(workbench, open_request_id).await
}

#[tauri::command]
async fn close_inspection_session<R: Runtime>(
    owner_window: WebviewWindow<R>,
    caller: CallerWorkbench,
    registry: State<'_, ApplicationRegistryState>,
    session_id: String,
) -> CommandResult<bool> {
    let workbench = caller.inner();
    let closed = prisena_core::close_inspection_session(workbench, &session_id).await;
    if closed && let Ok(Some(snapshot)) = registry.reconcile_credential_cleanup().await {
        connection_runtime::emit_connection_registry_changed(
            &owner_window,
            snapshot.document_revision,
        );
    }
    Ok(closed)
}

#[tauri::command]
async fn get_row_groups(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<RowGroupPage> {
    let workbench = caller.inner();
    prisena_core::get_row_groups(workbench, session_id, file_reference, offset, limit).await
}

#[tauri::command]
async fn get_orc_schema(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<OrcPage<OrcSchemaNode>> {
    prisena_core::get_orc_schema(caller.inner(), session_id, file_reference, offset, limit).await
}

#[tauri::command]
async fn get_orc_file_overview(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
) -> CommandResult<OrcOverview> {
    prisena_core::get_orc_file_overview(caller.inner(), session_id, file_reference).await
}

#[tauri::command]
async fn get_orc_stripes(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<OrcPage<OrcStripeEvidence>> {
    prisena_core::get_orc_stripes(caller.inner(), session_id, file_reference, offset, limit).await
}

#[tauri::command]
async fn get_orc_stripe_columns(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    stripe_ordinal: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<OrcPage<OrcColumnEvidence>> {
    prisena_core::get_orc_stripe_columns(
        caller.inner(),
        session_id,
        file_reference,
        stripe_ordinal,
        offset,
        limit,
    )
    .await
}

#[tauri::command]
async fn get_orc_streams(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    stripe_ordinal: usize,
    column_id: Option<u32>,
    offset: usize,
    limit: usize,
) -> CommandResult<OrcPage<OrcStreamEvidence>> {
    prisena_core::get_orc_streams(
        caller.inner(),
        session_id,
        file_reference,
        stripe_ordinal,
        column_id,
        offset,
        limit,
    )
    .await
}

#[tauri::command]
async fn introspect_orc_stream(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    stripe_ordinal: usize,
    stream_ordinal: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<FormatLiveReadResult<OrcStreamDetail>> {
    prisena_core::introspect_orc_stream_detail(
        caller.inner(),
        session_id,
        file_reference,
        stripe_ordinal,
        stream_ordinal,
        offset,
        limit,
    )
    .await
}

#[tauri::command]
async fn get_orc_row_index_entries(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    stripe_ordinal: usize,
    stream_ordinal: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<FormatLiveReadResult<OrcPage<OrcRowIndexEntryEvidence>>> {
    prisena_core::get_orc_row_index_entries(
        caller.inner(),
        session_id,
        file_reference,
        stripe_ordinal,
        stream_ordinal,
        offset,
        limit,
    )
    .await
}

#[tauri::command]
async fn get_orc_bloom_entries(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    stripe_ordinal: usize,
    stream_ordinal: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<FormatLiveReadResult<OrcPage<OrcBloomEntryEvidence>>> {
    prisena_core::get_orc_bloom_entries(
        caller.inner(),
        session_id,
        file_reference,
        stripe_ordinal,
        stream_ordinal,
        offset,
        limit,
    )
    .await
}

#[tauri::command]
async fn get_orc_retained_value(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    stripe_ordinal: usize,
    stream_ordinal: usize,
) -> CommandResult<FormatLiveReadResult<OrcStoredSample>> {
    prisena_core::get_orc_retained_value(
        caller.inner(),
        session_id,
        file_reference,
        stripe_ordinal,
        stream_ordinal,
    )
    .await
}

#[tauri::command]
async fn preview_orc_data(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<FormatLiveReadResult<OrcDataPreview>> {
    prisena_core::preview_orc_data(caller.inner(), session_id, file_reference, offset, limit).await
}

#[tauri::command]
async fn get_avro_header(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
) -> CommandResult<AvroHeaderEvidence> {
    prisena_core::get_avro_header(caller.inner(), session_id, file_reference).await
}

#[tauri::command]
async fn get_avro_schema(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<AvroPage<AvroSchemaNode>> {
    prisena_core::get_avro_schema(caller.inner(), session_id, file_reference, offset, limit).await
}

#[tauri::command]
async fn get_avro_file_overview(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
) -> CommandResult<AvroOverview> {
    prisena_core::get_avro_file_overview(caller.inner(), session_id, file_reference).await
}

#[tauri::command]
async fn get_avro_blocks(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<AvroPage<AvroBlockEvidence>> {
    prisena_core::get_avro_blocks(caller.inner(), session_id, file_reference, offset, limit).await
}

#[tauri::command]
async fn get_avro_retained_value(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
) -> CommandResult<String> {
    prisena_core::get_avro_retained_value(caller.inner(), session_id, file_reference).await
}

#[tauri::command]
async fn preview_avro_data(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<FormatLiveReadResult<AvroDataPreview>> {
    prisena_core::preview_avro_data(caller.inner(), session_id, file_reference, offset, limit).await
}

#[tauri::command]
async fn introspect_avro_block(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    block_ordinal: usize,
) -> CommandResult<FormatLiveReadResult<AvroBlockDetail>> {
    prisena_core::introspect_avro_block(caller.inner(), session_id, file_reference, block_ordinal)
        .await
}

#[tauri::command]
async fn get_csv_contract(
    caller: CallerWorkbench,
    session_id: String,
) -> CommandResult<CsvReadContract> {
    prisena_core::get_csv_contract(caller.inner(), session_id).await
}

#[tauri::command]
async fn preview_csv_data(
    caller: CallerWorkbench,
    session_id: String,
    offset: usize,
    limit: usize,
) -> CommandResult<FormatLiveReadResult<AvroDataPreview>> {
    prisena_core::preview_csv_data(caller.inner(), session_id, offset, limit).await
}

#[tauri::command]
async fn get_column_chunks(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<ColumnChunkPage> {
    let workbench = caller.inner();
    prisena_core::get_column_chunks(
        workbench,
        session_id,
        file_reference,
        row_group,
        offset,
        limit,
    )
    .await
}

#[tauri::command]
async fn get_quick_look_account(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    request: QuickLookRequest,
) -> CommandResult<QuickLookAccount> {
    prisena_core::get_quick_look_account(caller.inner(), session_id, file_reference, request).await
}

#[tauri::command]
async fn get_parquet_pages(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    column: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetPagePage> {
    prisena_core::get_parquet_pages(
        caller.inner(),
        session_id,
        file_reference,
        row_group,
        column,
        offset,
        limit,
    )
    .await
}

#[tauri::command]
async fn get_parquet_page_detail(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    column: usize,
    page: usize,
) -> Result<ParquetLiveReadResult<ParquetPageDetail>, SessionCommandError> {
    let workbench = caller.inner();
    prisena_core::get_parquet_page_detail_with_typed_error(
        workbench,
        session_id,
        file_reference,
        row_group,
        column,
        page,
    )
    .await
}

#[tauri::command]
async fn preview_parquet_data(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: Option<String>,
    scope: ParquetPreviewScope,
    offset: usize,
    limit: usize,
) -> Result<ParquetLiveReadResult<ParquetDataPreview>, SessionCommandError> {
    let workbench = caller.inner();
    prisena_core::preview_parquet_data_with_typed_error(
        workbench,
        session_id,
        file_reference,
        scope,
        offset,
        limit,
    )
    .await
}

/// Open one of a Paimon table's data files as its own standalone Parquet
/// Target. Only a File Reference the validated walk minted can name the file,
/// so this cannot become a way to open an arbitrary path (ADR-0025).
#[tauri::command]
async fn open_paimon_data_file_as_target(
    caller: CallerWorkbench,
    registry: State<'_, connection_runtime::ApplicationRegistryState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    session_id: String,
    file_reference: String,
    open_request_id: Option<String>,
) -> Result<FileOverview, SessionCommandError> {
    let workbench = caller.inner();
    let prepared = prisena_core::prepare_member_open(workbench, &session_id, &file_reference)
        .await
        .map_err(SessionCommandError::Local)?;
    if let Some(function_id) = prepared
        .startup_format_id()
        .and_then(format_plugin_runtime::open_function_id)
    {
        format_plugins
            .require_function(function_id)
            .map_err(|code| SessionCommandError::Local(code.into()))?;
    }
    let request = prisena_core::new_open_request(workbench, open_request_id)
        .map_err(SessionCommandError::Local)?;
    request.set_source_name(&prepared.source_name());
    let result = async {
        let intent = prepared.access_intent();
        request
            .admit(workbench)
            .await
            .map_err(SessionCommandError::Local)?;
        let lease = match intent {
            // ADR-0117 moves credential resolution to *after* the queue wait,
            // which makes "the Generation expired while this member waited" a
            // routine outcome rather than an impossible one — and it is exactly
            // the outcome the typed envelope exists to turn into an unlock or
            // reconnect affordance. Flattening it to a `Debug` dump put a Rust
            // struct on the Opening Tab's failure card and offered a Retry that
            // could only fail the same way.
            Some(intent) => Some(registry.reacquire_session_access(intent).await.map_err(
                |error| prisena_core::remote_open_reacquisition_error(session_id.clone(), error),
            )?),
            None => None,
        };
        prisena_core::open_prepared_member(workbench, prepared, request.clone(), lease)
            .await
            .map_err(SessionCommandError::Local)
    }
    .await;
    request.finish(&result).await;
    result
}

#[tauri::command]
async fn get_paimon_manifests(
    caller: CallerWorkbench,
    session_id: String,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonManifestPage> {
    let workbench = caller.inner();
    prisena_core::get_paimon_manifests(workbench, session_id, offset, limit).await
}

#[tauri::command]
async fn get_paimon_current_revision_account(
    caller: CallerWorkbench,
    session_id: String,
) -> CommandResult<PaimonCurrentRevisionRoot> {
    let workbench = caller.inner();
    prisena_core::get_paimon_current_revision_account(workbench, session_id).await
}

#[tauri::command]
async fn get_paimon_account_page(
    caller: CallerWorkbench,
    session_id: String,
    request: PaimonAccountPageRequest,
) -> CommandResult<PaimonAccountPage> {
    let workbench = caller.inner();
    prisena_core::get_paimon_account_page(workbench, session_id, request).await
}

#[tauri::command]
async fn locate_paimon_account_item(
    caller: CallerWorkbench,
    session_id: String,
    request: PaimonAccountItemLocationRequest,
) -> CommandResult<PaimonAccountPage> {
    let workbench = caller.inner();
    prisena_core::locate_paimon_account_item(workbench, session_id, request).await
}

#[tauri::command]
async fn get_paimon_manifest_entries(
    caller: CallerWorkbench,
    session_id: String,
    manifest: String,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonManifestEntryPage> {
    let workbench = caller.inner();
    prisena_core::get_paimon_manifest_entries(workbench, session_id, manifest, offset, limit).await
}

#[tauri::command]
async fn get_paimon_retained_value(
    caller: CallerWorkbench,
    session_id: String,
    retained_value_reference: String,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonRetainedValueWindow> {
    let workbench = caller.inner();
    prisena_core::get_paimon_retained_value(
        workbench,
        session_id,
        retained_value_reference,
        offset,
        limit,
    )
    .await
}

#[tauri::command]
async fn get_iceberg_revision_account(
    caller: CallerWorkbench,
    session_id: String,
) -> CommandResult<IcebergRevisionRoot> {
    let workbench = caller.inner();
    prisena_core::get_iceberg_revision_account(workbench, session_id).await
}

#[tauri::command]
async fn get_iceberg_account_page(
    caller: CallerWorkbench,
    session_id: String,
    request: IcebergAccountPageRequest,
) -> CommandResult<IcebergPage> {
    let workbench = caller.inner();
    prisena_core::get_iceberg_account_page(workbench, session_id, request).await
}

#[tauri::command]
async fn get_iceberg_retained_value(
    caller: CallerWorkbench,
    session_id: String,
    value_ref: String,
    offset: usize,
    length: usize,
) -> CommandResult<IcebergRetainedValueWindow> {
    let workbench = caller.inner();
    prisena_core::get_iceberg_retained_value(workbench, session_id, value_ref, offset, length).await
}

#[tauri::command]
async fn get_delta_revision_account(
    caller: CallerWorkbench,
    session_id: String,
) -> CommandResult<DeltaArenaRoot> {
    let workbench = caller.inner();
    prisena_core::get_delta_revision_account(workbench, session_id).await
}

#[tauri::command]
async fn get_delta_account_page(
    caller: CallerWorkbench,
    session_id: String,
    request: DeltaAccountPageRequest,
) -> CommandResult<DeltaPage> {
    let workbench = caller.inner();
    prisena_core::get_delta_account_page(workbench, session_id, request).await
}

#[tauri::command]
async fn get_delta_retained_raw(
    caller: CallerWorkbench,
    session_id: String,
    request: DeltaRetainedRawRequest,
) -> CommandResult<DeltaRetainedRawWindow> {
    let workbench = caller.inner();
    prisena_core::get_delta_retained_raw(workbench, session_id, request).await
}

#[tauri::command]
async fn get_hudi_revision_account(
    caller: CallerWorkbench,
    session_id: String,
) -> CommandResult<HudiArenaRoot> {
    let workbench = caller.inner();
    prisena_core::get_hudi_revision_account(workbench, session_id).await
}

#[tauri::command]
async fn get_hudi_account_page(
    caller: CallerWorkbench,
    session_id: String,
    request: HudiPageRequest,
) -> CommandResult<HudiAccountPage> {
    let workbench = caller.inner();
    prisena_core::get_hudi_account_page(workbench, session_id, request).await
}

#[tauri::command]
async fn get_hudi_retained_raw(
    caller: CallerWorkbench,
    session_id: String,
    request: HudiRetainedRawRequest,
) -> CommandResult<HudiRetainedRawWindow> {
    let workbench = caller.inner();
    prisena_core::get_hudi_retained_raw(workbench, session_id, request).await
}

#[tauri::command]
async fn open_table_member_as_target(
    caller: CallerWorkbench,
    registry: State<'_, connection_runtime::ApplicationRegistryState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    session_id: String,
    file_reference: String,
    open_request_id: Option<String>,
) -> Result<FileOverview, SessionCommandError> {
    let workbench = caller.inner();
    let prepared = prisena_core::prepare_member_open(workbench, &session_id, &file_reference)
        .await
        .map_err(SessionCommandError::Local)?;
    if let Some(function_id) = prepared
        .startup_format_id()
        .and_then(format_plugin_runtime::open_function_id)
    {
        format_plugins
            .require_function(function_id)
            .map_err(|code| SessionCommandError::Local(code.into()))?;
    }
    let request = prisena_core::new_open_request(workbench, open_request_id)
        .map_err(SessionCommandError::Local)?;
    request.set_source_name(&prepared.source_name());
    let result = async {
        let intent = prepared.access_intent();
        request
            .admit(workbench)
            .await
            .map_err(SessionCommandError::Local)?;
        let lease = match intent {
            // ADR-0117 moves credential resolution to *after* the queue wait,
            // which makes "the Generation expired while this member waited" a
            // routine outcome rather than an impossible one — and it is exactly
            // the outcome the typed envelope exists to turn into an unlock or
            // reconnect affordance. Flattening it to a `Debug` dump put a Rust
            // struct on the Opening Tab's failure card and offered a Retry that
            // could only fail the same way.
            Some(intent) => Some(registry.reacquire_session_access(intent).await.map_err(
                |error| prisena_core::remote_open_reacquisition_error(session_id.clone(), error),
            )?),
            None => None,
        };
        prisena_core::open_prepared_member(workbench, prepared, request.clone(), lease)
            .await
            .map_err(SessionCommandError::Local)
    }
    .await;
    request.finish(&result).await;
    result
}

#[tauri::command]
async fn preview_paimon_rows(
    caller: CallerWorkbench,
    session_id: String,
    scope: prisena_core::PaimonPreviewScope,
    offset: usize,
    limit: usize,
) -> Result<prisena_core::FormatLiveReadResult<prisena_core::PaimonRowsPreview>, SessionCommandError>
{
    let workbench = caller.inner();
    prisena_core::preview_paimon_rows_with_typed_error(workbench, session_id, scope, offset, limit)
        .await
}

/// Physical File Rows for one data file, addressed by File Reference.
#[tauri::command]
async fn preview_paimon_file_rows(
    caller: CallerWorkbench,
    session_id: String,
    file_reference: String,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetLiveReadResult<ParquetDataPreview>> {
    let workbench = caller.inner();
    prisena_core::preview_paimon_file_rows(workbench, session_id, file_reference, offset, limit)
        .await
}

#[tauri::command]
async fn run_query(
    caller: CallerWorkbench,
    registry_state: State<'_, ApplicationRegistryState>,
    format_plugins: State<'_, format_plugin_runtime::FormatPluginRuntime>,
    session_id: String,
    sql: String,
    preview_rows: usize,
) -> Result<QueryResult, SessionCommandError> {
    let workbench = caller.inner();
    if let Some(function_id) = prisena_core::session_startup_format_id(workbench, &session_id)
        .await
        .map_err(SessionCommandError::Local)?
        .and_then(format_plugin_runtime::query_function_id)
    {
        format_plugins
            .require_function(function_id)
            .map_err(|code| SessionCommandError::Local(code.into()))?;
    }
    // Read once per Run, which is what makes Query Engine settings `nextRun`.
    // An unavailable registry runs on the registered defaults rather than
    // failing a query the user can otherwise execute.
    let query_engine = registry_state
        .query_engine_settings()
        .await
        .unwrap_or_default();
    if let Some(intent) = prisena_core::remote_iceberg_query_access_intent(workbench, &session_id)
        .await
        .map_err(SessionCommandError::Local)?
    {
        let fresh_lease = registry_state
            .reacquire_session_access(intent)
            .await
            .map_err(|error| {
                prisena_core::remote_query_reacquisition_error(session_id.clone(), error)
            })?;
        return prisena_core::run_remote_iceberg_query_with_settings(
            workbench,
            &session_id,
            sql,
            preview_rows,
            query_engine,
            fresh_lease,
        )
        .await;
    }
    if let Some(intent) = prisena_core::remote_delta_query_access_intent(workbench, &session_id)
        .await
        .map_err(SessionCommandError::Local)?
    {
        let fresh_lease = registry_state
            .reacquire_session_access(intent)
            .await
            .map_err(|error| {
                prisena_core::remote_query_reacquisition_error(session_id.clone(), error)
            })?;
        return prisena_core::run_remote_delta_query_with_settings(
            workbench,
            &session_id,
            sql,
            preview_rows,
            query_engine,
            fresh_lease,
        )
        .await;
    }
    if let Some(intent) = prisena_core::remote_hudi_query_access_intent(workbench, &session_id)
        .await
        .map_err(SessionCommandError::Local)?
    {
        let fresh_lease = registry_state
            .reacquire_session_access(intent)
            .await
            .map_err(|error| {
                prisena_core::remote_query_reacquisition_error(session_id.clone(), error)
            })?;
        return prisena_core::run_remote_hudi_query_with_settings(
            workbench,
            &session_id,
            sql,
            preview_rows,
            query_engine,
            fresh_lease,
        )
        .await;
    }
    prisena_core::run_query_with_settings(workbench, &session_id, sql, preview_rows, query_engine)
        .await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct NewWorkbenchWindowResponse {
    window_id: String,
}

/// Creates one blank native Window. The renderer supplies neither its identity
/// nor a Root; the first owner-scoped command lazily resolves the same empty
/// Workbench from the native Window label.
#[tauri::command]
fn new_workbench_window<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, NativeWindowDirectory>,
) -> CommandResult<NewWorkbenchWindowResponse> {
    create_workbench_window(&app, state.inner())
}

fn create_workbench_window<R: Runtime>(
    app: &AppHandle<R>,
    state: &NativeWindowDirectory,
) -> CommandResult<NewWorkbenchWindowResponse> {
    let label = state.next_native_window_label();
    build_workbench_window(app, &label)
        .map_err(|_| "Could not create a new Prisena Window".to_owned())?;
    // A label this directory just minted for a Workspace owner, so the
    // get-or-create lookup resolves the Window's own empty Workbench.
    state.workbench_for_label(&label);
    Ok(NewWorkbenchWindowResponse { window_id: label })
}

/// Releases and closes only the invoking native Window. Connection settings
/// and Mounted Root Specifications are owned elsewhere and remain intact.
#[tauri::command]
async fn close_workbench_window<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, NativeWindowDirectory>,
    registry: State<'_, connection_runtime::ApplicationRegistryState>,
) -> CommandResult<bool> {
    registry
        .invalidate_window_bucket_cursors(owner_window.label())
        .await;
    let removed = state.close_window(owner_window.label()).await;
    if removed && let Ok(Some(snapshot)) = registry.reconcile_credential_cleanup().await {
        connection_runtime::emit_connection_registry_changed(
            &owner_window,
            snapshot.document_revision,
        );
    }
    owner_window
        .close()
        .map_err(|_| "Could not close the Prisena Window".to_owned())?;
    Ok(removed)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "macos")]
    let native_credential_store = macos_keychain::native_credential_store();
    #[cfg(target_os = "macos")]
    let setup_credential_store = native_credential_store.clone();
    let format_plugins = format_plugin_runtime::FormatPluginRuntime::initialize();
    let format_commands_ready = format_plugins.commands_are_ready();
    let builder = tauri::Builder::default()
        .manage(format_plugins)
        .manage(NativeWindowDirectory::default());
    // The renderer capabilities grant no dialog command. The plugin remains a
    // Rust-only extension for the host picker commands behind the application
    // invoke guard, and a blocked startup omits even that extension.
    let builder = if format_commands_ready {
        builder.plugin(tauri_plugin_dialog::init())
    } else {
        builder
    };
    let builder = builder.on_window_event(|window, event| {
        if matches!(event, tauri::WindowEvent::Focused(true)) {
            window
                .state::<NativeWindowDirectory>()
                .emit_workspace_window_event(
                    window.app_handle(),
                    window.label(),
                    WorkspaceWindowEventKind::Focused,
                );
        }
        // ADR-0126: an Editor Window is moved by the same drag region and
        // the same permission as its Workspace owner. Under the existing
        // tear-off trace, a debug bundle started from a terminal reports
        // that the gesture reached AppKit, rate limited so a whole drag is
        // a handful of lines rather than one per step.
        #[cfg(target_os = "macos")]
        if let tauri::WindowEvent::Moved(position) = event
            && window_runtime::is_editor_window_label(window.label())
        {
            native_tab_drag_reveal::trace_editor_window_moved(window.label(), *position);
        }
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            let directory = window.state::<NativeWindowDirectory>().inner().clone();
            if let Some(workbench) = directory.pending_open_workbench(window.label()) {
                api.prevent_close();
                workbench.stop_open_admission();
                if directory.claim_open_close(window.label()) {
                    let closing_window = window.clone();
                    tauri::async_runtime::spawn(async move {
                        workbench.shutdown_opens().await;
                        let _ = closing_window.close();
                    });
                }
                return;
            }
            if directory.generator().begin_close_window(window.label()) {
                api.prevent_close();
                if directory.claim_generator_close(window.label()) {
                    let owner = window.label().to_owned();
                    let closing_window = window.clone();
                    let generator = directory.generator().clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = tauri::async_runtime::spawn_blocking(move || {
                            generator.drain_window(&owner)
                        })
                        .await;
                        let _ = closing_window.close();
                    });
                }
                return;
            }
            // Work has drained and this close is now accepted. End the
            // owned presentation windows before the Workspace disappears;
            // their renderer cannot keep an orphan window alive.
            directory.close_editor_windows(window.app_handle(), window.label());
        }
        if matches!(event, tauri::WindowEvent::Destroyed) {
            let directory = window.state::<NativeWindowDirectory>().inner().clone();
            directory.emit_workspace_window_event(
                window.app_handle(),
                window.label(),
                WorkspaceWindowEventKind::Closed,
            );
            // Both directions of the Editor Window registry: the Windows
            // this one owns, then this Window's own entry if it was itself
            // an Editor Window. Neither resolves a Workbench.
            directory.close_editor_windows(window.app_handle(), window.label());
            directory.forget_editor_window(window.label());
            directory.generator().close_window(window.label());
            // The registry is managed on every platform, so this close
            // path needs no gate of its own: off macOS the counterpart
            // holds no cursor and reports no change, leaving exactly the
            // Window release below.
            let registry = window
                .state::<connection_runtime::ApplicationRegistryState>()
                .inner()
                .clone();
            let label = window.label().to_owned();
            let app_handle = window.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                registry.invalidate_window_bucket_cursors(&label).await;
                directory.close_window(&label).await;
                if let Ok(Some(snapshot)) = registry.reconcile_credential_cleanup().await {
                    connection_runtime::emit_connection_registry_changed_from_app(
                        &app_handle,
                        snapshot.document_revision,
                    );
                }
            });
        }
    });
    #[cfg(target_os = "macos")]
    let builder = builder.manage(native_credential_store);
    // The configured `main` Window is declared with `"create": false` so the
    // popup handshake can be attached here, which makes creating it the one
    // step every platform needs. `Builder::setup` replaces any earlier hook,
    // so this is the single setup closure and the macOS-only application
    // registry install is a statement inside it. On another platform that
    // statement is removed before capture, so `setup_credential_store` is not
    // captured and does not have to exist.
    let builder = builder.setup(move |app| {
        let format_recognizer = app
            .state::<format_plugin_runtime::FormatPluginRuntime>()
            .inner()
            .clone();
        app.state::<NativeWindowDirectory>()
            .install_format_recognizer(Arc::new(format_recognizer));
        #[cfg(target_os = "macos")]
        connection_runtime::install_application_registry(app, setup_credential_store.clone());
        #[cfg(not(target_os = "macos"))]
        connection_runtime::install_application_registry(app);
        build_workbench_window(app.handle(), "main")?;
        Ok(())
    });
    builder
        .menu(application_menu)
        .on_menu_event(|app, event| {
            if !app
                .state::<format_plugin_runtime::FormatPluginRuntime>()
                .commands_are_ready()
            {
                return;
            }
            if event.id().as_ref() == NEW_WINDOW_MENU_ID {
                let _ = create_workbench_window(app, app.state::<NativeWindowDirectory>().inner());
                return;
            }
            dispatch_native_window_menu(app, event.id().as_ref());
        })
        .invoke_handler({
            let commands: Box<tauri::ipc::InvokeHandler<tauri::Wry>> =
                Box::new(tauri::generate_handler![
                    format_plugin_runtime::get_format_plugin_startup,
                    generator_commands::get_generation_state,
                    generator_commands::pick_generation_directory,
                    generator_commands::start_generation,
                    generator_commands::cancel_generation,
                    generator_commands::open_generated_target,
                    generator_commands::reveal_generation_directory,
                    pick_local_workspace_root,
                    open_mounted_root,
                    get_window_workspace_root,
                    list_workspace_entries,
                    recognize_workspace_entries,
                    activate_workspace_entry,
                    remove_workspace_root,
                    close_workspace_path,
                    pick_parquet,
                    pick_orc,
                    pick_avro,
                    pick_csv,
                    pick_paimon_table,
                    pick_delta_table,
                    pick_hudi_table,
                    pick_iceberg_metadata_json,
                    open_latest_revision,
                    get_open_attempt,
                    get_open_requests,
                    cancel_open_request,
                    cancel_open_attempt,
                    close_inspection_session,
                    get_orc_schema,
                    get_orc_file_overview,
                    get_orc_stripes,
                    get_orc_stripe_columns,
                    get_orc_streams,
                    get_orc_row_index_entries,
                    get_orc_bloom_entries,
                    get_orc_retained_value,
                    preview_orc_data,
                    introspect_orc_stream,
                    get_avro_header,
                    get_avro_schema,
                    get_avro_file_overview,
                    get_avro_blocks,
                    get_avro_retained_value,
                    preview_avro_data,
                    introspect_avro_block,
                    get_csv_contract,
                    preview_csv_data,
                    get_row_groups,
                    get_column_chunks,
                    get_parquet_pages,
                    get_parquet_page_detail,
                    get_quick_look_account,
                    preview_parquet_data,
                    get_paimon_current_revision_account,
                    get_paimon_account_page,
                    locate_paimon_account_item,
                    get_paimon_manifests,
                    get_paimon_manifest_entries,
                    get_paimon_retained_value,
                    get_iceberg_revision_account,
                    get_iceberg_account_page,
                    get_iceberg_retained_value,
                    get_delta_revision_account,
                    get_delta_account_page,
                    get_delta_retained_raw,
                    get_hudi_revision_account,
                    get_hudi_account_page,
                    get_hudi_retained_raw,
                    preview_paimon_file_rows,
                    preview_paimon_rows,
                    open_paimon_data_file_as_target,
                    open_table_member_as_target,
                    run_query,
                    new_workbench_window,
                    get_workspace_window_geometry,
                    present_editor_window,
                    focus_workspace_window,
                    close_editor_window,
                    close_workbench_window,
                    connection_runtime::get_connection_registry,
                    connection_runtime::recover_connection_registry,
                    export_connection_settings,
                    import_connection_settings,
                    reset_application_settings,
                    connection_runtime::read_application_settings,
                    connection_runtime::read_engine_options,
                    connection_runtime::apply_application_settings_mutation,
                    connection_runtime::apply_connection_mutation,
                    connection_runtime::check_connection,
                    connection_runtime::discover_buckets,
                    connection_runtime::resolve_aws_bucket_region,
                    connection_runtime::check_mounted_root,
                    connection_runtime::revoke_previous_connection_revisions
                ]);
            format_plugin_runtime::guard_invoke_handler(commands)
        })
        .build(tauri::generate_context!())
        .expect("error while building the Prisena prototype")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                let directory = app.state::<NativeWindowDirectory>().inner().clone();
                let generator = directory.generator().clone();
                let format_plugins = app
                    .state::<format_plugin_runtime::FormatPluginRuntime>()
                    .inner()
                    .clone();
                // Called for its side effect on every ExitRequested, as its own
                // contract requires: it revokes generation admission before a
                // delayed start or picker completion can arrive. Its return
                // elects a drainer only for generation work, so it can no
                // longer be the election — quitting with an Open in flight and
                // no generation running has to drain too. `claim_open_shutdown`
                // is the one latch that covers both.
                generator.begin_shutdown();
                if directory.has_pending_opens()
                    || generator.has_active_generation()
                    || format_plugins.shutdown_pending()
                {
                    api.prevent_exit();
                    if directory.claim_open_shutdown() {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let open_drain = directory.clone();
                            let _ = tauri::async_runtime::spawn(async move {
                                open_drain.shutdown_opens().await;
                            })
                            .await;
                            let _ =
                                tauri::async_runtime::spawn_blocking(move || generator.shutdown())
                                    .await;
                            let plugin_shutdown = format_plugins.clone();
                            let _ = tauri::async_runtime::spawn_blocking(move || {
                                plugin_shutdown.shutdown()
                            })
                            .await;
                            format_plugins.ensure_shutdown_terminal();
                            app.exit(code.unwrap_or(0));
                        });
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_core::Workbench;
    use serde_json::json;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[cfg(target_os = "macos")]
    #[test]
    fn portable_file_exchange_is_bounded_owner_only_and_no_follow() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let directory = tempfile::tempdir().expect("create portable exchange directory");
        let portable = directory.path().join("connections.json");
        let bytes = br#"{"format":"prisena.portable-connection-settings"}"#;
        write_portable_settings_file(&portable, bytes).expect("write one portable document");
        assert_eq!(
            read_portable_settings_file(&portable).expect("read one portable document"),
            bytes,
        );
        assert_eq!(
            std::fs::metadata(&portable)
                .expect("read export mode")
                .permissions()
                .mode()
                & 0o777,
            0o600,
        );

        let oversized = directory.path().join("oversized.json");
        File::create(&oversized)
            .and_then(|file| file.set_len(PORTABLE_SETTINGS_MAX_BYTES + 1))
            .expect("create sparse oversized import");
        assert_eq!(
            read_portable_settings_file(&oversized),
            Err("portableSettingsTooLarge".to_owned()),
        );

        let link = directory.path().join("connections-link.json");
        symlink(&portable, &link).expect("create selected symlink bait");
        assert_eq!(
            read_portable_settings_file(&link),
            Err("portableSettingsReadFailed".to_owned()),
        );
        assert_eq!(
            write_portable_settings_file(&link, b"replacement"),
            Err("portableSettingsWriteFailed".to_owned()),
        );
        assert_eq!(
            read_portable_settings_file(&portable).expect("symlink write did not alter target"),
            bytes,
        );
    }
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets};
    use tauri::webview::InvokeRequest;
    use tauri::{WebviewUrl, WebviewWindowBuilder};

    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn native_file_menu_contract_uses_fixed_picker_events() {
        assert_eq!(OPEN_FILE_MENU_ID, "prisena.file.open");
        assert_eq!(OPEN_FOLDER_MENU_ID, "prisena.file.open-folder");
        assert_eq!(
            native_file_menu_event(OPEN_FILE_MENU_ID),
            Some(OPEN_FILE_EVENT)
        );
        assert_eq!(
            native_file_menu_event(OPEN_FOLDER_MENU_ID),
            Some(OPEN_FOLDER_EVENT)
        );
        assert_eq!(native_file_menu_event("close"), None);
        assert_eq!(NATIVE_FILE_MENU_ITEMS[0].label, "Open File…");
        assert_eq!(NATIVE_FILE_MENU_ITEMS[0].accelerator, "CmdOrCtrl+O");
        assert_eq!(NATIVE_FILE_MENU_ITEMS[1].label, "Open Folder…");
        assert_eq!(NATIVE_FILE_MENU_ITEMS[1].accelerator, "CmdOrCtrl+Shift+O");
    }

    #[test]
    fn native_menus_route_to_one_focused_window_and_its_workspace() {
        use tauri::Listener;

        let directory = NativeWindowDirectory::default();
        directory.register_editor_window("prisena-editor-1".to_owned(), "main".to_owned());
        let app = mock_builder()
            .manage(directory.clone())
            .build(mock_context(noop_assets()))
            .unwrap();
        let received = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        for label in ["main", "other", "prisena-editor-1"] {
            let window = WebviewWindowBuilder::new(&app, label, WebviewUrl::default())
                .build()
                .unwrap();
            for event_name in [OPEN_FILE_EVENT, OPEN_FOLDER_EVENT, OPEN_SETTINGS_EVENT] {
                let captured = received.clone();
                window.listen(event_name, move |event| {
                    captured
                        .lock()
                        .unwrap()
                        .push((label, event_name, event.payload().to_owned()));
                });
            }
        }
        dispatch_native_window_menu(app.handle(), OPEN_FILE_MENU_ID);
        assert!(received.lock().unwrap().is_empty());
        directory.emit_workspace_window_event(
            app.handle(),
            "main",
            WorkspaceWindowEventKind::Focused,
        );
        dispatch_native_window_menu(app.handle(), OPEN_FILE_MENU_ID);
        directory.emit_workspace_window_event(
            app.handle(),
            "other",
            WorkspaceWindowEventKind::Focused,
        );
        dispatch_native_window_menu(app.handle(), OPEN_FOLDER_MENU_ID);
        directory.emit_workspace_window_event(
            app.handle(),
            "prisena-editor-1",
            WorkspaceWindowEventKind::Focused,
        );
        dispatch_native_window_menu(app.handle(), OPEN_FILE_MENU_ID);
        dispatch_native_window_menu(app.handle(), OPEN_SETTINGS_MENU_ID);
        directory.emit_workspace_window_event(
            app.handle(),
            "prisena-editor-1",
            WorkspaceWindowEventKind::Closed,
        );
        dispatch_native_window_menu(app.handle(), OPEN_FILE_MENU_ID);
        assert_eq!(
            received.lock().unwrap().as_slice(),
            [
                (
                    "main",
                    OPEN_FILE_EVENT,
                    r#"{"presentingWindow":"main"}"#.to_owned()
                ),
                (
                    "other",
                    OPEN_FOLDER_EVENT,
                    r#"{"presentingWindow":"other"}"#.to_owned()
                ),
                (
                    "main",
                    OPEN_FILE_EVENT,
                    r#"{"presentingWindow":"prisena-editor-1"}"#.to_owned()
                ),
                ("prisena-editor-1", OPEN_SETTINGS_EVENT, "null".to_owned()),
            ]
        );
        assert_eq!(directory.window_count(), 0);
    }

    fn workspace_fixture(relative: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../test-data")
            .join(relative)
    }

    /// Session setup runs through the kernel's public entry points, which is
    /// also the path a non-Tauri frontend would take.
    async fn open_demo_session(state: &Workbench) -> FileOverview {
        prisena_core::open_parquet_file(state, workspace_fixture("prisena-demo.parquet"))
            .await
            .expect("demo fixture should open")
    }

    #[test]
    fn iceberg_account_page_request_uses_camel_case_without_path_authority() {
        let request: IcebergAccountPageRequest = serde_json::from_value(serde_json::json!({
            "kind": "manifestEntries",
            "parentRef": "iceberg-0123456789abcdef01234567:manifest:0",
            "offset": 100,
            "limit": 50
        }))
        .expect("Iceberg page request wire");
        assert_eq!(
            request.parent_ref.as_deref(),
            Some("iceberg-0123456789abcdef01234567:manifest:0")
        );
        assert_eq!(request.offset, 100);
        assert_eq!(request.limit, 50);
        let wire = serde_json::json!({
            "sessionId": "session-iceberg",
            "request": {
                "kind": "manifestEntries",
                "parentRef": request.parent_ref,
                "offset": request.offset,
                "limit": request.limit
            }
        });
        assert!(wire.get("path").is_none());
        assert!(wire.get("authorizedRoot").is_none());
        assert!(wire.get("snapshotId").is_none());
        assert!(
            serde_json::from_value::<IcebergAccountPageRequest>(serde_json::json!({
                "kind": "manifestEntries",
                "parentRef": "iceberg-0123456789abcdef01234567:manifest:0",
                "offset": 100,
                "limit": 50,
                "path": "/not-authority"
            }))
            .is_err()
        );
    }

    #[test]
    fn delta_account_page_request_is_strict_camel_case_and_path_free() {
        let request: DeltaAccountPageRequest = serde_json::from_value(serde_json::json!({
            "parentRef": "delta-active-0123456789abcdef0123",
            "cursor": null,
            "limit": 50
        }))
        .expect("Delta page request wire");
        assert_eq!(request.parent_ref, "delta-active-0123456789abcdef0123");
        assert_eq!(request.limit, 50);
        assert!(request.cursor.is_none());
        for forbidden in ["path", "tableRoot", "version", "fileReference"] {
            let mut wire = serde_json::json!({
                "parentRef": "delta-active-0123456789abcdef0123",
                "cursor": null,
                "limit": 50
            });
            wire.as_object_mut()
                .unwrap()
                .insert(forbidden.to_owned(), serde_json::json!("forbidden"));
            assert!(serde_json::from_value::<DeltaAccountPageRequest>(wire).is_err());
        }
    }

    #[test]
    fn delta_raw_request_accepts_only_an_opaque_artifact_window() {
        let request: DeltaRetainedRawRequest = serde_json::from_value(serde_json::json!({
            "artifactRef": "delta-artifact-0123456789abcdef0123-0",
            "offset": 0,
            "length": 4096
        }))
        .expect("Delta raw request wire");
        assert_eq!(request.offset, 0);
        assert_eq!(request.length, 4096);
        for forbidden in ["path", "version", "byteRange"] {
            let mut wire = serde_json::json!({
                "artifactRef": "delta-artifact-0123456789abcdef0123-0",
                "offset": 0,
                "length": 4096
            });
            wire.as_object_mut()
                .unwrap()
                .insert(forbidden.to_owned(), serde_json::json!("forbidden"));
            assert!(serde_json::from_value::<DeltaRetainedRawRequest>(wire).is_err());
        }
    }

    #[test]
    fn hudi_page_and_raw_requests_are_strict_camel_case_and_path_free() {
        let page: HudiPageRequest = serde_json::from_value(serde_json::json!({
            "kind": "fileSlices",
            "parentRef": null,
            "offset": 0,
            "limit": 50
        }))
        .expect("Hudi page request wire");
        assert_eq!(page.offset, 0);
        assert_eq!(page.limit, 50);
        let raw: HudiRetainedRawRequest = serde_json::from_value(serde_json::json!({
            "valueRef": "hudi·0123456789abcdef",
            "offset": 0,
            "length": 4096
        }))
        .expect("Hudi raw request wire");
        assert_eq!(raw.offset, 0);
        assert_eq!(raw.length, 4096);
        for forbidden in ["path", "tableRoot", "instant", "objectKey"] {
            let mut page_wire = serde_json::json!({
                "kind": "fileSlices",
                "parentRef": null,
                "offset": 0,
                "limit": 50
            });
            page_wire
                .as_object_mut()
                .unwrap()
                .insert(forbidden.to_owned(), serde_json::json!("forbidden"));
            assert!(serde_json::from_value::<HudiPageRequest>(page_wire).is_err());

            let mut raw_wire = serde_json::json!({
                "valueRef": "hudi·0123456789abcdef",
                "offset": 0,
                "length": 4096
            });
            raw_wire
                .as_object_mut()
                .unwrap()
                .insert(forbidden.to_owned(), serde_json::json!("forbidden"));
            assert!(serde_json::from_value::<HudiRetainedRawRequest>(raw_wire).is_err());
        }
    }

    /// The Quick Look Account for one format-native file target, round-tripped
    /// over IPC exactly as the card asks for it.
    ///
    /// ORC and Avro are the two targets whose own layers the picture crosses
    /// without a Parquet member anywhere, so this is where the typed subject,
    /// the state of detail and the camelCase payload are proved together for
    /// them.
    #[tokio::test]
    async fn orc_and_avro_quick_look_accounts_round_trip_camel_case_payloads_over_ipc() {
        let directory = NativeWindowDirectory::default();
        let state = directory.workbench_for_label("main");
        let orc = prisena_core::open_orc_file(
            &state,
            workspace_fixture(
                "paimon/orc_append/bucket-0/data-c6910f02-789c-4d3c-98c7-426799cf1fec-0.orc",
            ),
        )
        .await
        .expect("the tracked ORC fixture should open");
        let avro = prisena_core::open_avro_file(
            &state,
            workspace_fixture(
                "paimon/avro_append/bucket-0/data-2e266fb3-7fcd-4f01-82c9-4e8cfeb446a2-0.avro",
            ),
        )
        .await
        .expect("the tracked Avro fixture should open");
        let orc_session = orc.session_id().to_string();
        let avro_session = avro.session_id().to_string();

        let app = mock_builder()
            .manage(directory)
            .manage(connection_runtime::unavailable_application_registry_for_test())
            .invoke_handler(tauri::generate_handler![get_quick_look_account])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("mock Tauri WebView should build");

        let request = |cmd: &str, body: serde_json::Value| InvokeRequest {
            cmd: cmd.to_string(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        let call = |body: serde_json::Value| {
            get_ipc_response(&webview, request("get_quick_look_account", body))
                .expect("Quick Look command should succeed")
                .deserialize::<serde_json::Value>()
                .expect("Quick Look response should deserialize")
        };

        let file = call(json!({
            "sessionId": orc_session,
            "request": { "subject": { "kind": "target" } }
        }));
        assert_eq!(file["subject"]["kind"], "target");
        assert_eq!(file["rowKind"], "stripe");
        assert_eq!(file["columnKind"], "column");
        assert_eq!(file["leafKind"], "stream");
        assert_eq!(file["recordWord"], "rows");
        assert_eq!(file["provenance"], "accountDerived");
        assert_eq!(file["coverage"]["kind"], "complete");
        assert_eq!(file["rows"][0]["identity"]["kind"], "orcStripe");
        assert_eq!(file["cells"][0]["identity"]["kind"], "orcColumn");
        assert_eq!(file["ribbon"][0]["kind"], "postscript");
        // A column of a stripe declares no rows of its own, and the wire says
        // so rather than omitting the field.
        assert!(file["rows"][0]["load"].get("records").is_some());
        assert!(file["rows"][0]["load"]["records"].is_null());
        assert!(file["rows"][0]["load"].get("delete_records").is_none());
        assert!(file.get("row_kind").is_none());

        let stripe = call(json!({
            "sessionId": orc_session,
            "request": { "subject": { "kind": "orcStripe", "stripe": 0 } }
        }));
        assert_eq!(stripe["subject"]["kind"], "orcStripe");
        assert_eq!(stripe["columnKind"], "streamKind");
        assert!(stripe["ribbon"].is_null());
        assert_eq!(stripe["cells"][0]["identity"]["kind"], "orcStream");

        let column = call(json!({
            "sessionId": orc_session,
            "request": { "subject": { "kind": "orcColumn", "stripe": 0, "column": 1 } }
        }));
        assert_eq!(column["subject"]["kind"], "orcColumn");
        assert_eq!(column["rows"].as_array().unwrap().len(), 1);
        assert_eq!(column["rows"][0]["identity"]["kind"], "orcColumn");

        let blocks = call(json!({
            "sessionId": avro_session,
            "request": { "subject": { "kind": "target" } }
        }));
        assert_eq!(blocks["rowKind"], "blockRange");
        assert_eq!(blocks["columnKind"], "sizeBand");
        assert_eq!(blocks["rowsNative"], true);
        assert_eq!(blocks["columnsNative"], false);
        assert_eq!(blocks["leafKind"], "block");
        assert_eq!(blocks["recordWord"], "objects");
        assert_eq!(blocks["coverage"]["kind"], "complete");
        assert_eq!(blocks["rows"][0]["identity"]["kind"], "avroBlock");
        assert_eq!(blocks["cells"][0]["identity"]["kind"], "avroBlock");
        assert!(blocks["cells"][0]["load"]["records"].is_number());
        assert!(blocks["cells"][0]["load"]["deleteRecords"].is_null());
        assert_eq!(blocks["ribbon"][0]["kind"], "header");
        assert_eq!(blocks["ribbon"][1]["kind"], "writerSchema");

        // A request that names no detail is the Route's own ask, and the
        // account says which state answered it; the strip's ask is the same
        // subject with the other word.
        assert_eq!(blocks["detail"], "folded");
        let all = call(json!({
            "sessionId": avro_session,
            "request": { "subject": { "kind": "target" }, "detail": "all" }
        }));
        assert_eq!(all["detail"], "all");
        assert_eq!(all["rows"], blocks["rows"]);
        assert_eq!(all["cells"], blocks["cells"]);
        assert_eq!(all["coverage"], blocks["coverage"]);
        assert!(all.get("range").is_none());

        // A subject of another format is rejected by name, in the same place
        // every Session rejects one.
        let foreign = get_ipc_response(
            &webview,
            request(
                "get_quick_look_account",
                json!({
                    "sessionId": orc_session,
                    "request": { "subject": { "kind": "paimonPartition", "partitionReference": "paimon-partition-1" } }
                }),
            ),
        )
        .expect_err("a subject of another format is rejected rather than answered");
        assert!(foreign.to_string().contains("ORC file"), "{foreign}");
    }

    /// The Quick Look Account for one table-format target, round-tripped over
    /// IPC exactly as the card asks for it.
    ///
    /// Delta is the table format whose fixtures this harness can open directly:
    /// Iceberg metadata carries absolute locations and is written per test, and
    /// a Hudi table is an archive that has to be materialised first, so both are
    /// proven at the kernel's own boundary instead. What is proven here is the
    /// wire: the typed subject, the camelCase payload, the classified axis and
    /// the lineage a target carries.
    #[tokio::test]
    async fn a_delta_quick_look_account_round_trips_its_camel_case_payload_over_ipc() {
        let directory = NativeWindowDirectory::default();
        let state = directory.workbench_for_label("main");
        let table = prisena_core::open_delta_table_directory(
            &state,
            workspace_fixture("delta/simple_table_with_checkpoint"),
        )
        .await
        .expect("the tracked Delta fixture should open");
        let session_id = table.session_id().to_string();

        let app = mock_builder()
            .manage(directory)
            .manage(connection_runtime::unavailable_application_registry_for_test())
            .invoke_handler(tauri::generate_handler![get_quick_look_account])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("mock Tauri WebView should build");
        let request = |body: serde_json::Value| InvokeRequest {
            cmd: "get_quick_look_account".to_string(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };

        let account = get_ipc_response(
            &webview,
            request(json!({
                "sessionId": session_id,
                "request": { "subject": { "kind": "target" } }
            })),
        )
        .expect("Quick Look command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("Quick Look response should deserialize");
        assert_eq!(account["subject"]["kind"], "target");
        assert_eq!(account["rowKind"], "partition");
        assert_eq!(account["columnKind"], "sizeBand");
        assert_eq!(account["rowsNative"], true);
        assert_eq!(account["columnsNative"], false);
        assert_eq!(account["leafKind"], "file");
        assert_eq!(account["recordWord"], "rows");
        assert_eq!(account["provenance"], "accountDerived");
        assert_eq!(account["coverage"]["kind"], "complete");
        assert_eq!(account["rows"][0]["label"], "()");
        // A Delta partition has a listing page and no page of its own, so the
        // head is a head and not a drill.
        assert!(account["rows"][0]["identity"].is_null());
        assert!(account["cells"][0]["identity"].is_null());
        // A file that recorded no statistics leaves the total unknown, and the
        // wire says so rather than omitting the field.
        assert!(account["rows"][0]["load"].get("records").is_some());
        assert!(account["rows"][0]["load"]["records"].is_null());
        assert!(account["rows"][0]["load"].get("delete_records").is_none());
        assert!(account.get("row_kind").is_none());
        assert_eq!(account["ribbon"][0]["kind"], "pointer");
        assert_eq!(account["ribbon"][1]["kind"], "checkpointGroup");
        assert_eq!(account["ribbon"][2]["kind"], "commitGroup");
        assert!(account["ribbon"][2]["members"][0]["lead"].is_string());

        // A request that names no detail is the Route's own ask, and the
        // account says which state answered it; the strip's ask is the same
        // subject with the other word.
        assert_eq!(account["detail"], "folded");
        assert!(account.get("range").is_none());
        let all = get_ipc_response(
            &webview,
            request(json!({
                "sessionId": session_id,
                "request": { "subject": { "kind": "target" }, "detail": "all" }
            })),
        )
        .expect("the all state answers the same subject")
        .deserialize::<serde_json::Value>()
        .expect("Quick Look response should deserialize");
        assert_eq!(all["detail"], "all");
        assert_eq!(all["rows"], account["rows"]);
        assert_eq!(all["cells"], account["cells"]);
        assert_eq!(all["coverage"], account["coverage"]);

        // A subject of another format is rejected by name, in the same place
        // every Session rejects one.
        let foreign = get_ipc_response(
            &webview,
            request(json!({
                "sessionId": session_id,
                "request": { "subject": { "kind": "orcStripe", "stripe": 0 } }
            })),
        )
        .expect_err("a subject of another format is rejected rather than answered");
        assert!(foreign.to_string().contains("Delta table"), "{foreign}");
    }

    async fn open_paimon_session(state: &Workbench, table: &str) -> FileOverview {
        prisena_core::open_paimon_table_directory(
            state,
            workspace_fixture(&format!("paimon/{table}")),
        )
        .await
        .expect("Paimon fixture should open")
    }

    async fn add_test_root(
        state: &Workbench,
        path: &Path,
    ) -> prisena_core::workspace_root::LocalWorkspaceRoot {
        let response = prisena_core::open_local_workspace_root(state, path.to_path_buf())
            .await
            .expect("test Workspace Root should register");
        response
            .root()
            .cloned()
            .expect("registered response should carry a Root")
    }

    #[tokio::test]
    async fn native_window_directory_isolates_roots_sessions_and_close_lifecycle() {
        let directory = NativeWindowDirectory::default();
        let first_window = directory.workbench_for_label("window-a");
        let second_window = directory.workbench_for_label("window-b");
        assert!(!Arc::ptr_eq(&first_window, &second_window));

        let first_root_directory = TestDirectory::new("window-a-root");
        let second_root_directory = TestDirectory::new("window-b-root");
        let first_root = add_test_root(&first_window, &first_root_directory.path).await;
        let second_root = add_test_root(&second_window, &second_root_directory.path).await;
        assert_ne!(first_root.root_id, second_root.root_id);

        let cross_window_root = prisena_core::list_workspace_entries(
            &second_window,
            first_root.root_id,
            None,
            None,
            Some(1),
        )
        .await
        .expect_err("a Root reference must not resolve in another Window");
        assert!(cross_window_root.contains("not open"));

        let first_session = open_demo_session(&first_window).await;
        let cross_window_session = match prisena_core::get_row_groups(
            &second_window,
            first_session.session_id().to_owned(),
            None,
            0,
            1,
        )
        .await
        {
            Ok(_) => panic!("a Session reference must not resolve in another Window"),
            Err(error) => error,
        };
        assert!(cross_window_session.contains("is not open"));

        assert!(prisena_core::close_workspace_path(&first_window).await);
        let retained_session = prisena_core::get_row_groups(
            &first_window,
            first_session.session_id().to_owned(),
            None,
            0,
            1,
        )
        .await
        .expect("Close Path must preserve existing Sessions and evidence");
        let retained_session =
            serde_json::to_value(retained_session).expect("row-group page must serialize");
        assert_eq!(retained_session["total"], 12);

        assert!(directory.close_window("window-a").await);
        let reopened_first_window = directory.workbench_for_label("window-a");
        assert!(!Arc::ptr_eq(&first_window, &reopened_first_window));
        let closed_session = match prisena_core::get_row_groups(
            &reopened_first_window,
            first_session.session_id().to_owned(),
            None,
            0,
            1,
        )
        .await
        {
            Ok(_) => panic!("closing a Window must release its Workbench"),
            Err(error) => error,
        };
        assert!(closed_session.contains("is not open"));

        let retained_second_root = prisena_core::list_workspace_entries(
            &second_window,
            second_root.root_id,
            None,
            None,
            Some(1),
        )
        .await
        .expect("closing another Window must not release this Root");
        let retained_second_root =
            serde_json::to_value(retained_second_root).expect("Root page must serialize");
        assert_eq!(retained_second_root["items"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn new_window_command_mints_identity_and_creates_one_empty_native_window() {
        let app = mock_builder()
            .manage(NativeWindowDirectory::default())
            .invoke_handler(tauri::generate_handler![new_workbench_window])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let main_window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("main mock Window should build");
        let request = InvokeRequest {
            cmd: "new_workbench_window".to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(json!({})),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };

        let response = get_ipc_response(&main_window, request)
            .expect("new Window command should succeed")
            .deserialize::<serde_json::Value>()
            .expect("new Window response should deserialize");
        let window_id = response["windowId"]
            .as_str()
            .expect("native Window identity should be safe and serializable");
        assert!(window_id.starts_with("prisena-window-"));
        assert!(app.get_webview_window(window_id).is_some());
        assert_eq!(app.state::<NativeWindowDirectory>().window_count(), 1);
    }

    #[tokio::test]
    async fn window_root_commands_project_and_close_only_the_invoking_windows_path() {
        let directory = NativeWindowDirectory::default();
        let workbench = directory.workbench_for_label("window-a");
        let root_directory = TestDirectory::new("window-root-command");
        let root = add_test_root(&workbench, &root_directory.path).await;
        let app = mock_builder()
            .manage(directory)
            .invoke_handler(tauri::generate_handler![
                get_window_workspace_root,
                close_workspace_path
            ])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let owner_window = WebviewWindowBuilder::new(&app, "window-a", WebviewUrl::default())
            .build()
            .expect("owner mock Window should build");
        let request = |cmd: &str| InvokeRequest {
            cmd: cmd.to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(json!({})),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };

        let projected = get_ipc_response(&owner_window, request("get_window_workspace_root"))
            .expect("the invoking Window should project its Root")
            .deserialize::<serde_json::Value>()
            .expect("Root response should deserialize");
        assert_eq!(projected["rootId"], root.root_id);

        let closed = get_ipc_response(&owner_window, request("close_workspace_path"))
            .expect("the invoking Window should close its own path")
            .deserialize::<bool>()
            .expect("close response should deserialize");
        assert!(closed);
        let after_close = get_ipc_response(&owner_window, request("get_window_workspace_root"))
            .expect("the Window should remain usable after Close Path")
            .deserialize::<serde_json::Value>()
            .expect("empty Root response should deserialize");
        assert!(after_close.is_null());
    }

    /// ADR-0122's refusal now covers every Workbench-deriving command, not
    /// just the extractor family it started with. An Editor Window's own IPC
    /// is refused by name and leaves the Workbench directory the size it was,
    /// so no phantom Workspace owner appears under the child's label.
    #[tokio::test]
    async fn an_editor_window_cannot_derive_a_workbench_through_any_command() {
        let directory = NativeWindowDirectory::default();
        let workbench = directory.workbench_for_label("window-a");
        let root_directory = TestDirectory::new("editor-window-refusal");
        let root = add_test_root(&workbench, &root_directory.path).await;
        let app = mock_builder()
            .manage(directory)
            .invoke_handler(tauri::generate_handler![
                get_window_workspace_root,
                list_workspace_entries,
                close_workspace_path,
                get_workspace_window_geometry,
                present_editor_window,
                focus_workspace_window,
                close_editor_window
            ])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let owner_window = WebviewWindowBuilder::new(&app, "window-a", WebviewUrl::default())
            .build()
            .expect("owner mock Window should build");
        let editor_window =
            WebviewWindowBuilder::new(&app, "prisena-editor-1", WebviewUrl::default())
                .build()
                .expect("Editor Window label should build in the mock runtime");
        let request = |cmd: &str, body: serde_json::Value| InvokeRequest {
            cmd: cmd.to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };
        let calls = [
            ("get_window_workspace_root", json!({})),
            (
                "list_workspace_entries",
                json!({ "rootId": root.root_id, "limit": 1 }),
            ),
            ("close_workspace_path", json!({})),
            ("get_workspace_window_geometry", json!({})),
            (
                "present_editor_window",
                json!({ "nativeLabel": "prisena-editor-1" }),
            ),
            (
                "focus_workspace_window",
                json!({ "nativeLabel": "window-a" }),
            ),
            (
                "close_editor_window",
                json!({ "nativeLabel": "prisena-editor-1" }),
            ),
        ];

        for (command, body) in calls {
            let refused = get_ipc_response(&editor_window, request(command, body))
                .expect_err("an Editor Window must not derive a Workbench");
            assert!(
                refused.to_string().contains(
                    "An Editor Window owns no Workbench; call this through its Workspace owner"
                ),
                "unexpected refusal from {command}: {refused}",
            );
        }
        assert_eq!(app.state::<NativeWindowDirectory>().window_count(), 1);

        // The same commands still work for the Workspace owner, so the refusal
        // is about the invoking label rather than the command being broken.
        let projected = get_ipc_response(
            &owner_window,
            request("get_window_workspace_root", json!({})),
        )
        .expect("the Workspace owner should still project its Root")
        .deserialize::<serde_json::Value>()
        .expect("Root response should deserialize");
        assert_eq!(projected["rootId"], root.root_id);
        assert_eq!(app.state::<NativeWindowDirectory>().window_count(), 1);
    }

    #[tokio::test]
    async fn tauri_facade_derives_session_owner_from_the_invoking_window() {
        let directory = NativeWindowDirectory::default();
        let first_workbench = directory.workbench_for_label("window-a");
        let first_session = open_demo_session(&first_workbench).await;
        let first_session_id = first_session.session_id().to_owned();

        let app = mock_builder()
            .manage(directory)
            .invoke_handler(tauri::generate_handler![get_row_groups])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let first_window = WebviewWindowBuilder::new(&app, "window-a", WebviewUrl::default())
            .build()
            .expect("first mock Window should build");
        let second_window = WebviewWindowBuilder::new(&app, "window-b", WebviewUrl::default())
            .build()
            .expect("second mock Window should build");
        let request = || InvokeRequest {
            cmd: "get_row_groups".to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(json!({
                "sessionId": first_session_id,
                "offset": 0,
                "limit": 1
            })),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };

        let owned = get_ipc_response(&first_window, request())
            .expect("the owner Window should resolve its Session")
            .deserialize::<serde_json::Value>()
            .expect("row-group response should deserialize");
        assert_eq!(owned["total"], 12);

        let rejected = get_ipc_response(&second_window, request())
            .expect_err("another Window must not resolve the opaque Session ID");
        assert!(rejected.to_string().contains("is not open"));
    }

    #[tokio::test]
    async fn local_path_focuses_its_owner_and_occupied_callers_open_a_new_window() {
        let directory = NativeWindowDirectory::default();
        let app = mock_builder()
            .manage(directory.clone())
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let first_window = WebviewWindowBuilder::new(&app, "window-a", WebviewUrl::default())
            .build()
            .expect("first mock Window should build");
        let occupied_window = WebviewWindowBuilder::new(&app, "window-b", WebviewUrl::default())
            .build()
            .expect("second mock Window should build");

        let first_path = TestDirectory::new("owned-path");
        let first_prepared = prisena_core::prepare_local_workspace_root(first_path.path.clone())
            .await
            .expect("picked local path should validate");
        let first_caller = directory.caller_workbench_for_test(first_window.label());
        let first = directory
            .open_local_root(&first_window, &first_caller, &first_prepared)
            .await
            .expect("blank caller should bind the selected path");
        let OpenRootOutcome::BoundCaller { root: first_root } = first else {
            panic!("the first blank caller must own the path")
        };

        let occupied_caller = directory.caller_workbench_for_test(occupied_window.label());
        let duplicate = directory
            .open_local_root(&occupied_window, &occupied_caller, &first_prepared)
            .await
            .expect("a duplicate pick should focus its existing owner");
        let OpenRootOutcome::FocusedExisting { window_id } = duplicate else {
            panic!("the duplicate path must not bind a second Window")
        };
        assert_eq!(window_id, "window-a");
        assert!(
            prisena_core::current_workspace_root(
                &directory.workbench_for_label(occupied_window.label())
            )
            .await
            .is_none()
        );

        let occupied_workbench = directory.workbench_for_label(occupied_window.label());
        open_demo_session(&occupied_workbench).await;
        let second_path = TestDirectory::new("new-window-path");
        let second_prepared = prisena_core::prepare_local_workspace_root(second_path.path.clone())
            .await
            .expect("second picked path should validate");
        let opened = directory
            .open_local_root(&occupied_window, &occupied_caller, &second_prepared)
            .await
            .expect("an occupied caller should create a new Window");
        let OpenRootOutcome::OpenedWindow {
            window_id: new_window_id,
            root: new_root,
        } = opened
        else {
            panic!("an occupied Window must never append a second path")
        };
        assert_ne!(new_root.root_id, first_root.root_id);
        assert!(app.get_webview_window(&new_window_id).is_some());
        assert!(
            prisena_core::current_workspace_root(&directory.workbench_for_label(&new_window_id),)
                .await
                .is_some()
        );
        assert!(
            prisena_core::current_workspace_root(&occupied_workbench)
                .await
                .is_none()
        );
    }

    struct TestDirectory {
        path: PathBuf,
    }

    impl TestDirectory {
        fn new(label: &str) -> Self {
            let sequence = TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1;
            let path = std::env::temp_dir().join(format!("prisena-ipc-{label}-{sequence}"));
            fs::create_dir(&path).expect("test Workspace Root should be created");
            Self { path }
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let temp_root = std::env::temp_dir();
            if self.path.starts_with(&temp_root) && self.path != temp_root {
                let _ = fs::remove_dir_all(&self.path);
            }
        }
    }

    #[tokio::test]
    async fn picker_path_conversion_preserves_the_callers_non_local_error_contract() {
        let non_local_path = || {
            Some(tauri_plugin_dialog::FilePath::Url(
                tauri::Url::parse("https://example.invalid/not-a-local-path")
                    .expect("test URL should parse"),
            ))
        };

        let workspace_error = pick_path(
            non_local_path,
            "Workspace Root picker worker",
            "The selected Workspace Root is not a local filesystem path",
        )
        .await
        .expect_err("a non-file URL should be rejected");
        assert_eq!(
            workspace_error,
            "The selected Workspace Root is not a local filesystem path"
        );

        let generic_error = pick_path(
            non_local_path,
            "Parquet picker worker",
            "The selected item is not a local filesystem path",
        )
        .await
        .expect_err("a non-file URL should be rejected");
        assert_eq!(
            generic_error,
            "The selected item is not a local filesystem path"
        );
    }

    #[tokio::test]
    async fn tauri_ipc_commands_route_camel_case_payloads_to_independent_sessions() {
        let directory = NativeWindowDirectory::default();
        let state = directory.workbench_for_label("main");
        let first = open_demo_session(&state).await;
        let second = open_demo_session(&state).await;
        let first_session_id = first.session_id().to_string();
        let second_session_id = second.session_id().to_string();

        let app = mock_builder()
            .manage(directory)
            .manage(connection_runtime::unavailable_application_registry_for_test())
            .manage(format_plugin_runtime::FormatPluginRuntime::checked_for_test())
            .invoke_handler(tauri::generate_handler![
                open_latest_revision,
                get_open_attempt,
                get_open_requests,
                cancel_open_request,
                cancel_open_attempt,
                close_inspection_session,
                get_row_groups,
                get_column_chunks,
                get_parquet_pages,
                get_parquet_page_detail,
                get_quick_look_account,
                preview_parquet_data,
                run_query
            ])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("mock Tauri WebView should build");

        let request = |cmd: &str, body: serde_json::Value| InvokeRequest {
            cmd: cmd.to_string(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };

        let row_groups = get_ipc_response(
            &webview,
            request(
                "get_row_groups",
                json!({ "sessionId": first_session_id, "offset": 0, "limit": 2 }),
            ),
        )
        .expect("row-group command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("row-group response should deserialize");
        assert_eq!(row_groups["status"], "available");
        assert_eq!(row_groups["total"], 12);
        assert_eq!(row_groups["items"].as_array().unwrap().len(), 2);
        assert!(row_groups["items"][0].get("compressedBytes").is_some());
        assert!(row_groups["items"][0].get("compressed_bytes").is_none());

        let column_chunks = get_ipc_response(
            &webview,
            request(
                "get_column_chunks",
                json!({
                    "sessionId": second_session_id,
                    "rowGroup": 0,
                    "offset": 0,
                    "limit": 3
                }),
            ),
        )
        .expect("column-chunk command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("column-chunk response should deserialize");
        assert_eq!(column_chunks["status"], "available");
        assert_eq!(column_chunks["total"], 15);
        assert_eq!(column_chunks["items"].as_array().unwrap().len(), 3);
        assert_eq!(column_chunks["rowGroup"], 0);
        assert!(column_chunks.get("row_group").is_none());
        assert!(column_chunks["items"][0].get("logicalType").is_some());
        assert!(column_chunks["items"][0].get("logical_type").is_none());
        assert_eq!(column_chunks["items"][0]["offsetIndex"], "Loaded");

        let pages = get_ipc_response(
            &webview,
            request(
                "get_parquet_pages",
                json!({
                    "sessionId": second_session_id,
                    "rowGroup": 0,
                    "column": 0,
                    "offset": 0,
                    "limit": 100
                }),
            ),
        )
        .expect("Page command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("Page response should deserialize");
        assert_eq!(pages["status"], "available");
        assert!(pages["total"].as_u64().unwrap() >= 2);
        let previewable_page = pages["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|page| page["previewAvailable"] == true)
            .and_then(|page| page["ordinal"].as_u64())
            .expect("fixture should expose a previewable data Page");

        let detail = get_ipc_response(
            &webview,
            request(
                "get_parquet_page_detail",
                json!({
                    "sessionId": second_session_id,
                    "rowGroup": 0,
                    "column": 0,
                    "page": previewable_page
                }),
            ),
        )
        .expect("Page Detail command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("Page Detail response should deserialize");
        assert_eq!(detail["evidenceOrigin"], "native");
        assert_eq!(detail["rowGroup"], 0);
        assert_eq!(detail["column"], 0);
        assert_eq!(detail["page"], previewable_page);
        assert!(detail["header"].get("fileOffset").is_some());
        assert!(detail["header"].get("file_offset").is_none());
        assert!(detail["storage"].get("onDiskPrefixHex").is_some());
        assert!(detail["layout"]["sections"].is_array());
        assert!(detail["decodedEntries"].get("status").is_some());

        // The Quick Look Account is a projection of the same retained arena, so
        // it routes a typed subject and answers in the frontend's camelCase
        // contract without touching the source.
        let quick_look = get_ipc_response(
            &webview,
            request(
                "get_quick_look_account",
                json!({
                    "sessionId": second_session_id,
                    "request": { "subject": { "kind": "target" } }
                }),
            ),
        )
        .expect("Quick Look command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("Quick Look response should deserialize");
        assert_eq!(quick_look["subject"]["kind"], "target");
        assert_eq!(quick_look["rowKind"], "rowGroup");
        assert_eq!(quick_look["columnKind"], "column");
        assert_eq!(quick_look["recordWord"], "values");
        assert_eq!(quick_look["provenance"], "accountDerived");
        assert_eq!(quick_look["coverage"]["kind"], "complete");
        assert_eq!(quick_look["rows"].as_array().unwrap().len(), 12);
        assert_eq!(quick_look["columns"].as_array().unwrap().len(), 15);
        assert_eq!(quick_look["cells"].as_array().unwrap().len(), 180);
        assert_eq!(quick_look["ribbon"][0]["kind"], "footer");
        assert_eq!(quick_look["detail"], "folded");
        assert!(quick_look.get("range").is_none());
        // A Row Group head opens the Row Group page and a leaf Column head the
        // column's own page — the Schema field its dotted path names — so both
        // identities cross the wire under the words the decoder reads.
        assert_eq!(quick_look["rows"][0]["identity"]["kind"], "parquetRowGroup");
        assert_eq!(
            quick_look["columns"][0]["identity"]["kind"],
            "parquetColumn"
        );
        assert_eq!(quick_look["columns"][0]["identity"]["column"], 0);
        assert_eq!(quick_look["columns"][0]["identity"]["fieldId"], "vendor_id");
        assert!(
            quick_look["columns"][0]["identity"]
                .get("field_id")
                .is_none()
        );
        assert!(quick_look["rows"][0]["load"].get("deleteRecords").is_some());
        assert!(
            quick_look["rows"][0]["load"]
                .get("delete_records")
                .is_none()
        );
        assert!(quick_look.get("row_kind").is_none());

        let beneath = get_ipc_response(
            &webview,
            request(
                "get_quick_look_account",
                json!({
                    "sessionId": second_session_id,
                    "request": {
                        "subject": { "kind": "parquetColumnChunk", "rowGroup": 0, "column": 0 }
                    }
                }),
            ),
        )
        .expect("a layer beneath the target should project")
        .deserialize::<serde_json::Value>()
        .expect("Quick Look response should deserialize");
        assert_eq!(beneath["columnKind"], "pagePosition");
        assert_eq!(beneath["rows"].as_array().unwrap().len(), 1);
        assert!(beneath["ribbon"].is_null());
        assert_eq!(beneath["cells"][0]["identity"]["kind"], "parquetPage");
        assert_eq!(beneath["detail"], "folded");

        // The strip's ask crosses the same wire with the other state of detail.
        let all = get_ipc_response(
            &webview,
            request(
                "get_quick_look_account",
                json!({
                    "sessionId": second_session_id,
                    "request": { "subject": { "kind": "target" }, "detail": "all" }
                }),
            ),
        )
        .expect("the all state answers the same subject")
        .deserialize::<serde_json::Value>()
        .expect("Quick Look response should deserialize");
        assert_eq!(all["detail"], "all");
        assert_eq!(all["rows"].as_array().unwrap().len(), 12);
        assert_eq!(all["cells"].as_array().unwrap().len(), 180);
        assert!(all["rows"][0]["folded"].is_null());

        let foreign_subject = get_ipc_response(
            &webview,
            request(
                "get_quick_look_account",
                json!({
                    "sessionId": second_session_id,
                    "request": { "subject": { "kind": "orcStripe", "stripe": 0 } }
                }),
            ),
        )
        .expect_err("a subject of another format is rejected rather than answered");
        assert!(
            foreign_subject.to_string().contains("Parquet file"),
            "{foreign_subject}"
        );

        let preview = get_ipc_response(
            &webview,
            request(
                "preview_parquet_data",
                json!({
                    "sessionId": second_session_id,
                    "scope": {
                        "kind": "page",
                        "rowGroup": 0,
                        "column": 0,
                        "page": previewable_page
                    },
                    "offset": 0,
                    "limit": 7
                }),
            ),
        )
        .expect("inline preview command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("inline preview response should deserialize");
        assert_eq!(preview["kind"], "rows");
        assert_eq!(preview["evidenceOrigin"], "native");
        assert_eq!(preview["semantics"], "pageRows");
        assert_eq!(preview["rows"].as_array().unwrap().len(), 7);
        assert_eq!(preview["pageRowOffsets"].as_array().unwrap().len(), 7);
        assert!(preview.get("page_row_offsets").is_none());
        assert!(preview.get("captured_leaf_columns").is_none());

        let result = get_ipc_response(
            &webview,
            request(
                "run_query",
                json!({
                    "sessionId": second_session_id,
                    "sql": "  SELECT trip_id FROM data  ",
                    "previewRows": 7
                }),
            ),
        )
        .expect("query command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("query response should deserialize");
        assert_eq!(result["status"], "completed");
        assert_eq!(result["sql"], "SELECT trip_id FROM data");
        assert_eq!(result["totalRows"], 6_000);
        assert_eq!(result["rows"].as_array().unwrap().len(), 7);
        assert!(result.get("total_rows").is_none());
        assert_eq!(result["planEvidence"]["schemaVersion"], 1);
        assert_eq!(
            result["planEvidence"]["artifacts"]
                .as_array()
                .unwrap()
                .len(),
            4
        );

        let latest = get_ipc_response(
            &webview,
            request(
                "open_latest_revision",
                json!({
                    "sessionId": second_session_id,
                    "openRequestId": "ipc-open-latest"
                }),
            ),
        )
        .expect("latest-revision command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("latest-revision response should deserialize");
        let latest_session_id = latest["sessionId"]
            .as_str()
            .expect("latest revision should expose camelCase sessionId")
            .to_string();
        assert_ne!(latest_session_id, second_session_id);
        assert_eq!(latest["sourcePath"], second.source_path());
        assert_eq!(latest["sourceRevision"], second.source_revision());
        assert!(latest.get("session_id").is_none());
        assert!(latest.get("source_revision").is_none());

        let attempt = get_ipc_response(
            &webview,
            request(
                "get_open_attempt",
                json!({ "openRequestId": "ipc-open-latest" }),
            ),
        )
        .expect("Open attempt progress command should succeed")
        .deserialize::<serde_json::Value>()
        .expect("Open attempt response should deserialize");
        assert_eq!(attempt["openRequestId"], "ipc-open-latest");
        assert_eq!(attempt["status"], "succeeded");
        assert_eq!(attempt["progress"]["phase"], "publishing");
        assert!(attempt["progress"].get("retainedBytes").is_some());
        assert!(attempt["progress"].get("retained_bytes").is_none());

        let late_cancel = get_ipc_response(
            &webview,
            request(
                "cancel_open_attempt",
                json!({ "openRequestId": "ipc-open-latest" }),
            ),
        )
        .expect("late Open cancel command should route")
        .deserialize::<bool>()
        .expect("late cancel response should deserialize");
        assert!(!late_cancel);

        let closed = get_ipc_response(
            &webview,
            request(
                "close_inspection_session",
                json!({ "sessionId": first_session_id }),
            ),
        )
        .expect("close command should succeed")
        .deserialize::<bool>()
        .expect("close response should deserialize");
        assert!(closed);
        let closed_again = get_ipc_response(
            &webview,
            request(
                "close_inspection_session",
                json!({ "sessionId": first_session_id }),
            ),
        )
        .expect("repeated close command should remain successful")
        .deserialize::<bool>()
        .expect("repeated close response should deserialize");
        assert!(!closed_again);

        let closed_session_error = get_ipc_response(
            &webview,
            request(
                "get_row_groups",
                json!({ "sessionId": first_session_id, "offset": 0, "limit": 1 }),
            ),
        )
        .expect_err("closed session should no longer be addressable");
        assert!(closed_session_error.to_string().contains("is not open"));

        for session_id in [&second_session_id, &latest_session_id] {
            let retained = get_ipc_response(
                &webview,
                request(
                    "get_row_groups",
                    json!({ "sessionId": session_id, "offset": 0, "limit": 1 }),
                ),
            )
            .expect("closing one session must not affect another")
            .deserialize::<serde_json::Value>()
            .expect("retained session response should deserialize");
            assert_eq!(retained["total"], 12);
        }
    }

    #[tokio::test]
    async fn paimon_commands_round_trip_camel_case_payloads_over_ipc() {
        let directory = NativeWindowDirectory::default();
        let state = directory.workbench_for_label("main");
        let overview = open_paimon_session(&state, "pk_dv").await;
        let session_id = overview.session_id().to_string();

        let app = mock_builder()
            .manage(directory)
            // A Run without a readable settings document must still execute on
            // the registered defaults rather than fail.
            .manage(connection_runtime::unavailable_application_registry_for_test())
            .manage(format_plugin_runtime::FormatPluginRuntime::checked_for_test())
            .invoke_handler(tauri::generate_handler![
                get_paimon_manifests,
                get_paimon_current_revision_account,
                get_paimon_account_page,
                locate_paimon_account_item,
                get_paimon_manifest_entries,
                get_paimon_retained_value,
                preview_paimon_file_rows,
                preview_paimon_rows,
                open_paimon_data_file_as_target,
                get_row_groups,
                get_quick_look_account,
                run_query
            ])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("mock Tauri WebView should build");

        let request = |cmd: &str, body: serde_json::Value| InvokeRequest {
            cmd: cmd.to_string(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        let call = |cmd: &str, body: serde_json::Value| {
            get_ipc_response(&webview, request(cmd, body))
                .unwrap_or_else(|error| panic!("{cmd} should succeed: {error}"))
                .deserialize::<serde_json::Value>()
                .unwrap_or_else(|error| panic!("{cmd} should deserialize: {error}"))
        };

        let current = call(
            "get_paimon_current_revision_account",
            json!({ "sessionId": session_id }),
        );
        assert_eq!(current["accountSchemaVersion"], 2);
        assert_eq!(current["policyVersion"], "open-budget-v2");
        assert_eq!(current["origin"]["kind"], "native");
        assert_eq!(current["targetRevision"]["snapshotId"], "8");
        assert!(current["layoutPopulations"]["partitionIdentities"].is_number());
        assert!(current["layoutPopulations"]["bucketCoordinates"].is_number());
        assert!(current.get("account_schema_version").is_none());

        let identities = call(
            "get_paimon_account_page",
            json!({
                "sessionId": session_id,
                "request": {
                    "kind": "dataFileIdentities",
                    "offset": 0,
                    "limit": 100
                }
            }),
        );
        assert_eq!(identities["kind"], "dataFileIdentities");
        assert_eq!(identities["status"], "available");
        assert!(identities["total"].as_u64().unwrap() > 0);
        let safe = identities.to_string();
        for forbidden in ["sourcePath", "objectKey", "versionId", "etag", "range"] {
            assert!(
                !safe.contains(forbidden),
                "forbidden locator field {forbidden}: {safe}"
            );
        }

        // Locating an identity by its own reference answers with the very page
        // the page command answers with, across the same IPC facade (Phase 13).
        let located = call(
            "locate_paimon_account_item",
            json!({
                "sessionId": session_id,
                "request": {
                    "kind": "dataFileIdentities",
                    "reference": identities["items"][0]["dataFileIdentityReference"],
                    "limit": 100
                }
            }),
        );
        assert_eq!(located, identities);
        let foreign = get_ipc_response(
            &webview,
            request(
                "locate_paimon_account_item",
                json!({
                    "sessionId": session_id,
                    "request": {
                        "kind": "dataFileIdentities",
                        "reference": "paimon-data-file-identity-forged-0",
                        "limit": 100
                    }
                }),
            ),
        )
        .expect_err("a reference this collection never minted should be refused");
        assert!(
            foreign
                .to_string()
                .contains("not part of this Paimon Session's retained"),
            "{foreign}"
        );

        let manifests = call(
            "get_paimon_manifests",
            json!({ "sessionId": session_id, "offset": 0, "limit": 100 }),
        );
        assert_eq!(manifests["status"], "available");
        assert!(manifests["total"].as_u64().unwrap() > 0);
        assert!(manifests["items"][0].get("fileName").is_some());
        assert!(manifests["items"][0].get("file_name").is_none());

        // Find a manifest that actually records entries, then a Parquet data
        // file inside it that the validated walk authorized.
        let mut file_reference = None;
        let mut retained_value_reference = None;
        for manifest in manifests["items"].as_array().unwrap() {
            let entries = call(
                "get_paimon_manifest_entries",
                json!({
                    "sessionId": session_id,
                    "manifest": manifest["reference"],
                    "offset": 0,
                    "limit": 100
                }),
            );
            assert_eq!(entries["status"], "available");
            assert_eq!(entries["manifest"], manifest["reference"]);
            retained_value_reference = retained_value_reference.or_else(|| {
                entries["items"].as_array().and_then(|items| {
                    items.first().and_then(|entry| {
                        entry["retainedValueReference"].as_str().map(str::to_string)
                    })
                })
            });
            if let Some(reference) = entries["items"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|entry| entry["drillIn"]["fileReference"].as_str())
            {
                file_reference = Some(reference.to_string());
                break;
            }
        }
        let file_reference = file_reference.expect("a Parquet data file should offer drill-in");
        let retained_value_reference = retained_value_reference
            .expect("a complete manifest entry should expose retained native bytes");

        let retained = call(
            "get_paimon_retained_value",
            json!({
                "sessionId": session_id,
                "retainedValueReference": retained_value_reference,
                "offset": 0,
                "limit": 64
            }),
        );
        assert_eq!(retained["reference"], retained_value_reference);
        assert_eq!(retained["kind"], "manifestEntryJson");
        assert!(retained["total"].as_u64().unwrap() > 0);
        assert!(retained["bytesBase64"].is_string());
        assert!(retained.get("bytes_base64").is_none());

        let logical = call(
            "preview_paimon_rows",
            json!({
                "sessionId": session_id, "scope": { "kind": "table" }, "offset": 0, "limit": 5
            }),
        );
        assert_eq!(logical["total"], 3);
        assert_eq!(logical["totalIsExact"], true);
        assert_eq!(logical["evidenceOrigin"], "native");
        assert!(logical.get("total_is_exact").is_none());

        let rows = call(
            "preview_paimon_file_rows",
            json!({
                "sessionId": session_id,
                "fileReference": file_reference,
                "offset": 0,
                "limit": 5
            }),
        );
        assert_eq!(rows["kind"], "rows");
        assert_eq!(rows["semantics"], "physicalFileRows");
        let columns: Vec<String> = rows["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|column| column["name"].as_str().unwrap().to_string())
            .collect();
        // Physical File Rows show the file's own columns, system columns
        // included. Hiding them would be hiding evidence; the label is what
        // stops them being read as the table's rows.
        assert!(
            columns.iter().any(|name| name.starts_with('_')),
            "a primary-key data file carries Paimon system columns: {columns:?}"
        );

        // The same Parquet structure command serves the nested data file.
        let nested = call(
            "get_row_groups",
            json!({
                "sessionId": session_id,
                "fileReference": file_reference,
                "offset": 0,
                "limit": 10
            }),
        );
        assert!(nested["total"].as_u64().unwrap() >= 1);

        // The picture for a Paimon data file's Row Groups is the Parquet
        // projection, asked of the table's own Session through the same minted
        // File Reference.
        let nested_picture = call(
            "get_quick_look_account",
            json!({
                "sessionId": session_id,
                "fileReference": file_reference,
                "request": { "subject": { "kind": "target" } }
            }),
        );
        assert_eq!(nested_picture["rowKind"], "rowGroup");
        assert_eq!(nested_picture["provenance"], "accountDerived");
        assert!(!nested_picture["rows"].as_array().unwrap().is_empty());
        assert_eq!(nested_picture["ribbon"][0]["kind"], "footer");

        // Without a File Reference the table draws its own picture: partitions
        // crossed with bucket ids, from the arena Open already retained.
        let table_picture = call(
            "get_quick_look_account",
            json!({
                "sessionId": session_id,
                "request": { "subject": { "kind": "target" } }
            }),
        );
        assert_eq!(table_picture["rowKind"], "partition");
        assert_eq!(table_picture["columnKind"], "bucket");
        assert_eq!(table_picture["leafKind"], "dataFile");
        assert_eq!(table_picture["recordWord"], "physicalRecords");
        assert_eq!(table_picture["provenance"], "accountDerived");
        assert_eq!(table_picture["coverage"]["kind"], "complete");
        assert_eq!(table_picture["ribbon"][0]["kind"], "snapshot");
        assert!(table_picture.get("row_kind").is_none());
        let row = &table_picture["rows"][0];
        assert_eq!(row["identity"]["kind"], "paimonPartition");
        assert!(row["load"]["deleteRecords"].is_number());
        let cell = &table_picture["cells"][0];
        assert_eq!(cell["identity"]["kind"], "paimonBucket");
        assert_eq!(cell["identity"]["mode"], "fixed");
        assert!(cell["identity"].get("bucket_id").is_none());

        // The identity the row published is a request the same command
        // answers, which is the whole of the drill the card performs.
        let partition_picture = call(
            "get_quick_look_account",
            json!({
                "sessionId": session_id,
                "request": {
                    "subject": {
                        "kind": "paimonPartition",
                        "partitionReference": row["identity"]["partitionReference"],
                    }
                }
            }),
        );
        assert_eq!(partition_picture["subject"]["kind"], "paimonPartition");
        assert_eq!(partition_picture["rowKind"], "bucket");
        assert_eq!(partition_picture["columnKind"], "level");
        assert_eq!(partition_picture["columnsNative"], false);
        assert!(
            partition_picture["ribbon"].is_null(),
            "a layer beneath the target inherits no lineage"
        );
        assert_eq!(
            partition_picture["rows"][0]["identity"]["kind"],
            "paimonBucket"
        );

        let standalone = call(
            "open_paimon_data_file_as_target",
            json!({
                "sessionId": session_id,
                "fileReference": file_reference,
                "openRequestId": "ipc-open-child"
            }),
        );
        assert_eq!(standalone["targetKind"], "parquetFile");
        assert_ne!(standalone["sessionId"], serde_json::json!(session_id));

        // Query returns the table's merged rows, which the physical file rows
        // above deliberately do not.
        let result = call(
            "run_query",
            json!({
                "sessionId": session_id,
                "sql": "SELECT id, name FROM data ORDER BY id",
                "previewRows": 50
            }),
        );
        assert_eq!(result["status"], "completed");
        assert_eq!(result["totalRows"], 3);
    }

    #[tokio::test]
    async fn tauri_facades_accept_camel_case_refs_and_activation_mode() {
        let window_directory = NativeWindowDirectory::default();
        let state = window_directory.workbench_for_label("main");
        let directory = TestDirectory::new("ipc");
        let fixture = workspace_fixture("prisena-demo.parquet");
        fs::copy(&fixture, directory.path.join("ipc.parquet"))
            .expect("fixture should copy into Workspace Root");
        let root = add_test_root(&state, &directory.path).await;
        let root_id = root.root_id;

        let app = mock_builder()
            .manage(window_directory)
            .manage(connection_runtime::unavailable_application_registry_for_test())
            .manage(format_plugin_runtime::FormatPluginRuntime::checked_for_test())
            .invoke_handler(tauri::generate_handler![
                list_workspace_entries,
                recognize_workspace_entries,
                activate_workspace_entry,
                remove_workspace_root
            ])
            .build(mock_context(noop_assets()))
            .expect("mock Tauri app should build");
        let webview = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .expect("mock Tauri WebView should build");
        let request = |cmd: &str, body: serde_json::Value| InvokeRequest {
            cmd: cmd.to_string(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost".parse().expect("test URL should parse"),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };

        let page = get_ipc_response(
            &webview,
            request(
                "list_workspace_entries",
                json!({ "rootId": root_id, "limit": 1 }),
            ),
        )
        .expect("list command should accept camelCase rootId")
        .deserialize::<serde_json::Value>()
        .expect("list response should deserialize");
        assert_eq!(page["rootId"], root_id);
        assert_eq!(page["items"][0]["structuralKind"], "file");
        assert_eq!(page["items"][0]["recognition"]["status"], "checking");
        assert!(page["items"][0].get("entryId").is_some());
        assert!(page["items"][0].get("entry_id").is_none());
        let entry_id = page["items"][0]["entryId"]
            .as_str()
            .expect("entryId should be a string")
            .to_string();

        let recognized = get_ipc_response(
            &webview,
            request(
                "recognize_workspace_entries",
                json!({ "rootId": root_id, "generation": page["generation"], "limit": 16 }),
            ),
        )
        .expect("recognition command should accept opaque Root and generation")
        .deserialize::<serde_json::Value>()
        .expect("recognition response should deserialize");
        assert_eq!(recognized["items"][0]["recognition"]["status"], "candidate");
        assert_eq!(
            recognized["items"][0]["recognition"]["targetKind"],
            "parquet"
        );

        let opened = get_ipc_response(
            &webview,
            request(
                "activate_workspace_entry",
                json!({
                    "rootId": root_id,
                    "entryId": entry_id,
                    "mode": "fresh",
                    "openRequestId": "ipc-workspace-open"
                }),
            ),
        )
        .expect("fresh command should accept camelCase refs and mode")
        .deserialize::<serde_json::Value>()
        .expect("activation response should deserialize");
        assert_eq!(opened["kind"], "opened");
        assert!(opened["overview"].get("sessionId").is_some());

        let existing = get_ipc_response(
            &webview,
            request(
                "activate_workspace_entry",
                json!({
                    "rootId": root_id,
                    "entryId": entry_id,
                    "mode": "focusOrOpen"
                }),
            ),
        )
        .expect("focus-or-open command should deserialize")
        .deserialize::<serde_json::Value>()
        .expect("focus response should deserialize");
        assert_eq!(existing["kind"], "existing");
        assert_eq!(existing["sessionIds"].as_array().unwrap().len(), 1);
        assert!(existing.get("sourceRevision").is_some());

        let removed = get_ipc_response(
            &webview,
            request("remove_workspace_root", json!({ "rootId": root_id })),
        )
        .expect("remove command should accept camelCase rootId")
        .deserialize::<bool>()
        .expect("remove response should deserialize");
        assert!(removed);
    }
}
