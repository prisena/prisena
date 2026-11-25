//! Prisena's native Workbench host: format-neutral Window ownership, Worker
//! supervision, opaque owner/session/job routing and bounded display records.
//! Every format implementation and execution engine lives in the Default
//! Format Worker (ADR-0144); this crate never links one.

pub mod application_preferences;
pub mod application_settings;
#[cfg(any(feature = "sftp", feature = "ftps"))]
mod captured_copy;
pub mod connection_registry;
#[cfg(feature = "ftps")]
pub mod ftps_certificate;
mod ftps_settings;
pub mod hdfs_checks;
pub mod hdfs_settings;
mod host;
#[cfg(any(feature = "sftp", feature = "ftps"))]
pub use captured_copy::{
    CopyBindingCheck, CopyBindingStatus, CopyMount, copy_failure as captured_copy_refusal,
};
#[cfg(any(feature = "sftp", feature = "ftps"))]
pub use host::OpenCopyJob;
/// Every Tauri command and event payload (ADR-0155 decision 6).
pub mod host_api;
#[cfg(feature = "development-loopback")]
mod loopback_source;
mod range_job;
#[cfg(feature = "development-loopback")]
pub use loopback_source::loopback_range_selection;
pub use range_job::{
    PickedRangeFile, RemoteRangeFence, RemoteRangeSelection, RemoteRangeSessionResolver,
};
pub mod open_budget_config;
pub mod performance_capture;
pub mod performance_capture_file;
pub mod performance_recorder;
#[cfg(feature = "sftp")]
pub mod sftp_host_key;
mod sftp_settings;
mod source_authority;
/// The Workbench State Document: the remembered layout and presentation choices.
pub mod workbench_state;
pub mod workspace_browser;
pub mod workspace_root;

pub use host::*;
pub use prisena_model::CommandResult;
pub use source_authority::LocalSourceSelection;

pub mod model {
    pub use prisena_model::{CommandResult, FileStamp, OpenBudgetPolicy};
}

#[cfg(all(test, feature = "storage-browser-measurements"))]
mod wp7_measurement_allocator;
