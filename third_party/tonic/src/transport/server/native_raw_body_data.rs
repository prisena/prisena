//! Fixed, affine data for the private existing RunJobs transport. The actual
//! caller prepays the concrete owner Box; this module allocates no carrier.
use bytes::{native_funding::ScopeRef, Buf, Bytes};

/// A concrete, original-prepaid frame and its independently prepaid owner Box.
///
/// # Safety
/// The fixed source caller must have paid the actual concrete Box before its
/// constructor, from the SAME independently admitted original as `native_scope`.
/// Scope aliases and frame children remain owned across Pending, advance and
/// EOF. `destroy` consumes/unboxes the actual Box before dropping frame children,
/// then returns that Box's original payment last. A child panic/unknown release
/// retains every unpaid obligation; ordinary field Drop is insufficient.
pub unsafe trait NativeRawFrameOwner: Buf + Send {
    /// Borrow the same original scope; no new account or carrier may be made.
    fn native_scope(&self) -> &ScopeRef;
    /// Physically release the concrete owner Box before its children and fee.
    fn destroy(self: Box<Self>);
}

enum Inner {
    Ordinary(Bytes),
    Native(Option<Box<dyn NativeRawFrameOwner>>),
}
/// One actual raw message's owner. Neither Clone, extraction nor EOF can return
/// bare Bytes/Vec and lose the original. Ordinary bytes preserve their semantics.
pub struct NativeRawBodyData {
    inner: Inner,
}
impl std::fmt::Debug for NativeRawBodyData {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // No user contents, scope identity, owner callback or new allocation.
        let class = match &self.inner {
            Inner::Ordinary(_) => "ordinary",
            Inner::Native(_) => "native",
        };
        formatter
            .debug_struct("NativeRawBodyData")
            .field("class", &class)
            .finish_non_exhaustive()
    }
}
impl NativeRawBodyData {
    /// Existing ordinary body data, with no native authority.
    pub fn ordinary(bytes: Bytes) -> Self {
        Self {
            inner: Inner::Ordinary(bytes),
        }
    }
    /// Adopt an already paid actual source Box without another allocation.
    /// A mismatching original returns the SAME affine owner for safe finalization.
    ///
    /// # Safety
    /// Caller independently validates the actual registered message/full identity
    /// and expected original before constructing/paying the concrete owner. The
    /// owner satisfies NativeRawFrameOwner's complete physical lifetime contract.
    /// Scope identity or implementing Buf is not native qualification.
    pub unsafe fn try_from_source_owned(
        owner: Box<dyn NativeRawFrameOwner>,
        expected: &ScopeRef,
    ) -> Result<Self, Self> {
        let same = owner.native_scope().is_same_scope(expected);
        let value = Self {
            inner: Inner::Native(Some(owner)),
        };
        if same {
            Ok(value)
        } else {
            Err(value)
        }
    }
    /// Read-only source association of this exact message, including after EOF.
    pub fn native_scope(&self) -> Option<&ScopeRef> {
        match &self.inner {
            Inner::Ordinary(_) => None,
            Inner::Native(owner) => owner.as_ref().map(|owner| owner.native_scope()),
        }
    }
}
impl Buf for NativeRawBodyData {
    fn native_funding_scope(&self) -> Option<&ScopeRef> {
        self.native_scope()
    }
    fn remaining(&self) -> usize {
        match &self.inner {
            Inner::Ordinary(value) => value.remaining(),
            Inner::Native(owner) => owner.as_ref().map_or(0, |value| value.remaining()),
        }
    }
    fn chunk(&self) -> &[u8] {
        match &self.inner {
            Inner::Ordinary(value) => value.chunk(),
            Inner::Native(owner) => owner.as_ref().map_or(&[], |value| value.chunk()),
        }
    }
    fn advance(&mut self, count: usize) {
        match &mut self.inner {
            Inner::Ordinary(value) => value.advance(count),
            Inner::Native(owner) => {
                if let Some(value) = owner {
                    value.advance(count);
                } else {
                    assert_eq!(count, 0);
                }
            }
        }
    }
}
impl Drop for NativeRawBodyData {
    fn drop(&mut self) {
        let owner = match &mut self.inner {
            Inner::Native(owner) => owner.take(),
            Inner::Ordinary(_) => None,
        };
        if let Some(owner) = owner {
            owner.destroy();
        }
    }
}
/// Exact queue Cell of the actual fixed data behind Hyper's private SendBuf.
/// This quantity does not authorize a constructor or select its original payer.
#[cfg(feature = "channel")]
pub fn native_raw_body_send_frame_requested_layouts() -> [bytes::native_funding::RequestedLayout; 1]
{
    hyper::server::conn::http2::native_h2_send_frame_current_requested_layouts::<NativeRawBodyData>(
    )
}
/// Exact mapped DATA and CONTINUATION Cells, independent of the queue Cell.
#[cfg(feature = "channel")]
pub fn native_raw_body_encoder_requested_layouts() -> [bytes::native_funding::RequestedLayout; 2] {
    hyper::server::conn::http2::native_h2_encoder_current_requested_layouts::<NativeRawBodyData>()
}
