//! Exact source-owned native current allocations, not an account or authority.
//! A same-original scope must already be genuine and source-qualified.
use bytes::native_funding::{
    AllocationRequest, Charge, Error, IpcCharge, RequestedLayout, Role, ScopeRef,
};
use std::{
    alloc::Layout,
    fmt,
    future::Future,
    mem::ManuallyDrop,
    pin::Pin,
    task::{Context, Poll},
};

/// A real concrete future allocation with its original charge held OUTSIDE the
/// actual Pin<Box<F>>. Future readiness/inner Drop never returns the outer fee.
pub struct NativeBoxFuture<'a, T> {
    inner: Option<Pin<Box<dyn Future<Output = T> + Send + 'a>>>,
    charge: ManuallyDrop<Option<Charge>>,
    scope: ManuallyDrop<Option<ScopeRef>>,
}
impl<T> fmt::Debug for NativeBoxFuture<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeBoxFuture").finish_non_exhaustive()
    }
}
impl<'a, T> NativeBoxFuture<'a, T> {
    /// Pay the exact actual concrete F layout before its Box constructor. This
    /// creates no current/extra allowance/Source or complete outer-scope proof.
    pub fn try_new<F>(future: F, scope: &ScopeRef, ipc: IpcCharge<'_>) -> Result<Self, Error>
    where
        F: Future<Output = T> + Send + 'a,
    {
        let layout = Layout::new::<F>();
        let actual = [RequestedLayout {
            role: Role::Backing,
            layout,
        }];
        let charge = scope.reserve_request(AllocationRequest {
            actual: &actual,
            ipc,
        })?;
        let inner = Box::pin(future);
        Ok(Self {
            inner: Some(inner),
            charge: ManuallyDrop::new(Some(charge)),
            scope: ManuallyDrop::new(Some(scope.clone())),
        })
    }
    /// Preserve an already constructed ordinary future without claiming native
    /// adoption or funding. This path does not create an extra allocation.
    pub fn ordinary(inner: Pin<Box<dyn Future<Output = T> + Send + 'a>>) -> Self {
        Self {
            inner: Some(inner),
            charge: ManuallyDrop::new(None),
            scope: ManuallyDrop::new(None),
        }
    }
}
impl<T> Future for NativeBoxFuture<'_, T> {
    type Output = T;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        self.inner
            .as_mut()
            .expect("live boxed future")
            .as_mut()
            .poll(cx)
    }
}
impl<T> Drop for NativeBoxFuture<'_, T> {
    fn drop(&mut self) {
        // Normal drop completes the actual inner future destructor AND its Box
        // deallocation before the original payment-owner Box can be destroyed.
        // If any real destructor unwinds, ManuallyDrop preserves debt/scope.
        drop(self.inner.take());
        // SAFETY: these move-only values are taken exactly once, only after the
        // actual Pin<Box<dyn Future>> allocation is fully destroyed above.
        drop(unsafe { ManuallyDrop::take(&mut self.charge) });
        // Keep the source scope through the actual payer Charge-owner Box free.
        // SAFETY: same single finalizer/ordering as the charge above.
        drop(unsafe { ManuallyDrop::take(&mut self.scope) });
    }
}

