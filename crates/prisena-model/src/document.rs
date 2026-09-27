//! The Inspection Document (ADR-0155 decision 5, phase P5).
//!
//! A plugin publishes the structure and metadata of one Inspection Session as
//! a format-neutral document: an outline tree plus pages of typed blocks. The
//! Workbench renders every document with one renderer, so a plugin can offer
//! Open, Preview and Query with no frontend code; a plugin that needs a view
//! the blocks cannot express registers a renderer for a `custom` block kind.
//!
//! Three JSON payloads carry documents over the private Worker boundary:
//!
//! - the Open result, [`OpenDocumentResultV1`] (`prisena-open-document-v1`):
//!   the common Session identity plus the document;
//! - a deferred page, [`DocumentPageResultV1`] (`prisena-document-page-v1`),
//!   returned by the retained projection a page's `load` operation names;
//! - a `rows` block window, one tabular frame (`[u32 header length][JSON
//!   header][Arrow IPC stream]`) whose header is [`DocumentRowsHeaderV1`]
//!   (`prisena-document-rows-v1`), returned by the live read a `rows` block's
//!   operation names for a [`DocumentRowsRequestV1`].
//!
//! Every collection and string is bounded by the constants below, and
//! [`InspectionDocumentV1::validate`] rejects a document that exceeds one. The
//! frontend decoder mirrors the same rules. Values are evidence: text, paths
//! and revisions are displayed verbatim and never rewritten.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::DataTypeFamily;

/// `schemaVersion` of an [`InspectionDocumentV1`].
pub const INSPECTION_DOCUMENT_SCHEMA_V1: &str = "prisena-inspection-document-v1";
/// `schemaVersion` of the Open result that carries a document.
pub const OPEN_DOCUMENT_SCHEMA_V1: &str = "prisena-open-document-v1";
/// `schemaVersion` of one deferred page returned by a retained projection.
pub const DOCUMENT_PAGE_SCHEMA_V1: &str = "prisena-document-page-v1";
/// `schemaVersion` of a `rows` block window's frame header.
pub const DOCUMENT_ROWS_SCHEMA_V1: &str = "prisena-document-rows-v1";

/// Pages in one document.
pub const MAX_DOCUMENT_PAGES: usize = 256;
/// Blocks on one page.
pub const MAX_PAGE_BLOCKS: usize = 64;
/// Rows of one `table` block.
pub const MAX_TABLE_ROWS: usize = 4_096;
/// Columns of one `table` block.
pub const MAX_TABLE_COLUMNS: usize = 64;
/// Rows of one `keyValues` block.
pub const MAX_KEY_VALUE_ROWS: usize = 256;
/// Outline nodes in one document, at every depth together.
pub const MAX_OUTLINE_NODES: usize = 1_024;
/// Nesting depth of the outline, the top level being depth 1.
pub const MAX_OUTLINE_DEPTH: usize = 8;
/// Nodes of one `tree` block, at every depth together.
pub const MAX_TREE_NODES: usize = 4_096;
/// Nesting depth of one `tree` block, the root being depth 1.
pub const MAX_TREE_DEPTH: usize = 32;
/// Items of one `badges` block.
pub const MAX_BADGES: usize = 32;
/// Items of one `warnings` block, and warnings of one Open overview.
pub const MAX_WARNINGS: usize = 64;
/// Breadcrumb labels of one page.
pub const MAX_BREADCRUMBS: usize = 8;
/// Column hints of one `rows` block.
pub const MAX_COLUMNS_HINT: usize = 4_096;
/// Bytes of a page or outline identifier.
pub const MAX_ID_BYTES: usize = 128;
/// Bytes of a label, title, column name or badge.
pub const MAX_LABEL_BYTES: usize = 256;
/// Bytes of a text, path or revision value and of one warning.
pub const MAX_TEXT_BYTES: usize = 4_096;
/// Bytes of one `code` block's text.
pub const MAX_CODE_BYTES: usize = 16 * 1024;
/// Encoded bytes of one operation's request object.
pub const MAX_REQUEST_BYTES: usize = 4 * 1024;
/// Encoded bytes of one `custom` block's payload.
pub const MAX_CUSTOM_PAYLOAD_BYTES: usize = 64 * 1024;
/// Rows one `rows` window may request.
pub const MAX_ROWS_WINDOW: u64 = 100;
/// Columns one `rows` window frame may carry; wider sources project a prefix.
pub const MAX_ROWS_COLUMNS: usize = 1_024;
/// Integers cross to the WebView as JSON numbers, which are exact to 2^53.
pub const MAX_EXACT_INTEGER: u64 = (1 << 53) - 1;

