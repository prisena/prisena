use std::collections::BTreeMap;
#[cfg(feature = "generate-avro")]
use std::fs::OpenOptions;
#[cfg(feature = "generate-avro")]
use std::io::{BufReader, Read};
#[cfg(feature = "generate-avro")]
use std::os::unix::fs::OpenOptionsExt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::util::display::array_value_to_string;
use prisena_avro::quick_look::quick_look_account;
#[cfg(feature = "generate-avro")]
use prisena_avro::{AvroInput, checked_arrow_reader_from_bufread, stage_avro_open};
use prisena_avro::{AvroOverview, AvroSubject, introspect_avro_block};
use prisena_capture::{CaptureLimits, CaptureRuntime};
use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_plugin_contract::{
    AVRO_FRONTEND_CONTRACT_REVISION_V1, InspectionTargetKindV1, OperationAuthorityKindV1,
    OperationClassV1, OperationDeclarationV1, PlatformIdentity, QUERY_RUN_ENVELOPE_SCHEMA_V1,
    QueryEngineBindingV1, QueryEngineVersionV1, QueryEvidenceAvailabilityV1,
    QueryEvidenceBindingV1, QueryEvidenceDeclarationV1, QueryEvidenceKindV1,
    QueryEvidenceOutcomeV1, QueryExecutionLocusV1, QueryImplementationDeclarationV1,
    QueryProfileIdentityV1, QueryResultCoverageV1, QueryRunEnvelopeV1, QuerySettingDescriptorV1,
    QuerySourceBindingKindV1, QueryTargetBindingV1, QueryWorkerBindingV1, Sha256Digest,
    managed_frontend_contracts_v1, validate_query_settings_v1,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterReadPolicy, AdapterResult, JobExecutionContext,
    RetainedProjectionRequest,
};
#[cfg(feature = "generate-avro")]
use prisena_format_worker_runtime::{
    GenerationExecution, GenerationOutputIdentity, GenerationPlan, GenerationWrittenOutput,
    execute_generation_job,
};
#[cfg(feature = "generate-avro")]
use prisena_generator::{
    GenerationError, GenerationObserver, GenerationSpec, WriterProgress, generate_avro,
};
use prisena_model::quick_look::QuickLookRequest;
use prisena_model::{
    AvroOpenBudget, DataTypeFamily, OpenBudgetPolicy, RemoteReadBudgetPolicy, page_bounds,
};
use prisena_query::ExecutionRetentionLimits;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::adapter::DefaultFormatAdapter;
use crate::avro_source::{
    AvroSessionSource, CaptureRequest, ReadPurpose, capture_local, capture_remote,
    guarded_table_provider, prepare_read,
};
use crate::catalog::{
    AdapterContribution, AdapterFunctionDeclaration, AdapterOperationDeclaration,
    InspectionTargetKind, OperationProfiles, PrivateProfileDeclaration, PrivateProfileKind,
};
use crate::query_engine::{DataFusionSettings, execute_query_async};
use crate::session_admission::SessionAdmission;

const MIB: u64 = 1024 * 1024;
const MAX_PRIVATE_PAGE_LIMIT: usize = 500;

pub(crate) struct AvroAdapter {
    sessions: Mutex<BTreeMap<String, AvroSession>>,
    admission: Arc<SessionAdmission>,
}

impl AvroAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
        }
    }
}

#[derive(Clone)]
struct AvroSession {
    window_id: String,
    source_reference: String,
    subject: AvroSubject,
    schema: SchemaRef,
    overview: AvroFileOverview,
    source: AvroSessionSource,
    retained_bytes: u64,
    query_revision: String,
    projection_limit: usize,
    remote_read_budget: RemoteReadBudgetPolicy,
    open_policy: AvroOpenBudget,
    applied_policy: AppliedOpenBudget,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AvroFileOverview {
    session_id: String,
    source_name: String,
    source_path: String,
    source_revision: String,
    modified_at: String,
    #[serde(flatten)]
    format: AvroOverview,
}

impl DefaultFormatAdapter for AvroAdapter {
    fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
        avro_contribution()
    }

