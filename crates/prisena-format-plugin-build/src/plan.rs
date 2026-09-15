use std::collections::{BTreeMap, BTreeSet};

use prisena_format_plugin_contract::{
    CoarseBuildGroup, CoarseBuildGroupKind, Sha256Digest, managed_function_catalog_sha256,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::catalog::BuildCatalog;
use crate::model::{
    BUILD_PLAN_SCHEMA_V1, BuildCacheLayoutV1, BuildFailure, BuildFailureCode, BuildHelperV1,
    BuildInputIdentitiesV1, BuildModeV1, BuildPlanV1, BuildRequest, BuildSelection,
    PlannedWorkerGroupV1, RequestedFormatSelection, ResolutionReasonV1, ResolvedBuildGroupV1,
};

#[derive(Clone)]
pub(crate) struct CacheIdentityInputs {
    pub cargo_lock_sha256: Sha256Digest,
    pub rust_toolchain_sha256: Sha256Digest,
    pub bun_lock_sha256: Sha256Digest,
    pub package_json_sha256: Sha256Digest,
}

pub(crate) fn resolve_build_plan(
    request: BuildRequest,
    cache_inputs: &CacheIdentityInputs,
) -> Result<BuildPlanV1, BuildFailure> {
    resolve_with_catalog(request, cache_inputs, &BuildCatalog::managed())
}

fn resolve_with_catalog(
    request: BuildRequest,
    cache_inputs: &CacheIdentityInputs,
    catalog: &BuildCatalog,
) -> Result<BuildPlanV1, BuildFailure> {
    catalog.validate()?;
    validate_platform(&request.platform)?;
    let (mode, mut requested) = requested_formats(&request.selection, catalog)?;
    for format in &mut requested {
        format.groups.sort();
    }
    requested.sort_by(|left, right| left.format_id.cmp(&right.format_id));
    let mut seen_formats = BTreeSet::new();
    for format in &requested {
        if !seen_formats.insert(format.format_id.clone()) {
            return Err(BuildFailure::new(
                BuildFailureCode::DuplicateSelection,
                &format.format_id,
            ));
        }
    }

    let mut resolved = BTreeMap::<CoarseBuildGroup, ResolutionReasonV1>::new();
    for format in &requested {
        let definition = catalog
            .get(&format.format_id)
            .ok_or_else(|| BuildFailure::new(BuildFailureCode::UnknownFormat, &format.format_id))?;
        if format.groups.is_empty() {
            return Err(BuildFailure::new(
                BuildFailureCode::InvalidArguments,
                &format.format_id,
            ));
        }
        let mut seen_groups = BTreeSet::new();
        for kind in &format.groups {
            if !seen_groups.insert(*kind) {
                return Err(BuildFailure::new(
                    BuildFailureCode::DuplicateSelection,
                    format!("{}:{}", format.format_id, group_name(*kind)),
                ));
            }
            resolved.insert(
                CoarseBuildGroup {
                    format_id: definition.format_id.into(),
                    kind: *kind,
                },
                if mode == BuildModeV1::CompatibilityAll {
                    ResolutionReasonV1::Compatibility
                } else if mode == BuildModeV1::TestWorker {
                    ResolutionReasonV1::TestOnly
                } else {
                    ResolutionReasonV1::Requested
                },
            );
        }
        if seen_groups.contains(&CoarseBuildGroupKind::Query)
            && !seen_groups.contains(&CoarseBuildGroupKind::Inspect)
        {
            resolved.insert(
                CoarseBuildGroup {
                    format_id: definition.format_id.into(),
                    kind: CoarseBuildGroupKind::Inspect,
                },
                ResolutionReasonV1::RequiredBy {
                    format_id: definition.format_id.into(),
                    group: "query".into(),
                },
            );
        }
    }

    let resolved_group_set = resolved.keys().cloned().collect::<BTreeSet<_>>();
    let selected_functions = selected_functions(
        &request.functions,
        &resolved_group_set,
        mode == BuildModeV1::TestWorker,
        catalog,
    )?;

    let mut resolved_groups = Vec::new();
    let mut helpers = Vec::new();
    for (build_group, reason) in resolved {
        let definition = catalog.get(&build_group.format_id).ok_or_else(|| {
            BuildFailure::new(BuildFailureCode::UnknownFormat, &build_group.format_id)
        })?;
        let private_roles = if mode == BuildModeV1::TestWorker {
            vec!["parquet.recognizer".into()]
        } else {
            definition.roles(build_group.kind)
        };
        if build_group.kind == CoarseBuildGroupKind::Generate
            && let Some(helper_id) = definition.generate_helper
        {
            helpers.push(BuildHelperV1 {
                helper_id: helper_id.into(),
                required_by: build_group.clone(),
            });
        }
        resolved_groups.push(ResolvedBuildGroupV1 {
            build_group,
            reason,
            private_roles,
        });
    }
    helpers.sort_by(|left, right| left.helper_id.cmp(&right.helper_id));

    let selected_format_ids = requested
        .iter()
        .map(|format| format.format_id.clone())
        .collect::<Vec<_>>();
    let mut migrated_formats = Vec::new();
    let mut unmigrated_formats = Vec::new();
    for format_id in &selected_format_ids {
        let migrated = mode == BuildModeV1::CompatibilityAll
            || mode == BuildModeV1::TestWorker
            || catalog.get(format_id).is_some_and(|format| format.migrated);
        if migrated {
            migrated_formats.push(format_id.clone());
        } else {
            unmigrated_formats.push(format_id.clone());
        }
    }

    let worker_groups = planned_workers(mode, &selected_format_ids, &resolved_groups);
    let source_input_roots = source_input_roots(mode, &selected_format_ids, &resolved_groups);
    let cache = cache_layout(
        &request,
        mode,
        cache_inputs,
        &resolved_groups,
        &worker_groups,
    )?;

    Ok(BuildPlanV1 {
        schema_version: BUILD_PLAN_SCHEMA_V1.into(),
        input_identities: BuildInputIdentitiesV1 {
            cargo_lock_sha256: cache_inputs.cargo_lock_sha256.clone(),
            rust_toolchain_sha256: cache_inputs.rust_toolchain_sha256.clone(),
            bun_lock_sha256: cache_inputs.bun_lock_sha256.clone(),
            package_json_sha256: cache_inputs.package_json_sha256.clone(),
            runtime_function_catalog_sha256: managed_function_catalog_sha256(),
            planning_catalog_sha256: catalog.sha256()?,
        },
        mode,
        platform: request.platform,
        profile: request.profile,
        host_cargo_features: vec![if mode == BuildModeV1::CompatibilityAll {
            "compatibility-all".into()
        } else {
            "selected-worker".into()
        }],
        requested_formats: requested,
        resolved_groups,
        selected_functions,
        worker_groups,
        helpers,
        migrated_formats,
        unmigrated_formats,
        source_input_roots,
        cache,
    })
}

fn validate_platform(
    platform: &prisena_format_plugin_contract::PlatformIdentity,
) -> Result<(), BuildFailure> {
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

fn requested_formats(
    selection: &BuildSelection,
    catalog: &BuildCatalog,
) -> Result<(BuildModeV1, Vec<RequestedFormatSelection>), BuildFailure> {
    match selection {
        BuildSelection::HostOnly => Ok((BuildModeV1::SelectedWorker, Vec::new())),
        BuildSelection::TestWorker => Ok((
            BuildModeV1::TestWorker,
            vec![RequestedFormatSelection {
                format_id: "parquet".into(),
                groups: vec![CoarseBuildGroupKind::Inspect],
            }],
        )),
        BuildSelection::CompatibilityAll => Ok((
            BuildModeV1::CompatibilityAll,
            catalog
                .all()
                .map(|format| RequestedFormatSelection {
                    format_id: format.format_id.into(),
                    groups: all_group_kinds(),
                })
                .collect(),
        )),
        BuildSelection::AllMigrated => {
            let formats = catalog
                .all()
                .filter(|format| format.migrated)
                .map(|format| RequestedFormatSelection {
                    format_id: format.format_id.into(),
                    groups: all_group_kinds(),
                })
                .collect::<Vec<_>>();
            if formats.is_empty() {
                Err(BuildFailure::new(
                    BuildFailureCode::NoMigratedFormats,
                    "all",
                ))
            } else {
                Ok((BuildModeV1::SelectedWorker, formats))
            }
        }
        BuildSelection::Formats(formats) => {
            for format in formats {
                if format.format_id.is_empty()
                    || format.format_id.len() > 64
                    || !format.format_id.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                    })
                {
                    return Err(BuildFailure::new(
                        BuildFailureCode::UnknownFormat,
                        &format.format_id,
                    ));
                }
                if catalog.get(&format.format_id).is_none() {
                    return Err(BuildFailure::new(
                        BuildFailureCode::UnknownFormat,
                        &format.format_id,
                    ));
                }
            }
            Ok((BuildModeV1::SelectedWorker, formats.clone()))
        }
    }
}

