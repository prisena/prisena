use std::collections::BTreeSet;
use std::ffi::CString;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use prisena_format_plugin_contract::{
    ArtifactFileDeclarationV1, ArtifactFileRole, ArtifactIdentity, CoarseBuildGroup,
    CoarseBuildGroupKind, FormatContributionV1, FormatPackageManifestV1, FormatProviderV1,
    INVENTORY_SCHEMA_V1, MAX_ARTIFACT_FILE_BYTES, MAX_ARTIFACT_TOTAL_BYTES_PER_INVENTORY,
    OPERATION_CATALOG_ARTIFACT_ID_V1, PACKAGE_SCHEMA_V1, PlatformIdentity, PluginInventoryV1,
    RecognitionCandidateKind, RecognitionRuleV1, RecognizerDeclarationV1, SelectedPackageV1,
    SelectedWorkerDeclarationV1, SelectedWorkerOperationV1, SourceMode,
    lifecycle_test_operation_catalog_v1, managed_function_catalog_sha256,
    managed_startup_contract_identity_v1,
};
use prisena_format_plugin_host::{
    EmbeddedProviderDefinition, ExplicitInventoryProvider, HostCatalog, StartupOutcome,
    managed_embedded_migration_provider_v1, start_inventory, start_inventory_with_operations,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::model::{
    BUILD_RECEIPT_SCHEMA_V1, BUILD_REPORT_SCHEMA_V1, BuildArtifactV1, BuildCacheObservationV1,
    BuildCacheStateV1, BuildCommandReportV1, BuildExecutionReportV1, BuildFailure,
    BuildFailureCode, BuildModeV1, BuildPlanV1, BuildReceiptV1, BuildRequest, BuildResourceUsageV1,
    BuildWorkReasonV1, BuildWorkReportV1, BuildWorkStateV1, CargoTimingUnitReportV1,
    CargoUnitReportV1, FormatBuildSourceManifestV1, PreparedFile, PreparedFileContent,
    PreparedTree,
};
use crate::plan::{resolve_build_plan, sha256};
use crate::source_manifest::{cache_identity_inputs, collect_source_manifest};

const ACTIVE_RECEIPT_FILE: &str = "receipt.json";
const FORMAT_TREE: &str = "format-plugins";
const COMPATIBILITY_RESOURCE_ROOT: &str = "src-tauri/resources/format-plugins";
const FRONTEND_CONSTANTS: &str = "formatPluginStartup.generated.ts";
const ORC_HELPER_ID: &str = "generator.orc-native";
const ORC_HELPER_SCRIPT: &str = "scripts/prepare-orc-generator.py";
const ORC_HELPER_SOURCE: &str = "src-tauri/resources/orc-generator";
const ORC_HELPER_TREE: &str = "orc-generator";
const HUDI_HELPER_ID: &str = "generator.hudi-jvm";
const HUDI_HELPER_SCRIPT: &str = "scripts/prepare-generator-runtime.py";
const HUDI_HELPER_SOURCE: &str = "src-tauri/resources/generator-runtime";
const HUDI_HELPER_TREE: &str = "generator-runtime";
const TEST_PACKAGE_ID: &str = "prisena.test.parquet.v1";
const TEST_MANIFEST_PATH: &str = "packages/prisena-test-parquet-v1/manifest.json";
const TEST_EXECUTABLE_PATH: &str = "packages/prisena-test-parquet-v1/worker-good";
const TEST_OPERATION_CATALOG_PATH: &str = "packages/prisena-test-parquet-v1/operation-catalog.json";
const MAX_STAGED_FILES: usize = 4_096;
const MAX_STAGED_BYTES: u64 = MAX_ARTIFACT_TOTAL_BYTES_PER_INVENTORY;
const MAX_RECEIPT_BYTES: u64 = 32 * 1024 * 1024;
const MAX_CARGO_UNITS: usize = 100_000;
const MAX_CARGO_MESSAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_HELPER_LOG_LINE_BYTES: usize = 1024 * 1024;
static NEXT_STAGE: AtomicU64 = AtomicU64::new(1);
static NEXT_REPORT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Eq, PartialEq)]
struct FileMeasurement {
    bytes: u64,
    unix_mode: u32,
    sha256: prisena_format_plugin_contract::Sha256Digest,
}

struct TreeSource {
    relative_path: PathBuf,
    source_path: PathBuf,
    measurement: FileMeasurement,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct HelperDefinition {
    helper_id: &'static str,
    script: &'static str,
    source_root: &'static str,
    staging_root: &'static str,
    materialize_file_symlinks: bool,
}

const HELPERS: [HelperDefinition; 2] = [
    HelperDefinition {
        helper_id: ORC_HELPER_ID,
        script: ORC_HELPER_SCRIPT,
        source_root: ORC_HELPER_SOURCE,
        staging_root: ORC_HELPER_TREE,
        materialize_file_symlinks: false,
    },
    HelperDefinition {
        helper_id: HUDI_HELPER_ID,
        script: HUDI_HELPER_SCRIPT,
        source_root: HUDI_HELPER_SOURCE,
        staging_root: HUDI_HELPER_TREE,
        materialize_file_symlinks: true,
    },
];

#[derive(Default)]
struct BuildTrace {
    cache_observations: Vec<BuildCacheObservationV1>,
    commands: Vec<BuildCommandReportV1>,
    cargo_units: Vec<CargoUnitReportV1>,
    cargo_timing_units: Vec<CargoTimingUnitReportV1>,
    helper_work: Vec<BuildWorkReportV1>,
}

#[derive(Clone, Copy)]
struct UsageSnapshot {
    user_microseconds: u64,
    system_microseconds: u64,
    maximum_resident_set_size_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct FormatBuildWorkspace {
    repository_root: PathBuf,
}

impl FormatBuildWorkspace {
    pub fn open(repository_root: impl AsRef<Path>) -> Result<Self, BuildFailure> {
        let candidate = repository_root
            .as_ref()
            .canonicalize()
            .map_err(|_| BuildFailure::new(BuildFailureCode::InvalidWorkspace, "root"))?;
        let output = Command::new("git")
            .arg("-C")
            .arg(&candidate)
            .args(["rev-parse", "--show-toplevel"])
            .output()
            .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "git-root"))?;
        if !output.status.success() || !output.stderr.is_empty() {
            return Err(BuildFailure::new(
                BuildFailureCode::InvalidWorkspace,
                "git-root",
            ));
        }
        let git_root = std::str::from_utf8(&output.stdout)
            .ok()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .and_then(|value| Path::new(value).canonicalize().ok())
            .ok_or_else(|| BuildFailure::new(BuildFailureCode::InvalidWorkspace, "git-root"))?;
        if git_root != candidate {
            return Err(BuildFailure::new(
                BuildFailureCode::InvalidWorkspace,
                "repository-root",
            ));
        }
        Ok(Self {
            repository_root: candidate,
        })
    }

    pub fn repository_root(&self) -> &Path {
        &self.repository_root
    }

    pub fn plan(&self, request: BuildRequest) -> Result<BuildPlanV1, BuildFailure> {
        validate_build_environment(&self.repository_root)?;
        let inputs = cache_identity_inputs(&self.repository_root)?;
        resolve_build_plan(request, &inputs)
    }

    pub fn prepare(&self, request: BuildRequest) -> Result<BuildReceiptV1, BuildFailure> {
        let started = Instant::now();
        let usage_before = usage_snapshot()?;
        let mut trace = BuildTrace::default();
        let plan = self.plan(request)?;
        if !plan.can_prepare() {
            return Err(BuildFailure::new(
                BuildFailureCode::FormatNotMigrated,
                plan.unmigrated_formats.join(","),
            ));
        }
        create_cache_directories(&self.repository_root, &plan, &mut trace)?;
        let source_manifest =
            collect_source_manifest(&self.repository_root, &plan.source_input_roots)?;
        prepare_helpers(&self.repository_root, &plan, &mut trace)?;
        let mut tree = self.render_tree(&plan, &mut trace)?;
        tree.files
            .extend(render_helper_trees(&self.repository_root, &plan)?);
        let receipt = stage_complete_tree(
            &self.repository_root,
            &plan,
            &source_manifest,
            tree,
            &mut trace,
        )?;
        self.verify_active_plan(&plan, &source_manifest, Some(&mut trace))?;
        let report = build_execution_report(
            &plan,
            &source_manifest,
            &receipt,
            trace,
            started.elapsed(),
            usage_before,
            usage_snapshot()?,
        );
        archive_build_records(&self.repository_root, &report)?;
        Ok(receipt)
    }

    pub fn verify(&self, request: BuildRequest) -> Result<BuildReceiptV1, BuildFailure> {
        let plan = self.plan(request)?;
        if !plan.can_prepare() {
            return Err(BuildFailure::new(
                BuildFailureCode::FormatNotMigrated,
                plan.unmigrated_formats.join(","),
            ));
        }
        let source_manifest =
            collect_source_manifest(&self.repository_root, &plan.source_input_roots)?;
        self.verify_active_plan(&plan, &source_manifest, None)
    }

