//! Client implementation and builder.

mod endpoint;
#[cfg(feature = "server")]
mod native_raw;
#[cfg(feature = "server")]
pub(crate) use native_raw::NativeChannelBody;
#[cfg(feature = "server")]
pub use native_raw::{NativeRawChannelError, NativeRunJobsBody, NativeRunJobsResponseBody};
#[cfg(not(feature = "server"))]
pub(crate) type NativeChannelBody = crate::body::Body;
fn ordinary_channel_body(body: crate::body::Body) -> NativeChannelBody {
    #[cfg(feature = "server")]
    {
        NativeChannelBody::Ordinary(body)
    }
    #[cfg(not(feature = "server"))]
    {
        body
    }
}
pub(crate) mod service;
#[cfg(feature = "_tls-any")]
mod tls;
mod uds_connector;

pub use self::service::Change;
pub use endpoint::Endpoint;
#[cfg(feature = "_tls-any")]
pub use tls::ClientTlsConfig;

use self::service::{Connection, DynamicServiceStream, Executor, NativeCommandFuture, SharedExec};
use crate::body::Body;
use bytes::Bytes;
use http::{
    uri::{InvalidUri, Uri},
    Request, Response,
};
use std::{
    fmt,
    future::Future,
    hash::Hash,
    pin::Pin,
    task::{ready, Context, Poll},
};
use tokio::sync::mpsc::{channel, Sender};

use hyper::rt;
use tower::balance::p2c::Balance;
use tower::{
    buffer::{future::ResponseFuture as BufferResponseFuture, Buffer},
    discover::Discover,
    util::BoxService,
    Service, ServiceExt,
};

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

const DEFAULT_BUFFER_SIZE: usize = 1024;

/// A default batteries included `transport` channel.
///
/// This provides a fully featured http2 gRPC client based on `hyper`
/// and `tower` services.
///
/// # Multiplexing requests
///
/// Sending a request on a channel requires a `&mut self` and thus can only send
/// one request in flight. This is intentional and is required to follow the `Service`
/// contract from the `tower` library which this channel implementation is built on
/// top of.
///
/// `tower` itself has a concept of `poll_ready` which is the main mechanism to apply
/// back pressure. `poll_ready` takes a `&mut self` and when it returns `Poll::Ready`
/// we know the `Service` is able to accept only one request before we must `poll_ready`
/// again. Due to this fact any `async fn` that wants to poll for readiness and submit
/// the request must have a `&mut self` reference.
///
/// To work around this and to ease the use of the channel, `Channel` provides a
/// `Clone` implementation that is _cheap_. This is because at the very top level
/// the channel is backed by a `tower_buffer::Buffer` which runs the connection
/// in a background task and provides a `mpsc` channel interface. Due to this
/// cloning the `Channel` type is cheap and encouraged.
#[derive(Clone)]
pub struct Channel {
    svc: Buffer<ChannelCommand, NativeCommandFuture>,
    native_origin: Option<NativeConnectionOrigin>,
    native_buffer_base: Option<bytes::native_funding::ConnectionControlScopeRef>,
    native_driver_allowed: bool,
    native_driver_origin: Option<tokio::native_current_funding::NativeSendTaskOrigin>,
    // Actual erased private BoxService allocator Layout captured on the SAME
    // ordinary setup FIFO/default Worker task, never a price/source grant.
    native_driver_service_layout: Option<std::alloc::Layout>,
    native_dispatch_origin: Option<NativeDispatchOrigin>,
}

