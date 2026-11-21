//! Inspect one local file under the `csv-standard-v1` contract. Open validates
//! all records and infers a schema. The Inspection Document has an Overview,
//! a retained Schema page and a live Sample rows page. Arrow CSV and
//! DataFusion use that dialect and schema to read the same held descriptor.

use std::io::BufReader;
use std::sync::Arc;
use std::time::Instant;

use datafusion::arrow::datatypes::{DataType, SchemaRef};
use datafusion::catalog::TableProvider;
use datafusion::config::CsvOptions;
use datafusion::datasource::physical_plan::CsvSource;
use prisena_csv::infer::{
    InferenceFailure, InferredColumn, InferredCsv, inferred_schema, inspect_with_inference,
};
use prisena_csv::{CSV_CONTRACT_ID, CsvDialect, CsvOpenBudget, CsvOverview, row_decode_detail};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, DeveloperDetailStorage, JobExecutionContext,
    RetainedProjectionRequest,
};
use prisena_model::DataTypeFamily;
use prisena_model::document::{
    BadgeTone, DocumentOverviewV1, InspectionDocumentV1, KeyValueRow, MAX_ROWS_COLUMNS,
    MAX_TABLE_ROWS, MAX_TEXT_BYTES, Page, Value, ValueKind,
};
use prisena_plugin_sdk::adapter::{QueryTable, QueryTableRequest, WorkerTimingStage};
use prisena_plugin_sdk::document_support::{
    BoundedJsonRows, RowsWindow, badge, badges, bounded_utf8, count_metric, decode_rows_request,
    document_from_pages, document_page, document_section, embedded_rows, encode_open_document,
    expanded_tree_table, local_file_overview, local_file_properties, metrics, open_caveats,
    operation_of, page_result, properties, query_columns, root_tree_row, rows_schema_prefix,
    table_column, warnings,
};
use prisena_plugin_sdk::failure::ResultFailureExt;
use prisena_plugin_sdk::local_query::{LocalQueryScope, local_file_table};
use prisena_plugin_sdk::local_source::LocalSource;
use prisena_plugin_sdk::operation_scope::{LiveReadScope, OpenScope};
use prisena_plugin_sdk::plugin_support::{decode, query_revision, source_access_failure};
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::{SessionStore, estimate_retained_session};
use serde::Deserialize;

use crate::declaration::CsvFunctions;

#[path = "declaration.generated.rs"]
mod declaration;
#[cfg(test)]
mod mutation_tests;
pub use declaration::{MANIFEST, create};

const FORMAT: &str = "csv";
const MIB: u64 = 1024 * 1024;
/// Rows the Arrow CSV reader decodes per batch.
const READ_BATCH_ROWS: usize = 1_024;

pub(crate) struct CsvAdapter {
    sessions: SessionStore<CsvSession>,
}
declaration::impl_session_store!(CsvAdapter);

/// Everything a Session retains: the validated file and the inferred
/// columns. No row is retained.
struct CsvSession {
    source_reference: String,
    /// The object the Open read; every later read of the Session is of it.
    source: LocalSource,
    source_revision: String,
    query_revision: String,
    dialect: CsvDialect,
    rows: u64,
    columns: Vec<InferredColumn>,
    schema: SchemaRef,
}

impl CsvSession {
    fn binding(&self) -> (&str, &LocalSource) {
        (&self.source_reference, &self.source)
    }

    fn schema_metrics(&self) -> [KeyValueRow; 3] {
        let typed = self
            .columns
            .iter()
            .filter(|c| c.data_type != DataType::Utf8)
            .count();
        let nullable = self.columns.iter().filter(|c| c.nullable).count();
        [
            count_metric(
                "Columns",
                self.columns.len() as u64,
                icon::COLUMNS,
                "header fields",
            ),
            count_metric(
                "Typed columns",
                typed as u64,
                icon::SCHEMA,
                "inferred beyond text",
            ),
            count_metric(
                "Nullable columns",
                nullable as u64,
                icon::FIELD_OPTIONAL,
                "hold an empty field",
            ),
        ]
    }
}

/// The host-owned Open request fields this plugin accepts. It serves only a
/// standalone local file, so a table member is refused.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CsvOpenRequest {
    #[serde(default)]
    table_member: Option<String>,
    #[serde(default)]
    open_budget: Option<CsvOpenBudget>,
}

/// `csv.schema` and a `csv.preview` block request take no parameters.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyRequest {}

