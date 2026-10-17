//! The native Query menu (#658): Run ⌘↩, Cancel Run ⌘., Results ⌘1, Plan ⌘2,
//! Profile ⌘3, Edit SQL and Use this SQL.
//!
//! One owner per key press. While a Prisena WebView has keyboard focus, its
//! own Query input takes these keys and prevents their default even when it
//! does nothing with them, so WKWebView never re-sends the key to this menu
//! and an accelerator cannot run a command a second time. The accelerators
//! therefore act only for a key no WebView took; they also show the keys.
//! Choosing an item emits its command to the frontmost window's Workspace
//! owner, which carries it out in that window, on its active Tab, by the same
//! rules as the key.
//!
//! Each Workspace owner reports which entries apply to the active Tab of its
//! focused window ([`update_query_menu`]); the menu shows the frontmost
//! owner's report and greys every other entry, never hiding one (D2).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use prisena_core::host_api::{QueryMenuCommand, QueryMenuEvent, QueryMenuStateRequest};
use tauri::menu::{MenuItem, MenuItemKind, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, EventTarget, Manager, Runtime, State, WebviewWindow, WindowEvent};

use crate::{editor_windows, native_shell_copy};

/// The Query submenu's own id, so its items can be found again to grey them.
pub(crate) const QUERY_MENU_ID: &str = "prisena.query";
/// The event a chosen Query item emits to the frontmost window's owner.
pub(crate) const QUERY_MENU_EVENT: &str = "prisena://native-menu/query";

/// One Query menu item: its id, the command it emits, its title and its key.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct QueryMenuItem {
    pub(crate) id: &'static str,
    pub(crate) command: QueryMenuCommand,
    pub(crate) text: &'static str,
    pub(crate) accelerator: Option<&'static str>,
}

/// The menu in its three groups: the Run itself, its evidence views, and the
/// way back to the editor. The keys are the WebView's (#658's key table),
/// spelled in muda's accelerator grammar (`CmdOrCtrl`, `Enter`, `Period`,
/// digits); Tauri drops an accelerator it cannot parse without an error.
pub(crate) const QUERY_MENU_GROUPS: [&[QueryMenuItem]; 3] = [
    &[
        QueryMenuItem {
            id: "prisena.query.run",
            command: QueryMenuCommand::Run,
            text: native_shell_copy::QUERY_RUN,
            accelerator: Some("CmdOrCtrl+Enter"),
        },
        QueryMenuItem {
            id: "prisena.query.cancel-run",
            command: QueryMenuCommand::CancelRun,
            text: native_shell_copy::QUERY_CANCEL_RUN,
            accelerator: Some("CmdOrCtrl+Period"),
        },
    ],
    &[
        QueryMenuItem {
            id: "prisena.query.results",
            command: QueryMenuCommand::Results,
            text: native_shell_copy::QUERY_RESULTS,
            accelerator: Some("CmdOrCtrl+1"),
        },
        QueryMenuItem {
            id: "prisena.query.plan",
            command: QueryMenuCommand::Plan,
            text: native_shell_copy::QUERY_PLAN,
            accelerator: Some("CmdOrCtrl+2"),
        },
        QueryMenuItem {
            id: "prisena.query.profile",
            command: QueryMenuCommand::Profile,
            text: native_shell_copy::QUERY_PROFILE,
            accelerator: Some("CmdOrCtrl+3"),
        },
    ],
    &[
        QueryMenuItem {
            id: "prisena.query.edit-sql",
            command: QueryMenuCommand::EditSql,
            text: native_shell_copy::QUERY_EDIT_SQL,
            accelerator: None,
        },
        QueryMenuItem {
            id: "prisena.query.use-run-sql",
            command: QueryMenuCommand::UseRunSql,
            text: native_shell_copy::QUERY_USE_RUN_SQL,
            accelerator: None,
        },
    ],
];

/// Every item in menu order.
pub(crate) fn query_menu_items() -> impl Iterator<Item = &'static QueryMenuItem> {
    QUERY_MENU_GROUPS.into_iter().flatten()
}

/// The command a menu event's id names, when it is a Query item.
pub(crate) fn query_menu_command(id: &str) -> Option<QueryMenuCommand> {
    query_menu_items()
        .find(|item| item.id == id)
        .map(|item| item.command)
}

