//! Named HDFS Open model construction; no legacy Subject or raw Arrow escape.
//! Component source; no HDFS profile is registered. The caller supplies its actual original funding;
//! the journal creates no Task, account, profile, source grant or allowance.
use super::{OVERVIEW, OpenAccount, QUICK_LOOK_KIND, ROW_GROUPS, SCHEMA, WINDOW_ROWS, icon, kind};
use prisena_model::document::*;
use prisena_model::storage_mark::{codec_token, compression_codec_mark, value_encoding_mark};
use prisena_parquet::ParquetOverview;
use prisena_parquet::capture_funding::{CapturedArrowField, CapturedArrowSchema};
use prisena_parquet::capture_funding::{FundedParquetSubject, ParquetCaptureFunding};
use prisena_parquet::metadata_tables::{METADATA_TABLES, metadata_column_names};
use serde_json::Value as Json;
use std::alloc::Layout;
use std::collections::BTreeSet;
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Failure {
    Original,
    Arithmetic,
    Allocation,
    Capacity,
    Model,
    Encoding,
}
type Result<T> = std::result::Result<T, Failure>;

struct Journal<'a, C: ParquetCaptureFunding> {
    funding: &'a C,
    loans: Vec<C::Loan>,
    backing: Option<C::Loan>,
}
struct TemporaryString<L> {
    value: String,
    _loan: L,
}
impl<'a, C: ParquetCaptureFunding> Journal<'a, C> {
    fn new(funding: &'a C) -> Self {
        Self {
            funding,
            loans: Vec::new(),
            backing: None,
        }
    }
    fn live(&self) -> Result<()> {
        self.funding.check_live().map_err(|_| Failure::Original)
    }
    fn reserve(&mut self, layout: Layout) -> Result<()> {
        self.live()?;
        if layout.size() == 0 {
            return Ok(());
        }
        if self.loans.len() == self.loans.capacity() {
            let capacity = self
                .loans
                .capacity()
                .max(4)
                .checked_mul(2)
                .ok_or(Failure::Arithmetic)?;
            let next = self
                .funding
                .reserve_working(
                    Layout::array::<C::Loan>(capacity).map_err(|_| Failure::Arithmetic)?,
                )
                .map_err(|_| Failure::Original)?;
            self.loans
                .try_reserve_exact(capacity - self.loans.len())
                .map_err(|_| Failure::Allocation)?;
            // Actual old journal backing has retired after reallocation.
            drop(self.backing.replace(next));
        }
        let loan = self
            .funding
            .reserve_working(layout)
            .map_err(|_| Failure::Original)?;
        self.loans.push(loan);
        Ok(())
    }
    fn vec<T>(&mut self, count: usize) -> Result<Vec<T>> {
        self.reserve(Layout::array::<T>(count).map_err(|_| Failure::Arithmetic)?)?;
        let mut out = Vec::new();
        out.try_reserve_exact(count)
            .map_err(|_| Failure::Allocation)?;
        Ok(out)
    }
    fn string(&mut self, text: &str) -> Result<String> {
        self.reserve(Layout::array::<u8>(text.len()).map_err(|_| Failure::Arithmetic)?)?;
        let mut out = String::new();
        out.try_reserve_exact(text.len())
            .map_err(|_| Failure::Allocation)?;
        out.push_str(text);
        Ok(out)
    }
    /// SAME visible label/text transformation as the ordinary Document path,
    /// but count then fill the bounded output directly; no unbounded clean copy.
    fn clean(&mut self, input: &str, maximum: usize, label: bool) -> Result<String> {
        if label && input.is_empty() {
            return self.string("—");
        }
        let convert = |c: char| {
            if c.is_control() && (label || !matches!(c, '\n' | '\r' | '\t')) {
                '\u{FFFD}'
            } else {
                c
            }
        };
        let mut length = 0usize;
        for (i, c) in input.chars().enumerate() {
            if i.is_multiple_of(1024) {
                self.live()?;
            }
            length = length
                .checked_add(convert(c).len_utf8())
                .ok_or(Failure::Arithmetic)?;
        }
        let truncated = length > maximum;
        let end = if truncated {
            maximum
                .checked_sub('…'.len_utf8())
                .ok_or(Failure::Capacity)?
        } else {
            length
        };
        let mut prefix = 0usize;
        for c in input.chars().map(convert) {
            if prefix + c.len_utf8() > end {
                break;
            }
            prefix += c.len_utf8();
        }
        let capacity = prefix
            .checked_add(if truncated { '…'.len_utf8() } else { 0 })
            .ok_or(Failure::Arithmetic)?;
        self.reserve(Layout::array::<u8>(capacity).map_err(|_| Failure::Arithmetic)?)?;
        let mut out = String::new();
        out.try_reserve_exact(capacity)
            .map_err(|_| Failure::Allocation)?;
        for c in input.chars().map(convert) {
            if out.len() + c.len_utf8() > prefix {
                break;
            }
            out.push(c);
        }
        if truncated {
            out.push('…');
        }
        Ok(out)
    }
    fn label(&mut self, input: &str) -> Result<String> {
        self.clean(input, MAX_LABEL_BYTES, true)
    }
    fn temporary_label(&self, input: &str) -> Result<TemporaryString<C::Loan>> {
        // Duplicate-name comparison owns this actual scratch only until the
        // comparison ends. It cannot accumulate one historical fee per pair.
        let mut bytes = 0usize;
        for (i, c) in input.chars().enumerate() {
            if i.is_multiple_of(1024) {
                self.live()?;
            }
            bytes = add(
                bytes,
                if c.is_control() {
                    '\u{FFFD}'.len_utf8()
                } else {
                    c.len_utf8()
                },
            )?;
        }
        let truncated = bytes > MAX_LABEL_BYTES;
        let maximum = if truncated {
            MAX_LABEL_BYTES - '…'.len_utf8()
        } else {
            bytes
        };
        let mut prefix = 0usize;
        for c in input.chars() {
            let c = if c.is_control() { '\u{FFFD}' } else { c };
            if prefix + c.len_utf8() > maximum {
                break;
            }
            prefix += c.len_utf8();
        }
        let capacity = if input.is_empty() {
            '—'.len_utf8()
        } else {
            add(prefix, if truncated { '…'.len_utf8() } else { 0 })?
        };
        let loan = self
            .funding
            .reserve_working(Layout::array::<u8>(capacity).map_err(|_| Failure::Arithmetic)?)
            .map_err(|_| Failure::Original)?;
        let mut value = String::new();
        value
            .try_reserve_exact(capacity)
            .map_err(|_| Failure::Allocation)?;
        if input.is_empty() {
            value.push('—');
        } else {
            for c in input.chars() {
                let c = if c.is_control() { '\u{FFFD}' } else { c };
                if value.len() + c.len_utf8() > prefix {
                    break;
                }
                value.push(c);
            }
            if truncated {
                value.push('…');
            }
        }
        Ok(TemporaryString { value, _loan: loan })
    }
    fn text(&mut self, input: &str) -> Result<String> {
        self.clean(input, MAX_TEXT_BYTES, false)
    }
    fn formatted(&mut self, args: fmt::Arguments<'_>) -> Result<String> {
        struct Count(usize);
        impl fmt::Write for Count {
            fn write_str(&mut self, s: &str) -> fmt::Result {
                self.0 = self.0.checked_add(s.len()).ok_or(fmt::Error)?;
                Ok(())
            }
        }
        let mut count = Count(0);
        fmt::write(&mut count, args).map_err(|_| Failure::Arithmetic)?;
        self.reserve(Layout::array::<u8>(count.0).map_err(|_| Failure::Arithmetic)?)?;
        let mut value = String::new();
        value
            .try_reserve_exact(count.0)
            .map_err(|_| Failure::Allocation)?;
        struct Fixed<'a>(&'a mut String, usize);
        impl fmt::Write for Fixed<'_> {
            fn write_str(&mut self, s: &str) -> fmt::Result {
                self.1 = self.1.checked_sub(s.len()).ok_or(fmt::Error)?;
                self.0.push_str(s);
                Ok(())
            }
        }
        fmt::write(&mut Fixed(&mut value, count.0), args).map_err(|_| Failure::Capacity)?;
        Ok(value)
    }
    fn map<const N: usize>(&mut self, entries: [(&str, Json); N]) -> Result<Json> {
        self.reserve(json_map_layout()?)?;
        let mut map = serde_json::Map::with_capacity(N);
        for (key, value) in entries {
            map.insert(self.string(key)?, value);
        }
        Ok(Json::Object(map))
    }
    fn json_string(&mut self, input: &str) -> Result<Json> {
        Ok(Json::String(self.string(input)?))
    }
    fn json_u64(&mut self, input: u64) -> Result<Json> {
        // Selected serde_json arbitrary_precision can allocate decimal text.
        self.reserve(Layout::array::<u8>(20).map_err(|_| Failure::Arithmetic)?)?;
        Ok(Json::from(input))
    }
}

