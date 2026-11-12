//! Existing Bulk routes with original-owned native input/output. Native unary
//! bytes never enter Prost, ordinary Status construction or Body::new. The
//! ordinary branch retains the generated Bulk middleware and public semantics.
use super::{BulkService, SharedState};
use crate::{
    job::native_retained::{NativeProjectionJoined, NativeProjectionWork, NativeResultPin},
    payload::SharedResultBytes,
    retained_current::{Error, NativeCallSource, NativeRetainedCodec, codec},
};
use bytes::{
    Buf, BytesMut,
    native_funding::{IpcCharge, IpcSubshare},
};
use http_body::{Body as HttpBody, Frame, SizeHint};
use hyper::body::Incoming;
use prisena_format_plugin_contract::grpc_wire::bulk_lane_server::BulkLaneServer;
use sha2::{Digest, Sha256};
use std::{
    alloc::Layout,
    future::Future,
    mem::ManuallyDrop,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};
use tonic::{
    body::Body,
    codegen::{
        Service,
        http::{self, Request, Response},
    },
    transport::server::{
        NativeCurrentReadBinding, NativeRawBodyData, NativeRawFrameOwner, OrdinaryGrpcMiddleware,
        ordinary_grpc_service,
    },
};
type Ordinary = OrdinaryGrpcMiddleware<BulkLaneServer<BulkService>>;
type OrdinaryFuture = <Ordinary as Service<Request<Body>>>::Future;
type OrdinaryError = <Ordinary as Service<Request<Body>>>::Error;
#[derive(Clone)]
pub(super) struct NativeBulkRouter {
    shared: Arc<SharedState>,
    ordinary: Ordinary,
}
impl NativeBulkRouter {
    pub(super) fn new(shared: Arc<SharedState>, ordinary: BulkLaneServer<BulkService>) -> Self {
        Self {
            shared,
            ordinary: ordinary_grpc_service(ordinary, None),
        }
    }
    pub(crate) fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
}
pub(super) enum BulkFuture {
    Ordinary(OrdinaryFuture),
    Native(NativeCall),
    Closed(Option<Response<NativeBody>>),
}
impl Future for BulkFuture {
    type Output = Result<Response<NativeBody>, OrdinaryError>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match unsafe { self.get_unchecked_mut() } {
            Self::Ordinary(future) => {
                unsafe { Pin::new_unchecked(future) }
                    .poll(cx)
                    .map(|result| {
                        result.map(|response| {
                            response.map(|body| NativeBody::Ordinary(Body::new(body)))
                        })
                    })
            }
            Self::Native(future) => unsafe { Pin::new_unchecked(future) }.poll(cx).map(Ok),
            Self::Closed(response) => {
                Poll::Ready(Ok(response.take().expect("single retained refusal")))
            }
        }
    }
}
impl Service<Request<Incoming>> for NativeBulkRouter {
    type Response = Response<NativeBody>;
    type Error = OrdinaryError;
    type Future = BulkFuture;
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        <Ordinary as Service<Request<Body>>>::poll_ready(&mut self.ordinary, cx)
    }
    fn call(&mut self, request: Request<Incoming>) -> Self::Future {
        let Some(binding) = request.body().native_current_read_binding() else {
            return BulkFuture::Ordinary(self.ordinary.call(request.map(Body::new)));
        };
        let scope = binding.physical_scope();
        let codec = match request.uri().path() {
            "/prisena.format_worker.v2.BulkLane/ProjectRetained" => NativeRetainedCodec::Projection,
            "/prisena.format_worker.v2.BulkLane/FetchResult" => NativeRetainedCodec::FetchResult,
            _ => return BulkFuture::Closed(Some(refusal(&scope))),
        };
        if request.method() != http::Method::POST
            || request
                .headers()
                .get(http::header::CONTENT_TYPE)
                .is_none_or(|value| value.as_bytes() != b"application/grpc")
        {
            return BulkFuture::Closed(Some(refusal(&scope)));
        }
        let source = match self.shared.jobs.native_retained_route(&scope, codec) {
            Ok(source) => source,
            Err(_) => return BulkFuture::Closed(Some(refusal(&scope))),
        };
        let future = NativeCall::new(self.shared.clone(), request.into_body(), binding, source);
        match future {
            Ok(future) => BulkFuture::Native(future),
            Err(_) => BulkFuture::Closed(Some(refusal(&scope))),
        }
    }
}
/// Exact service Future work, independently paid before its by-value native
/// construction. The existing Hyper stream task owns it; no extra task/queue.
pub(super) struct NativeCall {
    shared: Arc<SharedState>,
    input: Option<Incoming>,
    binding: NativeCurrentReadBinding,
    source: NativeCallSource,
    header: [u8; 5],
    header_read: usize,
    raw: Option<BytesMut>,
    expected: usize,
    callback: Option<tokio::task::JoinHandle<NativeProjectionJoined>>,
    finished: bool,
    payment: ManuallyDrop<Option<crate::RetainedProjectionFutureLoan>>,
}
fn make_projection(
    work: NativeProjectionWork,
) -> impl FnOnce() -> NativeProjectionJoined + Send + 'static {
    move || work.run()
}
pub(crate) fn blocking_layouts() -> tokio::native_current_funding::NativeBlockingTaskLayouts {
    fn quote<F>(
        _: fn(NativeProjectionWork) -> F,
    ) -> tokio::native_current_funding::NativeBlockingTaskLayouts
    where
        F: FnOnce() -> NativeProjectionJoined + Send + 'static,
    {
        tokio::native_current_funding::blocking_task_requested_layouts::<F, NativeProjectionJoined>(
        )
    }
    quote(make_projection)
}
impl NativeCall {
    pub(crate) fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
    fn new(
        shared: Arc<SharedState>,
        input: Incoming,
        binding: NativeCurrentReadBinding,
        source: NativeCallSource,
    ) -> Result<Self, Error> {
        source.check_live()?;
        let expected =
            usize::try_from(source.frame()?.encoded_request_bytes).map_err(|_| Error::Capacity)?;
        if expected > prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES {
            return Err(Error::Capacity);
        }
        let payment = source.reserve(Self::requested_layout(), 5)?;
        let shares = [IpcSubshare {
            layout_index: 0,
            bytes: expected,
        }];
        let raw = BytesMut::try_with_native_capacity_request(
            expected,
            &source.scope,
            IpcCharge::Subshares(&shares),
        )
        .map_err(|_| Error::Capacity)?;
        Ok(Self {
            shared,
            input: Some(input),
            binding,
            source,
            header: [0; 5],
            header_read: 0,
            raw: Some(raw),
            expected,
            callback: None,
            finished: false,
            payment: ManuallyDrop::new(Some(payment)),
        })
    }
    fn fail(&mut self) -> Response<NativeBody> {
        self.source.cancellation.cancel();
        self.finished = true;
        refusal(&self.source.scope)
    }
    fn read_input(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        loop {
            self.source.check_live()?;
            let body = self.input.as_mut().ok_or(Error::RawBody)?;
            let frame = match Pin::new(body).poll_frame(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(None) => {
                    if self.header_read != 5
                        || self
                            .raw
                            .as_ref()
                            .is_none_or(|raw| raw.len() != self.expected)
                    {
                        return Poll::Ready(Err(Error::RawBody));
                    }
                    self.input = None;
                    return Poll::Ready(Ok(()));
                }
                Poll::Ready(Some(Err(_))) => return Poll::Ready(Err(Error::RawBody)),
                Poll::Ready(Some(Ok(frame))) => frame,
            };
            let mut data = frame.into_data().map_err(|_| Error::RawBody)?;
            if !data.has_only_native_scope(&self.source.scope) {
                return Poll::Ready(Err(Error::Identity));
            }
            while data.has_remaining() {
                if self.header_read < 5 {
                    let n = (5 - self.header_read).min(data.remaining());
                    self.header[self.header_read..self.header_read + n]
                        .copy_from_slice(&data.chunk()[..n]);
                    self.header_read += n;
                    data.advance(n);
                    if self.header_read == 5
                        && (self.header[0] != 0
                            || u32::from_be_bytes(
                                self.header[1..5].try_into().map_err(|_| Error::RawBody)?,
                            ) as usize
                                != self.expected)
                    {
                        return Poll::Ready(Err(Error::RawBody));
                    }
                } else {
                    let raw = self.raw.as_mut().ok_or(Error::RawBody)?;
                    if data.remaining() > self.expected.saturating_sub(raw.len()) {
                        return Poll::Ready(Err(Error::RawBody));
                    }
                    raw.extend_from_slice(data.chunk());
                    let n = data.chunk().len();
                    data.advance(n);
                }
            }
        }
    }
    fn ready_body(
        &mut self,
        bytes: SharedResultBytes,
        pin: Option<NativeResultPin>,
    ) -> Result<Response<NativeBody>, Error> {
        // Digest work, exact response shell, per-frame envelopes and HeaderMap
        // all use only the SAME prior finite future, after producer closure.
        let body = NativeOutput::new(&self.source, bytes, pin)?;
        let mut response = Response::new(NativeBody::Native(body));
        *response.headers_mut() = headers(&self.source.scope, false)?;
        self.finished = true;
        Ok(response)
    }
}
impl Future for NativeCall {
    type Output = Response<NativeBody>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // No self-referential field. The fixed JoinHandle and Incoming remain
        // in place; this future is never moved by the enclosing router Future.
        let this = unsafe { self.get_unchecked_mut() };
        if this.finished {
            return Poll::Ready(refusal(&this.source.scope));
        }
        if let Some(callback) = this.callback.as_mut() {
            let joined = match Pin::new(callback).poll(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(_)) => {
                    this.source.poison();
                    return Poll::Ready(this.fail());
                }
                Poll::Ready(Ok(joined)) => joined,
            };
            this.callback = None;
            let NativeProjectionJoined { payload, mut pin } = joined;
            if let Some(pin) = pin.as_mut() {
                pin.joined_callback();
            }
            match payload {
                Ok(payload)
                    if this
                        .shared
                        .jobs
                        .check_native_retained_source(&this.source, true)
                        .is_ok() =>
                {
                    // Canonical current payload: this conversion only MOVES its
                    // existing owner and never builds a Vec/Arc replacement.
                    return Poll::Ready(match this.ready_body(payload.into_shared(), pin) {
                        Ok(response) => response,
                        Err(_) => this.fail(),
                    });
                }
                _ => return Poll::Ready(this.fail()),
            }
        }
        match this.read_input(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(_)) => return Poll::Ready(this.fail()),
            Poll::Ready(Ok(())) => {}
        }
        let raw = this.raw.as_ref().expect("actual raw unary input");
        if this.binding.before_raw_message(raw).is_err() {
            return Poll::Ready(this.fail());
        }
        // Exact raw extent/SHA was validated by the real source hook before
        // the closed borrowed decoder. Its view creates no owned DTO/error.
        let working = match this.source.reserve(codec::validation_layout(), 0) {
            Ok(working) => working,
            Err(_) => return Poll::Ready(this.fail()),
        };
        let view = match codec::decode(raw, this.source.codec) {
            Ok(view) => view,
            Err(_) => return Poll::Ready(this.fail()),
        };
        match this.source.codec {
            NativeRetainedCodec::FetchResult => {
                let mut fetch = match this
                    .shared
                    .jobs
                    .begin_native_retained_fetch(&this.source, &view)
                {
                    Ok(fetch) => fetch,
                    Err(_) => return Poll::Ready(this.fail()),
                };
                drop(working);
                drop(this.raw.take());
                let bytes = fetch.bytes.take().expect("actual original result");
                fetch.close_producer();
                let pin = fetch.pin.take();
                drop(fetch);
                Poll::Ready(match this.ready_body(bytes, pin) {
                    Ok(response) => response,
                    Err(_) => this.fail(),
                })
            }
            NativeRetainedCodec::Projection => {
                let work = match this
                    .shared
                    .jobs
                    .begin_native_retained_projection(&this.source, &view)
                {
                    Ok(work) => work,
                    Err(_) => return Poll::Ready(this.fail()),
                };
                drop(working);
                drop(this.raw.take());
                // Replaces the ordinary RPC's one blocking callback role. The
                // fixed source refuses cold/full queues before Task ctor.
                match unsafe {
                    tokio::native_current_funding::spawn_blocking_native(
                        make_projection(work),
                        &this.source.scope,
                        IpcCharge::Control,
                    )
                } {
                    Ok(callback) => {
                        this.callback = Some(callback);
                        cx.waker().wake_by_ref();
                        Poll::Pending
                    }
                    Err((_, work)) => {
                        drop(work);
                        Poll::Ready(this.fail())
                    }
                }
            }
        }
    }
}
impl Drop for NativeCall {
    fn drop(&mut self) {
        if !self.finished {
            self.source.cancellation.cancel();
        }
        if let Some(callback) = self.callback.take() {
            // The SAME pending node continues true Join on the existing raw
            // channel cadence. HTTP reset cannot detach/abandon this callback.
            self.shared
                .jobs
                .park_native_retained_join(&self.source, callback);
        }
        drop(self.input.take());
        drop(self.raw.take());
        if std::thread::panicking() {
            self.source.poison();
        }
        drop(unsafe { ManuallyDrop::take(&mut self.payment) });
    }
}
fn headers(
    scope: &bytes::native_funding::ScopeRef,
    failed: bool,
) -> Result<http::HeaderMap, Error> {
    let mut headers =
        http::HeaderMap::try_with_native_capacity(2, 0, scope).map_err(|_| Error::Capacity)?;
    headers
        .try_insert_native(
            http::header::CONTENT_TYPE,
            http::HeaderValue::from_static("application/grpc"),
            scope,
        )
        .map_err(|_| Error::Capacity)?;
    if failed {
        insert_status_header(&mut headers, scope, "9")?;
    }
    Ok(headers)
}

