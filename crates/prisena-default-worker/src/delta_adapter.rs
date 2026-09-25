//! Production Delta Lake adapter composed into the default Format Worker.
//!
//! The adapter binds one exact Log Version through prisena-delta, retains
//! that revision's native evidence arena plus Parquet child evidence for every
//! data and Change Data Feed member, executes Query over delta-rs's exact
//! provider, and generates relocatable Delta tables below a delegated output
//! authority. Remote tables are bound through a contained, revision-guarded
//! object store whose credential-backed binding is severed once Open seals.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::ops::Range;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use datafusion::catalog::TableProvider;
use object_store::ObjectStore;
use prisena_capture::{
    CaptureLimits, CaptureRuntime, DeltaCaptureLimits, ResourceDelta, RetainedAudit,
};
use prisena_delta::{
    DeltaArenaRoot, DeltaBoundObjectStoreTable, DeltaBoundTable, DeltaBoundVersion,
    DeltaCdfQualification, DeltaCurrentLocalOpen, DeltaCurrentObjectStoreOpen,
    DeltaExactObjectStoreOpen, DeltaMemberRole, DeltaNumericResourceVector, DeltaOpenError,
    DeltaOpenLimits, DeltaPage, DeltaPageRequest, DeltaReferenceError, DeltaRetainedAudit,
    DeltaRetainedRawWindow,
};
use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_plugin_contract::{
    DELTA_FRONTEND_CONTRACT_REVISION_V1, InspectionTargetKindV1, OperationAuthorityKindV1,
    OperationClassV1, OperationDeclarationV1, PlatformIdentity, QUERY_RUN_ENVELOPE_SCHEMA_V1,
    QueryEngineBindingV1, QueryEngineVersionV1, QueryEvidenceAvailabilityV1,
    QueryEvidenceBindingV1, QueryEvidenceDeclarationV1, QueryEvidenceKindV1,
    QueryEvidenceOutcomeV1, QueryExecutionLocusV1, QueryImplementationDeclarationV1,
    QueryProfileIdentityV1, QueryResultCoverageV1, QueryRunEnvelopeV1, QuerySettingDescriptorV1,
    QuerySourceBindingKindV1, QueryTargetBindingV1, QueryWorkerBindingV1, Sha256Digest,
    managed_frontend_contracts_v1, validate_query_settings_v1,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterReadPolicy, AdapterResult, AdapterSourceAccessError,
    AdapterSourceAuthority, JobExecutionContext, RetainedProjectionRequest,
};
#[cfg(feature = "generate-delta")]
use prisena_format_worker_runtime::{
    GenerationExecution, GenerationOutputIdentity, GenerationPlan, GenerationWrittenOutput,
    execute_generation_job,
};
#[cfg(feature = "generate-delta")]
use prisena_generator::{
    GenerationError, GenerationObserver, GenerationSpec, WriterProgress, generate_delta,
};
use prisena_model::quick_look::QuickLookRequest;
use prisena_model::{
    DataTypeFamily, DeltaResourceVector, OpenBudgetPolicy, RemoteReadBudgetPolicy, page_bounds,
};
use prisena_parquet::{
    ParquetPreviewScope, ParquetRandomAccess, ParquetRangeFuture, ParquetSubject,
    RemoteParquetOverviewProvenance, ensure_unchanged, get_column_chunks, get_parquet_pages,
    get_row_groups, inspect_parquet_file_from_random_access, inspect_parquet_file_with_policy,
    inspect_parquet_page_detail_from_random_access, parquet_arrow_schema,
    preview_referenced_parquet_data_from_random_access,
};
use prisena_query::ExecutionRetentionLimits;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::adapter::DefaultFormatAdapter;
use crate::catalog::{
    AdapterContribution, AdapterFunctionDeclaration, AdapterOperationDeclaration,
    InspectionTargetKind, OperationProfiles, PrivateProfileDeclaration, PrivateProfileKind,
};
use crate::delta_source::{
    ClosureAudit, DeltaObject, DeltaSource, DeltaTableStore, ListedLog, ReadPurpose, table_prefix,
    table_url,
};
use crate::query_engine::{DataFusionSettings, execute_query_async};
use crate::session_admission::SessionAdmission;

const MIB: u64 = 1024 * 1024;
const MAX_PRIVATE_PAGE_LIMIT: usize = 500;
const LOG_DIRECTORY: &str = "_delta_log";

pub(crate) struct DeltaAdapter {
    sessions: Mutex<BTreeMap<String, DeltaWorkerSession>>,
    admission: Arc<SessionAdmission>,
}

impl DeltaAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
        }
    }
}

#[derive(Clone)]
struct DeltaWorkerSession {
    window_id: String,
    source_reference: String,
    table: DeltaSessionTable,
    source: DeltaSessionSource,
    bound_version: DeltaBoundVersion,
    parquet_children: BTreeMap<String, ParquetChild>,
    retained_bytes: u64,
    query_revision: String,
    projection_limit: usize,
    remote_read_budget: RemoteReadBudgetPolicy,
    open_limits: DeltaOpenLimits,
    applied_policy: AppliedOpenBudget,
    overview: Value,
}

/// The retained bound revision. Both variants perform zero source I/O for
/// projections; the remote variant's credential-backed binding was severed
/// when Open sealed.
#[derive(Clone)]
enum DeltaSessionTable {
    Local(Arc<DeltaBoundTable>),
    Remote(Arc<DeltaBoundObjectStoreTable>),
}

impl DeltaSessionTable {
    fn root(&self) -> DeltaArenaRoot {
        match self {
            Self::Local(table) => table.root(),
            Self::Remote(table) => table.root(),
        }
    }

    fn page(&self, request: DeltaPageRequest) -> Result<DeltaPage, DeltaReferenceError> {
        match self {
            Self::Local(table) => table.page(request),
            Self::Remote(table) => table.page(request),
        }
    }

    fn retained_raw(
        &self,
        artifact_reference: &str,
        offset: usize,
        length: usize,
    ) -> Result<DeltaRetainedRawWindow, DeltaReferenceError> {
        match self {
            Self::Local(table) => table.retained_raw(artifact_reference, offset, length),
            Self::Remote(table) => table.retained_raw(artifact_reference, offset, length),
        }
    }

    fn quick_look(
        &self,
        request: &QuickLookRequest,
    ) -> Result<prisena_model::quick_look::QuickLookAccount, String> {
        match self {
            Self::Local(table) => {
                prisena_delta::quick_look::quick_look_account(table.quick_look_inventory(), request)
            }
            Self::Remote(table) => {
                prisena_delta::quick_look::quick_look_account(table.quick_look_inventory(), request)
            }
        }
    }

    /// The exact native CDF qualification is sealed only for local tables;
    /// remote tables expose the Change Data Feed capability through the arena
    /// root and their retained CDF members.
    fn cdf_qualification(&self) -> Option<DeltaCdfQualification> {
        match self {
            Self::Local(table) => Some(table.cdf_qualification()),
            Self::Remote(_) => None,
        }
    }

    fn remeasure_retained_audit(
        &self,
    ) -> Result<prisena_delta::DeltaNumericRetainedAudit, DeltaOpenError> {
        match self {
            Self::Local(table) => table.remeasure_retained_audit(),
            Self::Remote(table) => table.remeasure_retained_audit(),
        }
    }
}

#[derive(Clone)]
enum DeltaSessionSource {
    Local {
        root: PathBuf,
    },
    Remote {
        listed: Arc<ListedLog>,
        max_entries: usize,
    },
}

#[derive(Clone)]
enum ChildSource {
    Local { path: PathBuf, witness: FileWitness },
    Remote(DeltaObject),
}

#[derive(Clone)]
struct ParquetChild {
    subject: ParquetSubject,
    role: DeltaMemberRole,
    relative_path: String,
    source: ChildSource,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FileWitness {
    bytes: u64,
    modified_nanos: u128,
}

impl FileWitness {
    fn capture(path: &Path) -> Result<Self, AdapterFailure> {
        let metadata = std::fs::symlink_metadata(path)
            .map_err(|_| AdapterFailure::new("sourceUnavailable", "source"))?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(AdapterFailure::new("sourceChanged", "source"));
        }
        let modified_nanos = metadata
            .modified()
            .ok()
            .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |value| value.as_nanos());
        Ok(Self {
            bytes: metadata.len(),
            modified_nanos,
        })
    }

    fn ensure(self, path: &Path) -> Result<(), AdapterFailure> {
        if Self::capture(path)? != self {
            return Err(AdapterFailure::new("sourceChanged", "revision"));
        }
        Ok(())
    }
}

