//! The `parquet` plugin's native adapter: one Parquet file, local, in an S3
//! Mount or a Host-captured copy, presented through the Inspection Document,
//! bound as the Query table `data`, and, with Generate, TPC-H tables written as Parquet.
//!
//! `ParquetAdapter` implements the `ParquetFunctions` trait the generator
//! renders from `plugins/formats/parquet/plugin.json` into
//! `declaration.generated.rs`. Open captures the footer and page structure
//! within the frozen Open budget and publishes a Session; `document.rs`
//! builds the pages, `source.rs` binds live reads and Query to the Session's
//! Revision, and `support.rs` holds the Job-bound capture control, Open-budget
//! validation, generation progress and the Preview window framing.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[cfg(feature = "generate")]
use prisena_format_plugin_contract::InspectionTargetShapeV1;
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_worker_runtime::{
    AdapterCredential, AdapterFailure, AdapterJob, AdapterResult, AdapterSourceAuthority,
    CapturedCopyCheck, CapturedCopyProtocol, CapturedCopyProvenance, JobExecutionContext,
    RetainedProjectionRequest,
};
#[cfg(feature = "generate")]
use prisena_format_worker_runtime::{
    GenerationExecution, GenerationOutputIdentity, GenerationPlan, GenerationStaging,
    GenerationWrittenOutput, execute_generation_job,
};
#[cfg(feature = "generate")]
use prisena_generator::{GenerationSpec, generate_parquet};
use prisena_model::document::{Page, byte_window_count};
use prisena_model::{OpenBudgetPolicy, RemoteReadBudgetPolicy};
use prisena_parquet::metadata_tables::METADATA_TABLES;
use prisena_parquet::quick_look::quick_look_account;
use prisena_parquet::{
    ColumnChunk, LeafColumnStorage, OpenedParquetFile, ParquetOpenBudget, ParquetOpenTimingStage,
    ParquetOverview, ParquetPage, ParquetPageByteView, ParquetPageKind, ParquetPreviewScope,
    ParquetSubject, RemoteParquetOverviewProvenance, RowGroup, ensure_unchanged, get_column_chunks,
    get_parquet_pages, get_row_groups, inspect_parquet_file_from_random_access_with_timing,
    inspect_parquet_file_with_control_and_timing, inspect_parquet_page_detail_from_random_access,
    leaf_column_storage, parquet_arrow_schema, preview_parquet_data_from_random_access,
    read_parquet_page_window_from_random_access,
};
use prisena_plugin_parquet_wire::quick_look::QuickLookRequest;
use prisena_plugin_sdk::adapter::{
    MetadataTable, QueryTable, QueryTableRequest, RetainedTable, WorkerTimingStage,
};
use prisena_plugin_sdk::document_support::{
    decode_bytes_request, decode_rows_request, encode_bytes_window, encode_document_page,
    encode_open_document, encode_outline_children,
};
use prisena_plugin_sdk::plugin::PluginSessions;
use prisena_plugin_sdk::plugin_support::{current_thread_runtime, decode, encode, query_revision};
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::SessionStore;
use serde::{Deserialize, Serialize};

use crate::declaration::ParquetFunctions;
use crate::document::{
    LeafChunkWindow, OpenAccount, PageCount, WINDOW_ROWS, column_chunk_outline, column_chunk_page,
    document_overview, label_copy_page, open_document, page_outline, physical_page_page,
    preview_scope, row_group_outline, row_group_page, row_groups_page, schema_field_page,
    schema_outline, schema_page,
};
use crate::source::{
    JobReadBudget, ReadPurpose, RemoteObjectBinding, RemoteRevision, WorkerParquetReader,
    apply_copy_provenance, guarded_table_provider, local_open_file,
};
#[cfg(feature = "generate")]
use crate::support::{PARQUET_FILE, WorkerGenerationObserver, generation_failure};
use crate::support::{
    PreviewLabels, WorkerCaptureControl, encode_preview_rows, resolve_open_budget,
};

#[path = "declaration.generated.rs"]
mod declaration;
mod document;
#[cfg(feature = "hdfs-funded-capture")]
mod hdfs_native_sessions;
#[cfg(feature = "hdfs-funded-capture")]
mod hdfs_numeric_projection;
#[cfg(feature = "hdfs-funded-capture")]
mod hdfs_quicklook_request;
#[cfg(feature = "hdfs-funded-capture")]
mod hdfs_schema_request;
#[cfg(test)]
mod metadata_query_tests;
#[cfg(all(test, feature = "hdfs-funded-capture"))]
mod retained_allocation_probe;
mod source;
mod support;
pub use declaration::{MANIFEST, create, create_native_owned};

#[cfg(feature = "hdfs-funded-capture")]
pub use source::hdfs_source_profile::{
    ParquetActualSourceLayouts, ParquetFormatSourceRequirements,
    parquet_hdfs_actual_source_layouts, parquet_hdfs_format_source_requirements,
    parquet_hdfs_open_resource_profile,
};

