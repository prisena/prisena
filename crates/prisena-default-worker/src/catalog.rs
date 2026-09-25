use std::collections::{BTreeMap, BTreeSet};

use prisena_format_plugin_contract::{
    CoarseBuildGroup, CoarseBuildGroupKind, FunctionCatalogEntryV1, InspectionTargetKindV1,
    OPERATION_CATALOG_SCHEMA_V1, OperationCatalogV1, OperationClassV1, OperationDeclarationV1,
    PlatformIdentity, Sha256Digest, grpc::valid_sha256_hex, grpc::valid_wire_id,
    managed_function_catalog_v1, managed_operation_contract_identity_v1,
    managed_operation_protocol_policy_v1, validate_operation_catalog_v1,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub const DEFAULT_WORKER_ID: &str = "prisena.default-worker.v1";
pub const MAX_ADAPTERS: usize = 8;
const GENERATABLE_FORMATS: [FormatId; 6] = [
    FormatId::Parquet,
    FormatId::Avro,
    FormatId::Csv,
    FormatId::Paimon,
    FormatId::Iceberg,
    FormatId::Delta,
];

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FormatId {
    Parquet,
    Orc,
    Avro,
    Csv,
    Paimon,
    Iceberg,
    Delta,
    Hudi,
}

impl FormatId {
    pub const ALL: [Self; 8] = [
        Self::Parquet,
        Self::Orc,
        Self::Avro,
        Self::Csv,
        Self::Paimon,
        Self::Iceberg,
        Self::Delta,
        Self::Hudi,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Parquet => "parquet",
            Self::Orc => "orc",
            Self::Avro => "avro",
            Self::Csv => "csv",
            Self::Paimon => "paimon",
            Self::Iceberg => "iceberg",
            Self::Delta => "delta",
            Self::Hudi => "hudi",
        }
    }

    pub const fn target_kind(self) -> InspectionTargetKind {
        match self {
            Self::Parquet => InspectionTargetKind::ParquetFile,
            Self::Orc => InspectionTargetKind::OrcFile,
            Self::Avro => InspectionTargetKind::AvroFile,
            Self::Csv => InspectionTargetKind::CsvFile,
            Self::Paimon => InspectionTargetKind::PaimonTable,
            Self::Iceberg => InspectionTargetKind::IcebergTable,
            Self::Delta => InspectionTargetKind::DeltaTable,
            Self::Hudi => InspectionTargetKind::HudiTable,
        }
    }
}

pub type InspectionTargetKind = InspectionTargetKindV1;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompiledFormatSet {
    formats: BTreeSet<FormatId>,
    query: bool,
    generators: BTreeSet<FormatId>,
    all_formats_feature: bool,
    lifecycle_test_adapter: bool,
    plugin_functions: BTreeMap<FormatId, BTreeSet<String>>,
}

impl CompiledFormatSet {
    pub fn current() -> Self {
        let mut formats = BTreeSet::new();
        for (enabled, format) in [
            (cfg!(feature = "format-parquet"), FormatId::Parquet),
            (cfg!(feature = "format-orc"), FormatId::Orc),
            (cfg!(feature = "format-avro"), FormatId::Avro),
            (cfg!(feature = "format-csv"), FormatId::Csv),
            (cfg!(feature = "format-paimon"), FormatId::Paimon),
            (cfg!(feature = "format-iceberg"), FormatId::Iceberg),
            (cfg!(feature = "format-delta"), FormatId::Delta),
            (cfg!(feature = "format-hudi"), FormatId::Hudi),
        ] {
            if enabled {
                formats.insert(format);
            }
        }
        Self {
            formats,
            query: cfg!(feature = "query"),
            generators: [
                (cfg!(feature = "generate-parquet"), FormatId::Parquet),
                (cfg!(feature = "generate-avro"), FormatId::Avro),
                (cfg!(feature = "generate-csv"), FormatId::Csv),
                (cfg!(feature = "generate-paimon"), FormatId::Paimon),
                (cfg!(feature = "generate-iceberg"), FormatId::Iceberg),
                (cfg!(feature = "generate-delta"), FormatId::Delta),
            ]
            .into_iter()
            .filter_map(|(enabled, format)| enabled.then_some(format))
            .collect(),
            all_formats_feature: cfg!(feature = "all-formats"),
            lifecycle_test_adapter: cfg!(feature = "lifecycle-test-adapter"),
            plugin_functions: BTreeMap::new(),
        }
    }

