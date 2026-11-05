//! The `parquet` plugin's wire types: the payloads its native crate and its
//! frontend exchange through the Host, which passes them on without decoding
//! them.
//!
//! The Quick Look block is the one such payload today. Its seed is the
//! `custom` block's payload (`plugins/formats/parquet/native/src/document.rs`),
//! its request is the private request of the `parquet.quick-look` retained
//! projection, and its account is that projection's answer
//! (`prisena_parquet::quick_look`).
//!
//! The crate is engine-free because the schema export compiles it:
//! `crates/prisena-schemas` registers the roots, and `bun run wire:write`
//! generates the TypeScript types and validators the plugin's renderer decodes
//! with.

pub mod quick_look;

#[cfg(test)]
mod funded_allocation_probe;
