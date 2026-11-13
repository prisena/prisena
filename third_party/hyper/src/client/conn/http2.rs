//! HTTP/2 client connections.

use std::error::Error;
use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use crate::rt::{Read, Write};
use futures_core::ready;
use http::{Request, Response};

use super::super::dispatch::{self, TrySendError};
use crate::body::{Body, Incoming as IncomingBody};
use crate::common::time::Time;
use crate::proto;
use crate::rt::Timer;
use crate::rt::bounds::Http2ClientConnExec;

/// The sender side of an established connection.
pub struct SendRequest<B> {
    native_origin: h2::native_connection_origin::NativeConnectionOrigin,
    dispatch: dispatch::UnboundedSender<ClientCommand<B>, Response<IncomingBody>>,
}

impl<B> Clone for SendRequest<B> {
    fn clone(&self) -> SendRequest<B> {
        SendRequest {
            dispatch: self.dispatch.clone(),
            native_origin: self.native_origin.clone(),
        }
    }
}

/// Outside keeper for the actual source dispatch Want allocation. Only its
/// consuming physical retirement can release its already paid original owner.
#[cfg(feature = "native-current-funding")]
pub use want::native::Retirement as NativeDispatchRetirement;
/// A clone of the SAME source-born pointer dispatch queue and issuing h2
/// object. This conveys physical affinity only, never payment or Source/Ready.
#[cfg(feature = "native-current-funding")]
#[derive(Clone)]
pub struct NativeDispatchOrigin {
    queue: dispatch::native::Origin,
    h2: NativeConnectionOrigin,
}
#[cfg(feature = "native-current-funding")]
impl NativeDispatchOrigin {
    /// Whether the SAME actual issuing dispatch receiver has closed. No
    /// generic service call/reconnect, allocation, payer or readiness is made.
    pub fn is_closed(&self) -> bool {
        self.queue.is_closed()
    }
    /// Compare the actual same queue/h2 objects, not a label/amount/layout.
    pub fn is_same_source(&self, other: &Self) -> bool {
        self.h2.is_same_connection(&other.h2) && self.queue.is_same_source(&other.queue)
    }
    /// Cold-adopt only this SAME actually source-born pointer queue after the
    /// independent expected h2 object matches. Constructor choice/layout/tag
    /// grants no financial authority; caller supplies the genuine typed base.
    pub fn try_adopt_connection_base_into(
        &self,
        expected: &NativeConnectionOrigin,
        base: &bytes::native_funding::ConnectionControlScopeRef,
        retirement: &mut Option<want::native::Retirement>,
    ) -> Result<(), bytes::native_funding::Error> {
        if !self.h2.is_same_connection(expected) {
            return Err(bytes::native_funding::Error::ScopeMismatch);
        }
        self.queue.try_adopt(base, retirement)
    }
    /// Exact source Want Arc + original native Owner Box, including the real
    /// private existing TryLock state; no guessed OS mutex or payload class.
    pub fn want_requested_layouts()
    -> Result<[bytes::native_funding::RequestedLayout; 2], bytes::native_funding::Error> {
        dispatch::native::want_requested_layouts()
    }
    /// Exact fixed pointer-only source controls; no generic B/F selects base.
    pub fn connection_control_requested_layouts()
    -> Result<[[bytes::native_funding::RequestedLayout; 2]; 2], bytes::native_funding::Error> {
        tokio::sync::mpsc::NativeMessagePtr::unbounded_connection_control_requested_layouts()
    }
}
#[cfg(feature = "native-current-funding")]
impl fmt::Debug for NativeDispatchOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeDispatchOrigin")
            .finish_non_exhaustive()
    }
}
pub use h2::native_bootstrap::{
    BootstrapOwner as NativeBootstrapOwner, BootstrapWake as NativeBootstrapWake,
    PreparedBootstrapWake as NativePreparedBootstrapWake,
};
/// Original-prepaid fixed h2 wake; no HTTP request, stream or native authority.
pub use h2::native_connection_origin::{NativeConnectionOrigin, NativeInnerRetirement};
/// Affine original-paid current reservation and actual local writer witness.
pub use h2::native_current::{
    NativeCurrentHeadersDispatched, NativeCurrentStreamOwner, NativeCurrentStreamRequest,
    NativeCurrentStreamReservation, NativeCurrentWriteError,
};
/// Failed local bootstrap forwarding retains the exact transient owner when
/// no h2 writer accepted it. Unknown outcomes have no physical receipt.
pub struct NativeBootstrapRefused {
    /// Actual local transport failure.
    pub error: crate::Error,
    /// Exact still-unused transient owner, if independently known.
    pub unused: Option<NativeBootstrapWake>,
}
impl fmt::Debug for NativeBootstrapRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeBootstrapRefused")
            .field("error", &self.error)
            .field("known_unused", &self.unused.is_some())
            .finish()
    }
}
// Factored actual resources, not a padded command enum or extra queue/Box.
pub(crate) struct ClientCommand<B> {
    pub(crate) request: Option<Request<B>>,
    pub(crate) bootstrap: Option<NativeBootstrapWake>,
    pub(crate) reserve: Option<NativeCurrentStreamRequest>,
    pub(crate) reserved: Option<NativeCurrentStreamReservation>,
}
impl<B> ClientCommand<B> {
    pub(crate) fn request(request: Request<B>) -> Self {
        Self {
            request: Some(request),
            bootstrap: None,
            reserve: None,
            reserved: None,
        }
    }
    pub(crate) fn bootstrap(bootstrap: NativeBootstrapWake) -> Self {
        Self {
            request: None,
            bootstrap: Some(bootstrap),
            reserve: None,
            reserved: None,
        }
    }
    pub(crate) fn reserve(request: NativeCurrentStreamRequest) -> Self {
        Self {
            request: None,
            bootstrap: None,
            reserve: Some(request),
            reserved: None,
        }
    }
    fn reserved(request: Request<B>, reserved: NativeCurrentStreamReservation) -> Self {
        Self {
            request: Some(request),
            bootstrap: None,
            reserve: None,
            reserved: Some(reserved),
        }
    }
}

