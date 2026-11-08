//! Prisena's one first-party Format Worker binary.
//!
//! Every plugin a build configuration selects is compiled into this binary
//! through its `plugin-<id>` Cargo feature, which adds its native crate
//! (`plugins/formats/<id>/native`, ADR-0155); the generated
//! `plugin_factories.generated.rs` lists them with their manifest facts.
//! `--describe` prints every compiled plugin for the Host; `--plugin <id>`
//! serves exactly one of them in its own process over the three Unix streams
//! the Host passes. Plugins build on `prisena-plugin-sdk`; their private
//! schemas and leaf-crate composition stay behind the common Worker runtime.
//! The separate `--hdfs-reader` startup role assembles no plugin or Query runtime;
//! its private producer remains behind the original Host/source and native
//! qualification gates, and is not an application HDFS activation.

mod adapter;
mod catalog;
mod native_source_export;
mod plugin;
mod process;
// The runtime's Query service: it executes every plugin's engine-backed
// operation from the plugin's `query_binding` (legacy `table_provider` by default).
mod local_live_read;
mod query_engine;
mod query_memory;
mod query_registration;
mod query_values;

#[path = "plugin_factories.generated.rs"]
mod plugin_factories;

#[cfg(feature = "lifecycle-test-adapter")]
mod test_adapter;

// End-to-end tests of every compiled plugin through the Host API; each test
// is gated on the plugin it drives.
#[cfg(test)]
mod host_query_tests;
#[cfg(all(
    test,
    feature = "hdfs-reader-test-barriers",
    target_os = "macos",
    target_pointer_width = "64"
))]
mod known_structural_financial_tests;

// The actual CSV generated factory compiled inside the private Host contract
// test names its crate's adapter. This alias adds no production/test export.
#[cfg(all(test, feature = "plugin-csv"))]
type CsvAdapter = host_query_tests::GeneratedDefaultFunctions;

use std::ffi::OsString;
use std::sync::Arc;

use adapter::{WorkerAssembly, assemble_worker};
use catalog::{CatalogError, CatalogErrorCode};
use plugin::CompiledPlugin;
use prisena_format_plugin_contract::{
    BUILD_ID, PlatformIdentity, WORKER_PROTOCOL_VERSION, WorkerDescriptionV1,
    WorkerPluginDescriptionV1, grpc::valid_wire_id,
};
use prisena_plugin_sdk::session_admission::SessionAdmission;
#[cfg(feature = "lifecycle-test-adapter")]
use test_adapter::LifecycleTestAdapter;

/// The plugin identity of the non-shipping lifecycle adapter that a default
/// (featureless) workspace build compiles. The Host refuses it because its
/// provider is not the one derived from its identity.
pub const LIFECYCLE_TEST_PLUGIN_ID: &str = "lifecycle-test";

const USAGE: &str = "usage: prisena-default-worker --hdfs-reader | --describe | --plugin <id> --startup-fd <fd> --operation-control-fd <fd> --operation-data-fd <fd> --descriptor-fd <fd> --connection-epoch <n> --scratch-fd <fd> --scratch-path <path> [--diagnostic-fd <fd> --diagnostic-generation <n>]";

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

/// One plugin this binary can serve.
#[derive(Clone, Copy)]
enum ServedPlugin {
    Declared(&'static CompiledPlugin),
    /// The non-shipping lifecycle adapter, compiled only without any plugin.
    #[cfg(feature = "lifecycle-test-adapter")]
    LifecycleTest,
}

impl ServedPlugin {
    fn id(self) -> &'static str {
        match self {
            Self::Declared(plugin) => plugin.manifest.id,
            #[cfg(feature = "lifecycle-test-adapter")]
            Self::LifecycleTest => LIFECYCLE_TEST_PLUGIN_ID,
        }
    }

    fn provider_id(self) -> String {
        match self {
            Self::Declared(plugin) => plugin.manifest.provider_id(),
            #[cfg(feature = "lifecycle-test-adapter")]
            Self::LifecycleTest => catalog::DEFAULT_WORKER_ID.into(),
        }
    }

