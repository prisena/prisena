use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    Sha256Digest, WorkerJobPolicyV1, grpc::valid_sha256_hex, grpc::valid_wire_id,
    validate_worker_job_policy_v1,
};

pub const QUERY_RUN_ENVELOPE_SCHEMA_V1: &str = "prisena-query-run-envelope-v2";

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

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryImplementationDeclarationV1 {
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
    pub result_coverage: QueryResultCoverageV1,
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
pub fn validate_query_run_envelope_v1(
    envelope: &QueryRunEnvelopeV1,
    declaration: &QueryImplementationDeclarationV1,
    operation_key: &str,
    function_id: &str,
    worker_group_id: &str,
    process_epoch: &str,
    expected_target_kind: &InspectionTargetKindV1,
) -> Result<(), QueryContractErrorV1> {
    let encoded = serde_json::to_vec(envelope).map_err(|_| {
        error(
            QueryContractErrorCodeV1::InvalidRunEnvelope,
            "query-run-json",
        )
    })?;
    if encoded.len() > MAX_QUERY_RUN_ENVELOPE_BYTES
        || envelope.evidence.len() > MAX_QUERY_EVIDENCE_KINDS
    {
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
    let coverage = &envelope.result_coverage;
    if !coverage.complete_execution
        || coverage.retained_rows > coverage.total_rows
        || coverage.retained_batch_summaries > coverage.total_batches
        || coverage.retained_cells > coverage.total_cells
        || coverage.retained_plan_artifacts > coverage.total_plan_artifacts
        || coverage.cell_character_limit == 0
        || coverage.result_payload_limit_bytes == 0
        || coverage.result_payload_bytes > coverage.result_payload_limit_bytes
    {
        return Err(error(
            QueryContractErrorCodeV1::InvalidRunEnvelope,
            "query-run-coverage",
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
            result_coverage: QueryResultCoverageV1 {
                total_rows: 4,
                retained_rows: 2,
                total_batches: 2,
                retained_batch_summaries: 1,
                total_cells: 8,
                retained_cells: 4,
                total_plan_artifacts: 0,
                retained_plan_artifacts: 0,
                cell_character_limit: 128,
                result_payload_bytes: 1024,
                result_payload_limit_bytes: 2048,
                complete_execution: true,
            },
            evidence: declaration
                .evidence
                .iter()
                .map(|item| QueryEvidenceOutcomeV1 {
                    kind: item.kind,
                    profile: item.profile.clone(),
                    execution_binding: item.execution_binding,
                    availability: QueryEvidenceAvailabilityV1::Unavailable,
                    reason: Some("not-supported".into()),
                })
                .collect(),
        }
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
    /// and the widest settings inside, fits the result envelope budget.
    #[test]
    fn the_widest_run_envelope_fits_the_result_budget() {
        let declaration = widest_declaration();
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
            result_coverage: QueryResultCoverageV1 {
                total_rows: u64::MAX,
                retained_rows: u64::MAX,
                total_batches: u64::MAX,
                retained_batch_summaries: u64::MAX,
                total_cells: u64::MAX,
                retained_cells: u64::MAX,
                total_plan_artifacts: u64::MAX,
                retained_plan_artifacts: u64::MAX,
                cell_character_limit: u64::MAX,
                result_payload_bytes: u64::MAX,
                result_payload_limit_bytes: u64::MAX,
                complete_execution: true,
            },
            evidence: declaration
                .evidence
                .iter()
                .map(|item| QueryEvidenceOutcomeV1 {
                    kind: item.kind,
                    profile: item.profile.clone(),
                    execution_binding: item.execution_binding,
                    availability: QueryEvidenceAvailabilityV1::NotRetained,
                    reason: Some("R".repeat(MAX_DISPLAY_BYTES)),
                })
                .collect(),
        };
        validate_query_run_envelope_v1(
            &envelope,
            &declaration,
            &envelope.worker.operation_key,
            &function_id,
            &envelope.worker.worker_group_id,
            &envelope.worker.process_epoch,
            &widest_target(),
        )
        .unwrap();
        let bytes = serde_json::to_vec(&envelope).unwrap().len();
        assert!(bytes <= MAX_QUERY_RUN_ENVELOPE_BYTES);
        println!("widest Run envelope: {bytes} of {MAX_QUERY_RUN_ENVELOPE_BYTES} bytes");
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
        validate_query_run_envelope_v1(
            &envelope,
            &declaration,
            "parquet.query.default",
            "parquet.query",
            "worker-default",
            "epoch-1",
            &TARGET,
        )
        .unwrap();

        envelope.evidence.clear();
        assert_eq!(
            validate_query_run_envelope_v1(
                &envelope,
                &declaration,
                "parquet.query.default",
                "parquet.query",
                "worker-default",
                "epoch-1",
                &TARGET,
            )
            .unwrap_err()
            .code,
            QueryContractErrorCodeV1::InvalidRunEnvelope
        );
    }
}
