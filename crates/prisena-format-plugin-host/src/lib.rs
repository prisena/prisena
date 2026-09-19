//! Pure native-host admission for first-party format packages.
//!
//! The caller supplies one explicit inventory location under an application
//! resource root. This crate never scans a plugin directory, searches `PATH`,
//! accepts renderer-selected paths, or falls back after a blocked admission.
//! Its supervisors recheck each retained descriptor against its private package
//! path immediately before startup. [`FormatCapabilitySupervisor`] owns the
//! independent per-entry availability model; the legacy [`StartupOutcome`]
//! remains only for the static compatibility composition.

mod admission;
mod availability;
mod catalog;
mod diagnostic;
mod operation;
mod recognition;
mod secure_fs;
mod supervision;
mod validation;

pub use admission::{
    AdmittedFormat, AdmittedProvider, BlockedInventory, ExplicitInventoryProvider,
    InventoryProvider,
};
pub use availability::{
    AvailabilityError, AvailabilityErrorCode, AvailabilitySupervisorConfig,
    FormatCapabilitySupervisor, ReadyWorker, WorkerAvailabilityRequest,
};
pub use catalog::{
    CatalogError, CatalogErrorCode, EmbeddedFormatDefinition, EmbeddedProviderDefinition,
    HostCatalog, HostFormatDefinition, HostFunctionDefinition,
    MANAGED_EMBEDDED_MIGRATION_REVISION_V1, managed_embedded_migration_provider_v1,
};
pub use operation::{
    FrozenHostJobPolicy, HostJobRequest, HostJobResult, HostResultStream, HostSubmission,
    PreparedHostJob, WorkerConnection, WorkerConnectionConfig, WorkerConnectionError,
};
pub use recognition::{
    RecognitionCatalog, RecognitionOutcome, RecognitionRejection, RecognitionRejectionCode,
    RecognitionRoot,
};
pub use supervision::{
    FunctionRuntimeStatus, StartedInventory, StartupOutcome, start_inventory,
    start_inventory_with_operations, verify_inventory,
};

pub use prisena_format_plugin_contract as contract;
pub use prisena_format_plugin_contract::{
    MAX_ARTIFACT_FILE_BYTES, MAX_ARTIFACT_FILES_PER_INVENTORY, MAX_ARTIFACT_FILES_PER_PACKAGE,
    MAX_ARTIFACT_TOTAL_BYTES_PER_INVENTORY, MAX_ARTIFACT_TOTAL_BYTES_PER_PACKAGE,
    MAX_BUILD_GROUPS_PER_PROVIDER, MAX_DIAGNOSTICS, MAX_DIRECTORY_ENTRIES_PER_CANDIDATE,
    MAX_ENTRY_NAME_AFFIX_BYTES, MAX_ENTRY_NAME_FRAGMENT_BYTES, MAX_EXTENSION_BYTES, MAX_FORMATS,
    MAX_FORMATS_PER_PROVIDER, MAX_FUNCTIONS, MAX_FUNCTIONS_PER_FORMAT, MAX_ID_BYTES,
    MAX_INVENTORY_BYTES, MAX_MAGIC_OFFSET, MAX_MAGIC_PATTERN_BYTES, MAX_MANIFEST_BYTES,
    MAX_PATH_COMPONENT_BYTES, MAX_PATH_COMPONENTS, MAX_PRIVATE_ROLES_PER_PROVIDER,
    MAX_RECOGNITION_BYTES_PER_CANDIDATE, MAX_RECOGNITION_RULES_PER_INVENTORY,
    MAX_RECOGNIZERS_PER_FORMAT, MAX_RELATIVE_PATH_BYTES, MAX_RULES_PER_RECOGNIZER,
    MAX_SELECTED_PACKAGES, SHA256_HEX_LENGTH, StartupAdmissionDiagnostic as AdmissionDiagnostic,
    StartupAdmissionDiagnosticCode as AdmissionDiagnosticCode,
};
