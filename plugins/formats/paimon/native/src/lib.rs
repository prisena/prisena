//! Local bounded Paimon inspection and finite append/primary-key Query.
use std::mem::size_of;
use std::sync::Arc;
#[cfg(feature = "test-support")]
use std::sync::Weak;
use std::time::Instant;

use prisena_capture::{
    CaptureFailure, CaptureLimits, CaptureRuntime, ResourceDelta, RetainedAudit,
};
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{OperationDiagnosticV1, OperationFailureStage};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterLocalSourceForm, AdapterResult, JobExecutionContext,
    LocalExecutionResourceProfile, RetainedProjectionRequest, WorkerTimingStage,
};
use prisena_model::document::DocumentOverviewV1;
use prisena_plugin_paimon_wire::{PaimonOpenRequest, PaimonPageRequest};
use prisena_plugin_sdk::adapter::{
    LocalExecutionOptions, LocalLiveReadContext, LocalLiveReadProfile, QueryTable,
    QueryTableRequest,
};
use prisena_plugin_sdk::document_support::{
    encode_document_page, encode_open_document, encode_outline_children,
};
use prisena_plugin_sdk::local_context::LocalContextOriginError;
use prisena_plugin_sdk::local_table::{FrozenTableInput, TableInputCapture};
use prisena_plugin_sdk::plugin::PluginSessions;
use prisena_plugin_sdk::plugin_support::decode;
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::{CoveredSession, CoveredSessionError, SessionStore};
use serde::Deserialize;

use declaration::PaimonFunctions;
mod append_arrays;
mod append_binding_audit;
mod append_preview;
mod append_read;
mod append_sources;
#[cfg(test)]
mod append_test_alloc;
#[path = "declaration.generated.rs"]
mod declaration;
mod document;
mod footer;
mod input;
mod metadata_tables;
mod pk_binding_audit;
mod pk_cache;
mod pk_dv;
mod pk_mapping;
mod pk_output;
mod pk_sources;
#[cfg(feature = "test-support")]
mod private_preview;
pub use declaration::{MANIFEST, create};
#[cfg(feature = "test-support")]
pub use private_preview::{PrivatePreviewObservation, create_with_preview_observer_for_tests};

#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod test_support {
    pub use prisena_paimon::{normalize, ocf};
}

const MIB: u64 = 1024 * 1024;
const SEMANTIC_WORKING: u64 = 64 * MIB;
const TRANSIENT_WORKING: u64 = 8 * MIB;
const RETAINED_CEILING: u64 = 64 * MIB;

fn local_context_detail(error: LocalContextOriginError) -> &'static str {
    match error {
        LocalContextOriginError::StateBusy => "The original local execution state is busy",
        LocalContextOriginError::NotOriginalResources => {
            "Local execution does not hold its original resources"
        }
        LocalContextOriginError::NotOriginalDefaultRules => {
            "Local execution does not hold the expected default rules"
        }
    }
}

/// What the Open could not settle, one plain sentence each (D19): which
/// reads it withholds and why first, when it does, then the Snapshot the
/// Session stays at.
fn caveats(withheld: Option<append_preview::Withheld>, snapshot: Option<i64>) -> Vec<String> {
    withheld
        .map(append_preview::Withheld::caveat)
        .into_iter()
        .chain([match snapshot {
            Some(id) => format!("Frozen at Snapshot {id}; later commits need a new Open."),
            None => "Frozen before the first Snapshot; later commits need a new Open.".to_owned(),
        }])
        .collect()
}

/// Caller-paid Rust-only observations from the existing private PK test slot.
/// Fixed scalars carry no Task, source, owner, permission or additional credit.
/// Neither this enum nor the private selector is a WebView/DTO/profile hook.
#[cfg(feature = "test-support")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrivatePkTestEvent {
    FileEof {
        file: usize,
        actual_rows: u64,
    },
    RequestedLayout {
        planning_bytes: usize,
        working_bytes: usize,
    },
}

