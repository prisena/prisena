use std::fmt;
use std::path::PathBuf;

use prisena_format_plugin_contract::{CoarseBuildGroup, PlatformIdentity, Sha256Digest};
use serde::{Deserialize, Serialize};

pub const BUILD_PLAN_SCHEMA_V1: &str = "prisena-format-build-plan-v1";
pub const BUILD_SOURCE_SCHEMA_V1: &str = "prisena-format-build-source-v1";
pub const BUILD_RECEIPT_SCHEMA_V1: &str = "prisena-format-build-receipt-v1";
pub const BUILD_REPORT_SCHEMA_V1: &str = "prisena-format-build-report-v1";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildProfileV1 {
    Dev,
    Release,
}

impl BuildProfileV1 {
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BuildSelection {
    HostOnly,
    TestWorker,
    AllMigrated,
    CompatibilityAll,
    Formats(Vec<RequestedFormatSelection>),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequestedFormatSelection {
    pub format_id: String,
    pub groups: Vec<prisena_format_plugin_contract::CoarseBuildGroupKind>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BuildRequest {
    pub selection: BuildSelection,
    pub functions: Vec<String>,
    pub profile: BuildProfileV1,
    pub platform: PlatformIdentity,
}

impl BuildRequest {
    pub fn for_current_platform(
        selection: BuildSelection,
        functions: Vec<String>,
        profile: BuildProfileV1,
    ) -> Self {
        Self {
            selection,
            functions,
            profile,
            platform: PlatformIdentity {
                operating_system: std::env::consts::OS.into(),
                architecture: std::env::consts::ARCH.into(),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildModeV1 {
    SelectedWorker,
    CompatibilityAll,
    TestWorker,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum ResolutionReasonV1 {
    Requested,
    RequiredBy { format_id: String, group: String },
    TestOnly,
    Compatibility,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedBuildGroupV1 {
    pub build_group: CoarseBuildGroup,
    pub reason: ResolutionReasonV1,
    pub private_roles: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildHelperV1 {
    pub helper_id: String,
    pub required_by: CoarseBuildGroup,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlannedWorkerGroupV1 {
    pub worker_group_id: String,
    pub format_ids: Vec<String>,
    pub build_groups: Vec<CoarseBuildGroup>,
    pub cargo_package: String,
    pub cargo_features: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildCacheLayoutV1 {
    pub host_target: String,
    pub worker_targets: Vec<String>,
    pub frontend_cache: String,
    pub active_staging_root: String,
    pub receipts_root: String,
    pub reports_root: String,
    pub cache_cohort_sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildInputIdentitiesV1 {
    pub cargo_lock_sha256: Sha256Digest,
    pub rust_toolchain_sha256: Sha256Digest,
    pub bun_lock_sha256: Sha256Digest,
    pub package_json_sha256: Sha256Digest,
    pub runtime_function_catalog_sha256: Sha256Digest,
    pub planning_catalog_sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildPlanV1 {
    pub schema_version: String,
    pub input_identities: BuildInputIdentitiesV1,
    pub mode: BuildModeV1,
    pub platform: PlatformIdentity,
    pub profile: BuildProfileV1,
    pub host_cargo_features: Vec<String>,
    pub requested_formats: Vec<RequestedFormatSelection>,
    pub resolved_groups: Vec<ResolvedBuildGroupV1>,
    pub selected_functions: Vec<String>,
    pub worker_groups: Vec<PlannedWorkerGroupV1>,
    pub helpers: Vec<BuildHelperV1>,
    pub migrated_formats: Vec<String>,
    pub unmigrated_formats: Vec<String>,
    pub source_input_roots: Vec<String>,
    pub cache: BuildCacheLayoutV1,
}

impl BuildPlanV1 {
    pub fn can_prepare(&self) -> bool {
        self.unmigrated_formats.is_empty()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatSourceEntryV1 {
    pub path: String,
    pub bytes: String,
    pub unix_mode: String,
    pub sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatBuildSourceManifestV1 {
    pub schema_version: String,
    pub entries: Vec<FormatSourceEntryV1>,
    pub content_sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildArtifactV1 {
    pub path: String,
    pub bytes: String,
    pub unix_mode: String,
    pub sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildReceiptV1 {
    pub schema_version: String,
    pub receipt_id: Sha256Digest,
    pub workspace_sha256: Sha256Digest,
    pub plan_sha256: Sha256Digest,
    pub source_manifest_sha256: Sha256Digest,
    pub artifacts: Vec<BuildArtifactV1>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildCacheStateV1 {
    Created,
    Existing,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildCacheObservationV1 {
    pub role: String,
    pub path: String,
    pub state: BuildCacheStateV1,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildCommandReportV1 {
    pub role: String,
    pub argv: Vec<String>,
    pub wall_milliseconds: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CargoUnitReportV1 {
    pub package_id: String,
    pub target_name: String,
    pub target_kinds: Vec<String>,
    pub fresh: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CargoTimingUnitReportV1 {
    pub name: String,
    pub version: Option<String>,
    pub target: String,
    pub mode: String,
    pub start_seconds: String,
    pub duration_seconds: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildWorkReportV1 {
    pub role: String,
    pub state: BuildWorkStateV1,
    pub reason: BuildWorkReasonV1,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildWorkStateV1 {
    PreparedAndVerified,
    NotSelected,
    NotRun,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildWorkReasonV1 {
    SelectedByFormatBuildPlan,
    AbsentFromFormatBuildPlan,
    FoundationPrepareOnly,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildResourceUsageV1 {
    pub wall_milliseconds: String,
    pub user_cpu_microseconds: String,
    pub system_cpu_microseconds: String,
    pub maximum_resident_set_size_bytes: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildEnvironmentEntryV1 {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildExecutionReportV1 {
    pub schema_version: String,
    pub report_id: Sha256Digest,
    pub operation: String,
    pub environment_allowlist: Vec<BuildEnvironmentEntryV1>,
    pub plan: BuildPlanV1,
    pub source_manifest: FormatBuildSourceManifestV1,
    pub receipt: BuildReceiptV1,
    pub cache_observations: Vec<BuildCacheObservationV1>,
    pub commands: Vec<BuildCommandReportV1>,
    pub cargo_units: Vec<CargoUnitReportV1>,
    pub cargo_timing_units: Vec<CargoTimingUnitReportV1>,
    pub helper_work: Vec<BuildWorkReportV1>,
    pub frontend_work: BuildWorkReportV1,
    pub resource_usage: BuildResourceUsageV1,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildFailureCode {
    InvalidWorkspace,
    InvalidArguments,
    UnsupportedPlatform,
    UnknownFormat,
    UnknownGroup,
    DuplicateSelection,
    ConflictingSelection,
    UnknownFunction,
    FunctionOutsideBuildGroup,
    InvalidCatalog,
    NoMigratedFormats,
    FormatNotMigrated,
    SourceInputInvalid,
    SourceChanged,
    CommandFailed,
    StagingFailed,
    ReceiptUnavailable,
    ReceiptMismatch,
    ActiveTreeMismatch,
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
            "format-build".into()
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
    pub content: PreparedFileContent,
    pub unix_mode: u32,
}

pub(crate) enum PreparedFileContent {
    Bytes(Vec<u8>),
    Copy(PathBuf),
}
