use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::util::display::array_value_to_string;
use futures_util::StreamExt;
use prisena_capture::{CaptureLimits, CaptureRuntime};
use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_plugin_contract::{
    InspectionTargetKindV1, ORC_FRONTEND_CONTRACT_REVISION_V1, OperationAuthorityKindV1,
    OperationClassV1, OperationDeclarationV1, PlatformIdentity, QUERY_RUN_ENVELOPE_SCHEMA_V1,
    QueryEngineBindingV1, QueryEngineVersionV1, QueryEvidenceAvailabilityV1,
    QueryEvidenceBindingV1, QueryEvidenceDeclarationV1, QueryEvidenceKindV1,
    QueryEvidenceOutcomeV1, QueryExecutionLocusV1, QueryImplementationDeclarationV1,
    QueryProfileIdentityV1, QueryResultCoverageV1, QueryRunEnvelopeV1, QuerySettingDescriptorV1,
    QuerySourceBindingKindV1, QueryTargetBindingV1, QueryWorkerBindingV1, Sha256Digest,
    managed_frontend_contracts_v1, validate_query_settings_v1,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterReadPolicy, AdapterResult, GenerationExecution,
    GenerationOutputIdentity, GenerationPlan, GenerationWrittenOutput, JobExecutionContext,
    RetainedProjectionRequest, execute_generation_job,
};
use prisena_generator::{
    GenerationError, GenerationObserver, GenerationSpec, OrcRuntime, WriterProgress, generate_orc,
};
use prisena_model::quick_look::QuickLookRequest;
use prisena_model::{
    DataTypeFamily, OpenBudgetPolicy, OrcOpenBudget, RemoteReadBudgetPolicy, page_bounds,
};
use prisena_orc::quick_look::quick_look_account;
use prisena_orc::{
    OrcInput, OrcOpenPolicy, OrcOverview, OrcStreamDetailRequest, OrcSubject, checked_arrow_reader,
    introspect_orc_stream, stage_orc_open,
};
use prisena_query::ExecutionRetentionLimits;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::adapter::DefaultFormatAdapter;
use crate::catalog::{
    AdapterContribution, AdapterFunctionDeclaration, AdapterOperationDeclaration,
    InspectionTargetKind, OperationProfiles, PrivateProfileDeclaration, PrivateProfileKind,
};
use crate::orc_source::{
    CaptureRequest, OrcSessionSource, ReadPurpose, capture_local, capture_remote,
    guarded_table_provider, prepare_read,
};
use crate::query_engine::{DataFusionSettings, execute_query_async};
use crate::session_admission::SessionAdmission;

const MIB: u64 = 1024 * 1024;
const MAX_PRIVATE_PAGE_LIMIT: usize = 500;

pub(crate) struct OrcAdapter {
    sessions: Mutex<BTreeMap<String, OrcSession>>,
    admission: Arc<SessionAdmission>,
    helper: Option<OrcRuntime>,
}

impl OrcAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
            helper: discover_orc_resource_root()
                .and_then(|root| OrcRuntime::admit_resource_root(root).ok()),
        }
    }

    pub(crate) fn with_helper(admission: Arc<SessionAdmission>, helper: OrcRuntime) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
            helper: Some(helper),
        }
    }
}

#[derive(Clone)]
struct OrcSession {
    window_id: String,
    source_reference: String,
    subject: OrcSubject,
    schema: SchemaRef,
    overview: OrcFileOverview,
    source: OrcSessionSource,
    query_revision: String,
    projection_limit: usize,
    remote_read_budget: RemoteReadBudgetPolicy,
    open_policy: OrcOpenPolicy,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OrcFileOverview {
    session_id: String,
    source_name: String,
    source_path: String,
    source_revision: String,
    modified_at: String,
    #[serde(flatten)]
    format: OrcOverview,
}

impl DefaultFormatAdapter for OrcAdapter {
    fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
        orc_contribution()
    }