impl DefaultFormatAdapter for DeltaAdapter {
    fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
        delta_contribution()
    }

    fn execute(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        match job.operation_key.as_str() {
            "delta.open.v1" => {
                let request = decode::<DeltaOpenRequest>(&job.private_request, "open")?;
                self.open(&mut job, request, context)
            }
            "delta.query.v1" => {
                let request = decode::<QueryRequest>(&job.private_request, "query")?;
                self.query(&mut job, request, context)
            }
            #[cfg(feature = "generate-delta")]
            "delta.generate.v1" => {
                let spec = decode::<GenerationSpec>(&job.private_request, "generation")?;
                self.generate(job, spec, context)
            }
            "delta.child.parquet.preview.v1" => {
                let request = decode::<ParquetChildPreviewRequest>(
                    &job.private_request,
                    "childParquetPreview",
                )?;
                self.parquet_child_preview(&mut job, request, context)
            }
            "delta.child.parquet.page-introspect.v1" => {
                let request =
                    decode::<ParquetChildPageRequest>(&job.private_request, "childParquetPage")?;
                self.parquet_child_page(&mut job, request, context)
            }
            _ => Err(AdapterFailure::new("unsupported", "operation")),
        }
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session(&request.session_id, None)?;
        let root = session.table.root();
        let bytes = match request.operation_key.as_str() {
            "delta.revision.v1" => {
                decode::<EmptyRequest>(&request.private_request, "revision")?;
                encode(&serde_json::json!({
                    "overview": session.overview,
                    "currentRevision": session.bound_version,
                    "childStructure": child_structure(&session.parquet_children),
                    "cdfQualification": session.table.cdf_qualification(),
                    "appliedOpenBudget": session.applied_policy,
                    "retainedAccount": retained_account(session.retained_bytes),
                }))?
            }
            "delta.log.v1" => {
                let request = decode::<LogProjectionRequest>(&request.private_request, "log")?;
                match request {
                    LogProjectionRequest::Artifacts {
                        cursor,
                        offset,
                        limit,
                    } => project_delta_page(
                        &session,
                        &root.sections.log_artifacts,
                        PageProjectionRequest {
                            cursor,
                            offset,
                            limit,
                        },
                    )?,
                    LogProjectionRequest::Actions {
                        cursor,
                        offset,
                        limit,
                    } => project_delta_page(
                        &session,
                        &root.sections.action_occurrences,
                        PageProjectionRequest {
                            cursor,
                            offset,
                            limit,
                        },
                    )?,
                    LogProjectionRequest::Raw {
                        artifact_reference,
                        offset,
                        length,
                    } => encode_leaf(session.table.retained_raw(
                        &artifact_reference,
                        offset,
                        length,
                    ))?,
                }
            }
            "delta.files.v1" => {
                let page = decode::<PageProjectionRequest>(&request.private_request, "files")?;
                project_delta_page(&session, &root.sections.active_files, page)?
            }
            "delta.change-data.v1" => {
                let page = decode::<PageProjectionRequest>(&request.private_request, "changeData")?;
                project_change_data(&session, &root, page)?
            }
            "delta.tombstones.v1" => {
                let page = decode::<PageProjectionRequest>(&request.private_request, "tombstones")?;
                project_delta_page(&session, &root.sections.tombstones, page)?
            }
            "delta.provider-inventory.v1" => {
                let page =
                    decode::<PageProjectionRequest>(&request.private_request, "providerInventory")?;
                project_delta_page(&session, &root.sections.provider_inventory, page)?
            }
            "delta.quick-look.v1" => {
                let request = decode::<QuickLookRequest>(&request.private_request, "quickLook")?;
                encode_leaf(session.table.quick_look(&request))?
            }
            "delta.child.parquet.structure.v1" => {
                let request = decode::<ParquetChildStructureRequest>(
                    &request.private_request,
                    "childParquetStructure",
                )?;
                project_parquet_child(&session, request)?
            }
            _ => return Err(AdapterFailure::new("unsupported", "projection")),
        };
        Ok(result(bytes))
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

impl DeltaAdapter {
    fn open(
        &self,
        job: &mut AdapterJob,
        request: DeltaOpenRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let authority = job
            .source
            .as_ref()
            .cloned()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "source"))?;
        let open_policy = resolve_open_policy(request.open_budget, job.read_policy)?;
        let remote_read_budget = resolve_remote_read_budget(request.remote_read_budget)?;
        let open_limits = delta_open_limits(&open_policy)?;
        let session_id = format!("session-{}", job.job_id);
        let window_id = job
            .owner
            .window_id
            .clone()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        let projection_limit = usize::try_from(job.read_policy.evidence_window_rows)
            .unwrap_or(usize::MAX)
            .clamp(1, MAX_PRIVATE_PAGE_LIMIT);
        let capture = capture_runtime(&job.policy_revision, job.read_policy, &open_policy)?;
        let runtime = current_thread_runtime("open")?;
        context.check_cancelled()?;
        context.report_progress("capture", 0, None);

        let opened = if authority.is_remote() {
            let credential = job
                .credential
                .take()
                .ok_or_else(|| AdapterFailure::new("credentialUnavailable", "credential"))?;
            let remote = DeltaSource::bind(
                authority.clone(),
                credential,
                ReadPurpose::Open,
                &remote_read_budget,
                context.clone(),
                Some(Duration::from_secs(job.read_policy.open_deadline_seconds)),
            )?;
            let max_entries = remote_log_entry_bound(&open_policy)?;
            runtime.block_on(open_remote(
                &remote,
                max_entries,
                &session_id,
                &open_policy,
                open_limits,
                &capture,
                &context,
            ))?
        } else {
            if authority.explicit_metadata_path().is_some() {
                return Err(AdapterFailure::new("invalidOpenRequest", "metadata"));
            }
            let root = authority
                .local_table_root()
                .map_err(source_access_failure)?;
            runtime.block_on(open_local(
                &authority,
                root,
                &session_id,
                &open_policy,
                open_limits,
                &capture,
                &context,
            ))?
        };
        context.check_cancelled()?;

        let format_audit = opened
            .table
            .remeasure_retained_audit()
            .map_err(|_| AdapterFailure::new("retainedAccountMismatch", "delta"))?;
        if !format_audit.agrees {
            return Err(AdapterFailure::new("retainedAccountMismatch", "delta"));
        }
        capture
            .charge_metadata_source_read(format_audit.measured.provider_inventory_bytes)
            .map_err(capture_failure)?;
        let child_retained = opened
            .parquet_children
            .values()
            .map(|child| child.subject.retained_bytes())
            .try_fold(0_u64, |total, value| total.checked_add(value))
            .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "children"))?;
        let child_count = u64::try_from(opened.parquet_children.len())
            .map_err(|_| AdapterFailure::new("retainedAccountOverflow", "children"))?;
        let closure = opened.closure;
        let closure_retained = closure.map_or(0, |audit| audit.retained_identity_bytes);
        let closure_members = closure.map_or(0, |audit| {
            audit
                .positive_object_revisions
                .saturating_add(audit.negative_observations)
        });
        let retained_bytes = format_audit
            .retained_bytes
            .checked_add(child_retained)
            .and_then(|value| value.checked_add(closure_retained))
            .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "session"))?;
        let retained = RetainedAudit {
            retained_bytes,
            witnessed_subjects: format_audit
                .witnessed_subjects
                .checked_add(child_count)
                .and_then(|value| value.checked_add(closure_members))
                .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "subjects"))?,
            provider_paths: format_audit
                .provider_paths
                .checked_add(child_count)
                .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "paths"))?,
            opaque_handles: format_audit.opaque_handles,
        };
        let mut resources = delta_resource_vector(format_audit.measured);
        if let Some(closure) = closure {
            resources.remote_closure_retained_bytes = closure.retained_identity_bytes;
            resources.positive_object_revisions = closure.positive_object_revisions;
            resources.negative_observations = closure.negative_observations;
            resources.closure_members = closure_members;
        }
        capture
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(
                        format_audit
                            .retained_bytes
                            .checked_add(closure_retained)
                            .ok_or_else(|| {
                                AdapterFailure::new("retainedAccountOverflow", "delta")
                            })?,
                    )
                    .witnessed_subjects(
                        format_audit
                            .witnessed_subjects
                            .checked_add(closure_members)
                            .ok_or_else(|| {
                                AdapterFailure::new("retainedAccountOverflow", "subjects")
                            })?,
                    )
                    .provider_paths(format_audit.provider_paths)
                    .opaque_handles(format_audit.opaque_handles)
                    .delta(resources),
            )
            .map_err(capture_failure)?
            .commit()
            .map_err(capture_failure)?;
        let retained_account = capture
            .seal_with_delta(retained, resources)
            .map_err(capture_failure)?;

        let applied_policy = AppliedOpenBudget::new(
            &job.policy_revision,
            job.read_policy,
            open_policy.clone(),
            remote_read_budget.clone(),
        );
        let root = opened.table.root();
        let bound_version = root.bound_version.clone();
        let fingerprint = bound_version
            .log_fingerprint
            .trim_start_matches("sha256:")
            .to_owned();
        let overview = serde_json::json!({
            "sourceName": opened.source_name,
            "sourcePath": opened.source_path,
            "sourceRevision": format!(
                "delta·{}·version·{}",
                fingerprint.chars().take(12).collect::<String>(),
                bound_version.version.as_str()
            ),
            "fileSize": format_audit.measured.provider_inventory_bytes,
            "modifiedAt": opened.modified_at,
            "format": root,
        });
        let private_result = encode(&serde_json::json!({
            "schemaVersion": "prisena-delta-open-result-v1",
            "overview": overview,
            "currentRevision": bound_version,
            "childStructure": child_structure(&opened.parquet_children),
            "cdfQualification": opened.table.cdf_qualification(),
            "appliedOpenBudget": applied_policy,
            "retainedAccount": retained_account,
        }))?;
        let query_revision = query_revision(&format!(
            "delta-{fingerprint}-{}",
            bound_version.version.as_str()
        ));
        let session = DeltaWorkerSession {
            window_id,
            source_reference: authority.source_reference().to_owned(),
            table: opened.table,
            source: opened.source,
            bound_version,
            parquet_children: opened.parquet_children,
            retained_bytes,
            query_revision,
            projection_limit,
            remote_read_budget,
            open_limits,
            applied_policy,
            overview,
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

    fn query(
        &self,
        job: &mut AdapterJob,
        request: QueryRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        context.check_cancelled()?;
        let session = self.session_for_job(job)?;
        let source = prepare_session_source(job, &session, context.clone(), ReadPurpose::Query)?;
        let contribution = delta_contribution();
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
        let (output, audit) = runtime.block_on(async {
            let listed = validate_before(&session, &source).await?;
            let bound = bind_query_table(&session, &source, listed).await?;
            let provider = bound.provider().await?;
            let output =
                execute_query_async(provider, &request.sql, &job.job_id, settings, retention)
                    .await
                    .map_err(|_| {
                        if context.is_cancelled() {
                            AdapterFailure::canceled()
                        } else {
                            source.failure_or("queryExecutionFailed", "datafusion")
                        }
                    })?;
            let audit = bound.validate_after().await?;
            validate_after(&session, &source).await?;
            bound.release();
            Ok::<_, AdapterFailure>((output, audit))
        })?;
        context.check_cancelled()?;
        context.report_progress("validate", 1, Some(2));
        let private_result = encode(&serde_json::json!({
            "schemaVersion": "prisena-datafusion-query-result-v1",
            "runId": job.job_id,
            "sql": request.sql,
            "targetRevision": session.query_revision,
            "engineVersion": datafusion::DATAFUSION_VERSION,
            "providerInventory": {
                "entries": audit.provider_inventory_entries,
                "guardedBytes": audit.provider_inventory_bytes,
            },
            "providerAudit": audit,
            "output": output,
        }))?;
        let execution = &output.execution;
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
                private_binding_schema: query_profile_identity("target.delta.session.v1"),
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
                retained_batch_summaries: execution.batches.len() as u64,
                total_cells: execution
                    .total_rows
                    .saturating_mul(execution.columns.len() as u64),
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

    #[cfg(feature = "generate-delta")]
    fn generate(
        &self,
        job: AdapterJob,
        spec: GenerationSpec,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        spec.validate_delta()
            .map_err(|_| AdapterFailure::new("invalidGenerationRequest", "generation"))?;
        job.output_authority
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("outputAuthorityMissing", "outputAuthority"))?;
        let plan = GenerationPlan {
            outputs: spec
                .tables
                .iter()
                .map(|table| GenerationOutputIdentity {
                    output_key: format!("{}-delta", table.as_str()),
                    table: table.as_str().into(),
                    format: "delta".into(),
                    target_kind: InspectionTargetKindV1::DeltaTable,
                    relative_output_path: format!("delta/{}", table.as_str()),
                    relative_open_path: format!("delta/{}", table.as_str()),
                })
                .collect(),
        };
        execute_generation_job(&job, &context, plan, &DeltaGenerationExecutor { spec })
    }

    fn parquet_child_preview(
        &self,
        job: &mut AdapterJob,
        request: ParquetChildPreviewRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        let subject = session
            .parquet_children
            .get(&request.file_reference)
            .map(|child| child.subject.clone())
            .ok_or_else(|| AdapterFailure::new("unknownChildReference", "parquet"))?;
        let source = prepare_session_source(job, &session, context.clone(), ReadPurpose::LiveRead)?;
        let reader = parquet_child_reader(
            &session,
            &source,
            &request.file_reference,
            &subject,
            context,
        )?;
        let runtime = current_thread_runtime("child-parquet-preview")?;
        runtime.block_on(validate_before(&session, &source))?;
        let preview = runtime
            .block_on(preview_referenced_parquet_data_from_random_access(
                &subject,
                reader,
                request.scope,
                request.offset,
                request.limit.min(session.projection_limit),
            ))
            .map_err(|_| source.failure_or("previewFailed", "parquet"))?;
        runtime.block_on(validate_after(&session, &source))?;
        Ok(result(encode(&preview)?))
    }

    fn parquet_child_page(
        &self,
        job: &mut AdapterJob,
        request: ParquetChildPageRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        let subject = session
            .parquet_children
            .get(&request.file_reference)
            .map(|child| child.subject.clone())
            .ok_or_else(|| AdapterFailure::new("unknownChildReference", "parquet"))?;
        let source =
            prepare_session_source(job, &session, context.clone(), ReadPurpose::PhysicalDetail)?;
        let reader = parquet_child_reader(
            &session,
            &source,
            &request.file_reference,
            &subject,
            context,
        )?;
        let runtime = current_thread_runtime("child-parquet-page")?;
        runtime.block_on(validate_before(&session, &source))?;
        let detail = runtime
            .block_on(inspect_parquet_page_detail_from_random_access(
                &subject,
                reader,
                request.row_group,
                request.column,
                request.page,
            ))
            .map_err(|_| source.failure_or("pageIntrospectionFailed", "parquet"))?;
        runtime.block_on(validate_after(&session, &source))?;
        Ok(result(encode(&detail)?))
    }

    fn session(
        &self,
        session_id: &str,
        window_id: Option<&str>,
    ) -> Result<DeltaWorkerSession, AdapterFailure> {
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

    fn session_for_job(&self, job: &AdapterJob) -> Result<DeltaWorkerSession, AdapterFailure> {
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

struct OpenedDelta {
    table: DeltaSessionTable,
    source: DeltaSessionSource,
    parquet_children: BTreeMap<String, ParquetChild>,
    closure: Option<ClosureAudit>,
    source_name: String,
    source_path: String,
    modified_at: String,
}

async fn open_local(
    authority: &AdapterSourceAuthority,
    root: PathBuf,
    session_id: &str,
    policy: &OpenBudgetPolicy,
    limits: DeltaOpenLimits,
    capture: &CaptureRuntime,
    context: &JobExecutionContext,
) -> Result<OpenedDelta, AdapterFailure> {
    let mut request = DeltaCurrentLocalOpen::new(root.clone());
    request.limits = limits;
    let selection = prisena_delta::select_current_local(request)
        .await
        .map_err(|error| delta_failure(&error, "select"))?;
    let selected_version = selection.version().as_str().to_owned();
    let selected_fingerprint = selection.log_fingerprint().to_owned();
    context.check_cancelled()?;
    let table = prisena_delta::open_selected_local(selection)
        .await
        .map_err(|error| delta_failure(&error, "open"))?;
    let bound = table.root().bound_version;
    if bound.version.as_str() != selected_version || bound.log_fingerprint != selected_fingerprint {
        return Err(AdapterFailure::new("sourceChanged", "revision"));
    }
    let mut parquet_children = BTreeMap::new();
    for (ordinal, member) in table.member_subjects().cloned().enumerate() {
        context.check_cancelled()?;
        let path = authority
            .authorize_local_path(&member.canonical_path)
            .map_err(source_access_failure)?;
        let relative_path = relative_display(&root, &path)?;
        let witness = FileWitness::capture(&path)?;
        let (subject, _) = inspect_parquet_file_with_policy(
            &path,
            child_session_number(session_id, ordinal)?,
            &policy.parquet,
        )
        .map_err(|_| AdapterFailure::new("childCaptureFailed", "parquet"))?;
        capture
            .charge_metadata_source_read(subject.metadata_source_read_bytes())
            .map_err(capture_failure)?;
        reserve_child(capture, subject.retained_bytes())?;
        parquet_children.insert(
            member.file_reference,
            ParquetChild {
                subject,
                role: member.role,
                relative_path,
                source: ChildSource::Local { path, witness },
            },
        );
    }
    table
        .validate_provider_inventory()
        .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
    authority
        .local_table_root()
        .map_err(source_access_failure)?;
    validate_local_children(&parquet_children)?;
    let log_metadata = std::fs::metadata(root.join(LOG_DIRECTORY))
        .map_err(|_| AdapterFailure::new("sourceUnavailable", "log"))?;
    let modified_at = log_metadata
        .modified()
        .map(chrono::DateTime::<chrono::Utc>::from)
        .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .map_err(|_| AdapterFailure::new("sourceUnavailable", "log"))?;
    let source_name = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string());
    Ok(OpenedDelta {
        table: DeltaSessionTable::Local(Arc::new(table)),
        source: DeltaSessionSource::Local { root: root.clone() },
        parquet_children,
        closure: None,
        source_name,
        source_path: root.display().to_string(),
        modified_at,
    })
}

async fn open_remote(
    remote: &DeltaSource,
    max_entries: usize,
    session_id: &str,
    policy: &OpenBudgetPolicy,
    limits: DeltaOpenLimits,
    capture: &CaptureRuntime,
    context: &JobExecutionContext,
) -> Result<OpenedDelta, AdapterFailure> {
    let listed = remote.list_log(max_entries).await?;
    let store = remote.table_store(&listed);
    let mut select = DeltaCurrentObjectStoreOpen::new(
        Arc::clone(&store) as Arc<dyn ObjectStore>,
        table_url(),
        table_prefix(),
    );
    select.limits = limits;
    let selection = prisena_delta::select_current_object_store(select)
        .await
        .map_err(|error| remote_delta_failure(remote, &error, "select"))?;
    let selected_version = selection.version().as_str().to_owned();
    let selected_fingerprint = selection.log_fingerprint().to_owned();
    context.check_cancelled()?;
    let table = prisena_delta::open_selected_object_store(selection)
        .await
        .map_err(|error| remote_delta_failure(remote, &error, "open"))?;
    let bound = table.root().bound_version;
    if bound.version.as_str() != selected_version || bound.log_fingerprint != selected_fingerprint {
        return Err(remote.failure_or("sourceChanged", "revision"));
    }
    let mut parquet_children = BTreeMap::new();
    for (ordinal, member) in table.member_subjects().cloned().enumerate() {
        context.check_cancelled()?;
        let revision = remote
            .observe(&member.object_path)
            .await?
            .ok_or_else(|| remote.failure_or("objectUnavailable", "child"))?;
        let object = DeltaObject {
            relative_path: member.object_path.clone(),
            revision,
        };
        let reader = remote.reader(object.clone());
        let (subject, _) = inspect_parquet_file_from_random_access(
            &reader,
            RemoteParquetOverviewProvenance {
                source_name: member
                    .object_path
                    .rsplit('/')
                    .next()
                    .unwrap_or(member.object_path.as_str())
                    .to_owned(),
                source_path: remote.object_uri(&member.object_path),
                source_revision: object.revision.identity(),
                modified_at: object.revision.modified_at(),
            },
            child_session_number(session_id, ordinal)?,
            &policy.parquet,
        )
        .await
        .map_err(|_| remote.failure_or("childCaptureFailed", "parquet"))?;
        capture
            .charge_metadata_source_read(subject.metadata_source_read_bytes())
            .map_err(capture_failure)?;
        reserve_child(capture, subject.retained_bytes())?;
        parquet_children.insert(
            member.file_reference,
            ParquetChild {
                subject,
                role: member.role,
                relative_path: member.object_path,
                source: ChildSource::Remote(object),
            },
        );
    }
    table
        .validate_provider_inventory()
        .await
        .map_err(|_| remote.failure_or("sourceChanged", "revision"))?;
    context.check_cancelled()?;
    let version = bound
        .version
        .as_str()
        .parse::<u64>()
        .map_err(|_| AdapterFailure::new("deltaCaptureFailed", "version"))?;
    let modified_at = listed
        .commit(version)
        .map(|revision| revision.modified_at())
        .ok_or_else(|| remote.failure_or("sourceChanged", "log"))?;
    let closure = remote.closure_audit();
    store.release();
    Ok(OpenedDelta {
        table: DeltaSessionTable::Remote(Arc::new(table)),
        source: DeltaSessionSource::Remote {
            listed: Arc::new(listed),
            max_entries,
        },
        parquet_children,
        closure: Some(closure),
        source_name: remote.source_name(),
        source_path: remote.authorized_uri().to_owned(),
        modified_at,
    })
}

enum PreparedSessionSource {
    Local {
        authority: AdapterSourceAuthority,
        root: PathBuf,
    },
    Remote(DeltaSource),
}

impl PreparedSessionSource {
    fn failure_or(&self, code: &'static str, subject: &str) -> AdapterFailure {
        match self {
            Self::Remote(remote) => remote.failure_or(code, subject),
            Self::Local { .. } => AdapterFailure::new(code, subject),
        }
    }
}

fn prepare_session_source(
    job: &mut AdapterJob,
    session: &DeltaWorkerSession,
    context: JobExecutionContext,
    purpose: ReadPurpose,
) -> Result<PreparedSessionSource, AdapterFailure> {
    let authority = job
        .source
        .as_ref()
        .cloned()
        .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "source"))?;
    if authority.source_reference() != session.source_reference {
        return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
    }
    match &session.source {
        DeltaSessionSource::Local { root } => {
            let current = authority
                .local_table_root()
                .map_err(source_access_failure)?;
            if &current != root || authority.explicit_metadata_path().is_some() {
                return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
            }
            Ok(PreparedSessionSource::Local {
                authority,
                root: root.clone(),
            })
        }
        DeltaSessionSource::Remote { .. } => {
            let credential = job
                .credential
                .take()
                .ok_or_else(|| AdapterFailure::new("credentialUnavailable", "credential"))?;
            Ok(PreparedSessionSource::Remote(DeltaSource::bind(
                authority,
                credential,
                purpose,
                &session.remote_read_budget,
                context,
                None,
            )?))
        }
    }
}

