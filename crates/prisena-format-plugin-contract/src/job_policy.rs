use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    Sha256Digest, digest_bytes,
    grpc_wire::{PolicyValue, policy_value},
};

pub const WORKER_JOB_SETTINGS_CATALOG_SCHEMA_V1: &str = "prisena-worker-job-settings-catalog-v1";
pub const WORKER_JOB_POLICY_SCHEMA_V1: &str = "prisena-worker-job-policy-v1";
pub const WORKER_JOB_POLICY_CATALOG_SCHEMA_V1: &str = "prisena-worker-job-policy-catalog-v1";
pub const WORKER_JOB_SETTING_COUNT: usize = 24;

pub const MIB: u64 = 1024 * 1024;

pub const DEFAULT_OPEN_CONCURRENCY: u64 = 2;
pub const DEFAULT_QUERY_CONCURRENCY: u64 = 1;
pub const DEFAULT_GENERATE_CONCURRENCY: u64 = 1;
pub const DEFAULT_LIVE_READ_CONCURRENCY: u64 = 2;
pub const DEFAULT_QUEUED_JOBS: u64 = 64;
pub const DEFAULT_QUEUED_JOBS_PER_WINDOW: u64 = 32;
pub const DEFAULT_QUEUED_PARAMETERS_MIB: u64 = 64;
pub const DEFAULT_CONTROL_TIMEOUT_SECONDS: u64 = 5;
pub const DEFAULT_TRANSFER_TIMEOUT_SECONDS: u64 = 30;
pub const DEFAULT_CREDENTIAL_WAIT_SECONDS: u64 = 15;
pub const DEFAULT_CANCEL_DRAIN_SECONDS: u64 = 30;
pub const DEFAULT_QUERY_EXECUTION_SECONDS: Option<u64> = None;
pub const DEFAULT_GENERATE_EXECUTION_SECONDS: Option<u64> = None;
pub const DEFAULT_RESULT_ROWS: u64 = 500;
pub const DEFAULT_RESULT_BATCH_SUMMARIES: u64 = 64;
pub const DEFAULT_RESULT_CELL_CHARACTERS: u64 = 4_096;
pub const DEFAULT_RESULT_PAYLOAD_MIB: u64 = 8;
pub const DEFAULT_UNCLAIMED_RESULT_SECONDS: u64 = 600;
pub const DEFAULT_UNCLAIMED_RESULTS: u64 = 64;
pub const DEFAULT_UNCLAIMED_RESULT_MIB: u64 = 64;
/// "Metrics budget for one Run" (ADR-0181 decision 4): the non-plan bytes of
/// one Query Run's evidence segment, frozen with the Job.
pub const DEFAULT_RUN_METRICS_MIB: u64 = 64;
pub const MIN_RUN_METRICS_MIB: u64 = 16;
pub const MAX_RUN_METRICS_MIB: u64 = 512;
/// "Staged evidence" (ADR-0181 decision 4, ADR-0183): every byte of the
/// evidence segments one Worker holds while they wait to be fetched, never
/// passed. Checked when a Run's segment is sealed, never at submission; at
/// least the per-Run budget plus [`STAGED_EVIDENCE_HEADROOM_MIB`].
pub const DEFAULT_STAGED_EVIDENCE_MIB: u64 = 256;
pub const MIN_STAGED_EVIDENCE_MIB: u64 = 64;
pub const MAX_STAGED_EVIDENCE_MIB: u64 = 2_048;
/// What "Staged evidence" keeps beside one Run's full metrics budget
/// (ADR-0183): the plan phases of one segment, held together to 16 MiB, so
/// a single Run at its full budget always fits an empty pool. The margin of
/// the `run-metrics-fit-staged-evidence` constraint.
pub const STAGED_EVIDENCE_HEADROOM_MIB: u64 = 16;

pub const MIN_CONTROL_TIMEOUT_SECONDS: u64 = 1;
pub const MAX_CONTROL_TIMEOUT_SECONDS: u64 = 60;
pub const MIN_TRANSFER_TIMEOUT_SECONDS: u64 = 1;
pub const MAX_TRANSFER_TIMEOUT_SECONDS: u64 = 300;
pub const MIN_CANCEL_DRAIN_SECONDS: u64 = 1;
pub const MAX_CANCEL_DRAIN_SECONDS: u64 = 300;

