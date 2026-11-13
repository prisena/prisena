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
    source_fault: std::sync::atomic::AtomicBool,
    scope: ManuallyDrop<ScopeRef>,
    charge: ManuallyDrop<Charge>,
}
#[cfg(feature = "rt")]
impl TaskInvoice {
    pub(crate) fn from_prepaid(scope: &ScopeRef, charge: Charge) -> Box<Self> {
        Box::new(Self {
            next: std::ptr::null_mut(),
            source_fault: std::sync::atomic::AtomicBool::new(false),
            scope: ManuallyDrop::new(scope.clone()),
            charge: ManuallyDrop::new(charge),
        })
    }
    pub(crate) fn recover_prepaid(value: Box<Self>) -> Charge {
        let node = Self::unbox(value);
        drop(ManuallyDrop::into_inner(node.scope));
        ManuallyDrop::into_inner(node.charge)
    }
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
            source_fault: std::sync::atomic::AtomicBool::new(false),
            scope: ManuallyDrop::new(scope.clone()),
            charge: ManuallyDrop::new(charge),
        }))
    }
    #[allow(clippy::boxed_local)]
    #[inline(never)]
    fn unbox(value: Box<Self>) -> Self {
        *value
    }
    /// The actual owning poll/drop/output unwind, before Tokio catches it.
    /// Caller holds a live Task Cell reference: invoice links are immutable
    /// after publication and removed only by its exclusive actual deallocator.
    /// No invoice is created, released or adopted by this failure operation.
    pub(crate) unsafe fn mark_owning_fault(mut head: *mut Self) {
        while !head.is_null() {
            // SAFETY: a genuine live Cell owner prevents list deallocation;
            // every next pointer was published before its head Acquire load.
            let invoice = unsafe { &*head };
            invoice
                .source_fault
                .store(true, std::sync::atomic::Ordering::Release);
            let _ = invoice.scope.mark_source_fault();
            head = invoice.next;
        }
    }
    pub(crate) unsafe fn after_actual_task_free(mut head: *mut Self) {
        while !head.is_null() {
            // SAFETY: the task's source deallocator detached this unique list
            // only after the real task reference count reached zero. Nodes
            // came from Box::into_raw and no live task/waker can access them.
            let node = Self::unbox(unsafe { Box::from_raw(head) });
            head = node.next;
            if node.source_fault.load(std::sync::atomic::Ordering::Acquire) {
                let _ = node.scope.mark_source_fault();
                // Tokio catches owning Future panics. Do not mistake that
                // catch boundary for clean destruction or return whole debt.
                std::mem::forget(ManuallyDrop::into_inner(node.scope));
                std::mem::forget(ManuallyDrop::into_inner(node.charge));
                continue;
            }
            // Actual Task Cell and invoice Box already physically free.
            // Retire the erased alias before its paired typed source owner,
            // which may be the real final Arc::into_inner source finalizer.
            drop(ManuallyDrop::into_inner(node.scope));
            drop(ManuallyDrop::into_inner(node.charge));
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
    source_operation: Option<bytes::native_funding::SourceOperation>,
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
            source_operation: None,
        }))
    }
    pub(crate) fn matches_source(
        &self,
        scope: &ScopeRef,
        layout: Layout,
        ipc: IpcCharge<'_>,
        operation: bytes::native_funding::SourceOperation,
    ) -> Result<bool, Error> {
        if self.source_operation != Some(operation) {
            return Ok(false);
        }
        self.matches(scope, layout, ipc)
    }
    pub(crate) fn new_source(
        layout: Layout,
        scope: &ScopeRef,
        ipc: IpcCharge<'_>,
        operation: bytes::native_funding::SourceOperation,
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
        // SAFETY: fixed actual pinned-source constructor chose operation;
        // genuine original/source eligibility is already independently bound.
        let charge = scope.reserve_source_request(unsafe {
            bytes::native_funding::SourceAllocationRequest::from_source(operation, request)
        })?;
        Ok(Box::new(Self {
            next: std::ptr::null_mut(),
            scope: ManuallyDrop::new(scope.clone()),
            charge: ManuallyDrop::new(charge),
            ipc_bytes,
            source_operation: Some(operation),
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
            // Actual Chan/Block backing and invoice Box already physically
            // free. The paired typed owner must be last, after erased ScopeRef.
            drop(ManuallyDrop::into_inner(value.scope));
            drop(ManuallyDrop::into_inner(value.charge));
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

/// Quote the exact actual blocking task Cell BEFORE `spawn_blocking` constructs
/// it, for this concrete per-call closure and result. Includes the private real
/// Header/Trailer and selected alignment/features. The source's auto-box threshold
/// and tracing wrapper select the SAME actual Cell type as `spawn_blocking`.
/// This grants no account, source, base family or physical retirement proof.
#[cfg(all(feature = "rt", not(loom)))]
pub fn blocking_task_native_layout<F, R>() -> Layout
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    crate::runtime::native_blocking_task_layout::<F, R>()
}

/// The separate actual closure Box created by `spawn_blocking` for large F,
/// if selected by its source-owned threshold. The Cell quote above excludes
/// this allocation; a concrete current caller must prepay both when present.
#[cfg(all(feature = "rt", not(loom)))]
pub fn blocking_task_native_closure_box_layout<F>() -> Option<Layout> {
    crate::runtime::native_blocking_closure_box_layout::<F>()
}

/// Reconstruct ONLY the default Tokio pointer-to-unit-Future Cell families.
/// A selected named source must independently prove actual default executor,
/// its exact owned driver Box type/custody and complete source eligibility.
/// Layout equality is quantity validation, never generic F or base authority.
#[cfg(all(feature = "rt", not(loom)))]
pub fn unit_pointer_task_requested_layouts() -> [[RequestedLayout; 2]; 2] {
    crate::runtime::task::unit_pointer_task_layouts()
}

/// Actual Send task ref captured by a separately proven named source executor.
/// This creates no Arc allocation, task, source authority, payer or allowance.
#[cfg(all(feature = "rt", not(loom)))]
pub use crate::runtime::task::NativeSendTaskOrigin;
/// Capture the ACTUAL current executing Send task, with a real owning ref.
///
/// # Safety
/// The selected concrete source proves this task's Future and output are Send.
/// Tonic's named default TokioExecutor pointer-to-unit Future satisfies this;
/// a custom executor, task ID/amount/Role or generic F does not supply proof.
#[cfg(all(feature = "rt", not(loom)))]
pub unsafe fn capture_current_send_task_origin() -> Result<NativeSendTaskOrigin, Error> {
    // SAFETY: forward the caller's genuine concrete Send-task source proof.
    unsafe { crate::runtime::task::capture_current_send_native_origin() }
}

/// Exact source allocation requests for one existing blocking-task factory.
/// Quantities do not select a payer, source profile or structural-base family.
#[cfg(all(feature = "rt", not(loom)))]
#[derive(Clone, Copy, Debug)]
pub struct NativeBlockingTaskLayouts {
    /// Actual selected Cell<BlockingTask<F>,BlockingSchedule>, including source
    /// tracing/large-F selection, not Layout<F> or an arbitrary closure echo.
    pub cell: RequestedLayout,
    /// Complete actual private TaskInvoice, paid before constructing that Box.
    pub invoice: RequestedLayout,
    /// The source's separate Box<F> iff its real auto-box threshold selects it.
    pub closure_box: Option<RequestedLayout>,
}
/// Read the actual source's complete Cell/Invoice/optional closure Box shapes.
/// The original caller pays its own concrete by-value F/container/deep captures
/// independently before constructing those values. This is not source admission.
#[cfg(all(feature = "rt", not(loom)))]
pub fn blocking_task_requested_layouts<F, R>() -> NativeBlockingTaskLayouts
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    NativeBlockingTaskLayouts {
        cell: RequestedLayout {
            role: Role::Shared,
            layout: blocking_task_native_layout::<F, R>(),
        },
        invoice: RequestedLayout {
            role: Role::Invoice,
            layout: Layout::new::<TaskInvoice>(),
        },
        closure_box: blocking_task_native_closure_box_layout::<F>().map(|layout| RequestedLayout {
            role: Role::Backing,
            layout,
        }),
    }
}
/// Move-only exact original prepayment, never a constructor from peer amounts.
/// Its one invoice is transferred only to a new source-owned actual task Cell.
#[cfg(all(feature = "rt", not(loom)))]
pub(crate) struct TaskPrepayment(Option<Box<TaskInvoice>>);
#[cfg(all(feature = "rt", not(loom)))]
impl TaskPrepayment {
    fn reserve(
        scope: &ScopeRef,
        actual: &[RequestedLayout],
        ipc: IpcCharge<'_>,
    ) -> Result<Self, Error> {
        let charge = scope.reserve_request(AllocationRequest { actual, ipc })?;
        Ok(Self(Some(TaskInvoice::from_prepaid(scope, charge))))
    }
    pub(crate) fn into_raw(mut self) -> *mut TaskInvoice {
        Box::into_raw(self.0.take().expect("one prepaid native task invoice"))
    }
}
#[cfg(all(feature = "rt", not(loom)))]
impl Drop for TaskPrepayment {
    fn drop(&mut self) {
        if let Some(invoice) = self.0.take() {
            if std::thread::panicking() {
                std::mem::forget(invoice);
            } else {
                // Unused before any Task/closure constructor; actual invoice
                // Box frees before returning this SAME unused original charge.
                drop(TaskInvoice::recover_prepaid(invoice));
            }
        }
    }
}
/// Actual SAME blocking-pool structural/platform source quantities. No task F,
/// payer, Source, budget, aggregate amount or constructor grant is returned.
#[cfg(all(feature = "rt", not(loom)))]
#[derive(Clone, Copy, Debug)]
pub struct NativeBlockingPoolSourceLayouts {
    /// Complete actual Inner Arc and its selected native mutex/condvar backends.
    pub inner: [RequestedLayout; 3],
    /// SAME64-slot native FIFO backing.
    pub fifo: RequestedLayout,
    /// SAME registry backing at the unchanged actual configured thread cap.
    pub registry: RequestedLayout,
    /// Shared shutdown Sender Arc, distinct from its native oneshot Cell.
    pub shutdown_sender: RequestedLayout,
    /// Independently owned native shutdown channel Cell.
    pub shutdown_channel: RequestedLayout,
    /// Exact same () one-shot Inner/NativeInner constructor working values,
    /// jointly prepaid with its existing independent shutdown Sender owner.
    pub shutdown_working: [RequestedLayout; 2],
    /// Actual fixed worker packet, platform stack/TCB, alternate stack and TLV.
    pub worker: [RequestedLayout; 8],
}
/// Read exact source quantities for the supplied actual configured thread cap.
/// The closed application factory independently binds the expected config;
/// callers cannot turn this descriptive number into original-source authority.
#[cfg(all(feature = "rt", not(loom)))]
pub fn native_blocking_pool_source_layouts(
    actual_thread_cap: usize,
) -> Result<NativeBlockingPoolSourceLayouts, Error> {
    crate::runtime::native_blocking_source_layouts(actual_thread_cap)
}

/// Read only whether the current runtime has an existing idle blocking worker
/// OR its selected source-owned SAME pool can cold-start the next actual worker,
/// together with spare existing FIFO capacity. This is capacity, not Source/Ready, payment
/// or platform/pool qualification. It allocates nothing and starts no worker.
#[cfg(all(feature = "rt", not(loom)))]
pub fn blocking_pool_can_accept_native() -> bool {
    crate::runtime::Handle::try_current()
        .is_ok_and(|handle| handle.blocking_pool_can_accept_native())
}

/// Prepay the actual blocking task Cell, complete invoice and optional large
/// closure Box BEFORE any of those constructors; use the existing blocking FIFO,
/// task and scheduler. A cold/shutdown pool or full existing queue refuses
/// BEFORE Task/large-closure construction and returns the SAME uncalled F.
/// A selected source-owned pool may start the SAME fixed worker role from cold,
/// prepaid by its original structural source. This entry never grows the FIFO.
/// Task Ready/Join/abort do not return its original fee: the existing real last
/// task/waker/abort/join ref deallocator releases the invoice after System.free.
///
/// This source primitive covers ONLY those named actual allocations. It does
/// not fund a runtime, queue growth, capture heap, result, trace
/// subscriber or platform backing and never qualifies generic F/Role/layout.
///
/// # Safety
/// The fixed source caller has qualified the SAME original scope, complete
/// captures/container, runtime/blocking pool/thread and queue ownership before
/// native use. A source-owned cold pool has its own independently bound original
/// structural payment; no generic F receives its source grant. No unqualified
/// pool/thread/queue growth or mutable tracing
/// configuration may be hidden behind this Task Cell payment. Full application
/// caller/artifact/platform qualification remains independent.
#[cfg(all(feature = "rt", not(loom)))]
#[track_caller]
pub unsafe fn spawn_blocking_native<F, R>(
    func: F,
    scope: &ScopeRef,
    ipc: IpcCharge<'_>,
) -> Result<crate::task::JoinHandle<R>, (Error, F)>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let handle = match crate::runtime::Handle::try_current() {
        Ok(handle) => handle,
        Err(_) => return Err((Error::ScopeMismatch, func)),
    };
    if !handle.blocking_pool_can_accept_native() {
        return Err((Error::Capacity, func));
    }
    let layouts = blocking_task_requested_layouts::<F, R>();
    let actual = [
        layouts.cell,
        layouts.invoice,
        layouts.closure_box.unwrap_or(layouts.invoice),
    ];
    let count = if layouts.closure_box.is_some() { 3 } else { 2 };
    let prepaid = match TaskPrepayment::reserve(scope, &actual[..count], ipc) {
        Ok(prepaid) => prepaid,
        Err(error) => return Err((error, func)),
    };
    let size = std::mem::size_of::<F>();
    match handle.spawn_blocking_native_prepaid(
        func,
        crate::util::trace::SpawnMeta::new_unnamed(size),
        prepaid,
    ) {
        Ok(handle) => Ok(handle),
        Err((error, func, prepaid)) => {
            drop(prepaid);
            Err((error, func))
        }
    }
}

/// Opaque actual-runtime seed proof. Borrowing its real Handle prevents runtime
/// destruction; no account, Scope, seed, charge or constructor grant escapes.
#[cfg(all(feature = "rt", not(loom)))]
pub struct NativeRuntimeSeedProof<'a> {
    pub(crate) seed_identity: usize,
    pub(crate) _handle: &'a crate::runtime::Handle,
}
#[cfg(all(feature = "rt", not(loom)))]
impl fmt::Debug for NativeRuntimeSeedProof<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeRuntimeSeedProof")
            .finish_non_exhaustive()
    }
}
/// Exact independently paid native Parker Arc/mutex/condvar source quantities.
/// These are distinct from an IO-loop Parker and from runtime RNG storage.
#[cfg(all(feature = "rt", not(loom)))]
pub fn native_parker_requested_layouts() -> Result<[RequestedLayout; 3], Error> {
    crate::runtime::park::native_requested_layouts()
}
/// The real selected Handle threshold may also create ONE concrete Future Box.
/// Quantity is not generic-F source qualification or an original/payer choice.
#[cfg(all(feature = "rt", not(loom)))]
pub fn native_block_on_future_box_requested_layout<F: Future>() -> Option<RequestedLayout> {
    crate::runtime::park::native_future_box_layout::<F>()
}
/// The actual seed mutex's selected native backend and distinct invoice Box.
/// Full runtime/seed inline structure belongs to the runtime structural base.
#[cfg(all(feature = "rt", not(loom)))]
pub fn native_runtime_seed_requested_layouts() -> Result<[RequestedLayout; 2], Error> {
    crate::util::rand::RngSeedGenerator::native_requested_layouts()
}

