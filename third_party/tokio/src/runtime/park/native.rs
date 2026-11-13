//! Actual native blocking-thread Parker. This uses the existing Inner algorithm,
//! with no ordinary TLS Parker creation or IO-loop-Parker payer substitution.
use super::Inner;
use bytes::native_funding::{
    AllocationRequest, Charge, Error, IpcCharge, RequestedLayout, Role, ScopeRef,
    SourceAllocationRequest, SourceOperation,
};
use std::{
    alloc::Layout,
    future::Future,
    mem::ManuallyDrop,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    task::{Context, Poll, RawWaker, RawWakerVTable, Waker},
};

struct State {
    inner: ManuallyDrop<Inner>,
    scope: ManuallyDrop<ScopeRef>,
    payment: ManuallyDrop<Charge>,
    fault: AtomicBool,
}
struct Owner(Option<Arc<State>>);
impl Owner {
    fn state(&self) -> &State {
        self.0.as_deref().expect("native Parker owner")
    }
    fn mark_fault(&self) {
        self.state().fault.store(true, Ordering::Release);
        // A refusal is not a successful poison receipt. Whole debt remains
        // held either way, and the qualified actual scope must override this.
        let _ = self.state().scope.mark_source_fault();
    }
    fn into_raw(mut self) -> *const () {
        Arc::into_raw(self.0.take().expect("native Parker owner")) as *const ()
    }
    unsafe fn from_raw(raw: *const ()) -> Self {
        // SAFETY: each pointer owns one actual strong raw reference; no Weak
        // or ordinary Arc may bypass this source finalizer.
        Self(Some(unsafe { Arc::from_raw(raw.cast::<State>()) }))
    }
    fn clone_owner(&self) -> Self {
        Self(Some(Arc::clone(
            self.0.as_ref().expect("native Parker owner"),
        )))
    }
    fn into_waker(self) -> Waker {
        // SAFETY: each vtable arm preserves the SAME canonical strong owner.
        unsafe { Waker::from_raw(RawWaker::new(self.into_raw(), &VTABLE)) }
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        // into_raw has already transferred its one strong owner. An empty
        // shell has no state/fee left to fault, including during an unwind.
        let Some(owner) = self.0.take() else { return };
        if std::thread::panicking() {
            owner.fault.store(true, Ordering::Release);
            let _ = owner.scope.mark_source_fault();
        }
        let Some(mut state) = Arc::into_inner(owner) else {
            return;
        };
        // The actual Arc shell is physically free now. Primitive mutex and
        // condvar native backend storage must die before the original charge.
        drop(unsafe { ManuallyDrop::take(&mut state.inner) });
        if state.fault.load(Ordering::Acquire) || std::thread::panicking() {
            let _ = state.scope.mark_source_fault();
            // ManuallyDrop keeps this actual original's whole debt/scope.
            return;
        }
        // Erased scope aliases MUST retire before the paired private source
        // ChargeOwner. Its concrete finalizer can then Arc::into_inner the
        // final source State and physically free that Arc before its loan.
        drop(unsafe { ManuallyDrop::take(&mut state.scope) });
        drop(unsafe { ManuallyDrop::take(&mut state.payment) });
    }
}
static VTABLE: RawWakerVTable = RawWakerVTable::new(clone_waker, wake, wake_by_ref, drop_waker);
unsafe fn clone_waker(raw: *const ()) -> RawWaker {
    let owner = ManuallyDrop::new(unsafe { Owner::from_raw(raw) });
    RawWaker::new(owner.clone_owner().into_raw(), &VTABLE)
}
unsafe fn wake(raw: *const ()) {
    let owner = unsafe { Owner::from_raw(raw) };
    owner.state().inner.unpark();
}
struct FaultOnUnwind<'a>(&'a Owner);
impl Drop for FaultOnUnwind<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.mark_fault();
        }
    }
}
unsafe fn wake_by_ref(raw: *const ()) {
    let owner = ManuallyDrop::new(unsafe { Owner::from_raw(raw) });
    let _fault = FaultOnUnwind(&owner);
    owner.state().inner.unpark();
}
unsafe fn drop_waker(raw: *const ()) {
    drop(unsafe { Owner::from_raw(raw) });
}

