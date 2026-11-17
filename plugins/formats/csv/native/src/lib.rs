//! The `csv` plugin's native adapter: the first plugin presented entirely
//! through the Inspection Document (ADR-0155 P5), with no frontend module.
//!
//! Open validates one local standalone file under the `csv-standard-v1`
//! contract of `prisena-csv` (UTF-8 with at most one BOM, a detected
//! delimiter, double-quote quoting, a required unique Header, strict width,
//! one record-ending style) within the frozen Open budget and deadline,
//! infers a typed schema over every validated record, publishes a Session
//! and returns a document with three pages:
//!
//! - **Overview**: the file's shape as a metric strip, then source identity
//!   and the read contract;
//! - **Schema**: deferred; `csv.schema` projects the inferred columns from
//!   the retained Session with no source read, each type beside its Data
//!   Type family's mark;
//! - **Sample rows**: a `rows` block bound to `csv.preview`, a live read of
//!   one bounded window through the Arrow CSV reader.
//!
//! Pages, cards, tiles and Outline rows name their Workbench icons (the file
//! `csvFile`, `dataFile`, `schema`, `preview`), as the Parquet plugin's
//! `document.rs` does.
//!
//! Every read is of the file the Host opened for the Open and delivered as a
//! descriptor (ADR-0165): the Session holds it as a [`LocalSource`], and
//! Preview and Query read that object at explicit positions, checked
//! against the revision its `fstat` stated at Open. Query scans it through
//! DataFusion's CSV source with the detected dialect and the inferred
//! schema, so it runs through the shared Query executor unchanged. Remote
//! sources and table members are refused.
//!
//! `CsvAdapter` implements the `CsvFunctions` trait the generator renders
//! from `plugins/formats/csv/plugin.json` into `declaration.generated.rs`.

use std::fmt;
use std::io::BufReader;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::catalog::{Session, TableProvider};
use datafusion::common::Result as DataFusionResult;
use datafusion::config::CsvOptions;
use datafusion::datasource::TableType;
use datafusion::datasource::physical_plan::{CsvSource, FileScanConfigBuilder};
use datafusion::datasource::source::DataSourceExec;
use datafusion::logical_expr::Expr;
use datafusion::physical_plan::ExecutionPlan;
use prisena_csv::infer::{CsvTypeInference, InferredColumn, inferred_schema};
use prisena_csv::{
    CSV_CONTRACT_ID, CsvDialect, CsvOpenBudget, CsvOverview, csv_bom, detect_csv_dialect,
    inspect_csv_reader_with, read_header,
};
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, AdapterSourceAuthority, JobExecutionContext,
    RetainedProjectionRequest,
};
use prisena_model::DataTypeFamily;
use prisena_model::document::{
    Badge, BadgeTone, Block, BlockTool, Breadcrumb, DocumentOverviewV1, InspectionDocumentV1,
    KeyValueRow, KeyValuesLayout, MAX_ROWS_COLUMNS, MAX_TABLE_ROWS, MAX_TEXT_BYTES, OutlineNode,
    Page, TableColumn, TreeTableExpansion, TreeTableRow, Value, ValueKind,
};
use prisena_plugin_sdk::adapter::{
    GuardFuture, QueryTable, QueryTableGuard, QueryTableRequest, WorkerTimingStage,
};
use prisena_plugin_sdk::document_support::{
    BoundedJsonRows, RowsWindow, bounded_utf8, decode_rows_request, encode_document_page,
    encode_open_document, encode_rows_frame, operation_of, query_columns,
};
use prisena_plugin_sdk::local_source::LocalSource;
use prisena_plugin_sdk::plugin::PluginSessions;
use prisena_plugin_sdk::plugin_support::{decode, query_revision, source_access_failure};
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::SessionStore;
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
/// Visitor outcomes that end the validating scan early.
const CANCELED: &str = "canceled";
const DEADLINE: &str = "deadline";

/// Which `csv-standard-v1` rule a validation message names, as a bounded
/// failure subject; the message itself is not a wire identifier.
fn contract_subject(message: &str) -> &'static str {
    let message = message.to_ascii_lowercase();
    if message.contains("header") {
        "header"
    } else if message.contains("utf-8") || message.contains("bom") {
        "encoding"
    } else if message.contains("record ending") || message.contains("bare cr") {
        "record-ending"
    } else if message.contains("quoted field") {
        "quoting"
    } else if message.contains("policy") {
        "open-budget"
    } else {
        "record"
    }
}

