use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use datafusion::arrow::array::{StringArray, UInt64Array};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::catalog::TableProvider;
use datafusion::datasource::MemTable;
use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_plugin_contract::{
    InspectionTargetKindV1, OperationAuthorityKindV1, OperationClassV1, OperationDeclarationV1,
    PlatformIdentity, QUERY_RUN_ENVELOPE_SCHEMA_V1, QueryEngineBindingV1, QueryEngineVersionV1,
    QueryEvidenceAvailabilityV1, QueryEvidenceBindingV1, QueryEvidenceDeclarationV1,
    QueryEvidenceKindV1, QueryEvidenceOutcomeV1, QueryExecutionLocusV1,
    QueryImplementationDeclarationV1, QueryProfileIdentityV1, QueryResultCoverageV1,
    QueryRunEnvelopeV1, QuerySettingDescriptorV1, QuerySourceBindingKindV1, QueryTargetBindingV1,
    QueryWorkerBindingV1, Sha256Digest, validate_query_settings_v1,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterReadPolicy, AdapterResult, JobExecutionContext,
    RetainedProjectionRequest,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::adapter::DefaultFormatAdapter;
use crate::catalog::{
    AdapterContribution, AdapterFunctionDeclaration, AdapterOperationDeclaration,
    InspectionTargetKind, OperationProfiles, PrivateProfileDeclaration, PrivateProfileKind,
};
use crate::query_engine::{DataFusionSettings, execute_query};
use prisena_query::ExecutionRetentionLimits;

const MIB: u64 = 1024 * 1024;
const MAX_TEST_STRUCTURE_ITEMS: u32 = 256;
const MAX_PROJECTION_ITEMS: usize = 64;

#[derive(Default)]
pub(crate) struct LifecycleTestAdapter {
    sessions: Mutex<BTreeMap<String, LifecycleSession>>,
}

struct LifecycleSession {
    window_id: String,
    revision: String,
    overview: String,
    structure: Vec<String>,
    outline: Vec<String>,
    retained_bytes: u64,
    projection_limit: usize,
    applied_policy: AppliedOpenBudget,
    provider: Arc<dyn TableProvider>,
}

impl DefaultFormatAdapter for LifecycleTestAdapter {
    fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
        let frontend_profile = profile(
            "frontend.parquet.lifecycle.v1",
            PrivateProfileKind::Frontend,
        );
        let editor_profile = profile("editor.datafusion.lifecycle.v1", PrivateProfileKind::Editor);
        let mut profiles = vec![frontend_profile.clone(), editor_profile.clone()];
        let operations = [
            operation(
                "lifecycle.open",
                "parquet.recognize",
                OperationClassV1::Open,
                &[],
                false,
                vec![
                    OperationAuthorityKindV1::LocalFileRead,
                    OperationAuthorityKindV1::RemoteRead,
                ],
                None,
                &mut profiles,
            ),
            operation(
                "lifecycle.query",
                "parquet.query",
                OperationClassV1::EngineExecution,
                &[],
                true,
                vec![OperationAuthorityKindV1::LocalFileRead],
                Some(editor_profile.profile_id.clone()),
                &mut profiles,
            ),
            operation(
                "lifecycle.project",
                "parquet.recognize",
                OperationClassV1::RetainedProjection,
                &["lifecycle.open"],
                false,
                Vec::new(),
                None,
                &mut profiles,
            ),
        ]
        .into_iter()
        .collect();
        AdapterContribution {
            adapter_id: "adapter.parquet.lifecycle-test.v1".into(),
            format_id: "parquet".into(),
            inspection_target_kinds: vec![InspectionTargetKind::ParquetFile],
            functions: vec![
                function("parquet.recognize", &[], &frontend_profile.profile_id),
                function("parquet.query", &[], &frontend_profile.profile_id),
            ],
            profiles,
            operations,
            production_ready: false,
        }
    }

    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key == "lifecycle.open" {
            let request: LifecycleRequest = serde_json::from_slice(&job.private_request)
                .map_err(|_| AdapterFailure::new("privateSchemaMismatch", "request"))?;
            return self.open(job, request, context);
        }
        if job.operation_key == "lifecycle.query" {
            let request: LifecycleQueryRequest = serde_json::from_slice(&job.private_request)
                .map_err(|_| AdapterFailure::new("privateSchemaMismatch", "query"))?;
            return self.query(job, request, context);
        }
        let request: LifecycleRequest = serde_json::from_slice(&job.private_request)
            .map_err(|_| AdapterFailure::new("privateSchemaMismatch", "request"))?;
        context.check_cancelled()?;
        if job.source.is_some() {
            context.authorize_read_attempt()?;
            context.admit_read_completion()?;
        }
        let session_id = job
            .session_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingSession", "session"))?;
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        let session = sessions
            .get(session_id)
            .ok_or_else(|| AdapterFailure::new("unknownSession", "session"))?;
        if session.window_id != job.owner.window_id.as_deref().unwrap_or_default() {
            return Err(AdapterFailure::new("sessionOwnerMismatch", "session"));
        }
        context.report_progress("running", 1, Some(1));
        let private_result = serde_json::to_vec(&serde_json::json!({
            "operationKey": job.operation_key,
            "value": request.value,
            "revision": session.revision,
            "resultPolicy": {
                "scope": "job",
                "rows": job.result_policy.rows,
                "batchSummaries": job.result_policy.batch_summaries,
                "cellCharacters": job.result_policy.cell_characters,
                "payloadBytes": job.result_policy.payload_bytes,
            },
        }))
        .map_err(|_| AdapterFailure::new("privateResult", "serialization"))?;
        Ok(AdapterResult {
            private_result,
            published_session_id: None,
            query_run: None,
        })
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let projection: LifecycleProjectionRequest =
            serde_json::from_slice(&request.private_request)
                .map_err(|_| AdapterFailure::new("privateSchemaMismatch", "projection"))?;
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        let session = sessions
            .get(&request.session_id)
            .ok_or_else(|| AdapterFailure::new("unknownSession", "session"))?;
        let private_result = match projection {
            LifecycleProjectionRequest::Overview => serde_json::to_vec(&serde_json::json!({
                "kind": "overview",
                "revision": session.revision,
                "overview": session.overview,
                "appliedOpenBudget": session.applied_policy,
                "retainedAccount": retained_account(session.retained_bytes),
            })),
            LifecycleProjectionRequest::Structure { offset, limit } => projection_page(
                "structure",
                &session.revision,
                &session.structure,
                offset,
                limit,
                session.projection_limit,
            ),
            LifecycleProjectionRequest::Outline { offset, limit } => projection_page(
                "outline",
                &session.revision,
                &session.outline,
                offset,
                limit,
                session.projection_limit,
            ),
        }
        .map_err(|_| AdapterFailure::new("privateResult", "serialization"))?;
        Ok(AdapterResult {
            private_result,
            published_session_id: None,
            query_run: None,
        })
    }

    fn release_session(&self, session_id: &str) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.remove(session_id);
        }
    }

    fn release_owner(&self, owner: &OwnerReference) {
        let Ok(mut sessions) = self.sessions.lock() else {
            return;
        };
        match OwnerKind::try_from(owner.kind).ok() {
            Some(OwnerKind::Process) => {
                sessions.retain(|_, session| {
                    Some(session.window_id.as_str()) != owner.window_id.as_deref()
                });
            }
            Some(OwnerKind::Session) => {
                if let Some(session_id) = &owner.owner_id {
                    sessions.remove(session_id);
                }
            }
            _ => {}
        }
    }
}

