//! Typed projection of an already decoded, bounded Paimon metadata datum.
//!
//! The caller prepays the source Datum, schema, every copied collection/string,
//! typed output and failure before entry. These requested-storage ceilings are
//! not a Complete admission token, allocator bound or original P/W bill. This
//! module performs no I/O, path resolution, active-set reconciliation or rows.
//! Unknown writer fields are refused even when their current value is null.

use crate::avro::{AvroSchema, Datum, Field, Node};
use crate::manifest::{BinaryTableStats, DataFileMeta, FileKind, ManifestEntry, ManifestListEntry};
use std::{fmt, mem::size_of};

pub const MAX_NORMALIZED_FIELD_BYTES: usize = 64 * 1024;
pub const MAX_NORMALIZED_ITEMS: usize = 4096;
pub const MAX_NORMALIZED_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NormalizeError {
    Missing(&'static str),
    SchemaType(&'static str),
    DatumType(&'static str),
    UnknownField,
    Null(&'static str),
    Value(&'static str),
    Limit(&'static str),
    Allocation,
}
impl fmt::Display for NormalizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Paimon metadata normalization refused: {self:?}")
    }
}
impl std::error::Error for NormalizeError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeletionVectorRange {
    pub data_file_name: String,
    pub offset: i32,
    pub length: i32,
    pub cardinality: Option<i64>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlobalIndex {
    pub row_range_start: i64,
    pub row_range_end: i64,
    pub index_field_id: i32,
    pub extra_field_ids: Option<Vec<Option<i32>>>,
    /// Original opaque metadata, not normalized index payloads.
    pub index_meta: Option<Vec<u8>>,
    pub source_meta: Option<Vec<u8>>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IndexManifestEntry {
    pub version: i32,
    pub kind: FileKind,
    pub partition: Vec<u8>,
    pub bucket: i32,
    pub index_type: String,
    pub file_name: String,
    pub file_size: i64,
    pub row_count: i64,
    /// Null array, empty array and null item retain different representations.
    pub deletion_vector_ranges: Option<Vec<Option<DeletionVectorRange>>>,
    pub external_path: Option<String>,
    pub global_index: Option<GlobalIndex>,
}

const LIST: &[&str] = &[
    "_VERSION",
    "_FILE_NAME",
    "_FILE_SIZE",
    "_NUM_ADDED_FILES",
    "_NUM_DELETED_FILES",
    "_PARTITION_STATS",
    "_SCHEMA_ID",
    "_MIN_BUCKET",
    "_MAX_BUCKET",
    "_MIN_LEVEL",
    "_MAX_LEVEL",
    "_MIN_ROW_ID",
    "_MAX_ROW_ID",
    "_TOTAL_BUCKETS",
    "_EXTRA_FILES",
];
const ENTRY: &[&str] = &[
    "_VERSION",
    "_KIND",
    "_PARTITION",
    "_BUCKET",
    "_TOTAL_BUCKETS",
    "_FILE",
];
const FILE: &[&str] = &[
    "_FILE_NAME",
    "_FILE_SIZE",
    "_ROW_COUNT",
    "_MIN_KEY",
    "_MAX_KEY",
    "_KEY_STATS",
    "_VALUE_STATS",
    "_MIN_SEQUENCE_NUMBER",
    "_MAX_SEQUENCE_NUMBER",
    "_SCHEMA_ID",
    "_LEVEL",
    "_EXTRA_FILES",
    "_CREATION_TIME",
    "_DELETE_ROW_COUNT",
    "_EMBEDDED_FILE_INDEX",
    "_FILE_SOURCE",
    "_VALUE_STATS_COLS",
    "_EXTERNAL_PATH",
    "_FIRST_ROW_ID",
    "_WRITE_COLS",
    "_WRITE_COLS_SEQUENCES",
];
const STATS: &[&str] = &["_MIN_VALUES", "_MAX_VALUES", "_NULL_COUNTS"];
const INDEX: &[&str] = &[
    "_VERSION",
    "_KIND",
    "_PARTITION",
    "_BUCKET",
    "_INDEX_TYPE",
    "_FILE_NAME",
    "_FILE_SIZE",
    "_ROW_COUNT",
    "_DELETIONS_VECTORS_RANGES",
    "_DELETION_VECTORS_RANGES",
    "_EXTERNAL_PATH",
    "_GLOBAL_INDEX",
];
const RANGE: &[&str] = &["f0", "f1", "f2", "_CARDINALITY"];
const GLOBAL: &[&str] = &[
    "_ROW_RANGE_START",
    "_ROW_RANGE_END",
    "_INDEX_FIELD_ID",
    "_EXTRA_FIELD_IDS",
    "_INDEX_META",
    "_SOURCE_META",
];

struct Budget {
    bytes: usize,
    items: usize,
}
impl Budget {
    fn new<T>() -> Self {
        Self {
            bytes: size_of::<T>(),
            items: 0,
        }
    }
    fn charge(&mut self, bytes: usize) -> Result<(), NormalizeError> {
        self.bytes = self
            .bytes
            .checked_add(bytes)
            .filter(|value| *value <= MAX_NORMALIZED_BYTES)
            .ok_or(NormalizeError::Limit("requested output storage"))?;
        Ok(())
    }
    fn vector<T>(&mut self, count: usize) -> Result<Vec<T>, NormalizeError> {
        self.items = self
            .items
            .checked_add(count)
            .filter(|value| *value <= MAX_NORMALIZED_ITEMS)
            .ok_or(NormalizeError::Limit("aggregate collection items"))?;
        self.charge(
            count
                .checked_mul(size_of::<T>())
                .ok_or(NormalizeError::Limit("requested output storage"))?,
        )?;
        let mut result = Vec::new();
        result
            .try_reserve_exact(count)
            .map_err(|_| NormalizeError::Allocation)?;
        Ok(result)
    }
    fn bytes(&mut self, bytes: &[u8]) -> Result<Vec<u8>, NormalizeError> {
        if bytes.len() > MAX_NORMALIZED_FIELD_BYTES {
            return Err(NormalizeError::Limit("field bytes"));
        }
        self.charge(bytes.len())?;
        let mut result = Vec::new();
        result
            .try_reserve_exact(bytes.len())
            .map_err(|_| NormalizeError::Allocation)?;
        result.extend_from_slice(bytes);
        Ok(result)
    }
    fn string(&mut self, value: &str) -> Result<String, NormalizeError> {
        if value.len() > MAX_NORMALIZED_FIELD_BYTES {
            return Err(NormalizeError::Limit("field bytes"));
        }
        self.charge(value.len())?;
        let mut result = String::new();
        result
            .try_reserve_exact(value.len())
            .map_err(|_| NormalizeError::Allocation)?;
        result.push_str(value);
        Ok(result)
    }
}

fn inner(node: &Node) -> &Node {
    if let Node::Nullable { value, .. } = node {
        value
    } else {
        node
    }
}
fn null(node: &Node, datum: &Datum<'_>, field: &'static str) -> Result<bool, NormalizeError> {
    if matches!(datum, Datum::Null) {
        if !matches!(node, Node::Nullable { .. } | Node::Null) {
            return Err(NormalizeError::Null(field));
        }
        return Ok(true);
    }
    Ok(false)
}
#[derive(Clone, Copy)]
enum Primitive {
    Int,
    Long,
    Bytes,
    String,
}
fn primitive(node: &Node, expected: Primitive, field: &'static str) -> Result<(), NormalizeError> {
    if !matches!(
        (inner(node), expected),
        (Node::Int, Primitive::Int)
            | (Node::Long, Primitive::Long)
            | (Node::Bytes, Primitive::Bytes)
            | (Node::String, Primitive::String)
    ) {
        return Err(NormalizeError::SchemaType(field));
    }
    Ok(())
}
fn record_schema<'s>(node: &'s Node, allowed: &[&str]) -> Result<&'s [Field], NormalizeError> {
    let Node::Record(fields) = inner(node) else {
        return Err(NormalizeError::SchemaType("record"));
    };
    if fields
        .iter()
        .any(|field| !allowed.contains(&field.name.as_str()))
    {
        return Err(NormalizeError::UnknownField);
    }
    Ok(fields)
}
struct Record<'s, 'd, 'a> {
    node: &'s Node,
    datum: &'d Datum<'a>,
}
impl<'s, 'd, 'a> Record<'s, 'd, 'a> {
    fn new(node: &'s Node, datum: &'d Datum<'a>, allowed: &[&str]) -> Result<Self, NormalizeError> {
        let fields = record_schema(node, allowed)?;
        let Datum::Record(values) = datum else {
            return Err(NormalizeError::DatumType("record"));
        };
        if values.len() != fields.len() {
            return Err(NormalizeError::DatumType("record arity"));
        }
        Ok(Self {
            node: inner(node),
            datum,
        })
    }
    fn optional(&self, field: &'static str) -> Option<(&'s Node, &'d Datum<'a>)> {
        self.node.field(self.datum, field)
    }
    fn required(&self, field: &'static str) -> Result<(&'s Node, &'d Datum<'a>), NormalizeError> {
        self.optional(field).ok_or(NormalizeError::Missing(field))
    }
    fn int(&self, field: &'static str) -> Result<i32, NormalizeError> {
        int(self.required(field)?, field)
    }
    fn long(&self, field: &'static str) -> Result<i64, NormalizeError> {
        long(self.required(field)?, field)
    }
    fn string(&self, field: &'static str, budget: &mut Budget) -> Result<String, NormalizeError> {
        string(self.required(field)?, field, budget)
    }
    fn bytes(&self, field: &'static str, budget: &mut Budget) -> Result<Vec<u8>, NormalizeError> {
        bytes(self.required(field)?, field, budget)
    }
    fn optional_int(&self, field: &'static str) -> Result<Option<i32>, NormalizeError> {
        optional(self.optional(field), field, Primitive::Int, |pair| {
            int(pair, field)
        })
    }
    fn optional_long(&self, field: &'static str) -> Result<Option<i64>, NormalizeError> {
        optional(self.optional(field), field, Primitive::Long, |pair| {
            long(pair, field)
        })
    }
    fn optional_string(
        &self,
        field: &'static str,
        budget: &mut Budget,
    ) -> Result<Option<String>, NormalizeError> {
        optional(self.optional(field), field, Primitive::String, |pair| {
            string(pair, field, budget)
        })
    }
    fn optional_bytes(
        &self,
        field: &'static str,
        budget: &mut Budget,
    ) -> Result<Option<Vec<u8>>, NormalizeError> {
        optional(self.optional(field), field, Primitive::Bytes, |pair| {
            bytes(pair, field, budget)
        })
    }
}
type Pair<'s, 'd, 'a> = (&'s Node, &'d Datum<'a>);
fn optional<'s, 'd, 'a, T>(
    pair: Option<Pair<'s, 'd, 'a>>,
    field: &'static str,
    expected: Primitive,
    parse: impl FnOnce(Pair<'s, 'd, 'a>) -> Result<T, NormalizeError>,
) -> Result<Option<T>, NormalizeError> {
    let Some((node, datum)) = pair else {
        return Ok(None);
    };
    primitive(node, expected, field)?;
    if null(node, datum, field)? {
        Ok(None)
    } else {
        parse((node, datum)).map(Some)
    }
}
fn int((node, datum): Pair<'_, '_, '_>, field: &'static str) -> Result<i32, NormalizeError> {
    primitive(node, Primitive::Int, field)?;
    if let Datum::Int(value) = datum {
        Ok(*value)
    } else {
        Err(NormalizeError::DatumType(field))
    }
}
fn long((node, datum): Pair<'_, '_, '_>, field: &'static str) -> Result<i64, NormalizeError> {
    primitive(node, Primitive::Long, field)?;
    if let Datum::Long(value) = datum {
        Ok(*value)
    } else {
        Err(NormalizeError::DatumType(field))
    }
}
fn string(
    (node, datum): Pair<'_, '_, '_>,
    field: &'static str,
    budget: &mut Budget,
) -> Result<String, NormalizeError> {
    primitive(node, Primitive::String, field)?;
    if let Datum::String(value) = datum {
        budget.string(value)
    } else {
        Err(NormalizeError::DatumType(field))
    }
}
fn bytes(
    (node, datum): Pair<'_, '_, '_>,
    field: &'static str,
    budget: &mut Budget,
) -> Result<Vec<u8>, NormalizeError> {
    primitive(node, Primitive::Bytes, field)?;
    if let Datum::Bytes(value) = datum {
        budget.bytes(value)
    } else {
        Err(NormalizeError::DatumType(field))
    }
}
fn array_schema<'s>(
    node: &'s Node,
    expected: Primitive,
    field: &'static str,
) -> Result<&'s Node, NormalizeError> {
    let Node::Array(item) = inner(node) else {
        return Err(NormalizeError::SchemaType(field));
    };
    primitive(item, expected, field)?;
    Ok(item)
}
fn array<'s, 'd, 'a>(
    (node, datum): Pair<'s, 'd, 'a>,
    expected: Primitive,
    field: &'static str,
) -> Result<(&'s Node, &'d [Datum<'a>]), NormalizeError> {
    let item = array_schema(node, expected, field)?;
    if let Datum::Array(values) = datum {
        Ok((item, values))
    } else {
        Err(NormalizeError::DatumType(field))
    }
}
fn strings(
    pair: Pair<'_, '_, '_>,
    field: &'static str,
    budget: &mut Budget,
) -> Result<Vec<String>, NormalizeError> {
    let (item, values) = array(pair, Primitive::String, field)?;
    let mut result = budget.vector(values.len())?;
    for value in values {
        result.push(string((item, value), field, budget)?);
    }
    Ok(result)
}
fn optional_strings(
    record: &Record<'_, '_, '_>,
    field: &'static str,
    budget: &mut Budget,
) -> Result<Option<Vec<String>>, NormalizeError> {
    let Some((node, datum)) = record.optional(field) else {
        return Ok(None);
    };
    array_schema(node, Primitive::String, field)?;
    if null(node, datum, field)? {
        Ok(None)
    } else {
        strings((node, datum), field, budget).map(Some)
    }
}
fn optional_longs(
    record: &Record<'_, '_, '_>,
    field: &'static str,
    budget: &mut Budget,
) -> Result<Option<Vec<i64>>, NormalizeError> {
    let Some((node, datum)) = record.optional(field) else {
        return Ok(None);
    };
    array_schema(node, Primitive::Long, field)?;
    if null(node, datum, field)? {
        return Ok(None);
    }
    let (item, values) = array((node, datum), Primitive::Long, field)?;
    let mut result = budget.vector(values.len())?;
    for value in values {
        result.push(long((item, value), field)?);
    }
    Ok(Some(result))
}
fn schema_field<'s>(
    fields: &'s [Field],
    name: &'static str,
    required: bool,
) -> Result<Option<&'s Node>, NormalizeError> {
    let result = fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| &field.node);
    if required && result.is_none() {
        return Err(NormalizeError::Missing(name));
    }
    Ok(result)
}
fn check_schema_field(
    fields: &[Field],
    name: &'static str,
    required: bool,
    expected: Primitive,
) -> Result<(), NormalizeError> {
    if let Some(node) = schema_field(fields, name, required)? {
        if required && matches!(node, Node::Nullable { .. }) {
            return Err(NormalizeError::SchemaType(name));
        }
        primitive(node, expected, name)?;
    }
    Ok(())
}
fn stats_schema(node: &Node) -> Result<(), NormalizeError> {
    let fields = record_schema(node, STATS)?;
    for name in ["_MIN_VALUES", "_MAX_VALUES"] {
        check_schema_field(fields, name, true, Primitive::Bytes)?;
    }
    if let Some(counts) = schema_field(fields, "_NULL_COUNTS", false)? {
        array_schema(counts, Primitive::Long, "_NULL_COUNTS")?;
    }
    Ok(())
}
fn stats(
    pair: Option<Pair<'_, '_, '_>>,
    budget: &mut Budget,
) -> Result<Option<BinaryTableStats>, NormalizeError> {
    let Some((node, datum)) = pair else {
        return Ok(None);
    };
    stats_schema(node)?;
    if null(node, datum, "statistics record")? {
        return Ok(None);
    }
    let record = Record::new(node, datum, STATS)?;
    let null_counts = match record.optional("_NULL_COUNTS") {
        None => None,
        Some((node, datum)) if null(node, datum, "_NULL_COUNTS")? => None,
        Some(pair) => {
            let (item, values) = array(pair, Primitive::Long, "_NULL_COUNTS")?;
            let mut result = budget.vector(values.len())?;
            for value in values {
                result.push(if null(item, value, "_NULL_COUNTS item")? {
                    None
                } else {
                    Some(long((item, value), "_NULL_COUNTS item")?)
                });
            }
            Some(result)
        }
    };
    Ok(Some(BinaryTableStats {
        min_values: record.bytes("_MIN_VALUES", budget)?,
        max_values: record.bytes("_MAX_VALUES", budget)?,
        null_counts,
    }))
}
fn kind(value: i32) -> Result<FileKind, NormalizeError> {
    match value {
        0 => Ok(FileKind::Add),
        1 => Ok(FileKind::Delete),
        _ => Err(NormalizeError::Value("_KIND")),
    }
}

