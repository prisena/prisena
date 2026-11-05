//! A plugin compiled into this Worker: its declared facts and the
//! constructor of its adapter, listed in `plugin_factories.generated.rs`.
//! Nothing here names a format.

use std::sync::Arc;

use prisena_format_plugin_contract::OperationClassV1;
use prisena_plugin_sdk::adapter::DefaultFormatAdapter;
use prisena_plugin_sdk::plugin::PluginManifest;
use prisena_plugin_sdk::session_admission::SessionAdmission;

type NativeOwnedFactory = fn(
    Arc<SessionAdmission>,
) -> Result<
    prisena_plugin_sdk::plugin::NativeAdapterFactoryBundle,
    prisena_format_worker_runtime::HdfsExecutionError,
>;

/// One plugin compiled behind its `plugin-<id>` Cargo feature.
pub(crate) struct CompiledPlugin {
    pub manifest: PluginManifest,
    pub create: fn(Arc<SessionAdmission>) -> Arc<dyn DefaultFormatAdapter>,
    pub create_native_owned: Option<NativeOwnedFactory>,
}

/// The declared Functions this binary compiles: the engine-backed one
/// (`<format>.query`) needs the `query` feature and the generation one
/// (`<format>.generate`) the `generate` feature.
pub(crate) fn compiled_functions(manifest: &PluginManifest) -> Vec<&'static str> {
    let (query, generate) = (cfg!(feature = "query"), cfg!(feature = "generate"));
    manifest
        .functions
        .iter()
        .filter(|function| match function.class {
            OperationClassV1::EngineExecution => query,
            OperationClassV1::Generation => generate,
            _ => true,
        })
        .map(|function| function.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use prisena_format_plugin_contract::{
        InspectionTargetShapeV1, OperationAuthorityKindV1, PlatformIdentity,
    };
    use prisena_plugin_sdk::plugin::{DeclaredFunction, PluginRecognition};
    use prisena_plugin_sdk::plugin_support::declared_contribution;

    use super::*;
    use crate::catalog::{retain_compiled, validate_adapter_catalog};

    const fn declared(id: &'static str, class: OperationClassV1) -> DeclaredFunction {
        DeclaredFunction { id, class }
    }

    const MANIFEST: PluginManifest = PluginManifest {
        query_table_layout: prisena_format_plugin_contract::QueryTableLayoutV1::DataWithMetadata,
        id: "csv-probe",
        format_id: "csvprobe",
        target_kind: "csvProbeFile",
        target_shape: InspectionTargetShapeV1::File,
        open_order: 200,
        functions: &[
            declared("csvprobe.generate", OperationClassV1::Generation),
            declared("csvprobe.open", OperationClassV1::Open),
            declared("csvprobe.query", OperationClassV1::EngineExecution),
            declared("csvprobe.recognize", OperationClassV1::Control),
            declared("csvprobe.schema", OperationClassV1::RetainedProjection),
        ],
        local_file_read_lease: None,
        source_authorities: &[OperationAuthorityKindV1::LocalFileRead],
        recognition: PluginRecognition {
            directory_markers: &[],
            extensions: &[".csv"],
            magic_start_hex: None,
            magic_end_hex: None,
            magic_extensionless: false,
        },
        query_settings: &[],
        levels: &[],
    };

    #[test]
    fn a_declared_contribution_narrows_to_this_build_and_validates() {
        let mut contribution = declared_contribution(&MANIFEST);
        retain_compiled(&mut contribution, &MANIFEST);
        let functions = contribution
            .functions
            .iter()
            .map(|function| function.function_id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(functions, compiled_functions(&MANIFEST));
        assert_eq!(
            functions.contains(&"csvprobe.query"),
            cfg!(feature = "query")
        );
        assert_eq!(
            functions.contains(&"csvprobe.generate"),
            cfg!(feature = "generate")
        );
        let platform = PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        };
        validate_adapter_catalog(&platform, &contribution, Some(&MANIFEST)).unwrap();
    }
}