/// The Query submenu, every item greyed until a Workspace owner reports what
/// its focused window's active Tab offers.
pub(crate) fn query_submenu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Submenu<R>> {
    let query = Submenu::with_id(app, QUERY_MENU_ID, native_shell_copy::QUERY, true)?;
    for (index, group) in QUERY_MENU_GROUPS.into_iter().enumerate() {
        if index > 0 {
            query.append(&PredefinedMenuItem::separator(app)?)?;
        }
        for item in group {
            query.append(&MenuItem::with_id(
                app,
                item.id,
                item.text,
                false,
                item.accelerator,
            )?)?;
        }
    }
    Ok(query)
}

/// What one Query menu event carries to the owner: the command and, when an
/// Editor Window was frontmost, that window.
pub(crate) fn query_menu_event(
    command: QueryMenuCommand,
    native_label: &str,
    owner: &str,
) -> QueryMenuEvent {
    QueryMenuEvent {
        command,
        presenting_window: (native_label != owner).then(|| native_label.to_owned()),
    }
}

/// Emit a chosen item's command to the frontmost window's Workspace owner
/// only; the owner hands it to that window. Nothing is emitted without a
/// focused Workspace window.
pub(crate) fn dispatch<R: Runtime>(app: &AppHandle<R>, command: QueryMenuCommand) {
    let directory = app.state::<editor_windows::EditorWindowDirectory>();
    let Some((native_label, owner)) = directory.focused_window_menu_target(app) else {
        return;
    };
    let event = query_menu_event(command, &native_label, &owner);
    let _ = app.emit_to(EventTarget::webview_window(owner), QUERY_MENU_EVENT, event);
}

/// Each Workspace owner's latest report, by its native label.
#[derive(Default)]
pub(crate) struct QueryMenuState {
    owners: Mutex<BTreeMap<String, BTreeSet<QueryMenuCommand>>>,
}

impl QueryMenuState {
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, BTreeSet<QueryMenuCommand>>> {
        self.owners
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn replace(&self, owner: &str, enabled: impl IntoIterator<Item = QueryMenuCommand>) {
        self.lock()
            .insert(owner.to_owned(), enabled.into_iter().collect());
    }

    fn enabled(&self, owner: &str) -> BTreeSet<QueryMenuCommand> {
        self.lock().get(owner).cloned().unwrap_or_default()
    }

    fn forget(&self, owner: &str) {
        self.lock().remove(owner);
    }
}

/// `update_query_menu`: the calling Workspace owner's report of the entries
/// its focused window's active Tab offers. A synchronous command, so it runs
/// on the main thread where the menu is changed.
#[tauri::command]
pub(crate) fn update_query_menu<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, QueryMenuState>,
    request: QueryMenuStateRequest,
) -> Result<(), String> {
    request.validate().map_err(str::to_owned)?;
    let owner = window.label();
    // An Editor Window's own invoke arrives as its opener; its Tabs are
    // reported by that owner, so a child label never reports for itself.
    if editor_windows::is_editor_window_label(owner) {
        return Err("An Editor Window's Query menu is reported by its Workspace owner".into());
    }
    state.replace(owner, request.enabled);
    apply(window.app_handle());
    Ok(())
}

/// Grey or enable every item for the frontmost window's Workspace owner.
pub(crate) fn apply<R: Runtime>(app: &AppHandle<R>) {
    let directory = app.state::<editor_windows::EditorWindowDirectory>();
    let owner = directory
        .focused_window_menu_target(app)
        .map(|(_, owner)| owner);
    apply_for(app, owner.as_deref());
}

fn apply_for<R: Runtime>(app: &AppHandle<R>, owner: Option<&str>) {
    let enabled = owner
        .map(|owner| app.state::<QueryMenuState>().enabled(owner))
        .unwrap_or_default();
    let Some(menu) = app.menu() else {
        return;
    };
    let Some(MenuItemKind::Submenu(query)) = menu.get(QUERY_MENU_ID) else {
        return;
    };
    for item in query_menu_items() {
        if let Some(MenuItemKind::MenuItem(entry)) = query.get(item.id) {
            let _ = entry.set_enabled(enabled.contains(&item.command));
        }
    }
}