#[track_caller]
fn csv_validation_failure(message: &str) -> AdapterFailure {
    let failure = AdapterFailure::new("csvContractViolation", contract_subject(message));
    let explanation = match message {
        "csv-standard-v1 requires unique Header names"
        | "csv-standard-v1 requires a non-empty Header and names"
        | "CSV source ends inside a quoted field"
        | "csv-standard-v1 accepts UTF-8 only"
        | "CSV record count exceeds Open policy"
        | "CSV field exceeds Open byte policy" => message,
        // The in-memory leaf reports CSV record positions, parser rules and
        // width differences. Keep the shape without relaying parser prose.
        _ if message.starts_with("CSV Header is malformed: ") => {
            return failure.with_static_developer_detail("The CSV Header could not be parsed");
        }
        _ if message.starts_with("CSV record is malformed: ") => {
            return failure.with_static_developer_detail("A CSV record could not be parsed");
        }
        _ => return failure,
    };
    failure.with_developer_detail(explanation)
}

pub(crate) struct CsvAdapter {
    sessions: SessionStore<CsvSession>,
}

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
    /// The prefix of the inferred schema a `rows` window carries.
    fn window_schema(&self) -> (SchemaRef, Vec<usize>) {
        let indices = (0..self.columns.len().min(MAX_ROWS_COLUMNS)).collect::<Vec<_>>();
        let fields = indices
            .iter()
            .map(|index| self.schema.field(*index).clone())
            .collect::<Vec<Field>>();
        (Arc::new(Schema::new(fields)), indices)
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
    let maximum = CsvOpenBudget::default();
    let mut budget = requested.unwrap_or_else(|| maximum.clone());
    let pairs = [
        (
            budget.subject_retained_bytes,
            maximum.subject_retained_bytes,
        ),
        (budget.source_bytes, maximum.source_bytes),
        (budget.header_fields, maximum.header_fields),
        (budget.records, maximum.records),
        (budget.field_bytes, maximum.field_bytes),
    ];
    if pairs
        .iter()
        .any(|(value, maximum)| *value == 0 || value > maximum)
    {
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

/// The observed modification time as the Overview states it.
fn modified_at(source: &LocalSource) -> String {
    chrono::DateTime::<chrono::Utc>::from(source.modified())
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// What an Open learns from the captured bytes alone.
struct ParsedCsv {
    dialect: CsvDialect,
    overview: CsvOverview,
    columns: Vec<InferredColumn>,
}

/// Validate the captured bytes under `csv-standard-v1` and infer every
/// column's type. `checkpoint` runs every 4,096 records and may stop the
/// scan with [`CANCELED`] or [`DEADLINE`].
fn parse_csv(
    bytes: &[u8],
    preferred: Option<u8>,
    budget: &CsvOpenBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), &'static str>,
) -> Result<ParsedCsv, AdapterFailure> {
    let (offset, bom) = csv_bom(bytes.get(..4).unwrap_or(bytes)).map_err(|_| {
        AdapterFailure::new("csvContractViolation", "encoding")
            .with_static_developer_detail("csv-standard-v1 accepts UTF-8 only")
    })?;
    let body = &bytes[offset as usize..];
    let dialect = detect_csv_dialect(body, preferred);
    // The Header names the inference's columns; a malformed one fails the
    // validating scan below, which reports it.
    let header = read_header(body, dialect).unwrap_or_default();
    let mut inference = CsvTypeInference::new(&header);
    let staged =
        inspect_csv_reader_with(body, bytes.len() as u64, bom, budget, dialect, |record| {
            if inference.records() % 4_096 == 4_095 {
                checkpoint().map_err(str::to_owned)?;
            }
            inference.observe(record.iter());
            Ok(())
        })
        .map_err(|message| match message.as_str() {
            CANCELED => AdapterFailure::canceled(),
            DEADLINE => AdapterFailure::new("openDeadlineExceeded", "open"),
            message => csv_validation_failure(message),
        })?;
    Ok(ParsedCsv {
        dialect,
        overview: staged.subject.overview().clone(),
        columns: inference.finish(),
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

/// The Arrow schema a Query reads: every column, its inferred type, and
/// nullability wherever an empty field occurred.
fn type_label(data_type: &DataType) -> &'static str {
    match data_type {
        DataType::Boolean => "Boolean",
        DataType::Int64 => "Int64",
        DataType::Float64 => "Float64",
        _ => "Utf8",
    }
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

fn outline(id: &str, label: &str, icon: &str, count: Option<u64>) -> OutlineNode {
    OutlineNode {
        id: id.into(),
        label: label.into(),
        icon: Some(icon.into()),
        page_id: Some(id.into()),
        count,
        ..OutlineNode::default()
    }
}

/// An inferred type's label beside its Data Type family's mark.
fn type_value(data_type: &DataType) -> Value {
    Value::marked(
        type_label(data_type),
        DataTypeFamily::of_arrow(data_type).mark_id(),
    )
}

/// The facts an Open publishes in its document besides the retained Session.
struct OpenFacts<'a> {
    overview: &'a DocumentOverviewV1,
    session: &'a CsvSession,
    bom: &'static str,
    record_ending: &'static str,
    warnings: &'a [String],
}

fn open_document(facts: OpenFacts<'_>) -> InspectionDocumentV1 {
    let session = facts.session;
    let columns = session.columns.len() as u64;
    let typed = session
        .columns
        .iter()
        .filter(|column| column.data_type != DataType::Utf8)
        .count() as u64;
    let nullable = session
        .columns
        .iter()
        .filter(|column| column.nullable)
        .count() as u64;
    let delimiter = session.dialect.delimiter_name();
    let mut overview_blocks = vec![
        // The file's shape, the metric strip the Overview opens with.
        Block::KeyValues {
            title: Some("Shape".into()),
            rows: vec![
                key("Rows", Value::count(session.rows))
                    .with_icon(icon::RESULTS)
                    .with_detail("validated records"),
                key("Columns", Value::count(columns))
                    .with_icon(icon::COLUMNS)
                    .with_detail("header fields"),
                key("Typed columns", Value::count(typed))
                    .with_icon(icon::SCHEMA)
                    .with_detail("inferred beyond text"),
                key("Nullable columns", Value::count(nullable))
                    .with_icon(icon::FIELD_OPTIONAL)
                    .with_detail("hold an empty field"),
            ],
            tool: None,
            layout: Some(KeyValuesLayout::Metrics),
            icon: Some(icon::CSV_FILE.into()),
            tone: None,
            provenance: None,
        },
        Block::Badges {
            items: vec![
                Badge {
                    label: CSV_CONTRACT_ID.into(),
                    tone: BadgeTone::Info,
                },
                Badge {
                    label: format!("{delimiter}-delimited"),
                    tone: BadgeTone::Neutral,
                },
                Badge {
                    label: "inferred schema".into(),
                    tone: BadgeTone::Neutral,
                },
            ],
            tool: None,
            icon: Some(icon::CSV_FILE.into()),
            tone: None,
            provenance: None,
        },
        Block::KeyValues {
            title: Some("Source".into()),
            rows: vec![
                key("Path", Value::path(&facts.overview.source_path)),
                key("Size", Value::bytes(session.source.stamp().bytes)),
                key("Revision", Value::revision(&facts.overview.source_revision)),
                key("Modified", Value::timestamp(modified_at(&session.source))),
            ],
            // The file's own facts are the Properties Tool's (ADR-0158).
            tool: Some(BlockTool::Properties),
            layout: None,
            icon: Some(icon::DATA_FILE.into()),
            tone: None,
            provenance: None,
        },
        Block::KeyValues {
            title: Some("Read contract".into()),
            rows: vec![
                key("Contract", Value::text(CSV_CONTRACT_ID)),
                key("Encoding", Value::text("UTF-8")),
                key("Byte order mark", Value::text(facts.bom)),
                key("Delimiter", Value::text(format!("{delimiter} (detected)"))),
                key("Quoting", Value::text("double quote; doubled-quote escape")),
                key(
                    "Header row",
                    Value::text("first record; unique, non-empty names required"),
                ),
                key("Record ending", Value::text(facts.record_ending)),
                key("Empty field", Value::text("missing value (NULL)")),
                key("Rows scanned for inference", Value::count(session.rows)),
            ],
            tool: Some(BlockTool::Properties),
            layout: None,
            icon: Some(icon::CSV_FILE.into()),
            tone: None,
            provenance: None,
        },
    ];
    if !facts.warnings.is_empty() {
        // What the Open Attempt could not settle is the file's, so the
        // Properties Tool states it with the file's other facts.
        overview_blocks.push(Block::Warnings {
            items: facts.warnings.to_vec(),
            tool: Some(BlockTool::Properties),
            icon: None,
            scope: Some("Open Attempt".into()),
            tone: None,
            provenance: None,
        });
    }
    let (window, _) = session.window_schema();
    let hint = window
        .fields()
        .iter()
        .map(|field| TableColumn {
            id: field.name().clone(),
            label: field.name().clone(),
            kind: value_kind(field.data_type()),
            tone: None,
            level: None,
        })
        .collect::<Vec<_>>();
    InspectionDocumentV1::new(
        facts.overview.source_name.clone(),
        vec![
            outline("overview", "Overview", icon::CSV_FILE, None),
            outline("schema", "Schema", icon::SCHEMA, Some(columns)),
            outline("sample", "Sample rows", icon::PREVIEW, Some(session.rows)),
        ],
        vec![
            Page {
                id: "overview".into(),
                title: "Overview".into(),
                icon: Some(icon::CSV_FILE.into()),
                breadcrumbs: Vec::new(),
                tags: Vec::new(),
                blocks: overview_blocks,
                load: None,
                detail: None,
                kind: Some("CSV file".into()),
                actions: Vec::new(),
            },
            Page {
                id: "schema".into(),
                title: "Schema".into(),
                icon: Some(icon::SCHEMA.into()),
                breadcrumbs: vec![Breadcrumb::with_icon("Schema", icon::SCHEMA)],
                tags: Vec::new(),
                blocks: Vec::new(),
                load: Some(operation_of(FORMAT, "csv.schema")),
                detail: None,
                kind: Some("Schema".into()),
                actions: Vec::new(),
            },
            Page {
                id: "sample".into(),
                title: "Sample rows".into(),
                icon: Some(icon::PREVIEW.into()),
                breadcrumbs: vec![Breadcrumb::with_icon("Sample rows", icon::PREVIEW)],
                tags: Vec::new(),
                // The page exists for its rows, so the window reads on the
                // page itself rather than into the Preview Tool.
                blocks: vec![Block::Rows {
                    title: Some("First rows".into()),
                    operation: operation_of(FORMAT, "csv.preview"),
                    columns_hint: Some(hint),
                    tool: Some(BlockTool::None),
                    icon: Some(icon::PREVIEW.into()),
                    tone: None,
                    provenance: None,
                }],
                load: None,
                detail: None,
                kind: Some("Sample rows".into()),
                actions: Vec::new(),
            },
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
    let typed = session
        .columns
        .iter()
        .filter(|column| column.data_type != DataType::Utf8)
        .count();
    let nullable = session
        .columns
        .iter()
        .filter(|column| column.nullable)
        .count();
    let mut rows = BoundedJsonRows::new(MAX_TABLE_ROWS, COLUMNS_BUDGET_BYTES);
    for (index, column) in session.columns.iter().take(MAX_TABLE_ROWS).enumerate() {
        let row = TreeTableRow {
            id: format!("c{index}"),
            parent_id: None,
            depth: 1,
            cells: vec![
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
            link: None,
            icon: Some(
                if column.nullable {
                    icon::FIELD_OPTIONAL
                } else {
                    icon::FIELD_REQUIRED
                }
                .into(),
            ),
        };
        if !rows.try_push(row) {
            break;
        }
    }
    let rows = rows.into_rows();
    let column = |id: &str, label: &str, kind| TableColumn {
        id: id.into(),
        label: label.into(),
        kind,
        tone: None,
        level: None,
    };
    let listed = rows.len();
    let mut blocks = vec![
        Block::KeyValues {
            title: Some("Inferred schema".into()),
            rows: vec![
                key("Columns", Value::count(total as u64))
                    .with_icon(icon::COLUMNS)
                    .with_detail("header fields"),
                key("Typed columns", Value::count(typed as u64))
                    .with_icon(icon::SCHEMA)
                    .with_detail("inferred beyond text"),
                key("Nullable columns", Value::count(nullable as u64))
                    .with_icon(icon::FIELD_OPTIONAL)
                    .with_detail("hold an empty field"),
                key("Rows scanned", Value::count(session.rows))
                    .with_icon(icon::RESULTS)
                    .with_detail("every validated record"),
            ],
            tool: None,
            layout: Some(KeyValuesLayout::Metrics),
            icon: Some(icon::SCHEMA.into()),
            tone: None,
            provenance: None,
        },
        Block::TreeTable {
            title: Some("Columns".into()),
            columns: vec![
                column("name", "Column", ValueKind::Text),
                column("type", "Inferred type", ValueKind::Text),
                column("nullable", "Nullable", ValueKind::Boolean),
                column("empty", "Empty fields", ValueKind::Number),
                column("sample", "Sample value", ValueKind::Text),
            ],
            total: (listed < total).then_some(total as u64),
            rows,
            expanded: TreeTableExpansion::All {},
            filterable: true,
            more: None,
            tool: None,
            icon: Some(icon::SCHEMA.into()),
            tone: None,
            provenance: None,
        },
    ];
    if listed < total {
        blocks.push(Block::Warnings {
            items: vec![format!(
                "The Columns table lists the first {listed} of {total} columns; Query reads every column."
            )],
            tool: None,
            icon: None,
            scope: None,
            tone: None,
            provenance: None,
        });
    }
    Page {
        id: "schema".into(),
        title: "Schema".into(),
        icon: Some(icon::SCHEMA.into()),
        breadcrumbs: vec![Breadcrumb::with_icon("Schema", icon::SCHEMA)],
        tags: Vec::new(),
        blocks,
        load: None,
        detail: None,
        kind: Some("Schema".into()),
        actions: Vec::new(),
    }
}

impl CsvAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: SessionStore::new(admission),
        }
    }

    /// The Session a live read or Query binds, after its owner, source and
    /// Revision checks. The Job's read gates enforce the grant's liveness.
    fn bound_session(
        &self,
        session_id: &str,
        window_id: Option<&str>,
        source: Option<&AdapterSourceAuthority>,
        subject: &str,
    ) -> Result<Arc<CsvSession>, AdapterFailure> {
        let session = self.sessions.owned(session_id, window_id, subject)?;
        let source = source.ok_or_else(|| AdapterFailure::new("sourceUnavailable", subject))?;
        if source.is_remote() || source.source_reference() != session.source_reference {
            return Err(AdapterFailure::new("sessionSourceMismatch", subject));
        }
        session.source.ensure_unchanged()?;
        Ok(session)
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
        let session_id = format!("session-{}", job.job_id);
        let window_id = job
            .owner
            .window_id
            .clone()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        let started = Instant::now();
        let deadline = Duration::from_secs(job.read_policy.open_deadline_seconds);
        let deadline_at = started
            .checked_add(deadline)
            .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "deadline"))?;
        context.check_cancelled()?;
        context.report_progress("capture", 0, None);
        let local = LocalSource::observe(&file)?;
        context.report_timing(WorkerTimingStage::OpenSource, source_started.elapsed());
        if local.stamp().bytes > budget.source_bytes {
            return Err(AdapterFailure::new("openSourceByteLimit", "csv"));
        }
        let read_started = Instant::now();
        let bytes = local.capture(&context, deadline_at)?;
        context.report_timing(WorkerTimingStage::OpenRead, read_started.elapsed());
        context.report_progress("validate", 0, None);
        let preferred = local
            .path()
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("tsv"))
            .then_some(b'\t');
        let ParsedCsv {
            dialect,
            overview,
            columns,
        } = parse_csv(&bytes, preferred, &budget, &mut || {
            if context.is_cancelled() {
                Err(CANCELED)
            } else if started.elapsed() >= deadline {
                Err(DEADLINE)
            } else {
                Ok(())
            }
        })?;
        context.check_cancelled()?;
        local.ensure_unchanged()?;
        // CSV has no Parquet metadata decode or Page structure capture phase.
        let document_started = Instant::now();
        let revision = local.source_revision();
        let path = local.path();
        let source_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let warnings = open_warnings(&overview, dialect, &columns);
        let schema = inferred_schema(&columns);
        let document_overview = DocumentOverviewV1 {
            session_id: session_id.clone(),
            source_name,
            source_path: path.display().to_string(),
            source_revision: revision.clone(),
            file_size: Some(local.stamp().bytes),
            modified_at: Some(modified_at(&local)),
            warnings: warnings.clone(),
            query_columns: query_columns(&schema),
            query_tables: Vec::new(),
            query_catalog: None,
        };
        let session = CsvSession {
            source_reference: source.source_reference().to_owned(),
            schema,
            query_revision: query_revision(&revision),
            source_revision: revision,
            source: local,
            dialect,
            rows: overview.row_count,
            columns,
        };
        let private_result = encode_open_document(
            document_overview.clone(),
            open_document(OpenFacts {
                overview: &document_overview,
                session: &session,
                bom: overview.bom,
                record_ending: overview.record_ending,
                warnings: &warnings,
            }),
        )?;
        context.report_timing(WorkerTimingStage::OpenDocument, document_started.elapsed());
        let retained_bytes = retained_bytes(&session);
        if retained_bytes > budget.subject_retained_bytes {
            return Err(AdapterFailure::new("sessionRetentionLimit", "csv"));
        }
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

    /// `csv.preview`: one bounded window of the file's rows, decoded by the
    /// Arrow CSV reader with the Session's dialect and inferred schema.
    fn preview(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let (_, window) = decode_rows_request::<EmptyRequest>(&job.private_request, "csv-preview")?;
        let session_id = job
            .session_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingSession", "csv-preview"))?;
        let session = self.bound_session(
            session_id,
            job.owner.window_id.as_deref(),
            job.source.as_ref(),
            "csv-preview",
        )?;
        context.authorize_read_attempt()?;
        let (schema, projection) = session.window_schema();
        let offset = window.offset.min(session.rows);
        let reader = datafusion::arrow::csv::ReaderBuilder::new(Arc::clone(&session.schema))
            .with_header(true)
            .with_delimiter(session.dialect.delimiter)
            .with_quote(b'"')
            .with_batch_size(READ_BATCH_ROWS)
            .with_projection(projection)
            .build(BufReader::new(session.source.reader()))
            .map_err(|_| AdapterFailure::new("previewFailed", "csv"))?;
        let mut skip = offset;
        let mut remaining = window.limit.min(session.rows - offset);
        let mut batches = Vec::<RecordBatch>::new();
        for batch in reader {
            if remaining == 0 {
                break;
            }
            context.check_cancelled()?;
            // A decode failure over a changed object is the change.
            let batch = batch.map_err(|_| {
                session
                    .source
                    .ensure_unchanged()
                    .err()
                    .unwrap_or_else(|| AdapterFailure::new("previewFailed", "csv"))
            })?;
            let rows = batch.num_rows() as u64;
            if skip >= rows {
                skip -= rows;
                continue;
            }
            let take = (rows - skip).min(remaining);
            batches.push(batch.slice(skip as usize, take as usize));
            remaining -= take;
            skip = 0;
        }
        context.admit_read_completion()?;
        session.source.ensure_unchanged()?;
        context.check_cancelled()?;
        let warnings = if session.columns.len() > MAX_ROWS_COLUMNS {
            vec![format!(
                "This window carries the first {MAX_ROWS_COLUMNS} of {} columns.",
                session.columns.len()
            )]
        } else {
            Vec::new()
        };
        let private_result = encode_rows_frame(
            schema,
            &batches,
            RowsWindow {
                offset,
                limit: window.limit,
                total: Some(session.rows),
                // The sample reads the whole file's first rows.
                scope: &[],
                unavailable: None,
                total_columns: session.columns.len() as u64,
                annotations: &[],
                notes: &[],
                warnings: &warnings,
            },
            job.result_policy.payload_bytes,
        )?;
        Ok(AdapterResult {
            private_result: private_result.into(),
            published_session_id: None,
            query_run: None,
            generation_result: None,
        })
    }

    /// Bind one Session's file as this Query's `data` table.
    fn query(
        &self,
        session_id: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        let session = self.bound_session(
            session_id,
            Some(request.window_id.as_str()),
            request.source.as_ref(),
            "csv-query",
        )?;
        request.context.authorize_read_attempt()?;
        Ok(QueryTable {
            provider: csv_table_provider(&session),
            metadata: Vec::new(),
            source_revision: session.source_revision.clone(),
            revision_id: session.query_revision.clone(),
            binding_profile_id: "target.csv.session.v1",
            guard: Arc::new(CsvRevisionGuard {
                source: session.source.clone(),
                context: request.context,
            }),
        })
    }

    /// `csv.schema`: the inferred columns, from the retained Session.
    fn schema(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        decode::<EmptyRequest>(&request.private_request, "csv-schema")?;
        let session = self.sessions.get(&request.session_id, "csv-schema")?;
        Ok(AdapterResult {
            private_result: encode_document_page(schema_page(&session))?.into(),
            published_session_id: None,
            query_run: None,
            generation_result: None,
        })
    }
}

/// The Session's file as the Query table `data`: DataFusion's CSV source
/// with the Session's dialect and schema, reading the opened object through
/// its scan store.
fn csv_table_provider(session: &CsvSession) -> Arc<dyn TableProvider> {
    Arc::new(CsvTable {
        source: session.source.clone(),
        schema: Arc::clone(&session.schema),
        delimiter: session.dialect.delimiter,
    })
}

struct CsvTable {
    source: LocalSource,
    schema: SchemaRef,
    delimiter: u8,
}

impl fmt::Debug for CsvTable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CsvTable")
            .field("source", &"[REVISION-BOUND]")
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl TableProvider for CsvTable {
    fn schema(&self) -> SchemaRef {
        Arc::clone(&self.schema)
    }

    fn table_type(&self) -> TableType {
        TableType::Base
    }

    async fn scan(
        &self,
        state: &dyn Session,
        projection: Option<&Vec<usize>>,
        _filters: &[Expr],
        limit: Option<usize>,
    ) -> DataFusionResult<Arc<dyn ExecutionPlan>> {
        let (store, file) = self.source.register_scan(state)?;
        // `csv-standard-v1`: a required Header, double-quote quoting with no
        // escape or comment byte, and quoted fields that may span lines (so
        // the file is scanned whole, never split by byte range).
        let options = CsvOptions {
            has_header: Some(true),
            delimiter: self.delimiter,
            quote: b'"',
            escape: None,
            comment: None,
            newlines_in_values: Some(true),
            ..CsvOptions::default()
        };
        let source = CsvSource::new(Arc::clone(&self.schema)).with_csv_options(options);
        let config = FileScanConfigBuilder::new(store, Arc::new(source))
            .with_file(file)
            .with_limit(limit)
            .with_projection_indices(projection.cloned())?
            .build();
        Ok(DataSourceExec::from_data_source(config))
    }
}

/// The CSV plugin's hold on one Query's reads: the Open Revision must still
/// hold after the plan drained, and a changed object explains an engine
/// error.
struct CsvRevisionGuard {
    source: LocalSource,
    context: JobExecutionContext,
}

impl QueryTableGuard for CsvRevisionGuard {
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async move {
            self.context.admit_read_completion()?;
            self.source.ensure_unchanged()
        })
    }

    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        self.source
            .ensure_unchanged()
            .err()
            .unwrap_or_else(|| AdapterFailure::new(code, subject))
    }
}

/// An upper estimate of one Session's retained heap.
fn retained_bytes(session: &CsvSession) -> u64 {
    let strings = session
        .columns
        .iter()
        .map(|column| column.name.len() + column.sample.as_ref().map_or(0, String::len) + 128)
        .sum::<usize>()
        + session.source_revision.len()
        + session.query_revision.len()
        + session.source.path().as_os_str().len()
        + session.source_reference.len();
    (std::mem::size_of::<CsvSession>() + strings) as u64 * 2
}

impl PluginSessions for CsvAdapter {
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
        let document = open_document(OpenFacts {
            overview: &overview,
            session: &session,
            bom: "absent",
            record_ending: "LF",
            warnings: &[],
        });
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
        assert_eq!(wide.window_schema().1.len(), MAX_ROWS_COLUMNS);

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
        let document = open_document(OpenFacts {
            overview: &overview,
            session: &session,
            bom: "absent",
            record_ending: "LF",
            warnings: &[],
        });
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
        context.register_table("data", csv_table_provider(session))?;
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
