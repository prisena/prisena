use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Read};
use std::ops::Range;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use bytes::Bytes;
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::util::display::array_value_to_string;
use futures_util::StreamExt;
use prisena_avro::{
    AvroInput, AvroSubject, checked_arrow_reader_from_bufread, introspect_avro_block,
    stage_avro_open,
};
use prisena_capture::{
    CaptureLimits, CaptureRuntime, IcebergCaptureLimits, ResourceDelta, RetainedAudit,
};
use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_plugin_contract::{
    ICEBERG_FRONTEND_CONTRACT_REVISION_V1, InspectionTargetKindV1, OperationAuthorityKindV1,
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
#[cfg(feature = "generate-iceberg")]
use prisena_format_worker_runtime::{
    GenerationExecution, GenerationOutputIdentity, GenerationPlan, GenerationWrittenOutput,
    execute_generation_job,
};
#[cfg(feature = "generate-iceberg")]
use prisena_generator::{
    GenerationError, GenerationObserver, GenerationSpec, WriterProgress, generate_iceberg,
};
use prisena_iceberg::{
    IcebergCurrentLocalOpen, IcebergMemberFormat, IcebergNumericResourceVector, IcebergOpenError,
    IcebergOpenLimits, IcebergOverview, IcebergPageKind, IcebergPageRequest, IcebergRemoteObject,
    IcebergRemoteStageOpen, IcebergRetainedValueRequest, IcebergTable,
};
use prisena_model::quick_look::QuickLookRequest;
use prisena_model::{
    DataTypeFamily, IcebergResourceVector, OpenBudgetPolicy, RemoteReadBudgetPolicy, page_bounds,
    truncate_chars,
};
use prisena_orc::{
    OrcInput, OrcOpenPolicy, OrcStreamDetailRequest, OrcSubject, checked_arrow_reader,
    introspect_orc_stream, stage_orc_open,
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
use crate::iceberg_source::{IcebergSource, ReadPurpose, TableObjectReader};
use crate::query_engine::{DataFusionSettings, execute_query_async};
use crate::session_admission::SessionAdmission;

const MIB: u64 = 1024 * 1024;
const MAX_PRIVATE_PAGE_LIMIT: usize = 500;

pub(crate) struct IcebergAdapter {
    sessions: Mutex<BTreeMap<String, IcebergWorkerSession>>,
    admission: Arc<SessionAdmission>,
}

impl IcebergAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
        }
    }
}

#[derive(Clone)]
struct IcebergWorkerSession {
    window_id: String,
    source_reference: String,
    format: Arc<IcebergTable>,
    source: IcebergSessionSource,
    identity: IcebergSourceIdentity,
    parquet_children: BTreeMap<String, ParquetChild>,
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
enum IcebergSessionSource {
    Local {
        root: PathBuf,
        metadata: PathBuf,
        metadata_witness: FileWitness,
    },
    Remote {
        _metadata_relative_path: String,
    },
}

#[derive(Clone)]
enum ChildSource {
    Local { path: PathBuf, witness: FileWitness },
    Remote(IcebergRemoteObject),
}

/// The Target identity the frontend Overview carries beside the arena's own
/// reading: the metadata file that was opened, named as the source of the
/// Session. Delta and Hudi publish the same five fields.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct IcebergSourceIdentity {
    source_name: String,
    source_path: String,
    source_revision: String,
    file_size: u64,
    modified_at: String,
}

impl IcebergSourceIdentity {
    fn new(
        overview: &IcebergOverview,
        source_name: String,
        file_size: u64,
        modified_at: String,
    ) -> Self {
        Self {
            source_name,
            source_path: overview.metadata_location.clone(),
            source_revision: format!(
                "iceberg·{}·snapshot·{}",
                overview
                    .bound_snapshot
                    .metadata_sha256
                    .chars()
                    .take(12)
                    .collect::<String>(),
                overview.bound_snapshot.snapshot_id
            ),
            file_size,
            modified_at,
        }
    }
}

