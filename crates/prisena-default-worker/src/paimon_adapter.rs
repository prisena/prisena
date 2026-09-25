use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Read};
use std::ops::Range;
use std::os::unix::fs::OpenOptionsExt;
#[cfg(feature = "generate-paimon")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::util::display::array_value_to_string;
use datafusion::catalog::TableProvider;
use futures_util::StreamExt;
use prisena_avro::{
    AvroInput, AvroSubject, checked_arrow_reader_from_bufread, introspect_avro_block,
    stage_avro_open,
};
use prisena_capture::{
    CaptureLimits, CaptureRuntime, PaimonCaptureLimits, ResourceDelta, RetainedAudit,
};
use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_plugin_contract::{
    InspectionTargetKindV1, OperationAuthorityKindV1, OperationClassV1, OperationDeclarationV1,
    PAIMON_FRONTEND_CONTRACT_REVISION_V1, PlatformIdentity, QUERY_RUN_ENVELOPE_SCHEMA_V1,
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
#[cfg(feature = "generate-paimon")]
use prisena_format_worker_runtime::{
    GenerationExecution, GenerationOutputIdentity, GenerationPlan, GenerationWrittenOutput,
    execute_generation_job,
};
#[cfg(feature = "generate-paimon")]
use prisena_generator::{
    GenerationError, GenerationObserver, GenerationSpec, WriterProgress, generate_paimon,
};
use prisena_model::quick_look::QuickLookRequest;
use prisena_model::{
    DataTypeFamily, OpenBudgetPolicy, PaimonResourceVector, RemoteReadBudgetPolicy, page_bounds,
    truncate_chars,
};
use prisena_orc::{
    OrcInput, OrcOpenPolicy, OrcStreamDetailRequest, OrcSubject, checked_arrow_reader,
    introspect_orc_stream, stage_orc_open,
};
use prisena_paimon::{
    PaimonAccountItemLocationRequest, PaimonAccountPageKind, PaimonAccountPageRequest,
    PaimonExternalDataFormat, PaimonPreviewRead, PaimonPreviewScope, PaimonSession,
    open_paimon_table_with_capture, open_remote_paimon_table_with_capture,
};
use prisena_parquet::{
    ParquetPreviewScope, ParquetRandomAccess, ParquetRangeFuture, ParquetSubject, ensure_unchanged,
    get_column_chunks, get_parquet_pages, get_row_groups,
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
use crate::paimon_source::{
    CaptureSource, FrozenClosure, PreparedSource, ReadPurpose, TableObjectReader,
};
use crate::query_engine::{DataFusionSettings, execute_query_async};
use crate::session_admission::SessionAdmission;

const MIB: u64 = 1024 * 1024;
const MAX_PRIVATE_PAGE_LIMIT: usize = 500;
const MAX_PREVIEW_OFFSET: usize = 500;
const MAX_PREVIEW_BYTES: usize = 2 * 1024 * 1024;

pub(crate) struct PaimonAdapter {
    sessions: Mutex<BTreeMap<String, PaimonWorkerSession>>,
    admission: Arc<SessionAdmission>,
}

impl PaimonAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
        }
    }
}

#[derive(Clone)]
struct PaimonWorkerSession {
    window_id: String,
    source_reference: String,
    format: Arc<PaimonSession>,
    source: PaimonSessionSource,
    orc_children: BTreeMap<String, OrcChild>,
    avro_children: BTreeMap<String, AvroChild>,
    retained_bytes: u64,
    query_revision: String,
    projection_limit: usize,
    remote_read_budget: RemoteReadBudgetPolicy,
    open_policy: OpenBudgetPolicy,
    applied_policy: AppliedOpenBudget,
}

#[derive(Clone)]
enum PaimonSessionSource {
    Local { root: PathBuf },
    Remote { closure: FrozenClosure },
}

#[derive(Clone)]
enum ChildSource {
    Local(PathBuf),
    Remote(String),
}

#[derive(Clone)]
struct OrcChild {
    subject: OrcSubject,
    source: ChildSource,
    open_policy: OrcOpenPolicy,
}

#[derive(Clone)]
struct AvroChild {
    subject: AvroSubject,
    schema: SchemaRef,
    source: ChildSource,
}