#[cfg(feature = "rt")]
pub(crate) struct TaskInvoice {
    pub(crate) next: *mut TaskInvoice,
    scope: ManuallyDrop<ScopeRef>,
    charge: ManuallyDrop<Charge>,
}
#[cfg(feature = "rt")]
impl TaskInvoice {
    pub(crate) fn same(&self, scope: &ScopeRef) -> bool {
        self.scope.is_same_scope(scope)
    }
    pub(crate) fn new(
        layout: Layout,
        scope: &ScopeRef,
        ipc: IpcCharge<'_>,
    ) -> Result<Box<Self>, Error> {
        let actual = [
            RequestedLayout {
                role: Role::Shared,
                layout,
            },
            RequestedLayout {
                role: Role::Invoice,
                layout: Layout::new::<Self>(),
            },
        ];
        let charge = scope.reserve_request(AllocationRequest {
            actual: &actual,
            ipc,
        })?;
        Ok(Box::new(Self {
            next: std::ptr::null_mut(),
            scope: ManuallyDrop::new(scope.clone()),
            charge: ManuallyDrop::new(charge),
        }))
    }
    #[allow(clippy::boxed_local)]
    #[inline(never)]
    fn unbox(value: Box<Self>) -> Self {
        *value
    }
    pub(crate) unsafe fn after_actual_task_free(mut head: *mut Self) {
        while !head.is_null() {
            // SAFETY: the task's source deallocator detached this unique list
            // only after the real task reference count reached zero. Nodes
            // came from Box::into_raw and no live task/waker can access them.
            let node = Self::unbox(unsafe { Box::from_raw(head) });
            head = node.next;
            drop(ManuallyDrop::into_inner(node.charge));
            drop(ManuallyDrop::into_inner(node.scope));
        }
    }
}

/// Read the exact private Cell<actual Future, actual Scheduler> allocation
/// layout from the currently executing task's real vtable. No account, Task,
/// Source, price grant or physical retirement fact is constructed.
#[cfg(feature = "rt")]
pub fn current_task_native_layout() -> Result<Layout, Error> {
    crate::runtime::task::current_native_layout()
}
/// Adopt the actual existing non-native task Cell before first native-owned
/// use. Charges stay until its real last task/waker/abort/join reference frees
/// that allocation, not at Future::Ready, callback end or JoinHandle readiness.
///
/// # Safety
/// This exact task must originate outside native/HDFS ownership, with no prior
/// unpaid native use. The real source/current scope and source classification
/// must be qualified independently; the descriptor/Task id does not prove it.
#[cfg(feature = "rt")]
pub unsafe fn adopt_current_task(scope: &ScopeRef, ipc: IpcCharge<'_>) -> Result<(), Error> {
    crate::runtime::task::adopt_current_native(scope, ipc)
}

// The complete actual allocation and this private invoice are prepaid together.
// The raw chain belongs exclusively to one source backing and never escapes.
#[cfg(not(loom))]
pub(crate) struct AllocationInvoice {
    pub(crate) next: *mut Self,
    scope: ManuallyDrop<ScopeRef>,
    charge: ManuallyDrop<Charge>,
    ipc_bytes: usize,
}
#[cfg(not(loom))]
impl AllocationInvoice {
    pub(crate) fn matches(
        &self,
        scope: &ScopeRef,
        layout: Layout,
        ipc: IpcCharge<'_>,
    ) -> Result<bool, Error> {
        if !self.scope.is_same_scope(scope) {
            return Ok(false);
        }
        let actual = [
            RequestedLayout {
                role: Role::Shared,
                layout,
            },
            RequestedLayout {
                role: Role::Invoice,
                layout: Layout::new::<Self>(),
            },
        ];
        let ipc_bytes = AllocationRequest {
            actual: &actual,
            ipc,
        }
        .total_ipc_bytes()?;
        if ipc_bytes != self.ipc_bytes {
            return Err(Error::ScopeMismatch);
        }
        Ok(true)
    }
    pub(crate) fn new(
        layout: Layout,
        scope: &ScopeRef,
        ipc: IpcCharge<'_>,
    ) -> Result<Box<Self>, Error> {
        let actual = [
            RequestedLayout {
                role: Role::Shared,
                layout,
            },
            RequestedLayout {
                role: Role::Invoice,
                layout: Layout::new::<Self>(),
            },
        ];
        let request = AllocationRequest {
            actual: &actual,
            ipc,
        };
        let ipc_bytes = request.total_ipc_bytes()?;
        let charge = scope.reserve_request(request)?;
        Ok(Box::new(Self {
            next: std::ptr::null_mut(),
            scope: ManuallyDrop::new(scope.clone()),
            charge: ManuallyDrop::new(charge),
            ipc_bytes,
        }))
    }
    #[allow(clippy::boxed_local)]
    #[inline(never)]
    fn unbox(value: Box<Self>) -> Self {
        *value
    }
    pub(crate) unsafe fn after_actual_free(mut head: *mut Self) {
        while !head.is_null() {
            // SAFETY: source finalizer detached its unique chain after the real
            // outer allocation was freed. No native raw/Weak owner can escape.
            let value = Self::unbox(unsafe { Box::from_raw(head) });
            head = value.next;
            drop(ManuallyDrop::into_inner(value.charge));
            drop(ManuallyDrop::into_inner(value.scope));
        }
    }
}

