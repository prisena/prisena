//! Build the checked startup inventory and frontend identity constants.
//!
//! The tool is intentionally driven by the managed contract catalog and the
//! one compiled embedded-migration declaration. It does not discover packages
//! from a directory: each output inventory names its sole selected manifest.
//! `check` enumerates the generated tree only to reject undeclared delivery
//! bytes; it never promotes those entries into inventory candidates.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
#[cfg(target_os = "macos")]
use std::ffi::CString;
use std::fmt::Write as _;
use std::fs;
#[cfg(target_os = "macos")]
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use prisena_format_plugin_host::contract::{
    ArtifactIdentity, CAPABILITY_DIRECTORY_SCHEMA_V1, FormatContributionV1,
    FormatPackageManifestV1, FormatProviderV1, FunctionCatalogV1, INVENTORY_SCHEMA_V1,
    InspectionTargetKindV1, OPERATION_CONTRACT_VERSION_V1, PACKAGE_SCHEMA_V1, PlatformIdentity,
    PluginInventoryV1, SelectedPackageV1, Sha256Digest, managed_function_catalog_sha256,
    managed_function_catalog_v1, managed_startup_contract_artifacts_v1,
    managed_startup_contract_identity_v1,
};
use prisena_format_plugin_host::{
    MANAGED_EMBEDDED_MIGRATION_REVISION_V1, managed_embedded_migration_provider_v1,
};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const EMBEDDED_PACKAGE_ID: &str = "prisena.embedded.parquet-paimon.v1";
const EMBEDDED_MANIFEST_PATH: &str = "packages/prisena-embedded-parquet-paimon-v1/manifest.json";
const RESOURCE_BASE: &str = "src-tauri/resources/format-plugins";
const FRONTEND_CONSTANTS_PATH: &str =
    "src-tauri/resources/format-plugins/formatPluginStartup.generated.ts";

#[derive(Clone, Copy)]
struct SupportedPlatform {
    directory: &'static str,
    operating_system: &'static str,
    architecture: &'static str,
}

const SUPPORTED_PLATFORMS: [SupportedPlatform; 2] = [
    SupportedPlatform {
        directory: "macos-aarch64",
        operating_system: "macos",
        architecture: "aarch64",
    },
    SupportedPlatform {
        directory: "macos-x86_64",
        operating_system: "macos",
        architecture: "x86_64",
    },
];

#[derive(Clone)]
struct GeneratedFile {
    relative_path: PathBuf,
    bytes: Vec<u8>,
}

#[derive(Debug, Default, Eq, PartialEq)]
struct ResourceTree {
    files: BTreeSet<PathBuf>,
    directories: BTreeSet<PathBuf>,
}

#[derive(Clone, Copy)]
enum Mode {
    Check,
    Write,
}

fn main() -> Result<(), Box<dyn Error>> {
    let mode = match std::env::args().nth(1).as_deref() {
        Some("check") => Mode::Check,
        Some("write") => Mode::Write,
        _ => return Err("usage: prisena-format-plugin-assets <check|write>".into()),
    };
    let repository_root = repository_root();
    let generated = render_generated_files()?;
    match mode {
        Mode::Check => check_generated_files(&repository_root, &generated)?,
        Mode::Write => write_generated_files(&repository_root, &generated)?,
    }
    Ok(())
}

fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the host crate is under the workspace crates directory")
        .to_path_buf()
}

