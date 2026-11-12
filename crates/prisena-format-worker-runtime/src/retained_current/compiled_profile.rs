//! Complete fixed retained-caller source vocabulary. All monetary descriptors
//! are derived from actual named constructors/source bounds; producer capacity
//! remains a separate policy dimension, never an invented physical Layout.
use super::*;
use bytes::native_funding::{
    AllocationRequest, IpcCharge, IpcSubshare, RequestedLayout, Role, SourceOperation as Op,
};
use prisena_format_plugin_contract::{
    native_source_layouts::{self, SourceLayoutRow},
    retained_current::NativeRetainedOperationKind as Kind,
};
use sha2::Sha256;
use tonic::codegen::http;
const HEADER_BYTES: usize = prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES;
const FIELD_OVERHEAD: usize = 32;
const PRODUCER_CAPACITY: usize = 8 * 1024 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeRetainedRequirementError {
    Bound,
    Capacity,
    Missing,
    Layout,
    Ipc,
    Digest,
    SourceIncomplete,
}
#[derive(Clone, Copy, Debug)]
pub struct NativeRetainedCompiledRequirements {
    pub kind: Kind,
    pub entry: Layout,
    /// Actual reserve_future_scope request envelope, not a contiguous source
    /// object or producer worst-case. Each covered source pays its own layout.
    pub codec_future: Layout,
    pub codec_ipc_bytes: usize,
    pub producer_capacity_bytes: usize,
    pub delegated_live_bytes: usize,
    pub delegated_ipc_bytes: usize,
    pub header_list_bytes: usize,
    pub native_private_request_bytes: usize,
    pub native_encoded_request_bytes: usize,
}
fn same(actual: &[RequestedLayout], expected: &[RequestedLayout]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.role == b.role && a.layout == b.layout)
}
fn task_matches(
    actual: &[RequestedLayout],
    quote: tokio::native_current_funding::NativeUnitTaskLayouts,
) -> bool {
    let expected = [
        quote.cell,
        quote.invoice,
        quote.future_box.unwrap_or(quote.invoice),
    ];
    same(
        actual,
        &expected[..if quote.future_box.is_some() { 3 } else { 2 }],
    )
}
fn blocking_matches(actual: &[RequestedLayout]) -> bool {
    let quote = crate::grpc::native_retained_source_layouts().projection_callback;
    let expected = [
        quote.cell,
        quote.invoice,
        quote.closure_box.unwrap_or(quote.invoice),
    ];
    same(
        actual,
        &expected[..if quote.closure_box.is_some() { 3 } else { 2 }],
    )
}
fn strict_bytes(request: AllocationRequest<'_>) -> bool {
    bytes::native_funding::matches_bytes_layouts(request.actual)
        && request.ipc
            == IpcCharge::Subshares(&[IpcSubshare {
                layout_index: 0,
                bytes: request.actual[0].layout.size(),
            }])
}
fn strict_headers(request: AllocationRequest<'_>) -> bool {
    if request.ipc != IpcCharge::Control
        || !http::native_funding::matches_header_map_layouts(request.actual)
    {
        return false;
    }
    let fields = HEADER_BYTES / FIELD_OVERHEAD;
    let Ok(limit) =
        http::HeaderMap::<http::HeaderValue>::native_capacity_requested_layouts(fields * 2, fields)
    else {
        return false;
    };
    request.actual.iter().zip(limit).all(|(actual, maximum)| {
        actual.role == maximum.role
            && actual.layout.align() == maximum.layout.align()
            && actual.layout.size() <= maximum.layout.size()
    })
}
fn source_request(kind: Kind, operation: Option<Op>, request: AllocationRequest<'_>) -> bool {
    let body = tonic::transport::server::native_raw_body_encoder_requested_layouts();
    let incoming =
        tonic::transport::server::NativeConnectionOrigin::recv_event_current_requested_layouts();
    let send = tonic::transport::server::native_raw_body_send_frame_requested_layouts();
    let partial =
        tonic::transport::server::NativeConnectionOrigin::decoder_partial_current_requested_layouts(
        );
    let stream = crate::native_bulk_server_task_requirements();
    match operation {
        None => {
            // No size collision can turn a bare request into one of these
            // actual constructor source operations.
            if same(request.actual, &incoming)
                || same(request.actual, &send)
                || same(request.actual, &partial)
                || body
                    .iter()
                    .any(|item| same(request.actual, std::slice::from_ref(item)))
                || stream
                    .stream_tasks
                    .into_iter()
                    .any(|quote| task_matches(request.actual, quote))
            {
                return false;
            }
            strict_bytes(request)
                || (request.ipc == IpcCharge::Control
                    && (strict_headers(request)
                        || tonic::transport::server::NativeConnectionOrigin::matches_native_stream_state_layouts(request.actual)
                        || (kind == Kind::Projection && blocking_matches(request.actual))))
        }
        Some(Op::HyperServerStream) => {
            request.ipc == IpcCharge::Control
                && same(
                    request.actual,
                    &[RequestedLayout {
                        role: Role::Backing,
                        layout: stream.stream_constructor,
                    }],
                )
        }
        Some(Op::TokioUnitTask) => {
            request.ipc == IpcCharge::Control
                && stream
                    .stream_tasks
                    .into_iter()
                    .any(|quote| task_matches(request.actual, quote))
        }
        Some(Op::H2RecvEvent) => {
            request.ipc == IpcCharge::Control && same(request.actual, &incoming)
        }
        Some(Op::H2SendFrame) => request.ipc == IpcCharge::Control && same(request.actual, &send),
        Some(Op::H2DecoderPartial) => {
            request.ipc == IpcCharge::Control && same(request.actual, &partial)
        }
        Some(Op::H2EncoderData) => {
            request.ipc == IpcCharge::Control && same(request.actual, &body[..1])
        }
        Some(Op::H2EncoderContinuation) => {
            request.ipc == IpcCharge::Control && same(request.actual, &body[1..])
        }
        // PING is checked against actual source getters + explicit subshares
        // by CanonicalCurrentScope, independently of this full layout matcher.
        _ => false,
    }
}
pub(super) fn projection_source(operation: Option<Op>, request: AllocationRequest<'_>) -> bool {
    source_request(Kind::Projection, operation, request)
}
fn fetch_source(operation: Option<Op>, request: AllocationRequest<'_>) -> bool {
    source_request(Kind::FetchResult, operation, request)
}
struct Sum {
    live: usize,
    ipc: usize,
}
impl Sum {
    fn add(
        &mut self,
        layout: Option<Layout>,
        ipc: usize,
        copies: usize,
    ) -> Result<(), NativeRetainedRequirementError> {
        let Some(layout) = layout else {
            if ipc != 0 {
                return Err(NativeRetainedRequirementError::Ipc);
            }
            return Ok(());
        };
        if ipc > layout.size() {
            return Err(NativeRetainedRequirementError::Ipc);
        }
        self.live = self
            .live
            .checked_add(
                layout
                    .size()
                    .checked_mul(copies)
                    .ok_or(NativeRetainedRequirementError::Capacity)?,
            )
            .ok_or(NativeRetainedRequirementError::Capacity)?;
        self.ipc = self
            .ipc
            .checked_add(
                ipc.checked_mul(copies)
                    .ok_or(NativeRetainedRequirementError::Capacity)?,
            )
            .ok_or(NativeRetainedRequirementError::Capacity)?;
        Ok(())
    }
}
fn visit_parts(
    kind: Kind,
    max_request: usize,
    max_response: usize,
    mut emit: impl FnMut(
        &'static str,
        Option<Layout>,
        usize,
        usize,
    ) -> Result<(), NativeRetainedRequirementError>,
) -> Result<(), NativeRetainedRequirementError> {
    if max_request == 0
        || max_request
            > prisena_format_plugin_contract::MAX_OPERATION_PRIVATE_PAYLOAD_BYTES as usize
        || max_response > prisena_format_plugin_contract::grpc::MAX_TRANSFER_OBJECT_BYTES as usize
    {
        return Err(NativeRetainedRequirementError::Bound);
    }
    let (private_request, encoded_request) = codec::native_request_bounds(kind, max_request)
        .map_err(|_| NativeRetainedRequirementError::Bound)?;
    let read = tonic::transport::server::NativeConnectionOrigin::native_read_source_capacities(
        HEADER_BYTES,
    )
    .map_err(|_| NativeRetainedRequirementError::Capacity)?;
    let write = tonic::transport::server::NativeConnectionOrigin::native_write_source_capacities(
        HEADER_BYTES,
    )
    .map_err(|_| NativeRetainedRequirementError::Capacity)?;
    let input_frames = encoded_request
        .checked_add(5)
        .ok_or(NativeRetainedRequirementError::Capacity)?
        .div_ceil(read[2]);
    let bulk_payload = prisena_format_plugin_contract::grpc::BULK_CHUNK_PAYLOAD_BYTES;
    // Each source-owned application message is split independently by h2.
    // A short final message is priced from its own actual source extent.
    let full_chunks = max_response / bulk_payload;
    let remainder = max_response % bulk_payload;
    let full_wire_frames = bulk_payload
        .checked_add(codec::ENVELOPE_IPC_CAPACITY)
        .ok_or(NativeRetainedRequirementError::Capacity)?
        .div_ceil(read[2]);
    let last_wire_frames = if remainder != 0 || max_response == 0 {
        remainder
            .checked_add(codec::ENVELOPE_IPC_CAPACITY)
            .ok_or(NativeRetainedRequirementError::Capacity)?
            .div_ceil(read[2])
    } else {
        0
    };
    let output_frames = full_chunks
        .checked_mul(full_wire_frames)
        .and_then(|n| n.checked_add(last_wire_frames))
        .ok_or(NativeRetainedRequirementError::Capacity)?;
    let output_continuations = write[2].div_ceil(read[2]);
    let app = crate::grpc::native_retained_source_layouts();
    emit(
        "pending",
        Some(Pending::layout()),
        Pending::layout().size(),
        1,
    )?;
    emit(
        "future-control",
        Some(
            RetainedProjectionFutureScope::requested_layout()
                .map_err(|_| NativeRetainedRequirementError::Capacity)?,
        ),
        0,
        1,
    )?;
    let [scope, bridge] = CanonicalCurrentScope::requested_layouts()
        .map_err(|_| NativeRetainedRequirementError::Capacity)?;
    emit(
        "source-arc",
        Some(scope),
        CanonicalCurrentScope::frame_ipc_bytes(),
        1,
    )?;
    emit("source-bridge", Some(bridge), 0, 1)?;
    let cancel =
        cancellation::requested_layouts().map_err(|_| NativeRetainedRequirementError::Capacity)?;
    emit("cancel-root", Some(cancel[0]), 0, 1)?;
    emit("cancel-owner", Some(cancel[1]), 0, 1)?;
    emit("router", Some(app.router), 0, 1)?;
    emit("call", Some(app.call), 5, 1)?;
    emit("output", Some(app.output), 0, 1)?;
    emit(
        "borrowed-validation",
        Some(app.borrowed_validation_work),
        0,
        1,
    )?;
    emit("digest-work", Some(Layout::new::<Sha256>()), 0, 1)?;
    let chunks = max_response
        .max(1)
        .div_ceil(prisena_format_plugin_contract::grpc::BULK_CHUNK_PAYLOAD_BYTES);
    emit(
        "frame",
        Some(app.frame),
        codec::ENVELOPE_IPC_CAPACITY,
        chunks,
    )?;
    emit(
        "envelope-work",
        Some(app.envelope_work),
        codec::ENVELOPE_IPC_CAPACITY,
        1,
    )?;
    let caller = crate::job::native_retained::native_retained_caller_source_layouts();
    emit("result-pin", Some(caller[3]), 0, 1)?;
    if kind == Kind::Projection {
        emit("projection-work", Some(caller[1]), 0, 1)?;
        emit("projection-request", Some(caller[2]), 0, 1)?;
        emit("projection-joined", Some(caller[4]), 0, 1)?;
        emit(
            "request-children",
            Some(
                Layout::array::<u8>(
                    private_request
                        .checked_add(256)
                        .ok_or(NativeRetainedRequirementError::Capacity)?,
                )
                .map_err(|_| NativeRetainedRequirementError::Capacity)?,
            ),
            0,
            1,
        )?;
        emit(
            "session-alias-drop-work",
            Some(
                crate::hdfs_session_alias_drop_working_layout()
                    .map_err(|_| NativeRetainedRequirementError::Capacity)?,
            ),
            0,
            1,
        )?;
        let callback = app.projection_callback;
        emit("callback-cell", Some(callback.cell.layout), 0, 1)?;
        emit("callback-invoice", Some(callback.invoice.layout), 0, 1)?;
        emit(
            "callback-box",
            callback.closure_box.map(|item| item.layout),
            0,
            1,
        )?;
    } else {
        emit("fetch-work", Some(caller[0]), 0, 1)?;
    }
    let stream = crate::native_bulk_server_task_requirements();
    emit("hyper-stream-future", Some(stream.stream_constructor), 0, 1)?;
    // One selected runtime is active; price the larger of the exact same
    // fixed source's current/multi families, without a generic Task grant.
    let choose = |a: Layout, b: Layout| {
        if (a.size(), a.align()) >= (b.size(), b.align()) {
            a
        } else {
            b
        }
    };
    emit(
        "stream-cell",
        Some(choose(
            stream.stream_tasks[0].cell.layout,
            stream.stream_tasks[1].cell.layout,
        )),
        0,
        1,
    )?;
    emit(
        "stream-invoice",
        Some(choose(
            stream.stream_tasks[0].invoice.layout,
            stream.stream_tasks[1].invoice.layout,
        )),
        0,
        1,
    )?;
    let first = stream.stream_tasks[0].future_box.map(|item| item.layout);
    let second = stream.stream_tasks[1].future_box.map(|item| item.layout);
    emit(
        "stream-box",
        match (first, second) {
            (Some(a), Some(b)) => Some(choose(a, b)),
            (a, None) | (None, a) => a,
        },
        0,
        1,
    )?;
    let raw = bytes::BytesMut::native_capacity_requested_layouts(encoded_request)
        .map_err(|_| NativeRetainedRequirementError::Capacity)?;
    for (role, item) in ["input-bytes", "input-shared", "input-invoice"]
        .into_iter()
        .zip(raw)
    {
        emit(
            role,
            Some(item.layout),
            if item.role == Role::Backing {
                encoded_request
            } else {
                0
            },
            1,
        )?;
    }
    // These are actual independent byte-source constructors, including each
    // backing's real Shared/invoice controls. DATA body remains chained to its
    // prior original; the writer copies only its scalar prefix. Read frames
    // and partial HPACK accumulation can coexist with the owned unary input.
    let mut wire_byte_requests = 0usize;
    for (name, capacity, copies) in [
        ("wire-read", read[0], input_frames),
        ("wire-partial", read[1], 2usize),
        ("wire-write-data", write[1], 2usize),
        ("wire-write-headers", write[2], 2usize),
        ("wire-encoding-hpack", write[2] - 9, 1usize),
    ] {
        wire_byte_requests = wire_byte_requests
            .checked_add(copies)
            .ok_or(NativeRetainedRequirementError::Capacity)?;
        let layouts = bytes::BytesMut::native_capacity_requested_layouts(capacity)
            .map_err(|_| NativeRetainedRequirementError::Capacity)?;
        let roles = match name {
            "wire-read" => ["wire-read-bytes", "wire-read-shared", "wire-read-invoice"],
            "wire-partial" => [
                "wire-partial-bytes",
                "wire-partial-shared",
                "wire-partial-invoice",
            ],
            "wire-write-data" => [
                "wire-write-data-bytes",
                "wire-write-data-shared",
                "wire-write-data-invoice",
            ],
            "wire-write-headers" => [
                "wire-write-header-bytes",
                "wire-write-header-shared",
                "wire-write-header-invoice",
            ],
            _ => [
                "wire-encoding-hpack-bytes",
                "wire-encoding-hpack-shared",
                "wire-encoding-hpack-invoice",
            ],
        };
        for (role, item) in roles.into_iter().zip(layouts) {
            emit(
                role,
                Some(item.layout),
                if item.role == Role::Backing {
                    capacity
                } else {
                    0
                },
                copies,
            )?;
        }
    }
    // HTTP/2 header-list accounting includes the actual source's 32-byte
    // per-field overhead. Byte buffers are source-bounded separately below;
    // old/new HeaderMap arrays and invoice controls coexist during growth.
    let fields = HEADER_BYTES / FIELD_OVERHEAD;
    let headers = http::HeaderMap::<http::HeaderValue>::native_capacity_requested_layouts(
        fields
            .checked_mul(2)
            .ok_or(NativeRetainedRequirementError::Capacity)?,
        fields,
    )
    .map_err(|_| NativeRetainedRequirementError::Capacity)?;
    for (role, item) in [
        "headers-index",
        "headers-buckets",
        "headers-extra",
        "headers-invoice",
    ]
    .into_iter()
    .zip(headers)
    {
        emit(role, Some(item.layout), 0, 2)?;
    }
    let header_bytes = bytes::BytesMut::native_capacity_requested_layouts(HEADER_BYTES)
        .map_err(|_| NativeRetainedRequirementError::Capacity)?;
    emit(
        "header-bytes-envelope",
        Some(header_bytes[0].layout),
        HEADER_BYTES,
        2,
    )?;
    emit(
        "header-shared-controls",
        Some(header_bytes[1].layout),
        0,
        fields
            .checked_mul(2)
            .ok_or(NativeRetainedRequirementError::Capacity)?,
    )?;
    emit(
        "header-invoice-controls",
        Some(header_bytes[2].layout),
        0,
        fields
            .checked_mul(2)
            .ok_or(NativeRetainedRequirementError::Capacity)?,
    )?;
    // Refusal metadata and successful trailers are disjoint response paths.
    let status_name_bytes = GRPC_STATUS_NAME.len();
    let status_name = bytes::BytesMut::native_capacity_requested_layouts(status_name_bytes)
        .map_err(|_| NativeRetainedRequirementError::Capacity)?;
    for (role, part) in [
        "status-name-bytes",
        "status-name-shared",
        "status-name-invoice",
    ]
    .into_iter()
    .zip(status_name)
    {
        let ipc = if part.role == Role::Backing {
            status_name_bytes
        } else {
            0
        };
        emit(role, Some(part.layout), ipc, 1)?;
    }
    let huffman = bytes::BytesMut::native_capacity_requested_layouts(
        HEADER_BYTES
            .checked_mul(2)
            .ok_or(NativeRetainedRequirementError::Capacity)?,
    )
    .map_err(|_| NativeRetainedRequirementError::Capacity)?;
    for (role, item) in ["huffman-bytes", "huffman-shared", "huffman-invoice"]
        .into_iter()
        .zip(huffman)
    {
        emit(
            role,
            Some(item.layout),
            if item.role == Role::Backing {
                HEADER_BYTES * 2
            } else {
                0
            },
            2,
        )?;
    }
    for (role, item) in ["recv-event"].into_iter().zip(
        tonic::transport::server::NativeConnectionOrigin::recv_event_current_requested_layouts(),
    ) {
        emit(role, Some(item.layout), 0, input_frames)?;
    }
    for (role, item) in ["send-frame"]
        .into_iter()
        .zip(tonic::transport::server::native_raw_body_send_frame_requested_layouts())
    {
        emit(role, Some(item.layout), 0, output_frames)?;
    }
    for (role, item) in ["encoder-data", "encoder-continuation"]
        .into_iter()
        .zip(tonic::transport::server::native_raw_body_encoder_requested_layouts())
    {
        emit(
            role,
            Some(item.layout),
            0,
            if role == "encoder-data" {
                output_frames
            } else {
                output_continuations
            },
        )?;
    }
    for (role, item) in ["decoder-partial"].into_iter().zip(
        tonic::transport::server::NativeConnectionOrigin::decoder_partial_current_requested_layouts(
        ),
    ) {
        emit(role, Some(item.layout), 0, 1)?;
    }
    let state =
        tonic::transport::server::NativeConnectionOrigin::native_stream_state_requested_layouts();
    emit("stream-state", Some(state[0].layout), 0, 1)?;
    let ping =
        tonic::transport::server::NativeConnectionOrigin::native_ping_source_requested_layouts();
    for (index, role) in ["ping-wake", "ping-payload", "ping-ack-stage"]
        .into_iter()
        .enumerate()
    {
        emit(role, Some(ping[index][0].layout), [17, 8, 8][index], 1)?;
    }
    // Every exact source allocation request constructs one actual source fee
    // owner Box. Count source invoices above, independently from their values.
    let owner = CanonicalCurrentScope::charge_owner_layout();
    let header_value_requests = fields
        .checked_mul(2)
        .ok_or(NativeRetainedRequirementError::Capacity)?;
    let wire_cell_requests = input_frames
        .checked_add(output_frames)
        .and_then(|n| n.checked_add(output_frames))
        .and_then(|n| n.checked_add(output_continuations))
        .ok_or(NativeRetainedRequirementError::Capacity)?;
    let input_bytes_requests = 1usize;
    let header_map_growth_requests = 2usize;
    let huffman_temporary_requests = 2usize;
    let stream_state_requests = 1usize;
    let decoder_partial_requests = 1usize;
    let ping_requests = 3usize;
    let hyper_future_requests = 1usize;
    let unit_task_requests = 1usize;
    let blocking_task_requests = usize::from(kind == Kind::Projection);
    let owners = [
        header_value_requests,
        1, // status field name in either refusal metadata or successful trailers
        wire_cell_requests,
        wire_byte_requests,
        input_bytes_requests,
        header_map_growth_requests,
        huffman_temporary_requests,
        stream_state_requests,
        decoder_partial_requests,
        ping_requests,
        hyper_future_requests,
        unit_task_requests,
        blocking_task_requests,
    ]
    .into_iter()
    .try_fold(0usize, |sum, n| {
        sum.checked_add(n)
            .ok_or(NativeRetainedRequirementError::Capacity)
    })?;
    emit("source-charge-owner", Some(owner), 0, owners)?;
    Ok(())
}
/// Allocation-free complete named source requirements. This supplies no payer,
/// Some, native source qualification or success guarantee for the finite domain.
pub fn native_retained_compiled_requirements(
    kind: Kind,
    max_request: usize,
    max_response: usize,
) -> Result<NativeRetainedCompiledRequirements, NativeRetainedRequirementError> {
    let mut sum = Sum { live: 0, ipc: 0 };
    visit_parts(kind, max_request, max_response, |_, layout, ipc, copies| {
        sum.add(layout, ipc, copies)
    })?;
    let codec_future =
        Layout::array::<u8>(sum.live).map_err(|_| NativeRetainedRequirementError::Capacity)?;
    let entry = PayloadMemoryLedger::native_current_entry_layout();
    let producer = if kind == Kind::Projection {
        PRODUCER_CAPACITY
    } else {
        0
    };
    let live = entry
        .size()
        .checked_add(sum.live)
        .and_then(|n| n.checked_add(producer))
        .ok_or(NativeRetainedRequirementError::Capacity)?;
    let ipc = sum
        .ipc
        .checked_add(if kind == Kind::Projection {
            max_response
        } else {
            0
        })
        .ok_or(NativeRetainedRequirementError::Capacity)?;
    if ipc > live || live > 64 * 1024 * 1024 {
        return Err(NativeRetainedRequirementError::Capacity);
    }
    let (native_private_request_bytes, native_encoded_request_bytes) =
        codec::native_request_bounds(kind, max_request)
            .map_err(|_| NativeRetainedRequirementError::Bound)?;
    Ok(NativeRetainedCompiledRequirements {
        native_private_request_bytes,
        native_encoded_request_bytes,
        kind,
        entry,
        codec_future,
        codec_ipc_bytes: sum.ipc,
        producer_capacity_bytes: producer,
        delegated_live_bytes: live,
        delegated_ipc_bytes: ipc,
        header_list_bytes: HEADER_BYTES,
    })
}
/// Visit exact source shapes plus the actual original future-reserve envelope.
/// Family is the immutable operation-row family, never a peer-defined expected.
pub fn visit_native_retained_source_rows(
    family: &'static str,
    kind: Kind,
    max_request: usize,
    max_response: usize,
    mut emit: impl FnMut(SourceLayoutRow),
) -> Result<(), NativeRetainedRequirementError> {
    let quantity = native_retained_compiled_requirements(kind, max_request, max_response)?;
    let row = |role, layout: Option<Layout>, ipc, copies| SourceLayoutRow {
        family,
        role,
        requested: layout.map(|item| (item.size(), item.align())),
        ipc_bytes: ipc,
        max_simultaneous: copies,
    };
    emit(row("entry", Some(quantity.entry), 0, 1));
    visit_parts(
        kind,
        max_request,
        max_response,
        |role, layout, ipc, copies| {
            emit(row(role, layout, ipc, copies));
            Ok(())
        },
    )?;
    emit(row(
        "codec_future",
        Some(quantity.codec_future),
        quantity.codec_ipc_bytes,
        1,
    ));
    Ok(())
}
/// Actual factory: source quantities must match the independent complete table
/// before the shared operation digest can be used. Global source closure and
/// real process/caller original selection remain mandatory external guards.
pub fn native_retained_profile_from_table(
    operation: &str,
    kind: Kind,
) -> Option<NativeCurrentResourceProfile> {
    if !native_source_layouts::MISSING_SOURCE_FAMILIES.is_empty()
        || cfg!(feature = "hdfs-reader-test-barriers")
            != native_source_layouts::SOURCE_TEST_BARRIERS
    {
        return None;
    }
    let mut matching = native_source_layouts::OPERATIONS
        .iter()
        .filter(|row| row.operation == operation && row.kind == kind);
    let row = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    let requirements =
        native_retained_compiled_requirements(kind, row.max_request_bytes, row.max_response_bytes)
            .ok()?;
    if row.producer_capacity_bytes != requirements.producer_capacity_bytes {
        return None;
    }
    let mut matched = true;
    let mut count = 0usize;
    visit_native_retained_source_rows(
        row.worker_family,
        kind,
        row.max_request_bytes,
        row.max_response_bytes,
        |actual| {
            matched &= native_source_layouts::ROWS
                .iter()
                .filter(|source| source.family == actual.family && source.role == actual.role)
                .count()
                == 1
                && native_source_layouts::ROWS.contains(&actual);
            #[cfg(test)]
            if !native_source_layouts::ROWS.contains(&actual) {
                let expected = native_source_layouts::ROWS
                    .iter()
                    .find(|source| source.family == actual.family && source.role == actual.role);
                eprintln!(
                    "ACTUAL_RETAINED_SOURCE_ROW_MISMATCH actual={actual:?} expected={expected:?}"
                );
            }
            count += 1;
        },
    )
    .ok()?;
    if !matched
        || native_source_layouts::ROWS
            .iter()
            .filter(|source| source.family == row.worker_family)
            .count()
            != count
        || native_source_layouts::operation_source_digest(row).ok()? != row.source_digest
        || row.source_digest == [0; 32]
    {
        return None;
    }
    Some(NativeCurrentResourceProfile {
        codec: Some(kind),
        operation_key: row.operation,
        profile_digest: row.source_digest,
        codec_future_live_bytes: requirements.codec_future.size(),
        codec_future_ipc_bytes: requirements.codec_ipc_bytes,
        source_layouts: Some(match kind {
            Kind::Projection => projection_source,
            Kind::FetchResult => fetch_source,
        }),
        compiled_operation: Some(row),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn actual_instrumented_or_mixed_runtime_profiles_refuse_production_layouts() {
        assert!(native_source_layouts::MISSING_SOURCE_FAMILIES.is_empty());
        assert!(!native_source_layouts::OPERATIONS.is_empty());
        let actual_barriers = cfg!(feature = "hdfs-reader-test-barriers");
        let table_barriers = native_source_layouts::SOURCE_TEST_BARRIERS;
        eprintln!(
            "ACTUAL_RUNTIME_SOURCE_COHORT actual_barriers={actual_barriers} table_barriers={table_barriers}"
        );
        if actual_barriers != table_barriers {
            // A dev dependency can unify Contract's feature without selecting
            // this Runtime feature. That mixed artifact is not the compiled
            // production source and must refuse every profile, even equal sizes.
            for row in native_source_layouts::OPERATIONS {
                assert!(native_retained_profile_from_table(row.operation, row.kind).is_none());
                assert!(
                    native_retained_profile_for_operation(row.operation, &row.source_digest)
                        .is_none()
                );
            }
            eprintln!("ACTUAL_MIXED_RUNTIME_SOURCE_COHORT_REFUSED");
            return;
        }
        let observer_bytes = std::mem::size_of::<Option<fn()>>();
        let mut refused = 0;
        for row in native_source_layouts::OPERATIONS {
            assert_eq!(
                native_source_layouts::operation_source_digest(row).unwrap(),
                row.source_digest
            );
            let mut different = Vec::new();
            visit_native_retained_source_rows(
                row.worker_family,
                row.kind,
                row.max_request_bytes,
                row.max_response_bytes,
                |actual| {
                    let expected = native_source_layouts::ROWS
                        .iter()
                        .find(|source| source.family == actual.family && source.role == actual.role)
                        .unwrap();
                    if &actual != expected {
                        assert!(matches!(actual.role, "future-control" | "codec_future"));
                        let (actual_bytes, actual_align) = actual.requested.unwrap();
                        let (expected_bytes, expected_align) = expected.requested.unwrap();
                        assert_eq!(
                            actual_bytes,
                            expected_bytes + observer_bytes,
                            "only actual cfg(test) ScopeState.before_credit storage differs"
                        );
                        assert_eq!(actual_align, expected_align);
                        assert_eq!(actual.ipc_bytes, expected.ipc_bytes);
                        assert_eq!(actual.max_simultaneous, expected.max_simultaneous);
                        different.push(actual.role);
                    }
                },
            )
            .unwrap();
            different.sort_unstable();
            assert_eq!(different, ["codec_future", "future-control"]);
            assert!(native_retained_profile_from_table(row.operation, row.kind).is_none());
            assert!(
                native_retained_profile_for_operation(row.operation, &row.source_digest).is_none()
            );
            let mut foreign = row.source_digest;
            foreign[0] ^= 1;
            assert!(native_retained_profile_for_operation(row.operation, &foreign).is_none());
            refused += 1;
        }
        assert_eq!(refused, 14);
        eprintln!("ACTUAL_INSTRUMENTED_RUNTIME_SOURCE_PROFILES_REFUSED={refused}");
    }

    #[test]
    fn actual_wire_sources_price_independent_backings_and_h2_frames_not_application_chunks() {
        // Walk the actual NativeOutput chunk boundary independently: payload
        // is 256KiB minus protocol envelope, so 2MiB needs NINE messages.
        let mut remaining = 2usize * 1024 * 1024;
        let mut actual_frames = 0usize;
        let mut actual_messages = 0usize;
        while remaining != 0 {
            let length =
                remaining.min(prisena_format_plugin_contract::grpc::BULK_CHUNK_PAYLOAD_BYTES);
            actual_frames += (length + codec::ENVELOPE_IPC_CAPACITY).div_ceil(16384);
            actual_messages += 1;
            remaining -= length;
        }
        assert_eq!(actual_messages, 9);
        assert_eq!(actual_frames, 137);
        let mut seen = 0usize;
        visit_native_retained_source_rows(
            "test/source",
            Kind::Projection,
            1024 * 1024,
            2 * 1024 * 1024,
            |row| {
                let expected = match row.role {
                    "wire-read-bytes" => Some((16393, 3)),
                    "wire-partial-bytes" => Some((114688, 2)),
                    "wire-write-data-bytes" => Some((1032, 2)),
                    "wire-write-header-bytes" => Some((65577, 2)),
                    "wire-encoding-hpack-bytes" => Some((65568, 1)),
                    "encoder-data" | "send-frame" => {
                        assert_eq!(row.max_simultaneous, actual_frames);
                        seen += 1;
                        None
                    }
                    _ => None,
                };
                if let Some((capacity, copies)) = expected {
                    assert_eq!(row.requested, Some((capacity, 1)));
                    assert_eq!(row.ipc_bytes, capacity);
                    assert_eq!(row.max_simultaneous, copies);
                    seen += 1;
                }
            },
        )
        .unwrap();
        assert_eq!(seen, 7);
    }
    #[test]
    fn actual_compiled_retained_shapes_preserve_complete_domain_formula_and_no_missing_source_profile()
     {
        for kind in [Kind::Projection, Kind::FetchResult] {
            let full =
                native_retained_compiled_requirements(kind, 64 * 1024, 2 * 1024 * 1024).unwrap();
            assert_eq!(
                full.delegated_live_bytes,
                full.entry.size() + full.codec_future.size() + full.producer_capacity_bytes
            );
            assert_eq!(
                full.delegated_ipc_bytes,
                full.codec_ipc_bytes
                    + if kind == Kind::Projection {
                        2 * 1024 * 1024
                    } else {
                        0
                    }
            );
            assert_eq!(
                full.producer_capacity_bytes,
                if kind == Kind::Projection {
                    8 * 1024 * 1024
                } else {
                    0
                }
            );
            assert!(full.delegated_live_bytes <= 64 * 1024 * 1024);
            assert!(full.delegated_ipc_bytes <= full.delegated_live_bytes);
            let mut roles = Vec::new();
            visit_native_retained_source_rows(
                "financial-actual-source",
                kind,
                64 * 1024,
                2 * 1024 * 1024,
                |row| {
                    assert!(roles.iter().all(|previous| *previous != row.role));
                    roles.push(row.role);
                    if let Some((size, align)) = row.requested {
                        assert!(align.is_power_of_two());
                        assert!(row.ipc_bytes <= size);
                    } else {
                        assert_eq!(row.ipc_bytes, 0);
                    }
                },
            )
            .unwrap();
            assert!(
                roles.contains(&"entry")
                    && roles.contains(&"codec_future")
                    && roles.contains(&"hyper-stream-future")
                    && roles.contains(&"source-charge-owner")
            );
        }
        assert!(
            native_retained_profile_from_table("foreign-operation", Kind::Projection).is_none()
        );
    }
    #[test]
    fn actual_http_and_bytes_constructor_families_require_correct_source_and_explicit_ipc_before_owned()
     {
        let headers =
            http::HeaderMap::<http::HeaderValue>::native_capacity_requested_layouts(2, 0).unwrap();
        assert!(projection_source(
            None,
            AllocationRequest {
                actual: &headers,
                ipc: IpcCharge::Control
            }
        ));
        let wrong = [IpcSubshare {
            layout_index: 0,
            bytes: 1,
        }];
        assert!(!projection_source(
            None,
            AllocationRequest {
                actual: &headers,
                ipc: IpcCharge::Subshares(&wrong)
            }
        ));
        let bytes = bytes::BytesMut::native_capacity_requested_layouts(64).unwrap();
        let right = [IpcSubshare {
            layout_index: 0,
            bytes: 64,
        }];
        assert!(projection_source(
            None,
            AllocationRequest {
                actual: &bytes,
                ipc: IpcCharge::Subshares(&right)
            }
        ));
        assert!(!projection_source(
            None,
            AllocationRequest {
                actual: &bytes,
                ipc: IpcCharge::Control
            }
        ));
        let partial=tonic::transport::server::NativeConnectionOrigin::decoder_partial_current_requested_layouts();
        assert!(projection_source(
            Some(Op::H2DecoderPartial),
            AllocationRequest {
                actual: &partial,
                ipc: IpcCharge::Control
            }
        ));
        assert!(!projection_source(
            None,
            AllocationRequest {
                actual: &partial,
                ipc: IpcCharge::Control
            }
        ));
        let over = bytes::BytesMut::native_capacity_requested_layouts(
            prisena_format_plugin_contract::grpc::BULK_ENCODED_MESSAGE_BYTES + 5,
        )
        .unwrap();
        let shares = [IpcSubshare {
            layout_index: 0,
            bytes: prisena_format_plugin_contract::grpc::BULK_ENCODED_MESSAGE_BYTES + 5,
        }];
        assert!(
            projection_source(
                None,
                AllocationRequest {
                    actual: &over,
                    ipc: IpcCharge::Subshares(&shares)
                }
            ),
            "legitimate bulk source is classified before finite original capacity refuses"
        );
        let callback = crate::grpc::native_retained_source_layouts().projection_callback;
        let layouts = [
            callback.cell,
            callback.invoice,
            callback.closure_box.unwrap_or(callback.invoice),
        ];
        let count = if callback.closure_box.is_some() { 3 } else { 2 };
        assert!(projection_source(
            None,
            AllocationRequest {
                actual: &layouts[..count],
                ipc: IpcCharge::Control
            }
        ));
        assert!(
            !fetch_source(
                None,
                AllocationRequest {
                    actual: &layouts[..count],
                    ipc: IpcCharge::Control
                }
            ),
            "a Fetch current never buys an adapter callback role"
        );
    }
}

/// Startup-frozen resolver for the actual operation and independent profile
/// digest. One operation can have two legitimate source kinds; an unknown or
/// ambiguous selector never selects either.
/// Real source/caller/native closure still gates the inner table factory.
pub fn native_retained_profile_for_operation(
    operation: &str,
    profile_digest: &[u8; 32],
) -> Option<NativeCurrentResourceProfile> {
    let row = selected_operation_row(native_source_layouts::OPERATIONS, operation, profile_digest)?;
    native_retained_profile_from_table(operation, row.kind)
}
fn selected_operation_row<'a>(
    rows: &'a [native_source_layouts::SourceOperationRow],
    operation: &str,
    digest: &[u8; 32],
) -> Option<&'a native_source_layouts::SourceOperationRow> {
    let mut selected = rows
        .iter()
        .filter(|row| row.operation == operation && &row.source_digest == digest);
    let row = selected.next()?;
    if selected.next().is_some() {
        return None;
    }
    Some(row)
}
#[cfg(test)]
mod profile_selector_tests {
    use super::*;
    #[test]
    fn actual_operation_digest_selector_preserves_both_kinds_without_granting_profile() {
        // Source-neutral row selection only. Complete production factory still
        // requires actual layouts, joint digest, source closure and originals.
        let projection = native_source_layouts::SourceOperationRow {
            operation: "same.operation",
            kind: Kind::Projection,
            max_request_bytes: 1,
            max_response_bytes: 1,
            producer_capacity_bytes: PRODUCER_CAPACITY,
            host_family: "test/host",
            worker_family: "test/worker",
            source_digest: [1; 32],
        };
        let fetch = native_source_layouts::SourceOperationRow {
            kind: Kind::FetchResult,
            producer_capacity_bytes: 0,
            source_digest: [2; 32],
            ..projection
        };
        let rows = [projection, fetch];
        assert_eq!(
            selected_operation_row(&rows, "same.operation", &[1; 32])
                .unwrap()
                .kind,
            Kind::Projection
        );
        assert_eq!(
            selected_operation_row(&rows, "same.operation", &[2; 32])
                .unwrap()
                .kind,
            Kind::FetchResult
        );
        assert!(selected_operation_row(&rows, "same.operation", &[3; 32]).is_none());
        assert!(selected_operation_row(&rows, "foreign.operation", &[1; 32]).is_none());
        let duplicate = [projection, projection, fetch];
        assert!(selected_operation_row(&duplicate, "same.operation", &[1; 32]).is_none());
    }
}