    fn verify_active_plan(
        &self,
        plan: &BuildPlanV1,
        source_manifest: &FormatBuildSourceManifestV1,
        trace: Option<&mut BuildTrace>,
    ) -> Result<BuildReceiptV1, BuildFailure> {
        let active_root = self.repository_root.join(&plan.cache.active_staging_root);
        let receipt_path = active_root.join(ACTIVE_RECEIPT_FILE);
        let receipt_metadata = fs::symlink_metadata(&receipt_path).map_err(|_| {
            BuildFailure::new(BuildFailureCode::ReceiptUnavailable, ACTIVE_RECEIPT_FILE)
        })?;
        if !receipt_metadata.is_file()
            || receipt_metadata.file_type().is_symlink()
            || receipt_metadata.permissions().mode() & 0o7777 != 0o644
        {
            return Err(BuildFailure::new(
                BuildFailureCode::ReceiptMismatch,
                ACTIVE_RECEIPT_FILE,
            ));
        }
        let receipt_bytes = read_small_regular_file(&receipt_path, MAX_RECEIPT_BYTES)?;
        let receipt: BuildReceiptV1 = serde_json::from_slice(&receipt_bytes).map_err(|_| {
            BuildFailure::new(BuildFailureCode::ReceiptMismatch, ACTIVE_RECEIPT_FILE)
        })?;
        let plan_sha256 = digest_json(plan)?;
        if receipt.schema_version != BUILD_RECEIPT_SCHEMA_V1
            || receipt.workspace_sha256 != workspace_identity(&self.repository_root)
            || receipt.plan_sha256 != plan_sha256
            || receipt.source_manifest_sha256 != source_manifest.content_sha256
            || receipt.receipt_id != receipt_identity(&receipt)
        {
            return Err(BuildFailure::new(
                BuildFailureCode::ReceiptMismatch,
                "active-receipt",
            ));
        }
        let format_root = active_root.join(FORMAT_TREE);
        let artifacts = collect_artifacts(&active_root, &[ACTIVE_RECEIPT_FILE])?;
        if artifacts != receipt.artifacts {
            return Err(BuildFailure::new(
                BuildFailureCode::ActiveTreeMismatch,
                FORMAT_TREE,
            ));
        }
        verify_admitted_tree(&format_root, plan)?;
        verify_helper_trees(
            &self.repository_root,
            &active_root,
            plan,
            "active-verify",
            trace,
        )?;
        Ok(receipt)
    }

    fn render_tree(
        &self,
        plan: &BuildPlanV1,
        trace: &mut BuildTrace,
    ) -> Result<PreparedTree, BuildFailure> {
        match plan.mode {
            BuildModeV1::CompatibilityAll => copy_compatibility_tree(&self.repository_root),
            BuildModeV1::SelectedWorker if plan.resolved_groups.is_empty() => {
                render_host_only_tree(&self.repository_root, &plan.platform)
            }
            BuildModeV1::TestWorker => self.render_test_worker_tree(plan, trace),
            BuildModeV1::SelectedWorker => Err(BuildFailure::new(
                BuildFailureCode::FormatNotMigrated,
                plan.unmigrated_formats.join(","),
            )),
        }
    }

    fn render_test_worker_tree(
        &self,
        plan: &BuildPlanV1,
        trace: &mut BuildTrace,
    ) -> Result<PreparedTree, BuildFailure> {
        if plan.platform.operating_system != std::env::consts::OS
            || plan.platform.architecture != std::env::consts::ARCH
        {
            return Err(BuildFailure::new(
                BuildFailureCode::UnsupportedPlatform,
                "test-worker-target",
            ));
        }
        let target =
            plan.cache.worker_targets.first().ok_or_else(|| {
                BuildFailure::new(BuildFailureCode::StagingFailed, "worker-cache")
            })?;
        let target = self.repository_root.join(target);
        let mut command = Command::new("cargo");
        command
            .current_dir(&self.repository_root)
            .args([
                "build",
                "--locked",
                "--offline",
                "-p",
                "prisena-format-plugin-host",
                "--bin",
                "prisena-format-plugin-test-sidecar",
                "--features",
                "lifecycle-test-worker",
                "--target-dir",
            ])
            .arg(&target);
        if plan.profile == crate::model::BuildProfileV1::Release {
            command.arg("--release");
        }
        command.args(["--timings", "--message-format=json-render-diagnostics"]);
        run_cargo_command(command, "worker:test.parquet.worker", &target, trace)?;
        let executable = target
            .join(plan.profile.cargo_directory())
            .join("prisena-format-plugin-test-sidecar");
        let executable_measurement = measure_regular_file(&executable, MAX_ARTIFACT_FILE_BYTES)?;
        render_test_worker_files(
            &self.repository_root,
            &plan.platform,
            executable,
            executable_measurement,
        )
    }
}

fn render_host_only_tree(
    repository_root: &Path,
    platform: &PlatformIdentity,
) -> Result<PreparedTree, BuildFailure> {
    let catalog = HostCatalog::managed([managed_embedded_migration_provider_v1()])
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "host-catalog"))?;
    let inventory = PluginInventoryV1 {
        schema_version: INVENTORY_SCHEMA_V1.into(),
        startup_contract: managed_startup_contract_identity_v1(platform),
        function_catalog_sha256: catalog.sha256().clone(),
        packages: Vec::new(),
    };
    let mut files = vec![PreparedFile {
        relative_path: Path::new(FORMAT_TREE)
            .join(platform_directory(platform)?)
            .join("inventory.json"),
        content: PreparedFileContent::Bytes(pretty_json(&inventory)?),
        unix_mode: 0o644,
    }];
    files.push(frontend_constants(repository_root)?);
    Ok(PreparedTree { files })
}

fn render_test_worker_files(
    repository_root: &Path,
    platform: &PlatformIdentity,
    executable_path: PathBuf,
    executable_measurement: FileMeasurement,
) -> Result<PreparedTree, BuildFailure> {
    let catalog = HostCatalog::managed(Vec::<EmbeddedProviderDefinition>::new())
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "host-catalog"))?;
    let format = catalog
        .format("parquet")
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::StagingFailed, "parquet"))?;
    let recognize_function = catalog
        .function("parquet.recognize")
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::StagingFailed, "recognize"))?;
    let query_function = catalog
        .function("parquet.query")
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::StagingFailed, "query"))?;
    let generate_function = catalog
        .function("parquet.generate")
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::StagingFailed, "generate"))?;
    let compiled_private_roles = recognize_function
        .uses
        .iter()
        .chain(&query_function.uses)
        .chain(&generate_function.uses)
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let platform_root = platform_directory(platform)?;
    let executable = ArtifactFileDeclarationV1 {
        artifact_id: "worker.main".into(),
        role: ArtifactFileRole::Worker,
        path: TEST_EXECUTABLE_PATH.into(),
        bytes: executable_measurement.bytes.to_string(),
        unix_mode: "0700".into(),
        sha256: executable_measurement.sha256.clone(),
    };
    let operation_catalog_value = lifecycle_test_operation_catalog_v1(platform);
    let operation_catalog_bytes = pretty_json(&operation_catalog_value)?;
    let operation_catalog = ArtifactFileDeclarationV1 {
        artifact_id: OPERATION_CATALOG_ARTIFACT_ID_V1.into(),
        role: ArtifactFileRole::PrivateSchema,
        path: TEST_OPERATION_CATALOG_PATH.into(),
        bytes: operation_catalog_bytes.len().to_string(),
        unix_mode: "0644".into(),
        sha256: sha256(&operation_catalog_bytes),
    };
    let manifest = FormatPackageManifestV1 {
        schema_version: PACKAGE_SCHEMA_V1.into(),
        package_id: TEST_PACKAGE_ID.into(),
        startup_contract: managed_startup_contract_identity_v1(platform),
        platform: platform.clone(),
        provider: FormatProviderV1::WorkerGroup {
            worker_group_id: "test.parquet.worker".into(),
            build_groups: vec![
                CoarseBuildGroup {
                    format_id: "parquet".into(),
                    kind: CoarseBuildGroupKind::Inspect,
                },
                CoarseBuildGroup {
                    format_id: "parquet".into(),
                    kind: CoarseBuildGroupKind::Query,
                },
                CoarseBuildGroup {
                    format_id: "parquet".into(),
                    kind: CoarseBuildGroupKind::Generate,
                },
            ],
            compiled_private_roles,
            executable_path: TEST_EXECUTABLE_PATH.into(),
        },
        artifact_files: vec![executable.clone(), operation_catalog.clone()],
        formats: vec![FormatContributionV1 {
            format_id: "parquet".into(),
            frontend_contract_sha256: format.frontend_contract_sha256.clone(),
            provided_functions: vec![
                "parquet.generate".into(),
                "parquet.query".into(),
                "parquet.recognize".into(),
            ],
            source_modes: vec![SourceMode::LocalFd],
            recognizers: vec![RecognizerDeclarationV1 {
                candidate_kind: RecognitionCandidateKind::File,
                all: vec![RecognitionRuleV1::Extension {
                    extension: ".parquet".into(),
                }],
            }],
        }],
    };
    let manifest_bytes = pretty_json(&manifest)?;
    let inventory = PluginInventoryV1 {
        schema_version: INVENTORY_SCHEMA_V1.into(),
        startup_contract: managed_startup_contract_identity_v1(platform),
        function_catalog_sha256: managed_function_catalog_sha256(),
        packages: vec![SelectedPackageV1 {
            entry_id: "default-format-worker".into(),
            display_name: "Default Format Worker".into(),
            launch_policy: prisena_format_plugin_contract::WorkerLaunchPolicyV1::Lazy,
            manifest_path: TEST_MANIFEST_PATH.into(),
            expected_artifact: ArtifactIdentity {
                manifest_sha256: sha256(&manifest_bytes),
                content_sha256: artifact_content_identity(&[executable, operation_catalog]),
            },
            selected_functions: vec![
                "parquet.generate".into(),
                "parquet.query".into(),
                "parquet.recognize".into(),
            ],
            expected_worker: Some(SelectedWorkerDeclarationV1 {
                package_id: TEST_PACKAGE_ID.into(),
                worker_group_id: "test.parquet.worker".into(),
                format_ids: vec!["parquet".into()],
                inspection_target_kinds: operation_catalog_value.inspection_target_kinds.clone(),
                provided_function_ids: vec![
                    "parquet.generate".into(),
                    "parquet.query".into(),
                    "parquet.recognize".into(),
                ],
                operations: operation_catalog_value
                    .operations
                    .iter()
                    .map(|operation| SelectedWorkerOperationV1 {
                        operation_key: operation.operation_key.clone(),
                        function_id: operation.function_id.clone(),
                        class: operation.class,
                    })
                    .collect(),
                artifact_paths: vec![
                    TEST_EXECUTABLE_PATH.into(),
                    TEST_OPERATION_CATALOG_PATH.into(),
                ],
                artifact_file_count: 2,
                artifact_total_bytes: (executable_measurement.bytes
                    + operation_catalog_bytes.len() as u64)
                    .to_string(),
                recognition_rule_count: 1,
                recognition_magic_bytes: 0,
            }),
        }],
    };
    Ok(PreparedTree {
        files: vec![
            PreparedFile {
                relative_path: Path::new(FORMAT_TREE)
                    .join(&platform_root)
                    .join(TEST_EXECUTABLE_PATH),
                content: PreparedFileContent::Copy(executable_path),
                unix_mode: 0o700,
            },
            PreparedFile {
                relative_path: Path::new(FORMAT_TREE)
                    .join(&platform_root)
                    .join(TEST_OPERATION_CATALOG_PATH),
                content: PreparedFileContent::Bytes(operation_catalog_bytes),
                unix_mode: 0o644,
            },
            PreparedFile {
                relative_path: Path::new(FORMAT_TREE)
                    .join(&platform_root)
                    .join(TEST_MANIFEST_PATH),
                content: PreparedFileContent::Bytes(manifest_bytes),
                unix_mode: 0o644,
            },
            PreparedFile {
                relative_path: Path::new(FORMAT_TREE)
                    .join(&platform_root)
                    .join("inventory.json"),
                content: PreparedFileContent::Bytes(pretty_json(&inventory)?),
                unix_mode: 0o644,
            },
            frontend_constants(repository_root)?,
        ],
    })
}

