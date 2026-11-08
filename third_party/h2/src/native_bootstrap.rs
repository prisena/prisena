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
    native_selector: bool,
    scope_mismatch: bool,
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
            native_selector: false,
            scope_mismatch: false,
            owner: Some(owner),
            physical_scope: None,
        }
    }
    /// Construct the SAME PING17 envelope with an explicitly source-derived
    /// selector in its existing8B payload. No nonce, current or grant is made.
    ///
    /// # Safety
    /// SAME actual original prepayment contract as from_prepaid_owner. Caller
    /// derived these exact bytes from its SAME frozen validated descriptor and
    /// independently bound actual origin/lane/fulltuple/deadline; selector alone
    /// is not authority. Zero returns the SAME unused actual owner before IO.
    pub unsafe fn from_prepaid_selector_owner(
        owner: Box<dyn BootstrapOwner>,
        selector: [u8; 8],
    ) -> Result<Self, Box<dyn BootstrapOwner>> {
        if selector == [0; 8] {
            return Err(owner);
        }
        // SAFETY: forward the actual source original owner proof unchanged.
        let mut wake = unsafe { Self::from_prepaid_owner(owner) };
        wake.bytes[9..].copy_from_slice(&selector);
        wake.native_selector = true;
        Ok(wake)
    }
    pub(crate) fn matches_written_ack(
        &self,
        selector: &[u8; 8],
        scope: &bytes::native_funding::ScopeRef,
    ) -> bool {
        self.has_bound_native_selector()
            && self.written == self.bytes.len()
            && self.bytes[9..] == selector[..]
            && self
                .physical_scope
                .as_ref()
                .map_or(false, |actual| actual.is_same_scope(scope))
    }
    pub(crate) fn is_selected(&self) -> bool {
        self.native_selector
    }
    pub(crate) fn has_bound_native_selector(&self) -> bool {
        self.native_selector
            && !self.scope_mismatch
            && self.physical_scope.is_some()
            && self.bytes[9..] != [0; 8]
    }

    /// Attach the same genuine current scope used by the real reservation.
    /// This link alone does not prove outer queue/future/backing destruction.
    pub fn attach_physical_scope(mut self, scope: bytes::native_funding::ScopeRef) -> Self {
        match self.physical_scope.as_ref() {
            Some(old) if !old.is_same_scope(&scope) => self.scope_mismatch = true,
            Some(_) => (),
            None => self.physical_scope = Some(scope),
        }
        self
    }
    /// Opaque current scope link; no account/currency/Source/retirement fact.
    pub fn physical_scope(&self) -> Option<bytes::native_funding::ScopeRef> {
        self.physical_scope.clone()
    }
    /// Borrow the same existing source link without constructing a clone.
    pub fn physical_scope_ref(&self) -> Option<&bytes::native_funding::ScopeRef> {
        self.physical_scope.as_ref()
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
        // The actual WakeCell is already physically gone when a completed
        // wake arrives here. Drop erasedscope before its source-private owner
        // finalizer/loan/completion marker; never signal while it stillaliases.
        drop(self.physical_scope.take());
        if let Some(owner) = self.owner.take() {
            owner.destroy();
        }
    }
}

