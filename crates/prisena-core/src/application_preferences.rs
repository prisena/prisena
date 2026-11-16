//! Non-secret application preference sections of the settings document.
//!
//! Four Settings Domains — Appearance, Query Engine, Opening & Resources, and Evidence —
//! are stored as optional document sections whose absent fields mean the
//! registered default. Committing a value equal to its default unsets the field,
//! so a stored key always means "modified" and the document never accumulates
//! redundant entries. Validation rejects an out-of-range value rather than
//! clamping it. Effect Timing is a presentation concern and is not stored here.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

use prisena_format_plugin_contract as worker_contract;
use prisena_format_plugin_contract::{
    WorkerJobSettingsCatalogV1, WorkerJobSettingsErrorCodeV1, WorkerJobSettingsV1,
    managed_worker_job_settings_catalog_v1, validate_worker_job_settings_v1,
};

/// The registered default for `queryEngine.memoryLimitMib`: no bound.
pub const DEFAULT_MEMORY_LIMIT_MIB: Option<u64> = None;
/// The registered default for `queryEngine.diskSpill`.
pub const DEFAULT_DISK_SPILL: bool = true;
/// The registered default for `queryEngine.targetPartitions`: engine automatic.
pub const DEFAULT_TARGET_PARTITIONS: u32 = 0;
/// Async execution threads per Query; one preserves the current-thread runtime.
pub const DEFAULT_EXECUTOR_THREADS: u32 = 1;
pub const MAX_EXECUTOR_THREADS: u32 = 16;
/// The registered default for `queryEngine.batchSize`.
pub const DEFAULT_BATCH_SIZE: u32 = 8_192;
/// The engine's own Query Engine keys. Every other `queryEngine` key is a
/// switch a plugin declares (`querySettings` in its `plugin.json`).
pub const ENGINE_QUERY_SETTING_KEYS: [&str; 5] = [
    "memoryLimitMib",
    "diskSpill",
    "targetPartitions",
    "executorThreads",
    "batchSize",
];
/// Plugin-declared switches one Settings Document may store.
pub const MAX_PLUGIN_QUERY_SETTINGS: usize = 64;

/// The registered defaults for Opening & Resources, mirroring the shipped
/// `OpenBudgetPolicy` defaults expressed at MiB and second granularity.
pub const DEFAULT_SESSION_RETAINED_MIB: u64 = worker_contract::DEFAULT_SESSION_RETAINED_MIB;
pub const DEFAULT_PROCESS_RETAINED_MIB: u64 = worker_contract::DEFAULT_PROCESS_RETAINED_MIB;
pub const DEFAULT_PROCESS_SESSIONS: u32 = worker_contract::DEFAULT_PROCESS_SESSIONS as u32;
pub const DEFAULT_OPEN_DEADLINE_SECONDS: u64 = worker_contract::DEFAULT_OPEN_DEADLINE_SECONDS;
/// The registered default for `openBudget.evidenceWindowRows`: how many rows one
/// bounded evidence window retains and renders. A window is a resource decision
/// before it is a presentation one — every row in it is retained metadata — so
/// it is registered here beside the retention budgets it spends.
pub const DEFAULT_EVIDENCE_WINDOW_ROWS: u32 = worker_contract::DEFAULT_EVIDENCE_WINDOW_ROWS as u32;

const MIN_MEMORY_LIMIT_MIB: u64 = 256;
const MAX_TARGET_PARTITIONS: u32 = 64;
const MIN_BATCH_SIZE: u32 = 512;
const MAX_BATCH_SIZE: u32 = 65_536;
// The Open budget policy's own cross-field invariants bound these two: one
// Parquet subject's fixed 192 MiB retention is a floor for a Session, and the
// fixed 512 MiB attempt high-water mark is its ceiling. A wider range would
// admit values the policy then refuses, so the surface stops where it does.
pub const MIN_SESSION_RETAINED_MIB: u64 = worker_contract::MIN_SESSION_RETAINED_MIB;
pub const MAX_SESSION_RETAINED_MIB: u64 = worker_contract::MAX_SESSION_RETAINED_MIB;
pub const MIN_PROCESS_RETAINED_MIB: u64 = worker_contract::MIN_PROCESS_RETAINED_MIB;
pub const MAX_PROCESS_RETAINED_MIB: u64 = worker_contract::MAX_PROCESS_RETAINED_MIB;
const MIN_PROCESS_SESSIONS: u32 = worker_contract::MIN_PROCESS_SESSIONS as u32;
const MAX_PROCESS_SESSIONS: u32 = worker_contract::MAX_PROCESS_SESSIONS as u32;
// The 25 s floor is the admitted range of the persisted settings document; it
// is kept unchanged so existing documents keep their meaning.
pub const MIN_OPEN_DEADLINE_SECONDS: u64 = worker_contract::MIN_OPEN_DEADLINE_SECONDS;
pub const MAX_OPEN_DEADLINE_SECONDS: u64 = worker_contract::MAX_OPEN_DEADLINE_SECONDS;
// A window under ten rows pages more than it shows, and the ceiling is the one
// the bounded readers already refuse to exceed for a single request.
pub const MIN_EVIDENCE_WINDOW_ROWS: u32 = worker_contract::MIN_EVIDENCE_WINDOW_ROWS as u32;
pub const MAX_EVIDENCE_WINDOW_ROWS: u32 = worker_contract::MAX_EVIDENCE_WINDOW_ROWS as u32;

/// One admitted group of application-wide settings.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum SettingsDomain {
    Appearance,
    QueryEngine,
    OpenBudget,
    Evidence,
    PluginDefaults,
}

/// Formats one Settings Document may store a whole-plugin default for: one
/// per plugin a Worker may describe.
pub const MAX_PLUGIN_DEFAULTS: usize = worker_contract::MAX_WORKER_PLUGINS;

/// A plugin the Worker described that a whole-plugin default may name: its
/// identity, the format it opens and its declaration's `open.order`. The
/// settings document cannot know which plugins a build describes, so the
/// Host passes these to every projection and plugin-default mutation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PluginDefaultCandidate {
    pub plugin_id: String,
    pub format_id: String,
    pub open_order: u16,
}

/// The registered default of one format: its described plugin with the
/// lowest `open.order` (identity breaks a tie), or `None` when this build
/// describes no plugin of that format.
pub fn registered_plugin_default<'a>(
    format_id: &str,
    plugins: &'a [PluginDefaultCandidate],
) -> Option<&'a str> {
    plugins
        .iter()
        .filter(|plugin| plugin.format_id == format_id)
        .min_by(|left, right| {
            (left.open_order, &left.plugin_id).cmp(&(right.open_order, &right.plugin_id))
        })
        .map(|plugin| plugin.plugin_id.as_str())
}

/// Whole-plugin choices for new operations, keyed by format identity; no
/// per-capability mixing. The document stores `pluginDefaults` as an object
/// from format identity to plugin identity, so a schema-V5 document that
/// stores `pluginDefaults.parquet` decodes unchanged. A format's effective
/// default is its stored choice when that names a described plugin of the
/// format, else the format's registered default
/// ([`registered_plugin_default`]); a choice equal to the registered default
/// is not stored.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct PluginDefaultsSection {
    choices: BTreeMap<String, String>,
}

impl PluginDefaultsSection {
    /// The plugin the document stores for `format_id`, whether or not this
    /// build describes it.
    pub fn stored(&self, format_id: &str) -> Option<&str> {
        self.choices.get(format_id).map(String::as_str)
    }

    /// The plugin that serves new independent work for `format_id`: the
    /// stored choice when it names a described plugin of that format, else
    /// the registered default; `None` when no plugin of the format is
    /// described.
    pub fn effective(&self, format_id: &str, plugins: &[PluginDefaultCandidate]) -> Option<String> {
        self.stored(format_id)
            .filter(|stored| {
                plugins
                    .iter()
                    .any(|plugin| plugin.format_id == format_id && plugin.plugin_id == *stored)
            })
            .or_else(|| registered_plugin_default(format_id, plugins))
            .map(str::to_owned)
    }

    /// Every described format's effective default.
    pub fn effective_by_format(
        &self,
        plugins: &[PluginDefaultCandidate],
    ) -> BTreeMap<String, String> {
        described_formats(plugins)
            .filter_map(|format_id| {
                self.effective(format_id, plugins)
                    .map(|plugin_id| (format_id.to_owned(), plugin_id))
            })
            .collect()
    }

    pub fn validate(&self) -> Result<(), PreferenceValidationError> {
        let identities_valid = self.choices.iter().all(|(format_id, plugin_id)| {
            worker_contract::valid_format_identifier(format_id)
                && worker_contract::valid_plugin_id(plugin_id)
        });
        if self.choices.len() > MAX_PLUGIN_DEFAULTS || !identities_valid {
            return Err(PreferenceValidationError::OutOfRange {
                field: "pluginDefaults",
            });
        }
        Ok(())
    }

    pub fn is_default(&self) -> bool {
        self.choices.is_empty()
    }

    /// Store `plugin_id` for `format_id`, or remove the choice when it is
    /// `None` or the format's registered default. Reports whether the section
    /// changed.
    pub fn set(
        &mut self,
        format_id: &str,
        plugin_id: Option<String>,
        plugins: &[PluginDefaultCandidate],
    ) -> bool {
        let registered = registered_plugin_default(format_id, plugins);
        let stored = plugin_id.filter(|id| Some(id.as_str()) != registered);
        let changed = self.choices.get(format_id) != stored.as_ref();
        match stored {
            Some(plugin_id) => {
                self.choices.insert(format_id.to_owned(), plugin_id);
            }
            None => {
                self.choices.remove(format_id);
            }
        }
        changed
    }

    /// One projection per described format: the effective plugin, whether
    /// the document stores a choice, and the registered default a reset
    /// restores.
    pub fn project(&self, plugins: &[PluginDefaultCandidate]) -> PluginDefaultsProjection {
        described_formats(plugins)
            .filter_map(|format_id| {
                let default = registered_plugin_default(format_id, plugins)?;
                Some((
                    format_id.to_owned(),
                    SettingProjection {
                        value: self.effective(format_id, plugins)?,
                        modified: self.stored(format_id).is_some(),
                        default: default.to_owned(),
                    },
                ))
            })
            .collect()
    }
}

/// The formats the described plugins open, each once, in identity order.
fn described_formats(plugins: &[PluginDefaultCandidate]) -> impl Iterator<Item = &str> {
    plugins
        .iter()
        .map(|plugin| plugin.format_id.as_str())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
}

/// Whole-plugin defaults as the settings surface sees them, keyed by format.
pub type PluginDefaultsProjection = BTreeMap<String, SettingProjection<String>>;

