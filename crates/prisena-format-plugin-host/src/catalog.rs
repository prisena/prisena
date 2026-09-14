use std::collections::{BTreeMap, BTreeSet};

use prisena_format_plugin_contract::{
    CoarseBuildGroup, FUNCTION_CATALOG_SCHEMA_V1, FormatCatalogEntryV1, FunctionCatalogEntryV1,
    FunctionCatalogV1, Sha256Digest, SourceMode, function_catalog_sha256,
    managed_function_catalog_v1,
};

use crate::{
    MAX_FORMATS, MAX_FUNCTIONS, MAX_PRIVATE_ROLES_PER_PROVIDER, validation::valid_digest,
    validation::valid_id,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CatalogErrorCode {
    BoundsExceeded,
    SchemaMismatch,
    InvalidIdentifier,
    InvalidDigest,
    DuplicateFormat,
    DuplicateFunction,
    UnknownOwner,
    RecognitionOwnerMismatch,
    UnknownRequirement,
    RequirementCycle,
    InvalidEmbeddedRevision,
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

pub type HostFormatDefinition = FormatCatalogEntryV1;
pub type HostFunctionDefinition = FunctionCatalogEntryV1;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmbeddedFormatDefinition {
    pub format_id: String,
    pub frontend_contract_sha256: Sha256Digest,
    pub provided_functions: Vec<String>,
    pub source_modes: Vec<SourceMode>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmbeddedProviderDefinition {
    pub embedded_revision: String,
    pub build_groups: Vec<CoarseBuildGroup>,
    pub compiled_private_roles: Vec<String>,
    pub formats: Vec<EmbeddedFormatDefinition>,
}

#[derive(Clone, Debug)]
pub struct HostCatalog {
    catalog: FunctionCatalogV1,
    catalog_sha256: Sha256Digest,
    formats: BTreeMap<String, FormatCatalogEntryV1>,
    functions: BTreeMap<String, FunctionCatalogEntryV1>,
    embedded_providers: BTreeMap<String, EmbeddedProviderDefinition>,
}

impl HostCatalog {
    pub fn managed(
        embedded_providers: impl IntoIterator<Item = EmbeddedProviderDefinition>,
    ) -> Result<Self, CatalogError> {
        Self::new(managed_function_catalog_v1(), embedded_providers)
    }

    pub fn new(
        catalog: FunctionCatalogV1,
        embedded_providers: impl IntoIterator<Item = EmbeddedProviderDefinition>,
    ) -> Result<Self, CatalogError> {
        if catalog.schema_version != FUNCTION_CATALOG_SCHEMA_V1 {
            return Err(CatalogError::new(
                CatalogErrorCode::SchemaMismatch,
                catalog.schema_version,
            ));
        }
        if catalog.formats.is_empty()
            || catalog.formats.len() > MAX_FORMATS
            || catalog.functions.is_empty()
            || catalog.functions.len() > MAX_FUNCTIONS
        {
            return Err(CatalogError::new(
                CatalogErrorCode::BoundsExceeded,
                "function catalog",
            ));
        }

        let mut formats = BTreeMap::new();
        for format in &catalog.formats {
            if !valid_id(&format.format_id) || !valid_id(&format.recognition_function_id) {
                return Err(CatalogError::new(
                    CatalogErrorCode::InvalidIdentifier,
                    &format.format_id,
                ));
            }
            if !valid_digest(&format.frontend_contract_sha256) {
                return Err(CatalogError::new(
                    CatalogErrorCode::InvalidDigest,
                    &format.format_id,
                ));
            }
            if formats
                .insert(format.format_id.clone(), format.clone())
                .is_some()
            {
                return Err(CatalogError::new(
                    CatalogErrorCode::DuplicateFormat,
                    &format.format_id,
                ));
            }
        }

        let mut functions = BTreeMap::new();
        for function in &catalog.functions {
            if !valid_id(&function.function_id) || !valid_id(&function.owner_format_id) {
                return Err(CatalogError::new(
                    CatalogErrorCode::InvalidIdentifier,
                    &function.function_id,
                ));
            }
            if !formats.contains_key(&function.owner_format_id) {
                return Err(CatalogError::new(
                    CatalogErrorCode::UnknownOwner,
                    &function.function_id,
                ));
            }
            let uses = function.uses.iter().collect::<BTreeSet<_>>();
            let required_artifacts = function.required_artifacts.iter().collect::<BTreeSet<_>>();
            if uses.len() != function.uses.len()
                || function.uses.iter().any(|role| !valid_id(role))
                || required_artifacts.len() != function.required_artifacts.len()
                || function
                    .required_artifacts
                    .iter()
                    .any(|artifact| !valid_id(&artifact.artifact_id))
            {
                return Err(CatalogError::new(
                    CatalogErrorCode::InvalidIdentifier,
                    &function.function_id,
                ));
            }
            if functions
                .insert(function.function_id.clone(), function.clone())
                .is_some()
            {
                return Err(CatalogError::new(
                    CatalogErrorCode::DuplicateFunction,
                    &function.function_id,
                ));
            }
        }
        for format in formats.values() {
            let Some(recognition) = functions.get(&format.recognition_function_id) else {
                return Err(CatalogError::new(
                    CatalogErrorCode::RecognitionOwnerMismatch,
                    &format.format_id,
                ));
            };
            if recognition.owner_format_id != format.format_id {
                return Err(CatalogError::new(
                    CatalogErrorCode::RecognitionOwnerMismatch,
                    &format.format_id,
                ));
            }
        }
        for function in functions.values() {
            for requirement in &function.requires {
                if !functions.contains_key(requirement) {
                    return Err(CatalogError::new(
                        CatalogErrorCode::UnknownRequirement,
                        &function.function_id,
                    ));
                }
            }
        }
        validate_acyclic(&functions)?;

        let mut embedded = BTreeMap::new();
        for provider in embedded_providers {
            validate_embedded_provider(&provider, &formats, &functions)?;
            if embedded
                .insert(provider.embedded_revision.clone(), provider.clone())
                .is_some()
            {
                return Err(CatalogError::new(
                    CatalogErrorCode::InvalidEmbeddedRevision,
                    provider.embedded_revision,
                ));
            }
        }
        let catalog_sha256 = function_catalog_sha256(&catalog);
        Ok(Self {
            catalog,
            catalog_sha256,
            formats,
            functions,
            embedded_providers: embedded,
        })
    }

    pub fn declaration(&self) -> &FunctionCatalogV1 {
        &self.catalog
    }

    pub fn sha256(&self) -> &Sha256Digest {
        &self.catalog_sha256
    }

    pub fn formats(&self) -> impl ExactSizeIterator<Item = &HostFormatDefinition> {
        self.formats.values()
    }

    pub fn functions(&self) -> impl ExactSizeIterator<Item = &HostFunctionDefinition> {
        self.functions.values()
    }

    pub fn format(&self, id: &str) -> Option<&HostFormatDefinition> {
        self.formats.get(id)
    }

    pub fn function(&self, id: &str) -> Option<&HostFunctionDefinition> {
        self.functions.get(id)
    }

    pub fn embedded_provider(&self, revision: &str) -> Option<&EmbeddedProviderDefinition> {
        self.embedded_providers.get(revision)
    }
}

fn validate_embedded_provider(
    provider: &EmbeddedProviderDefinition,
    formats: &BTreeMap<String, FormatCatalogEntryV1>,
    functions: &BTreeMap<String, FunctionCatalogEntryV1>,
) -> Result<(), CatalogError> {
    if !valid_id(&provider.embedded_revision)
        || provider.formats.is_empty()
        || provider.build_groups.is_empty()
    {
        return Err(CatalogError::new(
            CatalogErrorCode::InvalidEmbeddedRevision,
            &provider.embedded_revision,
        ));
    }
    let build_groups = provider
        .build_groups
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    if build_groups.len() != provider.build_groups.len() {
        return Err(CatalogError::new(
            CatalogErrorCode::InvalidEmbeddedRevision,
            &provider.embedded_revision,
        ));
    }
    let private_roles = provider
        .compiled_private_roles
        .iter()
        .collect::<BTreeSet<_>>();
    if provider.compiled_private_roles.len() > MAX_PRIVATE_ROLES_PER_PROVIDER
        || private_roles.len() != provider.compiled_private_roles.len()
        || provider
            .compiled_private_roles
            .iter()
            .any(|role| !valid_id(role))
    {
        return Err(CatalogError::new(
            CatalogErrorCode::InvalidEmbeddedRevision,
            &provider.embedded_revision,
        ));
    }
    let mut format_ids = BTreeSet::new();
    let mut provided_functions = BTreeSet::new();
    for embedded_format in &provider.formats {
        let Some(format) = formats.get(&embedded_format.format_id) else {
            return Err(CatalogError::new(
                CatalogErrorCode::UnknownOwner,
                &embedded_format.format_id,
            ));
        };
        if !format_ids.insert(embedded_format.format_id.clone())
            || format.frontend_contract_sha256 != embedded_format.frontend_contract_sha256
        {
            return Err(CatalogError::new(
                CatalogErrorCode::InvalidEmbeddedRevision,
                &provider.embedded_revision,
            ));
        }
        let modes = embedded_format
            .source_modes
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if modes.len() != embedded_format.source_modes.len() {
            return Err(CatalogError::new(
                CatalogErrorCode::InvalidEmbeddedRevision,
                &provider.embedded_revision,
            ));
        }
        for function_id in &embedded_format.provided_functions {
            let Some(function) = functions.get(function_id) else {
                return Err(CatalogError::new(
                    CatalogErrorCode::UnknownRequirement,
                    function_id,
                ));
            };
            if function.owner_format_id != embedded_format.format_id
                || !provided_functions.insert(function_id.clone())
                || !build_groups.contains(&CoarseBuildGroup {
                    format_id: embedded_format.format_id.clone(),
                    kind: function.build_group,
                })
                || function
                    .uses
                    .iter()
                    .any(|role| !private_roles.contains(role))
            {
                return Err(CatalogError::new(
                    CatalogErrorCode::InvalidEmbeddedRevision,
                    &provider.embedded_revision,
                ));
            }
        }
    }
    if provider
        .build_groups
        .iter()
        .any(|group| !format_ids.contains(&group.format_id))
    {
        return Err(CatalogError::new(
            CatalogErrorCode::InvalidEmbeddedRevision,
            &provider.embedded_revision,
        ));
    }
    Ok(())
}

fn validate_acyclic(
    functions: &BTreeMap<String, FunctionCatalogEntryV1>,
) -> Result<(), CatalogError> {
    fn visit(
        id: &str,
        functions: &BTreeMap<String, FunctionCatalogEntryV1>,
        visiting: &mut BTreeSet<String>,
        visited: &mut BTreeSet<String>,
    ) -> Result<(), CatalogError> {
        if visited.contains(id) {
            return Ok(());
        }
        if !visiting.insert(id.to_owned()) {
            return Err(CatalogError::new(CatalogErrorCode::RequirementCycle, id));
        }
        for requirement in &functions[id].requires {
            visit(requirement, functions, visiting, visited)?;
        }
        visiting.remove(id);
        visited.insert(id.to_owned());
        Ok(())
    }

    let mut visiting = BTreeSet::new();
    let mut visited = BTreeSet::new();
    for id in functions.keys() {
        visit(id, functions, &mut visiting, &mut visited)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_catalog_is_valid_and_contains_both_formats() {
        let declaration = managed_function_catalog_v1();
        let parquet = declaration
            .formats
            .iter()
            .find(|format| format.format_id == "parquet")
            .unwrap();
        let embedded = EmbeddedProviderDefinition {
            embedded_revision: "embedded.main.v1".into(),
            build_groups: vec![CoarseBuildGroup {
                format_id: "parquet".into(),
                kind: prisena_format_plugin_contract::CoarseBuildGroupKind::Inspect,
            }],
            compiled_private_roles: vec!["parquet.recognizer".into()],
            formats: vec![EmbeddedFormatDefinition {
                format_id: "parquet".into(),
                frontend_contract_sha256: parquet.frontend_contract_sha256.clone(),
                provided_functions: vec!["parquet.recognize".into()],
                source_modes: vec![SourceMode::LocalFd],
            }],
        };
        let catalog = HostCatalog::managed([embedded]).unwrap();
        assert_eq!(catalog.formats().count(), 2);
        assert!(catalog.function("parquet.query").is_some());
        assert!(catalog.function("paimon.child.orc.structure").is_some());
        assert!(catalog.embedded_provider("embedded.main.v1").is_some());
    }

    #[test]
    fn catalog_rejects_unknown_requirement_and_cycles() {
        let mut unknown = managed_function_catalog_v1();
        unknown.functions[0]
            .requires
            .push("missing.function".into());
        assert_eq!(
            HostCatalog::new(unknown, []).unwrap_err().code,
            CatalogErrorCode::UnknownRequirement
        );

        let mut cycle = managed_function_catalog_v1();
        let recognize = cycle
            .functions
            .iter_mut()
            .find(|function| function.function_id == "parquet.recognize")
            .unwrap();
        recognize.requires.push("parquet.open".into());
        assert_eq!(
            HostCatalog::new(cycle, []).unwrap_err().code,
            CatalogErrorCode::RequirementCycle
        );
    }
}
