//! Same original finite future escrow; concrete keeper remains OUTSIDE Source.
use crate::{PayloadMemoryError, RetainedProjectionFutureLoan, RetainedProjectionFutureScope};
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, RequestedLayout, ScopeRef,
};
use std::{alloc::Layout, fmt, mem::ManuallyDrop, sync::Arc};

pub type SourceLayoutValidator =
    fn(Option<bytes::native_funding::SourceOperation>, AllocationRequest<'_>) -> bool;
struct Bridge {
    escrow: RetainedProjectionFutureScope,
    arc_fee: Option<RetainedProjectionFutureLoan>,
    box_fee: Option<RetainedProjectionFutureLoan>,
}
impl Bridge {
    #[allow(clippy::boxed_local)]
    #[inline(never)]
    fn unbox(value: Box<Self>) -> Self {
        *value
    }
    fn destroy(value: Box<Self>) {
        let mut value = Self::unbox(value); // actual Box before original loans
        drop(value.arc_fee.take());
        drop(value.box_fee.take());
        drop(value.escrow);
    }
}
struct SourceScope {
    // Ordinary Arc inner Drop cannot refund this bridge before its outer shell.
    bridge: ManuallyDrop<Option<Box<Bridge>>>,
    source_layouts: Option<SourceLayoutValidator>,
    // SAME existing source Arc. Its full requested layout and IPC1024 are
    // debited before Arc construction and this sole immutable snapshot copy.
    frozen_frame: [u8; crate::retained_current::FRAME_BYTES],
}
/// A readonly alias of the one already-paid Source Arc snapshot. Clone only
/// increments that same Arc; no new storage, queue, original or scope is made.
#[derive(Clone)]
pub(super) struct NativeSourceFrame(Arc<SourceScope>);
impl NativeSourceFrame {
    pub(super) fn bytes(&self) -> &[u8; crate::retained_current::FRAME_BYTES] {
        &self.0.frozen_frame
    }
}
impl SourceScope {
    fn bridge(&self) -> Result<&Bridge, Error> {
        self.bridge.as_deref().ok_or(Error::UnknownOwnership)
    }
    fn destroy_after_actual_arc_free(mut self) {
        // SAFETY: consuming try_unwrap physically freed this private Arc shell.
        let bridge = unsafe { ManuallyDrop::take(&mut self.bridge) };
        if let Some(bridge) = bridge {
            Bridge::destroy(bridge);
        }
    }
}
struct ChargeOwner {
    original: Option<RetainedProjectionFutureLoan>,
    scope: Arc<SourceScope>,
}
// SAFETY: exact source layouts AND this actual Box are paid before construction.
// The Box physically frees before the received canonical Arc and original loan.
unsafe impl AllocationOwner for ChargeOwner {
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        #[inline(never)]
        fn unbox(value: Box<ChargeOwner>) -> ChargeOwner {
            *value
        }
        let mut value = unbox(self);
        let original = value.original.take();
        drop(value.scope);
        drop(original);
    }
}
fn payload(error: PayloadMemoryError) -> Error {
    match error {
        PayloadMemoryError::Capacity => Error::Refused,
        _ => Error::UnknownOwnership,
    }
}
// SAFETY: only SAME original already-paid finite future escrow is subdivided.
// Exact compiled source families and explicit IPC are required; legacy closes.
unsafe impl AllocationScope for SourceScope {
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        if !self
            .source_layouts
            .is_some_and(|validate| validate(None, request))
        {
            return Err(Error::ScopeMismatch);
        }
        let ipc = request.total_ipc_bytes()?;
        self.reserve_validated(request, ipc)
    }
    fn reserve_source_request(
        self: Arc<Self>,
        source: bytes::native_funding::SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        use bytes::native_funding::{IpcCharge, IpcSubshare, SourceOperation as Op};
        let request = source.request();
        let ipc = request.total_ipc_bytes()?;
        let index = match source.operation() {
            Op::H2PingWake => Some(0),
            Op::H2PingPayload => Some(1),
            Op::H2PingAckStage => Some(2),
            _ => None,
        };
        let selected = if let Some(index) = index {
            let expected=tonic::transport::server::NativeConnectionOrigin::native_ping_source_requested_layouts();
            request.actual.len() == expected[index].len()
                && request
                    .actual
                    .iter()
                    .zip(expected[index])
                    .all(|(a, b)| a.role == b.role && a.layout == b.layout)
                && request.ipc
                    == IpcCharge::Subshares(&[IpcSubshare {
                        layout_index: 0,
                        bytes: [17, 8, 8][index],
                    }])
        } else {
            request.ipc == IpcCharge::Control
                && self
                    .source_layouts
                    .is_some_and(|validate| validate(Some(source.operation()), request))
        };
        if !selected {
            return Err(Error::ScopeMismatch);
        }
        self.reserve_validated(request, ipc)
    }
}
impl SourceScope {
    fn reserve_validated(
        self: Arc<Self>,
        request: AllocationRequest<'_>,
        ipc: usize,
    ) -> Result<Charge, Error> {
        let exact = request.actual.iter().try_fold(0usize, |sum, actual| {
            sum.checked_add(actual.layout.size()).ok_or(Error::Capacity)
        })?;
        let total = exact
            .checked_add(Layout::new::<ChargeOwner>().size())
            .ok_or(Error::Capacity)?;
        // Accounting sum of exact separate allocator layouts, never a synthetic
        // source object, new budget, account or alternative issuer.
        let quote = Layout::from_size_align(total, 1).map_err(|_| Error::Capacity)?;
        let original = self.bridge()?.escrow.reserve(quote, ipc).map_err(payload)?;
        // SAME received Arc<Self>; no Weak/raw reconstruction or new scope Arc.
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(ChargeOwner {
                original: Some(original),
                scope: self,
            }))
        })
    }
}