fn add(a: usize, b: usize) -> Result<usize> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(Failure::Arithmetic)
}
fn mul(a: usize, b: usize) -> Result<usize> {
    a.checked_mul(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or(Failure::Arithmetic)
}
fn aligned(n: usize, a: usize) -> Result<usize> {
    Ok(add(n, a - 1)? & !(a - 1))
}
fn tree_node<K, V>() -> Result<Layout> {
    // Rust1.98.1 BTree internal node, dominating leaves: parent/index/len,
    //11 key/value pairs and12 edges, plus four possible field-order gaps.
    let a = std::mem::align_of::<K>()
        .max(std::mem::align_of::<V>())
        .max(8);
    let bytes = aligned(
        add(
            add(
                12,
                mul(11, add(std::mem::size_of::<K>(), std::mem::size_of::<V>())?)?,
            )?,
            add(mul(12, std::mem::size_of::<usize>())?, mul(4, a - 1)?)?,
        )?,
        a,
    )?;
    Layout::from_size_align(bytes, a).map_err(|_| Failure::Arithmetic)
}
fn json_map_layout() -> Result<Layout> {
    let tree = tree_node::<String, Json>()?;
    // All native requests here have <=3 fields. IndexMap's capacity7 entries,
    //8 hash-index buckets/control also cover preserve_order unification.
    let index = add(
        add(
            mul(7, add(std::mem::size_of::<Json>(), 32)?)?,
            8 * std::mem::size_of::<usize>(),
        )?,
        32,
    )?;
    Layout::from_size_align(tree.size().max(index), tree.align()).map_err(|_| Failure::Arithmetic)
}

fn operation<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    id: &str,
    request: Json,
) -> Result<OperationRef> {
    Ok(OperationRef::with_request(j.string(id)?, request))
}
fn scope<C: ParquetCaptureFunding>(j: &mut Journal<'_, C>) -> Result<Json> {
    let kind = j.json_string("file")?;
    j.map([("kind", kind)])
}
fn preview<C: ParquetCaptureFunding>(j: &mut Journal<'_, C>) -> Result<OperationRef> {
    let scope = scope(j)?;
    let request = j.map([("scope", scope)])?;
    operation(j, "parquet.preview", request)
}
fn row<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    label: &str,
    value: Value,
) -> Result<KeyValueRow> {
    Ok(KeyValueRow::new(j.string(label)?, value))
}
fn text<C: ParquetCaptureFunding>(j: &mut Journal<'_, C>, value: &str) -> Result<Value> {
    Ok(Value::text(j.text(value)?))
}
fn count<C: ParquetCaptureFunding>(j: &mut Journal<'_, C>, value: u64) -> Result<Value> {
    if value <= MAX_EXACT_INTEGER {
        Ok(Value::number(value as f64))
    } else {
        Ok(Value::text(j.formatted(format_args!("{value}"))?))
    }
}
fn ratio<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    uncompressed: u64,
    compressed: u64,
) -> Result<Value> {
    if compressed == 0 {
        Ok(Value::absent(j.string("nothing stored")?))
    } else {
        Ok(Value::compression_ratio(
            (uncompressed as f64 / compressed as f64 * 100.0).round() / 100.0,
        ))
    }
}
fn properties<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    title: &str,
    icon: &str,
    rows: Vec<KeyValueRow>,
    metrics: bool,
) -> Result<Block> {
    Ok(Block::KeyValues {
        title: Some(j.string(title)?),
        rows,
        tool: if metrics {
            None
        } else {
            Some(BlockTool::Properties)
        },
        layout: if metrics {
            Some(KeyValuesLayout::Metrics)
        } else {
            None
        },
        icon: Some(j.string(icon)?),
        tone: None,
        provenance: None,
    })
}