/// A future that processes all HTTP state for the IO object.
///
/// In most cases, this should just be spawned into an executor, so that it
/// can process incoming and outgoing messages, notice hangups, and the like.
///
/// Instances of this type are typically created via the [`handshake`] function.
///
/// # Drop behavior
///
/// Dropping the `Connection` will close the underlying IO resource.
/// Any in-flight requests that have not received a response will be
/// interrupted. If graceful shutdown is desired, poll the connection
/// until it completes instead of dropping.
#[must_use = "futures do nothing unless polled"]
pub struct Connection<T, B, E>
where
    T: Read + Write + Unpin,
    B: Body + 'static,
    E: Http2ClientConnExec<B, T> + Unpin,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
{
    inner: (PhantomData<T>, proto::h2::ClientTask<B, E, T>),
}

/// A builder to configure an HTTP connection.
///
/// After setting options, the builder is used to create a handshake future.
///
/// **Note**: The default values of options are *not considered stable*. They
/// are subject to change at any time.
#[derive(Clone, Debug)]
pub struct Builder<Ex> {
    pub(super) exec: Ex,
    pub(super) timer: Time,
    h2_builder: proto::h2::client::Config,
}

/// Returns a handshake future over some IO.
///
/// This is a shortcut for `Builder::new(exec).handshake(io)`.
/// See [`client::conn`](crate::client::conn) for more.
pub async fn handshake<E, T, B>(
    exec: E,
    io: T,
) -> crate::Result<(SendRequest<B>, Connection<T, B, E>)>
where
    T: Read + Write + Unpin,
    B: Body + 'static,
    B::Data: Send,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
    E: Http2ClientConnExec<B, T> + Unpin + Clone,
{
    Builder::new(exec).handshake(io).await
}

// ===== impl SendRequest

impl<B> SendRequest<B> {
    /// Actual existing h2 source affinity, without a new carrier allocation.
    /// Full native generation additionally requires actual IO/handshake proof.
    pub fn native_connection_origin(&self) -> NativeConnectionOrigin {
        self.native_origin.clone()
    }
    /// Borrow actual named source objects through existing clones only. No
    /// carrier Arc, queue/task/FD or monetary/source admission is constructed.
    #[cfg(feature = "native-current-funding")]
    pub fn native_dispatch_origin(&self) -> Option<NativeDispatchOrigin> {
        self.dispatch
            .native_pointer_origin()
            .map(|queue| NativeDispatchOrigin {
                queue,
                h2: self.native_origin.clone(),
            })
    }
    /// Actual mapped codec DATA and CONTINUATION Boxes, independently paid
    /// from the queue Cell; private SendBuf/source B::Data selected here.
    #[cfg(feature = "native-current-funding")]
    pub fn native_h2_encoder_current_requested_layouts()
    -> [bytes::native_funding::RequestedLayout; 2]
    where
        B: Body,
    {
        crate::proto::h2::native_encoder_current_requested_layouts::<B::Data>()
    }
    /// Pure exact actual h2 SEND queue Cell for this source's private
    /// SendBuf<B::Data>, independently of dispatch and mapped codec frames.
    #[cfg(feature = "native-current-funding")]
    pub fn native_h2_send_frame_current_requested_layouts()
    -> [bytes::native_funding::RequestedLayout; 1]
    where
        B: Body,
    {
        crate::proto::h2::native_send_frame_current_requested_layouts::<B::Data>()
    }
    /// Actual current Cell holding this fixed source's Command/Callback; all
    /// body/header backings remain separately original-owned. Quantity only.
    #[cfg(feature = "native-current-funding")]
    pub fn native_current_dispatch_requested_layouts() -> [bytes::native_funding::RequestedLayout; 1]
    {
        dispatch::native::requested::<ClientCommand<B>, Response<IncomingBody>>()
    }
    /// Exact actual native response/reserve oneshot Cells, including payload,
    /// reference header and source invoice, never guessed Layout<Output>.
    #[cfg(feature = "native-current-funding")]
    pub fn native_current_reply_requested_layouts()
    -> Result<[[bytes::native_funding::RequestedLayout; 1]; 2], bytes::native_funding::Error> {
        use bytes::native_funding::{RequestedLayout, Role};
        Ok([
            [RequestedLayout {
                role: Role::Shared,
                layout: tokio::sync::oneshot::native_channel_layout::<
                    crate::Result<Response<IncomingBody>>,
                >()?,
            }],
            [RequestedLayout {
                role: Role::Shared,
                layout: tokio::sync::oneshot::native_channel_layout::<
                    crate::Result<NativeCurrentStreamReservation>,
                >()?,
            }],
        ])
    }

