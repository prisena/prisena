//! Build the fixed default Worker executable, ask it for its package
//! declaration, validate that declaration against the plan and render the
//! package files (executable, operation catalog, helper manifests, package
//! manifest) plus the inventory entry the host admits (ADR-0144).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use prisena_format_plugin_contract::{
    ArtifactFileDeclarationV1, ArtifactFileRole, ArtifactIdentity, FormatContributionV1,
    FormatPackageManifestV1, FormatProviderV1, MAX_ARTIFACT_FILE_BYTES,
    MAX_PRIVATE_ROLES_PER_PROVIDER, MAX_WORKER_PACKAGE_DECLARATION_BYTES,
    OPERATION_CATALOG_ARTIFACT_ID_V1, PACKAGE_SCHEMA_V1, SelectedPackageV1,
    SelectedWorkerDeclarationV1, SelectedWorkerOperationV1, Sha256Digest, SourceMode,
    WORKER_PACKAGE_DECLARATION_SCHEMA_V1, WorkerPackageDeclarationV1, managed_function_catalog_v1,
    managed_operation_protocol_policy_v1, validate_operation_catalog_v1,
};

use crate::executor::{BuildExecutor, BuildTrace, CargoBuildRequest};
use crate::identity::{artifact_content_identity, pretty_json, sha256};
use crate::model::{
    ApplicationBuildPlanV2, BuildArtifactRoleV2, BuildFailure, BuildFailureCode, PlannedWorkerV2,
    PreparedFile, PreparedFileContent,
};
use crate::plan::platform_directory;
use crate::recognizers::{recognition_bounds, recognizers_for};
use crate::tree::{measure_regular_file, read_small_regular_file, verify_macho_architecture};

pub(crate) const FORMAT_TREE: &str = "format-plugins";
pub(crate) const HELPER_MANIFEST_FILE: &str = "manifest.json";
pub(crate) const WORKER_EXECUTABLE_ARTIFACT_ID: &str = "worker.main";
const MAX_HELPER_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;

/// One rendered Worker package: its inventory entry, the files to stage below
/// `format-plugins/<platform>/`, and the operation catalog identity the
/// receipt records.
pub(crate) struct RenderedWorkerPackage {
    pub package: SelectedPackageV1,
    pub files: Vec<PreparedFile>,
    pub operation_catalog_sha256: Sha256Digest,
}

pub(crate) fn build_worker_package(
    repository_root: &Path,
    plan: &ApplicationBuildPlanV2,
    worker: &PlannedWorkerV2,
    target_directory: &str,
    executor: &dyn BuildExecutor,
    trace: &mut BuildTrace,
) -> Result<RenderedWorkerPackage, BuildFailure> {
    let target = repository_root.join(target_directory);
    executor.cargo_build(
        repository_root,
        &CargoBuildRequest {
            role: format!("worker:{}", worker.worker_group_id),
            package: worker.cargo_package.clone(),
            executable: worker.executable.clone(),
            default_features: false,
            features: worker.cargo_features.clone(),
            profile: plan.profile,
            target_directory: target.clone(),
            extra_arguments: Vec::new(),
        },
        trace,
    )?;
    let executable = target
        .join(plan.profile.cargo_directory())
        .join(&worker.executable);
    verify_macho_architecture(&executable, &plan.platform)?;
    let before = measure_regular_file(&executable, MAX_ARTIFACT_FILE_BYTES)?;
    let declaration = executor.worker_declaration(&executable, trace)?;
    let declaration = parse_declaration(&declaration)?;
    validate_declaration(plan, worker, &declaration)?;
    let after = measure_regular_file(&executable, MAX_ARTIFACT_FILE_BYTES)?;
    if before != after {
        return Err(BuildFailure::new(
            BuildFailureCode::SourceChanged,
            "worker-executable",
        ));
    }
    render_package(
        repository_root,
        plan,
        worker,
        executable,
        after.bytes,
        after.sha256,
        declaration,
    )
}

