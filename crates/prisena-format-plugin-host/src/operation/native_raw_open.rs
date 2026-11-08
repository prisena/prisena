//! One actual raw RunJobs opening on the SAME native dispatch/current slot.
//! Process original pays only fixed constructor/transport work; no Job body.
use super::{WorkerConnection, WorkerConnectionError as E};
use bytes::native_funding::{
    AllocationRequest, Charge, IpcCharge, RequestedLayout, Role, ScopeRef, SourceAllocationRequest,
    SourceOperation,
};
use std::{alloc::Layout, future::Future, mem::ManuallyDrop, time::Duration};
use tonic::{
    codegen::http,
    transport::channel::{
        Channel, NativeConnectionOrigin, NativeCurrentStreamOwner, NativeCurrentStreamRequest,
        NativeRunJobsBody, NativeRunJobsResponseBody,
    },
};
type Result<T> = std::result::Result<T, E>;
struct OpenOwner {
    epoch: u64,
    charge: Option<ManuallyDrop<Charge>>,
}
impl Drop for OpenOwner {
    fn drop(&mut self) {}
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
// SAFETY: this exact Box and request State/Slot source are prepaid together;
// consume actual Box before original debit. UnknownDrop preserves MD debt.
unsafe impl NativeCurrentStreamOwner for OpenOwner {
    fn connection_epoch(&self) -> u64 {
        self.epoch
    }
    fn destroy(self: Box<Self>) {
        let mut value = unbox(self);
        let charge = value.charge.take();
        drop(value);
        drop(charge.map(ManuallyDrop::into_inner));
    }
}
struct Work {
    channel: Channel,
    receiver:
        Option<tokio::sync::mpsc::UnboundedReceiver<tonic::transport::server::NativeRawBodyData>>,
    scope: ScopeRef,
    base: bytes::native_funding::ConnectionControlScopeRef,
    origin: NativeConnectionOrigin,
    required: tonic::transport::server::NativeRawResponseRequired,
    epoch: u64,
    timeout: Duration,
    controller: Option<Charge>,
}
async fn run(work: Option<Work>) -> Result<NativeRunJobsResponseBody> {
    let mut work = work.ok_or(E::FailedPrecondition)?;
    let owner = Box::new(OpenOwner {
        epoch: work.epoch,
        charge: work.controller.take().map(ManuallyDrop::new),
    });
    let request = unsafe { NativeCurrentStreamRequest::from_prepaid_owner(owner) }
        .attach_physical_scope(work.scope.clone())
        .attach_raw_response_required(work.required.clone());
    let reservation = tokio::time::timeout(
        work.timeout,
        work.channel.reserve_native_current_stream_owned(request),
    )
    .await
    .map_err(|_| E::ControlTimeout)?
    .map_err(|_| E::WorkerLost)?;
    let mut service = unsafe {
        work.channel
            .try_for_native_current(reservation, &work.origin, &work.base)
    }
    .map_err(|_| E::PermissionDenied)?;
    std::future::poll_fn(|cx| service.poll_ready_owned(cx))
        .await
        .map_err(|_| E::WorkerLost)?;
    let mut headers = http::HeaderMap::try_with_native_capacity(3, 0, &work.scope)
        .map_err(|_| E::CapacityExceeded)?;
    for (name, value) in [
        (
            http::header::CONTENT_TYPE,
            http::HeaderValue::from_static("application/grpc"),
        ),
        (http::header::TE, http::HeaderValue::from_static("trailers")),
        (
            http::HeaderName::from_static("x-prisena-job-channel-source-mode"),
            http::HeaderValue::from_static("raw-v1"),
        ),
    ] {
        headers
            .try_insert_native(name, value, &work.scope)
            .map_err(|_| E::CapacityExceeded)?;
    }
    // Move the SAME receiver once. An unused controller token remains last
    // in Work, after every capture, and returns only if no owner was built.
    let receiver = work.receiver.take().ok_or(E::ProtocolFailure)?;
    let timeout = work.timeout;
    let body = unsafe { NativeRunJobsBody::from_existing_receiver(receiver) };
    let mut request = http::Request::new(body);
    *request.method_mut() = http::Method::POST;
    *request.version_mut() = http::Version::HTTP_2;
    *request.uri_mut() = http::Uri::from_static("/prisena.format_worker.v2.ControlLane/RunJobs");
    *request.headers_mut() = headers;
    let response = tokio::time::timeout(timeout, service.call_raw_owned(request))
        .await
        .map_err(|_| E::ControlTimeout)?
        .map_err(|_| E::WorkerLost)?;
    if response.status() != http::StatusCode::OK
        || response
            .headers()
            .get("x-prisena-job-channel-source-mode")
            .is_none_or(|v| v != "raw-v1")
    {
        return Err(E::ProtocolFailure);
    }
    Ok(response.into_body())
}
/// Exact actual source controller family, with its independent owner Box.
pub fn native_raw_job_open_controller_requested_layouts() -> Result<[RequestedLayout; 3]> {
    let [state, slot] =
        NativeCurrentStreamRequest::requested_layouts().map_err(|_| E::CapacityExceeded)?;
    Ok([
        RequestedLayout {
            role: Role::Backing,
            layout: state,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: slot,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<OpenOwner>(),
        },
    ])
}
/// Actual named caller Future, capture and HTTP request working values.
pub fn native_raw_job_open_working_requested_layouts() -> [RequestedLayout; 3] {
    [
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::for_value(&run(None)),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<Work>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<http::Request<NativeRunJobsBody>>(),
        },
    ]
}
fn boxed<F: Future>(_: &F) -> Option<RequestedLayout> {
    tokio::native_current_funding::native_block_on_future_box_requested_layout::<F>()
}
/// Parker fixed family and actual optional named Future Box, no generic payer.
pub fn native_raw_job_open_parker_requested_layouts() -> Result<([RequestedLayout; 4], usize)> {
    let fixed = tokio::native_current_funding::native_parker_requested_layouts()
        .map_err(|_| E::CapacityExceeded)?;
    let extra = boxed(&run(None));
    Ok((
        [fixed[0], fixed[1], fixed[2], extra.unwrap_or(fixed[2])],
        if extra.is_some() { 4 } else { 3 },
    ))
}
/// Closed source-operation quantity matching for the actual raw opener only.
pub fn matches_native_raw_job_open_source_request(source: SourceAllocationRequest<'_>) -> bool {
    let request = source.request();
    if request.ipc != IpcCharge::Control {
        return false;
    }
    let same = |expected: &[RequestedLayout]| {
        request.actual.len() == expected.len()
            && request
                .actual
                .iter()
                .zip(expected)
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
    };
    match source.operation() {
        SourceOperation::TokioMpscChannel => {
            native_raw_job_open_controller_requested_layouts().is_ok_and(|v| same(&v))
                || same(&native_raw_job_open_working_requested_layouts())
        }
        SourceOperation::TokioNativeParker => {
            native_raw_job_open_parker_requested_layouts().is_ok_and(|(v, n)| same(&v[..n]))
        }
        _ => false,
    }
}
/// Closed actual plain callee families. ProcessRawScope uses this ONLY in its
/// fixed opening role; no Bytes/DTO/body/subshare family can match.
pub fn matches_native_raw_job_open_callee_request(request: AllocationRequest<'_>) -> bool {
    if request.ipc != IpcCharge::Control {
        return false;
    }
    let same = |expected: &[RequestedLayout]| {
        request.actual.len() == expected.len()
            && request
                .actual
                .iter()
                .zip(expected)
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
    };
    http::HeaderMap::<http::HeaderValue>::native_capacity_requested_layouts(3, 0)
        .is_ok_and(|v| same(&v))
        || same(&WorkerConnection::known_host_current_command_future_requested_layouts())
        || same(&WorkerConnection::known_host_current_reserve_future_requested_layouts())
        || same(&WorkerConnection::known_host_current_dispatch_requested_layouts())
        || WorkerConnection::known_host_current_command_reply_requested_layouts()
            .is_ok_and(|v| same(&v))
        || same(&WorkerConnection::known_host_current_hyper_dispatch_requested_layouts())
        || WorkerConnection::known_host_current_hyper_reply_requested_layouts()
            .is_ok_and(|families| families.iter().any(|v| same(v)))
}
/// Visit each exact native raw-open callee constructor family separately.
/// These are only quantities; no generic type/role/peer amount chooses a base.
pub fn native_raw_job_open_visit_callee_layouts(
    mut visit: impl FnMut(&'static str, &[RequestedLayout]),
) -> Result<()> {
    visit(
        "header_map",
        &http::HeaderMap::<http::HeaderValue>::native_capacity_requested_layouts(3, 0)
            .map_err(|_| E::CapacityExceeded)?,
    );
    visit(
        "command_future",
        &WorkerConnection::known_host_current_command_future_requested_layouts(),
    );
    visit(
        "reserve_future",
        &WorkerConnection::known_host_current_reserve_future_requested_layouts(),
    );
    visit(
        "dispatch",
        &WorkerConnection::known_host_current_dispatch_requested_layouts(),
    );
    visit(
        "command_reply",
        &WorkerConnection::known_host_current_command_reply_requested_layouts()
            .map_err(|_| E::CapacityExceeded)?,
    );
    visit(
        "hyper_dispatch",
        &WorkerConnection::known_host_current_hyper_dispatch_requested_layouts(),
    );
    let reply = WorkerConnection::known_host_current_hyper_reply_requested_layouts()
        .map_err(|_| E::CapacityExceeded)?;
    visit("hyper_reply_0", &reply[0]);
    visit("hyper_reply_1", &reply[1]);
    Ok(())
}
pub(super) fn open(
    connection: &WorkerConnection,
    receiver: tokio::sync::mpsc::UnboundedReceiver<tonic::transport::server::NativeRawBodyData>,
    scope: &ScopeRef,
    required: tonic::transport::server::NativeRawResponseRequired,
) -> Result<NativeRunJobsResponseBody> {
    let work =
        super::native_job_queue::reserve(scope, &native_raw_job_open_working_requested_layouts())?;
    let controller = super::native_job_queue::reserve(
        scope,
        &native_raw_job_open_controller_requested_layouts()?,
    )?;
    let base = connection.native_connection_control_scope()?;
    let origin = connection
        .inner
        .native_generation
        .as_ref()
        .ok_or(E::FailedPrecondition)?
        .control
        .clone();
    let channel = unsafe {
        connection
            .inner
            .native_control_channel
            .try_clone_native_buffer(&origin, &base)
    }
    .map_err(|_| E::FailedPrecondition)?;
    let timeout = connection.control_timeout()?;
    let handle = connection.inner.runtime.handle();
    let proof = super::host_native_base::host_native_seed_proof(&connection.inner, handle)?;
    let future = run(Some(Work {
        channel,
        receiver: Some(receiver),
        scope: scope.clone(),
        base,
        origin,
        required,
        epoch: connection.inner.call_context.connection_epoch,
        timeout,
        controller: Some(controller),
    }));
    let result = unsafe { handle.block_on_native(future, scope, &proof) }
        .map_err(|_| E::CapacityExceeded)?;
    drop(work);
    result
}
