//! Strict, frontend-independent declarations shared by the native Host and the
//! single Worker binary.
//!
//! This crate deliberately contains no discovery, filesystem, process or Tauri
//! code. The host validates all value grammars and identities before publishing
//! these declarations as an admitted snapshot. [`BUILD_ID`] is computed from
//! this crate's own sources by its build script (ADR-0155).

pub mod captured_copy;
mod failure;
mod generation;
pub mod grpc;
mod job_policy;
mod operation;
pub mod performance_baseline;
mod query;
pub mod range_channel;
pub mod worker_diagnostics;
pub mod worker_log;
pub mod worker_memory;

pub use failure::*;
pub use generation::*;
pub use grpc::wire as grpc_wire;
pub use job_policy::*;
pub use operation::*;
pub use query::*;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Deterministic identity of this contract crate's sources (`Cargo.toml`,
/// `build.rs`, `src/` and `proto/`). Host and Worker link this crate, so a
/// Worker binary built from the same contract source reports the same value in
/// `--describe` and in its startup Hello; a stale binary does not (ADR-0155).
pub const BUILD_ID: &str = env!("PRISENA_BUILD_ID");
/// The `--describe` and startup-Hello protocol between the Host and a Worker.
pub const WORKER_PROTOCOL_VERSION: &str = "prisena-worker-protocol-v4";
/// The one Worker executable name, beside the Host executable in development
/// (`target/<profile>/`) and in the bundle (`Contents/MacOS/`).
pub const WORKER_EXECUTABLE_NAME: &str = "prisena-default-worker";
pub const BUILD_ID_HEX_LENGTH: usize = 16;
pub const MAX_DIAGNOSTIC_SUBJECT_BYTES: usize = 96;
pub const MAX_WORKER_DISPLAY_NAME_BYTES: usize = 96;

pub const MAX_WORKER_PLUGINS: usize = 32;
pub const MAX_WORKER_DESCRIPTION_BYTES: u64 = 1024 * 1024;
pub const MAX_PLUGIN_ID_BYTES: usize = 64;
pub const MAX_FORMAT_IDENTIFIER_BYTES: usize = 64;
pub const MAX_FUNCTION_ID_BYTES: usize = 96;
pub const MAX_FUNCTIONS_PER_PLUGIN: usize = 128;
pub const MAX_RECOGNITION_EXTENSIONS: usize = 16;
pub const MAX_RECOGNITION_MARKERS: usize = 4;
pub const MAX_RECOGNITION_MARKER_DEPTH: usize = 4;
pub const MAX_MAGIC_PATTERN_BYTES: usize = 64;
pub const MAX_RECOGNITION_BYTES_PER_CANDIDATE: usize = 4096;
pub const MAX_ID_BYTES: usize = 96;
pub const MAX_RELATIVE_PATH_BYTES: usize = 512;
pub const MAX_PATH_COMPONENTS: usize = 24;
pub const MAX_PATH_COMPONENT_BYTES: usize = 128;
pub const MAX_EXTENSION_BYTES: usize = 24;
pub const MAX_LAUNCH_NONCE_BYTES: usize = 96;
pub const MAX_PROCESS_EPOCH_BYTES: usize = 96;
pub const MAX_SOURCE_PATH_BYTES: usize = 4096;
pub const MAX_REMOTE_ENDPOINT_BYTES: usize = 2048;
pub const MAX_REMOTE_LOCATION_BYTES: usize = 1024;
pub const MAX_DIAGNOSTICS: usize = 64;
pub const MAX_CAPABILITY_DIRECTORY_BYTES: usize = 1024 * 1024;
pub const MAX_FUNCTION_IMPLEMENTATIONS: usize = 512;
/// One startup frame carries at most one bounded operation catalog.
pub const MAX_STARTUP_FRAME_BYTES: usize = MAX_OPERATION_CATALOG_BYTES as usize + 64 * 1024;
/// Bound for the one `--describe` run at application start.
pub const WORKER_DESCRIBE_TIMEOUT_MILLIS: u64 = 10_000;
pub const STARTUP_HELLO_TIMEOUT_MILLIS: u64 = 5_000;
pub const STARTUP_SHUTDOWN_TIMEOUT_MILLIS: u64 = 2_000;
pub const CAPABILITY_DIRECTORY_SCHEMA_V2: &str = "prisena-format-capability-directory-v2";
/// Format identities one directory entry may state as verified.
pub const MAX_DIRECTORY_FORMAT_IDS: usize = 32;