fn parse_declaration(bytes: &[u8]) -> Result<WorkerPackageDeclarationV1, BuildFailure> {
    if bytes.is_empty() || bytes.len() as u64 > MAX_WORKER_PACKAGE_DECLARATION_BYTES {
        return Err(BuildFailure::new(
            BuildFailureCode::WorkerDeclarationInvalid,
            "declaration-size",
        ));
    }
    serde_json::from_slice(bytes).map_err(|_| {
        BuildFailure::new(
            BuildFailureCode::WorkerDeclarationInvalid,
            "declaration-json",
        )
    })
}

/// The declaration must reproduce the plan exactly; the plan never adopts what
/// the executable happens to say (ADR-0144).
pub(crate) fn validate_declaration(
    plan: &ApplicationBuildPlanV2,
    worker: &PlannedWorkerV2,
    declaration: &WorkerPackageDeclarationV1,
) -> Result<(), BuildFailure> {
    let invalid = |subject: &'static str| {
        BuildFailure::new(BuildFailureCode::WorkerDeclarationInvalid, subject)
    };
    if declaration.schema_version != WORKER_PACKAGE_DECLARATION_SCHEMA_V1 {
        return Err(invalid("declaration-schema"));
    }
    if declaration.platform != plan.platform {
        return Err(invalid("declaration-platform"));
    }
    if declaration.startup_contract != plan.input_identities.startup_contract {
        return Err(invalid("declaration-startup-contract"));
    }
    if declaration.function_catalog_sha256 != plan.input_identities.function_catalog_sha256 {
        return Err(invalid("declaration-function-catalog"));
    }
    if declaration.worker_group_id != worker.worker_group_id {
        return Err(invalid("declaration-worker-group"));
    }
    if sorted_unique(&declaration.format_ids)? != worker.format_ids {
        return Err(invalid("declaration-formats"));
    }
    if sorted_unique(&declaration.provided_function_ids)? != worker.function_ids {
        return Err(invalid("declaration-functions"));
    }
    let mut declared_groups = declaration.build_groups.clone();
    declared_groups.sort();
    let mut planned_groups = worker.build_groups.clone();
    planned_groups.sort();
    declared_groups.dedup();
    if declared_groups != planned_groups {
        return Err(invalid("declaration-build-groups"));
    }
    let roles = sorted_unique(&declaration.compiled_private_roles)?;
    if roles.is_empty() || roles.len() > MAX_PRIVATE_ROLES_PER_PROVIDER {
        return Err(invalid("declaration-private-roles"));
    }
    validate_operation_catalog_v1(
        &declaration.operation_catalog,
        &plan.input_identities.operation_contract,
        &managed_operation_protocol_policy_v1(),
    )
    .map_err(|_| invalid("declaration-operation-catalog"))?;
    let provided = worker.function_ids.iter().collect::<BTreeSet<_>>();
    if declaration
        .operation_catalog
        .operations
        .iter()
        .any(|operation| !provided.contains(&operation.function_id))
    {
        return Err(invalid("declaration-operation-function"));
    }
    Ok(())
}

fn sorted_unique(values: &[String]) -> Result<Vec<String>, BuildFailure> {
    let mut sorted = values.to_vec();
    sorted.sort();
    let length = sorted.len();
    sorted.dedup();
    if sorted.len() != length {
        return Err(BuildFailure::new(
            BuildFailureCode::WorkerDeclarationInvalid,
            "declaration-duplicate",
        ));
    }
    Ok(sorted)
}

