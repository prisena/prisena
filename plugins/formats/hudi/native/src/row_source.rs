//! Original Query-paid Hudi source and value handoff.
//!
//! Source implementation for COW and finite legacy MOR snapshots. The private
//! bridge retains each checked physical lease through returned buffers; the
//! operational scope is separately stopped/drained. MOR completes full-input
//! framing/records/typed selection before output. Combined runtime/native
//! qualification remains required; this source is not an accepted result.
mod failure;
mod logical_schema;
pub(crate) use logical_schema::META;
mod policy;
mod query;
mod ranges;
mod scan;
pub(super) use query::{LocalBinding, bind, bind_local};
mod read_allocation;
mod value_alias;
#[cfg(test)]
pub(crate) mod value_alias_tests;

#[cfg(test)]
mod value_owner_tests;

// Actual private MOR source preparation; complete W admission is separate.
mod mor_identity;
mod mor_plan;
mod mor_policy;

// Actual full-input W producer and selected-original-row constructor; unqualified.
mod mor_scan;

// Exact original value-owner/output helper imported and owned by Root.
mod original_row;