impl LifecycleTestAdapter {
    fn open(
        &self,
        job: AdapterJob,
        request: LifecycleRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if request.structure_items > MAX_TEST_STRUCTURE_ITEMS {
            return Err(AdapterFailure::new("captureBoundExceeded", "structure"));
        }
        let started = Instant::now();
        let deadline = Duration::from_secs(job.read_policy.open_deadline_seconds);
        context.check_cancelled()?;
        context.authorize_read_attempt()?;
        context.report_progress("capture", 0, Some(3));
        let delay = Duration::from_millis(request.delay_millis);
        while started.elapsed() < delay {
            context.check_cancelled()?;
            if started.elapsed() >= deadline {
                return Err(AdapterFailure::new("openDeadlineExceeded", "open"));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        context.admit_read_completion()?;
        context.report_progress("capture", 1, Some(3));
        if request.fail_after_capture {
            return Err(AdapterFailure::new("captureRejected", "open"));
        }
        if !request.final_witness_valid {
            return Err(AdapterFailure::new("finalWitnessMismatch", "revision"));
        }
        if started.elapsed() >= deadline {
            return Err(AdapterFailure::new("openDeadlineExceeded", "open"));
        }
        context.check_cancelled()?;
        context.report_progress("validate", 2, Some(3));

        let session_id = format!("session-{}", job.job_id);
        let revision = format!("revision-{}", job.job_id);
        let retained_bytes = request.retained_bytes.unwrap_or_else(|| {
            1024_u64.saturating_add(u64::from(request.structure_items).saturating_mul(128))
        });
        let applied_policy = AppliedOpenBudget::new(&job.policy_revision, job.read_policy);
        let structure = (0..request.structure_items)
            .map(|index| format!("node-{index}"))
            .collect::<Vec<_>>();
        let outline = structure
            .iter()
            .enumerate()
            .map(|(index, node)| format!("{index}:{node}"))
            .collect::<Vec<_>>();
        let overview = request.value.clone();
        let provider = lifecycle_provider(request.structure_items)?;
        let private_result = serde_json::to_vec(&serde_json::json!({
            "operationKey": job.operation_key,
            "value": request.value,
            "revision": revision,
            "overview": overview,
            "structureCoverage": {
                "retained": structure.len(),
                "complete": true,
            },
            "appliedOpenBudget": applied_policy,
            "retainedAccount": retained_account(retained_bytes),
        }))
        .map_err(|_| AdapterFailure::new("privateResult", "serialization"))?;

        let window_id = job
            .owner
            .window_id
            .clone()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        enforce_open_budget(&sessions, retained_bytes, job.read_policy)?;
        if sessions.contains_key(&session_id) {
            return Err(AdapterFailure::new("duplicateSession", "session"));
        }
        context.check_cancelled()?;
        sessions.insert(
            session_id.clone(),
            LifecycleSession {
                window_id,
                revision,
                overview,
                structure,
                outline,
                retained_bytes,
                projection_limit: usize::try_from(job.read_policy.evidence_window_rows)
                    .unwrap_or(usize::MAX)
                    .min(MAX_PROJECTION_ITEMS),
                applied_policy,
                provider,
            },
        );
        context.report_progress("publish", 3, Some(3));
        Ok(AdapterResult {
            private_result,
            published_session_id: Some(session_id),
            query_run: None,
        })
    }

    fn query(
        &self,
        job: AdapterJob,
        request: LifecycleQueryRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        context.check_cancelled()?;
        let session_id = job
            .session_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingSession", "query"))?;
        let (revision, provider) = {
            let sessions = self
                .sessions
                .lock()
                .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
            let session = sessions
                .get(session_id)
                .ok_or_else(|| AdapterFailure::new("unknownSession", "session"))?;
            if session.window_id != job.owner.window_id.as_deref().unwrap_or_default() {
                return Err(AdapterFailure::new("sessionOwnerMismatch", "session"));
            }
            (session.revision.clone(), Arc::clone(&session.provider))
        };
        let contribution = self.contribution(&PlatformIdentity {
            operating_system: std::env::consts::OS.into(),
            architecture: std::env::consts::ARCH.into(),
        });
        let declaration = contribution
            .operations
            .iter()
            .find(|operation| operation.operation.operation_key == job.operation_key)
            .and_then(|operation| operation.operation.query.as_ref())
            .ok_or_else(|| AdapterFailure::new("queryDeclarationMissing", "query"))?;
        let engine_settings = job
            .query_settings
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("querySettingsMissing", "settings"))?;
        validate_query_settings_v1(declaration, engine_settings)
            .map_err(|_| AdapterFailure::new("querySettingsInvalid", "settings"))?;
        let settings = DataFusionSettings::decode(engine_settings)
            .map_err(|_| AdapterFailure::new("querySettingsInvalid", "settings"))?;
        let rows = usize::try_from(job.result_policy.rows).unwrap_or(usize::MAX);
        let batches = usize::try_from(job.result_policy.batch_summaries).unwrap_or(usize::MAX);
        let cell_characters =
            usize::try_from(job.result_policy.cell_characters).unwrap_or(usize::MAX);
        context.report_progress("execute", 0, Some(2));
        let output = execute_query(
            provider,
            &request.sql,
            &job.job_id,
            settings,
            ExecutionRetentionLimits {
                rows,
                batch_summaries: batches,
                cell_characters,
            },
        )
        .map_err(|_| AdapterFailure::new("queryExecutionFailed", "datafusion"))?;
        context.check_cancelled()?;
        context.report_progress("validate", 1, Some(2));
        let final_revision_valid = request.final_witness_valid
            && self.sessions.lock().ok().and_then(|sessions| {
                sessions
                    .get(session_id)
                    .map(|session| session.revision == revision)
            }) == Some(true);
        if !final_revision_valid {
            return Err(AdapterFailure::new("finalWitnessMismatch", "revision"));
        }

        let total_rows = output.execution.total_rows;
        let total_batches = output.execution.total_batches as u64;
        let column_count = output.execution.columns.len() as u64;
        let retained_rows = output.execution.rows.len() as u64;
        let retained_cells = output
            .execution
            .rows
            .iter()
            .map(|row| row.len() as u64)
            .sum();
        let retained_plan_artifacts = output.execution.retained_plan_artifacts() as u64;
        let evidence = declaration
            .evidence
            .iter()
            .map(|item| {
                let unavailable =
                    request.plan_only_unavailable && item.kind == QueryEvidenceKindV1::PlanOnly;
                QueryEvidenceOutcomeV1 {
                    kind: item.kind,
                    profile: item.profile.clone(),
                    execution_binding: item.execution_binding,
                    availability: if unavailable {
                        QueryEvidenceAvailabilityV1::Unavailable
                    } else {
                        QueryEvidenceAvailabilityV1::Available
                    },
                    reason: unavailable.then(|| "optional-plan-unavailable".into()),
                }
            })
            .collect();
        let target_kind = job
            .target_kind
            .ok_or_else(|| AdapterFailure::new("missingQueryTarget", "query"))?;
        let private_result = serde_json::to_vec(&serde_json::json!({
            "schemaVersion": "prisena-datafusion-query-result-v1",
            "runId": job.job_id.clone(),
            "sql": request.sql.clone(),
            "targetRevision": revision.clone(),
            "engineVersion": datafusion::DATAFUSION_VERSION,
            "output": output,
        }))
        .map_err(|_| AdapterFailure::new("privateResult", "serialization"))?;
        let query_run = QueryRunEnvelopeV1 {
            schema_version: QUERY_RUN_ENVELOPE_SCHEMA_V1.into(),
            run_id: job.job_id.clone(),
            function_id: job.function_id.clone(),
            worker: QueryWorkerBindingV1 {
                worker_group_id: job.worker_group_id.clone(),
                process_epoch: job.process_epoch.clone(),
                operation_key: job.operation_key.clone(),
            },
            target: QueryTargetBindingV1 {
                target_kind,
                private_binding_schema: QueryProfileIdentityV1 {
                    profile_id: "target.parquet.lifecycle.v1".into(),
                    sha256: digest(b"prisena-default-worker:target.parquet.lifecycle.v1"),
                },
                revision: revision.clone(),
            },
            engine: QueryEngineBindingV1 {
                engine_id: declaration.engine_id.clone(),
                version: QueryEngineVersionV1::Available {
                    version: datafusion::DATAFUSION_VERSION.into(),
                },
                execution_locus: declaration.execution_locus,
            },
            job_policy_revision: job.policy_revision.clone(),
            job_policy: job.job_policy,
            admission_policy_revision: job.admission_policy_revision.clone(),
            settings: engine_settings.clone(),
            result_coverage: QueryResultCoverageV1 {
                total_rows,
                retained_rows,
                total_batches,
                retained_batch_summaries: output.execution.batches.len() as u64,
                total_cells: total_rows.saturating_mul(column_count),
                retained_cells,
                total_plan_artifacts: retained_plan_artifacts,
                retained_plan_artifacts,
                cell_character_limit: job.result_policy.cell_characters,
                result_payload_bytes: private_result.len() as u64,
                result_payload_limit_bytes: job.result_policy.payload_bytes,
                complete_execution: true,
            },
            evidence,
        };
        context.report_progress("complete", 2, Some(2));
        Ok(AdapterResult {
            private_result,
            published_session_id: None,
            query_run: Some(query_run),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LifecycleRequest {
    #[serde(default)]
    value: String,
    #[serde(default)]
    delay_millis: u64,
    #[serde(default)]
    retained_bytes: Option<u64>,
    #[serde(default = "default_structure_items")]
    structure_items: u32,
    #[serde(default)]
    fail_after_capture: bool,
    #[serde(default = "default_true")]
    final_witness_valid: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LifecycleQueryRequest {
    sql: String,
    #[serde(default = "default_true")]
    final_witness_valid: bool,
    #[serde(default)]
    plan_only_unavailable: bool,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum LifecycleProjectionRequest {
    Overview,
    Structure {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    Outline {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AppliedOpenBudget {
    policy_revision: String,
    scope: &'static str,
    status: &'static str,
    session_retained_mib: u64,
    process_retained_mib: u64,
    process_sessions: u64,
    open_deadline_seconds: u64,
    evidence_window_rows: u64,
}

impl AppliedOpenBudget {
    fn new(policy_revision: &str, policy: AdapterReadPolicy) -> Self {
        Self {
            policy_revision: policy_revision.into(),
            scope: "workerEpoch",
            status: "applied",
            session_retained_mib: policy.session_retained_mib,
            process_retained_mib: policy.process_retained_mib,
            process_sessions: policy.process_sessions,
            open_deadline_seconds: policy.open_deadline_seconds,
            evidence_window_rows: policy.evidence_window_rows,
        }
    }
}

fn enforce_open_budget(
    sessions: &BTreeMap<String, LifecycleSession>,
    retained_bytes: u64,
    policy: AdapterReadPolicy,
) -> Result<(), AdapterFailure> {
    let session_limit = policy
        .session_retained_mib
        .checked_mul(MIB)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "session"))?;
    let process_limit = policy
        .process_retained_mib
        .checked_mul(MIB)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "worker"))?;
    let process_retained = sessions
        .values()
        .try_fold(0_u64, |total, session| {
            total.checked_add(session.retained_bytes)
        })
        .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "worker"))?;
    if retained_bytes > session_limit {
        return Err(AdapterFailure::new("sessionRetentionLimit", "open"));
    }
    if sessions.len() as u64 >= policy.process_sessions {
        return Err(AdapterFailure::new("workerSessionLimit", "open"));
    }
    if process_retained
        .checked_add(retained_bytes)
        .is_none_or(|total| total > process_limit)
    {
        return Err(AdapterFailure::new("workerRetentionLimit", "open"));
    }
    Ok(())
}

fn projection_page(
    kind: &str,
    revision: &str,
    items: &[String],
    offset: usize,
    limit: usize,
    applied_limit: usize,
) -> Result<Vec<u8>, serde_json::Error> {
    let limit = limit.clamp(1, applied_limit.max(1));
    let end = offset.saturating_add(limit).min(items.len());
    let page = items.get(offset..end).unwrap_or_default();
    serde_json::to_vec(&serde_json::json!({
        "kind": kind,
        "revision": revision,
        "items": page,
        "coverage": {
            "offset": offset,
            "returned": page.len(),
            "total": items.len(),
            "complete": end == items.len(),
        },
    }))
}

fn retained_account(retained_bytes: u64) -> serde_json::Value {
    serde_json::json!({
        "state": "current",
        "scope": "workerSession",
        "measuredBytes": retained_bytes,
        "measurement": "lifecycleTestArenaV1",
        "excludes": [
            "allocatorAndOsOverhead",
            "hostAndWebViewCaches",
            "runSnapshots",
            "previewAndDetail",
            "engineExecution",
        ],
    })
}

fn lifecycle_provider(rows: u32) -> Result<Arc<dyn TableProvider>, AdapterFailure> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::UInt64, false),
        Field::new("value", DataType::Utf8, false),
    ]));
    let ids = UInt64Array::from((0..u64::from(rows)).collect::<Vec<_>>());
    let values = StringArray::from(
        (0..rows)
            .map(|index| format!("row-{index}"))
            .collect::<Vec<_>>(),
    );
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(ids), Arc::new(values)])
        .map_err(|_| AdapterFailure::new("providerBuildFailed", "record-batch"))?;
    Ok(Arc::new(
        MemTable::try_new(schema, vec![vec![batch]])
            .map_err(|_| AdapterFailure::new("providerBuildFailed", "mem-table"))?,
    ))
}

