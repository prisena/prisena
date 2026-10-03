//! Validation of one adapter's contribution into the operation catalog it
//! describes and serves.
//!
//! An adapter declares its Functions, operations and Query profiles. The
//! catalog is checked structurally (identities, ownership, prerequisites,
//! callable Functions, profiles, target kinds, the operation contract) and,
//! for a repository plugin, against its manifest: the adapter must be of the
//! declared format, own exactly the declared target and implement exactly the
//! declared Functions whose Query/Generate features are compiled.

use std::collections::{BTreeMap, BTreeSet};

use prisena_format_plugin_contract::{
    InspectionTargetKindV1, OPERATION_CATALOG_SCHEMA_V1, OperationCatalogV1, OperationClassV1,
    OperationDeclarationV1, PlatformIdentity, Sha256Digest, function_format,
    grpc::valid_sha256_hex, grpc::valid_wire_id, managed_operation_contract_identity_v1,
    managed_operation_protocol_policy_v1, valid_format_identifier, validate_operation_catalog_v1,
};
use serde::Serialize;

use crate::plugin::PluginManifest;

/// Provider identity of the non-shipping lifecycle adapter.
#[cfg(feature = "lifecycle-test-adapter")]
pub const DEFAULT_WORKER_ID: &str = "prisena.default-worker.v1";

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PrivateProfileKind {
    SettingsSchema,
    Evidence,
    Editor,
}