/// One Session's structure and metadata as outline and pages.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InspectionDocumentV1 {
    /// [`INSPECTION_DOCUMENT_SCHEMA_V1`].
    pub schema_version: String,
    pub title: String,
    pub outline: Vec<OutlineNode>,
    /// The first page is the Session's landing page.
    pub pages: Vec<Page>,
}

/// One node of the document's navigation tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutlineNode {
    pub id: String,
    pub label: String,
    /// The page this node opens; a grouping node opens none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    /// How many members the node stands for, when the plugin counted them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<OutlineNode>,
}

/// One page of typed blocks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Page {
    pub id: String,
    pub title: String,
    /// The crumbs from the target to this page, outermost first and ending
    /// with this page's own; the Workbench shows the title when it is empty.
    pub breadcrumbs: Vec<String>,
    pub blocks: Vec<Block>,
    /// A deferred page: its blocks are empty here and the Workbench projects
    /// them through this retained projection, which returns this page whole
    /// as a [`DocumentPageResultV1`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<OperationRef>,
}

/// A plugin Function the Workbench may call with the Session's handle. The
/// Host's authority and capability checks apply to the call as to any other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationRef {
    /// `<formatId>.<name>`, one of the producing plugin's own Functions.
    pub function_id: String,
    /// The plugin-private request object, sent as the Function's request (a
    /// deferred page) or as the `request` of a [`DocumentRowsRequestV1`].
    pub request: serde_json::Value,
}

/// One typed block of a page, tagged by `type` (a `custom` block's own
/// `kind` names its registered renderer).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Block {
    /// A labelled list of typed values (the Account Grid's facts).
    #[serde(rename_all = "camelCase")]
    KeyValues {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        rows: Vec<KeyValueRow>,
    },
    /// A bounded table of typed values. `total` counts the whole population
    /// when the retained rows are a prefix of it; `more` names a retained
    /// projection that returns this page again with more of it.
    #[serde(rename_all = "camelCase")]
    Table {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        columns: Vec<TableColumn>,
        rows: Vec<Vec<Value>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        more: Option<OperationRef>,
    },
    /// A labelled hierarchy.
    #[serde(rename_all = "camelCase")]
    Tree {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        root: TreeNode,
    },
    /// Source text shown verbatim in a monospace face, never reformatted.
    #[serde(rename_all = "camelCase")]
    Code {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        language: String,
        text: String,
    },
    /// Short labelled facts with a tone.
    #[serde(rename_all = "camelCase")]
    Badges { items: Vec<Badge> },
    /// Caveats the reader must see.
    #[serde(rename_all = "camelCase")]
    Warnings { items: Vec<String> },
    /// An Arrow-framed tabular window loaded lazily, and only on an explicit
    /// reader action, through the plugin's live read `operation`.
    #[serde(rename_all = "camelCase")]
    Rows {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        operation: OperationRef,
        /// The columns the window will carry, when the plugin knows them
        /// before any row is read.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        columns_hint: Option<Vec<TableColumn>>,
    },
    /// An escape hatch rendered only by a renderer the plugin's frontend
    /// registered for `kind`; any other Workbench shows it as an explained
    /// placeholder.
    #[serde(rename_all = "camelCase")]
    Custom {
        kind: String,
        payload: serde_json::Value,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeyValueRow {
    pub label: String,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TableColumn {
    /// Unique within its table; any bounded text, such as a source column name.
    pub id: String,
    pub label: String,
    /// The kind of the column's values; a cell may also be `absent`.
    pub kind: ValueKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TreeNode {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TreeNode>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Badge {
    pub label: String,
    pub tone: BadgeTone,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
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
pub enum Value {
    Text {
        value: String,
    },
    /// A finite number; integers are exact up to [`MAX_EXACT_INTEGER`].
    Number {
        value: f64,
    },
    /// A byte count.
    Bytes {
        value: u64,
    },
    /// A duration in milliseconds.
    Duration {
        value: u64,
    },
    /// An RFC 3339 instant as the source reported it.
    Timestamp {
        value: String,
    },
    Boolean {
        value: bool,
    },
    Path {
        value: String,
    },
    Revision {
        value: String,
    },
    /// No value, and why: the source did not report one, or it was not read.
    Absent {
        reason: String,
    },
}

/// The kind of a [`Value`], for a table column.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ValueKind {
    Text,
    Number,
    Bytes,
    Duration,
    Timestamp,
    Boolean,
    Path,
    Revision,
}

impl Value {
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text {
            value: value.into(),
        }
    }

    /// A count or measure; integer counts above [`MAX_EXACT_INTEGER`] must
    /// travel as text instead.
    pub fn number(value: impl Into<f64>) -> Self {
        Self::Number {
            value: value.into(),
        }
    }

    pub fn count(value: u64) -> Self {
        if value <= MAX_EXACT_INTEGER {
            Self::Number {
                value: value as f64,
            }
        } else {
            Self::Text {
                value: value.to_string(),
            }
        }
    }

    pub fn bytes(value: u64) -> Self {
        Self::Bytes { value }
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
            Self::Absent { .. } => None,
        }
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
}

/// The common Session identity an Open result publishes beside its document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentOverviewV1 {
    pub session_id: String,
    pub source_name: String,
    pub source_path: String,
    pub source_revision: String,
    pub file_size: u64,
    pub modified_at: String,
    pub warnings: Vec<String>,
}

/// The Open result of a document plugin (`prisena-open-document-v1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenDocumentResultV1 {
    /// [`OPEN_DOCUMENT_SCHEMA_V1`].
    pub schema_version: String,
    pub overview: DocumentOverviewV1,
    pub document: InspectionDocumentV1,
}

/// One deferred page, returned by the retained projection its `load` names
/// (`prisena-document-page-v1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentPageResultV1 {
    /// [`DOCUMENT_PAGE_SCHEMA_V1`].
    pub schema_version: String,
    pub page: Page,
}

