//! Worker support for plugins that publish an Inspection Document
//! (ADR-0155 decision 5, P5).
//!
//! A document plugin's Open returns the common Session identity plus a
//! [`InspectionDocumentV1`], a deferred page is an operation returning one
//! [`Page`], lazily listed outline children are a retained projection
//! returning a [`DocumentOutlineResultV1`], a `rows` block is a live read
//! returning one tabular frame (`tabular_frame.rs`) whose header is a
//! [`DocumentRowsHeaderV1`], and a byte view's read returns one
//! [`DocumentBytesWindowV1`]. The helpers here validate every payload against
//! the model's bounds before it leaves the Worker, decode the framework's
//! window requests, and trim a `rows` window to its Job's result allowance
//! the way the Query executor trims a Run. The constructors leave evidence,
//! limits and labels to the format.

use std::collections::BTreeSet;

use datafusion::arrow::datatypes::{DataType, Fields, Schema, SchemaRef};
use datafusion::arrow::record_batch::RecordBatch;
use prisena_format_worker_runtime::{AdapterFailure, AdapterResult};
use prisena_model::DataTypeFamily;
use prisena_model::document::{
    Badge, BadgeTone, Block, BlockTool, Breadcrumb, DOCUMENT_ROWS_SCHEMA_V1,
    DocumentBytesRequestV1, DocumentBytesWindowV1, DocumentError, DocumentOutlineResultV1,
    DocumentOverviewV1, DocumentPageResultV1, DocumentQueryCatalogTableV1, DocumentQueryCatalogV1,
    DocumentQueryTableV1, DocumentRowsAnnotation, DocumentRowsAnnotationTarget, DocumentRowsColumn,
    DocumentRowsHeaderV1, DocumentRowsRequestV1, DocumentRowsUnavailable, InspectionDocumentV1,
    KeyValueRow, KeyValuesLayout, MAX_COLUMNS_HINT, MAX_LABEL_BYTES, MAX_QUERY_CATALOG_COLUMNS,
    MAX_QUERY_CATALOG_HINT_BYTES, MAX_QUERY_CATALOG_TABLES, MAX_QUERY_COLUMN_PATH_SEGMENTS,
    MAX_QUERY_TABLES, MAX_ROWS_ANNOTATIONS, MAX_ROWS_COLUMNS, MAX_ROWS_NOTES, MAX_WARNINGS,
    OpenDocumentResultV1, OperationRef, OutlineNode, Page, PageDescriptor, QueryColumnPathV1,
    QueryRelationV1, TableColumn, TreeTableExpansion, TreeTableRow, Value, ValueKind,
    valid_query_identifier,
};
use prisena_query::{RowRetainer, TabularRetention};

use crate::adapter::{MetadataTable, SchemaQueryTable};
use crate::local_source::LocalSource;
use crate::plugin_support::{decode, encode};
use crate::tabular_frame::{body_allowance, encode_frame, encode_header};

/// A `rows` window is bounded by the smaller of its Job's allowance and this.
pub const MAX_ROWS_RESPONSE_BYTES: u64 = 2 * 1024 * 1024;
/// Top-level string and binary cells of a `rows` window are cut to this.
pub const ROWS_CELL_CHARACTERS: usize = 4_096;

/// The common Overview of a held file, with the format's warnings and Query
/// column hints. Use the display path if the name is absent without a fallback.
pub fn local_file_overview(
    session_id: &str,
    source: &LocalSource,
    fallback_name: Option<&str>,
    warnings: Vec<String>,
    query_columns: Vec<String>,
) -> DocumentOverviewV1 {
    let path = source.path();
    let source_path = path.display().to_string();
    let source_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| fallback_name.unwrap_or(&source_path).to_owned());
    DocumentOverviewV1 {
        session_id: session_id.into(),
        source_name,
        source_path,
        source_revision: source.source_revision(),
        file_size: Some(source.stamp().bytes),
        modified_at: Some(source.modified_timestamp()),
        warnings,
        query_columns,
        query_tables: Vec::new(),
        query_catalog: None,
    }
}

/// An ordinary page with the format's blocks and subject labels.
pub fn document_page(id: &str, title: &str, icon: &str, kind: &str, blocks: Vec<Block>) -> Page {
    Page {
        id: id.into(),
        title: title.into(),
        icon: Some(icon.into()),
        kind: Some(kind.into()),
        breadcrumbs: Vec::new(),
        tags: Vec::new(),
        actions: Vec::new(),
        blocks,
        load: None,
        detail: None,
    }
}

/// A section whose subject kind and own breadcrumb both state its title.
pub fn document_section(id: &str, title: &str, icon: &str, blocks: Vec<Block>) -> Page {
    Page {
        breadcrumbs: vec![Breadcrumb::with_icon(title, icon)],
        ..document_page(id, title, icon, title, blocks)
    }
}

/// A Document with one Outline entry per page in the supplied order.
/// Only the format supplies any member counts.
pub fn document_from_pages(
    title: &str,
    pages: impl IntoIterator<Item = (Page, Option<u64>)>,
) -> InspectionDocumentV1 {
    let (outline, pages) = pages
        .into_iter()
        .map(|(page, count)| {
            let node = OutlineNode {
                id: page.id.clone(),
                label: page.title.clone(),
                icon: page.icon.clone(),
                page_id: Some(page.id.clone()),
                count,
                ..OutlineNode::default()
            };
            (node, page)
        })
        .unzip();
    InspectionDocumentV1::new(title.to_owned(), outline, pages)
}

pub fn key_values(
    title: &str,
    icon: &str,
    layout: Option<KeyValuesLayout>,
    rows: Vec<KeyValueRow>,
) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        layout,
        tool: None,
        icon: Some(icon.into()),
        tone: None,
        provenance: None,
    }
}

/// A count with its unit or meaning and its Workbench mark in a metric strip.
pub fn count_metric(label: &str, count: u64, mark: &str, detail: &str) -> KeyValueRow {
    KeyValueRow::new(label, Value::count(count))
        .with_icon(mark)
        .with_detail(detail)
}

pub fn metrics(title: &str, icon: &str, rows: Vec<KeyValueRow>) -> Block {
    key_values(title, icon, Some(KeyValuesLayout::Metrics), rows)
}

pub fn properties(title: &str, icon: &str, rows: Vec<KeyValueRow>) -> Block {
    key_values(title, icon, None, rows).with_tool(BlockTool::Properties)
}

/// Source facts for the Properties Tool in Path, Size, Revision, Modified order.
pub fn local_file_properties(
    overview: &DocumentOverviewV1,
    source: &LocalSource,
    icon: &str,
) -> Block {
    properties(
        "Source",
        icon,
        vec![
            KeyValueRow::new("Path", Value::path(&overview.source_path)),
            KeyValueRow::new("Size", Value::bytes(source.stamp().bytes)),
            KeyValueRow::new("Revision", Value::revision(&overview.source_revision)),
            KeyValueRow::new("Modified", Value::timestamp(source.modified_timestamp())),
        ],
    )
}

pub fn badge(label: impl Into<String>, tone: BadgeTone) -> Badge {
    Badge {
        label: label.into(),
        tone,
    }
}

pub fn badges(icon: &str, items: Vec<Badge>) -> Block {
    Block::Badges {
        items,
        tool: None,
        icon: Some(icon.into()),
        tone: None,
        provenance: None,
    }
}

pub fn warnings(items: Vec<String>) -> Block {
    Block::Warnings {
        items,
        tool: None,
        icon: None,
        scope: None,
        tone: None,
        provenance: None,
    }
}

/// A Rows window on the page itself.
pub fn embedded_rows(
    title: &str,
    icon: &str,
    operation: OperationRef,
    columns_hint: Option<Vec<TableColumn>>,
) -> Block {
    Block::Rows {
        title: Some(title.into()),
        operation,
        columns_hint,
        tool: Some(BlockTool::None),
        icon: Some(icon.into()),
        tone: None,
        provenance: None,
    }
}

pub fn table_column(id: &str, label: &str, kind: ValueKind) -> TableColumn {
    TableColumn {
        id: id.into(),
        label: label.into(),
        kind,
        tone: None,
        level: None,
    }
}