    pub fn formats(&self) -> impl ExactSizeIterator<Item = FormatId> + '_ {
        self.formats.iter().copied()
    }

    pub fn contains(&self, format: FormatId) -> bool {
        self.formats.contains(&format)
    }

    pub fn is_valid_production_set(&self) -> bool {
        !self.lifecycle_test_adapter
            && !self.formats.is_empty()
            && self.generators.is_subset(&self.formats)
            && self
                .generators
                .is_subset(&GENERATABLE_FORMATS.into_iter().collect())
            && (!self.all_formats_feature || self.formats == FormatId::ALL.into_iter().collect())
    }

    pub fn has_lifecycle_test_adapter(&self) -> bool {
        self.lifecycle_test_adapter
    }

    pub fn retain_compiled_capabilities(&self, contribution: &mut AdapterContribution) {
        contribution
            .functions
            .retain(|function| self.expected_function(&function.function_id));
        contribution
            .operations
            .retain(|operation| self.expected_function(&operation.operation.function_id));
    }

    #[cfg(feature = "format-parquet")]
    pub(crate) fn select_plugin_functions(&mut self, format: FormatId, functions: &[&str]) {
        self.plugin_functions.insert(
            format,
            functions.iter().map(|id| (*id).to_owned()).collect(),
        );
    }

    fn expected_function(&self, function_id: &str) -> bool {
        if self.plugin_functions.iter().any(|(format, functions)| {
            function_id.starts_with(&format!("{}.", format.as_str()))
                && !functions.contains(function_id)
        }) {
            return false;
        }

        (!function_id.ends_with(".query") || self.query)
            && (!function_id.ends_with(".generate")
                || self
                    .generators
                    .iter()
                    .any(|format| function_id == format!("{}.generate", format.as_str())))
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PrivateProfileKind {
    RequestSchema,
    ResultSchema,
    SettingsSchema,
    Evidence,
    Editor,
    Frontend,
}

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
    pub request_profile_id: String,
    pub result_profile_id: String,
    pub settings_profile_id: Option<String>,
    pub evidence_profile_ids: Vec<String>,
    pub editor_profile_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterFunctionDeclaration {
    pub function_id: String,
    pub requires: Vec<String>,
    pub frontend_profile_id: String,
}

/// The fixed result ceiling a production operation declares. A Query's
/// complete Run result is bounded by its Job's frozen `resultPayloadMib`, so
/// its declaration is the contract maximum and that policy governs
/// (ADR-0142). Every other operation keeps its own fixed 2 MiB bound.
#[cfg(any(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro",
    feature = "format-orc",
    feature = "format-paimon",
    feature = "format-iceberg",
    feature = "format-delta",
    feature = "format-hudi"
))]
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
    pub accepted_target_kinds: Vec<InspectionTargetKind>,
    pub profiles: OperationProfiles,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterContribution {
    pub adapter_id: String,
    pub format_id: String,
    pub inspection_target_kinds: Vec<InspectionTargetKind>,
    pub functions: Vec<AdapterFunctionDeclaration>,
    pub profiles: Vec<PrivateProfileDeclaration>,
    pub operations: Vec<AdapterOperationDeclaration>,
    pub production_ready: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogMode {
    #[cfg(feature = "lifecycle-test-adapter")]
    LifecycleTest,
    #[cfg(any(
        feature = "format-parquet",
        feature = "format-csv",
        feature = "format-avro",
        feature = "format-orc",
        feature = "format-paimon",
        feature = "format-iceberg",
        feature = "format-delta",
        feature = "format-hudi"
    ))]
    #[doc(hidden)]
    #[cfg_attr(prisena_plugin_selected, allow(dead_code))]
    AdapterTest,
    Production,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogErrorCode {
    InvalidFeatureTopology,
    CatalogLimitExceeded,
    InvalidIdentifier,
    InvalidDigest,
    EmptyCatalog,
    EmptyAdapter,
    DuplicateAdapter,
    DuplicateFormatOwner,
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
    IncompleteProductionClosure,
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
    build_groups: Vec<CoarseBuildGroup>,
    compiled_private_roles: Vec<String>,
    format_ids: Vec<String>,
    function_ids: Vec<String>,
}

impl ValidatedDefaultWorkerCatalog {
    pub fn operation_catalog(&self) -> &OperationCatalogV1 {
        &self.operation_catalog
    }

    pub fn format_ids(&self) -> &[String] {
        &self.format_ids
    }

    pub fn build_groups(&self) -> &[CoarseBuildGroup] {
        &self.build_groups
    }

    pub fn compiled_private_roles(&self) -> &[String] {
        &self.compiled_private_roles
    }

    pub fn function_ids(&self) -> &[String] {
        &self.function_ids
    }
}

