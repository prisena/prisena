//! The shell's face of the Workbench State Document (ADR-0173).
//!
//! One store per process, read once at startup. Every window reads it when it
//! starts; a Workspace window remembers its Tool Dock layout, and any window
//! remembers a presentation choice, which every window then hears. An Editor
//! Window's Workbench never hands its layout back. The Host could not refuse
//! one itself: WebKit routes a popup's `invoke` through its opener, so the call
//! would arrive as the Workspace owner (see `editor_windows`).
//! Writes run on a blocking worker: each is one small synchronized file
//! replacement, but it must never stall the async runtime or the AppKit thread.

use prisena_core::workbench_state::{
    PresentationChoiceChanged, RememberPresentationChoiceRequest, RememberWorkbenchLayoutRequest,
    WorkbenchStateStore, WorkbenchStateView,
};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tauri::{App, AppHandle, Emitter, Manager, Runtime, State};

pub(crate) const PRESENTATION_CHOICE_CHANGED_EVENT: &str =
    "prisena://workbench-state/presentation-choice-changed";

const UNAVAILABLE: &str = "workbenchStateUnavailable";

/// `None` when the application-config directory could not be opened: every
/// window then starts from the defaults and nothing is kept.
#[derive(Clone)]
pub(crate) struct WorkbenchStateRuntime {
    store: Arc<Mutex<Option<WorkbenchStateStore>>>,
}

impl WorkbenchStateRuntime {
    fn new(store: Option<WorkbenchStateStore>) -> Self {
        Self {
            store: Arc::new(Mutex::new(store)),
        }
    }

    fn view(&self) -> WorkbenchStateView {
        self.store
            .lock()
            .ok()
            .and_then(|store| store.as_ref().map(WorkbenchStateStore::view))
            .unwrap_or_else(|| WorkbenchStateView {
                layout: None,
                presentation: BTreeMap::new(),
            })
    }

    async fn write<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut WorkbenchStateStore) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let store = Arc::clone(&self.store);
        tauri::async_runtime::spawn_blocking(move || {
            let mut store = store.lock().map_err(|_| UNAVAILABLE.to_owned())?;
            operation(store.as_mut().ok_or_else(|| UNAVAILABLE.to_owned())?)
        })
        .await
        .map_err(|_| UNAVAILABLE.to_owned())?
    }
}

pub(crate) fn install_workbench_state<R: Runtime>(app: &mut App<R>) {
    let store = app
        .path()
        .app_config_dir()
        .ok()
        .and_then(|directory| WorkbenchStateStore::open(&directory).ok());
    app.manage(WorkbenchStateRuntime::new(store));
}

#[tauri::command]
pub(crate) async fn read_workbench_state(
    state: State<'_, WorkbenchStateRuntime>,
) -> Result<WorkbenchStateView, String> {
    Ok(state.view())
}

#[tauri::command]
pub(crate) async fn remember_workbench_layout(
    state: State<'_, WorkbenchStateRuntime>,
    request: RememberWorkbenchLayoutRequest,
) -> Result<(), String> {
    state
        .write(move |store| {
            store
                .remember_layout(request.layout)
                .map(|_| ())
                .map_err(|error| error.code().to_owned())
        })
        .await
}