fn render_generated_files() -> Result<Vec<GeneratedFile>, Box<dyn Error>> {
    let mut generated = Vec::new();
    let mut expected_identities = BTreeMap::new();

    for supported in SUPPORTED_PLATFORMS {
        let platform = platform(supported);
        let manifest = embedded_manifest(&platform);
        let manifest_bytes = pretty_json(&manifest)?;
        let inventory = PluginInventoryV1 {
            schema_version: INVENTORY_SCHEMA_V1.into(),
            startup_contract: managed_startup_contract_identity_v1(&platform),
            function_catalog_sha256: managed_function_catalog_sha256(),
            packages: vec![SelectedPackageV1 {
                entry_id: "compatibility-formats".into(),
                display_name: "Compatibility Formats".into(),
                launch_policy: prisena_format_plugin_contract::WorkerLaunchPolicyV1::Eager,
                manifest_path: EMBEDDED_MANIFEST_PATH.into(),
                expected_artifact: ArtifactIdentity {
                    manifest_sha256: digest(&manifest_bytes),
                    content_sha256: empty_artifact_content_identity(),
                },
                selected_functions: selected_functions(),
                expected_worker: None,
            }],
        };

        let platform_root = Path::new(RESOURCE_BASE).join(supported.directory);
        generated.push(GeneratedFile {
            relative_path: platform_root.join(EMBEDDED_MANIFEST_PATH),
            bytes: manifest_bytes,
        });
        generated.push(GeneratedFile {
            relative_path: platform_root.join("inventory.json"),
            bytes: pretty_json(&inventory)?,
        });
        expected_identities.insert(
            format!(
                "{}/{}",
                supported.operating_system, supported.architecture
            ),
            json!({
                "startupContractVersion": inventory.startup_contract.startup_contract_version,
                "startupContractDigestSha256": inventory.startup_contract.startup_contract_digest_sha256,
                "functionCatalogSha256": inventory.function_catalog_sha256,
            }),
        );
    }

    generated.push(GeneratedFile {
        relative_path: FRONTEND_CONSTANTS_PATH.into(),
        bytes: render_frontend_constants(&expected_identities)?.into_bytes(),
    });
    generated.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(generated)
}

fn platform(supported: SupportedPlatform) -> PlatformIdentity {
    PlatformIdentity {
        operating_system: supported.operating_system.into(),
        architecture: supported.architecture.into(),
    }
}

fn embedded_manifest(platform: &PlatformIdentity) -> FormatPackageManifestV1 {
    let provider = managed_embedded_migration_provider_v1();
    debug_assert_eq!(
        provider.embedded_revision,
        MANAGED_EMBEDDED_MIGRATION_REVISION_V1
    );
    let formats = provider
        .formats
        .iter()
        .map(|format| FormatContributionV1 {
            format_id: format.format_id.clone(),
            frontend_contract_sha256: format.frontend_contract_sha256.clone(),
            provided_functions: format.provided_functions.clone(),
            source_modes: format.source_modes.clone(),
            recognizers: format.recognizers.clone(),
        })
        .collect();
    FormatPackageManifestV1 {
        schema_version: PACKAGE_SCHEMA_V1.into(),
        package_id: EMBEDDED_PACKAGE_ID.into(),
        startup_contract: managed_startup_contract_identity_v1(platform),
        platform: platform.clone(),
        provider: FormatProviderV1::EmbeddedMigration {
            embedded_revision: provider.embedded_revision,
            build_groups: provider.build_groups,
            compiled_private_roles: provider.compiled_private_roles,
        },
        artifact_files: Vec::new(),
        formats,
    }
}

/// The embedded inventory selects exactly the functions its in-process
/// provider still serves; the remaining managed formats belong to the default
/// Format Worker and are never selected through this compatibility inventory.
fn selected_functions() -> Vec<String> {
    let provided = managed_embedded_migration_provider_v1()
        .formats
        .into_iter()
        .flat_map(|format| format.provided_functions)
        .collect::<BTreeSet<_>>();
    managed_function_catalog_v1()
        .functions
        .into_iter()
        .map(|function| function.function_id)
        .filter(|function_id| provided.contains(function_id))
        .collect()
}

fn pretty_json(value: &impl Serialize) -> Result<Vec<u8>, serde_json::Error> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn digest(bytes: &[u8]) -> Sha256Digest {
    let digest = Sha256::digest(bytes);
    hex_digest(&digest)
}

/// Embedded packages have no artifact files. Keep the empty-tree value here
/// explicit and prove it through real host admission in the tests below; a
/// host-side material-version change therefore makes checked assets fail.
fn empty_artifact_content_identity() -> Sha256Digest {
    let mut material = Sha256::new();
    material.update(b"prisena-format-artifact-content-v1\0");
    material.update(0_u64.to_be_bytes());
    let digest = material.finalize();
    hex_digest(&digest)
}

fn hex_digest(bytes: &[u8]) -> Sha256Digest {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut text, "{byte:02x}").expect("writing to String cannot fail");
    }
    Sha256Digest(text)
}

