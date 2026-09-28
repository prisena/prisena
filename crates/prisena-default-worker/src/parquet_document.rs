//! The Parquet plugin's Inspection Document (ADR-0155 decision 5, P5b-2).
//!
//! Everything the plugin shows about one Session is published as document
//! pages built here from the evidence the leaf crate retains at Open; the
//! adapter (`parquet_adapter.rs`) routes each Function to one of these
//! builders. Nothing here reads a source: every page but Page detail is
//! projected from the retained arena with zero source I/O, and Page detail is
//! built from the bounded evidence its explicit live read returned.
//!
//! The pages and the Functions that return them:
//!
//! | Page | Id | Returned by |
//! | --- | --- | --- |
//! | Overview (landing) | `overview` | the Open result |
//! | Schema | `schema` | `parquet.schema {}` |
//! | Schema field | `schema-field:<fnv64 of the path>` | `parquet.schema {fieldPath}` |
//! | Row Groups | `row-groups` | `parquet.row-groups {offset, limit}` |
//! | Row Group | `row-group:<k>` | `parquet.column-chunks {rowGroup, offset, limit}` |
//! | Column Chunk | `column-chunk:<k>:<c>` | `parquet.pages {rowGroup, column, offset, limit}` |
//! | Page | `page:<k>:<c>:<p>` | `parquet.pages {rowGroup, column, page}` |
//! | Page detail | `page-detail:<k>:<c>:<p>` | the live read `parquet.page-introspect {rowGroup, column, page}` |
//!
//! Only the first four are listed in the document; the rest are reached
//! through [`LinkTarget::DeferredPage`] links and lazily listed Outline
//! children (the same projections with `outline: true`). Table windows page
//! with `more`/`previous`, and every `rows` block reads through the live read
//! `parquet.preview` with a `scope`.
//!
//! Every page speaks the Semantic Mark Registry's grammar the Parquet pages
//! had before the Inspection Document (ADR-0075, ADR-0104, ADR-0107,
//! ADR-0111): each level has its Workbench icon (the file `parquet`, Row
//! Group `rowGroup`, Column Chunk `columnChunk`, Page `page`, Page detail
//! `pageData`, schema `schema`) on its pages, crumbs, Outline rows, cards and
//! the links that open it; the Overview and Row Groups pages open with the
//! file's metric strip; a type label carries its Data Type family's mark, a
//! codec or encoding token its storage mark, a Page kind its Structure mark
//! and a repetition its cardinality companion. The Adapter classifies each
//! from a typed fact or the leaf crate's closed token, never from free text.

use datafusion::arrow::datatypes::SchemaRef;
use prisena_model::document::{
    Block, BlockTool, DetailPart, DocumentOverviewV1, InspectionDocumentV1, KeyValueRow,
    KeyValuesLayout, LinkTarget, MAX_BREADCRUMBS, MAX_LABEL_BYTES, MAX_REQUEST_BYTES,
    MAX_TEXT_BYTES, MAX_TREE_NODES, OperationRef, OutlineNode, Page, PageDescriptor, TableColumn,
    TreeNode, Value, ValueKind,
};
use prisena_model::quick_look::{QuickLookSeedV1, QuickLookSubject};
use prisena_model::storage_mark::{codec_token, compression_codec_mark, value_encoding_mark};
use prisena_parquet::{
    ColumnChunk, ColumnChunkPage, PageDecodedEntries, PagePayloadSectionKind, ParquetOverview,
    ParquetPage, ParquetPageDetail, ParquetPageKind, ParquetPagePage, ParquetStructureCounts,
    RowGroup, RowGroupPage, RowRangeSource, SchemaField,
};
use serde_json::json;

/// The window every listing asks for, as the UI asked for it before.
pub(crate) const WINDOW_ROWS: usize = 100;

pub(crate) const OVERVIEW: &str = "overview";
pub(crate) const SCHEMA: &str = "schema";
pub(crate) const ROW_GROUPS: &str = "row-groups";

/// The `custom` block kind of the Quick Look picture.
pub(crate) const QUICK_LOOK_KIND: &str = "parquet.quick-look";

/// The Workbench icons the document names, every one bound by
/// `design/icon-system/bindings/workbench.json` (the tests hold them there).
mod icon {
    /// The file itself: the target's pictorial mark.
    pub(super) const PARQUET: &str = "parquet";
    pub(super) const DATA_FILE: &str = "dataFile";
    pub(super) const SCHEMA: &str = "schema";
    pub(super) const ROW_GROUP: &str = "rowGroup";
    pub(super) const COLUMN_CHUNK: &str = "columnChunk";
    pub(super) const PAGE: &str = "page";
    pub(super) const PAGE_DATA: &str = "pageData";
    pub(super) const RESULTS: &str = "results";
    pub(super) const PREVIEW: &str = "preview";
    pub(super) const EVIDENCE: &str = "evidence";
    pub(super) const NAVIGATE: &str = "navigate";
    pub(super) const INTROSPECT: &str = "introspect";
    pub(super) const TAB_GROUP: &str = "tabGroup";
    pub(super) const OUTLINE: &str = "outline";
    pub(super) const FIELD_REQUIRED: &str = "fieldRequired";
    pub(super) const FIELD_OPTIONAL: &str = "fieldOptional";
    pub(super) const FIELD_REPEATED: &str = "fieldRepeated";
}

/// The Semantic Mark of the Page's stored payload.
const STORED_PAYLOAD_MARK: &str = "structure.stored-payload";

// ---------------------------------------------------------------------------
// Bounded text
// ---------------------------------------------------------------------------

/// Cut `value` at a character boundary to at most `maximum` bytes, marking a
/// cut with an ellipsis.
fn bounded(value: &str, maximum: usize) -> String {
    if value.len() <= maximum {
        return value.to_owned();
    }
    let mut end = maximum.saturating_sub('…'.len_utf8());
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &value[..end])
}

/// One line of source evidence as a document label: control characters are
/// replaced and the text is cut to the label bound. Empty evidence reads as
/// a dash rather than as an invalid label.
fn label_of(value: &str) -> String {
    let clean = value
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
        "—".to_owned()
    } else {
        bounded(&clean, MAX_LABEL_BYTES)
    }
}

/// Source evidence as a document text value: only line breaks and tabs keep
/// their control meaning, and the text is cut to the text bound.
fn text_of(value: &str) -> String {
    let clean = value
        .chars()
        .map(|character| {
            if character.is_control() && !matches!(character, '\n' | '\r' | '\t') {
                '\u{FFFD}'
            } else {
                character
            }
        })
        .collect::<String>();
    bounded(&clean, MAX_TEXT_BYTES)
}

fn text(value: &str) -> Value {
    Value::text(text_of(value))
}

fn count(value: impl TryInto<u64>) -> Value {
    value
        .try_into()
        .map_or_else(|_| Value::absent("not representable"), Value::count)
}

fn optional_count(value: Option<impl TryInto<u64>>, reason: &str) -> Value {
    value.map_or_else(|| Value::absent(reason), count)
}

/// Uncompressed ÷ compressed, rounded to two places; `None` when nothing was
/// stored.
fn compression_ratio(uncompressed: u64, compressed: u64) -> Option<f64> {
    (compressed > 0).then(|| (uncompressed as f64 / compressed as f64 * 100.0).round() / 100.0)
}

/// The compression ratio as a value, or absent when nothing was stored.
fn ratio(uncompressed: u64, compressed: u64) -> Value {
    compression_ratio(uncompressed, compressed)
        .map_or_else(|| Value::absent("nothing stored"), Value::number)
}

/// What a compressed size is a part of, as the metric tile's detail: the
/// uncompressed size and the ratio between them, as readings the Workbench
/// formats (`of 3.1 MiB uncompressed · 3.21×`). With nothing stored there is
/// no ratio to state.
fn compressed_detail(uncompressed: u64, compressed: u64) -> Vec<DetailPart> {
    let mut parts = vec![
        DetailPart::text("of "),
        DetailPart::bytes(uncompressed),
        DetailPart::text(" uncompressed"),
    ];
    if let Some(ratio) = compression_ratio(uncompressed, compressed) {
        parts.extend([
            DetailPart::text(" · "),
            DetailPart::number(ratio),
            DetailPart::text("×"),
        ]);
    }
    parts
}

/// A retained fraction as a percentage, rounded to one place.
fn percent(fraction: f64) -> Value {
    if fraction.is_finite() {
        Value::number((fraction * 1_000.0).round() / 10.0)
    } else {
        Value::absent("not measured")
    }
}

fn key(label: &str, value: Value) -> KeyValueRow {
    KeyValueRow::new(label, value)
}

/// A `keyValues` block the Evidence Tool also states, under its card icon.
fn facts(title: &str, icon: &str, rows: Vec<KeyValueRow>) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        tool: None,
        layout: None,
        icon: Some(icon.into()),
    }
}

/// A `keyValues` block that stays on its page.
fn page_facts(title: &str, icon: &str, rows: Vec<KeyValueRow>) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        tool: Some(BlockTool::None),
        layout: None,
        icon: Some(icon.into()),
    }
}

/// A strip of metric tiles above the page's cards: each row's icon, its
/// value as the reading, its label and its detail.
fn metrics(title: &str, icon: &str, rows: Vec<KeyValueRow>) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        tool: None,
        layout: Some(KeyValuesLayout::Metrics),
        icon: Some(icon.into()),
    }
}

fn warnings(items: &[String]) -> Option<Block> {
    let items = items
        .iter()
        .filter(|warning| !warning.is_empty())
        .take(prisena_model::document::MAX_WARNINGS)
        .map(|warning| text_of(warning))
        .collect::<Vec<_>>();
    (!items.is_empty()).then_some(Block::Warnings {
        items,
        tool: None,
        icon: None,
    })
}

fn column(id: &str, label: &str, kind: ValueKind) -> TableColumn {
    TableColumn {
        id: id.into(),
        label: label.into(),
        kind,
    }
}

fn operation(function_id: &str, request: serde_json::Value) -> OperationRef {
    OperationRef::with_request(function_id, request)
}

/// The Page kind as the pages name it.
fn page_kind(kind: ParquetPageKind) -> &'static str {
    match kind {
        ParquetPageKind::Dictionary => "Dictionary Page",
        ParquetPageKind::DataPageV1 => "Data Page V1",
        ParquetPageKind::DataPageV2 => "Data Page V2",
        ParquetPageKind::Index => "Index Page",
        ParquetPageKind::Unknown => "Unknown Page",
    }
}

/// The Structure mark of a Page kind: one drawing per kind, the two Data
/// Page revisions told apart (ADR-0101, ADR-0103).
fn page_kind_mark(kind: ParquetPageKind) -> &'static str {
    match kind {
        ParquetPageKind::Dictionary => "structure.dictionary-page",
        ParquetPageKind::DataPageV1 => "structure.data-page-v1",
        ParquetPageKind::DataPageV2 => "structure.data-page-v2",
        ParquetPageKind::Index => "structure.page-index",
        ParquetPageKind::Unknown => "structure.unknown-page",
    }
}

/// A Page kind as its marked name.
fn page_kind_value(kind: ParquetPageKind) -> Value {
    Value::marked(page_kind(kind), page_kind_mark(kind))
}

/// The neutral cardinality companion of a field's repetition (ADR-0107):
/// its Workbench icon and the same mark by id. The leaf crate names the
/// Parquet `Repetition` exactly; any other token draws no companion.
fn repetition_icon(repetition: &str) -> Option<&'static str> {
    match repetition {
        "REQUIRED" => Some(icon::FIELD_REQUIRED),
        "OPTIONAL" => Some(icon::FIELD_OPTIONAL),
        "REPEATED" => Some(icon::FIELD_REPEATED),
        _ => None,
    }
}

fn repetition_value(repetition: &str) -> Value {
    let mark = match repetition {
        "REQUIRED" => Some("workbench.field-required"),
        "OPTIONAL" => Some("workbench.field-optional"),
        "REPEATED" => Some("workbench.field-repeated"),
        _ => None,
    };
    match mark {
        Some(mark) => Value::marked(text_of(repetition), mark),
        None => text(repetition),
    }
}

