//! Parquet evidence.
//!
//! Footer overview, schema, Row Groups, Column Chunks, physical Pages, and the
//! bounded inline preview. Knows nothing about Sessions or Workspaces — the
//! kernel composes this with its siblings.

mod inspection;

pub use inspection::{
    ParquetDataPreview, ParquetPageDetail, ParquetPagePage, ParquetPreviewScope, PreviewColumn,
    PreviewSemantics, RowRangeSource, get_parquet_pages, inspect_parquet_page_detail,
    preview_parquet_data, preview_referenced_parquet_data,
};

use std::collections::BTreeSet;
use std::fmt::Debug;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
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
    CommandResult, FileStamp, coverage, file_stamp, make_scoped_id, nonnegative, page_bounds,
    source_revision, truncate_chars,
};

/// Offset Index evidence is retained only when the footer's own declaration
/// fits this budget, so a pathological file cannot make one Session resident.
const MAX_RETAINED_OFFSET_INDEX_BYTES: u64 = 16 * 1_024 * 1_024;

/// One physical Parquet file a Session has authorized reads of.
///
/// A Parquet Session's subject is the file it opened. A Paimon Session mints one
/// of these only when the validated walk resolves a File Reference, which is
/// what extends containment to drill-in by construction (ADR-0026). Footer
/// representation stays private so callers cannot reproduce Parquet evidence
/// traversal outside this module.
#[derive(Clone)]
pub struct ParquetSubject {
    path: PathBuf,
    stamp: FileStamp,
    metadata: Arc<ParquetMetaData>,
}

impl ParquetSubject {
    /// The canonical path this subject opened.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether a Workspace candidate names this exact opened Revision.
    pub fn matches_revision(&self, path: &Path, stamp: FileStamp) -> bool {
        self.path == path && self.stamp == stamp
    }
}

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

/// Validate and retain one Parquet file for later structure or preview reads.
///
/// Paimon uses this interface only after its validated walk has minted the
/// corresponding File Reference. A standalone Parquet target should use
/// [`inspect_parquet_file`] so overview construction remains in this module.
pub fn load_parquet_subject(path: &Path) -> CommandResult<ParquetSubject> {
    load_parquet_subject_with_evidence(path).map(|(subject, _, _)| subject)
}

/// Open one standalone Parquet target and construct its complete overview.
pub fn inspect_parquet_file(
    path: &Path,
    session_number: u64,
) -> CommandResult<(ParquetSubject, ParquetOverview)> {
    let (subject, footer_bytes, offset_index_warning) = load_parquet_subject_with_evidence(path)?;
    let mut overview = build_overview(
        &subject.path,
        subject.stamp,
        footer_bytes,
        &subject.metadata,
        session_number,
    );
    if let Some(warning) = offset_index_warning {
        overview.warnings.push(warning);
    }
    Ok((subject, overview))
}

/// Reject later reads if the opened Parquet file's path stamp changed.
pub fn ensure_unchanged(current: &ParquetSubject) -> CommandResult<()> {
    let metadata = current
        .path
        .metadata()
        .map_err(|error| format!("The selected file is no longer accessible: {error}"))?;
    let observed = file_stamp(&metadata)?;
    if observed != current.stamp {
        return Err(
            "The selected file changed after it was opened. Use Open Latest Revision before inspecting or running SQL."
                .to_string(),
        );
    }
    Ok(())
}

/// Return one bounded Row Group evidence page without exposing footer types.
pub fn get_row_groups(
    current: &ParquetSubject,
    offset: usize,
    requested_limit: usize,
) -> CommandResult<RowGroupPage> {
    ensure_unchanged(current)?;
    let total = current.metadata.num_row_groups();
    let (start, end, effective_limit) = page_bounds(total, offset, requested_limit);
    let items = current.metadata.row_groups()[start..end]
        .iter()
        .enumerate()
        .map(|(relative, row_group)| row_group_summary(start + relative, row_group))
        .collect();

    Ok(RowGroupPage {
        offset: start,
        limit: effective_limit,
        total,
        items,
    })
}

