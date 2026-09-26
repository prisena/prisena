//! Build the checked frontend identity constants.
//!
//! Source declarations and the managed contract catalog generate frontend and
//! native registration plus checked shared identities. The Application Build
//! Plan renders runtime inventories/package manifests from the built Workers;
//! repository-owned source manifests remain under plugins/formats.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use prisena_format_plugin_host::contract::{
    CAPABILITY_DIRECTORY_SCHEMA_V1, FunctionCatalogV1, OPERATION_CONTRACT_VERSION_V2,
    PlatformIdentity, managed_function_catalog_sha256, managed_function_catalog_v1,
    managed_startup_contract_artifacts_v1, managed_startup_contract_identity_v1,
};
use prisena_format_plugin_host::plugin_source::{
    PluginCapability, PluginSourceManifest, load_plugin_source_manifests,
    parquet_capability_functions, validate_plugin_source_manifests,
};
use serde_json::{Value, json};

const FRONTEND_CONSTANTS_PATH: &str =
    "src-tauri/resources/format-plugins/formatPluginStartup.generated.ts";
const BUILD_SELECTION_PATH: &str = "src/buildSelection.ts";
const BUNDLED_FRONTENDS_PATH: &str = "src/formats/frontend/bundled.generated.ts";
const BUNDLED_GENERATORS_PATH: &str = "src/formats/generator/bundled.generated.ts";
const BUNDLED_PLUGINS_PATH: &str = "src/formats/frontend/plugins.generated.ts";
const NATIVE_PLUGINS_PATH: &str = "crates/prisena-default-worker/src/plugin_factories.generated.rs";
const COMPILED_PLUGINS_PATH: &str =
    "crates/prisena-format-plugin-host/src/compiled_plugins.generated.json";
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
    // Parsing/emitting declarations never evaluates plugin JavaScript. The
    // build planner invokes this same check before admitting a source snapshot.
    let status = std::process::Command::new("node")
        .arg(repository_root.join("scripts/ci/plugin-sdk-contract.mjs"))
        .arg("check")
        .current_dir(&repository_root)
        .status()?;
    if !status.success() {
        return Err("public SDK declaration snapshot is stale".into());
    }
    let generated = match mode {
        Mode::Check => render_generated_files(&repository_root)?,
        Mode::Write => render_authoring_files(&repository_root)?,
    };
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

fn render_generated_files(repository_root: &Path) -> Result<Vec<GeneratedFile>, Box<dyn Error>> {
    let manifests = load_plugin_source_manifests(repository_root)?;
    validate_plugin_source_manifests(repository_root, &manifests)?;
    render_from_validated_manifests(repository_root, &manifests)
}

fn render_authoring_files(repository_root: &Path) -> Result<Vec<GeneratedFile>, Box<dyn Error>> {
    let mut manifests = load_plugin_source_manifests(repository_root)?;
    let digest = prisena_format_plugin_host::contract::managed_frontend_contracts_v1()
        .into_iter()
        .find(|entry| entry.format_id == "parquet")
        .ok_or("missing Parquet SDK identity")?
        .digest_sha256;
    let mut derived = Vec::new();
    for manifest in &mut manifests {
        if !manifest.is_complete_plugin() {
            continue;
        }
        let profile = manifest
            .frontend_profile
            .as_mut()
            .ok_or("complete plugin lacks frontend profile")?;
        if profile.profile_id != "frontend.parquet.v2" {
            return Err("unknown authored frontend profile".into());
        }
        profile.sha256 = digest.clone();
        let relative_path = PathBuf::from(format!("plugins/formats/{}/plugin.json", manifest.id));
        let mut source: Value =
            serde_json::from_slice(&fs::read(repository_root.join(&relative_path))?)?;
        source["frontendProfile"] =
            json!({ "profileId": profile.profile_id, "sha256": profile.sha256 });
        let mut bytes = serde_json::to_vec_pretty(&source)?;
        bytes.push(b'\n');
        derived.push(GeneratedFile {
            relative_path,
            bytes,
        });
    }
    // Validate the whole prospective set before writing any derived manifest.
    validate_plugin_source_manifests(repository_root, &manifests)?;
    derived.extend(render_from_validated_manifests(
        repository_root,
        &manifests,
    )?);
    Ok(derived)
}

