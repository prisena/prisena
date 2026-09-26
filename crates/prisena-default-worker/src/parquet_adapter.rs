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
    AdapterFailure, AdapterJob, AdapterReadPolicy, AdapterResult, JobExecutionContext,
    RetainedProjectionRequest,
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
    ParquetOverview, ParquetPreviewScope, ParquetSubject, RemoteParquetOverviewProvenance,
    ensure_unchanged, get_column_chunks, get_parquet_pages, get_row_groups,
    inspect_parquet_file_from_random_access, inspect_parquet_file_with_control,
    inspect_parquet_page_detail_from_random_access, preview_parquet_data_from_random_access,
};
use prisena_query::ExecutionRetentionLimits;
use serde::{Deserialize, Serialize};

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
    JobReadBudget, ReadPurpose, RemoteObjectBinding, RemoteRevision, WorkerParquetReader,
    guarded_table_provider, local_open_path,
};
use crate::query_engine::{DataFusionQueryOutput, DataFusionSettings, execute_query_async};
use crate::session_admission::SessionAdmission;

const MAX_PRIVATE_PAGE_LIMIT: usize = 500;

pub(crate) struct ParquetAdapter {
    sessions: Mutex<BTreeMap<String, ParquetSession>>,
    admission: Arc<SessionAdmission>,
}

impl ParquetAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
        }
    }
}

#[derive(Clone)]
struct ParquetSession {
    window_id: String,
    source_reference: String,
    subject: ParquetSubject,
    overview: ParquetOverview,
    source: SessionSource,
    retained_bytes: u64,
    query_revision: String,
    projection_limit: usize,
    remote_read_budget: RemoteReadBudgetPolicy,
    applied_policy: AppliedOpenBudget,
}

#[derive(Clone)]
enum SessionSource {
    Local,
    Remote {
        table_member: Option<String>,
        relative_key: String,
        revision: RemoteRevision,
    },
}