/// The request a `rows` block's live read receives: the block's own request
/// object and the window the Workbench asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentRowsRequestV1 {
    pub request: serde_json::Value,
    pub offset: u64,
    /// 1..=[`MAX_ROWS_WINDOW`].
    pub limit: u64,
}

/// One column of a `rows` window: the Arrow field's name and exact type label.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentRowsColumn {
    pub name: String,
    #[serde(rename = "type")]
    pub data_type: String,
    pub type_family: DataTypeFamily,
}

/// The JSON header of a `rows` window's tabular frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocumentRowsHeaderV1 {
    /// [`DOCUMENT_ROWS_SCHEMA_V1`].
    pub schema_version: String,
    /// The window's first row, clamped to the population when it is known.
    pub offset: u64,
    /// The requested window size.
    pub limit: u64,
    /// The whole row population, when the plugin knows it exactly.
    pub total: Option<u64>,
    /// One per Arrow field, in schema order.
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
    pub cell_character_limit: u64,
    pub truncated_cells: u64,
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

impl Value {
    pub fn validate(&self, subject: &str) -> Checked {
        match self {
            Self::Text { value } | Self::Path { value } | Self::Revision { value } => {
                text(value, MAX_TEXT_BYTES, subject)
            }
            Self::Number { value } if !value.is_finite() => {
                Err(DocumentError::new("documentInvalidValue", subject))
            }
            Self::Number { .. } | Self::Boolean { .. } => Ok(()),
            Self::Bytes { value } | Self::Duration { value } => exact_integer(*value, subject),
            Self::Timestamp { value } => {
                if value.is_empty() || value.len() > 64 || value.chars().any(char::is_control) {
                    Err(DocumentError::new("documentInvalidValue", subject))
                } else {
                    Ok(())
                }
            }
            Self::Absent { reason } => label(reason, subject),
        }
    }
}

fn optional_title(title: &Option<String>) -> Checked {
    title
        .as_deref()
        .map_or(Ok(()), |title| label(title, "block title"))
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
    }
    Ok(())
}

fn tree(node: &TreeNode, depth: usize, nodes: &mut usize) -> Checked {
    *nodes += 1;
    limit(*nodes, MAX_TREE_NODES, "tree nodes")?;
    limit(depth, MAX_TREE_DEPTH, "tree depth")?;
    label(&node.label, "tree label")?;
    if let Some(value) = &node.value {
        value.validate("tree value")?;
    }
    node.children
        .iter()
        .try_for_each(|child| tree(child, depth + 1, nodes))
}