/// Refuse what this plugin does not read: remote objects and table members.
fn admit_source(remote: bool, table_member: Option<&str>) -> Result<(), AdapterFailure> {
    if remote || table_member.is_some() {
        Err(AdapterFailure::new("unsupportedSource", "csv-local-file"))
    } else {
        Ok(())
    }
}

/// The frozen CSV Open budget: the request may narrow the defaults, never
/// widen them, and the Worker's Session retention bounds the subject.
fn resolve_open_budget(
    requested: Option<CsvOpenBudget>,
    session_retained_mib: u64,
) -> Result<CsvOpenBudget, AdapterFailure> {
    let mut budget = requested.unwrap_or_default();
    if !budget.is_supported() {
        return Err(AdapterFailure::new("invalidOpenBudget", "csv"));
    }
    let session_limit = session_retained_mib
        .checked_mul(MIB)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "session"))?;
    budget.subject_retained_bytes = budget.subject_retained_bytes.min(session_limit);
    if budget.subject_retained_bytes == 0 {
        return Err(AdapterFailure::new("invalidOpenBudget", "session"));
    }
    Ok(budget)
}

fn parse_csv(
    bytes: &[u8],
    preferred: Option<u8>,
    budget: &CsvOpenBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) -> Result<InferredCsv, AdapterFailure> {
    inspect_with_inference(bytes, preferred, budget, checkpoint).map_err(|error| match error {
        InferenceFailure::Contract(violation) => {
            let failure = AdapterFailure::new("csvContractViolation", violation.rule);
            match violation.explanation {
                Some(explanation) => failure.with_static_developer_detail(explanation),
                None => failure,
            }
        }
        InferenceFailure::Interrupted(failure) => failure,
    })
}

/// What an Open says about its own reading beside the document.
fn open_warnings(
    overview: &CsvOverview,
    dialect: CsvDialect,
    columns: &[InferredColumn],
) -> Vec<String> {
    let mut warnings = Vec::new();
    if overview.column_count < 2 && dialect == CsvDialect::COMMA {
        warnings.push(
            "No delimiter gave every sampled record the same width of two or more fields; the file reads as comma-delimited.".to_owned(),
        );
    }
    if columns.len() > MAX_TABLE_ROWS {
        warnings.push(format!(
            "The Schema page lists the first {MAX_TABLE_ROWS} of {} columns.",
            columns.len()
        ));
    }
    if columns.len() > MAX_ROWS_COLUMNS {
        warnings.push(format!(
            "Sample rows carry the first {MAX_ROWS_COLUMNS} of {} columns; Query reads every column.",
            columns.len()
        ));
    }
    warnings
}

fn value_kind(data_type: &DataType) -> ValueKind {
    match data_type {
        DataType::Boolean => ValueKind::Boolean,
        DataType::Int64 | DataType::Float64 => ValueKind::Number,
        _ => ValueKind::Text,
    }
}

/// The Workbench icons the document names, every one bound by
/// `design/icon-system/bindings/workbench.json`.
mod icon {
    /// The file itself: the target's pictorial mark.
    pub(super) const CSV_FILE: &str = "csvFile";
    pub(super) const DATA_FILE: &str = "dataFile";
    pub(super) const SCHEMA: &str = "schema";
    pub(super) const PREVIEW: &str = "preview";
    pub(super) const RESULTS: &str = "results";
    pub(super) const COLUMNS: &str = "columns";
    pub(super) const FIELD_OPTIONAL: &str = "fieldOptional";
    pub(super) const FIELD_REQUIRED: &str = "fieldRequired";
}

/// The encoded bytes the Columns table's rows may take, so the Schema page
/// stays well inside a retained projection's 2 MiB response.
const COLUMNS_BUDGET_BYTES: usize = 1_536 * 1024;

fn key(label: &str, value: Value) -> KeyValueRow {
    KeyValueRow::new(label, value)
}

/// An inferred type's label beside its Data Type family's mark.
fn type_value(data_type: &DataType) -> Value {
    Value::marked(
        data_type.to_string(),
        DataTypeFamily::of_arrow(data_type).mark_id(),
    )
}