/// A type label beside its Data Type family's mark, which the leaf crate
/// classified from the typed Parquet or Arrow type (ADR-0107).
fn type_value(label: &str, family: prisena_model::DataTypeFamily) -> Value {
    Value::marked(text_of(label), family.mark_id())
}

/// A codec label beside its Compression Codec mark, classified by the
/// codec's name (`ZSTD` of `ZSTD(ZstdLevel(1))`); the label stays whole.
fn codec_value(label: &str) -> Value {
    Value::marked(text_of(label), compression_codec_mark(codec_token(label)))
}

/// An encoding token beside its Value Encoding mark.
fn encoding_value(token: &str) -> Value {
    Value::marked(text_of(token), value_encoding_mark(token))
}

/// Rows of one labelled list of tokens, one row each so every token keeps
/// its own mark: `Codec` for one, `Codec 1`, `Codec 2`, … for several.
fn token_rows(label: &str, tokens: &[String], value: fn(&str) -> Value) -> Vec<KeyValueRow> {
    match tokens {
        [one] => vec![key(label, value(one))],
        many => many
            .iter()
            .enumerate()
            .map(|(index, token)| key(&format!("{label} {}", index + 1), value(token)))
            .collect(),
    }
}

fn row_range_source(source: RowRangeSource) -> &'static str {
    match source {
        RowRangeSource::OffsetIndex => "Parquet Offset Index",
        RowRangeSource::PageHeader => "Data Page header",
        RowRangeSource::FlatValueCount => "Flat-column value count",
        RowRangeSource::Unknown => "Not established",
    }
}

/// A Column Chunk's `Loaded` / `NotLoaded` / `NotPresent` index state: an
/// availability, never a health reading, so a structure the writer did not
/// write reads as an absent value.
fn availability(state: &str) -> Value {
    match state {
        "Loaded" => Value::text("Loaded"),
        "NotLoaded" => Value::text("Not loaded"),
        _ => Value::absent("not present in the file"),
    }
}

fn presence(present: bool) -> Value {
    Value::text(if present { "Present" } else { "Not present" })
}

// ---------------------------------------------------------------------------
// Addresses
// ---------------------------------------------------------------------------

/// A stable, route-safe key for a schema field path (64-bit FNV-1a).
pub(crate) fn schema_field_page_id(path: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("schema-field:{hash:016x}")
}

pub(crate) fn row_group_page_id(row_group: usize) -> String {
    format!("row-group:{row_group}")
}

pub(crate) fn column_chunk_page_id(row_group: usize, column: usize) -> String {
    format!("column-chunk:{row_group}:{column}")
}

pub(crate) fn physical_page_id(row_group: usize, column: usize, page: usize) -> String {
    format!("page:{row_group}:{column}:{page}")
}

pub(crate) fn page_detail_id(row_group: usize, column: usize, page: usize) -> String {
    format!("page-detail:{row_group}:{column}:{page}")
}

fn row_group_title(row_group: usize) -> String {
    format!("Row Group #{row_group}")
}

fn page_title(page: usize) -> String {
    format!("Page #{page}")
}

fn window(offset: usize, limit: usize) -> serde_json::Value {
    json!({ "offset": offset, "limit": limit })
}

fn row_group_crumbs(row_group: usize) -> Vec<String> {
    vec!["Row Groups".into(), row_group_title(row_group)]
}

fn column_chunk_crumbs(row_group: usize, path: &str) -> Vec<String> {
    let mut crumbs = row_group_crumbs(row_group);
    crumbs.push(label_of(path));
    crumbs
}

pub(crate) fn row_group_descriptor(row_group: usize) -> PageDescriptor {
    PageDescriptor {
        id: row_group_page_id(row_group),
        title: row_group_title(row_group),
        icon: Some(icon::ROW_GROUP.into()),
        breadcrumbs: row_group_crumbs(row_group),
        load: operation(
            "parquet.column-chunks",
            json!({ "rowGroup": row_group, "offset": 0, "limit": WINDOW_ROWS }),
        ),
    }
}

pub(crate) fn column_chunk_descriptor(
    row_group: usize,
    column: usize,
    path: &str,
) -> PageDescriptor {
    PageDescriptor {
        id: column_chunk_page_id(row_group, column),
        title: label_of(path),
        icon: Some(icon::COLUMN_CHUNK.into()),
        breadcrumbs: column_chunk_crumbs(row_group, path),
        load: operation(
            "parquet.pages",
            json!({ "rowGroup": row_group, "column": column, "offset": 0, "limit": WINDOW_ROWS }),
        ),
    }
}

pub(crate) fn physical_page_descriptor(
    row_group: usize,
    column: usize,
    path: &str,
    page: usize,
) -> PageDescriptor {
    let mut breadcrumbs = column_chunk_crumbs(row_group, path);
    breadcrumbs.push(page_title(page));
    PageDescriptor {
        id: physical_page_id(row_group, column, page),
        title: page_title(page),
        icon: Some(icon::PAGE.into()),
        breadcrumbs,
        load: operation(
            "parquet.pages",
            json!({ "rowGroup": row_group, "column": column, "page": page }),
        ),
    }
}

pub(crate) fn page_detail_descriptor(
    row_group: usize,
    column: usize,
    path: &str,
    page: usize,
) -> PageDescriptor {
    let mut breadcrumbs = column_chunk_crumbs(row_group, path);
    breadcrumbs.push(page_title(page));
    breadcrumbs.push("Detail".into());
    PageDescriptor {
        id: page_detail_id(row_group, column, page),
        title: format!("{} detail", page_title(page)),
        icon: Some(icon::PAGE_DATA.into()),
        breadcrumbs,
        load: operation(
            "parquet.page-introspect",
            json!({ "rowGroup": row_group, "column": column, "page": page }),
        ),
    }
}

/// The trail of a schema field: `Schema` and the path's segments, the middle
/// elided into one crumb when the path is deeper than the bound allows.
fn schema_field_crumbs(segments: &[&str]) -> Vec<String> {
    let mut crumbs = vec!["Schema".to_owned()];
    let room = MAX_BREADCRUMBS - 1;
    if segments.len() <= room {
        crumbs.extend(segments.iter().map(|segment| label_of(segment)));
    } else {
        let tail = room - 2;
        crumbs.push(label_of(segments[0]));
        crumbs.push("…".into());
        crumbs.extend(
            segments[segments.len() - tail..]
                .iter()
                .map(|segment| label_of(segment)),
        );
    }
    crumbs
}

/// The descriptor of one schema field's page, or `None` when its path does
/// not fit an operation request; such a field is still listed, and its
/// parent's page names it.
pub(crate) fn schema_field_descriptor(path: &[&str]) -> Option<PageDescriptor> {
    let joined = path.join(".");
    let load = operation("parquet.schema", json!({ "fieldPath": joined }));
    if serde_json::to_vec(&load.request).map_or(true, |bytes| bytes.len() > MAX_REQUEST_BYTES) {
        return None;
    }
    Some(PageDescriptor {
        id: schema_field_page_id(&joined),
        title: label_of(path.last().copied().unwrap_or("field")),
        icon: Some(icon::SCHEMA.into()),
        breadcrumbs: schema_field_crumbs(path),
        load,
    })
}

/// A link to a page the document does not list, drawn with the icon of the
/// page it opens.
fn deferred(label: &str, page: PageDescriptor) -> Value {
    match page.icon.clone() {
        Some(icon) => Value::icon_link(label_of(label), LinkTarget::deferred(page), icon),
        None => Value::link(label_of(label), LinkTarget::deferred(page)),
    }
}

/// The page itself as a page the Workbench opened through `descriptor`: the
/// same id, title, icon and crumbs.
fn described_page(descriptor: PageDescriptor, blocks: Vec<Block>) -> Page {
    Page {
        id: descriptor.id,
        title: descriptor.title,
        icon: descriptor.icon,
        breadcrumbs: descriptor.breadcrumbs,
        blocks,
        load: None,
    }
}

/// The link to a live read of rows, into the File Tab's Preview Tool.
fn rows_link(scope: serde_json::Value) -> Value {
    Value::icon_link(
        "Preview rows",
        LinkTarget::rows(preview_operation(scope)),
        icon::PREVIEW,
    )
}

fn preview_operation(scope: serde_json::Value) -> OperationRef {
    operation("parquet.preview", json!({ "scope": scope }))
}

/// The page's rows, read on an explicit action into the Preview Tool.
fn preview_rows(title: &str, scope: serde_json::Value, hint: Option<Vec<TableColumn>>) -> Block {
    Block::Rows {
        title: Some(title.into()),
        operation: preview_operation(scope),
        columns_hint: hint,
        tool: None,
        icon: Some(icon::PREVIEW.into()),
    }
}

fn quick_look(subject: QuickLookSubject) -> Block {
    Block::Custom {
        kind: QUICK_LOOK_KIND.into(),
        payload: serde_json::to_value(QuickLookSeedV1::new(subject))
            .expect("a Quick Look seed serializes"),
        tool: None,
        icon: None,
    }
}

// ---------------------------------------------------------------------------
// Open: the document and its landing page
// ---------------------------------------------------------------------------

/// What an Open retained besides the overview, stated on the landing page.
pub(crate) struct OpenAccount<'a> {
    pub policy_revision: &'a str,
    pub session_retained_mib: u64,
    pub process_retained_mib: u64,
    pub process_sessions: u64,
    pub open_deadline_seconds: u64,
    pub evidence_window_rows: u64,
    pub retained_bytes: u64,
    pub counts: ParquetStructureCounts,
}

pub(crate) fn document_overview(overview: &ParquetOverview) -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: overview.session_id.clone(),
        source_name: text_of(&overview.source_name),
        source_path: text_of(&overview.source_path),
        source_revision: text_of(&overview.source_revision),
        file_size: overview.file_size,
        modified_at: text_of(&overview.modified_at),
        warnings: overview
            .warnings
            .iter()
            .take(prisena_model::document::MAX_WARNINGS)
            .map(|warning| text_of(warning))
            .collect(),
    }
}

/// The columns a file-scope window carries: the file's top-level fields.
fn file_columns_hint(schema: &SchemaRef) -> Vec<TableColumn> {
    schema
        .fields()
        .iter()
        .take(prisena_model::document::MAX_COLUMNS_HINT)
        .enumerate()
        .map(|(index, field)| {
            let kind = match prisena_model::DataTypeFamily::of_arrow(field.data_type()) {
                prisena_model::DataTypeFamily::Number => ValueKind::Number,
                prisena_model::DataTypeFamily::Boolean => ValueKind::Boolean,
                _ => ValueKind::Text,
            };
            // Column ids are unique within a hint; a repeated name keeps its
            // label and takes its position as the id.
            let name = label_of(field.name());
            let id = if schema.fields()[..index]
                .iter()
                .any(|earlier| label_of(earlier.name()) == name)
            {
                format!("{name}#{index}")
            } else {
                name.clone()
            };
            column(&bounded(&id, MAX_LABEL_BYTES), &name, kind)
        })
        .collect()
}

fn leaf_count(fields: &[SchemaField]) -> usize {
    fields
        .iter()
        .map(|field| {
            if field.children.is_empty() {
                1
            } else {
                leaf_count(&field.children)
            }
        })
        .sum()
}

fn node_count(fields: &[SchemaField]) -> usize {
    fields
        .iter()
        .map(|field| 1 + node_count(&field.children))
        .sum()
}

fn group_count(fields: &[SchemaField]) -> usize {
    fields
        .iter()
        .map(|field| usize::from(!field.children.is_empty()) + group_count(&field.children))
        .sum()
}

fn max_depth(fields: &[SchemaField]) -> usize {
    fields
        .iter()
        .map(|field| 1 + max_depth(&field.children))
        .max()
        .unwrap_or(0)
}