    /// Assemble exactly this plugin's adapter and validate its catalog.
    fn assemble(self, platform: &PlatformIdentity) -> Result<WorkerAssembly, NativeWorkerError> {
        match self {
            Self::Declared(plugin) => {
                if let Some(create_owned) = plugin.create_native_owned {
                    let admission =
                        prisena_format_worker_runtime::NativeHdfsBaseOwner::new_non_hdfs(
                            SessionAdmission::default(),
                        )
                        .map_err(|_| NativeWorkerError::new("nativeBase", "admission"))?;
                    let bundle = create_owned(admission.alias())
                        .map_err(|_| NativeWorkerError::new("nativeBase", "adapter"))?;
                    adapter::assemble_worker_native_owned(
                        platform,
                        bundle,
                        &plugin.manifest,
                        admission,
                    )
                    .map_err(Into::into)
                } else {
                    let adapter = (plugin.create)(Arc::new(SessionAdmission::default()));
                    assemble_worker(platform, adapter, Some(&plugin.manifest)).map_err(Into::into)
                }
            }
            #[cfg(feature = "lifecycle-test-adapter")]
            Self::LifecycleTest => {
                assemble_worker(platform, Arc::new(LifecycleTestAdapter::default()), None)
                    .map_err(Into::into)
            }
        }
    }

    fn describe(
        self,
        platform: &PlatformIdentity,
    ) -> Result<WorkerPluginDescriptionV1, NativeWorkerError> {
        let assembly = self.assemble(platform)?;
        let catalog = assembly.catalog();
        let (target_kind, target_shape, open_order, recognition) = match self {
            Self::Declared(plugin) => (
                plugin.manifest.target_kind(),
                plugin.manifest.target_shape,
                plugin.manifest.open_order,
                plugin.manifest.recognition(),
            ),
            #[cfg(feature = "lifecycle-test-adapter")]
            Self::LifecycleTest => {
                let [target] = catalog
                    .operation_catalog()
                    .inspection_target_kinds
                    .as_slice()
                else {
                    return Err(NativeWorkerError::new("invalidPluginTarget", self.id()));
                };
                (
                    target.clone(),
                    prisena_format_plugin_contract::InspectionTargetShapeV1::File,
                    0,
                    prisena_format_plugin_contract::PluginRecognitionV1 {
                        directory: None,
                        extensions: Vec::new(),
                        magic_start_hex: None,
                        magic_end_hex: None,
                        magic_extensionless: false,
                    },
                )
            }
        };
        Ok(WorkerPluginDescriptionV1 {
            id: self.id().into(),
            format_id: catalog.format_id().into(),
            provider_id: self.provider_id(),
            target_kind,
            target_shape,
            open_order,
            recognition,
            functions: catalog.function_ids().to_vec(),
            operation_catalog: catalog.operation_catalog().clone(),
        })
    }
}

/// Every plugin this binary can serve, in identity order.
fn compiled_plugins() -> Vec<ServedPlugin> {
    #[allow(unused_mut)]
    let mut plugins = plugin_factories::COMPILED
        .iter()
        .map(ServedPlugin::Declared)
        .collect::<Vec<_>>();
    #[cfg(feature = "lifecycle-test-adapter")]
    if plugins.is_empty() {
        plugins.push(ServedPlugin::LifecycleTest);
    }
    plugins
}

/// The actual binary calls this before collecting arguments. The selected
/// Reader role retains no args_os Vec/OsString copy throughout its lifetime.
/// Ordinary Format Worker argument handling is unchanged.
pub fn run_reader_entry_if_selected() -> Option<i32> {
    prisena_format_worker_runtime::is_hdfs_reader_entry().then(run_reader_entry)
}

fn run_reader_entry() -> i32 {
    match prisena_format_worker_runtime::run_hdfs_reader_startup_process() {
        Ok(()) => 0,
        Err(error) => {
            let diagnostic = error.startup_diagnostic_bytes();
            // The Reader branch owns a fixed stderr FD before any thread.
            let _ = unsafe { libc::write(2, diagnostic.as_ptr().cast(), diagnostic.len()) };
            1
        }
    }
}