/// Opaque actual original-paid WakeCell constructed BEFORE descriptor Prepare.
/// Queuing this value needs no new reserve/Box/Scope after current cancellation.
pub struct PreparedBootstrapWake(Option<OwnedWakeCell>);
impl std::fmt::Debug for PreparedBootstrapWake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedBootstrapWake").finish_non_exhaustive()
    }
}
impl PreparedBootstrapWake {
    /// Reserve the actual same-original Cell and construct it before Prepare.
    /// Refusal returns the unchanged unqueued wake without constructing a Cell.
    pub fn try_new(
        wake: BootstrapWake,
    ) -> Result<Self, (bytes::native_funding::Error, BootstrapWake)> {
        OwnedWakeCell::try_new(wake).map(|cell| Self(Some(cell)))
    }
    /// Exact passive prepared value layout; no source or payment authority.
    pub fn requested_working_layout() -> Layout {
        Layout::new::<Self>()
    }
    pub(crate) fn is_bound(&self) -> bool {
        self.0
            .as_ref()
            .map_or(false, |cell| cell.wake().has_bound_native_selector())
    }
    pub(crate) fn into_cell(mut self) -> OwnedWakeCell {
        self.0.take().expect("actualpreparedWakeCell")
    }
}
/// Exact per-original current Cell for the real17B fixed wake. Persistent
/// source Actions owns only this affine pointer, never inline IPC bytes.
pub fn requested_cell_layouts() -> [bytes::native_funding::RequestedLayout; 1] {
    [bytes::native_funding::RequestedLayout {
        role: bytes::native_funding::Role::Backing,
        layout: Layout::new::<WakeCell>(),
    }]
}
/// Source-private exact Cell family only; no Role/genericF chooses a base.
/// Original identity and actual17B IPC are independently checked by issuer.
pub fn matches_cell_layouts(actual: &[bytes::native_funding::RequestedLayout]) -> bool {
    let expected = requested_cell_layouts();
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.role == b.role && a.layout == b.layout)
}
pub(crate) struct OwnedWakeCell(Option<Box<WakeCell>>);
struct WakeCell {
    wake: Option<BootstrapWake>,
    fee: std::mem::ManuallyDrop<Option<bytes::native_funding::Charge>>,
    scope: std::mem::ManuallyDrop<Option<bytes::native_funding::ScopeRef>>,
}
impl OwnedWakeCell {
    pub(crate) fn try_new(
        wake: BootstrapWake,
    ) -> Result<Self, (bytes::native_funding::Error, BootstrapWake)> {
        use bytes::native_funding::{AllocationRequest, IpcCharge, IpcSubshare};
        let scope = wake.physical_scope();
        let fee = match scope.as_ref() {
            Some(scope) => {
                let actual = requested_cell_layouts();
                let shares = [IpcSubshare {
                    layout_index: 0,
                    bytes: 17,
                }];
                // SAFETY: exact pinned direct Wake17 Cell constructor, never
                // an amount/Role/type or received field selecting a source.
                match scope.reserve_source_request(unsafe {
                    bytes::native_funding::SourceAllocationRequest::from_source(
                        bytes::native_funding::SourceOperation::H2PingWake,
                        AllocationRequest {
                            actual: &actual,
                            ipc: IpcCharge::Subshares(&shares),
                        },
                    )
                }) {
                    Ok(fee) => Some(fee),
                    Err(error) => return Err((error, wake)),
                }
            }
            // Existing low-level ordinary component/source path has its own
            // explicit owner contract; this never pretends native qualification.
            None => None,
        };
        Ok(Self(Some(Box::new(WakeCell {
            wake: Some(wake),
            fee: std::mem::ManuallyDrop::new(fee),
            scope: std::mem::ManuallyDrop::new(scope),
        }))))
    }
    pub(crate) fn wake(&self) -> &BootstrapWake {
        self.0
            .as_ref()
            .expect("owned wake Cell")
            .wake
            .as_ref()
            .expect("actual wake")
    }
    pub(crate) fn wake_mut(&mut self) -> &mut BootstrapWake {
        self.0
            .as_mut()
            .expect("owned wake Cell")
            .wake
            .as_mut()
            .expect("actual wake")
    }
    #[inline(never)]
    #[allow(clippy::boxed_local)]
    fn unbox(value: Box<WakeCell>) -> WakeCell {
        *value
    }
    pub(crate) fn into_wake(mut self) -> BootstrapWake {
        let mut cell = Self::unbox(self.0.take().expect("owned wake Cell"));
        let wake = cell.wake.take().expect("actual wake");
        // Actual Cell Box already freed; returned wake retains its independent
        // original transient17B owner/loan through actual write or known refusal.
        // SAFETY: unique source owner takes these initialized MD fields once.
        drop(unsafe { std::mem::ManuallyDrop::take(&mut cell.scope) });
        // Paired typed owner LAST, after actualCellBoxfree and erasedscopeend.
        drop(
            // SAFETY: The unique initialized Cell has already been unboxed and freed; its paired fee is taken once after the erased scope ends, preserving the independent wake owner.
            unsafe { std::mem::ManuallyDrop::take(&mut cell.fee) });
        wake
    }
}
impl Drop for OwnedWakeCell {
    fn drop(&mut self) {
        if let Some(cell) = self.0.take() {
            let mut cell = Self::unbox(cell);
            let wake = cell.wake.take();
            // Actual Cell Box is free. Release its erased link before its
            // paired typed fee; the independent wake still holds its own link.
            // SAFETY: unique source owner consumes each initialized MD once.
            drop(unsafe { std::mem::ManuallyDrop::take(&mut cell.scope) });
            drop(
                // SAFETY: The unique initialized Cell has already been unboxed and freed; this takes its paired fee once after scope retirement and before the independent wake is dropped.
                unsafe { std::mem::ManuallyDrop::take(&mut cell.fee) });
            // Wake scope ends before its owner completion marker. Therefore
            // even cancellation before enqueue never announces completion
            // while the Cell fee or either source scope alias remains.
            drop(wake);
        }
    }
}
impl fmt::Debug for OwnedWakeCell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OwnedWakeCell { .. }")
    }
}