pub fn validate_adapter_catalog(
    platform: &PlatformIdentity,
    mode: CatalogMode,
    compiled: &CompiledFormatSet,
    contributions: &[AdapterContribution],
) -> Result<ValidatedDefaultWorkerCatalog, CatalogError> {
    validate_feature_topology(mode, compiled)?;
    if contributions.is_empty() {
        return Err(CatalogError::new(
            if matches!(mode, CatalogMode::Production) {
                CatalogErrorCode::IncompleteProductionClosure
            } else {
                CatalogErrorCode::EmptyCatalog
            },
            "adapter-catalog",
        ));
    }

    let function_count = contributions
        .iter()
        .map(|contribution| contribution.functions.len())
        .sum::<usize>();
    let operation_count = contributions
        .iter()
        .map(|contribution| contribution.operations.len())
        .sum::<usize>();
    if contributions.len() > MAX_ADAPTERS
        || function_count > prisena_format_plugin_contract::MAX_FUNCTIONS
        || operation_count > prisena_format_plugin_contract::MAX_OPERATION_DECLARATIONS
    {
        return Err(CatalogError::new(
            CatalogErrorCode::CatalogLimitExceeded,
            "adapter-catalog",
        ));
    }

    let mut adapters = BTreeSet::new();
    let mut formats = BTreeMap::<String, &AdapterContribution>::new();
    let mut inspection_owners = BTreeMap::new();
    let mut functions =
        BTreeMap::<String, (&AdapterContribution, &AdapterFunctionDeclaration)>::new();
    let mut profiles =
        BTreeMap::<String, (&AdapterContribution, &PrivateProfileDeclaration)>::new();
    let mut operations =
        BTreeMap::<String, (&AdapterContribution, &AdapterOperationDeclaration)>::new();

    for contribution in contributions {
        if contribution.inspection_target_kinds.is_empty()
            || contribution.functions.is_empty()
            || contribution.profiles.is_empty()
            || contribution.operations.is_empty()
        {
            return Err(CatalogError::new(
                CatalogErrorCode::EmptyAdapter,
                &contribution.adapter_id,
            ));
        }
        if !valid_id(&contribution.adapter_id) || !valid_id(&contribution.format_id) {
            return Err(CatalogError::new(
                CatalogErrorCode::InvalidIdentifier,
                &contribution.adapter_id,
            ));
        }
        if !adapters.insert(contribution.adapter_id.clone()) {
            return Err(CatalogError::new(
                CatalogErrorCode::DuplicateAdapter,
                &contribution.adapter_id,
            ));
        }
        if formats
            .insert(contribution.format_id.clone(), contribution)
            .is_some()
        {
            return Err(CatalogError::new(
                CatalogErrorCode::DuplicateFormatOwner,
                &contribution.format_id,
            ));
        }
        let target_kinds = contribution
            .inspection_target_kinds
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if target_kinds.len() != contribution.inspection_target_kinds.len() {
            return Err(CatalogError::new(
                CatalogErrorCode::DuplicateInspectionOwner,
                &contribution.adapter_id,
            ));
        }
        for target in target_kinds {
            if inspection_owners
                .insert(target, contribution.adapter_id.clone())
                .is_some()
            {
                return Err(CatalogError::new(
                    CatalogErrorCode::DuplicateInspectionOwner,
                    target_id(target),
                ));
            }
        }
        for profile in &contribution.profiles {
            if !valid_id(&profile.profile_id) || !valid_sha256_hex(&profile.sha256.0) {
                return Err(CatalogError::new(
                    if valid_id(&profile.profile_id) {
                        CatalogErrorCode::InvalidDigest
                    } else {
                        CatalogErrorCode::InvalidIdentifier
                    },
                    &profile.profile_id,
                ));
            }
            if profiles
                .insert(profile.profile_id.clone(), (contribution, profile))
                .is_some()
            {
                return Err(CatalogError::new(
                    CatalogErrorCode::DuplicateProfile,
                    &profile.profile_id,
                ));
            }
        }
        for function in &contribution.functions {
            if !valid_id(&function.function_id) || !valid_id(&function.frontend_profile_id) {
                return Err(CatalogError::new(
                    CatalogErrorCode::InvalidIdentifier,
                    &function.function_id,
                ));
            }
            if functions
                .insert(function.function_id.clone(), (contribution, function))
                .is_some()
            {
                return Err(CatalogError::new(
                    CatalogErrorCode::DuplicateFunction,
                    &function.function_id,
                ));
            }
        }
        for operation in &contribution.operations {
            if operations
                .insert(
                    operation.operation.operation_key.clone(),
                    (contribution, operation),
                )
                .is_some()
            {
                return Err(CatalogError::new(
                    CatalogErrorCode::DuplicateOperation,
                    &operation.operation.operation_key,
                ));
            }
        }
    }

    validate_functions(&functions, &profiles)?;
    validate_operations(&operations, &functions, &profiles)?;
    validate_callable_functions(&functions, &operations)?;
    validate_prerequisites(
        functions
            .iter()
            .map(|(id, (_, function))| (id.as_str(), function.requires.as_slice())),
    )?;
    validate_prerequisites(
        operations
            .iter()
            .map(|(id, (_, operation))| (id.as_str(), operation.requires.as_slice())),
    )?;

    match mode {
        #[cfg(any(
            feature = "format-parquet",
            feature = "format-csv",
            feature = "format-avro",
            feature = "format-orc",
            feature = "format-paimon",
            feature = "format-iceberg",
            feature = "format-delta",
            feature = "format-hudi"
        ))]
        CatalogMode::AdapterTest => validate_adapter_test_closure(
            compiled,
            &formats,
            &inspection_owners,
            &functions,
            &operations,
        )?,
        CatalogMode::Production => validate_production_closure(
            compiled,
            &formats,
            &inspection_owners,
            &functions,
            &operations,
        )?,
        #[cfg(feature = "lifecycle-test-adapter")]
        CatalogMode::LifecycleTest => {}
    }

    let operation_catalog = OperationCatalogV1 {
        schema_version: OPERATION_CATALOG_SCHEMA_V1.into(),
        operation_contract: managed_operation_contract_identity_v1(platform),
        inspection_target_kinds: inspection_owners.keys().copied().collect(),
        operations: operations
            .values()
            .map(|(_, operation)| operation.operation.clone())
            .collect(),
    };
    validate_operation_catalog_v1(
        &operation_catalog,
        &operation_catalog.operation_contract,
        &managed_operation_protocol_policy_v1(),
    )
    .map_err(|error| CatalogError::new(CatalogErrorCode::InvalidOperationCatalog, error.subject))?;

    let build_groups = operations
        .values()
        .map(|(contribution, operation)| CoarseBuildGroup {
            format_id: contribution.format_id.clone(),
            kind: operation_build_group(operation.operation.class),
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();

    let adapter_ids = adapters.into_iter().collect::<Vec<_>>();
    let private_catalog_sha256 = digest_json(&canonical_contributions(contributions))?;
    let mut compiled_private_roles = adapter_ids.clone();
    compiled_private_roles.push(format!("private-catalog.{}", private_catalog_sha256.0));
    // Every private role the public catalog attributes to a provided Function
    // is compiled with its adapter. The host admits a package only when each
    // selected Function's private closure is declared compiled, so the
    // declaration names that closure explicitly instead of only the adapters.
    let public_catalog = managed_function_catalog_v1();
    for function in &public_catalog.functions {
        if functions.contains_key(&function.function_id) {
            compiled_private_roles.extend(function.uses.iter().cloned());
        }
    }
    compiled_private_roles.sort();
    compiled_private_roles.dedup();
    let mut format_ids = formats.keys().cloned().collect::<Vec<_>>();
    format_ids.sort();
    let mut function_ids = functions.keys().cloned().collect::<Vec<_>>();
    function_ids.sort();
    Ok(ValidatedDefaultWorkerCatalog {
        operation_catalog,
        build_groups,
        compiled_private_roles,
        format_ids,
        function_ids,
    })
}

fn validate_feature_topology(
    mode: CatalogMode,
    compiled: &CompiledFormatSet,
) -> Result<(), CatalogError> {
    match mode {
        #[cfg(feature = "lifecycle-test-adapter")]
        CatalogMode::LifecycleTest
            if compiled.has_lifecycle_test_adapter()
                && compiled.formats.is_empty()
                && !compiled.query
                && compiled.generators.is_empty() =>
        {
            Ok(())
        }
        #[cfg(any(
            feature = "format-parquet",
            feature = "format-csv",
            feature = "format-avro",
            feature = "format-orc",
            feature = "format-paimon",
            feature = "format-iceberg",
            feature = "format-delta",
            feature = "format-hudi"
        ))]
        CatalogMode::AdapterTest
            if !compiled.has_lifecycle_test_adapter()
                && !compiled.all_formats_feature
                && !compiled.formats.is_empty()
                && compiled.generators.is_subset(&compiled.formats) =>
        {
            Ok(())
        }
        CatalogMode::Production if compiled.is_valid_production_set() => Ok(()),
        _ => Err(CatalogError::new(
            CatalogErrorCode::InvalidFeatureTopology,
            "compiled-features",
        )),
    }
}

