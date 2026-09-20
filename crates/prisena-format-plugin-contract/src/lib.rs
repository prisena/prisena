//! Strict, frontend-independent declarations shared by the format package
//! builder, native host and generated startup-envelope consumer.
//!
//! This crate deliberately contains no discovery, filesystem, process or Tauri
//! code. The host validates all value grammars and identities before publishing
//! these declarations as an admitted snapshot.

mod generation;
pub mod grpc;
mod job_policy;
mod operation;
mod query;

pub use generation::*;
pub use grpc::wire as grpc_wire;
pub use job_policy::*;
pub use operation::*;
pub use query::*;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const INVENTORY_SCHEMA_V1: &str = "prisena-format-inventory-v1";
pub const PACKAGE_SCHEMA_V1: &str = "prisena-format-package-v1";
pub const STARTUP_CONTRACT_VERSION_V1: &str = "prisena-format-plugin-startup-contract-v1";
pub const CSV_FRONTEND_CONTRACT_REVISION_V1: &str = "csv-frontend-contract-v1";
pub const AVRO_FRONTEND_CONTRACT_REVISION_V1: &str = "avro-frontend-contract-v1";
pub const ORC_FRONTEND_CONTRACT_REVISION_V1: &str = "orc-frontend-contract-v1";
pub const PARQUET_FRONTEND_CONTRACT_REVISION_V1: &str = "parquet-frontend-contract-v1";
pub const PAIMON_FRONTEND_CONTRACT_REVISION_V1: &str = "paimon-frontend-contract-v1";
pub const ICEBERG_FRONTEND_CONTRACT_REVISION_V1: &str = "iceberg-frontend-contract-v1";
pub const DELTA_FRONTEND_CONTRACT_REVISION_V1: &str = "delta-frontend-contract-v1";
pub const HUDI_FRONTEND_CONTRACT_REVISION_V1: &str = "hudi-frontend-contract-v1";
pub const MAX_DIAGNOSTIC_SUBJECT_BYTES: usize = 96;
pub const MAX_WORKER_DISPLAY_NAME_BYTES: usize = 96;
pub const SHA256_HEX_LENGTH: usize = 64;

pub const MAX_INVENTORY_BYTES: u64 = 64 * 1024;
pub const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
pub const MAX_SELECTED_PACKAGES: usize = 32;
pub const MAX_FORMATS: usize = 64;
pub const MAX_FUNCTIONS: usize = 512;
pub const MAX_FORMATS_PER_PROVIDER: usize = 16;
pub const MAX_FUNCTIONS_PER_FORMAT: usize = 128;
pub const MAX_BUILD_GROUPS_PER_PROVIDER: usize = 48;
pub const MAX_PRIVATE_ROLES_PER_PROVIDER: usize = 256;
pub const MAX_ARTIFACT_FILES_PER_PACKAGE: usize = 128;
pub const MAX_ARTIFACT_FILE_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_ARTIFACT_TOTAL_BYTES_PER_PACKAGE: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_ARTIFACT_FILES_PER_INVENTORY: usize = 256;
pub const MAX_ARTIFACT_TOTAL_BYTES_PER_INVENTORY: u64 = 4 * 1024 * 1024 * 1024;
pub const MAX_RECOGNIZERS_PER_FORMAT: usize = 16;
pub const MAX_RULES_PER_RECOGNIZER: usize = 8;
pub const MAX_RECOGNITION_RULES_PER_INVENTORY: usize = 256;
pub const MAX_MAGIC_PATTERN_BYTES: usize = 64;
pub const MAX_MAGIC_OFFSET: u64 = 1024 * 1024;
pub const MAX_RECOGNITION_BYTES_PER_CANDIDATE: usize = 4096;
pub const MAX_DIRECTORY_ENTRIES_PER_CANDIDATE: usize = 64;
pub const MAX_ID_BYTES: usize = 96;
pub const MAX_RELATIVE_PATH_BYTES: usize = 512;
pub const MAX_PATH_COMPONENTS: usize = 24;
pub const MAX_PATH_COMPONENT_BYTES: usize = 128;
pub const MAX_EXTENSION_BYTES: usize = 24;
pub const MAX_ENTRY_NAME_FRAGMENT_BYTES: usize = 64;
pub const MAX_ENTRY_NAME_AFFIX_BYTES: usize = 128;
pub const MAX_LAUNCH_NONCE_BYTES: usize = 96;
pub const MAX_PROCESS_EPOCH_BYTES: usize = 96;
pub const MAX_SOURCE_PATH_BYTES: usize = 4096;
pub const MAX_REMOTE_ENDPOINT_BYTES: usize = 2048;
pub const MAX_REMOTE_LOCATION_BYTES: usize = 1024;
pub const MAX_DIAGNOSTICS: usize = 64;
pub const MAX_CAPABILITY_DIRECTORY_BYTES: usize = 1024 * 1024;
pub const MAX_FUNCTION_IMPLEMENTATIONS: usize = 512;
pub const MAX_FRONTEND_SEMANTIC_INPUTS_PER_FORMAT: usize = 16;
pub const MAX_STARTUP_FRAME_BYTES: usize = 256 * 1024;
pub const PACKAGE_VERIFICATION_TIMEOUT_MILLIS: u64 = 30_000;
pub const STARTUP_HELLO_TIMEOUT_MILLIS: u64 = 5_000;
pub const STARTUP_SHUTDOWN_TIMEOUT_MILLIS: u64 = 2_000;
pub const CAPABILITY_DIRECTORY_SCHEMA_V1: &str = "prisena-format-capability-directory-v1";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartupAdmissionPolicyV1 {
    pub max_inventory_bytes: u64,
    pub max_manifest_bytes: u64,
    pub max_selected_packages: usize,
    pub max_formats: usize,
    pub max_functions: usize,
    pub max_formats_per_provider: usize,
    pub max_functions_per_format: usize,
    pub max_build_groups_per_provider: usize,
    pub max_private_roles_per_provider: usize,
    pub max_artifact_files_per_package: usize,
    pub max_artifact_file_bytes: u64,
    pub max_artifact_total_bytes_per_package: u64,
    pub max_artifact_files_per_inventory: usize,
    pub max_artifact_total_bytes_per_inventory: u64,
    pub max_recognizers_per_format: usize,
    pub max_rules_per_recognizer: usize,
    pub max_recognition_rules_per_inventory: usize,
    pub max_magic_pattern_bytes: usize,
    pub max_magic_offset: u64,
    pub max_recognition_bytes_per_candidate: usize,
    pub max_directory_entries_per_candidate: usize,
    pub max_id_bytes: usize,
    pub max_relative_path_bytes: usize,
    pub max_path_components: usize,
    pub max_path_component_bytes: usize,
    pub max_extension_bytes: usize,
    pub max_entry_name_fragment_bytes: usize,
    pub max_entry_name_affix_bytes: usize,
    pub max_launch_nonce_bytes: usize,
    pub max_process_epoch_bytes: usize,
    pub max_diagnostic_subject_bytes: usize,
    pub max_worker_display_name_bytes: usize,
    pub max_diagnostics: usize,
    pub max_capability_directory_bytes: usize,
    pub max_function_implementations: usize,
    pub max_frontend_semantic_inputs_per_format: usize,
    pub sha256_hex_length: usize,
    pub max_startup_frame_bytes: usize,
    pub package_verification_timeout_millis: u64,
    pub startup_hello_timeout_millis: u64,
    pub startup_shutdown_timeout_millis: u64,
}

