use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::{Path, PathBuf};

use prisena_format_plugin_contract::{
    ArtifactFileDeclarationV1, ArtifactFileRole, ArtifactIdentity, CoarseBuildGroup,
    CoarseBuildGroupKind, FormatFunctionDecision, FormatFunctionDecisionKind,
    FormatPackageManifestV1, FormatProviderV1, INVENTORY_SCHEMA_V1, MAX_OPERATION_CATALOG_BYTES,
    OPERATION_CATALOG_ARTIFACT_ID_V1, OperationCatalogV1, PACKAGE_SCHEMA_V1, PlatformIdentity,
    PluginInventoryV1, RecognitionCandidateKind, RecognitionRuleV1, Sha256Digest, SourceMode,
    StartupAdmissionDiagnostic, StartupAdmissionDiagnosticCode, StartupAdmissionEnvelope,
    StartupAdmissionState, StartupContractIdentity, managed_operation_contract_identity_v1,
    managed_operation_protocol_policy_v1, validate_operation_catalog_v1,
};
use sha2::{Digest, Sha256};

use crate::catalog::HostCatalog;
use crate::diagnostic::diagnostic;
use crate::recognition::{CompiledFormatRecognition, CompiledRecognizer, CompiledRule, recognize};
use crate::secure_fs::{FsError, FsErrorKind, SecureDirectory, VerifiedFile};
use crate::validation::{
    decode_hex, hex_digest, parse_decimal_u64, valid_digest, valid_extension, valid_id,
    valid_relative_path,
};
use crate::{
    MAX_ARTIFACT_FILE_BYTES, MAX_ARTIFACT_FILES_PER_PACKAGE, MAX_ARTIFACT_TOTAL_BYTES_PER_PACKAGE,
    MAX_BUILD_GROUPS_PER_PROVIDER, MAX_DIAGNOSTICS, MAX_FORMATS_PER_PROVIDER,
    MAX_FUNCTIONS_PER_FORMAT, MAX_INVENTORY_BYTES, MAX_MAGIC_OFFSET, MAX_MAGIC_PATTERN_BYTES,
    MAX_MANIFEST_BYTES, MAX_RECOGNITION_BYTES_PER_CANDIDATE, MAX_RECOGNITION_RULES_PER_INVENTORY,
    MAX_RECOGNIZERS_PER_FORMAT, MAX_RULES_PER_RECOGNIZER, MAX_SELECTED_PACKAGES,
};

pub trait InventoryProvider {
    fn resource_root(&self) -> &Path;
    fn inventory_relative_path(&self) -> &str;
    fn expected_startup_contract(&self) -> &StartupContractIdentity;
    fn expected_function_catalog_sha256(&self) -> &Sha256Digest;
    fn host_platform(&self) -> &PlatformIdentity;
}

#[derive(Clone, Debug)]
pub struct ExplicitInventoryProvider {
    resource_root: PathBuf,
    inventory_relative_path: String,
    expected_startup_contract: StartupContractIdentity,
    expected_function_catalog_sha256: Sha256Digest,
    host_platform: PlatformIdentity,
}

impl ExplicitInventoryProvider {
    pub fn new(
        resource_root: PathBuf,
        inventory_relative_path: String,
        expected_startup_contract: StartupContractIdentity,
        expected_function_catalog_sha256: Sha256Digest,
        host_platform: PlatformIdentity,
    ) -> Self {
        Self {
            resource_root,
            inventory_relative_path,
            expected_startup_contract,
            expected_function_catalog_sha256,
            host_platform,
        }
    }
}

impl InventoryProvider for ExplicitInventoryProvider {
    fn resource_root(&self) -> &Path {
        &self.resource_root
    }

    fn inventory_relative_path(&self) -> &str {
        &self.inventory_relative_path
    }

    fn expected_startup_contract(&self) -> &StartupContractIdentity {
        &self.expected_startup_contract
    }

    fn expected_function_catalog_sha256(&self) -> &Sha256Digest {
        &self.expected_function_catalog_sha256
    }

    fn host_platform(&self) -> &PlatformIdentity {
        &self.host_platform
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AdmittedProvider {
    EmbeddedMigration { embedded_revision: String },
    WorkerGroup { worker_group_id: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdmittedFormat {
    pub format_id: String,
    pub package_id: String,
    pub provider: AdmittedProvider,
    pub source_modes: Vec<SourceMode>,
    /// Functions compiled into this provider for the format. Presence here is
    /// not permission to invoke one; startup availability is the selected
    /// subset below and is exposed authoritatively by
    /// `StartedInventory::function_runtime_status`.
    pub provided_function_ids: Vec<String>,
    pub selected_function_ids: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AdmittedWorkerGroup {
    pub worker_group_id: String,
    pub package_id: String,
    pub artifact: ArtifactIdentity,
    pub format_ids: Vec<String>,
    pub provided_function_ids: Vec<String>,
    pub selected_function_ids: Vec<String>,
    pub compiled_private_roles: Vec<String>,
    pub build_groups: Vec<CoarseBuildGroup>,
}

#[derive(Debug)]
pub(crate) struct VerifiedWorkerArtifact {
    executable_relative_path: String,
    verified: VerifiedFile,
    pub(crate) operation_catalog: Option<OperationCatalogV1>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PrepareWorkerLaunchError {
    UnknownOrAlreadyPrepared,
    ArtifactChanged,
    DescriptorFailure,
}

/// A one-shot inheritable descriptor and the exact startup facts a supervisor
/// must bind to its fresh nonce/epoch Hello. No source path is exposed.
pub(crate) struct PreparedWorkerLaunch {
    pub(crate) descriptor: File,
    pub(crate) verified_stamp: crate::secure_fs::ObjectStamp,
    pub(crate) worker_group_id: String,
    pub(crate) artifact: ArtifactIdentity,
    pub(crate) startup_contract: StartupContractIdentity,
    pub(crate) function_catalog_sha256: Sha256Digest,
    pub(crate) executable_relative_path: String,
    pub(crate) format_ids: Vec<String>,
    pub(crate) provided_function_ids: Vec<String>,
    pub(crate) selected_function_ids: Vec<String>,
    pub(crate) compiled_private_roles: Vec<String>,
    pub(crate) build_groups: Vec<CoarseBuildGroup>,
    pub(crate) operation_catalog: Option<OperationCatalogV1>,
}

pub(crate) struct ReadyInventory {
    startup: StartupAdmissionEnvelope,
    formats: BTreeMap<String, AdmittedFormat>,
    worker_groups: BTreeMap<String, AdmittedWorkerGroup>,
    verified_workers: BTreeMap<String, VerifiedWorkerArtifact>,
    recognitions: Vec<CompiledFormatRecognition>,
    _resource_root: SecureDirectory,
}

impl ReadyInventory {
    pub(crate) fn startup_envelope(&self) -> &StartupAdmissionEnvelope {
        &self.startup
    }

    pub(crate) fn formats(&self) -> impl ExactSizeIterator<Item = &AdmittedFormat> {
        self.formats.values()
    }

    pub(crate) fn format(&self, format_id: &str) -> Option<&AdmittedFormat> {
        self.formats.get(format_id)
    }

    #[cfg(test)]
    pub(crate) fn worker_groups(&self) -> impl ExactSizeIterator<Item = &AdmittedWorkerGroup> {
        self.worker_groups.values()
    }

    pub(crate) fn recognize_relative(
        &self,
        root: &crate::RecognitionRoot,
        candidate_relative_path: &Path,
    ) -> crate::RecognitionOutcome {
        recognize(&self.recognitions, root, candidate_relative_path)
    }

    pub(crate) fn recognition_catalog(&self) -> crate::RecognitionCatalog {
        crate::RecognitionCatalog::new(self.recognitions.clone())
    }

    pub(crate) fn presentation(&self) -> StartupAdmissionState {
        StartupAdmissionState::Ready {
            snapshot: self.startup.clone(),
        }
    }
}

pub(crate) struct PendingWorkerInventory {
    verified: ReadyInventory,
}

impl PendingWorkerInventory {
    #[cfg(test)]
    pub(crate) fn worker_groups(&self) -> impl ExactSizeIterator<Item = &AdmittedWorkerGroup> {
        self.verified.worker_groups.values()
    }

    pub(crate) fn worker_group_ids(&self) -> Vec<String> {
        self.verified.worker_groups.keys().cloned().collect()
    }

    pub(crate) fn prepare_worker_launch(
        &mut self,
        worker_group_id: &str,
    ) -> Result<PreparedWorkerLaunch, PrepareWorkerLaunchError> {
        let verified = self
            .verified
            .verified_workers
            .remove(worker_group_id)
            .ok_or(PrepareWorkerLaunchError::UnknownOrAlreadyPrepared)?;
        let descriptor = verified
            .verified
            .prepare_verified_clone()
            .map_err(|error| match error.kind {
                FsErrorKind::Changed => PrepareWorkerLaunchError::ArtifactChanged,
                _ => PrepareWorkerLaunchError::DescriptorFailure,
            })?;
        let group = &self.verified.worker_groups[worker_group_id];
        Ok(PreparedWorkerLaunch {
            descriptor,
            verified_stamp: verified.verified.stamp,
            worker_group_id: worker_group_id.to_owned(),
            artifact: group.artifact.clone(),
            startup_contract: self.verified.startup.startup_contract.clone(),
            function_catalog_sha256: self.verified.startup.function_catalog_sha256.clone(),
            executable_relative_path: verified.executable_relative_path,
            format_ids: group.format_ids.clone(),
            provided_function_ids: group.provided_function_ids.clone(),
            selected_function_ids: group.selected_function_ids.clone(),
            compiled_private_roles: group.compiled_private_roles.clone(),
            build_groups: group.build_groups.clone(),
            operation_catalog: verified.operation_catalog,
        })
    }

    pub(crate) fn executable_path_if_unchanged(
        &self,
        launch: &PreparedWorkerLaunch,
    ) -> Result<PathBuf, PrepareWorkerLaunchError> {
        self.verified
            ._resource_root
            .executable_path_if_unchanged(&launch.executable_relative_path, launch.verified_stamp)
            .map_err(|error| match error.kind {
                FsErrorKind::Changed => PrepareWorkerLaunchError::ArtifactChanged,
                _ => PrepareWorkerLaunchError::DescriptorFailure,
            })
    }

    pub(crate) fn finalize_after_supervision(self) -> ReadyInventory {
        self.verified
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BlockedInventory {
    pub diagnostics: Vec<StartupAdmissionDiagnostic>,
}

impl BlockedInventory {
    pub fn presentation(&self) -> StartupAdmissionState {
        StartupAdmissionState::Blocked {
            diagnostics: self.diagnostics.clone(),
        }
    }
}

pub(crate) enum AdmissionOutcome {
    Ready(ReadyInventory),
    PendingWorkers(PendingWorkerInventory),
    Blocked(BlockedInventory),
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum ProviderKey {
    Embedded(String),
    Worker(String),
}

pub(crate) struct AdmittedPackage {
    pub(crate) package_id: String,
    pub(crate) provider: AdmittedProvider,
    provider_key: ProviderKey,
    pub(crate) artifact: ArtifactIdentity,
    pub(crate) build_groups: Vec<CoarseBuildGroup>,
    pub(crate) compiled_private_roles: Vec<String>,
    pub(crate) formats: Vec<AdmittedFormat>,
    pub(crate) provided_functions: BTreeSet<String>,
    pub(crate) selected_functions: BTreeSet<String>,
    pub(crate) recognitions: Vec<CompiledFormatRecognition>,
    pub(crate) verified_worker: Option<VerifiedWorkerArtifact>,
    pub(crate) recognition_rule_count: usize,
    pub(crate) recognition_magic_bytes: usize,
}

struct VerifiedArtifacts {
    content_sha256: Sha256Digest,
    worker: Option<VerifiedWorkerArtifact>,
}

pub(crate) struct LoadedPackage {
    pub(crate) selected: prisena_format_plugin_contract::SelectedPackageV1,
    pub(crate) manifest: FormatPackageManifestV1,
}

struct ValidatedProvider<'a> {
    provider: AdmittedProvider,
    key: ProviderKey,
    build_groups: &'a [CoarseBuildGroup],
    compiled_private_roles: &'a [String],
}

pub(crate) fn admit_inventory(
    provider: &impl InventoryProvider,
    catalog: &HostCatalog,
) -> AdmissionOutcome {
    let mut diagnostics = Vec::new();
    if !provider.resource_root().is_absolute()
        || !valid_relative_path(provider.inventory_relative_path())
    {
        push_diagnostic(
            &mut diagnostics,
            StartupAdmissionDiagnosticCode::InvalidInventoryLocation,
            "inventory",
        );
        return blocked(diagnostics);
    }
    if !valid_startup_contract_identity(provider.expected_startup_contract())
        || !valid_digest(provider.expected_function_catalog_sha256())
        || !valid_id(&provider.host_platform().operating_system)
        || !valid_id(&provider.host_platform().architecture)
    {
        push_diagnostic(
            &mut diagnostics,
            StartupAdmissionDiagnosticCode::InvalidDigest,
            "host contract",
        );
        return blocked(diagnostics);
    }
    if catalog.sha256() != provider.expected_function_catalog_sha256() {
        push_diagnostic(
            &mut diagnostics,
            StartupAdmissionDiagnosticCode::FunctionCatalogMismatch,
            "host catalog",
        );
        return blocked(diagnostics);
    }

    let root = match SecureDirectory::open_root(provider.resource_root()) {
        Ok(root) => root,
        Err(error) => {
            push_diagnostic(
                &mut diagnostics,
                inventory_fs_code(error.kind),
                "inventory root",
            );
            return blocked(diagnostics);
        }
    };
    let inventory_bytes =
        match root.read_file_bounded(provider.inventory_relative_path(), MAX_INVENTORY_BYTES) {
            Ok(bytes) => bytes,
            Err(error) => {
                push_diagnostic(&mut diagnostics, inventory_fs_code(error.kind), "inventory");
                return blocked(diagnostics);
            }
        };
    let inventory: PluginInventoryV1 = match serde_json::from_slice(&inventory_bytes) {
        Ok(inventory) => inventory,
        Err(_) => {
            push_diagnostic(
                &mut diagnostics,
                StartupAdmissionDiagnosticCode::InvalidInventory,
                "inventory",
            );
            return blocked(diagnostics);
        }
    };
    validate_inventory_header(&inventory, provider, &mut diagnostics);
    if inventory.packages.len() > MAX_SELECTED_PACKAGES {
        push_diagnostic(
            &mut diagnostics,
            StartupAdmissionDiagnosticCode::InventoryBoundsExceeded,
            "selected packages",
        );
    }
    if !diagnostics.is_empty() {
        return blocked(diagnostics);
    }

    let mut seen_entry_ids = BTreeSet::new();
    let mut seen_manifest_paths = BTreeSet::new();
    let mut loaded_packages = Vec::new();
    for selected in &inventory.packages {
        if !valid_id(&selected.entry_id)
            || !valid_worker_display_name(&selected.display_name)
            || !seen_entry_ids.insert(selected.entry_id.clone())
        {
            push_diagnostic(
                &mut diagnostics,
                StartupAdmissionDiagnosticCode::InvalidIdentifier,
                "inventory entry",
            );
            continue;
        }
        if !valid_relative_path(&selected.manifest_path) {
            push_diagnostic(
                &mut diagnostics,
                StartupAdmissionDiagnosticCode::InvalidManifestPath,
                "manifest",
            );
            continue;
        }
        if !seen_manifest_paths.insert(selected.manifest_path.clone()) {
            push_diagnostic(
                &mut diagnostics,
                StartupAdmissionDiagnosticCode::DuplicateManifestPath,
                "manifest",
            );
            continue;
        }
        if !valid_artifact_identity(&selected.expected_artifact) {
            push_diagnostic(
                &mut diagnostics,
                StartupAdmissionDiagnosticCode::InvalidDigest,
                "manifest",
            );
            continue;
        }
        match load_package_manifest(
            &root,
            selected,
            provider.expected_startup_contract(),
            provider.host_platform(),
        ) {
            Ok(package) => loaded_packages.push(package),
            Err(error) => push_existing(&mut diagnostics, error),
        }
    }

    if diagnostics.is_empty() {
        preflight_cohort_artifacts(
            provider.inventory_relative_path(),
            &loaded_packages,
            catalog,
            &mut diagnostics,
        );
    }
    if !diagnostics.is_empty() {
        return blocked(diagnostics);
    }
    let mut packages = Vec::with_capacity(loaded_packages.len());
    for loaded in &loaded_packages {
        match admit_loaded_package(&root, loaded, catalog) {
            Ok(package) => packages.push(package),
            Err(error) => push_existing(&mut diagnostics, error),
        }
    }
    if diagnostics.is_empty() {
        validate_global(&packages, catalog, &mut diagnostics);
    }
    if !diagnostics.is_empty() {
        return blocked(diagnostics);
    }
    ready(packages, provider, catalog, root)
}

pub(crate) fn valid_worker_display_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= prisena_format_plugin_contract::MAX_WORKER_DISPLAY_NAME_BYTES
        && !value.chars().any(char::is_control)
}

pub(crate) fn validate_inventory_header(
    inventory: &PluginInventoryV1,
    provider: &impl InventoryProvider,
    diagnostics: &mut Vec<StartupAdmissionDiagnostic>,
) {
    if inventory.schema_version != INVENTORY_SCHEMA_V1 {
        push_diagnostic(
            diagnostics,
            StartupAdmissionDiagnosticCode::InventorySchemaMismatch,
            &inventory.schema_version,
        );
    }
    if !valid_startup_contract_identity(&inventory.startup_contract)
        || inventory.startup_contract != *provider.expected_startup_contract()
    {
        push_diagnostic(
            diagnostics,
            StartupAdmissionDiagnosticCode::StartupContractMismatch,
            "inventory",
        );
    }
    if !valid_digest(&inventory.function_catalog_sha256)
        || inventory.function_catalog_sha256 != *provider.expected_function_catalog_sha256()
    {
        push_diagnostic(
            diagnostics,
            StartupAdmissionDiagnosticCode::FunctionCatalogMismatch,
            "inventory",
        );
    }
}

pub(crate) fn load_package_manifest(
    root: &SecureDirectory,
    selected: &prisena_format_plugin_contract::SelectedPackageV1,
    expected_startup_contract: &StartupContractIdentity,
    host_platform: &PlatformIdentity,
) -> Result<LoadedPackage, StartupAdmissionDiagnostic> {
    let manifest_bytes = root
        .read_file_bounded(&selected.manifest_path, MAX_MANIFEST_BYTES)
        .map_err(|error| diagnostic(manifest_fs_code(error.kind), "manifest"))?;
    let manifest_digest = sha256(&manifest_bytes);
    if manifest_digest != selected.expected_artifact.manifest_sha256 {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::ManifestIdentityMismatch,
            "manifest",
        ));
    }
    let manifest: FormatPackageManifestV1 = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| diagnostic(StartupAdmissionDiagnosticCode::InvalidManifest, "manifest"))?;
    validate_manifest_header(&manifest, expected_startup_contract, host_platform)?;
    Ok(LoadedPackage {
        selected: selected.clone(),
        manifest,
    })
}

pub(crate) fn admit_loaded_package(
    root: &SecureDirectory,
    loaded: &LoadedPackage,
    catalog: &HostCatalog,
) -> Result<AdmittedPackage, StartupAdmissionDiagnostic> {
    let verified_artifacts =
        validate_artifacts(root, &loaded.manifest, &loaded.selected.manifest_path)?;
    if verified_artifacts.content_sha256 != loaded.selected.expected_artifact.content_sha256 {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::ArtifactIdentityMismatch,
            &loaded.manifest.package_id,
        ));
    }
    let mut package = validate_package_selection(&loaded.manifest, &loaded.selected, catalog)?;
    package.verified_worker = verified_artifacts.worker;
    Ok(package)
}

fn validate_manifest_header(
    manifest: &FormatPackageManifestV1,
    expected_startup_contract: &StartupContractIdentity,
    host_platform: &PlatformIdentity,
) -> Result<(), StartupAdmissionDiagnostic> {
    if manifest.schema_version != PACKAGE_SCHEMA_V1 {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::ManifestSchemaMismatch,
            &manifest.schema_version,
        ));
    }
    if !valid_id(&manifest.package_id) {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::InvalidIdentifier,
            &manifest.package_id,
        ));
    }
    if !valid_startup_contract_identity(&manifest.startup_contract)
        || manifest.startup_contract != *expected_startup_contract
    {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::StartupContractMismatch,
            &manifest.package_id,
        ));
    }
    if manifest.platform != *host_platform {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::PlatformMismatch,
            &manifest.package_id,
        ));
    }
    Ok(())
}