/// An opaque Host reference (an entry, an epoch, a stream): safe ASCII of at
/// most [`MAX_ID_BYTES`] bytes with no `..`.
pub const SAFE_REFERENCE_PATTERN: &str = "^(?!.*\\.\\.)[A-Za-z0-9][A-Za-z0-9._:+-]{0,95}$";
/// A stable identifier or diagnostic subject: safe ASCII of at most
/// [`MAX_ID_BYTES`] bytes with no `..`, never a path.
pub const SAFE_SUBJECT_PATTERN: &str = "^(?!.*\\.\\.)[A-Za-z0-9][A-Za-z0-9._+-]{0,95}$";
/// A plugin identity (see [`valid_plugin_id`]).
pub const PLUGIN_ID_PATTERN: &str = "^[a-z][a-z0-9]*(-[a-z0-9]+)*$";
/// A format identity or target kind (see [`valid_format_identifier`]).
pub const FORMAT_IDENTIFIER_PATTERN: &str = "^[a-z][A-Za-z0-9]{0,63}$";
/// An operation key.
pub const OPERATION_KEY_PATTERN: &str = "^[a-z][A-Za-z0-9._-]{0,127}$";
/// A canonical unsigned decimal of at most twenty digits.
pub const DECIMAL_PATTERN: &str = "^(0|[1-9][0-9]{0,19})$";
/// A lowercase SHA-256 value.
pub const SHA256_PATTERN: &str = "^[0-9a-f]{64}$";
/// A display name: one non-empty line with no control character.
pub const DISPLAY_NAME_PATTERN: &str = "^[^\\u0000-\\u001F\\u007F-\\u009F]+$";

/// A string schema whose only value is `value`, such as a `schemaVersion`.
pub(crate) fn constant_string_schema(value: &str) -> schemars::schema::Schema {
    schemars::schema::SchemaObject {
        instance_type: Some(schemars::schema::InstanceType::String.into()),
        const_value: Some(value.into()),
        ..Default::default()
    }
    .into()
}

fn capability_directory_schema(
    _: &mut schemars::r#gen::SchemaGenerator,
) -> schemars::schema::Schema {
    constant_string_schema(CAPABILITY_DIRECTORY_SCHEMA_V2)
}

/// A plugin identity (`plugins/formats/<id>`): lowercase kebab-case of at most
/// [`MAX_PLUGIN_ID_BYTES`] bytes.
pub fn valid_plugin_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_PLUGIN_ID_BYTES
        && value.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
        && value.as_bytes()[0].is_ascii_lowercase()
}

/// A format identity or an Inspection target kind: a lower-camel ASCII
/// identifier of at most [`MAX_FORMAT_IDENTIFIER_BYTES`] bytes.
pub const fn valid_format_identifier(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_FORMAT_IDENTIFIER_BYTES {
        return false;
    }
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    let mut index = 1;
    while index < bytes.len() {
        if !bytes[index].is_ascii_alphanumeric() {
            return false;
        }
        index += 1;
    }
    true
}

/// A public Function: `<formatId>.<kebab-name>` of at most
/// [`MAX_FUNCTION_ID_BYTES`] bytes, owned by the format before the dot.
pub fn valid_function_id(value: &str) -> bool {
    value.len() <= MAX_FUNCTION_ID_BYTES
        && value.split_once('.').is_some_and(|(format, name)| {
            valid_format_identifier(format)
                && name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                && name.split('-').all(|part| {
                    !part.is_empty()
                        && part
                            .bytes()
                            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
                })
        })
}

/// The format that owns a valid Function identity.
pub fn function_format(function_id: &str) -> Option<&str> {
    valid_function_id(function_id)
        .then(|| function_id.split_once('.').map(|(format, _)| format))
        .flatten()
}

/// The Worker group routing identity of a plugin's processes. It is derived
/// from the plugin identity rather than declared separately.
pub fn plugin_provider_id(plugin_id: &str) -> String {
    format!("prisena.plugin.{plugin_id}.v1")
}

