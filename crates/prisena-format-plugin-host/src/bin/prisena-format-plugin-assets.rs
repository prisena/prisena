//! Build the checked frontend identity constants.
//!
//! The tool is driven by the managed contract catalog alone. It renders the
//! platform startup identities, the format/function catalog and the closed
//! contract enums the frontend decoder shares. The native inventory itself is
//! rendered by the Application Build Plan from the built Worker package; no
//! tracked inventory or manifest exists any more (ADR-0144).

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use prisena_format_plugin_host::contract::{
    CAPABILITY_DIRECTORY_SCHEMA_V1, FunctionCatalogV1, InspectionTargetKindV1,
    OPERATION_CONTRACT_VERSION_V1, PlatformIdentity, managed_function_catalog_sha256,
    managed_function_catalog_v1, managed_startup_contract_artifacts_v1,
    managed_startup_contract_identity_v1,
};
use serde::Deserialize;
use serde_json::{Value, json};

const FRONTEND_CONSTANTS_PATH: &str =
    "src-tauri/resources/format-plugins/formatPluginStartup.generated.ts";
const BUILD_SELECTION_PATH: &str = "src/buildSelection.ts";
const BUNDLED_FRONTENDS_PATH: &str = "src/formats/frontend/bundled.generated.ts";
const BUNDLED_GENERATORS_PATH: &str = "src/formats/generator/bundled.generated.ts";
const PLUGIN_SOURCE_SCHEMA_V1: &str = "prisena-format-plugin-source-v1";
const PLUGIN_SOURCE_ROOT: &str = "plugins/formats";
const MAX_PLUGIN_SOURCE_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PluginSourceManifest {
    schema_version: String,
    id: String,
    target_kind: String,
    frontend: PluginFrontendSource,
    generator: Option<PluginFrontendSource>,
    native: PluginNativeSource,
    open: PluginOpenSource,
    functions: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PluginFrontendSource {
    entry: String,
    module_export: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PluginNativeSource {
    inspection_feature: String,
    query_feature: Option<String>,
    generate_feature: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PluginOpenSource {
    order: u16,
    icon: String,
    label: String,
    hint: String,
    picker: String,
    api_method: String,
    start: Option<PluginStartSource>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PluginStartSource {
    label: String,
    help: String,
}

#[derive(Clone, Copy)]
struct SupportedPlatform {
    operating_system: &'static str,
    architecture: &'static str,
}

const SUPPORTED_PLATFORMS: [SupportedPlatform; 2] = [
    SupportedPlatform {
        operating_system: "macos",
        architecture: "aarch64",
    },
    SupportedPlatform {
        operating_system: "macos",
        architecture: "x86_64",
    },
];

#[derive(Clone)]
struct GeneratedFile {
    relative_path: PathBuf,
    bytes: Vec<u8>,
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
    let generated = render_generated_files(&repository_root)?;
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

fn load_plugin_source_manifests(
    repository_root: &Path,
) -> Result<Vec<PluginSourceManifest>, Box<dyn Error>> {
    let root = repository_root.join(PLUGIN_SOURCE_ROOT);
    let root_metadata = fs::symlink_metadata(&root)?;
    if !root_metadata.is_dir() || root_metadata.file_type().is_symlink() {
        return Err("format plugin source root must be a real directory".into());
    }
    let mut entries = fs::read_dir(&root)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    let mut manifests = Vec::with_capacity(entries.len());
    for entry in entries {
        let metadata = fs::symlink_metadata(entry.path())?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(format!(
                "format plugin source entry is not a real directory: {}",
                entry.file_name().to_string_lossy()
            )
            .into());
        }
        let manifest_path = entry.path().join("plugin.json");
        let manifest_metadata = fs::symlink_metadata(&manifest_path)?;
        if !manifest_metadata.is_file()
            || manifest_metadata.file_type().is_symlink()
            || manifest_metadata.len() > MAX_PLUGIN_SOURCE_BYTES
        {
            return Err(format!(
                "invalid format plugin source manifest: {}",
                manifest_path.display()
            )
            .into());
        }
        let manifest: PluginSourceManifest = serde_json::from_slice(&fs::read(&manifest_path)?)?;
        if entry.file_name().to_str() != Some(manifest.id.as_str()) {
            return Err(format!(
                "format plugin source directory does not match id {}",
                manifest.id
            )
            .into());
        }
        manifests.push(manifest);
    }
    Ok(manifests)
}

fn validate_plugin_source_manifests(
    repository_root: &Path,
    manifests: &[PluginSourceManifest],
) -> Result<(), Box<dyn Error>> {
    if manifests.is_empty() {
        return Err("format plugin source catalog is empty".into());
    }
    let catalog = managed_function_catalog_v1();
    let catalog_formats = catalog
        .formats
        .iter()
        .map(|format| format.format_id.as_str())
        .collect::<BTreeSet<_>>();
    let manifest_formats = manifests
        .iter()
        .map(|manifest| manifest.id.as_str())
        .collect::<BTreeSet<_>>();
    if manifest_formats.len() != manifests.len() || manifest_formats != catalog_formats {
        return Err("format plugin source ids do not match the managed format catalog".into());
    }
    let mut target_kinds = BTreeSet::new();
    let mut open_orders = BTreeSet::new();
    for manifest in manifests {
        if manifest.schema_version != PLUGIN_SOURCE_SCHEMA_V1 {
            return Err(format!("unsupported plugin source schema for {}", manifest.id).into());
        }
        if !valid_kebab_identifier(&manifest.id)
            || !valid_kebab_identifier(&manifest.native.inspection_feature)
            || manifest
                .native
                .query_feature
                .as_deref()
                .is_some_and(|value| !valid_kebab_identifier(value))
            || manifest
                .native
                .generate_feature
                .as_deref()
                .is_some_and(|value| !valid_kebab_identifier(value))
        {
            return Err(format!("invalid plugin or Cargo feature id for {}", manifest.id).into());
        }
        let _: InspectionTargetKindV1 =
            serde_json::from_value(Value::String(manifest.target_kind.clone()))?;
        if !target_kinds.insert(manifest.target_kind.as_str()) {
            return Err(format!("duplicate plugin target kind {}", manifest.target_kind).into());
        }
        if !open_orders.insert(manifest.open.order)
            || !matches!(manifest.open.picker.as_str(), "file" | "directory")
            || !valid_message_key(&manifest.open.label)
            || !valid_message_key(&manifest.open.hint)
            || !valid_typescript_identifier(&manifest.open.icon)
            || !valid_typescript_identifier(&manifest.open.api_method)
            || !valid_typescript_identifier(&manifest.frontend.module_export)
            || manifest.open.start.as_ref().is_some_and(|start| {
                !valid_message_key(&start.label) || !valid_message_key(&start.help)
            })
        {
            return Err(format!("invalid frontend/open declaration for {}", manifest.id).into());
        }
        validate_frontend_entry(repository_root, manifest)?;
        if manifest.generator.is_some() && manifest.native.generate_feature.is_none() {
            return Err(format!(
                "plugin {} declares Generator UI without a Generate feature",
                manifest.id
            )
            .into());
        }
        if let Some(generator) = &manifest.generator {
            validate_typescript_entry(
                repository_root,
                &manifest.id,
                generator,
                "src/formats/generator/",
                "Generator",
            )?;
        }
        let expected_functions = catalog
            .functions
            .iter()
            .filter(|function| function.owner_format_id == manifest.id)
            .map(|function| function.function_id.clone())
            .collect::<Vec<_>>();
        if manifest.functions != expected_functions {
            return Err(format!(
                "plugin {} functions do not match the managed catalog",
                manifest.id
            )
            .into());
        }
        let query_function = format!("{}.query", manifest.id);
        if manifest.native.query_feature.is_some() != manifest.functions.contains(&query_function) {
            return Err(format!(
                "plugin {} Query declaration disagrees with its Functions",
                manifest.id
            )
            .into());
        }
        let generate_function = format!("{}.generate", manifest.id);
        if manifest.native.generate_feature.is_some()
            != manifest.functions.contains(&generate_function)
        {
            return Err(format!(
                "plugin {} Generate declaration disagrees with its Functions",
                manifest.id
            )
            .into());
        }
        if manifest.native.inspection_feature != format!("format-{}", manifest.id)
            || manifest
                .native
                .query_feature
                .as_deref()
                .is_some_and(|feature| feature != "query")
            || manifest
                .native
                .generate_feature
                .as_deref()
                .is_some_and(|feature| feature != format!("generate-{}", manifest.id))
        {
            return Err(format!(
                "plugin {} Cargo features do not match the current Worker feature contract",
                manifest.id
            )
            .into());
        }
    }
    Ok(())
}

fn validate_frontend_entry(
    repository_root: &Path,
    manifest: &PluginSourceManifest,
) -> Result<(), Box<dyn Error>> {
    validate_typescript_entry(
        repository_root,
        &manifest.id,
        &manifest.frontend,
        "src/formats/frontend/",
        "frontend",
    )
}

fn validate_typescript_entry(
    repository_root: &Path,
    plugin_id: &str,
    entry: &PluginFrontendSource,
    required_prefix: &str,
    role: &str,
) -> Result<(), Box<dyn Error>> {
    let path = Path::new(&entry.entry);
    if path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
        || path.extension().and_then(|extension| extension.to_str()) != Some("ts")
        || !entry.entry.starts_with(required_prefix)
        || !valid_typescript_identifier(&entry.module_export)
    {
        return Err(format!("unsafe {role} entry for {plugin_id}").into());
    }
    reject_symlink_ancestors(repository_root, path)?;
    let source_path = repository_root.join(path);
    let metadata = fs::symlink_metadata(&source_path)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(format!("{role} entry for {plugin_id} is not a regular file").into());
    }
    let source = fs::read_to_string(source_path)?;
    if !source.contains(&format!("export const {}", entry.module_export)) {
        return Err(format!(
            "{role} entry for {plugin_id} does not export {}",
            entry.module_export
        )
        .into());
    }
    Ok(())
}

fn reject_symlink_ancestors(repository_root: &Path, relative: &Path) -> Result<(), Box<dyn Error>> {
    let mut current = repository_root.to_path_buf();
    for component in relative.components() {
        let std::path::Component::Normal(component) = component else {
            return Err("plugin source path is not relative and normalized".into());
        };
        current.push(component);
        if fs::symlink_metadata(&current)?.file_type().is_symlink() {
            return Err(format!(
                "plugin source path contains a symlink: {}",
                relative.display()
            )
            .into());
        }
    }
    Ok(())
}

fn valid_kebab_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn valid_typescript_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && (value.as_bytes()[0].is_ascii_alphabetic() || value.as_bytes()[0] == b'_')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn valid_message_key(value: &str) -> bool {
    !value.is_empty() && value.len() <= 128 && value.split('.').all(valid_typescript_identifier)
}

fn render_generated_files(repository_root: &Path) -> Result<Vec<GeneratedFile>, Box<dyn Error>> {
    let manifests = load_plugin_source_manifests(repository_root)?;
    validate_plugin_source_manifests(repository_root, &manifests)?;
    let mut expected_identities = BTreeMap::new();
    for supported in SUPPORTED_PLATFORMS {
        let platform = platform(supported);
        let startup_contract = managed_startup_contract_identity_v1(&platform);
        expected_identities.insert(
            format!("{}/{}", supported.operating_system, supported.architecture),
            json!({
                "startupContractVersion": startup_contract.startup_contract_version,
                "startupContractDigestSha256": startup_contract.startup_contract_digest_sha256,
                "functionCatalogSha256": managed_function_catalog_sha256(),
            }),
        );
    }
    Ok(vec![
        GeneratedFile {
            relative_path: FRONTEND_CONSTANTS_PATH.into(),
            bytes: render_frontend_constants(&expected_identities, &manifests)?.into_bytes(),
        },
        GeneratedFile {
            relative_path: BUILD_SELECTION_PATH.into(),
            bytes: render_build_selection(&manifests)?.into_bytes(),
        },
        GeneratedFile {
            relative_path: BUNDLED_FRONTENDS_PATH.into(),
            bytes: render_bundled_frontends(&manifests)?.into_bytes(),
        },
        GeneratedFile {
            relative_path: BUNDLED_GENERATORS_PATH.into(),
            bytes: render_bundled_generators(&manifests)?.into_bytes(),
        },
    ])
}

fn platform(supported: SupportedPlatform) -> PlatformIdentity {
    PlatformIdentity {
        operating_system: supported.operating_system.into(),
        architecture: supported.architecture.into(),
    }
}

fn render_frontend_constants(
    expected_identities: &BTreeMap<String, Value>,
    manifests: &[PluginSourceManifest],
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
    let formats = serde_json::to_string_pretty(&frontend_format_catalog(&catalog, manifests)?)?;
    let functions = serde_json::to_string_pretty(&frontend_function_catalog(&catalog)?)?;
    let sources = serde_json::to_string_pretty(&frontend_source_catalog(manifests))?;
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
        "/** Repository-authored registration facts; no runtime authority or executable code. */"
    )?;
    writeln!(
        output,
        "export const FORMAT_PLUGIN_SOURCE_CATALOG = Object.freeze({sources} as const);"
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

fn render_build_selection(manifests: &[PluginSourceManifest]) -> Result<String, Box<dyn Error>> {
    let mut output = String::new();
    let mut generation_manifests = manifests
        .iter()
        .filter(|manifest| manifest.native.generate_feature.is_some())
        .collect::<Vec<_>>();
    generation_manifests.sort_by_key(|manifest| manifest.open.order);
    writeln!(
        output,
        "// @generated by prisena-format-plugin-assets from plugins/formats/*/plugin.json; do not edit."
    )?;
    writeln!(
        output,
        "// Direct Bun tests default to the complete development catalog; Vite defines the selected application values."
    )?;
    writeln!(output)?;
    for manifest in manifests {
        writeln!(
            output,
            "declare const __PRISENA_FORMAT_{}__: boolean;",
            typescript_constant_suffix(&manifest.id)
        )?;
    }
    for manifest in &generation_manifests {
        writeln!(
            output,
            "declare const __PRISENA_GENERATE_{}__: boolean;",
            typescript_constant_suffix(&manifest.id)
        )?;
    }
    writeln!(output, "declare const __PRISENA_QUERY__: boolean;")?;
    writeln!(output)?;
    for manifest in manifests {
        let suffix = typescript_constant_suffix(&manifest.id);
        writeln!(
            output,
            "export const BUILD_FORMAT_{suffix} = typeof __PRISENA_FORMAT_{suffix}__ === \"undefined\" ? true : __PRISENA_FORMAT_{suffix}__;"
        )?;
    }
    writeln!(
        output,
        "export const BUILD_QUERY = typeof __PRISENA_QUERY__ === \"undefined\" ? true : __PRISENA_QUERY__;"
    )?;
    for manifest in &generation_manifests {
        let suffix = typescript_constant_suffix(&manifest.id);
        writeln!(
            output,
            "export const BUILD_GENERATE_{suffix} = typeof __PRISENA_GENERATE_{suffix}__ === \"undefined\" ? true : __PRISENA_GENERATE_{suffix}__;"
        )?;
    }
    writeln!(output)?;
    let generate_constants = generation_manifests
        .iter()
        .map(|manifest| {
            format!(
                "BUILD_GENERATE_{}",
                typescript_constant_suffix(&manifest.id)
            )
        })
        .collect::<Vec<_>>();
    writeln!(
        output,
        "export const BUILD_GENERATOR = {};",
        generate_constants.join(" || ")
    )?;
    writeln!(output)?;
    writeln!(
        output,
        "export const MANAGED_INSPECTION_FORMATS = Object.freeze(["
    )?;
    for manifest in manifests {
        writeln!(output, "  \"{}\",", manifest.id)?;
    }
    writeln!(output, "] as const);")?;
    writeln!(
        output,
        "export type ManagedBuildFormatId = typeof MANAGED_INSPECTION_FORMATS[number];"
    )?;
    writeln!(output)?;
    writeln!(
        output,
        "export const MANAGED_GENERATE_FORMATS = Object.freeze(["
    )?;
    for manifest in &generation_manifests {
        writeln!(output, "  \"{}\",", manifest.id)?;
    }
    writeln!(output, "] as const);")?;
    writeln!(
        output,
        "export type ManagedGenerateFormatId = typeof MANAGED_GENERATE_FORMATS[number];"
    )?;
    writeln!(output)?;
    writeln!(
        output,
        "export const BUILT_INSPECTION_FORMATS = Object.freeze(["
    )?;
    for manifest in manifests {
        let suffix = typescript_constant_suffix(&manifest.id);
        writeln!(
            output,
            "  ...(BUILD_FORMAT_{suffix} ? [\"{}\" as const] : []),",
            manifest.id
        )?;
    }
    writeln!(output, "]);")?;
    writeln!(output)?;
    writeln!(
        output,
        "export const BUILT_GENERATION_FORMATS = Object.freeze(["
    )?;
    for manifest in &generation_manifests {
        let suffix = typescript_constant_suffix(&manifest.id);
        writeln!(
            output,
            "  ...(BUILD_GENERATE_{suffix} ? [\"{}\" as const] : []),",
            manifest.id
        )?;
    }
    writeln!(output, "]);")?;
    writeln!(output)?;
    writeln!(
        output,
        "export function isBuiltInspectionFormat(value: string): value is ManagedBuildFormatId {{"
    )?;
    writeln!(
        output,
        "  return (BUILT_INSPECTION_FORMATS as readonly string[]).includes(value);"
    )?;
    writeln!(output, "}}")?;
    Ok(output)
}

fn render_bundled_frontends(manifests: &[PluginSourceManifest]) -> Result<String, Box<dyn Error>> {
    let mut output = String::new();
    writeln!(
        output,
        "// @generated by prisena-format-plugin-assets from plugins/formats/*/plugin.json; do not edit."
    )?;
    writeln!(output, "import {{")?;
    for manifest in manifests {
        writeln!(
            output,
            "  BUILD_FORMAT_{},",
            typescript_constant_suffix(&manifest.id)
        )?;
    }
    writeln!(output, "}} from \"../../buildSelection\";")?;
    writeln!(
        output,
        "import type {{ FormatFrontendModule }} from \"./types\";"
    )?;
    for manifest in manifests {
        let module_path = manifest
            .frontend
            .entry
            .strip_prefix("src/formats/frontend/")
            .and_then(|path| path.strip_suffix(".ts"))
            .ok_or("validated frontend entry lost its prefix")?;
        writeln!(
            output,
            "import {{ {} }} from \"./{}\";",
            manifest.frontend.module_export, module_path
        )?;
    }
    writeln!(output)?;
    writeln!(
        output,
        "/** The exact build-selected frontend module composition. */"
    )?;
    writeln!(
        output,
        "export const BUNDLED_FORMAT_FRONTEND_MODULES: readonly FormatFrontendModule[] = Object.freeze(["
    )?;
    for manifest in manifests {
        writeln!(
            output,
            "  ...(BUILD_FORMAT_{} ? [{}] : []),",
            typescript_constant_suffix(&manifest.id),
            manifest.frontend.module_export
        )?;
    }
    writeln!(output, "]);")?;
    Ok(output)
}

fn render_bundled_generators(manifests: &[PluginSourceManifest]) -> Result<String, Box<dyn Error>> {
    let generators = manifests
        .iter()
        .filter_map(|manifest| manifest.generator.as_ref().map(|source| (manifest, source)))
        .collect::<Vec<_>>();
    let mut output = String::new();
    writeln!(
        output,
        "// @generated by prisena-format-plugin-assets from plugins/formats/*/plugin.json; do not edit."
    )?;
    writeln!(output, "import {{")?;
    for (manifest, _) in &generators {
        writeln!(
            output,
            "  BUILD_GENERATE_{},",
            typescript_constant_suffix(&manifest.id)
        )?;
    }
    writeln!(output, "}} from \"../../buildSelection\";")?;
    writeln!(
        output,
        "import type {{ AnyFormatGeneratorContribution }} from \"./types\";"
    )?;
    for (_, source) in &generators {
        let module_path = source
            .entry
            .strip_prefix("src/formats/generator/")
            .and_then(|path| path.strip_suffix(".ts"))
            .ok_or("validated Generator entry lost its prefix")?;
        writeln!(
            output,
            "import {{ {} }} from \"./{}\";",
            source.module_export, module_path
        )?;
    }
    writeln!(output)?;
    writeln!(
        output,
        "/** The exact build-selected Generator contribution composition. */"
    )?;
    writeln!(
        output,
        "export const BUNDLED_FORMAT_GENERATOR_CONTRIBUTIONS: readonly AnyFormatGeneratorContribution[] = Object.freeze(["
    )?;
    for (manifest, source) in &generators {
        writeln!(
            output,
            "  ...(BUILD_GENERATE_{} ? [{}] : []),",
            typescript_constant_suffix(&manifest.id),
            source.module_export
        )?;
    }
    writeln!(output, "]);")?;
    Ok(output)
}

fn typescript_constant_suffix(id: &str) -> String {
    id.chars()
        .map(|character| {
            if character == '-' {
                '_'
            } else {
                character.to_ascii_uppercase()
            }
        })
        .collect()
}

/// The exact frontend target kind each managed format presents. The frontend
/// registry cross-checks its compiled modules against this generated mapping,
/// so an unknown format here is a build defect rather than a runtime guess.
fn frontend_format_catalog(
    catalog: &FunctionCatalogV1,
    manifests: &[PluginSourceManifest],
) -> Result<Vec<Value>, Box<dyn Error>> {
    let mut seen = BTreeSet::new();
    catalog
        .formats
        .iter()
        .map(|format| {
            if !seen.insert(format.format_id.as_str()) {
                return Err(format!("managed catalog repeats format {}", format.format_id).into());
            }
            let manifest = manifests
                .iter()
                .find(|manifest| manifest.id == format.format_id)
                .ok_or_else(|| format!("missing plugin source for {}", format.format_id))?;
            Ok(json!({
                "formatId": format.format_id,
                "targetKind": manifest.target_kind,
                "recognitionFunctionId": format.recognition_function_id,
                "frontendContractSha256": format.frontend_contract_sha256,
            }))
        })
        .collect()
}

fn frontend_source_catalog(manifests: &[PluginSourceManifest]) -> Vec<Value> {
    let mut ordered = manifests.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|manifest| manifest.open.order);
    ordered
        .into_iter()
        .map(|manifest| {
            json!({
                "formatId": manifest.id,
                "targetKind": manifest.target_kind,
                "inspectionFeature": manifest.native.inspection_feature,
                "queryFeature": manifest.native.query_feature,
                "generateFeature": manifest.native.generate_feature,
                "open": {
                    "order": manifest.open.order,
                    "icon": manifest.open.icon,
                    "label": manifest.open.label,
                    "hint": manifest.open.hint,
                    "picker": manifest.open.picker,
                    "apiMethod": manifest.open.api_method,
                    "start": manifest.open.start.as_ref().map(|start| json!({
                        "label": start.label,
                        "help": start.help,
                    })),
                },
            })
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
    let stale = generated
        .iter()
        .filter(|file| {
            fs::read(repository_root.join(&file.relative_path))
                .ok()
                .as_deref()
                != Some(&file.bytes[..])
        })
        .map(|file| file.relative_path.display().to_string())
        .collect::<Vec<_>>();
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

/// Replace each generated file through a sibling temporary and rename, so a
/// reader never observes a partially written constants module.
fn write_generated_files(
    repository_root: &Path,
    generated: &[GeneratedFile],
) -> Result<(), Box<dyn Error>> {
    for file in generated {
        let destination = repository_root.join(&file.relative_path);
        let parent = destination
            .parent()
            .ok_or("generated file path has no parent")?;
        fs::create_dir_all(parent)?;
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let temporary = parent.join(format!(
            ".{}.{}-{nonce}.tmp",
            destination
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or("generated file has no name")?,
            std::process::id()
        ));
        if let Err(error) =
            fs::write(&temporary, &file.bytes).and_then(|_| fs::rename(&temporary, &destination))
        {
            let _ = fs::remove_file(&temporary);
            return Err(error.into());
        }
    }
    check_generated_files(repository_root, generated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_generated_assets_are_current_and_exhaustive() {
        let generated = render_generated_files(&repository_root()).unwrap();
        check_generated_files(&repository_root(), &generated).unwrap();
        assert_eq!(generated.len(), 4);
        assert_eq!(
            generated[0].relative_path,
            Path::new(FRONTEND_CONSTANTS_PATH)
        );
        let text = String::from_utf8(generated[0].bytes.clone()).unwrap();
        assert!(text.contains("\"macos/aarch64\""));
        assert!(text.contains("\"macos/x86_64\""));
        assert!(text.contains("FORMAT_PLUGIN_FUNCTION_CATALOG_SHA256"));
        assert!(text.contains("FORMAT_PLUGIN_SOURCE_CATALOG"));
        let selection = String::from_utf8(generated[1].bytes.clone()).unwrap();
        assert!(selection.contains("MANAGED_INSPECTION_FORMATS"));
        assert!(selection.contains("BUILT_GENERATION_FORMATS"));
        let bundled = String::from_utf8(generated[2].bytes.clone()).unwrap();
        assert!(bundled.contains("parquetFrontendModule"));
        assert!(bundled.contains("hudiFrontendModule"));
        let generators = String::from_utf8(generated[3].bytes.clone()).unwrap();
        assert!(generators.contains("BUILD_GENERATE_AVRO"));
        assert!(generators.contains("avroGeneratorContribution"));
        assert!(generators.contains("BUILD_GENERATE_CSV"));
        assert!(generators.contains("csvGeneratorContribution"));
        assert!(generators.contains("BUILD_GENERATE_ICEBERG"));
        assert!(generators.contains("icebergGeneratorContribution"));
        assert!(generators.contains("BUILD_GENERATE_DELTA"));
        assert!(generators.contains("deltaGeneratorContribution"));
        assert!(generators.contains("BUILD_GENERATE_PARQUET"));
        assert!(generators.contains("parquetGeneratorContribution"));
    }

    #[test]
    fn write_replaces_the_constants_module_atomically() {
        let generated = render_generated_files(&repository_root()).unwrap();
        let root = std::env::temp_dir().join(format!(
            "prisena-format-plugin-assets-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(root.join("src-tauri/resources/format-plugins")).unwrap();
        fs::create_dir_all(root.join("src/formats/frontend")).unwrap();
        fs::create_dir_all(root.join("src/formats/generator")).unwrap();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join(FRONTEND_CONSTANTS_PATH), b"stale").unwrap();
        assert!(check_generated_files(&root, &generated).is_err());
        write_generated_files(&root, &generated).unwrap();
        assert_eq!(
            fs::read(root.join(FRONTEND_CONSTANTS_PATH)).unwrap(),
            generated[0].bytes
        );
        assert_eq!(
            fs::read(root.join(BUILD_SELECTION_PATH)).unwrap(),
            generated[1].bytes
        );
        assert_eq!(
            fs::read(root.join(BUNDLED_FRONTENDS_PATH)).unwrap(),
            generated[2].bytes
        );
        assert_eq!(
            fs::read(root.join(BUNDLED_GENERATORS_PATH)).unwrap(),
            generated[3].bytes
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn generated_frontend_diagnostics_come_from_the_rust_schema() {
        let schema = startup_contract_schema().unwrap();
        let codes = schema_enum(&schema, "StartupAdmissionDiagnosticCode").unwrap();
        assert_eq!(codes.len(), 57);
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
        let manifests = load_plugin_source_manifests(&repository_root()).unwrap();
        validate_plugin_source_manifests(&repository_root(), &manifests).unwrap();
        let formats = frontend_format_catalog(&catalog, &manifests).unwrap();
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
    fn source_manifests_are_closed_and_match_the_managed_catalog() {
        let manifests = load_plugin_source_manifests(&repository_root()).unwrap();
        validate_plugin_source_manifests(&repository_root(), &manifests).unwrap();
        assert_eq!(manifests.len(), 8);
        assert_eq!(
            manifests
                .iter()
                .filter_map(|manifest| manifest.native.generate_feature.as_deref())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([
                "generate-avro",
                "generate-csv",
                "generate-delta",
                "generate-iceberg",
                "generate-paimon",
                "generate-parquet",
            ])
        );
        assert_eq!(
            manifests
                .iter()
                .filter(|manifest| manifest.generator.is_some())
                .map(|manifest| manifest.id.as_str())
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(["avro", "csv", "delta", "iceberg", "paimon", "parquet"])
        );
    }

    #[test]
    fn source_manifest_drift_and_unknown_fields_fail_before_generation() {
        let root = repository_root();
        let manifests = load_plugin_source_manifests(&root).unwrap();

        let mut missing_function = manifests.clone();
        missing_function[0].functions.pop();
        assert!(validate_plugin_source_manifests(&root, &missing_function).is_err());

        let mut duplicate_order = manifests.clone();
        duplicate_order[1].open.order = duplicate_order[0].open.order;
        assert!(validate_plugin_source_manifests(&root, &duplicate_order).is_err());

        let parquet_generator = manifests
            .iter()
            .find(|manifest| manifest.id == "parquet")
            .and_then(|manifest| manifest.generator.clone())
            .unwrap();
        let mut generator_without_function = manifests.clone();
        generator_without_function
            .iter_mut()
            .find(|manifest| manifest.id == "hudi")
            .unwrap()
            .generator = Some(parquet_generator.clone());
        assert!(validate_plugin_source_manifests(&root, &generator_without_function).is_err());
        let mut unsafe_generator = manifests.clone();
        unsafe_generator
            .iter_mut()
            .find(|manifest| manifest.id == "parquet")
            .unwrap()
            .generator
            .as_mut()
            .unwrap()
            .entry = "../parquet.ts".into();
        assert!(validate_plugin_source_manifests(&root, &unsafe_generator).is_err());

        let unknown = br#"{
            "schemaVersion":"prisena-format-plugin-source-v1",
            "id":"test",
            "targetKind":"parquetFile",
            "frontend":{"entry":"src/formats/frontend/parquet.ts","moduleExport":"parquetFrontendModule"},
            "native":{"inspectionFeature":"format-test","queryFeature":null,"generateFeature":null},
            "open":{"order":999,"icon":"parquet","label":"app.parquetFile","hint":"app.parquetExtensions","picker":"file","apiMethod":"pickParquet","start":null},
            "functions":[],
            "unexpected":true
        }"#;
        assert!(serde_json::from_slice::<PluginSourceManifest>(unknown).is_err());
    }
}
