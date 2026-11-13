//! A plugin's declared facts: its `plugins/formats/<id>/plugin.json`,
//! generated into the plugin crate's `declaration.generated.rs`.
//!
//! A plugin's adapter is constructed as `<Adapter>::new(Arc<SessionAdmission>)`
//! and implements the generated `<Plugin>Functions` trait of its declared
//! Functions and [`PluginSessions`]; the generated `<Plugin>Plugin` serves it
//! as a [`DefaultFormatAdapter`](crate::adapter::DefaultFormatAdapter).
//! Nothing here names a format.

use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{
    DirectoryRecognitionV1, InspectionTargetKindV1, InspectionTargetShapeV1,
    LocalFileReadLeaseModeV1, LocalFileReadLeasePolicyV1, OperationAuthorityKindV1,
    OperationClassV1, PluginRecognitionV1, RecognitionMarkerKindV1, RecognitionMarkerV1,
    plugin_provider_id,
};
use prisena_format_worker_runtime::AdapterFailure;

/// One declared Function and the class its `<function>.v1` operation runs as.
#[derive(Clone, Copy, Debug)]
pub struct DeclaredFunction {
    pub id: &'static str,
    pub class: OperationClassV1,
}

/// Offline recognition declared by a manifest; magic is lowercase hex and
/// directory markers are literal AND predicates, with no payload parsing.
#[derive(Clone, Copy, Debug)]
pub struct PluginRecognition {
    pub directory_markers: &'static [PluginRecognitionMarker],
    pub extensions: &'static [&'static str],
    pub magic_start_hex: Option<&'static str>,
    pub magic_end_hex: Option<&'static str>,
    /// The magic alone recognizes a local file whose name has no extension.
    pub magic_extensionless: bool,
}

/// One literal native declaration predicate below a directory candidate.
#[derive(Clone, Copy, Debug)]
pub struct PluginRecognitionMarker {
    pub path: &'static str,
    pub kind: RecognitionMarkerKindV1,
}

/// One Query setting a plugin adds to the engine's own: a switch the Host
/// freezes as `queryEngine.<key>` and the shared executor applies by
/// assigning each DataFusion configuration key in `engine_keys` its value.
#[derive(Clone, Copy, Debug)]
pub struct DeclaredQuerySetting {
    pub key: &'static str,
    pub display_name: &'static str,
    pub default: bool,
    pub engine_keys: &'static [&'static str],
}

#[derive(Clone, Copy, Debug)]
pub struct DeclaredFileReadLease {
    pub mode: LocalFileReadLeaseModeV1,
    pub maximum_source_bytes: u64,
    pub absent_suffixes: &'static [&'static str],
}

impl DeclaredFileReadLease {
    pub fn policy(&self) -> LocalFileReadLeasePolicyV1 {
        LocalFileReadLeasePolicyV1 {
            mode: self.mode,
            maximum_source_bytes: self.maximum_source_bytes,
            absent_suffixes: self
                .absent_suffixes
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }
}

impl DeclaredQuerySetting {
    /// The closed native Query layout owns this policy before TaskContext
    /// construction; a plugin switch must not expose an ignored override.
    pub fn assigns_table_layout_policy(&self) -> bool {
        self.engine_keys
            .contains(&"datafusion.catalog.information_schema")
    }

    /// The setting's key in a Query declaration and a frozen settings snapshot.
    pub fn snapshot_key(&self) -> String {
        format!("queryEngine.{}", self.key)
    }
}

/// The manifest facts the Worker describes and checks its adapter against.
#[derive(Clone, Copy, Debug)]
pub struct PluginManifest {
    pub id: &'static str,
    pub format_id: &'static str,
    pub target_kind: &'static str,
    pub target_shape: InspectionTargetShapeV1,
    /// The declaration's `open.order`, which `--describe` states.
    pub open_order: u16,
    pub functions: &'static [DeclaredFunction],
    /// The declared `sources`: the authority an Open, live read or Query of
    /// this plugin requires.
    pub source_authorities: &'static [OperationAuthorityKindV1],
    pub local_file_read_lease: Option<DeclaredFileReadLease>,
    pub recognition: PluginRecognition,
    /// The Query settings the plugin adds, which its Query declaration states
    /// after the engine's own.
    pub query_settings: &'static [DeclaredQuerySetting],
    /// Selects registration and the information-schema policy before binding.
    pub query_table_layout: prisena_format_plugin_contract::QueryTableLayoutV1,
    /// The ids of its documents' structural levels, in palette-slot order: the
    /// levels a document's table columns may name.
    pub levels: &'static [&'static str],
}

impl PluginManifest {
    pub fn provider_id(&self) -> String {
        plugin_provider_id(self.id)
    }

    pub fn target_kind(&self) -> InspectionTargetKindV1 {
        InspectionTargetKindV1::from_static(self.target_kind)
    }

    pub fn recognition(&self) -> PluginRecognitionV1 {
        PluginRecognitionV1 {
            directory: (!self.recognition.directory_markers.is_empty()).then(|| {
                DirectoryRecognitionV1 {
                    markers: self
                        .recognition
                        .directory_markers
                        .iter()
                        .map(|marker| RecognitionMarkerV1 {
                            path: marker.path.to_owned(),
                            kind: marker.kind,
                        })
                        .collect(),
                }
            }),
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
}

/// What every declared plugin implements beside its Functions: the release
/// of the Sessions its Open published (`SessionStore` provides both).
pub trait PluginSessions: Send + Sync + 'static {
    fn release_session(&self, session_id: &str);

    /// Consuming native store unlink and physical value destruction only.
    /// A void ordinary release or missing entry cannot authorize success.
    fn release_hdfs_session(
        &self,
        _session_id: &str,
        _original: &prisena_format_worker_runtime::HdfsExecutionHandle,
    ) -> Result<(), prisena_format_worker_runtime::NativeHdfsSessionReleaseError> {
        Err(prisena_format_worker_runtime::NativeHdfsSessionReleaseError::Unsupported)
    }

    /// Drop what one owner holds: a Session, or every Session of a closing
    /// Window.
    fn release_owner(&self, owner: &OwnerReference);

    fn revoke_connection_revision(&self, _connection_revision: &str) -> Result<(), AdapterFailure> {
        Ok(())
    }
}

/// Actual typed native adapter root captured by the generated factory before
/// erasure. This inline bundle creates no HDFS tracking allocation or authority.
pub struct NativeAdapterFactoryBundle {
    pub adapter: std::sync::Arc<dyn crate::adapter::DefaultFormatAdapter>,
    pub retirement: prisena_format_worker_runtime::NativeHdfsBaseRetirement,
}
