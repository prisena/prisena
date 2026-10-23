//! Bounded Object Container File framing/schema capture and checked records.
//!
//! Sources are delivered Read + Seek values. Framing capture seeks past stored
//! payloads and records declared counts; it is not full datum validation.
//! Source authority, component admission, source fences and scheduling remain
//! with the caller. The checked-records feature selects the already maintained
//! synchronous Arrow reader. It creates no new complete-preflight proof.

mod allocation;
mod bounds;
mod capture;
#[cfg(feature = "checked-records")]
mod reader;
mod schema;

#[cfg(feature = "complete-records")]
pub mod complete;

use allocation::reserve_one;
// Keep the concrete declaration names so mechanical extraction also preserves
// their existing derived Debug text. The shared public vocabulary is Ocf*.
pub(crate) use bounds::AvroOpenBudget;
#[cfg(feature = "checked-records")]
pub(crate) use capture::AvroInspection;
pub(crate) use schema::AvroSchemaNode;

pub use bounds::AvroOpenBudget as OcfOpenBudget;
pub use capture::{
    AvroBlock as OcfBlock, AvroInspection as OcfInspection, AvroMetadata as OcfMetadata, inspect,
};
#[cfg(feature = "checked-records")]
pub use reader::{
    AvroBatchReader as OcfBatchReader, AvroReadBudget as OcfReadBudget, arrow_schema,
    decode_block_payload, read_batches,
};
pub use schema::AvroSchemaNode as OcfSchemaNode;

#[cfg(test)]
mod tests;