fn copy_compatibility_tree(repository_root: &Path) -> Result<PreparedTree, BuildFailure> {
    let source = repository_root.join(COMPATIBILITY_RESOURCE_ROOT);
    let files = collect_tree_sources(&source)?
        .into_iter()
        .map(|file| PreparedFile {
            relative_path: Path::new(FORMAT_TREE).join(file.relative_path),
            content: PreparedFileContent::Copy(file.source_path),
            unix_mode: file.measurement.unix_mode & 0o7777,
        })
        .collect();
    Ok(PreparedTree { files })
}

fn frontend_constants(repository_root: &Path) -> Result<PreparedFile, BuildFailure> {
    let path = repository_root
        .join(COMPATIBILITY_RESOURCE_ROOT)
        .join(FRONTEND_CONSTANTS);
    Ok(PreparedFile {
        relative_path: Path::new(FORMAT_TREE).join(FRONTEND_CONSTANTS),
        content: PreparedFileContent::Copy(path),
        unix_mode: 0o644,
    })
}

fn selected_helper_definitions(plan: &BuildPlanV1) -> Result<Vec<HelperDefinition>, BuildFailure> {
    let requested = plan
        .helpers
        .iter()
        .map(|helper| helper.helper_id.as_str())
        .collect::<BTreeSet<_>>();
    if requested.len() != plan.helpers.len() {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "duplicate-helper",
        ));
    }
    let definitions = HELPERS
        .iter()
        .copied()
        .filter(|helper| requested.contains(helper.helper_id))
        .collect::<Vec<_>>();
    if definitions.len() != requested.len() {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "unknown-helper",
        ));
    }
    Ok(definitions)
}

fn prepare_helpers(
    repository_root: &Path,
    plan: &BuildPlanV1,
    trace: &mut BuildTrace,
) -> Result<(), BuildFailure> {
    for helper in selected_helper_definitions(plan)? {
        run_helper_command(repository_root, helper, None, "prepare", Some(trace))?;
    }
    Ok(())
}

fn render_helper_trees(
    repository_root: &Path,
    plan: &BuildPlanV1,
) -> Result<Vec<PreparedFile>, BuildFailure> {
    let mut prepared = Vec::new();
    for helper in selected_helper_definitions(plan)? {
        let source_root = repository_root.join(helper.source_root);
        let sources =
            collect_tree_sources_with_options(&source_root, helper.materialize_file_symlinks)?;
        prepared.extend(sources.into_iter().map(|source| PreparedFile {
            relative_path: Path::new(helper.staging_root).join(source.relative_path),
            content: PreparedFileContent::Copy(source.source_path),
            unix_mode: source.measurement.unix_mode & 0o7777,
        }));
    }
    Ok(prepared)
}

fn verify_helper_trees(
    repository_root: &Path,
    staged_root: &Path,
    plan: &BuildPlanV1,
    phase: &str,
    mut trace: Option<&mut BuildTrace>,
) -> Result<(), BuildFailure> {
    let selected = selected_helper_definitions(plan)?;
    for helper in HELPERS {
        let staged = staged_root.join(helper.staging_root);
        if selected.contains(&helper) {
            run_helper_command(
                repository_root,
                helper,
                Some(&staged),
                phase,
                trace.as_deref_mut(),
            )?;
            if phase == "active-verify"
                && let Some(trace) = trace.as_deref_mut()
            {
                trace.helper_work.push(BuildWorkReportV1 {
                    role: helper.helper_id.into(),
                    state: BuildWorkStateV1::PreparedAndVerified,
                    reason: BuildWorkReasonV1::SelectedByFormatBuildPlan,
                });
            }
        } else if fs::symlink_metadata(&staged).is_ok() {
            return Err(BuildFailure::new(
                BuildFailureCode::ActiveTreeMismatch,
                helper.staging_root,
            ));
        }
    }
    Ok(())
}

fn run_helper_command(
    repository_root: &Path,
    helper: HelperDefinition,
    verify_copy: Option<&Path>,
    phase: &str,
    trace: Option<&mut BuildTrace>,
) -> Result<(), BuildFailure> {
    let mut command = Command::new("python3");
    command.current_dir(repository_root).arg(helper.script);
    if let Some(path) = verify_copy {
        command.arg("--verify-copy").arg(path);
    }
    let argv = command_argv(&command)?;
    let started = Instant::now();
    command.stdout(Stdio::piped()).stderr(Stdio::inherit());
    let mut child = command
        .spawn()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, helper.helper_id))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::CommandFailed, helper.helper_id))?;
    let mut stdout = BufReader::new(stdout);
    loop {
        match read_bounded_utf8_line(&mut stdout, MAX_HELPER_LOG_LINE_BYTES) {
            Ok(Some(line)) => eprintln!("{line}"),
            Ok(None) => break,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
    }
    let status = child
        .wait()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, helper.helper_id))?;
    if status.success() {
        if let Some(trace) = trace {
            trace.commands.push(BuildCommandReportV1 {
                role: format!("helper:{}:{phase}", helper.helper_id),
                argv,
                wall_milliseconds: duration_milliseconds(started.elapsed()),
            });
        }
        Ok(())
    } else {
        Err(BuildFailure::new(
            BuildFailureCode::CommandFailed,
            helper.helper_id,
        ))
    }
}

fn stage_complete_tree(
    repository_root: &Path,
    plan: &BuildPlanV1,
    source_manifest: &FormatBuildSourceManifestV1,
    tree: PreparedTree,
    trace: &mut BuildTrace,
) -> Result<BuildReceiptV1, BuildFailure> {
    validate_prepared_tree(&tree)?;
    let active_root = repository_root.join(&plan.cache.active_staging_root);
    let active_relative = Path::new(&plan.cache.active_staging_root);
    let parent_relative = active_relative
        .parent()
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::StagingFailed, "staging-parent"))?;
    ensure_workspace_directory(repository_root, parent_relative)?;
    let parent = repository_root.join(parent_relative);
    let staging = parent.join(format!(
        ".active-stage-{}-{}",
        std::process::id(),
        NEXT_STAGE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&staging)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "staging-create"))?;

    let result = (|| {
        for file in &tree.files {
            validate_relative_path(&file.relative_path)?;
            let destination = staging.join(&file.relative_path);
            let parent = destination.parent().ok_or_else(|| {
                BuildFailure::new(BuildFailureCode::StagingFailed, "artifact-parent")
            })?;
            fs::create_dir_all(parent).map_err(|_| {
                BuildFailure::new(BuildFailureCode::StagingFailed, "artifact-parent")
            })?;
            write_prepared_file(&destination, file)?;
        }
        let artifacts = collect_artifacts(&staging, &[])?;
        let mut receipt = BuildReceiptV1 {
            schema_version: BUILD_RECEIPT_SCHEMA_V1.into(),
            receipt_id: prisena_format_plugin_contract::Sha256Digest("0".repeat(64)),
            workspace_sha256: workspace_identity(repository_root),
            plan_sha256: digest_json(plan)?,
            source_manifest_sha256: source_manifest.content_sha256.clone(),
            artifacts,
        };
        receipt.receipt_id = receipt_identity(&receipt);
        let receipt_bytes = pretty_json(&receipt)?;
        if receipt_bytes.len() as u64 > MAX_RECEIPT_BYTES {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "receipt-size",
            ));
        }
        write_new_file(&staging.join(ACTIVE_RECEIPT_FILE), &receipt_bytes, 0o644)?;
        verify_admitted_tree(&staging.join(FORMAT_TREE), plan)?;
        verify_helper_trees(
            repository_root,
            &staging,
            plan,
            "staged-verify",
            Some(trace),
        )?;
        let final_source_manifest =
            collect_source_manifest(repository_root, &plan.source_input_roots)?;
        if final_source_manifest != *source_manifest {
            return Err(BuildFailure::new(
                BuildFailureCode::SourceChanged,
                "source-manifest",
            ));
        }
        replace_active_tree(&staging, &active_root)?;
        Ok(receipt)
    })();

    if result.is_err() && fs::symlink_metadata(&staging).is_ok() {
        let _ = remove_path_without_following(&staging);
    }
    result
}

