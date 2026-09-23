use std::collections::BTreeSet;

use prisena_format_plugin_contract::{
    CoarseBuildGroup, CoarseBuildGroupKind, FunctionCatalogV1, PlatformIdentity, Sha256Digest,
    WorkerLaunchPolicyV1, managed_function_catalog_sha256, managed_function_catalog_v1,
    managed_operation_contract_identity_v1, managed_startup_contract_identity_v1,
};
use prisena_format_plugin_host::HostCatalog;
use serde::Serialize;

use crate::identity::sha256;
use crate::model::{
    APPLICATION_BUILD_PLAN_SCHEMA_V3, ApplicationBuildPlanV3, BUILD_SELECTION_SCHEMA_V1,
    BuildCacheLayoutV2, BuildFailure, BuildFailureCode, BuildInputIdentitiesV3, BuildRequest,
    BuildSelectionV1, PlannedApplicationV2, PlannedFrontendContractV2, PlannedFrontendV2,
    PlannedHostV2, PlannedWorkerV2,
};

/// Fixed host and package shape; public Worker capabilities are selected by
/// one checked repository-local configuration file.
pub(crate) const HOST_CARGO_PACKAGE: &str = "prisena";
pub(crate) const HOST_EXECUTABLE: &str = "prisena";
/// The host has one composition and no cohort feature; the plan records the
/// exact (empty) development feature set so the receipt cannot lie about it.
pub(crate) const HOST_CARGO_FEATURES: [&str; 0] = [];
/// Tauri embeds `frontendDist` only behind its `custom-protocol` feature; a
/// host built without it serves the development URL. The application phase
/// therefore names the feature exactly instead of relying on the Tauri CLI.
pub(crate) const HOST_APPLICATION_CARGO_FEATURES: [&str; 1] = ["tauri/custom-protocol"];
pub(crate) const HOST_TAURI_CONFIG: &str = "src-tauri/tauri.conf.json";
pub(crate) const HOST_INFO_PLIST_TEMPLATE: &str = "src-tauri/Info.plist";
pub(crate) const APPLICATION_BUNDLE_NAME: &str = "Prisena.app";
pub(crate) const ICON_SCRIPT: &str = "icon";
pub(crate) const ICON_FILE: &str = "src-tauri/icons/AppIcon.icns";
pub(crate) const ASSETS_FILE: &str = "src-tauri/icons/Assets.car";
pub(crate) const FRONTEND_PACKAGE_MANAGER_KEY: &str = "packageManager";
pub(crate) const FRONTEND_BUILD_SCRIPT: &str = "build:native";
pub(crate) const FRONTEND_DEV_SCRIPT: &str = "dev:browser";
pub(crate) const FRONTEND_OUTPUT_ROOT: &str = "dist";
pub(crate) const FRONTEND_CONSTANTS_SOURCE: &str =
    "src-tauri/resources/format-plugins/formatPluginStartup.generated.ts";
/// Every source root the frontend build reads. All of them are also closed
/// source-input roots, so the frontend input identity is a projection of the
/// source manifest.
pub(crate) const FRONTEND_INPUT_ROOTS: [&str; 11] = [
    "bun.lock",
    "index.html",
    "package.json",
    "plugins",
    "scripts/build-native-frontend.ts",
    "src",
    "src-tauri/resources/format-plugins",
    "tsconfig.app.json",
    "tsconfig.json",
    "tsconfig.node.json",
    "vite.config.ts",
];
pub(crate) const FRONTEND_CATALOG_CARGO_PACKAGE: &str = "prisena-format-plugin-host";
pub(crate) const FRONTEND_CATALOG_EXECUTABLE: &str = "prisena-format-plugin-assets";
pub(crate) const DEFAULT_WORKER_GROUP_ID: &str = "prisena.default-worker.v1";
pub(crate) const DEFAULT_WORKER_PACKAGE_ID: &str = "prisena.default-worker.v1";
pub(crate) const DEFAULT_WORKER_ENTRY_ID: &str = "default-format-worker";
pub(crate) const DEFAULT_WORKER_DISPLAY_NAME: &str = "Default Format Worker";
pub(crate) const DEFAULT_WORKER_CARGO_PACKAGE: &str = "prisena-default-worker";
pub(crate) const DEFAULT_WORKER_EXECUTABLE: &str = "prisena-default-worker";
pub(crate) const DEFAULT_WORKER_PACKAGE_DIRECTORY: &str = "packages/prisena-default-worker-v1";
pub(crate) const CACHE_ROOT: &str = ".scratch/format-build";

