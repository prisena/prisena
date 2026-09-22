use std::fmt;
use std::path::PathBuf;

use prisena_format_plugin_contract::{
    CoarseBuildGroup, OperationContractIdentity, PlatformIdentity, Sha256Digest,
    StartupContractIdentity, WorkerLaunchPolicyV1,
};
use serde::{Deserialize, Serialize};

pub const APPLICATION_BUILD_PLAN_SCHEMA_V4: &str = "prisena-application-build-plan-v4";
pub const APPLICATION_BUILD_SOURCE_SCHEMA_V2: &str = "prisena-application-build-source-v2";
pub const APPLICATION_BUILD_RECEIPT_SCHEMA_V4: &str = "prisena-application-build-receipt-v4";
pub const APPLICATION_BUILD_REPORT_SCHEMA_V4: &str = "prisena-application-build-report-v4";
pub const HOST_GRAPH_REPORT_SCHEMA_V2: &str = "prisena-host-graph-report-v2";
pub const BUILD_SELECTION_SCHEMA_V2: &str = "prisena-build-selection-v2";
pub const BUILD_SELECTION_SCHEMA_V1: &str = "prisena-build-selection-v1";
pub const DEFAULT_BUILD_CONFIG: &str = "build-configs/default.json";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildProfileV2 {
    Dev,
    Release,
}

impl BuildProfileV2 {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Release => "release",
        }
    }

    pub(crate) fn cargo_directory(self) -> &'static str {
        match self {
            Self::Dev => "debug",
            Self::Release => "release",
        }
    }
}

/// Profile, supported macOS target and the one explicit selection file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BuildRequest {
    pub profile: BuildProfileV2,
    pub platform: PlatformIdentity,
    /// One repository-relative, non-ignored configuration file. No ambient
    /// environment variable or runtime inventory can change this choice.
    pub config_path: String,
}