fn replace_active_tree(staging: &Path, active: &Path) -> Result<(), BuildFailure> {
    if fs::symlink_metadata(active).is_ok() {
        swap_directories(staging, active)?;
        remove_path_without_following(staging)
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "old-active"))?;
    } else {
        fs::rename(staging, active)
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "active-rename"))?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn swap_directories(left: &Path, right: &Path) -> Result<(), BuildFailure> {
    let left = CString::new(left.as_os_str().as_bytes())
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "stage-path"))?;
    let right = CString::new(right.as_os_str().as_bytes())
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "active-path"))?;
    let result = unsafe {
        libc::renameatx_np(
            libc::AT_FDCWD,
            left.as_ptr(),
            libc::AT_FDCWD,
            right.as_ptr(),
            libc::RENAME_SWAP,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "active-swap",
        ))
    }
}

#[cfg(not(target_os = "macos"))]
fn swap_directories(_left: &Path, _right: &Path) -> Result<(), BuildFailure> {
    Err(BuildFailure::new(
        BuildFailureCode::UnsupportedPlatform,
        "atomic-swap",
    ))
}

fn verify_admitted_tree(format_root: &Path, plan: &BuildPlanV1) -> Result<(), BuildFailure> {
    let platform_root = format_root.join(platform_directory(&plan.platform)?);
    let catalog = if plan.mode == BuildModeV1::TestWorker {
        HostCatalog::managed(Vec::<EmbeddedProviderDefinition>::new())
    } else {
        HostCatalog::managed([managed_embedded_migration_provider_v1()])
    }
    .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "host-catalog"))?;
    let provider = ExplicitInventoryProvider::new(
        platform_root,
        "inventory.json".into(),
        managed_startup_contract_identity_v1(&plan.platform),
        catalog.sha256().clone(),
        plan.platform.clone(),
    );
    let startup = if plan.mode == BuildModeV1::TestWorker {
        start_inventory_with_operations(&provider, &catalog)
    } else {
        start_inventory(&provider, &catalog)
    };
    match startup {
        StartupOutcome::Ready(started) => started
            .shutdown()
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "worker-shutdown")),
        StartupOutcome::Blocked(_) => Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "startup-admission",
        )),
    }
}

fn run_cargo_command(
    mut command: Command,
    role: &str,
    target_directory: &Path,
    trace: &mut BuildTrace,
) -> Result<(), BuildFailure> {
    let argv = command_argv(&command)?;
    let started = Instant::now();
    command.stdout(Stdio::piped()).stderr(Stdio::inherit());
    let mut child = command
        .spawn()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, role))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::CommandFailed, role))?;
    let messages = (|| {
        let mut stdout = BufReader::new(stdout);
        while let Some(line) = read_bounded_utf8_line(&mut stdout, MAX_CARGO_MESSAGE_BYTES)? {
            let value: serde_json::Value = serde_json::from_str(&line)
                .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-json"))?;
            match value.get("reason").and_then(serde_json::Value::as_str) {
                Some("compiler-artifact") => {
                    if trace.cargo_units.len() >= MAX_CARGO_UNITS {
                        return Err(BuildFailure::new(
                            BuildFailureCode::CommandFailed,
                            "cargo-unit-count",
                        ));
                    }
                    let package_id = value
                        .get("package_id")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| {
                            BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-package")
                        })?;
                    let target = value
                        .get("target")
                        .and_then(serde_json::Value::as_object)
                        .ok_or_else(|| {
                            BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-target")
                        })?;
                    let target_name = target
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| {
                            BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-target")
                        })?;
                    let target_kinds = target
                        .get("kind")
                        .and_then(serde_json::Value::as_array)
                        .ok_or_else(|| {
                            BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-target")
                        })?
                        .iter()
                        .map(|kind| {
                            kind.as_str().map(str::to_owned).ok_or_else(|| {
                                BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-target")
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let fresh = value
                        .get("fresh")
                        .and_then(serde_json::Value::as_bool)
                        .ok_or_else(|| {
                            BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-fresh")
                        })?;
                    trace.cargo_units.push(CargoUnitReportV1 {
                        package_id: package_id.into(),
                        target_name: target_name.into(),
                        target_kinds,
                        fresh,
                    });
                }
                Some("compiler-message") => {
                    if let Some(rendered) = value
                        .pointer("/message/rendered")
                        .and_then(serde_json::Value::as_str)
                    {
                        eprint!("{rendered}");
                    }
                }
                Some("build-finished" | "build-script-executed") => {}
                _ => {
                    return Err(BuildFailure::new(
                        BuildFailureCode::CommandFailed,
                        "cargo-message",
                    ));
                }
            }
        }
        Ok(())
    })();
    if let Err(error) = messages {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    let status = child
        .wait()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, role))?;
    if !status.success() {
        return Err(BuildFailure::new(BuildFailureCode::CommandFailed, role));
    }
    trace.commands.push(BuildCommandReportV1 {
        role: role.into(),
        argv,
        wall_milliseconds: duration_milliseconds(started.elapsed()),
    });
    trace.cargo_units.sort_by(|left, right| {
        (
            &left.package_id,
            &left.target_name,
            &left.target_kinds,
            left.fresh,
        )
            .cmp(&(
                &right.package_id,
                &right.target_name,
                &right.target_kinds,
                right.fresh,
            ))
    });
    trace.cargo_units.dedup();
    trace.cargo_timing_units = read_cargo_timing_units(target_directory)?;
    Ok(())
}

fn command_argv(command: &Command) -> Result<Vec<String>, BuildFailure> {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|argument| {
            argument
                .to_str()
                .map(str::to_owned)
                .ok_or_else(|| BuildFailure::new(BuildFailureCode::CommandFailed, "command-argv"))
        })
        .collect()
}

fn read_bounded_utf8_line(
    reader: &mut impl BufRead,
    maximum: usize,
) -> Result<Option<String>, BuildFailure> {
    let mut bytes = Vec::new();
    loop {
        let available = reader
            .fill_buf()
            .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "command-output"))?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            break;
        }
        let (consumed, complete) = available
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or((available.len(), false), |index| (index + 1, true));
        if bytes.len().saturating_add(consumed) > maximum {
            return Err(BuildFailure::new(
                BuildFailureCode::CommandFailed,
                "command-output-bound",
            ));
        }
        bytes.extend_from_slice(&available[..consumed]);
        reader.consume(consumed);
        if complete {
            break;
        }
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "command-output-utf8"))
}

#[derive(Deserialize)]
struct RawCargoTimingUnit {
    name: String,
    version: Option<String>,
    target: String,
    mode: String,
    start: serde_json::Number,
    duration: serde_json::Number,
}

fn read_cargo_timing_units(
    target_directory: &Path,
) -> Result<Vec<CargoTimingUnitReportV1>, BuildFailure> {
    let path = target_directory
        .join("cargo-timings")
        .join("cargo-timing.html");
    let bytes = read_small_regular_file(&path, 64 * 1024 * 1024)
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-timing"))?;
    parse_cargo_timing_units(&bytes)
}

fn parse_cargo_timing_units(document: &[u8]) -> Result<Vec<CargoTimingUnitReportV1>, BuildFailure> {
    const MARKER: &[u8] = b"const UNIT_DATA = ";
    let marker = document
        .windows(MARKER.len())
        .position(|window| window == MARKER)
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-timing"))?;
    let source = &document[marker + MARKER.len()..];
    let mut values =
        serde_json::Deserializer::from_slice(source).into_iter::<Vec<RawCargoTimingUnit>>();
    let raw = values
        .next()
        .transpose()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-timing-json"))?
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-timing-json"))?;
    if !source[values.byte_offset()..].starts_with(b";") || raw.len() > MAX_CARGO_UNITS {
        return Err(BuildFailure::new(
            BuildFailureCode::CommandFailed,
            "cargo-timing-boundary",
        ));
    }
    raw.into_iter()
        .map(|unit| {
            for value in [unit.name.as_str(), unit.target.as_str(), unit.mode.as_str()] {
                if value.len() > 1024 || value.contains(['\n', '\r', '\0']) {
                    return Err(BuildFailure::new(
                        BuildFailureCode::CommandFailed,
                        "cargo-timing-value",
                    ));
                }
            }
            if unit
                .version
                .as_ref()
                .is_some_and(|version| version.len() > 128 || version.contains(['\n', '\r', '\0']))
            {
                return Err(BuildFailure::new(
                    BuildFailureCode::CommandFailed,
                    "cargo-timing-value",
                ));
            }
            Ok(CargoTimingUnitReportV1 {
                name: unit.name,
                version: unit.version,
                target: unit.target,
                mode: unit.mode,
                start_seconds: valid_timing_number(unit.start)?,
                duration_seconds: valid_timing_number(unit.duration)?,
            })
        })
        .collect()
}

fn valid_timing_number(value: serde_json::Number) -> Result<String, BuildFailure> {
    if value
        .as_f64()
        .is_some_and(|value| value.is_finite() && value >= 0.0)
    {
        Ok(value.to_string())
    } else {
        Err(BuildFailure::new(
            BuildFailureCode::CommandFailed,
            "cargo-timing-number",
        ))
    }
}