fn validate_functions(
    functions: &BTreeMap<String, (&AdapterContribution, &AdapterFunctionDeclaration)>,
    profiles: &BTreeMap<String, (&AdapterContribution, &PrivateProfileDeclaration)>,
) -> Result<(), CatalogError> {
    for (function_id, (contribution, function)) in functions {
        if !function_id.starts_with(&format!("{}.", contribution.format_id)) {
            return Err(CatalogError::new(
                CatalogErrorCode::UnknownFunction,
                function_id,
            ));
        }
        if function.requires.iter().any(|required| {
            functions
                .get(required)
                .is_none_or(|(owner, _)| owner.adapter_id != contribution.adapter_id)
        }) {
            return Err(CatalogError::new(
                CatalogErrorCode::UnknownPrerequisite,
                function_id,
            ));
        }
        require_profile(
            profiles,
            &contribution.adapter_id,
            &function.frontend_profile_id,
            PrivateProfileKind::Frontend,
        )?;
    }
    Ok(())
}

fn validate_operations(
    operations: &BTreeMap<String, (&AdapterContribution, &AdapterOperationDeclaration)>,
    functions: &BTreeMap<String, (&AdapterContribution, &AdapterFunctionDeclaration)>,
    profiles: &BTreeMap<String, (&AdapterContribution, &PrivateProfileDeclaration)>,
) -> Result<(), CatalogError> {
    for (operation_key, (contribution, operation)) in operations {
        if !valid_id(operation_key) {
            return Err(CatalogError::new(
                CatalogErrorCode::InvalidIdentifier,
                operation_key,
            ));
        }
        if functions
            .get(&operation.operation.function_id)
            .is_none_or(|(owner, _)| owner.adapter_id != contribution.adapter_id)
        {
            return Err(CatalogError::new(
                CatalogErrorCode::UnknownFunction,
                &operation.operation.function_id,
            ));
        }
        if operation.requires.iter().any(|required| {
            operations
                .get(required)
                .is_none_or(|(owner, _)| owner.adapter_id != contribution.adapter_id)
        }) {
            return Err(CatalogError::new(
                CatalogErrorCode::UnknownPrerequisite,
                operation_key,
            ));
        }
        let accepted_targets = operation
            .accepted_target_kinds
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        let owned_targets = contribution
            .inspection_target_kinds
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if accepted_targets.is_empty()
            || accepted_targets.len() != operation.accepted_target_kinds.len()
            || !accepted_targets.is_subset(&owned_targets)
            || operation
                .operation
                .opened_target_kind
                .is_some_and(|target| !accepted_targets.contains(&target))
            || operation.operation.query.as_ref().is_some_and(|query| {
                query
                    .accepted_target_kinds
                    .iter()
                    .copied()
                    .collect::<BTreeSet<_>>()
                    != accepted_targets
            })
        {
            return Err(CatalogError::new(
                CatalogErrorCode::TargetKindMismatch,
                operation_key,
            ));
        }
        let request = require_profile(
            profiles,
            &contribution.adapter_id,
            &operation.profiles.request_profile_id,
            PrivateProfileKind::RequestSchema,
        )?;
        let result = require_profile(
            profiles,
            &contribution.adapter_id,
            &operation.profiles.result_profile_id,
            PrivateProfileKind::ResultSchema,
        )?;
        if request.sha256 != operation.operation.request_schema_sha256
            || result.sha256 != operation.operation.response_schema_sha256
        {
            return Err(CatalogError::new(
                CatalogErrorCode::ProfileDigestMismatch,
                operation_key,
            ));
        }
        let query = operation.operation.query.as_ref();
        match (query, &operation.profiles.settings_profile_id) {
            (Some(query), Some(settings)) => {
                let profile = require_profile(
                    profiles,
                    &contribution.adapter_id,
                    settings,
                    PrivateProfileKind::SettingsSchema,
                )?;
                if profile.profile_id != query.settings_schema.profile_id
                    || profile.sha256 != query.settings_schema.sha256
                {
                    return Err(CatalogError::new(
                        CatalogErrorCode::ProfileDigestMismatch,
                        operation_key,
                    ));
                }
            }
            (None, None) => {}
            _ => {
                return Err(CatalogError::new(
                    CatalogErrorCode::UnknownProfile,
                    operation_key,
                ));
            }
        }
        if operation
            .profiles
            .evidence_profile_ids
            .iter()
            .collect::<BTreeSet<_>>()
            .len()
            != operation.profiles.evidence_profile_ids.len()
        {
            return Err(CatalogError::new(
                CatalogErrorCode::DuplicateProfile,
                operation_key,
            ));
        }
        match query {
            Some(query) => {
                let declared_evidence = query
                    .evidence
                    .iter()
                    .map(|item| (item.profile.profile_id.as_str(), &item.profile))
                    .collect::<BTreeMap<_, _>>();
                if declared_evidence.len() != operation.profiles.evidence_profile_ids.len() {
                    return Err(CatalogError::new(
                        CatalogErrorCode::UnknownProfile,
                        operation_key,
                    ));
                }
                for evidence in &operation.profiles.evidence_profile_ids {
                    let profile = require_profile(
                        profiles,
                        &contribution.adapter_id,
                        evidence,
                        PrivateProfileKind::Evidence,
                    )?;
                    let Some(expected) = declared_evidence.get(evidence.as_str()) else {
                        return Err(CatalogError::new(
                            CatalogErrorCode::UnknownProfile,
                            operation_key,
                        ));
                    };
                    if profile.sha256 != expected.sha256 {
                        return Err(CatalogError::new(
                            CatalogErrorCode::ProfileDigestMismatch,
                            operation_key,
                        ));
                    }
                }
                let editor = operation
                    .profiles
                    .editor_profile_id
                    .as_ref()
                    .ok_or_else(|| {
                        CatalogError::new(CatalogErrorCode::UnknownProfile, operation_key)
                    })?;
                let profile = require_profile(
                    profiles,
                    &contribution.adapter_id,
                    editor,
                    PrivateProfileKind::Editor,
                )?;
                if profile.profile_id != query.editor_profile.profile_id
                    || profile.sha256 != query.editor_profile.sha256
                {
                    return Err(CatalogError::new(
                        CatalogErrorCode::ProfileDigestMismatch,
                        operation_key,
                    ));
                }
            }
            None if !operation.profiles.evidence_profile_ids.is_empty()
                || operation.profiles.editor_profile_id.is_some() =>
            {
                return Err(CatalogError::new(
                    CatalogErrorCode::UnknownProfile,
                    operation_key,
                ));
            }
            None => {}
        }
    }
    Ok(())
}