const MAX_PRIVATE_PAGE_LIMIT: usize = 500;

pub(crate) struct ParquetAdapter {
    sessions: SessionStore<ParquetSession>,
    #[cfg(feature = "hdfs-funded-capture")]
    hdfs_sessions: hdfs_native_sessions::Sessions,
}

impl ParquetAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        #[cfg(feature = "hdfs-funded-capture")]
        let hdfs_sessions = hdfs_native_sessions::Sessions::new(Arc::clone(&admission));
        Self {
            sessions: SessionStore::new(admission),
            #[cfg(feature = "hdfs-funded-capture")]
            hdfs_sessions,
        }
    }

    /// Only the actual generated typed wrapper may bind/adopt its root. This
    /// component census names the real HDFS store mutex and creates no owner.
    #[cfg(feature = "hdfs-funded-capture")]
    pub(crate) fn native_hdfs_components(
        &self,
        census: &mut prisena_format_worker_runtime::NativeHdfsBaseCensus,
    ) -> Result<(), prisena_format_worker_runtime::HdfsExecutionError> {
        self.hdfs_sessions.native_hdfs_components(census)
    }

    /// Actual nominal original-owned outcome. Runtime's external funded codec
    /// remains separate; this entry constructs no naked result/error header.
    #[cfg(feature = "hdfs-funded-capture")]
    pub(crate) fn open_hdfs_owned(
        &self,
        job: AdapterJob,
        context: &JobExecutionContext,
    ) -> prisena_format_worker_runtime::OwnedHdfsOpenOutcome {
        self.hdfs_sessions.open_owned(job, context)
    }

    #[cfg(feature = "hdfs-funded-capture")]
    pub(crate) fn project_hdfs_owned(
        &self,
        request: RetainedProjectionRequest,
    ) -> prisena_format_worker_runtime::OwnedHdfsProjectionOutcome {
        self.hdfs_sessions.project_actual(request)
    }
}

struct ParquetSession {
    source_reference: String,
    subject: ParquetSubject,
    overview: ParquetOverview,
    /// The file's top-level Arrow field count: the column population of a
    /// file or Row Group Preview window.
    file_fields: u64,
    source: SessionSource,
    query_revision: String,
    projection_limit: usize,
    remote_read_budget: RemoteReadBudgetPolicy,
    /// Every leaf column's storage across the Row Groups, folded from the
    /// retained footer the first time a Schema page asks for it and kept
    /// for the Session (O(Row Groups × columns), no source read). Bounded
    /// by the leaf count; not part of the Open's retained account.
    column_storage: Arc<OnceLock<Arc<[LeafColumnStorage]>>>,
}

impl ParquetSession {
    fn column_storage(&self) -> Arc<[LeafColumnStorage]> {
        Arc::clone(
            self.column_storage
                .get_or_init(|| leaf_column_storage(&self.subject).into()),
        )
    }

    /// A projection window of the requested size, within the Session's limit.
    fn window(&self, requested: usize) -> usize {
        requested.clamp(1, self.projection_limit)
    }

    fn copy_provenance(&self) -> Option<&CapturedCopyProvenance> {
        match &self.source {
            SessionSource::CapturedCopy(copy) => Some(copy),
            _ => None,
        }
    }

    fn encode_page(&self, mut page: Page) -> Result<Vec<u8>, AdapterFailure> {
        if let Some(copy) = self.copy_provenance() {
            label_copy_page(&mut page, copy);
        }
        encode_document_page(page)
    }
}

#[derive(Clone)]
enum SessionSource {
    Local,
    CapturedCopy(Box<CapturedCopyProvenance>),
    Remote {
        table_member: Option<String>,
        relative_key: String,
        revision: RemoteRevision,
    },
}

impl ParquetFunctions for ParquetAdapter {
    #[cfg(feature = "hdfs-funded-capture")]
    fn hdfs_open_resource_profile(
        &self,
        operation_key: &str,
    ) -> Option<prisena_format_worker_runtime::HdfsOpenResourceProfile> {
        if operation_key != "parquet.open.v1" {
            return None;
        }
        parquet_hdfs_open_resource_profile().ok()
    }

