//! The non-shipping `parquet-auditor` plugin's native adapter.
//!
//! It is an independent implementation of the complete-plugin seam: its own
//! local-file Session model, request/result DTOs, Summary/Rows Query result
//! and create-only Parquet writer with readback. It shares no Session, DTO or
//! result encoding with the default Parquet adapter; it uses only the public
//! Parquet leaf reader, DataFusion and the plugin-neutral Worker glue.
//!
//! Only this plugin carries deterministic Query controls for cancellation and
//! failure acceptance checks: an accepted statement that starts with `HOLD_DIRECTIVE` acknowledges
//! `HOLD_PHASE` and then waits for cancellation, and one that starts with
//! `FAIL_DIRECTIVE` fails with a stable code. Neither reads the source or
//! publishes a Run. No shipping plugin interprets them.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(feature = "generate-parquet")]
use prisena_format_plugin_contract::InspectionTargetKindV1;
use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_plugin_contract::{
    OperationAuthorityKindV1, OperationClassV1, PlatformIdentity, QUERY_RUN_ENVELOPE_SCHEMA_V1,
    QueryEngineBindingV1, QueryEngineVersionV1, QueryEvidenceAvailabilityV1,
    QueryEvidenceOutcomeV1, QueryResultCoverageV1, QueryRunEnvelopeV1, QueryTargetBindingV1,
    QueryWorkerBindingV1, validate_query_settings_v1,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, RetainedProjectionRequest,
};
#[cfg(feature = "generate-parquet")]
use prisena_format_worker_runtime::{
    GenerationExecution, GenerationOutputIdentity, GenerationPlan, GenerationWrittenOutput,
    execute_generation_job,
};
#[cfg(feature = "generate-parquet")]
use prisena_generator::{GenerationSpec, generate_parquet};
use prisena_model::{OpenBudgetPolicy, ParquetOpenBudget, RemoteReadBudgetPolicy};
use prisena_parquet::quick_look::{QuickLookRequest, quick_look_account};
use prisena_parquet::{
    ParquetOverview, ParquetPreviewScope, ParquetSubject, ensure_unchanged, get_column_chunks,
    get_parquet_pages, get_row_groups, inspect_parquet_file_with_control,
    inspect_parquet_page_detail_from_random_access, preview_parquet_data_from_random_access,
};
use prisena_query::ExecutionRetentionLimits;
use serde::Deserialize;

use crate::adapter::DefaultFormatAdapter;
use crate::catalog::{AdapterContribution, InspectionTargetKind, PrivateProfileKind};
use crate::parquet_plugin_support::{
    WorkerCaptureControl, current_thread_runtime, decode, encode, encode_query_result, function,
    parquet_frontend_profile, production_operation, profile, query_profile_identity,
    query_revision, resolve_open_budget, source_access_failure,
};
#[cfg(feature = "generate-parquet")]
use crate::parquet_plugin_support::{WorkerGenerationObserver, generation_failure};
use crate::parquet_source::{
    JobReadBudget, ReadPurpose, WorkerParquetReader, guarded_table_provider, local_open_path,
};
use crate::query_engine::{DataFusionSettings, execute_query_async};
use crate::session_admission::SessionAdmission;

/// Test-only Query directives owned by this non-shipping plugin.
pub(crate) const HOLD_DIRECTIVE: &str = "/* prisena-auditor:hold */";
pub(crate) const FAIL_DIRECTIVE: &str = "/* prisena-auditor:fail */";
const HOLD_PHASE: &str = "auditorHold";
const FAIL_PHASE: &str = "auditorFail";
/// A forgotten hold ends on its own instead of pinning a Worker slot.
const MAXIMUM_HOLD: Duration = Duration::from_secs(120);

#[derive(Debug, Eq, PartialEq)]
enum AuditorDirective {
    Execute,
    HoldUntilCanceled,
    Fail,
}

impl AuditorDirective {
    fn of(sql: &str) -> Self {
        let sql = sql.trim_start();
        if sql.starts_with(HOLD_DIRECTIVE) {
            Self::HoldUntilCanceled
        } else if sql.starts_with(FAIL_DIRECTIVE) {
            Self::Fail
        } else {
            Self::Execute
        }
    }
}

