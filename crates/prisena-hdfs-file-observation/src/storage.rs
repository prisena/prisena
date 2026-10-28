use crate::{Failure, MAX_DECODED_BYTES, Result};
use core::mem::{align_of, size_of};

/// Storage is exclusively owned, has stable initialized element extent, and
/// keeps its original allocation payment alive through actual free. No borrowed
/// pool, unpaid alias or accounting-only handle satisfies this contract.
///
/// `charged_bytes` includes the complete backing allocation, spare capacity,
/// allocator/control overhead and any hidden owned allocation. The inline
/// storage handle is paid separately in the enclosing OwnerClaim. Implementors
/// must not change either the extent or the charge after successful allocation.
pub trait Storage<T>: Send {
    fn values(&self) -> &[T];
    fn values_mut(&mut self) -> &mut [T];
    fn charged_bytes(&self) -> usize;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResourceKind {
    Scratch,
    Content,
    PrivateAccess,
}

/// A typed allocation request, obtained after complete wire/count preflight.
/// `max_charged_bytes` includes all backing/hidden overhead and is a refusal
/// ceiling, never permission to allocate first and bill an excess afterward.
#[derive(Clone, Copy, Debug)]
pub struct AllocationClaim {
    pub kind: ResourceKind,
    pub elements: usize,
    pub element_bytes: usize,
    pub element_alignment: usize,
    pub layout_bytes: usize,
    pub max_charged_bytes: usize,
    pub sensitive: bool,
}

/// Native wrappers paid before constructing owning values. Generic permit
/// internals and implementation-global controller/runtime state stay separately
/// funded by their original application owners.
#[derive(Clone, Copy, Debug)]
pub struct OwnerClaim {
    pub kind: ResourceKind,
    pub inline_bytes: usize,
}

/// Separate monotonic work events; they never refund network/RPC consumption.
#[derive(Clone, Copy, Debug)]
pub enum Spending {
    ObservationAdmitted { logical_bytes: usize },
    WirePreflightCompleted { fields: usize, wire_blocks: usize },
    ContentBlockInspected,
    RedundantTailInspected,
    ObservationCopied { blocks: usize, private_bytes: usize },
}

/// Mandatory real native original-operation funding, analogous to the NN leaf's
/// Funding seam. The external account outlives failures, dropped callers and all
/// returned storage. No default implementation, fake receipt or global allowance
/// is supplied here. Source-only compilation does not qualify that controller.
pub trait Funding {
    type Permit: Send;
    type Buffer<T: Copy + Send + 'static>: Storage<T>;

    fn reserve_owner(&self, claim: OwnerClaim) -> Result<Self::Permit>;

    /// Before allocating, reserve its complete known allocation/overhead from
    /// the same original local and app aggregate accounts, obeying the remaining
    /// maximum. Refuse before allocation if exact pricing is unavailable. Return
    /// exactly `elements` initialized values; own payment through actual free.
    /// A caller-selected Vec capacity checked afterward is not an implementation.
    fn allocate<T: Copy + Send + 'static>(
        &self,
        claim: AllocationClaim,
        initial: T,
    ) -> Result<Self::Buffer<T>>;

    /// Synchronous, infallible monotonic commit to the retained original account;
    /// no yield, allocation, panic, refund or future-local-only counters.
    fn record(&self, event: Spending);
}

/// A finite extra leaf ceiling, independent of the actual native controller's
/// original/fresh simultaneous-owner/local/aggregate admission. Those accounts
/// may refuse earlier. Raw/GSS buffers are separately funded by transport.
pub(crate) struct Extent {
    charged: usize,
}
impl Extent {
    pub(crate) fn new() -> Self {
        Self { charged: 0 }
    }
    pub(crate) fn owner<F: Funding>(
        &mut self,
        funding: &F,
        kind: ResourceKind,
        inline_bytes: usize,
    ) -> Result<F::Permit> {
        let end = self
            .charged
            .checked_add(inline_bytes)
            .filter(|n| *n <= MAX_DECODED_BYTES)
            .ok_or(Failure::Limit)?;
        let permit = funding.reserve_owner(OwnerClaim { kind, inline_bytes })?;
        self.charged = end;
        Ok(permit)
    }
    pub(crate) fn claim<T>(
        &self,
        kind: ResourceKind,
        elements: usize,
        sensitive: bool,
    ) -> Result<AllocationClaim> {
        let layout_bytes = elements.checked_mul(size_of::<T>()).ok_or(Failure::Limit)?;
        let max_charged_bytes = MAX_DECODED_BYTES - self.charged;
        if layout_bytes > max_charged_bytes {
            return Err(Failure::Limit);
        }
        Ok(AllocationClaim {
            kind,
            elements,
            element_bytes: size_of::<T>(),
            element_alignment: align_of::<T>(),
            layout_bytes,
            max_charged_bytes,
            sensitive,
        })
    }
    pub(crate) fn admit<T, B: Storage<T>>(
        &mut self,
        buffer: &B,
        claim: AllocationClaim,
    ) -> Result<()> {
        // This cross-check never retroactively authorizes an allocation. The
        // mandatory native allocator already prepaid its complete charge.
        if buffer.values().len() != claim.elements
            || buffer.charged_bytes() < claim.layout_bytes
            || buffer.charged_bytes() > claim.max_charged_bytes
        {
            return Err(Failure::Storage);
        }
        self.charged = self
            .charged
            .checked_add(buffer.charged_bytes())
            .filter(|n| *n <= MAX_DECODED_BYTES)
            .ok_or(Failure::Limit)?;
        Ok(())
    }
    pub(crate) fn allocate<T: Copy + Send + 'static, F: Funding>(
        &mut self,
        funding: &F,
        kind: ResourceKind,
        elements: usize,
        initial: T,
    ) -> Result<F::Buffer<T>> {
        let claim = self.claim::<T>(kind, elements, false)?;
        let buffer = funding.allocate(claim, initial)?;
        self.admit(&buffer, claim)?;
        Ok(buffer)
    }
}