    /// Polls to determine whether this sender can be used yet for a request.
    ///
    /// If the associated connection is closed, this returns an Error.
    pub fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<crate::Result<()>> {
        if self.is_closed() {
            Poll::Ready(Err(crate::Error::new_closed()))
        } else {
            Poll::Ready(Ok(()))
        }
    }

    /// Waits until the dispatcher is ready.
    ///
    /// If the associated connection is closed, this returns an Error.
    pub async fn ready(&mut self) -> crate::Result<()> {
        crate::common::future::poll_fn(|cx| self.poll_ready(cx)).await
    }

    /// Checks if the connection is currently ready to send a request.
    ///
    /// # Note
    ///
    /// This is mostly a hint. Due to inherent latency of networks, it is
    /// possible that even after checking this is ready, sending a request
    /// may still fail because the connection was closed in the meantime.
    pub fn is_ready(&self) -> bool {
        self.dispatch.is_ready()
    }

    /// Checks if the connection side has been closed.
    pub fn is_closed(&self) -> bool {
        self.dispatch.is_closed()
    }
}

impl<B> SendRequest<B>
where
    B: Body + 'static,
{
    /// Reserve on the existing dispatch FIFO and actual h2 sender. No HEADERS
    /// or extra HTTP request is emitted. Caller already prepaid controller IO.
    pub fn reserve_native_current_stream(
        &mut self,
        request: NativeCurrentStreamRequest,
    ) -> impl Future<Output = crate::Result<NativeCurrentStreamReservation>> {
        // Enqueue synchronously at Service::call, not in the returned future.
        #[cfg(feature = "native-current-funding")]
        let sent = {
            let scope = request.physical_scope();
            match scope {
                Some(scope) => self
                    .dispatch
                    .send_current_reserve(ClientCommand::reserve(request), &scope)
                    .map_err(|(_error, unused)| {
                        drop(unused);
                        ()
                    }),
                None => self
                    .dispatch
                    .send_native_reserve(ClientCommand::reserve(request))
                    .map_err(|unused| {
                        drop(unused);
                        ()
                    }),
            }
        };
        #[cfg(not(feature = "native-current-funding"))]
        let sent = self
            .dispatch
            .send_native_reserve(ClientCommand::reserve(request))
            .map_err(|unused| {
                drop(unused);
                ()
            });
        async move {
            match sent {
                Ok(reply) => reply.await.map_err(|_| crate::Error::new_closed())?,
                Err(()) => {
                    #[cfg(feature = "native-current-funding")]
                    {
                        Err(crate::Error::new_native_refused())
                    }
                    #[cfg(not(feature = "native-current-funding"))]
                    {
                        Err(crate::Error::new_closed())
                    }
                }
            }
        }
    }
    /// One native RPC can consume this actual issuing connection's affine
    /// reservation. Native application Ready must already have been accepted.
    pub fn send_request_reserved(
        &mut self,
        request: Request<B>,
        reserved: NativeCurrentStreamReservation,
    ) -> impl Future<Output = crate::Result<Response<IncomingBody>>> {
        #[cfg(feature = "native-current-funding")]
        let sent = {
            match reserved.physical_scope() {
                Some(scope) => self
                    .dispatch
                    .send_current(ClientCommand::reserved(request, reserved), &scope)
                    .map_err(|(_error, unused)| {
                        drop(unused);
                        ()
                    }),
                None => self
                    .dispatch
                    .send(ClientCommand::reserved(request, reserved))
                    .map_err(|unused| {
                        drop(unused);
                        ()
                    }),
            }
        };
        #[cfg(not(feature = "native-current-funding"))]
        let sent = self
            .dispatch
            .send(ClientCommand::reserved(request, reserved))
            .map_err(|unused| {
                drop(unused);
                ()
            });
        async move {
            match sent {
                Ok(reply) => reply.await.map_err(|_| crate::Error::new_closed())?,
                Err(()) => {
                    #[cfg(feature = "native-current-funding")]
                    {
                        Err(crate::Error::new_native_refused())
                    }
                    #[cfg(not(feature = "native-current-funding"))]
                    {
                        Err(crate::Error::new_closed())
                    }
                }
            }
        }
    }
    /// Forward one genuine prepaid fixed wake through the EXISTING dispatch
    /// queue and actual h2 writer. The local response means queue ownership
    /// only; it is neither peer Ready nor any physical retirement fact.
    pub fn request_native_bootstrap(
        &mut self,
        wake: NativeBootstrapWake,
    ) -> impl Future<Output = Result<(), NativeBootstrapRefused>> {
        let sent = self.dispatch.try_send(ClientCommand::bootstrap(wake));
        async move {
            match sent {
                Ok(receiver) => match receiver.await {
                    Ok(Ok(_)) => Ok(()),
                    Ok(Err(error)) => Err(NativeBootstrapRefused {
                        error: error.error,
                        unused: error
                            .message
                            .and_then(|mut command| command.bootstrap.take()),
                    }),
                    Err(_) => Err(NativeBootstrapRefused {
                        error: crate::Error::new_closed(),
                        unused: None,
                    }),
                },
                Err(mut command) => Err(NativeBootstrapRefused {
                    error: crate::Error::new_closed(),
                    unused: command.bootstrap.take(),
                }),
            }
        }
    }

    /// Sends a `Request` on the associated connection.
    ///
    /// Returns a future that if successful, yields the `Response`.
    ///
    /// `req` must have a `Host` header.
    ///
    /// Absolute-form `Uri`s are not required. If received, they will be serialized
    /// as-is.
    ///
    /// # Cancel safety
    ///
    /// Dropping the returned future is the supported way to cancel an
    /// in-flight HTTP/2 request. The stream is reset with `RST_STREAM`
    /// (`CANCEL` error code); the shared connection remains usable for
    /// other in-flight and future requests. The peer is notified
    /// immediately rather than continuing to send a response body that
    /// would be discarded.
    pub fn send_request(
        &mut self,
        req: Request<B>,
    ) -> impl Future<Output = crate::Result<Response<IncomingBody>>> {
        let sent = self.dispatch.send(ClientCommand::request(req));

        async move {
            match sent {
                Ok(rx) => match rx.await {
                    Ok(Ok(resp)) => Ok(resp),
                    Ok(Err(err)) => Err(err),
                    // this is definite bug if it happens, but it shouldn't happen!
                    Err(_canceled) => panic!("dispatch dropped without returning error"),
                },
                Err(_req) => {
                    debug!("connection was not ready");

                    Err(crate::Error::new_canceled().with("connection was not ready"))
                }
            }
        }
    }

    /// Sends a `Request` on the associated connection.
    ///
    /// Returns a future that if successful, yields the `Response`.
    ///
    /// # Error
    ///
    /// If there was an error before trying to serialize the request to the
    /// connection, the message will be returned as part of this error.
    pub fn try_send_request(
        &mut self,
        req: Request<B>,
    ) -> impl Future<Output = Result<Response<IncomingBody>, TrySendError<Request<B>>>> {
        let sent = self.dispatch.try_send(ClientCommand::request(req));
        async move {
            match sent {
                Ok(rx) => match rx.await {
                    Ok(Ok(res)) => Ok(res),
                    Ok(Err(err)) => Err(TrySendError {
                        error: err.error,
                        message: err.message.and_then(|mut command| command.request.take()),
                    }),
                    // this is definite bug if it happens, but it shouldn't happen!
                    Err(_) => panic!("dispatch dropped without returning error"),
                },
                Err(req) => {
                    debug!("connection was not ready");
                    let error = crate::Error::new_canceled().with("connection was not ready");
                    Err(TrySendError {
                        error,
                        message: req.request,
                    })
                }
            }
        }
    }
}

