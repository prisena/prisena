//! Same queue, fixed source-owned pointer slot; payload is original-current Box.
use super::{
    future::ResponseFuture,
    message::Message,
    service::Buffer,
    worker::{Handle, HandleState, Worker},
};
use bytes::native_funding::{
    AllocationRequest, Charge, Error, IpcCharge, RequestedLayout, Role, ScopeRef,
};
use std::{alloc::Layout, fmt, marker::PhantomData, mem::ManuallyDrop, ops::Deref, ptr::NonNull};
use std::{
    sync::{Arc, Mutex},
    task::{Context, Poll},
};
use tokio::sync::mpsc::NativeMessagePtr;
use tokio::sync::oneshot;
use tower_service::Service;
struct Cell<Request, Fut> {
    message: Option<Message<Request, Fut>>,
    payment: ManuallyDrop<Option<Charge>>,
    scope: ManuallyDrop<Option<ScopeRef>>,
}
impl<Request, Fut> Cell<Request, Fut> {
    #[allow(clippy::boxed_local)]
    #[inline(never)]
    fn unbox(cell: Box<Self>) -> Self {
        *cell
    }
    unsafe fn destroy(pointer: NonNull<()>) {
        let mut cell = Self::unbox(unsafe { Box::from_raw(pointer.as_ptr().cast::<Self>()) });
        drop(cell.message.take());
        drop(unsafe { ManuallyDrop::take(&mut cell.payment) });
        drop(unsafe { ManuallyDrop::take(&mut cell.scope) });
    }
}
/// There is no inline Request/Future in the queue, retry slot or Worker task.
pub(super) struct NativeQueued<Request, Fut> {
    pointer: Option<NativeMessagePtr>,
    marker: PhantomData<fn(Request) -> Fut>,
}
impl<Request, Fut> fmt::Debug for NativeQueued<Request, Fut> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeQueued").finish()
    }
}
impl<Request, Fut> NativeQueued<Request, Fut> {
    pub(super) fn ordinary(message: Message<Request, Fut>) -> Self
    where
        Request: Send + 'static,
        Fut: Send + 'static,
    {
        let cell = Box::new(Cell {
            message: Some(message),
            payment: ManuallyDrop::new(None),
            scope: ManuallyDrop::new(None),
        });
        Self::from_cell(cell)
    }
    pub(super) fn requested_layouts() -> [RequestedLayout; 1] {
        [RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<Cell<Request, Fut>>(),
        }]
    }
    #[cfg(test)]
    pub(super) fn try_current(
        message: Message<Request, Fut>,
        scope: &ScopeRef,
    ) -> Result<Self, (Error, Message<Request, Fut>)>
    where
        Request: Send + 'static,
        Fut: Send + 'static,
    {
        Self::try_current_with_ipc(message, scope, 0)
    }
    pub(super) fn try_current_with_ipc(
        message: Message<Request, Fut>,
        scope: &ScopeRef,
        ipc_bytes: usize,
    ) -> Result<Self, (Error, Message<Request, Fut>)>
    where
        Request: Send + 'static,
        Fut: Send + 'static,
    {
        let actual = Self::requested_layouts();
        let subshare = [bytes::native_funding::IpcSubshare {
            layout_index: 0,
            bytes: ipc_bytes,
        }];
        let ipc = if ipc_bytes == 0 {
            IpcCharge::Control
        } else {
            IpcCharge::Subshares(&subshare)
        };
        let payment = match scope.reserve_request(AllocationRequest {
            actual: &actual,
            ipc,
        }) {
            Ok(payment) => payment,
            Err(error) => return Err((error, message)),
        };
        let cell = Box::new(Cell {
            message: Some(message),
            payment: ManuallyDrop::new(Some(payment)),
            scope: ManuallyDrop::new(Some(scope.clone())),
        });
        Ok(Self::from_cell(cell))
    }
    fn from_cell(cell: Box<Cell<Request, Fut>>) -> Self
    where
        Request: Send + 'static,
        Fut: Send + 'static,
    {
        let raw = NonNull::from(Box::leak(cell)).cast();
        // SAFETY: this exact complete concrete Box is the sole pointer payload;
        // its destructor unboxes before payment. No T/F body enters base slots.
        let pointer =
            unsafe { NativeMessagePtr::from_source_raw(raw, Cell::<Request, Fut>::destroy) };
        Self {
            pointer: Some(pointer),
            marker: PhantomData,
        }
    }
    pub(super) fn current_scope(&self) -> Option<&ScopeRef> {
        let raw = unsafe {
            self.pointer
                .as_ref()
                .expect("queued pointer")
                .as_source_raw()
        };
        let cell = unsafe { &*raw.as_ptr().cast::<Cell<Request, Fut>>() };
        cell.scope.as_ref()
    }
    pub(super) fn into_pointer(mut self) -> NativeMessagePtr {
        self.pointer.take().expect("queued pointer")
    }
    /// Only called by the SAME private Buffer's receiver. No foreign queue can
    /// supply a pointer with another Message<Request, Fut> concrete type.
    pub(super) unsafe fn from_pointer(pointer: NativeMessagePtr) -> Self {
        Self {
            pointer: Some(pointer),
            marker: PhantomData,
        }
    }
    pub(super) fn into_message(mut self) -> Message<Request, Fut> {
        let raw = unsafe {
            self.pointer
                .take()
                .expect("queued pointer")
                .into_source_raw()
        };
        let mut cell =
            Cell::unbox(unsafe { Box::from_raw(raw.as_ptr().cast::<Cell<Request, Fut>>()) });
        let message = cell.message.take().expect("queued message");
        // Only the actual Cell Box was covered by this fee; original request,
        // reply and returned Future backings retain their independent invoices.
        drop(unsafe { ManuallyDrop::take(&mut cell.payment) });
        drop(unsafe { ManuallyDrop::take(&mut cell.scope) });
        message
    }
}
impl<Request, Fut> Deref for NativeQueued<Request, Fut> {
    type Target = Message<Request, Fut>;
    fn deref(&self) -> &Self::Target {
        let raw = unsafe {
            self.pointer
                .as_ref()
                .expect("queued pointer")
                .as_source_raw()
        };
        unsafe { &*raw.as_ptr().cast::<Cell<Request, Fut>>() }
            .message
            .as_ref()
            .expect("queued message")
    }
}