/// Read-only actual native Parker source observation. A parked bit supplies no
/// source/current/resource/free fact and cannot qualify a reader or constructor.
#[cfg(all(feature = "rt", not(loom)))]
#[derive(Clone, Copy, Debug)]
pub struct NativeParkerWakerObservation {
    /// Actual current Arc allocation, observed only while a real Waker is held.
    pub allocation_address: usize,
    /// Complete actual selected source Arc layout, not a quote from a caller.
    pub allocation_layout: Layout,
    /// Current existing Parker atomic, solely for source synchronization tests.
    pub parked: bool,
}
/// Refuse unknown source Wakers. Does not extract an owner, Scope, Arc or Weak.
#[cfg(all(feature = "rt", not(loom)))]
pub fn native_parker_waker_observation(
    waker: &std::task::Waker,
) -> Option<NativeParkerWakerObservation> {
    crate::runtime::park::observe_native_waker(waker)
}

/// Borrowed proof-bound observation of an existing paid stable-runtime seed.
/// No owner/Arc/Weak/Scope, seed mutation, current or Source grant is returned.
#[cfg(all(feature = "rt", not(loom)))]
#[derive(Clone, Copy, Debug)]
pub struct NativeRuntimeSeedObservation {
    /// Next two real source-generator pairs, observed only on a scalar copy.
    pub next_seed_pairs: [(u32, u32); 2],
    /// Exact actual existing private invoice Box, for System-free observation.
    pub invoice_address: usize,
    /// Exact actual source invoice allocation layout.
    pub invoice_layout: Layout,
}
/// Read only the already entered runtime's actual current RNG pair. Outside
/// its entered context returns None. No seed is generated, replaced or cached.
#[cfg(all(feature = "rt", not(loom)))]
pub fn current_runtime_rng_source_pair() -> Option<(u32, u32)> {
    crate::runtime::context::native_current_rng_source_pair()
}