pub(crate) fn requested_layouts() -> Result<[RequestedLayout; 3], Error> {
    if !cfg!(all(
        target_os = "macos",
        target_pointer_width = "64",
        not(feature = "parking_lot")
    )) {
        return Err(Error::ScopeMismatch);
    }
    let arc = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<State>())
        .map_err(|_| Error::Capacity)?
        .0
        .pad_to_align();
    Ok([
        RequestedLayout {
            role: Role::Shared,
            layout: arc,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::from_size_align(64, 8).map_err(|_| Error::Capacity)?,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::from_size_align(48, 8).map_err(|_| Error::Capacity)?,
        },
    ])
}
/// Source quantities only. The optional Future Box is selected by the actual
/// Handle threshold, never a received amount or a Role-based payer selector.
pub(crate) fn future_box_layout<F: Future>() -> Option<RequestedLayout> {
    (size_of::<F>() > crate::runtime::BOX_FUTURE_THRESHOLD).then(|| RequestedLayout {
        role: Role::Backing,
        layout: Layout::new::<F>(),
    })
}
pub(crate) struct NativeParkThread {
    owner: Owner,
}
impl NativeParkThread {
    pub(crate) fn new(
        scope: &ScopeRef,
        future_box: Option<RequestedLayout>,
    ) -> Result<Self, Error> {
        let fixed = requested_layouts()?;
        let actual = [fixed[0], fixed[1], fixed[2], future_box.unwrap_or(fixed[2])];
        let n = if future_box.is_some() { 4 } else { 3 };
        // SAFETY: this exact source constructor chooses its own operation.
        // The caller's SAME original/source qualification remains independent.
        let request = unsafe {
            SourceAllocationRequest::from_source(
                SourceOperation::TokioNativeParker,
                AllocationRequest {
                    actual: &actual[..n],
                    ipc: IpcCharge::Control,
                },
            )
        };
        let payment = scope.reserve_source_request(request)?;
        let inner = Inner {
            state: super::AtomicUsize::new(super::EMPTY),
            mutex: super::Mutex::new(()),
            condvar: super::Condvar::new(),
        };
        let owner = Owner(Some(Arc::new(State {
            inner: ManuallyDrop::new(inner),
            scope: ManuallyDrop::new(scope.clone()),
            payment: ManuallyDrop::new(payment),
            fault: AtomicBool::new(false),
        })));
        Ok(Self { owner })
    }
    pub(crate) fn block_on_timeout<F: Future>(
        &mut self,
        future: F,
        timeout: Option<std::time::Duration>,
    ) -> Option<F::Output> {
        let start = std::time::Instant::now();
        let waker = self.owner.clone_owner().into_waker();
        let mut cx = Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        loop {
            if let Poll::Ready(value) = crate::task::coop::budget(|| future.as_mut().poll(&mut cx))
            {
                return Some(value);
            }
            if let Some(timeout) = timeout {
                let remaining = timeout.checked_sub(start.elapsed())?;
                self.owner.state().inner.park_timeout(remaining);
            } else {
                self.owner.state().inner.park();
            }
        }
    }
    pub(crate) fn block_on<F: Future>(&mut self, future: F) -> F::Output {
        let waker = self.owner.clone_owner().into_waker();
        let mut cx = Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        loop {
            if let Poll::Ready(value) = crate::task::coop::budget(|| future.as_mut().poll(&mut cx))
            {
                return value;
            }
            self.owner.state().inner.park();
        }
    }
}

/// Borrowed source observation only. Same real static vtable and the held
/// Waker borrow prove this is the exact live source object; no Arc/Weak/Scope,
/// ownership, permission, current, payer or retirement receipt is returned.
pub(crate) fn observe(
    waker: &Waker,
) -> Option<crate::native_current_funding::NativeParkerWakerObservation> {
    if !std::ptr::eq(waker.vtable(), &VTABLE) || waker.data().is_null() {
        return None;
    }
    let (arc, offset) = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<State>())
        .ok()?;
    let allocation = (waker.data() as usize).checked_sub(offset)?;
    // SAFETY: exact static native vtable plus the borrowed live owning Waker
    // retain this actual State throughout the atomic observation.
    let state = unsafe { &*waker.data().cast::<State>() };
    Some(
        crate::native_current_funding::NativeParkerWakerObservation {
            allocation_address: allocation,
            allocation_layout: arc.pad_to_align(),
            parked: state.inner.state.load(std::sync::atomic::Ordering::SeqCst) == super::PARKED,
        },
    )
}
