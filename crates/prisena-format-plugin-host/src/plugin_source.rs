//! Repository source declarations used by the authoring and build tools.
//!
//! Loading these facts grants no native authority and executes no plugin code.
//! The runtime continues to admit only its fixed packaged inventory.

use prisena_format_plugin_contract::{
    InspectionTargetKindV1, Sha256Digest, managed_function_catalog_v1,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::error::Error;
use std::fs;
use std::path::Path;

const PLUGIN_SOURCE_SCHEMA_V1: &str = "prisena-format-plugin-source-v1";
pub const PLUGIN_SOURCE_SCHEMA_V2: &str = "prisena-format-plugin-source-v2";
const PLUGIN_SOURCE_ROOT: &str = "plugins/formats";
const MAX_PLUGIN_SOURCE_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginSourceManifest {
    pub schema_version: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Vec<PluginCapability>>,
    #[serde(default)]
    pub frontend_profile: Option<PluginProfileSource>,
    pub target_kind: String,
    pub frontend: PluginFrontendSource,
    #[serde(default)]
    pub frontend_capabilities: Option<PluginFrontendSource>,
    pub generator: Option<PluginFrontendSource>,
    pub native: PluginNativeSource,
    pub open: PluginOpenSource,
    pub functions: Vec<String>,
}

/// Product capabilities are distinct from the operation classes used for RPC.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PluginCapability {
    Open,
    MetadataPreview,
    DataPreview,
    Query,
    Generate,
}

impl PluginSourceManifest {
    pub fn format_id(&self) -> &str {
        self.format_id.as_deref().unwrap_or(&self.id)
    }

    pub fn is_complete_plugin(&self) -> bool {
        self.schema_version == PLUGIN_SOURCE_SCHEMA_V2
    }

    pub fn provides(&self, capability: PluginCapability) -> bool {
        self.capabilities
            .as_ref()
            .is_some_and(|capabilities| capabilities.contains(&capability))
    }
}

