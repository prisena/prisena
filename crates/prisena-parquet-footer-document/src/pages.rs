//! The footer's five pages in the Parquet plugin's page grammar: figures, one
//! picture, details, listings (ADR-0177, ADR-0233).
//!
//! Every String and Vec is made through the model, at the size it paid, and
//! no Vec grows past the capacity it was made with: [`push`] refuses instead.
//! Rankings, medians and sums run over fixed stack arrays, so a page costs
//! the same requests however its footer is ordered.

use crate::model::formatted_len;
use crate::{
    CELL, FooterPage, MAX_COLUMNS, MAX_ROW_GROUPS, MAX_SCHEMA_DEPTH, MAX_SCHEMA_NODES, Model,
    Navigator, Payer, WINDOW,
};
use parquet::basic::{ConvertedType, LogicalType, Type as PhysicalType};
use prisena_model::DataTypeFamily;
use prisena_model::document::{
    Block, BlockProvenance, BlockTool, Breadcrumb, DetailPart, KeyValueRow, KeyValuesLayout,
    LinkTarget, MAX_LABEL_BYTES, MAX_PAGE_TAGS, Page, TableColumn, TypeLayer, Value, ValueKind,
};
use prisena_model::storage_mark::{codec_token, compression_codec_mark, value_encoding_mark};
use prisena_parquet_admission::physical::{
    FooterColumn, FooterEvidence, FooterRowGroup, FooterSchemaNode,
};
use std::fmt;

/// Parts a ranked picture draws one by one before one bar for the rest.
pub(crate) const BARS: usize = 15;
/// The widest listing: a Row Group's Column Chunks.
pub(crate) const TABLE_COLUMNS: usize = 8;
/// The most cards one page holds.
pub(crate) const BLOCKS: usize = 6;
/// A picture of more parts than this is drawn as a series rather than bars.
const BAR_PARTS: usize = 16;
/// The validator's scratch for one table: its column ids in one BTree leaf,
/// eleven borrowed ids and the node's header.
pub(crate) const TABLE_VALIDATION: usize = 64 + 11 * size_of::<&str>();

const OMITTED: &str = "Longer than 512 bytes or holding control characters";
const NOT_DECLARED: &str = "not declared";
const NOT_CAPTURED: &str = "Statistics are not captured";
const NOTHING_STORED: &str = "nothing stored";
const NEGATIVE: &str = "negative declaration";
const EMPTY: &str = "empty";
const NO_ANNOTATION: &str = "no annotation";
const GROUP: &str = "group";

const DATA_FILE: &str = "tableDataFile";
const SCHEMA: &str = "schema";
const ROW_GROUP: &str = "rowGroup";
const COLUMN_CHUNK: &str = "columnChunk";
const RESULTS: &str = "results";

const SCHEMA_KIND: &str = "Physical schema";
/// Page kinds read as Parquet's do, in sentence case; titles, crumbs and
/// card titles keep the format's capitals, as Parquet's pages do.
const ROW_GROUPS_KIND: &str = "Row groups";
const ROW_GROUP_KIND: &str = "Row group";
const COLUMN_CHUNK_KIND: &str = "Column chunk";
const ROW_GROUPS_TITLE: &str = "Row Groups";
const ROW_GROUP_TITLE: &str = "Row Group";
const COLUMN_CHUNK_TITLE: &str = "Column Chunk";

/// What a consumer says about the member whose footer this is.
pub struct Subject<'a> {
    /// The member's name as its table declares it, such as its path. Its last
    /// segment titles the data file page when it is a valid label.
    pub name: &'a str,
    /// The data file page's kind, such as `Data file` or `Position delete
    /// file`. It is a label, and titles the page when the name cannot.
    pub kind: &'a str,
    /// Source bytes this page's read returned: footer metadata, then data.
    pub read: [u64; 2],
}

/// Build `page` from `footer`, paying every request from `model`. A footer
/// past the builder's bounds, or a page it does not have, is refused before
/// any request is made.
pub fn build<P: Payer, N: Navigator<P>>(
    model: &mut Model<'_, P>,
    navigator: &N,
    footer: FooterEvidence<'_>,
    subject: &Subject<'_>,
    page: FooterPage,
) -> Result<Page, P::Error> {
    let groups = footer.row_group_count();
    if groups > MAX_ROW_GROUPS {
        return Err(model.payer().refused("footer-row-groups"));
    }
    for index in 0..groups {
        let group = footer
            .row_group(index)
            .ok_or_else(|| model.payer().refused("footer-row-group"))?;
        if group.column_count() > MAX_COLUMNS {
            return Err(model.payer().refused("footer-columns"));
        }
    }
    let mut builder = Builder {
        m: model,
        n: navigator,
        footer,
        subject,
    };
    match page {
        FooterPage::File => builder.file(),
        FooterPage::Schema { offset } => builder.schema(offset as usize),
        FooterPage::RowGroups { offset } => builder.row_groups(offset as usize),
        FooterPage::RowGroup { row_group, offset } => {
            builder.row_group(row_group as usize, offset as usize)
        }
        FooterPage::ColumnChunk { row_group, column } => {
            builder.column_chunk(row_group as usize, column as usize)
        }
    }
}

/// Text a cell may hold: bounded, and no control character beyond line
/// breaks and tabs.
fn clean(text: &str) -> bool {
    text.len() <= CELL
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

fn is_label(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_LABEL_BYTES && !text.chars().any(char::is_control)
}

fn nonnegative(value: i64) -> Option<u64> {
    u64::try_from(value).ok()
}

/// Stored bytes over the bytes they decode to, rounded to hundredths.
fn ratio_of(uncompressed: u64, compressed: u64) -> Option<f64> {
    (compressed > 0).then(|| (uncompressed as f64 / compressed as f64 * 100.0).round() / 100.0)
}

/// A column's path components, joined by dots as the Parquet pages name it.
struct Dotted<'a>(&'a [String]);
impl fmt::Display for Dotted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, part) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(".")?;
            }
            f.write_str(part)?;
        }
        Ok(())
    }
}

fn physical_family(physical: PhysicalType) -> DataTypeFamily {
    match physical {
        PhysicalType::BOOLEAN => DataTypeFamily::Boolean,
        PhysicalType::INT32 | PhysicalType::INT64 | PhysicalType::FLOAT | PhysicalType::DOUBLE => {
            DataTypeFamily::Number
        }
        // The legacy nanosecond timestamp.
        PhysicalType::INT96 => DataTypeFamily::Temporal,
        PhysicalType::BYTE_ARRAY | PhysicalType::FIXED_LEN_BYTE_ARRAY => DataTypeFamily::Binary,
    }
}

fn logical_family(logical: &LogicalType) -> DataTypeFamily {
    match logical {
        LogicalType::String | LogicalType::Enum | LogicalType::Json | LogicalType::Uuid => {
            DataTypeFamily::Text
        }
        LogicalType::Integer { .. } | LogicalType::Decimal { .. } | LogicalType::Float16 => {
            DataTypeFamily::Number
        }
        LogicalType::Date | LogicalType::Time { .. } | LogicalType::Timestamp { .. } => {
            DataTypeFamily::Temporal
        }
        LogicalType::List | LogicalType::Map => DataTypeFamily::Nested,
        LogicalType::Bson => DataTypeFamily::Binary,
        _ => DataTypeFamily::Other,
    }
}