    #[cfg(feature = "hdfs-funded-capture")]
    fn execute_hdfs_open(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> prisena_format_worker_runtime::OwnedHdfsOpenOutcome {
        self.open_hdfs_owned(job, &context)
    }

    #[cfg(feature = "hdfs-funded-capture")]
    fn project_hdfs_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> prisena_format_worker_runtime::OwnedHdfsProjectionOutcome {
        self.project_hdfs_owned(request)
    }

    #[cfg(feature = "hdfs-funded-capture")]
    fn native_hdfs_components(
        &self,
        census: &mut prisena_format_worker_runtime::NativeHdfsBaseCensus,
    ) -> Result<(), prisena_format_worker_runtime::HdfsExecutionError> {
        ParquetAdapter::native_hdfs_components(self, census)
    }

    fn open(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let request = decode::<ParquetOpenRequest>(&job.private_request, "open")?;
        self.open_session(&mut job, request, context)
    }

    fn preview(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let (block, window) =
            decode_rows_request::<PreviewBlockRequest>(&job.private_request, "preview")?;
        self.read_preview(&mut job, block.scope, window.offset, window.limit, context)
    }

    fn page_bytes(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let (request, window) =
            decode_bytes_request::<PageBytesRequest>(&job.private_request, "pageBytes")?;
        self.read_page_bytes(&mut job, request, window, context)
    }

    fn page_introspect(
        &self,
        mut job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let request = decode::<PageIntrospectRequest>(&job.private_request, "page")?;
        self.read_page_detail(&mut job, request, context)
    }

    #[cfg(feature = "generate")]
    fn generate(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let spec = decode::<GenerationSpec>(&job.private_request, "generation")?;
        self.write_generation(job, spec, context)
    }

    fn query(
        &self,
        session_id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        let session = self
            .sessions
            .owned(session_id, Some(&request.window_id), "session")?;
        let reader = prepare_reader(
            request.source,
            request.credential,
            &session,
            request.context,
            ReadPurpose::Query,
        )?;
        Ok(QueryTable {
            provider: guarded_table_provider(
                session.subject.clone(),
                Arc::clone(&reader),
                session.copy_provenance().map(|copy| copy.protocol),
            )?,
            metadata: metadata_tables(&session.subject),
            source_revision: session.overview.source_revision.clone(),
            revision_id: session.query_revision.clone(),
            binding_profile_id: match session.copy_provenance().map(|copy| copy.protocol) {
                Some(CapturedCopyProtocol::Sftp) => "target.parquet.captured-copy.sftp.session.v1",
                Some(CapturedCopyProtocol::Ftps) => "target.parquet.captured-copy.ftps.session.v1",
                None => "target.parquet.session.v1",
            },
            guard: reader,
        })
    }

    fn schema(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        let session = self.sessions.get(&request.session_id, "session")?;
        let schema = decode::<SchemaRequest>(&request.private_request, "schema")?;
        let window = (schema.offset, schema.limit);
        let private_result = match (schema.field_path, schema.outline) {
            (None, None) if window == (None, None) => {
                session.encode_page(schema_page(&session.overview, &session.column_storage()))?
            }
            (Some(path), None) => {
                let offset = schema.offset.unwrap_or(0);
                let limit = session.window(schema.limit.unwrap_or(WINDOW_ROWS));
                session.encode_page(
                    schema_field_page(
                        &session.overview,
                        &session.column_storage(),
                        &path,
                        |column| leaf_chunks(&session, column, offset, limit),
                        |column| {
                            leaf_chunks(&session, column, 0, session.overview.row_group_count)
                                .map(|window| window.items)
                        },
                    )
                    .ok_or_else(|| AdapterFailure::new("invalidProjection", "schema-field"))?,
                )?
            }
            (None, Some(listing)) if window == (None, None) => {
                let (nodes, more) = schema_outline(
                    &session.overview,
                    listing.parent.as_deref(),
                    listing.offset,
                    session.window(listing.limit),
                )
                .ok_or_else(|| AdapterFailure::new("invalidProjection", "schema-outline"))?;
                encode_outline_children(nodes, more)?
            }
            _ => return Err(AdapterFailure::new("privateSchemaMismatch", "schema")),
        };
        Ok(result(private_result))
    }

    fn row_groups(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.sessions.get(&request.session_id, "session")?;
        let page = decode::<PageRequest>(&request.private_request, "rowGroups")?;
        let window = get_row_groups(&session.subject, page.offset, session.window(page.limit))
            .map_err(|_| AdapterFailure::new("invalidProjection", "parquet"))?;
        Ok(result(if page.outline {
            let (nodes, more) = row_group_outline(&window);
            encode_outline_children(nodes, more)?
        } else {
            session.encode_page(row_groups_page(&window, &all_row_groups(&session.subject)?))?
        }))
    }

    fn column_chunks(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.sessions.get(&request.session_id, "session")?;
        let page = decode::<ColumnPageRequest>(&request.private_request, "columnChunks")?;
        let window = get_column_chunks(
            &session.subject,
            page.row_group,
            page.offset,
            session.window(page.limit),
        )
        .map_err(|_| AdapterFailure::new("invalidProjection", "parquet"))?;
        Ok(result(if page.outline {
            let (nodes, more) = column_chunk_outline(&window);
            encode_outline_children(nodes, more)?
        } else {
            let group = row_group(&session.subject, page.row_group)?;
            let pages = (0..group.columns)
                .map(|column| chunk_pages(&session.subject, page.row_group, column))
                .sum::<Option<PageCount>>();
            session.encode_page(row_group_page(&group, &window, pages))?
        }))
    }

    fn pages(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        let session = self.sessions.get(&request.session_id, "session")?;
        let page = decode::<PhysicalPageRequest>(&request.private_request, "pages")?;
        let chunk = column_chunk(&session.subject, page.row_group, page.column)?;
        let private_result = match (page.page, page.outline) {
            (Some(ordinal), false) => {
                let physical =
                    retained_page(&session.subject, page.row_group, page.column, ordinal)?;
                session.encode_page(physical_page_page(&chunk, &physical, None))?
            }
            (None, outline) => {
                let window = get_parquet_pages(
                    &session.subject,
                    page.row_group,
                    page.column,
                    page.offset,
                    session.window(page.limit),
                )
                .map_err(|_| AdapterFailure::new("invalidProjection", "parquet"))?;
                if outline {
                    let (nodes, more) = page_outline(&chunk, &window);
                    encode_outline_children(nodes, more)?
                } else {
                    let dictionary = chunk_pages(&session.subject, page.row_group, page.column)
                        .is_some_and(|pages| pages.dictionaries > 0);
                    session.encode_page(column_chunk_page(&chunk, &window, dictionary))?
                }
            }
            (Some(_), true) => return Err(AdapterFailure::new("privateSchemaMismatch", "pages")),
        };
        Ok(result(private_result))
    }

    fn quick_look(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.sessions.get(&request.session_id, "session")?;
        let quick_look = decode::<QuickLookRequest>(&request.private_request, "quickLook")?;
        Ok(result(encode_leaf(quick_look_account(
            &session.subject,
            &quick_look,
        ))?))
    }
}

impl PluginSessions for ParquetAdapter {
    fn release_hdfs_session(
        &self,
        session_id: &str,
        original: &prisena_format_worker_runtime::HdfsExecutionHandle,
    ) -> Result<(), prisena_format_worker_runtime::NativeHdfsSessionReleaseError> {
        #[cfg(feature = "hdfs-funded-capture")]
        {
            self.hdfs_sessions
                .release_native_session(session_id, original)
        }
        #[cfg(not(feature = "hdfs-funded-capture"))]
        {
            let _ = (session_id, original);
            Err(prisena_format_worker_runtime::NativeHdfsSessionReleaseError::Unsupported)
        }
    }