fn render_frontend_constants(
    expected_identities: &BTreeMap<String, Value>,
) -> Result<String, Box<dyn Error>> {
    let identities = serde_json::to_string_pretty(expected_identities)?;
    let schema = startup_contract_schema()?;
    let diagnostics = pretty_enum(&schema, "StartupAdmissionDiagnosticCode")?;
    let worker_statuses = pretty_enum(&schema, "WorkerAvailabilityStatusV1")?;
    let recovery_states = pretty_enum(&schema, "WorkerRecoveryStateV1")?;
    let root_statuses = pretty_enum(&schema, "CapabilityDirectoryRootStatusV1")?;
    let launch_policies = pretty_enum(&schema, "WorkerLaunchPolicyV1")?;
    let operation_classes = pretty_enum(&schema, "OperationClassV1")?;
    let catalog = managed_function_catalog_v1();
    let formats = serde_json::to_string_pretty(&frontend_format_catalog(&catalog)?)?;
    let functions = serde_json::to_string_pretty(&frontend_function_catalog(&catalog)?)?;
    let mut output = String::new();
    writeln!(
        output,
        "// @generated by prisena-format-plugin-assets; do not edit."
    )?;
    writeln!(
        output,
        "// Run `cargo run -p prisena-format-plugin-host --bin prisena-format-plugin-assets -- write`."
    )?;
    writeln!(output)?;
    writeln!(
        output,
        "export const FORMAT_PLUGIN_FUNCTION_CATALOG_SHA256 ="
    )?;
    writeln!(
        output,
        "  \"{}\" as const;",
        managed_function_catalog_sha256().0
    )?;
    writeln!(output)?;
    writeln!(
        output,
        "export const FORMAT_PLUGIN_STARTUP_IDENTITIES_BY_PLATFORM = Object.freeze({identities} as const);"
    )?;
    writeln!(output)?;
    writeln!(output, "export type FormatPluginStartupPlatform =")?;
    writeln!(
        output,
        "  keyof typeof FORMAT_PLUGIN_STARTUP_IDENTITIES_BY_PLATFORM;"
    )?;
    writeln!(output)?;
    writeln!(
        output,
        "export const FORMAT_PLUGIN_CAPABILITY_DIRECTORY_SCHEMA_VERSION ="
    )?;
    writeln!(output, "  \"{CAPABILITY_DIRECTORY_SCHEMA_V1}\" as const;")?;
    writeln!(output)?;
    writeln!(
        output,
        "export const FORMAT_PLUGIN_OPERATION_CONTRACT_VERSION ="
    )?;
    writeln!(output, "  \"{OPERATION_CONTRACT_VERSION_V1}\" as const;")?;
    writeln!(output)?;
    writeln!(
        output,
        "/** The complete managed format catalog: one frontend owner per target kind. */"
    )?;
    writeln!(
        output,
        "export const FORMAT_PLUGIN_FORMAT_CATALOG = Object.freeze({formats} as const);"
    )?;
    writeln!(output)?;
    writeln!(
        output,
        "/** Every managed Function with its semantic owner and prerequisite closure. */"
    )?;
    writeln!(
        output,
        "export const FORMAT_PLUGIN_FUNCTION_CATALOG = Object.freeze({functions} as const);"
    )?;
    writeln!(output)?;
    writeln!(
        output,
        "export const FORMAT_PLUGIN_STARTUP_DIAGNOSTIC_CODES = Object.freeze({diagnostics} as const);"
    )?;
    writeln!(output)?;
    writeln!(
        output,
        "export const FORMAT_PLUGIN_WORKER_AVAILABILITY_STATUSES = Object.freeze({worker_statuses} as const);"
    )?;
    writeln!(output)?;
    writeln!(
        output,
        "export const FORMAT_PLUGIN_WORKER_RECOVERY_STATES = Object.freeze({recovery_states} as const);"
    )?;
    writeln!(output)?;
    writeln!(
        output,
        "export const FORMAT_PLUGIN_CAPABILITY_ROOT_STATUSES = Object.freeze({root_statuses} as const);"
    )?;
    writeln!(output)?;
    writeln!(
        output,
        "export const FORMAT_PLUGIN_WORKER_LAUNCH_POLICIES = Object.freeze({launch_policies} as const);"
    )?;
    writeln!(output)?;
    writeln!(
        output,
        "export const FORMAT_PLUGIN_OPERATION_CLASSES = Object.freeze({operation_classes} as const);"
    )?;
    Ok(output)
}