fn preflight_cohort_artifacts(
    inventory_path: &str,
    packages: &[LoadedPackage],
    catalog: &HostCatalog,
    diagnostics: &mut Vec<StartupAdmissionDiagnostic>,
) {
    let mut selected_paths = BTreeSet::from([inventory_path.to_ascii_lowercase()]);
    let mut total_files = 0usize;
    let mut total_bytes = 0u64;
    let mut total_recognition_rules = 0usize;
    let mut total_magic_bytes = 0usize;
    for loaded in packages {
        let manifest_key = loaded.selected.manifest_path.to_ascii_lowercase();
        if !selected_paths.insert(manifest_key) {
            push_diagnostic(
                diagnostics,
                StartupAdmissionDiagnosticCode::DuplicateManifestPath,
                "manifest",
            );
            return;
        }
        let (files, bytes) =
            match preflight_package_artifacts(&loaded.manifest, &loaded.selected.manifest_path) {
                Ok(value) => value,
                Err(error) => {
                    push_existing(diagnostics, error);
                    return;
                }
            };
        total_files = match total_files.checked_add(files) {
            Some(total) => total,
            None => {
                push_diagnostic(
                    diagnostics,
                    StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded,
                    "artifact",
                );
                return;
            }
        };
        total_bytes = match total_bytes.checked_add(bytes) {
            Some(total) => total,
            None => {
                push_diagnostic(
                    diagnostics,
                    StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded,
                    "artifact",
                );
                return;
            }
        };
        if total_files > crate::MAX_ARTIFACT_FILES_PER_INVENTORY
            || total_bytes > crate::MAX_ARTIFACT_TOTAL_BYTES_PER_INVENTORY
        {
            push_diagnostic(
                diagnostics,
                StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded,
                "artifact",
            );
            return;
        }
        for format in &loaded.manifest.formats {
            let Some(host_format) = catalog.format(&format.format_id) else {
                continue;
            };
            if !loaded
                .selected
                .selected_functions
                .contains(&host_format.recognition_function_id)
            {
                continue;
            }
            if let Err(error) =
                compile_recognizers(format, &mut total_recognition_rules, &mut total_magic_bytes)
            {
                push_existing(diagnostics, error);
                return;
            }
        }
        for artifact in &loaded.manifest.artifact_files {
            if !selected_paths.insert(artifact.path.to_ascii_lowercase()) {
                push_diagnostic(
                    diagnostics,
                    StartupAdmissionDiagnosticCode::DuplicateArtifactPath,
                    "artifact",
                );
                return;
            }
        }
    }
}

fn preflight_package_artifacts(
    manifest: &FormatPackageManifestV1,
    manifest_path: &str,
) -> Result<(usize, u64), StartupAdmissionDiagnostic> {
    if manifest.artifact_files.len() > MAX_ARTIFACT_FILES_PER_PACKAGE {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded,
            &manifest.package_id,
        ));
    }
    let package_directory = Path::new(manifest_path)
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| {
            diagnostic(
                StartupAdmissionDiagnosticCode::InvalidManifestPath,
                "manifest",
            )
        })?;
    let mut paths = BTreeSet::new();
    let mut artifact_ids = BTreeSet::new();
    let mut total = 0u64;
    for artifact in &manifest.artifact_files {
        if !valid_id(&artifact.artifact_id) {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::InvalidIdentifier,
                &artifact.artifact_id,
            ));
        }
        if !artifact_ids.insert(&artifact.artifact_id) {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::DuplicateArtifactId,
                &artifact.artifact_id,
            ));
        }
        let artifact_path = Path::new(&artifact.path);
        if !valid_relative_path(&artifact.path)
            || !artifact_path.starts_with(package_directory)
            || artifact_path == Path::new(manifest_path)
        {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::InvalidArtifactPath,
                &artifact.artifact_id,
            ));
        }
        if !paths.insert(artifact.path.to_ascii_lowercase()) {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::DuplicateArtifactPath,
                "artifact",
            ));
        }
        if !valid_digest(&artifact.sha256) || parse_unix_mode(&artifact.unix_mode).is_none() {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::InvalidDigest,
                &artifact.artifact_id,
            ));
        }
        let declared_bytes = parse_decimal_u64(&artifact.bytes).ok_or_else(|| {
            diagnostic(
                StartupAdmissionDiagnosticCode::ArtifactSizeMismatch,
                &artifact.artifact_id,
            )
        })?;
        if declared_bytes > MAX_ARTIFACT_FILE_BYTES {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded,
                &artifact.artifact_id,
            ));
        }
        total = total.checked_add(declared_bytes).ok_or_else(|| {
            diagnostic(
                StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded,
                &manifest.package_id,
            )
        })?;
        if total > MAX_ARTIFACT_TOTAL_BYTES_PER_PACKAGE {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded,
                &manifest.package_id,
            ));
        }
    }
    Ok((manifest.artifact_files.len(), total))
}

