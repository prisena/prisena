//! Move an already funded immutable payload through result retention/framing.
//! This carrier grants no memory, source, Session or Job-account authority.
use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

pub(crate) trait PayloadOwner: AsRef<[u8]> + Send + Sync {}
impl<T: AsRef<[u8]> + Send + Sync> PayloadOwner for T {}

/// Only the genuine original Open receiver constructs this nominal identity.
/// Its canonical retirement owner keeps ledger/account alive through every
/// private payload/transfer alias, so these read-only keys cannot be reused.
#[derive(Clone, Copy)]
pub(crate) struct OpenPayloadIdentity {
    pub(crate) original: usize,
    pub(crate) receiver: (usize, u64),
}
#[derive(Clone)]
pub(crate) struct CanonicalHdfsOpen {
    owner: Arc<dyn PayloadOwner>,
    identity: OpenPayloadIdentity,
}
#[derive(Clone)]
enum Storage {
    Bytes(Vec<u8>),
    Shared(Arc<dyn PayloadOwner>),
    LiveRead(Arc<crate::projection_memory::LiveReadResultPayload>),
    CurrentProjection(crate::projection_memory::ProjectionOwned),
    HdfsOpen(CanonicalHdfsOpen),
}

/// Exact adapter bytes, optionally inseparable from their original owner.
///
/// Ordinary Vec producers retain their existing allocation/copy behavior. An
/// owned producer creates and pays for its original Arc before calling
/// `from_shared_owner`; unsizing and later shared clones allocate nothing.
/// There is deliberately no extraction of a Vec from the owned variant.
#[derive(Clone)]
pub struct AdapterPayload(Storage);
impl AdapterPayload {
    pub fn from_shared_owner<T>(owner: Arc<T>) -> Self
    where
        T: AsRef<[u8]> + Send + Sync + 'static,
    {
        Self(Storage::Shared(owner))
    }

    pub(crate) fn from_live_read_result(
        owner: Arc<crate::projection_memory::LiveReadResultPayload>,
    ) -> Self {
        Self(Storage::LiveRead(owner))
    }

    pub(crate) fn from_native_hdfs_open<T: AsRef<[u8]> + Send + Sync + 'static>(
        owner: Arc<T>,
        identity: OpenPayloadIdentity,
    ) -> Self {
        Self(Storage::HdfsOpen(CanonicalHdfsOpen { owner, identity }))
    }
    pub(crate) fn validate_native_hdfs_open(
        &self,
        context: &crate::JobExecutionContext,
        execution: &crate::HdfsExecutionHandle,
    ) -> Result<(), crate::PayloadMemoryError> {
        let Storage::HdfsOpen(owner) = &self.0 else {
            return Err(crate::PayloadMemoryError::Foreign);
        };
        let receiver = context
            .open_result_receiver()
            .ok_or(crate::PayloadMemoryError::Foreign)?;
        if owner.identity.original != execution.original_identity()
            || owner.identity.receiver != receiver.native_identity()
        {
            return Err(crate::PayloadMemoryError::Foreign);
        }
        Ok(())
    }
    pub(crate) fn validate_owned_current_projection(
        &self,
        current: &crate::RetainedProjectionContext,
    ) -> Result<(), crate::PayloadMemoryError> {
        let Storage::CurrentProjection(owner) = &self.0 else {
            return Err(crate::PayloadMemoryError::Foreign);
        };
        owner.validate_current(current)
    }
    pub(crate) fn from_current_projection(
        owner: crate::projection_memory::ProjectionOwned,
    ) -> Self {
        Self(Storage::CurrentProjection(owner))
    }

    pub(crate) fn validate_live_read_result(
        &self,
        current: Option<&crate::LiveReadResultReceiver>,
    ) -> Result<(), crate::PayloadMemoryError> {
        match (current, &self.0) {
            (Some(receiver), Storage::LiveRead(payload)) => receiver.validate_payload(payload),
            // A local callback must return this issuer's direct nominal owner.
            // Arbitrary Shared AsRef wrappers are opaque, so reject rather than
            // pretending to recursively inspect or authenticate their contents.
            (Some(_), _) | (None, Storage::LiveRead(_)) => Err(crate::PayloadMemoryError::Foreign),
            (None, _) => Ok(()), // Open/Query/legacy carriers keep their contract.
        }
    }

    pub(crate) fn validate_current_projection(
        &self,
        current: &crate::RetainedProjectionContext,
    ) -> Result<(), crate::PayloadMemoryError> {
        if let Storage::CurrentProjection(owner) = &self.0 {
            owner.validate_current(current)?;
        }
        Ok(())
    }

    pub fn as_slice(&self) -> &[u8] {
        match &self.0 {
            Storage::Bytes(bytes) => bytes,
            Storage::Shared(owner) => owner.as_ref().as_ref(),
            Storage::LiveRead(owner) => owner.as_ref().as_ref(),
            Storage::CurrentProjection(owner) => owner.as_ref(),
            Storage::HdfsOpen(owner) => owner.owner.as_ref().as_ref(),
        }
    }

    pub(crate) fn into_shared(self) -> SharedResultBytes {
        match self.0 {
            Storage::Bytes(bytes) => SharedResultBytes::Bytes(Arc::new(bytes)),
            Storage::Shared(owner) => SharedResultBytes::Owned(owner),
            Storage::LiveRead(owner) => SharedResultBytes::Owned(owner),
            Storage::CurrentProjection(owner) => SharedResultBytes::CurrentProjection(owner),
            Storage::HdfsOpen(owner) => SharedResultBytes::HdfsOpen(owner),
        }
    }
}
impl From<Vec<u8>> for AdapterPayload {
    fn from(bytes: Vec<u8>) -> Self {
        Self(Storage::Bytes(bytes))
    }
}
impl Deref for AdapterPayload {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.as_slice()
    }
}
impl AsRef<[u8]> for AdapterPayload {
    fn as_ref(&self) -> &[u8] {
        self.as_slice()
    }
}
impl fmt::Debug for AdapterPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AdapterPayload")
            .field("encoded_bytes", &self.len())
            .finish_non_exhaustive()
    }
}
impl<T: AsRef<[u8]> + ?Sized> PartialEq<T> for AdapterPayload {
    fn eq(&self, other: &T) -> bool {
        self.as_slice() == other.as_ref()
    }
}
impl Eq for AdapterPayload {}