pub(crate) struct PaimonAdapter {
    sessions: SessionStore<CoveredSession<PaimonSession>>,
    #[cfg(feature = "test-support")]
    before_final_fence: Option<Arc<dyn Fn() + Send + Sync>>,
    #[cfg(feature = "test-support")]
    native_access_observer: Option<Arc<dyn Fn() + Send + Sync>>,
    #[cfg(feature = "test-support")]
    private_pk_after_file_eof: Option<Arc<dyn Fn(PrivatePkTestEvent) + Send + Sync>>,
    #[cfg(feature = "test-support")]
    private_preview_entered: Option<Arc<dyn Fn(PrivatePreviewObservation) + Send + Sync>>,
}
struct PaimonSession {
    source_reference: String,
    source: FrozenTableInput,
    inspection: input::Inspection,
    overview: DocumentOverviewV1,
    rows: append_sources::RowAdmission,
    // Borrow the caller-paid test barrier from the adapter. No opaque closure
    // allocation enters the sealed Session retained graph; adapter fields drop
    // Sessions before their original strong observer owner.
    #[cfg(feature = "test-support")]
    private_pk_after_file_eof: Option<Weak<dyn Fn(PrivatePkTestEvent) + Send + Sync>>,
}
impl PaimonSession {
    fn retained_audit(&self) -> Result<RetainedAudit, AdapterFailure> {
        let mut audit = self.source.retained_audit();
        let row_bytes = match &self.rows {
            append_sources::RowAdmission::MetadataOnly(_) => {
                size_of::<append_sources::RowAdmission>() as u64
            }
            append_sources::RowAdmission::Append(rows) => {
                append_binding_audit::validate(rows, &self.source, &self.inspection)?;
                rows.retained_bytes()?
                    .checked_add(
                        size_of::<append_sources::RowAdmission>()
                            .checked_sub(size_of::<append_sources::RowBindings>())
                            .ok_or_else(|| {
                                budget_failure(
                                    "session-retention",
                                    "Row storage accounting overflowed.",
                                )
                            })? as u64,
                    )
                    .ok_or_else(|| {
                        budget_failure("session-retention", "Row storage accounting overflowed.")
                    })?
            }
            append_sources::RowAdmission::PrimaryKey(rows) => {
                pk_binding_audit::validate(rows, &self.source, &self.inspection)?;
                rows.retained_bytes()?
                    .checked_add(
                        (size_of::<append_sources::RowAdmission>()
                            - size_of::<pk_sources::Bindings>()) as u64,
                    )
                    .ok_or_else(|| {
                        budget_failure("session-retention", "Row storage accounting overflowed.")
                    })?
            }
        };
        let semantic = self
            .inspection
            .retained_bytes()?
            .checked_add(row_bytes)
            .ok_or_else(|| {
                budget_failure("session-retention", "Row storage accounting overflowed.")
            })?;
        let shell = size_of::<Self>()
            .checked_sub(
                size_of::<FrozenTableInput>()
                    + size_of::<input::Inspection>()
                    + size_of::<DocumentOverviewV1>()
                    + size_of::<append_sources::RowAdmission>(),
            )
            .ok_or_else(|| budget_failure("session-retention", "Session accounting overflowed."))?;
        audit.retained_bytes = audit
            .retained_bytes
            .checked_add(semantic)
            .and_then(|bytes| bytes.checked_add(shell as u64))
            .and_then(|bytes| bytes.checked_add(self.source_reference.capacity() as u64))
            .and_then(|bytes| bytes.checked_add(overview_retained_bytes(&self.overview)?))
            .ok_or_else(|| budget_failure("session-retention", "Session accounting overflowed."))?;
        Ok(audit)
    }
}