fn render_package(
    repository_root: &Path,
    plan: &ApplicationBuildPlanV2,
    worker: &PlannedWorkerV2,
    executable_path: PathBuf,
    executable_bytes: u64,
    executable_sha256: Sha256Digest,
    declaration: WorkerPackageDeclarationV1,
) -> Result<RenderedWorkerPackage, BuildFailure> {
    let platform_root = PathBuf::from(FORMAT_TREE).join(platform_directory(&plan.platform)?);
    let package_directory = Path::new(&worker.package_directory);
    let executable_relative = package_directory.join(&worker.executable);
    let operation_catalog_relative = package_directory.join("operation-catalog.json");
    let manifest_relative = package_directory.join("manifest.json");

    let operation_catalog_bytes = pretty_json(&declaration.operation_catalog)?;
    let operation_catalog_sha256 = sha256(&operation_catalog_bytes);
    let mut artifact_files = vec![
        ArtifactFileDeclarationV1 {
            artifact_id: WORKER_EXECUTABLE_ARTIFACT_ID.into(),
            role: ArtifactFileRole::Worker,
            path: relative_string(&executable_relative)?,
            bytes: executable_bytes.to_string(),
            unix_mode: "0700".into(),
            sha256: executable_sha256,
        },
        ArtifactFileDeclarationV1 {
            artifact_id: OPERATION_CATALOG_ARTIFACT_ID_V1.into(),
            role: ArtifactFileRole::PrivateSchema,
            path: relative_string(&operation_catalog_relative)?,
            bytes: operation_catalog_bytes.len().to_string(),
            unix_mode: "0644".into(),
            sha256: operation_catalog_sha256.clone(),
        },
    ];
    let mut files = vec![
        PreparedFile {
            relative_path: platform_root.join(&executable_relative),
            role: BuildArtifactRoleV2::WorkerPackage,
            content: PreparedFileContent::Copy(executable_path),
            unix_mode: 0o700,
        },
        PreparedFile {
            relative_path: platform_root.join(&operation_catalog_relative),
            role: BuildArtifactRoleV2::WorkerPackage,
            content: PreparedFileContent::Bytes(operation_catalog_bytes),
            unix_mode: 0o644,
        },
    ];

    // Every helper the Worker owns contributes its complete-tree manifest as
    // one Helper artifact, binding the closure identity into the package.
    for helper_id in &worker.helper_ids {
        let helper = plan
            .helpers
            .iter()
            .find(|helper| {
                helper.helper_id == *helper_id
                    && helper.owning_worker_group_id == worker.worker_group_id
            })
            .ok_or_else(|| {
                BuildFailure::new(BuildFailureCode::InvalidCatalog, helper_id.as_str())
            })?;
        let manifest_path = repository_root
            .join(&helper.source_root)
            .join(HELPER_MANIFEST_FILE);
        let manifest_bytes = read_small_regular_file(&manifest_path, MAX_HELPER_MANIFEST_BYTES)
            .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, helper_id.as_str()))?;
        if manifest_bytes.is_empty()
            || serde_json::from_slice::<serde_json::Value>(&manifest_bytes).is_err()
        {
            return Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                helper_id.as_str(),
            ));
        }
        let relative = package_directory
            .join("helpers")
            .join(format!("{helper_id}.json"));
        artifact_files.push(ArtifactFileDeclarationV1 {
            artifact_id: helper_id.clone(),
            role: ArtifactFileRole::Helper,
            path: relative_string(&relative)?,
            bytes: manifest_bytes.len().to_string(),
            unix_mode: "0644".into(),
            sha256: sha256(&manifest_bytes),
        });
        files.push(PreparedFile {
            relative_path: platform_root.join(&relative),
            role: BuildArtifactRoleV2::WorkerPackage,
            content: PreparedFileContent::Bytes(manifest_bytes),
            unix_mode: 0o644,
        });
    }

    let mut functions_by_format: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let catalog = managed_function_catalog_v1();
    for function in &catalog.functions {
        if worker.function_ids.contains(&function.function_id) {
            functions_by_format
                .entry(function.owner_format_id.as_str())
                .or_default()
                .push(function.function_id.clone());
        }
    }
    let mut formats = Vec::with_capacity(worker.format_ids.len());
    let mut recognition_rule_count = 0usize;
    let mut recognition_magic_bytes = 0usize;
    for format_id in &worker.format_ids {
        let provided_functions = functions_by_format
            .remove(format_id.as_str())
            .filter(|functions| !functions.is_empty())
            .ok_or_else(|| {
                BuildFailure::new(BuildFailureCode::InvalidCatalog, format_id.as_str())
            })?;
        let frontend_contract_sha256 = worker
            .frontend_contracts
            .iter()
            .find(|contract| contract.format_id == *format_id)
            .map(|contract| contract.frontend_contract_sha256.clone())
            .ok_or_else(|| {
                BuildFailure::new(BuildFailureCode::InvalidCatalog, format_id.as_str())
            })?;
        let recognizers = recognizers_for(format_id)?;
        let (rules, magic) = recognition_bounds(&recognizers);
        recognition_rule_count += rules;
        recognition_magic_bytes += magic;
        formats.push(FormatContributionV1 {
            format_id: format_id.clone(),
            frontend_contract_sha256,
            provided_functions,
            source_modes: vec![SourceMode::LocalFd, SourceMode::RemoteProxy],
            recognizers,
        });
    }
    if !functions_by_format.is_empty() {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidCatalog,
            "unowned-function",
        ));
    }

    let manifest = FormatPackageManifestV1 {
        schema_version: PACKAGE_SCHEMA_V1.into(),
        package_id: worker.package_id.clone(),
        startup_contract: plan.input_identities.startup_contract.clone(),
        platform: plan.platform.clone(),
        provider: FormatProviderV1::WorkerGroup {
            worker_group_id: worker.worker_group_id.clone(),
            build_groups: worker.build_groups.clone(),
            compiled_private_roles: sorted_unique(&declaration.compiled_private_roles)?,
            executable_path: relative_string(&executable_relative)?,
        },
        artifact_files: artifact_files.clone(),
        formats,
    };
    let manifest_bytes = pretty_json(&manifest)?;
    let manifest_sha256 = sha256(&manifest_bytes);
    files.push(PreparedFile {
        relative_path: platform_root.join(&manifest_relative),
        role: BuildArtifactRoleV2::WorkerPackage,
        content: PreparedFileContent::Bytes(manifest_bytes),
        unix_mode: 0o644,
    });

    let mut artifact_paths = artifact_files
        .iter()
        .map(|artifact| artifact.path.clone())
        .collect::<Vec<_>>();
    artifact_paths.sort();
    let artifact_total_bytes = artifact_files
        .iter()
        .try_fold(0u64, |total, artifact| {
            artifact
                .bytes
                .parse::<u64>()
                .ok()
                .and_then(|bytes| total.checked_add(bytes))
        })
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::StagingFailed, "artifact-bytes"))?;
    let package = SelectedPackageV1 {
        entry_id: worker.entry_id.clone(),
        display_name: worker.display_name.clone(),
        launch_policy: worker.launch_policy,
        manifest_path: relative_string(&manifest_relative)?,
        expected_artifact: ArtifactIdentity {
            manifest_sha256,
            content_sha256: artifact_content_identity(&artifact_files),
        },
        selected_functions: worker.function_ids.clone(),
        expected_worker: Some(SelectedWorkerDeclarationV1 {
            package_id: worker.package_id.clone(),
            worker_group_id: worker.worker_group_id.clone(),
            format_ids: worker.format_ids.clone(),
            inspection_target_kinds: declaration
                .operation_catalog
                .inspection_target_kinds
                .clone(),
            provided_function_ids: worker.function_ids.clone(),
            operations: declaration
                .operation_catalog
                .operations
                .iter()
                .map(|operation| SelectedWorkerOperationV1 {
                    operation_key: operation.operation_key.clone(),
                    function_id: operation.function_id.clone(),
                    class: operation.class,
                })
                .collect(),
            artifact_file_count: artifact_paths.len(),
            artifact_paths,
            artifact_total_bytes: artifact_total_bytes.to_string(),
            recognition_rule_count,
            recognition_magic_bytes,
        }),
    };
    Ok(RenderedWorkerPackage {
        package,
        files,
        operation_catalog_sha256,
    })
}

fn relative_string(path: &Path) -> Result<String, BuildFailure> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::StagingFailed, "artifact-path"))
}