/// Re-validates the bound revision before a live read. Local sessions check
/// the frozen provider inventory and every child witness; remote sessions
/// re-list the log and compare it to the listing Open was bound from, which
/// is returned so a Query can bind its exact table without listing twice.
async fn validate_before(
    session: &DeltaWorkerSession,
    source: &PreparedSessionSource,
) -> Result<Option<ListedLog>, AdapterFailure> {
    match source {
        PreparedSessionSource::Local { authority, root } => {
            if authority
                .local_table_root()
                .map_err(source_access_failure)?
                != *root
            {
                return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
            }
            let DeltaSessionTable::Local(table) = &session.table else {
                return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
            };
            table
                .validate_provider_inventory()
                .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
            validate_local_children(&session.parquet_children)?;
            Ok(None)
        }
        PreparedSessionSource::Remote(remote) => {
            let DeltaSessionSource::Remote {
                listed,
                max_entries,
            } = &session.source
            else {
                return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
            };
            let fresh = remote.list_log(*max_entries).await?;
            if !fresh.same_revisions(listed) {
                return Err(remote.failure_or("sourceChanged", "revision"));
            }
            Ok(Some(fresh))
        }
    }
}

async fn validate_after(
    session: &DeltaWorkerSession,
    source: &PreparedSessionSource,
) -> Result<(), AdapterFailure> {
    validate_before(session, source).await.map(|_| ())
}