fn default_true() -> bool {
    true
}

fn default_structure_items() -> u32 {
    8
}

fn default_projection_limit() -> usize {
    32
}

fn function(
    function_id: &str,
    requires: &[&str],
    frontend_profile_id: &str,
) -> AdapterFunctionDeclaration {
    AdapterFunctionDeclaration {
        function_id: function_id.into(),
        requires: requires.iter().map(|value| (*value).into()).collect(),
        frontend_profile_id: frontend_profile_id.into(),
    }
}

#[allow(clippy::too_many_arguments)]
fn operation(
    operation_key: &str,
    function_id: &str,
    class: OperationClassV1,
    requires: &[&str],
    requires_execution_permit: bool,
    required_authority: Vec<OperationAuthorityKindV1>,
    editor_profile_id: Option<String>,
    profiles: &mut Vec<PrivateProfileDeclaration>,
) -> AdapterOperationDeclaration {
    let request = profile(
        &format!("schema.{operation_key}.request.v1"),
        PrivateProfileKind::RequestSchema,
    );
    let result = profile(
        &format!("schema.{operation_key}.result.v1"),
        PrivateProfileKind::ResultSchema,
    );
    profiles.extend([request.clone(), result.clone()]);
    let (query, settings_profile_id, evidence_profile_ids) =
        if class == OperationClassV1::EngineExecution {
            let settings = profile(
                "settings.datafusion.lifecycle.v1",
                PrivateProfileKind::SettingsSchema,
            );
            let evidence = [
                (
                    "evidence.datafusion.raw.lifecycle.v1",
                    QueryEvidenceKindV1::Raw,
                ),
                (
                    "evidence.datafusion.map.lifecycle.v1",
                    QueryEvidenceKindV1::Map,
                ),
                (
                    "evidence.datafusion.profile.lifecycle.v1",
                    QueryEvidenceKindV1::Profile,
                ),
                (
                    "evidence.datafusion.metrics.lifecycle.v1",
                    QueryEvidenceKindV1::Metrics,
                ),
                (
                    "evidence.datafusion.plan-only.lifecycle.v1",
                    QueryEvidenceKindV1::PlanOnly,
                ),
            ]
            .map(|(id, kind)| (profile(id, PrivateProfileKind::Evidence), kind));
            profiles.push(settings.clone());
            profiles.extend(evidence.iter().map(|(profile, _)| profile.clone()));
            let editor = editor_profile_id
                .as_ref()
                .and_then(|id| profiles.iter().find(|profile| &profile.profile_id == id))
                .expect("Query operation has an editor profile");
            let query = QueryImplementationDeclarationV1 {
                accepted_target_kinds: vec![InspectionTargetKindV1::ParquetFile],
                engine_id: "datafusion".into(),
                engine_display_name: "DataFusion".into(),
                execution_locus: QueryExecutionLocusV1::WorkerProcess,
                source_binding_kinds: vec![QuerySourceBindingKindV1::OwnedSessionRevision],
                default_for_owned_session: true,
                settings_schema: query_profile(&settings),
                settings: datafusion_setting_descriptors(),
                editor_profile: query_profile(editor),
                evidence: evidence
                    .iter()
                    .map(|(profile, kind)| QueryEvidenceDeclarationV1 {
                        kind: *kind,
                        profile: query_profile(profile),
                        execution_binding: if *kind == QueryEvidenceKindV1::PlanOnly {
                            QueryEvidenceBindingV1::PlanOnly
                        } else {
                            QueryEvidenceBindingV1::SameExecution
                        },
                        required: false,
                    })
                    .collect(),
            };
            (
                Some(query),
                Some(settings.profile_id),
                evidence
                    .into_iter()
                    .map(|(profile, _)| profile.profile_id)
                    .collect(),
            )
        } else {
            (None, None, Vec::new())
        };
    AdapterOperationDeclaration {
        operation: OperationDeclarationV1 {
            operation_key: operation_key.into(),
            function_id: function_id.into(),
            class,
            request_schema_sha256: request.sha256.clone(),
            response_schema_sha256: result.sha256.clone(),
            max_request_bytes: 1024 * 1024,
            max_response_bytes: 2 * 1024 * 1024,
            cancellable: class != OperationClassV1::RetainedProjection,
            requires_execution_permit,
            required_authority,
            opened_target_kind: (class == OperationClassV1::Open)
                .then_some(InspectionTargetKindV1::ParquetFile),
            query,
        },
        requires: requires.iter().map(|value| (*value).into()).collect(),
        accepted_target_kinds: vec![InspectionTargetKind::ParquetFile],
        profiles: OperationProfiles {
            request_profile_id: request.profile_id,
            result_profile_id: result.profile_id,
            settings_profile_id,
            evidence_profile_ids,
            editor_profile_id,
        },
    }
}