/// The window that becomes key decides the menu at once, from its owner's
/// last report; the owner reports again once it has followed the focus. A
/// destroyed owner's report is forgotten.
pub(crate) fn observe_window_event<R: Runtime>(
    app: &AppHandle<R>,
    label: &str,
    event: &WindowEvent,
) {
    match event {
        WindowEvent::Focused(true) => {
            let directory = app.state::<editor_windows::EditorWindowDirectory>();
            let owner = if editor_windows::is_editor_window_label(label) {
                directory.editor_window_owner(label)
            } else {
                Some(label.to_owned())
            };
            apply_for(app, owner.as_deref());
        }
        WindowEvent::Destroyed => {
            if !editor_windows::is_editor_window_label(label) {
                app.state::<QueryMenuState>().forget(label);
            }
            apply(app);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_menu_lists_its_entries_with_the_webview_keys() {
        let items = query_menu_items()
            .map(|item| (item.id, item.command, item.text, item.accelerator))
            .collect::<Vec<_>>();
        assert_eq!(
            items,
            [
                (
                    "prisena.query.run",
                    QueryMenuCommand::Run,
                    "Run",
                    Some("CmdOrCtrl+Enter")
                ),
                (
                    "prisena.query.cancel-run",
                    QueryMenuCommand::CancelRun,
                    "Cancel Run",
                    Some("CmdOrCtrl+Period")
                ),
                (
                    "prisena.query.results",
                    QueryMenuCommand::Results,
                    "Results",
                    Some("CmdOrCtrl+1")
                ),
                (
                    "prisena.query.plan",
                    QueryMenuCommand::Plan,
                    "Plan",
                    Some("CmdOrCtrl+2")
                ),
                (
                    "prisena.query.profile",
                    QueryMenuCommand::Profile,
                    "Profile",
                    Some("CmdOrCtrl+3")
                ),
                (
                    "prisena.query.edit-sql",
                    QueryMenuCommand::EditSql,
                    "Edit SQL",
                    None
                ),
                (
                    "prisena.query.use-run-sql",
                    QueryMenuCommand::UseRunSql,
                    "Use this SQL",
                    None
                ),
            ]
        );
        // Every wire command has exactly one item, in the wire's order.
        assert_eq!(
            query_menu_items()
                .map(|item| item.command)
                .collect::<Vec<_>>(),
            QueryMenuCommand::ALL
        );
    }

    #[test]
    fn a_menu_event_id_maps_back_to_its_command_and_nothing_else() {
        for item in query_menu_items() {
            assert_eq!(query_menu_command(item.id), Some(item.command));
        }
        for id in [
            "prisena.query",
            "prisena.file.open",
            "prisena.app.settings",
            "performance-record",
            "",
        ] {
            assert_eq!(query_menu_command(id), None);
        }
    }

    #[test]
    fn a_menu_event_names_the_editor_window_only_when_it_was_frontmost() {
        assert_eq!(
            query_menu_event(QueryMenuCommand::Run, "main", "main"),
            QueryMenuEvent {
                command: QueryMenuCommand::Run,
                presenting_window: None
            }
        );
        assert_eq!(
            query_menu_event(QueryMenuCommand::Plan, "prisena-editor-2", "main"),
            QueryMenuEvent {
                command: QueryMenuCommand::Plan,
                presenting_window: Some("prisena-editor-2".into())
            }
        );
    }

    #[test]
    fn each_owner_keeps_its_own_report_until_it_closes() {
        let state = QueryMenuState::default();
        assert!(state.enabled("main").is_empty());
        state.replace("main", [QueryMenuCommand::Run, QueryMenuCommand::Run]);
        state.replace(
            "prisena-window-2",
            [QueryMenuCommand::CancelRun, QueryMenuCommand::EditSql],
        );
        assert_eq!(
            state.enabled("main"),
            BTreeSet::from([QueryMenuCommand::Run])
        );
        state.replace("main", []);
        assert!(state.enabled("main").is_empty());
        assert_eq!(state.enabled("prisena-window-2").len(), 2);
        state.forget("prisena-window-2");
        assert!(state.enabled("prisena-window-2").is_empty());
    }
}