/// Genuine prior-original-prepaid fixed wake; no HTTP request or native qualifier.
pub use hyper::client::conn::http2::{NativeConnectionOrigin, NativeDispatchOrigin};
/// Outside owner of the SAME actual Tower Handle Arc and platform Mutex.
/// This is not a complete transport/source installer or peer Ready.
pub struct NativeBufferHandleRetirement {
    inner: Option<hyper::client::conn::http2::NativeInnerRetirement>,
    buffer: Option<tower::buffer::NativeBufferHandleRetirement>,
    dispatch: Option<hyper::client::conn::http2::NativeDispatchRetirement>,
}
impl NativeBufferHandleRetirement {
    /// Empty inline custody in an ALREADY-paid fixed Host Registry slot. This
    /// creates no keeper/loan, native eligibility, Arc, queue, task or FD.
    pub fn empty() -> Self {
        Self {
            buffer: None,
            dispatch: None,
            inner: None,
        }
    }
    /// Retire only actual source outer owners. A live alias returns false;
    /// every original keeper/loan stays in this SAME fixed outside slot.
    pub fn try_retire(&mut self) -> Result<bool, bytes::native_funding::Error> {
        if !self
            .buffer
            .as_mut()
            .map_or(Ok(true), |owner| owner.try_retire())?
        {
            return Ok(false);
        }
        self.buffer = None;
        if let Some(keeper) = self.dispatch.take() {
            match keeper.try_retire() {
                Ok(()) => (),
                Err(keeper) => {
                    self.dispatch = Some(keeper);
                    return Ok(false);
                }
            }
        }
        if !self
            .inner
            .as_mut()
            .map_or(Ok(true), |owner| owner.try_retire())?
        {
            return Ok(false);
        }
        self.inner = None;
        Ok(true)
    }
}
impl std::fmt::Debug for NativeBufferHandleRetirement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeBufferHandleRetirement")
            .finish_non_exhaustive()
    }
}
pub use hyper::client::conn::http2::{
    NativeBootstrapOwner, NativeBootstrapWake, NativePreparedBootstrapWake,
};
/// Original-paid affine actual stream reservation and local write witness.
pub use hyper::client::conn::http2::{
    NativeCurrentHeadersDispatched, NativeCurrentStreamOwner, NativeCurrentStreamRequest,
    NativeCurrentStreamReservation, NativeCurrentWriteError,
};
pub(crate) struct ChannelReply {
    pub(crate) response: Option<Response<Body>>,
    pub(crate) raw_response: Option<Response<hyper::body::Incoming>>,
    pub(crate) reservation: Option<NativeCurrentStreamReservation>,
    pub(crate) origin: Option<NativeConnectionOrigin>,
    pub(crate) driver: Option<tokio::native_current_funding::NativeSendTaskOrigin>,
    pub(crate) driver_service_layout: Option<std::alloc::Layout>,
    pub(crate) dispatch_origin: Option<NativeDispatchOrigin>,
    pub(crate) native_failure: Option<NativeTransportFailure>,
}
impl ChannelReply {
    pub(crate) fn raw_response(response: Response<hyper::body::Incoming>) -> Self {
        let mut reply = Self::empty();
        reply.raw_response = Some(response);
        reply
    }
    pub(crate) fn native_hyper_failure(error: hyper::Error) -> Self {
        let mut reply = Self::empty();
        reply.native_failure = Some(NativeTransportFailure::Hyper(error));
        reply
    }
    pub(crate) fn response(response: Response<Body>) -> Self {
        Self {
            response: Some(response),
            raw_response: None,
            reservation: None,
            origin: None,
            driver: None,
            driver_service_layout: None,
            dispatch_origin: None,
            native_failure: None,
        }
    }
    pub(crate) fn reserved(reservation: NativeCurrentStreamReservation) -> Self {
        Self {
            response: None,
            raw_response: None,
            reservation: Some(reservation),
            origin: None,
            driver: None,
            driver_service_layout: None,
            dispatch_origin: None,
            native_failure: None,
        }
    }
    pub(crate) fn origin(origin: NativeConnectionOrigin) -> Self {
        Self {
            response: None,
            raw_response: None,
            reservation: None,
            origin: Some(origin),
            driver: None,
            driver_service_layout: None,
            dispatch_origin: None,
            native_failure: None,
        }
    }
    pub(crate) fn empty() -> Self {
        Self {
            response: None,
            raw_response: None,
            reservation: None,
            origin: None,
            driver: None,
            driver_service_layout: None,
            dispatch_origin: None,
            native_failure: None,
        }
    }
}
// Both resource variants use the existing service queue. Fields are real
// optional resources, not artificial enum padding or an additional channel.
pub(crate) struct ChannelCommand {
    pub(crate) capture_origin: bool,
    pub(crate) request: Option<Request<NativeChannelBody>>,
    pub(crate) raw_mode: bool,
    pub(crate) bootstrap: Option<NativeBootstrapWake>,
    pub(crate) reserve: Option<NativeCurrentStreamRequest>,
    pub(crate) reserved: Option<NativeCurrentStreamReservation>,
    pub(crate) native_dispatch: Option<NativeDispatchOrigin>,
}
impl ChannelCommand {
    #[cfg(feature = "server")]
    fn raw_run_jobs(request: Request<NativeRunJobsBody>) -> Self {
        let mut command = Self::capture_origin();
        command.capture_origin = false;
        command.raw_mode = true;
        command.request = Some(request.map(NativeChannelBody::RunJobs));
        command
    }
    fn capture_origin() -> Self {
        Self {
            capture_origin: true,
            raw_mode: false,
            request: None,
            bootstrap: None,
            reserve: None,
            reserved: None,
            native_dispatch: None,
        }
    }
    fn request(request: Request<Body>) -> Self {
        Self {
            capture_origin: false,
            raw_mode: false,
            request: Some(request.map(ordinary_channel_body)),
            bootstrap: None,
            reserve: None,
            reserved: None,
            native_dispatch: None,
        }
    }
    fn bootstrap(bootstrap: NativeBootstrapWake) -> Self {
        Self {
            capture_origin: false,
            raw_mode: false,
            request: None,
            bootstrap: Some(bootstrap),
            reserve: None,
            reserved: None,
            native_dispatch: None,
        }
    }
    fn reserve(
        request: NativeCurrentStreamRequest,
        native_dispatch: Option<NativeDispatchOrigin>,
    ) -> Self {
        Self {
            capture_origin: false,
            raw_mode: false,
            request: None,
            bootstrap: None,
            reserve: Some(request),
            reserved: None,
            native_dispatch,
        }
    }
    fn reserved_raw(
        request: Request<NativeChannelBody>,
        reserved: NativeCurrentStreamReservation,
        native_dispatch: Option<NativeDispatchOrigin>,
    ) -> Self {
        Self {
            capture_origin: false,
            raw_mode: true,
            request: Some(request),
            bootstrap: None,
            reserve: None,
            reserved: Some(reserved),
            native_dispatch,
        }
    }
    fn reserved(
        request: Request<Body>,
        reserved: NativeCurrentStreamReservation,
        native_dispatch: Option<NativeDispatchOrigin>,
    ) -> Self {
        Self {
            capture_origin: false,
            raw_mode: false,
            request: Some(request.map(ordinary_channel_body)),
            bootstrap: None,
            reserve: None,
            reserved: Some(reserved),
            native_dispatch,
        }
    }
}

/// A future that resolves to an HTTP response.
///
/// This is returned by the `Service::call` on [`Channel`].
pub struct ResponseFuture {
    inner: BufferResponseFuture<NativeCommandFuture>,
}

impl Channel {
    /// Send the single private raw RunJobs request through THIS existing source
    /// Channel, preserving raw Incoming and fixed affine request Data owners.
    /// Ordinary requests retain the same public API and middleware behavior.
    /// # Safety
    /// Caller proves coherent raw-mode/build, the actual existing Job FIFO/body,
    /// genuine source originals before every native constructor and first-use
    /// adoption of persistent ordinary-born source controls before first144.
    /// No command/response type or this call qualifies a Source profile.
    #[cfg(feature = "server")]
    pub async unsafe fn run_jobs_raw(
        &mut self,
        request: Request<NativeRunJobsBody>,
    ) -> Result<Response<hyper::body::Incoming>, NativeRawChannelError> {
        if !self.native_driver_allowed || self.native_origin.is_none() {
            return Err(NativeRawChannelError::Protocol);
        }
        let service = self
            .svc
            .ready()
            .await
            .map_err(|_| NativeRawChannelError::Closed)?;
        let mut reply = service
            .call(ChannelCommand::raw_run_jobs(request))
            .await
            .map_err(|_| NativeRawChannelError::Transport)?;
        if reply.native_failure.is_some() {
            return Err(NativeRawChannelError::Transport);
        }
        reply
            .raw_response
            .take()
            .ok_or(NativeRawChannelError::Protocol)
    }
    /// Capture the actual existing connection origin on the SAME service FIFO
    /// during ordinary setup, before HDFS ownership. This emits no HTTP RPC or
    /// stream and creates no generation/funding qualifier by itself.
    pub async fn capture_native_connection_origin(
        &mut self,
    ) -> Result<NativeConnectionOrigin, super::Error> {
        let service = self.svc.ready().await.map_err(super::Error::from_source)?;
        let mut reply = service
            .call(ChannelCommand::capture_origin())
            .await
            .map_err(super::Error::from_source)?;
        let origin = reply.origin.take().ok_or_else(|| {
            super::Error::from_source(std::io::Error::from(std::io::ErrorKind::InvalidData))
        })?;
        if self.native_buffer_base.is_some()
            && self
                .native_origin
                .as_ref()
                .is_none_or(|old| !old.is_same_connection(&origin))
        {
            return Err(super::Error::from_source(
                bytes::native_funding::Error::ScopeMismatch,
            ));
        }
        if self.native_driver_allowed {
            let driver = reply.driver.take().ok_or_else(|| {
                super::Error::from_source(bytes::native_funding::Error::UnknownOwnership)
            })?;
            if self
                .native_driver_origin
                .as_ref()
                .is_some_and(|old| !old.is_same_task(&driver))
            {
                return Err(super::Error::from_source(
                    bytes::native_funding::Error::ScopeMismatch,
                ));
            }
            let service_layout = reply.driver_service_layout.take();
            if self.native_driver_service_layout.is_some()
                && self.native_driver_service_layout != service_layout
            {
                return Err(super::Error::from_source(
                    bytes::native_funding::Error::ScopeMismatch,
                ));
            }
            let dispatch = reply.dispatch_origin.take();
            if service_layout.is_some() && dispatch.is_none() {
                return Err(super::Error::from_source(
                    bytes::native_funding::Error::UnknownOwnership,
                ));
            }
            if self.native_dispatch_origin.as_ref().is_some_and(|old| {
                dispatch
                    .as_ref()
                    .is_none_or(|actual| !old.is_same_source(actual))
            }) {
                return Err(super::Error::from_source(
                    bytes::native_funding::Error::ScopeMismatch,
                ));
            }
            self.native_driver_origin = Some(driver);
            self.native_driver_service_layout = service_layout;
            self.native_dispatch_origin = dispatch;
        }
        self.native_origin = Some(origin.clone());
        Ok(origin)
    }