impl DefaultFormatAdapter for PaimonAdapter {
    fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
        paimon_contribution()
    }

    fn execute(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        match job.operation_key.as_str() {
            "paimon.open.v1" => {
                let request = decode::<PaimonOpenRequest>(&job.private_request, "open")?;
                self.open(&mut job, request, context)
            }
            "paimon.logical-preview.v1" => {
                let request = decode::<PreviewRequest>(&job.private_request, "preview")?;
                self.preview(&mut job, request, context)
            }
            "paimon.query.v1" => {
                let request = decode::<QueryRequest>(&job.private_request, "query")?;
                self.query(&mut job, request, context)
            }
            #[cfg(feature = "generate-paimon")]
            "paimon.generate.v1" => {
                let spec = decode::<GenerationSpec>(&job.private_request, "generation")?;
                self.generate(job, spec, context)
            }
            "paimon.child.parquet.preview.v1" => {
                let request = decode::<ParquetChildPreviewRequest>(
                    &job.private_request,
                    "childParquetPreview",
                )?;
                self.parquet_child_preview(&mut job, request, context)
            }
            "paimon.child.parquet.page-introspect.v1" => {
                let request =
                    decode::<ParquetChildPageRequest>(&job.private_request, "childParquetPage")?;
                self.parquet_child_page(&mut job, request, context)
            }
            "paimon.child.orc.preview.v1" => {
                let request =
                    decode::<ChildPreviewRequest>(&job.private_request, "childOrcPreview")?;
                self.orc_child_preview(&mut job, request, context)
            }
            "paimon.child.orc.stream-introspect.v1" => {
                let request =
                    decode::<OrcChildStreamRequest>(&job.private_request, "childOrcStream")?;
                self.orc_child_stream(&mut job, request, context)
            }
            "paimon.child.avro.preview.v1" => {
                let request =
                    decode::<ChildPreviewRequest>(&job.private_request, "childAvroPreview")?;
                self.avro_child_preview(&mut job, request, context)
            }
            "paimon.child.avro.block-detail.v1" => {
                let request =
                    decode::<AvroChildBlockRequest>(&job.private_request, "childAvroBlock")?;
                self.avro_child_block(&mut job, request, context)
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
            "paimon.snapshot.v1" => {
                decode::<EmptyRequest>(&request.private_request, "snapshot")?;
                encode(&serde_json::json!({
                    "overview": session.format.overview(),
                    "currentRevision": session.format.current_revision_root(),
                    "appliedOpenBudget": session.applied_policy,
                    "retainedAccount": retained_account(session.retained_bytes),
                }))?
            }
            "paimon.schema.v1" => {
                decode::<EmptyRequest>(&request.private_request, "schema")?;
                let root = session.format.current_revision_root();
                encode(&serde_json::json!({
                    "targetRevision": root.target_revision,
                    "overview": session.format.overview(),
                }))?
            }
            "paimon.manifests.v1" => {
                let request =
                    decode::<ManifestProjectionRequest>(&request.private_request, "manifests")?;
                match request {
                    ManifestProjectionRequest::Occurrences { offset, limit } => {
                        encode_leaf(session.format.current_account_page(
                            PaimonAccountPageRequest {
                                kind: PaimonAccountPageKind::ManifestOccurrences,
                                parent: None,
                                offset,
                                limit: limit.min(session.projection_limit),
                            },
                        ))?
                    }
                    ManifestProjectionRequest::Artifacts { offset, limit } => {
                        encode_leaf(session.format.current_account_page(
                            PaimonAccountPageRequest {
                                kind: PaimonAccountPageKind::ManifestArtifacts,
                                parent: None,
                                offset,
                                limit: limit.min(session.projection_limit),
                            },
                        ))?
                    }
                    ManifestProjectionRequest::Entries {
                        manifest_reference,
                        offset,
                        limit,
                    } => encode_leaf(session.format.manifest_entries_page(
                        &manifest_reference,
                        offset,
                        limit.min(session.projection_limit),
                    ))?,
                    ManifestProjectionRequest::Summaries { offset, limit } => encode(
                        &session
                            .format
                            .manifests_page(offset, limit.min(session.projection_limit)),
                    )?,
                    ManifestProjectionRequest::Page {
                        kind,
                        parent,
                        offset,
                        limit,
                    } => {
                        if !MANIFEST_PAGE_KINDS.contains(&kind) {
                            return Err(AdapterFailure::new("invalidProjection", "manifests"));
                        }
                        encode_leaf(session.format.current_account_page(
                            PaimonAccountPageRequest {
                                kind,
                                parent,
                                offset,
                                limit: limit.min(session.projection_limit),
                            },
                        ))?
                    }
                    ManifestProjectionRequest::Locate {
                        kind,
                        parent,
                        reference,
                        limit,
                    } => {
                        if !MANIFEST_PAGE_KINDS.contains(&kind) {
                            return Err(AdapterFailure::new("invalidProjection", "manifests"));
                        }
                        encode_leaf(session.format.locate_current_account_item(
                            PaimonAccountItemLocationRequest {
                                kind,
                                parent,
                                reference,
                                limit: limit.min(session.projection_limit),
                            },
                        ))?
                    }
                    ManifestProjectionRequest::RetainedValue {
                        retained_value_reference,
                        offset,
                        limit,
                    } => encode_leaf(session.format.retained_value_window(
                        &retained_value_reference,
                        offset,
                        limit,
                    ))?,
                }
            }
            "paimon.membership.v1" => project_account_page(
                &session,
                &request.private_request,
                &[PaimonAccountPageKind::DataFileIdentities],
                "membership",
            )?,
            "paimon.layout.v1" => project_account_page(
                &session,
                &request.private_request,
                &[
                    PaimonAccountPageKind::Partitions,
                    PaimonAccountPageKind::BucketCoordinates,
                    PaimonAccountPageKind::DataFileIdentities,
                ],
                "layout",
            )?,
            "paimon.changelog.v1" => project_account_page(
                &session,
                &request.private_request,
                &[PaimonAccountPageKind::ChangelogEntries],
                "changelog",
            )?,
            "paimon.indexes.v1" => project_account_page(
                &session,
                &request.private_request,
                &[
                    PaimonAccountPageKind::IndexEntries,
                    PaimonAccountPageKind::DeletionVectors,
                ],
                "indexes",
            )?,
            "paimon.quick-look.v1" => {
                let request = decode::<QuickLookRequest>(&request.private_request, "quickLook")?;
                encode_leaf(session.format.quick_look_account(&request))?
            }
            "paimon.child.parquet.structure.v1" => {
                let request = decode::<ParquetChildStructureRequest>(
                    &request.private_request,
                    "childParquetStructure",
                )?;
                project_parquet_child(&session, request)?
            }
            "paimon.child.orc.structure.v1" => {
                let request = decode::<OrcChildStructureRequest>(
                    &request.private_request,
                    "childOrcStructure",
                )?;
                project_orc_child(&session, request)?
            }
            "paimon.child.avro.structure.v1" => {
                let request = decode::<AvroChildStructureRequest>(
                    &request.private_request,
                    "childAvroStructure",
                )?;
                project_avro_child(&session, request)?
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

impl PaimonAdapter {
    fn open(
        &self,
        job: &mut AdapterJob,
        request: PaimonOpenRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let authority = job
            .source
            .as_ref()
            .cloned()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "source"))?;
        let open_policy = resolve_open_policy(request.open_budget, job.read_policy)?;
        let remote_read_budget = resolve_remote_read_budget(request.remote_read_budget)?;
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
            let remote = CaptureSource::bind(
                authority.clone(),
                credential,
                &remote_read_budget,
                open_policy.paimon.remote_closure.clone(),
                context.clone(),
                Duration::from_secs(job.read_policy.open_deadline_seconds),
            )?;
            runtime.block_on(open_remote(
                &remote,
                &session_id,
                &open_policy,
                &capture,
                &context,
            ))?
        } else {
            let root = authority
                .local_table_root()
                .map_err(source_access_failure)?;
            runtime.block_on(open_local(
                &authority,
                root,
                &session_id,
                &open_policy,
                &capture,
                &context,
            ))?
        };
        context.check_cancelled()?;

        let format_audit = opened
            .format
            .remeasure_retained_audit()
            .map_err(|_| AdapterFailure::new("retainedAccountMismatch", "paimon"))?;
        capture
            .charge_metadata_source_read(opened.format.metadata_source_read_bytes())
            .map_err(capture_failure)?;
        let child_retained = opened
            .orc_children
            .values()
            .map(|child| child.subject.retained_bytes())
            .chain(
                opened
                    .avro_children
                    .values()
                    .map(|child| child.subject.retained_bytes()),
            )
            .try_fold(0_u64, |total, value| total.checked_add(value))
            .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "children"))?;
        if child_retained > open_policy.paimon.physical_structure.retained_bytes {
            return Err(AdapterFailure::new("physicalStructureLimit", "children"));
        }
        let child_count = u64::try_from(opened.orc_children.len() + opened.avro_children.len())
            .map_err(|_| AdapterFailure::new("retainedAccountOverflow", "children"))?;
        let closure_audit = match &opened.source {
            PaimonSessionSource::Local { .. } => None,
            PaimonSessionSource::Remote { closure } => Some(closure.audit()),
        };
        let closure_retained = closure_audit.map_or(0, |audit| audit.retained_bytes);
        let closure_members = closure_audit.map_or(0, |audit| audit.members);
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
        let mut resources = format_audit.paimon_resources;
        if let Some(closure) = closure_audit {
            resources.remote_closure_retained_bytes = closure.retained_bytes;
            resources.positive_object_revisions = closure.positive_object_revisions;
            resources.negative_observations = closure.negative_observations;
            resources.closure_members = closure.members;
        }
        let current = current_revision_resources(resources);
        let remaining_resources = resources
            .checked_sub(current)
            .map_err(|_| AdapterFailure::new("retainedAccountMismatch", "paimon"))?;
        let format_base = format_audit
            .retained_bytes
            .checked_sub(current.current_revision_retained_bytes)
            .ok_or_else(|| AdapterFailure::new("retainedAccountMismatch", "paimon"))?;
        capture
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(
                        format_base.checked_add(closure_retained).ok_or_else(|| {
                            AdapterFailure::new("retainedAccountOverflow", "paimon")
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
                    .paimon(remaining_resources),
            )
            .map_err(capture_failure)?
            .commit()
            .map_err(capture_failure)?;
        let retained_account = capture
            .seal_with_paimon(retained, resources)
            .map_err(capture_failure)?;

        let applied_policy = AppliedOpenBudget::new(
            &job.policy_revision,
            job.read_policy,
            open_policy.clone(),
            remote_read_budget.clone(),
        );
        let private_result = encode(&serde_json::json!({
            "schemaVersion": "prisena-paimon-open-result-v1",
            "overview": opened.format.overview(),
            "currentRevision": opened.format.current_revision_root(),
            "childStructure": {
                "parquet": opened.format.parquet_subject_count(),
                "orc": opened.orc_children.len(),
                "avro": opened.avro_children.len(),
                "complete": true,
            },
            "appliedOpenBudget": applied_policy,
            "retainedAccount": retained_account,
        }))?;
        let query_revision = query_revision(&opened.format.overview().source_revision);
        let session = PaimonWorkerSession {
            window_id,
            source_reference: authority.source_reference().to_owned(),
            format: opened.format,
            source: opened.source,
            orc_children: opened.orc_children,
            avro_children: opened.avro_children,
            retained_bytes,
            query_revision,
            projection_limit,
            remote_read_budget,
            open_policy,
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
        if request.offset > MAX_PREVIEW_OFFSET {
            return Err(AdapterFailure::new("previewOffsetLimit", "preview"));
        }
        let session = self.session_for_job(job)?;
        let limit = if request.limit == 0 {
            50
        } else {
            request.limit.min(100).min(session.projection_limit)
        };
        let runtime = current_thread_runtime("preview")?;
        let source = prepare_session_source(job, &session, context.clone(), ReadPurpose::LiveRead)?;
        let preview = runtime.block_on(async {
            validate_before(&session, &source).await?;
            let read = match &source {
                PreparedSessionSource::Local { .. } => session
                    .format
                    .prepare_preview_read(&request.scope)
                    .await
                    .map_err(|_| AdapterFailure::new("previewFailed", "paimon"))?,
                PreparedSessionSource::Remote(remote) => session
                    .format
                    .prepare_remote_preview_read(&request.scope, remote.operator())
                    .await
                    .map_err(|_| remote.failure_or("previewFailed", "paimon"))?,
            };
            let preview = collect_preview_window(read, request.offset, limit).await?;
            validate_after(&session, &source).await?;
            Ok::<_, AdapterFailure>(preview)
        })?;
        Ok(result(encode(&preview)?))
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
        let contribution = paimon_contribution();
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
            validate_before(&session, &source).await?;
            let table = match &source {
                PreparedSessionSource::Local { .. } => session
                    .format
                    .queryable()
                    .map_err(|_| AdapterFailure::new("queryUnavailable", "paimon"))?
                    .clone(),
                PreparedSessionSource::Remote(remote) => session
                    .format
                    .remote_queryable_with_operator(remote.operator())
                    .await
                    .map_err(|_| remote.failure_or("queryUnavailable", "paimon"))?,
            };
            let provider = paimon_datafusion::PaimonTableProvider::try_new(table)
                .map(|provider| Arc::new(provider) as Arc<dyn TableProvider>)
                .map_err(|_| AdapterFailure::new("providerBuildFailed", "paimon"))?;
            let output =
                execute_query_async(provider, &request.sql, &job.job_id, settings, retention).await;
            if output.is_ok() {
                validate_after(&session, &source).await?;
            }
            output.map_err(|_| {
                if context.is_cancelled() {
                    AdapterFailure::canceled()
                } else {
                    match &source {
                        PreparedSessionSource::Remote(remote) => {
                            remote.failure_or("queryExecutionFailed", "datafusion")
                        }
                        PreparedSessionSource::Local { .. } => {
                            AdapterFailure::new("queryExecutionFailed", "datafusion")
                        }
                    }
                }
            })
        })?;
        context.check_cancelled()?;
        context.report_progress("validate", 1, Some(2));
        let private_result = encode(&serde_json::json!({
            "schemaVersion": "prisena-datafusion-query-result-v1",
            "runId": job.job_id,
            "sql": request.sql,
            "targetRevision": session.format.overview().source_revision,
            "engineVersion": datafusion::DATAFUSION_VERSION,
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
                private_binding_schema: query_profile_identity("target.paimon.session.v1"),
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

    #[cfg(feature = "generate-paimon")]
    fn generate(
        &self,
        job: AdapterJob,
        spec: GenerationSpec,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        spec.validate_paimon()
            .map_err(|_| AdapterFailure::new("invalidGenerationRequest", "generation"))?;
        let plan = GenerationPlan {
            outputs: spec
                .tables
                .iter()
                .map(|table| GenerationOutputIdentity {
                    output_key: format!("{}-paimon", table.as_str()),
                    table: table.as_str().into(),
                    format: "paimon".into(),
                    target_kind: InspectionTargetKindV1::PaimonTable,
                    relative_output_path: format!("paimon/{}", table.as_str()),
                    relative_open_path: format!("paimon/{}", table.as_str()),
                })
                .collect(),
        };
        execute_generation_job(&job, &context, plan, &PaimonGenerationExecutor { spec })
    }

    fn session(
        &self,
        session_id: &str,
        window_id: Option<&str>,
    ) -> Result<PaimonWorkerSession, AdapterFailure> {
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

    fn session_for_job(&self, job: &AdapterJob) -> Result<PaimonWorkerSession, AdapterFailure> {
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

struct OpenedPaimon {
    format: Arc<PaimonSession>,
    source: PaimonSessionSource,
    orc_children: BTreeMap<String, OrcChild>,
    avro_children: BTreeMap<String, AvroChild>,
}

async fn open_local(
    authority: &AdapterSourceAuthority,
    root: PathBuf,
    session_id: &str,
    policy: &OpenBudgetPolicy,
    capture: &CaptureRuntime,
    context: &JobExecutionContext,
) -> Result<OpenedPaimon, AdapterFailure> {
    let format =
        open_paimon_table_with_capture(root.clone(), session_number(session_id), policy, capture)
            .await
            .map_err(|_| AdapterFailure::new("paimonCaptureFailed", "open"))?;
    authority
        .local_table_root()
        .map_err(source_access_failure)?;
    let mut physical = PhysicalFamilyAdmission::default();
    let mut orc_children = BTreeMap::new();
    let mut avro_children = BTreeMap::new();
    for (ordinal, (reference, external)) in format.external_data_files().into_iter().enumerate() {
        context.check_cancelled()?;
        let path = authority
            .authorize_local_path(&external.path)
            .map_err(source_access_failure)?;
        match external.format {
            PaimonExternalDataFormat::Orc => {
                let open_policy = OrcOpenPolicy::from_budget(&policy.orc)
                    .map_err(|_| AdapterFailure::new("invalidOpenBudget", "orc"))?;
                let staged = stage_orc_open(
                    LocalRangeInput::new(path.clone(), authority.clone(), context.clone()),
                    &format!("{session_id}-orc-{ordinal}"),
                    open_policy,
                    capture,
                )
                .await
                .map_err(|_| AdapterFailure::new("childCaptureFailed", "orc"))?;
                format
                    .ensure_child_live(&reference)
                    .map_err(|_| AdapterFailure::new("sourceChanged", "child"))?;
                physical.admit_orc(&staged.subject, policy)?;
                reserve_child(capture, staged.subject.retained_bytes())?;
                orc_children.insert(
                    reference,
                    OrcChild {
                        subject: staged.subject,
                        source: ChildSource::Local(path),
                        open_policy,
                    },
                );
            }
            PaimonExternalDataFormat::Avro => {
                let staged = stage_avro_open(
                    LocalRangeInput::new(path.clone(), authority.clone(), context.clone()),
                    &format!("{session_id}-avro-{ordinal}"),
                    &policy.avro,
                    capture,
                )
                .await
                .map_err(|_| AdapterFailure::new("childCaptureFailed", "avro"))?;
                let reader =
                    GuardedLocalReader::open(path.clone(), authority.clone(), context.clone())?;
                let schema =
                    checked_arrow_reader_from_bufread(BufReader::new(reader), &policy.avro)
                        .map_err(|_| AdapterFailure::new("childCaptureFailed", "avro"))?
                        .schema();
                format
                    .ensure_child_live(&reference)
                    .map_err(|_| AdapterFailure::new("sourceChanged", "child"))?;
                physical.admit_avro(&staged.subject, policy)?;
                reserve_child(capture, staged.subject.retained_bytes())?;
                avro_children.insert(
                    reference,
                    AvroChild {
                        subject: staged.subject,
                        schema,
                        source: ChildSource::Local(path),
                    },
                );
            }
        }
    }
    authority
        .local_table_root()
        .map_err(source_access_failure)?;
    format
        .ensure_snapshot_present()
        .and_then(|()| format.ensure_live_sources_unchanged())
        .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
    Ok(OpenedPaimon {
        format: Arc::new(format),
        source: PaimonSessionSource::Local { root },
        orc_children,
        avro_children,
    })
}

async fn open_remote(
    remote: &CaptureSource,
    session_id: &str,
    policy: &OpenBudgetPolicy,
    capture: &CaptureRuntime,
    context: &JobExecutionContext,
) -> Result<OpenedPaimon, AdapterFailure> {
    let format = open_remote_paimon_table_with_capture(
        remote.operator(),
        remote.source_name().to_owned(),
        remote.source_path().to_owned(),
        session_number(session_id),
        policy,
        capture,
    )
    .await
    .map_err(|error| {
        // SnapshotManager probes the absent next Snapshot when binding LATEST.
        // That expected 404 can be the last low-level read outcome, but it
        // cannot replace a later, authoritative Open budget failure.
        if error.starts_with("Open budget exceeded for Paimon manifest entries:") {
            AdapterFailure::new("paimonManifestEntryLimitExceeded", "open")
        } else if error.starts_with("Open budget exceeded") {
            AdapterFailure::new("captureLimitExceeded", "open")
        } else {
            remote.failure_or("paimonCaptureFailed", "open")
        }
    })?;
    let mut physical = PhysicalFamilyAdmission::default();
    let mut orc_children = BTreeMap::new();
    let mut avro_children = BTreeMap::new();
    for (ordinal, (reference, external)) in format.external_data_files().into_iter().enumerate() {
        context.check_cancelled()?;
        let relative_path = format
            .remote_file_path(&reference)
            .map_err(|_| AdapterFailure::new("sourceOutsideClosure", "child"))?;
        match external.format {
            PaimonExternalDataFormat::Orc => {
                let open_policy = OrcOpenPolicy::from_budget(&policy.orc)
                    .map_err(|_| AdapterFailure::new("invalidOpenBudget", "orc"))?;
                let staged = stage_orc_open(
                    remote.reader(&relative_path)?,
                    &format!("{session_id}-orc-{ordinal}"),
                    open_policy,
                    capture,
                )
                .await
                .map_err(|_| remote.failure_or("childCaptureFailed", "orc"))?;
                physical.admit_orc(&staged.subject, policy)?;
                reserve_child(capture, staged.subject.retained_bytes())?;
                orc_children.insert(
                    reference,
                    OrcChild {
                        subject: staged.subject,
                        source: ChildSource::Remote(relative_path),
                        open_policy,
                    },
                );
            }
            PaimonExternalDataFormat::Avro => {
                let staged = stage_avro_open(
                    remote.reader(&relative_path)?,
                    &format!("{session_id}-avro-{ordinal}"),
                    &policy.avro,
                    capture,
                )
                .await
                .map_err(|_| remote.failure_or("childCaptureFailed", "avro"))?;
                let object = remote.reader(&relative_path)?;
                let length = object
                    .length()
                    .await
                    .map_err(|_| remote.failure_or("childCaptureFailed", "avro"))?;
                let handle = tokio::runtime::Handle::current();
                let avro_policy = policy.avro.clone();
                let schema = tokio::task::spawn_blocking(move || {
                    checked_arrow_reader_from_bufread(
                        BufReader::new(object.blocking(handle, length)),
                        &avro_policy,
                    )
                    .map(|reader| reader.schema())
                })
                .await
                .map_err(|_| AdapterFailure::new("childCaptureFailed", "avro"))?
                .map_err(|_| remote.failure_or("childCaptureFailed", "avro"))?;
                physical.admit_avro(&staged.subject, policy)?;
                reserve_child(capture, staged.subject.retained_bytes())?;
                avro_children.insert(
                    reference,
                    AvroChild {
                        subject: staged.subject,
                        schema,
                        source: ChildSource::Remote(relative_path),
                    },
                );
            }
        }
    }
    let closure = remote.freeze().await?;
    Ok(OpenedPaimon {
        format: Arc::new(format),
        source: PaimonSessionSource::Remote { closure },
        orc_children,
        avro_children,
    })
}

impl PaimonAdapter {
    fn parquet_child_preview(
        &self,
        job: &mut AdapterJob,
        request: ParquetChildPreviewRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        let subject = session
            .format
            .parquet_subject(&request.file_reference)
            .map_err(|_| AdapterFailure::new("unknownChildReference", "parquet"))?;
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
            .format
            .parquet_subject(&request.file_reference)
            .map_err(|_| AdapterFailure::new("unknownChildReference", "parquet"))?;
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

    fn orc_child_preview(
        &self,
        job: &mut AdapterJob,
        request: ChildPreviewRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        let child = session
            .orc_children
            .get(&request.file_reference)
            .cloned()
            .ok_or_else(|| AdapterFailure::new("unknownChildReference", "orc"))?;
        let source = prepare_session_source(job, &session, context.clone(), ReadPurpose::LiveRead)?;
        let input = child_orc_input(&child, &source, context)?;
        let runtime = current_thread_runtime("child-orc-preview")?;
        runtime.block_on(validate_before(&session, &source))?;
        let capture = live_capture_runtime(&job.policy_revision, job.read_policy)?;
        let preview = runtime.block_on(preview_orc_rows(
            &child.subject,
            input,
            capture,
            child.subject.overview().rows,
            request.offset,
            request.limit.min(session.projection_limit),
        ))?;
        runtime.block_on(validate_after(&session, &source))?;
        Ok(result(encode(&preview)?))
    }

    fn orc_child_stream(
        &self,
        job: &mut AdapterJob,
        request: OrcChildStreamRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        let child = session
            .orc_children
            .get(&request.file_reference)
            .cloned()
            .ok_or_else(|| AdapterFailure::new("unknownChildReference", "orc"))?;
        let source =
            prepare_session_source(job, &session, context.clone(), ReadPurpose::PhysicalDetail)?;
        let input = child_orc_input(&child, &source, context)?;
        let runtime = current_thread_runtime("child-orc-stream")?;
        runtime.block_on(validate_before(&session, &source))?;
        let capture = live_capture_runtime(&job.policy_revision, job.read_policy)?;
        let detail = runtime
            .block_on(introspect_orc_stream(
                &child.subject,
                input,
                OrcStreamDetailRequest {
                    stripe_ordinal: request.stripe_ordinal,
                    stream_ordinal: request.stream_ordinal,
                    offset: request.offset,
                    limit: request.limit.min(session.projection_limit),
                },
                child.open_policy,
                &capture,
            ))
            .map_err(|_| source.failure_or("streamIntrospectFailed", "orc"))?;
        runtime.block_on(validate_after(&session, &source))?;
        Ok(result(encode(&detail)?))
    }

    fn avro_child_preview(
        &self,
        job: &mut AdapterJob,
        request: ChildPreviewRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        let child = session
            .avro_children
            .get(&request.file_reference)
            .cloned()
            .ok_or_else(|| AdapterFailure::new("unknownChildReference", "avro"))?;
        let source = prepare_session_source(job, &session, context.clone(), ReadPurpose::LiveRead)?;
        let runtime = current_thread_runtime("child-avro-preview")?;
        runtime.block_on(validate_before(&session, &source))?;
        let reader = prepare_avro_reader(&runtime, &child, &source, context, &session.open_policy)?;
        let preview = preview_avro_rows(
            reader,
            Arc::clone(&child.schema),
            child.subject.overview().object_count,
            request.offset,
            request.limit.min(session.projection_limit),
        )?;
        runtime.block_on(validate_after(&session, &source))?;
        Ok(result(encode(&preview)?))
    }

    fn avro_child_block(
        &self,
        job: &mut AdapterJob,
        request: AvroChildBlockRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        let child = session
            .avro_children
            .get(&request.file_reference)
            .cloned()
            .ok_or_else(|| AdapterFailure::new("unknownChildReference", "avro"))?;
        let source =
            prepare_session_source(job, &session, context.clone(), ReadPurpose::PhysicalDetail)?;
        let input = child_avro_input(&child, &source, context)?;
        let runtime = current_thread_runtime("child-avro-block")?;
        runtime.block_on(validate_before(&session, &source))?;
        let capture = live_capture_runtime(&job.policy_revision, job.read_policy)?;
        let detail = runtime
            .block_on(introspect_avro_block(
                &child.subject,
                input,
                request.block_ordinal,
                &capture,
            ))
            .map_err(|_| source.failure_or("blockDetailFailed", "avro"))?;
        runtime.block_on(validate_after(&session, &source))?;
        Ok(result(encode(&detail)?))
    }
}

enum PreparedSessionSource {
    Local {
        authority: AdapterSourceAuthority,
        root: PathBuf,
    },
    Remote(PreparedSource),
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
    session: &PaimonWorkerSession,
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
        PaimonSessionSource::Local { root } => {
            let current = authority
                .local_table_root()
                .map_err(source_access_failure)?;
            if &current != root {
                return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
            }
            Ok(PreparedSessionSource::Local {
                authority,
                root: root.clone(),
            })
        }
        PaimonSessionSource::Remote { closure } => {
            let credential = job
                .credential
                .take()
                .ok_or_else(|| AdapterFailure::new("credentialUnavailable", "credential"))?;
            Ok(PreparedSessionSource::Remote(PreparedSource::bind(
                authority,
                credential,
                closure.clone(),
                purpose,
                &session.remote_read_budget,
                context,
            )?))
        }
    }
}

async fn validate_before(
    session: &PaimonWorkerSession,
    source: &PreparedSessionSource,
) -> Result<(), AdapterFailure> {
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
                .format
                .ensure_snapshot_present()
                .and_then(|()| session.format.ensure_live_sources_unchanged())
                .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))
        }
        PreparedSessionSource::Remote(remote) => remote.validate_all().await,
    }
}

async fn validate_after(
    session: &PaimonWorkerSession,
    source: &PreparedSessionSource,
) -> Result<(), AdapterFailure> {
    validate_before(session, source).await
}

fn parquet_child_reader(
    session: &PaimonWorkerSession,
    source: &PreparedSessionSource,
    reference: &str,
    subject: &ParquetSubject,
    context: JobExecutionContext,
) -> Result<Arc<dyn ParquetRandomAccess>, AdapterFailure> {
    match source {
        PreparedSessionSource::Local { authority, .. } => {
            session
                .format
                .ensure_child_live(reference)
                .map_err(|_| AdapterFailure::new("sourceChanged", "child"))?;
            let path = authority
                .authorize_local_path(subject.path())
                .map_err(source_access_failure)?;
            Ok(Arc::new(LocalParquetReader {
                path,
                subject: subject.clone(),
                authority: authority.clone(),
                context,
            }))
        }
        PreparedSessionSource::Remote(remote) => {
            let path = session
                .format
                .remote_file_path(reference)
                .map_err(|_| AdapterFailure::new("sourceOutsideClosure", "child"))?;
            Ok(Arc::new(remote.reader(&path)?))
        }
    }
}

fn child_orc_input(
    child: &OrcChild,
    source: &PreparedSessionSource,
    context: JobExecutionContext,
) -> Result<ChildRangeInput, AdapterFailure> {
    match (&child.source, source) {
        (ChildSource::Local(path), PreparedSessionSource::Local { authority, .. }) => {
            Ok(ChildRangeInput::Local(LocalRangeInput::new(
                path.clone(),
                authority.clone(),
                context,
            )))
        }
        (ChildSource::Remote(path), PreparedSessionSource::Remote(remote)) => {
            Ok(ChildRangeInput::Remote(remote.reader(path)?))
        }
        _ => Err(AdapterFailure::new("sessionSourceMismatch", "child")),
    }
}

fn child_avro_input(
    child: &AvroChild,
    source: &PreparedSessionSource,
    context: JobExecutionContext,
) -> Result<ChildRangeInput, AdapterFailure> {
    match (&child.source, source) {
        (ChildSource::Local(path), PreparedSessionSource::Local { authority, .. }) => {
            Ok(ChildRangeInput::Local(LocalRangeInput::new(
                path.clone(),
                authority.clone(),
                context,
            )))
        }
        (ChildSource::Remote(path), PreparedSessionSource::Remote(remote)) => {
            Ok(ChildRangeInput::Remote(remote.reader(path)?))
        }
        _ => Err(AdapterFailure::new("sessionSourceMismatch", "child")),
    }
}

fn prepare_avro_reader(
    runtime: &tokio::runtime::Runtime,
    child: &AvroChild,
    source: &PreparedSessionSource,
    context: JobExecutionContext,
    policy: &OpenBudgetPolicy,
) -> Result<prisena_avro::CheckedAvroReader<BufReader<Box<dyn Read + Send>>>, AdapterFailure> {
    let reader: Box<dyn Read + Send> = match (&child.source, source) {
        (ChildSource::Local(path), PreparedSessionSource::Local { authority, .. }) => Box::new(
            GuardedLocalReader::open(path.clone(), authority.clone(), context)?,
        ),
        (ChildSource::Remote(path), PreparedSessionSource::Remote(remote)) => {
            let object = remote.reader(path)?;
            let length = runtime
                .block_on(object.length())
                .map_err(|_| remote.failure_or("previewFailed", "avro"))?;
            Box::new(object.blocking(runtime.handle().clone(), length))
        }
        _ => return Err(AdapterFailure::new("sessionSourceMismatch", "child")),
    };
    checked_arrow_reader_from_bufread(BufReader::new(reader), &policy.avro)
        .map_err(|_| source.failure_or("previewFailed", "avro"))
}

#[derive(Clone)]
struct LocalRangeInput {
    path: PathBuf,
    authority: AdapterSourceAuthority,
    context: JobExecutionContext,
}

impl LocalRangeInput {
    fn new(path: PathBuf, authority: AdapterSourceAuthority, context: JobExecutionContext) -> Self {
        Self {
            path,
            authority,
            context,
        }
    }

    fn open(&self) -> std::io::Result<File> {
        self.context
            .authorize_read_attempt()
            .map_err(adapter_io_error)?;
        let authorized = self
            .authority
            .authorize_local_path(&self.path)
            .map_err(source_access_failure)
            .map_err(adapter_io_error)?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&authorized)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Paimon child is not a regular file",
            ));
        }
        Ok(file)
    }

    fn length(&self) -> std::io::Result<u64> {
        let file = self.open()?;
        let length = file.metadata()?.len();
        self.context
            .admit_read_completion()
            .map_err(adapter_io_error)?;
        Ok(length)
    }

    fn read(&self, offset: u64, length: usize) -> std::io::Result<Bytes> {
        use std::os::unix::fs::FileExt;

        if length == 0 {
            return Ok(Bytes::new());
        }
        let file = self.open()?;
        let file_length = file.metadata()?.len();
        let end = offset
            .checked_add(u64::try_from(length).map_err(|_| std::io::ErrorKind::InvalidInput)?)
            .ok_or(std::io::ErrorKind::InvalidInput)?;
        if end > file_length {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let mut bytes = vec![0_u8; length];
        file.read_exact_at(&mut bytes, offset)?;
        self.authority
            .authorize_local_path(&self.path)
            .map_err(source_access_failure)
            .map_err(adapter_io_error)?;
        self.context
            .admit_read_completion()
            .map_err(adapter_io_error)?;
        Ok(bytes.into())
    }
}