    fn execute(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        match job.operation_key.as_str() {
            "avro.open.v1" => {
                let request = decode::<AvroOpenRequest>(&job.private_request, "open")?;
                self.open(&mut job, request, context)
            }
            "avro.preview.v1" => {
                let request = decode::<PreviewRequest>(&job.private_request, "preview")?;
                self.preview(&mut job, request, context)
            }
            "avro.block-detail.v1" => {
                let request = decode::<BlockDetailRequest>(&job.private_request, "block")?;
                self.block_detail(&mut job, request, context)
            }
            "avro.query.v1" => {
                let request = decode::<QueryRequest>(&job.private_request, "query")?;
                self.query(&mut job, request, context)
            }
            #[cfg(feature = "generate-avro")]
            "avro.generate.v1" => {
                let spec = decode::<GenerationSpec>(&job.private_request, "generation")?;
                self.generate(job, spec, context)
            }
            _ => Err(AdapterFailure::new("unsupported", "operation")),
        }
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session(&request.session_id, None)?;
        let private_result = match request.operation_key.as_str() {
            "avro.header.v1" => {
                decode::<EmptyRequest>(&request.private_request, "header")?;
                let header = session.subject.header();
                encode(&serde_json::json!({
                    "overview": header.overview,
                    "writerSchemaJson": header.writer_schema_json,
                    "appliedOpenBudget": session.applied_policy,
                    "retainedAccount": retained_account(session.retained_bytes),
                }))?
            }
            "avro.schema.v1" => {
                let page = decode::<PageRequest>(&request.private_request, "schema")?;
                encode(
                    &session
                        .subject
                        .schema_page(page.offset, page.limit.min(session.projection_limit)),
                )?
            }
            "avro.blocks.v1" => {
                let page = decode::<PageRequest>(&request.private_request, "blocks")?;
                encode(
                    &session
                        .subject
                        .blocks_page(page.offset, page.limit.min(session.projection_limit)),
                )?
            }
            "avro.quick-look.v1" => {
                let request = decode::<QuickLookRequest>(&request.private_request, "quickLook")?;
                encode_leaf(quick_look_account(&session.subject, &request))?
            }
            _ => return Err(AdapterFailure::new("unsupported", "projection")),
        };
        Ok(result(private_result))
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

impl AvroAdapter {
    fn open(
        &self,
        job: &mut AdapterJob,
        request: AvroOpenRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let authority = job
            .source
            .as_ref()
            .cloned()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "source"))?;
        let open_budget = resolve_open_budget(request.open_budget, job.read_policy)?;
        let remote_read_budget = resolve_remote_read_budget(request.remote_read_budget)?;
        let open_started = Instant::now();
        let open_deadline = Duration::from_secs(job.read_policy.open_deadline_seconds);
        let session_id = format!("session-{}", job.job_id);
        let window_id = job
            .owner
            .window_id
            .clone()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        context.check_cancelled()?;
        context.report_progress("capture", 0, None);
        let capture_runtime = capture_runtime(&job.policy_revision, job.read_policy)?;
        let runtime = current_thread_runtime("open")?;

        let captured = if authority.is_remote() {
            let credential = job
                .credential
                .take()
                .ok_or_else(|| AdapterFailure::new("credentialUnavailable", "credential"))?;
            runtime.block_on(capture_remote(
                &authority,
                credential,
                &remote_read_budget,
                CaptureRequest {
                    table_member: request.table_member.as_deref(),
                    context: context.clone(),
                    policy: &open_budget,
                    runtime: &capture_runtime,
                    started: open_started,
                    deadline: open_deadline,
                    arena_id: &session_id,
                },
            ))?
        } else {
            runtime.block_on(capture_local(
                &authority,
                CaptureRequest {
                    table_member: request.table_member.as_deref(),
                    context: context.clone(),
                    policy: &open_budget,
                    runtime: &capture_runtime,
                    started: open_started,
                    deadline: open_deadline,
                    arena_id: &session_id,
                },
            ))?
        };
        context.check_cancelled()?;
        if open_started.elapsed() >= open_deadline {
            return Err(AdapterFailure::new("openDeadlineExceeded", "open"));
        }
        context.check_cancelled()?;
        let overview = AvroFileOverview {
            session_id: session_id.clone(),
            source_name: captured.source_name,
            source_path: captured.source_path,
            source_revision: captured.source_revision,
            modified_at: captured.modified_at,
            format: captured.subject.overview().clone(),
        };
        let overview_bytes = encode(&overview)?.len() as u64;
        let retained_bytes = captured
            .subject
            .retained_bytes()
            .checked_add(overview_bytes)
            .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "session"))?;
        let applied_policy = AppliedOpenBudget::new(
            &job.policy_revision,
            job.read_policy,
            open_budget.clone(),
            remote_read_budget.clone(),
        );
        let private_result = encode(&serde_json::json!({
            "schemaVersion": "prisena-avro-open-result-v1",
            "overview": overview,
            "structureCoverage": {
                "metadataEntries": captured.subject.overview().metadata_entry_count,
                "schemaNodes": captured.subject.overview().schema_node_count,
                "blocks": captured.subject.overview().block_count,
                "objects": captured.subject.overview().object_count,
                "retainedSampleBytesPerBlock": 64,
                "complete": true,
            },
            "appliedOpenBudget": applied_policy,
            "retainedAccount": retained_account(retained_bytes),
        }))?;
        let session = AvroSession {
            window_id,
            source_reference: authority.source_reference().to_owned(),
            query_revision: query_revision(&overview.source_revision),
            subject: captured.subject,
            schema: captured.schema,
            overview,
            source: captured.source,
            retained_bytes,
            projection_limit: usize::try_from(job.read_policy.evidence_window_rows)
                .unwrap_or(usize::MAX)
                .clamp(1, MAX_PRIVATE_PAGE_LIMIT),
            remote_read_budget,
            open_policy: open_budget,
            applied_policy,
        };
        let reservation = self
            .admission
            .reserve(&session_id, retained_bytes, job.read_policy)?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        if sessions.contains_key(&session_id) {
            return Err(AdapterFailure::new("duplicateSession", "session"));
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

    fn preview(
        &self,
        job: &mut AdapterJob,
        request: PreviewRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        let prepared = prepare_session_read(job, &session, context, ReadPurpose::LiveRead)?;
        let source = prepared.clone();
        let policy = session.open_policy.clone();
        let schema = Arc::clone(&session.schema);
        let total_rows = session.subject.overview().object_count;
        let requested_limit = request.limit.min(session.projection_limit);
        let runtime = current_thread_runtime("preview")?;
        let handle = runtime.handle().clone();
        let preview = runtime.block_on(async move {
            tokio::task::spawn_blocking(move || {
                let reader = source.checked_reader(&policy, handle)?;
                preview_rows(reader, schema, total_rows, request.offset, requested_limit)
            })
            .await
            .map_err(|_| AdapterFailure::new("previewFailed", "avro"))?
        })?;
        runtime.block_on(prepared.validate_final())?;
        Ok(result(encode(&preview)?))
    }

    fn block_detail(
        &self,
        job: &mut AdapterJob,
        request: BlockDetailRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        let prepared = prepare_session_read(job, &session, context, ReadPurpose::PhysicalDetail)?;
        let runtime = current_thread_runtime("block-detail")?;
        let capture = capture_runtime(&job.policy_revision, job.read_policy)?;
        let detail = runtime
            .block_on(introspect_avro_block(
                &session.subject,
                prepared.input()?,
                request.block_ordinal,
                &capture,
            ))
            .map_err(|_| AdapterFailure::new("blockDetailFailed", "avro"))?;
        runtime.block_on(prepared.validate_final())?;
        Ok(result(encode(&detail)?))
    }

    fn query(
        &self,
        job: &mut AdapterJob,
        request: QueryRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        context.check_cancelled()?;
        let session = self.session_for_job(job)?;
        let prepared = prepare_session_read(job, &session, context.clone(), ReadPurpose::Query)?;
        let provider = guarded_table_provider(
            Arc::clone(&session.schema),
            session.open_policy.clone(),
            &prepared,
        )?;
        let contribution = avro_contribution();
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
        let retention = ExecutionRetentionLimits {
            rows: usize::try_from(job.result_policy.rows).unwrap_or(usize::MAX),
            batch_summaries: usize::try_from(job.result_policy.batch_summaries)
                .unwrap_or(usize::MAX),
            cell_characters: usize::try_from(job.result_policy.cell_characters)
                .unwrap_or(usize::MAX),
        };
        context.report_progress("execute", 0, Some(2));
        let runtime = current_thread_runtime("query")?;
        let output = runtime.block_on(async {
            let output =
                execute_query_async(provider, &request.sql, &job.job_id, settings, retention).await;
            if output.is_ok() {
                prepared.validate_final().await?;
            }
            output.map_err(|_| {
                if context.is_cancelled() {
                    AdapterFailure::canceled()
                } else {
                    AdapterFailure::new("queryExecutionFailed", "datafusion")
                }
            })
        })?;
        context.check_cancelled()?;
        context.report_progress("validate", 1, Some(2));
        let private_result = encode(&serde_json::json!({
            "schemaVersion": "prisena-datafusion-query-result-v1",
            "runId": job.job_id,
            "sql": request.sql,
            "targetRevision": session.overview.source_revision,
            "engineVersion": datafusion::DATAFUSION_VERSION,
            "output": output,
        }))?;
        let execution = &output.execution;
        let total_rows = execution.total_rows;
        let retained_rows = execution.rows.len() as u64;
        let retained_cells = execution.rows.iter().map(|row| row.len() as u64).sum();
        let retained_plan_artifacts = execution.retained_plan_artifacts() as u64;
        let target_kind = job
            .target_kind
            .ok_or_else(|| AdapterFailure::new("missingQueryTarget", "query"))?;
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
                private_binding_schema: query_profile_identity("target.avro.session.v1"),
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
                total_rows,
                retained_rows,
                total_batches: execution.total_batches as u64,
                retained_batch_summaries: execution.batches.len() as u64,
                total_cells: total_rows.saturating_mul(execution.columns.len() as u64),
                retained_cells,
                total_plan_artifacts: retained_plan_artifacts,
                retained_plan_artifacts,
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
                    availability: QueryEvidenceAvailabilityV1::Available,
                    reason: None,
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

    #[cfg(feature = "generate-avro")]
    fn generate(
        &self,
        job: AdapterJob,
        spec: GenerationSpec,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        spec.validate_avro()
            .map_err(|_| AdapterFailure::new("invalidGenerationRequest", "generation"))?;
        let plan = GenerationPlan {
            outputs: spec
                .tables
                .iter()
                .map(|table| GenerationOutputIdentity {
                    output_key: format!("{}-avro", table.as_str()),
                    table: table.as_str().into(),
                    format: "avro".into(),
                    target_kind: InspectionTargetKindV1::AvroFile,
                    relative_output_path: format!("avro/{}.avro", table.as_str()),
                    relative_open_path: format!("avro/{}.avro", table.as_str()),
                })
                .collect(),
        };
        execute_generation_job(&job, &context, plan, &AvroGenerationExecutor { spec })
    }

    fn session(
        &self,
        session_id: &str,
        window_id: Option<&str>,
    ) -> Result<AvroSession, AdapterFailure> {
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "session"))?;
        let session = sessions
            .get(session_id)
            .ok_or_else(|| AdapterFailure::new("unknownSession", "session"))?;
        if window_id.is_some_and(|window| window != session.window_id) {
            return Err(AdapterFailure::new("sessionOwnerMismatch", "session"));
        }
        Ok(session.clone())
    }

    fn session_for_job(&self, job: &AdapterJob) -> Result<AvroSession, AdapterFailure> {
        let session_id = job
            .session_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingSession", "session"))?;
        let window = job
            .owner
            .window_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        self.session(session_id, Some(window))
    }
}

