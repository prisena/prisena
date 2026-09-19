use std::collections::BTreeSet;

use prisena_format_plugin_contract::{
    CoarseBuildGroup, CoarseBuildGroupKind, PlatformIdentity, Sha256Digest, WorkerLaunchPolicyV1,
    managed_function_catalog_sha256, managed_function_catalog_v1,
    managed_operation_contract_identity_v1, managed_startup_contract_identity_v1,
};
use prisena_format_plugin_host::{EmbeddedProviderDefinition, HostCatalog};
use serde::Serialize;

use crate::identity::sha256;
use crate::model::{
    APPLICATION_BUILD_PLAN_SCHEMA_V2, ApplicationBuildPlanV2, BuildCacheLayoutV2, BuildFailure,
    BuildFailureCode, BuildInputIdentitiesV2, BuildRequest, PlannedApplicationV2,
    PlannedFrontendContractV2, PlannedFrontendV2, PlannedHelperV2, PlannedHostV2, PlannedWorkerV2,
};

/// The fixed application composition (ADR-0144). Nothing here is selected by
/// an argument, environment variable, tracked configuration or renderer.
pub(crate) const HOST_CARGO_PACKAGE: &str = "prisena";
pub(crate) const HOST_EXECUTABLE: &str = "prisena";
/// The host still carries its cohort feature until the cutover deletes it;
/// the plan records the exact topology so the receipt cannot lie about it.
pub(crate) const HOST_CARGO_FEATURES: [&str; 1] = ["selected-worker"];
/// Tauri embeds `frontendDist` only behind its `custom-protocol` feature; a
/// host built without it serves the development URL. The application phase
/// therefore names the feature exactly instead of relying on the Tauri CLI.
pub(crate) const HOST_APPLICATION_CARGO_FEATURES: [&str; 2] =
    ["selected-worker", "tauri/custom-protocol"];
pub(crate) const HOST_TAURI_CONFIG: &str = "src-tauri/tauri.conf.json";
pub(crate) const HOST_INFO_PLIST_TEMPLATE: &str = "src-tauri/Info.plist";
pub(crate) const APPLICATION_BUNDLE_NAME: &str = "Prisena.app";
pub(crate) const ICON_SCRIPT: &str = "icon";
pub(crate) const ICON_FILE: &str = "src-tauri/icons/AppIcon.icns";
pub(crate) const ASSETS_FILE: &str = "src-tauri/icons/Assets.car";
pub(crate) const FRONTEND_PACKAGE_MANAGER_KEY: &str = "packageManager";
pub(crate) const FRONTEND_BUILD_SCRIPT: &str = "build:native";
pub(crate) const FRONTEND_DEV_SCRIPT: &str = "dev";
pub(crate) const FRONTEND_OUTPUT_ROOT: &str = "dist";
pub(crate) const FRONTEND_CONSTANTS_SOURCE: &str =
    "src-tauri/resources/format-plugins/formatPluginStartup.generated.ts";
