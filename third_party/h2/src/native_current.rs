//! Original-prepaid affine reservation on this actual existing h2 connection.
//! Local stream identity/write observations grant no Ready, account, Source,
//! funding qualification or remote physical retirement receipt.
use std::{
    alloc::{Layout, LayoutError},
    fmt,
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    task::{Context, Poll, Waker},
};
const RESERVED: u8 = 0;
const QUEUED: u8 = 1;
const WRITTEN: u8 = 2;
const CANCELED: u8 = 3;
const FAILED: u8 = 4;
const CONSUMING: u8 = 5;
/// Concrete actual original Host controller owner, including its real Box.
///
/// # Safety
/// The caller must prepay this actual Box and requested controller layouts
/// from the SAME real current before construction/IO. The returned epoch must
/// come from the actual authenticated Host connection, never a worker-epoch
/// cast/constant/peer echo. Persistent queues/tasks/codec backings have separate
/// real original ownership; these layout descriptors do not qualify them.
/// Destroy frees the actual owner Box before any of its genuine loans; unknown
/// destruction/unwind preserves debt. No Source or extra allowance is issued.
pub unsafe trait NativeCurrentStreamOwner: Send + 'static {
    /// Actual independently authenticated application connection epoch.
    fn connection_epoch(&self) -> u64;
    /// Physically free this actual Box before returning its controller loans.
    fn destroy(self: Box<Self>);
}
/// Already-paid controller request. Drop also uses consuming actual destruction.
pub struct NativeCurrentStreamRequest {
    owner: Option<Box<dyn NativeCurrentStreamOwner>>,
    physical_scope: Option<bytes::native_funding::ScopeRef>,
    scope_mismatch: bool,
    raw_response: Option<crate::native_read::NativeRawResponseRequired>,
    connection_base: Option<bytes::native_funding::ConnectionControlScopeRef>,
}
impl NativeCurrentStreamRequest {
    /// # Safety
    /// The caller supplies genuine prior original payment for its concrete Box
    /// and all controller requirements. This constructor creates no money.
    pub unsafe fn from_prepaid_owner(owner: Box<dyn NativeCurrentStreamOwner>) -> Self {
        Self {
            owner: Some(owner),
            physical_scope: None,
            scope_mismatch: false,
            raw_response: None,
            connection_base: None,
        }
    }
    /// Carry the actual existing raw-reader Weak route inline through this
    /// SAME affine reservation. No Extensions map/Box, source or payer is made.
    /// A second attachment refuses the issuing request before construction/IO.
    pub fn attach_raw_response_required(
        mut self,
        required: crate::native_read::NativeRawResponseRequired,
    ) -> Self {
        if self.raw_response.is_some() {
            self.scope_mismatch = true;
        } else {
            self.raw_response = Some(required);
        }
        self
    }
    /// Attach the SAME genuine current allocation scope. This is only a
    /// lifetime link; visibility/identity creates no full-source qualification.
    /// Unknown outer source paths must remain closed at the actual caller.
    pub fn attach_physical_scope(mut self, scope: bytes::native_funding::ScopeRef) -> Self {
        match self.physical_scope.as_ref() {
            Some(old) if !old.is_same_scope(&scope) => self.scope_mismatch = true,
            Some(_) => (),
            None => self.physical_scope = Some(scope),
        }
        self
    }
    /// Attach the independently paid SAME issuing connection's typed base.
    /// Current payload/bytes never use this structural scope. The named source
    /// caller proves actual h2/inherited-IO affinity independently of labels.
    pub fn attach_connection_control_base(
        mut self,
        base: bytes::native_funding::ConnectionControlScopeRef,
    ) -> Self {
        if self
            .connection_base
            .as_ref()
            .map_or(false, |old| !old.is_same_scope(&base))
        {
            self.scope_mismatch = true;
        } else {
            self.connection_base = Some(base);
        }
        self
    }
    pub(crate) fn connection_control_base(
        &self,
    ) -> Option<&bytes::native_funding::ConnectionControlScopeRef> {
        self.connection_base.as_ref()
    }
    /// Opaque same-original scope link, not a price or retirement receipt.
    pub fn physical_scope(&self) -> Option<bytes::native_funding::ScopeRef> {
        self.physical_scope.clone()
    }
    /// Borrow this original request's already-owned same-current scope before
    /// the concrete transport reserve-command constructors; no clone/issuer.
    pub fn physical_scope_ref(&self) -> Option<&bytes::native_funding::ScopeRef> {
        if self.scope_mismatch {
            None
        } else {
            self.physical_scope.as_ref()
        }
    }
    pub(crate) fn scope_valid(&self) -> bool {
        !self.scope_mismatch
    }
    /// Actual private State Arc and intrusive controller Box requested layouts.
    /// Caller Box/stack/future/queue/persistent backing remains independently paid.
    pub fn requested_layouts() -> Result<[Layout; 2], LayoutError> {
        let arc = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<State>())?
            .0
            .pad_to_align();
        Ok([arc, Layout::new::<Slot>()])
    }
    pub(crate) fn epoch(&self) -> u64 {
        self.owner
            .as_ref()
            .expect("live original controller")
            .connection_epoch()
    }
}
impl fmt::Debug for NativeCurrentStreamRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeCurrentStreamRequest")
            .finish_non_exhaustive()
    }
}
impl Drop for NativeCurrentStreamRequest {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.take() {
            owner.destroy();
        }
        drop(self.physical_scope.take());
    }
}
struct State {
    raw_response: Option<crate::native_read::NativeRawResponseRequired>,
    id: u32,
    epoch: u64,
    physical_scope: Option<bytes::native_funding::ScopeRef>,
    phase: AtomicU8,
    witness_taken: AtomicBool,
    writer: Option<Waker>,
    headers_waiter: atomic_waker::AtomicWaker,
    admission_waiter: atomic_waker::AtomicWaker,
}
impl State {
    fn wake_writer(&self) {
        if let Some(task) = &self.writer {
            task.wake_by_ref();
        }
    }
    fn end(&self, phase: u8) {
        self.phase.store(phase, Ordering::Release);
        self.headers_waiter.wake();
        self.admission_waiter.wake();
    }
}
/// Local reservation refusal retains its genuine still-unused request owner.
/// It supplies no peer Ready, cleanup or physical retirement fact.
pub struct NativeCurrentReserveRefused {
    /// Actual issuing connection refusal.
    pub error: crate::Error,
    /// Exact not-installed original controller owner, when known.
    pub unused: Option<NativeCurrentStreamRequest>,
}
impl fmt::Debug for NativeCurrentReserveRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeCurrentReserveRefused")
            .field("error", &self.error)
            .field("known_unused", &self.unused.is_some())
            .finish()
    }
}
/// Non-cloneable stream reservation. Only its actual issuing h2 connection can
/// consume it once; no HTTP stream/HEADERS were created merely by reserving.
pub struct NativeCurrentStreamReservation {
    state: Option<Arc<State>>,
}
impl NativeCurrentStreamReservation {
    pub(crate) fn raw_response_required(
        &self,
    ) -> Option<crate::native_read::NativeRawResponseRequired> {
        self.state
            .as_ref()
            .and_then(|state| state.raw_response.clone())
    }