fn open_document(
    session: &CsvSession,
    overview: &DocumentOverviewV1,
    bom: &str,
    record_ending: &str,
) -> InspectionDocumentV1 {
    let columns = session.columns.len() as u64;
    let [column_count, typed, nullable] = session.schema_metrics();
    let delimiter = session.dialect.delimiter_name();
    let rows = count_metric("Rows", session.rows, icon::RESULTS, "validated records");
    let mut overview_blocks = vec![
        metrics(
            "Shape",
            icon::CSV_FILE,
            vec![rows, column_count, typed, nullable],
        ),
        badges(
            icon::CSV_FILE,
            vec![
                badge(CSV_CONTRACT_ID, BadgeTone::Info),
                badge(format!("{delimiter}-delimited"), BadgeTone::Neutral),
                badge("inferred schema", BadgeTone::Neutral),
            ],
        ),
        local_file_properties(overview, &session.source, icon::DATA_FILE),
        properties(
            "Read contract",
            icon::CSV_FILE,
            vec![
                key("Contract", Value::text(CSV_CONTRACT_ID)),
                key("Encoding", Value::text("UTF-8")),
                key("Byte order mark", Value::text(bom)),
                key("Delimiter", Value::text(format!("{delimiter} (detected)"))),
                key("Quoting", Value::text("double quote; doubled-quote escape")),
                key(
                    "Header row",
                    Value::text("first record; unique, non-empty names required"),
                ),
                key("Record ending", Value::text(record_ending)),
                key("Empty field", Value::text("missing value (NULL)")),
                key("Rows scanned for inference", Value::count(session.rows)),
            ],
        ),
    ];
    overview_blocks.extend(open_caveats(&overview.warnings));
    let hint = session
        .schema
        .fields()
        .iter()
        .take(MAX_ROWS_COLUMNS)
        .map(|field| table_column(field.name(), field.name(), value_kind(field.data_type())))
        .collect();
    let sample = embedded_rows(
        "First rows",
        icon::PREVIEW,
        operation_of(FORMAT, "csv.preview"),
        Some(hint),
    );
    let landing = document_page(
        "overview",
        "Overview",
        icon::CSV_FILE,
        "CSV file",
        overview_blocks,
    );
    let schema = Page {
        load: Some(operation_of(FORMAT, "csv.schema")),
        ..document_section("schema", "Schema", icon::SCHEMA, vec![])
    };
    let sample = document_section("sample", "Sample rows", icon::PREVIEW, vec![sample]);
    document_from_pages(
        &overview.source_name,
        [
            (landing, None),
            (schema, Some(columns)),
            (sample, Some(session.rows)),
        ],
    )
}

/// Header text as a document text value: cut at a character boundary to the
/// text bound, marking a cut with an ellipsis.
fn text_value(value: &str) -> Value {
    Value::text(bounded_utf8(value, MAX_TEXT_BYTES))
}

/// The Schema page `csv.schema` projects from the retained Session: the
/// inferred schema's shape as a metric strip, then the Columns table, one
/// flat row per column with its inferred type, whether it held an empty
/// field (its row drawn with the optional or required companion), how many
/// and its first value. The rows stop at the table's row and byte bounds.
fn schema_page(session: &CsvSession) -> Page {
    let total = session.columns.len();
    let mut rows = BoundedJsonRows::new(MAX_TABLE_ROWS, COLUMNS_BUDGET_BYTES);
    for (index, column) in session.columns.iter().take(MAX_TABLE_ROWS).enumerate() {
        let field_icon = if column.nullable {
            icon::FIELD_OPTIONAL
        } else {
            icon::FIELD_REQUIRED
        };
        let row = root_tree_row(
            format!("c{index}"),
            field_icon,
            vec![
                text_value(&column.name),
                type_value(&column.data_type),
                Value::boolean(column.nullable),
                Value::count(column.empty_values),
                match &column.sample {
                    Some(sample) if column.sample_truncated => text_value(&format!("{sample}…")),
                    Some(sample) => text_value(sample),
                    None => Value::absent("no non-empty value"),
                },
            ],
        );
        if !rows.try_push(row) {
            break;
        }
    }
    let rows = rows.into_rows();
    let listed = rows.len();
    let [columns, typed, nullable] = session.schema_metrics();
    let rows_scanned = count_metric(
        "Rows scanned",
        session.rows,
        icon::RESULTS,
        "every validated record",
    );
    let mut blocks = vec![
        metrics(
            "Inferred schema",
            icon::SCHEMA,
            vec![columns, typed, nullable, rows_scanned],
        ),
        expanded_tree_table(
            "Columns",
            icon::SCHEMA,
            vec![
                table_column("name", "Column", ValueKind::Text),
                table_column("type", "Inferred type", ValueKind::Text),
                table_column("nullable", "Nullable", ValueKind::Boolean),
                table_column("empty", "Empty fields", ValueKind::Number),
                table_column("sample", "Sample value", ValueKind::Text),
            ],
            rows,
            (listed < total).then_some(total as u64),
        ),
    ];
    if listed < total {
        blocks.push(warnings(vec![format!(
            "The Columns table lists the first {listed} of {total} columns; Query reads every column."
        )]));
    }
    document_section("schema", "Schema", icon::SCHEMA, blocks)
}

