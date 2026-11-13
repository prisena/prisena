use super::{AddOrigin, Reconnect, SharedExec, UserAgent};
use crate::transport::channel::{ChannelCommand, ChannelReply, NativeChannelBody};
use crate::{
    body::Body,
    transport::{channel::BoxFuture, service::GrpcTimeout, Endpoint},
};
use http::Uri;
use hyper::rt;
use hyper::{client::conn::http2::Builder, rt::Executor};
use hyper_util::rt::TokioTimer;
use std::{
    fmt,
    task::{Context, Poll},
};
use tower::load::Load;
use tower::{
    layer::Layer,
    limit::{concurrency::ConcurrencyLimitLayer, rate::RateLimitLayer},
    util::BoxService,
    ServiceBuilder, ServiceExt,
};
use tower_service::Service;

pub(crate) struct Connection {
    inner: BoxService<ChannelCommand, ChannelReply, crate::BoxError>,
    native_default_tokio: bool,
    native_source_named: bool,
    // Exact source type accessor selected by THIS actual constructor's C.
    // It stores no amount/cache/owner/permission and constructs no Future.
    native_current_layouts: fn(bool) -> [bytes::native_funding::RequestedLayout; 3],
}

impl Connection {
    pub(crate) fn poll_ready_source_native(
        &mut self,
        request: &ChannelCommand,
        _: &mut Context<'_>,
        scope: &bytes::native_funding::ScopeRef,
    ) -> Poll<Result<(), tower::buffer::NativeOwnedError>> {
        use bytes::native_funding::Error;
        let fail = |error| Poll::Ready(Err(tower::buffer::NativeOwnedError::refused(error)));
        if !self.native_source_named || !self.native_default_tokio {
            return fail(Error::ScopeMismatch);
        }
        let actual = if request.reserve.is_some() {
            request
                .reserve
                .as_ref()
                .and_then(|request| request.physical_scope_ref())
        } else {
            request
                .reserved
                .as_ref()
                .and_then(|reservation| reservation.physical_scope_ref())
        };
        if actual.is_none_or(|actual| !actual.is_same_scope(scope)) {
            return fail(Error::ScopeMismatch);
        }
        let Some(origin) = request.native_dispatch.as_ref() else {
            return fail(Error::UnknownOwnership);
        };
        // Fixed named constructor has no rate/concurrency/configured timeout
        // middleware and already established/captured this source ordinarily.
        // Native never reconnects/replaces inherited IO. Actual dispatch close
        // is checked directly; no generic poll_ready/error/future is created.
        if origin.is_closed() {
            return Poll::Ready(Err(tower::buffer::NativeOwnedError::closed()));
        }
        Poll::Ready(Ok(()))
    }

    fn new<C>(connector: C, endpoint: Endpoint, is_lazy: bool, native_source_named: bool) -> Self
    where
        C: Service<Uri> + Send + 'static,
        C::Error: Into<crate::BoxError> + Send,
        C::Future: Send,
        C::Response: rt::Read + rt::Write + Unpin + Send + 'static,
    {
        let native_default_tokio = endpoint.executor.is_native_default_tokio();
        Self {
            inner: if native_source_named {
                BoxService::new_source_named(connection_service(
                    connector,
                    endpoint,
                    is_lazy,
                    native_source_named,
                ))
            } else {
                // Ordinary public connect/lazy retain the original upstream
                // ZST mapper and generic API; no global native conversion.
                BoxService::new(connection_service(
                    connector,
                    endpoint,
                    is_lazy,
                    native_source_named,
                ))
            },
            native_default_tokio,
            native_source_named,
            native_current_layouts: Self::current_future_requested_layouts::<C>,
        }
    }

    /// Quantity only: infer the SAME private concrete service type returned by
    /// the actual constructor, then let Tower measure its actual MapFuture Box.
    /// Generic C never selects a base or grants source eligibility here.
    pub(crate) fn service_box_requested_layout<C>() -> std::alloc::Layout
    where
        C: Service<Uri> + Send + 'static,
        C::Error: Into<crate::BoxError> + Send,
        C::Future: Send,
        C::Response: rt::Read + rt::Write + Unpin + Send + 'static,
    {
        fn actual<C, S>(_: fn(C, Endpoint, bool, bool) -> S) -> std::alloc::Layout
        where
            S: Service<ChannelCommand, Response = ChannelReply, Error = crate::BoxError>
                + Send
                + 'static,
            S::Future: Send + 'static,
        {
            BoxService::<ChannelCommand, ChannelReply, crate::BoxError>::inner_requested_layout::<S>(
            )
        }
        actual(connection_service::<C>)
    }

    pub(crate) fn current_future_requested_layouts<C>(
        reserve: bool,
    ) -> [bytes::native_funding::RequestedLayout; 3]
    where
        C: Service<Uri> + Send + 'static,
        C::Error: Into<crate::BoxError> + Send,
        C::Future: Send,
        C::Response: rt::Read + rt::Write + Unpin + Send + 'static,
    {
        use bytes::native_funding::{RequestedLayout, Role};
        fn actual<C, S>(_: fn(C, Endpoint, bool, bool) -> S) -> std::alloc::Layout
        where
            S: Service<ChannelCommand, Response = ChannelReply, Error = crate::BoxError>,
            S::Future: Send + 'static,
        {
            AddOrigin::<S>::command_future_requested_layout()
        }
        [
            RequestedLayout {
                role: Role::Backing,
                layout: std::alloc::Layout::new::<
                    BoxFuture<'static, Result<ChannelReply, crate::BoxError>>,
                >(),
            },
            RequestedLayout {
                role: Role::Backing,
                layout: actual(connection_inner_service::<C>),
            },
            RequestedLayout {
                role: Role::Backing,
                layout: if reserve {
                    reserve_reply_future_requested_layout()
                } else {
                    reserved_reply_future_requested_layout()
                },
            },
        ]
    }
    pub(crate) async fn connect<C>(
        connector: C,
        endpoint: Endpoint,
    ) -> Result<Self, crate::BoxError>
    where
        C: Service<Uri> + Send + 'static,
        C::Error: Into<crate::BoxError> + Send,
        C::Future: Unpin + Send,
        C::Response: rt::Read + rt::Write + Unpin + Send + 'static,
    {
        Self::new(connector, endpoint, false, false)
            .ready_oneshot()
            .await
    }

