//! Normal selected local metadata: finite Complete current-Snapshot capture
//! with labelled JSON compatibility. Source implementation is unverified;
//! the candidate normal Query/Preview uses its same original captured closure.
//! Full native/source/ABI qualification is still required before adoption.
use std::mem::size_of;
use std::sync::Arc;

use prisena_capture::{
    CaptureFailure, CaptureLimits, CaptureRuntime, ResourceDelta, RetainedAudit,
};
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{OperationDiagnosticV1, OperationFailureStage};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterLocalSourceForm, AdapterResult, JobExecutionContext,
    RetainedProjectionRequest,
};
#[cfg(test)]
use prisena_iceberg::IcebergError;
use prisena_iceberg::IcebergInspection;
use prisena_model::document::DocumentOverviewV1;
use prisena_plugin_sdk::document_support::{encode_document_page, encode_open_document};
use prisena_plugin_sdk::local_context::LocalContextOriginError;
use prisena_plugin_sdk::local_table::{FrozenTableInput, TableInputLimits, TableMemberId};
use prisena_plugin_sdk::plugin::PluginSessions;
use prisena_plugin_sdk::plugin_support::decode;
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::{CoveredSession, CoveredSessionError, SessionStore};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use declaration::IcebergFunctions;
#[cfg(feature = "test-support")]
pub mod capture_probe;
#[path = "declaration.generated.rs"]
mod declaration;
mod document;
pub mod document_complete;
mod footer_inspection;
pub mod local_reference;
mod metadata_adapter;
pub mod ocf_import;
pub mod official_quote;
mod ordinary_preview;
mod ordinary_rows;
mod projection_request;
pub mod row_runtime;
mod schema_cache;
pub mod snapshot_capture;
pub mod source_control;
pub use declaration::{MANIFEST, create};

const MIB: u64 = 1024 * 1024;
const RETAINED_CEILING: u64 = 16 * MIB;
const WORKING_CEILING: u64 = 32 * MIB;
const WARNING: &str = "JSON metadata only: the exact selected file is frozen. Manifest lists, manifests, data and delete files are not read. Snapshot declarations do not prove active files, row counts or complete Snapshot semantics. Preview and Query are not admitted.";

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

pub(crate) struct IcebergAdapter {
    sessions: SessionStore<CoveredSession<IcebergSession>>,
    complete_sessions: SessionStore<CoveredSession<snapshot_capture::RetainedSnapshot>>,
    #[cfg(feature = "test-support")]
    probe: Option<Arc<IcebergOpenProbe>>,
}
struct IcebergSession {
    source: FrozenTableInput,
    metadata_member: TableMemberId,
    inspection: IcebergInspection,
}
impl IcebergSession {
    fn retained_audit(&self) -> Result<RetainedAudit, AdapterFailure> {
        let mut audit = self.source.retained_audit();
        let shell =
            size_of::<Self>() - size_of::<FrozenTableInput>() - size_of::<IcebergInspection>();
        let semantic = self
            .inspection
            .semantic_retained_allowance()
            .ok_or_else(|| failure("icebergBudgetExceeded", "Semantic retention overflowed"))?;
        audit.retained_bytes = audit
            .retained_bytes
            .checked_add(semantic)
            .and_then(|bytes| bytes.checked_add(shell as u64))
            .ok_or_else(|| failure("icebergBudgetExceeded", "Session retention overflowed"))?;
        Ok(audit)
    }
    fn raw(&self) -> Result<&[u8], AdapterFailure> {
        self.source
            .metadata_bytes(self.metadata_member)
            .map(AsRef::as_ref)
    }
}
impl IcebergAdapter {
    #[cfg(feature = "test-support")]
    fn before_final_verification(
        &self,
        policy: prisena_format_worker_runtime::AdapterReadPolicy,
    ) -> Result<(), AdapterFailure> {
        if let Some(probe) = &self.probe {
            let action = probe
                .before_verify
                .lock()
                .map_err(|_| AdapterFailure::new("testProbeState", "iceberg"))?
                .take();
            if let Some(action) = action {
                action(policy)?;
            }
        }
        Ok(())
    }
    fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: SessionStore::new(admission.clone()),
            complete_sessions: SessionStore::new(admission),
            #[cfg(feature = "test-support")]
            probe: None,
        }
    }
}