fn validate_callable_functions(
    functions: &BTreeMap<String, (&AdapterContribution, &AdapterFunctionDeclaration)>,
    operations: &BTreeMap<String, (&AdapterContribution, &AdapterOperationDeclaration)>,
) -> Result<(), CatalogError> {
    let callable = operations
        .values()
        .map(|(_, operation)| operation.operation.function_id.as_str())
        .collect::<BTreeSet<_>>();
    if let Some(function_id) = functions
        .keys()
        .find(|function_id| !callable.contains(function_id.as_str()))
    {
        Err(CatalogError::new(
            CatalogErrorCode::UncallableFunction,
            function_id,
        ))
    } else {
        Ok(())
    }
}

fn require_profile<'a>(
    profiles: &'a BTreeMap<String, (&AdapterContribution, &PrivateProfileDeclaration)>,
    adapter_id: &str,
    profile_id: &str,
    expected: PrivateProfileKind,
) -> Result<&'a PrivateProfileDeclaration, CatalogError> {
    let (owner, profile) = profiles
        .get(profile_id)
        .copied()
        .ok_or_else(|| CatalogError::new(CatalogErrorCode::UnknownProfile, profile_id))?;
    if owner.adapter_id != adapter_id {
        return Err(CatalogError::new(
            CatalogErrorCode::UnknownProfile,
            profile_id,
        ));
    }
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

fn validate_production_closure(
    compiled: &CompiledFormatSet,
    formats: &BTreeMap<String, &AdapterContribution>,
    inspection_owners: &BTreeMap<InspectionTargetKind, String>,
    functions: &BTreeMap<String, (&AdapterContribution, &AdapterFunctionDeclaration)>,
    operations: &BTreeMap<String, (&AdapterContribution, &AdapterOperationDeclaration)>,
) -> Result<(), CatalogError> {
    if !compiled.is_valid_production_set() || formats.len() != compiled.formats.len() {
        return Err(CatalogError::new(
            CatalogErrorCode::IncompleteProductionClosure,
            "selected-formats",
        ));
    }
    let public_catalog = managed_function_catalog_v1();
    let public_formats = public_catalog
        .formats
        .iter()
        .map(|format| format.format_id.as_str())
        .collect::<BTreeSet<_>>();
    if public_formats != FormatId::ALL.map(FormatId::as_str).into_iter().collect() {
        return Err(CatalogError::new(
            CatalogErrorCode::IncompleteProductionClosure,
            "public-function-catalog",
        ));
    }
    for format in compiled.formats() {
        let Some(contribution) = formats.get(format.as_str()) else {
            return Err(CatalogError::new(
                CatalogErrorCode::IncompleteProductionClosure,
                format.as_str(),
            ));
        };
        if !compiled.contains(format)
            || !contribution.production_ready
            || inspection_owners.get(&format.target_kind()) != Some(&contribution.adapter_id)
        {
            return Err(CatalogError::new(
                CatalogErrorCode::IncompleteProductionClosure,
                format.as_str(),
            ));
        }
        let expected_functions = public_catalog
            .functions
            .iter()
            .filter(|function| {
                function.owner_format_id == format.as_str()
                    && compiled.expected_function(&function.function_id)
            })
            .map(|function| function.function_id.as_str())
            .collect::<BTreeSet<_>>();
        let declared_functions = contribution
            .functions
            .iter()
            .map(|function| function.function_id.as_str())
            .collect::<BTreeSet<_>>();
        if expected_functions.is_empty() || declared_functions != expected_functions {
            return Err(CatalogError::new(
                CatalogErrorCode::IncompleteProductionClosure,
                format.as_str(),
            ));
        }
        let public_format = public_catalog
            .formats
            .iter()
            .find(|entry| entry.format_id == format.as_str())
            .expect("the complete public format set was checked above");
        for public_function in public_catalog.functions.iter().filter(|function| {
            function.owner_format_id == format.as_str()
                && compiled.expected_function(&function.function_id)
        }) {
            let Some((owner, declared)) = functions.get(&public_function.function_id) else {
                return Err(CatalogError::new(
                    CatalogErrorCode::IncompleteProductionClosure,
                    &public_function.function_id,
                ));
            };
            let matching_operations = operations
                .values()
                .filter(|(operation_owner, operation)| {
                    operation_owner.adapter_id == owner.adapter_id
                        && operation.operation.function_id == public_function.function_id
                })
                .map(|(_, operation)| *operation)
                .collect::<Vec<_>>();
            if !managed_function_semantics_match(
                public_function,
                &public_format.frontend_contract_sha256,
                declared,
                contribution,
                &matching_operations,
            ) {
                return Err(CatalogError::new(
                    CatalogErrorCode::IncompleteProductionClosure,
                    &public_function.function_id,
                ));
            }
        }
        // Every selected format owns Inspection; Query is an independent
        // public capability. Internal providers needed by Open remain private.
        let mut required = vec!["recognize", "open"];
        if compiled.expected_function(&format!("{}.query", format.as_str())) {
            required.push("query");
        }
        if compiled.expected_function(&format!("{}.generate", format.as_str())) {
            required.push("generate");
        }
        for suffix in required {
            let function_id = format!("{}.{suffix}", format.as_str());
            if !functions.contains_key(&function_id)
                || !operations
                    .values()
                    .any(|(_, operation)| operation.operation.function_id == function_id)
            {
                return Err(CatalogError::new(
                    CatalogErrorCode::IncompleteProductionClosure,
                    function_id,
                ));
            }
        }
    }
    Ok(())
}