    pub(crate) async fn connect_source_named<C>(
        connector: C,
        endpoint: Endpoint,
    ) -> Result<Self, crate::BoxError>
    where
        C: Service<Uri> + Send + 'static,
        C::Error: Into<crate::BoxError> + Send,
        C::Future: Unpin + Send,
        C::Response: rt::Read + rt::Write + Unpin + Send + 'static,
    {
        Self::new(connector, endpoint, false, true)
            .ready_oneshot()
            .await
    }
    pub(crate) fn lazy<C>(connector: C, endpoint: Endpoint) -> Self
    where
        C: Service<Uri> + Send + 'static,
        C::Error: Into<crate::BoxError> + Send,
        C::Future: Send,
        C::Response: rt::Read + rt::Write + Unpin + Send + 'static,
    {
        Self::new(connector, endpoint, true, false)
    }
}

impl Service<ChannelCommand> for Connection {
    type Response = ChannelReply;
    type Error = crate::BoxError;
    type Future = NativeCommandFuture;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Service::poll_ready(&mut self.inner, cx).map_err(Into::into)
    }

    fn call(&mut self, req: ChannelCommand) -> Self::Future {
        if req.capture_origin && self.native_default_tokio {
            // This SAME private Connection is called only by the Channel's
            // existing Buffer Worker. Default SharedExec passes its real
            // Box<Worker<Connection,ChannelCommand>> as a Send unit Future to
            // actual TokioExecutor::execute. Capture happens synchronously in
            // that actual Worker task poll, not when the reply future is polled
            // by its caller. No new task/carrier Arc/connection is created.
            // SAFETY: the source default constructor seals this exact executor;
            // its BoxFuture and unit output are Send. Custom executors do not
            // enter this branch and cannot qualify a native driver source.
            let driver =
                unsafe { tokio::native_current_funding::capture_current_send_task_origin() }.ok();
            let service_layout = if self.native_source_named {
                Some(self.inner.actual_inner_requested_layout())
            } else {
                None
            };
            let future = self.inner.call(req);
            return NativeCommandFuture::ordinary(Box::pin(async move {
                let mut reply = future.await?;
                reply.driver = driver;
                reply.driver_service_layout = service_layout;
                Ok(reply)
            }));
        }
        if req
            .bootstrap
            .as_ref()
            .and_then(|wake| wake.physical_scope_ref())
            .is_some()
        {
            // Native bootstrap uses the actual direct same-source selector
            // path. A legacy generic boxed-service wake is not a fallback.
            return NativeCommandFuture::refused();
        }
        if req.reserved.is_some() || req.reserve.is_some() {
            let reserve = req.reserve.is_some();
            if !self.native_source_named
                || reserve == req.reserved.is_some()
                || reserve == req.request.is_some()
            {
                return NativeCommandFuture::refused();
            }
            let scope = if reserve {
                req.reserve
                    .as_ref()
                    .and_then(|request| request.physical_scope_ref())
            } else {
                req.reserved
                    .as_ref()
                    .and_then(|reserved| reserved.physical_scope_ref())
            };
            let Some(scope) = scope else {
                return NativeCommandFuture::refused();
            };
            let actual = (self.native_current_layouts)(reserve);
            #[cfg(test)]
            actual_service_box_tests::begin_current_future_construction();
            let fee = match scope.reserve_request(bytes::native_funding::AllocationRequest {
                actual: &actual,
                ipc: bytes::native_funding::IpcCharge::Control,
            }) {
                Ok(fee) => fee,
                Err(_) => return NativeCommandFuture::refused(),
            };
            // The actual reply oneshot's independently-paid full Cell contains
            // this concrete F body before construction; the eventual external
            // ResponseFuture container has its own caller current owner. This
            // fee pays ONLY these three inner Boxes, not either outer envelope.
            let scope = scope.clone();
            let future = self.inner.call(req);
            #[cfg(test)]
            actual_service_box_tests::record_current_future_box(
                0,
                future.as_ref().get_ref() as *const _ as *const () as usize,
                std::alloc::Layout::for_value(future.as_ref().get_ref()),
            );
            return NativeCommandFuture::funded(future, fee, scope);
        }
        NativeCommandFuture::ordinary(self.inner.call(req))
    }
}

impl Load for Connection {
    type Metric = usize;

    fn load(&self) -> Self::Metric {
        0
    }
}

impl fmt::Debug for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connection").finish()
    }
}

struct SendRequest {
    inner: hyper::client::conn::http2::SendRequest<NativeChannelBody>,
}

impl From<hyper::client::conn::http2::SendRequest<NativeChannelBody>> for SendRequest {
    fn from(inner: hyper::client::conn::http2::SendRequest<NativeChannelBody>) -> Self {
        Self { inner }
    }
}

impl tower::Service<ChannelCommand> for SendRequest {
    type Response = ChannelReply;
    type Error = crate::BoxError;
    type Future = BoxFuture<'static, Result<Self::Response, Self::Error>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx).map_err(Into::into)
    }

    fn call(&mut self, req: ChannelCommand) -> Self::Future {
        if req.capture_origin {
            let origin = self.inner.native_connection_origin();
            let dispatch = self.inner.native_dispatch_origin();
            return Box::pin(async move {
                let mut reply = ChannelReply::origin(origin);
                reply.dispatch_origin = dispatch;
                Ok(reply)
            });
        }
        if let Some(request) = req.reserve {
            let future = self.inner.reserve_native_current_stream(request);
            let boxed = Box::pin(reserve_reply_future(future));
            #[cfg(test)]
            actual_service_box_tests::record_current_future_box(
                2,
                boxed.as_ref().get_ref() as *const _ as usize,
                std::alloc::Layout::for_value(boxed.as_ref().get_ref()),
            );
            return boxed;
        }
        if let Some(wake) = req.bootstrap {
            let future = self.inner.request_native_bootstrap(wake);
            return Box::pin(async move {
                match future.await {
                    Ok(()) => Ok(ChannelReply::empty()),
                    Err(refused) => {
                        // Dropping a never-queued transient proves no remote
                        // metadata/reader cleanup. Its independent debt stays.
                        drop(refused.unused);
                        Err(Box::new(refused.error) as crate::BoxError)
                    }
                }
            });
        }
        let raw_mode = req.raw_mode;
        let Some(request) = req.request else {
            return Box::pin(async {
                Err(
                    Box::new(std::io::Error::from(std::io::ErrorKind::InvalidData))
                        as crate::BoxError,
                )
            });
        };
        if let Some(reserved) = req.reserved {
            let future = self.inner.send_request_reserved(request, reserved);
            let boxed = Box::pin(reserved_reply_future(future, raw_mode));
            #[cfg(test)]
            actual_service_box_tests::record_current_future_box(
                2,
                boxed.as_ref().get_ref() as *const _ as usize,
                std::alloc::Layout::for_value(boxed.as_ref().get_ref()),
            );
            return boxed;
        }
        let future = self.inner.send_request(request);
        if raw_mode {
            // Existing raw route retains actual Incoming and native Hyper error
            // inline; no Body::new or generic Into<BoxError> erases its owner.
            return Box::pin(async move {
                Ok(match future.await {
                    Ok(response) => ChannelReply::raw_response(response),
                    Err(error) => ChannelReply::native_hyper_failure(error),
                })
            });
        }
        Box::pin(async move {
            future
                .await
                .map_err(Into::into)
                .map(|response| ChannelReply::response(response.map(Body::new)))
        })
    }
}

