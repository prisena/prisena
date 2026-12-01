//! Bounded local Delta metadata through the generic plugin path.
use std::mem::size_of;
use std::sync::Arc;
use std::time::Instant;

use prisena_capture::{
    CaptureFailure, CaptureLimits, CaptureRuntime, ResourceDelta, RetainedAudit,
};
#[cfg(test)]
use prisena_delta::DeltaListingLimits;
use prisena_delta::{
    DeltaError, DeltaInspection, DeltaJsonError, DeltaOpenBudget, DeltaPhysicalFailure,
};
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{OperationDiagnosticV1, OperationFailureStage};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterLocalSourceForm, AdapterResult, JobExecutionContext,
    RetainedProjectionRequest, WorkerTimingStage,
};
use prisena_model::document::DocumentOverviewV1;
use prisena_parquet_admission::FooterError;
use prisena_plugin_sdk::document_support::{
    decode_bytes_request, encode_document_page, encode_open_document, encode_outline_children,
    withheld_caveat,
};
use prisena_plugin_sdk::local_table::{FrozenTableInput, TableInputCapture, TableInputLimits};
use prisena_plugin_sdk::plugin::PluginSessions;
use prisena_plugin_sdk::plugin_support::decode;
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::{CoveredSession, CoveredSessionError, SessionStore};
use serde::Deserialize;

use declaration::DeltaFunctions;
mod checked_rows;
#[path = "declaration.generated.rs"]
mod declaration;
mod document;
mod document_actions;
mod document_projection;
mod document_rows;
mod input;
mod log_version;
#[cfg(feature = "test-support")]
pub mod logical_component_fixture;
mod metadata_tables;
mod row_source;
pub use declaration::{MANIFEST, create};

const MIB: u64 = 1024 * 1024;
const SEMANTIC_WORKING: u64 = 64 * MIB;
const TRANSIENT_WORKING: u64 = 8 * MIB;
const RETAINED_CEILING: u64 = 64 * MIB;
/// The lead of the caveat that says why rows are refused (D19).
const WITHHELD: &str = "Preview and Query are unavailable";

/// What the Open could not settle, one plain sentence each (D19): why
/// Preview and Query are unavailable first, when they are, then the Version
/// the Session stays at.
fn caveats(refusal: Option<&str>, version: u64) -> Vec<String> {
    refusal
        .map(|reason| withheld_caveat(WITHHELD, reason))
        .into_iter()
        .chain([format!(
            "Frozen at Version {version}; later commits need a new Open."
        )])
        .collect()
}