/// The host-owned Open request fields this plugin accepts; it serves only a
/// standalone local file, so a table member or remote read is refused.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AuditorOpenRequest {
    #[serde(default)]
    table_member: Option<String>,
    #[serde(default)]
    open_budget: Option<ParquetOpenBudget>,
    #[serde(default, rename = "remoteReadBudget")]
    _remote_read_budget: Option<RemoteReadBudgetPolicy>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AuditorQueryRequest {
    sql: String,
}

/** Non-shipping auditor: separate process and private Open/Query result profiles. */
pub(crate) struct ParquetAuditorAdapter {
    sessions: Mutex<BTreeMap<String, AuditorSession>>,
    admission: Arc<SessionAdmission>,
}

#[derive(Clone)]
struct AuditorSession {
    window_id: String,
    source_reference: String,
    subject: ParquetSubject,
    overview: ParquetOverview,
    query_revision: String,
    projection_limit: usize,
}

impl ParquetAuditorAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
        }
    }

    fn open_local(
        &self,
        job: &mut AdapterJob,
        request: AuditorOpenRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let source = job
            .source
            .as_ref()
            .cloned()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "source"))?;
        if source.is_remote() || request.table_member.is_some() {
            return Err(AdapterFailure::new(
                "unsupportedSource",
                "auditor-local-file",
            ));
        }
        let path = local_open_path(&source, None)?;
        let open_budget = resolve_open_budget(request.open_budget, job.read_policy)?;
        let session_id = format!("session-{}", job.job_id);
        let window_id = job
            .owner
            .window_id
            .clone()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        let capture = Arc::new(WorkerCaptureControl::new(
            context.clone(),
            Duration::from_secs(job.read_policy.open_deadline_seconds),
            OpenBudgetPolicy::default()
                .common
                .metadata_source_read_bytes,
            self.admission.retained_headroom(job.read_policy)?,
        ));
        context.check_cancelled()?;
        context.report_progress("capture", 0, None);
        let (subject, mut overview) =
            inspect_parquet_file_with_control(&path, 0, &open_budget, capture.clone()).map_err(
                |_| {
                    if context.is_cancelled() {
                        AdapterFailure::canceled()
                    } else {
                        capture.failure_or("parquetCaptureFailed", "auditor-open")
                    }
                },
            )?;
        context.authorize_read_attempt()?;
        source
            .authorize_local_path(subject.path())
            .map_err(source_access_failure)?;
        ensure_unchanged(&subject).map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
        context.admit_read_completion()?;
        context.check_cancelled()?;
        overview.session_id = session_id.clone();
        let retained_bytes = subject
            .retained_bytes()
            .checked_add(
                serde_json::to_vec(&overview)
                    .map_err(|_| AdapterFailure::new("privateResult", "overview"))?
                    .len() as u64,
            )
            .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "session"))?;
        let mut private_overview = serde_json::to_value(&overview)
            .map_err(|_| AdapterFailure::new("privateResult", "auditor-overview"))?;
        private_overview["auditorModel"] = "parquet-auditor-open-v1".into();
        let private_result = encode(&serde_json::json!({
            "schemaVersion": "prisena-parquet-auditor-open-result-v1",
            "overview": private_overview,
        }))?;
        let query_revision = query_revision(&overview.source_revision);
        let session = AuditorSession {
            window_id,
            source_reference: source.source_reference().to_owned(),
            subject,
            overview,
            query_revision,
            projection_limit: usize::try_from(job.read_policy.evidence_window_rows)
                .unwrap_or(500)
                .min(500),
        };
        let reservation = self
            .admission
            .reserve(&session_id, retained_bytes, job.read_policy)?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "auditor-session"))?;
        if sessions.contains_key(&session_id) {
            return Err(AdapterFailure::new("duplicateSession", "auditor-session"));
        }
        sessions.insert(session_id.clone(), session);
        reservation.commit();
        context.report_progress("publish", 1, Some(1));
        Ok(AdapterResult {
            private_result,
            published_session_id: Some(session_id),
            query_run: None,
            generation_result: None,
        })
    }

    fn live_evidence(
        &self,
        job: &AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session_id = job
            .session_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingSession", "auditor-read"))?;
        let session = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "auditor-read"))?
            .get(session_id)
            .cloned()
            .ok_or_else(|| AdapterFailure::new("unknownSession", "auditor-read"))?;
        if job.owner.window_id.as_deref() != Some(session.window_id.as_str()) {
            return Err(AdapterFailure::new("sessionOwnerMismatch", "auditor-read"));
        }
        let source = job
            .source
            .as_ref()
            .cloned()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "auditor-read"))?;
        if source.is_remote() || source.source_reference() != session.source_reference {
            return Err(AdapterFailure::new("sessionSourceMismatch", "auditor-read"));
        }
        source
            .authorize_local_path(session.subject.path())
            .map_err(source_access_failure)?;
        ensure_unchanged(&session.subject)
            .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
        let budget = JobReadBudget::new(
            context.clone(),
            ReadPurpose::LiveRead,
            &RemoteReadBudgetPolicy::default(),
            None,
        )?;
        let reader = WorkerParquetReader::local(
            source,
            session.subject.path().to_owned(),
            session.subject.clone(),
            session.overview.file_size,
            budget,
        );
        let runtime = current_thread_runtime("auditor-read")?;
        let private_result = if job.operation_key == "parquet.preview.v1" {
            let request = decode::<AuditorPreviewRequest>(&job.private_request, "auditor-preview")?;
            let value = runtime
                .block_on(preview_parquet_data_from_random_access(
                    &session.subject,
                    reader.as_random_access(),
                    request.scope,
                    request.offset,
                    request.limit.min(session.projection_limit),
                ))
                .map_err(|_| reader.failure_or("previewFailed", "auditor"))?;
            encode(&value)?
        } else {
            let request = decode::<AuditorDetailRequest>(&job.private_request, "auditor-detail")?;
            let value = runtime
                .block_on(inspect_parquet_page_detail_from_random_access(
                    &session.subject,
                    reader.as_random_access(),
                    request.row_group,
                    request.column,
                    request.page,
                ))
                .map_err(|_| reader.failure_or("pageIntrospectionFailed", "auditor"))?;
            encode(&value)?
        };
        runtime.block_on(reader.validate_final())?;
        context.check_cancelled()?;
        Ok(AdapterResult {
            private_result,
            published_session_id: None,
            query_run: None,
            generation_result: None,
        })
    }

    fn query_local(
        &self,
        job: &mut AdapterJob,
        request: AuditorQueryRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        context.check_cancelled()?;
        let session_id = job
            .session_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingSession", "auditor-query"))?;
        let window_id = job
            .owner
            .window_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        let session = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "auditor-session"))?
            .get(session_id)
            .cloned()
            .ok_or_else(|| AdapterFailure::new("unknownSession", "auditor-query"))?;
        if session.window_id != window_id {
            return Err(AdapterFailure::new("sessionOwnerMismatch", "auditor-query"));
        }
        let source = job
            .source
            .as_ref()
            .cloned()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "auditor-query"))?;
        if source.is_remote() || source.source_reference() != session.source_reference {
            return Err(AdapterFailure::new(
                "sessionSourceMismatch",
                "auditor-query",
            ));
        }
        source
            .authorize_local_path(session.subject.path())
            .map_err(source_access_failure)?;
        ensure_unchanged(&session.subject)
            .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
        let budget = JobReadBudget::new(
            context.clone(),
            ReadPurpose::Query,
            &RemoteReadBudgetPolicy::default(),
            None,
        )?;
        let reader = WorkerParquetReader::local(
            source,
            session.subject.path().to_owned(),
            session.subject.clone(),
            session.overview.file_size,
            budget,
        );
        let provider = guarded_table_provider(session.subject.clone(), Arc::clone(&reader))?;
        let contribution = auditor_contribution();
        let declaration = contribution
            .operations
            .iter()
            .find(|operation| operation.operation.operation_key == job.operation_key)
            .and_then(|operation| operation.operation.query.as_ref())
            .ok_or_else(|| AdapterFailure::new("queryDeclarationMissing", "auditor-query"))?;
        let engine_settings = job
            .query_settings
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("querySettingsMissing", "auditor-query"))?;
        validate_query_settings_v1(declaration, engine_settings)
            .map_err(|_| AdapterFailure::new("querySettingsInvalid", "auditor-query"))?;
        let mut settings = DataFusionSettings::decode(engine_settings)
            .map_err(|_| AdapterFailure::new("querySettingsInvalid", "auditor-query"))?;
        settings.enforce_batch_size_in_joins = true;
        let retention = ExecutionRetentionLimits {
            rows: usize::try_from(job.result_policy.rows).unwrap_or(usize::MAX),
            batch_summaries: 0,
            cell_characters: usize::try_from(job.result_policy.cell_characters)
                .unwrap_or(usize::MAX),
        };
        let runtime = current_thread_runtime("auditor-query")?;
        match AuditorDirective::of(&request.sql) {
            AuditorDirective::Execute => {}
            AuditorDirective::HoldUntilCanceled => {
                // Acknowledge the phase first, so a test observes a running Job
                // before it cancels; no source read or Run follows the hold.
                context.report_progress(HOLD_PHASE, 0, None);
                return runtime.block_on(async {
                    tokio::select! {
                        biased;
                        _ = context.cancelled() => Err(AdapterFailure::canceled()),
                        _ = tokio::time::sleep(MAXIMUM_HOLD) => Err(AdapterFailure::new(
                            "auditorHoldExpired", "auditor-query",
                        )),
                    }
                });
            }
            AuditorDirective::Fail => {
                context.report_progress(FAIL_PHASE, 0, None);
                return Err(AdapterFailure::new(
                    "auditorInjectedFailure",
                    "auditor-query",
                ));
            }
        }
        context.report_progress("execute", 0, Some(2));
        let output = runtime.block_on(async {
            tokio::select! {
                biased;
                _ = context.cancelled() => Err(AdapterFailure::canceled()),
                output = async {
                    let output = execute_query_async(
                        provider, &request.sql, &job.job_id, settings, retention,
                    ).await;
                    if output.is_ok() { reader.validate_final().await?; }
                    output.map_err(|_| reader.failure_or("queryExecutionFailed", "auditor-query"))
                } => output,
            }
        })?;
        context.check_cancelled()?;
        context.report_progress("validate", 1, Some(2));
        let execution = &output.execution;
        let fields = execution
            .columns
            .iter()
            .map(|column| {
                serde_json::json!({
                    "label": column.name, "type": column.data_type,
                })
            })
            .collect::<Vec<_>>();
        let private_result = encode_query_result(
            &serde_json::json!({
                "schemaVersion": "prisena-parquet-auditor-query-result-v1",
                "runId": job.job_id,
                "sql": request.sql,
                "targetRevision": session.overview.source_revision,
                "result": { "fields": fields, "cells": execution.rows,
                    "total": execution.total_rows },
            }),
            job.result_policy.payload_bytes,
        )?;
        let target_kind = job
            .target_kind
            .ok_or_else(|| AdapterFailure::new("missingQueryTarget", "auditor-query"))?;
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
                private_binding_schema: query_profile_identity("target.parquet.auditor.session.v1"),
                revision: session.query_revision,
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
                total_rows: execution.total_rows,
                retained_rows: execution.rows.len() as u64,
                total_batches: execution.total_batches as u64,
                retained_batch_summaries: 0,
                total_cells: execution
                    .total_rows
                    .saturating_mul(execution.columns.len() as u64),
                retained_cells: execution.rows.iter().map(|row| row.len() as u64).sum(),
                total_plan_artifacts: execution.retained_plan_artifacts() as u64,
                retained_plan_artifacts: 0,
                cell_character_limit: job.result_policy.cell_characters,
                result_payload_bytes: private_result.len() as u64,
                result_payload_limit_bytes: job.result_policy.payload_bytes,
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
                    reason: Some("auditorProjection".into()),
                })
                .collect(),
        };
        context.report_progress("complete", 2, Some(2));
        Ok(AdapterResult {
            private_result,
            published_session_id: None,
            query_run: Some(query_run),
            generation_result: None,
        })
    }

    #[cfg(feature = "generate-parquet")]
    fn generate(
        &self,
        job: AdapterJob,
        spec: GenerationSpec,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        spec.validate_parquet()
            .map_err(|_| AdapterFailure::new("invalidGenerationRequest", "auditor"))?;
        let plan = GenerationPlan {
            outputs: spec
                .tables
                .iter()
                .map(|table| GenerationOutputIdentity {
                    output_key: format!("{}-parquet", table.as_str()),
                    table: table.as_str().into(),
                    format: "parquet".into(),
                    target_kind: InspectionTargetKindV1::ParquetFile,
                    relative_output_path: format!("parquet/{}.parquet", table.as_str()),
                    relative_open_path: format!("parquet/{}.parquet", table.as_str()),
                })
                .collect(),
        };
        execute_generation_job(&job, &context, plan, &AuditorGenerationExecutor { spec })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AuditorEmptyRequest {}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AuditorPageRequest {
    offset: usize,
    limit: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AuditorColumnRequest {
    row_group: usize,
    offset: usize,
    limit: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AuditorPhysicalPageRequest {
    row_group: usize,
    column: usize,
    offset: usize,
    limit: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AuditorDetailRequest {
    row_group: usize,
    column: usize,
    page: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AuditorPreviewRequest {
    scope: ParquetPreviewScope,
    offset: usize,
    limit: usize,
}

impl DefaultFormatAdapter for ParquetAuditorAdapter {
    fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
        auditor_contribution()
    }

    fn execute(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        match job.operation_key.as_str() {
            "parquet.open.v1" => {
                let request = decode::<AuditorOpenRequest>(&job.private_request, "auditor-open")?;
                self.open_local(&mut job, request, context)
            }
            "parquet.preview.v1" | "parquet.page-introspect.v1" => {
                self.live_evidence(&job, context)
            }
            "parquet.query.v1" => {
                let request = decode::<AuditorQueryRequest>(&job.private_request, "auditor-query")?;
                self.query_local(&mut job, request, context)
            }
            #[cfg(feature = "generate-parquet")]
            "parquet.generate.v1" => {
                let spec = decode::<GenerationSpec>(&job.private_request, "auditor-generation")?;
                self.generate(job, spec, context)
            }
            _ => Err(AdapterFailure::new("unsupported", "auditor operation")),
        }
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "auditor-projection"))?
            .get(&request.session_id)
            .cloned()
            .ok_or_else(|| AdapterFailure::new("unknownSession", "auditor-projection"))?;
        let invalid = |_| AdapterFailure::new("invalidProjection", "auditor");
        let private_result = match request.operation_key.as_str() {
            "parquet.schema.v1" => {
                decode::<AuditorEmptyRequest>(&request.private_request, "auditor-schema")?;
                encode(&serde_json::json!({"status":"available", "items":session.overview.schema}))?
            }
            "parquet.row-groups.v1" => {
                let page =
                    decode::<AuditorPageRequest>(&request.private_request, "auditor-row-groups")?;
                encode(
                    &get_row_groups(
                        &session.subject,
                        page.offset,
                        page.limit.min(session.projection_limit),
                    )
                    .map_err(invalid)?,
                )?
            }
            "parquet.column-chunks.v1" => {
                let page =
                    decode::<AuditorColumnRequest>(&request.private_request, "auditor-columns")?;
                encode(
                    &get_column_chunks(
                        &session.subject,
                        page.row_group,
                        page.offset,
                        page.limit.min(session.projection_limit),
                    )
                    .map_err(invalid)?,
                )?
            }
            "parquet.pages.v1" => {
                let page = decode::<AuditorPhysicalPageRequest>(
                    &request.private_request,
                    "auditor-pages",
                )?;
                encode(
                    &get_parquet_pages(
                        &session.subject,
                        page.row_group,
                        page.column,
                        page.offset,
                        page.limit.min(session.projection_limit),
                    )
                    .map_err(invalid)?,
                )?
            }
            "parquet.quick-look.v1" => {
                let query =
                    decode::<QuickLookRequest>(&request.private_request, "auditor-quick-look")?;
                encode(&quick_look_account(&session.subject, &query).map_err(invalid)?)?
            }
            _ => return Err(AdapterFailure::new("unsupported", "auditor-projection")),
        };
        Ok(AdapterResult {
            private_result,
            published_session_id: None,
            query_run: None,
            generation_result: None,
        })
    }

    fn release_session(&self, session_id: &str) {
        if let Ok(mut sessions) = self.sessions.lock()
            && sessions.remove(session_id).is_some()
        {
            self.admission.release(session_id);
        }
    }

    fn release_owner(&self, owner: &OwnerReference) {
        let Ok(mut sessions) = self.sessions.lock() else {
            return;
        };
        let mut released = Vec::new();
        match OwnerKind::try_from(owner.kind).ok() {
            Some(OwnerKind::Process) => sessions.retain(|session_id, session| {
                let keep = Some(session.window_id.as_str()) != owner.window_id.as_deref();
                if !keep {
                    released.push(session_id.clone());
                }
                keep
            }),
            Some(OwnerKind::Session) => {
                if let Some(session_id) = &owner.owner_id
                    && sessions.remove(session_id).is_some()
                {
                    released.push(session_id.clone());
                }
            }
            _ => {}
        }
        drop(sessions);
        for session_id in released {
            self.admission.release(&session_id);
        }
    }
}

#[cfg(feature = "generate-parquet")]
struct AuditorGenerationExecutor {
    spec: GenerationSpec,
}

#[cfg(feature = "generate-parquet")]
impl prisena_format_worker_runtime::GenerationExecutor for AuditorGenerationExecutor {
    fn execute(
        &self,
        plan: &GenerationPlan,
        staging_root: &std::path::Path,
        context: &JobExecutionContext,
    ) -> Result<GenerationExecution, AdapterFailure> {
        let observer = WorkerGenerationObserver {
            context,
            total_outputs: plan.outputs.len() as u32,
        };
        let written =
            generate_parquet(&self.spec, staging_root, &observer).map_err(generation_failure)?;
        if written.len() != plan.outputs.len() {
            return Err(AdapterFailure::new("generationOutputMismatch", "auditor"));
        }
        let mut outputs = Vec::with_capacity(written.len());
        for target in written {
            context.check_cancelled()?;
            let output_key = format!("{}-parquet", target.table.as_str());
            let declared = plan
                .outputs
                .iter()
                .find(|output| output.output_key == output_key)
                .ok_or_else(|| AdapterFailure::new("generationOutputMismatch", "auditor"))?;
            if target.relative_path != std::path::Path::new(&declared.relative_output_path)
                || target.open_relative_path != std::path::Path::new(&declared.relative_open_path)
            {
                return Err(AdapterFailure::new("generationOutputMismatch", "auditor"));
            }
            let readback = staging_root.join(&target.open_relative_path);
            let (subject, overview) = prisena_parquet::inspect_parquet_file_with_policy(
                &readback,
                0,
                &OpenBudgetPolicy::default().parquet,
            )
            .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "auditor"))?;
            ensure_unchanged(&subject)
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "auditor"))?;
            if overview.row_count != target.row_count {
                return Err(AdapterFailure::new("generatedReadbackMismatch", "auditor"));
            }
            outputs.push(GenerationWrittenOutput {
                output_key,
                table: target.table.as_str().into(),
                format: target.format.as_str().into(),
                target_kind: InspectionTargetKindV1::ParquetFile,
                row_count: target.row_count,
                byte_count: target.byte_count,
                relative_output_path: declared.relative_output_path.clone(),
                relative_open_path: declared.relative_open_path.clone(),
            });
        }
        Ok(GenerationExecution {
            private_result: encode(&serde_json::json!({
                "schemaVersion": "prisena-parquet-auditor-generation-result-v1",
                "complete": true,
                "outputCount": outputs.len(),
            }))?,
            outputs,
        })
    }
}