fn selected_functions(
    requested: &[String],
    groups: &BTreeSet<CoarseBuildGroup>,
    test_worker: bool,
    catalog: &BuildCatalog,
) -> Result<Vec<String>, BuildFailure> {
    if test_worker {
        if !requested.is_empty() && requested != ["parquet.recognize"] {
            return Err(BuildFailure::new(
                BuildFailureCode::ConflictingSelection,
                "test-worker-functions",
            ));
        }
        return Ok(vec!["parquet.recognize".into()]);
    }

    let index = catalog
        .functions()
        .map(|function| (function.function_id.as_str(), function))
        .collect::<BTreeMap<_, _>>();
    let mut selected = BTreeSet::new();

    if requested.is_empty() {
        for function in catalog.functions() {
            if groups.contains(&CoarseBuildGroup {
                format_id: function.owner_format_id.clone(),
                kind: function.build_group,
            }) {
                selected.insert(function.function_id.clone());
            }
        }
    } else {
        let mut pending = requested.to_vec();
        while let Some(function_id) = pending.pop() {
            if !selected.insert(function_id.clone()) {
                if requested
                    .iter()
                    .filter(|requested| **requested == function_id)
                    .count()
                    > 1
                {
                    return Err(BuildFailure::new(
                        BuildFailureCode::DuplicateSelection,
                        function_id,
                    ));
                }
                continue;
            }
            let function = index.get(function_id.as_str()).ok_or_else(|| {
                BuildFailure::new(BuildFailureCode::UnknownFunction, &function_id)
            })?;
            let group = CoarseBuildGroup {
                format_id: function.owner_format_id.clone(),
                kind: function.build_group,
            };
            if !groups.contains(&group) {
                return Err(BuildFailure::new(
                    BuildFailureCode::FunctionOutsideBuildGroup,
                    &function_id,
                ));
            }
            pending.extend(function.requires.iter().cloned());
        }
    }

    Ok(selected.into_iter().collect())
}

