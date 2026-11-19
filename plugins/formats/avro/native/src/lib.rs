//! Local read-only Avro OCF through the generic Inspection Document and Query.
//! The Host delivers source descriptors; no operation reopens a path.

use std::sync::Arc;
use std::time::{Duration, Instant};

use datafusion::arrow::datatypes::SchemaRef;
use prisena_avro::{AvroInspection, AvroOpenBudget};
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{OperationDiagnosticV1, OperationFailureStage};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, RetainedProjectionRequest,
};
use prisena_model::document::DocumentOverviewV1;
use prisena_plugin_sdk::adapter::{QueryTable, QueryTableRequest, WorkerTimingStage};
use prisena_plugin_sdk::document_support::{
    bounded_utf8, encode_document_page, encode_open_document, encode_outline_children,
    query_columns,
};
use prisena_plugin_sdk::local_source::LocalSource;
use prisena_plugin_sdk::operation_scope::OpenScope;
use prisena_plugin_sdk::plugin::PluginSessions;
use prisena_plugin_sdk::plugin_support::{decode, source_access_failure};
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::SessionStore;
use serde::Deserialize;

use declaration::AvroFunctions;

#[path = "declaration.generated.rs"]
mod declaration;
mod document;
mod query;
mod reads;
#[cfg(test)]
mod tests;
pub use declaration::{MANIFEST, create};

#[cfg(feature = "test-support")]
#[doc(hidden)]
pub mod test_support {
    pub use prisena_avro::test_support::{ocf, rich_avro_bytes};
    pub use prisena_avro::{AvroInspection, AvroOpenBudget, inspect};
}

const MIB: u64 = 1024 * 1024;
const DEADLINE: &str = "avro-checkpoint-deadline";

pub(crate) struct AvroAdapter {
    sessions: SessionStore<AvroSession>,
}