/// The exact table one Query executes over. A local Query drains the retained
/// provider; a remote Query re-binds the sealed Log Version through a fresh
/// contained store so the frozen inventory is re-validated with the job's own
/// credential before and after execution.
enum QueryTable {
    Local(Arc<DeltaBoundTable>),
    Remote {
        table: Box<DeltaBoundObjectStoreTable>,
        store: Arc<DeltaTableStore>,
        remote: DeltaSource,
    },
}

impl QueryTable {
    async fn provider(&self) -> Result<Arc<dyn TableProvider>, AdapterFailure> {
        match self {
            Self::Local(table) => table
                .provider()
                .await
                .map_err(|_| AdapterFailure::new("queryUnavailable", "delta")),
            Self::Remote { table, remote, .. } => table
                .provider()
                .await
                .map_err(|_| remote.failure_or("queryUnavailable", "delta")),
        }
    }

    async fn validate_after(&self) -> Result<DeltaRetainedAudit, AdapterFailure> {
        match self {
            Self::Local(table) => {
                table
                    .validate_provider_inventory()
                    .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
                Ok(table.audit())
            }
            Self::Remote { table, remote, .. } => {
                table
                    .validate_provider_inventory()
                    .await
                    .map_err(|_| remote.failure_or("sourceChanged", "revision"))?;
                Ok(table.audit())
            }
        }
    }