fn row_refusal_subject(reason: append_sources::RowRefusal) -> &'static str {
    use append_sources::RowRefusal as R;
    use prisena_paimon::append::AppendRefusal as P;
    use prisena_paimon::manifest::ManifestLimit as M;
    match reason {
        R::Profile(profile) => match profile {
            P::Version => "source version",
            P::PrimaryKey => "primary-key merge semantics",
            P::Options => "table options",
            P::LogicalType => "logical column type",
            P::SnapshotFeature => "Snapshot features",
            P::IndexOrChangelog => "index or changelog semantics",
            P::Deletes => "manifest delete semantics",
            P::FileFeature => "data-file features",
            P::SchemaEvolution => "schema evolution",
            P::FileLayout => "data-file layout",
            P::Partition(axis) => axis,
        },
        R::PrimaryKey(reason) => match reason {
            prisena_paimon::pk::Refusal::NoSnapshot => "PK selected Snapshot",
            prisena_paimon::pk::Refusal::Version => "PK source version",
            prisena_paimon::pk::Refusal::Key => "PK single signed INT32 key",
            prisena_paimon::pk::Refusal::Partition => "PK partition grouping",
            prisena_paimon::pk::Refusal::Options => "PK table options",
            prisena_paimon::pk::Refusal::LogicalType => "PK logical type",
            prisena_paimon::pk::Refusal::SnapshotFeature => "PK Snapshot features",
            prisena_paimon::pk::Refusal::IndexOrChangelog => "PK DV/index/changelog semantics",
            prisena_paimon::pk::Refusal::FileFeature => "PK data-file features",
            prisena_paimon::pk::Refusal::SchemaEvolution => "PK schema evolution",
            prisena_paimon::pk::Refusal::FileLayout => "PK file layout",
            prisena_paimon::pk::Refusal::DeletionVectors(axis) => axis,
        },
        R::PrimaryKeyLimit(axis) => axis,
        R::AppendLimit(axis) | R::UnsupportedPartition(axis) | R::PartitionLimit(axis) => axis,
        R::ManifestLimit(axis) => match axis {
            M::Policy => "manifest policy",
            M::Entries => "manifest entry limit",
            M::ManifestListEntries => "manifest-list entry limit",
            M::TotalBytes => "manifest storage limit",
            M::FieldBytes => "manifest field limit",
            M::CollectionItems => "manifest collection limit",
            M::PathBytes => "manifest path bytes",
            M::PathComponents => "manifest path components",
            M::OutputBytes => "manifest output limit",
            M::Work => "manifest work limit",
        },
        R::InvalidPartition => "invalid partition row bytes",
        R::WorkspaceLayout => "partition working storage layout",
        R::MemberCapacity => "held-member limit",
        R::DescriptorCapacity => "descriptor limit",
        R::BindingCapacity => "row binding storage limit",
    }
}

fn overview_retained_bytes(overview: &DocumentOverviewV1) -> Option<u64> {
    // Column hints and the stated metadata tables own exact name copies,
    // audited below; a database catalog needs its own audit.
    if overview.query_catalog.is_some() {
        return None;
    }
    let mut bytes = size_of::<DocumentOverviewV1>()
        .checked_add(overview.session_id.capacity())?
        .checked_add(overview.source_name.capacity())?
        .checked_add(overview.source_path.capacity())?
        .checked_add(overview.source_revision.capacity())?
        .checked_add(overview.modified_at.as_ref().map_or(0, String::capacity))?
        .checked_add(
            overview
                .warnings
                .capacity()
                .checked_mul(size_of::<String>())?,
        )?
        .checked_add(
            overview
                .query_columns
                .capacity()
                .checked_mul(size_of::<String>())?,
        )?
        .checked_add(
            overview
                .query_tables
                .capacity()
                .checked_mul(size_of::<prisena_model::document::DocumentQueryTableV1>())?,
        )?;
    for warning in &overview.warnings {
        bytes = bytes.checked_add(warning.capacity())?;
    }
    for column in &overview.query_columns {
        bytes = bytes.checked_add(column.capacity())?;
    }
    for table in &overview.query_tables {
        bytes = bytes
            .checked_add(table.name.capacity())?
            .checked_add(table.columns.capacity().checked_mul(size_of::<String>())?)?;
        for column in &table.columns {
            bytes = bytes.checked_add(column.capacity())?;
        }
    }
    u64::try_from(bytes).ok()
}