    /// Construct a checked clone of this SAME source-captured Channel's buffer.
    /// The actual existing pointer queue and acquire Future are paid/adopted,
    /// without an ordinary clone constructing an unpaid acquisition Box first.
    /// This is a partial buffer handoff, never a complete connection installer
    /// token or peer Ready; service/driver/h2 source obligations are independent.
    ///
    /// # Safety
    /// The named native caller has validated genuine affine origin, inherited
    /// custody and original structural payment. This exact ordinary-origin
    /// service has not previously performed unpaid native work. Generic F/T,
    /// labels or amounts cannot prove the concrete driver/service source family.
    pub unsafe fn try_clone_native_buffer(
        &self,
        expected: &NativeConnectionOrigin,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<Self, bytes::native_funding::Error> {
        if self
            .native_origin
            .as_ref()
            .is_none_or(|actual| !actual.is_same_connection(expected))
            || self
                .native_buffer_base
                .as_ref()
                .is_some_and(|old| !old.is_same_scope(base))
        {
            return Err(bytes::native_funding::Error::ScopeMismatch);
        }
        // SAFETY: only this named concrete ChannelCommand/ChannelReply source
        // factory enters Tower's erased structural handoff; no generic request,
        // Future or bytes are silently assigned to base. Full source remains gated.
        let svc = unsafe { self.svc.try_clone_adopting_connection_base(base)? };
        Ok(Self {
            svc,
            native_origin: self.native_origin.clone(),
            native_buffer_base: Some(base.clone()),
            native_driver_allowed: self.native_driver_allowed,
            native_driver_origin: self.native_driver_origin.clone(),
            native_driver_service_layout: self.native_driver_service_layout,
            native_dispatch_origin: self.native_dispatch_origin.clone(),
        })
    }

    /// Install shared structural Handle payment for all old clones on this
    /// SAME actual source-captured Channel. The first actual outside keeper must
    /// be retained by connection custody outside the transport/root owning Arc,
    /// and retired BEFORE its canonical source Scope keeper is consumed.
    /// This partial Handle handoff is not complete source installation/Ready.
    ///
    /// # Safety
    /// Same concrete ordinary-origin source and genuine affine original base
    /// proof as try_clone_native_buffer. Caller retains any returned whole
    /// outside keeper through actual Handle/Mutex physical destruction.
    pub unsafe fn try_install_native_buffer_base(
        &self,
        expected: &NativeConnectionOrigin,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<Option<NativeBufferHandleRetirement>, bytes::native_funding::Error> {
        let mut retirement = NativeBufferHandleRetirement::empty();
        // SAFETY: forward the caller's same actual source/original proof. The
        // preferred Host API below retains every prefix in its actual slot.
        match unsafe { self.try_install_native_buffer_base_into(expected, base, &mut retirement) } {
            Ok(()) => Ok(Some(retirement)),
            Err(error) => {
                std::mem::forget(retirement);
                Err(error)
            }
        }
    }
    /// Cold-install into ALREADY-paid actual outside custody. Every successful
    /// prefix is stored before any later fallible constructor/adoption. Caller
    /// preserves this entire value even on Err; no inner Drop/rejection is free.
    ///
    /// # Safety
    /// The named actual inherited source, original aggregate/Host loan, same
    /// opaque origins/epoch/once-IO/PID are independently verified. This exact
    /// fixed outside Host slot is prepaid and remains outside all source owning
    /// Roots through complete Arc/Mutex/Task/Registry/final-Weak physical free.
    /// Neither generic C/F nor an enum, layout/amount/tag supplies qualification.
    pub unsafe fn try_install_native_buffer_base_into(
        &self,
        expected: &NativeConnectionOrigin,
        base: &bytes::native_funding::ConnectionControlScopeRef,
        retirement: &mut NativeBufferHandleRetirement,
    ) -> Result<(), bytes::native_funding::Error> {
        if self
            .native_origin
            .as_ref()
            .is_none_or(|actual| !actual.is_same_connection(expected))
        {
            return Err(bytes::native_funding::Error::ScopeMismatch);
        }
        self.adopt_native_default_driver(base)?;
        if retirement.inner.is_none() {
            // SAFETY: exact same actual source/epoch/base and prepaid outside
            // slot contract as this installer. Store successful prefix BEFORE
            // any later source adoption can fail; never refund installed parts.
            retirement.inner = Some(unsafe { expected.try_adopt_inner_control(expected, base)? });
        }

        self.native_dispatch_origin
            .as_ref()
            .ok_or(bytes::native_funding::Error::UnknownOwnership)?
            .try_adopt_connection_base_into(expected, base, &mut retirement.dispatch)?;
        if retirement.buffer.is_none() {
            // SAFETY: same genuinely paid source/original as above; returned
            // keeper is stored immediately in the actual outside fixed slot.
            retirement.buffer = unsafe { self.svc.install_shared_connection_base(base)? };
            if retirement.buffer.is_none() {
                return Err(bytes::native_funding::Error::UnknownOwnership);
            }
        }
        Ok(())
    }
    /// Exact private mapped service Box quantity of the SAME actual timed
    /// inherited factory used by the named constructor. Generic C is quantity
    /// only; the real Host independently fixes its private connector and
    /// validates actual original/source/IO before any funding/adoption.
    pub fn timed_inherited_service_box_requested_layout<C>() -> std::alloc::Layout
    where
        C: Service<Uri> + Send + 'static,
        C::Response: rt::Read + rt::Write + Send + Unpin + 'static,
        C::Future: Send + 'static,
        crate::BoxError: From<C::Error> + Send + 'static,
    {
        Connection::service_box_requested_layout::<
            hyper_timeout::TimeoutConnector<service::Connector<C>>,
        >()
    }
    /// Actual nongeneric h2 Inner Arc, native Mutex and outside Owner Box.
    /// Source/canonical-base eligibility remains independent of this quantity.
    pub fn native_h2_inner_control_requested_layouts(
    ) -> Result<[bytes::native_funding::RequestedLayout; 3], bytes::native_funding::Error> {
        NativeConnectionOrigin::inner_control_requested_layouts()
    }
    /// Exact private source Want control family only. No generic B/F or Role
    /// selects base; real source/original binding and explicit IPC0 are separate.
    pub fn native_dispatch_want_requested_layouts(
    ) -> Result<[bytes::native_funding::RequestedLayout; 2], bytes::native_funding::Error> {
        NativeDispatchOrigin::want_requested_layouts()
    }
    /// Actual fixed private Hyper current Envelope/Callback Cell for THIS
    /// concrete Tonic Body. Current only; no generic B/F selects base payment.
    pub fn native_hyper_current_dispatch_requested_layouts(
    ) -> [bytes::native_funding::RequestedLayout; 1] {
        hyper::client::conn::http2::SendRequest::<NativeChannelBody>::native_current_dispatch_requested_layouts()
    }
    /// Exact actual h2 decoder Partial current controller; source namespace
    /// and genuine original remain separate from this nongeneric quantity.
    pub fn native_h2_decoder_partial_requested_layouts(
    ) -> [bytes::native_funding::RequestedLayout; 1] {
        NativeConnectionOrigin::decoder_partial_current_requested_layouts()
    }
    /// Exact actual mapped DATA and CONTINUATION controllers of this fixed
    /// Tonic Body/Hyper SendBuf source. Current only, separate from queue.
    pub fn native_h2_encoder_current_requested_layouts(
    ) -> [bytes::native_funding::RequestedLayout; 2] {
        hyper::client::conn::http2::SendRequest::<NativeChannelBody>::native_h2_encoder_current_requested_layouts()
    }
    /// Exact fixed Tonic Body's real h2 SEND queue Cell. Current only, never
    /// structural base; dispatch/codec mapped-frame storage are separate.
    pub fn native_h2_send_frame_current_requested_layouts(
    ) -> [bytes::native_funding::RequestedLayout; 1] {
        hyper::client::conn::http2::SendRequest::<NativeChannelBody>::native_h2_send_frame_current_requested_layouts()
    }
    /// Actual Hyper current reply/reservation oneshot Cells, full source
    /// payload/header/invoice included. This is not Layout<Output> guessing.
    pub fn native_hyper_current_reply_requested_layouts(
    ) -> Result<[[bytes::native_funding::RequestedLayout; 1]; 2], bytes::native_funding::Error>
    {
        hyper::client::conn::http2::SendRequest::<NativeChannelBody>::native_current_reply_requested_layouts()
    }
    /// Exact private three-Box quantities of the reserved Command path. This
    /// source getter instantiates the REAL timed inherited factory; generic C
    /// is quantity only, never current/base/original/source eligibility.
    pub fn timed_inherited_command_future_requested_layouts<C>(
    ) -> [bytes::native_funding::RequestedLayout; 3]
    where
        C: Service<Uri> + Send + 'static,
        C::Response: rt::Read + rt::Write + Send + Unpin + 'static,
        C::Future: Send + 'static,
        crate::BoxError: From<C::Error> + Send + 'static,
    {
        Connection::current_future_requested_layouts::<
            hyper_timeout::TimeoutConnector<service::Connector<C>>,
        >(false)
    }
    /// Exact actual pre-reservation command three-Box family, separately
    /// derived from its REAL Hyper reserve Future and same private factories.
    /// No prepared reservation is invented from layouts or wire amounts.
    pub fn timed_inherited_reserve_future_requested_layouts<C>(
    ) -> [bytes::native_funding::RequestedLayout; 3]
    where
        C: Service<Uri> + Send + 'static,
        C::Response: rt::Read + rt::Write + Send + Unpin + 'static,
        C::Future: Send + 'static,
        crate::BoxError: From<C::Error> + Send + 'static,
    {
        Connection::current_future_requested_layouts::<
            hyper_timeout::TimeoutConnector<service::Connector<C>>,
        >(true)
    }
    /// Complete actual native reply Cell includes the by-value concrete future
    /// owner, its original Scope/fee controls and true source invoice/header.
    /// This is CURRENT only; generic F never grants a structural/base family.
    pub fn native_command_reply_requested_layouts(
    ) -> Result<[bytes::native_funding::RequestedLayout; 1], bytes::native_funding::Error> {
        Buffer::<ChannelCommand, NativeCommandFuture>::native_reply_requested_layouts()
    }
    /// Named source-only concrete Buffer Handle Arc/platform Mutex quantity.
    /// No generic Req/F or Role selects a payer. Unsupported source/backend
    /// refuses; a caller must not turn refusal into a zero/known family.
    pub fn native_buffer_handle_requested_layouts(
    ) -> Result<[bytes::native_funding::RequestedLayout; 2], bytes::native_funding::Error> {
        Buffer::<ChannelCommand, NativeCommandFuture>::native_handle_requested_layouts()
    }
    /// Rebuild that actual private Handle/platform family independently.
    /// Source origins and financial-only/full qualification are separate gates.
    pub fn matches_native_buffer_handle_layouts(
        actual: &[bytes::native_funding::RequestedLayout],
    ) -> bool {
        Self::native_buffer_handle_requested_layouts().is_ok_and(|expected| {
            actual.len() == expected.len()
                && actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.role == b.role && a.layout == b.layout)
        })
    }

    /// Independent source-owned closed default-driver families. Exactly the
    /// default Tokio pointer-unit TaskCell, this private concrete Worker Box,
    /// and its actual TaskInvoice; no generic F/T chooses persistent eligibility.
    pub fn native_default_driver_requested_layouts(
    ) -> [[bytes::native_funding::RequestedLayout; 3]; 2] {
        let task = tokio::native_current_funding::unit_pointer_task_requested_layouts();
        let worker = bytes::native_funding::RequestedLayout {
            role: bytes::native_funding::Role::Backing,
            layout: std::alloc::Layout::new::<
                tower::buffer::NativePointerWorker<Connection, ChannelCommand>,
            >(),
        };
        [
            [task[0][0], task[0][1], worker],
            [task[1][0], task[1][1], worker],
        ]
    }
    /// Pure quantity validation of the same compiled named source types. Actual
    /// default executor/source/task identity remains a separate mandatory proof.
    pub fn matches_native_default_driver_layouts(
        actual: &[bytes::native_funding::RequestedLayout],
    ) -> bool {
        Self::native_default_driver_requested_layouts()
            .iter()
            .any(|family| {
                actual.len() == family.len()
                    && actual
                        .iter()
                        .zip(family)
                        .all(|(a, b)| a.role == b.role && a.layout == b.layout)
            })
    }
    fn adopt_native_default_driver(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), bytes::native_funding::Error> {
        use bytes::native_funding::{AllocationRequest, Error, IpcCharge, RequestedLayout, Role};
        if !self.native_driver_allowed {
            return Err(Error::UnknownOwnership);
        }
        let driver = self
            .native_driver_origin
            .as_ref()
            .ok_or(Error::UnknownOwnership)?;
        // SAFETY: this exact private source constructor chose default executor
        // and captured the real existing Worker task on ordinary setup FIFO.
        let scope = unsafe { base.as_source_scope() };
        if driver.check_original(scope)? {
            return Ok(());
        }
        let task = driver.requested_layouts();
        let service_layout = self
            .native_driver_service_layout
            .ok_or(Error::UnknownOwnership)?;
        let actual = [
            task[0],
            task[1],
            RequestedLayout {
                role: Role::Backing,
                layout: std::alloc::Layout::new::<
                    tower::buffer::NativePointerWorker<Connection, ChannelCommand>,
                >(),
            },
            RequestedLayout {
                role: Role::Backing,
                layout: service_layout,
            },
        ];
        if !Self::matches_native_default_driver_layouts(&actual[..3]) {
            return Err(Error::ScopeMismatch);
        }
        // The fourth quantity came from the real SAME captured service Box,
        // NOT generic C/received amount authority. The original issuer must
        // independently reconstruct its named closed Host factory and refuse
        // every unknown fourth family BEFORE any debit/invoice construction.
        let fee = scope.reserve_request(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Control,
        })?;
        // SAFETY: the named default SharedExec REALLY owns this concrete Worker
        // Box AND its actual private BoxService through the captured SAME Task
        // pointer-unit Future. Task Cell deallocation follows both outer Boxes
        // and all their ordinary/current fields' destruction; source
        // harness destroys that Box before its real Cell deallocator, which
        // retains fee until last Task/Waker/Abort/Join/source-origin ref is gone.
        // No extraLayouts or unknown F is accepted by Tokio's attach primitive.
        match unsafe { driver.attach_prepaid_owner(scope, fee) } {
            Ok(()) => Ok(()),
            Err((error, fee)) => {
                // A conflicting/unknown actual owner cannot return debt from
                // this still-live driver allocation. Keep the ENTIRE fee owner.
                let _unknown = std::mem::ManuallyDrop::new(fee);
                Err(error)
            }
        }
    }