/// The exact frontend target kind each managed format presents. The frontend
/// registry cross-checks its compiled modules against this generated mapping,
/// so an unknown format here is a build defect rather than a runtime guess.
fn inspection_target_kind(format_id: &str) -> Result<InspectionTargetKindV1, Box<dyn Error>> {
    Ok(match format_id {
        "parquet" => InspectionTargetKindV1::ParquetFile,
        "orc" => InspectionTargetKindV1::OrcFile,
        "avro" => InspectionTargetKindV1::AvroFile,
        "csv" => InspectionTargetKindV1::CsvFile,
        "paimon" => InspectionTargetKindV1::PaimonTable,
        "iceberg" => InspectionTargetKindV1::IcebergTable,
        "delta" => InspectionTargetKindV1::DeltaTable,
        "hudi" => InspectionTargetKindV1::HudiTable,
        other => return Err(format!("managed catalog names unknown format {other}").into()),
    })
}

fn frontend_format_catalog(catalog: &FunctionCatalogV1) -> Result<Vec<Value>, Box<dyn Error>> {
    let mut seen = BTreeSet::new();
    catalog
        .formats
        .iter()
        .map(|format| {
            if !seen.insert(format.format_id.as_str()) {
                return Err(format!("managed catalog repeats format {}", format.format_id).into());
            }
            Ok(json!({
                "formatId": format.format_id,
                "targetKind": inspection_target_kind(&format.format_id)?,
                "recognitionFunctionId": format.recognition_function_id,
                "frontendContractSha256": format.frontend_contract_sha256,
            }))
        })
        .collect()
}

fn frontend_function_catalog(catalog: &FunctionCatalogV1) -> Result<Vec<Value>, Box<dyn Error>> {
    let formats = catalog
        .formats
        .iter()
        .map(|format| format.format_id.as_str())
        .collect::<BTreeSet<_>>();
    let functions = catalog
        .functions
        .iter()
        .map(|function| function.function_id.as_str())
        .collect::<BTreeSet<_>>();
    if functions.len() != catalog.functions.len() {
        return Err("managed catalog repeats a function".into());
    }
    catalog
        .functions
        .iter()
        .map(|function| {
            if !formats.contains(function.owner_format_id.as_str()) {
                return Err(format!(
                    "managed function {} names unknown owner {}",
                    function.function_id, function.owner_format_id
                )
                .into());
            }
            if let Some(unknown) = function
                .requires
                .iter()
                .find(|required| !functions.contains(required.as_str()))
            {
                return Err(format!(
                    "managed function {} requires unknown {unknown}",
                    function.function_id
                )
                .into());
            }
            Ok(json!({
                "functionId": function.function_id,
                "ownerFormatId": function.owner_format_id,
                "requires": function.requires,
                "buildGroup": function.build_group,
            }))
        })
        .collect()
}

fn startup_contract_schema() -> Result<Value, Box<dyn Error>> {
    let schema = managed_startup_contract_artifacts_v1(&platform(SUPPORTED_PLATFORMS[0]));
    Ok(serde_json::from_slice(&schema.canonical_schema_json)?)
}

fn pretty_enum(schema: &Value, definition: &str) -> Result<String, Box<dyn Error>> {
    Ok(serde_json::to_string_pretty(&schema_enum(
        schema, definition,
    )?)?)
}

/// One closed string enum copied from the Rust contract schema so the frontend
/// decoder shares the exact camelCase spellings instead of retyping them.
fn schema_enum(schema: &Value, definition: &str) -> Result<Vec<String>, Box<dyn Error>> {
    let definitions = schema
        .get("definitions")
        .or_else(|| schema.get("$defs"))
        .and_then(Value::as_object)
        .ok_or("startup schema has no definitions")?;
    let values = definitions
        .get(definition)
        .and_then(|definition| definition.get("enum"))
        .and_then(Value::as_array)
        .ok_or_else(|| format!("startup schema definition {definition} has no string enum"))?;
    values
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("{definition} enum contains a non-string value").into())
        })
        .collect()
}