    fn release(&self) {
        if let Self::Remote { store, .. } = self {
            store.release();
        }
    }
}

async fn bind_query_table(
    session: &DeltaWorkerSession,
    source: &PreparedSessionSource,
    listed: Option<ListedLog>,
) -> Result<QueryTable, AdapterFailure> {
    match (&session.table, source) {
        (DeltaSessionTable::Local(table), PreparedSessionSource::Local { .. }) => {
            Ok(QueryTable::Local(Arc::clone(table)))
        }
        (DeltaSessionTable::Remote(_), PreparedSessionSource::Remote(remote)) => {
            let listed =
                listed.ok_or_else(|| AdapterFailure::new("sessionSourceMismatch", "source"))?;
            let version = session
                .bound_version
                .version
                .as_str()
                .parse::<u64>()
                .map_err(|_| AdapterFailure::new("deltaCaptureFailed", "version"))?;
            let store = remote.table_store(&listed);
            let mut request = DeltaExactObjectStoreOpen::new(
                Arc::clone(&store) as Arc<dyn ObjectStore>,
                table_url(),
                table_prefix(),
                version,
            );
            request.limits = session.open_limits;
            let table = prisena_delta::open_exact_object_store(request)
                .await
                .map_err(|error| remote_delta_failure(remote, &error, "open"))?;
            if table.root().bound_version != session.bound_version {
                return Err(remote.failure_or("sourceChanged", "revision"));
            }
            Ok(QueryTable::Remote {
                table: Box::new(table),
                store,
                remote: remote.clone(),
            })
        }
        _ => Err(AdapterFailure::new("sessionSourceMismatch", "source")),
    }
}

fn parquet_child_reader(
    session: &DeltaWorkerSession,
    source: &PreparedSessionSource,
    reference: &str,
    subject: &ParquetSubject,
    context: JobExecutionContext,
) -> Result<Arc<dyn ParquetRandomAccess>, AdapterFailure> {
    let child = session
        .parquet_children
        .get(reference)
        .ok_or_else(|| AdapterFailure::new("unknownChildReference", "parquet"))?;
    match (&child.source, source) {
        (ChildSource::Local { .. }, PreparedSessionSource::Local { authority, .. }) => {
            let path = authority
                .authorize_local_path(child.subject.path())
                .map_err(source_access_failure)?;
            Ok(Arc::new(LocalParquetReader {
                path,
                subject: subject.clone(),
                authority: authority.clone(),
                context,
            }))
        }
        (ChildSource::Remote(object), PreparedSessionSource::Remote(remote)) => {
            Ok(Arc::new(remote.reader(object.clone())))
        }
        _ => Err(AdapterFailure::new("sessionSourceMismatch", "child")),
    }
}

fn validate_local_children(
    children: &BTreeMap<String, ParquetChild>,
) -> Result<(), AdapterFailure> {
    for child in children.values() {
        ensure_unchanged(&child.subject)
            .map_err(|_| AdapterFailure::new("sourceChanged", "parquet"))?;
        if let ChildSource::Local { path, witness } = &child.source {
            witness.ensure(path)?;
        }
    }
    Ok(())
}

fn relative_display(root: &Path, path: &Path) -> Result<String, AdapterFailure> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| AdapterFailure::new("sourceOutsideScope", "child"))?;
    Ok(relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/"))
}

struct LocalParquetReader {
    path: PathBuf,
    subject: ParquetSubject,
    authority: AdapterSourceAuthority,
    context: JobExecutionContext,
}

impl ParquetRandomAccess for LocalParquetReader {
    fn len(&self) -> u64 {
        std::fs::symlink_metadata(&self.path)
            .ok()
            .filter(|metadata| metadata.is_file() && !metadata.file_type().is_symlink())
            .map_or(0, |metadata| metadata.len())
    }

