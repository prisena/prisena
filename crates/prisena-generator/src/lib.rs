//! Offline test-data creation, independent of the inspection and desktop shells.
//!
//! Writers receive only one newly owned output tree. Runtime ownership, bounded
//! status, cancellation and publication stay behind a separate small interface.

#[cfg(feature = "parquet-writer")]
mod dataset;
pub mod options;
#[cfg(feature = "parquet-writer")]
mod parquet_generation;
pub mod types;
#[cfg(feature = "parquet-writer")]
mod writers;

pub use options::*;
#[cfg(feature = "parquet-writer")]
pub use parquet_generation::generate_parquet;
pub use types::*;