impl<B> fmt::Debug for SendRequest<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SendRequest").finish()
    }
}

// ===== impl Connection

impl<T, B, E> Connection<T, B, E>
where
    T: Read + Write + Unpin + 'static,
    B: Body + Unpin + 'static,
    B::Data: Send,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
    E: Http2ClientConnExec<B, T> + Unpin,
{
    /// Returns whether the [extended CONNECT protocol][1] is enabled or not.
    ///
    /// This setting is configured by the server peer by sending the
    /// [`SETTINGS_ENABLE_CONNECT_PROTOCOL` parameter][2] in a `SETTINGS` frame.
    /// This method returns the currently acknowledged value received from the
    /// remote.
    ///
    /// [1]: https://datatracker.ietf.org/doc/html/rfc8441#section-4
    /// [2]: https://datatracker.ietf.org/doc/html/rfc8441#section-3
    pub fn is_extended_connect_protocol_enabled(&self) -> bool {
        self.inner.1.is_extended_connect_protocol_enabled()
    }

    /// Returns the current maximum send stream count.
    ///
    /// This setting is configured in a [`SETTINGS_MAX_CONCURRENT_STREAMS` parameter][1] in a `SETTINGS` frame,
    /// and may change throughout the connection lifetime.
    ///
    /// [1]: https://datatracker.ietf.org/doc/html/rfc7540#section-5.1.2
    pub fn current_max_send_streams(&self) -> usize {
        self.inner.1.current_max_send_streams()
    }

    /// Returns the current maximum receive stream count.
    ///
    /// This setting is configured in a [`SETTINGS_MAX_CONCURRENT_STREAMS` parameter][1] in a `SETTINGS` frame,
    /// and may change throughout the connection lifetime.
    ///
    /// [1]: https://datatracker.ietf.org/doc/html/rfc7540#section-5.1.2
    pub fn current_max_recv_streams(&self) -> usize {
        self.inner.1.current_max_recv_streams()
    }
}

