//! The Inspection Document (ADR-0155 decision 5, phase P5).
//!
//! A plugin publishes the structure and metadata of one Inspection Session as
//! a format-neutral document: an outline tree plus pages of typed blocks. The
//! Workbench renders every document with one renderer, so a plugin can offer
//! Open, Preview and Query with no frontend code; a plugin that needs a view
//! the blocks cannot express registers a renderer for a `custom` block kind.
//!
//! Four JSON payloads and one frame carry documents over the private Worker
//! boundary:
//!
//! - the Open result, [`OpenDocumentResultV1`] (`prisena-open-document-v1`):
//!   the common Session identity plus the document;
//! - a deferred page, [`DocumentPageResultV1`] (`prisena-document-page-v1`),
//!   returned by the operation a page's `load` (or a table's `more` or
//!   `previous`) names: a retained projection, or a live read for a page the
//!   reader opens explicitly;
//! - lazily listed outline children, [`DocumentOutlineResultV1`]
//!   (`prisena-document-outline-v1`), returned by the retained projection an
//!   outline node's `more` names;
//! - a `rows` block window, one tabular frame (`[u32 header length][JSON
//!   header][Arrow IPC stream]`) whose header is [`DocumentRowsHeaderV1`]
//!   (`prisena-document-rows-v1`), returned by the live read a `rows` block's
//!   (or a `rows` link's) operation names for a [`DocumentRowsRequestV1`].
//!
//! Pages a document cannot list within its bounds (one per Row Group, Column
//! Chunk or physical Page, say) are reached through links: a
//! [`LinkTarget::DeferredPage`] carries the [`PageDescriptor`] the Workbench
//! opens, projects through its `load` and keeps for the Session.
//!
//! Every collection and string is bounded by the constants below, and
//! [`InspectionDocumentV1::validate`] rejects a document that exceeds one. The
//! frontend decoder mirrors the same rules. Values are evidence: text, paths
//! and revisions are displayed verbatim and never rewritten.
//!
//! A document also says how it is drawn, in the Semantic Mark Registry's
//! vocabulary (`design/icon-system/`): blocks, pages, page descriptors,
//! outline nodes, key-value rows, tree nodes and links may name a Workbench
//! icon ([`ICON_NAME_PATTERN`], a name `bindings/workbench.json` binds), and a
//! text value or a link may name the Semantic Mark ID the Adapter classified
//! it into ([`MARK_ID_PATTERN`], such as a Data Type family's
//! `storage.data-type.number`) to be drawn before it. Both are presentation:
//! the words stay the accessible name, and a name or id this build does not
//! bind draws the kind's default rather than failing. A `keyValues` block may
//! ask for the [`KeyValuesLayout::Metrics`] strip instead of facts. Every
//! [`Breadcrumb`] (of a page's trail, or of a `rows` window's scope) names the
//! icon of the level it stands for, a page may state [`Page::tags`] for its
//! subject bar, and a `rows` annotation the icon of the level its values
//! count in.
//!
//! Two values carry a fact the Workbench draws as more than words: a
//! [`Value::CompressionRatio`], read as a factor beside its observational
//! band, and a [`Value::SortOrder`], each key's column beside its direction
//! and null-placement marks. The Adapter states both as typed facts; the
//! Workbench never parses them back out of text.
//!
//! Stored bytes travel as hexadecimal: a [`Block::Bytes`] sample the
//! Workbench draws as offsets, hexadecimal and ASCII with each named
//! [`ByteSegment`] in its [`ByteTone`], and a [`Value::Hex`] run of bytes
//! tinted in the tone of the range it belongs to. A `keyValues` block in the
//! [`KeyValuesLayout::Flow`] layout draws its rows as the stages of one
//! path, such as the streams a value is decoded through.
//!
//! A `treeTable` block is a table whose rows nest: each [`TreeTableRow`]
//! names its parent, rows are listed in tree order (a parent before its
//! children) and the Workbench discloses, filters and sorts them without
//! breaking a subtree apart. A [`Value::List`] holds a few scalar values in
//! one cell, each drawn as itself (a token beside its own mark).

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::wire::{LABEL_PATTERN, STATEMENT_PATTERN, TEXT_PATTERN};

/// `schemaVersion` of an [`InspectionDocumentV1`].
pub const INSPECTION_DOCUMENT_SCHEMA_V1: &str = "prisena-inspection-document-v1";
/// `schemaVersion` of the Open result that carries a document.
pub const OPEN_DOCUMENT_SCHEMA_V1: &str = "prisena-open-document-v1";
/// `schemaVersion` of one deferred page returned by a retained projection.
pub const DOCUMENT_PAGE_SCHEMA_V1: &str = "prisena-document-page-v1";
/// `schemaVersion` of lazily listed outline children.
pub const DOCUMENT_OUTLINE_SCHEMA_V1: &str = "prisena-document-outline-v1";
/// `schemaVersion` of a `rows` block window's frame header.
pub const DOCUMENT_ROWS_SCHEMA_V1: &str = "prisena-document-rows-v1";

crate::constant_schemas! {
    /// The constant `schemaVersion` of an [`InspectionDocumentV1`].
    inspection_document_schema = INSPECTION_DOCUMENT_SCHEMA_V1;
    /// The constant `schemaVersion` of an [`OpenDocumentResultV1`].
    open_document_schema = OPEN_DOCUMENT_SCHEMA_V1;
    /// The constant `schemaVersion` of a [`DocumentPageResultV1`].
    document_page_schema = DOCUMENT_PAGE_SCHEMA_V1;
    /// The constant `schemaVersion` of a [`DocumentOutlineResultV1`].
    document_outline_schema = DOCUMENT_OUTLINE_SCHEMA_V1;
    /// The constant `schemaVersion` of a [`DocumentRowsHeaderV1`].
    document_rows_schema = DOCUMENT_ROWS_SCHEMA_V1;
}

/// A page or outline identifier (see [`valid_document_id`]).
pub const DOCUMENT_ID_PATTERN: &str = "^[A-Za-z0-9][A-Za-z0-9._:-]*$";
/// `<formatId>.<kebab-name>` (see [`valid_function_id`]).
pub const FUNCTION_ID_PATTERN: &str = "^[a-z][a-z0-9]{0,63}\\.[a-z][a-z0-9]*(-[a-z0-9]+)*$";
/// Bytes of a Function identity.
pub const MAX_FUNCTION_ID_BYTES: usize = 96;
/// A `custom` block's renderer kind.
pub const CUSTOM_KIND_PATTERN: &str = "^[a-z][A-Za-z0-9.-]{0,63}$";
/// A `code` block's language.
pub const CODE_LANGUAGE_PATTERN: &str = "^[a-z][a-z0-9+-]{0,31}$";
/// Stored bytes in hexadecimal: two lowercase digits per byte, nothing
/// between them (see [`valid_hex`]).
pub const HEX_PATTERN: &str = "^([0-9a-f]{2})*$";
/// Bytes of a `timestamp` value.
pub const MAX_TIMESTAMP_BYTES: usize = 64;
/// A `rows` window annotation identifier.
pub const ANNOTATION_ID_PATTERN: &str = "^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$";
/// A Workbench icon name: the camelCase name `design/icon-system/bindings/workbench.json`
/// binds to a mark, such as `rowGroup` (see [`valid_icon_name`]).
pub const ICON_NAME_PATTERN: &str = "^[a-z][A-Za-z0-9]*$";
/// Bytes of a Workbench icon name.
pub const MAX_ICON_NAME_BYTES: usize = 64;
/// A structural level the producing plugin declares (`levels` in its
/// `plugin.json`), such as `rowGroup` (see [`valid_level_id`]).
pub const LEVEL_ID_PATTERN: &str = "^[a-z][A-Za-z0-9]{0,63}$";
/// A table a Session's Query reads beside `data`: a lowercase SQL
/// identifier, such as `row_groups` (see [`valid_query_table_name`]).
pub const QUERY_TABLE_NAME_PATTERN: &str = "^[a-z][a-z0-9_]{0,63}$";
/// A Semantic Mark ID: a lowercase namespace and one or more kebab-case
/// segments, the id the registry derives from a mark's path, such as
/// `storage.value-encoding.dictionary` (see [`valid_mark_id`]).
pub const MARK_ID_PATTERN: &str = "^[a-z][a-z0-9]*(\\.[a-z0-9]+(-[a-z0-9]+)*)+$";
/// Bytes of a Semantic Mark ID.
pub const MAX_MARK_ID_BYTES: usize = 128;
/// Characters of a `rows` column name or annotation label.
pub const MAX_ROWS_NAME_CHARS: usize = 256;
/// Characters of a `rows` column type label, note or warning.
pub const MAX_ROWS_TEXT_CHARS: usize = 4_096;
/// The characters one top-level string or binary cell of a `rows` window may
/// keep.
pub const MAX_ROWS_CELL_CHARACTERS: u64 = 65_536;

/// Pages in one document.
pub const MAX_DOCUMENT_PAGES: usize = 256;
/// Blocks on one page.
pub const MAX_PAGE_BLOCKS: usize = 64;
/// Rows of one `table` or `treeTable` block.
pub const MAX_TABLE_ROWS: usize = 4_096;
/// Columns of one `table` or `treeTable` block.
pub const MAX_TABLE_COLUMNS: usize = 64;
/// Columns one compound cell of a table draws (ADR-0156).
pub const MAX_GROUP_PARTS: usize = 4;
/// UTF-8 bytes of the words before or after one value of a compound cell.
pub const MAX_GROUP_WORD_BYTES: usize = 32;
/// Rows of one `keyValues` block.
pub const MAX_KEY_VALUE_ROWS: usize = 256;
/// Parts of one key-value row's composed detail.
pub const MAX_DETAIL_PARTS: usize = 8;
/// Outline nodes in one document, or in one lazily listed result, at every
/// depth together.
pub const MAX_OUTLINE_NODES: usize = 1_024;
/// Nesting depth of the outline, the top level being depth 1; a lazily listed
/// result counts its own top level as depth 1.
pub const MAX_OUTLINE_DEPTH: usize = 8;
/// Nodes of one `tree` block, at every depth together.
pub const MAX_TREE_NODES: usize = 4_096;
/// Nesting depth of one `tree` block, the root being depth 1, and of one
/// `treeTable` block, whose roots are depth 1.
pub const MAX_TREE_DEPTH: usize = 32;
/// Items of one `list` value.
pub const MAX_LIST_ITEMS: usize = 16;
/// Keys of one `sortOrder` value.
pub const MAX_SORT_KEYS: usize = 16;
/// Tags of one page's subject bar, and actions on it.
pub const MAX_PAGE_TAGS: usize = 4;
/// Pages one `rows` annotation names for its values.
pub const MAX_ANNOTATION_TARGETS: usize = 100;
/// Items of one `badges` block.
pub const MAX_BADGES: usize = 32;
/// Bytes of one `bytes` block's sample and of one `hex` value.
pub const MAX_BYTE_SAMPLE_BYTES: usize = 1_024;
/// Hexadecimal digits of one `bytes` block's sample and of one `hex` value.
pub const MAX_BYTE_SAMPLE_HEX: usize = 2 * MAX_BYTE_SAMPLE_BYTES;
/// Named ranges of one `bytes` block's sample.
pub const MAX_BYTE_SEGMENTS: usize = 16;
/// Stages of one `keyValues` block in the `flow` layout.
pub const MAX_FLOW_STAGES: usize = 16;
/// Items of one `warnings` block, and warnings of one Open overview.
pub const MAX_WARNINGS: usize = 64;
/// Breadcrumbs of one page or page descriptor, and segments of one `rows`
/// window's scope.
pub const MAX_BREADCRUMBS: usize = 8;
/// Column hints of one `rows` block.
pub const MAX_COLUMNS_HINT: usize = 4_096;
/// Tables a Session's Query reads beside `data`.
pub const MAX_QUERY_TABLES: usize = 16;
/// Bytes of a page or outline identifier.
pub const MAX_ID_BYTES: usize = 128;
/// Bytes of a label, title, column name, link label or badge.
pub const MAX_LABEL_BYTES: usize = 256;
/// Bytes of a text, path or revision value and of one warning or note.
pub const MAX_TEXT_BYTES: usize = 4_096;
/// Bytes of one `code` block's text.
pub const MAX_CODE_BYTES: usize = 16 * 1024;
/// Encoded bytes of one operation's request object.
pub const MAX_REQUEST_BYTES: usize = 4 * 1024;
/// Encoded bytes of one `custom` block's payload.
pub const MAX_CUSTOM_PAYLOAD_BYTES: usize = 64 * 1024;
/// Fallback blocks of one `custom` block.
pub const MAX_CUSTOM_FALLBACK_BLOCKS: usize = 8;
/// Rows one `rows` window may request.
pub const MAX_ROWS_WINDOW: u64 = 100;
/// Columns one `rows` window frame may carry; wider sources project a prefix.
pub const MAX_ROWS_COLUMNS: usize = 1_024;
/// Per-row annotations one `rows` window may carry.
pub const MAX_ROWS_ANNOTATIONS: usize = 8;
/// Notes one `rows` window may carry.
pub const MAX_ROWS_NOTES: usize = 16;
/// Integers cross to the WebView as JSON numbers, which are exact to 2^53.
pub const MAX_EXACT_INTEGER: u64 = (1 << 53) - 1;

/// One Session's structure and metadata as outline and pages.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "InspectionDocument")]
pub struct InspectionDocumentV1 {
    /// [`INSPECTION_DOCUMENT_SCHEMA_V1`].
    #[schemars(schema_with = "inspection_document_schema")]
    pub schema_version: String,
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub title: String,
    #[schemars(length(max = "MAX_OUTLINE_NODES"))]
    pub outline: Vec<OutlineNode>,
    /// The first page is the Session's landing page.
    #[schemars(length(min = 1, max = "MAX_DOCUMENT_PAGES"))]
    pub pages: Vec<Page>,
}

/// One node of the document's navigation tree.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentOutlineNode")]
pub struct OutlineNode {
    #[schemars(regex = "DOCUMENT_ID_PATTERN", length(max = "MAX_ID_BYTES"))]
    pub id: String,
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub label: String,
    /// The row's Workbench icon; absent draws the icon of the page it opens,
    /// else the Outline's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
    pub icon: Option<String>,
    /// The listed page this node opens; a grouping node opens none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "DOCUMENT_ID_PATTERN", length(max = "MAX_ID_BYTES"))]
    pub page_id: Option<String>,
    /// A page the document does not list, opened as a deferred page. A node
    /// names `pageId` or `deferredPage`, never both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deferred_page: Option<PageDescriptor>,
    /// How many members the node stands for, when the plugin counted them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = "MAX_OUTLINE_NODES"))]
    pub children: Vec<OutlineNode>,
    /// Children listed lazily: a retained projection returning a
    /// [`DocumentOutlineResultV1`], asked for only when the reader asks the
    /// Outline for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<OperationRef>,
}

/// A page a document does not list: what the Workbench needs to open it as a
/// route, name it before it is projected, and project it through `load`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentPageDescriptor")]
pub struct PageDescriptor {
    /// The page's identifier; the projected page carries the same one.
    #[schemars(regex = "DOCUMENT_ID_PATTERN", length(max = "MAX_ID_BYTES"))]
    pub id: String,
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub title: String,
    /// The page's Workbench icon before it is projected, as its crumb and
    /// subject bar draw it; the projected page states its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
    pub icon: Option<String>,
    /// What kind of thing the page is about, as its subject bar's eyebrow
    /// names it before the page is projected, such as `Row group`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub kind: Option<String>,
    /// Outermost first, ending with the page's own crumb.
    #[schemars(length(max = "MAX_BREADCRUMBS"))]
    pub breadcrumbs: Vec<Breadcrumb>,
    /// The operation returning the page whole as a [`DocumentPageResultV1`]:
    /// a retained projection, or a live read the reader starts by opening it.
    pub load: OperationRef,
}

/// One crumb of a page's trail, or one segment of a `rows` window's scope:
/// its words and the Workbench icon of the level it stands for, so a crumb
/// whose page the Session has not opened still draws that level's glyph in
/// that level's tone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentBreadcrumb")]
pub struct Breadcrumb {
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub label: String,
    /// The level's Workbench icon; absent draws the icon of the page the
    /// crumb leads to when the Session knows it, else a page's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
    pub icon: Option<String>,
}

/// One page of typed blocks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentPage")]
pub struct Page {
    #[schemars(regex = "DOCUMENT_ID_PATTERN", length(max = "MAX_ID_BYTES"))]
    pub id: String,
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub title: String,
    /// The page's Workbench icon: its subject bar, its crumb and, unless its
    /// outline node names another, its Outline row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
    pub icon: Option<String>,
    /// What kind of thing the page is about, as its subject bar's eyebrow,
    /// such as `Row group` or a Page's kind; absent reads as a document page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub kind: Option<String>,
    /// The crumbs from the target to this page, outermost first and ending
    /// with this page's own; the Workbench shows the title when it is empty.
    #[schemars(length(max = "MAX_BREADCRUMBS"))]
    pub breadcrumbs: Vec<Breadcrumb>,
    /// Facts drawn as tags on the page's subject bar, beside its title, such
    /// as a physical Page's kind after its Structure mark. Each is a scalar
    /// value: never a list, a link, a sort order or an absent value.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = "MAX_PAGE_TAGS"))]
    pub tags: Vec<Value>,
    /// The reads the page offers from its subject bar, each a link drawn as
    /// a data action with its icon, such as reading the page's rows into the
    /// Preview Tool or opening another page. Links only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = "MAX_PAGE_TAGS"))]
    pub actions: Vec<Value>,
    #[schemars(length(max = "MAX_PAGE_BLOCKS"))]
    pub blocks: Vec<Block>,
    /// A deferred page: its blocks are empty here and the Workbench projects
    /// them through this retained projection, which returns this page whole
    /// as a [`DocumentPageResultV1`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<OperationRef>,
    /// The page's detail read (ADR-0160): a live read returning this same
    /// page whole, completed with what only the source holds, such as a
    /// physical Page's decoded payload. The Workbench runs it when it shows
    /// the page and draws the page it returns in this one's place. A deferred
    /// page names none, and neither does the page a detail read returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<OperationRef>,
}

/// A plugin Function the Workbench may call with the Session's handle. The
/// Host's authority and capability checks apply to the call as to any other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentOperationRef")]
pub struct OperationRef {
    /// `<formatId>.<name>`, one of the producing plugin's own Functions.
    #[schemars(regex = "FUNCTION_ID_PATTERN", length(max = "MAX_FUNCTION_ID_BYTES"))]
    pub function_id: String,
    /// The plugin-private request object, sent as the Function's request (a
    /// deferred page) or as the `request` of a [`DocumentRowsRequestV1`].
    /// Its encoding is bounded by [`MAX_REQUEST_BYTES`].
    #[schemars(schema_with = "crate::wire::json_object")]
    pub request: serde_json::Value,
}

/// Which Workbench Tool presents a block instead of its page (ADR-0156,
/// ADR-0158): the Properties Tool, which states the page's own facts about
/// its subject (the landing page's are the target's), the Preview Tool's one
/// rows window, or the Physical entries Tool. `none` keeps the block on its
/// page.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentBlockTool")]
pub enum BlockTool {
    Properties,
    Preview,
    Physical,
    None,
}

/// What a block's reading rests on, as its card's provenance chip states it:
/// the decoder's own account of the source (`decoderNative`, the default for
/// every block but `rows`), a read observed at the source (`observedRead`,
/// the default for `rows`), or the source's own stored bytes, shown as they
/// are (`sourceArtifact`).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentBlockProvenance")]
pub enum BlockProvenance {
    DecoderNative,
    ObservedRead,
    SourceArtifact,
}

/// The tone of a block's card when it is not the tone its icon names, such
/// as a Physical layout card drawn with the data file's icon in the file's
/// tone. The tones are the Workbench's own; a plugin's structural levels are
/// named by their icons.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentBlockTone")]
pub enum BlockTone {
    File,
    Data,
    Schema,
}

/// The evidential tone of a table column, drawn as a tint down the column: a
/// structural fact beside the data (`metadata`), bytes as stored (`encoded`)
/// or a value the decoder derived (`derived`). A column of one of the
/// plugin's structural levels names the level instead ([`TableColumn::level`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentColumnTone")]
pub enum ColumnTone {
    Metadata,
    Encoded,
    Derived,
}

/// How much a reader reaches for one fact: first (`lead`), or only when
/// something looks wrong (`trace`). A row that names neither supports.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentRowRank")]
pub enum RowRank {
    Lead,
    Trace,
}

/// How a `keyValues` block presents its rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentKeyValuesLayout")]
pub enum KeyValuesLayout {
    /// The Account Grid's labelled facts, one row per term: the default.
    Facts,
    /// A strip of metric tiles above the page's cards, one per row: the
    /// row's icon, its value as the reading, its label and its `detail`. A
    /// link value is the tile's way in, and its label is the reading.
    Metrics,
    /// The stages of one path, in order, one per row (at most
    /// [`MAX_FLOW_STAGES`]): each row's label a caption over its value, an
    /// arrow from each stage into the next, and each row's `detail` a line
    /// under the path saying what that stage does.
    Flow,
}