/// A lowercase SHA-256 value on the wire. The host validates its exact grammar.
#[derive(
    Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct Sha256Digest(#[schemars(schema_with = "sha256_schema")] pub String);

/// The schema of a [`Sha256Digest`]. A transparent newtype takes its field's
/// type schema and ignores the field's validation attributes, so the pattern
/// is stated here.
fn sha256_schema(_: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
    schemars::schema::SchemaObject {
        instance_type: Some(schemars::schema::InstanceType::String.into()),
        string: Some(Box::new(schemars::schema::StringValidation {
            pattern: Some(SHA256_PATTERN.to_owned()),
            ..Default::default()
        })),
        ..Default::default()
    }
    .into()
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlatformIdentity {
    pub operating_system: String,
    pub architecture: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartupAdmissionDiagnostic {
    pub code: StartupAdmissionDiagnosticCode,
    /// Safe ASCII context matching `[A-Za-z0-9][A-Za-z0-9._+-]{0,95}` without
    /// `..`. It never contains an absolute or relative filesystem path.
    #[schemars(regex = "SAFE_SUBJECT_PATTERN")]
    pub subject: String,
}

/// Why the Worker description, a described plugin or a plugin's process is
/// not usable. The frontend mirrors these spellings.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum StartupAdmissionDiagnosticCode {
    InvalidIdentifier,
    DescriptionBoundsExceeded,
    MissingWorkerArtifact,
    PlatformMismatch,
    FunctionOwnerMismatch,
    FunctionNotProvided,
    IncompleteFunctionClosure,
    InvalidRecognitionRule,
    RecognitionBoundsExceeded,
    MissingRecognitionRule,
    WorkerLaunchFailed,
    WorkerHelloTimeout,
    WorkerProtocolFailure,
    WorkerExited,
    WorkerMemoryLimit,
    WorkerIdentityMismatch,
    WorkerShutdownFailure,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum WorkerAvailabilityStatusV1 {
    NotStarted,
    Starting,
    Ready,
    Failed,
    Stopping,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum WorkerRecoveryStateV1 {
    None,
    CleanupPending,
    Retryable,
    RepairRequired,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum CapabilityDirectoryRootStatusV1 {
    Ready,
    Failed,
    Stopping,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilityDirectoryRootV1 {
    pub status: CapabilityDirectoryRootStatusV1,
    #[schemars(length(max = "MAX_DIAGNOSTICS"))]
    pub diagnostics: Vec<StartupAdmissionDiagnostic>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerCapabilityEntryV1 {
    #[schemars(regex = "SAFE_REFERENCE_PATTERN")]
    pub entry_reference: String,
    #[schemars(regex = "SAFE_SUBJECT_PATTERN")]
    pub entry_id: String,
    /// The plugin identity this entry serves.
    #[schemars(regex = "PLUGIN_ID_PATTERN", length(max = "MAX_PLUGIN_ID_BYTES"))]
    pub plugin_id: String,
    #[schemars(
        regex = "DISPLAY_NAME_PATTERN",
        length(max = "MAX_WORKER_DISPLAY_NAME_BYTES")
    )]
    pub display_name: String,
    /// Decimal monotonic value scoped to this fixed entry.
    #[schemars(regex = "DECIMAL_PATTERN")]
    pub state_revision: String,
    pub status: WorkerAvailabilityStatusV1,
    pub recovery: WorkerRecoveryStateV1,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_ceiling: Option<worker_memory::WorkerMemoryReadingV1>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_memory_limit: Option<worker_memory::WorkerMemoryLimitV1>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "SAFE_REFERENCE_PATTERN")]
    pub epoch_reference: Option<String>,
    /// The plugin's public Functions. A refused plugin keeps the valid
    /// Functions its description named so its failure stays explained.
    #[schemars(
        length(max = "MAX_FUNCTIONS_PER_PLUGIN"),
        inner(regex = "SAFE_SUBJECT_PATTERN")
    )]
    pub expected_function_ids: Vec<String>,
    /// The values below exist only for a plugin admitted from the Worker
    /// binary's `--describe` output.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "SAFE_SUBJECT_PATTERN")]
    pub verified_worker_group_id: Option<String>,
    #[schemars(
        length(max = "MAX_DIRECTORY_FORMAT_IDS"),
        inner(regex = "SAFE_SUBJECT_PATTERN")
    )]
    pub verified_format_ids: Vec<String>,
    #[schemars(
        length(max = "MAX_FUNCTIONS_PER_PLUGIN"),
        inner(regex = "SAFE_SUBJECT_PATTERN")
    )]
    pub verified_function_ids: Vec<String>,
    #[schemars(length(max = "MAX_DIAGNOSTICS"))]
    pub diagnostics: Vec<StartupAdmissionDiagnostic>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QualifiedFunctionImplementationV1 {
    #[schemars(regex = "SAFE_REFERENCE_PATTERN")]
    pub entry_reference: String,
    #[schemars(regex = "SAFE_SUBJECT_PATTERN")]
    pub worker_group_id: String,
    #[schemars(regex = "OPERATION_KEY_PATTERN")]
    pub operation_key: String,
    #[schemars(regex = "SAFE_SUBJECT_PATTERN")]
    pub function_id: String,
    pub class: OperationClassV1,
    pub operation_contract: OperationContractIdentity,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatCapabilityDirectoryV1 {
    /// [`CAPABILITY_DIRECTORY_SCHEMA_V2`].
    #[schemars(schema_with = "capability_directory_schema")]
    pub schema_version: String,
    #[schemars(regex = "SAFE_REFERENCE_PATTERN")]
    pub stream_id: String,
    /// Decimal monotonic process-lifetime value.
    #[schemars(regex = "DECIMAL_PATTERN")]
    pub revision: String,
    pub root: CapabilityDirectoryRootV1,
    #[schemars(length(max = "MAX_WORKER_PLUGINS"))]
    pub workers: Vec<WorkerCapabilityEntryV1>,
    #[schemars(length(max = "MAX_FUNCTION_IMPLEMENTATIONS"))]
    pub implementations: Vec<QualifiedFunctionImplementationV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilityDirectoryInvalidationV1 {
    #[schemars(regex = "SAFE_REFERENCE_PATTERN")]
    pub stream_id: String,
    #[schemars(regex = "DECIMAL_PATTERN")]
    pub revision: String,
}

/// How a recognized source can be opened: through a local descriptor, the
/// Worker's remote proxy, or a Host-captured copy of one remote file
/// (ADR-0242). The Host derives it from a plugin's Open authority.
#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum SourceMode {
    LocalFd,
    RemoteProxy,
    RemoteRange,
    CapturedCopy,
}

/// Whether a plugin's Inspection target, and its generated output, is one
/// file or one directory tree (`targetShape` in its manifest).
#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum InspectionTargetShapeV1 {
    File,
    Directory,
}