fn render_from_validated_manifests(
    _repository_root: &Path,
    manifests: &[PluginSourceManifest],
) -> Result<Vec<GeneratedFile>, Box<dyn Error>> {
    // V1 build files name formats. Their explicit migration mapping remains
    // the repository's same-named contribution; additional plugins are selected
    // by the plugin build composition rather than by directory order.
    let legacy = manifests
        .iter()
        .filter(|manifest| manifest.id == manifest.format_id())
        .cloned()
        .collect::<Vec<_>>();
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
            bytes: render_frontend_constants(&expected_identities, &legacy, manifests)?
                .into_bytes(),
        },
        GeneratedFile {
            relative_path: BUILD_SELECTION_PATH.into(),
            bytes: render_build_selection(manifests)?.into_bytes(),
        },
        GeneratedFile {
            relative_path: BUNDLED_FRONTENDS_PATH.into(),
            bytes: render_bundled_frontends(&legacy)?.into_bytes(),
        },
        GeneratedFile {
            relative_path: BUNDLED_GENERATORS_PATH.into(),
            bytes: render_bundled_generators(&legacy)?.into_bytes(),
        },
        GeneratedFile {
            relative_path: BUNDLED_PLUGINS_PATH.into(),
            bytes: render_plugin_frontends(manifests)?.into_bytes(),
        },
        GeneratedFile {
            relative_path: NATIVE_PLUGINS_PATH.into(),
            bytes: render_native_plugins(manifests)?.into_bytes(),
        },
        GeneratedFile {
            relative_path: COMPILED_PLUGINS_PATH.into(),
            bytes: serde_json::to_vec_pretty(&manifests.iter().filter(|plugin| plugin.is_complete_plugin()).map(|plugin| json!({
                "pluginId": plugin.id, "formatId": plugin.format_id(), "providerId": plugin.native.worker_group_id,
            })).collect::<Vec<_>>())?,
        },
    ])
}

fn frontend_import_path(entry: &str) -> Result<&str, Box<dyn Error>> {
    entry
        .strip_prefix("src/formats/frontend/")
        .and_then(|path| {
            path.strip_suffix(".tsx")
                .or_else(|| path.strip_suffix(".ts"))
        })
        .ok_or_else(|| "invalid validated frontend entry".into())
}