pub const fn managed_startup_admission_policy_v1() -> StartupAdmissionPolicyV1 {
    StartupAdmissionPolicyV1 {
        max_inventory_bytes: MAX_INVENTORY_BYTES,
        max_manifest_bytes: MAX_MANIFEST_BYTES,
        max_selected_packages: MAX_SELECTED_PACKAGES,
        max_formats: MAX_FORMATS,
        max_functions: MAX_FUNCTIONS,
        max_formats_per_provider: MAX_FORMATS_PER_PROVIDER,
        max_functions_per_format: MAX_FUNCTIONS_PER_FORMAT,
        max_build_groups_per_provider: MAX_BUILD_GROUPS_PER_PROVIDER,
        max_private_roles_per_provider: MAX_PRIVATE_ROLES_PER_PROVIDER,
        max_artifact_files_per_package: MAX_ARTIFACT_FILES_PER_PACKAGE,
        max_artifact_file_bytes: MAX_ARTIFACT_FILE_BYTES,
        max_artifact_total_bytes_per_package: MAX_ARTIFACT_TOTAL_BYTES_PER_PACKAGE,
        max_artifact_files_per_inventory: MAX_ARTIFACT_FILES_PER_INVENTORY,
        max_artifact_total_bytes_per_inventory: MAX_ARTIFACT_TOTAL_BYTES_PER_INVENTORY,
        max_recognizers_per_format: MAX_RECOGNIZERS_PER_FORMAT,
        max_rules_per_recognizer: MAX_RULES_PER_RECOGNIZER,
        max_recognition_rules_per_inventory: MAX_RECOGNITION_RULES_PER_INVENTORY,
        max_magic_pattern_bytes: MAX_MAGIC_PATTERN_BYTES,
        max_magic_offset: MAX_MAGIC_OFFSET,
        max_recognition_bytes_per_candidate: MAX_RECOGNITION_BYTES_PER_CANDIDATE,
        max_directory_entries_per_candidate: MAX_DIRECTORY_ENTRIES_PER_CANDIDATE,
        max_id_bytes: MAX_ID_BYTES,
        max_relative_path_bytes: MAX_RELATIVE_PATH_BYTES,
        max_path_components: MAX_PATH_COMPONENTS,
        max_path_component_bytes: MAX_PATH_COMPONENT_BYTES,
        max_extension_bytes: MAX_EXTENSION_BYTES,
        max_entry_name_fragment_bytes: MAX_ENTRY_NAME_FRAGMENT_BYTES,
        max_entry_name_affix_bytes: MAX_ENTRY_NAME_AFFIX_BYTES,
        max_launch_nonce_bytes: MAX_LAUNCH_NONCE_BYTES,
        max_process_epoch_bytes: MAX_PROCESS_EPOCH_BYTES,
        max_diagnostic_subject_bytes: MAX_DIAGNOSTIC_SUBJECT_BYTES,
        max_worker_display_name_bytes: MAX_WORKER_DISPLAY_NAME_BYTES,
        max_diagnostics: MAX_DIAGNOSTICS,
        max_capability_directory_bytes: MAX_CAPABILITY_DIRECTORY_BYTES,
        max_function_implementations: MAX_FUNCTION_IMPLEMENTATIONS,
        max_frontend_semantic_inputs_per_format: MAX_FRONTEND_SEMANTIC_INPUTS_PER_FORMAT,
        sha256_hex_length: SHA256_HEX_LENGTH,
        max_startup_frame_bytes: MAX_STARTUP_FRAME_BYTES,
        package_verification_timeout_millis: PACKAGE_VERIFICATION_TIMEOUT_MILLIS,
        startup_hello_timeout_millis: STARTUP_HELLO_TIMEOUT_MILLIS,
        startup_shutdown_timeout_millis: STARTUP_SHUTDOWN_TIMEOUT_MILLIS,
    }
}

/// A lowercase SHA-256 value on the wire. The host validates its exact grammar.
#[derive(
    Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct Sha256Digest(pub String);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartupContractIdentity {
    pub startup_contract_version: String,
    pub startup_contract_digest_sha256: Sha256Digest,
}

/// Identity of selected bytes, deliberately separate from compatibility.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArtifactIdentity {
    pub manifest_sha256: Sha256Digest,
    pub content_sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlatformIdentity {
    pub operating_system: String,
    pub architecture: String,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum FormatFunctionDecisionKind {
    Available,
    NotSelected,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatFunctionDecision {
    pub function_id: String,
    pub owner_format_id: String,
    pub decision: FormatFunctionDecisionKind,
}

/// The only format-selection value exposed to a frontend realm.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartupAdmissionEnvelope {
    pub startup_contract: StartupContractIdentity,
    pub function_catalog_sha256: Sha256Digest,
    pub functions: Vec<FormatFunctionDecision>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "camelCase", deny_unknown_fields)]