/// The Open result's document: the landing page, the Schema and Row Groups
/// listings (deferred), and the Outline that lists Row Groups lazily.
pub(crate) fn open_document(
    overview: &ParquetOverview,
    arrow_schema: &SchemaRef,
    account: &OpenAccount<'_>,
) -> InspectionDocumentV1 {
    let outline = vec![OutlineNode {
        id: "file".into(),
        label: "File".into(),
        icon: Some(icon::PARQUET.into()),
        page_id: Some(OVERVIEW.into()),
        children: vec![
            OutlineNode {
                id: SCHEMA.into(),
                label: "Schema".into(),
                icon: Some(icon::SCHEMA.into()),
                page_id: Some(SCHEMA.into()),
                count: Some(overview.schema.len() as u64),
                more: (!overview.schema.is_empty()).then(|| {
                    operation(
                        "parquet.schema",
                        json!({ "outline": { "offset": 0, "limit": WINDOW_ROWS } }),
                    )
                }),
                ..OutlineNode::default()
            },
            OutlineNode {
                id: ROW_GROUPS.into(),
                label: "Row Groups".into(),
                icon: Some(icon::ROW_GROUP.into()),
                page_id: Some(ROW_GROUPS.into()),
                count: Some(overview.row_group_count as u64),
                more: (overview.row_group_count > 0).then(|| {
                    operation(
                        "parquet.row-groups",
                        json!({ "offset": 0, "limit": WINDOW_ROWS, "outline": true }),
                    )
                }),
                ..OutlineNode::default()
            },
        ],
        ..OutlineNode::default()
    }];
    InspectionDocumentV1::new(
        label_of(&overview.source_name),
        outline,
        vec![
            overview_page(overview, arrow_schema, account),
            Page {
                id: SCHEMA.into(),
                title: "Schema".into(),
                icon: Some(icon::SCHEMA.into()),
                breadcrumbs: vec!["Schema".into()],
                blocks: Vec::new(),
                load: Some(operation("parquet.schema", json!({}))),
            },
            Page {
                id: ROW_GROUPS.into(),
                title: "Row Groups".into(),
                icon: Some(icon::ROW_GROUP.into()),
                breadcrumbs: vec!["Row Groups".into()],
                blocks: Vec::new(),
                load: Some(operation("parquet.row-groups", window(0, WINDOW_ROWS))),
            },
        ],
    )
}

/// The file's four headline readings, the metric strip the Overview and the
/// Row Groups listing open with: rows, Row Groups, leaf columns and stored
/// bytes (of how many uncompressed, at what ratio), each with the icon and
/// tone of what it counts (as before the Inspection Document). A page does
/// not link to itself, so the Row Groups listing passes
/// `link_row_groups: false`.
fn file_metrics(overview: &ParquetOverview, link_row_groups: bool) -> Block {
    let row_groups = if link_row_groups {
        Value::link(
            overview.row_group_count.to_string(),
            LinkTarget::page(ROW_GROUPS),
        )
    } else {
        count(overview.row_group_count)
    };
    metrics(
        "File",
        icon::PARQUET,
        vec![
            key("Rows", count(overview.row_count))
                .with_icon(icon::RESULTS)
                .with_detail("declared logical rows"),
            key("Row Groups", row_groups)
                .with_icon(icon::ROW_GROUP)
                .with_detail("footer metadata"),
            key(
                "Leaf columns",
                Value::link(
                    overview.leaf_column_count.to_string(),
                    LinkTarget::page(SCHEMA),
                ),
            )
            .with_icon(icon::SCHEMA)
            .with_detail("physical leaves"),
            key("Compressed", Value::bytes(overview.compressed_bytes))
                .with_icon(icon::PARQUET)
                .with_detail_parts(compressed_detail(
                    overview.uncompressed_bytes,
                    overview.compressed_bytes,
                )),
        ],
    )
}

fn overview_page(
    overview: &ParquetOverview,
    arrow_schema: &SchemaRef,
    account: &OpenAccount<'_>,
) -> Page {
    let codecs = if overview.codec_summary.is_empty() {
        vec![key("Codec", Value::absent("reported by each Column Chunk"))]
    } else {
        token_rows("Codec", &overview.codec_summary, codec_value)
    };
    let mut encoding_rows = codecs;
    encoding_rows.extend([
        key("Column index", presence(overview.has_column_index)),
        key("Offset index", presence(overview.has_offset_index)),
        key("Bloom filter", presence(overview.has_bloom_filter)),
    ]);
    let mut blocks = vec![
        file_metrics(overview, true),
        quick_look(QuickLookSubject::target()),
        facts(
            "Source",
            icon::DATA_FILE,
            vec![
                key("Name", text(&overview.source_name)),
                key("Path", Value::path(text_of(&overview.source_path))),
                key("File size", Value::bytes(overview.file_size)),
                key(
                    "Revision",
                    Value::revision(text_of(&overview.source_revision)),
                ),
                key(
                    "Modified",
                    Value::timestamp(label_of(&overview.modified_at)),
                ),
                key("Revision binding", Value::text("Verified")),
            ],
        ),
        facts(
            "Format",
            icon::PARQUET,
            vec![
                key("Parquet version", text(&overview.parquet_version)),
                key("Created by", text(&overview.created_by)),
                key("Footer", Value::bytes(overview.footer_bytes)),
            ],
        ),
        facts(
            "Storage",
            icon::DATA_FILE,
            vec![
                key("Compressed", Value::bytes(overview.compressed_bytes)),
                key("Uncompressed", Value::bytes(overview.uncompressed_bytes)),
                key(
                    "Compression ratio (×)",
                    ratio(overview.uncompressed_bytes, overview.compressed_bytes),
                ),
            ],
        ),
        facts("Encoding and indexes", icon::COLUMN_CHUNK, encoding_rows),
        facts(
            "Open account",
            icon::EVIDENCE,
            vec![
                key("Row Groups retained", count(account.counts.row_groups)),
                key(
                    "Column Chunks retained",
                    count(account.counts.column_chunks),
                ),
                key("Physical Pages retained", count(account.counts.pages)),
                key("Structure coverage", Value::text("complete")),
                key("Retained account", Value::bytes(account.retained_bytes)),
                key(
                    "Measurement",
                    Value::text(
                        "Parquet arena and overview; excludes allocator, transport, Runs, Preview and Detail",
                    ),
                ),
                key("Policy revision", text(account.policy_revision)),
                key(
                    "Session retention (MiB)",
                    count(account.session_retained_mib),
                ),
                key(
                    "Process retention (MiB)",
                    count(account.process_retained_mib),
                ),
                key("Process Sessions", count(account.process_sessions)),
                key("Open deadline (s)", count(account.open_deadline_seconds)),
                key("Evidence window rows", count(account.evidence_window_rows)),
            ],
        ),
    ];
    blocks.extend(warnings(&overview.warnings));
    blocks.push(preview_rows(
        "Logical rows of the file",
        json!({ "kind": "file" }),
        Some(file_columns_hint(arrow_schema)),
    ));
    Page {
        id: OVERVIEW.into(),
        title: "Overview".into(),
        icon: Some(icon::PARQUET.into()),
        breadcrumbs: Vec::new(),
        blocks,
        load: None,
    }
}

// ---------------------------------------------------------------------------
// Schema
// ---------------------------------------------------------------------------

fn field_types(field: &SchemaField) -> String {
    let mut label = format!(
        "{} · {} · {}",
        field.logical_type, field.physical_type, field.repetition
    );
    if let Some(id) = field.field_id {
        label.push_str(&format!(" · id {id}"));
    }
    label
}

/// One schema node as a tree node, within the tree's node budget: drawn with
/// its repetition's cardinality companion, its types after its logical Data
/// Type family's mark, linking to its page.
fn schema_tree_node(field: &SchemaField, path: &mut Vec<String>, budget: &mut usize) -> TreeNode {
    *budget = budget.saturating_sub(1);
    path.push(field.name.clone());
    let segments = path.iter().map(String::as_str).collect::<Vec<_>>();
    let types = field_types(field);
    let mark = field.logical_type_family.mark_id();
    let value = match schema_field_descriptor(&segments) {
        Some(descriptor) => {
            Value::marked_link(label_of(&types), LinkTarget::deferred(descriptor), mark)
        }
        None => Value::marked(text_of(&types), mark),
    };
    let mut children = Vec::new();
    for child in &field.children {
        if *budget == 0 {
            break;
        }
        children.push(schema_tree_node(child, path, budget));
    }
    path.pop();
    TreeNode {
        label: label_of(&field.name),
        icon: repetition_icon(&field.repetition).map(Into::into),
        value: Some(value),
        children,
    }
}

/// The Schema page `parquet.schema {}` projects: summary facts and the schema
/// tree, each node linking to its field page.
pub(crate) fn schema_page(overview: &ParquetOverview) -> Page {
    let schema = &overview.schema;
    let nodes = node_count(schema);
    let mut budget = MAX_TREE_NODES - 1;
    let mut path = Vec::new();
    let mut children = Vec::new();
    for field in schema {
        if budget == 0 {
            break;
        }
        children.push(schema_tree_node(field, &mut path, &mut budget));
    }
    let listed = MAX_TREE_NODES - 1 - budget;
    let mut blocks = vec![
        metrics(
            "Declared schema",
            icon::SCHEMA,
            vec![
                key("Top-level fields", count(schema.len()))
                    .with_icon(icon::SCHEMA)
                    .with_detail(format!("of {nodes} declared nodes")),
                key("Leaf fields", count(leaf_count(schema)))
                    .with_icon(icon::COLUMN_CHUNK)
                    .with_detail("physical leaves"),
                key("Nested groups", count(group_count(schema)))
                    .with_icon(icon::TAB_GROUP)
                    .with_detail("group fields"),
                key("Maximum depth", count(max_depth(schema)))
                    .with_icon(icon::OUTLINE)
                    .with_detail("levels of nesting"),
            ],
        ),
        Block::Tree {
            title: Some("Parquet schema".into()),
            root: TreeNode {
                label: label_of(&overview.source_name),
                icon: Some(icon::SCHEMA.into()),
                value: Some(Value::text("message")),
                children,
            },
            tool: None,
            icon: Some(icon::SCHEMA.into()),
        },
    ];
    if listed < nodes {
        blocks.push(Block::Warnings {
            items: vec![format!(
                "The tree lists the first {listed} of {nodes} schema nodes; the Outline lists every field."
            )],
            tool: None,
            icon: None,
        });
    }
    Page {
        id: SCHEMA.into(),
        title: "Schema".into(),
        icon: Some(icon::SCHEMA.into()),
        breadcrumbs: vec!["Schema".into()],
        blocks,
        load: None,
    }
}

/// The field a dotted path names, with the segments that reached it.
fn find_field<'a>(
    schema: &'a [SchemaField],
    path: &str,
) -> Option<(Vec<&'a str>, &'a SchemaField)> {
    fn walk<'a>(
        fields: &'a [SchemaField],
        rest: &str,
        trail: &mut Vec<&'a str>,
    ) -> Option<&'a SchemaField> {
        for field in fields {
            if rest == field.name {
                trail.push(&field.name);
                return Some(field);
            }
            if let Some(tail) = rest
                .strip_prefix(field.name.as_str())
                .and_then(|tail| tail.strip_prefix('.'))
            {
                trail.push(&field.name);
                if let Some(found) = walk(&field.children, tail, trail) {
                    return Some(found);
                }
                trail.pop();
            }
        }
        None
    }
    let mut trail = Vec::new();
    walk(schema, path, &mut trail).map(|field| (trail, field))
}