pub const DEFAULT_SESSION_RETAINED_MIB: u64 = 256;
pub const DEFAULT_PROCESS_RETAINED_MIB: u64 = 1_024;
pub const DEFAULT_PROCESS_SESSIONS: u64 = 32;
pub const DEFAULT_OPEN_DEADLINE_SECONDS: u64 = 60;
pub const DEFAULT_EVIDENCE_WINDOW_ROWS: u64 = 50;
pub const MIN_SESSION_RETAINED_MIB: u64 = 192;
pub const MAX_SESSION_RETAINED_MIB: u64 = 512;
pub const MIN_PROCESS_RETAINED_MIB: u64 = 192;
pub const MAX_PROCESS_RETAINED_MIB: u64 = 4_096;
pub const MIN_PROCESS_SESSIONS: u64 = 1;
pub const MAX_PROCESS_SESSIONS: u64 = 64;
pub const MIN_OPEN_DEADLINE_SECONDS: u64 = 25;
pub const MAX_OPEN_DEADLINE_SECONDS: u64 = 120;
pub const MIN_EVIDENCE_WINDOW_ROWS: u64 = 10;
pub const MAX_EVIDENCE_WINDOW_ROWS: u64 = 500;

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum WorkerJobSettingEffectV1 {
    NextJob,
    NextAdmission,
    NextCall,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum WorkerJobSettingUnitV1 {
    Count,
    Mib,
    Seconds,
    Rows,
    Characters,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum WorkerJobSettingKindV1 {
    UnsignedInteger,
    OptionalUnsignedInteger,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum WorkerJobSettingScopeV1 {
    OpenJobs,
    QueryJobs,
    GenerateJobs,
    LiveReadJobs,
    AllJobs,
    WorkerAdmission,
    ControlCalls,
    BulkCalls,
}

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum WorkerJobSettingConstraintKindV1 {
    LessThanOrEqual,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerJobSettingConstraintV1 {
    pub id: String,
    pub kind: WorkerJobSettingConstraintKindV1,
    pub left_key: String,
    pub right_key: String,
    /// How far `rightKey` must exceed `leftKey`, in their shared unit: the
    /// constraint holds when `leftKey + margin ≤ rightKey`, and 0 is a plain
    /// `≤` (ADR-0183).
    pub margin: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerJobSettingDeclarationV1 {
    pub key: String,
    pub kind: WorkerJobSettingKindV1,
    pub unit: WorkerJobSettingUnitV1,
    pub effect: WorkerJobSettingEffectV1,
    pub scopes: Vec<WorkerJobSettingScopeV1>,
    #[schemars(default)]
    pub default: Option<u64>,
    pub minimum: u64,
    pub maximum: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerJobSettingsCatalogV1 {
    pub schema_version: String,
    pub settings: Vec<WorkerJobSettingDeclarationV1>,
    pub constraints: Vec<WorkerJobSettingConstraintV1>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerJobPolicyCatalogV1 {
    pub schema_version: String,
    pub worker_jobs: WorkerJobSettingsCatalogV1,
    pub open_read: Vec<WorkerJobSettingDeclarationV1>,
    pub constraints: Vec<WorkerJobSettingConstraintV1>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerJobSettingsV1 {
    pub open_concurrency: u64,
    pub query_concurrency: u64,
    #[serde(default)]
    #[schemars(default)]
    pub query_memory_mib: Option<u64>,
    #[serde(default)]
    #[schemars(default)]
    pub query_execution_units: Option<u64>,
    pub generate_concurrency: u64,
    pub live_read_concurrency: u64,
    pub queued_jobs: u64,
    pub queued_jobs_per_window: u64,
    pub queued_parameters_mib: u64,
    pub control_timeout_seconds: u64,
    pub transfer_timeout_seconds: u64,
    pub credential_wait_seconds: u64,
    pub cancel_drain_seconds: u64,
    #[schemars(default)]
    pub query_execution_seconds: Option<u64>,
    #[schemars(default)]
    pub generate_execution_seconds: Option<u64>,
    pub result_rows: u64,
    pub result_batch_summaries: u64,
    pub result_cell_characters: u64,
    pub result_payload_mib: u64,
    pub unclaimed_result_seconds: u64,
    pub unclaimed_results: u64,
    pub unclaimed_result_mib: u64,
    pub run_metrics_mib: u64,
    pub staged_evidence_mib: u64,
}

impl Default for WorkerJobSettingsV1 {
    fn default() -> Self {
        Self {
            open_concurrency: DEFAULT_OPEN_CONCURRENCY,
            query_concurrency: DEFAULT_QUERY_CONCURRENCY,
            query_memory_mib: None,
            query_execution_units: None,
            generate_concurrency: DEFAULT_GENERATE_CONCURRENCY,
            live_read_concurrency: DEFAULT_LIVE_READ_CONCURRENCY,
            queued_jobs: DEFAULT_QUEUED_JOBS,
            queued_jobs_per_window: DEFAULT_QUEUED_JOBS_PER_WINDOW,
            queued_parameters_mib: DEFAULT_QUEUED_PARAMETERS_MIB,
            control_timeout_seconds: DEFAULT_CONTROL_TIMEOUT_SECONDS,
            transfer_timeout_seconds: DEFAULT_TRANSFER_TIMEOUT_SECONDS,
            credential_wait_seconds: DEFAULT_CREDENTIAL_WAIT_SECONDS,
            cancel_drain_seconds: DEFAULT_CANCEL_DRAIN_SECONDS,
            query_execution_seconds: DEFAULT_QUERY_EXECUTION_SECONDS,
            generate_execution_seconds: DEFAULT_GENERATE_EXECUTION_SECONDS,
            result_rows: DEFAULT_RESULT_ROWS,
            result_batch_summaries: DEFAULT_RESULT_BATCH_SUMMARIES,
            result_cell_characters: DEFAULT_RESULT_CELL_CHARACTERS,
            result_payload_mib: DEFAULT_RESULT_PAYLOAD_MIB,
            unclaimed_result_seconds: DEFAULT_UNCLAIMED_RESULT_SECONDS,
            unclaimed_results: DEFAULT_UNCLAIMED_RESULTS,
            unclaimed_result_mib: DEFAULT_UNCLAIMED_RESULT_MIB,
            run_metrics_mib: DEFAULT_RUN_METRICS_MIB,
            staged_evidence_mib: DEFAULT_STAGED_EVIDENCE_MIB,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerAdmissionPolicyV1 {
    pub open_concurrency: u64,
    pub query_concurrency: u64,
    pub generate_concurrency: u64,
    pub live_read_concurrency: u64,
    pub queued_jobs: u64,
    pub queued_jobs_per_window: u64,
    pub queued_parameters_mib: u64,
    pub unclaimed_results: u64,
    pub unclaimed_result_mib: u64,
    pub staged_evidence_mib: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerOpenReadPolicyV1 {
    pub session_retained_mib: u64,
    pub process_retained_mib: u64,
    pub process_sessions: u64,
    pub open_deadline_seconds: u64,
    pub evidence_window_rows: u64,
}

impl Default for WorkerOpenReadPolicyV1 {
    fn default() -> Self {
        Self {
            session_retained_mib: DEFAULT_SESSION_RETAINED_MIB,
            process_retained_mib: DEFAULT_PROCESS_RETAINED_MIB,
            process_sessions: DEFAULT_PROCESS_SESSIONS,
            open_deadline_seconds: DEFAULT_OPEN_DEADLINE_SECONDS,
            evidence_window_rows: DEFAULT_EVIDENCE_WINDOW_ROWS,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerJobPolicyV1 {
    pub credential_wait_seconds: u64,
    pub cancel_drain_seconds: u64,
    #[schemars(default)]
    pub query_execution_seconds: Option<u64>,
    #[schemars(default)]
    pub generate_execution_seconds: Option<u64>,
    pub result_rows: u64,
    pub result_batch_summaries: u64,
    pub result_cell_characters: u64,
    pub result_payload_mib: u64,
    pub unclaimed_result_seconds: u64,
    /// The Run's evidence budget (ADR-0181 decision 4), restated in its Run
    /// envelope. Present in every Job's policy; only Query Runs read it.
    pub run_metrics_mib: u64,
    pub open_read: WorkerOpenReadPolicyV1,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkerCallPolicyV1 {
    pub control_timeout_seconds: u64,
    pub transfer_timeout_seconds: u64,
}

impl Default for WorkerJobPolicyV1 {
    fn default() -> Self {
        WorkerJobSettingsV1::default().job_policy(WorkerOpenReadPolicyV1::default())
    }
}

impl WorkerJobSettingsV1 {
    pub const fn admission_policy(self) -> WorkerAdmissionPolicyV1 {
        WorkerAdmissionPolicyV1 {
            open_concurrency: self.open_concurrency,
            query_concurrency: self.query_concurrency,
            generate_concurrency: self.generate_concurrency,
            live_read_concurrency: self.live_read_concurrency,
            queued_jobs: self.queued_jobs,
            queued_jobs_per_window: self.queued_jobs_per_window,
            queued_parameters_mib: self.queued_parameters_mib,
            unclaimed_results: self.unclaimed_results,
            unclaimed_result_mib: self.unclaimed_result_mib,
            staged_evidence_mib: self.staged_evidence_mib,
        }
    }

    pub const fn job_policy(self, open_read: WorkerOpenReadPolicyV1) -> WorkerJobPolicyV1 {
        WorkerJobPolicyV1 {
            credential_wait_seconds: self.credential_wait_seconds,
            cancel_drain_seconds: self.cancel_drain_seconds,
            query_execution_seconds: self.query_execution_seconds,
            generate_execution_seconds: self.generate_execution_seconds,
            result_rows: self.result_rows,
            result_batch_summaries: self.result_batch_summaries,
            result_cell_characters: self.result_cell_characters,
            result_payload_mib: self.result_payload_mib,
            unclaimed_result_seconds: self.unclaimed_result_seconds,
            run_metrics_mib: self.run_metrics_mib,
            open_read,
        }
    }

    pub const fn call_policy(self) -> WorkerCallPolicyV1 {
        WorkerCallPolicyV1 {
            control_timeout_seconds: self.control_timeout_seconds,
            transfer_timeout_seconds: self.transfer_timeout_seconds,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerJobSettingsErrorCodeV1 {
    InvalidCatalog,
    MissingValue,
    DuplicateValue,
    UnknownValue,
    TypeMismatch,
    OutOfRange,
    Incoherent,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerJobSettingsErrorV1 {
    pub code: WorkerJobSettingsErrorCodeV1,
    pub field: String,
}

impl WorkerJobSettingsErrorV1 {
    fn new(code: WorkerJobSettingsErrorCodeV1, field: impl Into<String>) -> Self {
        Self {
            code,
            field: field.into(),
        }
    }
}

pub fn managed_worker_job_settings_catalog_v1() -> WorkerJobSettingsCatalogV1 {
    use WorkerJobSettingEffectV1::{NextAdmission, NextCall, NextJob};
    use WorkerJobSettingKindV1::{OptionalUnsignedInteger, UnsignedInteger};
    use WorkerJobSettingScopeV1::{
        AllJobs, BulkCalls, ControlCalls, GenerateJobs, LiveReadJobs, OpenJobs, QueryJobs,
        WorkerAdmission,
    };
    use WorkerJobSettingUnitV1::{Characters, Count, Mib, Rows, Seconds};

    macro_rules! required {
        ($key:literal, $unit:ident, $effect:ident, $scopes:expr, $default:expr, $min:expr, $max:expr) => {
            WorkerJobSettingDeclarationV1 {
                key: $key.into(),
                kind: UnsignedInteger,
                unit: $unit,
                effect: $effect,
                scopes: $scopes,
                default: Some($default),
                minimum: $min,
                maximum: $max,
            }
        };
    }
    macro_rules! optional {
        ($key:literal, $unit:ident, $effect:ident, $scopes:expr, $min:expr, $max:expr) => {
            WorkerJobSettingDeclarationV1 {
                key: $key.into(),
                kind: OptionalUnsignedInteger,
                unit: $unit,
                effect: $effect,
                scopes: $scopes,
                default: None,
                minimum: $min,
                maximum: $max,
            }
        };
    }
    WorkerJobSettingsCatalogV1 {
        schema_version: WORKER_JOB_SETTINGS_CATALOG_SCHEMA_V1.into(),
        settings: vec![
            required!(
                "cancelDrainSeconds",
                Seconds,
                NextJob,
                vec![AllJobs],
                30,
                MIN_CANCEL_DRAIN_SECONDS,
                MAX_CANCEL_DRAIN_SECONDS
            ),
            required!(
                "controlTimeoutSeconds",
                Seconds,
                NextCall,
                vec![ControlCalls],
                5,
                MIN_CONTROL_TIMEOUT_SECONDS,
                MAX_CONTROL_TIMEOUT_SECONDS
            ),
            required!(
                "credentialWaitSeconds",
                Seconds,
                NextJob,
                vec![AllJobs],
                15,
                1,
                300
            ),
            required!(
                "generateConcurrency",
                Count,
                NextAdmission,
                vec![GenerateJobs],
                1,
                1,
                8
            ),
            optional!(
                "generateExecutionSeconds",
                Seconds,
                NextJob,
                vec![GenerateJobs],
                1,
                86_400
            ),
            required!(
                "liveReadConcurrency",
                Count,
                NextAdmission,
                vec![LiveReadJobs],
                2,
                1,
                32
            ),
            required!(
                "openConcurrency",
                Count,
                NextAdmission,
                vec![OpenJobs],
                2,
                1,
                16
            ),
            required!(
                "queryConcurrency",
                Count,
                NextAdmission,
                vec![QueryJobs],
                1,
                1,
                16
            ),
            optional!(
                "queryExecutionSeconds",
                Seconds,
                NextJob,
                vec![QueryJobs],
                1,
                86_400
            ),
            optional!(
                "queryExecutionUnits",
                Count,
                NextAdmission,
                vec![QueryJobs],
                1,
                256
            ),
            optional!(
                "queryMemoryMib",
                Mib,
                NextAdmission,
                vec![QueryJobs],
                256,
                65_536
            ),
            required!(
                "queuedJobs",
                Count,
                NextAdmission,
                vec![WorkerAdmission],
                64,
                1,
                1_024
            ),
            required!(
                "queuedJobsPerWindow",
                Count,
                NextAdmission,
                vec![WorkerAdmission],
                32,
                1,
                1_024
            ),
            required!(
                "queuedParametersMib",
                Mib,
                NextAdmission,
                vec![WorkerAdmission],
                64,
                1,
                512
            ),
            required!(
                "resultBatchSummaries",
                Count,
                NextJob,
                vec![QueryJobs],
                64,
                1,
                4_096
            ),
            required!(
                "resultCellCharacters",
                Characters,
                NextJob,
                vec![QueryJobs],
                4_096,
                64,
                65_536
            ),
            required!("resultPayloadMib", Mib, NextJob, vec![AllJobs], 8, 1, 64),
            required!(
                "resultRows",
                Rows,
                NextJob,
                vec![QueryJobs],
                500,
                1,
                100_000
            ),
            required!(
                "runMetricsMib",
                Mib,
                NextJob,
                vec![QueryJobs],
                DEFAULT_RUN_METRICS_MIB,
                MIN_RUN_METRICS_MIB,
                MAX_RUN_METRICS_MIB
            ),
            required!(
                "stagedEvidenceMib",
                Mib,
                NextAdmission,
                vec![QueryJobs],
                DEFAULT_STAGED_EVIDENCE_MIB,
                MIN_STAGED_EVIDENCE_MIB,
                MAX_STAGED_EVIDENCE_MIB
            ),
            required!(
                "transferTimeoutSeconds",
                Seconds,
                NextCall,
                vec![BulkCalls],
                30,
                MIN_TRANSFER_TIMEOUT_SECONDS,
                MAX_TRANSFER_TIMEOUT_SECONDS
            ),
            required!(
                "unclaimedResultMib",
                Mib,
                NextAdmission,
                vec![WorkerAdmission],
                64,
                1,
                1_024
            ),
            required!(
                "unclaimedResultSeconds",
                Seconds,
                NextJob,
                vec![AllJobs],
                600,
                5,
                86_400
            ),
            required!(
                "unclaimedResults",
                Count,
                NextAdmission,
                vec![WorkerAdmission],
                64,
                1,
                1_024
            ),
        ],
        constraints: vec![
            WorkerJobSettingConstraintV1 {
                id: "queued-jobs-per-window-not-greater-than-worker".into(),
                kind: WorkerJobSettingConstraintKindV1::LessThanOrEqual,
                left_key: "queuedJobsPerWindow".into(),
                right_key: "queuedJobs".into(),
                margin: 0,
            },
            WorkerJobSettingConstraintV1 {
                id: "result-payload-fits-unclaimed-pool".into(),
                kind: WorkerJobSettingConstraintKindV1::LessThanOrEqual,
                left_key: "resultPayloadMib".into(),
                right_key: "unclaimedResultMib".into(),
                margin: 0,
            },
            WorkerJobSettingConstraintV1 {
                id: "run-metrics-fit-staged-evidence".into(),
                kind: WorkerJobSettingConstraintKindV1::LessThanOrEqual,
                left_key: "runMetricsMib".into(),
                right_key: "stagedEvidenceMib".into(),
                margin: STAGED_EVIDENCE_HEADROOM_MIB,
            },
        ],
    }
}

pub fn managed_worker_job_policy_catalog_v1() -> WorkerJobPolicyCatalogV1 {
    use WorkerJobSettingEffectV1::NextJob;
    use WorkerJobSettingKindV1::UnsignedInteger;
    use WorkerJobSettingScopeV1::{LiveReadJobs, OpenJobs};
    use WorkerJobSettingUnitV1::{Count, Mib, Rows, Seconds};

    let declaration =
        |key: &str, unit, scopes, default, minimum, maximum| WorkerJobSettingDeclarationV1 {
            key: key.into(),
            kind: UnsignedInteger,
            unit,
            effect: NextJob,
            scopes,
            default: Some(default),
            minimum,
            maximum,
        };
    WorkerJobPolicyCatalogV1 {
        schema_version: WORKER_JOB_POLICY_CATALOG_SCHEMA_V1.into(),
        worker_jobs: managed_worker_job_settings_catalog_v1(),
        open_read: vec![
            declaration(
                "evidence.windowRows",
                Rows,
                vec![OpenJobs, LiveReadJobs],
                DEFAULT_EVIDENCE_WINDOW_ROWS,
                MIN_EVIDENCE_WINDOW_ROWS,
                MAX_EVIDENCE_WINDOW_ROWS,
            ),
            declaration(
                "openBudget.openDeadlineSeconds",
                Seconds,
                vec![OpenJobs],
                DEFAULT_OPEN_DEADLINE_SECONDS,
                MIN_OPEN_DEADLINE_SECONDS,
                MAX_OPEN_DEADLINE_SECONDS,
            ),
            declaration(
                "openBudget.processRetainedMib",
                Mib,
                vec![OpenJobs],
                DEFAULT_PROCESS_RETAINED_MIB,
                MIN_PROCESS_RETAINED_MIB,
                MAX_PROCESS_RETAINED_MIB,
            ),
            declaration(
                "openBudget.processSessions",
                Count,
                vec![OpenJobs],
                DEFAULT_PROCESS_SESSIONS,
                MIN_PROCESS_SESSIONS,
                MAX_PROCESS_SESSIONS,
            ),
            declaration(
                "openBudget.sessionRetainedMib",
                Mib,
                vec![OpenJobs],
                DEFAULT_SESSION_RETAINED_MIB,
                MIN_SESSION_RETAINED_MIB,
                MAX_SESSION_RETAINED_MIB,
            ),
        ],
        constraints: vec![WorkerJobSettingConstraintV1 {
            id: "session-retention-fits-process-pool".into(),
            kind: WorkerJobSettingConstraintKindV1::LessThanOrEqual,
            left_key: "openBudget.sessionRetainedMib".into(),
            right_key: "openBudget.processRetainedMib".into(),
            margin: 0,
        }],
    }
}

pub fn worker_job_settings_catalog_sha256_v1() -> Sha256Digest {
    digest_bytes(
        &serde_json::to_vec(&managed_worker_job_settings_catalog_v1())
            .expect("managed Worker Job settings catalog is serializable"),
    )
}

pub fn worker_job_policy_schema_sha256_v1() -> Sha256Digest {
    digest_bytes(
        &serde_json::to_vec(&managed_worker_job_policy_catalog_v1())
            .expect("managed Worker Job policy catalog is serializable"),
    )
}

pub fn validate_worker_job_settings_v1(
    settings: &WorkerJobSettingsV1,
) -> Result<(), WorkerJobSettingsErrorV1> {
    let values = settings_values(settings);
    let catalog = managed_worker_job_settings_catalog_v1();
    for declaration in &catalog.settings {
        let value = values
            .get(declaration.key.as_str())
            .copied()
            .ok_or_else(|| {
                WorkerJobSettingsErrorV1::new(
                    WorkerJobSettingsErrorCodeV1::MissingValue,
                    &declaration.key,
                )
            })?;
        if let Some(value) = value
            && !(declaration.minimum..=declaration.maximum).contains(&value)
        {
            return Err(WorkerJobSettingsErrorV1::new(
                WorkerJobSettingsErrorCodeV1::OutOfRange,
                &declaration.key,
            ));
        }
        if value.is_none() && declaration.kind != WorkerJobSettingKindV1::OptionalUnsignedInteger {
            return Err(WorkerJobSettingsErrorV1::new(
                WorkerJobSettingsErrorCodeV1::TypeMismatch,
                &declaration.key,
            ));
        }
    }
    if settings.queued_jobs_per_window > settings.queued_jobs {
        return Err(WorkerJobSettingsErrorV1::new(
            WorkerJobSettingsErrorCodeV1::Incoherent,
            "queuedJobsPerWindow",
        ));
    }
    if settings.result_payload_mib > settings.unclaimed_result_mib {
        return Err(WorkerJobSettingsErrorV1::new(
            WorkerJobSettingsErrorCodeV1::Incoherent,
            "unclaimedResultMib",
        ));
    }
    // A single Run at its full metrics budget always fits an empty staged
    // pool beside its plan phases (ADR-0183).
    if settings
        .run_metrics_mib
        .saturating_add(STAGED_EVIDENCE_HEADROOM_MIB)
        > settings.staged_evidence_mib
    {
        return Err(WorkerJobSettingsErrorV1::new(
            WorkerJobSettingsErrorCodeV1::Incoherent,
            "stagedEvidenceMib",
        ));
    }
    Ok(())
}

pub fn validate_worker_job_policy_v1(
    policy: WorkerJobPolicyV1,
) -> Result<(), WorkerJobSettingsErrorV1> {
    validate_worker_open_read_policy_v1(policy.open_read)?;
    let settings = WorkerJobSettingsV1 {
        credential_wait_seconds: policy.credential_wait_seconds,
        cancel_drain_seconds: policy.cancel_drain_seconds,
        query_execution_seconds: policy.query_execution_seconds,
        generate_execution_seconds: policy.generate_execution_seconds,
        result_rows: policy.result_rows,
        result_batch_summaries: policy.result_batch_summaries,
        result_cell_characters: policy.result_cell_characters,
        result_payload_mib: policy.result_payload_mib,
        unclaimed_result_seconds: policy.unclaimed_result_seconds,
        run_metrics_mib: policy.run_metrics_mib,
        // A Job policy holds no Worker admission state. Its per-Run budget is
        // checked against the widest staged pool, so a Job frozen at any
        // admitted budget validates whatever pool the Worker holds now.
        staged_evidence_mib: MAX_STAGED_EVIDENCE_MIB,
        ..WorkerJobSettingsV1::default()
    };
    validate_worker_job_settings_v1(&settings)
}

pub fn validate_worker_open_read_policy_v1(
    policy: WorkerOpenReadPolicyV1,
) -> Result<(), WorkerJobSettingsErrorV1> {
    for (field, value, minimum, maximum) in [
        (
            "openBudget.sessionRetainedMib",
            policy.session_retained_mib,
            MIN_SESSION_RETAINED_MIB,
            MAX_SESSION_RETAINED_MIB,
        ),
        (
            "openBudget.processRetainedMib",
            policy.process_retained_mib,
            MIN_PROCESS_RETAINED_MIB,
            MAX_PROCESS_RETAINED_MIB,
        ),
        (
            "openBudget.processSessions",
            policy.process_sessions,
            MIN_PROCESS_SESSIONS,
            MAX_PROCESS_SESSIONS,
        ),
        (
            "openBudget.openDeadlineSeconds",
            policy.open_deadline_seconds,
            MIN_OPEN_DEADLINE_SECONDS,
            MAX_OPEN_DEADLINE_SECONDS,
        ),
        (
            "evidence.windowRows",
            policy.evidence_window_rows,
            MIN_EVIDENCE_WINDOW_ROWS,
            MAX_EVIDENCE_WINDOW_ROWS,
        ),
    ] {
        if !(minimum..=maximum).contains(&value) {
            return Err(WorkerJobSettingsErrorV1::new(
                WorkerJobSettingsErrorCodeV1::OutOfRange,
                field,
            ));
        }
    }
    if policy.session_retained_mib > policy.process_retained_mib {
        return Err(WorkerJobSettingsErrorV1::new(
            WorkerJobSettingsErrorCodeV1::Incoherent,
            "openBudget.processRetainedMib",
        ));
    }
    Ok(())
}

pub fn validate_worker_call_policy_v1(
    policy: WorkerCallPolicyV1,
) -> Result<(), WorkerJobSettingsErrorV1> {
    if !(MIN_CONTROL_TIMEOUT_SECONDS..=MAX_CONTROL_TIMEOUT_SECONDS)
        .contains(&policy.control_timeout_seconds)
    {
        return Err(WorkerJobSettingsErrorV1::new(
            WorkerJobSettingsErrorCodeV1::OutOfRange,
            "controlTimeoutSeconds",
        ));
    }
    if !(MIN_TRANSFER_TIMEOUT_SECONDS..=MAX_TRANSFER_TIMEOUT_SECONDS)
        .contains(&policy.transfer_timeout_seconds)
    {
        return Err(WorkerJobSettingsErrorV1::new(
            WorkerJobSettingsErrorCodeV1::OutOfRange,
            "transferTimeoutSeconds",
        ));
    }
    Ok(())
}

pub fn encode_worker_admission_policy_v1(policy: WorkerAdmissionPolicyV1) -> Vec<PolicyValue> {
    [
        ("generateConcurrency", policy.generate_concurrency),
        ("liveReadConcurrency", policy.live_read_concurrency),
        ("openConcurrency", policy.open_concurrency),
        ("queryConcurrency", policy.query_concurrency),
        ("queuedJobs", policy.queued_jobs),
        ("queuedJobsPerWindow", policy.queued_jobs_per_window),
        ("queuedParametersMib", policy.queued_parameters_mib),
        ("stagedEvidenceMib", policy.staged_evidence_mib),
        ("unclaimedResultMib", policy.unclaimed_result_mib),
        ("unclaimedResults", policy.unclaimed_results),
    ]
    .into_iter()
    .map(|(key, value)| unsigned_value(key, value))
    .collect()
}

pub fn encode_worker_job_settings_v1(settings: &WorkerJobSettingsV1) -> Vec<PolicyValue> {
    settings_values(settings)
        .into_iter()
        .map(|(key, value)| optional_unsigned_value(key, value))
        .collect()
}

pub fn decode_worker_job_settings_v1(
    values: &[PolicyValue],
) -> Result<WorkerJobSettingsV1, WorkerJobSettingsErrorV1> {
    let catalog = managed_worker_job_settings_catalog_v1();
    let expected = catalog
        .settings
        .iter()
        .map(|setting| setting.key.as_str())
        .collect::<BTreeSet<_>>();
    let mut decoded = BTreeMap::new();
    for value in values {
        let key = value.key.as_deref().ok_or_else(|| {
            WorkerJobSettingsErrorV1::new(WorkerJobSettingsErrorCodeV1::MissingValue, "policy-key")
        })?;
        if !expected.contains(key) {
            return Err(WorkerJobSettingsErrorV1::new(
                WorkerJobSettingsErrorCodeV1::UnknownValue,
                key,
            ));
        }
        let decoded_value = match value.value.as_ref() {
            Some(policy_value::Value::UnsignedInteger(value)) => Some(*value),
            Some(policy_value::Value::Unset(true)) => None,
            _ => {
                return Err(WorkerJobSettingsErrorV1::new(
                    WorkerJobSettingsErrorCodeV1::TypeMismatch,
                    key,
                ));
            }
        };
        if decoded.insert(key, decoded_value).is_some() {
            return Err(WorkerJobSettingsErrorV1::new(
                WorkerJobSettingsErrorCodeV1::DuplicateValue,
                key,
            ));
        }
    }
    if decoded.len() != WORKER_JOB_SETTING_COUNT {
        return Err(WorkerJobSettingsErrorV1::new(
            WorkerJobSettingsErrorCodeV1::MissingValue,
            "workerJobs",
        ));
    }
    let required = |key: &str| {
        decoded.get(key).copied().flatten().ok_or_else(|| {
            WorkerJobSettingsErrorV1::new(WorkerJobSettingsErrorCodeV1::TypeMismatch, key)
        })
    };
    let settings = WorkerJobSettingsV1 {
        open_concurrency: required("openConcurrency")?,
        query_concurrency: required("queryConcurrency")?,
        generate_concurrency: required("generateConcurrency")?,
        live_read_concurrency: required("liveReadConcurrency")?,
        queued_jobs: required("queuedJobs")?,
        queued_jobs_per_window: required("queuedJobsPerWindow")?,
        queued_parameters_mib: required("queuedParametersMib")?,
        control_timeout_seconds: required("controlTimeoutSeconds")?,
        transfer_timeout_seconds: required("transferTimeoutSeconds")?,
        credential_wait_seconds: required("credentialWaitSeconds")?,
        cancel_drain_seconds: required("cancelDrainSeconds")?,
        query_memory_mib: decoded["queryMemoryMib"],
        query_execution_units: decoded["queryExecutionUnits"],
        query_execution_seconds: decoded["queryExecutionSeconds"],
        generate_execution_seconds: decoded["generateExecutionSeconds"],
        result_rows: required("resultRows")?,
        result_batch_summaries: required("resultBatchSummaries")?,
        result_cell_characters: required("resultCellCharacters")?,
        result_payload_mib: required("resultPayloadMib")?,
        unclaimed_result_seconds: required("unclaimedResultSeconds")?,
        unclaimed_results: required("unclaimedResults")?,
        unclaimed_result_mib: required("unclaimedResultMib")?,
        run_metrics_mib: required("runMetricsMib")?,
        staged_evidence_mib: required("stagedEvidenceMib")?,
    };
    validate_worker_job_settings_v1(&settings)?;
    Ok(settings)
}

pub fn worker_policy_revision_v1(document_revision: u64) -> String {
    format!("settings-{document_revision}")
}

pub fn parse_worker_policy_revision_v1(value: &str) -> Option<u64> {
    let revision = value.strip_prefix("settings-")?.parse().ok()?;
    (worker_policy_revision_v1(revision) == value).then_some(revision)
}

pub fn encode_worker_job_policy_v1(policy: WorkerJobPolicyV1) -> Vec<PolicyValue> {
    let mut values = vec![
        unsigned_value("cancelDrainSeconds", policy.cancel_drain_seconds),
        unsigned_value("credentialWaitSeconds", policy.credential_wait_seconds),
        unsigned_value("evidence.windowRows", policy.open_read.evidence_window_rows),
        optional_unsigned_value(
            "generateExecutionSeconds",
            policy.generate_execution_seconds,
        ),
        optional_unsigned_value("queryExecutionSeconds", policy.query_execution_seconds),
        unsigned_value(
            "openBudget.openDeadlineSeconds",
            policy.open_read.open_deadline_seconds,
        ),
        unsigned_value(
            "openBudget.processRetainedMib",
            policy.open_read.process_retained_mib,
        ),
        unsigned_value(
            "openBudget.processSessions",
            policy.open_read.process_sessions,
        ),
        unsigned_value(
            "openBudget.sessionRetainedMib",
            policy.open_read.session_retained_mib,
        ),
        unsigned_value("resultBatchSummaries", policy.result_batch_summaries),
        unsigned_value("resultCellCharacters", policy.result_cell_characters),
        unsigned_value("resultPayloadMib", policy.result_payload_mib),
        unsigned_value("resultRows", policy.result_rows),
        unsigned_value("runMetricsMib", policy.run_metrics_mib),
        unsigned_value("unclaimedResultSeconds", policy.unclaimed_result_seconds),
    ];
    values.sort_by(|left, right| left.key.cmp(&right.key));
    values
}

pub fn decode_worker_admission_policy_v1(
    values: &[PolicyValue],
) -> Result<WorkerAdmissionPolicyV1, WorkerJobSettingsErrorV1> {
    let values = decode_exact_unsigned(
        values,
        &[
            "generateConcurrency",
            "liveReadConcurrency",
            "openConcurrency",
            "queryConcurrency",
            "queuedJobs",
            "queuedJobsPerWindow",
            "queuedParametersMib",
            "stagedEvidenceMib",
            "unclaimedResultMib",
            "unclaimedResults",
        ],
    )?;
    Ok(WorkerAdmissionPolicyV1 {
        open_concurrency: values["openConcurrency"],
        query_concurrency: values["queryConcurrency"],
        generate_concurrency: values["generateConcurrency"],
        live_read_concurrency: values["liveReadConcurrency"],
        queued_jobs: values["queuedJobs"],
        queued_jobs_per_window: values["queuedJobsPerWindow"],
        queued_parameters_mib: values["queuedParametersMib"],
        unclaimed_results: values["unclaimedResults"],
        unclaimed_result_mib: values["unclaimedResultMib"],
        staged_evidence_mib: values["stagedEvidenceMib"],
    })
}

pub fn decode_worker_job_policy_v1(
    values: &[PolicyValue],
) -> Result<WorkerJobPolicyV1, WorkerJobSettingsErrorV1> {
    let expected = [
        "cancelDrainSeconds",
        "credentialWaitSeconds",
        "evidence.windowRows",
        "generateExecutionSeconds",
        "queryExecutionSeconds",
        "openBudget.openDeadlineSeconds",
        "openBudget.processRetainedMib",
        "openBudget.processSessions",
        "openBudget.sessionRetainedMib",
        "resultBatchSummaries",
        "resultCellCharacters",
        "resultPayloadMib",
        "resultRows",
        "runMetricsMib",
        "unclaimedResultSeconds",
    ];
    let mut decoded = BTreeMap::new();
    for value in values {
        let key = value.key.as_deref().ok_or_else(|| {
            WorkerJobSettingsErrorV1::new(WorkerJobSettingsErrorCodeV1::MissingValue, "policy-key")
        })?;
        if !expected.contains(&key) {
            return Err(WorkerJobSettingsErrorV1::new(
                WorkerJobSettingsErrorCodeV1::UnknownValue,
                key,
            ));
        }
        let decoded_value = match value.value.as_ref() {
            Some(policy_value::Value::UnsignedInteger(value)) => Some(*value),
            Some(policy_value::Value::Unset(true)) => None,
            _ => {
                return Err(WorkerJobSettingsErrorV1::new(
                    WorkerJobSettingsErrorCodeV1::TypeMismatch,
                    key,
                ));
            }
        };
        if decoded.insert(key, decoded_value).is_some() {
            return Err(WorkerJobSettingsErrorV1::new(
                WorkerJobSettingsErrorCodeV1::DuplicateValue,
                key,
            ));
        }
    }
    if decoded.len() != expected.len() {
        return Err(WorkerJobSettingsErrorV1::new(
            WorkerJobSettingsErrorCodeV1::MissingValue,
            "job-policy",
        ));
    }
    let required = |key: &str| {
        decoded.get(key).copied().flatten().ok_or_else(|| {
            WorkerJobSettingsErrorV1::new(WorkerJobSettingsErrorCodeV1::TypeMismatch, key)
        })
    };
    let policy = WorkerJobPolicyV1 {
        credential_wait_seconds: required("credentialWaitSeconds")?,
        cancel_drain_seconds: required("cancelDrainSeconds")?,
        query_execution_seconds: decoded["queryExecutionSeconds"],
        generate_execution_seconds: decoded["generateExecutionSeconds"],
        result_rows: required("resultRows")?,
        result_batch_summaries: required("resultBatchSummaries")?,
        result_cell_characters: required("resultCellCharacters")?,
        result_payload_mib: required("resultPayloadMib")?,
        unclaimed_result_seconds: required("unclaimedResultSeconds")?,
        run_metrics_mib: required("runMetricsMib")?,
        open_read: WorkerOpenReadPolicyV1 {
            session_retained_mib: required("openBudget.sessionRetainedMib")?,
            process_retained_mib: required("openBudget.processRetainedMib")?,
            process_sessions: required("openBudget.processSessions")?,
            open_deadline_seconds: required("openBudget.openDeadlineSeconds")?,
            evidence_window_rows: required("evidence.windowRows")?,
        },
    };
    validate_worker_job_policy_v1(policy)?;
    Ok(policy)
}

pub fn encode_worker_call_policy_v1(policy: WorkerCallPolicyV1) -> Vec<PolicyValue> {
    vec![
        unsigned_value("controlTimeoutSeconds", policy.control_timeout_seconds),
        unsigned_value("transferTimeoutSeconds", policy.transfer_timeout_seconds),
    ]
}

pub fn decode_worker_call_policy_v1(
    values: &[PolicyValue],
) -> Result<WorkerCallPolicyV1, WorkerJobSettingsErrorV1> {
    let values =
        decode_exact_unsigned(values, &["controlTimeoutSeconds", "transferTimeoutSeconds"])?;
    let policy = WorkerCallPolicyV1 {
        control_timeout_seconds: values["controlTimeoutSeconds"],
        transfer_timeout_seconds: values["transferTimeoutSeconds"],
    };
    validate_worker_call_policy_v1(policy)?;
    Ok(policy)
}

pub fn validate_worker_job_settings_catalog_v1(
    catalog: &WorkerJobSettingsCatalogV1,
) -> Result<(), WorkerJobSettingsErrorV1> {
    if catalog != &managed_worker_job_settings_catalog_v1() {
        Err(WorkerJobSettingsErrorV1::new(
            WorkerJobSettingsErrorCodeV1::InvalidCatalog,
            "workerJobs",
        ))
    } else {
        Ok(())
    }
}

fn settings_values(settings: &WorkerJobSettingsV1) -> BTreeMap<&'static str, Option<u64>> {
    BTreeMap::from([
        ("cancelDrainSeconds", Some(settings.cancel_drain_seconds)),
        (
            "controlTimeoutSeconds",
            Some(settings.control_timeout_seconds),
        ),
        (
            "credentialWaitSeconds",
            Some(settings.credential_wait_seconds),
        ),
        ("generateConcurrency", Some(settings.generate_concurrency)),
        (
            "generateExecutionSeconds",
            settings.generate_execution_seconds,
        ),
        ("liveReadConcurrency", Some(settings.live_read_concurrency)),
        ("openConcurrency", Some(settings.open_concurrency)),
        ("queryConcurrency", Some(settings.query_concurrency)),
        ("queryMemoryMib", settings.query_memory_mib),
        ("queryExecutionUnits", settings.query_execution_units),
        ("queryExecutionSeconds", settings.query_execution_seconds),
        ("queuedJobs", Some(settings.queued_jobs)),
        ("queuedJobsPerWindow", Some(settings.queued_jobs_per_window)),
        ("queuedParametersMib", Some(settings.queued_parameters_mib)),
        (
            "resultBatchSummaries",
            Some(settings.result_batch_summaries),
        ),
        (
            "resultCellCharacters",
            Some(settings.result_cell_characters),
        ),
        ("resultPayloadMib", Some(settings.result_payload_mib)),
        ("resultRows", Some(settings.result_rows)),
        ("runMetricsMib", Some(settings.run_metrics_mib)),
        ("stagedEvidenceMib", Some(settings.staged_evidence_mib)),
        (
            "transferTimeoutSeconds",
            Some(settings.transfer_timeout_seconds),
        ),
        ("unclaimedResultMib", Some(settings.unclaimed_result_mib)),
        (
            "unclaimedResultSeconds",
            Some(settings.unclaimed_result_seconds),
        ),
        ("unclaimedResults", Some(settings.unclaimed_results)),
    ])
}

#[cfg(test)]
fn set_worker_setting_value(settings: &mut WorkerJobSettingsV1, key: &str, value: Option<u64>) {
    let required = value.expect("non-null boundary value");
    match key {
        "openConcurrency" => settings.open_concurrency = required,
        "queryConcurrency" => settings.query_concurrency = required,
        "generateConcurrency" => settings.generate_concurrency = required,
        "liveReadConcurrency" => settings.live_read_concurrency = required,
        "queuedJobs" => settings.queued_jobs = required,
        "queuedJobsPerWindow" => settings.queued_jobs_per_window = required,
        "queuedParametersMib" => settings.queued_parameters_mib = required,
        "controlTimeoutSeconds" => settings.control_timeout_seconds = required,
        "transferTimeoutSeconds" => settings.transfer_timeout_seconds = required,
        "credentialWaitSeconds" => settings.credential_wait_seconds = required,
        "cancelDrainSeconds" => settings.cancel_drain_seconds = required,
        "queryMemoryMib" => settings.query_memory_mib = value,
        "queryExecutionUnits" => settings.query_execution_units = value,
        "queryExecutionSeconds" => settings.query_execution_seconds = value,
        "generateExecutionSeconds" => settings.generate_execution_seconds = value,
        "resultRows" => settings.result_rows = required,
        "resultBatchSummaries" => settings.result_batch_summaries = required,
        "resultCellCharacters" => settings.result_cell_characters = required,
        "resultPayloadMib" => settings.result_payload_mib = required,
        "unclaimedResultSeconds" => settings.unclaimed_result_seconds = required,
        "unclaimedResults" => settings.unclaimed_results = required,
        "unclaimedResultMib" => settings.unclaimed_result_mib = required,
        "runMetricsMib" => settings.run_metrics_mib = required,
        "stagedEvidenceMib" => settings.staged_evidence_mib = required,
        _ => panic!("unknown managed setting {key}"),
    }
}

fn decode_exact_unsigned(
    values: &[PolicyValue],
    expected: &[&str],
) -> Result<BTreeMap<String, u64>, WorkerJobSettingsErrorV1> {
    let mut decoded = BTreeMap::new();
    for value in values {
        let key = value.key.as_deref().ok_or_else(|| {
            WorkerJobSettingsErrorV1::new(WorkerJobSettingsErrorCodeV1::MissingValue, "policy-key")
        })?;
        if !expected.contains(&key) {
            return Err(WorkerJobSettingsErrorV1::new(
                WorkerJobSettingsErrorCodeV1::UnknownValue,
                key,
            ));
        }
        let Some(policy_value::Value::UnsignedInteger(unsigned)) = value.value.as_ref() else {
            return Err(WorkerJobSettingsErrorV1::new(
                WorkerJobSettingsErrorCodeV1::TypeMismatch,
                key,
            ));
        };
        if decoded.insert(key.to_owned(), *unsigned).is_some() {
            return Err(WorkerJobSettingsErrorV1::new(
                WorkerJobSettingsErrorCodeV1::DuplicateValue,
                key,
            ));
        }
    }
    if decoded.len() != expected.len() {
        return Err(WorkerJobSettingsErrorV1::new(
            WorkerJobSettingsErrorCodeV1::MissingValue,
            "admission-policy",
        ));
    }
    Ok(decoded)
}

fn unsigned_value(key: &str, value: u64) -> PolicyValue {
    PolicyValue {
        key: Some(key.into()),
        value: Some(policy_value::Value::UnsignedInteger(value)),
    }
}

fn optional_unsigned_value(key: &str, value: Option<u64>) -> PolicyValue {
    PolicyValue {
        key: Some(key.into()),
        value: Some(value.map_or(policy_value::Value::Unset(true), |value| {
            policy_value::Value::UnsignedInteger(value)
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_catalog_has_exact_twenty_four_sorted_settings_and_valid_defaults() {
        let catalog = managed_worker_job_settings_catalog_v1();
        validate_worker_job_settings_catalog_v1(&catalog).unwrap();
        assert_eq!(catalog.settings.len(), WORKER_JOB_SETTING_COUNT);
        assert_eq!(catalog.constraints.len(), 3);
        assert!(
            catalog
                .settings
                .windows(2)
                .all(|pair| pair[0].key < pair[1].key)
        );
        assert!(
            catalog
                .settings
                .iter()
                .all(|setting| !setting.scopes.is_empty())
        );
        validate_worker_job_settings_v1(&WorkerJobSettingsV1::default()).unwrap();
        assert!(
            WorkerJobSettingsV1::default()
                .query_execution_seconds
                .is_none()
        );
        assert!(
            WorkerJobSettingsV1::default()
                .generate_execution_seconds
                .is_none()
        );
    }

    #[test]
    fn query_resource_controls_are_query_scoped_without_hiding_persisted_policy() {
        let catalog = managed_worker_job_settings_catalog_v1();
        for key in ["queryExecutionUnits", "queryMemoryMib"] {
            let setting = catalog
                .settings
                .iter()
                .find(|setting| setting.key == key)
                .unwrap();
            assert_eq!(setting.scopes, vec![WorkerJobSettingScopeV1::QueryJobs]);
            assert_eq!(setting.effect, WorkerJobSettingEffectV1::NextAdmission);
        }
        let settings = WorkerJobSettingsV1 {
            query_execution_units: Some(4),
            query_memory_mib: Some(256),
            ..WorkerJobSettingsV1::default()
        };
        assert_eq!(
            decode_worker_job_settings_v1(&encode_worker_job_settings_v1(&settings)).unwrap(),
            settings
        );
        assert_eq!(catalog.settings.len(), 24);
    }

    #[test]
    fn ranges_and_cross_field_constraints_reject_without_clamping() {
        let settings = WorkerJobSettingsV1 {
            open_concurrency: 0,
            ..WorkerJobSettingsV1::default()
        };
        assert_eq!(
            validate_worker_job_settings_v1(&settings).unwrap_err().code,
            WorkerJobSettingsErrorCodeV1::OutOfRange
        );
        let settings = WorkerJobSettingsV1 {
            queued_jobs_per_window: DEFAULT_QUEUED_JOBS + 1,
            ..WorkerJobSettingsV1::default()
        };
        assert_eq!(
            validate_worker_job_settings_v1(&settings).unwrap_err().code,
            WorkerJobSettingsErrorCodeV1::Incoherent
        );
        let settings = WorkerJobSettingsV1 {
            unclaimed_result_mib: DEFAULT_RESULT_PAYLOAD_MIB - 1,
            ..WorkerJobSettingsV1::default()
        };
        assert_eq!(
            validate_worker_job_settings_v1(&settings).unwrap_err().code,
            WorkerJobSettingsErrorCodeV1::Incoherent
        );
        let settings = WorkerJobSettingsV1 {
            run_metrics_mib: 128,
            staged_evidence_mib: MIN_STAGED_EVIDENCE_MIB,
            ..WorkerJobSettingsV1::default()
        };
        assert_eq!(
            validate_worker_job_settings_v1(&settings).unwrap_err(),
            WorkerJobSettingsErrorV1::new(
                WorkerJobSettingsErrorCodeV1::Incoherent,
                "stagedEvidenceMib"
            )
        );
    }

    /// ADR-0183: the staged pool keeps the plan phases' 16 MiB beside one
    /// Run's full metrics budget, so a single Run at that budget always fits
    /// an empty pool; every other constraint stays a plain `≤`.
    #[test]
    fn staged_evidence_keeps_the_plan_phases_headroom_beside_one_runs_budget() {
        let catalog = managed_worker_job_settings_catalog_v1();
        let margins = catalog
            .constraints
            .iter()
            .map(|constraint| (constraint.id.as_str(), constraint.margin))
            .collect::<Vec<_>>();
        assert_eq!(
            margins,
            [
                ("queued-jobs-per-window-not-greater-than-worker", 0),
                ("result-payload-fits-unclaimed-pool", 0),
                (
                    "run-metrics-fit-staged-evidence",
                    STAGED_EVIDENCE_HEADROOM_MIB
                ),
            ]
        );
        assert_eq!(
            STAGED_EVIDENCE_HEADROOM_MIB * MIB,
            crate::MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES
        );
        assert!(
            managed_worker_job_policy_catalog_v1()
                .constraints
                .iter()
                .all(|constraint| constraint.margin == 0)
        );
        let pair = |run_metrics_mib, staged_evidence_mib| {
            validate_worker_job_settings_v1(&WorkerJobSettingsV1 {
                run_metrics_mib,
                staged_evidence_mib,
                ..WorkerJobSettingsV1::default()
            })
        };
        for (run_metrics_mib, staged_evidence_mib) in [
            (MIN_RUN_METRICS_MIB, MIN_STAGED_EVIDENCE_MIB),
            (48, MIN_STAGED_EVIDENCE_MIB),
            (DEFAULT_RUN_METRICS_MIB, DEFAULT_STAGED_EVIDENCE_MIB),
            (240, DEFAULT_STAGED_EVIDENCE_MIB),
            (MAX_RUN_METRICS_MIB, 528),
            (MAX_RUN_METRICS_MIB, MAX_STAGED_EVIDENCE_MIB),
        ] {
            pair(run_metrics_mib, staged_evidence_mib).unwrap_or_else(|error| {
                panic!("{run_metrics_mib}/{staged_evidence_mib} MiB: {error:?}")
            });
        }
        // The rule before ADR-0183 admitted every pair below but the last.
        for (run_metrics_mib, staged_evidence_mib) in [
            (49, MIN_STAGED_EVIDENCE_MIB),
            (DEFAULT_RUN_METRICS_MIB, MIN_STAGED_EVIDENCE_MIB),
            (DEFAULT_RUN_METRICS_MIB, 79),
            (241, DEFAULT_STAGED_EVIDENCE_MIB),
            (MAX_RUN_METRICS_MIB, 512),
            (MAX_RUN_METRICS_MIB, 527),
            (128, MIN_STAGED_EVIDENCE_MIB),
        ] {
            assert_eq!(
                pair(run_metrics_mib, staged_evidence_mib),
                Err(WorkerJobSettingsErrorV1::new(
                    WorkerJobSettingsErrorCodeV1::Incoherent,
                    "stagedEvidenceMib"
                )),
                "{run_metrics_mib}/{staged_evidence_mib} MiB"
            );
        }
    }

    /// A Job policy carries no staged pool, so a Job frozen at the widest
    /// per-Run budget validates although it exceeds the default pool.
    #[test]
    fn a_job_policy_at_the_widest_run_budget_validates_without_the_staged_pool() {
        let policy = WorkerJobPolicyV1 {
            run_metrics_mib: MAX_RUN_METRICS_MIB,
            ..WorkerJobPolicyV1::default()
        };
        const { assert!(MAX_RUN_METRICS_MIB > DEFAULT_STAGED_EVIDENCE_MIB) };
        validate_worker_job_policy_v1(policy).unwrap();
        assert_eq!(
            decode_worker_job_policy_v1(&encode_worker_job_policy_v1(policy)).unwrap(),
            policy
        );
        for run_metrics_mib in [MIN_RUN_METRICS_MIB - 1, MAX_RUN_METRICS_MIB + 1] {
            assert_eq!(
                validate_worker_job_policy_v1(WorkerJobPolicyV1 {
                    run_metrics_mib,
                    ..WorkerJobPolicyV1::default()
                })
                .unwrap_err()
                .code,
                WorkerJobSettingsErrorCodeV1::OutOfRange
            );
        }
    }

    #[test]
    fn every_catalog_boundary_is_enforced() {
        for declaration in managed_worker_job_settings_catalog_v1().settings {
            for boundary in [declaration.minimum, declaration.maximum] {
                let mut settings = WorkerJobSettingsV1::default();
                if declaration.key == "queuedJobs" {
                    settings.queued_jobs_per_window = boundary;
                }
                if declaration.key == "queuedJobsPerWindow" {
                    settings.queued_jobs = boundary;
                }
                if declaration.key == "unclaimedResultMib" {
                    settings.result_payload_mib = boundary.min(64);
                }
                if declaration.key == "runMetricsMib" {
                    settings.staged_evidence_mib =
                        (boundary + STAGED_EVIDENCE_HEADROOM_MIB).max(DEFAULT_STAGED_EVIDENCE_MIB);
                }
                if declaration.key == "stagedEvidenceMib" {
                    settings.run_metrics_mib =
                        (boundary - STAGED_EVIDENCE_HEADROOM_MIB).min(DEFAULT_RUN_METRICS_MIB);
                }
                set_worker_setting_value(&mut settings, &declaration.key, Some(boundary));
                validate_worker_job_settings_v1(&settings).unwrap_or_else(|error| {
                    panic!("{} boundary failed: {error:?}", declaration.key)
                });
            }
            let mut below = WorkerJobSettingsV1::default();
            set_worker_setting_value(&mut below, &declaration.key, Some(declaration.minimum - 1));
            assert_eq!(
                validate_worker_job_settings_v1(&below).unwrap_err().code,
                WorkerJobSettingsErrorCodeV1::OutOfRange,
                "{} minimum",
                declaration.key
            );
            let mut above = WorkerJobSettingsV1::default();
            set_worker_setting_value(&mut above, &declaration.key, Some(declaration.maximum + 1));
            assert_eq!(
                validate_worker_job_settings_v1(&above).unwrap_err().code,
                WorkerJobSettingsErrorCodeV1::OutOfRange,
                "{} maximum",
                declaration.key
            );
        }
    }

    #[test]
    fn wire_policy_values_are_exact_and_reject_unknown_or_missing_values() {
        let settings = WorkerJobSettingsV1::default();
        assert_eq!(
            decode_worker_job_settings_v1(&encode_worker_job_settings_v1(&settings)).unwrap(),
            settings
        );
        let admission = encode_worker_admission_policy_v1(settings.admission_policy());
        assert_eq!(
            decode_worker_admission_policy_v1(&admission).unwrap(),
            settings.admission_policy()
        );
        assert_eq!(parse_worker_policy_revision_v1("settings-42"), Some(42));
        assert_eq!(parse_worker_policy_revision_v1("settings-042"), None);
        assert_eq!(parse_worker_policy_revision_v1("policy-42"), None);
        let job_policy = settings.job_policy(WorkerOpenReadPolicyV1::default());
        let job = encode_worker_job_policy_v1(job_policy);
        assert_eq!(decode_worker_job_policy_v1(&job).unwrap(), job_policy);
        let mut missing = job.clone();
        missing.pop();
        assert_eq!(
            decode_worker_job_policy_v1(&missing).unwrap_err().code,
            WorkerJobSettingsErrorCodeV1::MissingValue
        );
        let mut unknown = job;
        unknown[0].key = Some("unknown".into());
        assert_eq!(
            decode_worker_job_policy_v1(&unknown).unwrap_err().code,
            WorkerJobSettingsErrorCodeV1::UnknownValue
        );
        let call = settings.call_policy();
        assert_eq!(
            decode_worker_call_policy_v1(&encode_worker_call_policy_v1(call)).unwrap(),
            call
        );
    }

    #[test]
    fn exact_catalog_identity_covers_scopes_constraints_and_open_read_policy() {
        let catalog = managed_worker_job_settings_catalog_v1();
        let digest = worker_job_policy_schema_sha256_v1();

        let mut changed = catalog.clone();
        changed.settings[0].scopes = vec![WorkerJobSettingScopeV1::ControlCalls];
        assert_eq!(
            validate_worker_job_settings_catalog_v1(&changed)
                .unwrap_err()
                .code,
            WorkerJobSettingsErrorCodeV1::InvalidCatalog
        );
        let mut changed = catalog.clone();
        changed.constraints.clear();
        assert!(validate_worker_job_settings_catalog_v1(&changed).is_err());
        let mut changed = catalog.clone();
        changed.constraints[2].margin = 0;
        assert!(validate_worker_job_settings_catalog_v1(&changed).is_err());
        assert_ne!(
            worker_job_settings_catalog_sha256_v1(),
            digest_bytes(&serde_json::to_vec(&changed).unwrap())
        );

        let mut policy_catalog = managed_worker_job_policy_catalog_v1();
        policy_catalog.open_read[0].maximum -= 1;
        assert_ne!(
            digest,
            digest_bytes(&serde_json::to_vec(&policy_catalog).unwrap())
        );
        let invalid = WorkerOpenReadPolicyV1 {
            session_retained_mib: MAX_SESSION_RETAINED_MIB,
            process_retained_mib: MIN_PROCESS_RETAINED_MIB,
            ..WorkerOpenReadPolicyV1::default()
        };
        assert_eq!(
            validate_worker_open_read_policy_v1(invalid)
                .unwrap_err()
                .code,
            WorkerJobSettingsErrorCodeV1::Incoherent
        );
    }
}
