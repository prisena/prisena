//! Prisena's native Workbench host: format-neutral Window ownership, Worker
//! supervision, opaque owner/session/job routing and bounded display records.
//! Every format implementation and execution engine lives in the Default
//! Format Worker (ADR-0144); this crate never links one.

pub mod application_preferences;
pub mod application_settings;
pub(crate) mod captured_copy;
pub mod connection_registry;
/// Native FTPS certificate observations awaiting explicit confirmation (WP11b).
pub mod ftps_certificate;
/// Native-only FTPS password envelope; no WebView or acquisition (WP11b).
pub mod ftps_credential;
/// Validated, non-secret FTPS settings and certificate trust records (WP11b).
pub mod ftps_settings;
/// Original in-process HDFS resource and spending ownership; no IO authority.
pub mod hdfs_account;
/// Native-only HDFS keytab envelope; no WebView or credential acquisition.
pub mod hdfs_credential;
pub mod hdfs_reader_export;
// No production Source/Job caller exists yet. Keep the qualification interface
// internal, rather than exporting constructors merely to silence dead-code lint.
#[allow(
    dead_code,
    reason = "native Reader qualification remains closed pending the concrete authority"
)]
pub(crate) mod hdfs_reader_startup;
/// Validated, non-secret HDFS settings adapters.
pub mod hdfs_settings;
mod host;
/// Every Tauri command and event payload (ADR-0155 decision 6).
pub mod host_api;
pub mod open_budget_config;
pub mod performance_capture;
pub mod performance_capture_file;
pub mod performance_recorder;
pub mod remote_discovery;
/// Native-only SFTP secret envelope; no WebView or acquisition (WP10b).
pub mod sftp_credential;
/// Native SFTP host-key observations awaiting explicit confirmation (WP10b).
pub mod sftp_host_key;
/// Validated, non-secret SFTP settings and host-key trust records (WP10b).
pub mod sftp_settings;
mod source_authority;
/// The Workbench State Document: the remembered layout and presentation choices.
pub mod workbench_state;
pub mod workspace_browser;
pub mod workspace_root;

pub use host::*;
pub use prisena_model::CommandResult;
pub use source_authority::{LocalSourceSelection, RemoteSourceSelection};

pub mod model {
    pub use prisena_model::{CommandResult, FileStamp, OpenBudgetPolicy};
}

/// FTPS settings, envelope, certificate trust and acquisition scenarios (WP11b).
#[cfg(test)]
mod ftps_settings_migration_tests;
/// Pure non-secret persistence/restore/portable migration scenarios.
#[cfg(test)]
mod hdfs_settings_migration_tests;
/// SFTP settings, envelope, host-key trust and acquisition scenarios (WP10b).
#[cfg(test)]
mod sftp_settings_migration_tests;

#[cfg(all(test, feature = "storage-browser-measurements"))]
mod wp7_measurement_allocator;

/// Exact System-deallocation oracle for ordinary Core tests; the opt-in WP7
/// measurement executable retains its own independent global allocator.
#[cfg(all(test, not(feature = "storage-browser-measurements")))]
mod retained_ingress_allocator;