impl<T, B, E> fmt::Debug for Connection<T, B, E>
where
    T: Read + Write + fmt::Debug + 'static + Unpin,
    B: Body + 'static,
    E: Http2ClientConnExec<B, T> + Unpin,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connection").finish()
    }
}

impl<T, B, E> Future for Connection<T, B, E>
where
    T: Read + Write + Unpin + 'static,
    B: Body + 'static + Unpin,
    B::Data: Send,
    E: Unpin,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
    E: Http2ClientConnExec<B, T> + Unpin,
{
    type Output = crate::Result<()>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match ready!(Pin::new(&mut self.inner.1).poll(cx))? {
            proto::Dispatched::Shutdown => Poll::Ready(Ok(())),
            #[cfg(feature = "http1")]
            proto::Dispatched::Upgrade(_pending) => unreachable!("http2 cannot upgrade"),
        }
    }
}

// ===== impl Builder

impl<Ex> Builder<Ex>
where
    Ex: Clone,
{
    /// Creates a new connection builder.
    #[inline]
    pub fn new(exec: Ex) -> Builder<Ex> {
        Builder {
            exec,
            timer: Time::Empty,
            h2_builder: proto::h2::client::Config::default(),
        }
    }

    /// Provide a timer to execute background HTTP2 tasks.
    pub fn timer<M>(&mut self, timer: M) -> &mut Builder<Ex>
    where
        M: Timer + Send + Sync + 'static,
    {
        self.timer = Time::Timer(Arc::new(timer));
        self
    }

    /// Sets the [`SETTINGS_INITIAL_WINDOW_SIZE`][spec] option for HTTP2
    /// stream-level flow control.
    ///
    /// Passing `None` will do nothing.
    ///
    /// If not set, hyper will use a default.
    ///
    /// [spec]: https://httpwg.org/specs/rfc9113.html#SETTINGS_INITIAL_WINDOW_SIZE
    pub fn initial_stream_window_size(&mut self, sz: impl Into<Option<u32>>) -> &mut Self {
        if let Some(sz) = sz.into() {
            self.h2_builder.adaptive_window = false;
            self.h2_builder.initial_stream_window_size = sz;
        }
        self
    }

    /// Sets the max connection-level flow control for HTTP2.
    ///
    /// Passing `None` will do nothing.
    ///
    /// If not set, hyper will use a default.
    pub fn initial_connection_window_size(&mut self, sz: impl Into<Option<u32>>) -> &mut Self {
        if let Some(sz) = sz.into() {
            self.h2_builder.adaptive_window = false;
            self.h2_builder.initial_conn_window_size = sz;
        }
        self
    }

    /// Sets the initial maximum of locally initiated (send) streams.
    ///
    /// This value will be overwritten by the value included in the initial
    /// SETTINGS frame received from the peer as part of a [connection preface].
    ///
    /// Passing `None` will do nothing.
    ///
    /// If not set, hyper will use a default.
    ///
    /// [connection preface]: https://httpwg.org/specs/rfc9113.html#preface
    pub fn initial_max_send_streams(&mut self, initial: impl Into<Option<usize>>) -> &mut Self {
        if let Some(initial) = initial.into() {
            self.h2_builder.initial_max_send_streams = initial;
        }
        self
    }

    /// Sets whether to use an adaptive flow control.
    ///
    /// Enabling this will override the limits set in
    /// `initial_stream_window_size` and
    /// `initial_connection_window_size`.
    pub fn adaptive_window(&mut self, enabled: bool) -> &mut Self {
        use proto::h2::SPEC_WINDOW_SIZE;

        self.h2_builder.adaptive_window = enabled;
        if enabled {
            self.h2_builder.initial_conn_window_size = SPEC_WINDOW_SIZE;
            self.h2_builder.initial_stream_window_size = SPEC_WINDOW_SIZE;
        }
        self
    }

    /// Sets the maximum frame size to use for HTTP2.
    ///
    /// Default is currently 16KB, but can change.
    pub fn max_frame_size(&mut self, sz: impl Into<Option<u32>>) -> &mut Self {
        self.h2_builder.max_frame_size = sz.into();
        self
    }

    /// Sets the max size of received header frames.
    ///
    /// Default is currently 16KB, but can change.
    pub fn max_header_list_size(&mut self, max: u32) -> &mut Self {
        self.h2_builder.max_header_list_size = max;
        self
    }

    /// Sets the header table size.
    ///
    /// This setting informs the peer of the maximum size of the header compression
    /// table used to encode header blocks, in octets. The encoder may select any value
    /// equal to or less than the header table size specified by the sender.
    ///
    /// The default value of crate `h2` is 4,096.
    pub fn header_table_size(&mut self, size: impl Into<Option<u32>>) -> &mut Self {
        self.h2_builder.header_table_size = size.into();
        self
    }

    /// Sets the maximum number of concurrent streams.
    ///
    /// The maximum concurrent streams setting only controls the maximum number
    /// of streams that can be initiated by the remote peer. In other words,
    /// when this setting is set to 100, this does not limit the number of
    /// concurrent streams that can be created by the caller.
    ///
    /// It is recommended that this value be no smaller than 100, so as to not
    /// unnecessarily limit parallelism. However, any value is legal, including
    /// 0. If `max` is set to 0, then the remote will not be permitted to
    /// initiate streams.
    ///
    /// Note that streams in the reserved state, i.e., push promises that have
    /// been reserved but the stream has not started, do not count against this
    /// setting.
    ///
    /// Also note that if the remote *does* exceed the value set here, it is not
    /// a protocol level error. Instead, the `h2` library will immediately reset
    /// the stream.
    ///
    /// See [Section 5.1.2] in the HTTP/2 spec for more details.
    ///
    /// [Section 5.1.2]: https://httpwg.org/specs/rfc7540.html#rfc.section.5.1.2
    pub fn max_concurrent_streams(&mut self, max: impl Into<Option<u32>>) -> &mut Self {
        self.h2_builder.max_concurrent_streams = max.into();
        self
    }

    /// Sets an interval for HTTP2 Ping frames should be sent to keep a
    /// connection alive.
    ///
    /// Pass `None` to disable HTTP2 keep-alive.
    ///
    /// Default is currently disabled.
    pub fn keep_alive_interval(&mut self, interval: impl Into<Option<Duration>>) -> &mut Self {
        self.h2_builder.keep_alive_interval = interval.into();
        self
    }

    /// Sets a timeout for receiving an acknowledgement of the keep-alive ping.
    ///
    /// If the ping is not acknowledged within the timeout, the connection will
    /// be closed. Does nothing if `keep_alive_interval` is disabled.
    ///
    /// Default is 20 seconds.
    pub fn keep_alive_timeout(&mut self, timeout: Duration) -> &mut Self {
        self.h2_builder.keep_alive_timeout = timeout;
        self
    }

    /// Sets whether HTTP2 keep-alive should apply while the connection is idle.
    ///
    /// If disabled, keep-alive pings are only sent while there are open
    /// request/responses streams. If enabled, pings are also sent when no
    /// streams are active. Does nothing if `keep_alive_interval` is
    /// disabled.
    ///
    /// Default is `false`.
    pub fn keep_alive_while_idle(&mut self, enabled: bool) -> &mut Self {
        self.h2_builder.keep_alive_while_idle = enabled;
        self
    }

    /// Sets the maximum number of HTTP2 concurrent locally reset streams.
    ///
    /// See the documentation of [`h2::client::Builder::max_concurrent_reset_streams`] for more
    /// details.
    ///
    /// The default value is determined by the `h2` crate.
    ///
    /// [`h2::client::Builder::max_concurrent_reset_streams`]: https://docs.rs/h2/client/struct.Builder.html#method.max_concurrent_reset_streams
    pub fn max_concurrent_reset_streams(&mut self, max: usize) -> &mut Self {
        self.h2_builder.max_concurrent_reset_streams = Some(max);
        self
    }

    /// Set the maximum write buffer size for each HTTP/2 stream.
    ///
    /// Default is currently 1MB, but may change.
    ///
    /// # Panics
    ///
    /// The value must be no larger than `u32::MAX`.
    pub fn max_send_buf_size(&mut self, max: usize) -> &mut Self {
        assert!(max <= u32::MAX as usize);
        self.h2_builder.max_send_buffer_size = max;
        self
    }

    /// Configures the maximum number of pending reset streams allowed before a GOAWAY will be sent.
    ///
    /// This will default to the default value set by the [`h2` crate](https://crates.io/crates/h2).
    /// As of v0.4.0, it is 20.
    ///
    /// See <https://github.com/hyperium/hyper/issues/2877> for more information.
    pub fn max_pending_accept_reset_streams(&mut self, max: impl Into<Option<usize>>) -> &mut Self {
        self.h2_builder.max_pending_accept_reset_streams = max.into();
        self
    }

    /// Configures the maximum number of local resets due to protocol errors made by the remote end.
    ///
    /// See the documentation of [`h2::client::Builder::max_local_error_reset_streams`] for more
    /// details.
    ///
    /// The default value is 1024.
    pub fn max_local_error_reset_streams(&mut self, max: impl Into<Option<usize>>) -> &mut Self {
        self.h2_builder.max_local_error_reset_streams = max.into();
        self
    }

    /// Sets the duration to remember locally reset streams.
    ///
    /// When a stream is explicitly reset by either the client or the server,
    /// the HTTP/2 specification requires that any further frames received for
    /// that stream must be ignored for "some time".
    ///
    /// In order to satisfy the specification, internal state must be maintained
    /// to implement the behavior. This state grows linearly with the number of
    /// streams that are locally reset.
    ///
    /// The `reset_stream_duration` setting configures the max amount of time
    /// this state will be maintained in memory. Once the duration elapses, the
    /// stream state is purged from memory.
    ///
    /// Once the stream has been fully purged from memory, any additional frames
    /// received for that stream will result in a connection level protocol
    /// error, forcing the connection to terminate.
    ///
    /// The default value is determined by the `h2` crate, and is currently
    /// 1 second.
    ///
    /// See the documentation of [`h2::client::Builder::reset_stream_duration`] for more
    /// details.
    ///
    /// [`h2::client::Builder::reset_stream_duration`]: https://docs.rs/h2/client/struct.Builder.html#method.reset_stream_duration
    pub fn reset_stream_duration(&mut self, dur: Duration) -> &mut Self {
        self.h2_builder.reset_stream_duration = Some(dur);
        self
    }

    /// Constructs a connection with the configured options and IO.
    /// See [`client::conn`](crate::client::conn) for more.
    ///
    /// Note, if [`Connection`] is not `await`-ed, [`SendRequest`] will
    /// do nothing.
    pub fn handshake<T, B>(
        &self,
        io: T,
    ) -> impl Future<Output = crate::Result<(SendRequest<B>, Connection<T, B, Ex>)>>
    where
        T: Read + Write + Unpin,
        B: Body + 'static,
        B::Data: Send,
        B::Error: Into<Box<dyn Error + Send + Sync>>,
        Ex: Http2ClientConnExec<B, T> + Unpin,
    {
        let opts = self.clone();

        async move {
            trace!("client handshake HTTP/2");

            let (tx, rx) = dispatch::channel();
            let h2 = proto::h2::client::handshake(io, rx, &opts.h2_builder, opts.exec, opts.timer)
                .await?;
            Ok((
                SendRequest {
                    native_origin: h2.native_connection_origin(),
                    dispatch: tx.unbound(),
                },
                Connection {
                    inner: (PhantomData, h2),
                },
            ))
        }
    }
    /// Exact Send-body source constructor for the named inherited route.
    /// Selects ONE pointer-only existing dispatch FIFO; this grants no base,
    /// source/original or profile authority. Ordinary handshake is unchanged.
    #[cfg(feature = "native-current-funding")]
    pub fn handshake_source_named<T, B>(
        &self,
        io: T,
    ) -> impl Future<Output = crate::Result<(SendRequest<B>, Connection<T, B, Ex>)>>
    where
        T: Read + Write + Unpin,
        B: Body + Send + 'static,
        B::Data: Send,
        B::Error: Into<Box<dyn Error + Send + Sync>>,
        Ex: Http2ClientConnExec<B, T> + Unpin,
    {
        let opts = self.clone();

        async move {
            trace!("client handshake HTTP/2");

            let (tx, rx) = dispatch::channel_source_named();
            let h2 = proto::h2::client::handshake(io, rx, &opts.h2_builder, opts.exec, opts.timer)
                .await?;
            Ok((
                SendRequest {
                    native_origin: h2.native_connection_origin(),
                    dispatch: tx.unbound(),
                },
                Connection {
                    inner: (PhantomData, h2),
                },
            ))
        }
    }
}