/// The appearance the shell follows.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum AppearanceMode {
    /// Follows the operating-system appearance.
    #[default]
    System,
    Light,
    Dark,
}

/// The syntax palette the SQL editor and code evidence use. Each theme
/// defines both a light and a dark rendition, so the code colours always
/// resolve against whichever appearance the shell is showing.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum CodeTheme {
    /// The workbench's own palette, adapted from the Code-OSS defaults.
    #[default]
    Workbench,
    Solarized,
    Gruvbox,
    Github,
}

/// The stored Appearance section. An absent field means the default.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppearanceSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<AppearanceMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_theme: Option<CodeTheme>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_high_refresh_rate"
    )]
    pub high_refresh_rate: Option<bool>,
}

fn deserialize_high_refresh_rate<'de, D>(deserializer: D) -> Result<Option<bool>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<bool>::deserialize(deserializer)?.filter(|enabled| *enabled))
}

/// The stored Query Engine section. An absent field means the default.
///
/// Beside the engine's own five settings it stores the switches plugins
/// declare, each under its declared key in the same object
/// (`queryEngine.parquetPushdownFilters`). The document cannot know which
/// plugins a build describes, so a stored switch is kept, and only its shape
/// is checked, whether or not this build describes a plugin that declares it.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryEngineSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_limit_mib: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_spill: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_partitions: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executor_threads: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch_size: Option<u32>,
    /// The stored plugin switches. A key the engine owns, a malformed key or a
    /// value that is not a boolean fails the section.
    #[serde(flatten)]
    pub plugin_settings: BTreeMap<String, bool>,
}

/// The stored Opening & Resources section. An absent field means the default.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenBudgetSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_retained_mib: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_retained_mib: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_sessions: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_deadline_seconds: Option<u64>,
}

/// The stored Evidence section. A window length is a reading preference with a
/// retention consequence, not a capacity limit: no value of it can make a source
/// fail to open, which is why it is not behind the Opening & Resources guard.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EvidenceSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_rows: Option<u32>,
}

/// The stored schema-v3 Worker Job section. Every absent field resolves to the
/// managed catalog default and a stored key therefore always means modified.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerJobsSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_concurrency: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_concurrency: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_memory_mib: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_execution_units: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generate_concurrency: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_read_concurrency: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued_jobs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued_jobs_per_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued_parameters_mib: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_timeout_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer_timeout_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential_wait_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_drain_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_execution_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generate_execution_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_rows: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_batch_summaries: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_cell_characters: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_payload_mib: Option<u64>,
    /// "Metrics budget for one Run" (ADR-0181); absent in a document written
    /// before it existed, which therefore reads as the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_metrics_mib: Option<u64>,
    /// "Staged evidence" (ADR-0181); absent reads as the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged_evidence_mib: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unclaimed_result_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unclaimed_results: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unclaimed_result_mib: Option<u64>,
}

/// One typed Query Engine field assignment. `None` restores the default.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum QueryEngineSetting {
    /// `None` is the Unlimited default rather than a distinct stored value.
    MemoryLimitMib(Option<u64>),
    DiskSpill(Option<bool>),
    TargetPartitions(Option<u32>),
    ExecutorThreads(Option<u32>),
    BatchSize(Option<u32>),
    /// A plugin-declared switch. The Host checks `key` against the described
    /// declarations and passes `None` for their default, which the document
    /// does not know.
    Plugin {
        key: String,
        value: Option<bool>,
    },
}

/// One typed Opening & Resources field assignment. `None` restores the default.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum OpenBudgetSetting {
    SessionRetainedMib(Option<u64>),
    ProcessRetainedMib(Option<u64>),
    ProcessSessions(Option<u32>),
    OpenDeadlineSeconds(Option<u64>),
}

/// One typed Evidence field assignment. `None` restores the default.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum EvidenceSetting {
    WindowRows(Option<u32>),
}

/// One typed `workerJobs` assignment. `None` restores the registered default;
/// for the two optional execution timeouts that default is no timeout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum WorkerJobSetting {
    OpenConcurrency(Option<u64>),
    QueryConcurrency(Option<u64>),
    QueryMemoryMib(Option<u64>),
    QueryExecutionUnits(Option<u64>),
    GenerateConcurrency(Option<u64>),
    LiveReadConcurrency(Option<u64>),
    QueuedJobs(Option<u64>),
    QueuedJobsPerWindow(Option<u64>),
    QueuedParametersMib(Option<u64>),
    ControlTimeoutSeconds(Option<u64>),
    TransferTimeoutSeconds(Option<u64>),
    CredentialWaitSeconds(Option<u64>),
    CancelDrainSeconds(Option<u64>),
    QueryExecutionSeconds(Option<u64>),
    GenerateExecutionSeconds(Option<u64>),
    ResultRows(Option<u64>),
    ResultBatchSummaries(Option<u64>),
    ResultCellCharacters(Option<u64>),
    ResultPayloadMib(Option<u64>),
    RunMetricsMib(Option<u64>),
    StagedEvidenceMib(Option<u64>),
    UnclaimedResultSeconds(Option<u64>),
    UnclaimedResults(Option<u64>),
    UnclaimedResultMib(Option<u64>),
}

/// A preference value that the registered schema does not admit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PreferenceValidationError {
    /// One field fell outside its registered range.
    OutOfRange { field: &'static str },
    /// Two fields disagree in a way the registered schema forbids.
    Incoherent { field: &'static str },
}

/// Every Appearance value in effect, with defaults resolved.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EffectiveAppearance {
    pub mode: AppearanceMode,
    pub code_theme: CodeTheme,
    pub high_refresh_rate: bool,
}

/// Every Query Engine value in effect, with defaults resolved.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EffectiveQueryEngine {
    /// `None` means the execution memory pool stays unbounded.
    pub memory_limit_mib: Option<u64>,
    pub disk_spill: bool,
    /// `0` means the engine chooses the partition count.
    pub target_partitions: u32,
    pub executor_threads: u32,
    pub batch_size: u32,
    /// The stored plugin switches; a switch not stored takes the default its
    /// plugin's Query declaration states.
    pub plugin_settings: BTreeMap<String, bool>,
}

impl Default for EffectiveQueryEngine {
    /// The registered defaults, resolved through the same path a stored
    /// section uses so the two can never disagree.
    fn default() -> Self {
        QueryEngineSection::default().effective()
    }
}

/// Every Opening & Resources value in effect, with defaults resolved.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EffectiveOpenBudget {
    pub session_retained_mib: u64,
    pub process_retained_mib: u64,
    pub process_sessions: u32,
    pub open_deadline_seconds: u64,
}

/// Every Evidence value in effect, with defaults resolved.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EffectiveEvidence {
    pub window_rows: u32,
}

/// One projected setting: the value in effect, whether the document stores it,
/// and the registered default a reset restores.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingProjection<T> {
    pub value: T,
    /// True exactly when the document stores this field.
    pub modified: bool,
    pub default: T,
}

/// Each instance is its own schema (TypeScript has no generated generics):
/// `value` and `default` are `T`, all three fields always present.
impl<T: JsonSchema> JsonSchema for SettingProjection<T> {
    fn schema_name() -> String {
        let pascal: String = T::schema_name()
            .split('_')
            .map(|segment| {
                let mut characters = segment.chars();
                characters
                    .next()
                    .map(|first| first.to_ascii_uppercase().to_string() + characters.as_str())
                    .unwrap_or_default()
            })
            .collect();
        format!("{pascal}Setting")
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Owned(format!(
            "prisena_core::application_preferences::SettingProjection<{}>",
            T::schema_id()
        ))
    }

    fn json_schema(generator: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
        use schemars::schema::{InstanceType, Metadata, SchemaObject};
        let value = generator.subschema_for::<T>();
        let mut schema = SchemaObject {
            instance_type: Some(InstanceType::Object.into()),
            metadata: Some(Box::new(Metadata {
                description: Some(
                    "One projected setting: the value in effect, whether the document stores it, \
                     and the registered default a reset restores."
                        .into(),
                ),
                ..Default::default()
            })),
            ..Default::default()
        };
        let object = schema.object();
        object.properties.insert("value".into(), value.clone());
        object
            .properties
            .insert("modified".into(), generator.subschema_for::<bool>());
        object.properties.insert("default".into(), value);
        object
            .required
            .extend(["value", "modified", "default"].map(String::from));
        object.additional_properties = Some(Box::new(false.into()));
        schema.into()
    }
}

impl<T: Copy + PartialEq> SettingProjection<T> {
    fn new(stored: Option<T>, default: T) -> Self {
        Self {
            value: stored.unwrap_or(default),
            modified: stored.is_some(),
            default,
        }
    }
}

/// The native application's latest status of the saved WebView frame policy.
/// This is a runtime observation, never a stored preference or
/// proof of a particular callback or display refresh rate.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HighRefreshRateApplication {
    #[default]
    Pending,
    Applied,
    Unavailable,
    Failed,
    RestartRequired,
}

/// The Appearance domain as the settings surface sees it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceProjection {
    pub mode: SettingProjection<AppearanceMode>,
    pub code_theme: SettingProjection<CodeTheme>,
    pub high_refresh_rate: SettingProjection<bool>,
    pub high_refresh_rate_application: HighRefreshRateApplication,
    /// Native observation order; zero until the policy runtime provides a reading.
    pub high_refresh_rate_application_sequence: u64,
}

/// The Query Engine domain as the settings surface sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueryEngineProjection {
    pub memory_limit_mib: SettingProjection<Option<u64>>,
    pub disk_spill: SettingProjection<bool>,
    pub target_partitions: SettingProjection<u32>,
    pub executor_threads: SettingProjection<u32>,
    pub batch_size: SettingProjection<u32>,
    /// The stored plugin switches, by key, at most
    /// [`MAX_PLUGIN_QUERY_SETTINGS`]. A switch's default is its plugin's
    /// declaration, which the surface reads from the build.
    pub plugin_settings: BTreeMap<String, bool>,
}

/// The Opening & Resources domain as the settings surface sees it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OpenBudgetProjection {
    pub session_retained_mib: SettingProjection<u64>,
    pub process_retained_mib: SettingProjection<u64>,
    pub process_sessions: SettingProjection<u32>,
    pub open_deadline_seconds: SettingProjection<u64>,
}