fn prepare_session_read(
    job: &mut AdapterJob,
    session: &AvroSession,
    context: JobExecutionContext,
    purpose: ReadPurpose,
) -> Result<crate::avro_source::PreparedAvroRead, AdapterFailure> {
    let authority = job
        .source
        .as_ref()
        .cloned()
        .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "source"))?;
    if authority.source_reference() != session.source_reference {
        return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
    }
    prepare_read(
        authority,
        job.credential.take(),
        &session.source,
        context,
        purpose,
        &session.remote_read_budget,
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AvroPreviewColumn {
    name: String,
    data_type: String,
    type_family: DataTypeFamily,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AvroPreview {
    offset: usize,
    limit: usize,
    total_rows: u64,
    columns: Vec<AvroPreviewColumn>,
    rows: Vec<Vec<serde_json::Value>>,
    warnings: Vec<String>,
}

fn preview_rows<I>(
    reader: I,
    schema: SchemaRef,
    total_rows: u64,
    offset: usize,
    requested_limit: usize,
) -> Result<AvroPreview, AdapterFailure>
where
    I: Iterator<
        Item = Result<
            datafusion::arrow::record_batch::RecordBatch,
            datafusion::arrow::error::ArrowError,
        >,
    >,
{
    let total = usize::try_from(total_rows).unwrap_or(usize::MAX);
    let (start, end, limit) = page_bounds(total, offset, requested_limit);
    let columns = schema
        .fields()
        .iter()
        .map(|field| AvroPreviewColumn {
            name: field.name().clone(),
            data_type: field.data_type().to_string(),
            type_family: DataTypeFamily::of_arrow(field.data_type()),
        })
        .collect();
    let mut rows = Vec::with_capacity(end.saturating_sub(start));
    let mut absolute = 0_usize;
    'batches: for batch in reader {
        let batch = batch.map_err(|_| AdapterFailure::new("previewFailed", "avro"))?;
        for row_index in 0..batch.num_rows() {
            if absolute >= end {
                break 'batches;
            }
            if absolute >= start {
                let row = batch
                    .columns()
                    .iter()
                    .map(|column| {
                        if column.is_null(row_index) {
                            Ok(serde_json::Value::Null)
                        } else {
                            array_value_to_string(column.as_ref(), row_index)
                                .map(|value| serde_json::Value::String(truncate_chars(&value, 512)))
                                .map_err(|_| AdapterFailure::new("previewFailed", "avro"))
                        }
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                rows.push(row);
            }
            absolute = absolute.saturating_add(1);
        }
    }
    Ok(AvroPreview {
        offset: start,
        limit,
        total_rows,
        columns,
        rows,
        warnings: Vec::new(),
    })
}

fn truncate_chars(value: &str, maximum: usize) -> String {
    let mut characters = value.chars();
    let retained = characters.by_ref().take(maximum).collect::<String>();
    if characters.next().is_some() {
        format!("{retained}…")
    } else {
        retained
    }
}

#[cfg(feature = "generate-avro")]
struct AvroGenerationExecutor {
    spec: GenerationSpec,
}

#[cfg(feature = "generate-avro")]
impl prisena_format_worker_runtime::GenerationExecutor for AvroGenerationExecutor {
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
            generate_avro(&self.spec, staging_root, &observer).map_err(generation_failure)?;
        if written.len() != plan.outputs.len() {
            return Err(AdapterFailure::new(
                "generationOutputMismatch",
                "generation",
            ));
        }
        let mut outputs = Vec::with_capacity(written.len());
        for target in written {
            context.check_cancelled()?;
            let output_key = format!("{}-avro", target.table.as_str());
            let declared = plan
                .outputs
                .iter()
                .find(|output| output.output_key == output_key)
                .ok_or_else(|| AdapterFailure::new("generationOutputMismatch", "generation"))?;
            if target.relative_path != std::path::Path::new(&declared.relative_output_path)
                || target.open_relative_path != std::path::Path::new(&declared.relative_open_path)
            {
                return Err(AdapterFailure::new(
                    "generationOutputMismatch",
                    "generation",
                ));
            }
            let readback_path = staging_root.join(&target.open_relative_path);
            let metadata = std::fs::symlink_metadata(&readback_path)
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            if !metadata.is_file() || metadata.len() != target.byte_count {
                return Err(AdapterFailure::new(
                    "generatedReadbackMismatch",
                    "generation",
                ));
            }
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&readback_path)
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            // A cloned Unix file descriptor shares its seek offset with the
            // original. Structure capture seeks throughout the OCF, so give
            // the checked Arrow reader a separately opened description that
            // still starts at byte zero.
            let input_file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&readback_path)
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            let policy = OpenBudgetPolicy::default().avro;
            let capture = generation_capture_runtime()?;
            let runtime = current_thread_runtime("generation-readback")?;
            let staged = runtime
                .block_on(stage_avro_open(
                    GeneratedAvroInput {
                        file: tokio::fs::File::from_std(input_file),
                        length: target.byte_count,
                        context: context.clone(),
                    },
                    &format!("generation-{}", target.table.as_str()),
                    &policy,
                    &capture,
                ))
                .map_err(|_| generated_readback_failure(context))?;
            let reader = checked_arrow_reader_from_bufread(
                BufReader::new(GuardedAvroReader::new(file, context.clone())),
                &policy,
            )
            .map_err(|_| generated_readback_failure(context))?;
            let mut decoded_rows = 0_u64;
            for batch in reader {
                context.check_cancelled()?;
                let batch = batch.map_err(|_| generated_readback_failure(context))?;
                decoded_rows = decoded_rows
                    .checked_add(batch.num_rows() as u64)
                    .ok_or_else(|| {
                        AdapterFailure::new("generatedReadbackMismatch", "generation")
                    })?;
            }
            validate_generated_avro_readback(
                staged.subject.overview(),
                &self.spec,
                target.row_count,
                target.byte_count,
                decoded_rows,
            )?;
            outputs.push(GenerationWrittenOutput {
                output_key,
                table: target.table.as_str().into(),
                format: target.format.as_str().into(),
                target_kind: InspectionTargetKindV1::AvroFile,
                row_count: target.row_count,
                byte_count: target.byte_count,
                relative_output_path: declared.relative_output_path.clone(),
                relative_open_path: declared.relative_open_path.clone(),
            });
        }
        Ok(GenerationExecution {
            private_result: encode(&serde_json::json!({
                "schemaVersion": "prisena-avro-generation-result-v1",
                "complete": true,
                "outputCount": outputs.len(),
                "formatOptions": self.spec.format_options.avro,
                "container": "avroObjectContainerFile",
                "readback": "checkedVendoredReader",
            }))?,
            outputs,
        })
    }
}

