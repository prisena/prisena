//! Actual source-free current custody and existing descriptor-lane binding.
//! Qualified static profiles remain closed. A descriptor, Ready or a plain
//! response Vec cannot create original funding or prove physical retirement.
mod api;
use super::{WorkerConnection, WorkerConnectionError as E};
pub use api::{
    NativeRetainedCurrentFunding, NativeRetainedCurrentLoan, NativeRetainedCurrentProfile,
    NativeRetainedCurrentRequest, NativeRetainedCurrentScopeKeeper,
    NativeRetainedCurrentSourceScope,
};
use prisena_format_plugin_contract::retained_current::{FRAME_BYTES, Frame, Kind};
use sha2::Digest;
use std::os::unix::net::UnixDatagram;
use std::{
    alloc::Layout,
    mem::ManuallyDrop,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
};
type Result<T> = std::result::Result<T, E>;
const REGISTERED: u8 = 0;
const POSSIBLY_SENT: u8 = 1;
const READY: u8 = 2;
const REJECTED: u8 = 3;
const PAYLOAD: u8 = 4;
const QUARANTINED: u8 = 5;
const NO_PREPARE: u8 = 6;
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
fn arc_layout<T>() -> Result<Layout> {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(l, _)| l.pad_to_align())
        .map_err(|_| E::CapacityExceeded)
}
fn sum_layout(a: Layout, b: Layout) -> Result<Layout> {
    Layout::from_size_align(
        a.size().checked_add(b.size()).ok_or(E::CapacityExceeded)?,
        a.align().max(b.align()),
    )
    .map_err(|_| E::CapacityExceeded)
}

/// Every actual visible allocation has a separate genuine original debit,
/// including this concrete fee node. Unknown Drop never runs a loan destructor
/// from inside a still allocated Box; only consuming release unboxes first.
struct Fee<L: NativeRetainedCurrentLoan> {
    next: Option<Box<Fee<L>>>,
    loan: Option<ManuallyDrop<L>>,
}
impl<L: NativeRetainedCurrentLoan> Drop for Fee<L> {
    fn drop(&mut self) {
        if let Some(n) = self.next.take() {
            std::mem::forget(n);
        }
    }
}
#[derive(Default)]
struct Fees<L: NativeRetainedCurrentLoan> {
    head: Option<Box<Fee<L>>>,
}
impl<L: NativeRetainedCurrentLoan> Fees<L> {
    fn reserve<F: NativeRetainedCurrentFunding<Loan = L>>(
        &mut self,
        current: &F,
        layout: Layout,
        ipc: usize,
    ) -> Result<()> {
        let paid = current.reserve_host(sum_layout(layout, Layout::new::<Fee<L>>())?, ipc)?;
        self.head = Some(Box::new(Fee {
            next: self.head.take(),
            loan: Some(ManuallyDrop::new(paid)),
        }));
        Ok(())
    }
    fn release(mut self) {
        while let Some(node) = self.head.take() {
            let mut node = unbox(node);
            self.head = node.next.take();
            let loan = node.loan.take().map(ManuallyDrop::into_inner);
            drop(node);
            drop(loan);
        }
    }
}
impl<L: NativeRetainedCurrentLoan> Drop for Fees<L> {
    fn drop(&mut self) {
        if let Some(n) = self.head.take() {
            std::mem::forget(n);
        }
    }
}

