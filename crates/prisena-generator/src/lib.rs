//! Offline test-data creation, independent of the inspection and desktop shells.
//!
//! Writers receive only one newly owned output tree. Runtime ownership, bounded
//! status, cancellation and publication stay behind a separate small interface.

#[cfg(feature = "avro-writer")]
mod avro_generation;
#[cfg(feature = "csv-writer")]
mod csv_generation;
mod dataset;
#[cfg(feature = "delta-writer")]
mod delta_generation;
#[cfg(feature = "all-writers")]
mod generation;
#[cfg(feature = "hudi-writer")]
mod hudi_generation;
#[cfg(feature = "hudi-writer")]
mod hudi_runtime;
#[cfg(feature = "iceberg-writer")]
mod iceberg_generation;
pub mod options;
#[cfg(feature = "orc-writer")]
mod orc_generation;
#[cfg(feature = "orc-writer")]
mod orc_runtime;
#[cfg(feature = "paimon-writer")]
mod paimon_generation;
#[cfg(feature = "parquet-writer")]
mod parquet_generation;
#[cfg(feature = "all-writers")]
pub mod runtime;
pub mod types;
mod writers;

#[cfg(feature = "avro-writer")]
pub use avro_generation::generate_avro;
#[cfg(feature = "csv-writer")]
pub use csv_generation::generate_csv;
#[cfg(feature = "delta-writer")]
pub use delta_generation::generate_delta;
#[cfg(feature = "all-writers")]
pub use generation::generate;
#[cfg(feature = "hudi-writer")]
pub use hudi_generation::generate_hudi;
#[cfg(feature = "hudi-writer")]
pub use hudi_runtime::HudiRuntime;
#[cfg(feature = "iceberg-writer")]
pub use iceberg_generation::generate_iceberg;
pub use options::*;
#[cfg(feature = "orc-writer")]
pub use orc_generation::generate_orc;
#[cfg(feature = "orc-writer")]
pub use orc_runtime::OrcRuntime;
#[cfg(feature = "paimon-writer")]
pub use paimon_generation::generate_paimon;
#[cfg(feature = "parquet-writer")]
pub use parquet_generation::generate_parquet;
pub use types::*;
