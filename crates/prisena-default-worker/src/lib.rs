//! Prisena's first-party Format Worker crate.
//!
//! Each staged Worker package compiles this crate with its own selection: one
//! package per selected complete Parquet plugin, named by `PRISENA_PLUGIN_ID`,
//! plus the aggregate development-format Worker. The public surface is
//! deliberately one native-process entry point. Format adapters, their private
//! schemas and their leaf-crate composition stay behind the common Worker
//! runtime.

mod adapter;
mod catalog;
mod process;
// A package whose selected adapters run no Query, such as the Open-only
// Parquet plugin, compiles this module unused.
#[cfg_attr(not(feature = "lifecycle-test-adapter"), allow(dead_code))]
mod query_engine;
#[cfg(any(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro",
    feature = "format-orc",
    feature = "format-paimon",
    feature = "format-iceberg",
    feature = "format-delta",
    feature = "format-hudi"
))]
// A local-only non-shipping Parquet plugin package compiles this shared
// remote glue without calling it.
#[cfg_attr(prisena_plugin_selected, allow(dead_code))]
mod remote_store;
#[cfg(any(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro",
    feature = "format-orc",
    feature = "format-paimon",
    feature = "format-iceberg",
    feature = "format-delta",
    feature = "format-hudi"
))]
mod session_admission;

#[cfg(feature = "format-avro")]
mod avro_adapter;
#[cfg(feature = "format-avro")]
mod avro_source;
#[cfg(feature = "format-csv")]
mod csv_adapter;
#[cfg(feature = "format-csv")]
mod csv_source;
#[cfg(feature = "format-delta")]
mod delta_adapter;
#[cfg(feature = "format-delta")]
mod delta_source;
#[cfg(feature = "format-hudi")]
mod hudi_adapter;
#[cfg(feature = "format-hudi")]
mod hudi_local;
#[cfg(feature = "format-hudi")]
mod hudi_source;
#[cfg(feature = "format-iceberg")]
mod iceberg_adapter;
#[cfg(feature = "format-iceberg")]
mod iceberg_source;
#[cfg(feature = "format-orc")]
mod orc_adapter;
#[cfg(feature = "format-orc")]
mod orc_source;
#[cfg(feature = "format-paimon")]
mod paimon_adapter;
#[cfg(feature = "format-paimon")]
mod paimon_source;
#[cfg(feature = "format-parquet")]
#[path = "plugin_factories.generated.rs"]
mod plugin_factories;
#[cfg(all(feature = "format-parquet", not(prisena_plugin_selected)))]
use plugin_factories::primary_parquet as parquet_adapter;
#[cfg(feature = "format-parquet")]
mod parquet_plugin_support;
#[cfg(feature = "format-parquet")]
#[cfg_attr(prisena_plugin_selected, allow(dead_code))]
mod parquet_source;

#[cfg(feature = "lifecycle-test-adapter")]
mod test_adapter;

use std::sync::Arc;

use adapter::{WorkerAssembly, assemble_worker};
use catalog::{CatalogError, CatalogErrorCode, CatalogMode, CompiledFormatSet};
use prisena_format_plugin_contract::{
    PlatformIdentity, WORKER_PACKAGE_DECLARATION_SCHEMA_V1, WorkerPackageDeclarationV1,
    grpc::valid_wire_id, managed_function_catalog_sha256, managed_startup_contract_identity_v1,
};
#[cfg(any(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro",
    feature = "format-orc",
    feature = "format-paimon",
    feature = "format-iceberg",
    feature = "format-delta",
    feature = "format-hudi"
))]
use session_admission::SessionAdmission;

