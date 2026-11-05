use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use crate::{
    InspectionTargetKindV1, NamedSemanticRevision, PlatformIdentity, QueryEvidenceBindingV1,
    QueryEvidenceDeclarationV1, QueryEvidenceKindV1, QueryExecutionLocusV1,
    QueryImplementationDeclarationV1, QueryProfileIdentityV1, QuerySettingDescriptorV1,
    QuerySourceBindingKindV1, Sha256Digest, canonical_json_bytes, digest_bytes,
    grpc::{
        BULK_CHUNK_PAYLOAD_BYTES, BULK_CONCURRENT_STREAMS, BULK_ENCODED_MESSAGE_BYTES,
        CONTROL_CONCURRENT_STREAMS, CONTROL_ENCODED_MESSAGE_BYTES, FILE_DESCRIPTOR_SET,
        HTTP2_FLOW_CONTROL_WINDOW_BYTES, MAX_TRANSFER_CHUNKS, MAX_TRANSFER_OBJECT_BYTES,
        valid_wire_id,
    },
    named_revision,
};

pub const OPERATION_CATALOG_SCHEMA_V1: &str = "prisena-format-operation-catalog-v1";
pub const OPERATION_CONTRACT_VERSION_V2: &str = "prisena-format-operation-contract-v2";

pub const MAX_OPERATION_CATALOG_BYTES: u64 = 256 * 1024;
pub const MAX_OPERATION_DECLARATIONS: usize = 512;
pub const MAX_OPERATION_AUTHORITIES: usize = 16;
pub const MAX_OPERATION_ID_BYTES: usize = 96;
pub const MAX_OPERATION_KEY_BYTES: usize = 128;
pub const MAX_OPERATION_PRIVATE_PAYLOAD_BYTES: u32 = 64 * 1024 * 1024;
pub const MAX_LOCAL_FILE_LEASE_SUFFIXES: usize = 4;
pub const MAX_LOCAL_FILE_LEASE_SUFFIX_BYTES: usize = 32;
pub const MAX_LOCAL_FILE_LEASE_SOURCE_BYTES: u64 = i64::MAX as u64;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum LocalFileReadLeaseModeV1 {
    SharedOfdWholeFile,
}

/// Native Open admission only; no source path, descriptor number or secret.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalFileReadLeasePolicyV1 {
    pub mode: LocalFileReadLeaseModeV1,
    #[schemars(range(max = "MAX_LOCAL_FILE_LEASE_SOURCE_BYTES"))]
    pub maximum_source_bytes: u64,
    #[schemars(length(max = "MAX_LOCAL_FILE_LEASE_SUFFIXES"))]
    pub absent_suffixes: Vec<String>,
}