/// One Query profile an engine-backed operation names.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivateProfileDeclaration {
    pub profile_id: String,
    pub kind: PrivateProfileKind,
    pub sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationProfiles {
    pub settings_profile_id: Option<String>,
    pub evidence_profile_ids: Vec<String>,
    pub editor_profile_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterFunctionDeclaration {
    pub function_id: String,
    /// Functions of the same adapter this one needs first.
    pub requires: Vec<String>,
}

/// The fixed result ceiling an operation declares. A Query's complete Run
/// result is bounded by its Job's frozen `resultPayloadMib`, so its
/// declaration is the contract maximum and that policy governs (ADR-0142).
/// Every other operation keeps its own fixed 2 MiB bound.
// A build that compiles no plugin (the lifecycle-only workspace default)
// leaves this adapter-authoring helper unused.
#[allow(dead_code)]
pub(crate) fn declared_response_bytes(class: OperationClassV1) -> u32 {
    if class == OperationClassV1::EngineExecution {
        prisena_format_plugin_contract::MAX_OPERATION_PRIVATE_PAYLOAD_BYTES
    } else {
        2 * 1024 * 1024
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterOperationDeclaration {
    pub operation: OperationDeclarationV1,
    pub requires: Vec<String>,
    pub accepted_target_kinds: Vec<InspectionTargetKindV1>,
    pub profiles: OperationProfiles,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterContribution {
    pub adapter_id: String,
    pub format_id: String,
    pub inspection_target_kinds: Vec<InspectionTargetKindV1>,
    pub functions: Vec<AdapterFunctionDeclaration>,
    pub profiles: Vec<PrivateProfileDeclaration>,
    pub operations: Vec<AdapterOperationDeclaration>,
}

impl AdapterContribution {
    /// Keep only what this binary compiles for `manifest`: its declared
    /// Functions, with Query and Generate only behind their Cargo features.
    pub fn retain_compiled(&mut self, manifest: &PluginManifest) {
        let compiled = manifest.compiled_functions();
        self.functions
            .retain(|function| compiled.contains(&function.function_id.as_str()));
        self.operations
            .retain(|operation| compiled.contains(&operation.operation.function_id.as_str()));
    }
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
    UnknownPrerequisite,
    PrerequisiteCycle,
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

    for (function_id, function) in &functions {
        if function
            .requires
            .iter()
            .any(|required| !functions.contains_key(required.as_str()))
        {
            return Err(CatalogError::new(
                CatalogErrorCode::UnknownPrerequisite,
                *function_id,
            ));
        }
    }
    for (operation_key, operation) in &operations {
        validate_operation(
            operation_key,
            operation,
            &functions,
            &operations,
            &owned_targets,
        )?;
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
    validate_prerequisites(
        functions
            .iter()
            .map(|(id, function)| (*id, function.requires.as_slice())),
    )?;
    validate_prerequisites(
        operations
            .iter()
            .map(|(id, operation)| (*id, operation.requires.as_slice())),
    )?;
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
    let expected = manifest
        .compiled_functions()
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
    operations: &BTreeMap<&str, &AdapterOperationDeclaration>,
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
    if operation
        .requires
        .iter()
        .any(|required| !operations.contains_key(required.as_str()))
    {
        return Err(CatalogError::new(
            CatalogErrorCode::UnknownPrerequisite,
            operation_key,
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

fn validate_prerequisites<'a>(
    values: impl Iterator<Item = (&'a str, &'a [String])>,
) -> Result<(), CatalogError> {
    let values = values.collect::<BTreeMap<_, _>>();
    for (id, requires) in &values {
        let unique = requires.iter().collect::<BTreeSet<_>>();
        if unique.len() != requires.len()
            || requires
                .iter()
                .any(|required| !values.contains_key(required.as_str()))
        {
            return Err(CatalogError::new(
                CatalogErrorCode::UnknownPrerequisite,
                *id,
            ));
        }
    }
    let mut resolved = BTreeSet::new();
    loop {
        let before = resolved.len();
        for (id, requires) in &values {
            if requires
                .iter()
                .all(|required| resolved.contains(required.as_str()))
            {
                resolved.insert(*id);
            }
        }
        if resolved.len() == values.len() {
            return Ok(());
        }
        if resolved.len() == before {
            return Err(CatalogError::new(
                CatalogErrorCode::PrerequisiteCycle,
                "catalog-prerequisites",
            ));
        }
    }
}

fn valid_id(value: &str) -> bool {
    valid_wire_id(value, 160)
}

#[cfg(all(test, feature = "lifecycle-test-adapter"))]
mod tests {
    use super::*;
    use crate::adapter::DefaultFormatAdapter;
    use crate::plugin::PluginRecognition;
    use crate::test_adapter::LifecycleTestAdapter;
    use prisena_format_plugin_contract::InspectionTargetShapeV1;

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

    const MANIFEST: PluginManifest = PluginManifest {
        id: "lifecycle",
        format_id: "parquet",
        target_kind: "parquetFile",
        target_shape: InspectionTargetShapeV1::File,
        open_order: 10,
        functions: &["parquet.generate", "parquet.query", "parquet.recognize"],
        recognition: PluginRecognition {
            extensions: &[".parquet"],
            magic_start_hex: None,
            magic_end_hex: None,
            magic_extensionless: false,
        },
    };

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
            requires: vec!["parquet.recognize".into()],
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
    fn unknown_and_cyclic_prerequisites_are_rejected() {
        let mut unknown = contribution();
        unknown.functions[0].requires = vec!["parquet.missing".into()];
        assert_eq!(error_for(&unknown), CatalogErrorCode::UnknownPrerequisite);

        let mut cyclic = contribution();
        cyclic
            .functions
            .iter_mut()
            .find(|function| function.function_id == "parquet.recognize")
            .unwrap()
            .requires = vec!["parquet.recognize".into()];
        assert_eq!(error_for(&cyclic), CatalogErrorCode::PrerequisiteCycle);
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
            contribution.retain_compiled(manifest);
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
            functions: &["parquet.open", "parquet.recognize"],
            ..MANIFEST
        };
        assert_eq!(
            compiled(&missing).unwrap_err(),
            CatalogError::new(CatalogErrorCode::ManifestMismatch, "parquet.open")
        );

        let mut narrowed = contribution();
        narrowed.retain_compiled(&PluginManifest {
            functions: &["parquet.recognize"],
            ..MANIFEST
        });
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