    /// Source-owned current dispatch Box quote for the concrete private command
    /// and response Future. This selects no payer and admits no persistent type.
    pub fn native_dispatch_requested_layouts() -> [bytes::native_funding::RequestedLayout; 1] {
        Buffer::<ChannelCommand, NativeCommandFuture>::native_message_requested_layouts()
    }

    /// Match only the actual private per-call dispatch Box from this source.
    /// The original issuer separately validates explicit IPC and current identity.
    pub fn matches_native_dispatch_layouts(
        actual: &[bytes::native_funding::RequestedLayout],
    ) -> bool {
        Buffer::<ChannelCommand, NativeCommandFuture>::matches_native_message_layouts(actual)
    }

    /// Reserve on THIS existing service/dispatch FIFO and actual h2 connection.
    /// No HTTP request or HEADERS is emitted. Genuine payment precedes request.
    pub async fn reserve_native_current_stream(
        &mut self,
        request: NativeCurrentStreamRequest,
    ) -> Result<NativeCurrentStreamReservation, super::Error> {
        let current = request.physical_scope().ok_or_else(|| {
            super::Error::from_source(bytes::native_funding::Error::ScopeMismatch)
        })?;
        let base = self.native_buffer_base.as_ref().ok_or_else(|| {
            super::Error::from_source(bytes::native_funding::Error::ScopeMismatch)
        })?;
        let request = request.attach_connection_control_base(base.clone());
        std::future::poll_fn(|cx| self.svc.poll_ready_native(cx, &current, base))
            .await
            .map_err(super::Error::from_source)?;
        let future = self
            .svc
            .call_native(
                ChannelCommand::reserve(request, self.native_dispatch_origin.clone()),
                &current,
                base,
            )
            .map_err(|(error, _unsent)| super::Error::from_source(error))?;
        let mut reply = future.await.map_err(super::Error::from_source)?;
        reply.reservation.take().ok_or_else(|| {
            super::Error::from_source(std::io::Error::from(std::io::ErrorKind::InvalidData))
        })
    }
    /// Affine service for the one reserved native RPC on this SAME transport.
    /// The actual native caller must have accepted correlated peer Ready first.
    pub fn for_native_current(
        &self,
        reservation: NativeCurrentStreamReservation,
    ) -> NativeReservedChannel {
        NativeReservedChannel {
            channel: self.clone(),
            reservation: Some(reservation),
        }
    }
    /// Fallible affine service over the SAME source origin and original base;
    /// no ordinary clone runs before acquisition-Future payment.
    ///
    /// # Safety
    /// Same complete source/caller preconditions as `try_clone_native_buffer`.
    pub unsafe fn try_for_native_current(
        &self,
        reservation: NativeCurrentStreamReservation,
        expected: &NativeConnectionOrigin,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<NativeReservedChannel, bytes::native_funding::Error> {
        // SAFETY: caller supplies this SAME genuine origin/base qualification.
        let channel = unsafe { self.try_clone_native_buffer(expected, base)? };
        Ok(NativeReservedChannel {
            channel,
            reservation: Some(reservation),
        })
    }
    /// Send one already-original-prepaid local fixed wake through the existing
    /// service/dispatch/h2 writer. No HTTP request/stream is emitted. Local
    /// completion is not peer Ready or a physical retirement receipt.
    pub async fn request_native_bootstrap(
        &mut self,
        wake: NativeBootstrapWake,
    ) -> Result<(), super::Error> {
        let current = wake.physical_scope().ok_or_else(|| {
            super::Error::from_source(bytes::native_funding::Error::ScopeMismatch)
        })?;
        let base = self.native_buffer_base.as_ref().ok_or_else(|| {
            super::Error::from_source(bytes::native_funding::Error::ScopeMismatch)
        })?;
        std::future::poll_fn(|cx| self.svc.poll_ready_native(cx, &current, base))
            .await
            .map_err(super::Error::from_source)?;
        // These are the actual 17 inline bytes carried in this concrete command;
        // every referenced backing has its separate original current invoice.
        let future = self
            .svc
            .call_native_with_ipc(ChannelCommand::bootstrap(wake), &current, base, 17)
            .map_err(|(error, _unsent)| super::Error::from_source(error))?;
        future.await.map_err(super::Error::from_source)?;
        Ok(())
    }

    /// Create an [`Endpoint`] builder that can create [`Channel`]s.
    pub fn builder(uri: Uri) -> Endpoint {
        Endpoint::from(uri)
    }

    /// Create an [`Endpoint`] from a static string.
    ///
    /// ```
    /// # use tonic::transport::Channel;
    /// Channel::from_static("https://example.com");
    /// ```
    pub fn from_static(s: &'static str) -> Endpoint {
        let uri = Uri::from_static(s);
        Self::builder(uri)
    }

    /// Create an [`Endpoint`] from shared bytes.
    ///
    /// ```
    /// # use tonic::transport::Channel;
    /// Channel::from_shared("https://example.com");
    /// ```
    pub fn from_shared(s: impl Into<Bytes>) -> Result<Endpoint, InvalidUri> {
        let uri = Uri::from_maybe_shared(s.into())?;
        Ok(Self::builder(uri))
    }

    /// Balance a list of [`Endpoint`]'s.
    ///
    /// This creates a [`Channel`] that will load balance across all the
    /// provided endpoints.
    pub fn balance_list(list: impl Iterator<Item = Endpoint>) -> Self {
        let (channel, tx) = Self::balance_channel(DEFAULT_BUFFER_SIZE);
        list.for_each(|endpoint| {
            tx.try_send(Change::Insert(endpoint.uri.clone(), endpoint))
                .unwrap();
        });

        channel
    }

    /// Balance a list of [`Endpoint`]'s.
    ///
    /// This creates a [`Channel`] that will listen to a stream of change events and will add or remove provided endpoints.
    pub fn balance_channel<K>(capacity: usize) -> (Self, Sender<Change<K, Endpoint>>)
    where
        K: Hash + Eq + Send + Clone + 'static,
    {
        Self::balance_channel_with_executor(capacity, SharedExec::tokio())
    }

    /// Balance a list of [`Endpoint`]'s.
    ///
    /// This creates a [`Channel`] that will listen to a stream of change events and will add or remove provided endpoints.
    ///
    /// The [`Channel`] will use the given executor to spawn async tasks.
    pub fn balance_channel_with_executor<K, E>(
        capacity: usize,
        executor: E,
    ) -> (Self, Sender<Change<K, Endpoint>>)
    where
        K: Hash + Eq + Send + Clone + 'static,
        E: Executor<Pin<Box<dyn Future<Output = ()> + Send>>> + Send + Sync + 'static,
    {
        let (tx, rx) = channel(capacity);
        let list = DynamicServiceStream::new(rx);
        (Self::balance(list, DEFAULT_BUFFER_SIZE, executor), tx)
    }

    /// Create a new [`Channel`] using a custom connector to the provided [Endpoint].
    ///
    /// This is a lower level API, prefer to use [`Endpoint::connect_lazy`] if you are not using a custom connector.
    pub fn new<C>(connector: C, endpoint: Endpoint) -> Self
    where
        C: Service<Uri> + Send + 'static,
        C::Error: Into<crate::BoxError> + Send,
        C::Future: Send,
        C::Response: rt::Read + rt::Write + Unpin + Send + 'static,
    {
        let buffer_size = endpoint.buffer_size.unwrap_or(DEFAULT_BUFFER_SIZE);
        let executor = endpoint.executor.clone();

        let native_driver_allowed = executor.is_native_default_tokio();
        let svc = Connection::lazy(connector, endpoint);
        let (svc, worker) = Buffer::pair(svc, buffer_size);

        executor.execute(worker);

        Channel {
            svc,
            native_origin: None,
            native_buffer_base: None,
            native_driver_allowed,
            native_driver_origin: None,
            native_driver_service_layout: None,
            native_dispatch_origin: None,
        }
    }

    /// Connect to the provided [`Endpoint`] using the provided connector, and return a new [`Channel`].
    ///
    /// This is a lower level API, prefer to use [`Endpoint::connect`] if you are not using a custom connector.
    pub async fn connect<C>(connector: C, endpoint: Endpoint) -> Result<Self, super::Error>
    where
        C: Service<Uri> + Send + 'static,
        C::Error: Into<crate::BoxError> + Send,
        C::Future: Unpin + Send,
        C::Response: rt::Read + rt::Write + Unpin + Send + 'static,
    {
        let buffer_size = endpoint.buffer_size.unwrap_or(DEFAULT_BUFFER_SIZE);
        let executor = endpoint.executor.clone();

        let native_driver_allowed = executor.is_native_default_tokio();
        let svc = Connection::connect(connector, endpoint)
            .await
            .map_err(super::Error::from_source)?;
        let (svc, worker) = Buffer::pair(svc, buffer_size);
        executor.execute(worker);

        Ok(Channel {
            svc,
            native_origin: None,
            native_buffer_base: None,
            native_driver_allowed,
            native_driver_origin: None,
            native_driver_service_layout: None,
            native_dispatch_origin: None,
        })
    }

    /// Source constructor route only. The Host's independently named actual
    /// inherited connector selects this; selection itself grants no payer,
    /// source identity, original/base or full profile authority.
    pub(crate) async fn connect_source_named<C>(
        connector: C,
        endpoint: Endpoint,
    ) -> Result<Self, super::Error>
    where
        C: Service<Uri> + Send + 'static,
        C::Error: Into<crate::BoxError> + Send,
        C::Future: Unpin + Send,
        C::Response: rt::Read + rt::Write + Unpin + Send + 'static,
    {
        let buffer_size = endpoint.buffer_size.unwrap_or(DEFAULT_BUFFER_SIZE);
        let executor = endpoint.executor.clone();
        let native_driver_allowed = executor.is_native_default_tokio();
        let svc = Connection::connect_source_named(connector, endpoint)
            .await
            .map_err(super::Error::from_source)?;
        let (svc, mut worker) = Buffer::pair(svc, buffer_size);
        worker
            .install_native_readiness(Connection::poll_ready_source_native)
            .map_err(super::Error::from_source)?;
        executor.execute(worker);
        Ok(Channel {
            svc,
            native_origin: None,
            native_buffer_base: None,
            native_driver_allowed,
            native_driver_origin: None,
            native_driver_service_layout: None,
            native_dispatch_origin: None,
        })
    }
    pub(crate) fn balance<D, E>(discover: D, buffer_size: usize, executor: E) -> Self
    where
        D: Discover<Service = Connection> + Unpin + Send + 'static,
        D::Error: Into<crate::BoxError>,
        D::Key: Hash + Send + Clone,
        E: Executor<BoxFuture<'static, ()>> + Send + Sync + 'static,
    {
        let svc = Balance::new(discover);

        let svc = BoxService::new(svc).map_future(NativeCommandFuture::ordinary);
        let (svc, worker) = Buffer::pair(svc, buffer_size);
        executor.execute(Box::pin(worker));

        Channel {
            svc,
            native_origin: None,
            native_buffer_base: None,
            native_driver_allowed: false,
            native_driver_origin: None,
            native_driver_service_layout: None,
            native_dispatch_origin: None,
        }
    }
}

impl Service<http::Request<Body>> for Channel {
    type Response = http::Response<Body>;
    type Error = super::Error;
    type Future = ResponseFuture;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Service::poll_ready(&mut self.svc, cx).map_err(super::Error::from_source)
    }