#[cfg(feature = "format-avro")]
use avro_adapter::AvroAdapter;
#[cfg(feature = "format-csv")]
use csv_adapter::CsvAdapter;
#[cfg(feature = "format-delta")]
use delta_adapter::DeltaAdapter;
#[cfg(feature = "format-hudi")]
use hudi_adapter::HudiAdapter;
#[cfg(feature = "format-iceberg")]
use iceberg_adapter::IcebergAdapter;
#[cfg(feature = "format-orc")]
use orc_adapter::OrcAdapter;
#[cfg(feature = "format-paimon")]
use paimon_adapter::PaimonAdapter;
#[cfg(all(feature = "format-parquet", not(prisena_plugin_selected)))]
use parquet_adapter::ParquetAdapter;

#[cfg(all(prisena_plugin_selected, not(feature = "format-parquet")))]
compile_error!("A selected Parquet plugin requires its format-parquet implementation");

fn compiled_plugin_id() -> Option<&'static str> {
    option_env!("PRISENA_COMPILED_PLUGIN_ID")
}

fn compiled_worker_id() -> Result<&'static str, NativeWorkerError> {
    #[cfg(feature = "format-parquet")]
    if let Some(plugin_id) = compiled_plugin_id() {
        return plugin_factories::provider(plugin_id)
            .ok_or_else(|| NativeWorkerError::new("unknownCompiledPlugin", plugin_id));
    }
    Ok(catalog::DEFAULT_WORKER_ID)
}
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
/// Invalid feature combinations and incomplete production closures fail before
/// the startup channel is opened or a Hello can be emitted.
pub fn run_native_default_worker() -> Result<(), NativeWorkerError> {
    let platform = native_platform();
    let assembly = assemble_compiled_worker(&platform)?;
    process::run(assembly, &platform)
}

/// The exact package declaration of this compiled executable (ADR-0144). The
/// Application Build Plan renders the package manifest and fixed inventory from
/// it and then proves the staged bytes through real startup admission; nothing
/// printed here grants runtime authority.
pub fn package_declaration() -> Result<WorkerPackageDeclarationV1, NativeWorkerError> {
    let platform = native_platform();
    let assembly = assemble_compiled_worker(&platform)?;
    let catalog = assembly.catalog();
    Ok(WorkerPackageDeclarationV1 {
        schema_version: WORKER_PACKAGE_DECLARATION_SCHEMA_V1.into(),
        startup_contract: managed_startup_contract_identity_v1(&platform),
        function_catalog_sha256: managed_function_catalog_sha256(),
        platform,
        worker_group_id: compiled_worker_id()?.into(),
        format_ids: catalog.format_ids().to_vec(),
        provided_function_ids: catalog.function_ids().to_vec(),
        compiled_private_roles: catalog.compiled_private_roles().to_vec(),
        build_groups: catalog.build_groups().to_vec(),
        operation_catalog: catalog.operation_catalog().clone(),
    })
}

/// Print the package declaration as one pretty JSON document and report
/// whether the process should exit successfully. Only the build orchestrator
/// asks for it, before any inherited stream or Job exists.
pub fn print_package_declaration() -> i32 {
    match package_declaration().and_then(|declaration| {
        serde_json::to_string_pretty(&declaration).map_err(|_| NativeWorkerError {
            code: "packageDeclarationUnserializable",
            subject: "package-declaration".into(),
        })
    }) {
        Ok(json) => {
            println!("{json}");
            0
        }
        Err(error) => {
            eprintln!("prisena default worker: {error}");
            1
        }
    }
}