fn query_profile(profile: &PrivateProfileDeclaration) -> QueryProfileIdentityV1 {
    QueryProfileIdentityV1 {
        profile_id: profile.profile_id.clone(),
        sha256: profile.sha256.clone(),
    }
}

fn datafusion_setting_descriptors() -> Vec<QuerySettingDescriptorV1> {
    vec![
        QuerySettingDescriptorV1::NullableInteger {
            key: "queryEngine.memoryLimitMib".into(),
            display_name: "Memory limit (MiB)".into(),
            minimum: 256,
            maximum: 1_048_576,
            default: None,
        },
        QuerySettingDescriptorV1::Boolean {
            key: "queryEngine.diskSpill".into(),
            display_name: "Disk spill".into(),
            default: true,
        },
        QuerySettingDescriptorV1::Integer {
            key: "queryEngine.targetPartitions".into(),
            display_name: "Target partitions".into(),
            minimum: 0,
            maximum: 64,
            default: 0,
        },
        QuerySettingDescriptorV1::Integer {
            key: "queryEngine.batchSize".into(),
            display_name: "Batch size".into(),
            minimum: 512,
            maximum: 65_536,
            default: 8_192,
        },
        QuerySettingDescriptorV1::Boolean {
            key: "queryEngine.parquetPushdownFilters".into(),
            display_name: "Parquet filter pushdown".into(),
            default: false,
        },
    ]
}

fn profile(profile_id: &str, kind: PrivateProfileKind) -> PrivateProfileDeclaration {
    PrivateProfileDeclaration {
        profile_id: profile_id.into(),
        kind,
        sha256: digest(format!("prisena-default-worker:{profile_id}").as_bytes()),
    }
}

fn digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest(format!("{:x}", Sha256::digest(bytes)))
}
