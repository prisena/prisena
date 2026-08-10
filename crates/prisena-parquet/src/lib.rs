//! Parquet evidence.
//!
//! Footer overview, schema, Row Groups, Column Chunks, physical Pages, and the
//! bounded inline preview. Knows nothing about Sessions or Workspaces — the
//! kernel composes this with its siblings.

pub mod inspection;

pub use inspection::*;

use std::collections::BTreeSet;
use std::fmt::Debug;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use chrono::{DateTime, SecondsFormat, Utc};
use datafusion::parquet::arrow::arrow_reader::{
    ArrowReaderOptions, ParquetRecordBatchReaderBuilder,
};
use datafusion::parquet::basic::{ConvertedType, Repetition, Type as PhysicalType};
use datafusion::parquet::file::metadata::{PageIndexPolicy, ParquetMetaData};
use datafusion::parquet::file::statistics::{Statistics, ValueStatistics};
use datafusion::parquet::schema::types::Type as ParquetType;
use serde::Serialize;

use prisena_model::{
    CommandResult, FileStamp, ParquetSubject, coverage, file_stamp, make_scoped_id, nonnegative,
    source_revision, truncate_chars,
};

/// Offset Index evidence is retained only when the footer's own declaration
/// fits this budget, so a pathological file cannot make one Session resident.
const MAX_RETAINED_OFFSET_INDEX_BYTES: u64 = 16 * 1_024 * 1_024;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParquetOverview {
    pub session_id: String,
    pub source_name: String,
    pub source_path: String,
    pub source_revision: String,
    pub file_size: u64,
    pub parquet_version: String,
    pub created_by: String,
    pub row_count: u64,
    pub row_group_count: usize,
    pub leaf_column_count: usize,
    pub compressed_bytes: u64,
    pub uncompressed_bytes: u64,
    pub footer_bytes: u64,
    pub modified_at: String,
    pub codec_summary: Vec<String>,
    pub has_column_index: bool,
    pub has_offset_index: bool,
    pub has_bloom_filter: bool,
    pub schema: Vec<SchemaField>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaField {
    pub id: String,
    pub name: String,
    pub logical_type: String,
    pub physical_type: String,
    pub repetition: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_id: Option<i32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<SchemaField>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowGroupPage {
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub items: Vec<RowGroup>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowGroup {
    pub ordinal: usize,
    pub rows: u64,
    pub columns: usize,
    pub compressed_bytes: u64,
    pub uncompressed_bytes: u64,
    pub offset: u64,
    pub total_byte_size: u64,
    pub index_coverage: f64,
    pub bloom_coverage: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_key: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnChunkPage {
    pub row_group: usize,
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub items: Vec<ColumnChunk>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnChunk {
    pub row_group: usize,
    pub ordinal: usize,
    pub path: String,
    pub physical_type: String,
    pub logical_type: String,
    pub codec: String,
    pub encodings: Vec<String>,
    pub values: u64,
    pub null_count: Option<u64>,
    pub compressed_bytes: u64,
    pub uncompressed_bytes: u64,
    pub data_offset: i64,
    pub min: String,
    pub max: String,
    pub column_index: &'static str,
    pub offset_index: &'static str,
    pub bloom_filter: &'static str,
}

/// Read one Parquet file's footer into a subject a structure command can serve.
pub fn load_parquet_subject(path: &Path) -> CommandResult<(ParquetSubject, u64, Option<String>)> {
    let path = path
        .canonicalize()
        .map_err(|error| format!("Could not resolve selected path: {error}"))?;
    let os_metadata = path
        .metadata()
        .map_err(|error| format!("Could not inspect selected path: {error}"))?;
    if !os_metadata.is_file() {
        return Err("The selected path is not a regular file".to_string());
    }
    let stamp = file_stamp(&os_metadata)?;

    let mut file = File::open(&path)
        .map_err(|error| format!("Could not open selected Parquet file: {error}"))?;
    let footer_bytes = read_footer_size(&mut file, stamp.bytes)?;
    file.seek(SeekFrom::Start(0))
        .map_err(|error| format!("Could not rewind selected file: {error}"))?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|error| format!("The selected file is not readable Parquet: {error}"))?;
    let initial_metadata = Arc::clone(builder.metadata());
    let (metadata, offset_index_warning) = retain_bounded_offset_indexes(&path, initial_metadata);

    Ok((
        ParquetSubject {
            path,
            stamp,
            metadata,
        },
        footer_bytes,
        offset_index_warning,
    ))
}

pub fn retain_bounded_offset_indexes(
    path: &Path,
    initial_metadata: Arc<ParquetMetaData>,
) -> (Arc<ParquetMetaData>, Option<String>) {
    let declared_bytes = match declared_offset_index_bytes(&initial_metadata) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return (initial_metadata, None),
        Err(warning) => return (initial_metadata, Some(warning)),
    };
    if declared_bytes > MAX_RETAINED_OFFSET_INDEX_BYTES {
        return (
            initial_metadata,
            Some(format!(
                "Offset Index contents were not retained because the footer declares {declared_bytes} bytes, above the {MAX_RETAINED_OFFSET_INDEX_BYTES}-byte per-Session limit."
            )),
        );
    }

    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) => {
            return (
                initial_metadata,
                Some(format!(
                    "Offset Index contents could not be retained because the file could not be reopened: {error}"
                )),
            );
        }
    };
    let options = ArrowReaderOptions::new()
        .with_column_index_policy(PageIndexPolicy::Skip)
        .with_offset_index_policy(PageIndexPolicy::Optional);
    match ParquetRecordBatchReaderBuilder::try_new_with_options(file, options) {
        Ok(builder) => (Arc::clone(builder.metadata()), None),
        Err(error) => (
            initial_metadata,
            Some(format!(
                "Offset Index contents could not be retained; Page row ranges will use header evidence where possible: {error}"
            )),
        ),
    }
}

pub fn declared_offset_index_bytes(metadata: &ParquetMetaData) -> Result<Option<u64>, String> {
    let mut found = false;
    let mut total = 0_u64;
    for (row_group, group) in metadata.row_groups().iter().enumerate() {
        for (column, chunk) in group.columns().iter().enumerate() {
            if chunk.offset_index_offset().is_none() {
                continue;
            }
            found = true;
            let length = chunk.offset_index_length().ok_or_else(|| {
                format!(
                    "Offset Index contents were not retained because row group {row_group}, column {column} declares an offset without a length."
                )
            })?;
            let length = u64::try_from(length).map_err(|_| {
                format!(
                    "Offset Index contents were not retained because row group {row_group}, column {column} declares a negative length."
                )
            })?;
            total = total.checked_add(length).ok_or_else(|| {
                "Offset Index contents were not retained because their declared size overflowed."
                    .to_string()
            })?;
        }
    }
    Ok(found.then_some(total))
}

pub fn build_overview(
    path: &Path,
    stamp: FileStamp,
    footer_bytes: u64,
    metadata: &ParquetMetaData,
    session_number: u64,
) -> ParquetOverview {
    let file_metadata = metadata.file_metadata();
    let mut codecs = BTreeSet::new();
    let mut compressed_bytes = 0_u64;
    let mut uncompressed_bytes = 0_u64;
    let mut has_column_index = false;
    let mut has_offset_index = false;
    let mut has_bloom_filter = false;
    let mut external_columns = 0_usize;

    for row_group in metadata.row_groups() {
        compressed_bytes =
            compressed_bytes.saturating_add(nonnegative(row_group.compressed_size()));
        uncompressed_bytes =
            uncompressed_bytes.saturating_add(nonnegative(row_group.total_byte_size()));
        for column in row_group.columns() {
            codecs.insert(format!("{:?}", column.compression()));
            has_column_index |= column.column_index_offset().is_some();
            has_offset_index |= column.offset_index_offset().is_some();
            has_bloom_filter |= column.bloom_filter_offset().is_some();
            external_columns += usize::from(column.file_path().is_some());
        }
    }

    let mut warnings = vec![
        "Prototype mode reads the selected path directly; changing the file invalidates this session."
            .to_string(),
    ];
    if !has_bloom_filter {
        warnings.push("No Bloom filter locations are declared in the footer.".to_string());
    }
    if external_columns > 0 {
        warnings.push(format!(
            "{external_columns} column chunks reference external files; this prototype does not follow them."
        ));
    }

    let source_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let modified = path
        .metadata()
        .ok()
        .and_then(|value| value.modified().ok())
        .unwrap_or(UNIX_EPOCH);
    let root = file_metadata.schema();
    let schema = root
        .get_fields()
        .iter()
        .enumerate()
        .map(|(ordinal, field)| {
            parquet_schema_field(field.as_ref(), &format!("{ordinal}"), field.name())
        })
        .collect();

    ParquetOverview {
        session_id: make_scoped_id("session", session_number),
        source_name,
        source_path: path.display().to_string(),
        source_revision: source_revision(path, stamp),
        file_size: stamp.bytes,
        parquet_version: file_metadata.version().to_string(),
        created_by: file_metadata.created_by().unwrap_or("Unknown").to_string(),
        row_count: nonnegative(file_metadata.num_rows()),
        row_group_count: metadata.num_row_groups(),
        leaf_column_count: file_metadata.schema_descr().num_columns(),
        compressed_bytes,
        uncompressed_bytes,
        footer_bytes,
        modified_at: DateTime::<Utc>::from(modified).to_rfc3339_opts(SecondsFormat::Millis, true),
        codec_summary: codecs.into_iter().collect(),
        has_column_index,
        has_offset_index,
        has_bloom_filter,
        schema,
        warnings,
    }
}

pub fn parquet_schema_field(field: &ParquetType, id: &str, path: &str) -> SchemaField {
    let info = field.get_basic_info();
    let children = if field.is_group() {
        field
            .get_fields()
            .iter()
            .enumerate()
            .map(|(ordinal, child)| {
                let child_id = format!("{id}.{ordinal}");
                let child_path = format!("{path}.{}", child.name());
                parquet_schema_field(child.as_ref(), &child_id, &child_path)
            })
            .collect()
    } else {
        Vec::new()
    };
    let field_id = info.has_id().then(|| info.id());

    SchemaField {
        id: path.to_string(),
        name: field.name().to_string(),
        logical_type: parquet_logical_type(field),
        physical_type: parquet_physical_type(field),
        repetition: repetition_name(if info.has_repetition() {
            info.repetition()
        } else {
            Repetition::REQUIRED
        }),
        field_id,
        children,
    }
}

pub fn parquet_logical_type(field: &ParquetType) -> String {
    let info = field.get_basic_info();
    if let Some(logical) = info.logical_type_ref() {
        return format!("{logical:?}");
    }
    if info.converted_type() != ConvertedType::NONE {
        return format!("{:?}", info.converted_type());
    }
    if field.is_group() {
        "Struct".to_string()
    } else {
        format!("{:?}", field.get_physical_type())
    }
}

pub fn parquet_physical_type(field: &ParquetType) -> String {
    match field {
        ParquetType::PrimitiveType {
            physical_type: PhysicalType::FIXED_LEN_BYTE_ARRAY,
            type_length,
            ..
        } => format!("FIXED_LEN_BYTE_ARRAY({type_length})"),
        ParquetType::PrimitiveType { physical_type, .. } => format!("{physical_type:?}"),
        ParquetType::GroupType { .. } => "GROUP".to_string(),
    }
}

pub fn repetition_name(repetition: Repetition) -> String {
    format!("{repetition:?}")
}

pub fn row_group_summary(
    ordinal: usize,
    row_group: &datafusion::parquet::file::metadata::RowGroupMetaData,
) -> RowGroup {
    let columns = row_group.columns();
    let column_count = columns.len();
    let indexed = columns
        .iter()
        .filter(|column| {
            column.column_index_offset().is_some() && column.offset_index_offset().is_some()
        })
        .count();
    let bloom = columns
        .iter()
        .filter(|column| column.bloom_filter_offset().is_some())
        .count();
    let inferred_offset = columns
        .iter()
        .filter_map(|column| {
            column
                .dictionary_page_offset()
                .unwrap_or_else(|| column.data_page_offset())
                .try_into()
                .ok()
        })
        .min()
        .unwrap_or(0);
    let sort_key = row_group.sorting_columns().map(|sorting| {
        sorting
            .iter()
            .map(|column| {
                let field = usize::try_from(column.column_idx)
                    .ok()
                    .and_then(|index| columns.get(index))
                    .map(|metadata| metadata.column_path().string())
                    .unwrap_or_else(|| format!("column#{}", column.column_idx));
                format!(
                    "{} {} NULLS {}",
                    field,
                    if column.descending { "DESC" } else { "ASC" },
                    if column.nulls_first { "FIRST" } else { "LAST" }
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    });

    RowGroup {
        ordinal,
        rows: nonnegative(row_group.num_rows()),
        columns: column_count,
        compressed_bytes: nonnegative(row_group.compressed_size()),
        uncompressed_bytes: nonnegative(row_group.total_byte_size()),
        offset: row_group
            .file_offset()
            .and_then(|value| u64::try_from(value).ok())
            .unwrap_or(inferred_offset),
        total_byte_size: nonnegative(row_group.total_byte_size()),
        index_coverage: coverage(indexed, column_count),
        bloom_coverage: coverage(bloom, column_count),
        sort_key,
    }
}

pub fn column_chunk_summary(
    row_group: usize,
    ordinal: usize,
    column: &datafusion::parquet::file::metadata::ColumnChunkMetaData,
    offset_index_loaded: bool,
) -> ColumnChunk {
    let statistics = column.statistics();
    let (min, max) = statistics.map(stat_min_max).unwrap_or_default();
    let descriptor = column.column_descr();
    let logical_type = if let Some(logical) = descriptor.logical_type_ref() {
        format!("{logical:?}")
    } else if descriptor.converted_type() != ConvertedType::NONE {
        format!("{:?}", descriptor.converted_type())
    } else {
        format!("{:?}", descriptor.physical_type())
    };
    ColumnChunk {
        row_group,
        ordinal,
        path: column.column_path().string(),
        physical_type: format!("{:?}", column.column_type()),
        logical_type,
        codec: format!("{:?}", column.compression()),
        encodings: column
            .encodings()
            .map(|value| format!("{value:?}"))
            .collect(),
        values: nonnegative(column.num_values()),
        null_count: statistics.and_then(Statistics::null_count_opt),
        compressed_bytes: nonnegative(column.compressed_size()),
        uncompressed_bytes: nonnegative(column.uncompressed_size()),
        data_offset: column.data_page_offset(),
        min,
        max,
        column_index: declared_availability(column.column_index_offset().is_some()),
        offset_index: index_availability(
            column.offset_index_offset().is_some(),
            offset_index_loaded,
        ),
        bloom_filter: declared_availability(column.bloom_filter_offset().is_some()),
    }
}

pub fn index_availability(present: bool, loaded: bool) -> &'static str {
    if loaded {
        "Loaded"
    } else {
        declared_availability(present)
    }
}

pub fn declared_availability(present: bool) -> &'static str {
    if present { "NotLoaded" } else { "NotPresent" }
}

pub fn stat_min_max(statistics: &Statistics) -> (String, String) {
    match statistics {
        Statistics::Boolean(values) => formatted_min_max(values),
        Statistics::Int32(values) => formatted_min_max(values),
        Statistics::Int64(values) => formatted_min_max(values),
        Statistics::Int96(values) => formatted_min_max(values),
        Statistics::Float(values) => formatted_min_max(values),
        Statistics::Double(values) => formatted_min_max(values),
        Statistics::ByteArray(values) => formatted_min_max(values),
        Statistics::FixedLenByteArray(values) => formatted_min_max(values),
    }
}

pub fn formatted_min_max<T: Debug>(values: &ValueStatistics<T>) -> (String, String) {
    let min = values
        .min_opt()
        .map(|value| truncate_chars(format!("{value:?}"), 256))
        .unwrap_or_default();
    let max = values
        .max_opt()
        .map(|value| truncate_chars(format!("{value:?}"), 256))
        .unwrap_or_default();
    (min, max)
}

pub fn read_footer_size(file: &mut File, file_bytes: u64) -> CommandResult<u64> {
    if file_bytes < 8 {
        return Err("The selected file is too short to contain a Parquet footer".to_string());
    }
    file.seek(SeekFrom::End(-8))
        .map_err(|error| format!("Could not seek to Parquet footer: {error}"))?;
    let mut tail = [0_u8; 8];
    file.read_exact(&mut tail)
        .map_err(|error| format!("Could not read Parquet footer: {error}"))?;
    let metadata_bytes = u32::from_le_bytes(tail[..4].try_into().expect("four-byte slice"));
    Ok(u64::from(metadata_bytes) + 8)
}