pub enum StartupAdmissionState {
    Ready {
        snapshot: StartupAdmissionEnvelope,
    },
    Blocked {
        diagnostics: Vec<StartupAdmissionDiagnostic>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartupAdmissionDiagnostic {
    pub code: StartupAdmissionDiagnosticCode,
    /// Safe ASCII context matching `[A-Za-z0-9][A-Za-z0-9._+-]{0,95}` without
    /// `..`. It never contains an absolute or relative filesystem path.
    pub subject: String,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum StartupAdmissionDiagnosticCode {
    InvalidInventoryLocation,
    InventoryUnavailable,
    InventorySymlink,
    InventoryTooLarge,
    InventoryChanged,
    InvalidInventory,
    InventorySchemaMismatch,
    InventoryBoundsExceeded,
    InvalidManifestPath,
    DuplicateManifestPath,
    ManifestUnavailable,
    ManifestSymlink,
    ManifestTooLarge,
    ManifestChanged,
    ManifestIdentityMismatch,
    InvalidManifest,
    ManifestSchemaMismatch,
    PackageVerificationTimeout,
    InvalidIdentifier,
    InvalidDigest,
    InvalidArtifactPath,
    ArtifactUnavailable,
    ArtifactSymlink,
    ArtifactTypeMismatch,
    ArtifactSizeMismatch,
    ArtifactIdentityMismatch,
    ArtifactBoundsExceeded,
    MissingWorkerArtifact,
    DuplicateArtifactPath,
    DuplicateArtifactId,
    StartupContractMismatch,
    FunctionCatalogMismatch,
    PlatformMismatch,
    DuplicatePackage,
    DuplicateWorkerGroup,
    DuplicateFormatOwner,
    DuplicateFunctionOwner,
    UnknownFormat,
    UnknownFunction,
    FunctionOwnerMismatch,
    FunctionNotProvided,
    EmptyFunctionSelection,
    IncompleteFunctionClosure,
    CrossProviderRequirement,
    MissingBuildGroup,
    MissingPrivateRole,
    MissingRequiredArtifact,
    InvalidBuildGroup,
    InvalidSourceMode,
    InvalidRecognitionRule,
    RecognitionBoundsExceeded,
    MissingRecognitionRule,
    WorkerLaunchFailed,
    WorkerHelloTimeout,
    WorkerProtocolFailure,
    WorkerIdentityMismatch,
    WorkerShutdownFailure,
}

/// Host-selected inventory. Directories not named here are not candidates.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginInventoryV1 {
    pub schema_version: String,
    pub startup_contract: StartupContractIdentity,
    pub function_catalog_sha256: Sha256Digest,
    pub packages: Vec<SelectedPackageV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectedPackageV1 {
    /// Trusted fixed-inventory identity. It remains usable when the manifest is
    /// missing or rejected and is never supplied by package bytes.
    pub entry_id: String,
    /// Trusted bounded presentation text. Native projections never borrow a
    /// rejected manifest's package or worker-group name.
    pub display_name: String,
    pub launch_policy: WorkerLaunchPolicyV1,
    pub manifest_path: String,
    pub expected_artifact: ArtifactIdentity,
    pub selected_functions: Vec<String>,
    /// Trusted ownership and fixed-bound facts for a selected Worker package.
    /// The availability supervisor validates this declaration without reading
    /// package bytes, then requires complete package verification to reproduce
    /// it exactly before the entry can launch or publish capabilities.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_worker: Option<SelectedWorkerDeclarationV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectedWorkerDeclarationV1 {
    pub package_id: String,
    pub worker_group_id: String,
    pub format_ids: Vec<String>,
    pub inspection_target_kinds: Vec<InspectionTargetKindV1>,
    pub provided_function_ids: Vec<String>,
    pub operations: Vec<SelectedWorkerOperationV1>,
    /// Trusted root-relative artifact ownership. The host validates this list
    /// before reading any package manifest so path and case-fold collisions
    /// cannot be hidden in unavailable or rejected package bytes.
    pub artifact_paths: Vec<String>,
    pub artifact_file_count: usize,
    /// Decimal total byte length. A string preserves exact `u64` semantics in
    /// JSON and keeps aggregate admission independent from package I/O.
    pub artifact_total_bytes: String,
    pub recognition_rule_count: usize,
    pub recognition_magic_bytes: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectedWorkerOperationV1 {
    pub operation_key: String,
    pub function_id: String,
    pub class: OperationClassV1,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum WorkerLaunchPolicyV1 {
    Eager,
    Lazy,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum WorkerAvailabilityStatusV1 {
    Checking,
    NotStarted,
    Starting,
    Ready,
    Failed,
    Stopping,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum WorkerRecoveryStateV1 {
    None,
    CleanupPending,
    Retryable,
    RepairRequired,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum CapabilityDirectoryRootStatusV1 {
    Ready,
    Failed,
    Stopping,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilityDirectoryRootV1 {
    pub status: CapabilityDirectoryRootStatusV1,
    pub startup_contract: StartupContractIdentity,
    pub function_catalog_sha256: Sha256Digest,
    pub diagnostics: Vec<StartupAdmissionDiagnostic>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerCapabilityEntryV1 {
    pub entry_reference: String,
    pub entry_id: String,
    pub display_name: String,
    /// Decimal monotonic value scoped to this fixed entry.
    pub state_revision: String,
    pub launch_policy: WorkerLaunchPolicyV1,
    pub status: WorkerAvailabilityStatusV1,
    pub recovery: WorkerRecoveryStateV1,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub epoch_reference: Option<String>,
    /// Trusted inventory expectations remain present even when package bytes
    /// are rejected.
    pub expected_function_ids: Vec<String>,
    /// These values exist only after complete package verification.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified_package_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified_worker_group_id: Option<String>,
    pub verified_format_ids: Vec<String>,
    pub verified_function_ids: Vec<String>,
    pub diagnostics: Vec<StartupAdmissionDiagnostic>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QualifiedFunctionImplementationV1 {
    pub entry_reference: String,
    pub worker_group_id: String,
    pub operation_key: String,
    pub function_id: String,
    pub class: OperationClassV1,
    pub operation_contract: OperationContractIdentity,
    pub request_schema_sha256: Sha256Digest,
    pub response_schema_sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatCapabilityDirectoryV1 {
    pub schema_version: String,
    pub stream_id: String,
    /// Decimal monotonic process-lifetime value.
    pub revision: String,
    pub root: CapabilityDirectoryRootV1,
    pub workers: Vec<WorkerCapabilityEntryV1>,
    pub implementations: Vec<QualifiedFunctionImplementationV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilityDirectoryInvalidationV1 {
    pub stream_id: String,
    pub revision: String,
}

/// One package currently contains one worker group and one or more top-level
/// format contributions. Package and format cardinality are distinct.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatPackageManifestV1 {
    pub schema_version: String,
    pub package_id: String,
    pub startup_contract: StartupContractIdentity,
    pub platform: PlatformIdentity,
    pub provider: FormatProviderV1,
    pub artifact_files: Vec<ArtifactFileDeclarationV1>,
    pub formats: Vec<FormatContributionV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FormatProviderV1 {
    WorkerGroup {
        worker_group_id: String,
        build_groups: Vec<CoarseBuildGroup>,
        compiled_private_roles: Vec<String>,
        executable_path: String,
    },
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum CoarseBuildGroupKind {
    Inspect,
    Query,
    Generate,
}

#[derive(
    Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CoarseBuildGroup {
    pub format_id: String,
    pub kind: CoarseBuildGroupKind,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum SourceMode {
    LocalFd,
    RemoteProxy,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatContributionV1 {
    pub format_id: String,
    pub frontend_contract_sha256: Sha256Digest,
    pub provided_functions: Vec<String>,
    pub source_modes: Vec<SourceMode>,
    pub recognizers: Vec<RecognizerDeclarationV1>,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum ArtifactFileRole {
    Worker,
    Helper,
    PrivateSchema,
    Resource,
    Notice,
    Provenance,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArtifactFileDeclarationV1 {
    pub artifact_id: String,
    pub role: ArtifactFileRole,
    pub path: String,
    /// Decimal byte length. A string preserves exact `u64` semantics in JSON.
    pub bytes: String,
    /// Four octal permission digits, included in Artifact Identity.
    pub unix_mode: String,
    pub sha256: Sha256Digest,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RecognitionCandidateKind {
    File,
    Directory,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum DirectoryMarkerKind {
    File,
    Directory,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum DirectoryEntryBody {
    Any,
    Decimal,
}

/// Every rule in `all` must match; multiple recognizers for one format are ORed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecognizerDeclarationV1 {
    pub candidate_kind: RecognitionCandidateKind,
    pub all: Vec<RecognitionRuleV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum RecognitionRuleV1 {
    Extension {
        extension: String,
    },
    StartMagic {
        offset: u64,
        bytes_hex: String,
    },
    EndMagic {
        offset_from_end: u64,
        bytes_hex: String,
    },
    DirectoryMarker {
        path: String,
        marker_kind: DirectoryMarkerKind,
    },
    DirectoryEntryName {
        directory_path: String,
        entry_kind: DirectoryMarkerKind,
        prefix: String,
        suffix: String,
        body: DirectoryEntryBody,
    },
}

/// The host and generated frontend consume this one catalog declaration. Its
/// digest deliberately covers only public ownership, hard closure and coarse
/// build grouping; private TSX implementation bytes have a per-format identity.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FunctionCatalogV1 {
    pub schema_version: String,
    pub formats: Vec<FormatCatalogEntryV1>,
    pub functions: Vec<FunctionCatalogEntryV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatCatalogEntryV1 {
    pub format_id: String,
    pub recognition_function_id: String,
    pub frontend_contract_sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FunctionCatalogEntryV1 {
    pub function_id: String,
    pub owner_format_id: String,
    pub requires: Vec<String>,
    pub build_group: CoarseBuildGroupKind,
    pub uses: Vec<String>,
    pub required_artifacts: Vec<RequiredArtifactV1>,
}

#[derive(
    Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequiredArtifactV1 {
    pub artifact_id: String,
    pub role: ArtifactFileRole,
}

/// Startup-only worker negotiation. It proves package/startup cohort identity;
/// it is not the later Open/Query wire SDK compatibility contract.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerStartupHelloV1 {
    pub startup_contract: StartupContractIdentity,
    pub function_catalog_sha256: Sha256Digest,
    pub artifact: ArtifactIdentity,
    pub worker_group_id: String,
    pub format_ids: Vec<String>,
    pub provided_functions: Vec<String>,
    pub selected_function_ids: Vec<String>,
    pub compiled_private_roles: Vec<String>,
    pub build_groups: Vec<CoarseBuildGroup>,
    pub launch_nonce: String,
    pub process_epoch: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerStartupRequestV1 {
    pub startup_contract: StartupContractIdentity,
    pub function_catalog_sha256: Sha256Digest,
    pub artifact: ArtifactIdentity,
    pub worker_group_id: String,
    pub format_ids: Vec<String>,
    pub provided_functions: Vec<String>,
    pub selected_function_ids: Vec<String>,
    pub compiled_private_roles: Vec<String>,
    pub build_groups: Vec<CoarseBuildGroup>,
    pub launch_nonce: String,
    pub process_epoch: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerStartupShutdownV1 {
    pub launch_nonce: String,
    pub process_epoch: String,
    pub shutdown_nonce: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerStartupStoppedV1 {
    pub launch_nonce: String,
    pub process_epoch: String,
    pub shutdown_nonce: String,
    pub clean: bool,
}

pub const FUNCTION_CATALOG_SCHEMA_V1: &str = "prisena-format-function-catalog-v1";

pub fn managed_function_catalog_v1() -> FunctionCatalogV1 {
    let avro_frontend = frontend_contract("avro", AVRO_FRONTEND_CONTRACT_REVISION_V1).digest_sha256;
    let csv_frontend = frontend_contract("csv", CSV_FRONTEND_CONTRACT_REVISION_V1).digest_sha256;
    let orc_frontend = frontend_contract("orc", ORC_FRONTEND_CONTRACT_REVISION_V1).digest_sha256;
    let parquet_frontend =
        frontend_contract("parquet", PARQUET_FRONTEND_CONTRACT_REVISION_V1).digest_sha256;
    let paimon_frontend =
        frontend_contract("paimon", PAIMON_FRONTEND_CONTRACT_REVISION_V1).digest_sha256;
    let iceberg_frontend =
        frontend_contract("iceberg", ICEBERG_FRONTEND_CONTRACT_REVISION_V1).digest_sha256;
    let delta_frontend =
        frontend_contract("delta", DELTA_FRONTEND_CONTRACT_REVISION_V1).digest_sha256;
    let hudi_frontend = frontend_contract("hudi", HUDI_FRONTEND_CONTRACT_REVISION_V1).digest_sha256;
    let formats = vec![
        FormatCatalogEntryV1 {
            format_id: "avro".into(),
            recognition_function_id: "avro.recognize".into(),
            frontend_contract_sha256: avro_frontend,
        },
        FormatCatalogEntryV1 {
            format_id: "csv".into(),
            recognition_function_id: "csv.recognize".into(),
            frontend_contract_sha256: csv_frontend,
        },
        FormatCatalogEntryV1 {
            format_id: "delta".into(),
            recognition_function_id: "delta.recognize".into(),
            frontend_contract_sha256: delta_frontend,
        },
        FormatCatalogEntryV1 {
            format_id: "hudi".into(),
            recognition_function_id: "hudi.recognize".into(),
            frontend_contract_sha256: hudi_frontend,
        },
        FormatCatalogEntryV1 {
            format_id: "iceberg".into(),
            recognition_function_id: "iceberg.recognize".into(),
            frontend_contract_sha256: iceberg_frontend,
        },
        FormatCatalogEntryV1 {
            format_id: "orc".into(),
            recognition_function_id: "orc.recognize".into(),
            frontend_contract_sha256: orc_frontend,
        },
        FormatCatalogEntryV1 {
            format_id: "paimon".into(),
            recognition_function_id: "paimon.recognize".into(),
            frontend_contract_sha256: paimon_frontend,
        },
        FormatCatalogEntryV1 {
            format_id: "parquet".into(),
            recognition_function_id: "parquet.recognize".into(),
            frontend_contract_sha256: parquet_frontend,
        },
    ];
    let mut functions = vec![
        function("avro.recognize", "avro", &[], CoarseBuildGroupKind::Inspect),
        function(
            "avro.open",
            "avro",
            &["avro.recognize"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "avro.header",
            "avro",
            &["avro.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "avro.schema",
            "avro",
            &["avro.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "avro.blocks",
            "avro",
            &["avro.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "avro.quick-look",
            "avro",
            &["avro.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "avro.preview",
            "avro",
            &["avro.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "avro.block-detail",
            "avro",
            &["avro.blocks"],
            CoarseBuildGroupKind::Inspect,
        ),
        function("avro.query", "avro", &[], CoarseBuildGroupKind::Query),
        function("avro.generate", "avro", &[], CoarseBuildGroupKind::Generate),
        function("csv.recognize", "csv", &[], CoarseBuildGroupKind::Inspect),
        function(
            "csv.open",
            "csv",
            &["csv.recognize"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "csv.contract",
            "csv",
            &["csv.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "csv.quick-look",
            "csv",
            &["csv.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "csv.preview",
            "csv",
            &["csv.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function("csv.query", "csv", &[], CoarseBuildGroupKind::Query),
        function("csv.generate", "csv", &[], CoarseBuildGroupKind::Generate),
        function(
            "delta.recognize",
            "delta",
            &[],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "delta.open",
            "delta",
            &["delta.recognize"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "delta.revision",
            "delta",
            &["delta.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "delta.log",
            "delta",
            &["delta.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "delta.files",
            "delta",
            &["delta.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "delta.change-data",
            "delta",
            &["delta.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "delta.tombstones",
            "delta",
            &["delta.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "delta.provider-inventory",
            "delta",
            &["delta.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "delta.quick-look",
            "delta",
            &["delta.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function("delta.query", "delta", &[], CoarseBuildGroupKind::Query),
        function(
            "delta.generate",
            "delta",
            &[],
            CoarseBuildGroupKind::Generate,
        ),
        function(
            "delta.child.parquet.structure",
            "delta",
            &["delta.files"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "delta.child.parquet.preview",
            "delta",
            &["delta.child.parquet.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "delta.child.parquet.page-introspect",
            "delta",
            &["delta.child.parquet.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function("hudi.recognize", "hudi", &[], CoarseBuildGroupKind::Inspect),
        function(
            "hudi.open",
            "hudi",
            &["hudi.recognize"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "hudi.instant",
            "hudi",
            &["hudi.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "hudi.timeline",
            "hudi",
            &["hudi.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "hudi.layout",
            "hudi",
            &["hudi.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "hudi.artifacts",
            "hudi",
            &["hudi.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "hudi.raw-values",
            "hudi",
            &["hudi.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "hudi.provider-inventory",
            "hudi",
            &["hudi.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "hudi.quick-look",
            "hudi",
            &["hudi.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function("hudi.query", "hudi", &[], CoarseBuildGroupKind::Query),
        function("hudi.generate", "hudi", &[], CoarseBuildGroupKind::Generate),
        function(
            "hudi.child.parquet.structure",
            "hudi",
            &["hudi.artifacts"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "hudi.child.parquet.preview",
            "hudi",
            &["hudi.child.parquet.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "hudi.child.parquet.page-introspect",
            "hudi",
            &["hudi.child.parquet.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.recognize",
            "iceberg",
            &[],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.open",
            "iceberg",
            &["iceberg.recognize"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.snapshot",
            "iceberg",
            &["iceberg.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.schema",
            "iceberg",
            &["iceberg.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.partition-specs",
            "iceberg",
            &["iceberg.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.sort-orders",
            "iceberg",
            &["iceberg.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.manifests",
            "iceberg",
            &["iceberg.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.files",
            "iceberg",
            &["iceberg.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.retained-values",
            "iceberg",
            &["iceberg.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.quick-look",
            "iceberg",
            &["iceberg.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function("iceberg.query", "iceberg", &[], CoarseBuildGroupKind::Query),
        function(
            "iceberg.generate",
            "iceberg",
            &[],
            CoarseBuildGroupKind::Generate,
        ),
        function(
            "iceberg.child.parquet.structure",
            "iceberg",
            &["iceberg.files"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.child.parquet.preview",
            "iceberg",
            &["iceberg.child.parquet.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.child.parquet.page-introspect",
            "iceberg",
            &["iceberg.child.parquet.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.child.orc.structure",
            "iceberg",
            &["iceberg.files"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.child.orc.preview",
            "iceberg",
            &["iceberg.child.orc.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.child.orc.stream-introspect",
            "iceberg",
            &["iceberg.child.orc.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.child.avro.structure",
            "iceberg",
            &["iceberg.files"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.child.avro.preview",
            "iceberg",
            &["iceberg.child.avro.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "iceberg.child.avro.block-detail",
            "iceberg",
            &["iceberg.child.avro.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function("orc.recognize", "orc", &[], CoarseBuildGroupKind::Inspect),
        function(
            "orc.open",
            "orc",
            &["orc.recognize"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "orc.schema",
            "orc",
            &["orc.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "orc.stripes",
            "orc",
            &["orc.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "orc.streams",
            "orc",
            &["orc.stripes"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "orc.quick-look",
            "orc",
            &["orc.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "orc.preview",
            "orc",
            &["orc.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "orc.stream-introspect",
            "orc",
            &["orc.streams"],
            CoarseBuildGroupKind::Inspect,
        ),
        function("orc.query", "orc", &[], CoarseBuildGroupKind::Query),
        function("orc.generate", "orc", &[], CoarseBuildGroupKind::Generate),
        function(
            "parquet.recognize",
            "parquet",
            &[],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "parquet.open",
            "parquet",
            &["parquet.recognize"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "parquet.schema",
            "parquet",
            &["parquet.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "parquet.row-groups",
            "parquet",
            &["parquet.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "parquet.column-chunks",
            "parquet",
            &["parquet.row-groups"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "parquet.pages",
            "parquet",
            &["parquet.column-chunks"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "parquet.quick-look",
            "parquet",
            &["parquet.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "parquet.preview",
            "parquet",
            &["parquet.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "parquet.page-introspect",
            "parquet",
            &["parquet.pages"],
            CoarseBuildGroupKind::Inspect,
        ),
        function("parquet.query", "parquet", &[], CoarseBuildGroupKind::Query),
        function(
            "parquet.generate",
            "parquet",
            &[],
            CoarseBuildGroupKind::Generate,
        ),
        function(
            "paimon.recognize",
            "paimon",
            &[],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.open",
            "paimon",
            &["paimon.recognize"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.snapshot",
            "paimon",
            &["paimon.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.schema",
            "paimon",
            &["paimon.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.manifests",
            "paimon",
            &["paimon.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.membership",
            "paimon",
            &["paimon.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.layout",
            "paimon",
            &["paimon.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.changelog",
            "paimon",
            &["paimon.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.indexes",
            "paimon",
            &["paimon.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.quick-look",
            "paimon",
            &["paimon.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.logical-preview",
            "paimon",
            &["paimon.open"],
            CoarseBuildGroupKind::Inspect,
        ),
        function("paimon.query", "paimon", &[], CoarseBuildGroupKind::Query),
        function(
            "paimon.generate",
            "paimon",
            &[],
            CoarseBuildGroupKind::Generate,
        ),
        function(
            "paimon.child.parquet.structure",
            "paimon",
            &["paimon.membership"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.child.parquet.preview",
            "paimon",
            &["paimon.child.parquet.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.child.parquet.page-introspect",
            "paimon",
            &["paimon.child.parquet.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.child.orc.structure",
            "paimon",
            &["paimon.membership"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.child.orc.preview",
            "paimon",
            &["paimon.child.orc.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.child.orc.stream-introspect",
            "paimon",
            &["paimon.child.orc.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.child.avro.structure",
            "paimon",
            &["paimon.membership"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.child.avro.preview",
            "paimon",
            &["paimon.child.avro.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
        function(
            "paimon.child.avro.block-detail",
            "paimon",
            &["paimon.child.avro.structure"],
            CoarseBuildGroupKind::Inspect,
        ),
    ];
    for function in &mut functions {
        function.uses = managed_private_uses(&function.function_id);
        if function.function_id == "orc.generate" {
            function.required_artifacts = vec![RequiredArtifactV1 {
                artifact_id: "generator.orc-native".into(),
                role: ArtifactFileRole::Helper,
            }];
        }
        if function.function_id == "hudi.generate" {
            function.required_artifacts = vec![RequiredArtifactV1 {
                artifact_id: "generator.hudi-jvm".into(),
                role: ArtifactFileRole::Helper,
            }];
        }
    }
    functions.sort_by(|left, right| left.function_id.cmp(&right.function_id));
    FunctionCatalogV1 {
        schema_version: FUNCTION_CATALOG_SCHEMA_V1.into(),
        formats,
        functions,
    }
}

fn managed_private_uses(function_id: &str) -> Vec<String> {
    let roles: &[&str] = match function_id {
        "avro.recognize" => &["avro.recognizer"],
        "avro.query" => &["avro.reader", "shared.query-engine"],
        "avro.generate" => &["avro.writer"],
        value if value.starts_with("avro.") => &["avro.reader"],
        "csv.recognize" => &["csv.recognizer"],
        "csv.query" => &["csv.provider", "csv.reader", "shared.query-engine"],
        "csv.generate" => &["csv.writer"],
        value if value.starts_with("csv.") => &["csv.reader"],
        "delta.recognize" => &["delta.recognizer"],
        "delta.open" | "delta.query" => &[
            "delta.child.parquet-reader",
            "delta.provider",
            "delta.reader",
            "shared.query-engine",
        ],
        "delta.generate" => &["delta.data.parquet-writer", "delta.writer"],
        value if value.starts_with("delta.child.parquet.") => {
            &["delta.child.parquet-reader", "delta.reader"]
        }
        "delta.quick-look" => &["delta.quick-look-projector", "delta.reader"],
        value if value.starts_with("delta.") => &["delta.reader"],
        "hudi.recognize" => &["hudi.recognizer"],
        "hudi.open" | "hudi.query" => &[
            "hudi.child.parquet-reader",
            "hudi.log-reader",
            "hudi.provider",
            "hudi.reader",
            "shared.query-engine",
        ],
        "hudi.generate" => &["hudi.helper-client", "hudi.tpch", "hudi.writer"],
        value if value.starts_with("hudi.child.parquet.") => {
            &["hudi.child.parquet-reader", "hudi.reader"]
        }
        "hudi.quick-look" => &["hudi.quick-look-projector", "hudi.reader"],
        value if value.starts_with("hudi.") => &["hudi.reader"],
        "iceberg.recognize" => &["iceberg.recognizer"],
        "iceberg.open" | "iceberg.query" => &[
            "iceberg.child.avro-reader",
            "iceberg.child.orc-reader",
            "iceberg.child.parquet-reader",
            "iceberg.provider",
            "iceberg.reader",
            "shared.query-engine",
        ],
        "iceberg.generate" => &["iceberg.data.parquet-writer", "iceberg.writer"],
        value if value.starts_with("iceberg.child.parquet.") => {
            &["iceberg.child.parquet-reader", "iceberg.reader"]
        }
        value if value.starts_with("iceberg.child.orc.") => {
            &["iceberg.child.orc-reader", "iceberg.reader"]
        }
        value if value.starts_with("iceberg.child.avro.") => {
            &["iceberg.child.avro-reader", "iceberg.reader"]
        }
        "iceberg.quick-look" => &["iceberg.quick-look-projector", "iceberg.reader"],
        value if value.starts_with("iceberg.") => &["iceberg.reader"],
        "orc.recognize" => &["orc.recognizer"],
        "orc.query" => &["orc.provider", "orc.reader", "shared.query-engine"],
        "orc.generate" => &["orc.helper-client", "orc.tpch", "orc.writer"],
        value if value.starts_with("orc.") => &["orc.reader"],
        "parquet.recognize" => &["parquet.recognizer"],
        "parquet.query" => &["parquet.reader", "shared.query-engine"],
        "parquet.generate" => &["parquet.writer"],
        value if value.starts_with("parquet.") => &["parquet.reader"],
        "paimon.recognize" => &["paimon.recognizer"],
        "paimon.open" => &[
            "paimon.child.avro-reader",
            "paimon.child.orc-reader",
            "paimon.child.parquet-reader",
            "paimon.provider",
            "paimon.reader",
            "shared.query-engine",
        ],
        "paimon.logical-preview" => &["paimon.provider", "paimon.reader"],
        "paimon.query" => &[
            "paimon.child.avro-reader",
            "paimon.child.orc-reader",
            "paimon.child.parquet-reader",
            "paimon.provider",
            "paimon.reader",
            "shared.query-engine",
        ],
        "paimon.generate" => &["paimon.data.parquet-writer", "paimon.writer"],
        value if value.starts_with("paimon.child.parquet.") => {
            &["paimon.child.parquet-reader", "paimon.reader"]
        }
        value if value.starts_with("paimon.child.orc.") => {
            &["paimon.child.orc-reader", "paimon.reader"]
        }
        value if value.starts_with("paimon.child.avro.") => {
            &["paimon.child.avro-reader", "paimon.reader"]
        }
        "paimon.quick-look" => &["paimon.quick-look-projector", "paimon.reader"],
        value if value.starts_with("paimon.") => &["paimon.reader"],
        _ => &[],
    };
    let mut roles = roles
        .iter()
        .map(|role| (*role).to_owned())
        .collect::<Vec<_>>();
    roles.sort();
    roles
}

pub fn managed_function_catalog_sha256() -> Sha256Digest {
    function_catalog_sha256(&managed_function_catalog_v1())
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FrontendContractIdentity {
    pub format_id: String,
    pub semantic_inputs: Vec<NamedSemanticRevision>,
    pub digest_sha256: Sha256Digest,
}

pub fn managed_frontend_contracts_v1() -> Vec<FrontendContractIdentity> {
    vec![
        frontend_contract("avro", AVRO_FRONTEND_CONTRACT_REVISION_V1),
        frontend_contract("csv", CSV_FRONTEND_CONTRACT_REVISION_V1),
        frontend_contract("delta", DELTA_FRONTEND_CONTRACT_REVISION_V1),
        frontend_contract("hudi", HUDI_FRONTEND_CONTRACT_REVISION_V1),
        frontend_contract("iceberg", ICEBERG_FRONTEND_CONTRACT_REVISION_V1),
        frontend_contract("orc", ORC_FRONTEND_CONTRACT_REVISION_V1),
        frontend_contract("paimon", PAIMON_FRONTEND_CONTRACT_REVISION_V1),
        frontend_contract("parquet", PARQUET_FRONTEND_CONTRACT_REVISION_V1),
    ]
}

fn frontend_contract(format_id: &str, revision: &str) -> FrontendContractIdentity {
    let files: &[(&str, &[u8])] = match format_id {
        "avro" => &[
            (
                "src/components/avro/AvroStructureViews.tsx",
                include_bytes!("../../../src/components/avro/AvroStructureViews.tsx"),
            ),
            (
                "src/components/avro/quickLookAvro.ts",
                include_bytes!("../../../src/components/avro/quickLookAvro.ts"),
            ),
        ],
        "csv" => &[
            (
                "src/components/csv/CsvStructureViews.tsx",
                include_bytes!("../../../src/components/csv/CsvStructureViews.tsx"),
            ),
            (
                "src/components/csv/quickLookCsv.ts",
                include_bytes!("../../../src/components/csv/quickLookCsv.ts"),
            ),
        ],
        "delta" => &[
            (
                "src/components/delta/DeltaStructureViews.tsx",
                include_bytes!("../../../src/components/delta/DeltaStructureViews.tsx"),
            ),
            (
                "src/components/delta/quickLookDelta.ts",
                include_bytes!("../../../src/components/delta/quickLookDelta.ts"),
            ),
        ],
        "hudi" => &[
            (
                "src/components/hudi/HudiStructureViews.tsx",
                include_bytes!("../../../src/components/hudi/HudiStructureViews.tsx"),
            ),
            (
                "src/components/hudi/quickLookHudi.ts",
                include_bytes!("../../../src/components/hudi/quickLookHudi.ts"),
            ),
        ],
        "iceberg" => &[
            (
                "src/components/iceberg/IcebergStructureViews.tsx",
                include_bytes!("../../../src/components/iceberg/IcebergStructureViews.tsx"),
            ),
            (
                "src/components/iceberg/quickLookIceberg.ts",
                include_bytes!("../../../src/components/iceberg/quickLookIceberg.ts"),
            ),
        ],
        "orc" => &[
            (
                "src/components/orc/OrcStructureViews.tsx",
                include_bytes!("../../../src/components/orc/OrcStructureViews.tsx"),
            ),
            (
                "src/components/orc/quickLookOrc.ts",
                include_bytes!("../../../src/components/orc/quickLookOrc.ts"),
            ),
        ],
        "parquet" => &[
            (
                "src/formats/frontend/parquet.ts",
                include_bytes!("../../../src/formats/frontend/parquet.ts"),
            ),
            (
                "src/components/parquet/quickLookParquet.ts",
                include_bytes!("../../../src/components/parquet/quickLookParquet.ts"),
            ),
        ],
        "paimon" => &[
            (
                "src/formats/frontend/paimon.ts",
                include_bytes!("../../../src/formats/frontend/paimon.ts"),
            ),
            (
                "src/components/paimon/quickLookPaimon.ts",
                include_bytes!("../../../src/components/paimon/quickLookPaimon.ts"),
            ),
        ],
        _ => &[],
    };
    let mut semantic_inputs = vec![named_revision("module-contract", revision)];
    semantic_inputs.extend(
        files
            .iter()
            .map(|(path, bytes)| named_revision(path, &digest_bytes(bytes).0)),
    );
    semantic_inputs.sort_by(|left, right| left.name.cmp(&right.name));
    assert!(semantic_inputs.len() <= MAX_FRONTEND_SEMANTIC_INPUTS_PER_FORMAT);
    FrontendContractIdentity {
        format_id: format_id.into(),
        digest_sha256: frontend_contract_sha256(format_id, &semantic_inputs),
        semantic_inputs,
    }
}

fn frontend_contract_sha256(
    format_id: &str,
    semantic_inputs: &[NamedSemanticRevision],
) -> Sha256Digest {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Material<'a> {
        format_id: &'a str,
        semantic_inputs: &'a [NamedSemanticRevision],
    }
    digest_bytes(
        &serde_json::to_vec(&Material {
            format_id,
            semantic_inputs,
        })
        .expect("frontend semantic inputs are serializable"),
    )
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedStartupContractArtifactsV1 {
    pub canonical_schema_json: Vec<u8>,
    pub schema_sha256: Sha256Digest,
    pub semantic_revisions: Vec<NamedSemanticRevision>,
    pub startup_contract: StartupContractIdentity,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NamedSemanticRevision {
    pub name: String,
    pub revision: String,
}

pub fn managed_startup_contract_identity_v1(
    platform: &PlatformIdentity,
) -> StartupContractIdentity {
    managed_startup_contract_artifacts_v1(platform).startup_contract
}

pub fn managed_startup_contract_artifacts_v1(
    platform: &PlatformIdentity,
) -> ManagedStartupContractArtifactsV1 {
    startup_contract_artifacts_with_policy_v1(platform, managed_startup_admission_policy_v1())
}

fn startup_contract_artifacts_with_policy_v1(
    platform: &PlatformIdentity,
    policy: StartupAdmissionPolicyV1,
) -> ManagedStartupContractArtifactsV1 {
    #[derive(JsonSchema)]
    #[schemars(rename = "PrisenaFormatPluginStartupContractV1")]
    #[allow(dead_code)]
    struct ContractSchema {
        startup_admission: StartupAdmissionState,
        capability_directory: FormatCapabilityDirectoryV1,
        capability_directory_invalidation: CapabilityDirectoryInvalidationV1,
        inventory: PluginInventoryV1,
        package: FormatPackageManifestV1,
        function_catalog: FunctionCatalogV1,
        worker_startup_hello: WorkerStartupHelloV1,
        worker_startup_request: WorkerStartupRequestV1,
        worker_startup_shutdown: WorkerStartupShutdownV1,
        worker_startup_stopped: WorkerStartupStoppedV1,
        startup_policy: StartupAdmissionPolicyV1,
    }

    let schema = schemars::schema_for!(ContractSchema);
    let value = serde_json::to_value(schema).expect("contract schema is serializable");
    let canonical_schema_json = canonical_json_bytes(value);
    let schema_sha256 = digest_bytes(&canonical_schema_json);
    let mut semantic_revisions = vec![
        named_revision("artifact-identity", "v1"),
        named_revision("independent-worker-availability", "v1"),
        named_revision("revisioned-capability-directory", "v1"),
        named_revision("trusted-inventory-entry-identity", "v1"),
        named_revision("declarative-host-recognition", "v1"),
        named_revision("format-function-closure", "v1"),
        named_revision("local-fd-source-mode", "v1"),
        named_revision("remote-proxy-source-mode", "v1"),
        named_revision("startup-frame-u32be-strict-json", "v1"),
        named_revision("startup-macos-posix-spawn-cloexec-pgroup-unix-stream", "v1"),
        named_revision("startup-one-absolute-cohort-deadline", "v1"),
        named_revision("startup-retained-root-and-worker-rebind", "v1"),
        named_revision("startup-request-exact-hello-shared-deadline", "v1"),
        named_revision("startup-correlated-stopped-confirmed-reap", "v1"),
    ];
    for (name, bytes) in [
        (
            "src/formats/frontend/catalog.ts",
            include_bytes!("../../../src/formats/frontend/catalog.ts").as_slice(),
        ),
        (
            "src/formats/frontend/context.tsx",
            include_bytes!("../../../src/formats/frontend/context.tsx").as_slice(),
        ),
        (
            "src/formats/frontend/directory.ts",
            include_bytes!("../../../src/formats/frontend/directory.ts").as_slice(),
        ),
        (
            "src/formats/frontend/registry.ts",
            include_bytes!("../../../src/formats/frontend/registry.ts").as_slice(),
        ),
        (
            "src/formats/frontend/store.ts",
            include_bytes!("../../../src/formats/frontend/store.ts").as_slice(),
        ),
        (
            "src/formats/frontend/types.ts",
            include_bytes!("../../../src/formats/frontend/types.ts").as_slice(),
        ),
    ] {
        semantic_revisions.push(named_revision(name, &digest_bytes(bytes).0));
    }
    semantic_revisions.sort_by(|left, right| left.name.cmp(&right.name));
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct StartupContractDigestMaterial<'a> {
        startup_contract_version: &'a str,
        platform: &'a PlatformIdentity,
        policy: &'a StartupAdmissionPolicyV1,
        schema_sha256: &'a Sha256Digest,
        semantic_revisions: &'a [NamedSemanticRevision],
    }
    let material = serde_json::to_vec(&StartupContractDigestMaterial {
        startup_contract_version: STARTUP_CONTRACT_VERSION_V1,
        platform,
        policy: &policy,
        schema_sha256: &schema_sha256,
        semantic_revisions: &semantic_revisions,
    })
    .expect("contract digest material is serializable");
    let startup_contract = StartupContractIdentity {
        startup_contract_version: STARTUP_CONTRACT_VERSION_V1.into(),
        startup_contract_digest_sha256: digest_bytes(&material),
    };
    ManagedStartupContractArtifactsV1 {
        canonical_schema_json,
        schema_sha256,
        semantic_revisions,
        startup_contract,
    }
}

pub(crate) fn named_revision(name: &str, revision: &str) -> NamedSemanticRevision {
    NamedSemanticRevision {
        name: name.into(),
        revision: revision.into(),
    }
}

pub(crate) fn canonical_json_bytes(value: serde_json::Value) -> Vec<u8> {
    fn canonicalize(value: serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::Object(values) => {
                let mut entries = values.into_iter().collect::<Vec<_>>();
                entries.sort_by(|left, right| left.0.cmp(&right.0));
                serde_json::Value::Object(
                    entries
                        .into_iter()
                        .map(|(key, value)| (key, canonicalize(value)))
                        .collect(),
                )
            }
            serde_json::Value::Array(values) => {
                serde_json::Value::Array(values.into_iter().map(canonicalize).collect())
            }
            value => value,
        }
    }
    serde_json::to_vec(&canonicalize(value)).expect("canonical JSON value is serializable")
}

pub fn function_catalog_sha256(catalog: &FunctionCatalogV1) -> Sha256Digest {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct DigestMaterial {
        schema_version: String,
        formats: Vec<FormatCatalogEntryV1>,
        functions: Vec<FunctionCatalogEntryV1>,
    }
    let mut formats = catalog.formats.clone();
    formats.sort_by(|left, right| left.format_id.cmp(&right.format_id));
    let mut functions = catalog.functions.clone();
    for function in &mut functions {
        function.requires.sort();
        function.uses.sort();
        function.required_artifacts.sort();
    }
    functions.sort_by(|left, right| left.function_id.cmp(&right.function_id));
    let bytes = serde_json::to_vec(&DigestMaterial {
        schema_version: catalog.schema_version.clone(),
        formats,
        functions,
    })
    .expect("function catalog consists only of serializable values");
    digest_bytes(&bytes)
}

fn function(
    function_id: &str,
    owner_format_id: &str,
    requires: &[&str],
    build_group: CoarseBuildGroupKind,
) -> FunctionCatalogEntryV1 {
    FunctionCatalogEntryV1 {
        function_id: function_id.into(),
        owner_format_id: owner_format_id.into(),
        requires: requires.iter().map(|value| (*value).into()).collect(),
        build_group,
        uses: Vec::new(),
        required_artifacts: Vec::new(),
    }
}

pub(crate) fn digest_bytes(value: &[u8]) -> Sha256Digest {
    let digest = Sha256::digest(value);
    let mut text = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        write!(&mut text, "{byte:02x}").expect("writing to String cannot fail");
    }
    Sha256Digest(text)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn startup_envelope_rejects_unknown_fields() {
        let json = r#"{
          "startupContract":{"startupContractVersion":"v1","startupContractDigestSha256":"00"},
          "functionCatalogSha256":"00",
          "functions":[],
          "fallback":true
        }"#;
        assert!(serde_json::from_str::<StartupAdmissionEnvelope>(json).is_err());
    }

    #[test]
    fn inventory_and_rule_reject_unknown_fields() {
        let inventory = r#"{
          "schemaVersion":"prisena-format-inventory-v1",
          "startupContract":{"startupContractVersion":"v1","startupContractDigestSha256":"00"},
          "functionCatalogSha256":"00",
          "packages":[],
          "scancodes":true
        }"#;
        assert!(serde_json::from_str::<PluginInventoryV1>(inventory).is_err());

        let rule = r#"{"kind":"startMagic","offset":0,"bytesHex":"50415231","path":"x"}"#;
        assert!(serde_json::from_str::<RecognitionRuleV1>(rule).is_err());
        let case_sensitive =
            r#"{"kind":"extension","extension":".parquet","asciiCaseSensitive":true}"#;
        assert!(serde_json::from_str::<RecognitionRuleV1>(case_sensitive).is_err());
    }

    #[test]
    fn enum_struct_variant_fields_are_exactly_camel_case() {
        let provider = FormatProviderV1::WorkerGroup {
            worker_group_id: "core.formats".into(),
            build_groups: vec![CoarseBuildGroup {
                format_id: "parquet".into(),
                kind: CoarseBuildGroupKind::Inspect,
            }],
            compiled_private_roles: vec!["parquet.reader".into()],
            executable_path: "packages/core.formats/worker".into(),
        };
        let provider = serde_json::to_value(provider).unwrap();
        assert_eq!(provider["kind"], "workerGroup");
        assert_eq!(provider["workerGroupId"], "core.formats");
        assert_eq!(provider["executablePath"], "packages/core.formats/worker");
        assert!(provider["buildGroups"].is_array());
        assert!(provider["compiledPrivateRoles"].is_array());
        assert!(provider.get("worker_group_id").is_none());
        assert!(provider.get("executable_path").is_none());
        assert!(provider.get("build_groups").is_none());
        assert!(provider.get("compiled_private_roles").is_none());

        let rule = RecognitionRuleV1::DirectoryEntryName {
            directory_path: "schema".into(),
            entry_kind: DirectoryMarkerKind::File,
            prefix: "schema-".into(),
            suffix: String::new(),
            body: DirectoryEntryBody::Decimal,
        };
        let rule = serde_json::to_value(rule).unwrap();
        assert_eq!(rule["kind"], "directoryEntryName");
        assert_eq!(rule["directoryPath"], "schema");
        assert_eq!(rule["entryKind"], "file");
        assert!(rule.get("directory_path").is_none());
        assert!(rule.get("entry_kind").is_none());

        let magic = serde_json::to_value(RecognitionRuleV1::EndMagic {
            offset_from_end: 0,
            bytes_hex: "50415231".into(),
        })
        .unwrap();
        assert_eq!(magic["offsetFromEnd"], 0);
        assert_eq!(magic["bytesHex"], "50415231");
        assert!(magic.get("offset_from_end").is_none());
        assert!(magic.get("bytes_hex").is_none());

        let snake_provider = r#"{
          "kind":"workerGroup",
          "worker_group_id":"core.formats",
          "build_groups":[],
          "compiled_private_roles":[],
          "executable_path":"packages/core.formats/worker"
        }"#;
        assert!(serde_json::from_str::<FormatProviderV1>(snake_provider).is_err());
        let snake_rule = r#"{
          "kind":"directoryEntryName",
          "directory_path":"schema",
          "entry_kind":"file",
          "prefix":"schema-",
          "suffix":"",
          "body":"decimal"
        }"#;
        assert!(serde_json::from_str::<RecognitionRuleV1>(snake_rule).is_err());
    }

    #[test]
    fn generated_contract_schema_is_closed() {
        let schema = schemars::schema_for!(StartupAdmissionEnvelope);
        let json = serde_json::to_value(schema).unwrap();
        assert_eq!(json["additionalProperties"], false);
        assert!(json["definitions"]["FormatFunctionDecision"].is_object());
    }

    #[test]
    fn managed_catalog_is_sorted_unique_and_digest_covers_frontend_semantics() {
        let mut catalog = managed_function_catalog_v1();
        assert!(
            catalog
                .functions
                .windows(2)
                .all(|pair| pair[0].function_id < pair[1].function_id)
        );
        let baseline = function_catalog_sha256(&catalog);
        catalog.formats[0].frontend_contract_sha256 = Sha256Digest("f".repeat(64));
        assert_ne!(function_catalog_sha256(&catalog), baseline);
        catalog = managed_function_catalog_v1();
        catalog.functions[0].requires.push("paimon.open".into());
        assert_ne!(function_catalog_sha256(&catalog), baseline);
    }

    #[test]
    fn managed_startup_contract_and_frontend_identities_are_deterministic() {
        let platform = PlatformIdentity {
            operating_system: "macos".into(),
            architecture: "aarch64".into(),
        };
        assert_eq!(
            managed_startup_contract_artifacts_v1(&platform),
            managed_startup_contract_artifacts_v1(&platform)
        );
        let startup_contract = managed_startup_contract_identity_v1(&platform);
        assert_eq!(
            startup_contract.startup_contract_version,
            STARTUP_CONTRACT_VERSION_V1
        );
        assert_eq!(startup_contract.startup_contract_digest_sha256.0.len(), 64);
        let frontends = managed_frontend_contracts_v1();
        assert_eq!(frontends.len(), 8);
        assert_eq!(
            frontends
                .iter()
                .map(|frontend| &frontend.digest_sha256)
                .collect::<BTreeSet<_>>()
                .len(),
            frontends.len()
        );
        for frontend in &frontends {
            assert!(frontend.semantic_inputs.iter().all(|input| {
                !input.name.ends_with("/registry.ts") && !input.name.ends_with("/types.ts")
            }));
            assert!(frontend.semantic_inputs.iter().any(|input| {
                input.name.contains(&format!("/{}/", frontend.format_id))
                    || input.name.ends_with(&format!("/{}.ts", frontend.format_id))
            }));
        }
        let common_inputs = managed_startup_contract_artifacts_v1(&platform)
            .semantic_revisions
            .into_iter()
            .map(|input| input.name)
            .collect::<BTreeSet<_>>();
        assert!(common_inputs.contains("src/formats/frontend/catalog.ts"));
        assert!(common_inputs.contains("src/formats/frontend/directory.ts"));
        assert!(common_inputs.contains("src/formats/frontend/registry.ts"));
        assert!(common_inputs.contains("src/formats/frontend/store.ts"));
        assert!(common_inputs.contains("src/formats/frontend/types.ts"));
        assert!(frontends.iter().all(|frontend| {
            frontend.semantic_inputs.len() == 3
                && frontend
                    .semantic_inputs
                    .windows(2)
                    .all(|pair| pair[0].name < pair[1].name)
        }));
        let other_platform = PlatformIdentity {
            operating_system: "macos".into(),
            architecture: "x86_64".into(),
        };
        assert_ne!(
            startup_contract,
            managed_startup_contract_identity_v1(&other_platform)
        );
        let mut changed_policy = managed_startup_admission_policy_v1();
        changed_policy.max_inventory_bytes += 1;
        assert_ne!(
            managed_startup_contract_artifacts_v1(&platform).startup_contract,
            startup_contract_artifacts_with_policy_v1(&platform, changed_policy).startup_contract
        );
    }

    #[test]
    fn worker_startup_hello_schema_carries_all_canonical_cohort_facts() {
        let platform = PlatformIdentity {
            operating_system: "macos".into(),
            architecture: "aarch64".into(),
        };
        let hello = WorkerStartupHelloV1 {
            startup_contract: managed_startup_contract_identity_v1(&platform),
            function_catalog_sha256: managed_function_catalog_sha256(),
            artifact: ArtifactIdentity {
                manifest_sha256: Sha256Digest("1".repeat(SHA256_HEX_LENGTH)),
                content_sha256: Sha256Digest("2".repeat(SHA256_HEX_LENGTH)),
            },
            worker_group_id: "formats.worker".into(),
            format_ids: vec!["paimon".into(), "parquet".into()],
            provided_functions: vec!["paimon.recognize".into(), "parquet.recognize".into()],
            selected_function_ids: vec!["paimon.recognize".into()],
            compiled_private_roles: vec!["paimon.private.reader".into()],
            build_groups: vec![CoarseBuildGroup {
                format_id: "paimon".into(),
                kind: CoarseBuildGroupKind::Inspect,
            }],
            launch_nonce: "nonce1".into(),
            process_epoch: "epoch1".into(),
        };
        let value = serde_json::to_value(&hello).unwrap();
        for field in [
            "startupContract",
            "functionCatalogSha256",
            "selectedFunctionIds",
            "compiledPrivateRoles",
            "buildGroups",
        ] {
            assert!(value.get(field).is_some(), "missing {field}");
        }
        assert!(serde_json::from_value::<WorkerStartupHelloV1>(value).is_ok());
        let request = WorkerStartupRequestV1 {
            startup_contract: hello.startup_contract,
            function_catalog_sha256: hello.function_catalog_sha256,
            artifact: hello.artifact,
            worker_group_id: hello.worker_group_id,
            format_ids: hello.format_ids,
            provided_functions: hello.provided_functions,
            selected_function_ids: hello.selected_function_ids,
            compiled_private_roles: hello.compiled_private_roles,
            build_groups: hello.build_groups,
            launch_nonce: hello.launch_nonce,
            process_epoch: hello.process_epoch,
        };
        assert_eq!(
            serde_json::to_value(request).unwrap()["processEpoch"],
            "epoch1"
        );
    }
}
