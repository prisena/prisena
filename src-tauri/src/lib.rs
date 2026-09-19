//! Prisena's Tauri shell. One composition: the format-neutral host that
//! supervises the Default Format Worker (ADR-0144).

mod connection_runtime;
mod format_plugin_runtime;
mod host;
#[cfg(target_os = "macos")]
mod macos_credential_sheet;
#[cfg(target_os = "macos")]
mod macos_keychain;
mod native_shell_copy;
mod workspace_webview;

pub(crate) use host::SelectedHostState;
pub use host::run;