#[cfg(any(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro",
    feature = "format-orc",
    feature = "format-paimon",
    feature = "format-iceberg",
    feature = "format-delta",
    feature = "format-hudi"
))]
fn validate_adapter_test_closure(
    compiled: &CompiledFormatSet,
    formats: &BTreeMap<String, &AdapterContribution>,
    inspection_owners: &BTreeMap<InspectionTargetKind, String>,
    functions: &BTreeMap<String, (&AdapterContribution, &AdapterFunctionDeclaration)>,
    operations: &BTreeMap<String, (&AdapterContribution, &AdapterOperationDeclaration)>,
) -> Result<(), CatalogError> {
    if formats.len() != compiled.formats().len() {
        return Err(CatalogError::new(
            CatalogErrorCode::IncompleteProductionClosure,
            "adapter-test",
        ));
    }
    let public_catalog = managed_function_catalog_v1();
    for format in compiled.formats() {
        let Some(contribution) = formats.get(format.as_str()) else {
            return Err(CatalogError::new(
                CatalogErrorCode::IncompleteProductionClosure,
                format.as_str(),
            ));
        };
        if !contribution.production_ready
            || inspection_owners.get(&format.target_kind()) != Some(&contribution.adapter_id)
        {
            return Err(CatalogError::new(
                CatalogErrorCode::IncompleteProductionClosure,
                format.as_str(),
            ));
        }
        let expected_functions = public_catalog
            .functions
            .iter()
            .filter(|function| {
                function.owner_format_id == format.as_str()
                    && compiled.expected_function(&function.function_id)
            })
            .collect::<Vec<_>>();
        let expected_ids = expected_functions
            .iter()
            .map(|function| function.function_id.as_str())
            .collect::<BTreeSet<_>>();
        let declared_ids = contribution
            .functions
            .iter()
            .map(|function| function.function_id.as_str())
            .collect::<BTreeSet<_>>();
        let Some(public_format) = public_catalog
            .formats
            .iter()
            .find(|entry| entry.format_id == format.as_str())
        else {
            return Err(CatalogError::new(
                CatalogErrorCode::IncompleteProductionClosure,
                format.as_str(),
            ));
        };
        if expected_ids.is_empty() || expected_ids != declared_ids {
            return Err(CatalogError::new(
                CatalogErrorCode::IncompleteProductionClosure,
                format.as_str(),
            ));
        }
        for public_function in expected_functions {
            let Some((owner, declared)) = functions.get(&public_function.function_id) else {
                return Err(CatalogError::new(
                    CatalogErrorCode::IncompleteProductionClosure,
                    &public_function.function_id,
                ));
            };
            let matching_operations = operations
                .values()
                .filter(|(operation_owner, operation)| {
                    operation_owner.adapter_id == owner.adapter_id
                        && operation.operation.function_id == public_function.function_id
                })
                .map(|(_, operation)| *operation)
                .collect::<Vec<_>>();
            if !managed_function_semantics_match(
                public_function,
                &public_format.frontend_contract_sha256,
                declared,
                contribution,
                &matching_operations,
            ) {
                return Err(CatalogError::new(
                    CatalogErrorCode::IncompleteProductionClosure,
                    &public_function.function_id,
                ));
            }
        }
    }
    Ok(())
}

fn managed_function_semantics_match(
    public_function: &FunctionCatalogEntryV1,
    public_frontend_sha256: &Sha256Digest,
    declared: &AdapterFunctionDeclaration,
    contribution: &AdapterContribution,
    matching_operations: &[&AdapterOperationDeclaration],
) -> bool {
    let declared_requires = declared
        .requires
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let public_requires = public_function
        .requires
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    declared_requires == public_requires
        && !matching_operations.is_empty()
        && matching_operations.iter().all(|operation| {
            operation_build_group(operation.operation.class) == public_function.build_group
        })
        && contribution.profiles.iter().any(|profile| {
            profile.profile_id == declared.frontend_profile_id
                && profile.kind == PrivateProfileKind::Frontend
                && &profile.sha256 == public_frontend_sha256
        })
}

fn operation_build_group(class: OperationClassV1) -> CoarseBuildGroupKind {
    match class {
        OperationClassV1::EngineExecution => CoarseBuildGroupKind::Query,
        OperationClassV1::Generation => CoarseBuildGroupKind::Generate,
        OperationClassV1::Open
        | OperationClassV1::RetainedProjection
        | OperationClassV1::LiveRead
        | OperationClassV1::Control => CoarseBuildGroupKind::Inspect,
    }
}

fn digest_json(value: &impl Serialize) -> Result<Sha256Digest, CatalogError> {
    let bytes = serde_json::to_vec(value)
        .map_err(|_| CatalogError::new(CatalogErrorCode::InvalidDigest, "private-catalog"))?;
    Ok(Sha256Digest(format!("{:x}", Sha256::digest(bytes))))
}

fn canonical_contributions(contributions: &[AdapterContribution]) -> Vec<AdapterContribution> {
    let mut contributions = contributions.to_vec();
    for contribution in &mut contributions {
        contribution.inspection_target_kinds.sort();
        contribution
            .functions
            .sort_by(|left, right| left.function_id.cmp(&right.function_id));
        for function in &mut contribution.functions {
            function.requires.sort();
        }
        contribution
            .profiles
            .sort_by(|left, right| left.profile_id.cmp(&right.profile_id));
        contribution.operations.sort_by(|left, right| {
            left.operation
                .operation_key
                .cmp(&right.operation.operation_key)
        });
        for operation in &mut contribution.operations {
            operation.requires.sort();
            operation.accepted_target_kinds.sort();
            operation.operation.required_authority.sort();
            operation.profiles.evidence_profile_ids.sort();
        }
    }
    contributions.sort_by(|left, right| left.adapter_id.cmp(&right.adapter_id));
    contributions
}