impl BuildRequest {
    pub fn for_current_platform(profile: BuildProfileV2) -> Self {
        Self {
            profile,
            platform: PlatformIdentity {
                operating_system: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
            },
            config_path: DEFAULT_BUILD_CONFIG.into(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildSelection {
    pub schema_version: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugins: Vec<String>,
    pub formats: Vec<String>,
    pub query: bool,
    pub generate: Vec<String>,
}

/// The phase a receipt proves. A receipt never proves a later phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildPhaseV2 {
    Prepared,
    Development,
    Application,
}

impl BuildPhaseV2 {
    pub fn name(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::Development => "development",
            Self::Application => "application",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildInputIdentitiesV4 {
    pub cargo_lock_sha256: Sha256Digest,
    pub rust_toolchain_sha256: Sha256Digest,
    pub bun_lock_sha256: Sha256Digest,
    pub package_json_sha256: Sha256Digest,
    pub build_config_sha256: Sha256Digest,
    pub function_catalog_sha256: Sha256Digest,
    pub startup_contract: StartupContractIdentity,
    pub operation_contract: OperationContractIdentity,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlannedHostV2 {
    pub cargo_package: String,
    pub executable: String,
    /// The exact development host feature topology; the cohort feature
    /// disappears once the cutover removes it (ADR-0144).
    pub cargo_features: Vec<String>,
    /// The application host adds Tauri's `custom-protocol` feature so the
    /// built frontend is embedded instead of served from the dev URL.
    pub application_cargo_features: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlannedFrontendV2 {
    pub package_manager: String,
    pub build_script: String,
    pub dev_script: String,
    pub output_root: String,
    pub generated_constants: String,
    /// The source-manifest roots whose entries form the frontend input
    /// identity; an unchanged identity plus an exactly re-hashed output lets a
    /// build reuse the previous bundle without touching `dist`.
    pub input_roots: Vec<String>,
}

/// The assembled macOS application the orchestrator (not `tauri.conf.json`)
/// owns: bundle identity plus the tracked inputs it reads.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlannedApplicationV2 {
    pub bundle_name: String,
    pub product_name: String,
    pub bundle_identifier: String,
    pub version: String,
    pub minimum_system_version: String,
    pub tauri_config: String,
    pub info_plist_template: String,
    pub icon_script: String,
    pub icon_file: String,
    pub assets_file: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlannedFrontendContractV2 {
    pub format_id: String,
    pub frontend_contract_sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlannedWorkerV2 {
    pub plugin_id: Option<String>,
    pub worker_group_id: String,
    pub package_id: String,
    pub entry_id: String,
    pub display_name: String,
    pub launch_policy: WorkerLaunchPolicyV1,
    pub cargo_package: String,
    pub executable: String,
    pub cargo_features: Vec<String>,
    pub package_directory: String,
    pub format_ids: Vec<String>,
    pub function_ids: Vec<String>,
    pub build_groups: Vec<CoarseBuildGroup>,
    pub frontend_contracts: Vec<PlannedFrontendContractV2>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildCacheLayoutV2 {
    pub host_target: String,
    pub worker_targets: Vec<String>,
    pub active_staging_root: String,
    pub development_root: String,
    pub application_root: String,
    pub receipts_root: String,
    pub reports_root: String,
    pub host_cohort_sha256: Sha256Digest,
    pub worker_cohort_sha256: Vec<Sha256Digest>,
    pub frontend_cohort_sha256: Sha256Digest,
}

/// The versioned, deterministic, selection-bound Application Build Plan.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApplicationBuildPlanV4 {
    pub schema_version: String,
    pub platform: PlatformIdentity,
    pub profile: BuildProfileV2,
    pub build_config_path: String,
    pub selection: BuildSelection,
    pub input_identities: BuildInputIdentitiesV4,
    pub host: PlannedHostV2,
    pub frontend: PlannedFrontendV2,
    pub application: PlannedApplicationV2,
    pub workers: Vec<PlannedWorkerV2>,
    pub source_input_roots: Vec<String>,
    pub verification_lanes: Vec<String>,
    pub cache: BuildCacheLayoutV2,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceEntryV2 {
    pub path: String,
    pub bytes: String,
    pub unix_mode: String,
    pub sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceManifestV2 {
    pub schema_version: String,
    pub entries: Vec<SourceEntryV2>,
    pub content_sha256: Sha256Digest,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildArtifactRoleV2 {
    Inventory,
    WorkerPackage,
    FrontendConstants,
    HostExecutable,
    FrontendOutput,
    Application,
}

/// One produced file. Paths are relative to the canonical worktree root, so a
/// receipt names the exact location the phase filled.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildArtifactV2 {
    pub role: BuildArtifactRoleV2,
    pub path: String,
    pub bytes: String,
    pub unix_mode: String,
    pub sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReceiptIdentitiesV4 {
    pub build_config_path: String,
    pub build_config_sha256: Sha256Digest,
    pub startup_contract: StartupContractIdentity,
    pub function_catalog_sha256: Sha256Digest,
    pub operation_contract: OperationContractIdentity,
    pub worker_operation_catalog_sha256: Vec<Sha256Digest>,
    pub frontend_constants_sha256: Sha256Digest,
    pub frontend_inputs_sha256: Sha256Digest,
}

/// The phase-complete Application Build Receipt (ADR-0144).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApplicationBuildReceiptV4 {
    pub schema_version: String,
    pub phase: BuildPhaseV2,
    pub receipt_id: Sha256Digest,
    pub workspace_sha256: Sha256Digest,
    pub plan_sha256: Sha256Digest,
    pub source_manifest_sha256: Sha256Digest,
    pub identities: ReceiptIdentitiesV4,
    pub artifacts: Vec<BuildArtifactV2>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildCacheStateV2 {
    Created,
    Existing,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildCacheObservationV2 {
    pub role: String,
    pub path: String,
    pub state: BuildCacheStateV2,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildCommandReportV2 {
    pub role: String,
    pub argv: Vec<String>,
    pub wall_milliseconds: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CargoUnitReportV2 {
    pub role: String,
    pub package_id: String,
    pub target_name: String,
    pub target_kinds: Vec<String>,
    pub fresh: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CargoTimingUnitReportV2 {
    pub role: String,
    pub name: String,
    pub version: Option<String>,
    pub target: String,
    pub mode: String,
    pub start_seconds: String,
    pub duration_seconds: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildWorkStateV2 {
    PreparedAndVerified,
    Built,
    ReusedAndVerified,
    DevServer,
    NotRun,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildWorkReportV2 {
    pub role: String,
    pub state: BuildWorkStateV2,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildResourceUsageV2 {
    pub wall_milliseconds: String,
    pub user_cpu_microseconds: String,
    pub system_cpu_microseconds: String,
    pub maximum_resident_set_size_bytes: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArtifactSizeReportV2 {
    pub role: String,
    pub path: String,
    pub logical_bytes: String,
    pub file_count: String,
}

/// Observations of one operation. Nothing here is artifact truth; the receipt
/// carries that.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildExecutionReportV4 {
    pub schema_version: String,
    pub report_id: Sha256Digest,
    pub operation: String,
    pub phase: BuildPhaseV2,
    pub environment_allowlist: Vec<String>,
    pub plan: ApplicationBuildPlanV4,
    pub source_manifest: SourceManifestV2,
    pub receipt: ApplicationBuildReceiptV4,
    pub cache_observations: Vec<BuildCacheObservationV2>,
    pub commands: Vec<BuildCommandReportV2>,
    pub cargo_units: Vec<CargoUnitReportV2>,
    pub cargo_timing_units: Vec<CargoTimingUnitReportV2>,
    pub work: Vec<BuildWorkReportV2>,
    pub artifact_sizes: Vec<ArtifactSizeReportV2>,
    pub resource_usage: BuildResourceUsageV2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildFailureCode {
    InvalidWorkspace,
    InvalidArguments,
    UnsupportedPlatform,
    InvalidCatalog,
    SourceInputInvalid,
    SourceChanged,
    CommandFailed,
    WorkerDeclarationInvalid,
    StagingFailed,
    ReceiptUnavailable,
    ReceiptMismatch,
    ActiveTreeMismatch,
    WrongPhase,
    ApplicationAssemblyFailed,
    HostGraphViolation,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildFailure {
    pub code: BuildFailureCode,
    pub subject: String,
}

impl BuildFailure {
    pub fn new(code: BuildFailureCode, subject: impl Into<String>) -> Self {
        let subject = subject.into();
        let safe = if subject.len() <= 160
            && !subject.contains('\n')
            && !subject.contains('\r')
            && !subject.contains('\0')
        {
            subject
        } else {
            "application-build".into()
        };
        Self {
            code,
            subject: safe,
        }
    }
}

impl fmt::Display for BuildFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:?}: {}", self.code, self.subject)
    }
}

impl std::error::Error for BuildFailure {}

pub(crate) struct PreparedTree {
    pub files: Vec<PreparedFile>,
}

pub(crate) struct PreparedFile {
    pub relative_path: PathBuf,
    pub role: BuildArtifactRoleV2,
    pub content: PreparedFileContent,
    pub unix_mode: u32,
}

pub(crate) enum PreparedFileContent {
    Bytes(Vec<u8>),
    Copy(PathBuf),
}