fn insert_status_header(
    headers: &mut http::HeaderMap,
    scope: &bytes::native_funding::ScopeRef,
    status: &'static str,
) -> Result<(), Error> {
    let name = crate::retained_current::GRPC_STATUS_NAME;
    let name = http::header::HeaderName::try_from_native_lowercase_bytes_request(
        name,
        scope,
        IpcCharge::Subshares(&[IpcSubshare {
            layout_index: 0,
            bytes: name.len(),
        }]),
    )
    .map_err(|_| Error::Capacity)?;
    headers
        .try_insert_native(name, http::HeaderValue::from_static(status), scope)
        .map_err(|_| Error::Capacity)?;
    Ok(())
}
fn refusal(scope: &bytes::native_funding::ScopeRef) -> Response<NativeBody> {
    let mut response = Response::new(NativeBody::Empty);
    if let Ok(headers) = headers(scope, true) {
        *response.headers_mut() = headers;
    }
    response
}
pub(super) enum NativeBody {
    Ordinary(Body),
    Native(NativeOutput),
    Empty,
}
impl HttpBody for NativeBody {
    type Data = NativeRawBodyData;
    type Error = tonic::Status;
    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        match unsafe { self.get_unchecked_mut() } {
            Self::Ordinary(body) => Pin::new(body).poll_frame(cx).map(|frame| {
                frame.map(|frame| frame.map(|frame| frame.map_data(NativeRawBodyData::ordinary)))
            }),
            Self::Native(body) => Pin::new(body).poll_frame(cx),
            Self::Empty => Poll::Ready(None),
        }
    }
    fn is_end_stream(&self) -> bool {
        match self {
            Self::Ordinary(body) => body.is_end_stream(),
            Self::Native(body) => body.is_end_stream(),
            Self::Empty => true,
        }
    }
    fn size_hint(&self) -> SizeHint {
        match self {
            Self::Ordinary(body) => body.size_hint(),
            _ => SizeHint::new(),
        }
    }
}
struct OutputState {
    source: NativeCallSource,
    bytes: Option<SharedResultBytes>,
    pin: Option<NativeResultPin>,
    offset: usize,
    ordinal: u32,
    sha: [u8; 32],
    sent: bool,
    trailers: bool,
    failed: bool,
}
pub(super) struct NativeOutput {
    state: Option<Box<OutputState>>,
    payment: ManuallyDrop<Option<crate::RetainedProjectionFutureLoan>>,
}
impl NativeOutput {
    pub(crate) fn requested_layout() -> Layout {
        Layout::new::<OutputState>()
    }
    fn new(
        source: &NativeCallSource,
        bytes: SharedResultBytes,
        pin: Option<NativeResultPin>,
    ) -> Result<Self, Error> {
        let payment = source.reserve(Self::requested_layout(), 0)?;
        let work = source.reserve(Layout::new::<Sha256>(), 0)?;
        let sha = Sha256::digest(bytes.as_slice()).into();
        drop(work);
        Ok(Self {
            state: Some(Box::new(OutputState {
                source: source.clone(),
                bytes: Some(bytes),
                pin,
                offset: 0,
                ordinal: 0,
                sha,
                sent: false,
                trailers: false,
                failed: false,
            })),
            payment: ManuallyDrop::new(Some(payment)),
        })
    }
}
impl HttpBody for NativeOutput {
    type Data = NativeRawBodyData;
    type Error = tonic::Status;
    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let state = self.state.as_mut().expect("actual response body");
        if state.failed || state.trailers {
            return Poll::Ready(None);
        }
        if state.source.check_live().is_err() {
            state.failed = true;
            return Poll::Ready(None);
        }
        let bytes = state.bytes.as_ref().expect("actual held payload");
        if state.sent && state.offset == bytes.len() {
            let mut headers =
                match http::HeaderMap::try_with_native_capacity(1, 0, &state.source.scope) {
                    Ok(headers) => headers,
                    Err(_) => {
                        state.failed = true;
                        return Poll::Ready(None);
                    }
                };
            if insert_status_header(&mut headers, &state.source.scope, "0").is_err() {
                state.failed = true;
                return Poll::Ready(None);
            }
            if let Some(pin) = state.pin.as_mut() {
                pin.completed();
            }
            state.trailers = true;
            return Poll::Ready(Some(Ok(Frame::trailers(headers))));
        }
        // Future escrow remains usable after callback/current close. Do not
        // call checkpoint or reopen the issuer while making late frame owners.
        let end = state
            .offset
            .saturating_add(prisena_format_plugin_contract::grpc::BULK_CHUNK_PAYLOAD_BYTES)
            .min(bytes.len());
        let length = end - state.offset;
        let working = match state.source.reserve(
            Layout::new::<codec::Envelope>(),
            codec::ENVELOPE_IPC_CAPACITY,
        ) {
            Ok(payment) => payment,
            Err(_) => {
                state.failed = true;
                return Poll::Ready(None);
            }
        };
        let envelope = match state.source.frame().and_then(|frame| {
            codec::envelope(
                &frame,
                state.source.codec,
                (
                    state.ordinal,
                    state.offset,
                    bytes.len(),
                    length,
                    end == bytes.len(),
                ),
                &state.sha,
            )
        }) {
            Ok(envelope) => envelope,
            Err(_) => {
                state.failed = true;
                return Poll::Ready(None);
            }
        };
        let payment = match state.source.reserve(
            Layout::new::<NativeFrame>(),
            envelope.prefix_len + envelope.suffix_len,
        ) {
            Ok(payment) => payment,
            Err(_) => {
                state.failed = true;
                return Poll::Ready(None);
            }
        };
        let owner = Box::new(NativeFrame {
            envelope,
            bytes: Some(bytes.clone()),
            source: state.source.clone(),
            from: state.offset,
            length,
            position: 0,
            payment: ManuallyDrop::new(Some(payment)),
        });
        #[cfg(test)]
        tests::frame_created((&*owner) as *const NativeFrame as usize);
        drop(working);
        let data =
            match unsafe { NativeRawBodyData::try_from_source_owned(owner, &state.source.scope) } {
                Ok(data) => data,
                Err(data) => {
                    drop(data);
                    state.failed = true;
                    return Poll::Ready(None);
                }
            };
        state.offset = end;
        state.ordinal += 1;
        state.sent = true;
        Poll::Ready(Some(Ok(Frame::data(data))))
    }
    fn is_end_stream(&self) -> bool {
        self.state
            .as_ref()
            .is_none_or(|state| state.failed || state.trailers)
    }
}
impl Drop for NativeOutput {
    fn drop(&mut self) {
        // Box is physically unboxed BEFORE payload/pin children and original fee.
        if let Some(state) = self.state.take() {
            #[inline(never)]
            #[allow(clippy::boxed_local)]
            fn unbox(state: Box<OutputState>) -> OutputState {
                *state
            }
            let mut state = unbox(state);
            if std::thread::panicking() {
                state.source.poison();
            }
            drop(state.bytes.take());
            drop(state.pin.take());
            drop(state);
        }
        drop(unsafe { ManuallyDrop::take(&mut self.payment) });
    }
}
/// Exact physical envelope owner, including after Buf EOF and queued DATA /
/// CONTINUATION aliases. NativeRawBodyData never exports its naked payload.
struct NativeFrame {
    envelope: codec::Envelope,
    bytes: Option<SharedResultBytes>,
    source: NativeCallSource,
    from: usize,
    length: usize,
    position: usize,
    payment: ManuallyDrop<Option<crate::RetainedProjectionFutureLoan>>,
}
impl Buf for NativeFrame {
    fn remaining(&self) -> usize {
        self.envelope.prefix_len + self.length + self.envelope.suffix_len - self.position
    }
    fn chunk(&self) -> &[u8] {
        let first = self.envelope.prefix_len;
        if self.position < first {
            return &self.envelope.prefix[self.position..first];
        }
        let position = self.position - first;
        if position < self.length {
            return &self
                .bytes
                .as_ref()
                .expect("actual source payload")
                .as_slice()[self.from + position..self.from + self.length];
        }
        &self.envelope.suffix[position - self.length..self.envelope.suffix_len]
    }
    fn advance(&mut self, count: usize) {
        assert!(count <= self.remaining());
        self.position += count;
    }
    fn native_funding_scope(&self) -> Option<&bytes::native_funding::ScopeRef> {
        Some(&self.source.scope)
    }
}
unsafe impl NativeRawFrameOwner for NativeFrame {
    fn native_scope(&self) -> &bytes::native_funding::ScopeRef {
        &self.source.scope
    }
    fn destroy(self: Box<Self>) {
        #[inline(never)]
        #[allow(clippy::boxed_local)]
        fn unbox(value: Box<NativeFrame>) -> NativeFrame {
            *value
        }
        let mut value = unbox(self);
        if std::thread::panicking() {
            value.source.poison();
        }
        drop(value.bytes.take());
        let payment = unsafe { ManuallyDrop::take(&mut value.payment) };
        drop(value);
        drop(payment);
    }
}

