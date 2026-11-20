//! Validation of one adapter's contribution into the operation catalog it
//! describes and serves.
//!
//! An adapter declares its Functions, operations and Query profiles. The
//! catalog is checked structurally (identities, ownership, callable
//! Functions, profiles, target kinds, the operation contract) and,
//! for a repository plugin, against its manifest: the adapter must be of the
//! declared format, own exactly the declared target and implement exactly the
//! declared Functions whose Query/Generate features are compiled.

use std::collections::{BTreeMap, BTreeSet};

use prisena_format_plugin_contract::{
    InspectionTargetKindV1, OPERATION_CATALOG_SCHEMA_V1, OperationCatalogV1, OperationClassV1,
    PlatformIdentity, function_format, grpc::valid_sha256_hex, grpc::valid_wire_id,
    managed_operation_contract_identity_v1, managed_operation_protocol_policy_v1,
    valid_format_identifier, validate_operation_catalog_v1,
};
use prisena_plugin_sdk::catalog::{
    AdapterContribution, AdapterFunctionDeclaration, AdapterOperationDeclaration,
    PrivateProfileDeclaration, PrivateProfileKind,
};
use prisena_plugin_sdk::plugin::PluginManifest;

use crate::plugin::compiled_functions;

/// Provider identity of the non-shipping lifecycle adapter.
#[cfg(feature = "lifecycle-test-adapter")]
pub const DEFAULT_WORKER_ID: &str = "prisena.default-worker.v1";

