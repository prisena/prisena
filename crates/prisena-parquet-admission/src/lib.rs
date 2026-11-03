//! Source-neutral bounded protocols and optional checked physical rows; no source authority.
mod footer;
mod header;

#[cfg(feature = "metadata-admission")]
pub use footer::{
    FooterMetadataStats, FooterSchemaStats, MAX_METADATA_SCHEMA_DEPTH, inspection_footer_ceiling,
    preflight_footer_allocations, preflight_footer_inspection, preflight_footer_schema,
};

pub use footer::{
    FooterError, FooterLimit, FooterLimits, FooterStats, FooterSyntax, preflight_footer,
};
pub use header::{PageHeaderProtocol, decode_page_header, page_header_allocation_bytes};

#[cfg(test)]
mod adversarial;

#[cfg(feature = "physical")]
pub mod physical;

#[cfg(all(test, feature = "physical"))]
mod physical_acceptance;