struct LocalDebt<L: NativeRetainedCurrentLoan> {
    fees: std::sync::atomic::AtomicPtr<Fee<L>>,
    returned: AtomicBool,
}
impl<L: NativeRetainedCurrentLoan> LocalDebt<L> {
    fn new() -> Self {
        Self {
            fees: std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
            returned: AtomicBool::new(false),
        }
    }
    fn accept(&self, mut fees: Fees<L>) {
        let pointer = fees
            .head
            .take()
            .map(Box::into_raw)
            .unwrap_or(std::ptr::null_mut());
        if self
            .fees
            .compare_exchange(
                std::ptr::null_mut(),
                pointer,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_err()
        {
            return;
        }
        self.returned.store(true, Ordering::Release);
    }
}
impl<L: NativeRetainedCurrentLoan> Drop for LocalDebt<L> {
    fn drop(&mut self) { /* unknown physical scope retains the exact raw owning fee chain */
    }
}
/// Non-clone same-current physical callback token for the selected Host codec /
/// transport wrapper. Ordinary Drop, EOF, Ready and RPC completion do nothing.
/// The selected source must first physically destroy ALL covered values/aliases
/// and its own owning shell, then consume this token. No public safe receipt.
pub struct NativeRetainedCurrentHostScope<L: NativeRetainedCurrentLoan> {
    state: Arc<State>,
    debt: Arc<LocalDebt<L>>,
}
impl<L: NativeRetainedCurrentLoan> NativeRetainedCurrentHostScope<L> {
    /// # Safety
    /// Caller is the source-qualified concrete native wrapper AFTER actual value,
    /// backing and owning-shell destruction for this exact request; no alias may
    /// remain. A callback return or a descriptor/amount cannot establish this.
    pub unsafe fn physically_retired(self) {
        self.state.host_physical.store(true, Ordering::Release);
        drop(self.debt);
    }
}
/// Only this module owns the Arc. Neither a raw pointer nor Weak can escape.
/// All fields and the fixed full expected frame precede construction payment.
pub(super) struct State {
    connection: std::sync::Weak<super::ConnectionInner>,
    expected: std::sync::OnceLock<[u8; FRAME_BYTES]>,
    current_nonce: [u8; 32],
    sequence: u64,
    published: AtomicBool,
    phase: AtomicU8,
    values: AtomicBool,
    control: AtomicBool,
    host_physical: AtomicBool,
    fault: AtomicBool,
}
impl State {
    fn expected(&self) -> Result<&[u8; FRAME_BYTES]> {
        self.expected.get().ok_or(E::FailedPrecondition)
    }
    fn retire_unpublished_worker(&self) {
        if self
            .phase
            .compare_exchange(REGISTERED, NO_PREPARE, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            // No descriptor Prepare was sent, so no Worker imported this loan.
            self.values.store(true, Ordering::Release);
            self.control.store(true, Ordering::Release);
            if !self.published.load(Ordering::Acquire) {
                self.host_physical.store(true, Ordering::Release);
            }
        }
    }
    fn observe(&self, bytes: &[u8; FRAME_BYTES]) -> Result<()> {
        let actual = Frame::decode(bytes, 0).map_err(|_| E::ProtocolFailure)?;
        let expected = Frame::decode(self.expected()?, 0).map_err(|_| E::ProtocolFailure)?;
        if !actual.same_current(&expected) {
            return Err(E::PermissionDenied);
        }
        match actual.kind {
            Kind::Ready => {
                self.phase
                    .compare_exchange(POSSIBLY_SENT, READY, Ordering::AcqRel, Ordering::Acquire)
                    .map_err(|_| E::ProtocolFailure)?;
            }
            Kind::Rejected => {
                self.phase
                    .compare_exchange(POSSIBLY_SENT, REJECTED, Ordering::AcqRel, Ordering::Acquire)
                    .map_err(|_| E::ProtocolFailure)?;
            }
            Kind::ValuesRetired => {
                if !matches!(
                    self.phase.load(Ordering::Acquire),
                    READY | REJECTED | PAYLOAD
                ) || self.values.swap(true, Ordering::AcqRel)
                {
                    return Err(E::ProtocolFailure);
                }
            }
            Kind::ControlRetired => {
                if !self.values.load(Ordering::Acquire) || self.control.swap(true, Ordering::AcqRel)
                {
                    return Err(E::ProtocolFailure);
                }
            }
            Kind::Prepare => return Err(E::ProtocolFailure),
        }
        Ok(())
    }
}
pub(super) trait Pending: Send {
    fn advance_physical(&mut self);
    fn install_scope_keeper(
        &mut self,
        keeper: Box<dyn NativeRetainedCurrentScopeKeeper>,
    ) -> std::result::Result<(), (E, Box<dyn NativeRetainedCurrentScopeKeeper>)>;
    fn poison_original(&self);
    fn nonce(&self) -> Result<[u8; 32]>;
    fn state(&self) -> &State;
    fn reverse(&self, frame: &[u8; FRAME_BYTES]) -> Result<()>;
    fn can_finish(&self) -> bool;
    fn reaped(&self);
    fn next_mut(&mut self) -> &mut Option<Box<dyn Pending>>;
    fn next(&self) -> Option<&dyn Pending>;
    fn finish(self: Box<Self>) -> Result<()>;
    fn cancel_unpublished(self: Box<Self>) -> std::result::Result<(), (E, Box<dyn Pending>)>;
}
struct Node<L: NativeRetainedCurrentLoan> {
    next: Option<Box<dyn Pending>>,
    state: Option<Arc<State>>,
    local: Option<Arc<LocalDebt<L>>>,
    host: Option<ManuallyDrop<L>>,
    worker: Option<ManuallyDrop<L>>,
    source_keeper: Option<Box<dyn NativeRetainedCurrentScopeKeeper>>,
}
impl<L: NativeRetainedCurrentLoan> Drop for Node<L> {
    fn drop(&mut self) {
        // Protect every complete owning envelope before any external poison
        // callback can unwind. Forget-after-callback is too late on panic.
        let _next = ManuallyDrop::new(self.next.take());
        if let Some(keeper) = self.source_keeper.take() {
            let keeper = ManuallyDrop::new(keeper);
            keeper.poison_original();
        }
    }
}
impl<L: NativeRetainedCurrentLoan> Pending for Node<L> {
    fn advance_physical(&mut self) {
        if let Some(keeper) = self.source_keeper.take()
            && let Err(keeper) = keeper.try_retire()
        {
            self.source_keeper = Some(keeper);
        }
    }
    fn install_scope_keeper(
        &mut self,
        keeper: Box<dyn NativeRetainedCurrentScopeKeeper>,
    ) -> std::result::Result<(), (E, Box<dyn NativeRetainedCurrentScopeKeeper>)> {
        if self.source_keeper.is_some() || self.state().published.load(Ordering::Acquire) {
            return Err((E::Conflict, keeper));
        }
        self.source_keeper = Some(keeper);
        Ok(())
    }
    fn poison_original(&self) {
        for loan in [&self.host, &self.worker].into_iter().flatten() {
            loan.poison_original();
        }
        if let Some(keeper) = &self.source_keeper {
            keeper.poison_original();
        }
    }
    fn state(&self) -> &State {
        self.state.as_deref().expect("installed current state")
    }
    fn nonce(&self) -> Result<[u8; 32]> {
        Ok(self.state.as_ref().ok_or(E::ProtocolFailure)?.current_nonce)
    }
    fn reverse(&self, frame: &[u8; FRAME_BYTES]) -> Result<()> {
        let state = self.state.as_ref().ok_or(E::ProtocolFailure)?;
        let result = state.observe(frame);
        if result.is_err() {
            state.fault.store(true, Ordering::Release)
        }
        result
    }
    fn can_finish(&self) -> bool {
        if self.source_keeper.is_some() {
            return false;
        }
        self.state.as_ref().is_some_and(|s| {
            s.values.load(Ordering::Acquire)
                && s.control.load(Ordering::Acquire)
                && s.host_physical.load(Ordering::Acquire)
                && !s.fault.load(Ordering::Acquire)
                && Arc::strong_count(s) == 1
                && Arc::weak_count(s) == 0
                && self.local.as_ref().is_some_and(|d| {
                    d.returned.load(Ordering::Acquire)
                        && Arc::strong_count(d) == 1
                        && Arc::weak_count(d) == 0
                })
        })
    }
    fn reaped(&self) {
        if let Some(s) = &self.state {
            s.values.store(true, Ordering::Release);
            s.control.store(true, Ordering::Release);
        }
    }
    fn next_mut(&mut self) -> &mut Option<Box<dyn Pending>> {
        &mut self.next
    }
    fn next(&self) -> Option<&dyn Pending> {
        self.next.as_deref()
    }
    fn cancel_unpublished(self: Box<Self>) -> std::result::Result<(), (E, Box<dyn Pending>)> {
        let Some(state) = self.state.as_ref() else {
            return Err((E::ProtocolFailure, self));
        };
        if state.phase.load(Ordering::Acquire) != REGISTERED
            || state.published.load(Ordering::Acquire)
        {
            return Err((E::FailedPrecondition, self));
        }
        state.values.store(true, Ordering::Release);
        state.control.store(true, Ordering::Release);
        state.host_physical.store(true, Ordering::Release);
        if !self.can_finish() || self.next.is_some() {
            return Err((E::FailedPrecondition, self));
        }
        self.release_exclusive();
        Ok(())
    }
    fn finish(self: Box<Self>) -> Result<()> {
        if !self.can_finish() || self.next.is_some() {
            return Err(E::FailedPrecondition);
        }
        self.release_exclusive();
        Ok(())
    }
}
impl<L: NativeRetainedCurrentLoan> Node<L> {
    /// Called only while this node is the exclusive owner of both Arc values,
    /// with no Weak aliases and no linked successor. No fallible operation or
    /// external callback occurs between the uniqueness check and consumption.
    fn release_exclusive(self: Box<Self>) {
        let mut node = unbox(self);
        let state = Arc::into_inner(node.state.take().expect("checked current state"))
            .expect("checked unique current state");
        drop(state);
        let local = Arc::into_inner(node.local.take().expect("checked local debt"))
            .expect("checked unique local debt");
        let pointer = local.fees.swap(std::ptr::null_mut(), Ordering::AcqRel);
        let fees = Fees {
            head: if pointer.is_null() {
                None
            } else {
                Some(unsafe { Box::from_raw(pointer) })
            },
        };
        drop(local);
        fees.release();
        let host = node.host.take().map(ManuallyDrop::into_inner);
        let worker = node.worker.take().map(ManuallyDrop::into_inner);
        drop(node);
        drop(host);
        drop(worker);
    }
}
#[derive(Default)]
pub(super) struct Registry {
    head: Option<Box<dyn Pending>>,
}
impl Drop for Registry {
    fn drop(&mut self) {
        // Unknown/poisoned shutdown keeps the exact owning envelope and its
        // original loans; ordinary recursive Box Drop cannot erase custody.
        if let Some(head) = self.head.take() {
            let head = ManuallyDrop::new(head);
            let mut node = Some(head.as_ref());
            while let Some(pending) = node {
                pending.poison_original();
                node = pending.next();
            }
        }
    }
}
impl Registry {
    pub(super) fn install(
        &mut self,
        mut node: Box<dyn Pending>,
    ) -> std::result::Result<(), (E, Box<dyn Pending>)> {
        let nonce = match node.nonce() {
            Ok(nonce) => nonce,
            Err(error) => return Err((error, node)),
        };
        let mut at = self.head.as_deref();
        while let Some(old) = at {
            match old.nonce() {
                Ok(old_nonce) if old_nonce == nonce => return Err((E::Conflict, node)),
                Ok(_) => {}
                Err(error) => return Err((error, node)),
            }
            at = old.next();
        }
        *node.next_mut() = self.head.take();
        self.head = Some(node);
        Ok(())
    }
    pub(super) fn quarantine(&mut self, mut node: Box<dyn Pending>) {
        node.poison_original();
        node.state().fault.store(true, Ordering::Release);
        node.state().phase.store(QUARANTINED, Ordering::Release);
        *node.next_mut() = self.head.take();
        self.head = Some(node);
    }
    pub(super) fn install_scope_keeper(
        &mut self,
        wanted: &State,
        keeper: Box<dyn NativeRetainedCurrentScopeKeeper>,
    ) -> std::result::Result<(), (E, Box<dyn NativeRetainedCurrentScopeKeeper>)> {
        let mut next = self.head.as_mut();
        while let Some(node) = next {
            if std::ptr::eq(node.state(), wanted) {
                return node.install_scope_keeper(keeper);
            }
            next = node.next_mut().as_mut();
        }
        Err((E::PermissionDenied, keeper))
    }
    pub(super) fn try_send(&self, wanted: &State, lane: &UnixDatagram) -> Result<bool> {
        let expected = wanted.expected()?;
        Frame::decode(expected, 0).map_err(|_| E::ProtocolFailure)?;
        let sequence = wanted.sequence;
        let mut found = false;
        let mut next = self.head.as_deref();
        while let Some(node) = next {
            let state = node.state();
            if std::ptr::eq(state, wanted) {
                found = true;
            }
            let earlier = state.sequence;
            if earlier < sequence
                && state.phase.load(Ordering::Acquire) == REGISTERED
                && !state.host_physical.load(Ordering::Acquire)
            {
                return Ok(false);
            }
            next = node.next();
        }
        if !found {
            return Err(E::PermissionDenied);
        }
        wanted
            .phase
            .compare_exchange(
                REGISTERED,
                POSSIBLY_SENT,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map_err(|_| E::Conflict)?;
        match rustix::net::send(lane, expected, rustix::net::SendFlags::DONTWAIT) {
            Ok(FRAME_BYTES) => Ok(true),
            Err(rustix::io::Errno::AGAIN) => {
                wanted.phase.store(REGISTERED, Ordering::Release);
                Ok(false)
            }
            Ok(_) => Err(E::ProtocolFailure),
            Err(_) => Err(E::WorkerLost),
        }
    }
    pub(super) fn reverse(&mut self, bytes: &[u8; FRAME_BYTES]) -> Result<()> {
        let wanted = Frame::decode(bytes, 0)
            .map_err(|_| E::ProtocolFailure)?
            .current_nonce;
        let mut next = self.head.as_mut();
        while let Some(node) = next {
            if node.nonce()? == wanted && node.state().phase.load(Ordering::Acquire) != QUARANTINED
            {
                return node.reverse(bytes);
            }
            next = node.next_mut().as_mut();
        }
        Err(E::ProtocolFailure)
    }
    pub(super) fn reaped(&mut self) {
        let mut next = self.head.as_mut();
        while let Some(node) = next {
            node.reaped();
            next = node.next_mut().as_mut();
        }
    }
    pub(super) fn pending(&self) -> bool {
        self.head.is_some()
    }
    pub(super) fn take_complete(&mut self) -> Option<Box<dyn Pending>> {
        let mut link = &mut self.head;
        loop {
            let ready = {
                let node = link.as_mut()?;
                node.advance_physical();
                node.can_finish()
            };
            if ready {
                break;
            }
            link = link.as_mut()?.next_mut();
        }
        let mut node = link.take()?;
        *link = node.next_mut().take();
        Some(node)
    }
}

pub struct NativeRetainedCurrentFailure<F: NativeRetainedCurrentFunding> {
    error: E,
    current: F,
    _state: Option<Arc<State>>,
    _host_scope: Option<NativeRetainedCurrentHostScope<F::Loan>>,
    _source_scope: Option<bytes::native_funding::ScopeRef>,
}
impl<F: NativeRetainedCurrentFunding> NativeRetainedCurrentFailure<F> {
    pub fn error(&self) -> E {
        self.error
    }
    pub fn reserve_future(&self, layout: Layout, ipc: usize) -> Result<F::Loan> {
        self.current.reserve_future_host(layout, ipc)
    }
    pub fn poison_original(&self) {
        self.current.poison_original()
    }
}
/// Opaque prepared custody; no Clone, raw request, Vec, loan or current export.
pub struct PreparedNativeRetainedCurrent<'connection, F: NativeRetainedCurrentFunding> {
    current: Option<F>,
    state: Arc<State>,
    backing: Option<BackingOwner<F::Loan>>,
    host_scope: Option<NativeRetainedCurrentHostScope<F::Loan>>,
    reservation: Option<tonic::transport::channel::NativeCurrentStreamReservation>,
    headers: Option<tonic::transport::channel::NativeCurrentHeadersDispatched>,
    source_scope: Option<bytes::native_funding::ScopeRef>,
    bulk_gate: Option<
        std::sync::MutexGuard<
            'connection,
            prisena_format_plugin_contract::grpc_wire::bulk_lane_client::BulkLaneClient<
                tonic::transport::Channel,
            >,
        >,
    >,
}
struct BackingOwner<L: NativeRetainedCurrentLoan>(Option<Box<Backing<L>>>);
impl<L: NativeRetainedCurrentLoan> std::ops::Deref for BackingOwner<L> {
    type Target = Backing<L>;
    fn deref(&self) -> &Self::Target {
        self.0.as_deref().expect("owned current backing")
    }
}
impl<L: NativeRetainedCurrentLoan> std::ops::DerefMut for BackingOwner<L> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0.as_deref_mut().expect("owned current backing")
    }
}
impl<L: NativeRetainedCurrentLoan> Drop for BackingOwner<L> {
    fn drop(&mut self) {
        if let Some(value) = self.0.take() {
            Backing::destroy(value);
        }
    }
}
struct Backing<L: NativeRetainedCurrentLoan> {
    request: Option<prisena_format_plugin_contract::grpc_wire::ProjectRetainedRequest>,
    encoded: Option<Vec<u8>>,
    output: Option<Vec<u8>>,
    fees: Fees<L>,
    published: bool,
    state: Option<Arc<State>>,
    local: Option<Arc<LocalDebt<L>>>,
}
impl<L: NativeRetainedCurrentLoan> Backing<L> {
    fn destroy(value: Box<Self>) {
        let mut value = unbox(value);
        drop(value.request.take());
        drop(value.encoded.take());
        drop(value.output.take());
        let fees = std::mem::replace(&mut value.fees, Fees { head: None });
        let published = value.published;
        let state = value.state.take();
        let local = value.local.take();
        drop(value);
        if let Some(local) = local {
            local.accept(fees);
            if !published
                && let Some(state) = state
                && !state.published.load(Ordering::Acquire)
            {
                state.host_physical.store(true, Ordering::Release);
            }
        } else {
            fees.release();
        }
    }
}
pub struct NativeRetainedCurrentResponse<F: NativeRetainedCurrentFunding> {
    current: F,
    _source_scope: Option<bytes::native_funding::ScopeRef>,
    _state: Arc<State>,
    backing: Option<BackingOwner<F::Loan>>,
    host_scope: Option<NativeRetainedCurrentHostScope<F::Loan>>,
}
impl<F: NativeRetainedCurrentFunding> NativeRetainedCurrentResponse<F> {
    pub fn borrow_payload(&self) -> &[u8] {
        self.backing
            .as_ref()
            .and_then(|v| v.output.as_deref())
            .unwrap_or(&[])
    }
    pub fn reserve_future(&self, layout: Layout, ipc: usize) -> Result<F::Loan> {
        self.current.reserve_future_host(layout, ipc)
    }
    /// Transfer opaque physical callback custody to the actual pinned native
    /// source wrapper. This is not a retirement fact and has no release-on-Drop.
    pub fn take_native_host_scope(&mut self) -> Option<NativeRetainedCurrentHostScope<F::Loan>> {
        self.host_scope.take()
    }
    pub fn poison_original(&self) {
        self.current.poison_original()
    }
}
impl<F: NativeRetainedCurrentFunding> Drop for PreparedNativeRetainedCurrent<'_, F> {
    fn drop(&mut self) {
        // Cancel the actual affine reservation before claiming unpublished
        // local destruction; its source-owned loan remains until actual retire.
        drop(self.reservation.take());
        drop(self.headers.take());
        if let Some(backing) = self.backing.take() {
            drop(backing);
        }
        self.state.retire_unpublished_worker();
    }
}
impl<F: NativeRetainedCurrentFunding> Drop for NativeRetainedCurrentResponse<F> {
    fn drop(&mut self) {
        if let Some(backing) = self.backing.take() {
            drop(backing);
        }
    }
}

