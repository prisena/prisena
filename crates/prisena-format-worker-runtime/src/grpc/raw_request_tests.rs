//! Real single HTTP/2 connection -> Hyper Incoming -> actual RawRequestReader
//! -> real Runtime Node/old registration joins. Financial fixture, not Source8,
//! admission, a production Some factory or Host producer qualification.
use super::*;
use crate::job::{
    NativeServerOriginSink, request_registration::RequestAuthorityError, tests::ReaderJoinFixture,
};
use bytes::native_funding::{AllocationOwner, Charge, ScopeRef};
use std::{
    convert::Infallible,
    future::Future,
    io,
    mem::ManuallyDrop,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::{Context, Poll},
};
use tonic::transport::server::{
    NativeConnectionOrigin, NativeCurrentReadError, NativeCurrentReadHook,
    NativeCurrentReadResolver, NativeRawPrefixKind, NativeRawPrefixScope, NativeRawReadStageProof,
    NativeRawStagePriorCustody, NativeServerLane,
};
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static CONTROL: Mutex<Option<Arc<Control>>> = Mutex::new(None);
struct Control {
    inside: bool,
    busy: AtomicBool,
    saw_pending: AtomicBool,
    attempts9: AtomicUsize,
    native_bodies: AtomicUsize,
    b_bodies: AtomicUsize,
    ordinary_bodies: AtomicUsize,
    errors: AtomicUsize,
    handle_b: crate::HdfsExecutionHandle,
}
impl Control {
    fn new(inside: bool, handle_b: crate::HdfsExecutionHandle) -> Self {
        Self {
            inside,
            busy: AtomicBool::new(false),
            saw_pending: AtomicBool::new(false),
            attempts9: AtomicUsize::new(0),
            native_bodies: AtomicUsize::new(0),
            b_bodies: AtomicUsize::new(0),
            ordinary_bodies: AtomicUsize::new(0),
            errors: AtomicUsize::new(0),
            handle_b,
        }
    }
}
pub(super) fn before_match(request: u64) {
    if request != 8 {
        return;
    }
    let control = CONTROL.lock().unwrap().as_ref().cloned();
    let Some(control) = control else { return };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !control.busy.load(Ordering::Acquire)
        || (!control.inside && !control.saw_pending.load(Ordering::Acquire))
    {
        assert!(
            std::time::Instant::now() < until,
            "real request9 source Busy was not observed before actual request8 validation"
        );
        std::thread::yield_now();
    }
}
pub(super) fn native_body_ctor(original: &NativeJobEventOriginal) {
    if let Some(control) = CONTROL.lock().unwrap().as_ref() {
        control.native_bodies.fetch_add(1, Ordering::AcqRel);
        if original.belongs_to(&control.handle_b) {
            control.b_bodies.fetch_add(1, Ordering::AcqRel);
        }
    }
}
pub(super) fn ordinary_body_ctor() {
    if let Some(control) = CONTROL.lock().unwrap().as_ref() {
        control.ordinary_bodies.fetch_add(1, Ordering::AcqRel);
    }
}
pub(crate) struct Outer {
    origin: Mutex<Option<NativeConnectionOrigin>>,
}
impl NativeServerOriginSink for Outer {
    fn capture(
        &self,
        lane: NativeServerLane,
        origin: NativeConnectionOrigin,
    ) -> Result<(), NativeCurrentReadError> {
        if lane != NativeServerLane::Control {
            return Err(NativeCurrentReadError);
        }
        let mut saved = self.origin.lock().map_err(|_| NativeCurrentReadError)?;
        if saved.is_some() {
            return Err(NativeCurrentReadError);
        }
        *saved = Some(origin);
        Ok(())
    }
    fn has_origin(&self, lane: NativeServerLane) -> Result<bool, NativeCurrentReadError> {
        Ok(lane == NativeServerLane::Control
            && self
                .origin
                .lock()
                .map_err(|_| NativeCurrentReadError)?
                .is_some())
    }
    fn check_raw_job_origin(
        &self,
        origin: &NativeConnectionOrigin,
    ) -> Result<(), NativeCurrentReadError> {
        if !self
            .origin
            .lock()
            .map_err(|_| NativeCurrentReadError)?
            .as_ref()
            .is_some_and(|actual| actual.is_same_connection(origin))
        {
            return Err(NativeCurrentReadError);
        }
        Ok(())
    }
    fn notify_raw_read_ready(&self) -> Result<(), NativeCurrentReadError> {
        let origin = self
            .origin
            .lock()
            .map_err(|_| NativeCurrentReadError)?
            .clone()
            .ok_or(NativeCurrentReadError)?;
        origin.notify_raw_read_ready()
    }
}
struct StageOwner {
    payment: ManuallyDrop<Option<crate::HdfsBootstrapLoan>>,
}
#[inline(never)]
fn take_stage(slot: &mut Option<Box<StageOwner>>) -> StageOwner {
    *slot.take().expect("actual component stage owner")
}
unsafe impl AllocationOwner for StageOwner {
    fn destroy(self: Box<Self>) {
        let mut slot = Some(self);
        let mut owner = take_stage(&mut slot);
        drop(unsafe { ManuallyDrop::take(&mut owner.payment) });
    }
}