/// The metadata tables a row-admitted Query registers (ADR-0234), as Open
/// states them; none when no row source is admitted.
fn query_table_hints(
    rows: &append_sources::RowAdmission,
) -> Result<Vec<prisena_model::document::DocumentQueryTableV1>, AdapterFailure> {
    let mut tables = Vec::new();
    if rows.bindings().is_some() {
        tables
            .try_reserve_exact(metadata_tables::TABLE_COUNT)
            .map_err(|_| budget_failure("query-tables", "Query table hints were refused."))?;
        tables.extend(metadata_tables::describe_all());
    }
    Ok(tables)
}
fn query_column_hints(
    rows: &append_sources::RowAdmission,
    inspection: &input::Inspection,
) -> Result<Vec<String>, AdapterFailure> {
    let Some(bindings) = rows.bindings() else {
        return Ok(Vec::new());
    };
    // At most 32 names of 255 bytes, constructed under the original Open
    // semantic reservation; final Session audit observes owned capacities.
    let mut hints = Vec::new();
    hints
        .try_reserve_exact(bindings.columns.len())
        .map_err(|_| budget_failure("query-columns", "Column hint allocation was refused."))?;
    for column in &bindings.columns {
        let name = &inspection.schema().fields[column.field_index].name;
        if name.is_empty() || name.chars().any(char::is_control) || hints.contains(name) {
            continue;
        }
        let mut owned = String::new();
        owned
            .try_reserve_exact(name.len())
            .map_err(|_| budget_failure("query-columns", "Column name allocation was refused."))?;
        owned.push_str(name);
        hints.push(owned);
    }
    Ok(hints)
}
impl PaimonAdapter {
    fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: SessionStore::new(admission),
            #[cfg(feature = "test-support")]
            before_final_fence: None,
            #[cfg(feature = "test-support")]
            native_access_observer: None,
            #[cfg(feature = "test-support")]
            private_pk_after_file_eof: None,
            #[cfg(feature = "test-support")]
            private_preview_entered: None,
        }
    }
}

/// Legacy Rust-only PK observer hook for current-Job tests. The normal and
/// observed adapters select the same finite append/PK classifier from the
/// captured Schema; this hook adds no profile selector, source factory, runtime,
/// ledger, namespace or WebView API. Test-support execution alone does not
/// qualify the ordinary application artifact or native workflow.
/// The existing optional caller-paid observer receives only measured-file EOF
/// or source-derived requested P/W scalar events. It cannot acquire a Job/source/
/// Task/working owner, select another profile, or create an independent source.
#[cfg(feature = "test-support")]
pub fn create_private_pk_for_tests(
    admission: Arc<SessionAdmission>,
    after_file_eof: Option<Arc<dyn Fn(PrivatePkTestEvent) + Send + Sync>>,
) -> Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter> {
    let mut adapter = PaimonAdapter::new(admission);
    adapter.private_pk_after_file_eof = after_file_eof;
    Arc::new(declaration::PaimonPlugin(adapter))
}

/// Fault injection after covered preparation, over the normal submitted Job's
/// delivered source. Observer storage belongs to the test caller, creates no
/// source/Job authority and is never retained by the captured Session.
#[cfg(feature = "test-support")]
pub fn create_with_final_fence_observer(
    admission: Arc<SessionAdmission>,
    observer: Arc<dyn Fn() + Send + Sync>,
) -> Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter> {
    let mut adapter = PaimonAdapter::new(admission);
    adapter.before_final_fence = Some(observer);
    Arc::new(declaration::PaimonPlugin(adapter))
}

/// Caller-paid, source-free kernel FD observation at actual native access
/// checkpoints. The original submitted Job/capture still owns all authority.
#[cfg(feature = "test-support")]
pub fn create_with_native_access_observer(
    admission: Arc<SessionAdmission>,
    observer: Arc<dyn Fn() + Send + Sync>,
) -> Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter> {
    let mut adapter = PaimonAdapter::new(admission);
    adapter.native_access_observer = Some(observer);
    Arc::new(declaration::PaimonPlugin(adapter))
}