    fn read_range(&self, range: Range<u64>) -> ParquetRangeFuture<'_> {
        Box::pin(async move {
            use std::os::unix::fs::FileExt;

            self.context
                .authorize_read_attempt()
                .map_err(|failure| format!("{}:{}", failure.code, failure.subject))?;
            ensure_unchanged(&self.subject)?;
            let path = self
                .authority
                .authorize_local_path(&self.path)
                .map_err(|error| {
                    let failure = source_access_failure(error);
                    format!("{}:{}", failure.code, failure.subject)
                })?;
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(path)
                .map_err(|error| error.to_string())?;
            self.subject.ensure_open_file_unchanged(&file)?;
            let length = usize::try_from(range.end.saturating_sub(range.start))
                .map_err(|_| "Delta child range exceeds this platform".to_owned())?;
            if range.end > file.metadata().map_err(|error| error.to_string())?.len() {
                return Err("Delta child range exceeds its retained file".to_owned());
            }
            let mut bytes = vec![0_u8; length];
            file.read_exact_at(&mut bytes, range.start)
                .map_err(|error| error.to_string())?;
            self.subject.ensure_open_file_unchanged(&file)?;
            self.context
                .admit_read_completion()
                .map_err(|failure| format!("{}:{}", failure.code, failure.subject))?;
            Ok(bytes.into())
        })
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeltaOpenRequest {
    #[serde(default)]
    open_budget: Option<OpenBudgetPolicy>,
    #[serde(default)]
    remote_read_budget: Option<RemoteReadBudgetPolicy>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct QueryRequest {
    sql: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyRequest {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PageProjectionRequest {
    #[serde(default)]
    cursor: Option<String>,
    #[serde(default)]
    offset: Option<usize>,
    #[serde(default = "default_projection_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(
    tag = "view",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum LogProjectionRequest {
    Artifacts {
        #[serde(default)]
        cursor: Option<String>,
        #[serde(default)]
        offset: Option<usize>,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    Actions {
        #[serde(default)]
        cursor: Option<String>,
        #[serde(default)]
        offset: Option<usize>,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    Raw {
        artifact_reference: String,
        #[serde(default)]
        offset: usize,
        length: usize,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ParquetChildStructureRequest {
    file_reference: String,
    view: ParquetChildStructureView,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum ParquetChildStructureView {
    Schema,
    RowGroups {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    ColumnChunks {
        row_group: usize,
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    Pages {
        row_group: usize,
        column: usize,
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ParquetChildPreviewRequest {
    file_reference: String,
    scope: ParquetPreviewScope,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_preview_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ParquetChildPageRequest {
    file_reference: String,
    row_group: usize,
    column: usize,
    page: usize,
}

fn default_preview_limit() -> usize {
    50
}

fn default_projection_limit() -> usize {
    100
}

fn project_delta_page(
    session: &DeltaWorkerSession,
    parent_reference: &str,
    request: PageProjectionRequest,
) -> Result<Vec<u8>, AdapterFailure> {
    encode_leaf(session.table.page(DeltaPageRequest {
        parent_reference: parent_reference.to_owned(),
        cursor: request.cursor,
        offset: request.offset,
        limit: request.limit.clamp(1, session.projection_limit),
    }))
}

fn project_change_data(
    session: &DeltaWorkerSession,
    root: &DeltaArenaRoot,
    request: PageProjectionRequest,
) -> Result<Vec<u8>, AdapterFailure> {
    if request.cursor.is_some() {
        return Err(AdapterFailure::new("invalidProjection", "changeData"));
    }
    let members = session
        .parquet_children
        .iter()
        .filter(|(_, child)| child.role == DeltaMemberRole::ChangeDataFeed)
        .map(|(reference, child)| {
            serde_json::json!({
                "fileReference": reference,
                "role": member_role(child.role),
                "relativePath": child.relative_path,
            })
        })
        .collect::<Vec<_>>();
    let (start, end, limit) = page_bounds(
        members.len(),
        request.offset.unwrap_or(0),
        request.limit.clamp(1, session.projection_limit),
    );
    encode(&serde_json::json!({
        "capability": root.capabilities.change_data_feed,
        "qualification": session.table.cdf_qualification(),
        "members": {
            "items": members.get(start..end).unwrap_or(&[]),
            "offset": start,
            "limit": limit,
            "total": members.len(),
        },
    }))
}

fn project_parquet_child(
    session: &DeltaWorkerSession,
    request: ParquetChildStructureRequest,
) -> Result<Vec<u8>, AdapterFailure> {
    let subject = session
        .parquet_children
        .get(&request.file_reference)
        .map(|child| child.subject.clone())
        .ok_or_else(|| AdapterFailure::new("unknownChildReference", "parquet"))?;
    match request.view {
        ParquetChildStructureView::Schema => {
            let schema = parquet_arrow_schema(&subject)
                .map_err(|_| AdapterFailure::new("invalidProjection", "parquet"))?;
            encode(&serde_json::json!({
                "fields": schema
                    .fields()
                    .iter()
                    .map(|field| serde_json::json!({
                        "name": field.name(),
                        "type": field.data_type().to_string(),
                        "typeFamily": DataTypeFamily::of_arrow(field.data_type()),
                        "nullable": field.is_nullable(),
                    }))
                    .collect::<Vec<_>>(),
            }))
        }
        ParquetChildStructureView::RowGroups { offset, limit } => encode_leaf(get_row_groups(
            &subject,
            offset,
            limit.min(session.projection_limit),
        )),
        ParquetChildStructureView::ColumnChunks {
            row_group,
            offset,
            limit,
        } => encode_leaf(get_column_chunks(
            &subject,
            row_group,
            offset,
            limit.min(session.projection_limit),
        )),
        ParquetChildStructureView::Pages {
            row_group,
            column,
            offset,
            limit,
        } => encode_leaf(get_parquet_pages(
            &subject,
            row_group,
            column,
            offset,
            limit.min(session.projection_limit),
        )),
    }
}

fn child_structure(children: &BTreeMap<String, ParquetChild>) -> Value {
    let data = children
        .values()
        .filter(|child| child.role == DeltaMemberRole::Data)
        .count();
    let change_data = children
        .values()
        .filter(|child| child.role == DeltaMemberRole::ChangeDataFeed)
        .count();
    serde_json::json!({
        "parquet": children.len(),
        "data": data,
        "changeDataFeed": change_data,
        "complete": true,
    })
}

fn member_role(role: DeltaMemberRole) -> &'static str {
    match role {
        DeltaMemberRole::Data => "data",
        DeltaMemberRole::ChangeDataFeed => "changeDataFeed",
    }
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
    open: OpenBudgetPolicy,
    remote_read: RemoteReadBudgetPolicy,
}

impl AppliedOpenBudget {
    fn new(
        policy_revision: &str,
        policy: AdapterReadPolicy,
        open: OpenBudgetPolicy,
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
            open,
            remote_read,
        }
    }
}

fn resolve_open_policy(
    requested: Option<OpenBudgetPolicy>,
    worker: AdapterReadPolicy,
) -> Result<OpenBudgetPolicy, AdapterFailure> {
    let mut policy = requested.unwrap_or_default();
    policy
        .validate()
        .map_err(|_| AdapterFailure::new("invalidOpenBudget", "delta"))?;
    let worker_retained = worker
        .session_retained_mib
        .checked_mul(MIB)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "session"))?;
    let worker_deadline = worker
        .open_deadline_seconds
        .checked_mul(1_000)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "deadline"))?;
    policy.common.session_retained_bytes =
        policy.common.session_retained_bytes.min(worker_retained);
    policy.common.deadline_millis = policy.common.deadline_millis.min(worker_deadline);
    policy.process.retained_bytes = policy
        .process
        .retained_bytes
        .min(worker.process_retained_mib.saturating_mul(MIB));
    policy.process.sessions = policy
        .process
        .sessions
        .min(u32::try_from(worker.process_sessions).unwrap_or(u32::MAX));
    policy
        .validate()
        .map_err(|_| AdapterFailure::new("invalidOpenBudget", "delta"))?;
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

fn capture_runtime(
    policy_revision: &str,
    worker: AdapterReadPolicy,
    policy: &OpenBudgetPolicy,
) -> Result<CaptureRuntime, AdapterFailure> {
    let worker_retained = worker
        .session_retained_mib
        .checked_mul(MIB)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "session"))?;
    let worker_deadline = worker
        .open_deadline_seconds
        .checked_mul(1_000)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "deadline"))?;
    CaptureRuntime::new_with_delta(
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
        DeltaCaptureLimits::from_open_policy(policy),
    )
    .map_err(capture_failure)
}

fn reserve_child(runtime: &CaptureRuntime, retained_bytes: u64) -> Result<(), AdapterFailure> {
    runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(retained_bytes)
                .witnessed_subjects(1)
                .provider_paths(1),
        )
        .map_err(capture_failure)?
        .commit()
        .map_err(capture_failure)
}

fn delta_open_limits(policy: &OpenBudgetPolicy) -> Result<DeltaOpenLimits, AdapterFailure> {
    let delta = &policy.delta;
    let count = |value: u64| {
        usize::try_from(value).map_err(|_| AdapterFailure::new("invalidOpenBudget", "delta"))
    };
    Ok(DeltaOpenLimits {
        log_artifacts: count(delta.log_artifacts)?,
        log_bytes: delta.log_bytes,
        raw_artifact_bytes_each: delta.raw_artifact_bytes_each,
        action_occurrences: count(delta.action_occurrences)?,
        active_files: count(delta.active_files)?,
        tombstones: count(delta.tombstones)?,
        deletion_vectors: count(delta.deletion_vectors)?,
        provider_inventory_entries: count(delta.provider_inventory_entries)?,
        provider_inventory_bytes: delta.provider_inventory_bytes,
        retained_bytes: delta.retained_bytes,
        page_size: count(delta.page_size)?,
    })
}

/// The bounded `_delta_log` listing one remote Open may retain: never more
/// log artifacts than the arena admits, never more members than the remote
/// closure admits, and never more than the fixed listing ceiling.
fn remote_log_entry_bound(policy: &OpenBudgetPolicy) -> Result<usize, AdapterFailure> {
    usize::try_from(
        policy
            .delta
            .log_artifacts
            .min(policy.delta.closure_members)
            .min(10_000),
    )
    .map_err(|_| AdapterFailure::new("invalidOpenBudget", "delta"))
}

fn delta_resource_vector(vector: DeltaNumericResourceVector) -> DeltaResourceVector {
    DeltaResourceVector {
        retained_bytes: vector.retained_bytes,
        log_artifacts: vector.log_artifacts,
        action_occurrences: vector.action_occurrences,
        active_files: vector.active_files,
        tombstones: vector.tombstones,
        deletion_vectors: vector.deletion_vectors,
        provider_inventory_entries: vector.provider_inventory_entries,
        provider_inventory_bytes: vector.provider_inventory_bytes,
        remote_closure_retained_bytes: 0,
        positive_object_revisions: 0,
        negative_observations: 0,
        closure_members: 0,
    }
}

fn child_session_number(session_id: &str, ordinal: usize) -> Result<u64, AdapterFailure> {
    Ok(session_number(&format!("{session_id}:child:{ordinal}")))
}

fn delta_failure(error: &DeltaOpenError, subject: &str) -> AdapterFailure {
    let code = match error {
        DeltaOpenError::ReferencedPath { .. } => "sourceOutsideScope",
        DeltaOpenError::BoundExceeded { .. } => "captureLimitExceeded",
        DeltaOpenError::VersionMismatch { .. }
        | DeltaOpenError::SelectionDrift { .. }
        | DeltaOpenError::ProviderInventory(_) => "sourceChanged",
        DeltaOpenError::CatalogManaged | DeltaOpenError::UnsupportedReaderFeature(_) => {
            "unsupportedDeltaFeature"
        }
        DeltaOpenError::InvalidLimits(_) => "invalidOpenBudget",
        DeltaOpenError::TableRoot(_) => "invalidSource",
        DeltaOpenError::RetainedMeasurementOverflow => "retainedAccountOverflow",
        DeltaOpenError::LogRead(_) | DeltaOpenError::LogDecode(_) | DeltaOpenError::Delta(_) => {
            "deltaCaptureFailed"
        }
    };
    AdapterFailure::new(code, subject)
}

fn remote_delta_failure(
    remote: &DeltaSource,
    error: &DeltaOpenError,
    subject: &str,
) -> AdapterFailure {
    let mapped = delta_failure(error, subject);
    match error {
        DeltaOpenError::ReferencedPath { .. }
        | DeltaOpenError::BoundExceeded { .. }
        | DeltaOpenError::CatalogManaged
        | DeltaOpenError::UnsupportedReaderFeature(_)
        | DeltaOpenError::InvalidLimits(_)
        | DeltaOpenError::RetainedMeasurementOverflow => mapped,
        _ => remote.failure_or(
            match mapped.code.as_str() {
                "sourceChanged" => "sourceChanged",
                "invalidSource" => "invalidSource",
                _ => "deltaCaptureFailed",
            },
            subject,
        ),
    }
}

fn capture_failure(failure: prisena_capture::CaptureFailure) -> AdapterFailure {
    use prisena_capture::CaptureFailure;

    match failure {
        CaptureFailure::Canceled => AdapterFailure::canceled(),
        CaptureFailure::DeadlineExceeded { .. } => {
            AdapterFailure::new("captureDeadlineExceeded", "capture")
        }
        CaptureFailure::LimitExceeded { .. } => {
            AdapterFailure::new("captureLimitExceeded", "capture")
        }
        CaptureFailure::InvalidConfiguration { .. } => {
            AdapterFailure::new("invalidOpenBudget", "capture")
        }
        CaptureFailure::WorkerFailed { .. } => {
            AdapterFailure::new("captureWorkerFailed", "capture")
        }
        CaptureFailure::RuntimeSealed => AdapterFailure::new("captureRuntimeSealed", "capture"),
        CaptureFailure::NotDrained { .. } => AdapterFailure::new("captureNotDrained", "capture"),
        CaptureFailure::RetainedAuditMismatch { .. }
        | CaptureFailure::PaimonRetainedAuditMismatch { .. }
        | CaptureFailure::IcebergRetainedAuditMismatch { .. }
        | CaptureFailure::DeltaRetainedAuditMismatch { .. }
        | CaptureFailure::HudiRetainedAuditMismatch { .. } => {
            AdapterFailure::new("captureRetainedAuditMismatch", "capture")
        }
        CaptureFailure::InvalidCheckpoint { .. }
        | CaptureFailure::ArithmeticOverflow { .. }
        | CaptureFailure::TableFormatKindMismatch => {
            AdapterFailure::new("captureAccounting", "capture")
        }
    }
}

fn retained_account(retained_bytes: u64) -> Value {
    serde_json::json!({
        "state": "current",
        "scope": "workerSession",
        "measuredBytes": retained_bytes,
        "measurement": "deltaBoundVersionAndNativeChildrenV1",
        "excludes": [
            "allocatorAndOsOverhead",
            "transportBuffers",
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

fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8], subject: &str) -> Result<T, AdapterFailure> {
    serde_json::from_slice(bytes).map_err(|_| AdapterFailure::new("privateSchemaMismatch", subject))
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>, AdapterFailure> {
    serde_json::to_vec(value).map_err(|_| AdapterFailure::new("privateResult", "serialization"))
}

fn encode_leaf<T: Serialize, E>(value: Result<T, E>) -> Result<Vec<u8>, AdapterFailure> {
    encode(&value.map_err(|_| AdapterFailure::new("invalidProjection", "delta"))?)
}

fn current_thread_runtime(subject: &str) -> Result<tokio::runtime::Runtime, AdapterFailure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| AdapterFailure::new("runtimeUnavailable", subject))
}

fn source_access_failure(error: AdapterSourceAccessError) -> AdapterFailure {
    match error {
        AdapterSourceAccessError::Revoked => {
            AdapterFailure::new("connectionRevisionRevoked", "source")
        }
        AdapterSourceAccessError::Released => AdapterFailure::new("sourceReleased", "source"),
        AdapterSourceAccessError::OutsideScope => {
            AdapterFailure::new("sourceOutsideScope", "source")
        }
        AdapterSourceAccessError::SourceChanged => AdapterFailure::new("sourceChanged", "source"),
    }
}

fn session_number(session_id: &str) -> u64 {
    let digest = Sha256::digest(session_id.as_bytes());
    let bytes: [u8; 8] = digest[..8]
        .try_into()
        .expect("a SHA-256 digest always has eight prefix bytes");
    u64::from_be_bytes(bytes).max(1)
}

fn query_revision(source_revision: &str) -> String {
    if prisena_format_plugin_contract::grpc::valid_wire_id(source_revision, 160) {
        source_revision.to_owned()
    } else {
        let digest = format!("{:x}", Sha256::digest(source_revision.as_bytes()));
        format!("revision-{}", &digest[..24])
    }
}

fn query_profile_identity(profile_id: &str) -> QueryProfileIdentityV1 {
    QueryProfileIdentityV1 {
        profile_id: profile_id.into(),
        sha256: digest(format!("prisena-default-worker:{profile_id}").as_bytes()),
    }
}

fn digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest(format!("{:x}", Sha256::digest(bytes)))
}

#[cfg(feature = "generate-delta")]
struct DeltaGenerationExecutor {
    spec: GenerationSpec,
}

#[cfg(feature = "generate-delta")]
impl prisena_format_worker_runtime::GenerationExecutor for DeltaGenerationExecutor {
    fn execute(
        &self,
        plan: &GenerationPlan,
        staging_root: &Path,
        context: &JobExecutionContext,
    ) -> Result<GenerationExecution, AdapterFailure> {
        let observer = WorkerGenerationObserver {
            context,
            total_outputs: plan.outputs.len() as u32,
        };
        let written =
            generate_delta(&self.spec, staging_root, &observer).map_err(generation_failure)?;
        if written.len() != plan.outputs.len() {
            return Err(AdapterFailure::new(
                "generationOutputMismatch",
                "generation",
            ));
        }
        let mut outputs = Vec::with_capacity(written.len());
        let mut readbacks = Vec::with_capacity(written.len());
        for target in written {
            context.check_cancelled()?;
            let output_key = format!("{}-delta", target.table.as_str());
            let declared = plan
                .outputs
                .iter()
                .find(|output| output.output_key == output_key)
                .ok_or_else(|| AdapterFailure::new("generationOutputMismatch", "generation"))?;
            if target.relative_path != Path::new(&declared.relative_output_path)
                || target.open_relative_path != Path::new(&declared.relative_open_path)
            {
                return Err(AdapterFailure::new(
                    "generationOutputMismatch",
                    "generation",
                ));
            }
            let table_path = staging_root.join(&target.relative_path);
            let readback = read_back_generated_table(&table_path)?;
            if directory_tree_bytes(&table_path)? != target.byte_count {
                return Err(AdapterFailure::new(
                    "generatedReadbackMismatch",
                    "generation",
                ));
            }
            readbacks.push(serde_json::json!({
                "outputKey": output_key,
                "boundVersion": readback.bound_version,
                "commit": readback.commit,
                "dataFiles": readback.data_files,
                "declaredRows": target.row_count,
                "complete": true,
            }));
            outputs.push(GenerationWrittenOutput {
                output_key,
                table: target.table.as_str().into(),
                format: target.format.as_str().into(),
                target_kind: InspectionTargetKindV1::DeltaTable,
                row_count: target.row_count,
                byte_count: target.byte_count,
                relative_output_path: declared.relative_output_path.clone(),
                relative_open_path: declared.relative_open_path.clone(),
            });
        }
        Ok(GenerationExecution {
            private_result: encode(&serde_json::json!({
                "schemaVersion": "prisena-delta-generation-result-v1",
                "complete": true,
                "outputCount": outputs.len(),
                "formatOptions": self.spec.format_options.delta,
                "readback": readbacks,
            }))?,
            outputs,
        })
    }
}

#[cfg(feature = "generate-delta")]
struct GeneratedTableReadback {
    bound_version: u64,
    commit: String,
    data_files: usize,
}

/// Reads one generated table back before publication: the create and append
/// commits must both exist, and every `add` path of the append commit must be
/// table-relative and present, so the published table stays relocatable.
#[cfg(feature = "generate-delta")]
fn read_back_generated_table(table_path: &Path) -> Result<GeneratedTableReadback, AdapterFailure> {
    let log_directory = table_path.join(LOG_DIRECTORY);
    let create_commit = log_directory.join(format!("{:020}.json", 0));
    let append_commit_name = format!("{:020}.json", 1);
    let append_commit = log_directory.join(&append_commit_name);
    for commit in [&create_commit, &append_commit] {
        let metadata = std::fs::symlink_metadata(commit)
            .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(AdapterFailure::new(
                "generatedReadbackMismatch",
                "generation",
            ));
        }
    }
    let commit_text = std::fs::read_to_string(&append_commit)
        .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
    let mut data_files = 0_usize;
    for line in commit_text.lines().filter(|line| !line.trim().is_empty()) {
        let action: Value = serde_json::from_str(line)
            .map_err(|_| AdapterFailure::new("generatedReadbackMismatch", "generation"))?;
        let Some(path) = action.pointer("/add/path").and_then(Value::as_str) else {
            continue;
        };
        if path.is_empty()
            || path.starts_with('/')
            || path.contains("://")
            || path
                .split('/')
                .any(|component| component.is_empty() || matches!(component, "." | ".."))
            || !table_path.join(path).is_file()
        {
            return Err(AdapterFailure::new(
                "generatedReadbackMismatch",
                "generation",
            ));
        }
        data_files += 1;
    }
    if data_files == 0 {
        return Err(AdapterFailure::new(
            "generatedReadbackMismatch",
            "generation",
        ));
    }
    Ok(GeneratedTableReadback {
        bound_version: 1,
        commit: format!("{LOG_DIRECTORY}/{append_commit_name}"),
        data_files,
    })
}

#[cfg(feature = "generate-delta")]
fn directory_tree_bytes(path: &Path) -> Result<u64, AdapterFailure> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
    if metadata.file_type().is_symlink() {
        return Err(AdapterFailure::new(
            "generatedReadbackMismatch",
            "generation",
        ));
    }
    if metadata.is_file() {
        return Ok(metadata.len());
    }
    if !metadata.is_dir() {
        return Err(AdapterFailure::new(
            "generatedReadbackMismatch",
            "generation",
        ));
    }
    std::fs::read_dir(path)
        .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?
        .try_fold(0_u64, |total, entry| {
            let entry =
                entry.map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            total
                .checked_add(directory_tree_bytes(&entry.path())?)
                .ok_or_else(|| AdapterFailure::new("generatedReadbackMismatch", "generation"))
        })
}

#[cfg(feature = "generate-delta")]
struct WorkerGenerationObserver<'a> {
    context: &'a JobExecutionContext,
    total_outputs: u32,
}

#[cfg(feature = "generate-delta")]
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

#[cfg(feature = "generate-delta")]
fn generation_failure(error: GenerationError) -> AdapterFailure {
    if error.code == "canceled" {
        AdapterFailure::canceled()
    } else {
        AdapterFailure::new(&error.code, "generation")
    }
}

fn delta_contribution() -> AdapterContribution {
    let frontend_digest = managed_frontend_contracts_v1()
        .into_iter()
        .find(|contract| {
            contract.format_id == "delta"
                && contract
                    .semantic_inputs
                    .iter()
                    .any(|input| input.revision == DELTA_FRONTEND_CONTRACT_REVISION_V1)
        })
        .expect("the managed catalog contains the Delta frontend contract")
        .digest_sha256;
    let frontend = PrivateProfileDeclaration {
        profile_id: "frontend.delta.v1".into(),
        kind: PrivateProfileKind::Frontend,
        sha256: frontend_digest,
    };
    let editor = profile("editor.datafusion.delta.v1", PrivateProfileKind::Editor);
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
            OperationAuthorityKindV1::LocalDirectoryRead,
            OperationAuthorityKindV1::RemoteRead,
        ]
    };
    let operations = vec![
        operation(
            "delta.recognize.v1",
            "delta.recognize",
            OperationClassV1::Control,
            &[],
            vec![],
        ),
        operation(
            "delta.open.v1",
            "delta.open",
            OperationClassV1::Open,
            &["delta.recognize.v1"],
            source_authorities(),
        ),
        operation(
            "delta.revision.v1",
            "delta.revision",
            OperationClassV1::RetainedProjection,
            &["delta.open.v1"],
            vec![],
        ),
        operation(
            "delta.log.v1",
            "delta.log",
            OperationClassV1::RetainedProjection,
            &["delta.open.v1"],
            vec![],
        ),
        operation(
            "delta.files.v1",
            "delta.files",
            OperationClassV1::RetainedProjection,
            &["delta.open.v1"],
            vec![],
        ),
        operation(
            "delta.change-data.v1",
            "delta.change-data",
            OperationClassV1::RetainedProjection,
            &["delta.open.v1"],
            vec![],
        ),
        operation(
            "delta.tombstones.v1",
            "delta.tombstones",
            OperationClassV1::RetainedProjection,
            &["delta.open.v1"],
            vec![],
        ),
        operation(
            "delta.provider-inventory.v1",
            "delta.provider-inventory",
            OperationClassV1::RetainedProjection,
            &["delta.open.v1"],
            vec![],
        ),
        operation(
            "delta.quick-look.v1",
            "delta.quick-look",
            OperationClassV1::RetainedProjection,
            &["delta.open.v1"],
            vec![],
        ),
        #[cfg(feature = "query")]
        operation(
            "delta.query.v1",
            "delta.query",
            OperationClassV1::EngineExecution,
            &[],
            source_authorities(),
        ),
        #[cfg(feature = "generate-delta")]
        operation(
            "delta.generate.v1",
            "delta.generate",
            OperationClassV1::Generation,
            &[],
            vec![OperationAuthorityKindV1::OutputTransaction],
        ),
        operation(
            "delta.child.parquet.structure.v1",
            "delta.child.parquet.structure",
            OperationClassV1::RetainedProjection,
            &["delta.files.v1"],
            vec![],
        ),
        operation(
            "delta.child.parquet.preview.v1",
            "delta.child.parquet.preview",
            OperationClassV1::LiveRead,
            &["delta.child.parquet.structure.v1"],
            source_authorities(),
        ),
        operation(
            "delta.child.parquet.page-introspect.v1",
            "delta.child.parquet.page-introspect",
            OperationClassV1::LiveRead,
            &["delta.child.parquet.structure.v1"],
            source_authorities(),
        ),
    ];
    let functions = [
        ("delta.recognize", &[][..]),
        ("delta.open", &["delta.recognize"][..]),
        ("delta.revision", &["delta.open"][..]),
        ("delta.log", &["delta.open"][..]),
        ("delta.files", &["delta.open"][..]),
        ("delta.change-data", &["delta.open"][..]),
        ("delta.tombstones", &["delta.open"][..]),
        ("delta.provider-inventory", &["delta.open"][..]),
        ("delta.quick-look", &["delta.open"][..]),
        #[cfg(feature = "query")]
        ("delta.query", &[][..]),
        #[cfg(feature = "generate-delta")]
        ("delta.generate", &[][..]),
        ("delta.child.parquet.structure", &["delta.files"][..]),
        (
            "delta.child.parquet.preview",
            &["delta.child.parquet.structure"][..],
        ),
        (
            "delta.child.parquet.page-introspect",
            &["delta.child.parquet.structure"][..],
        ),
    ]
    .into_iter()
    .map(|(function_id, requires)| function(function_id, requires, &frontend.profile_id))
    .collect();
    AdapterContribution {
        adapter_id: "adapter.delta.production.v1".into(),
        format_id: "delta".into(),
        inspection_target_kinds: vec![InspectionTargetKind::DeltaTable],
        functions,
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
                "settings.datafusion.delta.v1",
                PrivateProfileKind::SettingsSchema,
            );
            let evidence = [
                ("evidence.datafusion.raw.delta.v1", QueryEvidenceKindV1::Raw),
                ("evidence.datafusion.map.delta.v1", QueryEvidenceKindV1::Map),
                (
                    "evidence.datafusion.profile.delta.v1",
                    QueryEvidenceKindV1::Profile,
                ),
                (
                    "evidence.datafusion.metrics.delta.v1",
                    QueryEvidenceKindV1::Metrics,
                ),
                (
                    "evidence.datafusion.plan-only.delta.v1",
                    QueryEvidenceKindV1::PlanOnly,
                ),
            ]
            .map(|(id, kind)| (profile(id, PrivateProfileKind::Evidence), kind));
            profiles.push(settings.clone());
            profiles.extend(evidence.iter().map(|(profile, _)| profile.clone()));
            let editor = profiles
                .iter()
                .find(|profile| Some(&profile.profile_id) == editor_profile_id.as_ref())
                .expect("the Delta Query editor profile is declared");
            let query = QueryImplementationDeclarationV1 {
                accepted_target_kinds: vec![InspectionTargetKindV1::DeltaTable],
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
                .then_some(InspectionTargetKindV1::DeltaTable),
            query,
        },
        requires: requires.iter().map(|value| (*value).into()).collect(),
        accepted_target_kinds: vec![InspectionTargetKind::DeltaTable],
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