    fn execute(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        match job.operation_key.as_str() {
            "orc.open.v1" => {
                let request = decode::<OrcOpenRequest>(&job.private_request, "open")?;
                self.open(&mut job, request, context)
            }
            "orc.preview.v1" => {
                let request = decode::<PreviewRequest>(&job.private_request, "preview")?;
                self.preview(&mut job, request, context)
            }
            "orc.stream-introspect.v1" => {
                let request = decode::<StreamIntrospectRequest>(&job.private_request, "stream")?;
                self.stream_introspect(&mut job, request, context)
            }
            "orc.query.v1" => {
                let request = decode::<QueryRequest>(&job.private_request, "query")?;
                self.query(&mut job, request, context)
            }
            "orc.generate.v1" => {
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
            "orc.schema.v1" => {
                let page = decode::<PageRequest>(&request.private_request, "schema")?;
                encode(
                    &session
                        .subject
                        .schema_page(page.offset, page.limit.min(session.projection_limit)),
                )?
            }
            "orc.stripes.v1" => {
                let page = decode::<PageRequest>(&request.private_request, "stripes")?;
                encode(
                    &session
                        .subject
                        .stripes_page(page.offset, page.limit.min(session.projection_limit)),
                )?
            }
            "orc.streams.v1" => {
                let page = decode::<StreamsRequest>(&request.private_request, "streams")?;
                match page.view {
                    StreamsView::Columns => encode(&session.subject.columns_page(
                        page.stripe_ordinal,
                        page.offset,
                        page.limit.min(session.projection_limit),
                    ))?,
                    StreamsView::Streams => encode(&session.subject.streams_page(
                        page.stripe_ordinal,
                        page.column_id,
                        page.offset,
                        page.limit.min(session.projection_limit),
                    ))?,
                }
            }
            "orc.quick-look.v1" => {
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

impl OrcAdapter {
    fn open(
        &self,
        job: &mut AdapterJob,
        request: OrcOpenRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let authority = job
            .source
            .as_ref()
            .cloned()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "source"))?;
        let open_budget = resolve_open_budget(request.open_budget, job.read_policy)?;
        let open_policy = OrcOpenPolicy::from_budget(&open_budget)
            .map_err(|_| AdapterFailure::new("invalidOpenBudget", "orc"))?;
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
                    policy: open_policy,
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
                    policy: open_policy,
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
        let overview = OrcFileOverview {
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
            "schemaVersion": "prisena-orc-open-result-v1",
            "overview": overview,
            "metadataExtents": {
                "postscriptBytes": captured.subject.metadata_extents().postscript_bytes,
                "footerBytes": captured.subject.metadata_extents().footer_bytes,
                "metadataBytes": captured.subject.metadata_extents().metadata_bytes,
            },
            "structureCoverage": {
                "schemaNodes": captured.subject.overview().type_count,
                "stripes": captured.subject.overview().stripe_count,
                "columns": captured.subject.structure().columns.len(),
                "streams": captured.subject.overview().stream_count,
                "rowIndexStreams": captured.subject.overview().row_index_streams,
                "bloomStreams": captured.subject.overview().bloom_streams,
                "complete": true,
            },
            "appliedOpenBudget": applied_policy,
            "retainedAccount": retained_account(retained_bytes),
        }))?;
        let session = OrcSession {
            window_id,
            source_reference: authority.source_reference().to_owned(),
            query_revision: query_revision(&overview.source_revision),
            subject: captured.subject,
            schema: captured.schema,
            overview,
            source: captured.source,
            projection_limit: usize::try_from(job.read_policy.evidence_window_rows)
                .unwrap_or(usize::MAX)
                .clamp(1, MAX_PRIVATE_PAGE_LIMIT),
            remote_read_budget,
            open_policy,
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
        let input = prepared.input()?;
        let subject = session.subject.clone();
        let capture = capture_runtime(&job.policy_revision, job.read_policy)?;
        let total_rows = session.subject.overview().rows;
        let requested_limit = request.limit.min(session.projection_limit);
        let runtime = current_thread_runtime("preview")?;
        let preview = runtime.block_on(preview_rows(
            &subject,
            input,
            capture,
            total_rows,
            request.offset,
            requested_limit,
        ))?;
        runtime.block_on(prepared.validate_final())?;
        Ok(result(encode(&preview)?))
    }

    fn stream_introspect(
        &self,
        job: &mut AdapterJob,
        request: StreamIntrospectRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        let prepared = prepare_session_read(job, &session, context, ReadPurpose::PhysicalDetail)?;
        let runtime = current_thread_runtime("stream-introspect")?;
        let capture = capture_runtime(&job.policy_revision, job.read_policy)?;
        let detail = runtime
            .block_on(introspect_orc_stream(
                &session.subject,
                prepared.input()?,
                OrcStreamDetailRequest {
                    stripe_ordinal: request.stripe_ordinal,
                    stream_ordinal: request.stream_ordinal,
                    offset: request.offset,
                    limit: request.limit.min(session.projection_limit),
                },
                session.open_policy,
                &capture,
            ))
            .map_err(|_| AdapterFailure::new("streamIntrospectFailed", "orc"))?;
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
            session.subject.clone(),
            capture_runtime(&job.policy_revision, job.read_policy)?,
            &prepared,
        )?;
        let contribution = orc_contribution();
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
                private_binding_schema: query_profile_identity("target.orc.session.v1"),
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

    fn generate(
        &self,
        job: AdapterJob,
        spec: GenerationSpec,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        spec.validate_orc()
            .map_err(|_| AdapterFailure::new("invalidGenerationRequest", "generation"))?;
        let plan = GenerationPlan {
            outputs: spec
                .tables
                .iter()
                .map(|table| GenerationOutputIdentity {
                    output_key: format!("{}-orc", table.as_str()),
                    table: table.as_str().into(),
                    format: "orc".into(),
                    target_kind: InspectionTargetKindV1::OrcFile,
                    relative_output_path: format!("orc/{}.orc", table.as_str()),
                    relative_open_path: format!("orc/{}.orc", table.as_str()),
                })
                .collect(),
        };
        let helper = self
            .helper
            .clone()
            .ok_or_else(|| AdapterFailure::new("runtimeUnavailable", "orcHelper"))?;
        execute_generation_job(
            &job,
            &context,
            plan,
            &OrcGenerationExecutor { spec, helper },
        )
    }

    fn session(
        &self,
        session_id: &str,
        window_id: Option<&str>,
    ) -> Result<OrcSession, AdapterFailure> {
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

    fn session_for_job(&self, job: &AdapterJob) -> Result<OrcSession, AdapterFailure> {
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
    session: &OrcSession,
    context: JobExecutionContext,
    purpose: ReadPurpose,
) -> Result<crate::orc_source::PreparedOrcRead, AdapterFailure> {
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
struct OrcPreviewColumn {
    name: String,
    data_type: String,
    type_family: DataTypeFamily,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OrcPreview {
    offset: usize,
    limit: usize,
    total_rows: u64,
    columns: Vec<OrcPreviewColumn>,
    rows: Vec<Vec<serde_json::Value>>,
    warnings: Vec<String>,
}

async fn preview_rows<I: OrcInput + 'static>(
    subject: &OrcSubject,
    input: I,
    capture: CaptureRuntime,
    total_rows: u64,
    offset: usize,
    requested_limit: usize,
) -> Result<OrcPreview, AdapterFailure> {
    let total = usize::try_from(total_rows).unwrap_or(usize::MAX);
    let (start, end, limit) = page_bounds(total, offset, requested_limit);
    let mut reader = checked_arrow_reader(subject, input, capture)
        .await
        .map_err(|_| AdapterFailure::new("previewFailed", "orc"))?;
    let schema = reader.schema();
    let columns = schema
        .fields()
        .iter()
        .map(|field| OrcPreviewColumn {
            name: field.name().clone(),
            data_type: field.data_type().to_string(),
            type_family: DataTypeFamily::of_arrow(field.data_type()),
        })
        .collect();
    let mut rows = Vec::with_capacity(end.saturating_sub(start));
    let mut absolute = 0_usize;
    'batches: while let Some(batch) = reader.next().await {
        let batch = batch.map_err(|_| AdapterFailure::new("previewFailed", "orc"))?;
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
                                .map_err(|_| AdapterFailure::new("previewFailed", "orc"))
                        }
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                rows.push(row);
            }
            absolute = absolute.saturating_add(1);
        }
    }
    Ok(OrcPreview {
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

struct OrcGenerationExecutor {
    spec: GenerationSpec,
    helper: OrcRuntime,
}

impl prisena_format_worker_runtime::GenerationExecutor for OrcGenerationExecutor {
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
        let written = generate_orc(&self.spec, staging_root, &self.helper, &observer)
            .map_err(generation_failure)?;
        if written.len() != plan.outputs.len() {
            return Err(AdapterFailure::new(
                "generationOutputMismatch",
                "generation",
            ));
        }
        let mut outputs = Vec::with_capacity(written.len());
        for target in written {
            context.check_cancelled()?;
            let output_key = format!("{}-orc", target.table.as_str());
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
            let structure_file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&readback_path)
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            let reader_file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&readback_path)
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            let budget = OpenBudgetPolicy::default().orc;
            let policy = OrcOpenPolicy::from_budget(&budget)
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            let capture = generation_capture_runtime()?;
            let runtime = current_thread_runtime("generation-readback")?;
            let (overview, decoded_rows) = runtime.block_on(async {
                let staged = stage_orc_open(
                    GeneratedOrcInput {
                        file: tokio::fs::File::from_std(structure_file),
                        length: target.byte_count,
                        context: context.clone(),
                    },
                    &format!("generation-{}", target.table.as_str()),
                    policy,
                    &capture,
                )
                .await
                .map_err(|_| generated_readback_failure(context))?;
                let overview = staged.subject.overview().clone();
                let mut reader = checked_arrow_reader(
                    &staged.subject,
                    GeneratedOrcInput {
                        file: tokio::fs::File::from_std(reader_file),
                        length: target.byte_count,
                        context: context.clone(),
                    },
                    capture,
                )
                .await
                .map_err(|_| generated_readback_failure(context))?;
                let mut decoded_rows = 0_u64;
                while let Some(batch) = reader.next().await {
                    context.check_cancelled()?;
                    let batch = batch.map_err(|_| generated_readback_failure(context))?;
                    decoded_rows = decoded_rows
                        .checked_add(batch.num_rows() as u64)
                        .ok_or_else(|| {
                            AdapterFailure::new("generatedReadbackMismatch", "generation")
                        })?;
                }
                Ok::<_, AdapterFailure>((overview, decoded_rows))
            })?;
            validate_generated_orc_readback(
                &overview,
                &self.spec,
                target.row_count,
                target.byte_count,
                decoded_rows,
            )?;
            outputs.push(GenerationWrittenOutput {
                output_key,
                table: target.table.as_str().into(),
                format: target.format.as_str().into(),
                target_kind: InspectionTargetKindV1::OrcFile,
                row_count: target.row_count,
                byte_count: target.byte_count,
                relative_output_path: declared.relative_output_path.clone(),
                relative_open_path: declared.relative_open_path.clone(),
            });
        }
        Ok(GenerationExecution {
            private_result: encode(&serde_json::json!({
                "schemaVersion": "prisena-orc-generation-result-v1",
                "complete": true,
                "outputCount": outputs.len(),
                "formatOptions": self.spec.format_options.orc,
                "container": "orcFile",
                "readback": "checkedOrcReader",
                "helper": {
                    "protocolVersion": self.helper.protocol_version(),
                    "orcVersion": self.helper.orc_version(),
                    "architecture": self.helper.architecture(),
                    "inputFingerprint": self.helper.input_fingerprint(),
                },
            }))?,
            outputs,
        })
    }
}

fn validate_generated_orc_readback(
    overview: &OrcOverview,
    spec: &GenerationSpec,
    row_count: u64,
    byte_count: u64,
    decoded_rows: u64,
) -> Result<(), AdapterFailure> {
    if overview.source_bytes != byte_count
        || overview.rows != row_count
        || decoded_rows != row_count
        || !overview
            .compression
            .eq_ignore_ascii_case(spec.format_options.orc.compression.as_str())
        || (row_count > 0 && overview.stripe_count == 0)
        || (row_count > 0
            && spec.format_options.orc.row_index_stride > 0
            && overview.row_index_streams == 0)
        || (row_count > 0
            && spec.format_options.orc.bloom_columns.as_str() != "none"
            && overview.bloom_streams == 0)
    {
        return Err(AdapterFailure::new(
            "generatedReadbackMismatch",
            "generation",
        ));
    }
    Ok(())
}

fn generated_readback_failure(context: &JobExecutionContext) -> AdapterFailure {
    if context.is_cancelled() {
        AdapterFailure::canceled()
    } else {
        AdapterFailure::new("generatedReadbackFailed", "generation")
    }
}

struct WorkerGenerationObserver<'a> {
    context: &'a JobExecutionContext,
    total_outputs: u32,
}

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