fn owned_string<F: NativeRetainedCurrentFunding>(
    current: &F,
    fees: &mut Fees<F::Loan>,
    value: &str,
) -> Result<String> {
    fees.reserve(
        current,
        Layout::array::<u8>(value.len()).map_err(|_| E::CapacityExceeded)?,
        value.len(),
    )?;
    let mut bytes = Vec::with_capacity(value.len());
    bytes.extend_from_slice(value.as_bytes());
    String::from_utf8(bytes).map_err(|_| E::InvalidRequest)
}
fn owned_bytes<F: NativeRetainedCurrentFunding>(
    current: &F,
    fees: &mut Fees<F::Loan>,
    value: &[u8],
) -> Result<Vec<u8>> {
    fees.reserve(
        current,
        Layout::array::<u8>(value.len()).map_err(|_| E::CapacityExceeded)?,
        value.len(),
    )?;
    let mut bytes = Vec::with_capacity(value.len());
    bytes.extend_from_slice(value);
    Ok(bytes)
}
struct InlineTransfer {
    bytes: [u8; 128],
    len: usize,
}
impl std::fmt::Write for InlineTransfer {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let end = self
            .len
            .checked_add(s.len())
            .filter(|n| *n <= 128)
            .ok_or(std::fmt::Error)?;
        self.bytes[self.len..end].copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}