fn converted_family(converted: ConvertedType) -> DataTypeFamily {
    match converted {
        ConvertedType::UTF8 | ConvertedType::ENUM | ConvertedType::JSON => DataTypeFamily::Text,
        ConvertedType::DECIMAL
        | ConvertedType::UINT_8
        | ConvertedType::UINT_16
        | ConvertedType::UINT_32
        | ConvertedType::UINT_64
        | ConvertedType::INT_8
        | ConvertedType::INT_16
        | ConvertedType::INT_32
        | ConvertedType::INT_64 => DataTypeFamily::Number,
        ConvertedType::DATE
        | ConvertedType::TIME_MILLIS
        | ConvertedType::TIME_MICROS
        | ConvertedType::TIMESTAMP_MILLIS
        | ConvertedType::TIMESTAMP_MICROS
        | ConvertedType::INTERVAL => DataTypeFamily::Temporal,
        ConvertedType::LIST | ConvertedType::MAP | ConvertedType::MAP_KEY_VALUE => {
            DataTypeFamily::Nested
        }
        ConvertedType::BSON => DataTypeFamily::Binary,
        ConvertedType::NONE => DataTypeFamily::Other,
    }
}

/// The physical schema's figures, counted in one walk.
#[derive(Clone, Copy, Default)]
struct SchemaShape {
    /// Nodes below the message root.
    nodes: usize,
    leaves: usize,
    groups: usize,
    depth: usize,
}

