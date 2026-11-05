//! What a Prisena format plugin's native crate builds on.
//!
//! A plugin crate (`plugins/formats/<id>/native`) depends on this SDK and on
//! its own leaf crates, never on the Worker. It implements the
//! `<Plugin>Functions` trait the generator renders from its `plugin.json`
//! into `declaration.generated.rs`, and keeps its Sessions in a
//! [`session_store::SessionStore`]. The Worker binary (`prisena-default-worker`)
//! compiles each selected plugin crate behind its `plugin-<id>` feature and
//! serves one of them per process (ADR-0155).
//!
//! - [`adapter`]: the adapter a process serves and the Query table a plugin
//!   binds for the runtime's Query service;
//! - [`plugin`], [`catalog`], [`plugin_support`]: declared facts, the catalog
//!   contribution they imply, and bounded private payloads;
//! - [`document_support`], [`tabular_frame`]: Inspection Document results and
//!   `rows` windows;
//! - [`session_store`], [`session_admission`]: retained Sessions under the
//!   Open's frozen policy;
//! - [`local_source`]: a delivered local file read at explicit positions,
//!   checked against the revision its descriptor stated (ADR-0165);
//! - [`blocking_source`]: a bounded synchronous reader as a fresh DataFusion
//!   scan, with producer drain before the final source Revision fence;
//! - [`metadata_table`]: a table plugin's SQL metadata tables, built from
//!   retained Session rows and paid from the Query's planning P (ADR-0234);
//! - `remote_store` (feature `remote`): the S3-compatible transport a plugin
//!   that reads remote sources uses.

pub mod adapter;
pub mod blocking_source;
pub mod catalog;
pub mod document_support;
pub mod encoding_scope;
#[cfg(test)]
mod funding_test_alloc;
pub mod hdfs_session_store;
pub mod local_context;
pub mod local_source;
pub mod local_table;
pub mod metadata_table;
pub mod plugin;
pub mod plugin_support;
pub mod query_funding;
mod query_funding_driver;
pub mod range_channel;
pub mod range_storage;
#[cfg(feature = "remote")]
pub mod remote_store;
mod rows_annotation_funding;
pub mod rows_frame_funding;
pub mod session_admission;
pub mod session_store;
pub mod tabular_frame;

/// Existing public leaf types for in-crate Host/Worker probes. No Job/source
/// authority constructor or default application surface is added.
#[cfg(feature = "test-support")]
pub mod table_source_test_support {
    pub use crate::local_table::{
        capture_with_native_access_observer, capture_with_native_listing_observer,
    };
    pub use bytes::Bytes;
    pub use prisena_capture::{CaptureLimits, CaptureRuntime, ResourceDelta};
}

/// Load what a Worker process can no longer reach once it is confined
/// (ADR-0167): with the remote transport, the system's TLS trust roots. The
/// Worker calls this before it enters its profile.
pub fn prepare_confined_process() {
    #[cfg(feature = "remote")]
    remote_store::preload_trust_roots();
}

// Prior original-W invoice for staged, already-source-funded nested Rows.
pub mod nested_rows_frame_funding;
