//! One actual raw RunJobs opening on the SAME native dispatch/current slot.
//! Process original pays only fixed constructor/transport work; no Job body.
use super::{WorkerConnection, WorkerConnectionError as E};
use bytes::native_funding::{
    AllocationRequest, Charge, IpcCharge, IpcSubshare, RequestedLayout, Role, ScopeRef,
    SourceAllocationRequest, SourceOperation,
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
// One closed transport literal, not a caller-selected name or body family.
const SOURCE_MODE_HEADER_NAME: &str = NativeConnectionOrigin::raw_response_metadata_mode_name();
const RAW_OPEN_PATH: &str = "/prisena.format_worker.v2.ControlLane/RunJobs";
const FIXED_HEADERS: [(&str, &str); 3] = [
    ("content-type", "application/grpc"),
    ("te", "trailers"),
    (SOURCE_MODE_HEADER_NAME, "raw-v1"),
];
// h2's selected HEADERS encoder prices its exact fixed fields/pseudos as a
// header list, then adds its source-defined HPACK reserve and 9-byte frame head.
// This caller owns those literal inputs; observed allocations choose no price.
fn fixed_encoded_header_capacities() -> Result<[usize; 2]> {
    let [path, scheme, authority] = fixed_pseudo_values()?;
    let pseudos = [
        (":method", http::Method::POST.as_str()),
        (":path", path),
        (":scheme", scheme),
        (":authority", authority),
    ];
    let header_list =
        FIXED_HEADERS
            .into_iter()
            .chain(pseudos)
            .try_fold(0usize, |n, (name, value)| {
                n.checked_add(name.len())
                    .and_then(|n| n.checked_add(value.len()))
                    .and_then(|n| n.checked_add(32))
                    .ok_or(E::CapacityExceeded)
            })?;
    let wire = NativeConnectionOrigin::native_write_source_capacities(header_list)
        .map_err(|_| E::CapacityExceeded)?[2];
    let hpack = wire.checked_sub(9).ok_or(E::CapacityExceeded)?;
    Ok([wire, hpack])
}

// These same fixed literals reach h2 through the existing AddOrigin layer.
fn fixed_pseudo_values() -> Result<[&'static str; 3]> {
    let (scheme, authority) = super::INHERITED_WORKER_ORIGIN
        .split_once("://")
        .ok_or(E::FailedPrecondition)?;
    Ok([RAW_OPEN_PATH, scheme, authority])
}
/// Both actual h2 pseudo constructors keep their own independently paid copies.
/// IPC is a subset of the same byte backing, never an additional allowance.
pub fn native_raw_job_open_fixed_pseudo_ipc_bytes() -> Result<usize> {
    let pseudos = fixed_pseudo_values()?.iter().try_fold(0usize, |n, value| {
        n.checked_add(value.len().checked_mul(2).ok_or(E::CapacityExceeded)?)
            .ok_or(E::CapacityExceeded)
    })?;
    fixed_encoded_header_capacities()?
        .into_iter()
        .try_fold(pseudos, |n, bytes| {
            n.checked_add(bytes).ok_or(E::CapacityExceeded)
        })
}

fn source_mode_header_name_requested_layouts() -> Result<[RequestedLayout; 3]> {
    bytes::BytesMut::native_capacity_requested_layouts(SOURCE_MODE_HEADER_NAME.len())
        .map_err(|_| E::CapacityExceeded)
}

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
    for (name, value) in FIXED_HEADERS {
        let name = http::HeaderName::try_from_native_bytes_request(
            name.as_bytes(),
            &work.scope,
            IpcCharge::Control,
        )
        .map_err(|_| E::CapacityExceeded)?;
        let value = http::HeaderValue::from_static(value);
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
    *request.uri_mut() = http::Uri::from_static(RAW_OPEN_PATH);
    *request.headers_mut() = headers;
    let response = tokio::time::timeout(timeout, service.call_raw_owned(request))
        .await
        .map_err(|_| E::ControlTimeout)?
        .map_err(|_| E::WorkerLost)?;
    if response.status() != http::StatusCode::OK
        || response
            .headers()
            .get(SOURCE_MODE_HEADER_NAME)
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
        SourceOperation::H2SendFrame => {
            same(&WorkerConnection::known_current_send_frame_requested_layouts())
        }
        SourceOperation::H2EncoderContinuation => {
            same(&WorkerConnection::known_current_encoder_requested_layouts()[1..2])
        }
        _ => false,
    }
}
/// Closed actual plain callee families. ProcessRawScope uses this ONLY in its
/// fixed opening role. This matcher checks layout quantities only; the private
/// fixed caller and prior Source qualification restrict the actual header name.
/// Matching a layout does not authorize header contents, bodies or a Source.
pub fn matches_native_raw_job_open_callee_request(request: AllocationRequest<'_>) -> bool {
    let same = |expected: &[RequestedLayout]| {
        request.actual.len() == expected.len()
            && request
                .actual
                .iter()
                .zip(expected)
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
    };
    if let IpcCharge::Subshares(shares) = request.ipc {
        return shares.len() == 1
            && shares[0].layout_index == 0
            && fixed_pseudo_values().is_ok_and(|values| {
                fixed_encoded_header_capacities().is_ok_and(|encoded| {
                    values
                        .into_iter()
                        .map(str::len)
                        .chain(encoded)
                        .any(|bytes| {
                            shares[0].bytes == bytes
                                && bytes::BytesMut::native_capacity_requested_layouts(bytes)
                                    .is_ok_and(|layouts| same(&layouts))
                        })
                })
            });
    }
    if request.ipc != IpcCharge::Control {
        return false;
    }
    http::HeaderMap::<http::HeaderValue>::native_capacity_requested_layouts(3, 0)
        .is_ok_and(|v| same(&v))
        || source_mode_header_name_requested_layouts().is_ok_and(|v| same(&v))
        || same(&NativeConnectionOrigin::native_stream_state_requested_layouts())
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
        "source_mode_header_name",
        &source_mode_header_name_requested_layouts()?,
    );
    // Pseudo::request_native, followed by Headers::try_attach_native_scope's
    // independent Pseudo::try_copy_native. Both full sets can overlap.
    for _ in 0..2 {
        for (name, value) in ["pseudo_path", "pseudo_scheme", "pseudo_authority"]
            .into_iter()
            .zip(fixed_pseudo_values()?)
        {
            visit(
                name,
                &bytes::BytesMut::native_capacity_requested_layouts(value.len())
                    .map_err(|_| E::CapacityExceeded)?,
            );
        }
    }
    for (name, capacity) in ["headers_wire", "headers_hpack"]
        .into_iter()
        .zip(fixed_encoded_header_capacities()?)
    {
        visit(
            name,
            &bytes::BytesMut::native_capacity_requested_layouts(capacity)
                .map_err(|_| E::CapacityExceeded)?,
        );
    }
    // The actual nested h2 queue constructor additionally requires its typed
    // H2SendFrame source operation; this quantity does not admit bare callers.
    visit(
        "encoder_continuation",
        &WorkerConnection::known_current_encoder_requested_layouts()[1..2],
    );
    visit(
        "send_frame",
        &WorkerConnection::known_current_send_frame_requested_layouts(),
    );
    visit(
        "stream_state",
        &NativeConnectionOrigin::native_stream_state_requested_layouts(),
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

/// Pure selected-source quantities for the one affine process response role.
/// Source eligibility is established by the private issued/reserved Stream
/// token; matching these sizes or parts alone cannot create that token.
pub fn native_raw_job_metadata_visit_layouts(
    mut visit: impl FnMut(&[RequestedLayout]),
) -> Result<()> {
    for layout in NativeConnectionOrigin::raw_response_metadata_receive_bytes_layouts()
        .map_err(|_| E::CapacityExceeded)?
    {
        visit(&layout);
    }
    for layout in NativeConnectionOrigin::raw_response_metadata_receive_maps()
        .map_err(|_| E::CapacityExceeded)?
    {
        visit(&layout);
    }
    visit(&NativeConnectionOrigin::recv_event_current_requested_layouts());
    Ok(())
}
pub fn native_raw_job_metadata_ipc_bytes() -> Result<usize> {
    NativeConnectionOrigin::raw_response_metadata_receive_ipc_bytes()
        .map_err(|_| E::CapacityExceeded)
}
pub(super) fn classify_native_raw_metadata_source_request(
    source: SourceAllocationRequest<'_>,
) -> Option<super::native_job_queue::NativeRawJobChannelSourceFamily> {
    use super::native_job_queue::NativeRawJobChannelSourceFamily as F;
    use bytes::native_funding::H2RawResponseMetadataPart as P;
    let SourceOperation::H2RawResponseMetadata(part) = source.operation() else {
        return None;
    };
    let request = source.request();
    let same = |expected: &[RequestedLayout]| {
        request.actual.len() == expected.len()
            && request
                .actual
                .iter()
                .zip(expected)
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
    };
    let fields = NativeConnectionOrigin::raw_response_metadata_fields();
    let (capacity, family) = match part {
        P::Wire => {
            let capacity = request.actual.first()?.layout.size();
            let maximum =
                NativeConnectionOrigin::raw_response_metadata_encoded_capacities().ok()?[0];
            if capacity < 9 || capacity > maximum {
                return None;
            }
            (capacity, F::MetadataWire)
        }
        P::ContentTypeValue => (fields[0].1.len(), F::MetadataContentTypeValue),
        P::ModeName => (fields[1].0.len(), F::MetadataModeName),
        P::ModeValue => (fields[1].1.len(), F::MetadataModeValue),
        P::Map => {
            return (request.ipc == IpcCharge::Control
                && same(&NativeConnectionOrigin::raw_response_metadata_receive_maps().ok()?[0]))
            .then_some(F::MetadataMap);
        }
        P::RecvHeaders => {
            return (request.ipc == IpcCharge::Control
                && same(&NativeConnectionOrigin::recv_event_current_requested_layouts()))
            .then_some(F::MetadataRecvHeaders);
        }
    };
    let ipc = [IpcSubshare {
        layout_index: 0,
        bytes: capacity,
    }];
    (request.ipc == IpcCharge::Subshares(&ipc)
        && same(&bytes::BytesMut::native_capacity_requested_layouts(capacity).ok()?))
    .then_some(family)
}