pub fn root_tree_row(id: String, icon: &str, cells: Vec<Value>) -> TreeTableRow {
    TreeTableRow {
        id,
        parent_id: None,
        depth: 1,
        cells,
        link: None,
        icon: Some(icon.into()),
    }
}

/// The visible prefix of a row schema and its column indices in the decoder.
pub fn rows_schema_prefix(schema: &Schema) -> (SchemaRef, Vec<usize>) {
    let fields = schema
        .fields()
        .iter()
        .take(MAX_ROWS_COLUMNS)
        .cloned()
        .collect::<Vec<_>>();
    let indices = (0..fields.len()).collect();
    (std::sync::Arc::new(Schema::new(fields)), indices)
}

/// A searchable table whose supplied hierarchy opens fully expanded.
pub fn expanded_tree_table(
    title: &str,
    icon: &str,
    columns: Vec<TableColumn>,
    rows: Vec<TreeTableRow>,
    total: Option<u64>,
) -> Block {
    Block::TreeTable {
        title: Some(title.into()),
        columns,
        rows,
        total,
        expanded: TreeTableExpansion::All {},
        filterable: true,
        more: None,
        tool: None,
        icon: Some(icon.into()),
        tone: None,
        provenance: None,
    }
}

/// The Query table's column names as SQL reads them, for
/// [`DocumentOverviewV1::query_columns`]: each field in schema order, and a
/// struct's members as `parent.member` right after it. A name the Document
/// cannot state (empty, a control character, longer than a label) is left
/// out with its members, a repeated name is listed once, and the list stops
/// at [`MAX_COLUMNS_HINT`].
pub fn query_columns(schema: &Schema) -> Vec<String> {
    fn walk(
        prefix: Option<&str>,
        fields: &Fields,
        names: &mut Vec<String>,
        seen: &mut BTreeSet<String>,
    ) {
        for field in fields {
            if names.len() == MAX_COLUMNS_HINT {
                return;
            }
            let name = match prefix {
                Some(parent) => format!("{parent}.{}", field.name()),
                None => field.name().clone(),
            };
            if name.is_empty() || name.len() > MAX_LABEL_BYTES || name.chars().any(char::is_control)
            {
                continue;
            }
            if seen.insert(name.clone()) {
                names.push(name.clone());
            }
            if let DataType::Struct(members) = field.data_type() {
                walk(Some(&name), members, names, seen);
            }
        }
    }
    let mut names = Vec::new();
    walk(None, schema.fields(), &mut names, &mut BTreeSet::new());
    names
}

/// The tables a Session's Query reads beside `data`, for
/// [`DocumentOverviewV1::query_tables`]: the very tables the plugin's
/// `query` registers, each named with its columns as [`query_columns`] names
/// `data`'s. Describing them builds no batch.
pub fn query_tables(tables: &[MetadataTable]) -> Vec<DocumentQueryTableV1> {
    tables
        .iter()
        .take(MAX_QUERY_TABLES)
        .map(|table| DocumentQueryTableV1 {
            name: table.name.to_owned(),
            columns: query_columns(&table.provider.schema()),
        })
        .collect()
}

/// Derive exact component hints from the same admitted providers registered by
/// Query. Every limit is a refusal; no callable catalog or path is truncated.
pub fn query_catalog(
    tables: &[SchemaQueryTable],
    default_table: Option<QueryRelationV1>,
) -> Result<DocumentQueryCatalogV1, AdapterFailure> {
    fn refused() -> AdapterFailure {
        AdapterFailure::new(
            "invalidQueryCatalog",
            "query catalog exceeds its declared bounds",
        )
    }
    fn charge(value: &str, bytes: &mut usize) -> Result<(), AdapterFailure> {
        if !valid_query_identifier(value) {
            return Err(refused());
        }
        *bytes = bytes
            .checked_add(value.len())
            .filter(|sum| *sum <= MAX_QUERY_CATALOG_HINT_BYTES)
            .ok_or_else(refused)?;
        Ok(())
    }
    fn walk(
        fields: &Fields,
        prefix: &mut Vec<String>,
        columns: &mut Vec<QueryColumnPathV1>,
        total: &mut usize,
        bytes: &mut usize,
    ) -> Result<(), AdapterFailure> {
        for field in fields {
            if prefix.len() == MAX_QUERY_COLUMN_PATH_SEGMENTS || *total == MAX_QUERY_CATALOG_COLUMNS
            {
                return Err(refused());
            }
            for segment in prefix
                .iter()
                .map(String::as_str)
                .chain(std::iter::once(field.name().as_str()))
            {
                charge(segment, bytes)?;
            }
            prefix.push(field.name().clone());
            columns.push(QueryColumnPathV1 {
                segments: prefix.clone(),
            });
            *total += 1;
            if let DataType::Struct(members) = field.data_type() {
                walk(members, prefix, columns, total, bytes)?;
            }
            prefix.pop();
        }
        Ok(())
    }
    if tables.len() > MAX_QUERY_CATALOG_TABLES {
        return Err(refused());
    }
    let mut catalog = DocumentQueryCatalogV1 {
        tables: Vec::with_capacity(tables.len()),
        default_table,
    };
    let (mut bytes, mut total) = (0, 0);
    if let Some(default) = &catalog.default_table {
        charge(&default.schema, &mut bytes)?;
        charge(&default.table, &mut bytes)?;
    }
    for table in tables {
        charge(&table.schema, &mut bytes)?;
        charge(&table.table, &mut bytes)?;
        let mut columns = Vec::new();
        walk(
            table.provider.schema().fields(),
            &mut Vec::new(),
            &mut columns,
            &mut total,
            &mut bytes,
        )?;
        catalog.tables.push(DocumentQueryCatalogTableV1 {
            relation: QueryRelationV1 {
                schema: table.schema.clone(),
                table: table.table.clone(),
            },
            columns,
        });
    }
    catalog.validate().map_err(invalid)?;
    Ok(catalog)
}

/// Truncate source text at a UTF-8 boundary, marking a cut with an ellipsis.
/// Cleaning control characters or supplying an empty label belongs to the
/// adapter; this helper changes only the encoded byte length. A truncated
/// value is empty when even its ellipsis cannot fit.
pub fn bounded_utf8(value: &str, maximum: usize) -> String {
    if value.len() <= maximum {
        return value.to_owned();
    }
    let Some(mut end) = maximum.checked_sub('…'.len_utf8()) else {
        return String::new();
    };
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &value[..end])
}

/// Whose caveats an Open's warnings are, as the Properties Tool names them.
pub const OPEN_ATTEMPT: &str = "Open Attempt";

/// The Open Attempt's caveats as the landing page's block, which the
/// Properties Tool states with the page's other facts, as Parquet's are;
/// none when the Open left none.
pub fn open_caveats(warnings: &[String]) -> Option<Block> {
    (!warnings.is_empty()).then(|| Block::Warnings {
        items: warnings.to_vec(),
        scope: Some(OPEN_ATTEMPT.into()),
        tool: Some(BlockTool::Properties),
        icon: None,
        tone: None,
        provenance: None,
    })
}

/// The caveat that says which reads an Open withholds and why: `lead`, such
/// as "Preview and Query are unavailable", then `reason` as its clause.
/// A reason is written as a sentence without its full stop, as a withheld
/// read's absent value states it; its first letter is lower-cased here
/// unless it opens an acronym such as "MOR".
pub fn withheld_caveat(lead: &str, reason: &str) -> String {
    let mut characters = reason.chars();
    let clause = match (characters.next(), characters.next()) {
        (Some(first), second)
            if first.is_uppercase() && !second.is_some_and(char::is_uppercase) =>
        {
            format!("{}{}", first.to_lowercase(), &reason[first.len_utf8()..])
        }
        _ => reason.to_owned(),
    };
    format!("{lead}: {clause}.")
}

/// A source's name as its Document's title: control characters become
/// U+FFFD and the name is cut to the label bound; an empty name takes
/// `fallback`.
pub fn source_title(name: &str, fallback: &str) -> String {
    let clean = name
        .chars()
        .map(|character| {
            if character.is_control() {
                '\u{FFFD}'
            } else {
                character
            }
        })
        .collect::<String>();
    if clean.is_empty() {
        fallback.to_owned()
    } else {
        bounded_utf8(&clean, MAX_LABEL_BYTES)
    }
}