/// Base roots for the closed source manifest. The selected config path is
/// appended exactly by `resolve_build_plan`.
pub(crate) const SOURCE_INPUT_ROOTS: [&str; 16] = [
    "Cargo.lock",
    "Cargo.toml",
    "bun.lock",
    "crates",
    "index.html",
    "package.json",
    "plugins",
    "rust-toolchain.toml",
    "scripts",
    "src",
    "src-tauri",
    "third_party",
    "tsconfig.app.json",
    "tsconfig.json",
    "tsconfig.node.json",
    "vite.config.ts",
];

pub(crate) const VERIFICATION_LANES: [&str; 7] = [
    "source-manifest",
    "worker-build",
    "worker-declaration",
    "startup-admission",
    "active-tree",
    "host-graph",
    "frontend-catalog",
];

/// Bundle identity read from the tracked Tauri configuration. The plan records
/// it so the assembled `.app` and its receipt cannot drift from the source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ApplicationIdentityInputs {
    pub product_name: String,
    pub bundle_identifier: String,
    pub version: String,
    pub minimum_system_version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PlanInputs {
    pub source_functions: std::collections::BTreeMap<String, Vec<String>>,
    pub cargo_lock_sha256: Sha256Digest,
    pub rust_toolchain_sha256: Sha256Digest,
    pub bun_lock_sha256: Sha256Digest,
    pub package_json_sha256: Sha256Digest,
    pub build_config_sha256: Sha256Digest,
    pub selection: BuildSelectionV1,
    pub package_manager: String,
    pub application: ApplicationIdentityInputs,
}