/// Exact stable current-thread unit-Future Task Cell, invoice and selected
/// threshold Future Box. Quantities provide no source, scheduler or payer proof.
#[cfg(all(feature = "rt", not(loom), not(tokio_unstable)))]
#[derive(Clone, Copy, Debug)]
pub struct NativeUnitTaskLayouts {
    /// Actual source Task Cell with its private fixed panic guard.
    pub cell: RequestedLayout,
    /// Actual complete source-owned affine invoice Box.
    pub invoice: RequestedLayout,
    /// Actual boxed guarded Future iff the real threshold selects it.
    pub future_box: Option<RequestedLayout>,
}
/// Read the exact stable current-thread unit Task constructor shapes.
#[cfg(all(feature = "rt", not(loom), not(tokio_unstable)))]
pub fn unit_task_requested_layouts<F>() -> NativeUnitTaskLayouts
where
    F: Future<Output = ()> + Send + 'static,
{
    type Scheduler = std::sync::Arc<crate::runtime::scheduler::current_thread::Handle>;
    let boxed = std::mem::size_of::<NativeUnitTask<F>>() > crate::runtime::BOX_FUTURE_THRESHOLD;
    let cell = if boxed {
        crate::runtime::task::native_cell_layout::<Pin<Box<NativeUnitTask<F>>>, Scheduler>()
    } else {
        crate::runtime::task::native_cell_layout::<NativeUnitTask<F>, Scheduler>()
    };
    NativeUnitTaskLayouts {
        cell: RequestedLayout {
            role: Role::Shared,
            layout: cell,
        },
        invoice: RequestedLayout {
            role: Role::Invoice,
            layout: Layout::new::<TaskInvoice>(),
        },
        future_box: boxed.then(|| RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<NativeUnitTask<F>>(),
        }),
    }
}