fn request<T: for<'de> Deserialize<'de>>(bytes: &[u8], subject: &str) -> Result<T, AdapterFailure> {
    if bytes
        .iter()
        .find(|byte| !matches!(byte, b' ' | b'\r' | b'\n' | b'\t'))
        != Some(&b'{')
    {
        return Err(AdapterFailure::new("privateSchemaMismatch", subject)
            .with_static_developer_detail("Paimon operation requests must be JSON objects"));
    }
    decode(bytes, subject)
}
fn result(private_result: Vec<u8>) -> AdapterResult {
    AdapterResult {
        private_result: private_result.into(),
        published_session_id: None,
        query_run: None,
        generation_result: None,
    }
}
#[track_caller]
pub(crate) fn diagnostic(code: &str, subject: &str, message: &str) -> AdapterFailure {
    AdapterFailure::new(code, subject).with_diagnostic(OperationDiagnosticV1::public_message(
        OperationFailureStage::Execution,
        message,
    ))
}
pub(crate) fn budget_failure(subject: &str, message: &str) -> AdapterFailure {
    diagnostic("paimonBudgetExceeded", subject, message)
}
pub(crate) fn capture_failure(error: CaptureFailure) -> AdapterFailure {
    match error {
        CaptureFailure::Canceled => AdapterFailure::canceled(),
        CaptureFailure::DeadlineExceeded { .. } => {
            AdapterFailure::new("openDeadlineExceeded", "paimon")
        }
        error => budget_failure(
            "capture",
            &format!("Paimon bounded capture could not complete: {error}"),
        ),
    }
}
fn publication_failure(error: CoveredSessionError) -> AdapterFailure {
    match error {
        CoveredSessionError::Capture(error) => capture_failure(error),
        CoveredSessionError::Admission(error) => error,
    }
}

// Proposed compiled admission policy. This is a finite operational ceiling,
// not measured usage or requested-Layout qualification. Adoption requires the
// source/backend/allocator and current ordinary-Worker gates in the handoff.
const PREVIEW_MEMORY_BYTES: u64 = 512 * MIB;
const PREVIEW_ACTIVE: u32 = 1;
fn preview_profile() -> Option<LocalLiveReadProfile> {
    Some(LocalLiveReadProfile {
        resources: LocalExecutionResourceProfile::new(PREVIEW_MEMORY_BYTES, PREVIEW_ACTIVE).ok()?,
        execution: LocalExecutionOptions {
            executor_threads: 1,
            target_partitions: 1,
            batch_size: 256,
            enforce_batch_size_in_joins: false,
        },
    })
}