// Fixed native error owners. The ordinary BoxError API remains separate. A
// native caller must carry this by-value owner through its final fixed consumer;
// implicit Into<BoxError> is deliberately not implemented.
enum NativeErrorValue {
    Boxed(crate::BoxError),
    Shared(super::error::ServiceError),
    Closed,
    Refused(Error),
}
/// Own a concrete error Box outside that Box's value destructor. Its complete
/// by-value container is funded by the caller's actual reply/future envelope;
/// each concrete error's deep heaps keep their independent original invoices.
/// This owner deliberately does not implement std::error::Error: its blanket
/// Box conversion would allocate an unpriced outer owner. Borrow as_error()
/// for diagnostics and keep ownership by value through the fixed native path.
///
/// ```compile_fail
/// fn cannot_erase_native_owner(error: tower::buffer::NativeOwnedError) -> tower::BoxError {
///     error.into()
/// }
/// ```
pub struct NativeOwnedError {
    value: ManuallyDrop<Option<NativeErrorValue>>,
    payment: ManuallyDrop<Option<Charge>>,
    scope: ManuallyDrop<Option<ScopeRef>>,
}
impl NativeOwnedError {
    /// Exact concrete error Box request only, without qualifying E or deep
    /// String/URI/cause/trace heaps. An independent named current-source matcher
    /// must accept this exact factory before its actual Box constructor.
    pub fn boxed_requested_layouts<E>() -> [RequestedLayout; 1] {
        [RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<E>(),
        }]
    }
    /// Spend the SAME current before the actual Box<E>. The caller separately
    /// pays any heaps already owned by E before constructing those heaps.
    pub fn try_box<E>(error: E, scope: &ScopeRef) -> Result<Self, (Error, E)>
    where
        E: std::error::Error + Send + Sync + 'static,
    {
        let actual = Self::boxed_requested_layouts::<E>();
        let payment = match scope.reserve_request(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Control,
        }) {
            Ok(payment) => payment,
            Err(refused) => return Err((refused, error)),
        };
        Ok(Self {
            value: ManuallyDrop::new(Some(NativeErrorValue::Boxed(Box::new(error)))),
            payment: ManuallyDrop::new(Some(payment)),
            scope: ManuallyDrop::new(Some(scope.clone())),
        })
    }
    fn matches_current_scope(&self, scope: &ScopeRef) -> bool {
        match self.value.as_ref().expect("live native error") {
            NativeErrorValue::Boxed(_) => self
                .scope
                .as_ref()
                .is_some_and(|original| original.is_same_scope(scope)),
            NativeErrorValue::Shared(error) => error.native_matches_scope(scope),
            NativeErrorValue::Closed | NativeErrorValue::Refused(_) => true,
        }
    }
    pub(super) fn shared(error: super::error::ServiceError) -> Self {
        Self {
            value: ManuallyDrop::new(Some(NativeErrorValue::Shared(error))),
            payment: ManuallyDrop::new(None),
            scope: ManuallyDrop::new(None),
        }
    }
    /// Static native closed outcome. This by-value enum constructs no heap,
    /// Scope, Charge, original account or retirement/source authority.
    pub fn closed() -> Self {
        Self {
            value: ManuallyDrop::new(Some(NativeErrorValue::Closed)),
            payment: ManuallyDrop::new(None),
            scope: ManuallyDrop::new(None),
        }
    }
    /// Static native funding refusal. It carries only the checked error enum;
    /// it creates no heap, payment, scope, credit or source qualification.
    pub fn refused(error: Error) -> Self {
        Self {
            value: ManuallyDrop::new(Some(NativeErrorValue::Refused(error))),
            payment: ManuallyDrop::new(None),
            scope: ManuallyDrop::new(None),
        }
    }
    #[cfg(test)]
    fn box_address_for_test(&self) -> usize {
        match self.value.as_ref().expect("live native error") {
            NativeErrorValue::Boxed(error) => &**error as *const _ as *const () as usize,
            _ => 0,
        }
    }
}
impl Drop for NativeOwnedError {
    fn drop(&mut self) {
        // This owner is OUTSIDE the error's actual Box. If its destructor
        // panics, ManuallyDrop preserves the whole real payment and scope.
        drop(unsafe { ManuallyDrop::take(&mut self.value) });
        drop(unsafe { ManuallyDrop::take(&mut self.payment) });
        drop(unsafe { ManuallyDrop::take(&mut self.scope) });
    }
}
impl fmt::Debug for NativeOwnedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeOwnedError").finish_non_exhaustive()
    }
}
impl fmt::Display for NativeOwnedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.value.as_ref().expect("live native error") {
            NativeErrorValue::Boxed(error) => fmt::Display::fmt(error, f),
            NativeErrorValue::Shared(error) => fmt::Display::fmt(error, f),
            NativeErrorValue::Closed => f.write_str("native buffer worker closed"),
            NativeErrorValue::Refused(error) => fmt::Display::fmt(error, f),
        }
    }
}
#[derive(Debug)]
struct NativeClosedError;
impl fmt::Display for NativeClosedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("native buffer worker closed")
    }
}
impl std::error::Error for NativeClosedError {}
static NATIVE_CLOSED_ERROR: NativeClosedError = NativeClosedError;
impl NativeOwnedError {
    /// Borrow the original source error/cause without cloning, formatting into
    /// a String, allocating, extracting an owner or changing original payment.
    pub fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
        match self.value.as_ref().expect("live native error") {
            NativeErrorValue::Boxed(error) => &**error,
            NativeErrorValue::Shared(error) => error,
            NativeErrorValue::Closed => &NATIVE_CLOSED_ERROR,
            NativeErrorValue::Refused(error) => error,
        }
    }
}

struct NativeSharedErrorStorage {
    error: ManuallyDrop<NativeOwnedError>,
    payment: ManuallyDrop<Charge>,
    scope: ManuallyDrop<ScopeRef>,
}
impl NativeSharedErrorStorage {
    fn destroy(self) {
        let Self {
            error,
            payment,
            scope,
        } = self;
        drop(ManuallyDrop::into_inner(error));
        drop(ManuallyDrop::into_inner(payment));
        drop(ManuallyDrop::into_inner(scope));
    }
}
#[derive(Debug)]
pub(super) struct NativeSharedError(Option<Arc<NativeSharedErrorStorage>>);
impl NativeSharedError {
    pub(super) fn requested_layouts() -> Result<[RequestedLayout; 1], Error> {
        let layout = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<NativeSharedErrorStorage>())
            .map_err(|_| Error::Capacity)?
            .0
            .pad_to_align();
        Ok([RequestedLayout {
            role: Role::Shared,
            layout,
        }])
    }
    pub(super) fn try_new(
        error: NativeOwnedError,
        scope: &ScopeRef,
    ) -> Result<Self, (Error, NativeOwnedError)> {
        if !error.matches_current_scope(scope) {
            return Err((Error::ScopeMismatch, error));
        }
        let actual = match Self::requested_layouts() {
            Ok(actual) => actual,
            Err(refused) => return Err((refused, error)),
        };
        let payment = match scope.reserve_request(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Control,
        }) {
            Ok(payment) => payment,
            Err(refused) => return Err((refused, error)),
        };
        Ok(Self(Some(Arc::new(NativeSharedErrorStorage {
            error: ManuallyDrop::new(error),
            payment: ManuallyDrop::new(payment),
            scope: ManuallyDrop::new(scope.clone()),
        }))))
    }
    pub(super) fn matches_scope(&self, scope: &ScopeRef) -> bool {
        self.0
            .as_ref()
            .expect("live sticky native error")
            .scope
            .is_same_scope(scope)
    }
    pub(super) fn error(&self) -> &NativeOwnedError {
        &self.0.as_ref().expect("live sticky native error").error
    }
    #[cfg(test)]
    pub(super) fn arc_address_for_test(&self) -> usize {
        let offset = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<NativeSharedErrorStorage>())
            .unwrap()
            .1;
        Arc::as_ptr(self.0.as_ref().unwrap()) as usize - offset
    }
}
impl Clone for NativeSharedError {
    fn clone(&self) -> Self {
        Self(Some(
            self.0.as_ref().expect("live sticky native error").clone(),
        ))
    }
}
impl Drop for NativeSharedError {
    fn drop(&mut self) {
        if let Some(inner) = self.0.take().and_then(Arc::into_inner) {
            // No Weak can escape this private strong-only wrapper. Rust's
            // actual last ArcInner free precedes returning this moved value.
            inner.destroy();
        }
    }
}
impl fmt::Debug for NativeSharedErrorStorage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeSharedErrorStorage")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use bytes::native_funding::{AllocationOwner, AllocationScope};
    use std::alloc::{GlobalAlloc, System};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    pub(in crate::buffer) static WATCH: AtomicUsize = AtomicUsize::new(0);
    pub(in crate::buffer) static FREED: AtomicBool = AtomicBool::new(false);
    pub(in crate::buffer) static ALLOC_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    struct ObservedAllocator;
    unsafe impl GlobalAlloc for ObservedAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let pointer = unsafe { System.alloc(layout) };
            super::native_error_tests::observe_allocation(layout);
            pointer
        }
        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            let error_observation =
                super::native_error_tests::capture_before_system_free(pointer as usize, layout);
            unsafe {
                System.dealloc(pointer, layout);
            }
            super::native_error_tests::pause_after_actual_system_free(pointer as usize);
            if WATCH.load(Ordering::SeqCst) == pointer as usize {
                FREED.store(true, Ordering::SeqCst);
            }
            super::native_error_tests::record_after_system_free(error_observation);
        }
    }
    #[global_allocator]
    static ALLOCATOR: ObservedAllocator = ObservedAllocator;
    struct Receipt;
    unsafe impl AllocationOwner for Receipt {
        fn destroy(self: Box<Self>) {
            #[allow(clippy::boxed_local)]
            #[inline(never)]
            fn unbox(value: Box<Receipt>) -> Receipt {
                *value
            }
            let _actual = unbox(self);
            assert!(
                FREED.load(Ordering::SeqCst),
                "actual Message Box must physically free before source credit"
            );
        }
    }
    struct Scope(bool);
    unsafe impl AllocationScope for Scope {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
            Err(Error::ScopeMismatch)
        }
        fn reserve_request(self: Arc<Self>, _: AllocationRequest<'_>) -> Result<Charge, Error> {
            if self.0 {
                Err(Error::Refused)
            } else {
                Ok(unsafe { Charge::from_prepaid_owner(Box::new(Receipt)) })
            }
        }
    }
    struct Request(Arc<AtomicUsize>);
    impl Drop for Request {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    #[test]
    fn actual_pointer_queue_drop_frees_message_box_before_its_original_receipt() {
        let _serial = ALLOC_GATE.lock().unwrap();
        let drops = Arc::new(AtomicUsize::new(0));
        let (tx, _rx) = tokio::sync::oneshot::channel::<
            Result<
                std::future::Ready<Result<usize, std::io::Error>>,
                super::super::error::ServiceError,
            >,
        >();
        let message = Message {
            request: Request(drops.clone()),
            tx,
            span: tracing::Span::none(),
        };
        let scope = unsafe { ScopeRef::from_prepaid_scope(Arc::new(Scope(false))) };
        let queued = NativeQueued::try_current(message, &scope)
            .unwrap_or_else(|_| panic!("fixture payment"));
        let pointer = queued.into_pointer();
        WATCH.store(
            unsafe { pointer.as_source_raw() }.as_ptr() as usize,
            Ordering::SeqCst,
        );
        FREED.store(false, Ordering::SeqCst);
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        drop(pointer); // REAL Tokio source pointer consuming callback
        assert!(FREED.load(Ordering::SeqCst));
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        WATCH.store(0, Ordering::SeqCst);
    }
    #[test]
    fn refused_message_box_returns_same_request_without_constructing_its_box() {
        let drops = Arc::new(AtomicUsize::new(0));
        let (tx, _rx) = tokio::sync::oneshot::channel::<
            Result<
                std::future::Ready<Result<usize, std::io::Error>>,
                super::super::error::ServiceError,
            >,
        >();
        let message = Message {
            request: Request(drops.clone()),
            tx,
            span: tracing::Span::none(),
        };
        let scope = unsafe { ScopeRef::from_prepaid_scope(Arc::new(Scope(true))) };
        // Other test threads may allocate; this assertion uses the original
        // request ownership rather than claiming a global no-allocation window.
        let refused = NativeQueued::try_current(message, &scope);
        let (error, message) = match refused {
            Err(refused) => refused,
            Ok(_) => panic!("must refuse"),
        };
        assert_eq!(error, Error::Refused);
        assert!(Arc::ptr_eq(&message.request.0, &drops));
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        drop(message);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
    }
}

