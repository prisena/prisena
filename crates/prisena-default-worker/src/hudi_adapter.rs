//! Production Apache Hudi adapter composed into the default Format Worker.
//!
//! The adapter binds one exact completed Instant through prisena-hudi, retains
//! that revision's native evidence arena plus Parquet child evidence for every
//! active base file, executes Query over the exact qualified provider, and
//! generates COPY_ON_WRITE tables through the bundled JVM helper it owns.
//! Remote tables are bound through a contained, revision-guarded object store
//! whose credential-backed binding is severed once Open seals.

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
    CaptureLimits, CaptureRuntime, HudiCaptureLimits, ResourceDelta, RetainedAudit,
};
use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_plugin_contract::{
    HUDI_FRONTEND_CONTRACT_REVISION_V1, InspectionTargetKindV1, OperationAuthorityKindV1,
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
    AdapterSourceAuthority, GenerationExecution, GenerationOutputIdentity, GenerationPlan,
    GenerationWrittenOutput, JobExecutionContext, RetainedProjectionRequest,
    execute_generation_job,
};
use prisena_generator::{
    GenerationError, GenerationObserver, GenerationSpec, HudiRuntime, WriterProgress, generate_hudi,
};
use prisena_hudi::{
    ActiveBaseFileSubject, HudiArena, HudiArenaRoot, HudiFailure, HudiOpenPolicy, HudiPageKind,
    HudiPageRequest, HudiQueryAvailability, HudiRetainedRawRequest, HudiWorkbench,
};
use prisena_model::quick_look::QuickLookRequest;
use prisena_model::{
    DataTypeFamily, HudiResourceVector, OpenBudgetPolicy, RemoteReadBudgetPolicy, page_bounds,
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
use crate::hudi_local::HudiLocalObjectStore;
use crate::hudi_source::{
    ClosureAudit, HudiObject, HudiSource, HudiTableStore, ListedTable, ReadPurpose, table_url,
};
use crate::query_engine::{DataFusionSettings, execute_query_async};
use crate::session_admission::SessionAdmission;

const MIB: u64 = 1024 * 1024;
const MAX_PRIVATE_PAGE_LIMIT: usize = 500;
const METADATA_DIRECTORY: &str = ".hoodie";
const PROPERTIES_PATH: &str = ".hoodie/hoodie.properties";
const MAX_REMOTE_LISTING_ENTRIES: u64 = 10_000;
/// Objects whose absence the remote closure records explicitly: a timeline
/// history version marker and the metadata table's own properties file.
const REMOTE_ABSENCE_OBSERVATIONS: [&str; 2] = [
    ".hoodie/timeline/history/_version_",
    ".hoodie/metadata/.hoodie/hoodie.properties",
];

pub(crate) struct HudiAdapter {
    sessions: Mutex<BTreeMap<String, HudiWorkerSession>>,
    admission: Arc<SessionAdmission>,
    helper: Option<HudiRuntime>,
}

impl HudiAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
            helper: discover_hudi_resource_root()
                .and_then(|root| HudiRuntime::admit_resource_root(root).ok()),
        }
    }

    pub(crate) fn with_helper(admission: Arc<SessionAdmission>, helper: HudiRuntime) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
            helper: Some(helper),
        }
    }
}

#[derive(Clone)]
struct HudiWorkerSession {
    window_id: String,
    source_reference: String,
    arena: Arc<HudiArena>,
    source: HudiSessionSource,
    parquet_children: BTreeMap<String, ParquetChild>,
    retained_bytes: u64,
    query_revision: String,
    projection_limit: usize,
    remote_read_budget: RemoteReadBudgetPolicy,
    applied_policy: AppliedOpenBudget,
    overview: Value,
}

#[derive(Clone)]
enum HudiSessionSource {
    Local {
        root: PathBuf,
    },
    Remote {
        listed: Arc<ListedTable>,
        max_entries: usize,
    },
}

#[derive(Clone)]
enum ChildSource {
    Local { path: PathBuf, witness: FileWitness },
    Remote(HudiObject),
}

#[derive(Clone)]
struct ParquetChild {
    subject: ParquetSubject,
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

impl DefaultFormatAdapter for HudiAdapter {
    fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
        hudi_contribution()
    }