impl DefaultFormatAdapter for ParquetAdapter {
    fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
        parquet_contribution()
    }

    fn execute(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        match job.operation_key.as_str() {
            "parquet.open.v1" => {
                let request = decode::<ParquetOpenRequest>(&job.private_request, "open")?;
                self.open(&mut job, request, context)
            }
            "parquet.preview.v1" => {
                let request = decode::<PreviewRequest>(&job.private_request, "preview")?;
                self.preview(&mut job, request, context)
            }
            "parquet.page-introspect.v1" => {
                let request = decode::<PageIntrospectRequest>(&job.private_request, "page")?;
                self.page_introspect(&mut job, request, context)
            }
            "parquet.query.v1" => {
                let request = decode::<QueryRequest>(&job.private_request, "query")?;
                self.query(&mut job, request, context)
            }
            #[cfg(feature = "generate-parquet")]
            "parquet.generate.v1" => {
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
            "parquet.schema.v1" => {
                decode::<EmptyRequest>(&request.private_request, "schema")?;
                encode(&serde_json::json!({
                    "status": "available",
                    "items": session.overview.schema,
                    "appliedOpenBudget": session.applied_policy,
                    "retainedAccount": retained_account(session.retained_bytes),
                }))?
            }
            "parquet.row-groups.v1" => {
                let page = decode::<PageRequest>(&request.private_request, "rowGroups")?;
                encode_leaf(get_row_groups(
                    &session.subject,
                    page.offset,
                    page.limit.min(session.projection_limit),
                ))?
            }
            "parquet.column-chunks.v1" => {
                let page = decode::<ColumnPageRequest>(&request.private_request, "columnChunks")?;
                encode_leaf(get_column_chunks(
                    &session.subject,
                    page.row_group,
                    page.offset,
                    page.limit.min(session.projection_limit),
                ))?
            }
            "parquet.pages.v1" => {
                let page = decode::<PhysicalPageRequest>(&request.private_request, "pages")?;
                encode_leaf(get_parquet_pages(
                    &session.subject,
                    page.row_group,
                    page.column,
                    page.offset,
                    page.limit.min(session.projection_limit),
                ))?
            }
            "parquet.quick-look.v1" => {
                let quick_look = decode::<QuickLookRequest>(&request.private_request, "quickLook")?;
                encode_leaf(quick_look_account(&session.subject, &quick_look))?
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

impl ParquetAdapter {
    fn open(
        &self,
        job: &mut AdapterJob,
        request: ParquetOpenRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let source = job
            .source
            .as_ref()
            .cloned()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "source"))?;
        let open_budget = resolve_open_budget(request.open_budget, job.read_policy)?;
        let remote_read_budget = resolve_remote_read_budget(request.remote_read_budget)?;
        let table_member = request.table_member.as_deref();
        let session_id = format!("session-{}", job.job_id);
        let window_id = job
            .owner
            .window_id
            .clone()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        let process_headroom = self.admission.retained_headroom(job.read_policy)?;
        context.check_cancelled()?;
        context.report_progress("capture", 0, None);

        let (subject, mut overview, session_source) = if source.is_remote() {
            let credential = job
                .credential
                .take()
                .ok_or_else(|| AdapterFailure::new("credentialUnavailable", "credential"))?;
            let binding =
                RemoteObjectBinding::bind(&source, credential, table_member, &remote_read_budget)?;
            let read_budget = JobReadBudget::new(
                context.clone(),
                ReadPurpose::Open,
                &remote_read_budget,
                Some(Duration::from_secs(job.read_policy.open_deadline_seconds)),
            )?;
            let runtime = current_thread_runtime("open")?;
            let revision = runtime.block_on(binding.observe_revision(&read_budget))?;
            let provenance = RemoteParquetOverviewProvenance {
                source_name: binding.source_name(),
                source_path: binding.display_path(),
                source_revision: revision.source_revision(),
                modified_at: revision.modified_at(),
            };
            let reader = WorkerParquetReader::remote(
                binding.clone(),
                revision.clone(),
                None,
                Arc::clone(&read_budget),
            );
            let captured = runtime.block_on(inspect_parquet_file_from_random_access(
                reader.as_ref(),
                provenance,
                0,
                &open_budget,
            ));
            let (subject, overview) =
                captured.map_err(|_| reader.failure_or("parquetCaptureFailed", "open"))?;
            runtime.block_on(reader.validate_final())?;
            let relative_key = binding.relative_key().to_owned();
            (
                subject,
                overview,
                SessionSource::Remote {
                    table_member: request.table_member.clone(),
                    relative_key,
                    revision,
                },
            )
        } else {
            let path = local_open_path(&source, table_member)?;
            let capture = Arc::new(WorkerCaptureControl::new(
                context.clone(),
                Duration::from_secs(job.read_policy.open_deadline_seconds),
                OpenBudgetPolicy::default()
                    .common
                    .metadata_source_read_bytes,
                process_headroom,
            ));
            let captured =
                inspect_parquet_file_with_control(&path, 0, &open_budget, capture.clone());
            let (subject, overview) = captured.map_err(|_| {
                if context.is_cancelled() {
                    AdapterFailure::canceled()
                } else {
                    capture.failure_or("parquetCaptureFailed", "open")
                }
            })?;
            context.authorize_read_attempt()?;
            source
                .authorize_local_path(subject.path())
                .map_err(source_access_failure)?;
            ensure_unchanged(&subject)
                .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
            context.admit_read_completion()?;
            (subject, overview, SessionSource::Local)
        };
        context.check_cancelled()?;
        overview.session_id = session_id.clone();
        let overview_bytes = serde_json::to_vec(&overview)
            .map_err(|_| AdapterFailure::new("privateResult", "overview"))?
            .len() as u64;
        let retained_bytes = subject
            .retained_bytes()
            .checked_add(overview_bytes)
            .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "session"))?;
        let applied_policy = AppliedOpenBudget::new(
            &job.policy_revision,
            job.read_policy,
            open_budget.clone(),
            remote_read_budget.clone(),
        );
        let counts = subject.structure_counts();
        let private_result = encode(&serde_json::json!({
            "schemaVersion": "prisena-parquet-open-result-v1",
            "overview": overview,
            "structureCoverage": {
                "rowGroups": counts.row_groups,
                "columnChunks": counts.column_chunks,
                "pages": counts.pages,
                "complete": true,
            },
            "appliedOpenBudget": applied_policy,
            "retainedAccount": retained_account(retained_bytes),
        }))?;
        let query_revision = query_revision(&overview.source_revision);
        let session = ParquetSession {
            window_id,
            source_reference: source.source_reference().to_owned(),
            subject,
            overview,
            source: session_source,
            retained_bytes,
            query_revision,
            projection_limit: usize::try_from(job.read_policy.evidence_window_rows)
                .unwrap_or(usize::MAX)
                .clamp(1, MAX_PRIVATE_PAGE_LIMIT),
            remote_read_budget,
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
        let reader = prepare_reader(job, &session, context, ReadPurpose::LiveRead)?;
        let runtime = current_thread_runtime("preview")?;
        let preview = runtime
            .block_on(preview_parquet_data_from_random_access(
                &session.subject,
                reader.as_random_access(),
                request.scope,
                request.offset,
                request.limit,
            ))
            .map_err(|_| reader.failure_or("previewFailed", "parquet"))?;
        runtime.block_on(reader.validate_final())?;
        Ok(result(encode(&preview)?))
    }

    fn page_introspect(
        &self,
        job: &mut AdapterJob,
        request: PageIntrospectRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        let reader = prepare_reader(job, &session, context, ReadPurpose::LiveRead)?;
        let runtime = current_thread_runtime("page-introspect")?;
        let detail = runtime
            .block_on(inspect_parquet_page_detail_from_random_access(
                &session.subject,
                reader.as_random_access(),
                request.row_group,
                request.column,
                request.page,
            ))
            .map_err(|_| reader.failure_or("pageIntrospectionFailed", "parquet"))?;
        runtime.block_on(reader.validate_final())?;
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
        let reader = prepare_reader(job, &session, context.clone(), ReadPurpose::Query)?;
        let provider = guarded_table_provider(session.subject.clone(), Arc::clone(&reader))?;
        let contribution = parquet_contribution();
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
        let mut settings = DataFusionSettings::decode(engine_settings)
            .map_err(|_| AdapterFailure::new("querySettingsInvalid", "settings"))?;
        // A Cartesian join may otherwise emit one enormous intermediate batch,
        // keeping the executor from observing this Job's cancellation token.
        settings.enforce_batch_size_in_joins = true;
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
            tokio::select! {
                biased;
                _ = context.cancelled() => Err(AdapterFailure::canceled()),
                output = async {
                    let output = execute_query_async(
                        provider, &request.sql, &job.job_id, settings, retention,
                    ).await;
                    if output.is_ok() {
                        reader.validate_final().await?;
                    }
                    output.map_err(|_| reader.failure_or("queryExecutionFailed", "datafusion"))
                } => output,
            }
        })?;
        context.check_cancelled()?;
        context.report_progress("validate", 1, Some(2));
        let private_result = encode_query_result(
            &QueryResult {
                schema_version: "prisena-datafusion-query-result-v1",
                run_id: &job.job_id,
                sql: &request.sql,
                target_revision: &session.overview.source_revision,
                engine_version: datafusion::DATAFUSION_VERSION,
                output: &output,
            },
            job.result_policy.payload_bytes,
        )?;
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
                private_binding_schema: query_profile_identity("target.parquet.session.v1"),
                revision: session.query_revision.clone(),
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

    #[cfg(feature = "generate-parquet")]
    fn generate(
        &self,
        job: AdapterJob,
        spec: GenerationSpec,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        spec.validate_parquet()
            .map_err(|_| AdapterFailure::new("invalidGenerationRequest", "generation"))?;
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
        let executor = ParquetGenerationExecutor { spec };
        execute_generation_job(&job, &context, plan, &executor)
    }

    fn session(
        &self,
        session_id: &str,
        window_id: Option<&str>,
    ) -> Result<ParquetSession, AdapterFailure> {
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

    fn session_for_job(&self, job: &AdapterJob) -> Result<ParquetSession, AdapterFailure> {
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

fn prepare_reader(
    job: &mut AdapterJob,
    session: &ParquetSession,
    context: JobExecutionContext,
    purpose: ReadPurpose,
) -> Result<Arc<WorkerParquetReader>, AdapterFailure> {
    let source = job
        .source
        .as_ref()
        .cloned()
        .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "source"))?;
    if source.source_reference() != session.source_reference {
        return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
    }
    let budget = JobReadBudget::new(context, purpose, &session.remote_read_budget, None)?;
    match &session.source {
        SessionSource::Local => {
            source
                .authorize_local_path(session.subject.path())
                .map_err(source_access_failure)?;
            ensure_unchanged(&session.subject)
                .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
            Ok(WorkerParquetReader::local(
                source,
                session.subject.path().to_owned(),
                session.subject.clone(),
                session.overview.file_size,
                budget,
            ))
        }
        SessionSource::Remote {
            table_member,
            relative_key,
            revision,
        } => {
            let credential = job
                .credential
                .take()
                .ok_or_else(|| AdapterFailure::new("credentialUnavailable", "credential"))?;
            let binding = RemoteObjectBinding::bind(
                &source,
                credential,
                table_member.as_deref(),
                &session.remote_read_budget,
            )?;
            if binding.relative_key() != relative_key {
                return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
            }
            Ok(WorkerParquetReader::remote(
                binding,
                revision.clone(),
                Some(session.subject.clone()),
                budget,
            ))
        }
    }
}

#[cfg(feature = "generate-parquet")]
struct ParquetGenerationExecutor {
    spec: GenerationSpec,
}

#[cfg(feature = "generate-parquet")]
impl prisena_format_worker_runtime::GenerationExecutor for ParquetGenerationExecutor {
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
            return Err(AdapterFailure::new(
                "generationOutputMismatch",
                "generation",
            ));
        }
        let open_policy = OpenBudgetPolicy::default().parquet;
        let mut outputs = Vec::with_capacity(written.len());
        for target in written {
            context.check_cancelled()?;
            let output_key = format!("{}-parquet", target.table.as_str());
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
            let (subject, overview) =
                prisena_parquet::inspect_parquet_file_with_policy(&readback_path, 0, &open_policy)
                    .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            ensure_unchanged(&subject)
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            if overview.row_count != target.row_count {
                return Err(AdapterFailure::new(
                    "generatedReadbackMismatch",
                    "generation",
                ));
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
                "schemaVersion": "prisena-parquet-generation-result-v1",
                "complete": true,
                "outputCount": outputs.len(),
                "formatOptions": self.spec.format_options.parquet,
            }))?,
            outputs,
        })
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ParquetOpenRequest {
    #[serde(default)]
    table_member: Option<String>,
    #[serde(default)]
    open_budget: Option<ParquetOpenBudget>,
    #[serde(default)]
    remote_read_budget: Option<RemoteReadBudgetPolicy>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewRequest {
    scope: ParquetPreviewScope,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_preview_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PageIntrospectRequest {
    row_group: usize,
    column: usize,
    page: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct QueryRequest {
    sql: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct QueryResult<'a> {
    schema_version: &'static str,
    run_id: &'a str,
    sql: &'a str,
    target_revision: &'a str,
    engine_version: &'static str,
    output: &'a DataFusionQueryOutput,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyRequest {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PageRequest {
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_projection_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ColumnPageRequest {
    row_group: usize,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_projection_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PhysicalPageRequest {
    row_group: usize,
    column: usize,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_projection_limit")]
    limit: usize,
}

fn default_preview_limit() -> usize {
    50
}

fn default_projection_limit() -> usize {
    100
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
    parquet: ParquetOpenBudget,
    remote_read: RemoteReadBudgetPolicy,
}

impl AppliedOpenBudget {
    fn new(
        policy_revision: &str,
        policy: AdapterReadPolicy,
        parquet: ParquetOpenBudget,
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
            parquet,
            remote_read,
        }
    }
}

fn resolve_remote_read_budget(
    requested: Option<RemoteReadBudgetPolicy>,
) -> Result<RemoteReadBudgetPolicy, AdapterFailure> {
    let policy = requested.unwrap_or_default();
    policy
        .validate()
        .map_err(|_| AdapterFailure::new("invalidReadPolicy", "remote"))?;
    let maximum = RemoteReadBudgetPolicy::default();
    if !remote_budget_within(&policy, &maximum) {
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
        "measurement": "parquetArenaAndOverviewV1",
        "excludes": [
            "allocatorAndOsOverhead",
            "transportAndRangeBuffers",
            "runSnapshots",
            "previewAndDetail",
            "engineExecution",
        ],
    })
}

fn result(private_result: Vec<u8>) -> AdapterResult {
    AdapterResult {
        private_result,
        published_session_id: None,
        query_run: None,
        generation_result: None,
    }
}

fn encode_leaf<T: Serialize>(value: Result<T, String>) -> Result<Vec<u8>, AdapterFailure> {
    encode(&value.map_err(|_| AdapterFailure::new("invalidProjection", "parquet"))?)
}

fn parquet_contribution() -> AdapterContribution {
    let frontend = parquet_frontend_profile();
    let editor = profile("editor.datafusion.parquet.v1", PrivateProfileKind::Editor);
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
            source_authorities(),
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
            source_authorities(),
        ),
        operation(
            "parquet.page-introspect.v1",
            "parquet.page-introspect",
            OperationClassV1::LiveRead,
            &["parquet.pages.v1"],
            source_authorities(),
        ),
        #[cfg(feature = "query")]
        operation(
            "parquet.query.v1",
            "parquet.query",
            OperationClassV1::EngineExecution,
            &[],
            source_authorities(),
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
    crate::parquet_plugin_support::bind_parquet_wire_contract(
        AdapterContribution {
            adapter_id: "adapter.parquet.production.v1".into(),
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
        "parquet",
        include_str!("../../../plugins/formats/parquet/wire-contract.json"),
    )
}
