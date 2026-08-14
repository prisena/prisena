//! The Tauri command facade.
//!
//! Every inspection, evidence, and execution behaviour lives in
//! [`prisena_core`]. This crate owns only what needs the desktop shell: the
//! native pickers that obtain the user's authorization for a path, the
//! twenty-one explicitly registered commands that expose the kernel to the
//! WebView, and the application lifecycle.

use std::path::PathBuf;

use prisena_core::paimon_table::{
    PaimonManifestEntryPage, PaimonManifestPage, PaimonRetainedValueWindow,
};
use prisena_core::parquet_inspection::{
    ColumnChunkPage, ParquetDataPreview, ParquetPageDetail, ParquetPagePage, ParquetPreviewScope,
    RowGroupPage,
};
use prisena_core::workspace_root::{
    PickLocalWorkspaceRootResponse, WorkspaceActivationMode, WorkspaceEntryActivation,
    WorkspaceEntryPage,
};
use prisena_core::{
    CommandResult, FileOverview, OpenAttemptSnapshot, OpenFileResponse, QueryResult, Workbench,
};
use tauri::menu::{Menu, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Runtime, State};
use tauri_plugin_dialog::DialogExt;

const OPEN_FILE_MENU_ID: &str = "prisena.file.open";
const OPEN_FOLDER_MENU_ID: &str = "prisena.file.open-folder";
const OPEN_FILE_EVENT: &str = "prisena://native-menu/open-file";
const OPEN_FOLDER_EVENT: &str = "prisena://native-menu/open-folder";

struct NativeFileMenuItem {
    id: &'static str,
    label: &'static str,
    accelerator: &'static str,
    event: &'static str,
}

