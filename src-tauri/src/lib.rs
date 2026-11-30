//! Prisena's Tauri shell. One composition: the format-neutral host that
//! supervises the Default Format Worker (ADR-0144).

mod application_settings_runtime;
#[cfg(prisena_remote_sources)]
mod credential_vault;
#[cfg(target_os = "macos")]
mod editor_window_configuration;
#[cfg(target_os = "macos")]
mod editor_window_presentation;
mod editor_windows;
#[cfg(target_os = "macos")]
mod finder_open;
mod format_plugin_runtime;
mod host;
mod job_events;
mod local_source_picker;
#[cfg(all(prisena_remote_sources, target_os = "macos"))]
mod macos_ftps_certificate_sheet;
#[cfg(all(prisena_remote_sources, target_os = "macos"))]
mod macos_ftps_credential_sheet;
#[cfg(all(prisena_remote_sources, target_os = "macos"))]
mod macos_hdfs_keytab_picker;
#[cfg(all(prisena_remote_sources, target_os = "macos"))]
mod macos_sftp_credential_sheet;
#[cfg(all(prisena_remote_sources, target_os = "macos"))]
mod macos_sftp_host_key_sheet;
#[cfg(all(prisena_remote_sources, target_os = "macos"))]
mod macos_trust_sheet;
#[cfg(all(prisena_remote_sources, target_os = "macos"))]
mod macos_vault_sheet;
mod native_hover;
mod native_shell_copy;
#[cfg(target_os = "macos")]
mod native_tab_drag_reveal;
#[cfg(target_os = "macos")]
mod native_window_management;
mod performance_capture;
mod plugin_performance;
mod query_menu;
#[cfg(test)]
mod test_worker;
#[cfg(target_os = "macos")]
mod webview_frame_policy;
mod workbench_state;
mod worker_log;
mod workspace_webview;

pub(crate) use host::SelectedHostState;
pub use host::run;