/// Model and all its original prior payments. Actual typed values are first;
/// journal Vec backing/payment order is likewise physical-before-refund.
pub(super) struct OpenModel<'a, C: ParquetCaptureFunding> {
    value: OpenDocumentResultV1,
    journal: Journal<'a, C>,
}

// The remaining named file/source/format/storage/encoding/account builders use
// these exact helpers. No generic raw schema callback, SchemaRef or Subject is
// supplied to them. The final interface consumes this OpenModel into the fixed
// JSON writer only after its original validation/receiver handshakes.

fn query_hints<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    schema: CapturedArrowSchema<'_>,
) -> Result<Vec<String>> {
    fn walk<C: ParquetCaptureFunding>(
        j: &mut Journal<'_, C>,
        prefix: Option<&str>,
        field: CapturedArrowField<'_>,
        names: &mut Vec<String>,
        seen: &mut BTreeSet<String>,
    ) -> Result<()> {
        if names.len() == MAX_COLUMNS_HINT {
            return Ok(());
        }
        let length = match prefix {
            Some(prefix) => add(add(prefix.len(), 1)?, field.name().len())?,
            None => field.name().len(),
        };
        if length == 0 || length > MAX_LABEL_BYTES || field.name().chars().any(char::is_control) {
            return Ok(());
        }
        let name = match prefix {
            Some(prefix) => j.formatted(format_args!("{prefix}.{}", field.name()))?,
            None => j.string(field.name())?,
        };
        if !seen.contains(&name) {
            j.reserve(tree_node::<String, ()>()?)?;
            seen.insert(j.string(&name)?);
            if names.len() == names.capacity() {
                let capacity = names
                    .capacity()
                    .max(2)
                    .checked_mul(2)
                    .ok_or(Failure::Arithmetic)?
                    .min(MAX_COLUMNS_HINT);
                j.reserve(Layout::array::<String>(capacity).map_err(|_| Failure::Arithmetic)?)?;
                names
                    .try_reserve_exact(capacity - names.len())
                    .map_err(|_| Failure::Allocation)?;
            }
            names.push(j.string(&name)?);
        }
        for child in field.struct_fields() {
            walk(j, Some(&name), child, names, seen)?;
        }
        Ok(())
    }
    let mut names = Vec::new();
    let mut seen = BTreeSet::new();
    for field in schema.fields() {
        walk(j, None, field, &mut names, &mut seen)?;
    }
    Ok(names)
}
fn table_hints<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
) -> Result<Vec<DocumentQueryTableV1>> {
    let mut tables = j.vec(METADATA_TABLES.len())?;
    for table in &METADATA_TABLES {
        let names = metadata_column_names(table.name).ok_or(Failure::Model)?;
        let mut columns = j.vec(names.len())?;
        for name in names {
            columns.push(j.string(name)?);
        }
        tables.push(DocumentQueryTableV1 {
            name: j.string(table.name)?,
            columns,
        });
    }
    Ok(tables)
}
fn columns_hint<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    schema: CapturedArrowSchema<'_>,
) -> Result<Vec<TableColumn>> {
    let mut columns = j.vec(schema.fields().len().min(MAX_COLUMNS_HINT))?;
    for (index, field) in schema.fields().take(MAX_COLUMNS_HINT).enumerate() {
        let name = j.label(field.name())?;
        let mut duplicate = false;
        for earlier in schema.fields().take(index) {
            if j.temporary_label(earlier.name())?.value == name {
                duplicate = true;
                break;
            }
        }
        let id = if duplicate {
            j.formatted(format_args!("{name}#{index}"))?
        } else {
            j.string(&name)?
        };
        let kind = match field.family() {
            prisena_model::DataTypeFamily::Number => ValueKind::Number,
            prisena_model::DataTypeFamily::Boolean => ValueKind::Boolean,
            _ => ValueKind::Text,
        };
        columns.push(TableColumn {
            id: j.clean(&id, MAX_LABEL_BYTES, false)?,
            label: name,
            kind,
            tone: None,
            level: None,
        });
    }
    Ok(columns)
}
fn warnings<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    overview: &ParquetOverview,
    nonempty: bool,
) -> Result<Vec<String>> {
    let count = overview
        .warnings
        .iter()
        .filter(|s| !nonempty || !s.is_empty())
        .take(MAX_WARNINGS)
        .count();
    let mut out = j.vec(count)?;
    for warning in overview
        .warnings
        .iter()
        .filter(|s| !nonempty || !s.is_empty())
        .take(MAX_WARNINGS)
    {
        out.push(j.text(warning)?);
    }
    Ok(out)
}
fn compressed_detail<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    o: &ParquetOverview,
) -> Result<Vec<DetailPart>> {
    let ratio = super::compression_ratio(o.uncompressed_bytes, o.compressed_bytes);
    let mut parts = j.vec(if ratio.is_some() { 5 } else { 3 })?;
    parts.push(DetailPart::text(j.string("of ")?));
    parts.push(DetailPart::bytes(o.uncompressed_bytes));
    parts.push(DetailPart::text(j.string(" uncompressed")?));
    if let Some(ratio) = ratio {
        parts.push(DetailPart::text(j.string(" · ")?));
        parts.push(DetailPart::compression_ratio(ratio));
    }
    Ok(parts)
}
fn file_metrics<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    o: &ParquetOverview,
) -> Result<Block> {
    let mut rows = j.vec(4)?;
    let value = count(j, o.row_count)?;
    rows.push(
        row(j, "Rows", value)?
            .with_icon(j.string(icon::RESULTS)?)
            .with_detail(j.string("Logical rows in this file")?),
    );
    let value = Value::link(
        j.formatted(format_args!("{}", o.row_group_count))?,
        LinkTarget::page(j.string(ROW_GROUPS)?),
    );
    rows.push(
        row(j, "Row Groups", value)?
            .with_icon(j.string(icon::ROW_GROUP)?)
            .with_detail(j.string("Physical row groups")?),
    );
    let value = Value::link(
        j.formatted(format_args!("{}", o.leaf_column_count))?,
        LinkTarget::page(j.string(SCHEMA)?),
    );
    rows.push(
        row(j, "Leaf columns", value)?
            .with_icon(j.string(icon::SCHEMA)?)
            .with_detail(j.string("Primitive schema leaves")?),
    );
    let detail = compressed_detail(j, o)?;
    rows.push(
        row(j, "Compressed", Value::bytes(o.compressed_bytes))?
            .with_icon(j.string(icon::PARQUET)?)
            .with_detail_parts(detail),
    );
    properties(j, "File", icon::PARQUET, rows, true)
}
fn quick_look<C: ParquetCaptureFunding>(j: &mut Journal<'_, C>) -> Result<Block> {
    use prisena_plugin_parquet_wire::quick_look::{
        QUICK_LOOK_SEED_SCHEMA_V1, QuickLookSeedV1, QuickLookSubject,
    };
    j.reserve(
        Layout::array::<u8>(
            2 * QUICK_LOOK_SEED_SCHEMA_V1.len()
                + "schemaVersion".len()
                + "subject".len()
                + "kind".len()
                + "target".len(),
        )
        .map_err(|_| Failure::Arithmetic)?,
    )?;
    j.reserve(json_map_layout()?)?;
    j.reserve(json_map_layout()?)?;
    let payload = serde_json::to_value(QuickLookSeedV1::new(QuickLookSubject::target()))
        .map_err(|_| Failure::Encoding)?;
    Ok(Block::Custom {
        kind: j.string(QUICK_LOOK_KIND)?,
        payload,
        fallback: Vec::new(),
        tool: None,
        icon: None,
        tone: None,
        provenance: None,
    })
}
fn source_facts<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    o: &ParquetOverview,
) -> Result<Block> {
    let mut rows = j.vec(5)?;
    let value = Value::path(j.text(&o.source_path)?);
    rows.push(row(j, "Path", value)?);
    rows.push(row(j, "File size", Value::bytes(o.file_size))?);
    let value = Value::revision(j.text(&o.source_revision)?);
    rows.push(row(j, "Revision", value)?);
    let value = Value::timestamp(j.label(&o.modified_at)?);
    rows.push(row(j, "Modified", value)?.trace());
    let value = text(j, "Verified")?;
    rows.push(row(j, "Revision binding", value)?.trace());
    properties(j, "Source", icon::DATA_FILE, rows, false)
}
fn format_facts<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    o: &ParquetOverview,
) -> Result<Block> {
    let mut rows = j.vec(3)?;
    let value = text(j, &o.parquet_version)?;
    rows.push(row(j, "Parquet version", value)?.lead());
    let value = Value::code(j.text(&o.created_by)?);
    rows.push(row(j, "Created by", value)?);
    rows.push(row(j, "Footer", Value::bytes(o.footer_bytes))?);
    properties(j, "Format", icon::PARQUET, rows, false)
}
fn storage<C: ParquetCaptureFunding>(j: &mut Journal<'_, C>, o: &ParquetOverview) -> Result<Block> {
    let mut rows = j.vec(3)?;
    rows.push(
        row(
            j,
            "Compressed",
            Value::bytes_of(o.compressed_bytes, o.uncompressed_bytes),
        )?
        .lead(),
    );
    rows.push(row(
        j,
        "Uncompressed",
        Value::bytes_of(o.uncompressed_bytes, o.uncompressed_bytes),
    )?);
    let value = ratio(j, o.uncompressed_bytes, o.compressed_bytes)?;
    rows.push(row(j, "Compression ratio", value)?);
    Ok(properties(j, "Storage", icon::DATA_FILE, rows, false)?.with_tone(BlockTone::Data))
}
fn token<C: ParquetCaptureFunding>(j: &mut Journal<'_, C>, input: &str) -> Result<Value> {
    let encoding = value_encoding_mark(input);
    let mark = if encoding == "storage.value-encoding.other" {
        compression_codec_mark(codec_token(input))
    } else {
        encoding
    };
    Ok(Value::marked(j.text(input)?, j.string(mark)?))
}
fn encoding<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    o: &ParquetOverview,
) -> Result<Block> {
    let codecs = match o.codec_summary.as_slice() {
        [] => Value::absent(j.string("reported by each Column Chunk")?),
        [one] => token(j, one)?,
        many if many.len() <= MAX_LIST_ITEMS => {
            let mut items = j.vec(many.len())?;
            for item in many {
                items.push(token(j, item)?);
            }
            Value::List {
                items,
                joint: Some(ListJoint::Dot),
            }
        }
        many => {
            let mut bytes = 0usize;
            for item in many {
                bytes = add(bytes, item.len())?;
            }
            bytes = add(bytes, mul(many.len() - 1, 2)?)?;
            j.reserve(Layout::array::<u8>(bytes).map_err(|_| Failure::Arithmetic)?)?;
            let mut joined = String::new();
            joined
                .try_reserve_exact(bytes)
                .map_err(|_| Failure::Allocation)?;
            for (i, item) in many.iter().enumerate() {
                if i != 0 {
                    joined.push_str(", ");
                }
                joined.push_str(item);
            }
            text(j, &joined)?
        }
    };
    let mut rows = j.vec(4)?;
    rows.push(row(j, "Codec", codecs)?.lead());
    for (name, present) in [
        ("Column index", o.has_column_index),
        ("Offset index", o.has_offset_index),
        ("Bloom filter", o.has_bloom_filter),
    ] {
        let value = text(j, if present { "Present" } else { "Not present" })?;
        rows.push(row(j, name, value)?);
    }
    properties(j, "Encoding and indexes", icon::COLUMN_CHUNK, rows, false)
}
fn account<C: ParquetCaptureFunding>(j: &mut Journal<'_, C>, a: &OpenAccount) -> Result<Block> {
    let mut rows = j.vec(4)?;
    for (name, n) in [
        ("Row Groups retained", a.counts.row_groups),
        ("Column Chunks retained", a.counts.column_chunks),
        ("Physical Pages retained", a.counts.pages),
    ] {
        let value = count(j, u64::try_from(n).map_err(|_| Failure::Arithmetic)?)?;
        rows.push(row(j, name, value)?);
    }
    rows.push(row(j, "Retained account", Value::bytes(a.retained_bytes))?);
    properties(j, "Open account", icon::EVIDENCE, rows, false)
}
fn overview_page<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    o: &ParquetOverview,
    schema: CapturedArrowSchema<'_>,
    a: &OpenAccount,
) -> Result<Page> {
    let mut blocks = j.vec(9)?;
    blocks.push(file_metrics(j, o)?);
    blocks.push(quick_look(j)?);
    blocks.push(source_facts(j, o)?);
    blocks.push(format_facts(j, o)?);
    blocks.push(storage(j, o)?);
    blocks.push(encoding(j, o)?);
    blocks.push(account(j, a)?);
    let items = warnings(j, o, true)?;
    if !items.is_empty() {
        blocks.push(Block::Warnings {
            items,
            tool: Some(BlockTool::Properties),
            icon: None,
            scope: Some(j.string("Open Attempt")?),
            tone: None,
            provenance: None,
        });
    }
    let columns = columns_hint(j, schema)?;
    let operation = preview(j)?;
    blocks.push(Block::Rows {
        title: Some(j.string("Logical rows of the file")?),
        operation,
        columns_hint: Some(columns),
        tool: None,
        icon: Some(j.string(icon::PREVIEW)?),
        tone: None,
        provenance: None,
    });
    let mut actions = j.vec(1)?;
    let operation = preview(j)?;
    actions.push(Value::icon_link(
        j.string("Preview data")?,
        LinkTarget::rows(operation),
        j.string(icon::PREVIEW)?,
    ));
    Ok(Page {
        id: j.string(OVERVIEW)?,
        title: j.string("Overview")?,
        icon: Some(j.string(icon::PARQUET)?),
        breadcrumbs: Vec::new(),
        tags: Vec::new(),
        blocks,
        load: None,
        detail: None,
        kind: Some(j.string(kind::FILE)?),
        actions,
    })
}
fn window<C: ParquetCaptureFunding>(j: &mut Journal<'_, C>, outline: bool) -> Result<Json> {
    let offset = j.json_u64(0)?;
    let limit = j.json_u64(WINDOW_ROWS as u64)?;
    if outline {
        j.map([
            ("offset", offset),
            ("limit", limit),
            ("outline", Json::Bool(true)),
        ])
    } else {
        j.map([("offset", offset), ("limit", limit)])
    }
}
fn document<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    o: &ParquetOverview,
    schema: CapturedArrowSchema<'_>,
    a: &OpenAccount,
) -> Result<InspectionDocumentV1> {
    let mut children = j.vec(2)?;
    let zero = j.json_u64(0)?;
    let limit = j.json_u64(WINDOW_ROWS as u64)?;
    let inside = j.map([("offset", zero), ("limit", limit)])?;
    let request = j.map([("outline", inside)])?;
    let more = if !o.schema.is_empty() {
        Some(operation(j, "parquet.schema", request)?)
    } else {
        None
    };
    children.push(OutlineNode {
        id: j.string(SCHEMA)?,
        label: j.string("Schema")?,
        icon: Some(j.string(icon::SCHEMA)?),
        page_id: Some(j.string(SCHEMA)?),
        count: Some(o.schema.len() as u64),
        more,
        ..OutlineNode::default()
    });
    let more = if o.row_group_count > 0 {
        let request = window(j, true)?;
        Some(operation(j, "parquet.row-groups", request)?)
    } else {
        None
    };
    children.push(OutlineNode {
        id: j.string(ROW_GROUPS)?,
        label: j.string("Row Groups")?,
        icon: Some(j.string(icon::ROW_GROUP)?),
        page_id: Some(j.string(ROW_GROUPS)?),
        count: Some(o.row_group_count as u64),
        more,
        ..OutlineNode::default()
    });
    let mut outline = j.vec(1)?;
    outline.push(OutlineNode {
        id: j.string("file")?,
        label: j.string("File")?,
        icon: Some(j.string(icon::PARQUET)?),
        page_id: Some(j.string(OVERVIEW)?),
        children,
        ..OutlineNode::default()
    });
    let mut pages = j.vec(3)?;
    pages.push(overview_page(j, o, schema, a)?);
    let mut breadcrumbs = j.vec(1)?;
    breadcrumbs.push(Breadcrumb {
        label: j.string("Schema")?,
        icon: Some(j.string(icon::SCHEMA)?),
    });
    let request = j.map::<0>([])?;
    let load = operation(j, "parquet.schema", request)?;
    pages.push(Page {
        id: j.string(SCHEMA)?,
        title: j.string("Schema")?,
        icon: Some(j.string(icon::SCHEMA)?),
        breadcrumbs,
        tags: Vec::new(),
        blocks: Vec::new(),
        load: Some(load),
        detail: None,
        kind: Some(j.string(kind::SCHEMA)?),
        actions: Vec::new(),
    });
    let mut breadcrumbs = j.vec(1)?;
    breadcrumbs.push(Breadcrumb {
        label: j.string("Row Groups")?,
        icon: Some(j.string(icon::ROW_GROUP)?),
    });
    let request = window(j, false)?;
    let load = operation(j, "parquet.row-groups", request)?;
    pages.push(Page {
        id: j.string(ROW_GROUPS)?,
        title: j.string("Row Groups")?,
        icon: Some(j.string(icon::ROW_GROUP)?),
        breadcrumbs,
        tags: Vec::new(),
        blocks: Vec::new(),
        load: Some(load),
        detail: None,
        kind: Some(j.string(kind::ROW_GROUPS)?),
        actions: Vec::new(),
    });
    Ok(InspectionDocumentV1 {
        schema_version: j.string(INSPECTION_DOCUMENT_SCHEMA_V1)?,
        title: j.label(&o.source_name)?,
        outline,
        pages,
    })
}
pub(super) fn build<'a, C: ParquetCaptureFunding>(
    capture: &FundedParquetSubject<C::Loan>,
    funding: &'a C,
    a: &OpenAccount,
) -> Result<OpenModel<'a, C>> {
    let mut journal = Journal::new(funding);
    // Framework errors carry no borrowed source body; reserve complete fixed
    // DocumentError/Serde error and transient message backing before builders.
    // DocumentError owns one subject String (code is &'static str). Every
    // subject on this named model is <=MAX_TEXT_BYTES. Selected serde_json's
    // ErrorImpl upper includes its boxed-string/IO union, line/column and
    // four repr(Rust) alignment gaps. No arbitrary Serialize/io Error enters.
    let error = add(
        MAX_TEXT_BYTES,
        aligned(
            add(
                add(
                    std::mem::size_of::<Box<str>>(),
                    std::mem::size_of::<std::io::Error>(),
                )?,
                add(3 * std::mem::size_of::<usize>(), 4 * 15)?,
            )?,
            16,
        )?,
    )?;
    journal.reserve(Layout::array::<u8>(error).map_err(|_| Failure::Arithmetic)?)?;
    let o = capture.overview();
    let schema = capture.arrow_schema();
    let query_columns = query_hints(&mut journal, schema)?;
    let query_tables = table_hints(&mut journal)?;
    let overview = DocumentOverviewV1 {
        session_id: journal.string(&o.session_id)?,
        source_name: journal.text(&o.source_name)?,
        source_path: journal.text(&o.source_path)?,
        source_revision: journal.text(&o.source_revision)?,
        file_size: Some(o.file_size),
        modified_at: Some(journal.text(&o.modified_at)?),
        warnings: warnings(&mut journal, o, false)?,
        query_columns,
        query_tables,
        query_catalog: None,
    };
    let document = document(&mut journal, o, schema, a)?;
    let value = OpenDocumentResultV1 {
        schema_version: journal.string(OPEN_DOCUMENT_SCHEMA_V1)?,
        overview,
        document,
    };
    Ok(OpenModel { value, journal })
}