/// Copy all 15 known list declarations; reconciliation validates their values.
pub fn normalize_list(
    schema: &AvroSchema,
    datum: &Datum<'_>,
) -> Result<ManifestListEntry, NormalizeError> {
    validate_list_schema(schema)?;
    let record = Record::new(schema.root(), datum, LIST)?;
    let mut budget = Budget::new::<ManifestListEntry>();
    Ok(ManifestListEntry {
        version: record.int("_VERSION")?,
        file_name: record.string("_FILE_NAME", &mut budget)?,
        file_size: record.long("_FILE_SIZE")?,
        num_added_files: record.long("_NUM_ADDED_FILES")?,
        num_deleted_files: record.long("_NUM_DELETED_FILES")?,
        partition_stats: stats(record.optional("_PARTITION_STATS"), &mut budget)?,
        schema_id: record.long("_SCHEMA_ID")?,
        min_bucket: record.optional_int("_MIN_BUCKET")?,
        max_bucket: record.optional_int("_MAX_BUCKET")?,
        min_level: record.optional_int("_MIN_LEVEL")?,
        max_level: record.optional_int("_MAX_LEVEL")?,
        min_row_id: record.optional_long("_MIN_ROW_ID")?,
        max_row_id: record.optional_long("_MAX_ROW_ID")?,
        total_buckets: record.optional_int("_TOTAL_BUCKETS")?,
        extra_files: optional_strings(&record, "_EXTRA_FILES", &mut budget)?,
    })
}
fn data_file(pair: Pair<'_, '_, '_>, budget: &mut Budget) -> Result<DataFileMeta, NormalizeError> {
    let record = Record::new(pair.0, pair.1, FILE)?;
    Ok(DataFileMeta {
        file_name: record.string("_FILE_NAME", budget)?,
        file_size: record.long("_FILE_SIZE")?,
        row_count: record.long("_ROW_COUNT")?,
        min_key: record.bytes("_MIN_KEY", budget)?,
        max_key: record.bytes("_MAX_KEY", budget)?,
        key_stats: stats(record.optional("_KEY_STATS"), budget)?,
        value_stats: stats(record.optional("_VALUE_STATS"), budget)?,
        min_sequence_number: record.long("_MIN_SEQUENCE_NUMBER")?,
        max_sequence_number: record.long("_MAX_SEQUENCE_NUMBER")?,
        schema_id: record.long("_SCHEMA_ID")?,
        level: record.int("_LEVEL")?,
        extra_files: strings(record.required("_EXTRA_FILES")?, "_EXTRA_FILES", budget)?,
        creation_time_millis: record.optional_long("_CREATION_TIME")?,
        delete_row_count: record.optional_long("_DELETE_ROW_COUNT")?,
        embedded_index: record.optional_bytes("_EMBEDDED_FILE_INDEX", budget)?,
        file_source: record.optional_int("_FILE_SOURCE")?,
        value_stats_cols: optional_strings(&record, "_VALUE_STATS_COLS", budget)?,
        external_path: record.optional_string("_EXTERNAL_PATH", budget)?,
        first_row_id: record.optional_long("_FIRST_ROW_ID")?,
        write_cols: optional_strings(&record, "_WRITE_COLS", budget)?,
        write_cols_sequences: optional_longs(&record, "_WRITE_COLS_SEQUENCES", budget)?,
    })
}
/// Copy every known entry and DataFileMeta field; grants no active-set authority.
pub fn normalize_entry(
    schema: &AvroSchema,
    datum: &Datum<'_>,
) -> Result<ManifestEntry, NormalizeError> {
    validate_entry_schema(schema)?;
    let record = Record::new(schema.root(), datum, ENTRY)?;
    let mut budget = Budget::new::<ManifestEntry>();
    Ok(ManifestEntry {
        version: record.int("_VERSION")?,
        kind: kind(record.int("_KIND")?)?,
        partition: record.bytes("_PARTITION", &mut budget)?,
        bucket: record.int("_BUCKET")?,
        total_buckets: record.int("_TOTAL_BUCKETS")?,
        file: data_file(record.required("_FILE")?, &mut budget)?,
    })
}