/// The kind a Rows hint states for a column of `family`, as Parquet's does:
/// numbers and booleans as such, every other value as text.
pub fn hint_kind(family: DataTypeFamily) -> ValueKind {
    match family {
        DataTypeFamily::Number => ValueKind::Number,
        DataTypeFamily::Boolean => ValueKind::Boolean,
        _ => ValueKind::Text,
    }
}

/// A Rows block's column hint: the columns its read carries, in order, each
/// name as the column's id and label, as Parquet hints a file's top-level
/// columns. None when there are none, more than [`MAX_COLUMNS_HINT`], or a
/// name cannot serve as a label or repeats, since a relabelled or missing
/// column would misstate the read. It requests [`columns_hint_bytes`].
pub fn columns_hint<'a, I>(columns: I) -> Option<Vec<TableColumn>>
where
    I: IntoIterator<Item = (&'a str, ValueKind)>,
    I::IntoIter: Clone,
{
    let columns = columns.into_iter();
    let count = columns.clone().take(MAX_COLUMNS_HINT + 1).count();
    if count == 0 || count > MAX_COLUMNS_HINT {
        return None;
    }
    let mut hint = Vec::with_capacity(count);
    for (name, kind) in columns {
        if name.is_empty()
            || name.len() > MAX_LABEL_BYTES
            || name.chars().any(char::is_control)
            || hint.iter().any(|column: &TableColumn| column.id == name)
        {
            return None;
        }
        hint.push(table_column(name, name, kind));
    }
    Some(hint)
}

/// What [`columns_hint`] requests for columns of these names: one Vec slot
/// each, and each name twice, as its id and its label.
pub fn columns_hint_bytes<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<usize> {
    names.into_iter().try_fold(0usize, |bytes, name| {
        bytes
            .checked_add(size_of::<TableColumn>())?
            .checked_add(name.len().checked_mul(2)?)
    })
}

/// An ordered prefix of JSON table rows within both count and encoded-byte
/// bounds. Count one separator byte per row, as the adapters' page budgets
/// do; the enclosing page and its array delimiters need their own allowance.
/// Format-specific coverage, warnings and tree-depth rules stay in adapters.
pub struct BoundedJsonRows<T> {
    rows: Vec<T>,
    bytes: usize,
    maximum_rows: usize,
    maximum_bytes: usize,
    stopped: bool,
}

impl<T: serde::Serialize> BoundedJsonRows<T> {
    pub fn new(maximum_rows: usize, maximum_bytes: usize) -> Self {
        Self {
            rows: Vec::new(),
            bytes: 0,
            maximum_rows,
            maximum_bytes,
            stopped: false,
        }
    }

    pub fn is_full(&self) -> bool {
        self.stopped || self.rows.len() >= self.maximum_rows
    }

    pub fn try_push(&mut self, row: T) -> bool {
        if self.is_full() {
            return false;
        }
        let Some(bytes) = serde_json::to_vec(&row)
            .ok()
            .and_then(|encoded| encoded.len().checked_add(1))
            .and_then(|size| self.bytes.checked_add(size))
            .filter(|bytes| *bytes <= self.maximum_bytes)
        else {
            self.stopped = true;
            return false;
        };
        self.bytes = bytes;
        self.rows.push(row);
        true
    }

    pub fn into_rows(self) -> Vec<T> {
        self.rows
    }
}

fn invalid(error: DocumentError) -> AdapterFailure {
    AdapterFailure::new("invalidDocument", error.code)
}

/// Encode one validated Open result (`prisena-open-document-v1`).
pub fn encode_open_document(
    overview: DocumentOverviewV1,
    document: InspectionDocumentV1,
) -> Result<Vec<u8>, AdapterFailure> {
    let result = OpenDocumentResultV1::new(overview, document);
    result.validate().map_err(invalid)?;
    encode(&result)
}

/// Encode one validated, whole page (`prisena-document-page-v1`) for the
/// retained projection a deferred page's `load` names.
pub fn encode_document_page(page: Page) -> Result<Vec<u8>, AdapterFailure> {
    let result = DocumentPageResultV1::new(page);
    result.validate().map_err(invalid)?;
    encode(&result)
}

/// Encode one validated page of lazily listed outline children
/// (`prisena-document-outline-v1`) for the retained projection a node's
/// `more` names.
pub fn encode_outline_children(
    nodes: Vec<OutlineNode>,
    more: Option<OperationRef>,
) -> Result<Vec<u8>, AdapterFailure> {
    let result = DocumentOutlineResultV1::new(nodes, more);
    result.validate().map_err(invalid)?;
    encode(&result)
}

/// Every Function a document names must be one of its own format's.
pub fn operation_of(format_id: &str, function: &str) -> OperationRef {
    debug_assert!(
        function
            .strip_prefix(format_id)
            .is_some_and(|rest| rest.starts_with('.'))
    );
    OperationRef::new(function)
}

/// Decode the framework's window request for a `rows` block and the block's
/// own closed request object.
pub fn decode_rows_request<T: for<'de> serde::Deserialize<'de>>(
    bytes: &[u8],
    subject: &str,
) -> Result<(T, DocumentRowsRequestV1), AdapterFailure> {
    let request = decode::<DocumentRowsRequestV1>(bytes, subject)?;
    request.validate().map_err(invalid)?;
    let own = serde_json::from_value(request.request.clone())
        .map_err(|_| AdapterFailure::new("privateSchemaMismatch", subject))?;
    Ok((own, request))
}

/// Decode the framework's window request for a byte view (ADR-0178) and
/// the view's own closed request object: the window is one of the view's
/// grid, which the plugin checks against the view before it reads.
pub fn decode_bytes_request<T: for<'de> serde::Deserialize<'de>>(
    bytes: &[u8],
    subject: &str,
) -> Result<(T, u64), AdapterFailure> {
    let request = decode::<DocumentBytesRequestV1>(bytes, subject)?;
    request.validate().map_err(invalid)?;
    let own = serde_json::from_value(request.request)
        .map_err(|_| AdapterFailure::new("privateSchemaMismatch", subject))?;
    Ok((own, request.window))
}

/// Encode one validated window of a byte view (`prisena-document-bytes-v1`):
/// window `window` of a `length`-byte view, holding exactly that window's
/// bytes.
pub fn encode_bytes_window(
    window: u64,
    length: u64,
    bytes: &[u8],
) -> Result<Vec<u8>, AdapterFailure> {
    let result = DocumentBytesWindowV1::new(window, length, bytes);
    result.validate().map_err(invalid)?;
    encode(&result)
}

/// The facts of one `rows` window besides its rows.
pub struct RowsWindow<'a> {
    /// The first row of the window, already clamped to the population.
    pub offset: u64,
    pub limit: u64,
    /// The whole population, when the plugin knows it exactly.
    pub total: Option<u64>,
    /// What the rows are rows of, outermost first; empty for the whole
    /// source.
    pub scope: &'a [Breadcrumb],
    /// Why the scope cannot be read as rows at all; the window is empty.
    pub unavailable: Option<&'a DocumentRowsUnavailable>,
    /// Columns the source has; `schema` may carry a prefix of them.
    pub total_columns: u64,
    /// Per-row facts beside the rows, one value per offered row; the frame
    /// keeps the values of the rows it retains.
    pub annotations: &'a [DocumentRowsAnnotation],
    pub notes: &'a [String],
    pub warnings: &'a [String],
}

impl<'a> RowsWindow<'a> {
    /// A window of a source with an exact row count and no per-row evidence.
    pub fn whole_source(
        offset: u64,
        limit: u64,
        total: u64,
        total_columns: u64,
        warnings: &'a [String],
    ) -> Self {
        Self {
            offset: offset.min(total),
            limit,
            total: Some(total),
            scope: &[],
            unavailable: None,
            total_columns,
            annotations: &[],
            notes: &[],
            warnings,
        }
    }
}

pub fn page_result(page: Page) -> Result<AdapterResult, AdapterFailure> {
    encode_document_page(page).map(AdapterResult::payload)
}

pub fn rows_result(
    schema: SchemaRef,
    batches: &[RecordBatch],
    window: RowsWindow<'_>,
    payload_limit_bytes: u64,
) -> Result<AdapterResult, AdapterFailure> {
    encode_rows_frame(schema, batches, window, payload_limit_bytes).map(AdapterResult::payload)
}