fn validate_artifacts(
    root: &SecureDirectory,
    manifest: &FormatPackageManifestV1,
    manifest_path: &str,
) -> Result<VerifiedArtifacts, StartupAdmissionDiagnostic> {
    preflight_package_artifacts(manifest, manifest_path)?;
    if manifest.artifact_files.len() > MAX_ARTIFACT_FILES_PER_PACKAGE {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded,
            &manifest.package_id,
        ));
    }
    let mut paths = BTreeSet::new();
    let mut case_folded_paths = BTreeSet::new();
    let mut total = 0u64;
    let mut declarations = manifest.artifact_files.iter().collect::<Vec<_>>();
    declarations.sort_by(|left, right| left.path.cmp(&right.path));
    let mut material = Sha256::new();
    material.update(b"prisena-format-artifact-content-v1\0");
    material.update((declarations.len() as u64).to_be_bytes());
    let package_directory = Path::new(manifest_path)
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| {
            diagnostic(
                StartupAdmissionDiagnosticCode::InvalidManifestPath,
                "manifest",
            )
        })?;
    let mut verified_worker = None;
    let mut operation_catalog = None;

    for artifact in &declarations {
        let artifact_path = Path::new(&artifact.path);
        if !valid_relative_path(&artifact.path)
            || !artifact_path.starts_with(package_directory)
            || artifact_path == Path::new(manifest_path)
        {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::InvalidArtifactPath,
                &artifact.artifact_id,
            ));
        }
        if !paths.insert(artifact.path.clone())
            || !case_folded_paths.insert(artifact.path.to_ascii_lowercase())
        {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::DuplicateArtifactPath,
                "artifact",
            ));
        }
    }

    for artifact in declarations {
        if !valid_digest(&artifact.sha256) {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::InvalidDigest,
                &artifact.artifact_id,
            ));
        }
        let declared_bytes = parse_decimal_u64(&artifact.bytes).ok_or_else(|| {
            diagnostic(
                StartupAdmissionDiagnosticCode::ArtifactSizeMismatch,
                &artifact.artifact_id,
            )
        })?;
        let declared_mode = parse_unix_mode(&artifact.unix_mode).ok_or_else(|| {
            diagnostic(
                StartupAdmissionDiagnosticCode::ArtifactIdentityMismatch,
                &artifact.artifact_id,
            )
        })?;
        if declared_bytes > MAX_ARTIFACT_FILE_BYTES {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded,
                &artifact.artifact_id,
            ));
        }
        total = total.checked_add(declared_bytes).ok_or_else(|| {
            diagnostic(
                StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded,
                &manifest.package_id,
            )
        })?;
        if total > MAX_ARTIFACT_TOTAL_BYTES_PER_PACKAGE {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded,
                &manifest.package_id,
            ));
        }
        let verified = root
            .verify_file_bounded(&artifact.path, MAX_ARTIFACT_FILE_BYTES)
            .map_err(|error| artifact_fs_diagnostic(error, &artifact.artifact_id))?;
        if verified.bytes != declared_bytes {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::ArtifactSizeMismatch,
                &artifact.artifact_id,
            ));
        }
        if verified.sha256 != artifact.sha256 || verified.unix_mode != declared_mode {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::ArtifactIdentityMismatch,
                &artifact.artifact_id,
            ));
        }
        // Only the Worker executable is launched by the host. A Helper
        // artifact is the closure manifest of a private helper tree the
        // owning Worker verifies and launches itself (ADR-0146); the host
        // never executes it, so it is a plain descriptor like a schema.
        match artifact.role {
            ArtifactFileRole::Worker if verified.unix_mode & 0o100 == 0 => {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::ArtifactTypeMismatch,
                    &artifact.artifact_id,
                ));
            }
            ArtifactFileRole::Helper
            | ArtifactFileRole::PrivateSchema
            | ArtifactFileRole::Resource
            | ArtifactFileRole::Notice
            | ArtifactFileRole::Provenance
                if verified.unix_mode & 0o111 != 0 =>
            {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::ArtifactTypeMismatch,
                    &artifact.artifact_id,
                ));
            }
            _ => {}
        }
        update_artifact_material(
            &mut material,
            artifact,
            verified.bytes,
            verified.unix_mode,
            &verified.sha256,
        );
        if artifact.role == ArtifactFileRole::Worker {
            verified_worker = Some(VerifiedWorkerArtifact {
                executable_relative_path: artifact.path.clone(),
                verified,
                operation_catalog: None,
            });
        } else if artifact.role == ArtifactFileRole::PrivateSchema
            && artifact.artifact_id == OPERATION_CATALOG_ARTIFACT_ID_V1
        {
            operation_catalog = Some(parse_operation_catalog(&verified, manifest)?);
        }
    }
    if let Some(worker) = &mut verified_worker {
        worker.operation_catalog = operation_catalog;
    } else if operation_catalog.is_some() {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::InvalidManifest,
            OPERATION_CATALOG_ARTIFACT_ID_V1,
        ));
    }
    Ok(VerifiedArtifacts {
        content_sha256: hex_digest(&material.finalize()),
        worker: verified_worker,
    })
}

fn parse_operation_catalog(
    verified: &VerifiedFile,
    manifest: &FormatPackageManifestV1,
) -> Result<OperationCatalogV1, StartupAdmissionDiagnostic> {
    let bytes = verified
        .read_verified_bytes(MAX_OPERATION_CATALOG_BYTES)
        .map_err(|error| artifact_fs_diagnostic(error, OPERATION_CATALOG_ARTIFACT_ID_V1))?;
    let catalog: OperationCatalogV1 = serde_json::from_slice(&bytes).map_err(|_| {
        diagnostic(
            StartupAdmissionDiagnosticCode::WorkerProtocolFailure,
            OPERATION_CATALOG_ARTIFACT_ID_V1,
        )
    })?;
    validate_operation_catalog_v1(
        &catalog,
        &managed_operation_contract_identity_v1(&manifest.platform),
        &managed_operation_protocol_policy_v1(),
    )
    .map_err(|_| {
        diagnostic(
            StartupAdmissionDiagnosticCode::WorkerProtocolFailure,
            OPERATION_CATALOG_ARTIFACT_ID_V1,
        )
    })?;
    let provided = manifest
        .formats
        .iter()
        .flat_map(|format| format.provided_functions.iter())
        .collect::<BTreeSet<_>>();
    if catalog
        .operations
        .iter()
        .any(|operation| !provided.contains(&operation.function_id))
    {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::FunctionNotProvided,
            OPERATION_CATALOG_ARTIFACT_ID_V1,
        ));
    }
    Ok(catalog)
}

fn update_artifact_material(
    material: &mut Sha256,
    artifact: &ArtifactFileDeclarationV1,
    bytes: u64,
    unix_mode: u32,
    digest: &Sha256Digest,
) {
    let role = artifact_role_name(artifact.role);
    for value in [
        artifact.artifact_id.as_bytes(),
        role.as_bytes(),
        artifact.path.as_bytes(),
        digest.0.as_bytes(),
    ] {
        material.update((value.len() as u64).to_be_bytes());
        material.update(value);
    }
    material.update(bytes.to_be_bytes());
    material.update(unix_mode.to_be_bytes());
}

fn parse_unix_mode(value: &str) -> Option<u32> {
    if value.len() != 4 || !value.bytes().all(|byte| matches!(byte, b'0'..=b'7')) {
        return None;
    }
    u32::from_str_radix(value, 8).ok()
}

fn artifact_role_name(role: ArtifactFileRole) -> &'static str {
    match role {
        ArtifactFileRole::Worker => "worker",
        ArtifactFileRole::Helper => "helper",
        ArtifactFileRole::PrivateSchema => "privateSchema",
        ArtifactFileRole::Resource => "resource",
        ArtifactFileRole::Notice => "notice",
        ArtifactFileRole::Provenance => "provenance",
    }
}

fn validate_package_selection(
    manifest: &FormatPackageManifestV1,
    selected: &prisena_format_plugin_contract::SelectedPackageV1,
    catalog: &HostCatalog,
) -> Result<AdmittedPackage, StartupAdmissionDiagnostic> {
    if manifest.formats.is_empty() || manifest.formats.len() > MAX_FORMATS_PER_PROVIDER {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::InventoryBoundsExceeded,
            &manifest.package_id,
        ));
    }
    if selected.selected_functions.is_empty() {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::EmptyFunctionSelection,
            &manifest.package_id,
        ));
    }

    let validated_provider = validate_provider(manifest, catalog)?;
    let provider = validated_provider.provider;
    let provider_key = validated_provider.key;
    let build_groups = validated_provider.build_groups;
    let compiled_private_roles = validated_provider.compiled_private_roles;
    let build_group_set = build_groups.iter().cloned().collect::<BTreeSet<_>>();
    if build_group_set.len() != build_groups.len() {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::InvalidBuildGroup,
            &manifest.package_id,
        ));
    }
    let compiled_private_role_set = compiled_private_roles.iter().collect::<BTreeSet<_>>();
    if compiled_private_roles.len() > crate::MAX_PRIVATE_ROLES_PER_PROVIDER
        || compiled_private_role_set.len() != compiled_private_roles.len()
        || compiled_private_roles.iter().any(|role| !valid_id(role))
    {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::MissingPrivateRole,
            &manifest.package_id,
        ));
    }
    let selected_functions = selected
        .selected_functions
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    if selected_functions.len() != selected.selected_functions.len() {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::DuplicateFunctionOwner,
            &manifest.package_id,
        ));
    }

    let mut format_ids = BTreeSet::new();
    let mut provided_functions = BTreeSet::new();
    let mut formats = Vec::new();
    let mut compiled_by_format = BTreeMap::new();
    let mut recognition_rule_count = 0usize;
    let mut magic_bytes = 0usize;
    for format in &manifest.formats {
        if !valid_id(&format.format_id) || !format_ids.insert(format.format_id.clone()) {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::InvalidIdentifier,
                &format.format_id,
            ));
        }
        let Some(host_format) = catalog.format(&format.format_id) else {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::UnknownFormat,
                &format.format_id,
            ));
        };
        if !valid_digest(&format.frontend_contract_sha256)
            || format.frontend_contract_sha256 != host_format.frontend_contract_sha256
        {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::FunctionCatalogMismatch,
                &format.format_id,
            ));
        }
        if format.provided_functions.is_empty()
            || format.provided_functions.len() > MAX_FUNCTIONS_PER_FORMAT
        {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::InventoryBoundsExceeded,
                &format.format_id,
            ));
        }
        let modes = format.source_modes.iter().copied().collect::<BTreeSet<_>>();
        if modes.len() != format.source_modes.len() {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::InvalidSourceMode,
                &format.format_id,
            ));
        }
        for function in &format.provided_functions {
            if !valid_id(function) {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::InvalidIdentifier,
                    function,
                ));
            }
            let Some(host_function) = catalog.function(function) else {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::UnknownFunction,
                    function,
                ));
            };
            if host_function.owner_format_id != format.format_id {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::FunctionOwnerMismatch,
                    function,
                ));
            }
            if !provided_functions.insert(function.clone()) {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::DuplicateFunctionOwner,
                    function,
                ));
            }
        }
        let recognition_selected =
            selected_functions.contains(&host_format.recognition_function_id);
        let mut unselected_rule_count = 0usize;
        let mut unselected_magic_bytes = 0usize;
        let (rule_count, magic_count) = if recognition_selected {
            (&mut recognition_rule_count, &mut magic_bytes)
        } else {
            (&mut unselected_rule_count, &mut unselected_magic_bytes)
        };
        let recognizers = compile_recognizers(format, rule_count, magic_count)?;
        compiled_by_format.insert(format.format_id.clone(), recognizers);
        formats.push(AdmittedFormat {
            format_id: format.format_id.clone(),
            package_id: manifest.package_id.clone(),
            provider: provider.clone(),
            source_modes: modes.into_iter().collect(),
            provided_function_ids: format.provided_functions.clone(),
            selected_function_ids: format
                .provided_functions
                .iter()
                .filter(|function_id| selected_functions.contains(*function_id))
                .cloned()
                .collect(),
        });
    }

    for build_group in build_groups {
        if !format_ids.contains(&build_group.format_id) {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::InvalidBuildGroup,
                format!("{}:{:?}", build_group.format_id, build_group.kind),
            ));
        }
    }
    for function in &provided_functions {
        let host_function = catalog
            .function(function)
            .expect("provided function was checked");
        let required_group = CoarseBuildGroup {
            format_id: host_function.owner_format_id.clone(),
            kind: host_function.build_group,
        };
        if !build_group_set.contains(&required_group) {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::MissingBuildGroup,
                function,
            ));
        }
        if host_function
            .uses
            .iter()
            .any(|role| !compiled_private_role_set.contains(role))
        {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::MissingPrivateRole,
                function,
            ));
        }
    }
    for function in &selected_functions {
        if !provided_functions.contains(function) {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::FunctionNotProvided,
                function,
            ));
        }
        let host_function = catalog
            .function(function)
            .expect("provided function was checked");
        if host_function.build_group != CoarseBuildGroupKind::Generate
            && formats
                .iter()
                .find(|format| format.format_id == host_function.owner_format_id)
                .is_none_or(|format| format.source_modes.is_empty())
        {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::InvalidSourceMode,
                function,
            ));
        }
        let required_group = CoarseBuildGroup {
            format_id: host_function.owner_format_id.clone(),
            kind: host_function.build_group,
        };
        if !build_group_set.contains(&required_group) {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::MissingBuildGroup,
                function,
            ));
        }
        let artifacts = manifest
            .artifact_files
            .iter()
            .map(|artifact| (artifact.artifact_id.as_str(), artifact.role))
            .collect::<BTreeMap<_, _>>();
        if host_function
            .required_artifacts
            .iter()
            .any(|required| artifacts.get(required.artifact_id.as_str()) != Some(&required.role))
        {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::MissingRequiredArtifact,
                function,
            ));
        }
    }

    for format in &manifest.formats {
        let recognition_selected = selected_functions.contains(
            &catalog
                .format(&format.format_id)
                .expect("format was checked")
                .recognition_function_id,
        );
        if recognition_selected && format.recognizers.is_empty() {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::MissingRecognitionRule,
                &format.format_id,
            ));
        }
    }
    let recognitions = formats
        .iter()
        .filter_map(|format| {
            let host_format = catalog.format(&format.format_id).unwrap();
            selected_functions
                .contains(&host_format.recognition_function_id)
                .then(|| CompiledFormatRecognition {
                    format_id: format.format_id.clone(),
                    source_modes: format.source_modes.clone(),
                    recognizers: compiled_by_format.remove(&format.format_id).unwrap(),
                })
        })
        .collect();

    Ok(AdmittedPackage {
        package_id: manifest.package_id.clone(),
        provider,
        provider_key,
        artifact: selected.expected_artifact.clone(),
        build_groups: build_group_set.into_iter().collect(),
        compiled_private_roles: compiled_private_role_set.into_iter().cloned().collect(),
        formats,
        provided_functions,
        selected_functions,
        recognitions,
        verified_worker: None,
        recognition_rule_count,
        recognition_magic_bytes: magic_bytes,
    })
}