#[cfg(test)]
pub(crate) mod current_cell_tests {
    use super::*;
    use crate::native_current::stream_box_probe as probe;
    use bytes::native_funding::{
        AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, ScopeRef,
    };
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    struct Transient(Arc<AtomicBool>);
    // SAFETY: finite ordinary component fixture, never a native qualifier; actual
    // original transient Box is consumed before its modeled completion flag.
    unsafe impl BootstrapOwner for Transient {
        fn destroy(self: Box<Self>) {
            #[allow(clippy::boxed_local)]
            #[inline(never)]
            fn unbox(value: Box<Transient>) -> Transient {
                *value
            }
            unbox(self).0.store(true, Ordering::SeqCst);
        }
    }
    #[derive(Default)]
    pub(crate) struct Original {
        pub(crate) live: AtomicUsize,
        refuse: AtomicBool,
    }
    struct Paid(Arc<Original>, usize);
    // SAFETY: exact source Cell fixture with actual System allocation oracle;
    // consumes actual fee Box only after complete Cell deallocation is observed.
    unsafe impl AllocationOwner for Paid {
        fn destroy(self: Box<Self>) {
            #[allow(clippy::boxed_local)]
            #[inline(never)]
            fn unbox(value: Box<Paid>) -> Paid {
                *value
            }
            let paid = unbox(self);
            assert!(
                probe::FREED.load(Ordering::SeqCst),
                "actual17B Cell Box must free before its IPC/current credit"
            );
            paid.0.live.fetch_sub(paid.1, Ordering::SeqCst);
        }
    }
    // SAFETY: exact finite component bank only, no application current issuer,
    // profile, structural base or actual native source qualification advertised.
    unsafe impl AllocationScope for Original {
        // Finite source-only fixture: dispatch by the explicit pinned source
        // operation BEFORE its independently checked layouts/IPC. This grants
        // no application original, source/profile or generic payer authority.
        fn reserve_source_request(
            self: Arc<Self>,
            source: bytes::native_funding::SourceAllocationRequest<'_>,
        ) -> Result<bytes::native_funding::Charge, bytes::native_funding::Error> {
            if !matches!(
                source.operation(),
                bytes::native_funding::SourceOperation::H2PingWake
            ) {
                return Err(bytes::native_funding::Error::InvalidRequest);
            }
            self.reserve_request(source.request())
        }

