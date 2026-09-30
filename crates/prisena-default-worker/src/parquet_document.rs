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
//! | Schema field | `schema-field:<fnv64 of the path>` | `parquet.schema {fieldPath[, offset, limit]}` |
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
//! (and a physical Page's subject bar its kind as a tag) and a repetition its
//! cardinality companion. Every crumb names its level's icon, every ratio is a
//! typed compression ratio the Workbench draws beside its band, a Row Group's
//! declared sort order is its typed keys, and a rows window states its scope
//! and heads each annotation with its level's icon. The Adapter classifies
//! each from a typed fact or the leaf crate's closed token, never from free
//! text.
//!
//! The Schema page is the file's column catalog: a `treeTable` with one row
//! per schema node stating its declaration (types, repetition, field id,
//! levels, column ordinal) and what its leaves store across every Row Group
//! (codec, encodings, bytes, ratio, values, nulls, Row Groups, index
//! presence), a group rolling up its leaves. The storage comes from the
//! per-leaf accounts `prisena_parquet::leaf_column_storage` folds from the
//! retained footer once per Session; a field page adds the leaf's Column
//! Chunk in every Row Group, or a group's Members.

use datafusion::arrow::datatypes::SchemaRef;
use prisena_model::document::{
    Block, BlockProvenance, BlockTone, BlockTool, Breadcrumb, ByteSegment, ByteTone, ColumnTone,
    DetailPart, DocumentOverviewV1, InspectionDocumentV1, KeyValueRow, KeyValuesLayout, LinkTarget,
    ListJoint, MAX_BREADCRUMBS, MAX_BYTE_SAMPLE_HEX, MAX_EXACT_INTEGER, MAX_LABEL_BYTES,
    MAX_LIST_ITEMS, MAX_REQUEST_BYTES, MAX_SORT_KEYS, MAX_TABLE_ROWS, MAX_TEXT_BYTES,
    MAX_TREE_DEPTH, NullPlacement, OperationRef, OutlineNode, Page, PageDescriptor, SortDirection,
    SortKey, StatusTone, TableColumn, TableColumnGroup, TableGroupPart, TreeTableExpansion,
    TreeTableRow, TypeLayer, Value, ValueKind,
};
use prisena_model::quick_look::{QuickLookSeedV1, QuickLookSubject};
use prisena_model::storage_mark::{codec_token, compression_codec_mark, value_encoding_mark};
use prisena_parquet::{
    ColumnChunk, ColumnChunkPage, LeafColumnStorage, PageDecodedEntries, PagePayloadSectionKind,
    ParquetOverview, ParquetPage, ParquetPageDetail, ParquetPageKind, ParquetPagePage,
    ParquetPreviewScope, ParquetStructureCounts, RowGroup, RowGroupPage, RowRangeSource,
    SchemaField, SortingKey,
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

/// What each page is about, as its subject bar's eyebrow names it.
mod kind {
    pub(super) const FILE: &str = "Parquet file";
    pub(super) const SCHEMA: &str = "Schema";
    pub(super) const SCHEMA_FIELD: &str = "Schema field";
    pub(super) const ROW_GROUPS: &str = "Row groups";
    pub(super) const ROW_GROUP: &str = "Row group";
    pub(super) const COLUMN_CHUNK: &str = "Column chunk";
    pub(super) const PHYSICAL_PAGE: &str = "Physical Page";
    pub(super) const PAGE_DETAIL: &str = "Page Introspect";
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

/// A byte count of any integer width, absent when it cannot be one.
fn byte_count(value: impl TryInto<u64>) -> Value {
    value
        .try_into()
        .map_or_else(|_| Value::absent("not representable"), Value::bytes)
}

fn optional_count(value: Option<impl TryInto<u64>>, reason: &str) -> Value {
    value.map_or_else(|| Value::absent(reason), count)
}

/// Uncompressed ÷ compressed, rounded to two places; `None` when nothing was
/// stored.
fn compression_ratio(uncompressed: u64, compressed: u64) -> Option<f64> {
    (compressed > 0).then(|| (uncompressed as f64 / compressed as f64 * 100.0).round() / 100.0)
}

/// The compression ratio as a value the Workbench reads beside its band, or
/// absent when nothing was stored.
fn ratio(uncompressed: u64, compressed: u64) -> Value {
    compression_ratio(uncompressed, compressed)
        .map_or_else(|| Value::absent("nothing stored"), Value::compression_ratio)
}

/// What a compressed size is a part of, as the metric tile's detail: the
/// uncompressed size and the ratio between them, as readings the Workbench
/// formats (`of 3.1 MiB uncompressed · 3.21×`, the ratio beside its band).
/// With nothing stored there is no ratio to state.
fn compressed_detail(uncompressed: u64, compressed: u64) -> Vec<DetailPart> {
    let mut parts = vec![
        DetailPart::text("of "),
        DetailPart::bytes(uncompressed),
        DetailPart::text(" uncompressed"),
    ];
    if let Some(ratio) = compression_ratio(uncompressed, compressed) {
        parts.extend([
            DetailPart::text(" · "),
            DetailPart::compression_ratio(ratio),
        ]);
    }
    parts
}

/// A fraction of a whole the Workbench draws as a bar with its percentage.
fn coverage(fraction: f64) -> Value {
    if fraction.is_finite() && (0.0..=1.0).contains(&fraction) {
        Value::coverage(fraction)
    } else {
        Value::absent("not measured")
    }
}

/// The stored bytes of a level, a part of the bytes they encode, and those
/// bytes as the scale they are measured against; the reader leads with the
/// stored bytes.
fn stored_and_encoded(compressed: u64, uncompressed: u64) -> [KeyValueRow; 2] {
    [
        key("Compressed", Value::bytes_of(compressed, uncompressed)).lead(),
        key("Uncompressed", Value::bytes_of(uncompressed, uncompressed)),
    ]
}

fn key(label: &str, value: Value) -> KeyValueRow {
    KeyValueRow::new(label, value)
}

/// A `keyValues` block on its page, under its card icon.
fn facts(title: &str, icon: &str, rows: Vec<KeyValueRow>) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        tool: None,
        layout: None,
        icon: Some(icon.into()),
        tone: None,
        provenance: None,
    }
}

/// One of a page's own facts about its subject, which the Properties Tool
/// states instead of the page (ADR-0158): the file's on the landing page, a
/// Row Group's on its page, and so on down. Figures, listings, pictures, rows
/// and pointers stay on the page.
fn properties(title: &str, icon: &str, rows: Vec<KeyValueRow>) -> Block {
    facts(title, icon, rows).with_tool(BlockTool::Properties)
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
        tone: None,
        provenance: None,
    }
}

/// The caveats of the read that produced a page, which the Workbench draws
/// as the page's boundary account under `scope`, such as the Open Attempt.
fn scoped_warnings(items: &[String], scope: Option<&str>) -> Option<Block> {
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
        scope: scope.map(Into::into),
        tone: None,
        provenance: None,
    })
}

fn column(id: &str, label: &str, kind: ValueKind) -> TableColumn {
    TableColumn {
        id: id.into(),
        label: label.into(),
        kind,
        tone: None,
    }
}

/// A column tinted in a structural or evidential tone.
fn toned(id: &str, label: &str, kind: ValueKind, tone: ColumnTone) -> TableColumn {
    TableColumn {
        tone: Some(tone),
        ..column(id, label, kind)
    }
}

/// A compound cell (ADR-0156): related columns under one head, the first on
/// its first line and the rest on its second.
fn compound<const N: usize>(label: &str, parts: [TableGroupPart; N]) -> TableColumnGroup {
    TableColumnGroup::new(label, parts)
}

fn part(column: &str) -> TableGroupPart {
    TableGroupPart::of(column)
}