/// One typed block of a page, tagged by `type` (a `custom` block's own
/// `kind` names its registered renderer). Every block may name the Tool that
/// presents it (see [`Block::tool`] for the defaults) and the Workbench icon
/// of its card (see [`Block::icon`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentBlock")]
pub enum Block {
    /// A labelled list of typed values: the Account Grid's facts, or, in the
    /// [`KeyValuesLayout::Metrics`] layout, a strip of metric tiles.
    #[serde(rename_all = "camelCase")]
    KeyValues {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        title: Option<String>,
        #[schemars(length(max = "MAX_KEY_VALUE_ROWS"))]
        rows: Vec<KeyValueRow>,
        /// How the rows are presented; absent is `facts`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layout: Option<KeyValuesLayout>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<BlockTool>,
        /// The card's Workbench icon; absent draws the block kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
        icon: Option<String>,
        /// The card's tone when it is not its icon's level's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<BlockTone>,
        /// What the card's reading rests on; absent is the kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provenance: Option<BlockProvenance>,
    },
    /// A bounded table of typed values. The rows are one window of a
    /// population: `offset` is the population position of the first row
    /// (0 when absent) and `total` counts the whole population when the rows
    /// do not cover it. `more` and `previous` name the operations that
    /// return this page again with the next or the previous window.
    /// `groups`, when present, partitions the columns into compound cells,
    /// each drawn as one two-line cell under one head (ADR-0156).
    #[serde(rename_all = "camelCase")]
    Table {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        title: Option<String>,
        #[schemars(length(min = 1, max = "MAX_TABLE_COLUMNS"))]
        columns: Vec<TableColumn>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(length(min = 1, max = "MAX_TABLE_COLUMNS"))]
        groups: Option<Vec<TableColumnGroup>>,
        #[schemars(
            length(max = "MAX_TABLE_ROWS"),
            inner(length(max = "MAX_TABLE_COLUMNS"))
        )]
        rows: Vec<Vec<Value>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        offset: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        more: Option<OperationRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous: Option<OperationRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<BlockTool>,
        /// The card's Workbench icon; absent draws the block kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
        icon: Option<String>,
        /// The card's tone when it is not its icon's level's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<BlockTone>,
        /// What the card's reading rests on; absent is the kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provenance: Option<BlockProvenance>,
    },
    /// A table whose rows nest: typed columns over rows listed in tree
    /// order, each under the row its `parentId` names (listed before it) at
    /// its parent's depth plus one, a root at depth 1. The Workbench
    /// discloses the groups, starting from `expanded`; keeps each subtree
    /// together under any sort; offers a filter over the rows' words when
    /// `filterable`; and opens a row's `link` from the row. `total` counts
    /// the whole tree when the rows do not cover it, and `more` names the
    /// operation that returns this page again with the tree's next window.
    #[serde(rename_all = "camelCase")]
    TreeTable {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        title: Option<String>,
        #[schemars(length(min = 1, max = "MAX_TABLE_COLUMNS"))]
        columns: Vec<TableColumn>,
        #[schemars(length(max = "MAX_TABLE_ROWS"))]
        rows: Vec<TreeTableRow>,
        /// Which groups start expanded.
        expanded: TreeTableExpansion,
        /// Whether the Workbench offers a filter over the rows' words.
        filterable: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        more: Option<OperationRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<BlockTool>,
        /// The card's Workbench icon; absent draws the block kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
        icon: Option<String>,
        /// The card's tone when it is not its icon's level's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<BlockTone>,
        /// What the card's reading rests on; absent is the kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provenance: Option<BlockProvenance>,
    },
    /// A labelled hierarchy.
    #[serde(rename_all = "camelCase")]
    Tree {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        title: Option<String>,
        root: TreeNode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<BlockTool>,
        /// The card's Workbench icon; absent draws the block kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
        icon: Option<String>,
        /// The card's tone when it is not its icon's level's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<BlockTone>,
        /// What the card's reading rests on; absent is the kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provenance: Option<BlockProvenance>,
    },
    /// Source text shown verbatim in a monospace face, never reformatted.
    #[serde(rename_all = "camelCase")]
    Code {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        title: Option<String>,
        #[schemars(regex = "CODE_LANGUAGE_PATTERN")]
        language: String,
        #[schemars(regex = "TEXT_PATTERN", length(max = "MAX_CODE_BYTES"))]
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<BlockTool>,
        /// The card's Workbench icon; absent draws the block kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
        icon: Option<String>,
        /// The card's tone when it is not its icon's level's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<BlockTone>,
        /// What the card's reading rests on; absent is the kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provenance: Option<BlockProvenance>,
    },
    /// Short labelled facts with a tone.
    #[serde(rename_all = "camelCase")]
    Badges {
        #[schemars(length(max = "MAX_BADGES"))]
        items: Vec<Badge>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<BlockTool>,
        /// The card's Workbench icon; absent draws the block kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
        icon: Option<String>,
        /// The card's tone when it is not its icon's level's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<BlockTone>,
        /// What the card's reading rests on; absent is the kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provenance: Option<BlockProvenance>,
    },
    /// Caveats the reader must see. With a `scope` they are the page's
    /// boundary account: what the named read could not settle, such as the
    /// Open Attempt's caveats, drawn at the foot of the page.
    #[serde(rename_all = "camelCase")]
    Warnings {
        #[schemars(
            length(max = "MAX_WARNINGS"),
            inner(regex = "STATEMENT_PATTERN", length(max = "MAX_TEXT_BYTES"))
        )]
        items: Vec<String>,
        /// Whose caveats these are: the read that produced them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        scope: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<BlockTool>,
        /// The card's Workbench icon; absent draws the block kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
        icon: Option<String>,
        /// The card's tone when it is not its icon's level's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<BlockTone>,
        /// What the card's reading rests on; absent is the kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provenance: Option<BlockProvenance>,
    },
    /// An Arrow-framed tabular window loaded lazily, and only on an explicit
    /// reader action, through the plugin's live read `operation`.
    #[serde(rename_all = "camelCase")]
    Rows {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        title: Option<String>,
        operation: OperationRef,
        /// The columns the window will carry, when the plugin knows them
        /// before any row is read.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(length(max = "MAX_COLUMNS_HINT"))]
        columns_hint: Option<Vec<TableColumn>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<BlockTool>,
        /// The card's Workbench icon; absent draws the block kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
        icon: Option<String>,
        /// The card's tone when it is not its icon's level's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<BlockTone>,
        /// What the card's reading rests on; absent is the kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provenance: Option<BlockProvenance>,
    },
    /// A bounded sample of stored bytes as the source holds them, drawn as
    /// offsets, hexadecimal and printable ASCII, each byte selectable to
    /// read its value. Each named range is drawn in its tone over a legend
    /// that names it; `note` says what the ranges cannot, such as the codec
    /// the bytes are stored under. `total` counts the stored bytes the
    /// sample is the first of, when the source states them.
    #[serde(rename_all = "camelCase")]
    Bytes {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        title: Option<String>,
        /// The sample, at most [`MAX_BYTE_SAMPLE_BYTES`] bytes.
        #[schemars(regex = "HEX_PATTERN", length(max = "MAX_BYTE_SAMPLE_HEX"))]
        hex: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<u64>,
        /// Named ranges of the sample, in order and apart, each inside it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[schemars(length(max = "MAX_BYTE_SEGMENTS"))]
        segments: Vec<ByteSegment>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        note: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<BlockTool>,
        /// The card's Workbench icon; absent draws the block kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
        icon: Option<String>,
        /// The card's tone when it is not its icon's level's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<BlockTone>,
        /// What the card's reading rests on; absent is the kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provenance: Option<BlockProvenance>,
    },
    /// An escape hatch rendered only by a renderer the plugin's frontend
    /// registered for `kind`. Where no renderer draws it, or the registered
    /// one fails, its `fallback` blocks stand in; without them it is an
    /// explained placeholder.
    #[serde(rename_all = "camelCase")]
    Custom {
        #[schemars(regex = "CUSTOM_KIND_PATTERN")]
        kind: String,
        /// Its encoding is bounded by [`MAX_CUSTOM_PAYLOAD_BYTES`].
        payload: serde_json::Value,
        /// At most [`MAX_CUSTOM_FALLBACK_BLOCKS`] static blocks drawn in the
        /// custom block's place when its picture is not: `keyValues`,
        /// `table`, `tree`, `code`, `bytes`, `badges` or `warnings`, each
        /// naming no Tool of its own.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[schemars(length(max = "MAX_CUSTOM_FALLBACK_BLOCKS"))]
        fallback: Vec<Block>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<BlockTool>,
        /// The card's Workbench icon; absent draws the block kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
        icon: Option<String>,
        /// The card's tone when it is not its icon's level's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<BlockTone>,
        /// What the card's reading rests on; absent is the kind's default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provenance: Option<BlockProvenance>,
    },
}

/// One named range of a [`Block::Bytes`] sample, counted from the sample's
/// first byte.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentByteSegment")]
pub struct ByteSegment {
    /// What the range holds, as the legend names it.
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub label: String,
    pub offset: u64,
    /// At least one byte.
    pub length: u64,
    pub tone: ByteTone,
}

/// What a range of stored bytes holds, which its tint tells apart: how the
/// values nest (`structure`, such as Parquet repetition levels), which of
/// them are present (`presence`, such as definition levels or a null
/// bitmap), the values themselves (`values`), the dictionary they index
/// (`dictionary`), or bytes that cannot be told apart as stored (`opaque`,
/// such as a compressed payload).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentByteTone")]
pub enum ByteTone {
    Structure,
    Presence,
    Values,
    Dictionary,
    Opaque,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentKeyValueRow")]
pub struct KeyValueRow {
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub label: String,
    pub value: Value,
    /// The row's Workbench icon, drawn beside its label (and as a metric
    /// tile's icon); absent draws none, or the block's icon on a tile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
    pub icon: Option<String>,
    /// How much a reader reaches for this fact; absent supports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<RowRank>,
    /// A short line under a metric tile's reading, as the plugin wrote it,
    /// such as what the number counts, or what a flow's stage does; a facts
    /// row offers it as its label's description. A row names `detail` or
    /// `detailParts`, never both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub detail: Option<String>,
    /// The same line composed of words and typed readings, which the
    /// Workbench formats as it formats any value (a byte count through its
    /// byte formatter), such as `of <uncompressed bytes> uncompressed ·
    /// <ratio>×`. The parts join with nothing between them, so words carry
    /// their own spaces; their words together are bounded as one label.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = "MAX_DETAIL_PARTS"))]
    pub detail_parts: Vec<DetailPart>,
}

/// One part of a key-value row's composed detail: words as the plugin wrote
/// them, or a reading the Workbench formats through its i18n formatters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentDetailPart")]
pub enum DetailPart {
    /// Words, spaces included.
    Text {
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        value: String,
    },
    /// A finite number; integers are exact up to [`MAX_EXACT_INTEGER`].
    Number { value: f64 },
    /// A byte count.
    Bytes { value: u64 },
    /// A duration in milliseconds.
    Duration { value: u64 },
    /// A compression ratio, read as a factor beside its band, as the value
    /// of that kind is.
    CompressionRatio { value: f64 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentTableColumn")]
pub struct TableColumn {
    /// Unique within its table; any bounded text, such as a source column name.
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub id: String,
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub label: String,
    /// The kind of the column's values; a cell may also be `absent`.
    pub kind: ValueKind,
    /// The column's evidential tint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<ColumnTone>,
    /// The structural level the column's values belong to, one the producing
    /// plugin declares; the Workbench tints the column in that level's
    /// palette slot. A column names a tone or a level, not both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "LEVEL_ID_PATTERN")]
    pub level: Option<String>,
}

/// One compound cell of a `table` (ADR-0156): several of its columns drawn as
/// one two-line cell under one head. The first part is the cell's first line
/// and the column a sort orders the group by; the others share its second
/// line. A part may carry a few words before and after its value — "of",
/// "rows", "min" — which are drawn only beside a stated value: an absent one
/// states its reason alone. A table's groups name each of its columns once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentTableColumnGroup")]
pub struct TableColumnGroup {
    /// The cell's head.
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub label: String,
    #[schemars(length(min = 1, max = "MAX_GROUP_PARTS"))]
    pub parts: Vec<TableGroupPart>,
}

/// One column of a compound cell, by its `id`, with the words around it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentTableGroupPart")]
pub struct TableGroupPart {
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub column: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_GROUP_WORD_BYTES"))]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_GROUP_WORD_BYTES"))]
    pub after: Option<String>,
}

impl TableColumnGroup {
    /// A compound cell headed `label` over `parts`, the first its first line.
    pub fn new(label: impl Into<String>, parts: impl IntoIterator<Item = TableGroupPart>) -> Self {
        Self {
            label: label.into(),
            parts: parts.into_iter().collect(),
        }
    }
}

impl TableGroupPart {
    /// The column `id`'s value, with no words around it.
    pub fn of(column: impl Into<String>) -> Self {
        Self {
            column: column.into(),
            before: None,
            after: None,
        }
    }

    /// With `words` before the value, such as "of".
    pub fn before(mut self, words: impl Into<String>) -> Self {
        self.before = Some(words.into());
        self
    }

    /// With `words` after the value, such as "rows".
    pub fn after(mut self, words: impl Into<String>) -> Self {
        self.after = Some(words.into());
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentTreeNode")]
pub struct TreeNode {
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub label: String,
    /// The node's Workbench icon, drawn before its label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = "MAX_TREE_NODES"))]
    pub children: Vec<TreeNode>,
}

/// One row of a `treeTable` block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentTreeTableRow")]
pub struct TreeTableRow {
    /// Unique within its block, route-safe like a page identifier.
    #[schemars(regex = "DOCUMENT_ID_PATTERN", length(max = "MAX_ID_BYTES"))]
    pub id: String,
    /// The row this row nests under, listed before it; absent for a root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "DOCUMENT_ID_PATTERN", length(max = "MAX_ID_BYTES"))]
    pub parent_id: Option<String>,
    /// 1 for a root, else its parent's depth plus one.
    #[schemars(range(min = 1, max = "MAX_TREE_DEPTH"))]
    pub depth: u8,
    /// One value per column, of the column's kind or `absent`.
    #[schemars(length(max = "MAX_TABLE_COLUMNS"))]
    pub cells: Vec<Value>,
    /// Where the row leads: its first cell opens it, and so does the row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<LinkTarget>,
    /// The row's Workbench icon, drawn before its first cell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
    pub icon: Option<String>,
}

/// Which groups of a `treeTable` block start expanded; the reader changes it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentTreeTableExpansion")]
pub enum TreeTableExpansion {
    /// Every group: the whole tree is shown.
    All {},
    /// The groups at `depth` or above (a root is at depth 1), so the rows
    /// down to `depth + 1` are shown.
    Depth {
        #[schemars(range(min = 1, max = "MAX_TREE_DEPTH"))]
        depth: u8,
    },
    /// No group: only the roots are shown.
    None {},
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentBadge")]
pub struct Badge {
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub label: String,
    pub tone: BadgeTone,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentBadgeTone")]
pub enum BadgeTone {
    Neutral,
    Info,
    Success,
    Warning,
    Danger,
}

/// One typed value. The frontend formats numbers, byte counts, durations and
/// timestamps through its i18n formatters and shows text, paths and
/// revisions exactly as written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentValue")]
pub enum Value {
    Text {
        #[schemars(regex = "TEXT_PATTERN", length(max = "MAX_TEXT_BYTES"))]
        value: String,
        /// The Semantic Mark ID the Adapter classified this text into, such
        /// as the Data Type family of a type label or the Value Encoding of
        /// an encoding token; its glyph is drawn before the untouched text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "MARK_ID_PATTERN", length(max = "MAX_MARK_ID_BYTES"))]
        mark: Option<String>,
    },
    /// A finite number; integers are exact up to [`MAX_EXACT_INTEGER`]. `of`
    /// names the whole it is a part of, such as the values a null count is
    /// counted among, and the Workbench marks the share; a reading that is
    /// no share names none.
    Number {
        value: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<f64>,
    },
    /// A byte count. `of` names the whole it is a part of, such as the
    /// uncompressed bytes the stored bytes encode; a reading equal to its
    /// whole is the scale its parts are measured against.
    Bytes {
        value: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<u64>,
    },
    /// A duration in milliseconds.
    Duration {
        value: u64,
    },
    /// An RFC 3339 instant as the source reported it.
    Timestamp {
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_TIMESTAMP_BYTES"))]
        value: String,
    },
    Boolean {
        value: bool,
    },
    Path {
        #[schemars(regex = "TEXT_PATTERN", length(max = "MAX_TEXT_BYTES"))]
        value: String,
    },
    Revision {
        #[schemars(regex = "TEXT_PATTERN", length(max = "MAX_TEXT_BYTES"))]
        value: String,
    },
    /// A way on from this value: another page, a page the document does not
    /// list, or a rows window. Following one is a reader action; a link to a
    /// page performs no source read unless its descriptor's `load` is a live
    /// read, and a rows link reads only when activated.
    Link {
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        label: String,
        target: LinkTarget,
        /// A Workbench icon drawn before the label, such as the kind of page
        /// the link opens. A link names `icon` or `mark`, never both.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
        icon: Option<String>,
        /// A Semantic Mark ID drawn before the label, as on a text value.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "MARK_ID_PATTERN", length(max = "MAX_MARK_ID_BYTES"))]
        mark: Option<String>,
    },
    /// A share by definition, from 0 to 1, such as the fraction of a Row
    /// Group's Column Chunks that carry a Page index; drawn as a bar with
    /// its percentage.
    Coverage {
        value: f64,
    },
    /// A state, as a tag in its tone when its meaning carries a judgement: a
    /// structure the Session holds (`positive`), or a bound a read reached
    /// (`warning`); a `neutral` state is the plain words, so a column can
    /// state judged and unjudged states of one kind.
    Status {
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        label: String,
        tone: StatusTone,
    },
    /// A literal of the source shown verbatim in the monospace face, such as
    /// a statistic's value, a checksum or a writer's name. `note` says where
    /// it comes from, offered as its tooltip.
    Code {
        #[schemars(regex = "TEXT_PATTERN", length(max = "MAX_TEXT_BYTES"))]
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        note: Option<String>,
    },
    /// Stored bytes in hexadecimal, at most [`MAX_BYTE_SAMPLE_BYTES`], such
    /// as the first bytes of a payload section, in the tone of the range
    /// they belong to when the Adapter names one.
    Hex {
        #[schemars(regex = "HEX_PATTERN", length(max = "MAX_BYTE_SAMPLE_HEX"))]
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<ByteTone>,
    },
    /// A data type label as the source names it, the Data Type family the
    /// Adapter classified it into (whose mark is drawn before it) and the
    /// layer it belongs to, which the tag's shape tells apart.
    Type {
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        value: String,
        family: crate::DataTypeFamily,
        layer: TypeLayer,
    },
    /// How much smaller the stored bytes are than the bytes they encode:
    /// the bytes before compression over the bytes stored, finite and not
    /// negative. The Workbench reads it as a factor (`3.21×`) beside the
    /// observational band it falls in (below one, low, moderate, elevated,
    /// high), which is a reading of the ratio and never a judgement of it.
    CompressionRatio {
        value: f64,
    },
    /// The order rows are declared to be sorted in: its keys, most
    /// significant first, each with its direction and, when the source
    /// states it, where its nulls land. The Workbench draws each key's
    /// column as written, then its direction and null placement as marks.
    SortOrder {
        #[schemars(length(min = 1, max = "MAX_SORT_KEYS"))]
        keys: Vec<SortKey>,
    },
    /// A few scalar values in one place, each drawn as itself: a text
    /// beside its own mark, a number through the formatters. It holds no
    /// list, link, sort order or absent value, and names at least one item.
    /// `joint` says how the items relate: each becomes the next (`flow`,
    /// such as a physical type into its logical type) or they are one
    /// summary (`dot`); absent sets them side by side.
    List {
        #[schemars(length(min = 1, max = "MAX_LIST_ITEMS"))]
        items: Vec<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        joint: Option<ListJoint>,
    },
    /// No value, and why: the source did not report one, or it was not read.
    Absent {
        #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
        reason: String,
    },
}

/// One key of a [`Value::SortOrder`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentSortKey")]
pub struct SortKey {
    /// What the rows are sorted on, as the source names it, such as a
    /// column path.
    #[schemars(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))]
    pub column: String,
    pub direction: SortDirection,
    /// Where nulls land in this key's order; absent when the source does
    /// not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nulls: Option<NullPlacement>,
}

/// Which way one sort key runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentSortDirection")]
pub enum SortDirection {
    Ascending,
    Descending,
}

/// Where one sort key's nulls land: before or after every value.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentNullPlacement")]
pub enum NullPlacement {
    First,
    Last,
}

/// The tone of a [`Value::Status`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentStatusTone")]
pub enum StatusTone {
    Neutral,
    Positive,
    Warning,
}

/// The layer a [`Value::Type`] belongs to: how the source stores values
/// (`physical`) or what they mean (`logical`).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentTypeLayer")]
pub enum TypeLayer {
    Physical,
    Logical,
}

/// How the items of a [`Value::List`] relate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentListJoint")]
pub enum ListJoint {
    /// Each item becomes the next, drawn with a flow arrow between them.
    Flow,
    /// The items are one summary, drawn as pills with a dot between them.
    Dot,
}

/// Where a [`Value::Link`] leads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "DocumentLinkTarget")]
pub enum LinkTarget {
    /// A page the document lists.
    #[serde(rename_all = "camelCase")]
    Page {
        #[schemars(regex = "DOCUMENT_ID_PATTERN", length(max = "MAX_ID_BYTES"))]
        page_id: String,
    },
    /// A page the document does not list.
    DeferredPage { page: Box<PageDescriptor> },
    /// One window of a live read, read into the File Tab's Preview Tool.
    Rows { operation: OperationRef },
}

/// The kind of a [`Value`], for a table column.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "DocumentValueKind")]
pub enum ValueKind {
    Text,
    Number,
    Bytes,
    Duration,
    Timestamp,
    Boolean,
    Path,
    Revision,
    Link,
    Coverage,
    Status,
    Code,
    Hex,
    Type,
    CompressionRatio,
    SortOrder,
    List,
}

impl Value {
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text {
            value: value.into(),
            mark: None,
        }
    }

    /// Text drawn after the glyph of the Semantic Mark it was classified
    /// into, such as a type label and its Data Type family's mark.
    pub fn marked(value: impl Into<String>, mark: impl Into<String>) -> Self {
        Self::Text {
            value: value.into(),
            mark: Some(mark.into()),
        }
    }

    /// A count or measure; integer counts above [`MAX_EXACT_INTEGER`] must
    /// travel as text instead.
    pub fn number(value: impl Into<f64>) -> Self {
        Self::Number {
            value: value.into(),
            of: None,
        }
    }

    pub fn count(value: u64) -> Self {
        if value <= MAX_EXACT_INTEGER {
            Self::Number {
                value: value as f64,
                of: None,
            }
        } else {
            Self::Text {
                value: value.to_string(),
                mark: None,
            }
        }
    }

    /// A count that is a part of `whole`, such as nulls among values; a
    /// count beyond the exact range travels as text, with no share.
    pub fn count_of(value: u64, whole: u64) -> Self {
        match Self::count(value) {
            Self::Number { value, .. } if whole <= MAX_EXACT_INTEGER => Self::Number {
                value,
                of: Some(whole as f64),
            },
            other => other,
        }
    }

    pub fn bytes(value: u64) -> Self {
        Self::Bytes { value, of: None }
    }

    /// A byte count that is a part of `whole`, such as stored bytes of the
    /// bytes they encode; the whole itself is `bytes_of(whole, whole)`.
    pub fn bytes_of(value: u64, whole: u64) -> Self {
        Self::Bytes {
            value,
            of: Some(whole),
        }
    }

    /// A share from 0 to 1.
    pub fn coverage(fraction: f64) -> Self {
        Self::Coverage { value: fraction }
    }

    /// A state in its tone.
    pub fn status(label: impl Into<String>, tone: StatusTone) -> Self {
        Self::Status {
            label: label.into(),
            tone,
        }
    }

    /// A literal of the source, in the monospace face.
    pub fn code(value: impl Into<String>) -> Self {
        Self::Code {
            value: value.into(),
            note: None,
        }
    }

    /// A literal of the source with where it comes from as its tooltip.
    pub fn noted_code(value: impl Into<String>, note: impl Into<String>) -> Self {
        Self::Code {
            value: value.into(),
            note: Some(note.into()),
        }
    }

    /// Stored bytes in hexadecimal, in the tone of the range they belong to.
    pub fn hex(value: impl Into<String>, tone: Option<ByteTone>) -> Self {
        Self::Hex {
            value: value.into(),
            tone,
        }
    }

    /// A data type label, its family and its layer.
    pub fn data_type(
        value: impl Into<String>,
        family: crate::DataTypeFamily,
        layer: TypeLayer,
    ) -> Self {
        Self::Type {
            value: value.into(),
            family,
            layer,
        }
    }

    pub fn timestamp(value: impl Into<String>) -> Self {
        Self::Timestamp {
            value: value.into(),
        }
    }

    pub fn boolean(value: bool) -> Self {
        Self::Boolean { value }
    }

    pub fn path(value: impl Into<String>) -> Self {
        Self::Path {
            value: value.into(),
        }
    }

    pub fn revision(value: impl Into<String>) -> Self {
        Self::Revision {
            value: value.into(),
        }
    }

    pub fn link(label: impl Into<String>, target: LinkTarget) -> Self {
        Self::Link {
            label: label.into(),
            target,
            icon: None,
            mark: None,
        }
    }

    /// A link drawn after a Workbench icon, such as the kind of page it opens.
    pub fn icon_link(
        label: impl Into<String>,
        target: LinkTarget,
        icon: impl Into<String>,
    ) -> Self {
        Self::Link {
            label: label.into(),
            target,
            icon: Some(icon.into()),
            mark: None,
        }
    }

    /// A link drawn after the glyph of a Semantic Mark, such as a type label
    /// that opens its field's page.
    pub fn marked_link(
        label: impl Into<String>,
        target: LinkTarget,
        mark: impl Into<String>,
    ) -> Self {
        Self::Link {
            label: label.into(),
            target,
            icon: None,
            mark: Some(mark.into()),
        }
    }

    /// Several scalar values drawn side by side, each as itself.
    pub fn list(items: Vec<Value>) -> Self {
        Self::List { items, joint: None }
    }

    /// Several scalar values joined as `joint` says they relate.
    pub fn joined(items: Vec<Value>, joint: ListJoint) -> Self {
        Self::List {
            items,
            joint: Some(joint),
        }
    }

    /// A compression ratio, uncompressed over stored bytes.
    pub fn compression_ratio(value: impl Into<f64>) -> Self {
        Self::CompressionRatio {
            value: value.into(),
        }
    }

    /// A declared sort order, most significant key first.
    pub fn sort_order(keys: Vec<SortKey>) -> Self {
        Self::SortOrder { keys }
    }

    pub fn absent(reason: impl Into<String>) -> Self {
        Self::Absent {
            reason: reason.into(),
        }
    }

    /// The column kind this value satisfies; `None` for `absent`.
    pub fn kind(&self) -> Option<ValueKind> {
        match self {
            Self::Text { .. } => Some(ValueKind::Text),
            Self::Number { .. } => Some(ValueKind::Number),
            Self::Bytes { .. } => Some(ValueKind::Bytes),
            Self::Duration { .. } => Some(ValueKind::Duration),
            Self::Timestamp { .. } => Some(ValueKind::Timestamp),
            Self::Boolean { .. } => Some(ValueKind::Boolean),
            Self::Path { .. } => Some(ValueKind::Path),
            Self::Revision { .. } => Some(ValueKind::Revision),
            Self::Link { .. } => Some(ValueKind::Link),
            Self::Coverage { .. } => Some(ValueKind::Coverage),
            Self::Status { .. } => Some(ValueKind::Status),
            Self::Code { .. } => Some(ValueKind::Code),
            Self::Hex { .. } => Some(ValueKind::Hex),
            Self::Type { .. } => Some(ValueKind::Type),
            Self::CompressionRatio { .. } => Some(ValueKind::CompressionRatio),
            Self::SortOrder { .. } => Some(ValueKind::SortOrder),
            Self::List { .. } => Some(ValueKind::List),
            Self::Absent { .. } => None,
        }
    }
}

impl DetailPart {
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text {
            value: value.into(),
        }
    }

    pub fn number(value: impl Into<f64>) -> Self {
        Self::Number {
            value: value.into(),
        }
    }

    pub fn bytes(value: u64) -> Self {
        Self::Bytes { value }
    }

    pub fn duration(milliseconds: u64) -> Self {
        Self::Duration {
            value: milliseconds,
        }
    }

    /// A compression ratio, uncompressed over stored bytes.
    pub fn compression_ratio(value: impl Into<f64>) -> Self {
        Self::CompressionRatio {
            value: value.into(),
        }
    }
}

impl SortKey {
    /// A key with no stated null placement.
    pub fn new(column: impl Into<String>, direction: SortDirection) -> Self {
        Self {
            column: column.into(),
            direction,
            nulls: None,
        }
    }

    /// This key with its nulls placed first or last.
    pub fn with_nulls(mut self, nulls: NullPlacement) -> Self {
        self.nulls = Some(nulls);
        self
    }
}

impl Breadcrumb {
    /// A crumb that names no icon.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon: None,
        }
    }

