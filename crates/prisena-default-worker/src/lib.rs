//! Prisena's single first-party Format Worker package.
//!
//! The public surface is deliberately one native-process entry point. Format
//! adapters, their private schemas and their leaf-crate composition stay
//! behind the common Worker runtime.

mod adapter;
mod catalog;
mod process;

#[cfg(feature = "lifecycle-test-adapter")]
mod test_adapter;

#[cfg(feature = "lifecycle-test-adapter")]
use std::sync::Arc;

use adapter::{WorkerAssembly, assemble_worker};
use catalog::{CatalogError, CatalogErrorCode, CatalogMode, CompiledFormatSet};
use prisena_format_plugin_contract::{PlatformIdentity, grpc::valid_wire_id};

#[cfg(feature = "lifecycle-test-adapter")]
use test_adapter::LifecycleTestAdapter;

/// A bounded, path-free failure safe to write to the Worker's closed stderr.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeWorkerError {
    code: &'static str,
    subject: String,
}

impl NativeWorkerError {
    pub fn code(&self) -> &'static str {
        self.code
    }

    pub fn subject(&self) -> &str {
        &self.subject
    }

    fn new(code: &'static str, subject: impl Into<String>) -> Self {
        let subject = subject.into();
        Self {
            code,
            subject: if valid_wire_id(&subject, 96) {
                subject
            } else {
                "catalog".into()
            },
        }
    }
}

impl std::fmt::Display for NativeWorkerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}:{}", self.code, self.subject)
    }
}

impl std::error::Error for NativeWorkerError {}

impl From<CatalogError> for NativeWorkerError {
    fn from(error: CatalogError) -> Self {
        Self::new(catalog_error_code(error.code), error.subject)
    }
}

/// Run the exact native Worker process compiled into this executable.
///
/// Isolated format-feature builds and the still-incomplete production closure
/// fail before the startup channel is opened or a Hello can be emitted.
pub fn run_native_default_worker() -> Result<(), NativeWorkerError> {
    let platform = native_platform();
    let assembly = assemble_compiled_worker(&platform)?;
    process::run(assembly, &platform)
}

fn assemble_compiled_worker(
    platform: &PlatformIdentity,
) -> Result<WorkerAssembly, NativeWorkerError> {
    let compiled = CompiledFormatSet::current();
    if compiled.has_lifecycle_test_adapter() && compiled.formats().len() == 0 {
        #[cfg(feature = "lifecycle-test-adapter")]
        {
            return assemble_worker(
                platform,
                CatalogMode::LifecycleTest,
                &compiled,
                vec![Arc::new(LifecycleTestAdapter)],
            )
            .map_err(Into::into);
        }
        #[cfg(not(feature = "lifecycle-test-adapter"))]
        unreachable!("the feature probe and compiled module must agree");
    }
    if compiled.is_exact_production_set() {
        // The package and exact feature closure exist in this ticket, while
        // production adapters arrive in later ordered tickets. Empty assembly
        // deliberately produces IncompleteProductionClosure before Hello.
        return assemble_worker(platform, CatalogMode::Production, &compiled, Vec::new())
            .map_err(Into::into);
    }
    Err(CatalogError {
        code: CatalogErrorCode::InvalidFeatureTopology,
        subject: "compiled-features".into(),
    }
    .into())
}

fn native_platform() -> PlatformIdentity {
    PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    }
}

fn catalog_error_code(code: CatalogErrorCode) -> &'static str {
    match code {
        CatalogErrorCode::InvalidFeatureTopology => "invalidFeatureTopology",
        CatalogErrorCode::CatalogLimitExceeded => "catalogLimitExceeded",
        CatalogErrorCode::InvalidIdentifier => "invalidIdentifier",
        CatalogErrorCode::InvalidDigest => "invalidDigest",
        CatalogErrorCode::EmptyCatalog => "emptyCatalog",
        CatalogErrorCode::EmptyAdapter => "emptyAdapter",
        CatalogErrorCode::DuplicateAdapter => "duplicateAdapter",
        CatalogErrorCode::DuplicateFormatOwner => "duplicateFormatOwner",
        CatalogErrorCode::DuplicateInspectionOwner => "duplicateInspectionOwner",
        CatalogErrorCode::DuplicateFunction => "duplicateFunction",
        CatalogErrorCode::DuplicateOperation => "duplicateOperation",
        CatalogErrorCode::DuplicateProfile => "duplicateProfile",
        CatalogErrorCode::UnknownFunction => "unknownFunction",
        CatalogErrorCode::UncallableFunction => "uncallableFunction",
        CatalogErrorCode::UnknownPrerequisite => "unknownPrerequisite",
        CatalogErrorCode::PrerequisiteCycle => "prerequisiteCycle",
        CatalogErrorCode::UnknownProfile => "unknownProfile",
        CatalogErrorCode::ProfileKindMismatch => "profileKindMismatch",
        CatalogErrorCode::ProfileDigestMismatch => "profileDigestMismatch",
        CatalogErrorCode::TargetKindMismatch => "targetKindMismatch",
        CatalogErrorCode::InvalidOperationCatalog => "invalidOperationCatalog",
        CatalogErrorCode::IncompleteProductionClosure => "incompleteProductionClosure",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_default_build_assembles_only_the_nonshipping_adapter() {
        let assembly = assemble_compiled_worker(&native_platform()).unwrap();
        assert_eq!(assembly.catalog().format_ids(), ["parquet"]);
        assert_eq!(
            assembly.catalog().compiled_private_roles(),
            [
                "adapter.parquet.lifecycle-test.v1",
                "private-catalog.21f4b9253645b403da480eb982ef2017e14657e402a78d1ed77aee82e9f0475e"
            ]
        );
    }
}
