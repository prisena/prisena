//! A local, Host-leased DuckDB Session. Metadata projections perform no I/O.
//! Native allocation/read volume remains outside the managed Rust allowance.
use std::cell::RefCell;
use std::mem::size_of;
use std::sync::{Arc, atomic::AtomicBool};
use std::time::{Duration, Instant};

use prisena_capture::{
    CaptureFailure, CaptureLimits, CaptureRuntime, ResourceDelta, RetainedAudit,
};
use prisena_duckdb::{Database, Error, ErrorCode, OpenLimits, OperationControl};
use prisena_format_plugin_contract::{
    OperationDiagnosticV1, OperationFailureStage, grpc_wire::OwnerReference,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterLocalSourceForm, AdapterResult, AdapterSourceAuthority,
    JobExecutionContext, RetainedProjectionRequest,
};
use prisena_model::document::DocumentOverviewV1;
use prisena_plugin_sdk::adapter::{QueryBinding, QueryTableRequest};
use prisena_plugin_sdk::document_support::{
    decode_rows_request, encode_document_page, encode_open_document,
};
use prisena_plugin_sdk::local_source::LocalSource;
use prisena_plugin_sdk::plugin::PluginSessions;
use prisena_plugin_sdk::plugin_support::{decode, source_access_failure};
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::{CoveredSession, CoveredSessionError, SessionStore};
use serde::Deserialize;

use declaration::DuckdbFunctions;
#[path = "declaration.generated.rs"]
mod declaration;
mod document;
mod preview;
mod query_catalog;
mod query_provider;
mod query_resources;
#[cfg(test)]
mod tests;
pub use declaration::{MANIFEST, create};

const MIB: u64 = 1024 * 1024;
const MANAGED_OPEN: u64 = 32 * MIB;
pub(crate) const WARNING: &str = "Read-only development. Preview and Query read stored base tables only when every column has a supported primitive type and none is generated. Views, macros and external objects are not executed. Catalog declarations do not establish whole row counts or data validity. Host admission covers the selected basename and its three exact WAL siblings, not global alias recovery. Managed Rust capacity has stated framework boundaries; native C++ heap, RSS and physical read volume are unqualified. Native calls can exceed cooperative deadlines.";