    /// A crumb drawn with the Workbench icon of its level.
    pub fn with_icon(label: impl Into<String>, icon: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon: Some(icon.into()),
        }
    }
}

impl From<&str> for Breadcrumb {
    fn from(label: &str) -> Self {
        Self::new(label)
    }
}

impl From<String> for Breadcrumb {
    fn from(label: String) -> Self {
        Self::new(label)
    }
}

impl KeyValueRow {
    /// A row with no icon and no detail.
    pub fn new(label: impl Into<String>, value: Value) -> Self {
        Self {
            label: label.into(),
            value,
            icon: None,
            rank: None,
            detail: None,
            detail_parts: Vec::new(),
        }
    }

    /// This row as a reader's first reading.
    pub fn lead(mut self) -> Self {
        self.rank = Some(RowRank::Lead);
        self
    }

    /// This row as a reading a reader reaches for only when something looks
    /// wrong.
    pub fn trace(mut self) -> Self {
        self.rank = Some(RowRank::Trace);
        self
    }

    /// This row drawn beside a Workbench icon.
    pub fn with_icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// This row with a short line under its metric tile's reading, or,
    /// as a flow's stage, under the path.
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// This row with a detail line composed of words and typed readings the
    /// Workbench formats.
    pub fn with_detail_parts(mut self, parts: Vec<DetailPart>) -> Self {
        self.detail_parts = parts;
        self
    }
}

impl OperationRef {
    /// An operation with an empty request object.
    pub fn new(function_id: impl Into<String>) -> Self {
        Self {
            function_id: function_id.into(),
            request: serde_json::Value::Object(serde_json::Map::new()),
        }
    }

    /// An operation with a request object.
    pub fn with_request(function_id: impl Into<String>, request: serde_json::Value) -> Self {
        Self {
            function_id: function_id.into(),
            request,
        }
    }
}

impl LinkTarget {
    pub fn page(page_id: impl Into<String>) -> Self {
        Self::Page {
            page_id: page_id.into(),
        }
    }

    pub fn deferred(page: PageDescriptor) -> Self {
        Self::DeferredPage {
            page: Box::new(page),
        }
    }

    pub fn rows(operation: OperationRef) -> Self {
        Self::Rows { operation }
    }
}

impl Block {
    /// The Tool that presents this block: its own `tool`, else `preview` for
    /// a `rows` block and `none`, its page, for the rest.
    pub fn tool(&self) -> BlockTool {
        let (declared, default) = match self {
            Self::Rows { tool, .. } => (tool, BlockTool::Preview),
            Self::KeyValues { tool, .. }
            | Self::Table { tool, .. }
            | Self::TreeTable { tool, .. }
            | Self::Tree { tool, .. }
            | Self::Code { tool, .. }
            | Self::Badges { tool, .. }
            | Self::Warnings { tool, .. }
            | Self::Bytes { tool, .. }
            | Self::Custom { tool, .. } => (tool, BlockTool::None),
        };
        declared.unwrap_or(default)
    }

    /// This block presented by `presenter` rather than its kind's default.
    pub fn with_tool(mut self, presenter: BlockTool) -> Self {
        match &mut self {
            Self::KeyValues { tool, .. }
            | Self::Table { tool, .. }
            | Self::TreeTable { tool, .. }
            | Self::Tree { tool, .. }
            | Self::Code { tool, .. }
            | Self::Badges { tool, .. }
            | Self::Warnings { tool, .. }
            | Self::Rows { tool, .. }
            | Self::Bytes { tool, .. }
            | Self::Custom { tool, .. } => *tool = Some(presenter),
        }
        self
    }

    /// This block's card in `tone` rather than its icon's level's.
    pub fn with_tone(mut self, card_tone: BlockTone) -> Self {
        match &mut self {
            Self::KeyValues { tone, .. }
            | Self::Table { tone, .. }
            | Self::TreeTable { tone, .. }
            | Self::Tree { tone, .. }
            | Self::Code { tone, .. }
            | Self::Badges { tone, .. }
            | Self::Warnings { tone, .. }
            | Self::Rows { tone, .. }
            | Self::Bytes { tone, .. }
            | Self::Custom { tone, .. } => *tone = Some(card_tone),
        }
        self
    }

    /// This block's card resting on `source` rather than its kind's default.
    pub fn with_provenance(mut self, source: BlockProvenance) -> Self {
        match &mut self {
            Self::KeyValues { provenance, .. }
            | Self::Table { provenance, .. }
            | Self::TreeTable { provenance, .. }
            | Self::Tree { provenance, .. }
            | Self::Code { provenance, .. }
            | Self::Badges { provenance, .. }
            | Self::Warnings { provenance, .. }
            | Self::Rows { provenance, .. }
            | Self::Bytes { provenance, .. }
            | Self::Custom { provenance, .. } => *provenance = Some(source),
        }
        self
    }

    /// The Workbench icon the block names for its card, if any.
    pub fn icon(&self) -> Option<&str> {
        match self {
            Self::KeyValues { icon, .. }
            | Self::Table { icon, .. }
            | Self::TreeTable { icon, .. }
            | Self::Tree { icon, .. }
            | Self::Code { icon, .. }
            | Self::Badges { icon, .. }
            | Self::Warnings { icon, .. }
            | Self::Rows { icon, .. }
            | Self::Bytes { icon, .. }
            | Self::Custom { icon, .. } => icon.as_deref(),
        }
    }
}

/// The common Session identity an Open result publishes beside its document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentOverviewV1 {
    #[schemars(regex = "STATEMENT_PATTERN", length(max = "MAX_TEXT_BYTES"))]
    pub session_id: String,
    #[schemars(regex = "STATEMENT_PATTERN", length(max = "MAX_TEXT_BYTES"))]
    pub source_name: String,
    #[schemars(regex = "STATEMENT_PATTERN", length(max = "MAX_TEXT_BYTES"))]
    pub source_path: String,
    #[schemars(regex = "STATEMENT_PATTERN", length(max = "MAX_TEXT_BYTES"))]
    pub source_revision: String,
    pub file_size: u64,
    #[schemars(regex = "STATEMENT_PATTERN", length(max = "MAX_TEXT_BYTES"))]
    pub modified_at: String,
    #[schemars(
        length(max = "MAX_WARNINGS"),
        inner(regex = "TEXT_PATTERN", length(max = "MAX_TEXT_BYTES"))
    )]
    pub warnings: Vec<String>,
    /// The Query table `data`'s column names as SQL reads them, in schema
    /// order: each top-level field, and a struct's members as
    /// `parent.member`. List and map members have no such name and are not
    /// listed. SQL completion offers them; absent when the plugin states none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(
        length(max = "MAX_COLUMNS_HINT"),
        inner(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))
    )]
    pub query_columns: Vec<String>,
    /// The tables a Session's Query reads beside `data`, such as the
    /// structure the Open retained, each with its columns, in the order the
    /// plugin registers them. SQL completion offers them; absent when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = "MAX_QUERY_TABLES"))]
    pub query_tables: Vec<DocumentQueryTableV1>,
}

/// One table a Session's Query reads beside `data`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentQueryTableV1 {
    /// A lowercase SQL identifier other than `data` ([`valid_query_table_name`]).
    #[schemars(regex = "QUERY_TABLE_NAME_PATTERN")]
    pub name: String,
    /// Its column names in schema order, named as `query_columns` names
    /// `data`'s.
    #[schemars(
        length(max = "MAX_COLUMNS_HINT"),
        inner(regex = "LABEL_PATTERN", length(max = "MAX_LABEL_BYTES"))
    )]
    pub columns: Vec<String>,
}

/// The Open result of a document plugin (`prisena-open-document-v1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenDocumentResultV1 {
    /// [`OPEN_DOCUMENT_SCHEMA_V1`].
    #[schemars(schema_with = "open_document_schema")]
    pub schema_version: String,
    pub overview: DocumentOverviewV1,
    pub document: InspectionDocumentV1,
}

/// One deferred page, returned by the operation its `load` names
/// (`prisena-document-page-v1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentPageResultV1 {
    /// [`DOCUMENT_PAGE_SCHEMA_V1`].
    #[schemars(schema_with = "document_page_schema")]
    pub schema_version: String,
    pub page: Page,
}

/// Lazily listed outline children, returned by the retained projection an
/// outline node's `more` names (`prisena-document-outline-v1`). The nodes
/// follow those already listed; `more` lists the ones after them. A listed
/// node opens a deferred page or nothing: it cannot name a document page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentOutlineResultV1 {
    /// [`DOCUMENT_OUTLINE_SCHEMA_V1`].
    #[schemars(schema_with = "document_outline_schema")]
    pub schema_version: String,
    #[schemars(length(max = "MAX_OUTLINE_NODES"))]
    pub nodes: Vec<OutlineNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<OperationRef>,
}

/// The request a `rows` block's live read receives: the block's own request
/// object and the window the Workbench asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentRowsRequestV1 {
    #[schemars(schema_with = "crate::wire::json_object")]
    pub request: serde_json::Value,
    pub offset: u64,
    /// 1..=[`MAX_ROWS_WINDOW`].
    #[schemars(range(min = 1, max = "MAX_ROWS_WINDOW"))]
    pub limit: u64,
}

/// One column of a `rows` window: the Arrow field's name and exact type label,
/// described as a Query frame describes its columns.
pub type DocumentRowsColumn = crate::query_result::ResultColumn;

/// One per-row fact about the retained rows of a `rows` window that is not
/// data, such as which structural unit of the source holds each row: one
/// value per retained row, absent where the plugin cannot prove it. The
/// Workbench shows annotations beside the rows as metadata columns and never
/// as data columns of the Arrow table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentRowsAnnotation {
    /// Unique within its window.
    #[schemars(regex = "ANNOTATION_ID_PATTERN")]
    pub id: String,
    #[schemars(length(min = 1, max = "MAX_ROWS_NAME_CHARS"))]
    pub label: String,
    /// The Workbench icon of the structural level the values name, such as
    /// `rowGroup` for Row Group ordinals, drawn in the column's header in
    /// that level's tone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex = "ICON_NAME_PATTERN", length(max = "MAX_ICON_NAME_BYTES"))]
    pub icon: Option<String>,
    #[schemars(length(max = "MAX_ROWS_WINDOW"))]
    pub values: Vec<Option<u64>>,
    /// The page each distinct value opens, such as a Row Group ordinal's
    /// Row Group page: the Workbench draws those values as ways in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = "MAX_ANNOTATION_TARGETS"))]
    pub targets: Vec<DocumentRowsAnnotationTarget>,
}

/// The page one value of a [`DocumentRowsAnnotation`] opens.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentRowsAnnotationTarget {
    pub value: u64,
    pub page: PageDescriptor,
}

/// Why a `rows` window's scope cannot be read as rows: the reader's own
/// words and the plugin's stable code. The window then holds no rows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentRowsUnavailable {
    #[schemars(regex = "ANNOTATION_ID_PATTERN")]
    pub code: String,
    #[schemars(length(min = 1, max = "MAX_ROWS_TEXT_CHARS"))]
    pub message: String,
}

/// The JSON header of a `rows` window's tabular frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentRowsHeaderV1 {
    /// [`DOCUMENT_ROWS_SCHEMA_V1`].
    #[schemars(schema_with = "document_rows_schema")]
    pub schema_version: String,
    /// The window's first row, clamped to the population when it is known.
    pub offset: u64,
    /// The requested window size.
    #[schemars(range(min = 1, max = "MAX_ROWS_WINDOW"))]
    pub limit: u64,
    /// The whole row population, when the plugin knows it exactly.
    #[schemars(default)]
    pub total: Option<u64>,
    /// Present when the scope cannot be read as rows at all, and why; the
    /// window then retains no rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<DocumentRowsUnavailable>,
    /// What the rows are rows of: the trail of the structure they were read
    /// from, outermost first, each segment with its level's icon, such as a
    /// Row Group, one of its Column Chunks and one of its Pages. Empty when
    /// the rows are the whole source's.
    #[schemars(length(max = "MAX_BREADCRUMBS"))]
    pub scope: Vec<Breadcrumb>,
    /// One per Arrow field, in schema order.
    #[schemars(length(max = "MAX_ROWS_COLUMNS"))]
    pub columns: Vec<DocumentRowsColumn>,
    /// Columns carried, and columns the source has; a wider source carries a
    /// prefix of at most [`MAX_ROWS_COLUMNS`].
    pub captured_columns: u64,
    pub total_columns: u64,
    /// Rows in the Arrow stream.
    pub retained_rows: u64,
    /// Rows were dropped at the encoded response bound.
    pub byte_limited: bool,
    /// Top-level string and binary cells were cut to this many characters.
    #[schemars(range(min = 1, max = "MAX_ROWS_CELL_CHARACTERS"))]
    pub cell_character_limit: u64,
    pub truncated_cells: u64,
    /// Per-row facts beside the rows, one value per retained row.
    #[schemars(length(max = "MAX_ROWS_ANNOTATIONS"))]
    pub annotations: Vec<DocumentRowsAnnotation>,
    /// Facts about the window that are not warnings, such as what its rows
    /// are rows of.
    #[schemars(
        length(max = "MAX_ROWS_NOTES"),
        inner(length(min = 1, max = "MAX_ROWS_TEXT_CHARS"))
    )]
    pub notes: Vec<String>,
    #[schemars(
        length(max = "MAX_WARNINGS"),
        inner(length(min = 1, max = "MAX_ROWS_TEXT_CHARS"))
    )]
    pub warnings: Vec<String>,
}

/// Why a document, page or window is refused.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DocumentError {
    pub code: &'static str,
    pub subject: String,
}

impl DocumentError {
    fn new(code: &'static str, subject: impl Into<String>) -> Self {
        Self {
            code,
            subject: subject.into(),
        }
    }
}

impl std::fmt::Display for DocumentError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.subject)
    }
}

impl std::error::Error for DocumentError {}

type Checked = Result<(), DocumentError>;

fn limit(count: usize, maximum: usize, subject: &str) -> Checked {
    if count > maximum {
        Err(DocumentError::new("documentLimitExceeded", subject))
    } else {
        Ok(())
    }
}

/// A page or outline identifier: it appears in Workbench routes.
pub fn valid_document_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_ID_BYTES
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-'))
}

/// `<formatId>.<kebab-name>`: a lowercase alphanumeric format and a kebab name.
pub fn valid_function_id(value: &str) -> bool {
    let Some((format, name)) = value.split_once('.') else {
        return false;
    };
    value.len() <= 96
        && format.len() <= 64
        && format
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_lowercase)
        && format
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && !name.ends_with('-')
        && !name.contains("--")
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// A camelCase Workbench icon name, as `ICON_NAME_PATTERN` states it. Whether
/// this build binds the name is the Workbench's question, not the document's.
pub fn valid_icon_name(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_ICON_NAME_BYTES
        && bytes[0].is_ascii_lowercase()
        && bytes.iter().all(u8::is_ascii_alphanumeric)
}

/// A Semantic Mark ID as the registry derives it from a mark's path:
/// `<namespace>.<kebab>[.<kebab>…]`, as `MARK_ID_PATTERN` states it.
pub fn valid_mark_id(value: &str) -> bool {
    let mut segments = value.split('.');
    let Some(namespace) = segments.next() else {
        return false;
    };
    let kebab = |segment: &str| {
        !segment.is_empty()
            && !segment.starts_with('-')
            && !segment.ends_with('-')
            && !segment.contains("--")
            && segment
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    };
    let mut rest = 0_usize;
    value.len() <= MAX_MARK_ID_BYTES
        && namespace
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_lowercase)
        && namespace
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && segments.all(|segment| {
            rest += 1;
            kebab(segment)
        })
        && rest > 0
}

fn valid_custom_kind(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
}

