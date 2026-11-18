//! Local read-only ORC metadata through the generic Inspection Document.
//!
//! The leaf parser admits an entire bounded metadata capture before a Session
//! is published. Retained pages never read the source; Stream Bytes reads the
//! Host-delivered descriptor in checked 16 KiB windows. A checked source-backed
//! reader supplies bounded Preview and the shared read-only Query runtime.

use std::sync::Arc;
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{OperationDiagnosticV1, OperationFailureStage};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, RetainedProjectionRequest,
};
use prisena_model::document::{BYTE_WINDOW_BYTES, DocumentOverviewV1, byte_window_length};
use prisena_orc::{OrcInspection, OrcOpenBudget, OrcReadBinding, OrcReadCapture, OrcStream};
use prisena_plugin_sdk::adapter::{QueryTable, QueryTableRequest, WorkerTimingStage};
use prisena_plugin_sdk::document_support::{
    decode_bytes_request, decode_rows_request, encode_bytes_window, encode_document_page,
    encode_open_document, encode_outline_children, query_columns,
};
use prisena_plugin_sdk::local_source::LocalSource;
use prisena_plugin_sdk::operation_scope::OpenScope;
use prisena_plugin_sdk::plugin::PluginSessions;
use prisena_plugin_sdk::plugin_support::{decode, query_revision, source_access_failure};
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::SessionStore;
use serde::Deserialize;

use declaration::OrcFunctions;

#[path = "declaration.generated.rs"]
mod declaration;
mod document;
mod rows;
mod stream_detail;
#[cfg(test)]
mod tests;
pub use declaration::{MANIFEST, create};

const MIB: u64 = 1024 * 1024;
const CANCELED: &str = "orc-checkpoint-canceled";
const DEADLINE: &str = "orc-checkpoint-deadline";

pub(crate) struct OrcAdapter {
    sessions: SessionStore<OrcSession>,
}

struct OrcSession {
    source_reference: String,
    source: LocalSource,
    inspection: OrcInspection,
    binding: Result<OrcReadBinding, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewRequest {}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpenRequest {
    #[serde(default)]
    table_member: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SchemaRequest {
    #[serde(default)]
    offset: u32,
}

/// Inventory and lazy Outline share the same retained Stripe population.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StripesRequest {
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    stripe: Option<u32>,
    #[serde(default)]
    outline: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ColumnRequest {
    stripe: u32,
    column: u32,
    #[serde(default)]
    offset: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StreamRequest {
    stripe: u32,
    stream: u32,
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
fn parser_failure(message: &str) -> AdapterFailure {
    match message {
        CANCELED => AdapterFailure::canceled(),
        DEADLINE => AdapterFailure::new("openDeadlineExceeded", "orc"),
        message if message.starts_with("Cannot read ORC metadata:") => {
            AdapterFailure::new("sourceReadFailed", "orc-metadata")
                .with_static_developer_detail("The ORC metadata source read failed")
        }
        message if message.starts_with("Cannot seek ORC metadata:") => {
            AdapterFailure::new("sourceReadFailed", "orc-metadata")
                .with_static_developer_detail("The ORC metadata source seek failed")
        }
        // Leaf failures are public format-policy descriptions, never raw
        // filesystem, engine, path or credential diagnostics.
        _ => AdapterFailure::new("orcInspectionFailed", "metadata").with_diagnostic(
            OperationDiagnosticV1::public_message(OperationFailureStage::Execution, message),
        ),
    }
}

impl OrcSession {
    fn stream(&self, request: &StreamRequest) -> Result<&OrcStream, AdapterFailure> {
        self.inspection
            .stripes
            .get(request.stripe as usize)
            .and_then(|stripe| stripe.streams.get(request.stream as usize))
            .ok_or_else(|| {
                AdapterFailure::new("unknownStream", "orc").with_static_developer_detail(
                    "The requested Stripe or Stream is outside the retained ORC metadata",
                )
            })
    }

    /// Count owned capacities once, including the SDK descriptor/path
    /// allowance. File data is never retained.
    fn retained_bytes(&self) -> u64 {
        let binding = match &self.binding {
            Ok(binding) => binding.retained_bytes() - std::mem::size_of::<OrcReadBinding>() as u64,
            Err(error) => error.capacity() as u64,
        };
        binding + self.inspection.retained_bytes() + std::mem::size_of::<Self>() as u64
            - std::mem::size_of::<OrcInspection>() as u64
            + self.source.retained_bytes()
            - std::mem::size_of::<LocalSource>() as u64
            + self.source_reference.capacity() as u64
    }

    fn row_binding(&self) -> Result<&OrcReadBinding, AdapterFailure> {
        self.binding
            .as_ref()
            .map_err(|message| rows::failure("orcRowsUnavailable", message))
    }

    fn stream_window(
        &self,
        request: &StreamRequest,
        window: u64,
    ) -> Result<Vec<u8>, AdapterFailure> {
        let stream = self.stream(request)?;
        let length = byte_window_length(stream.length, window)
            .ok_or_else(|| AdapterFailure::new("invalidByteWindow", "orc-stream"))?;
        let start = window
            .checked_mul(BYTE_WINDOW_BYTES)
            .and_then(|offset| stream.offset.checked_add(offset))
            .ok_or_else(|| AdapterFailure::new("invalidByteWindow", "orc-stream"))?;
        let end = start
            .checked_add(length)
            .ok_or_else(|| AdapterFailure::new("invalidByteWindow", "orc-stream"))?;
        let bytes = self.source.read_range(start..end)?;
        encode_bytes_window(window, stream.length, &bytes)
    }
}

impl OrcAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: SessionStore::new(admission),
        }
    }

    fn session_for_job(&self, job: &AdapterJob) -> Result<Arc<OrcSession>, AdapterFailure> {
        let id = job
            .session_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingSession", "orc"))?;
        let session = self
            .sessions
            .owned(id, job.owner.window_id.as_deref(), "orc")?;
        let source = job
            .source
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "orc"))?;
        if source.is_remote() || source.source_reference() != session.source_reference {
            return Err(AdapterFailure::new("sessionSourceMismatch", "orc"));
        }
        session.source.ensure_unchanged()?;
        Ok(session)
    }
}

