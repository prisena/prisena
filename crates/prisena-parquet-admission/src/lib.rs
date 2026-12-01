//! Source-neutral bounded protocols and optional checked physical rows; no source authority.
mod footer;
mod header;
mod hybrid;

pub use footer::{
    FooterError, FooterLimit, FooterLimits, FooterStats, FooterSyntax, preflight_footer,
};
pub use header::{PageHeaderProtocol, decode_page_header, page_header_allocation_bytes};
pub use hybrid::{HybridError, walk_dictionary_indices, walk_hybrid};

#[cfg(test)]
mod adversarial;

#[cfg(feature = "physical")]
pub mod physical;

#[cfg(all(test, feature = "physical"))]
mod physical_acceptance;