#[async_trait::async_trait]
impl OrcInput for LocalRangeInput {
    async fn len(&mut self) -> std::io::Result<u64> {
        self.length()
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> std::io::Result<Bytes> {
        self.read(offset, length)
    }
}

#[async_trait::async_trait]
impl AvroInput for LocalRangeInput {
    async fn len(&mut self) -> std::io::Result<u64> {
        self.length()
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> std::io::Result<Bytes> {
        self.read(offset, length)
    }
}

enum ChildRangeInput {
    Local(LocalRangeInput),
    Remote(TableObjectReader),
}

#[async_trait::async_trait]
impl OrcInput for ChildRangeInput {
    async fn len(&mut self) -> std::io::Result<u64> {
        match self {
            Self::Local(input) => OrcInput::len(input).await,
            Self::Remote(input) => OrcInput::len(input).await,
        }
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> std::io::Result<Bytes> {
        match self {
            Self::Local(input) => OrcInput::read_exact(input, offset, length).await,
            Self::Remote(input) => OrcInput::read_exact(input, offset, length).await,
        }
    }
}

#[async_trait::async_trait]
impl AvroInput for ChildRangeInput {
    async fn len(&mut self) -> std::io::Result<u64> {
        match self {
            Self::Local(input) => AvroInput::len(input).await,
            Self::Remote(input) => AvroInput::len(input).await,
        }
    }

