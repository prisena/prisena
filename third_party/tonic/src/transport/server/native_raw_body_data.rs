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
    /// Raw-message producers may wrap only genuinely ordinary byte storage.
    /// Funded-native backing is returned unchanged; it needs the actual
    /// affine source-owner path. The ordinary fixed-current codec API is unchanged.
    pub fn try_raw_ordinary(bytes: Bytes) -> Result<Self, Bytes> {
        if bytes.is_native_funded() { return Err(bytes); }
        Ok(Self::ordinary(bytes))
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

#[cfg(test)]
mod raw_ordinary_tests {
    use super::*;
    use bytes::native_funding::{AllocationOwner,AllocationRequest,AllocationScope,Charge,Error,RequestedLayout};
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    struct Original(Arc<AtomicUsize>);
    struct Paid(Arc<AtomicUsize>);
    unsafe impl AllocationOwner for Paid {
        fn destroy(self:Box<Self>) {
            #[inline(never)] #[allow(clippy::boxed_local)] fn unbox(value:Box<Paid>)->Paid{*value}
            let paid=unbox(self);paid.0.fetch_sub(1,Ordering::SeqCst);
        }
    }
    unsafe impl AllocationScope for Original {
        fn reserve(&self,_:&[RequestedLayout])->Result<Charge,Error>{Err(Error::Refused)}
        fn reserve_request(self:Arc<Self>,request:AllocationRequest<'_>)->Result<Charge,Error>{
            request.total_ipc_bytes()?;self.0.fetch_add(1,Ordering::SeqCst);
            Ok(unsafe{Charge::from_prepaid_owner(Box::new(Paid(self.0.clone())))})
        }
    }
    #[test]
    fn raw_ordinary_wrapper_refuses_funded_alias_without_scope_laundering_or_new_invoice() {
        let live=Arc::new(AtomicUsize::new(0));let scope=unsafe{ScopeRef::from_prepaid_scope(Arc::new(Original(live.clone())))};
        let shares=[bytes::native_funding::IpcSubshare{layout_index:0,bytes:6}];
        let bytes=bytes::BytesMut::try_copy_native_request(b"native",&scope,bytes::native_funding::IpcCharge::Subshares(&shares)).unwrap().freeze();
        let alias=bytes.clone();let pointer=bytes.as_ptr();let before=live.load(Ordering::SeqCst);
        let returned=match NativeRawBodyData::try_raw_ordinary(bytes){Err(value)=>value,Ok(_)=>panic!("native backing cannot become ordinary raw data")};
        assert_eq!(returned.as_ptr(),pointer);assert!(returned.has_only_native_scope(&scope));assert_eq!(live.load(Ordering::SeqCst),before);
        drop(returned);assert_eq!(live.load(Ordering::SeqCst),before);drop(alias);assert_eq!(live.load(Ordering::SeqCst),0);
        let ordinary=NativeRawBodyData::try_raw_ordinary(Bytes::from_static(b"ordinary")).unwrap();assert!(ordinary.native_scope().is_none());
    }
}
