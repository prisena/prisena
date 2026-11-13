//! The Parquet plugin's Inspection Document (ADR-0155 decision 5, P5b-2).
//!
//! Everything the plugin shows about one Session is published as document
//! pages built here from the evidence the leaf crate retains at Open; the
//! adapter (`lib.rs`) routes each Function to one of these
//! builders. Nothing here reads a source: every page is projected from the
//! retained arena with zero source I/O, and a physical Page's page is
//! completed from the bounded evidence its detail read (ADR-0160) returned.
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
//! | Page | `page:<k>:<c>:<p>` | `parquet.pages {rowGroup, column, page}`, completed by its detail read, the live read `parquet.page-introspect {rowGroup, column, page}` |
//!
//! Only the first four are listed in the document; the rest are reached
//! through [`LinkTarget::DeferredPage`] links and lazily listed Outline
//! children (the same projections with `outline: true`). Table windows page
//! with `more`/`previous`, every `rows` block reads through the live read
//! `parquet.preview` with a `scope`, and a completed Page's Bytes block reads its
//! other byte windows through the live read `parquet.page-bytes {rowGroup,
//! column, page, view}` beside a window ordinal (ADR-0178).
//!
//! Every page speaks the Semantic Mark Registry's grammar the Parquet pages
//! had before the Inspection Document (ADR-0075, ADR-0104, ADR-0107,
//! ADR-0111): each level has its Workbench icon (the file `parquet`, Row
//! Group `rowGroup`, Column Chunk `columnChunk`, Page `page`, schema
//! `schema`) on its pages, crumbs, Outline rows, cards and the links that
//! open it; every layer page opens with its figures, then one picture of its
//! parts — a Structure overview or bars on one scale — then its details
//! (ADR-0177); a type label carries its Data Type family's mark, a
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
use prisena_format_worker_runtime::{
    CapturedCopyCheck, CapturedCopyLengthBasis, CapturedCopyProtocol, CapturedCopyProvenance,
};
use prisena_model::document::{
    BYTE_WINDOW_BYTES, Block, BlockProvenance, BlockTone, BlockTool, Breadcrumb, ByteFact,
    ByteField, ByteSegment, ByteTone, ByteView, ColumnTone, DetailPart, DocumentOverviewV1,
    InspectionDocumentV1, KeyValueRow, KeyValuesLayout, LinkTarget, ListJoint, MAX_BREADCRUMBS,
    MAX_BYTE_SAMPLE_HEX, MAX_EXACT_INTEGER, MAX_KEY_VALUE_ROWS, MAX_LABEL_BYTES, MAX_LIST_ITEMS,
    MAX_REQUEST_BYTES, MAX_SORT_KEYS, MAX_TABLE_ROWS, MAX_TEXT_BYTES, MAX_TREE_DEPTH,
    NullPlacement, OperationRef, OutlineNode, Page, PageDescriptor, SortDirection, SortKey,
    StatusTone, TableColumn, TreeTableExpansion, TreeTableRow, TypeLayer, Value, ValueKind, hex_of,
};
use prisena_model::storage_mark::{codec_token, compression_codec_mark, value_encoding_mark};
use prisena_parquet::{
    ColumnChunk, ColumnChunkPage, LeafColumnStorage, PageDecodedEntries, PageDecodedPayload,
    PageHeaderFieldName, PageHeaderFieldValue, PageHeaderFields, PagePayloadSection,
    PagePayloadSectionKind, ParquetOverview, ParquetPage, ParquetPageDetail, ParquetPageKind,
    ParquetPagePage, ParquetPreviewScope, ParquetStructureCounts, RowGroup, RowGroupPage,
    RowRangeSource, SchemaField, SortingKey,
};
use prisena_plugin_parquet_wire::quick_look::{QuickLookSeedV1, QuickLookSubject};

use crate::source::{
    COPY_EVIDENCE_LIMITATION, copy_access_label, copy_precision_label, copy_undetectable_changes,
};
use prisena_plugin_sdk::adapter::MetadataTable;
use prisena_plugin_sdk::document_support::{
    BoundedJsonRows, bounded_utf8 as bounded, query_columns, query_tables,
};
use serde_json::json;

// The named original-funded HDFS consumer stays separate from the ordinary
// Local/S3/captured-copy builders and exports no raw Arrow schema or Subject.
#[cfg(feature = "hdfs-funded-capture")]
#[allow(dead_code)]
pub(crate) mod hdfs_funded;

#[cfg(feature = "hdfs-funded-capture")]
#[allow(dead_code)]
pub(crate) mod hdfs_retained;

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
    /// A Page's stored bytes, and bytes no decoder tells apart (ADR-0178).
    pub(super) const BYTES: &str = "bytes";
    /// The parts of a Page's bytes, as its Bytes page names them.
    pub(super) const BYTE_HEADER: &str = "byteHeader";
    pub(super) const BYTE_VALUES: &str = "byteValues";
    pub(super) const BYTE_DICTIONARY: &str = "byteDictionary";
    pub(super) const PAGE_INDEX: &str = "pageIndex";
    pub(super) const RESULTS: &str = "results";
    pub(super) const PREVIEW: &str = "preview";
    pub(super) const EVIDENCE: &str = "evidence";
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
}

// ---------------------------------------------------------------------------
// Bounded text
// ---------------------------------------------------------------------------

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
        level: None,
    }
}

/// A column tinted in an evidential tone.
fn toned(id: &str, label: &str, kind: ValueKind, tone: ColumnTone) -> TableColumn {
    TableColumn {
        tone: Some(tone),
        ..column(id, label, kind)
    }
}

/// A column of one of the plugin's structural levels, tinted in its slot.
fn leveled(id: &str, label: &str, kind: ValueKind, level: &str) -> TableColumn {
    TableColumn {
        level: Some(level.into()),
        ..column(id, label, kind)
    }
}

/// The structural levels `plugins/formats/parquet/plugin.json` declares, in
/// palette-slot order, which a column names (the tests hold them there).
mod level {
    pub(super) const ROW_GROUP: &str = "rowGroup";
    pub(super) const COLUMN_CHUNK: &str = "columnChunk";
    pub(super) const PAGE: &str = "page";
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
        fallback: Vec::new(),
        tool: None,
        icon: None,
        tone: None,
        provenance: None,
    }
}

// ---------------------------------------------------------------------------
// Figures and pictures (ADR-0177)
// ---------------------------------------------------------------------------
//
// Every layer page opens as the landing page does: a few figures, one
// picture of its subject's parts, then its details. A Row Group's and a
// Column Chunk's picture is their Structure overview; the Row Groups
// listing, the Schema, a schema field and a physical Page draw theirs as
// bars on one scale.

/// The parts a ranked picture names one by one; past it the rest fold into
/// one bar after them, so the picture stays an overview of every part.
pub(crate) const RANKED_BARS: usize = 24;

/// A page's picture: one reading across its subject's parts, drawn as bars
/// on one scale between the page's figures and its details.
fn picture(title: &str, icon: &str, layout: KeyValuesLayout, rows: Vec<KeyValueRow>) -> Block {
    Block::KeyValues {
        title: Some(title.into()),
        rows,
        tool: None,
        layout: Some(layout),
        icon: Some(icon.into()),
        tone: None,
        provenance: None,
    }
}

/// One part's stored bytes drawn against the bytes they decode to, its
/// caption what it holds and its ratio.
struct StoredBar {
    label: String,
    compressed: u64,
    uncompressed: u64,
    icon: Option<&'static str>,
    link: Option<LinkTarget>,
    /// The caption's readings before the ratio, such as the part's rows.
    holds: Vec<DetailPart>,
}

impl StoredBar {
    fn row(self) -> KeyValueRow {
        let mut detail = self.holds;
        if let Some(ratio) = compression_ratio(self.uncompressed, self.compressed) {
            if !detail.is_empty() {
                detail.push(DetailPart::text(" · "));
            }
            detail.push(DetailPart::compression_ratio(ratio));
        }
        let mut row = key(
            &label_of(&self.label),
            Value::bytes_of(self.compressed, self.uncompressed),
        )
        .with_detail_parts(detail);
        if let Some(icon) = self.icon {
            row = row.with_icon(icon);
        }
        if let Some(link) = self.link {
            row = row.with_link(link);
        }
        row
    }
}

/// The parts largest first: the first [`RANKED_BARS`] − 1 one by one and
/// the rest as one bar after them, named by how many `others` it stands
/// for, once there are more than [`RANKED_BARS`]. Ties keep their order.
fn ranked_bars(mut bars: Vec<StoredBar>, others: &str) -> Vec<KeyValueRow> {
    bars.sort_by_key(|bar| std::cmp::Reverse(bar.compressed));
    if bars.len() > RANKED_BARS {
        let rest = bars.split_off(RANKED_BARS - 1);
        let (compressed, uncompressed) =
            rest.iter().fold((0_u64, 0_u64), |(stored, decoded), bar| {
                (
                    stored.saturating_add(bar.compressed),
                    decoded.saturating_add(bar.uncompressed),
                )
            });
        bars.push(StoredBar {
            label: format!("{} {others}", rest.len()),
            compressed,
            uncompressed,
            icon: None,
            link: None,
            holds: Vec::new(),
        });
    }
    bars.into_iter().map(StoredBar::row).collect()
}

/// Row Groups in file order, one bar each while they fit one picture; past
/// that each bar stands for a run of consecutive Row Groups and draws their
/// mean, so a shorter last run still compares with the others. A run is
/// drawn with `icon`, the level its members' bars stand for.
fn row_group_series(bars: Vec<(usize, StoredBar)>, icon: &'static str) -> Vec<KeyValueRow> {
    if bars.len() <= MAX_KEY_VALUE_ROWS {
        return bars.into_iter().map(|(_, bar)| bar.row()).collect();
    }
    let run = bars.len().div_ceil(MAX_KEY_VALUE_ROWS);
    bars.chunks(run)
        .map(|members| {
            let count = members.len() as u128;
            let mean = |read: fn(&StoredBar) -> u64| {
                let sum = members
                    .iter()
                    .map(|(_, bar)| u128::from(read(bar)))
                    .sum::<u128>();
                u64::try_from((sum + count / 2) / count).unwrap_or(u64::MAX)
            };
            let (first, last) = (members[0].0, members[members.len() - 1].0);
            StoredBar {
                label: format!("Row Groups #{first}–#{last}"),
                compressed: mean(|bar| bar.compressed),
                uncompressed: mean(|bar| bar.uncompressed),
                icon: Some(icon),
                link: None,
                holds: vec![
                    DetailPart::text("mean of "),
                    DetailPart::number(members.len() as f64),
                    DetailPart::text(" Row Groups"),
                ],
            }
            .row()
        })
        .collect()
}

/// A count of something per part, as a caption's readings: `500 rows`.
fn counted(count: u64, noun: &str) -> Vec<DetailPart> {
    vec![
        DetailPart::number(count as f64),
        DetailPart::text(format!(" {noun}")),
    ]
}

/// A figure's caption stating a whole the figure's number is a part of:
/// `of 180 Column Chunks`.
fn of_whole(whole: usize, noun: &str) -> Vec<DetailPart> {
    vec![
        DetailPart::text("of "),
        DetailPart::number(whole as f64),
        DetailPart::text(format!(" {noun}")),
    ]
}

/// Nulls as a figure: its count, and its share of the values it is among
/// once there are any; absent when the writer reported none.
fn nulls_figure(nulls: Option<u64>, values: Option<u64>) -> KeyValueRow {
    let row = match (nulls, values) {
        (Some(nulls), Some(values)) if nulls > 0 && values > 0 => key("Nulls", count(nulls))
            .with_detail_parts(vec![
                DetailPart::number((nulls as f64 / values as f64 * 1_000.0).round() / 10.0),
                DetailPart::text("% of values"),
            ]),
        (Some(nulls), _) => key("Nulls", count(nulls)).with_detail("Reported null values"),
        (None, _) => {
            key("Nulls", Value::absent("not reported")).with_detail("Null count not reported")
        }
    };
    row.with_icon(icon::FIELD_OPTIONAL)
}

/// Stored bytes as a figure, captioned by what they decode to and the
/// ratio between them.
fn compressed_figure(compressed: u64, uncompressed: u64) -> KeyValueRow {
    key("Compressed", Value::bytes(compressed))
        .with_icon(icon::DATA_FILE)
        .with_detail_parts(compressed_detail(uncompressed, compressed))
}

/// How many physical Pages a level's Column Chunks retained, and how many
/// of them are dictionaries, from the Session's retained Page inventory.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct PageCount {
    pub pages: usize,
    pub dictionaries: usize,
}

impl std::iter::Sum for PageCount {
    fn sum<I: Iterator<Item = Self>>(counts: I) -> Self {
        counts.fold(Self::default(), |total, count| Self {
            pages: total.pages + count.pages,
            dictionaries: total.dictionaries + count.dictionaries,
        })
    }
}

/// The physical Pages as a figure, captioned by its dictionaries; absent
/// when the inventory was not retained.
fn pages_figure(pages: Option<PageCount>) -> KeyValueRow {
    let row = match pages {
        Some(PageCount {
            pages,
            dictionaries,
        }) if dictionaries > 0 => key("Physical Pages", count(pages))
            .with_detail_parts(counted(dictionaries as u64, "dictionary")),
        Some(PageCount { pages, .. }) => {
            key("Physical Pages", count(pages)).with_detail("Retained Page headers")
        }
        None => key("Physical Pages", Value::absent("not retained"))
            .with_detail("Page inventory unavailable"),
    };
    row.with_icon(icon::PAGE)
}

// ---------------------------------------------------------------------------
// Open: the document and its landing page
// ---------------------------------------------------------------------------

/// What an Open retained besides the overview, stated on the landing page.
pub(crate) struct OpenAccount {
    pub retained_bytes: u64,
    pub counts: ParquetStructureCounts,
}