struct MakeSendRequestService<C> {
    connector: C,
    executor: SharedExec,
    settings: Builder<SharedExec>,
    native_source_named: bool,
}

impl<C> MakeSendRequestService<C> {
    fn new(
        connector: C,
        executor: SharedExec,
        settings: Builder<SharedExec>,
        native_source_named: bool,
    ) -> Self {
        Self {
            connector,
            executor,
            settings,
            native_source_named,
        }
    }
}

impl<C> tower::Service<Uri> for MakeSendRequestService<C>
where
    C: Service<Uri> + Send + 'static,
    C::Error: Into<crate::BoxError> + Send,
    C::Future: Send,
    C::Response: rt::Read + rt::Write + Unpin + Send,
{
    type Response = SendRequest;
    type Error = crate::BoxError;
    type Future = BoxFuture<'static, Result<Self::Response, Self::Error>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.connector.poll_ready(cx).map_err(Into::into)
    }

    fn call(&mut self, req: Uri) -> Self::Future {
        let fut = self.connector.call(req);
        let builder = self.settings.clone();
        let executor = self.executor.clone();
        let native_source_named = self.native_source_named;

        Box::pin(async move {
            let io = fut.await.map_err(Into::into)?;
            let (send_request, conn) = if native_source_named {
                builder.handshake_source_named(io).await?
            } else {
                builder.handshake(io).await?
            };

            Executor::<BoxFuture<'static, ()>>::execute(
                &executor,
                Box::pin(async move {
                    if let Err(e) = conn.await {
                        tracing::debug!("connection task error: {:?}", e);
                    }
                }) as _,
            );

            Ok(SendRequest::from(send_request))
        })
    }
}

// Both the actual BoxService constructor and its independent source quantity
// helper use THIS same function item/opaque return type. No mirror layer tuple,
// guessed sizeof<S> or Future constructor is used by the readonly quote.
fn connection_service<C>(
    connector: C,
    endpoint: Endpoint,
    is_lazy: bool,
    native_source_named: bool,
) -> impl Service<
    ChannelCommand,
    Response = ChannelReply,
    Error = crate::BoxError,
    Future = BoxFuture<'static, Result<ChannelReply, crate::BoxError>>,
> + Send
       + 'static
where
    C: Service<Uri> + Send + 'static,
    C::Error: Into<crate::BoxError> + Send,
    C::Future: Send,
    C::Response: rt::Read + rt::Write + Unpin + Send + 'static,
{
    let origin = endpoint.origin.as_ref().unwrap_or(endpoint.uri()).clone();
    AddOrigin::new(
        connection_inner_service(connector, endpoint, is_lazy, native_source_named),
        origin,
    )
}
fn connection_inner_service<C>(
    connector: C,
    endpoint: Endpoint,
    is_lazy: bool,
    native_source_named: bool,
) -> impl Service<
    ChannelCommand,
    Response = ChannelReply,
    Error = crate::BoxError,
    Future: Send + 'static,
> + Send
       + 'static
where
    C: Service<Uri> + Send + 'static,
    C::Error: Into<crate::BoxError> + Send,
    C::Future: Send,
    C::Response: rt::Read + rt::Write + Unpin + Send + 'static,
{
    let mut settings: Builder<SharedExec> = Builder::new(endpoint.executor.clone())
        .initial_stream_window_size(endpoint.init_stream_window_size)
        .initial_connection_window_size(endpoint.init_connection_window_size)
        .keep_alive_interval(endpoint.http2_keep_alive_interval)
        .timer(TokioTimer::new())
        .clone();

    if let Some(val) = endpoint.max_frame_size {
        settings.max_frame_size(val);
    }

    if let Some(val) = endpoint.http2_keep_alive_timeout {
        settings.keep_alive_timeout(val);
    }

    if let Some(val) = endpoint.http2_keep_alive_while_idle {
        settings.keep_alive_while_idle(val);
    }

    if let Some(val) = endpoint.http2_adaptive_window {
        settings.adaptive_window(val);
    }

    if let Some(val) = endpoint.http2_header_table_size {
        settings.header_table_size(val);
    }

    if let Some(val) = endpoint.http2_max_header_list_size {
        settings.max_header_list_size(val);
    }

    let stack = ServiceBuilder::new()
        .layer_fn(|s| UserAgent::new(s, endpoint.user_agent.clone()))
        .layer_fn(|s| GrpcTimeout::new(s, endpoint.timeout))
        .option_layer(endpoint.concurrency_limit.map(ConcurrencyLimitLayer::new))
        .option_layer(endpoint.rate_limit.map(|(l, d)| RateLimitLayer::new(l, d)))
        .into_inner();

    let make_service = MakeSendRequestService::new(
        connector,
        endpoint.executor.clone(),
        settings,
        native_source_named,
    );

    let conn = Reconnect::new(make_service, endpoint.uri().clone(), is_lazy);

    stack.layer(conn)
}