fn check_generated_files(
    repository_root: &Path,
    generated: &[GeneratedFile],
) -> Result<(), Box<dyn Error>> {
    let mut stale = Vec::new();
    for file in generated {
        let actual = fs::read(repository_root.join(&file.relative_path)).unwrap_or_default();
        if actual != file.bytes {
            stale.push(file.relative_path.display().to_string());
        }
    }
    verify_exact_resource_tree(repository_root, generated)?;
    if stale.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "generated format-plugin assets are stale: {}",
            stale.join(", ")
        )
        .into())
    }
}

fn write_generated_files(
    repository_root: &Path,
    generated: &[GeneratedFile],
) -> Result<(), Box<dyn Error>> {
    // Every generated consumer input lives in this one tree. Replacing the
    // tree therefore cannot publish a new frontend identity with old native
    // manifests, or the reverse.
    replace_generated_resource_tree(repository_root, generated)?;
    verify_exact_resource_tree(repository_root, generated)
}

fn replace_generated_resource_tree(
    repository_root: &Path,
    generated: &[GeneratedFile],
) -> Result<(), Box<dyn Error>> {
    let destination = repository_root.join(RESOURCE_BASE);
    let parent = destination
        .parent()
        .ok_or("generated resource root has no parent")?;
    fs::create_dir_all(parent)?;
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let staging = parent.join(format!(
        ".format-plugins-stage-{}-{nonce}",
        std::process::id()
    ));
    fs::create_dir(&staging)?;

    let staged = (|| -> Result<(), Box<dyn Error>> {
        for file in generated
            .iter()
            .filter(|file| file.relative_path.starts_with(Path::new(RESOURCE_BASE)))
        {
            let relative = file.relative_path.strip_prefix(RESOURCE_BASE)?;
            let staged_file = staging.join(relative);
            fs::create_dir_all(
                staged_file
                    .parent()
                    .ok_or("staged generated path has no parent")?,
            )?;
            fs::write(staged_file, &file.bytes)?;
        }
        Ok(())
    })();
    if let Err(error) = staged {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }

    let install = if fs::symlink_metadata(&destination).is_ok() {
        // Both directories are siblings on one volume. macOS RENAME_SWAP
        // keeps the resource root continuously bound to either the complete
        // old cohort or the complete new cohort; `staging` becomes the old
        // tree after success.
        swap_directories(&staging, &destination)
    } else {
        fs::rename(&staging, &destination)
    };
    if let Err(error) = install {
        let _ = fs::remove_dir_all(&staging);
        return Err(error.into());
    }
    if fs::symlink_metadata(&staging).is_ok() {
        remove_path_without_following(&staging)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn swap_directories(left: &Path, right: &Path) -> Result<(), std::io::Error> {
    let left = CString::new(left.as_os_str().as_bytes()).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "staging path contains NUL",
        )
    })?;
    let right = CString::new(right.as_os_str().as_bytes()).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "resource path contains NUL",
        )
    })?;
    let result = unsafe {
        libc::renameatx_np(
            libc::AT_FDCWD,
            left.as_ptr(),
            libc::AT_FDCWD,
            right.as_ptr(),
            libc::RENAME_SWAP,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(target_os = "macos"))]
fn swap_directories(_left: &Path, _right: &Path) -> Result<(), std::io::Error> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "format-plugin asset replacement requires macOS rename swap",
    ))
}

fn remove_path_without_following(path: &Path) -> Result<(), std::io::Error> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn verify_exact_resource_tree(
    repository_root: &Path,
    generated: &[GeneratedFile],
) -> Result<(), Box<dyn Error>> {
    let resource_root = repository_root.join(RESOURCE_BASE);
    let expected_files = generated
        .iter()
        .filter_map(|file| file.relative_path.strip_prefix(RESOURCE_BASE).ok())
        .map(Path::to_path_buf)
        .collect::<BTreeSet<_>>();
    let mut expected_directories = BTreeSet::new();
    for file in &expected_files {
        let mut parent = file.parent();
        while let Some(directory) = parent.filter(|path| !path.as_os_str().is_empty()) {
            expected_directories.insert(directory.to_path_buf());
            parent = directory.parent();
        }
    }
    let expected = ResourceTree {
        files: expected_files,
        directories: expected_directories,
    };
    let actual = collect_resource_files(&resource_root)?;
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "generated format-plugin resource tree differs: expected {expected:?}, found {actual:?}"
        )
        .into())
    }
}