fn build_execution_report(
    plan: &BuildPlanV1,
    source_manifest: &FormatBuildSourceManifestV1,
    receipt: &BuildReceiptV1,
    mut trace: BuildTrace,
    wall: Duration,
    usage_before: UsageSnapshot,
    usage_after: UsageSnapshot,
) -> BuildExecutionReportV1 {
    for helper in HELPERS {
        if !trace
            .helper_work
            .iter()
            .any(|work| work.role == helper.helper_id)
        {
            trace.helper_work.push(BuildWorkReportV1 {
                role: helper.helper_id.into(),
                state: BuildWorkStateV1::NotSelected,
                reason: BuildWorkReasonV1::AbsentFromFormatBuildPlan,
            });
        }
    }
    trace
        .helper_work
        .sort_by(|left, right| left.role.cmp(&right.role));
    let report_id = report_identity(receipt);
    BuildExecutionReportV1 {
        schema_version: BUILD_REPORT_SCHEMA_V1.into(),
        report_id,
        operation: "prepare".into(),
        environment_allowlist: Vec::new(),
        plan: plan.clone(),
        source_manifest: source_manifest.clone(),
        receipt: receipt.clone(),
        cache_observations: trace.cache_observations,
        commands: trace.commands,
        cargo_units: trace.cargo_units,
        cargo_timing_units: trace.cargo_timing_units,
        helper_work: trace.helper_work,
        frontend_work: BuildWorkReportV1 {
            role: "frontend".into(),
            state: BuildWorkStateV1::NotRun,
            reason: BuildWorkReasonV1::FoundationPrepareOnly,
        },
        resource_usage: BuildResourceUsageV1 {
            wall_milliseconds: duration_milliseconds(wall),
            user_cpu_microseconds: usage_after
                .user_microseconds
                .saturating_sub(usage_before.user_microseconds)
                .to_string(),
            system_cpu_microseconds: usage_after
                .system_microseconds
                .saturating_sub(usage_before.system_microseconds)
                .to_string(),
            maximum_resident_set_size_bytes: usage_after
                .maximum_resident_set_size_bytes
                .to_string(),
        },
    }
}

fn report_identity(receipt: &BuildReceiptV1) -> prisena_format_plugin_contract::Sha256Digest {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut material = Sha256::new();
    material.update(b"prisena-format-build-report-run-v1\0");
    update_length_prefixed(&mut material, receipt.receipt_id.0.as_bytes());
    material.update(timestamp.to_be_bytes());
    material.update(std::process::id().to_be_bytes());
    material.update(NEXT_REPORT.fetch_add(1, Ordering::Relaxed).to_be_bytes());
    hex_digest(&material.finalize())
}

fn duration_milliseconds(duration: Duration) -> String {
    duration.as_millis().to_string()
}

fn usage_snapshot() -> Result<UsageSnapshot, BuildFailure> {
    fn read(who: libc::c_int) -> Result<libc::rusage, BuildFailure> {
        let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
        let result = unsafe { libc::getrusage(who, usage.as_mut_ptr()) };
        if result == 0 {
            Ok(unsafe { usage.assume_init() })
        } else {
            Err(BuildFailure::new(
                BuildFailureCode::CommandFailed,
                "resource-usage",
            ))
        }
    }
    fn timeval_microseconds(value: libc::timeval) -> u64 {
        let seconds = u64::try_from(value.tv_sec).unwrap_or(0);
        let microseconds = u64::try_from(value.tv_usec).unwrap_or(0);
        seconds
            .saturating_mul(1_000_000)
            .saturating_add(microseconds)
    }
    let process = read(libc::RUSAGE_SELF)?;
    let children = read(libc::RUSAGE_CHILDREN)?;
    let rss = u64::try_from(process.ru_maxrss.max(children.ru_maxrss)).unwrap_or(0);
    #[cfg(not(target_os = "macos"))]
    let rss = rss.saturating_mul(1024);
    Ok(UsageSnapshot {
        user_microseconds: timeval_microseconds(process.ru_utime)
            .saturating_add(timeval_microseconds(children.ru_utime)),
        system_microseconds: timeval_microseconds(process.ru_stime)
            .saturating_add(timeval_microseconds(children.ru_stime)),
        maximum_resident_set_size_bytes: rss,
    })
}

fn validate_build_environment(repository_root: &Path) -> Result<(), BuildFailure> {
    let mut overrides = std::env::vars_os()
        .filter_map(|(key, _)| key.into_string().ok())
        .filter(|key| is_build_environment_override(key))
        .collect::<Vec<_>>();
    overrides.sort();
    if let Some(key) = overrides.first() {
        Err(BuildFailure::new(BuildFailureCode::InvalidArguments, key))
    } else {
        validate_pinned_toolchain(repository_root)
    }
}

fn validate_pinned_toolchain(repository_root: &Path) -> Result<(), BuildFailure> {
    let path = repository_root.join("rust-toolchain.toml");
    let metadata = fs::symlink_metadata(&path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::InvalidWorkspace, "toolchain"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 64 * 1024 {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidWorkspace,
            "toolchain",
        ));
    }
    let contents = fs::read_to_string(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::InvalidWorkspace, "toolchain"))?;
    let expected = pinned_toolchain_channel(&contents)
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::InvalidWorkspace, "toolchain"))?;
    let output = Command::new("rustc")
        .args(["--version", "--verbose"])
        .output()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "rustc-version"))?;
    let actual = std::str::from_utf8(&output.stdout)
        .ok()
        .and_then(rustc_release);
    if !output.status.success() || !output.stderr.is_empty() || actual != Some(expected) {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidWorkspace,
            "toolchain-mismatch",
        ));
    }
    Ok(())
}

fn pinned_toolchain_channel(contents: &str) -> Option<&str> {
    let mut channels = contents.lines().filter_map(|line| {
        line.trim()
            .strip_prefix("channel = \"")
            .and_then(|value| value.strip_suffix('"'))
    });
    let channel = channels.next()?;
    if channels.next().is_none()
        && !channel.is_empty()
        && channel
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        Some(channel)
    } else {
        None
    }
}

fn rustc_release(output: &str) -> Option<&str> {
    let mut releases = output
        .lines()
        .filter_map(|line| line.strip_prefix("release: "));
    let release = releases.next()?;
    if releases.next().is_none() && !release.is_empty() {
        Some(release)
    } else {
        None
    }
}

fn is_build_environment_override(key: &str) -> bool {
    matches!(
        key,
        "MACOSX_DEPLOYMENT_TARGET"
            | "CARGO_TARGET_DIR"
            | "CARGO_BUILD_JOBS"
            | "CARGO_BUILD_TARGET"
            | "CARGO_INCREMENTAL"
            | "RUSTFLAGS"
            | "RUSTDOCFLAGS"
            | "CARGO_ENCODED_RUSTFLAGS"
            | "RUSTC"
            | "RUSTC_BOOTSTRAP"
            | "RUSTC_WRAPPER"
            | "RUSTC_WORKSPACE_WRAPPER"
            | "CC"
            | "CXX"
            | "CFLAGS"
            | "CXXFLAGS"
            | "LDFLAGS"
            | "CPPFLAGS"
            | "CPATH"
            | "LIBRARY_PATH"
            | "CMAKE_PREFIX_PATH"
            | "CMAKE_TOOLCHAIN_FILE"
    ) || key.starts_with("CARGO_PROFILE_")
        || key.starts_with("CARGO_TARGET_")
        || key.starts_with("CARGO_BUILD_")
}

fn archive_build_records(
    repository_root: &Path,
    report: &BuildExecutionReportV1,
) -> Result<(), BuildFailure> {
    let receipts = repository_root.join(&report.plan.cache.receipts_root);
    let reports = repository_root
        .join(&report.plan.cache.reports_root)
        .join(&report.report_id.0);
    fs::create_dir_all(&receipts)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "receipts"))?;
    fs::create_dir_all(&reports)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "reports"))?;
    write_or_verify(
        &receipts.join(format!("{}.json", report.receipt.receipt_id.0)),
        &pretty_json(&report.receipt)?,
    )?;
    write_or_verify(&reports.join("plan.json"), &pretty_json(&report.plan)?)?;
    write_or_verify(
        &reports.join("source-manifest.json"),
        &pretty_json(&report.source_manifest)?,
    )?;
    write_or_verify(
        &reports.join("receipt.json"),
        &pretty_json(&report.receipt)?,
    )?;
    write_or_verify(&reports.join("report.json"), &pretty_json(report)?)?;
    Ok(())
}

fn create_cache_directories(
    repository_root: &Path,
    plan: &BuildPlanV1,
    trace: &mut BuildTrace,
) -> Result<(), BuildFailure> {
    let mut paths = vec![
        ("host".to_owned(), &plan.cache.host_target),
        ("frontend".to_owned(), &plan.cache.frontend_cache),
        ("receipts".to_owned(), &plan.cache.receipts_root),
        ("reports".to_owned(), &plan.cache.reports_root),
    ];
    if plan.cache.worker_targets.len() != plan.worker_groups.len() {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "worker-cache-count",
        ));
    }
    paths.extend(
        plan.cache
            .worker_targets
            .iter()
            .zip(&plan.worker_groups)
            .map(|(path, worker)| (format!("worker:{}", worker.worker_group_id), path)),
    );
    for (role, path) in paths {
        let absolute = repository_root.join(path);
        let state = if fs::symlink_metadata(&absolute).is_ok() {
            BuildCacheStateV1::Existing
        } else {
            BuildCacheStateV1::Created
        };
        ensure_workspace_directory(repository_root, Path::new(path))?;
        let metadata = fs::symlink_metadata(&absolute)
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "cache"))?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "cache-type",
            ));
        }
        trace.cache_observations.push(BuildCacheObservationV1 {
            role,
            path: path.clone(),
            state,
        });
    }
    trace
        .cache_observations
        .sort_by(|left, right| left.role.cmp(&right.role));
    Ok(())
}

fn ensure_workspace_directory(
    repository_root: &Path,
    relative_path: &Path,
) -> Result<(), BuildFailure> {
    validate_relative_path(relative_path)?;
    let mut current = repository_root.to_path_buf();
    for component in relative_path.components() {
        let Component::Normal(component) = component else {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "cache-path",
            ));
        };
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if !metadata.is_dir() || metadata.file_type().is_symlink() {
                    return Err(BuildFailure::new(
                        BuildFailureCode::StagingFailed,
                        "cache-path",
                    ));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(_) => {
                return Err(BuildFailure::new(
                    BuildFailureCode::StagingFailed,
                    "cache-path",
                ));
            }
        }
    }
    let absolute = repository_root.join(relative_path);
    fs::create_dir_all(&absolute)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "cache"))?;
    let canonical = absolute
        .canonicalize()
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "cache"))?;
    if !canonical.starts_with(repository_root) {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "cache-boundary",
        ));
    }
    Ok(())
}