    fn release_session(&self, session_id: &str) {
        // Native HDFS nodes are consumed only by release_hdfs_session under
        // their original Job's actual drain/ownership fence.
        self.sessions.release_session(session_id);
    }

    fn release_owner(&self, owner: &OwnerReference) {
        self.sessions.release_owner(owner);
    }
}

impl ParquetAdapter {
    fn open_session(
        &self,
        job: &mut AdapterJob,
        request: ParquetOpenRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let source_scope = Arc::new(Mutex::new(
            context.diagnostic_scope(prisena_format_worker_runtime::DiagnosticStage::OpenSource),
        ));
        let source_scope_observer = source_scope.clone();
        let capture_scope = Arc::new(Mutex::new(None));
        let capture_scope_observer = capture_scope.clone();
        let source_started = Instant::now();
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
        let process_headroom = self.sessions.retained_headroom(job.read_policy)?;
        context.check_cancelled()?;
        context.report_progress("capture", 0, None);
        let timing_context = context.clone();
        let observe_open = move |stage, elapsed| {
            if stage == ParquetOpenTimingStage::CaptureBegin {
                let scope = timing_context
                    .diagnostic_scope(prisena_format_worker_runtime::DiagnosticStage::OpenCapture);
                if let Ok(mut slot) = capture_scope_observer.lock() {
                    *slot = scope;
                }
                return;
            }
            if stage == ParquetOpenTimingStage::Source {
                let scope = source_scope_observer.lock().ok().and_then(|mut s| s.take());
                if let Some(scope) = scope {
                    scope.finish(false);
                }
            }
            if stage == ParquetOpenTimingStage::Capture {
                let scope = capture_scope_observer
                    .lock()
                    .ok()
                    .and_then(|mut s| s.take());
                if let Some(scope) = scope {
                    scope.finish(false);
                }
            }
            // The leaf signals only after its existing initial fstat/revision
            // witness. Include adapter descriptor attachment up to that point.
            let elapsed = match stage {
                ParquetOpenTimingStage::Source => source_started.elapsed(),
                _ => elapsed,
            };
            timing_context.report_timing(
                match stage {
                    ParquetOpenTimingStage::Source => WorkerTimingStage::OpenSource,
                    ParquetOpenTimingStage::Read => WorkerTimingStage::OpenRead,
                    ParquetOpenTimingStage::Decode => WorkerTimingStage::OpenDecode,
                    ParquetOpenTimingStage::Capture => WorkerTimingStage::OpenCapture,
                    ParquetOpenTimingStage::CaptureBegin => return,
                },
                elapsed,
            );
        };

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
            context.report_timing(WorkerTimingStage::OpenSource, source_started.elapsed());
            let scope = source_scope.lock().ok().and_then(|mut s| s.take());
            if let Some(scope) = scope {
                scope.finish(false);
            }
            let captured = runtime.block_on(inspect_parquet_file_from_random_access_with_timing(
                reader.as_ref(),
                provenance,
                0,
                &open_budget,
                Some(&observe_open),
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
            let (file, session_source) = if source.is_captured_copy() {
                if table_member.is_some() {
                    return Err(AdapterFailure::new("invalidSource", "member"));
                }
                let (file, provenance) = source
                    .captured_copy_file()
                    .map_err(prisena_plugin_sdk::plugin_support::source_access_failure)?;
                (file, SessionSource::CapturedCopy(Box::new(provenance)))
            } else {
                (
                    local_open_file(&source, table_member)?,
                    SessionSource::Local,
                )
            };
            let capture = Arc::new(WorkerCaptureControl::new(
                context.clone(),
                Duration::from_secs(job.read_policy.open_deadline_seconds),
                OpenBudgetPolicy::default()
                    .common
                    .metadata_source_read_bytes,
                process_headroom,
            ));
            let captured = inspect_parquet_file_with_control_and_timing(
                OpenedParquetFile {
                    file: Arc::clone(file.descriptor()),
                    path: file.path().to_owned(),
                },
                0,
                &open_budget,
                capture.clone(),
                Some(&observe_open),
            );
            let (subject, mut overview) = captured.map_err(|_| {
                if context.is_cancelled() {
                    AdapterFailure::canceled()
                } else {
                    capture.failure_or("parquetCaptureFailed", "open")
                }
            })?;
            context.authorize_read_attempt()?;
            ensure_unchanged(&subject)
                .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
            context.admit_read_completion()?;
            if let SessionSource::CapturedCopy(copy) = &session_source {
                apply_copy_provenance(&mut overview, copy)?;
            }
            (subject, overview, session_source)
        };
        context.check_cancelled()?;
        let document_scope =
            context.diagnostic_scope(prisena_format_worker_runtime::DiagnosticStage::OpenDocument);
        let document_started = Instant::now();
        overview.session_id = session_id.clone();
        let overview_bytes = serde_json::to_vec(&overview)
            .map_err(|_| AdapterFailure::new("privateResult", "overview"))?
            .len() as u64;
        let retained_bytes = subject
            .retained_bytes()
            .checked_add(overview_bytes)
            .and_then(|bytes| match &session_source {
                SessionSource::CapturedCopy(copy) => bytes.checked_add(
                    (std::mem::size_of_val(copy.as_ref())
                        + copy.endpoint_display.capacity()
                        + copy.path_display.capacity()
                        + copy.checks.capacity() * std::mem::size_of::<CapturedCopyCheck>())
                        as u64,
                ),
                _ => Some(bytes),
            })
            .ok_or_else(|| AdapterFailure::new("retainedAccountOverflow", "session"))?;
        let arrow_schema = parquet_arrow_schema(&subject)
            .map_err(|_| AdapterFailure::new("parquetCaptureFailed", "arrow-schema"))?;
        let private_result = encode_open_document(
            document_overview(&overview, &arrow_schema, &metadata_tables(&subject)),
            open_document(
                &overview,
                &arrow_schema,
                &OpenAccount {
                    retained_bytes,
                    counts: subject.structure_counts(),
                },
                match &session_source {
                    SessionSource::CapturedCopy(copy) => Some(copy),
                    _ => None,
                },
            ),
        )?;
        context.report_timing(WorkerTimingStage::OpenDocument, document_started.elapsed());
        if let Some(scope) = document_scope {
            scope.finish(false);
        }
        let query_revision = query_revision(&overview.source_revision);
        let session = ParquetSession {
            source_reference: source.source_reference().to_owned(),
            subject,
            overview,
            file_fields: arrow_schema.fields().len() as u64,
            source: session_source,
            query_revision,
            projection_limit: usize::try_from(job.read_policy.evidence_window_rows)
                .unwrap_or(usize::MAX)
                .clamp(1, MAX_PRIVATE_PAGE_LIMIT),
            remote_read_budget,
            column_storage: Arc::new(OnceLock::new()),
        };
        self.sessions.publish(
            &session_id,
            &window_id,
            retained_bytes,
            job.read_policy,
            session,
        )?;
        context.report_progress("publish", 1, Some(1));
        Ok(AdapterResult {
            private_result: private_result.into(),
            published_session_id: Some(session_id),
            query_run: None,
            generation_result: None,
        })
    }

    fn read_preview(
        &self,
        job: &mut AdapterJob,
        scope: ParquetPreviewScope,
        offset: u64,
        limit: u64,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        let reader = prepare_reader(
            job.source.clone(),
            job.credential.take(),
            &session,
            context,
            ReadPurpose::LiveRead,
        )?;
        let runtime = current_thread_runtime("preview")?;
        let preview = runtime
            .block_on(preview_parquet_data_from_random_access(
                &session.subject,
                reader.as_random_access(),
                scope.clone(),
                usize::try_from(offset).unwrap_or(usize::MAX),
                usize::try_from(limit).unwrap_or(usize::MAX),
            ))
            .map_err(|_| reader.failure_or("previewFailed", "parquet"))?;
        runtime.block_on(reader.validate_final())?;
        // The column a Column Chunk or Page scope reads, by its path, from
        // the retained footer: no source read.
        let column_path = match &scope {
            ParquetPreviewScope::ColumnChunk { row_group, column }
            | ParquetPreviewScope::Page {
                row_group, column, ..
            } => get_column_chunks(&session.subject, *row_group, *column, 1)
                .ok()
                .and_then(|chunks| chunks.items.into_iter().next())
                .map(|chunk| chunk.path),
            _ => None,
        };
        let trail = preview_scope(&scope, column_path.as_deref());
        Ok(result(encode_preview_rows(
            &scope,
            PreviewLabels {
                scope: &trail,
                copy: session.copy_provenance(),
            },
            preview,
            offset,
            limit,
            session.file_fields,
            job.result_policy.payload_bytes,
        )?))
    }

    fn read_page_detail(
        &self,
        job: &mut AdapterJob,
        request: PageIntrospectRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        // The Page's retained facts, which the read completes (ADR-0160).
        let chunk = column_chunk(&session.subject, request.row_group, request.column)?;
        let physical = retained_page(
            &session.subject,
            request.row_group,
            request.column,
            request.page,
        )?;
        let reader = prepare_reader(
            job.source.clone(),
            job.credential.take(),
            &session,
            context,
            ReadPurpose::LiveRead,
        )?;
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
        Ok(result(session.encode_page(physical_page_page(
            &chunk,
            &physical,
            Some(&detail),
        ))?))
    }

    /// One window of a physical Page's bytes (ADR-0178): the Page the
    /// Session retained, its byte view and a window of the fixed grid. The
    /// Page's place in the file comes from the retained inventory alone, the
    /// window is checked against the view before anything is read, and the
    /// read is bound to the Session's Revision on both sides.
    fn read_page_bytes(
        &self,
        job: &mut AdapterJob,
        request: PageBytesRequest,
        window: u64,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.session_for_job(job)?;
        let physical = retained_page(
            &session.subject,
            request.row_group,
            request.column,
            request.page,
        )?;
        // The stored view's length is the retained inventory's; the decoded
        // view's is known only once decoded, and the leaf refuses a window
        // past it.
        if request.view == ParquetPageByteView::Stored
            && window >= byte_window_count(physical.header_bytes + physical.compressed_bytes)
        {
            return Err(AdapterFailure::new("invalidByteWindow", "page-bytes"));
        }
        let reader = prepare_reader(
            job.source.clone(),
            job.credential.take(),
            &session,
            context,
            ReadPurpose::LiveRead,
        )?;
        let runtime = current_thread_runtime("page-bytes")?;
        let read = runtime
            .block_on(read_parquet_page_window_from_random_access(
                &session.subject,
                reader.as_random_access(),
                request.row_group,
                request.column,
                request.page,
                request.view,
                window,
            ))
            .map_err(|_| reader.failure_or("pageBytesFailed", "parquet"))?;
        runtime.block_on(reader.validate_final())?;
        Ok(result(encode_bytes_window(
            window,
            read.length,
            &read.bytes,
        )?))
    }

    #[cfg(feature = "generate")]
    fn write_generation(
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
                    target_kind: PARQUET_FILE,
                    target_shape: InspectionTargetShapeV1::File,
                    relative_output_path: format!("parquet/{}.parquet", table.as_str()),
                    relative_open_path: format!("parquet/{}.parquet", table.as_str()),
                })
                .collect(),
        };
        let executor = ParquetGenerationExecutor { spec };
        execute_generation_job(&job, &context, plan, &executor)
    }

    fn session_for_job(&self, job: &AdapterJob) -> Result<Arc<ParquetSession>, AdapterFailure> {
        let session_id = job
            .session_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingSession", "session"))?;
        let window = job
            .owner
            .window_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        self.sessions.owned(session_id, Some(window), "session")
    }
}