fn valid_id(value: &str) -> bool {
    valid_wire_id(value, 160)
}

fn target_id(target: InspectionTargetKind) -> &'static str {
    match target {
        InspectionTargetKind::ParquetFile => "parquet-file",
        InspectionTargetKind::OrcFile => "orc-file",
        InspectionTargetKind::AvroFile => "avro-file",
        InspectionTargetKind::CsvFile => "csv-file",
        InspectionTargetKind::PaimonTable => "paimon-table",
        InspectionTargetKind::IcebergTable => "iceberg-table",
        InspectionTargetKind::DeltaTable => "delta-table",
        InspectionTargetKind::HudiTable => "hudi-table",
    }
}

#[cfg(test)]
mod selected_feature_tests {
    use super::*;

    fn selection(formats: &[FormatId], generators: &[FormatId]) -> CompiledFormatSet {
        CompiledFormatSet {
            formats: formats.iter().copied().collect(),
            query: false,
            generators: generators.iter().copied().collect(),
            all_formats_feature: false,
            lifecycle_test_adapter: false,
            plugin_functions: BTreeMap::new(),
        }
    }

    #[test]
    fn production_requires_inspection_and_rejects_unowned_or_unsupported_writers() {
        let valid = selection(&[FormatId::Paimon], &[]);
        assert!(validate_feature_topology(CatalogMode::Production, &valid).is_ok());

        for invalid in [
            selection(&[], &[]),
            selection(&[FormatId::Parquet], &[FormatId::Delta]),
            selection(&[FormatId::Hudi], &[FormatId::Hudi]),
        ] {
            assert_eq!(
                validate_feature_topology(CatalogMode::Production, &invalid)
                    .unwrap_err()
                    .code,
                CatalogErrorCode::InvalidFeatureTopology
            );
        }
    }

    #[test]
    #[cfg(feature = "format-parquet")]
    fn source_functions_bound_the_compiled_adapter_even_with_optional_engine_features() {
        let mut selected = selection(&[FormatId::Parquet], &[FormatId::Parquet]);
        selected.query = true;
        selected.select_plugin_functions(FormatId::Parquet, &["parquet.recognize", "parquet.open"]);
        assert!(selected.expected_function("parquet.open"));
        assert!(selected.expected_function("parquet.recognize"));
        for function in [
            "parquet.schema",
            "parquet.preview",
            "parquet.query",
            "parquet.generate",
        ] {
            assert!(!selected.expected_function(function), "{function}");
        }
        let assembly = crate::adapter::assemble_worker(
            &crate::native_platform(),
            CatalogMode::Production,
            &selected,
            vec![
                crate::plugin_factories::create(
                    "parquet",
                    std::sync::Arc::new(crate::session_admission::SessionAdmission::default()),
                )
                .unwrap(),
            ],
        )
        .unwrap();
        assert_eq!(
            assembly.catalog().function_ids(),
            ["parquet.open", "parquet.recognize"]
        );
    }

    #[test]
    fn query_and_writer_are_independent_public_capabilities() {
        let mut selected = selection(&[FormatId::Parquet, FormatId::Delta], &[FormatId::Delta]);
        assert!(selected.expected_function("parquet.open"));
        assert!(!selected.expected_function("parquet.generate"));
        assert!(selected.expected_function("delta.generate"));
        assert!(!selected.expected_function("delta.query"));
        selected.query = true;
        assert!(selected.expected_function("delta.query"));
        assert!(validate_feature_topology(CatalogMode::Production, &selected).is_ok());
    }
}

#[cfg(all(test, feature = "lifecycle-test-adapter"))]
mod tests {
    use super::*;
    use crate::adapter::DefaultFormatAdapter;
    use crate::test_adapter::LifecycleTestAdapter;

