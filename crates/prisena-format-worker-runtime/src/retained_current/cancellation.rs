//! Native current cancellation paid by the SAME finite original future escrow.
//! The ledger operation has no token field: outside keeper cannot cycle through
//! an Account that itself owns this token. Initial Open uses a separate no-Arc
//! CONTROL POD; this adapter must not be used to refinance that Open account.
use crate::{PayloadMemoryError, RetainedProjectionFutureLoan, RetainedProjectionFutureScope};
use std::alloc::Layout;
use tokio_util::sync::{
    CancellationToken, NativeCancellationControlKeeper, NativeCancellationControlOwner,
    NativeCancellationToken,
};
#[derive(Clone)]
pub(crate) enum ProjectionCancellation {
    Ordinary(CancellationToken),
    Native(NativeCancellationToken),
}
impl From<CancellationToken> for ProjectionCancellation {
    fn from(value: CancellationToken) -> Self {
        Self::Ordinary(value)
    }
}
impl ProjectionCancellation {
    pub(crate) fn is_cancelled(&self) -> bool {
        match self {
            Self::Ordinary(t) => t.is_cancelled(),
            Self::Native(t) => t.is_cancelled(),
        }
    }
    pub(crate) async fn cancelled(&self) {
        match self {
            Self::Ordinary(t) => t.cancelled().await,
            Self::Native(t) => t.cancelled().await,
        }
    }
    pub(crate) fn cancel(&self) {
        match self {
            Self::Ordinary(t) => t.cancel(),
            Self::Native(t) => t.cancel(),
        }
    }
}
struct CurrentControlOwner {
    original: Option<RetainedProjectionFutureLoan>,
}
// SAFETY: actual full root Arc AND this concrete owner Box are prepaid from the
// same prior finite current escrow before either constructor. It holds ledger
// money only, not this callback context/token/Source/financial Account.
unsafe impl NativeCancellationControlOwner for CurrentControlOwner {
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        #[inline(never)]
        fn unbox(v: Box<CurrentControlOwner>) -> CurrentControlOwner {
            *v
        }
        let mut owner = unbox(self);
        drop(owner.original.take());
    }
}
pub(super) fn requested_layouts() -> Result<[Layout; 2], PayloadMemoryError> {
    Ok([
        NativeCancellationToken::native_control_requested_layout()
            .map_err(|_| PayloadMemoryError::Capacity)?,
        Layout::new::<CurrentControlOwner>(),
    ])
}
pub(super) fn requested_bytes() -> Result<usize, PayloadMemoryError> {
    NativeCancellationToken::native_control_requested_layout()
        .map_err(|_| PayloadMemoryError::Capacity)?
        .size()
        .checked_add(Layout::new::<CurrentControlOwner>().size())
        .ok_or(PayloadMemoryError::Capacity)
}
pub(super) fn from_current(
    scope: &RetainedProjectionFutureScope,
) -> Result<(NativeCancellationToken, NativeCancellationControlKeeper), PayloadMemoryError> {
    let total = requested_bytes()?;
    let original = scope.reserve(
        Layout::from_size_align(total, 1).map_err(|_| PayloadMemoryError::Capacity)?,
        0,
    )?;
    let owner = Box::new(CurrentControlOwner {
        original: Some(original),
    });
    // SAFETY: exact actual root Arc+owner Box were debited above before ctor.
    Ok(unsafe { NativeCancellationToken::from_prepaid_control(owner) })
}