/// Every Evidence setting with its effective value, modified flag and default.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceProjection {
    pub window_rows: SettingProjection<u32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkerJobCatalogState {
    Verified,
    Unresolved,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkerJobPolicyState {
    Applied,
    Pending,
    Unresolved,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkerJobPolicyConstraint {
    CatalogUnresolved,
    WorkerUnavailable,
    AcknowledgementPending,
    AcknowledgementTimedOut,
    PolicyRejected,
    WorkerProtocolFailed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkerJobApplicationProjection {
    pub catalog_state: WorkerJobCatalogState,
    pub policy_state: WorkerJobPolicyState,
    #[schemars(default)]
    pub applied_document_revision: Option<u64>,
    #[schemars(default)]
    pub constraint: Option<WorkerJobPolicyConstraint>,
}

impl Default for WorkerJobApplicationProjection {
    fn default() -> Self {
        Self {
            catalog_state: WorkerJobCatalogState::Unresolved,
            policy_state: WorkerJobPolicyState::Unresolved,
            applied_document_revision: None,
            constraint: Some(WorkerJobPolicyConstraint::CatalogUnresolved),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkerQueryResourceProjection {
    pub worker: crate::host::WorkerPresentationBinding,
    #[schemars(default)]
    pub read_document_revision: Option<u64>,
    #[schemars(default)]
    pub status: Option<prisena_format_plugin_contract::QueryResourceStatusV1>,
}

/// Every Worker Job setting plus the exact offline catalog that admitted it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkerJobsProjection {
    pub catalog: WorkerJobSettingsCatalogV1,
    pub application: WorkerJobApplicationProjection,
    #[schemars(length(max = 32))]
    pub query_resources: Vec<WorkerQueryResourceProjection>,
    pub open_concurrency: SettingProjection<u64>,
    pub query_concurrency: SettingProjection<u64>,
    pub query_memory_mib: SettingProjection<Option<u64>>,
    pub query_execution_units: SettingProjection<Option<u64>>,
    pub generate_concurrency: SettingProjection<u64>,
    pub live_read_concurrency: SettingProjection<u64>,
    pub queued_jobs: SettingProjection<u64>,
    pub queued_jobs_per_window: SettingProjection<u64>,
    pub queued_parameters_mib: SettingProjection<u64>,
    pub control_timeout_seconds: SettingProjection<u64>,
    pub transfer_timeout_seconds: SettingProjection<u64>,
    pub credential_wait_seconds: SettingProjection<u64>,
    pub cancel_drain_seconds: SettingProjection<u64>,
    pub query_execution_seconds: SettingProjection<Option<u64>>,
    pub generate_execution_seconds: SettingProjection<Option<u64>>,
    pub result_rows: SettingProjection<u64>,
    pub result_batch_summaries: SettingProjection<u64>,
    pub result_cell_characters: SettingProjection<u64>,
    pub result_payload_mib: SettingProjection<u64>,
    /// The stored metrics budget for one Run; Runs use it unless
    /// `runMetricsMibInEffect` states another.
    pub run_metrics_mib: SettingProjection<u64>,
    /// The metrics budget new Query Jobs freeze when it is not
    /// `runMetricsMib`'s value: the document keeps a budget and a staged pool
    /// that the rule before ADR-0183 admitted (the budget at most the pool)
    /// but that leave the pool less than its 16 MiB of headroom, so Runs use
    /// the pool less that headroom. Null when the stored budget is in effect.
    #[schemars(default)]
    pub run_metrics_mib_in_effect: Option<u64>,
    pub staged_evidence_mib: SettingProjection<u64>,
    pub unclaimed_result_seconds: SettingProjection<u64>,
    pub unclaimed_results: SettingProjection<u64>,
    pub unclaimed_result_mib: SettingProjection<u64>,
}

/// Every application-wide setting together with the Settings Document Revision
/// a later mutation must present. This carries no Connection or secret material.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationSettingsView {
    pub document_revision: u64,
    pub appearance: AppearanceProjection,
    pub query_engine: QueryEngineProjection,
    pub open_budget: OpenBudgetProjection,
    pub evidence: EvidenceProjection,
    pub worker_jobs: WorkerJobsProjection,
    /// One whole-plugin default per format the Worker described, keyed by
    /// format identity; empty when no plugin is described.
    pub plugin_defaults: PluginDefaultsProjection,
}

impl AppearanceSection {
    /// Reports whether every field is absent, so the section itself can be
    /// dropped from the document instead of persisting as an empty object.
    pub const fn is_default(&self) -> bool {
        self.mode.is_none() && self.code_theme.is_none() && self.high_refresh_rate.is_none()
    }

    pub fn effective(&self) -> EffectiveAppearance {
        EffectiveAppearance {
            mode: self.mode.unwrap_or_default(),
            code_theme: self.code_theme.unwrap_or_default(),
            high_refresh_rate: self.high_refresh_rate.unwrap_or_default(),
        }
    }

    pub fn project(&self) -> AppearanceProjection {
        AppearanceProjection {
            mode: SettingProjection::new(self.mode, AppearanceMode::default()),
            code_theme: SettingProjection::new(self.code_theme, CodeTheme::default()),
            high_refresh_rate: SettingProjection::new(self.high_refresh_rate, false),
            high_refresh_rate_application: HighRefreshRateApplication::Pending,
            high_refresh_rate_application_sequence: 0,
        }
    }

    /// Applies one mode assignment, unsetting the field when the value equals
    /// the registered default. Reports whether the section changed.
    pub fn set_mode(&mut self, mode: Option<AppearanceMode>) -> bool {
        let stored = mode.filter(|mode| *mode != AppearanceMode::default());
        let changed = self.mode != stored;
        self.mode = stored;
        changed
    }

    /// Applies one code-theme assignment, unsetting the field when the value
    /// equals the registered default. Reports whether the section changed.
    pub fn set_code_theme(&mut self, theme: Option<CodeTheme>) -> bool {
        let stored = theme.filter(|theme| *theme != CodeTheme::default());
        let changed = self.code_theme != stored;
        self.code_theme = stored;
        changed
    }

    /// `false` and `None` restore WebKit's system policy and remove the field.
    pub fn set_high_refresh_rate(&mut self, value: Option<bool>) -> bool {
        let stored = value.filter(|enabled| *enabled);
        let changed = self.high_refresh_rate != stored;
        self.high_refresh_rate = stored;
        changed
    }
}

impl QueryEngineSection {
    pub fn is_default(&self) -> bool {
        self.memory_limit_mib.is_none()
            && self.disk_spill.is_none()
            && self.target_partitions.is_none()
            && self.executor_threads.is_none()
            && self.batch_size.is_none()
            && self.plugin_settings.is_empty()
    }

    pub fn effective(&self) -> EffectiveQueryEngine {
        EffectiveQueryEngine {
            memory_limit_mib: self.memory_limit_mib.or(DEFAULT_MEMORY_LIMIT_MIB),
            disk_spill: self.disk_spill.unwrap_or(DEFAULT_DISK_SPILL),
            target_partitions: self.target_partitions.unwrap_or(DEFAULT_TARGET_PARTITIONS),
            executor_threads: self.executor_threads.unwrap_or(DEFAULT_EXECUTOR_THREADS),
            batch_size: self.batch_size.unwrap_or(DEFAULT_BATCH_SIZE),
            plugin_settings: self.plugin_settings.clone(),
        }
    }

    pub fn project(&self) -> QueryEngineProjection {
        QueryEngineProjection {
            memory_limit_mib: SettingProjection {
                value: self.memory_limit_mib,
                modified: self.memory_limit_mib.is_some(),
                default: DEFAULT_MEMORY_LIMIT_MIB,
            },
            disk_spill: SettingProjection::new(self.disk_spill, DEFAULT_DISK_SPILL),
            target_partitions: SettingProjection::new(
                self.target_partitions,
                DEFAULT_TARGET_PARTITIONS,
            ),
            executor_threads: SettingProjection::new(
                self.executor_threads,
                DEFAULT_EXECUTOR_THREADS,
            ),
            batch_size: SettingProjection::new(self.batch_size, DEFAULT_BATCH_SIZE),
            plugin_settings: self.plugin_settings.clone(),
        }
    }

    /// Applies one typed field assignment, unsetting fields whose value equals
    /// the registered default. Reports whether the section changed.
    pub fn set(&mut self, setting: QueryEngineSetting) -> bool {
        match setting {
            QueryEngineSetting::MemoryLimitMib(value) => {
                // The Unlimited default is the absent field, so no filter applies.
                let changed = self.memory_limit_mib != value;
                self.memory_limit_mib = value;
                changed
            }
            QueryEngineSetting::DiskSpill(value) => {
                let stored = value.filter(|value| *value != DEFAULT_DISK_SPILL);
                let changed = self.disk_spill != stored;
                self.disk_spill = stored;
                changed
            }
            QueryEngineSetting::TargetPartitions(value) => {
                let stored = value.filter(|value| *value != DEFAULT_TARGET_PARTITIONS);
                let changed = self.target_partitions != stored;
                self.target_partitions = stored;
                changed
            }
            QueryEngineSetting::ExecutorThreads(value) => {
                let stored = value.filter(|value| *value != DEFAULT_EXECUTOR_THREADS);
                let changed = self.executor_threads != stored;
                self.executor_threads = stored;
                changed
            }
            QueryEngineSetting::BatchSize(value) => {
                let stored = value.filter(|value| *value != DEFAULT_BATCH_SIZE);
                let changed = self.batch_size != stored;
                self.batch_size = stored;
                changed
            }
            QueryEngineSetting::Plugin { key, value } => match value {
                Some(value) => self.plugin_settings.insert(key, value) != Some(value),
                None => self.plugin_settings.remove(&key).is_some(),
            },
        }
    }

    /// Rejects any stored field that falls outside its registered range.
    pub fn validate(&self) -> Result<(), PreferenceValidationError> {
        if let Some(memory_limit_mib) = self.memory_limit_mib
            && memory_limit_mib < MIN_MEMORY_LIMIT_MIB
        {
            return Err(PreferenceValidationError::OutOfRange {
                field: "queryEngine.memoryLimitMib",
            });
        }
        if let Some(target_partitions) = self.target_partitions
            && target_partitions > MAX_TARGET_PARTITIONS
        {
            return Err(PreferenceValidationError::OutOfRange {
                field: "queryEngine.targetPartitions",
            });
        }
        if let Some(threads) = self.executor_threads
            && !(1..=MAX_EXECUTOR_THREADS).contains(&threads)
        {
            return Err(PreferenceValidationError::OutOfRange {
                field: "queryEngine.executorThreads",
            });
        }
        if let Some(batch_size) = self.batch_size
            && !(MIN_BATCH_SIZE..=MAX_BATCH_SIZE).contains(&batch_size)
        {
            return Err(PreferenceValidationError::OutOfRange {
                field: "queryEngine.batchSize",
            });
        }
        if self.plugin_settings.len() > MAX_PLUGIN_QUERY_SETTINGS
            || !self
                .plugin_settings
                .keys()
                .all(|key| plugin_setting_key(key))
        {
            return Err(PreferenceValidationError::OutOfRange {
                field: "queryEngine",
            });
        }
        Ok(())
    }
}

/// Whether `key` may name a plugin-declared Query switch: a lower-camel
/// identifier of at most 64 bytes that the engine does not own, as the
/// plugin generator admits it.
pub fn plugin_setting_key(key: &str) -> bool {
    let mut characters = key.chars();
    key.len() <= 64
        && characters
            .next()
            .is_some_and(|first| first.is_ascii_lowercase())
        && characters.all(|character| character.is_ascii_alphanumeric())
        && !ENGINE_QUERY_SETTING_KEYS.contains(&key)
}

impl OpenBudgetSection {
    pub const fn is_default(&self) -> bool {
        self.session_retained_mib.is_none()
            && self.process_retained_mib.is_none()
            && self.process_sessions.is_none()
            && self.open_deadline_seconds.is_none()
    }

    pub fn effective(&self) -> EffectiveOpenBudget {
        EffectiveOpenBudget {
            session_retained_mib: self
                .session_retained_mib
                .unwrap_or(DEFAULT_SESSION_RETAINED_MIB),
            process_retained_mib: self
                .process_retained_mib
                .unwrap_or(DEFAULT_PROCESS_RETAINED_MIB),
            process_sessions: self.process_sessions.unwrap_or(DEFAULT_PROCESS_SESSIONS),
            open_deadline_seconds: self
                .open_deadline_seconds
                .unwrap_or(DEFAULT_OPEN_DEADLINE_SECONDS),
        }
    }

    pub fn project(&self) -> OpenBudgetProjection {
        OpenBudgetProjection {
            session_retained_mib: SettingProjection::new(
                self.session_retained_mib,
                DEFAULT_SESSION_RETAINED_MIB,
            ),
            process_retained_mib: SettingProjection::new(
                self.process_retained_mib,
                DEFAULT_PROCESS_RETAINED_MIB,
            ),
            process_sessions: SettingProjection::new(
                self.process_sessions,
                DEFAULT_PROCESS_SESSIONS,
            ),
            open_deadline_seconds: SettingProjection::new(
                self.open_deadline_seconds,
                DEFAULT_OPEN_DEADLINE_SECONDS,
            ),
        }
    }

    /// Applies one typed field assignment, unsetting fields whose value equals
    /// the registered default. Reports whether the section changed.
    pub fn set(&mut self, setting: OpenBudgetSetting) -> bool {
        match setting {
            OpenBudgetSetting::SessionRetainedMib(value) => {
                let stored = value.filter(|value| *value != DEFAULT_SESSION_RETAINED_MIB);
                let changed = self.session_retained_mib != stored;
                self.session_retained_mib = stored;
                changed
            }
            OpenBudgetSetting::ProcessRetainedMib(value) => {
                let stored = value.filter(|value| *value != DEFAULT_PROCESS_RETAINED_MIB);
                let changed = self.process_retained_mib != stored;
                self.process_retained_mib = stored;
                changed
            }
            OpenBudgetSetting::ProcessSessions(value) => {
                let stored = value.filter(|value| *value != DEFAULT_PROCESS_SESSIONS);
                let changed = self.process_sessions != stored;
                self.process_sessions = stored;
                changed
            }
            OpenBudgetSetting::OpenDeadlineSeconds(value) => {
                let stored = value.filter(|value| *value != DEFAULT_OPEN_DEADLINE_SECONDS);
                let changed = self.open_deadline_seconds != stored;
                self.open_deadline_seconds = stored;
                changed
            }
        }
    }

    /// Rejects out-of-range fields and the one incoherent combination the
    /// registered schema forbids: a process pool smaller than one Session's.
    pub fn validate(&self) -> Result<(), PreferenceValidationError> {
        if let Some(session_retained_mib) = self.session_retained_mib
            && !(MIN_SESSION_RETAINED_MIB..=MAX_SESSION_RETAINED_MIB)
                .contains(&session_retained_mib)
        {
            return Err(PreferenceValidationError::OutOfRange {
                field: "openBudget.sessionRetainedMib",
            });
        }
        if let Some(process_retained_mib) = self.process_retained_mib
            && !(MIN_PROCESS_RETAINED_MIB..=MAX_PROCESS_RETAINED_MIB)
                .contains(&process_retained_mib)
        {
            return Err(PreferenceValidationError::OutOfRange {
                field: "openBudget.processRetainedMib",
            });
        }
        if let Some(process_sessions) = self.process_sessions
            && !(MIN_PROCESS_SESSIONS..=MAX_PROCESS_SESSIONS).contains(&process_sessions)
        {
            return Err(PreferenceValidationError::OutOfRange {
                field: "openBudget.processSessions",
            });
        }
        if let Some(open_deadline_seconds) = self.open_deadline_seconds
            && !(MIN_OPEN_DEADLINE_SECONDS..=MAX_OPEN_DEADLINE_SECONDS)
                .contains(&open_deadline_seconds)
        {
            return Err(PreferenceValidationError::OutOfRange {
                field: "openBudget.openDeadlineSeconds",
            });
        }
        let effective = self.effective();
        if effective.process_retained_mib < effective.session_retained_mib {
            return Err(PreferenceValidationError::Incoherent {
                field: "openBudget.processRetainedMib",
            });
        }
        Ok(())
    }
}

impl EvidenceSection {
    pub const fn is_default(&self) -> bool {
        self.window_rows.is_none()
    }

    pub fn effective(&self) -> EffectiveEvidence {
        EffectiveEvidence {
            window_rows: self.window_rows.unwrap_or(DEFAULT_EVIDENCE_WINDOW_ROWS),
        }
    }

    pub fn project(&self) -> EvidenceProjection {
        EvidenceProjection {
            window_rows: SettingProjection::new(self.window_rows, DEFAULT_EVIDENCE_WINDOW_ROWS),
        }
    }

    /// Applies one typed field assignment, unsetting a field whose value equals
    /// its registered default so a stored key always means "modified".
    pub fn set(&mut self, setting: EvidenceSetting) -> bool {
        match setting {
            EvidenceSetting::WindowRows(value) => {
                let stored = value.filter(|value| *value != DEFAULT_EVIDENCE_WINDOW_ROWS);
                let changed = self.window_rows != stored;
                self.window_rows = stored;
                changed
            }
        }
    }

    pub fn validate(&self) -> Result<(), PreferenceValidationError> {
        if let Some(window_rows) = self.window_rows
            && !(MIN_EVIDENCE_WINDOW_ROWS..=MAX_EVIDENCE_WINDOW_ROWS).contains(&window_rows)
        {
            return Err(PreferenceValidationError::OutOfRange {
                field: "evidence.windowRows",
            });
        }
        Ok(())
    }
}

impl WorkerJobsSection {
    pub const fn is_default(&self) -> bool {
        self.open_concurrency.is_none()
            && self.query_concurrency.is_none()
            && self.query_memory_mib.is_none()
            && self.query_execution_units.is_none()
            && self.generate_concurrency.is_none()
            && self.live_read_concurrency.is_none()
            && self.queued_jobs.is_none()
            && self.queued_jobs_per_window.is_none()
            && self.queued_parameters_mib.is_none()
            && self.control_timeout_seconds.is_none()
            && self.transfer_timeout_seconds.is_none()
            && self.credential_wait_seconds.is_none()
            && self.cancel_drain_seconds.is_none()
            && self.query_execution_seconds.is_none()
            && self.generate_execution_seconds.is_none()
            && self.result_rows.is_none()
            && self.result_batch_summaries.is_none()
            && self.result_cell_characters.is_none()
            && self.result_payload_mib.is_none()
            && self.run_metrics_mib.is_none()
            && self.staged_evidence_mib.is_none()
            && self.unclaimed_result_seconds.is_none()
            && self.unclaimed_results.is_none()
            && self.unclaimed_result_mib.is_none()
    }

    /// The values in effect: the stored ones with every default resolved,
    /// except that a stored metrics budget in conflict with the staged pool
    /// runs as [`Self::run_metrics_mib_in_effect`] states (ADR-0183).
    pub fn effective(&self) -> WorkerJobSettingsV1 {
        let mut settings = self.stored();
        if let Some(run_metrics_mib) = run_metrics_mib_in_effect(&settings) {
            settings.run_metrics_mib = run_metrics_mib;
        }
        settings
    }

    /// The metrics budget for one Run that new Query Jobs freeze when it is
    /// not the stored one. A document saved under the rule before ADR-0183,
    /// which admitted any budget up to the staged pool, may store a budget
    /// that leaves the pool less than
    /// [`STAGED_EVIDENCE_HEADROOM_MIB`](worker_contract::STAGED_EVIDENCE_HEADROOM_MIB)
    /// beside it. The document keeps both values as stored, and Runs use the
    /// pool less that headroom, so the pool the reader chose is never passed
    /// and a Run at the budget in effect still fits it. `None` when the
    /// stored budget is in effect.
    pub fn run_metrics_mib_in_effect(&self) -> Option<u64> {
        run_metrics_mib_in_effect(&self.stored())
    }

    /// The stored values with every absent one at its registered default.
    fn stored(&self) -> WorkerJobSettingsV1 {
        let defaults = WorkerJobSettingsV1::default();
        WorkerJobSettingsV1 {
            open_concurrency: self.open_concurrency.unwrap_or(defaults.open_concurrency),
            query_concurrency: self.query_concurrency.unwrap_or(defaults.query_concurrency),
            generate_concurrency: self
                .generate_concurrency
                .unwrap_or(defaults.generate_concurrency),
            live_read_concurrency: self
                .live_read_concurrency
                .unwrap_or(defaults.live_read_concurrency),
            queued_jobs: self.queued_jobs.unwrap_or(defaults.queued_jobs),
            queued_jobs_per_window: self
                .queued_jobs_per_window
                .unwrap_or(defaults.queued_jobs_per_window),
            queued_parameters_mib: self
                .queued_parameters_mib
                .unwrap_or(defaults.queued_parameters_mib),
            control_timeout_seconds: self
                .control_timeout_seconds
                .unwrap_or(defaults.control_timeout_seconds),
            transfer_timeout_seconds: self
                .transfer_timeout_seconds
                .unwrap_or(defaults.transfer_timeout_seconds),
            credential_wait_seconds: self
                .credential_wait_seconds
                .unwrap_or(defaults.credential_wait_seconds),
            cancel_drain_seconds: self
                .cancel_drain_seconds
                .unwrap_or(defaults.cancel_drain_seconds),
            query_memory_mib: self.query_memory_mib,
            query_execution_units: self.query_execution_units,
            query_execution_seconds: self.query_execution_seconds,
            generate_execution_seconds: self.generate_execution_seconds,
            result_rows: self.result_rows.unwrap_or(defaults.result_rows),
            result_batch_summaries: self
                .result_batch_summaries
                .unwrap_or(defaults.result_batch_summaries),
            result_cell_characters: self
                .result_cell_characters
                .unwrap_or(defaults.result_cell_characters),
            result_payload_mib: self
                .result_payload_mib
                .unwrap_or(defaults.result_payload_mib),
            unclaimed_result_seconds: self
                .unclaimed_result_seconds
                .unwrap_or(defaults.unclaimed_result_seconds),
            unclaimed_results: self.unclaimed_results.unwrap_or(defaults.unclaimed_results),
            unclaimed_result_mib: self
                .unclaimed_result_mib
                .unwrap_or(defaults.unclaimed_result_mib),
            run_metrics_mib: self.run_metrics_mib.unwrap_or(defaults.run_metrics_mib),
            staged_evidence_mib: self
                .staged_evidence_mib
                .unwrap_or(defaults.staged_evidence_mib),
        }
    }

    pub fn project(&self) -> WorkerJobsProjection {
        let defaults = WorkerJobSettingsV1::default();
        WorkerJobsProjection {
            catalog: managed_worker_job_settings_catalog_v1(),
            application: WorkerJobApplicationProjection::default(),
            query_resources: Vec::new(),
            open_concurrency: SettingProjection::new(
                self.open_concurrency,
                defaults.open_concurrency,
            ),
            query_concurrency: SettingProjection::new(
                self.query_concurrency,
                defaults.query_concurrency,
            ),
            generate_concurrency: SettingProjection::new(
                self.generate_concurrency,
                defaults.generate_concurrency,
            ),
            live_read_concurrency: SettingProjection::new(
                self.live_read_concurrency,
                defaults.live_read_concurrency,
            ),
            queued_jobs: SettingProjection::new(self.queued_jobs, defaults.queued_jobs),
            queued_jobs_per_window: SettingProjection::new(
                self.queued_jobs_per_window,
                defaults.queued_jobs_per_window,
            ),
            queued_parameters_mib: SettingProjection::new(
                self.queued_parameters_mib,
                defaults.queued_parameters_mib,
            ),
            control_timeout_seconds: SettingProjection::new(
                self.control_timeout_seconds,
                defaults.control_timeout_seconds,
            ),
            transfer_timeout_seconds: SettingProjection::new(
                self.transfer_timeout_seconds,
                defaults.transfer_timeout_seconds,
            ),
            credential_wait_seconds: SettingProjection::new(
                self.credential_wait_seconds,
                defaults.credential_wait_seconds,
            ),
            cancel_drain_seconds: SettingProjection::new(
                self.cancel_drain_seconds,
                defaults.cancel_drain_seconds,
            ),
            query_memory_mib: SettingProjection {
                value: self.query_memory_mib,
                modified: self.query_memory_mib.is_some(),
                default: None,
            },
            query_execution_units: SettingProjection {
                value: self.query_execution_units,
                modified: self.query_execution_units.is_some(),
                default: None,
            },
            query_execution_seconds: SettingProjection {
                value: self.query_execution_seconds,
                modified: self.query_execution_seconds.is_some(),
                default: None,
            },
            generate_execution_seconds: SettingProjection {
                value: self.generate_execution_seconds,
                modified: self.generate_execution_seconds.is_some(),
                default: None,
            },
            result_rows: SettingProjection::new(self.result_rows, defaults.result_rows),
            result_batch_summaries: SettingProjection::new(
                self.result_batch_summaries,
                defaults.result_batch_summaries,
            ),
            result_cell_characters: SettingProjection::new(
                self.result_cell_characters,
                defaults.result_cell_characters,
            ),
            result_payload_mib: SettingProjection::new(
                self.result_payload_mib,
                defaults.result_payload_mib,
            ),
            run_metrics_mib: SettingProjection::new(self.run_metrics_mib, defaults.run_metrics_mib),
            run_metrics_mib_in_effect: self.run_metrics_mib_in_effect(),
            staged_evidence_mib: SettingProjection::new(
                self.staged_evidence_mib,
                defaults.staged_evidence_mib,
            ),
            unclaimed_result_seconds: SettingProjection::new(
                self.unclaimed_result_seconds,
                defaults.unclaimed_result_seconds,
            ),
            unclaimed_results: SettingProjection::new(
                self.unclaimed_results,
                defaults.unclaimed_results,
            ),
            unclaimed_result_mib: SettingProjection::new(
                self.unclaimed_result_mib,
                defaults.unclaimed_result_mib,
            ),
        }
    }

    pub fn set(&mut self, setting: WorkerJobSetting) -> bool {
        let defaults = WorkerJobSettingsV1::default();
        match setting {
            WorkerJobSetting::OpenConcurrency(value) => assign(
                &mut self.open_concurrency,
                value,
                Some(defaults.open_concurrency),
            ),
            WorkerJobSetting::QueryConcurrency(value) => assign(
                &mut self.query_concurrency,
                value,
                Some(defaults.query_concurrency),
            ),
            WorkerJobSetting::GenerateConcurrency(value) => assign(
                &mut self.generate_concurrency,
                value,
                Some(defaults.generate_concurrency),
            ),
            WorkerJobSetting::LiveReadConcurrency(value) => assign(
                &mut self.live_read_concurrency,
                value,
                Some(defaults.live_read_concurrency),
            ),
            WorkerJobSetting::QueuedJobs(value) => {
                assign(&mut self.queued_jobs, value, Some(defaults.queued_jobs))
            }
            WorkerJobSetting::QueuedJobsPerWindow(value) => assign(
                &mut self.queued_jobs_per_window,
                value,
                Some(defaults.queued_jobs_per_window),
            ),
            WorkerJobSetting::QueuedParametersMib(value) => assign(
                &mut self.queued_parameters_mib,
                value,
                Some(defaults.queued_parameters_mib),
            ),
            WorkerJobSetting::ControlTimeoutSeconds(value) => assign(
                &mut self.control_timeout_seconds,
                value,
                Some(defaults.control_timeout_seconds),
            ),
            WorkerJobSetting::TransferTimeoutSeconds(value) => assign(
                &mut self.transfer_timeout_seconds,
                value,
                Some(defaults.transfer_timeout_seconds),
            ),
            WorkerJobSetting::CredentialWaitSeconds(value) => assign(
                &mut self.credential_wait_seconds,
                value,
                Some(defaults.credential_wait_seconds),
            ),
            WorkerJobSetting::CancelDrainSeconds(value) => assign(
                &mut self.cancel_drain_seconds,
                value,
                Some(defaults.cancel_drain_seconds),
            ),
            WorkerJobSetting::QueryMemoryMib(value) => {
                assign(&mut self.query_memory_mib, value, None)
            }
            WorkerJobSetting::QueryExecutionUnits(value) => {
                assign(&mut self.query_execution_units, value, None)
            }
            WorkerJobSetting::QueryExecutionSeconds(value) => {
                assign(&mut self.query_execution_seconds, value, None)
            }
            WorkerJobSetting::GenerateExecutionSeconds(value) => {
                assign(&mut self.generate_execution_seconds, value, None)
            }
            WorkerJobSetting::ResultRows(value) => {
                assign(&mut self.result_rows, value, Some(defaults.result_rows))
            }
            WorkerJobSetting::ResultBatchSummaries(value) => assign(
                &mut self.result_batch_summaries,
                value,
                Some(defaults.result_batch_summaries),
            ),
            WorkerJobSetting::ResultCellCharacters(value) => assign(
                &mut self.result_cell_characters,
                value,
                Some(defaults.result_cell_characters),
            ),
            WorkerJobSetting::ResultPayloadMib(value) => assign(
                &mut self.result_payload_mib,
                value,
                Some(defaults.result_payload_mib),
            ),
            WorkerJobSetting::RunMetricsMib(value) => assign(
                &mut self.run_metrics_mib,
                value,
                Some(defaults.run_metrics_mib),
            ),
            WorkerJobSetting::StagedEvidenceMib(value) => assign(
                &mut self.staged_evidence_mib,
                value,
                Some(defaults.staged_evidence_mib),
            ),
            WorkerJobSetting::UnclaimedResultSeconds(value) => assign(
                &mut self.unclaimed_result_seconds,
                value,
                Some(defaults.unclaimed_result_seconds),
            ),
            WorkerJobSetting::UnclaimedResults(value) => assign(
                &mut self.unclaimed_results,
                value,
                Some(defaults.unclaimed_results),
            ),
            WorkerJobSetting::UnclaimedResultMib(value) => assign(
                &mut self.unclaimed_result_mib,
                value,
                Some(defaults.unclaimed_result_mib),
            ),
        }
    }

    /// Admits a stored section: every value in its range and every catalog
    /// constraint met by the values in effect. A metrics budget and staged
    /// pool that the rule before ADR-0183 admitted therefore still read, and
    /// run as [`Self::effective`] states; a budget past the pool is refused
    /// under either rule. New input meets the current rule
    /// ([`Self::validate_assignment`]).
    pub fn validate(&self) -> Result<(), PreferenceValidationError> {
        validate_worker_job_settings_v1(&self.effective()).map_err(|error| {
            let field = worker_job_field(&error.field);
            match error.code {
                WorkerJobSettingsErrorCodeV1::Incoherent => {
                    PreferenceValidationError::Incoherent { field }
                }
                _ => PreferenceValidationError::OutOfRange { field },
            }
        })
    }

    /// [`Self::validate`] for the section a mutation assigned `setting` in.
    /// Assigning the metrics budget or the staged pool is new input, which
    /// meets the current rule: it may not leave the two in conflict
    /// (ADR-0183), and is refused rather than lowered. Any other assignment
    /// keeps a stored conflict as it is.
    pub fn validate_assignment(
        &self,
        setting: WorkerJobSetting,
    ) -> Result<(), PreferenceValidationError> {
        self.validate()?;
        if matches!(
            setting,
            WorkerJobSetting::RunMetricsMib(_) | WorkerJobSetting::StagedEvidenceMib(_)
        ) && self.run_metrics_mib_in_effect().is_some()
        {
            return Err(PreferenceValidationError::Incoherent {
                field: "workerJobs.stagedEvidenceMib",
            });
        }
        Ok(())
    }
}

/// The budget a stored metrics budget and staged pool run with when the
/// rule before ADR-0183 admitted them (each in its range, the budget at most
/// the pool) and the current one refuses them: the pool less its headroom.
fn run_metrics_mib_in_effect(settings: &WorkerJobSettingsV1) -> Option<u64> {
    let (budget, pool) = (settings.run_metrics_mib, settings.staged_evidence_mib);
    let headroom = worker_contract::STAGED_EVIDENCE_HEADROOM_MIB;
    let admitted_before = (worker_contract::MIN_RUN_METRICS_MIB
        ..=worker_contract::MAX_RUN_METRICS_MIB)
        .contains(&budget)
        && (worker_contract::MIN_STAGED_EVIDENCE_MIB..=worker_contract::MAX_STAGED_EVIDENCE_MIB)
            .contains(&pool)
        && budget <= pool;
    (admitted_before && budget + headroom > pool).then(|| pool - headroom)
}

fn assign(field: &mut Option<u64>, value: Option<u64>, default: Option<u64>) -> bool {
    let stored = value.filter(|value| Some(*value) != default);
    let changed = *field != stored;
    *field = stored;
    changed
}

fn worker_job_field(field: &str) -> &'static str {
    match field {
        "openConcurrency" => "workerJobs.openConcurrency",
        "queryConcurrency" => "workerJobs.queryConcurrency",
        "queryMemoryMib" => "workerJobs.queryMemoryMib",
        "queryExecutionUnits" => "workerJobs.queryExecutionUnits",
        "generateConcurrency" => "workerJobs.generateConcurrency",
        "liveReadConcurrency" => "workerJobs.liveReadConcurrency",
        "queuedJobs" => "workerJobs.queuedJobs",
        "queuedJobsPerWindow" => "workerJobs.queuedJobsPerWindow",
        "queuedParametersMib" => "workerJobs.queuedParametersMib",
        "controlTimeoutSeconds" => "workerJobs.controlTimeoutSeconds",
        "transferTimeoutSeconds" => "workerJobs.transferTimeoutSeconds",
        "credentialWaitSeconds" => "workerJobs.credentialWaitSeconds",
        "cancelDrainSeconds" => "workerJobs.cancelDrainSeconds",
        "queryExecutionSeconds" => "workerJobs.queryExecutionSeconds",
        "generateExecutionSeconds" => "workerJobs.generateExecutionSeconds",
        "resultRows" => "workerJobs.resultRows",
        "resultBatchSummaries" => "workerJobs.resultBatchSummaries",
        "resultCellCharacters" => "workerJobs.resultCellCharacters",
        "resultPayloadMib" => "workerJobs.resultPayloadMib",
        "runMetricsMib" => "workerJobs.runMetricsMib",
        "stagedEvidenceMib" => "workerJobs.stagedEvidenceMib",
        "unclaimedResultSeconds" => "workerJobs.unclaimedResultSeconds",
        "unclaimedResults" => "workerJobs.unclaimedResults",
        "unclaimedResultMib" => "workerJobs.unclaimedResultMib",
        _ => "workerJobs",
    }
}

impl fmt::Display for PreferenceValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfRange { field } => {
                write!(formatter, "Setting `{field}` is outside its allowed range")
            }
            Self::Incoherent { field } => write!(
                formatter,
                "Setting `{field}` conflicts with another current setting"
            ),
        }
    }
}