#[tauri::command]
pub(crate) async fn remember_presentation_choice<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, WorkbenchStateRuntime>,
    request: RememberPresentationChoiceRequest,
) -> Result<(), String> {
    let RememberPresentationChoiceRequest { key, choice } = request;
    let changed = {
        let (key, choice) = (key.clone(), choice.clone());
        state
            .write(move |store| {
                store
                    .remember_presentation_choice(&key, choice.as_deref())
                    .map_err(|error| error.code().to_owned())
            })
            .await?
    };
    if changed {
        let _ = app.emit(
            PRESENTATION_CHOICE_CHANGED_EVENT,
            PresentationChoiceChanged { key, choice },
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_core::workbench_state::WorkbenchStateStartup;

    #[test]
    fn an_unavailable_store_reads_as_the_defaults_and_refuses_writes() {
        let runtime = WorkbenchStateRuntime::new(None);
        assert_eq!(
            runtime.view(),
            WorkbenchStateView {
                layout: None,
                presentation: BTreeMap::new()
            }
        );
        let refused = tauri::async_runtime::block_on(runtime.write(|_| Ok(())));
        assert_eq!(refused, Err(UNAVAILABLE.to_owned()));
    }

    #[test]
    fn a_write_reaches_the_store_and_the_next_read() {
        let directory = tempfile::tempdir().unwrap();
        let store = WorkbenchStateStore::open(directory.path()).unwrap();
        assert_eq!(store.startup(), WorkbenchStateStartup::FirstRun);
        let runtime = WorkbenchStateRuntime::new(Some(store));
        let changed = tauri::async_runtime::block_on(runtime.write(|store| {
            store
                .remember_presentation_choice("workbench.plan-map.fit-width", Some("on"))
                .map_err(|error| error.code().to_owned())
        }));
        assert_eq!(changed, Ok(true));
        assert_eq!(
            runtime
                .view()
                .presentation
                .get("workbench.plan-map.fit-width")
                .map(String::as_str),
            Some("on")
        );
        let refused = tauri::async_runtime::block_on(runtime.write(|store| {
            store
                .remember_presentation_choice("workbench", Some("on"))
                .map_err(|error| error.code().to_owned())
        }));
        assert_eq!(refused, Err("workbenchPresentationKeyInvalid".to_owned()));
    }

    /// The commands over IPC, with the exact bodies `src/workbenchState.ts`
    /// sends: the last Workspace window to change its layout is the one kept,
    /// and a changed choice is heard by every window once.
    #[test]
    fn the_commands_take_the_frontends_bodies_and_keep_what_they_are_given() {
        use std::sync::Mutex as StdMutex;
        use tauri::ipc::{CallbackFn, InvokeBody};
        use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets};
        use tauri::webview::InvokeRequest;
        use tauri::{Listener, WebviewUrl, WebviewWindowBuilder};

        let directory = tempfile::tempdir().unwrap();
        let runtime =
            WorkbenchStateRuntime::new(Some(WorkbenchStateStore::open(directory.path()).unwrap()));
        let app = mock_builder()
            .manage(runtime)
            .invoke_handler(tauri::generate_handler![
                read_workbench_state,
                remember_workbench_layout,
                remember_presentation_choice
            ])
            .build(mock_context(noop_assets()))
            .unwrap();
        let workspace = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .build()
            .unwrap();
        let second = WebviewWindowBuilder::new(&app, "prisena-window-2", WebviewUrl::default())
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
        let heard = Arc::new(StdMutex::new(Vec::<serde_json::Value>::new()));
        let hearing = Arc::clone(&heard);
        app.listen(PRESENTATION_CHOICE_CHANGED_EVENT, move |event| {
            hearing
                .lock()
                .unwrap()
                .push(serde_json::from_str(event.payload()).unwrap());
        });

        let read = |window: &tauri::WebviewWindow<tauri::test::MockRuntime>| {
            get_ipc_response(
                window,
                request("read_workbench_state", serde_json::json!({})),
            )
            .unwrap()
            .deserialize::<serde_json::Value>()
            .unwrap()
        };
        assert_eq!(
            read(&workspace),
            serde_json::json!({ "layout": null, "presentation": {} })
        );

        let region = |views: serde_json::Value, active: &str, size: u32| {
            serde_json::json!({
                "views": views, "activeViewId": active, "visible": true, "requestedSize": size,
            })
        };
        let layout = serde_json::json!({
            "regions": {
                "primarySidebar": region(serde_json::json!(["workspaceExplorer", "activeTabOutline"]), "workspaceExplorer", 280),
                "secondarySidebar": region(serde_json::json!(["properties", "planOperator"]), "properties", 360),
                "bottomPanel": region(serde_json::json!(["preview", "physicalEntries", "selectedBytes", "runResults"]), "preview", 220),
            },
            "collapsedViews": [],
            "viewSizes": { "workspaceExplorer": 236, "activeTabOutline": 412 },
            "panelPosition": "right",
            "panelAlignment": "justify",
            "panelCrossSize": 220,
            "panelMaximized": false,
        });
        let remember = |window: &tauri::WebviewWindow<tauri::test::MockRuntime>,
                        layout: &serde_json::Value| {
            get_ipc_response(
                window,
                request(
                    "remember_workbench_layout",
                    serde_json::json!({ "request": { "layout": layout } }),
                ),
            )
        };
        let mut earlier = layout.clone();
        earlier["panelPosition"] = serde_json::json!("bottom");
        remember(&workspace, &earlier).unwrap();
        remember(&second, &layout).unwrap();
        let mut unusable = layout.clone();
        unusable["regions"]["bottomPanel"]["views"] = serde_json::json!([]);
        assert_eq!(
            remember(&workspace, &unusable).unwrap_err(),
            serde_json::json!("workbenchLayoutInvalid")
        );
        let mut zero_sized = layout.clone();
        zero_sized["viewSizes"]["properties"] = serde_json::json!(0);
        assert_eq!(
            remember(&workspace, &zero_sized).unwrap_err(),
            serde_json::json!("workbenchLayoutInvalid")
        );
        // The retired Run Result View is no View of schema 5: a
        // body naming it never reaches the document.
        let mut retired = layout.clone();
        retired["regions"]["bottomPanel"]["views"] =
            serde_json::json!(["preview", "physicalEntries", "selectedBytes", "runResult"]);
        assert!(remember(&workspace, &retired).is_err());

        let choose = |choice: serde_json::Value| {
            get_ipc_response(
                &second,
                request(
                    "remember_presentation_choice",
                    serde_json::json!({
                        "request": { "key": "parquet.quick-look.metric", "choice": choice }
                    }),
                ),
            )
        };
        choose(serde_json::json!("records")).unwrap();
        // The same choice again is not a change, so no window hears it twice.
        choose(serde_json::json!("records")).unwrap();
        assert_eq!(
            choose(serde_json::json!("not a token")).unwrap_err(),
            serde_json::json!("workbenchPresentationChoiceInvalid")
        );
        assert_eq!(
            *heard.lock().unwrap(),
            vec![serde_json::json!({ "key": "parquet.quick-look.metric", "choice": "records" })]
        );

        let expected = serde_json::json!({
            "layout": layout,
            "presentation": { "parquet.quick-look.metric": "records" },
        });
        assert_eq!(read(&workspace), expected);
        // What a restart reads back.
        let restarted = WorkbenchStateStore::open(directory.path()).unwrap();
        assert_eq!(restarted.startup(), WorkbenchStateStartup::Restored);
        assert_eq!(serde_json::to_value(restarted.view()).unwrap(), expected);

        choose(serde_json::Value::Null).unwrap();
        assert_eq!(
            heard.lock().unwrap().last(),
            Some(&serde_json::json!({ "key": "parquet.quick-look.metric", "choice": null }))
        );
    }
}