fn planned_workers(
    mode: BuildModeV1,
    format_ids: &[String],
    groups: &[ResolvedBuildGroupV1],
) -> Vec<PlannedWorkerGroupV1> {
    if mode == BuildModeV1::CompatibilityAll || groups.is_empty() {
        return Vec::new();
    }
    let build_groups = groups
        .iter()
        .map(|group| group.build_group.clone())
        .collect::<Vec<_>>();
    if mode == BuildModeV1::TestWorker {
        return vec![PlannedWorkerGroupV1 {
            worker_group_id: "test.parquet.worker".into(),
            format_ids: vec!["parquet".into()],
            build_groups,
            cargo_package: "prisena-format-plugin-host".into(),
            cargo_features: vec!["test-sidecar".into()],
        }];
    }
    let cargo_features = build_groups
        .iter()
        .map(|group| format!("{}-{}", group.format_id, group_name(group.kind)))
        .collect();
    vec![PlannedWorkerGroupV1 {
        worker_group_id: "selected.formats.v1".into(),
        format_ids: format_ids.to_vec(),
        build_groups,
        cargo_package: "prisena-format-worker".into(),
        cargo_features,
    }]
}

fn source_input_roots(
    mode: BuildModeV1,
    format_ids: &[String],
    groups: &[ResolvedBuildGroupV1],
) -> Vec<String> {
    let mut roots = BTreeSet::from([
        "Cargo.toml".to_owned(),
        "Cargo.lock".to_owned(),
        "rust-toolchain.toml".to_owned(),
        "bun.lock".to_owned(),
        "package.json".to_owned(),
        "crates/prisena-format-plugin-build".to_owned(),
        "crates/prisena-format-plugin-contract".to_owned(),
        "crates/prisena-format-plugin-host".to_owned(),
        "scripts".to_owned(),
    ]);
    if mode == BuildModeV1::CompatibilityAll {
        roots.extend([
            "crates".to_owned(),
            "src".to_owned(),
            "src-tauri".to_owned(),
            "third_party".to_owned(),
            "tools".to_owned(),
        ]);
    } else {
        if !groups.is_empty() {
            roots.insert("crates/prisena-format-worker-runtime".to_owned());
        }
        roots.extend([
            "crates/prisena-core".to_owned(),
            "crates/prisena-model".to_owned(),
            "src".to_owned(),
            "src-tauri".to_owned(),
        ]);
        for format_id in format_ids {
            roots.insert(format!("crates/prisena-{format_id}"));
        }
        if groups
            .iter()
            .any(|group| group.build_group.kind == CoarseBuildGroupKind::Query)
        {
            roots.insert("crates/prisena-query".into());
        }
        if groups
            .iter()
            .any(|group| group.build_group.kind == CoarseBuildGroupKind::Generate)
        {
            roots.insert("crates/prisena-generator".into());
        }
        if groups.iter().any(|group| {
            group.build_group.format_id == "orc"
                && group.build_group.kind == CoarseBuildGroupKind::Generate
        }) {
            roots.insert("tools/orc-generator".into());
        }
        if groups.iter().any(|group| {
            group.build_group.format_id == "hudi"
                && group.build_group.kind == CoarseBuildGroupKind::Generate
        }) {
            roots.insert("tools/generator-runtime".into());
        }
        if groups.iter().any(|group| {
            matches!(group.build_group.format_id.as_str(), "paimon" | "iceberg")
                && group.build_group.kind == CoarseBuildGroupKind::Inspect
        }) {
            roots.extend([
                "crates/prisena-parquet".into(),
                "crates/prisena-orc".into(),
                "crates/prisena-avro".into(),
            ]);
        }
        if groups.iter().any(|group| {
            matches!(
                group.build_group.format_id.as_str(),
                "paimon" | "iceberg" | "delta" | "hudi"
            ) && matches!(
                group.build_group.kind,
                CoarseBuildGroupKind::Inspect | CoarseBuildGroupKind::Generate
            )
        }) {
            roots.insert("crates/prisena-parquet".into());
        }
    }
    roots.into_iter().collect()
}