fn range_schema(node: &Node) -> Result<(), NormalizeError> {
    let fields = record_schema(node, RANGE)?;
    check_schema_field(fields, "f0", true, Primitive::String)?;
    for name in ["f1", "f2"] {
        check_schema_field(fields, name, true, Primitive::Int)?;
    }
    check_schema_field(fields, "_CARDINALITY", false, Primitive::Long)
}
fn ranges(
    pair: Option<Pair<'_, '_, '_>>,
    budget: &mut Budget,
) -> Result<Option<Vec<Option<DeletionVectorRange>>>, NormalizeError> {
    let Some((node, datum)) = pair else {
        return Ok(None);
    };
    let Node::Array(item) = inner(node) else {
        return Err(NormalizeError::SchemaType("DV ranges"));
    };
    range_schema(item)?;
    if null(node, datum, "DV ranges")? {
        return Ok(None);
    }
    let Datum::Array(values) = datum else {
        return Err(NormalizeError::DatumType("DV ranges"));
    };
    let mut result = budget.vector(values.len())?;
    for value in values {
        if null(item, value, "DV range item")? {
            result.push(None);
            continue;
        }
        let record = Record::new(item, value, RANGE)?;
        result.push(Some(DeletionVectorRange {
            data_file_name: record.string("f0", budget)?,
            offset: record.int("f1")?,
            length: record.int("f2")?,
            cardinality: record.optional_long("_CARDINALITY")?,
        }));
    }
    Ok(Some(result))
}
fn global(
    pair: Option<Pair<'_, '_, '_>>,
    budget: &mut Budget,
) -> Result<Option<GlobalIndex>, NormalizeError> {
    let Some((node, datum)) = pair else {
        return Ok(None);
    };
    global_schema(node)?;
    if null(node, datum, "global index")? {
        return Ok(None);
    }
    let record = Record::new(node, datum, GLOBAL)?;
    let extra_field_ids = match record.optional("_EXTRA_FIELD_IDS") {
        None => None,
        Some((node, datum)) if null(node, datum, "_EXTRA_FIELD_IDS")? => None,
        Some(pair) => {
            let (item, values) = array(pair, Primitive::Int, "_EXTRA_FIELD_IDS")?;
            let mut result = budget.vector(values.len())?;
            for value in values {
                result.push(if null(item, value, "extra field ID item")? {
                    None
                } else {
                    Some(int((item, value), "extra field ID item")?)
                });
            }
            Some(result)
        }
    };
    Ok(Some(GlobalIndex {
        row_range_start: record.long("_ROW_RANGE_START")?,
        row_range_end: record.long("_ROW_RANGE_END")?,
        index_field_id: record.int("_INDEX_FIELD_ID")?,
        extra_field_ids,
        index_meta: record.optional_bytes("_INDEX_META", budget)?,
        source_meta: record.optional_bytes("_SOURCE_META", budget)?,
    }))
}
/// Preserve the official index record, including opaque global index metadata.
pub fn normalize_index(
    schema: &AvroSchema,
    datum: &Datum<'_>,
) -> Result<IndexManifestEntry, NormalizeError> {
    validate_index_schema(schema)?;
    let record = Record::new(schema.root(), datum, INDEX)?;
    let canonical = record.optional("_DELETIONS_VECTORS_RANGES");
    let legacy = record.optional("_DELETION_VECTORS_RANGES");
    if canonical.is_some() && legacy.is_some() {
        return Err(NormalizeError::Value("ambiguous DV range aliases"));
    }
    let mut budget = Budget::new::<IndexManifestEntry>();
    Ok(IndexManifestEntry {
        version: record.int("_VERSION")?,
        kind: kind(record.int("_KIND")?)?,
        partition: record.bytes("_PARTITION", &mut budget)?,
        bucket: record.int("_BUCKET")?,
        index_type: record.string("_INDEX_TYPE", &mut budget)?,
        file_name: record.string("_FILE_NAME", &mut budget)?,
        file_size: record.long("_FILE_SIZE")?,
        row_count: record.long("_ROW_COUNT")?,
        deletion_vector_ranges: ranges(canonical.or(legacy), &mut budget)?,
        external_path: record.optional_string("_EXTERNAL_PATH", &mut budget)?,
        global_index: global(record.optional("_GLOBAL_INDEX"), &mut budget)?,
    })
}