fn collect_resource_files(root: &Path) -> Result<ResourceTree, Box<dyn Error>> {
    fn visit(root: &Path, directory: &Path, tree: &mut ResourceTree) -> Result<(), Box<dyn Error>> {
        if !directory.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path)?;
            if metadata.file_type().is_symlink() {
                return Err(format!("generated resource tree contains symlink: {path:?}").into());
            }
            if metadata.is_dir() {
                tree.directories
                    .insert(path.strip_prefix(root)?.to_path_buf());
                visit(root, &path, tree)?;
            } else if metadata.is_file() {
                tree.files.insert(path.strip_prefix(root)?.to_path_buf());
            } else {
                return Err(
                    format!("generated resource tree contains special file: {path:?}").into(),
                );
            }
        }
        Ok(())
    }

    let mut tree = ResourceTree::default();
    visit(root, root, &mut tree)?;
    Ok(tree)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use prisena_format_plugin_host::contract::{
        CoarseBuildGroupKind, DirectoryEntryBody, DirectoryMarkerKind, FormatFunctionDecisionKind,
        RecognitionCandidateKind, RecognitionRuleV1, RecognizerDeclarationV1,
    };
    use prisena_format_plugin_host::{
        ExplicitInventoryProvider, HostCatalog, StartupOutcome, start_inventory,
    };

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    struct TempRepository {
        root: PathBuf,
    }

    impl TempRepository {
        fn with_generated_resources(label: &str, generated: &[GeneratedFile]) -> Self {
            let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!(
                "prisena-format-plugin-assets-{}-{label}-{serial}",
                std::process::id()
            ));
            fs::create_dir_all(&root).unwrap();
            for file in generated
                .iter()
                .filter(|file| file.relative_path.starts_with(Path::new(RESOURCE_BASE)))
            {
                let path = root.join(&file.relative_path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, &file.bytes).unwrap();
            }
            Self { root }
        }

        fn resource_path(&self, relative: impl AsRef<Path>) -> PathBuf {
            self.root.join(RESOURCE_BASE).join(relative)
        }
    }

    impl Drop for TempRepository {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn checked_generated_assets_are_current_and_exhaustive() {
        let generated = render_generated_files().unwrap();
        check_generated_files(&repository_root(), &generated).unwrap();
        assert_eq!(generated.len(), 5);
        assert!(
            generated
                .iter()
                .all(|file| { file.relative_path.starts_with(Path::new(RESOURCE_BASE)) })
        );
    }

    #[test]
    fn write_replaces_frontend_identity_and_native_resources_as_one_tree() {
        let generated = render_generated_files().unwrap();
        let repository = TempRepository::with_generated_resources("replace-cohort", &generated);
        fs::write(repository.resource_path("stale-worker"), b"stale").unwrap();
        fs::create_dir(repository.resource_path("stale-empty-directory")).unwrap();

        write_generated_files(&repository.root, &generated).unwrap();

        verify_exact_resource_tree(&repository.root, &generated).unwrap();
        assert!(!repository.resource_path("stale-worker").exists());
        assert!(!repository.resource_path("stale-empty-directory").exists());
        assert_eq!(
            fs::read(repository.root.join(FRONTEND_CONSTANTS_PATH)).unwrap(),
            generated
                .iter()
                .find(|file| file.relative_path == Path::new(FRONTEND_CONSTANTS_PATH))
                .unwrap()
                .bytes
        );
    }

    #[test]
    fn exact_tree_check_rejects_extra_files_empty_directories_and_symlinks() {
        let generated = render_generated_files().unwrap();

        let extra_file = TempRepository::with_generated_resources("extra-file", &generated);
        fs::write(extra_file.resource_path("unselected.json"), b"{}").unwrap();
        assert!(verify_exact_resource_tree(&extra_file.root, &generated).is_err());

        let empty_directory =
            TempRepository::with_generated_resources("empty-directory", &generated);
        fs::create_dir(empty_directory.resource_path("unselected-package")).unwrap();
        assert!(verify_exact_resource_tree(&empty_directory.root, &generated).is_err());

        let symlink = TempRepository::with_generated_resources("symlink", &generated);
        std::os::unix::fs::symlink(
            "macos-aarch64/inventory.json",
            symlink.resource_path("unselected-link"),
        )
        .unwrap();
        assert!(verify_exact_resource_tree(&symlink.root, &generated).is_err());
    }

    #[test]
    fn both_checked_platform_inventories_pass_real_host_admission() {
        let repository_root = repository_root();
        for supported in SUPPORTED_PLATFORMS {
            let platform = platform(supported);
            let catalog = HostCatalog::managed([managed_embedded_migration_provider_v1()]).unwrap();
            let provider = ExplicitInventoryProvider::new(
                repository_root
                    .join(RESOURCE_BASE)
                    .join(supported.directory),
                "inventory.json".into(),
                managed_startup_contract_identity_v1(&platform),
                catalog.sha256().clone(),
                platform,
            );
            let StartupOutcome::Ready(started) = start_inventory(&provider, &catalog) else {
                panic!("checked embedded inventory must reach the public Ready terminal");
            };
            assert_eq!(started.formats().count(), 2);
            // The envelope names the complete managed catalog; only the two
            // embedded formats' functions are selected by this inventory.
            let functions = &started.startup_envelope().functions;
            assert_eq!(
                functions.len(),
                managed_function_catalog_v1().functions.len()
            );
            assert_eq!(
                functions
                    .iter()
                    .filter(|function| function.decision == FormatFunctionDecisionKind::Available)
                    .count(),
                33
            );
            assert!(functions.iter().all(|function| {
                (function.decision == FormatFunctionDecisionKind::Available)
                    == (function.function_id.starts_with("parquet.")
                        || function.function_id.starts_with("paimon."))
            }));
            assert!(started.is_function_selected("parquet.open"));
            assert!(started.is_function_selected("paimon.query"));
            started.shutdown().unwrap();
        }
    }

    #[test]
    fn inventory_names_one_package_and_recognizers_are_exact() {
        let generated = render_generated_files().unwrap();
        for supported in SUPPORTED_PLATFORMS {
            let prefix = Path::new(RESOURCE_BASE).join(supported.directory);
            let inventory_file = generated
                .iter()
                .find(|file| file.relative_path == prefix.join("inventory.json"))
                .unwrap();
            let inventory: PluginInventoryV1 =
                serde_json::from_slice(&inventory_file.bytes).unwrap();
            assert_eq!(inventory.packages.len(), 1);
            assert_eq!(inventory.packages[0].manifest_path, EMBEDDED_MANIFEST_PATH);
            assert_eq!(inventory.packages[0].selected_functions.len(), 33);

            let manifest_file = generated
                .iter()
                .find(|file| file.relative_path == prefix.join(EMBEDDED_MANIFEST_PATH))
                .unwrap();
            let manifest: FormatPackageManifestV1 =
                serde_json::from_slice(&manifest_file.bytes).unwrap();
            let parquet = manifest
                .formats
                .iter()
                .find(|format| format.format_id == "parquet")
                .unwrap();
            let extensions = parquet
                .recognizers
                .iter()
                .map(|recognizer| {
                    assert_eq!(recognizer.candidate_kind, RecognitionCandidateKind::File);
                    assert_eq!(recognizer.all.len(), 3);
                    assert!(matches!(
                        recognizer.all[1],
                        RecognitionRuleV1::StartMagic {
                            offset: 0,
                            ref bytes_hex
                        } if bytes_hex == "50415231"
                    ));
                    assert!(matches!(
                        recognizer.all[2],
                        RecognitionRuleV1::EndMagic {
                            offset_from_end: 0,
                            ref bytes_hex
                        } if bytes_hex == "50415231"
                    ));
                    match &recognizer.all[0] {
                        RecognitionRuleV1::Extension { extension } => extension.as_str(),
                        _ => panic!("Parquet recognizer must begin with an extension"),
                    }
                })
                .collect::<BTreeSet<_>>();
            assert_eq!(extensions, BTreeSet::from([".parquet", ".pq"]));

            let paimon = manifest
                .formats
                .iter()
                .find(|format| format.format_id == "paimon")
                .unwrap();
            assert!(matches!(
                paimon.recognizers.as_slice(),
                [RecognizerDeclarationV1 {
                    candidate_kind: RecognitionCandidateKind::Directory,
                    all,
                }] if matches!(
                    all.as_slice(),
                    [RecognitionRuleV1::DirectoryEntryName {
                        directory_path,
                        entry_kind: DirectoryMarkerKind::File,
                        prefix,
                        suffix,
                        body: DirectoryEntryBody::Decimal,
                    }] if directory_path == "schema" && prefix == "schema-" && suffix.is_empty()
                )
            ));
        }
    }

    #[test]
    fn generated_frontend_diagnostics_come_from_the_rust_schema() {
        let schema = startup_contract_schema().unwrap();
        let codes = schema_enum(&schema, "StartupAdmissionDiagnosticCode").unwrap();
        assert_eq!(codes.len(), 58);
        assert_eq!(codes.first().unwrap(), "invalidInventoryLocation");
        assert_eq!(codes.last().unwrap(), "workerShutdownFailure");
        assert_eq!(codes.iter().collect::<BTreeSet<_>>().len(), codes.len());
        assert_eq!(
            schema_enum(&schema, "WorkerAvailabilityStatusV1").unwrap(),
            [
                "checking",
                "notStarted",
                "starting",
                "ready",
                "failed",
                "stopping"
            ]
        );
        assert_eq!(
            schema_enum(&schema, "WorkerRecoveryStateV1").unwrap(),
            ["none", "cleanupPending", "retryable", "repairRequired"]
        );
        assert_eq!(
            schema_enum(&schema, "CapabilityDirectoryRootStatusV1").unwrap(),
            ["ready", "failed", "stopping"]
        );
        assert_eq!(
            schema_enum(&schema, "WorkerLaunchPolicyV1").unwrap(),
            ["eager", "lazy"]
        );
        assert_eq!(
            schema_enum(&schema, "OperationClassV1").unwrap(),
            [
                "open",
                "retainedProjection",
                "liveRead",
                "engineExecution",
                "generation",
                "control"
            ]
        );
        assert!(schema_enum(&schema, "NotADefinition").is_err());
    }

    #[test]
    fn generated_frontend_catalog_names_every_format_and_function_once() {
        let catalog = managed_function_catalog_v1();
        let formats = frontend_format_catalog(&catalog).unwrap();
        assert_eq!(formats.len(), 8);
        assert_eq!(
            formats
                .iter()
                .map(|format| format["targetKind"].as_str().unwrap().to_owned())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([
                "avroFile".to_owned(),
                "csvFile".to_owned(),
                "deltaTable".to_owned(),
                "hudiTable".to_owned(),
                "icebergTable".to_owned(),
                "orcFile".to_owned(),
                "paimonTable".to_owned(),
                "parquetFile".to_owned(),
            ])
        );
        let functions = frontend_function_catalog(&catalog).unwrap();
        assert_eq!(functions.len(), catalog.functions.len());
        assert!(functions.iter().all(|function| {
            function["buildGroup"].as_str().is_some()
                && function["requires"].as_array().is_some()
                && function["ownerFormatId"].as_str().is_some()
        }));
        assert!(inspection_target_kind("telepathy").is_err());

        let mut duplicated = catalog.clone();
        duplicated.functions.push(duplicated.functions[0].clone());
        assert!(frontend_function_catalog(&duplicated).is_err());
        let mut misowned = catalog.clone();
        misowned.functions[0].owner_format_id = "telepathy".into();
        assert!(frontend_function_catalog(&misowned).is_err());
        let mut dangling = catalog;
        dangling.functions[0]
            .requires
            .push("parquet.telepathy".into());
        assert!(frontend_function_catalog(&dangling).is_err());
    }

    #[test]
    fn build_groups_are_coarse_and_cover_both_formats() {
        let provider = managed_embedded_migration_provider_v1();
        let groups = provider
            .build_groups
            .iter()
            .map(|group| (group.format_id.as_str(), group.kind))
            .collect::<BTreeSet<_>>();
        assert_eq!(
            groups,
            BTreeSet::from([
                ("paimon", CoarseBuildGroupKind::Inspect),
                ("paimon", CoarseBuildGroupKind::Query),
                ("paimon", CoarseBuildGroupKind::Generate),
                ("parquet", CoarseBuildGroupKind::Inspect),
                ("parquet", CoarseBuildGroupKind::Query),
                ("parquet", CoarseBuildGroupKind::Generate),
            ])
        );
    }
}