    fn platform() -> PlatformIdentity {
        PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        }
    }

    fn lifecycle_features() -> CompiledFormatSet {
        CompiledFormatSet {
            formats: BTreeSet::new(),
            query: false,
            generators: BTreeSet::new(),
            all_formats_feature: false,
            lifecycle_test_adapter: true,
            plugin_functions: BTreeMap::new(),
        }
    }

    fn production_features() -> CompiledFormatSet {
        CompiledFormatSet {
            formats: FormatId::ALL.into_iter().collect(),
            query: true,
            generators: [
                FormatId::Parquet,
                FormatId::Avro,
                FormatId::Csv,
                FormatId::Paimon,
                FormatId::Iceberg,
                FormatId::Delta,
            ]
            .into_iter()
            .collect(),
            all_formats_feature: true,
            lifecycle_test_adapter: false,
            plugin_functions: BTreeMap::new(),
        }
    }

    fn contribution() -> AdapterContribution {
        LifecycleTestAdapter::default().contribution(&platform())
    }

    fn error_for(contributions: &[AdapterContribution]) -> CatalogErrorCode {
        validate_adapter_catalog(
            &platform(),
            CatalogMode::LifecycleTest,
            &lifecycle_features(),
            contributions,
        )
        .unwrap_err()
        .code
    }

    #[test]
    fn lifecycle_catalog_is_validated_and_canonically_ordered() {
        let catalog = validate_adapter_catalog(
            &platform(),
            CatalogMode::LifecycleTest,
            &lifecycle_features(),
            &[contribution()],
        )
        .unwrap();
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
        assert_eq!(catalog.format_ids(), ["parquet"]);
        assert_eq!(
            catalog.function_ids(),
            ["parquet.generate", "parquet.query", "parquet.recognize"]
        );
    }

    #[test]
    fn duplicate_inspection_owner_is_rejected_before_routing() {
        let first = contribution();
        let mut second = first.clone();
        second.adapter_id = "adapter.orc.lifecycle-test.v1".into();
        second.format_id = "orc".into();
        assert_eq!(
            error_for(&[first, second]),
            CatalogErrorCode::DuplicateInspectionOwner
        );
    }

    #[test]
    fn adapter_without_a_callable_operation_is_rejected() {
        let mut empty = contribution();
        empty.operations.clear();
        assert_eq!(error_for(&[empty]), CatalogErrorCode::EmptyAdapter);
    }

    #[test]
    fn every_advertised_function_requires_a_callable_operation() {
        let mut uncallable = contribution();
        uncallable.functions.push(AdapterFunctionDeclaration {
            function_id: "parquet.open".into(),
            requires: vec!["parquet.recognize".into()],
            frontend_profile_id: "frontend.parquet.lifecycle.v1".into(),
        });
        assert_eq!(
            error_for(&[uncallable]),
            CatalogErrorCode::UncallableFunction
        );
    }

    #[test]
    fn private_profile_identity_changes_the_compiled_startup_role() {
        let original = contribution();
        let mut changed = original.clone();
        changed
            .profiles
            .iter_mut()
            .find(|profile| profile.kind == PrivateProfileKind::Frontend)
            .unwrap()
            .sha256 = Sha256Digest("f".repeat(64));
        let original = validate_adapter_catalog(
            &platform(),
            CatalogMode::LifecycleTest,
            &lifecycle_features(),
            &[original],
        )
        .unwrap();
        let changed = validate_adapter_catalog(
            &platform(),
            CatalogMode::LifecycleTest,
            &lifecycle_features(),
            &[changed],
        )
        .unwrap();
        assert_ne!(
            original.compiled_private_roles(),
            changed.compiled_private_roles()
        );
    }

    #[test]
    fn managed_function_semantics_bind_prerequisites_class_and_frontend_digest() {
        let public_catalog = managed_function_catalog_v1();
        let public_format = public_catalog
            .formats
            .iter()
            .find(|format| format.format_id == "parquet")
            .unwrap();
        let public_function = public_catalog
            .functions
            .iter()
            .find(|function| function.function_id == "parquet.recognize")
            .unwrap();
        let mut contribution = contribution();
        contribution
            .profiles
            .iter_mut()
            .find(|profile| profile.kind == PrivateProfileKind::Frontend)
            .unwrap()
            .sha256 = public_format.frontend_contract_sha256.clone();
        let inspect_operations = contribution
            .operations
            .iter()
            .filter(|operation| {
                operation_build_group(operation.operation.class) == CoarseBuildGroupKind::Inspect
            })
            .collect::<Vec<_>>();
        assert!(managed_function_semantics_match(
            public_function,
            &public_format.frontend_contract_sha256,
            &contribution.functions[0],
            &contribution,
            &inspect_operations,
        ));

        let every_operation = contribution.operations.iter().collect::<Vec<_>>();
        assert!(!managed_function_semantics_match(
            public_function,
            &public_format.frontend_contract_sha256,
            &contribution.functions[0],
            &contribution,
            &every_operation,
        ));
        contribution.functions[0].requires = vec!["parquet.open".into()];
        assert!(!managed_function_semantics_match(
            public_function,
            &public_format.frontend_contract_sha256,
            &contribution.functions[0],
            &contribution,
            &inspect_operations,
        ));
    }

    #[test]
    fn unknown_and_cyclic_prerequisites_are_rejected() {
        let mut unknown = contribution();
        unknown.functions[0].requires = vec!["parquet.missing".into()];
        assert_eq!(error_for(&[unknown]), CatalogErrorCode::UnknownPrerequisite);

        let mut cyclic = contribution();
        cyclic
            .functions
            .iter_mut()
            .find(|function| function.function_id == "parquet.recognize")
            .unwrap()
            .requires = vec!["parquet.recognize".into()];
        assert_eq!(error_for(&[cyclic]), CatalogErrorCode::PrerequisiteCycle);
    }

    #[test]
    fn private_profile_kind_and_digest_must_match_the_operation() {
        let mut wrong_kind = contribution();
        let request_profile = wrong_kind.operations[0].profiles.request_profile_id.clone();
        wrong_kind
            .profiles
            .iter_mut()
            .find(|profile| profile.profile_id == request_profile)
            .unwrap()
            .kind = PrivateProfileKind::Evidence;
        assert_eq!(
            error_for(&[wrong_kind]),
            CatalogErrorCode::ProfileKindMismatch
        );

        let mut wrong_digest = contribution();
        wrong_digest.operations[0].operation.request_schema_sha256 = Sha256Digest("b".repeat(64));
        assert_eq!(
            error_for(&[wrong_digest]),
            CatalogErrorCode::ProfileDigestMismatch
        );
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
            error_for(&[wrong_settings]),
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
            .accepted_target_kinds = vec![InspectionTargetKindV1::PaimonTable];
        assert_eq!(
            error_for(&[wrong_targets]),
            CatalogErrorCode::TargetKindMismatch
        );
    }

    #[test]
    fn production_and_isolated_feature_topologies_fail_closed() {
        let production = validate_adapter_catalog(
            &platform(),
            CatalogMode::Production,
            &production_features(),
            &[],
        )
        .unwrap_err();
        assert_eq!(
            production.code,
            CatalogErrorCode::IncompleteProductionClosure
        );

        let invalid = CompiledFormatSet {
            formats: [FormatId::Parquet].into_iter().collect(),
            query: false,
            generators: BTreeSet::new(),
            all_formats_feature: false,
            lifecycle_test_adapter: false,
            plugin_functions: BTreeMap::new(),
        };
        let isolated = validate_adapter_catalog(
            &platform(),
            CatalogMode::LifecycleTest,
            &invalid,
            &[contribution()],
        )
        .unwrap_err();
        assert_eq!(isolated.code, CatalogErrorCode::InvalidFeatureTopology);
    }

    #[test]
    fn catalog_bounds_are_checked_before_duplicate_analysis() {
        let contributions = vec![contribution(); MAX_ADAPTERS + 1];
        assert_eq!(
            error_for(&contributions),
            CatalogErrorCode::CatalogLimitExceeded
        );
    }
}