        fn reserve(&self, _: &[bytes::native_funding::RequestedLayout]) -> Result<Charge, Error> {
            Err(Error::ScopeMismatch)
        }
        fn reserve_request(
            self: Arc<Self>,
            request: AllocationRequest<'_>,
        ) -> Result<Charge, Error> {
            if self.refuse.load(Ordering::SeqCst) {
                return Err(Error::Refused);
            }
            if !matches_cell_layouts(request.actual) || request.total_ipc_bytes()? != 17 {
                return Err(Error::InvalidRequest);
            }
            let amount = request.actual[0].layout.size();
            self.live.fetch_add(amount, Ordering::SeqCst);
            probe::PAYMENTS.fetch_add(1, Ordering::SeqCst);
            // SAFETY: actual source original debit above precedes actual Cell
            // constructor; caller retains this real fee until actual Box free.
            Ok(unsafe { Charge::from_prepaid_owner(Box::new(Paid(self, amount))) })
        }
    }
    fn wake(original: &Arc<Original>, retired: &Arc<AtomicBool>) -> BootstrapWake {
        // SAFETY: finite same-original fixture; no application source grant.
        let scope = unsafe { ScopeRef::from_prepaid_scope(original.clone()) };
        // SAFETY: isolated original transient owner contract, never currency.
        unsafe { BootstrapWake::from_prepaid_owner(Box::new(Transient(retired.clone()))) }
            .attach_physical_scope(scope)
    }
    pub(crate) fn selected_wake(
        original: &Arc<Original>,
        retired: &Arc<AtomicBool>,
        selector: [u8; 8],
    ) -> BootstrapWake {
        let scope =
            // SAFETY: This finite source-only fixture enforces prepayment and physical-free ordering; cloning its Arc preserves the same original without granting application authority.
            unsafe { ScopeRef::from_prepaid_scope(original.clone()) };
        match
            // SAFETY: The isolated fixture owns the actual transient completion marker and same original scope; selector bytes only exercise identity checks and create no currency.
            unsafe {
            BootstrapWake::from_prepaid_selector_owner(
                Box::new(Transient(retired.clone())),
                selector,
            )
        } {
            Ok(wake) => wake.attach_physical_scope(scope),
            Err(owner) => {
                owner.destroy();
                panic!("test selector must be nonzero")
            }
        }
    }
    #[test]
    fn prepared_cell_cancel_frees_actual_box_and_current_fee_before_wake_completion() {
        let _serial = probe::SERIAL.lock().unwrap();
        let original = Arc::new(Original::default());
        let retired = Arc::new(AtomicBool::new(false));
        let wake = selected_wake(&original, &retired, [5; 8]);
        probe::begin(requested_cell_layouts()[0].layout);
        let prepared = PreparedBootstrapWake::try_new(wake).unwrap();
        assert!(original.live.load(Ordering::SeqCst) > 0);
        assert!(!retired.load(Ordering::SeqCst));
        drop(prepared);
        assert!(probe::FREED.load(Ordering::SeqCst));
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        assert!(retired.load(Ordering::SeqCst));
        probe::end();
    }
    #[test]
    fn actual_bootstrap_cell_full17ipc_prepaid_then_box_frees_before_fee_while_transient_remains() {
        let _serial = probe::SERIAL.lock().unwrap();
        let original = Arc::new(Original::default());
        let retired = Arc::new(AtomicBool::new(false));
        let wake = wake(&original, &retired);
        probe::begin(requested_cell_layouts()[0].layout);
        let cell = OwnedWakeCell::try_new(wake).unwrap();
        assert_eq!(probe::BEFORE_PAYMENT.load(Ordering::SeqCst), 0);
        assert_eq!(probe::ALLOCS.load(Ordering::SeqCst), 1);
        assert!(original.live.load(Ordering::SeqCst) > 0);
        let wake = cell.into_wake();
        assert!(probe::FREED.load(Ordering::SeqCst));
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        assert!(
            !retired.load(Ordering::SeqCst),
            "source Cell credit never retires independently retained transient write owner"
        );
        drop(wake);
        assert!(retired.load(Ordering::SeqCst));
        probe::end();
    }
    #[test]
    fn actual_bootstrap_cell_refusal_returns_same_unwritten_transient_without_cell_alloc() {
        let _serial = probe::SERIAL.lock().unwrap();
        let original = Arc::new(Original::default());
        original.refuse.store(true, Ordering::SeqCst);
        let retired = Arc::new(AtomicBool::new(false));
        let wake = wake(&original, &retired);
        probe::begin(requested_cell_layouts()[0].layout);
        let (error, wake) = OwnedWakeCell::try_new(wake).unwrap_err();
        assert_eq!(error, Error::Refused);
        assert_eq!(probe::ALLOCS.load(Ordering::SeqCst), 0);
        assert_eq!(wake.written, 0);
        assert!(!retired.load(Ordering::SeqCst));
        drop(wake);
        assert!(retired.load(Ordering::SeqCst));
        probe::end();
    }
}