impl InlineTransfer {
    fn new(epoch: u64, sequence: u64) -> Result<Self> {
        use std::fmt::Write;
        let mut value = Self {
            bytes: [0; 128],
            len: 0,
        };
        write!(&mut value, "projection-{epoch}-{sequence}").map_err(|_| E::CapacityExceeded)?;
        Ok(value)
    }
    fn get(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).expect("native ASCII transfer")
    }
}

impl WorkerConnection {
    /// Read-only selected static current profile. Complete source/stream/codec
    /// qualification is not implemented; no Some descriptor is manufactured.
    pub fn native_retained_current_profile(
        &self,
        _operation: &str,
    ) -> Option<NativeRetainedCurrentProfile> {
        None
    }
    /// Borrow the real Core input until every copied field/controller is paid.
    /// Missing independent static profile refuses before constructors or IO.
    pub fn prepare_retained_current<'connection, F>(
        &'connection self,
        mut current: F,
    ) -> std::result::Result<
        PreparedNativeRetainedCurrent<'connection, F>,
        NativeRetainedCurrentFailure<F>,
    >
    where
        F: NativeRetainedCurrentFunding + super::host_native_base::NativeHostBasePayer,
    {
        let mut installed: Option<Arc<State>> = None;
        let mut host_scope = None;
        let mut source_scope = None;
        let build = (|| -> Result<_> {
            <F as NativeRetainedCurrentFunding>::check_current(&current)?;
            let profile = current.expected_profile().ok_or(E::FailedPrecondition)?;
            let input = current.request();
            // The actual Host independently selects its compiled operation
            // profile. A caller-held descriptor from another operation/source
            // cannot enable a closed native family or become its qualifier.
            let selected = self
                .native_retained_current_profile(input.operation)
                .ok_or(E::FailedPrecondition)?;
            if profile.digest != selected.digest
                || profile.delegated_live_bytes != selected.delegated_live_bytes
                || profile.delegated_ipc_bytes != selected.delegated_ipc_bytes
                || profile.maximum_response_bytes != selected.maximum_response_bytes
                || profile.native_bootstrap_layout.size() != selected.native_bootstrap_layout.size()
                || profile.native_bootstrap_layout.align()
                    != selected.native_bootstrap_layout.align()
            {
                return Err(E::PermissionDenied);
            }
            let epoch = self
                .inner
                .call_context
                .worker_epoch
                .as_deref()
                .ok_or(E::WorkerLost)?;
            let now = crate::diagnostic_monotonic_ns();
            if !self.is_live()
                || now == 0
                || current.absolute_deadline_ns() <= now
                || current.absolute_deadline_ns().saturating_sub(now) > 15_000_000_000
            {
                return Err(E::InvalidRequest);
            }
            if input.worker_epoch != epoch
                || [
                    input.worker_epoch,
                    input.window,
                    input.operation,
                    input.session,
                ]
                .into_iter()
                .any(|id| !prisena_format_plugin_contract::grpc::valid_wire_id(id, 128))
            {
                return Err(E::PermissionDenied);
            }
            let declaration = self
                .inner
                .declarations
                .get(input.operation)
                .ok_or(E::InvalidRequest)?;
            if declaration.class
                != prisena_format_plugin_contract::OperationClassV1::RetainedProjection
                || input.private_json.len() > declaration.max_request_bytes as usize
                || input.private_json.len()
                    > prisena_format_plugin_contract::grpc::MAX_INLINE_PRIVATE_REQUEST_BYTES
                || profile.maximum_response_bytes == 0
                || profile.maximum_response_bytes > declaration.max_response_bytes as usize
            {
                return Err(E::InvalidRequest);
            }
            if profile.digest == [0; 32]
                || profile.delegated_live_bytes == 0
                || profile.delegated_live_bytes > 128 * 1024 * 1024
                || profile.delegated_ipc_bytes == 0
                || profile.delegated_ipc_bytes > profile.delegated_live_bytes
                || profile.delegated_ipc_bytes > 64 * 1024 * 1024
            {
                return Err(E::CapacityExceeded);
            }
            // Require the SAME already-open Job channel before constructing any
            // current controller. Absence cannot strand unpublished loan custody.
            let channel = self
                .inner
                .job_channel
                .lock()
                .map_err(|_| E::ProtocolFailure)?
                .as_ref()
                .cloned()
                .ok_or(E::FailedPrecondition)?;
            self.adopt_host_native_base(&current)?;
            let mut fees = Fees { head: None };
            fees.reserve(
                &current,
                Layout::new::<Backing<<F as NativeRetainedCurrentFunding>::Loan>>(),
                0,
            )?;
            let mut backing = BackingOwner(Some(Box::new(Backing {
                request: None,
                encoded: None,
                output: None,
                fees,
                published: false,
                state: None,
                local: None,
            })));
            // Previous ordinary requests already enqueued before releasing this
            // existing gate. Assign current sequence only after acquiring it;
            // an unbound lower sequence cannot wait behind a higher holder.
            let bulk_gate = self.inner.bulk.lock().map_err(|_| E::ProtocolFailure)?;
            // This actual counter is shared with ordinary projections; never reuse an
            // earlier transfer after refused/partial preparation.
            let sequence = super::next_identity(&self.inner.next_transfer)?;
            let transfer = InlineTransfer::new(self.inner.call_context.connection_epoch, sequence)?;
            let request = prisena_format_plugin_contract::grpc_wire::ProjectRetainedRequest {
                context: Some(prisena_format_plugin_contract::grpc_wire::CallContext {
                    worker_epoch: Some(owned_string(&current, &mut backing.fees, epoch)?),
                    connection_epoch: self.inner.call_context.connection_epoch,
                }),
                session: Some(
                    prisena_format_plugin_contract::grpc_wire::SessionReference {
                        session_id: Some(owned_string(&current, &mut backing.fees, input.session)?),
                    },
                ),
                operation_key: Some(owned_string(&current, &mut backing.fees, input.operation)?),
                inline_private_json: owned_bytes(&current, &mut backing.fees, input.private_json)?,
                staged_input: None,
                transfer_id: Some(owned_string(&current, &mut backing.fees, transfer.get())?),
            };
            use prost::Message;
            let extent = request.encoded_len();
            if extent == 0
                || extent > prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES
            {
                return Err(E::RequestTooLarge);
            }
            backing.fees.reserve(
                &current,
                Layout::array::<u8>(extent).map_err(|_| E::CapacityExceeded)?,
                extent,
            )?;
            let mut encoded = Vec::with_capacity(extent);
            request
                .encode(&mut encoded)
                .map_err(|_| E::ProtocolFailure)?;
            if encoded.len() != extent || encoded.capacity() != extent {
                return Err(E::ProtocolFailure);
            }
            let digest = sha2::Sha256::digest(&encoded).into();
            backing.encoded = Some(encoded);
            backing.request = Some(request);
            backing.fees.reserve(
                &current,
                Layout::array::<u8>(profile.maximum_response_bytes)
                    .map_err(|_| E::CapacityExceeded)?,
                profile.maximum_response_bytes,
            )?;
            backing.output = Some(Vec::with_capacity(profile.maximum_response_bytes));
            // Actual independent Host controller, fixed complete tuple and pending Box.
            let control = sum_layout(
                sum_layout(
                    arc_layout::<State>()?,
                    arc_layout::<LocalDebt<<F as NativeRetainedCurrentFunding>::Loan>>()?,
                )?,
                Layout::new::<Node<<F as NativeRetainedCurrentFunding>::Loan>>(),
            )?;
            let host = current.reserve_host(control, FRAME_BYTES)?;
            let worker = current
                .reserve_worker(profile.delegated_live_bytes, profile.delegated_ipc_bytes)?;
            let mut nonce = [0; 32];
            getrandom::fill(&mut nonce).map_err(|_| E::ProtocolFailure)?;
            if nonce == [0; 32] {
                return Err(E::ProtocolFailure);
            }
            <F as NativeRetainedCurrentFunding>::check_current(&current)?;
            let state = Arc::new(State {
                connection: Arc::downgrade(&self.inner),
                expected: std::sync::OnceLock::new(),
                current_nonce: nonce,
                sequence,
                published: AtomicBool::new(false),
                phase: AtomicU8::new(REGISTERED),
                values: AtomicBool::new(false),
                control: AtomicBool::new(false),
                host_physical: AtomicBool::new(false),
                fault: AtomicBool::new(false),
            });
            let local = Arc::new(LocalDebt::new());
            backing.state = Some(state.clone());
            backing.local = Some(local.clone());
            let node = Box::new(Node {
                next: None,
                state: Some(state.clone()),
                local: Some(local),
                host: Some(ManuallyDrop::new(host)),
                worker: Some(ManuallyDrop::new(worker)),
                source_keeper: None,
            });
            // The actual ChannelState lock may observe a simultaneous end/reap.
            // Refusal returns the unpublished node so its concrete backing and
            // Arc shells can be destroyed before either genuine loan is returned.
            if let Err((error, node)) = channel.install_retained_current(node) {
                drop(backing);
                drop(state);
                if let Err((cleanup_error, node)) = node.cancel_unpublished() {
                    current.poison_original();
                    channel.quarantine_retained_current(node);
                    return Err(cleanup_error);
                }
                return Err(error);
            }
            installed = Some(state.clone());
            host_scope = Some(NativeRetainedCurrentHostScope {
                state: state.clone(),
                debt: backing.local.as_ref().ok_or(E::ProtocolFailure)?.clone(),
            });
            let physical = host_scope.take().ok_or(E::ProtocolFailure)?;
            let paired = match current.prepare_source_scope(physical) {
                Ok(paired) => paired,
                Err((error, physical)) => {
                    host_scope = Some(physical);
                    return Err(error);
                }
            };
            let NativeRetainedCurrentSourceScope { scope, keeper } = paired;
            if let Err((error, keeper)) = channel.install_retained_scope_keeper(&state, keeper) {
                let keeper = ManuallyDrop::new(keeper);
                current.poison_original();
                keeper.poison_original();
                // This internal identity/poison failure occurred before source
                // IO. Preserve the COMPLETE actual owning Bridge envelope;
                // ordinary Box Drop must not erase its scope/token/debt custody.
                return Err(error);
            }
            source_scope = Some(scope);
            let mut reservation_layout =
                Layout::from_size_align(0, 1).map_err(|_| E::CapacityExceeded)?;
            for layout in tonic::transport::channel::NativeCurrentStreamRequest::requested_layouts()
                .map_err(|_| E::CapacityExceeded)?
            {
                reservation_layout = sum_layout(reservation_layout, layout)?;
            }
            reservation_layout = sum_layout(reservation_layout, profile.native_bootstrap_layout)?;
            backing.fees.reserve(&current, reservation_layout, 0)?;
            let reservation_loan = current.reserve_host(
                Layout::new::<StreamOwner<<F as NativeRetainedCurrentFunding>::Loan>>(),
                0,
            )?;
            let owner = Box::new(StreamOwner {
                loan: Some(ManuallyDrop::new(reservation_loan)),
                connection_epoch: self.inner.call_context.connection_epoch,
            });
            // Mark publication BEFORE source constructors/IO, retaining every
            // broad loan even if no real stream ID or Frame ever returns.
            state.published.store(true, Ordering::Release);
            backing.published = true;
            // The selected profile remains closed until its source/caller
            // census proves all dispatch/control transients above this source.
            let reservation_request = unsafe {
                tonic::transport::channel::NativeCurrentStreamRequest::from_prepaid_owner(owner)
            }
            .attach_physical_scope(source_scope.as_ref().ok_or(E::ProtocolFailure)?.clone());
            let mut native_channel = self.inner.native_bulk_channel.clone();
            let remaining = current_remaining(current.absolute_deadline_ns())?;
            let mut reservation = self
                .inner
                .runtime
                .block_on(async {
                    tokio::time::timeout(
                        remaining,
                        native_channel.reserve_native_current_stream(reservation_request),
                    )
                    .await
                })
                .map_err(|_| E::ControlTimeout)?
                .map_err(|_| E::WorkerLost)?;
            if reservation.connection_epoch() != self.inner.call_context.connection_epoch {
                return Err(E::PermissionDenied);
            }
            let bound_scope = reservation.physical_scope().ok_or(E::FailedPrecondition)?;
            if !source_scope
                .as_ref()
                .ok_or(E::ProtocolFailure)?
                .is_same_scope(&bound_scope)
            {
                return Err(E::PermissionDenied);
            }
            drop(bound_scope);
            <F as NativeRetainedCurrentFunding>::check_current(&current)?;
            let headers = reservation
                .take_headers_dispatched()
                .ok_or(E::ProtocolFailure)?;
            let mut expected = [0; FRAME_BYTES];
            Frame {
                kind: Kind::Prepare,
                ordinal: 0,
                worker_epoch: epoch,
                window: input.window,
                operation: input.operation,
                session: input.session,
                transfer: transfer.get(),
                current_nonce: nonce,
                current_profile_digest: profile.digest,
                absolute_deadline_ns: current.absolute_deadline_ns(),
                encoded_request_bytes: extent as u64,
                encoded_request_sha256: digest,
                live_predebited_bytes: profile.delegated_live_bytes as u64,
                ipc_predebited_bytes: profile.delegated_ipc_bytes as u64,
                connection_epoch: reservation.connection_epoch(),
                reserved_stream_id: reservation.stream_id(),
            }
            .encode(&mut expected)
            .map_err(|_| E::InvalidRequest)?;
            state.expected.set(expected).map_err(|_| E::Conflict)?;
            Ok((state, backing, reservation, headers, bulk_gate))
        })();
        match build {
            Ok((state, backing, reservation, headers, bulk_gate)) => {
                Ok(PreparedNativeRetainedCurrent {
                    current: Some(current),
                    state,
                    backing: Some(backing),
                    host_scope: host_scope.take(),
                    reservation: Some(reservation),
                    headers: Some(headers),
                    source_scope: source_scope.take(),
                    bulk_gate: Some(bulk_gate),
                })
            }
            Err(error) => {
                current.seal_new_reservations();
                if let Some(state) = &installed {
                    state.retire_unpublished_worker();
                }
                Err(NativeRetainedCurrentFailure {
                    error,
                    current,
                    _state: installed.take(),
                    _host_scope: host_scope.take(),
                    _source_scope: source_scope.take(),
                })
            }
        }
    }
}