    fn call(&mut self, request: http::Request<Body>) -> Self::Future {
        let inner = Service::call(&mut self.svc, ChannelCommand::request(request));

        ResponseFuture { inner }
    }
}

impl Future for ResponseFuture {
    type Output = Result<Response<Body>, super::Error>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match ready!(Pin::new(&mut self.inner).poll(cx)) {
            Ok(mut reply) => Poll::Ready(reply.response.take().ok_or_else(|| {
                super::Error::from_source(std::io::Error::from(std::io::ErrorKind::InvalidData))
            })),
            Err(error) => Poll::Ready(Err(super::Error::from_source(error))),
        }
    }
}

impl fmt::Debug for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Channel").finish()
    }
}

impl fmt::Debug for ResponseFuture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResponseFuture").finish()
    }
}

/// Non-cloneable single native RPC service over the exact existing Channel.
pub struct NativeReservedChannel {
    channel: Channel,
    reservation: Option<NativeCurrentStreamReservation>,
}
impl NativeReservedChannel {
    /// SAME actual affine reservation's current scope; no binding is inferred
    /// from a request/header, connection pointer or equal amount.
    pub fn native_current_physical_scope(&self) -> Option<bytes::native_funding::ScopeRef> {
        self.reservation
            .as_ref()
            .and_then(NativeCurrentStreamReservation::physical_scope)
    }
}
impl std::fmt::Debug for NativeReservedChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeReservedChannel")
            .finish_non_exhaustive()
    }
}
/// Actual affine response future; a second call has no ordinary fallback.
pub struct NativeReservedResponseFuture {
    inner: Option<ResponseFuture>,
    error: Option<super::Error>,
}
impl std::fmt::Debug for NativeReservedResponseFuture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeReservedResponseFuture")
            .finish_non_exhaustive()
    }
}
impl Service<http::Request<Body>> for NativeReservedChannel {
    type Response = Response<Body>;
    type Error = super::Error;
    type Future = NativeReservedResponseFuture;
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        let current = match self.native_current_physical_scope() {
            Some(current) => current,
            None => {
                return Poll::Ready(Err(super::Error::from_source(
                    bytes::native_funding::Error::ScopeMismatch,
                )));
            }
        };
        let base = match self.channel.native_buffer_base.as_ref() {
            Some(base) => base,
            None => {
                return Poll::Ready(Err(super::Error::from_source(
                    bytes::native_funding::Error::ScopeMismatch,
                )));
            }
        };
        self.channel
            .svc
            .poll_ready_native(cx, &current, base)
            .map_err(super::Error::from_source)
    }
    fn call(&mut self, request: Request<Body>) -> Self::Future {
        let refused = |error| NativeReservedResponseFuture {
            inner: None,
            error: Some(super::Error::from_source(error)),
        };
        let current = match self.native_current_physical_scope() {
            Some(current) => current,
            None => return refused(bytes::native_funding::Error::ScopeMismatch),
        };
        let base = match self.channel.native_buffer_base.as_ref() {
            Some(base) => base,
            None => return refused(bytes::native_funding::Error::ScopeMismatch),
        };
        let reservation = match self.reservation.take() {
            Some(reservation) => reservation,
            None => return refused(bytes::native_funding::Error::ScopeMismatch),
        };
        match self.channel.svc.call_native(
            ChannelCommand::reserved(
                request,
                reservation,
                self.channel.native_dispatch_origin.clone(),
            ),
            &current,
            base,
        ) {
            Ok(inner) => NativeReservedResponseFuture {
                inner: Some(ResponseFuture { inner }),
                error: None,
            },
            Err((error, _unsent)) => refused(error),
        }
    }
}
impl Future for NativeReservedResponseFuture {
    type Output = Result<Response<Body>, super::Error>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if let Some(error) = self.error.take() {
            return Poll::Ready(Err(error));
        }
        match self.inner.as_mut() {
            Some(inner) => Pin::new(inner).poll(cx),
            None => Poll::Ready(Err(super::Error::from_source(std::io::Error::from(
                std::io::ErrorKind::InvalidInput,
            )))),
        }
    }
}