fn valid_language(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 32
        && bytes[0].is_ascii_lowercase()
        && bytes.iter().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'+' | b'-')
        })
}

/// Bounded, non-empty, and free of control characters (a label is one line).
fn label(value: &str, subject: &str) -> Checked {
    if value.is_empty() || value.len() > MAX_LABEL_BYTES || value.chars().any(char::is_control) {
        Err(DocumentError::new("documentInvalidText", subject))
    } else {
        Ok(())
    }
}

/// Bounded text that may span lines and tabs but no other control character.
fn text(value: &str, maximum: usize, subject: &str) -> Checked {
    if value.len() > maximum
        || value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    {
        Err(DocumentError::new("documentInvalidText", subject))
    } else {
        Ok(())
    }
}

/// Non-empty bounded text, such as a warning or a note.
fn statement(value: &str, subject: &str) -> Checked {
    if value.is_empty() {
        Err(DocumentError::new("documentInvalidText", subject))
    } else {
        text(value, MAX_TEXT_BYTES, subject)
    }
}

fn icon(value: Option<&str>, subject: &str) -> Checked {
    match value {
        Some(name) if !valid_icon_name(name) => {
            Err(DocumentError::new("documentInvalidIcon", subject))
        }
        _ => Ok(()),
    }
}

fn mark(value: Option<&str>, subject: &str) -> Checked {
    match value {
        Some(id) if !valid_mark_id(id) => Err(DocumentError::new("documentInvalidMark", subject)),
        _ => Ok(()),
    }
}

fn identifier(value: &str, subject: &str) -> Checked {
    if valid_document_id(value) {
        Ok(())
    } else {
        Err(DocumentError::new("documentInvalidIdentifier", subject))
    }
}

fn exact_integer(value: u64, subject: &str) -> Checked {
    if value > MAX_EXACT_INTEGER {
        Err(DocumentError::new("documentInvalidValue", subject))
    } else {
        Ok(())
    }
}

fn encoded_len(value: &serde_json::Value) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |bytes| bytes.len())
}

fn breadcrumbs(crumbs: &[Breadcrumb], subject: &str) -> Checked {
    limit(crumbs.len(), MAX_BREADCRUMBS, subject)?;
    crumbs.iter().try_for_each(|crumb| {
        label(&crumb.label, subject)?;
        icon(crumb.icon.as_deref(), subject)
    })
}

/// Whether `value` spells stored bytes in hexadecimal: two lowercase digits
/// per byte, nothing between them, at most [`MAX_BYTE_SAMPLE_BYTES`] bytes.
pub fn valid_hex(value: &str) -> bool {
    value.len() <= MAX_BYTE_SAMPLE_HEX
        && value.len().is_multiple_of(2)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

fn hex(value: &str, subject: &str) -> Checked {
    if valid_hex(value) {
        Ok(())
    } else {
        Err(DocumentError::new("documentInvalidValue", subject))
    }
}

/// The named ranges of a `length`-byte sample: within their bound, each
/// labelled, at least one byte long and inside the sample, in order and
/// apart.
fn byte_segments(segments: &[ByteSegment], length: u64) -> Checked {
    limit(segments.len(), MAX_BYTE_SEGMENTS, "bytes segments")?;
    let mut next = 0;
    for segment in segments {
        label(&segment.label, "bytes segment")?;
        let end = segment.offset.checked_add(segment.length);
        if segment.length == 0 || segment.offset < next || end.is_none_or(|end| end > length) {
            return Err(DocumentError::new("documentInvalidValue", "bytes segment"));
        }
        next = segment.offset + segment.length;
    }
    Ok(())
}

/// A ratio is a finite reading that is not negative.
fn ratio(value: f64, subject: &str) -> Checked {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(DocumentError::new("documentInvalidValue", subject))
    }
}

/// One value drawn as itself beside others, as a list item or a page tag:
/// never a list, a link, a sort order or an absent value.
fn scalar(value: &Value, subject: &str) -> Checked {
    match value {
        Value::List { .. }
        | Value::Link { .. }
        | Value::SortOrder { .. }
        | Value::Absent { .. } => Err(DocumentError::new("documentInvalidValue", subject)),
        value => value.validate(subject),
    }
}

impl OperationRef {
    pub fn validate(&self) -> Checked {
        if !valid_function_id(&self.function_id) {
            return Err(DocumentError::new(
                "documentInvalidOperation",
                "operation function",
            ));
        }
        if !self.request.is_object() || encoded_len(&self.request) > MAX_REQUEST_BYTES {
            return Err(DocumentError::new(
                "documentInvalidOperation",
                "operation request",
            ));
        }
        Ok(())
    }
}

impl PageDescriptor {
    pub fn validate(&self) -> Checked {
        identifier(&self.id, "page descriptor id")?;
        label(&self.title, "page descriptor title")?;
        icon(self.icon.as_deref(), "page descriptor icon")?;
        optional_label(&self.kind, "page descriptor kind")?;
        breadcrumbs(&self.breadcrumbs, "breadcrumbs")?;
        self.load.validate()
    }
}

impl LinkTarget {
    pub fn validate(&self) -> Checked {
        match self {
            Self::Page { page_id } => identifier(page_id, "link page"),
            Self::DeferredPage { page } => page.validate(),
            Self::Rows { operation } => operation.validate(),
        }
    }
}

impl Value {
    pub fn validate(&self, subject: &str) -> Checked {
        match self {
            Self::Text {
                value,
                mark: text_mark,
            } => {
                mark(text_mark.as_deref(), subject)?;
                text(value, MAX_TEXT_BYTES, subject)
            }
            Self::Path { value } | Self::Revision { value } => text(value, MAX_TEXT_BYTES, subject),
            Self::Number { value, of } => {
                // A whole is a non-negative finite reading, as a part is finite.
                if !value.is_finite() || of.is_some_and(|whole| !whole.is_finite() || whole < 0.0) {
                    Err(DocumentError::new("documentInvalidValue", subject))
                } else {
                    Ok(())
                }
            }
            Self::Boolean { .. } => Ok(()),
            Self::Bytes { value, of } => {
                exact_integer(*value, subject)?;
                of.map_or(Ok(()), |whole| exact_integer(whole, subject))
            }
            Self::Duration { value } => exact_integer(*value, subject),
            Self::Coverage { value } => {
                if value.is_finite() && (0.0..=1.0).contains(value) {
                    Ok(())
                } else {
                    Err(DocumentError::new("documentInvalidValue", subject))
                }
            }
            Self::Status {
                label: status_label,
                ..
            } => label(status_label, subject),
            Self::Code { value, note } => {
                text(value, MAX_TEXT_BYTES, subject)?;
                note.as_deref().map_or(Ok(()), |note| label(note, subject))
            }
            Self::Hex { value, .. } => hex(value, subject),
            Self::Type { value, .. } => label(value, subject),
            Self::Timestamp { value } => {
                if value.is_empty() || value.len() > 64 || value.chars().any(char::is_control) {
                    Err(DocumentError::new("documentInvalidValue", subject))
                } else {
                    Ok(())
                }
            }
            Self::Link {
                label: link_label,
                target,
                icon: link_icon,
                mark: link_mark,
            } => {
                label(link_label, subject)?;
                icon(link_icon.as_deref(), subject)?;
                mark(link_mark.as_deref(), subject)?;
                if link_icon.is_some() && link_mark.is_some() {
                    return Err(DocumentError::new("documentInvalidIcon", subject));
                }
                target.validate()
            }
            Self::CompressionRatio { value } => ratio(*value, subject),
            Self::SortOrder { keys } => {
                if keys.is_empty() {
                    return Err(DocumentError::new("documentInvalidValue", subject));
                }
                limit(keys.len(), MAX_SORT_KEYS, "sort keys")?;
                keys.iter().try_for_each(|key| label(&key.column, subject))
            }
            Self::List { items, .. } => {
                if items.is_empty() {
                    return Err(DocumentError::new("documentInvalidValue", subject));
                }
                limit(items.len(), MAX_LIST_ITEMS, "list items")?;
                items.iter().try_for_each(|item| scalar(item, subject))
            }
            Self::Absent { reason } => label(reason, subject),
        }
    }

    /// The listed page this value links to, for the document's own check.
    fn linked_page(&self) -> Option<&str> {
        match self {
            Self::Link {
                target: LinkTarget::Page { page_id },
                ..
            } => Some(page_id),
            _ => None,
        }
    }
}

/// A composed detail: within its part bound, its words labels and together
/// no longer than one, its readings finite and exact, never beside `detail`.
fn detail_parts(row: &KeyValueRow) -> Checked {
    if row.detail_parts.is_empty() {
        return Ok(());
    }
    if row.detail.is_some() {
        return Err(DocumentError::new(
            "documentInvalidValue",
            "key-value detail and detail parts",
        ));
    }
    limit(
        row.detail_parts.len(),
        MAX_DETAIL_PARTS,
        "key-value detail parts",
    )?;
    let mut words = 0;
    for part in &row.detail_parts {
        match part {
            DetailPart::Text { value } => {
                label(value, "key-value detail part")?;
                words += value.len();
            }
            DetailPart::Number { value } if !value.is_finite() => {
                return Err(DocumentError::new(
                    "documentInvalidValue",
                    "key-value detail part",
                ));
            }
            DetailPart::Number { .. } => {}
            DetailPart::Bytes { value } | DetailPart::Duration { value } => {
                exact_integer(*value, "key-value detail part")?;
            }
            DetailPart::CompressionRatio { value } => ratio(*value, "key-value detail part")?,
        }
    }
    limit(words, MAX_LABEL_BYTES, "key-value detail words")
}

fn optional_label(value: &Option<String>, subject: &str) -> Checked {
    value
        .as_deref()
        .map_or(Ok(()), |value| label(value, subject))
}

fn optional_title(title: &Option<String>) -> Checked {
    title
        .as_deref()
        .map_or(Ok(()), |title| label(title, "block title"))
}

/// A table's compound cells name each of its columns exactly once, the words
/// around a value are short labels, and a cell draws at most a few columns.
fn table_groups(groups: &[TableColumnGroup], columns: &[TableColumn]) -> Checked {
    if groups.is_empty() {
        return Err(DocumentError::new("documentTableShape", "table groups"));
    }
    limit(groups.len(), MAX_TABLE_COLUMNS, "table groups")?;
    let mut named = BTreeSet::new();
    for group in groups {
        label(&group.label, "group label")?;
        if group.parts.is_empty() {
            return Err(DocumentError::new(
                "documentTableShape",
                "table group parts",
            ));
        }
        limit(group.parts.len(), MAX_GROUP_PARTS, "table group parts")?;
        for part in &group.parts {
            for words in [&part.before, &part.after].into_iter().flatten() {
                label(words, "group words")?;
                limit(words.len(), MAX_GROUP_WORD_BYTES, "group words")?;
            }
            if !columns.iter().any(|column| column.id == part.column)
                || !named.insert(part.column.as_str())
            {
                return Err(DocumentError::new("documentTableShape", "table groups"));
            }
        }
    }
    if named.len() != columns.len() {
        return Err(DocumentError::new("documentTableShape", "table groups"));
    }
    Ok(())
}

fn table_columns(columns: &[TableColumn], maximum: usize, subject: &str) -> Checked {
    limit(columns.len(), maximum, subject)?;
    let mut ids = BTreeSet::new();
    for column in columns {
        label(&column.id, "column id")?;
        label(&column.label, "column label")?;
        if !ids.insert(column.id.as_str()) {
            return Err(DocumentError::new("documentDuplicateColumn", subject));
        }
        if let Some(level) = &column.level
            && (column.tone.is_some() || !valid_level_id(level))
        {
            return Err(DocumentError::new("documentInvalidValue", "column level"));
        }
    }
    Ok(())
}

/// Whether `name` may name a table a Session's Query reads beside `data`: a
/// lowercase SQL identifier of at most 64 bytes ([`QUERY_TABLE_NAME_PATTERN`])
/// other than `data` itself.
pub fn valid_query_table_name(name: &str) -> bool {
    let mut characters = name.chars();
    name.len() <= 64
        && name != "data"
        && characters
            .next()
            .is_some_and(|first| first.is_ascii_lowercase())
        && characters.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

/// Column names as SQL reads them: labels, each listed once.
fn query_column_names(names: &[String], subject: &str) -> Checked {
    limit(names.len(), MAX_COLUMNS_HINT, subject)?;
    let mut seen = BTreeSet::new();
    names.iter().try_for_each(|name| {
        label(name, subject)?;
        if seen.insert(name.as_str()) {
            Ok(())
        } else {
            Err(DocumentError::new("documentDuplicateColumn", subject))
        }
    })
}

/// Whether `level` is a level id as a `plugin.json` declares one: a
/// lower-camel identifier of at most 64 bytes ([`LEVEL_ID_PATTERN`]).
pub fn valid_level_id(level: &str) -> bool {
    let mut characters = level.chars();
    level.len() <= 64
        && characters
            .next()
            .is_some_and(|first| first.is_ascii_lowercase())
        && characters.all(|character| character.is_ascii_alphanumeric())
}

impl TreeTableExpansion {
    pub fn validate(&self) -> Checked {
        match self {
            Self::Depth { depth } if *depth == 0 || usize::from(*depth) > MAX_TREE_DEPTH => Err(
                DocumentError::new("documentInvalidValue", "tree-table expansion"),
            ),
            _ => Ok(()),
        }
    }
}

/// One `treeTable` block's rows: within the row and depth bounds, each with
/// a unique identifier, under a parent listed before it at its parent's
/// depth plus one (a root at depth 1), one value per column of the column's
/// kind, and a valid link and icon.
fn tree_table_rows(rows: &[TreeTableRow], columns: &[TableColumn]) -> Checked {
    limit(rows.len(), MAX_TABLE_ROWS, "tree-table rows")?;
    let mut depths = BTreeMap::new();
    for row in rows {
        identifier(&row.id, "tree-table row id")?;
        icon(row.icon.as_deref(), "tree-table row icon")?;
        limit(usize::from(row.depth), MAX_TREE_DEPTH, "tree-table depth")?;
        let expected = match row.parent_id.as_deref() {
            None => 1,
            Some(parent) => {
                identifier(parent, "tree-table parent id")?;
                let Some(depth) = depths.get(parent) else {
                    return Err(DocumentError::new("documentTreeTableParent", &row.id));
                };
                u16::from(*depth) + 1
            }
        };
        if u16::from(row.depth) != expected {
            return Err(DocumentError::new("documentTreeTableDepth", &row.id));
        }
        if depths.insert(row.id.as_str(), row.depth).is_some() {
            return Err(DocumentError::new("documentDuplicateRow", &row.id));
        }
        if row.cells.len() != columns.len() {
            return Err(DocumentError::new(
                "documentTableShape",
                "tree-table row width",
            ));
        }
        for (value, column) in row.cells.iter().zip(columns) {
            value.validate("tree-table cell")?;
            if value.kind().is_some_and(|kind| kind != column.kind) {
                return Err(DocumentError::new(
                    "documentTableShape",
                    "tree-table cell kind",
                ));
            }
        }
        if let Some(link) = &row.link {
            link.validate()?;
        }
    }
    Ok(())
}

fn tree(node: &TreeNode, depth: usize, nodes: &mut usize) -> Checked {
    *nodes += 1;
    limit(*nodes, MAX_TREE_NODES, "tree nodes")?;
    limit(depth, MAX_TREE_DEPTH, "tree depth")?;
    label(&node.label, "tree label")?;
    icon(node.icon.as_deref(), "tree icon")?;
    if let Some(value) = &node.value {
        value.validate("tree value")?;
    }
    node.children
        .iter()
        .try_for_each(|child| tree(child, depth + 1, nodes))
}

fn tree_values<'a>(node: &'a TreeNode, values: &mut Vec<&'a Value>) {
    if let Some(value) = &node.value {
        values.push(value);
    }
    for child in &node.children {
        tree_values(child, values);
    }
}

/// Which Tools a block of this kind may name: a `rows` block is read into
/// the Preview Tool or on its page; the Properties Tool states facts, badges
/// and caveats; any other block stays on its page or is drawn by the
/// Physical entries Tool.
fn tool_admitted(block: &Block) -> bool {
    match (block, block.tool()) {
        (Block::Rows { .. }, BlockTool::Preview | BlockTool::None) => true,
        (Block::Rows { .. }, _) | (_, BlockTool::Preview) => false,
        (
            Block::KeyValues { .. } | Block::Badges { .. } | Block::Warnings { .. },
            BlockTool::Properties,
        ) => true,
        (_, BlockTool::Properties) => false,
        _ => true,
    }
}

impl Block {
    pub fn validate(&self) -> Checked {
        if !tool_admitted(self) {
            return Err(DocumentError::new("documentInvalidTool", "block tool"));
        }
        icon(self.icon(), "block icon")?;
        match self {
            Self::KeyValues {
                title,
                rows,
                layout,
                ..
            } => {
                optional_title(title)?;
                limit(rows.len(), MAX_KEY_VALUE_ROWS, "key-value rows")?;
                if *layout == Some(KeyValuesLayout::Flow) {
                    limit(rows.len(), MAX_FLOW_STAGES, "flow stages")?;
                }
                rows.iter().try_for_each(|row| {
                    label(&row.label, "key-value label")?;
                    icon(row.icon.as_deref(), "key-value icon")?;
                    if let Some(detail) = &row.detail {
                        label(detail, "key-value detail")?;
                    }
                    detail_parts(row)?;
                    row.value.validate("key-value value")
                })
            }
            Self::Table {
                title,
                columns,
                groups,
                rows,
                offset,
                total,
                more,
                previous,
                ..
            } => {
                optional_title(title)?;
                if columns.is_empty() {
                    return Err(DocumentError::new("documentTableShape", "table columns"));
                }
                table_columns(columns, MAX_TABLE_COLUMNS, "table columns")?;
                if let Some(groups) = groups {
                    table_groups(groups, columns)?;
                }
                limit(rows.len(), MAX_TABLE_ROWS, "table rows")?;
                for row in rows {
                    if row.len() != columns.len() {
                        return Err(DocumentError::new("documentTableShape", "table row width"));
                    }
                    for (value, column) in row.iter().zip(columns) {
                        value.validate("table cell")?;
                        if value.kind().is_some_and(|kind| kind != column.kind) {
                            return Err(DocumentError::new(
                                "documentTableShape",
                                "table cell kind",
                            ));
                        }
                    }
                }
                let first = offset.unwrap_or(0);
                exact_integer(first, "table offset")?;
                if let Some(total) = total {
                    exact_integer(*total, "table total")?;
                    if first.saturating_add(rows.len() as u64) > *total {
                        return Err(DocumentError::new("documentTableShape", "table total"));
                    }
                }
                more.as_ref().map_or(Ok(()), OperationRef::validate)?;
                previous.as_ref().map_or(Ok(()), OperationRef::validate)
            }
            Self::TreeTable {
                title,
                columns,
                rows,
                expanded,
                total,
                more,
                ..
            } => {
                optional_title(title)?;
                if columns.is_empty() {
                    return Err(DocumentError::new(
                        "documentTableShape",
                        "tree-table columns",
                    ));
                }
                table_columns(columns, MAX_TABLE_COLUMNS, "tree-table columns")?;
                expanded.validate()?;
                tree_table_rows(rows, columns)?;
                if let Some(total) = total {
                    exact_integer(*total, "tree-table total")?;
                    if rows.len() as u64 > *total {
                        return Err(DocumentError::new("documentTableShape", "tree-table total"));
                    }
                }
                more.as_ref().map_or(Ok(()), OperationRef::validate)
            }
            Self::Tree { title, root, .. } => {
                optional_title(title)?;
                tree(root, 1, &mut 0)
            }
            Self::Code {
                title,
                language,
                text: code,
                ..
            } => {
                optional_title(title)?;
                if !valid_language(language) {
                    return Err(DocumentError::new("documentInvalidText", "code language"));
                }
                text(code, MAX_CODE_BYTES, "code text")
            }
            Self::Badges { items, .. } => {
                limit(items.len(), MAX_BADGES, "badges")?;
                items
                    .iter()
                    .try_for_each(|badge| label(&badge.label, "badge"))
            }
            Self::Warnings { items, scope, .. } => {
                optional_label(scope, "warnings scope")?;
                limit(items.len(), MAX_WARNINGS, "warnings")?;
                items
                    .iter()
                    .try_for_each(|warning| statement(warning, "warning"))
            }
            Self::Rows {
                title,
                operation,
                columns_hint,
                ..
            } => {
                optional_title(title)?;
                operation.validate()?;
                columns_hint.as_deref().map_or(Ok(()), |columns| {
                    table_columns(columns, MAX_COLUMNS_HINT, "rows columns hint")
                })
            }
            Self::Bytes {
                title,
                hex: sample,
                total,
                segments,
                note,
                ..
            } => {
                optional_title(title)?;
                hex(sample, "bytes sample")?;
                let length = (sample.len() / 2) as u64;
                if let Some(total) = total {
                    exact_integer(*total, "bytes total")?;
                    if *total < length {
                        return Err(DocumentError::new("documentInvalidValue", "bytes total"));
                    }
                }
                byte_segments(segments, length)?;
                optional_label(note, "bytes note")
            }
            Self::Custom {
                kind,
                payload,
                fallback,
                ..
            } => {
                if !valid_custom_kind(kind) {
                    return Err(DocumentError::new(
                        "documentInvalidIdentifier",
                        "custom kind",
                    ));
                }
                if encoded_len(payload) > MAX_CUSTOM_PAYLOAD_BYTES {
                    return Err(DocumentError::new(
                        "documentLimitExceeded",
                        "custom payload",
                    ));
                }
                limit(
                    fallback.len(),
                    MAX_CUSTOM_FALLBACK_BLOCKS,
                    "custom fallback",
                )?;
                fallback.iter().try_for_each(|block| {
                    let tool = match block {
                        Self::KeyValues { tool, .. }
                        | Self::Table { tool, .. }
                        | Self::Tree { tool, .. }
                        | Self::Code { tool, .. }
                        | Self::Bytes { tool, .. }
                        | Self::Badges { tool, .. }
                        | Self::Warnings { tool, .. } => tool,
                        Self::TreeTable { .. } | Self::Rows { .. } | Self::Custom { .. } => {
                            return Err(DocumentError::new(
                                "documentInvalidValue",
                                "custom fallback kind",
                            ));
                        }
                    };
                    if tool.is_some() {
                        return Err(DocumentError::new("documentInvalidTool", "custom fallback"));
                    }
                    block.validate()
                })
            }
        }
    }

