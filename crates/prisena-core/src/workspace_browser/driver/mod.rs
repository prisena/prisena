//! Native Local filesystem namespace observations.

#[cfg(all(target_os = "macos", feature = "hdfs"))]
pub(crate) mod hdfs;
#[cfg(target_os = "macos")]
pub(crate) mod local;
