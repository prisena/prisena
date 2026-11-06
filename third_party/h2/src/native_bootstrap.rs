//! Narrow original-prepaid fixed bootstrap wake on the existing h2 writer.
//! No Source, account, Job, permission, buffer adoption or retirement receipt.
use std::{alloc::Layout, fmt};
/// Actual original-paid transient owner, including its concrete Box.
/// Persistent connection/task/store/HPACK/codec backing is independently paid
/// and retained; this owner never proves that backing retired.
///
/// # Safety
/// The concrete Box and transient constructor/queue/write storage must be
/// prepaid by the SAME original native call before construction or IO. That
/// original must separately prepay and retain the reader/bootstrap storage;
/// completion of this writer cannot retire reader or persistent backing debt.
/// destroy must physically free its actual Box before returning its own debt.
/// Unknown/panic preserves debt. No amount, echo or fixture qualifies a payer.
pub unsafe trait BootstrapOwner: Send + 'static {
    /// Consume the actual concrete owner, physically freeing Box before debt.
    fn destroy(self: Box<Self>);
}
/// One exact fixed bootstrap frame and its already-paid transient owner.
pub struct BootstrapWake {
    bytes: [u8; 17],
    written: usize,
    owner: Option<Box<dyn BootstrapOwner>>,
    physical_scope: Option<bytes::native_funding::ScopeRef>,
}
impl BootstrapWake {
    /// # Safety
    /// The caller supplies genuine prior original payment. This constructor
    /// creates no credit and does not pay/adopt any persistent h2 backing.
    pub unsafe fn from_prepaid_owner(owner: Box<dyn BootstrapOwner>) -> Self {
        Self {
            bytes: [
                0, 0, 8, 6, 0, 0, 0, 0, 0, b'P', b'R', b'M', b'P', b'W', b'A', b'K', b'E',
            ],
            written: 0,
            owner: Some(owner),
            physical_scope: None,
        }
    }
    /// Attach the same genuine current scope used by the real reservation.
    /// This link alone does not prove outer queue/future/backing destruction.
    pub fn attach_physical_scope(mut self, scope: bytes::native_funding::ScopeRef) -> Self {
        self.physical_scope = Some(scope);
        self
    }
    /// Opaque current scope link; no account/currency/Source/retirement fact.
    pub fn physical_scope(&self) -> Option<bytes::native_funding::ScopeRef> {
        self.physical_scope.clone()
    }
    /// Actual transient value layout; no source, payment or backing qualifier.
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
    pub(crate) fn remaining(&self) -> &[u8] {
        &self.bytes[self.written..]
    }
    pub(crate) fn advance(&mut self, written: usize) {
        self.written += written;
    }
}
impl fmt::Debug for BootstrapWake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BootstrapWake")
            .field("written", &self.written)
            .finish_non_exhaustive()
    }
}
impl Drop for BootstrapWake {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.take() {
            owner.destroy();
        }
        drop(self.physical_scope.take());
    }
}