#[cfg(test)]
pub(super) mod actual_service_box_tests {
    use super::*;
    use bytes::native_funding::{
        AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, IpcCharge,
        RequestedLayout, Role, ScopeRef,
    };
    use std::{
        alloc::{GlobalAlloc, Layout, System},
        cell::Cell,
        sync::{
            atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
            Arc, Mutex,
        },
    };
    static SERIAL: Mutex<()> = Mutex::new(());
    static WANT_SIZE: AtomicUsize = AtomicUsize::new(0);
    static WANT_ALIGN: AtomicUsize = AtomicUsize::new(0);
    static POINTER: AtomicUsize = AtomicUsize::new(0);
    static ALLOCS: AtomicUsize = AtomicUsize::new(0);
    static FREED: AtomicBool = AtomicBool::new(false);
    thread_local! {static WATCH:Cell<bool>=const{Cell::new(false)};}
    struct Observed;
    // SAFETY: all allocation and deallocation delegate unchanged to System;
    // observation is limited to one actual constructor on this fixture thread.
    unsafe impl GlobalAlloc for Observed {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let pointer = unsafe { System.alloc(layout) };
            if !pointer.is_null()
                && WATCH.try_with(Cell::get).unwrap_or(false)
                && layout.size() == WANT_SIZE.load(Ordering::Acquire)
                && layout.align() == WANT_ALIGN.load(Ordering::Acquire)
            {
                ALLOCS.fetch_add(1, Ordering::AcqRel);
                let _ = POINTER.compare_exchange(
                    0,
                    pointer as usize,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
            }
            pointer
        }
        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            let generation = CURRENT_GENERATION.load(Ordering::SeqCst);
            let keys: [(usize, usize, usize, u64); 3] = std::array::from_fn(|index| {
                (
                    CURRENT_POINTERS[index].load(Ordering::SeqCst),
                    CURRENT_LAYOUTS[index].0.load(Ordering::SeqCst),
                    CURRENT_LAYOUTS[index].1.load(Ordering::SeqCst),
                    CURRENT_BOX_GENERATIONS[index].load(Ordering::SeqCst),
                )
            });
            let matched: [bool; 3] = std::array::from_fn(|index| {
                CURRENT_ACTIVE.load(Ordering::SeqCst)
                    && keys[index] == (pointer as usize, layout.size(), layout.align(), generation)
            });
            // Capture actual data pointer/Layout/generation BEFORE System free;
            // reused allocations or another case cannot claim this event.
            unsafe { System.dealloc(pointer, layout) };
            if POINTER.load(Ordering::Acquire) == pointer as usize {
                FREED.store(true, Ordering::Release);
            }
            for index in 0..3 {
                if matched[index]
                    && CURRENT_ACTIVE.load(Ordering::SeqCst)
                    && CURRENT_GENERATION.load(Ordering::SeqCst) == generation
                    && (
                        CURRENT_POINTERS[index].load(Ordering::SeqCst),
                        CURRENT_LAYOUTS[index].0.load(Ordering::SeqCst),
                        CURRENT_LAYOUTS[index].1.load(Ordering::SeqCst),
                        CURRENT_BOX_GENERATIONS[index].load(Ordering::SeqCst),
                    ) == keys[index]
                {
                    CURRENT_FREED[index].store(true, Ordering::SeqCst);
                }
            }
        }
    }
    #[global_allocator]
    static ALLOCATOR: Observed = Observed;
    struct NeverConnector;
    impl Service<Uri> for NeverConnector {
        type Response = hyper_util::rt::TokioIo<tokio::io::DuplexStream>;
        type Error = std::io::Error;
        type Future = std::future::Ready<Result<Self::Response, Self::Error>>;
        fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
            Poll::Ready(Ok(()))
        }
        fn call(&mut self, _: Uri) -> Self::Future {
            std::future::ready(Err(std::io::ErrorKind::NotConnected.into()))
        }
    }
    struct Original {
        live: AtomicUsize,
        expected: [RequestedLayout; 4],
    }
    struct Paid(Arc<Original>, usize);
    // SAFETY: isolated source lifetime fixture only, not application currency.
    // The actual nested mapped-service System free must precede credit, and
    // Tokio's real source deallocator calls this only after all task refs die.
    unsafe impl AllocationOwner for Paid {
        fn destroy(self: Box<Self>) {
            #[inline(never)]
            #[allow(clippy::boxed_local)]
            fn unbox(value: Box<Paid>) -> Paid {
                *value
            }
            let fee = unbox(self);
            assert!(
                FREED.load(Ordering::Acquire),
                "actual mapped-service Box System free BEFORE its containing Task invoice credits"
            );
            fee.0.live.fetch_sub(fee.1, Ordering::AcqRel);
        }
    }
    // SAFETY: finite exact source-family/layout fixture. No native original,
    // Source/profile, base scope or real Host/Worker funding is issued here.
    unsafe impl AllocationScope for Original {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
            Err(Error::ScopeMismatch)
        }
        fn reserve_request(
            self: Arc<Self>,
            request: AllocationRequest<'_>,
        ) -> Result<Charge, Error> {
            if request.ipc != IpcCharge::Control
                || request.actual.len() != 4
                || !request
                    .actual
                    .iter()
                    .zip(&self.expected)
                    .all(|(a, b)| a.role == b.role && a.layout == b.layout)
            {
                return Err(Error::InvalidRequest);
            }
            let amount = request
                .actual
                .iter()
                .map(|actual| actual.layout.size())
                .sum();
            self.live.fetch_add(amount, Ordering::AcqRel);
            // SAFETY: component original debit precedes actual task invoice.
            Ok(unsafe { Charge::from_prepaid_owner(Box::new(Paid(self, amount))) })
        }
    }
    static CURRENT_ACTIVE: AtomicBool = AtomicBool::new(false);
    static CURRENT_GENERATION: AtomicU64 = AtomicU64::new(1);
    static CURRENT_BOX_GENERATIONS: [AtomicU64; 3] =
        [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
    static CURRENT_LAYOUTS: [(AtomicUsize, AtomicUsize); 3] = [
        (AtomicUsize::new(0), AtomicUsize::new(0)),
        (AtomicUsize::new(0), AtomicUsize::new(0)),
        (AtomicUsize::new(0), AtomicUsize::new(0)),
    ];
    static CURRENT_POINTERS: [AtomicUsize; 3] = [
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        AtomicUsize::new(0),
    ];
    static CURRENT_FREED: [AtomicBool; 3] = [
        AtomicBool::new(false),
        AtomicBool::new(false),
        AtomicBool::new(false),
    ];
    static CURRENT_CONSTRUCTORS: AtomicUsize = AtomicUsize::new(0);
    static CURRENT_UNPAID: AtomicUsize = AtomicUsize::new(0);
    thread_local! {static CURRENT_PAID:Cell<bool>=const{Cell::new(false)};}
    pub(crate) fn begin_current_future_construction() {
        if CURRENT_ACTIVE.load(Ordering::Acquire) {
            CURRENT_PAID.with(|paid| paid.set(false));
        }
    }
    pub(crate) fn record_current_future_box(index: usize, pointer: usize, layout: Layout) {
        if !CURRENT_ACTIVE.load(Ordering::Acquire) {
            return;
        }
        if !CURRENT_PAID.with(Cell::get) {
            CURRENT_UNPAID.fetch_add(1, Ordering::AcqRel);
        }
        assert_ne!(pointer, 0);
        assert_eq!(
            CURRENT_POINTERS[index].swap(pointer, Ordering::AcqRel),
            0,
            "one actual selected Box per fixed source factory"
        );
        CURRENT_LAYOUTS[index]
            .0
            .store(layout.size(), Ordering::SeqCst);
        CURRENT_LAYOUTS[index]
            .1
            .store(layout.align(), Ordering::SeqCst);
        CURRENT_BOX_GENERATIONS[index]
            .store(CURRENT_GENERATION.load(Ordering::SeqCst), Ordering::SeqCst);
        CURRENT_CONSTRUCTORS.fetch_add(1, Ordering::AcqRel);
    }
    #[test]
    fn actual_named_mapped_service_box_system_free_precedes_final_actual_task_invoice_credit() {
        let _serial = SERIAL.lock().unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async{
            let endpoint=Endpoint::from_static("http://source-fixture.invalid");
            let layout=Connection::service_box_requested_layout::<NeverConnector>();
            WANT_SIZE.store(layout.size(),Ordering::Release);WANT_ALIGN.store(layout.align(),Ordering::Release);
            POINTER.store(0,Ordering::Release);ALLOCS.store(0,Ordering::Release);FREED.store(false,Ordering::Release);
            WATCH.with(|watch|watch.set(true));
            // This real ordinary-born constructor selects the SAME named
            // actual private factory used by the independent quantity helper.
            let mut service=Connection::new(NeverConnector,endpoint,false,true);
            WATCH.with(|watch|watch.set(false));
            assert_eq!(service.inner.actual_inner_requested_layout(),layout);
            assert_eq!(ALLOCS.load(Ordering::Acquire),1);assert_ne!(POINTER.load(Ordering::Acquire),0);
            let (publish,receive)=tokio::sync::oneshot::channel();let (release,held)=tokio::sync::oneshot::channel();
            let work=async move{
                // SAFETY: actual source fixture is explicitly boxed Send with
                // unit output, matching the source Task primitive's contract.
                let origin=unsafe{tokio::native_current_funding::capture_current_send_task_origin()}.unwrap();
                publish.send(origin).unwrap();held.await.unwrap();drop(service);
            };
            let work_layout=Layout::for_value(&work);
            let boxed:std::pin::Pin<Box<dyn std::future::Future<Output=()>+Send>>=Box::pin(work);
            let task=tokio::spawn(boxed);let origin=receive.await.unwrap();let task_layouts=origin.requested_layouts();
            let actual=[task_layouts[0],task_layouts[1],RequestedLayout{role:Role::Backing,layout:work_layout},RequestedLayout{role:Role::Backing,layout}];
            let original=Arc::new(Original{live:AtomicUsize::new(0),expected:actual});
            // SAFETY: finite component current, never a native application issuer.
            let scope=unsafe{ScopeRef::from_prepaid_scope(original.clone())};
            assert!(!origin.check_original(&scope).unwrap());let fee=scope.reserve_request(AllocationRequest{actual:&actual,ipc:IpcCharge::Control}).unwrap();
            // SAFETY: real ordinary source task owns both actual work Box and
            // nested mapped-service Box, all paid by this finite source fixture.
            unsafe{origin.attach_prepaid_owner(&scope,fee)}.unwrap();let alias=origin.clone();
            release.send(()).unwrap();task.await.unwrap();assert!(FREED.load(Ordering::Acquire));
            assert!(original.live.load(Ordering::Acquire)>0,"Box/Ready/Join completion does not free Task aliases or credit its invoice");
            drop(origin);assert!(original.live.load(Ordering::Acquire)>0);drop(alias);
            assert_eq!(original.live.load(Ordering::Acquire),0,"only final actual Task source reference returns the original after System nested Box free");
        });
        WANT_SIZE.store(0, Ordering::Release);
        POINTER.store(0, Ordering::Release);
    }

    struct OnceFixtureConnector(Option<tokio::io::DuplexStream>);
    impl Service<Uri> for OnceFixtureConnector {
        type Response = hyper_util::rt::TokioIo<tokio::io::DuplexStream>;
        type Error = std::io::Error;
        type Future = std::future::Ready<Result<Self::Response, Self::Error>>;
        fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
            Poll::Ready(Ok(()))
        }
        fn call(&mut self, _: Uri) -> Self::Future {
            std::future::ready(
                self.0
                    .take()
                    .map(hyper_util::rt::TokioIo::new)
                    .ok_or_else(|| std::io::ErrorKind::NotConnected.into()),
            )
        }
    }
    struct CurrentOriginal {
        bundle: [RequestedLayout; 3],
        bundle_live: AtomicUsize,
        bundle_calls: AtomicUsize,
        refuse: AtomicBool,
    }
    struct CurrentPaid {
        original: Arc<CurrentOriginal>,
        amount: usize,
        bundle: bool,
    }
    // SAFETY: finite source-only fixture. Only its three-Box obligation is
    // asserted here; deeper transport/control payments are not qualified as a
    // native application account or complete source by this fixture bank.
    unsafe impl AllocationOwner for CurrentPaid {
        fn destroy(self: Box<Self>) {
            #[inline(never)]
            #[allow(clippy::boxed_local)]
            fn unbox(value: Box<CurrentPaid>) -> CurrentPaid {
                *value
            }
            let value = unbox(self);
            if value.bundle {
                assert!(
                    CURRENT_FREED
                        .iter()
                        .all(|freed| freed.load(Ordering::Acquire)),
                    "all THREE actual System Future Boxes free before bundle credit"
                );
                value
                    .original
                    .bundle_live
                    .fetch_sub(value.amount, Ordering::AcqRel);
            }
        }
    }
    // SAFETY: finite isolated actual-source IO fixture, never production
    // currency, Source, base/profile, Worker/process or reader qualification.
    // Non-bundle requests only let the real existing source graph run; this
    // test claims prepayment/System ordering ONLY for the exact named bundle.
    unsafe impl AllocationScope for CurrentOriginal {
        // Finite source-only fixture: dispatch by the explicit pinned source
        // operation BEFORE its independently checked layouts/IPC. This grants
        // no application original, source/profile or generic payer authority.
        fn reserve_source_request(
            self: Arc<Self>,
            source: bytes::native_funding::SourceAllocationRequest<'_>,
        ) -> Result<bytes::native_funding::Charge, bytes::native_funding::Error> {
            if !matches!(
                source.operation(),
                bytes::native_funding::SourceOperation::H2RecvEvent
                    | bytes::native_funding::SourceOperation::H2SendFrame
                    | bytes::native_funding::SourceOperation::H2EncoderData
                    | bytes::native_funding::SourceOperation::H2EncoderContinuation
            ) {
                return Err(bytes::native_funding::Error::InvalidRequest);
            }
            self.reserve_request(source.request())
        }

        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
            Err(Error::ScopeMismatch)
        }
        fn reserve_request(
            self: Arc<Self>,
            request: AllocationRequest<'_>,
        ) -> Result<Charge, Error> {
            request.total_ipc_bytes()?;
            let bundle = CURRENT_ACTIVE.load(Ordering::Acquire)
                && request.actual.len() == 3
                && request
                    .actual
                    .iter()
                    .zip(&self.bundle)
                    .all(|(a, b)| a.role == b.role && a.layout == b.layout);
            let amount = request
                .actual
                .iter()
                .map(|actual| actual.layout.size())
                .sum();
            if bundle {
                self.bundle_calls.fetch_add(1, Ordering::AcqRel);
                if self.refuse.load(Ordering::Acquire) {
                    return Err(Error::Refused);
                }
                if request.ipc != IpcCharge::Control {
                    return Err(Error::InvalidRequest);
                }
                self.bundle_live.fetch_add(amount, Ordering::AcqRel);
                CURRENT_PAID.with(|paid| paid.set(true));
            }
            // SAFETY: finite fixture paid the exact constructor obligation;
            // unlike application currency it deliberately qualifies no profile.
            Ok(unsafe {
                Charge::from_prepaid_owner(Box::new(CurrentPaid {
                    original: self,
                    amount,
                    bundle,
                }))
            })
        }
    }
    struct CurrentRequestOwner;
    // SAFETY: isolated source IO fixture controller only, not an authenticated
    // application epoch, original account, native Host or process-reap receipt.
    unsafe impl hyper::client::conn::http2::NativeCurrentStreamOwner for CurrentRequestOwner {
        fn connection_epoch(&self) -> u64 {
            7
        }
        fn destroy(self: Box<Self>) {
            drop(self);
        }
    }
    async fn actual_current_three_box_case(mode: u8) {
        use crate::transport::channel::Channel;
        use bytes::native_funding::ConnectionControlScopeRef;
        let bundle =
            Channel::timed_inherited_command_future_requested_layouts::<OnceFixtureConnector>();
        let original = Arc::new(CurrentOriginal {
            bundle,
            bundle_live: AtomicUsize::new(0),
            bundle_calls: AtomicUsize::new(0),
            refuse: AtomicBool::new(mode == 2),
        });
        // SAFETY: explicit finite source IO fixture banks; neither is a native
        // account/allowance or complete Source/persistent-base qualification.
        let scope = unsafe { ScopeRef::from_prepaid_scope(original.clone()) };
        let base = unsafe { ConnectionControlScopeRef::from_prepaid_scope(scope.clone()) };
        let (client, peer) = tokio::io::duplex(16 * 1024);
        let server = tokio::spawn(async move {
            let service = hyper::service::service_fn(
                |_request: hyper::Request<hyper::body::Incoming>| async {
                    Ok::<_, std::convert::Infallible>(hyper::Response::new(Body::empty()))
                },
            );
            let _ = hyper::server::conn::http2::Builder::new(hyper_util::rt::TokioExecutor::new())
                .serve_connection(hyper_util::rt::TokioIo::new(peer), service)
                .await;
        });
        let endpoint = Endpoint::from_static("http://source-fixture.invalid")
            .connect_timeout(std::time::Duration::from_secs(2));
        let mut channel = endpoint
            .connect_with_source_named_connector(OnceFixtureConnector(Some(client)))
            .await
            .unwrap();
        let origin = channel.capture_native_connection_origin().await.unwrap();
        // SAFETY: exact existing ordinary fixture source, not native admission.
        let _keeper = unsafe { channel.try_install_native_buffer_base(&origin, &base) }.unwrap();
        let mut native = unsafe { channel.try_clone_native_buffer(&origin, &base) }.unwrap();
        let request = unsafe {
            hyper::client::conn::http2::NativeCurrentStreamRequest::from_prepaid_owner(Box::new(
                CurrentRequestOwner,
            ))
        }
        .attach_physical_scope(scope.clone());
        let reservation = native.reserve_native_current_stream(request).await.unwrap();
        let mut service =
            unsafe { native.try_for_native_current(reservation, &origin, &base) }.unwrap();
        for pointer in &CURRENT_POINTERS {
            pointer.store(0, Ordering::Release);
        }
        for freed in &CURRENT_FREED {
            freed.store(false, Ordering::Release);
        }
        CURRENT_CONSTRUCTORS.store(0, Ordering::Release);
        CURRENT_UNPAID.store(0, Ordering::Release);
        CURRENT_GENERATION.fetch_add(1, Ordering::SeqCst);
        CURRENT_ACTIVE.store(true, Ordering::SeqCst);
        std::future::poll_fn(|cx| Service::<http::Request<Body>>::poll_ready(&mut service, cx))
            .await
            .unwrap();
        let mut future = Box::pin(Service::<http::Request<Body>>::call(
            &mut service,
            http::Request::builder()
                .uri("/fixture")
                .body(Body::empty())
                .unwrap(),
        ));
        if mode == 1 {
            // Drive the actual returned response until its selected constructor
            // ran, then cancel the SAME retained outer response before ready.
            std::future::poll_fn(|cx| {
                let _ = future.as_mut().poll(cx);
                if original.bundle_calls.load(Ordering::Acquire) > 0 {
                    Poll::Ready(())
                } else {
                    cx.waker().wake_by_ref();
                    Poll::Pending
                }
            })
            .await;
        } else {
            // Borrowing the future for await preserves its actual outer owner
            // even after Ready/error; inner boxes must retain their real debt.
            let _ = tokio::time::timeout(std::time::Duration::from_secs(3), future.as_mut())
                .await
                .unwrap();
        }
        assert_eq!(original.bundle_calls.load(Ordering::Acquire), 1);
        assert_eq!(
            CURRENT_UNPAID.load(Ordering::Acquire),
            0,
            "none of the actual three constructors may precede same-original bundle debit"
        );
        if mode == 2 {
            assert_eq!(
                CURRENT_CONSTRUCTORS.load(Ordering::Acquire),
                0,
                "refusal constructs no prefix of the three Futures and allocates no error Future"
            );
            assert_eq!(original.bundle_live.load(Ordering::Acquire), 0);
        } else {
            assert_eq!(CURRENT_CONSTRUCTORS.load(Ordering::Acquire), 3);
            assert!(CURRENT_POINTERS
                .iter()
                .all(|pointer| pointer.load(Ordering::Acquire) != 0));
            assert!(
                original.bundle_live.load(Ordering::Acquire) > 0,
                "Ready/error/cancel intent does not free still-owned Future Boxes"
            );
            assert!(
                !CURRENT_FREED[0].load(Ordering::Acquire),
                "last boxed MapFuture remains owned after Ready/error"
            );
        }
        drop(future);
        assert_eq!(original.bundle_live.load(Ordering::Acquire), 0);
        if mode != 2 {
            assert!(CURRENT_FREED
                .iter()
                .all(|freed| freed.load(Ordering::Acquire)));
        }
        CURRENT_ACTIVE.store(false, Ordering::Release);
        for pointer in &CURRENT_POINTERS {
            pointer.store(0, Ordering::Release);
        }
        drop(service);
        drop(native);
        drop(channel);
        drop(origin);
        server.abort();
        let _ = server.await;
    }
    async fn actual_current_typed_three_box_case(mode: u8) {
        use crate::transport::channel::Channel;
        use bytes::native_funding::ConnectionControlScopeRef;
        let bundle =
            Channel::timed_inherited_command_future_requested_layouts::<OnceFixtureConnector>();
        let original = Arc::new(CurrentOriginal {
            bundle,
            bundle_live: AtomicUsize::new(0),
            bundle_calls: AtomicUsize::new(0),
            refuse: AtomicBool::new(mode == 2),
        });
        // SAFETY: explicit finite source IO fixture banks; neither is a native
        // account/allowance or complete Source/persistent-base qualification.
        let scope = unsafe { ScopeRef::from_prepaid_scope(original.clone()) };
        let base = unsafe { ConnectionControlScopeRef::from_prepaid_scope(scope.clone()) };
        let (client, peer) = tokio::io::duplex(16 * 1024);
        let server = tokio::spawn(async move {
            let service = hyper::service::service_fn(
                |_request: hyper::Request<hyper::body::Incoming>| async {
                    Ok::<_, std::convert::Infallible>(hyper::Response::new(Body::empty()))
                },
            );
            let _ = hyper::server::conn::http2::Builder::new(hyper_util::rt::TokioExecutor::new())
                .serve_connection(hyper_util::rt::TokioIo::new(peer), service)
                .await;
        });
        let endpoint = Endpoint::from_static("http://source-fixture.invalid")
            .connect_timeout(std::time::Duration::from_secs(2));
        let mut channel = endpoint
            .connect_with_source_named_connector(OnceFixtureConnector(Some(client)))
            .await
            .unwrap();
        let origin = channel.capture_native_connection_origin().await.unwrap();
        // SAFETY: exact existing ordinary fixture source, not native admission.
        let _keeper = unsafe { channel.try_install_native_buffer_base(&origin, &base) }.unwrap();
        let mut native = unsafe { channel.try_clone_native_buffer(&origin, &base) }.unwrap();
        let request = unsafe {
            hyper::client::conn::http2::NativeCurrentStreamRequest::from_prepaid_owner(Box::new(
                CurrentRequestOwner,
            ))
        }
        .attach_physical_scope(scope.clone());
        let reservation = native
            .reserve_native_current_stream_owned(request)
            .await
            .unwrap();
        let mut service =
            unsafe { native.try_for_native_current(reservation, &origin, &base) }.unwrap();
        for pointer in &CURRENT_POINTERS {
            pointer.store(0, Ordering::Release);
        }
        for freed in &CURRENT_FREED {
            freed.store(false, Ordering::Release);
        }
        CURRENT_CONSTRUCTORS.store(0, Ordering::Release);
        CURRENT_UNPAID.store(0, Ordering::Release);
        CURRENT_GENERATION.fetch_add(1, Ordering::SeqCst);
        CURRENT_ACTIVE.store(true, Ordering::SeqCst);
        std::future::poll_fn(|cx| service.poll_ready_owned(cx))
            .await
            .unwrap();
        let mut future = Box::pin(
            service.call_owned(
                http::Request::builder()
                    .uri("/fixture")
                    .body(Body::empty())
                    .unwrap(),
            ),
        );
        if mode == 1 {
            // Drive the actual returned response until its selected constructor
            // ran, then cancel the SAME retained outer response before ready.
            std::future::poll_fn(|cx| {
                let _ = future.as_mut().poll(cx);
                if original.bundle_calls.load(Ordering::Acquire) > 0 {
                    Poll::Ready(())
                } else {
                    cx.waker().wake_by_ref();
                    Poll::Pending
                }
            })
            .await;
        } else {
            // Borrowing the future for await preserves its actual outer owner
            // even after Ready/error; inner boxes must retain their real debt.
            let _ = tokio::time::timeout(std::time::Duration::from_secs(3), future.as_mut())
                .await
                .unwrap();
        }
        assert_eq!(original.bundle_calls.load(Ordering::Acquire), 1);
        assert_eq!(
            CURRENT_UNPAID.load(Ordering::Acquire),
            0,
            "none of the actual three constructors may precede same-original bundle debit"
        );
        if mode == 2 {
            assert_eq!(
                CURRENT_CONSTRUCTORS.load(Ordering::Acquire),
                0,
                "refusal constructs no prefix of the three Futures and allocates no error Future"
            );
            assert_eq!(original.bundle_live.load(Ordering::Acquire), 0);
        } else {
            assert_eq!(CURRENT_CONSTRUCTORS.load(Ordering::Acquire), 3);
            assert!(CURRENT_POINTERS
                .iter()
                .all(|pointer| pointer.load(Ordering::Acquire) != 0));
            assert!(
                original.bundle_live.load(Ordering::Acquire) > 0,
                "Ready/error/cancel intent does not free still-owned Future Boxes"
            );
            assert!(
                !CURRENT_FREED[0].load(Ordering::Acquire),
                "last boxed MapFuture remains owned after Ready/error"
            );
        }
        drop(future);
        assert_eq!(original.bundle_live.load(Ordering::Acquire), 0);
        if mode != 2 {
            assert!(CURRENT_FREED
                .iter()
                .all(|freed| freed.load(Ordering::Acquire)));
        }
        CURRENT_ACTIVE.store(false, Ordering::Release);
        for pointer in &CURRENT_POINTERS {
            pointer.store(0, Ordering::Release);
        }
        drop(service);
        drop(native);
        drop(channel);
        drop(origin);
        server.abort();
        let _ = server.await;
    }
    #[test]
    fn actual_typed_native_reply_stage_three_boxes_ready_keeps_last_owner_until_outer_system_free()
    {
        let _serial = SERIAL.lock().unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(actual_current_typed_three_box_case(0));
    }
    #[test]
    fn actual_typed_native_reply_stage_three_boxes_cancel_owns_all_current_fees_until_drop() {
        let _serial = SERIAL.lock().unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(actual_current_typed_three_box_case(1));
    }
    #[test]
    fn actual_typed_native_reply_stage_three_boxes_refused_original_has_zero_prefix_and_no_boxerror_fallback(
    ) {
        let _serial = SERIAL.lock().unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(actual_current_typed_three_box_case(2));
    }
    #[test]
    fn actual_current_three_future_boxes_ready_retains_last_box_until_outer_drop_system_free_before_credit(
    ) {
        let _serial = SERIAL.lock().unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(actual_current_three_box_case(0));
    }
    #[test]
    fn actual_current_three_future_boxes_cancel_drops_actual_boxes_before_original_credit() {
        let _serial = SERIAL.lock().unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(actual_current_three_box_case(1));
    }
    #[test]
    fn actual_current_three_future_boxes_refused_original_constructs_no_prefix_or_fallback() {
        let _serial = SERIAL.lock().unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(actual_current_three_box_case(2));
    }
}

