//! Native Local filesystem namespace observations.

#[cfg(all(target_os = "macos", feature = "ftps"))]
pub(crate) mod ftps;
#[cfg(all(target_os = "macos", feature = "hdfs"))]
pub(crate) mod hdfs;
#[cfg(target_os = "macos")]
pub(crate) mod local;
#[cfg(all(target_os = "macos", feature = "s3"))]
pub(crate) mod s3;
#[cfg(all(target_os = "macos", feature = "sftp"))]
pub(crate) mod sftp;
#[cfg(all(
    target_os = "macos",
    any(feature = "ftps", feature = "hdfs", feature = "s3", feature = "sftp")
))]
mod storage;
