//! Checked physical Parquet preparation and selected-column reading.
//!
//! The caller owns immutable source bytes and the shared resource ledger.
//! Permits remain held for every overlapping preparation/reader allocation.

mod cursor;
mod flat_owned;
mod footer_evidence;
mod gzip;
mod levels;
mod owned;
mod owned_arrow_batch;
mod pages;
mod payload;
mod prepared;
mod ranges;
mod read_metadata;
mod reader;
mod scalar;
mod schema;
mod schema_only;

pub use footer_evidence::{
    FooterColumn, FooterEvidence, FooterRowGroup, FooterSchemaNode, FooterStatisticsCoverage,
};
pub use owned::{
    OwnedBatches, OwnedPhysicalBatch, OwnedPreparedParquet, PhysicalBatchLease, prepare_owned,
    prepare_owned_with_options,
};
pub use owned_arrow_batch::ForwardedRangeBatch;
pub use prepared::{PreparedParquet, prepare, prepare_with_options};
pub use ranges::{
    ExactRangeSource, RangeBatchLease, RangeBatches, RangeIoStats, RangeLimits, RangePhysicalBatch,
    RangePreparedParquet, RangePurpose, SchemaRangeBatches, prepare_ranges,
    prepare_ranges_with_options,
};
pub use read_metadata::PhysicalReadMetadata;
pub use reader::PhysicalReadStats;
pub use schema::OwnedArrowSchema;
pub use schema_only::{PhysicalSchema, PhysicalSchemaLease};

use crate::{FooterError, FooterLimits};
use std::fmt;

/// Explicit checked decoder options. Default retains the existing
/// UNCOMPRESSED/SNAPPY subset; opting into GZIP grants no source/row authority.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PhysicalOptions {
    gzip: bool,
    hudi_v6: bool,
}
impl PhysicalOptions {
    /// Add bounded single-member RFC1952 GZIP Pages to the existing subset.
    pub const fn gzip_pages() -> Self {
        Self {
            gzip: true,
            hudi_v6: false,
        }
    }
    /// Exact bounded inventoried v6 COW physical types/collection forms plus
    /// single-member GZIP. This grants no source, table or native row authority.
    pub const fn hudi_v6_cow() -> Self {
        Self {
            gzip: true,
            hudi_v6: true,
        }
    }
    pub(super) const fn admits_hudi_v6(self) -> bool {
        self.hudi_v6
    }
    pub(super) const fn admits_gzip(self) -> bool {
        self.gzip
    }
}

/// One operation's cooperative lifetime and shared working-memory ledger.
/// `Permit` must release the corresponding reservation when dropped. A caller
/// retaining cloned Arrow buffers must retain their covering permit too.
pub trait PhysicalControl {
    type Error;
    type Permit;
    fn checkpoint(&mut self) -> Result<(), Self::Error>;
    fn reserve(&mut self, bytes: u64) -> Result<Self::Permit, Self::Error>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PhysicalError<E> {
    Invalid(&'static str),
    Unsupported(&'static str),
    Limit(&'static str),
    Allocation,
    Footer(FooterError<E>),
    Interrupted(E),
}
impl<E> PhysicalError<E> {
    pub fn into_interrupted(self) -> Option<E> {
        match self {
            Self::Interrupted(error) | Self::Footer(FooterError::Interrupted(error)) => Some(error),
            _ => None,
        }
    }
}
impl<E: fmt::Display> fmt::Display for PhysicalError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(reason) => write!(f, "Invalid physical Parquet: {reason}"),
            Self::Unsupported(reason) => write!(f, "Unadmitted physical Parquet: {reason}"),
            Self::Limit(axis) => write!(f, "Physical Parquet limit exceeded: {axis}"),
            Self::Allocation => f.write_str("Cannot reserve admitted physical Parquet storage"),
            Self::Footer(error) => write!(f, "Physical Parquet footer: {error}"),
            Self::Interrupted(error) => write!(f, "Physical Parquet interrupted: {error}"),
        }
    }
}
impl<E: fmt::Debug + fmt::Display> std::error::Error for PhysicalError<E> {}

/// Shipped ceilings; the caller may narrow every field. This is an accounted
/// policy over the admitted synchronous subset, not process RSS or a hard
/// interrupt within an upstream codec/Arrow unit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PhysicalLimits {
    pub footer: FooterLimits,
    pub max_file_bytes: usize,
    pub max_schema_depth: usize,
    pub max_leaves: usize,
    pub max_path_bytes: usize,
    pub max_path_slots: usize,
    pub max_name_bytes: usize,
    pub max_column_values: usize,
    pub max_pages: usize,
    pub max_header_bytes: usize,
    pub max_page_bytes: usize,
    pub max_dictionary_values: usize,
    pub max_dictionary_bytes: usize,
    pub max_scalar_bytes: usize,
    pub max_expanded_binary_bytes: usize,
    pub max_decoded_bytes: usize,
    /// Shared charged logical units throughout preparation, including both
    /// footer walks and prepaid constructor traversal. Never CPU instructions.
    pub max_work_steps: usize,
    pub max_values_per_row: usize,
    pub max_batch_rows: usize,
    pub max_working_bytes: u64,
}
impl Default for PhysicalLimits {
    fn default() -> Self {
        Self {
            footer: FooterLimits::default(),
            max_file_bytes: 8 * 1024 * 1024,
            max_schema_depth: 32,
            max_leaves: 512,
            max_path_bytes: 4 * 1024 * 1024,
            max_path_slots: 16_384,
            max_name_bytes: 1024,
            max_column_values: 262_144,
            max_pages: 4096,
            max_header_bytes: 64 * 1024,
            max_page_bytes: 2 * 1024 * 1024,
            max_dictionary_values: 16_384,
            max_dictionary_bytes: 8 * 1024 * 1024,
            max_scalar_bytes: 64 * 1024,
            max_expanded_binary_bytes: 32 * 1024 * 1024,
            max_decoded_bytes: 32 * 1024 * 1024,
            max_work_steps: 64 * 1024 * 1024,
            max_values_per_row: 4096,
            max_batch_rows: 256,
            max_working_bytes: 64 * 1024 * 1024,
        }
    }
}
impl PhysicalLimits {
    /// Named finite metadata profile for the inventoried Hudi v6 COW members.
    /// Only footer input/single/aggregate binary caps become512KiB. Callers may
    /// narrow every field; `hudi_v6_cow` decoder options never widen this value.
    pub fn hudi_v6_cow() -> Self {
        Self {
            footer: crate::footer::PhysicalFooterProfile::HudiV6.limits(),
            ..Self::default()
        }
    }
    pub(super) fn validate<E>(&self) -> Result<(), PhysicalError<E>> {
        let d = Self::default();
        macro_rules! ceilings {($($field:ident),+ $(,)?) => {$(
            if self.$field > d.$field { return Err(PhysicalError::Limit(stringify!($field))); }
        )+};}
        ceilings!(
            max_file_bytes,
            max_schema_depth,
            max_leaves,
            max_path_bytes,
            max_path_slots,
            max_name_bytes,
            max_column_values,
            max_pages,
            max_header_bytes,
            max_page_bytes,
            max_dictionary_values,
            max_dictionary_bytes,
            max_scalar_bytes,
            max_expanded_binary_bytes,
            max_decoded_bytes,
            max_work_steps,
            max_values_per_row,
            max_batch_rows,
            max_working_bytes
        );
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn test_arrow_handoffs() -> usize {
    reader::arrow_handoffs()
}