impl PaimonFunctions for PaimonAdapter {
    fn local_live_read_profile(&self, operation_key: &str) -> Option<LocalLiveReadProfile> {
        // A held footer read uses the same compiled local resource core.
        matches!(operation_key, "paimon.preview.v1" | "paimon.physical.v1")
            .then(preview_profile)
            .flatten()
    }

    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        let profile = self
            .local_live_read_profile(&job.operation_key)
            .ok_or_else(|| AdapterFailure::new("unsupported", "paimon-preview"))?;
        if job.operation_key == "paimon.physical.v1" {
            return footer::execute(self, job, context, actual);
        }
        #[cfg(feature = "test-support")]
        if let Some(observe) = &self.private_preview_entered {
            let account = job
                .local_execution
                .as_ref()
                .filter(|handle| {
                    handle.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch)
                        && handle.profile() == profile.resources
                })
                .ok_or_else(|| AdapterFailure::new("localExecutionInvalid", "paimon-preview"))?;
            observe(PrivatePreviewObservation {
                account: account.clone(),
                task: Arc::downgrade(actual.task_context),
                pool: Arc::downgrade(actual.task_context.memory_pool()),
            });
        }
        append_preview::execute_private(self, job, context, actual, profile.resources)
    }

    // Generated ordinary dispatch must never bypass the actual Local callback.
    fn physical(
        &self,
        _job: AdapterJob,
        _context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        Err(AdapterFailure::new(
            "localExecutionRequired",
            "paimon-physical-footer",
        ))
    }
    fn preview(
        &self,
        _job: AdapterJob,
        _context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        Err(AdapterFailure::new(
            "localExecutionRequired",
            "paimon-preview",
        ))
    }
    fn open(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let _: PaimonOpenRequest = request(&job.private_request, "paimon-open")?;
        let started = Instant::now();
        let authority = job
            .source
            .as_ref()
            .filter(|source| {
                !source.is_remote()
                    && source.local_form() == Some(AdapterLocalSourceForm::TableRoot)
            })
            .ok_or_else(|| AdapterFailure::new("unsupportedSource", "paimon-local-table-root"))?;
        // Display label only. TableInputCapture obtains all authority from the
        // delivered root descriptor, never by reopening this display path.
        let root = authority
            .local_table_root_path()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "table-root"))?;
        let owner = job
            .owner
            .window_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        let retained_limit = RETAINED_CEILING
            .min(
                job.read_policy
                    .session_retained_mib
                    .checked_mul(MIB)
                    .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "retention"))?,
            )
            .min(self.sessions.retained_headroom(job.read_policy)?);
        if retained_limit == 0 {
            return Err(AdapterFailure::new("sessionRetentionLimit", "paimon"));
        }
        let deadline_millis = job
            .read_policy
            .open_deadline_seconds
            .checked_mul(1000)
            .filter(|millis| *millis > 0)
            .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "deadline"))?;
        let limits = input::table_input_limits();
        let runtime = CaptureRuntime::new(
            "paimon-metadata-input-v1",
            CaptureLimits {
                retained_bytes: retained_limit,
                accounted_high_water_bytes: retained_limit + SEMANTIC_WORKING + TRANSIENT_WORKING,
                metadata_source_read_bytes: limits.max_metadata_bytes,
                witnessed_subjects: (limits.max_raw_entries + limits.max_members) as u64,
                provider_paths: (limits.max_raw_entries + limits.max_members) as u64,
                opaque_handles: limits.max_descriptors as u64,
                deadline_millis,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .map_err(capture_failure)?;
        context.authorize_read_attempt()?;
        #[cfg(feature = "test-support")]
        let capture = if let Some(observer) = &self.native_access_observer {
            prisena_plugin_sdk::local_table::capture_with_native_access_observer(
                &job,
                &context,
                runtime.clone(),
                limits,
                Arc::clone(observer),
            )?
        } else {
            TableInputCapture::new(authority.clone(), runtime.clone(), limits)?
        };
        #[cfg(not(feature = "test-support"))]
        let capture = TableInputCapture::new(authority.clone(), runtime.clone(), limits)?;
        // This original Open account pays before constructing any semantic
        // arena, decoder scratch or normalized container. The final retained
        // graph is independently audited and transferred while payment lives.
        let semantic_working = runtime
            .reserve(ResourceDelta::default().working_bytes(SEMANTIC_WORKING))
            .map_err(capture_failure)?;
        context.report_timing(WorkerTimingStage::OpenSource, started.elapsed());
        let read_started = Instant::now();
        let (mut inspection, mut capture) = input::capture(capture, &context, &runtime, root)?;
        // Original semantic payment is still live; all metadata decoder scratch
        // has drained before this bounded recipe/binding overlap. The one SDK
        // capture owns metadata and selected data descriptor holds together.
        // Only the captured selected Schema chooses the existing finite
        // classifier. A refused PK profile never retries the append reader.
        let rows = if inspection.schema().primary_keys.is_empty() {
            append_sources::capture(&inspection, &mut capture, &context)?
        } else {
            pk_sources::capture(&inspection, &mut capture, &context)?
        };
        if let Some(bindings) = rows.bindings() {
            inspection.source_revision = bindings.revision.clone();
        }
        context.admit_read_completion()?;
        context.report_timing(WorkerTimingStage::OpenRead, read_started.elapsed());
        let document_started = Instant::now();
        let document_working = runtime
            .reserve(ResourceDelta::default().working_bytes(TRANSIENT_WORKING))
            .map_err(capture_failure)?;
        let id = format!("session-{}", job.job_id);
        let preview = append_preview::withheld(&rows, &inspection);
        let warnings = caveats(
            preview.err(),
            inspection.snapshot.as_ref().map(|snapshot| snapshot.id),
        );
        let overview = DocumentOverviewV1 {
            session_id: id.clone(),
            source_name: root
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Paimon table".into()),
            source_path: root.display().to_string(),
            source_revision: inspection.source_revision.clone(),
            file_size: None,
            modified_at: None,
            warnings,
            query_columns: query_column_hints(&rows, &inspection)?,
            query_tables: query_table_hints(&rows)?,
            query_catalog: None,
        };
        let hint = append_preview::columns_hint(&rows, &inspection);
        let document = document::open(&inspection, &overview, preview.map(|()| hint.as_slice()))?;
        let private_result = encode_open_document(overview.clone(), document)?;
        if private_result.len() as u64 > job.result_policy.payload_bytes {
            return Err(AdapterFailure::new("resultTooLarge", "paimon-document"));
        }
        // All discovery and Required observations must agree after encoding
        // and before the one atomic covered Session publication.
        let source = capture.finish(&mut || context.authorize_read_attempt())?;
        let session = PaimonSession {
            source_reference: authority.source_reference().to_owned(),
            source,
            inspection,
            overview,
            rows,
            #[cfg(feature = "test-support")]
            private_pk_after_file_eof: self.private_pk_after_file_eof.as_ref().map(Arc::downgrade),
        };
        let audit = session.retained_audit()?;
        let semantic = audit
            .retained_bytes
            .checked_sub(session.source.retained_audit().retained_bytes)
            .ok_or_else(|| budget_failure("retention", "Final semantic accounting overflowed."))?;
        runtime
            .reserve(ResourceDelta::default().retained_bytes(semantic))
            .map_err(capture_failure)?
            .commit()
            .map_err(capture_failure)?;
        let publication = self
            .sessions
            .prepare_covered(&runtime, &id, owner, audit, job.read_policy, session)
            .map_err(publication_failure)?;
        let audit = publication.retained_audit(publication.session().retained_audit()?)?;
        #[cfg(feature = "test-support")]
        if let Some(observer) = &self.before_final_fence {
            observer();
        }
        // Preparation constructs the retained bookkeeping after finish().
        // Recheck the fixed Required inputs after that work, at the final
        // publication fence; Job authorization alone is not a member witness.
        publication
            .session()
            .source
            .verify(&runtime, &mut || context.authorize_read_attempt())?;
        drop(document_working);
        drop(semantic_working);
        runtime.seal(audit).map_err(capture_failure)?;
        runtime.check_live().map_err(capture_failure)?;
        context.admit_read_completion()?;
        self.sessions.publish_covered(publication)?;
        context.report_timing(WorkerTimingStage::OpenDocument, document_started.elapsed());
        context.report_progress("publish", 1, Some(1));
        Ok(AdapterResult {
            private_result: private_result.into(),
            published_session_id: Some(id),
            query_run: None,
            generation_result: None,
        })
    }

    fn query(
        &self,
        session_id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        // Borrowed by the actual Worker after its typed pool/account check.
        // Validate only ordinary Query here; Local Preview has its own actual
        // handle/context witness and calls bind_with_planning directly.
        let witness = request
            .query_job
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("queryAccountInvalid", "paimon-query"))?;
        witness.validate(request.task_context, &request.context)?;
        if witness.session_id() != session_id || witness.window_id() != request.window_id {
            return Err(AdapterFailure::new("sessionOwnerMismatch", "paimon-query"));
        }
        let session = self
            .sessions
            .owned(session_id, Some(&request.window_id), "paimon-query")?;
        let authority = request
            .source
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "paimon-query"))?;
        if authority.is_remote()
            || authority.local_form() != Some(AdapterLocalSourceForm::TableRoot)
            || authority.source_reference() != session.source_reference
        {
            return Err(AdapterFailure::new("sessionSourceMismatch", "paimon-query"));
        }
        session.source.bind_current_source(authority)?;
        // bind admits P from the runtime's exact Task, audits the held recipe,
        // and verifies Required members before any physical range read.
        append_read::bind(session, request)
    }

    fn page(&self, projection: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        let own: PaimonPageRequest = request(&projection.private_request, "paimon-page")?;
        if own.field.as_ref().is_some_and(|field| field.len() > 64) {
            return Err(AdapterFailure::new("invalidRequest", "paimon-field"));
        }
        let session = self.sessions.get(&projection.session_id, "paimon-page")?;
        let bytes = if own.outline {
            let (nodes, more) = document::outline(&session.inspection, &own)?;
            encode_outline_children(nodes, more)?
        } else {
            let hint = append_preview::columns_hint(&session.rows, &session.inspection);
            encode_document_page(document::project(
                &session.inspection,
                &session.overview,
                &own,
                append_preview::withheld(&session.rows, &session.inspection)
                    .map(|()| hint.as_slice()),
                &|entry| footer::navigation(&session, entry),
                append_preview::file_rows(&session.rows, &session.inspection),
            )?)?
        };
        Ok(result(bytes))
    }
}
impl PluginSessions for PaimonAdapter {
    fn release_session(&self, session_id: &str) {
        self.sessions.release_session(session_id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.sessions.release_owner(owner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_does_not_accept_a_webview_path_or_snapshot_selection() {
        assert!(request::<PaimonOpenRequest>(b"{}", "open").is_ok());
        for input in [
            b"[]".as_slice(),
            b"null",
            br#"{"path":"/tmp/table"}"#,
            br#"{"snapshot":1}"#,
            b"{} {}",
        ] {
            assert_eq!(
                request::<PaimonOpenRequest>(input, "open")
                    .unwrap_err()
                    .code,
                "privateSchemaMismatch"
            );
        }
    }

    #[test]
    fn retained_overview_audit_counts_owned_capacity_and_the_stated_query_tables() {
        let mut overview = DocumentOverviewV1 {
            session_id: String::with_capacity(64),
            source_name: "fixture".into(),
            source_path: "/tmp/fixture".into(),
            source_revision: "revision".into(),
            file_size: None,
            modified_at: None,
            warnings: caveats(None, Some(1)),
            query_columns: Vec::new(),
            query_tables: Vec::new(),
            query_catalog: None,
        };
        let before = overview_retained_bytes(&overview).unwrap();
        overview.source_path.reserve(1024);
        assert!(overview_retained_bytes(&overview).unwrap() >= before + 1024);
        let path_grown = overview_retained_bytes(&overview).unwrap();
        let mut column = String::with_capacity(96);
        column.push_str("quoted column");
        overview.query_columns = Vec::with_capacity(7);
        overview.query_columns.push(column);
        let extra = overview.query_columns.capacity() * size_of::<String>()
            + overview.query_columns[0].capacity();
        assert_eq!(
            overview_retained_bytes(&overview),
            Some(path_grown + extra as u64)
        );
        // A stated metadata table is retained with the overview: its vector
        // slot, its name and its column names, at their capacities.
        let with_columns = overview_retained_bytes(&overview).unwrap();
        overview.query_tables = Vec::with_capacity(2);
        let mut columns = Vec::with_capacity(3);
        columns.push(String::with_capacity(40));
        columns[0].push_str("snapshot_id");
        overview
            .query_tables
            .push(prisena_model::document::DocumentQueryTableV1 {
                name: String::from("snapshots"),
                columns,
            });
        let table = &overview.query_tables[0];
        let stated = 2 * size_of::<prisena_model::document::DocumentQueryTableV1>()
            + table.name.capacity()
            + table.columns.capacity() * size_of::<String>()
            + table.columns[0].capacity();
        assert_eq!(
            overview_retained_bytes(&overview),
            Some(with_columns + stated as u64)
        );
        overview.query_tables = Vec::new();
        overview.query_columns.clear();
        assert!(overview_retained_bytes(&overview).is_some());
        overview.query_catalog = Some(prisena_model::document::DocumentQueryCatalogV1 {
            tables: vec![prisena_model::document::DocumentQueryCatalogTableV1 {
                relation: prisena_model::document::QueryRelationV1 {
                    schema: "public".into(),
                    table: "unadmitted".into(),
                },
                columns: Vec::new(),
            }],
            default_table: None,
        });
        assert!(overview_retained_bytes(&overview).is_none());
    }
}
