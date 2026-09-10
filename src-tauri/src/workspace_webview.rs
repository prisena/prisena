//! WebView drag policy shared by a Workspace and its Editor Windows.

use tauri::{Manager, Runtime, WebviewUrl, WebviewWindowBuilder};

pub(crate) fn workspace_webview_builder<'a, R: Runtime, M: Manager<R>>(
    manager: &'a M,
    label: impl Into<String>,
    url: WebviewUrl,
) -> WebviewWindowBuilder<'a, R, M> {
    WebviewWindowBuilder::new(manager, label, url)
        // Tabs use WebKit's HTML drag session, including cross-window drops.
        // Tauri's default file-drop handler claims every native Enter/Drop,
        // even when the drag contains no files, and prevents WebKit receiving it.
        .disable_drag_drop_handler()
}