/// Caller-owned probe storage, never a production request/source constructor.
/// The normal generated factory always leaves this observer uninstalled.
#[cfg(feature = "test-support")]
type BeforeFinalVerification = Box<
    dyn FnOnce(prisena_format_worker_runtime::AdapterReadPolicy) -> Result<(), AdapterFailure>
        + Send,
>;
#[cfg(feature = "test-support")]
type AfterNativeSessionRelease = Box<dyn FnOnce() + Send>;
#[cfg(feature = "test-support")]
#[derive(Default)]
pub struct IcebergOpenProbe {
    before_verify: std::sync::Mutex<Option<BeforeFinalVerification>>,
    held: std::sync::Mutex<Option<Arc<CoveredSession<IcebergSession>>>>,
    after_release: std::sync::Mutex<Option<AfterNativeSessionRelease>>,
}
#[cfg(feature = "test-support")]
impl IcebergOpenProbe {
    pub fn before_next_final_verification(
        &self,
        action: impl FnOnce(
            prisena_format_worker_runtime::AdapterReadPolicy,
        ) -> Result<(), AdapterFailure>
        + Send
        + 'static,
    ) {
        *self.before_verify.lock().expect("test probe lock") = Some(Box::new(action));
    }
    /// Move the actual original covered Arc; no new bill, source or payload copy.
    pub fn take_covered_lease(&self) -> Option<IcebergCoveredLease> {
        self.held
            .lock()
            .expect("test probe lock")
            .take()
            .map(|session| IcebergCoveredLease { session })
    }
    /// Observe actual native SessionStore removal, which is scheduled after
    /// both the Host's File release and the Runtime's control acknowledgement.
    /// The callback is caller-owned and cannot release or clone the Session.
    pub fn after_next_native_session_release(&self, action: impl FnOnce() + Send + 'static) {
        *self.after_release.lock().expect("test probe lock") = Some(Box::new(action));
    }
}
#[cfg(feature = "test-support")]
pub struct IcebergCoveredLease {
    session: Arc<CoveredSession<IcebergSession>>,
}
#[cfg(feature = "test-support")]
impl IcebergCoveredLease {
    pub fn captured_metadata(&self) -> Result<&[u8], AdapterFailure> {
        self.session.raw()
    }
    pub fn strong_count(&self) -> usize {
        Arc::strong_count(&self.session)
    }
}
/// Real native Open body, available only for explicit in-process Job probes.
#[cfg(feature = "test-support")]
pub fn create_open_probe(
    admission: Arc<SessionAdmission>,
    probe: Arc<IcebergOpenProbe>,
) -> Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter> {
    let mut adapter = IcebergAdapter::new(admission);
    adapter.probe = Some(probe);
    Arc::new(declaration::IcebergPlugin(adapter))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenRequest {}
fn request<T: for<'de> Deserialize<'de>>(bytes: &[u8], subject: &str) -> Result<T, AdapterFailure> {
    if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return Err(AdapterFailure::new("privateSchemaMismatch", subject)
            .with_static_developer_detail("Iceberg operation requests must be JSON objects"));
    }
    decode(bytes, subject)
}
#[track_caller]
fn failure(code: &str, reason: &str) -> AdapterFailure {
    AdapterFailure::new(code, "iceberg-metadata").with_diagnostic(
        OperationDiagnosticV1::public_message(OperationFailureStage::Execution, reason),
    )
}
fn capture_failure(error: CaptureFailure) -> AdapterFailure {
    match error {
        CaptureFailure::Canceled => AdapterFailure::canceled(),
        CaptureFailure::DeadlineExceeded { .. } => {
            AdapterFailure::new("openDeadlineExceeded", "iceberg")
        }
        error => failure(
            "icebergBudgetExceeded",
            &format!("Iceberg bounded capture failed: {error}"),
        ),
    }
}
fn publication_failure(error: CoveredSessionError) -> AdapterFailure {
    match error {
        CoveredSessionError::Capture(error) => capture_failure(error),
        CoveredSessionError::Admission(error) => error,
    }
}
#[cfg(test)]
fn leaf_failure(error: IcebergError<AdapterFailure>) -> AdapterFailure {
    match error {
        IcebergError::Interrupted(error) => error,
        IcebergError::Json(prisena_iceberg::JsonError::Interrupted(error)) => error,
        IcebergError::Unsupported(reason) => failure("icebergUnsupported", reason),
        IcebergError::Allowance => failure(
            "icebergBudgetExceeded",
            "Iceberg metadata exceeds the finite JSON storage profile",
        ),
        IcebergError::Json(
            error @ (prisena_iceberg::JsonError::Limit { .. }
            | prisena_iceberg::JsonError::Allocation { .. }
            | prisena_iceberg::JsonError::UnsupportedDepthLimit { .. }),
        ) => failure(
            "icebergBudgetExceeded",
            &format!("Iceberg JSON admission failed: {error:?}"),
        ),
        IcebergError::Invalid(reason) => failure("icebergInvalidMetadata", reason),
        IcebergError::Json(error) => failure(
            "icebergInvalidMetadata",
            &format!("Iceberg JSON admission failed: {error:?}"),
        ),
    }
}
fn result(private_result: Vec<u8>) -> AdapterResult {
    AdapterResult {
        private_result: private_result.into(),
        published_session_id: None,
        query_run: None,
        generation_result: None,
    }
}