#[cfg(feature = "generate-avro")]
fn validate_generated_avro_readback(
    overview: &AvroOverview,
    spec: &GenerationSpec,
    row_count: u64,
    byte_count: u64,
    decoded_rows: u64,
) -> Result<(), AdapterFailure> {
    if overview.source_bytes != byte_count
        || overview.object_count != row_count
        || decoded_rows != row_count
        || overview.codec != spec.format_options.avro.codec.as_str()
        || overview.metadata_entry_count < 1
        || (row_count > 0 && overview.block_count == 0)
    {
        return Err(AdapterFailure::new(
            "generatedReadbackMismatch",
            "generation",
        ));
    }
    Ok(())
}

#[cfg(feature = "generate-avro")]
struct GuardedAvroReader<R> {
    inner: R,
    context: JobExecutionContext,
}

#[cfg(feature = "generate-avro")]
impl<R> GuardedAvroReader<R> {
    fn new(inner: R, context: JobExecutionContext) -> Self {
        Self { inner, context }
    }
}

#[cfg(feature = "generate-avro")]
impl<R: Read> Read for GuardedAvroReader<R> {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        self.context.check_cancelled().map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::Interrupted, "AVRO operation canceled")
        })?;
        self.inner.read(output)
    }
}

#[cfg(feature = "generate-avro")]
fn generated_readback_failure(context: &JobExecutionContext) -> AdapterFailure {
    if context.is_cancelled() {
        AdapterFailure::canceled()
    } else {
        AdapterFailure::new("generatedReadbackFailed", "generation")
    }
}