/// Exact stable multi-thread source Cell/invoice/thresholdBox for the SAME
/// unit-Future constructor. Source/runtime/cold/pool/growth qualification stays
/// independent; this quantity getter grants no scheduler, payer or Source right.
#[cfg(all(feature = "rt-multi-thread", not(loom), not(tokio_unstable)))]
pub fn unit_task_multi_thread_requested_layouts<F>() -> NativeUnitTaskLayouts
where
    F: Future<Output = ()> + Send + 'static,
{
    type Scheduler = std::sync::Arc<crate::runtime::scheduler::multi_thread::Handle>;
    let mut layouts = unit_task_requested_layouts::<F>();
    layouts.cell.layout = if layouts.future_box.is_some() {
        crate::runtime::task::native_cell_layout::<Pin<Box<NativeUnitTask<F>>>, Scheduler>()
    } else {
        crate::runtime::task::native_cell_layout::<NativeUnitTask<F>, Scheduler>()
    };
    layouts
}

/// Actual multi-thread Task source only when this dependency feature selects it.
/// A current-thread-only consumer cannot obtain substitute scheduler quantities.
#[cfg(all(feature = "rt", not(loom), not(tokio_unstable)))]
pub fn selected_unit_task_multi_thread_requested_layouts<F>() -> Option<NativeUnitTaskLayouts>
where
    F: Future<Output = ()> + Send + 'static,
{
    #[cfg(feature = "rt-multi-thread")]
    {
        Some(unit_task_multi_thread_requested_layouts::<F>())
    }
    #[cfg(not(feature = "rt-multi-thread"))]
    {
        None
    }
}