fn render_plugin_frontends(manifests: &[PluginSourceManifest]) -> Result<String, Box<dyn Error>> {
    let mut output = String::from("// @generated by prisena-format-plugin-assets; do not edit.\n");
    writeln!(
        output,
        "import {{ BUILD_FORMAT_PARQUET, BUILD_QUERY, BUILD_GENERATE_PARQUET }} from \"../../buildSelection\";"
    )?;
    writeln!(
        output,
        "import {{ defineParquetPlugin, type CompiledParquetPlugin, type ParquetPluginDeclaration }} from \"./pluginCapabilities\";"
    )?;
    let capabilities = [
        PluginCapability::Open,
        PluginCapability::MetadataPreview,
        PluginCapability::DataPreview,
        PluginCapability::Query,
        PluginCapability::Generate,
    ]
    .map(|capability| (capability, parquet_capability_functions(capability)))
    .into_iter()
    .collect::<BTreeMap<_, _>>();
    writeln!(
        output,
        "export const PARQUET_CAPABILITY_FUNCTIONS = {} as const;",
        serde_json::to_string_pretty(&capabilities)?
    )?;
    let plugins = manifests
        .iter()
        .filter(|manifest| manifest.is_complete_plugin())
        .collect::<Vec<_>>();
    for (index, plugin) in plugins.iter().enumerate() {
        let capabilities = plugin
            .frontend_capabilities
            .as_ref()
            .ok_or("missing frontend capabilities")?;
        writeln!(
            output,
            "import {{ {} as frontend{index} }} from \"./{}\";",
            plugin.frontend.module_export,
            frontend_import_path(&plugin.frontend.entry)?
        )?;
        writeln!(
            output,
            "import {{ {} as capabilities{index} }} from \"./{}\";",
            capabilities.module_export,
            frontend_import_path(&capabilities.entry)?
        )?;
        let suffix = typescript_constant_suffix(&plugin.id);
        writeln!(
            output,
            "declare const __PRISENA_PLUGIN_SELECTED_{suffix}__: boolean;"
        )?;
        for (name, capability, fallback) in [
            ("QUERY", PluginCapability::Query, "BUILD_QUERY"),
            (
                "GENERATE",
                PluginCapability::Generate,
                "BUILD_GENERATE_PARQUET",
            ),
        ] {
            writeln!(
                output,
                "declare const __PRISENA_PLUGIN_{name}_{suffix}__: boolean;\nconst {name}_{index} = typeof __PRISENA_PLUGIN_{name}_{suffix}__ === \"undefined\" ? {} : __PRISENA_PLUGIN_{name}_{suffix}__;",
                if plugin.provides(capability) {
                    fallback
                } else {
                    "false"
                }
            )?;
        }
        writeln!(
            output,
            "const selected{index} = typeof __PRISENA_PLUGIN_SELECTED_{suffix}__ === \"undefined\" ? {} : __PRISENA_PLUGIN_SELECTED_{suffix}__;",
            if plugin.id == plugin.format_id() {
                "BUILD_FORMAT_PARQUET"
            } else {
                "false"
            }
        )?;
        let profile = plugin
            .frontend_profile
            .as_ref()
            .ok_or("missing frontend profile")?;
        let declaration = json!({
            "pluginId": plugin.id, "providerId": plugin.native.worker_group_id,
            "legacyDefault": plugin.id == plugin.format_id(),
            "formatId": plugin.format_id(), "targetKind": plugin.target_kind,
            "functionIds": plugin.functions, "capabilities": plugin.capabilities,
            "frontendProfile": {"profileId": profile.profile_id, "sha256": profile.sha256},
        });
        writeln!(
            output,
            "const declaration{index}: ParquetPluginDeclaration = {};",
            serde_json::to_string_pretty(&declaration)?
        )?;
    }
    writeln!(
        output,
        "export const BUNDLED_PARQUET_PLUGINS: readonly CompiledParquetPlugin[] = Object.freeze(["
    )?;
    for (index, plugin) in plugins.iter().enumerate() {
        let mut contributions = vec![format!("open: capabilities{index}.open")];
        for (capability, name) in [
            (PluginCapability::MetadataPreview, "metadataPreview"),
            (PluginCapability::DataPreview, "dataPreview"),
        ] {
            if plugin.provides(capability) {
                contributions.push(format!("{name}: capabilities{index}.{name}"));
            }
        }
        for (capability, name, selected) in [
            (PluginCapability::Query, "query", "QUERY"),
            (PluginCapability::Generate, "generate", "GENERATE"),
        ] {
            if plugin.provides(capability) {
                contributions.push(format!(
                    "...({selected}_{index} ? {{ {name}: capabilities{index}.{name} }} : {{}})"
                ));
            }
        }
        writeln!(
            output,
            "  ...(selected{index} ? [defineParquetPlugin({{ ...declaration{index},\n    functionIds: declaration{index}.functionIds.filter(id => (!id.endsWith(\".query\") || QUERY_{index}) && (!id.endsWith(\".generate\") || GENERATE_{index})),\n    capabilities: declaration{index}.capabilities.filter(name => (name !== \"query\" || QUERY_{index}) && (name !== \"generate\" || GENERATE_{index})),\n  }}, frontend{index}, {{ {} }})] : []),",
            contributions.join(", ")
        )?;
    }
    writeln!(output, "]);\n")?;
    Ok(output)
}