/// Frame one `rows` window: retain at most `limit` rows, cut long cells,
/// trim trailing rows until header and rows fit the smaller of
/// `payload_limit_bytes` and [`MAX_ROWS_RESPONSE_BYTES`], and restate the
/// window in a `prisena-document-rows-v1` header.
pub fn encode_rows_frame(
    schema: SchemaRef,
    batches: &[RecordBatch],
    window: RowsWindow<'_>,
    payload_limit_bytes: u64,
) -> Result<Vec<u8>, AdapterFailure> {
    encode_rows_frame_from_iter(
        schema,
        batches.iter().cloned().map(Ok),
        window,
        payload_limit_bytes,
    )
}

/// Retain and frame rows as a bounded reader produces them. Check admission
/// before asking for the next batch, so a full row/byte window causes no extra
/// decode or source read. A caller still owns its source's final Revision fence
/// and must discard the frame if that fence fails.
pub fn encode_rows_frame_from_iter(
    schema: SchemaRef,
    mut batches: impl Iterator<Item = Result<RecordBatch, AdapterFailure>>,
    window: RowsWindow<'_>,
    payload_limit_bytes: u64,
) -> Result<Vec<u8>, AdapterFailure> {
    let (header, retained, maximum) =
        prepare_rows_frame(schema, &mut batches, window, payload_limit_bytes)?;
    let ipc = retained.encode().map_err(|_| {
        AdapterFailure::new("privateResult", "arrow")
            .with_static_developer_detail("Arrow could not encode the retained Rows")
    })?;
    encode_frame(&header, &ipc, maximum)
}

/// Same bounded one-pass Rows retention and header, writing the final binary
/// frame directly into an already funded sink. No full IPC/frame Vec escapes.
/// This utility grants no memory credit. Native input/model/retainer/IPC/header
/// scratch requires separate original-account prior payment; only central
/// engine-owned execution retains its existing framework accounting.
/// A failed writer must not be minted: the LiveRead sink makes failure sticky.
pub fn encode_rows_frame_from_iter_to_writer(
    schema: SchemaRef,
    mut batches: impl Iterator<Item = Result<RecordBatch, AdapterFailure>>,
    window: RowsWindow<'_>,
    payload_limit_bytes: u64,
    writer: &mut impl std::io::Write,
) -> Result<(), AdapterFailure> {
    let (header, retained, maximum) =
        prepare_rows_frame(schema, &mut batches, window, payload_limit_bytes)?;
    if body_allowance(&header, maximum).is_none_or(|left| retained.encoded_bytes() > left) {
        return Err(AdapterFailure::new("resultTooLarge", "rows"));
    }
    let length = u32::try_from(header.len())
        .map_err(|_| AdapterFailure::new("resultTooLarge", "result-header"))?;
    writer
        .write_all(&length.to_be_bytes())
        .and_then(|()| writer.write_all(&header))
        .map_err(|_| {
            AdapterFailure::new("privateResult", "rows-frame")
                .with_static_developer_detail("The Rows frame header could not be written")
        })?;
    retained.encode_to(&mut *writer).map(|_| ()).map_err(|_| {
        AdapterFailure::new("privateResult", "arrow").with_static_developer_detail(
            "Arrow could not write the retained Rows to the result sink",
        )
    })
}

