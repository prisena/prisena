//! Avro OCF compatibility surface over the shared bounded OCF implementation.
//!
//! Open still reads only Header/framing/sync and seeks past stored payloads.
//! Existing callers retain their public names, bounds, String errors, checked
//! codecs, Header replay, prefix/full-scan semantics and source ownership.

pub use prisena_ocf::{
    OcfBatchReader as AvroBatchReader, OcfBlock as AvroBlock, OcfInspection as AvroInspection,
    OcfMetadata as AvroMetadata, OcfOpenBudget as AvroOpenBudget, OcfReadBudget as AvroReadBudget,
    OcfSchemaNode as AvroSchemaNode, arrow_schema, decode_block_payload, inspect, read_batches,
};

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

#[cfg(test)]
mod tests;