/// A stored size read against what it decodes to: "12 KiB of 34 KiB · 2.8×".
fn stored_group<const N: usize>(extra: [TableGroupPart; N]) -> TableColumnGroup {
    let mut parts = vec![part("compressed"), part("uncompressed").before("of")];
    parts.extend(extra);
    TableColumnGroup::new("Stored", parts)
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

/// A type label as a typed data type: the label, the Data Type family the
/// leaf crate classified from the typed Parquet or Arrow type (ADR-0107),
/// whose mark the Workbench draws before it, and its layer.
fn type_value(label: &str, family: prisena_model::DataTypeFamily, layer: TypeLayer) -> Value {
    Value::data_type(label_of(label), family, layer)
}

fn physical_type(label: &str, family: prisena_model::DataTypeFamily) -> Value {
    type_value(label, family, TypeLayer::Physical)
}

fn logical_type(label: &str, family: prisena_model::DataTypeFamily) -> Value {
    type_value(label, family, TypeLayer::Logical)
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

/// One labelled list of tokens in one row, each token after its own mark;
/// more tokens than a list holds are stated as their text.
fn token_row(label: &str, tokens: &[String], value: fn(&str) -> Value) -> KeyValueRow {
    key(label, token_list(tokens, value, None))
}

fn token_list(tokens: &[String], value: fn(&str) -> Value, joint: Option<ListJoint>) -> Value {
    match tokens {
        [] => Value::absent("not reported"),
        [one] => value(one),
        many if many.len() <= MAX_LIST_ITEMS => Value::List {
            items: many.iter().map(|token| value(token)).collect(),
            joint,
        },
        many => text(&many.join(", ")),
    }
}

/// A footer summary token beside its storage mark, placed by the vocabulary:
/// a token the Value Encoding vocabulary names is an encoding, any other a
/// codec (which draws its `other` mark when the codec vocabulary does not
/// name it either).
fn summary_token(token: &str) -> Value {
    if value_encoding_mark(token) == "storage.value-encoding.other" {
        codec_value(token)
    } else {
        encoding_value(token)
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
/// availability, never a health reading. Only a structure the Session holds
/// is a positive state; one it has not loaded is a bound it has not crossed,
/// plain words, and one the writer did not write reads as an absent value.
fn availability(state: &str) -> Value {
    match state {
        "Loaded" => Value::status("Loaded", StatusTone::Positive),
        "NotLoaded" => Value::status("Not loaded", StatusTone::Neutral),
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

/// One crumb and the icon of the level it stands for, so the trail draws
/// every level's glyph whether or not the Session has opened its page.
fn crumb(label: impl Into<String>, icon: &str) -> Breadcrumb {
    Breadcrumb::with_icon(label, icon)
}

fn row_group_crumbs(row_group: usize) -> Vec<Breadcrumb> {
    vec![
        crumb("Row Groups", icon::ROW_GROUP),
        crumb(row_group_title(row_group), icon::ROW_GROUP),
    ]
}

fn column_chunk_crumbs(row_group: usize, path: &str) -> Vec<Breadcrumb> {
    let mut crumbs = row_group_crumbs(row_group);
    crumbs.push(crumb(label_of(path), icon::COLUMN_CHUNK));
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
        kind: Some(kind::ROW_GROUP.into()),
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
        kind: Some(kind::COLUMN_CHUNK.into()),
    }
}

/// A Page's crumb: its ordinal and its kind, so two Pages of one chunk read
/// apart in the trail.
fn page_crumb(page: usize, page_kind_of: ParquetPageKind) -> Breadcrumb {
    crumb(
        format!("{} · {}", page_title(page), page_kind(page_kind_of)),
        icon::PAGE,
    )
}

pub(crate) fn physical_page_descriptor(
    row_group: usize,
    column: usize,
    path: &str,
    page: usize,
    page_kind_of: ParquetPageKind,
) -> PageDescriptor {
    let mut breadcrumbs = column_chunk_crumbs(row_group, path);
    breadcrumbs.push(page_crumb(page, page_kind_of));
    PageDescriptor {
        id: physical_page_id(row_group, column, page),
        title: page_title(page),
        icon: Some(icon::PAGE.into()),
        breadcrumbs,
        load: operation(
            "parquet.pages",
            json!({ "rowGroup": row_group, "column": column, "page": page }),
        ),
        kind: Some(kind::PHYSICAL_PAGE.into()),
    }
}

pub(crate) fn page_detail_descriptor(
    row_group: usize,
    column: usize,
    path: &str,
    page: usize,
    page_kind_of: ParquetPageKind,
) -> PageDescriptor {
    let mut breadcrumbs = column_chunk_crumbs(row_group, path);
    breadcrumbs.push(page_crumb(page, page_kind_of));
    breadcrumbs.push(crumb("Detail", icon::PAGE_DATA));
    PageDescriptor {
        id: page_detail_id(row_group, column, page),
        title: format!("{} detail", page_title(page)),
        icon: Some(icon::PAGE_DATA.into()),
        breadcrumbs,
        load: operation(
            "parquet.page-introspect",
            json!({ "rowGroup": row_group, "column": column, "page": page }),
        ),
        kind: Some(kind::PAGE_DETAIL.into()),
    }
}

/// The trail of a schema field: `Schema` and the path's segments, the middle
/// elided into one crumb when the path is deeper than the bound allows. Every
/// crumb is a level of the schema, the elided ones included.
fn schema_field_crumbs(segments: &[&str]) -> Vec<Breadcrumb> {
    let field = |segment: &&str| crumb(label_of(segment), icon::SCHEMA);
    let mut crumbs = vec![crumb("Schema", icon::SCHEMA)];
    let room = MAX_BREADCRUMBS - 1;
    if segments.len() <= room {
        crumbs.extend(segments.iter().map(field));
    } else {
        let tail = room - 2;
        crumbs.push(field(&segments[0]));
        crumbs.push(crumb("…", icon::SCHEMA));
        crumbs.extend(segments[segments.len() - tail..].iter().map(field));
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
        kind: Some(kind::SCHEMA_FIELD.into()),
    })
}

/// What a `rows` window of one preview scope is rows of, as the trail its
/// scope's page would name, without the listing crumbs: a Row Group, its
/// Column Chunk (by the column's path, `column_path`, when it is known) and
/// its Page, or `Schema` and a field's path. The whole file's rows need none.
pub(crate) fn preview_scope(
    scope: &ParquetPreviewScope,
    column_path: Option<&str>,
) -> Vec<Breadcrumb> {
    let row_group = |row_group: usize| crumb(row_group_title(row_group), icon::ROW_GROUP);
    let column = |column: usize| {
        crumb(
            column_path.map_or_else(|| format!("Column #{column}"), label_of),
            icon::COLUMN_CHUNK,
        )
    };
    match scope {
        ParquetPreviewScope::File => Vec::new(),
        ParquetPreviewScope::SchemaField { field_path } => {
            schema_field_crumbs(&field_path.split('.').collect::<Vec<_>>())
        }
        ParquetPreviewScope::RowGroup { row_group: ordinal } => vec![row_group(*ordinal)],
        ParquetPreviewScope::ColumnChunk {
            row_group: ordinal,
            column: chunk,
        } => vec![row_group(*ordinal), column(*chunk)],
        ParquetPreviewScope::Page {
            row_group: ordinal,
            column: chunk,
            page,
        } => vec![
            row_group(*ordinal),
            column(*chunk),
            crumb(page_title(*page), icon::PAGE),
        ],
    }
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
/// same id, title, icon, crumbs and kind.
fn described_page(descriptor: PageDescriptor, blocks: Vec<Block>) -> Page {
    Page {
        id: descriptor.id,
        title: descriptor.title,
        icon: descriptor.icon,
        breadcrumbs: descriptor.breadcrumbs,
        tags: Vec::new(),
        blocks,
        load: None,
        detail: None,
        kind: descriptor.kind,
        actions: Vec::new(),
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

/// The data action a page offers from its subject bar: its rows, read into
/// the Preview Tool.
fn preview_action(scope: serde_json::Value) -> Value {
    Value::icon_link(
        "Preview data",
        LinkTarget::rows(preview_operation(scope)),
        icon::PREVIEW,
    )
}

/// The page's rows, read on an explicit action into the Preview Tool.
fn preview_rows(title: &str, scope: serde_json::Value, hint: Option<Vec<TableColumn>>) -> Block {
    Block::Rows {
        title: Some(title.into()),
        operation: preview_operation(scope),
        columns_hint: hint,
        tool: None,
        icon: Some(icon::PREVIEW.into()),
        tone: None,
        provenance: None,
    }
}

fn quick_look(subject: QuickLookSubject) -> Block {
    Block::Custom {
        kind: QUICK_LOOK_KIND.into(),
        payload: serde_json::to_value(QuickLookSeedV1::new(subject))
            .expect("a Quick Look seed serializes"),
        tool: None,
        icon: None,
        tone: None,
        provenance: None,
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
                breadcrumbs: vec![crumb("Schema", icon::SCHEMA)],
                tags: Vec::new(),
                blocks: Vec::new(),
                load: Some(operation("parquet.schema", json!({}))),
                detail: None,
                kind: Some(kind::SCHEMA.into()),
                actions: Vec::new(),
            },
            Page {
                id: ROW_GROUPS.into(),
                title: "Row Groups".into(),
                icon: Some(icon::ROW_GROUP.into()),
                breadcrumbs: vec![crumb("Row Groups", icon::ROW_GROUP)],
                tags: Vec::new(),
                blocks: Vec::new(),
                load: Some(operation("parquet.row-groups", window(0, WINDOW_ROWS))),
                detail: None,
                kind: Some(kind::ROW_GROUPS.into()),
                actions: Vec::new(),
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
    // The footer's codec summary names the codecs and the encodings the file
    // uses in one list, read as one summary.
    let codecs = if overview.codec_summary.is_empty() {
        key("Codec", Value::absent("reported by each Column Chunk"))
    } else {
        key(
            "Codec",
            token_list(&overview.codec_summary, summary_token, Some(ListJoint::Dot)),
        )
    };
    let encoding_rows = vec![
        codecs.lead(),
        // Presence of an index is not good or bad news, so it stays plain.
        key("Column index", presence(overview.has_column_index)),
        key("Offset index", presence(overview.has_offset_index)),
        key("Bloom filter", presence(overview.has_bloom_filter)),
    ];
    let mut blocks = vec![
        file_metrics(overview, true),
        quick_look(QuickLookSubject::target()),
        properties(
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
                )
                .trace(),
                key("Revision binding", Value::text("Verified")).trace(),
            ],
        ),
        properties(
            "Format",
            icon::PARQUET,
            vec![
                key("Parquet version", text(&overview.parquet_version)).lead(),
                key("Created by", Value::code(text_of(&overview.created_by))),
                key("Footer", Value::bytes(overview.footer_bytes)),
            ],
        ),
        {
            let [compressed, uncompressed] =
                stored_and_encoded(overview.compressed_bytes, overview.uncompressed_bytes);
            properties(
                "Storage",
                icon::DATA_FILE,
                vec![
                    compressed,
                    uncompressed,
                    key(
                        "Compression ratio",
                        ratio(overview.uncompressed_bytes, overview.compressed_bytes),
                    ),
                ],
            )
            .with_tone(BlockTone::Data)
        },
        properties("Encoding and indexes", icon::COLUMN_CHUNK, encoding_rows),
        properties(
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
    // What the Open Attempt could not settle is the file's, so the Properties
    // Tool states it with the file's other properties.
    blocks.extend(
        scoped_warnings(&overview.warnings, Some("Open Attempt"))
            .map(|caveats| caveats.with_tool(BlockTool::Properties)),
    );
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
        tags: Vec::new(),
        blocks,
        load: None,
        detail: None,
        kind: Some(kind::FILE.into()),
        actions: vec![preview_action(json!({ "kind": "file" }))],
    }
}

// ---------------------------------------------------------------------------
// Schema
// ---------------------------------------------------------------------------

/// The Semantic Mark a schema node's name is drawn after: a group is a
/// structure of fields (the Schema's own mark), a leaf is a stored column
/// (`structure.symbol-field`, Parquet's schema leaf).
const GROUP_MARK: &str = "workbench.schema";
const LEAF_MARK: &str = "structure.symbol-field";

/// The encoded bytes the rows of one Columns or Members table may take, so
/// its page stays well inside a retained projection's 2 MiB response.
const TREE_TABLE_BUDGET_BYTES: usize = 1_536 * 1024;

/// One schema node in tree order, the order the Columns table lists it in.
struct SchemaNode<'a> {
    field: &'a SchemaField,
    /// The node's position in tree order, which names its row.
    index: usize,
    parent: Option<usize>,
    /// 1 for a top-level field.
    depth: usize,
    /// The names from the top-level field down to this one.
    segments: Vec<&'a str>,
    /// The leaf column ordinals at or below this node.
    leaves: std::ops::Range<usize>,
    /// Nodes below this one; they follow it in tree order.
    descendants: usize,
}

impl SchemaNode<'_> {
    fn is_group(&self) -> bool {
        !self.field.children.is_empty()
    }
}

/// Every schema node in tree order, each leaf numbered by its column
/// ordinal: the schema's leaves in tree order are the footer's columns.
fn schema_nodes(schema: &[SchemaField]) -> Vec<SchemaNode<'_>> {
    fn walk<'a>(
        fields: &'a [SchemaField],
        parent: Option<usize>,
        depth: usize,
        trail: &mut Vec<&'a str>,
        leaf: &mut usize,
        nodes: &mut Vec<SchemaNode<'a>>,
    ) {
        for field in fields {
            let index = nodes.len();
            let first = *leaf;
            trail.push(&field.name);
            nodes.push(SchemaNode {
                field,
                index,
                parent,
                depth,
                segments: trail.clone(),
                leaves: first..first,
                descendants: 0,
            });
            if field.children.is_empty() {
                *leaf += 1;
            } else {
                walk(&field.children, Some(index), depth + 1, trail, leaf, nodes);
            }
            let listed = nodes.len();
            let node = &mut nodes[index];
            node.leaves = first..*leaf;
            node.descendants = listed - index - 1;
            trail.pop();
        }
    }
    let mut nodes = Vec::new();
    walk(schema, None, 1, &mut Vec::new(), &mut 0, &mut nodes);
    nodes
}

fn schema_row_id(index: usize) -> String {
    format!("f{index}")
}

/// What a run of leaf columns stores together: one leaf's account, or a
/// group's leaves rolled up.
struct Stored {
    leaves: usize,
    chunks: usize,
    /// The Row Groups the leaves are stored in (each Row Group holds one
    /// Column Chunk of every leaf).
    row_groups: usize,
    compressed: u64,
    uncompressed: u64,
    values: u64,
    /// The leaves' nulls summed, only when every Column Chunk reports them.
    nulls: Option<u64>,
    null_count_chunks: usize,
    min_max_chunks: usize,
    codecs: Vec<String>,
    encodings: Vec<String>,
    column_index_chunks: usize,
    offset_index_chunks: usize,
    bloom_filter_chunks: usize,
}

fn union_into(target: &mut Vec<String>, tokens: &[String]) {
    for token in tokens {
        if !target.contains(token) {
            target.push(token.clone());
        }
    }
}

/// Roll up the leaves at `leaves`, or `None` when the accounts do not
/// cover them (a schema with no matching footer columns states no storage).
fn stored(storage: &[LeafColumnStorage], leaves: &std::ops::Range<usize>) -> Option<Stored> {
    let leaves = storage
        .get(leaves.clone())
        .filter(|slice| !slice.is_empty())?;
    let mut total = Stored {
        leaves: 0,
        chunks: 0,
        row_groups: 0,
        compressed: 0,
        uncompressed: 0,
        values: 0,
        nulls: Some(0),
        null_count_chunks: 0,
        min_max_chunks: 0,
        codecs: Vec::new(),
        encodings: Vec::new(),
        column_index_chunks: 0,
        offset_index_chunks: 0,
        bloom_filter_chunks: 0,
    };
    for leaf in leaves {
        total.leaves += 1;
        total.chunks += leaf.chunks;
        total.row_groups = total.row_groups.max(leaf.chunks);
        total.compressed = total.compressed.saturating_add(leaf.compressed_bytes);
        total.uncompressed = total.uncompressed.saturating_add(leaf.uncompressed_bytes);
        total.values = total.values.saturating_add(leaf.values);
        total.nulls = total
            .nulls
            .zip(leaf.null_count)
            .map(|(sum, nulls)| sum.saturating_add(nulls));
        total.null_count_chunks += leaf.null_count_chunks;
        total.min_max_chunks += leaf.min_max_chunks;
        union_into(&mut total.codecs, &leaf.codecs);
        union_into(&mut total.encodings, &leaf.encodings);
        total.column_index_chunks += leaf.column_index_chunks;
        total.offset_index_chunks += leaf.offset_index_chunks;
        total.bloom_filter_chunks += leaf.bloom_filter_chunks;
    }
    Some(total)
}

/// A count as a number cell, absent past the exact range a number column
/// can carry.
fn exact(value: u64) -> Value {
    if value <= MAX_EXACT_INTEGER {
        Value::count(value)
    } else {
        Value::absent("beyond the exact range")
    }
}

/// A byte count as a bytes cell, absent past the exact range.
fn exact_bytes(value: u64) -> Value {
    if value <= MAX_EXACT_INTEGER {
        Value::bytes(value)
    } else {
        Value::absent("beyond the exact range")
    }
}

/// One codec, or `mixed` when the Row Groups (or a group's leaves) disagree.
fn codec_cell(codecs: &[String]) -> Value {
    match codecs {
        [] => Value::absent("no Column Chunk"),
        [one] => codec_value(one),
        _ => Value::text("mixed"),
    }
}

/// Every encoding, each beside its own Value Encoding mark.
fn encodings_cell(encodings: &[String]) -> Value {
    if encodings.is_empty() {
        Value::absent("not reported")
    } else {
        Value::list(
            encodings
                .iter()
                .take(MAX_LIST_ITEMS)
                .map(|token| encoding_value(token))
                .collect(),
        )
    }
}

/// How many Column Chunks declare an auxiliary structure: all, none, or
/// some of them.
fn declared_in(declared: usize, chunks: usize) -> Value {
    if chunks == 0 {
        Value::absent("no Column Chunk")
    } else if declared == chunks {
        Value::text("All")
    } else if declared == 0 {
        Value::text("None")
    } else {
        Value::text(format!("Some ({declared} of {chunks})"))
    }
}

fn nulls_cell(stored: &Stored) -> Value {
    stored.nulls.map_or_else(
        || Value::absent("not reported by every Column Chunk"),
        exact,
    )
}

/// The storage cells of a node, in the Columns table's order from Codec on.
fn stored_cells(stored: Option<&Stored>) -> Vec<Value> {
    let Some(stored) = stored else {
        return std::iter::repeat_with(|| Value::absent("not stated"))
            .take(11)
            .collect();
    };
    vec![
        codec_cell(&stored.codecs),
        encodings_cell(&stored.encodings),
        exact_bytes(stored.compressed),
        exact_bytes(stored.uncompressed),
        ratio(stored.uncompressed, stored.compressed),
        exact(stored.values),
        nulls_cell(stored),
        count(stored.row_groups),
        declared_in(stored.column_index_chunks, stored.chunks),
        declared_in(stored.offset_index_chunks, stored.chunks),
        declared_in(stored.bloom_filter_chunks, stored.chunks),
    ]
}

/// The Columns table's columns, which a group's Members table shares: what
/// a node declares, then what its leaves store across every Row Group.
fn schema_columns() -> Vec<TableColumn> {
    vec![
        column("field", "Field", ValueKind::Text),
        column("logical", "Logical type", ValueKind::Type),
        column("physical", "Physical type", ValueKind::Type),
        column("repetition", "Repetition", ValueKind::Text),
        column("fieldId", "Field id", ValueKind::Number),
        column("levels", "Levels (def / rep)", ValueKind::Text),
        column("column", "Column", ValueKind::Text),
        column("codec", "Codec", ValueKind::Text),
        column("encodings", "Encodings", ValueKind::List),
        column("compressed", "Compressed", ValueKind::Bytes),
        column("uncompressed", "Uncompressed", ValueKind::Bytes),
        column("ratio", "Ratio", ValueKind::CompressionRatio),
        column("values", "Values", ValueKind::Number),
        column("nulls", "Nulls", ValueKind::Number),
        column("rowGroups", "Row Groups", ValueKind::Number),
        column("columnIndex", "Column index", ValueKind::Text),
        column("offsetIndex", "Offset index", ValueKind::Text),
        column("bloomFilter", "Bloom filter", ValueKind::Text),
    ]
}

/// The leaf column ordinal of a leaf (`#3`), or a group's run (`#3–#5`).
fn column_ordinals(leaves: &std::ops::Range<usize>) -> Value {
    match leaves.len() {
        0 => Value::absent("no leaf column"),
        1 => Value::text(format!("#{}", leaves.start)),
        _ => Value::text(format!("#{}–#{}", leaves.start, leaves.end - 1)),
    }
}

/// A leaf's maximum definition and repetition levels, as its column
/// descriptor states them.
fn levels_cell(node: &SchemaNode<'_>, storage: &[LeafColumnStorage]) -> Value {
    if node.is_group() {
        return Value::absent("group");
    }
    storage.get(node.leaves.start).map_or_else(
        || Value::absent("not stated"),
        |leaf| {
            Value::text(format!(
                "{} / {}",
                leaf.levels.max_definition_level, leaf.levels.max_repetition_level
            ))
        },
    )
}

fn field_id_value(field: &SchemaField) -> Value {
    field
        .field_id
        .map_or_else(|| Value::absent("not declared"), Value::number)
}

/// One node's row: its name after its group or leaf mark, its declaration,
/// its storage, its repetition's companion and a link to its page.
fn schema_row(
    node: &SchemaNode<'_>,
    parent_id: Option<String>,
    depth: u8,
    storage: &[LeafColumnStorage],
) -> TreeTableRow {
    let field = node.field;
    let mut cells = vec![
        Value::marked(
            text_of(&field.name),
            if node.is_group() {
                GROUP_MARK
            } else {
                LEAF_MARK
            },
        ),
        logical_type(&field.logical_type, field.logical_type_family),
        physical_type(&field.physical_type, field.physical_type_family),
        repetition_value(&field.repetition),
        field_id_value(field),
        levels_cell(node, storage),
        column_ordinals(&node.leaves),
    ];
    cells.extend(stored_cells(stored(storage, &node.leaves).as_ref()));
    TreeTableRow {
        id: schema_row_id(node.index),
        parent_id,
        depth,
        cells,
        link: schema_field_descriptor(&node.segments).map(LinkTarget::deferred),
        icon: repetition_icon(&field.repetition).map(Into::into),
    }
}

/// The rows of `nodes` (a whole schema, or one group's subtree, in tree
/// order) re-rooted below `root_depth`, within the row, depth and byte
/// bounds: a node too deep is left out with its subtree, and the rows stop
/// at the first that would pass the byte budget. Returns the rows.
fn schema_rows(
    nodes: &[SchemaNode<'_>],
    root_depth: usize,
    storage: &[LeafColumnStorage],
) -> Vec<TreeTableRow> {
    let mut rows = Vec::new();
    let mut bytes = 0_usize;
    for node in nodes {
        if rows.len() >= MAX_TABLE_ROWS {
            break;
        }
        let depth = node.depth - root_depth;
        if depth > MAX_TREE_DEPTH {
            continue;
        }
        let parent_id = node.parent.filter(|_| depth > 1).map(schema_row_id);
        let row = schema_row(node, parent_id, depth as u8, storage);
        let size = serde_json::to_vec(&row).map_or(usize::MAX, |encoded| encoded.len() + 1);
        if bytes.saturating_add(size) > TREE_TABLE_BUDGET_BYTES {
            break;
        }
        bytes += size;
        rows.push(row);
    }
    rows
}

/// A Columns or Members table: every row expanded, filterable, and counting
/// the whole population when the rows do not cover it.
fn schema_tree_table(title: &str, rows: Vec<TreeTableRow>, population: usize) -> Block {
    Block::TreeTable {
        title: Some(title.into()),
        columns: schema_columns(),
        total: (rows.len() < population).then_some(population as u64),
        rows,
        expanded: TreeTableExpansion::All {},
        filterable: true,
        more: None,
        tool: None,
        icon: Some(icon::SCHEMA.into()),
        tone: None,
        provenance: None,
    }
}

/// What the statistics of `leaves` leave unstated, as warnings.
fn statistics_warnings(leaves: &[LeafColumnStorage]) -> Vec<String> {
    let total = leaves.len();
    let without_nulls = leaves
        .iter()
        .filter(|leaf| leaf.null_count.is_none())
        .count();
    let without_bounds = leaves
        .iter()
        .filter(|leaf| leaf.min_max_chunks < leaf.chunks)
        .count();
    let mut warnings = Vec::new();
    if without_nulls > 0 {
        warnings.push(format!(
            "{without_nulls} of {total} leaf columns have Column Chunks whose statistics report no null count, so their Nulls read as absent."
        ));
    }
    if without_bounds > 0 {
        warnings.push(format!(
            "{without_bounds} of {total} leaf columns have Column Chunks whose statistics report no minimum and maximum."
        ));
    }
    warnings
}

/// The accounts that describe `schema`'s leaves: all of them, or none when
/// the footer's columns do not match the schema's leaves one for one.
fn matched_storage<'a>(
    schema: &[SchemaField],
    storage: &'a [LeafColumnStorage],
) -> (&'a [LeafColumnStorage], Option<String>) {
    let leaves = leaf_count(schema);
    if storage.len() == leaves {
        (storage, None)
    } else {
        (
            &[],
            Some(format!(
                "The schema declares {leaves} leaf fields but the footer describes {} columns, so no field states its storage.",
                storage.len()
            )),
        )
    }
}

/// The Schema page `parquet.schema {}` projects: the schema's shape and
/// stored bytes as a metric strip, then the Columns table, one row per
/// schema node with its declaration and what its leaves store across every
/// Row Group (a group rolls up its leaves), each row opening its field page.
/// `storage` holds the Session's per-leaf accounts
/// (`prisena_parquet::leaf_column_storage`); nothing here reads the source.
pub(crate) fn schema_page(overview: &ParquetOverview, storage: &[LeafColumnStorage]) -> Page {
    let schema = &overview.schema;
    let nodes = schema_nodes(schema);
    let (storage, mismatch) = matched_storage(schema, storage);
    let whole = stored(storage, &(0..storage.len()));
    let stored_tile = match &whole {
        Some(whole) => key("Stored", exact_bytes(whole.compressed))
            .with_detail_parts(compressed_detail(whole.uncompressed, whole.compressed)),
        None => key("Stored", Value::absent("not stated")).with_detail("no leaf column stored"),
    };
    let rows = schema_rows(&nodes, 0, storage);
    let listed = rows.len();
    let mut blocks = vec![
        metrics(
            "Declared schema",
            icon::SCHEMA,
            vec![
                key("Top-level fields", count(schema.len()))
                    .with_icon(icon::SCHEMA)
                    .with_detail(format!("of {} declared nodes", nodes.len())),
                // The same reading as the Overview's tile, in the schema's tone.
                key("Leaf columns", count(leaf_count(schema)))
                    .with_icon(icon::SCHEMA)
                    .with_detail("physical leaves"),
                key("Nested groups", count(group_count(schema)))
                    .with_icon(icon::TAB_GROUP)
                    .with_detail("group fields"),
                key("Maximum depth", count(max_depth(schema)))
                    .with_icon(icon::OUTLINE)
                    .with_detail("levels of nesting"),
                stored_tile.with_icon(icon::DATA_FILE),
            ],
        ),
        schema_tree_table("Columns", rows, nodes.len()),
    ];
    let mut notes = Vec::new();
    if listed < nodes.len() {
        notes.push(format!(
            "The Columns table lists the first {listed} of {} schema nodes; the Outline lists every field.",
            nodes.len()
        ));
    }
    notes.extend(mismatch);
    notes.extend(statistics_warnings(storage));
    if !notes.is_empty() {
        blocks.push(Block::Warnings {
            items: notes,
            tool: None,
            icon: None,
            scope: None,
            tone: None,
            provenance: None,
        });
    }
    Page {
        id: SCHEMA.into(),
        title: "Schema".into(),
        icon: Some(icon::SCHEMA.into()),
        breadcrumbs: vec![crumb("Schema", icon::SCHEMA)],
        tags: Vec::new(),
        blocks,
        load: None,
        detail: None,
        kind: Some(kind::SCHEMA.into()),
        actions: Vec::new(),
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

/// One window of a leaf column's Column Chunks, one per Row Group in file
/// order, and how many Row Groups the file holds.
pub(crate) struct LeafChunkWindow {
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub items: Vec<ColumnChunk>,
}

/// An operation, when its request fits the request bound.
fn bounded_operation(operation: Option<OperationRef>) -> Option<OperationRef> {
    operation.filter(|operation| {
        serde_json::to_vec(&operation.request).is_ok_and(|bytes| bytes.len() <= MAX_REQUEST_BYTES)
    })
}

/// A field's four storage readings: what its leaves store, the values they
/// hold, how many are null and across how many Row Groups.
fn field_metrics(node: &SchemaNode<'_>, stored: Option<&Stored>) -> Block {
    let Some(stored) = stored else {
        return metrics(
            "Field storage",
            icon::SCHEMA,
            vec![
                key("Compressed", Value::absent("not stated"))
                    .with_icon(icon::DATA_FILE)
                    .with_detail("no leaf column stored"),
            ],
        );
    };
    let nulls = match stored.nulls {
        Some(nulls) if stored.values > 0 => key("Nulls", exact(nulls)).with_detail_parts(vec![
            DetailPart::number((nulls as f64 / stored.values as f64 * 1_000.0).round() / 10.0),
            DetailPart::text("% of values"),
        ]),
        Some(nulls) => key("Nulls", exact(nulls)).with_detail("no values stored"),
        None => key("Nulls", Value::absent("not reported")).with_detail(format!(
            "{} of {} Column Chunks report a null count",
            stored.null_count_chunks, stored.chunks
        )),
    };
    let (values, row_groups) = if node.is_group() {
        (
            format!("across {} leaf columns, nulls included", stored.leaves),
            format!("{} Column Chunks", stored.chunks),
        )
    } else {
        (
            "stored values, nulls included".to_owned(),
            "one Column Chunk each".to_owned(),
        )
    };
    metrics(
        "Field storage",
        icon::SCHEMA,
        vec![
            key("Compressed", exact_bytes(stored.compressed))
                .with_icon(icon::DATA_FILE)
                .with_detail_parts(compressed_detail(stored.uncompressed, stored.compressed)),
            key("Values", exact(stored.values))
                .with_icon(icon::RESULTS)
                .with_detail(values),
            nulls.with_icon(icon::FIELD_OPTIONAL),
            key("Row Groups", count(stored.row_groups))
                .with_icon(icon::ROW_GROUP)
                .with_detail(row_groups),
        ],
    )
}

/// What the footer declares of one field: its identity, types, repetition,
/// levels or leaves, and the group it belongs to.
fn declaration_rows(
    node: &SchemaNode<'_>,
    path: &str,
    storage: &[LeafColumnStorage],
) -> Vec<KeyValueRow> {
    let field = node.field;
    let mut rows = vec![
        key("Name", text(&field.name)),
        key("Path", Value::path(text_of(path))).lead(),
        key(
            "Logical type",
            logical_type(&field.logical_type, field.logical_type_family),
        ),
        key(
            "Physical type",
            physical_type(&field.physical_type, field.physical_type_family),
        ),
        key("Repetition", repetition_value(&field.repetition)),
        key("Field id", field_id_value(field)).trace(),
    ];
    if node.is_group() {
        rows.extend([
            key("Children", count(field.children.len())),
            key("Leaf columns", count(node.leaves.len())),
            key("Column ordinals", column_ordinals(&node.leaves)),
        ]);
    } else {
        let level = |read: fn(&LeafColumnStorage) -> i16| {
            storage.get(node.leaves.start).map_or_else(
                || Value::absent("not stated"),
                |leaf| count(read(leaf).max(0) as u64),
            )
        };
        rows.extend([
            key(
                "Maximum definition level",
                level(|leaf| leaf.levels.max_definition_level),
            ),
            key(
                "Maximum repetition level",
                level(|leaf| leaf.levels.max_repetition_level),
            ),
            key("Column ordinal", column_ordinals(&node.leaves)),
        ]);
    }
    let parent = match node.segments.split_last() {
        Some((_, parents)) if !parents.is_empty() => match schema_field_descriptor(parents) {
            Some(descriptor) => deferred(parents[parents.len() - 1], descriptor),
            None => text(parents[parents.len() - 1]),
        },
        _ => Value::icon_link("Schema", LinkTarget::page(SCHEMA), icon::SCHEMA),
    };
    rows.push(key("Parent", parent));
    rows
}

/// How a field's leaves are stored: codecs, encodings, auxiliary structures
/// and how much of it the statistics report.
fn storage_summary_rows(node: &SchemaNode<'_>, stored: Option<&Stored>) -> Vec<KeyValueRow> {
    let Some(stored) = stored else {
        return vec![key("Storage", Value::absent("not stated"))];
    };
    let mut rows = Vec::new();
    if node.is_group() {
        rows.push(key("Leaf columns", count(stored.leaves)));
    }
    rows.push(key("Column Chunks", count(stored.chunks)));
    if stored.codecs.is_empty() {
        rows.push(key("Codec", Value::absent("no Column Chunk")));
    } else {
        rows.push(token_row("Codec", &stored.codecs, codec_value).lead());
    }
    rows.push(token_row("Encodings", &stored.encodings, encoding_value));
    let reported = |chunks: usize| {
        Value::text(format!(
            "reported by {chunks} of {} Column Chunks",
            stored.chunks
        ))
    };
    rows.extend([
        key(
            "Column index",
            declared_in(stored.column_index_chunks, stored.chunks),
        ),
        key(
            "Offset index",
            declared_in(stored.offset_index_chunks, stored.chunks),
        ),
        key(
            "Bloom filter",
            declared_in(stored.bloom_filter_chunks, stored.chunks),
        ),
        key("Null counts", reported(stored.null_count_chunks)),
        key("Minimum and maximum", reported(stored.min_max_chunks)),
    ]);
    rows
}

/// A leaf's Column Chunks across one window of Row Groups: what each
/// stores, how, its statistics and indexes, and the way to its Row Group
/// and Column Chunk pages.
fn storage_table(field_path: &str, leaf: usize, window: &LeafChunkWindow) -> Block {
    let rows = window
        .items
        .iter()
        .map(|chunk| {
            vec![
                deferred(
                    &row_group_title(chunk.row_group),
                    row_group_descriptor(chunk.row_group),
                ),
                exact_bytes(chunk.compressed_bytes),
                exact_bytes(chunk.uncompressed_bytes),
                ratio(chunk.uncompressed_bytes, chunk.compressed_bytes),
                exact(chunk.values),
                chunk
                    .null_count
                    .map_or_else(|| Value::absent("not reported"), exact),
                codec_value(&chunk.codec),
                encodings_cell(&chunk.encodings),
                statistic(&chunk.min),
                statistic(&chunk.max),
                availability(chunk.column_index),
                availability(chunk.offset_index),
                availability(chunk.bloom_filter),
                // The row names its Row Group; the cell is the way in.
                deferred(
                    "Open chunk",
                    column_chunk_descriptor(chunk.row_group, leaf, &chunk.path),
                ),
            ]
        })
        .collect::<Vec<_>>();
    let (more, previous) = paging(
        "parquet.schema",
        json!({ "fieldPath": field_path }),
        window.offset,
        rows.len(),
        window.limit.max(1),
        window.total,
    );
    Block::Table {
        groups: Some(vec![
            compound("Row Group", [part("rowGroup"), part("chunk")]),
            stored_group([part("ratio")]),
            compound("Values", [part("values"), part("nulls").before("nulls")]),
            compound("Encoding", [part("codec"), part("encodings")]),
            compound(
                "Range",
                [part("min").before("min"), part("max").before("max")],
            ),
            compound(
                "Indexes",
                [
                    part("columnIndex").before("column"),
                    part("offsetIndex").before("offset"),
                    part("bloomFilter").before("bloom"),
                ],
            ),
        ]),
        title: Some("Storage across Row Groups".into()),
        columns: vec![
            toned(
                "rowGroup",
                "Row Group",
                ValueKind::Link,
                ColumnTone::RowGroup,
            ),
            column("compressed", "Compressed", ValueKind::Bytes),
            column("uncompressed", "Uncompressed", ValueKind::Bytes),
            column("ratio", "Ratio", ValueKind::CompressionRatio),
            column("values", "Values", ValueKind::Number),
            column("nulls", "Nulls", ValueKind::Number),
            column("codec", "Codec", ValueKind::Text),
            column("encodings", "Encodings", ValueKind::List),
            column("min", "Minimum", ValueKind::Code),
            column("max", "Maximum", ValueKind::Code),
            column("columnIndex", "Column index", ValueKind::Status),
            column("offsetIndex", "Offset index", ValueKind::Status),
            column("bloomFilter", "Bloom filter", ValueKind::Status),
            column("chunk", "Column Chunk", ValueKind::Link),
        ],
        offset: Some(window.offset as u64),
        total: Some(window.total as u64),
        rows,
        more: bounded_operation(more),
        previous: bounded_operation(previous),
        tool: None,
        icon: Some(icon::ROW_GROUP.into()),
        tone: None,
        provenance: None,
    }
}

/// What a leaf's statistics leave unstated, as warnings of its field page.
fn leaf_statistics_warnings(leaf: &LeafColumnStorage) -> Vec<String> {
    let mut warnings = Vec::new();
    if leaf.null_count.is_none() {
        warnings.push(format!(
            "{} of {} Column Chunks report no null count, so this column's Nulls read as absent.",
            leaf.chunks - leaf.null_count_chunks,
            leaf.chunks
        ));
    }
    if leaf.min_max_chunks < leaf.chunks {
        warnings.push(format!(
            "{} of {} Column Chunks report no minimum and maximum.",
            leaf.chunks - leaf.min_max_chunks,
            leaf.chunks
        ));
    }
    warnings
}

/// The Schema field page `parquet.schema {fieldPath}` projects, with one
/// window of a leaf's Row Groups (`offset`, `limit` page it): the field's
/// storage as a metric strip, its declaration, a storage summary, and for a
/// leaf its Column Chunk in every Row Group of the window, for a group its
/// Members (the subtree, as the Schema page lists it); then its rows.
/// `chunks` returns the window of a leaf's Column Chunks by its column
/// ordinal, from the retained arena; nothing here reads the source.
pub(crate) fn schema_field_page(
    overview: &ParquetOverview,
    storage: &[LeafColumnStorage],
    field_path: &str,
    chunks: impl FnOnce(usize) -> Option<LeafChunkWindow>,
) -> Option<Page> {
    let (segments, field) = find_field(&overview.schema, field_path)?;
    let descriptor = schema_field_descriptor(&segments)?;
    let nodes = schema_nodes(&overview.schema);
    let node = nodes.iter().find(|node| std::ptr::eq(node.field, field))?;
    let (storage, mismatch) = matched_storage(&overview.schema, storage);
    let rolled = stored(storage, &node.leaves);
    let joined = segments.join(".");
    let mut blocks = vec![
        field_metrics(node, rolled.as_ref()),
        properties(
            "Declaration",
            icon::SCHEMA,
            declaration_rows(node, &joined, storage),
        ),
        properties(
            "Storage summary",
            icon::COLUMN_CHUNK,
            storage_summary_rows(node, rolled.as_ref()),
        ),
    ];
    let mut notes = Vec::new();
    if node.is_group() {
        let members = &nodes[node.index + 1..=node.index + node.descendants];
        let rows = schema_rows(members, node.depth, storage);
        if rows.len() < members.len() {
            notes.push(format!(
                "The Members table lists the first {} of {} fields below this group; the Outline lists every field.",
                rows.len(),
                members.len()
            ));
        }
        blocks.push(schema_tree_table("Members", rows, members.len()));
        notes.extend(statistics_warnings(
            storage.get(node.leaves.clone()).unwrap_or_default(),
        ));
    } else {
        let window = chunks(node.leaves.start)?;
        blocks.push(storage_table(&joined, node.leaves.start, &window));
        if let Some(leaf) = storage.get(node.leaves.start) {
            notes.extend(leaf_statistics_warnings(leaf));
        }
    }
    notes.extend(mismatch);
    if !notes.is_empty() {
        blocks.push(Block::Warnings {
            items: notes,
            tool: None,
            icon: None,
            scope: None,
            tone: None,
            provenance: None,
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

/// A Row Group's declared sort order as the footer's `sorting_columns` state
/// it: each key's column, direction and null placement, which the Workbench
/// draws as marks. A writer that declares no order reads as absent, and an
/// order longer than a sort order holds is stated as its text.
fn sort_order(sorting: Option<&[SortingKey]>) -> Value {
    let direction = |key: &SortingKey| {
        if key.descending {
            SortDirection::Descending
        } else {
            SortDirection::Ascending
        }
    };
    let nulls = |key: &SortingKey| {
        if key.nulls_first {
            NullPlacement::First
        } else {
            NullPlacement::Last
        }
    };
    match sorting {
        None => Value::absent("not reported"),
        Some([]) => Value::absent("declares no keys"),
        Some(keys) if keys.len() > MAX_SORT_KEYS => text(
            &keys
                .iter()
                .map(|key| {
                    format!(
                        "{} {} NULLS {}",
                        key.column,
                        if key.descending { "DESC" } else { "ASC" },
                        if key.nulls_first { "FIRST" } else { "LAST" },
                    )
                })
                .collect::<Vec<_>>()
                .join(", "),
        ),
        Some(keys) => Value::sort_order(
            keys.iter()
                .map(|key| {
                    SortKey::new(label_of(&key.column), direction(key)).with_nulls(nulls(key))
                })
                .collect(),
        ),
    }
}

/// A coverage that is zero states that the structure is absent, rather
/// than drawing an empty bar.
fn coverage_text(fraction: f64) -> Value {
    if fraction > 0.0 {
        coverage(fraction)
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
                coverage(group.index_coverage),
                coverage_text(group.bloom_coverage),
                sort_order(group.sorting.as_deref()),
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
        breadcrumbs: vec![crumb("Row Groups", icon::ROW_GROUP)],
        tags: Vec::new(),
        blocks: vec![
            // The file's totals are this listing's denominators.
            file_metrics(overview, false),
            Block::Table {
                groups: Some(vec![
                    compound("Row Group", [part("ordinal"), part("rows").after("rows")]),
                    stored_group([part("ratio")]),
                    compound("File offset", [part("offset")]),
                    compound(
                        "Indexes",
                        [part("index").before("page"), part("bloom").before("bloom")],
                    ),
                    compound("Sorting", [part("sorting")]),
                ]),
                title: Some("Row Groups".into()),
                columns: vec![
                    toned(
                        "ordinal",
                        "Row Group",
                        ValueKind::Link,
                        ColumnTone::RowGroup,
                    ),
                    column("rows", "Rows", ValueKind::Number),
                    column("compressed", "Compressed", ValueKind::Bytes),
                    column("uncompressed", "Uncompressed", ValueKind::Bytes),
                    column("ratio", "Ratio", ValueKind::CompressionRatio),
                    column("offset", "File offset", ValueKind::Bytes),
                    column("index", "Page indexes", ValueKind::Coverage),
                    column("bloom", "Bloom filters", ValueKind::Coverage),
                    column("sorting", "Sorting", ValueKind::SortOrder),
                ],
                offset: Some(page.offset as u64),
                total: Some(page.total as u64),
                rows,
                more,
                previous,
                tool: None,
                icon: Some(icon::ROW_GROUP.into()),
                tone: None,
                provenance: None,
            },
        ],
        load: None,
        detail: None,
        kind: Some(kind::ROW_GROUPS.into()),
        actions: Vec::new(),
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

/// A level's Physical layout: its stored bytes as a part of the bytes they
/// encode, the ratio between them, then `trailing`, in the file's tone as
/// the data file's layout.
fn layout_facts(
    compressed: u64,
    uncompressed: u64,
    leading: Vec<KeyValueRow>,
    trailing: Vec<KeyValueRow>,
) -> Block {
    let [stored, encoded] = stored_and_encoded(compressed, uncompressed);
    let mut rows = leading;
    rows.extend([
        stored,
        encoded,
        key("Compression ratio", ratio(uncompressed, compressed)),
    ]);
    rows.extend(trailing);
    properties("Physical layout", icon::DATA_FILE, rows).with_tone(BlockTone::File)
}

fn row_group_facts(group: &RowGroup) -> Vec<Block> {
    vec![
        properties(
            "Structure",
            icon::ROW_GROUP,
            vec![
                key("Rows", count(group.rows)).lead(),
                key("Columns", count(group.columns)),
                key("Sorting", sort_order(group.sorting.as_deref())),
            ],
        ),
        layout_facts(
            group.compressed_bytes,
            group.uncompressed_bytes,
            Vec::new(),
            vec![
                key("Total byte size", Value::bytes(group.total_byte_size)).trace(),
                key("File offset", Value::bytes(group.offset)).trace(),
            ],
        ),
        properties(
            "Auxiliary structures",
            icon::SCHEMA,
            vec![
                key("Page index coverage", coverage(group.index_coverage)).lead(),
                key("Bloom filter coverage", coverage(group.bloom_coverage)),
            ],
        ),
    ]
}

/// A Column Chunk statistic as the writer recorded it, a literal shown
/// verbatim.
fn statistic(value: &str) -> Value {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == "—" {
        Value::absent("not reported")
    } else {
        Value::code(text_of(value))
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
                // The stored type flows into the type it means.
                Value::joined(
                    vec![
                        physical_type(&chunk.physical_type, chunk.physical_type_family),
                        logical_type(&chunk.logical_type, chunk.logical_type_family),
                    ],
                    ListJoint::Flow,
                ),
                count(chunk.values),
                codec_value(&chunk.codec),
                Value::bytes(chunk.compressed_bytes),
                Value::bytes(chunk.uncompressed_bytes),
                ratio(chunk.uncompressed_bytes, chunk.compressed_bytes),
                statistic(&chunk.min),
                statistic(&chunk.max),
                availability(chunk.column_index),
                byte_count(chunk.data_offset),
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
        groups: Some(vec![
            compound(
                "Column",
                [
                    part("path"),
                    part("ordinal").before("#"),
                    part("values").after("values"),
                    part("type"),
                ],
            ),
            stored_group([part("ratio"), part("codec")]),
            compound(
                "Range",
                [part("min").before("min"), part("max").before("max")],
            ),
            compound(
                "Index",
                [part("index"), part("dataOffset").before("data at")],
            ),
        ]),
        title: Some("Column Chunks".into()),
        columns: vec![
            toned(
                "ordinal",
                "Column",
                ValueKind::Number,
                ColumnTone::ColumnChunk,
            ),
            column("path", "Column path", ValueKind::Link),
            column("type", "Physical → Logical", ValueKind::List),
            column("values", "Values", ValueKind::Number),
            column("codec", "Codec", ValueKind::Text),
            column("compressed", "Compressed", ValueKind::Bytes),
            column("uncompressed", "Uncompressed", ValueKind::Bytes),
            column("ratio", "Ratio", ValueKind::CompressionRatio),
            column("min", "Minimum", ValueKind::Code),
            column("max", "Maximum", ValueKind::Code),
            column("index", "Column index", ValueKind::Status),
            column("dataOffset", "Data offset", ValueKind::Bytes),
        ],
        offset: Some(chunks.offset as u64),
        total: Some(chunks.total as u64),
        rows,
        more,
        previous,
        tool: None,
        icon: Some(icon::COLUMN_CHUNK.into()),
        tone: None,
        provenance: None,
    });
    let scope = json!({ "kind": "rowGroup", "rowGroup": ordinal });
    blocks.push(preview_rows(
        "Logical rows of this Row Group",
        scope.clone(),
        None,
    ));
    Page {
        actions: vec![preview_action(scope)],
        ..described_page(row_group_descriptor(ordinal), blocks)
    }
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
    let identity = vec![
        key(
            "Physical type",
            physical_type(&chunk.physical_type, chunk.physical_type_family),
        ),
        key(
            "Logical type",
            logical_type(&chunk.logical_type, chunk.logical_type_family),
        )
        .lead(),
        key("Codec", codec_value(&chunk.codec)),
        // Every encoding in one row, each after its own mark.
        token_row("Encodings", &chunk.encodings, encoding_value),
    ];
    // The nulls are counted among the values.
    let nulls = match chunk.null_count {
        Some(nulls) => Value::count_of(nulls, chunk.values),
        None => Value::absent("not reported"),
    };
    vec![
        properties("Identity and encoding", icon::COLUMN_CHUNK, identity),
        properties(
            "Statistics and indexes",
            icon::RESULTS,
            vec![
                key("Values", count(chunk.values)).lead(),
                key("Nulls", nulls),
                key("Minimum", statistic(&chunk.min)),
                key("Maximum", statistic(&chunk.max)),
                key("Column index", availability(chunk.column_index)),
                key("Offset index", availability(chunk.offset_index)),
                key("Bloom filter", availability(chunk.bloom_filter)),
            ],
        ),
        layout_facts(
            chunk.compressed_bytes,
            chunk.uncompressed_bytes,
            Vec::new(),
            vec![key("Data offset", byte_count(chunk.data_offset)).trace()],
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
    facts("Location", icon::NAVIGATE, rows)
}

/// A Page's logical row range, a literal whose tooltip names the evidence
/// that established it. An empty Page has no last row to name, and a range
/// would claim one.
fn logical_range(page: &ParquetPage) -> Value {
    match (page.first_row_index, page.row_count) {
        (_, Some(0)) => Value::absent("0 rows"),
        (Some(first), Some(rows)) => Value::noted_code(
            format!("{first}–{}", first + rows - 1),
            row_range_source(page.row_range_source),
        ),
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
                    physical_page_descriptor(
                        row_group,
                        column_ordinal,
                        path,
                        page.ordinal,
                        page.kind,
                    ),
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
    // What reading this chunk's Page headers could not settle.
    blocks.extend(scoped_warnings(&pages.warnings, Some("Page metadata read")));
    blocks.push(Block::Table {
        groups: Some(vec![
            compound("Page", [part("ordinal"), part("kind")]),
            compound(
                "Encoding",
                [part("encoding"), part("dataOrdinal").before("data page")],
            ),
            compound("Rows", [part("rows"), part("values").after("values")]),
            TableColumnGroup::new(
                "Stored",
                [
                    part("compressed"),
                    part("uncompressed").before("of"),
                    part("header").before("header"),
                ],
            ),
            compound("File offset", [part("offset")]),
            compound("Preview", [part("preview")]),
        ]),
        title: Some("Physical Pages".into()),
        columns: vec![
            toned(
                "ordinal",
                "Physical Page",
                ValueKind::Link,
                ColumnTone::Page,
            ),
            column("kind", "Page kind", ValueKind::Text),
            column("dataOrdinal", "Data Page ordinal", ValueKind::Number),
            column("encoding", "Encoding", ValueKind::Text),
            column("rows", "Logical rows", ValueKind::Code),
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
        tone: None,
        provenance: None,
    });
    let scope = json!({ "kind": "columnChunk", "rowGroup": row_group, "column": column_ordinal });
    blocks.push(preview_rows(
        "Values of this Column Chunk",
        scope.clone(),
        None,
    ));
    Page {
        actions: vec![preview_action(scope)],
        ..described_page(
            column_chunk_descriptor(row_group, column_ordinal, path),
            blocks,
        )
    }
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
                page.kind,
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
        properties(
            "Page identity",
            icon::PAGE,
            vec![
                key("Column path", Value::path(text_of(path))).lead(),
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
        properties(
            "Physical layout",
            icon::DATA_FILE,
            vec![
                key("Header bytes", Value::bytes(page.header_bytes)),
                key(
                    "Compressed size",
                    Value::bytes_of(page.compressed_bytes, page.uncompressed_bytes),
                )
                .lead(),
                key(
                    "Uncompressed size",
                    Value::bytes_of(page.uncompressed_bytes, page.uncompressed_bytes),
                ),
                key(
                    "Compression ratio",
                    ratio(page.uncompressed_bytes, page.compressed_bytes),
                ),
                key("File offset", Value::bytes(page.offset)).trace(),
            ],
        )
        .with_tone(BlockTone::File),
        properties(
            "Row evidence",
            icon::RESULTS,
            vec![
                key("Values", optional_count(page.num_values, "not reported")).lead(),
                key("Rows", optional_count(page.num_rows, "not reported")),
                // The nulls are counted among the Page's values.
                key(
                    "Nulls",
                    match (page.num_nulls, page.num_values) {
                        (Some(nulls), Some(values)) => Value::count_of(nulls, values),
                        (nulls, _) => optional_count(nulls, "not reported"),
                    },
                ),
                key("Logical row range", logical_range(page)),
                key(
                    "Range source",
                    Value::text(row_range_source(page.row_range_source)),
                )
                .trace(),
            ],
        ),
        properties(
            "Inline data preview",
            icon::PREVIEW,
            vec![
                key(
                    "Preview",
                    if page.preview_available {
                        Value::status("Available", StatusTone::Positive)
                    } else {
                        Value::status("Unavailable", StatusTone::Neutral)
                    },
                )
                .lead(),
                key(
                    "Reason",
                    page.preview_unavailable_reason
                        .as_deref()
                        .map_or_else(|| Value::absent("not applicable"), text),
                ),
            ],
        ),
        facts(
            "Page detail",
            icon::INTROSPECT,
            vec![
                key(
                    "Introspect",
                    deferred(
                        "Introspect this Page (reads its header and a bounded payload sample)",
                        page_detail_descriptor(
                            row_group,
                            column_ordinal,
                            path,
                            page.ordinal,
                            page.kind,
                        ),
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
    let scope = json!({ "kind": "page", "rowGroup": row_group, "column": column_ordinal, "page": page.ordinal });
    // The Page's own reads, offered from its subject bar: its rows, when it
    // holds logical rows, and its Introspect.
    let mut actions = Vec::new();
    if page.preview_available {
        blocks.push(preview_rows(
            "Logical rows of this Page",
            scope.clone(),
            None,
        ));
        actions.push(preview_action(scope));
    }
    actions.push(Value::icon_link(
        "Introspect",
        LinkTarget::deferred(page_detail_descriptor(
            row_group,
            column_ordinal,
            path,
            page.ordinal,
            page.kind,
        )),
        icon::INTROSPECT,
    ));
    // The subject bar's eyebrow says what the page is about, a physical Page
    // (the descriptor's kind), and its tag which kind of Page, after its mark;
    // the kind as the eyebrow too printed it twice on one bar.
    Page {
        tags: vec![page_kind_value(page.kind)],
        actions,
        ..described_page(
            physical_page_descriptor(row_group, column_ordinal, path, page.ordinal, page.kind),
            blocks,
        )
    }
}

// ---------------------------------------------------------------------------
// Page detail
// ---------------------------------------------------------------------------

/// Stored bytes in hexadecimal within the document's bound, cut at a
/// whole byte.
fn bounded_hex(hex: &str) -> String {
    hex[..hex.len().min(MAX_BYTE_SAMPLE_HEX) & !1].to_owned()
}

/// The tone a codec-decoded payload section's bytes are drawn in: how the
/// values nest, which are present, the values, or their dictionary.
fn section_tone(kind: PagePayloadSectionKind) -> ByteTone {
    match kind {
        PagePayloadSectionKind::RepetitionLevels => ByteTone::Structure,
        PagePayloadSectionKind::DefinitionLevels => ByteTone::Presence,
        PagePayloadSectionKind::EncodedValues => ByteTone::Values,
        PagePayloadSectionKind::DictionaryValues => ByteTone::Dictionary,
    }
}

/// The payload sections over the first `length` stored bytes, when the
/// bytes are stored as they decode: each section's range inside the sample,
/// in order, and every retained byte no section claims as one unmapped
/// range, so the tints account for the whole sample.
fn payload_segments(detail: &ParquetPageDetail, length: u64) -> Vec<ByteSegment> {
    let mut sections = detail.layout.sections.iter().collect::<Vec<_>>();
    sections.sort_by_key(|section| section.decompressed_offset);
    let unmapped = |offset: u64, end: u64| ByteSegment {
        label: "Unmapped retained bytes".into(),
        offset,
        length: end - offset,
        tone: ByteTone::Opaque,
    };
    let mut segments = Vec::new();
    let mut cursor = 0;
    for section in sections {
        let start = section.decompressed_offset.clamp(cursor, length);
        let end = section
            .decompressed_offset
            .saturating_add(section.byte_length)
            .min(length);
        if start > cursor {
            segments.push(unmapped(cursor, start));
            cursor = start;
        }
        if end > start {
            segments.push(ByteSegment {
                label: section_kind(section.kind).into(),
                offset: start,
                length: end - start,
                tone: section_tone(section.kind),
            });
            cursor = end;
        }
    }
    if cursor < length {
        segments.push(unmapped(cursor, length));
    }
    // One range per section and one per gap between them stays within the
    // bound the four section kinds allow.
    segments.truncate(prisena_model::document::MAX_BYTE_SEGMENTS);
    segments
}

/// The Page's stored payload as the file holds it: its retained first bytes,
/// drawn byte by byte against the stored size. Stored as they decode, each
/// codec-decoded section is a range in its tone; compressed, the bytes are
/// one opaque range, since sections appear only after codec decoding.
fn stored_payload(detail: &ParquetPageDetail) -> Block {
    let storage = &detail.storage;
    let hex = bounded_hex(&storage.on_disk_prefix_hex);
    let length = (hex.len() / 2) as u64;
    let codec = label_of(&storage.codec);
    let (segments, note) = if storage.compression_applied {
        let segments = (length > 0)
            .then(|| ByteSegment {
                label: label_of(&format!("{codec}-compressed bytes")),
                offset: 0,
                length,
                tone: ByteTone::Opaque,
            })
            .into_iter()
            .collect();
        (
            segments,
            "Section boundaries appear only after codec decoding: see the Codec-decoded Page payload layout."
                .to_owned(),
        )
    } else {
        (
            payload_segments(detail, length),
            "Colors map stored bytes to the sections of the Codec-decoded Page payload layout."
                .to_owned(),
        )
    };
    let compressed = detail.header.compressed_bytes;
    Block::Bytes {
        title: Some("On-disk Page payload".into()),
        hex,
        total: (compressed >= length).then_some(compressed),
        segments,
        note: Some(note),
        tool: None,
        icon: Some(icon::PAGE_DATA.into()),
        // The source's own stored bytes, as they are.
        tone: Some(BlockTone::Data),
        provenance: Some(BlockProvenance::SourceArtifact),
    }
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
        key("File offset", Value::bytes(header.file_offset)).lead(),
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
        header_rows.push(key("Declared CRC", Value::code(crc.to_string())).trace());
    }
    let not_reported = |value: &Option<String>| {
        value
            .as_deref()
            .map_or_else(|| Value::absent("not reported"), encoding_value)
    };
    // The streams a physical value is decoded through, in order: the level
    // streams this column's levels need, the value stream, and the physical
    // type it decodes to.
    let mut provenance = Vec::new();
    if detail.max_repetition_level > 0 {
        provenance.push(key(
            "Repetition-level stream",
            not_reported(&header.repetition_level_encoding),
        ));
    }
    if detail.max_definition_level > 0 {
        provenance.push(
            key(
                "Definition-level stream",
                not_reported(&header.definition_level_encoding),
            )
            .with_detail("Definition levels decide whether an entry consumes a physical value."),
        );
    }
    provenance.push(
        key("Page value stream", not_reported(&header.value_encoding)).with_detail(
            "Defined entries consume the next value from this Page's single encoded value stream, in physical order.",
        ),
    );
    provenance.push(key(
        "Decoded value",
        physical_type(&detail.physical_type, detail.physical_type_family),
    ));

    let mut blocks = vec![
        location(row_group, Some((column_ordinal, path))),
        properties(
            "Page identity and levels",
            icon::PAGE,
            vec![
                key("Column path", Value::path(text_of(path))).lead(),
                key(
                    "Physical type",
                    physical_type(&detail.physical_type, detail.physical_type_family),
                ),
                key("Physical ordinal", count(ordinal)),
                key(
                    "Maximum repetition level",
                    count(detail.max_repetition_level.max(0) as u64),
                )
                .trace(),
                key(
                    "Maximum definition level",
                    count(detail.max_definition_level.max(0) as u64),
                )
                .trace(),
            ],
        ),
        properties("Page header", icon::PAGE_DATA, header_rows),
        properties(
            "Stored payload",
            icon::DATA_FILE,
            vec![
                key("Codec", codec_value(&storage.codec)).lead(),
                key("Compression applied", yes_no(storage.compression_applied)),
                key(
                    "Compression ratio",
                    storage.compression_ratio.map_or_else(
                        || Value::absent("nothing stored"),
                        |value| Value::compression_ratio((value * 100.0).round() / 100.0),
                    ),
                ),
                key("Sampled bytes", byte_count(storage.sampled_bytes)),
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
                )
                .trace(),
            ],
        )
        .with_tone(BlockTone::File),
        stored_payload(detail),
        Block::KeyValues {
            title: Some("Physical value provenance".into()),
            rows: provenance,
            layout: Some(KeyValuesLayout::Flow),
            tool: None,
            icon: Some(icon::EVIDENCE.into()),
            tone: None,
            provenance: None,
        },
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
                    Value::hex(
                        bounded_hex(&section.encoded_prefix_hex),
                        Some(section_tone(section.kind)),
                    )
                },
            ]
        })
        .collect::<Vec<_>>();
    blocks.push(Block::Table {
        groups: Some(vec![
            compound("Section", [part("section"), part("encoding")]),
            compound("Bytes", [part("length"), part("offset").before("at")]),
            compound("Encoded source prefix", [part("prefix")]),
        ]),
        title: Some("Codec-decoded Page payload layout".into()),
        columns: vec![
            toned(
                "section",
                "Payload section",
                ValueKind::Text,
                ColumnTone::Page,
            ),
            column("encoding", "Encoding", ValueKind::Text),
            toned(
                "offset",
                "Decompressed offset",
                ValueKind::Bytes,
                ColumnTone::Page,
            ),
            column("length", "Byte length", ValueKind::Bytes),
            toned(
                "prefix",
                "Encoded source prefix",
                ValueKind::Hex,
                ColumnTone::Encoded,
            ),
        ],
        offset: None,
        total: None,
        rows: sections,
        more: None,
        previous: None,
        tool: None,
        icon: Some(icon::PAGE.into()),
        tone: None,
        provenance: None,
    });
    match &detail.decoded_entries {
        PageDecodedEntries::Available {
            total,
            items,
            truncated,
            byte_limited,
        } => {
            let mut columns = vec![toned(
                "position",
                "Entry position",
                ValueKind::Number,
                ColumnTone::Page,
            )];
            if detail.max_repetition_level > 0 {
                columns.push(toned(
                    "repetition",
                    "Repetition level",
                    ValueKind::Number,
                    ColumnTone::Metadata,
                ));
            }
            if detail.max_definition_level > 0 {
                columns.push(toned(
                    "definition",
                    "Definition level",
                    ValueKind::Number,
                    ColumnTone::Metadata,
                ));
            }
            columns.push(toned(
                "ordinal",
                "Physical value ordinal",
                ValueKind::Number,
                ColumnTone::Metadata,
            ));
            columns.push(toned(
                "value",
                "Decoded physical value",
                ValueKind::List,
                ColumnTone::Derived,
            ));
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
                        // The decoded literal, and a warning when its display
                        // was cut.
                        row.push(match entry.decoded_physical_value.as_deref() {
                            None => Value::absent("not reported"),
                            Some(decoded) if entry.display_truncated => Value::list(vec![
                                Value::code(text_of(decoded)),
                                Value::status("Value truncated", StatusTone::Warning),
                            ]),
                            Some(decoded) => Value::list(vec![Value::code(text_of(decoded))]),
                        });
                    } else {
                        row.push(Value::absent("no physical value at this definition level"));
                        row.push(Value::absent("no physical value at this definition level"));
                    }
                    row
                })
                .collect::<Vec<_>>();
            // What the capture retained, and a warning for each bound it
            // reached, as the Preview Tool states a window's capture.
            let limits = [
                (*truncated, "Entry limit reached"),
                (*byte_limited, "Byte limit reached"),
            ]
            .into_iter()
            .filter(|(reached, _)| *reached)
            .map(|(_, label)| Value::status(label, StatusTone::Warning))
            .collect::<Vec<_>>();
            let mut entry_rows =
                vec![key("Retained", Value::count_of(items.len() as u64, *total)).lead()];
            if !limits.is_empty() {
                entry_rows.push(key("Capture", Value::list(limits)));
            }
            entry_rows.push(key(
                "Physical value ordinals",
                Value::text("Count present decoded values in this Page; they are not Dictionary indexes, logical rows or byte offsets."),
            ));
            blocks.push(Block::KeyValues {
                title: Some("Decoded entries".into()),
                rows: entry_rows,
                tool: Some(BlockTool::Physical),
                layout: None,
                icon: Some(icon::EVIDENCE.into()),
                tone: None,
                provenance: None,
            });
            blocks.push(Block::Table {
                groups: None,
                title: Some("Decoded physical entries".into()),
                columns,
                offset: None,
                total: Some((*total).max(items.len() as u64)),
                rows,
                more: None,
                previous: None,
                tool: Some(BlockTool::Physical),
                icon: Some(icon::PAGE_DATA.into()),
                tone: None,
                provenance: None,
            });
        }
        PageDecodedEntries::Unavailable { code, message } => {
            blocks.push(Block::KeyValues {
                title: Some("Decoded physical entries".into()),
                // A Page that holds no entries to decode is not at fault, so
                // its status reads neutral; only a bound it reached warns.
                rows: vec![
                    key("Status", Value::status("Unavailable", StatusTone::Neutral)).lead(),
                    key("Reason", text(message)),
                    key("Code", Value::code(*code)).trace(),
                ],
                tool: Some(BlockTool::Physical),
                layout: None,
                icon: Some(icon::PAGE_DATA.into()),
                tone: None,
                provenance: None,
            });
        }
    }
    // What the Introspect read could not settle is the page's boundary.
    blocks.extend(scoped_warnings(&detail.warnings, Some("Page Introspect")));
    Page {
        tags: vec![page_kind_value(header.kind)],
        ..described_page(
            page_detail_descriptor(row_group, column_ordinal, path, ordinal, header.kind),
            blocks,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use prisena_model::OpenBudgetPolicy;
    use prisena_model::document::{DocumentOutlineResultV1, DocumentPageResultV1, TreeNode};
    use prisena_parquet::{
        ParquetSubject, get_column_chunks, get_parquet_pages, get_row_groups,
        inspect_parquet_file_with_policy, inspect_parquet_page_detail, leaf_column_storage,
        parquet_arrow_schema,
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

    fn labels(crumbs: &[Breadcrumb]) -> Vec<&str> {
        crumbs.iter().map(|crumb| crumb.label.as_str()).collect()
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
                Block::TreeTable { rows, .. } => {
                    for row in rows {
                        row.cells.iter().for_each(|value| visit(value, &mut found));
                        if let (Some(link), Some(Value::Text { value, .. })) =
                            (&row.link, row.cells.first())
                        {
                            found.push((value.clone(), link.clone()));
                        }
                    }
                }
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
        // The file's own facts are the Properties Tool's (ADR-0156,
        // ADR-0158), and the landing page says what it is about.
        assert_eq!(landing.kind.as_deref(), Some("Parquet file"));
        assert_eq!(
            properties_of(landing),
            [
                "Source",
                "Format",
                "Storage",
                "Encoding and indexes",
                "Open account",
                "Open Attempt"
            ]
        );
        // The Schema and Row Groups pages list and picture the file rather than
        // state a subject of their own, so the Tool states the file's there.
        assert!(
            document.pages[1..]
                .iter()
                .all(|page| properties_of(page).is_empty())
        );
    }

    /// The titles (a caveat's scope) of the blocks a page leaves to the
    /// Properties Tool, in order.
    fn properties_of(page: &Page) -> Vec<String> {
        page.blocks
            .iter()
            .filter(|block| block.tool() == BlockTool::Properties)
            .filter_map(|block| match block {
                Block::KeyValues { title, .. } => title.clone(),
                Block::Warnings { scope, .. } => scope.clone(),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn every_level_leaves_its_own_facts_to_the_properties_tool() {
        // ADR-0158: a page's facts about its subject are the Properties
        // Tool's; its figures, listings, pictures, rows and pointers stay.
        let (subject, overview) = demo();
        let groups = get_row_groups(&subject, 0, 100).unwrap();
        let chunks = get_column_chunks(&subject, 0, 0, 100).unwrap();
        let row_group = whole(row_group_page(&groups.items[0], &chunks));
        assert_eq!(
            properties_of(&row_group),
            ["Structure", "Physical layout", "Auxiliary structures"]
        );

        let chunk = &chunks.items[0];
        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let column_chunk = whole(column_chunk_page(chunk, &pages));
        assert_eq!(
            properties_of(&column_chunk),
            [
                "Identity and encoding",
                "Statistics and indexes",
                "Physical layout"
            ]
        );

        let data = pages
            .items
            .iter()
            .find(|page| page.preview_available)
            .unwrap();
        let physical = whole(physical_page_page(chunk, data));
        assert_eq!(
            properties_of(&physical),
            [
                "Page identity",
                "Physical layout",
                "Row evidence",
                "Inline data preview"
            ]
        );
        let detail = whole(page_detail_page(
            &inspect_parquet_page_detail(&subject, 0, 0, data.ordinal).unwrap(),
        ));
        assert_eq!(
            properties_of(&detail),
            ["Page identity and levels", "Page header", "Stored payload"]
        );

        assert_eq!(
            properties_of(&field_page(&subject, &overview, "vendor_id")),
            ["Declaration", "Storage summary"]
        );

        // Where the subject sits stays with the page, as its way up, and so
        // does the way into a Page's Introspect.
        for page in [&column_chunk, &physical, &detail] {
            let location = page
                .blocks
                .iter()
                .find(|block| block.icon() == Some(icon::NAVIGATE))
                .unwrap();
            assert_eq!(location.tool(), BlockTool::None);
        }
        let introspect = physical
            .blocks
            .iter()
            .find(|block| block.icon() == Some(icon::INTROSPECT))
            .unwrap();
        assert_eq!(introspect.tool(), BlockTool::None);
    }

    /// The page's one tree-table: its columns and rows.
    fn tree_table_of(page: &Page) -> (&[TableColumn], &[TreeTableRow], Option<u64>) {
        page.blocks
            .iter()
            .find_map(|block| match block {
                Block::TreeTable {
                    columns,
                    rows,
                    total,
                    ..
                } => Some((columns.as_slice(), rows.as_slice(), *total)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{} holds a tree-table", page.id))
    }

    /// One row's cell under the column `id`.
    fn cell<'a>(columns: &[TableColumn], row: &'a TreeTableRow, id: &str) -> &'a Value {
        let position = columns
            .iter()
            .position(|column| column.id == id)
            .unwrap_or_else(|| panic!("no column {id}"));
        &row.cells[position]
    }

    /// The page's metric strip, as (label, value, detail parts) rows.
    fn strip(page: &Page) -> &[KeyValueRow] {
        page.blocks
            .iter()
            .find_map(|block| match block {
                Block::KeyValues {
                    rows,
                    layout: Some(KeyValuesLayout::Metrics),
                    ..
                } => Some(rows.as_slice()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{} opens with a metric strip", page.id))
    }

    fn fact<'a>(page: &'a Page, title: &str, label: &str) -> &'a Value {
        page.blocks
            .iter()
            .find_map(|block| match block {
                Block::KeyValues {
                    title: Some(named),
                    rows,
                    layout: None,
                    ..
                } if named == title => rows.iter().find(|row| row.label == label),
                _ => None,
            })
            .map(|row| &row.value)
            .unwrap_or_else(|| panic!("{} states {title} / {label}", page.id))
    }

    fn warnings_of(page: &Page) -> Vec<&str> {
        page.blocks
            .iter()
            .filter_map(|block| match block {
                Block::Warnings { items, .. } => Some(items),
                _ => None,
            })
            .flatten()
            .map(String::as_str)
            .collect()
    }

    /// The retained Column Chunks of one leaf, one window of Row Groups, as
    /// the adapter reads them for a field page.
    fn chunk_window(
        subject: &ParquetSubject,
        total: usize,
        offset: usize,
        limit: usize,
    ) -> impl FnOnce(usize) -> Option<LeafChunkWindow> + '_ {
        move |column| {
            let start = offset.min(total);
            let end = (start + limit).min(total);
            Some(LeafChunkWindow {
                offset: start,
                limit,
                total,
                items: (start..end)
                    .map(|row_group| {
                        get_column_chunks(subject, row_group, column, 1)
                            .unwrap()
                            .items
                            .remove(0)
                    })
                    .collect(),
            })
        }
    }

    fn field_page(subject: &ParquetSubject, overview: &ParquetOverview, path: &str) -> Page {
        let storage = leaf_column_storage(subject);
        whole(
            schema_field_page(
                overview,
                &storage,
                path,
                chunk_window(subject, overview.row_group_count, 0, WINDOW_ROWS),
            )
            .unwrap_or_else(|| panic!("{path} has a field page")),
        )
    }

    /// Every Column Chunk of one leaf column, across all Row Groups.
    fn chunks_of(
        subject: &ParquetSubject,
        overview: &ParquetOverview,
        column: usize,
    ) -> Vec<ColumnChunk> {
        (0..overview.row_group_count)
            .map(|row_group| {
                get_column_chunks(subject, row_group, column, 1)
                    .unwrap()
                    .items
                    .remove(0)
            })
            .collect()
    }

    #[test]
    fn the_schema_page_is_a_column_catalog_of_every_schema_node() {
        let (subject, overview) = demo();
        let storage = leaf_column_storage(&subject);
        let page = whole(schema_page(&overview, &storage));
        let nodes = schema_nodes(&overview.schema);

        // The strip: the schema's shape, then what its leaves store.
        let tiles = strip(&page);
        assert_eq!(
            tiles
                .iter()
                .map(|row| row.label.as_str())
                .collect::<Vec<_>>(),
            [
                "Top-level fields",
                "Leaf columns",
                "Nested groups",
                "Maximum depth",
                "Stored"
            ]
        );
        let compressed = storage
            .iter()
            .map(|leaf| leaf.compressed_bytes)
            .sum::<u64>();
        let uncompressed = storage
            .iter()
            .map(|leaf| leaf.uncompressed_bytes)
            .sum::<u64>();
        assert_eq!(tiles[1].value, Value::count(15));
        assert_eq!(tiles[4].value, Value::bytes(compressed));
        assert_eq!(
            tiles[4].detail_parts,
            compressed_detail(uncompressed, compressed)
        );
        assert_eq!(tiles[4].icon.as_deref(), Some(icon::DATA_FILE));

        // One row per schema node, in tree order, with the catalog's columns.
        let (columns, rows, total) = tree_table_of(&page);
        assert_eq!(
            columns
                .iter()
                .map(|column| column.id.as_str())
                .collect::<Vec<_>>(),
            [
                "field",
                "logical",
                "physical",
                "repetition",
                "fieldId",
                "levels",
                "column",
                "codec",
                "encodings",
                "compressed",
                "uncompressed",
                "ratio",
                "values",
                "nulls",
                "rowGroups",
                "columnIndex",
                "offsetIndex",
                "bloomFilter",
            ]
        );
        assert_eq!(rows.len(), nodes.len());
        assert_eq!(rows.len(), 19);
        assert_eq!(total, None);
        let Some(Block::TreeTable {
            expanded,
            filterable,
            ..
        }) = page
            .blocks
            .iter()
            .find(|block| matches!(block, Block::TreeTable { .. }))
        else {
            unreachable!()
        };
        assert_eq!((*expanded, *filterable), (TreeTableExpansion::All {}, true));

        for (row, node) in rows.iter().zip(&nodes) {
            assert_eq!(row.id, schema_row_id(node.index));
            assert_eq!(usize::from(row.depth), node.depth);
            assert_eq!(row.parent_id, node.parent.map(schema_row_id));
            assert_eq!(row.icon.as_deref(), repetition_icon(&node.field.repetition));
            let Some(LinkTarget::DeferredPage { page: field }) = &row.link else {
                panic!("{} opens its field page", node.field.name);
            };
            assert_eq!(field.id, schema_field_page_id(&node.segments.join(".")));
            assert_eq!(
                cell(columns, row, "field"),
                &Value::marked(
                    node.field.name.clone(),
                    if node.is_group() {
                        GROUP_MARK
                    } else {
                        LEAF_MARK
                    }
                )
            );
            if node.is_group() {
                // A group rolls up its leaves.
                let leaves = &storage[node.leaves.clone()];
                assert_eq!(
                    cell(columns, row, "compressed"),
                    &Value::bytes(leaves.iter().map(|leaf| leaf.compressed_bytes).sum())
                );
                assert_eq!(
                    cell(columns, row, "values"),
                    &Value::count(leaves.iter().map(|leaf| leaf.values).sum())
                );
                assert_eq!(
                    cell(columns, row, "rowGroups"),
                    &Value::count(overview.row_group_count as u64)
                );
                assert_eq!(cell(columns, row, "levels"), &Value::absent("group"));
                continue;
            }
            // A leaf states the sums of its Column Chunks across the Row Groups.
            let chunks = chunks_of(&subject, &overview, node.leaves.start);
            let sum = |read: fn(&ColumnChunk) -> u64| chunks.iter().map(read).sum::<u64>();
            assert_eq!(
                cell(columns, row, "compressed"),
                &Value::bytes(sum(|chunk| chunk.compressed_bytes))
            );
            assert_eq!(
                cell(columns, row, "uncompressed"),
                &Value::bytes(sum(|chunk| chunk.uncompressed_bytes))
            );
            assert_eq!(
                cell(columns, row, "values"),
                &Value::count(sum(|chunk| chunk.values))
            );
            assert_eq!(
                cell(columns, row, "nulls"),
                &Value::count(sum(|chunk| chunk.null_count.unwrap()))
            );
            assert_eq!(
                cell(columns, row, "rowGroups"),
                &Value::count(overview.row_group_count as u64)
            );
            assert_eq!(
                cell(columns, row, "column"),
                &Value::text(format!("#{}", node.leaves.start))
            );
            assert_eq!(
                cell(columns, row, "codec"),
                &codec_value("ZSTD(ZstdLevel(1))")
            );
            let Value::List { items, .. } = cell(columns, row, "encodings") else {
                panic!("a leaf lists its encodings");
            };
            assert!(items.iter().all(|item| matches!(item, Value::Text { mark: Some(mark), .. } if mark.starts_with("storage.value-encoding."))));
        }
        let row = |path: &str| {
            let node = nodes
                .iter()
                .find(|node| node.segments.join(".") == path)
                .unwrap();
            &rows[node.index]
        };
        assert_eq!(
            cell(columns, row("pickup_location.borough"), "levels"),
            &Value::text("1 / 0")
        );
        assert_eq!(
            cell(columns, row("vendor_id"), "levels"),
            &Value::text("0 / 0")
        );
        assert_eq!(
            cell(columns, row("route_segments.list.element"), "levels"),
            &Value::text("3 / 1")
        );
        assert_eq!(
            cell(columns, row("pickup_location"), "column"),
            &Value::text("#9–#10")
        );
        assert_eq!(
            cell(columns, row("vendor_id"), "fieldId"),
            &Value::number(1)
        );
        assert_eq!(
            cell(columns, row("vendor_id"), "bloomFilter"),
            &Value::text("All")
        );
        assert_eq!(
            cell(columns, row("vendor_id"), "offsetIndex"),
            &Value::text("All")
        );
        assert_eq!(
            cell(columns, row("route_segments"), "physical"),
            &Value::data_type(
                "GROUP",
                prisena_model::DataTypeFamily::Nested,
                TypeLayer::Physical
            )
        );

        // Every row opens its field page, and the Outline still lists them.
        let location = find_field(&overview.schema, "pickup_location.borough").unwrap();
        assert_eq!(location.0, ["pickup_location", "borough"]);
        let (fields, more) = schema_outline(&overview, None, 0, 2).unwrap();
        DocumentOutlineResultV1::new(fields.clone(), more.clone())
            .validate()
            .unwrap();
        assert_eq!(fields.len(), 2);
        assert!(more.is_some());
        let (children, _) = schema_outline(&overview, Some("pickup_location"), 0, 100).unwrap();
        assert!(children.iter().any(
            |node| node.deferred_page.as_ref().map(|page| page.id.as_str())
                == Some(schema_field_page_id("pickup_location.borough").as_str())
        ));
        assert!(schema_outline(&overview, Some("missing"), 0, 1).is_none());

        // A path longer than a request fits is still listed, without a page.
        let long = "x".repeat(MAX_REQUEST_BYTES);
        assert!(schema_field_descriptor(&[long.as_str()]).is_none());
        let deep = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];
        let crumbs = schema_field_descriptor(&deep).unwrap().breadcrumbs;
        assert_eq!(crumbs.len(), MAX_BREADCRUMBS);
        assert_eq!(labels(&crumbs[..3]), ["Schema", "a", "…"]);
        assert_eq!(crumbs.last().unwrap().label, "j");
        // Every crumb, the elided levels included, is a level of the schema.
        assert!(
            crumbs
                .iter()
                .all(|crumb| crumb.icon.as_deref() == Some(icon::SCHEMA))
        );
    }

    #[test]
    fn missing_statistics_read_as_absent_and_disagreeing_codecs_as_mixed() {
        let (subject, overview) = demo();
        let mut storage = leaf_column_storage(&subject);
        // vendor_id's chunks stop reporting nulls and bounds; trip_distance's
        // Row Groups disagree on the codec; payment.type loses its nulls.
        let chunks = storage[0].chunks;
        storage[0].null_count = None;
        storage[0].null_count_chunks = chunks - 1;
        storage[0].min_max_chunks = chunks - 2;
        storage[4].codecs = vec!["SNAPPY".into(), "ZSTD(ZstdLevel(1))".into()];
        storage[7].null_count = None;
        let page = whole(schema_page(&overview, &storage));
        let (columns, rows, _) = tree_table_of(&page);
        let nodes = schema_nodes(&overview.schema);
        let row = |path: &str| {
            &rows[nodes
                .iter()
                .position(|node| node.segments.join(".") == path)
                .unwrap()]
        };
        assert_eq!(
            cell(columns, row("vendor_id"), "nulls"),
            &Value::absent("not reported by every Column Chunk")
        );
        assert_eq!(
            cell(columns, row("trip_distance"), "codec"),
            &Value::text("mixed")
        );
        // A group whose leaf does not report its nulls states none.
        assert_eq!(
            cell(columns, row("payment"), "nulls"),
            &Value::absent("not reported by every Column Chunk")
        );
        assert_ne!(
            cell(columns, row("payment.tip_amount"), "nulls").kind(),
            None
        );
        let warnings = warnings_of(&page);
        assert!(warnings.contains(
            &"2 of 15 leaf columns have Column Chunks whose statistics report no null count, so their Nulls read as absent."
        ));
        assert!(warnings.iter().any(|warning| warning.starts_with(
            "1 of 15 leaf columns have Column Chunks whose statistics report no minimum"
        )));

        // The field page says the same, and states the mix row by row.
        let leaf = whole(
            schema_field_page(
                &overview,
                &storage,
                "vendor_id",
                chunk_window(&subject, overview.row_group_count, 0, WINDOW_ROWS),
            )
            .unwrap(),
        );
        let nulls = strip(&leaf)
            .iter()
            .find(|row| row.label == "Nulls")
            .unwrap();
        assert_eq!(nulls.value, Value::absent("not reported"));
        assert_eq!(
            nulls.detail.as_deref(),
            Some(
                format!(
                    "{} of {chunks} Column Chunks report a null count",
                    chunks - 1
                )
                .as_str()
            )
        );
        assert!(warnings_of(&leaf).contains(
            &format!("1 of {chunks} Column Chunks report no null count, so this column's Nulls read as absent.").as_str()
        ));
        let mixed = whole(
            schema_field_page(
                &overview,
                &storage,
                "trip_distance",
                chunk_window(&subject, overview.row_group_count, 0, WINDOW_ROWS),
            )
            .unwrap(),
        );
        // Every codec in one row, each after its own mark.
        assert_eq!(
            fact(&mixed, "Storage summary", "Codec"),
            &Value::list(vec![
                codec_value("SNAPPY"),
                codec_value("ZSTD(ZstdLevel(1))")
            ])
        );
    }

    #[test]
    fn a_file_written_without_statistics_states_no_nulls() {
        use datafusion::arrow::array::{Int64Array, RecordBatch};
        use datafusion::arrow::datatypes::{DataType, Field, Schema};
        use datafusion::parquet::arrow::ArrowWriter;
        use datafusion::parquet::file::properties::{EnabledStatistics, WriterProperties};
        let directory = std::env::temp_dir().join(format!(
            "prisena-schema-statistics-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("no-statistics.parquet");
        let schema = std::sync::Arc::new(Schema::new(vec![Field::new("n", DataType::Int64, true)]));
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![std::sync::Arc::new(Int64Array::from(vec![
                Some(1),
                None,
                Some(3),
            ]))],
        )
        .unwrap();
        let properties = WriterProperties::builder()
            .set_statistics_enabled(EnabledStatistics::None)
            .set_max_row_group_row_count(Some(2))
            .build();
        let mut writer = ArrowWriter::try_new(
            std::fs::File::create(&path).unwrap(),
            schema,
            Some(properties),
        )
        .unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
        let (subject, overview) =
            inspect_parquet_file_with_policy(&path, 0, &OpenBudgetPolicy::default().parquet)
                .unwrap();
        let storage = leaf_column_storage(&subject);
        assert_eq!(storage[0].null_count, None);
        let page = whole(schema_page(&overview, &storage));
        let (columns, rows, _) = tree_table_of(&page);
        assert_eq!(
            cell(columns, &rows[0], "nulls"),
            &Value::absent("not reported by every Column Chunk")
        );
        assert_eq!(cell(columns, &rows[0], "rowGroups"), &Value::count(2));
        assert!(warnings_of(&page).iter().any(|warning| warning.starts_with(
            "1 of 1 leaf columns have Column Chunks whose statistics report no null count"
        )));
        let field = whole(
            schema_field_page(
                &overview,
                &storage,
                "n",
                chunk_window(&subject, overview.row_group_count, 0, WINDOW_ROWS),
            )
            .unwrap(),
        );
        let Some(Block::Table { rows, .. }) = field
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Table { .. }))
        else {
            panic!("a leaf's field page lists its Column Chunks");
        };
        assert!(
            rows.iter()
                .all(|row| row[5] == Value::absent("not reported"))
        );
        assert!(
            rows.iter()
                .all(|row| row[8] == Value::absent("not reported"))
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_leaf_field_page_states_its_column_chunk_in_every_row_group() {
        let (subject, overview) = demo();
        let storage = leaf_column_storage(&subject);
        let path = "pickup_location.borough";
        let page = field_page(&subject, &overview, path);
        assert_eq!(page.id, schema_field_page_id(path));
        assert_eq!(
            labels(&page.breadcrumbs),
            ["Schema", "pickup_location", "borough"]
        );
        let borough = &storage[10];
        assert_eq!(borough.path, path);
        let tiles = strip(&page);
        assert_eq!(
            tiles
                .iter()
                .map(|row| row.label.as_str())
                .collect::<Vec<_>>(),
            ["Compressed", "Values", "Nulls", "Row Groups"]
        );
        assert_eq!(tiles[0].value, Value::bytes(borough.compressed_bytes));
        assert_eq!(
            tiles[0].detail_parts,
            compressed_detail(borough.uncompressed_bytes, borough.compressed_bytes)
        );
        assert_eq!(tiles[1].value, Value::count(borough.values));
        assert_eq!(tiles[2].value, Value::count(borough.null_count.unwrap()));
        assert!(
            matches!(tiles[2].detail_parts.as_slice(), [DetailPart::Number { .. }, DetailPart::Text { value }] if value == "% of values")
        );
        assert_eq!(tiles[3].value, Value::count(12));
        assert_eq!(fact(&page, "Declaration", "Path"), &Value::path(path));
        assert_eq!(
            fact(&page, "Declaration", "Maximum definition level"),
            &Value::count(1)
        );
        assert_eq!(
            fact(&page, "Declaration", "Maximum repetition level"),
            &Value::count(0)
        );
        assert_eq!(
            fact(&page, "Declaration", "Column ordinal"),
            &Value::text("#10")
        );
        assert_eq!(fact(&page, "Declaration", "Field id"), &Value::number(92));
        let Value::Link {
            target: LinkTarget::DeferredPage { page: parent },
            ..
        } = fact(&page, "Declaration", "Parent")
        else {
            panic!("a nested field links its parent group");
        };
        assert_eq!(parent.id, schema_field_page_id("pickup_location"));
        assert_eq!(
            fact(&page, "Storage summary", "Column Chunks"),
            &Value::count(12)
        );
        assert_eq!(
            fact(&page, "Storage summary", "Codec"),
            &codec_value("ZSTD(ZstdLevel(1))")
        );

        // One row per Row Group, each linking its Row Group and its chunk.
        let Some(Block::Table {
            columns,
            rows,
            offset,
            total,
            more,
            previous,
            ..
        }) = page
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Table { .. }))
        else {
            panic!("a leaf's field page lists its Column Chunks");
        };
        assert_eq!(
            columns
                .iter()
                .map(|column| column.id.as_str())
                .collect::<Vec<_>>(),
            [
                "rowGroup",
                "compressed",
                "uncompressed",
                "ratio",
                "values",
                "nulls",
                "codec",
                "encodings",
                "min",
                "max",
                "columnIndex",
                "offsetIndex",
                "bloomFilter",
                "chunk",
            ]
        );
        assert_eq!((rows.len(), *offset, *total), (12, Some(0), Some(12)));
        assert!(more.is_none() && previous.is_none());
        let chunks = chunks_of(&subject, &overview, 10);
        for (row_group, (row, chunk)) in rows.iter().zip(&chunks).enumerate() {
            let Value::Link {
                target: LinkTarget::DeferredPage { page: group },
                icon,
                ..
            } = &row[0]
            else {
                panic!("the Row Group cell opens its Row Group");
            };
            assert_eq!(group.id, row_group_page_id(row_group));
            assert_eq!(icon.as_deref(), Some(icon::ROW_GROUP));
            let Value::Link {
                target: LinkTarget::DeferredPage { page: target },
                icon,
                ..
            } = &row[13]
            else {
                panic!("the last cell opens the Column Chunk");
            };
            assert_eq!(target, &column_chunk_descriptor(row_group, 10, path));
            assert_eq!(icon.as_deref(), Some(icon::COLUMN_CHUNK));
            assert_eq!(row[1], Value::bytes(chunk.compressed_bytes));
            assert_eq!(row[4], Value::count(chunk.values));
            assert_eq!(row[6], codec_value(&chunk.codec));
            assert_eq!(row[8], statistic(&chunk.min));
        }
        assert!(
            matches!(page.blocks.last(), Some(Block::Rows { operation, .. })
            if operation.request["scope"] == json!({ "kind": "schemaField", "fieldPath": path }))
        );

        // The Row Groups page through windows of the field page itself.
        let window = |offset| {
            whole(
                schema_field_page(
                    &overview,
                    &storage,
                    path,
                    chunk_window(&subject, overview.row_group_count, offset, 5),
                )
                .unwrap(),
            )
        };
        let table = |page: &Page| {
            page.blocks
                .iter()
                .find_map(|block| match block {
                    Block::Table {
                        rows,
                        more,
                        previous,
                        ..
                    } => Some((rows.len(), more.clone(), previous.clone())),
                    _ => None,
                })
                .unwrap()
        };
        let (shown, more, previous) = table(&window(0));
        assert_eq!(shown, 5);
        assert_eq!(
            more.unwrap(),
            OperationRef::with_request(
                "parquet.schema",
                json!({ "fieldPath": path, "offset": 5, "limit": 5 })
            )
        );
        assert!(previous.is_none());
        let (shown, _, previous) = table(&window(10));
        assert_eq!(shown, 2);
        assert_eq!(
            previous.unwrap().request,
            json!({ "fieldPath": path, "offset": 5, "limit": 5 })
        );
        assert!(schema_field_page(&overview, &storage, "no.such.field", |_| None).is_none());
    }

    #[test]
    fn a_group_field_page_lists_its_members_and_rolls_them_up() {
        let (subject, overview) = demo();
        let storage = leaf_column_storage(&subject);
        let page = field_page(&subject, &overview, "pickup_location");
        let (columns, rows, total) = tree_table_of(&page);
        assert_eq!(columns, schema_columns().as_slice());
        assert_eq!(total, None);
        assert_eq!(
            rows.iter()
                .map(|row| (row.parent_id.as_deref(), row.depth))
                .collect::<Vec<_>>(),
            [(None, 1), (None, 1)]
        );
        assert_eq!(
            cell(columns, &rows[1], "field"),
            &Value::marked("borough", LEAF_MARK)
        );
        let Some(LinkTarget::DeferredPage { page: borough }) = &rows[1].link else {
            panic!("a member opens its field page");
        };
        assert_eq!(borough.id, schema_field_page_id("pickup_location.borough"));
        let leaves = &storage[9..11];
        let compressed = leaves.iter().map(|leaf| leaf.compressed_bytes).sum::<u64>();
        let tiles = strip(&page);
        assert_eq!(tiles[0].value, Value::bytes(compressed));
        assert_eq!(tiles[3].detail.as_deref(), Some("24 Column Chunks"));
        assert_eq!(fact(&page, "Declaration", "Children"), &Value::count(2));
        assert_eq!(
            fact(&page, "Declaration", "Column ordinals"),
            &Value::text("#9–#10")
        );
        assert_eq!(
            fact(&page, "Declaration", "Parent"),
            &Value::icon_link("Schema", LinkTarget::page(SCHEMA), icon::SCHEMA)
        );
        assert_eq!(
            fact(&page, "Storage summary", "Leaf columns"),
            &Value::count(2)
        );
        assert!(
            !page
                .blocks
                .iter()
                .any(|block| matches!(block, Block::Table { .. }))
        );

        // A list nests its repeated group under it, re-rooted at the page.
        let list = field_page(&subject, &overview, "route_segments");
        let (_, rows, _) = tree_table_of(&list);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].parent_id.as_deref(), rows[0].depth), (None, 1));
        assert_eq!(
            (rows[1].parent_id.as_deref(), rows[1].depth),
            (Some(rows[0].id.as_str()), 2)
        );
    }

    #[test]
    fn the_columns_table_stops_at_its_row_depth_and_byte_bounds() {
        let (_, overview) = demo();
        let leaf = |name: String| SchemaField {
            children: Vec::new(),
            name,
            ..overview.schema[0].clone()
        };
        let accounts = |count: usize| {
            let leaves = (0..count)
                .map(|index| {
                    (
                        format!("c{index}"),
                        prisena_parquet::LeafLevels {
                            max_definition_level: 0,
                            max_repetition_level: 0,
                        },
                    )
                })
                .collect::<Vec<_>>();
            prisena_parquet::fold_leaf_columns(&leaves, &[])
        };
        // Wide: more nodes than a table holds.
        let wide = ParquetOverview {
            schema: (0..MAX_TABLE_ROWS + 10)
                .map(|index| leaf(format!("c{index}")))
                .collect(),
            ..overview.clone()
        };
        let page = whole(schema_page(&wide, &accounts(MAX_TABLE_ROWS + 10)));
        let (_, rows, total) = tree_table_of(&page);
        assert!(rows.len() <= MAX_TABLE_ROWS);
        assert_eq!(total, Some((MAX_TABLE_ROWS + 10) as u64));
        assert!(warnings_of(&page)[0].starts_with(&format!(
            "The Columns table lists the first {} of {}",
            rows.len(),
            MAX_TABLE_ROWS + 10
        )));
        let encoded = serde_json::to_vec(&DocumentPageResultV1::new(page.clone())).unwrap();
        assert!(encoded.len() <= 2 * 1024 * 1024);
        // Long names meet the byte budget first.
        let long = ParquetOverview {
            schema: (0..2_000)
                .map(|index| leaf(format!("{index}{}", "n".repeat(3_000))))
                .collect(),
            ..overview.clone()
        };
        let page = whole(schema_page(&long, &accounts(2_000)));
        let (_, rows, total) = tree_table_of(&page);
        assert!(rows.len() < 2_000);
        assert_eq!(total, Some(2_000));
        assert!(
            serde_json::to_vec(&DocumentPageResultV1::new(page))
                .unwrap()
                .len()
                <= 2 * 1024 * 1024
        );
        // Deep: a node past the tree depth is left out with its subtree.
        let deep = (0..MAX_TREE_DEPTH + 3)
            .rev()
            .fold(leaf("leaf".into()), |child, level| SchemaField {
                name: format!("g{level}"),
                children: vec![child],
                ..overview.schema[8].clone()
            });
        let deep = ParquetOverview {
            schema: vec![deep],
            ..overview.clone()
        };
        let page = whole(schema_page(&deep, &accounts(1)));
        let (_, rows, total) = tree_table_of(&page);
        assert_eq!(rows.len(), MAX_TREE_DEPTH);
        assert_eq!(total, Some((MAX_TREE_DEPTH + 4) as u64));
        // A footer that does not describe the schema's leaves states no storage.
        let page = whole(schema_page(&overview, &accounts(3)));
        let (columns, rows, _) = tree_table_of(&page);
        assert_eq!(
            cell(columns, &rows[0], "compressed"),
            &Value::absent("not stated")
        );
        assert!(
            warnings_of(&page)
                .iter()
                .any(|warning| warning.contains("footer describes 3 columns"))
        );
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
        assert_eq!(
            row_group.breadcrumbs,
            [
                Breadcrumb::with_icon("Row Groups", "rowGroup"),
                Breadcrumb::with_icon("Row Group #0", "rowGroup"),
            ]
        );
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
            // The subject bar names the Page's kind after its Structure mark,
            // under an eyebrow that says the page is a physical Page.
            assert_eq!(page.tags, [page_kind_value(physical.kind)]);
            assert_eq!(page.kind.as_deref(), Some(kind::PHYSICAL_PAGE));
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
    fn a_declared_sort_order_states_each_key_as_typed_marks() {
        let (subject, overview) = demo();
        let groups = get_row_groups(&subject, 0, 1).unwrap();
        // The demo writer declares `pickup_at` ascending, nulls last.
        let declared = Value::sort_order(vec![
            SortKey::new("pickup_at", SortDirection::Ascending).with_nulls(NullPlacement::Last),
        ]);
        let listing = whole(row_groups_page(&overview, &groups));
        let Block::Table { columns, rows, .. } = &listing.blocks[1] else {
            panic!("the Row Groups page holds one window");
        };
        let sorting = columns
            .iter()
            .position(|column| column.id == "sorting")
            .expect("the Row Groups table states each Row Group's sort order");
        assert_eq!(columns[sorting].kind, ValueKind::SortOrder);
        assert_eq!(rows[0][sorting], declared);
        let chunks = get_column_chunks(&subject, 0, 0, 1).unwrap();
        let page = whole(row_group_page(&groups.items[0], &chunks));
        assert_eq!(fact(&page, "Structure", "Sorting"), &declared);

        let key = |column: &str, descending: bool, nulls_first: bool| SortingKey {
            column: column.into(),
            descending,
            nulls_first,
        };
        assert_eq!(
            sort_order(Some(&[key("fare", true, true), key("id", false, false)])),
            Value::sort_order(vec![
                SortKey::new("fare", SortDirection::Descending).with_nulls(NullPlacement::First),
                SortKey::new("id", SortDirection::Ascending).with_nulls(NullPlacement::Last),
            ])
        );
        assert_eq!(sort_order(None), Value::absent("not reported"));
        assert_eq!(sort_order(Some(&[])), Value::absent("declares no keys"));
        // An order longer than a sort order holds is stated as its text.
        let long = vec![key("c", true, false); MAX_SORT_KEYS + 1];
        let Value::Text { value, mark: None } = sort_order(Some(&long)) else {
            panic!("a long order is text");
        };
        assert!(value.starts_with("c DESC NULLS LAST, c DESC NULLS LAST"));
    }

    #[test]
    fn a_preview_scope_names_each_level_it_reads_from() {
        let scope = |scope: ParquetPreviewScope, path: Option<&str>| preview_scope(&scope, path);
        assert!(scope(ParquetPreviewScope::File, None).is_empty());
        assert_eq!(
            scope(ParquetPreviewScope::RowGroup { row_group: 2 }, None),
            [Breadcrumb::with_icon("Row Group #2", "rowGroup")]
        );
        assert_eq!(
            scope(
                ParquetPreviewScope::Page {
                    row_group: 2,
                    column: 1,
                    page: 0,
                },
                Some("pickup_location.borough"),
            ),
            [
                Breadcrumb::with_icon("Row Group #2", "rowGroup"),
                Breadcrumb::with_icon("pickup_location.borough", "columnChunk"),
                Breadcrumb::with_icon("Page #0", "page"),
            ]
        );
        assert_eq!(
            scope(
                ParquetPreviewScope::ColumnChunk {
                    row_group: 0,
                    column: 7,
                },
                None,
            )[1],
            Breadcrumb::with_icon("Column #7", "columnChunk")
        );
        assert_eq!(
            labels(&scope(
                ParquetPreviewScope::SchemaField {
                    field_path: "pickup_location.borough".into(),
                },
                None,
            )),
            ["Schema", "pickup_location", "borough"]
        );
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
        assert_eq!(
            page.breadcrumbs.last().unwrap(),
            &Breadcrumb::with_icon("Detail", "pageData")
        );
        // The subject bar names the Page's kind after its Structure mark.
        assert_eq!(page.tags, [page_kind_value(detail.header.kind)]);
        assert!(matches!(
            &page.tags[0],
            Value::Text { mark: Some(mark), .. } if mark.starts_with("structure.data-page-")
        ));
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
        let Some(Block::Bytes {
            hex,
            total,
            segments,
            note,
            ..
        }) = page
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Bytes { .. }))
        else {
            panic!("the stored byte sample is a bytes block");
        };
        assert_eq!(*hex, detail.storage.on_disk_prefix_hex);
        assert!(hex.len() <= 128, "at most 64 sampled bytes");
        assert_eq!(*total, Some(detail.header.compressed_bytes));
        // The tints account for every retained byte, in order.
        let mut cursor = 0;
        for segment in segments {
            assert_eq!(segment.offset, cursor);
            cursor += segment.length;
        }
        assert_eq!(cursor, (hex.len() / 2) as u64);
        assert!(note.is_some());
        // Its value provenance is a path of stages, ending in the physical
        // type the value stream decodes to.
        let Some(Block::KeyValues { rows, .. }) = page.blocks.iter().find(|block| {
            matches!(
                block,
                Block::KeyValues {
                    layout: Some(KeyValuesLayout::Flow),
                    ..
                }
            )
        }) else {
            panic!("the value provenance is a flow");
        };
        assert!(matches!(
            rows.last().map(|row| &row.value),
            Some(Value::Type {
                layer: TypeLayer::Physical,
                ..
            })
        ));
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
        // both are typed readings the Workbench formats, not words, and the
        // ratio is drawn beside its band.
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
                DetailPart::CompressionRatio { .. },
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

        // Schema: repetition companions on the rows, the group or leaf mark
        // on each name, type-family marks on the types, codec and encoding
        // marks on the storage, and the field pages say the same.
        let storage = leaf_column_storage(&subject);
        let schema = whole(schema_page(&overview, &storage));
        assert_eq!(schema.icon.as_deref(), Some(icon::SCHEMA));
        let (columns, rows, _) = tree_table_of(&schema);
        for (row, node) in rows.iter().zip(schema_nodes(&overview.schema)) {
            assert_eq!(row.icon.as_deref(), repetition_icon(&node.field.repetition));
            let Value::Type { family, layer, .. } = cell(columns, row, "logical") else {
                panic!("a type is a typed data type");
            };
            assert_eq!(
                (*family, *layer),
                (node.field.logical_type_family, TypeLayer::Logical)
            );
        }
        glyphs.page(&schema);
        let field = field_page(&subject, &overview, "pickup_location.borough");
        assert_eq!(field.icon.as_deref(), Some(icon::SCHEMA));
        glyphs.page(&field);
        glyphs.page(&field_page(&subject, &overview, "pickup_location"));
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
        // The stored type flows into the type it means, each a typed type.
        assert_eq!(
            rows[0][2],
            Value::joined(
                vec![
                    physical_type(&chunk.physical_type, chunk.physical_type_family),
                    logical_type(&chunk.logical_type, chunk.logical_type_family),
                ],
                ListJoint::Flow,
            )
        );
        assert_eq!(rows[0][4], codec_value(&chunk.codec));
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
            GROUP_MARK,
            LEAF_MARK,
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
    fn stored_bytes_are_tinted_by_the_payload_section_they_decode_to() {
        use prisena_parquet::{PagePayloadLayout, PagePayloadSection, PageStorageEvidence};
        let (subject, _) = demo();
        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let data = pages
            .items
            .iter()
            .find(|page| page.preview_available)
            .expect("the demo Column Chunk has a Data Page");
        let mut detail = inspect_parquet_page_detail(&subject, 0, 0, data.ordinal).unwrap();
        let section = |kind, offset, length| PagePayloadSection {
            kind,
            encoding: None,
            decompressed_offset: offset,
            byte_length: length,
            encoded_prefix_hex: String::new(),
            sampled_bytes: 0,
            sample_truncated: false,
        };
        detail.storage = PageStorageEvidence {
            codec: "UNCOMPRESSED".into(),
            compression_applied: false,
            compression_ratio: None,
            on_disk_prefix_hex: "0102030405060708090a".into(),
            sampled_bytes: 10,
            sample_truncated: true,
        };
        // Sections out of order, a gap between them, and the value stream
        // running past the retained bytes.
        detail.layout = PagePayloadLayout {
            sections: vec![
                section(PagePayloadSectionKind::EncodedValues, 6, 400),
                section(PagePayloadSectionKind::DefinitionLevels, 0, 4),
            ],
        };
        let Block::Bytes { segments, .. } = stored_payload(&detail) else {
            panic!("a bytes block");
        };
        assert_eq!(
            segments
                .iter()
                .map(|segment| (segment.offset, segment.length, segment.tone))
                .collect::<Vec<_>>(),
            [
                (0, 4, ByteTone::Presence),
                (4, 2, ByteTone::Opaque),
                (6, 4, ByteTone::Values),
            ]
        );
        assert_eq!(segments[1].label, "Unmapped retained bytes");

        // Compressed, the stored bytes are one opaque range under the codec.
        detail.storage.codec = "ZSTD".into();
        detail.storage.compression_applied = true;
        let block = stored_payload(&detail);
        block.validate().unwrap();
        let Block::Bytes { segments, note, .. } = block else {
            panic!("a bytes block");
        };
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].label, "ZSTD-compressed bytes");
        assert_eq!(segments[0].tone, ByteTone::Opaque);
        assert_eq!(
            note.as_deref(),
            Some(
                "Section boundaries appear only after codec decoding: see the Codec-decoded Page payload layout."
            )
        );

        // Nothing retained draws no range.
        detail.storage.on_disk_prefix_hex.clear();
        let Block::Bytes { segments, .. } = stored_payload(&detail) else {
            panic!("a bytes block");
        };
        assert!(segments.is_empty());
    }

    /// Every level states what it stores, what that decodes to and the ratio
    /// between them (as the Parquet pages did before the Inspection Document).
    #[test]
    fn every_listing_draws_related_columns_as_compound_cells() {
        /// Each compound cell's head and the columns it draws, first line first.
        fn cells(block: &Block) -> Vec<(String, Vec<String>)> {
            let Block::Table {
                groups: Some(groups),
                ..
            } = block
            else {
                panic!("a listing declares its compound cells");
            };
            groups
                .iter()
                .map(|group| {
                    let columns = group.parts.iter().map(|part| part.column.clone()).collect();
                    (group.label.clone(), columns)
                })
                .collect()
        }
        fn heads(block: &Block) -> Vec<String> {
            cells(block).into_iter().map(|(head, _)| head).collect()
        }
        let (subject, overview) = demo();
        let groups = get_row_groups(&subject, 0, 100).unwrap();
        let listing = whole(row_groups_page(&overview, &groups));
        assert_eq!(
            heads(&listing.blocks[1]),
            ["Row Group", "Stored", "File offset", "Indexes", "Sorting"]
        );
        // A stored size reads against what it decodes to, then its ratio.
        assert_eq!(
            cells(&listing.blocks[1])[1].1,
            ["compressed", "uncompressed", "ratio"]
        );

        let chunks = get_column_chunks(&subject, 0, 0, 100).unwrap();
        let group = whole(row_group_page(&groups.items[0], &chunks));
        let table = group
            .blocks
            .iter()
            .find(|block| block.icon() == Some(icon::COLUMN_CHUNK))
            .unwrap();
        assert_eq!(heads(table), ["Column", "Stored", "Range", "Index"]);
        // The path leads, so a long logical type yields before the column's name.
        assert_eq!(cells(table)[0].1, ["path", "ordinal", "values", "type"]);

        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let column_chunk = whole(column_chunk_page(&chunks.items[0], &pages));
        let physical = column_chunk
            .blocks
            .iter()
            .find(|block| block.icon() == Some(icon::PAGE))
            .unwrap();
        assert_eq!(
            heads(physical),
            [
                "Page",
                "Encoding",
                "Rows",
                "Stored",
                "File offset",
                "Preview"
            ]
        );
    }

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
        let facts = ["Compressed", "Uncompressed", "Compression ratio"];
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
        assert_eq!(column_ids(table)[5..8], sizes);
        let Block::Table { rows, .. } = table else {
            unreachable!()
        };
        let chunk = &chunks.items[0];
        assert_eq!(
            rows[0][5..8],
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
            ["Compressed size", "Uncompressed size", "Compression ratio"]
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
        assert_eq!(ratio(321, 100), Value::compression_ratio(3.21));
        assert_eq!(coverage(0.5), Value::coverage(0.5));
        assert_eq!(coverage(f64::NAN), Value::absent("not measured"));
        assert_eq!(
            availability("NotPresent"),
            Value::absent("not present in the file")
        );
        assert_eq!(schema_field_page_id("a.b"), schema_field_page_id("a.b"));
        assert_ne!(schema_field_page_id("a.b"), schema_field_page_id("a.c"));
    }
}