/// Offline file or directory recognition a plugin manifest declares. A file
/// matches when its name ends with one extension (ASCII case-insensitive) and
/// every declared magic matches its first or last bytes. With
/// `magic_extensionless`, a local file whose name has no `.` (such as Hive's
/// `000000_0`) matches on its declared magic alone.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginRecognitionV1 {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<String>,
    /// Literal AND predicates below a directory candidate, never table state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<DirectoryRecognitionV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub magic_start_hex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub magic_end_hex: Option<String>,
    /// Requires a start or end magic. Object-store discovery reads no bytes,
    /// so it never applies to a remote listing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub magic_extensionless: bool,
}

/// Every marker must match; no wildcard, listing or payload read is implied.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DirectoryRecognitionV1 {
    #[schemars(length(min = 1, max = "MAX_RECOGNITION_MARKERS"))]
    pub markers: Vec<RecognitionMarkerV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecognitionMarkerV1 {
    #[schemars(length(min = 1, max = "MAX_RELATIVE_PATH_BYTES"))]
    pub path: String,
    pub kind: RecognitionMarkerKindV1,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RecognitionMarkerKindV1 {
    File,
    Directory,
}

/// What `prisena-default-worker --describe` prints: every plugin compiled into
/// this Worker binary. The Host runs it once at application start, requires
/// its own [`BUILD_ID`] and [`WORKER_PROTOCOL_VERSION`], and creates one lazy
/// availability entry per described plugin (ADR-0155).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerDescriptionV1 {
    pub build_id: String,
    pub protocol_version: String,
    pub plugins: Vec<WorkerPluginDescriptionV1>,
}