#[cfg(feature = "generate-avro")]
struct WorkerGenerationObserver<'a> {
    context: &'a JobExecutionContext,
    total_outputs: u32,
}

#[cfg(feature = "generate-avro")]
impl GenerationObserver for WorkerGenerationObserver<'_> {
    fn checkpoint(&self) -> Result<(), GenerationError> {
        self.context
            .check_cancelled()
            .map_err(|failure| GenerationError::new(&failure.code, failure.subject))
    }

    fn update(&self, progress: WriterProgress) {
        self.context.report_generation_progress(
            "generating",
            Some(progress.table.as_str()),
            Some(progress.format.as_str()),
            progress.rows_written,
            progress.completed_outputs,
            self.total_outputs,
        );
    }
}

#[cfg(feature = "generate-avro")]
fn generation_failure(error: GenerationError) -> AdapterFailure {
    if error.code == "canceled" {
        AdapterFailure::canceled()
    } else {
        AdapterFailure::new(&error.code, "generation")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AvroOpenRequest {
    #[serde(default)]
    open_budget: Option<AvroOpenBudget>,
    #[serde(default)]
    remote_read_budget: Option<RemoteReadBudgetPolicy>,
    #[serde(default)]
    table_member: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewRequest {
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_preview_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct QueryRequest {
    sql: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PageRequest {
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_preview_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlockDetailRequest {
    block_ordinal: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyRequest {}

fn default_preview_limit() -> usize {
    50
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
    avro: AvroOpenBudget,
    remote_read: RemoteReadBudgetPolicy,
}

impl AppliedOpenBudget {
    fn new(
        policy_revision: &str,
        policy: AdapterReadPolicy,
        avro: AvroOpenBudget,
        remote_read: RemoteReadBudgetPolicy,
    ) -> Self {
        Self {
            policy_revision: policy_revision.into(),
            scope: "workerEpoch",
            status: "applied",
            session_retained_mib: policy.session_retained_mib,
            process_retained_mib: policy.process_retained_mib,
            process_sessions: policy.process_sessions,
            open_deadline_seconds: policy.open_deadline_seconds,
            evidence_window_rows: policy.evidence_window_rows,
            avro,
            remote_read,
        }
    }
}

fn resolve_open_budget(
    requested: Option<AvroOpenBudget>,
    worker: AdapterReadPolicy,
) -> Result<AvroOpenBudget, AdapterFailure> {
    let maximum = OpenBudgetPolicy::default().avro;
    let mut policy = requested.unwrap_or_else(|| maximum.clone());
    let values = [
        policy.subject_retained_bytes,
        policy.header_bytes,
        policy.metadata_entries,
        policy.schema_nodes,
        policy.blocks,
        policy.stored_block_bytes,
        policy.decompressed_block_bytes,
    ];
    let maxima = [
        maximum.subject_retained_bytes,
        maximum.header_bytes,
        maximum.metadata_entries,
        maximum.schema_nodes,
        maximum.blocks,
        maximum.stored_block_bytes,
        maximum.decompressed_block_bytes,
    ];
    if values.contains(&0)
        || values
            .iter()
            .zip(maxima)
            .any(|(value, maximum)| *value > maximum)
    {
        return Err(AdapterFailure::new("invalidOpenBudget", "avro"));
    }
    let worker_limit = worker
        .session_retained_mib
        .checked_mul(MIB)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "session"))?;
    policy.subject_retained_bytes = policy.subject_retained_bytes.min(worker_limit);
    if policy.subject_retained_bytes == 0 {
        return Err(AdapterFailure::new("invalidOpenBudget", "session"));
    }
    Ok(policy)
}

fn resolve_remote_read_budget(
    requested: Option<RemoteReadBudgetPolicy>,
) -> Result<RemoteReadBudgetPolicy, AdapterFailure> {
    let policy = requested.unwrap_or_default();
    policy
        .validate()
        .map_err(|_| AdapterFailure::new("invalidReadPolicy", "remote"))?;
    if !remote_budget_within(&policy, &RemoteReadBudgetPolicy::default()) {
        return Err(AdapterFailure::new("invalidReadPolicy", "remote"));
    }
    Ok(policy)
}

fn remote_budget_within(policy: &RemoteReadBudgetPolicy, maximum: &RemoteReadBudgetPolicy) -> bool {
    let scalar = [
        (
            policy.connect_timeout_millis,
            maximum.connect_timeout_millis,
        ),
        (
            policy.control_attempt_timeout_millis,
            maximum.control_attempt_timeout_millis,
        ),
        (
            policy.range_attempt_timeout_millis,
            maximum.range_attempt_timeout_millis,
        ),
        (policy.retry_window_millis, maximum.retry_window_millis),
        (policy.attempts_per_request, maximum.attempts_per_request),
        (policy.maximum_range_bytes, maximum.maximum_range_bytes),
        (
            policy.sanitized_error_body_bytes,
            maximum.sanitized_error_body_bytes,
        ),
        (
            u64::from(policy.transport.client_active_attempts),
            u64::from(maximum.transport.client_active_attempts),
        ),
        (
            u64::from(policy.transport.client_pending_attempts),
            u64::from(maximum.transport.client_pending_attempts),
        ),
        (
            u64::from(policy.transport.process_active_attempts),
            u64::from(maximum.transport.process_active_attempts),
        ),
        (
            u64::from(policy.transport.process_pending_attempts),
            u64::from(maximum.transport.process_pending_attempts),
        ),
        (
            policy.transport.client_buffer_bytes,
            maximum.transport.client_buffer_bytes,
        ),
        (
            policy.transport.process_buffer_bytes,
            maximum.transport.process_buffer_bytes,
        ),
        (
            policy.transport.cache_block_bytes,
            maximum.transport.cache_block_bytes,
        ),
        (
            policy.transport.process_cache_bytes,
            maximum.transport.process_cache_bytes,
        ),
        (
            policy.transport.process_cache_entries,
            maximum.transport.process_cache_entries,
        ),
        (
            policy.transport.revision_cache_bytes,
            maximum.transport.revision_cache_bytes,
        ),
        (
            policy.transport.revision_cache_entries,
            maximum.transport.revision_cache_entries,
        ),
    ];
    scalar.iter().all(|(value, maximum)| value <= maximum)
        && [
            (
                &policy.operations.parquet_open,
                &maximum.operations.parquet_open,
            ),
            (
                &policy.operations.paimon_open,
                &maximum.operations.paimon_open,
            ),
            (
                &policy.operations.iceberg_open,
                &maximum.operations.iceberg_open,
            ),
            (
                &policy.operations.delta_open,
                &maximum.operations.delta_open,
            ),
            (&policy.operations.hudi_open, &maximum.operations.hudi_open),
            (&policy.operations.live_read, &maximum.operations.live_read),
            (&policy.operations.query, &maximum.operations.query),
            (
                &policy.operations.physical_detail,
                &maximum.operations.physical_detail,
            ),
        ]
        .into_iter()
        .all(|(value, maximum)| operation_budget_within(value, maximum))
}

fn operation_budget_within(
    value: &prisena_model::RemoteOperationBudget,
    maximum: &prisena_model::RemoteOperationBudget,
) -> bool {
    value.deadline_millis <= maximum.deadline_millis
        && value.logical_requests <= maximum.logical_requests
        && value.http_attempts <= maximum.http_attempts
        && value.source_bytes <= maximum.source_bytes
        && value.wire_body_bytes <= maximum.wire_body_bytes
        && value.unique_objects <= maximum.unique_objects
        && option_within(value.list_pages, maximum.list_pages)
        && option_within(value.list_items, maximum.list_items)
}

fn option_within(value: Option<u64>, maximum: Option<u64>) -> bool {
    match (value, maximum) {
        (None, _) => true,
        (Some(value), Some(maximum)) => value <= maximum,
        (Some(_), None) => false,
    }
}

fn retained_account(retained_bytes: u64) -> serde_json::Value {
    serde_json::json!({
        "state": "current",
        "scope": "workerSession",
        "measuredBytes": retained_bytes,
        "measurement": "avroHeaderSchemaBlockArenaV1",
        "excludes": [
            "allocatorAndOsOverhead",
            "transportBuffers",
            "runSnapshots",
            "preview",
            "engineExecution",
        ],
    })
}

fn capture_runtime(
    policy_revision: &str,
    worker: AdapterReadPolicy,
) -> Result<CaptureRuntime, AdapterFailure> {
    let policy = OpenBudgetPolicy::default();
    let worker_retained = worker
        .session_retained_mib
        .checked_mul(MIB)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "session"))?;
    let worker_deadline = worker
        .open_deadline_seconds
        .checked_mul(1_000)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "deadline"))?;
    CaptureRuntime::new(
        policy_revision,
        CaptureLimits {
            retained_bytes: policy.common.session_retained_bytes.min(worker_retained),
            accounted_high_water_bytes: policy.common.attempt_accounted_high_water_bytes,
            metadata_source_read_bytes: policy.common.metadata_source_read_bytes,
            witnessed_subjects: policy.common.witnessed_subjects,
            provider_paths: policy.common.provider_paths,
            opaque_handles: policy.common.opaque_handles,
            deadline_millis: policy.common.deadline_millis.min(worker_deadline),
            max_blocking_tasks: policy.common.max_blocking_tasks,
            max_open_subjects: policy.common.max_open_subjects,
        },
    )
    .map_err(|_| AdapterFailure::new("invalidOpenBudget", "capture"))
}

#[cfg(feature = "generate-avro")]
fn generation_capture_runtime() -> Result<CaptureRuntime, AdapterFailure> {
    let policy = OpenBudgetPolicy::default();
    CaptureRuntime::new(
        "generation-readback-v1",
        CaptureLimits {
            retained_bytes: policy.common.session_retained_bytes,
            accounted_high_water_bytes: policy.common.attempt_accounted_high_water_bytes,
            metadata_source_read_bytes: policy.common.metadata_source_read_bytes,
            witnessed_subjects: policy.common.witnessed_subjects,
            provider_paths: policy.common.provider_paths,
            opaque_handles: policy.common.opaque_handles,
            deadline_millis: policy.common.deadline_millis,
            max_blocking_tasks: policy.common.max_blocking_tasks,
            max_open_subjects: policy.common.max_open_subjects,
        },
    )
    .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))
}