fn cache_layout(
    request: &BuildRequest,
    mode: BuildModeV1,
    inputs: &CacheIdentityInputs,
    groups: &[ResolvedBuildGroupV1],
    workers: &[PlannedWorkerGroupV1],
) -> Result<BuildCacheLayoutV1, BuildFailure> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct CacheMaterial<'a> {
        mode: BuildModeV1,
        platform: &'a prisena_format_plugin_contract::PlatformIdentity,
        profile: crate::model::BuildProfileV1,
        cargo_lock_sha256: &'a Sha256Digest,
        rust_toolchain_sha256: &'a Sha256Digest,
        build_groups: Vec<&'a CoarseBuildGroup>,
        workers: &'a [PlannedWorkerGroupV1],
    }
    let material = serde_json::to_vec(&CacheMaterial {
        mode,
        platform: &request.platform,
        profile: request.profile,
        cargo_lock_sha256: &inputs.cargo_lock_sha256,
        rust_toolchain_sha256: &inputs.rust_toolchain_sha256,
        build_groups: groups.iter().map(|group| &group.build_group).collect(),
        workers,
    })
    .map_err(|_| BuildFailure::new(BuildFailureCode::InvalidArguments, "cache"))?;
    let digest = sha256(&material);
    let platform = format!(
        "{}-{}",
        request.platform.operating_system, request.platform.architecture
    );
    let toolchain = &inputs.rust_toolchain_sha256.0[..16];
    let cargo_lock = &inputs.cargo_lock_sha256.0[..16];
    let profile = request.profile.name();
    let root = ".scratch/format-build";
    let frontend_identity = sha256(
        format!(
            "{}:{}",
            inputs.bun_lock_sha256.0, inputs.package_json_sha256.0
        )
        .as_bytes(),
    );
    Ok(BuildCacheLayoutV1 {
        host_target: format!("{root}/host/{platform}/{toolchain}/{profile}/{cargo_lock}/target"),
        worker_targets: workers
            .iter()
            .map(|worker| {
                format!(
                    "{root}/workers/{platform}/{toolchain}/{profile}/{}-{}/target",
                    worker.worker_group_id,
                    &digest.0[..16]
                )
            })
            .collect(),
        frontend_cache: format!("{root}/frontend/{}/{profile}", &frontend_identity.0[..16]),
        active_staging_root: format!("{root}/staging/active"),
        receipts_root: format!("{root}/receipts"),
        reports_root: format!("{root}/reports"),
        cache_cohort_sha256: digest,
    })
}

