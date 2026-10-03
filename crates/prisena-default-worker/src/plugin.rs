//! A compiled plugin inside the Worker: the facts of its
//! `plugins/formats/<id>/plugin.json`, generated into
//! `plugin_factories.generated.rs`, and the factory of its adapter.
//!
//! An adapter is constructed as `<Factory>::new(Arc<SessionAdmission>)` and
//! implements [`DefaultFormatAdapter`]. Nothing here names a format.

use std::sync::Arc;

use prisena_format_plugin_contract::{
    InspectionTargetKindV1, InspectionTargetShapeV1, PluginRecognitionV1, plugin_provider_id,
};

use crate::adapter::DefaultFormatAdapter;
use crate::session_admission::SessionAdmission;

/// Offline file recognition declared by a manifest; magic is lowercase hex.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PluginRecognition {
    pub extensions: &'static [&'static str],
    pub magic_start_hex: Option<&'static str>,
    pub magic_end_hex: Option<&'static str>,
    /// The magic alone recognizes a local file whose name has no extension.
    pub magic_extensionless: bool,
}

/// The manifest facts the Worker describes and checks its adapter against.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PluginManifest {
    pub id: &'static str,
    pub format_id: &'static str,
    pub target_kind: &'static str,
    pub target_shape: InspectionTargetShapeV1,
    /// The declaration's `open.order`, which `--describe` states.
    pub open_order: u16,
    pub functions: &'static [&'static str],
    pub recognition: PluginRecognition,
}

impl PluginManifest {
    pub(crate) fn provider_id(&self) -> String {
        plugin_provider_id(self.id)
    }

    pub(crate) fn target_kind(&self) -> InspectionTargetKindV1 {
        InspectionTargetKindV1::from_static(self.target_kind)
    }

    pub(crate) fn recognition(&self) -> PluginRecognitionV1 {
        PluginRecognitionV1 {
            extensions: self
                .recognition
                .extensions
                .iter()
                .map(|extension| (*extension).to_owned())
                .collect(),
            magic_start_hex: self.recognition.magic_start_hex.map(str::to_owned),
            magic_end_hex: self.recognition.magic_end_hex.map(str::to_owned),
            magic_extensionless: self.recognition.magic_extensionless,
        }
    }

    /// The declared Functions this binary compiles: `<format>.query` needs the
    /// `query` feature and `<format>.generate` the `generate` feature.
    pub(crate) fn compiled_functions(&self) -> Vec<&'static str> {
        let (query, generate) = (cfg!(feature = "query"), cfg!(feature = "generate"));
        self.functions
            .iter()
            .copied()
            .filter(|function_id| {
                let name = function_id
                    .strip_prefix(self.format_id)
                    .and_then(|rest| rest.strip_prefix('.'));
                match name {
                    Some("query") => query,
                    Some("generate") => generate,
                    _ => true,
                }
            })
            .collect()
    }
}

/// One plugin compiled behind its `plugin-<id>` Cargo feature.
pub(crate) struct CompiledPlugin {
    pub manifest: PluginManifest,
    pub create: fn(Arc<SessionAdmission>) -> Arc<dyn DefaultFormatAdapter>,
}