// Exact independent fixed source plan for THIS financial end-to-end fixture.
// Keep every original 32KiB fixture unchanged; this profile is frozen before
// either real144 descriptor, and grants no production Source8 authority.
pub(crate) fn fixture_profile() -> crate::HdfsOpenResourceProfile {
    let mut profile = crate::hdfs_execution::tests::profile();
    let mut extra = structural_scope_layout().size();
    for capacity in [4, 8] {
        for family in [
            NativeConnectionOrigin::stream_store_requested_layouts(capacity).unwrap(),
            NativeConnectionOrigin::frame_buffer_requested_layouts(capacity).unwrap(),
        ] {
            extra += family.iter().map(|part| part.layout.size()).sum::<usize>()
                + Layout::new::<StructuralOwner>().size();
        }
    }
    // Complete old4/new8 overlap plus real stage/owner and persistent Reader.
    extra += NativeConnectionOrigin::raw_read_stage_requested_layout().size()
        + Layout::new::<StageOwner>().size()
        + RawRequestReader::requested_layout().size();
    profile.bootstrap.live_bytes += extra;
    profile.bootstrap.ipc_bytes +=
        NativeConnectionOrigin::raw_read_stage_fixed_ipc_bytes() + 5 + wire::PREFIX_BYTES;
    profile
}
struct StructuralScope {
    bank: crate::HdfsBootstrapScope,
    shell: ManuallyDrop<Option<crate::HdfsBootstrapLoan>>,
}
fn structural_scope_layout() -> Layout {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<StructuralScope>())
        .unwrap()
        .0
        .pad_to_align()
}
struct StructuralOwner {
    scope: Arc<StructuralScope>,
    payment: ManuallyDrop<Option<crate::HdfsBootstrapLoan>>,
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox_structural(owner: Box<StructuralOwner>) -> StructuralOwner {
    *owner
}
unsafe impl AllocationOwner for StructuralOwner {
    fn destroy(self: Box<Self>) {
        let identity = (&*self as *const StructuralOwner) as usize;
        let mut owner = unbox_structural(self);
        before_actual_source_owner_credit(identity);
        // Real caller destroys array/Invoice first, then this actual Box.
        drop(owner.scope);
        drop(unsafe { ManuallyDrop::take(&mut owner.payment) });
    }
}
unsafe impl bytes::native_funding::AllocationScope for StructuralScope {
    fn reserve(
        &self,
        _: &[bytes::native_funding::RequestedLayout],
    ) -> Result<Charge, bytes::native_funding::Error> {
        Err(bytes::native_funding::Error::ScopeMismatch)
    }
    fn reserve_request(
        self: Arc<Self>,
        request: bytes::native_funding::AllocationRequest<'_>,
    ) -> Result<Charge, bytes::native_funding::Error> {
        use bytes::native_funding::{Error, IpcCharge};
        if request.ipc != IpcCharge::Control {
            return Err(Error::ScopeMismatch);
        }
        let same = |expected: &[bytes::native_funding::RequestedLayout]| {
            request.actual.len() == expected.len()
                && request
                    .actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.role == b.role && a.layout == b.layout)
        };
        if ![4, 8].into_iter().any(|capacity| {
            same(&NativeConnectionOrigin::stream_store_requested_layouts(capacity).unwrap())
                || same(&NativeConnectionOrigin::frame_buffer_requested_layouts(capacity).unwrap())
        }) {
            return Err(Error::ScopeMismatch);
        }
        let live = request
            .actual
            .iter()
            .map(|part| part.layout.size())
            .sum::<usize>()
            + Layout::new::<StructuralOwner>().size();
        let align = request
            .actual
            .iter()
            .fold(Layout::new::<StructuralOwner>().align(), |align, part| {
                align.max(part.layout.align())
            });
        let payment = self
            .bank
            .reserve(
                Layout::from_size_align(live, align).map_err(|_| Error::Capacity)?,
                0,
            )
            .map_err(|_| Error::Refused)?;
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(StructuralOwner {
                scope: self,
                payment: ManuallyDrop::new(Some(payment)),
            }))
        })
    }
}
pub(crate) struct StructuralKeeper(Option<Arc<StructuralScope>>);
impl StructuralKeeper {
    fn new(
        bank: &crate::HdfsBootstrapScope,
    ) -> (Self, bytes::native_funding::ConnectionControlScopeRef) {
        let payment = bank.reserve(structural_scope_layout(), 0).unwrap();
        let state = Arc::new(StructuralScope {
            bank: bank.clone(),
            shell: ManuallyDrop::new(Some(payment)),
        });
        let scope = unsafe {
            bytes::native_funding::ConnectionControlScopeRef::from_prepaid_scope(
                ScopeRef::from_prepaid_scope(state.clone()),
            )
        };
        (Self(Some(state)), scope)
    }
    fn arc_observation(&self) -> (usize, Layout) {
        let state = self.0.as_ref().unwrap();
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<StructuralScope>())
            .unwrap();
        (
            (Arc::as_ptr(state) as usize) - offset,
            structural_scope_layout(),
        )
    }
    fn retire(mut self) {
        let state = self.0.take().unwrap();
        let mut state = Arc::try_unwrap(state).unwrap_or_else(|_| {
            panic!("actual H2 structural scope remains aliased after transport join")
        });
        let shell = unsafe { ManuallyDrop::take(&mut state.shell) };
        drop(state); // real strong-only Arc free and bank wrapper first
        drop(shell);
    }
}
impl Drop for StructuralKeeper {
    fn drop(&mut self) {
        // No physical proof on unwind: retain this complete actual payer.
        if let Some(state) = self.0.take() {
            std::mem::forget(state);
        }
    }
}

