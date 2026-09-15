use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use crate::{
    ArtifactIdentity, NamedSemanticRevision, OperationFrameContractV1, OperationFrameKindV1,
    OperationFrameLaneV1, PlatformIdentity, Sha256Digest, canonical_json_bytes, digest_bytes,
    named_revision, operation_frame_contract_v1,
};

pub const OPERATION_CATALOG_SCHEMA_V1: &str = "prisena-format-operation-catalog-v1";
pub const OPERATION_CONTRACT_VERSION_V1: &str = "prisena-format-operation-contract-v1";
/// Reserved artifact identity for the verified per-worker operation catalog.
pub const OPERATION_CATALOG_ARTIFACT_ID_V1: &str = "worker.operation-catalog";

pub const MAX_OPERATION_CATALOG_BYTES: u64 = 256 * 1024;
pub const MAX_OPERATION_DECLARATIONS: usize = 512;
pub const MAX_OPERATION_GRANTS: usize = 16;
pub const MAX_OPERATION_ID_BYTES: usize = 96;
pub const MAX_OPERATION_KEY_BYTES: usize = 128;
pub const MAX_OPERATION_CONTROL_FRAME_BYTES: u32 = 64 * 1024;
pub const OPERATION_DATA_CHUNK_BYTES: u32 = 256 * 1024;
pub const MAX_OPERATION_PRIVATE_PAYLOAD_BYTES: u32 = 8 * 1024 * 1024;
pub const MAX_OPERATION_IN_FLIGHT_DATA_BYTES: u32 = 16 * 1024 * 1024;
pub const MAX_OPERATION_CONCURRENT: u16 = 8;
pub const MAX_OPERATION_QUEUED: u16 = 64;
pub const MAX_OPERATION_HOST_REQUESTS: u16 = 128;
pub const MAX_OPERATION_TERMINAL_HANDLES: usize = 4096;
pub const MAX_OPERATION_LIST_ENTRIES: u16 = 256;
pub const MAX_OPERATION_RELATIVE_PATH_BYTES: usize = 512;
pub const OPERATION_DEFAULT_DEADLINE_MILLIS: u64 = 30_000;
pub const OPERATION_DRAIN_TIMEOUT_MILLIS: u64 = 5_000;
pub const OPERATION_PROGRESS_INTERVAL_MILLIS: u64 = 250;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationProtocolPolicyV1 {
    pub max_catalog_bytes: u64,
    pub max_declarations: usize,
    pub max_grants_per_operation: usize,
    pub max_id_bytes: usize,
    pub max_operation_key_bytes: usize,
    pub max_control_frame_bytes: u32,
    pub data_chunk_bytes: u32,
    pub max_private_payload_bytes: u32,
    pub max_in_flight_data_bytes: u32,
    pub max_concurrent_operations: u16,
    pub max_queued_operations: u16,
    pub max_host_requests_per_operation: u16,
    pub max_terminal_handles: usize,
    pub max_list_entries: u16,
    pub max_relative_path_bytes: usize,
    pub default_deadline_millis: u64,
    pub drain_timeout_millis: u64,
    pub progress_interval_millis: u64,
}

