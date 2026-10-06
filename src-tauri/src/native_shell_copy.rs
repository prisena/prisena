//! Native menu copy.
//!
//! The existing AppKit menu cannot read the WebView's TypeScript i18n catalog;
//! keep the migration from creating a second Rust source for the same labels.

pub(crate) const FILE: &str = "File";
pub(crate) const OPEN_FILE: &str = "Open File…";
pub(crate) const OPEN_FOLDER: &str = "Open Folder…";
pub(crate) const NEW_WINDOW: &str = "New Window";
pub(crate) const SETTINGS: &str = "Settings…";
pub(crate) const OPEN_WORKSPACE_ROOT: &str = "Open Workspace Folder";
pub(crate) const HOST_TITLE: &str = "Prisena";

pub(crate) const PERFORMANCE: &str = "Performance";
pub(crate) const PERFORMANCE_EXPORT: &str = "Export performance capture";

pub(crate) const HELP: &str = "Help";
pub(crate) const PERFORMANCE_RECORD: &str = "Record Performance (60 Seconds)";
pub(crate) const PERFORMANCE_RECORD_JOBS: &str = "Record Until Jobs Finish";
pub(crate) const PERFORMANCE_STOP: &str = "Stop Performance Recording";
pub(crate) const PERFORMANCE_WATCH: &str = "Watch Performance (Keep 30 Seconds)";
pub(crate) const PERFORMANCE_SAVE_WATCH: &str = "Save Last 30 Seconds";