fn validate_provider<'a>(
    manifest: &'a FormatPackageManifestV1,
    catalog: &HostCatalog,
) -> Result<ValidatedProvider<'a>, StartupAdmissionDiagnostic> {
    match &manifest.provider {
        FormatProviderV1::EmbeddedMigration {
            embedded_revision,
            build_groups,
            compiled_private_roles,
        } => {
            let Some(compiled) = catalog.embedded_provider(embedded_revision) else {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::EmbeddedRevisionMismatch,
                    embedded_revision,
                ));
            };
            if build_groups.is_empty() || build_groups.len() > MAX_BUILD_GROUPS_PER_PROVIDER {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::InvalidBuildGroup,
                    &manifest.package_id,
                ));
            }
            if manifest
                .artifact_files
                .iter()
                .any(|artifact| artifact.role == ArtifactFileRole::Worker)
            {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::InvalidManifest,
                    &manifest.package_id,
                ));
            }
            let manifest_build_groups = build_groups.iter().cloned().collect::<BTreeSet<_>>();
            let compiled_build_groups = compiled
                .build_groups
                .iter()
                .cloned()
                .collect::<BTreeSet<_>>();
            if manifest_build_groups.len() != build_groups.len()
                || compiled_build_groups.len() != compiled.build_groups.len()
                || manifest_build_groups != compiled_build_groups
                || manifest.formats.len() != compiled.formats.len()
                || compiled_private_roles != &compiled.compiled_private_roles
            {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::EmbeddedRevisionMismatch,
                    embedded_revision,
                ));
            }
            for format in &manifest.formats {
                let Some(compiled_format) = compiled
                    .formats
                    .iter()
                    .find(|candidate| candidate.format_id == format.format_id)
                else {
                    return Err(diagnostic(
                        StartupAdmissionDiagnosticCode::EmbeddedRevisionMismatch,
                        embedded_revision,
                    ));
                };
                let manifest_functions = format
                    .provided_functions
                    .iter()
                    .cloned()
                    .collect::<BTreeSet<_>>();
                let compiled_functions = compiled_format
                    .provided_functions
                    .iter()
                    .cloned()
                    .collect::<BTreeSet<_>>();
                let manifest_modes = format.source_modes.iter().copied().collect::<BTreeSet<_>>();
                let compiled_modes = compiled_format
                    .source_modes
                    .iter()
                    .copied()
                    .collect::<BTreeSet<_>>();
                if format.frontend_contract_sha256 != compiled_format.frontend_contract_sha256
                    || manifest_functions.len() != format.provided_functions.len()
                    || compiled_functions.len() != compiled_format.provided_functions.len()
                    || manifest_functions != compiled_functions
                    || manifest_modes.len() != format.source_modes.len()
                    || compiled_modes.len() != compiled_format.source_modes.len()
                    || manifest_modes != compiled_modes
                    || format.recognizers != compiled_format.recognizers
                {
                    return Err(diagnostic(
                        StartupAdmissionDiagnosticCode::EmbeddedRevisionMismatch,
                        embedded_revision,
                    ));
                }
            }
            Ok(ValidatedProvider {
                provider: AdmittedProvider::EmbeddedMigration {
                    embedded_revision: embedded_revision.clone(),
                },
                key: ProviderKey::Embedded(embedded_revision.clone()),
                build_groups,
                compiled_private_roles,
            })
        }
        FormatProviderV1::WorkerGroup {
            worker_group_id,
            build_groups,
            compiled_private_roles,
            executable_path,
        } => {
            if !valid_id(worker_group_id) {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::InvalidIdentifier,
                    worker_group_id,
                ));
            }
            if !valid_relative_path(executable_path) {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::InvalidArtifactPath,
                    executable_path,
                ));
            }
            if build_groups.is_empty() || build_groups.len() > MAX_BUILD_GROUPS_PER_PROVIDER {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::InvalidBuildGroup,
                    worker_group_id,
                ));
            }
            let worker_files = manifest
                .artifact_files
                .iter()
                .filter(|artifact| artifact.role == ArtifactFileRole::Worker)
                .collect::<Vec<_>>();
            if worker_files.len() != 1 || worker_files[0].path != *executable_path {
                return Err(diagnostic(
                    StartupAdmissionDiagnosticCode::MissingWorkerArtifact,
                    worker_group_id,
                ));
            }
            Ok(ValidatedProvider {
                provider: AdmittedProvider::WorkerGroup {
                    worker_group_id: worker_group_id.clone(),
                },
                key: ProviderKey::Worker(worker_group_id.clone()),
                build_groups,
                compiled_private_roles,
            })
        }
    }
}

fn compile_recognizers(
    format: &prisena_format_plugin_contract::FormatContributionV1,
    total_rules: &mut usize,
    total_magic_bytes: &mut usize,
) -> Result<Vec<CompiledRecognizer>, StartupAdmissionDiagnostic> {
    if format.recognizers.len() > MAX_RECOGNIZERS_PER_FORMAT {
        return Err(diagnostic(
            StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded,
            &format.format_id,
        ));
    }
    let mut compiled = Vec::new();
    for recognizer in &format.recognizers {
        if recognizer.all.is_empty() || recognizer.all.len() > MAX_RULES_PER_RECOGNIZER {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded,
                &format.format_id,
            ));
        }
        *total_rules += recognizer.all.len();
        if *total_rules > MAX_RECOGNITION_RULES_PER_INVENTORY {
            return Err(diagnostic(
                StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded,
                &format.format_id,
            ));
        }
        let mut rules = Vec::new();
        for rule in &recognizer.all {
            rules.push(compile_rule(
                recognizer.candidate_kind,
                rule,
                total_magic_bytes,
                &format.format_id,
            )?);
        }
        compiled.push(CompiledRecognizer {
            candidate_kind: recognizer.candidate_kind,
            rules,
        });
    }
    Ok(compiled)
}

fn compile_rule(
    candidate_kind: RecognitionCandidateKind,
    rule: &RecognitionRuleV1,
    total_magic_bytes: &mut usize,
    format_id: &str,
) -> Result<CompiledRule, StartupAdmissionDiagnostic> {
    let invalid = || {
        diagnostic(
            StartupAdmissionDiagnosticCode::InvalidRecognitionRule,
            format_id,
        )
    };
    match rule {
        RecognitionRuleV1::Extension { extension }
            if candidate_kind == RecognitionCandidateKind::File && valid_extension(extension) =>
        {
            Ok(CompiledRule::Extension {
                extension: extension.clone(),
            })
        }
        RecognitionRuleV1::StartMagic { offset, bytes_hex }
            if candidate_kind == RecognitionCandidateKind::File && *offset <= MAX_MAGIC_OFFSET =>
        {
            let bytes = decode_magic(bytes_hex, total_magic_bytes)
                .map_err(|code| diagnostic(code, format_id))?;
            Ok(CompiledRule::StartMagic {
                offset: *offset,
                bytes,
            })
        }
        RecognitionRuleV1::EndMagic {
            offset_from_end,
            bytes_hex,
        } if candidate_kind == RecognitionCandidateKind::File
            && *offset_from_end <= MAX_MAGIC_OFFSET =>
        {
            let bytes = decode_magic(bytes_hex, total_magic_bytes)
                .map_err(|code| diagnostic(code, format_id))?;
            Ok(CompiledRule::EndMagic {
                offset_from_end: *offset_from_end,
                bytes,
            })
        }
        RecognitionRuleV1::DirectoryMarker { path, marker_kind }
            if candidate_kind == RecognitionCandidateKind::Directory
                && valid_relative_path(path) =>
        {
            Ok(CompiledRule::DirectoryMarker {
                path: path.clone(),
                marker_kind: *marker_kind,
            })
        }
        RecognitionRuleV1::DirectoryEntryName {
            directory_path,
            entry_kind,
            prefix,
            suffix,
            body,
        } if candidate_kind == RecognitionCandidateKind::Directory
            && valid_relative_path(directory_path)
            && valid_entry_fragment(prefix)
            && valid_entry_fragment(suffix)
            && prefix.len() + suffix.len() <= crate::MAX_ENTRY_NAME_AFFIX_BYTES =>
        {
            Ok(CompiledRule::DirectoryEntryName {
                directory_path: directory_path.clone(),
                entry_kind: *entry_kind,
                prefix: prefix.clone(),
                suffix: suffix.clone(),
                body: *body,
            })
        }
        _ => Err(invalid()),
    }
}

fn decode_magic(value: &str, total: &mut usize) -> Result<Vec<u8>, StartupAdmissionDiagnosticCode> {
    let bytes = decode_hex(value).ok_or(StartupAdmissionDiagnosticCode::InvalidRecognitionRule)?;
    if bytes.is_empty() || bytes.len() > MAX_MAGIC_PATTERN_BYTES {
        return Err(StartupAdmissionDiagnosticCode::InvalidRecognitionRule);
    }
    *total = total
        .checked_add(bytes.len())
        .ok_or(StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded)?;
    if *total > MAX_RECOGNITION_BYTES_PER_CANDIDATE {
        return Err(StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded);
    }
    Ok(bytes)
}

fn valid_entry_fragment(value: &str) -> bool {
    value.len() <= crate::MAX_ENTRY_NAME_FRAGMENT_BYTES
        && value.is_ascii()
        && !value.contains('/')
        && !value.contains('\\')
        && !value.contains('\0')
}