    /// Every value this block holds: key-value values, table and tree-table
    /// cells and tree node values.
    fn values(&self) -> Vec<&Value> {
        match self {
            Self::KeyValues { rows, .. } => rows.iter().map(|row| &row.value).collect(),
            Self::Table { rows, .. } => rows.iter().flatten().collect(),
            Self::TreeTable { rows, .. } => rows.iter().flat_map(|row| &row.cells).collect(),
            Self::Tree { root, .. } => {
                let mut values = Vec::new();
                tree_values(root, &mut values);
                values
            }
            // Its fallback's links lead where the page's own must.
            Self::Custom { fallback, .. } => fallback.iter().flat_map(Self::values).collect(),
            _ => Vec::new(),
        }
    }
}

impl Page {
    pub fn validate(&self) -> Checked {
        identifier(&self.id, "page id")?;
        label(&self.title, "page title")?;
        icon(self.icon.as_deref(), "page icon")?;
        optional_label(&self.kind, "page kind")?;
        breadcrumbs(&self.breadcrumbs, "breadcrumbs")?;
        limit(self.tags.len(), MAX_PAGE_TAGS, "page tags")?;
        self.tags
            .iter()
            .try_for_each(|tag| scalar(tag, "page tag"))?;
        limit(self.actions.len(), MAX_PAGE_TAGS, "page actions")?;
        self.actions.iter().try_for_each(|action| match action {
            Value::Link { .. } => action.validate("page action"),
            _ => Err(DocumentError::new("documentInvalidValue", "page action")),
        })?;
        limit(self.blocks.len(), MAX_PAGE_BLOCKS, "page blocks")?;
        if let Some(load) = &self.load {
            load.validate()?;
            // A deferred page is its load alone: no blocks, and no detail
            // read of a page not yet projected.
            if !self.blocks.is_empty() || self.detail.is_some() {
                return Err(DocumentError::new("documentDeferredPage", &self.id));
            }
        }
        if let Some(detail) = &self.detail {
            detail.validate()?;
        }
        self.blocks.iter().try_for_each(Block::validate)?;
        let previews = self
            .blocks
            .iter()
            .filter(|block| {
                matches!(block, Block::Rows { .. }) && block.tool() == BlockTool::Preview
            })
            .count();
        if previews > 1 {
            return Err(DocumentError::new("documentInvalidTool", "preview rows"));
        }
        Ok(())
    }

