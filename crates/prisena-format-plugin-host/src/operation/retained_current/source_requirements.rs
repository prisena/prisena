//! Exact selected Host source quantities. Neither this census nor an equal
//! table grants a source, payer, constructor window or native qualification.
use super::*;
use bytes::BytesMut;
use prisena_format_plugin_contract::{
    OperationClassV1, OperationDeclarationV1, retained_current::NativeRetainedOperationKind,
};
use std::marker::PhantomData;
use tonic::codegen::http;
/// One source role's actual requested layout, independent serialized-byte
/// subdimension and simultaneous source overlap. No field is currency.
#[derive(Clone, Copy, Debug)]
pub struct NativeRetainedHostSourceRow {
    pub role: &'static str,
    pub requested: Layout,
    pub ipc_bytes: usize,
    pub max_simultaneous: usize,
}
/// The concrete original caller F selects its actual owning types. A dummy F
/// or equal quantity does not qualify that caller; the real Core exporter and
/// complete source selection must independently bind the same actual type.
pub struct NativeRetainedHostRequirements<F: NativeRetainedCurrentFunding>(PhantomData<fn() -> F>);
impl<F: NativeRetainedCurrentFunding> NativeRetainedHostRequirements<F> {
    /// Visit exact quantities using a frozen actual operation declaration.
    /// No heap manifest or profile/Some/positive binding is constructed here.
    pub fn visit_requested_layouts(
        kind: NativeRetainedOperationKind,
        declaration: &OperationDeclarationV1,
        visitor: impl FnMut(NativeRetainedHostSourceRow),
    ) -> Result<()> {
        if kind == NativeRetainedOperationKind::Projection
            && declaration.class != OperationClassV1::RetainedProjection
        {
            return Err(E::InvalidRequest);
        }
        Self::visit_from_source_bounds(
            kind,
            declaration.max_request_bytes as usize,
            declaration.max_response_bytes as usize,
            visitor,
        )
    }
    pub(super) fn visit_from_source_bounds(
        kind: NativeRetainedOperationKind,
        max_request: usize,
        max_response: usize,
        mut visitor: impl FnMut(NativeRetainedHostSourceRow),
    ) -> Result<()> {
        use prisena_format_plugin_contract::grpc::{
            BULK_ENCODED_MESSAGE_BYTES, CONTROL_ENCODED_MESSAGE_BYTES,
            MAX_INLINE_PRIVATE_REQUEST_BYTES, MAX_TRANSFER_OBJECT_BYTES,
        };
        if max_response == 0 || max_response as u64 > MAX_TRANSFER_OBJECT_BYTES {
            return Err(E::InvalidRequest);
        }
        let mut row = |role, requested: Layout, ipc_bytes, max_simultaneous| {
            visitor(NativeRetainedHostSourceRow {
                role,
                requested,
                ipc_bytes,
                max_simultaneous,
            });
        };
        row("state_arc", arc_layout::<State>()?, FRAME_BYTES, 1);
        row("local_debt_arc", arc_layout::<LocalDebt<F::Loan>>()?, 0, 1);
        row("pending_node", Layout::new::<Node<F::Loan>>(), 0, 1);
        row("backing", Layout::new::<Backing<F::Loan>>(), 0, 1);
        // Actual fixed callsites: projection includes its four String/private
        // byte owners and request working; Fetch creates no reference clones.
        row(
            "fee_node",
            Layout::new::<Fee<F::Loan>>(),
            0,
            if kind == NativeRetainedOperationKind::Projection {
                15
            } else {
                9
            },
        );
        row("stream_owner", Layout::new::<StreamOwner<F::Loan>>(), 0, 1);
        row("wake_owner", Layout::new::<WakeOwner<F::Loan>>(), 0, 1);
        row(
            "prepared",
            Layout::new::<PreparedNativeRetainedCurrent<'static, F>>(),
            0,
            1,
        );
        row(
            "send_outcome",
            Layout::new::<
                std::result::Result<
                    NativeRetainedCurrentResponse<F>,
                    NativeRetainedCurrentFailure<F>,
                >,
            >(),
            0,
            1,
        );
        row("inline_transfer", Layout::new::<InlineTransfer>(), 0, 1);
        row(
            "decoder",
            Layout::new::<super::super::native_encoded_chunk::CurrentDecoder>(),
            0,
            1,
        );
        let (stream, ipc) = tonic::client::NativeEncodedStreaming::<
            super::super::native_encoded_chunk::CurrentDecoder,
        >::requested_working_layout();
        row("native_stream", stream, ipc, 1);
        row(
            "empty_status",
            tonic::Status::native_empty_status_requested_layout(),
            0,
            1,
        );
        row(
            "transfer_validator",
            super::super::native_transfer_chunk::NativeTransferValidator::requested_working_layout(
            ),
            0,
            1,
        );
        row(
            "validation_work",
            if kind == NativeRetainedOperationKind::Projection {
                super::super::native_transfer_chunk::projection_validation_working_layout()?
            } else {
                super::super::native_transfer_chunk::validation_working_layout()
            },
            0,
            1,
        );
        row(
            "chunk_owned_max",
            super::super::native_transfer_chunk::maximum_source_requested_layout::<F::Loan>()?,
            0,
            1,
        );
        row(
            "request_encoded_max",
            Layout::array::<u8>(CONTROL_ENCODED_MESSAGE_BYTES).map_err(|_| E::CapacityExceeded)?,
            CONTROL_ENCODED_MESSAGE_BYTES,
            1,
        );
        row(
            "response_output_max",
            Layout::array::<u8>(max_response).map_err(|_| E::CapacityExceeded)?,
            max_response,
            1,
        );
        if kind == NativeRetainedOperationKind::Projection {
            row(
                "request_work",
                Layout::new::<prisena_format_plugin_contract::grpc_wire::ProjectRetainedRequest>(),
                0,
                1,
            );
            row(
                "request_epoch",
                Layout::array::<u8>(128).map_err(|_| E::CapacityExceeded)?,
                0,
                1,
            );
            row(
                "request_session",
                Layout::array::<u8>(128).map_err(|_| E::CapacityExceeded)?,
                0,
                1,
            );
            row(
                "request_operation",
                Layout::array::<u8>(128).map_err(|_| E::CapacityExceeded)?,
                0,
                1,
            );
            row(
                "request_transfer",
                Layout::array::<u8>(96).map_err(|_| E::CapacityExceeded)?,
                0,
                1,
            );
            let private = (max_request).min(MAX_INLINE_PRIVATE_REQUEST_BYTES);
            row(
                "request_private",
                Layout::array::<u8>(private).map_err(|_| E::CapacityExceeded)?,
                private,
                1,
            );
        }
        let [state, slot] =
            tonic::transport::channel::NativeCurrentStreamRequest::requested_layouts()
                .map_err(|_| E::CapacityExceeded)?;
        row("stream_request_state", state, 0, 1);
        row("stream_request_slot", slot, 0, 1);
        row(
            "wake_value",
            tonic::transport::channel::NativeBootstrapWake::requested_layout(),
            17,
            1,
        );
        row(
            "wake_prepared",
            tonic::transport::channel::NativePreparedBootstrapWake::requested_working_layout(),
            0,
            1,
        );
        let [wake_cell, _, _] =
            tonic::transport::channel::NativeConnectionOrigin::native_ping_source_requested_layouts(
            );
        row("wake_cell", wake_cell[0].layout, 17, 1);
        let selector =
            prisena_format_plugin_contract::native_ping_selector::Selector::work_requested_layouts(
                prisena_format_plugin_contract::native_ping_selector::Purpose::BulkCurrent,
            );
        for ((layout, ipc), name) in selector.into_iter().zip([
            "selector_decoded",
            "selector_digest_state",
            "selector_digest_output",
            "selector_bytes",
            "selector_value",
            "selector_result",
        ]) {
            row(name, layout, ipc, 1);
        }
        row(
            "selector_scope",
            Layout::new::<bytes::native_funding::ScopeRef>(),
            0,
            1,
        );
        // Exact request HeaderMap and dynamic timeout name/value backings.
        // Response/trailer maps remain their independently priced H2 source
        // constructors; no HeaderMap inline size stands in for its buckets.
        let headers = http::HeaderMap::<http::HeaderValue>::native_capacity_requested_layouts(3, 0)
            .map_err(|_| E::CapacityExceeded)?;
        for (item, name) in headers.into_iter().zip([
            "request_map_entries",
            "request_map_indices",
            "request_map_extras",
            "request_map_invoice",
        ]) {
            row(name, item.layout, 0, 1);
        }
        for (capacity, names) in [
            (9, ["timeout_backing", "timeout_shared", "timeout_invoice"]),
            (
                12,
                [
                    "timeout_name_backing",
                    "timeout_name_shared",
                    "timeout_name_invoice",
                ],
            ),
        ] {
            for (item, name) in BytesMut::native_capacity_requested_layouts(capacity)
                .map_err(|_| E::CapacityExceeded)?
                .into_iter()
                .zip(names)
            {
                row(
                    name,
                    item.layout,
                    if item.role == bytes::native_funding::Role::Backing {
                        capacity
                    } else {
                        0
                    },
                    1,
                );
            }
        }
        let message = BytesMut::native_capacity_requested_layouts(BULK_ENCODED_MESSAGE_BYTES)
            .map_err(|_| E::CapacityExceeded)?;
        for (item, name) in
            message
                .into_iter()
                .zip(["message_backing", "message_shared", "message_invoice"])
        {
            row(
                name,
                item.layout,
                if item.role == bytes::native_funding::Role::Backing {
                    BULK_ENCODED_MESSAGE_BYTES
                } else {
                    0
                },
                2,
            );
        }
        let unary = BytesMut::native_capacity_requested_layouts(
            CONTROL_ENCODED_MESSAGE_BYTES
                .checked_add(5)
                .ok_or(E::CapacityExceeded)?,
        )
        .map_err(|_| E::CapacityExceeded)?;
        for (item, name) in
            unary
                .into_iter()
                .zip(["unary_backing", "unary_shared", "unary_invoice"])
        {
            row(
                name,
                item.layout,
                if item.role == bytes::native_funding::Role::Backing {
                    CONTROL_ENCODED_MESSAGE_BYTES + 5
                } else {
                    0
                },
                1,
            );
        }
        for (layout, name) in native_runtime::native_retained_runtime_working_layouts()
            .into_iter()
            .zip([
                "reserve_future_work",
                "reserve_capture_work",
                "exchange_future_work",
                "exchange_capture_work",
                "read_future_work",
                "read_capture_work",
            ])
        {
            row(name, layout, 0, 1);
        }
        let parker = tokio::native_current_funding::native_parker_requested_layouts()
            .map_err(|_| E::CapacityExceeded)?;
        for (layout, name) in
            parker
                .into_iter()
                .zip(["parker_arc", "parker_mutex", "parker_condvar"])
        {
            row(name, layout.layout, 0, 3);
        }
        for ((family, len), name) in
            native_runtime::native_retained_parker_source_requested_layouts()?
                .into_iter()
                .zip([
                    "reserve_future_box",
                    "exchange_future_box",
                    "read_future_box",
                ])
        {
            if len == 4 {
                row(name, family[3].layout, 0, 1);
            }
        }

        // Exact same private constructor families admitted by the actual Core
        // current source. Quantities only: every actual request still obtains
        // its own original loan before construction and may refuse earlier.
        // The single existing bulk physical SEND/RECV arrays admit only 4/8
        // source slots. Their grow-to-16 invoice refuses before array/Cell
        // allocation; a pending Cell is made only after ensure_slot succeeds.
        fn source_parts(
            row: &mut impl FnMut(&'static str, Layout, usize, usize),
            names: &[&'static str],
            actual: &[bytes::native_funding::RequestedLayout],
            simultaneous: usize,
        ) {
            assert_eq!(names.len(), actual.len(), "fixed native source recipe");
            for (name, part) in names.iter().copied().zip(actual) {
                row(name, part.layout, 0, simultaneous);
            }
        }
        source_parts(
            &mut row,
            &[
                "host-command-future-0",
                "host-command-future-1",
                "host-command-future-2",
            ],
            &WorkerConnection::known_host_current_command_future_requested_layouts(),
            1,
        );
        source_parts(
            &mut row,
            &[
                "host-reserve-future-0",
                "host-reserve-future-1",
                "host-reserve-future-2",
            ],
            &WorkerConnection::known_host_current_reserve_future_requested_layouts(),
            1,
        );
        source_parts(
            &mut row,
            &["host-channel-dispatch"],
            &WorkerConnection::known_host_current_dispatch_requested_layouts(),
            1,
        );
        source_parts(
            &mut row,
            &["host-command-reply"],
            &WorkerConnection::known_host_current_command_reply_requested_layouts()?,
            1,
        );
        source_parts(
            &mut row,
            &["host-hyper-dispatch"],
            &WorkerConnection::known_host_current_hyper_dispatch_requested_layouts(),
            1,
        );
        let reply = WorkerConnection::known_host_current_hyper_reply_requested_layouts()?;
        source_parts(&mut row, &["host-hyper-reply-0"], &reply[0], 1);
        source_parts(&mut row, &["host-hyper-reply-1"], &reply[1], 1);
        source_parts(
            &mut row,
            &["h2-stream-state"],
            &WorkerConnection::known_current_stream_state_requested_layouts(),
            1,
        );
        source_parts(
            &mut row,
            &["h2-receive-event-cell"],
            &WorkerConnection::known_current_recv_event_requested_layouts(),
            8,
        );
        source_parts(
            &mut row,
            &["h2-send-frame-cell"],
            &WorkerConnection::known_current_send_frame_requested_layouts(),
            8,
        );
        source_parts(
            &mut row,
            &["h2-encoder-data", "h2-encoder-continuation"],
            &WorkerConnection::known_current_encoder_requested_layouts(),
            1,
        );
        source_parts(
            &mut row,
            &["h2-decoder-partial"],
            &WorkerConnection::known_current_decoder_partial_requested_layouts(),
            1,
        );
        let ping = WorkerConnection::known_host_current_ping_requested_layouts();
        // The actual WakeCell17 is already the source's wake_cell row above.
        row("ping-payload", ping[1][0].layout, 8, 1);
        row("ping-ack-stage", ping[2][0].layout, 8, 1);

        // The concrete Core caller's real output encoder is independently
        // measured with the same selected declaration bound. No F value,
        // current or callback supplied by a request participates here.
        F::visit_native_future_source_layouts(kind, max_response, |part| {
            row(
                part.role,
                part.requested,
                part.ipc_bytes,
                part.max_simultaneous,
            );
        })?;
        Ok(())
    }
}