pub(crate) fn resolve_build_plan(
    request: BuildRequest,
    inputs: &PlanInputs,
) -> Result<ApplicationBuildPlanV3, BuildFailure> {
    validate_platform(&request.platform)?;
    let catalog = managed_function_catalog_v1();
    HostCatalog::managed()
        .map_err(|_| BuildFailure::new(BuildFailureCode::InvalidCatalog, "managed-catalog"))?;

    let selection = validate_selection(&inputs.selection, &catalog)?;
    let catalog_format_ids = catalog
        .formats
        .iter()
        .map(|format| format.format_id.as_str())
        .collect::<BTreeSet<_>>();
    let format_ids = selection.formats.clone();
    let selected_formats = format_ids
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let selected_generate = selection
        .generate
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    if selected_generate.iter().any(|format| {
        inputs
            .source_functions
            .get(*format)
            .is_none_or(|functions| !functions.contains(&format!("{format}.generate")))
    }) {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "config-writer-not-provided",
        ));
    }
    if selected_formats
        .iter()
        .any(|format| !catalog_format_ids.contains(format))
    {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "config-format",
        ));
    }
    let selected_functions = catalog
        .functions
        .iter()
        .filter(|function| {
            selected_formats.contains(function.owner_format_id.as_str())
                && inputs
                    .source_functions
                    .get(&function.owner_format_id)
                    .is_some_and(|functions| functions.contains(&function.function_id))
                && match function.build_group {
                    CoarseBuildGroupKind::Inspect => true,
                    CoarseBuildGroupKind::Query => selection.query,
                    CoarseBuildGroupKind::Generate => {
                        selected_generate.contains(function.owner_format_id.as_str())
                    }
                }
        })
        .collect::<Vec<_>>();
    let mut function_ids = selected_functions
        .iter()
        .map(|function| function.function_id.clone())
        .collect::<Vec<_>>();
    function_ids.sort();
    function_ids.dedup();
    if function_ids.len() != selected_functions.len() {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidCatalog,
            "duplicate-function",
        ));
    }
    let provided = function_ids
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    if selected_functions.iter().any(|function| {
        function
            .requires
            .iter()
            .any(|required| !provided.contains(required.as_str()))
    }) {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "config-function-closure",
        ));
    }
    let build_groups = selected_functions
        .iter()
        .map(|function| CoarseBuildGroup {
            format_id: function.owner_format_id.clone(),
            kind: function.build_group,
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut frontend_contracts = catalog
        .formats
        .iter()
        .filter(|format| selected_formats.contains(format.format_id.as_str()))
        .map(|format| PlannedFrontendContractV2 {
            format_id: format.format_id.clone(),
            frontend_contract_sha256: format.frontend_contract_sha256.clone(),
        })
        .collect::<Vec<_>>();
    frontend_contracts.sort_by(|left, right| left.format_id.cmp(&right.format_id));

    let workers = vec![PlannedWorkerV2 {
        worker_group_id: DEFAULT_WORKER_GROUP_ID.into(),
        package_id: DEFAULT_WORKER_PACKAGE_ID.into(),
        entry_id: DEFAULT_WORKER_ENTRY_ID.into(),
        display_name: DEFAULT_WORKER_DISPLAY_NAME.into(),
        launch_policy: WorkerLaunchPolicyV1::Lazy,
        cargo_package: DEFAULT_WORKER_CARGO_PACKAGE.into(),
        executable: DEFAULT_WORKER_EXECUTABLE.into(),
        cargo_features: selected_worker_features(&selection),
        package_directory: DEFAULT_WORKER_PACKAGE_DIRECTORY.into(),
        format_ids,
        function_ids,
        build_groups,
        frontend_contracts,
    }];
    let host = PlannedHostV2 {
        cargo_package: HOST_CARGO_PACKAGE.into(),
        executable: HOST_EXECUTABLE.into(),
        cargo_features: HOST_CARGO_FEATURES
            .iter()
            .map(|feature| (*feature).to_owned())
            .collect(),
        application_cargo_features: HOST_APPLICATION_CARGO_FEATURES
            .iter()
            .map(|feature| (*feature).to_owned())
            .collect(),
    };
    let cache = cache_layout(&request, inputs, &host, &workers)?;
    Ok(ApplicationBuildPlanV3 {
        schema_version: APPLICATION_BUILD_PLAN_SCHEMA_V3.into(),
        input_identities: BuildInputIdentitiesV3 {
            cargo_lock_sha256: inputs.cargo_lock_sha256.clone(),
            rust_toolchain_sha256: inputs.rust_toolchain_sha256.clone(),
            bun_lock_sha256: inputs.bun_lock_sha256.clone(),
            package_json_sha256: inputs.package_json_sha256.clone(),
            build_config_sha256: inputs.build_config_sha256.clone(),
            function_catalog_sha256: managed_function_catalog_sha256(),
            startup_contract: managed_startup_contract_identity_v1(&request.platform),
            operation_contract: managed_operation_contract_identity_v1(&request.platform),
        },
        host,
        frontend: PlannedFrontendV2 {
            package_manager: inputs.package_manager.clone(),
            build_script: FRONTEND_BUILD_SCRIPT.into(),
            dev_script: FRONTEND_DEV_SCRIPT.into(),
            output_root: FRONTEND_OUTPUT_ROOT.into(),
            generated_constants: FRONTEND_CONSTANTS_SOURCE.into(),
            input_roots: FRONTEND_INPUT_ROOTS
                .iter()
                .map(|root| (*root).to_owned())
                .chain(std::iter::once(request.config_path.clone()))
                .collect(),
        },
        application: PlannedApplicationV2 {
            bundle_name: APPLICATION_BUNDLE_NAME.into(),
            product_name: inputs.application.product_name.clone(),
            bundle_identifier: inputs.application.bundle_identifier.clone(),
            version: inputs.application.version.clone(),
            minimum_system_version: inputs.application.minimum_system_version.clone(),
            tauri_config: HOST_TAURI_CONFIG.into(),
            info_plist_template: HOST_INFO_PLIST_TEMPLATE.into(),
            icon_script: ICON_SCRIPT.into(),
            icon_file: ICON_FILE.into(),
            assets_file: ASSETS_FILE.into(),
        },
        workers,
        source_input_roots: SOURCE_INPUT_ROOTS
            .iter()
            .map(|root| (*root).to_owned())
            .chain(std::iter::once(request.config_path.clone()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
        verification_lanes: VERIFICATION_LANES
            .iter()
            .map(|lane| (*lane).to_owned())
            .collect(),
        platform: request.platform,
        profile: request.profile,
        build_config_path: request.config_path,
        selection,
        cache,
    })
}

fn validate_selection(
    value: &BuildSelectionV1,
    catalog: &FunctionCatalogV1,
) -> Result<BuildSelectionV1, BuildFailure> {
    if value.schema_version != BUILD_SELECTION_SCHEMA_V1 {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "config-schema",
        ));
    }
    let mut selection = value.clone();
    selection.formats.sort();
    selection.generate.sort();
    let formats = selection
        .formats
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let generate = selection
        .generate
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    if formats.is_empty()
        || formats.len() != selection.formats.len()
        || generate.len() != selection.generate.len()
    {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "config-duplicate-or-empty",
        ));
    }
    let catalog_formats = catalog
        .formats
        .iter()
        .map(|format| format.format_id.as_str())
        .collect::<BTreeSet<_>>();
    if formats
        .iter()
        .any(|format| !catalog_formats.contains(format))
    {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "config-format",
        ));
    }
    let rust_writers = catalog
        .functions
        .iter()
        .filter(|function| function.build_group == CoarseBuildGroupKind::Generate)
        .map(|function| function.owner_format_id.as_str())
        .collect::<BTreeSet<_>>();
    if generate
        .iter()
        .any(|format| !formats.contains(format) || !rust_writers.contains(format))
    {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidArguments,
            "config-generate",
        ));
    }
    Ok(selection)
}