    /// Actual odd client stream id burned by this existing connection's sender.
    pub fn stream_id(&self) -> u32 {
        self.state.as_ref().expect("live reservation").id
    }
    /// Actual application epoch supplied by the genuine already-paid owner.
    pub fn connection_epoch(&self) -> u64 {
        self.state.as_ref().expect("live reservation").epoch
    }
    /// The exact opaque source scope attached to this issuing reservation.
    /// Cloning the link creates no new scope allocation, currency or authority.
    pub fn physical_scope(&self) -> Option<bytes::native_funding::ScopeRef> {
        self.state
            .as_ref()
            .and_then(|state| state.physical_scope.clone())
    }
    /// Borrow this SAME issuing reservation's original scope without cloning
    /// a source owner before its concrete callee constructor payment.
    pub fn physical_scope_ref(&self) -> Option<&bytes::native_funding::ScopeRef> {
        self.state
            .as_ref()
            .and_then(|state| state.physical_scope.as_ref())
    }
    pub(crate) fn queued(&self) {
        if let Some(state) = self.state.as_ref() {
            let _ = state.phase.compare_exchange(
                CONSUMING,
                QUEUED,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
    }
    /// Take the one local actual-HEADERS-write observation; never peer Ready or
    /// any physical-retirement receipt. Keeping it retains controller ownership.
    pub fn take_headers_dispatched(&mut self) -> Option<NativeCurrentHeadersDispatched> {
        let state = self.state.as_ref()?;
        if state
            .witness_taken
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return None;
        }
        Some(NativeCurrentHeadersDispatched {
            state: Some(Arc::clone(state)),
        })
    }
}
impl fmt::Debug for NativeCurrentStreamReservation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeCurrentStreamReservation")
            .field("stream_id", &self.stream_id())
            .finish_non_exhaustive()
    }
}
impl Drop for NativeCurrentStreamReservation {
    fn drop(&mut self) {
        if let Some(state) = self.state.take() {
            let phase = state.phase.load(Ordering::Acquire);
            if (phase == RESERVED || phase == CONSUMING)
                && state
                    .phase
                    .compare_exchange(phase, CANCELED, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                state.headers_waiter.wake();
                state.admission_waiter.wake();
            }
            let writer = state.writer.clone();
            drop(state);
            if let Some(writer) = writer {
                writer.wake();
            }
        }
    }
}
/// Local ordered writer completion error. It carries no remote cleanup fact.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeCurrentWriteError {
    /// Reservation or actual transport ended.
    Closed,
}
/// One affine observation of this actual writer's full HEADERS/CONTINUATION
/// write+flush. It does not wait for server computation or response headers.
pub struct NativeCurrentHeadersDispatched {
    state: Option<Arc<State>>,
}
impl NativeCurrentHeadersDispatched {
    /// Await this actual writer event without creating any new task/transport.
    pub fn wait(self) -> Self {
        self
    }
}
impl fmt::Debug for NativeCurrentHeadersDispatched {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeCurrentHeadersDispatched")
            .finish_non_exhaustive()
    }
}
impl Future for NativeCurrentHeadersDispatched {
    type Output = Result<(), NativeCurrentWriteError>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let state = match self.state.as_ref() {
            Some(s) => s,
            None => return Poll::Ready(Err(NativeCurrentWriteError::Closed)),
        };
        state.headers_waiter.register(cx.waker());
        match state.phase.load(Ordering::Acquire) {
            WRITTEN => Poll::Ready(Ok(())),
            CANCELED | FAILED => Poll::Ready(Err(NativeCurrentWriteError::Closed)),
            _ => Poll::Pending,
        }
    }
}
impl Drop for NativeCurrentHeadersDispatched {
    fn drop(&mut self) {
        if let Some(state) = self.state.take() {
            drop(state.headers_waiter.take());
            let writer = state.writer.clone();
            drop(state);
            if let Some(writer) = writer {
                writer.wake();
            }
        }
    }
}
pub(crate) struct WriteWatch {
    state: Arc<State>,
    buffered: bool,
    armed: bool,
}
impl fmt::Debug for WriteWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeWriteWatch")
            .field("id", &self.state.id)
            .field("buffered", &self.buffered)
            .finish()
    }
}
impl WriteWatch {
    pub(crate) fn arm(&mut self) {
        self.armed = true;
    }
    pub(crate) fn physical_scope(&self) -> Option<bytes::native_funding::ScopeRef> {
        self.state.physical_scope.clone()
    }
    pub(crate) fn accepts(&self, id: u32) -> bool {
        self.state.id == id
    }
    pub(crate) fn buffered(&mut self) {
        self.buffered = true;
    }
    pub(crate) fn completed(&self) -> bool {
        self.buffered
    }
    pub(crate) fn written(&self) {
        self.state.end(WRITTEN);
        self.state.wake_writer();
    }
}
impl Drop for WriteWatch {
    fn drop(&mut self) {
        if self.armed && self.state.phase.load(Ordering::Acquire) == QUEUED {
            self.state.end(FAILED);
        }
    }
}
pub(crate) struct Slot {
    state: Option<Arc<State>>,
    owner: Option<NativeCurrentStreamRequest>,
    pub(crate) next: Option<Box<Slot>>,
    shell_retired: bool,
}
impl fmt::Debug for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeCurrentSlot").finish_non_exhaustive()
    }
}
impl Slot {
    pub(crate) fn new(
        id: u32,
        owner: NativeCurrentStreamRequest,
        writer: Option<Waker>,
    ) -> (Box<Self>, NativeCurrentStreamReservation) {
        let state = Arc::new(State {
            raw_response: owner.raw_response.clone(),
            id,
            epoch: owner.epoch(),
            physical_scope: owner.physical_scope(),
            phase: AtomicU8::new(RESERVED),
            witness_taken: AtomicBool::new(false),
            writer,
            headers_waiter: atomic_waker::AtomicWaker::new(),
            admission_waiter: atomic_waker::AtomicWaker::new(),
        });
        let reservation = NativeCurrentStreamReservation {
            state: Some(Arc::clone(&state)),
        };
        (
            Box::new(Self {
                state: Some(state),
                owner: Some(owner),
                next: None,
                shell_retired: false,
            }),
            reservation,
        )
    }
    pub(crate) fn consume(&self, reservation: &NativeCurrentStreamReservation) -> Result<u32, ()> {
        let state = self.state.as_ref().ok_or(())?;
        let supplied = reservation.state.as_ref().ok_or(())?;
        if !Arc::ptr_eq(state, supplied) || state.epoch != supplied.epoch {
            return Err(());
        }
        state
            .phase
            .compare_exchange(RESERVED, CONSUMING, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| ())?;
        Ok(state.id)
    }
    pub(crate) fn phase_finished(&self) -> bool {
        matches!(
            self.state.as_ref().map(|s| s.phase.load(Ordering::Acquire)),
            Some(WRITTEN) | Some(CANCELED) | Some(FAILED)
        )
    }
    pub(crate) fn poll_admission(&self, cx: &Context<'_>) -> bool {
        let state = match self.state.as_ref() {
            Some(s) => s,
            None => return true,
        };
        let pending = |phase| phase == QUEUED || phase == CONSUMING;
        if !pending(state.phase.load(Ordering::Acquire)) {
            return true;
        }
        state.admission_waiter.register(cx.waker());
        !pending(state.phase.load(Ordering::Acquire))
    }
    pub(crate) fn write_watch(&self) -> Option<WriteWatch> {
        let state = self.state.as_ref()?;
        if state.phase.load(Ordering::Acquire) == QUEUED {
            Some(WriteWatch {
                state: Arc::clone(state),
                buffered: false,
                armed: false,
            })
        } else {
            None
        }
    }
    pub(crate) fn can_retire(&self) -> bool {
        match self.state.as_ref() {
            Some(s) => self.phase_finished() && Arc::strong_count(s) == 1,
            None => true,
        }
    }
    #[allow(clippy::boxed_local)]
    #[inline(never)]
    fn unbox(value: Box<Self>) -> Self {
        *value
    }
    pub(crate) fn destroy(value: Box<Self>) {
        let mut slot = Self::unbox(value);
        slot.shell_retired = true;
        if let Some(state) = slot.state.take() {
            match Arc::try_unwrap(state) {
                Ok(state) => drop(state),
                Err(state) => {
                    std::mem::forget(state);
                    if let Some(owner) = slot.owner.take() {
                        std::mem::forget(owner);
                    }
                    return;
                }
            }
        }
        drop(slot.owner.take());
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(state) = self.state.as_ref() {
            if state.phase.load(Ordering::Acquire) != WRITTEN {
                state.end(FAILED);
            }
        }
        if !self.shell_retired || std::thread::panicking() {
            if let Some(owner) = self.owner.take() {
                std::mem::forget(owner);
            }
        }
    }
}

