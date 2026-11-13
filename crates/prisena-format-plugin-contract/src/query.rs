use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    MAX_RUN_METRICS_MIB, MAX_STAGED_EVIDENCE_MIB, MIB, MIN_STAGED_EVIDENCE_MIB,
    STAGED_EVIDENCE_HEADROOM_MIB, Sha256Digest, WorkerJobPolicyV1, grpc::valid_sha256_hex,
    grpc::valid_wire_id, validate_worker_job_policy_v1,
};

/// The Run envelope's `schemaVersion`. The type keeps its `V1` name; v3 adds
/// the Capture Outcome, the evidence segment and Results only on success
/// (ADR-0180 decisions 9-14, ADR-0181).
pub const QUERY_RUN_ENVELOPE_SCHEMA_V1: &str = "prisena-query-run-envelope-v3";
/// One chunk of a Run Evidence segment: every chunk but the last is exactly
/// this long (ADR-0181 decision 2). Equal to the model's
/// `RUN_EVIDENCE_CHUNK_BYTES`.
pub const QUERY_EVIDENCE_CHUNK_BYTES: u64 = 1 << 20;
/// The plan phases of one segment, together, which the per-Run budget never
/// counts (the head and end records are the budget's). A phase that would
/// pass it is not kept and is named in `planPhasesNotKept`.
pub const MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES: u64 = 16 << 20;
// "Staged evidence" keeps exactly this bound beside one Run's full metrics
// budget, so the longest segment a Job may stage fits an empty pool
// (ADR-0183).
const _: () = assert!(STAGED_EVIDENCE_HEADROOM_MIB * MIB == MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES);
/// The longest segment any admitted Job policy allows.
pub const MAX_QUERY_EVIDENCE_SEGMENT_BYTES: u64 =
    MAX_RUN_METRICS_MIB * MIB + MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES;
/// Plan phases one segment carries: unoptimized, optimized, planned and
/// executed.
pub const MAX_QUERY_EVIDENCE_PLAN_PHASES: u32 = 4;
/// The `reason` of a Metrics or Profile evidence outcome that is
/// `notRetained` because the Run's capture profile collected no runtime
/// metrics.
pub const QUERY_EVIDENCE_NOT_COLLECTED_REASON: &str = "notCollected";
/// The `reason` of a Metrics or Profile evidence outcome that is
/// `notRetained` because the Run kept none of the runtime metrics it froze.
pub const QUERY_EVIDENCE_NOT_KEPT_REASON: &str = "notKept";
/// The `reason` of a plan evidence outcome (Raw, Map, Plan only) that is
/// `notRetained` because the Run's segment kept none of its plan phases.
pub const QUERY_EVIDENCE_PLAN_NOT_KEPT_REASON: &str = "planPhasesNotKept";

fn query_run_envelope_schema(_: &mut schemars::r#gen::SchemaGenerator) -> schemars::schema::Schema {
    crate::constant_string_schema(QUERY_RUN_ENVELOPE_SCHEMA_V1)
}
pub const MAX_QUERY_TARGET_KINDS: usize = 16;
pub const MAX_QUERY_SOURCE_BINDINGS: usize = 8;
pub const MAX_QUERY_SETTINGS: usize = 64;
pub const MAX_QUERY_SETTING_CHOICES: usize = 32;
pub const MAX_QUERY_EVIDENCE_KINDS: usize = 16;
/// A Run envelope rides in its result's Job snapshots.
pub const MAX_QUERY_RUN_ENVELOPE_BYTES: usize = crate::grpc::MAX_RESULT_ENVELOPE_BYTES;
/// A settings snapshot rides inline in its Query's submit, beside a private
/// request of up to [`crate::grpc::MAX_INLINE_PRIVATE_REQUEST_BYTES`], and in
/// its Run envelope. The widest snapshot a declaration admits
/// ([`MAX_QUERY_SETTINGS`] values, each key and choice at its bound) is
/// smaller; the tests below encode both.
pub const MAX_QUERY_SETTINGS_SNAPSHOT_BYTES: usize = crate::grpc::CONTROL_ENCODED_MESSAGE_BYTES
    - crate::grpc::MAX_INLINE_PRIVATE_REQUEST_BYTES
    - crate::grpc::QUERY_SUBMIT_RESERVE_BYTES;
const MAX_SETTING_KEY_BYTES: usize = 128;
const MAX_DISPLAY_BYTES: usize = 160;
const MAX_ENGINE_VERSION_BYTES: usize = 96;