fn selected_worker_features(selection: &BuildSelectionV1) -> Vec<String> {
    let mut features = selection
        .formats
        .iter()
        .map(|format| format!("format-{format}"))
        .collect::<Vec<_>>();
    if selection.query {
        features.push("query".into());
    }
    features.extend(
        selection
            .generate
            .iter()
            .map(|format| format!("generate-{format}")),
    );
    features.sort();
    features
}

pub(crate) fn validate_platform(platform: &PlatformIdentity) -> Result<(), BuildFailure> {
    if platform.operating_system == "macos"
        && matches!(platform.architecture.as_str(), "aarch64" | "x86_64")
    {
        Ok(())
    } else {
        Err(BuildFailure::new(
            BuildFailureCode::UnsupportedPlatform,
            format!("{}-{}", platform.operating_system, platform.architecture),
        ))
    }
}

pub(crate) fn platform_directory(platform: &PlatformIdentity) -> Result<String, BuildFailure> {
    validate_platform(platform)?;
    Ok(format!(
        "{}-{}",
        platform.operating_system, platform.architecture
    ))
}

/// Cache cohorts exclude Git revision and source content so compatible
/// compiler artifacts survive branch changes in one worktree; they include
/// everything that changes the compiled topology (ADR-0144).
fn cache_layout(
    request: &BuildRequest,
    inputs: &PlanInputs,
    host: &PlannedHostV2,
    workers: &[PlannedWorkerV2],
) -> Result<BuildCacheLayoutV2, BuildFailure> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct CohortMaterial<'a> {
        role: &'a str,
        platform: &'a PlatformIdentity,
        profile: &'a str,
        cargo_lock_sha256: &'a Sha256Digest,
        rust_toolchain_sha256: &'a Sha256Digest,
        cargo_package: &'a str,
        cargo_features: &'a [String],
    }
    let cohort =
        |role: &str, package: &str, features: &[String]| -> Result<Sha256Digest, BuildFailure> {
            let material = serde_json::to_vec(&CohortMaterial {
                role,
                platform: &request.platform,
                profile: request.profile.name(),
                cargo_lock_sha256: &inputs.cargo_lock_sha256,
                rust_toolchain_sha256: &inputs.rust_toolchain_sha256,
                cargo_package: package,
                cargo_features: features,
            })
            .map_err(|_| BuildFailure::new(BuildFailureCode::InvalidArguments, "cache"))?;
            Ok(sha256(&material))
        };
    let platform = platform_directory(&request.platform)?;
    let toolchain = &inputs.rust_toolchain_sha256.0[..16];
    let profile = request.profile.name();
    let host_features = host
        .cargo_features
        .iter()
        .chain(&host.application_cargo_features)
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let host_cohort = cohort("host", &host.cargo_package, &host_features)?;
    let worker_cohorts = workers
        .iter()
        .map(|worker| cohort("worker", &worker.cargo_package, &worker.cargo_features))
        .collect::<Result<Vec<_>, _>>()?;
    let frontend_cohort = sha256(
        format!(
            "frontend:{}:{}:{}:{}:{profile}",
            inputs.bun_lock_sha256.0,
            inputs.package_json_sha256.0,
            inputs.package_manager,
            inputs.build_config_sha256.0,
        )
        .as_bytes(),
    );
    Ok(BuildCacheLayoutV2 {
        host_target: format!(
            "{CACHE_ROOT}/host/{platform}/{toolchain}/{profile}/{}/target",
            &host_cohort.0[..16]
        ),
        worker_targets: workers
            .iter()
            .zip(&worker_cohorts)
            .map(|(worker, cohort)| {
                format!(
                    "{CACHE_ROOT}/workers/{platform}/{toolchain}/{profile}/{}-{}/target",
                    worker.worker_group_id,
                    &cohort.0[..16]
                )
            })
            .collect(),
        active_staging_root: format!("{CACHE_ROOT}/staging/active"),
        development_root: format!("{CACHE_ROOT}/development/{platform}/{profile}"),
        application_root: format!("{CACHE_ROOT}/application/{platform}/{profile}"),
        receipts_root: format!("{CACHE_ROOT}/receipts"),
        reports_root: format!("{CACHE_ROOT}/reports"),
        host_cohort_sha256: host_cohort,
        worker_cohort_sha256: worker_cohorts,
        frontend_cohort_sha256: frontend_cohort,
    })
}

