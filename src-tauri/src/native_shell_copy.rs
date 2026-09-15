//! Native menu copy shared by the two mutually exclusive Tauri compositions.
//!
//! The existing AppKit menu cannot read the WebView's TypeScript i18n catalog;
//! keep the migration from creating a second Rust source for the same labels.

pub(crate) const FILE: &str = "File";
pub(crate) const OPEN_FILE: &str = "Open File…";
pub(crate) const OPEN_FOLDER: &str = "Open Folder…";
pub(crate) const NEW_WINDOW: &str = "New Window";
pub(crate) const SETTINGS: &str = "Settings…";
#[cfg(feature = "selected-worker")]
pub(crate) const OPEN_FORMAT_TARGET: &str = "Open a format target";
#[cfg(feature = "selected-worker")]
pub(crate) const OPEN_WORKSPACE_ROOT: &str = "Open Workspace Folder";
#[cfg(feature = "selected-worker")]
pub(crate) const SELECTED_HOST_TITLE: &str = "Prisena — Selected Worker Prototype";