fn collect_artifacts(
    root: &Path,
    excluded_paths: &[&str],
) -> Result<Vec<BuildArtifactV1>, BuildFailure> {
    let excluded = excluded_paths
        .iter()
        .map(PathBuf::from)
        .collect::<BTreeSet<_>>();
    let files = collect_tree_sources(root)?;
    Ok(files
        .into_iter()
        .filter(|file| !excluded.contains(&file.relative_path))
        .map(|file| BuildArtifactV1 {
            path: file.relative_path.to_string_lossy().into_owned(),
            bytes: file.measurement.bytes.to_string(),
            unix_mode: format!("{:04o}", file.measurement.unix_mode & 0o7777),
            sha256: file.measurement.sha256,
        })
        .collect())
}

fn collect_tree_sources(root: &Path) -> Result<Vec<TreeSource>, BuildFailure> {
    collect_tree_sources_with_options(root, false)
}

fn collect_tree_sources_with_options(
    root: &Path,
    materialize_file_symlinks: bool,
) -> Result<Vec<TreeSource>, BuildFailure> {
    fn visit(
        root: &Path,
        boundary: &Path,
        directory: &Path,
        materialize_file_symlinks: bool,
        files: &mut Vec<TreeSource>,
        total: &mut u64,
    ) -> Result<bool, BuildFailure> {
        let metadata = fs::symlink_metadata(directory)
            .map_err(|_| BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree"))?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(BuildFailure::new(
                BuildFailureCode::ActiveTreeMismatch,
                "tree",
            ));
        }
        let mut entries = fs::read_dir(directory)
            .map_err(|_| BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree"))?;
        entries.sort_by_key(|entry| entry.file_name());
        let mut nonempty = false;
        for entry in entries {
            nonempty = true;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path)
                .map_err(|_| BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree"))?;
            if metadata.is_dir() && !metadata.file_type().is_symlink() {
                if !visit(
                    root,
                    boundary,
                    &path,
                    materialize_file_symlinks,
                    files,
                    total,
                )? {
                    return Err(BuildFailure::new(
                        BuildFailureCode::ActiveTreeMismatch,
                        "empty-directory",
                    ));
                }
            } else if metadata.is_file() && !metadata.file_type().is_symlink() {
                if files.len() >= MAX_STAGED_FILES {
                    return Err(BuildFailure::new(
                        BuildFailureCode::ActiveTreeMismatch,
                        "file-count",
                    ));
                }
                let measurement = measure_regular_file(&path, MAX_ARTIFACT_FILE_BYTES)?;
                *total = total.checked_add(measurement.bytes).ok_or_else(|| {
                    BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree-bytes")
                })?;
                if *total > MAX_STAGED_BYTES {
                    return Err(BuildFailure::new(
                        BuildFailureCode::ActiveTreeMismatch,
                        "tree-bytes",
                    ));
                }
                let relative = path.strip_prefix(root).map_err(|_| {
                    BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree-path")
                })?;
                validate_relative_path(relative)?;
                files.push(TreeSource {
                    relative_path: relative.to_path_buf(),
                    source_path: path,
                    measurement,
                });
            } else if metadata.file_type().is_symlink() && materialize_file_symlinks {
                let target = fs::read_link(&path).map_err(|_| {
                    BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree-symlink")
                })?;
                if target.is_absolute() {
                    return Err(BuildFailure::new(
                        BuildFailureCode::ActiveTreeMismatch,
                        "tree-symlink",
                    ));
                }
                let source_path = path.canonicalize().map_err(|_| {
                    BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree-symlink")
                })?;
                if !source_path.starts_with(boundary) {
                    return Err(BuildFailure::new(
                        BuildFailureCode::ActiveTreeMismatch,
                        "tree-symlink-boundary",
                    ));
                }
                let measurement = measure_regular_file(&source_path, MAX_ARTIFACT_FILE_BYTES)?;
                *total = total.checked_add(measurement.bytes).ok_or_else(|| {
                    BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree-bytes")
                })?;
                if files.len() >= MAX_STAGED_FILES || *total > MAX_STAGED_BYTES {
                    return Err(BuildFailure::new(
                        BuildFailureCode::ActiveTreeMismatch,
                        "tree-bound",
                    ));
                }
                let relative = path.strip_prefix(root).map_err(|_| {
                    BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree-path")
                })?;
                validate_relative_path(relative)?;
                files.push(TreeSource {
                    relative_path: relative.to_path_buf(),
                    source_path,
                    measurement,
                });
            } else {
                return Err(BuildFailure::new(
                    BuildFailureCode::ActiveTreeMismatch,
                    "special-file",
                ));
            }
        }
        Ok(nonempty)
    }

    let boundary = root
        .canonicalize()
        .map_err(|_| BuildFailure::new(BuildFailureCode::ActiveTreeMismatch, "tree"))?;
    let mut files = Vec::new();
    let mut total = 0;
    if !visit(
        root,
        &boundary,
        root,
        materialize_file_symlinks,
        &mut files,
        &mut total,
    )? {
        return Err(BuildFailure::new(
            BuildFailureCode::ActiveTreeMismatch,
            "empty-tree",
        ));
    }
    files.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(files)
}

fn validate_prepared_tree(tree: &PreparedTree) -> Result<(), BuildFailure> {
    if tree.files.is_empty() || tree.files.len() > MAX_STAGED_FILES {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "prepared-file-count",
        ));
    }
    let mut paths = BTreeSet::new();
    let mut folded = BTreeSet::new();
    let mut total = 0u64;
    for file in &tree.files {
        validate_relative_path(&file.relative_path)?;
        let path = file.relative_path.to_string_lossy().into_owned();
        if !paths.insert(path.clone()) || !folded.insert(path.to_ascii_lowercase()) {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "duplicate-artifact",
            ));
        }
        let bytes = match &file.content {
            PreparedFileContent::Bytes(bytes) => bytes.len() as u64,
            PreparedFileContent::Copy(path) => {
                measure_regular_file(path, MAX_ARTIFACT_FILE_BYTES)?.bytes
            }
        };
        total = total
            .checked_add(bytes)
            .ok_or_else(|| BuildFailure::new(BuildFailureCode::StagingFailed, "prepared-bytes"))?;
        if total > MAX_STAGED_BYTES || file.unix_mode & !0o7777 != 0 || file.unix_mode & 0o600 == 0
        {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "prepared-artifact",
            ));
        }
    }
    Ok(())
}

fn validate_relative_path(path: &Path) -> Result<(), BuildFailure> {
    let text = path.to_str();
    if path.as_os_str().as_bytes().len() > 4_096
        || text.is_none_or(|text| text.contains(['\n', '\r', '\0']))
        || path.is_absolute()
        || path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "artifact-path",
        ))
    } else {
        Ok(())
    }
}

fn write_prepared_file(path: &Path, prepared: &PreparedFile) -> Result<(), BuildFailure> {
    match &prepared.content {
        PreparedFileContent::Bytes(bytes) => write_new_file(path, bytes, prepared.unix_mode),
        PreparedFileContent::Copy(source) => copy_new_file(source, path, prepared.unix_mode),
    }
}

fn copy_new_file(source: &Path, destination: &Path, unix_mode: u32) -> Result<(), BuildFailure> {
    let before_identity = path_file_identity(source)?;
    let before = measure_regular_file(source, MAX_ARTIFACT_FILE_BYTES)?;
    let mut input = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(source)
        .map_err(|_| BuildFailure::new(BuildFailureCode::SourceChanged, "copy-source"))?;
    let opened_identity = object_identity(
        &input
            .metadata()
            .map_err(|_| BuildFailure::new(BuildFailureCode::SourceChanged, "copy-source"))?,
    );
    if opened_identity != before_identity {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceChanged,
            "copy-source",
        ));
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(unix_mode)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(destination)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "copy-destination"))?;
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        let read = input
            .read(&mut buffer)
            .map_err(|_| BuildFailure::new(BuildFailureCode::SourceChanged, "copy-source"))?;
        if read == 0 {
            break;
        }
        output
            .write_all(&buffer[..read])
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "copy-destination"))?;
    }
    output
        .sync_all()
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "copy-destination"))?;
    fs::set_permissions(destination, fs::Permissions::from_mode(unix_mode))
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "artifact-mode"))?;
    let after_identity = object_identity(
        &input
            .metadata()
            .map_err(|_| BuildFailure::new(BuildFailureCode::SourceChanged, "copy-source"))?,
    );
    if after_identity != opened_identity {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceChanged,
            "copy-source",
        ));
    }
    let copied = measure_regular_file(destination, MAX_ARTIFACT_FILE_BYTES)?;
    if copied.bytes != before.bytes || copied.sha256 != before.sha256 {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "copy-verification",
        ));
    }
    Ok(())
}

fn write_new_file(path: &Path, bytes: &[u8], unix_mode: u32) -> Result<(), BuildFailure> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(unix_mode)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "write-artifact"))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "write-artifact"))?;
    fs::set_permissions(path, fs::Permissions::from_mode(unix_mode))
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "artifact-mode"))
}

fn write_or_verify(path: &Path, bytes: &[u8]) -> Result<(), BuildFailure> {
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
    {
        Ok(mut file) => file
            .write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "write-report")),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let actual = read_small_regular_file(path, 64 * 1024 * 1024)?;
            if actual == bytes {
                Ok(())
            } else {
                Err(BuildFailure::new(
                    BuildFailureCode::ReceiptMismatch,
                    "existing-report",
                ))
            }
        }
        Err(_) => Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "write-report",
        )),
    }
}

