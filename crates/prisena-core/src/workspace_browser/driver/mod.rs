//! Namespace Driver implementations, not part of the frozen contract.
//!
//! WP4, WP5, WP-H1, WP10a and WP11a respectively add the `local`, `s3`,
//! `hdfs`, `sftp` and `ftp` submodule declarations here. The coordinator merges
//! module-list conflicts; no source is installed by this skeleton.
pub(crate) mod ftp;
pub(crate) mod hdfs;
#[cfg(target_os = "macos")]
pub(crate) mod local;
pub(crate) mod s3;
pub(crate) mod sftp;