fn rfc3339_from_nanos(modified_nanos: u128) -> String {
    let seconds = i64::try_from(modified_nanos / 1_000_000_000).unwrap_or(0);
    let nanos = u32::try_from(modified_nanos % 1_000_000_000).unwrap_or(0);
    chrono::DateTime::<chrono::Utc>::from_timestamp(seconds, nanos)
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// The arena Overview with the Session's Target identity merged in.
fn overview_with_identity(
    format: &IcebergTable,
    identity: &IcebergSourceIdentity,
) -> Result<Value, AdapterFailure> {
    let mut overview = serde_json::to_value(format.overview())
        .map_err(|_| AdapterFailure::new("privateResult", "overview"))?;
    let identity = serde_json::to_value(identity)
        .map_err(|_| AdapterFailure::new("privateResult", "identity"))?;
    if let (Some(target), Some(fields)) = (overview.as_object_mut(), identity.as_object()) {
        for (key, value) in fields {
            target.insert(key.clone(), value.clone());
        }
    }
    Ok(overview)
}

#[derive(Clone)]
struct ParquetChild {
    subject: ParquetSubject,
    source: ChildSource,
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

impl DefaultFormatAdapter for IcebergAdapter {
    fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
        iceberg_contribution()
    }

    fn execute(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        match job.operation_key.as_str() {
            "iceberg.open.v1" => {
                let request = decode::<IcebergOpenRequest>(&job.private_request, "open")?;
                self.open(&mut job, request, context)
            }
            "iceberg.query.v1" => {
                let request = decode::<QueryRequest>(&job.private_request, "query")?;
                self.query(&mut job, request, context)
            }
            #[cfg(feature = "generate-iceberg")]
            "iceberg.generate.v1" => {
                let spec = decode::<GenerationSpec>(&job.private_request, "generation")?;
                self.generate(job, spec, context)
            }
            "iceberg.child.parquet.preview.v1" => {
                let request = decode::<ParquetChildPreviewRequest>(
                    &job.private_request,
                    "childParquetPreview",
                )?;
                self.parquet_child_preview(&mut job, request, context)
            }
            "iceberg.child.parquet.page-introspect.v1" => {
                let request =
                    decode::<ParquetChildPageRequest>(&job.private_request, "childParquetPage")?;
                self.parquet_child_page(&mut job, request, context)
            }
            "iceberg.child.orc.preview.v1" => {
                let request =
                    decode::<ChildPreviewRequest>(&job.private_request, "childOrcPreview")?;
                self.orc_child_preview(&mut job, request, context)
            }
            "iceberg.child.orc.stream-introspect.v1" => {
                let request =
                    decode::<OrcChildStreamRequest>(&job.private_request, "childOrcStream")?;
                self.orc_child_stream(&mut job, request, context)
            }
            "iceberg.child.avro.preview.v1" => {
                let request =
                    decode::<ChildPreviewRequest>(&job.private_request, "childAvroPreview")?;
                self.avro_child_preview(&mut job, request, context)
            }
            "iceberg.child.avro.block-detail.v1" => {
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
            "iceberg.snapshot.v1" => {
                let request =
                    decode::<SnapshotProjectionRequest>(&request.private_request, "snapshot")?;
                match request.view {
                    SnapshotView::Root => encode(&serde_json::json!({
                        "overview": overview_with_identity(&session.format, &session.identity)?,
                        "currentRevision": session.format.revision_root(),
                        "appliedOpenBudget": session.applied_policy,
                        "retainedAccount": retained_account(session.retained_bytes),
                    }))?,
                    SnapshotView::SnapshotSummary => {
                        encode_leaf(session.format.page(IcebergPageRequest {
                            kind: IcebergPageKind::SnapshotSummary,
                            parent_ref: None,
                            offset: request.offset,
                            limit: request.limit.min(session.projection_limit),
                        }))?
                    }
                }
            }
            "iceberg.schema.v1" => project_iceberg_page(
                &session,
                &request.private_request,
                IcebergPageKind::SchemaFields,
                false,
                "schema",
            )?,
            "iceberg.partition-specs.v1" => project_iceberg_page(
                &session,
                &request.private_request,
                IcebergPageKind::PartitionSpecs,
                false,
                "partitionSpecs",
            )?,
            "iceberg.sort-orders.v1" => project_iceberg_page(
                &session,
                &request.private_request,
                IcebergPageKind::SortOrders,
                false,
                "sortOrders",
            )?,
            "iceberg.manifests.v1" => {
                let request =
                    decode::<ManifestProjectionRequest>(&request.private_request, "manifests")?;
                match request {
                    ManifestProjectionRequest::Occurrences { offset, limit } => {
                        encode_leaf(session.format.page(IcebergPageRequest {
                            kind: IcebergPageKind::ManifestOccurrences,
                            parent_ref: None,
                            offset,
                            limit: limit.min(session.projection_limit),
                        }))?
                    }
                    ManifestProjectionRequest::Artifacts { offset, limit } => {
                        encode_leaf(session.format.page(IcebergPageRequest {
                            kind: IcebergPageKind::ManifestArtifacts,
                            parent_ref: None,
                            offset,
                            limit: limit.min(session.projection_limit),
                        }))?
                    }
                    ManifestProjectionRequest::Entries {
                        manifest_reference,
                        offset,
                        limit,
                    } => encode_leaf(session.format.page(IcebergPageRequest {
                        kind: IcebergPageKind::ManifestEntries,
                        parent_ref: Some(manifest_reference),
                        offset,
                        limit: limit.min(session.projection_limit),
                    }))?,
                }
            }
            "iceberg.files.v1" => project_iceberg_page(
                &session,
                &request.private_request,
                IcebergPageKind::FileIdentities,
                false,
                "files",
            )?,
            "iceberg.retained-values.v1" => {
                let request = decode::<RetainedValueProjectionRequest>(
                    &request.private_request,
                    "retainedValues",
                )?;
                match request {
                    RetainedValueProjectionRequest::Page { offset, limit } => {
                        encode_leaf(session.format.page(IcebergPageRequest {
                            kind: IcebergPageKind::RetainedValues,
                            parent_ref: None,
                            offset,
                            limit: limit.min(session.projection_limit),
                        }))?
                    }
                    RetainedValueProjectionRequest::Value {
                        value_reference,
                        offset,
                        length,
                    } => encode_leaf(session.format.retained_value(IcebergRetainedValueRequest {
                        value_ref: value_reference,
                        offset,
                        length,
                    }))?,
                }
            }
            "iceberg.quick-look.v1" => {
                let request = decode::<QuickLookRequest>(&request.private_request, "quickLook")?;
                encode_leaf(prisena_iceberg::quick_look::quick_look_account(
                    session.format.as_ref(),
                    &request,
                ))?
            }
            "iceberg.child.parquet.structure.v1" => {
                let request = decode::<ParquetChildStructureRequest>(
                    &request.private_request,
                    "childParquetStructure",
                )?;
                project_parquet_child(&session, request)?
            }
            "iceberg.child.orc.structure.v1" => {
                let request = decode::<OrcChildStructureRequest>(
                    &request.private_request,
                    "childOrcStructure",
                )?;
                project_orc_child(&session, request)?
            }
            "iceberg.child.avro.structure.v1" => {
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

impl IcebergAdapter {
    fn open(
        &self,
        job: &mut AdapterJob,
        request: IcebergOpenRequest,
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
            let metadata_relative_path = request
                .metadata_relative_path
                .as_deref()
                .ok_or_else(|| AdapterFailure::new("metadataSelectionRequired", "source"))?;
            let credential = job
                .credential
                .take()
                .ok_or_else(|| AdapterFailure::new("credentialUnavailable", "credential"))?;
            let remote = IcebergSource::bind(
                authority.clone(),
                credential,
                ReadPurpose::Open,
                &remote_read_budget,
                context.clone(),
                Some(Duration::from_secs(job.read_policy.open_deadline_seconds)),
            )?;
            runtime.block_on(open_remote(
                &remote,
                metadata_relative_path,
                &session_id,
                &open_policy,
                &capture,
                &context,
            ))?
        } else {
            if request.metadata_relative_path.is_some() {
                return Err(AdapterFailure::new("invalidOpenRequest", "metadata"));
            }
            let root = authority
                .local_table_root()
                .map_err(source_access_failure)?;
            let metadata = authority
                .explicit_metadata_path()
                .map(Path::to_path_buf)
                .ok_or_else(|| AdapterFailure::new("metadataSelectionRequired", "source"))?;
            runtime.block_on(open_local(
                &authority,
                root,
                metadata,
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
            .map_err(|_| AdapterFailure::new("retainedAccountMismatch", "iceberg"))?;
        if !format_audit.agrees {
            return Err(AdapterFailure::new("retainedAccountMismatch", "iceberg"));
        }
        capture
            .charge_metadata_source_read(
                format_audit
                    .measured
                    .metadata_bytes
                    .checked_add(format_audit.measured.manifest_list_bytes)
                    .and_then(|value| value.checked_add(format_audit.measured.manifest_bytes))
                    .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "iceberg"))?,
            )
            .map_err(capture_failure)?;
        let child_retained = opened
            .parquet_children
            .values()
            .map(|child| child.subject.retained_bytes())
            .chain(
                opened
                    .orc_children
                    .values()
                    .map(|child| child.subject.retained_bytes()),
            )
            .chain(
                opened
                    .avro_children
                    .values()
                    .map(|child| child.subject.retained_bytes()),
            )
            .try_fold(0_u64, |total, value| total.checked_add(value))
            .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "children"))?;
        let child_count = u64::try_from(
            opened.parquet_children.len() + opened.orc_children.len() + opened.avro_children.len(),
        )
        .map_err(|_| AdapterFailure::new("retainedAccountOverflow", "children"))?;
        let closure_audit = opened
            .format
            .remeasure_remote_closure_audit()
            .map_err(|_| AdapterFailure::new("retainedAccountMismatch", "closure"))?;
        if closure_audit.is_some_and(|audit| !audit.agrees) {
            return Err(AdapterFailure::new("retainedAccountMismatch", "closure"));
        }
        let closure = closure_audit.map(|audit| audit.measured);
        let closure_retained = closure.map_or(0, |audit| audit.retained_identity_bytes);
        let closure_members = closure.map_or(0, |audit| {
            audit
                .positive_object_revisions
                .saturating_add(audit.negative_absence_observations)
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
        let mut resources = iceberg_resource_vector(format_audit.measured);
        if let Some(closure) = closure_audit {
            resources.remote_closure_retained_bytes = closure.measured.retained_identity_bytes;
            resources.positive_object_revisions = closure.measured.positive_object_revisions;
            resources.negative_observations = closure.measured.negative_absence_observations;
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
                                AdapterFailure::new("retainedAccountOverflow", "iceberg")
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
                    .iceberg(resources),
            )
            .map_err(capture_failure)?
            .commit()
            .map_err(capture_failure)?;
        let retained_account = capture
            .seal_with_iceberg(retained, resources)
            .map_err(capture_failure)?;

        let applied_policy = AppliedOpenBudget::new(
            &job.policy_revision,
            job.read_policy,
            open_policy.clone(),
            remote_read_budget.clone(),
        );
        let private_result = encode(&serde_json::json!({
            "schemaVersion": "prisena-iceberg-open-result-v1",
            "overview": overview_with_identity(&opened.format, &opened.identity)?,
            "currentRevision": opened.format.revision_root(),
            "childStructure": {
                "parquet": opened.parquet_children.len(),
                "orc": opened.orc_children.len(),
                "avro": opened.avro_children.len(),
                "complete": true,
            },
            "appliedOpenBudget": applied_policy,
            "retainedAccount": retained_account,
        }))?;
        let overview = opened.format.overview();
        let query_revision = query_revision(&format!(
            "iceberg-{}-{}",
            overview.bound_snapshot.metadata_sha256, overview.bound_snapshot.snapshot_id,
        ));
        let session = IcebergWorkerSession {
            window_id,
            source_reference: authority.source_reference().to_owned(),
            format: opened.format,
            source: opened.source,
            identity: opened.identity,
            parquet_children: opened.parquet_children,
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

    fn query(
        &self,
        job: &mut AdapterJob,
        request: QueryRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        context.check_cancelled()?;
        let session = self.session_for_job(job)?;
        let source = prepare_session_source(job, &session, context.clone(), ReadPurpose::Query)?;
        let contribution = iceberg_contribution();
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
        let (output, inventory, audit) = runtime.block_on(async {
            validate_before(&session, &source).await?;
            let provider = match &source {
                PreparedSessionSource::Local { .. } => session
                    .format
                    .query_provider()
                    .await
                    .map_err(|_| AdapterFailure::new("queryUnavailable", "iceberg"))?,
                PreparedSessionSource::Remote(remote) => session
                    .format
                    .query_provider_with_remote_store(Arc::new(remote.clone()))
                    .await
                    .map_err(|_| remote.failure_or("queryUnavailable", "iceberg"))?,
            };
            let inventory = provider.inventory().clone();
            let output = execute_query_async(
                provider.table_provider(),
                &request.sql,
                &job.job_id,
                settings,
                retention,
            )
            .await
            .map_err(|_| {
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
            })?;
            let audit = provider
                .validate_after_query()
                .await
                .map_err(|_| source.failure_or("sourceChanged", "revision"))?;
            validate_after(&session, &source).await?;
            Ok::<_, AdapterFailure>((output, inventory, audit))
        })?;
        context.check_cancelled()?;
        context.report_progress("validate", 1, Some(2));
        let private_result = encode(&serde_json::json!({
            "schemaVersion": "prisena-datafusion-query-result-v1",
            "runId": job.job_id,
            "sql": request.sql,
            "targetRevision": session.query_revision,
            "engineVersion": datafusion::DATAFUSION_VERSION,
            "providerInventory": inventory,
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
                private_binding_schema: query_profile_identity("target.iceberg.session.v1"),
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

    #[cfg(feature = "generate-iceberg")]
    fn generate(
        &self,
        job: AdapterJob,
        spec: GenerationSpec,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        spec.validate_iceberg()
            .map_err(|_| AdapterFailure::new("invalidGenerationRequest", "generation"))?;
        let published_root = job
            .output_authority
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("outputAuthorityMissing", "outputAuthority"))?
            .published_path();
        let plan = GenerationPlan {
            outputs: spec
                .tables
                .iter()
                .map(|table| GenerationOutputIdentity {
                    output_key: format!("{}-iceberg", table.as_str()),
                    table: table.as_str().into(),
                    format: "iceberg".into(),
                    target_kind: InspectionTargetKindV1::IcebergTable,
                    relative_output_path: format!("iceberg/{}", table.as_str()),
                    relative_open_path: format!(
                        "iceberg/{}/metadata/00001.metadata.json",
                        table.as_str()
                    ),
                })
                .collect(),
        };
        execute_generation_job(
            &job,
            &context,
            plan,
            &IcebergGenerationExecutor {
                spec,
                published_root,
            },
        )
    }

    fn session(
        &self,
        session_id: &str,
        window_id: Option<&str>,
    ) -> Result<IcebergWorkerSession, AdapterFailure> {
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

    fn session_for_job(&self, job: &AdapterJob) -> Result<IcebergWorkerSession, AdapterFailure> {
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

struct OpenedIceberg {
    format: Arc<IcebergTable>,
    source: IcebergSessionSource,
    identity: IcebergSourceIdentity,
    parquet_children: BTreeMap<String, ParquetChild>,
    orc_children: BTreeMap<String, OrcChild>,
    avro_children: BTreeMap<String, AvroChild>,
}

async fn open_local(
    authority: &AdapterSourceAuthority,
    root: PathBuf,
    metadata: PathBuf,
    session_id: &str,
    policy: &OpenBudgetPolicy,
    capture: &CaptureRuntime,
    context: &JobExecutionContext,
) -> Result<OpenedIceberg, AdapterFailure> {
    let authorized_metadata = authority
        .authorize_local_path(&metadata)
        .map_err(source_access_failure)?;
    let metadata_witness = FileWitness::capture(&authorized_metadata)?;
    let mut request = IcebergCurrentLocalOpen::new(root.clone(), authorized_metadata.clone());
    request.limits = iceberg_open_limits(policy)?;
    let selection = IcebergTable::select_current_local(request)
        .map_err(|error| local_iceberg_failure(&error, "metadata"))?;
    context.check_cancelled()?;
    let format = IcebergTable::open_selected_local(selection)
        .map_err(|error| local_iceberg_failure(&error, "open"))?;
    let mut parquet_children = BTreeMap::new();
    let mut orc_children = BTreeMap::new();
    let mut avro_children = BTreeMap::new();
    for (ordinal, member) in format.active_member_subjects().cloned().enumerate() {
        context.check_cancelled()?;
        let path = authority
            .authorize_local_path(&member.member.canonical_path)
            .map_err(source_access_failure)?;
        let witness = FileWitness::capture(&path)?;
        match member.member.format {
            IcebergMemberFormat::Parquet => {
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
            IcebergMemberFormat::Orc => {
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
                reserve_child(capture, staged.subject.retained_bytes())?;
                orc_children.insert(
                    member.file_ref,
                    OrcChild {
                        subject: staged.subject,
                        source: ChildSource::Local { path, witness },
                        open_policy,
                    },
                );
            }
            IcebergMemberFormat::Avro => {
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
                reserve_child(capture, staged.subject.retained_bytes())?;
                avro_children.insert(
                    member.file_ref,
                    AvroChild {
                        subject: staged.subject,
                        schema,
                        source: ChildSource::Local { path, witness },
                    },
                );
            }
            IcebergMemberFormat::Puffin => {
                return Err(AdapterFailure::new("unsupportedChildFormat", "puffin"));
            }
        }
    }
    authority
        .local_table_root()
        .map_err(source_access_failure)?;
    metadata_witness.ensure(&authorized_metadata)?;
    validate_local_children(&parquet_children, &orc_children, &avro_children)?;
    let identity = IcebergSourceIdentity::new(
        &format.overview(),
        authorized_metadata
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| authorized_metadata.display().to_string()),
        metadata_witness.bytes,
        rfc3339_from_nanos(metadata_witness.modified_nanos),
    );
    Ok(OpenedIceberg {
        format: Arc::new(format),
        source: IcebergSessionSource::Local {
            root,
            metadata: authorized_metadata,
            metadata_witness,
        },
        identity,
        parquet_children,
        orc_children,
        avro_children,
    })
}

async fn open_remote(
    remote: &IcebergSource,
    metadata_relative_path: &str,
    session_id: &str,
    policy: &OpenBudgetPolicy,
    capture: &CaptureRuntime,
    context: &JobExecutionContext,
) -> Result<OpenedIceberg, AdapterFailure> {
    let metadata_location = remote.metadata_location(metadata_relative_path)?;
    let metadata_object = remote.object(&metadata_location).await?;
    let metadata_bytes = remote.read_object(&metadata_object).await?;
    let metadata_size = metadata_object.size;
    let metadata_modified_at = remote.modified_at(&metadata_object).await?;
    let mut request = IcebergRemoteStageOpen::new(
        remote.authorized_prefix(),
        metadata_object,
        metadata_bytes,
        Arc::new(remote.clone()),
    );
    request.limits = iceberg_open_limits(policy)?;
    let selection = IcebergTable::select_current_remote_stage(request)
        .map_err(|error| remote_iceberg_failure(remote, &error, "metadata"))?;
    let staged = IcebergTable::stage_remote_open(selection)
        .await
        .map_err(|error| remote_iceberg_failure(remote, &error, "open"))?;
    let format = IcebergTable::seal_staged_remote(staged)
        .await
        .map_err(|error| remote_iceberg_failure(remote, &error, "revision"))?;
    let mut parquet_children = BTreeMap::new();
    let mut orc_children = BTreeMap::new();
    let mut avro_children = BTreeMap::new();
    for (ordinal, member) in format.active_remote_member_subjects().cloned().enumerate() {
        context.check_cancelled()?;
        let object = IcebergRemoteObject {
            location: member.member.location,
            revision: member.member.revision,
            size: member.file_size_in_bytes,
        };
        match member.member.format {
            IcebergMemberFormat::Parquet => {
                let reader = remote.reader(object.clone());
                let modified_at = remote.modified_at(&object).await?;
                let (subject, _) = inspect_parquet_file_from_random_access(
                    &reader,
                    RemoteParquetOverviewProvenance {
                        source_name: member.file_ref.clone(),
                        source_path: object.location.clone(),
                        source_revision: object.revision.clone(),
                        modified_at,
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
            IcebergMemberFormat::Orc => {
                let open_policy = OrcOpenPolicy::from_budget(&policy.orc)
                    .map_err(|_| AdapterFailure::new("invalidOpenBudget", "orc"))?;
                let staged = stage_orc_open(
                    remote.reader(object.clone()),
                    &format!("{session_id}-orc-{ordinal}"),
                    open_policy,
                    capture,
                )
                .await
                .map_err(|_| remote.failure_or("childCaptureFailed", "orc"))?;
                reserve_child(capture, staged.subject.retained_bytes())?;
                orc_children.insert(
                    member.file_ref,
                    OrcChild {
                        subject: staged.subject,
                        source: ChildSource::Remote(object),
                        open_policy,
                    },
                );
            }
            IcebergMemberFormat::Avro => {
                let staged = stage_avro_open(
                    remote.reader(object.clone()),
                    &format!("{session_id}-avro-{ordinal}"),
                    &policy.avro,
                    capture,
                )
                .await
                .map_err(|_| remote.failure_or("childCaptureFailed", "avro"))?;
                let reader = remote.reader(object.clone());
                let handle = tokio::runtime::Handle::current();
                let avro_policy = policy.avro.clone();
                let schema = tokio::task::spawn_blocking(move || {
                    checked_arrow_reader_from_bufread(
                        BufReader::new(reader.blocking(handle)),
                        &avro_policy,
                    )
                    .map(|reader| reader.schema())
                })
                .await
                .map_err(|_| AdapterFailure::new("childCaptureFailed", "avro"))?
                .map_err(|_| remote.failure_or("childCaptureFailed", "avro"))?;
                reserve_child(capture, staged.subject.retained_bytes())?;
                avro_children.insert(
                    member.file_ref,
                    AvroChild {
                        subject: staged.subject,
                        schema,
                        source: ChildSource::Remote(object),
                    },
                );
            }
            IcebergMemberFormat::Puffin => {
                return Err(AdapterFailure::new("unsupportedChildFormat", "puffin"));
            }
        }
    }
    format
        .validate_remote_closure_with_store(Arc::new(remote.clone()))
        .await
        .map_err(|_| remote.failure_or("sourceChanged", "revision"))?;
    let identity = IcebergSourceIdentity::new(
        &format.overview(),
        metadata_relative_path
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(metadata_relative_path)
            .to_owned(),
        metadata_size,
        metadata_modified_at,
    );
    Ok(OpenedIceberg {
        format: Arc::new(format),
        source: IcebergSessionSource::Remote {
            _metadata_relative_path: metadata_relative_path.to_owned(),
        },
        identity,
        parquet_children,
        orc_children,
        avro_children,
    })
}

impl IcebergAdapter {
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
    Remote(IcebergSource),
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
    session: &IcebergWorkerSession,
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
        IcebergSessionSource::Local { root, metadata, .. } => {
            let current = authority
                .local_table_root()
                .map_err(source_access_failure)?;
            if &current != root || authority.explicit_metadata_path() != Some(metadata.as_path()) {
                return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
            }
            Ok(PreparedSessionSource::Local {
                authority,
                root: root.clone(),
            })
        }
        IcebergSessionSource::Remote { .. } => {
            let credential = job
                .credential
                .take()
                .ok_or_else(|| AdapterFailure::new("credentialUnavailable", "credential"))?;
            Ok(PreparedSessionSource::Remote(IcebergSource::bind(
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

async fn validate_before(
    session: &IcebergWorkerSession,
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
            let IcebergSessionSource::Local {
                metadata,
                metadata_witness,
                ..
            } = &session.source
            else {
                return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
            };
            authority
                .authorize_local_path(metadata)
                .map_err(source_access_failure)?;
            metadata_witness.ensure(metadata)?;
            validate_local_children(
                &session.parquet_children,
                &session.orc_children,
                &session.avro_children,
            )
        }
        PreparedSessionSource::Remote(remote) => session
            .format
            .validate_remote_closure_with_store(Arc::new(remote.clone()))
            .await
            .map_err(|_| remote.failure_or("sourceChanged", "revision")),
    }
}

async fn validate_after(
    session: &IcebergWorkerSession,
    source: &PreparedSessionSource,
) -> Result<(), AdapterFailure> {
    validate_before(session, source).await
}

fn parquet_child_reader(
    session: &IcebergWorkerSession,
    source: &PreparedSessionSource,
    reference: &str,
    subject: &ParquetSubject,
    context: JobExecutionContext,
) -> Result<Arc<dyn ParquetRandomAccess>, AdapterFailure> {
    match source {
        PreparedSessionSource::Local { authority, .. } => {
            let child = session
                .parquet_children
                .get(reference)
                .ok_or_else(|| AdapterFailure::new("unknownChildReference", "parquet"))?;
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
        PreparedSessionSource::Remote(remote) => {
            let child = session
                .parquet_children
                .get(reference)
                .ok_or_else(|| AdapterFailure::new("unknownChildReference", "parquet"))?;
            let ChildSource::Remote(object) = &child.source else {
                return Err(AdapterFailure::new("sessionSourceMismatch", "child"));
            };
            Ok(Arc::new(remote.reader(object.clone())))
        }
    }
}

fn child_orc_input(
    child: &OrcChild,
    source: &PreparedSessionSource,
    context: JobExecutionContext,
) -> Result<ChildRangeInput, AdapterFailure> {
    match (&child.source, source) {
        (ChildSource::Local { path, .. }, PreparedSessionSource::Local { authority, .. }) => {
            Ok(ChildRangeInput::Local(LocalRangeInput::new(
                path.clone(),
                authority.clone(),
                context,
            )))
        }
        (ChildSource::Remote(object), PreparedSessionSource::Remote(remote)) => {
            Ok(ChildRangeInput::Remote(remote.reader(object.clone())))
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
        (ChildSource::Local { path, .. }, PreparedSessionSource::Local { authority, .. }) => {
            Ok(ChildRangeInput::Local(LocalRangeInput::new(
                path.clone(),
                authority.clone(),
                context,
            )))
        }
        (ChildSource::Remote(object), PreparedSessionSource::Remote(remote)) => {
            Ok(ChildRangeInput::Remote(remote.reader(object.clone())))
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
        (ChildSource::Local { path, .. }, PreparedSessionSource::Local { authority, .. }) => {
            Box::new(GuardedLocalReader::open(
                path.clone(),
                authority.clone(),
                context,
            )?)
        }
        (ChildSource::Remote(remote_object), PreparedSessionSource::Remote(remote)) => {
            let object = remote.reader(remote_object.clone());
            Box::new(object.blocking(runtime.handle().clone()))
        }
        _ => return Err(AdapterFailure::new("sessionSourceMismatch", "child")),
    };
    checked_arrow_reader_from_bufread(BufReader::new(reader), &policy.avro)
        .map_err(|_| source.failure_or("previewFailed", "avro"))
}

fn validate_local_children(
    parquet: &BTreeMap<String, ParquetChild>,
    orc: &BTreeMap<String, OrcChild>,
    avro: &BTreeMap<String, AvroChild>,
) -> Result<(), AdapterFailure> {
    for child in parquet.values() {
        ensure_unchanged(&child.subject)
            .map_err(|_| AdapterFailure::new("sourceChanged", "parquet"))?;
        validate_local_child_source(&child.source)?;
    }
    for child in orc.values() {
        validate_local_child_source(&child.source)?;
    }
    for child in avro.values() {
        validate_local_child_source(&child.source)?;
    }
    Ok(())
}

fn validate_local_child_source(source: &ChildSource) -> Result<(), AdapterFailure> {
    if let ChildSource::Local { path, witness } = source {
        witness.ensure(path)?;
    }
    Ok(())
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
                "Iceberg child is not a regular file",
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
                .map_err(|_| "Iceberg child range exceeds this platform".to_owned())?;
            if range.end > file.metadata().map_err(|error| error.to_string())?.len() {
                return Err("Iceberg child range exceeds its retained file".to_owned());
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
struct IcebergOpenRequest {
    #[serde(default)]
    open_budget: Option<OpenBudgetPolicy>,
    #[serde(default)]
    remote_read_budget: Option<RemoteReadBudgetPolicy>,
    #[serde(default)]
    metadata_relative_path: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct QueryRequest {
    sql: String,
}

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
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PageProjectionRequest {
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_projection_limit")]
    limit: usize,
    #[serde(default)]
    parent_reference: Option<String>,
}

#[derive(Deserialize)]
#[serde(
    tag = "view",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum RetainedValueProjectionRequest {
    Page {
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_projection_limit")]
        limit: usize,
    },
    Value {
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

/// `iceberg.snapshot.v1` answers the bound revision root by default and the
/// snapshot summary page when asked for that view.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SnapshotProjectionRequest {
    #[serde(default)]
    view: SnapshotView,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_projection_limit")]
    limit: usize,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum SnapshotView {
    #[default]
    Root,
    SnapshotSummary,
}

fn project_iceberg_page(
    session: &IcebergWorkerSession,
    bytes: &[u8],
    kind: IcebergPageKind,
    parent_required: bool,
    subject: &str,
) -> Result<Vec<u8>, AdapterFailure> {
    let request = decode::<PageProjectionRequest>(bytes, subject)?;
    if request.parent_reference.is_some() != parent_required {
        return Err(AdapterFailure::new("invalidProjection", subject));
    }
    encode_leaf(session.format.page(IcebergPageRequest {
        kind,
        parent_ref: request.parent_reference,
        offset: request.offset,
        limit: request.limit.min(session.projection_limit),
    }))
}

fn project_parquet_child(
    session: &IcebergWorkerSession,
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

fn project_orc_child(
    session: &IcebergWorkerSession,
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
    session: &IcebergWorkerSession,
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
        .map_err(|_| AdapterFailure::new("invalidOpenBudget", "iceberg"))?;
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
        .map_err(|_| AdapterFailure::new("invalidOpenBudget", "iceberg"))?;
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
    CaptureRuntime::new_with_iceberg(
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
        IcebergCaptureLimits::from_open_policy(policy),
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

fn iceberg_open_limits(policy: &OpenBudgetPolicy) -> Result<IcebergOpenLimits, AdapterFailure> {
    let iceberg = &policy.iceberg;
    let count = |value: u64| {
        usize::try_from(value).map_err(|_| AdapterFailure::new("invalidOpenBudget", "iceberg"))
    };
    Ok(IcebergOpenLimits {
        metadata_bytes: iceberg.metadata_bytes,
        manifest_list_bytes: iceberg.manifest_list_bytes,
        manifest_bytes_each: iceberg.manifest_bytes_each,
        total_manifest_bytes: iceberg.total_manifest_bytes,
        manifest_count: count(iceberg.manifest_occurrences)?,
        entry_count: count(iceberg.manifest_entries)?,
        schema_fields: count(iceberg.schema_fields)?,
        partition_specs: count(iceberg.partition_specs)?,
        partition_spec_fields: count(iceberg.partition_fields)?,
        sort_orders: count(iceberg.sort_orders)?,
        sort_fields: count(iceberg.sort_fields)?,
        snapshot_summary_entries: count(iceberg.snapshot_summary_entries)?,
    })
}

fn iceberg_resource_vector(vector: IcebergNumericResourceVector) -> IcebergResourceVector {
    IcebergResourceVector {
        metadata_bytes: vector.metadata_bytes,
        manifest_list_bytes: vector.manifest_list_bytes,
        manifest_bytes: vector.manifest_bytes,
        manifest_occurrences: vector.manifest_occurrences,
        manifest_artifacts: vector.manifest_artifacts,
        manifest_entries: vector.manifest_entries,
        file_identities: vector.file_identities,
        active_file_references: vector.active_file_references,
        retained_values: vector.retained_values,
        snapshot_summary_entries: vector.snapshot_summary_entries,
        schema_fields: vector.schema_fields,
        partition_specs: vector.partition_specs,
        partition_spec_fields: vector.partition_spec_fields,
        sort_orders: vector.sort_orders,
        sort_fields: vector.sort_fields,
        remote_closure_retained_bytes: 0,
        positive_object_revisions: 0,
        negative_observations: 0,
        closure_members: 0,
    }
}

fn child_session_number(session_id: &str, ordinal: usize) -> Result<u64, AdapterFailure> {
    Ok(session_number(&format!("{session_id}:child:{ordinal}")))
}

fn local_iceberg_failure(error: &IcebergOpenError, subject: &str) -> AdapterFailure {
    let code = match error {
        IcebergOpenError::UnsupportedV3 => "unsupportedIcebergVersion",
        IcebergOpenError::ReferencedLocation { .. } => "icebergLocalReferenceUnavailable",
        IcebergOpenError::BoundExceeded { .. } => "captureLimitExceeded",
        IcebergOpenError::MetadataRevisionMismatch { .. } => "sourceChanged",
        IcebergOpenError::EncryptionUnsupported { .. } => "unsupportedEncryption",
        _ => "icebergCaptureFailed",
    };
    AdapterFailure::new(code, subject)
}

fn remote_iceberg_failure(
    remote: &IcebergSource,
    error: &IcebergOpenError,
    subject: &str,
) -> AdapterFailure {
    match error {
        IcebergOpenError::ReferencedLocation { reason, .. } if reason.contains("escapes") => {
            remote.failure_or("sourceOutsideScope", "source")
        }
        IcebergOpenError::ReferencedLocation { .. } => {
            remote.failure_or("sourceClosureIncomplete", "source")
        }
        IcebergOpenError::AuthorizedRoot(_)
        | IcebergOpenError::MetadataLocation(_)
        | IcebergOpenError::RemoteAuthority(_)
        | IcebergOpenError::RemoteClosure(_) => remote.failure_or("invalidSource", "source"),
        IcebergOpenError::UnsupportedV3 => {
            remote.failure_or("unsupportedIcebergVersion", "metadata")
        }
        IcebergOpenError::EncryptionUnsupported { .. } => {
            remote.failure_or("unsupportedEncryption", subject)
        }
        IcebergOpenError::BoundExceeded { .. } => {
            remote.failure_or("captureLimitExceeded", subject)
        }
        IcebergOpenError::MetadataRevisionMismatch { .. }
        | IcebergOpenError::RemoteRevision { .. }
        | IcebergOpenError::RemoteAbsenceChanged { .. } => {
            remote.failure_or("sourceChanged", "revision")
        }
        _ => remote.failure_or("icebergCaptureFailed", subject),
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
        "measurement": "icebergSnapshotAndNativeChildrenV1",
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
    encode(&value.map_err(|_| AdapterFailure::new("invalidProjection", "iceberg"))?)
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

#[cfg(feature = "generate-iceberg")]
struct IcebergGenerationExecutor {
    spec: GenerationSpec,
    published_root: PathBuf,
}

#[cfg(feature = "generate-iceberg")]
impl prisena_format_worker_runtime::GenerationExecutor for IcebergGenerationExecutor {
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
        let written = generate_iceberg(&self.spec, staging_root, &self.published_root, &observer)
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
            let output_key = format!("{}-iceberg", target.table.as_str());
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
            let metadata_path = staging_root.join(&target.open_relative_path);
            let metadata = std::fs::symlink_metadata(&metadata_path)
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            if !metadata.is_file()
                || metadata.file_type().is_symlink()
                || directory_tree_bytes(&table_path)? != target.byte_count
            {
                return Err(AdapterFailure::new(
                    "generatedReadbackMismatch",
                    "generation",
                ));
            }
            let metadata_bytes = std::fs::read(&metadata_path)
                .map_err(|_| AdapterFailure::new("generatedReadbackFailed", "generation"))?;
            let metadata_json: Value = serde_json::from_slice(&metadata_bytes)
                .map_err(|_| AdapterFailure::new("generatedReadbackMismatch", "generation"))?;
            let published_table = self.published_root.join(&target.relative_path);
            if !metadata_json
                .to_string()
                .contains(&published_table.to_string_lossy().to_string())
            {
                return Err(AdapterFailure::new(
                    "generatedReadbackMismatch",
                    "generation",
                ));
            }
            readbacks.push(serde_json::json!({
                "outputKey": output_key,
                "metadata": target.open_relative_path,
                "publishedTable": published_table,
                "declaredRows": target.row_count,
                "complete": true,
            }));
            outputs.push(GenerationWrittenOutput {
                output_key,
                table: target.table.as_str().into(),
                format: target.format.as_str().into(),
                target_kind: InspectionTargetKindV1::IcebergTable,
                row_count: target.row_count,
                byte_count: target.byte_count,
                relative_output_path: declared.relative_output_path.clone(),
                relative_open_path: declared.relative_open_path.clone(),
            });
        }
        Ok(GenerationExecution {
            private_result: encode(&serde_json::json!({
                "schemaVersion": "prisena-iceberg-generation-result-v1",
                "complete": true,
                "outputCount": outputs.len(),
                "formatOptions": self.spec.format_options.iceberg,
                "readback": readbacks,
            }))?,
            outputs,
        })
    }
}

#[cfg(feature = "generate-iceberg")]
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

#[cfg(feature = "generate-iceberg")]
struct WorkerGenerationObserver<'a> {
    context: &'a JobExecutionContext,
    total_outputs: u32,
}

#[cfg(feature = "generate-iceberg")]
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

#[cfg(feature = "generate-iceberg")]
fn generation_failure(error: GenerationError) -> AdapterFailure {
    if error.code == "canceled" {
        AdapterFailure::canceled()
    } else {
        AdapterFailure::new(&error.code, "generation")
    }
}

fn iceberg_contribution() -> AdapterContribution {
    let frontend_digest = managed_frontend_contracts_v1()
        .into_iter()
        .find(|contract| {
            contract.format_id == "iceberg"
                && contract
                    .semantic_inputs
                    .iter()
                    .any(|input| input.revision == ICEBERG_FRONTEND_CONTRACT_REVISION_V1)
        })
        .expect("the managed catalog contains the Iceberg frontend contract")
        .digest_sha256;
    let frontend = PrivateProfileDeclaration {
        profile_id: "frontend.iceberg.v1".into(),
        kind: PrivateProfileKind::Frontend,
        sha256: frontend_digest,
    };
    let editor = profile("editor.datafusion.iceberg.v1", PrivateProfileKind::Editor);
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
            "iceberg.recognize.v1",
            "iceberg.recognize",
            OperationClassV1::Control,
            &[],
            vec![],
        ),
        operation(
            "iceberg.open.v1",
            "iceberg.open",
            OperationClassV1::Open,
            &["iceberg.recognize.v1"],
            source_authorities(),
        ),
        operation(
            "iceberg.snapshot.v1",
            "iceberg.snapshot",
            OperationClassV1::RetainedProjection,
            &["iceberg.open.v1"],
            vec![],
        ),
        operation(
            "iceberg.schema.v1",
            "iceberg.schema",
            OperationClassV1::RetainedProjection,
            &["iceberg.open.v1"],
            vec![],
        ),
        operation(
            "iceberg.partition-specs.v1",
            "iceberg.partition-specs",
            OperationClassV1::RetainedProjection,
            &["iceberg.open.v1"],
            vec![],
        ),
        operation(
            "iceberg.sort-orders.v1",
            "iceberg.sort-orders",
            OperationClassV1::RetainedProjection,
            &["iceberg.open.v1"],
            vec![],
        ),
        operation(
            "iceberg.manifests.v1",
            "iceberg.manifests",
            OperationClassV1::RetainedProjection,
            &["iceberg.open.v1"],
            vec![],
        ),
        operation(
            "iceberg.files.v1",
            "iceberg.files",
            OperationClassV1::RetainedProjection,
            &["iceberg.open.v1"],
            vec![],
        ),
        operation(
            "iceberg.retained-values.v1",
            "iceberg.retained-values",
            OperationClassV1::RetainedProjection,
            &["iceberg.open.v1"],
            vec![],
        ),
        operation(
            "iceberg.quick-look.v1",
            "iceberg.quick-look",
            OperationClassV1::RetainedProjection,
            &["iceberg.open.v1"],
            vec![],
        ),
        #[cfg(feature = "query")]
        operation(
            "iceberg.query.v1",
            "iceberg.query",
            OperationClassV1::EngineExecution,
            &[],
            source_authorities(),
        ),
        #[cfg(feature = "generate-iceberg")]
        operation(
            "iceberg.generate.v1",
            "iceberg.generate",
            OperationClassV1::Generation,
            &[],
            vec![OperationAuthorityKindV1::OutputTransaction],
        ),
        operation(
            "iceberg.child.parquet.structure.v1",
            "iceberg.child.parquet.structure",
            OperationClassV1::RetainedProjection,
            &["iceberg.files.v1"],
            vec![],
        ),
        operation(
            "iceberg.child.parquet.preview.v1",
            "iceberg.child.parquet.preview",
            OperationClassV1::LiveRead,
            &["iceberg.child.parquet.structure.v1"],
            source_authorities(),
        ),
        operation(
            "iceberg.child.parquet.page-introspect.v1",
            "iceberg.child.parquet.page-introspect",
            OperationClassV1::LiveRead,
            &["iceberg.child.parquet.structure.v1"],
            source_authorities(),
        ),
        operation(
            "iceberg.child.orc.structure.v1",
            "iceberg.child.orc.structure",
            OperationClassV1::RetainedProjection,
            &["iceberg.files.v1"],
            vec![],
        ),
        operation(
            "iceberg.child.orc.preview.v1",
            "iceberg.child.orc.preview",
            OperationClassV1::LiveRead,
            &["iceberg.child.orc.structure.v1"],
            source_authorities(),
        ),
        operation(
            "iceberg.child.orc.stream-introspect.v1",
            "iceberg.child.orc.stream-introspect",
            OperationClassV1::LiveRead,
            &["iceberg.child.orc.structure.v1"],
            source_authorities(),
        ),
        operation(
            "iceberg.child.avro.structure.v1",
            "iceberg.child.avro.structure",
            OperationClassV1::RetainedProjection,
            &["iceberg.files.v1"],
            vec![],
        ),
        operation(
            "iceberg.child.avro.preview.v1",
            "iceberg.child.avro.preview",
            OperationClassV1::LiveRead,
            &["iceberg.child.avro.structure.v1"],
            source_authorities(),
        ),
        operation(
            "iceberg.child.avro.block-detail.v1",
            "iceberg.child.avro.block-detail",
            OperationClassV1::LiveRead,
            &["iceberg.child.avro.structure.v1"],
            source_authorities(),
        ),
    ];
    let functions = [
        ("iceberg.recognize", &[][..]),
        ("iceberg.open", &["iceberg.recognize"][..]),
        ("iceberg.snapshot", &["iceberg.open"][..]),
        ("iceberg.schema", &["iceberg.open"][..]),
        ("iceberg.partition-specs", &["iceberg.open"][..]),
        ("iceberg.sort-orders", &["iceberg.open"][..]),
        ("iceberg.manifests", &["iceberg.open"][..]),
        ("iceberg.files", &["iceberg.open"][..]),
        ("iceberg.retained-values", &["iceberg.open"][..]),
        ("iceberg.quick-look", &["iceberg.open"][..]),
        #[cfg(feature = "query")]
        ("iceberg.query", &[][..]),
        #[cfg(feature = "generate-iceberg")]
        ("iceberg.generate", &[][..]),
        ("iceberg.child.parquet.structure", &["iceberg.files"][..]),
        (
            "iceberg.child.parquet.preview",
            &["iceberg.child.parquet.structure"][..],
        ),
        (
            "iceberg.child.parquet.page-introspect",
            &["iceberg.child.parquet.structure"][..],
        ),
        ("iceberg.child.orc.structure", &["iceberg.files"][..]),
        (
            "iceberg.child.orc.preview",
            &["iceberg.child.orc.structure"][..],
        ),
        (
            "iceberg.child.orc.stream-introspect",
            &["iceberg.child.orc.structure"][..],
        ),
        ("iceberg.child.avro.structure", &["iceberg.files"][..]),
        (
            "iceberg.child.avro.preview",
            &["iceberg.child.avro.structure"][..],
        ),
        (
            "iceberg.child.avro.block-detail",
            &["iceberg.child.avro.structure"][..],
        ),
    ]
    .into_iter()
    .map(|(function_id, requires)| function(function_id, requires, &frontend.profile_id))
    .collect();
    AdapterContribution {
        adapter_id: "adapter.iceberg.production.v1".into(),
        format_id: "iceberg".into(),
        inspection_target_kinds: vec![InspectionTargetKind::IcebergTable],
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
                "settings.datafusion.iceberg.v1",
                PrivateProfileKind::SettingsSchema,
            );
            let evidence = [
                (
                    "evidence.datafusion.raw.iceberg.v1",
                    QueryEvidenceKindV1::Raw,
                ),
                (
                    "evidence.datafusion.map.iceberg.v1",
                    QueryEvidenceKindV1::Map,
                ),
                (
                    "evidence.datafusion.profile.iceberg.v1",
                    QueryEvidenceKindV1::Profile,
                ),
                (
                    "evidence.datafusion.metrics.iceberg.v1",
                    QueryEvidenceKindV1::Metrics,
                ),
                (
                    "evidence.datafusion.plan-only.iceberg.v1",
                    QueryEvidenceKindV1::PlanOnly,
                ),
            ]
            .map(|(id, kind)| (profile(id, PrivateProfileKind::Evidence), kind));
            profiles.push(settings.clone());
            profiles.extend(evidence.iter().map(|(profile, _)| profile.clone()));
            let editor = profiles
                .iter()
                .find(|profile| Some(&profile.profile_id) == editor_profile_id.as_ref())
                .expect("the Iceberg Query editor profile is declared");
            let query = QueryImplementationDeclarationV1 {
                accepted_target_kinds: vec![InspectionTargetKindV1::IcebergTable],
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
                .then_some(InspectionTargetKindV1::IcebergTable),
            query,
        },
        requires: requires.iter().map(|value| (*value).into()).collect(),
        accepted_target_kinds: vec![InspectionTargetKind::IcebergTable],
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