/// The tables a Session's Query reads beside `data`: the Row Groups, Column
/// Chunks and Pages the Open retained, each built only when a plan scans it
/// and then only in the columns the plan projects. The Open states these
/// same tables.
fn metadata_tables(subject: &ParquetSubject) -> Vec<MetadataTable> {
    METADATA_TABLES
        .iter()
        .map(|table| {
            let subject = subject.clone();
            let projected = table.projected;
            MetadataTable {
                name: table.name,
                provider: Arc::new(RetainedTable::projected(
                    (table.schema)(),
                    move |projection| projected(&subject, projection),
                )),
            }
        })
        .collect()
}

/// Bind one Job's delegated source to a Session's retained Revision.
fn prepare_reader(
    source: Option<AdapterSourceAuthority>,
    credential: Option<AdapterCredential>,
    session: &ParquetSession,
    context: JobExecutionContext,
    purpose: ReadPurpose,
) -> Result<Arc<WorkerParquetReader>, AdapterFailure> {
    let source = source.ok_or_else(|| AdapterFailure::new("sourceUnavailable", "source"))?;
    if source.source_reference() != session.source_reference {
        return Err(AdapterFailure::new("sessionSourceMismatch", "source"));
    }
    let budget = JobReadBudget::new(context, purpose, &session.remote_read_budget, None)?;
    match &session.source {
        SessionSource::Local | SessionSource::CapturedCopy(_) => {
            ensure_unchanged(&session.subject)
                .map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
            Ok(WorkerParquetReader::local(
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
            let credential = credential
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

#[cfg(feature = "generate")]
struct ParquetGenerationExecutor {
    spec: GenerationSpec,
}

#[cfg(feature = "generate")]
impl prisena_format_worker_runtime::GenerationExecutor for ParquetGenerationExecutor {
    fn execute(
        &self,
        plan: &GenerationPlan,
        staging: &GenerationStaging<'_>,
        context: &JobExecutionContext,
    ) -> Result<GenerationExecution, AdapterFailure> {
        let observer = WorkerGenerationObserver {
            context,
            total_outputs: plan.outputs.len() as u32,
        };
        let written = generate_parquet(&self.spec, staging.directory(), &observer)
            .map_err(generation_failure)?;
        if written.len() != plan.outputs.len() {
            return Err(AdapterFailure::new(
                "generationOutputMismatch",
                "generation",
            ));
        }
        let open_policy = ParquetOpenBudget::default();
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
            // Read back through the staging directory, as the file it wrote.
            let readback = OpenedParquetFile {
                file: Arc::new(staging.open_file(&declared.relative_open_path)?),
                path: target.open_relative_path.clone(),
            };
            let (subject, overview) =
                prisena_parquet::inspect_opened_parquet_file(readback, 0, &open_policy)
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

/// The request object of a `rows` block or link the Parquet pages publish.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewBlockRequest {
    scope: ParquetPreviewScope,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PageIntrospectRequest {
    row_group: usize,
    column: usize,
    page: usize,
}

/// The request object a physical Page's byte view names (ADR-0178): the
/// Page by its structural ordinals and which of its views. The window
/// travels beside it, never a file offset.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PageBytesRequest {
    row_group: usize,
    column: usize,
    page: usize,
    view: ParquetPageByteView,
}

/// `parquet.schema`: the Schema page, one field's page (with one window of
/// a leaf's Row Groups: `offset`, `limit`), or one window of lazily listed
/// fields for the Outline.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SchemaRequest {
    #[serde(default)]
    field_path: Option<String>,
    #[serde(default)]
    outline: Option<OutlineListing>,
    #[serde(default)]
    offset: Option<usize>,
    #[serde(default)]
    limit: Option<usize>,
}

/// One window of a group's children (the top-level fields without a parent).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OutlineListing {
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_projection_limit")]
    limit: usize,
}

/// `parquet.row-groups`: the Row Groups page with one window, or that window
/// as lazily listed Outline children.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PageRequest {
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_projection_limit")]
    limit: usize,
    #[serde(default)]
    outline: bool,
}

/// `parquet.column-chunks`: one Row Group's page with a window of its Column
/// Chunks, or that window as Outline children.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ColumnPageRequest {
    row_group: usize,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_projection_limit")]
    limit: usize,
    #[serde(default)]
    outline: bool,
}

/// `parquet.pages`: one Column Chunk's page with a window of its physical
/// Pages, one physical Page's own page, or the window as Outline children.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PhysicalPageRequest {
    row_group: usize,
    column: usize,
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_projection_limit")]
    limit: usize,
    #[serde(default)]
    page: Option<usize>,
    #[serde(default)]
    outline: bool,
}

fn default_projection_limit() -> usize {
    100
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

/// Every Row Group the Session's arena holds, in file order, gathered a
/// bounded window at a time.
fn all_row_groups(subject: &ParquetSubject) -> Result<Vec<RowGroup>, AdapterFailure> {
    let mut groups = Vec::new();
    loop {
        let window = get_row_groups(subject, groups.len(), usize::MAX)
            .map_err(|_| AdapterFailure::new("invalidProjection", "row-groups"))?;
        if window.items.is_empty() {
            return Ok(groups);
        }
        groups.extend(window.items);
        if groups.len() >= window.total {
            return Ok(groups);
        }
    }
}

/// How many physical Pages the Session retained for one Column Chunk, and
/// whether the first is its dictionary (a Column Chunk holds at most one,
/// first); `None` when the inventory does not hold the chunk.
fn chunk_pages(subject: &ParquetSubject, row_group: usize, column: usize) -> Option<PageCount> {
    let first = get_parquet_pages(subject, row_group, column, 0, 1).ok()?;
    Some(PageCount {
        pages: first.total,
        dictionaries: usize::from(
            first
                .items
                .first()
                .is_some_and(|page| matches!(page.kind, ParquetPageKind::Dictionary)),
        ),
    })
}

/// The one retained Row Group the Session's arena holds at `ordinal`.
fn row_group(subject: &ParquetSubject, ordinal: usize) -> Result<RowGroup, AdapterFailure> {
    get_row_groups(subject, ordinal, 1)
        .ok()
        .and_then(|page| {
            page.items
                .into_iter()
                .find(|group| group.ordinal == ordinal)
        })
        .ok_or_else(|| AdapterFailure::new("invalidProjection", "row-group"))
}

/// One window of a leaf column's Column Chunks, one per Row Group, from
/// the Session's retained arena.
fn leaf_chunks(
    session: &ParquetSession,
    column: usize,
    offset: usize,
    limit: usize,
) -> Option<LeafChunkWindow> {
    let total = session.overview.row_group_count;
    let start = offset.min(total);
    let end = start.saturating_add(limit).min(total);
    let items = (start..end)
        .map(|row_group| column_chunk(&session.subject, row_group, column).ok())
        .collect::<Option<Vec<_>>>()?;
    Some(LeafChunkWindow {
        offset: start,
        limit,
        total,
        items,
    })
}

/// The one retained physical Page the Session's arena holds.
fn retained_page(
    subject: &ParquetSubject,
    row_group: usize,
    column: usize,
    ordinal: usize,
) -> Result<ParquetPage, AdapterFailure> {
    get_parquet_pages(subject, row_group, column, ordinal, 1)
        .ok()
        .and_then(|window| {
            window
                .items
                .into_iter()
                .find(|page| page.ordinal == ordinal)
        })
        .ok_or_else(|| AdapterFailure::new("invalidProjection", "page"))
}

/// The one retained Column Chunk the Session's arena holds.
fn column_chunk(
    subject: &ParquetSubject,
    row_group: usize,
    column: usize,
) -> Result<ColumnChunk, AdapterFailure> {
    get_column_chunks(subject, row_group, column, 1)
        .ok()
        .and_then(|page| page.items.into_iter().find(|chunk| chunk.ordinal == column))
        .ok_or_else(|| AdapterFailure::new("invalidProjection", "column-chunk"))
}

fn result(private_result: Vec<u8>) -> AdapterResult {
    AdapterResult {
        private_result: private_result.into(),
        published_session_id: None,
        query_run: None,
        generation_result: None,
    }
}

fn encode_leaf<T: Serialize>(value: Result<T, String>) -> Result<Vec<u8>, AdapterFailure> {
    encode(&value.map_err(|_| AdapterFailure::new("invalidProjection", "parquet"))?)
}

#[cfg(all(test, feature = "generate"))]
mod captured_copy_measurement_fixtures {
    use super::*;
    use prisena_generator::{
        FormatOptions, GenerationError, GenerationObserver, OutputFormat, ScaleFactor, TpchTable,
        WriterProgress,
    };

    struct Observer;
    impl GenerationObserver for Observer {
        fn checkpoint(&self) -> Result<(), GenerationError> {
            Ok(())
        }
        fn update(&self, _progress: WriterProgress) {}
    }

    /// Inputs for the leaf's M1 measurement; uses the actual default writer.
    #[test]
    #[ignore = "writes disposable TPC-H SF0.1/SF1 files under target/m1-remote-open-measurement"]
    fn generate_captured_copy_measurement_fixtures() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../target/m1-remote-open-measurement/fixtures");
        for (name, scale_factor) in [("sf0.1", ScaleFactor::Medium), ("sf1", ScaleFactor::Large)] {
            let directory = root.join(name);
            std::fs::create_dir_all(&directory).unwrap();
            if directory.join("parquet/lineitem.parquet").exists() {
                continue;
            }
            let spec = GenerationSpec {
                scale_factor,
                tables: vec![TpchTable::Lineitem],
                formats: vec![OutputFormat::Parquet],
                format_options: FormatOptions::default(),
            };
            let written =
                generate_parquet(&spec, &std::fs::File::open(&directory).unwrap(), &Observer)
                    .unwrap();
            println!(
                "{name}: {} rows, {} bytes",
                written[0].row_count, written[0].byte_count
            );
        }
    }
}