/// The Schema field page `parquet.schema {fieldPath}` projects.
pub(crate) fn schema_field_page(overview: &ParquetOverview, field_path: &str) -> Option<Page> {
    let (segments, field) = find_field(&overview.schema, field_path)?;
    let descriptor = schema_field_descriptor(&segments)?;
    let joined = segments.join(".");
    let mut blocks = vec![facts(
        "Schema field",
        icon::SCHEMA,
        vec![
            key("Field path", Value::path(text_of(&joined))),
            key(
                "Arrow / logical type",
                type_value(&field.logical_type, field.logical_type_family),
            ),
            key(
                "Parquet physical",
                type_value(&field.physical_type, field.physical_type_family),
            ),
            key("Repetition", repetition_value(&field.repetition)),
            key(
                "Field ID",
                field.field_id.map_or_else(
                    || Value::absent("not reported"),
                    |id| Value::text(id.to_string()),
                ),
            ),
        ],
    )];
    if !field.children.is_empty() {
        let rows = field
            .children
            .iter()
            .take(prisena_model::document::MAX_TABLE_ROWS)
            .map(|child| {
                let mut child_path = segments.clone();
                child_path.push(&child.name);
                let name = match schema_field_descriptor(&child_path) {
                    Some(descriptor) => Value::icon_link(
                        label_of(&child.name),
                        LinkTarget::deferred(descriptor),
                        repetition_icon(&child.repetition).unwrap_or(icon::SCHEMA),
                    ),
                    None => text(&child.name),
                };
                vec![
                    name,
                    type_value(&child.logical_type, child.logical_type_family),
                    repetition_value(&child.repetition),
                ]
            })
            .collect::<Vec<_>>();
        blocks.push(Block::Table {
            title: Some("Child fields".into()),
            columns: vec![
                column("name", "Field", ValueKind::Link),
                column("logical", "Arrow / logical type", ValueKind::Text),
                column("repetition", "Repetition", ValueKind::Text),
            ],
            offset: None,
            total: (field.children.len() > rows.len()).then_some(field.children.len() as u64),
            rows,
            more: None,
            previous: None,
            tool: None,
            icon: Some(icon::SCHEMA.into()),
        });
    }
    if joined.chars().count() <= 4_096 {
        blocks.push(preview_rows(
            "Logical rows of this field",
            json!({ "kind": "schemaField", "fieldPath": joined }),
            None,
        ));
    }
    Some(described_page(descriptor, blocks))
}

/// Lazily listed schema fields: one window of a group's children (the
/// top-level fields without a parent), each group listing its own lazily.
pub(crate) fn schema_outline(
    overview: &ParquetOverview,
    parent: Option<&str>,
    offset: usize,
    limit: usize,
) -> Option<(Vec<OutlineNode>, Option<OperationRef>)> {
    let (segments, fields) = match parent {
        None => (Vec::new(), overview.schema.as_slice()),
        Some(path) => {
            let (segments, field) = find_field(&overview.schema, path)?;
            (segments, field.children.as_slice())
        }
    };
    let start = offset.min(fields.len());
    let end = start.saturating_add(limit).min(fields.len());
    let nodes = fields[start..end]
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let mut path = segments.clone();
            path.push(&field.name);
            let joined = path.join(".");
            let descriptor = schema_field_descriptor(&path);
            let listing =
                json!({ "outline": { "parent": joined, "offset": 0, "limit": WINDOW_ROWS } });
            let more = (!field.children.is_empty()
                && serde_json::to_vec(&listing)
                    .is_ok_and(|bytes| bytes.len() <= MAX_REQUEST_BYTES))
            .then(|| operation("parquet.schema", listing));
            OutlineNode {
                id: descriptor.as_ref().map_or_else(
                    || {
                        format!(
                            "schema-node:{}:{}",
                            schema_field_page_id(&segments.join(".")),
                            start + index
                        )
                    },
                    |descriptor| descriptor.id.clone(),
                ),
                label: label_of(&field.name),
                icon: Some(icon::SCHEMA.into()),
                deferred_page: descriptor,
                count: (!field.children.is_empty()).then_some(field.children.len() as u64),
                more,
                ..OutlineNode::default()
            }
        })
        .collect();
    let next = (end < fields.len()).then(|| {
        let mut listing = json!({ "offset": end, "limit": limit });
        if let Some(parent) = parent {
            listing["parent"] = json!(parent);
        }
        operation("parquet.schema", json!({ "outline": listing }))
    });
    Some((nodes, next))
}

// ---------------------------------------------------------------------------
// Row Groups
// ---------------------------------------------------------------------------

fn paging(
    function_id: &str,
    base: serde_json::Value,
    offset: usize,
    shown: usize,
    limit: usize,
    total: usize,
) -> (Option<OperationRef>, Option<OperationRef>) {
    let with = |start: usize| {
        let mut request = base.clone();
        request["offset"] = json!(start);
        request["limit"] = json!(limit);
        operation(function_id, request)
    };
    let more = (offset + shown < total).then(|| with(offset + shown));
    let previous = (offset > 0).then(|| with(offset.saturating_sub(limit)));
    (more, previous)
}

fn coverage_text(fraction: f64) -> Value {
    if fraction > 0.0 {
        percent(fraction)
    } else {
        Value::absent("not present")
    }
}

/// The Row Groups page `parquet.row-groups {offset, limit}` projects: the
/// file's totals and one window of its Row Groups.
pub(crate) fn row_groups_page(overview: &ParquetOverview, page: &RowGroupPage) -> Page {
    let rows = page
        .items
        .iter()
        .map(|group| {
            vec![
                deferred(
                    &row_group_title(group.ordinal),
                    row_group_descriptor(group.ordinal),
                ),
                count(group.rows),
                Value::bytes(group.compressed_bytes),
                Value::bytes(group.uncompressed_bytes),
                ratio(group.uncompressed_bytes, group.compressed_bytes),
                Value::bytes(group.offset),
                percent(group.index_coverage),
                coverage_text(group.bloom_coverage),
                group
                    .sort_key
                    .as_deref()
                    .map_or_else(|| Value::absent("not reported"), text),
            ]
        })
        .collect::<Vec<_>>();
    let (more, previous) = paging(
        "parquet.row-groups",
        json!({}),
        page.offset,
        rows.len(),
        page.limit.max(1),
        page.total,
    );
    Page {
        id: ROW_GROUPS.into(),
        title: "Row Groups".into(),
        icon: Some(icon::ROW_GROUP.into()),
        breadcrumbs: vec!["Row Groups".into()],
        blocks: vec![
            // The file's totals are this listing's denominators.
            file_metrics(overview, false),
            Block::Table {
                title: Some("Row Groups".into()),
                columns: vec![
                    column("ordinal", "Row Group", ValueKind::Link),
                    column("rows", "Rows", ValueKind::Number),
                    column("compressed", "Compressed", ValueKind::Bytes),
                    column("uncompressed", "Uncompressed", ValueKind::Bytes),
                    column("ratio", "Ratio (×)", ValueKind::Number),
                    column("offset", "File offset", ValueKind::Bytes),
                    column("index", "Page indexes (%)", ValueKind::Number),
                    column("bloom", "Bloom filters (%)", ValueKind::Number),
                    column("sorting", "Sorting", ValueKind::Text),
                ],
                offset: Some(page.offset as u64),
                total: Some(page.total as u64),
                rows,
                more,
                previous,
                tool: None,
                icon: Some(icon::ROW_GROUP.into()),
            },
        ],
        load: None,
    }
}

/// Lazily listed Row Groups: one window, each listing its Column Chunks.
pub(crate) fn row_group_outline(page: &RowGroupPage) -> (Vec<OutlineNode>, Option<OperationRef>) {
    let nodes = page
        .items
        .iter()
        .map(|group| OutlineNode {
            id: row_group_page_id(group.ordinal),
            label: row_group_title(group.ordinal),
            icon: Some(icon::ROW_GROUP.into()),
            deferred_page: Some(row_group_descriptor(group.ordinal)),
            count: Some(group.columns as u64),
            more: (group.columns > 0).then(|| {
                operation(
                    "parquet.column-chunks",
                    json!({ "rowGroup": group.ordinal, "offset": 0, "limit": WINDOW_ROWS, "outline": true }),
                )
            }),
            ..OutlineNode::default()
        })
        .collect::<Vec<_>>();
    let end = page.offset + nodes.len();
    let more = (end < page.total).then(|| {
        operation(
            "parquet.row-groups",
            json!({ "offset": end, "limit": page.limit.max(1), "outline": true }),
        )
    });
    (nodes, more)
}

// ---------------------------------------------------------------------------
// Row Group
// ---------------------------------------------------------------------------

fn row_group_facts(group: &RowGroup) -> Vec<Block> {
    vec![
        facts(
            "Structure",
            icon::ROW_GROUP,
            vec![
                key("Rows", count(group.rows)),
                key("Columns", count(group.columns)),
                key(
                    "Sorting",
                    group
                        .sort_key
                        .as_deref()
                        .map_or_else(|| Value::absent("not reported"), text),
                ),
            ],
        ),
        facts(
            "Physical layout",
            icon::DATA_FILE,
            vec![
                key("Compressed", Value::bytes(group.compressed_bytes)),
                key("Uncompressed", Value::bytes(group.uncompressed_bytes)),
                key(
                    "Compression ratio (×)",
                    ratio(group.uncompressed_bytes, group.compressed_bytes),
                ),
                key("Total byte size", Value::bytes(group.total_byte_size)),
                key("File offset", Value::bytes(group.offset)),
            ],
        ),
        facts(
            "Auxiliary structures",
            icon::SCHEMA,
            vec![
                key("Page index coverage (%)", percent(group.index_coverage)),
                key("Bloom filter coverage (%)", percent(group.bloom_coverage)),
            ],
        ),
    ]
}

fn statistic(value: &str) -> Value {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == "—" {
        Value::absent("not reported")
    } else {
        text(value)
    }
}

/// The Row Group page `parquet.column-chunks {rowGroup, offset, limit}`
/// projects: the Row Group's facts, a window of its Column Chunks and its
/// rows.
pub(crate) fn row_group_page(group: &RowGroup, chunks: &ColumnChunkPage) -> Page {
    let ordinal = group.ordinal;
    let rows = chunks
        .items
        .iter()
        .map(|chunk| {
            vec![
                count(chunk.ordinal),
                deferred(
                    &chunk.path,
                    column_chunk_descriptor(ordinal, chunk.ordinal, &chunk.path),
                ),
                type_value(&chunk.physical_type, chunk.physical_type_family),
                type_value(&chunk.logical_type, chunk.logical_type_family),
                count(chunk.values),
                codec_value(&chunk.codec),
                Value::bytes(chunk.compressed_bytes),
                Value::bytes(chunk.uncompressed_bytes),
                ratio(chunk.uncompressed_bytes, chunk.compressed_bytes),
                statistic(&chunk.min),
                statistic(&chunk.max),
                availability(chunk.column_index),
                count(chunk.data_offset),
            ]
        })
        .collect::<Vec<_>>();
    let (more, previous) = paging(
        "parquet.column-chunks",
        json!({ "rowGroup": ordinal }),
        chunks.offset,
        rows.len(),
        chunks.limit.max(1),
        chunks.total,
    );
    let mut blocks = vec![quick_look(QuickLookSubject::ParquetRowGroup {
        row_group: ordinal,
    })];
    blocks.extend(row_group_facts(group));
    blocks.push(Block::Table {
        title: Some("Column Chunks".into()),
        columns: vec![
            column("ordinal", "Column", ValueKind::Number),
            column("path", "Column path", ValueKind::Link),
            column("physical", "Physical type", ValueKind::Text),
            column("logical", "Logical type", ValueKind::Text),
            column("values", "Values", ValueKind::Number),
            column("codec", "Codec", ValueKind::Text),
            column("compressed", "Compressed", ValueKind::Bytes),
            column("uncompressed", "Uncompressed", ValueKind::Bytes),
            column("ratio", "Ratio (×)", ValueKind::Number),
            column("min", "Minimum", ValueKind::Text),
            column("max", "Maximum", ValueKind::Text),
            column("index", "Column index", ValueKind::Text),
            column("dataOffset", "Data offset", ValueKind::Number),
        ],
        offset: Some(chunks.offset as u64),
        total: Some(chunks.total as u64),
        rows,
        more,
        previous,
        tool: None,
        icon: Some(icon::COLUMN_CHUNK.into()),
    });
    blocks.push(preview_rows(
        "Logical rows of this Row Group",
        json!({ "kind": "rowGroup", "rowGroup": ordinal }),
        None,
    ));
    described_page(row_group_descriptor(ordinal), blocks)
}