#[cfg(test)]
pub(crate) fn test_inputs() -> PlanInputs {
    PlanInputs {
        source_functions: managed_function_catalog_v1()
            .formats
            .iter()
            .map(|format| {
                (
                    format.format_id.clone(),
                    managed_function_catalog_v1()
                        .functions
                        .iter()
                        .filter(|function| function.owner_format_id == format.format_id)
                        .map(|function| function.function_id.clone())
                        .collect(),
                )
            })
            .collect(),
        cargo_lock_sha256: Sha256Digest("1".repeat(64)),
        rust_toolchain_sha256: Sha256Digest("2".repeat(64)),
        bun_lock_sha256: Sha256Digest("3".repeat(64)),
        package_json_sha256: Sha256Digest("4".repeat(64)),
        build_config_sha256: Sha256Digest("5".repeat(64)),
        selection: BuildSelectionV1 {
            schema_version: BUILD_SELECTION_SCHEMA_V1.into(),
            formats: [
                "avro", "csv", "delta", "hudi", "iceberg", "orc", "paimon", "parquet",
            ]
            .map(str::to_owned)
            .to_vec(),
            query: true,
            generate: ["avro", "csv", "delta", "iceberg", "paimon", "parquet"]
                .map(str::to_owned)
                .to_vec(),
        },
        package_manager: "bun@1.4.0".into(),
        application: ApplicationIdentityInputs {
            product_name: "Prisena".into(),
            bundle_identifier: "app.prisena.desktop".into(),
            version: "0.1.0".into(),
            minimum_system_version: "26.0".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BuildProfileV2;

    fn request(profile: BuildProfileV2, architecture: &str) -> BuildRequest {
        BuildRequest {
            profile,
            platform: PlatformIdentity {
                operating_system: "macos".into(),
                architecture: architecture.into(),
            },
            config_path: crate::model::DEFAULT_BUILD_CONFIG.into(),
        }
    }

    #[test]
    fn the_fixed_plan_names_one_worker_and_supported_rust_capabilities() {
        let plan =
            resolve_build_plan(request(BuildProfileV2::Dev, "aarch64"), &test_inputs()).unwrap();
        assert_eq!(plan.schema_version, APPLICATION_BUILD_PLAN_SCHEMA_V3);
        assert_eq!(plan.workers.len(), 1);
        let worker = &plan.workers[0];
        assert_eq!(worker.worker_group_id, DEFAULT_WORKER_GROUP_ID);
        assert_eq!(
            worker.cargo_features,
            selected_worker_features(&test_inputs().selection)
        );
        assert_eq!(worker.launch_policy, WorkerLaunchPolicyV1::Lazy);
        assert_eq!(
            worker.format_ids,
            [
                "avro", "csv", "delta", "hudi", "iceberg", "orc", "paimon", "parquet"
            ]
        );
        assert_eq!(worker.function_ids.len(), 107);
        assert_eq!(worker.build_groups.len(), 22);
        assert_eq!(worker.frontend_contracts.len(), 8);
        assert!(!worker.function_ids.contains(&"orc.generate".to_owned()));
        assert!(!worker.function_ids.contains(&"hudi.generate".to_owned()));
        assert!(plan.host.cargo_features.is_empty());
        assert_eq!(
            plan.host.application_cargo_features,
            ["tauri/custom-protocol"]
        );
        assert_eq!(plan.application.bundle_name, "Prisena.app");
        for root in &plan.frontend.input_roots {
            let covered = plan
                .source_input_roots
                .iter()
                .any(|source| root == source || root.starts_with(&format!("{source}/")));
            assert!(covered, "{root}");
        }
        assert_eq!(plan.application.bundle_identifier, "app.prisena.desktop");
        assert!(plan.source_input_roots.contains(&"third_party".to_owned()));
        assert!(
            !plan
                .source_input_roots
                .iter()
                .any(|root| root.starts_with("tools/"))
        );
        assert_eq!(plan.cache.worker_targets.len(), 1);
        assert!(plan.cache.active_staging_root.ends_with("staging/active"));
        assert!(
            plan.cache
                .application_root
                .ends_with("application/macos-aarch64/dev")
        );
        assert!(
            plan.cache
                .development_root
                .ends_with("development/macos-aarch64/dev")
        );
        assert_eq!(
            plan.input_identities.function_catalog_sha256,
            managed_function_catalog_sha256()
        );
    }

    #[test]
    fn an_open_only_source_never_acquires_undeclared_capabilities_from_build_flags() {
        let mut inputs = test_inputs();
        inputs.selection.formats = vec!["parquet".into()];
        inputs.selection.generate.clear();
        inputs.source_functions.insert(
            "parquet".into(),
            vec!["parquet.recognize".into(), "parquet.open".into()],
        );
        let plan = resolve_build_plan(request(BuildProfileV2::Dev, "aarch64"), &inputs).unwrap();
        assert_eq!(
            plan.workers[0].function_ids,
            ["parquet.open", "parquet.recognize"]
        );
        inputs.selection.generate.push("parquet".into());
        assert!(resolve_build_plan(request(BuildProfileV2::Dev, "aarch64"), &inputs).is_err());
    }

    #[test]
    fn cohorts_follow_topology_inputs_and_never_source_content() {
        let base =
            resolve_build_plan(request(BuildProfileV2::Dev, "aarch64"), &test_inputs()).unwrap();
        let again =
            resolve_build_plan(request(BuildProfileV2::Dev, "aarch64"), &test_inputs()).unwrap();
        assert_eq!(base, again);
        let release =
            resolve_build_plan(request(BuildProfileV2::Release, "aarch64"), &test_inputs())
                .unwrap();
        assert_ne!(base.cache.host_target, release.cache.host_target);
        assert_ne!(base.cache.worker_targets, release.cache.worker_targets);
        assert_ne!(base.cache.application_root, release.cache.application_root);
        let intel =
            resolve_build_plan(request(BuildProfileV2::Dev, "x86_64"), &test_inputs()).unwrap();
        assert_ne!(base.cache.worker_targets, intel.cache.worker_targets);
        assert!(intel.cache.host_target.contains("macos-x86_64"));
        let mut changed = test_inputs();
        changed.cargo_lock_sha256 = Sha256Digest("9".repeat(64));
        let relocked =
            resolve_build_plan(request(BuildProfileV2::Dev, "aarch64"), &changed).unwrap();
        assert_ne!(
            base.cache.host_cohort_sha256,
            relocked.cache.host_cohort_sha256
        );
        assert_ne!(
            base.cache.worker_cohort_sha256,
            relocked.cache.worker_cohort_sha256
        );
        assert_eq!(
            base.cache.frontend_cohort_sha256,
            relocked.cache.frontend_cohort_sha256
        );
        let mut frontend = test_inputs();
        frontend.bun_lock_sha256 = Sha256Digest("8".repeat(64));
        let refronted =
            resolve_build_plan(request(BuildProfileV2::Dev, "aarch64"), &frontend).unwrap();
        assert_eq!(base.cache.host_target, refronted.cache.host_target);
        assert_eq!(base.cache.worker_targets, refronted.cache.worker_targets);
        assert_ne!(
            base.cache.frontend_cohort_sha256,
            refronted.cache.frontend_cohort_sha256
        );
    }

    #[test]
    fn selection_drives_only_public_worker_topology_and_frontend_inputs() {
        let request = request(BuildProfileV2::Dev, "aarch64");
        let full = resolve_build_plan(request.clone(), &test_inputs()).unwrap();
        let mut inputs = test_inputs();
        inputs.selection.formats = vec!["csv".into(), "parquet".into()];
        inputs.selection.query = false;
        inputs.selection.generate = vec!["csv".into()];
        let selected = resolve_build_plan(request, &inputs).unwrap();
        let worker = &selected.workers[0];
        assert_eq!(worker.format_ids, ["csv", "parquet"]);
        assert_eq!(
            worker.cargo_features,
            ["format-csv", "format-parquet", "generate-csv"]
        );
        assert!(
            worker
                .function_ids
                .iter()
                .all(|id| id.starts_with("csv.") || id.starts_with("parquet."))
        );
        assert!(
            !worker
                .function_ids
                .iter()
                .any(|id| id.ends_with(".query") || id == "parquet.generate")
        );
        assert!(worker.function_ids.contains(&"csv.generate".into()));
        assert!(
            !worker
                .build_groups
                .iter()
                .any(|group| group.kind == CoarseBuildGroupKind::Query)
        );
        assert_eq!(selected.cache.host_target, full.cache.host_target);
        assert_ne!(selected.cache.worker_targets, full.cache.worker_targets);
        assert!(
            selected
                .frontend
                .input_roots
                .contains(&selected.build_config_path)
        );
        assert!(
            selected
                .source_input_roots
                .contains(&selected.build_config_path)
        );
    }

    #[test]
    fn invalid_selection_fails_before_a_plan_exists() {
        let request = request(BuildProfileV2::Dev, "aarch64");
        let mut inputs = test_inputs();
        inputs.selection.formats.clear();
        assert_eq!(
            resolve_build_plan(request.clone(), &inputs)
                .unwrap_err()
                .subject,
            "config-duplicate-or-empty"
        );
        inputs.selection.formats = vec!["orc".into()];
        inputs.selection.generate = vec!["orc".into()];
        assert_eq!(
            resolve_build_plan(request.clone(), &inputs)
                .unwrap_err()
                .subject,
            "config-generate"
        );
        inputs.selection.generate.clear();
        inputs.selection.formats = vec!["csv".into(), "csv".into()];
        assert_eq!(
            resolve_build_plan(request.clone(), &inputs)
                .unwrap_err()
                .subject,
            "config-duplicate-or-empty"
        );
        inputs.selection.formats = vec!["unknown".into()];
        assert_eq!(
            resolve_build_plan(request, &inputs).unwrap_err().subject,
            "config-format"
        );
    }

    #[test]
    fn each_format_can_plan_inspection_without_public_query_or_generate() {
        for format in [
            "avro", "csv", "delta", "hudi", "iceberg", "orc", "paimon", "parquet",
        ] {
            let mut inputs = test_inputs();
            inputs.selection.formats = vec![format.into()];
            inputs.selection.query = false;
            inputs.selection.generate.clear();
            let plan =
                resolve_build_plan(request(BuildProfileV2::Dev, "aarch64"), &inputs).unwrap();
            let worker = &plan.workers[0];
            assert_eq!(worker.format_ids, [format]);
            assert_eq!(worker.cargo_features, [format!("format-{format}")]);
            assert_eq!(worker.build_groups.len(), 1);
            assert_eq!(worker.build_groups[0].kind, CoarseBuildGroupKind::Inspect);
        }
    }

    #[test]
    fn unsupported_platforms_are_rejected_before_planning() {
        let failure = resolve_build_plan(
            BuildRequest {
                profile: BuildProfileV2::Dev,
                platform: PlatformIdentity {
                    operating_system: "linux".into(),
                    architecture: "x86_64".into(),
                },
                config_path: crate::model::DEFAULT_BUILD_CONFIG.into(),
            },
            &test_inputs(),
        )
        .unwrap_err();
        assert_eq!(failure.code, BuildFailureCode::UnsupportedPlatform);
        assert_eq!(
            platform_directory(&request(BuildProfileV2::Dev, "x86_64").platform).unwrap(),
            "macos-x86_64"
        );
    }
}
