//! Complete, bounded validation of an immutable OCF body.
//!
//! This opt-in API admits only its named constructor/codec cohort. It grants no
//! filesystem, format, Session, future Job or later materializer authority.
//! Legacy APIs retain their existing ownership and decode policy; shared schema
//! admission additionally rejects the two documented Value representation keys.
//! Metered key checks can change work/checkpoint traces, requiring fresh gates.
//!
//! All aliases of visited Arrow buffers require the returned success OR failure
//! to remain alive. A raw Array clone carries no automatic permit. Caller-made
//! copies and callback-owned errors need their own same-ledger covering owners.
mod admission;
mod capture_costs;
mod complete_metadata;
#[cfg(test)]
mod complete_scalar;
mod constructor_counts;
#[cfg(feature = "complete-native-deflate")]
mod deflate_prepass;
#[cfg(test)]
mod flat_costs;
#[cfg(test)]
mod flat_family;
mod metadata_costs;
mod metadata_family;
mod record_scan;
mod requested_layouts;
#[cfg(test)]
mod tests;

use crate::{OcfInspection, OcfOpenBudget};
pub use admission::{
    Cause as CompleteCause, Control as CompleteControl, OwnedCheck as CompleteCheck,
};
use arrow_array::RecordBatch;
pub use capture_costs::{HeaderCosts as CompleteHeaderCosts, SchemaCosts as CompleteSchemaCosts};
pub use complete_metadata::{
    CompressionProfile as CompleteCompression, Profile as CompleteProfile,
};
pub use metadata_costs::Costs as CompleteWorkingCosts;
pub use metadata_family::FamilyId as CompleteSchemaFamily;
pub use record_scan::Observation as CompleteObservation;
use std::fmt;
use std::sync::Arc;

/// Per-source permission. Compiling another codec never broadens this policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompleteCodec {
    Null,
    /// Allows null and exact raw Deflate; the receipt preserves the actual codec.
    /// Requires the explicit supported-cohort gate: flate2=1.1.9, selected
    /// zlib-rs=0.6.6 rust allocator, no C backend, and the same final reader edge.
    #[cfg(feature = "complete-native-deflate")]
    NativeZlibRsDeflateV1,
}

/// Full all-column validation over the exact body, with its original owners.
/// No Clone or consuming raw-reader/permit extraction is provided.
pub struct CompleteOcf<P, O> {
    inner: complete_metadata::CompleteMetadataOcf<P, O>,
}
impl<P, O> CompleteOcf<P, O> {
    pub fn profile(&self) -> &CompleteProfile {
        &self.inner.profile
    }
    pub fn working_costs(&self) -> &CompleteWorkingCosts {
        &self.inner.costs
    }
    pub fn observation(&self) -> CompleteObservation {
        self.inner.observation()
    }
    pub fn inspection(&self) -> &OcfInspection {
        self.inner.inspection()
    }
    /// Identity within this owned validation; not a future source/reparse grant.
    pub fn matches_source(&self, source: &Arc<[u8]>) -> bool {
        self.inner.matches_source(source)
    }
}
impl<P, O> fmt::Debug for CompleteOcf<P, O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CompleteOcf")
            .field("profile", self.profile())
            .field("observation", &self.observation())
            .finish_non_exhaustive()
    }
}

/// The cause and its prior guards cannot be moved apart. Keep this value alive
/// until every visitor-retained raw alias is released, including failure paths.
pub struct CompleteFailure<E, P> {
    inner: admission::Error<E, P>,
}
impl<E, P> CompleteFailure<E, P> {
    pub fn cause(&self) -> &CompleteCause<E> {
        &self.inner.cause
    }
}
impl<E: fmt::Debug, P> fmt::Debug for CompleteFailure<E, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.inner.fmt(f)
    }
}
impl<E: fmt::Display, P> fmt::Display for CompleteFailure<E, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.cause() {
            CompleteCause::Interrupted(e) => write!(f, "OCF validation interrupted: {e}"),
            CompleteCause::Resource(e) => write!(f, "OCF working admission refused: {e}"),
            CompleteCause::Invalid(e) => write!(f, "Invalid complete OCF input: {e}"),
            CompleteCause::Unsupported(e) => write!(f, "Unsupported complete OCF profile: {e}"),
        }
    }
}
impl<E: std::error::Error + 'static, P> std::error::Error for CompleteFailure<E, P> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self.cause() {
            CompleteCause::Interrupted(e) | CompleteCause::Resource(e) => Some(e),
            CompleteCause::Invalid(_) | CompleteCause::Unsupported(_) => None,
        }
    }
}

/// A success or owning failure retaining the caller's original permit types.
pub type CompleteResult<E, P, O> = Result<CompleteOcf<P, O>, CompleteFailure<E, P>>;

/// Validate every stored block and every writer column, without a row limit.
///
/// `source_owner` already covers the supplied Arc's allocation. New internal
/// buffers obtain prior permits from `control`, in that SAME ledger. Callbacks
/// are synchronous; their new data/error copies require caller-owned permits.
/// The first original typed cancellation/resource failure is preserved.
///
/// This first profile is fixed at source 1 MiB, Header 256 KiB, 4096 records,
/// batch 64, expanded 256 nodes, value 64 KiB and checked batch accounted bytes 2 MiB. Native Deflate
/// additionally caps decoded 1 MiB per block / 4 MiB aggregate and 8192 / 32768 calls.
/// These finite prerequisites do not declare general table-format capability.
pub fn check_complete<C, O, H, V>(
    source: Arc<[u8]>,
    source_owner: O,
    codec: CompleteCodec,
    control: &mut C,
    owned: CompleteCheck<C::Error>,
    header: H,
    visitor: V,
) -> CompleteResult<C::Error, C::Permit, O>
where
    C: CompleteControl,
    H: FnMut(&OcfInspection, &mut C) -> Result<(), CompleteCause<C::Error>>,
    V: FnMut(&RecordBatch, &mut C) -> Result<(), CompleteCause<C::Error>>,
{
    let open = metadata_budget();
    let result = match codec {
        CompleteCodec::Null => complete_metadata::complete(
            source,
            source_owner,
            &open,
            control,
            owned,
            header,
            visitor,
        ),
        #[cfg(feature = "complete-native-deflate")]
        CompleteCodec::NativeZlibRsDeflateV1 => complete_metadata::complete_native(
            source,
            source_owner,
            &open,
            control,
            owned,
            header,
            visitor,
        ),
    };
    result
        .map(|inner| CompleteOcf { inner })
        .map_err(|inner| CompleteFailure { inner })
}
fn metadata_budget() -> OcfOpenBudget {
    OcfOpenBudget {
        max_source_bytes: 1024 * 1024,
        max_header_bytes: 256 * 1024,
        max_retained_bytes: 8 * 1024 * 1024,
        max_metadata_entries: 64,
        max_schema_nodes: 512,
        max_schema_depth: 32,
        max_string_bytes: 16 * 1024,
        max_blocks: 256,
        max_stored_block_bytes: 1024 * 1024,
        max_records_per_block: 4096,
        max_total_records: 4096,
    }
}