/// Every source root the frontend build reads. All of them are also closed
/// source-input roots, so the frontend input identity is a projection of the
/// source manifest.
pub(crate) const FRONTEND_INPUT_ROOTS: [&str; 10] = [
    "bun.lock",
    "index.html",
    "package.json",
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
pub(crate) const DEFAULT_WORKER_CARGO_FEATURES: [&str; 1] = ["all-formats"];
pub(crate) const DEFAULT_WORKER_PACKAGE_DIRECTORY: &str = "packages/prisena-default-worker-v1";
pub(crate) const ORC_HELPER_ID: &str = "generator.orc-native";
pub(crate) const ORC_HELPER_SCRIPT: &str = "scripts/prepare-orc-generator.py";
pub(crate) const ORC_HELPER_SOURCE: &str = "src-tauri/resources/orc-generator";
pub(crate) const ORC_HELPER_TREE: &str = "orc-generator";
pub(crate) const HUDI_HELPER_ID: &str = "generator.hudi-jvm";
pub(crate) const HUDI_HELPER_SCRIPT: &str = "scripts/prepare-generator-runtime.py";
pub(crate) const HUDI_HELPER_SOURCE: &str = "src-tauri/resources/generator-runtime";
pub(crate) const HUDI_HELPER_TREE: &str = "generator-runtime";
pub(crate) const CACHE_ROOT: &str = ".scratch/format-build";

/// Every root the closed source manifest enumerates. The fixed plan covers the
/// whole actual composition instead of pretending an unselected format is
/// irrelevant.
pub(crate) const SOURCE_INPUT_ROOTS: [&str; 17] = [
    "Cargo.lock",
    "Cargo.toml",
    "bun.lock",
    "crates",
    "index.html",
    "package.json",
    "rust-toolchain.toml",
    "scripts",
    "src",
    "src-tauri",
    "third_party",
    "tools/generator-runtime",
    "tools/orc-generator",
    "tsconfig.app.json",
    "tsconfig.json",
    "tsconfig.node.json",
    "vite.config.ts",
];

pub(crate) const VERIFICATION_LANES: [&str; 8] = [
    "source-manifest",
    "worker-build",
    "worker-declaration",
    "startup-admission",
    "helper-verify",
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
    pub cargo_lock_sha256: Sha256Digest,
    pub rust_toolchain_sha256: Sha256Digest,
    pub bun_lock_sha256: Sha256Digest,
    pub package_json_sha256: Sha256Digest,
    pub package_manager: String,
    pub application: ApplicationIdentityInputs,
}

pub(crate) fn resolve_build_plan(
    request: BuildRequest,
    inputs: &PlanInputs,
) -> Result<ApplicationBuildPlanV2, BuildFailure> {
    validate_platform(&request.platform)?;
    let catalog = managed_function_catalog_v1();
    HostCatalog::managed(Vec::<EmbeddedProviderDefinition>::new())
        .map_err(|_| BuildFailure::new(BuildFailureCode::InvalidCatalog, "managed-catalog"))?;

    let mut format_ids = catalog
        .formats
        .iter()
        .map(|format| format.format_id.clone())
        .collect::<Vec<_>>();
    format_ids.sort();
    format_ids.dedup();
    if format_ids.len() != catalog.formats.len() || format_ids.len() != 8 {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidCatalog,
            "format-count",
        ));
    }
    let mut function_ids = catalog
        .functions
        .iter()
        .map(|function| function.function_id.clone())
        .collect::<Vec<_>>();
    function_ids.sort();
    function_ids.dedup();
    if function_ids.len() != catalog.functions.len() {
        return Err(BuildFailure::new(
            BuildFailureCode::InvalidCatalog,
            "duplicate-function",
        ));
    }
    let mut build_groups = Vec::new();
    for format_id in &format_ids {
        for kind in [
            CoarseBuildGroupKind::Inspect,
            CoarseBuildGroupKind::Query,
            CoarseBuildGroupKind::Generate,
        ] {
            build_groups.push(CoarseBuildGroup {
                format_id: format_id.clone(),
                kind,
            });
        }
    }
    let mut frontend_contracts = catalog
        .formats
        .iter()
        .map(|format| PlannedFrontendContractV2 {
            format_id: format.format_id.clone(),
            frontend_contract_sha256: format.frontend_contract_sha256.clone(),
        })
        .collect::<Vec<_>>();
    frontend_contracts.sort_by(|left, right| left.format_id.cmp(&right.format_id));

    let helpers = planned_helpers();
    for helper in &helpers {
        for function_id in &helper.owning_function_ids {
            if !function_ids.contains(function_id) {
                return Err(BuildFailure::new(
                    BuildFailureCode::InvalidCatalog,
                    format!("helper-function:{function_id}"),
                ));
            }
        }
    }
    let workers = vec![PlannedWorkerV2 {
        worker_group_id: DEFAULT_WORKER_GROUP_ID.into(),
        package_id: DEFAULT_WORKER_PACKAGE_ID.into(),
        entry_id: DEFAULT_WORKER_ENTRY_ID.into(),
        display_name: DEFAULT_WORKER_DISPLAY_NAME.into(),
        launch_policy: WorkerLaunchPolicyV1::Lazy,
        cargo_package: DEFAULT_WORKER_CARGO_PACKAGE.into(),
        executable: DEFAULT_WORKER_EXECUTABLE.into(),
        cargo_features: DEFAULT_WORKER_CARGO_FEATURES
            .iter()
            .map(|feature| (*feature).to_owned())
            .collect(),
        package_directory: DEFAULT_WORKER_PACKAGE_DIRECTORY.into(),
        format_ids,
        function_ids,
        build_groups,
        frontend_contracts,
        helper_ids: helpers
            .iter()
            .map(|helper| helper.helper_id.clone())
            .collect(),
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
    Ok(ApplicationBuildPlanV2 {
        schema_version: APPLICATION_BUILD_PLAN_SCHEMA_V2.into(),
        input_identities: BuildInputIdentitiesV2 {
            cargo_lock_sha256: inputs.cargo_lock_sha256.clone(),
            rust_toolchain_sha256: inputs.rust_toolchain_sha256.clone(),
            bun_lock_sha256: inputs.bun_lock_sha256.clone(),
            package_json_sha256: inputs.package_json_sha256.clone(),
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
        helpers,
        source_input_roots: SOURCE_INPUT_ROOTS
            .iter()
            .map(|root| (*root).to_owned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
        verification_lanes: VERIFICATION_LANES
            .iter()
            .map(|lane| (*lane).to_owned())
            .collect(),
        platform: request.platform,
        profile: request.profile,
        cache,
    })
}

pub(crate) fn planned_helpers() -> Vec<PlannedHelperV2> {
    vec![
        PlannedHelperV2 {
            helper_id: HUDI_HELPER_ID.into(),
            owning_worker_group_id: DEFAULT_WORKER_GROUP_ID.into(),
            owning_function_ids: vec!["hudi.generate".into()],
            script: HUDI_HELPER_SCRIPT.into(),
            source_root: HUDI_HELPER_SOURCE.into(),
            staging_root: HUDI_HELPER_TREE.into(),
            materialize_file_symlinks: true,
        },
        PlannedHelperV2 {
            helper_id: ORC_HELPER_ID.into(),
            owning_worker_group_id: DEFAULT_WORKER_GROUP_ID.into(),
            owning_function_ids: vec!["orc.generate".into()],
            script: ORC_HELPER_SCRIPT.into(),
            source_root: ORC_HELPER_SOURCE.into(),
            staging_root: ORC_HELPER_TREE.into(),
            materialize_file_symlinks: false,
        },
    ]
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
            "frontend:{}:{}:{}:{profile}",
            inputs.bun_lock_sha256.0, inputs.package_json_sha256.0, inputs.package_manager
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
        cargo_lock_sha256: Sha256Digest("1".repeat(64)),
        rust_toolchain_sha256: Sha256Digest("2".repeat(64)),
        bun_lock_sha256: Sha256Digest("3".repeat(64)),
        package_json_sha256: Sha256Digest("4".repeat(64)),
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
        }
    }

    #[test]
    fn the_fixed_plan_names_one_complete_default_worker_and_both_helpers() {
        let plan =
            resolve_build_plan(request(BuildProfileV2::Dev, "aarch64"), &test_inputs()).unwrap();
        assert_eq!(plan.schema_version, APPLICATION_BUILD_PLAN_SCHEMA_V2);
        assert_eq!(plan.workers.len(), 1);
        let worker = &plan.workers[0];
        assert_eq!(worker.worker_group_id, DEFAULT_WORKER_GROUP_ID);
        assert_eq!(worker.cargo_features, ["all-formats"]);
        assert_eq!(worker.launch_policy, WorkerLaunchPolicyV1::Lazy);
        assert_eq!(
            worker.format_ids,
            [
                "avro", "csv", "delta", "hudi", "iceberg", "orc", "paimon", "parquet"
            ]
        );
        assert_eq!(worker.function_ids.len(), 109);
        assert_eq!(worker.build_groups.len(), 24);
        assert_eq!(worker.frontend_contracts.len(), 8);
        assert_eq!(
            worker.helper_ids,
            ["generator.hudi-jvm", "generator.orc-native"]
        );
        assert_eq!(plan.helpers.len(), 2);
        assert!(plan.helpers[0].materialize_file_symlinks);
        assert!(!plan.helpers[1].materialize_file_symlinks);
        assert_eq!(plan.host.cargo_features, ["selected-worker"]);
        assert_eq!(
            plan.host.application_cargo_features,
            ["selected-worker", "tauri/custom-protocol"]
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
            plan.source_input_roots
                .contains(&"tools/generator-runtime".to_owned())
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
    fn unsupported_platforms_are_rejected_before_planning() {
        let failure = resolve_build_plan(
            BuildRequest {
                profile: BuildProfileV2::Dev,
                platform: PlatformIdentity {
                    operating_system: "linux".into(),
                    architecture: "x86_64".into(),
                },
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