fn all_group_kinds() -> Vec<CoarseBuildGroupKind> {
    vec![
        CoarseBuildGroupKind::Inspect,
        CoarseBuildGroupKind::Query,
        CoarseBuildGroupKind::Generate,
    ]
}

pub(crate) fn group_name(group: CoarseBuildGroupKind) -> &'static str {
    match group {
        CoarseBuildGroupKind::Inspect => "inspect",
        CoarseBuildGroupKind::Query => "query",
        CoarseBuildGroupKind::Generate => "generate",
    }
}

pub(crate) fn sha256(bytes: &[u8]) -> Sha256Digest {
    let digest = Sha256::digest(bytes);
    let mut value = String::with_capacity(64);
    use std::fmt::Write as _;
    for byte in digest {
        write!(&mut value, "{byte:02x}").expect("writing to a String cannot fail");
    }
    Sha256Digest(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BuildProfileV1, BuildSelection};
    use prisena_format_plugin_contract::PlatformIdentity;

    fn inputs() -> CacheIdentityInputs {
        CacheIdentityInputs {
            cargo_lock_sha256: Sha256Digest("1".repeat(64)),
            rust_toolchain_sha256: Sha256Digest("2".repeat(64)),
            bun_lock_sha256: Sha256Digest("3".repeat(64)),
            package_json_sha256: Sha256Digest("4".repeat(64)),
        }
    }

    fn request(selection: BuildSelection) -> BuildRequest {
        BuildRequest {
            selection,
            functions: Vec::new(),
            profile: BuildProfileV1::Dev,
            platform: PlatformIdentity {
                operating_system: "macos".into(),
                architecture: "aarch64".into(),
            },
        }
    }

    #[test]
    fn query_implies_inspect_without_activating_generate() {
        let plan = resolve_with_catalog(
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "parquet".into(),
                groups: vec![CoarseBuildGroupKind::Query],
            }])),
            &inputs(),
            &BuildCatalog::with_migrated(&["parquet"]),
        )
        .unwrap();
        assert_eq!(plan.resolved_groups.len(), 2);
        assert!(plan.helpers.is_empty());
        assert!(
            plan.resolved_groups
                .iter()
                .any(
                    |group| group.build_group.kind == CoarseBuildGroupKind::Inspect
                        && matches!(group.reason, ResolutionReasonV1::RequiredBy { .. })
                )
        );
        assert!(plan.can_prepare());
    }

    #[test]
    fn worker_runtime_invalidates_worker_inputs_but_not_the_host_only_plan() {
        let catalog = BuildCatalog::with_migrated(&["parquet"]);
        let host =
            resolve_with_catalog(request(BuildSelection::HostOnly), &inputs(), &catalog).unwrap();
        assert!(
            !host
                .source_input_roots
                .contains(&"crates/prisena-format-worker-runtime".into())
        );
        assert_eq!(host.host_cargo_features, ["selected-worker"]);

        let worker = resolve_with_catalog(
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "parquet".into(),
                groups: vec![CoarseBuildGroupKind::Inspect],
            }])),
            &inputs(),
            &catalog,
        )
        .unwrap();
        assert!(
            worker
                .source_input_roots
                .contains(&"crates/prisena-format-worker-runtime".into())
        );
        assert_eq!(worker.host_cargo_features, ["selected-worker"]);

        let compatibility = resolve_with_catalog(
            request(BuildSelection::CompatibilityAll),
            &inputs(),
            &catalog,
        )
        .unwrap();
        assert_eq!(compatibility.host_cargo_features, ["compatibility-all"]);
    }

    #[test]
    fn paimon_inspect_keeps_children_private_and_does_not_select_standalone_formats() {
        let plan = resolve_with_catalog(
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "paimon".into(),
                groups: vec![CoarseBuildGroupKind::Inspect],
            }])),
            &inputs(),
            &BuildCatalog::with_migrated(&["paimon"]),
        )
        .unwrap();
        assert_eq!(plan.requested_formats.len(), 1);
        assert_eq!(plan.worker_groups[0].format_ids, ["paimon"]);
        let roles = &plan.resolved_groups[0].private_roles;
        assert!(roles.contains(&"paimon.child.parquet".into()));
        assert!(roles.contains(&"paimon.child.orc".into()));
        assert!(roles.contains(&"paimon.child.avro".into()));
    }

    #[test]
    fn generator_helpers_are_exact_and_independent() {
        let plan = resolve_with_catalog(
            request(BuildSelection::Formats(vec![
                RequestedFormatSelection {
                    format_id: "orc".into(),
                    groups: vec![CoarseBuildGroupKind::Generate],
                },
                RequestedFormatSelection {
                    format_id: "hudi".into(),
                    groups: vec![CoarseBuildGroupKind::Generate],
                },
            ])),
            &inputs(),
            &BuildCatalog::with_migrated(&["orc", "hudi"]),
        )
        .unwrap();
        assert_eq!(
            plan.helpers
                .iter()
                .map(|helper| helper.helper_id.as_str())
                .collect::<Vec<_>>(),
            ["generator.hudi-jvm", "generator.orc-native"]
        );
    }

    #[test]
    fn managed_formats_resolve_but_remain_unpreparable_until_cutover() {
        let plan = resolve_build_plan(
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "parquet".into(),
                groups: vec![CoarseBuildGroupKind::Inspect, CoarseBuildGroupKind::Query],
            }])),
            &inputs(),
        )
        .unwrap();
        assert_eq!(plan.unmigrated_formats, ["parquet"]);
        assert!(!plan.can_prepare());
    }

    #[test]
    fn fine_functions_cannot_expand_the_resolved_build_groups() {
        let mut request = request(BuildSelection::Formats(vec![RequestedFormatSelection {
            format_id: "parquet".into(),
            groups: vec![CoarseBuildGroupKind::Inspect],
        }]));
        request.functions = vec!["parquet.query".into()];
        let failure = resolve_with_catalog(
            request,
            &inputs(),
            &BuildCatalog::with_migrated(&["parquet"]),
        )
        .unwrap_err();
        assert_eq!(failure.code, BuildFailureCode::FunctionOutsideBuildGroup);
    }

    #[test]
    fn unmigrated_formats_still_resolve_exact_planned_fine_function_closure() {
        let catalog = BuildCatalog::managed();
        let mut csv_request = request(BuildSelection::Formats(vec![RequestedFormatSelection {
            format_id: "csv".into(),
            groups: vec![CoarseBuildGroupKind::Inspect],
        }]));
        csv_request.functions = vec!["csv.preview".into()];
        let csv = resolve_with_catalog(csv_request, &inputs(), &catalog).unwrap();
        assert_eq!(
            csv.selected_functions,
            ["csv.open", "csv.preview", "csv.recognize"]
        );

        let mut hudi_request = request(BuildSelection::Formats(vec![RequestedFormatSelection {
            format_id: "hudi".into(),
            groups: vec![CoarseBuildGroupKind::Inspect],
        }]));
        hudi_request.functions = vec!["hudi.child.parquet.page-introspect".into()];
        let hudi = resolve_with_catalog(hudi_request, &inputs(), &catalog).unwrap();
        assert_eq!(
            hudi.selected_functions,
            [
                "hudi.child.parquet.page-introspect",
                "hudi.child.parquet.structure",
                "hudi.files",
                "hudi.open",
                "hudi.recognize",
            ]
        );
    }

    #[test]
    fn cache_cohort_tracks_compilation_topology_not_function_or_reason_selection() {
        let catalog = BuildCatalog::with_migrated(&["parquet"]);
        let explicit = resolve_with_catalog(
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "parquet".into(),
                groups: vec![CoarseBuildGroupKind::Inspect, CoarseBuildGroupKind::Query],
            }])),
            &inputs(),
            &catalog,
        )
        .unwrap();
        let mut narrow_request = request(BuildSelection::Formats(vec![RequestedFormatSelection {
            format_id: "parquet".into(),
            groups: vec![CoarseBuildGroupKind::Query],
        }]));
        narrow_request.functions = vec!["parquet.query".into()];
        let narrow = resolve_with_catalog(narrow_request, &inputs(), &catalog).unwrap();
        assert_eq!(
            explicit.cache.cache_cohort_sha256,
            narrow.cache.cache_cohort_sha256
        );
        assert_eq!(explicit.cache.worker_targets, narrow.cache.worker_targets);

        let generated = resolve_with_catalog(
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "parquet".into(),
                groups: vec![CoarseBuildGroupKind::Generate],
            }])),
            &inputs(),
            &catalog,
        )
        .unwrap();
        assert_ne!(
            explicit.cache.cache_cohort_sha256,
            generated.cache.cache_cohort_sha256
        );
        let mut release_request =
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "parquet".into(),
                groups: vec![CoarseBuildGroupKind::Inspect, CoarseBuildGroupKind::Query],
            }]));
        release_request.profile = BuildProfileV1::Release;
        let release = resolve_with_catalog(release_request, &inputs(), &catalog).unwrap();
        assert_ne!(
            explicit.cache.cache_cohort_sha256,
            release.cache.cache_cohort_sha256
        );
        let mut changed_lock = inputs();
        changed_lock.cargo_lock_sha256 = Sha256Digest("9".repeat(64));
        let changed_lock_plan = resolve_with_catalog(
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "parquet".into(),
                groups: vec![CoarseBuildGroupKind::Inspect, CoarseBuildGroupKind::Query],
            }])),
            &changed_lock,
            &catalog,
        )
        .unwrap();
        assert_ne!(
            explicit.cache.cache_cohort_sha256,
            changed_lock_plan.cache.cache_cohort_sha256
        );
        assert_ne!(
            explicit.cache.host_target,
            changed_lock_plan.cache.host_target
        );
    }

    #[test]
    fn helper_source_roots_follow_only_selected_generate_groups() {
        let catalog = BuildCatalog::with_migrated(&["orc", "hudi"]);
        let orc = resolve_with_catalog(
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "orc".into(),
                groups: vec![CoarseBuildGroupKind::Generate],
            }])),
            &inputs(),
            &catalog,
        )
        .unwrap();
        assert!(
            orc.source_input_roots
                .contains(&"tools/orc-generator".into())
        );
        assert!(
            !orc.source_input_roots
                .contains(&"tools/generator-runtime".into())
        );

        let hudi = resolve_with_catalog(
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "hudi".into(),
                groups: vec![CoarseBuildGroupKind::Generate],
            }])),
            &inputs(),
            &catalog,
        )
        .unwrap();
        assert!(
            hudi.source_input_roots
                .contains(&"tools/generator-runtime".into())
        );
        assert!(
            !hudi
                .source_input_roots
                .contains(&"tools/orc-generator".into())
        );
    }

    #[test]
    fn table_child_source_roots_follow_inspect_and_writer_closure() {
        let catalog = BuildCatalog::with_migrated(&["paimon"]);
        let inspect = resolve_with_catalog(
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "paimon".into(),
                groups: vec![CoarseBuildGroupKind::Inspect],
            }])),
            &inputs(),
            &catalog,
        )
        .unwrap();
        for child in ["parquet", "orc", "avro"] {
            assert!(
                inspect
                    .source_input_roots
                    .contains(&format!("crates/prisena-{child}")),
                "{child}"
            );
        }

        let generate = resolve_with_catalog(
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "paimon".into(),
                groups: vec![CoarseBuildGroupKind::Generate],
            }])),
            &inputs(),
            &catalog,
        )
        .unwrap();
        assert!(
            generate
                .source_input_roots
                .contains(&"crates/prisena-parquet".into())
        );
        assert!(
            !generate
                .source_input_roots
                .contains(&"crates/prisena-orc".into())
        );
        assert!(
            !generate
                .source_input_roots
                .contains(&"crates/prisena-avro".into())
        );
    }

    #[test]
    fn all_requires_at_least_one_completed_format_cutover() {
        let failure =
            resolve_build_plan(request(BuildSelection::AllMigrated), &inputs()).unwrap_err();
        assert_eq!(failure.code, BuildFailureCode::NoMigratedFormats);
    }

    #[test]
    fn unknown_duplicate_and_out_of_closure_inputs_fail_resolution() {
        let catalog = BuildCatalog::with_migrated(&["csv"]);
        let unknown = resolve_with_catalog(
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "json".into(),
                groups: vec![CoarseBuildGroupKind::Inspect],
            }])),
            &inputs(),
            &catalog,
        )
        .unwrap_err();
        assert_eq!(unknown.code, BuildFailureCode::UnknownFormat);

        let duplicate_format = resolve_with_catalog(
            request(BuildSelection::Formats(vec![
                RequestedFormatSelection {
                    format_id: "csv".into(),
                    groups: vec![CoarseBuildGroupKind::Inspect],
                },
                RequestedFormatSelection {
                    format_id: "csv".into(),
                    groups: vec![CoarseBuildGroupKind::Query],
                },
            ])),
            &inputs(),
            &catalog,
        )
        .unwrap_err();
        assert_eq!(duplicate_format.code, BuildFailureCode::DuplicateSelection);

        let duplicate_group = resolve_with_catalog(
            request(BuildSelection::Formats(vec![RequestedFormatSelection {
                format_id: "csv".into(),
                groups: vec![CoarseBuildGroupKind::Inspect, CoarseBuildGroupKind::Inspect],
            }])),
            &inputs(),
            &catalog,
        )
        .unwrap_err();
        assert_eq!(duplicate_group.code, BuildFailureCode::DuplicateSelection);
    }

    #[test]
    fn selection_order_does_not_change_the_normalized_plan() {
        let catalog = BuildCatalog::with_migrated(&["parquet", "csv"]);
        let first = resolve_with_catalog(
            request(BuildSelection::Formats(vec![
                RequestedFormatSelection {
                    format_id: "parquet".into(),
                    groups: vec![CoarseBuildGroupKind::Inspect],
                },
                RequestedFormatSelection {
                    format_id: "csv".into(),
                    groups: vec![CoarseBuildGroupKind::Query],
                },
            ])),
            &inputs(),
            &catalog,
        )
        .unwrap();
        let second = resolve_with_catalog(
            request(BuildSelection::Formats(vec![
                RequestedFormatSelection {
                    format_id: "csv".into(),
                    groups: vec![CoarseBuildGroupKind::Query],
                },
                RequestedFormatSelection {
                    format_id: "parquet".into(),
                    groups: vec![CoarseBuildGroupKind::Inspect],
                },
            ])),
            &inputs(),
            &catalog,
        )
        .unwrap();
        assert_eq!(first, second);

        let groups_reordered = resolve_with_catalog(
            request(BuildSelection::Formats(vec![
                RequestedFormatSelection {
                    format_id: "csv".into(),
                    groups: vec![CoarseBuildGroupKind::Query],
                },
                RequestedFormatSelection {
                    format_id: "parquet".into(),
                    groups: vec![CoarseBuildGroupKind::Query, CoarseBuildGroupKind::Inspect],
                },
            ])),
            &inputs(),
            &catalog,
        )
        .unwrap();
        let explicit_groups = resolve_with_catalog(
            request(BuildSelection::Formats(vec![
                RequestedFormatSelection {
                    format_id: "csv".into(),
                    groups: vec![CoarseBuildGroupKind::Query],
                },
                RequestedFormatSelection {
                    format_id: "parquet".into(),
                    groups: vec![CoarseBuildGroupKind::Inspect, CoarseBuildGroupKind::Query],
                },
            ])),
            &inputs(),
            &catalog,
        )
        .unwrap();
        assert_eq!(groups_reordered, explicit_groups);
    }
}