fn validate_global(
    packages: &[AdmittedPackage],
    catalog: &HostCatalog,
    diagnostics: &mut Vec<StartupAdmissionDiagnostic>,
) {
    let mut total_recognition_rules = 0usize;
    let mut total_magic_bytes = 0usize;
    let mut package_ids = BTreeSet::new();
    let mut worker_ids = BTreeSet::new();
    let mut inspection_owners = BTreeMap::new();
    let mut function_owners = BTreeMap::new();
    let mut selected = BTreeMap::new();
    for package in packages {
        total_recognition_rules =
            total_recognition_rules.saturating_add(package.recognition_rule_count);
        total_magic_bytes = total_magic_bytes.saturating_add(package.recognition_magic_bytes);
        if !package_ids.insert(package.package_id.clone()) {
            push_diagnostic(
                diagnostics,
                StartupAdmissionDiagnosticCode::DuplicatePackage,
                &package.package_id,
            );
        }
        if let ProviderKey::Worker(worker) = &package.provider_key
            && !worker_ids.insert(worker.clone())
        {
            push_diagnostic(
                diagnostics,
                StartupAdmissionDiagnosticCode::DuplicateWorkerGroup,
                worker,
            );
        }
        for target in package_inspection_targets(package) {
            if inspection_owners
                .insert(target, package.provider_key.clone())
                .is_some()
            {
                push_diagnostic(
                    diagnostics,
                    StartupAdmissionDiagnosticCode::DuplicateFormatOwner,
                    inspection_target_subject(target),
                );
            }
        }
        for function in &package.provided_functions {
            if function_owners
                .insert(function.clone(), package.provider_key.clone())
                .is_some()
                && catalog.function(function).is_none_or(|definition| {
                    definition.build_group
                        != prisena_format_plugin_contract::CoarseBuildGroupKind::Query
                })
            {
                push_diagnostic(
                    diagnostics,
                    StartupAdmissionDiagnosticCode::DuplicateFunctionOwner,
                    function,
                );
            }
        }
        for function in &package.selected_functions {
            selected.insert(function.clone(), package.provider_key.clone());
        }
    }
    if total_recognition_rules > MAX_RECOGNITION_RULES_PER_INVENTORY
        || total_magic_bytes > MAX_RECOGNITION_BYTES_PER_CANDIDATE
    {
        push_diagnostic(
            diagnostics,
            StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded,
            "recognition",
        );
    }
    for (function, provider) in &selected {
        let definition = catalog
            .function(function)
            .expect("selected functions are known");
        for requirement in &definition.requires {
            let Some(requirement_provider) = selected.get(requirement) else {
                push_diagnostic(
                    diagnostics,
                    StartupAdmissionDiagnosticCode::IncompleteFunctionClosure,
                    function,
                );
                continue;
            };
            if requirement_provider != provider {
                push_diagnostic(
                    diagnostics,
                    StartupAdmissionDiagnosticCode::CrossProviderRequirement,
                    function,
                );
            }
        }
    }
}

fn package_inspection_targets(
    package: &AdmittedPackage,
) -> Vec<prisena_format_plugin_contract::InspectionTargetKindV1> {
    if let Some(catalog) = package
        .verified_worker
        .as_ref()
        .and_then(|worker| worker.operation_catalog.as_ref())
    {
        return catalog.inspection_target_kinds.clone();
    }
    package
        .formats
        .iter()
        .filter_map(|format| inspection_target_for_format(&format.format_id))
        .collect()
}

fn inspection_target_for_format(
    format_id: &str,
) -> Option<prisena_format_plugin_contract::InspectionTargetKindV1> {
    use prisena_format_plugin_contract::InspectionTargetKindV1::*;
    Some(match format_id {
        "parquet" => ParquetFile,
        "orc" => OrcFile,
        "avro" => AvroFile,
        "csv" => CsvFile,
        "paimon" => PaimonTable,
        "iceberg" => IcebergTable,
        "delta" => DeltaTable,
        "hudi" => HudiTable,
        _ => return None,
    })
}

fn inspection_target_subject(
    target: prisena_format_plugin_contract::InspectionTargetKindV1,
) -> &'static str {
    use prisena_format_plugin_contract::InspectionTargetKindV1::*;
    match target {
        ParquetFile => "parquet-file",
        OrcFile => "orc-file",
        AvroFile => "avro-file",
        CsvFile => "csv-file",
        PaimonTable => "paimon-table",
        IcebergTable => "iceberg-table",
        DeltaTable => "delta-table",
        HudiTable => "hudi-table",
    }
}

pub(crate) fn ready(
    packages: Vec<AdmittedPackage>,
    provider: &impl InventoryProvider,
    catalog: &HostCatalog,
    resource_root: SecureDirectory,
) -> AdmissionOutcome {
    let selected = packages
        .iter()
        .flat_map(|package| package.selected_functions.iter().cloned())
        .collect::<BTreeSet<_>>();
    let functions = catalog
        .functions()
        .map(|function| FormatFunctionDecision {
            function_id: function.function_id.clone(),
            owner_format_id: function.owner_format_id.clone(),
            decision: if selected.contains(&function.function_id) {
                FormatFunctionDecisionKind::Available
            } else {
                FormatFunctionDecisionKind::NotSelected
            },
        })
        .collect();
    let mut formats = BTreeMap::new();
    let mut worker_groups = BTreeMap::new();
    let mut verified_workers = BTreeMap::new();
    let mut recognitions = Vec::new();
    for mut package in packages {
        let inspection_formats = package_inspection_targets(&package)
            .into_iter()
            .map(inspection_format_id)
            .collect::<BTreeSet<_>>();
        let mut format_ids = package
            .formats
            .iter()
            .map(|format| format.format_id.clone())
            .collect::<Vec<_>>();
        format_ids.sort();
        if let AdmittedProvider::WorkerGroup { worker_group_id } = &package.provider {
            worker_groups.insert(
                worker_group_id.clone(),
                AdmittedWorkerGroup {
                    worker_group_id: worker_group_id.clone(),
                    package_id: package.package_id.clone(),
                    artifact: package.artifact.clone(),
                    format_ids,
                    provided_function_ids: package.provided_functions.iter().cloned().collect(),
                    selected_function_ids: package.selected_functions.iter().cloned().collect(),
                    compiled_private_roles: package.compiled_private_roles.clone(),
                    build_groups: package.build_groups.clone(),
                },
            );
            verified_workers.insert(
                worker_group_id.clone(),
                package
                    .verified_worker
                    .take()
                    .expect("admitted worker group retains its verified descriptor"),
            );
        }
        for format in package.formats {
            if inspection_formats.contains(format.format_id.as_str()) {
                formats.insert(format.format_id.clone(), format);
            }
        }
        recognitions.extend(
            package
                .recognitions
                .into_iter()
                .filter(|recognition| inspection_formats.contains(recognition.format_id.as_str())),
        );
    }
    recognitions.sort_by(|left, right| left.format_id.cmp(&right.format_id));
    let verified = ReadyInventory {
        startup: StartupAdmissionEnvelope {
            startup_contract: provider.expected_startup_contract().clone(),
            function_catalog_sha256: provider.expected_function_catalog_sha256().clone(),
            functions,
        },
        formats,
        worker_groups,
        verified_workers,
        recognitions,
        _resource_root: resource_root,
    };
    if verified.worker_groups.is_empty() {
        AdmissionOutcome::Ready(verified)
    } else {
        AdmissionOutcome::PendingWorkers(PendingWorkerInventory { verified })
    }
}

fn inspection_format_id(
    target: prisena_format_plugin_contract::InspectionTargetKindV1,
) -> &'static str {
    use prisena_format_plugin_contract::InspectionTargetKindV1::*;
    match target {
        ParquetFile => "parquet",
        OrcFile => "orc",
        AvroFile => "avro",
        CsvFile => "csv",
        PaimonTable => "paimon",
        IcebergTable => "iceberg",
        DeltaTable => "delta",
        HudiTable => "hudi",
    }
}

fn blocked(diagnostics: Vec<StartupAdmissionDiagnostic>) -> AdmissionOutcome {
    AdmissionOutcome::Blocked(BlockedInventory { diagnostics })
}

fn push_diagnostic(
    diagnostics: &mut Vec<StartupAdmissionDiagnostic>,
    code: StartupAdmissionDiagnosticCode,
    subject: impl Into<String>,
) {
    if diagnostics.len() < MAX_DIAGNOSTICS {
        diagnostics.push(diagnostic(code, subject));
    }
}

fn push_existing(
    diagnostics: &mut Vec<StartupAdmissionDiagnostic>,
    value: StartupAdmissionDiagnostic,
) {
    if diagnostics.len() < MAX_DIAGNOSTICS {
        diagnostics.push(value);
    }
}

fn valid_startup_contract_identity(identity: &StartupContractIdentity) -> bool {
    valid_id(&identity.startup_contract_version)
        && valid_digest(&identity.startup_contract_digest_sha256)
}

fn valid_artifact_identity(identity: &ArtifactIdentity) -> bool {
    valid_digest(&identity.manifest_sha256) && valid_digest(&identity.content_sha256)
}

fn sha256(bytes: &[u8]) -> Sha256Digest {
    hex_digest(&Sha256::digest(bytes))
}

pub(crate) fn inventory_fs_code(kind: FsErrorKind) -> StartupAdmissionDiagnosticCode {
    match kind {
        FsErrorKind::Symlink => StartupAdmissionDiagnosticCode::InventorySymlink,
        FsErrorKind::TooLarge => StartupAdmissionDiagnosticCode::InventoryTooLarge,
        FsErrorKind::Changed => StartupAdmissionDiagnosticCode::InventoryChanged,
        FsErrorKind::InvalidRoot
        | FsErrorKind::Unavailable
        | FsErrorKind::WrongType
        | FsErrorKind::Io => StartupAdmissionDiagnosticCode::InventoryUnavailable,
    }
}

fn manifest_fs_code(kind: FsErrorKind) -> StartupAdmissionDiagnosticCode {
    match kind {
        FsErrorKind::Symlink => StartupAdmissionDiagnosticCode::ManifestSymlink,
        FsErrorKind::TooLarge => StartupAdmissionDiagnosticCode::ManifestTooLarge,
        FsErrorKind::Changed => StartupAdmissionDiagnosticCode::ManifestChanged,
        FsErrorKind::InvalidRoot
        | FsErrorKind::Unavailable
        | FsErrorKind::WrongType
        | FsErrorKind::Io => StartupAdmissionDiagnosticCode::ManifestUnavailable,
    }
}

