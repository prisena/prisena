//! Closed actual Core caller quantities for independent build-time checking.
//! Descriptive operation bounds create no source qualification or original loan.
use super::PreparedRetainedProjectionIngress;
use prisena_format_plugin_contract::{
    OperationDeclarationV1, retained_current::NativeRetainedOperationKind,
};
use prisena_format_plugin_host::{
    NativeRetainedHostRequirements, NativeRetainedHostSourceRow, WorkerConnectionError,
};

/// Enumerate the actual Core ingress type's Host request/backing/task family.
/// A declaration is borrowed data; it cannot construct a source/current/payer.
pub fn visit_native_retained_host_source_layouts(
    kind: NativeRetainedOperationKind,
    declaration: &OperationDeclarationV1,
    visitor: impl FnMut(NativeRetainedHostSourceRow),
) -> Result<(), WorkerConnectionError> {
    NativeRetainedHostRequirements::<PreparedRetainedProjectionIngress>::visit_requested_layouts(
        kind,
        declaration,
        visitor,
    )
}

/// Actual Core current source controls. These are type/constructor quantities;
/// each ChargeOwner instance is still independently paid from the same future.
pub fn visit_native_retained_core_source_layouts(
    mut emit: impl FnMut(prisena_format_plugin_contract::native_source_layouts::SourceLayoutRow),
) -> Result<(), WorkerConnectionError> {
    super::source_scope::visit_source_layouts(|role, requested| {
        emit(
            prisena_format_plugin_contract::native_source_layouts::SourceLayoutRow {
                family: "retained.core",
                role,
                requested: Some((requested.size(), requested.align())),
                ipc_bytes: 0,
                max_simultaneous: 1,
            },
        );
    })
    .map_err(|_| WorkerConnectionError::CapacityExceeded)
}