std::thread_local! {
    static PHYSICAL_CREDIT: std::cell::Cell<Option<([usize;2],[usize;2])>> = const { std::cell::Cell::new(None) };
}
fn before_actual_source_owner_credit(identity: usize) {
    PHYSICAL_CREDIT.with(|slot| {
        if let Some((expected,mut seen))=slot.get() {
            for index in 0..2 {
                if expected[index]!=0 && identity==expected[index] {
                    assert!(crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(index),"THIS typed source Invoice's exact Array+Invoice pointer/Layout/generation must System-free before its OWN loan credit");
                    seen[index]+=1;
                }
            }
            slot.set(Some((expected,seen)));
        }
    });
}
fn before_scope_shell_credit(live: usize, ipc: usize) {
    if live == structural_scope_layout().size() {
        assert_eq!(ipc, 0);
        assert!(
            crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(0),
            "actual Scope Arc must System-free before shell loan credit"
        );
        PHYSICAL_CREDIT.with(|slot| {
            let (expected, mut seen) = slot.get().unwrap();
            seen[0] += 1;
            slot.set(Some((expected, seen)));
        });
    }
}
struct PhysicalCreditReset;
impl Drop for PhysicalCreditReset {
    fn drop(&mut self) {
        crate::hdfs_bootstrap::set_subloan_credit_observer(None);
        PHYSICAL_CREDIT.with(|slot| slot.set(None));
    }
}

