//! Source-owned native HTTP allocation seams; no account or Source authority.
//! These APIs spend an already original-paid bytes scope.
pub use bytes::native_funding::{
    AllocationRequest, Charge, IpcCharge, IpcSubshare, RequestedLayout, Role, ScopeRef,
};
use std::{alloc::Layout, mem::ManuallyDrop};

/// Checked HTTP native admission failure. No owned error allocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// The same original scope refused payment or ownership.
    Funding(bytes::native_funding::Error),
    /// Header name syntax is invalid.
    InvalidName,
    /// Method token syntax is invalid.
    InvalidMethod,
    /// Header value syntax is invalid.
    InvalidValue,
    /// The requested capacity exceeds HTTP/platform limits.
    Capacity,
    /// A backing or value is not attached to this exact original scope.
    ScopeMismatch,
}
impl From<bytes::native_funding::Error> for Error {
    fn from(error: bytes::native_funding::Error) -> Self {
        Self::Funding(error)
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Funding(_) => "original HTTP backing payment refused",
            Self::InvalidName => "invalid native HTTP header name",
            Self::InvalidMethod => "invalid native HTTP method token",
            Self::InvalidValue => "invalid native HTTP header value",
            Self::Capacity => "native HTTP header capacity overflow",
            Self::ScopeMismatch => "HTTP backing is not attached to this original scope",
        })
    }
}
impl std::error::Error for Error {}

pub(crate) struct MapFunding {
    pub(crate) scope: ScopeRef,
    pub(crate) ready: bool,
    head: Option<Box<Invoice>>,
}
struct Invoice {
    next: Option<Box<Invoice>>,
    scope: Option<ScopeRef>,
    charge: Option<ManuallyDrop<Charge>>,
}
#[inline(never)]
#[allow(clippy::boxed_local)] // Actual owning Box frees before its original charge.
fn unbox<T>(value: Box<T>) -> T {
    *value
}
impl Drop for Invoice {
    fn drop(&mut self) {
        if let Some(next) = self.next.take() {
            std::mem::forget(next);
        }
        if let Some(scope) = self.scope.take() {
            std::mem::forget(scope);
        }
    }
}
/// Check this selected HTTP source's complete private HeaderMap layout family.
/// The source reconstructs its actual Pos/Bucket/Extra capacities and Invoice
/// type. Matching proves no origin, payment, IPC classification or authority.
/// Actual growth submits the whole new family while the old family stays paid.
pub fn matches_header_map_layouts(actual: &[RequestedLayout]) -> bool {
    crate::HeaderMap::<crate::HeaderValue>::matches_native_layouts(actual)
}
pub(crate) fn matches_map_invoice_layout(actual: Layout) -> bool {
    actual == Layout::new::<Invoice>()
}
pub(crate) fn map_requested_layouts(backing: [Layout; 3]) -> [RequestedLayout; 4] {
    [
            RequestedLayout {
                role: Role::Backing,
                layout: backing[0],
            },
            RequestedLayout {
                role: Role::Backing,
                layout: backing[1],
            },
            RequestedLayout {
                role: Role::Backing,
                layout: backing[2],
            },
            RequestedLayout {
                role: Role::Invoice,
                layout: Layout::new::<Invoice>(),
            },
        ]
}
impl MapFunding {
    pub(crate) fn reserve_metadata(
        scope: &ScopeRef,
        backing: [Layout; 3],
        source: bytes::native_funding::SourceAllocationRequest<'_>,
    ) -> Result<Self, Error> {
        let actual = map_requested_layouts(backing);
        let request = source.request();
        if source.operation()
            != bytes::native_funding::SourceOperation::H2RawResponseMetadata(
                bytes::native_funding::H2RawResponseMetadataPart::Map,
            )
            || request.ipc != IpcCharge::Control
            || request.actual.len() != actual.len()
            || !request
                .actual
                .iter()
                .zip(&actual)
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
        {
            return Err(Error::ScopeMismatch);
        }
        let charge = scope.reserve_source_request(source)?;
        Ok(Self {
            scope: scope.clone(),
            ready: false,
            head: Some(Box::new(Invoice {
                next: None,
                scope: Some(scope.clone()),
                charge: Some(ManuallyDrop::new(charge)),
            })),
        })
    }
    pub(crate) fn reserve(scope: &ScopeRef, backing: [Layout; 3]) -> Result<Self, Error> {
        let actual = map_requested_layouts(backing);
        let charge = scope.reserve_request(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Control,
        })?;
        Ok(Self {
            scope: scope.clone(),
            ready: false,
            head: Some(Box::new(Invoice {
                next: None,
                scope: Some(scope.clone()),
                charge: Some(ManuallyDrop::new(charge)),
            })),
        })
    }
    pub(crate) fn release(mut self) {
        while let Some(node) = self.head.take() {
            let mut node = unbox(node);
            self.head = node.next.take();
            let charge = node.charge.take().map(ManuallyDrop::into_inner);
            let scope = node.scope.take();
            drop(node);
            drop(charge);
            // The actual payer control must physically free before its last
            // source lease can allow an independent keeper's outer proof.
            drop(scope);
        }
    }
}
impl Drop for MapFunding {
    fn drop(&mut self) {
        // Unknown/panicking outer destruction retains this exact owning chain.
        if let Some(head) = self.head.take() {
            std::mem::forget(head);
        }
    }
}
/// Allocate exactly the named capacity, avoiding unspecified Vec reserve growth.
pub(crate) fn exact_vec<T>(capacity: usize) -> Result<Vec<T>, Error> {
    let layout = Layout::array::<T>(capacity).map_err(|_| Error::Capacity)?;
    if layout.size() == 0 {
        return Ok(Vec::new());
    }
    let pointer = unsafe { std::alloc::alloc(layout) };
    if pointer.is_null() {
        return Err(Error::Funding(bytes::native_funding::Error::Allocation));
    }
    Ok(unsafe { Vec::from_raw_parts(pointer.cast::<T>(), 0, capacity) })
}

impl std::fmt::Debug for MapFunding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MapFunding").finish()
    }
}