    /// The listed pages this page's links name, a tree-table row's own
    /// link among them.
    fn linked_pages(&self) -> impl Iterator<Item = &str> {
        let rows = self.blocks.iter().flat_map(|block| match block {
            Block::TreeTable { rows, .. } => rows
                .iter()
                .filter_map(|row| match &row.link {
                    Some(LinkTarget::Page { page_id }) => Some(page_id.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        });
        self.blocks
            .iter()
            .flat_map(Block::values)
            .filter_map(Value::linked_page)
            .chain(rows)
    }
}

/// One outline node and its listed descendants, within the shared node and
/// depth bounds. `pages` holds the document's page ids, or `None` for a
/// lazily listed result, whose nodes may not name a document page.
fn outline(
    node: &OutlineNode,
    depth: usize,
    ids: &mut BTreeSet<String>,
    pages: Option<&BTreeSet<&str>>,
) -> Checked {
    limit(ids.len() + 1, MAX_OUTLINE_NODES, "outline nodes")?;
    limit(depth, MAX_OUTLINE_DEPTH, "outline depth")?;
    identifier(&node.id, "outline id")?;
    label(&node.label, "outline label")?;
    icon(node.icon.as_deref(), "outline icon")?;
    if !ids.insert(node.id.clone()) {
        return Err(DocumentError::new("documentDuplicateOutline", &node.id));
    }
    match (&node.page_id, &node.deferred_page, pages) {
        (Some(_), Some(_), _) => {
            return Err(DocumentError::new("documentOutlineTarget", &node.id));
        }
        (Some(page_id), None, Some(pages)) if !pages.contains(page_id.as_str()) => {
            return Err(DocumentError::new("documentUnknownPage", page_id));
        }
        (Some(_), None, None) => {
            return Err(DocumentError::new("documentOutlineTarget", &node.id));
        }
        (None, Some(descriptor), _) => descriptor.validate()?,
        _ => {}
    }
    if let Some(count) = node.count {
        exact_integer(count, "outline count")?;
    }
    if let Some(more) = &node.more {
        more.validate()?;
    }
    node.children
        .iter()
        .try_for_each(|child| outline(child, depth + 1, ids, pages))
}

impl InspectionDocumentV1 {
    /// A document with the current schema version.
    pub fn new(title: impl Into<String>, outline: Vec<OutlineNode>, pages: Vec<Page>) -> Self {
        Self {
            schema_version: INSPECTION_DOCUMENT_SCHEMA_V1.into(),
            title: title.into(),
            outline,
            pages,
        }
    }

    /// Every bound and reference rule of this module.
    pub fn validate(&self) -> Checked {
        if self.schema_version != INSPECTION_DOCUMENT_SCHEMA_V1 {
            return Err(DocumentError::new(
                "documentSchemaVersion",
                &self.schema_version,
            ));
        }
        label(&self.title, "document title")?;
        if self.pages.is_empty() {
            return Err(DocumentError::new("documentLimitExceeded", "no pages"));
        }
        limit(self.pages.len(), MAX_DOCUMENT_PAGES, "pages")?;
        let mut page_ids = BTreeSet::new();
        for page in &self.pages {
            page.validate()?;
            if !page_ids.insert(page.id.as_str()) {
                return Err(DocumentError::new("documentDuplicatePage", &page.id));
            }
        }
        for page in &self.pages {
            if let Some(unknown) = page.linked_pages().find(|id| !page_ids.contains(id)) {
                return Err(DocumentError::new("documentUnknownPage", unknown));
            }
        }
        let mut outline_ids = BTreeSet::new();
        self.outline
            .iter()
            .try_for_each(|node| outline(node, 1, &mut outline_ids, Some(&page_ids)))
    }

    pub fn page(&self, page_id: &str) -> Option<&Page> {
        self.pages.iter().find(|page| page.id == page_id)
    }
}

impl DocumentOverviewV1 {
    pub fn validate(&self) -> Checked {
        for (value, subject) in [
            (&self.session_id, "session id"),
            (&self.source_name, "source name"),
            (&self.source_path, "source path"),
            (&self.source_revision, "source revision"),
            (&self.modified_at, "modified at"),
        ] {
            if value.is_empty() {
                return Err(DocumentError::new("documentInvalidText", subject));
            }
            text(value, MAX_TEXT_BYTES, subject)?;
        }
        exact_integer(self.file_size, "file size")?;
        limit(self.warnings.len(), MAX_WARNINGS, "overview warnings")?;
        self.warnings
            .iter()
            .try_for_each(|warning| text(warning, MAX_TEXT_BYTES, "overview warning"))?;
        query_column_names(&self.query_columns, "query column")?;
        limit(self.query_tables.len(), MAX_QUERY_TABLES, "query tables")?;
        let mut tables = BTreeSet::new();
        self.query_tables.iter().try_for_each(|table| {
            if !valid_query_table_name(&table.name) || !tables.insert(table.name.as_str()) {
                return Err(DocumentError::new("documentInvalidValue", "query table"));
            }
            query_column_names(&table.columns, "query table column")
        })
    }
}

impl OpenDocumentResultV1 {
    pub fn new(overview: DocumentOverviewV1, document: InspectionDocumentV1) -> Self {
        Self {
            schema_version: OPEN_DOCUMENT_SCHEMA_V1.into(),
            overview,
            document,
        }
    }

    pub fn validate(&self) -> Checked {
        if self.schema_version != OPEN_DOCUMENT_SCHEMA_V1 {
            return Err(DocumentError::new(
                "documentSchemaVersion",
                &self.schema_version,
            ));
        }
        self.overview.validate()?;
        self.document.validate()
    }
}

impl DocumentPageResultV1 {
    pub fn new(page: Page) -> Self {
        Self {
            schema_version: DOCUMENT_PAGE_SCHEMA_V1.into(),
            page,
        }
    }

    /// A projected page is whole: it carries its blocks and defers nothing.
    /// Its links to listed pages are checked against the document by the
    /// Workbench, which alone holds it.
    pub fn validate(&self) -> Checked {
        if self.schema_version != DOCUMENT_PAGE_SCHEMA_V1 {
            return Err(DocumentError::new(
                "documentSchemaVersion",
                &self.schema_version,
            ));
        }
        if self.page.load.is_some() {
            return Err(DocumentError::new("documentDeferredPage", &self.page.id));
        }
        self.page.validate()
    }
}

impl DocumentOutlineResultV1 {
    pub fn new(nodes: Vec<OutlineNode>, more: Option<OperationRef>) -> Self {
        Self {
            schema_version: DOCUMENT_OUTLINE_SCHEMA_V1.into(),
            nodes,
            more,
        }
    }

    /// Within the outline node and depth bounds on its own, with unique ids,
    /// and naming no document page.
    pub fn validate(&self) -> Checked {
        if self.schema_version != DOCUMENT_OUTLINE_SCHEMA_V1 {
            return Err(DocumentError::new(
                "documentSchemaVersion",
                &self.schema_version,
            ));
        }
        let mut ids = BTreeSet::new();
        self.nodes
            .iter()
            .try_for_each(|node| outline(node, 1, &mut ids, None))?;
        self.more.as_ref().map_or(Ok(()), OperationRef::validate)
    }
}

impl DocumentRowsRequestV1 {
    pub fn validate(&self) -> Checked {
        if !self.request.is_object() || encoded_len(&self.request) > MAX_REQUEST_BYTES {
            return Err(DocumentError::new(
                "documentInvalidOperation",
                "rows request",
            ));
        }
        if self.limit == 0 || self.limit > MAX_ROWS_WINDOW {
            return Err(DocumentError::new("documentLimitExceeded", "rows window"));
        }
        exact_integer(self.offset, "rows offset")
    }
}

impl DocumentRowsHeaderV1 {
    pub fn validate(&self) -> Checked {
        if self.schema_version != DOCUMENT_ROWS_SCHEMA_V1 {
            return Err(DocumentError::new(
                "documentSchemaVersion",
                &self.schema_version,
            ));
        }
        limit(self.columns.len(), MAX_ROWS_COLUMNS, "rows columns")?;
        limit(self.warnings.len(), MAX_WARNINGS, "rows warnings")?;
        limit(self.notes.len(), MAX_ROWS_NOTES, "rows notes")?;
        limit(
            self.annotations.len(),
            MAX_ROWS_ANNOTATIONS,
            "rows annotations",
        )?;
        for column in &self.columns {
            label(&column.name, "rows column")?;
        }
        breadcrumbs(&self.scope, "rows scope")?;
        self.notes
            .iter()
            .try_for_each(|note| statement(note, "rows note"))?;
        self.warnings
            .iter()
            .try_for_each(|warning| statement(warning, "rows warning"))?;
        let mut ids = BTreeSet::new();
        for annotation in &self.annotations {
            identifier(&annotation.id, "rows annotation id")?;
            label(&annotation.label, "rows annotation label")?;
            icon(annotation.icon.as_deref(), "rows annotation icon")?;
            if !ids.insert(annotation.id.as_str()) {
                return Err(DocumentError::new(
                    "documentDuplicateColumn",
                    "rows annotations",
                ));
            }
            if annotation.values.len() as u64 != self.retained_rows {
                return Err(DocumentError::new(
                    "documentLimitExceeded",
                    "rows annotation values",
                ));
            }
            annotation
                .values
                .iter()
                .flatten()
                .try_for_each(|value| exact_integer(*value, "rows annotation value"))?;
            limit(
                annotation.targets.len(),
                MAX_ANNOTATION_TARGETS,
                "rows annotation targets",
            )?;
            let mut targeted = BTreeSet::new();
            for target in &annotation.targets {
                exact_integer(target.value, "rows annotation target")?;
                if !targeted.insert(target.value) {
                    return Err(DocumentError::new(
                        "documentDuplicateRow",
                        "rows annotation targets",
                    ));
                }
                target.page.validate()?;
            }
        }
        if let Some(unavailable) = &self.unavailable {
            identifier(&unavailable.code, "rows unavailable code")?;
            statement(&unavailable.message, "rows unavailable message")?;
            if self.retained_rows != 0 {
                return Err(DocumentError::new(
                    "documentLimitExceeded",
                    "rows unavailable window",
                ));
            }
        }
        if self.limit == 0
            || self.limit > MAX_ROWS_WINDOW
            || self.retained_rows > self.limit
            || self.captured_columns != self.columns.len() as u64
            || self.captured_columns > self.total_columns
            || self
                .total
                .is_some_and(|total| self.offset.saturating_add(self.retained_rows) > total)
        {
            return Err(DocumentError::new("documentLimitExceeded", "rows window"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DataTypeFamily;

    fn facts(title: &str, rows: Vec<KeyValueRow>) -> Block {
        Block::KeyValues {
            title: Some(title.into()),
            rows,
            tool: None,
            layout: None,
            icon: None,
            tone: None,
            provenance: None,
        }
    }

    fn overview_page() -> Page {
        Page {
            id: "overview".into(),
            title: "Overview".into(),
            icon: None,
            breadcrumbs: Vec::new(),
            tags: Vec::new(),
            blocks: vec![
                facts(
                    "Source",
                    vec![
                        KeyValueRow::new("Path", Value::path("/tmp/a.csv")),
                        KeyValueRow::new("Size", Value::bytes(47)),
                    ],
                ),
                Block::Badges {
                    items: vec![Badge {
                        label: "csv-standard-v1".into(),
                        tone: BadgeTone::Info,
                    }],
                    tool: None,
                    icon: None,
                    tone: None,
                    provenance: None,
                },
            ],
            load: None,
            detail: None,
            kind: None,
            actions: Vec::new(),
        }
    }

    fn deferred_page() -> Page {
        Page {
            id: "schema".into(),
            title: "Schema".into(),
            icon: None,
            breadcrumbs: vec!["Schema".into()],
            tags: Vec::new(),
            blocks: Vec::new(),
            load: Some(OperationRef::new("csv.schema")),
            detail: None,
            kind: None,
            actions: Vec::new(),
        }
    }

    fn node(id: &str, page_id: Option<&str>) -> OutlineNode {
        OutlineNode {
            id: id.into(),
            label: id.into(),
            page_id: page_id.map(Into::into),
            ..OutlineNode::default()
        }
    }

    fn document() -> InspectionDocumentV1 {
        InspectionDocumentV1::new(
            "a.csv",
            vec![
                OutlineNode {
                    label: "Overview".into(),
                    ..node("overview", Some("overview"))
                },
                OutlineNode {
                    label: "Schema".into(),
                    count: Some(3),
                    ..node("schema", Some("schema"))
                },
            ],
            vec![overview_page(), deferred_page()],
        )
    }

    fn descriptor(id: &str) -> PageDescriptor {
        PageDescriptor {
            id: id.into(),
            title: "Row Group 3".into(),
            icon: None,
            breadcrumbs: vec!["Row Groups".into(), "Row Group 3".into()],
            load: OperationRef::with_request(
                "parquet.column-chunks",
                serde_json::json!({ "rowGroup": 3 }),
            ),
            kind: None,
        }
    }

    fn table(rows: usize) -> Block {
        table_with(rows, None, None, None)
    }

    fn table_with(
        rows: usize,
        offset: Option<u64>,
        total: Option<u64>,
        tool: Option<BlockTool>,
    ) -> Block {
        let paging = |offset: u64| {
            Some(OperationRef::with_request(
                "parquet.row-groups",
                serde_json::json!({ "offset": offset, "limit": 100 }),
            ))
        };
        Block::Table {
            groups: None,
            title: None,
            columns: vec![TableColumn {
                id: "n".into(),
                label: "n".into(),
                kind: ValueKind::Number,
                tone: None,
                level: None,
            }],
            rows: vec![vec![Value::count(1)]; rows],
            offset,
            total,
            more: offset.and_then(|offset| paging(offset + rows as u64)),
            previous: offset.and_then(|offset| paging(offset.saturating_sub(100))),
            tool,
            icon: None,
            tone: None,
            provenance: None,
        }
    }

    #[test]
    fn a_valid_document_round_trips_in_camel_case_with_tagged_blocks() {
        let document = document();
        document.validate().unwrap();
        let wire = serde_json::to_value(&document).unwrap();
        assert_eq!(wire["schemaVersion"], INSPECTION_DOCUMENT_SCHEMA_V1);
        assert_eq!(wire["outline"][1]["pageId"], "schema");
        assert_eq!(wire["pages"][0]["blocks"][0]["type"], "keyValues");
        assert_eq!(
            wire["pages"][0]["blocks"][0]["rows"][1]["value"],
            serde_json::json!({ "kind": "bytes", "value": 47 })
        );
        assert_eq!(wire["pages"][1]["load"]["functionId"], "csv.schema");
        assert!(wire["pages"][0].get("load").is_none());
        assert!(wire["pages"][0]["blocks"][0].get("tool").is_none());
        assert!(wire["outline"][0].get("more").is_none());
        let decoded: InspectionDocumentV1 = serde_json::from_value(wire).unwrap();
        assert_eq!(decoded, document);
    }

    #[test]
    fn unknown_fields_and_block_kinds_are_refused_on_decode() {
        let mut wire = serde_json::to_value(document()).unwrap();
        wire["pages"][0]["blocks"][0]["extra"] = serde_json::json!(true);
        assert!(serde_json::from_value::<InspectionDocumentV1>(wire).is_err());
        let mut wire = serde_json::to_value(document()).unwrap();
        wire["pages"][0]["blocks"][1] = serde_json::json!({ "type": "matrix", "items": [] });
        assert!(serde_json::from_value::<InspectionDocumentV1>(wire).is_err());
        let mut wire = serde_json::to_value(document()).unwrap();
        wire["unexpected"] = serde_json::json!(1);
        assert!(serde_json::from_value::<InspectionDocumentV1>(wire).is_err());
        let mut wire = serde_json::to_value(document()).unwrap();
        wire["pages"][0]["blocks"][0]["tool"] = serde_json::json!("sidebar");
        assert!(serde_json::from_value::<InspectionDocumentV1>(wire).is_err());
    }

    #[test]
    fn every_collection_bound_is_enforced() {
        let mut pages = document();
        pages.pages = (0..=MAX_DOCUMENT_PAGES)
            .map(|index| Page {
                id: format!("p{index}"),
                ..overview_page()
            })
            .collect();
        pages.outline.clear();
        assert_eq!(pages.validate().unwrap_err().code, "documentLimitExceeded");

        let mut blocks = document();
        blocks.pages[0].blocks = vec![
            Block::Warnings {
                items: vec!["w".into()],
                tool: None,
                icon: None,
                scope: None,
                tone: None,
                provenance: None,
            };
            MAX_PAGE_BLOCKS + 1
        ];
        assert_eq!(blocks.validate().unwrap_err().code, "documentLimitExceeded");

        table(MAX_TABLE_ROWS).validate().unwrap();
        assert_eq!(
            table(MAX_TABLE_ROWS + 1).validate().unwrap_err().code,
            "documentLimitExceeded"
        );

        let mut outline = document();
        outline.outline = (0..=MAX_OUTLINE_NODES)
            .map(|index| node(&format!("n{index}"), None))
            .collect();
        assert_eq!(
            outline.validate().unwrap_err().code,
            "documentLimitExceeded"
        );

        let code = |bytes: usize| Block::Code {
            title: None,
            language: "json".into(),
            text: "x".repeat(bytes),
            tool: None,
            icon: None,
            tone: None,
            provenance: None,
        };
        code(MAX_CODE_BYTES).validate().unwrap();
        assert_eq!(
            code(MAX_CODE_BYTES + 1).validate().unwrap_err().code,
            "documentInvalidText"
        );
        let long = Value::text("x".repeat(MAX_TEXT_BYTES + 1));
        assert_eq!(
            long.validate("value").unwrap_err().code,
            "documentInvalidText"
        );
        let deep = (0..MAX_TREE_DEPTH).fold(
            TreeNode {
                label: "leaf".into(),
                icon: None,
                value: None,
                children: Vec::new(),
            },
            |child, _| TreeNode {
                label: "node".into(),
                icon: None,
                value: None,
                children: vec![child],
            },
        );
        assert_eq!(
            Block::Tree {
                title: None,
                root: deep,
                tool: None,
                icon: None,
                tone: None,
                provenance: None,
            }
            .validate()
            .unwrap_err()
            .code,
            "documentLimitExceeded"
        );
    }

    #[test]
    fn references_identifiers_and_values_are_checked() {
        let mut unknown = document();
        unknown.outline[1].page_id = Some("missing".into());
        assert_eq!(unknown.validate().unwrap_err().code, "documentUnknownPage");

        let mut duplicate = document();
        duplicate.pages[1].id = "overview".into();
        duplicate.outline.truncate(1);
        assert_eq!(
            duplicate.validate().unwrap_err().code,
            "documentDuplicatePage"
        );

        let mut id = document();
        id.pages[0].id = "has space".into();
        assert_eq!(id.validate().unwrap_err().code, "documentInvalidIdentifier");

        let mut deferred = document();
        deferred.pages[1].blocks = vec![Block::Warnings {
            items: vec!["w".into()],
            tool: None,
            icon: None,
            scope: None,
            tone: None,
            provenance: None,
        }];
        assert_eq!(
            deferred.validate().unwrap_err().code,
            "documentDeferredPage"
        );

        // A page not yet projected has no detail to read.
        let mut deferred = document();
        deferred.pages[1].detail = Some(OperationRef::new("csv.detail"));
        assert_eq!(
            deferred.validate().unwrap_err().code,
            "documentDeferredPage"
        );

        let mut version = document();
        version.schema_version = "prisena-inspection-document-v2".into();
        assert_eq!(
            version.validate().unwrap_err().code,
            "documentSchemaVersion"
        );

        assert!(Value::number(f64::NAN).validate("n").is_err());
        assert!(Value::bytes(MAX_EXACT_INTEGER + 1).validate("b").is_err());
        assert_eq!(Value::count(u64::MAX), Value::text(u64::MAX.to_string()));
        assert!(Value::text("two\nlines").validate("t").is_ok());
        assert!(Value::text("bell\u{7}").validate("t").is_err());

        let mismatched = Block::Table {
            groups: None,
            title: None,
            columns: vec![TableColumn {
                id: "n".into(),
                label: "n".into(),
                kind: ValueKind::Number,
                tone: None,
                level: None,
            }],
            rows: vec![vec![Value::text("one")], vec![Value::absent("empty")]],
            offset: None,
            total: Some(2),
            more: None,
            previous: None,
            tool: None,
            icon: None,
            tone: None,
            provenance: None,
        };
        assert_eq!(
            mismatched.validate().unwrap_err().code,
            "documentTableShape"
        );

        for function in ["csv.preview", "parquet.row-groups", "a1.b2-c3"] {
            assert!(valid_function_id(function), "{function}");
        }
        for function in [
            "CSV.preview",
            "csv",
            "csv.Preview",
            "csv.a--b",
            "csv.a-",
            ".x",
        ] {
            assert!(!valid_function_id(function), "{function}");
        }
        let mut request = OperationRef::new("csv.preview");
        request.request = serde_json::json!([1]);
        assert!(request.validate().is_err());
        request.request = serde_json::json!({ "pad": "x".repeat(MAX_REQUEST_BYTES) });
        assert!(request.validate().is_err());
    }

    #[test]
    fn links_lead_to_listed_pages_deferred_pages_or_rows() {
        let link = Value::link(
            "Row Group 3",
            LinkTarget::deferred(descriptor("row-group:3")),
        );
        link.validate("cell").unwrap();
        let wire = serde_json::to_value(&link).unwrap();
        assert_eq!(wire["kind"], "link");
        assert_eq!(wire["target"]["kind"], "deferredPage");
        assert_eq!(wire["target"]["page"]["id"], "row-group:3");
        assert_eq!(wire["target"]["page"]["load"]["request"]["rowGroup"], 3);
        assert_eq!(serde_json::from_value::<Value>(wire).unwrap(), link);
        assert_eq!(link.kind(), Some(ValueKind::Link));

        let rows = Value::link(
            "Preview rows",
            LinkTarget::rows(OperationRef::with_request(
                "parquet.preview",
                serde_json::json!({ "scope": { "kind": "file" } }),
            )),
        );
        rows.validate("cell").unwrap();
        assert_eq!(
            serde_json::to_value(&rows).unwrap()["target"]["kind"],
            "rows"
        );

        // A descriptor is bounded like a page, and names a valid load.
        let mut long = descriptor("row-group:3");
        long.breadcrumbs = vec!["crumb".into(); MAX_BREADCRUMBS + 1];
        assert_eq!(
            LinkTarget::deferred(long).validate().unwrap_err().code,
            "documentLimitExceeded"
        );
        let mut bad_id = descriptor("row group");
        bad_id.id = "row group".into();
        assert_eq!(
            LinkTarget::deferred(bad_id).validate().unwrap_err().code,
            "documentInvalidIdentifier"
        );
        let mut bad_load = descriptor("row-group:3");
        bad_load.load.function_id = "Parquet.x".into();
        assert!(LinkTarget::deferred(bad_load).validate().is_err());
        assert!(
            Value::link("", LinkTarget::page("overview"))
                .validate("cell")
                .is_err()
        );

        // A document's links to listed pages name pages it lists.
        let mut document = document();
        document.pages[0].blocks.push(facts(
            "Next",
            vec![KeyValueRow::new(
                "Schema",
                Value::link("Open", LinkTarget::page("schema")),
            )],
        ));
        document.validate().unwrap();
        document.pages[0].blocks.push(facts(
            "Broken",
            vec![KeyValueRow::new(
                "Nowhere",
                Value::link("Open", LinkTarget::page("missing")),
            )],
        ));
        assert_eq!(document.validate().unwrap_err().code, "documentUnknownPage");
    }

    #[test]
    fn outline_nodes_open_one_target_and_list_children_lazily() {
        let mut document = document();
        document.outline.push(OutlineNode {
            id: "row-groups".into(),
            label: "Row Groups".into(),
            count: Some(320),
            more: Some(OperationRef::with_request(
                "parquet.row-groups",
                serde_json::json!({ "offset": 0, "limit": 100, "outline": true }),
            )),
            ..OutlineNode::default()
        });
        document.outline.push(OutlineNode {
            deferred_page: Some(descriptor("row-group:0")),
            ..node("row-group-0", None)
        });
        document.validate().unwrap();
        let wire = serde_json::to_value(&document).unwrap();
        assert_eq!(
            wire["outline"][2]["more"]["functionId"],
            "parquet.row-groups"
        );
        assert_eq!(wire["outline"][3]["deferredPage"]["id"], "row-group:0");

        let mut both = document.clone();
        both.outline[3].page_id = Some("schema".into());
        assert_eq!(both.validate().unwrap_err().code, "documentOutlineTarget");

        let result = DocumentOutlineResultV1::new(
            (0..100)
                .map(|index| OutlineNode {
                    deferred_page: Some(descriptor(&format!("row-group:{index}"))),
                    count: Some(12),
                    more: Some(OperationRef::with_request(
                        "parquet.column-chunks",
                        serde_json::json!({ "rowGroup": index, "outline": true }),
                    )),
                    ..node(&format!("row-group-{index}"), None)
                })
                .collect(),
            Some(OperationRef::with_request(
                "parquet.row-groups",
                serde_json::json!({ "offset": 100, "limit": 100, "outline": true }),
            )),
        );
        result.validate().unwrap();
        assert_eq!(
            serde_json::to_value(&result).unwrap()["schemaVersion"],
            DOCUMENT_OUTLINE_SCHEMA_V1
        );

        // A listed result names no document page, repeats no id and keeps
        // within the node bound on its own.
        let mut named = result.clone();
        named.nodes[0].deferred_page = None;
        named.nodes[0].page_id = Some("overview".into());
        assert_eq!(named.validate().unwrap_err().code, "documentOutlineTarget");
        let mut repeated = result.clone();
        repeated.nodes[1].id = repeated.nodes[0].id.clone();
        assert_eq!(
            repeated.validate().unwrap_err().code,
            "documentDuplicateOutline"
        );
        let many = DocumentOutlineResultV1::new(
            (0..=MAX_OUTLINE_NODES)
                .map(|index| node(&format!("n{index}"), None))
                .collect(),
            None,
        );
        assert_eq!(many.validate().unwrap_err().code, "documentLimitExceeded");
        let mut version = result;
        version.schema_version = "prisena-document-outline-v0".into();
        assert_eq!(
            version.validate().unwrap_err().code,
            "documentSchemaVersion"
        );
    }

    #[test]
    fn block_tools_default_by_kind_and_admit_only_their_blocks() {
        let rows = |tool| Block::Rows {
            title: None,
            operation: OperationRef::new("csv.preview"),
            columns_hint: None,
            tool,
            icon: None,
            tone: None,
            provenance: None,
        };
        assert_eq!(facts("f", Vec::new()).tool(), BlockTool::None);
        assert_eq!(rows(None).tool(), BlockTool::Preview);
        assert_eq!(table(1).tool(), BlockTool::None);
        rows(Some(BlockTool::None)).validate().unwrap();
        for tool in [BlockTool::Properties, BlockTool::Physical] {
            assert_eq!(
                rows(Some(tool)).validate().unwrap_err().code,
                "documentInvalidTool"
            );
        }
        let physical = table_with(2, None, None, Some(BlockTool::Physical));
        physical.validate().unwrap();
        assert_eq!(serde_json::to_value(&physical).unwrap()["tool"], "physical");
        let preview_table = table_with(1, None, None, Some(BlockTool::Preview));
        assert_eq!(
            preview_table.validate().unwrap_err().code,
            "documentInvalidTool"
        );

        // One page presents at most one rows block in the Preview Tool.
        let mut page = overview_page();
        page.blocks.push(rows(None));
        page.validate().unwrap();
        page.blocks.push(rows(Some(BlockTool::None)));
        page.validate().unwrap();
        page.blocks.push(rows(None));
        assert_eq!(page.validate().unwrap_err().code, "documentInvalidTool");
    }

    #[test]
    fn any_page_states_its_properties_but_only_as_facts_badges_and_caveats() {
        let properties = || {
            facts("Source", vec![KeyValueRow::new("Size", Value::bytes(47))])
                .with_tool(BlockTool::Properties)
        };
        properties().validate().unwrap();
        assert_eq!(
            serde_json::to_value(properties()).unwrap()["tool"],
            "properties"
        );
        // A listing or a picture is the page's, not the Properties Tool's.
        assert_eq!(
            table_with(1, None, None, Some(BlockTool::Properties))
                .validate()
                .unwrap_err()
                .code,
            "documentInvalidTool"
        );

        // The landing page states the target's properties, and a listed page
        // after it its own subject's (ADR-0158).
        let mut document = document();
        document.pages[0].blocks.push(properties());
        document.validate().unwrap();
        let mut listed = deferred_page();
        listed.load = None;
        listed.blocks = vec![properties()];
        document.pages[1] = listed;
        document.validate().unwrap();

        // So does a projected page.
        let mut page = deferred_page();
        page.load = None;
        page.blocks = vec![properties()];
        DocumentPageResultV1::new(page).validate().unwrap();

        // The retired name is refused rather than read as a page's own block.
        let wire = serde_json::json!({ "type": "keyValues", "rows": [], "tool": "file" });
        assert!(serde_json::from_value::<Block>(wire).is_err());
    }

    #[test]
    fn a_tables_compound_cells_name_each_of_its_columns_once() {
        let grouped = |groups: Vec<TableColumnGroup>| match table(1) {
            Block::Table {
                title,
                columns,
                rows,
                offset,
                total,
                more,
                previous,
                tool,
                icon,
                tone,
                provenance,
                ..
            } => {
                let mut columns = columns;
                columns.push(TableColumn {
                    id: "rows".into(),
                    label: "Rows".into(),
                    kind: ValueKind::Number,
                    tone: None,
                    level: None,
                });
                let rows = rows
                    .into_iter()
                    .map(|mut row| {
                        row.push(Value::count(7));
                        row
                    })
                    .collect();
                Block::Table {
                    title,
                    columns,
                    groups: Some(groups),
                    rows,
                    offset,
                    total,
                    more,
                    previous,
                    tool,
                    icon,
                    tone,
                    provenance,
                }
            }
            _ => unreachable!(),
        };
        let Block::Table { columns, .. } = table(1) else {
            unreachable!()
        };
        let first = columns[0].id.clone();
        let whole = TableColumnGroup::new(
            "Name",
            [
                TableGroupPart::of(&first),
                TableGroupPart::of("rows").after("rows"),
            ],
        );
        grouped(vec![whole.clone()]).validate().unwrap();
        let wire = serde_json::to_value(grouped(vec![whole])).unwrap();
        assert_eq!(
            wire["groups"][0]["parts"][1],
            serde_json::json!({ "column": "rows", "after": "rows" })
        );

        let shape = |groups| grouped(groups).validate().unwrap_err().code;
        // A column left out, named twice, or not the table's is refused.
        assert_eq!(
            shape(vec![TableColumnGroup::new(
                "Name",
                [TableGroupPart::of(&first)]
            )]),
            "documentTableShape"
        );
        assert_eq!(
            shape(vec![
                TableColumnGroup::new(
                    "Name",
                    [TableGroupPart::of(&first), TableGroupPart::of("rows")]
                ),
                TableColumnGroup::new("Again", [TableGroupPart::of("rows")]),
            ]),
            "documentTableShape"
        );
        assert_eq!(
            shape(vec![TableColumnGroup::new(
                "Name",
                [
                    TableGroupPart::of(&first),
                    TableGroupPart::of("rows"),
                    TableGroupPart::of("elsewhere")
                ]
            )]),
            "documentTableShape"
        );
        // A group draws at least one column and at most a few; its words are short labels.
        assert_eq!(
            shape(vec![TableColumnGroup::new("Empty", [])]),
            "documentTableShape"
        );
        assert_eq!(shape(Vec::new()), "documentTableShape");
        assert_eq!(
            shape(vec![TableColumnGroup::new(
                "Name",
                [
                    TableGroupPart::of(&first),
                    TableGroupPart::of("rows").before("x".repeat(MAX_GROUP_WORD_BYTES + 1))
                ]
            )]),
            "documentLimitExceeded"
        );
        assert_eq!(
            shape(vec![TableColumnGroup::new(
                "Name",
                [
                    TableGroupPart::of(&first),
                    TableGroupPart::of("rows").after("")
                ]
            )]),
            "documentInvalidText"
        );
    }

    #[test]
    fn a_table_window_places_its_rows_in_the_population() {
        let window = |offset, total| table_with(100, offset, total, None);
        window(Some(100), Some(320)).validate().unwrap();
        window(Some(220), Some(320)).validate().unwrap();
        assert_eq!(
            window(Some(221), Some(320)).validate().unwrap_err().code,
            "documentTableShape"
        );
        assert_eq!(
            window(Some(MAX_EXACT_INTEGER + 1), None)
                .validate()
                .unwrap_err()
                .code,
            "documentInvalidValue"
        );
        let wire = serde_json::to_value(window(Some(100), Some(320))).unwrap();
        assert_eq!(wire["offset"], 100);
        assert_eq!(wire["previous"]["request"]["offset"], 0);
    }

    #[test]
    fn a_custom_blocks_fallback_holds_static_blocks_that_name_no_tool() {
        let custom = |fallback: Vec<Block>| Block::Custom {
            kind: "parquet.quick-look".into(),
            payload: serde_json::json!({ "subject": { "kind": "target" } }),
            fallback,
            tool: None,
            icon: None,
            tone: None,
            provenance: None,
        };
        let summary = facts(
            "Structure",
            vec![KeyValueRow::new("Row Groups", Value::count(12))],
        );
        custom(vec![summary.clone(), table(2)]).validate().unwrap();
        let wire = serde_json::to_value(custom(vec![summary.clone()])).unwrap();
        assert_eq!(wire["fallback"][0]["type"], "keyValues");
        assert!(
            serde_json::to_value(custom(Vec::new()))
                .unwrap()
                .get("fallback")
                .is_none()
        );

        // No nested picture or live read, no Tool of its own, and bounded.
        let refusals = [
            (custom(vec![custom(Vec::new())]), "documentInvalidValue"),
            (
                custom(vec![summary.clone().with_tool(BlockTool::Properties)]),
                "documentInvalidTool",
            ),
            (
                custom(vec![summary.clone(); MAX_CUSTOM_FALLBACK_BLOCKS + 1]),
                "documentLimitExceeded",
            ),
        ];
        for (block, code) in refusals {
            assert_eq!(block.validate().unwrap_err().code, code);
        }

        // Its links lead where the page's own must: to a listed page.
        let mut page = overview_page();
        page.blocks.push(custom(vec![facts(
            "Structure",
            vec![KeyValueRow::new(
                "Schema",
                Value::link("Schema", LinkTarget::page("missing")),
            )],
        )]));
        let document = InspectionDocumentV1::new(
            "a.csv",
            vec![node("overview", Some("overview"))],
            vec![page],
        );
        assert!(document.validate().is_err());
    }

    #[test]
    fn envelopes_check_their_versions_and_deferred_pages() {
        let overview = DocumentOverviewV1 {
            session_id: "session-1".into(),
            source_name: "a.csv".into(),
            source_path: "/tmp/a.csv".into(),
            source_revision: "rev·1".into(),
            file_size: 47,
            modified_at: "2026-09-27T00:00:00.000Z".into(),
            warnings: Vec::new(),
            query_columns: vec!["id".into(), "address".into(), "address.city".into()],
            query_tables: vec![DocumentQueryTableV1 {
                name: "row_groups".into(),
                columns: vec!["row_group".into(), "num_rows".into()],
            }],
        };
        let open = OpenDocumentResultV1::new(overview.clone(), document());
        open.validate().unwrap();
        let wire = serde_json::to_value(&open).unwrap();
        assert_eq!(wire["schemaVersion"], OPEN_DOCUMENT_SCHEMA_V1);
        assert_eq!(wire["overview"]["sourceRevision"], "rev·1");
        assert_eq!(wire["overview"]["queryColumns"][2], "address.city");
        assert_eq!(wire["overview"]["queryTables"][0]["name"], "row_groups");
        assert_eq!(wire["overview"]["queryTables"][0]["columns"][1], "num_rows");

        // A table beside `data` has a lowercase SQL name of its own, listed
        // once, and its columns are named as `data`'s are.
        for (name, columns, code) in [
            ("data", vec!["id"], "documentInvalidValue"),
            ("Row_Groups", vec!["id"], "documentInvalidValue"),
            ("row groups", vec!["id"], "documentInvalidValue"),
            ("_hidden", vec!["id"], "documentInvalidValue"),
            ("pages", vec!["page", "page"], "documentDuplicateColumn"),
            ("pages", vec![""], "documentInvalidText"),
        ] {
            let mut invalid = overview.clone();
            invalid.query_tables = vec![DocumentQueryTableV1 {
                name: name.into(),
                columns: columns.into_iter().map(String::from).collect(),
            }];
            assert_eq!(invalid.validate().unwrap_err().code, code, "{name}");
        }
        let mut repeated = overview.clone();
        repeated.query_tables.push(repeated.query_tables[0].clone());
        assert_eq!(
            repeated.validate().unwrap_err().code,
            "documentInvalidValue"
        );
        assert!(valid_query_table_name("column_chunks2"));
        assert!(!valid_query_table_name(&"t".repeat(65)));

        // Query column names are labels, listed once, and omitted when none.
        for (columns, code) in [
            (
                vec!["id".to_owned(), "id".to_owned()],
                "documentDuplicateColumn",
            ),
            (vec!["line\nbreak".to_owned()], "documentInvalidText"),
            (vec![String::new()], "documentInvalidText"),
        ] {
            let mut invalid = overview.clone();
            invalid.query_columns = columns;
            assert_eq!(invalid.validate().unwrap_err().code, code);
        }
        let mut none = overview.clone();
        none.query_columns.clear();
        none.query_tables.clear();
        let wire = serde_json::to_value(&none).unwrap();
        assert!(wire.get("queryColumns").is_none());
        assert!(wire.get("queryTables").is_none());

        let mut empty = overview;
        empty.source_path.clear();
        assert!(
            OpenDocumentResultV1::new(empty, document())
                .validate()
                .is_err()
        );

        DocumentPageResultV1::new(overview_page())
            .validate()
            .unwrap();
        assert_eq!(
            DocumentPageResultV1::new(deferred_page())
                .validate()
                .unwrap_err()
                .code,
            "documentDeferredPage"
        );

        let rows = DocumentRowsRequestV1 {
            request: serde_json::json!({}),
            offset: 0,
            limit: MAX_ROWS_WINDOW,
        };
        rows.validate().unwrap();
        assert!(
            DocumentRowsRequestV1 {
                limit: MAX_ROWS_WINDOW + 1,
                ..rows.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            DocumentRowsRequestV1 { limit: 0, ..rows }
                .validate()
                .is_err()
        );
    }

    fn rows_header() -> DocumentRowsHeaderV1 {
        DocumentRowsHeaderV1 {
            schema_version: DOCUMENT_ROWS_SCHEMA_V1.into(),
            offset: 0,
            limit: 50,
            total: Some(2),
            unavailable: None,
            scope: vec![Breadcrumb::with_icon("Row Group #0", "rowGroup")],
            columns: vec![DocumentRowsColumn {
                name: "id".into(),
                data_type: "Int64".into(),
                type_family: DataTypeFamily::Number,
            }],
            captured_columns: 1,
            total_columns: 3,
            retained_rows: 2,
            byte_limited: false,
            cell_character_limit: 4_096,
            truncated_cells: 0,
            annotations: vec![DocumentRowsAnnotation {
                id: "rowGroup".into(),
                label: "Row Group".into(),
                icon: Some("rowGroup".into()),
                values: vec![Some(0), None],
                targets: Vec::new(),
            }],
            notes: vec!["Logical rows of the file.".into()],
            warnings: Vec::new(),
        }
    }

    #[test]
    fn a_rows_header_agrees_with_its_window() {
        let header = rows_header();
        header.validate().unwrap();
        let wire = serde_json::to_value(&header).unwrap();
        assert_eq!(wire["columns"][0]["type"], "Int64");
        assert_eq!(wire["columns"][0]["typeFamily"], "number");
        assert_eq!(
            wire["annotations"][0]["values"],
            serde_json::json!([0, null])
        );
        assert_eq!(wire["notes"][0], "Logical rows of the file.");
        assert!(
            DocumentRowsHeaderV1 {
                retained_rows: 3,
                ..header.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            DocumentRowsHeaderV1 {
                captured_columns: 2,
                ..header
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn row_annotations_and_notes_are_bounded_and_one_value_per_row() {
        let mut short = rows_header();
        short.annotations[0].values.pop();
        assert_eq!(short.validate().unwrap_err().code, "documentLimitExceeded");
        let mut many = rows_header();
        many.annotations = (0..=MAX_ROWS_ANNOTATIONS)
            .map(|index| DocumentRowsAnnotation {
                id: format!("a{index}"),
                label: "a".into(),
                icon: None,
                values: vec![None, None],
                targets: Vec::new(),
            })
            .collect();
        assert_eq!(many.validate().unwrap_err().code, "documentLimitExceeded");
        let mut repeated = rows_header();
        repeated.annotations.push(repeated.annotations[0].clone());
        assert_eq!(
            repeated.validate().unwrap_err().code,
            "documentDuplicateColumn"
        );
        let mut inexact = rows_header();
        inexact.annotations[0].values[0] = Some(MAX_EXACT_INTEGER + 1);
        assert_eq!(inexact.validate().unwrap_err().code, "documentInvalidValue");
        let mut notes = rows_header();
        notes.notes = vec!["n".into(); MAX_ROWS_NOTES + 1];
        assert_eq!(notes.validate().unwrap_err().code, "documentLimitExceeded");
        let mut blank = rows_header();
        blank.notes = vec![String::new()];
        assert_eq!(blank.validate().unwrap_err().code, "documentInvalidText");
    }

    /// A page that names every icon and mark slot the model has.
    fn drawn_page() -> Page {
        let field = PageDescriptor {
            icon: Some("schema".into()),
            ..descriptor("schema-field:1")
        };
        Page {
            id: "overview".into(),
            title: "Overview".into(),
            icon: Some("parquet".into()),
            breadcrumbs: Vec::new(),
            tags: Vec::new(),
            blocks: vec![
                Block::KeyValues {
                    title: Some("File".into()),
                    rows: vec![
                        KeyValueRow::new("Rows", Value::count(6_000))
                            .with_icon("results")
                            .with_detail("declared logical rows"),
                        KeyValueRow::new(
                            "Row Groups",
                            Value::icon_link("12", LinkTarget::page("schema"), "rowGroup"),
                        )
                        .with_icon("rowGroup"),
                    ],
                    layout: Some(KeyValuesLayout::Metrics),
                    tool: None,
                    icon: Some("parquet".into()),
                    tone: None,
                    provenance: None,
                },
                Block::Tree {
                    title: None,
                    root: TreeNode {
                        label: "message".into(),
                        icon: Some("schema".into()),
                        value: None,
                        children: vec![TreeNode {
                            label: "trip_id".into(),
                            icon: Some("fieldRequired".into()),
                            value: Some(Value::marked_link(
                                "Int64 · INT64 · REQUIRED",
                                LinkTarget::deferred(field),
                                "storage.data-type.number",
                            )),
                            children: Vec::new(),
                        }],
                    },
                    tool: None,
                    icon: Some("schema".into()),
                    tone: None,
                    provenance: None,
                },
                Block::Table {
                    groups: None,
                    title: None,
                    columns: vec![TableColumn {
                        id: "kind".into(),
                        label: "Page kind".into(),
                        kind: ValueKind::Text,
                        tone: None,
                        level: None,
                    }],
                    rows: vec![vec![Value::marked(
                        "Data Page V1",
                        "structure.data-page-v1",
                    )]],
                    offset: None,
                    total: None,
                    more: None,
                    previous: None,
                    tool: None,
                    icon: Some("page".into()),
                    tone: None,
                    provenance: None,
                },
            ],
            load: None,
            detail: None,
            kind: None,
            actions: Vec::new(),
        }
    }

    #[test]
    fn icons_and_marks_are_optional_drawn_slots_on_the_wire() {
        let mut document = document();
        document.pages[0] = drawn_page();
        document.outline[0].icon = Some("parquet".into());
        document.validate().unwrap();
        let wire = serde_json::to_value(&document).unwrap();
        let page = &wire["pages"][0];
        assert_eq!(page["icon"], "parquet");
        assert_eq!(wire["outline"][0]["icon"], "parquet");
        assert!(wire["outline"][1].get("icon").is_none());
        let metrics = &page["blocks"][0];
        assert_eq!(metrics["layout"], "metrics");
        assert_eq!(metrics["icon"], "parquet");
        assert_eq!(metrics["rows"][0]["icon"], "results");
        assert_eq!(metrics["rows"][0]["detail"], "declared logical rows");
        assert_eq!(metrics["rows"][1]["value"]["icon"], "rowGroup");
        let field = &page["blocks"][1]["root"]["children"][0];
        assert_eq!(field["icon"], "fieldRequired");
        assert_eq!(field["value"]["mark"], "storage.data-type.number");
        assert_eq!(field["value"]["target"]["page"]["icon"], "schema");
        assert_eq!(
            page["blocks"][2]["rows"][0][0],
            serde_json::json!({ "kind": "text", "value": "Data Page V1", "mark": "structure.data-page-v1" })
        );
        // Absent slots stay off the wire, so an undrawn document is unchanged.
        assert!(wire["pages"][1].get("icon").is_none());
        assert_eq!(
            serde_json::to_value(Value::text("plain")).unwrap(),
            serde_json::json!({ "kind": "text", "value": "plain" })
        );
        let decoded: InspectionDocumentV1 = serde_json::from_value(wire).unwrap();
        assert_eq!(decoded, document);

        let mut layout = serde_json::to_value(drawn_page()).unwrap();
        layout["blocks"][0]["layout"] = serde_json::json!("grid");
        assert!(serde_json::from_value::<Page>(layout).is_err());
    }

    #[test]
    fn a_composed_detail_carries_words_and_typed_readings() {
        let compressed = || {
            KeyValueRow::new("Compressed", Value::bytes(1_000))
                .with_icon("parquet")
                .with_detail_parts(vec![
                    DetailPart::text("of "),
                    DetailPart::bytes(3_210),
                    DetailPart::text(" uncompressed · "),
                    DetailPart::number(3.21),
                    DetailPart::text("×"),
                ])
        };
        let page = |row: KeyValueRow| {
            let mut page = drawn_page();
            if let Block::KeyValues { rows, .. } = &mut page.blocks[0] {
                rows.push(row);
            }
            page
        };
        let drawn = page(compressed());
        drawn.validate().unwrap();
        let wire = serde_json::to_value(&drawn).unwrap();
        assert_eq!(
            wire["blocks"][0]["rows"][2]["detailParts"],
            serde_json::json!([
                { "kind": "text", "value": "of " },
                { "kind": "bytes", "value": 3_210 },
                { "kind": "text", "value": " uncompressed · " },
                { "kind": "number", "value": 3.21 },
                { "kind": "text", "value": "×" },
            ])
        );
        // A row without parts keeps them off the wire.
        assert!(wire["blocks"][0]["rows"][0].get("detailParts").is_none());
        assert_eq!(serde_json::from_value::<Page>(wire).unwrap(), drawn);

        let code = |row: KeyValueRow| page(row).validate().unwrap_err().code;
        assert_eq!(
            code(compressed().with_detail("stored column data")),
            "documentInvalidValue"
        );
        assert_eq!(
            code(compressed().with_detail_parts(vec![DetailPart::bytes(1); MAX_DETAIL_PARTS + 1])),
            "documentLimitExceeded"
        );
        assert_eq!(
            code(compressed().with_detail_parts(vec![DetailPart::text("")])),
            "documentInvalidText"
        );
        assert_eq!(
            code(compressed().with_detail_parts(vec![DetailPart::text("two\nlines")])),
            "documentInvalidText"
        );
        assert_eq!(
            code(compressed().with_detail_parts(vec![
                DetailPart::text("a".repeat(200)),
                DetailPart::bytes(1),
                DetailPart::text("b".repeat(100)),
            ])),
            "documentLimitExceeded"
        );
        assert_eq!(
            code(compressed().with_detail_parts(vec![DetailPart::number(f64::NAN)])),
            "documentInvalidValue"
        );
        assert_eq!(
            code(compressed().with_detail_parts(vec![DetailPart::bytes(MAX_EXACT_INTEGER + 1)])),
            "documentInvalidValue"
        );
        let unknown = serde_json::json!({ "kind": "link", "value": 1 });
        assert!(serde_json::from_value::<DetailPart>(unknown).is_err());
    }

    #[test]
    fn icon_names_and_mark_ids_are_held_to_their_patterns_and_bounds() {
        for name in ["rowGroup", "page", "pageDataV1", "csvFile", "a"] {
            assert!(valid_icon_name(name), "{name}");
        }
        let long_name = format!("a{}", "b".repeat(MAX_ICON_NAME_BYTES));
        for name in [
            "",
            "RowGroup",
            "row-group",
            "row group",
            "1page",
            "é",
            &long_name,
        ] {
            assert!(!valid_icon_name(name), "{name}");
        }
        for id in [
            "storage.data-type.number",
            "storage.compression-codec.lz77",
            "structure.data-page-v1",
            "workbench.field-optional",
            "target.apache-parquet",
        ] {
            assert!(valid_mark_id(id), "{id}");
        }
        let long_id = format!("storage.{}", "a".repeat(MAX_MARK_ID_BYTES));
        for id in [
            "",
            "storage",
            "Storage.x",
            "storage.",
            "storage..x",
            "storage.-x",
            "storage.x-",
            "storage.a--b",
            "storage.A",
            "storage.a_b",
            ".x",
            &long_id,
        ] {
            assert!(!valid_mark_id(id), "{id}");
        }

        let invalid = |edit: fn(&mut Page)| {
            let mut page = drawn_page();
            edit(&mut page);
            page.validate().unwrap_err().code
        };
        assert_eq!(
            invalid(|page| page.icon = Some("Row Group".into())),
            "documentInvalidIcon"
        );
        assert_eq!(
            invalid(|page| {
                if let Block::Table { icon, .. } = &mut page.blocks[2] {
                    *icon = Some("page-data".into());
                }
            }),
            "documentInvalidIcon"
        );
        assert_eq!(
            invalid(|page| {
                if let Block::KeyValues { rows, .. } = &mut page.blocks[0] {
                    rows[0].icon = Some(String::new());
                }
            }),
            "documentInvalidIcon"
        );
        assert_eq!(
            invalid(|page| {
                if let Block::KeyValues { rows, .. } = &mut page.blocks[0] {
                    rows[0].detail = Some("two\nlines".into());
                }
            }),
            "documentInvalidText"
        );
        assert_eq!(
            invalid(|page| {
                if let Block::Tree { root, .. } = &mut page.blocks[1] {
                    root.children[0].icon = Some("field required".into());
                }
            }),
            "documentInvalidIcon"
        );
        assert_eq!(
            invalid(|page| {
                if let Block::Table { rows, .. } = &mut page.blocks[2] {
                    rows[0][0] = Value::marked("Data Page V1", "structure");
                }
            }),
            "documentInvalidMark"
        );
        // A link draws an icon or a mark, never both.
        assert_eq!(
            invalid(|page| {
                if let Block::Tree { root, .. } = &mut page.blocks[1]
                    && let Some(Value::Link { icon, .. }) = &mut root.children[0].value
                {
                    *icon = Some("schema".into());
                }
            }),
            "documentInvalidIcon"
        );
        let mut described = descriptor("row-group:3");
        described.icon = Some("row group".into());
        assert_eq!(
            LinkTarget::deferred(described).validate().unwrap_err().code,
            "documentInvalidIcon"
        );
        let mut outline = document();
        outline.outline[1].icon = Some("Schema".into());
        assert_eq!(outline.validate().unwrap_err().code, "documentInvalidIcon");
    }

    /// Every Shell name `bindings/workbench.json` binds is an icon name the
    /// model admits, and every mark id it names is a mark id the model
    /// admits, so the patterns cannot drift from the registry they name.
    #[test]
    fn the_patterns_admit_every_registry_name_and_id() {
        let bindings = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../design/icon-system/bindings/workbench.json"
        ))
        .expect("the Workbench bindings are tracked beside this crate");
        let bindings: serde_json::Value = serde_json::from_str(&bindings).expect("valid JSON");
        let table = bindings["bindings"].as_object().expect("a name table");
        assert!(table.len() >= 69);
        for (name, mark_id) in table {
            assert!(valid_icon_name(name), "{name}");
            assert!(
                valid_mark_id(mark_id.as_str().expect("a mark id")),
                "{mark_id}"
            );
        }
        for family in crate::DataTypeFamily::ALL {
            assert!(valid_mark_id(family.mark_id()));
        }
        assert!(valid_mark_id(crate::storage_mark::value_encoding_mark(
            "RLE"
        )));
        assert!(valid_mark_id(crate::storage_mark::compression_codec_mark(
            "ZSTD"
        )));
    }

    #[test]
    fn the_schemas_are_generated_from_the_same_types() {
        let schema = schemars::schema_for!(OpenDocumentResultV1);
        let wire = serde_json::to_value(&schema).unwrap();
        let text = wire.to_string();
        for name in [
            "InspectionDocument",
            "DocumentBlock",
            "DocumentValue",
            "DocumentOperationRef",
            "DocumentLinkTarget",
            "DocumentPageDescriptor",
            "DocumentBlockTool",
        ] {
            assert!(text.contains(name), "{name} is described");
        }
        // The schema states the constant schema version and the bounds.
        assert!(text.contains(OPEN_DOCUMENT_SCHEMA_V1));
        assert!(text.contains(&format!("\"maxItems\":{MAX_DOCUMENT_PAGES}")));
        assert!(text.contains("keyValues") && text.contains("columnsHint"));
        // The drawn slots carry their patterns and bounds.
        assert!(text.contains("DocumentKeyValuesLayout") && text.contains("metrics"));
        assert!(text.contains(&serde_json::to_string(ICON_NAME_PATTERN).unwrap()));
        assert!(text.contains(&serde_json::to_string(MARK_ID_PATTERN).unwrap()));
        assert!(text.contains(&format!("\"maxLength\":{MAX_ICON_NAME_BYTES}")));
        assert!(text.contains(&format!("\"maxLength\":{MAX_MARK_ID_BYTES}")));
        let outline = serde_json::to_value(schemars::schema_for!(DocumentOutlineResultV1))
            .unwrap()
            .to_string();
        assert!(outline.contains("deferredPage") && outline.contains("more"));
        // The tree-table, its rows and expansion, and the list value.
        for name in [
            "DocumentTreeTableRow",
            "DocumentTreeTableExpansion",
            "treeTable",
            "parentId",
            "filterable",
        ] {
            assert!(text.contains(name), "{name} is described");
        }
        assert!(text.contains(&format!("\"maxItems\":{MAX_LIST_ITEMS}")));
    }

    fn tree_columns() -> Vec<TableColumn> {
        vec![
            TableColumn {
                id: "field".into(),
                label: "Field".into(),
                kind: ValueKind::Text,
                tone: None,
                level: None,
            },
            TableColumn {
                id: "compressed".into(),
                label: "Compressed".into(),
                kind: ValueKind::Bytes,
                tone: None,
                level: None,
            },
            TableColumn {
                id: "encodings".into(),
                label: "Encodings".into(),
                kind: ValueKind::List,
                tone: None,
                level: None,
            },
        ]
    }

    fn tree_row(id: &str, parent: Option<&str>, depth: u8) -> TreeTableRow {
        TreeTableRow {
            id: id.into(),
            parent_id: parent.map(Into::into),
            depth,
            cells: vec![
                Value::text(id),
                Value::bytes(128),
                Value::list(vec![
                    Value::marked("PLAIN", "storage.value-encoding.plain"),
                    Value::marked("RLE", "storage.value-encoding.rle"),
                ]),
            ],
            link: None,
            icon: None,
        }
    }

    fn tree_table(rows: Vec<TreeTableRow>) -> Block {
        tree_table_of(tree_columns(), rows, TreeTableExpansion::All {}, None, None)
    }

    fn tree_table_of(
        columns: Vec<TableColumn>,
        rows: Vec<TreeTableRow>,
        expanded: TreeTableExpansion,
        total: Option<u64>,
        more: Option<OperationRef>,
    ) -> Block {
        Block::TreeTable {
            title: Some("Columns".into()),
            columns,
            rows,
            expanded,
            filterable: true,
            total,
            more,
            tool: None,
            icon: Some("schema".into()),
            tone: None,
            provenance: None,
        }
    }

    fn tree_code(block: Block) -> &'static str {
        block.validate().unwrap_err().code
    }

    #[test]
    fn a_tree_table_nests_rows_under_parents_listed_before_them() {
        let rows = vec![
            TreeTableRow {
                icon: Some("fieldOptional".into()),
                link: Some(LinkTarget::deferred(descriptor("schema-field:1"))),
                ..tree_row("f0", None, 1)
            },
            tree_row("f1", Some("f0"), 2),
            tree_row("f2", Some("f1"), 3),
            tree_row("f3", Some("f0"), 2),
            tree_row("f4", None, 1),
        ];
        let block = tree_table(rows.clone());
        block.validate().unwrap();
        assert_eq!(block.tool(), BlockTool::None);
        assert_eq!(block.icon(), Some("schema"));
        let wire = serde_json::to_value(&block).unwrap();
        assert_eq!(wire["type"], "treeTable");
        assert_eq!(wire["expanded"], serde_json::json!({ "kind": "all" }));
        assert_eq!(wire["filterable"], true);
        assert_eq!(wire["rows"][1]["parentId"], "f0");
        assert_eq!(wire["rows"][1]["depth"], 2);
        assert!(wire["rows"][0].get("parentId").is_none());
        assert_eq!(wire["rows"][0]["icon"], "fieldOptional");
        assert_eq!(wire["rows"][0]["link"]["kind"], "deferredPage");
        assert_eq!(
            wire["rows"][0]["cells"][2],
            serde_json::json!({ "kind": "list", "items": [
                { "kind": "text", "value": "PLAIN", "mark": "storage.value-encoding.plain" },
                { "kind": "text", "value": "RLE", "mark": "storage.value-encoding.rle" },
            ] })
        );
        assert!(wire.get("total").is_none() && wire.get("more").is_none());
        assert_eq!(serde_json::from_value::<Block>(wire).unwrap(), block);
        let depth = serde_json::to_value(TreeTableExpansion::Depth { depth: 2 }).unwrap();
        assert_eq!(depth, serde_json::json!({ "kind": "depth", "depth": 2 }));
        assert_eq!(
            serde_json::to_value(TreeTableExpansion::None {}).unwrap(),
            serde_json::json!({ "kind": "none" })
        );
        for refused in [
            serde_json::json!({ "kind": "some" }),
            serde_json::json!({ "kind": "all", "extra": 1 }),
            serde_json::json!({ "kind": "depth" }),
        ] {
            assert!(serde_json::from_value::<TreeTableExpansion>(refused).is_err());
        }

        // A parent is listed before its children, at one depth less.
        let mut unknown = rows.clone();
        unknown[1].parent_id = Some("missing".into());
        assert_eq!(tree_code(tree_table(unknown)), "documentTreeTableParent");
        let mut later = rows.clone();
        later.swap(1, 2);
        assert_eq!(tree_code(tree_table(later)), "documentTreeTableParent");
        let mut own = rows.clone();
        own[4].parent_id = Some("f4".into());
        own[4].depth = 2;
        assert_eq!(tree_code(tree_table(own)), "documentTreeTableParent");
        let mut deep = rows.clone();
        deep[2].depth = 4;
        assert_eq!(tree_code(tree_table(deep)), "documentTreeTableDepth");
        let mut root = rows.clone();
        root[4].depth = 2;
        assert_eq!(tree_code(tree_table(root)), "documentTreeTableDepth");
        let mut zero = rows.clone();
        zero[0].depth = 0;
        assert_eq!(tree_code(tree_table(zero)), "documentTreeTableDepth");

        // Identifiers are unique and route-safe.
        let mut repeated = rows.clone();
        repeated[3].id = "f1".into();
        assert_eq!(tree_code(tree_table(repeated)), "documentDuplicateRow");
        let mut spaced = rows.clone();
        spaced[0].id = "has space".into();
        assert_eq!(tree_code(tree_table(spaced)), "documentInvalidIdentifier");

        // One value per column, of the column's kind or absent.
        let mut narrow = rows.clone();
        narrow[0].cells.pop();
        assert_eq!(tree_code(tree_table(narrow)), "documentTableShape");
        let mut mistyped = rows.clone();
        mistyped[0].cells[1] = Value::text("128 B");
        assert_eq!(tree_code(tree_table(mistyped)), "documentTableShape");
        let mut absent = rows.clone();
        absent[0].cells[1] = Value::absent("not reported");
        tree_table(absent).validate().unwrap();

        // A row's icon and link are held to their rules.
        let mut badly_drawn = rows.clone();
        badly_drawn[0].icon = Some("field optional".into());
        assert_eq!(tree_code(tree_table(badly_drawn)), "documentInvalidIcon");
        let mut badly_linked = rows.clone();
        badly_linked[1].link = Some(LinkTarget::page("has space"));
        assert_eq!(
            tree_code(tree_table(badly_linked)),
            "documentInvalidIdentifier"
        );

        // `total` counts at least the rows; `more` is a valid operation.
        let windowed = |total: u64| {
            tree_table_of(
                tree_columns(),
                rows.clone(),
                TreeTableExpansion::All {},
                Some(total),
                Some(OperationRef::with_request(
                    "parquet.schema",
                    serde_json::json!({ "offset": 5 }),
                )),
            )
        };
        windowed(5).validate().unwrap();
        windowed(9_000).validate().unwrap();
        assert_eq!(tree_code(windowed(4)), "documentTableShape");
        assert_eq!(
            tree_code(windowed(MAX_EXACT_INTEGER + 1)),
            "documentInvalidValue"
        );
        let no_columns = tree_table_of(
            Vec::new(),
            Vec::new(),
            TreeTableExpansion::All {},
            None,
            None,
        );
        assert_eq!(tree_code(no_columns), "documentTableShape");

        // A row's link to a listed page names a page the document lists.
        let mut document = document();
        let mut linked = tree_row("f0", None, 1);
        linked.link = Some(LinkTarget::page("schema"));
        document.pages[0]
            .blocks
            .push(tree_table(vec![linked.clone()]));
        document.validate().unwrap();
        linked.link = Some(LinkTarget::page("missing"));
        document.pages[0].blocks.push(tree_table(vec![linked]));
        assert_eq!(document.validate().unwrap_err().code, "documentUnknownPage");
    }

    #[test]
    fn a_tree_table_is_bounded_by_the_table_rows_and_the_tree_depth() {
        let roots = |count: usize| (0..count).map(|index| tree_row(&format!("f{index}"), None, 1));
        tree_table(roots(MAX_TABLE_ROWS).collect())
            .validate()
            .unwrap();
        assert_eq!(
            tree_code(tree_table(roots(MAX_TABLE_ROWS + 1).collect())),
            "documentLimitExceeded"
        );
        let chain = |depth: usize| {
            (1..=depth)
                .map(|level| {
                    let parent = (level > 1).then(|| format!("f{}", level - 1));
                    tree_row(&format!("f{level}"), parent.as_deref(), level as u8)
                })
                .collect::<Vec<_>>()
        };
        tree_table(chain(MAX_TREE_DEPTH)).validate().unwrap();
        assert_eq!(
            tree_code(tree_table(chain(MAX_TREE_DEPTH + 1))),
            "documentLimitExceeded"
        );
        let expanded = |depth: u8| {
            tree_table_of(
                tree_columns(),
                chain(2),
                TreeTableExpansion::Depth { depth },
                None,
                None,
            )
        };
        for depth in [0_u8, MAX_TREE_DEPTH as u8 + 1] {
            assert_eq!(tree_code(expanded(depth)), "documentInvalidValue");
        }
        expanded(MAX_TREE_DEPTH as u8).validate().unwrap();
    }

    #[test]
    fn a_list_value_holds_scalar_items_each_drawn_as_itself() {
        let list = Value::list(vec![
            Value::marked("PLAIN", "storage.value-encoding.plain"),
            Value::count(3),
            Value::bytes(12),
        ]);
        list.validate("cell").unwrap();
        assert_eq!(list.kind(), Some(ValueKind::List));
        assert_eq!(
            serde_json::from_value::<Value>(serde_json::to_value(&list).unwrap()).unwrap(),
            list
        );
        let code = |value: Value| value.validate("cell").unwrap_err().code;
        assert_eq!(code(Value::list(Vec::new())), "documentInvalidValue");
        assert_eq!(
            code(Value::list(vec![Value::text("x"); MAX_LIST_ITEMS + 1])),
            "documentLimitExceeded"
        );
        Value::list(vec![Value::text("x"); MAX_LIST_ITEMS])
            .validate("cell")
            .unwrap();
        for nested in [
            Value::list(vec![Value::text("x")]),
            Value::link("Open", LinkTarget::page("overview")),
            Value::absent("not reported"),
        ] {
            assert_eq!(code(Value::list(vec![nested])), "documentInvalidValue");
        }
        assert_eq!(
            code(Value::list(vec![Value::marked("x", "Storage.X")])),
            "documentInvalidMark"
        );
        assert_eq!(
            code(Value::list(vec![Value::number(f64::NAN)])),
            "documentInvalidValue"
        );
        assert_eq!(
            code(Value::list(vec![Value::sort_order(vec![SortKey::new(
                "id",
                SortDirection::Ascending,
            )])])),
            "documentInvalidValue"
        );
        Value::list(vec![Value::compression_ratio(3.2)])
            .validate("cell")
            .unwrap();
    }

    #[test]
    fn a_sort_order_states_each_key_direction_and_null_placement() {
        let order = Value::sort_order(vec![
            SortKey::new("pickup_at", SortDirection::Ascending).with_nulls(NullPlacement::Last),
            SortKey::new("fare", SortDirection::Descending),
        ]);
        order.validate("cell").unwrap();
        assert_eq!(order.kind(), Some(ValueKind::SortOrder));
        let wire = serde_json::to_value(&order).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({
                "kind": "sortOrder",
                "keys": [
                    { "column": "pickup_at", "direction": "ascending", "nulls": "last" },
                    { "column": "fare", "direction": "descending" },
                ],
            })
        );
        assert_eq!(serde_json::from_value::<Value>(wire).unwrap(), order);
        assert!(
            serde_json::from_value::<Value>(serde_json::json!({
                "kind": "sortOrder",
                "keys": [{ "column": "id", "direction": "up" }],
            }))
            .is_err()
        );

        let code = |value: Value| value.validate("cell").unwrap_err().code;
        assert_eq!(code(Value::sort_order(Vec::new())), "documentInvalidValue");
        let key = || SortKey::new("id", SortDirection::Ascending);
        assert_eq!(
            code(Value::sort_order(vec![key(); MAX_SORT_KEYS + 1])),
            "documentLimitExceeded"
        );
        Value::sort_order(vec![key(); MAX_SORT_KEYS])
            .validate("cell")
            .unwrap();
        for column in [
            String::new(),
            "a\nb".into(),
            "c".repeat(MAX_LABEL_BYTES + 1),
        ] {
            assert_eq!(
                code(Value::sort_order(vec![SortKey::new(
                    column,
                    SortDirection::Ascending
                )])),
                "documentInvalidText"
            );
        }
    }

    #[test]
    fn a_compression_ratio_is_a_finite_reading_that_is_not_negative() {
        let ratio = Value::compression_ratio(3.21);
        ratio.validate("cell").unwrap();
        assert_eq!(ratio.kind(), Some(ValueKind::CompressionRatio));
        assert_eq!(
            serde_json::to_value(&ratio).unwrap(),
            serde_json::json!({ "kind": "compressionRatio", "value": 3.21 })
        );
        Value::compression_ratio(0.0).validate("cell").unwrap();
        for invalid in [f64::NAN, f64::INFINITY, -0.5] {
            assert_eq!(
                Value::compression_ratio(invalid)
                    .validate("cell")
                    .unwrap_err()
                    .code,
                "documentInvalidValue"
            );
        }

        let row = |part: DetailPart| {
            let mut page = drawn_page();
            if let Block::KeyValues { rows, .. } = &mut page.blocks[0] {
                rows.push(
                    KeyValueRow::new("Compressed", Value::bytes(1_000)).with_detail_parts(vec![
                        DetailPart::text("of "),
                        DetailPart::bytes(3_210),
                        DetailPart::text(" uncompressed · "),
                        part,
                    ]),
                );
            }
            page
        };
        let page = row(DetailPart::compression_ratio(3.21));
        page.validate().unwrap();
        assert_eq!(
            serde_json::to_value(&page).unwrap()["blocks"][0]["rows"][2]["detailParts"][3],
            serde_json::json!({ "kind": "compressionRatio", "value": 3.21 })
        );
        assert_eq!(
            row(DetailPart::compression_ratio(-1.0))
                .validate()
                .unwrap_err()
                .code,
            "documentInvalidValue"
        );
    }

    #[test]
    fn evidence_values_state_shares_coverage_states_literals_and_types() {
        let values = [
            Value::bytes_of(1_000, 3_210),
            Value::count_of(12, 500),
            Value::coverage(0.5),
            Value::status("Loaded", StatusTone::Positive),
            Value::status("Not loaded", StatusTone::Neutral),
            Value::noted_code("0–127", "Parquet Offset Index"),
            Value::data_type("INT32", crate::DataTypeFamily::Number, TypeLayer::Physical),
            Value::joined(
                vec![
                    Value::data_type("INT32", crate::DataTypeFamily::Number, TypeLayer::Physical),
                    Value::data_type("Int32", crate::DataTypeFamily::Number, TypeLayer::Logical),
                ],
                ListJoint::Flow,
            ),
        ];
        for value in &values {
            value.validate("cell").unwrap();
            assert_eq!(
                serde_json::from_value::<Value>(serde_json::to_value(value).unwrap()).unwrap(),
                *value
            );
        }
        let wire = |value: &Value| serde_json::to_value(value).unwrap();
        assert_eq!(
            wire(&values[0]),
            serde_json::json!({ "kind": "bytes", "value": 1_000, "of": 3_210 })
        );
        // A reading that is no share keeps `of` off the wire.
        assert_eq!(
            wire(&Value::bytes(1)),
            serde_json::json!({ "kind": "bytes", "value": 1 })
        );
        assert_eq!(
            wire(&values[3]),
            serde_json::json!({ "kind": "status", "label": "Loaded", "tone": "positive" })
        );
        assert_eq!(
            wire(&values[6]),
            serde_json::json!({ "kind": "type", "value": "INT32", "family": "number", "layer": "physical" })
        );
        assert_eq!(wire(&values[7])["joint"], "flow");
        assert_eq!(values[2].kind(), Some(ValueKind::Coverage));
        assert_eq!(values[5].kind(), Some(ValueKind::Code));
        assert_eq!(values[6].kind(), Some(ValueKind::Type));
        // A count beyond the exact range travels as text, with no share.
        assert_eq!(
            Value::count_of(MAX_EXACT_INTEGER + 1, 1),
            Value::count(MAX_EXACT_INTEGER + 1)
        );

        let code = |value: Value| value.validate("cell").unwrap_err().code;
        for invalid in [
            Value::coverage(1.5),
            Value::coverage(-0.1),
            Value::coverage(f64::NAN),
            Value::Number {
                value: 1.0,
                of: Some(f64::INFINITY),
            },
            Value::Number {
                value: 1.0,
                of: Some(-1.0),
            },
            Value::bytes_of(1, MAX_EXACT_INTEGER + 1),
        ] {
            assert_eq!(code(invalid), "documentInvalidValue");
        }
        assert_eq!(
            code(Value::status("", StatusTone::Warning)),
            "documentInvalidText"
        );
        assert_eq!(
            code(Value::noted_code("x", "two\nlines")),
            "documentInvalidText"
        );
        assert_eq!(
            code(Value::data_type(
                "",
                crate::DataTypeFamily::Other,
                TypeLayer::Logical
            )),
            "documentInvalidText"
        );
    }

    #[test]
    fn rows_ranks_tones_provenance_scopes_kinds_and_actions_are_drawn_slots() {
        let mut page = drawn_page();
        page.kind = Some("Row group".into());
        page.actions = vec![Value::icon_link(
            "Preview data",
            LinkTarget::rows(OperationRef::new("parquet.preview")),
            "preview",
        )];
        if let Block::KeyValues { rows, .. } = &mut page.blocks[0] {
            rows[0] = rows[0].clone().lead();
            rows[1] = rows[1].clone().trace();
        }
        page.blocks[1] = page.blocks[1]
            .clone()
            .with_tone(BlockTone::File)
            .with_provenance(BlockProvenance::SourceArtifact);
        page.blocks.push(Block::Warnings {
            items: vec!["The footer was read twice.".into()],
            scope: Some("Open Attempt".into()),
            tool: None,
            icon: None,
            tone: None,
            provenance: None,
        });
        if let Block::Table { columns, .. } = &mut page.blocks[2] {
            columns[0].level = Some("page".into());
        }
        page.validate().unwrap();
        let wire = serde_json::to_value(&page).unwrap();
        assert_eq!(wire["kind"], "Row group");
        assert_eq!(wire["actions"][0]["target"]["kind"], "rows");
        assert_eq!(wire["blocks"][0]["rows"][0]["rank"], "lead");
        assert_eq!(wire["blocks"][0]["rows"][1]["rank"], "trace");
        assert_eq!(wire["blocks"][1]["tone"], "file");
        assert_eq!(wire["blocks"][1]["provenance"], "sourceArtifact");
        assert_eq!(wire["blocks"][2]["columns"][0]["level"], "page");
        assert!(wire["blocks"][2]["columns"][0].get("tone").is_none());
        assert_eq!(wire["blocks"][3]["scope"], "Open Attempt");
        assert_eq!(serde_json::from_value::<Page>(wire).unwrap(), page);
        // Undrawn slots stay off the wire.
        let plain = serde_json::to_value(drawn_page()).unwrap();
        for absent in ["kind", "actions"] {
            assert!(plain.get(absent).is_none(), "{absent}");
        }
        assert!(plain["blocks"][0].get("tone").is_none());
        assert!(plain["blocks"][0]["rows"][0].get("rank").is_none());

        let code = |edit: fn(&mut Page)| {
            let mut page = drawn_page();
            edit(&mut page);
            page.validate().unwrap_err().code
        };
        assert_eq!(
            code(|page| page.actions = vec![Value::text("Preview")]),
            "documentInvalidValue"
        );
        assert_eq!(
            code(|page| page.actions =
                vec![Value::link("x", LinkTarget::page("overview")); MAX_PAGE_TAGS + 1]),
            "documentLimitExceeded"
        );
        assert_eq!(
            code(|page| page.kind = Some(String::new())),
            "documentInvalidText"
        );
        // A column names one of its plugin's levels, or a tone, not both.
        let column = |edit: fn(&mut TableColumn)| {
            let mut page = drawn_page();
            if let Block::Table { columns, .. } = &mut page.blocks[2] {
                edit(&mut columns[0]);
            }
            page.validate().err().map(|error| error.code)
        };
        assert_eq!(
            column(|column| column.level = Some("rowGroup".into())),
            None
        );
        assert_eq!(
            column(|column| {
                column.level = Some("rowGroup".into());
                column.tone = Some(ColumnTone::Metadata);
            }),
            Some("documentInvalidValue")
        );
        assert_eq!(
            column(|column| column.level = Some("Row Group".into())),
            Some("documentInvalidValue")
        );

        let mut header = rows_header();
        header.annotations[0].targets = vec![DocumentRowsAnnotationTarget {
            value: 0,
            page: descriptor("row-group:0"),
        }];
        header.validate().unwrap();
        let mut repeated = header.clone();
        let twice = repeated.annotations[0].targets[0].clone();
        repeated.annotations[0].targets.push(twice);
        assert_eq!(
            repeated.validate().unwrap_err().code,
            "documentDuplicateRow"
        );
        let mut unavailable = rows_header();
        unavailable.unavailable = Some(DocumentRowsUnavailable {
            code: "nestedPageRows".into(),
            message: "This Page's rows cannot be mapped.".into(),
        });
        // An unavailable scope retains no rows.
        assert_eq!(
            unavailable.validate().unwrap_err().code,
            "documentLimitExceeded"
        );
        unavailable.retained_rows = 0;
        unavailable.annotations.clear();
        unavailable.validate().unwrap();
        let wire = serde_json::to_value(&unavailable).unwrap();
        assert_eq!(wire["unavailable"]["code"], "nestedPageRows");
        assert!(
            serde_json::to_value(rows_header())
                .unwrap()
                .get("unavailable")
                .is_none()
        );
    }

    #[test]
    fn byte_samples_hex_runs_and_flows_are_drawn_evidence() {
        let segment = |label: &str, offset: u64, length: u64, tone: ByteTone| ByteSegment {
            label: label.into(),
            offset,
            length,
            tone,
        };
        let bytes = |hex: &str, total: Option<u64>, segments: Vec<ByteSegment>| Block::Bytes {
            title: Some("On-disk Page payload".into()),
            hex: hex.into(),
            total,
            segments,
            note: None,
            tool: None,
            icon: None,
            tone: None,
            provenance: None,
        };
        let sample = bytes(
            "0a0b0c0d",
            Some(21),
            vec![
                segment("Definition-level stream", 0, 2, ByteTone::Presence),
                segment("Encoded value stream", 2, 2, ByteTone::Values),
            ],
        );
        sample.validate().unwrap();
        assert_eq!(sample.tool(), BlockTool::None);
        let wire = serde_json::to_value(&sample).unwrap();
        assert_eq!(wire["type"], "bytes");
        assert_eq!(wire["segments"][0]["tone"], "presence");
        assert_eq!(serde_json::from_value::<Block>(wire).unwrap(), sample);
        // Undrawn slots stay off the wire.
        let plain = serde_json::to_value(bytes("", None, Vec::new())).unwrap();
        for absent in ["total", "segments", "note"] {
            assert!(plain.get(absent).is_none(), "{absent}");
        }

        let code = |block: Block| block.validate().unwrap_err().code;
        for invalid in [
            // Uppercase, odd, separated or oversized hexadecimal.
            bytes("0A", None, Vec::new()),
            bytes("0a0", None, Vec::new()),
            bytes("0a 0b", None, Vec::new()),
            bytes(&"00".repeat(MAX_BYTE_SAMPLE_BYTES + 1), None, Vec::new()),
            // A total smaller than the sample.
            bytes("0a0b", Some(1), Vec::new()),
            // A range past the sample, empty, or overlapping the one before.
            bytes("0a0b", None, vec![segment("x", 1, 2, ByteTone::Opaque)]),
            bytes("0a0b", None, vec![segment("x", 0, 0, ByteTone::Opaque)]),
            bytes(
                "0a0b",
                None,
                vec![
                    segment("x", 0, 2, ByteTone::Values),
                    segment("y", 1, 1, ByteTone::Values),
                ],
            ),
            bytes(
                "0a",
                None,
                vec![segment("x", u64::MAX, 2, ByteTone::Opaque)],
            ),
        ] {
            assert_eq!(code(invalid), "documentInvalidValue");
        }
        assert_eq!(
            code(bytes(
                "0a",
                None,
                vec![segment("x", 0, 1, ByteTone::Opaque); MAX_BYTE_SEGMENTS + 1]
            )),
            "documentLimitExceeded"
        );

        let run = Value::hex("0a0b", Some(ByteTone::Structure));
        run.validate("cell").unwrap();
        assert_eq!(run.kind(), Some(ValueKind::Hex));
        assert_eq!(
            serde_json::to_value(&run).unwrap(),
            serde_json::json!({ "kind": "hex", "value": "0a0b", "tone": "structure" })
        );
        assert_eq!(
            Value::hex("xyz", None).validate("cell").unwrap_err().code,
            "documentInvalidValue"
        );

        let stages = |count: usize| Block::KeyValues {
            title: Some("Physical value provenance".into()),
            rows: (0..count)
                .map(|stage| KeyValueRow::new(format!("Stage {stage}"), Value::text("RLE")))
                .collect(),
            layout: Some(KeyValuesLayout::Flow),
            tool: None,
            icon: None,
            tone: None,
            provenance: None,
        };
        stages(MAX_FLOW_STAGES).validate().unwrap();
        assert_eq!(serde_json::to_value(stages(1)).unwrap()["layout"], "flow");
        assert_eq!(code(stages(MAX_FLOW_STAGES + 1)), "documentLimitExceeded");
    }

    #[test]
    fn crumbs_scopes_annotations_and_page_tags_name_their_levels() {
        let mut page = drawn_page();
        page.breadcrumbs = vec![
            Breadcrumb::with_icon("Row Groups", "rowGroup"),
            Breadcrumb::with_icon("Row Group #3", "rowGroup"),
            Breadcrumb::with_icon("pickup_at", "columnChunk"),
            "Page #0".into(),
        ];
        page.tags = vec![Value::marked("Data Page V1", "structure.data-page-v1")];
        page.validate().unwrap();
        let wire = serde_json::to_value(&page).unwrap();
        assert_eq!(
            wire["breadcrumbs"][1],
            serde_json::json!({ "label": "Row Group #3", "icon": "rowGroup" })
        );
        assert_eq!(
            wire["breadcrumbs"][3],
            serde_json::json!({ "label": "Page #0" })
        );
        assert_eq!(
            wire["tags"],
            serde_json::json!([{ "kind": "text", "value": "Data Page V1", "mark": "structure.data-page-v1" }])
        );
        assert_eq!(serde_json::from_value::<Page>(wire).unwrap(), page);
        // A page without tags keeps them off the wire.
        assert!(
            serde_json::to_value(drawn_page())
                .unwrap()
                .get("tags")
                .is_none()
        );

        let code = |edit: fn(&mut Page)| {
            let mut page = drawn_page();
            edit(&mut page);
            page.validate().unwrap_err().code
        };
        assert_eq!(
            code(|page| page.breadcrumbs = vec![Breadcrumb::with_icon("Schema", "Schema")]),
            "documentInvalidIcon"
        );
        assert_eq!(
            code(|page| page.breadcrumbs = vec![Breadcrumb::new("")]),
            "documentInvalidText"
        );
        assert_eq!(
            code(|page| page.breadcrumbs = vec!["x".into(); MAX_BREADCRUMBS + 1]),
            "documentLimitExceeded"
        );
        assert_eq!(
            code(|page| page.tags = vec![Value::text("x"); MAX_PAGE_TAGS + 1]),
            "documentLimitExceeded"
        );
        for tag in [
            || Value::absent("not reported"),
            || Value::link("Open", LinkTarget::page("overview")),
            || Value::list(vec![Value::text("x")]),
            || Value::sort_order(vec![SortKey::new("id", SortDirection::Ascending)]),
        ] {
            let mut page = drawn_page();
            page.tags = vec![tag()];
            assert_eq!(page.validate().unwrap_err().code, "documentInvalidValue");
        }

        let header = rows_header();
        header.validate().unwrap();
        let wire = serde_json::to_value(&header).unwrap();
        assert_eq!(
            wire["scope"],
            serde_json::json!([{ "label": "Row Group #0", "icon": "rowGroup" }])
        );
        assert_eq!(wire["annotations"][0]["icon"], "rowGroup");
        let mut unscoped = serde_json::to_value(&header).unwrap();
        unscoped.as_object_mut().unwrap().remove("scope");
        assert!(serde_json::from_value::<DocumentRowsHeaderV1>(unscoped).is_err());
        let mut deep = rows_header();
        deep.scope = vec!["x".into(); MAX_BREADCRUMBS + 1];
        assert_eq!(deep.validate().unwrap_err().code, "documentLimitExceeded");
        let mut misnamed = rows_header();
        misnamed.annotations[0].icon = Some("row-group".into());
        assert_eq!(misnamed.validate().unwrap_err().code, "documentInvalidIcon");
        let mut plain = rows_header();
        plain.annotations[0].icon = None;
        plain.validate().unwrap();
        assert!(
            serde_json::to_value(&plain).unwrap()["annotations"][0]
                .get("icon")
                .is_none()
        );
    }

    #[test]
    fn a_projected_page_may_name_one_detail_read() {
        let mut page = overview_page();
        page.detail = Some(OperationRef::with_request(
            "csv.detail",
            serde_json::json!({ "row": 1 }),
        ));
        DocumentPageResultV1::new(page.clone()).validate().unwrap();
        let wire = serde_json::to_value(&page).unwrap();
        assert_eq!(
            wire["detail"],
            serde_json::json!({ "functionId": "csv.detail", "request": { "row": 1 } })
        );
        // A page that names none says nothing about it.
        assert!(
            serde_json::to_value(overview_page())
                .unwrap()
                .get("detail")
                .is_none()
        );

        let mut unnamed = page.clone();
        unnamed.detail = Some(OperationRef::new("detail"));
        assert_eq!(
            unnamed.validate().unwrap_err().code,
            "documentInvalidOperation"
        );
        let mut scalar = page;
        scalar.detail = Some(OperationRef::with_request(
            "csv.detail",
            serde_json::json!(1),
        ));
        assert_eq!(
            scalar.validate().unwrap_err().code,
            "documentInvalidOperation"
        );
    }
}