#[cfg(feature = "generate-avro")]
struct GeneratedAvroInput {
    file: tokio::fs::File,
    length: u64,
    context: JobExecutionContext,
}

#[cfg(feature = "generate-avro")]
#[async_trait::async_trait]
impl AvroInput for GeneratedAvroInput {
    async fn len(&mut self) -> std::io::Result<u64> {
        Ok(self.length)
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> std::io::Result<bytes::Bytes> {
        use tokio::io::{AsyncReadExt, AsyncSeekExt};
        self.context.check_cancelled().map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::Interrupted, "Avro generation canceled")
        })?;
        let end = offset
            .checked_add(u64::try_from(length).map_err(|_| std::io::ErrorKind::InvalidInput)?)
            .ok_or(std::io::ErrorKind::InvalidInput)?;
        if end > self.length {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        self.file.seek(std::io::SeekFrom::Start(offset)).await?;
        let mut output = vec![0; length];
        self.file.read_exact(&mut output).await?;
        Ok(output.into())
    }
}

fn result(private_result: Vec<u8>) -> AdapterResult {
    AdapterResult {
        private_result,
        published_session_id: None,
        query_run: None,
        generation_result: None,
    }
}

fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8], subject: &str) -> Result<T, AdapterFailure> {
    serde_json::from_slice(bytes).map_err(|_| AdapterFailure::new("privateSchemaMismatch", subject))
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>, AdapterFailure> {
    serde_json::to_vec(value).map_err(|_| AdapterFailure::new("privateResult", "serialization"))
}

fn encode_leaf<T: Serialize>(value: Result<T, String>) -> Result<Vec<u8>, AdapterFailure> {
    encode(&value.map_err(|_| AdapterFailure::new("invalidProjection", "avro"))?)
}

fn current_thread_runtime(subject: &str) -> Result<tokio::runtime::Runtime, AdapterFailure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| AdapterFailure::new("runtimeUnavailable", subject))
}