pub fn valid_local_file_read_lease_policy_v1(policy: &LocalFileReadLeasePolicyV1) -> bool {
    policy.maximum_source_bytes <= MAX_LOCAL_FILE_LEASE_SOURCE_BYTES
        && policy.absent_suffixes.len() <= MAX_LOCAL_FILE_LEASE_SUFFIXES
        && policy.absent_suffixes.iter().all(|suffix| {
            !suffix.is_empty()
                && suffix.len() <= MAX_LOCAL_FILE_LEASE_SUFFIX_BYTES
                && !suffix.bytes().any(|byte| matches!(byte, 0 | b'/' | b'\\'))
        })
        && policy
            .absent_suffixes
            .windows(2)
            .all(|pair| pair[0] < pair[1])
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationProtocolPolicyV1 {
    pub max_catalog_bytes: u64,
    pub max_declarations: usize,
    pub max_authorities_per_operation: usize,
    pub max_id_bytes: usize,
    pub max_operation_key_bytes: usize,
    pub max_control_message_bytes: usize,
    pub max_bulk_message_bytes: usize,
    pub bulk_chunk_payload_bytes: usize,
    pub max_control_concurrent_streams: u32,
    pub max_bulk_concurrent_streams: u32,
    pub max_aggregate_control_buffer_bytes: usize,
    pub max_aggregate_bulk_buffer_bytes: usize,
    pub max_transfer_object_bytes: u64,
    pub max_transfer_chunks: u32,
    pub http2_flow_control_window_bytes: u32,
    pub handshake_timeout_millis: u64,
    pub max_private_payload_bytes: u32,
}

pub const fn managed_operation_protocol_policy_v1() -> OperationProtocolPolicyV1 {
    OperationProtocolPolicyV1 {
        max_catalog_bytes: MAX_OPERATION_CATALOG_BYTES,
        max_declarations: MAX_OPERATION_DECLARATIONS,
        max_authorities_per_operation: MAX_OPERATION_AUTHORITIES,
        max_id_bytes: MAX_OPERATION_ID_BYTES,
        max_operation_key_bytes: MAX_OPERATION_KEY_BYTES,
        max_control_message_bytes: CONTROL_ENCODED_MESSAGE_BYTES,
        max_bulk_message_bytes: BULK_ENCODED_MESSAGE_BYTES,
        bulk_chunk_payload_bytes: BULK_CHUNK_PAYLOAD_BYTES,
        max_control_concurrent_streams: CONTROL_CONCURRENT_STREAMS,
        max_bulk_concurrent_streams: BULK_CONCURRENT_STREAMS,
        max_aggregate_control_buffer_bytes: crate::grpc::AGGREGATE_CONTROL_BUFFER_BYTES,
        max_aggregate_bulk_buffer_bytes: crate::grpc::AGGREGATE_BULK_BUFFER_BYTES,
        max_transfer_object_bytes: MAX_TRANSFER_OBJECT_BYTES,
        max_transfer_chunks: MAX_TRANSFER_CHUNKS,
        http2_flow_control_window_bytes: HTTP2_FLOW_CONTROL_WINDOW_BYTES,
        handshake_timeout_millis: crate::grpc::HANDSHAKE_TIMEOUT_MILLIS,
        max_private_payload_bytes: MAX_OPERATION_PRIVATE_PAYLOAD_BYTES,
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationContractIdentity {
    #[schemars(length(min = 1, max = "crate::MAX_ID_BYTES"))]
    pub operation_contract_version: String,
    pub operation_contract_digest_sha256: Sha256Digest,
    pub protobuf_descriptor_sha256: Sha256Digest,
    pub semantic_revisions_sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerSdkIdentity {
    pub language: String,
    pub contract_crate: String,
    pub rust_toolchain: String,
    pub tonic: String,
    pub prost: String,
    pub tonic_prost: String,
    pub protoc: String,
}

pub fn managed_worker_sdk_identity_v2() -> WorkerSdkIdentity {
    WorkerSdkIdentity {
        language: "rust".into(),
        contract_crate: env!("CARGO_PKG_VERSION").into(),
        rust_toolchain: "1.98.1".into(),
        tonic: "0.14.6".into(),
        prost: "0.14.4".into(),
        tonic_prost: "0.14.6".into(),
        // Canonical descriptor provenance, independent of the local protoc
        // executable after build.rs verifies byte-for-byte descriptor identity.
        protoc: "33.4".into(),
    }
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum OperationClassV1 {
    Open,
    RetainedProjection,
    LiveRead,
    EngineExecution,
    Generation,
    Control,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum OperationAuthorityKindV1 {
    LocalFileRead,
    LocalDirectoryRead,
    RemoteRead,
    OutputTransaction,
    // Read one Host-captured copy of a remote file through its delivered
    // read-only descriptor (ADR-0242); a file target's declaration only. A
    // plain comment keeps the generated schema one string enum.
    CapturedCopyRead,
    // File Open through an independently admitted Reader backend (Stage F).
    ReaderRangeRead,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationDeclarationV1 {
    pub operation_key: String,
    pub function_id: String,
    pub class: OperationClassV1,
    pub max_request_bytes: u32,
    pub max_response_bytes: u32,
    pub cancellable: bool,
    /// Engine-backed logical projections share the process execution permit
    /// without becoming Query Runs. Engine executions always set this flag;
    /// ordinary retained and physical live projections leave it false.
    pub requires_execution_permit: bool,
    pub required_authority: Vec<OperationAuthorityKindV1>,
    /// Optional, closed admission for a standalone local-file Open only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(default)]
    pub local_file_read_lease: Option<LocalFileReadLeasePolicyV1>,
    /// The target kind minted by an Open operation. Other operation classes
    /// leave this absent and use an EngineExecution's accepted target kinds.
    #[schemars(default)]
    pub opened_target_kind: Option<InspectionTargetKindV1>,
    /// Present exactly for an engine-backed Query implementation.
    #[schemars(default)]
    pub query: Option<QueryImplementationDeclarationV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationCatalogV1 {
    pub schema_version: String,
    pub operation_contract: OperationContractIdentity,
    /// Target kinds for which this Worker is the unique Inspection owner.
    /// A future Query-only Worker may leave this list empty.
    pub inspection_target_kinds: Vec<InspectionTargetKindV1>,
    pub operations: Vec<OperationDeclarationV1>,
}

/// The target kind of the non-shipping lifecycle fixture catalog.
const LIFECYCLE_TARGET: InspectionTargetKindV1 = InspectionTargetKindV1::from_static("parquetFile");

/// Catalog for the non-shipping lifecycle worker. Keeping this one description
/// in the contract crate lets the host, runtime and shell unit tests share one
/// fixture without adding worker-runtime code to the application host graph.
#[doc(hidden)]
pub fn lifecycle_test_operation_catalog_v1(platform: &PlatformIdentity) -> OperationCatalogV1 {
    let operation_contract = managed_operation_contract_identity_v1(platform);
    let declaration = |operation_key: &str,
                       class: OperationClassV1,
                       cancellable: bool,
                       requires_execution_permit: bool,
                       required_authority: Vec<OperationAuthorityKindV1>| {
        OperationDeclarationV1 {
            operation_key: operation_key.into(),
            function_id: match class {
                OperationClassV1::EngineExecution => "parquet.query",
                OperationClassV1::Generation => "parquet.generate",
                _ => "parquet.recognize",
            }
            .into(),
            class,
            max_request_bytes: 1024 * 1024,
            max_response_bytes: 2 * 1024 * 1024,
            cancellable,
            requires_execution_permit,
            required_authority,
            local_file_read_lease: None,
            opened_target_kind: (class == OperationClassV1::Open).then_some(LIFECYCLE_TARGET),
            query: (class == OperationClassV1::EngineExecution)
                .then(lifecycle_query_implementation_v1),
        }
    };
    OperationCatalogV1 {
        schema_version: OPERATION_CATALOG_SCHEMA_V1.into(),
        operation_contract,
        inspection_target_kinds: vec![LIFECYCLE_TARGET],
        operations: vec![
            declaration(
                "lifecycle.open",
                OperationClassV1::Open,
                true,
                false,
                vec![
                    OperationAuthorityKindV1::LocalFileRead,
                    OperationAuthorityKindV1::RemoteRead,
                ],
            ),
            declaration(
                "lifecycle.project",
                OperationClassV1::RetainedProjection,
                false,
                false,
                Vec::new(),
            ),
            declaration(
                "lifecycle.logical-preview",
                OperationClassV1::LiveRead,
                true,
                true,
                vec![OperationAuthorityKindV1::LocalFileRead],
            ),
            declaration(
                "lifecycle.remote-read",
                OperationClassV1::LiveRead,
                true,
                false,
                vec![OperationAuthorityKindV1::RemoteRead],
            ),
            declaration(
                "lifecycle.query",
                OperationClassV1::EngineExecution,
                true,
                true,
                vec![OperationAuthorityKindV1::LocalFileRead],
            ),
            declaration(
                "lifecycle.generate",
                OperationClassV1::Generation,
                true,
                false,
                vec![OperationAuthorityKindV1::OutputTransaction],
            ),
        ],
    }
}

fn lifecycle_query_implementation_v1() -> QueryImplementationDeclarationV1 {
    let profile = |profile_id: &str| QueryProfileIdentityV1 {
        profile_id: profile_id.into(),
        sha256: digest_bytes(format!("prisena-lifecycle:{profile_id}").as_bytes()),
    };
    QueryImplementationDeclarationV1 {
        table_layout: Default::default(),
        accepted_target_kinds: vec![LIFECYCLE_TARGET],
        engine_id: "datafusion".into(),
        engine_display_name: "DataFusion".into(),
        execution_locus: QueryExecutionLocusV1::WorkerProcess,
        source_binding_kinds: vec![QuerySourceBindingKindV1::OwnedSessionRevision],
        default_for_owned_session: true,
        settings_schema: profile("settings.datafusion.lifecycle.v1"),
        settings: vec![QuerySettingDescriptorV1::Integer {
            key: "queryEngine.batchSize".into(),
            display_name: "Batch size".into(),
            minimum: 512,
            maximum: 65_536,
            default: 8_192,
        }],
        editor_profile: profile("editor.datafusion.lifecycle.v1"),
        evidence: vec![QueryEvidenceDeclarationV1 {
            kind: QueryEvidenceKindV1::Metrics,
            profile: profile("evidence.datafusion.metrics.lifecycle.v1"),
            execution_binding: QueryEvidenceBindingV1::SameExecution,
            required: false,
        }],
    }
}

/// A second non-shipping catalog lets Host unit tests route two independent
/// providers of the same target, as independently selected plugins of one
/// format do. Only its private operation keys differ.
#[doc(hidden)]
pub fn lifecycle_test_peer_operation_catalog_v1(platform: &PlatformIdentity) -> OperationCatalogV1 {
    let mut catalog = lifecycle_test_operation_catalog_v1(platform);
    for operation in &mut catalog.operations {
        let suffix = operation
            .operation_key
            .strip_prefix("lifecycle.")
            .expect("the lifecycle fixture owns one key prefix");
        operation.operation_key = format!("lifecycle-peer.{suffix}");
    }
    catalog
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperationCatalogErrorCodeV1 {
    SchemaMismatch,
    ContractMismatch,
    BoundsExceeded,
    DuplicateOperation,
    InvalidDeclaration,
    InvalidAuthorityClosure,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperationCatalogErrorV1 {
    pub code: OperationCatalogErrorCodeV1,
    pub subject: &'static str,
}

pub fn validate_operation_catalog_v1(
    catalog: &OperationCatalogV1,
    expected_contract: &OperationContractIdentity,
    policy: &OperationProtocolPolicyV1,
) -> Result<(), OperationCatalogErrorV1> {
    if catalog.schema_version != OPERATION_CATALOG_SCHEMA_V1 {
        return Err(catalog_error(
            OperationCatalogErrorCodeV1::SchemaMismatch,
            "catalog-schema",
        ));
    }
    if &catalog.operation_contract != expected_contract {
        return Err(catalog_error(
            OperationCatalogErrorCodeV1::ContractMismatch,
            "operation-contract",
        ));
    }
    let encoded = serde_json::to_vec(catalog).map_err(|_| {
        catalog_error(
            OperationCatalogErrorCodeV1::InvalidDeclaration,
            "catalog-json",
        )
    })?;
    if encoded.len() as u64 > policy.max_catalog_bytes
        || catalog.operations.len() > policy.max_declarations
        || catalog.inspection_target_kinds.len() > crate::MAX_QUERY_TARGET_KINDS
        || catalog
            .inspection_target_kinds
            .iter()
            .collect::<BTreeSet<_>>()
            .len()
            != catalog.inspection_target_kinds.len()
    {
        return Err(catalog_error(
            OperationCatalogErrorCodeV1::BoundsExceeded,
            "catalog-bounds",
        ));
    }
    let mut keys = BTreeSet::new();
    let mut session_query_defaults = BTreeSet::new();
    for operation in &catalog.operations {
        if !keys.insert(operation.operation_key.as_str()) {
            return Err(catalog_error(
                OperationCatalogErrorCodeV1::DuplicateOperation,
                "operation-key",
            ));
        }
        if !valid_operation_id(&operation.operation_key, policy.max_operation_key_bytes)
            || !crate::valid_function_id(&operation.function_id)
            || operation.function_id.len() > policy.max_id_bytes
            || operation.max_request_bytes == 0
            || operation.max_response_bytes == 0
            || operation.max_request_bytes > policy.max_private_payload_bytes
            || operation.max_response_bytes > policy.max_private_payload_bytes
            || operation.required_authority.len() > policy.max_authorities_per_operation
            || (operation.class == OperationClassV1::EngineExecution
                && !operation.requires_execution_permit)
            || (operation.class == OperationClassV1::EngineExecution) != operation.query.is_some()
            || (operation.class == OperationClassV1::Open) != operation.opened_target_kind.is_some()
            || operation
                .opened_target_kind
                .as_ref()
                .is_some_and(|target| !catalog.inspection_target_kinds.contains(target))
            || (operation.requires_execution_permit
                && !matches!(
                    operation.class,
                    OperationClassV1::LiveRead | OperationClassV1::EngineExecution
                ))
        {
            return Err(catalog_error(
                OperationCatalogErrorCodeV1::InvalidDeclaration,
                "operation-declaration",
            ));
        }
        if let Some(query) = &operation.query {
            crate::validate_query_implementation_v1(query).map_err(|_| {
                catalog_error(
                    OperationCatalogErrorCodeV1::InvalidDeclaration,
                    "query-declaration",
                )
            })?;
            if query.default_for_owned_session
                && (!query
                    .source_binding_kinds
                    .contains(&QuerySourceBindingKindV1::OwnedSessionRevision)
                    || !query
                        .accepted_target_kinds
                        .iter()
                        .all(|target| catalog.inspection_target_kinds.contains(target)))
            {
                return Err(catalog_error(
                    OperationCatalogErrorCodeV1::InvalidDeclaration,
                    "query-session-owner",
                ));
            }
            if query.default_for_owned_session
                && query.accepted_target_kinds.iter().any(|target| {
                    !session_query_defaults.insert((operation.function_id.as_str(), target))
                })
            {
                return Err(catalog_error(
                    OperationCatalogErrorCodeV1::DuplicateOperation,
                    "query-session-route",
                ));
            }
        }
        if let Some(lease) = &operation.local_file_read_lease
            && (operation.class != OperationClassV1::Open
                || operation.required_authority != [OperationAuthorityKindV1::LocalFileRead]
                || !valid_local_file_read_lease_policy_v1(lease))
        {
            return Err(catalog_error(
                OperationCatalogErrorCodeV1::InvalidDeclaration,
                "local-file-read-lease",
            ));
        }
        let authority = operation
            .required_authority
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if authority.len() != operation.required_authority.len()
            || !valid_authority_closure(operation.class, &authority)
        {
            return Err(catalog_error(
                OperationCatalogErrorCodeV1::InvalidAuthorityClosure,
                "authority-closure",
            ));
        }
    }
    Ok(())
}

fn valid_authority_closure(
    class: OperationClassV1,
    authority: &BTreeSet<OperationAuthorityKindV1>,
) -> bool {
    let source = [
        OperationAuthorityKindV1::LocalFileRead,
        OperationAuthorityKindV1::LocalDirectoryRead,
        OperationAuthorityKindV1::RemoteRead,
        OperationAuthorityKindV1::CapturedCopyRead,
    ];
    match class {
        OperationClassV1::Open => {
            !authority.is_empty()
                && authority.iter().all(|value| {
                    source.contains(value) || *value == OperationAuthorityKindV1::ReaderRangeRead
                })
        }
        OperationClassV1::LiveRead => {
            !authority.is_empty() && authority.iter().all(|value| source.contains(value))
        }
        OperationClassV1::RetainedProjection | OperationClassV1::Control => authority.is_empty(),
        OperationClassV1::EngineExecution => {
            authority.iter().any(|value| source.contains(value))
                && authority.iter().all(|value| source.contains(value))
        }
        OperationClassV1::Generation => {
            authority.contains(&OperationAuthorityKindV1::OutputTransaction)
                && authority
                    .iter()
                    .all(|value| *value == OperationAuthorityKindV1::OutputTransaction)
        }
    }
}

fn valid_operation_id(value: &str, maximum: usize) -> bool {
    valid_wire_id(value, maximum)
}

fn catalog_error(
    code: OperationCatalogErrorCodeV1,
    subject: &'static str,
) -> OperationCatalogErrorV1 {
    OperationCatalogErrorV1 { code, subject }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedOperationContractArtifactsV1 {
    pub canonical_schema_json: Vec<u8>,
    pub schema_sha256: Sha256Digest,
    pub protobuf_descriptor_set: Vec<u8>,
    pub protobuf_descriptor_sha256: Sha256Digest,
    pub semantic_revisions: Vec<NamedSemanticRevision>,
    pub sdk_identity: WorkerSdkIdentity,
    pub operation_contract: OperationContractIdentity,
}

pub fn managed_operation_contract_identity_v1(
    platform: &PlatformIdentity,
) -> OperationContractIdentity {
    managed_operation_contract_artifacts_v1(platform).operation_contract
}

pub fn managed_operation_contract_artifacts_v1(
    platform: &PlatformIdentity,
) -> ManagedOperationContractArtifactsV1 {
    operation_contract_artifacts_with_policy_v1(platform, managed_operation_protocol_policy_v1())
}

fn operation_contract_artifacts_with_policy_v1(
    platform: &PlatformIdentity,
    policy: OperationProtocolPolicyV1,
) -> ManagedOperationContractArtifactsV1 {
    #[derive(JsonSchema)]
    #[schemars(rename = "PrisenaFormatPluginOperationContractV1")]
    #[allow(dead_code)]
    struct ContractSchema {
        catalog: OperationCatalogV1,
        declaration: OperationDeclarationV1,
        policy: OperationProtocolPolicyV1,
        worker_job_settings_catalog: crate::WorkerJobSettingsCatalogV1,
        worker_job_policy_catalog: crate::WorkerJobPolicyCatalogV1,
        worker_job_settings: crate::WorkerJobSettingsV1,
        worker_job_policy: crate::WorkerJobPolicyV1,
        worker_call_policy: crate::WorkerCallPolicyV1,
        query_run_envelope: crate::QueryRunEnvelopeV1,
        generation_result_envelope: crate::GenerationResultEnvelopeV1,
        sdk: WorkerSdkIdentity,
    }
    let schema = schemars::schema_for!(ContractSchema);
    let canonical_schema_json = canonical_json_bytes(
        serde_json::to_value(schema).expect("operation contract schema is serializable"),
    );
    let schema_sha256 = digest_bytes(&canonical_schema_json);
    let protobuf_descriptor_set = FILE_DESCRIPTOR_SET.to_vec();
    let protobuf_descriptor_sha256 = digest_bytes(&protobuf_descriptor_set);
    let sdk_identity = managed_worker_sdk_identity_v2();
    let worker_job_policy_schema_sha256 = crate::worker_job_policy_schema_sha256_v1();
    let mut semantic_revisions = vec![
        named_revision("bounded-bulk-chunk-exact-total", "v3"),
        named_revision("cancel-acknowledge-then-drain", "v3"),
        named_revision("constant-size-coalesced-progress", "v2"),
        named_revision("credential-readiness-available-unavailable", "v2"),
        named_revision("dual-inherited-unix-grpc-lanes", "v2"),
        named_revision("host-owned-worker-scratch-after-process-reap", "v1"),
        named_revision("grpc-rpc-lifetime-independent-job", "v2"),
        named_revision("generation-create-one-child-output-authority", "v1"),
        named_revision("generation-worker-local-publication-claim", "v2"),
        named_revision("generation-result-binding-independent-receipt", "v1"),
        named_revision("job-execution-time-excludes-queue-and-readiness", "v1"),
        named_revision("job-channel-end-retires-worker-descriptor-epoch", "v1"),
        named_revision("query-engine-neutral-routing-and-run-envelope", "v2"),
        named_revision("query-evidence-independent-availability", "v1"),
        named_revision("query-run-evidence-chunk-fetch", "v1"),
        named_revision("query-owned-session-revision-binding", "v1"),
        named_revision("oldest-eligible-capacity-scheduling", "v3"),
        named_revision("ordered-job-channel-reaps-after-last-snapshot", "v1"),
        named_revision("open-result-session-orphan-release", "v1"),
        named_revision("owner-and-window-release", "v3"),
        named_revision("per-call-worker-epoch-correlation", "v2"),
        named_revision("protobuf-presence-enum-and-bound-validation", "v2"),
        named_revision("retained-projection-bulk-admission", "v3"),
        named_revision("session-source-authority-and-job-credentials", "v1"),
        named_revision("declared-local-file-read-lease-admission", "v1"),
        named_revision("captured-copy-read-only-unnamed-descriptor-source", "v1"),
        named_revision(
            "submit-owned-descriptor-rights-and-rejected-claim-release",
            "v1",
        ),
        named_revision("result-pool-reservation-before-admission", "v1"),
        named_revision("result-envelope-within-one-control-message", "v1"),
        named_revision("result-fetch-receipt-expiry", "v5"),
        named_revision("scope-labelled-resource-report", "v4"),
        named_revision("shutdown-job-drain-before-process-reap", "v1"),
        named_revision("target-platform-sdk-identity", "v2"),
        named_revision("terminal-failure-may-hold-claimable-evidence", "v1"),
        named_revision("typed-control-ack-disposition", "v3"),
        named_revision("worker-epoch-owner-authority-correlation", "v2"),
        named_revision("worker-job-settings-snapshot-and-admission-policy", "v3"),
        named_revision("query-resource-cohort-drain-and-zero-release", "v1"),
        named_revision("worker-loss-no-reconnect-or-replay", "v2"),
    ];
    semantic_revisions.sort_by(|left, right| left.name.cmp(&right.name));
    let semantic_revisions_sha256 = digest_bytes(
        &serde_json::to_vec(&semantic_revisions)
            .expect("operation semantic revisions are serializable"),
    );
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct DigestMaterial<'a> {
        operation_contract_version: &'a str,
        platform: &'a PlatformIdentity,
        sdk: &'a WorkerSdkIdentity,
        policy: &'a OperationProtocolPolicyV1,
        schema_sha256: &'a Sha256Digest,
        protobuf_descriptor_sha256: &'a Sha256Digest,
        worker_job_policy_schema_sha256: &'a Sha256Digest,
        control_encoded_message_bytes: usize,
        bulk_encoded_message_bytes: usize,
        bulk_chunk_payload_bytes: usize,
        control_concurrent_streams: u32,
        bulk_concurrent_streams: u32,
        http2_flow_control_window_bytes: u32,
        semantic_revisions: &'a [NamedSemanticRevision],
    }
    let material = serde_json::to_vec(&DigestMaterial {
        operation_contract_version: OPERATION_CONTRACT_VERSION_V2,
        platform,
        sdk: &sdk_identity,
        policy: &policy,
        schema_sha256: &schema_sha256,
        protobuf_descriptor_sha256: &protobuf_descriptor_sha256,
        worker_job_policy_schema_sha256: &worker_job_policy_schema_sha256,
        control_encoded_message_bytes: CONTROL_ENCODED_MESSAGE_BYTES,
        bulk_encoded_message_bytes: BULK_ENCODED_MESSAGE_BYTES,
        bulk_chunk_payload_bytes: BULK_CHUNK_PAYLOAD_BYTES,
        control_concurrent_streams: CONTROL_CONCURRENT_STREAMS,
        bulk_concurrent_streams: BULK_CONCURRENT_STREAMS,
        http2_flow_control_window_bytes: HTTP2_FLOW_CONTROL_WINDOW_BYTES,
        semantic_revisions: &semantic_revisions,
    })
    .expect("operation contract digest material is serializable");
    let operation_contract = OperationContractIdentity {
        operation_contract_version: OPERATION_CONTRACT_VERSION_V2.into(),
        operation_contract_digest_sha256: digest_bytes(&material),
        protobuf_descriptor_sha256: protobuf_descriptor_sha256.clone(),
        semantic_revisions_sha256,
    };
    ManagedOperationContractArtifactsV1 {
        canonical_schema_json,
        schema_sha256,
        protobuf_descriptor_set,
        protobuf_descriptor_sha256,
        semantic_revisions,
        sdk_identity,
        operation_contract,
    }
}

pub fn operation_catalog_sha256(catalog: &OperationCatalogV1) -> Sha256Digest {
    let mut catalog = catalog.clone();
    catalog.inspection_target_kinds.sort();
    for operation in &mut catalog.operations {
        operation.required_authority.sort();
        if let Some(query) = &mut operation.query {
            query.accepted_target_kinds.sort();
            query.source_binding_kinds.sort();
            query
                .settings
                .sort_by(|left, right| left.key().cmp(right.key()));
            query.evidence.sort_by_key(|item| item.kind);
        }
    }
    catalog
        .operations
        .sort_by(|left, right| left.operation_key.cmp(&right.operation_key));
    digest_bytes(&serde_json::to_vec(&catalog).expect("operation catalog is serializable"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;

    fn platform() -> PlatformIdentity {
        PlatformIdentity {
            operating_system: "macos".into(),
            architecture: "aarch64".into(),
        }
    }

    fn declaration(key: &str) -> OperationDeclarationV1 {
        OperationDeclarationV1 {
            operation_key: key.into(),
            function_id: "parquet.open".into(),
            class: OperationClassV1::Open,
            max_request_bytes: 1024,
            max_response_bytes: 2048,
            cancellable: true,
            requires_execution_permit: false,
            required_authority: vec![
                OperationAuthorityKindV1::RemoteRead,
                OperationAuthorityKindV1::LocalFileRead,
            ],
            local_file_read_lease: None,
            opened_target_kind: Some(LIFECYCLE_TARGET),
            query: None,
        }
    }

    #[test]
    fn local_file_lease_is_closed_bounded_and_only_a_local_file_open() {
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let mut catalog = lifecycle_test_operation_catalog_v1(&platform);
        let index = catalog
            .operations
            .iter()
            .position(|op| op.class == OperationClassV1::Open)
            .unwrap();
        let lease = LocalFileReadLeasePolicyV1 {
            mode: LocalFileReadLeaseModeV1::SharedOfdWholeFile,
            maximum_source_bytes: 20,
            absent_suffixes: vec![".wal".into()],
        };
        catalog.operations[index].required_authority =
            vec![OperationAuthorityKindV1::LocalFileRead];
        catalog.operations[index].local_file_read_lease = Some(lease.clone());
        let identity = catalog.operation_contract.clone();
        let policy = managed_operation_protocol_policy_v1();
        validate_operation_catalog_v1(&catalog, &identity, &policy).unwrap();
        for suffixes in [
            vec!["a/".into()],
            vec!["a\\".into()],
            vec!["a\0".into()],
            vec!["x".repeat(33)],
            vec!["β".repeat(17)],
            vec!["a".into(), "a".into()],
            vec!["b".into(), "a".into()],
            vec!["a".into(), "b".into(), "c".into(), "d".into(), "e".into()],
        ] {
            let mut invalid = catalog.clone();
            invalid.operations[index]
                .local_file_read_lease
                .as_mut()
                .unwrap()
                .absent_suffixes = suffixes;
            assert_eq!(
                validate_operation_catalog_v1(&invalid, &identity, &policy)
                    .unwrap_err()
                    .subject,
                "local-file-read-lease"
            );
        }
        let mut remote = catalog.clone();
        remote.operations[index]
            .required_authority
            .push(OperationAuthorityKindV1::RemoteRead);
        assert!(validate_operation_catalog_v1(&remote, &identity, &policy).is_err());
        let mut projection = catalog.clone();
        let projection_index = projection
            .operations
            .iter()
            .position(|op| op.class == OperationClassV1::RetainedProjection)
            .unwrap();
        projection.operations[projection_index].local_file_read_lease = Some(lease);
        assert!(validate_operation_catalog_v1(&projection, &identity, &policy).is_err());
        assert!(
            serde_json::from_value::<LocalFileReadLeasePolicyV1>(
                serde_json::json!({"mode":"flock","maximumSourceBytes":20,"absentSuffixes":[]})
            )
            .is_err()
        );
    }

    #[test]
    fn operation_identity_and_schema_are_deterministic_and_closed() {
        let first = managed_operation_contract_artifacts_v1(&platform());
        let second = managed_operation_contract_artifacts_v1(&platform());
        assert_eq!(first, second);
        assert_eq!(
            first.sdk_identity,
            WorkerSdkIdentity {
                language: "rust".into(),
                contract_crate: "0.1.0".into(),
                rust_toolchain: "1.98.1".into(),
                tonic: "0.14.6".into(),
                prost: "0.14.4".into(),
                tonic_prost: "0.14.6".into(),
                protoc: "33.4".into(),
            }
        );
        assert_ne!(
            first.operation_contract,
            managed_operation_contract_identity_v1(&PlatformIdentity {
                operating_system: "macos".into(),
                architecture: "x86_64".into(),
            })
        );
        let schema = String::from_utf8(first.canonical_schema_json).unwrap();
        assert!(schema.contains("additionalProperties"));
        assert!(schema.contains("operationContractDigestSha256"));
        assert!(schema.contains("maxTransferObjectBytes"));
        assert!(schema.contains("rustToolchain"));
        assert!(!schema.contains("sourceRequestedBytes"));
        assert!(!schema.contains("magicAscii"));
        assert!(!schema.contains("requestChunk"));
        assert_eq!(
            first.protobuf_descriptor_sha256,
            digest_bytes(&first.protobuf_descriptor_set)
        );
        assert_eq!(
            first.operation_contract.operation_contract_version,
            OPERATION_CONTRACT_VERSION_V2
        );
        let descriptors =
            prost_types::FileDescriptorSet::decode(first.protobuf_descriptor_set.as_slice())
                .unwrap();
        let methods = descriptors
            .file
            .iter()
            .flat_map(|file| file.service.iter())
            .flat_map(|service| service.method.iter())
            .filter_map(|method| {
                method.name.as_deref().map(|name| {
                    (
                        name,
                        (
                            method.client_streaming.unwrap_or(false),
                            method.server_streaming.unwrap_or(false),
                        ),
                    )
                })
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        // Jobs travel only on the Job channel (ADR-0168).
        assert_eq!(
            methods
                .keys()
                .copied()
                .collect::<std::collections::BTreeSet<_>>(),
            [
                "Hello",
                "WatchLane",
                "ProjectRetained",
                "ReleaseSession",
                "ReleaseOwner",
                "RevokeConnectionRevision",
                "ApplyAdmissionPolicy",
                "DescribeHdfsOpen",
                "Shutdown",
                "StageInput",
                "FetchResult",
                "RunJobs",
            ]
            .into_iter()
            .collect()
        );
        assert_eq!(methods["DescribeHdfsOpen"], (false, false));
        assert_eq!(methods["StageInput"], (true, false));
        assert_eq!(methods["FetchResult"], (false, true));
        assert_eq!(methods["ProjectRetained"], (false, true));
        assert_eq!(methods["WatchLane"], (false, true));
        assert_eq!(methods["RunJobs"], (true, true));
        assert!(
            methods
                .iter()
                .filter(|(name, _)| {
                    **name != "StageInput"
                        && **name != "FetchResult"
                        && **name != "ProjectRetained"
                        && **name != "WatchLane"
                        && **name != "RunJobs"
                })
                .all(|(_, modes)| *modes == (false, false))
        );
        let message_fields = descriptors
            .file
            .iter()
            .flat_map(|file| file.message_type.iter())
            .filter_map(|message| {
                message.name.as_deref().map(|name| {
                    (
                        name,
                        message
                            .field
                            .iter()
                            .filter_map(|field| field.name.as_deref())
                            .collect::<std::collections::BTreeSet<_>>(),
                    )
                })
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        assert!(
            [
                "context",
                "job",
                "readiness_nonce",
                "source_reference",
                "connection_revision",
                "credential_generation",
                "availability",
                "material",
                "unavailable_code",
            ]
            .into_iter()
            .all(|field| message_fields["SupplyCredentialsRequest"].contains(field))
        );
        assert!(
            [
                "context",
                "owner",
                "session",
                "operation_key",
                "function_id",
                "inline_private_json",
                "staged_input",
                "policy",
                "source_reference",
                "connection_revision",
                "source_authority",
                "query_settings_json",
                "output_authority",
            ]
            .into_iter()
            .all(|field| message_fields["SubmitJobRequest"].contains(field))
        );
        assert!(
            ["source_reference", "local", "remote", "captured_copy"]
                .into_iter()
                .all(|field| message_fields["SourceAuthority"].contains(field))
        );
        // A captured copy names its ticket and display provenance only: no
        // credential, pin, user, local path or authority to connect (ADR-0242).
        assert_eq!(
            message_fields["CapturedCopySourceAuthority"],
            [
                "descriptor_ticket",
                "protocol",
                "endpoint_display",
                "path_display",
                "size",
                "content_sha256",
                "server_modified_unix_seconds",
                "server_modified_nanoseconds",
                "server_modified_precision",
                "capture_started_unix_millis",
                "capture_completed_unix_millis",
                "checks",
                "length_basis",
            ]
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
        );
        assert!(
            [
                "request",
                "submit",
                "credentials",
                "cancel",
                "acknowledge",
                "discard",
                "release",
            ]
            .into_iter()
            .all(|field| message_fields["JobRequest"].contains(field))
        );
        assert!(
            ["request", "job", "accepted", "rejected"]
                .into_iter()
                .all(|field| message_fields["JobAck"].contains(field))
        );
        assert!(
            ["ack", "snapshot"]
                .into_iter()
                .all(|field| message_fields["JobEvent"].contains(field))
        );
        assert!(
            [
                "connection_id",
                "connection_revision",
                "credential_binding_id",
                "mount_id",
                "endpoint",
                "addressing",
                "transport",
                "region_binding",
                "bucket",
                "authorized_prefix",
                "selection_kind",
                "selected_key",
            ]
            .into_iter()
            .all(|field| message_fields["RemoteSourceAuthority"].contains(field))
        );
        assert!(
            ["scope", "resource", "in_use", "reserved", "limit"]
                .into_iter()
                .all(|field| message_fields["ResourceUsage"].contains(field))
        );
        assert!(
            [
                "job",
                "result_id",
                "encoded_bytes",
                "object_sha256",
                "published_session",
                "query_run_envelope_json",
                "generation_result_envelope_json",
            ]
            .into_iter()
            .all(|field| message_fields["ResultReference"].contains(field))
        );

        let maximal_chunk = crate::grpc::wire::TransferChunk {
            context: Some(crate::grpc::wire::CallContext {
                worker_epoch: Some("w".repeat(96)),
                connection_epoch: u64::MAX,
            }),
            transfer_id: Some("t".repeat(96)),
            ordinal: u32::MAX,
            offset: u64::MAX,
            encoded_total: u64::MAX,
            payload: vec![0; BULK_CHUNK_PAYLOAD_BYTES],
            final_chunk: true,
            object_sha256: vec![0; 32],
        };
        assert!(maximal_chunk.encoded_len() <= BULK_ENCODED_MESSAGE_BYTES);
        let maximal_projection = crate::grpc::wire::ProjectionChunk {
            transfer: Some(maximal_chunk),
        };
        assert!(maximal_projection.encoded_len() <= BULK_ENCODED_MESSAGE_BYTES);
    }

    #[test]
    fn catalog_digest_ignores_declaration_and_authority_order_but_covers_bounds() {
        let identity = managed_operation_contract_identity_v1(&platform());
        let mut first = OperationCatalogV1 {
            schema_version: OPERATION_CATALOG_SCHEMA_V1.into(),
            operation_contract: identity.clone(),
            inspection_target_kinds: vec![LIFECYCLE_TARGET],
            operations: vec![declaration("parquet.beta"), declaration("parquet.alpha")],
        };
        let mut second = first.clone();
        second.operations.reverse();
        for operation in &mut second.operations {
            operation.required_authority.reverse();
        }
        assert_eq!(
            operation_catalog_sha256(&first),
            operation_catalog_sha256(&second)
        );
        first.operations[0].max_response_bytes += 1;
        assert_ne!(
            operation_catalog_sha256(&first),
            operation_catalog_sha256(&second)
        );
    }

    #[test]
    fn catalog_validation_rejects_duplicates_invalid_schemas_bounds_and_authority() {
        let policy = managed_operation_protocol_policy_v1();
        let identity = managed_operation_contract_identity_v1(&platform());
        let valid = OperationCatalogV1 {
            schema_version: OPERATION_CATALOG_SCHEMA_V1.into(),
            operation_contract: identity.clone(),
            inspection_target_kinds: vec![LIFECYCLE_TARGET],
            operations: vec![declaration("parquet.open")],
        };
        validate_operation_catalog_v1(&valid, &identity, &policy).unwrap();

        let mut duplicate = valid.clone();
        duplicate.operations.push(declaration("parquet.open"));
        assert_eq!(
            validate_operation_catalog_v1(&duplicate, &identity, &policy)
                .unwrap_err()
                .code,
            OperationCatalogErrorCodeV1::DuplicateOperation
        );

        let mut invalid_function = valid.clone();
        invalid_function.operations[0].function_id = "open".into();
        assert_eq!(
            validate_operation_catalog_v1(&invalid_function, &identity, &policy)
                .unwrap_err()
                .code,
            OperationCatalogErrorCodeV1::InvalidDeclaration
        );
        let mut camel_format = valid.clone();
        camel_format.operations[0].function_id = "csvProbe.open".into();
        validate_operation_catalog_v1(&camel_format, &identity, &policy).unwrap();

        let mut oversized = valid.clone();
        oversized.operations[0].max_response_bytes = policy.max_private_payload_bytes + 1;
        assert_eq!(
            validate_operation_catalog_v1(&oversized, &identity, &policy)
                .unwrap_err()
                .code,
            OperationCatalogErrorCodeV1::InvalidDeclaration
        );

        let mut missing_execution_permit = valid.clone();
        missing_execution_permit.operations[0].class = OperationClassV1::EngineExecution;
        assert_eq!(
            validate_operation_catalog_v1(&missing_execution_permit, &identity, &policy)
                .unwrap_err()
                .code,
            OperationCatalogErrorCodeV1::InvalidDeclaration
        );

        let mut invalid_execution_permit = valid.clone();
        invalid_execution_permit.operations[0].requires_execution_permit = true;
        assert_eq!(
            validate_operation_catalog_v1(&invalid_execution_permit, &identity, &policy)
                .unwrap_err()
                .code,
            OperationCatalogErrorCodeV1::InvalidDeclaration
        );

        let mut write_through_open = valid;
        write_through_open.operations[0].required_authority =
            vec![OperationAuthorityKindV1::OutputTransaction];
        assert_eq!(
            validate_operation_catalog_v1(&write_through_open, &identity, &policy)
                .unwrap_err()
                .code,
            OperationCatalogErrorCodeV1::InvalidAuthorityClosure
        );
    }

    #[test]
    fn captured_copy_read_is_a_source_authority_of_reading_operations_only() {
        let policy = managed_operation_protocol_policy_v1();
        let identity = managed_operation_contract_identity_v1(&platform());
        let mut catalog = lifecycle_test_operation_catalog_v1(&platform());
        for operation in &mut catalog.operations {
            if matches!(
                operation.class,
                OperationClassV1::Open
                    | OperationClassV1::LiveRead
                    | OperationClassV1::EngineExecution
            ) {
                operation
                    .required_authority
                    .push(OperationAuthorityKindV1::CapturedCopyRead);
            }
        }
        validate_operation_catalog_v1(&catalog, &identity, &policy).unwrap();
        let only_copy = |class: OperationClassV1| {
            let mut catalog = catalog.clone();
            let operation = catalog
                .operations
                .iter_mut()
                .find(|operation| operation.class == class)
                .unwrap();
            operation.required_authority = vec![OperationAuthorityKindV1::CapturedCopyRead];
            catalog
        };
        for class in [
            OperationClassV1::Open,
            OperationClassV1::LiveRead,
            OperationClassV1::EngineExecution,
        ] {
            validate_operation_catalog_v1(&only_copy(class), &identity, &policy).unwrap();
        }
        for class in [
            OperationClassV1::RetainedProjection,
            OperationClassV1::Generation,
        ] {
            assert_eq!(
                validate_operation_catalog_v1(&only_copy(class), &identity, &policy)
                    .unwrap_err()
                    .code,
                OperationCatalogErrorCodeV1::InvalidAuthorityClosure,
                "{class:?}"
            );
        }
        // A file read lease admits a standalone local file and nothing else.
        let mut leased = only_copy(OperationClassV1::Open);
        let open = leased
            .operations
            .iter_mut()
            .find(|operation| operation.class == OperationClassV1::Open)
            .unwrap();
        open.local_file_read_lease = Some(LocalFileReadLeasePolicyV1 {
            mode: LocalFileReadLeaseModeV1::SharedOfdWholeFile,
            maximum_source_bytes: 20,
            absent_suffixes: Vec::new(),
        });
        assert_eq!(
            validate_operation_catalog_v1(&leased, &identity, &policy)
                .unwrap_err()
                .subject,
            "local-file-read-lease"
        );
        assert_eq!(
            serde_json::to_value(OperationAuthorityKindV1::CapturedCopyRead).unwrap(),
            "capturedCopyRead"
        );
    }

    #[test]
    fn reader_range_read_admits_open_and_no_later_source_operation() {
        let policy = managed_operation_protocol_policy_v1();
        let identity = managed_operation_contract_identity_v1(&platform());
        for class in [
            OperationClassV1::Open,
            OperationClassV1::LiveRead,
            OperationClassV1::EngineExecution,
            OperationClassV1::RetainedProjection,
            OperationClassV1::Generation,
        ] {
            let mut catalog = lifecycle_test_operation_catalog_v1(&platform());
            catalog
                .operations
                .iter_mut()
                .find(|operation| operation.class == class)
                .unwrap()
                .required_authority = vec![OperationAuthorityKindV1::ReaderRangeRead];
            let result = validate_operation_catalog_v1(&catalog, &identity, &policy);
            if class == OperationClassV1::Open {
                result.unwrap();
            } else {
                assert_eq!(
                    result.unwrap_err().code,
                    OperationCatalogErrorCodeV1::InvalidAuthorityClosure,
                    "{class:?}"
                );
            }
        }
        let mut leased = lifecycle_test_operation_catalog_v1(&platform());
        let open = leased
            .operations
            .iter_mut()
            .find(|operation| operation.class == OperationClassV1::Open)
            .unwrap();
        open.required_authority = vec![OperationAuthorityKindV1::ReaderRangeRead];
        open.local_file_read_lease = Some(LocalFileReadLeasePolicyV1 {
            mode: LocalFileReadLeaseModeV1::SharedOfdWholeFile,
            maximum_source_bytes: 20,
            absent_suffixes: Vec::new(),
        });
        assert_eq!(
            validate_operation_catalog_v1(&leased, &identity, &policy)
                .unwrap_err()
                .subject,
            "local-file-read-lease"
        );
        assert_eq!(
            serde_json::to_value(OperationAuthorityKindV1::ReaderRangeRead).unwrap(),
            "readerRangeRead"
        );
        assert_eq!(
            serde_json::to_value(crate::SourceMode::ReaderRange).unwrap(),
            "readerRange"
        );
    }

    #[test]
    fn catalog_separates_inspection_ownership_from_query_implementations() {
        let identity = managed_operation_contract_identity_v1(&platform());
        let policy = managed_operation_protocol_policy_v1();
        let mut owner = lifecycle_test_operation_catalog_v1(&platform());
        validate_operation_catalog_v1(&owner, &identity, &policy).unwrap();
        validate_operation_catalog_v1(
            &lifecycle_test_peer_operation_catalog_v1(&platform()),
            &identity,
            &policy,
        )
        .unwrap();

        let mut duplicate_default = owner
            .operations
            .iter()
            .find(|operation| operation.operation_key == "lifecycle.query")
            .unwrap()
            .clone();
        duplicate_default.operation_key = "lifecycle.query.alternate".into();
        owner.operations.push(duplicate_default);
        let duplicate = validate_operation_catalog_v1(&owner, &identity, &policy).unwrap_err();
        assert_eq!(
            duplicate.code,
            OperationCatalogErrorCodeV1::DuplicateOperation
        );
        assert_eq!(duplicate.subject, "query-session-route");

        let mut query_only = lifecycle_test_operation_catalog_v1(&platform());
        query_only.inspection_target_kinds.clear();
        query_only
            .operations
            .retain(|operation| operation.operation_key == "lifecycle.query");
        let query = query_only.operations[0].query.as_mut().unwrap();
        query.default_for_owned_session = false;
        query.source_binding_kinds = vec![QuerySourceBindingKindV1::NamedSource];
        validate_operation_catalog_v1(&query_only, &identity, &policy).unwrap();
    }
}
