//! Original Query-paid Hudi COW source and value handoff.
//!
//! Prepared implementation under H3. Its private value bridge retains the same
//! checked physical lease through every returned buffer; the operational read
//! scope is separately stopped/drained. Native provider wiring is in progress.
mod failure;
mod logical_schema;
mod policy;
mod query;
mod ranges;
mod scan;
pub(super) use query::{bind, bind_local};
mod read_allocation;
mod value_alias;
#[cfg(test)]
pub(crate) mod value_alias_tests;

#[cfg(test)]
mod value_owner_tests;