fn read_small_regular_file(path: &Path, maximum: u64) -> Result<Vec<u8>, BuildFailure> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptUnavailable, "file"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > maximum {
        return Err(BuildFailure::new(
            BuildFailureCode::ReceiptMismatch,
            "file-type",
        ));
    }
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptUnavailable, "file"))?;
    let opened = file
        .metadata()
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "file"))?;
    let capacity = usize::try_from(opened.len())
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "file-size"))?;
    let mut bytes = Vec::with_capacity(capacity);
    file.read_to_end(&mut bytes)
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "file"))?;
    let after = file
        .metadata()
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "file"))?;
    if opened.dev() != after.dev()
        || opened.ino() != after.ino()
        || opened.len() != after.len()
        || opened.mtime() != after.mtime()
        || opened.mtime_nsec() != after.mtime_nsec()
        || bytes.len() as u64 != opened.len()
    {
        return Err(BuildFailure::new(BuildFailureCode::SourceChanged, "file"));
    }
    Ok(bytes)
}

fn measure_regular_file(path: &Path, maximum: u64) -> Result<FileMeasurement, BuildFailure> {
    let before = path_file_identity(path)?;
    if before.2 > maximum {
        return Err(BuildFailure::new(
            BuildFailureCode::StagingFailed,
            "artifact-size",
        ));
    }
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptUnavailable, "artifact"))?;
    let opened_metadata = file
        .metadata()
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "artifact"))?;
    if object_identity(&opened_metadata) != before {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceChanged,
            "artifact",
        ));
    }
    let mut digest = Sha256::new();
    let mut bytes = 0u64;
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "artifact"))?;
        if read == 0 {
            break;
        }
        bytes = bytes
            .checked_add(read as u64)
            .ok_or_else(|| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "artifact-size"))?;
        if bytes > maximum {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                "artifact-size",
            ));
        }
        digest.update(&buffer[..read]);
    }
    let after_metadata = file
        .metadata()
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "artifact"))?;
    if object_identity(&after_metadata) != before || bytes != before.2 {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceChanged,
            "artifact",
        ));
    }
    Ok(FileMeasurement {
        bytes,
        unix_mode: after_metadata.permissions().mode(),
        sha256: hex_digest(&digest.finalize()),
    })
}

type ObjectIdentity = (u64, u64, u64, i64, i64, i64, i64);

fn path_file_identity(path: &Path) -> Result<ObjectIdentity, BuildFailure> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptUnavailable, "artifact"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(BuildFailure::new(
            BuildFailureCode::ReceiptMismatch,
            "artifact-type",
        ));
    }
    Ok(object_identity(&metadata))
}

fn object_identity(metadata: &fs::Metadata) -> ObjectIdentity {
    (
        metadata.dev(),
        metadata.ino(),
        metadata.len(),
        metadata.mtime(),
        metadata.mtime_nsec(),
        metadata.ctime(),
        metadata.ctime_nsec(),
    )
}

fn remove_path_without_following(path: &Path) -> Result<(), std::io::Error> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn platform_directory(platform: &PlatformIdentity) -> Result<PathBuf, BuildFailure> {
    match (
        platform.operating_system.as_str(),
        platform.architecture.as_str(),
    ) {
        ("macos", "aarch64") => Ok("macos-aarch64".into()),
        ("macos", "x86_64") => Ok("macos-x86_64".into()),
        _ => Err(BuildFailure::new(
            BuildFailureCode::UnsupportedPlatform,
            "platform",
        )),
    }
}

fn pretty_json(value: &impl Serialize) -> Result<Vec<u8>, BuildFailure> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "json"))?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn digest_json(
    value: &impl Serialize,
) -> Result<prisena_format_plugin_contract::Sha256Digest, BuildFailure> {
    let bytes = serde_json::to_vec(value)
        .map_err(|_| BuildFailure::new(BuildFailureCode::ReceiptMismatch, "json"))?;
    Ok(sha256(&bytes))
}

fn receipt_identity(receipt: &BuildReceiptV1) -> prisena_format_plugin_contract::Sha256Digest {
    let mut material = Sha256::new();
    material.update(b"prisena-format-build-receipt-v1\0");
    update_length_prefixed(&mut material, receipt.schema_version.as_bytes());
    update_length_prefixed(&mut material, receipt.workspace_sha256.0.as_bytes());
    update_length_prefixed(&mut material, receipt.plan_sha256.0.as_bytes());
    update_length_prefixed(&mut material, receipt.source_manifest_sha256.0.as_bytes());
    material.update((receipt.artifacts.len() as u64).to_be_bytes());
    for artifact in &receipt.artifacts {
        update_length_prefixed(&mut material, artifact.path.as_bytes());
        update_length_prefixed(&mut material, artifact.bytes.as_bytes());
        update_length_prefixed(&mut material, artifact.unix_mode.as_bytes());
        update_length_prefixed(&mut material, artifact.sha256.0.as_bytes());
    }
    hex_digest(&material.finalize())
}

fn workspace_identity(repository_root: &Path) -> prisena_format_plugin_contract::Sha256Digest {
    let mut material = Sha256::new();
    material.update(b"prisena-format-build-worktree-v1\0");
    update_length_prefixed(&mut material, repository_root.as_os_str().as_bytes());
    hex_digest(&material.finalize())
}

fn artifact_content_identity(
    artifacts: &[ArtifactFileDeclarationV1],
) -> prisena_format_plugin_contract::Sha256Digest {
    let mut artifacts = artifacts.iter().collect::<Vec<_>>();
    artifacts.sort_by(|left, right| left.path.cmp(&right.path));
    let mut material = Sha256::new();
    material.update(b"prisena-format-artifact-content-v1\0");
    material.update((artifacts.len() as u64).to_be_bytes());
    for artifact in artifacts {
        for value in [
            artifact.artifact_id.as_bytes(),
            artifact_role_name(artifact.role).as_bytes(),
            artifact.path.as_bytes(),
            artifact.sha256.0.as_bytes(),
        ] {
            update_length_prefixed(&mut material, value);
        }
        let bytes = artifact.bytes.parse::<u64>().unwrap_or(u64::MAX);
        let mode = u32::from_str_radix(&artifact.unix_mode, 8).unwrap_or(u32::MAX);
        material.update(bytes.to_be_bytes());
        material.update(mode.to_be_bytes());
    }
    hex_digest(&material.finalize())
}

fn artifact_role_name(role: ArtifactFileRole) -> &'static str {
    match role {
        ArtifactFileRole::Worker => "worker",
        ArtifactFileRole::Helper => "helper",
        ArtifactFileRole::PrivateSchema => "privateSchema",
        ArtifactFileRole::Resource => "resource",
        ArtifactFileRole::Notice => "notice",
        ArtifactFileRole::Provenance => "provenance",
    }
}

fn update_length_prefixed(material: &mut Sha256, value: &[u8]) {
    material.update((value.len() as u64).to_be_bytes());
    material.update(value);
}