// The receiver/service pair is created only by Buffer::pair. This private
// delegate preserves that concrete Request/T::Future witness across the SAME
// erased queue; no public arbitrary pointer cast or financial authority exists.
pub(super) fn decode_same_private_queue<T, Request>(
    pointer: NativeMessagePtr,
    _service: &T,
) -> NativeQueued<Request, T::Future>
where
    T: Service<Request>,
{
    unsafe { NativeQueued::from_pointer(pointer) }
}

#[cfg(feature = "native-current-funding")]
impl<Req, F> Buffer<Req, F>
where
    Req: Send + 'static,
    F: Send + 'static,
{
    #[cfg(test)]
    pub(super) fn shared_connection_base_for_test(
        &self,
    ) -> Result<
        Option<bytes::native_funding::ConnectionControlScopeRef>,
        bytes::native_funding::Error,
    > {
        self.handle.connection_base()
    }
    /// Nongeneric actual Handle root/control layout from its source owner.
    pub fn native_handle_requested_layouts()
    -> Result<[bytes::native_funding::RequestedLayout; 2], bytes::native_funding::Error> {
        Handle::requested_layouts()
    }
    /// Install shared metadata in the SAME Handle Arc. All old ordinary Buffer
    /// clones observe it and route their pointer sends through checked growth.
    /// This does not qualify the generic service, driver or error payloads.
    ///
    /// # Safety
    /// Named source proves genuine same origin/affine base and exact pinned
    /// native Handle platform/artifact cohort before any native-owned access.
    pub unsafe fn install_shared_connection_base(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<Option<super::NativeBufferHandleRetirement>, bytes::native_funding::Error> {
        unsafe { self.handle.install_connection_base(base) }
    }
    /// Describe this exact source-owned actual Message Cell allocation only;
    /// generic parameters, equality and amounts grant no source/base authority.
    pub fn native_message_requested_layouts() -> [bytes::native_funding::RequestedLayout; 1] {
        NativeQueued::<Req, F>::requested_layouts()
    }
    /// Exact actual reply oneshot Cell/Arc for Result<F, ServiceError>. It
    /// describes only this source's actual F; no generic base eligibility,
    /// payer, Scope, account or source qualification is created.
    pub fn native_reply_requested_layouts() -> Result<[RequestedLayout; 1], Error> {
        Ok([RequestedLayout {
            role: Role::Shared,
            layout: oneshot::native_channel_layout::<Result<F, super::error::ServiceError>>()?,
        }])
    }
    /// Rebuild the SAME selected private reply cell, not Layout<F> or a queue
    /// length. Caller still proves concrete named current/source eligibility.
    pub fn matches_native_reply_layouts(actual: &[RequestedLayout]) -> bool {
        Self::native_reply_requested_layouts().is_ok_and(|expected| {
            actual.len() == expected.len()
                && actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.role == b.role && a.layout == b.layout)
        })
    }

    /// Exact source family reconstruction for independently selected callers.
    pub fn matches_native_message_layouts(
        actual: &[bytes::native_funding::RequestedLayout],
    ) -> bool {
        let expected = Self::native_message_requested_layouts();
        actual.len() == 1
            && actual[0].role == expected[0].role
            && actual[0].layout == expected[0].layout
    }
    /// Exact concrete source factory only; generic request/future types do not
    /// choose base eligibility. The Tonic selected factory proves that binding.
    ///
    /// # Safety
    /// Caller proves same actual ordinary-origin Buffer/receiver/driver, typed
    /// source admission and genuine affine structural base before native use.
    pub unsafe fn try_adopt_connection_base(
        &mut self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), bytes::native_funding::Error> {
        if self
            .native_base
            .as_ref()
            .map_or(false, |old| !old.is_same_scope(base))
        {
            return Err(bytes::native_funding::Error::ScopeMismatch);
        }
        unsafe {
            self.tx.try_adopt_connection_base(base)?;
        }
        self.native_base = Some(base.clone());
        Ok(())
    }
    /// Clone without constructing an unpaid real reusable acquisition Future.
    pub fn try_clone_connection_base(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<Self, bytes::native_funding::Error> {
        if self
            .native_base
            .as_ref()
            .map_or(true, |old| !old.is_same_scope(base))
        {
            return Err(bytes::native_funding::Error::ScopeMismatch);
        }
        Ok(Self {
            tx: self.tx.try_clone_connection_base(base)?,
            handle: self.handle.clone(),
            marker: std::marker::PhantomData,
            native_base: Some(base.clone()),
        })
    }
    /// Partial actual-factory clone from the same ordinary Buffer. This helper
    /// pays the new pointer acquire Future before construction; it does not
    /// qualify the parent/driver/Handle/errors or authorize full installer Ready.
    ///
    /// # Safety
    /// Caller proves genuine captured same source origin, affine typed base,
    /// ordinary origin and separately enforces the full source-family gates.
    pub unsafe fn try_clone_adopting_connection_base(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<Self, bytes::native_funding::Error> {
        if self
            .native_base
            .as_ref()
            .map_or(false, |old| !old.is_same_scope(base))
        {
            return Err(bytes::native_funding::Error::ScopeMismatch);
        }
        Ok(Self {
            tx: unsafe { self.tx.try_clone_adopting_connection_base(base)? },
            handle: self.handle.clone(),
            marker: std::marker::PhantomData,
            native_base: Some(base.clone()),
        })
    }
    /// Reserve on the SAME channel/permit count, with checked native refusal.
    pub fn poll_ready_native(
        &mut self,
        cx: &mut Context<'_>,
        _current: &bytes::native_funding::ScopeRef,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Poll<Result<(), bytes::native_funding::Error>> {
        let shared = self.handle.connection_base();
        let known = match shared {
            Ok(shared) => shared.or_else(|| self.native_base.clone()),
            Err(error) => return Poll::Ready(Err(error)),
        };
        if known.as_ref().map_or(true, |old| !old.is_same_scope(base)) {
            return Poll::Ready(Err(bytes::native_funding::Error::ScopeMismatch));
        }
        if let Err(error) = unsafe { self.tx.try_adopt_connection_base(base) } {
            return Poll::Ready(Err(error));
        }
        self.native_base = Some(base.clone());
        self.tx
            .poll_reserve(cx)
            .map_err(|_| bytes::native_funding::Error::UnknownOwnership)
    }
    /// Reserve the SAME permit/channel and preserve a genuine native sticky
    /// cause by value when its Scope is this SAME actual current. Ordinary or
    /// foreign-original sticky causes cannot be relabelled, cloned or boxed.
    /// This adds no loan, error heap, queue, task or source qualification.
    pub fn poll_ready_native_owned(
        &mut self,
        cx: &mut Context<'_>,
        current: &ScopeRef,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Poll<Result<(), NativeOwnedError>> {
        match self.poll_ready_native(cx, current, base) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(())) => Poll::Ready(Ok(())),
            Poll::Ready(Err(Error::UnknownOwnership)) => {
                Poll::Ready(Err(self.handle.native_error_on_closed(current)))
            }
            Poll::Ready(Err(error)) => Poll::Ready(Err(NativeOwnedError::refused(error))),
        }
    }
    /// Message<Box> and real reply oneshot are prepaid by this SAME current.
    /// Persistent queue growth uses only the separately installed typed base.
    pub fn call_native(
        &mut self,
        request: Req,
        current: &bytes::native_funding::ScopeRef,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<ResponseFuture<F>, (bytes::native_funding::Error, Req)> {
        self.call_native_with_ipc(request, current, base, 0)
    }
    /// The concrete source caller supplies the actual inline IPC subshare of
    /// this Message Cell. Heap request/header/body backings retain own invoices.
    /// A numeric subshare cannot select a structural base or source authority.
    pub fn call_native_with_ipc(
        &mut self,
        request: Req,
        current: &bytes::native_funding::ScopeRef,
        base: &bytes::native_funding::ConnectionControlScopeRef,
        ipc_subshare: usize,
    ) -> Result<ResponseFuture<F>, (bytes::native_funding::Error, Req)> {
        self.enqueue_native_with_ipc(request, current, base, ipc_subshare)
            .map(ResponseFuture::new)
    }
    /// Native typed error path over the SAME existing queue and reply Cell.
    /// Its concrete F and the returned by-value owner's complete container must
    /// have independently paid exact source layouts before native construction.
    /// F must return NativeOwnedError by value when this future is polled.
    pub fn call_native_owned_with_ipc(
        &mut self,
        request: Req,
        current: &bytes::native_funding::ScopeRef,
        base: &bytes::native_funding::ConnectionControlScopeRef,
        ipc_subshare: usize,
    ) -> Result<super::future::NativeResponseFuture<F>, (bytes::native_funding::Error, Req)> {
        self.enqueue_native_with_ipc(request, current, base, ipc_subshare)
            .map(super::future::NativeResponseFuture::new)
    }
    /// Await only the SAME reply stage and transfer its concrete F by value.
    /// The fixed native consumer then polls F and handles its actual typed
    /// reply/cause without routing a native sticky owner through BoxError.
    pub fn call_native_reply_owned_with_ipc(
        &mut self,
        request: Req,
        current: &ScopeRef,
        base: &bytes::native_funding::ConnectionControlScopeRef,
        ipc_subshare: usize,
    ) -> Result<super::future::NativeReplyFuture<F>, (Error, Req)> {
        self.enqueue_native_with_ipc(request, current, base, ipc_subshare)
            .map(super::future::NativeReplyFuture::new)
    }
    fn enqueue_native_with_ipc(
        &mut self,
        request: Req,
        current: &bytes::native_funding::ScopeRef,
        base: &bytes::native_funding::ConnectionControlScopeRef,
        ipc_subshare: usize,
    ) -> Result<super::message::Rx<F>, (bytes::native_funding::Error, Req)> {
        use bytes::native_funding::{Error, IpcCharge};
        if self
            .native_base
            .as_ref()
            .map_or(true, |old| !old.is_same_scope(base))
        {
            return Err((Error::ScopeMismatch, request));
        }
        let (tx, rx) = match oneshot::channel_native(current, IpcCharge::Control) {
            Ok(pair) => pair,
            Err(error) => return Err((error, request)),
        };
        let message = Message {
            request,
            span: tracing::Span::current(),
            tx,
        };
        let queued = match NativeQueued::try_current_with_ipc(message, current, ipc_subshare) {
            Ok(queued) => queued,
            Err((error, message)) => return Err((error, message.request)),
        };
        match self
            .tx
            .send_item_connection_control(queued.into_pointer(), base)
        {
            Ok(()) => Ok(rx),
            Err((error, pointer)) => {
                let message =
                    unsafe { NativeQueued::<Req, F>::from_pointer(pointer) }.into_message();
                Err((error, message.request))
            }
        }
    }
}

#[cfg(feature = "native-current-funding")]
impl<T, Request> Worker<T, Request>
where
    T: Service<Request>,
    T::Error: Into<crate::BoxError>,
{
    /// Source-private background receiver half of the SAME queue. This does not
    /// admit the generic T/F task; selected Tonic must separately fund/adopt its
    /// exact named concrete driver and actual outer task allocation.
    ///
    /// # Safety
    /// Same qualified concrete ordinary-origin source and affine typed base.
    pub unsafe fn try_adopt_pointer_receiver(
        &mut self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), bytes::native_funding::Error> {
        self.rx.try_adopt_connection_base(base)
    }
}

impl Handle {
    /// # Safety
    /// The named concrete source proves original ordinary origin, exact pinned
    /// Darwin source/artifact and genuine same-connection base before native use.
    pub(super) unsafe fn install_connection_base(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<Option<NativeBufferHandleRetirement>, bytes::native_funding::Error> {
        use bytes::native_funding::{AllocationRequest, Error, IpcCharge};
        {
            let mut state = self.inner.lock().map_err(|_| Error::UnknownOwnership)?;
            if let Some(old) = state.base.as_ref() {
                return if old.is_same_scope(base) {
                    Ok(None)
                } else {
                    Err(Error::ScopeMismatch)
                };
            }
            if state.attempted || state.error.is_some() {
                return Err(Error::ScopeMismatch);
            }
            state.attempted = true;
        }
        let actual = Self::requested_layouts()?;
        let source = unsafe { base.as_source_scope() };
        let payment = source.reserve_request(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Control,
        })?;
        {
            let mut state = self.inner.lock().map_err(|_| Error::UnknownOwnership)?;
            state.base = Some(base.clone());
            *state.payment = Some(payment);
        }
        Ok(Some(NativeBufferHandleRetirement {
            inner: Some(self.inner.clone()),
            faulted: false,
        }))
    }
}

/// Actual SAME Handle Arc outside keeper, retained by the connection factory.
/// Arc and native Mutex physical destruction precede the original base credit.
#[cfg(feature = "native-current-funding")]
pub struct NativeBufferHandleRetirement {
    inner: Option<Arc<Mutex<HandleState>>>,
    faulted: bool,
}
#[cfg(feature = "native-current-funding")]
impl NativeBufferHandleRetirement {
    /// Reference counts alone never grant retirement; consuming try_unwrap
    /// physically frees the real Arc shell before dropping its platform Mutex.
    pub fn try_retire(&mut self) -> Result<bool, bytes::native_funding::Error> {
        if self.faulted {
            return Err(bytes::native_funding::Error::UnknownOwnership);
        }
        let inner = match self.inner.take() {
            Some(inner) => inner,
            None => return Ok(true),
        };
        match Arc::try_unwrap(inner) {
            Err(inner) => {
                self.inner = Some(inner);
                Ok(false)
            }
            Ok(mut mutex) => {
                self.faulted = true; // unknown/unwind cannot later become an empty success
                let state = mutex
                    .get_mut()
                    .map_err(|_| bytes::native_funding::Error::UnknownOwnership)?;
                let mut payment = std::mem::ManuallyDrop::new(unsafe {
                    std::mem::ManuallyDrop::take(&mut state.payment)
                });
                drop(mutex); // REAL native mutex/backing and all enclosed fields
                drop(unsafe { std::mem::ManuallyDrop::take(&mut payment) });
                self.faulted = false;
                Ok(true)
            }
        }
    }
}
#[cfg(feature = "native-current-funding")]
impl Drop for NativeBufferHandleRetirement {
    fn drop(&mut self) {
        if !matches!(self.try_retire(), Ok(true)) {
            std::mem::forget(self.inner.take());
        }
    }
}

#[cfg(all(
    test,
    feature = "native-current-funding",
    target_os = "macos",
    target_pointer_width = "64"
))]
mod native_handle_tests {
    use super::*;
    use bytes::native_funding::{
        AllocationOwner, AllocationRequest, AllocationScope, Charge, ConnectionControlScopeRef,
        Error, RequestedLayout, ScopeRef,
    };
    use std::{
        alloc::Layout,
        future::{Ready, ready},
        sync::atomic::Ordering,
    };
    struct Service;
    impl tower_service::Service<()> for Service {
        type Response = ();
        type Error = std::io::Error;
        type Future = Ready<Result<(), std::io::Error>>;
        fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
            Poll::Ready(Ok(()))
        }
        fn call(&mut self, _: ()) -> Self::Future {
            ready(Ok(()))
        }
    }
    struct Scope;
    struct Receipt;
    unsafe impl AllocationOwner for Receipt {
        fn destroy(self: Box<Self>) {
            #[allow(clippy::boxed_local)]
            #[inline(never)]
            fn unbox(value: Box<Receipt>) -> Receipt {
                *value
            }
            let _receipt = unbox(self);
            assert!(
                super::super::native::tests::FREED.load(Ordering::SeqCst),
                "actual shared Handle Arc must free before structural credit"
            );
        }
    }
    unsafe impl AllocationScope for Scope {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
            Err(Error::ScopeMismatch)
        }
        fn reserve_request(self: Arc<Self>, _: AllocationRequest<'_>) -> Result<Charge, Error> {
            Ok(unsafe { Charge::from_prepaid_owner(Box::new(Receipt)) })
        }
    }
    #[test]
    fn old_buffer_clones_observe_same_shared_base_and_actual_handle_free_precedes_credit() {
        let _serial = super::super::native::tests::ALLOC_GATE.lock().unwrap();
        let (buffer, worker) = super::super::Buffer::pair(Service, 2);
        let old = buffer.clone();
        let base = unsafe {
            ConnectionControlScopeRef::from_prepaid_scope(ScopeRef::from_prepaid_scope(Arc::new(
                Scope,
            )))
        };
        let mut keeper = unsafe { buffer.install_shared_connection_base(&base) }
            .unwrap()
            .unwrap();
        assert!(
            old.shared_connection_base_for_test()
                .unwrap()
                .unwrap()
                .is_same_scope(&base)
        );
        assert!(
            unsafe { buffer.install_shared_connection_base(&base) }
                .unwrap()
                .is_none(),
            "no second keeper or issuer"
        );
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Mutex<HandleState>>())
            .unwrap();
        super::super::native::tests::WATCH.store(
            worker.native_handle_address_for_test() - offset,
            Ordering::SeqCst,
        );
        super::super::native::tests::FREED.store(false, Ordering::SeqCst);
        assert!(!keeper.try_retire().unwrap());
        drop(buffer);
        drop(old);
        assert!(
            !keeper.try_retire().unwrap(),
            "actual Worker still owns same Handle"
        );
        drop(worker);
        assert!(keeper.try_retire().unwrap());
        assert!(super::super::native::tests::FREED.load(Ordering::SeqCst));
        super::super::native::tests::WATCH.store(0, Ordering::SeqCst);
    }
}