struct AvroSession {
    source_reference: String,
    source: LocalSource,
    inspection: Arc<AvroInspection>,
    row_schema: Result<SchemaRef, String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpenRequest {
    #[serde(default)]
    table_member: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
enum SchemaSection {
    #[default]
    WriterSchema,
    WriterJson,
    Header,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SchemaRequest {
    #[serde(default)]
    section: SchemaSection,
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    json_offset: u32,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BlocksRequest {
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    block: Option<u32>,
    #[serde(default)]
    outline: bool,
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
fn format_failure(message: &str, subject: &'static str) -> AdapterFailure {
    match message {
        DEADLINE => AdapterFailure::new("openDeadlineExceeded", "avro"),
        message if message.starts_with("Cannot read Avro") => {
            AdapterFailure::new("sourceReadFailed", "avro")
                .with_static_developer_detail("The Avro source read failed")
        }
        message if message.starts_with("Cannot seek Avro") => {
            AdapterFailure::new("sourceReadFailed", "avro")
                .with_static_developer_detail("The Avro source seek failed")
        }
        message if message.starts_with("Cannot verify Avro row Header:") => {
            AdapterFailure::new("sourceReadFailed", "avro")
                .with_static_developer_detail("The Avro row reader could not verify its Header")
        }
        message if message.starts_with("Cannot skip Avro stored payload:") => {
            AdapterFailure::new("avroReadFailed", subject).with_diagnostic(
                OperationDiagnosticV1::public_message(
                    OperationFailureStage::Execution,
                    "The source could not seek past the stored Avro Block payload",
                ),
            )
        }
        _ => AdapterFailure::new("avroReadFailed", subject).with_diagnostic(
            OperationDiagnosticV1::public_message(OperationFailureStage::Execution, message),
        ),
    }
}

/// CPU checkpoints also fence the next descriptor read after authority release.
/// The outer operation rechecks admission to retain the exact public failure.
fn read_checkpoint(context: &JobExecutionContext) -> Result<(), String> {
    context
        .authorize_read_attempt()
        .map_err(|_| "avro-read-admission-checkpoint".into())
}

impl AvroSession {
    fn retained_bytes(&self) -> u64 {
        let schema = match &self.row_schema {
            Ok(schema) => {
                schema.fields().iter().map(|f| f.size() as u64).sum::<u64>() * 2
                    + (schema
                        .metadata()
                        .iter()
                        .map(|(k, v)| k.len() + v.len())
                        .sum::<usize>() as u64)
                        * 2
            }
            Err(message) => message.capacity() as u64,
        };
        std::mem::size_of::<Self>() as u64
            + self.inspection.retained_bytes()
            + 4 * std::mem::size_of::<usize>() as u64
            + self.source.retained_bytes()
            - std::mem::size_of::<LocalSource>() as u64
            + self.source_reference.capacity() as u64
            + schema
    }

    fn schema(&self) -> Result<SchemaRef, AdapterFailure> {
        self.row_schema
            .as_ref()
            .map(Arc::clone)
            .map_err(|message| format_failure(message, "row-schema"))
    }

    fn block(&self, ordinal: u32) -> Result<&prisena_avro::AvroBlock, AdapterFailure> {
        self.inspection.blocks.get(ordinal as usize).ok_or_else(|| {
            AdapterFailure::new("unknownBlock", "avro").with_static_developer_detail(
                "The requested Block is outside the retained Avro framing inventory",
            )
        })
    }
}

impl AvroAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: SessionStore::new(admission),
        }
    }

    fn bound_session(
        &self,
        id: &str,
        owner: Option<&str>,
        source: Option<&prisena_format_worker_runtime::AdapterSourceAuthority>,
    ) -> Result<Arc<AvroSession>, AdapterFailure> {
        let session = self.sessions.owned(id, owner, "avro")?;
        let source = source.ok_or_else(|| AdapterFailure::new("sourceUnavailable", "avro"))?;
        if source.is_remote() || source.source_reference() != session.source_reference {
            return Err(AdapterFailure::new("sessionSourceMismatch", "avro"));
        }
        session.source.ensure_unchanged()?;
        Ok(session)
    }

    fn session_for_job(&self, job: &AdapterJob) -> Result<Arc<AvroSession>, AdapterFailure> {
        let id = job
            .session_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingSession", "avro"))?;
        self.bound_session(id, job.owner.window_id.as_deref(), job.source.as_ref())
    }
}

impl AvroFunctions for AvroAdapter {
    fn open(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let request = decode::<OpenRequest>(&job.private_request, "avro-open")?;
        let source_started = Instant::now();
        let authority = job
            .source
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "avro"))?;
        if authority.is_remote() || request.table_member.is_some() {
            return Err(AdapterFailure::new("unsupportedSource", "avro-local-file"));
        }
        let file = authority
            .local_standalone_file()
            .map_err(source_access_failure)?;
        let local = LocalSource::observe(&file)?;
        if local.stamp().bytes > prisena_model::document::MAX_EXACT_INTEGER {
            return Err(AdapterFailure::new("sourceExtentLimit", "avro-document"));
        }
        let open = OpenScope::for_job(&job, &context)?;
        let mut budget = AvroOpenBudget::default();
        budget.max_schema_depth = budget
            .max_schema_depth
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
            return Err(AdapterFailure::new("sessionRetentionLimit", "avro"));
        }
        let deadline = Instant::now()
            .checked_add(Duration::from_secs(job.read_policy.open_deadline_seconds))
            .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "deadline"))?;
        context.report_timing(WorkerTimingStage::OpenSource, source_started.elapsed());
        context.report_progress("capture", 0, None);
        context.authorize_read_attempt()?;
        let read_started = Instant::now();
        let inspection = prisena_avro::inspect(
            &mut local.reader(),
            local.stamp().bytes,
            &budget,
            &mut || {
                read_checkpoint(&context)?;
                if Instant::now() >= deadline {
                    Err(DEADLINE.into())
                } else {
                    Ok(())
                }
            },
        );
        local.ensure_unchanged()?;
        context.authorize_read_attempt()?;
        let inspection = inspection.map_err(|message| format_failure(&message, "metadata"))?;
        context.admit_read_completion()?;
        context.report_timing(WorkerTimingStage::OpenRead, read_started.elapsed());
        let document_started = Instant::now();
        let row_schema = prisena_avro::arrow_schema(&inspection);
        context.check_cancelled()?;
        let mut warnings = vec!["Open validates Header and Block framing while skipping stored record payloads. Record totals are declared counts; codec and row validity are checked only when read.".into()];
        if let Err(message) = &row_schema {
            warnings.push(bounded_utf8(
                &format!("Preview and Query unavailable: {message}"),
                prisena_model::document::MAX_TEXT_BYTES,
            ));
        }
        let overview = DocumentOverviewV1 {
            session_id: open.session_id().to_owned(),
            source_name: local
                .path()
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Avro file".into()),
            source_path: local.path().display().to_string(),
            source_revision: local.source_revision(),
            file_size: Some(local.stamp().bytes),
            modified_at: Some(
                chrono::DateTime::<chrono::Utc>::from(local.modified())
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            ),
            query_columns: row_schema
                .as_ref()
                .map_or_else(|_| Vec::new(), |schema| query_columns(schema)),
            query_tables: Vec::new(),
            query_catalog: None,
            warnings,
        };
        let (session, retained, private_result) =
            open.measure(WorkerTimingStage::OpenDocument, document_started, || {
                let session = AvroSession {
                    source_reference: authority.source_reference().to_owned(),
                    source: local,
                    inspection: Arc::new(inspection),
                    row_schema,
                };
                let retained = session.retained_bytes();
                if retained > budget.max_retained_bytes {
                    return Err(AdapterFailure::new("sessionRetentionLimit", "avro"));
                }
                let private_result =
                    encode_open_document(overview.clone(), document::open(&session, &overview))?;
                context.admit_read_completion()?;
                session.source.ensure_unchanged()?;
                if Instant::now() >= deadline {
                    return Err(AdapterFailure::new("openDeadlineExceeded", "avro"));
                }
                Ok((session, retained, private_result))
            })?;
        open.publish(&self.sessions, retained, session, private_result)
    }

    fn schema(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        let own = decode::<SchemaRequest>(&request.private_request, "avro-schema")?;
        let session = self.sessions.get(&request.session_id, "avro-schema")?;
        let page = match own.section {
            SchemaSection::Header => {
                if own.json_offset != 0 {
                    return Err(AdapterFailure::new("invalidRequest", "avro-header"));
                }
                document::header(&session, own.offset)?
            }
            SchemaSection::WriterSchema => {
                if own.json_offset != 0 {
                    return Err(AdapterFailure::new("invalidRequest", "avro-schema"));
                }
                document::schema(&session, own.offset)?
            }
            SchemaSection::WriterJson => {
                if own.offset != 0 {
                    return Err(AdapterFailure::new("invalidRequest", "avro-schema-json"));
                }
                document::schema_json(&session, own.json_offset)?
            }
        };
        Ok(result(encode_document_page(page)?))
    }

    fn blocks(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        let own = decode::<BlocksRequest>(&request.private_request, "avro-blocks")?;
        let session = self.sessions.get(&request.session_id, "avro-blocks")?;
        if own.outline {
            if own.block.is_some() {
                return Err(AdapterFailure::new("invalidRequest", "avro-blocks"));
            }
            let (nodes, more) = document::block_outline(&session, own.offset)?;
            Ok(result(encode_outline_children(nodes, more)?))
        } else {
            let page = match own.block {
                Some(ordinal) => {
                    if own.offset != 0 {
                        return Err(AdapterFailure::new("invalidRequest", "avro-block"));
                    }
                    document::block(&session, ordinal, None)?
                }
                None => document::blocks(&session, own.offset)?,
            };
            Ok(result(encode_document_page(page)?))
        }
    }

    fn block_bytes(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        reads::block_bytes(self, job, context)
    }
    fn preview(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        reads::preview(self, job, context)
    }
    fn query(
        &self,
        session_id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        query::bind(self, session_id, request)
    }
}

impl PluginSessions for AvroAdapter {
    fn release_session(&self, session_id: &str) {
        self.sessions.release_session(session_id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.sessions.release_owner(owner);
    }
}