    fn execute(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        match job.operation_key.as_str() {
            "hudi.open.v1" => {
                let request = decode::<HudiOpenRequest>(&job.private_request, "open")?;
                self.open(&mut job, request, context)
            }
            "hudi.query.v1" => {
                let request = decode::<QueryRequest>(&job.private_request, "query")?;
                self.query(&mut job, request, context)
            }
            "hudi.generate.v1" => {
                let spec = decode::<GenerationSpec>(&job.private_request, "generation")?;
                self.generate(job, spec, context)
            }
            "hudi.child.parquet.preview.v1" => {
                let request = decode::<ParquetChildPreviewRequest>(
                    &job.private_request,
                    "childParquetPreview",
                )?;
                self.parquet_child_preview(&mut job, request, context)
            }
            "hudi.child.parquet.page-introspect.v1" => {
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
        let bytes = match request.operation_key.as_str() {
            "hudi.instant.v1" => {
                decode::<EmptyRequest>(&request.private_request, "instant")?;
                let root = session.arena.root();
                encode(&serde_json::json!({
                    "overview": session.overview,
                    "arenaId": root.arena_id,
                    "boundInstant": root.bound_instant,
                    "fingerprints": root.fingerprints,
                    "tableContract": root.table_contract,
                    "operations": root.operations,
                    "capabilities": root.capabilities,
                    "sections": root.sections,
                    "query": root.query,
                    "resourceAccount": root.resource_account,
                    "metadataSourceReadBytes": root.metadata_source_read_bytes,
                    "childStructure": child_structure(&session.parquet_children),
                    "appliedOpenBudget": session.applied_policy,
                    "retainedAccount": retained_account(session.retained_bytes),
                }))?
            }
            "hudi.timeline.v1" => {
                let request =
                    decode::<TimelineProjectionRequest>(&request.private_request, "timeline")?;
                let (kind, offset, limit) = match request {
                    TimelineProjectionRequest::Occurrences { offset, limit } => {
                        (HudiPageKind::TimelineOccurrences, offset, limit)
                    }
                    TimelineProjectionRequest::InstantMetadata { offset, limit } => {
                        (HudiPageKind::InstantMetadata, offset, limit)
                    }
                };
                project_hudi_page(&session, kind, offset, limit)?
            }
            "hudi.layout.v1" => {
                let request =
                    decode::<LayoutProjectionRequest>(&request.private_request, "layout")?;
                let (kind, offset, limit) = match request {
                    LayoutProjectionRequest::Partitions { offset, limit } => {
                        (HudiPageKind::Partitions, offset, limit)
                    }
                    LayoutProjectionRequest::FileGroups { offset, limit } => {
                        (HudiPageKind::FileGroups, offset, limit)
                    }
                    LayoutProjectionRequest::FileSlices { offset, limit } => {
                        (HudiPageKind::FileSlices, offset, limit)
                    }
                };
                project_hudi_page(&session, kind, offset, limit)?
            }
            "hudi.artifacts.v1" => {
                let request =
                    decode::<ArtifactProjectionRequest>(&request.private_request, "artifacts")?;
                let (kind, offset, limit) = match request {
                    ArtifactProjectionRequest::Artifacts { offset, limit } => {
                        (HudiPageKind::Artifacts, offset, limit)
                    }
                    ArtifactProjectionRequest::LogBlocks { offset, limit } => {
                        (HudiPageKind::LogBlocks, offset, limit)
                    }
                    ArtifactProjectionRequest::ActiveBaseFiles { offset, limit } => {
                        (HudiPageKind::ActiveBaseFiles, offset, limit)
                    }
                };
                project_hudi_page(&session, kind, offset, limit)?
            }
            "hudi.raw-values.v1" => {
                let request =
                    decode::<RawValueProjectionRequest>(&request.private_request, "rawValues")?;
                match request {
                    RawValueProjectionRequest::Page { offset, limit } => {
                        project_hudi_page(&session, HudiPageKind::RawValues, offset, limit)?
                    }
                    RawValueProjectionRequest::Window {
                        value_reference,
                        offset,
                        length,
                    } => encode_leaf(session.arena.retained_raw(HudiRetainedRawRequest {
                        value_ref: value_reference,
                        offset,
                        length,
                    }))?,
                }
            }
            "hudi.provider-inventory.v1" => {
                let request =
                    decode::<PageProjectionRequest>(&request.private_request, "providerInventory")?;
                project_provider_inventory(&session, request)?
            }
            "hudi.quick-look.v1" => {
                let request = decode::<QuickLookRequest>(&request.private_request, "quickLook")?;
                encode_leaf(prisena_hudi::quick_look::quick_look_account(
                    session.arena.as_ref(),
                    &request,
                ))?
            }
            "hudi.child.parquet.structure.v1" => {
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

impl HudiAdapter {
    fn open(
        &self,
        job: &mut AdapterJob,
        request: HudiOpenRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let authority = job
            .source
            .as_ref()
            .cloned()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "source"))?;
        let open_policy = resolve_open_policy(request.open_budget, job.read_policy)?;
        let remote_read_budget = resolve_remote_read_budget(request.remote_read_budget)?;
        let hudi_policy = hudi_open_policy(&open_policy);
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
            let remote = HudiSource::bind(
                authority.clone(),
                credential,
                ReadPurpose::Open,
                &remote_read_budget,
                context.clone(),
                Some(Duration::from_secs(job.read_policy.open_deadline_seconds)),
            )?;
            let max_entries = remote_listing_bound(&open_policy)?;
            runtime.block_on(open_remote(
                &remote,
                max_entries,
                &session_id,
                &open_policy,
                &hudi_policy,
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
                &hudi_policy,
                &capture,
                &context,
            ))?
        };
        context.check_cancelled()?;

        let account = opened
            .arena
            .audit_resource_account()
            .map_err(|_| AdapterFailure::new("retainedAccountMismatch", "hudi"))?;
        if !account.agrees {
            return Err(AdapterFailure::new("retainedAccountMismatch", "hudi"));
        }
        let numeric = account.numeric;
        capture
            .charge_metadata_source_read(opened.arena.metadata_source_read_bytes)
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
        let retained_bytes = numeric
            .retained_bytes
            .checked_add(child_retained)
            .and_then(|value| value.checked_add(closure_retained))
            .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "session"))?;
        let retained = RetainedAudit {
            retained_bytes,
            witnessed_subjects: numeric
                .witnessed_subjects
                .checked_add(child_count)
                .and_then(|value| value.checked_add(closure_members))
                .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "subjects"))?,
            provider_paths: numeric
                .provider_paths
                .checked_add(child_count)
                .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "paths"))?,
            opaque_handles: numeric.opaque_handles,
        };
        let mut resources = hudi_resource_vector(&numeric);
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
                        numeric
                            .retained_bytes
                            .checked_add(closure_retained)
                            .ok_or_else(|| {
                                AdapterFailure::new("retainedAccountOverflow", "hudi")
                            })?,
                    )
                    .witnessed_subjects(
                        numeric
                            .witnessed_subjects
                            .checked_add(closure_members)
                            .ok_or_else(|| {
                                AdapterFailure::new("retainedAccountOverflow", "subjects")
                            })?,
                    )
                    .provider_paths(numeric.provider_paths)
                    .opaque_handles(numeric.opaque_handles)
                    .hudi(resources),
            )
            .map_err(capture_failure)?
            .commit()
            .map_err(capture_failure)?;
        let retained_account = capture
            .seal_with_hudi(retained, resources)
            .map_err(capture_failure)?;

        let applied_policy = AppliedOpenBudget::new(
            &job.policy_revision,
            job.read_policy,
            open_policy.clone(),
            remote_read_budget.clone(),
        );
        let root = opened.arena.root();
        let overview = serde_json::json!({
            "sourceName": opened.source_name,
            "sourcePath": opened.source_path,
            "sourceRevision": format!(
                "hudi·{}·instant·{}",
                root.fingerprints.closure_sha256.chars().take(12).collect::<String>(),
                root.bound_instant.requested_time
            ),
            "fileSize": provider_inventory_bytes(&root)?,
            "modifiedAt": opened.modified_at,
            "format": root,
        });
        let private_result = encode(&serde_json::json!({
            "schemaVersion": "prisena-hudi-open-result-v1",
            "overview": overview,
            "currentRevision": {
                "boundInstant": opened.arena.bound_instant,
                "fingerprints": opened.arena.fingerprints,
            },
            "query": opened.arena.query_availability(),
            "childStructure": child_structure(&opened.parquet_children),
            "appliedOpenBudget": applied_policy,
            "retainedAccount": retained_account,
        }))?;
        let query_revision = query_revision(&format!(
            "hudi-{}-{}",
            opened.arena.fingerprints.closure_sha256, opened.arena.bound_instant.requested_time
        ));
        let session = HudiWorkerSession {
            window_id,
            source_reference: authority.source_reference().to_owned(),
            arena: opened.arena,
            source: opened.source,
            parquet_children: opened.parquet_children,
            retained_bytes,
            query_revision,
            projection_limit,
            remote_read_budget,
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
        if let HudiQueryAvailability::Disabled { code, .. } = session.arena.query_availability() {
            return Err(AdapterFailure::new("queryUnavailable", &code));
        }
        let source = prepare_session_source(job, &session, context.clone(), ReadPurpose::Query)?;
        let contribution = hudi_contribution();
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
            validate_after(&session, &source).await?;
            let audit = session
                .arena
                .provider_inventory_audit()
                .map_err(|_| source.failure_or("providerInventoryViolation", "hudi"))?;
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
                "closureSha256": session.arena.provider_inventory.closure_sha256,
                "entries": session.arena.provider_inventory.entries.len(),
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
                private_binding_schema: query_profile_identity("target.hudi.session.v1"),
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

    fn generate(
        &self,
        job: AdapterJob,
        spec: GenerationSpec,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        spec.validate_hudi()
            .map_err(|_| AdapterFailure::new("invalidGenerationRequest", "generation"))?;
        job.output_authority
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("outputAuthorityMissing", "outputAuthority"))?;
        let plan = GenerationPlan {
            outputs: spec
                .tables
                .iter()
                .map(|table| GenerationOutputIdentity {
                    output_key: format!("{}-hudi", table.as_str()),
                    table: table.as_str().into(),
                    format: "hudi".into(),
                    target_kind: InspectionTargetKindV1::HudiTable,
                    relative_output_path: format!("hudi/{}", table.as_str()),
                    relative_open_path: format!("hudi/{}", table.as_str()),
                })
                .collect(),
        };
        let helper = self
            .helper
            .clone()
            .ok_or_else(|| AdapterFailure::new("runtimeUnavailable", "hudiHelper"))?;
        execute_generation_job(
            &job,
            &context,
            plan,
            &HudiGenerationExecutor { spec, helper },
        )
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
    ) -> Result<HudiWorkerSession, AdapterFailure> {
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

    fn session_for_job(&self, job: &AdapterJob) -> Result<HudiWorkerSession, AdapterFailure> {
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

struct OpenedHudi {
    arena: Arc<HudiArena>,
    source: HudiSessionSource,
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
    hudi_policy: &HudiOpenPolicy,
    capture: &CaptureRuntime,
    context: &JobExecutionContext,
) -> Result<OpenedHudi, AdapterFailure> {
    let properties = authority
        .authorize_local_path(&root.join(PROPERTIES_PATH))
        .map_err(|_| AdapterFailure::new("hudiTableNotRecognized", "source"))?;
    if !std::fs::symlink_metadata(&properties)
        .map(|metadata| metadata.is_file())
        .unwrap_or(false)
    {
        return Err(AdapterFailure::new("hudiTableNotRecognized", "source"));
    }
    let max_entries = usize::try_from(policy.hudi.provider_paths)
        .map_err(|_| AdapterFailure::new("invalidOpenBudget", "hudi"))?;
    let store = HudiLocalObjectStore::new(root.clone(), max_entries)
        .map_err(|_| AdapterFailure::new("invalidSource", "source"))?;
    let base_uri = url::Url::from_directory_path(&root)
        .map_err(|_| AdapterFailure::new("invalidSource", "source"))?
        .to_string();
    let workbench = HudiWorkbench::new(base_uri, Arc::new(store), hudi_policy.clone())
        .map_err(|error| hudi_failure(&error, "open"))?;
    let selection = workbench
        .select_current()
        .await
        .map_err(|error| hudi_failure(&error, "select"))?;
    context.check_cancelled()?;
    let arena = workbench
        .open_selected(selection.as_str())
        .await
        .map_err(|error| hudi_failure(&error, "open"))?;
    let mut parquet_children = BTreeMap::new();
    for (ordinal, member) in arena.active_base_files.iter().cloned().enumerate() {
        context.check_cancelled()?;
        ensure_parquet_member(&member)?;
        let path = authority
            .authorize_local_path(&root.join(&member.relative_path))
            .map_err(source_access_failure)?;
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
            member.file_ref,
            ParquetChild {
                subject,
                source: ChildSource::Local { path, witness },
            },
        );
    }
    arena
        .validate_provider_inventory_revisions()
        .await
        .map_err(|error| hudi_failure(&error, "revision"))?;
    authority
        .local_table_root()
        .map_err(source_access_failure)?;
    validate_local_children(&parquet_children)?;
    let metadata_directory = std::fs::metadata(root.join(METADATA_DIRECTORY))
        .map_err(|_| AdapterFailure::new("sourceUnavailable", "metadata"))?;
    let modified_at = metadata_directory
        .modified()
        .map(chrono::DateTime::<chrono::Utc>::from)
        .map(|value| value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .map_err(|_| AdapterFailure::new("sourceUnavailable", "metadata"))?;
    let source_name = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string());
    Ok(OpenedHudi {
        arena,
        source: HudiSessionSource::Local { root: root.clone() },
        parquet_children,
        closure: None,
        source_name,
        source_path: root.display().to_string(),
        modified_at,
    })
}

async fn open_remote(
    remote: &HudiSource,
    max_entries: usize,
    session_id: &str,
    policy: &OpenBudgetPolicy,
    hudi_policy: &HudiOpenPolicy,
    capture: &CaptureRuntime,
    context: &JobExecutionContext,
) -> Result<OpenedHudi, AdapterFailure> {
    let listed = remote.list_table(max_entries).await?;
    for absence in REMOTE_ABSENCE_OBSERVATIONS {
        if listed.contains(absence) {
            continue;
        }
        if remote.observe(absence).await?.is_some() {
            return Err(remote.failure_or("sourceChanged", "revision"));
        }
    }
    let store = remote.table_store(&listed);
    let workbench = HudiWorkbench::new(
        table_url().to_string(),
        Arc::clone(&store) as Arc<dyn ObjectStore>,
        hudi_policy.clone(),
    )
    .map_err(|error| remote_hudi_failure(remote, &error, "open"))?;
    let selection = workbench
        .select_current()
        .await
        .map_err(|error| remote_hudi_failure(remote, &error, "select"))?;
    context.check_cancelled()?;
    let arena = workbench
        .open_selected(selection.as_str())
        .await
        .map_err(|error| remote_hudi_failure(remote, &error, "open"))?;
    let mut parquet_children = BTreeMap::new();
    for (ordinal, member) in arena.active_base_files.iter().cloned().enumerate() {
        context.check_cancelled()?;
        ensure_parquet_member(&member)?;
        let revision = remote
            .observe(&member.relative_path)
            .await?
            .ok_or_else(|| remote.failure_or("objectUnavailable", "child"))?;
        let object = HudiObject {
            relative_path: member.relative_path.clone(),
            revision,
        };
        let reader = remote.reader(object.clone());
        let (subject, _) = inspect_parquet_file_from_random_access(
            &reader,
            RemoteParquetOverviewProvenance {
                source_name: member
                    .relative_path
                    .rsplit('/')
                    .next()
                    .unwrap_or(member.relative_path.as_str())
                    .to_owned(),
                source_path: remote.object_uri(&member.relative_path),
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
            member.file_ref,
            ParquetChild {
                subject,
                source: ChildSource::Remote(object),
            },
        );
    }
    arena
        .validate_provider_inventory_revisions()
        .await
        .map_err(|error| remote_hudi_failure(remote, &error, "revision"))?;
    context.check_cancelled()?;
    let modified_at = listed
        .revision(PROPERTIES_PATH)
        .map(|revision| revision.modified_at())
        .ok_or_else(|| remote.failure_or("sourceChanged", "revision"))?;
    let closure = remote.closure_audit();
    store.release();
    Ok(OpenedHudi {
        arena,
        source: HudiSessionSource::Remote {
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

fn ensure_parquet_member(member: &ActiveBaseFileSubject) -> Result<(), AdapterFailure> {
    if member.format.eq_ignore_ascii_case("parquet") {
        Ok(())
    } else {
        Err(AdapterFailure::new("unsupportedChildFormat", "base"))
    }
}

enum PreparedSessionSource {
    Local {
        authority: AdapterSourceAuthority,
        root: PathBuf,
    },
    Remote(HudiSource),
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
    session: &HudiWorkerSession,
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
        HudiSessionSource::Local { root } => {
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
        HudiSessionSource::Remote { .. } => {
            let credential = job
                .credential
                .take()
                .ok_or_else(|| AdapterFailure::new("credentialUnavailable", "credential"))?;
            Ok(PreparedSessionSource::Remote(HudiSource::bind(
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

/// Re-validates the bound Instant before a live read. Local sessions re-list
/// the table and compare every frozen object revision plus every child
/// witness; remote sessions re-list the table through the job's own credential
/// and compare it to the listing Open was bound from, returning that listing so
/// a Query can bind its exact table without listing twice.
async fn validate_before(
    session: &HudiWorkerSession,
    source: &PreparedSessionSource,
) -> Result<Option<ListedTable>, AdapterFailure> {
    match source {
        PreparedSessionSource::Local { authority, root } => {
            if authority
                .local_table_root()
                .map_err(source_access_failure)?
                != *root
            {
                return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
            }
            session
                .arena
                .validate_provider_inventory_revisions()
                .await
                .map_err(|error| hudi_failure(&error, "revision"))?;
            validate_local_children(&session.parquet_children)?;
            Ok(None)
        }
        PreparedSessionSource::Remote(remote) => {
            let HudiSessionSource::Remote {
                listed,
                max_entries,
            } = &session.source
            else {
                return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
            };
            let fresh = remote.list_table(*max_entries).await?;
            if !fresh.same_revisions(listed) {
                return Err(remote.failure_or("sourceChanged", "revision"));
            }
            Ok(Some(fresh))
        }
    }
}

async fn validate_after(
    session: &HudiWorkerSession,
    source: &PreparedSessionSource,
) -> Result<(), AdapterFailure> {
    validate_before(session, source).await.map(|_| ())
}

/// The exact provider one Query executes over. A local Query drains the
/// provider qualified at Open; a remote Query re-binds the sealed Instant
/// through a fresh contained store so the table is rebuilt and its bound
/// Instant re-checked with the job's own credential.
enum QueryTable {
    Local(Arc<HudiArena>),
    Remote {
        arena: Arc<HudiArena>,
        store: Arc<HudiTableStore>,
        remote: HudiSource,
    },
}

impl QueryTable {
    async fn provider(&self) -> Result<Arc<dyn TableProvider>, AdapterFailure> {
        match self {
            Self::Local(arena) => arena
                .table_provider()
                .map_err(|error| hudi_failure(&error, "query")),
            Self::Remote {
                arena,
                store,
                remote,
            } => arena
                .table_provider_with_object_store(Arc::clone(store) as Arc<dyn ObjectStore>)
                .await
                .map_err(|error| remote_hudi_failure(remote, &error, "query")),
        }
    }

    fn release(&self) {
        if let Self::Remote { store, .. } = self {
            store.release();
        }
    }
}

async fn bind_query_table(
    session: &HudiWorkerSession,
    source: &PreparedSessionSource,
    listed: Option<ListedTable>,
) -> Result<QueryTable, AdapterFailure> {
    match (&session.source, source) {
        (HudiSessionSource::Local { .. }, PreparedSessionSource::Local { .. }) => {
            Ok(QueryTable::Local(Arc::clone(&session.arena)))
        }
        (HudiSessionSource::Remote { .. }, PreparedSessionSource::Remote(remote)) => {
            let listed =
                listed.ok_or_else(|| AdapterFailure::new("sessionSourceMismatch", "source"))?;
            Ok(QueryTable::Remote {
                arena: Arc::clone(&session.arena),
                store: remote.table_store(&listed),
                remote: remote.clone(),
            })
        }
        _ => Err(AdapterFailure::new("sessionSourceMismatch", "source")),
    }
}

fn parquet_child_reader(
    session: &HudiWorkerSession,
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
                .map_err(|_| "Hudi child range exceeds this platform".to_owned())?;
            if range.end > file.metadata().map_err(|error| error.to_string())?.len() {
                return Err("Hudi child range exceeds its retained file".to_owned());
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
struct HudiOpenRequest {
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
    offset: usize,
    #[serde(default = "default_projection_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(
    tag = "view",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum TimelineProjectionRequest {
    Occurrences {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    InstantMetadata {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
}

#[derive(Deserialize)]
#[serde(
    tag = "view",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum LayoutProjectionRequest {
    Partitions {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    FileGroups {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    FileSlices {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
}

#[derive(Deserialize)]
#[serde(
    tag = "view",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum ArtifactProjectionRequest {
    Artifacts {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    LogBlocks {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    ActiveBaseFiles {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
}

#[derive(Deserialize)]
#[serde(
    tag = "view",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum RawValueProjectionRequest {
    Page {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    Window {
        value_reference: String,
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

fn project_hudi_page(
    session: &HudiWorkerSession,
    kind: HudiPageKind,
    offset: usize,
    limit: usize,
) -> Result<Vec<u8>, AdapterFailure> {
    encode_leaf(session.arena.account_page(HudiPageRequest {
        kind,
        parent_ref: None,
        offset,
        limit: limit.clamp(1, session.projection_limit),
    }))
}

fn project_provider_inventory(
    session: &HudiWorkerSession,
    request: PageProjectionRequest,
) -> Result<Vec<u8>, AdapterFailure> {
    let entries = &session.arena.provider_inventory.entries;
    let (start, end, limit) = page_bounds(
        entries.len(),
        request.offset,
        request.limit.clamp(1, session.projection_limit),
    );
    encode(&serde_json::json!({
        "closureSha256": session.arena.provider_inventory.closure_sha256,
        "items": entries.get(start..end).unwrap_or(&[]),
        "offset": start,
        "limit": limit,
        "total": entries.len(),
    }))
}

fn project_parquet_child(
    session: &HudiWorkerSession,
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
    serde_json::json!({
        "parquet": children.len(),
        "activeBaseFiles": children.len(),
        "complete": true,
    })
}

fn provider_inventory_bytes(root: &HudiArenaRoot) -> Result<u64, AdapterFailure> {
    root.provider_inventory
        .entries
        .iter()
        .try_fold(0_u64, |total, entry| {
            total.checked_add(entry.bytes.parse::<u64>().ok()?)
        })
        .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "inventory"))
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
        .map_err(|_| AdapterFailure::new("invalidOpenBudget", "hudi"))?;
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
        .map_err(|_| AdapterFailure::new("invalidOpenBudget", "hudi"))?;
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
    let common = CaptureLimits {
        retained_bytes: policy.common.session_retained_bytes.min(worker_retained),
        accounted_high_water_bytes: policy.common.attempt_accounted_high_water_bytes,
        metadata_source_read_bytes: policy.common.metadata_source_read_bytes,
        witnessed_subjects: policy.common.witnessed_subjects,
        provider_paths: policy.common.provider_paths,
        opaque_handles: policy.common.opaque_handles,
        deadline_millis: policy.common.deadline_millis.min(worker_deadline),
        max_blocking_tasks: policy.common.max_blocking_tasks,
        max_open_subjects: policy.common.max_open_subjects,
    };
    // The Hudi arena limits never enlarge the common envelope the Worker
    // policy already narrowed.
    let mut hudi_limits = HudiCaptureLimits::from_open_policy(policy);
    hudi_limits.retained.retained_bytes = hudi_limits
        .retained
        .retained_bytes
        .min(common.retained_bytes);
    hudi_limits.retained.witnessed_subjects = hudi_limits
        .retained
        .witnessed_subjects
        .min(common.witnessed_subjects);
    hudi_limits.retained.provider_paths = hudi_limits
        .retained
        .provider_paths
        .min(common.provider_paths);
    hudi_limits.retained.opaque_handles = hudi_limits
        .retained
        .opaque_handles
        .min(common.opaque_handles);
    CaptureRuntime::new_with_hudi(policy_revision, common, hudi_limits).map_err(capture_failure)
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

fn hudi_open_policy(policy: &OpenBudgetPolicy) -> HudiOpenPolicy {
    let hudi = &policy.hudi;
    HudiOpenPolicy {
        max_objects: hudi.provider_paths,
        max_evidence_bytes: hudi.evidence_bytes,
        max_single_evidence_object_bytes: hudi.single_evidence_object_bytes,
        max_timeline_occurrences: hudi.timeline_occurrences,
        max_file_slices: hudi.file_slices,
        max_log_files: hudi.log_files,
        max_log_blocks: hudi.log_blocks,
        max_log_metadata_entries: hudi.log_metadata_entries,
        max_log_metadata_value_bytes: hudi.log_metadata_value_bytes,
        max_log_metadata_bytes: hudi.log_metadata_bytes,
        max_compacted_block_times: hudi.compacted_block_times,
        max_raw_value_bytes: hudi.raw_value_bytes,
        max_page_size: hudi.page_size,
    }
}

/// The bounded table listing one remote Open may retain: never more objects
/// than the provider-path budget admits and never more than the fixed
/// listing ceiling.
fn remote_listing_bound(policy: &OpenBudgetPolicy) -> Result<usize, AdapterFailure> {
    usize::try_from(policy.hudi.provider_paths.min(MAX_REMOTE_LISTING_ENTRIES))
        .map_err(|_| AdapterFailure::new("invalidOpenBudget", "hudi"))
}

fn hudi_resource_vector(vector: &prisena_hudi::HudiNumericResourceVector) -> HudiResourceVector {
    HudiResourceVector {
        retained_bytes: vector.retained_bytes,
        retained_string_bytes: vector.retained_string_bytes,
        collection_allocation_bytes: vector.collection_allocation_bytes,
        raw_value_bytes: vector.raw_value_bytes,
        witnessed_subjects: vector.witnessed_subjects,
        provider_paths: vector.provider_paths,
        opaque_handles: vector.opaque_handles,
        timeline_occurrences: vector.timeline_occurrences,
        file_slices: vector.file_slices,
        log_blocks: vector.log_blocks,
        active_base_files: vector.active_base_files,
        remote_closure_retained_bytes: 0,
        positive_object_revisions: 0,
        negative_observations: 0,
        closure_members: 0,
    }
}

fn child_session_number(session_id: &str, ordinal: usize) -> Result<u64, AdapterFailure> {
    Ok(session_number(&format!("{session_id}:child:{ordinal}")))
}

fn hudi_failure(error: &HudiFailure, subject: &str) -> AdapterFailure {
    match error {
        HudiFailure::ContainmentViolation { .. } => {
            AdapterFailure::new("sourceOutsideScope", subject)
        }
        HudiFailure::SourceDrift { .. }
        | HudiFailure::UnknownSelection
        | HudiFailure::ProviderInventoryViolation => {
            AdapterFailure::new("sourceChanged", "revision")
        }
        HudiFailure::BoundExceeded { .. } => AdapterFailure::new("captureLimitExceeded", subject),
        HudiFailure::Unsupported { code, .. } => {
            AdapterFailure::new("unsupportedHudiFeature", code)
        }
        HudiFailure::UnstableObjectRevision { .. } => {
            AdapterFailure::new("revisionGuardUnavailable", subject)
        }
        HudiFailure::MutationDenied { .. } => AdapterFailure::new("mutationDenied", subject),
        HudiFailure::InvalidConfiguration { .. } | HudiFailure::UnsupportedScheme { .. } => {
            AdapterFailure::new("invalidSource", subject)
        }
        HudiFailure::ForgedReference | HudiFailure::InvalidPage { .. } => {
            AdapterFailure::new("invalidProjection", subject)
        }
        HudiFailure::ResourceAuditMismatch => {
            AdapterFailure::new("retainedAccountMismatch", subject)
        }
        HudiFailure::QueryUnavailable { .. } => AdapterFailure::new("queryUnavailable", subject),
        HudiFailure::Upstream { .. } | HudiFailure::Decode { .. } => {
            AdapterFailure::new("hudiCaptureFailed", subject)
        }
    }
}

fn remote_hudi_failure(remote: &HudiSource, error: &HudiFailure, subject: &str) -> AdapterFailure {
    let mapped = hudi_failure(error, subject);
    match error {
        HudiFailure::ContainmentViolation { .. }
        | HudiFailure::BoundExceeded { .. }
        | HudiFailure::Unsupported { .. }
        | HudiFailure::ForgedReference
        | HudiFailure::InvalidPage { .. }
        | HudiFailure::ResourceAuditMismatch
        | HudiFailure::QueryUnavailable { .. } => mapped,
        _ => remote.failure_or(
            match mapped.code.as_str() {
                "sourceChanged" => "sourceChanged",
                "invalidSource" => "invalidSource",
                "revisionGuardUnavailable" => "revisionGuardUnavailable",
                "mutationDenied" => "mutationDenied",
                _ => "hudiCaptureFailed",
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
        "measurement": "hudiBoundInstantAndNativeChildrenV1",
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
    encode(&value.map_err(|_| AdapterFailure::new("invalidProjection", "hudi"))?)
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

/// Resolve only the JVM helper closure copied beside the selected Format
/// Plugin tree. The Worker never consults PATH, environment variables, an
/// installed JVM or a source checkout for a generation runtime.
fn discover_hudi_resource_root() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    executable.ancestors().find_map(|ancestor| {
        if ancestor.file_name()?.to_str()? == "format-plugins" {
            ancestor
                .parent()
                .map(|parent| parent.join("generator-runtime"))
        } else {
            None
        }
    })
}

struct HudiGenerationExecutor {
    spec: GenerationSpec,
    helper: HudiRuntime,
}

impl prisena_format_worker_runtime::GenerationExecutor for HudiGenerationExecutor {
    fn execute(
        &self,
        plan: &GenerationPlan,
        staging_root: &Path,
        context: &JobExecutionContext,
    ) -> Result<GenerationExecution, AdapterFailure> {
        let observer = WorkerGenerationObserver::new(context, plan.outputs.len() as u32);
        let written = generate_hudi(&self.spec, staging_root, &self.helper, &observer)
            .map_err(generation_failure)?;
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
            let output_key = format!("{}-hudi", target.table.as_str());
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
            if directory_tree_bytes(&table_path)? != target.byte_count {
                return Err(AdapterFailure::new(
                    "generatedReadbackMismatch",
                    "generation",
                ));
            }
            let readback = read_back_generated_table(&table_path, target.row_count, context)?;
            readbacks.push(serde_json::json!({
                "outputKey": output_key,
                "requestedTime": readback.requested_time,
                "activeBaseFiles": readback.active_base_files,
                "declaredRows": target.row_count,
                "complete": true,
            }));
            outputs.push(GenerationWrittenOutput {
                output_key,
                table: target.table.as_str().into(),
                format: target.format.as_str().into(),
                target_kind: InspectionTargetKindV1::HudiTable,
                row_count: target.row_count,
                byte_count: target.byte_count,
                relative_output_path: declared.relative_output_path.clone(),
                relative_open_path: declared.relative_open_path.clone(),
            });
        }
        Ok(GenerationExecution {
            private_result: encode(&serde_json::json!({
                "schemaVersion": "prisena-hudi-generation-result-v1",
                "complete": true,
                "outputCount": outputs.len(),
                "formatOptions": self.spec.format_options.hudi,
                "container": "hudiTable",
                "readback": "boundCopyOnWriteInstant",
                "helper": {
                    "protocolVersion": self.helper.protocol_version(),
                    "javaVersion": self.helper.java_version(),
                    "architecture": self.helper.architecture(),
                    "inputFingerprint": self.helper.input_fingerprint(),
                },
                "outputs": readbacks,
            }))?,
            outputs,
        })
    }
}

struct GeneratedTableReadback {
    requested_time: String,
    active_base_files: usize,
}

/// Reads one generated table back before publication through the same exact
/// Open path a later Session uses: one completed COPY_ON_WRITE commit whose
/// Parquet base files together hold exactly the rows the helper confirmed.
fn read_back_generated_table(
    table_path: &Path,
    row_count: u64,
    context: &JobExecutionContext,
) -> Result<GeneratedTableReadback, AdapterFailure> {
    let readback_failed = || AdapterFailure::new("generatedReadbackFailed", "generation");
    let readback_mismatch = || AdapterFailure::new("generatedReadbackMismatch", "generation");
    let canonical = table_path.canonicalize().map_err(|_| readback_failed())?;
    let policy = OpenBudgetPolicy::default();
    let max_entries = usize::try_from(policy.hudi.provider_paths).map_err(|_| readback_failed())?;
    let store =
        HudiLocalObjectStore::new(canonical.clone(), max_entries).map_err(|_| readback_failed())?;
    let base_uri = url::Url::from_directory_path(&canonical)
        .map_err(|_| readback_failed())?
        .to_string();
    let workbench = HudiWorkbench::new(base_uri, Arc::new(store), hudi_open_policy(&policy))
        .map_err(|_| readback_failed())?;
    let runtime = current_thread_runtime("generation-readback")?;
    let arena = runtime.block_on(async {
        let selection = workbench
            .select_current()
            .await
            .map_err(|_| readback_mismatch())?;
        context.check_cancelled()?;
        workbench
            .open_selected(selection.as_str())
            .await
            .map_err(|_| readback_mismatch())
    })?;
    if arena.table_contract.table_type != "COPY_ON_WRITE"
        || !arena
            .table_contract
            .base_file_format
            .eq_ignore_ascii_case("parquet")
        || arena.bound_instant.action != "commit"
        || arena.active_base_files.is_empty()
        || !matches!(
            arena.query_availability(),
            HudiQueryAvailability::Available {
                exact_instant: true,
                mor_execution: false,
                ..
            }
        )
    {
        return Err(readback_mismatch());
    }
    let mut decoded_rows = 0_u64;
    for (ordinal, member) in arena.active_base_files.iter().enumerate() {
        context.check_cancelled()?;
        if !member.format.eq_ignore_ascii_case("parquet") {
            return Err(readback_mismatch());
        }
        let path = canonical.join(&member.relative_path);
        let metadata = std::fs::symlink_metadata(&path).map_err(|_| readback_failed())?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || !path
                .canonicalize()
                .map_err(|_| readback_failed())?
                .starts_with(&canonical)
        {
            return Err(readback_mismatch());
        }
        let (_, overview) = inspect_parquet_file_with_policy(
            &path,
            session_number(&format!(
                "generation-readback:{}:{ordinal}",
                canonical.display()
            )),
            &policy.parquet,
        )
        .map_err(|_| readback_mismatch())?;
        decoded_rows = decoded_rows
            .checked_add(overview.row_count)
            .ok_or_else(readback_mismatch)?;
    }
    if decoded_rows != row_count {
        return Err(readback_mismatch());
    }
    Ok(GeneratedTableReadback {
        requested_time: arena.bound_instant.requested_time.clone(),
        active_base_files: arena.active_base_files.len(),
    })
}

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

struct WorkerGenerationObserver<'a> {
    context: &'a JobExecutionContext,
    total_outputs: u32,
    acknowledged: Mutex<AcknowledgedRows>,
}

/// Writer progress restarts its row count for every table; the Job's
/// acknowledged rows must stay monotonic across the whole batch, so the
/// observer folds every finished output's final count into a running base.
#[derive(Default)]
struct AcknowledgedRows {
    completed_outputs: u32,
    completed_rows: u64,
}

impl<'a> WorkerGenerationObserver<'a> {
    fn new(context: &'a JobExecutionContext, total_outputs: u32) -> Self {
        Self {
            context,
            total_outputs,
            acknowledged: Mutex::new(AcknowledgedRows::default()),
        }
    }
}

impl GenerationObserver for WorkerGenerationObserver<'_> {
    fn checkpoint(&self) -> Result<(), GenerationError> {
        self.context
            .check_cancelled()
            .map_err(|failure| GenerationError::new(&failure.code, failure.subject))
    }

    fn update(&self, progress: WriterProgress) {
        let acknowledged_rows = {
            let mut state = self
                .acknowledged
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if progress.completed_outputs > state.completed_outputs {
                // A completion report carries the finished output's final rows.
                state.completed_rows = state.completed_rows.saturating_add(progress.rows_written);
                state.completed_outputs = progress.completed_outputs;
                state.completed_rows
            } else {
                state.completed_rows.saturating_add(progress.rows_written)
            }
        };
        self.context.report_generation_progress(
            "generating",
            Some(progress.table.as_str()),
            Some(progress.format.as_str()),
            acknowledged_rows,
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

fn hudi_contribution() -> AdapterContribution {
    let frontend_digest = managed_frontend_contracts_v1()
        .into_iter()
        .find(|contract| {
            contract.format_id == "hudi"
                && contract
                    .semantic_inputs
                    .iter()
                    .any(|input| input.revision == HUDI_FRONTEND_CONTRACT_REVISION_V1)
        })
        .expect("the managed catalog contains the Hudi frontend contract")
        .digest_sha256;
    let frontend = PrivateProfileDeclaration {
        profile_id: "frontend.hudi.v1".into(),
        kind: PrivateProfileKind::Frontend,
        sha256: frontend_digest,
    };
    let editor = profile("editor.datafusion.hudi.v1", PrivateProfileKind::Editor);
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
            "hudi.recognize.v1",
            "hudi.recognize",
            OperationClassV1::Control,
            &[],
            vec![],
        ),
        operation(
            "hudi.open.v1",
            "hudi.open",
            OperationClassV1::Open,
            &["hudi.recognize.v1"],
            source_authorities(),
        ),
        operation(
            "hudi.instant.v1",
            "hudi.instant",
            OperationClassV1::RetainedProjection,
            &["hudi.open.v1"],
            vec![],
        ),
        operation(
            "hudi.timeline.v1",
            "hudi.timeline",
            OperationClassV1::RetainedProjection,
            &["hudi.open.v1"],
            vec![],
        ),
        operation(
            "hudi.layout.v1",
            "hudi.layout",
            OperationClassV1::RetainedProjection,
            &["hudi.open.v1"],
            vec![],
        ),
        operation(
            "hudi.artifacts.v1",
            "hudi.artifacts",
            OperationClassV1::RetainedProjection,
            &["hudi.open.v1"],
            vec![],
        ),
        operation(
            "hudi.raw-values.v1",
            "hudi.raw-values",
            OperationClassV1::RetainedProjection,
            &["hudi.open.v1"],
            vec![],
        ),
        operation(
            "hudi.provider-inventory.v1",
            "hudi.provider-inventory",
            OperationClassV1::RetainedProjection,
            &["hudi.open.v1"],
            vec![],
        ),
        operation(
            "hudi.quick-look.v1",
            "hudi.quick-look",
            OperationClassV1::RetainedProjection,
            &["hudi.open.v1"],
            vec![],
        ),
        operation(
            "hudi.query.v1",
            "hudi.query",
            OperationClassV1::EngineExecution,
            &[],
            source_authorities(),
        ),
        operation(
            "hudi.generate.v1",
            "hudi.generate",
            OperationClassV1::Generation,
            &[],
            vec![OperationAuthorityKindV1::OutputTransaction],
        ),
        operation(
            "hudi.child.parquet.structure.v1",
            "hudi.child.parquet.structure",
            OperationClassV1::RetainedProjection,
            &["hudi.artifacts.v1"],
            vec![],
        ),
        operation(
            "hudi.child.parquet.preview.v1",
            "hudi.child.parquet.preview",
            OperationClassV1::LiveRead,
            &["hudi.child.parquet.structure.v1"],
            source_authorities(),
        ),
        operation(
            "hudi.child.parquet.page-introspect.v1",
            "hudi.child.parquet.page-introspect",
            OperationClassV1::LiveRead,
            &["hudi.child.parquet.structure.v1"],
            source_authorities(),
        ),
    ];
    let functions = [
        ("hudi.recognize", &[][..]),
        ("hudi.open", &["hudi.recognize"][..]),
        ("hudi.instant", &["hudi.open"][..]),
        ("hudi.timeline", &["hudi.open"][..]),
        ("hudi.layout", &["hudi.open"][..]),
        ("hudi.artifacts", &["hudi.open"][..]),
        ("hudi.raw-values", &["hudi.open"][..]),
        ("hudi.provider-inventory", &["hudi.open"][..]),
        ("hudi.quick-look", &["hudi.open"][..]),
        ("hudi.query", &[][..]),
        ("hudi.generate", &[][..]),
        ("hudi.child.parquet.structure", &["hudi.artifacts"][..]),
        (
            "hudi.child.parquet.preview",
            &["hudi.child.parquet.structure"][..],
        ),
        (
            "hudi.child.parquet.page-introspect",
            &["hudi.child.parquet.structure"][..],
        ),
    ]
    .into_iter()
    .map(|(function_id, requires)| function(function_id, requires, &frontend.profile_id))
    .collect();
    AdapterContribution {
        adapter_id: "adapter.hudi.production.v1".into(),
        format_id: "hudi".into(),
        inspection_target_kinds: vec![InspectionTargetKind::HudiTable],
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
                "settings.datafusion.hudi.v1",
                PrivateProfileKind::SettingsSchema,
            );
            let evidence = [
                ("evidence.datafusion.raw.hudi.v1", QueryEvidenceKindV1::Raw),
                ("evidence.datafusion.map.hudi.v1", QueryEvidenceKindV1::Map),
                (
                    "evidence.datafusion.profile.hudi.v1",
                    QueryEvidenceKindV1::Profile,
                ),
                (
                    "evidence.datafusion.metrics.hudi.v1",
                    QueryEvidenceKindV1::Metrics,
                ),
                (
                    "evidence.datafusion.plan-only.hudi.v1",
                    QueryEvidenceKindV1::PlanOnly,
                ),
            ]
            .map(|(id, kind)| (profile(id, PrivateProfileKind::Evidence), kind));
            profiles.push(settings.clone());
            profiles.extend(evidence.iter().map(|(profile, _)| profile.clone()));
            let editor = profiles
                .iter()
                .find(|profile| Some(&profile.profile_id) == editor_profile_id.as_ref())
                .expect("the Hudi Query editor profile is declared");
            let query = QueryImplementationDeclarationV1 {
                accepted_target_kinds: vec![InspectionTargetKindV1::HudiTable],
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
                .then_some(InspectionTargetKindV1::HudiTable),
            query,
        },
        requires: requires.iter().map(|value| (*value).into()).collect(),
        accepted_target_kinds: vec![InspectionTargetKind::HudiTable],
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