/// One compiled plugin: the facts of its `plugins/formats/<id>/plugin.json`
/// plus the operation catalog its adapter contributes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerPluginDescriptionV1 {
    /// The plugin identity selected per process with `--plugin <id>`.
    pub id: String,
    pub format_id: String,
    /// The Worker group routing identity of this plugin's processes,
    /// [`plugin_provider_id`] of `id`.
    pub provider_id: String,
    pub target_kind: InspectionTargetKindV1,
    pub target_shape: InspectionTargetShapeV1,
    /// The declaration's `open.order`. Among a format's described plugins the
    /// lowest is the format's registered whole-plugin default. Absent (0) only
    /// in a description from another build, which is refused by its identity.
    #[serde(default)]
    pub open_order: u16,
    pub recognition: PluginRecognitionV1,
    /// Sorted, unique public Functions this plugin provides in this binary.
    pub functions: Vec<String>,
    pub operation_catalog: OperationCatalogV1,
    /// Compatibility fingerprint reported at discovery and again at startup.
    /// A missing value allows a stale binary to be refused by Build Identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_payload_schema_sha256: Option<Sha256Digest>,
}

/// The Host's first startup frame to a process started with `--plugin <id>`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerStartupRequestV2 {
    pub build_id: String,
    pub protocol_version: String,
    pub plugin_id: String,
    pub launch_nonce: String,
    pub process_epoch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_ceiling: Option<worker_memory::WorkerMemoryCeilingV1>,
}