/// A Results object and its active transfers share the original owner. Existing
/// evidence chunks already have their own Arc<Vec> payment and remain unchanged.
#[derive(Clone)]
pub(crate) enum SharedResultBytes {
    Bytes(Arc<Vec<u8>>),
    Owned(Arc<dyn PayloadOwner>),
    CurrentProjection(crate::projection_memory::ProjectionOwned),
    HdfsOpen(CanonicalHdfsOpen),
}
impl SharedResultBytes {
    pub(crate) fn as_slice(&self) -> &[u8] {
        match self {
            Self::Bytes(bytes) => bytes,
            Self::Owned(owner) => owner.as_ref().as_ref(),
            Self::CurrentProjection(owner) => owner.as_ref(),
            Self::HdfsOpen(owner) => owner.owner.as_ref().as_ref(),
        }
    }
}
impl Deref for SharedResultBytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.as_slice()
    }
}
impl AsRef<[u8]> for SharedResultBytes {
    fn as_ref(&self) -> &[u8] {
        self.as_slice()
    }
}
impl fmt::Debug for SharedResultBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedResultBytes")
            .field("encoded_bytes", &self.len())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Owner {
        bytes: Vec<u8>,
        drops: Arc<AtomicUsize>,
    }
    impl AsRef<[u8]> for Owner {
        fn as_ref(&self) -> &[u8] {
            &self.bytes
        }
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::AcqRel);
        }
    }

    #[test]
    fn original_bytes_and_owner_survive_result_release_until_last_transfer() {
        let drops = Arc::new(AtomicUsize::new(0));
        let original = Arc::new(Owner {
            bytes: b"exact original payload".to_vec(),
            drops: drops.clone(),
        });
        let original_ptr = original.bytes.as_ptr();
        let weak = Arc::downgrade(&original);
        let payload = AdapterPayload::from_shared_owner(original);
        assert_eq!(payload.as_slice().as_ptr(), original_ptr);
        let result = payload.into_shared();
        let transfer = result.clone();
        assert_eq!(result.as_slice().as_ptr(), original_ptr);
        assert_eq!(transfer.as_slice().as_ptr(), original_ptr);
        drop(result);
        assert!(weak.upgrade().is_some());
        assert_eq!(drops.load(Ordering::Acquire), 0);
        assert_eq!(transfer.as_slice(), b"exact original payload");
        drop(transfer);
        assert!(weak.upgrade().is_none());
        assert_eq!(drops.load(Ordering::Acquire), 1);
    }

    #[test]
    fn ordinary_vec_moves_without_copy_and_evidence_reuses_its_original_arc() {
        let bytes = b"ordinary".to_vec();
        let ptr = bytes.as_ptr();
        let payload: AdapterPayload = bytes.into();
        let shared = payload.into_shared();
        assert_eq!(shared.as_slice().as_ptr(), ptr);
        let evidence = Arc::new(b"evidence".to_vec());
        let ptr = evidence.as_ptr();
        let shared = SharedResultBytes::Bytes(evidence.clone());
        assert_eq!(shared.as_slice().as_ptr(), ptr);
        assert_eq!(Arc::strong_count(&evidence), 2);
    }
}