/// Ordinary Format Worker argument dispatch. Reader startup has only the
/// bounded native entry above; an owned argument Vec cannot select that role.
pub fn run(arguments: Vec<OsString>) -> i32 {
    let first = arguments.first().and_then(|argument| argument.to_str());
    match (first, arguments.len()) {
        (Some("--describe"), 1) => match describe_json() {
            Ok(json) => {
                println!("{json}");
                0
            }
            Err(error) => {
                eprintln!("prisena default worker: {error}");
                1
            }
        },
        (Some("--verify-native-source-profiles"), 1) => {
            match native_source_export::verify_source_profiles_json() {
                Ok(report) => {
                    println!("{report}");
                    0
                }
                Err(error) => {
                    eprintln!("prisena default worker: {error}");
                    1
                }
            }
        }
        (Some("--native-source-layouts"), 1) => match native_source_export::report_json() {
            Ok(report) => {
                println!("{report}");
                0
            }
            Err(error) => {
                eprintln!("prisena default worker: {error}");
                1
            }
        },
        (Some("--plugin"), length) if length >= 2 => {
            let result = arguments[1]
                .to_str()
                .ok_or_else(|| NativeWorkerError::new("invalidArguments", "plugin"))
                .and_then(|plugin_id| run_native_plugin(plugin_id, arguments[2..].to_vec()));
            match result {
                Ok(()) => 0,
                Err(error) => {
                    eprintln!("prisena default worker: {error}");
                    1
                }
            }
        }
        _ => {
            eprintln!("{USAGE}");
            2
        }
    }
}

/// Describe every compiled plugin: its identity, format, provider, target,
/// recognition, public Functions and exact operation catalog, plus this
/// binary's build identity. The Host runs this once at application start;
/// nothing here grants runtime authority by itself.
pub fn describe_worker() -> Result<WorkerDescriptionV1, NativeWorkerError> {
    let platform = native_platform();
    let plugins = compiled_plugins();
    if plugins.is_empty() {
        return Err(NativeWorkerError::new("noCompiledPlugin", "plugins"));
    }
    Ok(WorkerDescriptionV1 {
        build_id: BUILD_ID.into(),
        protocol_version: WORKER_PROTOCOL_VERSION.into(),
        plugins: plugins
            .into_iter()
            .map(|plugin| plugin.describe(&platform))
            .collect::<Result<Vec<_>, _>>()?,
    })
}

fn describe_json() -> Result<String, NativeWorkerError> {
    let description = describe_worker()?;
    serde_json::to_string_pretty(&description)
        .map_err(|_| NativeWorkerError::new("descriptionUnserializable", "description"))
}

/// Serve one compiled plugin in this process. An incomplete or inconsistent
/// adapter fails before the startup channel is opened or a Hello is emitted.
pub fn run_native_plugin(
    plugin_id: &str,
    descriptor_arguments: Vec<OsString>,
) -> Result<(), NativeWorkerError> {
    let platform = native_platform();
    let plugin = compiled_plugins()
        .into_iter()
        .find(|plugin| plugin.id() == plugin_id)
        .ok_or_else(|| NativeWorkerError::new("unknownPlugin", plugin_id))?;
    let assembly = plugin.assemble(&platform)?;
    process::run(
        assembly,
        &platform,
        plugin.id(),
        &plugin.provider_id(),
        descriptor_arguments,
    )
}

fn native_platform() -> PlatformIdentity {
    PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    }
}

fn catalog_error_code(code: CatalogErrorCode) -> &'static str {
    match code {
        CatalogErrorCode::CatalogLimitExceeded => "catalogLimitExceeded",
        CatalogErrorCode::InvalidIdentifier => "invalidIdentifier",
        CatalogErrorCode::InvalidDigest => "invalidDigest",
        CatalogErrorCode::EmptyAdapter => "emptyAdapter",
        CatalogErrorCode::DuplicateInspectionOwner => "duplicateInspectionOwner",
        CatalogErrorCode::DuplicateFunction => "duplicateFunction",
        CatalogErrorCode::DuplicateOperation => "duplicateOperation",
        CatalogErrorCode::DuplicateProfile => "duplicateProfile",
        CatalogErrorCode::UnknownFunction => "unknownFunction",
        CatalogErrorCode::UncallableFunction => "uncallableFunction",
        CatalogErrorCode::UnknownProfile => "unknownProfile",
        CatalogErrorCode::ProfileKindMismatch => "profileKindMismatch",
        CatalogErrorCode::ProfileDigestMismatch => "profileDigestMismatch",
        CatalogErrorCode::TargetKindMismatch => "targetKindMismatch",
        CatalogErrorCode::InvalidOperationCatalog => "invalidOperationCatalog",
        CatalogErrorCode::ManifestMismatch => "manifestMismatch",
    }
}

#[cfg(all(test, not(feature = "lifecycle-test-adapter")))]
mod compiled_plugin_tests {
    use super::*;