pub(crate) struct DuckDbAdapter {
    sessions: SessionStore<CoveredSession<DuckDbSession>>,
}
struct DuckDbSession {
    // Engine teardown precedes the final SDK source/admission hold.
    database: Database,
    source: LocalSource,
    source_reference: String,
}
impl DuckDbSession {
    fn audit(&self) -> Result<RetainedAudit, AdapterFailure> {
        let managed = self.database.managed_snapshot().map_err(leaf_failure)?;
        let retained = managed
            .live_capacity
            .checked_add(managed.retained_control_capacity)
            .and_then(|n| n.checked_add(size_of::<Self>()))
            .and_then(|n| n.checked_add(self.source_reference.capacity()))
            .and_then(|n| {
                n.checked_add(self.source.retained_bytes() as usize - size_of::<LocalSource>())
            })
            .ok_or_else(|| failure("duckdbBudgetExceeded", "Session retention overflowed"))?;
        Ok(RetainedAudit {
            retained_bytes: retained as u64,
            witnessed_subjects: 1,
            provider_paths: 1,
            opaque_handles: 2,
        })
    }
}
impl DuckDbAdapter {
    fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: SessionStore::new(admission),
        }
    }

    fn session_for_read(
        &self,
        id: &str,
        window: Option<&str>,
        authority: Option<&AdapterSourceAuthority>,
        subject: &str,
    ) -> Result<Arc<CoveredSession<DuckDbSession>>, AdapterFailure> {
        let window = window.ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        let session = self.sessions.owned(id, Some(window), subject)?;
        let authority =
            authority.ok_or_else(|| AdapterFailure::new("sourceUnavailable", subject))?;
        if authority.is_remote()
            || authority.local_form() != Some(AdapterLocalSourceForm::StandaloneFile)
            || authority.source_reference() != session.source_reference
        {
            return Err(AdapterFailure::new("sessionSourceMismatch", subject));
        }
        session.source.ensure_unchanged()?;
        Ok(session)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenRequest {}

fn failure(code: &str, message: &str) -> AdapterFailure {
    AdapterFailure::new(code, "duckdb").with_diagnostic(OperationDiagnosticV1::public_message(
        OperationFailureStage::Execution,
        message,
    ))
}
#[track_caller]
fn leaf_failure(error: Error) -> AdapterFailure {
    match error.code {
        ErrorCode::Cancelled => AdapterFailure::canceled(),
        ErrorCode::DeadlineExceeded => AdapterFailure::new("openDeadlineExceeded", "duckdb"),
        ErrorCode::SourceChanged => AdapterFailure::new("sourceChanged", "duckdb"),
        _ => {
            let mut diagnostic = OperationDiagnosticV1::public_message(
                OperationFailureStage::Execution,
                &error.to_string(),
            );
            if let Some(diagnostic) = &mut diagnostic {
                diagnostic.truncated |= error.diagnostic_truncated;
            }
            AdapterFailure::new(error.code.as_str(), "duckdb").with_diagnostic(diagnostic)
        }
    }
}
fn capture_failure(error: CaptureFailure) -> AdapterFailure {
    match error {
        CaptureFailure::Canceled => AdapterFailure::canceled(),
        CaptureFailure::DeadlineExceeded { .. } => {
            AdapterFailure::new("openDeadlineExceeded", "duckdb")
        }
        _ => failure("duckdbBudgetExceeded", "Managed metadata allowance refused"),
    }
}
fn publication_failure(error: CoveredSessionError) -> AdapterFailure {
    match error {
        CoveredSessionError::Capture(error) => capture_failure(error),
        CoveredSessionError::Admission(error) => error,
    }
}
fn payload(bytes: Vec<u8>, limit: u64) -> Result<Vec<u8>, AdapterFailure> {
    if bytes.len() as u64 > limit {
        return Err(AdapterFailure::new("resultTooLarge", "duckdb-document"));
    }
    Ok(bytes.into_boxed_slice().into_vec())
}

impl DuckdbFunctions for DuckDbAdapter {
    fn open(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.private_request.len() > prisena_model::document::MAX_REQUEST_BYTES {
            return Err(AdapterFailure::new("invalidRequest", "duckdb-open"));
        }
        // Only the generated declaration's admitted standalone-file route may
        // reach this adapter. No raw-file or path constructor supplies proof.
        let authority = job
            .source
            .as_ref()
            .filter(|source| {
                !source.is_remote()
                    && source.local_form() == Some(AdapterLocalSourceForm::StandaloneFile)
            })
            .ok_or_else(|| AdapterFailure::new("unsupportedSource", "duckdb-local-leased-file"))?;
        if MANIFEST.local_file_read_lease.is_none() {
            return Err(AdapterFailure::new(
                "sourcePolicyMismatch",
                "duckdb-read-lease",
            ));
        }
        let owner = job
            .owner
            .window_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        let retained_limit = job
            .read_policy
            .session_retained_mib
            .checked_mul(MIB)
            .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "retention"))?
            .min(self.sessions.retained_headroom(job.read_policy)?);
        let managed_limit = MANAGED_OPEN.min(retained_limit.saturating_sub(64 * 1024));
        if managed_limit < MIB {
            return Err(AdapterFailure::new("sessionRetentionLimit", "duckdb"));
        }
        let deadline_millis = job
            .read_policy
            .open_deadline_seconds
            .checked_mul(1000)
            .filter(|n| *n > 0)
            .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "deadline"))?;
        let deadline = Instant::now()
            .checked_add(Duration::from_millis(deadline_millis))
            .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "deadline"))?;
        // The getter and LocalSource observation each clone the bounded path.
        // Admit their overlap BEFORE invoking either allocation-producing API.
        let caller_bytes = (2 * prisena_format_plugin_contract::MAX_SOURCE_PATH_BYTES
            + authority.source_reference().len()
            + size_of::<DuckDbSession>()
            + size_of::<std::fs::File>()
            + 2 * size_of::<usize>()) as u64;
        let working = managed_limit
            .checked_add(caller_bytes)
            .ok_or_else(|| failure("duckdbBudgetExceeded", "Open quote overflowed"))?;
        // Freeze the closed hint-constructor ceiling before creating capture
        // state. The actual complete catalog is quoted only after native Open.
        let hint_ceiling = u64::try_from(query_catalog::maximum_query_catalog_hint_bytes()?)
            .map_err(|_| failure("duckdbBudgetExceeded", "Hint quote overflowed"))?;
        // Managed capture counters do not measure the native engine's reads or
        // heap. They are never exported as physical-byte/account-zero evidence.
        let runtime = CaptureRuntime::new(
            "duckdb-managed-metadata-v1",
            CaptureLimits {
                retained_bytes: retained_limit,
                accounted_high_water_bytes: working
                    .checked_add(retained_limit)
                    .and_then(|n| n.checked_add(document::WORKING_BYTES))
                    .and_then(|n| n.checked_add(hint_ceiling))
                    .ok_or_else(|| {
                        failure("duckdbBudgetExceeded", "Open high-water quote overflowed")
                    })?,
                // Positive unused source-read ceiling is a CaptureRuntime schema
                // requirement, not a native-read budget or physical read witness.
                metadata_source_read_bytes: 1,
                witnessed_subjects: 1,
                provider_paths: 1,
                opaque_handles: 2,
                deadline_millis,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .map_err(capture_failure)?;
        let opening_work = runtime
            .reserve(ResourceDelta::default().working_bytes(working))
            .map_err(capture_failure)?;
        let _: OpenRequest = decode(&job.private_request, "duckdb-open")?;
        context.authorize_read_attempt()?;
        let file = authority
            .local_standalone_file()
            .map_err(source_access_failure)?;
        let source = LocalSource::observe(&file)?;
        let original_failure = RefCell::new(None);
        let checkpoint = || {
            let result = context
                .authorize_read_attempt()
                .and_then(|_| runtime.check_live().map_err(capture_failure));
            match result {
                Ok(()) => Ok(()),
                Err(error) => {
                    *original_failure.borrow_mut() = Some(error);
                    Err(Error::new(ErrorCode::Cancelled, "job-admission"))
                }
            }
        };
        let cancelled = AtomicBool::new(false);
        let control = OperationControl {
            deadline,
            cancelled: &cancelled,
            checkpoint: Some(&checkpoint),
        };
        context.report_progress("catalog", 0, None);
        let database = Database::open(
            Arc::clone(file.descriptor()),
            OpenLimits {
                managed_bytes: managed_limit as usize,
                ..OpenLimits::default()
            },
            &control,
        )
        .map_err(|error| {
            original_failure
                .borrow_mut()
                .take()
                .unwrap_or_else(|| leaf_failure(error))
        })?;
        drop(file);
        source.ensure_unchanged()?;
        context.admit_read_completion()?;
        let session = DuckDbSession {
            database,
            source,
            source_reference: authority.source_reference().to_owned(),
        };
        let document_work = runtime
            .reserve(ResourceDelta::default().working_bytes(document::WORKING_BYTES))
            .map_err(capture_failure)?;
        let hint_bytes = u64::try_from(query_catalog::query_catalog_hint_bytes(&session.database)?)
            .map_err(|_| failure("duckdbBudgetExceeded", "Hint quote overflowed"))?;
        if hint_bytes > hint_ceiling {
            return Err(failure(
                "duckdbBudgetExceeded",
                "Hint quote exceeds frozen ceiling",
            ));
        }
        let hint_work = runtime
            .reserve(ResourceDelta::default().working_bytes(hint_bytes))
            .map_err(capture_failure)?;
        let hints = query_catalog::query_catalog_hints(&session.database)?;
        let id = format!("session-{}", job.job_id);
        let overview = DocumentOverviewV1 {
            session_id: id.clone(),
            source_name: document::label(
                session
                    .source
                    .path()
                    .file_name()
                    .map_or("DuckDB database".into(), |s| s.to_string_lossy())
                    .as_ref(),
            ),
            source_path: session.source.path().display().to_string(),
            source_revision: session.source.source_revision(),
            file_size: Some(session.source.stamp().bytes),
            modified_at: None,
            query_columns: Vec::new(),
            query_tables: Vec::new(),
            // Some(empty) states a complete catalog with no callable relation.
            query_catalog: Some(hints),
            warnings: vec![WARNING.into()],
        };
        let document = document::open(&session, &overview)?;
        let private_result = payload(
            encode_open_document(overview, document)?,
            job.result_policy.payload_bytes,
        )?;
        let audit = session.audit()?;
        runtime
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(audit.retained_bytes)
                    .witnessed_subjects(audit.witnessed_subjects)
                    .provider_paths(audit.provider_paths)
                    .opaque_handles(audit.opaque_handles),
            )
            .map_err(capture_failure)?
            .commit()
            .map_err(capture_failure)?;
        let publication = self
            .sessions
            .prepare_covered(&runtime, &id, owner, audit, job.read_policy, session)
            .map_err(publication_failure)?;
        let measured = publication.retained_audit(publication.session().audit()?)?;
        publication.session().source.ensure_unchanged()?;
        publication
            .session()
            .database
            .check_source(&control)
            .map_err(|error| {
                original_failure
                    .borrow_mut()
                    .take()
                    .unwrap_or_else(|| leaf_failure(error))
            })?;
        drop(hint_work);
        drop(document_work);
        drop(opening_work);
        runtime.seal(measured).map_err(capture_failure)?;
        runtime.check_live().map_err(capture_failure)?;
        context.admit_read_completion()?;
        self.sessions.publish_covered(publication)?;
        Ok(AdapterResult {
            private_result: private_result.into(),
            published_session_id: Some(id),
            query_run: None,
            generation_result: None,
        })
    }
    fn preview(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.private_request.len() > prisena_model::document::MAX_REQUEST_BYTES {
            return Err(AdapterFailure::new("invalidRequest", "duckdb-preview"));
        }
        let (own, window) =
            decode_rows_request::<preview::PreviewRequest>(&job.private_request, "duckdb-preview")?;
        context.authorize_read_attempt()?;
        let id = job
            .session_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingSession", "duckdb-preview"))?;
        let session = self.session_for_read(
            id,
            job.owner.window_id.as_deref(),
            job.source.as_ref(),
            "duckdb-preview",
        )?;
        let private_result = preview::read_window(
            &session,
            own,
            preview::Window {
                offset: window.offset,
                limit: window.limit,
                payload_bytes: job.result_policy.payload_bytes,
            },
            &|| context.authorize_read_attempt(),
            &|| context.admit_read_completion(),
        )?;
        Ok(AdapterResult {
            private_result: private_result.into(),
            published_session_id: None,
            query_run: None,
            generation_result: None,
        })
    }

    fn query(
        &self,
        session_id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryBinding, AdapterFailure> {
        request.context.authorize_read_attempt()?;
        // Borrow the original Worker's Job identity only for admission. The
        // Session, providers and value-only hold never retain this witness.
        let witness = request
            .query_job
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("queryAccountInvalid", "binding"))?;
        witness.validate(request.task_context, &request.context)?;
        if witness.session_id() != session_id || witness.window_id() != request.window_id.as_str() {
            return Err(AdapterFailure::new("sessionOwnerMismatch", "duckdb-query"));
        }
        let session = self.session_for_read(
            session_id,
            Some(&request.window_id),
            request.source.as_ref(),
            "duckdb-query",
        )?;
        query_provider::catalog(session, request.context, request.task_context.as_ref())
            .map(QueryBinding::Schemas)
    }

    fn catalog(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        if request.private_request.len() > prisena_model::document::MAX_REQUEST_BYTES {
            return Err(AdapterFailure::new("invalidRequest", "duckdb-catalog"));
        }
        // Retained projections borrow immutable admitted metadata, perform no
        // source I/O and retain the covered Session through encoding.
        let runtime = CaptureRuntime::new(
            "duckdb-document-window-v1",
            CaptureLimits {
                retained_bytes: 1,
                accounted_high_water_bytes: document::WORKING_BYTES,
                metadata_source_read_bytes: 1,
                witnessed_subjects: 1,
                provider_paths: 1,
                opaque_handles: 1,
                deadline_millis: 10_000,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .map_err(capture_failure)?;
        let _working = runtime
            .reserve(ResourceDelta::default().working_bytes(document::WORKING_BYTES))
            .map_err(capture_failure)?;
        let own = decode::<document::CatalogRequest>(&request.private_request, "duckdb-catalog")?;
        let session = self.sessions.get(&request.session_id, "duckdb-catalog")?;
        let private_result = payload(
            encode_document_page(document::project(&session, own)?)?,
            2 * MIB,
        )?;
        Ok(AdapterResult {
            private_result: private_result.into(),
            published_session_id: None,
            query_run: None,
            generation_result: None,
        })
    }
}
impl PluginSessions for DuckDbAdapter {
    fn release_session(&self, id: &str) {
        self.sessions.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.sessions.release_owner(owner);
    }
}