impl IcebergFunctions for IcebergAdapter {
    fn local_live_read_profile(
        &self,
        operation_key: &str,
    ) -> Option<prisena_plugin_sdk::adapter::LocalLiveReadProfile> {
        if !matches!(operation_key, "iceberg.preview.v1" | "iceberg.physical.v1") {
            return None;
        }
        Some(prisena_plugin_sdk::adapter::LocalLiveReadProfile {
            // Aggregate enforcement ceiling for independently derived P,
            // physical-source W and shared encoding W. This is not an invoice.
            resources: prisena_format_worker_runtime::LocalExecutionResourceProfile::new(
                2 * 1024 * MIB,
                1,
            )
            .ok()?,
            execution: prisena_plugin_sdk::adapter::LocalExecutionOptions {
                executor_threads: 1,
                target_partitions: 1,
                batch_size: 8192,
                enforce_batch_size_in_joins: true,
            },
        })
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: prisena_plugin_sdk::adapter::LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        match job.operation_key.as_str() {
            "iceberg.preview.v1" => ordinary_preview::execute(self, job, context, actual),
            "iceberg.physical.v1" => footer_inspection::execute(self, job, context, actual),
            _ => Err(AdapterFailure::new("unsupported", "local-live-read")),
        }
    }
    fn physical(
        &self,
        _: AdapterJob,
        _: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        Err(AdapterFailure::new(
            "localExecutionRequired",
            "iceberg-footer",
        ))
    }
    fn preview(
        &self,
        _: AdapterJob,
        _: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        // The normal SDK dispatch invokes execute_local_live_read with the
        // actual central context. No fallback/private runtime is created here.
        Err(AdapterFailure::new(
            "localExecutionRequired",
            "iceberg-preview",
        ))
    }
    fn query(
        &self,
        session_id: &str,
        request: prisena_plugin_sdk::adapter::QueryTableRequest<'_>,
    ) -> Result<prisena_plugin_sdk::adapter::QueryTable, AdapterFailure> {
        ordinary_rows::bind(self, session_id, request, ordinary_rows::Policy::LOCAL_V1)
    }