pub(crate) struct DeltaAdapter {
    sessions: SessionStore<CoveredSession<DeltaSession>>,
    row_source_policy: row_source::RowSourcePolicy,
    #[cfg(feature = "test-support")]
    footer_observer: Option<FooterReadObserver>,
    #[cfg(feature = "test-support")]
    checked_query_override: Option<checked_rows::checked_query_binding::CheckedQueryPolicy>,
    #[cfg(feature = "test-support")]
    checked_batch_hook: Option<Arc<dyn Fn() + Send + Sync>>,
    #[cfg(feature = "test-support")]
    row_source_observer: Option<RowSourceProbeObserver>,
    #[cfg(feature = "test-support")]
    logical_fixture_inbox: Option<logical_component_fixture::FixtureInbox>,
}
struct DeltaSession {
    source_reference: String,
    source_revision: String,
    query_revision: String,
    source: FrozenTableInput,
    inspection: DeltaInspection,
    row_sources: row_source::RowSources,
}
impl DeltaSession {
    fn retained_audit(&self) -> Result<RetainedAudit, AdapterFailure> {
        let mut audit = self.source.retained_audit();
        let query_revision_bytes = self
            .source_revision
            .capacity()
            .checked_add(self.query_revision.capacity())
            .and_then(|bytes| u64::try_from(bytes).ok())
            .ok_or_else(|| {
                budget_failure(
                    "session-retention",
                    "Delta query provenance retention overflowed.",
                )
            })?;
        let semantic = self.inspection.semantic_retained_allowance().map_err(|_| {
            budget_failure(
                "semantic-retention",
                "Delta final semantic retention allowance overflowed.",
            )
        })?;
        let row_bytes = self.row_sources.retained_dynamic_bytes()?;
        let shell = size_of::<Self>()
            .checked_sub(size_of::<FrozenTableInput>() + size_of::<DeltaInspection>())
            .ok_or_else(|| {
                budget_failure(
                    "session-retention",
                    "Delta Session storage accounting overflowed.",
                )
            })?;
        audit.retained_bytes = audit
            .retained_bytes
            .checked_add(semantic)
            .and_then(|bytes| bytes.checked_add(shell as u64))
            .and_then(|bytes| bytes.checked_add(self.source_reference.capacity() as u64))
            .and_then(|bytes| bytes.checked_add(query_revision_bytes))
            .and_then(|bytes| bytes.checked_add(row_bytes))
            .ok_or_else(|| {
                budget_failure(
                    "session-retention",
                    "Delta Session storage accounting overflowed.",
                )
            })?;
        Ok(audit)
    }
}
impl DeltaAdapter {
    fn new(admission: Arc<SessionAdmission>) -> Self {
        checked_rows::prepare_fixed_constructor_bootstrap();
        Self {
            sessions: SessionStore::new(admission),
            row_source_policy: row_source::RowSourcePolicy::LOCAL_ROWS,
            #[cfg(feature = "test-support")]
            footer_observer: None,
            #[cfg(feature = "test-support")]
            checked_query_override: None,
            #[cfg(feature = "test-support")]
            checked_batch_hook: None,
            #[cfg(feature = "test-support")]
            row_source_observer: None,
            #[cfg(feature = "test-support")]
            logical_fixture_inbox: None,
        }
    }
}

/// Caller-owned observation after the real checked footer has been prepared.
/// It receives copied read counters only, no source/FD/Task/P/value authority.
#[cfg(feature = "test-support")]
pub type FooterReadObserver = Arc<
    dyn Fn(
            prisena_plugin_sdk::local_table::query_reads::QueryReadSnapshot,
        ) -> Result<(), AdapterFailure>
        + Send
        + Sync,
>;

/// Same local ordinary policy and implementation, with one explicit test-only
/// observation before the real final fence. The normal generated factory has
/// None; this observer cannot replace source reads, Task or funding.
#[cfg(feature = "test-support")]
pub fn create_footer_observer_probe(
    admission: Arc<SessionAdmission>,
    observer: FooterReadObserver,
) -> Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter> {
    let mut adapter = DeltaAdapter::new(admission);
    adapter.footer_observer = Some(observer);
    Arc::new(declaration::DeltaPlugin(adapter))
}

/// Caller-paid observer storage used only by explicit submitted-Job probes.
#[cfg(feature = "test-support")]
pub type RowSourceProbeObserver = Arc<dyn Fn(usize) -> Result<(), AdapterFailure> + Send + Sync>;

/// Real native Open strategy for submitted TableRoot unit probes. The normal
/// generated factory stays metadata-only until the declaration admits rows.
#[cfg(feature = "test-support")]
pub fn create_strict_row_source_probe(
    admission: Arc<SessionAdmission>,
) -> Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter> {
    create_strict_row_source_probe_with_observer(admission, None)
}