struct StreamOwner<L: NativeRetainedCurrentLoan> {
    loan: Option<ManuallyDrop<L>>,
    connection_epoch: u64,
}
impl<L: NativeRetainedCurrentLoan> Drop for StreamOwner<L> {
    fn drop(&mut self) { /* unknown source scope keeps its exact original debit */
    }
}
// SAFETY: the SAME original separately prepays concrete OwnerBox plus the exact
// StateArc/SlotBox and complete dispatch census. Only this Box's debit releases
// here; outer source charges remain in the pre-reserve registry custodian until
// its true physical scope callback. This binds the validated native epoch.
unsafe impl<L: NativeRetainedCurrentLoan> tonic::transport::channel::NativeCurrentStreamOwner
    for StreamOwner<L>
{
    fn connection_epoch(&self) -> u64 {
        self.connection_epoch
    }
    fn destroy(self: Box<Self>) {
        let mut value = unbox(self);
        let loan = value.loan.take().map(ManuallyDrop::into_inner);
        drop(value);
        drop(loan);
    }
}
struct WakeOwner<L: NativeRetainedCurrentLoan> {
    loan: Option<ManuallyDrop<L>>,
}
impl<L: NativeRetainedCurrentLoan> Drop for WakeOwner<L> {
    fn drop(&mut self) { /* unknown ordinary Drop keeps exact debt */
    }
}
// SAFETY: the SAME original separately prepays this concrete Box and actual
// Wake/dispatch census. This callback releases only the unboxed Box's own debit;
// containing Wake/queue/future debt remains in the existing current custodian.
unsafe impl<L: NativeRetainedCurrentLoan> tonic::transport::channel::NativeBootstrapOwner
    for WakeOwner<L>
{
    fn destroy(self: Box<Self>) {
        let mut value = unbox(self);
        let loan = value.loan.take().map(ManuallyDrop::into_inner);
        drop(value);
        drop(loan);
    }
}
impl<F: NativeRetainedCurrentFunding> PreparedNativeRetainedCurrent<'_, F> {
    /// Prepare on the SAME native descriptor socket, wake the actual BULK h2
    /// writer, then wait for the existing reverse receiver's genuine Ready.
    /// No HTTP request/staged input, FD, lane or task is introduced for readiness.
    pub fn send(
        mut self,
        connection: &WorkerConnection,
    ) -> std::result::Result<NativeRetainedCurrentResponse<F>, NativeRetainedCurrentFailure<F>>
    {
        let dispatched = (|| -> Result<()> {
            let expected =
                Frame::decode(self.state.expected()?, 0).map_err(|_| E::ProtocolFailure)?;
            if !std::sync::Weak::ptr_eq(&self.state.connection, &Arc::downgrade(&connection.inner))
                || connection.inner.call_context.worker_epoch.as_deref()
                    != Some(expected.worker_epoch)
                || connection.inner.call_context.connection_epoch != expected.connection_epoch
                || !connection.is_live()
            {
                return Err(E::PermissionDenied);
            }
            let profile = self
                .current
                .as_ref()
                .ok_or(E::ProtocolFailure)?
                .expected_profile()
                .ok_or(E::FailedPrecondition)?;
            self.current
                .as_ref()
                .ok_or(E::ProtocolFailure)?
                .check_current()?;
            let job_channel = connection
                .inner
                .job_channel
                .lock()
                .map_err(|_| E::ProtocolFailure)?
                .as_ref()
                .cloned()
                .ok_or(E::FailedPrecondition)?;
            loop {
                self.current
                    .as_ref()
                    .ok_or(E::ProtocolFailure)?
                    .check_current()?;
                if job_channel.try_send_retained_current(&self.state, &connection.inner)? {
                    break;
                }
                let remaining = current_remaining(
                    self.current
                        .as_ref()
                        .ok_or(E::ProtocolFailure)?
                        .absolute_deadline_ns(),
                )?;
                std::thread::sleep(remaining.min(std::time::Duration::from_millis(1)));
            }
            let transient_layout = sum_layout(
                tonic::transport::channel::NativeBootstrapWake::requested_layout(),
                profile.native_bootstrap_layout,
            )?;
            let current = self.current.as_ref().ok_or(E::ProtocolFailure)?;
            let backing = self.backing.as_mut().ok_or(E::ProtocolFailure)?;
            backing.fees.reserve(current, transient_layout, 17)?;
            let loan = current.reserve_host(Layout::new::<WakeOwner<F::Loan>>(), 0)?;
            let owner = Box::new(WakeOwner {
                loan: Some(ManuallyDrop::new(loan)),
            });
            if self.source_scope.is_none() || !state_is_published(&self.state, backing.published) {
                return Err(E::ProtocolFailure);
            }
            // The shared static profile is closed until its full selected source/caller
            // census can justify the unsafe original-prepayment contract above.
            let wake = unsafe {
                tonic::transport::channel::NativeBootstrapWake::from_prepaid_owner(owner)
            }
            .attach_physical_scope(
                self.source_scope
                    .as_ref()
                    .ok_or(E::ProtocolFailure)?
                    .clone(),
            );
            let mut channel = connection.inner.native_bulk_channel.clone();
            let remaining = current_remaining(
                self.current
                    .as_ref()
                    .ok_or(E::ProtocolFailure)?
                    .absolute_deadline_ns(),
            )?;
            connection
                .inner
                .runtime
                .block_on(async {
                    tokio::time::timeout(remaining, channel.request_native_bootstrap(wake)).await
                })
                .map_err(|_| E::ControlTimeout)?
                .map_err(|_| E::WorkerLost)?;
            loop {
                self.current
                    .as_ref()
                    .ok_or(E::ProtocolFailure)?
                    .check_current()?;
                match self.state.phase.load(Ordering::Acquire) {
                    READY => break,
                    REJECTED => return Err(E::FailedPrecondition),
                    POSSIBLY_SENT => {}
                    _ => return Err(E::ProtocolFailure),
                }
                let remaining = current_remaining(
                    self.current
                        .as_ref()
                        .ok_or(E::ProtocolFailure)?
                        .absolute_deadline_ns(),
                )?;
                std::thread::sleep(remaining.min(std::time::Duration::from_millis(1)));
            }
            if self.state.values.load(Ordering::Acquire)
                || self.state.control.load(Ordering::Acquire)
            {
                return Err(E::FailedPrecondition);
            }
            self.state
                .phase
                .compare_exchange(READY, PAYLOAD, Ordering::AcqRel, Ordering::Acquire)
                .map_err(|_| E::ProtocolFailure)?;
            let backing = self.backing.as_mut().ok_or(E::ProtocolFailure)?;
            let request = backing.request.take().ok_or(E::ProtocolFailure)?;
            let transfer = Frame::decode(self.state.expected()?, 0)
                .map_err(|_| E::ProtocolFailure)?
                .transfer;
            let remaining = current_remaining(
                self.current
                    .as_ref()
                    .ok_or(E::ProtocolFailure)?
                    .absolute_deadline_ns(),
            )?;
            let reservation = self.reservation.take().ok_or(E::ProtocolFailure)?;
            let headers = self.headers.take().ok_or(E::ProtocolFailure)?;
            let bulk_gate = self.bulk_gate.take().ok_or(E::ProtocolFailure)?;
            let native_channel = connection
                .inner
                .native_bulk_channel
                .for_native_current(reservation);
            let mut client =
                prisena_format_plugin_contract::grpc_wire::bulk_lane_client::BulkLaneClient::new(
                    native_channel,
                )
                .max_decoding_message_size(
                    prisena_format_plugin_contract::grpc::BULK_ENCODED_MESSAGE_BYTES,
                )
                .max_encoding_message_size(
                    prisena_format_plugin_contract::grpc::BULK_ENCODED_MESSAGE_BYTES,
                );
            if self.source_scope.is_none() || !state_is_published(&self.state, backing.published) {
                return Err(E::ProtocolFailure);
            }
            // This is a distinct owned request/result path, never the ordinary Vec API.
            // Raw selected Host codec/transport scope qualification remains required;
            // until that physical source hook exists, published Host value fees retain
            // debt instead of asserting that stream end freed hidden aliases.
            let mut stream = connection
                .inner
                .runtime
                .block_on(async {
                    let mut request = tonic::Request::new(request);
                    request.set_timeout(remaining);
                    tokio::time::timeout(remaining, async {
                        let headers_sent = async {
                            headers.wait().await.map_err(|_| E::WorkerLost)?;
                            // Actual FramedWrite HEADERS + CONTINUATION flush,
                            // independent of response/body/callback completion.
                            drop(bulk_gate);
                            Ok::<(), E>(())
                        };
                        let response = async {
                            client
                                .project_retained(request)
                                .await
                                .map_err(|_| E::WorkerLost)
                        };
                        let (_, response) = tokio::try_join!(headers_sent, response)?;
                        Ok::<_, E>(response)
                    })
                    .await
                })
                .map_err(|_| E::TransferTimeout)?
                .map_err(|_| E::WorkerLost)?
                .into_inner();
            let mut validator = prisena_format_plugin_contract::grpc::TransferValidator::default();
            loop {
                self.current
                    .as_ref()
                    .ok_or(E::ProtocolFailure)?
                    .check_current()?;
                let remaining = current_remaining(
                    self.current
                        .as_ref()
                        .ok_or(E::ProtocolFailure)?
                        .absolute_deadline_ns(),
                )?;
                let chunk = connection
                    .inner
                    .runtime
                    .block_on(async { tokio::time::timeout(remaining, stream.message()).await })
                    .map_err(|_| E::TransferTimeout)?
                    .map_err(|_| E::WorkerLost)?;
                let Some(projected) = chunk else { break };
                let chunk = projected.transfer.ok_or(E::ProtocolFailure)?;
                if chunk.transfer_id.as_deref() != Some(transfer)
                    || validator
                        .observe(&chunk, &connection.inner.call_context)
                        .is_err()
                {
                    return Err(E::ProtocolFailure);
                }
                let output = backing.output.as_mut().ok_or(E::ProtocolFailure)?;
                if output
                    .len()
                    .checked_add(chunk.payload.len())
                    .is_none_or(|n| n > output.capacity())
                {
                    return Err(E::CapacityExceeded);
                }
                output.extend_from_slice(&chunk.payload);
            }
            validator.finish().map_err(|_| E::ProtocolFailure)?;
            Ok(())
        })();
        if let Some(current) = self.current.as_mut() {
            current.seal_new_reservations();
        }
        match dispatched {
            Ok(()) => {
                let current = self.current.take().expect("owned current after dispatch");
                let state = self.state.clone();
                let backing = self.backing.take();
                let host_scope = self.host_scope.take();
                Ok(NativeRetainedCurrentResponse {
                    current,
                    _source_scope: self.source_scope.take(),
                    _state: state,
                    backing,
                    host_scope,
                })
            }
            Err(error) => {
                if let Some(backing) = self.backing.take() {
                    drop(backing)
                }
                let current = self.current.take().expect("owned failed current");
                let state = self.state.clone();
                let host_scope = self.host_scope.take();
                Err(NativeRetainedCurrentFailure {
                    error,
                    current,
                    _state: Some(state),
                    _host_scope: host_scope,
                    _source_scope: self.source_scope.take(),
                })
            }
        }
    }
}
fn state_is_published(state: &State, backing: bool) -> bool {
    backing && state.published.load(Ordering::Acquire)
}
fn current_remaining(deadline: u64) -> Result<std::time::Duration> {
    let now = crate::diagnostic_monotonic_ns();
    if now == 0 || now >= deadline {
        return Err(E::ControlTimeout);
    }
    Ok(std::time::Duration::from_nanos(deadline - now))
}

#[cfg(test)]
mod tests;