/// Lazily listed Column Chunks of one Row Group, each listing its Pages.
pub(crate) fn column_chunk_outline(
    chunks: &ColumnChunkPage,
) -> (Vec<OutlineNode>, Option<OperationRef>) {
    let row_group = chunks.row_group;
    let nodes = chunks
        .items
        .iter()
        .map(|chunk| OutlineNode {
            id: column_chunk_page_id(row_group, chunk.ordinal),
            label: label_of(&format!("#{} {}", chunk.ordinal, chunk.path)),
            icon: Some(icon::COLUMN_CHUNK.into()),
            deferred_page: Some(column_chunk_descriptor(row_group, chunk.ordinal, &chunk.path)),
            more: Some(operation(
                "parquet.pages",
                json!({ "rowGroup": row_group, "column": chunk.ordinal, "offset": 0, "limit": WINDOW_ROWS, "outline": true }),
            )),
            ..OutlineNode::default()
        })
        .collect::<Vec<_>>();
    let end = chunks.offset + nodes.len();
    let more = (end < chunks.total).then(|| {
        operation(
            "parquet.column-chunks",
            json!({ "rowGroup": row_group, "offset": end, "limit": chunks.limit.max(1), "outline": true }),
        )
    });
    (nodes, more)
}

// ---------------------------------------------------------------------------
// Column Chunk
// ---------------------------------------------------------------------------

fn column_chunk_facts(chunk: &ColumnChunk) -> Vec<Block> {
    let mut identity = vec![
        key(
            "Physical type",
            type_value(&chunk.physical_type, chunk.physical_type_family),
        ),
        key(
            "Logical type",
            type_value(&chunk.logical_type, chunk.logical_type_family),
        ),
        key("Codec", codec_value(&chunk.codec)),
    ];
    if chunk.encodings.is_empty() {
        identity.push(key("Encodings", Value::absent("not reported")));
    } else {
        // One row per encoding, so each keeps its own mark.
        identity.extend(token_rows("Encoding", &chunk.encodings, encoding_value));
    }
    vec![
        facts("Identity and encoding", icon::COLUMN_CHUNK, identity),
        facts(
            "Statistics and indexes",
            icon::RESULTS,
            vec![
                key("Values", count(chunk.values)),
                key("Nulls", optional_count(chunk.null_count, "not reported")),
                key("Minimum", statistic(&chunk.min)),
                key("Maximum", statistic(&chunk.max)),
                key("Column index", availability(chunk.column_index)),
                key("Offset index", availability(chunk.offset_index)),
                key("Bloom filter", availability(chunk.bloom_filter)),
            ],
        ),
        facts(
            "Physical layout",
            icon::DATA_FILE,
            vec![
                key("Compressed", Value::bytes(chunk.compressed_bytes)),
                key("Uncompressed", Value::bytes(chunk.uncompressed_bytes)),
                key(
                    "Compression ratio (×)",
                    ratio(chunk.uncompressed_bytes, chunk.compressed_bytes),
                ),
                key("Data offset", count(chunk.data_offset)),
            ],
        ),
    ]
}

fn location(row_group: usize, column: Option<(usize, &str)>) -> Block {
    let mut rows = vec![key(
        "Row Group",
        deferred(&row_group_title(row_group), row_group_descriptor(row_group)),
    )];
    if let Some((column, path)) = column {
        rows.push(key(
            "Column Chunk",
            deferred(path, column_chunk_descriptor(row_group, column, path)),
        ));
    }
    page_facts("Location", icon::NAVIGATE, rows)
}

fn logical_range(page: &ParquetPage) -> Value {
    match (page.first_row_index, page.row_count) {
        (_, Some(0)) => Value::text("0 rows"),
        (Some(first), Some(rows)) => Value::text(format!("{first}–{}", first + rows - 1)),
        _ => Value::absent("not applicable"),
    }
}

/// The Column Chunk page `parquet.pages {rowGroup, column, offset, limit}`
/// projects: the chunk's facts, a window of its physical Pages and its rows.
pub(crate) fn column_chunk_page(chunk: &ColumnChunk, pages: &ParquetPagePage) -> Page {
    let (row_group, column_ordinal) = (chunk.row_group, chunk.ordinal);
    let path = chunk.path.as_str();
    let rows = pages
        .items
        .iter()
        .map(|page| {
            vec![
                deferred(
                    &page_title(page.ordinal),
                    physical_page_descriptor(row_group, column_ordinal, path, page.ordinal),
                ),
                page_kind_value(page.kind),
                optional_count(page.data_page_ordinal, "not a Data Page"),
                page.encoding
                    .as_deref()
                    .map_or_else(|| Value::absent("not reported"), encoding_value),
                logical_range(page),
                optional_count(page.num_values, "not reported"),
                Value::bytes(page.compressed_bytes),
                Value::bytes(page.uncompressed_bytes),
                Value::bytes(page.header_bytes),
                Value::bytes(page.offset),
                if page.preview_available {
                    rows_link(json!({
                        "kind": "page",
                        "rowGroup": row_group,
                        "column": column_ordinal,
                        "page": page.ordinal,
                    }))
                } else {
                    Value::absent(label_of(
                        page.preview_unavailable_reason
                            .as_deref()
                            .unwrap_or("not logical rows"),
                    ))
                },
            ]
        })
        .collect::<Vec<_>>();
    let (more, previous) = paging(
        "parquet.pages",
        json!({ "rowGroup": row_group, "column": column_ordinal }),
        pages.offset,
        rows.len(),
        pages.limit.max(1),
        pages.total,
    );
    let mut blocks = vec![
        quick_look(QuickLookSubject::ParquetColumnChunk {
            row_group,
            column: column_ordinal,
        }),
        location(row_group, None),
    ];
    blocks.extend(column_chunk_facts(chunk));
    blocks.extend(warnings(&pages.warnings));
    blocks.push(Block::Table {
        title: Some("Physical Pages".into()),
        columns: vec![
            column("ordinal", "Physical Page", ValueKind::Link),
            column("kind", "Page kind", ValueKind::Text),
            column("dataOrdinal", "Data Page ordinal", ValueKind::Number),
            column("encoding", "Encoding", ValueKind::Text),
            column("rows", "Logical rows", ValueKind::Text),
            column("values", "Values", ValueKind::Number),
            column("compressed", "Compressed size", ValueKind::Bytes),
            column("uncompressed", "Uncompressed size", ValueKind::Bytes),
            column("header", "Header bytes", ValueKind::Bytes),
            column("offset", "File offset", ValueKind::Bytes),
            column("preview", "Preview", ValueKind::Link),
        ],
        offset: Some(pages.offset as u64),
        total: Some(pages.total as u64),
        rows,
        more,
        previous,
        tool: None,
        icon: Some(icon::PAGE.into()),
    });
    blocks.push(preview_rows(
        "Values of this Column Chunk",
        json!({ "kind": "columnChunk", "rowGroup": row_group, "column": column_ordinal }),
        None,
    ));
    described_page(
        column_chunk_descriptor(row_group, column_ordinal, path),
        blocks,
    )
}

/// Lazily listed physical Pages of one Column Chunk.
pub(crate) fn page_outline(
    chunk: &ColumnChunk,
    pages: &ParquetPagePage,
) -> (Vec<OutlineNode>, Option<OperationRef>) {
    let (row_group, column_ordinal) = (chunk.row_group, chunk.ordinal);
    let nodes = pages
        .items
        .iter()
        .map(|page| OutlineNode {
            id: physical_page_id(row_group, column_ordinal, page.ordinal),
            label: format!("{} · {}", page_title(page.ordinal), page_kind(page.kind)),
            icon: Some(icon::PAGE.into()),
            deferred_page: Some(physical_page_descriptor(
                row_group,
                column_ordinal,
                &chunk.path,
                page.ordinal,
            )),
            ..OutlineNode::default()
        })
        .collect::<Vec<_>>();
    let end = pages.offset + nodes.len();
    let more = (end < pages.total).then(|| {
        operation(
            "parquet.pages",
            json!({ "rowGroup": row_group, "column": column_ordinal, "offset": end, "limit": pages.limit.max(1), "outline": true }),
        )
    });
    (nodes, more)
}

// ---------------------------------------------------------------------------
// Page
// ---------------------------------------------------------------------------

/// The Page page `parquet.pages {rowGroup, column, page}` projects: the
/// physical Page's retained facts, its rows when it holds logical rows, and
/// the explicit way to Introspect it. Opening this page reads nothing.
pub(crate) fn physical_page_page(chunk: &ColumnChunk, page: &ParquetPage) -> Page {
    let (row_group, column_ordinal) = (chunk.row_group, chunk.ordinal);
    let path = chunk.path.as_str();
    let mut blocks = vec![
        location(row_group, Some((column_ordinal, path))),
        facts(
            "Page identity",
            icon::PAGE,
            vec![
                key("Column path", Value::path(text_of(path))),
                key("Physical ordinal", count(page.ordinal)),
                key(
                    "Data Page ordinal",
                    optional_count(page.data_page_ordinal, "not applicable"),
                ),
                key("Page kind", page_kind_value(page.kind)),
                key(
                    "Encoding",
                    page.encoding
                        .as_deref()
                        .map_or_else(|| Value::absent("not reported"), encoding_value),
                ),
            ],
        ),
        facts(
            "Physical layout",
            icon::DATA_FILE,
            vec![
                key("Header bytes", Value::bytes(page.header_bytes)),
                key("Compressed size", Value::bytes(page.compressed_bytes)),
                key("Uncompressed size", Value::bytes(page.uncompressed_bytes)),
                key(
                    "Compression ratio (×)",
                    ratio(page.uncompressed_bytes, page.compressed_bytes),
                ),
                key("File offset", Value::bytes(page.offset)),
            ],
        ),
        facts(
            "Row evidence",
            icon::RESULTS,
            vec![
                key("Values", optional_count(page.num_values, "not reported")),
                key("Rows", optional_count(page.num_rows, "not reported")),
                key("Nulls", optional_count(page.num_nulls, "not reported")),
                key("Logical row range", logical_range(page)),
                key(
                    "Range source",
                    Value::text(row_range_source(page.row_range_source)),
                ),
            ],
        ),
        facts(
            "Inline data preview",
            icon::PREVIEW,
            vec![
                key(
                    "Preview",
                    Value::text(if page.preview_available {
                        "Available"
                    } else {
                        "Unavailable"
                    }),
                ),
                key(
                    "Reason",
                    page.preview_unavailable_reason
                        .as_deref()
                        .map_or_else(|| Value::absent("not applicable"), text),
                ),
            ],
        ),
        page_facts(
            "Page detail",
            icon::INTROSPECT,
            vec![
                key(
                    "Introspect",
                    deferred(
                        "Introspect this Page (reads its header and a bounded payload sample)",
                        page_detail_descriptor(row_group, column_ordinal, path, page.ordinal),
                    ),
                ),
                key(
                    "Reads",
                    Value::text(
                        "the Page header, at most 64 stored bytes and at most 100 decoded positions",
                    ),
                ),
            ],
        ),
    ];
    if page.preview_available {
        blocks.push(preview_rows(
            "Logical rows of this Page",
            json!({ "kind": "page", "rowGroup": row_group, "column": column_ordinal, "page": page.ordinal }),
            None,
        ));
    }
    described_page(
        physical_page_descriptor(row_group, column_ordinal, path, page.ordinal),
        blocks,
    )
}

// ---------------------------------------------------------------------------
// Page detail
// ---------------------------------------------------------------------------