pub(crate) fn document_overview(
    overview: &ParquetOverview,
    arrow_schema: &SchemaRef,
    metadata_tables: &[MetadataTable],
) -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: overview.session_id.clone(),
        source_name: text_of(&overview.source_name),
        source_path: text_of(&overview.source_path),
        source_revision: text_of(&overview.source_revision),
        file_size: Some(overview.file_size),
        modified_at: Some(text_of(&overview.modified_at)),
        warnings: overview
            .warnings
            .iter()
            .take(prisena_model::document::MAX_WARNINGS)
            .map(|warning| text_of(warning))
            .collect(),
        query_columns: query_columns(arrow_schema),
        query_tables: query_tables(metadata_tables),
        query_catalog: None,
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
    account: &OpenAccount,
    copy: Option<&CapturedCopyProvenance>,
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
    let mut document = InspectionDocumentV1::new(
        label_of(&overview.source_name),
        outline,
        vec![
            overview_page(overview, arrow_schema, account, copy),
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
    );
    if let Some(copy) = copy {
        for page in &mut document.pages {
            label_copy_page(page, copy);
        }
    }
    document
}

fn copy_revision(copy: &CapturedCopyProvenance) -> KeyValueRow {
    key("Copy Revision", Value::revision(copy.content_revision())).with_detail(
        "SHA-256 computed by the Host while receiving; reads are bound by the local descriptor witness",
    )
}

fn copy_source_facts(copy: &CapturedCopyProvenance) -> Block {
    properties(
        "Source",
        icon::DATA_FILE,
        vec![
            key("Access", text(copy_access_label(copy))).lead(),
            key("Provenance", text("Captured copy (observational)")),
            key("Copied from", Value::path(text_of(&copy.path_display))),
            key("Copy size", Value::bytes(copy.size)),
            copy_revision(copy),
            key(
                "Capture started",
                Value::timestamp(copy_time(copy.capture_started_unix_millis)),
            )
            .with_detail("Host wall clock; display only"),
            key(
                "Capture completed",
                Value::timestamp(copy_time(copy.capture_completed_unix_millis)),
            )
            .with_detail("Host wall clock; display only"),
        ],
    )
}

fn copy_source_observations(overview: &ParquetOverview, copy: &CapturedCopyProvenance) -> Block {
    let mut rows = vec![
        // Preserve the server's exact fractional digits; the common Timestamp
        // renderer uses Date, which cannot represent nanosecond precision.
        key("Server modified", Value::code(overview.modified_at.clone())),
        key("Modification precision", text(copy_precision_label(copy))),
        key(
            "Length basis",
            text(match copy.length_basis {
                CapturedCopyLengthBasis::Exact => {
                    "Length the server stated before the transfer (exact)"
                }
                CapturedCopyLengthBasis::StreamEnd => "Authenticated stream end",
            }),
        ),
    ];
    rows.extend(copy.checks.iter().map(|check| key("Passed check", text(match check {
        CapturedCopyCheck::SizeAndModifiedTimeUnchanged => match copy.protocol {
            CapturedCopyProtocol::Sftp => "LSTAT: regular file; size and mtime agreed before and after",
            CapturedCopyProtocol::Ftps => "MLST type=file; size and modify agreed before and after",
        },
        CapturedCopyCheck::OpenHandleAgreed => "LSTAT and open-handle FSTAT agreed at open, periodic checks and completion; CLOSE OK",
        CapturedCopyCheck::EndOfFileAtSize => "Exact received length; READ at the stated size returned EOF",
        CapturedCopyCheck::AuthenticatedStreamEnd => "TYPE I; pinned TLS data channel; close_notify, EOF, then 226/250; SIZE checked when offered",
        CapturedCopyCheck::UniqueFactUnchanged => "MLST unique agreed before and after on this control connection",
    }))));
    properties("Source observations", icon::DATA_FILE, rows)
        .with_provenance(BlockProvenance::ObservedRead)
}

fn copy_time(millis: u64) -> String {
    // Worker admission already bounded these values. Keep the fallback free
    // of any supplied value if a caller violates that invariant.
    i64::try_from(millis)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .unwrap_or_else(|| "Unavailable".into())
}

/// Every retained or completed page keeps the Session's copy identity. The
/// Bytes route is this same Page, so byte windows need no new wire fields.
pub(crate) fn label_copy_page(page: &mut Page, copy: &CapturedCopyProvenance) {
    page.tags.push(text(copy_access_label(copy)));
    // Deferred pages carry no blocks. Their loaded projection gets the same
    // source account through ParquetSession::encode_page.
    if page.load.is_some() {
        return;
    }
    if page.id != OVERVIEW {
        page.blocks.push(properties(
            "Source",
            icon::DATA_FILE,
            vec![key(
                "Copy Revision",
                Value::revision(copy.content_revision()),
            )],
        ));
    }
}