/// Actual source-private per-call Stream Cell Box, including its fee/scope
/// links. Only a concrete current can pay it; this is NEVER a structural base
/// family. Referenced headers/frame/body payload have separate original fees.
pub fn native_stream_state_requested_layouts() -> [bytes::native_funding::RequestedLayout; 1] {
    crate::proto::native_stream_state_requested_layouts()
}
/// Match only that exact private current-owned Cell, not generic F/T or Role.
/// Original issuer independently checks genuine current identity and IPC.
pub fn matches_native_stream_state_layouts(
    actual: &[bytes::native_funding::RequestedLayout],
) -> bool {
    let expected = native_stream_state_requested_layouts();
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.role == b.role && a.layout == b.layout)
}

#[cfg(test)]
pub(crate) mod stream_box_probe {
    use std::{
        alloc::Layout,
        sync::{
            Mutex,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
    };
    pub(crate) static SERIAL: Mutex<()> = Mutex::new(());
    pub(crate) static PAYMENTS: AtomicUsize = AtomicUsize::new(0);
    pub(crate) static ALLOCS: AtomicUsize = AtomicUsize::new(0);
    pub(crate) static BEFORE_PAYMENT: AtomicUsize = AtomicUsize::new(0);
    pub(crate) static FREED: AtomicBool = AtomicBool::new(false);
    static SIZE: AtomicUsize = AtomicUsize::new(0);
    static ALIGN: AtomicUsize = AtomicUsize::new(0);
    static POINTER: AtomicUsize = AtomicUsize::new(0);
    pub(crate) fn begin(layout: Layout) {
        PAYMENTS.store(0, Ordering::SeqCst);
        ALLOCS.store(0, Ordering::SeqCst);
        BEFORE_PAYMENT.store(0, Ordering::SeqCst);
        FREED.store(false, Ordering::SeqCst);
        POINTER.store(0, Ordering::SeqCst);
        ALIGN.store(layout.align(), Ordering::SeqCst);
        SIZE.store(layout.size(), Ordering::SeqCst);
    }
    pub(crate) fn end() {
        SIZE.store(0, Ordering::SeqCst);
    }
    pub(crate) fn allocated(pointer: *mut u8, layout: Layout) {
        if SIZE.load(Ordering::SeqCst) == layout.size()
            && ALIGN.load(Ordering::SeqCst) == layout.align()
            && !pointer.is_null()
        {
            ALLOCS.fetch_add(1, Ordering::SeqCst);
            if PAYMENTS.load(Ordering::SeqCst) == 0 {
                BEFORE_PAYMENT.fetch_add(1, Ordering::SeqCst);
            }
            let _ =
                POINTER.compare_exchange(0, pointer as usize, Ordering::SeqCst, Ordering::SeqCst);
        }
    }
    pub(crate) fn deallocated(pointer: *mut u8) {
        if POINTER.load(Ordering::SeqCst) == pointer as usize {
            FREED.store(true, Ordering::SeqCst);
        }
    }
}