impl<Req, F> Buffer<Req, F>
where
    Req: Send + 'static,
    F: Send + 'static,
{
    pub(super) fn adopt_before_regular_ready(
        &mut self,
    ) -> Result<(), bytes::native_funding::Error> {
        if let Some(base) = self
            .handle
            .connection_base()?
            .or_else(|| self.native_base.clone())
        {
            // Only the unsafe named source installation/clone entries above can
            // create this state; ordinary clones carry that SAME proven scope.
            unsafe {
                self.tx.try_adopt_connection_base(&base)?;
            }
            self.native_base = Some(base);
        }
        Ok(())
    }
}
impl fmt::Debug for NativeBufferHandleRetirement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeBufferHandleRetirement")
            .field("faulted", &self.faulted)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod native_error_tests {
    use super::*;
    use bytes::native_funding::{AllocationOwner, AllocationScope};
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use tokio::sync::mpsc;
    static BOX_ADDRESS: AtomicUsize = AtomicUsize::new(0);
    static ARC_ADDRESS: AtomicUsize = AtomicUsize::new(0);
    static BOX_FREED: AtomicBool = AtomicBool::new(false);
    static ARC_FREED: AtomicBool = AtomicBool::new(false);
    static EXPECT_SIZE: AtomicUsize = AtomicUsize::new(0);
    static EXPECT_ALIGN: AtomicUsize = AtomicUsize::new(0);
    static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
    static PREPAID: AtomicBool = AtomicBool::new(false);
    static UNPAID: AtomicBool = AtomicBool::new(false);
    std::thread_local! { static ALLOCATION_PHASE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    std::thread_local! { static READ_ALLOCATIONS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) }; }

    pub(super) fn observe_allocation(layout: Layout) {
        let _ = READ_ALLOCATIONS.try_with(|count| {
            if let Some(actual) = count.get() {
                count.set(Some(actual + 1));
            }
        });
        let _ = ALLOCATION_PHASE.try_with(|phase| {
            if phase.get()
                && layout.size() == EXPECT_SIZE.load(Ordering::SeqCst)
                && layout.align() == EXPECT_ALIGN.load(Ordering::SeqCst)
            {
                ALLOCATIONS.fetch_add(1, Ordering::SeqCst);
                if !PREPAID.load(Ordering::SeqCst) {
                    UNPAID.store(true, Ordering::SeqCst);
                }
            }
        });
    }
    static FREE_GENERATION: AtomicUsize = AtomicUsize::new(0);
    static PAUSE_FREE_POINTER: AtomicUsize = AtomicUsize::new(0);
    static OLD_PHYSICAL_FREE: AtomicBool = AtomicBool::new(false);
    static RELEASE_OLD_FREE: AtomicBool = AtomicBool::new(false);
    pub(super) struct FreeObservation {
        generation: usize,
        boxed: bool,
        shared: bool,
        queued: bool,
    }
    pub(super) fn capture_before_system_free(address: usize, layout: Layout) -> FreeObservation {
        let generation = FREE_GENERATION.load(Ordering::Acquire);
        let active = generation != 0 && generation.is_multiple_of(2) && address != 0;
        let mut observation = FreeObservation {
            generation,
            boxed: active
                && BOX_ADDRESS.load(Ordering::Acquire) == address
                && layout == Layout::new::<ActualError>(),
            shared: active
                && ARC_ADDRESS.load(Ordering::Acquire) == address
                && NativeSharedError::requested_layouts()
                    .is_ok_and(|actual| actual[0].layout == layout),
            queued: active
                && PRODUCER_QUEUE_ADDRESS.load(Ordering::Acquire) == address
                && NativeQueued::<u8, ProducerFuture>::requested_layouts()[0].layout == layout,
        };
        if FREE_GENERATION.load(Ordering::Acquire) != generation {
            observation.boxed = false;
            observation.shared = false;
            observation.queued = false;
        }
        observation
    }
    pub(super) fn record_after_system_free(observation: FreeObservation) {
        if observation.generation == 0
            || !observation.generation.is_multiple_of(2)
            || FREE_GENERATION.load(Ordering::Acquire) != observation.generation
        {
            return;
        }
        if observation.boxed {
            BOX_FREED.store(true, Ordering::Release);
        }
        if observation.shared {
            ARC_FREED.store(true, Ordering::Release);
        }
        if observation.queued {
            PRODUCER_QUEUE_FREED.store(true, Ordering::Release);
        }
    }
    pub(super) fn pause_after_actual_system_free(address: usize) {
        if PAUSE_FREE_POINTER
            .compare_exchange(address, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            OLD_PHYSICAL_FREE.store(true, Ordering::Release);
            while !RELEASE_OLD_FREE.load(Ordering::Acquire) {
                std::thread::yield_now();
            }
        }
    }
    fn watch_constructor(layout: Layout) {
        EXPECT_SIZE.store(layout.size(), Ordering::SeqCst);
        EXPECT_ALIGN.store(layout.align(), Ordering::SeqCst);
        ALLOCATIONS.store(0, Ordering::SeqCst);
        PREPAID.store(false, Ordering::SeqCst);
        UNPAID.store(false, Ordering::SeqCst);
        ALLOCATION_PHASE.with(|phase| phase.set(true));
    }
    fn constructor_finished(expected: usize) {
        ALLOCATION_PHASE.with(|phase| phase.set(false));
        assert_eq!(
            ALLOCATIONS.load(Ordering::SeqCst),
            expected,
            "actual selected source allocation count"
        );
        assert!(
            !UNPAID.load(Ordering::SeqCst),
            "real selected System allocation cannot precede same-original reserve"
        );
    }
    struct Receipt {
        shared: bool,
        credits: Arc<std::sync::atomic::AtomicUsize>,
    }
    unsafe impl AllocationOwner for Receipt {
        fn destroy(self: Box<Self>) {
            #[inline(never)]
            #[allow(clippy::boxed_local)]
            fn unbox(value: Box<Receipt>) -> Receipt {
                *value
            }
            let actual = unbox(self);
            assert!(
                BOX_FREED.load(Ordering::SeqCst),
                "actual concrete error outer Box must System.free before original credit"
            );
            if actual.shared {
                assert!(
                    ARC_FREED.load(Ordering::SeqCst),
                    "actual sticky Arc shell must System.free before original credit"
                );
            }
            actual.credits.fetch_add(1, Ordering::SeqCst);
        }
    }
    struct Scope {
        refuse: Option<bool>,
        credits: Arc<std::sync::atomic::AtomicUsize>,
    }
    unsafe impl AllocationScope for Scope {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
            Err(Error::ScopeMismatch)
        }
        fn reserve_request(
            self: Arc<Self>,
            request: AllocationRequest<'_>,
        ) -> Result<Charge, Error> {
            ALLOCATION_PHASE.with(|phase| phase.set(false));
            let boxed = NativeOwnedError::boxed_requested_layouts::<ActualError>();
            let shared = super::super::error::ServiceError::native_shared_requested_layouts()?;
            let same = |expected: &[RequestedLayout]| {
                request.actual.len() == expected.len()
                    && request
                        .actual
                        .iter()
                        .zip(expected)
                        .all(|(a, b)| a.role == b.role && a.layout == b.layout)
            };
            let shared = if same(&boxed) {
                false
            } else if same(&shared) {
                true
            } else {
                return Err(Error::ScopeMismatch);
            };
            if request.ipc != IpcCharge::Control {
                return Err(Error::InvalidRequest);
            }
            if self.refuse == Some(shared) {
                return Err(Error::Refused);
            }
            let fee = unsafe {
                Charge::from_prepaid_owner(Box::new(Receipt {
                    shared,
                    credits: self.credits.clone(),
                }))
            };
            PREPAID.store(true, Ordering::SeqCst);
            ALLOCATION_PHASE.with(|phase| phase.set(true));
            Ok(fee)
        }
    }
    #[derive(Debug)]
    struct ActualError {
        tag: usize,
        drops: Arc<AtomicUsize>,
    }
    impl fmt::Display for ActualError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("actual fixed test error")
        }
    }
    impl std::error::Error for ActualError {}
    impl Drop for ActualError {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn scope(refuse: Option<bool>, credits: &Arc<AtomicUsize>) -> ScopeRef {
        unsafe {
            ScopeRef::from_prepaid_scope(Arc::new(Scope {
                refuse,
                credits: credits.clone(),
            }))
        }
    }
    fn reset_free_observers() {
        FREE_GENERATION.fetch_add(1, Ordering::AcqRel);
        BOX_ADDRESS.store(0, Ordering::SeqCst);
        ARC_ADDRESS.store(0, Ordering::SeqCst);
        BOX_FREED.store(false, Ordering::SeqCst);
        ARC_FREED.store(false, Ordering::SeqCst);
        PRODUCER_QUEUE_ADDRESS.store(0, Ordering::Release);
        PRODUCER_QUEUE_FREED.store(false, Ordering::Release);
        FREE_GENERATION.fetch_add(1, Ordering::Release);
    }
    #[test]
    fn native_error_actual_box_and_sticky_arc_pay_before_ctor_and_free_before_credit_after_last_reply_alias()
     {
        let _serial = super::tests::ALLOC_GATE.lock().unwrap();
        reset_free_observers();
        let credits = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let original_scope = scope(None, &credits);
        let (tx, rx) = oneshot::channel::<
            Result<
                std::future::Ready<Result<(), NativeOwnedError>>,
                super::super::error::ServiceError,
            >,
        >();
        let mut response = super::super::future::NativeResponseFuture::new(rx);
        watch_constructor(NativeOwnedError::boxed_requested_layouts::<ActualError>()[0].layout);
        let error = NativeOwnedError::try_box(
            ActualError {
                tag: 41,
                drops: drops.clone(),
            },
            &original_scope,
        )
        .unwrap_or_else(|_| panic!("genuine fixed error payment"));
        constructor_finished(1);
        BOX_ADDRESS.store(error.box_address_for_test(), Ordering::SeqCst);
        struct FixedText {
            bytes: [u8; 128],
            len: usize,
        }
        impl fmt::Write for FixedText {
            fn write_str(&mut self, value: &str) -> fmt::Result {
                let end = self.len.checked_add(value.len()).ok_or(fmt::Error)?;
                let target = self.bytes.get_mut(self.len..end).ok_or(fmt::Error)?;
                target.copy_from_slice(value.as_bytes());
                self.len = end;
                Ok(())
            }
        }
        let mut diagnostic = FixedText {
            bytes: [0; 128],
            len: 0,
        };
        READ_ALLOCATIONS.with(|count| count.set(Some(0)));
        fmt::write(&mut diagnostic, format_args!("{}", &error)).unwrap();
        let borrowed = error.as_error().downcast_ref::<ActualError>().unwrap();
        assert_eq!(borrowed.tag, 41);
        assert!(Arc::ptr_eq(&borrowed.drops, &drops));
        assert_eq!(READ_ALLOCATIONS.with(|count| count.take()), Some(0));
        assert_eq!(
            &diagnostic.bytes[..diagnostic.len],
            b"actual fixed test error"
        );
        assert_eq!(credits.load(Ordering::SeqCst), 0);
        assert!(!BOX_FREED.load(Ordering::SeqCst));
        watch_constructor(
            super::super::error::ServiceError::native_shared_requested_layouts().unwrap()[0].layout,
        );
        let error = super::super::error::ServiceError::try_new_current(error, &original_scope)
            .unwrap_or_else(|_| panic!("genuine sticky payment"));
        constructor_finished(1);
        ARC_ADDRESS.store(error.native_arc_address_for_test(), Ordering::SeqCst);
        let late = error.clone();
        tx.send(Err(error)).unwrap();
        let mut context = Context::from_waker(std::task::Waker::noop());
        let result = Pin::new(&mut response).poll(&mut context);
        let Poll::Ready(Err(error)) = result else {
            panic!("actual typed reply carries same native error by value")
        };
        drop(response);
        drop(error);
        assert_eq!(credits.load(Ordering::SeqCst), 0);
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        assert!(!BOX_FREED.load(Ordering::SeqCst));
        assert!(!ARC_FREED.load(Ordering::SeqCst));
        drop(late);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        assert_eq!(credits.load(Ordering::SeqCst), 2);
        assert!(BOX_FREED.load(Ordering::SeqCst));
        assert!(ARC_FREED.load(Ordering::SeqCst));
        reset_free_observers();
    }
    #[test]
    fn native_error_refusal_returns_exact_input_and_sticky_refusal_keeps_paid_box_without_arc() {
        let _serial = super::tests::ALLOC_GATE.lock().unwrap();
        reset_free_observers();
        let credits = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let refuse = scope(Some(false), &credits);
        watch_constructor(NativeOwnedError::boxed_requested_layouts::<ActualError>()[0].layout);
        let (failure, error) = NativeOwnedError::try_box(
            ActualError {
                tag: 73,
                drops: drops.clone(),
            },
            &refuse,
        )
        .unwrap_err();
        constructor_finished(0);
        assert_eq!(failure, Error::Refused);
        assert_eq!(error.tag, 73);
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        let paid = scope(Some(true), &credits);
        let foreign = scope(None, &credits);
        let error =
            NativeOwnedError::try_box(error, &paid).unwrap_or_else(|_| panic!("paid original"));
        ALLOCATION_PHASE.with(|phase| phase.set(false));
        BOX_ADDRESS.store(error.box_address_for_test(), Ordering::SeqCst);
        watch_constructor(
            super::super::error::ServiceError::native_shared_requested_layouts().unwrap()[0].layout,
        );
        let original_box = error.box_address_for_test();
        let (failure, error) =
            super::super::error::ServiceError::try_new_current(error, &foreign).unwrap_err();
        constructor_finished(0);
        assert_eq!(failure, Error::ScopeMismatch);
        assert_eq!(error.box_address_for_test(), original_box);
        assert_eq!(credits.load(Ordering::SeqCst), 0);
        watch_constructor(
            super::super::error::ServiceError::native_shared_requested_layouts().unwrap()[0].layout,
        );
        let (failure, error) =
            super::super::error::ServiceError::try_new_current(error, &paid).unwrap_err();
        constructor_finished(0);
        assert_eq!(failure, Error::Refused);
        assert_eq!(credits.load(Ordering::SeqCst), 0);
        assert!(!BOX_FREED.load(Ordering::SeqCst));
        assert!(!ARC_FREED.load(Ordering::SeqCst));
        drop(error);
        assert_eq!(credits.load(Ordering::SeqCst), 1);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        reset_free_observers();
    }
    #[test]
    fn native_error_typed_reply_closed_and_ordinary_sticky_refuse_without_native_box_conversion() {
        let (tx, rx) = oneshot::channel::<
            Result<
                std::future::Ready<Result<(), NativeOwnedError>>,
                super::super::error::ServiceError,
            >,
        >();
        drop(tx);
        let mut response = super::super::future::NativeResponseFuture::new(rx);
        let mut context = Context::from_waker(std::task::Waker::noop());
        assert!(matches!(
            Pin::new(&mut response).poll(&mut context),
            Poll::Ready(Err(_))
        ));
        let (tx, rx) = oneshot::channel::<
            Result<
                std::future::Ready<Result<(), NativeOwnedError>>,
                super::super::error::ServiceError,
            >,
        >();
        let ordinary = super::super::error::ServiceError::new(Box::new(std::io::Error::from(
            std::io::ErrorKind::NotConnected,
        )));
        tx.send(Err(ordinary)).unwrap();
        let mut response = super::super::future::NativeResponseFuture::new(rx);
        assert!(matches!(
            Pin::new(&mut response).poll(&mut context),
            Poll::Ready(Err(_))
        ));
    }
    type ProducerFuture = std::future::Ready<Result<usize, std::io::Error>>;
    static PRODUCER_QUEUE_ADDRESS: AtomicUsize = AtomicUsize::new(0);
    static PRODUCER_QUEUE_FREED: AtomicBool = AtomicBool::new(false);
    struct QueueReceipt(Arc<AtomicUsize>);
    unsafe impl AllocationOwner for QueueReceipt {
        fn destroy(self: Box<Self>) {
            #[inline(never)]
            #[allow(clippy::boxed_local)]
            fn unbox(value: Box<QueueReceipt>) -> QueueReceipt {
                *value
            }
            let value = unbox(self);
            assert!(
                PRODUCER_QUEUE_FREED.load(Ordering::SeqCst),
                "actual current message Cell must System.free before original credit"
            );
            value.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    struct ProducerScope {
        credits: Arc<AtomicUsize>,
        refuse_shared: bool,
    }
    unsafe impl AllocationScope for ProducerScope {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
            Err(Error::ScopeMismatch)
        }
        fn reserve_request(
            self: Arc<Self>,
            request: AllocationRequest<'_>,
        ) -> Result<Charge, Error> {
            ALLOCATION_PHASE.with(|phase| phase.set(false));
            let same = |expected: &[RequestedLayout]| {
                request.actual.len() == expected.len()
                    && request
                        .actual
                        .iter()
                        .zip(expected)
                        .all(|(a, b)| a.role == b.role && a.layout == b.layout)
            };
            if request.ipc != IpcCharge::Control {
                return Err(Error::InvalidRequest);
            }
            if same(&NativeQueued::<u8, ProducerFuture>::requested_layouts()) {
                return Ok(unsafe {
                    Charge::from_prepaid_owner(Box::new(QueueReceipt(self.credits.clone())))
                });
            }
            let shared = if same(&NativeOwnedError::boxed_requested_layouts::<ActualError>()) {
                false
            } else if same(&super::super::error::ServiceError::native_shared_requested_layouts()?) {
                true
            } else {
                return Err(Error::ScopeMismatch);
            };
            if shared && self.refuse_shared {
                return Err(Error::Refused);
            }
            let fee = unsafe {
                Charge::from_prepaid_owner(Box::new(Receipt {
                    shared,
                    credits: self.credits.clone(),
                }))
            };
            PREPAID.store(true, Ordering::SeqCst);
            ALLOCATION_PHASE.with(|phase| phase.set(true));
            Ok(fee)
        }
    }
    struct Producer {
        native_ready: Arc<AtomicUsize>,
        ordinary_ready: Arc<AtomicUsize>,
        calls: Arc<AtomicUsize>,
        drops: Arc<AtomicUsize>,
        foreign: Option<ScopeRef>,
        ordinary_failure: bool,
    }
    impl tower_service::Service<u8> for Producer {
        type Response = usize;
        type Error = std::io::Error;
        type Future = ProducerFuture;
        fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
            self.ordinary_ready.fetch_add(1, Ordering::SeqCst);
            if self.ordinary_failure {
                Poll::Ready(Err(std::io::Error::from(std::io::ErrorKind::NotConnected)))
            } else {
                Poll::Ready(Ok(()))
            }
        }
        fn call(&mut self, _: u8) -> Self::Future {
            self.calls.fetch_add(1, Ordering::SeqCst);
            std::future::ready(Ok(7))
        }
    }
    fn source_native_readiness(
        service: &mut Producer,
        request: &u8,
        _: &mut Context<'_>,
        current: &ScopeRef,
    ) -> Poll<Result<(), NativeOwnedError>> {
        assert_eq!(
            *request, 9,
            "real callback borrows the actual queued request"
        );
        service.native_ready.fetch_add(1, Ordering::SeqCst);
        let original = service.foreign.as_ref().unwrap_or(current);
        watch_constructor(NativeOwnedError::boxed_requested_layouts::<ActualError>()[0].layout);
        let error = NativeOwnedError::try_box(
            ActualError {
                tag: usize::from(*request),
                drops: service.drops.clone(),
            },
            original,
        )
        .unwrap_or_else(|_| panic!("actual original fixed error prepay"));
        constructor_finished(1);
        BOX_ADDRESS.store(error.box_address_for_test(), Ordering::SeqCst);
        Poll::Ready(Err(error))
    }
    fn producer_fixture(
        service: Producer,
        install: bool,
    ) -> (mpsc::Sender<NativeMessagePtr>, Handle, Worker<Producer, u8>) {
        // The existing FIFO/reply fixture controls are born and first-used in
        // ordinary phase. This component test does not qualify their Host base.
        let (tx, mut rx) = mpsc::channel(4);
        let (reply, _) =
            oneshot::channel::<Result<ProducerFuture, super::super::error::ServiceError>>();
        tx.try_send(
            NativeQueued::ordinary(Message {
                request: 0,
                span: tracing::Span::none(),
                tx: reply,
            })
            .into_pointer(),
        )
        .unwrap();
        drop(rx.try_recv().unwrap());
        let (handle, mut worker) = Worker::new(service, rx);
        if install {
            worker
                .install_native_readiness(source_native_readiness)
                .unwrap();
        }
        (tx, handle, worker)
    }
    fn producer_scope(credits: &Arc<AtomicUsize>, refuse_shared: bool) -> ScopeRef {
        unsafe {
            ScopeRef::from_prepaid_scope(Arc::new(ProducerScope {
                credits: credits.clone(),
                refuse_shared,
            }))
        }
    }
    fn send_native(
        tx: &mpsc::Sender<NativeMessagePtr>,
        scope: &ScopeRef,
    ) -> super::super::future::NativeReplyFuture<ProducerFuture> {
        let (reply, rx) =
            oneshot::channel::<Result<ProducerFuture, super::super::error::ServiceError>>();
        let queued = NativeQueued::try_current(
            Message {
                request: 9,
                span: tracing::Span::none(),
                tx: reply,
            },
            scope,
        )
        .unwrap_or_else(|_| panic!("actual current message prepay"));
        let pointer = queued.into_pointer();
        PRODUCER_QUEUE_ADDRESS.store(
            unsafe { pointer.as_source_raw() }.as_ptr() as usize,
            Ordering::SeqCst,
        );
        PRODUCER_QUEUE_FREED.store(false, Ordering::SeqCst);
        tx.try_send(pointer).unwrap();
        super::super::future::NativeReplyFuture::new(rx)
    }
    fn send_ordinary(
        tx: &mpsc::Sender<NativeMessagePtr>,
    ) -> super::super::future::ResponseFuture<ProducerFuture> {
        let (reply, rx) =
            oneshot::channel::<Result<ProducerFuture, super::super::error::ServiceError>>();
        tx.try_send(
            NativeQueued::ordinary(Message {
                request: 1,
                span: tracing::Span::none(),
                tx: reply,
            })
            .into_pointer(),
        )
        .unwrap();
        super::super::future::ResponseFuture::new(rx)
    }
    #[test]
    fn actual_worker_native_source_error_sticky_typed_reply_and_mixed_ordinary_closed_keep_last_physical_owner()
     {
        let _serial = super::tests::ALLOC_GATE.lock().unwrap();
        reset_free_observers();
        let credits = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let native_ready = Arc::new(AtomicUsize::new(0));
        let ordinary_ready = Arc::new(AtomicUsize::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let service = Producer {
            native_ready: native_ready.clone(),
            ordinary_ready: ordinary_ready.clone(),
            calls: calls.clone(),
            drops: drops.clone(),
            foreign: None,
            ordinary_failure: false,
        };
        let (tx, handle, mut worker) = producer_fixture(service, true);
        let scope = producer_scope(&credits, false);
        let mut native = send_native(&tx, &scope);
        let mut ordinary = send_ordinary(&tx);
        let mut cx = Context::from_waker(std::task::Waker::noop());
        assert!(Pin::new(&mut worker).poll(&mut cx).is_ready());
        assert_eq!(native_ready.load(Ordering::SeqCst), 1);
        assert_eq!(ordinary_ready.load(Ordering::SeqCst), 0);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let Poll::Ready(Err(error)) = Pin::new(&mut native).poll(&mut cx) else {
            panic!("actual native reply preserves by-value sticky cause")
        };
        let NativeErrorValue::Shared(shared) = error.value.as_ref().unwrap() else {
            panic!("actual same original sticky alias")
        };
        ARC_ADDRESS.store(shared.native_arc_address_for_test(), Ordering::SeqCst);
        assert_eq!(
            error
                .as_error()
                .source()
                .unwrap()
                .downcast_ref::<ActualError>()
                .unwrap()
                .tag,
            9
        );
        assert_eq!(
            credits.load(Ordering::SeqCst),
            1,
            "only actual message Cell has physically retired"
        );
        let foreign = producer_scope(&credits, false);
        READ_ALLOCATIONS.with(|count| count.set(Some(0)));
        let native_closed = handle.native_error_on_closed(&scope);
        assert_eq!(
            native_closed
                .as_error()
                .source()
                .unwrap()
                .downcast_ref::<ActualError>()
                .unwrap()
                .tag,
            9,
            "same actual current retains original paid source diagnostic on closed handle"
        );
        let rejected = handle.native_error_on_closed(&foreign);
        assert_eq!(
            rejected.as_error().downcast_ref::<Error>(),
            Some(&Error::ScopeMismatch),
            "foreign current never receives another original's native sticky owner"
        );
        drop((native_closed, rejected));
        let Poll::Ready(Err(closed)) = Pin::new(&mut ordinary).poll(&mut cx) else {
            panic!("ordinary cannot receive a native funded error alias")
        };
        assert!(
            closed
                .downcast_ref::<super::super::error::Closed>()
                .is_some()
        );
        let closed_handle = handle.get_error_on_closed();
        assert!(
            closed_handle
                .downcast_ref::<super::super::error::Closed>()
                .is_some()
        );
        assert_eq!(
            READ_ALLOCATIONS.with(|count| count.take()),
            Some(0),
            "mixed ordinary closed outcome creates no Box<ServiceError> allocation"
        );
        drop(worker);
        drop(native);
        drop(error);
        assert_eq!(credits.load(Ordering::SeqCst), 1);
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        drop(handle);
        assert_eq!(credits.load(Ordering::SeqCst), 3);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        assert!(BOX_FREED.load(Ordering::SeqCst));
        assert!(ARC_FREED.load(Ordering::SeqCst));
        reset_free_observers();
        PRODUCER_QUEUE_ADDRESS.store(0, Ordering::SeqCst);
    }
    #[test]
    fn actual_worker_unconfigured_refused_or_foreign_native_original_never_falls_back_and_ordinary_work_continues()
     {
        let _serial = super::tests::ALLOC_GATE.lock().unwrap();
        for mode in [0, 1, 2] {
            reset_free_observers();
            let credits = Arc::new(AtomicUsize::new(0));
            let drops = Arc::new(AtomicUsize::new(0));
            let native_ready = Arc::new(AtomicUsize::new(0));
            let ordinary_ready = Arc::new(AtomicUsize::new(0));
            let calls = Arc::new(AtomicUsize::new(0));
            let foreign = if mode == 2 {
                Some(producer_scope(&credits, false))
            } else {
                None
            };
            let service = Producer {
                native_ready: native_ready.clone(),
                ordinary_ready: ordinary_ready.clone(),
                calls: calls.clone(),
                drops: drops.clone(),
                foreign,
                ordinary_failure: false,
            };
            let (tx, handle, mut worker) = producer_fixture(service, mode != 0);
            let scope = producer_scope(&credits, mode == 1);
            let mut native = send_native(&tx, &scope);
            let mut ordinary = send_ordinary(&tx);
            let mut cx = Context::from_waker(std::task::Waker::noop());
            assert!(Pin::new(&mut worker).poll(&mut cx).is_pending());
            assert_eq!(native_ready.load(Ordering::SeqCst), usize::from(mode != 0));
            assert_eq!(ordinary_ready.load(Ordering::SeqCst), 1);
            assert_eq!(calls.load(Ordering::SeqCst), 1);
            assert!(matches!(
                Pin::new(&mut native).poll(&mut cx),
                Poll::Ready(Err(_))
            ));
            assert!(matches!(
                Pin::new(&mut ordinary).poll(&mut cx),
                Poll::Ready(Ok(7))
            ));
            assert_eq!(
                credits.load(Ordering::SeqCst),
                if mode == 0 { 1 } else { 2 }
            );
            assert_eq!(drops.load(Ordering::SeqCst), usize::from(mode != 0));
            assert!(!ARC_FREED.load(Ordering::SeqCst));
            drop((native, ordinary, worker, handle, tx));
            reset_free_observers();
            PRODUCER_QUEUE_ADDRESS.store(0, Ordering::SeqCst);
        }
    }
    #[test]
    fn actual_worker_ordinary_sticky_error_retains_original_generic_diagnostic_semantics() {
        let native_ready = Arc::new(AtomicUsize::new(0));
        let ordinary_ready = Arc::new(AtomicUsize::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let service = Producer {
            native_ready: native_ready.clone(),
            ordinary_ready: ordinary_ready.clone(),
            calls: calls.clone(),
            drops: Arc::new(AtomicUsize::new(0)),
            foreign: None,
            ordinary_failure: true,
        };
        let (tx, handle, mut worker) = producer_fixture(service, true);
        let mut ordinary = send_ordinary(&tx);
        let mut cx = Context::from_waker(std::task::Waker::noop());
        assert!(Pin::new(&mut worker).poll(&mut cx).is_ready());
        let Poll::Ready(Err(error)) = Pin::new(&mut ordinary).poll(&mut cx) else {
            panic!("ordinary sticky error remains generic source diagnostic")
        };
        let service = error
            .downcast_ref::<super::super::error::ServiceError>()
            .unwrap();
        assert!(!service.is_native());
        assert_eq!(
            std::error::Error::source(service)
                .unwrap()
                .downcast_ref::<std::io::Error>()
                .unwrap()
                .kind(),
            std::io::ErrorKind::NotConnected
        );
        assert!(
            handle
                .get_error_on_closed()
                .downcast_ref::<super::super::error::ServiceError>()
                .is_some()
        );
        assert_eq!(native_ready.load(Ordering::SeqCst), 0);
        assert_eq!(ordinary_ready.load(Ordering::SeqCst), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
    struct DelayedScope {
        old: bool,
        debits: Arc<AtomicUsize>,
        credits: Arc<AtomicUsize>,
    }
    struct DelayedReceipt {
        old: bool,
        credits: Arc<AtomicUsize>,
        _different_allocator_class: [usize; 3],
    }
    unsafe impl AllocationOwner for DelayedReceipt {
        fn destroy(self: Box<Self>) {
            #[inline(never)]
            #[allow(clippy::boxed_local)]
            fn unbox(value: Box<DelayedReceipt>) -> DelayedReceipt {
                *value
            }
            let value = unbox(self);
            if value.old {
                assert!(
                    OLD_PHYSICAL_FREE.load(Ordering::Acquire),
                    "real old System.free precedes old original credit"
                );
            } else {
                assert!(
                    BOX_FREED.load(Ordering::Acquire),
                    "actual new source Box must System.free before its original credit"
                );
            }
            value.credits.fetch_add(1, Ordering::AcqRel);
        }
    }
    unsafe impl AllocationScope for DelayedScope {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
            Err(Error::ScopeMismatch)
        }
        fn reserve_request(
            self: Arc<Self>,
            request: AllocationRequest<'_>,
        ) -> Result<Charge, Error> {
            let expected = NativeOwnedError::boxed_requested_layouts::<ActualError>();
            if request.ipc != IpcCharge::Control
                || request.actual.len() != expected.len()
                || !request
                    .actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.role == b.role && a.layout == b.layout)
            {
                return Err(Error::ScopeMismatch);
            }
            self.debits.fetch_add(1, Ordering::AcqRel);
            Ok(unsafe {
                Charge::from_prepaid_owner(Box::new(DelayedReceipt {
                    old: self.old,
                    credits: self.credits.clone(),
                    _different_allocator_class: [0; 3],
                }))
            })
        }
    }
    struct ReleaseOld(Option<std::thread::JoinHandle<()>>);
    impl Drop for ReleaseOld {
        fn drop(&mut self) {
            RELEASE_OLD_FREE.store(true, Ordering::Release);
            if let Some(thread) = self.0.take() {
                let _ = thread.join();
            }
        }
    }
    #[test]
    fn actual_delayed_old_system_free_callback_and_address_reuse_cannot_credit_new_watch_generation()
     {
        let _serial = super::tests::ALLOC_GATE.lock().unwrap();
        reset_free_observers();
        ALLOCATION_PHASE.with(|phase| phase.set(false));
        OLD_PHYSICAL_FREE.store(false, Ordering::Release);
        RELEASE_OLD_FREE.store(false, Ordering::Release);
        let old_debits = Arc::new(AtomicUsize::new(0));
        let old_credits = Arc::new(AtomicUsize::new(0));
        let new_debits = Arc::new(AtomicUsize::new(0));
        let new_credits = Arc::new(AtomicUsize::new(0));
        let drops = Arc::new(AtomicUsize::new(0));
        let old_scope = unsafe {
            ScopeRef::from_prepaid_scope(Arc::new(DelayedScope {
                old: true,
                debits: old_debits.clone(),
                credits: old_credits.clone(),
            }))
        };
        let new_scope = unsafe {
            ScopeRef::from_prepaid_scope(Arc::new(DelayedScope {
                old: false,
                debits: new_debits.clone(),
                credits: new_credits.clone(),
            }))
        };
        let old = NativeOwnedError::try_box(
            ActualError {
                tag: 1,
                drops: drops.clone(),
            },
            &old_scope,
        )
        .unwrap_or_else(|_| panic!("old actual source constructor"));
        let address = old.box_address_for_test();
        BOX_ADDRESS.store(address, Ordering::Release);
        PAUSE_FREE_POINTER.store(address, Ordering::Release);
        let mut release = ReleaseOld(Some(std::thread::spawn(move || drop(old))));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !OLD_PHYSICAL_FREE.load(Ordering::Acquire) {
            assert!(
                std::time::Instant::now() < until,
                "actual System.free scheduling barrier timeout"
            );
            std::thread::yield_now();
        }
        assert_eq!(old_debits.load(Ordering::Acquire), 1);
        assert_eq!(old_credits.load(Ordering::Acquire), 0);
        reset_free_observers();
        // Real selected System allocator, real source constructors and actual
        // pointer reuse. Other candidates remain owned; no allocator/address
        // simulation or manual credit event is introduced.
        let mut other = Vec::new();
        let mut reused = None;
        for tag in 2..4098 {
            let candidate = NativeOwnedError::try_box(
                ActualError {
                    tag,
                    drops: drops.clone(),
                },
                &new_scope,
            )
            .unwrap_or_else(|_| panic!("new actual source constructor"));
            if candidate.box_address_for_test() == address {
                reused = Some(candidate);
                break;
            }
            other.push(candidate);
        }
        let new = reused.expect("bounded actual System allocator address reuse");
        BOX_ADDRESS.store(address, Ordering::Release);
        BOX_FREED.store(false, Ordering::Release);
        RELEASE_OLD_FREE.store(true, Ordering::Release);
        release.0.take().unwrap().join().unwrap();
        assert_eq!(old_credits.load(Ordering::Acquire), 1);
        assert!(
            !BOX_FREED.load(Ordering::Acquire),
            "delayed actual old free cannot mark a still-live reused source allocation freed"
        );
        assert_eq!(new_credits.load(Ordering::Acquire), 0);
        drop(new);
        assert!(BOX_FREED.load(Ordering::Acquire));
        assert_eq!(new_credits.load(Ordering::Acquire), 1);
        drop(other);
        assert_eq!(
            new_credits.load(Ordering::Acquire),
            new_debits.load(Ordering::Acquire)
        );
        reset_free_observers();
    }
}