    fn open(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let _: OpenRequest = request(&job.private_request, "iceberg-open")?;
        let authority = job.source.as_ref().filter(|s| !s.is_remote() && s.local_form() == Some(AdapterLocalSourceForm::TableRootWithMetadata))
            .ok_or_else(|| failure("unsupportedSource", "Select a local table root and an explicit contained regular metadata JSON file"))?;
        let root = authority
            .local_table_root_path()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "table-root"))?;
        let relative = authority
            .explicit_metadata_relative_path()
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .ok_or_else(|| {
                failure(
                    "unsupportedSource",
                    "The explicit selected metadata member must be a JSON file",
                )
            })?;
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
        let deadline_millis = job
            .read_policy
            .open_deadline_seconds
            .checked_mul(1000)
            .filter(|n| *n > 0)
            .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "deadline"))?;
        let runtime = CaptureRuntime::new(
            "iceberg-selected-metadata-v2",
            CaptureLimits {
                retained_bytes: retained_limit,
                accounted_high_water_bytes: retained_limit + WORKING_CEILING,
                metadata_source_read_bytes: 8 * MIB,
                witnessed_subjects: 130,
                provider_paths: 130,
                opaque_handles: 133,
                deadline_millis,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .map_err(capture_failure)?;
        context.authorize_read_attempt()?;
        let limits = TableInputLimits {
            max_metadata_file_bytes: MIB,
            max_metadata_bytes: 8 * MIB,
            max_listings: 1,
            max_members: 130,
            max_descriptors: 133,
            ..TableInputLimits::default()
        };
        let mut control =
            source_control::OriginalCaptureControl::new(runtime.clone(), context.clone());
        let capture_request = snapshot_capture::CaptureRequest {
            job: &job,
            context: context.clone(),
            input_limits: limits,
            snapshot: prisena_iceberg::snapshot_recipe::SnapshotChoice::Current,
            codec: metadata_adapter::complete_codec_policy(),
        };
        let selected = snapshot_capture::SelectedMetadata::capture(&capture_request, &mut control)?;
        let mode = metadata_adapter::mode(
            root,
            selected.capture.metadata_bytes(selected.member)?,
            &selected.inspection,
        )?;
        if mode == metadata_adapter::MetadataMode::CompleteCurrent {
            let mut result =
                self.open_complete(capture_request, context, runtime, selected, control)?;
            result.published_session_id = Some(job.job_id);
            return Ok(result);
        }
        // Explicit declaration compatibility is selected BEFORE referenced I/O.
        // No failure after Complete selection can reach this branch.
        let (capture, metadata_member, inspection, semantic_working) = selected.into_legacy();
        drop(control);
        let raw = capture.metadata_bytes(metadata_member)?;
        context.admit_read_completion()?;
        // Prepay native revision/overview and Document construction before
        // their first String or container is allocated.
        let projection_quote = document::open_working_quote(
            root.as_os_str().len(),
            relative.as_os_str().len(),
            job.job_id.len(),
        )?;
        let document_working = runtime
            .reserve(ResourceDelta::default().working_bytes(projection_quote))
            .map_err(capture_failure)?;
        let witness = capture.member_witness(metadata_member)?;
        let mut digest = Sha256::new();
        digest.update(raw);
        digest.update(relative.as_os_str().as_encoded_bytes());
        for value in [
            witness.device,
            witness.inode,
            witness.length,
            witness.modified_seconds as u64,
            witness.modified_nanoseconds as u64,
            witness.changed_seconds as u64,
            witness.changed_nanoseconds as u64,
        ] {
            digest.update(value.to_le_bytes());
        }
        let source_revision = format!("iceberg-json-sha256:{:x}", digest.finalize());
        // Document construction has a bounded explicit quote separate from the
        // semantic tree. It covers all cloned overview strings and the encoded
        // maximum landing page, including JSON escaping and geometric buffers.
        let id = format!("session-{}", job.job_id);
        let overview = DocumentOverviewV1 {
            session_id: id.clone(),
            source_name: root
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Iceberg table".into()),
            source_path: root.display().to_string(),
            source_revision,
            file_size: None,
            modified_at: None,
            warnings: vec![WARNING.into()],
            query_columns: Vec::new(),
            query_tables: Vec::new(),
            query_catalog: None,
        };
        let private_result = encode_open_document(
            overview.clone(),
            document::open(&inspection, &overview, relative),
        )?;
        drop(overview);
        if private_result.len() as u64 > job.result_policy.payload_bytes {
            return Err(AdapterFailure::new("resultTooLarge", "iceberg-document"));
        }
        let source = capture.finish(&mut || context.authorize_read_attempt())?;
        let session = IcebergSession {
            source,
            metadata_member,
            inspection,
        };
        let audit = session.retained_audit()?;
        let semantic = audit
            .retained_bytes
            .checked_sub(session.source.retained_audit().retained_bytes)
            .ok_or_else(|| failure("icebergBudgetExceeded", "Session audit overflowed"))?;
        runtime
            .reserve(ResourceDelta::default().retained_bytes(semantic))
            .map_err(capture_failure)?
            .commit()
            .map_err(capture_failure)?;
        let publication = self
            .sessions
            .prepare_covered(&runtime, &id, owner, audit, job.read_policy, session)
            .map_err(publication_failure)?;
        #[cfg(feature = "test-support")]
        self.before_final_verification(job.read_policy)?;
        publication
            .session()
            .source
            .verify(&runtime, &mut || context.authorize_read_attempt())?;
        let audit = publication.retained_audit(publication.session().retained_audit()?)?;
        drop(document_working);
        drop(semantic_working);
        runtime.seal(audit).map_err(capture_failure)?;
        runtime.check_live().map_err(capture_failure)?;
        context.admit_read_completion()?;
        self.sessions.publish_covered(publication)?;
        #[cfg(feature = "test-support")]
        if let Some(probe) = &self.probe {
            *probe
                .held
                .lock()
                .map_err(|_| AdapterFailure::new("testProbeState", "iceberg"))? =
                Some(self.sessions.get(&id, "iceberg-probe")?);
        }
        Ok(AdapterResult {
            private_result: private_result.into(),
            published_session_id: Some(id),
            query_run: None,
            generation_result: None,
        })
    }
    fn metadata(
        &self,
        projection: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.project(
            projection,
            document::Section::Properties,
            "iceberg.metadata",
        )
    }
    fn schema(
        &self,
        projection: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.project(projection, document::Section::Schemas, "iceberg.schema")
    }
    fn snapshots(
        &self,
        projection: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.project(
            projection,
            document::Section::Snapshots,
            "iceberg.snapshots",
        )
    }
    fn history(
        &self,
        projection: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.project(
            projection,
            document::Section::SnapshotLog,
            "iceberg.history",
        )
    }
    fn raw(&self, projection: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        let own =
            projection_request::route(&projection.private_request, "iceberg.raw", "iceberg-raw")?;
        if let Some(snapshot) = self.complete_session(&projection.session_id)? {
            return self.project_complete(snapshot, projection, own, None);
        }
        let own = own.json_only()?;
        let session = self.sessions.get(&projection.session_id, "iceberg-raw")?;
        Ok(result(encode_document_page(document::raw(
            session.raw()?,
            own.offset,
        )?)?))
    }
}
impl IcebergAdapter {
    fn project(
        &self,
        projection: RetainedProjectionRequest,
        default: document::Section,
        function: &str,
    ) -> Result<AdapterResult, AdapterFailure> {
        let own =
            projection_request::route(&projection.private_request, function, "iceberg-projection")?;
        if let Some(snapshot) = self.complete_session(&projection.session_id)? {
            return self.project_complete(snapshot, projection, own, Some(default));
        }
        let own = own.json_only()?;
        let section = own.section.unwrap_or(default);
        let session = self
            .sessions
            .get(&projection.session_id, "iceberg-projection")?;
        Ok(result(encode_document_page(document::section(
            &session.inspection,
            section,
            own.offset,
        )?)?))
    }
}
impl PluginSessions for IcebergAdapter {
    fn release_session(&self, session_id: &str) {
        self.sessions.release_session(session_id);
        self.complete_sessions.release_session(session_id);
        #[cfg(feature = "test-support")]
        if let Some(probe) = &self.probe {
            let after_release = probe.after_release.lock().expect("test probe lock").take();
            if let Some(after_release) = after_release {
                after_release();
            }
        }
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.sessions.release_owner(owner);
        self.complete_sessions.release_owner(owner);
    }
}

#[cfg(test)]
mod tests;