async fn reserved_reply_future<F>(
    future: F,
    raw_mode: bool,
) -> Result<ChannelReply, crate::BoxError>
where
    F: std::future::Future<Output = hyper::Result<http::Response<hyper::body::Incoming>>>
        + Send
        + 'static,
{
    Ok(match future.await {
        Ok(response) if raw_mode => ChannelReply::raw_response(response),
        Ok(response) => ChannelReply::response(response.map(Body::new)),
        Err(error) => ChannelReply::native_hyper_failure(error),
    })
}
fn reserved_reply_future_requested_layout() -> std::alloc::Layout {
    fn actual<F>(
        _: fn(
            &mut hyper::client::conn::http2::SendRequest<NativeChannelBody>,
            http::Request<NativeChannelBody>,
            hyper::client::conn::http2::NativeCurrentStreamReservation,
        ) -> F,
    ) -> std::alloc::Layout
    where
        F: std::future::Future<Output = hyper::Result<http::Response<hyper::body::Incoming>>>
            + Send
            + 'static,
    {
        fn mapped<F, M>(_: fn(F, bool) -> M) -> std::alloc::Layout {
            std::alloc::Layout::new::<M>()
        }
        mapped(reserved_reply_future::<F>)
    }
    actual(hyper::client::conn::http2::SendRequest::<NativeChannelBody>::send_request_reserved)
}
/// Concrete per-command by-value source owner. It is carried in the existing
/// original-paid reply Cell/ResponseFuture; no wrapper Box/queue/task is added.
/// Its charge covers three nested Boxes only. Actual outer Cell/Future owners
/// independently cover this complete body and retain their own physical fees.
pub(crate) struct NativeCommandFuture {
    inner: Option<BoxFuture<'static, Result<ChannelReply, crate::BoxError>>>,
    fee: std::mem::ManuallyDrop<Option<bytes::native_funding::Charge>>,
    scope: std::mem::ManuallyDrop<Option<bytes::native_funding::ScopeRef>>,
}
impl NativeCommandFuture {
    pub(crate) fn ordinary(
        inner: BoxFuture<'static, Result<ChannelReply, crate::BoxError>>,
    ) -> Self {
        Self {
            inner: Some(inner),
            fee: std::mem::ManuallyDrop::new(None),
            scope: std::mem::ManuallyDrop::new(None),
        }
    }
    fn funded(
        inner: BoxFuture<'static, Result<ChannelReply, crate::BoxError>>,
        fee: bytes::native_funding::Charge,
        scope: bytes::native_funding::ScopeRef,
    ) -> Self {
        Self {
            inner: Some(inner),
            fee: std::mem::ManuallyDrop::new(Some(fee)),
            scope: std::mem::ManuallyDrop::new(Some(scope)),
        }
    }
    fn refused() -> Self {
        Self {
            inner: None,
            fee: std::mem::ManuallyDrop::new(None),
            scope: std::mem::ManuallyDrop::new(None),
        }
    }
}
impl std::future::Future for NativeCommandFuture {
    type Output = Result<ChannelReply, crate::BoxError>;
    fn poll(mut self: std::pin::Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match self.inner.as_mut() {
            Some(inner) => inner.as_mut().poll(cx),
            None => Poll::Ready(Err(Box::new(NativeCommandRefused))),
        }
    }
}
impl Drop for NativeCommandFuture {
    fn drop(&mut self) {
        // Ready/error/cancel never takes the last Box early. Destroy all three
        // actual nested Future Boxes before consuming the real fee-owner Box;
        // panic protects the complete original fee/scope in ManuallyDrop.
        drop(self.inner.take());
        // SAFETY: unique consuming finalizer after complete nested Box free.
        drop(unsafe { std::mem::ManuallyDrop::take(&mut self.fee) });
        // SAFETY: same original source reference follows its real charge Box.
        drop(unsafe { std::mem::ManuallyDrop::take(&mut self.scope) });
    }
}
impl std::fmt::Debug for NativeCommandFuture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeCommandFuture")
            .finish_non_exhaustive()
    }
}
#[derive(Debug)]
struct NativeCommandRefused;
impl std::fmt::Display for NativeCommandRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("native command original constructor payment refused")
    }
}
impl std::error::Error for NativeCommandRefused {}

async fn reserve_reply_future<F>(future: F) -> Result<ChannelReply, crate::BoxError>
where
    F: std::future::Future<
            Output = hyper::Result<hyper::client::conn::http2::NativeCurrentStreamReservation>,
        > + Send
        + 'static,
{
    Ok(match future.await {
        Ok(reservation) => ChannelReply::reserved(reservation),
        Err(error) => ChannelReply::native_hyper_failure(error),
    })
}
fn reserve_reply_future_requested_layout() -> std::alloc::Layout {
    fn actual<F>(
        _: fn(
            &mut hyper::client::conn::http2::SendRequest<NativeChannelBody>,
            hyper::client::conn::http2::NativeCurrentStreamRequest,
        ) -> F,
    ) -> std::alloc::Layout
    where
        F: std::future::Future<
                Output = hyper::Result<hyper::client::conn::http2::NativeCurrentStreamReservation>,
            > + Send
            + 'static,
    {
        fn mapped<F, M>(_: fn(F) -> M) -> std::alloc::Layout {
            std::alloc::Layout::new::<M>()
        }
        mapped(reserve_reply_future::<F>)
    }
    actual(
        hyper::client::conn::http2::SendRequest::<NativeChannelBody>::reserve_native_current_stream,
    )
}