#[cfg(test)]
mod tests {

    #[tokio::test]
    #[ignore] // only compilation is checked
    async fn send_sync_executor_of_non_send_futures() {
        #[derive(Clone)]
        struct LocalTokioExecutor;

        impl<F> crate::rt::Executor<F> for LocalTokioExecutor
        where
            F: std::future::Future + 'static, // not requiring `Send`
        {
            fn execute(&self, fut: F) {
                // This will spawn into the currently running `LocalSet`.
                tokio::task::spawn_local(fut);
            }
        }

        #[allow(unused)]
        async fn run(io: impl crate::rt::Read + crate::rt::Write + Unpin + 'static) {
            let (_sender, conn) = crate::client::conn::http2::handshake::<
                _,
                _,
                http_body_util::Empty<bytes::Bytes>,
            >(LocalTokioExecutor, io)
            .await
            .unwrap();

            tokio::task::spawn_local(async move {
                conn.await.unwrap();
            });
        }
    }

    #[tokio::test]
    #[ignore] // only compilation is checked
    async fn not_send_not_sync_executor_of_not_send_futures() {
        #[derive(Clone)]
        struct LocalTokioExecutor {
            _x: std::marker::PhantomData<std::rc::Rc<()>>,
        }

        impl<F> crate::rt::Executor<F> for LocalTokioExecutor
        where
            F: std::future::Future + 'static, // not requiring `Send`
        {
            fn execute(&self, fut: F) {
                // This will spawn into the currently running `LocalSet`.
                tokio::task::spawn_local(fut);
            }
        }

        #[allow(unused)]
        async fn run(io: impl crate::rt::Read + crate::rt::Write + Unpin + 'static) {
            let (_sender, conn) =
                crate::client::conn::http2::handshake::<_, _, http_body_util::Empty<bytes::Bytes>>(
                    LocalTokioExecutor {
                        _x: Default::default(),
                    },
                    io,
                )
                .await
                .unwrap();

            tokio::task::spawn_local(async move {
                conn.await.unwrap();
            });
        }
    }

