//! Concrete same-route router. Native Incoming/data retain their source types;
//! the ordinary branch uses the unchanged Tonic deadline/recovery middleware.
use super::{ControlService, SharedState, job_channel, raw_response::NativeRawEventsBody};
use http_body::{Body as HttpBody, Frame, SizeHint};
use hyper::body::Incoming;
use prisena_format_plugin_contract::grpc_wire::control_lane_server::ControlLaneServer;
use std::{
    future::Future,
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
    transport::server::{NativeRawBodyData, OrdinaryGrpcMiddleware, ordinary_grpc_service},
};

const ROUTE: &str = "/prisena.format_worker.v2.ControlLane/RunJobs";
const MODE: &str = super::raw_control::RESPONSE_MODE_HEADER;
type Ordinary = OrdinaryGrpcMiddleware<ControlLaneServer<ControlService>>;
type OrdinaryFuture = <Ordinary as Service<Request<Body>>>::Future;
type OrdinaryError = <Ordinary as Service<Request<Body>>>::Error;

#[derive(Clone)]
pub(super) struct RunJobsRouter {
    shared: Arc<SharedState>,
    ordinary: Ordinary,
}
impl RunJobsRouter {
    pub(super) fn new(
        shared: Arc<SharedState>,
        ordinary: ControlLaneServer<ControlService>,
    ) -> Self {
        Self {
            shared,
            ordinary: ordinary_grpc_service(ordinary, None),
        }
    }
    pub(crate) fn requested_layout() -> std::alloc::Layout {
        std::alloc::Layout::new::<Self>()
    }
}
#[expect(
    clippy::large_enum_variant,
    reason = "RunJobs raw Response and its existing native body move inline through the measured service future; another Box would introduce an unadmitted route-time owner"
)]
pub(super) enum RouterFuture {
    Ordinary(OrdinaryFuture),
    Raw(Option<Response<WorkerBody>>),
    // The already-funded abort-lanes source closes both actual sockets after
    // shared.shutdown is canceled. This emits no ordinary failure response.
    HardClosed,
}
impl Future for RouterFuture {
    type Output = Result<Response<WorkerBody>, OrdinaryError>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // SAFETY: the active ordinary future is never moved or replaced. The
        // raw branch contains no pinned future or native error conversion.
        match unsafe { self.get_unchecked_mut() } {
            Self::Ordinary(future) => {
                unsafe { Pin::new_unchecked(future) }
                    .poll(cx)
                    .map(|result| {
                        result.map(|response| {
                            response.map(|body| WorkerBody::Ordinary(Body::new(body)))
                        })
                    })
            }
            Self::Raw(response) => {
                Poll::Ready(Ok(response.take().expect("single raw router response")))
            }
            Self::HardClosed => Poll::Pending,
        }
    }
}
impl Service<Request<Incoming>> for RunJobsRouter {
    type Response = Response<WorkerBody>;
    type Error = OrdinaryError;
    type Future = RouterFuture;
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        <Ordinary as Service<Request<Body>>>::poll_ready(&mut self.ordinary, cx)
    }
    fn call(&mut self, request: Request<Incoming>) -> Self::Future {
        if request.uri().path() != ROUTE || !request.headers().contains_key(MODE) {
            return RouterFuture::Ordinary(self.ordinary.call(request.map(Body::new)));
        }
        let valid = request
            .headers()
            .get(MODE)
            .is_some_and(|v| v.as_bytes() == b"raw-v1")
            && request.method() == http::Method::POST
            && request
                .headers()
                .get(http::header::CONTENT_TYPE)
                .is_some_and(|v| v.as_bytes() == b"application/grpc");
        if !valid {
            return RouterFuture::Raw(Some(closed_response()));
        }
        let Some(binding) = request.body().native_raw_job_stream_binding() else {
            return RouterFuture::Raw(Some(closed_response()));
        };
        let bound = self
            .shared
            .binding()
            .lock()
            .is_ok_and(|state| state.control_bound && state.bulk_bound);
        if !bound {
            return RouterFuture::Raw(Some(closed_response()));
        }
        let channel = match self.shared.job_channel.claim_raw() {
            Ok(channel) => channel,
            Err(()) => {
                return RouterFuture::Raw(Some(closed_response()));
            }
        };
        if self
            .shared
            .jobs
            .bind_raw_job_channel(binding.origin(), binding.stream_id(), channel)
            .is_err()
        {
            self.shared.job_channel.release_raw();
            return RouterFuture::Raw(Some(closed_response()));
        }
        let Some(process) = self.shared.jobs.native_raw_process_source() else {
            self.shared.job_channel.release_raw();
            self.shared.shutdown.cancel();
            return RouterFuture::HardClosed;
        };
        let control = super::raw_control::RawControl::from_process(process);
        if self
            .shared
            .jobs
            .bind_process_raw_response_headers(&binding, &control.source())
            .is_err()
        {
            self.shared.job_channel.release_raw();
            self.shared.shutdown.cancel();
            return RouterFuture::HardClosed;
        }
        Self::start_prepaid(
            self.shared.clone(),
            request,
            channel,
            control,
            binding.origin().clone(),
        )
    }
}
impl RunJobsRouter {
    // SAME actual constructor path used after production source validation.
    // Financial tests may exercise it with the real prior original; this grants
    // no production RawReading/Source8 qualification or accepted admission.
    pub(super) fn start_prepaid(
        shared: Arc<SharedState>,
        request: Request<Incoming>,
        channel: u64,
        control: super::raw_control::RawControl,
        origin: tonic::transport::server::NativeConnectionOrigin,
    ) -> RouterFuture {
        let prepared = (|| {
            let working = control.constructor_work().map_err(|_| ())?;
            let headers = control.response_headers().map_err(|_| ())?;
            let reader_payment = control.reader_control().map_err(|_| ())?;
            let body_payment = control.body_control().map_err(|_| ())?;
            let scope = control.source();
            // SAME old eight-slot source queue; no ordinary ctor/post-adoption.
            let (events, receiver) = unsafe {
                tokio::sync::mpsc::channel_source_native(job_channel::JOB_CHANNEL_EVENTS, &scope)
            }
            .map_err(|_| ())?;
            Ok::<_, ()>((
                control,
                working,
                reader_payment,
                body_payment,
                events,
                receiver,
                headers,
            ))
        })();
        let (control, working, reader_payment, body_payment, events, receiver, headers) =
            match prepared {
                Ok(prepared) => prepared,
                Err(()) => {
                    shared.job_channel.release_raw();
                    shared.shutdown.cancel();
                    return RouterFuture::HardClosed;
                }
            };
        let scope = control.source();
        let future = job_channel::serve_raw(
            shared.clone(),
            channel,
            request.into_body(),
            events,
            control,
            reader_payment,
        );
        // Actual source Task Cell/invoice/thresholdBox BEFORE constructors;
        // the future's own by-value construction work was prepaid above.
        let task = unsafe { tokio::native_current_funding::spawn_unit_native(future, &scope) };
        drop(scope); // erased alias FIRST; paired typed owners retain real loans
        if let Err((_, future)) = task {
            drop(future);
            drop(receiver);
            drop(body_payment);
            drop(working);
            shared.job_channel.release_raw();
            shared.shutdown.cancel();
            return RouterFuture::HardClosed;
        }
        #[cfg(test)]
        if let Ok(task) = task {
            super::raw_control::tests::spawned(task);
        }
        #[cfg(not(test))]
        drop(task); // same original serve task; real final ref retains invoice
        // Wake actual same driver only AFTER the paid queue/task are published.
        if origin.notify_raw_read_ready().is_err() {
            shared.shutdown.cancel();
            return RouterFuture::HardClosed;
        }
        let mut response = Response::new(WorkerBody::Raw(NativeRawEventsBody::new(
            receiver,
            shared.clone(),
            body_payment,
        )));
        *response.headers_mut() = headers;
        drop(working); // ctor stack values moved to separately paid actual owners
        RouterFuture::Raw(Some(response))
    }
}
fn closed_response() -> Response<WorkerBody> {
    let mut response = Response::new(WorkerBody::Empty);
    response.headers_mut().insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_static("application/grpc"),
    );
    response
        .headers_mut()
        .insert("grpc-status", http::HeaderValue::from_static("9"));
    response
}
#[expect(
    clippy::large_enum_variant,
    reason = "NativeRawEventsBody keeps its paid RawEventsBody Box and outside RawBodyPayment retirement together; boxing this arm adds a second backing absent from raw_job_channel_control_requested_layouts"
)]
pub(super) enum WorkerBody {
    Ordinary(Body),
    Raw(NativeRawEventsBody),
    Empty,
}
impl HttpBody for WorkerBody {
    type Data = NativeRawBodyData;
    type Error = tonic::Status;
    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        // SAFETY: neither variant's pinned body is moved while being polled.
        match unsafe { self.get_unchecked_mut() } {
            Self::Ordinary(body) => Pin::new(body).poll_frame(cx).map(|result| {
                result.map(|result| result.map(|frame| frame.map_data(NativeRawBodyData::ordinary)))
            }),
            Self::Raw(body) => unsafe { Pin::new_unchecked(body) }.poll_frame(cx),
            Self::Empty => Poll::Ready(None),
        }
    }
    fn is_end_stream(&self) -> bool {
        match self {
            Self::Ordinary(body) => body.is_end_stream(),
            Self::Raw(_) => false,
            Self::Empty => true,
        }
    }
    fn size_hint(&self) -> SizeHint {
        match self {
            Self::Ordinary(body) => body.size_hint(),
            Self::Raw(_) => SizeHint::new(),
            Self::Empty => SizeHint::with_exact(0),
        }
    }
}