fn assemble_compiled_worker(
    platform: &PlatformIdentity,
) -> Result<WorkerAssembly, NativeWorkerError> {
    let compiled = CompiledFormatSet::current();
    if compiled_plugin_id().is_some()
        && (compiled.formats().collect::<Vec<_>>() != [catalog::FormatId::Parquet]
            || compiled.has_lifecycle_test_adapter())
    {
        return Err(NativeWorkerError::new(
            "invalidCompiledPluginTopology",
            "plugin",
        ));
    }
    #[cfg(feature = "format-parquet")]
    let compiled = {
        let mut compiled = compiled;
        compiled.select_plugin_functions(
            catalog::FormatId::Parquet,
            plugin_factories::functions(compiled_plugin_id().unwrap_or("parquet")).ok_or_else(
                || CatalogError {
                    code: CatalogErrorCode::InvalidFeatureTopology,
                    subject: "parquet-plugin-functions".into(),
                },
            )?,
        );
        compiled
    };
    if compiled.has_lifecycle_test_adapter() && compiled.formats().len() == 0 {
        #[cfg(feature = "lifecycle-test-adapter")]
        {
            return assemble_worker(
                platform,
                CatalogMode::LifecycleTest,
                &compiled,
                vec![Arc::new(LifecycleTestAdapter::default())],
            )
            .map_err(Into::into);
        }
        #[cfg(not(feature = "lifecycle-test-adapter"))]
        unreachable!("the feature probe and compiled module must agree");
    }
    if compiled.is_valid_production_set() {
        #[cfg(any(
            feature = "format-parquet",
            feature = "format-csv",
            feature = "format-avro",
            feature = "format-orc",
            feature = "format-paimon",
            feature = "format-iceberg",
            feature = "format-delta",
            feature = "format-hudi"
        ))]
        let admission = Arc::new(SessionAdmission::default());
        let adapters: Vec<Arc<dyn adapter::DefaultFormatAdapter>> = vec![
            #[cfg(feature = "format-avro")]
            Arc::new(AvroAdapter::new(Arc::clone(&admission))),
            #[cfg(feature = "format-csv")]
            Arc::new(CsvAdapter::new(Arc::clone(&admission))),
            #[cfg(feature = "format-delta")]
            Arc::new(DeltaAdapter::new(Arc::clone(&admission))),
            #[cfg(feature = "format-hudi")]
            Arc::new(HudiAdapter::new(Arc::clone(&admission))),
            #[cfg(feature = "format-parquet")]
            plugin_factories::create(
                compiled_plugin_id().unwrap_or("parquet"),
                Arc::clone(&admission),
            )
            .ok_or_else(|| CatalogError {
                code: CatalogErrorCode::InvalidFeatureTopology,
                subject: "parquet-plugin".into(),
            })?,
            #[cfg(feature = "format-orc")]
            Arc::new(OrcAdapter::new(Arc::clone(&admission))),
            #[cfg(feature = "format-paimon")]
            Arc::new(PaimonAdapter::new(Arc::clone(&admission))),
            #[cfg(feature = "format-iceberg")]
            Arc::new(IcebergAdapter::new(Arc::clone(&admission))),
        ];
        // Each selected public format contributes one adapter. The catalog
        // validates the exact Query/Generate closure before Hello.
        return assemble_worker(platform, CatalogMode::Production, &compiled, adapters)
            .map_err(Into::into);
    }
    Err(CatalogError {
        code: CatalogErrorCode::InvalidFeatureTopology,
        subject: "compiled-features".into(),
    }
    .into())
}

/// Builds the isolated production ORC adapter behind the common gRPC routing set.
#[cfg(feature = "format-orc")]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn orc_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![Arc::new(OrcAdapter::new(admission))],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Builds the isolated production Paimon adapter behind the common gRPC
/// routing set.
#[cfg(feature = "format-paimon")]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn paimon_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![Arc::new(PaimonAdapter::new(admission))],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Builds the isolated production Iceberg adapter behind the common gRPC
/// routing set.
#[cfg(feature = "format-iceberg")]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn iceberg_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![Arc::new(IcebergAdapter::new(admission))],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Builds the isolated production Delta adapter behind the common gRPC
/// routing set.
#[cfg(feature = "format-delta")]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn delta_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![Arc::new(DeltaAdapter::new(admission))],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Builds the isolated production Hudi inspection adapter behind the common
/// gRPC routing set.
#[cfg(feature = "format-hudi")]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn hudi_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![Arc::new(HudiAdapter::new(admission))],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Builds the isolated production Avro adapter behind the same routing set
/// consumed by the gRPC runtime.
#[cfg(feature = "format-avro")]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn avro_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![Arc::new(AvroAdapter::new(admission))],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Builds the isolated production CSV adapter behind the same routing set
/// consumed by the gRPC runtime.
#[cfg(feature = "format-csv")]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn csv_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![Arc::new(CsvAdapter::new(admission))],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Builds the grouped Parquet/CSV production adapters for public routing and
/// epoch-loss integration tests.
#[cfg(all(feature = "format-parquet", feature = "format-csv"))]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn parquet_csv_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![
            Arc::new(CsvAdapter::new(Arc::clone(&admission))),
            Arc::new(ParquetAdapter::new(admission)),
        ],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Builds the grouped Parquet/CSV/Avro adapters to prove routing, shared