fn auditor_contribution() -> AdapterContribution {
    let frontend = parquet_frontend_profile();
    let editor = profile(
        "editor.datafusion.parquet-auditor.v1",
        PrivateProfileKind::Editor,
    );
    let mut profiles = vec![frontend.clone(), editor.clone()];
    let mut operation = |key, function_id, class, requires: &[&str], authorities| {
        production_operation(
            key,
            function_id,
            class,
            requires,
            authorities,
            (class == OperationClassV1::EngineExecution).then(|| editor.profile_id.clone()),
            &mut profiles,
        )
    };
    let mut operations = vec![
        operation(
            "parquet.recognize.v1",
            "parquet.recognize",
            OperationClassV1::Control,
            &[],
            vec![],
        ),
        operation(
            "parquet.open.v1",
            "parquet.open",
            OperationClassV1::Open,
            &["parquet.recognize.v1"],
            vec![OperationAuthorityKindV1::LocalFileRead],
        ),
        operation(
            "parquet.schema.v1",
            "parquet.schema",
            OperationClassV1::RetainedProjection,
            &["parquet.open.v1"],
            vec![],
        ),
        operation(
            "parquet.row-groups.v1",
            "parquet.row-groups",
            OperationClassV1::RetainedProjection,
            &["parquet.open.v1"],
            vec![],
        ),
        operation(
            "parquet.column-chunks.v1",
            "parquet.column-chunks",
            OperationClassV1::RetainedProjection,
            &["parquet.row-groups.v1"],
            vec![],
        ),
        operation(
            "parquet.pages.v1",
            "parquet.pages",
            OperationClassV1::RetainedProjection,
            &["parquet.column-chunks.v1"],
            vec![],
        ),
        operation(
            "parquet.quick-look.v1",
            "parquet.quick-look",
            OperationClassV1::RetainedProjection,
            &["parquet.open.v1"],
            vec![],
        ),
        operation(
            "parquet.preview.v1",
            "parquet.preview",
            OperationClassV1::LiveRead,
            &["parquet.open.v1"],
            vec![OperationAuthorityKindV1::LocalFileRead],
        ),
        operation(
            "parquet.page-introspect.v1",
            "parquet.page-introspect",
            OperationClassV1::LiveRead,
            &["parquet.pages.v1"],
            vec![OperationAuthorityKindV1::LocalFileRead],
        ),
        #[cfg(feature = "query")]
        operation(
            "parquet.query.v1",
            "parquet.query",
            OperationClassV1::EngineExecution,
            &[],
            vec![OperationAuthorityKindV1::LocalFileRead],
        ),
        #[cfg(feature = "generate-parquet")]
        operation(
            "parquet.generate.v1",
            "parquet.generate",
            OperationClassV1::Generation,
            &[],
            vec![OperationAuthorityKindV1::OutputTransaction],
        ),
    ];
    for (function_id, profile_id) in [
        ("parquet.open", "schema.parquet-auditor.open.v1.result"),
        ("parquet.query", "schema.parquet-auditor.query.v1.result"),
        (
            "parquet.generate",
            "schema.parquet-auditor.generate.v1.result",
        ),
    ] {
        let Some(operation) = operations
            .iter_mut()
            .find(|declaration| declaration.operation.function_id == function_id)
        else {
            continue;
        };
        let replacement = profile(profile_id, PrivateProfileKind::ResultSchema);
        let previous = std::mem::replace(
            &mut operation.profiles.result_profile_id,
            replacement.profile_id.clone(),
        );
        operation.operation.response_schema_sha256 = replacement.sha256.clone();
        profiles.retain(|profile| profile.profile_id != previous);
        profiles.push(replacement);
    }
    crate::parquet_plugin_support::bind_parquet_wire_contract(
        AdapterContribution {
            adapter_id: "adapter.parquet.auditor.v1".into(),
            format_id: "parquet".into(),
            inspection_target_kinds: vec![InspectionTargetKind::ParquetFile],
            functions: vec![
                function("parquet.recognize", &[], &frontend.profile_id),
                function("parquet.open", &["parquet.recognize"], &frontend.profile_id),
                function("parquet.schema", &["parquet.open"], &frontend.profile_id),
                function(
                    "parquet.row-groups",
                    &["parquet.open"],
                    &frontend.profile_id,
                ),
                function(
                    "parquet.column-chunks",
                    &["parquet.row-groups"],
                    &frontend.profile_id,
                ),
                function(
                    "parquet.pages",
                    &["parquet.column-chunks"],
                    &frontend.profile_id,
                ),
                function(
                    "parquet.quick-look",
                    &["parquet.open"],
                    &frontend.profile_id,
                ),
                function("parquet.preview", &["parquet.open"], &frontend.profile_id),
                function(
                    "parquet.page-introspect",
                    &["parquet.pages"],
                    &frontend.profile_id,
                ),
                #[cfg(feature = "query")]
                function("parquet.query", &[], &frontend.profile_id),
                #[cfg(feature = "generate-parquet")]
                function("parquet.generate", &[], &frontend.profile_id),
            ],
            profiles,
            operations,
            production_ready: true,
        },
        "parquet-auditor",
        include_str!("../../../plugins/formats/parquet-auditor/wire-contract.json"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_leading_directive_changes_auditor_query_behaviour() {
        assert_eq!(
            AuditorDirective::of("  /* prisena-auditor:hold */ select 1"),
            AuditorDirective::HoldUntilCanceled
        );
        assert_eq!(
            AuditorDirective::of("/* prisena-auditor:fail */select 1"),
            AuditorDirective::Fail
        );
        assert_eq!(
            AuditorDirective::of("select 1 /* prisena-auditor:hold */"),
            AuditorDirective::Execute
        );
        assert_eq!(
            AuditorDirective::of("select count(*) from data"),
            AuditorDirective::Execute
        );
    }
}