impl Block {
    pub fn validate(&self) -> Checked {
        match self {
            Self::KeyValues { title, rows } => {
                optional_title(title)?;
                limit(rows.len(), MAX_KEY_VALUE_ROWS, "key-value rows")?;
                rows.iter().try_for_each(|row| {
                    label(&row.label, "key-value label")?;
                    row.value.validate("key-value value")
                })
            }
            Self::Table {
                title,
                columns,
                rows,
                total,
                more,
            } => {
                optional_title(title)?;
                if columns.is_empty() {
                    return Err(DocumentError::new("documentTableShape", "table columns"));
                }
                table_columns(columns, MAX_TABLE_COLUMNS, "table columns")?;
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
                if let Some(total) = total {
                    exact_integer(*total, "table total")?;
                    if (*total as usize) < rows.len() {
                        return Err(DocumentError::new("documentTableShape", "table total"));
                    }
                }
                more.as_ref().map_or(Ok(()), OperationRef::validate)
            }
            Self::Tree { title, root } => {
                optional_title(title)?;
                tree(root, 1, &mut 0)
            }
            Self::Code {
                title,
                language,
                text: code,
            } => {
                optional_title(title)?;
                if !valid_language(language) {
                    return Err(DocumentError::new("documentInvalidText", "code language"));
                }
                text(code, MAX_CODE_BYTES, "code text")
            }
            Self::Badges { items } => {
                limit(items.len(), MAX_BADGES, "badges")?;
                items
                    .iter()
                    .try_for_each(|badge| label(&badge.label, "badge"))
            }
            Self::Warnings { items } => {
                limit(items.len(), MAX_WARNINGS, "warnings")?;
                items.iter().try_for_each(|warning| {
                    if warning.is_empty() {
                        Err(DocumentError::new("documentInvalidText", "warning"))
                    } else {
                        text(warning, MAX_TEXT_BYTES, "warning")
                    }
                })
            }
            Self::Rows {
                title,
                operation,
                columns_hint,
            } => {
                optional_title(title)?;
                operation.validate()?;
                columns_hint.as_deref().map_or(Ok(()), |columns| {
                    table_columns(columns, MAX_COLUMNS_HINT, "rows columns hint")
                })
            }
            Self::Custom { kind, payload } => {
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
                Ok(())
            }
        }
    }
}

impl Page {
    pub fn validate(&self) -> Checked {
        identifier(&self.id, "page id")?;
        label(&self.title, "page title")?;
        limit(self.breadcrumbs.len(), MAX_BREADCRUMBS, "breadcrumbs")?;
        self.breadcrumbs
            .iter()
            .try_for_each(|crumb| label(crumb, "breadcrumb"))?;
        limit(self.blocks.len(), MAX_PAGE_BLOCKS, "page blocks")?;
        if let Some(load) = &self.load {
            load.validate()?;
            if !self.blocks.is_empty() {
                return Err(DocumentError::new("documentDeferredPage", &self.id));
            }
        }
        self.blocks.iter().try_for_each(Block::validate)
    }
}