pub(super) struct CanonicalCurrentScope {
    scope: Option<Arc<SourceScope>>,
}
impl fmt::Debug for CanonicalCurrentScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CanonicalCurrentScope")
            .finish_non_exhaustive()
    }
}
impl CanonicalCurrentScope {
    pub(super) fn charge_owner_layout() -> Layout {
        Layout::new::<ChargeOwner>()
    }
    pub(super) fn requested_layouts() -> Result<[Layout; 2], PayloadMemoryError> {
        let arc = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<SourceScope>())
            .map_err(|_| PayloadMemoryError::Capacity)?
            .0
            .pad_to_align();
        Ok([arc, Layout::new::<Bridge>()])
    }
    pub(super) fn new(
        escrow: &RetainedProjectionFutureScope,
        source_layouts: Option<SourceLayoutValidator>,
        frozen: &[u8],
    ) -> Result<Self, PayloadMemoryError> {
        let frozen: &[u8; crate::retained_current::FRAME_BYTES] = frozen
            .try_into()
            .map_err(|_| PayloadMemoryError::Invariant)?;
        let [arc_layout, box_layout] = Self::requested_layouts()?;
        let arc_fee = escrow.reserve(arc_layout, Self::frame_ipc_bytes())?;
        let box_fee = escrow.reserve(box_layout, 0)?;
        // Genuine original finite escrow precedes both actual constructors.
        let bridge = Box::new(Bridge {
            escrow: escrow.clone(),
            arc_fee: Some(arc_fee),
            box_fee: Some(box_fee),
        });
        let scope = Arc::new(SourceScope {
            bridge: ManuallyDrop::new(Some(bridge)),
            source_layouts,
            frozen_frame: *frozen,
        });
        Ok(Self { scope: Some(scope) })
    }
    pub(super) const fn frame_ipc_bytes() -> usize {
        crate::retained_current::FRAME_BYTES
    }
    pub(super) fn frame_ref(&self) -> Result<NativeSourceFrame, Error> {
        let scope = self.scope.as_ref().ok_or(Error::UnknownOwnership)?;
        if scope.source_layouts.is_none() {
            return Err(Error::ScopeMismatch);
        }
        Ok(NativeSourceFrame(scope.clone()))
    }
    pub(super) fn source_ref(&self) -> Result<ScopeRef, Error> {
        let scope = self.scope.as_ref().ok_or(Error::UnknownOwnership)?;
        if scope.source_layouts.is_none() {
            return Err(Error::ScopeMismatch);
        }
        // SAFETY: SAME canonical Arc/bridge were paid above. Actual caller,
        // full source families and native qualification remain separate gates.
        Ok(unsafe { ScopeRef::from_prepaid_scope(scope.clone()) })
    }
    /// Funding-only fixed PING family capability; does NOT unlock full
    /// source_ref/codec/Ready, whose source_layouts gate above is unchanged.
    pub(super) fn ping_source_ref(&self) -> Result<ScopeRef, Error> {
        let scope = self.scope.as_ref().ok_or(Error::UnknownOwnership)?;
        Ok(unsafe { ScopeRef::from_prepaid_scope(scope.clone()) })
    }
    /// Success observes real Arc AND bridge Box physical free. Failure returns
    /// the SAME keeper; a reference count alone never manufactures retirement.
    pub(super) fn try_retire(mut self) -> Result<(), Self> {
        let Some(scope) = self.scope.take() else {
            return Ok(());
        };
        match Arc::try_unwrap(scope) {
            Ok(scope) => {
                scope.destroy_after_actual_arc_free();
                Ok(())
            }
            Err(scope) => {
                self.scope = Some(scope);
                Err(self)
            }
        }
    }
    #[cfg(test)]
    fn actual_addresses(&self) -> (usize, usize) {
        let scope = self.scope.as_ref().unwrap();
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<SourceScope>())
            .unwrap();
        let arc = (Arc::as_ptr(scope) as usize).checked_sub(offset).unwrap();
        let bridge = scope.bridge.as_deref().unwrap() as *const Bridge as usize;
        (arc, bridge)
    }
}
impl Drop for CanonicalCurrentScope {
    fn drop(&mut self) {
        let Some(scope) = self.scope.take() else {
            return;
        };
        match Arc::try_unwrap(scope) {
            Ok(scope) => scope.destroy_after_actual_arc_free(),
            // Lost keeper is NOT proof of persistent queue/task/alias free.
            // Preserve actual custodian/debt; genuine Worker reap is separate.
            Err(scope) => std::mem::forget(scope),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projection_memory::PayloadMemoryLedger;
    use tokio::sync::Notify;
    use tokio_util::sync::CancellationToken;
    #[test]
    fn actual_frozen_frame_requires_independent_ipc_before_source_arc_constructor() {
        let ledger = PayloadMemoryLedger::new(
            256 * 1024, // Shared ledger also owns the actual current-entry controller.
            4,
            CancellationToken::new(),
            Arc::new(Notify::new()),
        );
        let original = ledger
            .open_native_current(CancellationToken::new(), 128 * 1024, 128 * 1024)
            .unwrap();
        let escrow = original
            .context()
            .reserve_future_scope(Layout::from_size_align(64 * 1024, 1).unwrap(), 1)
            .unwrap();
        // The genuine future itself requires positive imported IPC. Consume
        // that one byte with its SAME actual loan, leaving zero available;
        // no fabricated zero-IPC future bypasses the real constructor guard.
        let owed_ipc = escrow.reserve(Layout::new::<u8>(), 1).unwrap();
        let before = ledger.usage();
        assert!(matches!(
            CanonicalCurrentScope::new(
                &escrow,
                Some(|_, _| false),
                &[1; crate::retained_current::FRAME_BYTES]
            ),
            Err(PayloadMemoryError::Capacity)
        ));
        assert_eq!(
            ledger.usage(),
            before,
            "zero IPC cannot construct or retain the serialized frame source"
        );
        drop(owed_ipc);
        drop(escrow);
        drop(original);
        assert_eq!(ledger.usage().operations, 0);
        assert_eq!(ledger.usage().reserved, 0);
        assert!(!ledger.usage().fault);
    }
    #[test]
    fn actual_canonical_scope_arc_and_bridge_box_free_before_same_original_escrow() {
        let ledger = PayloadMemoryLedger::new(
            128 * 1024,
            4,
            CancellationToken::new(),
            Arc::new(Notify::new()),
        );
        let original = ledger
            .open_native_current(CancellationToken::new(), 128 * 1024, 128 * 1024)
            .unwrap();
        let escrow = original
            .context()
            .reserve_future_scope(Layout::from_size_align(64 * 1024, 1).unwrap(), 64 * 1024)
            .unwrap();
        let keeper = CanonicalCurrentScope::new(
            &escrow,
            Some(|operation, actual| {
                operation.is_none() && bytes::native_funding::matches_bytes_layouts(actual.actual)
            }),
            &[0; crate::retained_current::FRAME_BYTES],
        )
        .unwrap();
        let frozen_alias = keeper.frame_ref().unwrap();
        let late_frozen_alias = frozen_alias.clone();
        assert_eq!(
            frozen_alias.bytes().as_ptr(),
            late_frozen_alias.bytes().as_ptr()
        );
        let reference = keeper.source_ref().unwrap();
        let bytes = bytes::BytesMut::try_with_native_capacity_request(
            32,
            &reference,
            bytes::native_funding::IpcCharge::Subshares(&[bytes::native_funding::IpcSubshare {
                layout_index: 0,
                bytes: 32,
            }]),
        )
        .unwrap();
        let keeper = keeper
            .try_retire()
            .expect_err("actual aliases still own canonical scope");
        let (arc, bridge) = keeper.actual_addresses();
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(arc, bridge);
        fn before_credit() {
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::both_freed(),
                "actual Source Arc and Bridge Box before original escrow"
            );
        }
        original
            .context()
            .test_release_observer(Some(before_credit));
        drop(original);
        drop(escrow);
        drop(reference);
        assert_eq!(ledger.usage().operations, 1);
        drop(bytes);
        assert!(!crate::hdfs_execution::tests::sender_deallocation::both_freed());
        let keeper = keeper
            .try_retire()
            .expect_err("late frozen frame aliases still own SAME actual Source Arc");
        drop(frozen_alias);
        assert!(!crate::hdfs_execution::tests::sender_deallocation::both_freed());
        drop(late_frozen_alias);
        keeper.try_retire().unwrap();
        assert!(crate::hdfs_execution::tests::sender_deallocation::both_freed());
        assert_eq!(ledger.usage().operations, 0);
        assert_eq!(ledger.usage().reserved, 0);
    }
    #[test]
    fn unselected_foreign_and_legacy_requests_do_not_get_a_generic_payer() {
        let ledger = PayloadMemoryLedger::new(
            128 * 1024,
            4,
            CancellationToken::new(),
            Arc::new(Notify::new()),
        );
        let original = ledger
            .open_native_current(CancellationToken::new(), 128 * 1024, 128 * 1024)
            .unwrap();
        let escrow = original
            .context()
            .reserve_future_scope(Layout::from_size_align(64 * 1024, 1).unwrap(), 64 * 1024)
            .unwrap();
        let closed =
            CanonicalCurrentScope::new(&escrow, None, &[0; crate::retained_current::FRAME_BYTES])
                .unwrap();
        assert!(matches!(closed.source_ref(), Err(Error::ScopeMismatch)));
        closed.try_retire().unwrap();
        let keeper = CanonicalCurrentScope::new(
            &escrow,
            Some(|operation, actual| {
                operation.is_none() && bytes::native_funding::matches_bytes_layouts(actual.actual)
            }),
            &[0; crate::retained_current::FRAME_BYTES],
        )
        .unwrap();
        let reference = keeper.source_ref().unwrap();
        assert!(matches!(reference.reserve(&[]), Err(Error::ScopeMismatch)));
        let foreign = [RequestedLayout {
            role: bytes::native_funding::Role::Backing,
            layout: Layout::new::<[u8; 17]>(),
        }];
        assert!(matches!(
            reference.reserve_request(AllocationRequest {
                actual: &foreign,
                ipc: bytes::native_funding::IpcCharge::Control
            }),
            Err(Error::ScopeMismatch)
        ));
        drop(reference);
        keeper.try_retire().unwrap();
        drop(escrow);
        drop(original);
        assert_eq!(ledger.usage().operations, 0);
    }
}
