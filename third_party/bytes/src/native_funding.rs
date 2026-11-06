//! Checked native backing ownership; no source, account, or profile authority.
//!
//! The unsafe constructors require real payment from the caller's original
//! operation. A test payer or an amount alone does not satisfy that contract.
use alloc::{boxed::Box, sync::Arc};
use core::{alloc::Layout, fmt};

/// Actual selected allocation purpose.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    /// Full requested byte capacity, never visible length.
    Backing,
    /// The actual bytes shared ownership header.
    Shared,
    /// The actual invoice node owned by that header.
    Invoice,
}
/// One actual allocation requested before its constructor.
#[derive(Clone, Copy, Debug)]
pub struct RequestedLayout {
    /// Source-enumerated purpose.
    pub role: Role,
    /// Exact requested allocator layout.
    pub layout: Layout,
}
/// Checked refusal, with the original backing unchanged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// The original operation refused the complete request.
    Refused,
    /// Capacity/layout arithmetic exceeded the platform limit.
    Capacity,
    /// The allocator refused a prepaid allocation.
    Allocation,
    /// Existing aliases or origin cannot be proven safe for adoption.
    UnknownOwnership,
    /// The caller must retain the funded owner instead of extracting raw memory.
    FundedEscape,
    /// This operation requires a scope already attached to the backing.
    ScopeMismatch,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Refused => "original native allocation payment refused",
            Self::Capacity => "native allocation capacity/layout overflow",
            Self::Allocation => "prepaid native allocation failed",
            Self::UnknownOwnership => "native adoption requires proven non-HDFS origin and unique ownership; use a prepaid copy",
            Self::FundedEscape => "funded backing cannot escape as a raw Vec; retain Bytes/BytesMut",
            Self::ScopeMismatch => "native allocation scope is not attached to this backing",
        })
    }
}
#[cfg(feature = "std")]
impl std::error::Error for Error {}

/// A real original-operation allocation scope.
///
/// # Safety
/// The implementation must debit the same original live ownership and disjoint
/// IPC share before returning a charge, including its own actual charge-control
/// storage. It must preserve debt on unknown/panic/poison and enforce all original
/// limits. It must not mint a local allowance or qualify a source from amounts.
pub unsafe trait AllocationScope: Send + Sync {
    /// Reserve these complete actual layouts before any associated constructor.
    fn reserve(&self, actual: &[RequestedLayout]) -> Result<Charge, Error>;
}
/// A move-only paid owner whose consuming finalizer observes physical release.
///
/// # Safety
/// Its concrete Box/control must already be paid. `destroy` must physically free
/// that Box and every owning controller shell before returning its original loan
/// (use a separate unboxing function boundary). Unknown release retains debt.
/// A `Drop` callback while its surrounding Box is live is insufficient.
pub unsafe trait AllocationOwner: Send + Sync {
    /// Destroy the actual owning shell before returning its original loan.
    fn destroy(self: Box<Self>);
}
/// Opaque move-only payment. No original loan or Arc can be extracted.
pub struct Charge(Option<Box<dyn AllocationOwner>>);
impl Charge {
    /// Wrap a genuinely prepaid concrete allocation owner.
    ///
    /// # Safety
    /// The owner's actual allocation/control was paid before construction and
    /// satisfies `AllocationOwner`'s physical-finalization requirements.
    pub unsafe fn from_prepaid_owner(owner: Box<dyn AllocationOwner>) -> Self {
        Self(Some(owner))
    }
}
impl fmt::Debug for Charge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Charge").finish_non_exhaustive()
    }
}
impl Drop for Charge {
    fn drop(&mut self) {
        if let Some(owner) = self.0.take() {
            owner.destroy();
        }
    }
}
/// Strong-only reference to a scope that was already paid before construction.
#[derive(Clone)]
pub struct ScopeRef(Arc<dyn AllocationScope>);
impl fmt::Debug for ScopeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScopeRef").finish_non_exhaustive()
    }
}
impl ScopeRef {
    /// Import an already original-prepaid scope; does not create any credit.
    ///
    /// # Safety
    /// The concrete scope, its Arc backing and controls were fully paid before
    /// construction; only sealed original/current/future escrow may implement
    /// production callers. No raw Arc/Weak extraction may bypass that lifetime.
    pub unsafe fn from_prepaid_scope(scope: Arc<dyn AllocationScope>) -> Self {
        Self(scope)
    }
    /// Spend this already attached original scope for exact source-owned layouts.
    ///
    /// Only a qualified source caller may use this before its actual constructors.
    /// The caller retains the returned charge until the covered backing and outer
    /// control shells have physically freed. Public visibility supplies no Source,
    /// account, allowance, adoption or physical-retirement authority.
    pub fn reserve(&self, actual: &[RequestedLayout]) -> Result<Charge, Error> {
        self.0.reserve(actual)
    }
    /// Compare only opaque scope identity for checked ownership transitions.
    /// Equal accounts or budgets do not imply equal scopes; identity grants no
    /// account, allowance, source, or profile authority.
    pub fn is_same_scope(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    pub(crate) fn same(&self, other: &Self) -> bool {
        self.is_same_scope(other)
    }
}