const NATIVE_FILE_MENU_ITEMS: [NativeFileMenuItem; 2] = [
    NativeFileMenuItem {
        id: OPEN_FILE_MENU_ID,
        label: "Open File…",
        accelerator: "CmdOrCtrl+O",
        event: OPEN_FILE_EVENT,
    },
    NativeFileMenuItem {
        id: OPEN_FOLDER_MENU_ID,
        label: "Open Folder…",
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

/// Extend Tauri's native desktop menu without replacing its App, Edit, View,
/// Window, or Help behavior. These items emit picker intent back to the
/// WebView; the existing Workspace actions remain the lifecycle owners.
fn application_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let menu = Menu::default(app)?;
    let mut file_menu = None;
    for item in menu.items()? {
        if let MenuItemKind::Submenu(submenu) = item
            && submenu.text()? == "File"
        {
            file_menu = Some(submenu);
            break;
        }
    }
    let file_menu = match file_menu {
        Some(file_menu) => file_menu,
        None => {
            let file_menu = Submenu::new(app, "File", true)?;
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
    let separator = PredefinedMenuItem::separator(app)?;
    file_menu.prepend_items(&[&open_file, &open_folder, &separator])?;
    Ok(menu)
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

#[tauri::command]
async fn pick_local_workspace_root(
    app: AppHandle,
    state: State<'_, Workbench>,
) -> CommandResult<PickLocalWorkspaceRootResponse> {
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
        return Ok(PickLocalWorkspaceRootResponse::canceled());
    };
    prisena_core::open_local_workspace_root(state.inner(), path).await
}

#[tauri::command]
async fn list_workspace_entries(
    state: State<'_, Workbench>,
    root_id: String,
    parent_entry_id: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
) -> CommandResult<WorkspaceEntryPage> {
    prisena_core::list_workspace_entries(state.inner(), root_id, parent_entry_id, cursor, limit)
        .await
}

#[tauri::command]
async fn activate_workspace_entry(
    state: State<'_, Workbench>,
    root_id: String,
    entry_id: String,
    mode: WorkspaceActivationMode,
    open_request_id: Option<String>,
) -> CommandResult<WorkspaceEntryActivation> {
    match open_request_id {
        Some(open_request_id) => {
            prisena_core::activate_workspace_entry_with_request(
                state.inner(),
                root_id,
                entry_id,
                mode,
                open_request_id,
            )
            .await
        }
        None => {
            prisena_core::activate_workspace_entry(state.inner(), root_id, entry_id, mode).await
        }
    }
}

#[tauri::command]
async fn remove_workspace_root(
    state: State<'_, Workbench>,
    root_id: String,
) -> CommandResult<bool> {
    prisena_core::remove_workspace_root(state.inner(), root_id).await
}

#[tauri::command]
async fn pick_parquet(
    app: AppHandle,
    state: State<'_, Workbench>,
    open_request_id: Option<String>,
) -> CommandResult<OpenFileResponse> {
    let picked = pick_path(
        move || {
            app.dialog()
                .file()
                .set_title("Open a Parquet file")
                .add_filter("Apache Parquet", &["parquet", "pq"])
                .blocking_pick_file()
        },
        "Parquet picker worker",
        "The selected item is not a local filesystem path",
    )
    .await?;

    let Some(path) = picked else {
        return Ok(OpenFileResponse::canceled());
    };
    let overview = match open_request_id {
        Some(open_request_id) => {
            prisena_core::open_parquet_file_with_request(state.inner(), path, open_request_id)
                .await?
        }
        None => prisena_core::open_parquet_file(state.inner(), path).await?,
    };
    Ok(OpenFileResponse::opened(overview))
}

/// The picker entry point. `activate_workspace_entry` is the other: it opens a
/// table candidate the Explorer's own discovery already classified (ADR-0021's
/// amendment).
#[tauri::command]
async fn pick_paimon_table(
    app: AppHandle,
    state: State<'_, Workbench>,
    open_request_id: Option<String>,
) -> CommandResult<OpenFileResponse> {
    let picked = pick_path(
        move || {
            app.dialog()
                .file()
                .set_title("Open a Paimon table directory")
                .blocking_pick_folder()
        },
        "Paimon table picker worker",
        "The selected item is not a local filesystem path",
    )
    .await?;

    let Some(path) = picked else {
        return Ok(OpenFileResponse::canceled());
    };
    let overview = match open_request_id {
        Some(open_request_id) => {
            prisena_core::open_paimon_table_directory_with_request(
                state.inner(),
                path,
                open_request_id,
            )
            .await?
        }
        None => prisena_core::open_paimon_table_directory(state.inner(), path).await?,
    };
    Ok(OpenFileResponse::opened(overview))
}

#[tauri::command]
async fn open_latest_revision(
    state: State<'_, Workbench>,
    session_id: String,
    open_request_id: Option<String>,
) -> CommandResult<FileOverview> {
    match open_request_id {
        Some(open_request_id) => {
            prisena_core::open_latest_revision_with_request(
                state.inner(),
                &session_id,
                open_request_id,
            )
            .await
        }
        None => prisena_core::open_latest_revision(state.inner(), &session_id).await,
    }
}

#[tauri::command]
async fn get_open_attempt(
    state: State<'_, Workbench>,
    open_request_id: String,
) -> CommandResult<OpenAttemptSnapshot> {
    prisena_core::get_open_attempt(state.inner(), open_request_id).await
}

#[tauri::command]
async fn cancel_open_attempt(
    state: State<'_, Workbench>,
    open_request_id: String,
) -> CommandResult<bool> {
    prisena_core::cancel_open_attempt(state.inner(), open_request_id).await
}

#[tauri::command]
async fn close_inspection_session(
    state: State<'_, Workbench>,
    session_id: String,
) -> CommandResult<bool> {
    Ok(prisena_core::close_inspection_session(state.inner(), &session_id).await)
}

#[tauri::command]
async fn get_row_groups(
    state: State<'_, Workbench>,
    session_id: String,
    file_reference: Option<String>,
    offset: usize,
    limit: usize,
) -> CommandResult<RowGroupPage> {
    prisena_core::get_row_groups(state.inner(), session_id, file_reference, offset, limit).await
}

#[tauri::command]
async fn get_column_chunks(
    state: State<'_, Workbench>,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<ColumnChunkPage> {
    prisena_core::get_column_chunks(
        state.inner(),
        session_id,
        file_reference,
        row_group,
        offset,
        limit,
    )
    .await
}

#[tauri::command]
async fn get_parquet_pages(
    state: State<'_, Workbench>,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    column: usize,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetPagePage> {
    prisena_core::get_parquet_pages(
        state.inner(),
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
    state: State<'_, Workbench>,
    session_id: String,
    file_reference: Option<String>,
    row_group: usize,
    column: usize,
    page: usize,
) -> CommandResult<ParquetPageDetail> {
    prisena_core::get_parquet_page_detail(
        state.inner(),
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
    state: State<'_, Workbench>,
    session_id: String,
    file_reference: Option<String>,
    scope: ParquetPreviewScope,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetDataPreview> {
    prisena_core::preview_parquet_data(
        state.inner(),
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
    state: State<'_, Workbench>,
    session_id: String,
    file_reference: String,
    open_request_id: Option<String>,
) -> CommandResult<FileOverview> {
    match open_request_id {
        Some(open_request_id) => {
            prisena_core::open_paimon_data_file_as_target_with_request(
                state.inner(),
                session_id,
                file_reference,
                open_request_id,
            )
            .await
        }
        None => {
            prisena_core::open_paimon_data_file_as_target(state.inner(), session_id, file_reference)
                .await
        }
    }
}

#[tauri::command]
async fn get_paimon_manifests(
    state: State<'_, Workbench>,
    session_id: String,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonManifestPage> {
    prisena_core::get_paimon_manifests(state.inner(), session_id, offset, limit).await
}

#[tauri::command]
async fn get_paimon_manifest_entries(
    state: State<'_, Workbench>,
    session_id: String,
    manifest: String,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonManifestEntryPage> {
    prisena_core::get_paimon_manifest_entries(state.inner(), session_id, manifest, offset, limit)
        .await
}

#[tauri::command]
async fn get_paimon_retained_value(
    state: State<'_, Workbench>,
    session_id: String,
    retained_value_reference: String,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonRetainedValueWindow> {
    prisena_core::get_paimon_retained_value(
        state.inner(),
        session_id,
        retained_value_reference,
        offset,
        limit,
    )
    .await
}

/// Physical File Rows for one data file, addressed by File Reference.
#[tauri::command]
async fn preview_paimon_file_rows(
    state: State<'_, Workbench>,
    session_id: String,
    file_reference: String,
    offset: usize,
    limit: usize,
) -> CommandResult<ParquetDataPreview> {
    prisena_core::preview_paimon_file_rows(state.inner(), session_id, file_reference, offset, limit)
        .await
}

#[tauri::command]
async fn run_query(
    state: State<'_, Workbench>,
    session_id: String,
    sql: String,
    preview_rows: usize,
) -> CommandResult<QueryResult> {
    prisena_core::run_query(state.inner(), &session_id, sql, preview_rows).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Workbench::default())
        .menu(application_menu)
        .on_menu_event(|app, event| {
            if let Some(event_name) = native_file_menu_event(event.id().as_ref()) {
                let _ = app.emit(event_name, ());
            }
        })
        .invoke_handler(tauri::generate_handler![
            pick_local_workspace_root,
            list_workspace_entries,
            activate_workspace_entry,
            remove_workspace_root,
            pick_parquet,
            pick_paimon_table,
            open_latest_revision,
            get_open_attempt,
            cancel_open_attempt,
            close_inspection_session,
            get_row_groups,
            get_column_chunks,
            get_parquet_pages,
            get_parquet_page_detail,
            preview_parquet_data,
            get_paimon_manifests,
            get_paimon_manifest_entries,
            get_paimon_retained_value,
            preview_paimon_file_rows,
            open_paimon_data_file_as_target,
            run_query
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Prisena prototype");
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_core::Workbench;
    use serde_json::json;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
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
        let state = Workbench::default();
        let first = open_demo_session(&state).await;
        let second = open_demo_session(&state).await;
        let first_session_id = first.session_id().to_string();
        let second_session_id = second.session_id().to_string();

        let app = mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![
                open_latest_revision,
                get_open_attempt,
                cancel_open_attempt,
                close_inspection_session,
                get_row_groups,
                get_column_chunks,
                get_parquet_pages,
                get_parquet_page_detail,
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
        let state = Workbench::default();
        let overview = open_paimon_session(&state, "pk_dv").await;
        let session_id = overview.session_id().to_string();

        let app = mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![
                get_paimon_manifests,
                get_paimon_manifest_entries,
                get_paimon_retained_value,
                preview_paimon_file_rows,
                open_paimon_data_file_as_target,
                get_row_groups,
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
        let state = Workbench::default();
        let directory = TestDirectory::new("ipc");
        let fixture = workspace_fixture("prisena-demo.parquet");
        fs::copy(&fixture, directory.path.join("ipc.parquet"))
            .expect("fixture should copy into Workspace Root");
        let root = add_test_root(&state, &directory.path).await;
        let root_id = root.root_id;

        let app = mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![
                list_workspace_entries,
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
        assert_eq!(page["items"][0]["kind"], "parquetCandidate");
        assert!(page["items"][0].get("entryId").is_some());
        assert!(page["items"][0].get("entry_id").is_none());
        let entry_id = page["items"][0]["entryId"]
            .as_str()
            .expect("entryId should be a string")
            .to_string();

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
