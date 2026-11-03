//! ADR-0254: the fixed Reader integer is a Source correlation identity.
//! It is not a hash, parser or replacement for the opaque registry Revision.
use super::{Identity, SelectedHostError, SelectedHostErrorCode, funding_error};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_SOURCE_EPOCH: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy)]
pub(super) struct SourceEpoch(u64);
fn take_epoch(counter: &AtomicU64) -> Result<SourceEpoch, SelectedHostError> {
    counter
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |next| {
            if next == 0 { None } else { next.checked_add(1) }
        })
        .map(SourceEpoch)
        .map_err(|_| funding_error(SelectedHostErrorCode::CapacityExceeded))
}
pub(super) fn next_source_epoch() -> Result<SourceEpoch, SelectedHostError> {
    take_epoch(&NEXT_SOURCE_EPOCH)
}

/// Readonly native view borrowed from one original paid retained owner. No
/// public constructor/Default/decoder can turn a caller tuple into this view.
pub struct HdfsSourceCorrelation<'a> {
    identity: &'a Identity,
}
pub(super) fn correlation(identity: &Identity) -> HdfsSourceCorrelation<'_> {
    HdfsSourceCorrelation { identity }
}
impl HdfsSourceCorrelation<'_> {
    pub fn connection_id(&self) -> &str {
        &self.identity.connection
    }
    pub fn connection_revision(&self) -> &str {
        &self.identity.revision
    }
    pub fn credential_binding_id(&self) -> &str {
        &self.identity.binding
    }
    pub fn source_reference(&self) -> &str {
        &self.identity.source
    }
    /// Written to legacy-named Correlation.connection_revision. Full actual
    /// opaque revision fences continue to use connection_revision() above.
    pub fn source_epoch(&self) -> u64 {
        self.identity.source_epoch.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_source_epochs_never_reuse_wrap_or_accept_zero() {
        let counter = AtomicU64::new(1);
        assert_eq!(take_epoch(&counter).unwrap().0, 1);
        assert_eq!(take_epoch(&counter).unwrap().0, 2);
        let exhausted = AtomicU64::new(u64::MAX - 1);
        assert_eq!(take_epoch(&exhausted).unwrap().0, u64::MAX - 1);
        assert!(take_epoch(&exhausted).is_err());
        assert_eq!(exhausted.load(Ordering::Acquire), u64::MAX);
        let invalid = AtomicU64::new(0);
        assert!(take_epoch(&invalid).is_err());
        assert_eq!(invalid.load(Ordering::Acquire), 0);
    }
}