impl CsvAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: SessionStore::new(admission),
        }
    }
}

impl CsvFunctions for CsvAdapter {
    fn open(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let request = decode::<CsvOpenRequest>(&job.private_request, "csv-open")?;
        let source_started = Instant::now();
        let source = job
            .source
            .as_ref()
            .cloned()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "source"))?;
        admit_source(source.is_remote(), request.table_member.as_deref())?;
        let file = source
            .local_standalone_file()
            .map_err(source_access_failure)?;
        let budget =
            resolve_open_budget(request.open_budget, job.read_policy.session_retained_mib)?;
        let open = OpenScope::for_job(&job, &context)?;
        let deadline = open.deadline()?;
        open.begin_capture()?;
        let local = open.measure(WorkerTimingStage::OpenSource, source_started, || {
            LocalSource::observe(&file)
        })?;
        if local.stamp().bytes > budget.source_bytes {
            return Err(AdapterFailure::new("openSourceByteLimit", "csv"));
        }
        let bytes = open.capture_local(&local, deadline)?;
        let InferredCsv {
            dialect,
            overview,
            columns,
        } = open.validate_capture(&local, || {
            let preferred = local
                .path()
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("tsv"))
                .then_some(b'\t');
            parse_csv(&bytes, preferred, &budget, &mut || {
                open.checkpoint(deadline)
            })
        })?;
        let (session, private_result) =
            open.measure(WorkerTimingStage::OpenDocument, Instant::now(), || {
                let schema = inferred_schema(&columns);
                let document_overview = local_file_overview(
                    open.session_id(),
                    &local,
                    None,
                    open_warnings(&overview, dialect, &columns),
                    query_columns(&schema),
                );
                let revision = &document_overview.source_revision;
                let session = CsvSession {
                    source_reference: source.source_reference().to_owned(),
                    schema,
                    query_revision: query_revision(revision),
                    source_revision: revision.clone(),
                    source: local,
                    dialect,
                    rows: overview.row_count,
                    columns,
                };
                let document = open_document(
                    &session,
                    &document_overview,
                    overview.bom,
                    overview.record_ending,
                );
                let private_result = encode_open_document(document_overview, document)?;
                Ok((session, private_result))
            })?;
        let retained_bytes = retained_bytes(&session);
        if retained_bytes > budget.subject_retained_bytes {
            return Err(AdapterFailure::new("sessionRetentionLimit", "csv"));
        }
        open.publish(&self.sessions, retained_bytes, session, private_result)
    }

    fn preview(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let (_, window) = decode_rows_request::<EmptyRequest>(&job.private_request, "csv-preview")?;
        let (session, read) = LiveReadScope::start_local(
            &job,
            &context,
            &self.sessions,
            "csv-preview",
            CsvSession::binding,
        )?;
        let (schema, projection) = rows_schema_prefix(&session.schema);
        let reader = datafusion::arrow::csv::ReaderBuilder::new(Arc::clone(&session.schema))
            .with_header(true)
            .with_delimiter(session.dialect.delimiter)
            .with_quote(b'"')
            .with_batch_size(READ_BATCH_ROWS)
            .with_projection(projection)
            .build(BufReader::new(session.source.reader()))
            .map_failure_with_cause(
                "previewFailed",
                "csv",
                &context,
                DeveloperDetailStorage::Owned,
            )?;
        let warnings = if session.columns.len() > MAX_ROWS_COLUMNS {
            vec![format!(
                "This window carries the first {MAX_ROWS_COLUMNS} of {} columns.",
                session.columns.len()
            )]
        } else {
            Vec::new()
        };
        read.rows(
            reader,
            schema,
            RowsWindow::whole_source(
                window.offset,
                window.limit,
                session.rows,
                session.columns.len() as u64,
                &warnings,
            ),
            job.result_policy.payload_bytes,
            &session.source,
            |cause| {
                AdapterFailure::new("previewFailed", "csv")
                    .with_static_developer_detail(row_decode_detail(&cause))
            },
        )
    }

    fn query(
        &self,
        session_id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        let (session, scope) = LocalQueryScope::bind(
            &self.sessions,
            session_id,
            request,
            "csv-query",
            CsvSession::binding,
        )?;
        Ok(scope.table(
            |source| csv_table_provider(source, &session.schema, session.dialect),
            &session.source_revision,
            &session.query_revision,
            "target.csv.session.v1",
        ))
    }

    /// `csv.schema`: the inferred columns, from the retained Session.
    fn schema(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        decode::<EmptyRequest>(&request.private_request, "csv-schema")?;
        let session = self.sessions.get(&request.session_id, "csv-schema")?;
        page_result(schema_page(&session))
    }
}

