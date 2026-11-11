//! Source-issued native Open preparation quote. No wire length, schema total,
//! Role/generic type, known record or descriptor can issue this actual original.
use super::{FrozenHostJobPolicy, HostJobRequest, WorkerConnectionError as E};
use prisena_format_plugin_contract::{
    OperationClassV1, OperationDeclarationV1,
    grpc_wire::{JobPolicySnapshot, ReaderRangeSourceAuthority, SourceAuthority, SubmitJobRequest},
    reader_metadata_header::HeaderSpec,
};
use std::alloc::Layout;
/// Borrowed actual source facts, constructed only at the native Host caller.
/// It grants no money, positive profile or Source; original Core owner must
/// independently check its complete expected header/current before reserving.
pub struct NativeSubmitConstructionQuote<'a> {
    request: &'a HostJobRequest,
    declaration: &'a OperationDeclarationV1,
    policy: FrozenHostJobPolicy,
    header: &'a HeaderSpec<'a>,
}
impl<'a> NativeSubmitConstructionQuote<'a> {
    pub(super) fn new(
        request: &'a HostJobRequest,
        declaration: &'a OperationDeclarationV1,
        policy: FrozenHostJobPolicy,
        header: &'a HeaderSpec<'a>,
    ) -> Result<Self, E> {
        if declaration.class != OperationClassV1::Open
            || request.owner.kind
                != prisena_format_plugin_contract::grpc_wire::OwnerKind::Open as i32
            || request
                .owner
                .owner_id
                .as_deref()
                .is_none_or(|id| !prisena_format_plugin_contract::grpc::valid_wire_id(id, 96))
            || request
                .owner
                .window_id
                .as_deref()
                .is_none_or(|id| !prisena_format_plugin_contract::grpc::valid_wire_id(id, 96))
            || declaration.query.is_some()
            || request.session_id.is_some()
            || request.private_request.as_slice() != b"{}"
            || request.source_authority.is_some()
            || request.output_authority.is_some()
            || request.connection_revision.is_some()
            || request.operation_key != declaration.operation_key
            || request.operation_key != header.operation.operation_key
            || request.owner.window_id.as_deref() != Some(header.operation.window_id)
            || request.source_reference.as_deref() != Some(header.source.source_reference)
            || declaration.function_id.len() > 128
        {
            return Err(E::FailedPrecondition);
        }
        Ok(Self {
            request,
            declaration,
            policy,
            header,
        })
    }
    /// Exact complete native metadata expectation, not peer echoes/amounts.
    pub fn matches_header(&self, expected: &HeaderSpec<'_>) -> bool {
        self.header == expected
    }
    /// Actual source family quantities. Fields remain separate constructor
    /// facts before checked addition; no body/schema length is aggregate money.
    pub fn requested_layout(&self) -> Result<Layout, E> {
        let mut total = 0usize;
        let mut align = 1usize;
        self.visit_requested_layouts(|_, layout| {
            total = total.saturating_add(layout.size());
            align = align.max(layout.align());
        })?;
        Layout::from_size_align(total, align).map_err(|_| E::CapacityExceeded)
    }
    /// Read only actual declared producer roles. This is an allocation-free
    /// quote, never a dynamic manifest/price received from a caller/peer.
    pub fn visit_requested_layouts(
        &self,
        mut visit: impl FnMut(&'static str, Layout),
    ) -> Result<(), E> {
        for (role, layout) in
            prisena_format_plugin_contract::native_worker_job_policy_constructor_layouts_v1()
        {
            visit(role, layout);
        }
        for (layout, role) in
            prisena_format_plugin_contract::native_worker_policy_revision_constructor_layouts_v1(
                self.policy.document_revision(),
            )
            .into_iter()
            .zip(["revision_backing", "revision_digits", "revision_value"])
        {
            visit(role, layout);
        }
        for (role, length) in [
            (
                "source_reference_clone",
                self.request
                    .source_reference
                    .as_ref()
                    .map_or(0, String::len),
            ),
            ("operation_clone", self.declaration.operation_key.len()),
            ("function_clone", self.declaration.function_id.len()),
            ("schema_sha_clone", 64),
            ("descriptor_ticket", 32),
        ] {
            visit(
                role,
                Layout::array::<u8>(length).map_err(|_| E::CapacityExceeded)?,
            );
        }
        visit(
            "range_authority_box",
            Layout::new::<ReaderRangeSourceAuthority>(),
        );
        visit("source_authority_work", Layout::new::<SourceAuthority>());
        visit("submit_work", Layout::new::<SubmitJobRequest>());
        visit("policy_work", Layout::new::<JobPolicySnapshot>());
        visit("prepared_work", Layout::new::<super::PreparedHostJob>());
        visit("entropy_work", Layout::new::<[u8; 16]>());
        visit("ticket_string_work", Layout::new::<String>());
        visit("quote_work", Layout::new::<Self>());
        Ok(())
    }
}
/// Actual native descriptor ticket: one exact32B String and fixed16B entropy
/// workspace, separately source-quoted before entry. No format mini-Strings.
pub(super) fn mint_native_ticket() -> Result<String, E> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| E::ProtocolFailure)?;
    let mut ticket = String::with_capacity(32);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for byte in bytes {
        ticket.push(HEX[(byte >> 4) as usize] as char);
        ticket.push(HEX[(byte & 15) as usize] as char);
    }
    Ok(ticket)
}