/// The file's four headline readings, the metric strip the Overview opens
/// with: rows, Row Groups, leaf columns and stored bytes (of how many
/// uncompressed, at what ratio), each with the icon and tone of what it
/// counts. Every caption states its scope or the meaning of its count.
fn file_metrics(overview: &ParquetOverview) -> Block {
    let row_groups = Value::link(
        overview.row_group_count.to_string(),
        LinkTarget::page(ROW_GROUPS),
    );
    metrics(
        "File",
        icon::PARQUET,
        vec![
            key("Rows", count(overview.row_count))
                .with_icon(icon::RESULTS)
                .with_detail("Logical rows in this file"),
            key("Row Groups", row_groups)
                .with_icon(icon::ROW_GROUP)
                .with_detail("Physical row groups"),
            key(
                "Leaf columns",
                Value::link(
                    overview.leaf_column_count.to_string(),
                    LinkTarget::page(SCHEMA),
                ),
            )
            .with_icon(icon::SCHEMA)
            .with_detail("Primitive schema leaves"),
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
    account: &OpenAccount,
    copy: Option<&CapturedCopyProvenance>,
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
        file_metrics(overview),
        quick_look(QuickLookSubject::target()),
        match copy {
            Some(copy) => copy_source_facts(copy),
            None => properties(
                "Source",
                icon::DATA_FILE,
                vec![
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
        },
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
                key("Retained account", Value::bytes(account.retained_bytes)),
            ],
        ),
    ];
    if let Some(copy) = copy {
        blocks.insert(3, copy_source_observations(overview, copy));
        if let Some(warnings) = scoped_warnings(
            &[
                COPY_EVIDENCE_LIMITATION.into(),
                copy_undetectable_changes(copy),
            ],
            Some("Captured copy (observational)"),
        ) {
            blocks.push(warnings.with_tool(BlockTool::Properties));
        }
    }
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
    let mut rows = BoundedJsonRows::new(MAX_TABLE_ROWS, TREE_TABLE_BUDGET_BYTES);
    for node in nodes {
        if rows.is_full() {
            break;
        }
        let depth = node.depth - root_depth;
        if depth > MAX_TREE_DEPTH {
            continue;
        }
        let parent_id = node.parent.filter(|_| depth > 1).map(schema_row_id);
        let row = schema_row(node, parent_id, depth as u8, storage);
        if !rows.try_push(row) {
            break;
        }
    }
    rows.into_rows()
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

/// The Schema page `parquet.schema {}` projects: the schema's shape as a
/// metric strip, then the Columns table, one row per
/// schema node with its declaration and what its leaves store across every
/// Row Group (a group rolls up its leaves), each row opening its field page.
/// `storage` holds the Session's per-leaf accounts
/// (`prisena_parquet::leaf_column_storage`); nothing here reads the source.
/// One leaf node's stored bytes as a bar named by its path relative to
/// `root` segments, which opens its field page; `None` for a group, or a
/// leaf the accounts do not cover.
fn leaf_bar(
    node: &SchemaNode<'_>,
    root: usize,
    storage: &[LeafColumnStorage],
) -> Option<StoredBar> {
    if node.is_group() {
        return None;
    }
    let leaf = storage.get(node.leaves.start)?;
    Some(StoredBar {
        label: node.segments[root.min(node.segments.len() - 1)..].join("."),
        compressed: leaf.compressed_bytes,
        uncompressed: leaf.uncompressed_bytes,
        icon: repetition_icon(&node.field.repetition),
        link: schema_field_descriptor(&node.segments).map(LinkTarget::deferred),
        holds: Vec::new(),
    })
}

/// What each leaf column of `nodes` stores, largest first, as a page's
/// picture: the Schema's every leaf, or a group's members. `None` when the
/// accounts cover no leaf among them.
fn leaf_storage(
    title: &str,
    nodes: &[SchemaNode<'_>],
    root: usize,
    storage: &[LeafColumnStorage],
) -> Option<Block> {
    let bars = nodes
        .iter()
        .filter_map(|node| leaf_bar(node, root, storage))
        .collect::<Vec<_>>();
    (!bars.is_empty()).then(|| {
        picture(
            title,
            icon::SCHEMA,
            KeyValuesLayout::Bars,
            ranked_bars(bars, "other columns"),
        )
    })
}

pub(crate) fn schema_page(overview: &ParquetOverview, storage: &[LeafColumnStorage]) -> Page {
    let schema = &overview.schema;
    let nodes = schema_nodes(schema);
    let (storage, mismatch) = matched_storage(schema, storage);
    let rows = schema_rows(&nodes, 0, storage);
    schema_page_view(overview, &nodes, storage, mismatch, rows)
}

/// The ordinary Schema body over its already constructed nodes/rows. The
/// original Local/S3 wrapper and the named current-paid HDFS constructor share
/// this exact assembler; the latter prepays every constructor before entry.
fn schema_page_view(
    overview: &ParquetOverview,
    nodes: &[SchemaNode<'_>],
    storage: &[LeafColumnStorage],
    mismatch: Option<String>,
    rows: Vec<TreeTableRow>,
) -> Page {
    let schema = &overview.schema;
    let listed = rows.len();
    let mut blocks = vec![metrics(
        "Declared schema",
        icon::SCHEMA,
        vec![
            key("Top-level fields", count(schema.len()))
                .with_icon(icon::SCHEMA)
                .with_detail(format!("of {} declared nodes", nodes.len())),
            // The same reading as the Overview's tile, in the schema's tone.
            key("Leaf columns", count(leaf_count(schema)))
                .with_icon(icon::SCHEMA)
                .with_detail("Primitive schema leaves"),
            key("Nested groups", count(group_count(schema)))
                .with_icon(icon::TAB_GROUP)
                .with_detail("Fields containing child nodes"),
            key("Maximum depth", count(max_depth(schema)))
                .with_icon(icon::OUTLINE)
                .with_detail("Top-level fields start at 1"),
        ],
    )];
    blocks.extend(leaf_storage(
        "Compressed per leaf column",
        nodes,
        0,
        storage,
    ));
    blocks.push(schema_tree_table("Columns", rows, nodes.len()));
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
        Some(nulls) if nulls > 0 && stored.values > 0 => key("Nulls", exact(nulls))
            .with_detail_parts(vec![
                DetailPart::number((nulls as f64 / stored.values as f64 * 1_000.0).round() / 10.0),
                DetailPart::text("% of values"),
            ]),
        Some(nulls) => key("Nulls", exact(nulls)).with_detail("Reported by every Column Chunk"),
        None => key("Nulls", Value::absent("not reported")).with_detail(format!(
            "{} of {} Column Chunks report a null count",
            stored.null_count_chunks, stored.chunks
        )),
    };
    // A group's figures sum its leaves; a leaf's figures span its chunks.
    let (values, row_groups) = if node.is_group() {
        (
            format!("across {} leaf columns", stored.leaves),
            format!("{} Column Chunks", stored.chunks),
        )
    } else {
        (
            "Across all Row Groups".into(),
            "One Column Chunk per Row Group".into(),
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
        title: Some("Storage across Row Groups".into()),
        columns: vec![
            leveled("rowGroup", "Row Group", ValueKind::Link, level::ROW_GROUP),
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

/// A leaf's Column Chunk in every Row Group, in file order, each against
/// what it decodes to and opening its page: a leaf field page's picture.
fn leaf_chunk_sizes(leaf: usize, chunks: &[ColumnChunk]) -> Option<Block> {
    (!chunks.is_empty()).then(|| {
        picture(
            "Compressed per Row Group",
            icon::COLUMN_CHUNK,
            KeyValuesLayout::Series,
            row_group_series(
                chunks
                    .iter()
                    .map(|chunk| {
                        (
                            chunk.row_group,
                            StoredBar {
                                label: row_group_title(chunk.row_group),
                                compressed: chunk.compressed_bytes,
                                uncompressed: chunk.uncompressed_bytes,
                                icon: Some(icon::COLUMN_CHUNK),
                                link: Some(LinkTarget::deferred(column_chunk_descriptor(
                                    chunk.row_group,
                                    leaf,
                                    &chunk.path,
                                ))),
                                holds: counted(chunk.values, "values"),
                            },
                        )
                    })
                    .collect(),
                icon::COLUMN_CHUNK,
            ),
        )
    })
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
/// ordinal and `every` all of them, one per Row Group in file order, both
/// from the retained arena; nothing here reads the source. The picture
/// between the figures and the details draws a leaf's chunks across every
/// Row Group, or a group's member leaves largest first.
pub(crate) fn schema_field_page(
    overview: &ParquetOverview,
    storage: &[LeafColumnStorage],
    field_path: &str,
    chunks: impl FnOnce(usize) -> Option<LeafChunkWindow>,
    every: impl FnOnce(usize) -> Option<Vec<ColumnChunk>>,
) -> Option<Page> {
    let (segments, field) = find_field(&overview.schema, field_path)?;
    let descriptor = schema_field_descriptor(&segments)?;
    let nodes = schema_nodes(&overview.schema);
    let node = nodes.iter().find(|node| std::ptr::eq(node.field, field))?;
    let (storage, mismatch) = matched_storage(&overview.schema, storage);
    let rolled = stored(storage, &node.leaves);
    let joined = segments.join(".");
    schema_field_page_body(
        SchemaFieldBody {
            descriptor,
            node,
            nodes: &nodes,
            storage,
            mismatch,
            rolled,
            joined,
        },
        None,
        chunks,
        every,
    )
}

/// Prepared ordinary field-page inputs. The funded HDFS path keeps every
/// value behind its current invoice, supplying already paid bounded members.
struct SchemaFieldBody<'a, 's> {
    descriptor: PageDescriptor,
    node: &'a SchemaNode<'s>,
    nodes: &'a [SchemaNode<'s>],
    storage: &'a [LeafColumnStorage],
    mismatch: Option<String>,
    rolled: Option<Stored>,
    joined: String,
}
fn schema_field_page_body(
    input: SchemaFieldBody<'_, '_>,
    prepared_members: Option<Vec<TreeTableRow>>,
    chunks: impl FnOnce(usize) -> Option<LeafChunkWindow>,
    every: impl FnOnce(usize) -> Option<Vec<ColumnChunk>>,
) -> Option<Page> {
    let SchemaFieldBody {
        descriptor,
        node,
        nodes,
        storage,
        mismatch,
        rolled,
        joined,
    } = input;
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
        let rows = prepared_members.unwrap_or_else(|| schema_rows(members, node.depth, storage));
        if rows.len() < members.len() {
            notes.push(format!(
                "The Members table lists the first {} of {} fields below this group; the Outline lists every field.",
                rows.len(),
                members.len()
            ));
        }
        blocks.extend(leaf_storage(
            "Compressed per member",
            members,
            node.depth,
            storage,
        ));
        blocks.push(schema_tree_table("Members", rows, members.len()));
        notes.extend(statistics_warnings(
            storage.get(node.leaves.clone()).unwrap_or_default(),
        ));
    } else {
        let leaf = node.leaves.start;
        let window = chunks(leaf)?;
        // The picture is the page's overview, not its evidence: a run the
        // arena cannot gather leaves the page its figures and its table.
        if let Some(all) = every(leaf) {
            blocks.extend(leaf_chunk_sizes(leaf, &all));
        }
        blocks.push(storage_table(&joined, leaf, &window));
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

/// The middle of `values`, the mean of the two middle ones for an even
/// count; `None` for none. Sorts `values`.
fn median(values: &mut [u64]) -> Option<f64> {
    values.sort_unstable();
    let middle = values.len() / 2;
    match values.len() {
        0 => None,
        length if length % 2 == 1 => Some(values[middle] as f64),
        _ => Some((values[middle - 1] as f64 + values[middle] as f64) / 2.0),
    }
}

/// A figure's caption stating the least and the most of its parts.
fn span(least: DetailPart, most: DetailPart) -> Vec<DetailPart> {
    vec![
        DetailPart::text("min "),
        least,
        DetailPart::text(" · max "),
        most,
    ]
}

/// How the file's Row Groups are sized and what they declare, as the
/// listing's figures: what a typical Row Group holds and stores, between
/// its least and most, how much of the file's Column Chunks the page
/// indexes cover, and how many Row Groups declare a sort order. None of
/// them is the Overview's whole restated (ADR-0177); a file without Row
/// Groups draws none.
fn row_group_figures(groups: &[RowGroup]) -> Option<Block> {
    let mut rows = groups.iter().map(|group| group.rows).collect::<Vec<_>>();
    let mut stored = groups
        .iter()
        .map(|group| group.compressed_bytes)
        .collect::<Vec<_>>();
    let median_rows = median(&mut rows)?;
    let median_stored = median(&mut stored)?;
    let chunks = groups.iter().map(|group| group.columns).sum::<usize>();
    let indexed = groups
        .iter()
        .map(|group| group.index_coverage * group.columns as f64)
        .sum::<f64>();
    let sorted = groups
        .iter()
        .filter(|group| group.sorting.as_ref().is_some_and(|keys| !keys.is_empty()))
        .count();
    let (least, most) = (stored[0], stored[stored.len() - 1]);
    Some(metrics(
        "Row Groups",
        icon::ROW_GROUP,
        vec![
            key("Median rows", Value::number(median_rows))
                .with_icon(icon::RESULTS)
                .with_detail_parts(span(
                    DetailPart::number(rows[0] as f64),
                    DetailPart::number(rows[rows.len() - 1] as f64),
                )),
            key(
                "Median compressed",
                Value::bytes(median_stored.round() as u64),
            )
            .with_icon(icon::DATA_FILE)
            .with_detail_parts(span(DetailPart::bytes(least), DetailPart::bytes(most))),
            key(
                "Page indexes",
                if chunks == 0 {
                    Value::absent("no Column Chunks")
                } else {
                    coverage(indexed / chunks as f64)
                },
            )
            .with_icon(icon::PAGE_INDEX)
            .with_detail_parts(of_whole(chunks, "Column Chunks")),
            key("Sorted", count(sorted))
                .with_icon(icon::ROW_GROUP)
                .with_detail_parts(of_whole(groups.len(), "Row Groups")),
        ],
    ))
}

/// Every Row Group's stored bytes against their decoded size, in file
/// order: the Row Groups listing's picture.
fn row_group_sizes(groups: &[RowGroup]) -> Option<Block> {
    (!groups.is_empty()).then(|| {
        picture(
            "Compressed per Row Group",
            icon::ROW_GROUP,
            KeyValuesLayout::Series,
            row_group_series(
                groups
                    .iter()
                    .map(|group| {
                        (
                            group.ordinal,
                            StoredBar {
                                label: row_group_title(group.ordinal),
                                compressed: group.compressed_bytes,
                                uncompressed: group.uncompressed_bytes,
                                icon: Some(icon::ROW_GROUP),
                                link: Some(LinkTarget::deferred(row_group_descriptor(
                                    group.ordinal,
                                ))),
                                holds: counted(group.rows, "rows"),
                            },
                        )
                    })
                    .collect(),
                icon::ROW_GROUP,
            ),
        )
    })
}

/// The Row Groups page `parquet.row-groups {offset, limit}` projects: how
/// the file's Row Groups (`groups`, every one in file order) are sized, a
/// picture of them, and one window of them.
pub(crate) fn row_groups_page(page: &RowGroupPage, groups: &[RowGroup]) -> Page {
    row_groups_page_view(page.offset, page.limit, page.total, &page.items, groups)
}
pub(crate) fn row_groups_page_view(
    offset: usize,
    limit: usize,
    total: usize,
    window: &[RowGroup],
    groups: &[RowGroup],
) -> Page {
    let rows = window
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
        offset,
        rows.len(),
        limit.max(1),
        total,
    );
    Page {
        id: ROW_GROUPS.into(),
        title: "Row Groups".into(),
        icon: Some(icon::ROW_GROUP.into()),
        breadcrumbs: vec![crumb("Row Groups", icon::ROW_GROUP)],
        tags: Vec::new(),
        blocks: row_group_figures(groups)
            .into_iter()
            .chain(row_group_sizes(groups))
            .chain([Block::Table {
                title: Some("Row Groups".into()),
                columns: vec![
                    leveled("ordinal", "Row Group", ValueKind::Link, level::ROW_GROUP),
                    column("rows", "Rows", ValueKind::Number),
                    column("compressed", "Compressed", ValueKind::Bytes),
                    column("uncompressed", "Uncompressed", ValueKind::Bytes),
                    column("ratio", "Ratio", ValueKind::CompressionRatio),
                    column("offset", "File offset", ValueKind::Bytes),
                    column("index", "Page indexes", ValueKind::Coverage),
                    column("bloom", "Bloom filters", ValueKind::Coverage),
                    column("sorting", "Sorting", ValueKind::SortOrder),
                ],
                offset: Some(offset as u64),
                total: Some(total as u64),
                rows,
                more,
                previous,
                tool: None,
                icon: Some(icon::ROW_GROUP.into()),
                tone: None,
                provenance: None,
            }])
            .collect(),
        load: None,
        detail: None,
        kind: Some(kind::ROW_GROUPS.into()),
        actions: Vec::new(),
    }
}

/// Lazily listed Row Groups: one window, each listing its Column Chunks.
pub(crate) fn row_group_outline(page: &RowGroupPage) -> (Vec<OutlineNode>, Option<OperationRef>) {
    row_group_outline_view(page.offset, page.limit, page.total, &page.items)
}
/// Borrow only retained plain evidence; the HDFS caller prepays the complete
/// named constructor census before invoking this same presentation grammar.
pub(super) fn row_group_outline_view(
    offset: usize,
    limit: usize,
    total: usize,
    groups: &[RowGroup],
) -> (Vec<OutlineNode>, Option<OperationRef>) {
    let nodes = groups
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
    let end = offset + nodes.len();
    let more = (end < total).then(|| {
        operation(
            "parquet.row-groups",
            json!({ "offset": end, "limit": limit.max(1), "outline": true }),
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

/// A Row Group's figures: the rows it holds, its Column Chunks and their
/// physical Pages, and what it stores.
fn row_group_metrics(group: &RowGroup, pages: Option<PageCount>) -> Block {
    metrics(
        "Row Group",
        icon::ROW_GROUP,
        vec![
            key("Rows", count(group.rows))
                .with_icon(icon::RESULTS)
                .with_detail("Logical rows in this Row Group"),
            key("Column Chunks", count(group.columns))
                .with_icon(icon::COLUMN_CHUNK)
                .with_detail("One per leaf column"),
            pages_figure(pages),
            compressed_figure(group.compressed_bytes, group.uncompressed_bytes),
        ],
    )
}

/// The Row Group page `parquet.column-chunks {rowGroup, offset, limit}`
/// projects: the Row Group's figures (`pages` counts its retained physical
/// Pages), its Structure overview, its facts, a window of its Column
/// Chunks and its rows.
pub(crate) fn row_group_page(
    group: &RowGroup,
    chunks: &ColumnChunkPage,
    pages: Option<PageCount>,
) -> Page {
    row_group_page_view(
        group,
        chunks.offset,
        chunks.limit,
        chunks.total,
        &chunks.items,
        pages,
    )
}
pub(crate) fn row_group_page_view(
    group: &RowGroup,
    offset: usize,
    limit: usize,
    total: usize,
    chunks: &[ColumnChunk],
    pages: Option<PageCount>,
) -> Page {
    let ordinal = group.ordinal;
    let rows = chunks
        .iter()
        .map(|chunk| {
            vec![
                deferred(
                    &chunk.path,
                    column_chunk_descriptor(ordinal, chunk.ordinal, &chunk.path),
                ),
                count(chunk.ordinal),
                // The stored type flows into the type it means.
                Value::joined(
                    vec![
                        physical_type(&chunk.physical_type, chunk.physical_type_family),
                        logical_type(&chunk.logical_type, chunk.logical_type_family),
                    ],
                    ListJoint::Flow,
                ),
                count(chunk.values),
                Value::bytes(chunk.compressed_bytes),
                Value::bytes(chunk.uncompressed_bytes),
                ratio(chunk.uncompressed_bytes, chunk.compressed_bytes),
                codec_value(&chunk.codec),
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
        offset,
        rows.len(),
        limit.max(1),
        total,
    );
    let mut blocks = vec![
        row_group_metrics(group, pages),
        quick_look(QuickLookSubject::ParquetRowGroup { row_group: ordinal }),
    ];
    blocks.extend(row_group_facts(group));
    blocks.push(Block::Table {
        title: Some("Column Chunks".into()),
        columns: vec![
            leveled("path", "Column", ValueKind::Link, level::COLUMN_CHUNK),
            column("ordinal", "#", ValueKind::Number),
            column("type", "Physical → Logical", ValueKind::List),
            column("values", "Values", ValueKind::Number),
            column("compressed", "Compressed", ValueKind::Bytes),
            column("uncompressed", "Uncompressed", ValueKind::Bytes),
            column("ratio", "Ratio", ValueKind::CompressionRatio),
            column("codec", "Codec", ValueKind::Text),
            column("min", "Minimum", ValueKind::Code),
            column("max", "Maximum", ValueKind::Code),
            column("index", "Column index", ValueKind::Status),
            column("dataOffset", "Data offset", ValueKind::Bytes),
        ],
        offset: Some(offset as u64),
        total: Some(total as u64),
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
    column_chunk_outline_view(
        chunks.row_group,
        chunks.offset,
        chunks.limit,
        chunks.total,
        &chunks.items,
    )
}
pub(crate) fn column_chunk_outline_view(
    row_group: usize,
    offset: usize,
    limit: usize,
    total: usize,
    chunks: &[ColumnChunk],
) -> (Vec<OutlineNode>, Option<OperationRef>) {
    let nodes = chunks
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
    let end = offset + nodes.len();
    let more = (end < total).then(|| {
        operation(
            "parquet.column-chunks",
            json!({ "rowGroup": row_group, "offset": end, "limit": limit.max(1), "outline": true }),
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

/// A Column Chunk's figures: the values it holds and how many are null,
/// its physical Pages and what it stores. `dictionary` says whether its
/// first Page is its dictionary, which a window past it cannot show.
fn column_chunk_metrics(chunk: &ColumnChunk, pages: usize, dictionary: bool) -> Block {
    metrics(
        "Column Chunk",
        icon::COLUMN_CHUNK,
        vec![
            key("Values", count(chunk.values))
                .with_icon(icon::RESULTS)
                .with_detail("Values, including nulls"),
            nulls_figure(chunk.null_count, Some(chunk.values)),
            pages_figure(Some(PageCount {
                pages,
                dictionaries: usize::from(dictionary),
            })),
            compressed_figure(chunk.compressed_bytes, chunk.uncompressed_bytes),
        ],
    )
}

/// The Column Chunk page `parquet.pages {rowGroup, column, offset, limit}`
/// projects: the chunk's figures (`dictionary` says whether its first Page
/// is its dictionary), its Structure overview, its facts, a window of its
/// physical Pages and its rows.
pub(crate) fn column_chunk_page(
    chunk: &ColumnChunk,
    pages: &ParquetPagePage,
    dictionary: bool,
) -> Page {
    column_chunk_page_view(
        chunk,
        pages.offset,
        pages.limit,
        pages.total,
        &pages.items,
        &pages.warnings,
        dictionary,
    )
}
pub(crate) fn column_chunk_page_view(
    chunk: &ColumnChunk,
    offset: usize,
    limit: usize,
    total: usize,
    pages: &[ParquetPage],
    warnings: &[String],
    dictionary: bool,
) -> Page {
    let (row_group, column_ordinal) = (chunk.row_group, chunk.ordinal);
    let path = chunk.path.as_str();
    let rows = pages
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
                page.encoding
                    .as_deref()
                    .map_or_else(|| Value::absent("not reported"), encoding_value),
                optional_count(page.data_page_ordinal, "not a Data Page"),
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
        offset,
        rows.len(),
        limit.max(1),
        total,
    );
    let mut blocks = vec![
        column_chunk_metrics(chunk, total, dictionary),
        quick_look(QuickLookSubject::ParquetColumnChunk {
            row_group,
            column: column_ordinal,
        }),
    ];
    blocks.extend(column_chunk_facts(chunk));
    // What reading this chunk's Page headers could not settle.
    blocks.extend(scoped_warnings(warnings, Some("Page metadata read")));
    blocks.push(Block::Table {
        title: Some("Physical Pages".into()),
        columns: vec![
            leveled("ordinal", "Page", ValueKind::Link, level::PAGE),
            column("kind", "Page kind", ValueKind::Text),
            column("encoding", "Encoding", ValueKind::Text),
            column("dataOrdinal", "Data Page ordinal", ValueKind::Number),
            column("rows", "Logical rows", ValueKind::Code),
            column("values", "Values", ValueKind::Number),
            column("compressed", "Compressed", ValueKind::Bytes),
            column("uncompressed", "Uncompressed", ValueKind::Bytes),
            column("header", "Header", ValueKind::Bytes),
            column("offset", "File offset", ValueKind::Bytes),
            column("preview", "Preview", ValueKind::Link),
        ],
        offset: Some(offset as u64),
        total: Some(total as u64),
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
    page_outline_view(chunk, pages.offset, pages.limit, pages.total, &pages.items)
}
pub(crate) fn page_outline_view(
    chunk: &ColumnChunk,
    offset: usize,
    limit: usize,
    total: usize,
    pages: &[ParquetPage],
) -> (Vec<OutlineNode>, Option<OperationRef>) {
    let (row_group, column_ordinal) = (chunk.row_group, chunk.ordinal);
    let nodes = pages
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
    let end = offset + nodes.len();
    let more = (end < total).then(|| {
        operation(
            "parquet.pages",
            json!({ "rowGroup": row_group, "column": column_ordinal, "offset": end, "limit": limit.max(1), "outline": true }),
        )
    });
    (nodes, more)
}

// ---------------------------------------------------------------------------
// Page
// ---------------------------------------------------------------------------

/// The live read that completes a Page's page with its Page Detail
/// (ADR-0160): the Page's header read again, its stored payload and its
/// decoded positions.
fn page_detail_read(row_group: usize, column: usize, page: usize) -> OperationRef {
    operation(
        "parquet.page-introspect",
        json!({ "rowGroup": row_group, "column": column, "page": page }),
    )
}

/// A physical Page's figures: the rows it holds (its logical row range as
/// the caption, where one is established), its values and how many are
/// null, and what it stores. A Dictionary Page holds no rows.
fn physical_page_metrics(page: &ParquetPage) -> Block {
    let rows = match page.row_count.or(page.num_rows) {
        Some(rows) => key("Rows", count(rows)),
        None if matches!(page.kind, ParquetPageKind::Dictionary) => {
            key("Rows", Value::absent("not a Data Page"))
        }
        None => key("Rows", Value::absent("not reported")),
    };
    let rows = match (page.first_row_index, page.row_count) {
        (Some(first), Some(count)) if count > 0 => rows.with_detail_parts(vec![
            DetailPart::number(first as f64),
            DetailPart::text("–"),
            DetailPart::number((first + count - 1) as f64),
        ]),
        _ => rows.with_detail(match page.kind {
            ParquetPageKind::Dictionary => "Dictionary entries have no rows",
            _ if page.row_count.or(page.num_rows).is_some() => "Logical rows in this Page",
            _ => "Logical row count unavailable",
        }),
    };
    metrics(
        "Physical Page",
        icon::PAGE,
        vec![
            rows.with_icon(icon::RESULTS),
            key("Values", optional_count(page.num_values, "not reported"))
                .with_icon(icon::RESULTS)
                .with_detail(match page.kind {
                    ParquetPageKind::Dictionary => "Dictionary entries",
                    _ if page.num_values.is_some() => "Values, including nulls",
                    _ => "Value count not reported",
                }),
            nulls_figure(page.num_nulls, page.num_values),
            compressed_figure(page.compressed_bytes, page.uncompressed_bytes),
        ],
    )
}

/// Where a physical Page's bytes go, its picture: its header and stored
/// payload as the file holds them, then the payload decoded — one reading
/// until the detail read lays it out, then each codec-decoded section
/// against the whole decoded payload.
fn page_bytes(
    chunk: &ColumnChunk,
    page: &ParquetPage,
    detail: Option<&ParquetPageDetail>,
) -> Block {
    // Each part under the mark its Bytes page names it by (ADR-0178).
    let mut rows = vec![
        key("Header", Value::bytes(page.header_bytes)).with_icon(icon::BYTE_HEADER),
        key("Stored payload", Value::bytes(page.compressed_bytes))
            .with_icon(icon::BYTES)
            .with_detail(label_of(&chunk.codec)),
    ];
    let sections = detail.map_or(&[][..], |detail| detail.layout.sections.as_slice());
    if sections.is_empty() {
        rows.push(
            key("Decoded payload", Value::bytes(page.uncompressed_bytes)).with_icon(icon::BYTES),
        );
    } else {
        rows.extend(sections.iter().map(|section| {
            key(
                section_kind(section.kind),
                Value::bytes_of(section.byte_length, page.uncompressed_bytes),
            )
            .with_icon(section_icon(section.kind))
        }));
    }
    picture("Page bytes", icon::PAGE, KeyValuesLayout::Bars, rows)
}

/// The Page page. Its retained projection, `parquet.pages {rowGroup, column,
/// page}`, reads nothing: it states the physical Page's retained facts and
/// its rows when it holds logical rows, and names the Page's detail read
/// (ADR-0160). That read, `parquet.page-introspect`, returns the page whole
/// with `detail`: the decoded header's and storage's facts join the Page's,
/// each stated once, and the page gains the stored byte sample, the value
/// provenance, the codec-decoded payload layout and the decoded physical
/// entries, which the Physical entries Tool presents.
pub(crate) fn physical_page_page(
    chunk: &ColumnChunk,
    page: &ParquetPage,
    detail: Option<&ParquetPageDetail>,
) -> Page {
    let (row_group, column_ordinal) = (chunk.row_group, chunk.ordinal);
    let path = chunk.path.as_str();
    let header = detail.map(|detail| &detail.header);
    let mut identity = vec![key("Column path", Value::path(text_of(path))).lead()];
    if let Some(detail) = detail {
        identity.push(key(
            "Physical type",
            physical_type(&detail.physical_type, detail.physical_type_family),
        ));
    }
    identity.extend([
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
    ]);
    if let Some(sorted) = header.and_then(|header| header.dictionary_sorted) {
        identity.push(key("Dictionary sorted", yes_no(sorted)));
    }
    let mut layout = vec![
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
    ];
    if let Some(crc) = header.and_then(|header| header.crc) {
        layout.push(key("Declared CRC", Value::code(crc.to_string())).trace());
    }
    let mut blocks = vec![
        physical_page_metrics(page),
        page_bytes(chunk, page, detail),
        properties("Page identity", icon::PAGE, identity),
        properties("Physical layout", icon::DATA_FILE, layout).with_tone(BlockTone::File),
    ];
    if let Some(detail) = detail {
        blocks.push(stored_payload_facts(detail));
        blocks.push(levels(detail));
    }
    blocks.extend([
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
            // A reason only where there is one: why the preview is unavailable.
            std::iter::once(
                key(
                    "Preview",
                    if page.preview_available {
                        Value::status("Available", StatusTone::Positive)
                    } else {
                        Value::status("Unavailable", StatusTone::Neutral)
                    },
                )
                .lead(),
            )
            .chain(
                page.preview_unavailable_reason
                    .as_deref()
                    .filter(|_| !page.preview_available)
                    .map(|reason| key("Reason", text(reason))),
            )
            .collect(),
        ),
    ]);
    if let Some(detail) = detail {
        blocks.extend(page_detail_blocks(chunk, page, detail));
    }
    let scope = json!({ "kind": "page", "rowGroup": row_group, "column": column_ordinal, "page": page.ordinal });
    // The Page's own read, offered from its subject bar: its rows, when it
    // holds logical rows.
    let mut actions = Vec::new();
    if page.preview_available {
        blocks.push(preview_rows(
            "Logical rows of this Page",
            scope.clone(),
            None,
        ));
        actions.push(preview_action(scope));
    }
    // What the detail read could not settle is the page's boundary.
    if let Some(detail) = detail {
        blocks.extend(scoped_warnings(&detail.warnings, Some("Page detail")));
    }
    // The subject bar's eyebrow says what the page is about, a physical Page
    // (the descriptor's kind), and its tag which kind of Page, after its mark;
    // the kind as the eyebrow too printed it twice on one bar.
    Page {
        tags: vec![page_kind_value(page.kind)],
        actions,
        detail: detail
            .is_none()
            .then(|| page_detail_read(row_group, column_ordinal, page.ordinal)),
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

/// The mark a codec-decoded payload section is named by, as the Workbench
/// names a part of that tone: the cardinality a level stream records, the
/// values, or their dictionary.
fn section_icon(kind: PagePayloadSectionKind) -> &'static str {
    match kind {
        PagePayloadSectionKind::RepetitionLevels => icon::FIELD_REPEATED,
        PagePayloadSectionKind::DefinitionLevels => icon::FIELD_OPTIONAL,
        PagePayloadSectionKind::EncodedValues => icon::BYTE_VALUES,
        PagePayloadSectionKind::DictionaryValues => icon::BYTE_DICTIONARY,
    }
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

/// The codec-decoded payload sections laid over `length` payload bytes that
/// begin `base` bytes into a view, keeping only the sections `keep` admits:
/// each section's range in order, and every byte no admitted section claims
/// as one unmapped range, so the tints account for the whole payload.
fn section_ranges(
    detail: &ParquetPageDetail,
    base: u64,
    length: u64,
    keep: impl Fn(PagePayloadSectionKind) -> bool,
) -> Vec<ByteSegment> {
    let mut sections = detail
        .layout
        .sections
        .iter()
        .filter(|section| keep(section.kind))
        .collect::<Vec<_>>();
    sections.sort_by_key(|section| section.decompressed_offset);
    let unmapped = |offset: u64, end: u64| {
        ByteSegment::new(
            "Unmapped payload bytes",
            base + offset,
            end - offset,
            ByteTone::Opaque,
        )
        .with_facts(vec![ByteFact::new(
            "Decoded as",
            Value::absent("Not in any decoded section"),
        )])
    };
    let mut ranges = Vec::new();
    let mut cursor = 0;
    for section in sections {
        let start = section.decompressed_offset.clamp(cursor, length);
        let end = section
            .decompressed_offset
            .saturating_add(section.byte_length)
            .min(length);
        if start > cursor {
            ranges.push(unmapped(cursor, start));
            cursor = start;
        }
        if end > start {
            ranges.push(
                ByteSegment::new(
                    section_kind(section.kind),
                    base + start,
                    end - start,
                    section_tone(section.kind),
                )
                .with_facts(section_facts(detail, section)),
            );
            cursor = end;
        }
    }
    if cursor < length {
        ranges.push(unmapped(cursor, length));
    }
    // One range per section and one per gap between them stays within the
    // bound the four section kinds allow.
    ranges.truncate(prisena_model::document::MAX_BYTE_SEGMENTS);
    ranges
}

/// The named ranges of a Page's bytes as the file stores them, header
/// first. A payload stored as it decodes is tinted section by section; a
/// payload a codec compressed is one opaque range under its codec, since its
/// sections exist only once decoded (ADR-0041) — except a Data Page V2's
/// level streams, which the format stores uncompressed ahead of its values,
/// at the offsets they decode to.
fn stored_ranges(page: &ParquetPage, detail: &ParquetPageDetail) -> Vec<ByteSegment> {
    let header = page.header_bytes;
    let payload = page.compressed_bytes;
    let mut ranges = vec![
        ByteSegment::new("Page header", 0, header, ByteTone::Header)
            .with_facts(header_facts(page, detail)),
    ];
    if payload == 0 {
        return ranges;
    }
    let storage = &detail.storage;
    if !storage.compression_applied {
        ranges.extend(section_ranges(detail, header, payload, |_| true));
        return ranges;
    }
    let levels = |kind| {
        matches!(
            kind,
            PagePayloadSectionKind::RepetitionLevels | PagePayloadSectionKind::DefinitionLevels
        )
    };
    let stored_levels = if page.kind == ParquetPageKind::DataPageV2 {
        detail
            .layout
            .sections
            .iter()
            .filter(|section| levels(section.kind))
            .map(|section| section.decompressed_offset + section.byte_length)
            .max()
            .filter(|end| *end < payload)
            .unwrap_or(0)
    } else {
        0
    };
    ranges.extend(section_ranges(detail, header, stored_levels, levels));
    let codec = label_of(&storage.codec);
    let label = label_of(&if stored_levels > 0 {
        format!("{codec}-compressed values")
    } else {
        format!("{codec}-compressed payload")
    });
    let stored = payload - stored_levels;
    ranges.push(
        ByteSegment::new(label, header + stored_levels, stored, ByteTone::Opaque).with_facts(vec![
            ByteFact::new("Codec", codec_value(&storage.codec)),
            ByteFact::new(
                "Stored",
                Value::bytes_of(
                    stored,
                    page.uncompressed_bytes.saturating_sub(stored_levels),
                ),
            ),
            ByteFact::new(
                "Compression ratio",
                ratio(page.uncompressed_bytes - stored_levels, stored),
            ),
        ]),
    );
    ranges
}

/// What the Page header decodes to as a whole: its Page kind, its length
/// and how many fields the decoder read in it, or why that is not stated.
fn header_facts(page: &ParquetPage, detail: &ParquetPageDetail) -> Vec<ByteFact> {
    let fields = match &detail.header.fields {
        PageHeaderFields::Recorded { fields } => count(
            fields
                .iter()
                .filter(|field| field.name != PageHeaderFieldName::Stop)
                .count(),
        ),
        PageHeaderFields::Unrecorded { message } => Value::absent(label_of(message)),
    };
    vec![
        ByteFact::new("Page kind", page_kind_value(page.kind)),
        ByteFact::new("Length", Value::bytes(page.header_bytes)),
        ByteFact::new("Fields", fields),
    ]
}

/// What Page Detail decoded a payload section to: facts of the whole
/// section, never of one byte in it (ADR-0041).
fn section_facts(detail: &ParquetPageDetail, section: &PagePayloadSection) -> Vec<ByteFact> {
    let header = &detail.header;
    let mut facts = Vec::new();
    if let Some(encoding) = &section.encoding {
        facts.push(ByteFact::new("Encoding", encoding_value(encoding)));
    }
    let physical = || {
        ByteFact::new(
            "Physical type",
            physical_type(&detail.physical_type, detail.physical_type_family),
        )
    };
    match section.kind {
        PagePayloadSectionKind::RepetitionLevels => {
            facts.push(ByteFact::new(
                "Max level",
                count(detail.max_repetition_level),
            ));
        }
        PagePayloadSectionKind::DefinitionLevels => {
            facts.push(ByteFact::new(
                "Max level",
                count(detail.max_definition_level),
            ));
        }
        PagePayloadSectionKind::EncodedValues => {
            facts.push(physical());
            facts.push(ByteFact::new(
                "Declared values",
                optional_count(header.num_values, "not reported"),
            ));
            if let Some(nulls) = header.num_nulls {
                facts.push(ByteFact::new("Declared nulls", count(nulls)));
            }
        }
        PagePayloadSectionKind::DictionaryValues => {
            facts.push(physical());
            facts.push(ByteFact::new(
                "Entries",
                optional_count(header.num_values, "not reported"),
            ));
            if let Some(sorted) = header.dictionary_sorted {
                facts.push(ByteFact::new("Sorted", yes_no(sorted)));
            }
        }
    }
    facts
}

/// The Page header's fields where the decoder read them (ADR-0178), at the
/// On disk view's offsets, which start at the header's first byte. A stop
/// byte is named by the structure it ends.
fn header_byte_fields(detail: &ParquetPageDetail) -> Vec<ByteField> {
    let PageHeaderFields::Recorded { fields } = &detail.header.fields else {
        return Vec::new();
    };
    // The last field read at each depth: a stop's structure is the one
    // before it a level up.
    let mut opened: Vec<&str> = Vec::new();
    fields
        .iter()
        .map(|field| {
            let depth = usize::from(field.depth);
            let label = match field.name {
                PageHeaderFieldName::Defined { name } => {
                    opened.truncate(depth - 1);
                    opened.push(name);
                    name.to_owned()
                }
                PageHeaderFieldName::Undefined { id, wire_type } => {
                    format!("Unknown field {id} ({wire_type})")
                }
                PageHeaderFieldName::Stop => match depth.checked_sub(2) {
                    Some(parent) => {
                        format!("End of {}", opened.get(parent).unwrap_or(&"structure"))
                    }
                    None => "End of PageHeader".to_owned(),
                },
            };
            ByteField {
                label,
                depth: field.depth,
                offset: field.offset,
                length: field.length,
                value: field
                    .value
                    .as_ref()
                    .map(|value| header_field_value(field.name, value)),
            }
        })
        .collect()
}

/// A header field's value as the decoder read it: a checksum as the
/// unsigned number the Page's other header facts state, an enum as its
/// name beside its number.
fn header_field_value(name: PageHeaderFieldName, value: &PageHeaderFieldValue) -> Value {
    match *value {
        PageHeaderFieldValue::Integer { value }
            if name == (PageHeaderFieldName::Defined { name: "crc" }) =>
        {
            Value::code((value as i32 as u32).to_string())
        }
        PageHeaderFieldValue::Integer { value } if value.unsigned_abs() <= MAX_EXACT_INTEGER => {
            Value::number(value as f64)
        }
        PageHeaderFieldValue::Integer { value } => Value::code(value.to_string()),
        PageHeaderFieldValue::Enum {
            value,
            name: Some(name),
        } => Value::code(format!("{name} ({value})")),
        PageHeaderFieldValue::Enum { value, name: None } => Value::code(value.to_string()),
        PageHeaderFieldValue::Boolean { value } => Value::boolean(value),
        PageHeaderFieldValue::Binary { length } => Value::bytes(length),
    }
}

/// The physical Page's bytes as the reader browses them whole (ADR-0178):
/// as the file stores them, from its header's first byte through its stored
/// payload's last, each byte at its file offset too, and, where a codec
/// compressed the payload, as the codec decodes it, at offsets of its own.
/// Each view's first window came with the detail read; a longer view reads
/// its other windows through `parquet.page-bytes`, which addresses the Page
/// by its ordinals and a window of the fixed grid, never by an offset.
fn page_byte_views(chunk: &ColumnChunk, page: &ParquetPage, detail: &ParquetPageDetail) -> Block {
    let read = |view: &str, length: u64| {
        (length > BYTE_WINDOW_BYTES).then(|| {
            operation(
                "parquet.page-bytes",
                json!({ "rowGroup": chunk.row_group, "column": chunk.ordinal, "page": page.ordinal, "view": view }),
            )
        })
    };
    let stored = page.header_bytes + page.compressed_bytes;
    let mut views = vec![ByteView {
        label: "On disk".into(),
        offset_label: "Page offset".into(),
        length: stored,
        file_offset: Some(page.offset),
        ranges: stored_ranges(page, detail),
        fields: header_byte_fields(detail),
        first_window: Some(hex_of(&detail.storage.on_disk_first_window)),
        read: read("stored", stored),
        unavailable: None,
    }];
    // A payload stored as it decodes has one view: its bytes on disk are
    // already its decoded bytes.
    if detail.storage.compression_applied {
        let decoded = |length| ByteView {
            label: "Decompressed".into(),
            offset_label: "Payload offset".into(),
            length,
            file_offset: None,
            ranges: Vec::new(),
            fields: Vec::new(),
            first_window: None,
            read: None,
            unavailable: None,
        };
        views.push(match &detail.decoded_payload {
            PageDecodedPayload::Available {
                length,
                first_window,
            } => ByteView {
                ranges: section_ranges(detail, 0, *length, |_| true),
                first_window: Some(hex_of(first_window)),
                read: read("decoded", *length),
                ..decoded(*length)
            },
            PageDecodedPayload::Unavailable { message } => ByteView {
                unavailable: Some(text_of(message)),
                ..decoded(page.uncompressed_bytes)
            },
        });
    }
    Block::Bytes {
        title: Some("Bytes".into()),
        views,
        tool: None,
        icon: Some(icon::BYTES.into()),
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

/// How the Page's payload is stored: its codec and whether it was applied.
fn stored_payload_facts(detail: &ParquetPageDetail) -> Block {
    let storage = &detail.storage;
    let mut rows = vec![
        key("Codec", codec_value(&storage.codec)).lead(),
        key("Compression applied", yes_no(storage.compression_applied)),
    ];
    if let Some(compressed) = detail.header.v2_values_compressed {
        rows.push(key("V2 values compressed", yes_no(compressed)));
    }
    properties("Stored payload", icon::DATA_FILE, rows).with_tone(BlockTone::File)
}

/// How the Page's values nest and which are present: its column's maximum
/// levels, and the encodings of the level streams its header declares.
fn levels(detail: &ParquetPageDetail) -> Block {
    let header = &detail.header;
    let mut rows = vec![
        key(
            "Maximum repetition level",
            count(detail.max_repetition_level.max(0) as u64),
        ),
        key(
            "Maximum definition level",
            count(detail.max_definition_level.max(0) as u64),
        ),
    ];
    for (label, encoding) in [
        (
            "Repetition-level encoding",
            &header.repetition_level_encoding,
        ),
        (
            "Definition-level encoding",
            &header.definition_level_encoding,
        ),
    ] {
        if let Some(encoding) = encoding {
            rows.push(key(label, encoding_value(encoding)));
        }
    }
    properties("Levels", icon::SCHEMA, rows)
}

/// What the Page's detail read adds to its page: the stored byte sample,
/// the value provenance, the codec-decoded payload layout and the decoded
/// physical entries, which the Physical entries Tool presents. Decoded
/// positions are physical entries, never logical rows.
fn page_detail_blocks(
    chunk: &ColumnChunk,
    page: &ParquetPage,
    detail: &ParquetPageDetail,
) -> Vec<Block> {
    let header = &detail.header;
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
        provenance.push(key(
            "Definition-level stream",
            not_reported(&header.definition_level_encoding),
        ));
    }
    provenance.push(key(
        "Page value stream",
        not_reported(&header.value_encoding),
    ));
    provenance.push(key(
        "Decoded value",
        physical_type(&detail.physical_type, detail.physical_type_family),
    ));

    let mut blocks = vec![
        page_byte_views(chunk, page, detail),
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
        title: Some("Codec-decoded Page payload layout".into()),
        columns: vec![
            leveled("section", "Payload section", ValueKind::Text, level::PAGE),
            column("encoding", "Encoding", ValueKind::Text),
            leveled(
                "offset",
                "Decompressed offset",
                ValueKind::Bytes,
                level::PAGE,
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
            let mut columns = vec![leveled(
                "position",
                "Entry position",
                ValueKind::Number,
                level::PAGE,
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
    blocks
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use prisena_model::document::{DocumentOutlineResultV1, DocumentPageResultV1, TreeNode};
    use prisena_parquet::{
        ParquetOpenBudget, ParquetSubject, get_column_chunks, get_parquet_pages, get_row_groups,
        inspect_parquet_file_with_policy, inspect_parquet_page_detail, leaf_column_storage,
        parquet_arrow_schema,
    };

    use super::*;

    fn demo() -> (ParquetSubject, ParquetOverview) {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../test-data/prisena-demo.parquet");
        inspect_parquet_file_with_policy(&path, 0, &ParquetOpenBudget::default()).unwrap()
    }

    fn account(subject: &ParquetSubject) -> OpenAccount {
        OpenAccount {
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
    fn captured_copy_source_facts_state_the_two_evidence_layers_without_local_identity() {
        use crate::source::{apply_copy_provenance, copy_fixture};
        use prisena_format_worker_runtime::{
            CapturedCopyLengthBasis, CapturedCopyProtocol, CapturedCopyTimePrecision,
        };
        for (protocol, precision, basis) in [
            (
                CapturedCopyProtocol::Sftp,
                CapturedCopyTimePrecision::Seconds,
                CapturedCopyLengthBasis::Exact,
            ),
            (
                CapturedCopyProtocol::Ftps,
                CapturedCopyTimePrecision::Milliseconds,
                CapturedCopyLengthBasis::Exact,
            ),
            (
                CapturedCopyProtocol::Ftps,
                CapturedCopyTimePrecision::Nanoseconds,
                CapturedCopyLengthBasis::StreamEnd,
            ),
        ] {
            let (subject, mut overview) = demo();
            let local_path = overview.source_path.clone();
            let local_revision = overview.source_revision.clone();
            let mut copy = copy_fixture(overview.file_size, protocol, precision);
            copy.length_basis = basis;
            copy.validate().unwrap();
            apply_copy_provenance(&mut overview, &copy).unwrap();
            assert_eq!(overview.source_path, copy.path_display);
            assert_eq!(overview.source_revision, copy.content_revision());
            assert!(overview.modified_at.ends_with(match precision {
                CapturedCopyTimePrecision::Seconds => "00Z",
                CapturedCopyTimePrecision::Milliseconds => ".123Z",
                CapturedCopyTimePrecision::Nanoseconds => ".123456789Z",
            }));
            let schema = parquet_arrow_schema(&subject).unwrap();
            let doc = open_document(&overview, &schema, &account(&subject), Some(&copy));
            doc.validate().unwrap();
            let value = serde_json::to_value(&doc).unwrap();
            let text = value.to_string();
            assert!(!text.contains("\"Verified\""));
            assert!(!text.contains("\"label\":\"Modified\""));
            assert!(!text.contains("Content SHA-256"));
            let source = doc.pages[0]
                .blocks
                .iter()
                .find(|block| {
                    matches!(block,
                        Block::KeyValues { title: Some(title), .. } if title == "Source"
                    )
                })
                .unwrap();
            let Block::KeyValues {
                rows, provenance, ..
            } = source
            else {
                unreachable!()
            };
            assert_ne!(*provenance, Some(BlockProvenance::ObservedRead));
            assert_eq!(
                rows.iter()
                    .filter(|row| row.label == "Copy Revision")
                    .count(),
                1
            );
            assert_eq!(
                rows.iter()
                    .find(|row| row.label == "Copy Revision")
                    .unwrap()
                    .detail
                    .as_deref(),
                Some(
                    "SHA-256 computed by the Host while receiving; reads are bound by the local descriptor witness"
                )
            );
            assert!(rows.iter().any(|row| row.label == "Capture started"));
            let observations = doc.pages[0].blocks.iter().find(|block| matches!(block,
                Block::KeyValues { title: Some(title), .. } if title == "Source observations"
            )).unwrap();
            let Block::KeyValues {
                rows, provenance, ..
            } = observations
            else {
                unreachable!()
            };
            assert_eq!(*provenance, Some(BlockProvenance::ObservedRead));
            assert!(!rows.iter().any(|row| matches!(
                row.label.as_str(),
                "Capture started" | "Capture completed" | "Copy Revision"
            )));
            assert!(text.contains(match protocol {
                CapturedCopyProtocol::Sftp =>
                    "LSTAT: regular file; size and mtime agreed before and after",
                CapturedCopyProtocol::Ftps =>
                    "MLST type=file; size and modify agreed before and after",
            }));
            for required in [
                copy_access_label(&copy),
                copy_precision_label(&copy),
                "Copied from",
                "Copy Revision",
                "Capture started",
                "Capture completed",
                "Server modified",
                "Length basis",
                "Passed check",
                "Captured copy (observational)",
                COPY_EVIDENCE_LIMITATION,
                &copy_undetectable_changes(&copy),
            ] {
                assert!(text.contains(required), "missing {required}");
            }
            for private in [
                local_path.as_str(),
                local_revision.as_str(),
                "descriptor_ticket",
                "canonicalPath",
                "username",
                "password",
                "pinValue",
            ] {
                assert!(
                    !text.contains(private),
                    "private source fact escaped: {private}"
                );
            }
            for page in &doc.pages {
                assert_eq!(page.tags, vec![Value::text(copy_access_label(&copy))]);
            }
            // The Bytes route and a completed Page keep exactly this same
            // label; neither the raw byte window nor the Page names a path.
            let chunk = get_column_chunks(&subject, 0, 0, 1)
                .unwrap()
                .items
                .remove(0);
            let physical = get_parquet_pages(&subject, 0, 0, 0, 1)
                .unwrap()
                .items
                .remove(0);
            let detail = inspect_parquet_page_detail(&subject, 0, 0, 0).unwrap();
            for detail in [None, Some(&detail)] {
                let mut page = physical_page_page(&chunk, &physical, detail);
                label_copy_page(&mut page, &copy);
                let page = whole(page);
                let text = serde_json::to_string(&page).unwrap();
                assert!(text.contains(copy_access_label(&copy)));
                assert!(text.contains(&copy.content_revision()));
                assert!(!text.contains(&copy.path_display));
                assert!(!text.contains(&local_path));
                assert!(!text.contains("Captured copy (observational)"));
                assert!(!text.contains(COPY_EVIDENCE_LIMITATION));
                let revision_rows = page
                    .blocks
                    .iter()
                    .filter_map(|block| match block {
                        Block::KeyValues { rows, .. }
                            if rows.iter().any(|row| row.label == "Copy Revision") =>
                        {
                            Some(rows)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(revision_rows.len(), 1);
                assert_eq!(revision_rows[0].len(), 1);
                assert!(revision_rows[0][0].detail.is_none());
            }
        }
    }

    #[test]
    fn the_open_document_lists_the_landing_schema_and_row_groups_pages() {
        let (subject, overview) = demo();
        let schema = parquet_arrow_schema(&subject).unwrap();
        let document = open_document(&overview, &schema, &account(&subject), None);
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
                "Open account"
            ]
        );
        // A footer that leaves nothing unsettled states no caveat: the demo
        // file declares its Bloom filters (ADR-0175 dropped the standing
        // lesson every Open repeated).
        assert!(overview.warnings.is_empty(), "{:?}", overview.warnings);
        // The Schema and Row Groups pages list and picture the file rather than
        // state a subject of their own, so the Tool states the file's there.
        assert!(
            document.pages[1..]
                .iter()
                .all(|page| properties_of(page).is_empty())
        );
    }

    /// A page's listing: its one `table` block.
    fn listing_of(page: &Page) -> &Block {
        page.blocks
            .iter()
            .find(|block| matches!(block, Block::Table { .. }))
            .expect("the page lists its members")
    }

    /// A page's picture: its one `bars` or `series` block, the layout and
    /// rows it draws.
    fn picture_of(page: &Page) -> Option<(KeyValuesLayout, &[KeyValueRow])> {
        let mut pictures = page.blocks.iter().filter_map(|block| match block {
            Block::KeyValues {
                layout: Some(layout),
                rows,
                ..
            } if layout.draws_bars() => Some((*layout, rows.as_slice())),
            _ => None,
        });
        let picture = pictures.next();
        assert!(pictures.next().is_none(), "{} draws one picture", page.id);
        picture
    }

    fn row_labels(rows: &[KeyValueRow]) -> Vec<&str> {
        rows.iter().map(|row| row.label.as_str()).collect()
    }

    fn assert_metric_captions(block: &Block) {
        let Block::KeyValues {
            rows,
            layout: Some(KeyValuesLayout::Metrics),
            ..
        } = block
        else {
            return;
        };
        for row in rows {
            let text = row
                .detail
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty());
            let parts = !row.detail_parts.is_empty();
            assert!(text ^ parts, "{} must have one visible caption", row.label);
        }
    }

    #[test]
    fn every_metric_has_a_caption_including_absent_and_zero_readings() {
        let (subject, overview) = demo();
        let schema = parquet_arrow_schema(&subject).unwrap();
        let document = open_document(&overview, &schema, &account(&subject), None);
        let groups = get_row_groups(&subject, 0, 100).unwrap();
        let chunks = get_column_chunks(&subject, 0, 0, 100).unwrap();
        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let storage = leaf_column_storage(&subject);
        let mut layer_pages = document.pages;
        layer_pages.extend([
            row_groups_page(&groups, &groups.items),
            row_group_page(&groups.items[0], &chunks, None),
            column_chunk_page(&chunks.items[0], &pages, true),
            schema_page(&overview, &storage),
            field_page(&subject, &overview, "pickup_at"),
            field_page(&subject, &overview, "payment"),
        ]);
        layer_pages.extend(
            pages
                .items
                .iter()
                .map(|page| physical_page_page(&chunks.items[0], page, None)),
        );
        for page in layer_pages {
            for block in &page.blocks {
                assert_metric_captions(block);
            }
        }

        // A caption must not depend on a positive null count, a dictionary,
        // retained Pages, or a Page's established logical row range.
        for row in [
            nulls_figure(Some(0), Some(0)),
            nulls_figure(Some(0), Some(100)),
            nulls_figure(Some(1), None),
            nulls_figure(None, Some(100)),
            pages_figure(Some(PageCount::default())),
            pages_figure(None),
        ] {
            assert_metric_captions(&metrics("Boundary readings", icon::PAGE, vec![row]));
        }
        let mut page = pages
            .items
            .iter()
            .find(|page| page.preview_available)
            .unwrap()
            .clone();
        page.first_row_index = None;
        page.row_count = None;
        page.num_rows = None;
        page.num_values = None;
        page.num_nulls = None;
        assert_metric_captions(&physical_page_metrics(&page));

        // A field with no stored leaf keeps an explicit absent caption.
        let nodes = schema_nodes(&overview.schema);
        assert_metric_captions(&field_metrics(&nodes[0], None));
    }

    /// The bytes a bar draws and the whole it is drawn against.
    fn bar_bytes(row: &KeyValueRow) -> (u64, Option<u64>) {
        match row.value {
            Value::Bytes { value, of } => (value, of),
            ref other => panic!("{} is a byte bar: {other:?}", row.label),
        }
    }

    /// ADR-0177: every layer page opens as the landing page does — a few
    /// figures, then one picture of its subject's parts (a Row Group's and
    /// a Column Chunk's is their Structure overview), then its details.
    #[test]
    fn every_layer_page_opens_with_figures_then_one_picture_then_its_details() {
        let (subject, overview) = demo();
        let groups = get_row_groups(&subject, 0, 100).unwrap();
        assert_eq!(groups.items.len(), overview.row_group_count);

        // The Row Groups listing: how its Row Groups are sized, none of the
        // Overview's wholes restated, then every Row Group in file order.
        let listing = whole(row_groups_page(&groups, &groups.items));
        assert_eq!(
            row_labels(strip(&listing)),
            ["Median rows", "Median compressed", "Page indexes", "Sorted"]
        );
        let figures = strip(&listing);
        let mut rows = groups
            .items
            .iter()
            .map(|group| group.rows)
            .collect::<Vec<_>>();
        assert_eq!(figures[0].value, Value::number(median(&mut rows).unwrap()));
        assert_eq!(figures[2].value, coverage(1.0));
        assert_eq!(
            figures[2].detail_parts,
            of_whole(
                groups.items.iter().map(|group| group.columns).sum(),
                "Column Chunks"
            )
        );
        assert_eq!(figures[3].value, count(overview.row_group_count));
        let (layout, bars) = picture_of(&listing).expect("the listing draws its Row Groups");
        assert_eq!(layout, KeyValuesLayout::Series);
        assert_eq!(bars.len(), overview.row_group_count);
        for (bar, group) in bars.iter().zip(&groups.items) {
            assert_eq!(bar.label, row_group_title(group.ordinal));
            assert_eq!(
                bar_bytes(bar),
                (group.compressed_bytes, Some(group.uncompressed_bytes))
            );
            assert_eq!(
                bar.link,
                Some(LinkTarget::deferred(row_group_descriptor(group.ordinal)))
            );
        }
        // The figures lead, the picture follows, the listing is the detail.
        assert!(matches!(
            listing.blocks.as_slice(),
            [
                Block::KeyValues {
                    layout: Some(KeyValuesLayout::Metrics),
                    ..
                },
                Block::KeyValues {
                    layout: Some(KeyValuesLayout::Series),
                    ..
                },
                Block::Table { .. },
            ]
        ));

        // A Row Group: its rows, chunks, retained Pages and stored bytes,
        // over its own Structure overview.
        let chunks = get_column_chunks(&subject, 0, 0, 100).unwrap();
        let counted = (0..groups.items[0].columns)
            .map(|column| {
                let pages = get_parquet_pages(&subject, 0, column, 0, 100).unwrap();
                PageCount {
                    pages: pages.total,
                    dictionaries: pages
                        .items
                        .iter()
                        .filter(|page| matches!(page.kind, ParquetPageKind::Dictionary))
                        .count(),
                }
            })
            .sum::<PageCount>();
        let group = whole(row_group_page(&groups.items[0], &chunks, Some(counted)));
        let figures = strip(&group);
        assert_eq!(
            row_labels(figures),
            ["Rows", "Column Chunks", "Physical Pages", "Compressed"]
        );
        assert_eq!(figures[2].value, count(counted.pages));
        assert_eq!(
            figures[2].detail_parts,
            vec![
                DetailPart::number(counted.dictionaries as f64),
                DetailPart::text(" dictionary"),
            ]
        );
        assert!(
            picture_of(&group).is_none(),
            "its picture is the Structure overview"
        );
        assert!(matches!(group.blocks[1], Block::Custom { .. }));
        // Without its inventory the count says so rather than reading zero.
        let unretained = whole(row_group_page(&groups.items[0], &chunks, None));
        assert_eq!(strip(&unretained)[2].value, Value::absent("not retained"));

        // A Column Chunk: its values, nulls, Pages and stored bytes.
        let chunk = &chunks.items[0];
        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let column_chunk = whole(column_chunk_page(chunk, &pages, true));
        let figures = strip(&column_chunk);
        assert_eq!(
            row_labels(figures),
            ["Values", "Nulls", "Physical Pages", "Compressed"]
        );
        assert_eq!(figures[2].value, count(pages.total));
        assert_eq!(figures[2].detail_parts, counted_parts(1, "dictionary"));
        assert!(matches!(column_chunk.blocks[1], Block::Custom { .. }));

        // A physical Page: its rows over their range, values, nulls and
        // stored bytes; its picture where its bytes go, the decoded payload
        // one bar until its detail read lays it out.
        let data = pages
            .items
            .iter()
            .find(|page| page.preview_available)
            .unwrap();
        let retained = whole(physical_page_page(chunk, data, None));
        let figures = strip(&retained);
        assert_eq!(
            row_labels(figures),
            ["Rows", "Values", "Nulls", "Compressed"]
        );
        let first = data.first_row_index.unwrap();
        let last = first + data.row_count.unwrap() - 1;
        assert_eq!(
            figures[0].detail_parts,
            vec![
                DetailPart::number(first as f64),
                DetailPart::text("–"),
                DetailPart::number(last as f64),
            ]
        );
        let (layout, bars) = picture_of(&retained).expect("a Page draws its bytes");
        assert_eq!(layout, KeyValuesLayout::Bars);
        assert_eq!(
            row_labels(bars),
            ["Header", "Stored payload", "Decoded payload"]
        );
        assert_eq!(bar_bytes(&bars[0]), (data.header_bytes, None));
        assert_eq!(bar_bytes(&bars[1]), (data.compressed_bytes, None));
        assert_eq!(bars[1].detail.as_deref(), Some(chunk.codec.as_str()));
        assert_eq!(bar_bytes(&bars[2]), (data.uncompressed_bytes, None));
        // Each part under the mark its Bytes page names it by (ADR-0178).
        let icons =
            |bars: &[KeyValueRow]| bars.iter().map(|bar| bar.icon.clone()).collect::<Vec<_>>();
        assert_eq!(
            icons(bars),
            [icon::BYTE_HEADER, icon::BYTES, icon::BYTES].map(|name| Some(name.to_owned()))
        );
        let detail = inspect_parquet_page_detail(&subject, 0, 0, data.ordinal).unwrap();
        let completed = whole(physical_page_page(chunk, data, Some(&detail)));
        let (_, bars) = picture_of(&completed).unwrap();
        assert_eq!(bars.len(), 2 + detail.layout.sections.len());
        for (bar, section) in bars[2..].iter().zip(&detail.layout.sections) {
            assert_eq!(bar.label, section_kind(section.kind));
            assert_eq!(bar.icon.as_deref(), Some(section_icon(section.kind)));
            assert_eq!(
                bar_bytes(bar),
                (section.byte_length, Some(data.uncompressed_bytes))
            );
        }
        // The picture precedes the decoding path it summarises.
        let at = |wanted: KeyValuesLayout| {
            completed.blocks.iter().position(|block| {
                matches!(block, Block::KeyValues { layout: Some(layout), .. } if *layout == wanted)
            })
        };
        assert!(at(KeyValuesLayout::Bars) < at(KeyValuesLayout::Flow));
        // A Dictionary Page holds no rows.
        let dictionary = whole(physical_page_page(chunk, &pages.items[0], None));
        assert_eq!(
            strip(&dictionary)[0].value,
            Value::absent("not a Data Page")
        );

        // The Schema: its shape, then every leaf's stored bytes, largest
        // first, each opening its field page.
        let storage = leaf_column_storage(&subject);
        let schema = whole(schema_page(&overview, &storage));
        let (layout, bars) = picture_of(&schema).expect("the Schema draws its leaves");
        assert_eq!(layout, KeyValuesLayout::Bars);
        assert_eq!(bars.len(), overview.leaf_column_count.min(RANKED_BARS));
        assert!(
            bars.windows(2)
                .all(|pair| bar_bytes(&pair[0]).0 >= bar_bytes(&pair[1]).0)
        );
        let largest = storage
            .iter()
            .max_by_key(|leaf| leaf.compressed_bytes)
            .unwrap();
        assert_eq!(bars[0].label, largest.path);
        assert!(
            matches!(&bars[0].link, Some(LinkTarget::DeferredPage { page }) if page.kind.as_deref() == Some(kind::SCHEMA_FIELD))
        );

        // A leaf field: its Column Chunk in every Row Group, in file order;
        // a group: its member leaves, named below it.
        let leaf = field_page(&subject, &overview, "pickup_at");
        let (layout, bars) = picture_of(&leaf).expect("a leaf draws its chunks");
        assert_eq!(layout, KeyValuesLayout::Series);
        assert_eq!(bars.len(), overview.row_group_count);
        assert!(
            matches!(&bars[0].link, Some(LinkTarget::DeferredPage { page }) if page.id == column_chunk_page_id(0, 1))
        );
        let group = field_page(&subject, &overview, "payment");
        let (_, bars) = picture_of(&group).expect("a group draws its members");
        let mut members = row_labels(bars);
        members.sort_unstable();
        assert_eq!(members, ["tip_amount", "type"]);
    }

    fn counted_parts(count: u64, noun: &str) -> Vec<DetailPart> {
        counted(count, noun)
    }

    /// A ranked picture names its largest parts and folds the rest into one
    /// bar; a series past one picture draws runs of Row Groups by their mean.
    #[test]
    fn a_picture_folds_what_one_picture_cannot_draw_part_by_part() {
        let bar = |index: u64| StoredBar {
            label: format!("c{index}"),
            compressed: index,
            uncompressed: index * 2,
            icon: None,
            link: None,
            holds: Vec::new(),
        };
        let ranked = ranked_bars((0..30).map(bar).collect(), "other columns");
        assert_eq!(ranked.len(), RANKED_BARS);
        assert_eq!(ranked[0].label, "c29");
        let rest = ranked.last().unwrap();
        assert_eq!(rest.label, "7 other columns");
        // c0..c6 together.
        assert_eq!(bar_bytes(rest), (21, Some(42)));
        assert!(rest.link.is_none());
        assert_eq!(ranked_bars((0..5).map(bar).collect(), "x").len(), 5);

        let series = row_group_series(
            (0..600_u64)
                .map(|ordinal| (ordinal as usize, bar(ordinal)))
                .collect(),
            icon::ROW_GROUP,
        );
        assert!(series.len() <= MAX_KEY_VALUE_ROWS);
        assert_eq!(series.len(), 200);
        assert_eq!(series[0].label, "Row Groups #0–#2");
        // The mean of 0, 1 and 2, against the mean of 0, 2 and 4.
        assert_eq!(bar_bytes(&series[0]), (1, Some(2)));
        assert_eq!(
            series[0].detail_parts[..3],
            [
                DetailPart::text("mean of "),
                DetailPart::number(3.0),
                DetailPart::text(" Row Groups"),
            ]
        );
        assert_eq!(series[199].label, "Row Groups #597–#599");
        // A picture that fits draws every part as it is.
        let whole_series = row_group_series(
            (0..3_u64)
                .map(|ordinal| (ordinal as usize, bar(ordinal)))
                .collect(),
            icon::ROW_GROUP,
        );
        assert_eq!(row_labels(&whole_series), ["c0", "c1", "c2"]);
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
        let row_group = whole(row_group_page(&groups.items[0], &chunks, None));
        assert_eq!(
            properties_of(&row_group),
            ["Structure", "Physical layout", "Auxiliary structures"]
        );

        let chunk = &chunks.items[0];
        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let column_chunk = whole(column_chunk_page(chunk, &pages, false));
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
        let physical = whole(physical_page_page(chunk, data, None));
        assert_eq!(
            properties_of(&physical),
            [
                "Page identity",
                "Physical layout",
                "Row evidence",
                "Inline data preview"
            ]
        );
        // Its detail read (ADR-0160) completes the same page: the Page
        // Detail's facts join the Page's, each stated once.
        let detail = inspect_parquet_page_detail(&subject, 0, 0, data.ordinal).unwrap();
        let completed = whole(physical_page_page(chunk, data, Some(&detail)));
        assert_eq!(
            properties_of(&completed),
            [
                "Page identity",
                "Physical layout",
                "Stored payload",
                "Levels",
                "Row evidence",
                "Inline data preview"
            ]
        );
        let stated = completed
            .blocks
            .iter()
            .filter(|block| block.tool() == BlockTool::Properties)
            .flat_map(|block| match block {
                Block::KeyValues { rows, .. } => rows.iter().map(|row| row.label.clone()).collect(),
                _ => Vec::new(),
            })
            .collect::<Vec<_>>();
        let once = stated.iter().collect::<std::collections::BTreeSet<_>>();
        assert_eq!(once.len(), stated.len(), "{stated:?}");
        for fact in ["Physical type", "Maximum definition level", "Codec"] {
            assert!(stated.iter().any(|label| label == fact), "{fact}");
        }
        // The Bytes block states the Page's bytes whole; no fact samples them.
        assert!(
            !stated.iter().any(|label| label.contains("Sample")),
            "{stated:?}"
        );

        assert_eq!(
            properties_of(&field_page(&subject, &overview, "vendor_id")),
            ["Declaration", "Storage summary"]
        );

        // Where the subject sits is the breadcrumb's: no page restates it
        // (ADR-0175).
        for page in [&column_chunk, &physical, &completed] {
            assert!(
                page.blocks.iter().all(|block| !matches!(
                    block,
                    Block::KeyValues { title: Some(title), .. } if title == "Location"
                )),
                "{}",
                page.id
            );
        }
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

    /// Every Column Chunk of one leaf, one per Row Group, as the adapter
    /// hands a field page its picture.
    fn every_chunk(
        subject: &ParquetSubject,
        total: usize,
    ) -> impl FnOnce(usize) -> Option<Vec<ColumnChunk>> + '_ {
        move |column| chunk_window(subject, total, 0, total)(column).map(|window| window.items)
    }

    fn field_page(subject: &ParquetSubject, overview: &ParquetOverview, path: &str) -> Page {
        let storage = leaf_column_storage(subject);
        whole(
            schema_field_page(
                overview,
                &storage,
                path,
                chunk_window(subject, overview.row_group_count, 0, WINDOW_ROWS),
                every_chunk(subject, overview.row_group_count),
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
                "Maximum depth"
            ]
        );
        assert_eq!(tiles[1].value, Value::count(15));
        // The file's stored bytes are the Overview's figure; every schema
        // figure states the meaning of its own count underneath.
        assert_eq!(
            tiles
                .iter()
                .filter(|row| row.detail.is_some() || !row.detail_parts.is_empty())
                .map(|row| row.label.as_str())
                .collect::<Vec<_>>(),
            [
                "Top-level fields",
                "Leaf columns",
                "Nested groups",
                "Maximum depth"
            ]
        );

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
            assert_eq!(cell(columns, row, "codec"), &codec_value("ZSTD"));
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
                every_chunk(&subject, overview.row_group_count),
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
                every_chunk(&subject, overview.row_group_count),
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
            inspect_parquet_file_with_policy(&path, 0, &ParquetOpenBudget::default()).unwrap();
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
                every_chunk(&subject, overview.row_group_count),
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
        // A share of the values only where there are nulls to share.
        if borough.null_count == Some(0) {
            assert!(tiles[2].detail_parts.is_empty());
            assert_eq!(
                tiles[2].detail.as_deref(),
                Some("Reported by every Column Chunk")
            );
        } else {
            assert!(
                matches!(tiles[2].detail_parts.as_slice(), [DetailPart::Number { .. }, DetailPart::Text { value }] if value == "% of values")
            );
        }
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
            &codec_value("ZSTD")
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
            assert_eq!(
                target.as_ref(),
                &column_chunk_descriptor(row_group, 10, path)
            );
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
                    every_chunk(&subject, overview.row_group_count),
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
        assert!(
            schema_field_page(&overview, &storage, "no.such.field", |_| None, |_| None).is_none()
        );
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
        let page = whole(row_groups_page(&first, &first.items));
        let Block::Table {
            rows,
            offset,
            total,
            more,
            previous,
            ..
        } = listing_of(&page)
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
        let later = whole(row_groups_page(&second, &second.items));
        let Block::Table { previous, .. } = listing_of(&later) else {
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
        let row_group = whole(row_group_page(&group, &chunks, None));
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
        let column_chunk = whole(column_chunk_page(&chunk, &pages, false));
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
            let page = whole(physical_page_page(&chunk, physical, None));
            assert_eq!(page.id, physical_page_id(0, 0, physical.ordinal));
            // The subject bar names the Page's kind after its Structure mark,
            // under an eyebrow that says the page is a physical Page.
            assert_eq!(page.tags, [page_kind_value(physical.kind)]);
            assert_eq!(page.kind.as_deref(), Some(kind::PHYSICAL_PAGE));
            // It names its detail read (ADR-0160), and no page or action
            // for it.
            assert_eq!(
                page.detail,
                Some(operation(
                    "parquet.page-introspect",
                    json!({ "rowGroup": 0, "column": 0, "page": physical.ordinal }),
                ))
            );
            assert!(
                deferred_ids(&page)
                    .iter()
                    .all(|id| !id.starts_with("page-detail:"))
            );
            assert!(page.actions.iter().all(|action| matches!(
                action,
                Value::Link {
                    target: LinkTarget::Rows { .. },
                    ..
                }
            )));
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
        let (subject, _) = demo();
        let groups = get_row_groups(&subject, 0, 1).unwrap();
        // The demo writer declares `pickup_at` ascending, nulls last.
        let declared = Value::sort_order(vec![
            SortKey::new("pickup_at", SortDirection::Ascending).with_nulls(NullPlacement::Last),
        ]);
        let listing = whole(row_groups_page(&groups, &groups.items));
        let Block::Table { columns, rows, .. } = listing_of(&listing) else {
            panic!("the Row Groups page holds one window");
        };
        let sorting = columns
            .iter()
            .position(|column| column.id == "sorting")
            .expect("the Row Groups table states each Row Group's sort order");
        assert_eq!(columns[sorting].kind, ValueKind::SortOrder);
        assert_eq!(rows[0][sorting], declared);
        let chunks = get_column_chunks(&subject, 0, 0, 1).unwrap();
        let page = whole(row_group_page(&groups.items[0], &chunks, None));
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
    fn a_pages_detail_read_completes_its_page_with_the_decoded_entries() {
        let (subject, _) = demo();
        let chunk = get_column_chunks(&subject, 0, 0, 1).unwrap().items[0].clone();
        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let data = pages
            .items
            .iter()
            .find(|page| page.preview_available)
            .expect("the demo Column Chunk has a Data Page");
        let detail = inspect_parquet_page_detail(&subject, 0, 0, data.ordinal).unwrap();
        let retained = whole(physical_page_page(&chunk, data, None));
        let page = whole(physical_page_page(&chunk, data, Some(&detail)));
        // The same page, whole, which names no further detail read.
        assert_eq!(page.id, physical_page_id(0, 0, data.ordinal));
        assert_eq!(page.breadcrumbs, retained.breadcrumbs);
        assert_eq!(page.kind, retained.kind);
        assert_eq!(page.actions, retained.actions);
        assert_eq!(page.detail, None);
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
        // Decoded positions are physical entries: the Page's logical rows
        // stay its one rows block.
        let rows = |page: &Page| {
            page.blocks
                .iter()
                .filter(|block| matches!(block, Block::Rows { .. }))
                .count()
        };
        assert_eq!(rows(&page), 1);
        assert_eq!(rows(&page), rows(&retained));
        let Some(Block::Bytes { views, .. }) = page
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Bytes { .. }))
        else {
            panic!("the Page's bytes are a bytes block");
        };
        // The bytes as stored run from the header's first byte through the
        // stored payload's last, at the header's file offset, and hold their
        // first window; each view's tints account for every byte, in order.
        let stored = &views[0];
        assert_eq!(stored.file_offset, Some(detail.header.file_offset));
        assert_eq!(
            stored.length,
            detail.header.header_bytes + detail.header.compressed_bytes
        );
        assert_eq!(
            stored.first_window.as_deref(),
            Some(hex_of(&detail.storage.on_disk_first_window).as_str())
        );
        assert_eq!(stored.ranges[0].tone, ByteTone::Header);
        assert_eq!(stored.ranges[0].length, detail.header.header_bytes);
        // The header's fields where the decoder read them tile its bytes,
        // from its Page type to the stop byte that ends it.
        let fields = &stored.fields;
        assert_eq!(
            fields.first().map(|field| field.label.as_str()),
            Some("type")
        );
        assert_eq!(
            fields
                .last()
                .map(|field| (field.label.as_str(), field.depth)),
            Some(("End of PageHeader", 1))
        );
        assert_eq!(
            fields.iter().map(|field| field.length).sum::<u64>(),
            detail.header.header_bytes
        );
        assert!(fields.iter().any(|field| field.depth == 2));
        for view in views {
            let mut cursor = 0;
            for range in &view.ranges {
                assert_eq!(range.offset, cursor);
                cursor += range.length;
            }
            assert_eq!(cursor, view.length, "{}", view.label);
        }
        // A compressed payload's decoded bytes are a view of their own,
        // stating no file offset.
        assert_eq!(
            views.len(),
            1 + usize::from(detail.storage.compression_applied)
        );
        if let Some(decoded) = views.get(1) {
            assert_eq!(decoded.file_offset, None);
            assert_eq!(decoded.offset_label, "Payload offset");
        }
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
        use prisena_plugin_sdk::document_support::drawn::Glyphs;
        let (subject, overview) = demo();
        let schema = parquet_arrow_schema(&subject).unwrap();
        let document = open_document(&overview, &schema, &account(&subject), None);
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
        // A tile states one detail line, words or typed parts: the count's
        // meaning, or the stored bytes' whole and ratio.
        assert!(
            rows.iter()
                .all(|row| !(row.detail.is_some() && !row.detail_parts.is_empty()))
        );
        assert_eq!(
            rows.iter()
                .filter(|row| row.detail.is_some() || !row.detail_parts.is_empty())
                .map(|row| row.label.as_str())
                .collect::<Vec<_>>(),
            ["Rows", "Row Groups", "Leaf columns", "Compressed"]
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
        let listing = whole(row_groups_page(&groups, &groups.items));
        assert_eq!(listing.icon.as_deref(), Some(icon::ROW_GROUP));
        // Its figures, its picture and its listing, all in the Row Group's
        // colour (ADR-0177).
        assert_eq!(listing.blocks.len(), 3);
        assert!(
            listing
                .blocks
                .iter()
                .all(|block| block.icon() == Some(icon::ROW_GROUP))
        );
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
        let group = whole(row_group_page(&groups.items[0], &chunks, None));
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
        assert_eq!(rows[0][7], codec_value(&chunk.codec));
        glyphs.page(&group);
        let (chunk_nodes, _) = column_chunk_outline(&chunks);
        assert!(
            chunk_nodes
                .iter()
                .all(|node| node.icon.as_deref() == Some(icon::COLUMN_CHUNK))
        );
        glyphs.outline(&chunk_nodes);

        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let column_chunk = whole(column_chunk_page(chunk, &pages, false));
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
                assert_eq!(row[2], encoding_value(encoding));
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
            let page = whole(physical_page_page(chunk, physical, None));
            assert_eq!(page.icon.as_deref(), Some(icon::PAGE));
            glyphs.page(&page);
        }
        let data = pages
            .items
            .iter()
            .find(|page| page.preview_available)
            .unwrap();
        let detail = whole(physical_page_page(
            chunk,
            data,
            Some(&inspect_parquet_page_detail(&subject, 0, 0, data.ordinal).unwrap()),
        ));
        assert_eq!(detail.icon.as_deref(), Some(icon::PAGE));
        assert!(detail.blocks.iter().any(|block| matches!(
            block,
            Block::Bytes { icon: Some(icon), .. } if icon == icon::BYTES
        )));
        glyphs.page(&detail);

        // Every level's icon, every storage, Page-kind and cardinality mark
        // the pages name is bound by the registry, and every level a column
        // names is one `plugin.json` declares — all three are named.
        assert!(glyphs.assert_resolved(crate::MANIFEST.levels) > 100);
        assert_eq!(
            crate::MANIFEST.levels,
            [level::ROW_GROUP, level::COLUMN_CHUNK, level::PAGE]
        );
        for level in crate::MANIFEST.levels {
            assert!(glyphs.levels.iter().any(|named| named == level), "{level}");
        }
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
    fn page_bytes_are_tinted_by_what_each_view_holds() {
        use prisena_parquet::{PageHeaderField, PagePayloadLayout, PageStorageEvidence};
        let (subject, _) = demo();
        let chunk = get_column_chunks(&subject, 0, 0, 1).unwrap().items[0].clone();
        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let mut page = pages
            .items
            .iter()
            .find(|page| page.preview_available)
            .expect("the demo Column Chunk has a Data Page")
            .clone();
        let mut detail = inspect_parquet_page_detail(&subject, 0, 0, page.ordinal).unwrap();
        let section = |kind, offset, length| PagePayloadSection {
            kind,
            encoding: None,
            decompressed_offset: offset,
            byte_length: length,
            encoded_prefix_hex: String::new(),
            sampled_bytes: 0,
            sample_truncated: false,
        };
        page.kind = ParquetPageKind::DataPageV1;
        page.header_bytes = 3;
        page.compressed_bytes = 410;
        page.uncompressed_bytes = 410;
        detail.header.num_values = Some(100);
        detail.header.num_nulls = None;
        // A header of one field and its stop byte.
        detail.header.fields = PageHeaderFields::Recorded {
            fields: vec![
                PageHeaderField {
                    name: PageHeaderFieldName::Defined { name: "type" },
                    depth: 1,
                    offset: 0,
                    length: 2,
                    value: Some(PageHeaderFieldValue::Enum {
                        value: 0,
                        name: Some("DATA_PAGE"),
                    }),
                },
                PageHeaderField {
                    name: PageHeaderFieldName::Stop,
                    depth: 1,
                    offset: 2,
                    length: 1,
                    value: None,
                },
            ],
        };
        detail.storage = PageStorageEvidence {
            codec: "UNCOMPRESSED".into(),
            compression_applied: false,
            compression_ratio: None,
            on_disk_first_window: (0..413_u32).map(|byte| byte as u8).collect(),
        };
        // Sections out of order, a gap between them, and bytes after the
        // last one.
        detail.layout = PagePayloadLayout {
            sections: vec![
                section(PagePayloadSectionKind::EncodedValues, 6, 400),
                section(PagePayloadSectionKind::DefinitionLevels, 0, 4),
            ],
        };
        let tints = |ranges: &[ByteSegment]| {
            ranges
                .iter()
                .map(|range| (range.offset, range.length, range.tone))
                .collect::<Vec<_>>()
        };
        let views = |detail: &ParquetPageDetail, page: &ParquetPage| {
            let block = page_byte_views(&chunk, page, detail);
            block.validate().unwrap();
            let Block::Bytes { views, title, .. } = block else {
                panic!("a bytes block");
            };
            assert_eq!(title.as_deref(), Some("Bytes"));
            views
        };
        fn facts(range: &ByteSegment) -> Vec<(&str, Value)> {
            range
                .facts
                .iter()
                .map(|fact| (fact.label.as_str(), fact.value.clone()))
                .collect()
        }
        // Stored as it decodes: one view, the header then each section at
        // its payload offset, every unclaimed byte unmapped.
        let stored = views(&detail, &page);
        assert_eq!(
            stored.len(),
            1,
            "an uncompressed payload is its own decoding"
        );
        assert_eq!(
            tints(&stored[0].ranges),
            [
                (0, 3, ByteTone::Header),
                (3, 4, ByteTone::Presence),
                (7, 2, ByteTone::Opaque),
                (9, 400, ByteTone::Values),
                (409, 4, ByteTone::Opaque),
            ]
        );
        assert_eq!(stored[0].ranges[2].label, "Unmapped payload bytes");
        assert_eq!(stored[0].file_offset, Some(page.offset));

        // Each range states what it decodes to as a whole; the header's own
        // fields lie where the decoder read them, a stop byte named by the
        // structure it ends.
        assert_eq!(
            facts(&stored[0].ranges[0]),
            [
                ("Page kind", page_kind_value(ParquetPageKind::DataPageV1)),
                ("Length", Value::bytes(3)),
                ("Fields", Value::count(1)),
            ]
        );
        assert_eq!(
            facts(&stored[0].ranges[2]),
            [("Decoded as", Value::absent("Not in any decoded section"))]
        );
        assert_eq!(
            facts(&stored[0].ranges[3])
                .iter()
                .map(|(label, _)| *label)
                .collect::<Vec<_>>(),
            ["Physical type", "Declared values"]
        );
        assert_eq!(facts(&stored[0].ranges[3])[1].1, Value::count(100));
        assert_eq!(
            facts(&stored[0].ranges[1]),
            [("Max level", count(detail.max_definition_level))]
        );
        assert_eq!(
            stored[0]
                .fields
                .iter()
                .map(|field| (field.label.as_str(), field.depth, field.value.clone()))
                .collect::<Vec<_>>(),
            [
                ("type", 1, Some(Value::code("DATA_PAGE (0)"))),
                ("End of PageHeader", 1, None),
            ]
        );
        assert_eq!(
            (stored[0].length, stored[0].read.as_ref()),
            (413, None),
            "one window holds it all"
        );

        // Compressed, the stored payload is one opaque range under its codec,
        // and the decoded payload is a view of its own.
        detail.storage.codec = "ZSTD".into();
        detail.storage.compression_applied = true;
        page.uncompressed_bytes = 900;
        detail.decoded_payload = PageDecodedPayload::Available {
            length: 900,
            first_window: vec![7; 900],
        };
        detail.layout.sections = vec![
            section(PagePayloadSectionKind::DefinitionLevels, 0, 4),
            section(PagePayloadSectionKind::EncodedValues, 4, 896),
        ];
        let compressed = views(&detail, &page);
        assert_eq!(
            tints(&compressed[0].ranges),
            [(0, 3, ByteTone::Header), (3, 410, ByteTone::Opaque)]
        );
        assert_eq!(compressed[0].ranges[1].label, "ZSTD-compressed payload");
        assert_eq!(
            facts(&compressed[0].ranges[1]),
            [
                ("Codec", codec_value("ZSTD")),
                ("Stored", Value::bytes_of(410, 900)),
                ("Compression ratio", ratio(900, 410)),
            ]
        );
        assert_eq!(compressed[1].label, "Decompressed");
        assert!(
            compressed[1].fields.is_empty(),
            "the header is on disk only"
        );
        assert_eq!(
            compressed[1].file_offset, None,
            "decoded bytes are at no file offset"
        );
        assert_eq!(
            tints(&compressed[1].ranges),
            [(0, 4, ByteTone::Presence), (4, 896, ByteTone::Values)]
        );

        // A Data Page V2 stores its level streams uncompressed ahead of its
        // compressed values: they keep their tints on disk.
        page.kind = ParquetPageKind::DataPageV2;
        detail.layout.sections = vec![
            section(PagePayloadSectionKind::RepetitionLevels, 0, 2),
            section(PagePayloadSectionKind::DefinitionLevels, 2, 3),
            section(PagePayloadSectionKind::EncodedValues, 5, 895),
        ];
        assert_eq!(
            tints(&views(&detail, &page)[0].ranges),
            [
                (0, 3, ByteTone::Header),
                (3, 2, ByteTone::Structure),
                (5, 3, ByteTone::Presence),
                (8, 405, ByteTone::Opaque),
            ]
        );
        let v2 = views(&detail, &page);
        assert_eq!(v2[0].ranges[3].label, "ZSTD-compressed values");
        assert_eq!(
            facts(&v2[0].ranges[3])[1],
            ("Stored", Value::bytes_of(405, 895))
        );

        // A view longer than one window names the read of its other windows,
        // addressing the Page by its ordinals and the view, never an offset.
        page.compressed_bytes = 40_000;
        detail.storage.on_disk_first_window = vec![1; BYTE_WINDOW_BYTES as usize];
        let long = views(&detail, &page);
        let read = long[0]
            .read
            .as_ref()
            .expect("a long view reads its windows");
        assert_eq!(read.function_id, "parquet.page-bytes");
        assert_eq!(
            read.request,
            json!({ "rowGroup": 0, "column": 0, "page": page.ordinal, "view": "stored" })
        );
        assert_eq!(
            long[1].read, None,
            "the decoded payload fits its first window"
        );

        // A payload Page Detail could not decode says why, holding nothing.
        detail.decoded_payload = PageDecodedPayload::Unavailable {
            message: "Page Detail decodes a payload of at most 8388608 bytes.".into(),
        };
        let undecoded = views(&detail, &page);
        assert_eq!(
            undecoded[1].unavailable.as_deref(),
            Some("Page Detail decodes a payload of at most 8388608 bytes.")
        );
        assert_eq!(
            (
                undecoded[1].first_window.as_ref(),
                undecoded[1].read.as_ref()
            ),
            (None, None)
        );
        assert_eq!(undecoded[1].length, page.uncompressed_bytes);
    }

    /// Each listing draws one reading per cell (ADR-0175), its columns in the
    /// order a row is read: the row's way in first, then what it stores.
    #[test]
    fn every_listing_reads_one_column_per_cell_in_reading_order() {
        fn column_ids(block: &Block) -> Vec<&str> {
            let Block::Table { columns, .. } = block else {
                panic!("a listing is a table");
            };
            columns.iter().map(|column| column.id.as_str()).collect()
        }
        let (subject, _) = demo();
        let groups = get_row_groups(&subject, 0, 100).unwrap();
        let listing = whole(row_groups_page(&groups, &groups.items));
        assert_eq!(
            column_ids(listing_of(&listing)),
            [
                "ordinal",
                "rows",
                "compressed",
                "uncompressed",
                "ratio",
                "offset",
                "index",
                "bloom",
                "sorting"
            ]
        );

        let chunks = get_column_chunks(&subject, 0, 0, 100).unwrap();
        let group = whole(row_group_page(&groups.items[0], &chunks, None));
        let table = group
            .blocks
            .iter()
            .find(|block| block.icon() == Some(icon::COLUMN_CHUNK))
            .unwrap();
        // The chunk's name leads, so a long logical type yields before it.
        assert_eq!(
            column_ids(table),
            [
                "path",
                "ordinal",
                "type",
                "values",
                "compressed",
                "uncompressed",
                "ratio",
                "codec",
                "min",
                "max",
                "index",
                "dataOffset"
            ]
        );

        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let column_chunk = whole(column_chunk_page(&chunks.items[0], &pages, false));
        let physical = column_chunk
            .blocks
            .iter()
            .find(|block| block.icon() == Some(icon::PAGE))
            .unwrap();
        assert_eq!(
            column_ids(physical),
            [
                "ordinal",
                "kind",
                "encoding",
                "dataOrdinal",
                "rows",
                "values",
                "compressed",
                "uncompressed",
                "header",
                "offset",
                "preview"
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
        let (subject, _) = demo();
        let groups = get_row_groups(&subject, 0, 100).unwrap();
        let listing = whole(row_groups_page(&groups, &groups.items));
        assert_eq!(column_ids(listing_of(&listing))[2..5], sizes);

        let chunks = get_column_chunks(&subject, 0, 0, 100).unwrap();
        let group = whole(row_group_page(&groups.items[0], &chunks, None));
        let table = group
            .blocks
            .iter()
            .find(|block| block.icon() == Some(icon::COLUMN_CHUNK))
            .expect("the Row Group page lists its Column Chunks");
        assert_eq!(column_ids(table)[4..7], sizes);
        let Block::Table { rows, .. } = table else {
            unreachable!()
        };
        let chunk = &chunks.items[0];
        assert_eq!(
            rows[0][4..7],
            [
                Value::bytes(chunk.compressed_bytes),
                Value::bytes(chunk.uncompressed_bytes),
                ratio(chunk.uncompressed_bytes, chunk.compressed_bytes),
            ]
        );
        assert_eq!(fact_labels(&group, "Physical layout")[..3], facts);

        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).unwrap();
        let column_chunk = whole(column_chunk_page(chunk, &pages, false));
        assert_eq!(fact_labels(&column_chunk, "Physical layout")[..3], facts);
        let physical = column_chunk
            .blocks
            .iter()
            .find(|block| block.icon() == Some(icon::PAGE))
            .expect("the Column Chunk page lists its Pages");
        assert_eq!(column_ids(physical)[6..8], ["compressed", "uncompressed"]);
        let page = whole(physical_page_page(chunk, &pages.items[0], None));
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