    async fn read_exact(&mut self, offset: u64, length: usize) -> std::io::Result<Bytes> {
        match self {
            Self::Local(input) => AvroInput::read_exact(input, offset, length).await,
            Self::Remote(input) => AvroInput::read_exact(input, offset, length).await,
        }
    }
}

struct GuardedLocalReader {
    file: File,
    path: PathBuf,
    authority: AdapterSourceAuthority,
    context: JobExecutionContext,
}

impl GuardedLocalReader {
    fn open(
        path: PathBuf,
        authority: AdapterSourceAuthority,
        context: JobExecutionContext,
    ) -> Result<Self, AdapterFailure> {
        context.authorize_read_attempt()?;
        let authorized = authority
            .authorize_local_path(&path)
            .map_err(source_access_failure)?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&authorized)
            .map_err(|_| AdapterFailure::new("sourceUnavailable", "child"))?;
        if !file
            .metadata()
            .map_err(|_| AdapterFailure::new("sourceUnavailable", "child"))?
            .is_file()
        {
            return Err(AdapterFailure::new("sourceChanged", "child"));
        }
        context.admit_read_completion()?;
        Ok(Self {
            file,
            path,
            authority,
            context,
        })
    }
}

impl Read for GuardedLocalReader {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        self.context
            .authorize_read_attempt()
            .map_err(adapter_io_error)?;
        self.authority
            .authorize_local_path(&self.path)
            .map_err(source_access_failure)
            .map_err(adapter_io_error)?;
        let read = self.file.read(output)?;
        self.context
            .admit_read_completion()
            .map_err(adapter_io_error)?;
        Ok(read)
    }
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
                .map_err(|_| "Paimon child range exceeds this platform".to_owned())?;
            if range.end > file.metadata().map_err(|error| error.to_string())?.len() {
                return Err("Paimon child range exceeds its retained file".to_owned());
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

fn adapter_io_error(failure: AdapterFailure) -> std::io::Error {
    let kind = if failure.code == "canceled" {
        std::io::ErrorKind::Interrupted
    } else if failure.code.contains("Deadline") || failure.code.contains("Timeout") {
        std::io::ErrorKind::TimedOut
    } else {
        std::io::ErrorKind::Other
    };
    std::io::Error::new(kind, format!("{}:{}", failure.code, failure.subject))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PaimonOpenRequest {
    #[serde(default)]
    open_budget: Option<OpenBudgetPolicy>,
    #[serde(default)]
    remote_read_budget: Option<RemoteReadBudgetPolicy>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewRequest {
    scope: PaimonPreviewScope,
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
#[serde(deny_unknown_fields)]
struct EmptyRequest {}

#[derive(Deserialize)]
#[serde(
    tag = "view",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum ManifestProjectionRequest {
    Occurrences {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    Artifacts {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    Entries {
        manifest_reference: String,
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    /// The manifest summary listing (`PaimonManifestPage`).
    Summaries {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    /// One manifest-scoped Current Revision account page by kind and parent.
    Page {
        kind: PaimonAccountPageKind,
        #[serde(default)]
        parent: Option<prisena_paimon::PaimonAccountPageParent>,
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    /// The aligned manifest-scoped account window holding one reference.
    Locate {
        kind: PaimonAccountPageKind,
        #[serde(default)]
        parent: Option<prisena_paimon::PaimonAccountPageParent>,
        reference: String,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    /// One bounded window of a retained value the walk kept (manifest entry
    /// bytes, snapshot or schema text). A zero limit applies the Session's
    /// frozen retained-value window.
    RetainedValue {
        retained_value_reference: String,
        #[serde(default)]
        offset: usize,
        #[serde(default)]
        limit: usize,
    },
}

/// The account page kinds `paimon.manifests.v1` may project by kind.
const MANIFEST_PAGE_KINDS: [PaimonAccountPageKind; 3] = [
    PaimonAccountPageKind::ManifestOccurrences,
    PaimonAccountPageKind::ManifestArtifacts,
    PaimonAccountPageKind::ManifestEntries,
];

/// What one account-page operation may be asked for: a page window, the
/// aligned window holding one reference, or (membership only) the standalone
/// Open address of one walked data file. Variants are tried in order; a page
/// request carries no `reference` and a member request no `kind`.
#[derive(Deserialize)]
#[serde(untagged)]
enum AccountPageProjectionRequest {
    Member(MemberRequest),
    Locate(PaimonAccountItemLocationRequest),
    Page(PaimonAccountPageRequest),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MemberRequest {
    file_reference: String,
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
struct OrcChildStructureRequest {
    file_reference: String,
    view: OrcChildStructureView,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum OrcChildStructureView {
    Overview,
    Schema {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    Stripes {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    Columns {
        stripe_ordinal: usize,
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    Streams {
        stripe_ordinal: usize,
        #[serde(default)]
        column_id: Option<u32>,
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AvroChildStructureRequest {
    file_reference: String,
    view: AvroChildStructureView,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum AvroChildStructureView {
    Header,
    Metadata {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    Schema {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    Blocks {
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChildPreviewRequest {
    file_reference: String,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_preview_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OrcChildStreamRequest {
    file_reference: String,
    stripe_ordinal: usize,
    stream_ordinal: usize,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_projection_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AvroChildBlockRequest {
    file_reference: String,
    block_ordinal: usize,
}

fn default_preview_limit() -> usize {
    50
}

fn default_projection_limit() -> usize {
    100
}

fn project_account_page(
    session: &PaimonWorkerSession,
    bytes: &[u8],
    allowed: &[PaimonAccountPageKind],
    subject: &str,
) -> Result<Vec<u8>, AdapterFailure> {
    match decode::<AccountPageProjectionRequest>(bytes, subject)? {
        AccountPageProjectionRequest::Member(request) => {
            if !allowed.contains(&PaimonAccountPageKind::DataFileIdentities) {
                return Err(AdapterFailure::new("invalidProjection", subject));
            }
            let PaimonSessionSource::Local { root } = &session.source else {
                return Err(AdapterFailure::new("unsupported", "remoteMember"));
            };
            encode_leaf(
                session
                    .format
                    .data_file_member(&request.file_reference, root),
            )
        }
        AccountPageProjectionRequest::Locate(mut request) => {
            if !allowed.contains(&request.kind) {
                return Err(AdapterFailure::new("invalidProjection", subject));
            }
            request.limit = request.limit.min(session.projection_limit);
            encode_leaf(session.format.locate_current_account_item(request))
        }
        AccountPageProjectionRequest::Page(mut request) => {
            if !allowed.contains(&request.kind) {
                return Err(AdapterFailure::new("invalidProjection", subject));
            }
            request.limit = request.limit.min(session.projection_limit);
            encode_leaf(session.format.current_account_page(request))
        }
    }
}

fn project_parquet_child(
    session: &PaimonWorkerSession,
    request: ParquetChildStructureRequest,
) -> Result<Vec<u8>, AdapterFailure> {
    let subject = session
        .format
        .parquet_subject(&request.file_reference)
        .map_err(|_| AdapterFailure::new("unknownChildReference", "parquet"))?;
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

fn project_orc_child(
    session: &PaimonWorkerSession,
    request: OrcChildStructureRequest,
) -> Result<Vec<u8>, AdapterFailure> {
    let child = session
        .orc_children
        .get(&request.file_reference)
        .ok_or_else(|| AdapterFailure::new("unknownChildReference", "orc"))?;
    match request.view {
        OrcChildStructureView::Overview => encode(&child.subject.overview()),
        OrcChildStructureView::Schema { offset, limit } => encode(
            &child
                .subject
                .schema_page(offset, limit.min(session.projection_limit)),
        ),
        OrcChildStructureView::Stripes { offset, limit } => encode(
            &child
                .subject
                .stripes_page(offset, limit.min(session.projection_limit)),
        ),
        OrcChildStructureView::Columns {
            stripe_ordinal,
            offset,
            limit,
        } => encode(&child.subject.columns_page(
            stripe_ordinal,
            offset,
            limit.min(session.projection_limit),
        )),
        OrcChildStructureView::Streams {
            stripe_ordinal,
            column_id,
            offset,
            limit,
        } => encode(&child.subject.streams_page(
            stripe_ordinal,
            column_id,
            offset,
            limit.min(session.projection_limit),
        )),
    }
}

fn project_avro_child(
    session: &PaimonWorkerSession,
    request: AvroChildStructureRequest,
) -> Result<Vec<u8>, AdapterFailure> {
    let child = session
        .avro_children
        .get(&request.file_reference)
        .ok_or_else(|| AdapterFailure::new("unknownChildReference", "avro"))?;
    match request.view {
        AvroChildStructureView::Header => encode(&child.subject.header()),
        AvroChildStructureView::Metadata { offset, limit } => encode(
            &child
                .subject
                .metadata_page(offset, limit.min(session.projection_limit)),
        ),
        AvroChildStructureView::Schema { offset, limit } => encode(
            &child
                .subject
                .schema_page(offset, limit.min(session.projection_limit)),
        ),
        AvroChildStructureView::Blocks { offset, limit } => encode(
            &child
                .subject
                .blocks_page(offset, limit.min(session.projection_limit)),
        ),
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PaimonRowsPreview {
    evidence_origin: &'static str,
    offset: usize,
    limit: usize,
    total: usize,
    total_is_exact: bool,
    columns: Vec<PaimonPreviewColumn>,
    rows: Vec<Vec<Value>>,
    total_columns: usize,
    byte_limited: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PaimonPreviewColumn {
    name: String,
    #[serde(rename = "type")]
    data_type: String,
    type_family: DataTypeFamily,
}

async fn collect_preview_window(
    read: PaimonPreviewRead,
    offset: usize,
    limit: usize,
) -> Result<PaimonRowsPreview, AdapterFailure> {
    let columns = read
        .schema
        .fields()
        .iter()
        .map(|field| PaimonPreviewColumn {
            name: field.name().clone(),
            data_type: field.data_type().to_string(),
            type_family: DataTypeFamily::of_arrow(field.data_type()),
        })
        .collect();
    let mut result = PaimonRowsPreview {
        evidence_origin: "native",
        offset,
        limit,
        total: 0,
        total_is_exact: true,
        columns,
        rows: Vec::new(),
        total_columns: read.total_columns,
        byte_limited: false,
    };
    let mut stream = read.stream;
    let mut seen = 0_usize;
    let mut bytes = 0_usize;
    'batches: while let Some(batch) = stream.next().await {
        let batch = batch.map_err(|_| AdapterFailure::new("previewFailed", "paimon"))?;
        for index in 0..batch.num_rows() {
            seen = seen.saturating_add(1);
            if seen <= offset {
                continue;
            }
            if result.rows.len() == limit {
                result.total_is_exact = false;
                break 'batches;
            }
            let row = batch
                .columns()
                .iter()
                .map(|column| {
                    if column.is_null(index) {
                        return Ok(Value::Null);
                    }
                    array_value_to_string(column.as_ref(), index)
                        .map(|value| {
                            Value::String(if value.chars().count() > 4096 {
                                truncate_chars(value, 4095)
                            } else {
                                value
                            })
                        })
                        .map_err(|_| AdapterFailure::new("previewFailed", "paimon"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            bytes = bytes
                .checked_add(
                    serde_json::to_vec(&row)
                        .map_err(|_| AdapterFailure::new("privateResult", "serialization"))?
                        .len(),
                )
                .ok_or_else(|| AdapterFailure::new("previewByteLimit", "paimon"))?;
            if bytes > MAX_PREVIEW_BYTES - 64 * 1024 {
                result.byte_limited = true;
                result.total_is_exact = false;
                break 'batches;
            }
            result.rows.push(row);
        }
    }
    drop(stream);
    result.total = seen;
    result.offset = offset.min(seen);
    if serde_json::to_vec(&result)
        .map_err(|_| AdapterFailure::new("privateResult", "serialization"))?
        .len()
        > MAX_PREVIEW_BYTES
    {
        return Err(AdapterFailure::new("previewByteLimit", "paimon"));
    }
    Ok(result)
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
    rows: Vec<Vec<Value>>,
    warnings: Vec<String>,
}

async fn preview_orc_rows<I: OrcInput + 'static>(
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
                            Ok(Value::Null)
                        } else {
                            array_value_to_string(column.as_ref(), row_index)
                                .map(|value| Value::String(truncate_chars(value, 512)))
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
    rows: Vec<Vec<Value>>,
    warnings: Vec<String>,
}

fn preview_avro_rows<I>(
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
                            Ok(Value::Null)
                        } else {
                            array_value_to_string(column.as_ref(), row_index)
                                .map(|value| Value::String(truncate_chars(value, 512)))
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

#[derive(Default)]
struct PhysicalFamilyAdmission {
    orc_normalized_records: u64,
    orc_user_metadata_entries: u64,
    orc_string_bytes: u64,
    avro_blocks: u64,
    avro_schema_nodes: u64,
    avro_metadata_entries: u64,
    avro_string_bytes: u64,
}

impl PhysicalFamilyAdmission {
    fn admit_orc(
        &mut self,
        subject: &OrcSubject,
        policy: &OpenBudgetPolicy,
    ) -> Result<(), AdapterFailure> {
        let policy = &policy.paimon.physical_structure;
        let overview = subject.overview();
        let records = u64::try_from(overview.normalized_records)
            .map_err(|_| AdapterFailure::new("physicalStructureOverflow", "orc"))?;
        let metadata = u64::try_from(overview.user_metadata_entries)
            .map_err(|_| AdapterFailure::new("physicalStructureOverflow", "orc"))?;
        if records > policy.orc.normalized_records_per_subject
            || u64::try_from(overview.type_count).unwrap_or(u64::MAX)
                > policy.orc.logical_type_nodes_per_subject
            || metadata > policy.orc.user_metadata_entries_per_subject
            || overview.owned_string_bytes > policy.orc.string_bytes_per_subject
        {
            return Err(AdapterFailure::new("physicalStructureLimit", "orc"));
        }
        self.orc_normalized_records = self
            .orc_normalized_records
            .checked_add(records)
            .ok_or_else(|| AdapterFailure::new("physicalStructureOverflow", "orc"))?;
        self.orc_user_metadata_entries = self
            .orc_user_metadata_entries
            .checked_add(metadata)
            .ok_or_else(|| AdapterFailure::new("physicalStructureOverflow", "orc"))?;
        self.orc_string_bytes = self
            .orc_string_bytes
            .checked_add(overview.owned_string_bytes)
            .ok_or_else(|| AdapterFailure::new("physicalStructureOverflow", "orc"))?;
        if self.orc_normalized_records > policy.orc.normalized_records
            || self.orc_user_metadata_entries > policy.orc.user_metadata_entries_per_family
            || self.orc_string_bytes > policy.orc.string_bytes_per_family
        {
            return Err(AdapterFailure::new("physicalStructureLimit", "orc"));
        }
        Ok(())
    }

    fn admit_avro(
        &mut self,
        subject: &AvroSubject,
        policy: &OpenBudgetPolicy,
    ) -> Result<(), AdapterFailure> {
        let policy = &policy.paimon.physical_structure;
        let overview = subject.overview();
        let blocks = u64::try_from(overview.block_count)
            .map_err(|_| AdapterFailure::new("physicalStructureOverflow", "avro"))?;
        let schema = u64::try_from(overview.schema_node_count)
            .map_err(|_| AdapterFailure::new("physicalStructureOverflow", "avro"))?;
        let metadata = u64::try_from(overview.metadata_entry_count)
            .map_err(|_| AdapterFailure::new("physicalStructureOverflow", "avro"))?;
        if blocks > policy.avro.blocks_per_subject
            || schema > policy.avro.schema_nodes_per_subject
            || metadata > policy.avro.metadata_entries_per_subject
            || overview.owned_string_bytes > policy.avro.string_bytes_per_subject
        {
            return Err(AdapterFailure::new("physicalStructureLimit", "avro"));
        }
        self.avro_blocks = self
            .avro_blocks
            .checked_add(blocks)
            .ok_or_else(|| AdapterFailure::new("physicalStructureOverflow", "avro"))?;
        self.avro_schema_nodes = self
            .avro_schema_nodes
            .checked_add(schema)
            .ok_or_else(|| AdapterFailure::new("physicalStructureOverflow", "avro"))?;
        self.avro_metadata_entries = self
            .avro_metadata_entries
            .checked_add(metadata)
            .ok_or_else(|| AdapterFailure::new("physicalStructureOverflow", "avro"))?;
        self.avro_string_bytes = self
            .avro_string_bytes
            .checked_add(overview.owned_string_bytes)
            .ok_or_else(|| AdapterFailure::new("physicalStructureOverflow", "avro"))?;
        if self.avro_blocks > policy.avro.blocks
            || self.avro_schema_nodes > policy.avro.schema_nodes_per_family
            || self.avro_metadata_entries > policy.avro.metadata_entries_per_family
            || self.avro_string_bytes > policy.avro.string_bytes_per_family
        {
            return Err(AdapterFailure::new("physicalStructureLimit", "avro"));
        }
        Ok(())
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
        .map_err(|_| AdapterFailure::new("invalidOpenBudget", "paimon"))?;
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
        .map_err(|_| AdapterFailure::new("invalidOpenBudget", "paimon"))?;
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
    CaptureRuntime::new_with_paimon(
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
        PaimonCaptureLimits::from_open_policy(policy),
    )
    .map_err(capture_failure)
}

fn live_capture_runtime(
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

fn current_revision_resources(resources: PaimonResourceVector) -> PaimonResourceVector {
    PaimonResourceVector {
        current_revision_retained_bytes: resources.current_revision_retained_bytes,
        data_file_identity_references: resources.data_file_identity_references,
        partition_identities: resources.partition_identities,
        bucket_coordinates: resources.bucket_coordinates,
        index_entry_occurrences: resources.index_entry_occurrences,
        deletion_vector_declarations: resources.deletion_vector_declarations,
        artifact_references: resources.artifact_references,
        ..PaimonResourceVector::default()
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
        "measurement": "paimonCurrentRevisionAndNativeChildrenV1",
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

fn encode_leaf<T: Serialize>(value: Result<T, String>) -> Result<Vec<u8>, AdapterFailure> {
    encode(&value.map_err(|_| AdapterFailure::new("invalidProjection", "paimon"))?)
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

#[cfg(feature = "generate-paimon")]
struct PaimonGenerationExecutor {
    spec: GenerationSpec,
}

#[cfg(feature = "generate-paimon")]
impl prisena_format_worker_runtime::GenerationExecutor for PaimonGenerationExecutor {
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
            generate_paimon(&self.spec, staging_root, &observer).map_err(generation_failure)?;
        if written.len() != plan.outputs.len() {
            return Err(AdapterFailure::new(
                "generationOutputMismatch",
                "generation",
            ));
        }
        let runtime = current_thread_runtime("generation-readback")?;
        let open_policy = OpenBudgetPolicy::default();
        let settings = DataFusionSettings {
            memory_limit_mib: None,
            disk_spill: true,
            target_partitions: 1,
            batch_size: 8_192,
            parquet_pushdown_filters: false,
            enforce_batch_size_in_joins: false,
        };
        let mut outputs = Vec::with_capacity(written.len());
        let mut readbacks = Vec::with_capacity(written.len());
        for (ordinal, target) in written.into_iter().enumerate() {
            context.check_cancelled()?;
            let output_key = format!("{}-paimon", target.table.as_str());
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
            let readback_path = staging_root.join(&target.open_relative_path);
            let metadata = std::fs::symlink_metadata(&readback_path)
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            if !metadata.is_dir()
                || metadata.file_type().is_symlink()
                || directory_tree_bytes(&readback_path)? != target.byte_count
            {
                return Err(AdapterFailure::new(
                    "generatedReadbackMismatch",
                    "generation",
                ));
            }
            let session = runtime
                .block_on(prisena_paimon::open_paimon_table_with_policy(
                    readback_path,
                    u64::try_from(ordinal).unwrap_or(u64::MAX).saturating_add(1),
                    &open_policy,
                ))
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            session
                .ensure_snapshot_present()
                .and_then(|()| session.ensure_live_sources_unchanged())
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            let revision = session.overview().source_revision.clone();
            let provider = paimon_datafusion::PaimonTableProvider::try_new(
                session
                    .queryable()
                    .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?
                    .clone(),
            )
            .map(|provider| Arc::new(provider) as Arc<dyn TableProvider>)
            .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            let query = runtime
                .block_on(execute_query_async(
                    provider,
                    "SELECT COUNT(*) AS row_count FROM data",
                    &format!("generation-readback-{ordinal}"),
                    settings,
                    ExecutionRetentionLimits {
                        rows: 4,
                        batch_summaries: 8,
                        cell_characters: 128,
                    },
                ))
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            let observed_rows = query
                .execution
                .rows
                .first()
                .and_then(|row| row.first())
                .and_then(json_u64)
                .ok_or_else(|| AdapterFailure::new("generatedReadbackMismatch", "generation"))?;
            if observed_rows != target.row_count || query.execution.total_rows != 1 {
                return Err(AdapterFailure::new(
                    "generatedReadbackMismatch",
                    "generation",
                ));
            }
            readbacks.push(serde_json::json!({
                "outputKey": output_key,
                "targetRevision": revision,
                "query": "SELECT COUNT(*) AS row_count FROM data",
                "observedRows": observed_rows,
                "complete": true,
            }));
            outputs.push(GenerationWrittenOutput {
                output_key,
                table: target.table.as_str().into(),
                format: target.format.as_str().into(),
                target_kind: InspectionTargetKindV1::PaimonTable,
                row_count: target.row_count,
                byte_count: target.byte_count,
                relative_output_path: declared.relative_output_path.clone(),
                relative_open_path: declared.relative_open_path.clone(),
            });
        }
        Ok(GenerationExecution {
            private_result: encode(&serde_json::json!({
                "schemaVersion": "prisena-paimon-generation-result-v1",
                "complete": true,
                "outputCount": outputs.len(),
                "formatOptions": self.spec.format_options.paimon,
                "readback": readbacks,
            }))?,
            outputs,
        })
    }
}

#[cfg(feature = "generate-paimon")]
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

#[cfg(feature = "generate-paimon")]
fn json_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number.as_u64(),
        Value::String(value) => value.parse().ok(),
        _ => None,
    }
}

#[cfg(feature = "generate-paimon")]
struct WorkerGenerationObserver<'a> {
    context: &'a JobExecutionContext,
    total_outputs: u32,
}

#[cfg(feature = "generate-paimon")]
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

#[cfg(feature = "generate-paimon")]
fn generation_failure(error: GenerationError) -> AdapterFailure {
    if error.code == "canceled" {
        AdapterFailure::canceled()
    } else {
        AdapterFailure::new(&error.code, "generation")
    }
}

fn paimon_contribution() -> AdapterContribution {
    let frontend_digest = managed_frontend_contracts_v1()
        .into_iter()
        .find(|contract| {
            contract.format_id == "paimon"
                && contract
                    .semantic_inputs
                    .iter()
                    .any(|input| input.revision == PAIMON_FRONTEND_CONTRACT_REVISION_V1)
        })
        .expect("the managed catalog contains the Paimon frontend contract")
        .digest_sha256;
    let frontend = PrivateProfileDeclaration {
        profile_id: "frontend.paimon.v1".into(),
        kind: PrivateProfileKind::Frontend,
        sha256: frontend_digest,
    };
    let editor = profile("editor.datafusion.paimon.v1", PrivateProfileKind::Editor);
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
            "paimon.recognize.v1",
            "paimon.recognize",
            OperationClassV1::Control,
            &[],
            vec![],
        ),
        operation(
            "paimon.open.v1",
            "paimon.open",
            OperationClassV1::Open,
            &["paimon.recognize.v1"],
            source_authorities(),
        ),
        operation(
            "paimon.snapshot.v1",
            "paimon.snapshot",
            OperationClassV1::RetainedProjection,
            &["paimon.open.v1"],
            vec![],
        ),
        operation(
            "paimon.schema.v1",
            "paimon.schema",
            OperationClassV1::RetainedProjection,
            &["paimon.open.v1"],
            vec![],
        ),
        operation(
            "paimon.manifests.v1",
            "paimon.manifests",
            OperationClassV1::RetainedProjection,
            &["paimon.open.v1"],
            vec![],
        ),
        operation(
            "paimon.membership.v1",
            "paimon.membership",
            OperationClassV1::RetainedProjection,
            &["paimon.open.v1"],
            vec![],
        ),
        operation(
            "paimon.layout.v1",
            "paimon.layout",
            OperationClassV1::RetainedProjection,
            &["paimon.open.v1"],
            vec![],
        ),
        operation(
            "paimon.changelog.v1",
            "paimon.changelog",
            OperationClassV1::RetainedProjection,
            &["paimon.open.v1"],
            vec![],
        ),
        operation(
            "paimon.indexes.v1",
            "paimon.indexes",
            OperationClassV1::RetainedProjection,
            &["paimon.open.v1"],
            vec![],
        ),
        operation(
            "paimon.quick-look.v1",
            "paimon.quick-look",
            OperationClassV1::RetainedProjection,
            &["paimon.open.v1"],
            vec![],
        ),
        operation(
            "paimon.logical-preview.v1",
            "paimon.logical-preview",
            OperationClassV1::LiveRead,
            &["paimon.open.v1"],
            source_authorities(),
        ),
        #[cfg(feature = "query")]
        operation(
            "paimon.query.v1",
            "paimon.query",
            OperationClassV1::EngineExecution,
            &[],
            source_authorities(),
        ),
        #[cfg(feature = "generate-paimon")]
        operation(
            "paimon.generate.v1",
            "paimon.generate",
            OperationClassV1::Generation,
            &[],
            vec![OperationAuthorityKindV1::OutputTransaction],
        ),
        operation(
            "paimon.child.parquet.structure.v1",
            "paimon.child.parquet.structure",
            OperationClassV1::RetainedProjection,
            &["paimon.membership.v1"],
            vec![],
        ),
        operation(
            "paimon.child.parquet.preview.v1",
            "paimon.child.parquet.preview",
            OperationClassV1::LiveRead,
            &["paimon.child.parquet.structure.v1"],
            source_authorities(),
        ),
        operation(
            "paimon.child.parquet.page-introspect.v1",
            "paimon.child.parquet.page-introspect",
            OperationClassV1::LiveRead,
            &["paimon.child.parquet.structure.v1"],
            source_authorities(),
        ),
        operation(
            "paimon.child.orc.structure.v1",
            "paimon.child.orc.structure",
            OperationClassV1::RetainedProjection,
            &["paimon.membership.v1"],
            vec![],
        ),
        operation(
            "paimon.child.orc.preview.v1",
            "paimon.child.orc.preview",
            OperationClassV1::LiveRead,
            &["paimon.child.orc.structure.v1"],
            source_authorities(),
        ),
        operation(
            "paimon.child.orc.stream-introspect.v1",
            "paimon.child.orc.stream-introspect",
            OperationClassV1::LiveRead,
            &["paimon.child.orc.structure.v1"],
            source_authorities(),
        ),
        operation(
            "paimon.child.avro.structure.v1",
            "paimon.child.avro.structure",
            OperationClassV1::RetainedProjection,
            &["paimon.membership.v1"],
            vec![],
        ),
        operation(
            "paimon.child.avro.preview.v1",
            "paimon.child.avro.preview",
            OperationClassV1::LiveRead,
            &["paimon.child.avro.structure.v1"],
            source_authorities(),
        ),
        operation(
            "paimon.child.avro.block-detail.v1",
            "paimon.child.avro.block-detail",
            OperationClassV1::LiveRead,
            &["paimon.child.avro.structure.v1"],
            source_authorities(),
        ),
    ];
    let functions = [
        ("paimon.recognize", &[][..]),
        ("paimon.open", &["paimon.recognize"][..]),
        ("paimon.snapshot", &["paimon.open"][..]),
        ("paimon.schema", &["paimon.open"][..]),
        ("paimon.manifests", &["paimon.open"][..]),
        ("paimon.membership", &["paimon.open"][..]),
        ("paimon.layout", &["paimon.open"][..]),
        ("paimon.changelog", &["paimon.open"][..]),
        ("paimon.indexes", &["paimon.open"][..]),
        ("paimon.quick-look", &["paimon.open"][..]),
        ("paimon.logical-preview", &["paimon.open"][..]),
        #[cfg(feature = "query")]
        ("paimon.query", &[][..]),
        #[cfg(feature = "generate-paimon")]
        ("paimon.generate", &[][..]),
        ("paimon.child.parquet.structure", &["paimon.membership"][..]),
        (
            "paimon.child.parquet.preview",
            &["paimon.child.parquet.structure"][..],
        ),
        (
            "paimon.child.parquet.page-introspect",
            &["paimon.child.parquet.structure"][..],
        ),
        ("paimon.child.orc.structure", &["paimon.membership"][..]),
        (
            "paimon.child.orc.preview",
            &["paimon.child.orc.structure"][..],
        ),
        (
            "paimon.child.orc.stream-introspect",
            &["paimon.child.orc.structure"][..],
        ),
        ("paimon.child.avro.structure", &["paimon.membership"][..]),
        (
            "paimon.child.avro.preview",
            &["paimon.child.avro.structure"][..],
        ),
        (
            "paimon.child.avro.block-detail",
            &["paimon.child.avro.structure"][..],
        ),
    ]
    .into_iter()
    .map(|(function_id, requires)| function(function_id, requires, &frontend.profile_id))
    .collect();
    AdapterContribution {
        adapter_id: "adapter.paimon.production.v1".into(),
        format_id: "paimon".into(),
        inspection_target_kinds: vec![InspectionTargetKind::PaimonTable],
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
                "settings.datafusion.paimon.v1",
                PrivateProfileKind::SettingsSchema,
            );
            let evidence = [
                (
                    "evidence.datafusion.raw.paimon.v1",
                    QueryEvidenceKindV1::Raw,
                ),
                (
                    "evidence.datafusion.map.paimon.v1",
                    QueryEvidenceKindV1::Map,
                ),
                (
                    "evidence.datafusion.profile.paimon.v1",
                    QueryEvidenceKindV1::Profile,
                ),
                (
                    "evidence.datafusion.metrics.paimon.v1",
                    QueryEvidenceKindV1::Metrics,
                ),
                (
                    "evidence.datafusion.plan-only.paimon.v1",
                    QueryEvidenceKindV1::PlanOnly,
                ),
            ]
            .map(|(id, kind)| (profile(id, PrivateProfileKind::Evidence), kind));
            profiles.push(settings.clone());
            profiles.extend(evidence.iter().map(|(profile, _)| profile.clone()));
            let editor = profiles
                .iter()
                .find(|profile| Some(&profile.profile_id) == editor_profile_id.as_ref())
                .expect("the Paimon Query editor profile is declared");
            let query = QueryImplementationDeclarationV1 {
                accepted_target_kinds: vec![InspectionTargetKindV1::PaimonTable],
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
                .then_some(InspectionTargetKindV1::PaimonTable),
            query,
        },
        requires: requires.iter().map(|value| (*value).into()).collect(),
        accepted_target_kinds: vec![InspectionTargetKind::PaimonTable],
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
