//! A read-only native storage module. User SQL remains DataFusion-owned.
//!
//! The optional `native` feature selects exact public C API v1, not a system
//! library or the Arrow-60 wrapper. Managed admission is separate from the
//! explicitly unqualified C++ heap, RSS and physical-read volume (proposed
//! ADR-0218). The metadata-only DuckDB development plugin selects this module;
//! paired application/native acceptance remains a separate gate.

mod admission;
#[cfg(feature = "native")]
mod arrow_storage;
mod error;
mod identifier;
mod limits;
#[cfg(all(test, feature = "native"))]
#[path = "../../prisena-format-worker-runtime/src/sandbox.rs"]
mod native_test_sandbox;
mod types;

pub use admission::{ManagedBudget, ManagedBytes, ManagedBytesBuilder, ManagedSnapshot};
pub use error::{Error, ErrorCode, Result};
pub use identifier::Identifier;
pub use limits::{OpenLimits, ScanLimits};
pub use types::{PrimitiveType, TimestampUnit, TypeSupport};

#[cfg(feature = "native")]
mod native;
#[cfg(feature = "native")]
pub use native::{
    CatalogView, ColumnView, ConstraintKind, ConstraintView, Database, ObjectKind,
    OperationControl, RowAvailability, ScanAccount, ScanCursor, ScanStopHandle,
    ScanValueRetirement, SchemaView, TableId, TableView,
};

pub const EXPECTED_NATIVE_VERSION: &str = "v2.0.0-dev88614";
pub const EXPECTED_NATIVE_SOURCE_ID: &str = "d54cbbe3df";