/// Caller-owned test observation after each real held data descriptor. It
/// creates no Job/source authority, and is never retained by a Session.
#[cfg(feature = "test-support")]
pub fn create_strict_row_source_probe_with_observer(
    admission: Arc<SessionAdmission>,
    observer: Option<RowSourceProbeObserver>,
) -> Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter> {
    let mut adapter = DeltaAdapter::new(admission);
    adapter.row_source_policy = row_source::RowSourcePolicy::STRICT_CANDIDATE;
    adapter.row_source_observer = observer;
    Arc::new(declaration::DeltaPlugin(adapter))
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenRequest {}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WindowRequest {
    #[serde(default)]
    offset: u32,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FilesRequest {
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    file: Option<u32>,
    #[serde(default)]
    outline: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum RawSection {
    Schema,
    Log,
    Stats,
}
impl RawSection {
    fn name(&self) -> &'static str {
        match self {
            Self::Schema => "schema",
            Self::Log => "log",
            Self::Stats => "stats",
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawRequest {
    section: RawSection,
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    file: Option<u32>,
    #[serde(default)]
    version: Option<log_version::LogVersion>,
}
fn request<T: for<'de> Deserialize<'de>>(bytes: &[u8], subject: &str) -> Result<T, AdapterFailure> {
    if bytes
        .iter()
        .find(|byte| !matches!(byte, b' ' | b'\r' | b'\n' | b'\t'))
        != Some(&b'{')
    {
        return Err(AdapterFailure::new("privateSchemaMismatch", subject)
            .with_static_developer_detail("Delta operation requests must be JSON objects"));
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
fn diagnostic(code: &str, subject: &str, message: &str) -> AdapterFailure {
    AdapterFailure::new(code, subject).with_diagnostic(OperationDiagnosticV1::public_message(
        OperationFailureStage::Execution,
        message,
    ))
}
#[track_caller]
fn budget_failure(subject: &str, message: &str) -> AdapterFailure {
    diagnostic("deltaBudgetExceeded", subject, message)
}
fn capture_failure(error: CaptureFailure) -> AdapterFailure {
    match error {
        CaptureFailure::Canceled => AdapterFailure::canceled(),
        CaptureFailure::DeadlineExceeded { .. } => {
            AdapterFailure::new("openDeadlineExceeded", "delta")
        }
        error => budget_failure(
            "capture",
            &format!("Delta bounded capture could not complete: {error}"),
        ),
    }
}
fn publication_failure(error: CoveredSessionError) -> AdapterFailure {
    match error {
        CoveredSessionError::Capture(error) => capture_failure(error),
        CoveredSessionError::Admission(error) => error,
    }
}

fn leaf_failure(error: DeltaError<input::InputError>) -> AdapterFailure {
    let error = match error.into_input_error() {
        Ok(input) => return input.0,
        Err(error) => error,
    };
    let (code, subject, message) = match &error {
        DeltaError::Limit { .. } | DeltaError::InvalidBudget | DeltaError::Allocation => {
            ("deltaBudgetExceeded", "metadata", error.to_string())
        }
        DeltaError::Json { scope, error } => {
            let code = match error {
                DeltaJsonError::Limit { .. }
                | DeltaJsonError::Allocation { .. }
                | DeltaJsonError::UnsupportedDepthLimit { .. } => "deltaBudgetExceeded",
                _ => "deltaInvalidMetadata",
            };
            (code, *scope, error.to_string())
        }
        DeltaError::SourceChanged => {
            return AdapterFailure::new("sourceChanged", "revision").with_static_developer_detail(
                "The captured Delta metadata length differs from the recorded member size",
            );
        }
        DeltaError::CheckpointRequired { .. } => {
            ("deltaUnsupported", "checkpoint", error.to_string())
        }
        DeltaError::CheckpointPhysical { kind, .. } => {
            let code = match kind {
                DeltaPhysicalFailure::Limit => "deltaBudgetExceeded",
                DeltaPhysicalFailure::Unsupported => "deltaUnsupported",
                DeltaPhysicalFailure::Invalid => "deltaInvalidMetadata",
            };
            (code, "checkpoint-physical", error.to_string())
        }
        DeltaError::CheckpointFooter(footer) => {
            let code = match footer {
                FooterError::InvalidPolicy { .. } | FooterError::Limit { .. } => {
                    "deltaBudgetExceeded"
                }
                FooterError::Syntax { .. } => "deltaInvalidMetadata",
                FooterError::Interrupted(never) => match *never {},
            };
            (code, "checkpoint-footer", error.to_string())
        }
        DeltaError::UnsupportedAction { .. } => (
            "deltaUnsupported",
            "action",
            "Delta log contains an action not admitted by this metadata-only slice.".into(),
        ),
        _ => ("deltaInvalidMetadata", "metadata", error.to_string()),
    };
    diagnostic(code, subject, &message)
}

impl DeltaFunctions for DeltaAdapter {
    fn query(
        &self,
        id: &str,
        request: prisena_plugin_sdk::adapter::QueryTableRequest<'_>,
    ) -> Result<prisena_plugin_sdk::adapter::QueryTable, AdapterFailure> {
        // Declaration and the real held source closure must both admit rows.
        // This is the original ordinary Query binder, with its actual Job/P/C.
        if !self.row_source_policy.requested() {
            return Err(AdapterFailure::new("unsupported", "query"));
        }
        let policy = checked_rows::checked_query_binding::CheckedQueryPolicy::LOCAL_V1;
        #[cfg(feature = "test-support")]
        let policy = self.checked_query_override.unwrap_or(policy);
        #[cfg(feature = "test-support")]
        let after_checked_batch = self.checked_batch_hook.clone();
        checked_rows::checked_query_binding::bind(
            self,
            id,
            request,
            policy,
            #[cfg(feature = "test-support")]
            after_checked_batch,
        )
    }

    fn local_live_read_profile(
        &self,
        operation_key: &str,
    ) -> Option<prisena_plugin_sdk::adapter::LocalLiveReadProfile> {
        if !self.row_source_policy.requested() {
            return None;
        }
        match operation_key {
            "delta.preview.v1" | "delta.physical.v1" => checked_rows::preview::profile(),
            _ => None,
        }
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: prisena_plugin_sdk::adapter::LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        match job.operation_key.as_str() {
            "delta.physical.v1" => {
                checked_rows::footer_inspection::execute(self, job, context, actual)
            }
            "delta.preview.v1" => checked_rows::preview::execute(self, job, context, actual),
            _ => Err(AdapterFailure::new(
                "unsupportedOperation",
                "delta-local-read",
            )),
        }
    }
    fn physical(
        &self,
        _job: AdapterJob,
        _context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        Err(AdapterFailure::new(
            "localExecutionRequired",
            "delta-physical-footer",
        ))
    }
    fn preview(
        &self,
        _job: AdapterJob,
        _context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        // Only the runtime's compiled local callback supplies an actual Task,
        // account and typed result receiver. There is no alternate executor.
        Err(AdapterFailure::new(
            "localExecutionRequired",
            "delta-preview",
        ))
    }
    fn open(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let _: OpenRequest = request(&job.private_request, "delta-open")?;
        let source_started = Instant::now();
        let authority = job
            .source
            .as_ref()
            .filter(|source| {
                !source.is_remote()
                    && source.local_form() == Some(AdapterLocalSourceForm::TableRoot)
            })
            .ok_or_else(|| AdapterFailure::new("unsupportedSource", "delta-local-table-root"))?;
        let root = authority
            .local_table_root_path()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "table-root"))?;
        #[cfg(feature = "test-support")]
        if let Some(inbox) = &self.logical_fixture_inbox {
            inbox.accepts_root(root)?;
        }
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
            return Err(AdapterFailure::new("sessionRetentionLimit", "delta"));
        }
        let deadline_millis = job
            .read_policy
            .open_deadline_seconds
            .checked_mul(1000)
            .filter(|millis| *millis > 0)
            .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "deadline"))?;
        let budget = DeltaOpenBudget {
            max_retained_bytes: retained_limit,
            ..DeltaOpenBudget::default()
        };
        let raw_entries = budget
            .max_log_entries
            .checked_add(2)
            .ok_or_else(|| budget_failure("log-entries", "Delta listing allowance overflowed."))?;
        // Metadata retains its original 128-member cap. The same capture can
        // additionally hold at most 16 active data +16 external DV members.
        let max_members = budget
            .max_metadata_members
            .checked_add(self.row_source_policy.max_row_members())
            .ok_or_else(|| budget_failure("source-members", "Delta member bound overflowed."))?;
        if input::NativeInput::working_allowance(&budget)? > TRANSIENT_WORKING {
            return Err(budget_failure(
                "native-input-storage",
                "Delta native input storage exceeds its transient allowance.",
            ));
        }
        let mut limits = TableInputLimits {
            max_metadata_file_bytes: budget.max_commit_bytes as u64,
            max_metadata_bytes: budget.max_source_bytes,
            max_listings: 1,
            max_raw_entries: raw_entries,
            max_members,
            max_descriptors: max_members + 5,
            ..TableInputLimits::default()
        };
        limits.directory.raw_entries = raw_entries;
        limits.directory.name_bytes = budget.max_name_bytes;
        let capture_runtime = CaptureRuntime::new(
            "delta-replay-input-v1",
            CaptureLimits {
                retained_bytes: retained_limit,
                accounted_high_water_bytes: retained_limit + SEMANTIC_WORKING + TRANSIENT_WORKING,
                metadata_source_read_bytes: budget.max_source_bytes,
                witnessed_subjects: (raw_entries + max_members) as u64,
                provider_paths: (raw_entries + max_members) as u64,
                opaque_handles: limits.max_descriptors as u64,
                deadline_millis,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .map_err(capture_failure)?;
        context.authorize_read_attempt()?;
        let capture = TableInputCapture::new(authority.clone(), capture_runtime.clone(), limits)?;
        let semantic_working = capture_runtime
            .reserve(ResourceDelta::default().working_bytes(SEMANTIC_WORKING))
            .map_err(capture_failure)?;
        let mut input = input::NativeInput::new(
            capture,
            &context,
            &capture_runtime,
            root,
            &budget,
            max_members,
        )?;
        context.report_timing(WorkerTimingStage::OpenSource, source_started.elapsed());
        context.report_progress("capture", 0, None);
        let read_started = Instant::now();
        let inspection = prisena_delta::inspect_with_checkpoint_replay(&mut input, &budget)
            .map_err(leaf_failure)?;
        context.admit_read_completion()?;
        let row_sources =
            input.bind_candidate_rows(&inspection, self.row_source_policy, |_completed| {
                #[cfg(feature = "test-support")]
                if let Some(observer) = &self.row_source_observer {
                    observer(_completed)?;
                }
                Ok(())
            })?;
        context.admit_read_completion()?;
        context.report_timing(WorkerTimingStage::OpenRead, read_started.elapsed());
        let document_started = Instant::now();
        let (source_revision, capture) = input.into_capture(&inspection, &row_sources)?;
        let document_working = capture_runtime
            .reserve(ResourceDelta::default().working_bytes(TRANSIENT_WORKING))
            .map_err(capture_failure)?;
        let id = format!("session-{}", job.job_id);
        let mut overview = DocumentOverviewV1 {
            session_id: id.clone(),
            source_name: root
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Delta table".into()),
            source_path: root.display().to_string(),
            source_revision,
            file_size: None,
            modified_at: None,
            warnings: caveats(row_sources.refusal(), inspection.version),
            query_columns: Vec::new(),
            query_tables: Vec::new(),
            query_catalog: None,
        };
        // The P7 guard precedes the model: it covers new navigation and drops
        // only after the complete model, including every error-unwind path.
        let mut action_model = document_projection::Model::for_open(&capture_runtime)?;
        let mut document = document::open(&inspection, &overview);
        document_actions::append_open(&inspection, &mut document, &mut action_model)?;
        let row_document_working = document_rows::install(
            &inspection,
            &row_sources,
            &mut overview,
            &mut document,
            &capture_runtime,
            self.row_source_policy.normal_profile(),
        )?;
        let private_result = encode_open_document(overview.clone(), document)?;
        drop(action_model);
        let source_revision = {
            let mut overview = overview;
            std::mem::take(&mut overview.source_revision)
        };
        if private_result.len() as u64 > job.result_policy.payload_bytes {
            return Err(AdapterFailure::new("resultTooLarge", "delta-document"));
        }
        let private_result = document_rows::receive(private_result, &context)?;
        // Encode retained evidence first; ALL discovery and required inputs must
        // still agree at the final native fence before any Session can publish.
        let source = capture.finish(&mut || context.authorize_read_attempt())?;
        let query_revision = prisena_plugin_sdk::plugin_support::query_revision(&source_revision);
        let session = DeltaSession {
            source_reference: authority.source_reference().to_owned(),
            source_revision,
            query_revision,
            source,
            inspection,
            row_sources,
        };
        let audit = session.retained_audit()?;
        let source_audit = session.source.retained_audit();
        let prepaid_rows = session.row_sources.retained_dynamic_bytes()?;
        let semantic = audit
            .retained_bytes
            .checked_sub(source_audit.retained_bytes)
            .and_then(|bytes| bytes.checked_sub(prepaid_rows))
            .ok_or_else(|| {
                budget_failure("retention", "Delta final arena allowance overflowed.")
            })?;
        capture_runtime
            .reserve(ResourceDelta::default().retained_bytes(semantic))
            .map_err(capture_failure)?
            .commit()
            .map_err(capture_failure)?;
        // Prepare all new Session-owned keys/token and the one covered Arc
        // under this original Open account, before its independent final seal.
        // This makes exactly one process admission; publication only moves it.
        let publication = self
            .sessions
            .prepare_covered(
                &capture_runtime,
                &id,
                owner,
                audit,
                job.read_policy,
                session,
            )
            .map_err(publication_failure)?;
        let audit = publication.retained_audit(publication.session().retained_audit()?)?;
        drop(row_document_working);
        drop(document_working);
        drop(semantic_working);
        capture_runtime.seal(audit).map_err(capture_failure)?;
        capture_runtime.check_live().map_err(capture_failure)?;
        context.admit_read_completion()?;
        self.sessions.publish_covered(publication)?;
        #[cfg(feature = "test-support")]
        if let Some(inbox) = &self.logical_fixture_inbox {
            let retained = self
                .sessions
                .get(&id, "logical-held-fixture")
                .and_then(|held| inbox.record(held));
            if let Err(error) = retained {
                self.sessions.release_session(&id);
                return Err(error);
            }
        }
        context.report_timing(WorkerTimingStage::OpenDocument, document_started.elapsed());
        context.report_progress("publish", 1, Some(1));
        Ok(AdapterResult {
            private_result,
            published_session_id: Some(id),
            query_run: None,
            generation_result: None,
        })
    }
    fn actions(
        &self,
        projection: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let own: document_actions::ActionsRequest =
            request(&projection.private_request, "delta-actions")?;
        let session = self.sessions.get(&projection.session_id, "delta-actions")?;
        let memory = projection
            .memory
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("unsupported", "delta-projection-memory"))?;
        let mut model = document_projection::Model::for_retained(memory)?;
        let page = document_actions::actions(&session.inspection, own, &mut model)?;
        Ok(AdapterResult {
            private_result: model.encode(page)?,
            published_session_id: None,
            query_run: None,
            generation_result: None,
        })
    }
    fn cdf(&self, projection: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        let own: document_actions::CdfRequest = request(&projection.private_request, "delta-cdf")?;
        let session = self.sessions.get(&projection.session_id, "delta-cdf")?;
        let memory = projection
            .memory
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("unsupported", "delta-projection-memory"))?;
        let mut model = document_projection::Model::for_retained(memory)?;
        let page = document_actions::cdf(&session.inspection, own, &mut model)?;
        Ok(AdapterResult {
            private_result: model.encode(page)?,
            published_session_id: None,
            query_run: None,
            generation_result: None,
        })
    }
    fn schema(
        &self,
        projection: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let own: WindowRequest = request(&projection.private_request, "delta-schema")?;
        let session = self.sessions.get(&projection.session_id, "delta-schema")?;
        Ok(result(encode_document_page(document::schema(
            &session.inspection,
            own.offset,
        )?)?))
    }
    fn history(
        &self,
        projection: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let own: WindowRequest = request(&projection.private_request, "delta-history")?;
        let session = self.sessions.get(&projection.session_id, "delta-history")?;
        Ok(result(encode_document_page(document::history(
            &session.inspection,
            own.offset,
        )?)?))
    }
    fn metadata(
        &self,
        projection: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let own: WindowRequest = request(&projection.private_request, "delta-metadata")?;
        let session = self
            .sessions
            .get(&projection.session_id, "delta-metadata")?;
        Ok(result(encode_document_page(document::metadata(
            &session.inspection,
            own.offset,
        )?)?))
    }
    fn files(
        &self,
        projection: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let own: FilesRequest = request(&projection.private_request, "delta-files")?;
        let session = self.sessions.get(&projection.session_id, "delta-files")?;
        if own.outline {
            if own.file.is_some() {
                return Err(AdapterFailure::new("invalidRequest", "delta-files"));
            }
            let (nodes, more) = document::file_outline(&session.inspection, own.offset)?;
            return Ok(result(encode_outline_children(nodes, more)?));
        }
        // A file the Open holds for rows opens its footer, as the landing
        // page's held file does (D21).
        let held = |active: usize| -> Option<prisena_model::document::Value> {
            let row_source::RowSources::Bound(bound) = &session.row_sources else {
                return None;
            };
            (self.row_source_policy.normal_profile()
                && bound.adds.iter().any(|add| add.active_index == active))
            .then_some(())?;
            checked_rows::footer_inspection::navigation(
                u32::try_from(active).ok()?,
                &session.source_revision,
            )
            .ok()
        };
        let page = match own.file {
            Some(file) if own.offset == 0 => document::file(&session.inspection, file, &held)?,
            Some(_) => return Err(AdapterFailure::new("invalidRequest", "delta-file")),
            None => document::files(&session.inspection, own.offset, &held)?,
        };
        Ok(result(encode_document_page(page)?))
    }
    fn raw(&self, projection: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        let own: RawRequest = request(&projection.private_request, "delta-raw")?;
        let session = self.sessions.get(&projection.session_id, "delta-raw")?;
        Ok(result(encode_document_page(document::raw(
            &session.inspection,
            own.section.name(),
            own.offset,
            own.file,
            own.version.map(log_version::LogVersion::get),
        )?)?))
    }
    fn checkpoint(
        &self,
        projection: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let own: document::CheckpointRequest =
            request(&projection.private_request, "delta-checkpoint")?;
        let session = self
            .sessions
            .get(&projection.session_id, "delta-checkpoint")?;
        Ok(result(encode_document_page(document::checkpoint(
            &session.inspection,
            own,
        )?)?))
    }
    fn state(
        &self,
        projection: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let own: document::StateRequest = request(&projection.private_request, "delta-state")?;
        let session = self.sessions.get(&projection.session_id, "delta-state")?;
        Ok(result(encode_document_page(document::state(
            &session.inspection,
            own,
        )?)?))
    }
    fn value(
        &self,
        projection: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let own: document::ValueRequest = request(&projection.private_request, "delta-value")?;
        let session = self.sessions.get(&projection.session_id, "delta-value")?;
        Ok(result(encode_document_page(document::value(
            &session.inspection,
            own,
        )?)?))
    }
    fn bytes(
        &self,
        projection: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let (own, window) = decode_bytes_request::<document::BytesRequest>(
            &projection.private_request,
            "delta-bytes",
        )?;
        let session = self.sessions.get(&projection.session_id, "delta-bytes")?;
        Ok(result(document::bytes(&session.inspection, own, window)?))
    }
}
impl PluginSessions for DeltaAdapter {
    fn release_session(&self, session_id: &str) {
        self.sessions.release_session(session_id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.sessions.release_owner(owner);
    }
}

#[cfg(test)]
mod tests;