// The invoice is the real source-owned Box bound to this SAME task, which
// outlives its Future and every poll/drop. It never escapes as a public pointer.
#[cfg(all(feature = "rt", not(loom), not(tokio_unstable)))]
#[repr(C)]
struct NativeUnitTask<F> {
    future: ManuallyDrop<F>,
    invoice: std::ptr::NonNull<TaskInvoice>,
}
#[cfg(all(feature = "rt", not(loom), not(tokio_unstable)))]
unsafe impl<F: Send> Send for NativeUnitTask<F> {}
#[cfg(all(feature = "rt", not(loom), not(tokio_unstable)))]
struct NativeUnitFaultGuard(std::ptr::NonNull<TaskInvoice>);
#[cfg(all(feature = "rt", not(loom), not(tokio_unstable)))]
impl Drop for NativeUnitFaultGuard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            // SAFETY: the SAME actual invoice remains attached until Task Cell
            // deallocation, after this concrete Future has been destroyed.
            let invoice = unsafe { self.0.as_ref() };
            invoice
                .source_fault
                .store(true, std::sync::atomic::Ordering::Release);
            let _ = invoice.scope.mark_source_fault();
        }
    }
}
#[cfg(all(feature = "rt", not(loom), not(tokio_unstable)))]
impl<F: Future<Output = ()>> Future for NativeUnitTask<F> {
    type Output = ();
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        // SAFETY: this wrapper never moves its pinned ManuallyDrop Future.
        let this = unsafe { self.get_unchecked_mut() };
        let _guard = NativeUnitFaultGuard(this.invoice);
        unsafe { Pin::new_unchecked(&mut *this.future) }.poll(cx)
    }
}
#[cfg(all(feature = "rt", not(loom), not(tokio_unstable)))]
impl<F> Drop for NativeUnitTask<F> {
    fn drop(&mut self) {
        let _guard = NativeUnitFaultGuard(self.invoice);
        // SAFETY: exactly once, before the source frees optional Future Box,
        // Task Cell, invoice, erased Scope and finally its typed charge owner.
        unsafe { ManuallyDrop::drop(&mut self.future) };
    }
}
/// Prepay a fixed unit Future's actual Cell/invoice/threshold Box BEFORE their
/// constructors, then bind to the SAME existing OwnedTasks and scheduler.
/// Refusal returns the SAME unpolled Future. Ready/abort/join are not refunds;
/// actual last task/waker reference controls physical Cell/invoice retirement.
///
/// This API selects the actual stable current/multi-thread source. It does not create
/// or qualify a runtime, seed, IO driver, hooks, scheduler backing, captures or
/// cold pool; the production Source8 factory remains independently closed.
///
/// # Safety
/// The fixed application caller must independently qualify and prepay the SAME
/// selected runtime, complete scheduler/queue/growth/cold/platform source,
/// hooks and complete Future captures under its genuine original BEFORE native
/// use. Equal layouts, a scope or this generic F are no qualification proof.
#[cfg(all(feature = "rt", not(loom), not(tokio_unstable)))]
#[track_caller]
pub unsafe fn spawn_unit_native<F>(
    future: F,
    scope: &ScopeRef,
) -> Result<crate::task::JoinHandle<()>, (Error, F)>
where
    F: Future<Output = ()> + Send + 'static,
{
    let handle = match crate::runtime::Handle::try_current() {
        Ok(handle) => handle,
        Err(_) => return Err((Error::ScopeMismatch, future)),
    };
    let layouts = match &handle.inner {
        crate::runtime::scheduler::Handle::CurrentThread(_) => unit_task_requested_layouts::<F>(),
        #[cfg(feature = "rt-multi-thread")]
        crate::runtime::scheduler::Handle::MultiThread(_) => {
            unit_task_multi_thread_requested_layouts::<F>()
        }
    };
    let actual = [
        layouts.cell,
        layouts.invoice,
        layouts.future_box.unwrap_or(layouts.invoice),
    ];
    let count = if layouts.future_box.is_some() { 3 } else { 2 };
    // SAFETY: this fixed constructor itself chooses its exact pinned operation.
    // Caller-supplied types/layouts/wire labels cannot choose a source family.
    let request = unsafe {
        bytes::native_funding::SourceAllocationRequest::from_source(
            bytes::native_funding::SourceOperation::TokioUnitTask,
            AllocationRequest {
                actual: &actual[..count],
                ipc: IpcCharge::Control,
            },
        )
    };
    let charge = match scope.reserve_source_request(request) {
        Ok(charge) => charge,
        Err(error) => return Err((error, future)),
    };
    let prepaid = TaskPrepayment(Some(TaskInvoice::from_prepaid(scope, charge)));
    let invoice =
        std::ptr::NonNull::from(prepaid.0.as_deref().expect("prepaid actual Task invoice"));
    let future = NativeUnitTask {
        future: ManuallyDrop::new(future),
        invoice,
    };
    let id = crate::runtime::task::Id::next();
    let spawned_at = crate::runtime::task::SpawnLocation::capture();
    match &handle.inner {
        crate::runtime::scheduler::Handle::CurrentThread(scheduler) => {
            if layouts.future_box.is_some() {
                Ok(
                    crate::runtime::scheduler::current_thread::Handle::spawn_native_prepaid(
                        scheduler,
                        Box::pin(future),
                        id,
                        spawned_at,
                        prepaid,
                    ),
                )
            } else {
                Ok(
                    crate::runtime::scheduler::current_thread::Handle::spawn_native_prepaid(
                        scheduler, future, id, spawned_at, prepaid,
                    ),
                )
            }
        }
        #[cfg(feature = "rt-multi-thread")]
        crate::runtime::scheduler::Handle::MultiThread(scheduler) => {
            if layouts.future_box.is_some() {
                Ok(
                    crate::runtime::scheduler::multi_thread::Handle::spawn_native_prepaid(
                        scheduler,
                        Box::pin(future),
                        id,
                        spawned_at,
                        prepaid,
                    ),
                )
            } else {
                Ok(
                    crate::runtime::scheduler::multi_thread::Handle::spawn_native_prepaid(
                        scheduler, future, id, spawned_at, prepaid,
                    ),
                )
            }
        }
    }
}