fn outline(
    node: &OutlineNode,
    depth: usize,
    ids: &mut BTreeSet<String>,
    pages: &BTreeSet<&str>,
) -> Checked {
    limit(ids.len() + 1, MAX_OUTLINE_NODES, "outline nodes")?;
    limit(depth, MAX_OUTLINE_DEPTH, "outline depth")?;
    identifier(&node.id, "outline id")?;
    label(&node.label, "outline label")?;
    if !ids.insert(node.id.clone()) {
        return Err(DocumentError::new("documentDuplicateOutline", &node.id));
    }
    if let Some(page_id) = &node.page_id
        && !pages.contains(page_id.as_str())
    {
        return Err(DocumentError::new("documentUnknownPage", page_id));
    }
    if let Some(count) = node.count {
        exact_integer(count, "outline count")?;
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
        let mut outline_ids = BTreeSet::new();
        self.outline
            .iter()
            .try_for_each(|node| outline(node, 1, &mut outline_ids, &page_ids))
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
            .try_for_each(|warning| text(warning, MAX_TEXT_BYTES, "overview warning"))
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
        for column in &self.columns {
            label(&column.name, "rows column")?;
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

    fn overview_page() -> Page {
        Page {
            id: "overview".into(),
            title: "Overview".into(),
            breadcrumbs: Vec::new(),
            blocks: vec![
                Block::KeyValues {
                    title: Some("Source".into()),
                    rows: vec![
                        KeyValueRow {
                            label: "Path".into(),
                            value: Value::path("/tmp/a.csv"),
                        },
                        KeyValueRow {
                            label: "Size".into(),
                            value: Value::bytes(47),
                        },
                    ],
                },
                Block::Badges {
                    items: vec![Badge {
                        label: "csv-standard-v1".into(),
                        tone: BadgeTone::Info,
                    }],
                },
            ],
            load: None,
        }
    }

    fn deferred_page() -> Page {
        Page {
            id: "schema".into(),
            title: "Schema".into(),
            breadcrumbs: vec!["Schema".into()],
            blocks: Vec::new(),
            load: Some(OperationRef::new("csv.schema")),
        }
    }

    fn document() -> InspectionDocumentV1 {
        InspectionDocumentV1::new(
            "a.csv",
            vec![
                OutlineNode {
                    id: "overview".into(),
                    label: "Overview".into(),
                    page_id: Some("overview".into()),
                    count: None,
                    children: Vec::new(),
                },
                OutlineNode {
                    id: "schema".into(),
                    label: "Schema".into(),
                    page_id: Some("schema".into()),
                    count: Some(3),
                    children: Vec::new(),
                },
            ],
            vec![overview_page(), deferred_page()],
        )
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
                items: vec!["w".into()]
            };
            MAX_PAGE_BLOCKS + 1
        ];
        assert_eq!(blocks.validate().unwrap_err().code, "documentLimitExceeded");

        let column = TableColumn {
            id: "n".into(),
            label: "n".into(),
            kind: ValueKind::Number,
        };
        let table = |rows: usize| Block::Table {
            title: None,
            columns: vec![column.clone()],
            rows: vec![vec![Value::count(1)]; rows],
            total: None,
            more: None,
        };
        table(MAX_TABLE_ROWS).validate().unwrap();
        assert_eq!(
            table(MAX_TABLE_ROWS + 1).validate().unwrap_err().code,
            "documentLimitExceeded"
        );

        let mut outline = document();
        outline.outline = (0..=MAX_OUTLINE_NODES)
            .map(|index| OutlineNode {
                id: format!("n{index}"),
                label: "n".into(),
                page_id: None,
                count: None,
                children: Vec::new(),
            })
            .collect();
        assert_eq!(
            outline.validate().unwrap_err().code,
            "documentLimitExceeded"
        );

        let code = |bytes: usize| Block::Code {
            title: None,
            language: "json".into(),
            text: "x".repeat(bytes),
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
                value: None,
                children: Vec::new(),
            },
            |child, _| TreeNode {
                label: "node".into(),
                value: None,
                children: vec![child],
            },
        );
        assert_eq!(
            Block::Tree {
                title: None,
                root: deep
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
        }];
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
            title: None,
            columns: vec![TableColumn {
                id: "n".into(),
                label: "n".into(),
                kind: ValueKind::Number,
            }],
            rows: vec![vec![Value::text("one")], vec![Value::absent("empty")]],
            total: Some(2),
            more: None,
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
    fn envelopes_check_their_versions_and_deferred_pages() {
        let overview = DocumentOverviewV1 {
            session_id: "session-1".into(),
            source_name: "a.csv".into(),
            source_path: "/tmp/a.csv".into(),
            source_revision: "rev·1".into(),
            file_size: 47,
            modified_at: "2026-09-27T00:00:00.000Z".into(),
            warnings: Vec::new(),
        };
        let open = OpenDocumentResultV1::new(overview.clone(), document());
        open.validate().unwrap();
        let wire = serde_json::to_value(&open).unwrap();
        assert_eq!(wire["schemaVersion"], OPEN_DOCUMENT_SCHEMA_V1);
        assert_eq!(wire["overview"]["sourceRevision"], "rev·1");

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

    #[test]
    fn a_rows_header_agrees_with_its_window() {
        let header = DocumentRowsHeaderV1 {
            schema_version: DOCUMENT_ROWS_SCHEMA_V1.into(),
            offset: 0,
            limit: 50,
            total: Some(2),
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
            warnings: Vec::new(),
        };
        header.validate().unwrap();
        let wire = serde_json::to_value(&header).unwrap();
        assert_eq!(wire["columns"][0]["type"], "Int64");
        assert_eq!(wire["columns"][0]["typeFamily"], "number");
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
    fn the_schemas_are_generated_from_the_same_types() {
        let schema = schemars::schema_for!(OpenDocumentResultV1);
        let wire = serde_json::to_value(&schema).unwrap();
        let text = wire.to_string();
        for name in ["InspectionDocumentV1", "Block", "Value", "OperationRef"] {
            assert!(text.contains(name), "{name} is described");
        }
        assert!(text.contains("keyValues") && text.contains("columnsHint"));
    }
}