    #[tokio::test]
    #[ignore] // only compilation is checked
    async fn send_not_sync_executor_of_not_send_futures() {
        #[derive(Clone)]
        struct LocalTokioExecutor {
            _x: std::marker::PhantomData<std::cell::Cell<()>>,
        }

        impl<F> crate::rt::Executor<F> for LocalTokioExecutor
        where
            F: std::future::Future + 'static, // not requiring `Send`
        {
            fn execute(&self, fut: F) {
                // This will spawn into the currently running `LocalSet`.
                tokio::task::spawn_local(fut);
            }
        }

        #[allow(unused)]
        async fn run(io: impl crate::rt::Read + crate::rt::Write + Unpin + 'static) {
            let (_sender, conn) =
                crate::client::conn::http2::handshake::<_, _, http_body_util::Empty<bytes::Bytes>>(
                    LocalTokioExecutor {
                        _x: Default::default(),
                    },
                    io,
                )
                .await
                .unwrap();

            tokio::task::spawn_local(async move {
                conn.await.unwrap();
            });
        }
    }

    #[tokio::test]
    #[ignore] // only compilation is checked
    async fn send_sync_executor_of_send_futures() {
        #[derive(Clone)]
        struct TokioExecutor;

        impl<F> crate::rt::Executor<F> for TokioExecutor
        where
            F: std::future::Future + 'static + Send,
            F::Output: Send + 'static,
        {
            fn execute(&self, fut: F) {
                tokio::task::spawn(fut);
            }
        }

        #[allow(unused)]
        async fn run(io: impl crate::rt::Read + crate::rt::Write + Send + Unpin + 'static) {
            let (_sender, conn) = crate::client::conn::http2::handshake::<
                _,
                _,
                http_body_util::Empty<bytes::Bytes>,
            >(TokioExecutor, io)
            .await
            .unwrap();

            tokio::task::spawn(async move {
                conn.await.unwrap();
            });
        }
    }