fn artifact_fs_diagnostic(error: FsError, subject: &str) -> StartupAdmissionDiagnostic {
    let code = match error.kind {
        FsErrorKind::Symlink => StartupAdmissionDiagnosticCode::ArtifactSymlink,
        FsErrorKind::TooLarge => StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded,
        FsErrorKind::WrongType => StartupAdmissionDiagnosticCode::ArtifactTypeMismatch,
        FsErrorKind::Changed => StartupAdmissionDiagnosticCode::ArtifactIdentityMismatch,
        FsErrorKind::InvalidRoot | FsErrorKind::Unavailable | FsErrorKind::Io => {
            StartupAdmissionDiagnosticCode::ArtifactUnavailable
        }
    };
    diagnostic(code, subject)
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;
    use std::fs;
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};

    use prisena_format_plugin_contract::{
        ArtifactFileDeclarationV1, ArtifactFileRole, CoarseBuildGroupKind, DirectoryEntryBody,
        DirectoryMarkerKind, FormatContributionV1, FormatProviderV1, PluginInventoryV1,
        RecognitionCandidateKind, RecognitionRuleV1, RecognizerDeclarationV1, RequiredArtifactV1,
        SelectedPackageV1, managed_function_catalog_v1, managed_startup_contract_identity_v1,
    };

    use crate::MAX_DIRECTORY_ENTRIES_PER_CANDIDATE;
    use crate::{EmbeddedFormatDefinition, EmbeddedProviderDefinition};

    use super::*;

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);
    const EMBEDDED_REVISION: &str = "embedded.main.v1";

    struct TempTree {
        root: PathBuf,
    }

    impl TempTree {
        fn new(label: &str) -> Self {
            let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!(
                "prisena-format-plugin-host-{}-{label}-{serial}",
                std::process::id()
            ));
            fs::create_dir_all(&root).unwrap();
            Self { root }
        }

        fn write(&self, relative: &str, bytes: impl AsRef<[u8]>) {
            let path = self.root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }

        fn worker_manifest(&self, package: &str, worker: &str) -> FormatPackageManifestV1 {
            let worker_path = format!("packages/{package}/{worker}");
            let worker_bytes = format!("worker:{package}:{worker}").into_bytes();
            self.write(&worker_path, &worker_bytes);
            fs::set_permissions(
                self.root.join(&worker_path),
                fs::Permissions::from_mode(0o700),
            )
            .unwrap();
            let catalog = catalog();
            let parquet = catalog.format("parquet").unwrap();
            let paimon = catalog.format("paimon").unwrap();
            FormatPackageManifestV1 {
                schema_version: PACKAGE_SCHEMA_V1.into(),
                package_id: package.into(),
                startup_contract: managed_startup_contract_identity_v1(&test_platform()),
                platform: test_platform(),
                provider: FormatProviderV1::WorkerGroup {
                    worker_group_id: format!("{package}.worker"),
                    build_groups: vec![
                        build_group("parquet", CoarseBuildGroupKind::Inspect),
                        build_group("paimon", CoarseBuildGroupKind::Inspect),
                    ],
                    compiled_private_roles: vec![
                        "parquet.recognizer".into(),
                        "paimon.recognizer".into(),
                    ],
                    executable_path: worker_path.clone(),
                },
                artifact_files: vec![ArtifactFileDeclarationV1 {
                    artifact_id: "worker.main".into(),
                    role: ArtifactFileRole::Worker,
                    path: worker_path,
                    bytes: worker_bytes.len().to_string(),
                    unix_mode: "0700".into(),
                    sha256: sha256(&worker_bytes),
                }],
                formats: vec![
                    FormatContributionV1 {
                        format_id: "parquet".into(),
                        frontend_contract_sha256: parquet.frontend_contract_sha256.clone(),
                        provided_functions: vec!["parquet.recognize".into()],
                        source_modes: vec![SourceMode::LocalFd, SourceMode::RemoteProxy],
                        recognizers: vec![RecognizerDeclarationV1 {
                            candidate_kind: RecognitionCandidateKind::File,
                            all: vec![
                                RecognitionRuleV1::Extension {
                                    extension: ".parquet".into(),
                                },
                                RecognitionRuleV1::StartMagic {
                                    offset: 0,
                                    bytes_hex: "50415231".into(),
                                },
                                RecognitionRuleV1::EndMagic {
                                    offset_from_end: 0,
                                    bytes_hex: "50415231".into(),
                                },
                            ],
                        }],
                    },
                    FormatContributionV1 {
                        format_id: "paimon".into(),
                        frontend_contract_sha256: paimon.frontend_contract_sha256.clone(),
                        provided_functions: vec!["paimon.recognize".into()],
                        source_modes: vec![SourceMode::LocalFd, SourceMode::RemoteProxy],
                        recognizers: vec![RecognizerDeclarationV1 {
                            candidate_kind: RecognitionCandidateKind::Directory,
                            all: vec![RecognitionRuleV1::DirectoryEntryName {
                                directory_path: "schema".into(),
                                entry_kind: DirectoryMarkerKind::File,
                                prefix: "schema-".into(),
                                suffix: "".into(),
                                body: DirectoryEntryBody::Decimal,
                            }],
                        }],
                    },
                ],
            }
        }

        fn embedded_manifest(&self, package: &str, revision: &str) -> FormatPackageManifestV1 {
            let catalog = catalog();
            let parquet = catalog.format("parquet").unwrap();
            FormatPackageManifestV1 {
                schema_version: PACKAGE_SCHEMA_V1.into(),
                package_id: package.into(),
                startup_contract: managed_startup_contract_identity_v1(&test_platform()),
                platform: test_platform(),
                provider: FormatProviderV1::EmbeddedMigration {
                    embedded_revision: revision.into(),
                    build_groups: vec![build_group("parquet", CoarseBuildGroupKind::Inspect)],
                    compiled_private_roles: vec!["parquet.recognizer".into()],
                },
                artifact_files: Vec::new(),
                formats: vec![FormatContributionV1 {
                    format_id: "parquet".into(),
                    frontend_contract_sha256: parquet.frontend_contract_sha256.clone(),
                    provided_functions: vec!["parquet.recognize".into()],
                    source_modes: vec![SourceMode::LocalFd],
                    recognizers: vec![RecognizerDeclarationV1 {
                        candidate_kind: RecognitionCandidateKind::File,
                        all: vec![RecognitionRuleV1::Extension {
                            extension: ".parquet".into(),
                        }],
                    }],
                }],
            }
        }

        fn install(
            &self,
            manifests: Vec<(String, FormatPackageManifestV1, Vec<String>)>,
        ) -> ExplicitInventoryProvider {
            let catalog = catalog();
            self.install_for_catalog(manifests, &catalog)
        }

        fn install_for_catalog(
            &self,
            manifests: Vec<(String, FormatPackageManifestV1, Vec<String>)>,
            catalog: &HostCatalog,
        ) -> ExplicitInventoryProvider {
            let root = SecureDirectory::open_root(&self.root).unwrap();
            let mut packages = Vec::new();
            for (manifest_path, manifest, selected_functions) in manifests {
                let content_sha256 = validate_artifacts(&root, &manifest, &manifest_path)
                    .unwrap()
                    .content_sha256;
                let bytes = serde_json::to_vec(&manifest).unwrap();
                self.write(&manifest_path, &bytes);
                packages.push(SelectedPackageV1 {
                    entry_id: manifest.package_id.clone(),
                    display_name: manifest.package_id.clone(),
                    launch_policy: prisena_format_plugin_contract::WorkerLaunchPolicyV1::Eager,
                    manifest_path,
                    expected_artifact: ArtifactIdentity {
                        manifest_sha256: sha256(&bytes),
                        content_sha256,
                    },
                    selected_functions,
                    expected_worker: None,
                });
            }
            let inventory = PluginInventoryV1 {
                schema_version: INVENTORY_SCHEMA_V1.into(),
                startup_contract: managed_startup_contract_identity_v1(&test_platform()),
                function_catalog_sha256: catalog.sha256().clone(),
                packages,
            };
            self.write("inventory.json", serde_json::to_vec(&inventory).unwrap());
            test_provider(&self.root, catalog)
        }

        fn install_without_artifact_preflight(
            &self,
            manifest_path: &str,
            manifest: &FormatPackageManifestV1,
            selected_functions: Vec<String>,
        ) -> ExplicitInventoryProvider {
            let bytes = serde_json::to_vec(manifest).unwrap();
            self.write(manifest_path, &bytes);
            let catalog = catalog();
            let inventory = PluginInventoryV1 {
                schema_version: INVENTORY_SCHEMA_V1.into(),
                startup_contract: managed_startup_contract_identity_v1(&test_platform()),
                function_catalog_sha256: catalog.sha256().clone(),
                packages: vec![SelectedPackageV1 {
                    entry_id: manifest.package_id.clone(),
                    display_name: manifest.package_id.clone(),
                    launch_policy: prisena_format_plugin_contract::WorkerLaunchPolicyV1::Eager,
                    manifest_path: manifest_path.into(),
                    expected_artifact: ArtifactIdentity {
                        manifest_sha256: sha256(&bytes),
                        content_sha256: Sha256Digest("0".repeat(64)),
                    },
                    selected_functions,
                    expected_worker: None,
                }],
            };
            self.write("inventory.json", serde_json::to_vec(&inventory).unwrap());
            test_provider(&self.root, &catalog)
        }

        fn inventory(&self) -> PluginInventoryV1 {
            serde_json::from_slice(&fs::read(self.root.join("inventory.json")).unwrap()).unwrap()
        }

        fn rewrite_inventory(&self, inventory: &PluginInventoryV1) {
            self.write("inventory.json", serde_json::to_vec(inventory).unwrap());
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn build_group(format_id: &str, kind: CoarseBuildGroupKind) -> CoarseBuildGroup {
        CoarseBuildGroup {
            format_id: format_id.into(),
            kind,
        }
    }

    fn test_platform() -> PlatformIdentity {
        PlatformIdentity {
            operating_system: "macos".into(),
            architecture: "aarch64".into(),
        }
    }

    fn test_provider(root: &Path, catalog: &HostCatalog) -> ExplicitInventoryProvider {
        ExplicitInventoryProvider::new(
            root.to_path_buf(),
            "inventory.json".into(),
            managed_startup_contract_identity_v1(&test_platform()),
            catalog.sha256().clone(),
            test_platform(),
        )
    }

    fn catalog() -> HostCatalog {
        HostCatalog::managed([embedded_definition()]).unwrap()
    }

    fn embedded_definition() -> EmbeddedProviderDefinition {
        let declaration = managed_function_catalog_v1();
        let parquet = declaration
            .formats
            .into_iter()
            .find(|format| format.format_id == "parquet")
            .unwrap();
        EmbeddedProviderDefinition {
            embedded_revision: EMBEDDED_REVISION.into(),
            build_groups: vec![build_group("parquet", CoarseBuildGroupKind::Inspect)],
            compiled_private_roles: vec!["parquet.recognizer".into()],
            formats: vec![EmbeddedFormatDefinition {
                format_id: "parquet".into(),
                frontend_contract_sha256: parquet.frontend_contract_sha256,
                provided_functions: vec!["parquet.recognize".into()],
                source_modes: vec![SourceMode::LocalFd],
                recognizers: vec![RecognizerDeclarationV1 {
                    candidate_kind: RecognitionCandidateKind::File,
                    all: vec![RecognitionRuleV1::Extension {
                        extension: ".parquet".into(),
                    }],
                }],
            }],
        }
    }

    fn assert_blocked(outcome: AdmissionOutcome, code: StartupAdmissionDiagnosticCode) {
        let AdmissionOutcome::Blocked(blocked) = outcome else {
            panic!("expected blocked inventory");
        };
        assert!(
            blocked.diagnostics.iter().any(|value| value.code == code),
            "missing {code:?} in {:?}",
            blocked.diagnostics
        );
        assert!(matches!(
            blocked.presentation(),
            StartupAdmissionState::Blocked { .. }
        ));
    }

    /// Exposes already-validated host recognition rules only to focused unit
    /// tests. This does not simulate or prove the supervisor Hello transition.
    fn recognition_ready_from_pending_for_test(outcome: AdmissionOutcome) -> ReadyInventory {
        let AdmissionOutcome::PendingWorkers(pending) = outcome else {
            panic!("expected verified worker inventory");
        };
        pending.verified
    }

    #[test]
    fn admits_one_multi_format_worker_group_atomically() {
        let tree = TempTree::new("valid-worker");
        let mut manifest = tree.worker_manifest("core.formats", "worker");
        let FormatProviderV1::WorkerGroup {
            compiled_private_roles,
            build_groups,
            ..
        } = &mut manifest.provider
        else {
            unreachable!();
        };
        compiled_private_roles.extend(["zeta.private".into(), "alpha.private".into()]);
        build_groups.reverse();
        let provider = tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into(), "paimon.recognize".into()],
        )]);
        let outcome = admit_inventory(&provider, &catalog());
        let AdmissionOutcome::PendingWorkers(mut pending) = outcome else {
            panic!("worker inventory must wait for startup Hello");
        };
        assert_eq!(pending.worker_groups().count(), 1);
        let launch = pending
            .prepare_worker_launch("core.formats.worker")
            .unwrap();
        assert!(launch.descriptor.metadata().unwrap().is_file());
        let descriptor_flags = unsafe { libc::fcntl(launch.descriptor.as_raw_fd(), libc::F_GETFD) };
        assert_ne!(descriptor_flags & libc::FD_CLOEXEC, 0);
        assert_eq!(launch.worker_group_id, "core.formats.worker");
        assert_eq!(launch.format_ids, vec!["paimon", "parquet"]);
        assert_eq!(launch.provided_function_ids.len(), 2);
        assert_eq!(launch.selected_function_ids.len(), 2);
        assert_eq!(
            launch.compiled_private_roles,
            vec![
                "alpha.private",
                "paimon.recognizer",
                "parquet.recognizer",
                "zeta.private",
            ]
        );
        assert_eq!(
            launch
                .build_groups
                .iter()
                .map(|group| group.format_id.as_str())
                .collect::<Vec<_>>(),
            vec!["paimon", "parquet"]
        );
        assert_eq!(
            launch.executable_relative_path,
            "packages/core.formats/worker"
        );
        assert_eq!(
            launch.startup_contract,
            managed_startup_contract_identity_v1(&test_platform())
        );
        assert_eq!(launch.function_catalog_sha256, catalog().sha256().clone());
        assert_eq!(launch.artifact.manifest_sha256.0.len(), 64);
        let _verified_stamp = launch.verified_stamp;
        assert!(matches!(
            pending.prepare_worker_launch("core.formats.worker"),
            Err(PrepareWorkerLaunchError::UnknownOrAlreadyPrepared)
        ));
        let available = launch
            .selected_function_ids
            .iter()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        assert_eq!(
            available,
            BTreeSet::from(["paimon.recognize", "parquet.recognize"])
        );
    }

    #[test]
    fn empty_inventory_is_ready_with_every_known_function_not_selected() {
        let tree = TempTree::new("empty");
        let provider = tree.install(Vec::new());
        let AdmissionOutcome::Ready(ready) = admit_inventory(&provider, &catalog()) else {
            panic!("empty selection must be a valid shell-only snapshot");
        };
        assert_eq!(ready.formats().count(), 0);
        assert_eq!(ready.worker_groups().count(), 0);
        assert!(
            ready
                .startup_envelope()
                .functions
                .iter()
                .all(|function| function.decision == FormatFunctionDecisionKind::NotSelected)
        );
    }

    #[test]
    fn private_artifact_rebuild_only_needs_new_manifest_and_inventory_identity() {
        let tree = TempTree::new("private-rebuild");
        let first = tree.worker_manifest("core.formats", "worker");
        let provider = tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            first,
            vec!["parquet.recognize".into()],
        )]);
        assert!(matches!(
            admit_inventory(&provider, &catalog()),
            AdmissionOutcome::PendingWorkers(_)
        ));

        let mut rebuilt = tree.worker_manifest("core.formats", "worker");
        let new_bytes = b"private worker rebuild";
        tree.write("packages/core.formats/worker", new_bytes);
        rebuilt.artifact_files[0].bytes = new_bytes.len().to_string();
        rebuilt.artifact_files[0].sha256 = sha256(new_bytes);
        let provider = tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            rebuilt,
            vec!["parquet.recognize".into()],
        )]);
        assert!(matches!(
            admit_inventory(&provider, &catalog()),
            AdmissionOutcome::PendingWorkers(_)
        ));
    }

    #[test]
    fn embedded_migration_is_explicit_and_revision_exact() {
        let tree = TempTree::new("embedded");
        let valid = tree.embedded_manifest("embedded.parquet", EMBEDDED_REVISION);
        let provider = tree.install(vec![(
            "packages/embedded.parquet/manifest.json".into(),
            valid,
            vec!["parquet.recognize".into()],
        )]);
        let AdmissionOutcome::Ready(ready) = admit_inventory(&provider, &catalog()) else {
            panic!("compiled embedded revision was blocked");
        };
        assert_eq!(ready.worker_groups().count(), 0);
        assert!(matches!(
            ready.format("parquet").unwrap().provider,
            AdmittedProvider::EmbeddedMigration { .. }
        ));

        let invalid = tree.embedded_manifest("embedded.parquet", "embedded.other.v1");
        let provider = tree.install(vec![(
            "packages/embedded.parquet/manifest.json".into(),
            invalid,
            vec!["parquet.recognize".into()],
        )]);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::EmbeddedRevisionMismatch,
        );

        let mut forged_function = tree.embedded_manifest("embedded.parquet", EMBEDDED_REVISION);
        forged_function.formats[0]
            .provided_functions
            .push("parquet.open".into());
        let provider = tree.install(vec![(
            "packages/embedded.parquet/manifest.json".into(),
            forged_function,
            vec!["parquet.recognize".into()],
        )]);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::EmbeddedRevisionMismatch,
        );

        let mut forged_recognizer = tree.embedded_manifest("embedded.parquet", EMBEDDED_REVISION);
        forged_recognizer.formats[0].recognizers[0].all = vec![RecognitionRuleV1::Extension {
            extension: ".invented".into(),
        }];
        let provider = tree.install(vec![(
            "packages/embedded.parquet/manifest.json".into(),
            forged_recognizer,
            vec!["parquet.recognize".into()],
        )]);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::EmbeddedRevisionMismatch,
        );

        let mut forged_group = tree.embedded_manifest("embedded.parquet", EMBEDDED_REVISION);
        let FormatProviderV1::EmbeddedMigration { build_groups, .. } = &mut forged_group.provider
        else {
            unreachable!();
        };
        build_groups.push(build_group("parquet", CoarseBuildGroupKind::Query));
        let provider = tree.install(vec![(
            "packages/embedded.parquet/manifest.json".into(),
            forged_group,
            vec!["parquet.recognize".into()],
        )]);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::EmbeddedRevisionMismatch,
        );

        let mut forged_format = tree.embedded_manifest("embedded.parquet", EMBEDDED_REVISION);
        forged_format.formats.push(
            tree.worker_manifest("scratch.worker", "worker")
                .formats
                .remove(1),
        );
        let provider = tree.install(vec![(
            "packages/embedded.parquet/manifest.json".into(),
            forged_format,
            vec!["parquet.recognize".into()],
        )]);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::EmbeddedRevisionMismatch,
        );
    }

    #[test]
    fn rejects_tampered_manifest_and_artifact_bytes() {
        let tree = TempTree::new("tamper");
        let manifest = tree.worker_manifest("core.formats", "worker");
        let provider = tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into()],
        )]);
        tree.write("packages/core.formats/manifest.json", b"{}");
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::ManifestIdentityMismatch,
        );

        let manifest = tree.worker_manifest("core.formats", "worker");
        let provider = tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into()],
        )]);
        tree.write("packages/core.formats/worker", b"tampered worker");
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::ArtifactSizeMismatch,
        );
    }

    #[test]
    fn rejects_artifact_escape_case_collision_mode_change_and_fifo_without_blocking() {
        let escape_tree = TempTree::new("artifact-escape");
        let mut escaped = escape_tree.worker_manifest("core.formats", "worker");
        let bytes = b"sibling worker";
        escape_tree.write("packages/sibling/worker", bytes);
        fs::set_permissions(
            escape_tree.root.join("packages/sibling/worker"),
            fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        escaped.artifact_files[0].path = "packages/sibling/worker".into();
        escaped.artifact_files[0].bytes = bytes.len().to_string();
        escaped.artifact_files[0].sha256 = sha256(bytes);
        let FormatProviderV1::WorkerGroup {
            executable_path, ..
        } = &mut escaped.provider
        else {
            unreachable!();
        };
        *executable_path = "packages/sibling/worker".into();
        let provider = escape_tree.install_without_artifact_preflight(
            "packages/core.formats/manifest.json",
            &escaped,
            vec!["parquet.recognize".into()],
        );
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::InvalidArtifactPath,
        );

        let collision_tree = TempTree::new("artifact-casefold");
        let mut collision = collision_tree.worker_manifest("core.formats", "worker");
        let mut second = collision.artifact_files[0].clone();
        second.artifact_id = "resource.casefold".into();
        second.role = ArtifactFileRole::Resource;
        second.path = "packages/core.formats/Worker".into();
        second.unix_mode = "0600".into();
        collision.artifact_files.push(second);
        let provider = collision_tree.install_without_artifact_preflight(
            "packages/core.formats/manifest.json",
            &collision,
            vec!["parquet.recognize".into()],
        );
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::DuplicateArtifactPath,
        );

        let mode_tree = TempTree::new("artifact-mode");
        let manifest = mode_tree.worker_manifest("core.formats", "worker");
        let provider = mode_tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into()],
        )]);
        fs::set_permissions(
            mode_tree.root.join("packages/core.formats/worker"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::ArtifactIdentityMismatch,
        );

        let fifo_tree = TempTree::new("artifact-fifo");
        let manifest = fifo_tree.worker_manifest("core.formats", "worker");
        let provider = fifo_tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into()],
        )]);
        let worker = fifo_tree.root.join("packages/core.formats/worker");
        fs::remove_file(&worker).unwrap();
        let worker = CString::new(worker.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(worker.as_ptr(), 0o700) }, 0);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::ArtifactTypeMismatch,
        );
    }

    #[test]
    fn cohort_preflight_rejects_casefold_and_total_caps_before_artifact_io() {
        fn loaded(manifest_path: &str, manifest: FormatPackageManifestV1) -> LoadedPackage {
            LoadedPackage {
                selected: SelectedPackageV1 {
                    entry_id: "test-entry".into(),
                    display_name: "Test Entry".into(),
                    launch_policy: prisena_format_plugin_contract::WorkerLaunchPolicyV1::Eager,
                    manifest_path: manifest_path.into(),
                    expected_artifact: ArtifactIdentity {
                        manifest_sha256: Sha256Digest("0".repeat(64)),
                        content_sha256: Sha256Digest("0".repeat(64)),
                    },
                    selected_functions: vec!["parquet.recognize".into()],
                    expected_worker: None,
                },
                manifest,
            }
        }

        let tree = TempTree::new("cohort-preflight");
        let first = loaded(
            "packages/Case/manifest.json",
            tree.embedded_manifest("first.formats", EMBEDDED_REVISION),
        );
        let second = loaded(
            "packages/case/manifest.json",
            tree.embedded_manifest("second.formats", EMBEDDED_REVISION),
        );
        let mut diagnostics = Vec::new();
        preflight_cohort_artifacts(
            "inventory.json",
            &[first, second],
            &catalog(),
            &mut diagnostics,
        );
        assert_eq!(
            diagnostics[0].code,
            StartupAdmissionDiagnosticCode::DuplicateManifestPath
        );

        let mut packages = Vec::new();
        for package_index in 0..3 {
            let package_id = format!("package{package_index}.formats");
            let manifest_path = format!("packages/{package_id}/manifest.json");
            let mut manifest = tree.embedded_manifest(&package_id, EMBEDDED_REVISION);
            manifest.artifact_files = (0..100)
                .map(|artifact_index| ArtifactFileDeclarationV1 {
                    artifact_id: format!("resource.{artifact_index}"),
                    role: ArtifactFileRole::Resource,
                    path: format!("packages/{package_id}/resource{artifact_index}"),
                    bytes: "0".into(),
                    unix_mode: "0600".into(),
                    sha256: Sha256Digest("0".repeat(64)),
                })
                .collect();
            packages.push(loaded(&manifest_path, manifest));
        }
        let mut diagnostics = Vec::new();
        preflight_cohort_artifacts("inventory.json", &packages, &catalog(), &mut diagnostics);
        assert_eq!(
            diagnostics[0].code,
            StartupAdmissionDiagnosticCode::ArtifactBoundsExceeded
        );
    }

    #[test]
    fn rejects_missing_and_symlinked_selected_files() {
        use std::os::unix::fs::symlink;

        let tree = TempTree::new("missing-symlink");
        let manifest = tree.worker_manifest("core.formats", "worker");
        let provider = tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into()],
        )]);
        fs::remove_file(tree.root.join("packages/core.formats/manifest.json")).unwrap();
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::ManifestUnavailable,
        );

        let manifest = tree.worker_manifest("core.formats", "worker");
        let provider = tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into()],
        )]);
        let manifest_path = tree.root.join("packages/core.formats/manifest.json");
        let real_path = tree.root.join("packages/core.formats/manifest.real.json");
        fs::rename(&manifest_path, &real_path).unwrap();
        symlink(&real_path, &manifest_path).unwrap();
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::ManifestSymlink,
        );

        let artifact_tree = TempTree::new("artifact-symlink");
        let manifest = artifact_tree.worker_manifest("core.formats", "worker");
        let provider = artifact_tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into()],
        )]);
        let worker_path = artifact_tree.root.join("packages/core.formats/worker");
        let real_worker_path = artifact_tree.root.join("packages/core.formats/worker.real");
        fs::rename(&worker_path, &real_worker_path).unwrap();
        symlink(&real_worker_path, &worker_path).unwrap();
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::ArtifactSymlink,
        );
    }

    #[test]
    fn rejects_malformed_host_locations_and_unknown_inventory_fields() {
        let tree = TempTree::new("host-location");
        let manifest = tree.worker_manifest("core.formats", "worker");
        let provider = tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into()],
        )]);

        let relative_provider = ExplicitInventoryProvider::new(
            PathBuf::from("relative-resource-root"),
            "inventory.json".into(),
            provider.expected_startup_contract().clone(),
            provider.expected_function_catalog_sha256().clone(),
            provider.host_platform().clone(),
        );
        assert_blocked(
            admit_inventory(&relative_provider, &catalog()),
            StartupAdmissionDiagnosticCode::InvalidInventoryLocation,
        );

        let absolute_inventory = ExplicitInventoryProvider::new(
            tree.root.clone(),
            "/inventory.json".into(),
            provider.expected_startup_contract().clone(),
            provider.expected_function_catalog_sha256().clone(),
            provider.host_platform().clone(),
        );
        assert_blocked(
            admit_inventory(&absolute_inventory, &catalog()),
            StartupAdmissionDiagnosticCode::InvalidInventoryLocation,
        );

        let mut value: serde_json::Value =
            serde_json::from_slice(&fs::read(tree.root.join("inventory.json")).unwrap()).unwrap();
        value["fallback"] = serde_json::Value::Bool(true);
        tree.write("inventory.json", serde_json::to_vec(&value).unwrap());
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::InvalidInventory,
        );

        let header_tree = TempTree::new("header-stops-before-manifest");
        let catalog = catalog();
        let inventory = PluginInventoryV1 {
            schema_version: INVENTORY_SCHEMA_V1.into(),
            startup_contract: StartupContractIdentity {
                startup_contract_version: provider
                    .expected_startup_contract()
                    .startup_contract_version
                    .clone(),
                startup_contract_digest_sha256: Sha256Digest("f".repeat(64)),
            },
            function_catalog_sha256: catalog.sha256().clone(),
            packages: vec![SelectedPackageV1 {
                entry_id: "missing-entry".into(),
                display_name: "Missing Entry".into(),
                launch_policy: prisena_format_plugin_contract::WorkerLaunchPolicyV1::Eager,
                manifest_path: "packages/missing/manifest.json".into(),
                expected_artifact: ArtifactIdentity {
                    manifest_sha256: Sha256Digest("0".repeat(64)),
                    content_sha256: Sha256Digest("0".repeat(64)),
                },
                selected_functions: vec!["parquet.recognize".into()],
                expected_worker: None,
            }],
        };
        header_tree.write("inventory.json", serde_json::to_vec(&inventory).unwrap());
        let provider = test_provider(&header_tree.root, &catalog);
        let AdmissionOutcome::Blocked(blocked) = admit_inventory(&provider, &catalog) else {
            panic!("mismatched header must block");
        };
        assert_eq!(blocked.diagnostics.len(), 1);
        assert_eq!(
            blocked.diagnostics[0].code,
            StartupAdmissionDiagnosticCode::StartupContractMismatch
        );
    }

    #[test]
    fn rejects_platform_path_bounds_and_duplicate_owner() {
        let platform_tree = TempTree::new("platform");
        let mut wrong_platform = platform_tree.worker_manifest("core.formats", "worker");
        wrong_platform.platform.architecture = "x86_64".into();
        let provider = platform_tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            wrong_platform,
            vec!["parquet.recognize".into()],
        )]);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::PlatformMismatch,
        );

        let path_tree = TempTree::new("path");
        let manifest = path_tree.worker_manifest("core.formats", "worker");
        let provider = path_tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into()],
        )]);
        let mut inventory = path_tree.inventory();
        inventory.packages[0].manifest_path = "../manifest.json".into();
        path_tree.rewrite_inventory(&inventory);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::InvalidManifestPath,
        );

        let bounds_tree = TempTree::new("bounds");
        let manifest = bounds_tree.worker_manifest("core.formats", "worker");
        let provider = bounds_tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into()],
        )]);
        let mut inventory = bounds_tree.inventory();
        inventory.packages = vec![inventory.packages[0].clone(); MAX_SELECTED_PACKAGES + 1];
        bounds_tree.rewrite_inventory(&inventory);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::InventoryBoundsExceeded,
        );

        let duplicate_tree = TempTree::new("duplicate");
        let first = duplicate_tree.worker_manifest("first.formats", "worker");
        let second = duplicate_tree.worker_manifest("second.formats", "worker");
        let provider = duplicate_tree.install(vec![
            (
                "packages/first.formats/manifest.json".into(),
                first,
                vec!["parquet.recognize".into()],
            ),
            (
                "packages/second.formats/manifest.json".into(),
                second,
                vec!["paimon.recognize".into()],
            ),
        ]);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::DuplicateFormatOwner,
        );
    }

    #[test]
    fn rejects_incomplete_function_closure_and_missing_build_group() {
        let closure_tree = TempTree::new("closure");
        let mut manifest = closure_tree.worker_manifest("core.formats", "worker");
        manifest.formats[0]
            .provided_functions
            .push("parquet.open".into());
        if let FormatProviderV1::WorkerGroup {
            compiled_private_roles,
            ..
        } = &mut manifest.provider
        {
            compiled_private_roles.push("parquet.reader".into());
        }
        let provider = closure_tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.open".into()],
        )]);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::IncompleteFunctionClosure,
        );

        let build_tree = TempTree::new("build-group");
        let mut manifest = build_tree.worker_manifest("core.formats", "worker");
        manifest.formats[0]
            .provided_functions
            .extend(["parquet.open".into(), "parquet.query".into()]);
        if let FormatProviderV1::WorkerGroup {
            compiled_private_roles,
            ..
        } = &mut manifest.provider
        {
            compiled_private_roles.extend(["parquet.reader".into(), "shared.query-engine".into()]);
        }
        let provider = build_tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec![
                "parquet.recognize".into(),
                "parquet.open".into(),
                "parquet.query".into(),
            ],
        )]);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::MissingBuildGroup,
        );

        let provided_tree = TempTree::new("provided-build-group");
        let mut manifest = provided_tree.worker_manifest("core.formats", "worker");
        manifest.formats[0]
            .provided_functions
            .push("parquet.query".into());
        if let FormatProviderV1::WorkerGroup {
            compiled_private_roles,
            ..
        } = &mut manifest.provider
        {
            compiled_private_roles.extend(["parquet.reader".into(), "shared.query-engine".into()]);
        }
        let provider = provided_tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into()],
        )]);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::MissingBuildGroup,
        );
    }

    #[test]
    fn selected_source_function_requires_an_explicit_source_mode() {
        let tree = TempTree::new("source-mode");
        let mut manifest = tree.worker_manifest("core.formats", "worker");
        manifest.formats[0].source_modes.clear();
        let provider = tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into()],
        )]);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::InvalidSourceMode,
        );
    }

    #[test]
    fn function_catalog_private_roles_and_selected_artifact_roles_fail_closed() {
        let mut declaration = managed_function_catalog_v1();
        let function = declaration
            .functions
            .iter_mut()
            .find(|function| function.function_id == "parquet.recognize")
            .unwrap();
        function.uses.push("parquet.private.recognizer".into());
        function.required_artifacts.push(RequiredArtifactV1 {
            artifact_id: "resource.required".into(),
            role: ArtifactFileRole::Resource,
        });
        let private_catalog =
            HostCatalog::new(declaration, Vec::<EmbeddedProviderDefinition>::new()).unwrap();

        let tree = TempTree::new("private-closure");
        let missing_private = tree.worker_manifest("core.formats", "worker");
        let provider = tree.install_for_catalog(
            vec![(
                "packages/core.formats/manifest.json".into(),
                missing_private,
                vec!["parquet.recognize".into()],
            )],
            &private_catalog,
        );
        assert_blocked(
            admit_inventory(&provider, &private_catalog),
            StartupAdmissionDiagnosticCode::MissingPrivateRole,
        );

        let mut missing_resource = tree.worker_manifest("core.formats", "worker");
        let FormatProviderV1::WorkerGroup {
            compiled_private_roles,
            ..
        } = &mut missing_resource.provider
        else {
            unreachable!();
        };
        compiled_private_roles.push("parquet.private.recognizer".into());
        for (artifact_id, name) in [
            ("resource.one", "resource-one"),
            ("resource.two", "resource-two"),
        ] {
            let path = format!("packages/core.formats/{name}");
            tree.write(&path, b"resource");
            fs::set_permissions(tree.root.join(&path), fs::Permissions::from_mode(0o600)).unwrap();
            missing_resource
                .artifact_files
                .push(ArtifactFileDeclarationV1 {
                    artifact_id: artifact_id.into(),
                    role: ArtifactFileRole::Resource,
                    path,
                    bytes: "8".into(),
                    unix_mode: "0600".into(),
                    sha256: sha256(b"resource"),
                });
        }
        let provider = tree.install_for_catalog(
            vec![(
                "packages/core.formats/manifest.json".into(),
                missing_resource,
                vec!["parquet.recognize".into()],
            )],
            &private_catalog,
        );
        assert_blocked(
            admit_inventory(&provider, &private_catalog),
            StartupAdmissionDiagnosticCode::MissingRequiredArtifact,
        );
    }

    #[test]
    fn recognition_magic_budget_is_shared_across_selected_packages() {
        fn heavy_recognizers() -> Vec<RecognizerDeclarationV1> {
            let rule = RecognitionRuleV1::StartMagic {
                offset: 0,
                bytes_hex: "aa".repeat(MAX_MAGIC_PATTERN_BYTES),
            };
            (0..8)
                .map(|_| RecognizerDeclarationV1 {
                    candidate_kind: RecognitionCandidateKind::File,
                    all: vec![rule.clone(); 6],
                })
                .collect()
        }

        let tree = TempTree::new("cohort-recognition-budget");
        let mut parquet = tree.worker_manifest("parquet.formats", "worker");
        parquet.formats.truncate(1);
        parquet.formats[0].recognizers = heavy_recognizers();
        let FormatProviderV1::WorkerGroup { build_groups, .. } = &mut parquet.provider else {
            unreachable!();
        };
        build_groups.retain(|group| group.format_id == "parquet");

        let mut paimon = tree.worker_manifest("paimon.formats", "worker");
        paimon.formats.remove(0);
        paimon.formats[0].recognizers = heavy_recognizers();
        let FormatProviderV1::WorkerGroup { build_groups, .. } = &mut paimon.provider else {
            unreachable!();
        };
        build_groups.retain(|group| group.format_id == "paimon");

        let provider = tree.install(vec![
            (
                "packages/parquet.formats/manifest.json".into(),
                parquet,
                vec!["parquet.recognize".into()],
            ),
            (
                "packages/paimon.formats/manifest.json".into(),
                paimon,
                vec!["paimon.recognize".into()],
            ),
        ]);
        assert_blocked(
            admit_inventory(&provider, &catalog()),
            StartupAdmissionDiagnosticCode::RecognitionBoundsExceeded,
        );
    }

    #[test]
    fn selected_recognition_uses_extension_start_end_magic_and_directory_names() {
        let tree = TempTree::new("recognition");
        let manifest = tree.worker_manifest("core.formats", "worker");
        let provider = tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into(), "paimon.recognize".into()],
        )]);
        let ready = recognition_ready_from_pending_for_test(admit_inventory(&provider, &catalog()));
        let recognition_root = crate::RecognitionRoot::open_authorized(&tree.root).unwrap();
        tree.write("data.parquet", b"PAR1bounded bodyPAR1");
        assert!(matches!(
            ready.recognize_relative(&recognition_root, Path::new("data.parquet")),
            crate::RecognitionOutcome::Recognized { ref format_id, .. } if format_id == "parquet"
        ));
        tree.write("upper.PARQUET", b"PAR1bounded bodyPAR1");
        assert!(matches!(
            ready.recognize_relative(&recognition_root, Path::new("upper.PARQUET")),
            crate::RecognitionOutcome::Recognized { ref format_id, .. } if format_id == "parquet"
        ));
        tree.write("bad.parquet", b"PAR1bounded bodyNOPE");
        assert_eq!(
            ready.recognize_relative(&recognition_root, Path::new("bad.parquet")),
            crate::RecognitionOutcome::NotRecognized
        );

        tree.write("table/schema/schema-17", b"schema");
        assert!(matches!(
            ready.recognize_relative(&recognition_root, Path::new("table")),
            crate::RecognitionOutcome::Recognized { ref format_id, .. } if format_id == "paimon"
        ));
        tree.write("other/schema/schema-current", b"schema");
        assert_eq!(
            ready.recognize_relative(&recognition_root, Path::new("other")),
            crate::RecognitionOutcome::NotRecognized
        );
    }

    #[test]
    fn recognition_rejects_symlink_and_directory_enumeration_over_bound() {
        use std::os::unix::fs::symlink;

        let tree = TempTree::new("recognition-bounds");
        let manifest = tree.worker_manifest("core.formats", "worker");
        let provider = tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["paimon.recognize".into()],
        )]);
        let ready = recognition_ready_from_pending_for_test(admit_inventory(&provider, &catalog()));
        let recognition_root = crate::RecognitionRoot::open_authorized(&tree.root).unwrap();
        tree.write("real.parquet", b"PAR1bodyPAR1");
        symlink(
            tree.root.join("real.parquet"),
            tree.root.join("linked.parquet"),
        )
        .unwrap();
        assert!(matches!(
            ready.recognize_relative(&recognition_root, Path::new("linked.parquet")),
            crate::RecognitionOutcome::Rejected(crate::RecognitionRejection {
                code: crate::RecognitionRejectionCode::CandidateSymlink
            })
        ));

        let outside = TempTree::new("outside-recognition-root");
        outside.write("table/schema/schema-9", b"schema");
        symlink(&outside.root, tree.root.join("bridge")).unwrap();
        assert!(matches!(
            ready.recognize_relative(&recognition_root, Path::new("bridge/table")),
            crate::RecognitionOutcome::Rejected(crate::RecognitionRejection {
                code: crate::RecognitionRejectionCode::CandidateSymlink
            })
        ));

        let fifo = tree.root.join("candidate.fifo");
        let fifo = CString::new(fifo.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        assert!(matches!(
            ready.recognize_relative(&recognition_root, Path::new("candidate.fifo")),
            crate::RecognitionOutcome::Rejected(crate::RecognitionRejection {
                code: crate::RecognitionRejectionCode::CandidateTypeUnsupported
            })
        ));

        for index in 0..=MAX_DIRECTORY_ENTRIES_PER_CANDIDATE {
            tree.write(&format!("large/schema/schema-{index}"), b"schema");
        }
        assert!(matches!(
            ready.recognize_relative(&recognition_root, Path::new("large")),
            crate::RecognitionOutcome::Rejected(crate::RecognitionRejection {
                code: crate::RecognitionRejectionCode::RecognitionBudgetExceeded
            })
        ));
    }

    #[test]
    fn ignores_every_unlisted_directory() {
        let tree = TempTree::new("unlisted");
        let manifest = tree.worker_manifest("core.formats", "worker");
        let provider = tree.install(vec![(
            "packages/core.formats/manifest.json".into(),
            manifest,
            vec!["parquet.recognize".into()],
        )]);
        tree.write("packages/unlisted/manifest.json", b"not json");
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            tree.root.join("packages/unlisted/manifest.json"),
            tree.root.join("packages/unlisted/symlink.json"),
        )
        .unwrap();
        assert!(matches!(
            admit_inventory(&provider, &catalog()),
            AdmissionOutcome::PendingWorkers(_)
        ));
    }
}