fn hex_digest(bytes: &[u8]) -> prisena_format_plugin_contract::Sha256Digest {
    let mut value = String::with_capacity(bytes.len() * 2);
    use std::fmt::Write as _;
    for byte in bytes {
        write!(&mut value, "{byte:02x}").expect("writing to a String cannot fail");
    }
    prisena_format_plugin_contract::Sha256Digest(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BuildProfileV1, BuildSelection};
    use prisena_format_plugin_contract::CoarseBuildGroupKind;
    use std::os::unix::fs::symlink;

    fn test_plan(root: &Path) -> BuildPlanV1 {
        let workspace = FormatBuildWorkspace {
            repository_root: root.to_path_buf(),
        };
        workspace
            .plan(BuildRequest::for_current_platform(
                BuildSelection::HostOnly,
                Vec::new(),
                BuildProfileV1::Dev,
            ))
            .unwrap()
    }

    #[test]
    fn atomic_active_tree_replaces_extra_files_and_receipt_verifies() {
        let root = fixture_repository();
        let workspace = FormatBuildWorkspace::open(root.path()).unwrap();
        let request = BuildRequest::for_current_platform(
            BuildSelection::HostOnly,
            Vec::new(),
            BuildProfileV1::Dev,
        );
        let first = workspace.prepare(request.clone()).unwrap();
        let active = root
            .path()
            .join(test_plan(root.path()).cache.active_staging_root);
        fs::write(active.join("format-plugins/extra"), b"extra").unwrap();
        let second = workspace.prepare(request.clone()).unwrap();
        assert_eq!(first.receipt_id, second.receipt_id);
        assert!(!active.join("format-plugins/extra").exists());
        assert_eq!(workspace.verify(request).unwrap(), second);
    }

    #[test]
    fn active_tree_or_source_drift_invalidates_the_receipt() {
        let root = fixture_repository();
        let workspace = FormatBuildWorkspace::open(root.path()).unwrap();
        let request = BuildRequest::for_current_platform(
            BuildSelection::HostOnly,
            Vec::new(),
            BuildProfileV1::Dev,
        );
        workspace.prepare(request.clone()).unwrap();
        let plan = workspace.plan(request.clone()).unwrap();
        let active = root.path().join(plan.cache.active_staging_root);
        fs::write(
            active
                .join("format-plugins")
                .join(platform_directory(&plan.platform).unwrap())
                .join("inventory.json"),
            b"{}",
        )
        .unwrap();
        assert_eq!(
            workspace.verify(request.clone()).unwrap_err().code,
            BuildFailureCode::ActiveTreeMismatch
        );
        workspace.prepare(request.clone()).unwrap();
        fs::create_dir(root.path().join("docs")).unwrap();
        fs::write(root.path().join("docs/irrelevant.md"), b"irrelevant").unwrap();
        assert!(workspace.verify(request.clone()).is_ok());
        fs::write(root.path().join("src/input.ts"), b"changed").unwrap();
        assert_eq!(
            plan.cache.cache_cohort_sha256,
            workspace
                .plan(request.clone())
                .unwrap()
                .cache
                .cache_cohort_sha256
        );
        assert_eq!(
            workspace.verify(request).unwrap_err().code,
            BuildFailureCode::ReceiptMismatch
        );
    }

    #[test]
    fn active_tree_rejects_empty_directories_and_symlinks() {
        let root = fixture_repository();
        let workspace = FormatBuildWorkspace::open(root.path()).unwrap();
        let request = BuildRequest::for_current_platform(
            BuildSelection::HostOnly,
            Vec::new(),
            BuildProfileV1::Dev,
        );
        workspace.prepare(request.clone()).unwrap();
        let active = root.path().join(
            workspace
                .plan(request.clone())
                .unwrap()
                .cache
                .active_staging_root,
        );
        fs::set_permissions(
            active.join(ACTIVE_RECEIPT_FILE),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        assert_eq!(
            workspace.verify(request.clone()).unwrap_err().code,
            BuildFailureCode::ReceiptMismatch
        );
        workspace.prepare(request.clone()).unwrap();
        fs::create_dir(active.join("format-plugins/empty")).unwrap();
        assert_eq!(
            workspace.verify(request.clone()).unwrap_err().code,
            BuildFailureCode::ActiveTreeMismatch
        );
        workspace.prepare(request.clone()).unwrap();
        symlink(
            "inventory.json",
            active
                .join("format-plugins")
                .join(
                    platform_directory(&workspace.plan(request.clone()).unwrap().platform).unwrap(),
                )
                .join("inventory-link"),
        )
        .unwrap();
        assert_eq!(
            workspace.verify(request).unwrap_err().code,
            BuildFailureCode::ActiveTreeMismatch
        );
    }

    #[test]
    fn receipt_is_bound_to_one_canonical_worktree() {
        let first_root = fixture_repository();
        let second_root = fixture_repository();
        let first = FormatBuildWorkspace::open(first_root.path()).unwrap();
        let second = FormatBuildWorkspace::open(second_root.path()).unwrap();
        let request = BuildRequest::for_current_platform(
            BuildSelection::HostOnly,
            Vec::new(),
            BuildProfileV1::Dev,
        );
        first.prepare(request.clone()).unwrap();
        let first_active = first_root.path().join(
            first
                .plan(request.clone())
                .unwrap()
                .cache
                .active_staging_root,
        );
        let second_active = second_root.path().join(
            second
                .plan(request.clone())
                .unwrap()
                .cache
                .active_staging_root,
        );
        copy_regular_tree(&first_active, &second_active);
        let failure = second.verify(request).unwrap_err();
        assert_eq!(failure.code, BuildFailureCode::ReceiptMismatch);
    }

    #[test]
    fn prepare_keeps_tracked_plugin_resources_unchanged_and_writes_complete_report() {
        let root = fixture_repository();
        let tracked = root
            .path()
            .join("src-tauri/resources/format-plugins/formatPluginStartup.generated.ts");
        let before = fs::read(&tracked).unwrap();
        let workspace = FormatBuildWorkspace::open(root.path()).unwrap();
        let request = BuildRequest::for_current_platform(
            BuildSelection::HostOnly,
            Vec::new(),
            BuildProfileV1::Dev,
        );
        let receipt = workspace.prepare(request.clone()).unwrap();
        assert_eq!(fs::read(&tracked).unwrap(), before);
        let reports = root
            .path()
            .join(workspace.plan(request).unwrap().cache.reports_root);
        let report_paths = fs::read_dir(reports)
            .unwrap()
            .map(|entry| entry.unwrap().path().join("report.json"))
            .filter(|path| path.is_file())
            .collect::<Vec<_>>();
        assert_eq!(report_paths.len(), 1);
        let report: BuildExecutionReportV1 =
            serde_json::from_slice(&fs::read(&report_paths[0]).unwrap()).unwrap();
        assert_eq!(report.schema_version, BUILD_REPORT_SCHEMA_V1);
        assert_eq!(report.receipt, receipt);
        assert!(report.commands.is_empty());
        assert!(report.cargo_units.is_empty());
        assert!(report.cargo_timing_units.is_empty());
        assert_eq!(report.helper_work.len(), HELPERS.len());
        assert_eq!(report.frontend_work.state, BuildWorkStateV1::NotRun);
        assert!(
            report
                .resource_usage
                .wall_milliseconds
                .parse::<u64>()
                .is_ok()
        );
    }

    #[test]
    fn helper_collection_materializes_only_contained_file_symlinks() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("legal")).unwrap();
        fs::write(root.path().join("license"), b"license").unwrap();
        symlink("../license", root.path().join("legal/LICENSE")).unwrap();
        assert!(collect_tree_sources(root.path()).is_err());
        let sources = collect_tree_sources_with_options(root.path(), true).unwrap();
        let link = sources
            .iter()
            .find(|source| source.relative_path == Path::new("legal/LICENSE"))
            .unwrap();
        assert_eq!(fs::read(&link.source_path).unwrap(), b"license");

        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("outside"), b"outside").unwrap();
        symlink(outside.path().join("outside"), root.path().join("external")).unwrap();
        assert!(collect_tree_sources_with_options(root.path(), true).is_err());
    }

    #[test]
    fn only_declared_build_environment_keys_are_treated_as_overrides() {
        for key in [
            "CARGO_TARGET_DIR",
            "CARGO_PROFILE_DEV_DEBUG",
            "CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER",
            "CARGO_BUILD_RUSTC",
            "RUSTFLAGS",
            "RUSTC",
            "RUSTC_WRAPPER",
            "MACOSX_DEPLOYMENT_TARGET",
            "CMAKE_TOOLCHAIN_FILE",
        ] {
            assert!(is_build_environment_override(key), "{key}");
        }
        for key in ["RUST_LOG", "PATH", "HOME", "AWS_SECRET_ACCESS_KEY"] {
            assert!(!is_build_environment_override(key), "{key}");
        }
        assert_eq!(
            pinned_toolchain_channel("[toolchain]\nchannel = \"1.94.0\"\n"),
            Some("1.94.0")
        );
        assert_eq!(
            rustc_release("rustc 1.94.0\nrelease: 1.94.0\n"),
            Some("1.94.0")
        );
    }

    #[test]
    fn cache_paths_cannot_escape_through_a_worktree_symlink() {
        let root = fixture_repository();
        let outside = tempfile::tempdir().unwrap();
        symlink(outside.path(), root.path().join(".scratch")).unwrap();
        let workspace = FormatBuildWorkspace::open(root.path()).unwrap();
        let request = BuildRequest::for_current_platform(
            BuildSelection::HostOnly,
            Vec::new(),
            BuildProfileV1::Dev,
        );
        let failure = workspace.prepare(request).unwrap_err();
        assert_eq!(failure.code, BuildFailureCode::StagingFailed);
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[test]
    fn unmigrated_selection_fails_before_cache_or_helper_side_effects() {
        let root = fixture_repository();
        let workspace = FormatBuildWorkspace::open(root.path()).unwrap();
        let request = BuildRequest::for_current_platform(
            BuildSelection::Formats(vec![crate::model::RequestedFormatSelection {
                format_id: "orc".into(),
                groups: vec![CoarseBuildGroupKind::Generate],
            }]),
            Vec::new(),
            BuildProfileV1::Dev,
        );
        let failure = workspace.prepare(request).unwrap_err();
        assert_eq!(failure.code, BuildFailureCode::FormatNotMigrated);
        assert!(!root.path().join(".scratch").exists());
        assert!(!root.path().join(ORC_HELPER_SOURCE).exists());
    }

    #[test]
    fn command_output_reader_enforces_line_and_utf8_bounds() {
        let mut valid = BufReader::new(b"first\r\nsecond".as_slice());
        assert_eq!(
            read_bounded_utf8_line(&mut valid, 16).unwrap(),
            Some("first".into())
        );
        assert_eq!(
            read_bounded_utf8_line(&mut valid, 16).unwrap(),
            Some("second".into())
        );
        assert_eq!(read_bounded_utf8_line(&mut valid, 16).unwrap(), None);
        let mut oversized = BufReader::new(b"12345\n".as_slice());
        assert!(read_bounded_utf8_line(&mut oversized, 4).is_err());
        let mut invalid = BufReader::new([0xff, b'\n'].as_slice());
        assert!(read_bounded_utf8_line(&mut invalid, 4).is_err());
    }

    #[test]
    fn cargo_timing_parser_reads_only_the_literal_unit_array() {
        let document = br#"<script>
const UNIT_DATA = [{"name":"crate]name","version":"1.0.0","target":"","mode":"todo","start":0.12,"duration":1.5}];
globalThis.must_not_run = true;
</script>"#;
        let units = parse_cargo_timing_units(document).unwrap();
        assert_eq!(units.len(), 1);
        assert_eq!(units[0].name, "crate]name");
        assert_eq!(units[0].start_seconds, "0.12");
        assert_eq!(units[0].duration_seconds, "1.5");
        assert!(parse_cargo_timing_units(b"const UNIT_DATA = [process.exit()];").is_err());
        assert!(parse_cargo_timing_units(b"const UNIT_DATA = [] trailing").is_err());
    }

    fn copy_regular_tree(source: &Path, destination: &Path) {
        fs::create_dir_all(destination).unwrap();
        for entry in fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            let source_path = entry.path();
            let destination_path = destination.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_regular_tree(&source_path, &destination_path);
            } else {
                fs::copy(source_path, destination_path).unwrap();
            }
        }
    }

    fn fixture_repository() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        let files = [
            ("Cargo.toml", b"[workspace]\n".as_slice()),
            ("Cargo.lock", b"lock".as_slice()),
            (
                "rust-toolchain.toml",
                b"[toolchain]\nchannel = \"1.94.0\"\n".as_slice(),
            ),
            ("bun.lock", b"bun".as_slice()),
            ("package.json", b"{}".as_slice()),
            (
                "src-tauri/resources/format-plugins/formatPluginStartup.generated.ts",
                b"generated".as_slice(),
            ),
            ("src/input.ts", b"source".as_slice()),
        ];
        for (path, bytes) in files {
            let path = root.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        let status = Command::new("git")
            .arg("-C")
            .arg(root.path())
            .args(["init", "--quiet"])
            .status()
            .unwrap();
        assert!(status.success());
        root
    }
}