pub const fn managed_operation_protocol_policy_v1() -> OperationProtocolPolicyV1 {
    OperationProtocolPolicyV1 {
        max_catalog_bytes: MAX_OPERATION_CATALOG_BYTES,
        max_declarations: MAX_OPERATION_DECLARATIONS,
        max_grants_per_operation: MAX_OPERATION_GRANTS,
        max_id_bytes: MAX_OPERATION_ID_BYTES,
        max_operation_key_bytes: MAX_OPERATION_KEY_BYTES,
        max_control_frame_bytes: MAX_OPERATION_CONTROL_FRAME_BYTES,
        data_chunk_bytes: OPERATION_DATA_CHUNK_BYTES,
        max_private_payload_bytes: MAX_OPERATION_PRIVATE_PAYLOAD_BYTES,
        max_in_flight_data_bytes: MAX_OPERATION_IN_FLIGHT_DATA_BYTES,
        max_concurrent_operations: MAX_OPERATION_CONCURRENT,
        max_queued_operations: MAX_OPERATION_QUEUED,
        max_host_requests_per_operation: MAX_OPERATION_HOST_REQUESTS,
        max_terminal_handles: MAX_OPERATION_TERMINAL_HANDLES,
        max_list_entries: MAX_OPERATION_LIST_ENTRIES,
        max_relative_path_bytes: MAX_OPERATION_RELATIVE_PATH_BYTES,
        default_deadline_millis: OPERATION_DEFAULT_DEADLINE_MILLIS,
        drain_timeout_millis: OPERATION_DRAIN_TIMEOUT_MILLIS,
        progress_interval_millis: OPERATION_PROGRESS_INTERVAL_MILLIS,
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationContractIdentity {
    pub operation_contract_version: String,
    pub operation_contract_digest_sha256: Sha256Digest,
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
pub enum OperationGrantKindV1 {
    LocalFileRead,
    LocalDirectoryRead,
    RemoteRead,
    OutputTransaction,
    Helper,
    Spill,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationDeclarationV1 {
    pub operation_key: String,
    pub function_id: String,
    pub class: OperationClassV1,
    pub request_schema_sha256: Sha256Digest,
    pub response_schema_sha256: Sha256Digest,
    pub max_request_bytes: u32,
    pub max_response_bytes: u32,
    pub cancellable: bool,
    /// Engine-backed logical projections share the process execution permit
    /// without becoming Query Runs. Engine executions always set this flag;
    /// ordinary retained and physical live projections leave it false.
    pub requires_execution_permit: bool,
    pub required_grants: Vec<OperationGrantKindV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationCatalogV1 {
    pub schema_version: String,
    pub operation_contract: OperationContractIdentity,
    pub operations: Vec<OperationDeclarationV1>,
}

/// Catalog for the non-shipping lifecycle worker used before the first format
/// cutover. Keeping this one description in the contract crate lets the build
/// preparer and the test executable prove that the staged bytes match without
/// adding worker-runtime code to the application host graph.
#[doc(hidden)]
pub fn lifecycle_test_operation_catalog_v1(platform: &PlatformIdentity) -> OperationCatalogV1 {
    let operation_contract = managed_operation_contract_identity_v1(platform);
    let declaration = |operation_key: &str,
                       class: OperationClassV1,
                       cancellable: bool,
                       requires_execution_permit: bool,
                       required_grants: Vec<OperationGrantKindV1>| {
        OperationDeclarationV1 {
            operation_key: operation_key.into(),
            function_id: "parquet.recognize".into(),
            class,
            request_schema_sha256: digest_bytes(
                format!("prisena-lifecycle-test-request-v1:{operation_key}").as_bytes(),
            ),
            response_schema_sha256: digest_bytes(
                format!("prisena-lifecycle-test-response-v1:{operation_key}").as_bytes(),
            ),
            max_request_bytes: 4 * 1024,
            max_response_bytes: 64 * 1024,
            cancellable,
            requires_execution_permit,
            required_grants,
        }
    };
    OperationCatalogV1 {
        schema_version: OPERATION_CATALOG_SCHEMA_V1.into(),
        operation_contract,
        operations: vec![
            declaration(
                "lifecycle.open",
                OperationClassV1::Open,
                true,
                false,
                vec![OperationGrantKindV1::LocalFileRead],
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
                vec![OperationGrantKindV1::LocalFileRead],
            ),
            declaration(
                "lifecycle.query",
                OperationClassV1::EngineExecution,
                false,
                true,
                vec![OperationGrantKindV1::LocalFileRead],
            ),
            declaration(
                "lifecycle.generate",
                OperationClassV1::Generation,
                true,
                false,
                vec![
                    OperationGrantKindV1::OutputTransaction,
                    OperationGrantKindV1::Helper,
                ],
            ),
        ],
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperationCatalogErrorCodeV1 {
    SchemaMismatch,
    ContractMismatch,
    BoundsExceeded,
    DuplicateOperation,
    InvalidDeclaration,
    InvalidGrantClosure,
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
    {
        return Err(catalog_error(
            OperationCatalogErrorCodeV1::BoundsExceeded,
            "catalog-bounds",
        ));
    }
    let mut keys = BTreeSet::new();
    for operation in &catalog.operations {
        if !keys.insert(operation.operation_key.as_str()) {
            return Err(catalog_error(
                OperationCatalogErrorCodeV1::DuplicateOperation,
                "operation-key",
            ));
        }
        if !valid_operation_id(&operation.operation_key, policy.max_operation_key_bytes)
            || !valid_operation_id(&operation.function_id, policy.max_id_bytes)
            || !valid_sha256(&operation.request_schema_sha256)
            || !valid_sha256(&operation.response_schema_sha256)
            || operation.max_request_bytes == 0
            || operation.max_response_bytes == 0
            || operation.max_request_bytes > policy.max_private_payload_bytes
            || operation.max_response_bytes > policy.max_private_payload_bytes
            || operation.required_grants.len() > policy.max_grants_per_operation
            || (operation.class == OperationClassV1::EngineExecution
                && !operation.requires_execution_permit)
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
        let grants = operation
            .required_grants
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if grants.len() != operation.required_grants.len()
            || !valid_grant_closure(operation.class, &grants)
        {
            return Err(catalog_error(
                OperationCatalogErrorCodeV1::InvalidGrantClosure,
                "grant-closure",
            ));
        }
    }
    Ok(())
}

fn valid_grant_closure(class: OperationClassV1, grants: &BTreeSet<OperationGrantKindV1>) -> bool {
    let source = [
        OperationGrantKindV1::LocalFileRead,
        OperationGrantKindV1::LocalDirectoryRead,
        OperationGrantKindV1::RemoteRead,
    ];
    match class {
        OperationClassV1::Open | OperationClassV1::LiveRead => {
            !grants.is_empty() && grants.iter().all(|grant| source.contains(grant))
        }
        OperationClassV1::RetainedProjection | OperationClassV1::Control => grants.is_empty(),
        OperationClassV1::EngineExecution => {
            grants.iter().any(|grant| source.contains(grant))
                && grants
                    .iter()
                    .all(|grant| source.contains(grant) || *grant == OperationGrantKindV1::Spill)
        }
        OperationClassV1::Generation => {
            grants.contains(&OperationGrantKindV1::OutputTransaction)
                && grants.iter().all(|grant| {
                    matches!(
                        grant,
                        OperationGrantKindV1::OutputTransaction | OperationGrantKindV1::Helper
                    )
                })
        }
    }
}

fn valid_operation_id(value: &str, maximum: usize) -> bool {
    !value.is_empty()
        && value.len() <= maximum
        && value.as_bytes()[0].is_ascii_lowercase()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'_' | b'-')
        })
        && !value.contains("..")
}

fn valid_sha256(value: &Sha256Digest) -> bool {
    value.0.len() == 64
        && value
            .0
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn catalog_error(
    code: OperationCatalogErrorCodeV1,
    subject: &'static str,
) -> OperationCatalogErrorV1 {
    OperationCatalogErrorV1 { code, subject }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum OperationOwnerV1 {
    Process {
        process_id: String,
    },
    Opening {
        window_id: String,
        open_request_id: String,
    },
    Session {
        window_id: String,
        session_id: String,
    },
    Generation {
        window_id: String,
        generation_id: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationGrantV1 {
    pub grant_id: String,
    pub kind: OperationGrantKindV1,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationBudgetV1 {
    pub source_bytes: String,
    pub working_bytes: String,
    pub retained_bytes: String,
    pub output_bytes: String,
    pub host_requests: u16,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationAccountingV1 {
    pub source_requested_bytes: String,
    pub source_completed_bytes: String,
    pub working_reserved_bytes: String,
    pub retained_reserved_bytes: String,
    pub output_completed_bytes: String,
    pub host_requests: u16,
    pub open_reservations: u16,
}

impl OperationAccountingV1 {
    pub fn zero() -> Self {
        Self {
            source_requested_bytes: "0".into(),
            source_completed_bytes: "0".into(),
            working_reserved_bytes: "0".into(),
            retained_reserved_bytes: "0".into(),
            output_completed_bytes: "0".into(),
            host_requests: 0,
            open_reservations: 0,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationStartV1 {
    pub operation_contract: OperationContractIdentity,
    pub operation_catalog_sha256: Sha256Digest,
    pub operation_key: String,
    pub function_id: String,
    pub class: OperationClassV1,
    pub owner: OperationOwnerV1,
    pub request_schema_sha256: Sha256Digest,
    pub request_bytes: u32,
    pub deadline_millis: u64,
    pub budget: OperationBudgetV1,
    pub grants: Vec<OperationGrantV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationConnectV1 {
    pub operation_contract: OperationContractIdentity,
    pub operation_catalog_sha256: Sha256Digest,
    pub artifact: ArtifactIdentity,
    pub launch_nonce: String,
    pub process_epoch: String,
    pub connection_nonce: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum DescriptorAccessV1 {
    ReadOnlyFile,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum AccountingAxisV1 {
    WorkingBytes,
    RetainedBytes,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum HostPortRequestV1 {
    RemoteRead {
        grant_id: String,
        offset: String,
        length: u32,
    },
    RemoteList {
        grant_id: String,
        prefix: String,
        limit: u16,
    },
    DirectoryRead {
        grant_id: String,
        relative_path: String,
        offset: String,
        length: u32,
    },
    OutputWrite {
        grant_id: String,
        relative_path: String,
        bytes: u32,
    },
    HelperInvoke {
        grant_id: String,
        helper_id: String,
        bytes: u32,
    },
    Reserve {
        axis: AccountingAxisV1,
        amount: String,
    },
    Settle {
        reservation_id: String,
        actual: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum HostPortResponseV1 {
    Bytes {
        bytes: u32,
    },
    Entries {
        entries: Vec<String>,
    },
    Written {
        bytes: u32,
    },
    HelperResult {
        bytes: u32,
    },
    Reservation {
        reservation_id: String,
        reserved: String,
    },
    Settled {
        reservation_id: String,
    },
    Rejected {
        failure: OperationFailureV1,
    },
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum OperationFailureCodeV1 {
    ContractMismatch,
    CatalogMismatch,
    ArtifactMismatch,
    MalformedFrame,
    MalformedMetadata,
    UnknownOperation,
    OperationNotSelected,
    OperationClassMismatch,
    PrivateSchemaMismatch,
    OwnerMismatch,
    EpochMismatch,
    DuplicateOperation,
    DuplicateRequest,
    InvalidGrant,
    GrantRevoked,
    SourceRejected,
    SourceChanged,
    AccountingRejected,
    ResourceExhausted,
    DeadlineExceeded,
    Cancelled,
    CancelTooLate,
    CandidateMismatch,
    OutputConflict,
    HelperFailed,
    AdapterFailed,
    WorkerLost,
    Shutdown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationFailureV1 {
    pub code: OperationFailureCodeV1,
    pub subject: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CandidateAuditV1 {
    pub candidate_id: String,
    pub current_arena_bytes: String,
    pub whole_subject_bytes: String,
    pub accounting_sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommitCandidateV1 {
    pub candidate_id: String,
    pub audit_sha256: Sha256Digest,
    pub claim_id: String,
    /// Host-minted identity reserved before the publication claim. The worker
    /// binds its committed subject to this identity for later Session calls,
    /// but the Session remains invisible until the host publishes atomically.
    pub session_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommitAcknowledgedV1 {
    pub candidate_id: String,
    pub claim_id: String,
    pub session_id: String,
    pub subject_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum OperationControlMessageV1 {
    ConnectRequest {
        connect: OperationConnectV1,
    },
    ConnectHello {
        connect: OperationConnectV1,
    },
    Start {
        start: OperationStartV1,
    },
    DescriptorGrant {
        grant_id: String,
        access: DescriptorAccessV1,
    },
    Cancel {
        cancellation_nonce: String,
    },
    Revoke {
        revocation_nonce: String,
    },
    Accounting {
        accounting: OperationAccountingV1,
    },
    PortRequest {
        request: HostPortRequestV1,
    },
    PortResponse {
        response: HostPortResponseV1,
    },
    Progress {
        phase: String,
        completed: String,
        total: Option<String>,
    },
    PreparedCandidate {
        audit: CandidateAuditV1,
    },
    CommitCandidate {
        commit: CommitCandidateV1,
    },
    CommitAcknowledged {
        acknowledgement: CommitAcknowledgedV1,
    },
    AbortCandidate {
        candidate_id: String,
    },
    ReleaseSubject {
        subject_id: String,
    },
    Result {
        response_schema_sha256: Sha256Digest,
        bytes: u32,
    },
    Failure {
        failure: OperationFailureV1,
    },
    Drained {
        accounting: OperationAccountingV1,
    },
    Shutdown {
        shutdown_nonce: String,
    },
    Stopped {
        shutdown_nonce: String,
        clean: bool,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedOperationContractArtifactsV1 {
    pub canonical_schema_json: Vec<u8>,
    pub schema_sha256: Sha256Digest,
    pub semantic_revisions: Vec<NamedSemanticRevision>,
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
        frame: OperationFrameContractV1,
        frame_lane: OperationFrameLaneV1,
        frame_kind: OperationFrameKindV1,
        catalog: OperationCatalogV1,
        control_message: OperationControlMessageV1,
        declaration: OperationDeclarationV1,
        owner: OperationOwnerV1,
        grant: OperationGrantV1,
        budget: OperationBudgetV1,
        accounting: OperationAccountingV1,
        failure: OperationFailureV1,
        candidate_audit: CandidateAuditV1,
        commit_candidate: CommitCandidateV1,
        commit_acknowledged: CommitAcknowledgedV1,
        policy: OperationProtocolPolicyV1,
    }
    let schema = schemars::schema_for!(ContractSchema);
    let canonical_schema_json = canonical_json_bytes(
        serde_json::to_value(schema).expect("operation contract schema is serializable"),
    );
    let schema_sha256 = digest_bytes(&canonical_schema_json);
    let frame = operation_frame_contract_v1();
    let mut semantic_revisions = vec![
        named_revision("candidate-claim-commit-ack-publish", "v1"),
        named_revision("cancel-drain-before-release", "v1"),
        named_revision("dual-unix-socket-reserved-control-lane", "v1"),
        named_revision("format-private-schema-digest-routing", "v1"),
        named_revision("frame-40-byte-pfo1-u64-correlation", "v1"),
        named_revision("helper-grant-host-supervision", "v1"),
        named_revision("local-readonly-fd-scm-rights", "v1"),
        named_revision("monotonic-reservation-settlement", "v1"),
        named_revision("operation-owner-epoch-fencing", "v1"),
        named_revision("published-session-opaque-subject-routing", "v1"),
        named_revision("shared-engine-execution-permit", "v1"),
        named_revision("output-grant-no-replace-publication", "v1"),
        named_revision("remote-range-list-host-proxy", "v1"),
        named_revision("retained-projection-zero-source-authority", "v1"),
        named_revision("source-revocation-late-settlement", "v1"),
        named_revision("worker-loss-no-retry", "v1"),
    ];
    semantic_revisions.sort_by(|left, right| left.name.cmp(&right.name));
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct DigestMaterial<'a> {
        operation_contract_version: &'a str,
        platform: &'a PlatformIdentity,
        policy: &'a OperationProtocolPolicyV1,
        frame: &'a OperationFrameContractV1,
        schema_sha256: &'a Sha256Digest,
        semantic_revisions: &'a [NamedSemanticRevision],
    }
    let material = serde_json::to_vec(&DigestMaterial {
        operation_contract_version: OPERATION_CONTRACT_VERSION_V1,
        platform,
        policy: &policy,
        frame: &frame,
        schema_sha256: &schema_sha256,
        semantic_revisions: &semantic_revisions,
    })
    .expect("operation contract digest material is serializable");
    let operation_contract = OperationContractIdentity {
        operation_contract_version: OPERATION_CONTRACT_VERSION_V1.into(),
        operation_contract_digest_sha256: digest_bytes(&material),
    };
    ManagedOperationContractArtifactsV1 {
        canonical_schema_json,
        schema_sha256,
        semantic_revisions,
        operation_contract,
    }
}

pub fn operation_catalog_sha256(catalog: &OperationCatalogV1) -> Sha256Digest {
    let mut catalog = catalog.clone();
    for operation in &mut catalog.operations {
        operation.required_grants.sort();
    }
    catalog
        .operations
        .sort_by(|left, right| left.operation_key.cmp(&right.operation_key));
    digest_bytes(&serde_json::to_vec(&catalog).expect("operation catalog is serializable"))
}

pub fn candidate_audit_sha256(audit: &CandidateAuditV1) -> Sha256Digest {
    digest_bytes(&serde_json::to_vec(audit).expect("candidate audit is serializable"))
}

pub fn operation_accounting_sha256(accounting: &OperationAccountingV1) -> Sha256Digest {
    digest_bytes(&serde_json::to_vec(accounting).expect("operation accounting is serializable"))
}

#[cfg(test)]
mod tests {
    use super::*;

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
            request_schema_sha256: Sha256Digest("1".repeat(64)),
            response_schema_sha256: Sha256Digest("2".repeat(64)),
            max_request_bytes: 1024,
            max_response_bytes: 2048,
            cancellable: true,
            requires_execution_permit: false,
            required_grants: vec![
                OperationGrantKindV1::RemoteRead,
                OperationGrantKindV1::LocalFileRead,
            ],
        }
    }

    #[test]
    fn operation_identity_and_schema_are_deterministic_and_closed() {
        let first = managed_operation_contract_artifacts_v1(&platform());
        let second = managed_operation_contract_artifacts_v1(&platform());
        assert_eq!(first, second);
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
        assert!(schema.contains("sourceRequestedBytes"));
        assert!(schema.contains("magicAscii"));
        assert!(schema.contains("requestChunk"));
    }

    #[test]
    fn catalog_digest_ignores_declaration_and_grant_order_but_covers_private_schema() {
        let identity = managed_operation_contract_identity_v1(&platform());
        let mut first = OperationCatalogV1 {
            schema_version: OPERATION_CATALOG_SCHEMA_V1.into(),
            operation_contract: identity.clone(),
            operations: vec![declaration("parquet.beta"), declaration("parquet.alpha")],
        };
        let mut second = first.clone();
        second.operations.reverse();
        for operation in &mut second.operations {
            operation.required_grants.reverse();
        }
        assert_eq!(
            operation_catalog_sha256(&first),
            operation_catalog_sha256(&second)
        );
        first.operations[0].request_schema_sha256 = Sha256Digest("3".repeat(64));
        assert_ne!(
            operation_catalog_sha256(&first),
            operation_catalog_sha256(&second)
        );
    }

    #[test]
    fn operation_metadata_rejects_unknown_fields() {
        let message = OperationControlMessageV1::Cancel {
            cancellation_nonce: "cancel-1".into(),
        };
        let mut value = serde_json::to_value(message).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("extra".into(), true.into());
        assert!(serde_json::from_value::<OperationControlMessageV1>(value).is_err());
    }

    #[test]
    fn catalog_validation_rejects_duplicates_invalid_schemas_bounds_and_authority() {
        let policy = managed_operation_protocol_policy_v1();
        let identity = managed_operation_contract_identity_v1(&platform());
        let valid = OperationCatalogV1 {
            schema_version: OPERATION_CATALOG_SCHEMA_V1.into(),
            operation_contract: identity.clone(),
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

        let mut invalid_schema = valid.clone();
        invalid_schema.operations[0].request_schema_sha256 = Sha256Digest("A".repeat(64));
        assert_eq!(
            validate_operation_catalog_v1(&invalid_schema, &identity, &policy)
                .unwrap_err()
                .code,
            OperationCatalogErrorCodeV1::InvalidDeclaration
        );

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
        write_through_open.operations[0].required_grants =
            vec![OperationGrantKindV1::OutputTransaction];
        assert_eq!(
            validate_operation_catalog_v1(&write_through_open, &identity, &policy)
                .unwrap_err()
                .code,
            OperationCatalogErrorCodeV1::InvalidGrantClosure
        );
    }
}