/// Fallible native send refusal, retaining the actual unsent value.
#[cfg(not(loom))]
#[derive(Debug)]
pub enum NativeTrySendError<T> {
    /// The existing channel has no available permit.
    Full(T),
    /// The existing channel is closed.
    Closed(T),
    /// The genuine original scope refused before claiming a list slot.
    Funding(Error, T),
}

// Allocation-free source physical-access controls. These counters describe
// live borrows only; they never admit requests, grant money or enlarge limits.
#[cfg(not(loom))]
#[derive(Debug)]
pub(crate) struct NativeGate(std::sync::atomic::AtomicBool);
#[cfg(not(loom))]
impl NativeGate {
    pub(crate) const fn new() -> Self {
        Self(std::sync::atomic::AtomicBool::new(false))
    }
    pub(crate) fn lock(&self) -> NativeGateGuard<'_> {
        while self
            .0
            .compare_exchange_weak(
                false,
                true,
                std::sync::atomic::Ordering::Acquire,
                std::sync::atomic::Ordering::Relaxed,
            )
            .is_err()
        {
            std::hint::spin_loop();
            std::thread::yield_now();
        }
        NativeGateGuard(self)
    }
}
#[cfg(not(loom))]
pub(crate) struct NativeGateGuard<'a>(&'a NativeGate);
#[cfg(not(loom))]
impl Drop for NativeGateGuard<'_> {
    fn drop(&mut self) {
        self.0 .0.store(false, std::sync::atomic::Ordering::Release);
    }
}
#[cfg(not(loom))]
pub(crate) struct NativePhysical(std::sync::atomic::AtomicUsize);
#[cfg(not(loom))]
impl NativePhysical {
    pub(crate) fn new() -> Self {
        Self(std::sync::atomic::AtomicUsize::new(0))
    }
    pub(crate) fn read(&self) -> NativePhysicalGuard<'_> {
        use std::sync::atomic::Ordering::{Acquire, Relaxed};
        loop {
            let value = self.0.load(Relaxed);
            if value < usize::MAX - 1
                && self
                    .0
                    .compare_exchange_weak(value, value + 1, Acquire, Relaxed)
                    .is_ok()
            {
                return NativePhysicalGuard {
                    source: self,
                    exclusive: false,
                };
            }
            std::hint::spin_loop();
            std::thread::yield_now();
        }
    }
    pub(crate) fn write(&self) -> NativePhysicalGuard<'_> {
        while self
            .0
            .compare_exchange_weak(
                0,
                usize::MAX,
                std::sync::atomic::Ordering::Acquire,
                std::sync::atomic::Ordering::Relaxed,
            )
            .is_err()
        {
            std::hint::spin_loop();
            std::thread::yield_now();
        }
        NativePhysicalGuard {
            source: self,
            exclusive: true,
        }
    }
}
#[cfg(not(loom))]
pub(crate) struct NativePhysicalGuard<'a> {
    source: &'a NativePhysical,
    exclusive: bool,
}
#[cfg(not(loom))]
impl Drop for NativePhysicalGuard<'_> {
    fn drop(&mut self) {
        if self.exclusive {
            self.source.0.store(0, std::sync::atomic::Ordering::Release);
        } else {
            self.source
                .0
                .fetch_sub(1, std::sync::atomic::Ordering::Release);
        }
    }
}
