//! Offline test-data creation, independent of the inspection and desktop shells.
//!
//! Writers receive only one newly owned output tree. Runtime ownership, bounded
//! status, cancellation and publication stay behind a separate small interface.

#[cfg(feature = "avro-writer")]
mod avro_generation;
#[cfg(feature = "csv-writer")]
mod csv_generation;
#[cfg(any(
    feature = "parquet-writer",
    feature = "avro-writer",
    feature = "csv-writer",
    feature = "paimon-writer",
    feature = "iceberg-writer",
    feature = "delta-writer"
))]
mod dataset;
#[cfg(feature = "delta-writer")]
mod delta_generation;
#[cfg(feature = "all-writers")]
mod generation;
#[cfg(feature = "iceberg-writer")]
mod iceberg_generation;
pub mod options;
#[cfg(feature = "paimon-writer")]
mod paimon_generation;
#[cfg(feature = "parquet-writer")]
mod parquet_generation;
pub mod types;
#[cfg(any(
    feature = "parquet-writer",
    feature = "avro-writer",
    feature = "csv-writer",
    feature = "paimon-writer",
    feature = "iceberg-writer",
    feature = "delta-writer"
))]
mod writers;

#[cfg(feature = "avro-writer")]
pub use avro_generation::generate_avro;
#[cfg(feature = "csv-writer")]
pub use csv_generation::generate_csv;
#[cfg(feature = "delta-writer")]
pub use delta_generation::generate_delta;
#[cfg(feature = "all-writers")]
pub use generation::generate;
#[cfg(feature = "iceberg-writer")]
pub use iceberg_generation::generate_iceberg;
pub use options::*;
#[cfg(feature = "paimon-writer")]
pub use paimon_generation::generate_paimon;
#[cfg(feature = "parquet-writer")]
pub use parquet_generation::generate_parquet;
pub use types::*;
