//! Read-only actual compiled source matching. A binding is not original money
//! or permission: only Core's complete qualification may select it into the
//! genuine source keeper, and the same actual epoch Registry installs it.
use super::*;
use prisena_format_plugin_contract::{
    OperationClassV1, OperationDeclarationV1, native_source_layouts as table,
    retained_current::NativeRetainedOperationKind as Operation,
};
/// Immutable selected compiled cohort. No public field/amount constructor,
/// scope, account, Job/connection alias or lazy allocation is held here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeRetainedSourceBinding {
    source_data_sha256: [u8; 32],
}
fn family(kind: Operation) -> CurrentOperation {
    match kind {
        Operation::Projection => CurrentOperation::Projection,
        Operation::FetchResult => CurrentOperation::FetchResult,
    }
}
impl NativeRetainedSourceBinding {
    fn check(&self) -> Result<()> {
        table::check_target().map_err(|_| E::FailedPrecondition)?;
        if self.source_data_sha256 != table::SOURCE_DATA_SHA256
            || self.source_data_sha256 == [0; 32]
            || !table::MISSING_SOURCE_FAMILIES.is_empty()
            || table::OPERATIONS.is_empty()
        {
            return Err(E::FailedPrecondition);
        }
        Ok(())
    }
    pub(in crate::operation) fn matches_connection(
        &self,
        connection: &WorkerConnection,
    ) -> Result<()> {
        self.check()?;
        if !connection.is_live() || connection.process_epoch().is_none() {
            return Err(E::WorkerLost);
        }
        for selected in table::OPERATIONS {
            let declaration = connection
                .inner
                .declarations
                .get(selected.operation)
                .ok_or(E::PermissionDenied)?;
            if declaration.max_request_bytes as usize != selected.max_request_bytes
                || declaration.max_response_bytes as usize != selected.max_response_bytes
                || (selected.kind == Operation::Projection
                    && declaration.class != OperationClassV1::RetainedProjection)
            {
                return Err(E::PermissionDenied);
            }
        }
        Ok(())
    }
    pub(in crate::operation) fn profile(
        &self,
        kind: Operation,
        operation: &str,
        declaration: &OperationDeclarationV1,
    ) -> Option<NativeRetainedCurrentProfile> {
        self.check().ok()?;
        let selected = table::OPERATIONS
            .iter()
            .find(|row| row.kind == kind && row.operation == operation)?;
        if selected.source_digest == [0; 32]
            || selected.max_request_bytes != declaration.max_request_bytes as usize
            || selected.max_response_bytes != declaration.max_response_bytes as usize
            || (kind == Operation::Projection
                && declaration.class != OperationClassV1::RetainedProjection)
        {
            return None;
        }
        if table::operation_source_digest(selected).ok()? != selected.source_digest {
            return None;
        }
        let (bytes, ipc) = delegation(selected).ok()?;
        if bytes > 128 * 1024 * 1024 || ipc > 64 * 1024 * 1024 {
            return None;
        }

        Some(NativeRetainedCurrentProfile {
            operation: family(kind),
            digest: selected.source_digest,
            delegated_live_bytes: bytes,
            delegated_ipc_bytes: ipc,
            maximum_response_bytes: selected.max_response_bytes,
        })
    }
    /// Source-derived finite Host future envelope, not a physical aggregate
    /// object, original money or a peer price. Already direct-paid Host owners
    /// are deliberately excluded. The last count describes actual scope-charge
    /// constructor groups whose concrete Core invoice shell stays independent.
    pub fn host_future_source_capacity(
        &self,
        kind: Operation,
        operation: &str,
    ) -> Result<(Layout, usize, usize)> {
        self.check()?;
        let selected = table::OPERATIONS
            .iter()
            .find(|row| row.kind == kind && row.operation == operation)
            .ok_or(E::PermissionDenied)?;
        if table::operation_source_digest(selected).map_err(|_| E::PermissionDenied)?
            != selected.source_digest
        {
            return Err(E::PermissionDenied);
        }
        let mut bytes = 0usize;
        let mut ipc = 0usize;
        let mut alignment = 1usize;
        let mut charges = 0usize;
        let mut actual_caller_output = false;
        for row in table::ROWS
            .iter()
            .filter(|row| row.family == selected.host_family)
        {
            let (future, charge_group) = future_role(row.role).ok_or(E::FailedPrecondition)?;
            actual_caller_output |= row.role == "caller-output-future" && row.max_simultaneous == 1;
            if !future {
                continue;
            }
            let requested = future_source_row_layout(row)?;
            let (size, align) = (requested.size(), requested.align());
            bytes = bytes
                .checked_add(
                    size.checked_mul(row.max_simultaneous)
                        .ok_or(E::CapacityExceeded)?,
                )
                .ok_or(E::CapacityExceeded)?;
            ipc = ipc
                .checked_add(
                    row.ipc_bytes
                        .checked_mul(row.max_simultaneous)
                        .ok_or(E::CapacityExceeded)?,
                )
                .ok_or(E::CapacityExceeded)?;
            alignment = alignment.max(align);
            if charge_group {
                charges = charges
                    .checked_add(row.max_simultaneous)
                    .ok_or(E::CapacityExceeded)?;
            }
        }
        if bytes == 0 || charges == 0 || ipc > bytes || !actual_caller_output {
            return Err(E::FailedPrecondition);
        }
        Ok((
            Layout::from_size_align(bytes, alignment).map_err(|_| E::CapacityExceeded)?,
            ipc,
            charges,
        ))
    }
}
/// Validate the same independently matched future row. A zero-capacity
/// HeaderMap Extra array has no allocation but remains part of the complete
/// private four-part source recipe; it is not a zero-priced live owner.
fn future_source_row_layout(row: &table::SourceLayoutRow) -> Result<Layout> {
    let (size, align) = row.requested.ok_or(E::FailedPrecondition)?;
    let layout = Layout::from_size_align(size, align).map_err(|_| E::CapacityExceeded)?;
    let empty_map_extras = if row.role == "request_map_extras" {
        let source = tonic::codegen::http::HeaderMap::<tonic::codegen::http::HeaderValue>::native_capacity_requested_layouts(3, 0)
            .map_err(|_| E::FailedPrecondition)?;
        layout == source[2].layout && size == 0 && row.ipc_bytes == 0 && row.max_simultaneous == 1
    } else {
        false
    };
    if (size == 0 && !empty_map_extras) || row.max_simultaneous == 0 || row.ipc_bytes > size {
        return Err(E::FailedPrecondition);
    }
    Ok(layout)
}
/// Same actual future call sites: Scope source constructors and the validator/
/// checked chunk reserve_future_host calls. Current direct Fees/state/output/
/// request/selector/native-stream storage is not another future invoice.
fn future_role(role: &str) -> Option<(bool, bool)> {
    let charge_group = matches!(
        role,
        "wake_cell"
            | "request_map_entries"
            | "timeout_backing"
            | "timeout_name_backing"
            | "message_backing"
            | "unary_backing"
            | "parker_arc"
            | "host-command-future-0"
            | "host-reserve-future-0"
            | "host-channel-dispatch"
            | "host-command-reply"
            | "host-hyper-dispatch"
            | "host-hyper-reply-0"
            | "host-hyper-reply-1"
            | "h2-stream-state"
            | "h2-receive-event-cell"
            | "h2-send-frame-cell"
            | "h2-encoder-data"
            | "h2-encoder-continuation"
            | "h2-decoder-partial"
            | "ping-payload"
            | "ping-ack-stage"
    );
    let future = charge_group
        || matches!(
            role,
            "caller-output-future"
                | "transfer_validator"
                | "validation_work"
                | "chunk_owned_max"
                | "request_map_indices"
                | "request_map_extras"
                | "request_map_invoice"
                | "timeout_shared"
                | "timeout_invoice"
                | "timeout_name_shared"
                | "timeout_name_invoice"
                | "message_shared"
                | "message_invoice"
                | "unary_shared"
                | "unary_invoice"
                | "parker_mutex"
                | "parker_condvar"
                | "reserve_future_box"
                | "exchange_future_box"
                | "read_future_box"
                | "host-command-future-1"
                | "host-command-future-2"
                | "host-reserve-future-1"
                | "host-reserve-future-2"
        );
    if future {
        Some((true, charge_group))
    } else if matches!(
        role,
        "backing"
            | "decoder"
            | "empty_status"
            | "exchange_capture_work"
            | "exchange_future_work"
            | "fee_node"
            | "inline_transfer"
            | "local_debt_arc"
            | "native_stream"
            | "pending_node"
            | "prepared"
            | "read_capture_work"
            | "read_future_work"
            | "request_encoded_max"
            | "request_epoch"
            | "request_operation"
            | "request_private"
            | "request_session"
            | "request_transfer"
            | "request_work"
            | "reserve_capture_work"
            | "reserve_future_work"
            | "response_output_max"
            | "selector_bytes"
            | "selector_decoded"
            | "selector_digest_output"
            | "selector_digest_state"
            | "selector_result"
            | "selector_scope"
            | "selector_value"
            | "send_outcome"
            | "state_arc"
            | "stream_owner"
            | "stream_request_slot"
            | "stream_request_state"
            | "wake_owner"
            | "wake_prepared"
            | "wake_value"
    ) {
        Some((false, false))
    } else {
        // New or foreign source rows cannot silently become a direct owner or
        // escape the future envelope; the source schema must be updated first.
        None
    }
}
/// Inspect only real compiled tables and this concrete actual caller type.
/// There is no peer quantity argument, positive qualifier or payer constructor.
/// A complete Core source selection must independently own this result before
/// its genuine keeper can supply it to an actual native metadata Preparation.
pub fn compiled_native_retained_source_plan<F: NativeRetainedCurrentFunding>()
-> Result<NativeRetainedSourceBinding> {
    let binding = NativeRetainedSourceBinding {
        source_data_sha256: table::SOURCE_DATA_SHA256,
    };
    binding.check()?;
    for (index, operation) in table::OPERATIONS.iter().enumerate() {
        if operation.operation.is_empty()
            || operation.source_digest == [0; 32]
            || table::OPERATIONS[..index]
                .iter()
                .any(|old| old.kind == operation.kind && old.operation == operation.operation)
        {
            return Err(E::PermissionDenied);
        }
        let mut valid = true;
        let mut count = 0usize;
        NativeRetainedHostRequirements::<F>::visit_from_source_bounds(
            operation.kind,
            operation.max_request_bytes,
            operation.max_response_bytes,
            |actual| {
                count += 1;
                match table::ROWS
                    .iter()
                    .find(|row| row.family == operation.host_family && row.role == actual.role)
                {
                    Some(row)
                        if row.requested
                            == Some((actual.requested.size(), actual.requested.align()))
                            && row.ipc_bytes == actual.ipc_bytes
                            && row.max_simultaneous == actual.max_simultaneous => {}
                    _ => valid = false,
                }
            },
        )?;
        if !valid
            || table::ROWS
                .iter()
                .filter(|row| row.family == operation.host_family)
                .count()
                != count
        {
            return Err(E::PermissionDenied);
        }
        if table::operation_source_digest(operation).map_err(|_| E::PermissionDenied)?
            != operation.source_digest
        {
            return Err(E::PermissionDenied);
        }
        let _ = delegation(operation)?;
    }
    Ok(binding)
}