/// retention admission and epoch-loss cleanup across three real formats.
#[cfg(all(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro"
))]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn parquet_csv_avro_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![
            Arc::new(AvroAdapter::new(Arc::clone(&admission))),
            Arc::new(CsvAdapter::new(Arc::clone(&admission))),
            Arc::new(ParquetAdapter::new(admission)),
        ],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Builds the first four production format adapters with one shared Session
/// admission owner. This remains a test-only partial cohort.
#[cfg(all(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro",
    feature = "format-orc"
))]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn parquet_csv_avro_orc_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    grouped_parquet_csv_avro_orc_runtime(platform)
}

#[cfg(all(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro",
    feature = "format-orc"
))]
#[cfg(not(prisena_plugin_selected))]
fn grouped_parquet_csv_avro_orc_runtime(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let orc: Arc<dyn adapter::DefaultFormatAdapter> =
        Arc::new(OrcAdapter::new(Arc::clone(&admission)));
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![
            Arc::new(AvroAdapter::new(Arc::clone(&admission))),
            Arc::new(CsvAdapter::new(Arc::clone(&admission))),
            orc,
            Arc::new(ParquetAdapter::new(admission)),
        ],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Builds the first five production format adapters with one shared Session
/// admission owner. This remains a test-only partial cohort.
#[cfg(all(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro",
    feature = "format-orc",
    feature = "format-paimon"
))]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn parquet_csv_avro_orc_paimon_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![
            Arc::new(AvroAdapter::new(Arc::clone(&admission))),
            Arc::new(CsvAdapter::new(Arc::clone(&admission))),
            Arc::new(OrcAdapter::new(Arc::clone(&admission))),
            Arc::new(PaimonAdapter::new(Arc::clone(&admission))),
            Arc::new(ParquetAdapter::new(admission)),
        ],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Builds the first six production format adapters with one shared Session
/// admission owner. This remains a test-only partial cohort.
#[cfg(all(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro",
    feature = "format-orc",
    feature = "format-paimon",
    feature = "format-iceberg"
))]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn parquet_csv_avro_orc_paimon_iceberg_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![
            Arc::new(AvroAdapter::new(Arc::clone(&admission))),
            Arc::new(CsvAdapter::new(Arc::clone(&admission))),
            Arc::new(IcebergAdapter::new(Arc::clone(&admission))),
            Arc::new(OrcAdapter::new(Arc::clone(&admission))),
            Arc::new(PaimonAdapter::new(Arc::clone(&admission))),
            Arc::new(ParquetAdapter::new(admission)),
        ],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Builds the first seven production format adapters with one shared Session
/// admission owner. This remains a test-only partial cohort.
#[cfg(all(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro",
    feature = "format-orc",
    feature = "format-paimon",
    feature = "format-iceberg",
    feature = "format-delta"
))]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn parquet_csv_avro_orc_paimon_iceberg_delta_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![
            Arc::new(AvroAdapter::new(Arc::clone(&admission))),
            Arc::new(CsvAdapter::new(Arc::clone(&admission))),
            Arc::new(DeltaAdapter::new(Arc::clone(&admission))),
            Arc::new(IcebergAdapter::new(Arc::clone(&admission))),
            Arc::new(OrcAdapter::new(Arc::clone(&admission))),
            Arc::new(PaimonAdapter::new(Arc::clone(&admission))),
            Arc::new(ParquetAdapter::new(admission)),
        ],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Builds all eight production format adapters with one shared Session