pub(crate) fn frame_layout() -> Layout {
    Layout::new::<NativeFrame>()
}

#[cfg(test)]
mod tests {
    use super::*;
    thread_local! {static FRAME_ADDRESS:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}
    pub(super) fn frame_created(address: usize) {
        FRAME_ADDRESS.with(|slot| slot.set(address));
    }
    #[test]
    fn actual_retained_status_name_is_owned_by_the_same_current() {
        let mut fixture =
            crate::retained_current::FinancialCurrentFixture::new_with_compiled_header_layouts();
        let source = fixture.source();
        let refused = headers(&source.scope, true).expect("funded refusal metadata");
        assert_eq!(refused["grpc-status"], "9");
        refused.validate_native_scope(&source.scope).unwrap();
        drop(refused);

        let bytes = SharedResultBytes::Bytes(Arc::new(b"retained metadata".to_vec()));
        let mut body = NativeOutput::new(&source, bytes, None).unwrap();
        let mut cx = Context::from_waker(futures_util::task::noop_waker_ref());
        let Poll::Ready(Some(Ok(frame))) = Pin::new(&mut body).poll_frame(&mut cx) else {
            panic!("funded payload frame")
        };
        assert!(frame.is_data());
        drop(frame);
        let Poll::Ready(Some(Ok(frame))) = Pin::new(&mut body).poll_frame(&mut cx) else {
            panic!("funded terminal trailers")
        };
        let trailers = frame.into_trailers().unwrap();
        assert_eq!(trailers["grpc-status"], "0");
        trailers.validate_native_scope(&source.scope).unwrap();
        drop(trailers);
        assert!(matches!(
            Pin::new(&mut body).poll_frame(&mut cx),
            Poll::Ready(None)
        ));
        drop(body);
        drop(source);
        fixture.close();
        assert!(fixture.try_finish());
    }