    #[tokio::test]
    #[ignore] // only compilation is checked
    async fn send_not_sync_executor_of_send_futures() {
        #[derive(Clone)]
        struct TokioExecutor {
            // !Sync
            _x: std::marker::PhantomData<std::cell::Cell<()>>,
        }

        impl<F> crate::rt::Executor<F> for TokioExecutor
        where
            F: std::future::Future + 'static + Send,
            F::Output: Send + 'static,
        {
            fn execute(&self, fut: F) {
                tokio::task::spawn(fut);
            }
        }

        #[allow(unused)]
        async fn run(io: impl crate::rt::Read + crate::rt::Write + Send + Unpin + 'static) {
            let (_sender, conn) =
                crate::client::conn::http2::handshake::<_, _, http_body_util::Empty<bytes::Bytes>>(
                    TokioExecutor {
                        _x: Default::default(),
                    },
                    io,
                )
                .await
                .unwrap();

            tokio::task::spawn_local(async move {
                // can't use spawn here because when executor is !Send
                conn.await.unwrap();
            });
        }
    }
}

#[cfg(all(test, feature = "native-current-funding"))]
mod ordinary_non_send_body_signature {
    use super::*;
    struct LocalBody {
        _marker: std::rc::Rc<()>,
    }
    impl http_body::Body for LocalBody {
        type Data = bytes::Bytes;
        type Error = std::convert::Infallible;
        fn poll_frame(
            self: Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
            Poll::Ready(None)
        }
        fn is_end_stream(&self) -> bool {
            true
        }
    }
    #[derive(Clone)]
    struct LocalExecutor;
    impl<F: std::future::Future + 'static> crate::rt::Executor<F> for LocalExecutor {
        fn execute(&self, future: F) {
            tokio::task::spawn_local(future);
        }
    }
    struct NeverIo;
    impl crate::rt::Read for NeverIo {
        fn poll_read(
            self: Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
            _: crate::rt::ReadBufCursor<'_>,
        ) -> Poll<std::io::Result<()>> {
            Poll::Pending
        }
    }
    impl crate::rt::Write for NeverIo {
        fn poll_write(
            self: Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
            _: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            Poll::Pending
        }
        fn poll_flush(
            self: Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }
        fn poll_shutdown(
            self: Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> Poll<std::io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }
    // Compile-only regression, like the two original non-Send executor tests.
    // Its never-ready fixture intentionally performs no actual transport IO.
    #[tokio::test]
    #[ignore = "compile-only ordinary non-Send Body signature"]
    async fn unchanged_ordinary_api_accepts_actual_non_send_body() {
        let (_sender, connection) = Builder::new(LocalExecutor)
            .handshake::<_, LocalBody>(NeverIo)
            .await
            .unwrap();
        tokio::task::spawn_local(async move {
            let _ = connection.await;
        });
    }
}
