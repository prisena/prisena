//! The non-shipping `parquet-verifier` plugin's native adapter.
//!
//! It is an independent implementation of the plugin seam: its own
//! local-file Session model and Open DTO, its own Query table binding and a
//! create-only Parquet writer with readback. It shares no Session or DTO with
//! the default Parquet adapter; it uses only the public Parquet leaf reader
//! and the plugin-neutral Worker glue. Its Queries run in the shared Worker
//! Query service, which also owns the development-only test controls.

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
use prisena_parquet::{
    ParquetOverview, ParquetSubject, ensure_unchanged, inspect_parquet_file_with_control,
};
use serde::Deserialize;

use crate::adapter::{DefaultFormatAdapter, QueryTable, QueryTableRequest};
use crate::catalog::{AdapterContribution, PrivateProfileKind};
use crate::parquet_plugin_support::{
    PARQUET_FILE, WorkerCaptureControl, parquet_operation, resolve_open_budget,
};
#[cfg(feature = "generate")]
use crate::parquet_plugin_support::{WorkerGenerationObserver, generation_failure};
use crate::parquet_source::{
    JobReadBudget, ReadPurpose, WorkerParquetReader, guarded_table_provider, local_open_path,
};
use crate::plugin_support::{
    decode, encode, function, profile, query_revision, source_access_failure,
};
use crate::session_admission::SessionAdmission;

/// The host-owned Open request fields this plugin accepts; it serves only a
/// standalone local file, so a table member or remote read is refused.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct VerifierOpenRequest {
    #[serde(default)]
    table_member: Option<String>,
    #[serde(default)]
    open_budget: Option<ParquetOpenBudget>,
    #[serde(default, rename = "remoteReadBudget")]
    _remote_read_budget: Option<RemoteReadBudgetPolicy>,
}

/** Non-shipping verifier: separate process and private Open result profile. */
pub(crate) struct ParquetVerifierAdapter {
    sessions: Mutex<BTreeMap<String, VerifierSession>>,
    admission: Arc<SessionAdmission>,
}

#[derive(Clone)]
struct VerifierSession {
    window_id: String,
    source_reference: String,
    subject: ParquetSubject,
    overview: ParquetOverview,
    query_revision: String,
}

impl ParquetVerifierAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
        }
    }

    fn open_local(
        &self,
        job: &mut AdapterJob,
        request: VerifierOpenRequest,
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
                "verifier-local-file",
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
                        capture.failure_or("parquetCaptureFailed", "verifier-open")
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
        let private_result = encode(&serde_json::json!({
            "schemaVersion": "prisena-parquet-verifier-open-result-v1",
            "overview": {
                "verifierModel": "parquet-verifier-open-v1",
                "sessionId": overview.session_id,
                "sourceName": overview.source_name,
                "sourcePath": overview.source_path,
                "sourceRevision": overview.source_revision,
                "fileSize": overview.file_size,
                "modifiedAt": overview.modified_at,
                "warnings": overview.warnings,
            },
        }))?;
        let query_revision = query_revision(&overview.source_revision);
        let session = VerifierSession {
            window_id,
            source_reference: source.source_reference().to_owned(),
            subject,
            overview,
            query_revision,
        };
        let reservation = self
            .admission
            .reserve(&session_id, retained_bytes, job.read_policy)?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "verifier-session"))?;
        if sessions.contains_key(&session_id) {
            return Err(AdapterFailure::new("duplicateSession", "verifier-session"));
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

    /// Bind one Session's local file as this Query's table.
    fn query_table(
        &self,
        session_id: &str,
        request: QueryTableRequest,
    ) -> Result<QueryTable, AdapterFailure> {
        let session = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "verifier-session"))?
            .get(session_id)
            .cloned()
            .ok_or_else(|| AdapterFailure::new("unknownSession", "verifier-query"))?;
        if session.window_id != request.window_id {
            return Err(AdapterFailure::new(
                "sessionOwnerMismatch",
                "verifier-query",
            ));
        }
        let source = request
            .source
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "verifier-query"))?;
        if source.is_remote() || source.source_reference() != session.source_reference {
            return Err(AdapterFailure::new(
                "sessionSourceMismatch",
                "verifier-query",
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
            binding_profile_id: "target.parquet.verifier.session.v1",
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
            .map_err(|_| AdapterFailure::new("invalidGenerationRequest", "verifier"))?;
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
        execute_generation_job(&job, &context, plan, &VerifierGenerationExecutor { spec })
    }
}

impl DefaultFormatAdapter for ParquetVerifierAdapter {
    fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
        verifier_contribution()
    }

    fn execute(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        match job.operation_key.as_str() {
            "parquet.open.v1" => {
                let request = decode::<VerifierOpenRequest>(&job.private_request, "verifier-open")?;
                self.open_local(&mut job, request, context)
            }
            #[cfg(feature = "generate")]
            "parquet.generate.v1" => {
                let spec = decode::<GenerationSpec>(&job.private_request, "verifier-generation")?;
                self.generate(job, spec, context)
            }
            _ => Err(AdapterFailure::new("unsupported", "verifier operation")),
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
        _request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        Err(AdapterFailure::new(
            "unsupported",
            "verifier retained projection",
        ))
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
struct VerifierGenerationExecutor {
    spec: GenerationSpec,
}

#[cfg(feature = "generate")]
impl prisena_format_worker_runtime::GenerationExecutor for VerifierGenerationExecutor {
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
            return Err(AdapterFailure::new("generationOutputMismatch", "verifier"));
        }
        let mut outputs = Vec::with_capacity(written.len());
        for target in written {
            context.check_cancelled()?;
            let output_key = format!("{}-parquet", target.table.as_str());
            let declared = plan
                .outputs
                .iter()
                .find(|output| output.output_key == output_key)
                .ok_or_else(|| AdapterFailure::new("generationOutputMismatch", "verifier"))?;
            if target.relative_path != std::path::Path::new(&declared.relative_output_path)
                || target.open_relative_path != std::path::Path::new(&declared.relative_open_path)
            {
                return Err(AdapterFailure::new("generationOutputMismatch", "verifier"));
            }
            let readback = staging_root.join(&target.open_relative_path);
            let (subject, overview) = prisena_parquet::inspect_parquet_file_with_policy(
                &readback,
                0,
                &OpenBudgetPolicy::default().parquet,
            )
            .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "verifier"))?;
            ensure_unchanged(&subject)
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "verifier"))?;
            if overview.row_count != target.row_count {
                return Err(AdapterFailure::new("generatedReadbackMismatch", "verifier"));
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
                "schemaVersion": "prisena-parquet-verifier-generation-result-v1",
                "complete": true,
                "outputCount": outputs.len(),
            }))?,
            outputs,
        })
    }
}

fn verifier_contribution() -> AdapterContribution {
    let editor = profile(
        "editor.datafusion.parquet-verifier.v1",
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
        adapter_id: "adapter.parquet.verifier.v1".into(),
        format_id: "parquet".into(),
        inspection_target_kinds: vec![PARQUET_FILE],
        functions: vec![
            function("parquet.recognize", &[]),
            function("parquet.open", &["parquet.recognize"]),
            #[cfg(feature = "query")]
            function("parquet.query", &[]),
            #[cfg(feature = "generate")]
            function("parquet.generate", &[]),
        ],
        profiles,
        operations,
    }
}