/// admission owner for grouped routing tests.
#[cfg(all(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro",
    feature = "format-orc",
    feature = "format-paimon",
    feature = "format-iceberg",
    feature = "format-delta",
    feature = "format-hudi"
))]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn parquet_csv_avro_orc_paimon_iceberg_delta_hudi_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    grouped_all_formats_runtime(platform)
}

#[cfg(all(
    feature = "format-parquet",
    feature = "format-csv",
    feature = "format-avro",
    feature = "format-orc",
    feature = "format-paimon",
    feature = "format-iceberg",
    feature = "format-delta",
    feature = "format-hudi"
))]
#[cfg(not(prisena_plugin_selected))]
fn grouped_all_formats_runtime(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let hudi: Arc<dyn adapter::DefaultFormatAdapter> =
        Arc::new(HudiAdapter::new(Arc::clone(&admission)));
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![
            Arc::new(AvroAdapter::new(Arc::clone(&admission))),
            Arc::new(CsvAdapter::new(Arc::clone(&admission))),
            Arc::new(DeltaAdapter::new(Arc::clone(&admission))),
            hudi,
            Arc::new(IcebergAdapter::new(Arc::clone(&admission))),
            Arc::new(OrcAdapter::new(Arc::clone(&admission))),
            Arc::new(PaimonAdapter::new(Arc::clone(&admission))),
            Arc::new(ParquetAdapter::new(admission)),
        ],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Exact private lifecycle catalog used by integration tests that connect to
/// the non-shipping default Worker binary.
#[cfg(feature = "lifecycle-test-adapter")]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn lifecycle_test_operation_catalog_for_tests(
    platform: &PlatformIdentity,
) -> Result<prisena_format_plugin_contract::OperationCatalogV1, NativeWorkerError> {
    assemble_compiled_worker(platform)
        .map(|assembly| assembly.catalog().operation_catalog().clone())
}

/// Builds the isolated production Parquet adapter behind the same routing set
/// consumed by the gRPC runtime. This is test support only.
#[cfg(feature = "format-parquet")]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn parquet_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let compiled = CompiledFormatSet::current();
    let admission = Arc::new(SessionAdmission::default());
    let assembly = assemble_worker(
        platform,
        CatalogMode::AdapterTest,
        &compiled,
        vec![Arc::new(ParquetAdapter::new(admission))],
    )?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
}

/// Exercises the separately selected Open-only Parquet response profile.
#[cfg(feature = "format-parquet")]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn parquet_basic_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    compiled_plugin_runtime_for_tests(platform, "parquet-basic")
}

/// Exercises the separately selected verifier's minimum Open and private Query profiles.
#[cfg(feature = "format-parquet")]
#[cfg(not(prisena_plugin_selected))]
#[doc(hidden)]
pub fn parquet_verifier_adapter_runtime_for_tests(
    platform: &PlatformIdentity,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    compiled_plugin_runtime_for_tests(platform, "parquet-verifier")
}

/// One compiled Parquet plugin, built only through its generated factory and
/// Function selection, never by naming its adapter type here.
#[cfg(feature = "format-parquet")]
#[cfg(not(prisena_plugin_selected))]
fn compiled_plugin_runtime_for_tests(
    platform: &PlatformIdentity,
    plugin_id: &str,
) -> Result<
    (
        prisena_format_plugin_contract::OperationCatalogV1,
        Arc<dyn prisena_format_worker_runtime::FormatWorkerAdapter>,
    ),
    NativeWorkerError,