pub(crate) struct Shim {
    runtime: Arc<JobRuntime>,
    outer: Weak<Outer>,
    control: Arc<Control>,
    header: [u8; 32],
    stage: Mutex<Option<Charge>>,
    wrong_invoice: bool,
    a_scope: Mutex<Option<ScopeRef>>,
    // Strong scope first, typed outside owner last: no Weak payer backing or
    // refcount inference can release the real prior original before last free.
    response_headers: Mutex<Option<(u32, ScopeRef, crate::grpc::raw_control::RawControl)>>,
    structural: bytes::native_funding::ConnectionControlScopeRef,
    structural_original: crate::HdfsExecutionHandle,
}
impl Shim {
    pub(in crate::grpc) fn bind_financial_response_headers(
        &self,
        binding: &tonic::transport::server::NativeRawJobStreamBinding,
        control: &crate::grpc::raw_control::RawControl,
    ) -> Result<(), NativeCurrentReadError> {
        if !control.is_same_fixture_original(&self.structural_original)
            || !self
                .runtime
                .raw_header_fixture_registered_stream(binding.stream_id())
        {
            return Err(NativeCurrentReadError);
        }
        let outer = self.outer.upgrade().ok_or(NativeCurrentReadError)?;
        let actual = outer
            .origin
            .lock()
            .map_err(|_| NativeCurrentReadError)?
            .clone()
            .ok_or(NativeCurrentReadError)?;
        if !actual.is_same_connection(binding.origin()) {
            return Err(NativeCurrentReadError);
        }
        let scope = control.source();
        let mut slot = self
            .response_headers
            .lock()
            .map_err(|_| NativeCurrentReadError)?;
        if slot.is_some() {
            return Err(NativeCurrentReadError);
        }
        unsafe {
            binding.install_process_response_header_scope(&actual, &scope, &self.structural)?;
        }
        *slot = Some((binding.stream_id(), scope, control.clone()));
        Ok(())
    }
    pub(in crate::grpc) fn release_financial_response_headers(&self) {
        let outside = self.response_headers.lock().unwrap().take();
        drop(outside); // erase strong scope, THEN consume typed outside owner
    }
}
unsafe impl NativeCurrentReadResolver for Shim {
    fn before_frame(&self, _: &[u8; 9]) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        Ok(None)
    }
    fn before_frame_on_server(
        &self,
        lane: NativeServerLane,
        _: &[u8; 9],
    ) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        if lane == NativeServerLane::Control {
            Ok(None)
        } else {
            Err(NativeCurrentReadError)
        }
    }
    fn expected_write_scope_on_server(
        &self,
        lane: NativeServerLane,
        _id: u32,
    ) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        if lane == NativeServerLane::Control {
            Ok(None)
        } else {
            Err(NativeCurrentReadError)
        }
    }
    fn expected_header_write_scope_on_server(
        &self,
        lane: NativeServerLane,
        id: u32,
    ) -> Result<Option<ScopeRef>, NativeCurrentReadError> {
        if lane == NativeServerLane::Control {
            let slot = self
                .response_headers
                .lock()
                .map_err(|_| NativeCurrentReadError)?;
            Ok(slot
                .as_ref()
                .filter(|(stream, _, _)| *stream == id)
                .map(|(_, scope, _)| scope.clone()))
        } else {
            Err(NativeCurrentReadError)
        }
    }
    fn server_connection_origin(
        &self,
        lane: NativeServerLane,
        origin: NativeConnectionOrigin,
    ) -> Result<(), NativeCurrentReadError> {
        if lane != NativeServerLane::Control || self.structural_original.check_current().is_err() {
            return Err(NativeCurrentReadError);
        }
        let capacities = origin
            .known_stream_and_frame_capacities_4_8()
            .map_err(|_| NativeCurrentReadError)?;
        assert!([0, 4, 8].contains(&capacities.0) && [0, 4, 8].contains(&capacities.1));
        let installed = origin
            .try_install_known_stream_and_frame_base_4_8(&self.structural)
            .map_err(|_| NativeCurrentReadError)?;
        assert_eq!(installed, capacities);
        self.outer
            .upgrade()
            .ok_or(NativeCurrentReadError)?
            .capture(lane, origin)
    }
    fn raw_message_kind_on_server(
        &self,
        lane: NativeServerLane,
        stream: u32,
    ) -> Result<Option<NativeRawPrefixKind>, NativeCurrentReadError> {
        NativeCurrentReadResolver::raw_message_kind_on_server(self.runtime.as_ref(), lane, stream)
    }
    fn adopt_raw_staging_on_server(
        &self,
        lane: NativeServerLane,
        proof: &NativeRawReadStageProof,
    ) -> Result<Option<NativeRawStagePriorCustody>, NativeCurrentReadError> {
        if lane != NativeServerLane::Control {
            return Err(NativeCurrentReadError);
        }
        let outer = self.outer.upgrade().ok_or(NativeCurrentReadError)?;
        let origin = outer
            .origin
            .lock()
            .map_err(|_| NativeCurrentReadError)?
            .clone()
            .ok_or(NativeCurrentReadError)?;
        if !proof.is_same_connection(&origin)
            || proof.requested_layout() != NativeConnectionOrigin::raw_read_stage_requested_layout()
            || proof.fixed_ipc_bytes() != NativeConnectionOrigin::raw_read_stage_fixed_ipc_bytes()
        {
            return Err(NativeCurrentReadError);
        }
        let charge = self
            .stage
            .lock()
            .map_err(|_| NativeCurrentReadError)?
            .take()
            .ok_or(NativeCurrentReadError)?;
        // Actual genuine Node.bootstrap reserve was committed BEFORE the real
        // source controller constructor. This local charge has no Node/Runtime
        // backedge; the real source consuming-unboxes before returning it.
        unsafe {
            NativeRawStagePriorCustody::from_local_source_checked_metadata_header_original(
                proof,
                self.header,
                1,
                charge,
            )
            .map(Some)
        }
    }
    fn prepare_raw_prefix_on_server(
        &self,
        lane: NativeServerLane,
        stream: u32,
        kind: NativeRawPrefixKind,
        prefix: &[u8],
    ) -> Result<NativeRawPrefixScope, NativeCurrentReadError> {
        if lane != NativeServerLane::Control || kind != NativeRawPrefixKind::Request {
            return Err(NativeCurrentReadError);
        }
        let decoded = wire::Prefix::decode(prefix).map_err(|_| NativeCurrentReadError)?;
        if decoded.request == 9 {
            self.control.attempts9.fetch_add(1, Ordering::AcqRel);
        }
        let prefix: &[u8; wire::PREFIX_BYTES] =
            prefix.try_into().map_err(|_| NativeCurrentReadError)?;
        match self.runtime.prepare_raw_request_on_stream(stream, prefix) {
            Ok(crate::job::request_registration::PreparedRawRequest::Bound(scope)) => {
                if decoded.request == 1 && self.wrong_invoice {
                    *self.a_scope.lock().map_err(|_| NativeCurrentReadError)? = Some(scope.clone());
                }
                if decoded.request == 2 && self.wrong_invoice {
                    return Ok(NativeRawPrefixScope::Bound(
                        self.a_scope
                            .lock()
                            .map_err(|_| NativeCurrentReadError)?
                            .as_ref()
                            .ok_or(NativeCurrentReadError)?
                            .clone(),
                    ));
                }
                Ok(NativeRawPrefixScope::Bound(scope))
            }
            Ok(crate::job::request_registration::PreparedRawRequest::RegisteredOrdinary) => {
                Ok(NativeRawPrefixScope::RegisteredOrdinary)
            }
            Ok(crate::job::request_registration::PreparedRawRequest::KnownEnded) => {
                Err(NativeCurrentReadError)
            }
            Err(RequestAuthorityError::Busy) => {
                assert_eq!(decoded.request, 9);
                self.control.busy.store(true, Ordering::Release);
                if self.control.inside {
                    let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
                    while !self.runtime.test_actual_raw_known_completed("job-a", 8) {
                        assert!(
                            std::time::Instant::now() < until,
                            "actual prior request8 did not validate inside prepare9"
                        );
                        std::thread::yield_now();
                    }
                }
                Ok(NativeRawPrefixScope::SourcePending)
            }
            Err(_) => {
                self.control.errors.fetch_add(1, Ordering::AcqRel);
                Err(NativeCurrentReadError)
            }
        }
    }
    fn check_raw_message_current_on_server(
        &self,
        lane: NativeServerLane,
        stream: u32,
        kind: NativeRawPrefixKind,
        prefix: &[u8],
        expected: Option<&ScopeRef>,
    ) -> Result<(), NativeCurrentReadError> {
        NativeCurrentReadResolver::check_raw_message_current_on_server(
            self.runtime.as_ref(),
            lane,
            stream,
            kind,
            prefix,
            expected,
        )
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Exec;
impl<F> hyper::rt::Executor<F> for Exec
where
    F: Future + Send + 'static,
    F::Output: Send,
{
    fn execute(&self, future: F) {
        tokio::spawn(future);
    }
}
pub(crate) struct Io<T> {
    inner: T,
    step: usize,
    pending: bool,
}
impl<T: tokio::io::AsyncRead + Unpin> hyper::rt::Read for Io<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        mut cursor: hyper::rt::ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        if self.pending {
            self.pending = false;
            cx.waker().wake_by_ref();
            return Poll::Pending;
        }
        self.pending = true;
        let n = cursor.remaining().min(self.step);
        // Actual Tokio IO initializes exactly the reported suffix. No synthetic
        // bytes or fake grpc/prefix payload is returned by this Pending shim.
        let mut buffer = tokio::io::ReadBuf::uninit(unsafe { &mut cursor.as_mut()[..n] });
        match tokio::io::AsyncRead::poll_read(Pin::new(&mut self.inner), cx, &mut buffer) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
            Poll::Ready(Ok(())) => {
                let n = buffer.filled().len();
                unsafe { cursor.advance(n) };
                Poll::Ready(Ok(()))
            }
        }
    }
}
impl<T: tokio::io::AsyncWrite + Unpin> hyper::rt::Write for Io<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        tokio::io::AsyncWrite::poll_write(Pin::new(&mut self.inner), cx, bytes)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        tokio::io::AsyncWrite::poll_flush(Pin::new(&mut self.inner), cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        tokio::io::AsyncWrite::poll_shutdown(Pin::new(&mut self.inner), cx)
    }
}
struct Monitor<F> {
    inner: F,
    control: Arc<Control>,
}
impl<F: Future> Future for Monitor<F> {
    type Output = F::Output;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = unsafe { self.get_unchecked_mut() };
        let result = unsafe { Pin::new_unchecked(&mut this.inner) }.poll(cx);
        if result.is_pending() && this.control.busy.load(Ordering::Acquire) {
            this.control.saw_pending.store(true, Ordering::Release);
        }
        result
    }
}
pub(crate) struct Input(pub(crate) tokio::sync::mpsc::Receiver<Bytes>);
impl Body for Input {
    type Data = Bytes;
    type Error = Infallible;
    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Bytes>, Infallible>>> {
        self.0
            .poll_recv(cx)
            .map(|next| next.map(|bytes| Ok(http_body::Frame::data(bytes))))
    }
}
struct Empty;
impl Body for Empty {
    type Data = Bytes;
    type Error = Infallible;
    fn poll_frame(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Bytes>, Infallible>>> {
        Poll::Ready(None)
    }
    fn is_end_stream(&self) -> bool {
        true
    }
}
async fn send_chunks(sender: &tokio::sync::mpsc::Sender<Bytes>, bytes: &[u8], fragmented: bool) {
    if !fragmented {
        sender.send(Bytes::copy_from_slice(bytes)).await.unwrap();
        return;
    }
    // Literal grpc5/prefix256 cross actual physical H2 DATA frames. Source IO
    // also independently yields Pending and fragments these real reads.
    let mut at = 0;
    for n in [2, 1, 13, 47, 101, 3, 179, 31, 211, 4096] {
        if at == bytes.len() {
            break;
        }
        let end = (at + n).min(bytes.len());
        sender
            .send(Bytes::copy_from_slice(&bytes[at..end]))
            .await
            .unwrap();
        at = end;
    }
    if at < bytes.len() {
        sender
            .send(Bytes::copy_from_slice(&bytes[at..]))
            .await
            .unwrap();
    }
}
pub(crate) type FinancialHookParts = (
    NativeCurrentReadHook,
    Arc<Outer>,
    Arc<Shim>,
    StructuralKeeper,
    (usize, usize, bool),
);
fn source_fixture(
    fixture: &Arc<ReaderJoinFixture>,
    control: Arc<Control>,
    wrong: bool,
) -> FinancialHookParts {
    let outer = Arc::new(Outer {
        origin: Mutex::new(None),
    });
    let sink: Arc<dyn NativeServerOriginSink> = outer.clone();
    fixture
        .runtime
        .set_native_origin_sink(Arc::downgrade(&sink))
        .unwrap();
    drop(sink);
    // Real source controller and its actual affine owner are paid first from
    // the SAME actual predecoded ordinal1 bank. No test allowance/scope is made.
    let layout = NativeConnectionOrigin::raw_read_stage_requested_layout();
    let live = layout.size() + Layout::new::<StageOwner>().size();
    let payment = fixture
        .bank
        .reserve(
            Layout::from_size_align(
                live,
                layout.align().max(Layout::new::<StageOwner>().align()),
            )
            .unwrap(),
            NativeConnectionOrigin::raw_read_stage_fixed_ipc_bytes(),
        )
        .unwrap();
    let stage = unsafe {
        Charge::from_prepaid_owner(Box::new(StageOwner {
            payment: ManuallyDrop::new(Some(payment)),
        }))
    };
    let (structural_keeper, structural) = StructuralKeeper::new(&fixture.bank);
    let bank_before_transport = fixture.bank.observed_source_subloans();
    let shim = Arc::new(Shim {
        runtime: fixture.runtime.clone(),
        outer: Arc::downgrade(&outer),
        control: control.clone(),
        header: fixture.header_sha,
        stage: Mutex::new(Some(stage)),
        wrong_invoice: wrong,
        a_scope: Mutex::new(None),
        response_headers: Mutex::new(None),
        structural,
        structural_original: fixture.handle_a.clone(),
    });
    let erased: Arc<dyn NativeCurrentReadResolver> = shim.clone();
    let hook = unsafe { NativeCurrentReadHook::from_existing_control_registry(erased) };

    (hook, outer, shim, structural_keeper, bank_before_transport)
}
pub(crate) fn financial_hook(fixture: &Arc<ReaderJoinFixture>) -> FinancialHookParts {
    source_fixture(
        fixture,
        Arc::new(Control::new(false, fixture.handle_b.clone())),
        false,
    )
}
pub(crate) fn finish_financial_hook(outer: Arc<Outer>, shim: Arc<Shim>, keeper: StructuralKeeper) {
    drop(outer.origin.lock().unwrap().take());
    drop(shim);
    keeper.retire();
    drop(outer);
}
pub(crate) fn io<T>(inner: T, step: usize) -> Io<T> {
    Io {
        inner,
        step,
        pending: false,
    }
}

async fn case(inside: bool, fragmented: bool, wrong: bool, unknown: bool) {
    let fixture = Arc::new(ReaderJoinFixture::new());
    let control = Arc::new(Control::new(inside, fixture.handle_b.clone()));
    *CONTROL.lock().unwrap() = Some(control.clone());
    let (hook, outer, shim, structural_keeper, bank_before_transport) =
        source_fixture(&fixture, control.clone(), wrong);
    let (client_io, server_io) = tokio::io::duplex(256 * 1024);
    let (done_tx, done_rx) = tokio::sync::oneshot::channel();
    let done = Arc::new(Mutex::new(Some(done_tx)));
    let (bound_tx, bound_rx) = tokio::sync::oneshot::channel();
    let bound = Arc::new(Mutex::new(Some(bound_tx)));
    let service_fixture = fixture.clone();
    let service_done = done.clone();
    let service = hyper::service::service_fn(move |request: hyper::Request<Incoming>| {
        let fixture = service_fixture.clone();
        let done = service_done.clone();
        let bound = bound.clone();
        async move {
            let binding = request
                .body()
                .native_raw_job_stream_binding()
                .expect("actual literal raw RunJobs stream binding");
            fixture
                .runtime
                .bind_raw_job_channel(binding.origin(), binding.stream_id(), 1)
                .unwrap();
            binding.notify_raw_read_ready().unwrap();
            let payment = fixture
                .bank
                .reserve(RawRequestReader::requested_layout(), 5 + wire::PREFIX_BYTES)
                .unwrap();
            let mut reader = RawRequestReader::new_source_control(
                request.into_body(),
                fixture.runtime.clone(),
                1,
                payment.into(),
            );
            let mut seen = Vec::new();
            let mut originals = None;
            let result = async {
                for index in 0..5 {
                    let Some(request) = reader.next_request().await? else {
                        return Err(ReadError::Closed);
                    };
                    match request {
                        VerifiedRequest::Native { request, original } => {
                            let n = request.request().request;
                            if n == 2 {
                                assert!(original.belongs_to(&fixture.handle_b));
                            } else {
                                assert!(original.belongs_to(&fixture.handle_a));
                            }
                            seen.push(n);
                            drop(request);
                            drop(original);
                            if index == 0 {
                                originals = Some(fixture.bind_component_record_a());
                                if let Some(bound) = bound.lock().unwrap().take() {
                                    let _ = bound.send(());
                                }
                            }
                        }
                        VerifiedRequest::Ordinary(request) => {
                            assert_eq!(request.request, 7);
                            seen.push(7);
                        }
                        VerifiedRequest::KnownEnded(_) => return Err(ReadError::Authority),
                    }
                }
                Ok(seen)
            }
            .await;
            drop(reader);
            fixture.remove_component_record_a();
            if let Some(done) = done.lock().unwrap().take() {
                let _ = done.send((result, originals.take()));
            }
            Ok::<_, Infallible>(hyper::Response::new(Empty))
        }
    });
    let mut builder = hyper::server::conn::http2::Builder::new(Exec);
    builder.native_current_read_hook(hook);
    let server = builder.serve_connection(
        Io {
            inner: server_io,
            step: if fragmented { 11 } else { 4096 },
            pending: false,
        },
        service,
    );
    // serve_connection clones the hook into the real driver. Retire this
    // separate configuration owner before waiting on the source last alias.
    drop(builder);
    let monitored = Monitor {
        inner: server,
        control: control.clone(),
    };
    let server_task = tokio::spawn(monitored);
    let (mut client, connection) = hyper::client::conn::http2::Builder::new(Exec)
        .handshake(Io {
            inner: client_io,
            step: 4096,
            pending: false,
        })
        .await
        .unwrap();
    let driver = tokio::spawn(connection);
    let (sender, receiver) = tokio::sync::mpsc::channel(16);
    let request = hyper::Request::builder()
        .method("POST")
        .uri("http://fixture/prisena.format_worker.v2.ControlLane/RunJobs")
        .header("content-type", "application/grpc")
        .header("x-prisena-job-channel-source-mode", "raw-v1")
        .body(Input(receiver))
        .unwrap();
    let client_task = tokio::spawn(async move {
        let result = client.send_request(request).await;
        drop(client);
        result
    });
    if unknown {
        send_chunks(&sender, &fixture.wrong_role, fragmented).await;
    } else {
        send_chunks(&sender, &fixture.phase_one, fragmented).await;
    }
    if !unknown && !wrong {
        tokio::time::timeout(std::time::Duration::from_secs(3), bound_rx)
            .await
            .unwrap()
            .unwrap();
        send_chunks(&sender, &fixture.phase_two, fragmented).await;
    }
    drop(sender);
    let (result, originals) = tokio::time::timeout(std::time::Duration::from_secs(5), done_rx)
        .await
        .expect("actual Reader completion")
        .expect("actual service must report its result");
    if unknown {
        assert!(result.is_err());
        assert!(control.errors.load(Ordering::Acquire) > 0);
        assert_eq!(control.native_bodies.load(Ordering::Acquire), 0);
        assert_eq!(control.ordinary_bodies.load(Ordering::Acquire), 0);
    } else if wrong {
        assert!(result.is_err());
        assert_eq!(
            control.b_bodies.load(Ordering::Acquire),
            0,
            "foreign invoice refused before B application body ctor/copy/DTO"
        );
    } else {
        assert_eq!(result.unwrap(), [1, 2, 7, 8, 9]);
        assert!(control.busy.load(Ordering::Acquire));
        assert!(control.attempts9.load(Ordering::Acquire) >= 2);
        assert_eq!(control.native_bodies.load(Ordering::Acquire), 4);
        assert_eq!(control.b_bodies.load(Ordering::Acquire), 1);
        assert_eq!(control.ordinary_bodies.load(Ordering::Acquire), 1);
    }
    let response = tokio::time::timeout(std::time::Duration::from_secs(3), client_task)
        .await
        .unwrap()
        .unwrap();
    if !unknown && !wrong {
        assert!(response.is_ok());
    }
    drop(response);
    driver.abort();
    let _ = driver.await;
    server_task.abort();
    let _ = server_task.await;
    // Both real connection drivers have joined; retain their actual Inner only
    // through the independently captured SAME origin while arming System proof.
    let (capacities, allocations) = outer
        .origin
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .known_stream_and_frame_source_allocations_4_8()
        .unwrap();
    assert!(capacities.into_iter().all(|n| n == 4 || n == 8));
    let expected = outer
        .origin
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .known_stream_and_frame_source_fee_owners_4_8()
        .unwrap();
    assert_ne!(
        expected[0], expected[1],
        "two actually distinct live fee-owner Boxes, never monetary family tags"
    );
    {
        let _watch =
            crate::hdfs_execution::tests::sender_deallocation::watch_exact_four(allocations);
        PHYSICAL_CREDIT.with(|slot| slot.set(Some((expected, [0, 0]))));
        let _reset = PhysicalCreditReset;
        drop(outer.origin.lock().unwrap().take());
        drop(shim);
        assert!(crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(0));
        assert!(crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(1));
        PHYSICAL_CREDIT.with(|slot| assert_eq!(slot.get().unwrap().1, [1, 1]));
    }
    {
        let arc = structural_keeper.arc_observation();
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_exact_four([arc; 4]);
        PHYSICAL_CREDIT
            .with(|slot| slot.set(Some(([structural_scope_layout().size(), 0], [0, 0]))));
        crate::hdfs_bootstrap::set_subloan_credit_observer(Some(before_scope_shell_credit));
        let _reset = PhysicalCreditReset;
        structural_keeper.retire();
        PHYSICAL_CREDIT.with(|slot| assert_eq!(slot.get().unwrap().1, [1, 0]));
    }
    if let Some((mut event, cancellation)) = originals {
        assert!(
            event.try_retire(),
            "actual transport join must release every event scope alias"
        );
        drop(event);
        drop(cancellation);
    }
    assert!(!fixture.bank.observed_source_subloans().2);
    assert!(fixture.bank.observed_source_subloans().0 < bank_before_transport.0);
    assert!(!fixture.handle_a.usage().fault && !fixture.handle_b.usage().fault);
    drop(outer);
    *CONTROL.lock().unwrap() = None;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_h2_incoming_reader_joins_a_b_ordinary_a_with_both_source_pending_orders() {
    let _serial = SERIAL.lock().await;
    case(true, false, false, false).await;
    case(false, true, false, false).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_h2_incoming_reader_refuses_foreign_invoice_and_unknown_role_before_body_copy() {
    let _serial = SERIAL.lock().await;
    case(false, true, true, false).await;
    case(false, true, false, true).await;
}