/// The accepted Parquet operation vocabulary for each independently optional
/// contribution. Prerequisite closure is still checked against the contract.
pub fn parquet_capability_functions(capability: PluginCapability) -> &'static [&'static str] {
    match capability {
        PluginCapability::Open => &["parquet.recognize", "parquet.open"],
        PluginCapability::MetadataPreview => &[
            "parquet.schema",
            "parquet.row-groups",
            "parquet.column-chunks",
            "parquet.pages",
            "parquet.quick-look",
            "parquet.page-introspect",
        ],
        PluginCapability::DataPreview => &["parquet.preview"],
        PluginCapability::Query => &["parquet.query"],
        PluginCapability::Generate => &["parquet.generate"],
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginFrontendSource {
    pub entry: String,
    pub module_export: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginNativeSource {
    pub inspection_feature: String,
    pub query_feature: Option<String>,
    pub generate_feature: Option<String>,
    #[serde(default)]
    pub adapter: Option<PluginNativeAdapterSource>,
    #[serde(default)]
    pub worker_group_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginNativeAdapterSource {
    pub entry: String,
    pub factory: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginProfileSource {
    pub profile_id: String,
    pub sha256: Sha256Digest,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginOpenSource {
    pub order: u16,
    pub icon: String,
    pub label: String,
    pub hint: String,
    pub picker: String,
    pub api_method: String,
    pub start: Option<PluginStartSource>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginStartSource {
    pub label: String,
    pub help: String,
}

pub fn load_plugin_source_manifests(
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

pub fn read_plugin_source_catalog(
    repository_root: &Path,
) -> Result<Vec<PluginSourceManifest>, Box<dyn Error>> {
    let manifests = load_plugin_source_manifests(repository_root)?;
    validate_plugin_source_manifests(repository_root, &manifests)?;
    Ok(manifests)
}

pub fn validate_plugin_source_manifests(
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
        .map(PluginSourceManifest::format_id)
        .collect::<BTreeSet<_>>();
    if manifest_formats != catalog_formats {
        return Err("format plugin source ids do not match the managed format catalog".into());
    }
    let mut plugin_ids = BTreeSet::new();
    let mut provider_ids = BTreeSet::from(["prisena.default-worker.v1"]);
    let mut target_kinds = BTreeSet::new();
    let mut open_orders = BTreeSet::new();
    for manifest in manifests {
        if !plugin_ids.insert(manifest.id.as_str()) {
            return Err(format!("duplicate plugin identity {}", manifest.id).into());
        }
        if manifest.schema_version != PLUGIN_SOURCE_SCHEMA_V1 && !manifest.is_complete_plugin() {
            return Err(format!("unsupported plugin source schema for {}", manifest.id).into());
        }
        if manifest.is_complete_plugin() {
            let provider = manifest
                .native
                .worker_group_id
                .as_deref()
                .ok_or("complete plugin lacks its provider identity")?;
            if !prisena_format_plugin_contract::grpc::valid_wire_id(provider, 96)
                || !provider_ids.insert(provider)
            {
                return Err("invalid or duplicate plugin provider identity".into());
            }
            if manifest.format_id.as_deref() != Some("parquet")
                || manifest.target_kind != "parquetFile"
            {
                return Err("complete plugin migration is currently limited to Parquet".into());
            }
            let capabilities = manifest
                .capabilities
                .as_ref()
                .ok_or("complete plugin lacks capabilities")?;
            let unique = capabilities.iter().copied().collect::<BTreeSet<_>>();
            if unique.len() != capabilities.len() || !unique.contains(&PluginCapability::Open) {
                return Err("plugin capabilities must be unique and include Open".into());
            }
            let expected = unique
                .into_iter()
                .flat_map(parquet_capability_functions)
                .copied()
                .map(str::to_owned)
                .collect::<BTreeSet<_>>();
            if manifest.functions.iter().cloned().collect::<BTreeSet<_>>() != expected
                || manifest.functions.len() != expected.len()
            {
                return Err("plugin Functions do not match its declared capabilities".into());
            }
            let profile = manifest
                .frontend_profile
                .as_ref()
                .ok_or("complete plugin lacks its frontend profile binding")?;
            let format = catalog
                .formats
                .iter()
                .find(|format| format.format_id == manifest.format_id())
                .ok_or("unknown plugin format")?;
            if profile.profile_id != "frontend.parquet.v1"
                || profile.sha256 != format.frontend_contract_sha256
            {
                return Err("plugin frontend/native profile binding disagrees with the compiled Parquet contract".into());
            }
            let adapter = manifest
                .native
                .adapter
                .as_ref()
                .ok_or("complete plugin lacks its native adapter")?;
            let adapter_path = Path::new(&adapter.entry);
            if !adapter
                .entry
                .starts_with("crates/prisena-default-worker/src/")
                || adapter_path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    != Some("rs")
                || !adapter.entry.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'_' | b'-')
                })
                || !valid_typescript_identifier(&adapter.factory)
            {
                return Err("invalid plugin native adapter source".into());
            }
            reject_symlink_ancestors(repository_root, adapter_path)?;
            let source = fs::read_to_string(repository_root.join(adapter_path))?;
            if !source.contains(&format!("struct {}", adapter.factory)) {
                return Err("plugin native adapter factory is missing".into());
            }
            let capabilities = manifest
                .frontend_capabilities
                .as_ref()
                .ok_or("complete plugin lacks its typed frontend capabilities")?;
            validate_typescript_entry(
                repository_root,
                &manifest.id,
                capabilities,
                "src/formats/frontend/",
                "capability",
            )?;
        } else if manifest.format_id.is_some()
            || manifest.capabilities.is_some()
            || manifest.frontend_profile.is_some()
            || manifest.native.adapter.is_some()
            || manifest.frontend_capabilities.is_some()
            || manifest.native.worker_group_id.is_some()
        {
            return Err("V1 source declarations cannot contain V2 plugin fields".into());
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
        if !target_kinds.insert(manifest.target_kind.as_str()) && manifest.format_id() != "parquet"
        {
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
        if manifest.is_complete_plugin()
            && manifest.provides(PluginCapability::Generate) != manifest.generator.is_some()
        {
            return Err(
                "plugin Generate requires matching frontend options and native writer".into(),
            );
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
            .filter(|function| function.owner_format_id == manifest.format_id())
            .map(|function| function.function_id.clone())
            .collect::<Vec<_>>();
        if (!manifest.is_complete_plugin() && manifest.functions != expected_functions)
            || manifest
                .functions
                .iter()
                .any(|function| !expected_functions.contains(function))
            || catalog
                .functions
                .iter()
                .filter(|function| manifest.functions.contains(&function.function_id))
                .any(|function| {
                    function
                        .requires
                        .iter()
                        .any(|required| !manifest.functions.contains(required))
                })
        {
            return Err(format!(
                "plugin {} functions do not match the managed catalog",
                manifest.id
            )
            .into());
        }
        let query_function = format!("{}.query", manifest.format_id());
        if manifest.native.query_feature.is_some() != manifest.functions.contains(&query_function) {
            return Err(format!(
                "plugin {} Query declaration disagrees with its Functions",
                manifest.id
            )
            .into());
        }
        let generate_function = format!("{}.generate", manifest.format_id());
        if manifest.native.generate_feature.is_some()
            != manifest.functions.contains(&generate_function)
        {
            return Err(format!(
                "plugin {} Generate declaration disagrees with its Functions",
                manifest.id
            )
            .into());
        }
        if manifest.native.inspection_feature != format!("format-{}", manifest.format_id())
            || manifest
                .native
                .query_feature
                .as_deref()
                .is_some_and(|feature| feature != "query")
            || manifest
                .native
                .generate_feature
                .as_deref()
                .is_some_and(|feature| feature != format!("generate-{}", manifest.format_id()))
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
        || !matches!(
            path.extension().and_then(|extension| extension.to_str()),
            Some("ts" | "tsx")
        )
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

pub fn valid_plugin_id(value: &str) -> bool {
    valid_kebab_identifier(value)
}

/// Build-generated routing facts, independent of engine or frontend code.
/// Presence here is not selection or runtime availability; the native
/// supervisor must still resolve the exact provider in its admitted inventory.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompiledPluginIdentity {
    pub plugin_id: String,
    pub format_id: String,
    pub provider_id: String,
}

pub fn compiled_plugin_identity(id: &str) -> Option<&'static CompiledPluginIdentity> {
    static COMPILED: std::sync::LazyLock<Vec<CompiledPluginIdentity>> =
        std::sync::LazyLock::new(|| {
            serde_json::from_str(include_str!("compiled_plugins.generated.json"))
                .expect("the checked generated plugin identity catalog must decode")
        });
    COMPILED.iter().find(|plugin| plugin.plugin_id == id)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn repository() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
    }

    #[test]
    fn full_and_open_only_parquet_declarations_share_a_format_without_sharing_identity() {
        let mut sources = read_plugin_source_catalog(repository()).unwrap();
        let mut minimal = sources
            .iter()
            .find(|source| source.id == "parquet")
            .unwrap()
            .clone();
        minimal.id = "parquet-open-only".into();
        minimal.open.order = 999;
        minimal.native.worker_group_id = Some("prisena.parquet.open-only".into());
        minimal.capabilities = Some(vec![PluginCapability::Open]);
        minimal.functions = vec!["parquet.open".into(), "parquet.recognize".into()];
        minimal.native.query_feature = None;
        minimal.native.generate_feature = None;
        minimal.generator = None;
        sources.push(minimal);
        validate_plugin_source_manifests(repository(), &sources).unwrap();

        let mut invalid = sources.clone();
        invalid.last_mut().unwrap().capabilities = Some(vec![]);
        assert!(
            validate_plugin_source_manifests(repository(), &invalid)
                .unwrap_err()
                .to_string()
                .contains("include Open")
        );
        let mut invalid = sources.clone();
        invalid.last_mut().unwrap().id = "parquet".into();
        assert!(
            validate_plugin_source_manifests(repository(), &invalid)
                .unwrap_err()
                .to_string()
                .contains("duplicate plugin identity")
        );
        let mut invalid = sources.clone();
        invalid.last_mut().unwrap().native.worker_group_id =
            Some("prisena.plugin.parquet.v1".into());
        assert!(
            validate_plugin_source_manifests(repository(), &invalid)
                .unwrap_err()
                .to_string()
                .contains("duplicate plugin provider")
        );
        let mut invalid = sources.clone();
        invalid
            .last_mut()
            .unwrap()
            .frontend_profile
            .as_mut()
            .unwrap()
            .sha256 = Sha256Digest("0".repeat(64));
        assert!(
            validate_plugin_source_manifests(repository(), &invalid)
                .unwrap_err()
                .to_string()
                .contains("profile binding")
        );
        let mut invalid = sources.clone();
        invalid.last_mut().unwrap().frontend_capabilities = None;
        assert!(
            validate_plugin_source_manifests(repository(), &invalid)
                .unwrap_err()
                .to_string()
                .contains("typed frontend capabilities")
        );
        let mut invalid = sources;
        invalid
            .last_mut()
            .unwrap()
            .native
            .adapter
            .as_mut()
            .unwrap()
            .factory = "MissingAdapter".into();
        assert!(
            validate_plugin_source_manifests(repository(), &invalid)
                .unwrap_err()
                .to_string()
                .contains("factory is missing")
        );
    }
}