fn avro_contribution() -> AdapterContribution {
    let frontend_digest = managed_frontend_contracts_v1()
        .into_iter()
        .find(|contract| {
            contract.format_id == "avro"
                && contract
                    .semantic_inputs
                    .iter()
                    .any(|input| input.revision == AVRO_FRONTEND_CONTRACT_REVISION_V1)
        })
        .expect("the managed catalog contains the Avro frontend contract")
        .digest_sha256;
    let frontend = PrivateProfileDeclaration {
        profile_id: "frontend.avro.v1".into(),
        kind: PrivateProfileKind::Frontend,
        sha256: frontend_digest,
    };
    let editor = profile("editor.datafusion.avro.v1", PrivateProfileKind::Editor);
    let mut profiles = vec![frontend.clone(), editor.clone()];
    let mut operation = |key: &str,
                         function_id: &str,
                         class: OperationClassV1,
                         requires: &[&str],
                         authorities: Vec<OperationAuthorityKindV1>| {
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
    let source_authorities = || {
        vec![
            OperationAuthorityKindV1::LocalFileRead,
            OperationAuthorityKindV1::LocalDirectoryRead,
            OperationAuthorityKindV1::RemoteRead,
        ]
    };
    let operations = vec![
        operation(
            "avro.recognize.v1",
            "avro.recognize",
            OperationClassV1::Control,
            &[],
            vec![],
        ),
        operation(
            "avro.open.v1",
            "avro.open",
            OperationClassV1::Open,
            &["avro.recognize.v1"],
            source_authorities(),
        ),
        operation(
            "avro.header.v1",
            "avro.header",
            OperationClassV1::RetainedProjection,
            &["avro.open.v1"],
            vec![],
        ),
        operation(
            "avro.schema.v1",
            "avro.schema",
            OperationClassV1::RetainedProjection,
            &["avro.open.v1"],
            vec![],
        ),
        operation(
            "avro.blocks.v1",
            "avro.blocks",
            OperationClassV1::RetainedProjection,
            &["avro.open.v1"],
            vec![],
        ),
        operation(
            "avro.quick-look.v1",
            "avro.quick-look",
            OperationClassV1::RetainedProjection,
            &["avro.open.v1"],
            vec![],
        ),
        operation(
            "avro.preview.v1",
            "avro.preview",
            OperationClassV1::LiveRead,
            &["avro.open.v1"],
            source_authorities(),
        ),
        operation(
            "avro.block-detail.v1",
            "avro.block-detail",
            OperationClassV1::LiveRead,
            &["avro.blocks.v1"],
            source_authorities(),
        ),
        #[cfg(feature = "query")]
        operation(
            "avro.query.v1",
            "avro.query",
            OperationClassV1::EngineExecution,
            &[],
            source_authorities(),
        ),
        #[cfg(feature = "generate-avro")]
        operation(
            "avro.generate.v1",
            "avro.generate",
            OperationClassV1::Generation,
            &[],
            vec![OperationAuthorityKindV1::OutputTransaction],
        ),
    ];
    AdapterContribution {
        adapter_id: "adapter.avro.production.v1".into(),
        format_id: "avro".into(),
        inspection_target_kinds: vec![InspectionTargetKind::AvroFile],
        functions: vec![
            function("avro.recognize", &[], &frontend.profile_id),
            function("avro.open", &["avro.recognize"], &frontend.profile_id),
            function("avro.header", &["avro.open"], &frontend.profile_id),
            function("avro.schema", &["avro.open"], &frontend.profile_id),
            function("avro.blocks", &["avro.open"], &frontend.profile_id),
            function("avro.quick-look", &["avro.open"], &frontend.profile_id),
            function("avro.preview", &["avro.open"], &frontend.profile_id),
            function("avro.block-detail", &["avro.blocks"], &frontend.profile_id),
            #[cfg(feature = "query")]
            function("avro.query", &[], &frontend.profile_id),
            #[cfg(feature = "generate-avro")]
            function("avro.generate", &[], &frontend.profile_id),
        ],
        profiles,
        operations,
        production_ready: true,
    }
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

fn production_operation(
    operation_key: &str,
    function_id: &str,
    class: OperationClassV1,
    requires: &[&str],
    required_authority: Vec<OperationAuthorityKindV1>,
    editor_profile_id: Option<String>,
    profiles: &mut Vec<PrivateProfileDeclaration>,
) -> AdapterOperationDeclaration {
    let request = profile(
        &format!("schema.{operation_key}.request"),
        PrivateProfileKind::RequestSchema,
    );
    let response = profile(
        &format!("schema.{operation_key}.result"),
        PrivateProfileKind::ResultSchema,
    );
    profiles.extend([request.clone(), response.clone()]);
    let (query, settings_profile_id, evidence_profile_ids) =
        if class == OperationClassV1::EngineExecution {
            let settings = profile(
                "settings.datafusion.avro.v1",
                PrivateProfileKind::SettingsSchema,
            );
            let evidence = [
                ("evidence.datafusion.raw.avro.v1", QueryEvidenceKindV1::Raw),
                ("evidence.datafusion.map.avro.v1", QueryEvidenceKindV1::Map),
                (
                    "evidence.datafusion.profile.avro.v1",
                    QueryEvidenceKindV1::Profile,
                ),
                (
                    "evidence.datafusion.metrics.avro.v1",
                    QueryEvidenceKindV1::Metrics,
                ),
                (
                    "evidence.datafusion.plan-only.avro.v1",
                    QueryEvidenceKindV1::PlanOnly,
                ),
            ]
            .map(|(id, kind)| (profile(id, PrivateProfileKind::Evidence), kind));
            profiles.push(settings.clone());
            profiles.extend(evidence.iter().map(|(profile, _)| profile.clone()));
            let editor = profiles
                .iter()
                .find(|profile| Some(&profile.profile_id) == editor_profile_id.as_ref())
                .expect("the AVRO Query editor profile is declared");
            let query = QueryImplementationDeclarationV1 {
                accepted_target_kinds: vec![InspectionTargetKindV1::AvroFile],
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
            response_schema_sha256: response.sha256.clone(),
            max_request_bytes: 1024 * 1024,
            max_response_bytes: crate::catalog::declared_response_bytes(class),
            cancellable: !matches!(
                class,
                OperationClassV1::RetainedProjection | OperationClassV1::Control
            ),
            requires_execution_permit: class == OperationClassV1::EngineExecution,
            required_authority,
            opened_target_kind: (class == OperationClassV1::Open)
                .then_some(InspectionTargetKindV1::AvroFile),
            query,
        },
        requires: requires.iter().map(|value| (*value).into()).collect(),
        accepted_target_kinds: vec![InspectionTargetKind::AvroFile],
        profiles: OperationProfiles {
            request_profile_id: request.profile_id,
            result_profile_id: response.profile_id,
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

fn query_profile_identity(profile_id: &str) -> QueryProfileIdentityV1 {
    QueryProfileIdentityV1 {
        profile_id: profile_id.into(),
        sha256: digest(format!("prisena-default-worker:{profile_id}").as_bytes()),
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

fn query_revision(source_revision: &str) -> String {
    if prisena_format_plugin_contract::grpc::valid_wire_id(source_revision, 160) {
        source_revision.to_owned()
    } else {
        let digest = format!("{:x}", Sha256::digest(source_revision.as_bytes()));
        format!("revision-{}", &digest[..24])
    }
}
