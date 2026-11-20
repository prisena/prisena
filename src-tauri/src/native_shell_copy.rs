//! Native menu copy.
//!
//! The existing AppKit menu cannot read the WebView's TypeScript i18n catalog;
//! keep the migration from creating a second Rust source for the same labels.

pub(crate) const FILE: &str = "File";
pub(crate) const OPEN_FILE: &str = "Open File…";
#[cfg(prisena_loopback)]
pub(crate) const OPEN_LOOPBACK_FILE: &str = "Open Loopback Parquet…";
pub(crate) const PICKER_RESTART_REQUIRED: &str = "Native source chooser cancellation capacity is exhausted. Restart Prisena to reset chooser state.";
pub(crate) const OPEN_TABLE_ROOT: &str = "Choose Table Root Folder";
pub(crate) const OPEN_TABLE_METADATA: &str = "Choose Table Metadata File";
pub(crate) const OPEN_FOLDER: &str = "Open Folder…";
pub(crate) const NEW_WINDOW: &str = "New Window";
pub(crate) const SETTINGS: &str = "Settings…";
pub(crate) const OPEN_WORKSPACE_ROOT: &str = "Open Workspace Folder";
pub(crate) const HOST_TITLE: &str = "Prisena";

pub(crate) const QUERY: &str = "Query";
pub(crate) const QUERY_RUN: &str = "Run";
pub(crate) const QUERY_CANCEL_RUN: &str = "Cancel Run";
pub(crate) const QUERY_RESULTS: &str = "Results";
pub(crate) const QUERY_PLAN: &str = "Plan";
pub(crate) const QUERY_PROFILE: &str = "Profile";
pub(crate) const QUERY_EDIT_SQL: &str = "Edit SQL";
pub(crate) const QUERY_USE_RUN_SQL: &str = "Use this SQL";

pub(crate) const PERFORMANCE: &str = "Performance";
pub(crate) const PERFORMANCE_EXPORT: &str = "Export performance capture";
pub(crate) const WORKER_LOG_EXPORT: &str = "Export Worker log";
pub(crate) const WORKER_LOG: &str = "Worker log";

pub(crate) const HELP: &str = "Help";
pub(crate) const PERFORMANCE_RECORD: &str = "Record Performance (60 Seconds)";
pub(crate) const PERFORMANCE_RECORD_JOBS: &str = "Record Until Jobs Finish";
pub(crate) const PERFORMANCE_STOP: &str = "Stop Performance Recording";
pub(crate) const PERFORMANCE_WATCH: &str = "Watch Performance (Keep 30 Seconds)";
pub(crate) const PERFORMANCE_SAVE_WATCH: &str = "Save Last 30 Seconds";