/// Native transport failure carried by value through the fixed native path.
/// It intentionally implements neither std::error::Error nor Into<BoxError>.
/// Hyper's own deep backing payment is a separate source obligation; this
/// enum adds no trait-object Box or phantom coverage of that backing.
pub enum NativeTransportFailure {
    /// Actual source-owned sticky/current error with an outside fee finalizer.
    Control(tower::buffer::NativeOwnedError),
    /// The SAME actual Hyper error value, with no new Box<hyper::Error>.
    Hyper(hyper::Error),
    /// Actual fixed timeout middleware's zero-sized deadline error.
    Deadline,
    /// Unexpected ordinary inner error retained verbatim for diagnosis. This
    /// is an explicit UNQUALIFIED source failure, never a fallback/Reader grant.
    /// Final full-source qualification must prove this branch unreachable.
    Unqualified(crate::BoxError),
}
impl std::fmt::Debug for NativeTransportFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Control(error) => f.debug_tuple("NativeControl").field(error).finish(),
            Self::Hyper(error) => f.debug_tuple("NativeHyper").field(error).finish(),
            Self::Deadline => f.write_str("NativeDeadline"),
            Self::Unqualified(error) => f
                .debug_tuple("UnqualifiedNativeSourceError")
                .field(error)
                .finish(),
        }
    }
}
impl NativeTransportFailure {
    fn refused(error: bytes::native_funding::Error) -> Self {
        Self::Control(tower::buffer::NativeOwnedError::refused(error))
    }
    fn inner(error: crate::BoxError) -> Self {
        if error.is::<crate::TimeoutExpired>() {
            drop(error);
            Self::Deadline
        } else {
            Self::Unqualified(error)
        }
    }
}
enum NativeOwnedResponseState {
    Rx(tower::buffer::future::NativeReplyFuture<NativeCommandFuture>),
    Poll(NativeCommandFuture),
    Failed(Option<NativeTransportFailure>),
}
/// Fixed same-reply native consumer. The concrete F and sticky/current error
/// arrive by value; no generic Error conversion or additional Future Box exists.
pub struct NativeOwnedReservedResponseFuture {
    state: NativeOwnedResponseState,
}
impl std::fmt::Debug for NativeOwnedReservedResponseFuture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeOwnedReservedResponseFuture")
            .finish_non_exhaustive()
    }
}
impl Future for NativeOwnedReservedResponseFuture {
    type Output = Result<Response<hyper::body::Incoming>, NativeTransportFailure>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        loop {
            match &mut self.state {
                NativeOwnedResponseState::Rx(reply) => match ready!(Pin::new(reply).poll(cx)) {
                    Ok(future) => self.state = NativeOwnedResponseState::Poll(future),
                    Err(error) => return Poll::Ready(Err(NativeTransportFailure::Control(error))),
                },
                NativeOwnedResponseState::Poll(future) => {
                    return Poll::Ready(match ready!(Pin::new(future).poll(cx)) {
                        Ok(mut reply) => match reply.native_failure.take() {
                            Some(error) => Err(error),
                            None => reply.raw_response.take().ok_or_else(|| {
                                NativeTransportFailure::refused(
                                    bytes::native_funding::Error::ScopeMismatch,
                                )
                            }),
                        },
                        Err(error) => Err(NativeTransportFailure::inner(error)),
                    });
                }
                NativeOwnedResponseState::Failed(error) => {
                    return Poll::Ready(Err(error.take().unwrap_or_else(|| {
                        NativeTransportFailure::refused(bytes::native_funding::Error::ScopeMismatch)
                    })));
                }
            }
        }
    }
}
impl NativeReservedChannel {
    /// Reserve on the SAME actual permit and return a genuine native sticky
    /// owner by value. Closed/unknown refusals allocate no ordinary error Box.
    pub fn poll_ready_owned(
        &mut self,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), NativeTransportFailure>> {
        let Some(current) = self.native_current_physical_scope() else {
            return Poll::Ready(Err(NativeTransportFailure::refused(
                bytes::native_funding::Error::ScopeMismatch,
            )));
        };
        let Some(base) = self.channel.native_buffer_base.as_ref() else {
            return Poll::Ready(Err(NativeTransportFailure::refused(
                bytes::native_funding::Error::ScopeMismatch,
            )));
        };
        self.channel
            .svc
            .poll_ready_native_owned(cx, &current, base)
            .map_err(NativeTransportFailure::Control)
    }
    /// Consume this actual one-shot reservation into the fixed typed native
    /// reply stage; ordinary Service/Grpc APIs retain their original behavior.
    pub fn call_owned(&mut self, request: Request<Body>) -> NativeOwnedReservedResponseFuture {
        self.call_owned_channel(request.map(ordinary_channel_body))
    }
    /// Send the SAME raw RunJobs receiver through this existing native-owned
    /// one-shot reservation; no ordinary Buffer/BoxBody/source fallback.
    #[cfg(feature = "server")]
    pub fn call_raw_owned(
        &mut self,
        request: Request<NativeRunJobsBody>,
    ) -> NativeOwnedReservedResponseFuture {
        self.call_owned_channel(request.map(NativeChannelBody::RunJobs))
    }
    fn call_owned_channel(
        &mut self,
        request: Request<NativeChannelBody>,
    ) -> NativeOwnedReservedResponseFuture {
        let failure = |error| NativeOwnedReservedResponseFuture {
            state: NativeOwnedResponseState::Failed(Some(NativeTransportFailure::refused(error))),
        };
        let Some(current) = self.native_current_physical_scope() else {
            return failure(bytes::native_funding::Error::ScopeMismatch);
        };
        let Some(base) = self.channel.native_buffer_base.as_ref() else {
            return failure(bytes::native_funding::Error::ScopeMismatch);
        };
        let Some(reservation) = self.reservation.take() else {
            return failure(bytes::native_funding::Error::ScopeMismatch);
        };
        match self.channel.svc.call_native_reply_owned_with_ipc(
            ChannelCommand::reserved_raw(
                request,
                reservation,
                self.channel.native_dispatch_origin.clone(),
            ),
            &current,
            base,
            0,
        ) {
            Ok(reply) => NativeOwnedReservedResponseFuture {
                state: NativeOwnedResponseState::Rx(reply),
            },
            Err((error, _unused)) => failure(error),
        }
    }
}
impl Channel {
    /// Actual native pre-reservation reply stage, preserving real sticky and
    /// transport failure owners without transport::Error/BoxError conversion.
    pub async fn reserve_native_current_stream_owned(
        &mut self,
        request: NativeCurrentStreamRequest,
    ) -> Result<NativeCurrentStreamReservation, NativeTransportFailure> {
        let current = request.physical_scope().ok_or_else(|| {
            NativeTransportFailure::refused(bytes::native_funding::Error::ScopeMismatch)
        })?;
        let base = self.native_buffer_base.as_ref().ok_or_else(|| {
            NativeTransportFailure::refused(bytes::native_funding::Error::ScopeMismatch)
        })?;
        let request = request.attach_connection_control_base(base.clone());
        std::future::poll_fn(|cx| self.svc.poll_ready_native_owned(cx, &current, base))
            .await
            .map_err(NativeTransportFailure::Control)?;
        let reply = self
            .svc
            .call_native_reply_owned_with_ipc(
                ChannelCommand::reserve(request, self.native_dispatch_origin.clone()),
                &current,
                base,
                0,
            )
            .map_err(|(error, _unused)| NativeTransportFailure::refused(error))?;
        let mut future = reply.await.map_err(NativeTransportFailure::Control)?;
        let mut reply = std::future::poll_fn(|cx| Pin::new(&mut future).poll(cx))
            .await
            .map_err(NativeTransportFailure::inner)?;
        if let Some(error) = reply.native_failure.take() {
            return Err(error);
        }
        reply.reservation.take().ok_or_else(|| {
            NativeTransportFailure::refused(bytes::native_funding::Error::ScopeMismatch)
        })
    }
}
