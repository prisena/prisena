//! The non-shipping `parquet-auditor` plugin's native adapter.
//!
//! It is an independent implementation of the plugin seam: its own
//! local-file Session model and request DTOs, its own Query table binding,
//! metadata and data Preview, and a create-only Parquet writer with readback.
//! It shares no Session or DTO with the default Parquet adapter; it uses only
//! the public Parquet leaf reader and the plugin-neutral Worker glue. Its
//! Queries run in the shared Worker Query service, which also owns the
//! development-only test controls.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(feature = "generate")]
use prisena_format_plugin_contract::InspectionTargetShapeV1;
use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_plugin_contract::{
    OperationAuthorityKindV1, OperationClassV1, PlatformIdentity,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, RetainedProjectionRequest,
};
#[cfg(feature = "generate")]
use prisena_format_worker_runtime::{
    GenerationExecution, GenerationOutputIdentity, GenerationPlan, GenerationWrittenOutput,
    execute_generation_job,
};
#[cfg(feature = "generate")]
use prisena_generator::{GenerationSpec, generate_parquet};
use prisena_model::{OpenBudgetPolicy, ParquetOpenBudget, RemoteReadBudgetPolicy};
use prisena_parquet::quick_look::{QuickLookRequest, quick_look_account};
use prisena_parquet::{
    ParquetOverview, ParquetPreviewScope, ParquetSubject, ensure_unchanged, get_column_chunks,
    get_parquet_pages, get_row_groups, inspect_parquet_file_with_control,
    inspect_parquet_page_detail_from_random_access, preview_parquet_data_from_random_access,
};
use serde::Deserialize;

use crate::adapter::{DefaultFormatAdapter, QueryTable, QueryTableRequest};
use crate::catalog::{AdapterContribution, PrivateProfileKind};
use crate::parquet_plugin_support::{
    PARQUET_FILE, WorkerCaptureControl, encode_preview_frame, parquet_operation,
    resolve_open_budget,
};
#[cfg(feature = "generate")]
use crate::parquet_plugin_support::{WorkerGenerationObserver, generation_failure};
use crate::parquet_source::{
    JobReadBudget, ReadPurpose, WorkerParquetReader, guarded_table_provider, local_open_path,
};
use crate::plugin_support::{
    current_thread_runtime, decode, encode, function, profile, query_revision,
    source_access_failure,
};
use crate::session_admission::SessionAdmission;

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

/** Non-shipping auditor: separate process and private Open result profile. */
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
                    request.scope.clone(),
                    request.offset,
                    request.limit.min(session.projection_limit),
                ))
                .map_err(|_| reader.failure_or("previewFailed", "auditor"))?;
            runtime.block_on(reader.validate_final())?;
            encode_preview_frame(&request.scope, value, job.result_policy.payload_bytes)?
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
            runtime.block_on(reader.validate_final())?;
            encode(&value)?
        };
        context.check_cancelled()?;
        Ok(AdapterResult {
            private_result,
            published_session_id: None,
            query_run: None,
            generation_result: None,
        })
    }

    /// Bind one Session's local file as this Query's table.
    fn query_table(
        &self,
        session_id: &str,
        request: QueryTableRequest,
    ) -> Result<QueryTable, AdapterFailure> {
        let session = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "auditor-session"))?
            .get(session_id)
            .cloned()
            .ok_or_else(|| AdapterFailure::new("unknownSession", "auditor-query"))?;
        if session.window_id != request.window_id {
            return Err(AdapterFailure::new("sessionOwnerMismatch", "auditor-query"));
        }
        let source = request
            .source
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
            request.context,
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
        Ok(QueryTable {
            provider: guarded_table_provider(session.subject.clone(), Arc::clone(&reader))?,
            source_revision: session.overview.source_revision.clone(),
            revision_id: session.query_revision,
            binding_profile_id: "target.parquet.auditor.session.v1",
            guard: reader,
        })
    }

    #[cfg(feature = "generate")]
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
                    target_kind: PARQUET_FILE,
                    target_shape: InspectionTargetShapeV1::File,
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
            #[cfg(feature = "generate")]
            "parquet.generate.v1" => {
                let spec = decode::<GenerationSpec>(&job.private_request, "auditor-generation")?;
                self.generate(job, spec, context)
            }
            _ => Err(AdapterFailure::new("unsupported", "auditor operation")),
        }
    }

    fn table_provider(
        &self,
        session_id: &str,
        request: QueryTableRequest,
    ) -> Result<QueryTable, AdapterFailure> {
        self.query_table(session_id, request)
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

#[cfg(feature = "generate")]
struct AuditorGenerationExecutor {
    spec: GenerationSpec,
}

#[cfg(feature = "generate")]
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
                target_kind: PARQUET_FILE,
                target_shape: InspectionTargetShapeV1::File,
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
    let editor = profile(
        "editor.datafusion.parquet-auditor.v1",
        PrivateProfileKind::Editor,
    );
    let mut profiles = vec![editor.clone()];
    let mut operation = |key, function_id, class, requires: &[&str], authorities| {
        parquet_operation(
            Some(&editor.profile_id),
            key,
            function_id,
            class,
            requires,
            authorities,
            &mut profiles,
        )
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
        #[cfg(feature = "generate")]
        operation(
            "parquet.generate.v1",
            "parquet.generate",
            OperationClassV1::Generation,
            &[],
            vec![OperationAuthorityKindV1::OutputTransaction],
        ),
    ];
    AdapterContribution {
        adapter_id: "adapter.parquet.auditor.v1".into(),
        format_id: "parquet".into(),
        inspection_target_kinds: vec![PARQUET_FILE],
        functions: vec![
            function("parquet.recognize", &[]),
            function("parquet.open", &["parquet.recognize"]),
            function("parquet.schema", &["parquet.open"]),
            function("parquet.row-groups", &["parquet.open"]),
            function("parquet.column-chunks", &["parquet.row-groups"]),
            function("parquet.pages", &["parquet.column-chunks"]),
            function("parquet.quick-look", &["parquet.open"]),
            function("parquet.preview", &["parquet.open"]),
            function("parquet.page-introspect", &["parquet.pages"]),
            #[cfg(feature = "query")]
            function("parquet.query", &[]),
            #[cfg(feature = "generate")]
            function("parquet.generate", &[]),
        ],
        profiles,
        operations,
    }
}