#[cfg(test)]
mod native_owner_preconstructor_tests {
    use super::*;
    use prisena_format_plugin_contract::{
        PlatformIdentity, WorkerJobSettingsV1, WorkerOpenReadPolicyV1,
        grpc_wire::{OwnerKind, OwnerReference},
        reader_metadata_header::{
            ExecutionRequirements, OperationHeaderSpec, ReadingOperation, SourceHeaderSpec,
        },
    };
    fn header(operation: &str) -> HeaderSpec<'_> {
        HeaderSpec {
            source: SourceHeaderSpec {
                source_reference: "source",
                connection_revision: "revision",
                connection_id: "connection",
                credential_binding_id: "binding",
                worker_epoch: "worker",
                source_correlation_epoch: 1,
                source_readiness: [1; 32],
                release_nonce: [2; 32],
                initial_source_pregrant_nonce: [3; 32],
                metadata_profile_digest: [4; 32],
                witness_fingerprint: [5; 32],
                display_name: "name",
                display_path: "/path",
            },
            operation: OperationHeaderSpec {
                window_id: "window",
                operation_key: operation,
                operation: ReadingOperation::Open,
                operation_pregrant_nonce: [6; 32],
                absolute_deadline_ns: 1,
                witness_predebited_bytes: 1,
                import_control_predebited_bytes: 1,
                bootstrap_values_predebited_bytes: 1,
                bootstrap_ipc_predebited_bytes: 1,
                execution: ExecutionRequirements {
                    profile_digest: [7; 32],
                    planning_bytes: 0,
                    working_bytes: 0,
                    quarantine_bytes: 0,
                    control_bytes: 0,
                    control_ipc_bytes: 0,
                    output_ipc_bytes: 0,
                },
            },
        }
    }
    #[test]
    fn native_quote_rejects_wrong_owner_kind_or_invalid_ids_before_construction_can_be_reserved() {
        let declaration = prisena_format_plugin_contract::lifecycle_test_operation_catalog_v1(
            &PlatformIdentity {
                operating_system: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
            },
        )
        .operations
        .into_iter()
        .find(|declaration| declaration.operation_key == "lifecycle.open")
        .unwrap();
        let header = header(&declaration.operation_key);
        let frozen = FrozenHostJobPolicy::new(
            0,
            WorkerJobSettingsV1::default(),
            WorkerOpenReadPolicyV1::default(),
        )
        .unwrap();
        // Immutable shape fixture only. Constructing this borrowed quote does
        // not issue an original, payment, profile or live source authority.
        let request = HostJobRequest {
            operation_key: declaration.operation_key.clone(),
            owner: OwnerReference {
                kind: OwnerKind::Open as i32,
                window_id: Some("window".into()),
                owner_id: Some("open".into()),
            },
            session_id: None,
            private_request: b"{}".to_vec(),
            source_reference: Some("source".into()),
            connection_revision: None,
            source_authority: None,
            output_authority: None,
        };
        assert!(
            NativeSubmitConstructionQuote::new(&request, &declaration, frozen, &header).is_ok()
        );
        for bytes in [b"".as_slice(), b"{ }", b"null", b"{\"x\":1}"] {
            let mut invalid = request.clone();
            invalid.private_request = bytes.to_vec();
            assert!(matches!(
                NativeSubmitConstructionQuote::new(&invalid, &declaration, frozen, &header),
                Err(E::FailedPrecondition)
            ));
        }
        for kind in [
            OwnerKind::Unspecified,
            OwnerKind::Process,
            OwnerKind::Session,
            OwnerKind::Generation,
        ] {
            let mut invalid = request.clone();
            invalid.owner.kind = kind as i32;
            assert!(
                NativeSubmitConstructionQuote::new(&invalid, &declaration, frozen, &header)
                    .is_err()
            );
        }
        for invalid_id in [None, Some(""), Some("Uppercase"), Some("owner..id")] {
            let mut invalid = request.clone();
            invalid.owner.owner_id = invalid_id.map(str::to_owned);
            assert!(
                NativeSubmitConstructionQuote::new(&invalid, &declaration, frozen, &header)
                    .is_err()
            );
            let mut invalid = request.clone();
            invalid.owner.window_id = invalid_id.map(str::to_owned);
            assert!(
                NativeSubmitConstructionQuote::new(&invalid, &declaration, frozen, &header)
                    .is_err()
            );
        }
    }
}