> {
    let mut compiled = CompiledFormatSet::current();
    compiled.select_plugin_functions(
        catalog::FormatId::Parquet,
        plugin_factories::functions(plugin_id)
            .ok_or_else(|| NativeWorkerError::new("unknownCompiledPlugin", plugin_id))?,
    );
    let admission = Arc::new(SessionAdmission::default());
    let adapter = plugin_factories::create(plugin_id, admission)
        .ok_or_else(|| NativeWorkerError::new("unknownCompiledPlugin", plugin_id))?;
    let assembly = assemble_worker(platform, CatalogMode::AdapterTest, &compiled, vec![adapter])?;
    Ok((
        assembly.catalog().operation_catalog().clone(),
        assembly.runtime_adapter(),
    ))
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

#[cfg(all(test, feature = "all-formats", not(feature = "lifecycle-test-adapter")))]
mod production_tests {
    use super::*;

    #[test]
    fn all_inspection_formats_assemble_a_production_catalog() {
        let assembly = assemble_compiled_worker(&native_platform()).unwrap();
        assert_eq!(
            assembly.catalog().format_ids(),
            [
                "avro", "csv", "delta", "hudi", "iceberg", "orc", "paimon", "parquet"
            ]
        );
    }
}

#[cfg(all(
    test,
    feature = "format-parquet",
    not(feature = "lifecycle-test-adapter")
))]
mod selected_package_tests {
    use super::*;

    #[test]
    fn package_lists_only_compiled_public_capabilities() {
        let package = package_declaration().unwrap();
        assert!(
            package
                .provided_function_ids
                .contains(&"parquet.open".into())
        );
        assert_eq!(
            package
                .provided_function_ids
                .contains(&"parquet.query".into()),
            cfg!(feature = "query"),
        );
        assert_eq!(
            package
                .provided_function_ids
                .contains(&"parquet.generate".into()),
            cfg!(feature = "generate-parquet"),
        );
        assert_eq!(
            package
                .operation_catalog
                .operations
                .iter()
                .any(|operation| operation.operation_key == "parquet.generate.v1"),
            cfg!(feature = "generate-parquet"),
        );
    }
}

#[cfg(all(
    test,
    feature = "format-delta",
    not(feature = "lifecycle-test-adapter")
))]
mod delta_selection_tests {
    use super::*;

    #[test]
    fn generated_table_can_be_selected_without_public_query() {
        let package = package_declaration().unwrap();
        assert_eq!(
            package
                .provided_function_ids
                .contains(&"delta.generate".into()),
            cfg!(feature = "generate-delta"),
        );
        assert_eq!(
            package
                .provided_function_ids
                .contains(&"delta.query".into()),
            cfg!(feature = "query"),
        );
        assert!(package.provided_function_ids.contains(&"delta.open".into()));
    }
}

#[cfg(all(test, feature = "lifecycle-test-adapter"))]
mod tests {
    use super::*;

    #[test]
    fn current_default_build_assembles_only_the_nonshipping_adapter() {
        let assembly = assemble_compiled_worker(&native_platform()).unwrap();
        assert_eq!(assembly.catalog().format_ids(), ["parquet"]);
        let mut expected = vec![
            "adapter.parquet.lifecycle-test.v1".to_owned(),
            "private-catalog.ec6c98d0f365d008c7a9687d7858921a8de7cb169bbe9da8e2aff6d21d3d92bd"
                .to_owned(),
        ];
        for function in &prisena_format_plugin_contract::managed_function_catalog_v1().functions {
            if assembly
                .catalog()
                .function_ids()
                .contains(&function.function_id)
            {
                expected.extend(function.uses.iter().cloned());
            }
        }
        expected.sort();
        expected.dedup();
        assert_eq!(assembly.catalog().compiled_private_roles(), expected);
        assert!(expected.contains(&"shared.query-engine".to_owned()));
    }
}