/// Keep only what this binary compiles for `manifest`: its declared
/// Functions, with Query and Generate only behind their Cargo features.
pub fn retain_compiled(contribution: &mut AdapterContribution, manifest: &PluginManifest) {
    let compiled = compiled_functions(manifest);
    contribution
        .functions
        .retain(|function| compiled.contains(&function.function_id.as_str()));
    contribution
        .operations
        .retain(|operation| compiled.contains(&operation.operation.function_id.as_str()));
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogErrorCode {
    CatalogLimitExceeded,
    InvalidIdentifier,
    InvalidDigest,
    EmptyAdapter,
    DuplicateInspectionOwner,
    DuplicateFunction,
    DuplicateOperation,
    DuplicateProfile,
    UnknownFunction,
    UncallableFunction,
    UnknownProfile,
    ProfileKindMismatch,
    ProfileDigestMismatch,
    TargetKindMismatch,
    InvalidOperationCatalog,
    ManifestMismatch,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatalogError {
    pub code: CatalogErrorCode,
    pub subject: String,
}

impl CatalogError {
    fn new(code: CatalogErrorCode, subject: impl Into<String>) -> Self {
        Self {
            code,
            subject: subject.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ValidatedDefaultWorkerCatalog {
    operation_catalog: OperationCatalogV1,
    format_id: String,
    function_ids: Vec<String>,
}

impl ValidatedDefaultWorkerCatalog {
    pub fn operation_catalog(&self) -> &OperationCatalogV1 {
        &self.operation_catalog
    }

    pub fn format_id(&self) -> &str {
        &self.format_id
    }

    pub fn function_ids(&self) -> &[String] {
        &self.function_ids
    }
}

/// Validate one adapter contribution. `manifest` is the repository
/// declaration of the plugin it implements; only the non-shipping lifecycle
/// adapter is validated without one.
pub fn validate_adapter_catalog(
    platform: &PlatformIdentity,
    contribution: &AdapterContribution,
    manifest: Option<&PluginManifest>,
) -> Result<ValidatedDefaultWorkerCatalog, CatalogError> {
    if contribution.inspection_target_kinds.is_empty()
        || contribution.functions.is_empty()
        || contribution.operations.is_empty()
    {
        return Err(CatalogError::new(
            CatalogErrorCode::EmptyAdapter,
            &contribution.adapter_id,
        ));
    }
    if contribution.functions.len() > prisena_format_plugin_contract::MAX_FUNCTIONS_PER_PLUGIN
        || contribution.operations.len()
            > prisena_format_plugin_contract::MAX_OPERATION_DECLARATIONS
    {
        return Err(CatalogError::new(
            CatalogErrorCode::CatalogLimitExceeded,
            &contribution.adapter_id,
        ));
    }
    if !valid_id(&contribution.adapter_id) || !valid_format_identifier(&contribution.format_id) {
        return Err(CatalogError::new(
            CatalogErrorCode::InvalidIdentifier,
            &contribution.adapter_id,
        ));
    }
    let owned_targets = contribution
        .inspection_target_kinds
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    if owned_targets.len() != contribution.inspection_target_kinds.len() {
        return Err(CatalogError::new(
            CatalogErrorCode::DuplicateInspectionOwner,
            &contribution.adapter_id,
        ));
    }

    let mut profiles = BTreeMap::<&str, &PrivateProfileDeclaration>::new();
    for profile in &contribution.profiles {
        if !valid_id(&profile.profile_id) {
            return Err(CatalogError::new(
                CatalogErrorCode::InvalidIdentifier,
                &profile.profile_id,
            ));
        }
        if !valid_sha256_hex(&profile.sha256.0) {
            return Err(CatalogError::new(
                CatalogErrorCode::InvalidDigest,
                &profile.profile_id,
            ));
        }
        if profiles.insert(&profile.profile_id, profile).is_some() {
            return Err(CatalogError::new(
                CatalogErrorCode::DuplicateProfile,
                &profile.profile_id,
            ));
        }
    }
    let mut functions = BTreeMap::<&str, &AdapterFunctionDeclaration>::new();
    for function in &contribution.functions {
        if function_format(&function.function_id) != Some(contribution.format_id.as_str()) {
            return Err(CatalogError::new(
                CatalogErrorCode::UnknownFunction,
                &function.function_id,
            ));
        }
        if functions.insert(&function.function_id, function).is_some() {
            return Err(CatalogError::new(
                CatalogErrorCode::DuplicateFunction,
                &function.function_id,
            ));
        }
    }
    let mut operations = BTreeMap::<&str, &AdapterOperationDeclaration>::new();
    for operation in &contribution.operations {
        if operations
            .insert(&operation.operation.operation_key, operation)
            .is_some()
        {
            return Err(CatalogError::new(
                CatalogErrorCode::DuplicateOperation,
                &operation.operation.operation_key,
            ));
        }
    }

    for (operation_key, operation) in &operations {
        validate_operation(operation_key, operation, &functions, &owned_targets)?;
        validate_operation_profiles(operation_key, operation, &profiles)?;
    }
    let callable = operations
        .values()
        .map(|operation| operation.operation.function_id.as_str())
        .collect::<BTreeSet<_>>();
    if let Some(function_id) = functions.keys().find(|id| !callable.contains(*id)) {
        return Err(CatalogError::new(
            CatalogErrorCode::UncallableFunction,
            *function_id,
        ));
    }
    if let Some(manifest) = manifest {
        validate_manifest_agreement(contribution, &functions, manifest)?;
    }

    let operation_catalog = OperationCatalogV1 {
        schema_version: OPERATION_CATALOG_SCHEMA_V1.into(),
        operation_contract: managed_operation_contract_identity_v1(platform),
        inspection_target_kinds: owned_targets.into_iter().collect(),
        operations: operations
            .values()
            .map(|operation| operation.operation.clone())
            .collect(),
    };
    validate_operation_catalog_v1(
        &operation_catalog,
        &operation_catalog.operation_contract,
        &managed_operation_protocol_policy_v1(),
    )
    .map_err(|error| CatalogError::new(CatalogErrorCode::InvalidOperationCatalog, error.subject))?;
    Ok(ValidatedDefaultWorkerCatalog {
        operation_catalog,
        format_id: contribution.format_id.clone(),
        function_ids: functions.keys().map(|id| (*id).to_owned()).collect(),
    })
}

/// A repository plugin's adapter implements its manifest exactly: the same
/// format, only the declared target, every declared compiled Function and
/// nothing else, including the mandatory Open and recognition.
fn validate_manifest_agreement(
    contribution: &AdapterContribution,
    functions: &BTreeMap<&str, &AdapterFunctionDeclaration>,
    manifest: &PluginManifest,
) -> Result<(), CatalogError> {
    if contribution.format_id != manifest.format_id {
        return Err(CatalogError::new(
            CatalogErrorCode::ManifestMismatch,
            "format",
        ));
    }
    if contribution.inspection_target_kinds != [manifest.target_kind()] {
        return Err(CatalogError::new(
            CatalogErrorCode::ManifestMismatch,
            "target-kind",
        ));
    }
    if manifest.local_file_read_lease.is_some()
        && (manifest.target_shape != prisena_format_plugin_contract::InspectionTargetShapeV1::File
            || manifest.source_authorities
                != [prisena_format_plugin_contract::OperationAuthorityKindV1::LocalFileRead])
    {
        return Err(CatalogError::new(
            CatalogErrorCode::ManifestMismatch,
            "local-file-read-lease",
        ));
    }
    // A captured copy is one regular file (ADR-0242): a directory target's
    // manifest never declares it, whatever admitted the declaration.
    if manifest.target_shape == prisena_format_plugin_contract::InspectionTargetShapeV1::Directory
        && manifest
            .source_authorities
            .contains(&prisena_format_plugin_contract::OperationAuthorityKindV1::CapturedCopyRead)
    {
        return Err(CatalogError::new(
            CatalogErrorCode::ManifestMismatch,
            "captured-copy-target-shape",
        ));
    }
    if manifest.target_shape == prisena_format_plugin_contract::InspectionTargetShapeV1::Directory
        && manifest
            .source_authorities
            .contains(&prisena_format_plugin_contract::OperationAuthorityKindV1::RemoteRangeRead)
    {
        return Err(CatalogError::new(
            CatalogErrorCode::ManifestMismatch,
            "remote-range-target-shape",
        ));
    }
    let expected_lease = manifest.local_file_read_lease.map(|policy| policy.policy());
    if contribution.operations.iter().any(|operation| {
        operation.operation.local_file_read_lease.as_ref()
            != (operation.operation.class == OperationClassV1::Open)
                .then_some(expected_lease.as_ref())
                .flatten()
    }) {
        return Err(CatalogError::new(
            CatalogErrorCode::ManifestMismatch,
            "local-file-read-lease",
        ));
    }
    let engine_settings = prisena_plugin_sdk::plugin_support::datafusion_setting_descriptors();
    if manifest
        .query_settings
        .iter()
        .any(prisena_plugin_sdk::plugin::DeclaredQuerySetting::assigns_table_layout_policy)
    {
        return Err(CatalogError::new(
            CatalogErrorCode::ManifestMismatch,
            "query-layout-setting",
        ));
    }
    if manifest.query_settings.iter().any(|setting| {
        engine_settings
            .iter()
            .any(|engine| engine.key() == setting.snapshot_key())
    }) {
        return Err(CatalogError::new(
            CatalogErrorCode::ManifestMismatch,
            "query-settings",
        ));
    }
    let expected_settings = engine_settings
        .into_iter()
        .chain(manifest.query_settings.iter().map(|setting| {
            prisena_format_plugin_contract::QuerySettingDescriptorV1::Boolean {
                key: setting.snapshot_key(),
                display_name: setting.display_name.into(),
                default: setting.default,
            }
        }))
        .collect::<Vec<_>>();
    if contribution
        .operations
        .iter()
        .filter_map(|operation| operation.operation.query.as_ref())
        .any(|query| query.table_layout != manifest.query_table_layout)
    {
        return Err(CatalogError::new(
            CatalogErrorCode::ManifestMismatch,
            "query-table-layout",
        ));
    }
    if contribution
        .operations
        .iter()
        .filter_map(|operation| operation.operation.query.as_ref())
        .any(|query| query.settings != expected_settings)
    {
        return Err(CatalogError::new(
            CatalogErrorCode::ManifestMismatch,
            "query-settings",
        ));
    }
    let expected = compiled_functions(manifest)
        .into_iter()
        .collect::<BTreeSet<_>>();
    let declared = functions.keys().copied().collect::<BTreeSet<_>>();
    if let Some(function_id) = expected.symmetric_difference(&declared).next() {
        return Err(CatalogError::new(
            CatalogErrorCode::ManifestMismatch,
            *function_id,
        ));
    }
    Ok(())
}

fn validate_operation(
    operation_key: &str,
    operation: &AdapterOperationDeclaration,
    functions: &BTreeMap<&str, &AdapterFunctionDeclaration>,
    owned_targets: &BTreeSet<InspectionTargetKindV1>,
) -> Result<(), CatalogError> {
    if !valid_id(operation_key) {
        return Err(CatalogError::new(
            CatalogErrorCode::InvalidIdentifier,
            operation_key,
        ));
    }
    if !functions.contains_key(operation.operation.function_id.as_str()) {
        return Err(CatalogError::new(
            CatalogErrorCode::UnknownFunction,
            &operation.operation.function_id,
        ));
    }
    let accepted_targets = operation
        .accepted_target_kinds
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    if accepted_targets.is_empty()
        || accepted_targets.len() != operation.accepted_target_kinds.len()
        || !accepted_targets.is_subset(owned_targets)
        || operation
            .operation
            .opened_target_kind
            .as_ref()
            .is_some_and(|target| !accepted_targets.contains(target))
        || operation.operation.query.as_ref().is_some_and(|query| {
            query
                .accepted_target_kinds
                .iter()
                .cloned()
                .collect::<BTreeSet<_>>()
                != accepted_targets
        })
    {
        return Err(CatalogError::new(
            CatalogErrorCode::TargetKindMismatch,
            operation_key,
        ));
    }
    Ok(())
}

/// Engine-backed operations name exactly the Query profiles their Query
/// declaration carries; no other operation names a profile.
fn validate_operation_profiles(
    operation_key: &str,
    operation: &AdapterOperationDeclaration,
    profiles: &BTreeMap<&str, &PrivateProfileDeclaration>,
) -> Result<(), CatalogError> {
    let unknown = || CatalogError::new(CatalogErrorCode::UnknownProfile, operation_key);
    let digest_mismatch =
        || CatalogError::new(CatalogErrorCode::ProfileDigestMismatch, operation_key);
    let named = &operation.profiles;
    if named
        .evidence_profile_ids
        .iter()
        .collect::<BTreeSet<_>>()
        .len()
        != named.evidence_profile_ids.len()
    {
        return Err(CatalogError::new(
            CatalogErrorCode::DuplicateProfile,
            operation_key,
        ));
    }
    let Some(query) = operation.operation.query.as_ref() else {
        return if named.settings_profile_id.is_some()
            || named.editor_profile_id.is_some()
            || !named.evidence_profile_ids.is_empty()
        {
            Err(unknown())
        } else {
            Ok(())
        };
    };
    let settings = named.settings_profile_id.as_deref().ok_or_else(unknown)?;
    let settings = require_profile(profiles, settings, PrivateProfileKind::SettingsSchema)?;
    if settings.profile_id != query.settings_schema.profile_id
        || settings.sha256 != query.settings_schema.sha256
    {
        return Err(digest_mismatch());
    }
    let declared_evidence = query
        .evidence
        .iter()
        .map(|item| (item.profile.profile_id.as_str(), &item.profile))
        .collect::<BTreeMap<_, _>>();
    if declared_evidence.len() != named.evidence_profile_ids.len() {
        return Err(unknown());
    }
    for evidence in &named.evidence_profile_ids {
        let profile = require_profile(profiles, evidence, PrivateProfileKind::Evidence)?;
        let expected = declared_evidence
            .get(evidence.as_str())
            .ok_or_else(unknown)?;
        if profile.sha256 != expected.sha256 {
            return Err(digest_mismatch());
        }
    }
    let editor = named.editor_profile_id.as_deref().ok_or_else(unknown)?;
    let editor = require_profile(profiles, editor, PrivateProfileKind::Editor)?;
    if editor.profile_id != query.editor_profile.profile_id
        || editor.sha256 != query.editor_profile.sha256
    {
        return Err(digest_mismatch());
    }
    Ok(())
}

fn require_profile<'a>(
    profiles: &BTreeMap<&str, &'a PrivateProfileDeclaration>,
    profile_id: &str,
    expected: PrivateProfileKind,
) -> Result<&'a PrivateProfileDeclaration, CatalogError> {
    let profile = profiles
        .get(profile_id)
        .copied()
        .ok_or_else(|| CatalogError::new(CatalogErrorCode::UnknownProfile, profile_id))?;
    if profile.kind != expected {
        return Err(CatalogError::new(
            CatalogErrorCode::ProfileKindMismatch,
            profile_id,
        ));
    }
    Ok(profile)
}

fn valid_id(value: &str) -> bool {
    valid_wire_id(value, 160)
}

#[cfg(all(test, feature = "plugin-parquet"))]
mod file_lease_tests {
    use super::*;
    use prisena_format_plugin_contract::{
        LocalFileReadLeaseModeV1, OperationAuthorityKindV1, OperationClassV1,
    };
    use prisena_plugin_sdk::plugin::DeclaredFileReadLease;

    #[test]
    fn the_parquet_catalog_admits_ranges_only_in_remote_source_builds() {
        let manifest = &prisena_plugin_parquet::MANIFEST;
        let mut contribution = prisena_plugin_sdk::plugin_support::declared_contribution(manifest);
        retain_compiled(&mut contribution, manifest);
        validate_adapter_catalog(&crate::native_platform(), &contribution, Some(manifest)).unwrap();
        for declaration in contribution.operations {
            let operation = declaration.operation;
            let reading = matches!(
                operation.class,
                OperationClassV1::Open
                    | OperationClassV1::LiveRead
                    | OperationClassV1::EngineExecution
            );
            let remote = cfg!(feature = "remote-sources") && reading;
            assert_eq!(
                operation
                    .required_authority
                    .contains(&OperationAuthorityKindV1::RemoteRangeRead),
                remote,
                "{}",
                operation.operation_key,
            );
            assert_eq!(operation.uses_only_local_authority(), !remote);
        }
    }

    #[test]
    fn a_directory_target_cannot_declare_remote_ranges() {
        let manifest = PluginManifest {
            target_shape: prisena_format_plugin_contract::InspectionTargetShapeV1::Directory,
            source_authorities: &[
                OperationAuthorityKindV1::LocalDirectoryRead,
                OperationAuthorityKindV1::RemoteRangeRead,
            ],
            ..prisena_plugin_parquet::MANIFEST
        };
        let mut contribution = prisena_plugin_sdk::plugin_support::declared_contribution(&manifest);
        retain_compiled(&mut contribution, &manifest);
        let error =
            validate_adapter_catalog(&crate::native_platform(), &contribution, Some(&manifest))
                .unwrap_err();
        assert_eq!(error.code, CatalogErrorCode::ManifestMismatch);
        assert_eq!(error.subject, "remote-range-target-shape");
    }

    #[test]
    fn a_synthetic_native_lease_must_agree_with_its_generated_sdk_open() {
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        let manifest = PluginManifest {
            source_authorities: &[OperationAuthorityKindV1::LocalFileRead],
            local_file_read_lease: Some(DeclaredFileReadLease {
                mode: LocalFileReadLeaseModeV1::SharedOfdWholeFile,
                maximum_source_bytes: 1024,
                absent_suffixes: &[".wal"],
            }),
            ..prisena_plugin_parquet::MANIFEST
        };
        let mut contribution = prisena_plugin_sdk::plugin_support::declared_contribution(&manifest);
        retain_compiled(&mut contribution, &manifest);
        validate_adapter_catalog(&platform, &contribution, Some(&manifest)).unwrap();
        let open = contribution
            .operations
            .iter_mut()
            .find(|operation| operation.operation.class == OperationClassV1::Open)
            .unwrap();
        let expected = open.operation.local_file_read_lease.take().unwrap();
        assert_eq!(
            validate_adapter_catalog(&platform, &contribution, Some(&manifest))
                .unwrap_err()
                .code,
            CatalogErrorCode::ManifestMismatch
        );
        contribution
            .operations
            .iter_mut()
            .find(|operation| operation.operation.class == OperationClassV1::Open)
            .unwrap()
            .operation
            .local_file_read_lease = Some(expected);
        let plain = PluginManifest {
            local_file_read_lease: None,
            ..manifest
        };
        assert_eq!(
            validate_adapter_catalog(&platform, &contribution, Some(&plain))
                .unwrap_err()
                .code,
            CatalogErrorCode::ManifestMismatch
        );
        let wider = PluginManifest {
            source_authorities: &[
                OperationAuthorityKindV1::LocalFileRead,
                OperationAuthorityKindV1::RemoteRead,
            ],
            ..manifest
        };
        assert_eq!(
            validate_adapter_catalog(&platform, &contribution, Some(&wider))
                .unwrap_err()
                .code,
            CatalogErrorCode::ManifestMismatch
        );
        let mut invalid = manifest;
        invalid
            .local_file_read_lease
            .as_mut()
            .unwrap()
            .absent_suffixes = &[".wal", ".wal"];
        let mut invalid_contribution =
            prisena_plugin_sdk::plugin_support::declared_contribution(&invalid);
        retain_compiled(&mut invalid_contribution, &invalid);
        assert_eq!(
            validate_adapter_catalog(&platform, &invalid_contribution, Some(&invalid))
                .unwrap_err()
                .code,
            CatalogErrorCode::InvalidOperationCatalog
        );
    }
}

#[cfg(all(test, feature = "lifecycle-test-adapter"))]
mod tests {
    use super::*;
    use crate::test_adapter::LifecycleTestAdapter;
    use prisena_format_plugin_contract::{
        InspectionTargetShapeV1, OperationAuthorityKindV1, OperationClassV1, Sha256Digest,
    };
    use prisena_plugin_sdk::adapter::DefaultFormatAdapter;
    use prisena_plugin_sdk::plugin::{DeclaredFunction, PluginRecognition};

    fn platform() -> PlatformIdentity {
        PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        }
    }

    fn contribution() -> AdapterContribution {
        LifecycleTestAdapter::default().contribution(&platform())
    }

    fn error_for(contribution: &AdapterContribution) -> CatalogErrorCode {
        validate_adapter_catalog(&platform(), contribution, None)
            .unwrap_err()
            .code
    }

    const fn declared(id: &'static str, class: OperationClassV1) -> DeclaredFunction {
        DeclaredFunction { id, class }
    }

    const GENERATE: DeclaredFunction = declared("parquet.generate", OperationClassV1::Generation);
    const OPEN: DeclaredFunction = declared("parquet.open", OperationClassV1::Open);
    const QUERY: DeclaredFunction = declared("parquet.query", OperationClassV1::EngineExecution);
    const RECOGNIZE: DeclaredFunction = declared("parquet.recognize", OperationClassV1::Control);

    const MANIFEST: PluginManifest = PluginManifest {
        query_table_layout: prisena_format_plugin_contract::QueryTableLayoutV1::DataWithMetadata,
        id: "lifecycle",
        format_id: "parquet",
        target_kind: "parquetFile",
        target_shape: InspectionTargetShapeV1::File,
        open_order: 10,
        functions: &[GENERATE, QUERY, RECOGNIZE],
        local_file_read_lease: None,
        source_authorities: &[OperationAuthorityKindV1::LocalFileRead],
        recognition: PluginRecognition {
            directory_markers: &[],
            extensions: &[".parquet"],
            magic_start_hex: None,
            magic_end_hex: None,
            magic_extensionless: false,
        },
        query_settings: &[],
        levels: &[],
    };

    /// F6: the Worker refuses a directory manifest that declares captured
    /// copies even if a synthetic declaration got past the generator.
    #[test]
    fn a_directory_manifest_cannot_declare_captured_copies() {
        let contribution = contribution();
        let functions = contribution
            .functions
            .iter()
            .map(|function| (function.function_id.as_str(), function))
            .collect();
        let directory = PluginManifest {
            target_shape: InspectionTargetShapeV1::Directory,
            source_authorities: &[
                OperationAuthorityKindV1::LocalDirectoryRead,
                OperationAuthorityKindV1::CapturedCopyRead,
            ],
            ..MANIFEST
        };
        let failure =
            validate_manifest_agreement(&contribution, &functions, &directory).unwrap_err();
        assert_eq!(failure.code, CatalogErrorCode::ManifestMismatch);
        assert_eq!(failure.subject, "captured-copy-target-shape");
        // A file manifest may declare them.
        let file = PluginManifest {
            source_authorities: &[
                OperationAuthorityKindV1::LocalFileRead,
                OperationAuthorityKindV1::CapturedCopyRead,
            ],
            ..MANIFEST
        };
        if let Err(failure) = validate_manifest_agreement(&contribution, &functions, &file) {
            assert_ne!(failure.subject, "captured-copy-target-shape");
        }
    }

    #[test]
    fn manifests_cannot_shadow_executor_threads_or_change_engine_bounds() {
        let mismatched_layout = PluginManifest {
            query_table_layout: prisena_format_plugin_contract::QueryTableLayoutV1::SchemaQualified,
            ..MANIFEST
        };
        let layout_contribution = contribution();
        let layout_functions = layout_contribution
            .functions
            .iter()
            .map(|function| (function.function_id.as_str(), function))
            .collect();
        let failure = validate_manifest_agreement(
            &layout_contribution,
            &layout_functions,
            &mismatched_layout,
        )
        .unwrap_err();
        assert_eq!(failure.code, CatalogErrorCode::ManifestMismatch);
        assert_eq!(failure.subject, "query-table-layout");
        let reserved = PluginManifest {
            query_settings: &[prisena_plugin_sdk::plugin::DeclaredQuerySetting {
                key: "executorThreads",
                display_name: "Shadow",
                default: false,
                engine_keys: &["datafusion.execution.parquet.pushdown_filters"],
            }],
            ..MANIFEST
        };
        let functions = contribution()
            .functions
            .into_iter()
            .map(|function| (function.function_id.clone(), function))
            .collect::<BTreeMap<_, _>>();
        let refs = functions
            .iter()
            .map(|(id, function)| (id.as_str(), function))
            .collect();
        assert_eq!(
            validate_manifest_agreement(&contribution(), &refs, &reserved)
                .unwrap_err()
                .code,
            CatalogErrorCode::ManifestMismatch
        );
        let mut contribution = contribution();
        for query in contribution
            .operations
            .iter_mut()
            .filter_map(|operation| operation.operation.query.as_mut())
        {
            for descriptor in &mut query.settings {
                if let prisena_format_plugin_contract::QuerySettingDescriptorV1::Integer {
                    key,
                    maximum,
                    ..
                } = descriptor
                    && key == "queryEngine.executorThreads"
                {
                    *maximum = 17;
                }
            }
        }
        assert_eq!(
            validate_manifest_agreement(&contribution, &refs, &MANIFEST)
                .unwrap_err()
                .code,
            CatalogErrorCode::ManifestMismatch
        );
    }

    #[test]
    fn lifecycle_catalog_is_validated_and_canonically_ordered() {
        let catalog = validate_adapter_catalog(&platform(), &contribution(), None).unwrap();
        let keys = catalog
            .operation_catalog()
            .operations
            .iter()
            .map(|operation| operation.operation_key.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            keys,
            [
                "lifecycle.generate",
                "lifecycle.open",
                "lifecycle.project",
                "lifecycle.query"
            ]
        );
        assert_eq!(catalog.format_id(), "parquet");
        assert_eq!(
            catalog.function_ids(),
            ["parquet.generate", "parquet.query", "parquet.recognize"]
        );
    }

    #[test]
    fn duplicate_inspection_owner_is_rejected_before_routing() {
        let mut duplicate = contribution();
        duplicate
            .inspection_target_kinds
            .push(InspectionTargetKindV1::from_static("parquetFile"));
        assert_eq!(
            error_for(&duplicate),
            CatalogErrorCode::DuplicateInspectionOwner
        );
    }

    #[test]
    fn adapter_without_a_callable_operation_is_rejected() {
        let mut empty = contribution();
        empty.operations.clear();
        assert_eq!(error_for(&empty), CatalogErrorCode::EmptyAdapter);
    }

    #[test]
    fn every_advertised_function_requires_a_callable_operation() {
        let mut uncallable = contribution();
        uncallable.functions.push(AdapterFunctionDeclaration {
            function_id: "parquet.open".into(),
        });
        assert_eq!(error_for(&uncallable), CatalogErrorCode::UncallableFunction);
    }

    #[test]
    fn functions_belong_to_the_adapter_format() {
        let mut foreign = contribution();
        foreign.functions[0].function_id = "csvProbe.recognize".into();
        assert_eq!(error_for(&foreign), CatalogErrorCode::UnknownFunction);
    }

    #[test]
    fn query_profiles_and_target_bindings_match_the_private_catalog() {
        let mut wrong_settings = contribution();
        wrong_settings
            .operations
            .iter_mut()
            .find(|operation| operation.operation.class == OperationClassV1::EngineExecution)
            .unwrap()
            .operation
            .query
            .as_mut()
            .unwrap()
            .settings_schema
            .sha256 = Sha256Digest("b".repeat(64));
        assert_eq!(
            error_for(&wrong_settings),
            CatalogErrorCode::ProfileDigestMismatch
        );

        let mut wrong_targets = contribution();
        wrong_targets
            .operations
            .iter_mut()
            .find(|operation| operation.operation.class == OperationClassV1::EngineExecution)
            .unwrap()
            .operation
            .query
            .as_mut()
            .unwrap()
            .accepted_target_kinds = Vec::new();
        assert_eq!(
            error_for(&wrong_targets),
            CatalogErrorCode::TargetKindMismatch
        );
    }

    #[test]
    fn a_plugin_adapter_implements_exactly_its_manifest() {
        let compiled = |manifest: &PluginManifest| {
            let mut contribution = contribution();
            retain_compiled(&mut contribution, manifest);
            validate_adapter_catalog(&platform(), &contribution, Some(manifest))
        };
        compiled(&MANIFEST).unwrap();
        let other_format = PluginManifest {
            format_id: "csvProbe",
            ..MANIFEST
        };
        assert_eq!(
            compiled(&other_format).unwrap_err(),
            CatalogError::new(CatalogErrorCode::ManifestMismatch, "format")
        );
        let other_target = PluginManifest {
            target_kind: "parquetTable",
            ..MANIFEST
        };
        assert_eq!(
            compiled(&other_target).unwrap_err(),
            CatalogError::new(CatalogErrorCode::ManifestMismatch, "target-kind")
        );
        let missing = PluginManifest {
            functions: &[OPEN, RECOGNIZE],
            ..MANIFEST
        };
        assert_eq!(
            compiled(&missing).unwrap_err(),
            CatalogError::new(CatalogErrorCode::ManifestMismatch, "parquet.open")
        );

        let mut narrowed = contribution();
        retain_compiled(
            &mut narrowed,
            &PluginManifest {
                functions: &[RECOGNIZE],
                ..MANIFEST
            },
        );
        assert_eq!(
            narrowed
                .functions
                .iter()
                .map(|function| function.function_id.as_str())
                .collect::<Vec<_>>(),
            ["parquet.recognize"]
        );
        assert!(
            narrowed
                .operations
                .iter()
                .all(|operation| operation.operation.function_id == "parquet.recognize")
        );
    }
}