/// Pure actual ordinary spawn Cell layout for the selected current-thread
/// scheduler and caller-explicit Pin<Box<F>>. It allocates/spawns/adopts nothing,
/// and genericF/layout equality grants no source/runtime/current qualification.
/// Separate caller F backing, hooks, enclosing work, scheduler/base and last
/// physicalfree/payment contracts remain the real fixed source's obligations.
#[cfg(all(feature = "native-current-funding", not(loom)))]
pub fn ordinary_boxed_current_thread_task_cell_layout<F>() -> std::alloc::Layout
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    type Scheduler = std::sync::Arc<crate::runtime::scheduler::current_thread::Handle>;
    #[cfg(all(tokio_unstable, feature = "tracing"))]
    type Actual<F> = crate::util::trace::Instrumented<std::pin::Pin<Box<F>>>;
    #[cfg(not(all(tokio_unstable, feature = "tracing")))]
    type Actual<F> = std::pin::Pin<Box<F>>;
    crate::runtime::task::native_cell_layout::<Actual<F>, Scheduler>()
}

/// Borrowed live SAME pool source observation. Addresses/layouts are descriptive
/// actual backing facts, never payment, Source qualification or a free receipt.
#[cfg(all(feature = "rt", not(loom)))]
#[derive(Clone, Copy, Debug)]
pub struct NativeBlockingPoolObservation {
    /// Actual complete Inner Arc allocation.
    pub inner_address: usize,
    /// Actual complete Inner Arc requested layout.
    pub inner_layout: Layout,
    /// Actual SAME FIFO backing address and requested layout.
    pub fifo: (usize, Layout),
    /// Actual SAME registry backing; None after it moves to shutdown's owner.
    pub registry: Option<(usize, Layout)>,
    /// Actual FIFO length.
    pub queue_len: usize,
    /// Actual fixed FIFO capacity; original caller limits remain independent.
    pub queue_capacity: usize,
    /// Unchanged actual pool configured thread cap.
    pub thread_cap: usize,
    /// Actual current running-worker count, not idle capacity or qualification.
    pub threads: usize,
    /// Actual current idle-worker count.
    pub idle_threads: usize,
}
/// Borrowed actual native worker backing observation, never a join/free receipt.
#[cfg(all(feature = "rt", not(loom)))]
#[derive(Clone, Copy, Debug)]
pub struct NativeBlockingWorkerObservation {
    /// Actual source packet Box allocation and its requested layout.
    pub packet: (usize, Layout),
    /// Primary-source complete platform stack/TCB region.
    pub stack: (usize, usize),
    /// Actual owned alternate-stack VM region.
    pub alternate: (usize, usize),
    /// Callback readiness only; true is NEVER physical retirement evidence.
    pub finished: bool,
}