    fn before_credit() {
        assert!(
            crate::hdfs_execution::tests::sender_deallocation::both_freed(),
            "real frame Box must System.free before current credit"
        );
    }
    #[test]
    fn actual_current_body_eof_keeps_original_through_real_frame_box_free_and_independent_foreign_current()
     {
        let mut original = crate::retained_current::FinancialCurrentFixture::new();
        let mut foreign = crate::retained_current::FinancialCurrentFixture::new_on_ledger(
            original.ledger.clone(),
        );
        let source = original.source();
        let foreign_source = foreign.source();
        assert!(!source.scope.is_same_scope(&foreign_source.scope));
        original.observe_credit(before_credit);
        let bytes = SharedResultBytes::Bytes(Arc::new(b"actual original payload".to_vec()));
        let mut body = NativeOutput::new(&source, bytes, None).unwrap();
        let mut cx = Context::from_waker(futures_util::task::noop_waker_ref());
        let Poll::Ready(Some(Ok(frame))) = Pin::new(&mut body).poll_frame(&mut cx) else {
            panic!("actual frame")
        };
        let mut data = frame.into_data().unwrap();
        let address = FRAME_ADDRESS.with(|slot| slot.get());
        assert_ne!(address, 0);
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(address, address);
        assert!(data.native_scope().unwrap().is_same_scope(&source.scope));
        assert!(
            !data
                .native_scope()
                .unwrap()
                .is_same_scope(&foreign_source.scope)
        );
        original.close();
        drop(body);
        drop(source);
        assert!(
            !original.try_finish(),
            "actual Buf still owns canonical Source and current escrow"
        );
        data.advance(data.remaining());
        assert!(
            !crate::hdfs_execution::tests::sender_deallocation::both_freed(),
            "EOF is not physical Box free"
        );
        assert_eq!(original.ledger.usage().operations, 2);
        drop(data);
        assert!(crate::hdfs_execution::tests::sender_deallocation::both_freed());
        assert!(original.try_finish());
        assert_eq!(original.ledger.usage().operations, 1);
        assert!(original.ledger.usage().reserved > 0);
        assert_eq!(
            foreign.ledger.usage().operations,
            1,
            "foreign current is never repaid by this frame"
        );
        drop(foreign_source);
        foreign.close();
        assert!(foreign.try_finish());
        assert_eq!(original.ledger.usage().operations, 0);
        assert_eq!(original.ledger.usage().reserved, 0);
    }
    #[test]
    fn actual_closed_current_future_cannot_be_reopened_but_owes_prepaid_output_and_quota_refuses_before_frame_ctor()
     {
        let mut fixture = crate::retained_current::FinancialCurrentFixture::new();
        let source = fixture.source();
        fixture.close();
        FRAME_ADDRESS.with(|slot| slot.set(0));
        let full = source
            .reserve(Layout::array::<u8>(120 * 1024).unwrap(), 0)
            .unwrap();
        let mut remainder = Vec::new();
        while let Ok(loan) = source.reserve(Layout::new::<u8>(), 0) {
            remainder.push(loan);
        }
        let bytes = SharedResultBytes::Bytes(Arc::new(Vec::new()));
        // The actual output body constructor itself is either funded from the
        // remaining same finite escrow or refuses; no issuer is opened again.
        let output = NativeOutput::new(&source, bytes, None);
        if let Ok(mut output) = output {
            let mut cx = Context::from_waker(futures_util::task::noop_waker_ref());
            let _ = Pin::new(&mut output).poll_frame(&mut cx);
        }
        assert_eq!(
            FRAME_ADDRESS.with(|slot| slot.get()),
            0,
            "quota refuses actual Frame Box before ctor"
        );
        assert_eq!(fixture.ledger.usage().operations, 1);
        drop(full);
        drop(remainder);
        drop(source);
        assert!(fixture.try_finish());
        assert_eq!(fixture.ledger.usage().operations, 0);
    }
}
