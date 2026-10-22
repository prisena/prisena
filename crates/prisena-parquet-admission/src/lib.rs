//! Source-neutral bounded protocol primitives; no source authority or row admission.
mod footer;
mod header;

pub use footer::{
    FooterError, FooterLimit, FooterLimits, FooterStats, FooterSyntax, preflight_footer,
};
pub use header::{PageHeaderProtocol, decode_page_header, page_header_allocation_bytes};

#[cfg(test)]
mod adversarial;