impl OrcFunctions for OrcAdapter {
    fn open(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let request = decode::<OpenRequest>(&job.private_request, "orc-open")?;
        let source_started = Instant::now();
        let authority = job
            .source
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "orc"))?;
        if authority.is_remote() || request.table_member.is_some() {
            return Err(AdapterFailure::new("unsupportedSource", "orc-local-file"));
        }
        let file = authority
            .local_standalone_file()
            .map_err(source_access_failure)?;
        let local = LocalSource::observe(&file)?;
        let open = OpenScope::for_job(&job, &context)?;
        let mut budget = OrcOpenBudget::default();
        // A complete declared schema must fit the shared tree's depth.
        budget.max_depth = budget
            .max_depth
            .min(prisena_model::document::MAX_TREE_DEPTH);
        let policy_bytes = job
            .read_policy
            .session_retained_mib
            .checked_mul(MIB)
            .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "retention"))?;
        budget.max_retained_bytes = budget
            .max_retained_bytes
            .min(policy_bytes)
            .min(self.sessions.retained_headroom(job.read_policy)?);
        if budget.max_retained_bytes == 0 {
            return Err(AdapterFailure::new("sessionRetentionLimit", "orc"));
        }
        let deadline = Instant::now()
            .checked_add(Duration::from_secs(job.read_policy.open_deadline_seconds))
            .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "deadline"))?;
        context.report_timing(WorkerTimingStage::OpenSource, source_started.elapsed());
        context.report_progress("capture", 0, None);
        context.authorize_read_attempt()?;
        let read_started = Instant::now();
        let inspection = prisena_orc::inspect_for_rows(
            &mut local.reader(),
            local.stamp().bytes,
            &budget,
            &mut || {
                if context.is_cancelled() {
                    Err(CANCELED.into())
                } else if Instant::now() >= deadline {
                    Err(DEADLINE.into())
                } else {
                    Ok(())
                }
            },
        );
        local.ensure_unchanged()?;
        let OrcReadCapture {
            inspection,
            binding,
        } = inspection.map_err(|message| parser_failure(&message))?;
        context.admit_read_completion()?;
        context.report_timing(WorkerTimingStage::OpenRead, read_started.elapsed());
        let (session, retained, private_result) =
            open.measure(WorkerTimingStage::OpenDocument, Instant::now(), || {
                let overview = DocumentOverviewV1 {
                    session_id: open.session_id().to_owned(),
                    source_name: local
                        .path()
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "ORC file".into()),
                    source_path: local.path().display().to_string(),
                    source_revision: local.source_revision(),
                    file_size: Some(local.stamp().bytes),
                    modified_at: Some(
                        chrono::DateTime::<chrono::Utc>::from(local.modified())
                            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                    ),
                    warnings: binding
                        .as_ref()
                        .err()
                        .map(|message| {
                            format!(
                                "Metadata is inspectable; row decoding is unavailable: {message}"
                            )
                        })
                        .into_iter()
                        .collect(),
                    query_columns: binding
                        .as_ref()
                        .map(|binding| query_columns(&binding.schema()))
                        .unwrap_or_default(),
                    query_tables: Vec::new(),
                    query_catalog: None,
                };
                let session = OrcSession {
                    source_reference: authority.source_reference().to_owned(),
                    source: local,
                    inspection,
                    binding,
                };
                let retained = session.retained_bytes();
                if retained > budget.max_retained_bytes {
                    return Err(AdapterFailure::new("sessionRetentionLimit", "orc"));
                }
                let private_result =
                    encode_open_document(overview.clone(), document::open(&session, &overview))?;
                context.check_cancelled()?;
                session.source.ensure_unchanged()?;
                if Instant::now() >= deadline {
                    return Err(AdapterFailure::new("openDeadlineExceeded", "orc"));
                }
                Ok((session, retained, private_result))
            })?;
        open.publish(&self.sessions, retained, session, private_result)
    }

    fn preview(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let (_, window) =
            decode_rows_request::<PreviewRequest>(&job.private_request, "orc-preview")?;
        let session = self.session_for_job(&job)?;
        let source = rows::Source::new(session.source.clone(), context);
        let private_result = rows::preview(
            &source,
            session.row_binding()?,
            session.inspection.total_rows,
            window.offset,
            window.limit,
            job.result_policy.payload_bytes,
        )?;
        Ok(result(private_result))
    }

    fn query(
        &self,
        session_id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        let session = self
            .sessions
            .owned(session_id, Some(&request.window_id), "orc-query")?;
        let source = request
            .source
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "orc-query"))?;
        if source.is_remote() || source.source_reference() != session.source_reference {
            return Err(AdapterFailure::new("sessionSourceMismatch", "orc-query"));
        }
        session.source.ensure_unchanged()?;
        rows::table(
            rows::Source::new(session.source.clone(), request.context),
            session.row_binding()?.clone(),
            query_revision(&session.source.source_revision()),
        )
    }

    fn schema(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        let own = decode::<SchemaRequest>(&request.private_request, "orc-schema")?;
        let session = self.sessions.get(&request.session_id, "orc-schema")?;
        Ok(result(encode_document_page(document::schema(
            &session, own.offset,
        )?)?))
    }

    fn stripes(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        let own = decode::<StripesRequest>(&request.private_request, "orc-stripes")?;
        let session = self.sessions.get(&request.session_id, "orc-stripes")?;
        if own.outline {
            if own.stripe.is_some() {
                return Err(AdapterFailure::new("invalidRequest", "orc-stripes"));
            }
            let (nodes, more) = document::stripe_outline(&session, own.offset)?;
            Ok(result(encode_outline_children(nodes, more)?))
        } else {
            Ok(result(encode_document_page(match own.stripe {
                Some(stripe) => document::stripe(&session, stripe, own.offset)?,
                None => document::stripes(&session, own.offset)?,
            })?))
        }
    }

    fn columns(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        let own = decode::<ColumnRequest>(&request.private_request, "orc-column")?;
        let session = self.sessions.get(&request.session_id, "orc-column")?;
        Ok(result(encode_document_page(document::column(
            &session, &own,
        )?)?))
    }

    fn streams(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        let own = decode::<StreamRequest>(&request.private_request, "orc-stream")?;
        let session = self.sessions.get(&request.session_id, "orc-stream")?;
        Ok(result(encode_document_page(document::stream(
            &session, &own,
        )?)?))
    }

    fn stream_detail(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        stream_detail::execute(self, job, context)
    }

    fn stream_bytes(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let (request, window) =
            decode_bytes_request::<StreamRequest>(&job.private_request, "orc-stream-bytes")?;
        let session = self.session_for_job(&job)?;
        context.authorize_read_attempt()?;
        context.check_cancelled()?;
        let private_result = session.stream_window(&request, window)?;
        context.admit_read_completion()?;
        Ok(result(private_result))
    }
}

impl PluginSessions for OrcAdapter {
    fn release_session(&self, session_id: &str) {
        self.sessions.release_session(session_id);
    }

    fn release_owner(&self, owner: &OwnerReference) {
        self.sessions.release_owner(owner);
    }
}