    #[test]
    fn description_lists_every_compiled_plugin_with_its_manifest_facts() {
        let description = describe_worker().unwrap();
        assert_eq!(description.build_id, BUILD_ID);
        assert_eq!(description.protocol_version, WORKER_PROTOCOL_VERSION);
        assert_eq!(description.plugins.len(), plugin_factories::COMPILED.len());
        for (plugin, compiled) in description.plugins.iter().zip(plugin_factories::COMPILED) {
            let manifest = &compiled.manifest;
            assert_eq!(plugin.id, manifest.id);
            assert_eq!(plugin.format_id, manifest.format_id);
            assert_eq!(plugin.provider_id, manifest.provider_id());
            assert_eq!(plugin.target_kind, manifest.target_kind());
            assert_eq!(plugin.target_shape, manifest.target_shape);
            assert_eq!(plugin.recognition, manifest.recognition());
            assert!(plugin.functions.windows(2).all(|pair| pair[0] < pair[1]));
            assert_eq!(
                plugin.functions,
                crate::plugin::compiled_functions(manifest)
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                plugin.operation_catalog.inspection_target_kinds,
                [manifest.target_kind()]
            );
            assert!(
                plugin
                    .operation_catalog
                    .operations
                    .iter()
                    .all(|operation| plugin.functions.contains(&operation.function_id))
            );
        }
        let encoded = describe_json().unwrap();
        assert_eq!(
            serde_json::from_str::<WorkerDescriptionV1>(&encoded).unwrap(),
            description
        );
    }

    #[test]
    fn only_compiled_plugins_can_be_served() {
        assert_eq!(
            run_native_plugin("telepathy", Vec::new())
                .unwrap_err()
                .code(),
            "unknownPlugin"
        );
        assert_eq!(
            run_native_plugin(LIFECYCLE_TEST_PLUGIN_ID, Vec::new())
                .unwrap_err()
                .code(),
            "unknownPlugin"
        );
    }
}

#[cfg(all(test, feature = "lifecycle-test-adapter"))]
mod tests {
    use super::*;

    #[test]
    fn current_default_build_assembles_only_the_nonshipping_adapter() {
        let [plugin] = compiled_plugins()[..] else {
            panic!("a featureless build compiles exactly the lifecycle adapter");
        };
        assert_eq!(plugin.id(), LIFECYCLE_TEST_PLUGIN_ID);
        assert_eq!(plugin.provider_id(), catalog::DEFAULT_WORKER_ID);
        let assembly = plugin.assemble(&native_platform()).unwrap();
        assert_eq!(assembly.catalog().format_id(), "parquet");
        assert!(
            assembly
                .catalog()
                .function_ids()
                .contains(&"parquet.query".to_owned())
        );
    }

    #[test]
    fn describe_output_round_trips_and_names_this_build() {
        let description = describe_worker().unwrap();
        assert_eq!(description.build_id, BUILD_ID);
        assert_eq!(description.protocol_version, WORKER_PROTOCOL_VERSION);
        let [plugin] = description.plugins.as_slice() else {
            panic!("one lifecycle plugin");
        };
        assert_eq!(plugin.id, LIFECYCLE_TEST_PLUGIN_ID);
        assert_eq!(plugin.format_id, "parquet");
        assert_eq!(plugin.provider_id, catalog::DEFAULT_WORKER_ID);
        assert_eq!(plugin.target_kind.as_str(), "parquetFile");
        assert!(plugin.recognition.extensions.is_empty());
        let encoded = describe_json().unwrap();
        assert!(encoded.contains("\"operationCatalog\""));
        assert_eq!(
            serde_json::from_str::<WorkerDescriptionV1>(&encoded).unwrap(),
            description
        );
    }

    #[test]
    fn arguments_select_describe_or_one_plugin() {
        let arguments = |values: &[&str]| values.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(run(arguments(&[])), 2);
        assert_eq!(run(arguments(&["--describe", "extra"])), 2);
        assert_eq!(run(arguments(&["--print-package-declaration"])), 2);
        // Only the bounded actual CRT entry may select Reader startup; an
        // owned argument Vec is refused before descriptor/environment access.
        assert_eq!(run(arguments(&["--hdfs-reader"])), 2);
        assert_eq!(run(arguments(&["--plugin"])), 2);
        // An unknown plugin fails before any inherited descriptor is touched.
        assert_eq!(run(arguments(&["--plugin", "telepathy"])), 1);
        assert_eq!(
            run_native_plugin("parquet", Vec::new()).unwrap_err().code(),
            "unknownPlugin"
        );
    }
}