struct Counter {
    bytes: usize,
    limit: usize,
}
impl std::io::Write for Counter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes = self
            .bytes
            .checked_add(bytes.len())
            .filter(|n| *n <= self.limit)
            .ok_or(std::io::ErrorKind::WriteZero)?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn encoded_len(value: &impl serde::Serialize, limit: usize) -> Result<usize> {
    let mut counter = Counter { bytes: 0, limit };
    serde_json::to_writer(&mut counter, value).map_err(|error| {
        drop(error);
        Failure::Encoding
    })?;
    Ok(counter.bytes)
}
fn request_workspace<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    request: &Json,
) -> Result<()> {
    let bytes = encoded_len(request, MAX_REQUEST_BYTES)?;
    // serde_json::to_vec starts at128 and doubles. Old/new capacity overlap
    // and its final backing together fit4*max(128,actual encoded request).
    j.reserve(Layout::array::<u8>(mul(4, bytes.max(128))?).map_err(|_| Failure::Arithmetic)?)
}
fn outline_workspace<C: ParquetCaptureFunding>(
    j: &mut Journal<'_, C>,
    nodes: &[OutlineNode],
    keys: &mut usize,
) -> Result<()> {
    for node in nodes {
        *keys = add(*keys, 1)?;
        j.reserve(Layout::array::<u8>(node.id.len()).map_err(|_| Failure::Arithmetic)?)?;
        if let Some(more) = &node.more {
            request_workspace(j, &more.request)?;
        }
        outline_workspace(j, &node.children, keys)?;
    }
    Ok(())
}
fn validation_workspace<C: ParquetCaptureFunding>(
    value: &OpenDocumentResultV1,
    j: &mut Journal<'_, C>,
) -> Result<()> {
    let mut keys = add(
        value.document.pages.len(),
        value.overview.query_tables.len(),
    )?;
    keys = add(keys, value.overview.query_columns.len())?;
    for table in &value.overview.query_tables {
        keys = add(keys, table.columns.len())?;
    }
    outline_workspace(j, &value.document.outline, &mut keys)?;
    for page in &value.document.pages {
        if let Some(load) = &page.load {
            request_workspace(j, &load.request)?;
        }
        for action in &page.actions {
            if let Value::Link {
                target: LinkTarget::Rows { operation },
                ..
            } = action
            {
                request_workspace(j, &operation.request)?;
            }
        }
        for block in &page.blocks {
            match block {
                Block::Rows {
                    operation,
                    columns_hint,
                    ..
                } => {
                    request_workspace(j, &operation.request)?;
                    keys = add(keys, columns_hint.as_ref().map_or(0, Vec::len))?;
                }
                Block::Custom { payload, .. } => request_workspace(j, payload)?,
                Block::KeyValues { rows, .. } => {
                    // Page::linked_pages obtains one Vec<&Value> and a
                    // filter-map Vec<&str>; reserve both actual node families.
                    j.reserve(
                        Layout::array::<&Value>(rows.len()).map_err(|_| Failure::Arithmetic)?,
                    )?;
                    j.reserve(
                        Layout::array::<&str>(rows.len().max(4))
                            .map_err(|_| Failure::Arithmetic)?,
                    )?;
                }
                Block::Warnings { .. } => {}
                _ => return Err(Failure::Model),
            }
        }
    }
    let node = tree_node::<String, ()>()?;
    j.reserve(
        Layout::from_size_align(mul(keys, node.size())?, node.align())
            .map_err(|_| Failure::Arithmetic)?,
    )?;
    Ok(())
}