/// A classic hex dump of a byte sample: sample-relative offset, sixteen
/// bytes in hex and their printable ASCII.
fn hex_dump(hex: &str) -> String {
    let bytes = hex
        .split_whitespace()
        .flat_map(|chunk| {
            chunk
                .as_bytes()
                .chunks(2)
                .filter_map(|pair| {
                    std::str::from_utf8(pair)
                        .ok()
                        .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<u8>>();
    if bytes.is_empty() {
        return "(no bytes retained)".into();
    }
    bytes
        .chunks(16)
        .enumerate()
        .map(|(line, chunk)| {
            let hex = chunk
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<Vec<_>>()
                .join(" ");
            let ascii = chunk
                .iter()
                .map(|byte| {
                    if byte.is_ascii_graphic() || *byte == b' ' {
                        char::from(*byte)
                    } else {
                        '.'
                    }
                })
                .collect::<String>();
            format!("{:08x}  {hex:<47}  |{ascii}|", line * 16)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn section_kind(kind: PagePayloadSectionKind) -> &'static str {
    match kind {
        PagePayloadSectionKind::RepetitionLevels => "Repetition-level stream",
        PagePayloadSectionKind::DefinitionLevels => "Definition-level stream",
        PagePayloadSectionKind::EncodedValues => "Encoded value stream",
        PagePayloadSectionKind::DictionaryValues => "Dictionary value stream",
    }
}

fn yes_no(value: bool) -> Value {
    Value::text(if value { "Yes" } else { "No" })
}

/// The Page detail page the live read `parquet.page-introspect` returns: the
/// decoded header, storage, value provenance, the stored byte sample, the
/// codec-decoded payload layout and the decoded physical entries, which the
/// Physical entries Tool presents. Decoded positions are physical entries,
/// never logical rows.
pub(crate) fn page_detail_page(detail: &ParquetPageDetail) -> Page {
    let (row_group, column_ordinal, ordinal) = (detail.row_group, detail.column, detail.page);
    let header = &detail.header;
    let storage = &detail.storage;
    let path = detail.column_path.as_str();
    let mut header_rows = vec![
        key("Page kind", page_kind_value(header.kind)),
        key("File offset", Value::bytes(header.file_offset)),
        key("Header bytes", Value::bytes(header.header_bytes)),
        key("Compressed size", Value::bytes(header.compressed_bytes)),
        key("Uncompressed size", Value::bytes(header.uncompressed_bytes)),
    ];
    let encoding = |label: &str, value: &Option<String>, rows: &mut Vec<KeyValueRow>| {
        if let Some(value) = value {
            rows.push(key(label, encoding_value(value)));
        }
    };
    encoding("Value encoding", &header.value_encoding, &mut header_rows);
    encoding(
        "Repetition-level encoding",
        &header.repetition_level_encoding,
        &mut header_rows,
    );
    encoding(
        "Definition-level encoding",
        &header.definition_level_encoding,
        &mut header_rows,
    );
    for (label, value) in [
        ("Values", header.num_values),
        ("Rows", header.num_rows),
        ("Nulls", header.num_nulls),
    ] {
        if let Some(value) = value {
            header_rows.push(key(label, count(value)));
        }
    }
    if let Some(sorted) = header.dictionary_sorted {
        header_rows.push(key("Dictionary sorted", yes_no(sorted)));
    }
    if let Some(compressed) = header.v2_values_compressed {
        header_rows.push(key("V2 values compressed", yes_no(compressed)));
    }
    if let Some(crc) = header.crc {
        header_rows.push(key("Declared CRC", Value::text(crc.to_string())));
    }
    let not_reported = |value: &Option<String>| {
        value
            .as_deref()
            .map_or_else(|| Value::absent("not reported"), encoding_value)
    };
    let mut provenance = Vec::new();
    if detail.max_repetition_level > 0 {
        provenance.push(key(
            "Repetition-level stream",
            not_reported(&header.repetition_level_encoding),
        ));
    }
    if detail.max_definition_level > 0 {
        provenance.push(key(
            "Definition-level stream",
            not_reported(&header.definition_level_encoding),
        ));
        provenance.push(key(
            "Consumes a value?",
            Value::text("Definition levels decide whether an entry consumes a physical value."),
        ));
    }
    provenance.push(key(
        "Page value stream",
        not_reported(&header.value_encoding),
    ));
    provenance.push(key(
        "Decoded value",
        type_value(&detail.physical_type, detail.physical_type_family),
    ));
    provenance.push(key(
        "Order",
        Value::text("Defined entries consume the next value from this Page's single encoded value stream, in physical order."),
    ));

    let mut blocks = vec![
        location(row_group, Some((column_ordinal, path))),
        facts(
            "Page identity and levels",
            icon::PAGE,
            vec![
                key("Column path", Value::path(text_of(path))),
                key(
                    "Physical type",
                    type_value(&detail.physical_type, detail.physical_type_family),
                ),
                key("Physical ordinal", count(ordinal)),
                key(
                    "Maximum repetition level",
                    count(detail.max_repetition_level.max(0) as u64),
                ),
                key(
                    "Maximum definition level",
                    count(detail.max_definition_level.max(0) as u64),
                ),
            ],
        ),
        facts("Page header", icon::PAGE_DATA, header_rows),
        facts(
            "Stored payload",
            icon::DATA_FILE,
            vec![
                key("Codec", codec_value(&storage.codec)),
                key("Compression applied", yes_no(storage.compression_applied)),
                key(
                    "Compression ratio (×)",
                    storage.compression_ratio.map_or_else(
                        || Value::absent("nothing stored"),
                        |value| Value::number((value * 100.0).round() / 100.0),
                    ),
                ),
                key("Sampled bytes", count(storage.sampled_bytes)),
                key(
                    "Payload sample",
                    Value::marked(
                        if storage.sample_truncated {
                            "Bounded prefix only"
                        } else {
                            "Complete retained sample"
                        },
                        STORED_PAYLOAD_MARK,
                    ),
                ),
            ],
        ),
        Block::Code {
            title: Some(format!(
                "On-disk Page payload · first {} of {} stored bytes{}",
                storage.sampled_bytes,
                header.compressed_bytes,
                if storage.compression_applied {
                    format!(" ({}-compressed)", storage.codec)
                } else {
                    String::new()
                }
            )),
            language: "hexdump".into(),
            text: hex_dump(&storage.on_disk_prefix_hex),
            tool: None,
            icon: Some(icon::PAGE_DATA.into()),
        },
        facts("Physical value provenance", icon::EVIDENCE, provenance),
    ];
    let sections = detail
        .layout
        .sections
        .iter()
        .map(|section| {
            vec![
                Value::text(section_kind(section.kind)),
                section
                    .encoding
                    .as_deref()
                    .map_or_else(|| Value::absent("not applicable"), encoding_value),
                Value::bytes(section.decompressed_offset),
                Value::bytes(section.byte_length),
                if section.encoded_prefix_hex.is_empty() {
                    Value::absent("not reported")
                } else {
                    Value::text(bounded(&section.encoded_prefix_hex, MAX_TEXT_BYTES))
                },
            ]
        })
        .collect::<Vec<_>>();
    blocks.push(Block::Table {
        title: Some("Codec-decoded Page payload layout".into()),
        columns: vec![
            column("section", "Payload section", ValueKind::Text),
            column("encoding", "Encoding", ValueKind::Text),
            column("offset", "Decompressed offset", ValueKind::Bytes),
            column("length", "Byte length", ValueKind::Bytes),
            column("prefix", "Encoded source prefix", ValueKind::Text),
        ],
        offset: None,
        total: None,
        rows: sections,
        more: None,
        previous: None,
        tool: None,
        icon: Some(icon::PAGE.into()),
    });
    match &detail.decoded_entries {
        PageDecodedEntries::Available {
            total,
            items,
            truncated,
            byte_limited,
        } => {
            let mut columns = vec![column("position", "Entry position", ValueKind::Number)];
            if detail.max_repetition_level > 0 {
                columns.push(column("repetition", "Repetition level", ValueKind::Number));
            }
            if detail.max_definition_level > 0 {
                columns.push(column("definition", "Definition level", ValueKind::Number));
            }
            columns.push(column(
                "ordinal",
                "Physical value ordinal",
                ValueKind::Number,
            ));
            columns.push(column("value", "Decoded physical value", ValueKind::Text));
            columns.push(column("cut", "Display truncated", ValueKind::Boolean));
            let rows = items
                .iter()
                .map(|entry| {
                    let mut row = vec![count(entry.position)];
                    if detail.max_repetition_level > 0 {
                        row.push(optional_count(
                            entry.repetition_level.map(|level| level.max(0) as u64),
                            "not applicable",
                        ));
                    }
                    if detail.max_definition_level > 0 {
                        row.push(optional_count(
                            entry.definition_level.map(|level| level.max(0) as u64),
                            "not applicable",
                        ));
                    }
                    if entry.physical_value_present {
                        row.push(optional_count(entry.physical_value_ordinal, "not reported"));
                        row.push(
                            entry
                                .decoded_physical_value
                                .as_deref()
                                .map_or_else(|| Value::absent("not reported"), text),
                        );
                    } else {
                        row.push(Value::absent("no physical value at this definition level"));
                        row.push(Value::absent("no physical value at this definition level"));
                    }
                    row.push(Value::boolean(entry.display_truncated));
                    row
                })
                .collect::<Vec<_>>();
            let mut notes = vec![format!(
                "{} retained of {total} physical entries. Physical value ordinals count present decoded values in this Page; they are not Dictionary indexes, logical rows or byte offsets.",
                items.len()
            )];
            if *truncated {
                notes.push("The entry limit was reached.".into());
            }
            if *byte_limited {
                notes.push("The byte limit was reached.".into());
            }
            blocks.push(Block::Warnings {
                items: notes,
                tool: Some(BlockTool::Physical),
                icon: Some(icon::EVIDENCE.into()),
            });
            blocks.push(Block::Table {
                title: Some("Decoded physical entries".into()),
                columns,
                offset: None,
                total: Some((*total).max(items.len() as u64)),
                rows,
                more: None,
                previous: None,
                tool: Some(BlockTool::Physical),
                icon: Some(icon::PAGE_DATA.into()),
            });
        }
        PageDecodedEntries::Unavailable { code, message } => {
            blocks.push(Block::KeyValues {
                title: Some("Decoded physical entries".into()),
                rows: vec![
                    key("Status", Value::text("Unavailable")),
                    key("Reason", text(message)),
                    key("Code", Value::text(*code)),
                ],
                tool: Some(BlockTool::Physical),
                layout: None,
                icon: Some(icon::PAGE_DATA.into()),
            });
        }
    }
    blocks.extend(warnings(&detail.warnings));
    described_page(
        page_detail_descriptor(row_group, column_ordinal, path, ordinal),
        blocks,
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use prisena_model::OpenBudgetPolicy;
    use prisena_model::document::{DocumentOutlineResultV1, DocumentPageResultV1, MAX_TREE_NODES};
    use prisena_parquet::{
        ParquetSubject, get_column_chunks, get_parquet_pages, get_row_groups,
        inspect_parquet_file_with_policy, inspect_parquet_page_detail, parquet_arrow_schema,
    };

    use super::*;

    fn demo() -> (ParquetSubject, ParquetOverview) {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet");
        inspect_parquet_file_with_policy(&path, 0, &OpenBudgetPolicy::default().parquet).unwrap()
    }

    fn account(subject: &ParquetSubject) -> OpenAccount<'static> {
        OpenAccount {
            policy_revision: "policy-1",
            session_retained_mib: 256,
            process_retained_mib: 1_024,
            process_sessions: 32,
            open_deadline_seconds: 60,
            evidence_window_rows: 100,
            retained_bytes: subject.retained_bytes(),
            counts: subject.structure_counts(),
        }
    }

    fn whole(page: Page) -> Page {
        let result = DocumentPageResultV1::new(page);
        result.validate().unwrap();
        result.page
    }

    fn links(page: &Page) -> Vec<(String, LinkTarget)> {
        fn visit(value: &Value, found: &mut Vec<(String, LinkTarget)>) {
            if let Value::Link { label, target, .. } = value {
                found.push((label.clone(), target.clone()));
            }
        }
        fn tree(node: &TreeNode, found: &mut Vec<(String, LinkTarget)>) {
            if let Some(value) = &node.value {
                visit(value, found);
            }
            node.children.iter().for_each(|child| tree(child, found));
        }
        let mut found = Vec::new();
        for block in &page.blocks {
            match block {
                Block::KeyValues { rows, .. } => {
                    rows.iter().for_each(|row| visit(&row.value, &mut found))
                }
                Block::Table { rows, .. } => rows
                    .iter()
                    .flatten()
                    .for_each(|value| visit(value, &mut found)),
                Block::Tree { root, .. } => tree(root, &mut found),
                _ => {}
            }
        }
        found
    }

    fn deferred_ids(page: &Page) -> Vec<String> {
        links(page)
            .into_iter()
            .filter_map(|(_, target)| match target {
                LinkTarget::DeferredPage { page } => Some(page.id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_open_document_lists_the_landing_schema_and_row_groups_pages() {
        let (subject, overview) = demo();
        let schema = parquet_arrow_schema(&subject).unwrap();
        let document = open_document(&overview, &schema, &account(&subject));
        document.validate().unwrap();
        let ids = document
            .pages
            .iter()
            .map(|page| page.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(ids, [OVERVIEW, SCHEMA, ROW_GROUPS]);
        assert_eq!(
            document.pages[1].load.as_ref().unwrap().function_id,
            "parquet.schema"
        );
        assert_eq!(
            document.pages[2].load.as_ref().unwrap().request,
            json!({ "offset": 0, "limit": WINDOW_ROWS })
        );
        let landing = &document.pages[0];
        assert!(
            landing
                .blocks
                .iter()
                .any(|block| matches!(block, Block::Custom { kind, payload, .. }
            if kind == QUICK_LOOK_KIND && payload["subject"] == json!({ "kind": "target" })))
        );
        let Some(Block::Rows {
            operation,
            columns_hint,
            ..
        }) = landing.blocks.last()
        else {
            panic!("the landing page ends with the file's rows");
        };
        assert_eq!(operation.function_id, "parquet.preview");
        assert_eq!(operation.request, json!({ "scope": { "kind": "file" } }));
        assert_eq!(landing.blocks.last().unwrap().tool(), BlockTool::Preview);
        let hint = columns_hint.as_ref().unwrap();
        assert!(hint.iter().any(|column| column.id == "trip_id"));
        assert_eq!(hint.len(), schema.fields().len());
        let landing_links = links(landing);
        assert!(landing_links.contains(&(
            overview.row_group_count.to_string(),
            LinkTarget::page(ROW_GROUPS),
        )));
        // The Outline lists Row Groups and schema fields lazily.
        let file = &document.outline[0];
        assert_eq!(file.page_id.as_deref(), Some(OVERVIEW));
        let row_groups = file
            .children
            .iter()
            .find(|node| node.id == ROW_GROUPS)
            .unwrap();
        assert_eq!(row_groups.count, Some(overview.row_group_count as u64));
        assert_eq!(
            row_groups.more.as_ref().unwrap().request,
            json!({ "offset": 0, "limit": WINDOW_ROWS, "outline": true })
        );
        let wire = serde_json::to_string(&document).unwrap();
        assert!(wire.contains("Parquet version") && wire.contains("Open account"));
    }

    #[test]
    fn schema_pages_link_every_field_to_its_own_page() {
        let (_, overview) = demo();
        let schema = whole(schema_page(&overview));
        let Block::Tree { root, .. } = &schema.blocks[1] else {
            panic!("the Schema page holds the schema tree");
        };
        assert_eq!(root.children.len(), overview.schema.len());
        let ids = deferred_ids(&schema);
        assert_eq!(ids.len(), node_count(&overview.schema));
        let location = find_field(&overview.schema, "pickup_location.borough").unwrap();
        assert_eq!(location.0, ["pickup_location", "borough"]);
        let leaf = whole(schema_field_page(&overview, "pickup_location.borough").unwrap());
        assert_eq!(leaf.id, schema_field_page_id("pickup_location.borough"));
        assert!(ids.contains(&leaf.id));
        assert_eq!(leaf.breadcrumbs, ["Schema", "pickup_location", "borough"]);
        assert!(
            matches!(leaf.blocks.last(), Some(Block::Rows { operation, .. })
            if operation.request["scope"] == json!({ "kind": "schemaField", "fieldPath": "pickup_location.borough" }))
        );
        let group = whole(schema_field_page(&overview, "pickup_location").unwrap());
        assert!(deferred_ids(&group).contains(&leaf.id));
        assert!(schema_field_page(&overview, "no.such.field").is_none());

        let (fields, more) = schema_outline(&overview, None, 0, 2).unwrap();
        DocumentOutlineResultV1::new(fields.clone(), more.clone())
            .validate()
            .unwrap();
        assert_eq!(fields.len(), 2.min(overview.schema.len()));
        assert_eq!(more.is_some(), overview.schema.len() > 2);
        let (children, _) = schema_outline(&overview, Some("pickup_location"), 0, 100).unwrap();
        assert!(children.iter().any(
            |node| node.deferred_page.as_ref().map(|page| page.id.as_str())
                == Some(leaf.id.as_str())
        ));
        assert!(schema_outline(&overview, Some("missing"), 0, 1).is_none());

        // A path longer than a request fits is still listed, without a page.
        let long = "x".repeat(MAX_REQUEST_BYTES);
        assert!(schema_field_descriptor(&[long.as_str()]).is_none());
        let deep = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];
        let crumbs = schema_field_descriptor(&deep).unwrap().breadcrumbs;
        assert_eq!(crumbs.len(), MAX_BREADCRUMBS);
        assert_eq!(crumbs[..3], ["Schema".to_owned(), "a".into(), "…".into()]);
        assert_eq!(crumbs.last().unwrap(), "j");
        assert!(MAX_TREE_NODES > node_count(&overview.schema));
    }

    #[test]
    fn listings_page_through_windows_and_link_their_members() {
        let (subject, overview) = demo();
        assert!(
            overview.row_group_count > 2,
            "the demo file holds several Row Groups"
        );
        let first = get_row_groups(&subject, 0, 2).unwrap();
        let page = whole(row_groups_page(&overview, &first));
        let Block::Table {
            rows,
            offset,
            total,
            more,
            previous,
            ..
        } = &page.blocks[1]
        else {
            panic!("the Row Groups page holds one window");
        };
        assert_eq!(
            (rows.len(), *offset, *total),
            (2, Some(0), Some(overview.row_group_count as u64))
        );
        assert_eq!(
            more.as_ref().unwrap().request,
            json!({ "offset": 2, "limit": 2 })
        );
        assert!(previous.is_none());
        assert_eq!(deferred_ids(&page), ["row-group:0", "row-group:1"]);
        let second = get_row_groups(&subject, 2, 2).unwrap();
        let Block::Table { previous, .. } = &whole(row_groups_page(&overview, &second)).blocks[1]
        else {
            panic!("the Row Groups page holds one window");
        };
        assert_eq!(
            previous.as_ref().unwrap().request,
            json!({ "offset": 0, "limit": 2 })
        );
        let (nodes, next) = row_group_outline(&first);
        DocumentOutlineResultV1::new(nodes.clone(), next.clone())
            .validate()
            .unwrap();
        assert_eq!(nodes[0].deferred_page.as_ref().unwrap().id, "row-group:0");
        assert_eq!(
            next.unwrap().request,
            json!({ "offset": 2, "limit": 2, "outline": true })
        );

        let group = first.items[0].clone();
        let chunks = get_column_chunks(&subject, 0, 0, 100).unwrap();
        let row_group = whole(row_group_page(&group, &chunks));
        assert_eq!(row_group.id, "row-group:0");
        assert_eq!(row_group.breadcrumbs, ["Row Groups", "Row Group #0"]);
        assert!(
            matches!(row_group.blocks.last(), Some(Block::Rows { operation, .. })
            if operation.request["scope"] == json!({ "kind": "rowGroup", "rowGroup": 0 }))
        );
        assert!(deferred_ids(&row_group).contains(&"column-chunk:0:0".to_owned()));
        let (columns, _) = column_chunk_outline(&chunks);
        DocumentOutlineResultV1::new(columns, None)
            .validate()
            .unwrap();

        let chunk = chunks.items[0].clone();
        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let column_chunk = whole(column_chunk_page(&chunk, &pages));
        assert_eq!(column_chunk.id, "column-chunk:0:0");
        assert!(deferred_ids(&column_chunk).contains(&"page:0:0:0".to_owned()));
        let rows_links = links(&column_chunk)
            .into_iter()
            .filter(|(_, target)| matches!(target, LinkTarget::Rows { .. }))
            .count();
        assert_eq!(
            rows_links,
            pages
                .items
                .iter()
                .filter(|page| page.preview_available)
                .count()
        );
        let (page_nodes, _) = page_outline(&chunk, &pages);
        DocumentOutlineResultV1::new(page_nodes, None)
            .validate()
            .unwrap();

        for physical in &pages.items {
            let page = whole(physical_page_page(&chunk, physical));
            assert_eq!(page.id, physical_page_id(0, 0, physical.ordinal));
            let introspect = deferred_ids(&page);
            assert!(introspect.contains(&page_detail_id(0, 0, physical.ordinal)));
            let rows = page
                .blocks
                .iter()
                .any(|block| matches!(block, Block::Rows { .. }));
            assert_eq!(
                rows, physical.preview_available,
                "a Page offers rows only when it holds them"
            );
        }
    }

    #[test]
    fn page_detail_presents_decoded_entries_in_the_physical_tool() {
        let (subject, _) = demo();
        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let data = pages
            .items
            .iter()
            .find(|page| page.preview_available)
            .expect("the demo Column Chunk has a Data Page");
        let detail = inspect_parquet_page_detail(&subject, 0, 0, data.ordinal).unwrap();
        let page = whole(page_detail_page(&detail));
        assert_eq!(page.id, page_detail_id(0, 0, data.ordinal));
        assert_eq!(page.breadcrumbs.last().unwrap(), "Detail");
        let physical = page
            .blocks
            .iter()
            .filter(|block| block.tool() == BlockTool::Physical)
            .collect::<Vec<_>>();
        assert!(
            !physical.is_empty(),
            "decoded entries are physical-tool blocks"
        );
        assert!(
            page.blocks
                .iter()
                .all(|block| !matches!(block, Block::Rows { .. }))
        );
        let Some(Block::Code { text, language, .. }) = page
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Code { .. }))
        else {
            panic!("the stored byte sample is a code block");
        };
        assert_eq!(language, "hexdump");
        assert!(text.starts_with("00000000  "));
        assert!(text.lines().count() <= 4, "at most 64 sampled bytes");
    }

    /// Every page speaks the grammar the Parquet pages had before the
    /// Inspection Document, in names and ids the registry binds.
    #[test]
    fn every_page_draws_the_registry_grammar_the_parquet_pages_had() {
        use crate::document_support::drawn::Glyphs;
        let (subject, overview) = demo();
        let schema = parquet_arrow_schema(&subject).unwrap();
        let document = open_document(&overview, &schema, &account(&subject));
        let mut glyphs = Glyphs::default();
        glyphs.outline(&document.outline);
        document.pages.iter().for_each(|page| glyphs.page(page));

        // The Overview opens with the file's four metrics, each with the icon
        // of what it counts, and its cards carry their own icons.
        let landing = &document.pages[0];
        assert_eq!(landing.icon.as_deref(), Some(icon::PARQUET));
        let Block::KeyValues {
            rows,
            layout: Some(KeyValuesLayout::Metrics),
            ..
        } = &landing.blocks[0]
        else {
            panic!("the Overview opens with its metric strip");
        };
        assert_eq!(
            rows.iter()
                .map(|row| (row.label.as_str(), row.icon.as_deref()))
                .collect::<Vec<_>>(),
            [
                ("Rows", Some("results")),
                ("Row Groups", Some("rowGroup")),
                ("Leaf columns", Some("schema")),
                ("Compressed", Some("parquet")),
            ]
        );
        // Each tile states exactly one detail line: words, or typed parts.
        assert!(
            rows.iter()
                .all(|row| row.detail.is_some() == row.detail_parts.is_empty())
        );
        // The stored bytes are a part of the uncompressed bytes, at a ratio:
        // both are typed readings the Workbench formats, not words.
        assert_eq!(
            rows[3].detail_parts,
            compressed_detail(overview.uncompressed_bytes, overview.compressed_bytes)
        );
        assert!(matches!(
            rows[3].detail_parts.as_slice(),
            [
                DetailPart::Text { .. },
                DetailPart::Bytes { value },
                DetailPart::Text { .. },
                DetailPart::Text { .. },
                DetailPart::Number { .. },
                DetailPart::Text { .. },
            ] if *value == overview.uncompressed_bytes
        ));
        let cards = landing
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::KeyValues {
                    title,
                    layout: None,
                    ..
                } => Some((title.as_deref().unwrap_or(""), block.icon().unwrap_or(""))),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            cards,
            [
                ("Source", "dataFile"),
                ("Format", "parquet"),
                ("Storage", "dataFile"),
                ("Encoding and indexes", "columnChunk"),
                ("Open account", "evidence"),
            ]
        );
        assert_eq!(landing.blocks.last().unwrap().icon(), Some(icon::PREVIEW));
        let wire = serde_json::to_string(landing).unwrap();
        assert!(wire.contains(r#""mark":"storage.compression-codec.lz-entropy""#));
        let outline = &document.outline[0];
        assert_eq!(outline.icon.as_deref(), Some(icon::PARQUET));
        assert_eq!(
            outline
                .children
                .iter()
                .map(|node| node.icon.as_deref())
                .collect::<Vec<_>>(),
            [Some("schema"), Some("rowGroup")]
        );

        // Schema: repetition companions on the tree, type-family marks on
        // the types, and the field pages say the same.
        let schema = whole(schema_page(&overview));
        assert_eq!(schema.icon.as_deref(), Some(icon::SCHEMA));
        let Block::Tree { root, .. } = &schema.blocks[1] else {
            panic!("the Schema page holds the schema tree");
        };
        for (node, field) in root.children.iter().zip(&overview.schema) {
            assert_eq!(node.icon.as_deref(), repetition_icon(&field.repetition));
            let Some(Value::Link { mark, .. }) = &node.value else {
                panic!("a field links to its page");
            };
            assert_eq!(mark.as_deref(), Some(field.logical_type_family.mark_id()));
        }
        glyphs.page(&schema);
        let field = whole(schema_field_page(&overview, "pickup_location.borough").unwrap());
        assert_eq!(field.icon.as_deref(), Some(icon::SCHEMA));
        glyphs.page(&field);
        glyphs.page(&whole(
            schema_field_page(&overview, "pickup_location").unwrap(),
        ));
        let (fields, _) = schema_outline(&overview, None, 0, 100).unwrap();
        assert!(
            fields
                .iter()
                .all(|node| node.icon.as_deref() == Some(icon::SCHEMA))
        );
        glyphs.outline(&fields);

        // Row Groups → Row Group → Column Chunk → Page → Page detail.
        let groups = get_row_groups(&subject, 0, 100).unwrap();
        let listing = whole(row_groups_page(&overview, &groups));
        assert_eq!(listing.icon.as_deref(), Some(icon::ROW_GROUP));
        let Block::KeyValues {
            rows: strip,
            layout: Some(KeyValuesLayout::Metrics),
            ..
        } = &listing.blocks[0]
        else {
            panic!("the Row Groups page opens with the file's metric strip");
        };
        assert_eq!(
            strip[3].detail_parts,
            compressed_detail(overview.uncompressed_bytes, overview.compressed_bytes)
        );
        assert_eq!(listing.blocks[1].icon(), Some(icon::ROW_GROUP));
        assert!(links(&listing).iter().all(|(_, target)| match target {
            LinkTarget::DeferredPage { page } => page.icon.as_deref() == Some(icon::ROW_GROUP),
            _ => true,
        }));
        glyphs.page(&listing);
        let (group_nodes, _) = row_group_outline(&groups);
        assert!(
            group_nodes
                .iter()
                .all(|node| node.icon.as_deref() == Some(icon::ROW_GROUP))
        );
        glyphs.outline(&group_nodes);

        let chunks = get_column_chunks(&subject, 0, 0, 100).unwrap();
        let group = whole(row_group_page(&groups.items[0], &chunks));
        assert_eq!(group.icon.as_deref(), Some(icon::ROW_GROUP));
        let Some(Block::Table { rows, .. }) = group
            .blocks
            .iter()
            .find(|block| block.icon() == Some(icon::COLUMN_CHUNK))
        else {
            panic!("the Row Group page lists its Column Chunks");
        };
        let chunk = &chunks.items[0];
        assert_eq!(
            rows[0][2],
            type_value(&chunk.physical_type, chunk.physical_type_family)
        );
        assert_eq!(rows[0][5], codec_value(&chunk.codec));
        glyphs.page(&group);
        let (chunk_nodes, _) = column_chunk_outline(&chunks);
        assert!(
            chunk_nodes
                .iter()
                .all(|node| node.icon.as_deref() == Some(icon::COLUMN_CHUNK))
        );
        glyphs.outline(&chunk_nodes);

        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let column_chunk = whole(column_chunk_page(chunk, &pages));
        assert_eq!(column_chunk.icon.as_deref(), Some(icon::COLUMN_CHUNK));
        let Some(Block::Table { rows, .. }) = column_chunk
            .blocks
            .iter()
            .find(|block| block.icon() == Some(icon::PAGE))
        else {
            panic!("the Column Chunk page lists its physical Pages");
        };
        for (row, page) in rows.iter().zip(&pages.items) {
            assert_eq!(row[1], page_kind_value(page.kind));
            if let Some(encoding) = &page.encoding {
                assert_eq!(row[3], encoding_value(encoding));
            }
        }
        glyphs.page(&column_chunk);
        let (page_nodes, _) = page_outline(chunk, &pages);
        assert!(
            page_nodes
                .iter()
                .all(|node| node.icon.as_deref() == Some(icon::PAGE))
        );
        glyphs.outline(&page_nodes);
        for physical in &pages.items {
            let page = whole(physical_page_page(chunk, physical));
            assert_eq!(page.icon.as_deref(), Some(icon::PAGE));
            glyphs.page(&page);
        }
        let data = pages
            .items
            .iter()
            .find(|page| page.preview_available)
            .unwrap();
        let detail = whole(page_detail_page(
            &inspect_parquet_page_detail(&subject, 0, 0, data.ordinal).unwrap(),
        ));
        assert_eq!(detail.icon.as_deref(), Some(icon::PAGE_DATA));
        assert!(
            serde_json::to_string(&detail)
                .unwrap()
                .contains(&format!(r#""mark":"{STORED_PAYLOAD_MARK}""#))
        );
        glyphs.page(&detail);

        // Every level's icon, every storage, Page-kind and cardinality mark
        // the pages name is bound by the registry.
        assert!(glyphs.assert_resolved() > 100);
        for mark in [
            "storage.data-type.number",
            "storage.compression-codec.lz-entropy",
            "workbench.field-required",
        ] {
            assert!(glyphs.marks.iter().any(|named| named == mark), "{mark}");
        }
        assert!(
            glyphs
                .marks
                .iter()
                .any(|mark| mark.starts_with("structure."))
        );
        assert!(
            glyphs
                .marks
                .iter()
                .any(|mark| mark.starts_with("storage.value-encoding."))
        );
    }

    #[test]
    fn the_hex_dump_states_offsets_hex_and_printable_ascii() {
        assert_eq!(
            hex_dump("50 41 52 31 00 ff"),
            format!("00000000  {:<47}  |PAR1..|", "50 41 52 31 00 ff")
        );
        assert_eq!(hex_dump(""), "(no bytes retained)");
        let lines = hex_dump(&"41".repeat(20))
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        assert_eq!(lines.len(), 2);
        assert!(lines[1].starts_with("00000010  41 41 41 41 "));
    }

    /// Every level states what it stores, what that decodes to and the ratio
    /// between them (as the Parquet pages did before the Inspection Document).
    #[test]
    fn every_level_states_compressed_and_uncompressed_sizes_and_their_ratio() {
        fn column_ids(block: &Block) -> Vec<&str> {
            let Block::Table { columns, .. } = block else {
                panic!("a listing is a table");
            };
            columns.iter().map(|column| column.id.as_str()).collect()
        }
        fn fact_labels<'a>(page: &'a Page, title: &str) -> Vec<&'a str> {
            page.blocks
                .iter()
                .find_map(|block| match block {
                    Block::KeyValues {
                        title: Some(named),
                        rows,
                        ..
                    } if named == title => {
                        Some(rows.iter().map(|row| row.label.as_str()).collect())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{} states {title}", page.id))
        }
        let sizes = ["compressed", "uncompressed", "ratio"];
        let facts = ["Compressed", "Uncompressed", "Compression ratio (×)"];
        let (subject, overview) = demo();
        let groups = get_row_groups(&subject, 0, 100).unwrap();
        let listing = whole(row_groups_page(&overview, &groups));
        assert_eq!(column_ids(&listing.blocks[1])[2..5], sizes);

        let chunks = get_column_chunks(&subject, 0, 0, 100).unwrap();
        let group = whole(row_group_page(&groups.items[0], &chunks));
        let table = group
            .blocks
            .iter()
            .find(|block| block.icon() == Some(icon::COLUMN_CHUNK))
            .expect("the Row Group page lists its Column Chunks");
        assert_eq!(column_ids(table)[6..9], sizes);
        let Block::Table { rows, .. } = table else {
            unreachable!()
        };
        let chunk = &chunks.items[0];
        assert_eq!(
            rows[0][6..9],
            [
                Value::bytes(chunk.compressed_bytes),
                Value::bytes(chunk.uncompressed_bytes),
                ratio(chunk.uncompressed_bytes, chunk.compressed_bytes),
            ]
        );
        assert_eq!(fact_labels(&group, "Physical layout")[..3], facts);

        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let column_chunk = whole(column_chunk_page(chunk, &pages));
        assert_eq!(fact_labels(&column_chunk, "Physical layout")[..3], facts);
        let physical = column_chunk
            .blocks
            .iter()
            .find(|block| block.icon() == Some(icon::PAGE))
            .expect("the Column Chunk page lists its Pages");
        assert_eq!(column_ids(physical)[6..8], ["compressed", "uncompressed"]);
        let page = whole(physical_page_page(chunk, &pages.items[0]));
        assert_eq!(
            fact_labels(&page, "Physical layout")[1..4],
            [
                "Compressed size",
                "Uncompressed size",
                "Compression ratio (×)"
            ]
        );

        // With nothing stored the detail states no ratio.
        assert_eq!(
            compressed_detail(0, 0),
            [
                DetailPart::text("of "),
                DetailPart::bytes(0),
                DetailPart::text(" uncompressed"),
            ]
        );
    }

    #[test]
    fn source_evidence_becomes_bounded_labels_and_text() {
        assert_eq!(label_of(""), "—");
        assert_eq!(label_of("a\u{7}b"), "a\u{FFFD}b");
        let long = label_of(&"é".repeat(400));
        assert!(long.len() <= MAX_LABEL_BYTES && long.ends_with('…'));
        assert_eq!(text_of("two\nlines"), "two\nlines");
        assert_eq!(ratio(10, 0), Value::absent("nothing stored"));
        assert_eq!(ratio(321, 100), Value::number(3.21));
        assert_eq!(percent(0.5), Value::number(50.0));
        assert_eq!(
            availability("NotPresent"),
            Value::absent("not present in the file")
        );
        assert_eq!(schema_field_page_id("a.b"), schema_field_page_id("a.b"));
        assert_ne!(schema_field_page_id("a.b"), schema_field_page_id("a.c"));
    }
}