fn generation_failure(error: GenerationError) -> AdapterFailure {
    if error.code == "canceled" {
        AdapterFailure::canceled()
    } else {
        AdapterFailure::new(&error.code, "generation")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OrcOpenRequest {
    #[serde(default)]
    open_budget: Option<OrcOpenBudget>,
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
struct StreamIntrospectRequest {
    stripe_ordinal: usize,
    stream_ordinal: usize,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_preview_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StreamsRequest {
    view: StreamsView,
    stripe_ordinal: usize,
    #[serde(default)]
    column_id: Option<u32>,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_preview_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum StreamsView {
    Columns,
    Streams,
}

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
    orc: OrcOpenBudget,
    remote_read: RemoteReadBudgetPolicy,
}

impl AppliedOpenBudget {
    fn new(
        policy_revision: &str,
        policy: AdapterReadPolicy,
        orc: OrcOpenBudget,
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
            orc,
            remote_read,
        }
    }
}

fn resolve_open_budget(
    requested: Option<OrcOpenBudget>,
    worker: AdapterReadPolicy,
) -> Result<OrcOpenBudget, AdapterFailure> {
    let maximum = OpenBudgetPolicy::default().orc;
    let mut policy = requested.unwrap_or_else(|| maximum.clone());
    let values = [
        policy.subject_retained_bytes,
        policy.compression_block_bytes,
        policy.types,
        policy.stripes,
        policy.streams_per_stripe,
        policy.stored_section_bytes,
        policy.decoded_section_bytes,
        policy.protobuf_fields,
        policy.protobuf_length_bytes,
    ];
    let maxima = [
        maximum.subject_retained_bytes,
        maximum.compression_block_bytes,
        maximum.types,
        maximum.stripes,
        maximum.streams_per_stripe,
        maximum.stored_section_bytes,
        maximum.decoded_section_bytes,
        maximum.protobuf_fields,
        maximum.protobuf_length_bytes,
    ];
    if values.contains(&0)
        || values
            .iter()
            .zip(maxima)
            .any(|(value, maximum)| *value > maximum)
    {
        return Err(AdapterFailure::new("invalidOpenBudget", "orc"));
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
        "measurement": "orcSchemaStripeStreamArenaV1",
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

struct GeneratedOrcInput {
    file: tokio::fs::File,
    length: u64,
    context: JobExecutionContext,
}

#[async_trait::async_trait]
impl OrcInput for GeneratedOrcInput {
    async fn len(&mut self) -> std::io::Result<u64> {
        Ok(self.length)
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> std::io::Result<bytes::Bytes> {
        use tokio::io::{AsyncReadExt, AsyncSeekExt};
        self.context.check_cancelled().map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::Interrupted, "Orc generation canceled")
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

/// Resolve only the helper sibling copied beside the selected Format Plugin
/// tree. The Worker never consults PATH, environment variables, or a source
/// checkout for a generation executable.
fn discover_orc_resource_root() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    executable.ancestors().find_map(|ancestor| {
        if ancestor.file_name()?.to_str()? == "format-plugins" {
            ancestor.parent().map(|parent| parent.join("orc-generator"))
        } else {
            None
        }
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

fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8], subject: &str) -> Result<T, AdapterFailure> {
    serde_json::from_slice(bytes).map_err(|_| AdapterFailure::new("privateSchemaMismatch", subject))
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>, AdapterFailure> {
    serde_json::to_vec(value).map_err(|_| AdapterFailure::new("privateResult", "serialization"))
}

fn encode_leaf<T: Serialize>(value: Result<T, String>) -> Result<Vec<u8>, AdapterFailure> {
    encode(&value.map_err(|_| AdapterFailure::new("invalidProjection", "orc"))?)
}

fn current_thread_runtime(subject: &str) -> Result<tokio::runtime::Runtime, AdapterFailure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| AdapterFailure::new("runtimeUnavailable", subject))
}

fn orc_contribution() -> AdapterContribution {
    let frontend_digest = managed_frontend_contracts_v1()
        .into_iter()
        .find(|contract| {
            contract.format_id == "orc"
                && contract
                    .semantic_inputs
                    .iter()
                    .any(|input| input.revision == ORC_FRONTEND_CONTRACT_REVISION_V1)
        })
        .expect("the managed catalog contains the Orc frontend contract")
        .digest_sha256;
    let frontend = PrivateProfileDeclaration {
        profile_id: "frontend.orc.v1".into(),
        kind: PrivateProfileKind::Frontend,
        sha256: frontend_digest,
    };
    let editor = profile("editor.datafusion.orc.v1", PrivateProfileKind::Editor);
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
            "orc.recognize.v1",
            "orc.recognize",
            OperationClassV1::Control,
            &[],
            vec![],
        ),
        operation(
            "orc.open.v1",
            "orc.open",
            OperationClassV1::Open,
            &["orc.recognize.v1"],
            source_authorities(),
        ),
        operation(
            "orc.schema.v1",
            "orc.schema",
            OperationClassV1::RetainedProjection,
            &["orc.open.v1"],
            vec![],
        ),
        operation(
            "orc.stripes.v1",
            "orc.stripes",
            OperationClassV1::RetainedProjection,
            &["orc.open.v1"],
            vec![],
        ),
        operation(
            "orc.streams.v1",
            "orc.streams",
            OperationClassV1::RetainedProjection,
            &["orc.stripes.v1"],
            vec![],
        ),
        operation(
            "orc.quick-look.v1",
            "orc.quick-look",
            OperationClassV1::RetainedProjection,
            &["orc.open.v1"],
            vec![],
        ),
        operation(
            "orc.preview.v1",
            "orc.preview",
            OperationClassV1::LiveRead,
            &["orc.open.v1"],
            source_authorities(),
        ),
        operation(
            "orc.stream-introspect.v1",
            "orc.stream-introspect",
            OperationClassV1::LiveRead,
            &["orc.streams.v1"],
            source_authorities(),
        ),
        operation(
            "orc.query.v1",
            "orc.query",
            OperationClassV1::EngineExecution,
            &[],
            source_authorities(),
        ),
        operation(
            "orc.generate.v1",
            "orc.generate",
            OperationClassV1::Generation,
            &[],
            vec![OperationAuthorityKindV1::OutputTransaction],
        ),
    ];
    AdapterContribution {
        adapter_id: "adapter.orc.production.v1".into(),
        format_id: "orc".into(),
        inspection_target_kinds: vec![InspectionTargetKind::OrcFile],
        functions: vec![
            function("orc.recognize", &[], &frontend.profile_id),
            function("orc.open", &["orc.recognize"], &frontend.profile_id),
            function("orc.schema", &["orc.open"], &frontend.profile_id),
            function("orc.stripes", &["orc.open"], &frontend.profile_id),
            function("orc.streams", &["orc.stripes"], &frontend.profile_id),
            function("orc.quick-look", &["orc.open"], &frontend.profile_id),
            function("orc.preview", &["orc.open"], &frontend.profile_id),
            function(
                "orc.stream-introspect",
                &["orc.streams"],
                &frontend.profile_id,
            ),
            function("orc.query", &[], &frontend.profile_id),
            function("orc.generate", &[], &frontend.profile_id),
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
                "settings.datafusion.orc.v1",
                PrivateProfileKind::SettingsSchema,
            );
            let evidence = [
                ("evidence.datafusion.raw.orc.v1", QueryEvidenceKindV1::Raw),
                ("evidence.datafusion.map.orc.v1", QueryEvidenceKindV1::Map),
                (
                    "evidence.datafusion.profile.orc.v1",
                    QueryEvidenceKindV1::Profile,
                ),
                (
                    "evidence.datafusion.metrics.orc.v1",
                    QueryEvidenceKindV1::Metrics,
                ),
                (
                    "evidence.datafusion.plan-only.orc.v1",
                    QueryEvidenceKindV1::PlanOnly,
                ),
            ]
            .map(|(id, kind)| (profile(id, PrivateProfileKind::Evidence), kind));
            profiles.push(settings.clone());
            profiles.extend(evidence.iter().map(|(profile, _)| profile.clone()));
            let editor = profiles
                .iter()
                .find(|profile| Some(&profile.profile_id) == editor_profile_id.as_ref())
                .expect("the ORC Query editor profile is declared");
            let query = QueryImplementationDeclarationV1 {
                accepted_target_kinds: vec![InspectionTargetKindV1::OrcFile],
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
            max_response_bytes: 2 * 1024 * 1024,
            cancellable: !matches!(
                class,
                OperationClassV1::RetainedProjection | OperationClassV1::Control
            ),
            requires_execution_permit: class == OperationClassV1::EngineExecution,
            required_authority,
            opened_target_kind: (class == OperationClassV1::Open)
                .then_some(InspectionTargetKindV1::OrcFile),
            query,
        },
        requires: requires.iter().map(|value| (*value).into()).collect(),
        accepted_target_kinds: vec![InspectionTargetKind::OrcFile],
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
