use std::collections::{BTreeMap, BTreeSet};

use prisena_format_plugin_contract::{
    FUNCTION_CATALOG_SCHEMA_V1,
    FormatCatalogEntryV1, FunctionCatalogEntryV1, FunctionCatalogV1, Sha256Digest, function_catalog_sha256,
    managed_function_catalog_v1,
};

use crate::{
    MAX_FORMATS, MAX_FUNCTIONS, validation::valid_digest,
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

#[derive(Clone, Debug)]
pub struct HostCatalog {
    catalog: FunctionCatalogV1,
    catalog_sha256: Sha256Digest,
    formats: BTreeMap<String, FormatCatalogEntryV1>,
    functions: BTreeMap<String, FunctionCatalogEntryV1>,
}

impl HostCatalog {
    pub fn managed() -> Result<Self, CatalogError> {
        Self::new(managed_function_catalog_v1())
    }

    pub fn new(catalog: FunctionCatalogV1) -> Result<Self, CatalogError> {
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

        let catalog_sha256 = function_catalog_sha256(&catalog);
        Ok(Self {
            catalog,
            catalog_sha256,
            formats,
            functions,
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
    fn managed_catalog_is_valid_and_contains_all_formats() {
        let catalog = HostCatalog::managed().unwrap();
        assert_eq!(catalog.formats().count(), 8);
        assert!(catalog.function("parquet.query").is_some());
        assert!(
            catalog
                .function("hudi.child.parquet.page-introspect")
                .is_some()
        );
        assert!(catalog.function("paimon.child.orc.structure").is_some());
    }

    #[test]
    fn catalog_rejects_unknown_requirement_and_cycles() {
        let mut unknown = managed_function_catalog_v1();
        unknown.functions[0]
            .requires
            .push("missing.function".into());
        assert_eq!(
            HostCatalog::new(unknown).unwrap_err().code,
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
            HostCatalog::new(cycle).unwrap_err().code,
            CatalogErrorCode::RequirementCycle
        );
    }
}