/// The Inspection target kind a plugin manifest declares (`targetKind`, for
/// example `parquetFile`): a lower-camel identifier of at most 64 bytes. It is
/// a declaration fact, not a closed enum, so a new plugin adds no variant. The
/// target's file or directory shape is declared separately
/// ([`crate::InspectionTargetShapeV1`]).
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct InspectionTargetKindV1(Cow<'static, str>);

impl InspectionTargetKindV1 {
    /// A kind named by source code, such as an adapter's own target. An
    /// invalid literal fails compilation when used in a constant.
    pub const fn from_static(value: &'static str) -> Self {
        assert!(
            crate::valid_format_identifier(value),
            "an Inspection target kind is a lower-camel identifier"
        );
        Self(Cow::Borrowed(value))
    }

    /// A kind read from a description or payload.
    pub fn new(value: impl Into<String>) -> Option<Self> {
        let value = value.into();
        crate::valid_format_identifier(&value).then_some(Self(Cow::Owned(value)))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Exact heap request made by this value's derived `Clone`.
    /// Static borrowed target kinds retain their borrow and allocate nothing;
    /// an owned target clones only its initialized UTF-8 bytes, not spare capacity.
    pub fn clone_requested_layout(&self) -> Option<std::alloc::Layout> {
        match &self.0 {
            Cow::Borrowed(_) => None,
            Cow::Owned(value) => Some(std::alloc::Layout::for_value(value.as_bytes())),
        }
    }
}

impl std::fmt::Display for InspectionTargetKindV1 {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for InspectionTargetKindV1 {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::new(value).ok_or_else(|| {
            serde::de::Error::custom("an Inspection target kind is a lower-camel identifier")
        })
    }
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum QueryExecutionLocusV1 {
    WorkerProcess,
    ComputeEndpoint,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum QuerySourceBindingKindV1 {
    OwnedSessionRevision,
    NamedSource,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum QueryEvidenceKindV1 {
    Raw,
    Map,
    Profile,
    Metrics,
    PlanOnly,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum QueryEvidenceBindingV1 {
    SameExecution,
    PlanOnly,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryProfileIdentityV1 {
    pub profile_id: String,
    pub sha256: Sha256Digest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "valueKind", rename_all = "camelCase", deny_unknown_fields)]
pub enum QuerySettingDescriptorV1 {
    #[serde(rename_all = "camelCase")]
    Boolean {
        key: String,
        display_name: String,
        default: bool,
    },
    #[serde(rename_all = "camelCase")]
    Integer {
        key: String,
        display_name: String,
        minimum: i64,
        maximum: i64,
        default: i64,
    },
    #[serde(rename_all = "camelCase")]
    NullableInteger {
        key: String,
        display_name: String,
        minimum: i64,
        maximum: i64,
        #[schemars(default)]
        default: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    Choice {
        key: String,
        display_name: String,
        choices: Vec<String>,
        default: String,
    },
}

impl QuerySettingDescriptorV1 {
    pub fn key(&self) -> &str {
        match self {
            Self::Boolean { key, .. }
            | Self::Integer { key, .. }
            | Self::NullableInteger { key, .. }
            | Self::Choice { key, .. } => key,
        }
    }

    fn display_name(&self) -> &str {
        match self {
            Self::Boolean { display_name, .. }
            | Self::Integer { display_name, .. }
            | Self::NullableInteger { display_name, .. }
            | Self::Choice { display_name, .. } => display_name,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "valueKind", rename_all = "camelCase", deny_unknown_fields)]
pub enum QuerySettingValueV1 {
    Boolean {
        key: String,
        value: bool,
    },
    Integer {
        key: String,
        value: i64,
    },
    NullableInteger {
        key: String,
        #[schemars(default)]
        value: Option<i64>,
    },
    Choice {
        key: String,
        value: String,
    },
}

impl QuerySettingValueV1 {
    pub fn key(&self) -> &str {
        match self {
            Self::Boolean { key, .. }
            | Self::Integer { key, .. }
            | Self::NullableInteger { key, .. }
            | Self::Choice { key, .. } => key,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuerySettingsSnapshotV1 {
    pub schema: QueryProfileIdentityV1,
    pub values: Vec<QuerySettingValueV1>,
}

pub fn default_query_settings_v1(
    declaration: &QueryImplementationDeclarationV1,
) -> QuerySettingsSnapshotV1 {
    QuerySettingsSnapshotV1 {
        schema: declaration.settings_schema.clone(),
        values: declaration
            .settings
            .iter()
            .map(|descriptor| match descriptor {
                QuerySettingDescriptorV1::Boolean { key, default, .. } => {
                    QuerySettingValueV1::Boolean {
                        key: key.clone(),
                        value: *default,
                    }
                }
                QuerySettingDescriptorV1::Integer { key, default, .. } => {
                    QuerySettingValueV1::Integer {
                        key: key.clone(),
                        value: *default,
                    }
                }
                QuerySettingDescriptorV1::NullableInteger { key, default, .. } => {
                    QuerySettingValueV1::NullableInteger {
                        key: key.clone(),
                        value: *default,
                    }
                }
                QuerySettingDescriptorV1::Choice { key, default, .. } => {
                    QuerySettingValueV1::Choice {
                        key: key.clone(),
                        value: default.clone(),
                    }
                }
            })
            .collect(),
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryEvidenceDeclarationV1 {
    pub kind: QueryEvidenceKindV1,
    pub profile: QueryProfileIdentityV1,
    pub execution_binding: QueryEvidenceBindingV1,
    pub required: bool,
}

/// Closed native registration policy, frozen before creating the actual Query
/// TaskContext. Schema-qualified sources own every schema name, including
/// `information_schema`; DataFusion's virtual schema is disabled in that mode.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QueryTableLayoutV1 {
    #[default]
    DataWithMetadata,
    SchemaQualified,
}

impl QueryTableLayoutV1 {
    fn is_legacy(&self) -> bool {
        *self == Self::DataWithMetadata
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryImplementationDeclarationV1 {
    #[serde(default, skip_serializing_if = "QueryTableLayoutV1::is_legacy")]
    pub table_layout: QueryTableLayoutV1,
    pub accepted_target_kinds: Vec<InspectionTargetKindV1>,
    pub engine_id: String,
    pub engine_display_name: String,
    pub execution_locus: QueryExecutionLocusV1,
    pub source_binding_kinds: Vec<QuerySourceBindingKindV1>,
    pub default_for_owned_session: bool,
    pub settings_schema: QueryProfileIdentityV1,
    pub settings: Vec<QuerySettingDescriptorV1>,
    pub editor_profile: QueryProfileIdentityV1,
    pub evidence: Vec<QueryEvidenceDeclarationV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryWorkerBindingV1 {
    pub worker_group_id: String,
    pub process_epoch: String,
    pub operation_key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryTargetBindingV1 {
    pub target_kind: InspectionTargetKindV1,
    pub private_binding_schema: QueryProfileIdentityV1,
    pub revision: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "availability", rename_all = "camelCase", deny_unknown_fields)]
pub enum QueryEngineVersionV1 {
    Available { version: String },
    Unavailable { reason: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryEngineBindingV1 {
    pub engine_id: String,
    pub version: QueryEngineVersionV1,
    pub execution_locus: QueryExecutionLocusV1,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QueryEvidenceAvailabilityV1 {
    Available,
    Unavailable,
    NotRetained,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryEvidenceOutcomeV1 {
    pub kind: QueryEvidenceKindV1,
    pub profile: QueryProfileIdentityV1,
    pub execution_binding: QueryEvidenceBindingV1,
    pub availability: QueryEvidenceAvailabilityV1,
    #[schemars(default)]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryResultCoverageV1 {
    pub total_rows: u64,
    pub retained_rows: u64,
    pub total_batches: u64,
    pub retained_batch_summaries: u64,
    pub total_cells: u64,
    pub retained_cells: u64,
    pub total_plan_artifacts: u64,
    pub retained_plan_artifacts: u64,
    pub cell_character_limit: u64,
    pub result_payload_bytes: u64,
    pub result_payload_limit_bytes: u64,
    pub complete_execution: bool,
}

/// What a Run kept of its runtime metrics (ADR-0180 decision 10), as its
/// Worker states it beside the Run's terminal state.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "camelCase", deny_unknown_fields)]
pub enum QueryCaptureOutcomeV1 {
    /// The capture profile collected no runtime metrics.
    NotCollected,
    /// Every producer finished before the terminal barrier; everything the
    /// engine exposed was frozen and kept.
    Complete,
    /// Frozen and kept at the barrier while producers might still write.
    #[serde(rename_all = "camelCase")]
    Incomplete {
        reason: QueryCaptureIncompleteReasonV1,
    },
    /// Frozen and kept up to the Run's cancel or failure; its terminal state
    /// says which.
    Partial,
    /// Nothing of the runtime metrics was kept; the segment holds the plan
    /// phases their bounds and the staged evidence admitted (ADR-0183).
    #[serde(rename_all = "camelCase")]
    NotKept {
        reason: QueryCaptureNotKeptReasonV1,
        /// Which budget refused it; present exactly on `exceedsBudget`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        budget: Option<QueryEvidenceBudgetV1>,
        /// That budget in MiB; present exactly on `exceedsBudget`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        budget_mib: Option<u64>,
        /// The observations the Run held at least; present exactly on
        /// `exceedsBudget`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_least_observations: Option<u64>,
    },
}

impl QueryCaptureOutcomeV1 {
    /// Whether the segment holds operator instances, observations and
    /// summaries beside its plan phases.
    pub const fn keeps_runtime_metrics(&self) -> bool {
        matches!(
            self,
            Self::Complete | Self::Incomplete { .. } | Self::Partial
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QueryCaptureIncompleteReasonV1 {
    /// Producers were still running when the terminal barrier ended.
    ProducersStillRunning,
    /// The Worker could not track the Run's producers.
    ProducerTrackingUnavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QueryCaptureNotKeptReasonV1 {
    ExceedsBudget,
    FreezeFailed,
    CanceledWhileKeeping,
    /// Set by the Workbench when delivery of the segment stopped; a Worker
    /// never states it.
    DeliveryInterrupted,
}

/// The budget a `notKept` capture exceeded (ADR-0181 decision 4).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QueryEvidenceBudgetV1 {
    /// "Metrics budget for one Run" (`runMetricsMib`).
    RunMetrics,
    /// "Staged evidence" (`stagedEvidenceMib`).
    StagedEvidence,
}

/// The Run Evidence segment's geometry and record counts, as its Worker
/// encoded it: fetched by ordinal in chunks of `chunkBytes`.
///
/// `bytes` is 0, with no chunk, only when the Worker's staged evidence could
/// not admit even the segment's head: the Run then keeps no plan phase and
/// no runtime metric, and `planPhasesNotKept` names every phase.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryEvidenceSegmentV1 {
    pub bytes: u64,
    pub chunk_bytes: u64,
    pub chunks: u32,
    /// The plan phases the segment holds, in the executor's order.
    pub plan_phases: u32,
    pub operator_instances: u32,
    pub observations: u64,
    pub summaries: u64,
    /// The plan phases the Worker could not keep, by position, ascending
    /// (ADR-0183 decision 4); absent when it kept every one. The segment
    /// holds every other phase, so `planPhases` and these together are the
    /// Run's phases.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 4))]
    pub plan_phases_not_kept: Vec<QueryPlanPhaseNotKeptV1>,
}

/// A plan phase its Worker could not keep in the Run's segment: its
/// position in the executor's order and the bound it did not fit. The Run's
/// Results and its other phases stand; nothing of the phase is kept.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryPlanPhaseNotKeptV1 {
    /// The phase's position, the first phase 0.
    #[schemars(range(max = 3))]
    pub phase: u32,
    pub budget: QueryPlanPhaseBudgetV1,
    /// That bound in MiB.
    pub budget_mib: u64,
}

/// The bound a plan phase did not fit (ADR-0183 decision 4).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QueryPlanPhaseBudgetV1 {
    /// The plan phases of one segment, held together to
    /// [`MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES`] besides each phase's own
    /// limits: the phases before it filled them.
    PlanPhases,
    /// "Staged evidence" (`stagedEvidenceMib`): the Worker's segments
    /// waiting to be fetched filled it.
    StagedEvidence,
}

/// [`MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES`] in MiB, as a plan phase that
/// did not fit it states it.
pub const MAX_QUERY_EVIDENCE_PLAN_SECTION_MIB: u64 = MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES / MIB;

/// A Run's terminal state, which its envelope must agree with. Not a wire
/// type: the Job's state carries it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueryRunTerminalV1 {
    Succeeded,
    Canceled,
    Failed,
}

/// The availability and reason a Metrics or Profile evidence outcome states
/// for `capture`: available when the segment keeps runtime metrics, else not
/// retained, naming why.
pub const fn runtime_evidence_availability_v1(
    capture: &QueryCaptureOutcomeV1,
) -> (QueryEvidenceAvailabilityV1, Option<&'static str>) {
    match capture {
        QueryCaptureOutcomeV1::Complete
        | QueryCaptureOutcomeV1::Incomplete { .. }
        | QueryCaptureOutcomeV1::Partial => (QueryEvidenceAvailabilityV1::Available, None),
        QueryCaptureOutcomeV1::NotCollected => (
            QueryEvidenceAvailabilityV1::NotRetained,
            Some(QUERY_EVIDENCE_NOT_COLLECTED_REASON),
        ),
        QueryCaptureOutcomeV1::NotKept { .. } => (
            QueryEvidenceAvailabilityV1::NotRetained,
            Some(QUERY_EVIDENCE_NOT_KEPT_REASON),
        ),
    }
}

/// The availability and reason a plan evidence outcome (every kind but
/// Metrics and Profile) states for `segment`: available when the segment
/// holds at least one plan phase, else not retained, naming why.
pub const fn plan_evidence_availability_v1(
    segment: &QueryEvidenceSegmentV1,
) -> (QueryEvidenceAvailabilityV1, Option<&'static str>) {
    if segment.plan_phases > 0 {
        (QueryEvidenceAvailabilityV1::Available, None)
    } else {
        (
            QueryEvidenceAvailabilityV1::NotRetained,
            Some(QUERY_EVIDENCE_PLAN_NOT_KEPT_REASON),
        )
    }
}

/// Accepted resource policy for this Run, not a live usage measurement.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryResourceSnapshotV1 {
    #[schemars(length(min = 1, max = 160))]
    pub cohort_id: String,
    #[schemars(length(min = 10, max = 29))]
    pub policy_revision: String,
    #[schemars(default, range(min = 256, max = 65536))]
    pub query_memory_mib: Option<u64>,
    #[schemars(default, range(min = 1, max = 256))]
    pub query_execution_units: Option<u64>,
    #[schemars(range(min = 1, max = 16))]
    pub execution_weight: u64,
}

impl Default for QueryResourceSnapshotV1 {
    fn default() -> Self {
        Self {
            cohort_id: "query-cohort-0".into(),
            policy_revision: "settings-0".into(),
            query_memory_mib: None,
            query_execution_units: None,
            execution_weight: 1,
        }
    }
}

pub fn valid_query_resource_snapshot_v1(snapshot: &QueryResourceSnapshotV1) -> bool {
    valid_id(&snapshot.cohort_id)
        && crate::parse_worker_policy_revision_v1(&snapshot.policy_revision).is_some()
        && snapshot
            .query_memory_mib
            .is_none_or(|mib| (256..=65_536).contains(&mib))
        && snapshot
            .query_execution_units
            .is_none_or(|units| (1..=256).contains(&units) && snapshot.execution_weight <= units)
        && (1..=16).contains(&snapshot.execution_weight)
}

/// One explicit policy-ACK reading; it is not a continuously updated sample.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryResourceStatusV1 {
    #[schemars(regex = "crate::SAFE_SUBJECT_PATTERN")]
    pub cohort_id: String,
    #[schemars(length(min = 10, max = 29))]
    pub target_revision: String,
    #[schemars(length(min = 10, max = 29))]
    pub effective_revision: String,
    #[schemars(default, range(min = 256, max = 65536))]
    pub target_memory_mib: Option<u64>,
    #[schemars(default, range(min = 256, max = 65536))]
    pub effective_memory_mib: Option<u64>,
    #[schemars(default, range(min = 1, max = 256))]
    pub target_execution_units: Option<u64>,
    #[schemars(default, range(min = 1, max = 256))]
    pub effective_execution_units: Option<u64>,
    #[schemars(range(max = 1024))]
    pub draining_queries: u64,
    #[schemars(range(max = 256))]
    pub execution_units_in_use: u64,
    pub memory_reserved_bytes: u64,
    pub memory_peak_bytes: u64,
    pub overcommitted: bool,
    pub accounting_fault: bool,
    #[schemars(range(min = 1))]
    pub reading_sequence: u64,
}

impl From<crate::grpc_wire::QueryResourceStatus> for QueryResourceStatusV1 {
    fn from(status: crate::grpc_wire::QueryResourceStatus) -> Self {
        Self {
            cohort_id: status.cohort_id,
            target_revision: status.target_revision,
            effective_revision: status.effective_revision,
            target_memory_mib: status.target_memory_mib,
            effective_memory_mib: status.effective_memory_mib,
            target_execution_units: status.target_execution_units,
            effective_execution_units: status.effective_execution_units,
            draining_queries: status.draining_queries,
            execution_units_in_use: status.execution_units_in_use,
            memory_reserved_bytes: status.memory_reserved_bytes,
            memory_peak_bytes: status.memory_peak_bytes,
            overcommitted: status.overcommitted,
            accounting_fault: status.accounting_fault,
            reading_sequence: status.reading_sequence,
        }
    }
}

pub fn valid_query_resource_status_v1(
    status: &crate::grpc_wire::QueryResourceStatus,
    revision: u64,
    settings: crate::WorkerJobSettingsV1,
) -> bool {
    let changed = status.effective_memory_mib != status.target_memory_mib
        || status.effective_execution_units != status.target_execution_units;
    status.reading_sequence > 0
        && valid_wire_id(&status.cohort_id, 96)
        && crate::parse_worker_policy_revision_v1(&status.target_revision) == Some(revision)
        && crate::parse_worker_policy_revision_v1(&status.effective_revision)
            .is_some_and(|effective| effective <= revision)
        && status.target_memory_mib == settings.query_memory_mib
        && status.target_execution_units == settings.query_execution_units
        && status
            .effective_memory_mib
            .is_none_or(|mib| (256..=65_536).contains(&mib))
        && status.effective_execution_units.is_none_or(|units| {
            (1..=256).contains(&units) && status.execution_units_in_use <= units
        })
        && status.execution_units_in_use <= 256
        && status.draining_queries
            <= settings
                .unclaimed_results
                .max(crate::DEFAULT_UNCLAIMED_RESULTS)
                .max(1_024)
        && changed == (status.draining_queries > 0)
        && (changed || status.effective_revision == status.target_revision)
        && status.memory_peak_bytes >= status.memory_reserved_bytes
        && status.overcommitted
            == status
                .effective_memory_mib
                .is_some_and(|mib| status.memory_reserved_bytes > mib * crate::MIB)
        && !status.accounting_fault
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryRunEnvelopeV1 {
    /// [`QUERY_RUN_ENVELOPE_SCHEMA_V1`].
    #[schemars(schema_with = "query_run_envelope_schema")]
    pub schema_version: String,
    pub run_id: String,
    pub function_id: String,
    pub worker: QueryWorkerBindingV1,
    pub target: QueryTargetBindingV1,
    pub engine: QueryEngineBindingV1,
    pub job_policy_revision: String,
    pub job_policy: WorkerJobPolicyV1,
    pub admission_policy_revision: String,
    pub resources: QueryResourceSnapshotV1,
    pub settings: QuerySettingsSnapshotV1,
    /// The Results' coverage: present exactly when the Run succeeded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_coverage: Option<QueryResultCoverageV1>,
    pub capture: QueryCaptureOutcomeV1,
    pub evidence_segment: QueryEvidenceSegmentV1,
    pub evidence: Vec<QueryEvidenceOutcomeV1>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueryContractErrorCodeV1 {
    BoundsExceeded,
    InvalidIdentity,
    InvalidDeclaration,
    InvalidSettings,
    InvalidRunEnvelope,
    RouteMismatch,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QueryContractErrorV1 {
    pub code: QueryContractErrorCodeV1,
    pub subject: &'static str,
}

pub fn validate_query_implementation_v1(
    declaration: &QueryImplementationDeclarationV1,
) -> Result<(), QueryContractErrorV1> {
    if declaration.accepted_target_kinds.is_empty()
        || declaration.accepted_target_kinds.len() > MAX_QUERY_TARGET_KINDS
        || !unique(&declaration.accepted_target_kinds)
        || declaration.source_binding_kinds.is_empty()
        || declaration.source_binding_kinds.len() > MAX_QUERY_SOURCE_BINDINGS
        || !unique(&declaration.source_binding_kinds)
        || declaration.settings.len() > MAX_QUERY_SETTINGS
        || declaration.evidence.len() > MAX_QUERY_EVIDENCE_KINDS
    {
        return Err(error(
            QueryContractErrorCodeV1::BoundsExceeded,
            "query-declaration",
        ));
    }
    if !valid_id(&declaration.engine_id)
        || declaration.engine_display_name.is_empty()
        || declaration.engine_display_name.len() > MAX_DISPLAY_BYTES
        || !valid_profile(&declaration.settings_schema)
        || !valid_profile(&declaration.editor_profile)
        || declaration.default_for_owned_session
            && !declaration
                .source_binding_kinds
                .contains(&QuerySourceBindingKindV1::OwnedSessionRevision)
    {
        return Err(error(
            QueryContractErrorCodeV1::InvalidDeclaration,
            "query-declaration",
        ));
    }
    validate_setting_descriptors(&declaration.settings)?;
    let mut evidence = BTreeSet::new();
    for item in &declaration.evidence {
        if !evidence.insert(item.kind)
            || !valid_profile(&item.profile)
            || item.kind == QueryEvidenceKindV1::Metrics
                && item.execution_binding != QueryEvidenceBindingV1::SameExecution
            || item.kind == QueryEvidenceKindV1::PlanOnly
                && item.execution_binding != QueryEvidenceBindingV1::PlanOnly
        {
            return Err(error(
                QueryContractErrorCodeV1::InvalidDeclaration,
                "query-evidence",
            ));
        }
    }
    Ok(())
}

pub fn validate_query_settings_v1(
    declaration: &QueryImplementationDeclarationV1,
    snapshot: &QuerySettingsSnapshotV1,
) -> Result<(), QueryContractErrorV1> {
    let encoded = serde_json::to_vec(snapshot).map_err(|_| {
        error(
            QueryContractErrorCodeV1::InvalidSettings,
            "query-settings-json",
        )
    })?;
    if encoded.len() > MAX_QUERY_SETTINGS_SNAPSHOT_BYTES
        || snapshot.schema != declaration.settings_schema
        || snapshot.values.len() != declaration.settings.len()
        || snapshot.values.len() > MAX_QUERY_SETTINGS
    {
        return Err(error(
            QueryContractErrorCodeV1::InvalidSettings,
            "query-settings",
        ));
    }
    let values = snapshot
        .values
        .iter()
        .map(|value| (value.key(), value))
        .collect::<BTreeMap<_, _>>();
    if values.len() != snapshot.values.len() {
        return Err(error(
            QueryContractErrorCodeV1::InvalidSettings,
            "query-settings",
        ));
    }
    for descriptor in &declaration.settings {
        let Some(value) = values.get(descriptor.key()) else {
            return Err(error(
                QueryContractErrorCodeV1::InvalidSettings,
                "query-settings",
            ));
        };
        let valid = match (descriptor, *value) {
            (QuerySettingDescriptorV1::Boolean { .. }, QuerySettingValueV1::Boolean { .. }) => true,
            (
                QuerySettingDescriptorV1::Integer {
                    minimum, maximum, ..
                },
                QuerySettingValueV1::Integer { value, .. },
            ) => (*minimum..=*maximum).contains(value),
            (
                QuerySettingDescriptorV1::NullableInteger {
                    minimum, maximum, ..
                },
                QuerySettingValueV1::NullableInteger { value, .. },
            ) => value.is_none_or(|value| (*minimum..=*maximum).contains(&value)),
            (
                QuerySettingDescriptorV1::Choice { choices, .. },
                QuerySettingValueV1::Choice { value, .. },
            ) => choices.contains(value),
            _ => false,
        };
        if !valid {
            return Err(error(
                QueryContractErrorCodeV1::InvalidSettings,
                "query-setting-value",
            ));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
/// Check the envelope's values and route, and that it agrees with the Run's
/// `terminal` state. The sender and receiver bound the actual encoded bytes
/// with [`MAX_QUERY_RUN_ENVELOPE_BYTES`].
pub fn validate_query_run_envelope_v1(
    envelope: &QueryRunEnvelopeV1,
    declaration: &QueryImplementationDeclarationV1,
    operation_key: &str,
    function_id: &str,
    worker_group_id: &str,
    process_epoch: &str,
    expected_target_kind: &InspectionTargetKindV1,
    terminal: QueryRunTerminalV1,
) -> Result<(), QueryContractErrorV1> {
    if envelope.evidence.len() > MAX_QUERY_EVIDENCE_KINDS {
        return Err(error(
            QueryContractErrorCodeV1::BoundsExceeded,
            "query-run-envelope",
        ));
    }
    if envelope.schema_version != QUERY_RUN_ENVELOPE_SCHEMA_V1
        || !valid_id(&envelope.run_id)
        || !crate::valid_function_id(&envelope.function_id)
        || !valid_id(&envelope.worker.worker_group_id)
        || !valid_id(&envelope.worker.process_epoch)
        || !valid_id(&envelope.worker.operation_key)
        || !valid_profile(&envelope.target.private_binding_schema)
        || !valid_id(&envelope.target.revision)
        || !valid_id(&envelope.job_policy_revision)
        || !valid_id(&envelope.admission_policy_revision)
        || !valid_id(&envelope.engine.engine_id)
        || !valid_engine_version(&envelope.engine.version)
        || !valid_query_resource_snapshot_v1(&envelope.resources)
        || validate_worker_job_policy_v1(envelope.job_policy).is_err()
    {
        return Err(error(
            QueryContractErrorCodeV1::InvalidRunEnvelope,
            "query-run-envelope",
        ));
    }
    if envelope.function_id != function_id
        || envelope.worker.operation_key != operation_key
        || envelope.worker.worker_group_id != worker_group_id
        || envelope.worker.process_epoch != process_epoch
        || &envelope.target.target_kind != expected_target_kind
        || !declaration
            .accepted_target_kinds
            .contains(&envelope.target.target_kind)
        || envelope.engine.engine_id != declaration.engine_id
        || envelope.engine.execution_locus != declaration.execution_locus
    {
        return Err(error(
            QueryContractErrorCodeV1::RouteMismatch,
            "query-run-route",
        ));
    }
    validate_query_settings_v1(declaration, &envelope.settings)?;
    validate_capture(envelope, terminal)?;
    let (runtime_availability, runtime_reason) =
        runtime_evidence_availability_v1(&envelope.capture);
    let (plan_availability, plan_reason) =
        plan_evidence_availability_v1(&envelope.evidence_segment);
    let declared = declaration
        .evidence
        .iter()
        .map(|item| (item.kind, item))
        .collect::<BTreeMap<_, _>>();
    let mut outcomes = BTreeSet::new();
    for outcome in &envelope.evidence {
        let Some(expected) = declared.get(&outcome.kind) else {
            return Err(error(
                QueryContractErrorCodeV1::RouteMismatch,
                "query-run-evidence",
            ));
        };
        if !outcomes.insert(outcome.kind)
            || outcome.profile != expected.profile
            || outcome.execution_binding != expected.execution_binding
            || expected.required && outcome.availability != QueryEvidenceAvailabilityV1::Available
            || outcome
                .reason
                .as_ref()
                .is_some_and(|reason| reason.is_empty() || reason.len() > MAX_DISPLAY_BYTES)
            || outcome.availability == QueryEvidenceAvailabilityV1::Available
                && outcome.reason.is_some()
            || outcome.availability != QueryEvidenceAvailabilityV1::Available
                && outcome.reason.is_none()
            || matches!(
                outcome.kind,
                QueryEvidenceKindV1::Metrics | QueryEvidenceKindV1::Profile
            ) && (outcome.availability != runtime_availability
                || outcome.reason.as_deref() != runtime_reason)
            // A segment that holds no plan phase leaves no plan evidence.
            || plan_availability != QueryEvidenceAvailabilityV1::Available
                && !matches!(
                    outcome.kind,
                    QueryEvidenceKindV1::Metrics | QueryEvidenceKindV1::Profile
                )
                && (outcome.availability != plan_availability
                    || outcome.reason.as_deref() != plan_reason)
        {
            return Err(error(
                QueryContractErrorCodeV1::InvalidRunEnvelope,
                "query-run-evidence",
            ));
        }
    }
    if outcomes.len() != declared.len() {
        return Err(error(
            QueryContractErrorCodeV1::InvalidRunEnvelope,
            "query-run-evidence",
        ));
    }
    let invalid_coverage = match (&envelope.result_coverage, terminal) {
        (Some(coverage), QueryRunTerminalV1::Succeeded) => {
            !coverage.complete_execution
                || coverage.retained_rows > coverage.total_rows
                || coverage.retained_batch_summaries > coverage.total_batches
                || coverage.retained_cells > coverage.total_cells
                || coverage.retained_plan_artifacts > coverage.total_plan_artifacts
                // The Run's phases, and those its segment kept.
                || coverage.total_plan_artifacts
                    != u64::from(envelope.evidence_segment.plan_phases)
                        + envelope.evidence_segment.plan_phases_not_kept.len() as u64
                || coverage.retained_plan_artifacts
                    != u64::from(envelope.evidence_segment.plan_phases)
                || coverage.cell_character_limit == 0
                || coverage.result_payload_limit_bytes == 0
                || coverage.result_payload_bytes > coverage.result_payload_limit_bytes
        }
        (None, QueryRunTerminalV1::Canceled | QueryRunTerminalV1::Failed) => false,
        _ => true,
    };
    if invalid_coverage {
        return Err(error(
            QueryContractErrorCodeV1::InvalidRunEnvelope,
            "query-run-coverage",
        ));
    }
    Ok(())
}

/// The Capture Outcome agrees with the terminal state, the segment's
/// geometry and counts agree with the outcome and the frozen Job policy, and
/// a `notKept` capture names its budget exactly when it exceeded one.
fn validate_capture(
    envelope: &QueryRunEnvelopeV1,
    terminal: QueryRunTerminalV1,
) -> Result<(), QueryContractErrorV1> {
    let capture = &envelope.capture;
    let state_agrees = match terminal {
        QueryRunTerminalV1::Succeeded => !matches!(capture, QueryCaptureOutcomeV1::Partial),
        QueryRunTerminalV1::Canceled | QueryRunTerminalV1::Failed => matches!(
            capture,
            QueryCaptureOutcomeV1::NotCollected
                | QueryCaptureOutcomeV1::Partial
                | QueryCaptureOutcomeV1::NotKept { .. }
        ),
    };
    let fields_agree = match *capture {
        QueryCaptureOutcomeV1::NotKept {
            reason: QueryCaptureNotKeptReasonV1::DeliveryInterrupted,
            ..
        } => false,
        QueryCaptureOutcomeV1::NotKept {
            reason: QueryCaptureNotKeptReasonV1::ExceedsBudget,
            budget,
            budget_mib,
            at_least_observations,
        } => {
            at_least_observations.is_some()
                && match (budget, budget_mib) {
                    (Some(QueryEvidenceBudgetV1::RunMetrics), Some(mib)) => {
                        mib == envelope.job_policy.run_metrics_mib
                    }
                    (Some(QueryEvidenceBudgetV1::StagedEvidence), Some(mib)) => {
                        (MIN_STAGED_EVIDENCE_MIB..=MAX_STAGED_EVIDENCE_MIB).contains(&mib)
                    }
                    _ => false,
                }
        }
        QueryCaptureOutcomeV1::NotKept {
            budget,
            budget_mib,
            at_least_observations,
            ..
        } => budget.is_none() && budget_mib.is_none() && at_least_observations.is_none(),
        _ => true,
    };
    if !state_agrees || !fields_agree {
        return Err(error(
            QueryContractErrorCodeV1::InvalidRunEnvelope,
            "query-run-capture",
        ));
    }
    let segment = &envelope.evidence_segment;
    let longest = envelope
        .job_policy
        .run_metrics_mib
        .saturating_mul(MIB)
        .saturating_add(MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES);
    let counts_agree = if capture.keeps_runtime_metrics() {
        segment.operator_instances >= 1 && segment.summaries <= segment.observations
    } else {
        segment.operator_instances == 0 && segment.observations == 0 && segment.summaries == 0
    };
    let not_kept = &segment.plan_phases_not_kept;
    let phases = u64::from(segment.plan_phases) + not_kept.len() as u64;
    // Each phase not kept is named once, in order, among the Run's phases,
    // with the bound it did not fit.
    let not_kept_agree = not_kept
        .windows(2)
        .all(|pair| pair[0].phase < pair[1].phase)
        && not_kept.iter().all(|phase| {
            u64::from(phase.phase) < phases
                && match phase.budget {
                    QueryPlanPhaseBudgetV1::PlanPhases => {
                        phase.budget_mib == MAX_QUERY_EVIDENCE_PLAN_SECTION_MIB
                    }
                    QueryPlanPhaseBudgetV1::StagedEvidence => (MIN_STAGED_EVIDENCE_MIB
                        ..=MAX_STAGED_EVIDENCE_MIB)
                        .contains(&phase.budget_mib),
                }
        });
    // A segment is absent only when the staged evidence could not admit
    // even its head: then no phase and no runtime metric is kept.
    let geometry_agrees = if segment.bytes == 0 {
        segment.chunks == 0
            && segment.plan_phases == 0
            && !capture.keeps_runtime_metrics()
            && not_kept
                .iter()
                .all(|phase| phase.budget == QueryPlanPhaseBudgetV1::StagedEvidence)
    } else {
        segment.bytes <= longest
            && u64::from(segment.chunks) == segment.bytes.div_ceil(segment.chunk_bytes)
    };
    if segment.chunk_bytes != QUERY_EVIDENCE_CHUNK_BYTES
        || !geometry_agrees
        || !(1..=u64::from(MAX_QUERY_EVIDENCE_PLAN_PHASES)).contains(&phases)
        || !not_kept_agree
        || !counts_agree
    {
        return Err(error(
            QueryContractErrorCodeV1::InvalidRunEnvelope,
            "query-run-evidence-segment",
        ));
    }
    Ok(())
}

fn validate_setting_descriptors(
    descriptors: &[QuerySettingDescriptorV1],
) -> Result<(), QueryContractErrorV1> {
    let mut keys = BTreeSet::new();
    for descriptor in descriptors {
        if !keys.insert(descriptor.key())
            || !valid_setting_key(descriptor.key())
            || descriptor.display_name().is_empty()
            || descriptor.display_name().len() > MAX_DISPLAY_BYTES
        {
            return Err(error(
                QueryContractErrorCodeV1::InvalidDeclaration,
                "query-setting",
            ));
        }
        let valid = match descriptor {
            QuerySettingDescriptorV1::Boolean { .. } => true,
            QuerySettingDescriptorV1::Integer {
                minimum,
                maximum,
                default,
                ..
            } => minimum <= maximum && (*minimum..=*maximum).contains(default),
            QuerySettingDescriptorV1::NullableInteger {
                minimum,
                maximum,
                default,
                ..
            } => {
                minimum <= maximum
                    && default.is_none_or(|default| (*minimum..=*maximum).contains(&default))
            }
            QuerySettingDescriptorV1::Choice {
                choices, default, ..
            } => {
                !choices.is_empty()
                    && choices.len() <= MAX_QUERY_SETTING_CHOICES
                    && choices.iter().all(|choice| valid_id(choice))
                    && unique(choices)
                    && choices.contains(default)
            }
        };
        if !valid {
            return Err(error(
                QueryContractErrorCodeV1::InvalidDeclaration,
                "query-setting",
            ));
        }
    }
    Ok(())
}

fn valid_profile(profile: &QueryProfileIdentityV1) -> bool {
    valid_id(&profile.profile_id) && valid_sha256_hex(&profile.sha256.0)
}

fn valid_engine_version(version: &QueryEngineVersionV1) -> bool {
    match version {
        QueryEngineVersionV1::Available { version } => {
            !version.is_empty() && version.len() <= MAX_ENGINE_VERSION_BYTES
        }
        QueryEngineVersionV1::Unavailable { reason } => valid_id(reason),
    }
}

fn valid_id(value: &str) -> bool {
    valid_wire_id(value, 160)
}

fn valid_setting_key(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_SETTING_KEY_BYTES
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

fn unique<T: Ord>(values: &[T]) -> bool {
    values.iter().collect::<BTreeSet<_>>().len() == values.len()
}

fn error(code: QueryContractErrorCodeV1, subject: &'static str) -> QueryContractErrorV1 {
    QueryContractErrorV1 { code, subject }
}

#[cfg(test)]
mod tests {
    #[test]
    fn table_layout_is_closed_and_absent_legacy_declarations_keep_their_policy() {
        let legacy = serde_json::to_value(declaration()).unwrap();
        assert!(legacy.get("tableLayout").is_none());
        let decoded: QueryImplementationDeclarationV1 =
            serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(decoded.table_layout, QueryTableLayoutV1::DataWithMetadata);
        let mut qualified = legacy.clone();
        qualified["tableLayout"] = serde_json::json!("schemaQualified");
        let decoded: QueryImplementationDeclarationV1 = serde_json::from_value(qualified).unwrap();
        assert_eq!(decoded.table_layout, QueryTableLayoutV1::SchemaQualified);
        assert_eq!(
            serde_json::to_value(decoded).unwrap()["tableLayout"],
            "schemaQualified"
        );
        let mut invalid = legacy;
        invalid["tableLayout"] = serde_json::json!("arbitrary");
        assert!(serde_json::from_value::<QueryImplementationDeclarationV1>(invalid).is_err());
    }
    use super::*;

    const TARGET: InspectionTargetKindV1 = InspectionTargetKindV1::from_static("parquetFile");

    fn profile(id: &str, byte: char) -> QueryProfileIdentityV1 {
        QueryProfileIdentityV1 {
            profile_id: id.into(),
            sha256: Sha256Digest(byte.to_string().repeat(64)),
        }
    }

    fn declaration() -> QueryImplementationDeclarationV1 {
        QueryImplementationDeclarationV1 {
            table_layout: Default::default(),
            accepted_target_kinds: vec![TARGET],
            engine_id: "datafusion".into(),
            engine_display_name: "DataFusion".into(),
            execution_locus: QueryExecutionLocusV1::WorkerProcess,
            source_binding_kinds: vec![QuerySourceBindingKindV1::OwnedSessionRevision],
            default_for_owned_session: true,
            settings_schema: profile("settings.datafusion.v1", '1'),
            settings: vec![QuerySettingDescriptorV1::Integer {
                key: "queryEngine.batchSize".into(),
                display_name: "Batch size".into(),
                minimum: 512,
                maximum: 65_536,
                default: 8_192,
            }],
            editor_profile: profile("editor.datafusion.v1", '2'),
            evidence: vec![QueryEvidenceDeclarationV1 {
                kind: QueryEvidenceKindV1::Metrics,
                profile: profile("evidence.datafusion.metrics.v1", '3'),
                execution_binding: QueryEvidenceBindingV1::SameExecution,
                required: false,
            }],
        }
    }

    fn run_envelope(declaration: &QueryImplementationDeclarationV1) -> QueryRunEnvelopeV1 {
        QueryRunEnvelopeV1 {
            schema_version: QUERY_RUN_ENVELOPE_SCHEMA_V1.into(),
            run_id: "run-test".into(),
            function_id: "parquet.query".into(),
            worker: QueryWorkerBindingV1 {
                worker_group_id: "worker-default".into(),
                process_epoch: "epoch-1".into(),
                operation_key: "parquet.query.default".into(),
            },
            target: QueryTargetBindingV1 {
                target_kind: TARGET,
                private_binding_schema: profile("target.parquet.v1", '4'),
                revision: "revision-1".into(),
            },
            engine: QueryEngineBindingV1 {
                engine_id: "datafusion".into(),
                version: QueryEngineVersionV1::Available {
                    version: "54.1.0".into(),
                },
                execution_locus: QueryExecutionLocusV1::WorkerProcess,
            },
            job_policy_revision: "worker-job-policy-v1-1".into(),
            job_policy: WorkerJobPolicyV1::default(),
            resources: QueryResourceSnapshotV1::default(),
            admission_policy_revision: "worker-job-policy-v1-1".into(),
            settings: default_query_settings_v1(declaration),
            result_coverage: Some(QueryResultCoverageV1 {
                total_rows: 4,
                retained_rows: 2,
                total_batches: 2,
                retained_batch_summaries: 1,
                total_cells: 8,
                retained_cells: 4,
                total_plan_artifacts: 4,
                retained_plan_artifacts: 4,
                cell_character_limit: 128,
                result_payload_bytes: 1024,
                result_payload_limit_bytes: 2048,
                complete_execution: true,
            }),
            capture: QueryCaptureOutcomeV1::Complete,
            evidence_segment: QueryEvidenceSegmentV1 {
                bytes: QUERY_EVIDENCE_CHUNK_BYTES + 1,
                chunk_bytes: QUERY_EVIDENCE_CHUNK_BYTES,
                chunks: 2,
                plan_phases: 4,
                operator_instances: 3,
                observations: 10,
                summaries: 6,
                plan_phases_not_kept: Vec::new(),
            },
            evidence: evidence_for(declaration, &QueryCaptureOutcomeV1::Complete),
        }
    }

    /// Every declared kind's outcome as a Worker states it for `capture`:
    /// Metrics and Profile follow the capture, the plan kinds are available.
    fn evidence_for(
        declaration: &QueryImplementationDeclarationV1,
        capture: &QueryCaptureOutcomeV1,
    ) -> Vec<QueryEvidenceOutcomeV1> {
        declaration
            .evidence
            .iter()
            .map(|item| {
                let (availability, reason) = match item.kind {
                    QueryEvidenceKindV1::Metrics | QueryEvidenceKindV1::Profile => {
                        runtime_evidence_availability_v1(capture)
                    }
                    _ => (QueryEvidenceAvailabilityV1::Available, None),
                };
                QueryEvidenceOutcomeV1 {
                    kind: item.kind,
                    profile: item.profile.clone(),
                    execution_binding: item.execution_binding,
                    availability,
                    reason: reason.map(str::to_owned),
                }
            })
            .collect()
    }

    fn validate(
        envelope: &QueryRunEnvelopeV1,
        declaration: &QueryImplementationDeclarationV1,
        terminal: QueryRunTerminalV1,
    ) -> Result<(), QueryContractErrorV1> {
        validate_query_run_envelope_v1(
            envelope,
            declaration,
            "parquet.query.default",
            "parquet.query",
            "worker-default",
            "epoch-1",
            &TARGET,
            terminal,
        )
    }

    /// A Query identity of exactly the widest the contract admits.
    fn widest_id(prefix: &str) -> String {
        format!("{prefix}{}", "9".repeat(160 - prefix.len()))
    }

    fn widest_profile(prefix: &str) -> QueryProfileIdentityV1 {
        QueryProfileIdentityV1 {
            profile_id: widest_id(prefix),
            sha256: Sha256Digest("f".repeat(64)),
        }
    }

    /// The widest target kind: a lower-camel identifier at its bound.
    fn widest_target() -> InspectionTargetKindV1 {
        InspectionTargetKindV1::new(format!("t{}", "x".repeat(63))).unwrap()
    }

    /// The widest declaration the contract admits: every setting a choice
    /// among the most and widest choices under the widest key, and every
    /// evidence kind once.
    fn widest_declaration() -> QueryImplementationDeclarationV1 {
        let evidence = |kind, execution_binding| QueryEvidenceDeclarationV1 {
            kind,
            profile: widest_profile("evidence-"),
            execution_binding,
            required: false,
        };
        QueryImplementationDeclarationV1 {
            table_layout: Default::default(),
            accepted_target_kinds: vec![widest_target()],
            engine_id: widest_id("engine-"),
            engine_display_name: "E".repeat(MAX_DISPLAY_BYTES),
            execution_locus: QueryExecutionLocusV1::WorkerProcess,
            source_binding_kinds: vec![QuerySourceBindingKindV1::OwnedSessionRevision],
            default_for_owned_session: true,
            settings_schema: widest_profile("settings-"),
            settings: (0..MAX_QUERY_SETTINGS)
                .map(|setting| {
                    let choices = (0..MAX_QUERY_SETTING_CHOICES)
                        .map(|choice| widest_id(&format!("c{choice:02}-")))
                        .collect::<Vec<_>>();
                    QuerySettingDescriptorV1::Choice {
                        key: format!("s{setting:02}{}", "k".repeat(MAX_SETTING_KEY_BYTES - 3)),
                        display_name: "S".repeat(MAX_DISPLAY_BYTES),
                        default: choices[0].clone(),
                        choices,
                    }
                })
                .collect(),
            editor_profile: widest_profile("editor-"),
            evidence: vec![
                evidence(
                    QueryEvidenceKindV1::Raw,
                    QueryEvidenceBindingV1::SameExecution,
                ),
                evidence(
                    QueryEvidenceKindV1::Map,
                    QueryEvidenceBindingV1::SameExecution,
                ),
                evidence(
                    QueryEvidenceKindV1::Profile,
                    QueryEvidenceBindingV1::SameExecution,
                ),
                evidence(
                    QueryEvidenceKindV1::Metrics,
                    QueryEvidenceBindingV1::SameExecution,
                ),
                evidence(
                    QueryEvidenceKindV1::PlanOnly,
                    QueryEvidenceBindingV1::PlanOnly,
                ),
            ],
        }
    }

    /// The widest settings snapshot `declaration` admits: each value the
    /// widest choice.
    fn widest_settings(declaration: &QueryImplementationDeclarationV1) -> QuerySettingsSnapshotV1 {
        QuerySettingsSnapshotV1 {
            schema: declaration.settings_schema.clone(),
            values: declaration
                .settings
                .iter()
                .map(|descriptor| match descriptor {
                    QuerySettingDescriptorV1::Choice { key, choices, .. } => {
                        QuerySettingValueV1::Choice {
                            key: key.clone(),
                            value: choices.last().unwrap().clone(),
                        }
                    }
                    _ => unreachable!("the widest declaration states only choices"),
                })
                .collect(),
        }
    }

    /// The widest settings snapshot the contract admits stays within the
    /// snapshot bound, so the bound never refuses a declared snapshot.
    #[test]
    fn the_widest_settings_snapshot_fits_its_bound() {
        let declaration = widest_declaration();
        validate_query_implementation_v1(&declaration).unwrap();
        let settings = widest_settings(&declaration);
        validate_query_settings_v1(&declaration, &settings).unwrap();
        let bytes = serde_json::to_vec(&settings).unwrap().len();
        assert!(bytes <= MAX_QUERY_SETTINGS_SNAPSHOT_BYTES);
        println!("widest settings snapshot: {bytes} of {MAX_QUERY_SETTINGS_SNAPSHOT_BYTES} bytes");
    }

    /// The widest Run envelope the contract admits, every field at its bound
    /// and the widest settings inside, fits the result envelope budget: with
    /// the widest per-Run budget, the widest `notKept` and every segment
    /// count at its widest encoding.
    #[test]
    fn the_widest_run_envelope_fits_the_result_budget() {
        let declaration = widest_declaration();
        let widest_not_kept = QueryCaptureOutcomeV1::NotKept {
            reason: QueryCaptureNotKeptReasonV1::ExceedsBudget,
            budget: Some(QueryEvidenceBudgetV1::StagedEvidence),
            budget_mib: Some(MAX_STAGED_EVIDENCE_MIB),
            at_least_observations: Some(u64::MAX),
        };
        let function_id = format!(
            "{}.{}",
            "a".repeat(40),
            "b".repeat(crate::MAX_FUNCTION_ID_BYTES - 41)
        );
        let envelope = QueryRunEnvelopeV1 {
            schema_version: QUERY_RUN_ENVELOPE_SCHEMA_V1.into(),
            run_id: widest_id("run-"),
            function_id: function_id.clone(),
            worker: QueryWorkerBindingV1 {
                worker_group_id: widest_id("worker-"),
                process_epoch: widest_id("epoch-"),
                operation_key: widest_id("operation-"),
            },
            target: QueryTargetBindingV1 {
                target_kind: widest_target(),
                private_binding_schema: widest_profile("target-"),
                revision: widest_id("revision-"),
            },
            engine: QueryEngineBindingV1 {
                engine_id: declaration.engine_id.clone(),
                version: QueryEngineVersionV1::Unavailable {
                    reason: widest_id("reason-"),
                },
                execution_locus: QueryExecutionLocusV1::WorkerProcess,
            },
            job_policy_revision: widest_id("policy-"),
            job_policy: WorkerJobPolicyV1 {
                credential_wait_seconds: 300,
                cancel_drain_seconds: crate::MAX_CANCEL_DRAIN_SECONDS,
                query_execution_seconds: Some(86_400),
                generate_execution_seconds: Some(86_400),
                result_rows: 100_000,
                result_batch_summaries: 4_096,
                result_cell_characters: 65_536,
                result_payload_mib: 64,
                unclaimed_result_seconds: 86_400,
                run_metrics_mib: MAX_RUN_METRICS_MIB,
                open_read: crate::WorkerOpenReadPolicyV1 {
                    session_retained_mib: crate::MAX_SESSION_RETAINED_MIB,
                    process_retained_mib: crate::MAX_PROCESS_RETAINED_MIB,
                    process_sessions: crate::MAX_PROCESS_SESSIONS,
                    open_deadline_seconds: crate::MAX_OPEN_DEADLINE_SECONDS,
                    evidence_window_rows: crate::MAX_EVIDENCE_WINDOW_ROWS,
                },
            },
            resources: QueryResourceSnapshotV1 {
                cohort_id: widest_id("query-cohort-"),
                policy_revision: crate::worker_policy_revision_v1(u64::MAX),
                query_memory_mib: Some(65_536),
                query_execution_units: Some(256),
                execution_weight: 16,
            },
            admission_policy_revision: widest_id("admission-"),
            settings: widest_settings(&declaration),
            result_coverage: Some(QueryResultCoverageV1 {
                total_rows: u64::MAX,
                retained_rows: u64::MAX,
                total_batches: u64::MAX,
                retained_batch_summaries: u64::MAX,
                total_cells: u64::MAX,
                retained_cells: u64::MAX,
                total_plan_artifacts: u64::from(MAX_QUERY_EVIDENCE_PLAN_PHASES),
                retained_plan_artifacts: u64::from(MAX_QUERY_EVIDENCE_PLAN_PHASES),
                cell_character_limit: u64::MAX,
                result_payload_bytes: u64::MAX,
                result_payload_limit_bytes: u64::MAX,
                complete_execution: true,
            }),
            capture: widest_not_kept,
            evidence_segment: QueryEvidenceSegmentV1 {
                bytes: MAX_QUERY_EVIDENCE_SEGMENT_BYTES,
                chunk_bytes: QUERY_EVIDENCE_CHUNK_BYTES,
                chunks: crate::grpc::MAX_EVIDENCE_CHUNKS,
                plan_phases: MAX_QUERY_EVIDENCE_PLAN_PHASES,
                operator_instances: 0,
                observations: 0,
                summaries: 0,
                plan_phases_not_kept: Vec::new(),
            },
            evidence: declaration
                .evidence
                .iter()
                .map(|item| QueryEvidenceOutcomeV1 {
                    kind: item.kind,
                    profile: item.profile.clone(),
                    execution_binding: item.execution_binding,
                    availability: QueryEvidenceAvailabilityV1::NotRetained,
                    reason: Some(match item.kind {
                        QueryEvidenceKindV1::Metrics | QueryEvidenceKindV1::Profile => {
                            QUERY_EVIDENCE_NOT_KEPT_REASON.to_owned()
                        }
                        _ => "R".repeat(MAX_DISPLAY_BYTES),
                    }),
                })
                .collect(),
        };
        let check = |envelope: &QueryRunEnvelopeV1| {
            validate_query_run_envelope_v1(
                envelope,
                &declaration,
                &envelope.worker.operation_key,
                &function_id,
                &envelope.worker.worker_group_id,
                &envelope.worker.process_epoch,
                &widest_target(),
                QueryRunTerminalV1::Succeeded,
            )
        };
        check(&envelope).unwrap();
        let bytes = serde_json::to_vec(&envelope).unwrap().len();
        assert!(bytes <= MAX_QUERY_RUN_ENVELOPE_BYTES);
        println!("widest notKept Run envelope: {bytes} of {MAX_QUERY_RUN_ENVELOPE_BYTES} bytes");

        // A kept capture states its counts; at their widest encoding they fit.
        let mut kept = envelope.clone();
        kept.capture = QueryCaptureOutcomeV1::Incomplete {
            reason: QueryCaptureIncompleteReasonV1::ProducerTrackingUnavailable,
        };
        kept.evidence_segment.operator_instances = u32::MAX;
        kept.evidence_segment.observations = u64::MAX;
        kept.evidence_segment.summaries = u64::MAX;
        for outcome in &mut kept.evidence {
            if matches!(
                outcome.kind,
                QueryEvidenceKindV1::Metrics | QueryEvidenceKindV1::Profile
            ) {
                outcome.availability = QueryEvidenceAvailabilityV1::Available;
                outcome.reason = None;
            }
        }
        check(&kept).unwrap();
        assert!(serde_json::to_vec(&kept).unwrap().len() <= MAX_QUERY_RUN_ENVELOPE_BYTES);

        // Wider than any valid envelope: the widest notKept beside the widest
        // counts and every plan phase named not kept still fits.
        let mut wider = envelope;
        wider.evidence_segment = kept.evidence_segment;
        wider.evidence_segment.plan_phases_not_kept = (0..MAX_QUERY_EVIDENCE_PLAN_PHASES)
            .map(|phase| QueryPlanPhaseNotKeptV1 {
                phase,
                budget: QueryPlanPhaseBudgetV1::StagedEvidence,
                budget_mib: MAX_STAGED_EVIDENCE_MIB,
            })
            .collect();
        let bytes = serde_json::to_vec(&wider).unwrap().len();
        assert!(bytes <= MAX_QUERY_RUN_ENVELOPE_BYTES);
        println!("wider than any Run envelope: {bytes} of {MAX_QUERY_RUN_ENVELOPE_BYTES} bytes");
    }

    #[test]
    fn typed_settings_validate_without_engine_code() {
        let declaration = declaration();
        validate_query_implementation_v1(&declaration).unwrap();
        validate_query_settings_v1(&declaration, &default_query_settings_v1(&declaration)).unwrap();
        let mut settings = QuerySettingsSnapshotV1 {
            schema: declaration.settings_schema.clone(),
            values: vec![QuerySettingValueV1::Integer {
                key: "queryEngine.batchSize".into(),
                value: 1_024,
            }],
        };
        validate_query_settings_v1(&declaration, &settings).unwrap();
        settings.values[0] = QuerySettingValueV1::Integer {
            key: "queryEngine.batchSize".into(),
            value: 64,
        };
        assert_eq!(
            validate_query_settings_v1(&declaration, &settings)
                .unwrap_err()
                .code,
            QueryContractErrorCodeV1::InvalidSettings
        );
    }

    #[test]
    fn named_source_cannot_be_the_default_session_route() {
        let mut declaration = declaration();
        declaration.source_binding_kinds = vec![QuerySourceBindingKindV1::NamedSource];
        assert_eq!(
            validate_query_implementation_v1(&declaration)
                .unwrap_err()
                .code,
            QueryContractErrorCodeV1::InvalidDeclaration
        );
    }

    #[test]
    fn every_declared_evidence_kind_has_an_explicit_bounded_outcome() {
        let declaration = declaration();
        let mut envelope = run_envelope(&declaration);
        validate(&envelope, &declaration, QueryRunTerminalV1::Succeeded).unwrap();

        envelope.evidence.clear();
        assert_eq!(
            validate(&envelope, &declaration, QueryRunTerminalV1::Succeeded)
                .unwrap_err()
                .code,
            QueryContractErrorCodeV1::InvalidRunEnvelope
        );
    }

    fn subject(
        envelope: &QueryRunEnvelopeV1,
        declaration: &QueryImplementationDeclarationV1,
        terminal: QueryRunTerminalV1,
    ) -> Option<&'static str> {
        validate(envelope, declaration, terminal)
            .err()
            .map(|error| error.subject)
    }

    /// A segment that keeps nothing but its plan phases, as `capture` states.
    fn plan_only(envelope: &mut QueryRunEnvelopeV1, capture: QueryCaptureOutcomeV1) {
        let declaration = declaration();
        envelope.capture = capture;
        envelope.evidence_segment = QueryEvidenceSegmentV1 {
            bytes: 4_096,
            chunks: 1,
            operator_instances: 0,
            observations: 0,
            summaries: 0,
            ..envelope.evidence_segment.clone()
        };
        envelope.evidence = evidence_for(&declaration, &capture);
    }

    /// Results are present exactly when the Run succeeded, and a Partial
    /// capture belongs to a canceled or failed Run only.
    #[test]
    fn coverage_and_capture_agree_with_the_terminal_state() {
        let declaration = declaration();
        let succeeded = run_envelope(&declaration);
        for terminal in [QueryRunTerminalV1::Canceled, QueryRunTerminalV1::Failed] {
            assert_eq!(
                subject(&succeeded, &declaration, terminal),
                Some("query-run-capture"),
                "{terminal:?} with a complete capture"
            );
            let mut partial = succeeded.clone();
            partial.capture = QueryCaptureOutcomeV1::Partial;
            assert_eq!(
                subject(&partial, &declaration, terminal),
                Some("query-run-coverage"),
                "{terminal:?} with Results"
            );
            partial.result_coverage = None;
            validate(&partial, &declaration, terminal).unwrap();
            assert_eq!(
                subject(&partial, &declaration, QueryRunTerminalV1::Succeeded),
                Some("query-run-capture")
            );
            for capture in [
                QueryCaptureOutcomeV1::NotCollected,
                QueryCaptureOutcomeV1::NotKept {
                    reason: QueryCaptureNotKeptReasonV1::FreezeFailed,
                    budget: None,
                    budget_mib: None,
                    at_least_observations: None,
                },
            ] {
                let mut plan = partial.clone();
                plan_only(&mut plan, capture);
                validate(&plan, &declaration, terminal).unwrap();
            }
        }
        let mut missing = succeeded.clone();
        missing.result_coverage = None;
        assert_eq!(
            subject(&missing, &declaration, QueryRunTerminalV1::Succeeded),
            Some("query-run-coverage")
        );
        let mut phases = succeeded.clone();
        phases.evidence_segment.plan_phases = 3;
        assert_eq!(
            subject(&phases, &declaration, QueryRunTerminalV1::Succeeded),
            Some("query-run-coverage")
        );
        for capture in [
            QueryCaptureOutcomeV1::Incomplete {
                reason: QueryCaptureIncompleteReasonV1::ProducersStillRunning,
            },
            QueryCaptureOutcomeV1::Complete,
        ] {
            let mut kept = succeeded.clone();
            kept.capture = capture;
            validate(&kept, &declaration, QueryRunTerminalV1::Succeeded).unwrap();
        }
    }

    /// The segment's geometry follows its length, its length the frozen
    /// per-Run budget, and its counts the capture.
    #[test]
    fn the_segment_geometry_and_counts_agree_with_the_capture_and_budget() {
        let declaration = declaration();
        let envelope = run_envelope(&declaration);
        let refused = |change: &dyn Fn(&mut QueryRunEnvelopeV1)| {
            let mut changed = envelope.clone();
            change(&mut changed);
            subject(&changed, &declaration, QueryRunTerminalV1::Succeeded)
        };
        let segment = Some("query-run-evidence-segment");
        assert_eq!(
            refused(&|envelope| envelope.evidence_segment.chunk_bytes = 1 << 19),
            segment
        );
        assert_eq!(
            refused(&|envelope| envelope.evidence_segment.bytes = 0),
            segment
        );
        assert_eq!(
            refused(&|envelope| envelope.evidence_segment.chunks = 3),
            segment
        );
        assert_eq!(
            refused(&|envelope| envelope.evidence_segment.chunks = 1),
            segment
        );
        assert_eq!(
            refused(&|envelope| {
                envelope.evidence_segment.plan_phases = 0;
                envelope
                    .result_coverage
                    .as_mut()
                    .unwrap()
                    .total_plan_artifacts = 0;
                envelope
                    .result_coverage
                    .as_mut()
                    .unwrap()
                    .retained_plan_artifacts = 0;
            }),
            segment
        );
        assert_eq!(
            refused(&|envelope| {
                envelope.evidence_segment.plan_phases = 5;
                envelope
                    .result_coverage
                    .as_mut()
                    .unwrap()
                    .total_plan_artifacts = 5;
                envelope
                    .result_coverage
                    .as_mut()
                    .unwrap()
                    .retained_plan_artifacts = 5;
            }),
            segment
        );
        assert_eq!(
            refused(&|envelope| envelope.evidence_segment.operator_instances = 0),
            segment
        );
        assert_eq!(
            refused(&|envelope| envelope.evidence_segment.summaries = 11),
            segment
        );
        let budget = envelope.job_policy.run_metrics_mib * MIB;
        let longest = budget + MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES;
        let at = |bytes: u64| {
            move |envelope: &mut QueryRunEnvelopeV1| {
                envelope.evidence_segment.bytes = bytes;
                envelope.evidence_segment.chunks =
                    bytes.div_ceil(QUERY_EVIDENCE_CHUNK_BYTES) as u32;
            }
        };
        assert_eq!(refused(&at(longest)), None);
        assert_eq!(refused(&at(longest + 1)), segment);
        assert_eq!(refused(&at(1)), None);
        assert_eq!(
            refused(&|envelope| {
                at(longest + 1)(envelope);
                envelope.job_policy.run_metrics_mib *= 2;
            }),
            None
        );
        for capture in [
            QueryCaptureOutcomeV1::NotCollected,
            QueryCaptureOutcomeV1::NotKept {
                reason: QueryCaptureNotKeptReasonV1::CanceledWhileKeeping,
                budget: None,
                budget_mib: None,
                at_least_observations: None,
            },
        ] {
            let mut plan = envelope.clone();
            plan_only(&mut plan, capture);
            validate(&plan, &declaration, QueryRunTerminalV1::Succeeded).unwrap();
            for count in 0..3 {
                let mut counted = plan.clone();
                match count {
                    0 => counted.evidence_segment.operator_instances = 1,
                    1 => counted.evidence_segment.observations = 1,
                    _ => counted.evidence_segment.summaries = 1,
                }
                assert_eq!(
                    subject(&counted, &declaration, QueryRunTerminalV1::Succeeded),
                    segment,
                    "{capture:?} with a count"
                );
            }
        }
    }

    /// A plan phase the Worker could not keep (acceptance finding 1 and 2):
    /// named once, by position, in order, among the Run's phases, with the
    /// bound it did not fit — the plan phases' 16 MiB or an admitted staged
    /// evidence limit — and the Results' coverage counts it among the
    /// Run's phases but not among those kept.
    #[test]
    fn a_plan_phase_not_kept_is_named_once_with_the_bound_it_did_not_fit() {
        use QueryPlanPhaseBudgetV1::{PlanPhases, StagedEvidence};
        let declaration = declaration();
        let phase = |phase, budget, budget_mib| QueryPlanPhaseNotKeptV1 {
            phase,
            budget,
            budget_mib,
        };
        let with = |kept: u32, not_kept: Vec<QueryPlanPhaseNotKeptV1>| {
            let mut envelope = run_envelope(&declaration);
            let coverage = envelope.result_coverage.as_mut().unwrap();
            coverage.total_plan_artifacts = u64::from(kept) + not_kept.len() as u64;
            coverage.retained_plan_artifacts = u64::from(kept);
            envelope.evidence_segment.plan_phases = kept;
            envelope.evidence_segment.plan_phases_not_kept = not_kept;
            envelope
        };
        let subject_of = |envelope: &QueryRunEnvelopeV1| {
            subject(envelope, &declaration, QueryRunTerminalV1::Succeeded)
        };
        let segment = Some("query-run-evidence-segment");
        assert_eq!(subject_of(&with(3, vec![phase(1, PlanPhases, 16)])), None);
        assert_eq!(
            subject_of(&with(
                2,
                vec![phase(0, StagedEvidence, 256), phase(3, PlanPhases, 16)]
            )),
            None
        );
        for mib in [MIN_STAGED_EVIDENCE_MIB, MAX_STAGED_EVIDENCE_MIB] {
            assert_eq!(
                subject_of(&with(3, vec![phase(3, StagedEvidence, mib)])),
                None
            );
        }
        // The serialized form names the phase, the bound and its size, and
        // an envelope that kept every phase states none.
        assert_eq!(
            serde_json::to_value(phase(2, StagedEvidence, 256)).unwrap(),
            serde_json::json!({"phase": 2, "budget": "stagedEvidence", "budgetMib": 256})
        );
        assert!(
            serde_json::to_value(run_envelope(&declaration).evidence_segment)
                .unwrap()
                .get("planPhasesNotKept")
                .is_none()
        );
        for refused in [
            // Out of order, repeated, past the Run's phases.
            with(2, vec![phase(2, PlanPhases, 16), phase(1, PlanPhases, 16)]),
            with(2, vec![phase(1, PlanPhases, 16), phase(1, PlanPhases, 16)]),
            with(3, vec![phase(4, PlanPhases, 16)]),
            // Five phases in all.
            with(4, vec![phase(0, PlanPhases, 16)]),
            // A bound the phase could not have met.
            with(3, vec![phase(0, PlanPhases, 32)]),
            with(
                3,
                vec![phase(0, StagedEvidence, MIN_STAGED_EVIDENCE_MIB - 1)],
            ),
            with(
                3,
                vec![phase(0, StagedEvidence, MAX_STAGED_EVIDENCE_MIB + 1)],
            ),
        ] {
            assert_eq!(subject_of(&refused), segment, "{refused:?}");
        }
        // The coverage counts the Run's phases and those kept.
        let mut uncounted = with(3, vec![phase(1, PlanPhases, 16)]);
        uncounted
            .result_coverage
            .as_mut()
            .unwrap()
            .total_plan_artifacts = 3;
        assert_eq!(subject_of(&uncounted), Some("query-run-coverage"));
        let mut overcounted = with(3, vec![phase(1, PlanPhases, 16)]);
        overcounted
            .result_coverage
            .as_mut()
            .unwrap()
            .retained_plan_artifacts = 4;
        assert_eq!(subject_of(&overcounted), Some("query-run-coverage"));
    }

    /// A segment is absent — no byte, no chunk — only when the Worker's
    /// staged evidence could not admit even its head: every phase is then
    /// named not kept for that limit, no runtime metric is kept, and the
    /// plan evidence kinds are not retained, naming why. The Results stand.
    #[test]
    fn a_segment_is_absent_only_when_staged_evidence_admitted_none_of_it() {
        use QueryPlanPhaseBudgetV1::{PlanPhases, StagedEvidence};
        let mut declaration = declaration();
        declaration.evidence.push(QueryEvidenceDeclarationV1 {
            kind: QueryEvidenceKindV1::Raw,
            profile: profile("evidence.datafusion.raw.v1", '5'),
            execution_binding: QueryEvidenceBindingV1::SameExecution,
            required: false,
        });
        let absent = |capture: QueryCaptureOutcomeV1| {
            let mut envelope = run_envelope(&declaration);
            envelope.capture = capture;
            envelope.evidence_segment = QueryEvidenceSegmentV1 {
                bytes: 0,
                chunk_bytes: QUERY_EVIDENCE_CHUNK_BYTES,
                chunks: 0,
                plan_phases: 0,
                operator_instances: 0,
                observations: 0,
                summaries: 0,
                plan_phases_not_kept: (0..4)
                    .map(|phase| QueryPlanPhaseNotKeptV1 {
                        phase,
                        budget: StagedEvidence,
                        budget_mib: 256,
                    })
                    .collect(),
            };
            let coverage = envelope.result_coverage.as_mut().unwrap();
            coverage.retained_plan_artifacts = 0;
            coverage.total_plan_artifacts = 4;
            envelope.evidence = evidence_for(&declaration, &capture)
                .into_iter()
                .map(|mut outcome| {
                    if !matches!(
                        outcome.kind,
                        QueryEvidenceKindV1::Metrics | QueryEvidenceKindV1::Profile
                    ) {
                        outcome.availability = QueryEvidenceAvailabilityV1::NotRetained;
                        outcome.reason = Some(QUERY_EVIDENCE_PLAN_NOT_KEPT_REASON.into());
                    }
                    outcome
                })
                .collect();
            envelope
        };
        let staged = QueryCaptureOutcomeV1::NotKept {
            reason: QueryCaptureNotKeptReasonV1::ExceedsBudget,
            budget: Some(QueryEvidenceBudgetV1::StagedEvidence),
            budget_mib: Some(256),
            at_least_observations: Some(12),
        };
        for capture in [QueryCaptureOutcomeV1::NotCollected, staged] {
            let envelope = absent(capture);
            validate(&envelope, &declaration, QueryRunTerminalV1::Succeeded).unwrap();
            assert_eq!(
                plan_evidence_availability_v1(&envelope.evidence_segment),
                (
                    QueryEvidenceAvailabilityV1::NotRetained,
                    Some(QUERY_EVIDENCE_PLAN_NOT_KEPT_REASON)
                )
            );
        }
        let subject_of = |envelope: &QueryRunEnvelopeV1| {
            subject(envelope, &declaration, QueryRunTerminalV1::Succeeded)
        };
        let segment = Some("query-run-evidence-segment");
        let mut chunked = absent(staged);
        chunked.evidence_segment.chunks = 1;
        assert_eq!(subject_of(&chunked), segment);
        let mut bounded = absent(staged);
        bounded.evidence_segment.plan_phases_not_kept[3].budget = PlanPhases;
        bounded.evidence_segment.plan_phases_not_kept[3].budget_mib =
            MAX_QUERY_EVIDENCE_PLAN_SECTION_MIB;
        assert_eq!(subject_of(&bounded), segment);
        // A kept capture has a segment to keep it in.
        let mut kept = absent(staged);
        kept.capture = QueryCaptureOutcomeV1::Complete;
        kept.evidence = evidence_for(&declaration, &QueryCaptureOutcomeV1::Complete)
            .into_iter()
            .zip(&absent(staged).evidence)
            .map(|(runtime, plan)| match runtime.kind {
                QueryEvidenceKindV1::Metrics | QueryEvidenceKindV1::Profile => runtime,
                _ => plan.clone(),
            })
            .collect();
        assert_eq!(subject_of(&kept), segment);
        // Plan evidence of a Run that kept no phase is not retained.
        let mut claimed = absent(staged);
        for outcome in &mut claimed.evidence {
            if outcome.reason.as_deref() == Some(QUERY_EVIDENCE_PLAN_NOT_KEPT_REASON) {
                outcome.availability = QueryEvidenceAvailabilityV1::Available;
                outcome.reason = None;
            }
        }
        assert_eq!(subject_of(&claimed), Some("query-run-evidence"));
    }

    /// A `notKept` capture names its budget exactly when it exceeded one; a
    /// Run budget is the frozen one and a staged pool an admitted one; a
    /// Worker never states an interrupted delivery.
    #[test]
    fn not_kept_names_its_budget_exactly_when_it_exceeded_one() {
        let declaration = declaration();
        let run_mib = WorkerJobPolicyV1::default().run_metrics_mib;
        let not_kept = |reason, budget, budget_mib, at_least_observations| {
            let mut envelope = run_envelope(&declaration);
            plan_only(
                &mut envelope,
                QueryCaptureOutcomeV1::NotKept {
                    reason,
                    budget,
                    budget_mib,
                    at_least_observations,
                },
            );
            validate(&envelope, &declaration, QueryRunTerminalV1::Succeeded)
                .err()
                .map(|error| error.subject)
        };
        use QueryCaptureNotKeptReasonV1::{
            CanceledWhileKeeping, DeliveryInterrupted, ExceedsBudget, FreezeFailed,
        };
        use QueryEvidenceBudgetV1::{RunMetrics, StagedEvidence};
        let capture = Some("query-run-capture");
        assert_eq!(
            not_kept(ExceedsBudget, Some(RunMetrics), Some(run_mib), Some(1_046)),
            None
        );
        assert_eq!(
            not_kept(ExceedsBudget, Some(RunMetrics), Some(run_mib + 1), Some(1)),
            capture
        );
        for mib in [MIN_STAGED_EVIDENCE_MIB, MAX_STAGED_EVIDENCE_MIB] {
            assert_eq!(
                not_kept(ExceedsBudget, Some(StagedEvidence), Some(mib), Some(0)),
                None
            );
        }
        for mib in [MIN_STAGED_EVIDENCE_MIB - 1, MAX_STAGED_EVIDENCE_MIB + 1] {
            assert_eq!(
                not_kept(ExceedsBudget, Some(StagedEvidence), Some(mib), Some(0)),
                capture
            );
        }
        assert_eq!(not_kept(ExceedsBudget, None, None, None), capture);
        assert_eq!(
            not_kept(ExceedsBudget, Some(RunMetrics), Some(run_mib), None),
            capture
        );
        assert_eq!(
            not_kept(ExceedsBudget, Some(RunMetrics), None, Some(1)),
            capture
        );
        for reason in [FreezeFailed, CanceledWhileKeeping] {
            assert_eq!(not_kept(reason, None, None, None), None);
            assert_eq!(
                not_kept(reason, Some(RunMetrics), Some(run_mib), Some(1)),
                capture
            );
            assert_eq!(not_kept(reason, None, None, Some(1)), capture);
        }
        assert_eq!(not_kept(DeliveryInterrupted, None, None, None), capture);
    }

    /// Metrics and Profile are available exactly when the segment keeps
    /// runtime metrics, and otherwise not retained, naming why.
    #[test]
    fn metrics_and_profile_follow_the_capture() {
        let mut declaration = declaration();
        declaration.evidence.push(QueryEvidenceDeclarationV1 {
            kind: QueryEvidenceKindV1::Profile,
            profile: profile("evidence.datafusion.profile.v1", '5'),
            execution_binding: QueryEvidenceBindingV1::SameExecution,
            required: false,
        });
        declaration.evidence.push(QueryEvidenceDeclarationV1 {
            kind: QueryEvidenceKindV1::Raw,
            profile: profile("evidence.datafusion.raw.v1", '6'),
            execution_binding: QueryEvidenceBindingV1::SameExecution,
            required: false,
        });
        let mut envelope = run_envelope(&declaration);
        envelope.evidence = evidence_for(&declaration, &envelope.capture);
        validate(&envelope, &declaration, QueryRunTerminalV1::Succeeded).unwrap();
        for kind in [QueryEvidenceKindV1::Metrics, QueryEvidenceKindV1::Profile] {
            let mut changed = envelope.clone();
            let outcome = changed
                .evidence
                .iter_mut()
                .find(|outcome| outcome.kind == kind)
                .unwrap();
            outcome.availability = QueryEvidenceAvailabilityV1::NotRetained;
            outcome.reason = Some(QUERY_EVIDENCE_NOT_KEPT_REASON.into());
            assert_eq!(
                subject(&changed, &declaration, QueryRunTerminalV1::Succeeded),
                Some("query-run-evidence")
            );
        }

        let mut off = envelope.clone();
        plan_only(&mut off, QueryCaptureOutcomeV1::NotCollected);
        off.evidence = evidence_for(&declaration, &off.capture);
        validate(&off, &declaration, QueryRunTerminalV1::Succeeded).unwrap();
        let mut wrong = off.clone();
        for outcome in &mut wrong.evidence {
            if outcome.kind == QueryEvidenceKindV1::Metrics {
                outcome.reason = Some(QUERY_EVIDENCE_NOT_KEPT_REASON.into());
            }
        }
        assert_eq!(
            subject(&wrong, &declaration, QueryRunTerminalV1::Succeeded),
            Some("query-run-evidence")
        );
        let mut available = off.clone();
        for outcome in &mut available.evidence {
            if outcome.kind == QueryEvidenceKindV1::Profile {
                outcome.availability = QueryEvidenceAvailabilityV1::Available;
                outcome.reason = None;
            }
        }
        assert_eq!(
            subject(&available, &declaration, QueryRunTerminalV1::Succeeded),
            Some("query-run-evidence")
        );
    }

    /// The outcome's wire shape: tagged by `outcome`, budget fields omitted
    /// when absent, unknown fields refused.
    #[test]
    fn the_capture_outcome_is_tagged_and_closed() {
        assert_eq!(
            serde_json::to_value(QueryCaptureOutcomeV1::NotKept {
                reason: QueryCaptureNotKeptReasonV1::ExceedsBudget,
                budget: Some(QueryEvidenceBudgetV1::RunMetrics),
                budget_mib: Some(64),
                at_least_observations: Some(380_000),
            })
            .unwrap(),
            serde_json::json!({
                "outcome": "notKept",
                "reason": "exceedsBudget",
                "budget": "runMetrics",
                "budgetMib": 64,
                "atLeastObservations": 380_000,
            })
        );
        assert_eq!(
            serde_json::to_value(QueryCaptureOutcomeV1::NotKept {
                reason: QueryCaptureNotKeptReasonV1::CanceledWhileKeeping,
                budget: None,
                budget_mib: None,
                at_least_observations: None,
            })
            .unwrap(),
            serde_json::json!({"outcome": "notKept", "reason": "canceledWhileKeeping"})
        );
        assert_eq!(
            serde_json::to_value(QueryCaptureOutcomeV1::Incomplete {
                reason: QueryCaptureIncompleteReasonV1::ProducerTrackingUnavailable,
            })
            .unwrap(),
            serde_json::json!({"outcome": "incomplete", "reason": "producerTrackingUnavailable"})
        );
        assert_eq!(
            serde_json::to_value(QueryCaptureOutcomeV1::NotCollected).unwrap(),
            serde_json::json!({"outcome": "notCollected"})
        );
        assert!(
            serde_json::from_value::<QueryCaptureOutcomeV1>(serde_json::json!({
                "outcome": "notKept",
                "reason": "freezeFailed",
                "extra": 1,
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<QueryEvidenceSegmentV1>(serde_json::json!({
                "bytes": 1, "chunkBytes": 1_048_576, "chunks": 1, "planPhases": 4,
                "operatorInstances": 0, "observations": 0, "summaries": 0, "extra": 1,
            }))
            .is_err()
        );
        let mut envelope = serde_json::to_value(run_envelope(&declaration())).unwrap();
        envelope
            .as_object_mut()
            .unwrap()
            .remove("resultCoverage")
            .unwrap();
        let decoded: QueryRunEnvelopeV1 = serde_json::from_value(envelope.clone()).unwrap();
        assert!(decoded.result_coverage.is_none());
        assert_eq!(serde_json::to_value(&decoded).unwrap(), envelope);
    }
}

#[cfg(test)]
mod target_kind_clone_layout_tests {
    use super::*;

    #[test]
    fn clone_layout_matches_actual_borrowed_owned_and_empty_cow_storage() {
        let borrowed = InspectionTargetKindV1::from_static("parquetFile");
        assert_eq!(borrowed.clone_requested_layout(), None);
        assert!(matches!(borrowed.clone().0, Cow::Borrowed("parquetFile")));
        let mut text = String::with_capacity(96);
        text.push_str("parquetFile");
        let owned = InspectionTargetKindV1::new(text).unwrap();
        assert_eq!(
            owned.clone_requested_layout(),
            Some(std::alloc::Layout::from_size_align("parquetFile".len(), 1).unwrap())
        );
        let Cow::Owned(cloned) = owned.clone().0 else {
            panic!("owned Clone must own its bytes");
        };
        assert_eq!(cloned.capacity(), cloned.len());
        assert_eq!(cloned, "parquetFile");
        // Empty is not a public valid target kind. Exercise the actual Cow
        // representation directly so this getter never invents a nonzero fee.
        let empty = InspectionTargetKindV1(Cow::Owned(String::with_capacity(96)));
        assert_eq!(empty.clone_requested_layout().unwrap().size(), 0);
        let Cow::Owned(cloned) = empty.clone().0 else {
            panic!("empty owned Clone must remain owned");
        };
        assert_eq!(cloned.capacity(), 0);
    }
}