/// Return one bounded Column Chunk evidence page without exposing footer types.
pub fn get_column_chunks(
    current: &ParquetSubject,
    row_group: usize,
    offset: usize,
    requested_limit: usize,
) -> CommandResult<ColumnChunkPage> {
    ensure_unchanged(current)?;
    let group = current
        .metadata
        .row_groups()
        .get(row_group)
        .ok_or_else(|| {
            format!(
                "Row group {row_group} does not exist (file has {} row groups)",
                current.metadata.num_row_groups()
            )
        })?;
    let total = group.num_columns();
    let (start, end, effective_limit) = page_bounds(total, offset, requested_limit);
    let items = group.columns()[start..end]
        .iter()
        .enumerate()
        .map(|(relative, column)| {
            let ordinal = start + relative;
            let offset_index_loaded = column.offset_index_offset().is_some()
                && current
                    .metadata
                    .offset_index()
                    .and_then(|groups| groups.get(row_group))
                    .and_then(|columns| columns.get(ordinal))
                    .is_some();
            column_chunk_summary(row_group, ordinal, column, offset_index_loaded)
        })
        .collect();

    Ok(ColumnChunkPage {
        row_group,
        offset: start,
        limit: effective_limit,
        total,
        items,
    })
}

fn load_parquet_subject_with_evidence(
    path: &Path,
) -> CommandResult<(ParquetSubject, u64, Option<String>)> {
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

fn retain_bounded_offset_indexes(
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

fn declared_offset_index_bytes(metadata: &ParquetMetaData) -> Result<Option<u64>, String> {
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

fn build_overview(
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

fn parquet_schema_field(field: &ParquetType, id: &str, path: &str) -> SchemaField {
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

fn parquet_logical_type(field: &ParquetType) -> String {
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

fn parquet_physical_type(field: &ParquetType) -> String {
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

fn repetition_name(repetition: Repetition) -> String {
    format!("{repetition:?}")
}

fn row_group_summary(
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

fn column_chunk_summary(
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

fn index_availability(present: bool, loaded: bool) -> &'static str {
    if loaded {
        "Loaded"
    } else {
        declared_availability(present)
    }
}

fn declared_availability(present: bool) -> &'static str {
    if present { "NotLoaded" } else { "NotPresent" }
}

fn stat_min_max(statistics: &Statistics) -> (String, String) {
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

fn formatted_min_max<T: Debug>(values: &ValueStatistics<T>) -> (String, String) {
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

fn read_footer_size(file: &mut File, file_bytes: u64) -> CommandResult<u64> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::arrow::array::Int32Array;
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::arrow::record_batch::RecordBatch;
    use datafusion::parquet::arrow::ArrowWriter;
    use datafusion::parquet::basic::{Compression, Encoding};
    use datafusion::parquet::file::properties::{WriterProperties, WriterVersion};
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_SCRATCH_FILE: AtomicU64 = AtomicU64::new(1);

    fn unique_scratch_path(stem: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "prisena-parquet-{stem}-{}-{}.parquet",
            std::process::id(),
            NEXT_SCRATCH_FILE.fetch_add(1, Ordering::Relaxed)
        ))
    }

    struct ScratchParquet(PathBuf);

    impl Drop for ScratchParquet {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn large_dictionary_fixture(data_page_size_limit: usize) -> (ScratchParquet, ParquetSubject) {
        const VALUE_COUNT: usize = 160_000;
        let scratch = ScratchParquet(unique_scratch_path("large-dictionary"));
        let schema = Arc::new(Schema::new(vec![Field::new(
            "value",
            DataType::Int32,
            false,
        )]));
        let values = Int32Array::from_iter_values(0..i32::try_from(VALUE_COUNT).unwrap());
        let batch = RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(values)])
            .expect("large dictionary fixture batch should be valid");
        let properties = WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_2_0)
            .set_compression(Compression::UNCOMPRESSED)
            .set_encoding(Encoding::PLAIN)
            .set_dictionary_enabled(true)
            .set_dictionary_page_size_limit(420_000)
            .set_data_page_size_limit(data_page_size_limit)
            .set_data_page_row_count_limit(VALUE_COUNT)
            .set_write_batch_size(1_024)
            .set_max_row_group_row_count(Some(VALUE_COUNT))
            .build();
        let file = File::create(&scratch.0).expect("large dictionary fixture should be created");
        let mut writer = ArrowWriter::try_new(file, schema, Some(properties))
            .expect("large dictionary fixture writer should open");
        writer
            .write(&batch)
            .expect("large dictionary fixture batch should write");
        writer
            .close()
            .expect("large dictionary fixture should close");
        let (subject, _) = inspect_parquet_file(&scratch.0, 32)
            .expect("large dictionary fixture should open through the evidence interface");
        (scratch, subject)
    }

    fn parquet_fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet")
    }

    fn opened(session_number: u64) -> (ParquetSubject, ParquetOverview) {
        inspect_parquet_file(&parquet_fixture(), session_number).expect("fixture should open")
    }

    #[test]
    fn inspects_real_parquet_through_the_evidence_interface() {
        let (subject, overview) = opened(1);
        assert_eq!(overview.row_count, 6_000);
        assert_eq!(overview.row_group_count, 12);
        assert_eq!(overview.leaf_column_count, 15);
        assert!(overview.has_column_index);
        assert!(overview.has_offset_index);
        assert!(overview.has_bloom_filter);
        assert!(!overview.schema.is_empty());

        let groups = get_row_groups(&subject, 0, 0).expect("Row Groups should load");
        assert_eq!(groups.total, 12);
        assert_eq!(groups.limit, 100);
        assert_eq!(groups.items.len(), 12);
        assert_eq!(groups.items[0].ordinal, 0);
        assert!(groups.items[0].rows > 0);
        assert!(groups.items[0].columns > 0);
        assert_eq!(
            groups.items[0].sort_key.as_deref(),
            Some("pickup_at ASC NULLS LAST")
        );

        let chunks = get_column_chunks(&subject, 0, 0, 0).expect("Column Chunks should load");
        assert_eq!(chunks.row_group, 0);
        assert_eq!(chunks.total, 15);
        assert_eq!(chunks.limit, 100);
        assert_eq!(chunks.items[0].ordinal, 0);
        assert!(!chunks.items[0].path.is_empty());
        assert_eq!(chunks.items[0].offset_index, "Loaded");

        let json = serde_json::to_value(overview).expect("overview should serialize");
        assert!(json.get("sourcePath").is_some());
        assert!(json.get("rowGroupCount").is_some());
        assert!(json.get("leafColumnCount").is_some());

        assert!(get_column_chunks(&subject, 99, 0, 10).is_err());
    }

    #[test]
    fn later_evidence_reads_reject_a_file_changed_after_open() {
        struct ScratchPath(PathBuf);

        impl Drop for ScratchPath {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }

        let scratch = ScratchPath(unique_scratch_path("changed"));
        std::fs::copy(parquet_fixture(), &scratch.0).expect("fixture copy should succeed");
        let (subject, _) =
            inspect_parquet_file(&scratch.0, 2).expect("scratch fixture should open");

        std::fs::OpenOptions::new()
            .append(true)
            .open(&scratch.0)
            .expect("scratch fixture should reopen")
            .write_all(&[0])
            .expect("scratch fixture should change");

        let error = get_row_groups(&subject, 0, 1)
            .err()
            .expect("evidence must reject a changed Parquet target");
        assert!(error.contains("changed after it was opened"), "{error}");
        assert!(error.contains("Open Latest Revision"), "{error}");
    }

    #[test]
    fn exposes_dictionary_and_data_pages_as_the_deepest_parquet_level() {
        let (subject, _) = opened(3);
        let page = get_parquet_pages(&subject, 0, 0, 0, 100).expect("fixture pages should scan");
        let json = serde_json::to_value(page).expect("Page payload should serialize");
        let items = json["items"]
            .as_array()
            .expect("Page items should be an array");

        assert!(json["total"].as_u64().unwrap() >= 2);
        assert!(items.iter().any(|item| item["kind"] == "dictionary"));
        assert!(
            items
                .iter()
                .any(|item| item["kind"] == "dataPageV1" || item["kind"] == "dataPageV2")
        );
        assert!(items.iter().any(|item| item["previewAvailable"] == true));
        assert!(items[0].get("headerBytes").is_some());
        assert!(items[0].get("compressedBytes").is_some());
        assert!(items[0].get("uncompressedBytes").is_some());

        let dictionary = items
            .iter()
            .find(|item| item["kind"] == "dictionary")
            .and_then(|item| item["ordinal"].as_u64())
            .unwrap() as usize;
        let unavailable = preview_parquet_data(
            &subject,
            ParquetPreviewScope::Page {
                row_group: 0,
                column: 0,
                page: dictionary,
            },
            0,
            10,
        )
        .expect("Dictionary Page preview should return an explicit unavailable result");
        let unavailable = serde_json::to_value(unavailable).unwrap();
        assert_eq!(unavailable["kind"], "unavailable");
        assert_eq!(unavailable["code"], "pageNotData");
    }

    #[test]
    fn page_detail_exposes_a_fixed_bounded_native_snapshot() {
        let (subject, _) = opened(31);
        let inventory = serde_json::to_value(
            get_parquet_pages(&subject, 0, 0, 0, 100).expect("fixture Page inventory should load"),
        )
        .expect("fixture Page inventory should serialize");
        let pages = inventory["items"]
            .as_array()
            .expect("fixture Page items should be an array");
        let data_page = pages
            .iter()
            .find(|page| page["previewAvailable"] == true)
            .expect("fixture should expose a decodable data Page");
        let data_ordinal = data_page["ordinal"]
            .as_u64()
            .expect("data Page should expose its physical ordinal")
            as usize;

        let detail = serde_json::to_value(
            inspect_parquet_page_detail(&subject, 0, 0, data_ordinal)
                .expect("data Page Detail should load"),
        )
        .expect("data Page Detail should serialize");
        assert_eq!(detail["evidenceOrigin"], "native");
        assert_eq!(detail["rowGroup"], 0);
        assert_eq!(detail["column"], 0);
        assert_eq!(detail["page"], data_ordinal);
        assert!(
            detail["columnPath"]
                .as_str()
                .is_some_and(|path| !path.is_empty())
        );
        assert!(
            detail["physicalType"]
                .as_str()
                .is_some_and(|physical| !physical.is_empty())
        );
        assert!(
            detail["header"]["kind"] == "dataPageV1" || detail["header"]["kind"] == "dataPageV2"
        );
        assert_eq!(
            detail["header"]["fileOffset"], data_page["offset"],
            "Page Detail must be bound to the inventory's physical Page"
        );

        let storage = &detail["storage"];
        let stored_sample = storage["sampledBytes"]
            .as_u64()
            .expect("storage sample should expose its byte count");
        let stored_hex = storage["onDiskPrefixHex"]
            .as_str()
            .expect("storage sample should be a hex string");
        assert!(stored_sample <= 64);
        assert_eq!(stored_hex.len() as u64, stored_sample * 2);

        let sections = detail["layout"]["sections"]
            .as_array()
            .expect("Page payload layout should expose sections");
        assert!(!sections.is_empty());
        assert!(sections.len() <= 3);
        let mut expected_offset = 0_u64;
        for section in sections {
            assert_eq!(section["decompressedOffset"], expected_offset);
            expected_offset += section["byteLength"]
                .as_u64()
                .expect("section length should be an integer");
            let sampled = section["sampledBytes"]
                .as_u64()
                .expect("section sample should expose its byte count");
            assert!(sampled <= 64);
            assert_eq!(
                section["encodedPrefixHex"]
                    .as_str()
                    .expect("section sample should be a hex string")
                    .len() as u64,
                sampled * 2
            );
        }
        assert_eq!(expected_offset, detail["header"]["uncompressedBytes"]);

        let decoded = &detail["decodedEntries"];
        assert_eq!(decoded["status"], "available");
        let total = decoded["total"]
            .as_u64()
            .expect("decoded entry total should be an integer");
        let items = decoded["items"]
            .as_array()
            .expect("decoded entries should be an array");
        assert_eq!(items.len(), usize::try_from(total.min(100)).unwrap());
        assert_eq!(decoded["truncated"], total > 100);
        let mut expected_physical_value_ordinal = 0_u64;
        for (position, item) in items.iter().enumerate() {
            assert_eq!(item["position"], position);
            if let Some(display) = item["decodedPhysicalValue"].as_str() {
                assert!(display.chars().count() <= 512);
            }
            if item["physicalValuePresent"] == false {
                assert!(item.get("decodedPhysicalValue").is_none());
                assert!(item.get("physicalValueOrdinal").is_none());
            } else {
                assert_eq!(
                    item["physicalValueOrdinal"],
                    expected_physical_value_ordinal
                );
                expected_physical_value_ordinal += 1;
            }
        }

        let dictionary_ordinal = pages
            .iter()
            .find(|page| page["kind"] == "dictionary")
            .and_then(|page| page["ordinal"].as_u64())
            .expect("fixture should expose a dictionary Page")
            as usize;
        let dictionary = serde_json::to_value(
            inspect_parquet_page_detail(&subject, 0, 0, dictionary_ordinal)
                .expect("dictionary Page Detail should load"),
        )
        .expect("dictionary Page Detail should serialize");
        assert_eq!(
            dictionary["layout"]["sections"][0]["kind"],
            "dictionaryValues"
        );
        assert_eq!(dictionary["decodedEntries"]["status"], "unavailable");
        assert_eq!(
            dictionary["decodedEntries"]["code"],
            "pageKindHasNoLevelEntries"
        );

        let error = inspect_parquet_page_detail(&subject, 0, 0, usize::MAX)
            .expect_err("an invalid physical Page ordinal must be rejected");
        assert!(error.contains("does not exist"), "{error}");
    }

    #[test]
    fn page_detail_keeps_layout_for_a_selected_large_dictionary_page() {
        let (_scratch, subject) = large_dictionary_fixture(32 * 1_024);
        let inventory = serde_json::to_value(
            get_parquet_pages(&subject, 0, 0, 0, 500)
                .expect("large dictionary fixture Page inventory should load"),
        )
        .expect("large dictionary fixture Page inventory should serialize");
        let dictionary = inventory["items"]
            .as_array()
            .expect("Page inventory items should be an array")
            .iter()
            .find(|page| page["kind"] == "dictionary")
            .expect("fixture should contain a dictionary Page");
        assert!(
            dictionary["numValues"].as_u64().unwrap_or_default() > 100_000,
            "fixture must exercise a dictionary above the decoded-position budget"
        );
        assert!(
            dictionary["compressedBytes"].as_u64().unwrap_or(u64::MAX) <= 8 * 1_024 * 1_024
                && dictionary["uncompressedBytes"].as_u64().unwrap_or(u64::MAX)
                    <= 8 * 1_024 * 1_024,
            "fixture dictionary must remain within the selected-payload byte budget"
        );

        let ordinal = usize::try_from(
            dictionary["ordinal"]
                .as_u64()
                .expect("dictionary Page should expose its ordinal"),
        )
        .unwrap();
        let detail = serde_json::to_value(
            inspect_parquet_page_detail(&subject, 0, 0, ordinal)
                .expect("selected dictionary Page Detail should load"),
        )
        .expect("selected dictionary Page Detail should serialize");

        assert_eq!(
            detail["layout"]["sections"][0]["kind"], "dictionaryValues",
            "a selected Dictionary Page keeps bounded structural layout even when its entry count exceeds the data-Page decode budget"
        );
        assert_eq!(detail["decodedEntries"]["status"], "unavailable");
        assert_eq!(
            detail["decodedEntries"]["code"],
            "pageKindHasNoLevelEntries"
        );
    }

    #[test]
    fn page_detail_decodes_a_plain_data_page_without_loading_its_large_dictionary() {
        let (_scratch, subject) = large_dictionary_fixture(32 * 1_024);
        let inventory = serde_json::to_value(
            get_parquet_pages(&subject, 0, 0, 0, 500)
                .expect("large dictionary fixture Page inventory should load"),
        )
        .expect("large dictionary fixture Page inventory should serialize");
        let pages = inventory["items"]
            .as_array()
            .expect("Page inventory items should be an array");
        assert!(
            pages.iter().any(|page| {
                page["kind"] == "dictionary"
                    && page["numValues"].as_u64().unwrap_or_default() > 100_000
            }),
            "fixture must retain the unrelated large dictionary"
        );
        let plain = pages
            .iter()
            .find(|page| {
                (page["kind"] == "dataPageV1" || page["kind"] == "dataPageV2")
                    && page["encoding"] == "PLAIN"
            })
            .expect("fixture should spill a later PLAIN data Page");
        let ordinal = usize::try_from(
            plain["ordinal"]
                .as_u64()
                .expect("PLAIN data Page should expose its ordinal"),
        )
        .unwrap();

        let detail = serde_json::to_value(
            inspect_parquet_page_detail(&subject, 0, 0, ordinal)
                .expect("PLAIN data Page Detail should load"),
        )
        .expect("PLAIN data Page Detail should serialize");

        assert_eq!(detail["header"]["valueEncoding"], "PLAIN");
        assert!(
            !detail["layout"]["sections"]
                .as_array()
                .expect("PLAIN data Page should expose layout sections")
                .is_empty(),
            "a PLAIN data Page keeps its layout without decoding an unrelated dictionary"
        );
        assert_eq!(
            detail["decodedEntries"]["status"], "available",
            "a PLAIN data Page does not depend on a preceding dictionary"
        );
    }

    #[test]
    fn page_detail_keeps_layout_when_required_dictionary_exceeds_decode_limit() {
        let (_scratch, subject) = large_dictionary_fixture(32 * 1_024);
        let inventory = serde_json::to_value(
            get_parquet_pages(&subject, 0, 0, 0, 500)
                .expect("large dictionary fixture Page inventory should load"),
        )
        .expect("large dictionary fixture Page inventory should serialize");
        let pages = inventory["items"]
            .as_array()
            .expect("Page inventory items should be an array");
        let dictionary = pages
            .iter()
            .find(|page| page["kind"] == "dictionary")
            .expect("fixture should contain a dictionary Page");
        assert!(
            dictionary["numValues"].as_u64().unwrap_or_default() > 100_000,
            "fixture must exercise a required dictionary above the decoded-position budget"
        );
        let data_page = pages
            .iter()
            .find(|page| {
                (page["kind"] == "dataPageV1" || page["kind"] == "dataPageV2")
                    && page["encoding"] == "RLE_DICTIONARY"
                    && page["numValues"].as_u64().unwrap_or(u64::MAX) <= 100_000
                    && page["compressedBytes"].as_u64().unwrap_or(u64::MAX) <= 8 * 1_024 * 1_024
                    && page["uncompressedBytes"].as_u64().unwrap_or(u64::MAX) <= 8 * 1_024 * 1_024
            })
            .expect("fixture should contain an in-budget dictionary-encoded data Page");
        let ordinal = usize::try_from(
            data_page["ordinal"]
                .as_u64()
                .expect("data Page should expose its ordinal"),
        )
        .unwrap();

        let detail = serde_json::to_value(
            inspect_parquet_page_detail(&subject, 0, 0, ordinal)
                .expect("dictionary-encoded data Page Detail should load"),
        )
        .expect("dictionary-encoded data Page Detail should serialize");

        assert_eq!(detail["header"]["valueEncoding"], "RLE_DICTIONARY");
        assert!(
            !detail["layout"]["sections"]
                .as_array()
                .expect("data Page should expose layout sections")
                .is_empty(),
            "the selected data Page keeps its codec-decoded layout when only its dictionary dependency exceeds the decode budget"
        );
        assert_eq!(detail["decodedEntries"]["status"], "unavailable");
        assert_eq!(
            detail["decodedEntries"]["code"],
            "pageDetailDecodeUnavailable"
        );
        assert!(
            detail["decodedEntries"]["message"].as_str().is_some_and(
                |message| message.contains("dictionary required by this Column Chunk exceeds")
            ),
            "the unavailable evidence should name the bounded dictionary dependency"
        );
    }

    #[test]
    fn page_detail_keeps_layout_when_a_dictionary_data_page_exceeds_the_decode_limit() {
        let (_scratch, subject) = large_dictionary_fixture(8 * 1_024 * 1_024);
        let inventory = serde_json::to_value(
            get_parquet_pages(&subject, 0, 0, 0, 500)
                .expect("large dictionary fixture Page inventory should load"),
        )
        .expect("large dictionary fixture Page inventory should serialize");
        let page = inventory["items"]
            .as_array()
            .expect("Page inventory items should be an array")
            .iter()
            .find(|page| {
                (page["kind"] == "dataPageV1" || page["kind"] == "dataPageV2")
                    && page["encoding"] == "RLE_DICTIONARY"
                    && page["numValues"].as_u64().unwrap_or_default() > 100_000
            })
            .expect("fixture should contain an oversized dictionary-encoded data Page");
        let ordinal = usize::try_from(
            page["ordinal"]
                .as_u64()
                .expect("data Page should expose its ordinal"),
        )
        .unwrap();

        let detail = serde_json::to_value(
            inspect_parquet_page_detail(&subject, 0, 0, ordinal)
                .expect("oversized dictionary-encoded data Page Detail should load"),
        )
        .expect("oversized dictionary-encoded data Page Detail should serialize");

        assert!(
            !detail["layout"]["sections"]
                .as_array()
                .expect("data Page should expose layout sections")
                .is_empty(),
            "the selected data Page keeps its layout when its position count already prevents dictionary decoding"
        );
        assert_eq!(detail["decodedEntries"]["status"], "unavailable");
        assert_eq!(
            detail["decodedEntries"]["code"],
            "pageDetailValueCountTooLarge"
        );
    }

    #[test]
    fn previews_a_data_page_with_independent_row_pagination() {
        let (subject, _) = opened(4);
        let pages = get_parquet_pages(&subject, 0, 0, 0, 100).expect("fixture pages should scan");
        let json = serde_json::to_value(pages).expect("Page payload should serialize");
        let page = json["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|page| page["previewAvailable"] == true)
            .and_then(|page| page["ordinal"].as_u64())
            .expect("fixture should expose a previewable data page") as usize;

        let first = preview_parquet_data(
            &subject,
            ParquetPreviewScope::Page {
                row_group: 0,
                column: 0,
                page,
            },
            0,
            7,
        )
        .expect("first Page window should load");
        let second = preview_parquet_data(
            &subject,
            ParquetPreviewScope::Page {
                row_group: 0,
                column: 0,
                page,
            },
            7,
            7,
        )
        .expect("second Page window should load");
        let first = serde_json::to_value(first).unwrap();
        let second = serde_json::to_value(second).unwrap();

        assert_eq!(first["kind"], "rows");
        assert_eq!(first["semantics"], "pageRows");
        assert_eq!(first["offset"], 0);
        assert_eq!(first["limit"], 7);
        assert_eq!(first["rows"].as_array().unwrap().len(), 7);
        assert_eq!(
            first["pageOrdinals"],
            serde_json::Value::Array(vec![serde_json::json!(page); 7])
        );
        assert_eq!(
            first["pageRowOffsets"],
            serde_json::json!([0, 1, 2, 3, 4, 5, 6])
        );
        assert_eq!(second["offset"], 7);
        assert_eq!(second["rows"].as_array().unwrap().len(), 7);
        assert_eq!(
            second["pageOrdinals"],
            serde_json::Value::Array(vec![serde_json::json!(page); 7])
        );
        assert_eq!(
            second["pageRowOffsets"],
            serde_json::json!([7, 8, 9, 10, 11, 12, 13])
        );
        assert_ne!(first["rows"], second["rows"]);
        assert_eq!(first["rowRangeSource"], "offsetIndex");
    }

    #[test]
    fn preview_scopes_validate_boundaries_and_clamp_collection_limits() {
        let (subject, _) = opened(5);
        let preview = |scope, offset, limit| {
            serde_json::to_value(
                preview_parquet_data(&subject, scope, offset, limit).expect("preview should load"),
            )
            .unwrap()
        };

        let file = preview(ParquetPreviewScope::File, 5_995, 200);
        assert_eq!(file["total"], 6_000);
        assert_eq!(file["offset"], 5_995);
        assert_eq!(file["limit"], 100);
        assert_eq!(file["rows"].as_array().unwrap().len(), 5);
        assert_eq!(
            file["rowGroupOrdinals"],
            serde_json::json!([11, 11, 11, 11, 11])
        );
        assert_eq!(
            file["pageOrdinals"],
            serde_json::json!([null, null, null, null, null])
        );
        assert_eq!(
            file["pageRowOffsets"],
            serde_json::json!([null, null, null, null, null])
        );

        let row_group_boundary = preview(ParquetPreviewScope::File, 495, 10);
        assert_eq!(
            row_group_boundary["rowGroupOrdinals"],
            serde_json::json!([0, 0, 0, 0, 0, 1, 1, 1, 1, 1])
        );

        let default_window = preview(ParquetPreviewScope::File, 0, 0);
        assert_eq!(default_window["limit"], 50);
        assert_eq!(default_window["rows"].as_array().unwrap().len(), 50);

        let field = preview(
            ParquetPreviewScope::SchemaField {
                field_path: "trip_id".to_string(),
            },
            0,
            3,
        );
        assert_eq!(field["capturedLeafColumns"], 1);
        assert_eq!(field["totalLeafColumns"], 1);
        assert_eq!(field["rows"].as_array().unwrap().len(), 3);
        assert_eq!(field["pageOrdinals"], serde_json::json!([null, null, null]));
        assert_eq!(
            field["pageRowOffsets"],
            serde_json::json!([null, null, null])
        );

        let row_group = preview(ParquetPreviewScope::RowGroup { row_group: 11 }, 495, 20);
        assert_eq!(row_group["total"], 500);
        assert_eq!(row_group["rows"].as_array().unwrap().len(), 5);
        assert_eq!(
            row_group["rowGroupOrdinals"],
            serde_json::json!([11, 11, 11, 11, 11])
        );
        assert_eq!(
            row_group["pageOrdinals"],
            serde_json::json!([null, null, null, null, null])
        );
        assert_eq!(
            row_group["pageRowOffsets"],
            serde_json::json!([null, null, null, null, null])
        );

        let column = preview(
            ParquetPreviewScope::ColumnChunk {
                row_group: 0,
                column: 0,
            },
            498,
            10,
        );
        assert_eq!(column["semantics"], "columnValues");
        assert_eq!(column["total"], 500);
        assert_eq!(column["rows"].as_array().unwrap().len(), 2);
        assert_eq!(column["rowGroupOrdinals"], serde_json::json!([0, 0]));
        let column_pages = serde_json::to_value(
            get_parquet_pages(&subject, 0, 0, 0, 100)
                .expect("Column Chunk Page evidence should load"),
        )
        .unwrap();
        let expected_range = column_pages["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|page| {
                let first = page["firstRowIndex"].as_u64();
                let count = page["rowCount"].as_u64();
                matches!((first, count), (Some(first), Some(count)) if first <= 498 && 500 <= first + count)
            })
            .expect("fixture Page evidence should cover the retained column values");
        let expected_page = expected_range["ordinal"]
            .as_u64()
            .expect("covering Page should expose an ordinal");
        let expected_first_row = expected_range["firstRowIndex"]
            .as_u64()
            .expect("covering Page should expose its first logical row");
        assert_eq!(
            column["pageOrdinals"],
            serde_json::json!([expected_page, expected_page])
        );
        assert_eq!(
            column["pageRowOffsets"],
            serde_json::json!([498 - expected_first_row, 499 - expected_first_row])
        );

        let metadata_page =
            get_parquet_pages(&subject, 0, 0, 0, usize::MAX).expect("Page metadata should load");
        assert_eq!(serde_json::to_value(metadata_page).unwrap()["limit"], 500);
        let default_metadata_page = get_parquet_pages(&subject, 0, 0, 0, 0)
            .expect("default Page metadata window should load");
        assert_eq!(
            serde_json::to_value(default_metadata_page).unwrap()["limit"],
            100
        );

        assert!(get_parquet_pages(&subject, 99, 0, 0, 10).is_err());
        assert!(get_parquet_pages(&subject, 0, 99, 0, 10).is_err());
        assert!(
            preview_parquet_data(
                &subject,
                ParquetPreviewScope::SchemaField {
                    field_path: "missing.field".to_string(),
                },
                0,
                10,
            )
            .is_err()
        );
        let oversized_field_path = "x".repeat(4_097);
        let oversized_field_error = preview_parquet_data(
            &subject,
            ParquetPreviewScope::SchemaField {
                field_path: oversized_field_path,
            },
            0,
            10,
        )
        .expect_err("oversized schema field paths should be rejected");
        assert!(oversized_field_error.contains("4096-character"));
        assert!(
            preview_parquet_data(
                &subject,
                ParquetPreviewScope::RowGroup { row_group: 99 },
                0,
                10,
            )
            .is_err()
        );
        assert!(
            preview_parquet_data(
                &subject,
                ParquetPreviewScope::ColumnChunk {
                    row_group: 0,
                    column: 99,
                },
                0,
                10,
            )
            .is_err()
        );
        assert!(
            preview_parquet_data(
                &subject,
                ParquetPreviewScope::Page {
                    row_group: 0,
                    column: 0,
                    page: 99_999,
                },
                0,
                10,
            )
            .is_err()
        );
    }

    #[test]
    fn column_preview_survives_an_unreadable_later_page_inventory() {
        struct ScratchPath(PathBuf);

        impl Drop for ScratchPath {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }

        let (original, _) = opened(6);
        let page_window = serde_json::to_value(
            get_parquet_pages(&original, 0, 0, 0, 500).expect("fixture Page inventory should load"),
        )
        .expect("fixture Page inventory should serialize");
        let data_pages = page_window["items"]
            .as_array()
            .expect("fixture Page items should be an array")
            .iter()
            .filter(|page| page["previewAvailable"] == true)
            .collect::<Vec<_>>();
        assert!(
            data_pages.len() >= 2,
            "fixture must have a later data Page that a one-row Preview need not read"
        );
        let corrupt_page = data_pages
            .last()
            .and_then(|page| page["ordinal"].as_u64())
            .expect("later data Page should expose its physical ordinal")
            as usize;
        let corrupt_offset = data_pages
            .last()
            .and_then(|page| page["offset"].as_u64())
            .expect("later data Page should expose its physical offset");

        let scratch = ScratchPath(unique_scratch_path("optional-page-inventory"));
        std::fs::copy(parquet_fixture(), &scratch.0).expect("fixture copy should succeed");
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(&scratch.0)
            .expect("scratch fixture should reopen");
        file.seek(SeekFrom::Start(corrupt_offset))
            .expect("later Page header should be seekable");
        file.write_all(&[0])
            .expect("later Page header should become unreadable");
        drop(file);

        let (subject, _) =
            inspect_parquet_file(&scratch.0, 7).expect("footer evidence should remain readable");
        let preview = serde_json::to_value(
            preview_parquet_data(
                &subject,
                ParquetPreviewScope::ColumnChunk {
                    row_group: 0,
                    column: 0,
                },
                0,
                1,
            )
            .expect("optional Page ownership must not block bounded column values"),
        )
        .expect("column Preview should serialize");

        assert_eq!(preview["kind"], "rows");
        assert_eq!(preview["rows"].as_array().map(Vec::len), Some(1));
        assert_eq!(preview["pageOrdinals"], serde_json::json!([null]));
        assert_eq!(preview["pageRowOffsets"], serde_json::json!([null]));
        let warnings = preview["warnings"]
            .as_array()
            .expect("column Preview warnings should be an array");
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].as_str().is_some_and(|warning| warning
                .contains("Physical Page ownership is unavailable for this Column Chunk Preview")),
            "warning must state that Page ownership was not established: {warnings:?}"
        );

        let page_error = preview_parquet_data(
            &subject,
            ParquetPreviewScope::Page {
                row_group: 0,
                column: 0,
                page: corrupt_page,
            },
            0,
            1,
        )
        .expect_err("Page scope must still require a trustworthy Page inventory");
        assert!(
            page_error.contains("Could not decode Parquet Page header"),
            "Page scope should preserve the scanner failure: {page_error}"
        );
    }
}
