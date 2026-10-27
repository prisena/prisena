//! Bounded Paimon metadata protocols, independent of paths and execution.
//!
//! This leaf owns format interpretation. It grants no source, Session, Query
//! or native authority. Callers must prepay the selected allocation cohort and
//! retain original owners through every derived value, including failures.

pub mod append;
pub mod avro;
pub mod deletion_association;
pub mod deletion_vector;
pub mod field_mapping;
pub mod json;
pub mod manifest;
pub mod merge;
pub mod normalize;
pub mod ocf;
pub mod partition;
pub mod pk;
#[cfg(feature = "metadata-zstd")]
pub mod zstd;

#[cfg(all(test, feature = "metadata-zstd"))]
mod metadata_tests;
