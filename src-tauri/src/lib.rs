//! Prisena's Tauri shell. One composition: the format-neutral host that
//! supervises the Default Format Worker (ADR-0144).

mod connection_runtime;
mod credential_vault;
#[cfg(target_os = "macos")]
mod editor_window_configuration;
#[cfg(target_os = "macos")]
mod editor_window_presentation;
mod editor_windows;
mod format_plugin_runtime;
mod host;
mod job_events;
mod local_source_picker;
#[cfg(target_os = "macos")]
mod macos_credential_sheet;
#[cfg(target_os = "macos")]
mod macos_ftps_certificate_sheet;
#[cfg(target_os = "macos")]
mod macos_ftps_credential_sheet;
#[cfg(target_os = "macos")]
mod macos_hdfs_keytab_picker;
#[cfg(target_os = "macos")]
mod macos_sftp_credential_sheet;
#[cfg(target_os = "macos")]
mod macos_sftp_host_key_sheet;
#[cfg(target_os = "macos")]
mod macos_trust_sheet;
#[cfg(target_os = "macos")]
mod macos_vault_sheet;
mod native_hover;
#[allow(
    dead_code,
    reason = "native trusted caller remains closed until its original-paid blocking dispatch is connected"
)]
mod native_retained_response;
mod native_shell_copy;
#[cfg(target_os = "macos")]
mod native_tab_drag_reveal;
#[cfg(target_os = "macos")]
mod native_window_management;
mod performance_capture;
mod plugin_performance;
mod query_menu;
mod remote_roots;
#[cfg(test)]
mod test_worker;
#[cfg(target_os = "macos")]
mod webview_frame_policy;
mod workbench_state;
mod workspace_webview;

pub(crate) use host::SelectedHostState;
pub use host::run;

/// Source-only App/Wry quantities. These helpers initialize no App, owner or Source.
#[cfg(target_os = "macos")]
pub use host::{native_reader_ui_source_quantities_match, visit_native_reader_ui_source_layouts};

mod native_reader_ui_source_tool;
pub use native_reader_ui_source_tool::run_native_reader_ui_source_tool_if_requested;