fn delegation(selected: &table::SourceOperationRow) -> Result<(usize, usize)> {
    let find = |role| {
        table::ROWS
            .iter()
            .find(|row| row.family == selected.worker_family && row.role == role)
            .ok_or(E::FailedPrecondition)
    };
    let entry = find("entry")?;
    let codec = find("codec_future")?;
    let (entry_bytes, entry_align) = entry.requested.ok_or(E::FailedPrecondition)?;
    let (codec_bytes, codec_align) = codec.requested.ok_or(E::FailedPrecondition)?;
    Layout::from_size_align(entry_bytes, entry_align).map_err(|_| E::CapacityExceeded)?;
    Layout::from_size_align(codec_bytes, codec_align).map_err(|_| E::CapacityExceeded)?;
    if entry_bytes == 0
        || codec_bytes == 0
        || entry.max_simultaneous != 1
        || codec.max_simultaneous != 1
        || entry.ipc_bytes != 0
        || codec.ipc_bytes == 0
        || codec.ipc_bytes > codec_bytes
    {
        return Err(E::FailedPrecondition);
    }
    let (producer, encoded_ipc) = match selected.kind {
        Operation::Projection => {
            if selected.producer_capacity_bytes == 0
                || selected.producer_capacity_bytes > 8 * 1024 * 1024
            {
                return Err(E::FailedPrecondition);
            }
            (
                selected.producer_capacity_bytes,
                selected.max_response_bytes,
            )
        }
        Operation::FetchResult => {
            if selected.producer_capacity_bytes != 0 {
                return Err(E::FailedPrecondition);
            }
            (0, 0)
        }
    };
    let live = entry_bytes
        .checked_add(codec_bytes)
        .and_then(|n| n.checked_add(producer))
        .ok_or(E::CapacityExceeded)?;
    let ipc = codec
        .ipc_bytes
        .checked_add(encoded_ipc)
        .ok_or(E::CapacityExceeded)?;
    if ipc > live {
        return Err(E::CapacityExceeded);
    }
    Ok((live, ipc))
}