/// The Worker's reply. It always reports the Worker's own build identity, so a
/// mismatched binary is refused by the Host with both identities named instead
/// of an opaque protocol failure. The Host requires equal build identity and
/// protocol version, the requested plugin, the fresh nonce and epoch, and an
/// operation catalog and private payload schema fingerprint that match the
/// admitted description.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerStartupHelloV2 {
    pub build_id: String,
    pub protocol_version: String,
    pub plugin_id: String,
    pub provider_id: String,
    pub operation_catalog: OperationCatalogV1,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_payload_schema_sha256: Option<Sha256Digest>,
    pub launch_nonce: String,
    pub process_epoch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_ceiling: Option<worker_memory::WorkerMemoryCeilingV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerStartupShutdownV1 {
    pub launch_nonce: String,
    pub process_epoch: String,
    pub shutdown_nonce: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerStartupStoppedV1 {
    pub launch_nonce: String,
    pub process_epoch: String,
    pub shutdown_nonce: String,
    pub clean: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NamedSemanticRevision {
    pub name: String,
    pub revision: String,
}

pub(crate) fn named_revision(name: &str, revision: &str) -> NamedSemanticRevision {
    NamedSemanticRevision {
        name: name.into(),
        revision: revision.into(),
    }
}

pub(crate) fn canonical_json_bytes(value: serde_json::Value) -> Vec<u8> {
    fn canonicalize(value: serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::Object(values) => {
                let mut entries = values.into_iter().collect::<Vec<_>>();
                entries.sort_by(|left, right| left.0.cmp(&right.0));
                serde_json::Value::Object(
                    entries
                        .into_iter()
                        .map(|(key, value)| (key, canonicalize(value)))
                        .collect(),
                )
            }
            serde_json::Value::Array(values) => {
                serde_json::Value::Array(values.into_iter().map(canonicalize).collect())
            }
            value => value,
        }
    }
    serde_json::to_vec(&canonicalize(value)).expect("canonical JSON value is serializable")
}

pub(crate) fn digest_bytes(value: &[u8]) -> Sha256Digest {
    let digest = Sha256::digest(value);
    let mut text = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        write!(&mut text, "{byte:02x}").expect("writing to String cannot fail");
    }
    Sha256Digest(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn platform() -> PlatformIdentity {
        PlatformIdentity {
            operating_system: "macos".into(),
            architecture: "aarch64".into(),
        }
    }

    fn plugin() -> WorkerPluginDescriptionV1 {
        WorkerPluginDescriptionV1 {
            id: "parquet".into(),
            format_id: "parquet".into(),
            provider_id: plugin_provider_id("parquet"),
            target_kind: InspectionTargetKindV1::from_static("parquetFile"),
            target_shape: InspectionTargetShapeV1::File,
            open_order: 10,
            recognition: PluginRecognitionV1 {
                directory: None,
                extensions: vec![".parquet".into()],
                magic_start_hex: Some("50415231".into()),
                magic_end_hex: None,
                magic_extensionless: false,
            },
            functions: vec!["parquet.open".into(), "parquet.recognize".into()],
            operation_catalog: lifecycle_test_operation_catalog_v1(&platform()),
            private_payload_schema_sha256: Some(Sha256Digest("a".repeat(64))),
        }
    }

    #[test]
    fn description_rejects_unknown_fields() {
        let description = r#"{
          "buildId":"0123456789abcdef",
          "protocolVersion":"prisena-worker-protocol-v4",
          "plugins":[],
          "packages":[]
        }"#;
        assert!(serde_json::from_str::<WorkerDescriptionV1>(description).is_err());
        let mut plugin = serde_json::to_value(plugin()).unwrap();
        assert_eq!(plugin["openOrder"], 10);
        // A description from before `openOrder` still decodes, so the Host
        // can refuse it by its build identity rather than as unreadable.
        let mut earlier = plugin.clone();
        earlier.as_object_mut().unwrap().remove("openOrder");
        assert_eq!(
            serde_json::from_value::<WorkerPluginDescriptionV1>(earlier)
                .unwrap()
                .open_order,
            0
        );
        plugin["frontendProfile"] = serde_json::json!("frontend.parquet.v2");
        assert!(serde_json::from_value::<WorkerPluginDescriptionV1>(plugin).is_err());
        let recognition = r#"{"extensions":[".pq"],"sourceModes":["localFd"]}"#;
        assert!(serde_json::from_str::<PluginRecognitionV1>(recognition).is_err());
    }

    #[test]
    fn identity_grammars_admit_declared_camel_formats_only() {
        for id in ["parquet", "parquet-second", "csv-probe", "a1-b2"] {
            assert!(valid_plugin_id(id), "{id}");
        }
        for id in [
            "",
            "Parquet",
            "-parquet",
            "parquet-",
            "parquet--second",
            "par_quet",
        ] {
            assert!(!valid_plugin_id(id), "{id}");
        }
        for id in ["parquet", "parquetFile", "csvProbe", "csvProbeFile", "x1"] {
            assert!(valid_format_identifier(id), "{id}");
        }
        for id in ["", "ParquetFile", "parquet-file", "parquet.file", "1x"] {
            assert!(!valid_format_identifier(id), "{id}");
        }
        for id in ["parquet.open", "parquet.row-groups", "csvProbe.open"] {
            assert!(valid_function_id(id), "{id}");
        }
        for id in [
            "parquet",
            "parquet.",
            ".open",
            "parquet.Open",
            "parquet.a--b",
            "a.b.c",
        ] {
            assert!(!valid_function_id(id), "{id}");
        }
        assert_eq!(function_format("csvProbe.open"), Some("csvProbe"));
        assert_eq!(function_format("csvProbe"), None);
        assert_eq!(plugin_provider_id("parquet"), "prisena.plugin.parquet.v1");
    }

    #[test]
    fn target_kind_is_a_validated_string_on_the_wire() {
        let kind = InspectionTargetKindV1::from_static("parquetFile");
        assert_eq!(serde_json::to_value(&kind).unwrap(), "parquetFile");
        assert_eq!(
            serde_json::from_str::<InspectionTargetKindV1>(r#""csvProbeFile""#).unwrap(),
            InspectionTargetKindV1::new("csvProbeFile").unwrap()
        );
        assert_eq!(
            serde_json::from_str::<InspectionTargetKindV1>(r#""parquetFile""#).unwrap(),
            kind
        );
        for invalid in [r#""""#, r#""parquet-file""#, r#""ParquetFile""#, "1"] {
            assert!(serde_json::from_str::<InspectionTargetKindV1>(invalid).is_err());
        }
        assert!(InspectionTargetKindV1::new("Parquet").is_none());
        assert_eq!(
            serde_json::to_value(InspectionTargetShapeV1::Directory).unwrap(),
            "directory"
        );
    }

    #[test]
    fn build_identity_is_short_lowercase_hex_and_protocol_is_a_wire_id() {
        assert_eq!(BUILD_ID.len(), BUILD_ID_HEX_LENGTH);
        assert!(
            BUILD_ID
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        );
        assert!(grpc::valid_wire_id(WORKER_PROTOCOL_VERSION, MAX_ID_BYTES));
        assert!(grpc::valid_wire_id(WORKER_EXECUTABLE_NAME, MAX_ID_BYTES));
    }

    #[test]
    fn startup_frames_carry_build_identity_protocol_plugin_catalog_and_private_schema() {
        let hello = WorkerStartupHelloV2 {
            build_id: BUILD_ID.into(),
            protocol_version: WORKER_PROTOCOL_VERSION.into(),
            plugin_id: "parquet".into(),
            provider_id: plugin_provider_id("parquet"),
            operation_catalog: lifecycle_test_operation_catalog_v1(&platform()),
            private_payload_schema_sha256: Some(Sha256Digest("a".repeat(64))),
            launch_nonce: "e".repeat(64),
            process_epoch: "epoch-1".into(),
            memory_ceiling: None,
        };
        let value = serde_json::to_value(&hello).unwrap();
        for field in [
            "buildId",
            "protocolVersion",
            "pluginId",
            "providerId",
            "operationCatalog",
            "privatePayloadSchemaSha256",
            "launchNonce",
            "processEpoch",
        ] {
            assert!(value.get(field).is_some(), "missing {field}");
        }
        assert!(value.get("artifact").is_none());
        assert_eq!(
            serde_json::from_value::<WorkerStartupHelloV2>(value.clone()).unwrap(),
            hello
        );
        let mut retired = value;
        retired["artifact"] = serde_json::json!({"manifestSha256": "0".repeat(64)});
        assert!(serde_json::from_value::<WorkerStartupHelloV2>(retired).is_err());

        let request = WorkerStartupRequestV2 {
            build_id: hello.build_id,
            protocol_version: hello.protocol_version,
            plugin_id: hello.plugin_id,
            launch_nonce: hello.launch_nonce,
            process_epoch: hello.process_epoch,
            memory_ceiling: None,
        };
        assert_eq!(
            serde_json::to_value(request).unwrap()["processEpoch"],
            "epoch-1"
        );
    }

    #[test]
    fn worker_description_round_trips_exact_camel_case_fields() {
        let description = WorkerDescriptionV1 {
            build_id: BUILD_ID.into(),
            protocol_version: WORKER_PROTOCOL_VERSION.into(),
            plugins: vec![plugin()],
        };
        let encoded = serde_json::to_string(&description).unwrap();
        for field in [
            "\"formatId\":\"parquet\"",
            "\"targetKind\":\"parquetFile\"",
            "\"targetShape\":\"file\"",
            "\"magicStartHex\":\"50415231\"",
            "\"operationCatalog\"",
        ] {
            assert!(encoded.contains(field), "missing {field}");
        }
        assert!(!encoded.contains("magicEndHex"));
        assert_eq!(
            serde_json::from_str::<WorkerDescriptionV1>(&encoded).unwrap(),
            description
        );
    }

    #[test]
    fn capability_directory_carries_no_contract_fingerprints() {
        let schema =
            serde_json::to_string(&schemars::schema_for!(FormatCapabilityDirectoryV1)).unwrap();
        for retired in [
            "startupContract",
            "functionCatalogSha256",
            "verifiedPackageId",
            "launchPolicy",
            "requestSchemaSha256",
            "checking",
        ] {
            assert!(!schema.contains(retired), "{retired}");
        }
        assert!(schema.contains("pluginId"));
    }

    #[test]
    fn directory_recognition_serializes_only_its_closed_literal_predicates() {
        let json = r#"{"directory":{"markers":[{"path":"meta/hint","kind":"file"}]}}"#;
        let recognition: PluginRecognitionV1 = serde_json::from_str(json).unwrap();
        assert!(recognition.extensions.is_empty());
        assert_eq!(
            recognition.directory.as_ref().unwrap().markers[0].kind,
            RecognitionMarkerKindV1::File
        );
        assert_eq!(
            serde_json::to_value(&recognition).unwrap(),
            serde_json::from_str::<serde_json::Value>(json).unwrap()
        );
        for invalid in [
            r#"{"directory":{"markers":[],"optional":true}}"#,
            r#"{"directory":{"markers":[{"path":"meta","kind":"symlink"}]}}"#,
            r#"{"directory":{"markers":[{"path":"meta","kind":"file","optional":true}]}}"#,
            r#"{"directory":{"markers":[{"path":"meta"}]}}"#,
        ] {
            assert!(
                serde_json::from_str::<PluginRecognitionV1>(invalid).is_err(),
                "{invalid}"
            );
        }
    }
}