/// Why a schema walk stopped: the footer is past the builder's bounds, or
/// the consumer's checkpoint would not go on.
enum Stop<E> {
    Refused(&'static str),
    Checkpoint(E),
}

/// Walk the nodes below `node` depth first, numbering them from zero, and
/// keep the window starting at `offset` in `window`.
fn walk<'f, E>(
    node: FooterSchemaNode<'f>,
    depth: usize,
    offset: usize,
    shape: &mut SchemaShape,
    window: &mut [Option<(FooterSchemaNode<'f>, usize)>; WINDOW],
    checkpoint: &mut impl FnMut() -> Result<(), E>,
) -> Result<(), Stop<E>> {
    for index in 0..node.child_count() {
        checkpoint().map_err(Stop::Checkpoint)?;
        let child = node.child(index).ok_or(Stop::Refused("footer-schema"))?;
        let ordinal = shape.nodes;
        shape.nodes += 1;
        if shape.nodes > MAX_SCHEMA_NODES || depth + 1 > MAX_SCHEMA_DEPTH {
            return Err(Stop::Refused("footer-schema"));
        }
        shape.depth = shape.depth.max(depth + 1);
        if child.child_count() == 0 && child.physical_type().is_some() {
            shape.leaves += 1;
        } else {
            shape.groups += 1;
        }
        if let Some(slot) = ordinal
            .checked_sub(offset)
            .and_then(|at| window.get_mut(at))
        {
            *slot = Some((child, depth + 1));
        }
        walk(child, depth + 1, offset, shape, window, checkpoint)?;
    }
    Ok(())
}

/// The largest `BARS` parts by stored bytes, ties to the earlier part, and
/// the sums of every other part.
#[derive(Clone, Copy)]
struct Ranked {
    top: [(u64, u64, usize); BARS],
    len: usize,
    rest: (u64, u64, usize),
}

impl Ranked {
    fn new() -> Self {
        Self {
            top: [(0, 0, 0); BARS],
            len: 0,
            rest: (0, 0, 0),
        }
    }

    fn offer(&mut self, compressed: u64, uncompressed: u64, index: usize) {
        let mut entry = (compressed, uncompressed, index);
        // Keep the top in descending order; an equal part stays behind the
        // earlier one, and what falls off the end joins the rest.
        for slot in 0..self.len {
            if entry.0 > self.top[slot].0 {
                std::mem::swap(&mut entry, &mut self.top[slot]);
            }
        }
        if self.len < BARS {
            self.top[self.len] = entry;
            self.len += 1;
        } else {
            self.rest.0 = self.rest.0.saturating_add(entry.0);
            self.rest.1 = self.rest.1.saturating_add(entry.1);
            self.rest.2 += 1;
        }
    }
}

/// A crumb's label: fixed copy, or a label the page already paid for.
enum Crumb {
    Fixed(&'static str),
    Made(String),
}

/// Push within the capacity a Vec was made with, never past it.
fn push<T, E>(items: &mut Vec<T>, item: T, refused: impl FnOnce() -> E) -> Result<(), E> {
    if items.len() == items.capacity() {
        return Err(refused());
    }
    items.push(item);
    Ok(())
}

/// One table column: its id, label, kind and the level it belongs to.
struct Column {
    id: &'static str,
    label: &'static str,
    kind: ValueKind,
    level: Option<&'static str>,
}

const fn column(id: &'static str, label: &'static str, kind: ValueKind) -> Column {
    Column {
        id,
        label,
        kind,
        level: None,
    }
}

const SCHEMA_COLUMNS: [Column; 6] = [
    column("name", "Field", ValueKind::Text),
    column("depth", "Depth", ValueKind::Number),
    column("physical", "Physical type", ValueKind::Type),
    column("repetition", "Repetition", ValueKind::Text),
    column("fieldId", "Field ID", ValueKind::Number),
    column("annotation", "Annotation", ValueKind::Type),
];

const ROW_GROUP_COLUMNS: [Column; 7] = [
    Column {
        id: "rowGroup",
        label: "Row Group",
        kind: ValueKind::Link,
        level: Some(ROW_GROUP),
    },
    column("rows", "Rows", ValueKind::Number),
    column("compressed", "Compressed", ValueKind::Bytes),
    column("uncompressed", "Uncompressed", ValueKind::Bytes),
    column("ratio", "Ratio", ValueKind::CompressionRatio),
    column("offset", "File offset", ValueKind::Bytes),
    column("ordinal", "Declared ordinal", ValueKind::Number),
];

const CHUNK_COLUMNS: [Column; TABLE_COLUMNS] = [
    Column {
        id: "column",
        label: "Column",
        kind: ValueKind::Link,
        level: Some(COLUMN_CHUNK),
    },
    column("physical", "Physical type", ValueKind::Type),
    column("codec", "Codec", ValueKind::Text),
    column("values", "Values", ValueKind::Number),
    column("compressed", "Compressed", ValueKind::Bytes),
    column("uncompressed", "Uncompressed", ValueKind::Bytes),
    column("ratio", "Ratio", ValueKind::CompressionRatio),
    column("dataOffset", "Data offset", ValueKind::Bytes),
];

struct Builder<'b, 'p, 'f, 's, P: Payer, N> {
    m: &'b mut Model<'p, P>,
    n: &'b N,
    footer: FooterEvidence<'f>,
    subject: &'s Subject<'s>,
}

impl<'f, P: Payer, N: Navigator<P>> Builder<'_, '_, 'f, '_, P, N> {
    fn refused(&self, subject: &'static str) -> P::Error {
        self.m.payer().refused(subject)
    }

    fn checkpoint(&self) -> Result<(), P::Error> {
        self.m.payer().checkpoint()
    }

    /// The schema's shape, and the window of its nodes starting at `offset`.
    #[allow(clippy::type_complexity)]
    fn walk_schema(
        &self,
        offset: usize,
    ) -> Result<(SchemaShape, [Option<(FooterSchemaNode<'f>, usize)>; WINDOW]), P::Error> {
        let mut shape = SchemaShape::default();
        let mut window = [None; WINDOW];
        let payer = self.m.payer();
        walk(
            self.footer.schema(),
            0,
            offset,
            &mut shape,
            &mut window,
            &mut || payer.checkpoint(),
        )
        .map_err(|stop| match stop {
            Stop::Refused(subject) => self.refused(subject),
            Stop::Checkpoint(error) => error,
        })?;
        Ok((shape, window))
    }

    fn push<T>(&self, items: &mut Vec<T>, item: T) -> Result<(), P::Error> {
        push(items, item, || self.refused("footer-capacity"))
    }

    fn text(&mut self, text: &str) -> Result<String, P::Error> {
        self.m.text(text)
    }

    fn key(&mut self, label: &str, value: Value) -> Result<KeyValueRow, P::Error> {
        Ok(KeyValueRow::new(self.m.text(label)?, value))
    }

    fn absent(&mut self, reason: &str) -> Result<Value, P::Error> {
        Ok(Value::absent(self.m.text(reason)?))
    }

    fn count(&mut self, value: i64) -> Result<Value, P::Error> {
        match nonnegative(value) {
            Some(value) => Ok(Value::count(value)),
            None => self.absent(NEGATIVE),
        }
    }

    fn bytes(&mut self, value: i64) -> Result<Value, P::Error> {
        match nonnegative(value) {
            Some(value) => Ok(Value::bytes(value)),
            None => self.absent(NEGATIVE),
        }
    }

    fn ratio(&mut self, uncompressed: u64, compressed: u64) -> Result<Value, P::Error> {
        match ratio_of(uncompressed, compressed) {
            Some(ratio) => Ok(Value::compression_ratio(ratio)),
            None => self.absent(NOTHING_STORED),
        }
    }

    /// Source text as a cell, or Absent when it is empty, too long or holds
    /// a control character.
    fn cell(&mut self, text: &str) -> Result<Value, P::Error> {
        if text.is_empty() {
            self.absent(EMPTY)
        } else if clean(text) {
            Ok(Value::text(self.m.text(text)?))
        } else {
            self.absent(OMITTED)
        }
    }

    /// A declaration's Debug name as a cell, counted before it is made.
    fn debug(&mut self, value: &dyn fmt::Debug) -> Result<Value, P::Error> {
        match formatted_len(format_args!("{value:?}")) {
            Some(0) => self.absent(EMPTY),
            Some(len) if len <= CELL => Ok(Value::text(self.m.format(format_args!("{value:?}"))?)),
            _ => self.absent(OMITTED),
        }
    }

    /// A codec's or encoding's Debug name beside its storage mark, as
    /// Parquet's pages draw them; the mark names the token before any
    /// parameters (`ZSTD` of `ZSTD(ZstdLevel(1))`), and an absent name keeps
    /// its reason.
    fn marked(
        &mut self,
        value: &dyn fmt::Debug,
        mark: fn(&str) -> &'static str,
    ) -> Result<Value, P::Error> {
        Ok(match self.debug(value)? {
            Value::Text { value, mark: None } => {
                let mark = self.text(mark(codec_token(&value)))?;
                Value::Text {
                    value,
                    mark: Some(mark),
                }
            }
            other => other,
        })
    }

    /// A type's Debug name with its family's mark, or as plain text when it
    /// is too long for a label.
    fn data_type(
        &mut self,
        value: &dyn fmt::Debug,
        family: DataTypeFamily,
        layer: TypeLayer,
    ) -> Result<Value, P::Error> {
        match formatted_len(format_args!("{value:?}")) {
            Some(len) if (1..=MAX_LABEL_BYTES).contains(&len) => Ok(Value::data_type(
                self.m.format(format_args!("{value:?}"))?,
                family,
                layer,
            )),
            _ => self.absent(OMITTED),
        }
    }

    fn physical_type(&mut self, physical: PhysicalType) -> Result<Value, P::Error> {
        self.data_type(&physical, physical_family(physical), TypeLayer::Physical)
    }

    /// A schema node's annotation: its logical type, else its legacy
    /// converted type.
    fn annotation(&mut self, node: FooterSchemaNode<'_>) -> Result<Value, P::Error> {
        if let Some(logical) = node.logical_type() {
            return self.data_type(logical, logical_family(logical), TypeLayer::Logical);
        }
        match node.converted_type() {
            ConvertedType::NONE => self.absent(NO_ANNOTATION),
            converted => {
                self.data_type(&converted, converted_family(converted), TypeLayer::Logical)
            }
        }
    }

    /// The member's name for titles and trails: its last path segment, else
    /// the page kind the consumer named.
    fn subject_label(&mut self) -> Result<String, P::Error> {
        let name = self.subject.name;
        let last = name.rsplit('/').next().unwrap_or(name);
        if is_label(last) {
            self.m.text(last)
        } else if is_label(self.subject.kind) {
            self.m.text(self.subject.kind)
        } else {
            Err(self.refused("footer-subject"))
        }
    }

    /// A column's dotted path as a label, else its position.
    fn path_label(&mut self, parts: &[String], column: usize) -> Result<String, P::Error> {
        let len = formatted_len(format_args!("{}", Dotted(parts)));
        let usable = parts.iter().all(|part| !part.chars().any(char::is_control));
        if usable && len.is_some_and(|len| (1..=MAX_LABEL_BYTES).contains(&len)) {
            self.m.format(format_args!("{}", Dotted(parts)))
        } else {
            self.m.format(format_args!("Column Chunk #{column}"))
        }
    }

    /// A column's dotted path as a cell.
    fn path_cell(&mut self, parts: &[String]) -> Result<Value, P::Error> {
        let len = formatted_len(format_args!("{}", Dotted(parts)));
        let usable = parts.iter().all(|part| clean(part));
        match len {
            Some(len) if usable && (1..=CELL).contains(&len) => Ok(Value::text(
                self.m.format(format_args!("{}", Dotted(parts)))?,
            )),
            Some(0) => self.absent(EMPTY),
            _ => self.absent(OMITTED),
        }
    }

    fn group(&self, index: usize) -> Result<FooterRowGroup<'f>, P::Error> {
        self.footer
            .row_group(index)
            .ok_or_else(|| self.refused("footer-row-group"))
    }

    fn chunk(&self, group: FooterRowGroup<'f>, index: usize) -> Result<FooterColumn<'f>, P::Error> {
        group
            .column(index)
            .ok_or_else(|| self.refused("footer-column"))
    }

    /// A window's first record must sit on the window grid, within the
    /// records it pages through.
    fn window(&self, offset: usize, total: usize) -> Result<(), P::Error> {
        if !offset.is_multiple_of(WINDOW) || (offset != 0 && offset >= total) {
            Err(self.refused("footer-window"))
        } else {
            Ok(())
        }
    }

    fn target(
        &mut self,
        page: FooterPage,
        title: &str,
        kind: &str,
        icon: &str,
    ) -> Result<LinkTarget, P::Error> {
        self.n.target(self.m, page, title, kind, icon)
    }

    /// A link to `page`, labelled and drawn as it.
    fn link(
        &mut self,
        page: FooterPage,
        label: &str,
        kind: &str,
        icon: &str,
    ) -> Result<Value, P::Error> {
        let target = self.target(page, label, kind, icon)?;
        Ok(Value::icon_link(
            self.m.text(label)?,
            target,
            self.m.text(icon)?,
        ))
    }

    /// A count that opens `page`: a fact links by its value.
    fn counted_link(
        &mut self,
        count: usize,
        page: FooterPage,
        title: &str,
        kind: &str,
        icon: &str,
    ) -> Result<Value, P::Error> {
        let target = self.target(page, title, kind, icon)?;
        Ok(Value::link(self.m.format(format_args!("{count}"))?, target))
    }

    fn crumb(&mut self, label: String, icon: &str) -> Result<Breadcrumb, P::Error> {
        Ok(Breadcrumb::with_icon(label, self.m.text(icon)?))
    }

    fn key_values(
        &mut self,
        title: &str,
        icon: &str,
        rows: Vec<KeyValueRow>,
        layout: Option<KeyValuesLayout>,
    ) -> Result<Block, P::Error> {
        Ok(Block::KeyValues {
            title: Some(self.m.text(title)?),
            rows,
            layout,
            tool: None,
            icon: Some(self.m.text(icon)?),
            tone: None,
            provenance: None,
        })
    }

    fn table(
        &mut self,
        title: &str,
        icon: &str,
        columns: &[Column],
        rows: Vec<Vec<Value>>,
        offset: usize,
        total: usize,
    ) -> Result<Block, P::Error> {
        // Validating the table collects its column ids; the page pays for that
        // scratch here, beside the table it is for.
        self.m.validation(TABLE_VALIDATION)?;
        let mut made = self.m.vec::<TableColumn>(columns.len())?;
        for column in columns {
            let level = match column.level {
                Some(level) => Some(self.m.text(level)?),
                None => None,
            };
            let made_column = TableColumn {
                id: self.m.text(column.id)?,
                label: self.m.text(column.label)?,
                kind: column.kind,
                tone: None,
                level,
            };
            self.push(&mut made, made_column)?;
        }
        Ok(Block::Table {
            title: Some(self.m.text(title)?),
            columns: made,
            offset: Some(offset as u64),
            total: Some(total as u64),
            rows,
            more: None,
            previous: None,
            tool: None,
            icon: Some(self.m.text(icon)?),
            tone: None,
            provenance: None,
        })
    }

    /// The page's subject as a figure, stored bytes captioned by the bytes
    /// they decode to and the ratio between them.
    fn compressed_figure(
        &mut self,
        compressed: u64,
        uncompressed: u64,
    ) -> Result<KeyValueRow, P::Error> {
        let ratio = ratio_of(uncompressed, compressed);
        let mut parts = self
            .m
            .vec::<DetailPart>(if ratio.is_some() { 5 } else { 3 })?;
        let of = DetailPart::text(self.text("of ")?);
        self.push(&mut parts, of)?;
        self.push(&mut parts, DetailPart::bytes(uncompressed))?;
        let tail = DetailPart::text(self.text(" uncompressed")?);
        self.push(&mut parts, tail)?;
        if let Some(ratio) = ratio {
            let dot = DetailPart::text(self.text(" · ")?);
            self.push(&mut parts, dot)?;
            self.push(&mut parts, DetailPart::compression_ratio(ratio))?;
        }
        Ok(self
            .key("Compressed", Value::bytes(compressed))?
            .with_icon(self.text(DATA_FILE)?)
            .with_detail_parts(parts))
    }

    /// One part of a picture: its stored bytes of the bytes they decode to,
    /// captioned by its rows and its ratio, opening its page when it has one.
    fn bar(
        &mut self,
        label: String,
        (compressed, uncompressed): (u64, u64),
        rows: Option<u64>,
        icon: &str,
        opens: Option<(FooterPage, &str)>,
    ) -> Result<KeyValueRow, P::Error> {
        let ratio = ratio_of(uncompressed, compressed);
        let count = rows.map_or(0, |_| 2) + ratio.map_or(0, |_| 1 + usize::from(rows.is_some()));
        let mut parts = self.m.vec::<DetailPart>(count)?;
        if let Some(rows) = rows {
            self.push(&mut parts, DetailPart::number(rows as f64))?;
            let noun = DetailPart::text(self.text(" rows")?);
            self.push(&mut parts, noun)?;
        }
        if let Some(ratio) = ratio {
            if rows.is_some() {
                let dot = DetailPart::text(self.text(" · ")?);
                self.push(&mut parts, dot)?;
            }
            self.push(&mut parts, DetailPart::compression_ratio(ratio))?;
        }
        let target = match opens {
            Some((page, kind)) => Some(self.target(page, &label, kind, icon)?),
            None => None,
        };
        let mut row = KeyValueRow::new(label, Value::bytes_of(compressed, uncompressed))
            .with_icon(self.text(icon)?)
            .with_detail_parts(parts);
        if let Some(target) = target {
            row = row.with_link(target);
        }
        Ok(row)
    }

    /// The ranked parts as a picture, the rest as one bar after them.
    fn ranked_picture(
        &mut self,
        title: &str,
        ranked: &Ranked,
        mut part: impl FnMut(
            &mut Self,
            usize,
        ) -> Result<(String, Option<(FooterPage, &'static str)>), P::Error>,
        others: &str,
    ) -> Result<Option<Block>, P::Error> {
        if ranked.len == 0 {
            return Ok(None);
        }
        let mut rows = self
            .m
            .vec::<KeyValueRow>(ranked.len + usize::from(ranked.rest.2 > 0))?;
        for &(compressed, uncompressed, index) in &ranked.top[..ranked.len] {
            let (label, opens) = part(&mut *self, index)?;
            let bar = self.bar(label, (compressed, uncompressed), None, COLUMN_CHUNK, opens)?;
            self.push(&mut rows, bar)?;
        }
        if ranked.rest.2 > 0 {
            let label = self.m.format(format_args!("{} {others}", ranked.rest.2))?;
            let bar = self.bar(
                label,
                (ranked.rest.0, ranked.rest.1),
                None,
                COLUMN_CHUNK,
                None,
            )?;
            self.push(&mut rows, bar)?;
        }
        Ok(Some(self.key_values(
            title,
            COLUMN_CHUNK,
            rows,
            Some(KeyValuesLayout::Bars),
        )?))
    }

    /// What this page's read returned, as an observation of the read. The
    /// Properties Tool states it beside the page's declarations, so the page
    /// itself reads figures, picture, then listing.
    fn reads(&mut self) -> Result<Block, P::Error> {
        let [metadata, data] = self.subject.read;
        let mut rows = self.m.vec::<KeyValueRow>(2)?;
        let row = self.key("Metadata bytes read", Value::bytes(metadata))?;
        self.push(&mut rows, row)?;
        let row = self.key("Data bytes read", Value::bytes(data))?;
        self.push(&mut rows, row)?;
        Ok(self
            .key_values("Source reads", DATA_FILE, rows, None)?
            .with_tool(BlockTool::Properties)
            .with_provenance(BlockProvenance::ObservedRead))
    }

    /// The trail from the data file down to this page.
    fn trail<const K: usize>(
        &mut self,
        below: [(Crumb, &'static str); K],
    ) -> Result<Vec<Breadcrumb>, P::Error> {
        let mut crumbs = self.m.vec::<Breadcrumb>(1 + K)?;
        let subject = self.subject_label()?;
        let first = self.crumb(subject, DATA_FILE)?;
        self.push(&mut crumbs, first)?;
        for (label, icon) in below {
            let label = match label {
                Crumb::Fixed(label) => self.text(label)?,
                Crumb::Made(label) => label,
            };
            let crumb = self.crumb(label, icon)?;
            self.push(&mut crumbs, crumb)?;
        }
        Ok(crumbs)
    }

    #[allow(clippy::too_many_arguments)]
    fn finish(
        &mut self,
        page: FooterPage,
        title: String,
        kind: &str,
        icon: &str,
        breadcrumbs: Vec<Breadcrumb>,
        actions: Vec<Value>,
        blocks: Vec<Block>,
    ) -> Result<Page, P::Error> {
        Ok(Page {
            id: self.n.page_id(self.m, page)?,
            title,
            kind: Some(self.m.text(kind)?),
            icon: Some(self.m.text(icon)?),
            breadcrumbs,
            tags: Vec::new(),
            actions,
            blocks,
            load: None,
            detail: None,
        })
    }

    /// The back link to the data file page.
    fn file_link(&mut self) -> Result<Value, P::Error> {
        let label = self.subject_label()?;
        let kind = self.subject.kind;
        let target = self.target(FooterPage::File, &label, kind, DATA_FILE)?;
        Ok(Value::icon_link(label, target, self.text(DATA_FILE)?))
    }

    /// Links to the previous and next windows of a listing.
    fn windows(
        &mut self,
        actions: &mut Vec<Value>,
        offset: usize,
        total: usize,
        at: impl Fn(u32) -> FooterPage,
        kind: &str,
        icon: &str,
    ) -> Result<(), P::Error> {
        if offset >= WINDOW {
            let link = self.link(at((offset - WINDOW) as u32), "Previous window", kind, icon)?;
            self.push(actions, link)?;
        }
        if offset + WINDOW < total {
            let link = self.link(at((offset + WINDOW) as u32), "Next window", kind, icon)?;
            self.push(actions, link)?;
        }
        Ok(())
    }

    fn sums(&self) -> Result<(u64, u64, usize), P::Error> {
        let (mut compressed, mut uncompressed, mut chunks) = (0u64, 0u64, 0usize);
        for index in 0..self.footer.row_group_count() {
            self.checkpoint()?;
            let group = self.group(index)?;
            compressed = compressed
                .saturating_add(nonnegative(group.sum_declared_compressed_bytes()).unwrap_or(0));
            uncompressed = uncompressed
                .saturating_add(nonnegative(group.declared_uncompressed_bytes()).unwrap_or(0));
            chunks += group.column_count();
        }
        Ok((compressed, uncompressed, chunks))
    }

    fn shape(&self) -> Result<SchemaShape, P::Error> {
        Ok(self.walk_schema(usize::MAX)?.0)
    }

    /// The data file: its figures, the bytes each leaf column stores across
    /// its Row Groups, and its footer's declarations.
    fn file(&mut self) -> Result<Page, P::Error> {
        let groups = self.footer.row_group_count();
        let (compressed, uncompressed, chunks) = self.sums()?;
        let shape = self.shape()?;

        let mut figures = self.m.vec::<KeyValueRow>(4)?;
        let rows = self.count(self.footer.declared_rows())?;
        let row = self
            .key("Rows", rows)?
            .with_icon(self.text(RESULTS)?)
            .with_detail(self.text("Declared by the footer")?);
        self.push(&mut figures, row)?;
        let value = self.counted_link(
            groups,
            FooterPage::RowGroups { offset: 0 },
            "Row Groups",
            ROW_GROUPS_KIND,
            ROW_GROUP,
        )?;
        let detail = self.m.format(format_args!("{chunks} Column Chunks"))?;
        let row = self
            .key("Row Groups", value)?
            .with_icon(self.text(ROW_GROUP)?)
            .with_detail(detail);
        self.push(&mut figures, row)?;
        let value = self.counted_link(
            shape.leaves,
            FooterPage::Schema { offset: 0 },
            "Physical schema",
            SCHEMA_KIND,
            SCHEMA,
        )?;
        let detail = self
            .m
            .format(format_args!("of {} schema nodes", shape.nodes))?;
        let row = self
            .key("Leaf columns", value)?
            .with_icon(self.text(SCHEMA)?)
            .with_detail(detail);
        self.push(&mut figures, row)?;
        let row = self.compressed_figure(compressed, uncompressed)?;
        self.push(&mut figures, row)?;
        let kind = self.subject.kind;
        let figures = self.key_values(kind, DATA_FILE, figures, Some(KeyValuesLayout::Metrics))?;

        // Each leaf column's Column Chunks, summed across the Row Groups.
        let mut ranked = Ranked::new();
        let leaves = match groups {
            0 => 0,
            _ => self.group(0)?.column_count(),
        };
        for leaf in 0..leaves {
            self.checkpoint()?;
            let (mut stored, mut decoded) = (0u64, 0u64);
            for index in 0..groups {
                let group = self.group(index)?;
                if let Some(chunk) = group.column(leaf) {
                    stored = stored.saturating_add(
                        nonnegative(chunk.declared_compressed_bytes()).unwrap_or(0),
                    );
                    decoded = decoded.saturating_add(
                        nonnegative(chunk.declared_uncompressed_bytes()).unwrap_or(0),
                    );
                }
            }
            ranked.offer(stored, decoded, leaf);
        }
        let first = match groups {
            0 => None,
            _ => Some(self.group(0)?),
        };
        let picture = self.ranked_picture(
            "Compressed per column",
            &ranked,
            |builder, leaf| {
                let group = first.ok_or_else(|| builder.refused("footer-row-group"))?;
                let chunk = builder.chunk(group, leaf)?;
                Ok((builder.path_label(chunk.path(), leaf)?, None))
            },
            "other columns",
        )?;

        let mut facts = self.m.vec::<KeyValueRow>(5)?;
        let version = self.count(i64::from(self.footer.version()))?;
        let row = self.key("Format version", version)?;
        self.push(&mut facts, row)?;
        let created = match self.footer.created_by() {
            Some(created) => self.cell(created)?,
            None => self.absent(NOT_DECLARED)?,
        };
        let row = self.key("Created by", created)?.lead();
        self.push(&mut facts, row)?;
        let row = self.key("Member length", Value::bytes(self.footer.source_length()))?;
        self.push(&mut facts, row)?;
        let body = self.footer.footer_body_range();
        let mut parts = self.m.vec::<DetailPart>(2)?;
        let at = DetailPart::text(self.text("at offset ")?);
        self.push(&mut parts, at)?;
        self.push(&mut parts, DetailPart::bytes(body.start))?;
        let row = self
            .key("Footer body", Value::bytes(body.end - body.start))?
            .with_detail_parts(parts)
            .trace();
        self.push(&mut facts, row)?;
        let statistics = self.absent(NOT_CAPTURED)?;
        let row = self.key("Statistics", statistics)?;
        self.push(&mut facts, row)?;
        let facts = self
            .key_values("Footer", DATA_FILE, facts, None)?
            .with_tool(BlockTool::Properties);

        let reads = self.reads()?;
        let mut blocks = self.m.vec::<Block>(3 + usize::from(picture.is_some()))?;
        self.push(&mut blocks, figures)?;
        if let Some(picture) = picture {
            self.push(&mut blocks, picture)?;
        }
        self.push(&mut blocks, facts)?;
        self.push(&mut blocks, reads)?;

        let mut actions = self.m.vec::<Value>(MAX_PAGE_TAGS)?;
        self.n.member_links(self.m, MAX_PAGE_TAGS, &mut actions)?;
        let breadcrumbs = self.trail::<0>([])?;
        let title = self.subject_label()?;
        self.finish(
            FooterPage::File,
            title,
            kind,
            DATA_FILE,
            breadcrumbs,
            actions,
            blocks,
        )
    }

    /// A window of the physical schema's nodes, depth first.
    fn schema(&mut self, offset: usize) -> Result<Page, P::Error> {
        let (shape, window) = self.walk_schema(offset)?;
        self.window(offset, shape.nodes)?;
        let shown = window.iter().flatten().count();

        let mut figures = self.m.vec::<KeyValueRow>(4)?;
        for (label, value, icon) in [
            ("Schema nodes", shape.nodes, SCHEMA),
            ("Leaf columns", shape.leaves, COLUMN_CHUNK),
            ("Nested groups", shape.groups, SCHEMA),
            ("Maximum depth", shape.depth, SCHEMA),
        ] {
            let row = self
                .key(label, Value::count(value as u64))?
                .with_icon(self.text(icon)?);
            self.push(&mut figures, row)?;
        }
        let figures =
            self.key_values(SCHEMA_KIND, SCHEMA, figures, Some(KeyValuesLayout::Metrics))?;

        let mut rows = self.m.vec::<Vec<Value>>(shown)?;
        for (node, depth) in window.into_iter().flatten() {
            self.checkpoint()?;
            let mut cells = self.m.vec::<Value>(SCHEMA_COLUMNS.len())?;
            let name = self.cell(node.name())?;
            self.push(&mut cells, name)?;
            self.push(&mut cells, Value::count(depth as u64))?;
            let physical = match node.physical_type() {
                Some(physical) if node.child_count() == 0 => self.physical_type(physical)?,
                _ => self.absent(GROUP)?,
            };
            self.push(&mut cells, physical)?;
            let repetition = match node.repetition() {
                Some(repetition) => self.debug(&repetition)?,
                None => self.absent(NOT_DECLARED)?,
            };
            self.push(&mut cells, repetition)?;
            let id = match node.field_id() {
                Some(id) => self.count(i64::from(id))?,
                None => self.absent(NOT_DECLARED)?,
            };
            self.push(&mut cells, id)?;
            let annotation = self.annotation(node)?;
            self.push(&mut cells, annotation)?;
            self.push(&mut rows, cells)?;
        }
        let table = self.table(
            "Schema nodes",
            SCHEMA,
            &SCHEMA_COLUMNS,
            rows,
            offset,
            shape.nodes,
        )?;

        let reads = self.reads()?;
        let mut blocks = self.m.vec::<Block>(3)?;
        self.push(&mut blocks, figures)?;
        self.push(&mut blocks, table)?;
        self.push(&mut blocks, reads)?;

        let mut actions = self.m.vec::<Value>(MAX_PAGE_TAGS)?;
        let back = self.file_link()?;
        self.push(&mut actions, back)?;
        self.windows(
            &mut actions,
            offset,
            shape.nodes,
            |offset| FooterPage::Schema { offset },
            SCHEMA_KIND,
            SCHEMA,
        )?;
        let breadcrumbs = self.trail([(Crumb::Fixed(SCHEMA_KIND), SCHEMA)])?;
        let title = self.text(SCHEMA_KIND)?;
        self.finish(
            FooterPage::Schema {
                offset: offset as u32,
            },
            title,
            SCHEMA_KIND,
            SCHEMA,
            breadcrumbs,
            actions,
            blocks,
        )
    }

    /// The Row Groups: their figures, the bytes each stores, and a window of
    /// their listing.
    fn row_groups(&mut self, offset: usize) -> Result<Page, P::Error> {
        let total = self.footer.row_group_count();
        self.window(offset, total)?;
        let (compressed, uncompressed, _) = self.sums()?;
        let mut rows_of = [0u64; MAX_ROW_GROUPS];
        let mut stored_of = [0u64; MAX_ROW_GROUPS];
        for index in 0..total {
            self.checkpoint()?;
            let group = self.group(index)?;
            rows_of[index] = nonnegative(group.declared_rows()).unwrap_or(0);
            stored_of[index] = nonnegative(group.sum_declared_compressed_bytes()).unwrap_or(0);
        }

        let mut figures = self.m.vec::<KeyValueRow>(if total == 0 { 2 } else { 4 })?;
        let row = self
            .key("Row Groups", Value::count(total as u64))?
            .with_icon(self.text(ROW_GROUP)?);
        self.push(&mut figures, row)?;
        if total > 0 {
            for (label, values, bytes, icon) in [
                ("Median rows", &mut rows_of, false, RESULTS),
                ("Median compressed", &mut stored_of, true, DATA_FILE),
            ] {
                let sorted = &mut values[..total];
                sorted.sort_unstable();
                let median = if total % 2 == 1 {
                    sorted[total / 2] as f64
                } else {
                    (sorted[total / 2 - 1] as f64 + sorted[total / 2] as f64) / 2.0
                };
                let (least, most) = (sorted[0], sorted[total - 1]);
                let mut parts = self.m.vec::<DetailPart>(3)?;
                let (low, high) = if bytes {
                    (DetailPart::bytes(least), DetailPart::bytes(most))
                } else {
                    (
                        DetailPart::number(least as f64),
                        DetailPart::number(most as f64),
                    )
                };
                self.push(&mut parts, low)?;
                let dash = DetailPart::text(self.text("–")?);
                self.push(&mut parts, dash)?;
                self.push(&mut parts, high)?;
                let value = if bytes {
                    Value::bytes(median.round() as u64)
                } else {
                    Value::number(median)
                };
                let row = self
                    .key(label, value)?
                    .with_icon(self.text(icon)?)
                    .with_detail_parts(parts);
                self.push(&mut figures, row)?;
            }
        }
        let row = self.compressed_figure(compressed, uncompressed)?;
        self.push(&mut figures, row)?;
        let figures = self.key_values(
            ROW_GROUPS_TITLE,
            ROW_GROUP,
            figures,
            Some(KeyValuesLayout::Metrics),
        )?;

        let picture = if total == 0 {
            None
        } else {
            let mut bars = self.m.vec::<KeyValueRow>(total)?;
            for index in 0..total {
                self.checkpoint()?;
                let group = self.group(index)?;
                let label = self.m.format(format_args!("Row Group #{index}"))?;
                let bar = self.bar(
                    label,
                    (
                        stored_of_index(group),
                        nonnegative(group.declared_uncompressed_bytes()).unwrap_or(0),
                    ),
                    nonnegative(group.declared_rows()),
                    ROW_GROUP,
                    Some((
                        FooterPage::RowGroup {
                            row_group: index as u32,
                            offset: 0,
                        },
                        ROW_GROUP_KIND,
                    )),
                )?;
                self.push(&mut bars, bar)?;
            }
            let layout = if total <= BAR_PARTS {
                KeyValuesLayout::Bars
            } else {
                KeyValuesLayout::Series
            };
            Some(self.key_values("Compressed per Row Group", ROW_GROUP, bars, Some(layout))?)
        };

        let end = (offset + WINDOW).min(total);
        let mut rows = self.m.vec::<Vec<Value>>(end - offset)?;
        for index in offset..end {
            self.checkpoint()?;
            let group = self.group(index)?;
            let mut cells = self.m.vec::<Value>(ROW_GROUP_COLUMNS.len())?;
            let title = self.m.format(format_args!("Row Group #{index}"))?;
            let link = self.link(
                FooterPage::RowGroup {
                    row_group: index as u32,
                    offset: 0,
                },
                &title,
                ROW_GROUP_KIND,
                ROW_GROUP,
            )?;
            self.push(&mut cells, link)?;
            let rows_value = self.count(group.declared_rows())?;
            self.push(&mut cells, rows_value)?;
            let stored = stored_of_index(group);
            let decoded = nonnegative(group.declared_uncompressed_bytes()).unwrap_or(0);
            let value = self.bytes(group.sum_declared_compressed_bytes())?;
            self.push(&mut cells, value)?;
            let value = self.bytes(group.declared_uncompressed_bytes())?;
            self.push(&mut cells, value)?;
            let ratio = self.ratio(decoded, stored)?;
            self.push(&mut cells, ratio)?;
            let offset_value = match group.declared_file_offset() {
                Some(at) => self.bytes(at)?,
                None => self.absent(NOT_DECLARED)?,
            };
            self.push(&mut cells, offset_value)?;
            let ordinal = match group.ordinal() {
                Some(ordinal) => self.count(i64::from(ordinal))?,
                None => self.absent(NOT_DECLARED)?,
            };
            self.push(&mut cells, ordinal)?;
            self.push(&mut rows, cells)?;
        }
        let table = self.table(
            ROW_GROUPS_TITLE,
            ROW_GROUP,
            &ROW_GROUP_COLUMNS,
            rows,
            offset,
            total,
        )?;

        let reads = self.reads()?;
        let mut blocks = self.m.vec::<Block>(3 + usize::from(picture.is_some()))?;
        self.push(&mut blocks, figures)?;
        if let Some(picture) = picture {
            self.push(&mut blocks, picture)?;
        }
        self.push(&mut blocks, table)?;
        self.push(&mut blocks, reads)?;

        let mut actions = self.m.vec::<Value>(MAX_PAGE_TAGS)?;
        let back = self.file_link()?;
        self.push(&mut actions, back)?;
        self.windows(
            &mut actions,
            offset,
            total,
            |offset| FooterPage::RowGroups { offset },
            ROW_GROUPS_KIND,
            ROW_GROUP,
        )?;
        let breadcrumbs = self.trail([(Crumb::Fixed(ROW_GROUPS_TITLE), ROW_GROUP)])?;
        let title = self.text(ROW_GROUPS_TITLE)?;
        self.finish(
            FooterPage::RowGroups {
                offset: offset as u32,
            },
            title,
            ROW_GROUPS_KIND,
            ROW_GROUP,
            breadcrumbs,
            actions,
            blocks,
        )
    }

    /// One Row Group: its figures, the bytes each Column Chunk stores, its
    /// declarations and a window of its Column Chunks.
    fn row_group(&mut self, index: usize, offset: usize) -> Result<Page, P::Error> {
        let group = self.group(index)?;
        let total = group.column_count();
        self.window(offset, total)?;
        let stored = stored_of_index(group);
        let decoded = nonnegative(group.declared_uncompressed_bytes()).unwrap_or(0);

        let mut figures = self.m.vec::<KeyValueRow>(3)?;
        let rows = self.count(group.declared_rows())?;
        let row = self
            .key("Rows", rows)?
            .with_icon(self.text(RESULTS)?)
            .with_detail(self.text("Declared by this Row Group")?);
        self.push(&mut figures, row)?;
        let row = self
            .key("Column Chunks", Value::count(total as u64))?
            .with_icon(self.text(COLUMN_CHUNK)?)
            .with_detail(self.text("One per leaf column")?);
        self.push(&mut figures, row)?;
        let row = self.compressed_figure(stored, decoded)?;
        self.push(&mut figures, row)?;
        let figures = self.key_values(
            ROW_GROUP_TITLE,
            ROW_GROUP,
            figures,
            Some(KeyValuesLayout::Metrics),
        )?;

        let mut ranked = Ranked::new();
        for column in 0..total {
            self.checkpoint()?;
            let chunk = self.chunk(group, column)?;
            ranked.offer(
                nonnegative(chunk.declared_compressed_bytes()).unwrap_or(0),
                nonnegative(chunk.declared_uncompressed_bytes()).unwrap_or(0),
                column,
            );
        }
        let row_group = index as u32;
        let picture = self.ranked_picture(
            "Compressed per Column Chunk",
            &ranked,
            |builder, column| {
                let chunk = builder.chunk(group, column)?;
                let label = builder.path_label(chunk.path(), column)?;
                Ok((
                    label,
                    Some((
                        FooterPage::ColumnChunk {
                            row_group,
                            column: column as u32,
                        },
                        COLUMN_CHUNK_KIND,
                    )),
                ))
            },
            "other Column Chunks",
        )?;

        let mut facts = self.m.vec::<KeyValueRow>(4)?;
        let ordinal = match group.ordinal() {
            Some(ordinal) => self.count(i64::from(ordinal))?,
            None => self.absent(NOT_DECLARED)?,
        };
        let row = self.key("Declared ordinal", ordinal)?;
        self.push(&mut facts, row)?;
        let at = match group.declared_file_offset() {
            Some(at) => self.bytes(at)?,
            None => self.absent(NOT_DECLARED)?,
        };
        let row = self.key("File offset", at)?.trace();
        self.push(&mut facts, row)?;
        let value = self.bytes(group.sum_declared_compressed_bytes())?;
        let row = self.key("Compressed", value)?.lead();
        self.push(&mut facts, row)?;
        let value = self.bytes(group.declared_uncompressed_bytes())?;
        let row = self.key("Uncompressed", value)?;
        self.push(&mut facts, row)?;
        let facts = self
            .key_values(ROW_GROUP_TITLE, ROW_GROUP, facts, None)?
            .with_tool(BlockTool::Properties);

        let end = (offset + WINDOW).min(total);
        let mut rows = self.m.vec::<Vec<Value>>(end - offset)?;
        for column in offset..end {
            self.checkpoint()?;
            let chunk = self.chunk(group, column)?;
            let mut cells = self.m.vec::<Value>(CHUNK_COLUMNS.len())?;
            let label = self.path_label(chunk.path(), column)?;
            let target = self.target(
                FooterPage::ColumnChunk {
                    row_group,
                    column: column as u32,
                },
                &label,
                COLUMN_CHUNK_KIND,
                COLUMN_CHUNK,
            )?;
            let link = Value::icon_link(label, target, self.text(COLUMN_CHUNK)?);
            self.push(&mut cells, link)?;
            let physical = self.physical_type(chunk.physical_type())?;
            self.push(&mut cells, physical)?;
            let codec = self.marked(&chunk.codec(), compression_codec_mark)?;
            self.push(&mut cells, codec)?;
            let values = self.count(chunk.declared_values())?;
            self.push(&mut cells, values)?;
            let value = self.bytes(chunk.declared_compressed_bytes())?;
            self.push(&mut cells, value)?;
            let value = self.bytes(chunk.declared_uncompressed_bytes())?;
            self.push(&mut cells, value)?;
            let ratio = self.ratio(
                nonnegative(chunk.declared_uncompressed_bytes()).unwrap_or(0),
                nonnegative(chunk.declared_compressed_bytes()).unwrap_or(0),
            )?;
            self.push(&mut cells, ratio)?;
            let value = self.bytes(chunk.declared_data_page_offset())?;
            self.push(&mut cells, value)?;
            self.push(&mut rows, cells)?;
        }
        let table = self.table(
            "Column Chunks",
            COLUMN_CHUNK,
            &CHUNK_COLUMNS,
            rows,
            offset,
            total,
        )?;

        let reads = self.reads()?;
        let mut blocks = self.m.vec::<Block>(4 + usize::from(picture.is_some()))?;
        self.push(&mut blocks, figures)?;
        if let Some(picture) = picture {
            self.push(&mut blocks, picture)?;
        }
        self.push(&mut blocks, facts)?;
        self.push(&mut blocks, table)?;
        self.push(&mut blocks, reads)?;

        let mut actions = self.m.vec::<Value>(MAX_PAGE_TAGS)?;
        let back = self.file_link()?;
        self.push(&mut actions, back)?;
        let up = self.link(
            FooterPage::RowGroups { offset: 0 },
            ROW_GROUPS_TITLE,
            ROW_GROUPS_KIND,
            ROW_GROUP,
        )?;
        self.push(&mut actions, up)?;
        self.windows(
            &mut actions,
            offset,
            total,
            |offset| FooterPage::RowGroup { row_group, offset },
            ROW_GROUP_KIND,
            ROW_GROUP,
        )?;
        let title = self.m.format(format_args!("Row Group #{index}"))?;
        let crumb = self.m.format(format_args!("Row Group #{index}"))?;
        let breadcrumbs = self.trail([
            (Crumb::Fixed(ROW_GROUPS_TITLE), ROW_GROUP),
            (Crumb::Made(crumb), ROW_GROUP),
        ])?;
        self.finish(
            FooterPage::RowGroup {
                row_group,
                offset: offset as u32,
            },
            title,
            ROW_GROUP_KIND,
            ROW_GROUP,
            breadcrumbs,
            actions,
            blocks,
        )
    }

    /// One Column Chunk: its figures and its declarations.
    fn column_chunk(&mut self, index: usize, column: usize) -> Result<Page, P::Error> {
        let group = self.group(index)?;
        let chunk = self.chunk(group, column)?;
        let stored = nonnegative(chunk.declared_compressed_bytes()).unwrap_or(0);
        let decoded = nonnegative(chunk.declared_uncompressed_bytes()).unwrap_or(0);

        // Its codec and encodings are words, stated with its identity.
        let mut figures = self.m.vec::<KeyValueRow>(2)?;
        let values = self.count(chunk.declared_values())?;
        let row = self
            .key("Values", values)?
            .with_icon(self.text(RESULTS)?)
            .with_detail(self.text("Values, including nulls")?);
        self.push(&mut figures, row)?;
        let row = self.compressed_figure(stored, decoded)?;
        self.push(&mut figures, row)?;
        let figures = self.key_values(
            COLUMN_CHUNK_TITLE,
            COLUMN_CHUNK,
            figures,
            Some(KeyValuesLayout::Metrics),
        )?;

        let encodings = chunk.encodings().count();
        let mut identity = self.m.vec::<KeyValueRow>(5)?;
        let path = self.path_cell(chunk.path())?;
        let row = self.key("Path", path)?.lead();
        self.push(&mut identity, row)?;
        let physical = self.physical_type(chunk.physical_type())?;
        let row = self.key("Physical type", physical)?;
        self.push(&mut identity, row)?;
        let codec = self.marked(&chunk.codec(), compression_codec_mark)?;
        let row = self.key("Codec", codec)?;
        self.push(&mut identity, row)?;
        let list = if encodings == 0 {
            self.absent(NOT_DECLARED)?
        } else {
            let mut items = self
                .m
                .vec::<Value>(encodings.min(prisena_model::document::MAX_LIST_ITEMS))?;
            for encoding in chunk.encodings().take(items.capacity()) {
                let item = self.marked(&encoding, value_encoding_mark)?;
                self.push(&mut items, item)?;
            }
            Value::list(items)
        };
        let row = self.key("Encodings", list)?;
        self.push(&mut identity, row)?;
        let statistics = self.absent(NOT_CAPTURED)?;
        let row = self.key("Statistics", statistics)?;
        self.push(&mut identity, row)?;
        let identity = self
            .key_values("Identity and encoding", COLUMN_CHUNK, identity, None)?
            .with_tool(BlockTool::Properties);

        let mut layout = self.m.vec::<KeyValueRow>(5)?;
        let value = self.bytes(chunk.declared_compressed_bytes())?;
        let row = self.key("Compressed", value)?.lead();
        self.push(&mut layout, row)?;
        let value = self.bytes(chunk.declared_uncompressed_bytes())?;
        let row = self.key("Uncompressed", value)?;
        self.push(&mut layout, row)?;
        let value = self.bytes(chunk.declared_data_page_offset())?;
        let row = self.key("Data Page offset", value)?;
        self.push(&mut layout, row)?;
        let dictionary = match chunk.declared_dictionary_page_offset() {
            Some(at) => self.bytes(at)?,
            None => self.absent(NOT_DECLARED)?,
        };
        let row = self.key("Dictionary Page offset", dictionary)?;
        self.push(&mut layout, row)?;
        let value = self.bytes(chunk.declared_metadata_offset())?;
        let row = self.key("Deprecated metadata offset", value)?.trace();
        self.push(&mut layout, row)?;
        let layout = self
            .key_values("Layout", COLUMN_CHUNK, layout, None)?
            .with_tool(BlockTool::Properties);

        let reads = self.reads()?;
        let mut blocks = self.m.vec::<Block>(4)?;
        self.push(&mut blocks, figures)?;
        self.push(&mut blocks, identity)?;
        self.push(&mut blocks, layout)?;
        self.push(&mut blocks, reads)?;

        let row_group = index as u32;
        let total = group.column_count();
        let mut actions = self.m.vec::<Value>(MAX_PAGE_TAGS)?;
        let back = self.file_link()?;
        self.push(&mut actions, back)?;
        let label = self.m.format(format_args!("Row Group #{index}"))?;
        let up = self.link(
            FooterPage::RowGroup {
                row_group,
                offset: (column - column % WINDOW) as u32,
            },
            &label,
            ROW_GROUP_KIND,
            ROW_GROUP,
        )?;
        self.push(&mut actions, up)?;
        if column > 0 {
            let link = self.link(
                FooterPage::ColumnChunk {
                    row_group,
                    column: column as u32 - 1,
                },
                "Previous Column Chunk",
                COLUMN_CHUNK_KIND,
                COLUMN_CHUNK,
            )?;
            self.push(&mut actions, link)?;
        }
        if column + 1 < total {
            let link = self.link(
                FooterPage::ColumnChunk {
                    row_group,
                    column: column as u32 + 1,
                },
                "Next Column Chunk",
                COLUMN_CHUNK_KIND,
                COLUMN_CHUNK,
            )?;
            self.push(&mut actions, link)?;
        }
        let title = self.path_label(chunk.path(), column)?;
        let crumb = self.path_label(chunk.path(), column)?;
        let group_crumb = self.m.format(format_args!("Row Group #{index}"))?;
        let breadcrumbs = self.trail([
            (Crumb::Fixed(ROW_GROUPS_TITLE), ROW_GROUP),
            (Crumb::Made(group_crumb), ROW_GROUP),
            (Crumb::Made(crumb), COLUMN_CHUNK),
        ])?;
        self.finish(
            FooterPage::ColumnChunk {
                row_group,
                column: column as u32,
            },
            title,
            COLUMN_CHUNK_KIND,
            COLUMN_CHUNK,
            breadcrumbs,
            actions,
            blocks,
        )
    }
}

fn stored_of_index(group: FooterRowGroup<'_>) -> u64 {
    nonnegative(group.sum_declared_compressed_bytes()).unwrap_or(0)
}