#[cfg(test)]
mod future_source_schema_tests {
    use super::*;
    #[test]
    fn actual_empty_header_map_extra_array_is_not_a_live_zero_sized_future_owner() {
        let source = tonic::codegen::http::HeaderMap::<tonic::codegen::http::HeaderValue>::native_capacity_requested_layouts(3, 0)
            .expect("actual fixed native request map");
        let extras = source[2].layout;
        assert_eq!(extras.size(), 0);
        let actual = table::SourceLayoutRow {
            family: "financial-source-row-fixture",
            role: "request_map_extras",
            requested: Some((extras.size(), extras.align())),
            ipc_bytes: 0,
            max_simultaneous: 1,
        };
        assert_eq!(future_source_row_layout(&actual), Ok(extras));
        for align in [1, 3] {
            assert!(
                future_source_row_layout(&table::SourceLayoutRow {
                    requested: Some((0, align)),
                    ..actual
                })
                .is_err()
            );
        }
        for role in [
            "request_map_entries",
            "caller-output-future",
            "host-command-future-0",
            "foreign",
        ] {
            assert!(future_source_row_layout(&table::SourceLayoutRow { role, ..actual }).is_err());
        }
        assert!(
            future_source_row_layout(&table::SourceLayoutRow {
                ipc_bytes: 1,
                ..actual
            })
            .is_err()
        );
        assert!(
            future_source_row_layout(&table::SourceLayoutRow {
                max_simultaneous: 2,
                ..actual
            })
            .is_err()
        );
    }
    #[test]
    fn future_and_direct_roles_are_explicit_and_new_source_rows_remain_closed() {
        assert_eq!(future_role("request_map_entries"), Some((true, true)));
        assert_eq!(future_role("caller-output-future"), Some((true, false)));
        assert_eq!(future_role("response_output_max"), Some((false, false)));
        for role in [
            "new-future-allocation",
            "unknown-direct",
            "host-command-future-foreign",
        ] {
            assert_eq!(future_role(role), None);
        }
    }
}