/// Allocation-free source diagnostic callback. It cannot create a payment,
/// Source/profile/grant, constructor or free receipt. Tests pair these markers
/// with the independent actual allocator/VM oracle and original bank credit.
#[cfg(all(feature = "rt", not(loom)))]
pub type NativeBlockingSourceObserver = unsafe extern "C" fn(u32, usize, usize, usize, usize);
#[cfg(all(feature = "rt", not(loom)))]
static NATIVE_BLOCKING_SOURCE_OBSERVER: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
/// Install an optional allocation-free diagnostic observer.
///
/// # Safety
/// Callback must not allocate, panic, reenter Tokio/payer/IO or change source
/// state. Collector overflow is test failure; installation grants no authority.
#[cfg(all(feature = "rt", not(loom)))]
pub unsafe fn set_native_blocking_source_observer(observer: Option<NativeBlockingSourceObserver>) {
    NATIVE_BLOCKING_SOURCE_OBSERVER.store(
        observer.map_or(0, |f| f as usize),
        std::sync::atomic::Ordering::Release,
    );
}
#[cfg(all(feature = "rt", not(loom)))]
pub(crate) fn observe_native_blocking_source(tag: u32, a: usize, b: usize, c: usize, d: usize) {
    let pointer = NATIVE_BLOCKING_SOURCE_OBSERVER.load(std::sync::atomic::Ordering::Acquire);
    if pointer != 0 {
        let callback: NativeBlockingSourceObserver = unsafe { std::mem::transmute(pointer) };
        unsafe {
            callback(tag, a, b, c, d);
        }
    }
}

/// Pure source quantities for the SAME fixed multi-thread scheduler Launch
/// callback. This constructs no Worker, Task, scope, price or source grant.
#[cfg(all(feature = "rt-multi-thread", not(loom)))]
pub fn native_source_scheduler_task_layouts() -> NativeBlockingTaskLayouts {
    crate::runtime::native_source_scheduler_task_layouts()
}

/// Pure actual default Builder working value and default thread-name closure
/// Arc. This constructs neither Builder, Arc nor String and grants no source.
/// A closed caller must reserve both BEFORE its ordinary Builder constructor.
#[cfg(all(feature = "rt", not(loom)))]
pub fn native_runtime_builder_working_layouts() -> Result<[Layout; 2], Error> {
    crate::runtime::native_builder_working_layouts()
}