fn prepare_rows_frame(
    schema: SchemaRef,
    batches: &mut impl Iterator<Item = Result<RecordBatch, AdapterFailure>>,
    window: RowsWindow<'_>,
    payload_limit_bytes: u64,
) -> Result<(Vec<u8>, prisena_query::RetainedRows, u64), AdapterFailure> {
    let arrow = |_| AdapterFailure::new("privateResult", "arrow");
    if schema.fields().len() > MAX_ROWS_COLUMNS
        || window.warnings.len() > MAX_WARNINGS
        || window.notes.len() > MAX_ROWS_NOTES
        || window.annotations.len() > MAX_ROWS_ANNOTATIONS
        || (schema.fields().len() as u64) > window.total_columns
    {
        return Err(AdapterFailure::new("resultTooLarge", "rows-columns"));
    }
    let maximum = payload_limit_bytes.min(MAX_ROWS_RESPONSE_BYTES);
    let mut retainer = RowRetainer::new(
        std::sync::Arc::clone(&schema),
        TabularRetention {
            rows: usize::try_from(window.limit).unwrap_or(usize::MAX),
            cell_characters: ROWS_CELL_CHARACTERS,
            bytes: maximum,
        },
    )
    .map_err(arrow)?;
    while retainer.accepting() {
        let Some(batch) = batches.next() else { break };
        retainer.offer(&batch?).map_err(arrow)?;
    }
    let mut retained = retainer.finish();
    let columns = schema
        .fields()
        .iter()
        .map(|field| DocumentRowsColumn {
            name: field.name().clone(),
            data_type: field.data_type().to_string(),
            type_family: DataTypeFamily::of_arrow(field.data_type()),
        })
        .collect::<Vec<_>>();
    let header = |retained: &prisena_query::RetainedRows| {
        let kept = usize::try_from(retained.rows).unwrap_or(usize::MAX);
        let annotations = window
            .annotations
            .iter()
            .map(|annotation| {
                annotation
                    .values
                    .get(..kept)
                    .map(|values| DocumentRowsAnnotation {
                        id: annotation.id.clone(),
                        label: annotation.label.clone(),
                        icon: annotation.icon.clone(),
                        values: values.to_vec(),
                        // Only the pages of values the frame keeps.
                        targets: annotation
                            .targets
                            .iter()
                            .filter(|target| values.contains(&Some(target.value)))
                            .map(header_target)
                            .collect(),
                    })
                    .ok_or_else(|| AdapterFailure::new("privateResult", "rows-annotations"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let header = DocumentRowsHeaderV1 {
            schema_version: DOCUMENT_ROWS_SCHEMA_V1.into(),
            offset: window.offset,
            limit: window.limit,
            total: window.total,
            unavailable: window.unavailable.cloned(),
            scope: window.scope.to_vec(),
            columns: columns.clone(),
            captured_columns: columns.len() as u64,
            total_columns: window.total_columns,
            retained_rows: retained.rows,
            byte_limited: retained.byte_limited,
            cell_character_limit: ROWS_CELL_CHARACTERS as u64,
            truncated_cells: retained.truncated_cells,
            annotations,
            notes: window.notes.to_vec(),
            warnings: window.warnings.to_vec(),
        };
        header.validate().map_err(invalid)?;
        encode_header(&header)
    };
    // The header only shrinks as rows are trimmed, so its first encoding
    // bounds the final one.
    let first = header(&retained)?;
    let fits = match body_allowance(&first, maximum) {
        Some(allowance) => retained.trim_to(allowance).map_err(arrow)?,
        None => false,
    };
    if !fits {
        return Err(AdapterFailure::new("resultTooLarge", "rows"));
    }
    let header = header(&retained)?;
    Ok((header, retained, maximum))
}

/// A kept annotation target as the header states it. Its request is rebuilt
/// entry by entry rather than cloned: a clone keeps whatever spare capacity
/// the plugin's maps hold, which no quote can see, while a rebuilt map holds
/// only the tables its entries need (`rows_annotation_funding` prices it so).
fn header_target(target: &DocumentRowsAnnotationTarget) -> DocumentRowsAnnotationTarget {
    let page = &target.page;
    DocumentRowsAnnotationTarget {
        value: target.value,
        page: PageDescriptor {
            id: page.id.clone(),
            title: page.title.clone(),
            icon: page.icon.clone(),
            kind: page.kind.clone(),
            breadcrumbs: page.breadcrumbs.clone(),
            load: OperationRef {
                function_id: page.load.function_id.clone(),
                request: rebuilt(&page.load.request),
            },
        },
    }
}

/// `value` with every map rebuilt by insertion, in its own order.
pub(crate) fn rebuilt(value: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Array(items) => Value::Array(items.iter().map(rebuilt).collect()),
        Value::Object(map) => {
            let mut copy = serde_json::Map::new();
            for (key, item) in map {
                copy.insert(key.clone(), rebuilt(item));
            }
            Value::Object(copy)
        }
        scalar => scalar.clone(),
    }
}

/// What an adapter's tests check a document's drawing against: every icon it
/// names is a name `design/icon-system/bindings/workbench.json` binds, and
/// every mark id it names is a mark of the registry (`design/icon-system/marks`).
#[cfg(any(test, feature = "test-support"))]
pub mod drawn {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use prisena_model::document::{
        Block, Breadcrumb, LinkTarget, OutlineNode, Page, PageDescriptor, TableColumn, TreeNode,
        Value,
    };

    fn registry() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../design/icon-system")
    }

    /// Every Workbench icon name the registry binds.
    pub fn bound_icons() -> BTreeSet<String> {
        let text = std::fs::read_to_string(registry().join("bindings/workbench.json"))
            .expect("the Workbench bindings are tracked");
        let value: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
        value["bindings"]
            .as_object()
            .expect("a name table")
            .keys()
            .cloned()
            .collect()
    }

    /// Whether the registry holds a mark with this id: its path is the id's
    /// segments under `marks/`.
    pub fn mark_exists(id: &str) -> bool {
        let mut path = registry().join("marks");
        path.extend(id.split('.'));
        path.join("mark.json").is_file()
    }

    /// The icon names, mark ids and structural levels one set of document
    /// pieces names.
    #[derive(Default)]
    pub struct Glyphs {
        pub icons: Vec<String>,
        pub marks: Vec<String>,
        /// The levels table columns name, which the plugin must declare.
        pub levels: Vec<String>,
    }

    impl Glyphs {
        fn icon(&mut self, icon: &Option<String>) {
            self.icons.extend(icon.iter().cloned());
        }

        fn crumbs(&mut self, crumbs: &[Breadcrumb]) {
            crumbs.iter().for_each(|crumb| self.icon(&crumb.icon));
        }

        fn descriptor(&mut self, page: &PageDescriptor) {
            self.icon(&page.icon);
            self.crumbs(&page.breadcrumbs);
        }

        fn target(&mut self, target: &LinkTarget) {
            if let LinkTarget::DeferredPage { page } = target {
                self.descriptor(page);
            }
        }

        fn value(&mut self, value: &Value) {
            match value {
                Value::Text { mark, .. } => self.marks.extend(mark.iter().cloned()),
                Value::Link {
                    target, icon, mark, ..
                } => {
                    self.icon(icon);
                    self.marks.extend(mark.iter().cloned());
                    self.target(target);
                }
                // A typed data type draws its family's mark.
                Value::Type { family, .. } => self.marks.push(family.mark_id().into()),
                Value::List { items, .. } => items.iter().for_each(|item| self.value(item)),
                _ => {}
            }
        }

        fn columns(&mut self, columns: &[TableColumn]) {
            self.levels
                .extend(columns.iter().filter_map(|column| column.level.clone()));
        }

        fn tree(&mut self, node: &TreeNode) {
            self.icon(&node.icon);
            if let Some(value) = &node.value {
                self.value(value);
            }
            node.children.iter().for_each(|child| self.tree(child));
        }

        pub fn page(&mut self, page: &Page) {
            self.icon(&page.icon);
            self.crumbs(&page.breadcrumbs);
            page.tags.iter().for_each(|tag| self.value(tag));
            page.actions.iter().for_each(|action| self.value(action));
            for block in &page.blocks {
                self.icons.extend(block.icon().map(str::to_owned));
                match block {
                    Block::KeyValues { rows, .. } => rows.iter().for_each(|row| {
                        self.icon(&row.icon);
                        self.value(&row.value);
                    }),
                    Block::Table { columns, rows, .. } => {
                        self.columns(columns);
                        rows.iter().flatten().for_each(|value| self.value(value))
                    }
                    Block::Tree { root, .. } => self.tree(root),
                    Block::TreeTable { columns, rows, .. } => {
                        self.columns(columns);
                        for row in rows {
                            self.icon(&row.icon);
                            row.cells.iter().for_each(|value| self.value(value));
                            if let Some(link) = &row.link {
                                self.target(link);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        pub fn outline(&mut self, nodes: &[OutlineNode]) {
            for node in nodes {
                self.icon(&node.icon);
                if let Some(page) = &node.deferred_page {
                    self.descriptor(page);
                }
                self.outline(&node.children);
            }
        }

        /// Every name and id resolves, and every level is one of the plugin's
        /// `declared` levels; returns how many were checked.
        pub fn assert_resolved(&self, declared: &[&str]) -> usize {
            let icons = bound_icons();
            for icon in &self.icons {
                assert!(
                    icons.contains(icon),
                    "`{icon}` is not a bound Workbench icon"
                );
            }
            for mark in &self.marks {
                assert!(mark_exists(mark), "`{mark}` is not a registry mark");
            }
            for level in &self.levels {
                assert!(
                    declared.contains(&level.as_str()),
                    "`{level}` is not a level the plugin declares"
                );
            }
            self.icons.len() + self.marks.len() + self.levels.len()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use datafusion::arrow::array::{Int64Array, StringArray};
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use prisena_model::document::{Block, Value};

    use super::*;
    use crate::local_source::tests::{observed, scratch};
    use crate::tabular_frame::decode_frame;

    #[test]
    fn ordinary_file_pages_preserve_routes_values_and_tools() {
        let path = scratch("file-document", b"id\n1\n");
        let source = observed(&path);
        let warning = "Observed an incomplete sample".to_owned();
        let overview = local_file_overview(
            "session-file",
            &source,
            None,
            vec![warning.clone()],
            vec!["id".into()],
        );
        assert_eq!(overview.source_name, "source.csv");
        assert_eq!(overview.source_revision, source.source_revision());
        assert_eq!(overview.file_size, Some(5));
        assert_eq!(overview.modified_at, Some(source.modified_timestamp()));

        let column = table_column("id", "ID", ValueKind::Number);
        let row = root_tree_row("first".into(), "schema", vec![Value::count(1)]);
        let operation = operation_of("csv", "csv.preview");
        let landing = document_page(
            "overview",
            "Overview",
            "dataFile",
            "File",
            vec![
                metrics(
                    "Shape",
                    "dataFile",
                    vec![count_metric("Rows", 1, "results", "record")],
                ),
                local_file_properties(&overview, &source, "dataFile"),
                badges("dataFile", vec![badge("compiled", BadgeTone::Info)]),
                warnings(vec![warning]),
            ],
        );
        let sample = document_section(
            "sample",
            "Sample",
            "preview",
            vec![
                embedded_rows("Rows", "preview", operation, Some(vec![column.clone()])),
                expanded_tree_table("Columns", "schema", vec![column], vec![row], None),
            ],
        );
        let document =
            document_from_pages(&overview.source_name, [(landing, None), (sample, Some(1))]);
        document.validate().unwrap();
        assert_eq!(document.outline[1].page_id.as_deref(), Some("sample"));
        assert_eq!(document.outline[1].count, Some(1));
        assert_eq!(document.pages[0].blocks[1].tool(), BlockTool::Properties);
        assert_eq!(document.pages[1].blocks[0].tool(), BlockTool::None);
        assert!(matches!(
            &document.pages[1].blocks[1],
            Block::TreeTable { rows, filterable: true, expanded: TreeTableExpansion::All {}, .. }
                if rows[0].depth == 1 && rows[0].parent_id.is_none()
        ));
        let page = document.pages[1].clone();
        let result = page_result(page.clone()).unwrap();
        assert_eq!(
            result.private_result.as_ref(),
            encode_document_page(page).unwrap()
        );
        assert!(result.published_session_id.is_none());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn rows_result_uses_the_bounded_schema_and_existing_frame() {
        let source_schema = Schema::new(
            (0..=MAX_ROWS_COLUMNS)
                .map(|index| Field::new(format!("c{index}"), DataType::Int64, false))
                .collect::<Vec<_>>(),
        );
        let (schema, indices) = rows_schema_prefix(&source_schema);
        assert_eq!(indices, (0..MAX_ROWS_COLUMNS).collect::<Vec<_>>());
        assert_eq!(schema.fields().len(), MAX_ROWS_COLUMNS);
        let batches = [RecordBatch::new_empty(schema.clone())];
        let window = || RowsWindow::whole_source(99, 3, 2, (MAX_ROWS_COLUMNS + 1) as u64, &[]);
        assert_eq!(window().offset, 2);
        let result =
            rows_result(schema.clone(), &batches, window(), MAX_ROWS_RESPONSE_BYTES).unwrap();
        assert_eq!(
            result.private_result.as_ref(),
            encode_rows_frame(schema, &batches, window(), MAX_ROWS_RESPONSE_BYTES).unwrap(),
        );
        assert!(result.published_session_id.is_none());
    }

    #[test]
    fn database_catalog_hints_keep_raw_paths_and_never_truncate() {
        use datafusion::datasource::MemTable;

        let schema = Arc::new(Schema::new(vec![
            Field::new("a.b", DataType::Utf8, true),
            Field::new(
                "a",
                DataType::Struct(Fields::from(vec![Field::new("b", DataType::Int64, true)])),
                true,
            ),
        ]));
        let provider = Arc::new(MemTable::try_new(schema, vec![vec![]]).unwrap());
        let table = |index: usize| SchemaQueryTable {
            schema: "模式.\"".into(),
            table: format!("table{index}"),
            provider: provider.clone(),
        };
        let catalog = query_catalog(&[table(0)], None).unwrap();
        assert_eq!(
            catalog.tables[0]
                .columns
                .iter()
                .map(|column| column.segments.clone())
                .collect::<Vec<_>>(),
            [
                vec!["a.b".to_owned()],
                vec!["a".into()],
                vec!["a".into(), "b".into()]
            ]
        );
        assert!(query_catalog(&[], None).unwrap().tables.is_empty());
        assert!(
            query_catalog(
                &[table(0)],
                Some(QueryRelationV1 {
                    schema: "missing".into(),
                    table: "table0".into()
                })
            )
            .is_err()
        );
        assert!(
            query_catalog(
                &(0..MAX_QUERY_CATALOG_TABLES + 1)
                    .map(table)
                    .collect::<Vec<_>>(),
                None
            )
            .is_err()
        );
        assert!(query_catalog(&[table(0), table(0)], None).is_err());
    }

    #[test]
    fn query_columns_name_fields_and_struct_members_as_sql_reads_them() {
        let address = DataType::Struct(Fields::from(vec![
            Field::new("city", DataType::Utf8, true),
            Field::new(
                "geo",
                DataType::Struct(Fields::from(vec![Field::new(
                    "lat",
                    DataType::Float64,
                    true,
                )])),
                true,
            ),
        ]));
        let tags = DataType::List(Arc::new(Field::new("element", DataType::Utf8, true)));
        let schema = Schema::new(vec![
            Field::new("id", DataType::Int64, false),
            Field::new("address", address, true),
            Field::new("tags", tags, true),
            // Unstatable names are left out; a dotted top-level name that
            // repeats a member path is listed once.
            Field::new("line\nbreak", DataType::Utf8, true),
            Field::new("address.city", DataType::Utf8, true),
        ]);
        assert_eq!(
            query_columns(&schema),
            [
                "id",
                "address",
                "address.city",
                "address.geo",
                "address.geo.lat",
                "tags"
            ]
        );
        let wide = Schema::new(
            (0..MAX_COLUMNS_HINT + 3)
                .map(|index| Field::new(format!("c{index}"), DataType::Int64, true))
                .collect::<Vec<_>>(),
        );
        assert_eq!(query_columns(&wide).len(), MAX_COLUMNS_HINT);
    }

    #[test]
    fn text_limits_preserve_utf8_evidence_and_fit_even_below_an_ellipsis() {
        assert_eq!(bounded_utf8("a\n\té", 5), "a\n\té");
        assert_eq!(bounded_utf8("abcdef", 5), "ab…");
        assert_eq!(bounded_utf8("ééé", 5), "é…");
        assert_eq!(bounded_utf8("🦀🦀", 7), "🦀…");
        for maximum in 0..3 {
            assert_eq!(bounded_utf8("abcdef", maximum), "");
        }
        assert_eq!(bounded_utf8("", 0), "");
        assert_eq!(bounded_utf8("a", 1), "a");
    }

    #[test]
    fn open_caveats_are_the_open_attempts_and_go_to_the_properties_tool() {
        assert!(open_caveats(&[]).is_none());
        let warnings = vec!["First.".to_owned(), "Second.".to_owned()];
        let Some(Block::Warnings {
            items, scope, tool, ..
        }) = open_caveats(&warnings)
        else {
            panic!("a warnings block")
        };
        assert_eq!(items, warnings);
        assert_eq!(scope.as_deref(), Some(OPEN_ATTEMPT));
        assert_eq!(tool, Some(BlockTool::Properties));
    }

    #[test]
    fn a_withheld_reads_reason_becomes_the_clause_of_its_caveat() {
        let lead = "Preview and Query are unavailable";
        assert_eq!(
            withheld_caveat(lead, "The data files are not plain Parquet"),
            "Preview and Query are unavailable: the data files are not plain Parquet."
        );
        assert_eq!(
            withheld_caveat(lead, "A table property is not supported"),
            "Preview and Query are unavailable: a table property is not supported."
        );
        // An acronym, a lower-case start and an empty reason keep their case.
        assert_eq!(
            withheld_caveat(lead, "MOR capture admits no recipe"),
            "Preview and Query are unavailable: MOR capture admits no recipe."
        );
        assert_eq!(
            withheld_caveat("Preview is unavailable", "x"),
            "Preview is unavailable: x."
        );
        assert_eq!(
            withheld_caveat("Preview is unavailable", "É"),
            "Preview is unavailable: é."
        );
        assert_eq!(
            withheld_caveat("Preview is unavailable", ""),
            "Preview is unavailable: ."
        );
    }

    #[test]
    fn a_source_title_is_a_valid_label_of_its_name() {
        assert_eq!(source_title("orders", "Table"), "orders");
        assert_eq!(source_title("", "Delta table"), "Delta table");
        assert_eq!(source_title("a\nb", "Table"), "a\u{FFFD}b");
        let long = "é".repeat(MAX_LABEL_BYTES);
        let title = source_title(&long, "Table");
        assert!(title.len() <= MAX_LABEL_BYTES && title.ends_with('…'));
        // Every name gives what the model admits as a label.
        for name in ["orders", "a\nb", long.as_str(), "\u{7}", ""] {
            let title = source_title(name, "Table");
            assert!(!title.is_empty() && title.len() <= MAX_LABEL_BYTES);
            assert!(!title.chars().any(char::is_control));
        }
    }

    #[test]
    fn a_columns_hint_names_each_read_column_or_states_none() {
        let hint = columns_hint([
            ("id", ValueKind::Number),
            ("flag", ValueKind::Boolean),
            ("name", ValueKind::Text),
        ])
        .unwrap();
        assert_eq!(
            hint.iter()
                .map(|column| (column.id.as_str(), column.label.as_str(), column.kind))
                .collect::<Vec<_>>(),
            [
                ("id", "id", ValueKind::Number),
                ("flag", "flag", ValueKind::Boolean),
                ("name", "name", ValueKind::Text)
            ]
        );
        assert!(
            hint.iter()
                .all(|column| column.tone.is_none() && column.level.is_none())
        );
        assert_eq!(hint.capacity(), 3);
        // Exactly its Vec slots and each name twice.
        assert_eq!(
            columns_hint_bytes(["id", "flag", "name"]),
            Some(3 * size_of::<TableColumn>() + 2 * 10)
        );
        // A name that cannot be a label, a repeat, no column or too many give
        // no hint rather than a misstated one.
        let long = "x".repeat(MAX_LABEL_BYTES + 1);
        for names in [
            vec!["id", ""],
            vec!["id", "a\nb"],
            vec!["id", long.as_str()],
            vec!["id", "id"],
            vec![],
        ] {
            assert!(
                columns_hint(names.iter().map(|name| (*name, ValueKind::Text))).is_none(),
                "{names:?}"
            );
        }
        let wide = (0..=MAX_COLUMNS_HINT)
            .map(|index| format!("c{index}"))
            .collect::<Vec<_>>();
        assert!(columns_hint(wide.iter().map(|name| (name.as_str(), ValueKind::Text))).is_none());
        assert!(
            columns_hint(
                wide[..MAX_COLUMNS_HINT]
                    .iter()
                    .map(|name| (name.as_str(), ValueKind::Text))
            )
            .is_some()
        );
        // Kinds follow Parquet's: numbers and booleans, everything else text.
        assert_eq!(hint_kind(DataTypeFamily::Number), ValueKind::Number);
        assert_eq!(hint_kind(DataTypeFamily::Boolean), ValueKind::Boolean);
        for family in [
            DataTypeFamily::Text,
            DataTypeFamily::Binary,
            DataTypeFamily::Temporal,
            DataTypeFamily::Nested,
            DataTypeFamily::Other,
        ] {
            assert_eq!(hint_kind(family), ValueKind::Text);
        }
    }

    #[test]
    fn json_rows_stop_at_the_first_shortfall_even_if_a_later_row_would_fit() {
        let mut rows = BoundedJsonRows::new(4, 10);
        assert!(rows.try_push("ab"));
        assert!(!rows.try_push("too large"));
        assert!(!rows.try_push("c"));
        assert!(rows.is_full());
        assert_eq!(rows.into_rows(), ["ab"]);
    }

    #[test]
    fn json_rows_count_encoded_utf8_escapes_and_separators_at_the_exact_byte_bound() {
        let mut rows = BoundedJsonRows::new(3, 10);
        // Each JSON string encodes to four bytes, plus its reserved separator.
        assert!(rows.try_push("\""));
        assert!(rows.try_push("é"));
        assert!(!rows.try_push(""));
        assert_eq!(rows.into_rows(), ["\"", "é"]);
    }

    #[test]
    fn json_rows_respect_count_and_zero_bounds_without_reordering() {
        let mut rows = BoundedJsonRows::new(2, usize::MAX);
        assert!(rows.try_push(3));
        assert!(rows.try_push(1));
        assert!(rows.is_full());
        assert!(!rows.try_push(2));
        assert_eq!(rows.into_rows(), [3, 1]);
        for (count, bytes) in [(0, 10), (10, 0)] {
            let mut rows = BoundedJsonRows::new(count, bytes);
            assert!(!rows.try_push(1));
            assert!(rows.is_full());
            assert!(rows.into_rows().is_empty());
        }
    }

    #[test]
    fn json_rows_stop_when_a_row_cannot_be_serialized() {
        struct Refused;
        impl serde::Serialize for Refused {
            fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
                Err(serde::ser::Error::custom("fixture row cannot be encoded"))
            }
        }
        let mut rows = BoundedJsonRows::new(10, usize::MAX);
        assert!(!rows.try_push(Refused));
        assert!(rows.is_full());
        assert!(rows.into_rows().is_empty());
    }

    fn page(id: &str) -> Page {
        Page {
            id: id.into(),
            title: "Overview".into(),
            icon: None,
            breadcrumbs: Vec::new(),
            tags: Vec::new(),
            blocks: vec![Block::Warnings {
                items: vec!["checked".into()],
                tool: None,
                icon: None,
                scope: None,
                tone: None,
                provenance: None,
            }],
            load: None,
            detail: None,
            kind: None,
            actions: Vec::new(),
        }
    }

    fn overview() -> DocumentOverviewV1 {
        DocumentOverviewV1 {
            session_id: "session-1".into(),
            source_name: "a.csv".into(),
            source_path: "/tmp/a.csv".into(),
            source_revision: "rev·1".into(),
            file_size: Some(3),
            modified_at: Some("2026-09-27T00:00:00.000Z".into()),
            warnings: Vec::new(),
            query_columns: Vec::new(),
            query_tables: Vec::new(),
            query_catalog: None,
        }
    }

    #[test]
    fn open_and_page_payloads_are_validated_before_they_leave_the_worker() {
        let document = InspectionDocumentV1::new(
            "a.csv",
            vec![OutlineNode {
                id: "overview".into(),
                label: "Overview".into(),
                page_id: Some("overview".into()),
                ..OutlineNode::default()
            }],
            vec![page("overview")],
        );
        let bytes = encode_open_document(overview(), document.clone()).unwrap();
        let wire: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(wire["schemaVersion"], "prisena-open-document-v1");
        assert_eq!(wire["document"]["pages"][0]["id"], "overview");

        let mut broken = document;
        broken.outline[0].page_id = Some("missing".into());
        assert_eq!(
            encode_open_document(overview(), broken).unwrap_err(),
            AdapterFailure::new("invalidDocument", "documentUnknownPage")
        );

        let page_bytes = encode_document_page(page("schema")).unwrap();
        let wire: serde_json::Value = serde_json::from_slice(&page_bytes).unwrap();
        assert_eq!(wire["schemaVersion"], "prisena-document-page-v1");
        let mut deferred = page("schema");
        deferred.blocks.clear();
        deferred.load = Some(OperationRef::new("csv.schema"));
        assert_eq!(
            encode_document_page(deferred).unwrap_err().code,
            "invalidDocument"
        );
        assert_eq!(
            operation_of("csv", "csv.preview").function_id,
            "csv.preview"
        );
        assert_eq!(Value::count(3), Value::number(3.0));
    }

    #[test]
    fn a_rows_request_carries_the_block_request_and_a_bounded_window() {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Own {}
        let (_, window) =
            decode_rows_request::<Own>(br#"{"request":{},"offset":5,"limit":50}"#, "rows").unwrap();
        assert_eq!((window.offset, window.limit), (5, 50));
        for bad in [
            br#"{"request":{},"offset":0,"limit":0}"#.as_slice(),
            br#"{"request":{},"offset":0,"limit":101}"#,
            br#"{"request":{"x":1},"offset":0,"limit":1}"#,
            br#"{"request":{},"offset":0,"limit":1,"extra":1}"#,
            br#"{"request":[],"offset":0,"limit":1}"#,
        ] {
            assert!(decode_rows_request::<Own>(bad, "rows").is_err());
        }
    }

    fn batch(rows: i64) -> (SchemaRef, RecordBatch) {
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::Int64, false),
            Field::new("note", DataType::Utf8, true),
        ]));
        let batch = RecordBatch::try_new(
            Arc::clone(&schema),
            vec![
                Arc::new(Int64Array::from((0..rows).collect::<Vec<_>>())),
                Arc::new(StringArray::from(
                    (0..rows)
                        .map(|row| Some(format!("note-{row:0>60}")))
                        .collect::<Vec<_>>(),
                )),
            ],
        )
        .unwrap();
        (schema, batch)
    }

    #[test]
    fn a_rows_frame_restates_its_window_and_fits_its_allowance() {
        let (schema, rows) = batch(20);
        let frame = encode_rows_frame(
            Arc::clone(&schema),
            std::slice::from_ref(&rows),
            RowsWindow {
                offset: 0,
                limit: 10,
                total: Some(20),
                scope: &[Breadcrumb::with_icon("Row Group #0", "rowGroup")],
                unavailable: None,
                total_columns: 3,
                annotations: &[],
                notes: &[],
                warnings: &[],
            },
            u64::MAX,
        )
        .unwrap();
        let (header, decoded_schema, batches) = decode_frame(&frame);
        assert_eq!(header["schemaVersion"], DOCUMENT_ROWS_SCHEMA_V1);
        assert_eq!(header["retainedRows"], 10);
        assert_eq!(header["total"], 20);
        assert_eq!(header["capturedColumns"], 2);
        assert_eq!(header["totalColumns"], 3);
        assert_eq!(header["columns"][0]["typeFamily"], "number");
        assert_eq!(
            header["scope"],
            serde_json::json!([{ "label": "Row Group #0", "icon": "rowGroup" }])
        );
        assert_eq!(decoded_schema, schema);
        assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 10);

        let small = encode_rows_frame(
            Arc::clone(&schema),
            std::slice::from_ref(&rows),
            RowsWindow {
                offset: 0,
                limit: 20,
                total: None,
                scope: &[],
                unavailable: None,
                total_columns: 2,
                annotations: &[],
                notes: &[],
                warnings: &[],
            },
            1_500,
        )
        .unwrap();
        assert!(small.len() <= 1_500);
        let (header, _, batches) = decode_frame(&small);
        assert_eq!(header["byteLimited"], true);
        assert_eq!(header["total"], serde_json::Value::Null);
        let kept = batches.iter().map(RecordBatch::num_rows).sum::<usize>() as u64;
        assert_eq!(header["retainedRows"], kept);
        assert!(kept < 20);

        assert_eq!(
            encode_rows_frame(
                schema,
                &[rows],
                RowsWindow {
                    offset: 0,
                    limit: 1,
                    total: Some(1),
                    scope: &[],
                    unavailable: None,
                    total_columns: 2,
                    annotations: &[],
                    notes: &[],
                    warnings: &[],
                },
                64,
            )
            .unwrap_err(),
            AdapterFailure::new("resultTooLarge", "rows")
        );
    }

    fn rows_window(limit: u64) -> RowsWindow<'static> {
        RowsWindow {
            offset: 0,
            limit,
            total: None,
            scope: &[],
            unavailable: None,
            total_columns: 2,
            annotations: &[],
            notes: &[],
            warnings: &[],
        }
    }

    #[test]
    fn direct_rows_sink_matches_the_legacy_frame_and_keeps_source_failure_unchanged() {
        let (schema, batch) = batch(20);
        let expected = encode_rows_frame_from_iter(
            schema.clone(),
            std::iter::once(Ok(batch.clone())),
            rows_window(10),
            1_500,
        )
        .unwrap();
        let mut written = Vec::new();
        encode_rows_frame_from_iter_to_writer(
            schema.clone(),
            std::iter::once(Ok(batch)),
            rows_window(10),
            1_500,
            &mut written,
        )
        .unwrap();
        assert_eq!(written, expected);
        let original = AdapterFailure::new("sourceChanged", "actual-member");
        let mut empty = Vec::new();
        let result = encode_rows_frame_from_iter_to_writer(
            schema,
            std::iter::once(Err(original.clone())),
            rows_window(10),
            1_500,
            &mut empty,
        );
        assert_eq!(result.unwrap_err(), original);
        assert!(empty.is_empty());
    }

    // An owning reader may pay for raw Arrow aliases without attaching its owner
    // to each yielded RecordBatch. The probe belongs only to that reader.
    struct RowsIteratorOwner(std::rc::Rc<std::cell::Cell<bool>>);

    impl Drop for RowsIteratorOwner {
        fn drop(&mut self) {
            assert!(!self.0.replace(true), "iterator owner dropped twice");
        }
    }

    fn owner_bearing_rows(
        rows: RecordBatch,
        dropped: std::rc::Rc<std::cell::Cell<bool>>,
    ) -> impl Iterator<Item = Result<RecordBatch, AdapterFailure>> {
        let owner = RowsIteratorOwner(dropped);
        let mut rows = Some(rows);
        std::iter::from_fn(move || {
            let _owner = &owner;
            rows.take().map(Ok)
        })
    }

    enum RowsWriterFinish {
        Success,
        Error,
        Panic,
    }

    struct RowsOwnerCheckingWriter {
        dropped: std::rc::Rc<std::cell::Cell<bool>>,
        bytes: Vec<u8>,
        first_write: bool,
        encoding_end: bool,
        finish: RowsWriterFinish,
    }

    impl std::io::Write for RowsOwnerCheckingWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            assert!(
                !self.dropped.get(),
                "owning iterator dropped before a final frame write"
            );
            self.first_write = true;
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            // Arrow StreamWriter::finish flushes after its actual EOS write.
            assert!(self.first_write);
            assert!(
                !self.dropped.get(),
                "owning iterator dropped before IPC EOS"
            );
            self.encoding_end = true;
            match self.finish {
                RowsWriterFinish::Success => Ok(()),
                RowsWriterFinish::Error => Err(std::io::Error::other("rows-finish-error")),
                RowsWriterFinish::Panic => std::panic::panic_any("rows-finish-panic"),
            }
        }
    }

    fn rows_owner_writer(
        finish: RowsWriterFinish,
    ) -> (std::rc::Rc<std::cell::Cell<bool>>, RowsOwnerCheckingWriter) {
        let dropped = std::rc::Rc::new(std::cell::Cell::new(false));
        let writer = RowsOwnerCheckingWriter {
            dropped: std::rc::Rc::clone(&dropped),
            bytes: Vec::new(),
            first_write: false,
            encoding_end: false,
            finish,
        };
        (dropped, writer)
    }

    #[test]
    fn direct_rows_sink_keeps_the_owning_iterator_through_first_write_and_ipc_finish() {
        let (schema, rows) = batch(10);
        let (dropped, mut writer) = rows_owner_writer(RowsWriterFinish::Success);
        encode_rows_frame_from_iter_to_writer(
            schema,
            owner_bearing_rows(rows, std::rc::Rc::clone(&dropped)),
            rows_window(10),
            100_000,
            &mut writer,
        )
        .unwrap();
        assert!(writer.first_write && writer.encoding_end);
        assert!(dropped.get());
        let (header, _, batches) = decode_frame(&writer.bytes);
        assert_eq!(header["retainedRows"], 10);
        assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 10);
    }

    #[test]
    fn direct_rows_sink_keeps_the_owning_iterator_until_the_real_finish_error() {
        let (schema, rows) = batch(10);
        let (dropped, mut writer) = rows_owner_writer(RowsWriterFinish::Error);
        let error = encode_rows_frame_from_iter_to_writer(
            schema,
            owner_bearing_rows(rows, std::rc::Rc::clone(&dropped)),
            rows_window(10),
            100_000,
            &mut writer,
        )
        .unwrap_err();
        assert_eq!(error, AdapterFailure::new("privateResult", "arrow"));
        assert!(writer.first_write && writer.encoding_end);
        assert!(dropped.get());
    }

    #[test]
    fn direct_rows_sink_keeps_the_owning_iterator_until_the_original_finish_panic() {
        let (schema, rows) = batch(10);
        let (dropped, mut writer) = rows_owner_writer(RowsWriterFinish::Panic);
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            encode_rows_frame_from_iter_to_writer(
                schema,
                owner_bearing_rows(rows, std::rc::Rc::clone(&dropped)),
                rows_window(10),
                100_000,
                &mut writer,
            )
        }))
        .unwrap_err();
        assert_eq!(
            panic.downcast_ref::<&'static str>(),
            Some(&"rows-finish-panic")
        );
        assert!(writer.first_write && writer.encoding_end);
        assert!(dropped.get());
    }

    #[test]
    fn an_incremental_rows_window_stops_before_another_decode_after_its_row_or_byte_limit() {
        use std::cell::Cell;

        let (schema, _) = batch(1);
        let wide = RecordBatch::try_new(
            Arc::clone(&schema),
            vec![
                Arc::new(Int64Array::from(vec![1])),
                Arc::new(StringArray::from(vec![
                    "x".repeat(ROWS_CELL_CHARACTERS + 100),
                ])),
            ],
        )
        .unwrap();
        for (rows, allowance, byte_limited) in [(1, 32_000, false), (10, 2_000, true)] {
            let calls = Cell::new(0);
            let batches = std::iter::from_fn(|| {
                calls.set(calls.get() + 1);
                assert_eq!(
                    calls.get(),
                    1,
                    "full retention must precede iterator.next()"
                );
                Some(Ok(wide.clone()))
            });
            let frame = encode_rows_frame_from_iter(
                Arc::clone(&schema),
                batches,
                rows_window(rows),
                allowance,
            )
            .unwrap();
            let (header, _, decoded) = decode_frame(&frame);
            assert_eq!(calls.get(), 1);
            assert_eq!(header["byteLimited"], byte_limited);
            assert!(frame.len() as u64 <= allowance);
            if !byte_limited {
                assert_eq!(header["truncatedCells"], 1);
                let text = decoded[0]
                    .column(1)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                assert_eq!(text.value(0).chars().count(), ROWS_CELL_CHARACTERS);
            }
        }
    }

    #[test]
    fn an_incremental_rows_window_propagates_a_source_failure_without_a_partial_frame() {
        let (schema, rows) = batch(1);
        let failure = AdapterFailure::new("sourceChanged", "revision");
        let result = encode_rows_frame_from_iter(
            schema,
            [Ok(rows), Err(failure.clone())].into_iter(),
            rows_window(2),
            32_000,
        );
        assert_eq!(result.unwrap_err(), failure);
    }
}