fn render_native_plugins(manifests: &[PluginSourceManifest]) -> Result<String, Box<dyn Error>> {
    let plugins = manifests
        .iter()
        .filter(|manifest| manifest.is_complete_plugin())
        .collect::<Vec<_>>();
    let mut modules = BTreeMap::new();
    for plugin in &plugins {
        let entry = &plugin
            .native
            .adapter
            .as_ref()
            .ok_or("missing native adapter")?
            .entry;
        let next = modules.len();
        modules.entry(entry.as_str()).or_insert(next);
    }
    let mut output = String::from("// @generated by prisena-format-plugin-assets; do not edit.\n");
    for (entry, index) in &modules {
        let path = entry
            .strip_prefix("crates/prisena-default-worker/src/")
            .ok_or("invalid native source")?;
        let selection = plugins
            .iter()
            .filter(|plugin| {
                plugin
                    .native
                    .adapter
                    .as_ref()
                    .is_some_and(|adapter| adapter.entry == *entry)
            })
            .map(|plugin| format!("prisena_plugin = \"{}\"", plugin.id))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(
            output,
            "#[cfg(any(not(prisena_plugin_selected), {selection}))]\n#[path = \"{path}\"]\npub(crate) mod implementation_{index};"
        )?;
    }
    let primary = plugins
        .iter()
        .find(|plugin| plugin.id == "parquet")
        .ok_or("missing V1 Parquet build mapping")?;
    let primary_adapter = primary
        .native
        .adapter
        .as_ref()
        .ok_or("missing native adapter")?;
    writeln!(
        output,
        "#[cfg(not(prisena_plugin_selected))]\npub(crate) use implementation_{} as primary_parquet;",
        modules[primary_adapter.entry.as_str()]
    )?;
    writeln!(
        output,
        "pub(crate) fn create(plugin_id: &str, admission: std::sync::Arc<crate::session_admission::SessionAdmission>) -> Option<std::sync::Arc<dyn crate::adapter::DefaultFormatAdapter>> {{\n    match plugin_id {{"
    )?;
    for plugin in &plugins {
        let adapter = plugin
            .native
            .adapter
            .as_ref()
            .ok_or("missing native adapter")?;
        writeln!(
            output,
            "        #[cfg(any(not(prisena_plugin_selected), prisena_plugin = \"{}\"))]\n        \"{}\" => Some(std::sync::Arc::new(implementation_{}::{}::new(admission))),",
            plugin.id,
            plugin.id,
            modules[adapter.entry.as_str()],
            adapter.factory
        )?;
    }
    writeln!(output, "        _ => None,\n    }}\n}}")?;
    writeln!(
        output,
        "pub(crate) fn functions(plugin_id: &str) -> Option<&'static [&'static str]> {{\n    match plugin_id {{"
    )?;
    for plugin in &plugins {
        writeln!(
            output,
            "        #[cfg(any(not(prisena_plugin_selected), prisena_plugin = \"{}\"))]\n        \"{}\" => Some(&{}),",
            plugin.id,
            plugin.id,
            serde_json::to_string(&plugin.functions)?
        )?;
    }
    writeln!(output, "        _ => None,\n    }}\n}}")?;
    writeln!(
        output,
        "pub(crate) fn provider(plugin_id: &str) -> Option<&'static str> {{\n    match plugin_id {{"
    )?;
    for plugin in &plugins {
        writeln!(
            output,
            "        #[cfg(any(not(prisena_plugin_selected), prisena_plugin = \"{}\"))]\n        \"{}\" => Some(\"{}\"),",
            plugin.id,
            plugin.id,
            plugin
                .native
                .worker_group_id
                .as_deref()
                .ok_or("missing provider")?
        )?;
    }
    writeln!(output, "        _ => None,\n    }}\n}}")?;
    let mut formatter = std::process::Command::new("rustfmt")
        .args([
            "--edition",
            "2024",
            "--emit",
            "stdout",
            "--config",
            "skip_children=true",
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    std::io::Write::write_all(
        &mut formatter.stdin.take().ok_or("rustfmt input unavailable")?,
        output.as_bytes(),
    )?;
    let formatted = formatter.wait_with_output()?;
    if !formatted.status.success() {
        return Err("generated native plugin composition could not be formatted".into());
    }
    Ok(String::from_utf8(formatted.stdout)?)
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
    all_manifests: &[PluginSourceManifest],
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
    writeln!(output, "  \"{OPERATION_CONTRACT_VERSION_V2}\" as const;")?;
    writeln!(output)?;
    writeln!(
        output,
        "/** Managed format identities; complete plugin ownership is declared separately. */"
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
    let plugins = all_manifests
        .iter()
        .filter(|manifest| manifest.is_complete_plugin())
        .collect::<Vec<_>>();
    for plugin in &plugins {
        writeln!(
            output,
            "declare const __PRISENA_PLUGIN_SELECTED_{}__: boolean;",
            typescript_constant_suffix(&plugin.id)
        )?;
    }
    writeln!(
        output,
        "export const COMPLETE_PLUGIN_SOURCE_CATALOG = Object.freeze(["
    )?;
    for plugin in plugins {
        let suffix = typescript_constant_suffix(&plugin.id);
        let value = json!({ "pluginId": plugin.id, "formatId": plugin.format_id(),
            "providerId": plugin.native.worker_group_id,
            "capabilities": plugin.capabilities,
            "legacyDefault": plugin.id == plugin.format_id() });
        // Undefined build constants retain the full authoring catalog in Vite
        // config and Bun tests. A selected application emits only its admitted
        // plugin metadata; an omitted plugin leaves no identity in JS output.
        writeln!(
            output,
            "  ...((typeof __PRISENA_PLUGIN_SELECTED_{suffix}__ === \"undefined\" || __PRISENA_PLUGIN_SELECTED_{suffix}__) ? [{}] : []),",
            serde_json::to_string_pretty(&value)?
        )?;
    }
    writeln!(output, "] as const);")?;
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

fn render_build_selection(all: &[PluginSourceManifest]) -> Result<String, Box<dyn Error>> {
    let manifests = all
        .iter()
        .filter(|manifest| manifest.id == manifest.format_id())
        .cloned()
        .collect::<Vec<_>>();
    let manifests = &manifests;
    let mut output = String::new();
    let catalog = managed_function_catalog_v1();
    // Stable build constants describe the compiled vocabulary. A source that
    // omits its writer still exports the constant with a false value.
    let mut generation_manifests = manifests
        .iter()
        .filter(|manifest| {
            catalog.functions.iter().any(|function| {
                function.function_id == format!("{}.generate", manifest.format_id())
            })
        })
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
    for plugin in all.iter().filter(|plugin| plugin.is_complete_plugin()) {
        writeln!(
            output,
            "declare const __PRISENA_PLUGIN_SELECTED_{}__: boolean;",
            typescript_constant_suffix(&plugin.id)
        )?;
    }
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
            "export const BUILD_GENERATE_{suffix} = {} && (typeof __PRISENA_GENERATE_{suffix}__ === \"undefined\" ? true : __PRISENA_GENERATE_{suffix}__);",
            all.iter()
                .any(|source| source.format_id() == manifest.format_id()
                    && source.native.generate_feature.is_some())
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
    writeln!(
        output,
        "export const BUILT_PLUGIN_IDS: readonly string[] = Object.freeze(["
    )?;
    for plugin in all.iter().filter(|plugin| plugin.is_complete_plugin()) {
        let suffix = typescript_constant_suffix(&plugin.id);
        let fallback = if plugin.id == plugin.format_id() {
            "BUILD_FORMAT_PARQUET"
        } else {
            "false"
        };
        writeln!(
            output,
            "  ...((typeof __PRISENA_PLUGIN_SELECTED_{suffix}__ === \"undefined\" ? {fallback} : __PRISENA_PLUGIN_SELECTED_{suffix}__) ? [\"{}\"] : []),",
            plugin.id
        )?;
    }
    writeln!(output, "]);")?;
    Ok(output)
}

fn render_bundled_frontends(manifests: &[PluginSourceManifest]) -> Result<String, Box<dyn Error>> {
    let mut output = String::new();
    writeln!(
        output,
        "// @generated by prisena-format-plugin-assets from plugins/formats/*/plugin.json; do not edit."
    )?;
    writeln!(output, "import {{")?;
    for manifest in manifests
        .iter()
        .filter(|manifest| !manifest.is_complete_plugin())
    {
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
    writeln!(
        output,
        "import {{ BUNDLED_PARQUET_PLUGINS }} from \"./plugins.generated\";"
    )?;
    for manifest in manifests
        .iter()
        .filter(|manifest| !manifest.is_complete_plugin())
    {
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
    for manifest in manifests
        .iter()
        .filter(|manifest| !manifest.is_complete_plugin())
    {
        writeln!(
            output,
            "  ...(BUILD_FORMAT_{} ? [{}] : []),",
            typescript_constant_suffix(&manifest.id),
            manifest.frontend.module_export
        )?;
    }
    writeln!(
        output,
        "  ...BUNDLED_PARQUET_PLUGINS.map(plugin => plugin.frontend),"
    )?;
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
    fn plugin_selection_and_capability_flags_have_disjoint_namespaces() {
        let mut sources = load_plugin_source_manifests(&repository_root()).unwrap();
        let primary = sources
            .iter()
            .find(|plugin| plugin.id == "parquet")
            .unwrap()
            .clone();
        for (index, suffix) in ["query", "generate"].iter().enumerate() {
            let mut plugin = primary.clone();
            plugin.id = format!("parquet-{suffix}");
            plugin.native.worker_group_id = Some(format!("test.parquet.{suffix}"));
            plugin.open.order = 200 + index as u16;
            sources.push(plugin);
        }
        validate_plugin_source_manifests(&repository_root(), &sources).unwrap();
        let output = render_plugin_frontends(&sources).unwrap();
        let declarations = output
            .lines()
            .filter_map(|line| line.strip_prefix("declare const "))
            .collect::<Vec<_>>();
        assert_eq!(
            declarations.iter().collect::<BTreeSet<_>>().len(),
            declarations.len()
        );
        assert!(output.contains("__PRISENA_PLUGIN_SELECTED_PARQUET_QUERY__"));
        assert!(output.contains("__PRISENA_PLUGIN_QUERY_PARQUET__"));
        assert!(output.contains("__PRISENA_PLUGIN_SELECTED_PARQUET_GENERATE__"));
        assert!(output.contains("__PRISENA_PLUGIN_GENERATE_PARQUET__"));
    }

    #[test]
    fn open_only_source_generates_typed_capabilities_and_a_false_writer_constant() {
        let mut manifests = load_plugin_source_manifests(&repository_root()).unwrap();
        // Only the default Parquet source is under test; another complete
        // plugin may still declare its own writer contribution.
        manifests.retain(|manifest| !manifest.is_complete_plugin() || manifest.id == "parquet");
        let parquet = manifests
            .iter_mut()
            .find(|manifest| manifest.id == "parquet")
            .unwrap();
        parquet.capabilities = Some(vec![PluginCapability::Open]);
        parquet.functions = parquet_capability_functions(PluginCapability::Open)
            .iter()
            .map(|id| (*id).to_owned())
            .collect();
        parquet.native.query_feature = None;
        parquet.native.generate_feature = None;
        parquet.generator = None;
        let selection = render_build_selection(&manifests).unwrap();
        assert!(selection.contains("export const BUILD_GENERATE_PARQUET = false &&"));
        let frontend = render_plugin_frontends(&manifests).unwrap();
        assert!(frontend.contains("const declaration0: ParquetPluginDeclaration ="));
        assert!(frontend.contains("\"parquet.open\""));
        // Contribution filtering receives the declared union type, rather than
        // comparing an Open-only string literal to impossible optional names.
        assert!(!frontend.contains("const declaration0 ="));
        assert!(
            !render_bundled_generators(&manifests)
                .unwrap()
                .contains("parquetGeneratorContribution")
        );
    }

    #[test]
    fn checked_generated_assets_are_current_and_exhaustive() {
        let generated = render_generated_files(&repository_root()).unwrap();
        check_generated_files(&repository_root(), &generated).unwrap();
        assert_eq!(generated.len(), 7);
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
        assert!(bundled.contains("BUNDLED_PARQUET_PLUGINS"));
        let plugins = String::from_utf8(generated[4].bytes.clone()).unwrap();
        assert!(plugins.contains("parquetFrontendModule"));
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
        assert_eq!(
            manifests
                .iter()
                .map(PluginSourceManifest::format_id)
                .collect::<BTreeSet<_>>()
                .len(),
            8
        );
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
            BTreeSet::from([
                "avro",
                "csv",
                "delta",
                "iceberg",
                "paimon",
                "parquet",
                "parquet-verifier",
                "parquet-auditor",
            ])
        );
    }

    #[test]
    fn authoring_rejects_retired_frontend_profile_without_rewriting_source() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().join("plugins/formats/parquet");
        fs::create_dir_all(&directory).unwrap();
        let mut manifest: Value = serde_json::from_slice(
            &fs::read(repository_root().join("plugins/formats/parquet/plugin.json")).unwrap(),
        )
        .unwrap();
        manifest["frontendProfile"]["profileId"] = json!("frontend.parquet.v1");
        let original = serde_json::to_vec_pretty(&manifest).unwrap();
        let path = directory.join("plugin.json");
        fs::write(&path, &original).unwrap();

        let error = render_authoring_files(temp.path()).err().unwrap();
        assert_eq!(error.to_string(), "unknown authored frontend profile");
        assert_eq!(fs::read(path).unwrap(), original);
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