impl std::error::Error for PreferenceValidationError {}

/// One typed application-preference intent the settings surface may submit.
/// There is deliberately no generic key-value passthrough.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PreferenceMutation {
    SetAppearanceMode {
        mode: Option<AppearanceMode>,
    },
    SetCodeTheme {
        theme: Option<CodeTheme>,
    },
    SetHighRefreshRate {
        value: Option<bool>,
    },
    SetQueryEngineSetting {
        setting: QueryEngineSetting,
    },
    SetOpenBudgetSetting {
        setting: OpenBudgetSetting,
    },
    SetEvidenceSetting {
        setting: EvidenceSetting,
    },
    SetWorkerJobSetting {
        setting: WorkerJobSetting,
    },
    SetPluginDefault {
        format_id: String,
        plugin_id: Option<String>,
    },
    ResetSettingsDomain {
        domain: SettingsDomain,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_refresh_rate_defaults_and_resets_without_storing_runtime_status() {
        let old = r#"{"mode":"dark","codeTheme":"github"}"#;
        let mut section: AppearanceSection = serde_json::from_str(old).unwrap();
        assert!(!section.effective().high_refresh_rate);
        assert!(!section.project().high_refresh_rate.modified);
        assert!(!section.project().high_refresh_rate.default);
        assert_eq!(
            section.project().high_refresh_rate_application,
            HighRefreshRateApplication::Pending
        );
        assert_eq!(section.project().high_refresh_rate_application_sequence, 0);
        assert_eq!(serde_json::to_string(&section).unwrap(), old);

        for reset in [Some(false), None] {
            assert!(section.set_high_refresh_rate(Some(true)));
            assert!(!section.set_high_refresh_rate(Some(true)));
            assert!(section.effective().high_refresh_rate);
            assert!(section.project().high_refresh_rate.modified);
            let stored = serde_json::to_value(&section).unwrap();
            assert_eq!(stored["highRefreshRate"], true);
            assert!(stored.get("highRefreshRateApplication").is_none());
            assert!(section.set_high_refresh_rate(reset));
            assert!(!section.set_high_refresh_rate(reset));
            assert_eq!(serde_json::to_string(&section).unwrap(), old);
        }

        for value in [serde_json::json!(false), serde_json::Value::Null] {
            let section: AppearanceSection =
                serde_json::from_value(serde_json::json!({"highRefreshRate": value})).unwrap();
            assert!(section.is_default());
            assert!(!section.project().high_refresh_rate.modified);
            assert_eq!(
                serde_json::to_value(&section).unwrap(),
                serde_json::json!({})
            );
        }
        for (status, expected) in [
            (HighRefreshRateApplication::Pending, "pending"),
            (HighRefreshRateApplication::Applied, "applied"),
            (HighRefreshRateApplication::Unavailable, "unavailable"),
            (HighRefreshRateApplication::Failed, "failed"),
            (
                HighRefreshRateApplication::RestartRequired,
                "restartRequired",
            ),
        ] {
            let wire = serde_json::to_value(status).unwrap();
            assert_eq!(wire, expected);
            let schema = schemars::schema_for!(HighRefreshRateApplication);
            assert!(schema.schema.enum_values.as_ref().unwrap().contains(&wire));
        }
    }

    #[test]
    fn high_refresh_rate_rejects_non_boolean_values_and_runtime_fields_in_storage() {
        for value in [
            serde_json::json!("true"),
            serde_json::json!(1),
            serde_json::json!([]),
            serde_json::json!({}),
        ] {
            assert!(
                serde_json::from_value::<AppearanceSection>(serde_json::json!({
                    "highRefreshRate": value
                }))
                .is_err()
            );
        }
        assert!(
            serde_json::from_str::<AppearanceSection>(
                r#"{"highRefreshRate":true,"highRefreshRateApplication":"restartRequired"}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<AppearanceSection>(
                r#"{"highRefreshRate":true,"highRefreshRateApplicationSequence":1}"#
            )
            .is_err()
        );
    }

    fn candidate(plugin_id: &str, format_id: &str, open_order: u16) -> PluginDefaultCandidate {
        PluginDefaultCandidate {
            plugin_id: plugin_id.into(),
            format_id: format_id.into(),
            open_order,
        }
    }

    /// Two plugins of one format and one of another, as a Worker may describe.
    fn described() -> Vec<PluginDefaultCandidate> {
        vec![
            candidate("tabular-second", "tabular", 30),
            candidate("tabular", "tabular", 10),
            candidate("sheet", "sheet", 20),
        ]
    }

    #[test]
    fn executor_threads_migrate_validate_and_restore_the_default() {
        let old: QueryEngineSection = serde_json::from_str(r#"{"batchSize":1024}"#).unwrap();
        assert_eq!(old.effective().executor_threads, 1);
        assert!(!old.project().executor_threads.modified);
        assert!(!plugin_setting_key("executorThreads"));
        for k in [0, 17] {
            let mut section = old.clone();
            section.set(QueryEngineSetting::ExecutorThreads(Some(k)));
            assert!(section.validate().is_err());
        }
        for k in [2, 4, 16] {
            let mut section = old.clone();
            section.set(QueryEngineSetting::ExecutorThreads(Some(k)));
            section.validate().unwrap();
            let encoded = serde_json::to_string(&section).unwrap();
            let restored: QueryEngineSection = serde_json::from_str(&encoded).unwrap();
            assert_eq!(restored.effective().executor_threads, k);
            assert!(restored.project().executor_threads.modified);
            section.set(QueryEngineSetting::ExecutorThreads(Some(1)));
            assert_eq!(section.executor_threads, None);
        }
    }

    #[test]
    fn a_format_defaults_to_its_lowest_open_order_described_plugin() {
        let plugins = described();
        assert_eq!(
            registered_plugin_default("tabular", &plugins),
            Some("tabular")
        );
        assert_eq!(registered_plugin_default("sheet", &plugins), Some("sheet"));
        assert_eq!(registered_plugin_default("absent", &plugins), None);
        // Identity breaks a tie, so the choice never depends on description order.
        let tied = [candidate("b", "tabular", 1), candidate("a", "tabular", 1)];
        assert_eq!(registered_plugin_default("tabular", &tied), Some("a"));

        let section = PluginDefaultsSection::default();
        assert_eq!(
            section.effective("tabular", &plugins).as_deref(),
            Some("tabular")
        );
        assert_eq!(section.effective("absent", &plugins), None);
        assert_eq!(
            section.effective_by_format(&plugins),
            BTreeMap::from([
                ("sheet".to_owned(), "sheet".to_owned()),
                ("tabular".to_owned(), "tabular".to_owned()),
            ])
        );
    }

    #[test]
    fn a_stored_choice_applies_only_while_it_names_a_described_plugin_of_its_format() {
        let plugins = described();
        let mut section = PluginDefaultsSection::default();
        assert!(section.set("tabular", Some("tabular-second".into()), &plugins));
        assert_eq!(section.stored("tabular"), Some("tabular-second"));
        assert_eq!(
            section.effective("tabular", &plugins).as_deref(),
            Some("tabular-second")
        );
        let projection = section.project(&plugins);
        assert_eq!(
            projection.keys().collect::<Vec<_>>(),
            ["sheet", "tabular"],
            "one projection per described format"
        );
        assert_eq!(
            projection["tabular"],
            SettingProjection {
                value: "tabular-second".to_owned(),
                modified: true,
                default: "tabular".to_owned(),
            }
        );
        assert!(!projection["sheet"].modified);

        // A build that no longer describes the chosen plugin falls back to the
        // registered default and keeps the stored choice for a later build.
        let without = [candidate("tabular", "tabular", 10)];
        assert_eq!(
            section.effective("tabular", &without).as_deref(),
            Some("tabular")
        );
        assert!(section.project(&without)["tabular"].modified);
        // A plugin of another format is never a format's default.
        let mut crossed = PluginDefaultsSection::default();
        crossed.set("tabular", Some("sheet".into()), &plugins);
        assert_eq!(
            crossed.effective("tabular", &plugins).as_deref(),
            Some("tabular")
        );
    }

    #[test]
    fn choosing_the_registered_default_or_none_removes_the_stored_choice() {
        let plugins = described();
        let mut section = PluginDefaultsSection::default();
        assert!(!section.set("tabular", Some("tabular".into()), &plugins));
        assert!(section.is_default());
        assert!(section.set("tabular", Some("tabular-second".into()), &plugins));
        assert!(!section.set("tabular", Some("tabular-second".into()), &plugins));
        assert!(section.set("tabular", Some("tabular".into()), &plugins));
        assert!(section.is_default());
        section.set("sheet", Some("sheet-two".into()), &plugins);
        assert!(section.set("sheet", None, &plugins));
        assert!(section.is_default());
        // Without described plugins no choice equals a registered default.
        assert!(section.set("tabular", Some("tabular".into()), &[]));
        assert_eq!(section.stored("tabular"), Some("tabular"));
    }

    #[test]
    fn stored_choices_are_identities_within_the_plugin_bound() {
        let mut section = PluginDefaultsSection::default();
        section.set("tabular", Some("tabular-second".into()), &[]);
        assert_eq!(section.validate(), Ok(()));
        for (format_id, plugin_id) in [("Tabular!", "tabular"), ("tabular", "Tabular"), ("", "x")] {
            let mut invalid = PluginDefaultsSection::default();
            invalid.set(format_id, Some(plugin_id.into()), &[]);
            assert_eq!(
                invalid.validate(),
                Err(PreferenceValidationError::OutOfRange {
                    field: "pluginDefaults"
                }),
                "{format_id} → {plugin_id}"
            );
        }
        let mut crowded = PluginDefaultsSection::default();
        for index in 0..=MAX_PLUGIN_DEFAULTS {
            crowded.set(&format!("format{index}"), Some("plugin".into()), &[]);
        }
        assert!(crowded.validate().is_err());
        // The document stores the choices as one object keyed by format.
        assert_eq!(
            serde_json::to_value(&section).unwrap(),
            serde_json::json!({ "tabular": "tabular-second" })
        );
    }

    #[test]
    fn writing_a_default_value_unsets_the_field() {
        let mut section = QueryEngineSection::default();
        assert!(section.set(QueryEngineSetting::BatchSize(Some(4_096))));
        assert_eq!(section.batch_size, Some(4_096));

        assert!(section.set(QueryEngineSetting::BatchSize(Some(DEFAULT_BATCH_SIZE))));
        assert_eq!(section.batch_size, None);
        assert!(section.is_default());
    }

    #[test]
    fn unsetting_an_absent_field_reports_no_change() {
        let mut section = QueryEngineSection::default();
        assert!(!section.set(QueryEngineSetting::DiskSpill(None)));
        assert!(!section.set(QueryEngineSetting::DiskSpill(Some(DEFAULT_DISK_SPILL))));
        assert!(section.is_default());
    }

    #[test]
    fn an_unlimited_memory_limit_is_the_absent_field() {
        let mut section = QueryEngineSection::default();
        assert!(section.set(QueryEngineSetting::MemoryLimitMib(Some(2_048))));
        assert_eq!(section.effective().memory_limit_mib, Some(2_048));

        assert!(section.set(QueryEngineSetting::MemoryLimitMib(None)));
        assert_eq!(section.memory_limit_mib, None);
        assert_eq!(section.effective().memory_limit_mib, None);
    }

    #[test]
    fn an_absent_section_resolves_to_registered_defaults() {
        let effective = QueryEngineSection::default().effective();
        assert_eq!(effective.memory_limit_mib, None);
        assert!(effective.disk_spill);
        assert_eq!(effective.target_partitions, DEFAULT_TARGET_PARTITIONS);
        assert_eq!(effective.batch_size, DEFAULT_BATCH_SIZE);
        assert!(effective.plugin_settings.is_empty());

        let budget = OpenBudgetSection::default().effective();
        assert_eq!(budget.session_retained_mib, DEFAULT_SESSION_RETAINED_MIB);
        assert_eq!(budget.process_retained_mib, DEFAULT_PROCESS_RETAINED_MIB);
        assert_eq!(budget.process_sessions, DEFAULT_PROCESS_SESSIONS);
        assert_eq!(budget.open_deadline_seconds, DEFAULT_OPEN_DEADLINE_SECONDS);

        assert_eq!(
            AppearanceSection::default().effective().mode,
            AppearanceMode::System
        );
    }

    #[test]
    fn out_of_range_values_are_rejected_rather_than_clamped() {
        let mut section = QueryEngineSection::default();
        section.set(QueryEngineSetting::MemoryLimitMib(Some(64)));
        assert_eq!(
            section.validate(),
            Err(PreferenceValidationError::OutOfRange {
                field: "queryEngine.memoryLimitMib"
            })
        );
        assert_eq!(
            section.memory_limit_mib,
            Some(64),
            "validation must not rewrite the rejected value"
        );

        let mut section = QueryEngineSection::default();
        section.set(QueryEngineSetting::BatchSize(Some(128)));
        assert!(section.validate().is_err());
        let mut section = QueryEngineSection::default();
        section.set(QueryEngineSetting::TargetPartitions(Some(4_096)));
        assert!(section.validate().is_err());
    }

    #[test]
    fn a_process_pool_smaller_than_one_session_is_incoherent() {
        let mut section = OpenBudgetSection::default();
        section.set(OpenBudgetSetting::SessionRetainedMib(Some(512)));
        section.set(OpenBudgetSetting::ProcessRetainedMib(Some(256)));
        assert_eq!(
            section.validate(),
            Err(PreferenceValidationError::Incoherent {
                field: "openBudget.processRetainedMib"
            })
        );
    }

    #[test]
    fn shipped_defaults_are_coherent_and_in_range() {
        assert!(QueryEngineSection::default().validate().is_ok());
        assert!(OpenBudgetSection::default().validate().is_ok());
        assert!(WorkerJobsSection::default().validate().is_ok());
    }

    #[test]
    fn old_worker_job_documents_keep_unlimited_resource_defaults_without_a_migration_write() {
        let old = r#"{"queryConcurrency":2,"resultRows":250}"#;
        let section: WorkerJobsSection = serde_json::from_str(old).unwrap();
        assert!(section.query_memory_mib.is_none());
        assert!(section.query_execution_units.is_none());
        assert_eq!(section.effective().query_memory_mib, None);
        assert_eq!(section.effective().query_execution_units, None);
        assert_eq!(serde_json::to_string(&section).unwrap(), old);
        // The two Run evidence budgets (ADR-0181) default when absent, so an
        // older document reads without a migration write.
        assert!(section.run_metrics_mib.is_none());
        assert!(section.staged_evidence_mib.is_none());
        assert_eq!(
            section.effective().run_metrics_mib,
            prisena_format_plugin_contract::DEFAULT_RUN_METRICS_MIB
        );
        assert_eq!(
            section.effective().staged_evidence_mib,
            prisena_format_plugin_contract::DEFAULT_STAGED_EVIDENCE_MIB
        );
        for json in [
            r#"{"queryMemoryMib":255}"#,
            r#"{"queryExecutionUnits":257}"#,
        ] {
            let section: WorkerJobsSection = serde_json::from_str(json).unwrap();
            assert!(section.validate().is_err());
        }
        for (json, field) in [
            (r#"{"runMetricsMib":15}"#, "workerJobs.runMetricsMib"),
            (r#"{"runMetricsMib":513}"#, "workerJobs.runMetricsMib"),
            (
                r#"{"stagedEvidenceMib":63}"#,
                "workerJobs.stagedEvidenceMib",
            ),
            (
                r#"{"stagedEvidenceMib":2049}"#,
                "workerJobs.stagedEvidenceMib",
            ),
        ] {
            let section: WorkerJobsSection = serde_json::from_str(json).unwrap();
            assert_eq!(
                section.validate(),
                Err(PreferenceValidationError::OutOfRange { field })
            );
        }
    }

    #[test]
    fn worker_job_defaults_unset_and_cross_field_conflicts_are_rejected() {
        let mut section = WorkerJobsSection::default();
        assert!(section.set(WorkerJobSetting::OpenConcurrency(Some(4))));
        assert_eq!(section.effective().open_concurrency, 4);
        assert!(section.set(WorkerJobSetting::OpenConcurrency(Some(2))));
        assert!(section.open_concurrency.is_none());
        assert!(section.set(WorkerJobSetting::QueryExecutionSeconds(Some(30))));
        assert_eq!(section.effective().query_execution_seconds, Some(30));
        assert!(section.set(WorkerJobSetting::QueryExecutionSeconds(None)));
        assert!(section.query_execution_seconds.is_none());

        section.set(WorkerJobSetting::QueuedJobs(Some(10)));
        section.set(WorkerJobSetting::QueuedJobsPerWindow(Some(11)));
        assert_eq!(
            section.validate(),
            Err(PreferenceValidationError::Incoherent {
                field: "workerJobs.queuedJobsPerWindow"
            })
        );

        // The per-Run metrics budget leaves the staged pool its 16 MiB of
        // headroom (ADR-0183); an assignment that does not is refused, never
        // lowered.
        let mut section = WorkerJobsSection::default();
        let budget = WorkerJobSetting::RunMetricsMib(Some(512));
        assert!(section.set(budget));
        assert_eq!(
            section.validate_assignment(budget),
            Err(PreferenceValidationError::Incoherent {
                field: "workerJobs.stagedEvidenceMib"
            })
        );
        for staged_evidence_mib in [512, 527] {
            let pool = WorkerJobSetting::StagedEvidenceMib(Some(staged_evidence_mib));
            assert!(section.set(pool));
            assert_eq!(
                section.validate_assignment(pool),
                Err(PreferenceValidationError::Incoherent {
                    field: "workerJobs.stagedEvidenceMib"
                }),
                "{staged_evidence_mib} MiB"
            );
        }
        let pool = WorkerJobSetting::StagedEvidenceMib(Some(528));
        assert!(section.set(pool));
        assert_eq!(section.validate_assignment(pool), Ok(()));
        assert_eq!(section.validate_assignment(budget), Ok(()));
        assert_eq!(section.run_metrics_mib_in_effect(), None);
        assert_eq!(section.effective().run_metrics_mib, 512);
        assert_eq!(section.effective().staged_evidence_mib, 528);
        let projection = section.project();
        assert_eq!(projection.run_metrics_mib.value, 512);
        assert!(projection.staged_evidence_mib.modified);
        assert_eq!(projection.run_metrics_mib_in_effect, None);
        assert!(
            WorkerJobsSection::default()
                .project()
                .run_metrics_mib_in_effect
                .is_none()
        );
    }

    /// ADR-0183: a document saved while the metrics budget only had to fit
    /// the staged pool still reads, keeps both values as stored and runs with
    /// the budget the pool leaves room for; assigning either value meets the
    /// current rule, and a budget past the pool is refused under either rule.
    #[test]
    fn a_stored_pair_the_earlier_rule_admitted_reads_and_runs_within_its_pool() {
        for (stored, budget, pool, in_effect) in [
            (r#"{"stagedEvidenceMib":64}"#, 64, 64, 48),
            (r#"{"stagedEvidenceMib":79}"#, 64, 79, 63),
            (r#"{"runMetricsMib":256}"#, 256, 256, 240),
            (r#"{"runMetricsMib":80,"stagedEvidenceMib":80}"#, 80, 80, 64),
            (
                r#"{"runMetricsMib":512,"stagedEvidenceMib":512}"#,
                512,
                512,
                496,
            ),
        ] {
            let section: WorkerJobsSection = serde_json::from_str(stored).unwrap();
            assert_eq!(section.validate(), Ok(()), "{stored}");
            assert_eq!(section.run_metrics_mib_in_effect(), Some(in_effect));
            // What the Host hands every Worker meets the current catalog.
            let effective = section.effective();
            validate_worker_job_settings_v1(&effective).unwrap();
            assert_eq!(
                (effective.run_metrics_mib, effective.staged_evidence_mib),
                (in_effect, pool)
            );
            let projection = section.project();
            assert_eq!(projection.run_metrics_mib.value, budget);
            assert_eq!(projection.staged_evidence_mib.value, pool);
            assert_eq!(projection.run_metrics_mib_in_effect, Some(in_effect));
            // Nothing is rewritten on read.
            assert_eq!(serde_json::to_string(&section).unwrap(), stored);
            // Another assignment keeps the stored pair as it is.
            let mut other = section.clone();
            let rows = WorkerJobSetting::ResultRows(Some(600));
            assert!(other.set(rows));
            assert_eq!(other.validate_assignment(rows), Ok(()));
            assert_eq!(other.run_metrics_mib, section.run_metrics_mib);
            assert_eq!(other.staged_evidence_mib, section.staged_evidence_mib);
            assert_eq!(other.run_metrics_mib_in_effect(), Some(in_effect));
        }

        let stored: WorkerJobsSection =
            serde_json::from_str(r#"{"stagedEvidenceMib":64}"#).unwrap();
        let refused = [
            WorkerJobSetting::StagedEvidenceMib(Some(64)),
            WorkerJobSetting::StagedEvidenceMib(Some(79)),
            WorkerJobSetting::RunMetricsMib(Some(49)),
            WorkerJobSetting::RunMetricsMib(Some(64)),
            // Restoring the budget's default leaves the conflict too.
            WorkerJobSetting::RunMetricsMib(None),
        ];
        for setting in refused {
            let mut section = stored.clone();
            section.set(setting);
            assert_eq!(
                section.validate_assignment(setting),
                Err(PreferenceValidationError::Incoherent {
                    field: "workerJobs.stagedEvidenceMib"
                }),
                "{setting:?}"
            );
        }
        for (setting, budget, pool) in [
            (WorkerJobSetting::StagedEvidenceMib(Some(80)), 64, 80),
            (WorkerJobSetting::RunMetricsMib(Some(48)), 48, 64),
            (WorkerJobSetting::StagedEvidenceMib(None), 64, 256),
        ] {
            let mut section = stored.clone();
            section.set(setting);
            assert_eq!(section.validate_assignment(setting), Ok(()), "{setting:?}");
            assert_eq!(section.run_metrics_mib_in_effect(), None);
            let effective = section.effective();
            assert_eq!(
                (effective.run_metrics_mib, effective.staged_evidence_mib),
                (budget, pool)
            );
        }

        // Every pair the earlier rule admitted and the current one refuses
        // runs within its pool; a pair outside either range, or a budget past
        // the pool, is refused as before.
        let headroom = prisena_format_plugin_contract::STAGED_EVIDENCE_HEADROOM_MIB;
        for budget in prisena_format_plugin_contract::MIN_RUN_METRICS_MIB
            ..=prisena_format_plugin_contract::MAX_RUN_METRICS_MIB
        {
            let pools = budget.max(prisena_format_plugin_contract::MIN_STAGED_EVIDENCE_MIB)
                ..budget + headroom;
            for pool in pools {
                let section = WorkerJobsSection {
                    run_metrics_mib: Some(budget),
                    staged_evidence_mib: Some(pool),
                    ..WorkerJobsSection::default()
                };
                assert_eq!(section.validate(), Ok(()), "{budget}/{pool} MiB");
                let effective = section.effective();
                validate_worker_job_settings_v1(&effective).unwrap();
                assert_eq!(effective.run_metrics_mib + headroom, pool);
                assert!(effective.run_metrics_mib < budget);
            }
        }
        for (stored, error) in [
            (
                r#"{"runMetricsMib":128,"stagedEvidenceMib":64}"#,
                PreferenceValidationError::Incoherent {
                    field: "workerJobs.stagedEvidenceMib",
                },
            ),
            (
                r#"{"runMetricsMib":513,"stagedEvidenceMib":520}"#,
                PreferenceValidationError::OutOfRange {
                    field: "workerJobs.runMetricsMib",
                },
            ),
            (
                r#"{"runMetricsMib":16,"stagedEvidenceMib":20}"#,
                PreferenceValidationError::OutOfRange {
                    field: "workerJobs.stagedEvidenceMib",
                },
            ),
        ] {
            let section: WorkerJobsSection = serde_json::from_str(stored).unwrap();
            assert_eq!(section.validate(), Err(error), "{stored}");
            assert_eq!(section.run_metrics_mib_in_effect(), None, "{stored}");
        }
    }

    #[test]
    fn every_worker_job_setting_writes_and_then_unsets_its_registered_default() {
        macro_rules! required {
            ($variant:ident, $modified:expr, $default:expr) => {
                (
                    WorkerJobSetting::$variant(Some($modified)),
                    WorkerJobSetting::$variant(Some($default)),
                )
            };
        }
        macro_rules! optional {
            ($variant:ident, $modified:expr) => {
                (
                    WorkerJobSetting::$variant(Some($modified)),
                    WorkerJobSetting::$variant(None),
                )
            };
        }
        let cases = [
            required!(OpenConcurrency, 3, 2),
            required!(QueryConcurrency, 2, 1),
            optional!(QueryMemoryMib, 512),
            optional!(QueryExecutionUnits, 4),
            required!(GenerateConcurrency, 2, 1),
            required!(LiveReadConcurrency, 3, 2),
            required!(QueuedJobs, 80, 64),
            required!(QueuedJobsPerWindow, 40, 32),
            required!(QueuedParametersMib, 80, 64),
            required!(ControlTimeoutSeconds, 6, 5),
            required!(TransferTimeoutSeconds, 31, 30),
            required!(CredentialWaitSeconds, 16, 15),
            required!(CancelDrainSeconds, 31, 30),
            optional!(QueryExecutionSeconds, 60),
            optional!(GenerateExecutionSeconds, 60),
            required!(ResultRows, 600, 500),
            required!(ResultBatchSummaries, 65, 64),
            required!(ResultCellCharacters, 5_000, 4_096),
            required!(ResultPayloadMib, 9, 8),
            required!(RunMetricsMib, 128, 64),
            required!(StagedEvidenceMib, 512, 256),
            required!(UnclaimedResultSeconds, 601, 600),
            required!(UnclaimedResults, 65, 64),
            required!(UnclaimedResultMib, 80, 64),
        ];
        for (modified, registered_default) in cases {
            let mut section = WorkerJobsSection::default();
            assert!(section.set(modified));
            assert!(section.validate().is_ok());
            assert!(!section.is_default());
            assert!(section.set(registered_default));
            assert!(section.is_default());
        }
    }

    #[test]
    fn absent_fields_are_omitted_from_the_serialized_section() {
        let mut section = QueryEngineSection::default();
        section.set(QueryEngineSetting::TargetPartitions(Some(4)));
        let json = serde_json::to_string(&section).expect("section serializes");
        assert_eq!(json, r#"{"targetPartitions":4}"#);
        let mut worker = WorkerJobsSection::default();
        worker.set(WorkerJobSetting::OpenConcurrency(Some(4)));
        assert_eq!(
            serde_json::to_string(&worker).unwrap(),
            r#"{"openConcurrency":4}"#
        );
    }

    /// A Query Engine field the engine does not own is a plugin switch, so
    /// only a boolean is admitted; other sections stay closed.
    #[test]
    fn an_unknown_section_field_is_rejected() {
        let parsed = serde_json::from_str::<QueryEngineSection>(r#"{"unknownField":1}"#);
        assert!(parsed.is_err());
        assert!(serde_json::from_str::<WorkerJobsSection>(r#"{"unknownField":1}"#).is_err());
    }

    /// A plugin switch is stored under its declared key beside the engine's
    /// own settings, so a document that stored the Parquet plugin's filter
    /// pushdown reads and writes back byte for byte.
    #[test]
    fn a_plugin_switch_round_trips_under_its_declared_key() {
        let stored = r#"{"batchSize":1024,"parquetPushdownFilters":true}"#;
        let mut section = serde_json::from_str::<QueryEngineSection>(stored).unwrap();
        assert_eq!(section.batch_size, Some(1_024));
        assert_eq!(
            section.plugin_settings,
            BTreeMap::from([("parquetPushdownFilters".to_owned(), true)])
        );
        assert!(section.validate().is_ok());
        assert_eq!(serde_json::to_string(&section).unwrap(), stored);

        // Assigning the stored value again changes nothing; restoring the
        // default removes the key.
        let pushdown = |value| QueryEngineSetting::Plugin {
            key: "parquetPushdownFilters".to_owned(),
            value,
        };
        assert!(!section.set(pushdown(Some(true))));
        assert!(section.set(pushdown(Some(false))));
        assert!(section.set(pushdown(None)));
        assert!(!section.set(pushdown(None)));
        assert_eq!(
            serde_json::to_string(&section).unwrap(),
            r#"{"batchSize":1024}"#
        );
    }

    #[test]
    fn a_plugin_switch_may_not_take_an_engine_key_or_a_malformed_one() {
        for key in ["diskSpill", "Pushdown", "parquet_pushdown", ""] {
            let mut section = QueryEngineSection::default();
            section.plugin_settings.insert(key.to_owned(), true);
            assert_eq!(
                section.validate(),
                Err(PreferenceValidationError::OutOfRange {
                    field: "queryEngine"
                }),
                "{key:?}"
            );
        }
        let mut section = QueryEngineSection::default();
        for index in 0..=MAX_PLUGIN_QUERY_SETTINGS {
            section
                .plugin_settings
                .insert(format!("switch{index}"), true);
        }
        assert!(section.validate().is_err());
    }
}