fn required_array(
    fields: &[Field],
    name: &'static str,
    item: Primitive,
) -> Result<(), NormalizeError> {
    let node = schema_field(fields, name, true)?.ok_or(NormalizeError::Missing(name))?;
    if matches!(node, Node::Nullable { .. }) {
        return Err(NormalizeError::SchemaType(name));
    }
    array_schema(node, item, name)?;
    Ok(())
}
fn optional_array(
    fields: &[Field],
    name: &'static str,
    item: Primitive,
) -> Result<(), NormalizeError> {
    if let Some(node) = schema_field(fields, name, false)? {
        array_schema(node, item, name)?;
    }
    Ok(())
}
fn file_schema(node: &Node) -> Result<(), NormalizeError> {
    if matches!(node, Node::Nullable { .. }) {
        return Err(NormalizeError::SchemaType("_FILE"));
    }
    let fields = record_schema(node, FILE)?;
    check_schema_field(fields, "_FILE_NAME", true, Primitive::String)?;
    for name in [
        "_FILE_SIZE",
        "_ROW_COUNT",
        "_MIN_SEQUENCE_NUMBER",
        "_MAX_SEQUENCE_NUMBER",
        "_SCHEMA_ID",
    ] {
        check_schema_field(fields, name, true, Primitive::Long)?;
    }
    for name in ["_MIN_KEY", "_MAX_KEY"] {
        check_schema_field(fields, name, true, Primitive::Bytes)?;
    }
    for name in ["_KEY_STATS", "_VALUE_STATS"] {
        stats_schema(schema_field(fields, name, true)?.ok_or(NormalizeError::Missing(name))?)?;
    }
    check_schema_field(fields, "_LEVEL", true, Primitive::Int)?;
    required_array(fields, "_EXTRA_FILES", Primitive::String)?;
    for name in ["_CREATION_TIME", "_DELETE_ROW_COUNT", "_FIRST_ROW_ID"] {
        check_schema_field(fields, name, false, Primitive::Long)?;
    }
    check_schema_field(fields, "_EMBEDDED_FILE_INDEX", false, Primitive::Bytes)?;
    check_schema_field(fields, "_FILE_SOURCE", false, Primitive::Int)?;
    check_schema_field(fields, "_EXTERNAL_PATH", false, Primitive::String)?;
    for name in ["_VALUE_STATS_COLS", "_WRITE_COLS"] {
        optional_array(fields, name, Primitive::String)?;
    }
    optional_array(fields, "_WRITE_COLS_SEQUENCES", Primitive::Long)
}
fn global_schema(node: &Node) -> Result<(), NormalizeError> {
    let fields = record_schema(node, GLOBAL)?;
    for name in ["_ROW_RANGE_START", "_ROW_RANGE_END"] {
        check_schema_field(fields, name, true, Primitive::Long)?;
    }
    check_schema_field(fields, "_INDEX_FIELD_ID", true, Primitive::Int)?;
    optional_array(fields, "_EXTRA_FIELD_IDS", Primitive::Int)?;
    for name in ["_INDEX_META", "_SOURCE_META"] {
        check_schema_field(fields, name, false, Primitive::Bytes)?;
    }
    Ok(())
}
/// Audit the header even when its OCF contains zero records. No fake Datum.
pub fn validate_list_schema(schema: &AvroSchema) -> Result<(), NormalizeError> {
    let fields = record_schema(schema.root(), LIST)?;
    check_schema_field(fields, "_VERSION", true, Primitive::Int)?;
    check_schema_field(fields, "_FILE_NAME", true, Primitive::String)?;
    for name in [
        "_FILE_SIZE",
        "_NUM_ADDED_FILES",
        "_NUM_DELETED_FILES",
        "_SCHEMA_ID",
    ] {
        check_schema_field(fields, name, true, Primitive::Long)?;
    }
    stats_schema(
        schema_field(fields, "_PARTITION_STATS", true)?
            .ok_or(NormalizeError::Missing("_PARTITION_STATS"))?,
    )?;
    for name in [
        "_MIN_BUCKET",
        "_MAX_BUCKET",
        "_MIN_LEVEL",
        "_MAX_LEVEL",
        "_TOTAL_BUCKETS",
    ] {
        check_schema_field(fields, name, false, Primitive::Int)?;
    }
    for name in ["_MIN_ROW_ID", "_MAX_ROW_ID"] {
        check_schema_field(fields, name, false, Primitive::Long)?;
    }
    optional_array(fields, "_EXTRA_FILES", Primitive::String)
}
/// Audit all required entry/file fields and every known nullable tail.
pub fn validate_entry_schema(schema: &AvroSchema) -> Result<(), NormalizeError> {
    let fields = record_schema(schema.root(), ENTRY)?;
    for name in ["_VERSION", "_KIND", "_BUCKET", "_TOTAL_BUCKETS"] {
        check_schema_field(fields, name, true, Primitive::Int)?;
    }
    check_schema_field(fields, "_PARTITION", true, Primitive::Bytes)?;
    file_schema(schema_field(fields, "_FILE", true)?.ok_or(NormalizeError::Missing("_FILE"))?)
}
/// Audit the known index family, including nullable ranges/global records.
pub fn validate_index_schema(schema: &AvroSchema) -> Result<(), NormalizeError> {
    let fields = record_schema(schema.root(), INDEX)?;
    for name in ["_VERSION", "_KIND", "_BUCKET"] {
        check_schema_field(fields, name, true, Primitive::Int)?;
    }
    check_schema_field(fields, "_PARTITION", true, Primitive::Bytes)?;
    for name in ["_INDEX_TYPE", "_FILE_NAME"] {
        check_schema_field(fields, name, true, Primitive::String)?;
    }
    for name in ["_FILE_SIZE", "_ROW_COUNT"] {
        check_schema_field(fields, name, true, Primitive::Long)?;
    }
    let canonical = schema_field(fields, "_DELETIONS_VECTORS_RANGES", false)?;
    let legacy = schema_field(fields, "_DELETION_VECTORS_RANGES", false)?;
    if canonical.is_some() && legacy.is_some() {
        return Err(NormalizeError::Value("ambiguous DV range aliases"));
    }
    if let Some(node) = canonical.or(legacy) {
        let Node::Array(item) = inner(node) else {
            return Err(NormalizeError::SchemaType("DV ranges"));
        };
        range_schema(item)?;
    }
    check_schema_field(fields, "_EXTERNAL_PATH", false, Primitive::String)?;
    if let Some(node) = schema_field(fields, "_GLOBAL_INDEX", false)? {
        global_schema(node)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "normalize_tests.rs"]
mod tests;