struct FixedWriter {
    bytes: Vec<u8>,
    capacity: usize,
}
impl std::io::Write for FixedWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.capacity - self.bytes.len() {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
/// No naked Vec getter. Original construction payment remains attached until
/// the real Open receiver has admitted the SAME backing and its controls.
pub(super) struct OriginalDocumentLoans<L> {
    _loans: Vec<L>,
    _backing: Option<L>,
}
pub(super) struct EncodedOpen<L> {
    bytes: Vec<u8>,
    _original: OriginalDocumentLoans<L>,
}
impl<L> AsRef<[u8]> for EncodedOpen<L> {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
impl<L> EncodedOpen<L> {
    /// Actual allocation extent, not a caller hint or serialized invoice.
    pub(super) fn allocated_capacity(&self) -> usize {
        self.bytes.capacity()
    }
}
impl<'a, C: ParquetCaptureFunding> OpenModel<'a, C> {
    pub(super) fn encode(mut self, payload_limit: u64) -> Result<EncodedOpen<C::Loan>> {
        validation_workspace(&self.value, &mut self.journal)?;
        self.value.validate().map_err(|error| {
            drop(error);
            Failure::Model
        })?;
        self.journal.live()?;
        let limit = usize::try_from(payload_limit).map_err(|_| Failure::Arithmetic)?;
        let capacity = encoded_len(&self.value, limit)?;
        let bytes = self.journal.vec::<u8>(capacity)?;
        let mut writer = FixedWriter { bytes, capacity };
        serde_json::to_writer(&mut writer, &self.value).map_err(|error| {
            drop(error);
            Failure::Encoding
        })?;
        if writer.bytes.len() != capacity {
            return Err(Failure::Encoding);
        }
        self.journal.live()?;
        drop(self.value);
        let Journal {
            funding: _,
            loans,
            backing,
        } = self.journal;
        Ok(EncodedOpen {
            bytes: writer.bytes,
            _original: OriginalDocumentLoans {
                _loans: loans,
                _backing: backing,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    struct Ledger {
        used: AtomicUsize,
        limit: AtomicUsize,
        live: AtomicBool,
    }
    struct Loan {
        ledger: Arc<Ledger>,
        bytes: usize,
    }
    impl Drop for Loan {
        fn drop(&mut self) {
            assert!(self.ledger.used.fetch_sub(self.bytes, Ordering::SeqCst) >= self.bytes);
        }
    }
    struct Funding(Arc<Ledger>);
    impl Funding {
        fn new() -> Self {
            Self(Arc::new(Ledger {
                used: AtomicUsize::new(0),
                limit: AtomicUsize::new(128 * 1024 * 1024),
                live: AtomicBool::new(true),
            }))
        }
        fn used(&self) -> usize {
            self.0.used.load(Ordering::SeqCst)
        }
    }
    impl ParquetCaptureFunding for Funding {
        type Loan = Loan;
        type Error = ();
        fn check_live(&self) -> std::result::Result<(), ()> {
            self.0.live.load(Ordering::SeqCst).then_some(()).ok_or(())
        }
        fn reserve_working(&self, layout: Layout) -> std::result::Result<Loan, ()> {
            self.check_live()?;
            self.0
                .used
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |used| {
                    used.checked_add(layout.size())
                        .filter(|n| *n <= self.0.limit.load(Ordering::SeqCst))
                })
                .map_err(|_| ())?;
            Ok(Loan {
                ledger: self.0.clone(),
                bytes: layout.size(),
            })
        }
        fn reserve_retained(&self, layout: Layout) -> std::result::Result<Loan, ()> {
            self.reserve_working(layout)
        }
    }
    // This is a neutral constructor fixture, not a native Source/Job/profile.
    // Production is reached only through the actual original HDFS range input.
    struct Fixture;
    impl prisena_parquet::ParquetRandomAccess for Fixture {
        fn len(&self) -> u64 {
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../../../test-data/prisena-demo.parquet"
            ))
            .len() as u64
        }
        fn read_range(
            &self,
            range: std::ops::Range<u64>,
        ) -> prisena_parquet::ParquetRangeFuture<'_> {
            Box::pin(async move {
                let bytes = include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../../../test-data/prisena-demo.parquet"
                ));
                Ok(bytes::Bytes::from_static(
                    &bytes[range.start as usize..range.end as usize],
                ))
            })
        }
    }
    fn capture(funding: &Funding) -> FundedParquetSubject<Loan> {
        let runtime =
            prisena_plugin_sdk::plugin_support::current_thread_runtime("paid-document-fixture")
                .unwrap();
        runtime
            .block_on(
                prisena_parquet::capture_funding::capture_from_random_access(
                    &Fixture,
                    prisena_parquet::capture_funding::CaptureProvenance {
                        source_name: "fixture.parquet",
                        source_path: "fixture:paid-document",
                        source_revision: "fixture-only",
                        modified_at: "2026-11-05T00:00:00Z",
                    },
                    1,
                    &prisena_parquet::ParquetOpenBudget::default(),
                    funding,
                ),
            )
            .unwrap()
    }
    fn account(capture: &FundedParquetSubject<Loan>) -> OpenAccount {
        OpenAccount {
            retained_bytes: capture.semantic_retained_bytes(),
            counts: capture.structure_counts(),
        }
    }
    #[test]
    fn named_paid_hdfs_document_matches_the_real_ordinary_models_without_raw_schema_extraction() {
        let funding = Funding::new();
        let capture = capture(&funding);
        let a = account(&capture);
        let before = funding.used();
        let model = build(&capture, &funding, &a).unwrap();
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../test-data/prisena-demo.parquet");
        let (ordinary, _) = prisena_parquet::inspect_parquet_file_with_policy(
            &path,
            1,
            &prisena_parquet::ParquetOpenBudget::default(),
        )
        .unwrap();
        let schema = prisena_parquet::parquet_arrow_schema(&ordinary).unwrap();
        let expected = OpenDocumentResultV1::new(
            super::super::document_overview(
                capture.overview(),
                &schema,
                &crate::metadata_tables(&ordinary),
            ),
            super::super::open_document(capture.overview(), &schema, &a, None),
        );
        assert_eq!(model.value, expected);
        let encoded = model.encode(16 * 1024 * 1024).unwrap();
        assert_eq!(encoded.allocated_capacity(), encoded.as_ref().len());
        assert_eq!(
            serde_json::from_slice::<OpenDocumentResultV1>(encoded.as_ref()).unwrap(),
            expected
        );
        assert!(funding.used() > before);
        drop(encoded);
        assert_eq!(funding.used(), before);
        drop(capture);
        assert_eq!(funding.used(), 0);
    }
    #[test]
    fn original_capacity_and_cancellation_refuse_without_retiring_the_capture() {
        let funding = Funding::new();
        let capture = capture(&funding);
        let a = account(&capture);
        let before = funding.used();
        funding.0.limit.store(before, Ordering::SeqCst);
        assert!(matches!(
            build(&capture, &funding, &a),
            Err(Failure::Original)
        ));
        assert_eq!(funding.used(), before);
        funding.0.limit.store(128 * 1024 * 1024, Ordering::SeqCst);
        let model = build(&capture, &funding, &a).unwrap();
        funding.0.live.store(false, Ordering::SeqCst);
        assert!(matches!(
            model.encode(16 * 1024 * 1024),
            Err(Failure::Original)
        ));
        assert_eq!(funding.used(), before);
        drop(capture);
        assert_eq!(funding.used(), 0);
    }
    #[test]
    fn output_limit_and_utf8_cleaning_keep_the_same_original_payment_and_visible_semantics() {
        let funding = Funding::new();
        let capture = capture(&funding);
        let a = account(&capture);
        let before = funding.used();
        let model = build(&capture, &funding, &a).unwrap();
        assert!(model.encode(1).is_err());
        assert_eq!(funding.used(), before);
        let mut j = Journal::new(&funding);
        for text in ["", "prefix\u{0000}尾部", "a\n\rb\t", &"長い名前".repeat(80)] {
            assert_eq!(j.label(text).unwrap(), super::super::label_of(text));
            assert_eq!(j.text(text).unwrap(), super::super::text_of(text));
        }
        drop(j);
        assert_eq!(funding.used(), before);
        drop(capture);
        assert_eq!(funding.used(), 0);
    }

    #[test]
    fn paid_summary_tokens_preserve_codec_levels_and_the_existing_text_window() {
        let funding = Funding::new();
        let mut journal = Journal::new(&funding);
        let long = format!("{}\n{}", "a".repeat(300), "尾部".repeat(1800));
        for input in ["ZSTD(ZstdLevel(1))", "PLAIN", &long] {
            assert_eq!(
                token(&mut journal, input).unwrap(),
                super::super::summary_token(input)
            );
        }
        drop(journal);
        assert_eq!(funding.used(), 0);
    }
}