fn csv_table_provider(
    source: &LocalSource,
    schema: &SchemaRef,
    dialect: CsvDialect,
) -> Arc<dyn TableProvider> {
    // A required Header and multiline quoted fields under csv-standard-v1.
    let options = CsvOptions {
        has_header: Some(true),
        delimiter: dialect.delimiter,
        quote: b'"',
        escape: None,
        comment: None,
        newlines_in_values: Some(true),
        ..CsvOptions::default()
    };
    local_file_table(source, Arc::clone(schema), move |schema| {
        CsvSource::new(schema).with_csv_options(options.clone())
    })
}

/// An upper estimate of one Session's retained heap.
fn retained_bytes(session: &CsvSession) -> u64 {
    let columns = session
        .columns
        .iter()
        .map(|column| column.name.len() + column.sample.as_ref().map_or(0, String::len) + 128)
        .sum::<usize>();
    estimate_retained_session::<CsvSession>(
        [
            columns,
            session.source_revision.len(),
            session.query_revision.len(),
            session.source.path().as_os_str().len(),
            session.source_reference.len(),
        ]
        .map(|bytes| bytes as u64),
    )
    .saturating_mul(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::arrow::record_batch::RecordBatch;
    use datafusion::common::Result as DataFusionResult;
    use prisena_format_plugin_contract::grpc_wire::OwnerReference;
    use prisena_model::document::{Block, BlockTool, KeyValuesLayout, TreeTableRow};
    use prisena_plugin_sdk::plugin::PluginSessions;

    #[test]
    fn csv_validation_preserves_the_open_checkpoint_failure() {
        let mut content = b"key\n".to_vec();
        content.extend_from_slice(&b"value\n".repeat(4096));
        for expected in [
            AdapterFailure::canceled(),
            AdapterFailure::new("openDeadlineExceeded", "open"),
        ] {
            let failure = parse_csv(&content, None, &CsvOpenBudget::default(), &mut || {
                Err(expected.clone())
            })
            .err()
            .expect("the validation checkpoint must stop the scan");
            assert_eq!(
                (failure.code, failure.subject),
                (expected.code, expected.subject)
            );
        }
    }

    #[test]
    fn malformed_csv_preserves_the_selected_leaf_explanation() {
        let failure = parse_csv(
            b"name,name\n1,2\n",
            None,
            &CsvOpenBudget::default(),
            &mut || Ok(()),
        )
        .err()
        .expect("duplicate Header names refuse Open");
        assert_eq!(failure.code, "csvContractViolation");
        assert_eq!(failure.subject, "header");
        let control =
            AdapterFailure::new("test", "operation").with_static_developer_detail("enabled");
        if control.developer_detail().is_some() {
            assert_eq!(
                failure.developer_detail().unwrap().message(),
                "csv-standard-v1 requires unique Header names"
            );
        } else {
            assert!(failure.developer_detail().is_none());
        }
    }

    /// Exercise the real generated Functions -> Plugin -> adapter seam. This
    /// test-only core does not opt the repository CSV adapter into a new policy.
    #[test]
    fn generated_wrapper_forwards_the_compiled_local_profile_and_defaults_to_none() {
        use prisena_format_worker_runtime::LocalExecutionResourceProfile;
        use prisena_plugin_sdk::adapter::{
            DefaultFormatAdapter, LocalExecutionOptions, LocalLiveReadProfile,
        };

        fn profile() -> LocalLiveReadProfile {
            LocalLiveReadProfile {
                resources: LocalExecutionResourceProfile::new(8, 1).unwrap(),
                execution: LocalExecutionOptions {
                    executor_threads: 1,
                    target_partitions: 1,
                    batch_size: 2,
                    enforce_batch_size_in_joins: true,
                },
            }
        }
        struct ProfiledCsv(CsvAdapter);
        impl PluginSessions for ProfiledCsv {
            fn release_session(&self, session_id: &str) {
                self.0.release_session(session_id);
            }
            fn release_owner(&self, owner: &OwnerReference) {
                self.0.release_owner(owner);
            }
        }
        impl CsvFunctions for ProfiledCsv {
            fn local_live_read_profile(&self, operation_key: &str) -> Option<LocalLiveReadProfile> {
                (operation_key == "csv.preview.v1").then(profile)
            }
            fn open(
                &self,
                job: AdapterJob,
                context: JobExecutionContext,
            ) -> Result<AdapterResult, AdapterFailure> {
                self.0.open(job, context)
            }
            fn preview(
                &self,
                job: AdapterJob,
                context: JobExecutionContext,
            ) -> Result<AdapterResult, AdapterFailure> {
                self.0.preview(job, context)
            }
            fn query(
                &self,
                session_id: &str,
                request: QueryTableRequest<'_>,
            ) -> Result<QueryTable, AdapterFailure> {
                self.0.query(session_id, request)
            }
            fn schema(
                &self,
                request: RetainedProjectionRequest,
            ) -> Result<AdapterResult, AdapterFailure> {
                self.0.schema(request)
            }
        }
        let admission = Arc::new(SessionAdmission::default());
        assert_eq!(
            create(Arc::clone(&admission)).local_live_read_profile("csv.preview.v1"),
            None
        );
        let generated = declaration::CsvPlugin(ProfiledCsv(CsvAdapter::new(admission)));
        assert_eq!(
            generated.local_live_read_profile("csv.preview.v1"),
            Some(profile())
        );
        assert_eq!(generated.local_live_read_profile("csv.query.v1"), None);
    }

    /// A Session over `file` as though a grant delivered it at `path`.
    fn session_over(file: std::fs::File, path: &str, columns: Vec<InferredColumn>) -> CsvSession {
        CsvSession {
            source: LocalSource::for_tests(file, path),
            ..session(columns)
        }
    }

    fn session(columns: Vec<InferredColumn>) -> CsvSession {
        // Documents never read the source, so any open regular file serves.
        let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        CsvSession {
            source_reference: "source-1".into(),
            source: LocalSource::for_tests(
                std::fs::File::open(manifest).unwrap(),
                "/tmp/people.csv",
            ),
            source_revision: "rev·1".into(),
            query_revision: "revision-1".into(),
            dialect: CsvDialect::COMMA,
            rows: 2,
            schema: inferred_schema(&columns),
            columns,
        }
    }

    fn column(
        name: &str,
        data_type: DataType,
        nullable: bool,
        sample: Option<&str>,
    ) -> InferredColumn {
        InferredColumn {
            name: name.into(),
            data_type,
            nullable,
            values: 2,
            empty_values: u64::from(nullable),
            sample: sample.map(str::to_owned),
            sample_truncated: false,
        }
    }

    fn people() -> CsvSession {
        session(vec![
            column("id", DataType::Int64, false, Some("1")),
            column("name", DataType::Utf8, true, Some("Ada")),
        ])
    }

    fn overview() -> DocumentOverviewV1 {
        DocumentOverviewV1 {
            session_id: "session-1".into(),
            source_name: "people.csv".into(),
            source_path: "/tmp/people.csv".into(),
            source_revision: "rev·1".into(),
            file_size: Some(47),
            modified_at: Some("2026-09-27T00:00:00.000Z".into()),
            warnings: Vec::new(),
            query_columns: Vec::new(),
            query_tables: Vec::new(),
            query_catalog: None,
        }
    }

    #[test]
    fn the_open_document_has_an_overview_a_deferred_schema_and_a_sample() {
        let session = people();
        let overview = overview();
        let document = open_document(&session, &overview, "absent", "LF");
        document.validate().unwrap();
        let ids = document
            .pages
            .iter()
            .map(|page| page.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(ids, ["overview", "schema", "sample"]);
        assert_eq!(
            document.pages[1]
                .load
                .as_ref()
                .map(|load| load.function_id.as_str()),
            Some("csv.schema")
        );
        let Block::Rows {
            operation,
            columns_hint,
            ..
        } = &document.pages[2].blocks[0]
        else {
            panic!("the sample page is one rows block");
        };
        assert_eq!(operation.function_id, "csv.preview");
        let hint = columns_hint.as_ref().unwrap();
        assert_eq!(hint[0].kind, ValueKind::Number);
        assert_eq!(hint[1].id, "name");
        assert_eq!(document.outline[1].count, Some(2));
        let wire = serde_json::to_string(&document).unwrap();
        assert!(wire.contains("csv-standard-v1") && wire.contains("comma (detected)"));
        // The file's own facts are the Properties Tool's (ADR-0156,
        // ADR-0158); the Shape figures and the contract's badges stay on the
        // landing page.
        let landing = &document.pages[0];
        assert_eq!(landing.kind.as_deref(), Some("CSV file"));
        let in_properties = landing
            .blocks
            .iter()
            .filter(|block| block.tool() == BlockTool::Properties)
            .filter_map(|block| match block {
                Block::KeyValues { title, .. } => title.as_deref(),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(in_properties, ["Source", "Read contract"]);
    }

    fn columns_table(page: &Page) -> (&[TreeTableRow], Option<u64>) {
        page.blocks
            .iter()
            .find_map(|block| match block {
                Block::TreeTable { rows, total, .. } => Some((rows.as_slice(), *total)),
                _ => None,
            })
            .expect("the schema page holds the Columns table")
    }

    #[test]
    fn the_schema_page_lists_inferred_columns_within_the_table_bound() {
        let page = schema_page(&people());
        prisena_plugin_sdk::document_support::encode_document_page(page.clone()).unwrap();
        let Block::KeyValues {
            rows: tiles,
            layout: Some(KeyValuesLayout::Metrics),
            ..
        } = &page.blocks[0]
        else {
            panic!("the schema page opens with its metric strip");
        };
        assert_eq!(
            tiles
                .iter()
                .map(|row| (row.label.as_str(), row.value.clone()))
                .collect::<Vec<_>>(),
            [
                ("Columns", Value::count(2)),
                ("Typed columns", Value::count(1)),
                ("Nullable columns", Value::count(1)),
                ("Rows scanned", Value::count(2)),
            ]
        );
        let (rows, total) = columns_table(&page);
        // Flat rows: every column a root, drawn with its cardinality.
        assert!(
            rows.iter()
                .all(|row| row.depth == 1 && row.parent_id.is_none())
        );
        assert_eq!(
            rows.iter()
                .map(|row| row.icon.as_deref())
                .collect::<Vec<_>>(),
            [Some("fieldRequired"), Some("fieldOptional")]
        );
        assert_eq!(
            rows[0].cells[1],
            Value::marked("Int64", "storage.data-type.number")
        );
        assert_eq!(
            rows[1].cells[1],
            Value::marked("Utf8", "storage.data-type.text")
        );
        assert_eq!(rows[1].cells[2], Value::boolean(true));
        assert_eq!(total, None);

        let wide = session(
            (0..MAX_TABLE_ROWS + 3)
                .map(|index| column(&format!("c{index}"), DataType::Utf8, false, None))
                .collect(),
        );
        let page = schema_page(&wide);
        prisena_plugin_sdk::document_support::encode_document_page(page.clone()).unwrap();
        let (rows, total) = columns_table(&page);
        assert_eq!(rows.len(), MAX_TABLE_ROWS);
        assert_eq!(total, Some(MAX_TABLE_ROWS as u64 + 3));
        assert_eq!(rows[0].cells[4], Value::absent("no non-empty value"));
        assert!(
            matches!(page.blocks.last(), Some(Block::Warnings { items, .. })
            if items[0].starts_with(&format!("The Columns table lists the first {MAX_TABLE_ROWS} of")))
        );
        assert_eq!(rows_schema_prefix(&wide.schema).1.len(), MAX_ROWS_COLUMNS);

        // Long header names meet the byte budget first, and are cut to the
        // text bound.
        let long = session(
            (0..1_000)
                .map(|index| {
                    column(
                        &format!("{index}{}", "n".repeat(8_000)),
                        DataType::Utf8,
                        false,
                        None,
                    )
                })
                .collect(),
        );
        let page = schema_page(&long);
        let encoded =
            prisena_plugin_sdk::document_support::encode_document_page(page.clone()).unwrap();
        assert!(encoded.len() <= 2 * 1024 * 1024);
        let (rows, total) = columns_table(&page);
        assert!(rows.len() < 1_000);
        assert_eq!(total, Some(1_000));
        assert!(
            matches!(&rows[0].cells[0], Value::Text { value, .. } if value.len() <= MAX_TEXT_BYTES && value.ends_with('…'))
        );
    }

    #[test]
    fn the_document_draws_its_icons_and_type_marks_from_the_registry() {
        use prisena_plugin_sdk::document_support::drawn::Glyphs;
        let session = people();
        let overview = overview();
        let document = open_document(&session, &overview, "absent", "LF");
        let mut glyphs = Glyphs::default();
        glyphs.outline(&document.outline);
        document.pages.iter().for_each(|page| glyphs.page(page));
        glyphs.page(&schema_page(&session));
        assert_eq!(
            document
                .outline
                .iter()
                .map(|node| node.icon.as_deref())
                .collect::<Vec<_>>(),
            [Some("csvFile"), Some("schema"), Some("preview")]
        );
        let Block::KeyValues {
            rows,
            layout: Some(KeyValuesLayout::Metrics),
            ..
        } = &document.pages[0].blocks[0]
        else {
            panic!("the Overview opens with its shape as metrics");
        };
        assert_eq!(rows[0].label, "Rows");
        assert!(
            rows.iter()
                .all(|row| row.icon.is_some() && row.detail.is_some())
        );
        assert!(
            glyphs
                .marks
                .contains(&"storage.data-type.number".to_owned())
        );
        assert!(glyphs.assert_resolved(crate::MANIFEST.levels) >= 15);
    }

    #[test]
    fn remote_sources_and_table_members_are_refused() {
        assert!(admit_source(false, None).is_ok());
        for (remote, member) in [(true, None), (false, Some("member.csv")), (true, Some("x"))] {
            assert_eq!(
                admit_source(remote, member).unwrap_err(),
                AdapterFailure::new("unsupportedSource", "csv-local-file")
            );
        }
        assert!(decode::<CsvOpenRequest>(br#"{}"#, "csv-open").is_ok());
        assert!(decode::<CsvOpenRequest>(br#"{"tableMember":"m"}"#, "csv-open").is_ok());
        assert!(decode::<CsvOpenRequest>(br#"{"rowCount":1}"#, "csv-open").is_err());
    }

    #[test]
    fn the_open_budget_may_narrow_but_never_widen() {
        let defaults = CsvOpenBudget::default();
        assert_eq!(resolve_open_budget(None, 256).unwrap(), defaults);
        assert_eq!(
            resolve_open_budget(None, 1).unwrap().subject_retained_bytes,
            MIB
        );
        let wider = CsvOpenBudget {
            source_bytes: defaults.source_bytes + 1,
            ..defaults.clone()
        };
        assert!(resolve_open_budget(Some(wider), 256).is_err());
        let zero = CsvOpenBudget {
            records: 0,
            ..defaults
        };
        assert!(resolve_open_budget(Some(zero), 256).is_err());
    }

    async fn query(session: &CsvSession, sql: &str) -> DataFusionResult<Vec<RecordBatch>> {
        let context = datafusion::prelude::SessionContext::new();
        let table = csv_table_provider(&session.source, &session.schema, session.dialect);
        context.register_table("data", table)?;
        context.sql(sql).await?.collect().await
    }

    #[tokio::test]
    async fn query_scans_the_opened_object_until_it_changes_in_place() {
        use datafusion::arrow::array::AsArray as _;
        use datafusion::arrow::datatypes::{Int32Type, Int64Type};
        use std::io::Write as _;

        let directory =
            std::env::temp_dir().join(format!("prisena-csv-query-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("people.csv");
        std::fs::write(&path, "id,name\n1,Ada\n2,\"Grace\nHopper\"\n").unwrap();
        let session = session_over(
            std::fs::File::open(&path).unwrap(),
            path.to_str().unwrap(),
            vec![
                column("id", DataType::Int64, false, Some("1")),
                column("name", DataType::Utf8, false, Some("Ada")),
            ],
        );
        // Another file renamed over the path is another object: the Session
        // still reads the one it opened, quoted line break included.
        let mut original = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        let replacement = directory.join("replacement.csv");
        std::fs::write(&replacement, "id,name\n40,Zed\n").unwrap();
        std::fs::rename(&replacement, &path).unwrap();
        let batches = query(
            &session,
            "SELECT sum(id) AS total, max(length(name)) AS longest FROM data",
        )
        .await
        .unwrap();
        assert_eq!(batches[0].column(0).as_primitive::<Int64Type>().value(0), 3);
        assert_eq!(
            batches[0].column(1).as_primitive::<Int32Type>().value(0),
            12
        );
        // Changing that object in place fails the scan with the change.
        original.write_all(b"3,Linus\n").unwrap();
        original.sync_all().unwrap();
        let failure = query(&session, "SELECT count(*) FROM data")
            .await
            .unwrap_err();
        assert!(failure.to_string().contains("sourceChanged:revision"));
        assert_eq!(
            session.source.ensure_unchanged().unwrap_err(),
            AdapterFailure::new("sourceChanged", "revision")
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
